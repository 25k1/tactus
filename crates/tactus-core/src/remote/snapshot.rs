//! The JSON the remote control API serves, built from the player.

use crate::download::DownloadState;
use crate::player::Player;
use serde_json::{Value, json};
use tactus_api::{Relation, Target, Track};

fn track(track: &Track) -> Value {
    json!({
        "id": track.id,
        "title": track.title,
        "version": track.version,
        "artist": track.artist,
        "artistId": track.artist_id,
        "album": track.album,
        "albumId": track.album_id,
        "coverUrl": track.cover,
        "durationMs": track.duration_ms,
    })
}

/// `now_playing` is the announcement text the window would speak.
pub fn status(player: &Player, now_playing: Option<&str>) -> Value {
    let target = player.track.clone().map(Target::Track);
    let has = |relation| target.as_ref().is_some_and(|target| player.has(target, relation));
    json!({
        "playing": player.playing,
        "positionMs": player.position_ms,
        "volume": player.settings.volume,
        "speed": player.speed(),
        "repeat": player.settings.repeat,
        "shuffle": player.settings.shuffle,
        "liked": has(Relation::Like),
        "disliked": has(Relation::Dislike),
        "queueIndex": player.visible_queue().index(),
        "queueLength": player.visible_queue().len(),
        "account": player.profile().account.as_ref().map(|_| player.profile().label()),
        "nowPlaying": now_playing,
        "sleep": player.sleep_timer(),
        "sleepRemainingMs": player.sleep_remaining().map(|remaining| remaining.as_millis() as u64),
        "track": player.track.as_ref().map_or(Value::Null, track),
    })
}

pub fn queue(player: &Player) -> Value {
    Value::Array(player.visible_queue().tracks().iter().map(track).collect())
}

pub fn lyrics(player: &Player) -> Value {
    player.lyrics.as_ref().map_or(Value::Null, |lyrics| {
        json!({
            "synced": lyrics.synced(),
            "writers": lyrics.writers,
            "lines": lyrics.lines.iter().map(|line| json!({ "timeMs": line.time_ms, "text": line.text })).collect::<Vec<_>>(),
        })
    })
}

/// `state` describes a download's state in the interface language.
pub fn downloads(player: &Player, state: impl Fn(&DownloadState) -> String) -> Value {
    player
        .downloads
        .iter()
        .map(|download| {
            json!({
                "id": download.id,
                "track": track(&download.track),
                "state": state(&download.state),
                "path": download.file().map(|path| path.display().to_string()),
            })
        })
        .collect()
}
