use super::*;
use crate::sign;

impl PlaybackService for YandexService {
    fn on_air(&self, id: &str) -> Result<Vec<Track>> {
        tactus_net::block_on(self.recently_played(id))
    }

    fn audio_source(&self, id: &str, quality: Quality) -> Result<AudioSource> {
        if let Some((station, stream)) = fm_parts(id) {
            let path =
                format!("radio/v1/stations/{}/streams/{}/url", encode_component(station), encode_component(stream));
            let url = parse::fm_stream_url(&tactus_net::block_on(self.get(&path, &[]))?);
            if url.is_empty() {
                return Err(Error::NotFound(id.to_owned()));
            }
            return Ok(AudioSource::new(url, Codec::Aac).via(self.proxy.as_ref()));
        }
        tactus_net::block_on(async {
            let primary = match self.file_info(id, quality).await {
                Ok(info) => {
                    return Ok(AudioSource::new(info.url, Codec::parse(&info.codec)).via(self.proxy.as_ref()));
                }
                Err(error) => error,
            };
            let fallback = self.download_info_link(id).await.map_err(|_| primary)?;
            Ok(AudioSource::new(fallback, Codec::Mp3).via(self.proxy.as_ref()))
        })
    }

    fn report_play(&self, play: &Play) -> Result<()> {
        let (play_id, now) = (sign::random_uuid(), chrono::Utc::now());
        let timestamp = iso(now);
        let body = json!({ "plays": [play_event(play, &play_id, &timestamp)] });
        let request = self.http.post(url("plays")).query(&[("clientNow", timestamp.as_str())]).json(&body);
        match tactus_net::block_on(send(request)) {
            Ok(_) => Ok(()),
            Err(error) if error.kind() == error::ErrorKind::Network => Err(error),
            Err(error) => {
                let uid = tactus_net::block_on(self.uid())?;
                let form = play_form(play, uid, &play_id, now);
                let form: Vec<(&str, &str)> = form.iter().map(|(key, value)| (*key, value.as_str())).collect();
                tactus_net::block_on(self.post("play-audio", &form)).map(drop).map_err(|_| error)
            }
        }
    }

    fn start_wave(&self, seeds: &[String]) -> Result<WaveBatch> {
        let body = json!({ "seeds": seeds, "includeTracksInResponse": true, "interactive": true });
        let batch = parse::wave_batch(&tactus_net::block_on(self.post_json("rotor/session/new", &body))?, "");
        if batch.tracks.is_empty() {
            return Err(Error::NotFound(seeds.join(",")));
        }
        Ok(batch)
    }

    fn wave_tracks(&self, session: &str, queue: &[String]) -> Result<WaveBatch> {
        let value = tactus_net::block_on(
            self.post_json(&format!("rotor/session/{session}/tracks"), &json!({ "queue": queue })),
        )?;
        Ok(parse::wave_batch(&value, session))
    }

