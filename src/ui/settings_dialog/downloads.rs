use super::*;
use tactus_core::download::{ALBUM_PATTERNS, MAX_PARALLEL, PLAYLIST_PATTERNS, TRACK_PATTERNS};

pub(super) struct Downloads {
    folder: DirPickerCtrl,
    quality: Choice,
    tracks: ComboBox,
    album: ComboBox,
    playlist: ComboBox,
    parallel: SpinCtrl,
    cover: CheckBox,
}

impl Downloads {
    pub(super) fn new(notebook: &Notebook, old: &Settings) -> Self {
        let (panel, sizer) = page(notebook, &fl!("settings-downloads"));
        let folder = field(&sizer, &panel, &fl!("settings-download-folder"), true, || {
            DirPickerCtrl::builder(&panel)
                .with_message(&fl!("settings-download-folder"))
                .with_path(&old.download_folder().to_string_lossy())
                .build()
        });
        let quality = field(&sizer, &panel, &fl!("settings-download-quality"), false, || {
            quality_choice(&panel, old.download_quality)
        });
        let patterns = &old.download_patterns;
        let tracks = field(&sizer, &panel, &fl!("settings-download-tracks-pattern"), true, || {
            editable(&panel, &TRACK_PATTERNS, &patterns.tracks)
        });
        let album = field(&sizer, &panel, &fl!("settings-download-album-pattern"), true, || {
            editable(&panel, &ALBUM_PATTERNS, &patterns.album)
        });
        let playlist = field(&sizer, &panel, &fl!("settings-download-playlist-pattern"), true, || {
            editable(&panel, &PLAYLIST_PATTERNS, &patterns.playlist)
        });
        add(&sizer, &label(&panel, &fl!("settings-download-template-hint")));
        let parallel = field(&sizer, &panel, &fl!("settings-download-parallel"), false, || {
            SpinCtrl::builder(&panel)
                .with_min_value(1)
                .with_max_value(MAX_PARALLEL as i32)
                .with_initial_value(i32::from(old.download_parallel))
                .build()
        });
        let cover = check(&panel, &fl!("settings-embed-cover"), old.embed_cover);
        add(&sizer, &cover);
        panel.set_sizer(sizer, true);
        Self { folder, quality, tracks, album, playlist, parallel, cover }
    }
}

fn pattern(combo: &ComboBox, fallback: &str) -> String {
    let typed = combo.get_value().trim().to_owned();
    if typed.is_empty() { fallback.to_owned() } else { typed }
}

impl Tab for Downloads {
    fn apply(&self, settings: &mut Settings) {
        settings.download_dir = tactus_core::settings::portable_path(&self.folder.get_path());
        settings.download_quality = chosen_quality(&self.quality);
        settings.download_patterns.tracks = pattern(&self.tracks, TRACK_PATTERNS[0]);
        settings.download_patterns.album = pattern(&self.album, ALBUM_PATTERNS[0]);
        settings.download_patterns.playlist = pattern(&self.playlist, PLAYLIST_PATTERNS[0]);
        settings.download_parallel = u8::try_from(self.parallel.value().clamp(1, MAX_PARALLEL as i32)).unwrap_or(1);
        settings.embed_cover = self.cover.is_checked();
    }
}
