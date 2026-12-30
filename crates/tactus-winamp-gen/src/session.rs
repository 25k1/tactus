use std::sync::{Mutex, MutexGuard, OnceLock};
use tactus_api::error::Result;
use tactus_api::sync::Guard;
use tactus_api::{Account, Library, Service};
use tactus_winamp::{Connection, SavedAccount, Store, Winamp, log, speech, text};
use windows_sys::Win32::Foundation::HINSTANCE;

#[derive(Default)]
pub(crate) struct State {
    pub library: Library,
    pub account: Option<Account>,
    pub wave: Option<crate::wave::Wave>,
}

pub(crate) struct Session {
    pub winamp: Winamp,
    pub instance: isize,
    pub connection: Connection,
    state: Mutex<State>,
}

static SESSION: OnceLock<Session> = OnceLock::new();

pub(crate) fn init(winamp: Winamp, instance: HINSTANCE, store: Store) {
    let _ = SESSION.set(Session {
        winamp,
        instance: instance as isize,
        connection: Connection::new(store),
        state: Mutex::default(),
    });
}

pub(crate) fn get() -> Option<&'static Session> {
    SESSION.get()
}

impl Session {
    pub(crate) fn state(&self) -> MutexGuard<'_, State> {
        self.state.guard()
    }

    pub(crate) fn store(&self) -> &Store {
        self.connection.store()
    }

    pub(crate) fn service(&self) -> Result<Service> {
        self.connection.service()
    }

    pub(crate) fn instance(&self) -> HINSTANCE {
        self.instance as HINSTANCE
    }

    pub(crate) fn account_name(&self) -> Option<String> {
        self.state().account.as_ref().map(display_name)
    }

    pub(crate) fn refresh(&'static self, done: impl FnOnce() + Send + 'static) {
        if !self.connection.signed_in() {
            return;
        }
        run(move || {
            let service = self.service()?;
            let account = service.account()?;
            self.remember(&account);
            self.state().account = Some(account);
            done();
            let library = service.library()?;
            self.state().library = library;
            Ok(())
        });
    }

    fn remember(&self, account: &Account) {
        let Some(token) = self.store().token() else {
            return;
        };
        let saved = SavedAccount { id: account.id.clone(), name: display_name(account), token };
        if let Err(error) = self.store().remember_account(saved) {
            log::write(&error);
        }
    }

    /// Makes a saved account the current one and loads it, then calls `done`.
    pub(crate) fn switch_to(&'static self, account: &SavedAccount, done: impl FnOnce() + Send + 'static) -> Result<()> {
        self.connection.switch_to(account)?;
        self.signed_out();
        self.refresh(done);
        Ok(())
    }

    pub(crate) fn sign_out(&self) -> Result<()> {
        self.connection.sign_out()?;
        self.signed_out();
        Ok(())
    }

    fn signed_out(&self) {
        let mut state = self.state();
        state.account = None;
        state.library = Library::default();
        state.wave = None;
    }
}

fn display_name(account: &Account) -> String {
    if account.name.is_empty() { account.login.clone() } else { account.name.clone() }
}

pub(crate) fn run(task: impl FnOnce() -> Result<()> + Send + 'static) {
    tactus_net::spawn_blocking(move || {
        if let Err(error) = task() {
            log::write(&error);
            speech::say(text::error(&error));
        }
    });
}