    fn wave_feedback(&self, session: &str, batch: &str, event: &WaveEvent) -> Result<()> {
        let timestamp = chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true);
        let mut body = match event {
            WaveEvent::RadioStarted => json!({ "type": "radioStarted", "from": WAVE_FROM }),
            WaveEvent::TrackStarted { track_id } => json!({ "type": "trackStarted", "trackId": track_id }),
            WaveEvent::TrackFinished { track_id, seconds, length } => json!({
                "type": "trackFinished",
                "trackId": track_id,
                "totalPlayedSeconds": seconds,
                "trackLengthSeconds": length,
            }),
            WaveEvent::Skip { track_id, seconds } => {
                json!({ "type": "skip", "trackId": track_id, "totalPlayedSeconds": seconds })
            }
            WaveEvent::Like { track_id } => json!({ "type": "like", "trackId": track_id }),
            WaveEvent::Unlike { track_id } => json!({ "type": "unlike", "trackId": track_id }),
            WaveEvent::Dislike { track_id, seconds } => {
                json!({ "type": "dislike", "trackId": track_id, "totalPlayedSeconds": seconds })
            }
            WaveEvent::Undislike { track_id } => json!({ "type": "undislike", "trackId": track_id }),
        };
        body["timestamp"] = json!(timestamp);
        let mut body = json!({ "event": body, "batchId": (!batch.is_empty()).then_some(batch) });
        if matches!(event, WaveEvent::RadioStarted) {
            body["from"] = json!(WAVE_FROM);
        }
        tactus_net::block_on(self.post_json(&format!("rotor/session/{session}/feedback"), &body))?;
        Ok(())
    }

    fn wave_settings(&self) -> Result<WaveSettings> {
        Ok(parse::wave_settings(&tactus_net::block_on(self.get("rotor/wave/settings", &[]))?))
    }

    fn last_wave(&self) -> Result<LastWave> {
        Ok(parse::last_wave(&tactus_net::block_on(self.get("rotor/wave/last", &[]))?))
    }

    fn reset_last_wave(&self) -> Result<()> {
        tactus_net::block_on(self.post("rotor/wave/last/reset", &[]))?;
        Ok(())
    }

    fn create_room(&self) -> Result<Station> {
        let value = tactus_net::block_on(self.post("wave/rooms", &[]))?;
        parse::wave_room(parse::result(&value)).ok_or_else(|| Error::Api("no wave in the new room".into()))
    }

    fn rename_room(&self, room: &str, name: &str) -> Result<()> {
        let path = format!("wave/rooms/{}", encode_component(room));
        tactus_net::block_on(self.send_json(Method::PUT, &path, &json!({ "name": name })))?;
        Ok(())
    }

    fn leave_room(&self, room: &str) -> Result<()> {
        tactus_net::block_on(self.put(&format!("wave/rooms/{}/exit", encode_component(room))))?;
        Ok(())
    }

    fn join_room(&self, seeds: &[String]) -> Result<Station> {
        tactus_net::block_on(async {
            let found = self.send_json(Method::PUT, "wave/rooms/resolve", &json!({ "seeds": seeds })).await?;
            let room = parse::result(&found).text("roomId").to_owned();
            if room.is_empty() {
                return Err(Error::NotFound(seeds.join(",")));
            }
            let entered = self.put(&format!("wave/rooms/{}/enter", encode_component(&room))).await?;
            parse::wave_room(parse::result(&entered)).ok_or_else(|| Error::Api("no wave in the joined room".into()))
        })
    }

    fn share_wave(&self, seeds: &[String]) -> Result<String> {
        let value = tactus_net::block_on(self.send_json(Method::PUT, "wave/v1/shares", &json!({ "seeds": seeds })))?;
        let id = parse::result(&value).text("shareId");
        if id.is_empty() {
            return Err(Error::Api("no shareId in the wave share response".into()));
        }
        Ok(format!("{}/myvibe/{id}", crate::link::WEB))
    }

    fn generated_stream(&self, station: &str) -> Result<GeneratedStream> {
        let value = tactus_net::block_on(self.get(&format!("rotor/station/{station}/stream"), &[]))?;
        let stream = parse::generated_stream(station, &value);
        if stream.url.is_empty() {
            return Err(Error::NotFound(station.to_owned()));
        }
        Ok(stream)
    }

    fn generated_feedback(&self, station: &str, stream: &str, event: StreamEvent) -> Result<()> {
        let timestamp = chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true);
        let path = format!("rotor/station/{station}/feedback?streamId={}", encode_component(stream));
        tactus_net::block_on(self.post_json(&path, &json!({ "type": event.name(), "timestamp": timestamp })))?;
        Ok(())
    }

    fn active_queue(&self) -> Result<Option<RemoteQueue>> {
        tactus_net::block_on(async {
            let Some(id) = parse::queue_id(&self.get("queues", &[]).await?) else {
                return Ok(None);
            };
            let queue = self.get(&format!("queues/{id}"), &[]).await?;
            Ok::<_, Error>(Some(parse::remote_queue(id, &queue)))
        })
    }

    fn sync_progress(&self, since: &str) -> Result<ProgressSync> {
        let since = if since.is_empty() { FIRST_SYNC } else { since };
        let body = json!({ "lastSyncTimestamp": since, "trackStreams": [] });
        Ok(parse::progress(&tactus_net::block_on(self.post_json("streams/progress/sync", &body))?))
    }

    fn save_progress(&self, progress: &StreamProgress) -> Result<()> {
        let query = progress_query(progress, &iso(chrono::Utc::now()));
        tactus_net::block_on(send(self.http.post(url("streams/progress/save-current")).query(&query)))?;
        Ok(())
    }

    fn set_finished(&self, target: &Target, finished: bool) -> Result<()> {
        let (action, key, id) = match target {
            Target::Track(track) => ("", "trackId", track.id.as_str()),
            Target::Album(id) => ("album-", "albumId", id.as_str()),
            _ => return Err(Error::Unsupported),
        };
        let state = if finished { "finished" } else { "unfinished" };
        let path = format!("streams/progress/mark-{action}{state}");
        tactus_net::block_on(send(self.http.post(url(&path)).query(&[(key, id)])))?;
        Ok(())
    }

    fn create_queue(&self, tracks: &[Track], index: usize, context: &PlayContext) -> Result<String> {
        let body = json!({
            "context": queue_context(context),
            "tracks": tracks.iter().map(|track| json!({
                "trackId": track.id,
                "albumId": track.album_id,
                "from": "desktop_win-own_tracks-track-default",
            })).collect::<Vec<_>>(),
            "currentIndex": index,
            "isInteractive": true,
            "from": "desktop_win",
        });
        let value = tactus_net::block_on(self.post_json("queues", &body))?;
        match parse::result(&value).id("id") {
            id if id.is_empty() => Err(Error::Api("the queue was not created".into())),
            id => Ok(id),
        }
    }

    fn update_queue_position(&self, id: &str, index: usize) -> Result<()> {
        let path = format!("queues/{id}/update-position");
        let index = index.to_string();
        tactus_net::block_on(send(
            self.http.post(url(&path)).query(&[("currentIndex", index.as_str())]).form(&[("isInteractive", "false")]),
        ))?;
        Ok(())
    }
}

