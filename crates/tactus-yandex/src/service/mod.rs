use crate::parse::{self, Json};
use crate::sign;
use reqwest::header::{AUTHORIZATION, CONTENT_TYPE, HeaderMap, HeaderValue};
use reqwest::{Method, RequestBuilder};
use serde_json::{Value, json};
use std::future::Future;
use tactus_api::error::{Error, Result};
use tactus_api::model::*;
use tactus_api::proxy::encode_component;
use tactus_api::sync::Guard;
use tactus_api::*;
mod account;
mod catalog;
mod library;
#[cfg(test)]
mod live;
mod playback;

const API_URL: &str = "https://api.music.yandex.net";
const CLIENT: &str = "YandexMusicAndroid/24023621";
/// Recap answers older clients with a single "update the app" slide.
const RECAP_CLIENT: &str = "WindowsPhone/3.20";
const WAVE_FROM: &str = "radio-mobile-user-onyourwave";
const TRACK_CHUNK: usize = 200;

pub struct YandexService {
    http: reqwest::Client,
    uid: std::sync::Mutex<Option<u64>>,
    proxy: Option<proxy::Proxy>,
}

fn numeric_key(key: &PlaylistKey) -> Result<(u64, u32)> {
    let invalid = || Error::NotFound(format!("playlist {}", key.qualified()));
    Ok((key.owner.parse().map_err(|_| invalid())?, key.id.parse().map_err(|_| invalid())?))
}

fn decode(body: &[u8]) -> Result<Value> {
    if body.iter().all(u8::is_ascii_whitespace) {
        return Ok(Value::Null);
    }
    Ok(serde_json::from_slice(body)?)
}

async fn send(request: RequestBuilder) -> Result<Value> {
    let response = request.send().await?;
    let status = response.status();
    let body = response.bytes().await?;
    let value = decode(&body);
    if status.is_success() {
        return value;
    }
    let value = value.unwrap_or_default();
    let error = value.at("error");
    let message = [error.text("message"), error.text("name"), value.text("error")]
        .into_iter()
        .find(|text| !text.is_empty())
        .map_or_else(|| status.to_string(), str::to_owned);
    Err(Error::Status { status: status.as_u16(), message })
}

fn url(path: &str) -> String {
    format!("{API_URL}/{path}")
}

fn track_ref(track: &Track) -> Value {
    json!({ "id": track.id, "albumId": track.album_id })
}

impl YandexService {
    pub fn new(token: &str, proxy: Option<&proxy::Proxy>) -> Result<Self> {
        let mut headers = HeaderMap::new();
        headers.insert("X-Yandex-Music-Client", HeaderValue::from_static(CLIENT));
        headers.insert(
            "X-Yandex-Music-Device",
            HeaderValue::from_str(&sign::device(token)).map_err(|error| Error::Api(error.to_string()))?,
        );
        if !token.is_empty() {
            headers.insert(
                AUTHORIZATION,
                HeaderValue::from_str(&format!("OAuth {token}")).map_err(|error| Error::Api(error.to_string()))?,
            );
        }
        let http = tactus_net::builder(headers, proxy).build()?;
        Ok(Self { http, uid: std::sync::Mutex::default(), proxy: proxy.cloned() })
    }

    fn cached_uid(&self) -> Option<u64> {
        *self.uid.guard()
    }

    fn remember_account(&self, account: &Account) {
        *self.uid.guard() = account.id.parse().ok();
    }

    async fn fetch_account(&self) -> Result<Account> {
        let account = parse::account(&self.get("account/status", &[]).await?);
        self.remember_account(&account);
        Ok(account)
    }

    async fn uid(&self) -> Result<u64> {
        match self.cached_uid() {
            Some(uid) => Ok(uid),
            None => self.fetch_account().await?.id.parse().map_err(|_| Error::SignedOut),
        }
    }

    fn get(&self, path: &str, query: &[(&str, &str)]) -> impl Future<Output = Result<Value>> + use<> {
        send(self.http.get(url(path)).query(query))
    }

    fn post(&self, path: &str, form: &[(&str, &str)]) -> impl Future<Output = Result<Value>> + use<> {
        send(self.http.post(url(path)).form(form))
    }

    fn put(&self, path: &str) -> impl Future<Output = Result<Value>> + use<> {
        send(self.http.put(url(path)))
    }

    fn post_json(&self, path: &str, body: &Value) -> impl Future<Output = Result<Value>> + use<> {
        self.send_json(Method::POST, path, body)
    }

    fn send_json(&self, method: Method, path: &str, body: &Value) -> impl Future<Output = Result<Value>> + use<> {
        send(self.http.request(method, url(path)).json(body))
    }

