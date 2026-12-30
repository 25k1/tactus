use crate::library;
use std::sync::atomic::{AtomicIsize, Ordering};
use std::sync::{Arc, Mutex};
use tactus_api::sync::Guard;
use tactus_api::{Lyrics, Track, TrackInfo};
use tactus_winamp::text::{text, text_with};
use tactus_winamp::ui::controls;
use tactus_winamp::ui::dialog::{self, CANCEL, Layout, Page};
use tactus_winamp::{speech, tracks};
use windows_sys::Win32::Foundation::HWND;

const WIDTH: i32 = 520;
const DETAILS_HEIGHT: i32 = 170;
const LYRICS_HEIGHT: i32 = 170;
const DETAILS: u16 = 100;
const COPY_LINK: u16 = 101;
const OPEN_LINK: u16 = 102;
const LYRICS: u16 = 103;

/// The open info dialog, so a late answer never wakes a window that has closed since.
static OPEN: AtomicIsize = AtomicIsize::new(0);

type Fetched = Arc<Mutex<Option<(Option<TrackInfo>, Option<Lyrics>)>>>;

struct Info {
    track: Track,
    link: String,
    fetched: Fetched,
    details: HWND,
    lyrics: HWND,
}

fn basic_details(track: &Track) -> Vec<(String, String)> {
    vec![
        (text("column-title"), track.full_title()),
        (text("column-artist"), track.artist.clone()),
        (text("kind-album"), track.album.clone()),
        (text("column-duration"), tactus_api::format_duration(track.duration_ms)),
    ]
}

fn full_details(info: &TrackInfo) -> Vec<(String, String)> {
    let track = &info.track;
    let yes_no = |value: bool| text(if value { "info-yes" } else { "info-no" });
    let lyrics = match (info.synced_lyrics, info.lyrics) {
        (true, _) => text("info-lyrics-synced"),
        (false, true) => text("info-lyrics-text"),
        _ => text("info-no"),
    };
    let year = if track.year > 0 { track.year.to_string() } else { String::new() };
    [
        ("info-title", track.title.clone()),
        ("info-version", track.version.clone()),
        ("info-artists", info.artists.join(", ")),
        ("info-album", track.album.clone()),
        ("info-album-type", info.album_type.clone()),
        ("info-year", year),
        ("info-release-date", info.release_date.clone()),
        ("info-genre", track.genre.clone()),
        ("info-duration", tactus_api::format_duration(track.duration_ms)),
        ("info-labels", info.labels.join(", ")),
        ("info-explicit", yes_no(track.explicit)),
        ("info-lyrics", lyrics),
        ("info-isrc", track.isrc.clone()),
        ("info-disclaimer", info.disclaimer.clone()),
    ]
    .into_iter()
    .map(|(key, value)| (text(key), value))
    .chain(info.credits.iter().cloned())
    .collect()
}

fn lines(fields: Vec<(String, String)>) -> String {
    fields
        .into_iter()
        .filter(|(_, value)| !value.is_empty())
        .map(|(label, value)| format!("{label}: {value}"))
        .collect::<Vec<_>>()
        .join("\r\n")
}

fn lyrics_text(lyrics: Option<&Lyrics>, track: &Track) -> String {
    let Some(lyrics) = lyrics.filter(|lyrics| !lyrics.lines.is_empty()) else {
        return text_with("lyrics-unavailable", &[("title", &track.full_title())]);
    };
    let mut text: Vec<&str> = lyrics.lines.iter().map(|line| line.text.as_str()).collect();
    let writers = lyrics.writers.join(", ");
    if !writers.is_empty() {
        text.extend(["", writers.as_str()]);
    }
    text.join("\r\n")
}

impl Page for Info {
    fn build(&mut self, layout: &mut Layout) -> HWND {
        self.details =
            layout.field(&text("action-track-info"), DETAILS_HEIGHT, |parent| controls::read_only(parent, DETAILS));
        controls::set_text(self.details, &lines(basic_details(&self.track)));
        self.lyrics = layout.field(&text("info-lyrics"), LYRICS_HEIGHT, |parent| controls::read_only(parent, LYRICS));
        controls::set_text(self.lyrics, &text("status-loading"));
        let buttons = [
            (COPY_LINK, text("menu-copy-link")),
            (OPEN_LINK, text("winamp-open-in-browser")),
            (CANCEL, text("dialog-close")),
        ];
        let buttons: Vec<(u16, &str)> = buttons.iter().map(|(id, label)| (*id, label.as_str())).collect();
        let created = layout.buttons(&buttons);
        if self.link.is_empty() {
            created[..2].iter().for_each(|button| controls::enable(*button, false));
        }
        let dialog = layout.dialog() as isize;
        OPEN.store(dialog, Ordering::Release);
        let (id, fetched) = (self.track.id.clone(), self.fetched.clone());
        tactus_net::spawn_blocking(move || {
            let service = library::service();
            let info = service.as_ref().ok().and_then(|service| service.track_info(&id).ok());
            let lyrics = service.as_ref().ok().and_then(|service| service.lyrics(&id).ok().flatten());
            *fetched.guard() = Some((info, lyrics));
            if OPEN.load(Ordering::Acquire) == dialog {
                dialog::wake(dialog);
            }
        });
        self.details
    }

    fn command(&mut self, dialog: HWND, id: u16) {
        match id {
            COPY_LINK => {
                controls::copy(dialog, &self.link);
                speech::say(text("notice-link-copied"));
            }
            OPEN_LINK => controls::open_url(&self.link),
            _ => {}
        }
    }

    fn update(&mut self, _dialog: HWND) {
        let Some((info, lyrics)) = self.fetched.guard().take() else {
            return;
        };
        if let Some(info) = info {
            controls::set_text(self.details, &lines(full_details(&info)));
        }
        controls::set_text(self.lyrics, &lyrics_text(lyrics.as_ref(), &self.track));
    }
}

pub(crate) fn show(owner: HWND, track: &Track) {
    let mut page = Info {
        track: track.clone(),
        link: tracks::web_link(track),
        fetched: Fetched::default(),
        details: std::ptr::null_mut(),
        lyrics: std::ptr::null_mut(),
    };
    dialog::show(owner, &tracks::display(track), WIDTH, &mut page);
    OPEN.store(0, Ordering::Release);
}

#[cfg(test)]
mod tests {
    use super::*;
    use tactus_api::LyricLine;

    #[test]
    fn lyrics_end_with_their_writers() {
        let track = Track { title: "Song".into(), ..Track::default() };
        let lyrics = Lyrics {
            lines: ["One", "Two"].map(|text| LyricLine { text: text.into(), time_ms: None }).to_vec(),
            writers: vec!["A. Writer".into()],
        };
        assert_eq!(lyrics_text(Some(&lyrics), &track), "One\r\nTwo\r\n\r\nA. Writer");
        assert!(!lyrics_text(None, &track).is_empty());
    }

    #[test]
    fn details_skip_empty_fields_and_keep_credits() {
        let info = TrackInfo {
            track: Track { title: "Song".into(), ..Track::default() },
            credits: vec![("Producer".into(), "Someone".into())],
            ..TrackInfo::default()
        };
        let text = lines(full_details(&info));
        assert!(text.ends_with("Producer: Someone"));
        assert!(!text.contains(": \r\n"));
    }
}
