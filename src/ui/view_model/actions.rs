use super::*;

pub(crate) use tactus_core::actions::ItemAction;

pub(crate) fn action_label(action: ItemAction) -> String {
    crate::i18n::text(action.label_key())
}

#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct ListContext {
    pub in_queue: bool,
    pub in_playlists: bool,
    pub own_playlist: Option<PlaylistKey>,
    pub section: Option<SectionKind>,
    pub index: usize,
    pub len: usize,
    pub arranged: bool,
}

fn relation_actions(player: &Player, target: &Target, dislike: bool) -> Vec<Option<ItemAction>> {
    let mut actions =
        vec![Some(if player.has(target, Relation::Like) { ItemAction::Unlike } else { ItemAction::Like })];
    if dislike {
        actions.push(Some(if player.has(target, Relation::Dislike) {
            ItemAction::Undislike
        } else {
            ItemAction::Dislike
        }));
    }
    actions
}

fn pin_action(player: &Player, item: &Item) -> Option<ItemAction> {
    let target = item.target()?;
    Some(if player.is_pinned(&target) { ItemAction::Unpin } else { ItemAction::Pin })
}

pub(crate) fn item_actions(player: &Player, entry: &Entry, context: &ListContext) -> Vec<Option<ItemAction>> {
    use ItemAction::{
        AddToPlaylist, AddToQueue, AddToThisPlaylist, ClearCover, CopyLink, Delete, Download, Duplicate,
        EditDescription, EditUpload, GoToAlbum, GoToArtist, GoToLabel, MakePrivate, MakePublic, MarkPlayed,
        MarkUnplayed, MoveDown, MoveUp, Open, OpenFile, Play, PlayNext, PlayTrailer, Presave, Radio,
        RemoveFromPlaylist, RemoveFromQueue, RemovePresave, Rename, SearchInPlaylist, SetCover, ShowFile, Similar,
        TrackInfo,
    };
    let item = match entry {
        Entry::Download(download) => {
            let mut actions = Vec::new();
            if download.file().is_some() {
                actions.extend([Some(Play), Some(OpenFile), Some(ShowFile)]);
            }
            if !download.is_done() {
                actions.push(Some(ItemAction::CancelDownload));
            }
            actions.push(Some(CopyLink));
            return actions;
        }
        Entry::Item(item) => item,
    };
    let mut actions = Vec::new();
    match item {
        Item::Track(track) => {
            let movable = !context.arranged;
            if context.in_queue {
                actions.extend([Some(Play), Some(RemoveFromQueue)]);
                if movable && context.index > 0 {
                    actions.push(Some(MoveUp));
                }
                if movable && context.index + 1 < context.len {
                    actions.push(Some(MoveDown));
                }
            } else {
                actions.extend([Some(Play), Some(PlayNext), Some(AddToQueue)]);
            }
            actions.push(None);
            actions.extend(relation_actions(player, &Target::Track(track.clone()), true));
            actions.push(Some(AddToPlaylist));
            match (&context.own_playlist, context.section) {
                (Some(_), Some(SectionKind::Suggestions)) => actions.push(Some(AddToThisPlaylist)),
                (Some(_), _) => {
                    actions.push(Some(RemoveFromPlaylist));
                    if movable && context.index > 0 {
                        actions.push(Some(MoveUp));
                    }
                    if movable && context.index + 1 < context.len {
                        actions.push(Some(MoveDown));
                    }
                }
                _ => {}
            }
            actions.push(Some(Download));
            if track.episode {
                actions.push(Some(if track.played { MarkUnplayed } else { MarkPlayed }));
            }
            actions.extend([None, Some(Radio), Some(Similar)]);
            if !track.album_id.is_empty() {
                actions.push(Some(GoToAlbum));
            }
            if !track.artist_id.is_empty() {
                actions.push(Some(GoToArtist));
            }
            actions.extend([Some(TrackInfo), Some(CopyLink)]);
            if track.uploaded {
                actions.push(Some(EditUpload));
            }
        }
        Item::Album(album) if album.upcoming || player.is_presaved(&album.id) => {
            actions.extend([Some(Open), None]);
            actions.push(Some(if player.is_presaved(&album.id) { RemovePresave } else { Presave }));
            if !album.artist_id.is_empty() {
                actions.push(Some(GoToArtist));
            }
            actions.push(Some(CopyLink));
        }
        Item::Album(album) => {
            actions.extend([Some(Open), Some(Play), Some(AddToQueue), Some(PlayTrailer), None]);
            actions.extend(relation_actions(player, &Target::Album(album.id.clone()), false));
            actions.push(pin_action(player, item));
            actions.extend([Some(Download), Some(Radio)]);
            if !album.artist_id.is_empty() {
                actions.push(Some(GoToArtist));
            }
            if !album.label_id.is_empty() {
                actions.push(Some(GoToLabel));
            }
            actions.push(Some(CopyLink));
        }
        Item::Artist(artist) => {
            actions.extend([Some(Open), Some(Play), Some(Radio), Some(PlayTrailer), None]);
            actions.extend(relation_actions(player, &Target::Artist(artist.id.clone()), true));
            actions.push(pin_action(player, item));
            actions.push(Some(CopyLink));
        }
        Item::Playlist(playlist) => {
            actions.extend([
                Some(Open),
                Some(Play),
                Some(AddToQueue),
                Some(Download),
                Some(Radio),
                Some(PlayTrailer),
                Some(SearchInPlaylist),
                None,
            ]);
            if player.is_own(playlist) {
                actions.extend([
                    Some(Rename),
                    Some(EditDescription),
                    Some(SetCover),
                    Some(ClearCover),
                    Some(if playlist.public { MakePrivate } else { MakePublic }),
                    Some(Delete),
                ]);
                if context.in_playlists && !context.arranged {
                    actions.extend([
                        (context.index > 0).then_some(MoveUp),
                        (context.index + 1 < context.len).then_some(MoveDown),
                    ]);
                }
            } else {
                actions.extend(relation_actions(player, &Target::Playlist(playlist.key.clone()), false));
            }
            actions.extend([pin_action(player, item), Some(Duplicate), Some(CopyLink)]);
        }
        Item::Station(station) if tactus_api::is_fm(&station.seed) => actions.extend([Some(Play), Some(CopyLink)]),
        Item::Station(station) => {
            actions.push(Some(Play));
            actions.extend(relation_actions(player, &Target::Wave(station.seed.clone()), false));
            actions.extend([pin_action(player, item), Some(CopyLink)]);
            if !station.room.is_empty() {
                actions.extend([None, Some(ItemAction::RenameRoom), Some(ItemAction::LeaveRoom)]);
            } else if station.is_joint() {
                actions.extend([None, Some(ItemAction::JoinRoom)]);
            }
        }
        Item::Tag(_) | Item::Link(_) | Item::Concert(_) => actions.extend([Some(Open), Some(CopyLink)]),
        Item::Genre(genre) if !genre.seed.is_empty() => actions.extend([Some(Open), Some(Radio)]),
        Item::Genre(_) | Item::Category(_) => actions.push(Some(Open)),
        Item::Chart(chart) if chart.lists_tracks() => {
            actions.extend([Some(Open), Some(Play), Some(AddToQueue), Some(CopyLink)]);
        }
        Item::Chart(_) => actions.extend([Some(Open), Some(CopyLink)]),
    }
    actions
}

