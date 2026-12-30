use super::*;
use std::hash::{BuildHasher, RandomState};
use std::time::Duration;

const UPLOAD_TIMEOUT: Duration = Duration::from_secs(400);

fn boundary() -> String {
    let random = RandomState::new();
    format!("tactus-{:016x}{:016x}", random.hash_one(1_u8), random.hash_one(2_u8))
}

fn content_type(name: &str) -> &'static str {
    let extension = name.rsplit_once('.').map_or_default(|(_, extension)| extension.to_ascii_lowercase());
    match extension.as_str() {
        "jpg" | "jpeg" => "image/jpeg",
        "png" => "image/png",
        "mp3" => "audio/mpeg",
        "flac" => "audio/flac",
        "m4a" | "mp4" | "aac" => "audio/mp4",
        "ogg" | "oga" | "opus" => "audio/ogg",
        "wav" => "audio/wav",
        _ => "application/octet-stream",
    }
}

fn multipart(boundary: &str, field: &str, name: &str, data: Vec<u8>) -> Vec<u8> {
    let escaped = name.replace('\n', "%0A").replace('\r', "%0D").replace('"', "%22");
    let head = format!(
        "--{boundary}\r\nContent-Disposition: form-data; name=\"{field}\"; filename=\"{escaped}\"\r\nContent-Type: {}\r\n\r\n",
        content_type(name)
    );
    let tail = format!("\r\n--{boundary}--\r\n");
    [head.into_bytes(), data, tail.into_bytes()].concat()
}

fn list_position(index: usize) -> String {
    (index + 1).to_string()
}

fn playlist_diff(edit: &PlaylistEdit) -> Option<Value> {
    let delete = |index: usize, track: &Track| json!({ "op": "delete", "from": index, "to": index + 1, "tracks": [track_ref(track)] });
    let insert = |at: usize, tracks: Vec<Value>| json!({ "op": "insert", "at": at, "tracks": tracks });
    Some(Value::Array(match edit {
        PlaylistEdit::Insert { at, tracks } => vec![insert(*at as usize, tracks.iter().map(track_ref).collect())],
        PlaylistEdit::Remove(removed) => {
            let mut removed: Vec<&(usize, Track)> = removed.iter().collect();
            removed.sort_by_key(|(index, _)| std::cmp::Reverse(*index));
            removed.into_iter().map(|(index, track)| delete(*index, track)).collect()
        }
        PlaylistEdit::Restore(restored) => {
            let mut restored: Vec<&(usize, Track)> = restored.iter().collect();
            restored.sort_by_key(|(index, _)| *index);
            restored.into_iter().map(|(index, track)| insert(*index, vec![track_ref(track)])).collect()
        }
        PlaylistEdit::Move { from, to, track } => vec![delete(*from, track), insert(*to, vec![track_ref(track)])],
        _ => return None,
    }))
}

impl YandexService {
    async fn playlist_revision(&self, path: &str) -> Result<u64> {
        let value = self.get(path, &[]).await?;
        Ok(parse::result(&value).num("revision"))
    }
}

impl YandexService {
    pub(super) async fn presaves(&self) -> Result<Vec<Album>> {
        let uid = self.uid().await?;
        let query = [("includeReleased", "false"), ("includeUpcoming", "true")];
        Ok(parse::presaves(&self.get(&format!("users/{uid}/presaves"), &query).await?))
    }
}

