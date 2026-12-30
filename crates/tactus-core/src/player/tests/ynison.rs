use super::*;
use crate::player::ynison::Remote;
use serde_json::json;
use std::cell::RefCell;
use std::rc::Rc;
use tactus_yandex::ynison::{
    Command, Device, Incoming, Outgoing, Playable, Playing, Protocol, QueueContext, Repeat as SharedRepeat, Shared,
};

#[derive(Clone, Default)]
struct FakeRemote {
    sent: Rc<RefCell<Vec<Outgoing>>>,
    incoming: Rc<RefCell<Vec<Incoming>>>,
}

impl Remote for FakeRemote {
    fn send(&self, outgoing: Outgoing) {
        self.sent.borrow_mut().push(outgoing);
    }

    fn take(&self) -> Vec<Incoming> {
        self.incoming.borrow_mut().drain(..).collect()
    }
}

impl FakeRemote {
    fn hear(&self, player: &mut Player, incoming: Incoming) {
        self.incoming.borrow_mut().push(incoming);
        player.poll();
    }

    fn commands(&self) -> Vec<Command> {
        let sent = self.sent.borrow();
        sent.iter()
            .filter_map(|message| match message {
                Outgoing::Command(command) => Some(command.clone()),
                _ => None,
            })
            .collect()
    }
}

fn shared(protocol: Protocol, active: &str, queue: &[&str], index: usize, paused: bool) -> Shared {
    Shared {
        devices: ["pc", "phone"].map(|id| Device { id: id.into(), title: id.into(), ..Device::default() }).to_vec(),
        active: Some(active.into()),
        queue: queue
            .iter()
            .map(|id| Playable { id: (*id).into(), album_id: "70".into(), ..Playable::default() })
            .collect(),
        index: Some(index),
        playing: Playing { paused, speed: 1.0, progress_ms: 20_000, ..Playing::default() },
        protocol,
        ..Shared::default()
    }
}

fn connected() -> (Player, MockOutput, FakeRemote) {
    let (mut player, output) = player_with(Settings { device_id: "pc".into(), ..Settings::default() });
    let remote = FakeRemote::default();
    player.attach_remote(Box::new(remote.clone()));
    (player, output, remote)
}

#[test]
fn announces_itself_and_takes_over_when_playing_locally() {
    let (mut player, _output, remote) = connected();
    assert!(matches!(remote.sent.borrow()[0], Outgoing::Full { active: false, .. }));
    remote.hear(&mut player, Incoming::State(shared(Protocol::V2, "phone", &["9"], 0, false)));
    assert_eq!(player.active_device(), Some("phone"));
    player.play_tracks(tracks(&["1", "2"]), 0, PlayContext::various("test"));
    settle(&mut player);
    settle(&mut player);
    let sent = remote.sent.borrow();
    assert_eq!(sent.iter().filter(|message| **message == Outgoing::Activate("pc".into())).count(), 1);
    assert!(sent.iter().any(
        |message| matches!(message, Outgoing::Full { active: true, queue, .. } if queue.tracks.len() == 2 && queue.tracks[0].title == "Track 1")
    ));
}

#[test]
fn follows_v1_state_changes_while_active_and_pauses_when_handed_off() {
    let (mut player, _output, remote) = connected();
    player.play_tracks(tracks(&["1", "2"]), 0, PlayContext::various("test"));
    settle(&mut player);
    remote.hear(&mut player, Incoming::State(shared(Protocol::V1, "pc", &["1", "2"], 0, false)));
    remote.hear(&mut player, Incoming::State(shared(Protocol::V1, "pc", &["1", "2"], 1, false)));
    settle(&mut player);
    assert_eq!(player.queue.index(), 1);
    remote.hear(&mut player, Incoming::State(shared(Protocol::V1, "pc", &["1", "2"], 1, true)));
    assert!(!player.playing);
    player.set_playing(true);
    remote.hear(&mut player, Incoming::State(shared(Protocol::V1, "phone", &["1", "2"], 1, false)));
    assert!(!player.playing);
}

