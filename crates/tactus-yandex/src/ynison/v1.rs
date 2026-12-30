use super::{
    APP_NAME, Command, Device, FROM, Identity, Incoming, Known, LocalQueue, Outgoing, Playable, Playing, Protocol,
    QueueContext, Repeat, ServerError, Source, Versions, indices, now_ms, speed,
};
use crate::parse::Json;
use serde_json::{Value, json};

fn status(playing: &Playing, versions: &Versions) -> Value {
    json!({
        "duration_ms": playing.duration_ms,
        "paused": playing.paused,
        "playback_speed": playing.speed,
        "progress_ms": playing.progress_ms,
        "version": versions.next()
    })
}

fn repeat_name(repeat: Repeat) -> &'static str {
    match repeat {
        Repeat::Off => "NONE",
        Repeat::One => "ONE",
        Repeat::All => "ALL",
    }
}

fn repeat_mode(name: &str) -> Repeat {
    match name {
        "ONE" | "REPEAT_ONE" => Repeat::One,
        "ALL" | "REPEAT_ALL" => Repeat::All,
        _ => Repeat::Off,
    }
}

fn entity(source: &Source) -> (&'static str, String) {
    match source {
        Source::Various => ("VARIOUS", String::new()),
        Source::Album(id) => ("ALBUM", id.clone()),
        Source::Artist(id) => ("ARTIST", id.clone()),
        Source::Playlist(id) => ("PLAYLIST", id.clone()),
        Source::Wave(seeds) => ("RADIO", seeds.first().cloned().unwrap_or_default()),
    }
}

fn playable(track: &Playable, raw: &[Value]) -> Value {
    raw.iter().find(|entry| entry.id("playable_id") == track.id).cloned().unwrap_or_else(|| {
        json!({
            "playable_id": track.id,
            "album_id_optional": track.album_id,
            "playable_type": "TRACK",
            "from": FROM,
            "title": track.title
        })
    })
}

/// A queue as v1 sends it: the raw entries in list order, the playing one, and the shuffled order if any.
struct QueueParts<'a> {
    base: Option<&'a Value>,
    source: &'a Source,
    list: Vec<Value>,
    current: Option<usize>,
    order: Option<Vec<usize>>,
    repeat: Repeat,
}

fn queue_value(parts: QueueParts<'_>, versions: &Versions) -> Value {
    let mut queue = parts.base.filter(|base| base.is_object()).cloned().unwrap_or_else(|| {
        let (kind, id) = entity(parts.source);
        json!({ "entity_id": id, "entity_type": kind, "entity_context": "BASED_ON_ENTITY_BY_DEFAULT", "from_optional": "" })
    });
    queue["current_playable_index"] = parts.current.map_or(-1, |index| index as i64).into();
    queue["playable_list"] = parts.list.into();
    if !queue["options"].is_object() {
        queue["options"] = json!({});
    }
    queue["options"]["repeat_mode"] = repeat_name(parts.repeat).into();
    if let Some(object) = queue.as_object_mut() {
        object.remove("shuffle_optional");
    }
    if let Some(order) = parts.order {
        queue["shuffle_optional"] = json!({ "playable_indices": order });
    }
    queue["version"] = versions.next();
    queue
}

fn local_queue(queue: &LocalQueue, versions: &Versions) -> Value {
    let base = queue.context.as_ref().filter(|context| context.protocol == Protocol::V1).map(|context| &context.queue);
    let raw = base.map_or_default(|base| base.list("playable_list"));
    queue_value(
        QueueParts {
            base,
            source: &queue.source,
            list: queue.tracks.iter().map(|track| playable(track, raw)).collect(),
            current: queue.index,
            order: queue.shuffle.then(|| (0..queue.tracks.len()).collect()),
            repeat: queue.repeat,
        },
        versions,
    )
}

fn player_state(queue: Value, playing: &Playing, versions: &Versions) -> Value {
    json!({ "player_queue": queue, "status": status(playing, versions) })
}

