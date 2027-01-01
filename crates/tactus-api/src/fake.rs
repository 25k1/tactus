use crate::error::{Error, Result};
use crate::model::*;
use crate::service::*;
use crate::sync::Guard;
use crate::{Capabilities, Login, LoginPrompt, Provider, ProviderKind};
use std::collections::HashMap;
use std::sync::Mutex;

pub fn track(id: &str) -> Track {
    Track {
        id: id.to_owned(),
        title: format!("Track {id}"),
        artist: "Artist".into(),
        artist_id: "7".into(),
        album: "Album".into(),
        album_id: "70".into(),
        duration_ms: 180_000,
        ..Track::default()
    }
}

pub fn tracks(ids: &[&str]) -> Vec<Track> {
    ids.iter().map(|id| track(id)).collect()
}

#[derive(Default)]
pub struct FakeService {
    pub pages: HashMap<View, Page>,
    pub library: Library,
    pub calls: Mutex<Vec<String>>,
    pub audio_base: Option<String>,
    demo: bool,
}

fn demo_page(view: &View) -> Page {
    let title = format!("{view:?}");
    let items = (1..=12).map(|index| Item::Track(track(&format!("{index}")))).collect();
    let album = Album { id: "70".into(), title: "Album".into(), artist: "Artist".into(), ..Album::default() };
    Page {
        title: title.clone(),
        sections: vec![
            Section::new(SectionKind::Tracks, title, items).with_more(Some(1)),
            Section::new(SectionKind::Albums, "", vec![Item::Album(album)]),
        ],
        ..Page::default()
    }
}

impl FakeService {
    pub fn demo() -> Self {
        Self { demo: true, ..Self::default() }
    }

    fn record(&self, call: String) {
        self.calls.guard().push(call);
    }

    pub fn calls(&self) -> Vec<String> {
        self.calls.guard().clone()
    }
}

impl AccountService for FakeService {
    fn account(&self) -> Result<Account> {
        Ok(Account { id: "1".into(), login: "tester".into(), name: "Tester".into(), has_plus: true })
    }

    fn account_details(&self) -> Result<AccountDetails> {
        Ok(AccountDetails { name: "Tester".into(), login: "tester".into(), plus: true, ..AccountDetails::default() })
    }

    fn family_invite(&self, id: &str) -> Result<FamilyInvite> {
        self.record(format!("family invite {id}"));
        Ok(FamilyInvite { name: "Parent".into(), has_plus: true })
    }

    fn accept_family_invite(&self, id: &str) -> Result<()> {
        self.record(format!("accept family invite {id}"));
        Ok(())
    }
}

impl CatalogService for FakeService {
    fn page(&self, view: &View) -> Result<Page> {
        self.record(format!("page {view:?}"));
        match self.pages.get(view) {
            Some(page) => Ok(page.clone()),
            None if self.demo => Ok(demo_page(view)),
            None => Err(Error::NotFound(format!("{view:?}"))),
        }
    }

    fn more(&self, view: &View, kind: SectionKind, page: u32) -> Result<Paged> {
        self.record(format!("more {view:?} {kind:?} {page}"));
        let ids = [format!("more{page}a"), format!("more{page}b")];
        Ok(Paged { items: ids.iter().map(|id| Item::Track(track(id))).collect(), next: (page < 1).then_some(page + 1) })
    }

    fn tracks(&self, ids: &[String]) -> Result<Vec<Track>> {
        Ok(ids.iter().map(|id| track(id)).collect())
    }

    fn find_playlist(&self, link: &PlaylistLink) -> Result<PlaylistKey> {
        match link {
            PlaylistLink::Owner { owner, kind } => Ok(PlaylistKey::new(owner, kind)),
            PlaylistLink::Shared(_) => Ok(PlaylistKey::new(5, 1)),
        }
    }

    fn trailer(&self, target: &Target) -> Result<Vec<Track>> {
        self.record(format!("trailer {target:?}"));
        Ok(tracks(&["t1", "t2"]))
    }

    fn continue_listening(&self) -> Result<Option<Track>> {
        Ok(Some(track("2")))
    }

    fn wheel(&self) -> Result<Vec<Station>> {
        let station = |seed: &str, name: &str| Station { seed: seed.into(), name: name.into(), ..Station::default() };
        Ok(vec![station("artist:1", "First"), station("genre:rock", "Rock")])
    }

