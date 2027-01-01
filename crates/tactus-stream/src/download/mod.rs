mod index;
mod naming;
mod playlist;

use crate::tags::Tags;
pub use index::{EXTENSIONS, Index, Saved, with_extension};
pub use naming::{
    ALBUM_PATTERNS, Kind, LIKED, Number, PLAYLIST_PATTERNS, Patterns, TRACK_PATTERNS, collection, render_path,
    safe_file_name,
};
use std::collections::{HashMap, VecDeque};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};
use tactus_api::error::{Error, Result};
use tactus_api::sync::Guard;
use tactus_api::{Codec, Quality, Service, Track};

pub const MAX_PARALLEL: usize = 5;
pub const DEFAULT_PARALLEL: usize = 3;

#[derive(Clone, Debug, PartialEq)]
pub enum DownloadState {
    Queued,
    Downloading(u8),
    Finished(PathBuf),
    Failed(String),
    Cancelled,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Download {
    pub id: u64,
    pub track: Track,
    pub state: DownloadState,
}

impl Download {
    pub fn file(&self) -> Option<&Path> {
        match &self.state {
            DownloadState::Finished(path) => Some(path),
            _ => None,
        }
    }

    pub fn is_done(&self) -> bool {
        !matches!(self.state, DownloadState::Queued | DownloadState::Downloading(_))
    }
}

pub struct Request {
    pub kind: Kind,
    pub collection: String,
    pub title: String,
    pub tracks: Vec<Track>,
    pub folder: PathBuf,
    pub pattern: String,
    pub quality: Quality,
    pub cover: bool,
    pub service: Service,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Queued {
    pub downloads: Vec<Download>,
    pub kept: usize,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Update {
    pub id: u64,
    pub collection: String,
    pub track: Track,
    pub state: DownloadState,
    pub alone: bool,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Summary {
    pub title: String,
    pub kind: Kind,
    pub total: usize,
    pub downloaded: usize,
    pub kept: usize,
    pub failed: usize,
    pub cancelled: usize,
    pub playlist_file: Option<PathBuf>,
}

impl Summary {
    pub fn worth_saying(&self) -> bool {
        self.total > 1 && self.downloaded + self.failed + self.cancelled > 0
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Report {
    Changed(Update),
    Finished(Summary),
}

/// Gets told about problems that don't fail a download, such as a file that couldn't be tagged.
pub type Warn = fn(&dyn std::fmt::Display);

struct Job {
    id: u64,
    track: Track,
    path: PathBuf,
    number: Option<Number>,
    quality: Quality,
    cover: bool,
    service: Service,
}

#[derive(Default)]
struct Queue {
    jobs: VecDeque<Job>,
    active: HashMap<u64, Arc<AtomicBool>>,
    workers: usize,
    limit: usize,
}

struct Message {
    id: u64,
    state: DownloadState,
}

struct Meta {
    batch: u64,
    position: usize,
    collection: String,
    track: Track,
    state: DownloadState,
}

struct Progress {
    summary: Summary,
    remaining: usize,
    files: Vec<Option<(Track, PathBuf)>>,
}

pub struct Downloader {
    queue: Arc<Mutex<Queue>>,
    sender: Sender<Message>,
    messages: Receiver<Message>,
    warn: Warn,
    meta: HashMap<u64, Meta>,
    batches: HashMap<u64, Progress>,
    finished: Vec<Summary>,
    next_id: u64,
}

impl Downloader {
    pub fn new(warn: Warn, parallel: usize) -> Self {
        let (sender, messages) = mpsc::channel();
        let queue = Queue { limit: parallel.clamp(1, MAX_PARALLEL), ..Queue::default() };
        Self {
            queue: Arc::new(Mutex::new(queue)),
            sender,
            messages,
            warn,
            meta: HashMap::new(),
            batches: HashMap::new(),
            finished: Vec::new(),
            next_id: 1,
        }
    }

    pub fn set_parallel(&self, parallel: usize) {
        let mut queue = self.queue.guard();
        queue.limit = parallel.clamp(1, MAX_PARALLEL);
        self.spawn_workers(&mut queue);
    }

    fn spawn_workers(&self, queue: &mut Queue) {
        while queue.workers < queue.limit && queue.workers < queue.jobs.len() {
            queue.workers += 1;
            let (shared, sender, warn) = (self.queue.clone(), self.sender.clone(), self.warn);
            std::thread::spawn(move || work(&shared, &sender, warn));
        }
    }

    fn take_id(&mut self) -> u64 {
        let id = self.next_id;
        self.next_id += 1;
        id
    }

    pub fn enqueue(&mut self, request: Request, index: &mut Index) -> Queued {
        let batch = index::Batch {
            kind: request.kind,
            collection: &request.collection,
            title: &request.title,
            tracks: &request.tracks,
            folder: &request.folder,
            pattern: &request.pattern,
        };
        let mut planned = index::plan(&batch, index, Path::is_file);
        for problem in index::settle(&mut planned) {
            (self.warn)(&problem);
        }
        let batch_id = self.take_id();
        let total = planned.len();
        let mut progress = Progress {
            summary: Summary { title: request.title.clone(), kind: request.kind, total, ..Summary::default() },
            remaining: 0,
            files: vec![None; total],
        };
        let mut queued = Queued::default();
        let mut jobs = Vec::new();
        for (position, item) in planned.into_iter().enumerate() {
            match item.step {
                index::Step::Keep(path) | index::Step::Move { to: path, .. } => {
                    index.add(&request.collection, &item.track, &path);
                    progress.files[position] = Some((item.track, path));
                    progress.summary.kept += 1;
                }
                index::Step::Fetch(path) => {
                    let id = self.take_id();
                    self.meta.insert(
                        id,
                        Meta {
                            batch: batch_id,
                            position,
                            collection: request.collection.clone(),
                            track: item.track.clone(),
                            state: DownloadState::Queued,
                        },
                    );
                    queued.downloads.push(Download { id, track: item.track.clone(), state: DownloadState::Queued });
                    jobs.push(Job {
                        id,
                        track: item.track,
                        path,
                        number: item.number,
                        quality: request.quality,
                        cover: request.cover,
                        service: request.service.clone(),
                    });
                    progress.remaining += 1;
                }
            }
        }
        queued.kept = progress.summary.kept;
        if progress.remaining == 0 {
            let summary = self.close(progress);
            self.finished.push(summary);
        } else {
            self.batches.insert(batch_id, progress);
            let mut queue = self.queue.guard();
            queue.jobs.extend(jobs);
            self.spawn_workers(&mut queue);
        }
        queued
    }

    pub fn cancel(&self, id: u64) {
        let mut queue = self.queue.guard();
        if let Some(position) = queue.jobs.iter().position(|job| job.id == id) {
            queue.jobs.remove(position);
            let _ = self.sender.send(Message { id, state: DownloadState::Cancelled });
        } else if let Some(flag) = queue.active.get(&id) {
            flag.store(true, Ordering::Release);
        }
    }

    pub fn cancel_all(&self) -> usize {
        let mut queue = self.queue.guard();
        let waiting: Vec<u64> = queue.jobs.drain(..).map(|job| job.id).collect();
        for id in &waiting {
            let _ = self.sender.send(Message { id: *id, state: DownloadState::Cancelled });
        }
        for flag in queue.active.values() {
            flag.store(true, Ordering::Release);
        }
        waiting.len() + queue.active.len()
    }

    pub fn pending(&self) -> Vec<Download> {
        let mut pending: Vec<(u64, &Meta)> = self.meta.iter().map(|(id, meta)| (*id, meta)).collect();
        pending.sort_by_key(|(id, _)| *id);
        pending
            .into_iter()
            .map(|(id, meta)| Download { id, track: meta.track.clone(), state: meta.state.clone() })
            .collect()
    }

    pub fn updates(&mut self) -> Vec<Report> {
        let mut reports: Vec<Report> = self.finished.drain(..).map(Report::Finished).collect();
        while let Ok(message) = self.messages.try_recv() {
            self.apply(message, &mut reports);
        }
        reports
    }

    fn apply(&mut self, message: Message, reports: &mut Vec<Report>) {
        let done = !matches!(message.state, DownloadState::Queued | DownloadState::Downloading(_));
        let Some(meta) = self.meta.get_mut(&message.id) else {
            return;
        };
        meta.state = message.state.clone();
        let alone = self.batches.get(&meta.batch).is_some_and(|progress| progress.summary.total == 1);
        reports.push(Report::Changed(Update {
            id: message.id,
            collection: meta.collection.clone(),
            track: meta.track.clone(),
            state: message.state.clone(),
            alone,
        }));
        if !done {
            return;
        }
        let Some(meta) = self.meta.remove(&message.id) else {
            return;
        };
        let Some(progress) = self.batches.get_mut(&meta.batch) else {
            return;
        };
        progress.remaining -= 1;
        match message.state {
            DownloadState::Finished(path) => {
                progress.summary.downloaded += 1;
                progress.files[meta.position] = Some((meta.track, path));
            }
            DownloadState::Cancelled => progress.summary.cancelled += 1,
            _ => progress.summary.failed += 1,
        }
        if progress.remaining == 0
            && let Some(progress) = self.batches.remove(&meta.batch)
        {
            reports.push(Report::Finished(self.close(progress)));
        }
    }

    fn close(&self, progress: Progress) -> Summary {
        let mut summary = progress.summary;
        if summary.kind == Kind::Playlist {
            let files: Vec<(Track, PathBuf)> = progress.files.into_iter().flatten().collect();
            match playlist::write(&summary.title, &files) {
                Ok(path) => summary.playlist_file = path,
                Err(error) => (self.warn)(&format_args!("writing the playlist file: {error}")),
            }
        }
        summary
    }
}

fn work(shared: &Mutex<Queue>, sender: &Sender<Message>, warn: Warn) {
    loop {
        let (job, cancelled) = {
            let mut queue = shared.guard();
            let job = if queue.workers > queue.limit { None } else { queue.jobs.pop_front() };
            let Some(job) = job else {
                queue.workers -= 1;
                return;
            };
            let cancelled = Arc::new(AtomicBool::new(false));
            queue.active.insert(job.id, cancelled.clone());
            (job, cancelled)
        };
        let state = match run(&job, sender, &cancelled, warn) {
            Ok(path) => DownloadState::Finished(path),
            Err(_) if cancelled.load(Ordering::Acquire) => DownloadState::Cancelled,
            Err(error) => DownloadState::Failed(error.to_string()),
        };
        shared.guard().active.remove(&job.id);
        let _ = sender.send(Message { id: job.id, state });
    }
}

fn stop_if(cancelled: &AtomicBool) -> Result<()> {
    if cancelled.load(Ordering::Acquire) { Err(Error::Audio("cancelled".to_owned())) } else { Ok(()) }
}

fn run(job: &Job, updates: &Sender<Message>, cancelled: &AtomicBool, warn: Warn) -> Result<PathBuf> {
    let report = |percent: u8| {
        let _ = updates.send(Message { id: job.id, state: DownloadState::Downloading(percent) });
    };
    report(0);
    let source = job.service.audio_source(&job.track.id, job.quality)?;
    stop_if(cancelled)?;
    let remux = source.codec == Codec::FlacMp4;
    let extension = if remux { Codec::Flac.extension() } else { source.codec.extension() };
    let path = with_extension(&job.path, extension);
    let partial = with_extension(&path, "part");
    let fetched = fetch(&source.url, source.proxy.as_ref(), &partial, cancelled, report);
    if fetched.is_err() {
        let _ = std::fs::remove_file(&partial);
    }
    fetched?;
    if remux {
        let flac = crate::mp4::flac_from_mp4(&std::fs::read(&partial)?)
            .ok_or_else(|| Error::Audio("unreadable FLAC in MP4 download".to_owned()))?;
        std::fs::write(&partial, flac)?;
    }
    let cover = if job.cover && !job.track.cover.is_empty() {
        tactus_net::block_on(async { tactus_net::client().get(&job.track.cover).send().await.ok()?.bytes().await.ok() })
    } else {
        None
    };
    if let Err(error) = Tags::new(&job.track, job.number.map(|number| number.value), cover.as_deref()).write(&partial) {
        warn(&format_args!("tagging {}: {error}", path.display()));
    }
    if let Err(error) = stop_if(cancelled) {
        let _ = std::fs::remove_file(&partial);
        return Err(error);
    }
    std::fs::rename(&partial, &path)?;
    Ok(path)
}

fn fetch(
    url: &str,
    proxy: Option<&tactus_api::proxy::Proxy>,
    partial: &Path,
    cancelled: &AtomicBool,
    report: impl Fn(u8),
) -> Result<()> {
    tactus_net::block_on(async {
        let mut response = tactus_net::client_for(proxy).get(url).send().await?.error_for_status()?;
        let total = response.content_length().unwrap_or(0);
        if let Some(folder) = partial.parent() {
            std::fs::create_dir_all(folder)?;
        }
        let mut file = std::fs::File::create(partial)?;
        let (mut written, mut reported) = (0u64, 0u8);
        while let Some(chunk) = response.chunk().await? {
            stop_if(cancelled)?;
            file.write_all(&chunk)?;
            written += chunk.len() as u64;
            let percent = (written * 100).checked_div(total).unwrap_or(0).min(99) as u8;
            if percent >= reported + 5 {
                reported = percent;
                report(percent);
            }
        }
        file.flush()?;
        Ok::<_, Error>(())
    })
}

#[cfg(test)]
mod tests;