impl LibraryService for YandexService {
    fn library(&self) -> Result<Library> {
        tactus_net::block_on(async {
            let base = format!("users/{}", self.uid().await?);
            let (ids, disliked_artists, pins, presaves, waves) = tokio::join!(
                self.get("library/all-ids", &[]),
                self.get(&format!("{base}/dislikes/artists"), &[]),
                self.get("pins", &[]),
                self.presaves(),
                self.get("collection/v1/waves", &[("filter", "liked")]),
            );
            let liked_waves: std::collections::HashSet<String> = waves
                .as_ref()
                .map_or_default(parse::liked_waves)
                .into_iter()
                .filter_map(|item| match item {
                    Item::Station(station) => Some(station.seed),
                    _ => None,
                })
                .collect();
            if let Some(library) = ids.ok().as_ref().and_then(parse::library_ids) {
                let disliked = disliked_artists.as_ref().map_or_default(|value| {
                    parse::liked_keys(value, |value| parse::artist(value).map(|artist| artist.id))
                });
                return Ok(Library {
                    disliked_artists: library.disliked_artists.into_iter().chain(disliked).collect(),
                    pinned: parse::pins(&pins.unwrap_or_default()),
                    presaved: presaves.unwrap_or_default().into_iter().map(|album| album.id).collect(),
                    liked_waves,
                    ..library
                });
            }
            let (liked, disliked, albums, artists, playlists, disliked_artists, pins, presaves) = tokio::join!(
                self.get(&format!("{base}/likes/tracks"), &[]),
                self.get(&format!("{base}/dislikes/tracks"), &[]),
                self.get(&format!("{base}/likes/albums"), &[]),
                self.get(&format!("{base}/likes/artists"), &[("with-timestamps", "false")]),
                self.get(&format!("{base}/likes/playlists"), &[]),
                self.get(&format!("{base}/dislikes/artists"), &[]),
                self.get("pins", &[]),
                self.presaves(),
            );
            let ids = |value: Result<Value>, parse: fn(&Value) -> Option<String>| {
                parse::liked_keys(&value.unwrap_or_default(), parse).into_iter().collect()
            };
            Ok::<_, Error>(Library {
                liked_tracks: parse::library_track_ids(&liked?).into_iter().collect(),
                disliked_tracks: parse::library_track_ids(&disliked.unwrap_or_default()).into_iter().collect(),
                liked_albums: ids(albums, |value| parse::album(value).map(|album| album.id)),
                liked_artists: ids(artists, |value| parse::artist(value).map(|artist| artist.id)),
                disliked_artists: ids(disliked_artists, |value| parse::artist(value).map(|artist| artist.id)),
                liked_playlists: parse::liked_keys(&playlists.unwrap_or_default(), parse::liked_playlist_key)
                    .into_iter()
                    .collect(),
                pinned: parse::pins(&pins.unwrap_or_default()),
                presaved: presaves.unwrap_or_default().into_iter().map(|album| album.id).collect(),
                liked_waves,
            })
        })
    }

    fn set_pin(&self, target: &Target, on: bool) -> Result<()> {
        let (kind, body) = match target {
            Target::Album(id) => ("album", json!({ "id": id })),
            Target::Artist(id) => ("artist", json!({ "id": id })),
            Target::Playlist(key) => {
                let (owner, kind) = numeric_key(key)?;
                ("playlist", json!({ "uid": owner, "kind": kind }))
            }
            Target::Wave(seeds) => ("wave", json!({ "seeds": seeds })),
            Target::Track(_) => return Err(Error::Unsupported),
        };
        let method = if on { Method::PUT } else { Method::DELETE };
        tactus_net::block_on(self.send_json(method, &format!("pin/{kind}"), &body))?;
        Ok(())
    }

    fn upload(&self, playlist: &PlaylistKey, name: &str, data: Vec<u8>) -> Result<()> {
        tactus_net::block_on(async {
            let (owner, playlist) = (self.uid().await?.to_string(), playlist.qualified());
            let query = [
                ("uid", owner.as_str()),
                ("playlist-id", playlist.as_str()),
                ("path", name),
                ("visibility", "private"),
            ];
            let slot = send(self.http.post(url("loader/upload-url")).query(&query)).await?;
            let target = slot.text("post-target");
            if target.is_empty() {
                return Err(Error::Api("no upload target".into()));
            }
            let boundary = boundary();
            tactus_net::client_for(self.proxy.as_ref())
                .post(target)
                .timeout(UPLOAD_TIMEOUT)
                .header(CONTENT_TYPE, format!("multipart/form-data; boundary={boundary}"))
                .body(multipart(&boundary, "file", name, data))
                .send()
                .await?
                .error_for_status()?;
            Ok(())
        })
    }