    fn recap(&self) -> Result<Vec<String>> {
        Ok(vec!["You listened 15112 minutes".into()])
    }

    fn clear_search_history(&self) -> Result<()> {
        self.record("clear search history".to_owned());
        Ok(())
    }

    fn concert_locations(&self) -> Result<Vec<ConcertLocation>> {
        let location = |id: &str, name: &str| ConcertLocation { id: id.into(), name: name.into() };
        Ok(vec![location("213", "Moscow"), location("2", "Saint Petersburg")])
    }
}

impl LibraryService for FakeService {
    fn library(&self) -> Result<Library> {
        Ok(self.library.clone())
    }

    fn playlists(&self) -> Result<Vec<Playlist>> {
        Ok(vec![Playlist { key: PlaylistKey::new(1, 3), title: "Mine".into(), ..Playlist::default() }])
    }

    fn upload(&self, playlist: &PlaylistKey, name: &str, data: Vec<u8>) -> Result<()> {
        self.record(format!("upload {} {name} {}", playlist.id, data.len()));
        Ok(())
    }

    fn set_pin(&self, target: &Target, on: bool) -> Result<()> {
        self.record(format!("pin {on} {target:?}"));
        Ok(())
    }

    fn set_relation(&self, target: &Target, relation: Relation, on: bool) -> Result<()> {
        self.record(format!("{relation:?} {on} {target:?}"));
        Ok(())
    }

    fn set_presave(&self, album_id: &str, on: bool) -> Result<()> {
        self.record(format!("presave {album_id} {on}"));
        Ok(())
    }

    fn join_collective(&self, owner: &str, token: &str) -> Result<()> {
        self.record(format!("join {owner} {token}"));
        Ok(())
    }

    fn create_playlist(&self, title: &str, public: bool) -> Result<Playlist> {
        self.record(format!("create {title} {public}"));
        Ok(Playlist { key: PlaylistKey::new(1, 9), title: title.to_owned(), public, ..Playlist::default() })
    }

    fn edit_playlist(&self, playlist: &PlaylistKey, edit: &PlaylistEdit) -> Result<()> {
        self.record(format!("edit {} {edit:?}", playlist.id));
        Ok(())
    }

    fn change_upload(&self, id: &str, artist: &str, title: &str) -> Result<()> {
        self.record(format!("change upload {id} {artist} - {title}"));
        Ok(())
    }
}

impl PlaybackService for FakeService {
    fn audio_source(&self, id: &str, _quality: Quality) -> Result<AudioSource> {
        let base = self.audio_base.as_deref().unwrap_or("fake:/");
        Ok(AudioSource::new(format!("{base}/{id}"), Codec::Mp3))
    }

    fn on_air(&self, id: &str) -> Result<Vec<Track>> {
        self.record(format!("on air {id}"));
        if !id.starts_with("fm:europa:") {
            return Ok(Vec::new());
        }
        let song = Track { title: "Song".into(), artist: "Singer".into(), album_id: "9".into(), ..track("s1") };
        Ok(vec![song, Track { id: String::new(), title: "Jingle".into(), ..Track::default() }])
    }

    fn report_play(&self, play: &Play) -> Result<()> {
        let wave = play.wave.as_ref().map_or_else(String::new, |wave| format!(" {}/{}", wave.session, wave.batch));
        let (kind, id, end) = (play.context.kind, &play.context.id, play.end);
        self.record(format!("play {} {kind:?} {id} {end:?}{wave}", play.track.id));
        Ok(())
    }

    fn sync_progress(&self, since: &str) -> Result<ProgressSync> {
        self.record(format!("progress since {since}"));
        let stream =
            StreamProgress { track_id: "synced".into(), position_ms: 95_000, length_ms: 600_000, finished: false };
        Ok(ProgressSync { stamp: "stamp1".into(), streams: vec![stream] })
    }

    fn save_progress(&self, progress: &StreamProgress) -> Result<()> {
        self.record(format!("save progress {} {} {}", progress.track_id, progress.position_ms, progress.finished));
        Ok(())
    }

