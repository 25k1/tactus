use crate::error::{Error, Result};
use crate::model::*;
use std::sync::Arc;

pub trait AccountService {
    fn account(&self) -> Result<Account>;

    fn account_settings(&self) -> Result<AccountSettings> {
        Err(Error::Unsupported)
    }

    fn set_account_option(&self, _option: AccountOption, _enabled: bool) -> Result<()> {
        Err(Error::Unsupported)
    }

    fn consume_promo_code(&self, _code: &str) -> Result<String> {
        Err(Error::Unsupported)
    }

    fn account_details(&self) -> Result<AccountDetails> {
        Err(Error::Unsupported)
    }

    fn family_invite(&self, _id: &str) -> Result<FamilyInvite> {
        Err(Error::Unsupported)
    }

    fn accept_family_invite(&self, _id: &str) -> Result<()> {
        Err(Error::Unsupported)
    }
}

pub trait CatalogService {
    fn page(&self, view: &View) -> Result<Page>;

    fn more(&self, _view: &View, _kind: SectionKind, _page: u32) -> Result<Paged> {
        Err(Error::Unsupported)
    }

    fn tracks(&self, ids: &[String]) -> Result<Vec<Track>>;

    fn suggestions(&self, _part: &str) -> Result<Suggestions> {
        Err(Error::Unsupported)
    }

    fn track_info(&self, _id: &str) -> Result<TrackInfo> {
        Err(Error::Unsupported)
    }

    fn lyrics(&self, _id: &str) -> Result<Option<Lyrics>> {
        Ok(None)
    }

    fn find_playlist(&self, _link: &PlaylistLink) -> Result<PlaylistKey> {
        Err(Error::Unsupported)
    }

    fn concert_locations(&self) -> Result<Vec<ConcertLocation>> {
        Err(Error::Unsupported)
    }

    fn trailer(&self, _target: &Target) -> Result<Vec<Track>> {
        Err(Error::Unsupported)
    }

    fn continue_listening(&self) -> Result<Option<Track>> {
        Err(Error::Unsupported)
    }

    fn clear_search_history(&self) -> Result<()> {
        Err(Error::Unsupported)
    }

    /// A fresh wheel of waves to pick from at random.
    fn wheel(&self) -> Result<Vec<Station>> {
        Err(Error::Unsupported)
    }

    /// The listener's year in music as plain paragraphs, one per slide.
    fn recap(&self) -> Result<Vec<String>> {
        Err(Error::Unsupported)
    }
}

pub trait LibraryService {
    fn library(&self) -> Result<Library>;

    fn set_pin(&self, _target: &Target, _on: bool) -> Result<()> {
        Err(Error::Unsupported)
    }

    fn upload(&self, _playlist: &PlaylistKey, _name: &str, _data: Vec<u8>) -> Result<()> {
        Err(Error::Unsupported)
    }

    fn playlists(&self) -> Result<Vec<Playlist>>;

    fn set_relation(&self, _target: &Target, _relation: Relation, _on: bool) -> Result<()> {
        Err(Error::Unsupported)
    }

    fn set_presave(&self, _album_id: &str, _on: bool) -> Result<()> {
        Err(Error::Unsupported)
    }

    fn join_collective(&self, _owner: &str, _token: &str) -> Result<()> {
        Err(Error::Unsupported)
    }

    fn create_playlist(&self, _title: &str, _public: bool) -> Result<Playlist> {
        Err(Error::Unsupported)
    }

    fn edit_playlist(&self, _playlist: &PlaylistKey, _edit: &PlaylistEdit) -> Result<()> {
        Err(Error::Unsupported)
    }

    /// Changes the title and artist of a track the listener uploaded.
    fn change_upload(&self, _id: &str, _artist: &str, _title: &str) -> Result<()> {
        Err(Error::Unsupported)
    }
}

pub trait PlaybackService {
    fn audio_source(&self, _id: &str, _quality: Quality) -> Result<AudioSource> {
        Err(Error::Unsupported)
    }

    fn report_play(&self, _play: &Play) -> Result<()> {
        Ok(())
    }

    fn start_wave(&self, _seeds: &[String]) -> Result<WaveBatch> {
        Err(Error::Unsupported)
    }

    fn wave_tracks(&self, _session: &str, _queue: &[String]) -> Result<WaveBatch> {
        Err(Error::Unsupported)
    }

    fn wave_feedback(&self, _session: &str, _batch: &str, _event: &WaveEvent) -> Result<()> {
        Ok(())
    }

    fn wave_settings(&self) -> Result<WaveSettings> {
        Err(Error::Unsupported)
    }

    fn last_wave(&self) -> Result<LastWave> {
        Err(Error::Unsupported)
    }

    fn reset_last_wave(&self) -> Result<()> {
        Err(Error::Unsupported)
    }

    /// Opens a new joint wave room; the station carries the room id.
    fn create_room(&self) -> Result<Station> {
        Err(Error::Unsupported)
    }

    fn rename_room(&self, _room: &str, _name: &str) -> Result<()> {
        Err(Error::Unsupported)
    }

    fn leave_room(&self, _room: &str) -> Result<()> {
        Err(Error::Unsupported)
    }

    /// Finds the room of a joint wave by its seeds and enters it.
    fn join_room(&self, _seeds: &[String]) -> Result<Station> {
        Err(Error::Unsupported)
    }

    /// Makes a link others can open to listen to the wave with these seeds.
    fn share_wave(&self, _seeds: &[String]) -> Result<String> {
        Err(Error::Unsupported)
    }

    fn generated_stream(&self, _station: &str) -> Result<GeneratedStream> {
        Err(Error::Unsupported)
    }

    fn generated_feedback(&self, _station: &str, _stream: &str, _event: StreamEvent) -> Result<()> {
        Ok(())
    }

    fn active_queue(&self) -> Result<Option<RemoteQueue>> {
        Ok(None)
    }

    fn create_queue(&self, _tracks: &[Track], _index: usize, _context: &PlayContext) -> Result<String> {
        Err(Error::Unsupported)
    }

    fn update_queue_position(&self, _id: &str, _index: usize) -> Result<()> {
        Ok(())
    }

    fn sync_progress(&self, _since: &str) -> Result<ProgressSync> {
        Err(Error::Unsupported)
    }

    fn save_progress(&self, _progress: &StreamProgress) -> Result<()> {
        Ok(())
    }

    fn on_air(&self, _id: &str) -> Result<Vec<Track>> {
        Ok(Vec::new())
    }

    fn set_finished(&self, _target: &Target, _finished: bool) -> Result<()> {
        Err(Error::Unsupported)
    }
}

pub trait MusicService: AccountService + CatalogService + LibraryService + PlaybackService + Send + Sync {}

impl<T: AccountService + CatalogService + LibraryService + PlaybackService + Send + Sync> MusicService for T {}

pub type Service = Arc<dyn MusicService>;