    async fn fetch_tracks(&self, ids: &[String]) -> Result<Vec<Track>> {
        let mut tracks = Vec::with_capacity(ids.len());
        for chunk in ids.chunks(TRACK_CHUNK) {
            let ids = chunk.join(",");
            let value = self.post("tracks", &[("track-ids", ids.as_str()), ("with-positions", "false")]).await?;
            tracks.extend(parse::tracks(parse::result(&value).as_array().map_or_default(Vec::as_slice)));
        }
        Ok(tracks)
    }

    async fn file_info(&self, id: &str, quality: Quality) -> Result<parse::FileInfo> {
        let (quality, codecs): (&str, &[&str]) = match quality {
            Quality::Lossless => ("lossless", &["flac", "flac-mp4", "mp3"]),
            Quality::High => ("hq", &["mp3"]),
            Quality::Normal => ("nq", &["mp3"]),
        };
        let timestamp = chrono::Utc::now().timestamp();
        let sign = sign::file_info(timestamp, id, quality, codecs, "raw");
        let (timestamp, codecs) = (timestamp.to_string(), codecs.join(","));
        let query = [
            ("ts", timestamp.as_str()),
            ("trackId", id),
            ("quality", quality),
            ("codecs", codecs.as_str()),
            ("transports", "raw"),
            ("sign", sign.as_str()),
        ];
        let request =
            self.http.get(url("get-file-info")).query(&query).header("X-Yandex-Music-Client", sign::DESKTOP_CLIENT);
        parse::file_info(&send(request).await?).ok_or_else(|| Error::NotFound(id.to_owned()))
    }

    async fn download_info_link(&self, id: &str) -> Result<String> {
        let variants = self.get(&format!("tracks/{id}/download-info"), &[]).await?;
        let variant = parse::best_mp3_variant(&variants).ok_or_else(|| Error::NotFound(id.to_owned()))?;
        let xml = self.http.get(&variant.info_url).send().await?.error_for_status()?.text().await?;
        let field =
            |tag: &str| parse::xml_text(&xml, tag).ok_or_else(|| Error::Api(format!("download-info: no {tag}")));
        let link = sign::direct_link(field("host")?, field("path")?, field("ts")?, field("s")?);
        let duration = self.fetch_tracks(&[id.to_owned()]).await?.first().map_or(0, |track| track.duration_ms);
        let size = self.http.head(&link).send().await?.content_length().unwrap_or_default();
        if parse::is_stub(size, variant.kilobits, duration) {
            return Err(Error::Api(format!("download-info returned a {size}-byte stub for track {id}")));
        }
        Ok(link)
    }

    async fn lyrics_text(&self, id: &str, format: &str) -> Result<Option<Lyrics>> {
        let timestamp = chrono::Utc::now().timestamp();
        let sign = sign::track(timestamp, id);
        let timestamp = timestamp.to_string();
        let query = [("format", format), ("timeStamp", timestamp.as_str()), ("sign", sign.as_str())];
        let info = parse::lyrics_info(&self.get(&format!("tracks/{id}/lyrics"), &query).await?);
        if info.url.is_empty() {
            return Ok(None);
        }
        let text = tactus_net::client().get(&info.url).send().await?.error_for_status()?.text().await?;
        let lines = parse::lyrics(&text);
        Ok((!lines.is_empty()).then_some(Lyrics { lines, writers: info.writers }))
    }

    async fn fetch_albums(&self, ids: &[String]) -> Result<Vec<Item>> {
        if ids.is_empty() {
            return Ok(Vec::new());
        }
        let ids = ids.join(",");
        Ok(parse::albums(&self.post("albums", &[("album-ids", ids.as_str())]).await?))
    }

    fn genre_list(&self, id: &str, kind: SectionKind, page: u32) -> impl Future<Output = Result<Value>> + use<> {
        let (tail, period) = if kind == SectionKind::Artists { ("artists", Some("week")) } else { ("playlists", None) };
        let mut query =
            vec![("offset", (page as usize * parse::LIST_PAGE).to_string()), ("limit", parse::LIST_PAGE.to_string())];
        query.extend(period.map(|period| ("period", period.to_owned())));
        send(self.http.get(url(&format!("metatags/{id}/{tail}"))).query(&query))
    }

    async fn fetch_playlists(&self, keys: &[PlaylistKey]) -> Result<Vec<Playlist>> {
        if keys.is_empty() {
            return Ok(Vec::new());
        }
        let ids: Vec<String> = keys.iter().map(PlaylistKey::qualified).collect();
        let ids = ids.join(",");
        Ok(parse::playlists(&self.post("playlists/list", &[("playlist-ids", ids.as_str())]).await?))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_bodies_decode_to_null_and_garbage_fails() {
        assert_eq!(decode(b"").unwrap(), Value::Null);
        assert_eq!(decode(b" \r\n").unwrap(), Value::Null);
        assert_eq!(decode(br#"{"result":"ok"}"#).unwrap()["result"], "ok");
        assert!(matches!(decode(b"<html>busy</html>"), Err(Error::Json(_))));
    }
}
