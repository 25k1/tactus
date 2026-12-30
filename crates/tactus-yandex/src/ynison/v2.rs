use super::{
    APP_NAME, Command, Device, FROM, Identity, Incoming, Known, LocalQueue, Outgoing, Playable, Playing, Protocol,
    QueueContext, Repeat, ServerError, Source, Versions, indices, now_ms, speed,
};
use crate::parse::Json;
use serde_json::{Value, json};

const API_VERSION: &str = "0.0.1";
const DEFAULT_CONTEXT: &str = "BASED_ON_ENTITY_BY_DEFAULT";

fn repeat_name(repeat: Repeat) -> &'static str {
    match repeat {
        Repeat::Off => "REPEAT_MODE_NONE_BY_DEFAULT",
        Repeat::One => "REPEAT_MODE_ONE",
        Repeat::All => "REPEAT_MODE_ALL",
    }
}

fn repeat_mode(value: &Value) -> Repeat {
    match (value.as_str(), value.as_u64()) {
        (Some("REPEAT_MODE_ONE"), _) | (_, Some(1)) => Repeat::One,
        (Some("REPEAT_MODE_ALL"), _) | (_, Some(2)) => Repeat::All,
        _ => Repeat::Off,
    }
}

fn version(versions: &Versions) -> Value {
    json!({ "revision": versions.request_id(), "action_timestamp_ms": now_ms().to_string() })
}

/// The server closes the connection when the position runs past the duration, and wants zeros for no track.
fn status(playing: &Playing, has_track: bool) -> Value {
    let duration = if has_track { playing.duration_ms } else { 0 };
    let progress = if duration > 0 { playing.progress_ms.min(duration) } else { 0 };
    let speed = if playing.speed > 0.0 { playing.speed } else { 1.0 };
    json!({
        "progress_ms": progress.to_string(),
        "duration_ms": duration.to_string(),
        "paused": playing.paused,
        "playback_speed": speed
    })
}

fn track_source(source: &Source) -> Value {
    let phonoteka = |kind: &str, entity: Value| {
        let mut phonoteka = json!({ "entity_context": DEFAULT_CONTEXT });
        if !kind.is_empty() {
            phonoteka[kind] = entity;
        }
        json!({ "phonoteka_source": phonoteka, "analytics_context": { "from": FROM } })
    };
    match source {
        Source::Various => phonoteka("", Value::Null),
        Source::Album(id) => phonoteka("album", json!({ "id": id, "type": "ALBUM_TYPE_UNKNOWN" })),
        Source::Artist(id) => phonoteka("artist", json!({ "id": id })),
        Source::Playlist(id) => phonoteka("playlist", json!({ "id": id })),
        Source::Wave(seeds) => json!({
            "wave_source": { "source_type": "ONLINE_BY_DEFAULT", "seeds": seeds },
            "analytics_context": { "from": FROM }
        }),
    }
}

/// Builds the queue, keeping the raw entries, wave session and sources of a queue another device started.
fn queue_value(queue: &LocalQueue) -> Value {
    let base = queue.context.as_ref().filter(|context| context.protocol == Protocol::V2).map(|context| &context.queue);
    let analytics = base.map(|base| base.at("analytics_context").clone()).filter(Value::is_object);
    let analytics = analytics.unwrap_or_else(|| json!({ "from": FROM }));
    if queue.tracks.is_empty() {
        return json!({ "empty_queue": {}, "analytics_context": analytics });
    }
    let mut wave = base.map(|base| base.at("wave_queue").clone()).filter(Value::is_object).unwrap_or_else(|| json!({}));
    let raw = wave.list("playable_list").to_vec();
    let mut sources = wave.list("track_sources").to_vec();
    let mut own_key = None;
    let mut playables = Vec::with_capacity(queue.tracks.len());
    for track in &queue.tracks {
        if let Some(entry) = raw.iter().find(|entry| entry.at("track").id("id") == track.id) {
            playables.push(entry.clone());
            continue;
        }
        let key = *own_key.get_or_insert_with(|| {
            let key = sources.iter().map(|source| source.num("key")).max().unwrap_or_default() + 1;
            sources.push(json!({ "key": key, "track_source": track_source(&queue.source) }));
            key
        });
        let mut entry = json!({ "track": { "id": track.id }, "track_source_key": key });
        if !track.album_id.is_empty() {
            entry["track"]["album_id"] = track.album_id.clone().into();
        }
        playables.push(entry);
    }
    let used: Vec<u64> = playables.iter().map(|entry| entry.num("track_source_key")).collect();
    sources.retain(|source| used.contains(&source.num("key")));
    let current = queue.index.unwrap_or_default().min(playables.len() - 1);
    let live = if wave.get("wave_entity").is_some() {
        wave.num("live_playable_index").max(current as u64)
    } else {
        playables.len() as u64
    };
    wave["current_playable_index"] = current.into();
    wave["live_playable_index"] = live.into();
    wave["playable_list"] = playables.into();
    wave["track_sources"] = sources.into();
    json!({ "wave_queue": wave, "analytics_context": analytics })
}

