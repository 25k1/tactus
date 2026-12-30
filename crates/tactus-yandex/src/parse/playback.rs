use super::*;

pub(crate) fn track_info(value: &Value) -> Option<TrackInfo> {
    let value = result(value);
    let raw = value.at("track");
    let track = track(raw)?;
    let album = raw.at("/albums/0");
    let lyrics = raw.at("lyricsInfo");
    Some(TrackInfo {
        artists: raw
            .list("artists")
            .iter()
            .map(|artist| artist.text("name").to_owned())
            .filter(|name| !name.is_empty())
            .collect(),
        album_type: album.text("type").to_owned(),
        release_date: album.text("releaseDate").get(..10).unwrap_or_default().to_owned(),
        labels: album
            .list("labels")
            .iter()
            .map(|label| label.as_str().unwrap_or_else(|| label.text("name")).to_owned())
            .filter(|label| !label.is_empty())
            .collect(),
        lyrics: lyrics.flag("hasAvailableTextLyrics") || raw.flag("lyricsAvailable"),
        synced_lyrics: lyrics.flag("hasAvailableSyncLyrics"),
        credits: Vec::new(),
        disclaimer: String::new(),
        track,
    })
}

pub(crate) fn credits(value: &Value) -> Vec<(String, String)> {
    result(value)
        .list("credits")
        .iter()
        .map(|credit| (credit.text("title").to_owned(), credit.text("value").to_owned()))
        .filter(|(title, value)| !title.is_empty() && !value.is_empty())
        .collect()
}

pub(crate) fn disclaimer(value: &Value) -> String {
    let agent = result(value).at("foreignAgent");
    let parts = [agent.text("title"), agent.text("reason")];
    parts.into_iter().filter(|part| !part.is_empty()).collect::<Vec<_>>().join(". ")
}

pub(crate) fn lyrics(text: &str) -> Vec<LyricLine> {
    text.lines()
        .filter_map(|line| {
            let mut rest = line.trim();
            let mut time_ms = None;
            while let Some(stripped) = rest.strip_prefix('[') {
                let (stamp, tail) = stripped.split_once(']')?;
                time_ms = time_ms.or_else(|| timestamp(stamp));
                rest = tail.trim_start();
            }
            let text = rest.trim_end();
            (!text.is_empty()).then(|| LyricLine { time_ms, text: text.to_owned() })
        })
        .collect()
}

fn timestamp(stamp: &str) -> Option<u64> {
    let (minutes, seconds) = stamp.split_once(':')?;
    let minutes: u64 = minutes.trim().parse().ok()?;
    let seconds: f64 = seconds.trim().parse().ok().filter(|seconds: &f64| (0.0..60.0).contains(seconds))?;
    minutes.checked_mul(60_000)?.checked_add((seconds * 1000.0).round() as u64)
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct FileInfo {
    pub url: String,
    pub codec: String,
}

pub(crate) fn file_info(value: &Value) -> Option<FileInfo> {
    let info = result(value).at("downloadInfo");
    let url = Some(info.text("url")).filter(|url| !url.is_empty()).or_else(|| info.list("urls").first()?.as_str())?;
    Some(FileInfo { url: url.to_owned(), codec: info.text("codec").to_owned() })
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Variant {
    pub info_url: String,
    pub kilobits: u64,
}

pub(crate) fn best_mp3_variant(value: &Value) -> Option<Variant> {
    result(value)
        .as_array()?
        .iter()
        .filter(|variant| variant.text("codec") == "mp3" && !variant.flag("preview"))
        .max_by_key(|variant| variant.num("bitrateInKbps"))
        .map(|variant| Variant {
            info_url: variant.text("downloadInfoUrl").to_owned(),
            kilobits: variant.num("bitrateInKbps"),
        })
        .filter(|variant| !variant.info_url.is_empty())
}

pub(crate) fn is_stub(bytes: u64, kilobits: u64, duration_ms: u64) -> bool {
    let expected = kilobits * duration_ms / 8;
    expected > 0 && bytes > 0 && bytes < expected / 2
}

pub(crate) fn xml_text<'a>(xml: &'a str, tag: &str) -> Option<&'a str> {
    let (_, rest) = xml.split_once(&format!("<{tag}>"))?;
    let (text, _) = rest.split_once(&format!("</{tag}>"))?;
    Some(text.trim())
}

pub(crate) struct LyricsInfo {
    pub url: String,
    pub writers: Vec<String>,
}

pub(crate) fn lyrics_info(value: &Value) -> LyricsInfo {
    let value = result(value);
    LyricsInfo {
        url: value.text("downloadUrl").to_owned(),
        writers: value.list("writers").iter().filter_map(Value::as_str).map(str::to_owned).collect(),
    }
}

