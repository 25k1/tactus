use super::*;

pub(crate) const ARTIST_PAGE: u32 = 100;

pub(crate) fn artist_more(value: &Value, kind: SectionKind) -> Paged {
    let value = result(value);
    let items = match kind {
        SectionKind::Albums | SectionKind::Discography | SectionKind::AppearsOn => {
            items(value.list("albums"), album, Item::Album)
        }
        _ => track_items(value.list("tracks")),
    };
    let pager = value.at("pager");
    let next = next_page(pager.num("page") as u32, pager.num("perPage"), pager.num("total"), items.len());
    Paged { items, next }
}

pub(crate) fn playlist_search(value: &Value) -> (Vec<String>, Vec<String>) {
    let ids = |key: &str| {
        result(value)
            .list(key)
            .iter()
            .filter_map(Value::as_str)
            .filter(|id| !id.is_empty())
            .map(str::to_owned)
            .collect()
    };
    (ids("playlistTrackIds"), ids("suggestedTrackIds"))
}

pub(crate) fn album_page(value: &Value) -> Page {
    let value = result(value);
    let subject = album(value);
    let volumes: Vec<Value> =
        value.list("volumes").iter().flat_map(|volume| volume.as_array().cloned().unwrap_or_default()).collect();
    let kind = match subject.as_ref().map(|album| album.kind) {
        Some(AlbumKind::Podcast | AlbumKind::Audiobook) => SectionKind::Episodes,
        _ => SectionKind::Tracks,
    };
    let mut sections = Vec::new();
    push(&mut sections, kind, "", track_items(&volumes));
    push(&mut sections, SectionKind::Editions, "", items(value.list("duplicates"), album, Item::Album));
    Page {
        title: value.text("title").to_owned(),
        description: [value.text("description"), value.text("shortDescription")]
            .into_iter()
            .find(|text| !text.is_empty())
            .unwrap_or_default()
            .to_owned(),
        subject: subject.map(Item::Album),
        sections,
    }
}

#[derive(Default)]
pub(crate) struct ArtistData {
    pub brief: Value,
    pub tracks: Option<Value>,
    pub albums: Option<Value>,
    pub discography: Option<Value>,
    pub also: Option<Value>,
    pub similar: Option<Value>,
    pub links: Option<Value>,
    pub about: Option<Value>,
    pub concerts: Option<Value>,
}

pub(crate) fn artist_page(data: &ArtistData) -> Page {
    let brief = result(&data.brief);
    let artist_value = brief.at("artist");
    let paged = |value: &Option<Value>, kind: SectionKind, fallback: Vec<Item>| {
        value
            .as_ref()
            .map(|value| artist_more(value, kind))
            .filter(|paged| !paged.items.is_empty())
            .unwrap_or(Paged { items: fallback, next: None })
    };
    let tracks = paged(&data.tracks, SectionKind::Tracks, track_items(brief.list("popularTracks")));
    let albums = paged(&data.albums, SectionKind::Albums, items(brief.list("albums"), album, Item::Album));
    let discography = paged(&data.discography, SectionKind::Discography, Vec::new());
    let also = paged(&data.also, SectionKind::AppearsOn, items(brief.list("alsoAlbums"), album, Item::Album));
    let similar = data.similar.as_ref().map(|value| items(result(value).list("similarArtists"), artist, Item::Artist));
    let similar = similar.filter(|items| !items.is_empty());
    let links = data.links.as_ref().map(|value| items(result(value).list("links"), social_link, Item::Link));
    let links = links.filter(|items| !items.is_empty());
    let about = data.about.as_ref().map(|value| result(value).text("description")).filter(|text| !text.is_empty());
    let concerts = data.concerts.as_ref().map_or_default(|value| concerts(result(value).list("concerts")));
    let mut sections = Vec::new();
    push(
        &mut sections,
        SectionKind::Upcoming,
        "",
        album(brief.at("upcomingAlbum")).map(Item::Album).into_iter().collect(),
    );
    push_paged(&mut sections, SectionKind::Tracks, "", tracks.items, tracks.next);
    push_paged(&mut sections, SectionKind::Discography, "", discography.items, discography.next);
    push_paged(&mut sections, SectionKind::Albums, "", albums.items, albums.next);
    push_paged(&mut sections, SectionKind::AppearsOn, "", also.items, also.next);
    push(&mut sections, SectionKind::Concerts, "", concerts);
    push(
        &mut sections,
        SectionKind::SimilarArtists,
        "",
        similar.unwrap_or_else(|| items(brief.list("similarArtists"), artist, Item::Artist)),
    );
    push(&mut sections, SectionKind::Playlists, "", items(brief.list("playlists"), playlist, Item::Playlist));
    push(
        &mut sections,
        SectionKind::Links,
        "",
        links.unwrap_or_else(|| items(artist_value.list("links"), link, Item::Link)),
    );
    Page {
        title: artist_value.text("name").to_owned(),
        description: about.unwrap_or_else(|| artist_value.at("description").text("text")).to_owned(),
        subject: artist(artist_value)
            .map(|artist| Artist { listeners: brief.at("stats").num("lastMonthListeners"), ..artist })
            .map(Item::Artist),
        sections,
    }
}

