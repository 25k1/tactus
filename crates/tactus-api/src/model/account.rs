#[derive(Clone, Debug, Default, PartialEq)]
pub struct Account {
    pub id: String,
    pub login: String,
    pub name: String,
    pub has_plus: bool,
}

/// What the service knows about the account, shown on request.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct AccountDetails {
    pub name: String,
    pub login: String,
    pub region: String,
    pub plus: bool,
    /// The date the subscription runs until, `YYYY-MM-DD`.
    pub subscription_until: String,
    pub renews: bool,
    pub child: bool,
    pub available: bool,
    pub alerts: Vec<String>,
}

/// Who invites the listener into a family subscription.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct FamilyInvite {
    pub name: String,
    pub has_plus: bool,
}

crate::listed_enum! {
    #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
    pub enum AccountOption {
        ExplicitForbidden,
        ChildMode,
        AutoPlayRadio,
        PublicCollection,
        AddToPlaylistTop,
        SyncQueue,
        ReduceAiContent,
    }
}

impl AccountOption {
    pub fn key(self) -> &'static str {
        match self {
            AccountOption::ExplicitForbidden => "explicitForbidden",
            AccountOption::ChildMode => "childModEnabled",
            AccountOption::AutoPlayRadio => "autoPlayRadio",
            AccountOption::PublicCollection => "userMusicVisibility",
            AccountOption::AddToPlaylistTop => "addNewTrackOnPlaylistTop",
            AccountOption::SyncQueue => "syncQueueEnabled",
            AccountOption::ReduceAiContent => "aiContentReductionEnabled",
        }
    }

    pub fn encode(self, enabled: bool) -> &'static str {
        match (self, enabled) {
            (AccountOption::PublicCollection, true) => "PUBLIC",
            (AccountOption::PublicCollection, false) => "PRIVATE",
            (_, true) => "true",
            (_, false) => "false",
        }
    }
}

pub type AccountSettings = Vec<(AccountOption, bool)>;
