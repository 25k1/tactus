use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use tactus_api::{SectionKind, Track, View};

pub const LIKED: &str = "liked";

pub const TRACK_PATTERNS: [&str; 3] = ["{artist}/{title}", "{artist} - {title}", "{title}"];
pub const ALBUM_PATTERNS: [&str; 4] = [
    "{artist}/{number} {title}",
    "{artist}/{album} - {number} {title}",
    "{artist}/{album}/{number} {title}",
    "{album}/{number} {title}",
];
pub const PLAYLIST_PATTERNS: [&str; 3] =
    ["{playlist}/{number} {artist} - {title}", "{playlist}/{artist} - {title}", "{playlist}/{artist}/{title}"];

tactus_api::listed_enum! {
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
    pub enum Kind {
        #[default]
        Tracks,
        Album,
        Playlist,
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Patterns {
    pub tracks: String,
    pub album: String,
    pub playlist: String,
}

impl Default for Patterns {
    fn default() -> Self {
        Self {
            tracks: TRACK_PATTERNS[0].to_owned(),
            album: ALBUM_PATTERNS[0].to_owned(),
            playlist: PLAYLIST_PATTERNS[0].to_owned(),
        }
    }
}

impl Patterns {
    pub fn of(&self, kind: Kind) -> &str {
        match kind {
            Kind::Tracks => &self.tracks,
            Kind::Album => &self.album,
            Kind::Playlist => &self.playlist,
        }
    }
}

pub fn collection(view: &View, section: Option<SectionKind>) -> (Kind, String) {
    match view {
        View::Album(id) => (Kind::Album, format!("album:{id}")),
        View::Playlist(key) => (Kind::Playlist, format!("playlist:{}", key.qualified())),
        View::Chart(region) => (Kind::Playlist, format!("chart:{region}")),
        View::Collection if section == Some(SectionKind::Tracks) => (Kind::Playlist, LIKED.to_owned()),
        _ => (Kind::Tracks, "tracks".to_owned()),
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Number {
    pub value: usize,
    pub width: usize,
}

impl Number {
    pub fn of(position: usize, total: usize) -> Self {
        Self { value: position + 1, width: total.to_string().len().max(2) }
    }

    fn text(self) -> String {
        format!("{:0width$}", self.value, width = self.width)
    }
}

pub fn safe_file_name(name: &str) -> String {
    let cleaned: String = name
        .chars()
        .map(|c| match c {
            '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*' => '_',
            c if c.is_control() => '_',
            c => c,
        })
        .collect();
    let cleaned = cleaned.trim().trim_end_matches('.').trim();
    cleaned.chars().take(150).collect()
}

pub fn render_path(folder: &Path, pattern: &str, track: &Track, number: Option<Number>, playlist: &str) -> PathBuf {
    let year = if track.year > 0 { track.year.to_string() } else { String::new() };
    let number = number.map_or_default(Number::text);
    let fields = [
        ("{artist}", track.artist.as_str()),
        ("{album}", track.album.as_str()),
        ("{title}", &track.full_title()),
        ("{number}", &number),
        ("{year}", &year),
        ("{genre}", track.genre.as_str()),
        ("{playlist}", playlist),
    ];
    let mut segments: Vec<String> = pattern
        .split(['/', '\\'])
        .map(|segment| {
            let rendered = fields.iter().fold(segment.to_owned(), |text, (key, value)| text.replace(key, value));
            safe_file_name(rendered.trim_matches(|c: char| c == '-' || c.is_whitespace()))
        })
        .filter(|segment| !segment.is_empty())
        .collect();
    if segments.is_empty() || pattern.trim_end().ends_with(['/', '\\']) {
        segments.push(safe_file_name(&track.full_title()));
    }
    if segments.last().is_none_or(String::is_empty) {
        segments.push("track".to_owned());
    }
    let mut path = folder.to_path_buf();
    path.extend(segments.iter().filter(|segment| !segment.is_empty()));
    path
}

#[cfg(test)]
mod tests {
    use super::*;
    use tactus_api::fake::track;

    #[test]
    fn makes_names_safe_for_windows() {
        assert_eq!(safe_file_name("AC/DC - Back: In Black?"), "AC_DC - Back_ In Black_");
        assert_eq!(safe_file_name("  trailing dots... "), "trailing dots");
        assert_eq!(safe_file_name(""), "");
    }

    #[test]
    fn renders_patterns() {
        let folder = Path::new("music");
        let track = track("1");
        let third = Some(Number::of(2, 10));
        assert_eq!(
            render_path(folder, "{artist}/{album}/{number} {title}", &track, third, ""),
            folder.join("Artist").join("Album").join("03 Track 1")
        );
        assert_eq!(
            render_path(folder, "{artist}/{album}/{number} {title}", &track, None, ""),
            folder.join("Artist").join("Album").join("Track 1")
        );
        assert_eq!(render_path(folder, "{artist} - {title}", &track, None, ""), folder.join("Artist - Track 1"));
        assert_eq!(render_path(folder, "{album}/", &track, None, ""), folder.join("Album").join("Track 1"));
        assert_eq!(render_path(folder, "", &track, None, ""), folder.join("Track 1"));
        assert_eq!(
            render_path(folder, PLAYLIST_PATTERNS[0], &track, Some(Number::of(4, 120)), "Liked: mine"),
            folder.join("Liked_ mine").join("005 Artist - Track 1")
        );
        assert_eq!(render_path(folder, "{playlist}/{title}", &track, None, ""), folder.join("Track 1"));
    }

    #[test]
    fn sorts_pages_into_albums_playlists_and_loose_tracks() {
        let key = tactus_api::PlaylistKey { owner: "me".into(), id: "5".into() };
        assert_eq!(collection(&View::Album("7".into()), None), (Kind::Album, "album:7".into()));
        assert_eq!(collection(&View::Playlist(key), None), (Kind::Playlist, "playlist:me:5".into()));
        assert_eq!(collection(&View::Collection, Some(SectionKind::Tracks)), (Kind::Playlist, LIKED.into()));
        assert_eq!(collection(&View::Collection, Some(SectionKind::Albums)).0, Kind::Tracks);
        assert_eq!(collection(&View::Artist("1".into()), Some(SectionKind::Tracks)).0, Kind::Tracks);
    }

    #[test]
    fn picks_the_pattern_of_each_kind() {
        let patterns = Patterns::default();
        assert_eq!(patterns.of(Kind::Tracks), "{artist}/{title}");
        assert_eq!(patterns.of(Kind::Album), "{artist}/{number} {title}");
        assert_eq!(patterns.of(Kind::Playlist), "{playlist}/{number} {artist} - {title}");
    }
}
