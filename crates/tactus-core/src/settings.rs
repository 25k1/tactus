use crate::announce::Announcement;
use crate::audio::{BANDS, Gains};
use crate::hotkey::GlobalAction;
use crate::player::queue::Repeat;
use crate::voice::VoiceSettings;
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::LazyLock;
use tactus_api::Quality;
use tactus_api::error::Result;
use tactus_api::proxy::Proxy;
use tactus_stream::download::{DEFAULT_PARALLEL, MAX_PARALLEL, Patterns};

pub const DEFAULT_REMOTE_PORT: u16 = 9420;
pub const MIN_SPEED: f32 = 0.5;
pub const MAX_SPEED: f32 = 2.0;
pub const SPEED_PRECISION: f32 = 0.05;
pub const MAX_CROSSFADE: u8 = 12;
pub const DEFAULT_TRACK_FORMAT: &str = "{title} — {artist}";
const OLD_DEFAULT_DOWNLOAD_TEMPLATE: &str = "{artist}/{album}/{number} {title}";

tactus_api::listed_enum! {
    #[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
    #[serde(rename_all = "camelCase")]
    pub enum Column {
        Title,
        Artist,
        Details,
        Duration,
    }
}

tactus_api::listed_enum! {
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
    #[serde(rename_all = "camelCase")]
    pub enum Theme {
        #[default]
        System,
        Light,
        Dark,
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub language: Option<String>,
    pub theme: Theme,
    pub volume: u8,
    pub speed: f32,
    pub spoken_speed: f32,
    pub normalize: bool,
    pub crossfade: u8,
    pub equalizer: bool,
    pub equalizer_gains: Gains,
    pub repeat: Repeat,
    pub shuffle: bool,
    pub stream_quality: Quality,
    pub output_device: String,
    pub continue_with_wave: bool,
    pub wave_seeds: Vec<String>,
    pub sync_queue: bool,
    pub tray: bool,
    pub minimize_to_tray: bool,
    pub start_minimized: bool,
    pub autostart: bool,
    pub open_links: bool,
    pub resume_session: bool,
    pub autoplay: bool,
    pub media_controls: bool,
    pub notifications: bool,
    pub check_updates: bool,
    pub columns: Vec<Column>,
    pub compact_player: bool,
    pub hide_played: bool,
    pub episode_notifications: bool,
    pub ynison: bool,
    /// Ask Ynison not to send other devices' events while this one is not playing.
    pub ynison_quiet: bool,
    pub device_id: String,
    pub device_name: String,
    pub voice: VoiceSettings,
    pub app_keys: BTreeMap<String, String>,
    pub muted_announcements: BTreeSet<Announcement>,
    pub track_format: String,
    pub sound_cues: bool,
    pub global_hotkeys: bool,
    pub hotkeys: BTreeMap<GlobalAction, String>,
    pub download_dir: String,
    pub download_quality: Quality,
    #[serde(skip_serializing)]
    pub download_template: String,
    pub download_patterns: Patterns,
    pub download_parallel: u8,
    pub embed_cover: bool,
    pub remote_enabled: bool,
    pub remote_port: u16,
    pub remote_token: String,
    pub proxy: Proxy,
    pub concert_location: Option<tactus_api::ConcertLocation>,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            language: None,
            theme: Theme::System,
            volume: 100,
            speed: 1.0,
            spoken_speed: 1.0,
            normalize: true,
            crossfade: 0,
            equalizer: false,
            equalizer_gains: [0.0; BANDS],
            repeat: Repeat::Off,
            shuffle: false,
            stream_quality: Quality::High,
            output_device: String::new(),
            continue_with_wave: true,
            wave_seeds: Vec::new(),
            sync_queue: false,
            tray: true,
            minimize_to_tray: true,
            start_minimized: false,
            autostart: false,
            open_links: false,
            resume_session: true,
            autoplay: false,
            media_controls: true,
            notifications: false,
            check_updates: true,
            columns: Column::ALL.to_vec(),
            compact_player: false,
            hide_played: false,
            episode_notifications: false,
            ynison: false,
            ynison_quiet: false,
            device_id: String::new(),
            device_name: String::new(),
            voice: VoiceSettings::default(),
            app_keys: BTreeMap::new(),
            muted_announcements: Announcement::muted_by_default(),
            track_format: DEFAULT_TRACK_FORMAT.to_owned(),
            sound_cues: true,
            global_hotkeys: true,
            hotkeys: GlobalAction::defaults(),
            download_dir: String::new(),
            download_quality: Quality::Lossless,
            download_template: String::new(),
            download_patterns: Patterns::default(),
            download_parallel: DEFAULT_PARALLEL as u8,
            embed_cover: true,
            remote_enabled: false,
            remote_port: DEFAULT_REMOTE_PORT,
            remote_token: String::new(),
            proxy: Proxy::default(),
            concert_location: None,
        }
    }
}

