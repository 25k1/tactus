use super::*;

crate::listed_enum! {
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
    #[serde(rename_all = "lowercase")]
    pub enum Quality {
        #[default]
        Lossless,
        High,
        Normal,
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Codec {
    Mp3,
    Flac,
    FlacMp4,
    Aac,
}

impl Codec {
    pub fn parse(name: &str) -> Codec {
        match name {
            "flac" => Codec::Flac,
            "flac-mp4" => Codec::FlacMp4,
            "aac" | "he-aac" | "aac-mp4" | "he-aac-mp4" => Codec::Aac,
            _ => Codec::Mp3,
        }
    }

    pub fn extension(self) -> &'static str {
        match self {
            Codec::Mp3 => "mp3",
            Codec::Flac => "flac",
            Codec::FlacMp4 | Codec::Aac => "m4a",
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct AudioSource {
    pub url: String,
    pub codec: Codec,
    pub proxy: Option<crate::proxy::Proxy>,
}

impl AudioSource {
    pub fn new(url: impl Into<String>, codec: Codec) -> Self {
        Self { url: url.into(), codec, proxy: None }
    }

    pub fn via(self, proxy: Option<&crate::proxy::Proxy>) -> Self {
        Self { proxy: proxy.cloned(), ..self }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct LyricLine {
    pub time_ms: Option<u64>,
    pub text: String,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Lyrics {
    pub lines: Vec<LyricLine>,
    pub writers: Vec<String>,
}

impl Lyrics {
    pub fn synced(&self) -> bool {
        self.lines.iter().any(|line| line.time_ms.is_some())
    }

    pub fn line_at(&self, position_ms: u64) -> Option<usize> {
        self.lines.iter().rposition(|line| line.time_ms.is_some_and(|time| time <= position_ms))
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct TrackInfo {
    pub track: Track,
    pub artists: Vec<String>,
    pub album_type: String,
    pub release_date: String,
    pub labels: Vec<String>,
    pub lyrics: bool,
    pub synced_lyrics: bool,
    pub credits: Vec<(String, String)>,
    pub disclaimer: String,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct WaveBatch {
    pub session: String,
    pub batch: String,
    pub tracks: Vec<Track>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum WaveEvent {
    RadioStarted,
    TrackStarted { track_id: String },
    TrackFinished { track_id: String, seconds: f64, length: f64 },
    Skip { track_id: String, seconds: f64 },
    Like { track_id: String },
    Unlike { track_id: String },
    Dislike { track_id: String, seconds: f64 },
    Undislike { track_id: String },
}

impl WaveEvent {
    pub fn track_id(&self) -> Option<&str> {
        match self {
            WaveEvent::RadioStarted => None,
            WaveEvent::TrackStarted { track_id }
            | WaveEvent::TrackFinished { track_id, .. }
            | WaveEvent::Skip { track_id, .. }
            | WaveEvent::Like { track_id }
            | WaveEvent::Unlike { track_id }
            | WaveEvent::Dislike { track_id, .. }
            | WaveEvent::Undislike { track_id } => Some(track_id),
        }
    }

    pub fn map_track_id(mut self, map: impl FnOnce(&str) -> String) -> Self {
        match &mut self {
            WaveEvent::RadioStarted => {}
            WaveEvent::TrackStarted { track_id }
            | WaveEvent::TrackFinished { track_id, .. }
            | WaveEvent::Skip { track_id, .. }
            | WaveEvent::Like { track_id }
            | WaveEvent::Unlike { track_id }
            | WaveEvent::Dislike { track_id, .. }
            | WaveEvent::Undislike { track_id } => *track_id = map(track_id),
        }
        self
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct WaveOption {
    pub name: String,
    pub seed: String,
    pub any: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct WaveSetting {
    pub key: String,
    pub name: String,
    pub options: Vec<WaveOption>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct WaveSettings {
    pub contexts: Vec<Station>,
    pub settings: Vec<WaveSetting>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LastWave {
    pub name: String,
    pub seeds: Vec<String>,
}

pub const MY_WAVE: &str = "user:onyourwave";

pub const GENERATED_STATIONS: [&str; 4] =
    ["generative:focus", "generative:energy", "generative:calm", "generative:relax"];

pub fn is_generated(id: &str) -> bool {
    id.starts_with("generative:")
}

const FM_PREFIX: &str = "fm:";

/// The id of a live FM stream: the station, and the regional stream of it the listener hears.
pub fn fm_id(station: &str, stream: &str) -> String {
    format!("{FM_PREFIX}{station}:{stream}")
}

/// The station and stream an FM id names.
pub fn fm_parts(id: &str) -> Option<(&str, &str)> {
    id.strip_prefix(FM_PREFIX)?.split_once(':').filter(|(station, stream)| !station.is_empty() && !stream.is_empty())
}

pub fn fm_station(page: &Page, station: &str, stream: Option<&str>) -> Option<Station> {
    let listed = page.sections.iter().flat_map(|section| &section.items).find_map(|item| match item {
        Item::Station(listed) if fm_parts(&listed.seed).is_some_and(|(name, _)| name == station) => Some(listed),
        _ => None,
    });
    let named = stream.map(|stream| fm_id(station, stream));
    match (listed, named) {
        (Some(listed), named) => Some(Station { seed: named.unwrap_or_else(|| listed.seed.clone()), ..listed.clone() }),
        (None, Some(seed)) => Some(Station { seed, name: station.to_owned(), ..Station::default() }),
        (None, None) => None,
    }
}

pub fn is_fm(id: &str) -> bool {
    id.starts_with(FM_PREFIX)
}

/// Streams that play on and on instead of being tracks of the catalog: generated music and FM radio.
pub fn is_live(id: &str) -> bool {
    is_generated(id) || is_fm(id)
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct GeneratedStream {
    pub station: String,
    pub id: String,
    pub url: String,
    pub title: String,
    pub subtitle: String,
}

impl GeneratedStream {
    pub fn track(&self) -> Track {
        Track { id: self.station.clone(), title: self.title.clone(), artist: self.subtitle.clone(), ..Track::default() }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StreamEvent {
    Started,
    Play,
    Pause,
}

impl StreamEvent {
    pub fn name(self) -> &'static str {
        match self {
            StreamEvent::Started => "streamStarted",
            StreamEvent::Play => "streamPlay",
            StreamEvent::Pause => "streamPause",
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct RemoteQueue {
    pub id: String,
    pub track_ids: Vec<String>,
    pub index: usize,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct StreamProgress {
    pub track_id: String,
    pub position_ms: u64,
    pub length_ms: u64,
    pub finished: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ProgressSync {
    pub stamp: String,
    pub streams: Vec<StreamProgress>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ContextKind {
    #[default]
    Various,
    Album,
    Artist,
    Playlist,
    Radio,
}

impl ContextKind {
    pub fn as_str(self) -> &'static str {
        match self {
            ContextKind::Various => "various",
            ContextKind::Album => "album",
            ContextKind::Artist => "artist",
            ContextKind::Playlist => "playlist",
            ContextKind::Radio => "radio",
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PlayContext {
    pub kind: ContextKind,
    pub id: String,
    pub description: String,
}

impl PlayContext {
    pub fn various(description: impl Into<String>) -> Self {
        Self { kind: ContextKind::Various, id: String::new(), description: description.into() }
    }

    pub fn radio(seeds: &[String]) -> Self {
        let id = seeds.join(",");
        Self { kind: ContextKind::Radio, description: id.clone(), id }
    }

    pub fn of(subject: Option<&Item>, description: impl Into<String>) -> Self {
        match subject.and_then(View::of) {
            Some(view) => Self::of_view(&view, description),
            None => Self::various(description),
        }
    }

    pub fn of_view(view: &View, description: impl Into<String>) -> Self {
        let (kind, id) = match view {
            View::Album(id) => (ContextKind::Album, id.clone()),
            View::Artist(id) => (ContextKind::Artist, id.clone()),
            View::Playlist(key) => (ContextKind::Playlist, key.qualified()),
            _ => return Self::various(description),
        };
        Self { kind, id, description: description.into() }
    }

    pub fn playlist_id(&self) -> Option<&str> {
        (self.kind == ContextKind::Playlist && !self.id.is_empty()).then_some(self.id.as_str())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlayEnd {
    Finished,
    Skipped,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct WaveRef {
    pub session: String,
    pub batch: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Play {
    pub track: Track,
    pub played_seconds: u32,
    pub from: String,
    pub context: PlayContext,
    pub end: PlayEnd,
    pub wave: Option<WaveRef>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fm_ids_round_trip_and_count_as_live() {
        let id = fm_id("32radio", "32radio-bryansk");
        assert_eq!(fm_parts(&id), Some(("32radio", "32radio-bryansk")));
        assert!(is_fm(&id) && is_live(&id) && is_live("generative:focus"));
        assert!(!is_live("123") && fm_parts("fm:station").is_none());
        let station = Item::Station(Station { seed: id, name: "32".into(), ..Station::default() });
        assert_eq!((station.target(), station.seed()), (None, None));
    }

    #[test]
    fn fm_links_find_the_listed_station_or_the_stream_they_name() {
        let europa =
            Station { seed: fm_id("europa", "europa-moscow"), name: "Europa Plus".into(), ..Station::default() };
        let page = Page {
            sections: vec![Section::new(SectionKind::Stations, "", vec![Item::Station(europa.clone())])],
            ..Page::default()
        };
        assert_eq!(fm_station(&page, "europa", None), Some(europa.clone()));
        let spb = fm_station(&page, "europa", Some("europa-spb")).unwrap();
        assert_eq!((spb.seed.as_str(), spb.name.as_str()), ("fm:europa:europa-spb", "Europa Plus"));
        let unlisted = fm_station(&page, "dfm", Some("dfm-russia")).unwrap();
        assert_eq!((unlisted.seed.as_str(), unlisted.name.as_str()), ("fm:dfm:dfm-russia", "dfm"));
        assert_eq!(fm_station(&page, "dfm", None), None);
    }
}
