use super::*;

fn identity() -> Identity {
    Identity { id: "pc".into(), title: "Tactus on PC".into() }
}

fn tracks(ids: &[&str]) -> Vec<Playable> {
    ids.iter().map(|id| Playable { id: (*id).into(), album_id: "10".into(), title: format!("Song {id}") }).collect()
}

fn local(ids: &[&str], index: usize) -> LocalQueue {
    LocalQueue { tracks: tracks(ids), index: Some(index), ..LocalQueue::default() }
}

fn playing() -> Playing {
    Playing { paused: false, progress_ms: 5_000, duration_ms: 60_000, speed: 1.0 }
}

fn decode(protocol: Protocol, known: &mut Known, value: &Value) -> Vec<Incoming> {
    match protocol {
        Protocol::V1 => v1::decode(value, known),
        Protocol::V2 => v2::decode(value, known),
    }
    .unwrap()
}

fn with_session<T>(protocol: Protocol, quiet: bool, work: impl FnOnce(&mut Session<'_>) -> T) -> T {
    let (_commands, inbox) = mpsc::channel();
    let (outbox, _events) = mpsc::channel();
    let stop = AtomicBool::new(false);
    let identity = identity();
    let context = Context {
        identity: &identity,
        versions: Versions::new("pc"),
        inbox: &inbox,
        outbox: &outbox,
        stop: &stop,
        quiet,
    };
    let mut session = Session {
        context: &context,
        protocol,
        known: Known::default(),
        connected: false,
        intercept: false,
        active: false,
    };
    work(&mut session)
}

fn v2_full_state(active: &str) -> Value {
    json!({ "full_state": {
        "player_state": {
            "state": {
                "playing_status": { "progress_ms": "1200", "duration_ms": "60000", "paused": true, "playback_speed": 1.5 },
                "queue": {
                    "wave_queue": {
                        "current_playable_index": 2,
                        "live_playable_index": 3,
                        "playable_list": [
                            { "track": { "id": "1", "album_id": "10" }, "batch_id": "b", "track_source_key": 0 },
                            { "track": { "id": "2", "album_id": "10" }, "batch_id": "b", "track_source_key": 0 },
                            { "track": { "id": "3", "album_id": "10" }, "batch_id": "b", "track_source_key": 0 }
                        ],
                        "wave_entity": { "session_id": "wave-1", "seeds": ["user:onyourwave"] },
                        "track_sources": [{ "key": 0, "track_source": {
                            "wave_source": { "source_type": "ONLINE_BY_DEFAULT", "seeds": ["user:onyourwave"] },
                            "analytics_context": { "from": "phone" }
                        } }]
                    },
                    "analytics_context": { "from": "phone" }
                },
                "options": { "repeat_mode": "REPEAT_MODE_ALL", "shuffle": { "playable_indices": [2, 0, 1] } },
                "fallback_meta": { "title": "Third" }
            },
            "version": { "revision": "rev-1", "action_timestamp_ms": "1700000000000" }
        },
        "devices": [
            { "info": { "device_id": "phone", "title": "Phone", "type": "ANDROID" }, "volume_info": { "volume": 0.5 } },
            { "info": { "device_id": "tv", "title": "TV", "type": "ANDROID_TV" }, "is_offline": true }
        ],
        "active_device_id": active
    }, "rid": "r" })
}

#[test]
fn builds_v1_messages() {
    let versions = Versions::new("pc");
    let known = Known::default();
    let full = v1::encode(
        &identity(),
        &versions,
        &known,
        &Outgoing::Full { queue: local(&["1"], 0), playing: playing(), active: true },
        false,
    )
    .unwrap();
    let state = &full["update_full_state"];
    assert_eq!(state["device"]["info"]["title"], "Tactus on PC");
    assert_eq!(state["player_state"]["player_queue"]["playable_list"][0]["playable_id"], "1");
    assert_eq!(state["player_state"]["player_queue"]["entity_type"], "VARIOUS");
    assert_eq!(state["player_state"]["status"]["progress_ms"], 5_000);
    assert_eq!(full["activity_interception_type"], "DO_NOT_INTERCEPT_BY_DEFAULT");
    let first = state["player_state"]["player_queue"]["version"]["version"].as_u64().unwrap();
    let second = state["player_state"]["status"]["version"]["version"].as_u64().unwrap();
    assert!(second > first);
    let activate = v1::encode(&identity(), &versions, &known, &Outgoing::Activate("phone".into()), false).unwrap();
    assert_eq!(activate["update_active_device"]["device_id_optional"], "phone");
    let album = LocalQueue {
        source: Source::Album("10".into()),
        repeat: Repeat::One,
        shuffle: true,
        index: None,
        ..local(&["1", "2"], 0)
    };
    let queue = v1::encode(&identity(), &versions, &known, &Outgoing::Queue { queue: album, playing: playing() }, true)
        .unwrap();
    let sent = &queue["update_player_state"]["player_state"]["player_queue"];
    assert_eq!((sent["current_playable_index"].as_i64(), sent["entity_type"].as_str()), (Some(-1), Some("ALBUM")));
    assert_eq!(
        (sent["options"]["repeat_mode"].as_str(), &sent["shuffle_optional"]["playable_indices"]),
        (Some("ONE"), &json!([0, 1]))
    );
    assert_eq!(queue["activity_interception_type"], "INTERCEPT_IF_NO_ONE_ACTIVE");
}

#[test]
fn parses_v1_state_in_play_order() {
    let value = json!({
        "player_state": {
            "player_queue": {
                "current_playable_index": 1,
                "playable_list": [
                    { "playable_id": "1", "album_id_optional": "10", "title": "One" },
                    { "playable_id": "2", "title": "Two" },
                    { "playable_id": "3" }
                ],
                "shuffle_optional": { "playable_indices": [1, 2, 0] },
                "options": { "repeat_mode": "ALL" }
            },
            "status": { "paused": true, "progress_ms": "1200", "duration_ms": "60000", "playback_speed": 1.5 }
        },
        "devices": [{ "info": { "device_id": "phone", "title": "Phone", "type": "ANDROID" }, "volume_info": { "volume": 0.5 } }],
        "active_device_id_optional": "phone"
    });
    let mut known = Known::default();
    let incoming = decode(Protocol::V1, &mut known, &value);
    let Incoming::State(shared) = &incoming[0] else { panic!("no state") };
    let ids: Vec<&str> = shared.queue.iter().map(|track| track.id.as_str()).collect();
    assert_eq!((ids, shared.index), (vec!["2", "3", "1"], Some(0)));
    assert_eq!((shared.shuffle, shared.repeat, shared.active.as_deref()), (true, Repeat::All, Some("phone")));
    assert_eq!((shared.playing.progress_ms, shared.playing.speed), (1200, 1.5));
    assert_eq!((shared.devices[0].title.as_str(), shared.queue[2].title.as_str()), ("Phone", "One"));
    assert!(shared.context.is_some());
}

#[test]
fn edits_a_v1_queue_from_here() {
    let versions = Versions::new("pc");
    let value = json!({ "player_state": {
        "player_queue": {
            "entity_id": "77",
            "entity_type": "PLAYLIST",
            "current_playable_index": 1,
            "playable_list": [{ "playable_id": "1", "from": "phone" }, { "playable_id": "2" }, { "playable_id": "3" }]
        },
        "status": { "paused": false, "progress_ms": "9000", "duration_ms": "60000" }
    } });
    let mut known = Known::default();
    decode(Protocol::V1, &mut known, &value);
    let sent = |command: Command| {
        let message = v1::encode(&identity(), &versions, &known, &Outgoing::Command(command), false).unwrap();
        message["update_player_state"]["player_state"].clone()
    };
    let next = sent(Command::Next);
    assert_eq!(next["player_queue"]["current_playable_index"], 2);
    assert_eq!(
        (next["status"]["progress_ms"].as_u64(), next["player_queue"]["entity_id"].as_str()),
        (Some(0), Some("77"))
    );
    let removed = sent(Command::Remove(vec![1]));
    assert_eq!(
        removed["player_queue"]["playable_list"],
        json!([{ "playable_id": "1", "from": "phone" }, { "playable_id": "3" }])
    );
    assert_eq!(removed["player_queue"]["current_playable_index"], 1);
    let moved = sent(Command::Move { from: 0, to: 2 });
    let ids: Vec<String> =
        moved["player_queue"].list("playable_list").iter().map(|entry| entry.id("playable_id")).collect();
    assert_eq!(
        (ids, moved["player_queue"]["current_playable_index"].as_u64()),
        (vec!["2".into(), "3".into(), "1".into()], Some(0))
    );
    let shuffled = sent(Command::Shuffle(true));
    assert_eq!(shuffled["player_queue"]["shuffle_optional"]["playable_indices"][0], 1);
    let paused = v1::encode(&identity(), &versions, &known, &Outgoing::Command(Command::Pause), false).unwrap();
    assert_eq!(paused["update_playing_status"]["playing_status"]["paused"], true);
    assert!(v1::encode(&identity(), &versions, &known, &Outgoing::Command(Command::PlayItem(9)), false).is_none());
}

#[test]
fn connects_with_v2_frames_like_the_official_client() {
    let versions = Versions::new("pc");
    let known = Known::default();
    let full = Outgoing::Full { queue: local(&["1", "2"], 1), playing: playing(), active: false };
    let connect = v2::encode(&identity(), &versions, &known, &full, false).unwrap();
    let snapshot = &connect["connect_command"]["player_state_snapshot"];
    let wave = &snapshot["state"]["queue"]["wave_queue"];
    assert_eq!(wave["playable_list"][1], json!({ "track": { "id": "2", "album_id": "10" }, "track_source_key": 1 }));
    assert_eq!((wave["current_playable_index"].as_u64(), wave["live_playable_index"].as_u64()), (Some(1), Some(2)));
    assert_eq!(
        wave["track_sources"][0]["track_source"]["phonoteka_source"]["entity_context"],
        "BASED_ON_ENTITY_BY_DEFAULT"
    );
    assert_eq!(snapshot["state"]["playing_status"]["progress_ms"], "5000");
    assert_eq!(snapshot["state"]["fallback_meta"]["title"], "Song 2");
    assert_eq!(connect["connect_command"]["device_snapshot"]["connection_type"], "STANDARD");
    assert_eq!(connect["target_api_version"]["version"], "0.0.1");
    let later = v2::encode(&identity(), &versions, &known, &full, true).unwrap();
    assert!(later["player_state_command"]["update_state"]["queue"]["wave_queue"].is_object());
    let empty = Outgoing::Full { queue: LocalQueue::default(), playing: playing(), active: false };
    let empty = v2::encode(&identity(), &versions, &known, &empty, false).unwrap();
    let state = &empty["connect_command"]["player_state_snapshot"]["state"];
    assert_eq!(
        (state["queue"]["empty_queue"].clone(), state["playing_status"]["progress_ms"].as_str()),
        (json!({}), Some("0"))
    );
    let status = v2::encode(&identity(), &versions, &known, &Outgoing::Status(playing()), true).unwrap();
    assert_eq!(status["player_state_command"]["update_playing_status"]["duration_ms"], "60000");
    assert!(status["player_state_command"]["version"]["revision"].is_string());
}

#[test]
fn follows_v2_state_and_partial_updates() {
    let mut known = Known::default();
    let incoming = decode(Protocol::V2, &mut known, &v2_full_state("phone"));
    let Incoming::State(shared) = &incoming[0] else { panic!("no state") };
    let ids: Vec<&str> = shared.queue.iter().map(|track| track.id.as_str()).collect();
    assert_eq!((ids, shared.index), (vec!["3", "1", "2"], Some(0)));
    assert_eq!((shared.queue[0].title.as_str(), shared.repeat, shared.shuffle), ("Third", Repeat::All, true));
    assert_eq!((shared.devices.len(), shared.active.as_deref(), known.revision.as_str()), (1, Some("phone"), "rev-1"));
    let status = json!({ "forwarded_player_state_command": {
        "update_playing_status": { "progress_ms": "3000", "duration_ms": "60000", "paused": false, "playback_speed": 1.0 },
        "version": { "revision": "rev-2" }
    } });
    let Incoming::State(shared) = &decode(Protocol::V2, &mut known, &status)[0] else { panic!("no state") };
    assert_eq!(
        (shared.playing.progress_ms, shared.playing.paused, shared.queue[0].title.as_str()),
        (3000, false, "Third")
    );
    assert_eq!(known.revision, "rev-2");
    let options =
        json!({ "forwarded_player_state_command": { "update_options": { "repeat_mode": "REPEAT_MODE_ONE" } } });
    let Incoming::State(shared) = &decode(Protocol::V2, &mut known, &options)[0] else { panic!("no state") };
    assert_eq!((shared.repeat, shared.shuffle, shared.queue[0].id.as_str()), (Repeat::One, false, "1"));
    let devices = json!({ "device_states_update": { "devices": [
        { "info": { "device_id": "phone", "title": "Phone", "type": "ANDROID" }, "is_offline": true },
        { "info": { "device_id": "speaker", "title": "Speaker", "type": "SMART_SPEAKER" } }
    ] } });
    let Incoming::State(shared) = &decode(Protocol::V2, &mut known, &devices)[0] else { panic!("no state") };
    assert_eq!(shared.devices.iter().map(|device| device.id.as_str()).collect::<Vec<_>>(), vec!["speaker"]);
    let handover = json!({ "active_device_update": { "full_state": { "player_state": {}, "devices": [] } } });
    let Incoming::State(shared) = &decode(Protocol::V2, &mut known, &handover)[0] else { panic!("no state") };
    assert_eq!(shared.active, None);
    assert!(decode(Protocol::V2, &mut known, &json!({ "rid": "x" })).is_empty());
}

#[test]
fn takes_and_sends_v2_commands() {
    let mut known = Known::default();
    decode(Protocol::V2, &mut known, &v2_full_state("phone"));
    let forwarded = |command: Value| {
        let value = json!({ "forwarded_player_command": command, "rid": "r" });
        decode(Protocol::V2, &mut Known::default(), &value)
    };
    assert_eq!(forwarded(json!({ "play": {}, "expected_revision": "x" })), vec![Incoming::Command(Command::Play)]);
    assert_eq!(
        forwarded(json!({ "seek": { "position_ms": "185818" } })),
        vec![Incoming::Command(Command::Seek(185_818))]
    );
    assert_eq!(forwarded(json!({ "play_item": { "index": 1 } })), vec![Incoming::Command(Command::PlayItem(1))]);
    assert_eq!(
        forwarded(json!({ "set_shuffle_mode": { "shuffle_mode": "SHUFFLE_MODE_ON" } })),
        vec![Incoming::Command(Command::Shuffle(true))]
    );
    assert_eq!(
        forwarded(json!({ "move_in_queue": { "source_index": 6, "destination_index": 0 } })),
        vec![Incoming::Command(Command::Move { from: 6, to: 0 })]
    );
    assert_eq!(
        forwarded(json!({ "remove_from_queue": { "indices": [0] } })),
        vec![Incoming::Command(Command::Remove(vec![0]))]
    );
    assert!(forwarded(json!({ "add_tracks_to_queue": { "tracks": [] } })).is_empty());
    let versions = Versions::new("pc");
    let sent = |command: Command| v2::encode(&identity(), &versions, &known, &Outgoing::Command(command), true);
    let play = sent(Command::PlayItem(1)).unwrap();
    assert_eq!(play["player_command"], json!({ "play_item": { "index": 0 }, "expected_revision": "rev-1" }));
    let remove = sent(Command::Remove(vec![0, 2])).unwrap();
    assert_eq!(remove["player_command"]["remove_from_queue"]["indices"], json!([1, 2]));
    assert_eq!(sent(Command::Seek(42)).unwrap()["player_command"]["seek"]["position_ms"], "42");
    assert_eq!(
        sent(Command::Repeat(Repeat::Off)).unwrap()["player_command"]["set_repeat_mode"]["repeat_mode"],
        "REPEAT_MODE_NONE_BY_DEFAULT"
    );
    assert!(sent(Command::PlayItem(7)).is_none());
}

#[test]
fn keeps_the_context_of_an_adopted_v2_queue() {
    let mut known = Known::default();
    let Incoming::State(shared) = decode(Protocol::V2, &mut known, &v2_full_state("phone")).remove(0) else {
        panic!("no state")
    };
    let mut queue = LocalQueue {
        tracks: shared.queue.clone(),
        index: shared.index,
        source: Source::Various,
        context: shared.context.clone(),
        ..LocalQueue::default()
    };
    queue.tracks.push(Playable { id: "4".into(), ..Playable::default() });
    let versions = Versions::new("pc");
    let sent =
        v2::encode(&identity(), &versions, &Known::default(), &Outgoing::Queue { queue, playing: playing() }, true);
    let wave = sent.unwrap()["player_state_command"]["update_state"]["queue"]["wave_queue"].clone();
    assert_eq!(wave["wave_entity"]["session_id"], "wave-1");
    assert_eq!(
        wave["playable_list"][0],
        json!({ "track": { "id": "3", "album_id": "10" }, "batch_id": "b", "track_source_key": 0 })
    );
    assert_eq!(wave["playable_list"][3], json!({ "track": { "id": "4" }, "track_source_key": 1 }));
    assert_eq!(wave["track_sources"].as_array().map(Vec::len), Some(2));
    assert_eq!(wave["live_playable_index"], 3);
}

#[test]
fn intercepts_and_goes_quiet_when_asked() {
    with_session(Protocol::V1, true, |session| {
        assert!(session.encode(&Outgoing::Activate("pc".into())).is_empty());
        let full = session.encode(&Outgoing::Full { queue: local(&["1"], 0), playing: playing(), active: true });
        assert_eq!(full[0]["activity_interception_type"], "INTERCEPT_IF_NO_ONE_ACTIVE");
        let again = session.encode(&Outgoing::Queue { queue: local(&["1"], 0), playing: playing() });
        assert_eq!(again[0]["activity_interception_type"], "DO_NOT_INTERCEPT_BY_DEFAULT");
        session.active = true;
        session.known.shared.active = Some("phone".into());
        assert_eq!(session.quiet_messages()[0]["update_session_params"]["mute_events_if_passive"], true);
        assert!(session.quiet_messages().is_empty());
    });
    with_session(Protocol::V2, false, |session| {
        assert_eq!(session.encode(&Outgoing::Activate("pc".into()))[0]["active_device_command"]["device_id"], "pc");
        let connect = session.encode(&Outgoing::Full { queue: local(&["1"], 0), playing: playing(), active: false });
        assert!(connect[0].get("connect_command").is_some());
        let update = session.encode(&Outgoing::Full { queue: local(&["1"], 0), playing: playing(), active: false });
        assert!(update[0].get("player_state_command").is_some());
        session.active = true;
        session.known.shared.active = Some("phone".into());
        assert!(session.quiet_messages().is_empty());
        assert!(session.session_params()["session_params_command"]["mute_events_if_passive"].as_bool().unwrap());
    });
}

#[test]
fn parses_errors_and_falls_back_to_v1() {
    let error = json!({ "error": {
        "message": "Ynison service is temporary unavailable.",
        "grpc_code": 14,
        "http_code": 503,
        "details": { "ynison-error-code": "500140000", "ynison-go-away-for-seconds": "3600", "ynison-backoff-millis": "0:2000:9000" }
    } });
    let error = v1::decode(&error, &mut Known::default()).unwrap_err();
    assert_eq!(error.message, "Ynison service is temporary unavailable.");
    assert_eq!((error.grpc_code, error.http_code, error.go_away_seconds), (Some(14), Some(503), Some(3600)));
    assert_eq!(error.backoff_ms, vec![0, 2000, 9000]);
    assert!(!error.unauthorized() && !error.displaced() && !error.wants_v1());
    let parse = |error: Value| ServerError::parse(&error);
    assert!(parse(json!({ "grpc_code": 9, "details": { "ynison-error-code": "400090005" } })).wants_v1());
    let required = json!({
        "grpc_code": "9",
        "extra_headers": { "Ynison-Error-Code": "400090004", "rid": "abc" },
        "details": { "contract_code": "CONTRACT_V1_FALLBACK_REQUIRED", "reason": "ACTIVE_DEVICE_USES_V1", "command_applied": "false" }
    });
    assert!(parse(required.clone()).wants_v1());
    let mut unconfirmed = required;
    unconfirmed["details"]["command_applied"] = "true".into();
    assert!(!parse(unconfirmed).wants_v1());
    assert!(parse(json!({ "details": { "ynison-error-code": "300100001" } })).rebalance());
}

#[test]
fn classifies_server_errors() {
    let parse = |error: Value| ServerError::parse(&error);
    assert!(parse(json!({ "grpc_code": "16" })).unauthorized());
    assert!(parse(json!({ "http_code": 403 })).unauthorized());
    assert!(parse(json!({ "extra_headers": { "ynison-error-code": "400090001" } })).displaced());
    assert_eq!(parse(json!({})).message, "Ynison error");
    let mut backoff = Backoff::default();
    assert!(matches!(judge(&parse(json!({ "grpc_code": 16 })), &mut backoff), Verdict::Stop));
    let go_away = parse(json!({ "details": { "ynison-go-away-for-seconds": "60" } }));
    assert!(matches!(judge(&go_away, &mut backoff), Verdict::Wait(wait) if wait == Duration::from_secs(60)));
    let rebalance = parse(json!({ "details": { "ynison-error-code": "300100002" } }));
    assert!(matches!(judge(&rebalance, &mut backoff), Verdict::Wait(Duration::ZERO)));
    assert!(matches!(judge(&rebalance, &mut backoff), Verdict::Wait(wait) if wait > Duration::ZERO));
}

#[test]
fn backs_off_on_the_server_schedule() {
    let mut backoff = Backoff::default();
    let steps: Vec<u64> = (0..5).map(|_| backoff.delay().as_millis() as u64 / 1000).collect();
    assert_eq!(steps, vec![0, 1, 5, 30, 30]);
    backoff.adopt(&[100, 200]);
    backoff.reset();
    assert!(backoff.delay() < Duration::from_millis(100 + JITTER_MS));
    assert!(backoff.delay() >= Duration::from_millis(200));
}

#[test]
fn makes_random_uuids() {
    let versions = Versions::new("pc");
    let (first, second) = (versions.request_id(), versions.request_id());
    assert_ne!(first, second);
    let groups: Vec<usize> = first.split('-').map(str::len).collect();
    assert_eq!(groups, vec![8, 4, 4, 4, 12]);
    assert_eq!(&first[14..15], "4");
    assert!("89ab".contains(&first[19..20]));
}

#[test]
fn accepts_only_whole_shuffle_orders() {
    assert_eq!(play_order(3, &[2, 0, 1]), Some(vec![2, 0, 1]));
    assert_eq!(play_order(3, &[2, 2, 1]), None);
    assert_eq!(play_order(3, &[0, 1]), None);
    assert_eq!(play_order(0, &[]), None);
}

#[test]
fn encodes_the_handshake_like_the_official_client() {
    let encoded = protocol(&identity(), &[("Ynison-Session-Id", "42")]);
    let rest = encoded.strip_prefix("Bearer, v2, ").unwrap();
    assert!(rest.bytes().all(|byte| byte.is_ascii_alphanumeric() || b"%-_.~".contains(&byte)));
    assert!(rest.contains("Ynison-Session-Id%22%3A%2242%22"));
    assert!(rest.contains("%5C%22app_name%5C%22%3A%5C%22Tactus%20on%20PC%5C%22"));
    assert!(rest.contains("%5C%22type%5C%22%3A%5C%221%5C%22"));
    let keep_alive = KeepAlive::parse(&json!({ "keep_alive_time_seconds": 5, "keep_alive_timeout_seconds": "7" }));
    assert_eq!(keep_alive, KeepAlive { interval: Duration::from_secs(5), timeout: Duration::from_secs(7) });
    assert_eq!(KeepAlive::parse(&Value::Null).interval, PING_INTERVAL);
    assert_eq!(Protocol::default().state_path(), "/ynison_state.v2.YnisonStateService/PutYnisonState");
}