    fn set_finished(&self, target: &Target, finished: bool) -> Result<()> {
        self.record(format!("finished {finished} {target:?}"));
        Ok(())
    }

    fn start_wave(&self, seeds: &[String]) -> Result<WaveBatch> {
        self.record(format!("wave {}", seeds.join(",")));
        Ok(WaveBatch { session: "session".into(), batch: "batch".into(), tracks: tracks(&["w1", "w2", "w3"]) })
    }

    fn wave_tracks(&self, session: &str, queue: &[String]) -> Result<WaveBatch> {
        self.record(format!("more {session} {}", queue.len()));
        Ok(WaveBatch { session: session.to_owned(), batch: "batch2".into(), tracks: tracks(&["w4", "w5"]) })
    }

    fn wave_feedback(&self, session: &str, _batch: &str, event: &WaveEvent) -> Result<()> {
        self.record(format!("feedback {session} {event:?}"));
        Ok(())
    }

    fn wave_settings(&self) -> Result<WaveSettings> {
        let option = |name: &str, seed: &str, any: bool| WaveOption { name: name.into(), seed: seed.into(), any };
        Ok(WaveSettings {
            contexts: vec![Station {
                seed: "activity:workout".into(),
                name: "Workout".into(),
                category: "activity".into(),
                room: String::new(),
            }],
            settings: vec![WaveSetting {
                key: "language".into(),
                name: "Language".into(),
                options: vec![
                    option("Russian", "settingLanguage:russian", false),
                    option("Any", "settingLanguage:any", true),
                ],
            }],
        })
    }

    fn last_wave(&self) -> Result<LastWave> {
        Ok(LastWave { name: "Rock".into(), seeds: vec!["genre:rock".into()] })
    }

    fn reset_last_wave(&self) -> Result<()> {
        self.record("reset last wave".into());
        Ok(())
    }

    fn create_room(&self) -> Result<Station> {
        self.record("create room".into());
        Ok(Station { seed: "user:1,user:2".into(), name: "Joint wave".into(), room: "r1".into(), ..Station::default() })
    }

    fn rename_room(&self, room: &str, name: &str) -> Result<()> {
        self.record(format!("rename room {room} {name}"));
        Ok(())
    }

    fn leave_room(&self, room: &str) -> Result<()> {
        self.record(format!("leave room {room}"));
        Ok(())
    }

    fn join_room(&self, seeds: &[String]) -> Result<Station> {
        self.record(format!("join room {}", seeds.join(",")));
        Ok(Station { seed: seeds.join(","), name: "Joint wave".into(), room: "r2".into(), ..Station::default() })
    }

    fn share_wave(&self, seeds: &[String]) -> Result<String> {
        self.record(format!("share wave {}", seeds.join(",")));
        Ok("https://example.test/wave".into())
    }

    fn generated_stream(&self, station: &str) -> Result<GeneratedStream> {
        Ok(GeneratedStream {
            station: station.to_owned(),
            id: format!("stream-{station}"),
            url: format!("fake://{station}.m3u8"),
            title: "Inspiration".into(),
            subtitle: "Neural network".into(),
        })
    }

    fn generated_feedback(&self, station: &str, stream: &str, event: StreamEvent) -> Result<()> {
        self.record(format!("stream {station} {stream} {}", event.name()));
        Ok(())
    }
}

pub struct FakeProvider(pub Service);

struct InstantLogin(LoginPrompt);

impl Login for InstantLogin {
    fn prompt(&self) -> &LoginPrompt {
        &self.0
    }

    fn poll(&mut self) -> Result<Option<String>> {
        Ok(Some("fake-token".into()))
    }
}

impl Provider for FakeProvider {
    fn kind(&self) -> ProviderKind {
        ProviderKind::Yandex
    }

    fn capabilities(&self) -> Capabilities {
        Capabilities::ALL
    }

    fn login(&self) -> Result<Box<dyn Login>> {
        Ok(Box::new(InstantLogin(LoginPrompt {
            code: "CODE".into(),
            url: String::new(),
            interval: std::time::Duration::from_millis(10),
            expires: std::time::Duration::from_secs(60),
        })))
    }

    fn connect(&self, _credentials: &str, _proxy: Option<&crate::proxy::Proxy>) -> Result<Service> {
        Ok(self.0.clone())
    }
}
