use super::{Profile, SharedProvider};
use crate::accounts::{AccountEntry, AccountList};
use tactus_api::{Destination, ProviderKind};

pub(super) struct AccountSet {
    pub(super) active: Profile,
    others: Vec<Profile>,
    owner: String,
    providers: Vec<SharedProvider>,
}

impl AccountSet {
    pub(super) fn new(providers: Vec<SharedProvider>) -> Self {
        let guest = Profile::new(AccountEntry::default(), providers[0].clone());
        Self { active: guest, others: Vec::new(), owner: String::new(), providers }
    }

    pub(super) fn load(&mut self, list: AccountList) {
        self.owner = list.queue_owner;
        for entry in list.accounts {
            let Some(provider) = self.provider(entry.provider) else {
                continue;
            };
            let mut profile = Profile::new(entry, provider);
            profile.load_session();
            self.replace_active(profile);
        }
        self.activate(&list.active);
        self.keep_owner();
    }

    pub(super) fn provider(&self, kind: ProviderKind) -> Option<SharedProvider> {
        self.providers.iter().find(|provider| provider.kind() == kind).cloned()
    }

    fn iter(&self) -> impl Iterator<Item = &Profile> {
        std::iter::once(&self.active).chain(&self.others)
    }

    pub(super) fn ids(&self) -> Vec<String> {
        self.iter().map(|profile| profile.id().to_owned()).collect()
    }

    fn contains(&self, id: &str) -> bool {
        self.iter().any(|profile| profile.id() == id)
    }

    pub(super) fn owner(&self) -> &str {
        &self.owner
    }

    pub(super) fn take_ownership(&mut self) {
        self.active.id().clone_into(&mut self.owner);
    }

    pub(super) fn is_owner(&self) -> bool {
        self.active.id() == self.owner
    }

    pub(super) fn owner_profile(&self) -> &Profile {
        self.iter().find(|profile| profile.id() == self.owner).unwrap_or(&self.active)
    }

    pub(super) fn saved(&self) -> Vec<&Profile> {
        let mut profiles: Vec<&Profile> = self.iter().filter(|profile| profile.entry.is_saved()).collect();
        profiles.sort_by(|left, right| left.id().cmp(right.id()));
        profiles
    }

    pub(super) fn entries(&self) -> Vec<AccountEntry> {
        self.saved().into_iter().map(|profile| profile.entry.clone()).collect()
    }

    pub(super) fn list(&self) -> AccountList {
        AccountList { accounts: self.entries(), active: self.active.id().to_owned(), queue_owner: self.owner.clone() }
    }

    pub(super) fn destination(&self, link: &str) -> Option<Destination> {
        self.iter()
            .find_map(|profile| profile.provider.destination(link))
            .or_else(|| self.providers.iter().find_map(|provider| provider.destination(link)))
    }

    pub(super) fn activate(&mut self, id: &str) -> bool {
        let Some(index) = self.others.iter().position(|profile| profile.id() == id) else {
            return false;
        };
        std::mem::swap(&mut self.active, &mut self.others[index]);
        true
    }

    pub(super) fn add(&mut self, profile: Profile) {
        self.replace_active(profile);
        self.keep_owner();
    }

    fn replace_active(&mut self, profile: Profile) {
        let previous = std::mem::replace(&mut self.active, profile);
        if previous.entry.is_saved() {
            self.others.push(previous);
        }
    }

    pub(super) fn remove_active(&mut self) -> bool {
        let leaving_owner = self.is_owner();
        self.active = match self.others.pop() {
            Some(next) => next,
            None => Profile::new(AccountEntry::default(), self.active.provider.clone()),
        };
        self.keep_owner();
        leaving_owner
    }

    fn keep_owner(&mut self) {
        if !self.contains(&self.owner) {
            self.owner = self.active.id().to_owned();
        }
    }
}
