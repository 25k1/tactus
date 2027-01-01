mod actions;
mod browser;
mod download_settings;
mod downloads;
mod login;
mod queue;
mod session;
mod settings;
mod wave;
mod wave_settings;

use std::ffi::{CStr, c_int};
use std::ptr::null_mut;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use tactus_winamp::sdk::*;
use tactus_winamp::text::{plain, text};
use tactus_winamp::wide::{ansi, wide};
use tactus_winamp::{DESCRIPTION, Winamp, guard};
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::GetActiveWindow;
use windows_sys::Win32::UI::Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass};
use windows_sys::Win32::UI::WindowsAndMessaging::*;

const MENU_POSITION: u32 = 2;
const TICK_MS: u32 = 1000;

static PLUGIN: Exported<GeneralPlugin> = Exported::new(GeneralPlugin {
    version: GPPHDR_VER,
    description: DESCRIPTION.as_ptr().cast_mut().cast(),
    init: Some(init),
    config: Some(config),
    quit: Some(quit),
    parent: null_mut(),
    instance: null_mut(),
});

static COMMANDS: OnceLock<Vec<(u16, Action)>> = OnceLock::new();
static SUBCLASSED: AtomicBool = AtomicBool::new(false);
const SUBCLASS_ID: usize = 0x7461_6374;
static TIMER: AtomicUsize = AtomicUsize::new(0);
static HOTKEYS: AtomicBool = AtomicBool::new(false);

tactus_api::listed_enum! {
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    enum Action {
        Open,
        MyWave,
        WaveSettings,
        Like,
        Dislike,
        WaveFromCurrent,
        CopyCurrentLink,
        ShowCurrent,
        DownloadCurrent,
        CancelDownloads,
        DownloadStatus,
        NowPlaying,
        NextAccount,
        Settings,
    }
}

impl Action {
    fn label(self) -> String {
        text(self.label_key())
    }

