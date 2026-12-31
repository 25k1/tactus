use crate::host::{Host, Output};
use crate::{library, prefetch, progress};
use std::sync::atomic::{AtomicBool, AtomicI64, AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};
use tactus_api::Track;
use tactus_api::error::{Error, ErrorKind, Result};
use tactus_api::sync::Guard;
use tactus_stream::{Buffer, Cancel, Decoder, Reader, Source};
use tactus_winamp::sdk::COMMAND_STOP;
use tactus_winamp::{log, speech, text, tracks};

const BLOCK: usize = 576;
const POLL: Duration = Duration::from_millis(10);
const RETRY_DELAYS: [Duration; 3] = [Duration::from_secs(2), Duration::from_secs(5), Duration::from_secs(10)];
const SKIP_LIMIT: u32 = 3;
const STOP_WAIT: Duration = Duration::from_secs(2);
const HEAD: usize = 256 * 1024;
const ON_AIR_INTERVAL: Duration = Duration::from_secs(15);

#[derive(Default)]
struct Control {
    allows_24_bits: bool,
    killed: AtomicBool,
    ready: AtomicBool,
    seek: AtomicI64,
    cancel: Mutex<Option<Cancel>>,
    opened: Mutex<bool>,
}

impl Control {
    fn new(allows_24_bits: bool) -> Self {
        Self { allows_24_bits, seek: AtomicI64::new(-1), ..Self::default() }
    }

    fn killed(&self) -> bool {
        self.killed.load(Ordering::Acquire)
    }

    fn kill(&self) {
        self.killed.store(true, Ordering::Release);
        if let Some(cancel) = self.cancel.guard().as_ref() {
            cancel.cancel();
        }
    }

    fn watch(&self, cancel: Cancel) -> bool {
        let mut slot = self.cancel.guard();
        if self.killed() {
            cancel.cancel();
            return false;
        }
        *slot = Some(cancel);
        true
    }

    fn seek_pending(&self) -> bool {
        self.seek.load(Ordering::Acquire) >= 0
    }

    fn take_seek(&self) -> Option<u64> {
        u64::try_from(self.seek.swap(-1, Ordering::AcqRel)).ok()
    }

    fn rest(&self, duration: Duration) {
        let until = Instant::now() + duration;
        while Instant::now() < until && !self.killed() {
            std::thread::sleep(POLL);
        }
    }
}

struct Session {
    control: Arc<Control>,
    thread: Option<JoinHandle<()>>,
    paused: bool,
}

enum Pumped {
    Finished,
    Killed,
    Broken,
}

static SESSION: Mutex<Option<Session>> = Mutex::new(None);
static CURRENT: Mutex<Option<Track>> = Mutex::new(None);
static FAILURES: AtomicU32 = AtomicU32::new(0);

pub(crate) fn play(id: String) {
    stop();
    prefetch::arm();
    let control = Arc::new(Control::new(Host::get().winamp().allows_24_bits()));
    let worker = control.clone();
    if tactus_api::is_fm(&id) {
        let (watcher, station) = (control.clone(), id.clone());
        let _ =
            std::thread::Builder::new().name("yandex-on-air".into()).spawn(move || follow_on_air(&station, &watcher));
    }
    let thread = std::thread::Builder::new().name("yandex-playback".into()).spawn(move || run(&id, &worker)).ok();
    *SESSION.guard() = Some(Session { control, thread, paused: false });
}

pub(crate) fn stop() {
    let Some(session) = SESSION.guard().take() else {
        return;
    };
    session.control.kill();
    let track = CURRENT.guard().take();
    if !*session.control.opened.guard() {
        return;
    }
    let host = Host::get();
    let output = host.output();
    let position_ms = output.map_or(0, |output| output.output_time().max(0));
    let seconds = position_ms / 1000;
    if let Some(thread) = session.thread {
        finish(thread);
    }
    if let Some(output) = output {
        output.close();
    }
    host.visual_deinit();
    if let Some(track) = track.filter(|_| seconds >= 1) {
        progress::save(track.clone(), position_ms as u64);
        library::report(track, seconds as u32);
    }
}

