use super::*;
use crate::accounts::AccountEntry;

fn signed_in(id: &str) -> Profile {
    let entry = AccountEntry { id: id.into(), ..AccountEntry::default() };
    let mut profile = Profile::new(entry, Arc::new(FakeProvider(fake().clone())));
    profile.service = Some(fake().clone());
    profile.account = Some(Account { id: "1".into(), ..Account::default() });
    profile
}

fn two_accounts() -> (Player, MockOutput) {
    let (mut player, output) = player_with(Settings::default());
    player.accounts.add(signed_in("yandex-1"));
    player.accounts.add(signed_in("yandex-2"));
    player.accounts.activate("yandex-1");
    (player, output)
}

fn ids(queue: &Queue) -> Vec<String> {
    queue.ids()
}

#[test]
fn switching_keeps_playback_and_each_account_keeps_its_queue() {
    let (mut player, output) = two_accounts();
    player.play_tracks(tracks(&["1", "2"]), 0, PlayContext::various("test"));
    settle(&mut player);
    player.switch_account("yandex-2");
    assert!(!player.is_owner() && player.playing && output.0.borrow().playing);
    assert!(player.visible_queue().is_empty());
    player.add_to_queue(tracks(&["3"]));
    assert_eq!(ids(player.visible_queue()), ["3"]);
    assert_eq!(ids(&player.queue), ["1", "2"]);
    player.play_tracks(tracks(&["4", "5"]), 0, PlayContext::various("test"));
    settle(&mut player);
    assert!(player.is_owner());
    assert_eq!(player.track.as_ref().unwrap().id, "4");
    player.switch_account("yandex-1");
    assert_eq!(ids(player.visible_queue()), ["1", "2"]);
    player.play_index(1);
    settle(&mut player);
    assert_eq!(player.track.as_ref().unwrap().id, "2");
    player.switch_account("yandex-2");
    assert_eq!(ids(player.visible_queue()), ["4", "5"]);
}

#[test]
fn results_land_in_the_account_that_asked_for_them() {
    let (mut player, _) = two_accounts();
    player.load(&View::Album("70".into()), false);
    player.switch_account("yandex-2");
    settle(&mut player);
    assert!(player.page(&View::Album("70".into())).is_none());
    player.switch_account("yandex-1");
    assert!(matches!(player.page(&View::Album("70".into())), Some(PageState::Ready(_))));
}

#[test]
fn transport_follows_the_playing_account() {
    let (mut player, _) = two_accounts();
    player.play_tracks(tracks(&["1", "2"]), 0, PlayContext::various("test"));
    settle(&mut player);
    player.switch_account("yandex-2");
    player.next();
    settle(&mut player);
    assert_eq!(player.track.as_ref().unwrap().id, "2");
    assert_eq!(player.queue.index(), 1);
    assert!(!player.is_owner());
}

#[test]
fn signing_out_the_playing_account_hands_playback_to_the_next_one() {
    let (mut player, output) = two_accounts();
    player.play_tracks(tracks(&["1"]), 0, PlayContext::various("test"));
    settle(&mut player);
    player.sign_out();
    assert_eq!(player.accounts.active.id(), "yandex-2");
    assert!(player.is_owner() && player.queue.is_empty() && !output.0.borrow().loaded);
    player.sign_out();
    assert!(!player.is_signed_in() && !player.accounts.active.entry.is_saved());
}

#[test]
fn removing_the_owner_hands_the_queue_to_the_next_account() {
    let (mut player, _output) = two_accounts();
    assert!(player.accounts.remove_active());
    assert_eq!((player.profile().id(), player.accounts.owner()), ("yandex-2", "yandex-2"));
}

#[test]
fn removing_another_account_keeps_the_owner() {
    let (mut player, _output) = two_accounts();
    player.accounts.activate("yandex-2");
    assert!(!player.accounts.remove_active());
    assert_eq!((player.profile().id(), player.accounts.owner()), ("yandex-1", "yandex-1"));
}

#[test]
fn activating_an_unknown_account_changes_nothing() {
    let (mut player, _output) = two_accounts();
    assert!(!player.accounts.activate("yandex-9"));
    assert_eq!(player.profile().id(), "yandex-1");
}

#[test]
fn family_invites_are_looked_up_before_joining() {
    let mut player = player();
    player.check_family_invite("https://plus.yandex.ru/family/invite/abc123?from=mail");
    let events = settle(&mut player);
    let expected = tactus_api::FamilyInvite { name: "Parent".into(), has_plus: true };
    assert!(events.contains(&Event::FamilyInvite { id: "abc123".into(), invite: expected }));
    player.check_family_invite("  ");
    assert!(player.take_events().contains(&Event::Notice(Notice::NoInvite)));
    player.accept_family_invite("abc123".into());
    let events = settle(&mut player);
    assert!(events.contains(&Event::Notice(Notice::FamilyJoined)));
    assert!(fake().calls().iter().any(|call| call == "accept family invite abc123"));
}