pub(crate) fn playlist_page(value: &Value, suggestions: Option<&Value>) -> Page {
    let value = result(value);
    let mut sections = Vec::new();
    push(&mut sections, SectionKind::Tracks, "", track_items(value.list("tracks")));
    if let Some(suggestions) = suggestions {
        push(&mut sections, SectionKind::Suggestions, "", track_items(result(suggestions).list("tracks")));
    }
    Page {
        title: value.text("title").to_owned(),
        description: value.text("description").to_owned(),
        subject: playlist(value).map(Item::Playlist),
        sections,
    }
}

pub(crate) fn playlists(value: &Value) -> Vec<Playlist> {
    collect(result(value).as_array().map_or_default(Vec::as_slice), playlist)
}

pub(crate) fn tag_ids(value: &Value) -> (String, Vec<PlaylistKey>) {
    let value = result(value);
    (value.at("tag").text("name").to_owned(), collect(value.list("ids"), playlist_key))
}

fn link(value: &Value) -> Option<Link> {
    let url = value.text("href");
    (!url.is_empty()).then(|| Link {
        title: match value.text("title") {
            "" => url.to_owned(),
            title => title.to_owned(),
        },
        url: url.to_owned(),
    })
}

fn social_link(value: &Value) -> Option<Link> {
    let url = value.text("url");
    let title = match (value.text("title"), value.text("subtitle")) {
        ("", "") => url.to_owned(),
        (title, "") | ("", title) => title.to_owned(),
        (title, subtitle) => format!("{title}: {subtitle}"),
    };
    (!url.is_empty()).then(|| Link { title, url: url.to_owned() })
}

pub(crate) fn concert(value: &Value) -> Option<Concert> {
    let data = value.unwrap("data");
    let value = data.unwrap("concert");
    let id = value.text("id");
    if id.is_empty() {
        return None;
    }
    let price = Some(value.at("minPrice")).filter(|price| price.is_object()).unwrap_or_else(|| data.at("minPrice"));
    let price = match (price.num("value"), price.text("currencySymbol")) {
        (0, _) => String::new(),
        (amount, "") => format!("{amount} {}", price.text("currency")),
        (amount, symbol) => format!("{amount} {symbol}"),
    };
    let url = match value.text("afishaUrl") {
        "" => format!("https://music.yandex.ru/concert/{id}"),
        url => url.to_owned(),
    };
    Some(Concert {
        id: id.to_owned(),
        title: value.text("concertTitle").to_owned(),
        city: value.text("city").to_owned(),
        place: value.text("place").to_owned(),
        date: value.text("datetime").get(..16).unwrap_or_default().replace('T', " "),
        price,
        url,
    })
}

pub(crate) fn concerts(values: &[Value]) -> Vec<Item> {
    items(values, concert, Item::Concert)
}

fn versions(value: &Value) -> Vec<Value> {
    match value {
        Value::Array(tracks) => tracks.clone(),
        Value::Object(groups) => groups.values().filter_map(Value::as_array).flatten().cloned().collect(),
        _ => Vec::new(),
    }
}

pub(crate) fn track_page(full: &Value, similar: Option<&Value>) -> Page {
    let full = result(full);
    let subject = track(full.at("track"));
    let similar = similar
        .map(|value| track_items(result(value).list("similarTracks")))
        .filter(|tracks| !tracks.is_empty())
        .unwrap_or_else(|| track_items(full.list("similarTracks")));
    let mut sections = Vec::new();
    push(&mut sections, SectionKind::Similar, "", similar);
    push(&mut sections, SectionKind::Versions, "", track_items(&versions(full.at("otherVersions"))));
    Page {
        title: subject.as_ref().map_or_default(Track::full_title),
        subject: subject.map(Item::Track),
        sections,
        ..Page::default()
    }
}

pub(crate) fn chart_page(value: &Value) -> Page {
    let value = result(value);
    let mut sections = Vec::new();
    push(&mut sections, SectionKind::Tracks, "", track_items(value.at("chart").list("tracks")));
    Page { description: value.text("title").to_owned(), sections, ..Page::default() }
}

/// Related shelves of an album, such as other books by the same author.
pub(crate) fn related_content(value: &Value) -> Vec<Section> {
    let blocks = result(value).list("blocks");
    let mut sections = Vec::new();
    for block in blocks {
        push(&mut sections, SectionKind::Other, block.text("title"), items(block.list("albums"), album, Item::Album));
    }
    sections
}