const FIRST_SYNC: &str = "1970-01-01T00:00:00.000Z";

fn progress_query(progress: &StreamProgress, timestamp: &str) -> Vec<(&'static str, String)> {
    let seconds = |ms: u64| format!("{:.3}", ms as f64 / 1000.0);
    vec![
        ("trackId", progress.track_id.clone()),
        ("positionSec", seconds(progress.position_ms)),
        ("trackLengthSec", seconds(progress.length_ms)),
        ("finished", progress.finished.to_string()),
        ("timestamp", timestamp.to_owned()),
    ]
}

fn iso(time: chrono::DateTime<chrono::Utc>) -> String {
    time.to_rfc3339_opts(chrono::SecondsFormat::Millis, true)
}

fn queue_context(context: &PlayContext) -> Value {
    let mut value = json!({ "type": context.kind.as_str(), "description": context.description });
    if !context.id.is_empty() {
        value["id"] = json!(context.id);
    }
    value
}

fn play_event(play: &Play, play_id: &str, timestamp: &str) -> Value {
    let length = play.track.duration_ms as f64 / 1000.0;
    let played = f64::from(play.played_seconds);
    let mut event = json!({
        "timestamp": timestamp,
        "from": play.from,
        "playId": play_id,
        "trackId": play.track.id,
        "totalPlayedSeconds": played,
        "endPositionSeconds": played.min(length),
        "trackLengthSeconds": length,
        "fromCache": false,
        "changeReason": match play.end {
            PlayEnd::Finished => "finish",
            PlayEnd::Skipped => "skip",
        },
        "context": play.context.kind.as_str(),
    });
    let optional = [
        ("albumId", play.track.album_id.as_str()),
        ("playlistId", play.context.playlist_id().unwrap_or_default()),
        ("contextItem", play.context.id.as_str()),
        ("radioSessionId", play.wave.as_ref().map_or("", |wave| wave.session.as_str())),
        ("batchId", play.wave.as_ref().map_or("", |wave| wave.batch.as_str())),
    ];
    for (key, value) in optional.into_iter().filter(|(_, value)| !value.is_empty()) {
        event[key] = json!(value);
    }
    event
}

