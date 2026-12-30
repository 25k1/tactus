use super::*;

pub(crate) fn account(value: &Value) -> Account {
    let value = result(value);
    let account = value.at("account");
    let login = account.text("login").to_owned();
    let name = [account.text("displayName"), account.text("fullName"), &login]
        .into_iter()
        .find(|name| !name.is_empty())
        .unwrap_or_default()
        .to_owned();
    Account { id: account.id("uid"), login, name, has_plus: value.at("plus").flag("hasPlus") }
}

pub(crate) fn account_details(status: &Value, about: &Value, alerts: &Value) -> AccountDetails {
    let base = account(status);
    let (status, about) = (result(status), result(about));
    let renewing = status.at("subscription").list("autoRenewable");
    let active = renewing.iter().find(|subscription| !subscription.flag("finished"));
    let region =
        [about.text("geoRegionIso"), about.text("userSessionRegionIso")].into_iter().find(|code| !code.is_empty());
    AccountDetails {
        name: base.name,
        login: base.login,
        region: region.unwrap_or_default().to_owned(),
        plus: base.has_plus || about.flag("hasPlus"),
        subscription_until: active
            .map_or_default(|subscription| subscription.text("expires").get(..10).unwrap_or_default().to_owned()),
        renews: active.is_some(),
        child: about.flag("isChild"),
        available: about.get("serviceAvailable").and_then(Value::as_bool).unwrap_or(true),
        alerts: result(alerts).list("alerts").iter().filter_map(Value::as_str).map(str::to_owned).collect(),
    }
}

pub(crate) fn family_invite(value: &Value) -> FamilyInvite {
    let value = result(value);
    FamilyInvite { name: value.text("name").to_owned(), has_plus: value.flag("hasPlus") }
}

/// Slides keep their words in `text`, `title` and `subtitle` fields at any depth, and numbers in counters.
pub(crate) fn recap(value: &Value) -> Vec<String> {
    const WORDS: [&str; 3] = ["title", "text", "subtitle"];
    fn words(value: &Value, found: &mut Vec<String>) {
        match value {
            Value::Object(fields) => {
                if value.text("type") == "COUNTER"
                    && let Some(number) = fields.get("value").filter(|number| number.is_number())
                {
                    found.push(number.to_string());
                }
                for key in WORDS {
                    let text = value.text(key).replace('\u{a0}', " ");
                    if !text.trim().is_empty() {
                        found.push(text.trim().to_owned());
                    }
                }
                fields
                    .iter()
                    .filter(|(key, _)| !WORDS.contains(&key.as_str()))
                    .for_each(|(_, field)| words(field, found));
            }
            Value::Array(values) => values.iter().for_each(|value| words(value, found)),
            _ => {}
        }
    }
    result(value)
        .list("slides")
        .iter()
        .filter_map(|slide| {
            let mut found = Vec::new();
            words(slide.at("content"), &mut found);
            (!found.is_empty()).then(|| found.join(" "))
        })
        .collect()
}

pub(crate) fn promo_status(value: &Value) -> String {
    let value = result(value);
    let description = value.text("statusDesc");
    (if description.is_empty() { value.text("status") } else { description }).to_owned()
}

pub(crate) fn account_settings(value: &Value) -> AccountSettings {
    let value = result(value);
    AccountOption::ALL
        .into_iter()
        .filter_map(|option| {
            let setting = value.get(option.key())?;
            Some((option, setting.as_bool().unwrap_or_else(|| setting.as_str() == Some("PUBLIC"))))
        })
        .collect()
}

pub(crate) fn library_track_ids(value: &Value) -> Vec<String> {
    result(value).at("library").list("tracks").iter().map(|track| track.id("id")).filter(|id| !id.is_empty()).collect()
}

