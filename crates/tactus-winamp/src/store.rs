use crate::winamp::Winamp;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use tactus_api::Quality;
use tactus_api::error::Result;
use tactus_stream::download::{DEFAULT_PARALLEL, Index, MAX_PARALLEL, Patterns};

const FOLDER: &str = "tactus-yandex";
const POSITIONS_LIMIT: usize = 200;

tactus_api::listed_enum! {
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
    #[serde(rename_all = "lowercase")]
    pub enum Language {
        #[default]
        Automatic,
        English,
        Russian,
        Georgian,
    }
}

impl Language {
    pub fn code(self) -> Option<&'static str> {
        match self {
            Language::Automatic => None,
            Language::English => Some("en"),
            Language::Russian => Some("ru"),
            Language::Georgian => Some("ka"),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub quality: Quality,
    pub language: Language,
    /// The My Wave settings, as the seeds that go with My Wave when it starts.
    pub wave_seeds: Vec<String>,
    /// Where downloads go; empty for a Yandex Music folder in Music.
    pub download_folder: String,
    pub download_quality: Option<Quality>,
    pub download_patterns: Patterns,
    pub download_parallel: u8,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            quality: Quality::default(),
            language: Language::default(),
            wave_seeds: Vec::new(),
            download_folder: String::new(),
            download_quality: None,
            download_patterns: Patterns::default(),
            download_parallel: DEFAULT_PARALLEL as u8,
        }
    }
}

impl Settings {
    pub fn download_quality(&self) -> Quality {
        self.download_quality.unwrap_or(self.quality)
    }

    pub fn parallel_downloads(&self) -> usize {
        usize::from(self.download_parallel).clamp(1, MAX_PARALLEL)
    }
}

/// An account the plugins signed in to, kept so the listener can switch back to it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct SavedAccount {
    pub id: String,
    pub name: String,
    pub token: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Store {
    dir: PathBuf,
}

impl Store {
    pub fn new(dir: PathBuf) -> Self {
        Self { dir }
    }

