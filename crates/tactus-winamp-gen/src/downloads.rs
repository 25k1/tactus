use crate::session::Session;
use std::collections::HashMap;
use std::sync::{LazyLock, Mutex};
use tactus_api::error::Result;
use tactus_api::sync::Guard;
use tactus_api::{Track, is_generated};
use tactus_stream::download::{DownloadState, Downloader, Job, TEMPLATES, render_path};
use tactus_winamp::text::{self, text_with};
use tactus_winamp::{folders, log, speech};

struct Downloads {
    downloader: Downloader,
    titles: HashMap<u64, String>,
}

static DOWNLOADS: LazyLock<Mutex<Downloads>> = LazyLock::new(|| {
    Mutex::new(Downloads { downloader: Downloader::new(|message| log::write(message)), titles: HashMap::new() })
});

/// Saves tracks as tagged files in the download folder, numbering them when they come from one album or playlist.
pub(crate) fn start(session: &Session, tracks: Vec<Track>, numbered: bool) -> Result<()> {
    let tracks: Vec<Track> = tracks.into_iter().filter(|track| !is_generated(&track.id)).collect();
    if tracks.is_empty() {
        return Ok(());
    }
    let service = session.service()?;
    let settings = session.store().settings();
    let folder = folders::downloads(&settings.download_folder);
    let count = tracks.len();
    let mut downloads = DOWNLOADS.guard();
    for (index, track) in tracks.into_iter().enumerate() {
        let number = numbered.then_some(index + 1);
        let title = track.full_title();
        let job = Job {
            path: render_path(&folder, TEMPLATES[0], &track, number),
            track,
            number,
            quality: settings.quality,
            cover: true,
            service: service.clone(),
        };
        let download = downloads.downloader.enqueue(job);
        downloads.titles.insert(download.id, title);
    }
    speech::say(text::text_count("notice-download-queued", count as u64));
    Ok(())
}

/// Says which downloads finished or failed since the last call. Runs on Winamp's timer.
pub(crate) fn poll() {
    let Ok(mut downloads) = DOWNLOADS.try_lock() else {
        return;
    };
    let updates: Vec<_> = downloads.downloader.updates().collect();
    for update in updates {
        let message = match update.state {
            DownloadState::Finished(_) => {
                let title = downloads.titles.remove(&update.id).unwrap_or_default();
                text_with("notice-downloaded", &[("title", &title)])
            }
            DownloadState::Failed(error) => {
                let title = downloads.titles.remove(&update.id).unwrap_or_default();
                text_with("notice-download-failed", &[("title", &title), ("error", &error)])
            }
            DownloadState::Queued | DownloadState::Downloading(_) => continue,
        };
        speech::say(message);
    }
}