fn finish(thread: JoinHandle<()>) {
    let until = Instant::now() + STOP_WAIT;
    while !thread.is_finished() && Instant::now() < until {
        std::thread::sleep(POLL);
    }
    if thread.is_finished() {
        let _ = thread.join();
    } else {
        log::write(format_args!("playback thread is still busy after stop; leaving it to exit on its own"));
    }
}

pub(crate) fn current() -> Option<Track> {
    CURRENT.guard().clone()
}

fn with_output(action: impl FnOnce(Output)) {
    let ready = SESSION.guard().as_ref().is_some_and(|session| session.control.ready.load(Ordering::Acquire));
    if let Some(output) = Host::get().output().filter(|_| ready) {
        action(output);
    }
}

pub(crate) fn set_paused(paused: bool) {
    if let Some(session) = SESSION.guard().as_mut() {
        session.paused = paused;
    }
    with_output(|output| output.pause(paused));
}

pub(crate) fn is_paused() -> bool {
    SESSION.guard().as_ref().is_some_and(|session| session.paused)
}

pub(crate) fn length_ms() -> i32 {
    CURRENT.guard().as_ref().map_or(-1, tracks::length_ms)
}

pub(crate) fn output_time() -> i32 {
    let mut time = 0;
    with_output(|output| time = output.output_time());
    time
}

pub(crate) fn seek(position_ms: i32) {
    if let Some(session) = SESSION.guard().as_ref() {
        session.control.seek.store(i64::from(position_ms.max(0)), Ordering::Release);
    }
}

pub(crate) fn set_volume(volume: i32) {
    if let Some(output) = Host::get().output() {
        output.set_volume(volume);
    }
}

pub(crate) fn set_pan(pan: i32) {
    if let Some(output) = Host::get().output() {
        output.set_pan(pan);
    }
}

fn follow_on_air(id: &str, control: &Control) {
    let Ok(station) = library::track(id) else {
        return;
    };
    let mut shown: Option<Track> = None;
    while !control.killed() {
        match library::service().and_then(|service| service.on_air(id)) {
            Ok(songs) => {
                let Some(song) = songs.into_iter().find(|song| !song.title.is_empty()) else {
                    break;
                };
                if shown.as_ref().is_none_or(|shown| (&shown.title, &shown.artist) != (&song.title, &song.artist)) {
                    let track = on_air_track(&station, &song);
                    show(track.clone(), control);
                    shown = Some(track);
                }
            }
            Err(error) => log::write(format_args!("on air {id}: {error}")),
        }
        control.rest(ON_AIR_INTERVAL);
    }
    if shown.is_some() {
        library::remember([station]);
        Host::get().winamp().refresh_title();
    }
}

fn on_air_track(station: &Track, song: &Track) -> Track {
    Track {
        title: format!("{}: {}", station.title, tracks::display(song)),
        version: String::new(),
        artist: String::new(),
        album: station.title.clone(),
        ..station.clone()
    }
}

fn show(track: Track, control: &Control) {
    let mut current = CURRENT.guard();
    if control.killed() {
        return;
    }
    library::remember([track.clone()]);
    *current = Some(track);
    drop(current);
    Host::get().winamp().refresh_title();
}

fn run(id: &str, control: &Control) {
    let result = stream(id, control);
    if control.killed() {
        return;
    }
    match result {
        Ok(()) => Host::get().winamp().finished(),
        Err(error) => fail(id, &error),
    }
}

fn fail(id: &str, error: &Error) {
    log::write(format_args!("playing {id}: {error}"));
    let winamp = Host::get().winamp();
    let failures = FAILURES.fetch_add(1, Ordering::AcqRel) + 1;
    if error.kind() != ErrorKind::SignedOut && failures < SKIP_LIMIT {
        return winamp.finished();
    }
    FAILURES.store(0, Ordering::Release);
    winamp.command(COMMAND_STOP);
    let title = library::cached(id).map_or_else(|| id.to_owned(), |track| tracks::display(&track));
    let message = text::text_with("winamp-play-failed", &[("title", &title), ("error", &text::error(error))]);
    speech::say(message);
}

