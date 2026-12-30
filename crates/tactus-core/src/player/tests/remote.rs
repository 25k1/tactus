use super::*;
use crate::remote::RemoteCommand;

#[test]
fn remote_commands_drive_the_player() {
    let mut player = player();
    assert_eq!(player.apply_remote(RemoteCommand::Volume { percent: Some(40), delta: None }), None);
    assert_eq!(player.settings.volume, 40);
    player.apply_remote(RemoteCommand::Volume { percent: None, delta: Some(-5) });
    assert_eq!(player.settings.volume, 35);
    player.apply_remote(RemoteCommand::Shuffle { enabled: None });
    assert!(player.settings.shuffle);
    player.queue.replace(tracks(&["a", "b"]), 0);
    player.apply_remote(RemoteCommand::ClearQueue);
    assert_eq!(player.queue.ids(), ["a"]);
}

#[test]
fn window_commands_come_back() {
    let mut player = player();
    for command in [RemoteCommand::Toggle, RemoteCommand::Show, RemoteCommand::Search { query: "x".into() }] {
        assert_eq!(player.apply_remote(command.clone()), Some(command));
    }
    assert_eq!(player.apply_remote(RemoteCommand::Like), None);
}
