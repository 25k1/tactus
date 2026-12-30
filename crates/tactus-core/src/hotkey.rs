use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

tactus_api::listed_enum! {
    #[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
    #[serde(rename_all = "camelCase")]
    pub enum GlobalAction {
        PlayPause,
        Stop,
        Next,
        Previous,
        SeekForward,
        SeekBack,
        VolumeUp,
        VolumeDown,
        Like,
        Dislike,
        Wave,
        NowPlaying,
        ShowWindow,
        Voice,
    }
}

impl GlobalAction {
    pub fn default_key(self) -> &'static str {
        match self {
            GlobalAction::PlayPause => "Ctrl+Alt+Shift+P",
            GlobalAction::Stop => "Ctrl+Alt+Shift+S",
            GlobalAction::Next => "Ctrl+Alt+Shift+Right",
            GlobalAction::Previous => "Ctrl+Alt+Shift+Left",
            GlobalAction::SeekForward => "Ctrl+Alt+Shift+PageDown",
            GlobalAction::SeekBack => "Ctrl+Alt+Shift+PageUp",
            GlobalAction::VolumeUp => "Ctrl+Alt+Shift+Up",
            GlobalAction::VolumeDown => "Ctrl+Alt+Shift+Down",
            GlobalAction::Like => "Ctrl+Alt+Shift+L",
            GlobalAction::Dislike => "Ctrl+Alt+Shift+D",
            GlobalAction::Wave => "Ctrl+Alt+Shift+M",
            GlobalAction::NowPlaying => "Ctrl+Alt+Shift+I",
            GlobalAction::ShowWindow => "Ctrl+Alt+Shift+W",
            GlobalAction::Voice => "Ctrl+Alt+Shift+Space",
        }
    }

    pub fn repeats(self) -> bool {
        matches!(
            self,
            GlobalAction::VolumeUp | GlobalAction::VolumeDown | GlobalAction::SeekForward | GlobalAction::SeekBack
        )
    }

    pub fn key_in(self, bindings: &BTreeMap<GlobalAction, String>) -> Option<String> {
        let key = bindings.get(&self).map_or(self.default_key(), String::as_str);
        (!key.is_empty()).then(|| key.to_owned())
    }

    pub fn defaults() -> BTreeMap<GlobalAction, String> {
        Self::ALL.into_iter().map(|action| (action, action.default_key().to_owned())).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::keys::KeyChord;

    #[test]
    fn only_continuous_actions_repeat_while_held() {
        assert!(GlobalAction::VolumeUp.repeats() && GlobalAction::SeekBack.repeats());
        assert!(!GlobalAction::PlayPause.repeats() && !GlobalAction::Like.repeats());
    }

    #[test]
    fn every_default_parses() {
        for action in GlobalAction::ALL {
            assert!(KeyChord::parse(action.default_key()).and_then(KeyChord::hotkey).is_some(), "{action:?}");
        }
    }
}
