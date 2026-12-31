use super::*;

pub(crate) const LIST_PAGE: usize = 25;
const ON_AIR_LIMIT: usize = 50;

fn paged_list(value: &Value, key: &str, parse: fn(&Value) -> Option<Item>) -> Paged {
    let value = result(value);
    let items: Vec<Item> = value.list(key).iter().filter_map(parse).collect();
    let pager = value.at("pager");
    Paged { next: next_page(pager.num("page") as u32, pager.num("perPage"), pager.num("total"), items.len()), items }
}

fn album_item(value: &Value) -> Option<Item> {
    album(value).map(Item::Album)
}

fn artist_item(value: &Value) -> Option<Item> {
    artist(value).map(Item::Artist)
}

fn playlist_item(value: &Value) -> Option<Item> {
    playlist(value).map(Item::Playlist)
}

pub(crate) fn label_more(value: &Value, kind: SectionKind) -> Paged {
    match kind {
        SectionKind::Artists => paged_list(value, "artists", artist_item),
        _ => paged_list(value, "albums", album_item),
    }
}

pub(crate) fn label_page(main: &Value, albums: Option<&Value>, artists: Option<&Value>) -> Page {
    let main = result(main);
    let mut sections = Vec::new();
    for (kind, value) in [(SectionKind::Albums, albums), (SectionKind::Artists, artists)] {
        if let Some(value) = value {
            let paged = label_more(value, kind);
            push_paged(&mut sections, kind, "", paged.items, paged.next);
        }
    }
    Page {
        title: main.text("name").to_owned(),
        description: main.text("description").to_owned(),
        sections,
        ..Page::default()
    }
}

fn offset_list(value: &Value, key: &str, page: u32, parse: fn(&Value) -> Option<Item>) -> Paged {
    let value = result(value);
    let items: Vec<Item> = value.list(key).iter().filter_map(parse).collect();
    Paged { next: next_page(page, LIST_PAGE as u64, value.at("pager").num("total"), items.len()), items }
}

pub(crate) fn genre_artists(value: &Value, page: u32) -> Paged {
    offset_list(value, "artists", page, artist_item)
}

pub(crate) fn genre_playlists(value: &Value, page: u32) -> Paged {
    offset_list(value, "playlists", page, playlist_item)
}

pub(crate) fn landing_ids(value: &Value, key: &str) -> Vec<String> {
    result(value)
        .list(key)
        .iter()
        .map(|id| id.as_u64().map_or_else(|| id.as_str().unwrap_or_default().to_owned(), |id| id.to_string()))
        .filter(|id| !id.is_empty())
        .collect()
}

pub(crate) fn landing_playlists(value: &Value) -> Vec<PlaylistKey> {
    collect(result(value).list("newPlaylists"), |value| {
        Some(PlaylistKey::new(value.num("uid"), u32::try_from(value.num("kind")).ok()?))
    })
}

pub(crate) fn page_of<T: Clone>(all: &[T], page: u32) -> (Vec<T>, Option<u32>) {
    let start = page as usize * LIST_PAGE;
    let slice = all.get(start..).unwrap_or_default();
    let taken = slice.iter().take(LIST_PAGE).cloned().collect();
    (taken, (slice.len() > LIST_PAGE).then_some(page + 1))
}

pub(crate) fn albums(value: &Value) -> Vec<Item> {
    items(result(value).as_array().map_or_default(Vec::as_slice), album, Item::Album)
}

pub(crate) fn concert_page(value: &Value) -> Page {
    let mut sections = Vec::new();
    push(&mut sections, SectionKind::Concerts, "", concerts(result(value).list("items")));
    Page { sections, ..Page::default() }
}

pub(crate) fn concert_locations(value: &Value) -> Vec<ConcertLocation> {
    collect(result(value).list("locations"), |value| {
        let (id, name) = (value.id("id"), value.text("name"));
        (!id.is_empty() && !name.is_empty()).then(|| ConcertLocation { id, name: name.to_owned() })
    })
}

pub(crate) fn fm_stream_url(value: &Value) -> String {
    result(value).text("url").to_owned()
}

