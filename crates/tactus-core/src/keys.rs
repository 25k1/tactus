//! One key-plus-modifiers type for menu shortcuts and global hotkeys.

use std::fmt;

pub const MOD_ALT: u32 = 0x1;
pub const MOD_CONTROL: u32 = 0x2;
pub const MOD_SHIFT: u32 = 0x4;
pub const MOD_WIN: u32 = 0x8;

const MODIFIERS: [(&str, u32); 4] = [("Ctrl", MOD_CONTROL), ("Alt", MOD_ALT), ("Shift", MOD_SHIFT), ("Win", MOD_WIN)];
const MODIFIER_ALIASES: [(&str, u32); 2] = [("Control", MOD_CONTROL), ("Windows", MOD_WIN)];

/// A virtual-key code with its hotkey name, and its menu accelerator name when wx has one.
struct Key {
    code: u32,
    name: &'static str,
    accelerator: Option<&'static str>,
}

const fn key(code: u32, name: &'static str, accelerator: Option<&'static str>) -> Key {
    Key { code, name, accelerator }
}

const NAMED: [Key; 34] = [
    key(0x08, "Backspace", Some("Back")),
    key(0x09, "Tab", Some("Tab")),
    key(0x0D, "Enter", Some("Enter")),
    key(0x13, "Pause", None),
    key(0x1B, "Escape", Some("Escape")),
    key(0x20, "Space", Some("Space")),
    key(0x21, "PageUp", Some("PageUp")),
    key(0x22, "PageDown", Some("PageDown")),
    key(0x23, "End", Some("End")),
    key(0x24, "Home", Some("Home")),
    key(0x25, "Left", Some("Left")),
    key(0x26, "Up", Some("Up")),
    key(0x27, "Right", Some("Right")),
    key(0x28, "Down", Some("Down")),
    key(0x2D, "Insert", Some("Insert")),
    key(0x2E, "Delete", Some("Delete")),
    key(0xAD, "VolumeMute", None),
    key(0xAE, "VolumeDown", None),
    key(0xAF, "VolumeUp", None),
    key(0xB0, "MediaNext", None),
    key(0xB1, "MediaPrevious", None),
    key(0xB2, "MediaStop", None),
    key(0xB3, "MediaPlayPause", None),
    key(0xBA, "Semicolon", Some(";")),
    key(0xBB, "Plus", Some("=")),
    key(0xBC, "Comma", Some(",")),
    key(0xBD, "Minus", Some("-")),
    key(0xBE, "Period", Some(".")),
    key(0xBF, "Slash", Some("/")),
    key(0xC0, "Backquote", Some("`")),
    key(0xDB, "OpenBracket", Some("[")),
    key(0xDC, "Backslash", Some("\\")),
    key(0xDD, "CloseBracket", Some("]")),
    key(0xDE, "Quote", Some("'")),
];

const KEY_ALIASES: [(&str, u32); 7] =
    [("Back", 0x08), ("Return", 0x0D), ("Esc", 0x1B), ("PgUp", 0x21), ("PgDn", 0x22), ("Del", 0x2E), ("Ins", 0x2D)];

fn named(code: u32) -> Option<&'static Key> {
    NAMED.iter().find(|key| key.code == code)
}

fn code_for(name: &str) -> Option<u32> {
    let upper = name.to_ascii_uppercase();
    if upper.len() == 1 && upper.bytes().all(|byte| byte.is_ascii_alphanumeric()) {
        return upper.bytes().next().map(u32::from);
    }
    if let Some(number) = upper.strip_prefix('F').and_then(|number| number.parse::<u32>().ok()) {
        return (1..=24).contains(&number).then_some(0x6F + number);
    }
    if let Some(digit) = upper.strip_prefix("NUM").and_then(|digit| digit.parse::<u32>().ok()) {
        return (digit <= 9).then_some(0x60 + digit);
    }
    NAMED
        .iter()
        .find(|key| key.name.eq_ignore_ascii_case(name) || key.accelerator == Some(name))
        .map(|key| key.code)
        .or_else(|| KEY_ALIASES.iter().find(|(alias, _)| alias.eq_ignore_ascii_case(name)).map(|(_, code)| *code))
}

