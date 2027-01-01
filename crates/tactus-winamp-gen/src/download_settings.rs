use crate::session::{self, Session};
use std::ptr::null_mut;
use tactus_api::Quality;
use tactus_stream::download::{ALBUM_PATTERNS, MAX_PARALLEL, PLAYLIST_PATTERNS, Patterns, TRACK_PATTERNS};
use tactus_winamp::text::{self, text};
use tactus_winamp::ui::dialog::{self, CANCEL, Layout, OK, Page};
use tactus_winamp::ui::{controls, folder};
use tactus_winamp::{folders, winamp};
use windows_sys::Win32::Foundation::HWND;

const WIDTH: i32 = 420;
const FOLDER: u16 = 100;
const BROWSE: u16 = 101;
const QUALITY: u16 = 102;
const TRACKS: u16 = 103;
const ALBUM: u16 = 104;
const PLAYLIST: u16 = 105;
const PARALLEL: u16 = 106;

struct DownloadSettings {
    session: &'static Session,
    folder: HWND,
    quality: HWND,
    patterns: [HWND; 3],
    parallel: HWND,
}

fn saved_folder(typed: &str) -> String {
    let typed = typed.trim();
    if std::path::Path::new(typed) == folders::default_downloads() { String::new() } else { typed.to_owned() }
}

fn typed_pattern(field: HWND, fallback: &str) -> String {
    let pattern = controls::text(field).trim().to_owned();
    if pattern.is_empty() { fallback.to_owned() } else { pattern }
}

impl DownloadSettings {
    fn browse(&self, dialog: HWND) {
        let typed = folders::downloads(&controls::text(self.folder));
        let title = text::plain(&text("winamp-download-folder"));
        match folder::pick_folder(dialog, &title, &typed) {
            Ok(Some(chosen)) => controls::set_text(self.folder, &chosen.to_string_lossy()),
            Ok(None) => {}
            Err(error) => {
                tactus_winamp::log::write(&error);
                winamp::message(dialog, &error.to_string());
            }
        }
        controls::focus(self.folder);
    }
}

impl Page for DownloadSettings {
    fn build(&mut self, layout: &mut Layout) -> HWND {
        let current = self.session.store().settings();
        self.folder = layout.line(&text("winamp-download-folder"), |parent| controls::edit(parent, FOLDER));
        controls::set_text(self.folder, &folders::downloads(&current.download_folder).to_string_lossy());
        layout.buttons(&[(BROWSE, &text("winamp-browse-folder"))]);
        self.quality = layout.line(&text("winamp-download-quality"), |parent| controls::combo(parent, QUALITY));
        let qualities = Quality::ALL.map(crate::settings::quality_label);
        let quality = Quality::ALL.iter().position(|known| *known == current.download_quality()).unwrap_or(0);
        controls::fill_combo(self.quality, &qualities, quality);
        let patterns = &current.download_patterns;
        let fields = [
            ("winamp-download-tracks", TRACKS, &patterns.tracks),
            ("winamp-download-album", ALBUM, &patterns.album),
            ("winamp-download-playlist", PLAYLIST, &patterns.playlist),
        ];
        self.patterns = fields.map(|(label, id, pattern)| {
            let field = layout.line(&text(label), |parent| controls::edit(parent, id));
            controls::set_text(field, pattern);
            field
        });
        layout.note(&text("settings-download-template-hint"));
        self.parallel = layout.line(&text("winamp-download-parallel"), |parent| controls::combo(parent, PARALLEL));
        let counts: Vec<String> = (1..=MAX_PARALLEL).map(|count| count.to_string()).collect();
        controls::fill_combo(self.parallel, &counts, current.parallel_downloads() - 1);
        layout.buttons(&[(OK, &text("dialog-ok")), (CANCEL, &text("dialog-cancel"))]);
        self.folder
    }

    fn command(&mut self, dialog: HWND, id: u16) {
        if id == BROWSE {
            self.browse(dialog);
        }
    }

    fn accept(&mut self, dialog: HWND) -> bool {
        let folder = saved_folder(&controls::text(self.folder));
        let quality = controls::combo_selection(self.quality).and_then(|index| Quality::ALL.get(index)).copied();
        let patterns = Patterns {
            tracks: typed_pattern(self.patterns[0], TRACK_PATTERNS[0]),
            album: typed_pattern(self.patterns[1], ALBUM_PATTERNS[0]),
            playlist: typed_pattern(self.patterns[2], PLAYLIST_PATTERNS[0]),
        };
        let parallel = controls::combo_selection(self.parallel).filter(|index| *index < MAX_PARALLEL);
        let saved = self.session.store().update_settings(|settings| {
            settings.download_folder = folder;
            settings.download_quality = quality.or(settings.download_quality);
            settings.download_patterns = patterns;
            if let Some(index) = parallel {
                settings.download_parallel = index as u8 + 1;
            }
        });
        if let Err(error) = saved {
            winamp::message(dialog, &text::error(&error));
            return false;
        }
        true
    }
}

pub(crate) fn show(owner: HWND) {
    let Some(session) = session::get() else {
        return;
    };
    let mut page = DownloadSettings {
        session,
        folder: null_mut(),
        quality: null_mut(),
        patterns: [null_mut(); 3],
        parallel: null_mut(),
    };
    dialog::show(owner, &text::plain(&text("winamp-download-settings")).replace('…', ""), WIDTH, &mut page);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_default_folder_is_saved_as_empty_so_it_follows_the_music_folder() {
        assert_eq!(saved_folder(&format!(" {} ", folders::default_downloads().display())), "");
        assert_eq!(saved_folder("D:\\Music"), "D:\\Music");
    }
}