    fn playlists(&self) -> Result<Vec<Playlist>> {
        tactus_net::block_on(async {
            let uid = self.uid().await?;
            Ok(parse::playlists(&self.get(&format!("users/{uid}/playlists/list"), &[]).await?))
        })
    }

    fn set_relation(&self, target: &Target, relation: Relation, on: bool) -> Result<()> {
        let (kind, id) = match (target, relation) {
            (Target::Track(track), _) => ("track", track.id.clone()),
            (Target::Artist(id), _) => ("artist", id.clone()),
            (Target::Album(id), Relation::Like) => ("album", id.clone()),
            (Target::Playlist(key), Relation::Like) => {
                let (owner, kind) = numeric_key(key)?;
                ("playlist", format!("{owner}:{kind}"))
            }
            (Target::Wave(seeds), Relation::Like) => {
                let path = format!("collection/v1/waves/{}", if on { "like" } else { "unlike" });
                let seeds: Vec<&str> = seeds.split(',').filter(|seed| !seed.is_empty()).collect();
                tactus_net::block_on(self.post_json(&path, &json!({ "waves": [{ "seeds": seeds }] })))?;
                return Ok(());
            }
            (Target::Album(_) | Target::Playlist(_) | Target::Wave(_), Relation::Dislike) => {
                return Err(Error::Unsupported);
            }
        };
        let list = match relation {
            Relation::Like => "likes",
            Relation::Dislike => "dislikes",
        };
        let action = if on { "add-multiple" } else { "remove" };
        let field = format!("{kind}-ids");
        tactus_net::block_on(async {
            let path = format!("users/{}/{list}/{kind}s/{action}", self.uid().await?);
            self.post(&path, &[(field.as_str(), id.as_str())]).await
        })?;
        Ok(())
    }

    fn set_presave(&self, album_id: &str, on: bool) -> Result<()> {
        let mut form = vec![("albumId", album_id)];
        if on {
            form.push(("likeAfterRelease", "true"));
        }
        tactus_net::block_on(async {
            let path = format!("users/{}/presaves/{}", self.uid().await?, if on { "add" } else { "remove" });
            self.post(&path, &form).await
        })?;
        Ok(())
    }

    fn join_collective(&self, owner: &str, token: &str) -> Result<()> {
        let path = format!("playlists/collective/join?uid={owner}&token={}", encode_component(token));
        tactus_net::block_on(self.post(&path, &[]))?;
        Ok(())
    }

    fn create_playlist(&self, title: &str, public: bool) -> Result<Playlist> {
        let visibility = if public { "public" } else { "private" };
        let value = tactus_net::block_on(async {
            let path = format!("users/{}/playlists/create", self.uid().await?);
            self.post(&path, &[("title", title), ("visibility", visibility)]).await
        })?;
        parse::playlist(parse::result(&value)).ok_or_else(|| Error::Api("the playlist was not created".into()))
    }

    fn change_upload(&self, id: &str, artist: &str, title: &str) -> Result<()> {
        let body = json!({ "artist": artist, "title": title });
        tactus_net::block_on(self.post_json(&format!("ugc/tracks/{id}/change"), &body))?;
        Ok(())
    }