pub(super) fn encode(
    identity: &Identity,
    versions: &Versions,
    known: &Known,
    outgoing: &Outgoing,
    intercept: bool,
) -> Option<Value> {
    let mut message = match outgoing {
        Outgoing::Full { queue, playing, active } => json!({
            "update_full_state": {
                "player_state": player_state(local_queue(queue, versions), playing, versions),
                "device": {
                    "capabilities": { "can_be_player": true, "can_be_remote_controller": true, "volume_granularity": 16 },
                    "info": { "device_id": identity.id, "type": "WEB", "title": identity.title, "app_name": APP_NAME },
                    "volume_info": { "volume": 1.0 },
                    "is_shadow": false
                },
                "is_currently_active": active
            }
        }),
        Outgoing::Status(playing) => {
            json!({ "update_playing_status": { "playing_status": status(playing, versions) } })
        }
        Outgoing::Queue { queue, playing } => {
            json!({ "update_player_state": { "player_state": player_state(local_queue(queue, versions), playing, versions) } })
        }
        Outgoing::Command(command) => control(known, command, versions)?,
        Outgoing::Activate(device) => json!({ "update_active_device": { "device_id_optional": device } }),
        Outgoing::Volume { device, volume } => {
            json!({ "update_volume_info": { "device_id": device, "volume_info": { "volume": volume } } })
        }
    };
    message["rid"] = versions.request_id().into();
    message["player_action_timestamp_ms"] = now_ms().into();
    message["activity_interception_type"] =
        if intercept { "INTERCEPT_IF_NO_ONE_ACTIVE" } else { "DO_NOT_INTERCEPT_BY_DEFAULT" }.into();
    Some(message)
}

pub(super) fn session_params(versions: &Versions) -> Value {
    json!({
        "update_session_params": { "mute_events_if_passive": true },
        "rid": versions.request_id(),
        "player_action_timestamp_ms": now_ms(),
        "activity_interception_type": "DO_NOT_INTERCEPT_BY_DEFAULT"
    })
}

/// The other device's queue being edited from here: v1 has no commands, so a controller rewrites the state.
struct Edit {
    list: Vec<Value>,
    order: Vec<usize>,
    current: Option<usize>,
    shuffled: bool,
    repeat: Repeat,
}

impl Edit {
    fn select(&mut self, position: usize) -> bool {
        let Some(index) = self.order.get(position) else { return false };
        self.current = Some(*index);
        true
    }

    fn shuffle(&mut self, on: bool) {
        self.shuffled = on;
        if !on {
            self.order = (0..self.list.len()).collect();
            return;
        }
        let mut rest: Vec<usize> = (0..self.list.len()).filter(|index| Some(*index) != self.current).collect();
        let mut seed = now_ms() | 1;
        for index in (1..rest.len()).rev() {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            rest.swap(index, (seed % (index as u64 + 1)) as usize);
        }
        self.order = self.current.into_iter().chain(rest).collect();
    }

    fn remove(&mut self, positions: &[usize]) {
        let mut doomed: Vec<usize> =
            positions.iter().filter_map(|position| self.order.get(*position).copied()).collect();
        doomed.sort_unstable();
        doomed.dedup();
        let kept = |index: &usize| doomed.binary_search(index).is_err();
        let renumber = |index: usize| index - doomed.iter().filter(|gone| **gone < index).count();
        let position = self.current.and_then(|current| self.order.iter().position(|index| *index == current));
        let survivors: Vec<usize> = self.order.iter().copied().filter(kept).collect();
        let next = position.and_then(|position| self.order[position..].iter().copied().find(kept));
        self.current = next.or_else(|| survivors.last().copied()).filter(|_| self.current.is_some()).map(renumber);
        self.order = survivors.into_iter().map(renumber).collect();
        for index in doomed.into_iter().rev() {
            self.list.remove(index);
        }
    }

    fn move_item(&mut self, from: usize, to: usize) {
        if from >= self.order.len() || to >= self.order.len() {
            return;
        }
        if self.shuffled {
            let index = self.order.remove(from);
            self.order.insert(to, index);
            return;
        }
        let entry = self.list.remove(from);
        self.list.insert(to, entry);
        self.current = self.current.map(|current| match current {
            current if current == from => to,
            current if from < current && current <= to => current - 1,
            current if to <= current && current < from => current + 1,
            current => current,
        });
    }
}