fn play_form(play: &Play, uid: u64, play_id: &str, now: chrono::DateTime<chrono::Utc>) -> Vec<(&'static str, String)> {
    let length = (play.track.duration_ms / 1000) as u32;
    let timestamp = iso(now);
    let mut form = vec![
        ("track-id", play.track.id.clone()),
        ("from", play.from.clone()),
        ("from-cache", "false".to_owned()),
        ("play-id", play_id.to_owned()),
        ("uid", uid.to_string()),
        ("timestamp", timestamp.clone()),
        ("client-now", timestamp),
        ("track-length-seconds", length.to_string()),
        ("total-played-seconds", play.played_seconds.to_string()),
        ("end-position-seconds", play.played_seconds.min(length).to_string()),
    ];
    if !play.track.album_id.is_empty() {
        form.push(("album-id", play.track.album_id.clone()));
    }
    if let Some(playlist) = play.context.playlist_id() {
        form.push(("playlist-id", playlist.to_owned()));
    }
    form
}

#[cfg(test)]
mod tests {
    use super::*;

    fn play(context: PlayContext, wave: Option<WaveRef>) -> Play {
        let track = Track { id: "42".into(), album_id: "7".into(), duration_ms: 185_500, ..Track::default() };
        Play { track, played_seconds: 200, from: "desktop".into(), context, end: PlayEnd::Skipped, wave }
    }

    #[test]
    fn reports_playlist_plays_with_their_context() {
        let key = PlaylistKey::new(5, 1003);
        let context = PlayContext::of_view(&View::Playlist(key), "Road trip");
        let event = play_event(&play(context, None), "p", "2023-11-14T22:13:20.000Z");
        assert_eq!(
            event,
            json!({
                "timestamp": "2023-11-14T22:13:20.000Z",
                "from": "desktop",
                "playId": "p",
                "trackId": "42",
                "albumId": "7",
                "playlistId": "5:1003",
                "context": "playlist",
                "contextItem": "5:1003",
                "totalPlayedSeconds": 200.0,
                "endPositionSeconds": 185.5,
                "trackLengthSeconds": 185.5,
                "fromCache": false,
                "changeReason": "skip",
            })
        );
    }

    #[test]
    fn reports_wave_plays_with_the_session() {
        let wave = WaveRef { session: "s".into(), batch: "b".into() };
        let event = play_event(&play(PlayContext::radio(&["user:onyourwave".into()]), Some(wave)), "p", "t");
        assert_eq!((&event["context"], &event["contextItem"]), (&json!("radio"), &json!("user:onyourwave")));
        assert_eq!((&event["radioSessionId"], &event["batchId"]), (&json!("s"), &json!("b")));
        assert!(event.get("playlistId").is_none());
    }

    #[test]
    fn saves_progress_in_seconds() {
        let progress =
            StreamProgress { track_id: "5".into(), position_ms: 61_250, length_ms: 3_600_000, finished: false };
        let query = progress_query(&progress, "now");
        assert_eq!(
            query,
            [
                ("trackId", "5".to_owned()),
                ("positionSec", "61.250".to_owned()),
                ("trackLengthSec", "3600.000".to_owned()),
                ("finished", "false".to_owned()),
                ("timestamp", "now".to_owned()),
            ]
        );
    }

    #[test]
    fn queues_carry_the_context_type_and_id() {
        assert_eq!(
            queue_context(&PlayContext::of_view(&View::Album("3".into()), "Abbey Road")),
            json!({ "type": "album", "id": "3", "description": "Abbey Road" })
        );
        assert_eq!(queue_context(&PlayContext::various("Likes")), json!({ "type": "various", "description": "Likes" }));
    }

    #[test]
    fn reports_plays_as_a_form() {
        let play = play(PlayContext::of_view(&View::Playlist(PlaylistKey::new(5, 1003)), ""), None);
        let now = chrono::DateTime::from_timestamp(1_700_000_000, 0).unwrap();
        let form = play_form(&play, 9, "p", now);
        let value = |key: &str| form.iter().find(|(name, _)| *name == key).map(|(_, value)| value.as_str());
        assert_eq!(value("track-id"), Some("42"));
        assert_eq!(value("album-id"), Some("7"));
        assert_eq!(value("uid"), Some("9"));
        assert_eq!(value("play-id"), Some("p"));
        assert_eq!(value("track-length-seconds"), Some("185"));
        assert_eq!(value("end-position-seconds"), Some("185"));
        assert_eq!(value("timestamp"), Some("2023-11-14T22:13:20.000Z"));
        assert_eq!(value("playlist-id"), Some("5:1003"));
    }
}
