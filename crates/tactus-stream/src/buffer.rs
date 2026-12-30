use crate::ts::{Demuxer, segments};
use reqwest::StatusCode;
use reqwest::header::RANGE;
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, Weak};
use std::time::Duration;
use tactus_api::error::{Error, Result};
use tactus_api::sync::Guard;

const RESUME_DELAYS: [Duration; 3] = [Duration::from_secs(1), Duration::from_secs(3), Duration::from_secs(10)];
const MEMORY_LIMIT: u64 = 64 * 1024 * 1024;
const MP4_HEADER: u64 = 8;

enum Storage {
    Memory(Vec<u8>),
    File { file: std::fs::File, length: u64 },
}

impl Default for Storage {
    fn default() -> Self {
        Storage::Memory(Vec::new())
    }
}

fn spill_file() -> io::Result<std::fs::File> {
    use std::hash::{BuildHasher, RandomState};
    let name = format!("tactus-stream-{}-{:016x}.tmp", std::process::id(), RandomState::new().hash_one(0_u8));
    let mut options = std::fs::OpenOptions::new();
    options.read(true).write(true).create_new(true);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        const FILE_FLAG_DELETE_ON_CLOSE: u32 = 0x0400_0000;
        const FILE_ATTRIBUTE_TEMPORARY: u32 = 0x100;
        options.custom_flags(FILE_FLAG_DELETE_ON_CLOSE).attributes(FILE_ATTRIBUTE_TEMPORARY);
    }
    let path = std::env::temp_dir().join(name);
    let file = options.open(&path)?;
    #[cfg(not(windows))]
    std::fs::remove_file(&path)?;
    Ok(file)
}

#[cfg(windows)]
fn read_at(file: &std::fs::File, output: &mut [u8], offset: u64) -> io::Result<usize> {
    std::os::windows::fs::FileExt::seek_read(file, output, offset)
}

#[cfg(not(windows))]
fn read_at(file: &std::fs::File, output: &mut [u8], offset: u64) -> io::Result<usize> {
    std::os::unix::fs::FileExt::read_at(file, output, offset)
}

impl Storage {
    fn len(&self) -> u64 {
        match self {
            Storage::Memory(data) => data.len() as u64,
            Storage::File { length, .. } => *length,
        }
    }

    fn spill(&mut self) -> io::Result<()> {
        let Storage::Memory(data) = self else {
            return Ok(());
        };
        let mut file = spill_file()?;
        file.write_all(data)?;
        *self = Storage::File { file, length: data.len() as u64 };
        Ok(())
    }

    fn append(&mut self, chunk: &[u8]) -> io::Result<()> {
        if let Storage::Memory(data) = self
            && data.len() as u64 + chunk.len() as u64 > MEMORY_LIMIT
        {
            self.spill()?;
        }
        match self {
            Storage::Memory(data) => data.extend_from_slice(chunk),
            Storage::File { file, length } => {
                file.seek(SeekFrom::Start(*length))?;
                file.write_all(chunk)?;
                *length += chunk.len() as u64;
            }
        }
        Ok(())
    }

    fn read_at(&self, offset: u64, output: &mut [u8]) -> io::Result<usize> {
        let available = self.len().saturating_sub(offset);
        let count = output.len().min(usize::try_from(available).unwrap_or(usize::MAX));
        match self {
            Storage::Memory(data) => {
                let start = offset as usize;
                output[..count].copy_from_slice(&data[start..start + count]);
                Ok(count)
            }
            Storage::File { file, .. } => read_at(file, &mut output[..count], offset),
        }
    }
}

#[derive(Default)]
struct State {
    data: Storage,
    total: Option<u64>,
    done: bool,
    error: Option<String>,
}

#[derive(Default)]
pub struct Buffer {
    state: Mutex<State>,
    changed: Condvar,
}