fn options(queue: &LocalQueue) -> Value {
    let mut options = json!({ "repeat_mode": repeat_name(queue.repeat) });
    if queue.shuffle && !queue.tracks.is_empty() {
        options["shuffle"] = json!({ "playable_indices": (0..queue.tracks.len()).collect::<Vec<_>>() });
    }
    options
}

fn player_state(queue: &LocalQueue, playing: &Playing) -> Value {
    let title = queue.index.and_then(|index| queue.tracks.get(index)).map_or("", |track| track.title.as_str());
    json!({
        "playing_status": status(playing, !queue.tracks.is_empty()),
        "queue": queue_value(queue),
        "options": options(queue),
        "fallback_meta": { "title": title }
    })
}

fn device_snapshot(identity: &Identity, active: bool) -> Value {
    json!({
        "info": {
            "device_id": identity.id,
            "title": identity.title,
            "type": "WEB",
            "app_name": APP_NAME,
            "app_version": env!("CARGO_PKG_VERSION")
        },
        "capabilities": { "can_be_player": true, "can_be_remote_controller": true, "can_be_volume_controlled": false },
        "volume_info": { "volume": 1.0 },
        "connection_type": "STANDARD",
        "is_currently_active": active
    })
}

fn command(known: &Known, command: &Command) -> Option<Value> {
    let list_index = |position: usize| known.list_index(position);
    let body = match command {
        Command::Play => json!({ "play": {} }),
        Command::Pause => json!({ "pause": {} }),
        Command::Next => json!({ "next": {} }),
        Command::Previous => json!({ "prev": { "force": true } }),
        Command::Seek(position) => json!({ "seek": { "position_ms": position.to_string() } }),
        Command::PlayItem(position) => json!({ "play_item": { "index": list_index(*position)? } }),
        Command::Speed(speed) => json!({ "set_playback_speed": { "speed": speed } }),
        Command::Repeat(repeat) => json!({ "set_repeat_mode": { "repeat_mode": repeat_name(*repeat) } }),
        Command::Shuffle(on) => json!({
            "set_shuffle_mode": { "shuffle_mode": if *on { "SHUFFLE_MODE_ON" } else { "SHUFFLE_MODE_OFF_BY_DEFAULT" } }
        }),
        Command::Remove(positions) => {
            let mut indices: Vec<usize> = positions.iter().filter_map(|position| list_index(*position)).collect();
            indices.sort_unstable();
            indices.dedup();
            json!({ "remove_from_queue": { "indices": indices } })
        }
        Command::Move { from, to } => {
            json!({ "move_in_queue": { "source_index": list_index(*from)?, "destination_index": list_index(*to)? } })
        }
    };
    let mut body = body;
    body["expected_revision"] = known.revision.clone().into();
    Some(json!({ "player_command": body }))
}

pub(super) fn encode(
    identity: &Identity,
    versions: &Versions,
    known: &Known,
    outgoing: &Outgoing,
    connected: bool,
) -> Option<Value> {
    let state_command =
        |key: &str, value: Value| json!({ "player_state_command": { key: value, "version": version(versions) } });
    let mut message = match outgoing {
        Outgoing::Full { queue, playing, active } if !connected => json!({
            "connect_command": {
                "player_state_snapshot": { "state": player_state(queue, playing), "version": version(versions) },
                "device_snapshot": device_snapshot(identity, *active)
            }
        }),
        Outgoing::Full { queue, playing, .. } | Outgoing::Queue { queue, playing } => {
            state_command("update_state", player_state(queue, playing))
        }
        Outgoing::Status(playing) => state_command("update_playing_status", status(playing, playing.duration_ms > 0)),
        Outgoing::Command(order) => command(known, order)?,
        Outgoing::Activate(device) => json!({ "active_device_command": { "device_id": device } }),
        Outgoing::Volume { device, volume } => {
            json!({ "volume_command": { "device_id": device, "volume_info": { "volume": volume } } })
        }
    };
    envelope(&mut message, versions);
    Some(message)
}

fn envelope(message: &mut Value, versions: &Versions) {
    message["rid"] = versions.request_id().into();
    message["activity_interception_type"] = "DO_NOT_INTERCEPT_BY_DEFAULT".into();
    message["target_api_version"] = json!({ "version": API_VERSION });
}

pub(super) fn session_params(versions: &Versions) -> Value {
    let mut message =
        json!({ "session_params_command": { "mute_events_if_passive": true, "connection_type": "STANDARD" } });
    envelope(&mut message, versions);
    message
}

fn devices(list: &[Value]) -> impl Iterator<Item = Device> + '_ {
    list.iter().filter(|device| !device.flag("is_offline")).map(|device| Device {
        id: device.at("info").text("device_id").to_owned(),
        title: device.at("info").text("title").to_owned(),
        kind: device.at("info").id("type"),
        volume: device.at("volume_info").at("volume").as_f64().unwrap_or_default(),
    })
}

