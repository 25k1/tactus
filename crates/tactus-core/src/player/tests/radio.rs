use super::*;
use tactus_api::{Relation, Station};

#[test]
fn my_wave_uses_the_saved_settings() {
    let mut player = player();
    assert_eq!(player.my_wave(), [MY_WAVE]);
    player.set_wave_seeds(vec!["settingLanguage:russian".into()]);
    assert_eq!(player.my_wave(), [MY_WAVE, "settingLanguage:russian"]);
    player.start_my_wave();
    settle(&mut player);
    assert!(fake().calls().contains(&"wave user:onyourwave,settingLanguage:russian".to_owned()));
    player.set_wave_seeds(vec!["settingDiversity:discover".into()]);
    settle(&mut player);
    assert_eq!(player.wave.seeds, [MY_WAVE, "settingDiversity:discover"]);
}

#[test]
fn loads_wave_options_and_plays_the_last_wave() {
    let mut player = player();
    player.load_wave_options();
    settle(&mut player);
    assert_eq!(player.wave_options().unwrap().settings[0].key, "language");
    player.play_last_wave();
    settle(&mut player);
    assert_eq!(player.wave.seeds, ["genre:rock"]);
    player.reset_last_wave();
    let events = settle(&mut player);
    assert!(events.contains(&Event::Notice(Notice::LastWaveReset)));
}

#[test]
fn likes_in_a_wave_reach_the_session() {
    let mut player = player();
    player.start_wave(vec!["genre:jazz".into()]);
    settle(&mut player);
    let track = player.queue.tracks()[1].clone();
    player.set_relation(Target::Track(track), Relation::Like, true);
    settle(&mut player);
    assert!(fake().calls().iter().any(|call| call == "feedback session Like { track_id: \"w2:70\" }"));
}

#[test]
fn generated_music_loops_and_ignores_track_actions() {
    let (mut player, output) = player_with(Settings::default());
    player.start_wave(vec!["generative:focus".into()]);
    settle(&mut player);
    let track = player.track.clone().unwrap();
    assert_eq!((track.id.as_str(), track.title.as_str()), ("generative:focus", "Inspiration"));
    assert!(player.is_live_playing());
    assert!(fake().calls().iter().any(|call| call == "stream generative:focus stream-generative:focus streamStarted"));
    player.set_playing(false);
    settle(&mut player);
    assert!(fake().calls().iter().any(|call| call.ends_with("streamPause")));
    player.set_playing(true);
    player.next();
    player.previous();
    assert_eq!(player.queue.ids(), ["generative:focus"]);
    finish_track(&mut player, &output);
    assert_eq!(player.track.as_ref().unwrap().id, "generative:focus");
    assert!(player.playing);
    player.set_relation(Target::Track(track), Relation::Like, true);
    assert!(!fake().calls().iter().any(|call| call.contains("Like true") && call.contains("generative")));
}

#[test]
fn like_wave_toggles_the_playing_wave() {
    let mut player = player();
    player.toggle_wave_like();
    assert!(player.take_events().contains(&Event::Notice(Notice::NoWave)));
    player.start_wave(vec!["genre:rock".into(), "settingDiversity:discover".into()]);
    settle(&mut player);
    player.toggle_wave_like();
    settle(&mut player);
    let wave = Target::Wave("genre:rock,settingDiversity:discover".into());
    assert!(player.has(&wave, Relation::Like));
    player.toggle_wave_like();
    settle(&mut player);
    assert!(!player.has(&wave, Relation::Like));
}

#[test]
fn shared_waves_come_back_as_a_link_to_copy() {
    let mut player = player();
    player.share_wave("genre:rock,mood:calm");
    let events = settle(&mut player);
    assert!(events.contains(&Event::Copy("https://example.test/wave".into())));
    assert!(fake().calls().iter().any(|call| call == "share wave genre:rock,mood:calm"));
}