/// The same album on other streaming services.
pub(crate) fn streaming_links(value: &Value) -> Vec<Item> {
    let links = result(value).list("links");
    links
        .iter()
        .filter(|link| !link.text("url").is_empty())
        .map(|link| {
            Item::Link(Link { title: link.at("service").text("name").to_owned(), url: link.text("url").to_owned() })
        })
        .collect()
}

/// What the listener already knows of an artist: saved tracks and albums, and tracks the wave played.
pub(crate) fn familiar(value: &Value) -> Vec<Section> {
    let value = result(value);
    let collection = value.at("collection");
    let mut saved = track_items(collection.list("tracks"));
    saved.extend(items(collection.list("albums"), album, Item::Album));
    let mut sections = Vec::new();
    push(&mut sections, SectionKind::InYourCollection, "", saved);
    push(&mut sections, SectionKind::InYourWave, "", track_items(value.at("wave").list("tracks")));
    sections
}

/// The album or podcast chart; the order of the list is the chart position.
pub(crate) fn release_chart(value: &Value) -> Page {
    let value = result(value);
    let kind = if value.text("chartType") == "podcasts" { SectionKind::Podcasts } else { SectionKind::Albums };
    let items = value.list("chartPositions").iter().filter_map(|entry| album(entry.at("album"))).map(Item::Album);
    let mut sections = Vec::new();
    push(&mut sections, kind, "", items.collect());
    Page { description: value.text("title").to_owned(), sections, ..Page::default() }
}