pub(crate) fn library_ids(value: &Value) -> Option<Library> {
    let result = result(value);
    let marked = |key: &str, mark: i64| -> HashSet<String> {
        result.at(key).as_object().map_or_default(|map| {
            map.iter().filter(|(_, value)| value.as_i64() == Some(mark)).map(|(id, _)| id.clone()).collect()
        })
    };
    result.at("defaultLibrary").as_object()?;
    let liked_playlists = marked("playlists", 1)
        .into_iter()
        .filter_map(|id| id.split_once(':').map(|(owner, kind)| PlaylistKey::new(owner, kind)))
        .collect();
    Some(Library {
        liked_tracks: marked("defaultLibrary", 1),
        disliked_tracks: marked("defaultLibrary", -1),
        liked_albums: marked("albums", 1),
        liked_artists: marked("artists", 1),
        disliked_artists: marked("artists", -1),
        liked_playlists,
        ..Library::default()
    })
}

pub(crate) fn collection(
    liked: Vec<Track>,
    albums: &Value,
    artists: &Value,
    playlists_value: &Value,
    disliked: Vec<Track>,
    disliked_artists: &Value,
) -> Page {
    let list = |value: &Value| result(value).as_array().cloned().unwrap_or_default();
    let (podcasts, albums): (Vec<Album>, Vec<Album>) = collect(&list(albums), album)
        .into_iter()
        .partition(|album| matches!(album.kind, AlbumKind::Podcast | AlbumKind::Audiobook));
    let mut sections = Vec::new();
    push(&mut sections, SectionKind::Tracks, "", liked.into_iter().map(Item::Track).collect());
    push(&mut sections, SectionKind::Albums, "", albums.into_iter().map(Item::Album).collect());
    push(&mut sections, SectionKind::Artists, "", items(&list(artists), artist, Item::Artist));
    push(&mut sections, SectionKind::Playlists, "", items(&list(playlists_value), playlist, Item::Playlist));
    push(&mut sections, SectionKind::Podcasts, "", podcasts.into_iter().map(Item::Album).collect());
    push(&mut sections, SectionKind::DislikedTracks, "", disliked.into_iter().map(Item::Track).collect());
    push(&mut sections, SectionKind::DislikedArtists, "", items(&list(disliked_artists), artist, Item::Artist));
    Page { sections, ..Page::default() }
}

pub(crate) fn pins(value: &Value) -> Vec<Item> {
    result(value)
        .list("pins")
        .iter()
        .filter_map(|pin| {
            let data = pin.at("data");
            match pin.text("type") {
                "album_item" => album(data).map(Item::Album),
                "artist_item" => artist(data).map(Item::Artist),
                "playlist_item" => playlist(data).map(Item::Playlist),
                "wave_item" => wave_station(data),
                _ => None,
            }
        })
        .collect()
}

pub(crate) fn presaves(value: &Value) -> Vec<Album> {
    collect(result(value).list("upcomingAlbums"), album)
}

pub(crate) fn liked_keys<T>(value: &Value, parse: fn(&Value) -> Option<T>) -> Vec<T> {
    collect(result(value).as_array().map_or_default(Vec::as_slice), parse)
}

