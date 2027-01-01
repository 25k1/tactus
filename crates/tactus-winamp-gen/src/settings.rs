use crate::Action;
use crate::browser;
use crate::login::{self, Event};
use crate::session::{self, Session};
use std::ptr::null_mut;
use std::sync::atomic::{AtomicIsize, Ordering};
use std::sync::{Arc, Mutex};
use tactus_api::sync::Guard;
use tactus_api::{LoginPrompt, Quality};
use tactus_winamp::text::{self, text, text_with};
use tactus_winamp::ui::dialog::{self, CANCEL, Layout, OK, Page};
use tactus_winamp::ui::{controls, folder};
use tactus_winamp::{Language, folders, speech, winamp};
use windows_sys::Win32::Foundation::HWND;
use windows_sys::Win32::UI::WindowsAndMessaging::SetForegroundWindow;

const WIDTH: i32 = 420;
const ACCOUNT_HEIGHT: i32 = 48;
const HOTKEYS_HEIGHT: i32 = 110;
const QUALITY: u16 = 100;
const LANGUAGE: u16 = 101;
const ACCOUNT: u16 = 102;
const ACCOUNT_BUTTON: u16 = 103;
const COPY_CODE: u16 = 104;
const OPEN_PAGE: u16 = 105;
const HOTKEYS: u16 = 106;
const ADD_ACCOUNT: u16 = 107;
const SWITCH_ACCOUNT: u16 = 108;
const DOWNLOAD_FOLDER: u16 = 109;
const BROWSE_FOLDER: u16 = 110;

const RESERVED: isize = -1;

static OPEN: AtomicIsize = AtomicIsize::new(0);

enum Update {
    Login(Event),
    Account,
}

type Inbox = Arc<Mutex<Vec<Update>>>;

struct Settings {
    session: &'static Session,
    dialog: isize,
    inbox: Inbox,
    prompt: Option<LoginPrompt>,
    quality: HWND,
    language: HWND,
    download_folder: HWND,
    account: HWND,
    account_button: HWND,
    add_account: HWND,
    switch_account: HWND,
    copy_code: HWND,
    open_page: HWND,
}

pub(crate) fn quality_label(quality: Quality) -> String {
    text(quality.label_key())
}

fn language_label(language: Language) -> String {
    language.code().map_or_else(|| text("winamp-language-automatic"), text::language_name)
}

/// The folder to save, empty when it is the default one so the default can follow the Music folder.
fn saved_folder(typed: &str) -> String {
    let typed = typed.trim();
    if std::path::Path::new(typed) == folders::default_downloads() { String::new() } else { typed.to_owned() }
}

fn position<T: PartialEq>(all: &[T], value: &T) -> usize {
    all.iter().position(|known| known == value).unwrap_or(0)
}

fn hotkeys() -> String {
    let actions = Action::ALL.iter().map(|action| text::plain(&action.label()));
    std::iter::once(text("winamp-hotkeys-help")).chain(actions).collect::<Vec<_>>().join("\r\n")
}

fn post(inbox: &Inbox, dialog: isize, update: Update) {
    inbox.guard().push(update);
    dialog::wake(dialog);
}

impl Settings {
    fn say(&self, message: &str) {
        controls::set_text(self.account, message);
        speech::say(message);
    }

    fn show_account(&self) {
        let signed_in = self.session.connection.signed_in();
        let status = if signed_in {
            text_with("status-signed-in", &[("name", &self.session.account_name().unwrap_or_default())])
        } else {
            text("winamp-signed-out")
        };
        controls::set_text(self.account, &status);
        controls::set_text(self.account_button, &text(if signed_in { "winamp-sign-out" } else { "winamp-sign-in" }));
        controls::show(self.add_account, signed_in);
        controls::enable(self.switch_account, !self.session.connection.other_accounts().is_empty());
    }

    fn show_login(&self, visible: bool) {
        controls::show(self.copy_code, visible);
        controls::show(self.open_page, visible);
    }