pub(crate) fn progress(value: &Value) -> ProgressSync {
    let result = result(value);
    let seconds = |stream: &Value, key: &str| (stream.at(key).as_f64().unwrap_or_default().max(0.0) * 1000.0) as u64;
    let streams = result
        .list("trackStreams")
        .iter()
        .map(|stream| StreamProgress {
            track_id: stream.id("trackId"),
            position_ms: seconds(stream, "positionSec"),
            length_ms: seconds(stream, "trackLengthSec"),
            finished: stream.flag("finished"),
        })
        .filter(|stream| !stream.track_id.is_empty())
        .collect();
    ProgressSync { stamp: result.text("lastSyncTimestamp").to_owned(), streams }
}

pub(crate) fn wave_batch(value: &Value, session: &str) -> WaveBatch {
    let value = result(value);
    let sequence: Vec<Value> = value.list("sequence").to_vec();
    WaveBatch {
        session: match value.text("radioSessionId") {
            "" => session.to_owned(),
            id => id.to_owned(),
        },
        batch: value.text("batchId").to_owned(),
        tracks: tracks(&sequence),
    }
}

pub(crate) fn queue_id(value: &Value) -> Option<String> {
    non_empty(result(value).at("/queues/0").id("id"))
}

pub(crate) fn remote_queue(id: String, value: &Value) -> RemoteQueue {
    let value = result(value);
    RemoteQueue {
        id,
        track_ids: value
            .list("tracks")
            .iter()
            .map(|track| match track.id("trackId") {
                id if id.is_empty() => track.id("id"),
                id => id,
            })
            .filter(|id| !id.is_empty())
            .collect(),
        index: value.num("currentIndex") as usize,
    }
}

pub(crate) fn wave_settings(value: &Value) -> WaveSettings {
    let value = result(value);
    let restrictions = value.at("settingRestrictions");
    WaveSettings {
        contexts: value.list("blocks").iter().flat_map(|block| collect(block.list("items"), station)).collect(),
        settings: ["diversity", "moodEnergy", "language"]
            .into_iter()
            .filter_map(|key| {
                let setting = restrictions.at(key);
                let options: Vec<WaveOption> = setting
                    .list("possibleValues")
                    .iter()
                    .filter_map(|option| {
                        let seed = option.text("serializedSeed");
                        (!seed.is_empty()).then(|| WaveOption {
                            name: option.text("name").to_owned(),
                            seed: seed.to_owned(),
                            any: option.flag("unspecified"),
                        })
                    })
                    .collect();
                (!options.is_empty()).then(|| WaveSetting {
                    key: key.to_owned(),
                    name: setting.text("name").to_owned(),
                    options,
                })
            })
            .collect(),
    }
}

pub(crate) fn last_wave(value: &Value) -> LastWave {
    let value = result(value);
    let mut seeds: Vec<String> = value.list("seeds").iter().filter_map(Value::as_str).map(str::to_owned).collect();
    if seeds.is_empty() && !value.text("stationId").is_empty() {
        seeds.push(value.text("stationId").to_owned());
    }
    LastWave { name: value.text("name").to_owned(), seeds }
}

pub(crate) fn generated_stream(station: &str, value: &Value) -> GeneratedStream {
    let value = result(value);
    let (data, stream) = (value.at("data"), value.at("stream"));
    let subtitle = [data.text("subtitle"), data.text("explanations")].into_iter().find(|text| !text.is_empty());
    GeneratedStream {
        station: station.to_owned(),
        id: stream.text("id").to_owned(),
        url: stream.text("url").to_owned(),
        title: data.text("title").to_owned(),
        subtitle: subtitle.unwrap_or_default().to_owned(),
    }
}

