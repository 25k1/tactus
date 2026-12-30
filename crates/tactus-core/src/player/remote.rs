use super::{Player, wave};
use crate::remote::RemoteCommand;
use tactus_api::{PlaylistKey, Relation, Target, View};

impl Player {
    /// Carries out a remote command, or hands it back when only the window can handle it.
    pub fn apply_remote(&mut self, command: RemoteCommand) -> Option<RemoteCommand> {
        match command {
            RemoteCommand::Play => self.set_playing(true),
            RemoteCommand::Pause => self.set_playing(false),
            RemoteCommand::Stop => self.stop(),
            RemoteCommand::Next => self.next(),
            RemoteCommand::Previous => self.previous(),
            RemoteCommand::Seek { position_ms, delta_ms } => match (position_ms, delta_ms) {
                (Some(position), _) => self.seek(position),
                (None, Some(delta)) => self.seek_by(delta),
                (None, None) => {}
            },
            RemoteCommand::Volume { percent, delta } => match (percent, delta) {
                (Some(percent), _) => self.set_volume(percent),
                (None, Some(delta)) => self.change_volume(delta),
                (None, None) => {}
            },
            RemoteCommand::Speed { rate, delta } => match (rate, delta) {
                (Some(rate), _) => self.set_speed(rate),
                (None, Some(delta)) => self.change_speed(delta),
                (None, None) => {}
            },
            RemoteCommand::Repeat { mode } => self.set_repeat(mode.unwrap_or_else(|| self.settings.repeat.cycle())),
            RemoteCommand::Sleep { timer } => self.set_sleep(timer),
            RemoteCommand::Shuffle { enabled } => self.set_shuffle(enabled.unwrap_or(!self.settings.shuffle)),
            RemoteCommand::Like | RemoteCommand::Unlike | RemoteCommand::ToggleLike | RemoteCommand::Dislike => {
                let target = self.track.clone().map(Target::Track)?;
                match command {
                    RemoteCommand::Like => self.set_relation(target, Relation::Like, true),
                    RemoteCommand::Unlike => self.set_relation(target, Relation::Like, false),
                    RemoteCommand::Dislike => self.set_relation(target, Relation::Dislike, true),
                    _ => self.toggle_relation(target, Relation::Like),
                }
            }
            RemoteCommand::PlayTrack { track_id } => self.play_ids(vec![track_id]),
            RemoteCommand::PlayAlbum { album_id } => self.play_view(View::Album(album_id)),
            RemoteCommand::PlayArtist { artist_id } => self.play_view(View::Artist(artist_id)),
            RemoteCommand::PlayPlaylist { owner, id } => self.play_view(View::Playlist(PlaylistKey { owner, id })),
            RemoteCommand::StartWave { seeds } => {
                match seeds.map(|seeds| wave::seeds(&seeds)).filter(|seeds| !seeds.is_empty()) {
                    Some(seeds) => self.start_wave(seeds),
                    None => self.start_my_wave(),
                }
            }
            RemoteCommand::PlayIndex { index } => self.play_index(index),
            RemoteCommand::RemoveFromQueue { index } => self.remove_from_queue(&[index]),
            RemoteCommand::MoveInQueue { from, to } => self.move_in_queue(from, to),
            RemoteCommand::ClearQueue => self.clear_queue(),
            RemoteCommand::Undo => self.undo(),
            command @ (RemoteCommand::Toggle
            | RemoteCommand::Voice { .. }
            | RemoteCommand::Search { .. }
            | RemoteCommand::Download
            | RemoteCommand::SpeakNowPlaying
            | RemoteCommand::Show
            | RemoteCommand::Hide) => return Some(command),
        }
        None
    }
}