fn stream(id: &str, control: &Control) -> Result<()> {
    let track = library::track(id)?;
    {
        let mut current = CURRENT.guard();
        if control.killed() {
            return Ok(());
        }
        *current = Some(track.clone());
    }
    let mut position = control.take_seek().unwrap_or(0);
    let resume = if position == 0 { progress::resume_at(&track) } else { 0 };
    let mut sink = None;
    let mut retries = 0;
    let quality = library::quality();
    let mut prepared = prefetch::take(id, quality);
    loop {
        let library::Source { buffer, codec } = match prepared.take() {
            Some(source) => source,
            None => library::source(id, quality)?,
        };
        let reader = buffer.reader();
        if !control.watch(reader.cancel()) {
            return Ok(());
        }
        let mut decoder = tactus_stream::decode(reader, codec)?;
        if position > 0 {
            let _ = decoder.try_seek(Duration::from_millis(position));
        }
        let sink = match sink {
            Some(sink) => sink,
            None => match start_output(&decoder, &buffer, &track, control)? {
                Some(started) => {
                    if resume > 0 && !control.seek_pending() {
                        control.seek.store(resume as i64, Ordering::Release);
                    }
                    *sink.insert(started)
                }
                None => return Ok(()),
            },
        };
        let before = position;
        match pump(&mut decoder, &buffer, sink, control, &mut position) {
            Pumped::Finished if tactus_api::is_live(id) => {
                position = 0;
                retries = 0;
            }
            Pumped::Finished | Pumped::Killed => return Ok(()),
            Pumped::Broken => {
                if position > before {
                    retries = 0;
                }
                let Some(&delay) = RETRY_DELAYS.get(retries) else {
                    return Err(Error::Audio("the stream stopped".into()));
                };
                retries += 1;
                log::write(format_args!("stream {id} broke at {position} ms, reconnecting"));
                control.rest(delay);
                if control.killed() {
                    return Ok(());
                }
            }
        }
    }
}

/// The output plugin and the sample size it was opened with.
#[derive(Clone, Copy)]
struct Sink {
    output: Output,
    bits: u8,
}

/// 24-bit output only when Winamp allows it and the track has more than 16 bits to give.
fn output_bits(allowed: bool, source: Option<u8>) -> u8 {
    if allowed && source.is_some_and(|bits| bits > 16) { 24 } else { 16 }
}

fn kilobits(buffer: &Buffer, track: &Track) -> i32 {
    match (buffer.total(), track.duration_ms) {
        (Some(bytes), length) if length > 0 => (bytes * 8 / length) as i32,
        _ => -1,
    }
}

fn start_output(decoder: &Decoder<Reader>, buffer: &Buffer, track: &Track, control: &Control) -> Result<Option<Sink>> {
    let host = Host::get();
    let bits = output_bits(control.allows_24_bits, tactus_stream::source_bits(&buffer.head(HEAD)));
    let output = host.output().ok_or_else(|| Error::Audio("Winamp has no output plugin".into()))?;
    let rate = decoder.sample_rate().get() as i32;
    let channels = i32::from(decoder.channels().get());
    let mut opened = control.opened.guard();
    if control.killed() {
        return Ok(None);
    }
    let latency = output.open(rate, channels, bits);
    if latency < 0 {
        return Err(Error::Audio("the Winamp output plugin could not start".into()));
    }
    host.visual_init(latency, rate);
    host.visual_info(rate, channels);
    host.info(kilobits(buffer, track), rate / 1000, channels > 1);
    output.set_volume(-666);
    *opened = true;
    control.ready.store(true, Ordering::Release);
    FAILURES.store(0, Ordering::Release);
    Ok(Some(Sink { output, bits }))
}