pub(crate) fn generated_station(stream: &GeneratedStream) -> Item {
    Item::Station(Station {
        seed: stream.station.clone(),
        name: stream.title.clone(),
        category: stream.subtitle.clone(),
        room: String::new(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn parses_track_info() {
        let info = track_info(&fixture("full_info")).unwrap();
        assert_eq!(info.track.id, "1710808");
        assert!(!info.artists.is_empty());
    }

    #[test]
    fn parses_lrc_lyrics() {
        let lines = lyrics("[00:01.00] Hello\n[00:02.50][00:03.00]World\n\nplain");
        assert_eq!(lines.len(), 3);
        assert_eq!(lines[0].time_ms, Some(1000));
        assert_eq!(lines[1], LyricLine { time_ms: Some(2500), text: "World".into() });
        assert_eq!(lines[2].time_ms, None);
        let lyrics = Lyrics { lines, writers: Vec::new() };
        assert_eq!(lyrics.line_at(0), None);
        assert_eq!(lyrics.line_at(2600), Some(1));
    }

    proptest::proptest! {
        #[test]
        fn lyrics_parsing_never_panics(text in "\\PC{0,300}") {
            let lines = lyrics(&text);
            proptest::prop_assert!(lines.iter().all(|line| !line.text.trim().is_empty()));
        }

        #[test]
        fn timestamps_stay_in_range(minutes: u64, seconds: f64) {
            let lines = lyrics(&format!("[{minutes}:{seconds}] line"));
            let time = lines.first().and_then(|line| line.time_ms);
            proptest::prop_assert!(time.is_none_or(|time| time / 60_000 == minutes && seconds.is_finite() && seconds >= 0.0));
        }
    }

    #[test]
    fn reads_file_info_url_or_first_mirror() {
        let direct = json!({ "result": { "downloadInfo": { "url": "https://a/1", "codec": "flac" } } });
        assert_eq!(file_info(&direct), Some(FileInfo { url: "https://a/1".into(), codec: "flac".into() }));
        let mirrors =
            json!({ "result": { "downloadInfo": { "urls": ["https://b/1", "https://c/1"], "codec": "mp3" } } });
        assert_eq!(file_info(&mirrors).unwrap().url, "https://b/1");
        assert_eq!(file_info(&json!({ "result": { "downloadInfo": {} } })), None);
    }

    #[test]
    fn picks_the_best_full_mp3_variant() {
        let variants = json!({ "result": [
            { "codec": "mp3", "bitrateInKbps": 320, "preview": true, "downloadInfoUrl": "preview" },
            { "codec": "mp3", "bitrateInKbps": 192, "downloadInfoUrl": "normal" },
            { "codec": "aac", "bitrateInKbps": 256, "downloadInfoUrl": "aac" },
        ] });
        assert_eq!(best_mp3_variant(&variants), Some(Variant { info_url: "normal".into(), kilobits: 192 }));
    }

    #[test]
    fn spots_files_far_shorter_than_the_track() {
        let full = 320 * 200_000 / 8;
        assert!(!is_stub(full, 320, 200_000));
        assert!(is_stub(full / 6, 320, 200_000));
        assert!(!is_stub(0, 320, 200_000));
        assert!(!is_stub(full / 6, 320, 0));
    }

    #[test]
    fn reads_xml_tags() {
        let xml = "<download-info><host>s1</host><path>/a/b</path><ts>0f</ts><s>x</s></download-info>";
        assert_eq!(xml_text(xml, "path"), Some("/a/b"));
        assert_eq!(xml_text(xml, "missing"), None);
    }

    #[test]
    fn parses_queues_and_waves() {
        let queues = serde_json::json!({"result": {"queues": [{"id": "q1"}]}});
        assert_eq!(queue_id(&queues).as_deref(), Some("q1"));
        let queue = remote_queue(
            "q1".into(),
            &serde_json::json!({"result": {"currentIndex": 1, "tracks": [{"trackId": "1", "albumId": "2"}, {"trackId": 3}]}}),
        );
        assert_eq!(queue.track_ids, ["1", "3"]);
        assert_eq!(queue.index, 1);
        let batch = wave_batch(
            &serde_json::json!({"result": {"batchId": "b", "sequence": [{"track": result(&fixture("tracks"))[0].clone()}]}}),
            "s",
        );
        assert_eq!((batch.session.as_str(), batch.batch.as_str(), batch.tracks.len()), ("s", "b", 1));
    }

    #[test]
    fn parses_wave_settings() {
        let settings = wave_settings(&fixture("wave_settings"));
        assert_eq!(settings.contexts.len(), 3);
        assert_eq!(settings.contexts[1].seed, "activity:wake-up");
        let keys: Vec<&str> = settings.settings.iter().map(|setting| setting.key.as_str()).collect();
        assert_eq!(keys, ["diversity", "moodEnergy", "language"]);
        let diversity = &settings.settings[0];
        assert_eq!(diversity.options[1].seed, "settingDiversity:discover");
        assert!(diversity.options.iter().any(|option| option.any && option.seed == "settingDiversity:default"));
    }

    #[test]
    fn parses_last_wave_and_generated_stream() {
        let last = last_wave(&fixture("wave_last"));
        assert_eq!(last.seeds, ["user:onyourwave"]);
        assert!(!last.name.is_empty());
        let stream = generated_stream("generative:focus", &fixture("generated_stream"));
        assert!(stream.url.ends_with(".m3u8") && !stream.id.is_empty());
        assert_eq!(stream.track().id, "generative:focus");
        assert!(is_generated(&stream.track().id) && !is_generated("123"));
    }

    #[test]
    fn reads_credits_and_disclaimers() {
        let credits = credits(
            &serde_json::json!({ "result": { "credits": [{ "title": "Lyrics by", "value": "Freddie Mercury" }, { "title": "", "value": "x" }] } }),
        );
        assert_eq!(credits, [("Lyrics by".to_owned(), "Freddie Mercury".to_owned())]);
        let agent =
            serde_json::json!({ "result": { "foreignAgent": { "title": "Foreign agent", "reason": "By decision" } } });
        assert_eq!(disclaimer(&agent), "Foreign agent. By decision");
        assert_eq!(disclaimer(&serde_json::json!({ "result": {} })), "");
    }

    #[test]
    fn parses_listening_progress() {
        let sync = progress(&fixture("streams_progress"));
        assert_eq!(sync.stamp, "2026-12-29T09:20:02.580Z");
        assert_eq!(
            sync.streams,
            [
                StreamProgress {
                    track_id: "94840041".into(),
                    position_ms: 125_534,
                    length_ms: 324_000,
                    finished: false
                },
                StreamProgress { track_id: "1710808".into(), position_ms: 0, length_ms: 211_500, finished: true },
            ]
        );
    }
}
