//! Fluent message keys for model values, shared by the app and the Winamp plugins.

use crate::error::ErrorKind;
use crate::{Album, AlbumKind, Quality, SectionKind};

const STATION_CATEGORIES: [(&str, &str); 5] = [
    ("genre", "station-genres"),
    ("mood", "station-moods"),
    ("activity", "station-activities"),
    ("epoch", "station-eras"),
    ("local", "station-local"),
];

const CHARTS: [(&str, &str); 8] = [
    ("russia", "chart-russia"),
    ("world", "chart-world"),
    ("kazakhstan", "chart-kazakhstan"),
    ("belarus", "chart-belarus"),
    ("uzbekistan", "chart-uzbekistan"),
    ("georgia", "chart-georgia"),
    ("albums", "chart-albums"),
    ("podcasts", "chart-podcasts"),
];

const MONTHS: [&str; 12] = [
    "month-january",
    "month-february",
    "month-march",
    "month-april",
    "month-may",
    "month-june",
    "month-july",
    "month-august",
    "month-september",
    "month-october",
    "month-november",
    "month-december",
];

fn find(table: &[(&str, &'static str)], code: &str) -> Option<&'static str> {
    table.iter().find(|(known, _)| *known == code).map(|(_, key)| *key)
}

pub fn station_category(code: &str) -> Option<&'static str> {
    find(&STATION_CATEGORIES, code)
}

pub fn chart(region: &str) -> Option<&'static str> {
    find(&CHARTS, region)
}

pub fn date(iso: &str, text: impl Fn(&str) -> String) -> Option<String> {
    let mut parts = iso.splitn(3, '-').map(str::parse::<u32>);
    let (Some(Ok(year)), Some(Ok(month)), Some(Ok(day))) = (parts.next(), parts.next(), parts.next()) else {
        return None;
    };
    let month = MONTHS.get(usize::try_from(month).ok()?.checked_sub(1)?)?;
    (1..=31).contains(&day).then(|| format!("{day} {} {year}", text(month)))
}

pub fn released(album: &Album, text: impl Fn(&str) -> String) -> String {
    date(&album.release_date, text)
        .unwrap_or_else(|| if album.year == 0 { String::new() } else { album.year.to_string() })
}

/// The visible title of a section, given a way to look a message key up.
pub fn section(kind: SectionKind, title: &str, text: impl Fn(&str) -> String) -> String {
    let translated = |key: Option<&str>| key.map_or_else(|| title.to_owned(), &text);
    match kind {
        SectionKind::Stations => translated(station_category(title)),
        SectionKind::NewReleases | SectionKind::NewPlaylists | SectionKind::Other if !title.is_empty() => {
            title.to_owned()
        }
        SectionKind::NewEpisodes if !title.is_empty() => format!("{}: {title}", text("section-new-episodes")),
        SectionKind::Day => date(title, &text).unwrap_or_else(|| title.to_owned()),
        kind => translated(kind.label_key()),
    }
}

impl SectionKind {
    pub fn label_key(self) -> Option<&'static str> {
        Some(match self {
            SectionKind::Best => "section-all",
            SectionKind::Tracks => "section-tracks",
            SectionKind::Albums => "section-albums",
            SectionKind::AppearsOn => "section-appears-on",
            SectionKind::Artists => "section-artists",
            SectionKind::SimilarArtists => "section-similar-artists",
            SectionKind::Playlists => "section-playlists",
            SectionKind::Podcasts => "section-podcasts",
            SectionKind::Episodes => "section-episodes",
            SectionKind::Suggestions => "section-suggestions",
            SectionKind::DislikedTracks => "section-disliked-tracks",
            SectionKind::DislikedArtists => "section-disliked-artists",
            SectionKind::Similar => "section-similar",
            SectionKind::Versions => "section-versions",
            SectionKind::Editions => "section-editions",
            SectionKind::Links => "section-links",
            SectionKind::Charts => "section-charts",
            SectionKind::FollowedReleases => "section-followed-releases",
            SectionKind::GenreReleases => "section-genre-releases",
            SectionKind::RecommendedArtists => "section-recommended-artists",
            SectionKind::Genres => "section-genres",
            SectionKind::Categories => "section-categories",
            SectionKind::NewEpisodes => "section-new-episodes",
            SectionKind::Pinned => "section-pinned",
            SectionKind::Moments => "section-moments",
            SectionKind::Generated => "section-generated",
            SectionKind::Discography => "section-discography",
            SectionKind::Concerts => "section-concerts",
            SectionKind::NewReleases => "section-new-releases",
            SectionKind::NewPlaylists => "section-new-playlists",
            SectionKind::ContinueListening => "section-continue-listening",
            SectionKind::Bookshelf => "section-bookshelf",
            SectionKind::LikedWaves => "section-liked-waves",
            SectionKind::SearchHistory => "section-search-history",
            SectionKind::Waves => "section-waves",
            SectionKind::WaveRooms => "section-wave-rooms",
            SectionKind::TopArtists => "section-top-artists",
            SectionKind::InYourCollection => "section-in-your-collection",
            SectionKind::InYourWave => "section-in-your-wave",
            SectionKind::Upcoming => "section-upcoming",
            SectionKind::Presaves => "section-presaves",
            SectionKind::Stations | SectionKind::Day | SectionKind::Other => return None,
        })
    }
}