pub(crate) fn fm_region(value: &Value) -> String {
    result(value).at("region").text("slug").to_owned()
}

fn fm_station(value: &Value) -> Option<(Item, Vec<&str>)> {
    let station = value.text("slug");
    let stream = Some(value.text("userDefaultStreamSlug"))
        .filter(|stream| !stream.is_empty())
        .or_else(|| value.list("streams").first().map(|stream| stream.text("slug")))?;
    let card = value.at("cardInfo");
    let category = [card.text("ultraShortDescription"), card.text("shortDescription")]
        .into_iter()
        .find(|text| !text.is_empty())
        .unwrap_or_default();
    let name = value.text("name");
    if station.is_empty() || stream.is_empty() || name.is_empty() {
        return None;
    }
    let genres = value.list("genres").iter().map(|genre| genre.text("name")).filter(|name| !name.is_empty()).collect();
    let item = Item::Station(Station {
        seed: fm_id(station, stream),
        name: name.to_owned(),
        category: category.to_owned(),
        room: String::new(),
    });
    Some((item, genres))
}

fn linked_track(url: &str) -> Option<(&str, &str)> {
    let path = url.split(['?', '#']).next()?;
    let parts: Vec<&str> = path.split('/').collect();
    let at = parts.iter().position(|part| *part == "album")?;
    match parts.get(at..)? {
        ["album", album, "track", track, ..] if !album.is_empty() && !track.is_empty() => Some((album, track)),
        _ => None,
    }
}

pub(crate) fn on_air(value: &Value) -> Vec<Track> {
    result(value)
        .list("tracks")
        .iter()
        .map(|entry| entry.at("track"))
        .filter(|track| !track.text("title").is_empty())
        .map(|track| {
            let (album_id, id) = linked_track(track.text("yaMusicUrl")).unwrap_or_default();
            Track {
                id: id.to_owned(),
                album_id: album_id.to_owned(),
                title: track.text("title").to_owned(),
                artist: track.text("artist").to_owned(),
                cover: cover(track.text("yandexCover")),
                ..Track::default()
            }
        })
        .collect()
}

pub(crate) fn on_air_page(tracks: Vec<Track>) -> Page {
    let mut seen = HashSet::new();
    let items: Vec<Item> = tracks
        .into_iter()
        .filter(|track| !track.id.is_empty() && seen.insert(track.id.clone()))
        .take(ON_AIR_LIMIT)
        .map(Item::Track)
        .collect();
    let mut sections = Vec::new();
    push(&mut sections, SectionKind::Tracks, "", items);
    Page { sections, ..Page::default() }
}