fn modifier_for(name: &str) -> Option<u32> {
    MODIFIERS.iter().chain(&MODIFIER_ALIASES).find(|(known, _)| known.eq_ignore_ascii_case(name)).map(|(_, flag)| *flag)
}

fn is_function(code: u32) -> bool {
    (0x70..=0x87).contains(&code)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct KeyChord {
    pub modifiers: u32,
    pub key: u32,
}

impl KeyChord {
    /// The chord for a key pressed while `held` lists Ctrl, Alt, Shift and Win.
    pub fn pressed(held: [bool; 4], key: u32) -> KeyChord {
        let modifiers = MODIFIERS.iter().zip(held).filter(|(_, on)| *on).fold(0, |all, ((_, flag), _)| all | flag);
        KeyChord { modifiers, key }
    }

    /// Reads either form: `Ctrl+Period` as stored for hotkeys or `Ctrl+.` as shown in menus.
    pub fn parse(text: &str) -> Option<KeyChord> {
        let mut modifiers = 0;
        let mut key = None;
        for part in text.split('+').map(str::trim) {
            if part.is_empty() {
                return None;
            }
            match modifier_for(part) {
                Some(flag) => modifiers |= flag,
                None if key.replace(code_for(part)?).is_some() => return None,
                None => {}
            }
        }
        Some(KeyChord { modifiers, key: key? })
    }

    fn key_name(self) -> Option<String> {
        match self.key {
            0x30..=0x39 | 0x41..=0x5A => char::from_u32(self.key).map(String::from),
            0x60..=0x69 => Some(format!("Num{}", self.key - 0x60)),
            code if is_function(code) => Some(format!("F{}", code - 0x6F)),
            code => named(code).map(|key| key.name.to_owned()),
        }
    }

    fn accelerator_key(self) -> Option<String> {
        match self.key {
            0x30..=0x39 | 0x41..=0x5A => char::from_u32(self.key).map(String::from),
            code if is_function(code) => Some(format!("F{}", code - 0x6F)),
            code => named(code).and_then(|key| key.accelerator).map(str::to_owned),
        }
    }

    /// Keeps the chord if Windows can register it as a global hotkey.
    pub fn hotkey(self) -> Option<KeyChord> {
        let standalone = is_function(self.key) || matches!(self.key, 0xAD..=0xB3 | 0x13);
        (self.key_name().is_some() && (self.modifiers != 0 || standalone)).then_some(self)
    }

    /// Keeps the chord if it works as a menu shortcut: no Win key, and a modifier unless it is a function key.
    pub fn shortcut(self) -> Option<KeyChord> {
        let modified = self.modifiers & (MOD_CONTROL | MOD_ALT | MOD_SHIFT) != 0;
        let usable = self.modifiers & MOD_WIN == 0 && (modified || is_function(self.key));
        (usable && self.accelerator_key().is_some()).then_some(self)
    }

    /// The menu accelerator text wx understands, such as `Ctrl+.` or `Alt+Back`.
    pub fn accelerator(self) -> String {
        self.joined(self.accelerator_key().unwrap_or_default())
    }

    fn joined(self, key: String) -> String {
        let mut parts: Vec<String> = MODIFIERS
            .iter()
            .filter(|(_, flag)| self.modifiers & flag != 0)
            .map(|(name, _)| (*name).to_owned())
            .collect();
        parts.push(key);
        parts.join("+")
    }
}

/// The stored hotkey form, such as `Ctrl+Alt+Shift+Period`.
impl fmt::Display for KeyChord {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.joined(self.key_name().unwrap_or_default()))
    }
}

