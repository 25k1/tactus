use crate::{Track, WaveBatch};
use std::collections::{HashMap, HashSet};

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