impl Buffer {
    pub fn fetch(url: String, client: reqwest::Client) -> Arc<Buffer> {
        let buffer = Arc::new(Buffer::default());
        let weak = Arc::downgrade(&buffer);
        tactus_net::spawn(async move {
            let result = if is_playlist(&url) {
                stream_playlist(&client, &url, &weak).await
            } else {
                download(&client, &url, &weak).await
            };
            if let Some(buffer) = weak.upgrade() {
                buffer.finish(result.err().map(|error| error.to_string()));
            }
        });
        buffer
    }

    pub fn complete(data: Vec<u8>) -> Arc<Buffer> {
        Arc::new(Buffer {
            state: Mutex::new(State {
                total: Some(data.len() as u64),
                data: Storage::Memory(data),
                done: true,
                error: None,
            }),
            changed: Condvar::new(),
        })
    }

    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.guard()
    }

    fn update(&self, change: impl FnOnce(&mut State)) {
        change(&mut self.lock());
        self.changed.notify_all();
    }

    fn append(&self, chunk: &[u8]) {
        self.update(|state| {
            if let Err(error) = state.data.append(chunk) {
                state.error = Some(format!("buffering failed: {error}"));
                state.done = true;
            }
        });
    }

    fn finish(&self, error: Option<String>) {
        self.update(|state| {
            state.done = true;
            state.error = error;
        });
    }

    fn set_total(&self, total: Option<u64>) {
        let mut state = self.lock();
        state.total = total;
        let Some(total) = total else {
            return;
        };
        if total > MEMORY_LIMIT {
            if let Err(error) = state.data.spill() {
                state.error = Some(format!("buffering failed: {error}"));
            }
        } else if let Storage::Memory(data) = &mut state.data {
            data.reserve_exact(usize::try_from(total).unwrap_or_default().saturating_sub(data.len()));
        }
    }

    fn len(&self) -> u64 {
        self.lock().data.len()
    }

    pub fn total(&self) -> Option<u64> {
        let state = self.lock();
        state.total.or(state.done.then_some(state.data.len()))
    }

    /// Up to `length` bytes from the start that have already arrived.
    pub fn head(&self, length: usize) -> Vec<u8> {
        let state = self.lock();
        let available = usize::try_from(state.data.len()).unwrap_or(usize::MAX).min(length);
        let mut head = vec![0; available];
        match state.data.read_at(0, &mut head) {
            Ok(count) => head.truncate(count),
            Err(_) => head.clear(),
        }
        head
    }

    pub fn failed(&self) -> bool {
        self.lock().error.is_some()
    }

    fn wait_for(&self, length: u64, cancelled: &AtomicBool) -> MutexGuard<'_, State> {
        self.changed
            .wait_while(self.lock(), |state| {
                state.data.len() < length && !state.done && !cancelled.load(Ordering::Acquire)
            })
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    pub fn reader(self: &Arc<Self>) -> Reader {
        Reader { buffer: self.clone(), position: 0, cancelled: Arc::default() }
    }
}

async fn download(client: &reqwest::Client, url: &str, buffer: &Weak<Buffer>) -> Result<()> {
    let mut failures = 0;
    loop {
        let Some(offset) = buffer.upgrade().map(|buffer| buffer.len()) else {
            return Ok(());
        };
        let Err(error) = transfer(client, url, offset, buffer).await else {
            return Ok(());
        };
        if buffer.upgrade().is_some_and(|buffer| buffer.len() > offset) {
            failures = 0;
        }
        match RESUME_DELAYS.get(failures) {
            Some(&delay) if error.is_transient() => {
                failures += 1;
                tactus_net::sleep(delay).await;
            }
            _ => return Err(error),
        }
    }
}