    fn sign_in(&mut self) {
        self.say(&text("login-requesting"));
        let (inbox, dialog) = (self.inbox.clone(), self.dialog);
        login::start(self.session, move |event| post(&inbox, dialog, Update::Login(event)));
    }

    fn sign_out(&mut self, dialog: HWND) {
        let name = self.session.account_name().unwrap_or_default();
        if !winamp::ask(dialog, &text_with("winamp-sign-out-confirm", &[("account", &name)])) {
            return;
        }
        if let Err(error) = self.session.sign_out() {
            return self.say(&text::error(&error));
        }
        self.show_account();
        browser::account_changed();
        controls::focus(self.account_button);
    }

    fn choose_account(&mut self, dialog: HWND) {
        let accounts = self.session.connection.other_accounts();
        let items: Vec<(u16, String)> =
            accounts.iter().zip(1..).map(|(account, id)| (id, account.name.clone())).collect();
        let Some(chosen) = controls::popup(dialog, &items, controls::below(self.switch_account)) else {
            return;
        };
        let Some(account) = accounts.get(usize::from(chosen) - 1) else {
            return;
        };
        let (inbox, dialog) = (self.inbox.clone(), self.dialog);
        let switched = self.session.switch_to(account, move || {
            browser::account_changed();
            post(&inbox, dialog, Update::Account);
        });
        match switched {
            Ok(()) => self.show_account(),
            Err(error) => self.say(&text::error(&error)),
        }
    }

    fn browse_folder(&self, dialog: HWND) {
        let typed = folders::downloads(&controls::text(self.download_folder));
        let title = text::plain(&text("winamp-download-folder"));
        match folder::pick_folder(dialog, &title, &typed) {
            Ok(Some(chosen)) => controls::set_text(self.download_folder, &chosen.to_string_lossy()),
            Ok(None) => {}
            Err(error) => {
                tactus_winamp::log::write(&error);
                winamp::message(dialog, &error.to_string());
            }
        }
        controls::focus(self.download_folder);
    }

    fn login_event(&mut self, event: Event) {
        match event {
            Event::Prompt(prompt) => {
                controls::copy(self.account, &prompt.code);
                controls::open_url(&prompt.url);
                self.say(&text_with("winamp-login-code", &[("code", &prompt.code)]));
                self.show_login(true);
                self.prompt = Some(prompt);
            }
            Event::Finished(result) => {
                self.prompt = None;
                self.show_login(false);
                match result {
                    Ok(()) => {
                        self.show_account();
                        browser::account_changed();
                        let (inbox, dialog) = (self.inbox.clone(), self.dialog);
                        self.session.refresh(move || post(&inbox, dialog, Update::Account));
                    }
                    Err(error) => self.say(&text::error(&error)),
                }
            }
        }
    }
}