pub fn round_speed(speed: f32) -> f32 {
    (speed.clamp(MIN_SPEED, MAX_SPEED) / SPEED_PRECISION).round() * SPEED_PRECISION
}

fn merge_changes(base: &serde_json::Value, edited: &serde_json::Value, target: &mut serde_json::Value) {
    match (base, edited, target) {
        (serde_json::Value::Object(base), serde_json::Value::Object(edited), serde_json::Value::Object(target)) => {
            for (key, value) in edited {
                match (base.get(key), target.get_mut(key)) {
                    (Some(before), Some(current)) => merge_changes(before, value, current),
                    (before, _) if before != Some(value) => {
                        target.insert(key.clone(), value.clone());
                    }
                    _ => {}
                }
            }
        }
        (base, edited, target) if base != edited => *target = edited.clone(),
        _ => {}
    }
}

impl Settings {
    pub fn rebase(&mut self, base: &Settings, edited: &Settings) -> serde_json::Result<()> {
        let mut current = serde_json::to_value(&*self)?;
        merge_changes(&serde_json::to_value(base)?, &serde_json::to_value(edited)?, &mut current);
        *self = serde_json::from_value(current)?;
        Ok(())
    }

    pub fn load() -> Self {
        let mut settings: Settings = read_json("settings.json").unwrap_or_default();
        settings.language = settings.language.and_then(|language| normalize_language(&language));
        settings.volume = settings.volume.min(100);
        settings.speed = round_speed(settings.speed);
        settings.spoken_speed = round_speed(settings.spoken_speed);
        settings.voice.clamp();
        settings.crossfade = settings.crossfade.min(MAX_CROSSFADE);
        settings.adopt_old_download_template();
        settings.download_parallel = settings.download_parallel.clamp(1, MAX_PARALLEL as u8);
        settings
    }

    fn adopt_old_download_template(&mut self) {
        let old = std::mem::take(&mut self.download_template);
        let old = old.trim();
        if !old.is_empty() && old != OLD_DEFAULT_DOWNLOAD_TEMPLATE {
            old.clone_into(&mut self.download_patterns.tracks);
            old.clone_into(&mut self.download_patterns.album);
        }
    }

    pub fn save(&self) -> Result<()> {
        write_json("settings.json", self)
    }

    pub fn speed_for(&self, spoken: bool) -> f32 {
        if spoken { self.spoken_speed } else { self.speed }
    }

    pub fn active_equalizer(&self) -> Gains {
        if self.equalizer { self.equalizer_gains } else { [0.0; BANDS] }
    }

    pub fn download_folder(&self) -> PathBuf {
        match self.download_dir.trim() {
            "" => app_dir().join("Downloads"),
            folder => app_dir().join(folder),
        }
    }
}

pub fn normalize_language(language: &str) -> Option<String> {
    let language = language.trim().to_ascii_lowercase();
    (!language.is_empty() && language.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_'))
        .then_some(language)
}

pub fn app_dir() -> &'static Path {
    static DIR: LazyLock<PathBuf> = LazyLock::new(|| {
        std::env::current_exe()
            .ok()
            .and_then(|exe| exe.parent().map(Path::to_path_buf))
            .unwrap_or_else(|| PathBuf::from("."))
    });
    &DIR
}

pub fn data_dir() -> PathBuf {
    app_dir().join("data")
}

pub fn portable_path(path: &str) -> String {
    Path::new(path).strip_prefix(app_dir()).map_or_else(|_| path.to_owned(), |relative| relative.display().to_string())
}

pub fn read_text(name: &str) -> Option<String> {
    std::fs::read_to_string(data_dir().join(name)).ok()
}

pub fn write_text(name: &str, contents: &str) -> Result<()> {
    let path = data_dir().join(name);
    if let Some(directory) = path.parent() {
        std::fs::create_dir_all(directory)?;
    }
    let temporary = path.with_extension("tmp");
    std::fs::write(&temporary, contents)?;
    std::fs::rename(temporary, path)?;
    Ok(())
}

