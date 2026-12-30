use super::*;
use std::collections::BTreeMap;
use tactus_core::keys::KeyChord;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Binding {
    Command(Command),
    Section(Section),
}

impl Binding {
    pub(crate) fn all() -> Vec<Binding> {
        Command::ALL
            .into_iter()
            .filter(|command| !matches!(command, Command::ToggleWindow | Command::ShowWindow))
            .map(Binding::Command)
            .chain(Section::ALL.into_iter().map(Binding::Section))
            .collect()
    }

    pub(crate) fn name(self) -> String {
        match self {
            Binding::Command(command) => format!("{command:?}"),
            Binding::Section(section) => format!("Go{section:?}"),
        }
    }

    pub(crate) fn label(self) -> String {
        match self {
            Binding::Command(command) => plain(&command.label()),
            Binding::Section(section) => section.label(),
        }
    }

    pub(crate) fn default_key(self) -> Option<&'static str> {
        match self {
            Binding::Command(command) => command.default_key(),
            Binding::Section(section) => Some(section.shortcut()),
        }
    }

    pub(crate) fn menu_id(self) -> MenuId {
        match self {
            Binding::Command(command) => MenuId::Command(command),
            Binding::Section(section) => MenuId::Section(section),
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
    }
}