impl AlbumKind {
    pub fn label_key(self) -> &'static str {
        match self {
            AlbumKind::Music => "kind-album",
            AlbumKind::Single => "kind-single",
            AlbumKind::Podcast => "kind-podcast",
            AlbumKind::Audiobook => "kind-audiobook",
        }
    }
}

impl Quality {
    pub fn label_key(self) -> &'static str {
        match self {
            Quality::Lossless => "quality-lossless",
            Quality::High => "quality-high",
            Quality::Normal => "quality-normal",
        }
    }
}

impl ErrorKind {
    /// `error-other` takes the error text as `$detail`.
    pub fn label_key(self) -> &'static str {
        match self {
            ErrorKind::Network => "error-network",
            ErrorKind::SignedOut => "error-signed-out",
            ErrorKind::Expired => "error-expired",
            ErrorKind::NotFound => "error-not-found",
            ErrorKind::Subscription => "error-subscription",
            ErrorKind::Region => "error-region",
            ErrorKind::RateLimited => "error-rate-limited",
            ErrorKind::Server => "error-server",
            ErrorKind::Audio => "error-audio",
            ErrorKind::Storage => "error-storage",
            ErrorKind::Unsupported => "error-unsupported",
            ErrorKind::Other => "error-other",
        }
    }
}

/// Every key this module can return, so the translations can be checked for gaps.
pub fn all_keys() -> Vec<&'static str> {
    SectionKind::ALL
        .into_iter()
        .filter_map(SectionKind::label_key)
        .chain(AlbumKind::ALL.map(AlbumKind::label_key))
        .chain(Quality::ALL.map(Quality::label_key))
        .chain(ErrorKind::ALL.map(ErrorKind::label_key))
        .chain(STATION_CATEGORIES.map(|(_, key)| key))
        .chain(CHARTS.map(|(_, key)| key))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(key: &str) -> String {
        format!("<{key}>")
    }

    #[test]
    fn titles_sections_like_both_frontends() {
        assert_eq!(section(SectionKind::Tracks, "ignored", text), "<section-tracks>");
        assert_eq!(section(SectionKind::Stations, "mood", text), "<station-moods>");
        assert_eq!(section(SectionKind::Stations, "space", text), "space");
        assert_eq!(section(SectionKind::NewReleases, "", text), "<section-new-releases>");
        assert_eq!(section(SectionKind::NewReleases, "Fresh", text), "Fresh");
        assert_eq!(section(SectionKind::NewEpisodes, "Show", text), "<section-new-episodes>: Show");
        assert_eq!(section(SectionKind::Other, "", text), "");
        assert_eq!(section(SectionKind::Day, "2026-12-30", text), "30 <month-december> 2026");
        assert_eq!(section(SectionKind::Day, "yesterday", text), "yesterday");
    }

    #[test]
    fn reads_dates_out_and_albums_by_their_release() {
        assert_eq!(date("2027-01-02", text).as_deref(), Some("2 <month-january> 2027"));
        assert_eq!(date("2027-13-02", text), None);
        assert_eq!(date("2027-01-00", text), None);
        assert_eq!(date("", text), None);
        let album = Album { year: 2011, release_date: "2011-01-01".into(), ..Album::default() };
        assert_eq!(released(&album, text), "1 <month-january> 2011");
        assert_eq!(released(&Album { release_date: String::new(), ..album }, text), "2011");
        assert_eq!(released(&Album::default(), text), "");
    }
}
