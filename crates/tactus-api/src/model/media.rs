use super::*;

/// `m:ss`, or `h:mm:ss` from an hour up.
pub fn format_duration(milliseconds: u64) -> String {
    let seconds = milliseconds / 1000;
    let (hours, minutes, seconds) = (seconds / 3600, seconds / 60 % 60, seconds % 60);
    if hours > 0 { format!("{hours}:{minutes:02}:{seconds:02}") } else { format!("{minutes}:{seconds:02}") }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct PlaylistKey {
    pub owner: String,
    pub id: String,
}

impl PlaylistKey {
    pub fn new(owner: impl ToString, id: impl ToString) -> Self {
        Self { owner: owner.to_string(), id: id.to_string() }
    }

    pub fn seed(&self) -> String {
        format!("playlist:{}_{}", self.owner, self.id)
    }

    pub fn qualified(&self) -> String {
        format!("{}:{}", self.owner, self.id)
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Track {
    pub id: String,
    pub title: String,
    pub version: String,
    pub artist: String,
    pub artist_id: String,
    pub album: String,
    pub album_id: String,
    pub year: u32,
    pub genre: String,
    pub cover: String,
    pub duration_ms: u64,
    pub explicit: bool,
    pub episode: bool,
    pub loudness: Option<Loudness>,
    pub isrc: String,
    pub published: String,
    /// The listener uploaded the file, so its title and artist are theirs to change.
    pub uploaded: bool,
    #[serde(skip)]
    pub chart: Option<ChartPosition>,
    #[serde(skip)]
    pub played: bool,
    #[serde(skip)]
    pub downloaded: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Trend {
    New,
    Same,
    Up(u32),
    Down(u32),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ChartPosition {
    pub position: u32,
    pub trend: Trend,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Loudness {
    pub integrated: f32,
    pub peak: f32,
}

impl Track {
    pub fn qualified_id(&self) -> String {
        if self.album_id.is_empty() { self.id.clone() } else { format!("{}:{}", self.id, self.album_id) }
    }

    pub fn full_title(&self) -> String {
        if self.version.is_empty() { self.title.clone() } else { format!("{} ({})", self.title, self.version) }
    }
}

crate::listed_enum! {
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub enum AlbumKind {
        #[default]
        Music,
        Single,
        Podcast,
        Audiobook,
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Album {
    pub id: String,
    pub title: String,
    pub artist: String,
    pub artist_id: String,
    pub year: u32,
    pub track_count: u32,
    pub genre: String,
    pub kind: AlbumKind,
    pub label_id: String,
    pub label: String,
    pub release_date: String,
    pub upcoming: bool,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Artist {
    pub id: String,
    pub name: String,
    pub genres: String,
    pub listeners: u64,
    pub likes: u64,
    pub countries: String,
    pub since: u32,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Playlist {
    pub key: PlaylistKey,
    pub title: String,
    pub owner: String,
    pub track_count: u32,
    pub public: bool,
    pub description: String,
    pub collective: bool,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Station {
    pub seed: String,
    pub name: String,
    pub category: String,
    /// Set when the station is a joint wave room the listener is in.
    pub room: String,
}

impl Station {
    /// A joint wave seeded by two listeners, which the service can find a room for.
    pub fn is_joint(&self) -> bool {
        self.room.is_empty() && self.seed.split(',').filter(|seed| seed.starts_with("user:")).count() >= 2
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Tag {
    pub id: String,
    pub title: String,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Genre {
    pub id: String,
    pub title: String,
    pub seed: String,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Category {
    pub id: String,
    pub title: String,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Link {
    pub title: String,
    pub url: String,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Concert {
    pub id: String,
    pub title: String,
    pub city: String,
    pub place: String,
    pub date: String,
    pub price: String,
    pub url: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ConcertLocation {
    pub id: String,
    pub name: String,
}

pub const CHART_REGIONS: [&str; 6] = ["russia", "world", "kazakhstan", "belarus", "uzbekistan", "georgia"];

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Chart {
    pub region: String,
}

/// Charts of albums and podcasts rather than of tracks.
pub const RELEASE_CHARTS: [&str; 2] = ["albums", "podcasts"];

impl Chart {
    pub fn new(region: &str) -> Self {
        Self { region: region.to_owned() }
    }

    pub fn lists_tracks(&self) -> bool {
        !RELEASE_CHARTS.contains(&self.region.as_str())
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Item {
    Track(Track),
    Album(Album),
    Artist(Artist),
    Playlist(Playlist),
    Station(Station),
    Tag(Tag),
    Genre(Genre),
    Category(Category),
    Link(Link),
    Chart(Chart),
    Concert(Concert),
}

impl Item {
    pub fn track(&self) -> Option<&Track> {
        match self {
            Item::Track(track) => Some(track),
            _ => None,
        }
    }

    pub fn title(&self) -> String {
        match self {
            Item::Track(track) => track.full_title(),
            Item::Album(album) => album.title.clone(),
            Item::Artist(artist) => artist.name.clone(),
            Item::Playlist(playlist) => playlist.title.clone(),
            Item::Station(station) => station.name.clone(),
            Item::Tag(tag) => tag.title.clone(),
            Item::Genre(genre) => genre.title.clone(),
            Item::Category(category) => category.title.clone(),
            Item::Link(link) => link.title.clone(),
            Item::Chart(chart) => chart.region.clone(),
            Item::Concert(concert) => concert.title.clone(),
        }
    }

    pub fn target(&self) -> Option<Target> {
        Some(match self {
            Item::Track(track) => Target::Track(track.clone()),
            Item::Album(album) => Target::Album(album.id.clone()),
            Item::Artist(artist) => Target::Artist(artist.id.clone()),
            Item::Playlist(playlist) => Target::Playlist(playlist.key.clone()),
            Item::Station(station) if is_fm(&station.seed) => return None,
            Item::Station(station) => Target::Wave(station.seed.clone()),
            Item::Tag(_) | Item::Genre(_) | Item::Category(_) | Item::Link(_) | Item::Chart(_) | Item::Concert(_) => {
                return None;
            }
        })
    }

    pub fn seed(&self) -> Option<String> {
        Some(match self {
            Item::Track(track) => format!("track:{}", track.id),
            Item::Album(album) => format!("album:{}", album.id),
            Item::Artist(artist) => format!("artist:{}", artist.id),
            Item::Playlist(playlist) => playlist.key.seed(),
            Item::Station(station) if is_fm(&station.seed) => return None,
            Item::Station(station) => station.seed.clone(),
            Item::Genre(genre) if !genre.seed.is_empty() => genre.seed.clone(),
            Item::Genre(_) => return None,
            Item::Tag(_) | Item::Category(_) | Item::Link(_) | Item::Chart(_) | Item::Concert(_) => return None,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_durations() {
        assert_eq!(format_duration(0), "0:00");
        assert_eq!(format_duration(61_500), "1:01");
        assert_eq!(format_duration(3_725_000), "1:02:05");
    }
}