pub(crate) fn device_code(value: &Value) -> crate::auth::DeviceCode {
    crate::auth::DeviceCode {
        device_code: value.text("device_code").to_owned(),
        user_code: value.text("user_code").to_owned(),
        verification_url: value.text("verification_url").to_owned(),
        expires_in: value.num("expires_in"),
        interval: value.num("interval"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_recap_slides_as_text() {
        let slides = serde_json::json!({ "result": { "slides": [
            { "content": { "type": "COMPOSITE_CONTENT_STORIES", "data": { "blocks": [
                { "type": "TEXT", "text": "This\u{a0}year you listened" },
                { "type": "COUNTER", "value": 15112 },
                { "type": "TEXT", "text": "minutes" }
            ] } } },
            { "content": { "type": "STATS_STORIES", "data": { "items": [{ "title": "Song", "subtitle": "Singer", "image": { "cover": "x" } }] } } },
            { "content": {} }
        ] } });
        assert_eq!(recap(&slides), ["This year you listened 15112 minutes", "Song Singer"]);
    }

    #[test]
    fn reads_account_details_and_family_invites() {
        let status = serde_json::json!({ "result": {
            "account": { "uid": 5, "login": "listener", "displayName": "Listener" },
            "plus": { "hasPlus": true },
            "subscription": { "autoRenewable": [
                { "expires": "2027-03-01T10:00:00+03:00", "finished": true },
                { "expires": "2027-02-01T10:00:00+03:00", "finished": false }
            ] }
        } });
        let about =
            serde_json::json!({ "result": { "geoRegionIso": "GE", "isChild": false, "serviceAvailable": true } });
        let alerts = serde_json::json!({ "result": { "alerts": ["no-payment-method"] } });
        let details = account_details(&status, &about, &alerts);
        assert_eq!((details.name.as_str(), details.region.as_str()), ("Listener", "GE"));
        assert_eq!((details.subscription_until.as_str(), details.renews), ("2027-02-01", true));
        assert!(details.plus && details.available && !details.child);
        assert_eq!(details.alerts, ["no-payment-method"]);
        let bare = account_details(&status, &Value::Null, &Value::Null);
        assert!(bare.available && bare.alerts.is_empty());
        let invite = family_invite(&serde_json::json!({ "result": { "name": "Parent", "hasPlus": true } }));
        assert_eq!(invite, FamilyInvite { name: "Parent".into(), has_plus: true });
    }

    #[test]
    fn parses_account() {
        let account = account(&fixture("account_status"));
        assert_eq!(account.id, "1000");
        assert_eq!(account.name, "Listener");
        assert!(account.has_plus);
    }

    #[test]
    fn parses_account_settings() {
        let settings = account_settings(&fixture("account_settings"));
        assert_eq!(settings.len(), AccountOption::ALL.len());
        assert!(settings.contains(&(AccountOption::PublicCollection, true)));
    }

    #[test]
    fn parses_pins() {
        let pins = pins(&fixture("pins"));
        assert_eq!(pins.len(), 3);
        assert!(matches!(&pins[0], Item::Album(album) if album.id == "39611356"));
        assert!(matches!(&pins[1], Item::Artist(artist) if artist.name == "Metallica"));
        assert!(matches!(&pins[2], Item::Playlist(playlist) if playlist.key == PlaylistKey::new(103372440, 2131)));
    }

    #[test]
    fn parses_collection() {
        let liked = library_track_ids(&fixture("likes_tracks"));
        assert_eq!(liked.len(), 2);
        let page = collection(
            Vec::new(),
            &fixture("likes_albums"),
            &fixture("likes_artists"),
            &fixture("likes_playlists"),
            Vec::new(),
            &Value::Null,
        );
        assert_eq!(kinds(&page), [SectionKind::Albums, SectionKind::Artists, SectionKind::Playlists]);
        assert_eq!(liked_keys(&fixture("likes_playlists"), liked_playlist_key).len(), 2);
    }

    #[test]
    fn reads_every_library_mark_from_one_response() {
        fn sorted(set: &HashSet<String>) -> Vec<&str> {
            let mut ids: Vec<&str> = set.iter().map(String::as_str).collect();
            ids.sort_unstable();
            ids
        }
        let library = library_ids(&fixture("library_ids")).unwrap();
        assert_eq!(sorted(&library.liked_tracks), ["101", "102"]);
        assert_eq!(sorted(&library.disliked_tracks), ["103"]);
        assert_eq!((sorted(&library.liked_artists), sorted(&library.disliked_artists)), (vec!["7"], vec!["8"]));
        assert_eq!(sorted(&library.liked_albums), ["70"]);
        assert_eq!(library.liked_playlists, HashSet::from([PlaylistKey::new(5, 1003)]));
        assert_eq!(library_ids(&serde_json::json!({ "result": {} })), None);
    }
}