    pub fn locate(winamp: Winamp) -> Self {
        let base = winamp
            .ini_directory()
            .or_else(|| std::env::var_os("APPDATA").map(|appdata| Path::new(&appdata).join("Winamp")))
            .unwrap_or_else(std::env::temp_dir);
        Self::new(base.join("Plugins").join(FOLDER))
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    pub fn path(&self, name: &str) -> PathBuf {
        self.dir.join(name)
    }

    fn write(&self, name: &str, contents: &[u8]) -> Result<()> {
        std::fs::create_dir_all(&self.dir)?;
        std::fs::write(self.path(name), contents)?;
        Ok(())
    }

    pub fn token(&self) -> Option<String> {
        let token = std::fs::read_to_string(self.path("token")).ok()?;
        let token = token.trim();
        (!token.is_empty()).then(|| token.to_owned())
    }

    pub fn save_token(&self, token: &str) -> Result<()> {
        self.write("token", token.as_bytes())
    }

    pub fn forget(&self) -> Result<()> {
        match std::fs::remove_file(self.path("token")) {
            Err(error) if error.kind() != std::io::ErrorKind::NotFound => Err(error.into()),
            _ => Ok(()),
        }
    }

    pub fn accounts(&self) -> Vec<SavedAccount> {
        std::fs::read(self.path("accounts.json"))
            .ok()
            .and_then(|data| serde_json::from_slice(&data).ok())
            .unwrap_or_default()
    }

    fn save_accounts(&self, accounts: &[SavedAccount]) -> Result<()> {
        self.write("accounts.json", &serde_json::to_vec_pretty(accounts)?)
    }

    /// Adds the account, or updates its name and token when it is already known.
    pub fn remember_account(&self, account: SavedAccount) -> Result<()> {
        let mut accounts = self.accounts();
        match accounts.iter_mut().find(|known| known.id == account.id) {
            Some(known) if *known == account => return Ok(()),
            Some(known) => *known = account,
            None => accounts.push(account),
        }
        self.save_accounts(&accounts)
    }

    pub fn forget_account(&self, token: &str) -> Result<()> {
        let mut accounts = self.accounts();
        let count = accounts.len();
        accounts.retain(|account| account.token != token);
        if accounts.len() == count {
            return Ok(());
        }
        self.save_accounts(&accounts)
    }

    fn positions(&self) -> Vec<(String, u64)> {
        std::fs::read(self.path("positions.json"))
            .ok()
            .and_then(|data| serde_json::from_slice(&data).ok())
            .unwrap_or_default()
    }

    /// Where listening stopped in a podcast episode or audiobook chapter.
    pub fn position(&self, id: &str) -> Option<u64> {
        self.positions().into_iter().find(|(known, _)| known == id).map(|(_, position)| position)
    }

    /// Saves listening positions, newest last, keeping only the most recent ones. A position of 0 forgets the track.
    pub fn save_positions(&self, changes: impl IntoIterator<Item = (String, u64)>) -> Result<()> {
        let mut positions = self.positions();
        for (id, position) in changes {
            positions.retain(|(known, _)| *known != id);
            if position > 0 {
                positions.push((id, position));
            }
        }
        let excess = positions.len().saturating_sub(POSITIONS_LIMIT);
        positions.drain(..excess);
        self.write("positions.json", &serde_json::to_vec(&positions)?)
    }

    pub fn settings(&self) -> Settings {
        std::fs::read(self.path("settings.json"))
            .ok()
            .and_then(|data| serde_json::from_slice(&data).ok())
            .unwrap_or_default()
    }

    pub fn save_settings(&self, settings: &Settings) -> Result<()> {
        self.write("settings.json", &serde_json::to_vec_pretty(settings)?)
    }

    pub fn update_settings(&self, change: impl FnOnce(&mut Settings)) -> Result<()> {
        let mut settings = self.settings();
        change(&mut settings);
        self.save_settings(&settings)
    }

    pub fn downloads(&self) -> Index {
        let mut index: Index = std::fs::read(self.path("downloads.json"))
            .ok()
            .and_then(|data| serde_json::from_slice(&data).ok())
            .unwrap_or_default();
        index.retain_existing();
        index
    }

    pub fn save_downloads(&self, index: &Index) -> Result<()> {
        self.write("downloads.json", &serde_json::to_vec(index)?)
    }

    pub fn save_playlist(&self, contents: &str) -> Result<PathBuf> {
        self.write("queue.m3u8", contents.as_bytes())?;
        Ok(self.path("queue.m3u8"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_the_token_and_settings_in_its_folder() {
        let dir = std::env::temp_dir().join(format!("tactus-winamp-store-{}", std::process::id()));
        let store = Store::new(dir.clone());
        assert_eq!(store.token(), None);
        store.save_token(" secret \n").unwrap();
        assert_eq!(store.token().as_deref(), Some("secret"));
        let seeds = vec!["settingMoodEnergy:calm".to_owned()];
        let saved = Settings {
            quality: Quality::Normal,
            language: Language::Georgian,
            wave_seeds: seeds.clone(),
            ..Settings::default()
        };
        store.save_settings(&saved).unwrap();
        store.update_settings(|settings| settings.quality = Quality::High).unwrap();
        assert_eq!(
            store.settings(),
            Settings { quality: Quality::High, language: Language::Georgian, wave_seeds: seeds, ..Settings::default() }
        );
        let old: Settings = serde_json::from_str(r#"{"quality": "normal"}"#).unwrap();
        assert_eq!((old.download_quality(), old.parallel_downloads()), (Quality::Normal, DEFAULT_PARALLEL));
        assert_eq!(old.download_patterns, Patterns::default());
        let mut index = Index::default();
        let file = dir.join("song.mp3");
        std::fs::write(&file, "x").unwrap();
        index.add("liked", &tactus_api::Track { id: "1".into(), ..tactus_api::Track::default() }, &file);
        store.save_downloads(&index).unwrap();
        assert!(store.downloads().has("1"));
        std::fs::remove_file(&file).unwrap();
        assert!(!store.downloads().has("1"));
        store.forget().unwrap();
        store.forget().unwrap();
        assert_eq!(store.token(), None);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn remembers_each_account_once_and_forgets_it_by_token() {
        let dir = std::env::temp_dir().join(format!("tactus-winamp-accounts-{}", std::process::id()));
        let store = Store::new(dir.clone());
        let account = |id: &str, token: &str| SavedAccount { id: id.into(), name: id.into(), token: token.into() };
        store.remember_account(account("1", "a")).unwrap();
        store.remember_account(account("2", "b")).unwrap();
        store.remember_account(account("1", "c")).unwrap();
        assert_eq!(store.accounts(), [account("1", "c"), account("2", "b")]);
        store.forget_account("c").unwrap();
        assert_eq!(store.accounts(), [account("2", "b")]);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn keeps_the_latest_positions_and_forgets_finished_ones() {
        let dir = std::env::temp_dir().join(format!("tactus-winamp-positions-{}", std::process::id()));
        let store = Store::new(dir.clone());
        store.save_positions((0..POSITIONS_LIMIT as u64 + 1).map(|id| (id.to_string(), id + 1))).unwrap();
        assert_eq!(store.position("0"), None);
        assert_eq!(store.position("1"), Some(2));
        store.save_positions([("1".to_owned(), 0)]).unwrap();
        assert_eq!(store.position("1"), None);
        std::fs::remove_dir_all(dir).unwrap();
    }
}
