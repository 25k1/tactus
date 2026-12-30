use crate::store::{SavedAccount, Store};
use std::sync::Mutex;
use tactus_api::error::{Error, Result};
use tactus_api::sync::Guard;
use tactus_api::{Provider, Service, Track};
use tactus_yandex::YandexProvider;

pub struct Connection {
    store: Store,
    cached: Mutex<Option<(String, Service)>>,
}

impl Connection {
    pub fn new(store: Store) -> Self {
        Self { store, cached: Mutex::new(None) }
    }

    pub fn store(&self) -> &Store {
        &self.store
    }

    pub fn service(&self) -> Result<Service> {
        let token = self.store.token().ok_or(Error::SignedOut)?;
        let mut cached = self.cached.guard();
        if let Some((known, service)) = cached.as_ref()
            && *known == token
        {
            return Ok(service.clone());
        }
        let service = YandexProvider.connect(&token, None)?;
        *cached = Some((token, service.clone()));
        Ok(service)
    }

    pub fn track(&self, id: &str) -> Result<Track> {
        let ids = [id.to_owned()];
        self.service()?.tracks(&ids)?.into_iter().next().ok_or_else(|| Error::NotFound(id.to_owned()))
    }

    pub fn signed_in(&self) -> bool {
        self.store.token().is_some()
    }

    pub fn sign_in(&self, token: &str) -> Result<Service> {
        self.store.save_token(token)?;
        self.service()
    }

    /// Signs out of the current account and forgets it, leaving the other saved accounts.
    pub fn sign_out(&self) -> Result<()> {
        *self.cached.guard() = None;
        if let Some(token) = self.store.token() {
            self.store.forget_account(&token)?;
        }
        self.store.forget()
    }

    /// Makes a saved account the current one.
    pub fn switch_to(&self, account: &SavedAccount) -> Result<()> {
        self.store.save_token(&account.token)
    }

    /// The saved accounts other than the current one.
    pub fn other_accounts(&self) -> Vec<SavedAccount> {
        let token = self.store.token();
        self.store.accounts().into_iter().filter(|account| Some(&account.token) != token.as_ref()).collect()
    }

    /// The saved account after the current one, wrapping around, for a key that steps through them.
    pub fn next_account(&self) -> Option<SavedAccount> {
        next_account(self.store.accounts(), self.store.token().as_deref())
    }
}

fn next_account(accounts: Vec<SavedAccount>, token: Option<&str>) -> Option<SavedAccount> {
    let current = accounts.iter().position(|account| Some(account.token.as_str()) == token);
    let start = current.map_or(0, |index| index + 1);
    accounts.into_iter().cycle().skip(start).take(1).find(|account| Some(account.token.as_str()) != token)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn steps_through_saved_accounts_and_wraps_around() {
        let accounts: Vec<SavedAccount> =
            ["a", "b", "c"].map(|token| SavedAccount { token: token.into(), ..SavedAccount::default() }).to_vec();
        let next = |token| next_account(accounts.clone(), token).map(|account| account.token);
        assert_eq!(next(Some("a")).as_deref(), Some("b"));
        assert_eq!(next(Some("c")).as_deref(), Some("a"));
        assert_eq!(next(None).as_deref(), Some("a"));
        assert_eq!(next_account(accounts[..1].to_vec(), Some("a")), None);
    }
}
