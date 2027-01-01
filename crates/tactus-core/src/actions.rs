//! Actions on a list item, and the part of them the player can carry out without the window.

use crate::player::Player;
use tactus_api::{Item, Playlist, PlaylistEdit, Relation, Target, Track, View};

tactus_api::listed_enum! {
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum ItemAction {
        Open,
        Play,
        PlayNext,
        AddToQueue,
        Like,
        Unlike,
        Dislike,
        Undislike,
        AddToPlaylist,
        AddToThisPlaylist,
        RemoveFromPlaylist,
        RemoveFromQueue,
        MoveUp,
        MoveDown,
        Download,
        Radio,
        Similar,
        GoToAlbum,
        GoToArtist,
        GoToLabel,
        PlayTrailer,
        Presave,
        RemovePresave,
        TrackInfo,
        CopyLink,
        Rename,
        EditDescription,
        Duplicate,
        MakePublic,
        MakePrivate,
        Delete,
        OpenFile,
        ShowFile,
        CancelDownload,
        MarkPlayed,
        MarkUnplayed,
        Pin,
        Unpin,
        SetCover,
        ClearCover,
        SearchInPlaylist,
        EditUpload,
        RenameRoom,
        LeaveRoom,
        JoinRoom,
    }
}

impl ItemAction {
    pub fn index(self) -> usize {
        Self::ALL.iter().position(|action| *action == self).unwrap_or_default()
    }

    pub fn label_key(self) -> &'static str {
        match self {
            ItemAction::Open => "action-open",
            ItemAction::Play => "action-play",
            ItemAction::PlayNext => "action-play-next",
            ItemAction::AddToQueue => "action-add-to-queue",
            ItemAction::Like => "action-like",
            ItemAction::Unlike => "action-unlike",
            ItemAction::Dislike => "action-dislike",
            ItemAction::Undislike => "action-undislike",
            ItemAction::AddToPlaylist => "action-add-to-playlist",
            ItemAction::AddToThisPlaylist => "action-add-to-this-playlist",
            ItemAction::RemoveFromPlaylist => "action-remove-from-playlist",
            ItemAction::RemoveFromQueue => "action-remove-from-queue",
            ItemAction::MoveUp => "action-move-up",
            ItemAction::MoveDown => "action-move-down",
            ItemAction::Download => "action-download",
            ItemAction::Radio => "action-radio",
            ItemAction::Similar => "action-similar",
            ItemAction::GoToAlbum => "action-go-to-album",
            ItemAction::GoToArtist => "action-go-to-artist",
            ItemAction::GoToLabel => "action-go-to-label",
            ItemAction::PlayTrailer => "action-play-trailer",
            ItemAction::Presave => "action-presave",
            ItemAction::RemovePresave => "action-remove-presave",
            ItemAction::TrackInfo => "action-track-info",
            ItemAction::CopyLink => "action-copy-link",
            ItemAction::Rename => "action-rename",
            ItemAction::EditDescription => "action-edit-description",
            ItemAction::Duplicate => "action-duplicate",
            ItemAction::MakePublic => "action-make-public",
            ItemAction::MakePrivate => "action-make-private",
            ItemAction::Delete => "action-delete",
            ItemAction::OpenFile => "action-open-file",
            ItemAction::ShowFile => "action-show-file",
            ItemAction::CancelDownload => "action-cancel-download",
            ItemAction::MarkPlayed => "action-mark-played",
            ItemAction::MarkUnplayed => "action-mark-unplayed",
            ItemAction::Pin => "action-pin",
            ItemAction::Unpin => "action-unpin",
            ItemAction::SetCover => "action-set-cover",
            ItemAction::ClearCover => "action-clear-cover",
            ItemAction::SearchInPlaylist => "action-search-in-playlist",
            ItemAction::EditUpload => "action-edit-upload",
            ItemAction::RenameRoom => "action-rename-room",
            ItemAction::LeaveRoom => "action-leave-room",
            ItemAction::JoinRoom => "action-join-room",
        }
    }

    fn relation(self) -> Option<(Relation, bool)> {
        Some(match self {
            ItemAction::Like => (Relation::Like, true),
            ItemAction::Unlike => (Relation::Like, false),
            ItemAction::Dislike => (Relation::Dislike, true),
            ItemAction::Undislike => (Relation::Dislike, false),
            _ => return None,
        })
    }
}

/// What an action applies to: the item, its track, the playlist on screen and the row's place in the queue
/// or playlist.
#[derive(Clone, Copy, Debug, Default)]
pub struct ItemScope<'a> {
    pub item: Option<&'a Item>,
    pub track: Option<&'a Track>,
    pub playlist: Option<&'a Playlist>,
    pub origin: Option<usize>,
}

