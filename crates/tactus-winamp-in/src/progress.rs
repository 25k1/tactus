//! Listening positions in podcast episodes and audiobooks, kept on disk and with Yandex Music.

use crate::library;
use std::sync::atomic::{AtomicBool, Ordering};
use tactus_api::{StreamProgress, Track};
use tactus_winamp::log;

/// How close to the end a position counts as finished rather than somewhere to resume.
const END_MARGIN_MS: u64 = 15_000;

static SYNCED: AtomicBool = AtomicBool::new(false);

fn finished(position_ms: u64, length_ms: u64) -> bool {
    length_ms > 0 && position_ms + END_MARGIN_MS >= length_ms
}

fn resume_from(saved: Option<u64>, length_ms: u64) -> u64 {
    saved.filter(|position| !finished(*position, length_ms)).unwrap_or(0)
}

/// Loads the positions the account saved on other devices, once per Winamp session.
fn sync() {
    if SYNCED.swap(true, Ordering::AcqRel) {
        return;
    }
    let Some(store) = library::store() else {
        return;
    };
    let synced = library::service().and_then(|service| service.sync_progress(""));
    let streams = match synced {
        Ok(sync) => sync.streams,
        Err(error) => return log::write(format_args!("progress sync: {error}")),
    };
    let positions = streams.into_iter().map(|stream| {
        let position = if stream.finished { 0 } else { stream.position_ms };
        (stream.track_id, position)
    });
    if let Err(error) = store.save_positions(positions) {
        log::write(&error);
    }
}

/// Where to start an episode, or 0 for music and for episodes listened to the end. Runs on the playback thread.
pub(crate) fn resume_at(track: &Track) -> u64 {
    if !track.episode {
        return 0;
    }
    sync();
    resume_from(library::store().and_then(|store| store.position(&track.id)), track.duration_ms)
}

/// Remembers where an episode stopped, here and with Yandex Music.
pub(crate) fn save(track: Track, position_ms: u64) {
    if !track.episode {
        return;
    }
    tactus_net::spawn_blocking(move || {
        let done = finished(position_ms, track.duration_ms);
        let kept = if done { 0 } else { position_ms };
        if let Some(store) = library::store()
            && let Err(error) = store.save_positions([(track.id.clone(), kept)])
        {
            log::write(&error);
        }
        let progress = StreamProgress { track_id: track.id, position_ms, length_ms: track.duration_ms, finished: done };
        if let Err(error) = library::service().and_then(|service| service.save_progress(&progress)) {
            log::write(format_args!("progress save: {error}"));
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resumes_unless_the_episode_was_heard_to_the_end() {
        assert_eq!(resume_from(Some(60_000), 600_000), 60_000);
        assert_eq!(resume_from(Some(590_000), 600_000), 0);
        assert_eq!(resume_from(None, 600_000), 0);
        assert_eq!(resume_from(Some(60_000), 0), 60_000);
    }
}
