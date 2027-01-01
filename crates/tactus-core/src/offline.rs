use crate::download::{Index, Saved};
use crate::settings::{self, app_dir, portable_path};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashSet};
use std::path::Path;
use tactus_api::error::Result;
use tactus_api::{AudioSource, Codec, Track};

const FILE: &str = "downloads.json";

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct StoredFile {
    #[serde(default)]
    collection: String,
    track: Track,
    path: String,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
struct OldStored {
    track: Track,
    path: String,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum Stored {
    Files(Vec<StoredFile>),
    Old(BTreeMap<String, OldStored>),
}

impl Stored {
    fn into_index(self) -> Index {
        let files = match self {
            Stored::Files(files) => files,
            Stored::Old(old) => old
                .into_values()
                .map(|stored| StoredFile { collection: String::new(), track: stored.track, path: stored.path })
                .collect(),
        };
        let saved = files
            .into_iter()
            .map(|file| Saved { collection: file.collection, track: file.track, path: app_dir().join(file.path) })
            .collect();
        Index::new(saved)
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Offline(Index);

impl Offline {
    pub fn load() -> Self {
        let mut index = settings::read_json::<Stored>(FILE).map_or_default(Stored::into_index);
        index.retain_existing();
        Self(index)
    }

    pub fn save(&self) -> Result<()> {
        let files: Vec<StoredFile> = self
            .0
            .entries()
            .iter()
            .map(|saved| StoredFile {
                collection: saved.collection.clone(),
                track: saved.track.clone(),
                path: portable_path(&saved.path.to_string_lossy()),
            })
            .collect();
        settings::write_json(FILE, &files)
    }

    pub fn index_mut(&mut self) -> &mut Index {
        &mut self.0
    }

    pub fn add(&mut self, collection: &str, track: &Track, path: &Path) {
        self.0.add(collection, track, path);
    }

    pub fn has(&self, id: &str) -> bool {
        self.0.has(id)
    }

    pub fn source(&self, id: &str) -> Option<AudioSource> {
        let file = self.0.file(id)?;
        let extension = file.extension().and_then(|extension| extension.to_str()).unwrap_or_default();
        let codec = match extension.to_ascii_lowercase().as_str() {
            "flac" => Codec::Flac,
            "m4a" => Codec::Aac,
            _ => Codec::Mp3,
        };
        Some(AudioSource::new(format!("file:{}", file.display()), codec))
    }

    pub fn stored(&self) -> impl Iterator<Item = &Saved> {
        let mut seen = HashSet::new();
        self.0.entries().iter().filter(move |saved| seen.insert(saved.track.id.as_str()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tactus_api::fake::track;

    #[test]
    fn finds_local_files_for_downloaded_tracks() {
        let folder = std::env::temp_dir().join(format!("tactus-offline-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let (flac, aac) = (folder.join("song.FLAC"), folder.join("episode.m4a"));
        std::fs::write(&flac, b"fLaC").unwrap();
        std::fs::write(&aac, b"aac").unwrap();
        let mut offline = Offline::default();
        offline.add("liked", &track("1"), &flac);
        offline.add("album:7", &track("1"), &folder.join("elsewhere.mp3"));
        offline.add("tracks", &track("2"), &folder.join("missing.mp3"));
        offline.add("tracks", &track("3"), &aac);
        let source = offline.source("1").unwrap();
        assert_eq!((source.codec, source.url.starts_with("file:")), (Codec::Flac, true));
        assert_eq!(offline.source("3").unwrap().codec, Codec::Aac);
        assert!(offline.has("2") && offline.source("2").is_none());
        assert_eq!(offline.stored().count(), 3);
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn reads_the_old_index_and_the_new_one() {
        let old = r#"{"1": {"track": {"id": "1", "title": "Song"}, "path": "Downloads/Song.mp3"}}"#;
        let index = serde_json::from_str::<Stored>(old).unwrap().into_index();
        let saved = &index.entries()[0];
        assert_eq!((saved.collection.as_str(), saved.track.id.as_str()), ("", "1"));
        assert_eq!(saved.path, app_dir().join("Downloads/Song.mp3"));
        let new = r#"[{"collection": "liked", "track": {"id": "2"}, "path": "Downloads/Liked/01 Song.mp3"}]"#;
        let index = serde_json::from_str::<Stored>(new).unwrap().into_index();
        assert_eq!(index.entries()[0].collection, "liked");
    }
}