fn playing(status: &Value) -> Playing {
    Playing {
        paused: status.flag("paused"),
        progress_ms: status.num("progress_ms"),
        duration_ms: status.num("duration_ms"),
        speed: speed(status.at("playback_speed")),
    }
}

/// Applies the parts of a player state that are present; v2 sends status, options and queue separately.
fn apply_state(state: &Value, known: &mut Known) {
    if let Some(status) = state.get("playing_status") {
        known.shared.playing = playing(status);
    }
    if let Some(options) = state.get("options") {
        known.shared.repeat = repeat_mode(options.at("repeat_mode"));
        known.shuffle = indices(options.at("shuffle").at("playable_indices"));
    }
    if let Some(queue) = state.get("queue") {
        let wave = queue.at("wave_queue");
        known.list = wave.list("playable_list").to_vec();
        known.current = (!known.list.is_empty()).then(|| wave.num("current_playable_index") as usize);
        known.shared.context = Some(QueueContext { protocol: Protocol::V2, queue: queue.clone() });
    }
    let earlier = std::mem::take(&mut known.shared.queue);
    let mut playables: Vec<Playable> = known
        .list
        .iter()
        .map(|entry| {
            let id = entry.at("track").id("id");
            let title = earlier.iter().find(|track| track.id == id).map_or_default(|track| track.title.clone());
            Playable { album_id: entry.at("track").id("album_id"), id, title }
        })
        .collect();
    if let (Some(meta), Some(current)) =
        (state.get("fallback_meta"), known.current.and_then(|current| playables.get_mut(current)))
    {
        meta.text("title").clone_into(&mut current.title);
    }
    known.arrange(playables);
}

fn full_state(full: &Value, known: &mut Known) {
    let snapshot = full.at("player_state");
    snapshot.at("version").text("revision").clone_into(&mut known.revision);
    apply_state(snapshot.at("state"), known);
    known.shared.devices = devices(full.list("devices")).collect();
    known.shared.active = Some(full.text("active_device_id").to_owned()).filter(|id| !id.is_empty());
}

fn decode_command(command: &Value) -> Option<Command> {
    let index = |value: &Value| usize::try_from(value.num("index")).ok();
    let (name, body) = command.as_object()?.iter().find(|(name, _)| *name != "expected_revision")?;
    Some(match name.as_str() {
        "play" => Command::Play,
        "pause" => Command::Pause,
        "next" => Command::Next,
        "prev" => Command::Previous,
        "seek" => Command::Seek(body.num("position_ms")),
        "play_item" => Command::PlayItem(index(body)?),
        "set_playback_speed" => Command::Speed(speed(body.at("speed"))),
        "set_repeat_mode" => Command::Repeat(repeat_mode(body.at("repeat_mode"))),
        "set_shuffle_mode" => Command::Shuffle(body.text("shuffle_mode") == "SHUFFLE_MODE_ON"),
        "remove_from_queue" => Command::Remove(indices(body.at("indices"))),
        "move_in_queue" => Command::Move {
            from: usize::try_from(body.num("source_index")).ok()?,
            to: usize::try_from(body.num("destination_index")).ok()?,
        },
        _ => return None,
    })
}

pub(super) fn decode(value: &Value, known: &mut Known) -> Result<Vec<Incoming>, Box<ServerError>> {
    if let Some(error) = value.get("error") {
        return Err(Box::new(ServerError::parse(error)));
    }
    if let Some(full) = value.get("full_state").or_else(|| value.at("active_device_update").get("full_state")) {
        full_state(full, known);
    } else if let Some(command) = value.get("forwarded_player_command") {
        return Ok(decode_command(command).map(Incoming::Command).into_iter().collect());
    } else if let Some(update) = value.get("forwarded_player_state_command") {
        if let Some(revision) = update.at("version").get("revision").and_then(Value::as_str) {
            revision.clone_into(&mut known.revision);
        }
        let state = match (update.get("update_playing_status"), update.get("update_options")) {
            (Some(status), _) => json!({ "playing_status": status }),
            (None, Some(options)) => json!({ "options": options }),
            (None, None) => update.at("update_state").clone(),
        };
        apply_state(&state, known);
    } else if let Some(update) = value.get("device_states_update") {
        for gone in update.list("devices").iter().filter(|device| device.flag("is_offline")) {
            let id = gone.at("info").text("device_id");
            known.shared.devices.retain(|device| device.id != id);
        }
        for device in devices(update.list("devices")) {
            match known.shared.devices.iter_mut().find(|known| known.id == device.id) {
                Some(known) => *known = device,
                None => known.shared.devices.push(device),
            }
        }
    } else {
        return Ok(Vec::new());
    }
    Ok(vec![Incoming::State(known.shared.clone())])
}