/// All FM stations, then a section for each genre, the biggest genres first.
pub(crate) fn fm_page(pages: &[Value]) -> Page {
    let stations: Vec<(Item, Vec<&str>)> =
        pages.iter().flat_map(|page| result(page).list("stations")).filter_map(fm_station).collect();
    let mut genres: Vec<(&str, Vec<Item>)> = Vec::new();
    for (item, names) in &stations {
        for name in names {
            match genres.iter_mut().find(|(known, _)| known == name) {
                Some((_, items)) => items.push(item.clone()),
                None => genres.push((name, vec![item.clone()])),
            }
        }
    }
    genres.sort_by_key(|(_, items)| std::cmp::Reverse(items.len()));
    let mut sections = Vec::new();
    push(&mut sections, SectionKind::Stations, "", stations.into_iter().map(|(item, _)| item).collect());
    for (name, items) in genres {
        push(&mut sections, SectionKind::Other, name, items);
    }
    Page { sections, ..Page::default() }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builds_label_pages() {
        let albums = serde_json::json!({ "result": { "albums": fixture("artist_discography")["result"]["albums"].clone(), "pager": { "page": 0, "perPage": 3, "total": 9 } } });
        let artists = serde_json::json!({ "result": { "artists": [{ "id": "972", "name": "Michael Jackson" }], "pager": { "page": 0, "perPage": 100, "total": 1 } } });
        let main = serde_json::json!({ "result": { "id": 6074020, "name": "DMGE", "description": "" } });
        let page = label_page(&main, Some(&albums), Some(&artists));
        assert_eq!(page.title, "DMGE");
        let albums = section(&page, SectionKind::Albums).unwrap();
        assert_eq!((albums.items.len(), albums.more), (3, Some(1)));
        assert_eq!(section(&page, SectionKind::Artists).unwrap().more, None);
    }

    #[test]
    fn pages_through_landing_lists() {
        let ids: Vec<u32> = (0..60).collect();
        assert_eq!(page_of(&ids, 0), ((0..25).collect(), Some(1)));
        assert_eq!(page_of(&ids, 2), ((50..60).collect(), None));
        assert_eq!(page_of(&ids, 9).0, Vec::<u32>::new());
        let value = serde_json::json!({ "result": { "newReleases": [44278018, "44341242"], "newPlaylists": [{ "uid": 103372440, "kind": 1565 }] } });
        assert_eq!(landing_ids(&value, "newReleases"), ["44278018", "44341242"]);
        assert_eq!(landing_playlists(&value), [PlaylistKey::new(103372440, 1565)]);
    }

    #[test]
    fn reads_the_concert_feed() {
        let page = concert_page(&fixture("concerts_feed"));
        let concerts = &section(&page, SectionKind::Concerts).unwrap().items;
        assert_eq!(concerts.len(), 3);
        assert!(
            matches!(&concerts[0], Item::Concert(concert) if concert.city == "Москва" && !concert.place.is_empty())
        );
        let locations = concert_locations(&fixture("concerts_locations"));
        assert_eq!(locations[0], ConcertLocation { id: "213".into(), name: "Москва".into() });
    }

    #[test]
    fn reads_what_a_station_played() {
        let tracks = on_air(&fixture("fm_recently_played"));
        assert_eq!(tracks.len(), 3);
        let first = &tracks[0];
        assert_eq!((first.id.as_str(), first.album_id.as_str()), ("5554468", "610637"));
        assert_eq!((first.title.as_str(), first.artist.as_str()), ("Keep On Dancing", "Kiki Gyan"));
        assert!(first.cover.starts_with("https://"));
        let unknown =
            serde_json::json!({ "tracks": [{ "track": { "title": "Jingle", "artist": "Station" } }, { "track": {} }] });
        let tracks = on_air(&unknown);
        assert_eq!(tracks.len(), 1);
        assert!(tracks[0].id.is_empty());
        assert_eq!(linked_track("https://music.yandex.ru/album/1/track/2?campaign_id=x"), Some(("1", "2")));
        assert_eq!(linked_track("https://music.yandex.ru/artist/1"), None);
    }

    #[test]
    fn lists_each_catalog_song_once() {
        let song = |id: &str| Track { id: id.into(), title: id.into(), ..Track::default() };
        let page = on_air_page(vec![song("1"), song(""), song("2"), song("1")]);
        let ids: Vec<String> = page.tracks().into_iter().map(|track| track.id).collect();
        assert_eq!(ids, ["1", "2"]);
        assert!(on_air_page(vec![song("")]).sections.is_empty());
    }

    #[test]
    fn builds_the_fm_page_with_genre_sections() {
        let page = fm_page(&[fixture("fm_stations")]);
        let all = section(&page, SectionKind::Stations).unwrap();
        let Item::Station(first) = &all.items[0] else { panic!("not a station") };
        assert_eq!(first.seed, "fm:25-region:25-region-russia");
        assert_eq!(first.category, "Дальний Восток");
        let Item::Station(fallback) = &all.items[2] else { panic!("not a station") };
        assert_eq!(fallback.seed, "fm:afrobank:afrobank-russia");
        let genres: Vec<(&str, usize)> =
            page.sections[1..].iter().map(|section| (section.title.as_str(), section.items.len())).collect();
        assert_eq!(genres, [("Поп", 2), ("Радио из GTA VI", 1)]);
        assert_eq!(fm_region(&serde_json::json!({ "region": { "slug": "moscow" } })), "moscow");
    }
}