/// Several selected rows: the tracks among them with their places, the like targets, every row's place in the
/// queue or playlist, and the playlist on screen.
#[derive(Clone, Copy, Debug, Default)]
pub struct SelectionScope<'a> {
    pub tracks: &'a [(usize, Track)],
    pub targets: &'a [Target],
    pub origins: &'a [usize],
    pub playlist: Option<&'a Playlist>,
}

impl Player {
    /// Carries out `action` on one item when it needs nothing from the window. Returns false when the window
    /// has to handle it, for example to navigate or ask a question.
    pub fn apply_item(&mut self, action: ItemAction, scope: ItemScope<'_>) -> bool {
        let ItemScope { item, track, playlist, origin } = scope;
        let view = item.and_then(View::of);
        match action {
            ItemAction::PlayNext | ItemAction::AddToQueue if let Some(track) = track => {
                let tracks = vec![track.clone()];
                if action == ItemAction::PlayNext { self.play_next(tracks) } else { self.add_to_queue(tracks) }
            }
            ItemAction::PlayNext | ItemAction::AddToQueue if let Some(view) = view => self.enqueue_view(view),
            ItemAction::Like | ItemAction::Unlike | ItemAction::Dislike | ItemAction::Undislike
                if let Some(target) = item.and_then(Item::target)
                    && let Some((relation, on)) = action.relation() =>
            {
                self.set_relation(target, relation, on);
            }
            ItemAction::AddToThisPlaylist if let (Some(playlist), Some(track)) = (playlist, track) => {
                self.add_to_playlist(playlist, vec![track.clone()]);
            }
            ItemAction::RemoveFromPlaylist
                if let (Some(playlist), Some(track), Some(index)) = (playlist, track, origin) =>
            {
                self.change_playlist(playlist, PlaylistEdit::Remove(vec![(index, track.clone())]));
            }
            ItemAction::RemoveFromQueue if let Some(index) = origin => self.remove_from_queue(&[index]),
            ItemAction::Download if let Some(track) = track => self.download(vec![track.clone()]),
            ItemAction::Download if let Some(view) = view => self.download_view(view),
            ItemAction::Radio if let Some(seed) = item.and_then(Item::seed) => self.start_wave(vec![seed]),
            ItemAction::PlayTrailer if let Some(target) = item.and_then(Item::target) => self.play_trailer(target),
            ItemAction::Presave | ItemAction::RemovePresave if let Some(Item::Album(album)) = item => {
                self.set_presave(album.id.clone(), action == ItemAction::Presave);
            }
            ItemAction::Pin | ItemAction::Unpin if let Some(item) = item => {
                self.set_pin(item.clone(), action == ItemAction::Pin);
            }
            ItemAction::MarkPlayed | ItemAction::MarkUnplayed if let Some(track) = track => {
                self.set_played(std::slice::from_ref(track), action == ItemAction::MarkPlayed);
            }
            ItemAction::TrackInfo if let Some(track) = track => self.request_track_info(track),
            ItemAction::MakePublic | ItemAction::MakePrivate if let Some(Item::Playlist(playlist)) = item => {
                self.change_playlist(playlist, PlaylistEdit::Visibility(action == ItemAction::MakePublic));
            }
            _ => return false,
        }
        true
    }

    /// Carries out `action` on several selected rows when it needs nothing from the window.
    pub fn apply_selection(&mut self, action: ItemAction, scope: SelectionScope<'_>) -> bool {
        let SelectionScope { tracks: placed, targets, origins, playlist } = scope;
        let tracks: Vec<Track> = placed.iter().map(|(_, track)| track.clone()).collect();
        match action {
            ItemAction::PlayNext => self.play_next(tracks),
            ItemAction::AddToQueue => self.add_to_queue(tracks),
            ItemAction::Download => self.download(tracks),
            ItemAction::Like | ItemAction::Unlike | ItemAction::Dislike | ItemAction::Undislike
                if let Some((relation, on)) = action.relation() =>
            {
                self.set_relations(targets.to_vec(), relation, on);
            }
            ItemAction::RemoveFromQueue => self.remove_from_queue(origins),
            ItemAction::RemoveFromPlaylist if let Some(playlist) = playlist => {
                self.change_playlist(playlist, PlaylistEdit::Remove(placed.to_vec()));
            }
            ItemAction::MarkPlayed | ItemAction::MarkUnplayed => {
                self.set_played(&tracks, action == ItemAction::MarkPlayed);
            }
            _ => return false,
        }
        true
    }
}