impl Page for Settings {
    fn build(&mut self, layout: &mut Layout) -> HWND {
        self.dialog = layout.dialog() as isize;
        OPEN.store(self.dialog, Ordering::Release);
        let current = self.session.store().settings();
        self.quality = layout.line(&text("winamp-quality"), |parent| controls::combo(parent, QUALITY));
        let qualities = Quality::ALL.map(quality_label);
        controls::fill_combo(self.quality, &qualities, position(&Quality::ALL, &current.quality));
        self.language = layout.line(&text("winamp-language"), |parent| controls::combo(parent, LANGUAGE));
        let languages = Language::ALL.map(language_label);
        controls::fill_combo(self.language, &languages, position(&Language::ALL, &current.language));
        self.download_folder =
            layout.line(&text("winamp-download-folder"), |parent| controls::edit(parent, DOWNLOAD_FOLDER));
        controls::set_text(self.download_folder, &folders::downloads(&current.download_folder).to_string_lossy());
        layout.buttons(&[(BROWSE_FOLDER, &text("winamp-browse-folder"))]);
        let account = |parent| controls::read_only(parent, ACCOUNT);
        self.account = layout.field(&text("winamp-account"), ACCOUNT_HEIGHT, account);
        let accounts = layout.buttons(&[
            (ACCOUNT_BUTTON, ""),
            (ADD_ACCOUNT, &text("winamp-add-account")),
            (SWITCH_ACCOUNT, &text("winamp-switch-account")),
        ]);
        (self.account_button, self.add_account, self.switch_account) = (accounts[0], accounts[1], accounts[2]);
        let login = layout.buttons(&[(COPY_CODE, &text("winamp-copy-code")), (OPEN_PAGE, &text("winamp-open-page"))]);
        (self.copy_code, self.open_page) = (login[0], login[1]);
        self.show_account();
        self.show_login(false);
        let hotkeys_text =
            layout.field(&text("winamp-hotkeys"), HOTKEYS_HEIGHT, |parent| controls::read_only(parent, HOTKEYS));
        controls::set_text(hotkeys_text, &hotkeys());
        layout.buttons(&[(OK, &text("dialog-ok")), (CANCEL, &text("dialog-cancel"))]);
        self.quality
    }

    fn command(&mut self, dialog: HWND, id: u16) {
        match id {
            ACCOUNT_BUTTON if self.session.connection.signed_in() => self.sign_out(dialog),
            ACCOUNT_BUTTON | ADD_ACCOUNT => self.sign_in(),
            SWITCH_ACCOUNT => self.choose_account(dialog),
            BROWSE_FOLDER => self.browse_folder(dialog),
            COPY_CODE => {
                if let Some(prompt) = &self.prompt {
                    controls::copy(dialog, &prompt.code);
                    speech::say(text("login-code-copied"));
                }
            }
            OPEN_PAGE => {
                if let Some(prompt) = &self.prompt {
                    controls::open_url(&prompt.url);
                }
            }
            _ => {}
        }
    }

    fn accept(&mut self, dialog: HWND) -> bool {
        let pick = |combo, count: usize| controls::combo_selection(combo).filter(|index| *index < count);
        let quality = pick(self.quality, Quality::ALL.len()).map(|index| Quality::ALL[index]);
        let language = pick(self.language, Language::ALL.len()).map(|index| Language::ALL[index]);
        let folder = saved_folder(&controls::text(self.download_folder));
        let saved = self.session.store().update_settings(|settings| {
            settings.quality = quality.unwrap_or(settings.quality);
            settings.language = language.unwrap_or(settings.language);
            settings.download_folder = folder;
        });
        if let Err(error) = saved {
            winamp::message(dialog, &text::error(&error));
            return false;
        }
        true
    }

    fn update(&mut self, _dialog: HWND) {
        let updates = std::mem::take(&mut *self.inbox.guard());
        for update in updates {
            match update {
                Update::Login(event) => self.login_event(event),
                Update::Account => {
                    self.show_account();
                    speech::say(controls::text(self.account));
                }
            }
        }
    }
}

pub(crate) fn show(owner: HWND) {
    let Some(session) = session::get() else {
        return;
    };
    if let Err(open) = OPEN.compare_exchange(0, RESERVED, Ordering::AcqRel, Ordering::Acquire) {
        if open != RESERVED {
            // SAFETY: user32 validates the handle.
            unsafe { SetForegroundWindow(open as HWND) };
        }
        return;
    }
    let mut page = Settings {
        session,
        dialog: 0,
        inbox: Inbox::default(),
        prompt: None,
        quality: null_mut(),
        language: null_mut(),
        download_folder: null_mut(),
        account: null_mut(),
        account_button: null_mut(),
        add_account: null_mut(),
        switch_account: null_mut(),
        copy_code: null_mut(),
        open_page: null_mut(),
    };
    dialog::show(owner, &text("winamp-settings"), WIDTH, &mut page);
    OPEN.store(0, Ordering::Release);
    login::cancel();
}
