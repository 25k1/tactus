use super::*;
use crate::actions::{ItemAction, ItemScope, SelectionScope};

#[test]
fn item_actions_that_need_no_window_run_in_the_player() {
    let mut player = player();
    player.queue.replace(tracks(&["a"]), 0);
    let song = track("b");
    let item = Item::Track(song.clone());
    let scope = ItemScope { item: Some(&item), track: Some(&song), ..ItemScope::default() };
    assert!(player.apply_item(ItemAction::AddToQueue, scope));
    assert_eq!(player.queue.ids(), ["a", "b"]);
    assert!(player.apply_item(ItemAction::Like, scope));
    assert!(player.has(&Target::Track(song.clone()), Relation::Like));
    assert!(!player.apply_item(ItemAction::GoToAlbum, scope));
    assert!(!player.apply_item(ItemAction::Rename, scope));
    settle(&mut player);
}

#[test]
fn selections_apply_to_every_row() {
    let mut player = player();
    player.queue.replace(tracks(&["a", "b", "c"]), 0);
    let scope = SelectionScope { origins: &[1, 2], ..SelectionScope::default() };
    assert!(player.apply_selection(ItemAction::RemoveFromQueue, scope));
    assert_eq!(player.queue.ids(), ["a"]);
    let placed = [(0, track("x")), (1, track("y"))];
    let scope = SelectionScope { tracks: &placed, ..SelectionScope::default() };
    assert!(player.apply_selection(ItemAction::PlayNext, scope));
    assert_eq!(player.queue.ids(), ["a", "x", "y"]);
    assert!(!player.apply_selection(ItemAction::CopyLink, scope));
}
