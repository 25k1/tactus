use super::*;
use std::io::{BufRead, BufReader};
use std::net::TcpListener;
use std::time::{Duration, Instant};
use tactus_api::fake::{FakeService, track, tracks};

const BODY: &[u8] = b"not really audio";

fn serve() -> String {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap();
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            std::thread::spawn(move || {
                let mut reader = BufReader::new(&stream);
                let mut line = String::new();
                let _ = reader.read_line(&mut line);
                let slow = line.contains("/slow");
                while reader.read_line(&mut line).is_ok_and(|read| read > 2) {}
                let mut stream = &stream;
                let length = if slow { 1_000_000 } else { BODY.len() };
                let _ = write!(stream, "HTTP/1.1 200 OK\r\nContent-Length: {length}\r\nConnection: close\r\n\r\n");
                if slow {
                    for _ in 0..1000 {
                        if stream.write_all(&[0; 1000]).is_err() {
                            return;
                        }
                        std::thread::sleep(Duration::from_millis(20));
                    }
                } else {
                    let _ = stream.write_all(BODY);
                }
            });
        }
    });
    format!("http://{address}")
}

fn service() -> Service {
    let mut service = FakeService::default();
    service.audio_base = Some(serve());
    Arc::new(service)
}

fn folder(name: &str) -> PathBuf {
    let folder = std::env::temp_dir().join(format!("tactus-download-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    folder
}

fn request(service: &Service, folder: &Path, tracks: Vec<Track>) -> Request {
    Request {
        kind: Kind::Playlist,
        collection: "liked".into(),
        title: "Liked".into(),
        tracks,
        folder: folder.to_path_buf(),
        pattern: "{playlist}/{number} {title}".into(),
        quality: Quality::High,
        cover: false,
        service: service.clone(),
    }
}

fn finish(downloader: &mut Downloader, index: &mut Index) -> (Vec<Update>, Summary) {
    let until = Instant::now() + Duration::from_secs(20);
    let mut updates = Vec::new();
    while Instant::now() < until {
        for report in downloader.updates() {
            match report {
                Report::Changed(update) => {
                    if let DownloadState::Finished(path) = &update.state {
                        index.add(&update.collection, &update.track, path);
                    }
                    updates.push(update);
                }
                Report::Finished(summary) => return (updates, summary),
            }
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    panic!("the downloads did not finish: {updates:?}");
}

#[test]
fn downloads_a_playlist_in_parallel_then_only_renames_on_the_next_run() {
    let (service, folder) = (service(), folder("playlist"));
    let (mut downloader, mut index) = (Downloader::new(|_| {}, 2), Index::default());
    let queued = downloader.enqueue(request(&service, &folder, tracks(&["1", "2", "3"])), &mut index);
    assert_eq!((queued.downloads.len(), queued.kept), (3, 0));
    let (updates, summary) = finish(&mut downloader, &mut index);
    assert!(updates.iter().all(|update| !update.alone));
    assert_eq!((summary.total, summary.downloaded, summary.failed), (3, 3, 0));
    let liked = folder.join("Liked");
    assert_eq!(std::fs::read(liked.join("02 Track 2.mp3")).unwrap(), BODY);
    let list = std::fs::read_to_string(summary.playlist_file.unwrap()).unwrap();
    assert!(list.contains("01 Track 1.mp3") && list.contains("03 Track 3.mp3"), "{list}");

    let again = downloader.enqueue(request(&service, &folder, tracks(&["new", "1", "2", "3"])), &mut index);
    assert_eq!((again.downloads.len(), again.kept), (1, 3));
    let (updates, summary) = finish(&mut downloader, &mut index);
    assert!(!updates.is_empty());
    assert_eq!((summary.downloaded, summary.kept), (1, 3));
    for name in ["01 Track new.mp3", "02 Track 1.mp3", "03 Track 2.mp3", "04 Track 3.mp3"] {
        assert!(liked.join(name).is_file(), "{name}");
    }
    assert!(!liked.join("01 Track 1.mp3").exists());
    let list = std::fs::read_to_string(liked.join("Liked.m3u8")).unwrap();
    assert!(list.find("01 Track new").unwrap() < list.find("04 Track 3").unwrap(), "{list}");

    let kept = downloader.enqueue(request(&service, &folder, tracks(&["new", "1", "2", "3"])), &mut index);
    assert_eq!((kept.downloads.len(), kept.kept), (0, 4));
    let _ = std::fs::remove_dir_all(&folder);
}

#[test]
fn cancels_waiting_and_running_downloads_and_drops_their_partial_files() {
    let (service, folder) = (service(), folder("cancel"));
    let (mut downloader, mut index) = (Downloader::new(|_| {}, 1), Index::default());
    let slow = request(&service, &folder, tracks(&["slow", "slow2", "slow3"]));
    let request = Request { kind: Kind::Tracks, pattern: "{title}".into(), ..slow };
    let queued = downloader.enqueue(request, &mut index);
    let until = Instant::now() + Duration::from_secs(10);
    while !downloader.pending().iter().any(|download| matches!(download.state, DownloadState::Downloading(_))) {
        assert!(Instant::now() < until, "nothing started");
        downloader.updates();
        std::thread::sleep(Duration::from_millis(10));
    }
    downloader.cancel(queued.downloads[2].id);
    assert_eq!(downloader.cancel_all(), 2);
    let (updates, summary) = finish(&mut downloader, &mut index);
    assert_eq!((summary.cancelled, summary.downloaded, summary.playlist_file), (3, 0, None));
    assert!(updates.iter().filter(|update| update.state == DownloadState::Cancelled).count() == 3);
    assert!(downloader.pending().is_empty());
    let leftovers = std::fs::read_dir(&folder).map_or(0, Iterator::count);
    assert_eq!(leftovers, 0, "{:?}", std::fs::read_dir(&folder).map(|entries| entries.flatten().collect::<Vec<_>>()));
    let _ = std::fs::remove_dir_all(&folder);
}

#[test]
fn says_single_downloads_on_their_own() {
    let (service, folder) = (service(), folder("single"));
    let (mut downloader, mut index) = (Downloader::new(|_| {}, 3), Index::default());
    let request = Request {
        kind: Kind::Tracks,
        pattern: "{artist}/{title}".into(),
        ..request(&service, &folder, vec![track("1")])
    };
    downloader.enqueue(request, &mut index);
    let (updates, summary) = finish(&mut downloader, &mut index);
    assert!(updates.iter().all(|update| update.alone));
    assert!(!summary.worth_saying());
    assert!(folder.join("Artist").join("Track 1.mp3").is_file());
    assert!(index.has("1"));
    let _ = std::fs::remove_dir_all(&folder);
}