fn tidy(actions: Vec<Option<ItemAction>>) -> Vec<Option<ItemAction>> {
    let mut tidy: Vec<Option<ItemAction>> = Vec::with_capacity(actions.len());
    for action in actions {
        if action.is_some() || tidy.last().is_some_and(Option::is_some) {
            tidy.push(action);
        }
    }
    while tidy.last().is_some_and(Option::is_none) {
        tidy.pop();
    }
    tidy
}

pub(crate) fn selection_actions(player: &Player, entries: &[Entry], context: &ListContext) -> Vec<Option<ItemAction>> {
    use ItemAction::{
        AddToPlaylist, AddToQueue, CopyLink, Dislike, Download, Like, MarkPlayed, MarkUnplayed, Play, PlayNext,
        RemoveFromPlaylist, RemoveFromQueue, Undislike, Unlike,
    };
    let tracks = entries.iter().filter(|entry| entry.track().is_some()).count();
    let targets: Vec<Target> = entries.iter().filter_map(Entry::item).filter_map(Item::target).collect();
    let mut actions = Vec::new();
    if tracks > 0 {
        actions.extend([Some(Play), Some(PlayNext), Some(AddToQueue), None, Some(AddToPlaylist), Some(Download)]);
    }
    if !targets.is_empty() {
        let all = |relation| targets.iter().all(|target| player.has(target, relation));
        actions.extend([None, Some(if all(Relation::Like) { Unlike } else { Like })]);
        if targets.iter().all(|target| matches!(target, Target::Track(_) | Target::Artist(_))) {
            actions.push(Some(if all(Relation::Dislike) { Undislike } else { Dislike }));
        }
    }
    let episodes: Vec<&Track> = entries.iter().filter_map(Entry::track).filter(|track| track.episode).collect();
    if !episodes.is_empty() {
        actions.push(Some(if episodes.iter().all(|track| track.played) { MarkUnplayed } else { MarkPlayed }));
    }
    actions.push(None);
    if tracks > 0 && context.in_queue {
        actions.push(Some(RemoveFromQueue));
    }
    if tracks > 0 && context.own_playlist.is_some() && context.section != Some(SectionKind::Suggestions) {
        actions.push(Some(RemoveFromPlaylist));
    }
    actions.push(Some(CopyLink));
    tidy(actions)
}