fn control(known: &Known, command: &Command, versions: &Versions) -> Option<Value> {
    let shared = &known.shared;
    let changed_status =
        |playing: Playing| json!({ "update_playing_status": { "playing_status": status(&playing, versions) } });
    let playing = shared.playing.clone();
    match command {
        Command::Play | Command::Pause => {
            return Some(changed_status(Playing { paused: *command == Command::Pause, ..playing }));
        }
        Command::Seek(position) => return Some(changed_status(Playing { progress_ms: *position, ..playing })),
        Command::Speed(speed) => return Some(changed_status(Playing { speed: *speed, ..playing })),
        _ => {}
    }
    let mut edit = Edit {
        list: known.list.clone(),
        order: known.order.clone(),
        current: known.current,
        shuffled: shared.shuffle,
        repeat: shared.repeat,
    };
    let position = shared.index;
    let mut playing = playing;
    let restart = |playing: &mut Playing| {
        playing.progress_ms = 0;
        playing.paused = false;
    };
    match command {
        Command::Next => {
            edit.select(position?.checked_add(1)?).then_some(())?;
            restart(&mut playing);
        }
        Command::Previous => {
            edit.select(position?.checked_sub(1)?).then_some(())?;
            restart(&mut playing);
        }
        Command::PlayItem(target) => {
            edit.select(*target).then_some(())?;
            restart(&mut playing);
        }
        Command::Repeat(repeat) => edit.repeat = *repeat,
        Command::Shuffle(on) => edit.shuffle(*on),
        Command::Remove(positions) => edit.remove(positions),
        Command::Move { from, to } => edit.move_item(*from, *to),
        Command::Play | Command::Pause | Command::Seek(_) | Command::Speed(_) => {}
    }
    let base = shared.context.as_ref().filter(|context| context.protocol == Protocol::V1).map(|context| &context.queue);
    let queue = queue_value(
        QueueParts {
            base,
            source: &Source::Various,
            list: edit.list,
            current: edit.current,
            order: edit.shuffled.then_some(edit.order),
            repeat: edit.repeat,
        },
        versions,
    );
    Some(json!({ "update_player_state": { "player_state": player_state(queue, &playing, versions) } }))
}

pub(super) fn decode(value: &Value, known: &mut Known) -> Result<Vec<Incoming>, Box<ServerError>> {
    if let Some(error) = value.get("error") {
        return Err(Box::new(ServerError::parse(error)));
    }
    let state = value.at("player_state");
    let queue = state.at("player_queue");
    let status = state.at("status");
    known.shared.devices = value
        .list("devices")
        .iter()
        .map(|device| Device {
            id: device.at("info").text("device_id").to_owned(),
            title: device.at("info").text("title").to_owned(),
            kind: device.at("info").text("type").to_owned(),
            volume: device.at("volume_info").at("volume").as_f64().unwrap_or_default(),
        })
        .collect();
    known.shared.active = Some(value.text("active_device_id_optional").to_owned()).filter(|id| !id.is_empty());
    known.shared.playing = Playing {
        paused: status.flag("paused"),
        progress_ms: status.num("progress_ms"),
        duration_ms: status.num("duration_ms"),
        speed: speed(status.at("playback_speed")),
    };
    known.shared.repeat = repeat_mode(queue.at("options").text("repeat_mode"));
    known.list = queue.list("playable_list").to_vec();
    known.current = usize::try_from(queue.at("current_playable_index").as_i64().unwrap_or(-1)).ok();
    known.shuffle = indices(queue.at("shuffle_optional").at("playable_indices"));
    let playables = known
        .list
        .iter()
        .map(|entry| Playable {
            id: entry.id("playable_id"),
            album_id: entry.id("album_id_optional"),
            title: entry.text("title").to_owned(),
        })
        .collect();
    known.arrange(playables);
    known.shared.context = queue.is_object().then(|| QueueContext { protocol: Protocol::V1, queue: queue.clone() });
    Ok(vec![Incoming::State(known.shared.clone())])
}