pub(crate) fn user_page(login: &str, value: &Value) -> Page {
    let playlists = playlists(value);
    let title = playlists.first().map_or_else(|| login.to_owned(), |playlist| playlist.owner.clone());
    let mut sections = Vec::new();
    push(&mut sections, SectionKind::Playlists, "", playlists.into_iter().map(Item::Playlist).collect());
    Page { title, sections, ..Page::default() }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn pages_artist_tracks_and_extends_without_duplicates() {
        let paged = artist_more(&fixture("artist_tracks"), SectionKind::Tracks);
        assert_eq!(paged.next, Some(1));
        let mut section = Section::new(SectionKind::Tracks, "", paged.items.clone()).with_more(Some(1));
        let mut more = paged.clone();
        more.items.push(Item::Track(tactus_api::fake::track("new")));
        more.next = None;
        assert_eq!(section.extend(more), 1);
        assert_eq!(section.more, None);
    }

    #[test]
    fn parses_album_with_tracks() {
        let page = album_page(&fixture("album_with_tracks"));
        assert!(matches!(page.subject, Some(Item::Album(_))));
        assert_eq!(page.tracks().len(), 3);
    }

    #[test]
    fn parses_artist() {
        let page = artist_page(&ArtistData {
            brief: fixture("artist_brief"),
            tracks: Some(fixture("artist_tracks")),
            albums: Some(fixture("artist_albums")),
            ..ArtistData::default()
        });
        assert_eq!(page.title, "Metallica");
        let Some(Item::Artist(metallica)) = &page.subject else { panic!("no artist subject") };
        assert_eq!((metallica.listeners, metallica.since), (2_870_852, 1981));
        assert!(metallica.likes > 0 && !metallica.countries.is_empty());
        assert_eq!(section(&page, SectionKind::Tracks).unwrap().items.len(), 2);
        assert_eq!(section(&page, SectionKind::Albums).unwrap().items.len(), 2);
        assert!(section(&page, SectionKind::SimilarArtists).is_some());
        let fallback = artist_page(&ArtistData { brief: fixture("artist_brief"), ..ArtistData::default() });
        assert!(!section(&fallback, SectionKind::Tracks).unwrap().items.is_empty());
    }

    #[test]
    fn parses_playlist_and_suggestions() {
        let page = playlist_page(&fixture("playlist"), Some(&fixture("playlist_recommendations")));
        let Some(Item::Playlist(playlist)) = &page.subject else { panic!("no playlist") };
        assert_eq!(playlist.key, PlaylistKey::new(103372440, 2131));
        assert!(playlist.public);
        assert_eq!(section(&page, SectionKind::Tracks).unwrap().items.len(), 2);
        assert_eq!(section(&page, SectionKind::Suggestions).unwrap().items.len(), 2);
        assert_eq!(page.tracks().len(), 2);
    }

    #[test]
    fn parses_tags_and_similar() {
        let (name, keys) = tag_ids(&fixture("tag"));
        assert!(!name.is_empty());
        assert_eq!(keys.len(), 8);
        let page = track_page(&fixture("full_info"), Some(&fixture("similar")));
        assert!(matches!(page.subject, Some(Item::Track(_))));
        assert_eq!(section(&page, SectionKind::Similar).unwrap().items.len(), 2);
        let tracks = result(&fixture("tracks")).clone();
        let full = serde_json::json!({ "track": tracks[0], "otherVersions": { "live": [tracks[1]] } });
        let page = track_page(&full, None);
        assert_eq!(section(&page, SectionKind::Versions).unwrap().items.len(), 1);
    }

    #[test]
    fn parses_album_and_artist_extras() {
        let related = serde_json::json!({ "result": { "blocks": [
            { "id": "authors-books", "title": "More by the author", "albums": [{ "id": 3, "title": "Book" }] },
            { "id": "empty", "title": "Nothing", "albums": [] }
        ] } });
        let sections = related_content(&related);
        assert_eq!(sections.len(), 1);
        assert_eq!(sections[0].title, "More by the author");
        let links = serde_json::json!({ "result": { "links": [
            { "service": { "name": "Deezer" }, "url": "https://www.deezer.com/album/1" },
            { "service": { "name": "Broken" } }
        ] } });
        assert!(matches!(&streaming_links(&links)[..], [Item::Link(link)] if link.title == "Deezer"));
        let known = serde_json::json!({ "result": {
            "wave": { "trackCount": 1, "tracks": [{ "id": "1", "title": "Heard" }] },
            "collection": { "tracks": [{ "id": "2", "title": "Saved" }], "albums": [{ "id": 4, "title": "Kept" }] }
        } });
        let kinds: Vec<(SectionKind, usize)> =
            familiar(&known).iter().map(|section| (section.kind, section.items.len())).collect();
        assert_eq!(kinds, [(SectionKind::InYourCollection, 2), (SectionKind::InYourWave, 1)]);
        assert!(familiar(&serde_json::json!({ "result": { "wave": {}, "collection": {} } })).is_empty());
    }

    #[test]
    fn parses_editions_links_and_charts() {
        let album = album_page(&fixture("album_with_tracks"));
        assert_eq!(section(&album, SectionKind::Editions).unwrap().items.len(), 1);
        let artist = artist_page(&ArtistData { brief: fixture("artist_brief"), ..ArtistData::default() });
        let links = section(&artist, SectionKind::Links).unwrap();
        assert!(matches!(&links.items[0], Item::Link(link) if link.url.starts_with("http")));
        assert_eq!(section(&artist, SectionKind::Playlists).unwrap().items.len(), 2);
        let for_you = for_you(None, None, None);
        assert_eq!(section(&for_you, SectionKind::Charts).unwrap().items.len(), CHART_REGIONS.len() + 1);
        assert_eq!(chart_page(&fixture("chart")).tracks().len(), 2);
        let albums = release_chart(&fixture("chart_albums"));
        assert_eq!(albums.description, "Top 100 albums of the year");
        let titles: Vec<String> =
            section(&albums, SectionKind::Albums).unwrap().items.iter().map(Item::title).collect();
        assert_eq!(titles, ["First Album", "Second Album"]);
        let user = user_page("someone", &fixture("playlists_list"));
        assert_eq!(section(&user, SectionKind::Playlists).unwrap().items.len(), 2);
        assert_ne!(user.title, "someone");
    }

    #[test]
    fn builds_a_full_artist_page() {
        let page = artist_page(&ArtistData {
            brief: fixture("artist_brief"),
            discography: Some(fixture("artist_discography")),
            also: Some(fixture("artist_also")),
            similar: Some(fixture("artist_similar")),
            links: Some(fixture("artist_links")),
            about: Some(fixture("artist_about")),
            concerts: Some(json!({ "concerts": fixture("concerts_feed")["items"].clone() })),
            ..ArtistData::default()
        });
        let discography = section(&page, SectionKind::Discography).unwrap();
        assert_eq!((discography.items.len(), discography.more), (3, Some(1)));
        assert_eq!(section(&page, SectionKind::AppearsOn).unwrap().items.len(), 2);
        assert_eq!(section(&page, SectionKind::SimilarArtists).unwrap().items.len(), 3);
        let links = &section(&page, SectionKind::Links).unwrap().items;
        assert!(matches!(&links[0], Item::Link(link) if link.title == "Official website: metallica.com"));
        assert!(page.description.starts_with("American heavy metal band"));
        let concerts = &section(&page, SectionKind::Concerts).unwrap().items;
        assert!(matches!(&concerts[0], Item::Concert(concert)
            if concert.date == "2026-11-06 20:00" && concert.price == "2200 ₽" && concert.url.ends_with(&concert.id)));
    }

    #[test]
    fn splits_playlist_search_into_matches_and_suggestions() {
        let (found, suggested) = playlist_search(&fixture("playlist_search"));
        assert_eq!((found, suggested), (vec!["101".to_owned(), "102:7".to_owned()], vec!["900".to_owned()]));
    }
}