async fn transfer(client: &reqwest::Client, url: &str, offset: u64, buffer: &Weak<Buffer>) -> Result<()> {
    let mut request = client.get(url);
    if offset > 0 {
        request = request.header(RANGE, format!("bytes={offset}-"));
    }
    let mut response = request.send().await?.error_for_status()?;
    let Some(target) = buffer.upgrade() else {
        return Ok(());
    };
    match offset {
        0 => target.set_total(response.content_length()),
        _ if response.status() != StatusCode::PARTIAL_CONTENT => {
            return Err(Error::Audio("the server cannot resume the stream".into()));
        }
        _ => {}
    }
    drop(target);
    while let Some(chunk) = response.chunk().await? {
        match buffer.upgrade() {
            Some(buffer) => buffer.append(&chunk),
            None => return Ok(()),
        }
    }
    match buffer.upgrade() {
        Some(buffer) if buffer.total().is_some_and(|total| buffer.len() < total) => {
            Err(Error::Status { status: 503, message: "the stream ended early".into() })
        }
        _ => Ok(()),
    }
}

fn is_playlist(url: &str) -> bool {
    url.split(['?', '#'])
        .next()
        .and_then(|path| std::path::Path::new(path).extension())
        .is_some_and(|extension| extension.eq_ignore_ascii_case("m3u8"))
}

async fn stream_playlist(client: &reqwest::Client, url: &str, buffer: &Weak<Buffer>) -> Result<()> {
    let playlist = client.get(url).send().await?.error_for_status()?.text().await?;
    let mut demuxer = Demuxer::default();
    for segment in segments(&playlist, url) {
        let data = client.get(&segment).send().await?.error_for_status()?.bytes().await?;
        let mut audio = Vec::new();
        demuxer.push(&data, &mut audio);
        match buffer.upgrade() {
            Some(buffer) => buffer.append(&audio),
            None => return Ok(()),
        }
    }
    Ok(())
}

#[derive(Clone)]
pub struct Cancel {
    buffer: Arc<Buffer>,
    cancelled: Arc<AtomicBool>,
}

impl Cancel {
    pub fn cancel(&self) {
        self.cancelled.store(true, Ordering::Release);
        self.buffer.update(|_| {});
    }
}

pub struct Reader {
    buffer: Arc<Buffer>,
    position: u64,
    cancelled: Arc<AtomicBool>,
}

pub(crate) struct Start {
    pub(crate) length: Option<u64>,
    pub(crate) is_mp4: bool,
}

impl Reader {
    pub fn cancel(&self) -> Cancel {
        Cancel { buffer: self.buffer.clone(), cancelled: self.cancelled.clone() }
    }

    /// Waits for the first bytes, by which time the response headers have set the length.
    pub(crate) fn start(&self) -> Start {
        let state = self.buffer.wait_for(MP4_HEADER, &self.cancelled);
        let mut kind = [0; 4];
        let is_mp4 = state.data.len() >= MP4_HEADER
            && state.data.read_at(4, &mut kind).is_ok_and(|count| count == kind.len())
            && kind == *b"ftyp";
        Start { length: state.total.or(state.done.then_some(state.data.len())), is_mp4 }
    }
}

impl Read for Reader {
    fn read(&mut self, output: &mut [u8]) -> io::Result<usize> {
        if output.is_empty() {
            return Ok(0);
        }
        let state = self.buffer.wait_for(self.position + 1, &self.cancelled);
        if self.cancelled.load(Ordering::Acquire) {
            return Err(io::Error::other("playback stopped"));
        }
        if self.position >= state.data.len() {
            return match &state.error {
                Some(error) => Err(io::Error::other(error.clone())),
                None => Ok(0),
            };
        }
        let count = state.data.read_at(self.position, output)?;
        self.position += count as u64;
        Ok(count)
    }
}

