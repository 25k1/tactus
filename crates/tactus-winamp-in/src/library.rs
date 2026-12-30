use std::collections::{HashMap, HashSet};
use std::sync::{Arc, LazyLock, Mutex, OnceLock};
use std::time::{Duration, Instant};
use tactus_api::error::{Error, Result};
use tactus_api::sync::Guard;
use tactus_api::{
    AudioSource, Codec, Play, PlayContext, PlayEnd, Quality, Service, StreamEvent, Track, fm_parts, is_generated,
    is_live,
};
use tactus_stream::Buffer;
use tactus_winamp::{Connection, Store, log, tracks};

static CONNECTION: OnceLock<Connection> = OnceLock::new();
static TRACKS: LazyLock<Mutex<HashMap<String, Track>>> = LazyLock::new(Mutex::default);
static PENDING: LazyLock<Mutex<Pending>> = LazyLock::new(Mutex::default);

const BATCH: usize = 100;
const POLL: Duration = Duration::from_millis(50);

#[derive(Default)]
struct Pending {
    ids: HashSet<String>,
    running: bool,
}

pub(crate) fn init(store: Store) {
    let _ = CONNECTION.set(Connection::new(store));
}

fn connection() -> Result<&'static Connection> {
    CONNECTION.get().ok_or(Error::SignedOut)
}

pub(crate) fn store() -> Option<&'static Store> {
    CONNECTION.get().map(Connection::store)
}

pub(crate) fn service() -> Result<Service> {
    connection()?.service()
}

pub(crate) struct Source {
    pub buffer: Arc<Buffer>,
    pub codec: Codec,
}

pub(crate) fn source(id: &str, quality: Quality) -> Result<Source> {
    let service = service()?;
    let source = if is_generated(id) {
        let stream = service.generated_stream(id)?;
        if let Err(error) = service.generated_feedback(id, &stream.id, StreamEvent::Started) {
            log::write(format_args!("generated feedback: {error}"));
        }
        AudioSource::new(stream.url, Codec::Mp3)
    } else {
        service.audio_source(id, quality)?
    };
    Ok(Source { buffer: tactus_stream::fetch(&source)?, codec: source.codec })
}

pub(crate) fn quality() -> Quality {
    CONNECTION.get().map_or_default(|connection| connection.store().settings().quality)
}

pub(crate) fn remember(tracks: impl IntoIterator<Item = Track>) {
    let mut known = TRACKS.guard();
    for track in tracks {
        known.insert(track.id.clone(), track);
    }
}

pub(crate) fn cached(id: &str) -> Option<Track> {
    TRACKS.guard().get(id).cloned()
}

pub(crate) fn track(id: &str) -> Result<Track> {
    if let Some(track) = cached(id) {
        return Ok(track);
    }
    let track = if is_generated(id) {
        service()?.generated_stream(id)?.track()
    } else if let Some((station, _)) = fm_parts(id) {
        Track { id: id.to_owned(), title: station.to_owned(), ..Track::default() }
    } else {
        connection()?.track(id)?
    };
    remember([track.clone()]);
    Ok(track)
}

fn fetch(id: &str) {
    if is_live(id) || TRACKS.guard().contains_key(id) {
        return;
    }
    let mut pending = PENDING.guard();
    pending.ids.insert(id.to_owned());
    if !std::mem::replace(&mut pending.running, true) {
        tactus_net::spawn_blocking(fetch_pending);
    }
}

fn fetch_pending() {
    loop {
        let batch: Vec<String> = {
            let mut pending = PENDING.guard();
            if pending.ids.is_empty() {
                pending.running = false;
                return;
            }
            pending.ids.iter().take(BATCH).cloned().collect()
        };
        match service().and_then(|service| service.tracks(&batch)) {
            Ok(tracks) => remember(tracks),
            Err(error) => log::write(format_args!("tracks: {error}")),
        }
        let mut pending = PENDING.guard();
        for id in &batch {
            pending.ids.remove(id);
        }
    }
}

pub(crate) fn track_within(id: &str, wait: Duration) -> Option<Track> {
    let deadline = Instant::now() + wait;
    fetch(id);
    loop {
        if let Some(track) = cached(id) {
            return Some(track);
        }
        if Instant::now() >= deadline {
            return None;
        }
        std::thread::sleep(POLL);
    }
}

pub(crate) fn lookup(id: &str) -> Option<Track> {
    let track = cached(id);
    if track.is_none() {
        fetch(id);
    }
    track
}

pub(crate) fn report(track: Track, played_seconds: u32) {
    if is_live(&track.id) {
        return;
    }
    tactus_net::spawn_blocking(move || {
        let finished = u64::from(played_seconds) + 2 >= track.duration_ms / 1000;
        let end = if finished { PlayEnd::Finished } else { PlayEnd::Skipped };
        let from = tracks::PLAY_FROM.to_owned();
        let play = Play { track, played_seconds, from, context: PlayContext::default(), end, wave: None };
        if let Err(error) = service().and_then(|service| service.report_play(&play)) {
            log::write(format_args!("play report: {error}"));
        }
    });
}