/// The virtual-key code of a punctuation character typed on a US layout.
pub fn punctuation_key(character: char) -> Option<u32> {
    let mut buffer = [0; 4];
    let text: &str = character.encode_utf8(&mut buffer);
    NAMED.iter().find(|key| key.accelerator == Some(text)).map(|key| key.code)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hotkey(text: &str) -> Option<String> {
        KeyChord::parse(text)?.hotkey().map(|chord| chord.to_string())
    }

    fn shortcut(text: &str) -> Option<String> {
        KeyChord::parse(text)?.shortcut().map(KeyChord::accelerator)
    }

    #[test]
    fn parses_and_formats_hotkeys() {
        let chord = KeyChord::parse("ctrl + alt+shift+p").unwrap();
        assert_eq!(chord.modifiers, MOD_CONTROL | MOD_ALT | MOD_SHIFT);
        assert_eq!(chord.key, u32::from(b'P'));
        assert_eq!(chord.to_string(), "Ctrl+Alt+Shift+P");
        assert_eq!(hotkey("Win+F5").as_deref(), Some("Win+F5"));
        assert_eq!(hotkey("Alt+PageDown").as_deref(), Some("Alt+PageDown"));
        assert_eq!(hotkey("MediaPlayPause").as_deref(), Some("MediaPlayPause"));
        assert_eq!(hotkey("Ctrl+.").as_deref(), Some("Ctrl+Period"));
    }

    #[test]
    fn builds_hotkeys_from_pressed_keys() {
        let pressed = |held, key| KeyChord::pressed(held, key).hotkey().map(|chord| chord.to_string());
        assert_eq!(pressed([true, true, true, false], 0xBE).as_deref(), Some("Ctrl+Alt+Shift+Period"));
        assert_eq!(pressed([false; 4], 0xB3).as_deref(), Some("MediaPlayPause"));
        assert_eq!(pressed([false; 4], u32::from(b'K')), None);
        assert_eq!(pressed([true, false, false, false], 0xE2), None);
    }

    #[test]
    fn rejects_unsafe_or_invalid_hotkeys() {
        for invalid in ["P", "Ctrl+P+Q", "Ctrl+Nope", "", "Ctrl+"] {
            assert_eq!(hotkey(invalid), None, "{invalid}");
        }
    }

    #[test]
    fn normalizes_shortcuts() {
        assert_eq!(shortcut("shift+ctrl+k").as_deref(), Some("Ctrl+Shift+K"));
        assert_eq!(shortcut(" Control + pgdn ").as_deref(), Some("Ctrl+PageDown"));
        assert_eq!(shortcut("f7").as_deref(), Some("F7"));
        assert_eq!(shortcut("Alt+,").as_deref(), Some("Alt+,"));
        assert_eq!(shortcut("Ctrl+Period").as_deref(), Some("Ctrl+."));
        assert_eq!(shortcut("Alt+Backspace").as_deref(), Some("Alt+Back"));
        for invalid in ["K", "Ctrl", "Ctrl+K+L", "Ctrl+Nope", "", "Ctrl+", "F25", "Delete", "Win+K", "Ctrl+MediaStop"] {
            assert_eq!(shortcut(invalid), None, "{invalid}");
        }
    }

    #[test]
    fn maps_typed_punctuation() {
        assert_eq!(punctuation_key('.'), Some(0xBE));
        assert_eq!(punctuation_key('\\'), Some(0xDC));
        assert_eq!(punctuation_key('a'), None);
    }

    fn codes() -> Vec<u32> {
        (0x30..=0x39)
            .chain(0x41..=0x5A)
            .chain(0x60..=0x69)
            .chain(0x70..=0x87)
            .chain(NAMED.iter().map(|key| key.code))
            .collect()
    }

    proptest::proptest! {
        #[test]
        fn formatted_chords_parse_back(modifiers in 1u32..16, index in 0usize..1000) {
            let codes = codes();
            let chord = KeyChord { modifiers, key: codes[index % codes.len()] };
            proptest::prop_assert_eq!(KeyChord::parse(&chord.to_string()), Some(chord));
            proptest::prop_assert_eq!(KeyChord::parse(&chord.to_string().to_lowercase()), Some(chord));
            if chord.shortcut().is_some() {
                proptest::prop_assert_eq!(KeyChord::parse(&chord.accelerator()), Some(chord));
            }
        }

        #[test]
        fn parsing_never_panics(text in "\\PC{0,40}") {
            if let Some(chord) = KeyChord::parse(&text).and_then(KeyChord::hotkey) {
                proptest::prop_assert_eq!(KeyChord::parse(&chord.to_string()), Some(chord));
            }
        }
    }
}