impl Seek for Reader {
    fn seek(&mut self, position: SeekFrom) -> io::Result<u64> {
        let target = match position {
            SeekFrom::Start(offset) => Some(offset),
            SeekFrom::Current(delta) => self.position.checked_add_signed(delta),
            SeekFrom::End(delta) => self
                .buffer
                .total()
                .ok_or_else(|| io::Error::new(io::ErrorKind::Unsupported, "unknown stream length"))?
                .checked_add_signed(delta),
        };
        self.position = target.ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "seek before start"))?;
        Ok(self.position)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rodio::Source;

    #[test]
    fn reads_and_seeks_in_a_complete_buffer() {
        let mut reader = Buffer::complete(b"hello world".to_vec()).reader();
        let mut text = String::new();
        reader.read_to_string(&mut text).unwrap();
        assert_eq!(text, "hello world");
        assert_eq!(reader.seek(SeekFrom::End(-5)).unwrap(), 6);
        let mut tail = [0; 5];
        reader.read_exact(&mut tail).unwrap();
        assert_eq!(&tail, b"world");
        assert!(reader.seek(SeekFrom::Current(-20)).is_err());
    }

    #[test]
    fn spilled_data_reads_back_from_the_file() {
        let mut storage = Storage::Memory(b"head-".to_vec());
        storage.spill().unwrap();
        storage.append(b"tail").unwrap();
        assert!(matches!(storage, Storage::File { length: 9, .. }));
        let mut output = [0; 6];
        assert_eq!(storage.read_at(3, &mut output).unwrap(), 6);
        assert_eq!(&output, b"d-tail");
        assert_eq!(storage.read_at(9, &mut output).unwrap(), 0);
    }

    #[test]
    fn large_streams_start_on_disk() {
        let buffer = Buffer::default();
        buffer.set_total(Some(MEMORY_LIMIT + 1));
        assert!(matches!(buffer.lock().data, Storage::File { .. }));
        buffer.append(b"abc");
        let mut reader = Arc::new(buffer).reader();
        let mut start = [0; 3];
        reader.read_exact(&mut start).unwrap();
        assert_eq!(&start, b"abc");
    }

    #[test]
    fn decoding_waits_for_the_length_of_a_stream_that_has_not_started() {
        let data = std::fs::read("tests/fixtures/sine.m4a").unwrap();
        let buffer = Arc::new(Buffer::default());
        let writer = buffer.clone();
        let thread = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(50));
            writer.set_total(Some(data.len() as u64));
            writer.append(&data);
            writer.finish(None);
        });
        let decoder = crate::decode(buffer.reader(), tactus_api::Codec::FlacMp4).unwrap();
        thread.join().unwrap();
        assert_eq!(decoder.sample_rate().get(), 44_100);
    }

    #[test]
    fn an_mp4_stream_without_a_length_is_detected() {
        let buffer = Arc::new(Buffer::default());
        buffer.append(&std::fs::read("tests/fixtures/sine.m4a").unwrap());
        let start = buffer.reader().start();
        assert!(start.is_mp4);
        assert_eq!(start.length, None);
    }

    #[test]
    fn recognizes_playlists() {
        assert!(is_playlist("https://host/a/00000.m3u8"));
        assert!(is_playlist("https://host/a/00000.m3u8?sign=1"));
        assert!(!is_playlist("https://host/a/track.mp3"));
    }

    #[test]
    fn waits_for_data_that_arrives_later() {
        let buffer = Arc::new(Buffer::default());
        let mut reader = buffer.reader();
        let writer = buffer.clone();
        let thread = std::thread::spawn(move || {
            writer.append(b"abc");
            writer.finish(None);
        });
        let mut data = Vec::new();
        reader.read_to_end(&mut data).unwrap();
        thread.join().unwrap();
        assert_eq!(data, b"abc");
    }

    #[test]
    fn cancelling_wakes_a_waiting_reader() {
        let buffer = Arc::new(Buffer::default());
        let mut reader = buffer.reader();
        let cancel = reader.cancel();
        let thread = std::thread::spawn(move || {
            let mut byte = [0];
            reader.read(&mut byte)
        });
        std::thread::sleep(Duration::from_millis(50));
        cancel.cancel();
        assert!(thread.join().unwrap().is_err());
        assert!(!buffer.failed());
    }

    #[test]
    fn a_failed_download_reports_the_error_after_its_data() {
        let buffer = Arc::new(Buffer::default());
        buffer.append(b"ab");
        buffer.finish(Some("connection reset".into()));
        let mut reader = buffer.reader();
        let mut data = [0; 2];
        reader.read_exact(&mut data).unwrap();
        assert!(reader.read(&mut data).is_err());
        assert!(buffer.failed());
    }
}
