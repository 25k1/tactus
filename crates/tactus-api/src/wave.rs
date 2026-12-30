use crate::{Track, WaveBatch, WaveOption, WaveSetting, WaveSettings};
use std::collections::{HashMap, HashSet};

pub const CHARACTERS: [&str; 3] =
    ["settingDiversity:favorite", "settingDiversity:discover", "settingDiversity:popular"];
pub const MOODS: [&str; 4] =
    ["settingMoodEnergy:active", "settingMoodEnergy:fun", "settingMoodEnergy:calm", "settingMoodEnergy:sad"];
pub const LANGUAGES: [&str; 3] =
    ["settingLanguage:russian", "settingLanguage:not-russian", "settingLanguage:without-words"];

fn setting<const N: usize>(
    text: &impl Fn(&str) -> String,
    key: &str,
    name: &str,
    labels: [&str; N],
    seeds: [&str; N],
) -> WaveSetting {
    let any = WaveOption { name: text("wave-any"), seed: String::new(), any: true };
    let options = labels.into_iter().zip(seeds).map(|(label, seed)| WaveOption {
        name: text(label),
        seed: seed.to_owned(),
        any: false,
    });
    WaveSetting { key: key.to_owned(), name: text(name), options: options.chain(std::iter::once(any)).collect() }
}

/// The My Wave settings to offer, or a built-in set named with `text` when the service sent none.
pub fn wave_settings_or_built_in(options: Option<&WaveSettings>, text: impl Fn(&str) -> String) -> Vec<WaveSetting> {
    if let Some(settings) = options.map(|options| &options.settings).filter(|settings| !settings.is_empty()) {
        return settings.clone();
    }
    vec![
        setting(&text, "diversity", "wave-character", ["wave-favorite", "wave-discover", "wave-popular"], CHARACTERS),
        setting(&text, "moodEnergy", "wave-mood", ["wave-active", "wave-fun", "wave-calm", "wave-sad"], MOODS),
        setting(&text, "language", "wave-language", ["wave-russian", "wave-foreign", "wave-instrumental"], LANGUAGES),
    ]
}

/// The option of `setting` that `seeds` picked, or else its "any" option.
pub fn chosen_option(setting: &WaveSetting, seeds: &[String]) -> usize {
    let saved = setting.options.iter().position(|option| !option.any && seeds.contains(&option.seed));
    saved.or_else(|| setting.options.iter().position(|option| option.any)).unwrap_or_default()
}

/// The seeds that the options chosen for each setting stand for.
pub fn chosen_seeds(settings: &[WaveSetting], chosen: impl IntoIterator<Item = usize>) -> Vec<String> {
    settings
        .iter()
        .zip(chosen)
        .filter_map(|(setting, index)| setting.options.get(index))
        .filter(|option| !option.any && !option.seed.is_empty())
        .map(|option| option.seed.clone())
        .collect()
}

#[derive(Clone, Debug, PartialEq)]
struct Accepted {
    batch: String,
    album: String,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct WaveTracks {
    latest: String,
    accepted: HashMap<String, Accepted>,
    order: Vec<String>,
}

impl WaveTracks {
    pub fn accept(&mut self, batch: WaveBatch, disliked: &HashSet<String>) -> Vec<Track> {
        if !batch.batch.is_empty() {
            self.latest.clone_from(&batch.batch);
        }
        let mut fresh = Vec::new();
        for track in batch.tracks {
            if disliked.contains(&track.id) || self.accepted.contains_key(&track.id) {
                continue;
            }
            let accepted = Accepted { batch: batch.batch.clone(), album: track.album_id.clone() };
            self.accepted.insert(track.id.clone(), accepted);
            self.order.push(track.id.clone());
            fresh.push(track);
        }
        fresh
    }

    pub fn contains(&self, track_id: &str) -> bool {
        self.accepted.contains_key(track_id)
    }

    pub fn latest_batch(&self) -> &str {
        &self.latest
    }

    pub fn batch_of(&self, track_id: &str) -> String {
        self.accepted.get(track_id).map_or_else(|| self.latest.clone(), |accepted| accepted.batch.clone())
    }

    pub fn qualified_id(&self, track_id: &str) -> String {
        match self.accepted.get(track_id) {
            Some(accepted) if !accepted.album.is_empty() => format!("{track_id}:{}", accepted.album),
            _ => track_id.to_owned(),
        }
    }

    pub fn recent(&self, limit: usize) -> Vec<String> {
        self.order[self.order.len().saturating_sub(limit)..].to_vec()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn language() -> WaveSetting {
        let option = |seed: &str, any: bool| WaveOption { name: seed.into(), seed: seed.into(), any };
        WaveSetting {
            key: "language".into(),
            name: "Language".into(),
            options: vec![option("settingLanguage:russian", false), option("settingLanguage:any", true)],
        }
    }

    #[test]
    fn selects_the_saved_option_or_any() {
        assert_eq!(chosen_option(&language(), &["settingLanguage:russian".into()]), 0);
        assert_eq!(chosen_option(&language(), &[]), 1);
    }

    #[test]
    fn any_option_adds_no_seed() {
        let settings = wave_settings_or_built_in(None, str::to_owned);
        assert_eq!(settings.len(), 3);
        assert_eq!(chosen_seeds(&settings, [1, 4, 0]), ["settingDiversity:discover", "settingLanguage:russian"]);
        let sent = WaveSettings { settings: vec![language()], ..WaveSettings::default() };
        assert_eq!(wave_settings_or_built_in(Some(&sent), str::to_owned), [language()]);
    }
    use crate::fake::tracks;

    fn batch(batch: &str, ids: &[&str]) -> WaveBatch {
        WaveBatch { session: "s".into(), batch: batch.into(), tracks: tracks(ids) }
    }

    #[test]
    fn remembers_the_batch_each_track_came_from() {
        let mut wave = WaveTracks::default();
        let disliked: HashSet<String> = ["b".to_owned()].into();
        assert_eq!(wave.accept(batch("1", &["a", "b", "c"]), &disliked).len(), 2);
        assert!(wave.accept(batch("2", &["a", "c", "d"]), &disliked).iter().all(|track| track.id == "d"));
        assert_eq!((wave.batch_of("a"), wave.batch_of("d")), ("1".into(), "2".into()));
        assert_eq!(wave.batch_of("unknown"), "2");
        assert_eq!(wave.latest_batch(), "2");
        assert!(wave.contains("c") && !wave.contains("b"));
    }

    #[test]
    fn keeps_the_latest_batch_when_a_batch_has_no_id() {
        let mut wave = WaveTracks::default();
        wave.accept(batch("1", &["a"]), &HashSet::new());
        wave.accept(batch("", &["b"]), &HashSet::new());
        assert_eq!(wave.latest_batch(), "1");
    }

    #[test]
    fn lists_recent_tracks_and_qualified_ids() {
        let mut wave = WaveTracks::default();
        wave.accept(batch("1", &["a", "b", "c"]), &HashSet::new());
        assert_eq!(wave.recent(2), ["b", "c"]);
        assert_eq!(wave.qualified_id("a"), "a:70");
        assert_eq!(wave.qualified_id("zzz"), "zzz");
    }
}
