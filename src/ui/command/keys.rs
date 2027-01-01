use super::*;
use std::collections::BTreeMap;
use tactus_core::keys::KeyChord;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Binding {
    Command(Command),
    Section(Section),
    Account(usize),
}

const ACCOUNT_KEYS: [&str; 9] = [
    "Ctrl+Shift+1",
    "Ctrl+Shift+2",
    "Ctrl+Shift+3",
    "Ctrl+Shift+4",
    "Ctrl+Shift+5",
    "Ctrl+Shift+6",
    "Ctrl+Shift+7",
    "Ctrl+Shift+8",
    "Ctrl+Shift+9",
];

/// Keys that work only in the list, where they cannot clash with typing in a text box.
pub(crate) const LIST_KEYS: [(&str, Command); 3] =
    [("Space", Command::PlayPause), ("Delete", Command::Remove), ("Backspace", Command::Back)];

impl Binding {
    pub(crate) fn all() -> Vec<Binding> {
        Command::ALL
            .into_iter()
            .filter(|command| *command != Command::ToggleWindow)
            .map(Binding::Command)
            .chain(Section::ALL.into_iter().map(Binding::Section))
            .chain((0..ACCOUNT_KEYS.len()).map(Binding::Account))
            .collect()
    }

    pub(crate) fn name(self) -> String {
        match self {
            Binding::Command(command) => format!("{command:?}"),
            Binding::Section(section) => format!("Go{section:?}"),
            Binding::Account(index) => format!("SwitchToAccount{}", index + 1),
        }
    }

    pub(crate) fn label(self) -> String {
        match self {
            Binding::Command(command) => plain(&command.label()),
            Binding::Section(section) => section.label(),
            Binding::Account(index) => {
                let number = index + 1;
                fl!("binding-account", number = number)
            }
        }
    }

    pub(crate) fn default_key(self) -> Option<&'static str> {
        match self {
            Binding::Command(command) => command.default_key(),
            Binding::Section(section) => section.shortcut(),
            Binding::Account(index) => ACCOUNT_KEYS.get(index).copied(),
        }
    }

    pub(crate) fn menu_id(self) -> MenuId {
        match self {
            Binding::Command(command) => MenuId::Command(command),
            Binding::Section(section) => MenuId::Section(section),
            Binding::Account(index) => MenuId::Account(index),
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Keymap(BTreeMap<String, String>);

impl Keymap {
    pub(crate) fn new(overrides: &BTreeMap<String, String>) -> Self {
        Self(overrides.clone())
    }

    pub(crate) fn key(&self, binding: Binding) -> Option<String> {
        match self.0.get(&binding.name()) {
            Some(key) => (!key.is_empty()).then(|| key.clone()),
            None => binding.default_key().map(str::to_owned),
        }
    }

    pub(crate) fn set(&mut self, binding: Binding, key: Option<String>) {
        let key = key.unwrap_or_default();
        if binding.default_key().unwrap_or_default() == key {
            self.0.remove(&binding.name());
        } else {
            self.0.insert(binding.name(), key);
        }
    }

    fn bound_to<'a>(&'a self, key: &'a str) -> impl Iterator<Item = Binding> + 'a {
        Binding::all()
            .into_iter()
            .filter(move |binding| self.key(*binding).is_some_and(|owned| owned.eq_ignore_ascii_case(key)))
    }

    pub(crate) fn owner(&self, key: &str, except: Binding) -> Option<Binding> {
        self.bound_to(key).find(|binding| *binding != except)
    }

    pub(crate) fn binding(&self, key: &str) -> Option<Binding> {
        self.bound_to(key).next()
    }

    pub(crate) fn overrides(&self) -> BTreeMap<String, String> {
        self.0.clone()
    }
}

/// The key shown next to an item action in the context menu, when one runs it on the selected row.
pub(crate) fn action_key(keys: &Keymap, action: ItemAction, default: Option<ItemAction>) -> Option<String> {
    let list_key =
        |command: Command| LIST_KEYS.iter().find(|(_, bound)| *bound == command).map(|(key, _)| (*key).to_owned());
    match action {
        _ if default == Some(action) => Some("Enter".to_owned()),
        ItemAction::MoveUp => keys.key(Binding::Command(Command::MoveUp)),
        ItemAction::MoveDown => keys.key(Binding::Command(Command::MoveDown)),
        ItemAction::RemoveFromQueue | ItemAction::RemoveFromPlaylist | ItemAction::CancelDownload => {
            list_key(Command::Remove)
        }
        _ => None,
    }
}

pub(crate) fn accelerator(text: &str) -> Option<String> {
    KeyChord::parse(text)?.shortcut().map(KeyChord::accelerator)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_keys_are_valid_and_unique() {
        let keys: Vec<&str> = Binding::all().into_iter().filter_map(Binding::default_key).collect();
        for key in &keys {
            assert_eq!(accelerator(key).as_deref(), Some(*key));
        }
        let mut unique = keys.clone();
        unique.sort_unstable();
        unique.dedup();
        assert_eq!(unique.len(), keys.len());
        let mut names: Vec<String> = Binding::all().into_iter().map(Binding::name).collect();
        let count = names.len();
        names.sort();
        names.dedup();
        assert_eq!(names.len(), count);
    }

    #[test]
    fn overrides_replace_clear_and_reset_keys() {
        let mut keymap = Keymap::default();
        let play = Binding::Command(Command::PlayPause);
        keymap.set(play, Some("Ctrl+Shift+Space".into()));
        assert_eq!(keymap.key(play).as_deref(), Some("Ctrl+Shift+Space"));
        assert_eq!(keymap.owner("ctrl+shift+space", Binding::Command(Command::Stop)), Some(play));
        keymap.set(play, None);
        assert_eq!(keymap.key(play), None);
        keymap.set(play, Some("Ctrl+P".into()));
        assert!(keymap.overrides().is_empty());
        assert_eq!(keymap.owner("Ctrl+1", play), Some(Binding::Section(Section::Search)));
        assert_eq!(keymap.binding("ctrl+shift+m"), Some(Binding::Command(Command::MiniPlayer)));
        assert_eq!(keymap.binding("Ctrl+Alt+Shift+F12"), None);
        assert_eq!(keymap.binding("Ctrl+Shift+3"), Some(Binding::Account(2)));
        keymap.set(Binding::Account(0), None);
        assert_eq!(keymap.key(Binding::Account(0)), None);
    }

    #[test]
    fn context_menus_show_the_keys_that_act_on_the_selection() {
        let keymap = Keymap::default();
        assert_eq!(action_key(&keymap, ItemAction::Play, Some(ItemAction::Play)).as_deref(), Some("Enter"));
        assert_eq!(action_key(&keymap, ItemAction::Play, None), None);
        assert_eq!(action_key(&keymap, ItemAction::MoveUp, None).as_deref(), Some("Alt+Up"));
        assert_eq!(action_key(&keymap, ItemAction::RemoveFromQueue, None).as_deref(), Some("Delete"));
        assert_eq!(action_key(&keymap, ItemAction::Like, None), None);
    }
}