/// Writes one sample as little-endian PCM of `into.len()` bytes: 2 for 16-bit, 3 for 24-bit.
fn pcm(sample: f32, into: &mut [u8]) {
    let bits = into.len() * 8;
    let peak = ((1_i32 << (bits - 1)) - 1) as f32;
    let value = (sample.clamp(-1.0, 1.0) * peak) as i32;
    into.copy_from_slice(&value.to_le_bytes()[..into.len()]);
}

fn drain(output: Output, control: &Control) -> Option<Pumped> {
    loop {
        if control.killed() {
            return Some(Pumped::Killed);
        }
        if control.seek_pending() {
            return None;
        }
        if !output.is_playing() {
            return Some(Pumped::Finished);
        }
        std::thread::sleep(POLL);
    }
}

fn pump(decoder: &mut Decoder<Reader>, buffer: &Buffer, sink: Sink, control: &Control, position: &mut u64) -> Pumped {
    let host = Host::get();
    let Sink { output, bits } = sink;
    let width = usize::from(bits / 8);
    let channels = usize::from(decoder.channels().get());
    let rate = decoder.sample_rate().get();
    let mut samples = vec![0u8; BLOCK * channels * 2 * width];
    let (mut base, mut frames_done) = (*position, 0u64);
    loop {
        if control.killed() {
            return Pumped::Killed;
        }
        if let Some(target) = control.take_seek() {
            let _ = decoder.try_seek(Duration::from_millis(target));
            output.flush(target.min(i32::MAX as u64) as i32);
            (base, frames_done, *position) = (target, 0, target);
            continue;
        }
        let mut count = 0;
        while count < BLOCK * channels {
            let Some(sample) = decoder.next() else {
                break;
            };
            pcm(sample, &mut samples[count * width..(count + 1) * width]);
            count += 1;
        }
        let frames = count / channels;
        if frames == 0 {
            if control.killed() {
                return Pumped::Killed;
            }
            if buffer.failed() {
                return Pumped::Broken;
            }
            match drain(output, control) {
                Some(ended) => return ended,
                None => continue,
            }
        }
        let bytes = frames * channels * width;
        let needed = if host.dsp_active() { bytes * 2 } else { bytes };
        while output.can_write() < needed && !control.killed() && !control.seek_pending() {
            std::thread::sleep(POLL);
        }
        if control.killed() {
            return Pumped::Killed;
        }
        if control.seek_pending() {
            continue;
        }
        host.add_pcm(&mut samples, channels, bits, output.written_time());
        let produced = host.process(&mut samples, frames, channels, rate, bits);
        output.write(&samples[..produced * channels * width]);
        frames_done += frames as u64;
        *position = base + frames_done * 1000 / u64::from(rate);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_fm_station_shows_its_name_and_song() {
        let station = Track {
            id: "fm:europa:europa-moscow".into(),
            title: "Europa Plus".into(),
            artist: "Hits".into(),
            ..Track::default()
        };
        let song = Track {
            id: "5".into(),
            title: "Song".into(),
            artist: "Singer".into(),
            album: "Album".into(),
            ..Track::default()
        };
        let shown = on_air_track(&station, &song);
        assert_eq!(shown.id, "fm:europa:europa-moscow");
        assert_eq!(tracks::display(&shown), "Europa Plus: Singer - Song");
        assert_eq!(shown.album, "Europa Plus");
    }

    #[test]
    fn outputs_24_bits_only_for_deep_sources_when_winamp_allows_it() {
        assert_eq!(output_bits(true, Some(24)), 24);
        assert_eq!(output_bits(true, Some(16)), 16);
        assert_eq!(output_bits(false, Some(24)), 16);
        assert_eq!(output_bits(true, None), 16);
    }

    #[test]
    fn packs_samples_as_little_endian_pcm() {
        let mut short = [0; 2];
        pcm(1.0, &mut short);
        assert_eq!(i16::from_le_bytes(short), i16::MAX);
        let mut wide = [0; 3];
        pcm(-1.0, &mut wide);
        assert_eq!(wide, [0x01, 0x00, 0x80]);
        pcm(0.5, &mut wide);
        assert_eq!(i32::from_le_bytes([wide[0], wide[1], wide[2], 0]), 0x3F_FFFF);
    }
}