    fn edit_playlist(&self, playlist: &PlaylistKey, edit: &PlaylistEdit) -> Result<()> {
        tactus_net::block_on(async {
            let owner = if playlist.owner.is_empty() { self.uid().await?.to_string() } else { playlist.owner.clone() };
            let path = format!("users/{owner}/playlists/{}", playlist.id);
            match edit {
                PlaylistEdit::Rename(title) => self.post(&format!("{path}/name"), &[("value", title.as_str())]).await?,
                PlaylistEdit::Visibility(public) => {
                    let value = if *public { "public" } else { "private" };
                    self.post(&format!("{path}/visibility"), &[("value", value)]).await?
                }
                PlaylistEdit::Description(text) => {
                    self.post(&format!("{path}/description"), &[("value", text.as_str())]).await?
                }
                PlaylistEdit::Delete => self.post(&format!("{path}/delete"), &[]).await?,
                PlaylistEdit::SetCover { name, data } => {
                    let boundary = boundary();
                    let body = multipart(&boundary, "image", name, data.clone());
                    let request = self
                        .http
                        .post(url(&format!("{path}/cover/upload")))
                        .timeout(UPLOAD_TIMEOUT)
                        .header(CONTENT_TYPE, format!("multipart/form-data; boundary={boundary}"))
                        .body(body);
                    send(request).await?
                }
                PlaylistEdit::ClearCover => self.post(&format!("{path}/cover/clear"), &[]).await?,
                PlaylistEdit::Reposition { from, to } => {
                    let (from, to) = (list_position(*from), list_position(*to));
                    send(self.http.post(url(&format!("{path}/change-position"))).query(&[("from", from), ("to", to)]))
                        .await?
                }
                PlaylistEdit::Insert { .. }
                | PlaylistEdit::Remove(_)
                | PlaylistEdit::Restore(_)
                | PlaylistEdit::Move { .. } => {
                    let diff = playlist_diff(edit).ok_or(Error::Unsupported)?;
                    let (diff, revision) = (diff.to_string(), self.playlist_revision(&path).await?.to_string());
                    self.post(
                        &format!("{path}/change-relative"),
                        &[("diff", diff.as_str()), ("revision", revision.as_str())],
                    )
                    .await?
                }
            };
            Ok::<_, Error>(())
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tactus_api::fake::track;

    #[test]
    fn builds_playlist_diffs() {
        let moved = playlist_diff(&PlaylistEdit::Move { from: 4, to: 1, track: track("7") }).unwrap();
        assert_eq!(moved[0]["op"], "delete");
        assert_eq!((moved[0]["from"].as_u64(), moved[0]["to"].as_u64()), (Some(4), Some(5)));
        assert_eq!((moved[1]["op"].as_str(), moved[1]["at"].as_u64()), (Some("insert"), Some(1)));
        assert_eq!(moved[1]["tracks"][0]["id"], "7");
        let inserted = playlist_diff(&PlaylistEdit::Insert { at: 3, tracks: vec![track("1"), track("2")] }).unwrap();
        assert_eq!(inserted[0]["tracks"].as_array().unwrap().len(), 2);
        let removed = playlist_diff(&PlaylistEdit::Remove(vec![(1, track("a")), (5, track("b"))])).unwrap();
        assert_eq!((removed[0]["from"].as_u64(), removed[1]["from"].as_u64()), (Some(5), Some(1)));
        let restored = playlist_diff(&PlaylistEdit::Restore(vec![(5, track("b")), (1, track("a"))])).unwrap();
        assert_eq!((restored[0]["at"].as_u64(), restored[1]["at"].as_u64()), (Some(1), Some(5)));
        assert!(playlist_diff(&PlaylistEdit::Delete).is_none());
    }

    #[test]
    fn upload_form_escapes_the_name_and_guesses_the_type() {
        let body = String::from_utf8(multipart("b", "file", "a\"b.FLAC", b"FLAC".to_vec())).unwrap();
        assert!(body.starts_with("--b\r\nContent-Disposition: form-data; name=\"file\"; filename=\"a%22b.FLAC\""));
        assert!(body.ends_with("Content-Type: audio/flac\r\n\r\nFLAC\r\n--b--\r\n"));
        assert_eq!(content_type("song.mp3"), "audio/mpeg");
        assert_eq!(content_type("noextension"), "application/octet-stream");
    }

    #[test]
    fn upload_boundaries_differ() {
        assert_ne!(boundary(), boundary());
    }

    #[test]
    fn covers_go_up_as_images_and_list_positions_skip_liked() {
        let body = String::from_utf8(multipart("b", "image", "cover.PNG", b"PNG".to_vec())).unwrap();
        assert!(body.contains("name=\"image\"; filename=\"cover.PNG\"\r\nContent-Type: image/png"));
        assert_eq!((list_position(0), list_position(4)), ("1".to_owned(), "5".to_owned()));
        assert_eq!(playlist_diff(&PlaylistEdit::ClearCover), None);
    }
}
