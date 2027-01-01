use crate::session::{self, Session};
use std::sync::{LazyLock, Mutex};
use tactus_api::error::Result;
use tactus_api::sync::Guard;
use tactus_api::{Track, is_live};
use tactus_stream::download::{DEFAULT_PARALLEL, DownloadState, Downloader, Index, Kind, Report, Request, Summary};
use tactus_winamp::text::{self, text, text_counts, text_with};
use tactus_winamp::{Store, folders, log, speech};

struct Downloads {
    downloader: Downloader,
    index: Option<Index>,
}

static DOWNLOADS: LazyLock<Mutex<Downloads>> = LazyLock::new(|| {
    Mutex::new(Downloads { downloader: Downloader::new(|message| log::write(message), DEFAULT_PARALLEL), index: None })
});

fn save(store: &Store, index: &Index) {
    if let Err(error) = store.save_downloads(index) {
        log::write(format_args!("downloads index: {error}"));
    }
}

pub(crate) struct Collection {
    pub kind: Kind,
    pub key: String,
    pub title: String,
}

impl Collection {
    pub(crate) fn tracks() -> Self {
        Self { kind: Kind::Tracks, key: "tracks".to_owned(), title: String::new() }
    }
}

pub(crate) fn start(session: &Session, collection: Collection, tracks: Vec<Track>) -> Result<()> {
    let tracks: Vec<Track> = tracks.into_iter().filter(|track| !is_live(&track.id)).collect();
    if tracks.is_empty() {
        return Ok(());
    }
    let service = session.service()?;
    let store = session.store();
    let settings = store.settings();
    let request = Request {
        kind: collection.kind,
        collection: collection.key,
        title: collection.title,
        tracks,
        folder: folders::downloads(&settings.download_folder),
        pattern: settings.download_patterns.of(collection.kind).to_owned(),
        quality: settings.download_quality(),
        cover: true,
        service,
    };
    let mut downloads = DOWNLOADS.guard();
    let Downloads { downloader, index } = &mut *downloads;
    downloader.set_parallel(settings.parallel_downloads());
    let index = index.get_or_insert_with(|| store.downloads());
    let queued = downloader.enqueue(request, index);
    save(store, index);
    let (count, kept) = (queued.downloads.len() as u64, queued.kept as u64);
    let message = match (count, kept) {
        (0, kept) => text::text_count("notice-download-kept", kept),
        (count, 0) => text::text_count("notice-download-queued", count),
        (count, kept) => text_counts("notice-download-queued-kept", &[("count", count), ("kept", kept)], &[]),
    };
    speech::say(message);
    Ok(())
}

fn summary(summary: &Summary) -> String {
    let title = if summary.title.is_empty() { text("nav-downloads") } else { summary.title.clone() };
    let counts = [
        ("downloaded", summary.downloaded as u64),
        ("failed", summary.failed as u64),
        ("cancelled", summary.cancelled as u64),
    ];
    text_counts("notice-downloads-finished", &counts, &[("title", &title)])
}

/// Says which downloads finished or failed since the last call. Runs on Winamp's timer.
pub(crate) fn poll() {
    let Ok(mut downloads) = DOWNLOADS.try_lock() else {
        return;
    };
    let Downloads { downloader, index } = &mut *downloads;
    let store = session::get().map(Session::store);
    for report in downloader.updates() {
        let update = match report {
            Report::Changed(update) => update,
            Report::Finished(finished) => {
                if finished.worth_saying() {
                    speech::say(summary(&finished));
                }
                continue;
            }
        };
        let title = update.track.full_title();
        match update.state {
            DownloadState::Finished(path) => {
                if let (Some(index), Some(store)) = (index.as_mut(), store) {
                    index.add(&update.collection, &update.track, &path);
                    save(store, index);
                }
                if update.alone {
                    speech::say(text_with("notice-downloaded", &[("title", &title)]));
                }
            }
            DownloadState::Failed(error) if update.alone => {
                speech::say(text_with("notice-download-failed", &[("title", &title), ("error", &error)]));
            }
            _ => {}
        }
    }
}

pub(crate) fn cancel_all() {
    let count = DOWNLOADS.guard().downloader.cancel_all();
    speech::say(text::text_count("notice-downloads-cancelled", count as u64));
}

pub(crate) fn say_status() {
    let pending = DOWNLOADS.guard().downloader.pending();
    let running = pending.iter().find_map(|download| match download.state {
        DownloadState::Downloading(percent) => Some((download.track.full_title(), percent)),
        _ => None,
    });
    let message = match (running, pending.first()) {
        (Some((title, percent)), _) => status(&title, percent, pending.len() - 1),
        (None, Some(first)) => status(&first.track.full_title(), 0, pending.len() - 1),
        (None, None) => text("winamp-download-status-idle"),
    };
    speech::say(message);
}

fn status(title: &str, percent: u8, waiting: usize) -> String {
    let counts = [("percent", u64::from(percent)), ("waiting", waiting as u64)];
    text_counts("winamp-download-status-busy", &counts, &[("title", title)])
}