#[test]
fn joint_wave_rooms_are_created_joined_and_left() {
    let mut player = player();
    player.create_room();
    let events = settle(&mut player);
    assert!(events.contains(&Event::Notice(Notice::RoomCreated)));
    assert!(events.contains(&Event::Copy("https://example.test/wave".into())));
    let joint = Station { seed: "user:1,user:2".into(), ..Station::default() };
    assert!(joint.is_joint());
    player.join_room(&joint);
    settle(&mut player);
    assert_eq!(player.wave.seeds, ["user:1", "user:2"]);
    let room = Station { room: "r2".into(), ..joint };
    player.rename_room(&room, "Us");
    player.leave_room(&room);
    let events = settle(&mut player);
    assert!(events.contains(&Event::Notice(Notice::RoomLeft)));
    let calls = fake().calls();
    for expected in
        ["create room", "share wave user:1,user:2", "join room user:1,user:2", "rename room r2 Us", "leave room r2"]
    {
        assert!(calls.iter().any(|call| call == expected), "{expected}");
    }
}

#[test]
fn the_wheel_lands_on_one_of_its_waves() {
    let mut player = player();
    player.spin_wheel();
    let events = settle(&mut player);
    let landed = events.iter().find_map(|event| match event {
        Event::Notice(Notice::WheelLanded(name)) => Some(name.clone()),
        _ => None,
    });
    assert!(matches!(landed.as_deref(), Some("First" | "Rock")));
    assert!(matches!(player.wave.seeds.first().map(String::as_str), Some("artist:1" | "genre:rock")));
}

#[test]
fn fm_stations_play_live_without_track_actions() {
    let mut player = player();
    let station =
        Station { seed: tactus_api::fm_id("europa", "europa-moscow"), name: "Europa".into(), ..Station::default() };
    player.play_station(&station);
    settle(&mut player);
    let track = player.track.clone().unwrap();
    assert_eq!((track.id.as_str(), track.title.as_str()), ("fm:europa:europa-moscow", "Europa"));
    assert!(player.is_live_playing());
    player.set_relation(Target::Track(track), Relation::Like, true);
    player.download(player.queue.tracks().to_vec(), false);
    settle(&mut player);
    assert!(
        !fake()
            .calls()
            .iter()
            .any(|call| call.contains("fm:europa") && !call.starts_with("source") && !call.starts_with("on air"))
    );
}

fn on_air_calls(id: &str) -> usize {
    fake().calls().iter().filter(|call| **call == format!("on air {id}")).count()
}

#[test]
fn fm_stations_say_the_song_on_air_and_track_actions_follow_it() {
    let mut player = player();
    player.play_station(&Station {
        seed: "fm:europa:europa-moscow".into(),
        name: "Europa Plus".into(),
        ..Station::default()
    });
    let events = settle(&mut player);
    assert!(events.contains(&Event::OnAir));
    let song = player.on_air.clone().unwrap();
    assert_eq!((song.title.as_str(), song.artist.as_str()), ("Song", "Singer"));
    assert_eq!(player.current_song().map(|track| track.id.as_str()), Some("s1"));
    let asked = on_air_calls("fm:europa:europa-moscow");
    player.poll();
    assert_eq!(on_air_calls("fm:europa:europa-moscow"), asked, "asks again only after the interval");
    player.play_tracks(tracks(&["1"]), 0, PlayContext::default());
    settle(&mut player);
    assert!(player.on_air.is_none());
    assert_eq!(player.current_song().map(|track| track.id.as_str()), Some("1"));
}

#[test]
fn silent_fm_streams_are_not_asked_again() {
    let mut player = player();
    player.play_station(&Station { seed: "fm:quiet:quiet-russia".into(), name: "Quiet".into(), ..Station::default() });
    settle(&mut player);
    assert!(player.on_air.is_none());
    assert_eq!(player.current_song().map(|track| track.id.as_str()), Some("fm:quiet:quiet-russia"));
    player.on_air_checked = None;
    player.poll();
    settle(&mut player);
    assert_eq!(on_air_calls("fm:quiet:quiet-russia"), 1);
}

#[test]
fn fm_links_play_the_listed_station_or_the_stream_they_name() {
    let mut player = player();
    player.play_fm_link("europa".into(), None);
    settle(&mut player);
    let track = player.track.clone().unwrap();
    assert_eq!((track.id.as_str(), track.title.as_str()), ("fm:europa:europa-moscow", "Europa Plus"));
    player.play_fm_link("europa".into(), Some("europa-spb".into()));
    settle(&mut player);
    let track = player.track.clone().unwrap();
    assert_eq!((track.id.as_str(), track.title.as_str()), ("fm:europa:europa-spb", "Europa Plus"));
    player.play_fm_link("unknown".into(), None);
    let events = settle(&mut player);
    assert!(events.iter().any(|event| matches!(event, Event::Error(_))));
}