    fn label_key(self) -> &'static str {
        match self {
            Action::Open => "winamp-open",
            Action::MyWave => "winamp-menu-my-wave",
            Action::WaveSettings => "winamp-wave-settings",
            Action::Like => "winamp-like",
            Action::Dislike => "winamp-dislike-current",
            Action::WaveFromCurrent => "winamp-wave-current",
            Action::CopyCurrentLink => "winamp-copy-current-link",
            Action::ShowCurrent => "winamp-show-current",
            Action::DownloadCurrent => "winamp-download-current",
            Action::CancelDownloads => "winamp-cancel-downloads",
            Action::DownloadStatus => "winamp-download-status",
            Action::NowPlaying => "winamp-what-playing",
            Action::NextAccount => "winamp-next-account",
            Action::Settings => "winamp-settings-menu",
        }
    }

    fn hotkey(self) -> &'static CStr {
        match self {
            Action::Open => c"tactus_yandex_open",
            Action::MyWave => c"tactus_yandex_my_wave",
            Action::WaveSettings => c"tactus_yandex_wave_settings",
            Action::Like => c"tactus_yandex_like",
            Action::Dislike => c"tactus_yandex_dislike",
            Action::WaveFromCurrent => c"tactus_yandex_wave_from_track",
            Action::CopyCurrentLink => c"tactus_yandex_copy_link",
            Action::ShowCurrent => c"tactus_yandex_show_track",
            Action::DownloadCurrent => c"tactus_yandex_download_track",
            Action::CancelDownloads => c"tactus_yandex_cancel_downloads",
            Action::DownloadStatus => c"tactus_yandex_download_status",
            Action::NowPlaying => c"tactus_yandex_now_playing",
            Action::NextAccount => c"tactus_yandex_next_account",
            Action::Settings => c"tactus_yandex_settings",
        }
    }

    fn run(self) {
        match self {
            Action::Open => browser::show(),
            Action::MyWave => actions::my_wave(),
            Action::WaveSettings => wave_settings::show(owner()),
            Action::Like => actions::like_current(),
            Action::Dislike => actions::dislike_current(),
            Action::WaveFromCurrent => actions::wave_from_current(),
            Action::CopyCurrentLink => actions::copy_current_link(),
            Action::ShowCurrent => actions::show_current(),
            Action::DownloadCurrent => actions::download_current(),
            Action::CancelDownloads => downloads::cancel_all(),
            Action::DownloadStatus => downloads::say_status(),
            Action::NowPlaying => actions::say_now_playing(),
            Action::NextAccount => actions::next_account(),
            Action::Settings => settings::show(owner()),
        }
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn winampGetGeneralPurposePlugin() -> *mut GeneralPlugin {
    PLUGIN.get()
}

#[unsafe(no_mangle)]
pub extern "C" fn tactusShowSettings(owner: isize) {
    guard("tactusShowSettings", (), || settings::show(owner as HWND));
}

fn owner() -> HWND {
    // SAFETY: GetActiveWindow takes no arguments.
    let active = unsafe { GetActiveWindow() };
    if active.is_null() { winamp().window() } else { active }
}

fn winamp() -> Winamp {
    // SAFETY: PLUGIN is a static, and Winamp sets `parent` before init and doesn't change it afterwards.
    Winamp::new(unsafe { (*PLUGIN.get()).parent })
}

unsafe extern "C" fn init() -> c_int {
    guard("init", GEN_INIT_FAILURE, || {
        let winamp = winamp();
        let store = tactus_winamp::prepare(winamp);
        // SAFETY: PLUGIN is a static, and Winamp sets `instance` before init and doesn't change it afterwards.
        session::init(winamp, unsafe { (*PLUGIN.get()).instance }, store);
        let commands =
            COMMANDS.get_or_init(|| Action::ALL.iter().map(|action| (winamp.register_command(), *action)).collect());
        add_menu(winamp, commands);
        // SAFETY: `procedure` has the SUBCLASSPROC signature and is removed in quit, before the DLL unloads.
        let subclassed = unsafe { SetWindowSubclass(winamp.window(), Some(procedure), SUBCLASS_ID, 0) };
        SUBCLASSED.store(subclassed != 0, Ordering::Release);
        // SAFETY: `tick` has the TIMERPROC signature, and quit kills the timer before the DLL unloads.
        TIMER.store(unsafe { SetTimer(null_mut(), 0, TICK_MS, Some(tick)) }, Ordering::Release);
        if let Some(session) = session::get() {
            session.refresh(|| {});
        }
        GEN_INIT_SUCCESS
    })
}

unsafe extern "C" fn config() {
    guard("config", (), || {
        settings::show(owner());
    });
}

unsafe extern "C" fn quit() {
    guard("quit", (), || {
        browser::close();
        let timer = TIMER.swap(0, Ordering::AcqRel);
        if timer != 0 {
            // SAFETY: `timer` is the id SetTimer returned in init.
            unsafe { KillTimer(null_mut(), timer) };
        }
        if SUBCLASSED.swap(false, Ordering::AcqRel) {
            // SAFETY: removes the subclass installed in init, using the same procedure and id.
            unsafe { RemoveWindowSubclass(winamp().window(), Some(procedure), SUBCLASS_ID) };
        }
        tactus_net::shutdown();
    });
}

fn add_menu(winamp: Winamp, commands: &[(u16, Action)]) {
    let main = winamp.main_menu();
    if main.is_null() {
        return;
    }
    // SAFETY: CreatePopupMenu takes no arguments.
    let submenu = unsafe { CreatePopupMenu() };
    for (id, action) in commands {
        let label = wide(&action.label());
        // SAFETY: `label` is NUL-terminated and outlives the call; the menu copies it.
        unsafe { AppendMenuW(submenu, MF_STRING, usize::from(*id), label.as_ptr()) };
    }
    let title = wide(&text("winamp-menu"));
    // SAFETY: `submenu` was just created and becomes owned by Winamp's main menu; `title` is NUL-terminated and outlives the call.
    unsafe { InsertMenuW(main, MENU_POSITION, MF_BYPOSITION | MF_POPUP | MF_STRING, submenu as usize, title.as_ptr()) };
}

fn register_hotkeys(winamp: Winamp, commands: &[(u16, Action)]) {
    let message = winamp.register_message(c"GenHotkeysAdd");
    if message == 0 {
        return;
    }
    let prefix = text("winamp-title");
    for (id, action) in commands {
        let name = Box::leak(ansi(&format!("{prefix}: {}", plain(&action.label()))).into_boxed_slice());
        let hotkey = Box::leak(Box::new(HotkeyAdd {
            name: name.as_mut_ptr().cast(),
            flags: 0,
            message: WM_COMMAND,
            wparam: usize::from(*id),
            lparam: 0,
            id: action.hotkey().as_ptr().cast_mut(),
            window: null_mut(),
            extended: [0; 6],
        }));
        winamp.send(std::ptr::from_mut(hotkey) as usize, message);
    }
}

unsafe extern "system" fn tick(_: HWND, _: u32, _: usize, _: u32) {
    guard("tick", (), || {
        if !HOTKEYS.swap(true, Ordering::AcqRel)
            && let Some(commands) = COMMANDS.get()
        {
            register_hotkeys(winamp(), commands);
        }
        wave::tick();
        downloads::poll();
    });
}

unsafe extern "system" fn procedure(
    window: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
    _: usize,
    _: usize,
) -> LRESULT {
    if message == WM_COMMAND
        && let Some((_, action)) =
            COMMANDS.get().and_then(|commands| commands.iter().find(|(id, _)| usize::from(*id) == wparam & 0xffff))
    {
        guard("command", (), || action.run());
        return 0;
    }
    // SAFETY: forwards the arguments user32 passed to this subclass procedure, unchanged.
    unsafe { DefSubclassProc(window, message, wparam, lparam) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn menu_items_have_their_own_access_keys_in_every_language() {
        for language in ["en", "ru", "ka"] {
            let keys: Vec<String> = Action::ALL
                .iter()
                .map(|action| tactus_winamp::text::text_in(language, action.label_key()).unwrap_or_default())
                .map(|label| {
                    label.split('&').nth(1).and_then(|rest| rest.chars().next()).unwrap_or(' ').to_lowercase().collect()
                })
                .collect();
            let unique: std::collections::HashSet<&String> = keys.iter().collect();
            assert_eq!(unique.len(), keys.len(), "{language}: {keys:?}");
        }
    }
}