pub(crate) fn default_action(entry: &Entry) -> Option<ItemAction> {
    Some(match entry {
        Entry::Item(Item::Track(_) | Item::Station(_)) => ItemAction::Play,
        Entry::Item(_) => ItemAction::Open,
        Entry::Download(download) if download.file().is_some() => ItemAction::Play,
        Entry::Download(_) => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use tactus_api::model::Chart;

    #[test]
    fn selections_offer_bulk_actions() {
        let player = player();
        let entries: Vec<Entry> = ["1", "2"].map(|id| Entry::Item(Item::Track(track(id)))).to_vec();
        let queue = ListContext { in_queue: true, ..ListContext::default() };
        let actions: Vec<ItemAction> = selection_actions(&player, &entries, &queue).into_iter().flatten().collect();
        assert!(actions.contains(&ItemAction::RemoveFromQueue) && actions.contains(&ItemAction::Like));
        assert!(!actions.contains(&ItemAction::RemoveFromPlaylist));
        let albums = vec![Entry::Item(Item::Album(Album { id: "9".into(), ..Album::default() }))];
        let actions = selection_actions(&player, &albums, &ListContext::default());
        assert_eq!(actions, [Some(ItemAction::Like), None, Some(ItemAction::CopyLink)]);
        assert_eq!(
            tidy(vec![None, Some(ItemAction::Play), None, None, Some(ItemAction::Like), None]),
            [Some(ItemAction::Play), None, Some(ItemAction::Like)]
        );
    }

    #[test]
    fn arranged_lists_cannot_be_reordered() {
        let player = player();
        let queue = ListContext { in_queue: true, index: 1, len: 3, arranged: true, ..ListContext::default() };
        let actions = actions(&player, Item::Track(track("1")), queue);
        assert!(!actions.contains(&ItemAction::MoveUp) && !actions.contains(&ItemAction::MoveDown));
    }

    #[test]
    fn track_actions_depend_on_context() {
        let player = player();
        let normal = actions(&player, Item::Track(track("1")), ListContext::default());
        assert_eq!(&normal[..3], [ItemAction::Play, ItemAction::PlayNext, ItemAction::AddToQueue]);
        assert!(normal.contains(&ItemAction::Like) && normal.contains(&ItemAction::GoToAlbum));
        assert!(!normal.contains(&ItemAction::RemoveFromPlaylist));
        let queue = ListContext { in_queue: true, index: 0, len: 2, ..ListContext::default() };
        let queued = actions(&player, Item::Track(track("1")), queue);
        assert!(queued.contains(&ItemAction::MoveDown) && !queued.contains(&ItemAction::MoveUp));
        let own = ListContext {
            own_playlist: Some(PlaylistKey::new(1, 3)),
            section: Some(SectionKind::Suggestions),
            ..ListContext::default()
        };
        assert!(actions(&player, Item::Track(track("1")), own).contains(&ItemAction::AddToThisPlaylist));
    }

    #[test]
    fn other_items_get_matching_actions() {
        let player = player();
        let album = actions(&player, Item::Album(Album { id: "1".into(), ..Album::default() }), ListContext::default());
        assert_eq!(album[0], ItemAction::Open);
        assert!(!album.contains(&ItemAction::GoToArtist));
        let playlist = actions(&player, Item::Playlist(Playlist::default()), ListContext::default());
        assert!(playlist.contains(&ItemAction::Like) && !playlist.contains(&ItemAction::Delete));
        assert_eq!(ItemAction::ALL.len(), ItemAction::JoinRoom.index() + 1);
        assert!(album.contains(&ItemAction::Pin));
        let mut episode = track("e");
        episode.episode = true;
        assert!(
            actions(&player, Item::Track(episode.clone()), ListContext::default()).contains(&ItemAction::MarkPlayed)
        );
        episode.played = true;
        assert!(actions(&player, Item::Track(episode), ListContext::default()).contains(&ItemAction::MarkUnplayed));
    }

    #[test]
    fn only_track_charts_can_be_played() {
        let player = player();
        let world = actions(&player, Item::Chart(Chart::new("world")), ListContext::default());
        assert!(world.contains(&ItemAction::Play));
        let albums = actions(&player, Item::Chart(Chart::new("albums")), ListContext::default());
        assert_eq!(albums, [ItemAction::Open, ItemAction::CopyLink]);
    }
}