#[test]
fn obeys_v2_commands_while_active_and_ignores_stale_state() {
    let (mut player, _output, remote) = connected();
    player.play_tracks(tracks(&["1", "2", "3"]), 0, PlayContext::various("test"));
    settle(&mut player);
    remote.hear(&mut player, Incoming::State(shared(Protocol::V2, "pc", &["1", "2", "3"], 2, true)));
    assert!(player.playing && player.queue.index() == 0);
    remote.hear(&mut player, Incoming::Command(Command::PlayItem(2)));
    settle(&mut player);
    assert_eq!(player.queue.index(), 2);
    remote.hear(&mut player, Incoming::Command(Command::Pause));
    assert!(!player.playing);
    remote.hear(&mut player, Incoming::Command(Command::Repeat(SharedRepeat::One)));
    assert_eq!(player.settings.repeat, Repeat::One);
    remote.hear(&mut player, Incoming::Command(Command::Remove(vec![0])));
    assert_eq!(player.queue.ids(), vec!["2".to_owned(), "3".to_owned()]);
    let sent = remote.sent.borrow();
    assert!(sent.iter().any(|message| matches!(message, Outgoing::Status(Playing { paused: true, .. }))));
    assert!(matches!(sent.last(), Some(Outgoing::Queue { queue, .. }) if queue.tracks.len() == 2));
}

#[test]
fn controls_the_active_remote_device() {
    let (mut player, _output, remote) = connected();
    remote.hear(&mut player, Incoming::State(shared(Protocol::V2, "phone", &["7", "8"], 0, false)));
    player.remote_skip(true);
    player.remote_toggle();
    player.remote_seek(true);
    player.remote_speed(true);
    player.remote_repeat();
    player.remote_shuffle();
    player.remote_play_item(1);
    player.remote_move(1, 0);
    player.move_to("phone");
    assert_eq!(
        remote.commands(),
        vec![
            Command::Next,
            Command::Pause,
            Command::Seek(30_000),
            Command::Speed(1.25),
            Command::Repeat(SharedRepeat::All),
            Command::Shuffle(true),
            Command::PlayItem(1),
            Command::Move { from: 1, to: 0 },
        ]
    );
    assert_eq!(remote.sent.borrow().last(), Some(&Outgoing::Activate("phone".into())));
}

#[test]
fn shows_the_remote_queue_with_titles() {
    let (mut player, _output, remote) = connected();
    let mut state = shared(Protocol::V2, "phone", &["7", "8"], 1, false);
    state.queue[1].title = "Now".into();
    remote.hear(&mut player, Incoming::State(state));
    assert_eq!(player.remote_queue(), (vec!["7".to_owned(), "Now".to_owned()], Some(1)));
    settle(&mut player);
    let (labels, _) = player.remote_queue();
    assert_eq!(labels, vec!["Track 7, Artist".to_owned(), "Track 8, Artist".to_owned()]);
    assert_eq!(player.remote_modes(), Some((false, Repeat::Off)));
}

#[test]
fn takes_over_a_queue_handed_to_it_and_keeps_its_context() {
    let (mut player, _output, remote) = connected();
    remote.hear(&mut player, Incoming::State(shared(Protocol::V2, "phone", &["7", "8"], 1, false)));
    let context = QueueContext::new(Protocol::V2, json!({ "wave_queue": { "wave_entity": { "session_id": "w" } } }));
    let handed = Shared { context: Some(context.clone()), ..shared(Protocol::V2, "pc", &["7", "8"], 1, false) };
    remote.hear(&mut player, Incoming::State(handed));
    settle(&mut player);
    assert_eq!((player.queue.ids(), player.queue.index()), (vec!["7".to_owned(), "8".to_owned()], 1));
    assert!(player.playing);
    assert_eq!(player.position_ms, 20_000);
    let sent = remote.sent.borrow().clone();
    assert!(sent.iter().any(
        |message| matches!(message, Outgoing::Full { active: true, queue, .. } if queue.context.as_ref() == Some(&context))
    ));
    player.play_tracks(tracks(&["1"]), 0, PlayContext::various("test"));
    settle(&mut player);
    let sent = remote.sent.borrow();
    assert!(matches!(sent.last(), Some(Outgoing::Queue { queue, .. }) if queue.context.is_none()));
}

#[test]
fn does_not_take_over_its_own_echo_or_the_first_state() {
    let (mut player, _output, remote) = connected();
    remote.hear(&mut player, Incoming::State(shared(Protocol::V2, "pc", &["7"], 0, false)));
    settle(&mut player);
    assert!(player.queue.is_empty());
    remote.hear(&mut player, Incoming::State(shared(Protocol::V2, "phone", &["7"], 0, false)));
    player.play_here();
    remote.hear(&mut player, Incoming::State(shared(Protocol::V2, "pc", &["9"], 0, false)));
    settle(&mut player);
    assert_eq!(player.queue.ids(), vec!["7".to_owned()]);
}