pub fn read_json<T: DeserializeOwned>(name: &str) -> Option<T> {
    serde_json::from_str(&read_text(name)?).ok()
}

pub fn write_json<T: Serialize>(name: &str, value: &T) -> Result<()> {
    write_text(name, &serde_json::to_string_pretty(value)?)
}

pub fn remove_dir(name: &str) -> Result<()> {
    match std::fs::remove_dir_all(data_dir().join(name)) {
        Err(error) if error.kind() != std::io::ErrorKind::NotFound => Err(error.into()),
        _ => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rebase_keeps_changes_made_while_editing() {
        let base = Settings::default();
        let mut edited = base.clone();
        edited.tray = !base.tray;
        edited.voice.enabled = !base.voice.enabled;
        let mut current = base.clone();
        current.volume = 13;
        current.shuffle = !base.shuffle;
        current.rebase(&base, &edited).unwrap();
        assert_eq!((current.tray, current.voice.enabled), (edited.tray, edited.voice.enabled));
        assert_eq!((current.volume, current.shuffle), (13, !base.shuffle));
    }

    #[test]
    fn rebase_with_no_edits_changes_nothing() {
        let base = Settings::default();
        let mut current = base.clone();
        current.speed = 1.2;
        current.rebase(&base, &base.clone()).unwrap();
        assert!((current.speed - 1.2).abs() < f32::EPSILON);
    }

    #[test]
    fn speeds_round_to_the_nearest_step_within_range() {
        assert!((round_speed(1.23) - 1.25).abs() < 1e-6);
        assert!((round_speed(9.0) - MAX_SPEED).abs() < 1e-6);
        assert!((round_speed(0.1) - MIN_SPEED).abs() < 1e-6);
    }

    #[test]
    fn missing_fields_use_defaults() {
        let settings: Settings = serde_json::from_str(r#"{"volume": 40, "unknown": 1}"#).unwrap();
        assert_eq!(settings.volume, 40);
        assert_eq!(settings.remote_port, DEFAULT_REMOTE_PORT);
        assert_eq!(settings.hotkeys, GlobalAction::defaults());
    }

    #[test]
    fn a_customised_old_download_template_names_tracks_and_albums() {
        let read = |json: &str| {
            let mut settings: Settings = serde_json::from_str(json).unwrap();
            settings.adopt_old_download_template();
            settings
        };
        let custom = read(r#"{"download_template": "{artist} - {title}"}"#);
        assert_eq!(custom.download_patterns.tracks, "{artist} - {title}");
        assert_eq!(custom.download_patterns.album, "{artist} - {title}");
        assert_eq!(custom.download_patterns.playlist, Patterns::default().playlist);
        let old_default = read(r#"{"download_template": "{artist}/{album}/{number} {title}"}"#);
        assert_eq!(old_default.download_patterns, Patterns::default());
        assert!(!serde_json::to_string(&custom).unwrap().contains("download_template"));
    }

    #[test]
    fn settings_round_trip() {
        let settings = Settings::default();
        let text = serde_json::to_string(&settings).unwrap();
        assert_eq!(serde_json::from_str::<Settings>(&text).unwrap(), settings);
    }

    #[test]
    fn keeps_downloads_and_data_next_to_the_executable() {
        let settings = Settings::default();
        assert_eq!(settings.download_folder(), app_dir().join("Downloads"));
        assert_eq!(data_dir(), app_dir().join("data"));
        let inside = app_dir().join("Music").join("Rock");
        let relative = portable_path(&inside.to_string_lossy());
        assert_eq!(Path::new(&relative), Path::new("Music").join("Rock"));
        let custom = Settings { download_dir: relative, ..Settings::default() };
        assert_eq!(custom.download_folder(), inside);
        let outside = std::env::temp_dir().to_string_lossy().into_owned();
        assert_eq!(portable_path(&outside), outside);
        assert_eq!(
            Settings { download_dir: outside.clone(), ..Settings::default() }.download_folder(),
            Path::new(&outside)
        );
    }

    #[test]
    fn normalizes_languages() {
        assert_eq!(normalize_language(" RU \n").as_deref(), Some("ru"));
        assert_eq!(normalize_language("../x"), None);
    }
}
