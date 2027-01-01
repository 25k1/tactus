use super::*;

const CATEGORY_URL: &str = "/non-music/category/";

fn category(data: &Value) -> Option<Item> {
    let id = match data.text("categoryId") {
        "" => data.text("url").strip_prefix(CATEGORY_URL)?,
        id => id,
    };
    let readable = |text: &str| text.chars().any(char::is_alphanumeric).then(|| text.trim().to_owned());
    let title = readable(data.text("voiceTitle")).or_else(|| readable(data.text("title")))?;
    Some(Item::Category(Category { id: id.to_owned(), title }))
}

fn landing_item(entity: &Value) -> Option<Item> {
    let data = if entity.at("data").is_null() { entity } else { entity.at("data") };
    match entity.text("type") {
        "personal-playlist" => playlist(data.at("data")).map(Item::Playlist),
        "playlist" => playlist(data).map(Item::Playlist),
        "album" | "album-chart-item" => album(data).map(Item::Album),
        "chart-item" | "track" | "episode" | "podcast_episode" => track(data).map(Item::Track),
        "last-recently-played" => album(data.at("playedItem")).map(Item::Album),
        "category" | "menu-tab-entity" => category(data),
        "station" => station(data.at("data")).map(Item::Station),
        "mix-link" => {
            let id = data.text("url").strip_prefix("/tag/")?.trim_end_matches('/');
            Some(Item::Tag(Tag { id: id.to_owned(), title: data.text("title").to_owned() }))
        }
        _ => None,
    }
}

fn block(block: &Value) -> Option<Section> {
    let items: Vec<Item> = block.list("entities").iter().filter_map(landing_item).collect();
    let categories = items.iter().all(|item| matches!(item, Item::Category(_)));
    let kind = if categories { SectionKind::Categories } else { SectionKind::Other };
    (!items.is_empty()).then(|| Section::new(kind, block.text("title"), items))
}

pub(crate) fn blocks(value: &Value) -> Vec<Section> {
    blocks_except(value, &[])
}

fn blocks_except(value: &Value, skipped: &[&str]) -> Vec<Section> {
    result(value)
        .list("blocks")
        .iter()
        .filter(|block| !skipped.contains(&block.text("type")))
        .filter_map(block)
        .collect()
}

const FEED_EVENTS: [(SectionKind, &[&str], &str); 3] = [
    (SectionKind::FollowedReleases, &["new-albums"], "albums"),
    (SectionKind::GenreReleases, &["new-albums-of-favorite-genre"], "albums"),
    (
        SectionKind::RecommendedArtists,
        &["recommended-similar-artists", "recommended-artists-with-artists-from-history"],
        "artists",
    ),
];

pub(crate) fn for_you(feed: Option<&Value>, landing: Option<&Value>, chart: Option<&Value>) -> Page {
    let mut sections = Vec::new();
    if let Some(feed) = feed.map(result) {
        let days: Vec<Value> = feed.list("days").iter().flat_map(|day| day.list("tracksToPlay").to_vec()).collect();
        push(&mut sections, SectionKind::Tracks, "", track_items(&days));
        let generated = feed.list("generatedPlaylists").iter().map(|item| item.at("data")).collect::<Vec<_>>();
        push(
            &mut sections,
            SectionKind::Playlists,
            "",
            generated.into_iter().filter_map(playlist).map(Item::Playlist).collect(),
        );
        for (kind, sources, key) in FEED_EVENTS {
            let values: Vec<Value> = feed
                .list("days")
                .iter()
                .flat_map(|day| day.list("events"))
                .filter(|event| sources.contains(&event.text("typeForFrom")))
                .flat_map(|event| event.list(key).iter().cloned())
                .collect();
            let found = match key {
                "albums" => items(&values, album, Item::Album),
                _ => items(&values, artist, Item::Artist),
            };
            push(&mut sections, kind, "", unique(found));
        }
    }
    let chart =
        chart.map(|chart| track_items(result(chart).at("chart").list("tracks"))).filter(|tracks| !tracks.is_empty());
    for raw in landing.map(result).map_or_default(|landing| landing.list("blocks")) {
        let Some(mut section) = block(raw) else { continue };
        match raw.text("type") {
            "new-releases" => section = Section { kind: SectionKind::NewReleases, more: Some(0), ..section },
            "new-playlists" => section = Section { kind: SectionKind::NewPlaylists, more: Some(0), ..section },
            _ => {}
        }
        if let (true, Some(chart)) = (raw.text("type") == "chart", chart.as_ref()) {
            section.items.clone_from(chart);
        }
        section.items.retain(|item| !sections.iter().any(|existing| existing.items.contains(item)));
        if !section.items.is_empty() {
            sections.push(section);
        }
    }
    sections.push(charts());
    Page { sections, ..Page::default() }
}

pub(crate) fn new_episodes(value: &Value) -> Vec<Section> {
    blocks(value).into_iter().map(|section| Section { kind: SectionKind::NewEpisodes, ..section }).collect()
}

pub(crate) fn bookshelf(value: &Value) -> Vec<Item> {
    result(value).list("entities").iter().filter_map(album).map(Item::Album).collect()
}

pub(crate) fn continue_listening(value: &Value) -> Option<Track> {
    let data = result(value).at("/lastPlayed/data");
    let mut track = track(data.at("track"))?;
    if track.album_id.is_empty() {
        track.album_id = data.at("album").id("id");
    }
    Some(track)
}

pub(crate) fn about(value: &Value) -> String {
    result(value).text("description").trim().to_owned()
}

pub(crate) const KIDS: &str = "kids";

pub(crate) fn non_music(value: &Value) -> Page {
    non_music_except(value, &[])
}

pub(crate) fn podcasts_catalogue(value: &Value) -> Page {
    non_music_except(value, &["continue-listen", "recently-played"])
}

pub(crate) fn kids(value: &Value) -> Page {
    let mut page = non_music(value);
    for item in page.sections.iter_mut().flat_map(|section| &mut section.items) {
        if let Item::Category(category) = item {
            category.id = format!("{KIDS}:{}", category.id);
        }
    }
    page
}

pub(crate) fn kids_entry(value: &Value) -> Option<Item> {
    let title = result(value).text("title");
    (!title.is_empty()).then(|| Item::Category(Category { id: KIDS.to_owned(), title: title.to_owned() }))
}

fn non_music_except(value: &Value, skipped: &[&str]) -> Page {
    Page {
        title: result(value).text("title").to_owned(),
        sections: blocks_except(value, skipped)
            .into_iter()
            .filter(|section| section.items.len() > 1 || !section.title.is_empty())
            .collect(),
        ..Page::default()
    }
}

pub(crate) fn waves(value: &Value) -> Page {
    let sections = result(value)
        .list("waves")
        .iter()
        .filter_map(|wave| {
            let items: Vec<Item> = wave
                .list("items")
                .iter()
                .filter_map(|item| {
                    let seeds: Vec<&str> = item.list("seeds").iter().filter_map(Value::as_str).collect();
                    let seed = if seeds.is_empty() { item.text("stationId").to_owned() } else { seeds.join(",") };
                    (!seed.is_empty()).then(|| {
                        Item::Station(Station {
                            seed,
                            name: item.text("title").to_owned(),
                            category: item.text("header").to_owned(),
                            room: String::new(),
                        })
                    })
                })
                .collect();
            (!items.is_empty()).then(|| Section::new(SectionKind::Other, wave.text("title"), items))
        })
        .collect();
    Page { sections, ..Page::default() }
}

pub(crate) fn radio(dashboard: Option<&Value>, stations: &Value) -> Page {
    let mut sections = Vec::new();
    if let Some(dashboard) = dashboard {
        push(&mut sections, SectionKind::Best, "", items(result(dashboard).list("stations"), station, Item::Station));
    }
    let mut categories: Vec<Section> = Vec::new();
    for station in collect(result(stations).as_array().map_or_default(Vec::as_slice), station) {
        match categories.iter_mut().find(|section| section.title == station.category) {
            Some(section) => section.items.push(Item::Station(station)),
            None => categories.push(Section::new(
                SectionKind::Stations,
                station.category.clone(),
                vec![Item::Station(station)],
            )),
        }
    }
    sections.extend(categories);
    Page { sections, ..Page::default() }
}

pub(crate) fn history(value: &Value) -> Page {
    let sections = result(value)
        .list("historyTabs")
        .iter()
        .filter_map(|tab| {
            let values: Vec<Value> = tab
                .list("items")
                .iter()
                .flat_map(|group| group.list("tracks").iter().map(|item| item.unwrap("data").clone()))
                .collect();
            let items = track_items(&values);
            (!items.is_empty()).then(|| Section::new(SectionKind::Day, tab.text("date"), items))
        })
        .collect();
    Page { sections, ..Page::default() }
}

fn charts() -> Section {
    let items = CHART_REGIONS.iter().chain(&["albums"]).map(|region| Item::Chart(Chart::new(region))).collect();
    Section::new(SectionKind::Charts, "", items)
}

pub(crate) fn top_artists(value: &Value) -> Vec<Section> {
    let entries = result(value).list("artists");
    let mut sections = Vec::new();
    let artists = entries.iter().filter_map(|entry| artist(entry.at("artist"))).map(Item::Artist);
    push(&mut sections, SectionKind::TopArtists, "", artists.collect());
    sections
}

/// Rows of `infinite-feed`, the endless shelf of playlists under the For you feed.
pub(crate) fn infinite_feed(value: &Value) -> Vec<Section> {
    let rows = result(value).list("rows");
    let mut sections = Vec::new();
    for row in rows {
        let found = row.list("entities").iter().filter_map(|entity| match entity.text("type") {
            "auto-playlist" => playlist(entity.at("data")).map(Item::Playlist),
            _ => landing_item(entity),
        });
        push(&mut sections, SectionKind::Other, row.text("title"), found.collect());
    }
    sections
}

/// Blocks of the home skeleton that only hold banners, donations or links back to the library.
const SKIPPED_BLOCKS: [&str; 6] =
    ["LIKES_AND_HISTORY", "ALBUM_PROMO", "SIMPLE_ALBUM_PROMO", "DONATIONS", "SPECIAL", "DYNAMIC_BANNER"];

/// The `(title, source)` of each block in `landing/skeleton/main`, tabs flattened, in order and without repeats.
pub(crate) fn skeleton_blocks(value: &Value) -> Vec<(String, String)> {
    fn collect(blocks: &[Value], found: &mut Vec<(String, String)>) {
        for block in blocks {
            let data = block.at("data");
            if block.text("type") == "TABS" {
                for tab in data.list("tabs") {
                    collect(tab.list("blocks"), found);
                }
                continue;
            }
            let source = data.at("source").text("uri");
            if source.starts_with('/')
                && !SKIPPED_BLOCKS.contains(&block.text("type"))
                && !found.iter().any(|(_, known)| known == source)
            {
                found.push((data.text("title").to_owned(), source.to_owned()));
            }
        }
    }
    let mut found = Vec::new();
    collect(result(value).list("blocks"), &mut found);
    found
}

fn skeleton_item(entry: &Value) -> Option<Item> {
    let data = entry.at("data");
    match entry.text("type") {
        "liked_playlist_item" | "personal_playlist_item" | "playlist_item" => {
            playlist(data.at("playlist")).map(Item::Playlist)
        }
        "artist_item" => artist(data.at("artist")).map(Item::Artist),
        "album_item" => album(data.at("album")).map(Item::Album),
        "wave_item" | "wave_agent_item" => wave_station(data),
        "mix_card_item" => {
            let id = data.at("action").text("weblink").strip_prefix("/tag/")?.trim_end_matches('/');
            Some(Item::Tag(Tag { id: id.to_owned(), title: data.text("title").to_owned() }))
        }
        _ => None,
    }
}

/// Release entries keep the artists next to the album rather than inside it.
fn release(entry: &Value) -> Option<Item> {
    let mut album = album(entry.at("album"))?;
    let artists = entry.list("artists");
    if album.artist.is_empty() && !artists.is_empty() {
        album.artist = names(artists);
        album.artist_id = artists[0].id("id");
    }
    Some(Item::Album(album))
}

/// One skeleton block's content; each kind of block keeps its items under a different key.
pub(crate) fn skeleton_block(title: &str, value: &Value) -> Vec<Section> {
    let value = result(value);
    if !value.list("waves").is_empty() {
        return waves(value).sections;
    }
    let mut items: Vec<Item> = value.list("items").iter().filter_map(skeleton_item).collect();
    items.extend(value.list("newReleases").iter().filter_map(release));
    items.extend(value.list("inStyleTabs").iter().flat_map(|tab| tab.list("items")).filter_map(release));
    items.extend(concerts(value.list("concerts")));
    items.extend(track_items(value.list("tracks")));
    items.extend(track_items(value.at("chart").list("tracks")));
    let mut sections = Vec::new();
    push(&mut sections, SectionKind::Other, title, items);
    sections
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_landing_blocks_into_for_you() {
        let page = for_you(Some(&fixture("feed")), Some(&fixture("landing")), Some(&fixture("chart")));
        assert_eq!(page.sections[0].kind, SectionKind::Tracks);
        let tags =
            page.sections.iter().flat_map(|section| &section.items).filter(|item| matches!(item, Item::Tag(_))).count();
        assert!(tags > 0);
        let chart = page
            .sections
            .iter()
            .find(|section| {
                section.kind == SectionKind::Other && section.items.iter().all(|item| matches!(item, Item::Track(_)))
            })
            .unwrap();
        assert_eq!(chart.items.len(), 2);
        let releases = page.sections.iter().find(|section| section.kind == SectionKind::NewReleases);
        assert!(releases.is_some_and(|section| section.more == Some(0)));
    }

    #[test]
    fn parses_releases_and_recommendations_from_feed_events() {
        let page = for_you(Some(&fixture("feed_events")), None, None);
        assert_eq!(section(&page, SectionKind::FollowedReleases).unwrap().items.len(), 2);
        assert_eq!(section(&page, SectionKind::GenreReleases).unwrap().items.len(), 1);
        let artists = &section(&page, SectionKind::RecommendedArtists).unwrap().items;
        assert_eq!(artists.len(), 3);
    }

    #[test]
    fn parses_new_episodes_in_both_entity_shapes() {
        let sections = new_episodes(&fixture("new_episodes"));
        assert_eq!(sections.len(), 2);
        assert!(sections.iter().all(|section| section.kind == SectionKind::NewEpisodes));
        assert!(matches!(&sections[0].items[0], Item::Album(album) if album.kind == AlbumKind::Podcast));
        assert!(matches!(&sections[1].items[0], Item::Track(track) if track.episode));
    }

    #[test]
    fn parses_non_music_catalogue() {
        let page = non_music(&fixture("non_music"));
        assert!(!page.sections.is_empty());
        assert!(page.sections.iter().all(|section| !section.items.is_empty()));
    }

    #[test]
    fn parses_book_and_podcast_categories() {
        let page = non_music(&fixture("non_music_category"));
        let categories: Vec<Vec<(String, String)>> = page
            .sections
            .iter()
            .map(|section| {
                assert_eq!(section.kind, SectionKind::Categories);
                section
                    .items
                    .iter()
                    .map(|item| match item {
                        Item::Category(category) => (category.id.clone(), category.title.clone()),
                        other => panic!("{other:?}"),
                    })
                    .collect()
            })
            .collect();
        let pairs = |items: &[(&str, &str)]| -> Vec<(String, String)> {
            items.iter().map(|(id, title)| ((*id).to_owned(), (*title).to_owned())).collect()
        };
        assert_eq!(
            categories,
            [
                pairs(&[("AUDIOBOOKS_MENU", "Аудиокниги"), ("PODCASTS_MENU", "Подкасты")]),
                pairs(&[
                    ("audibooks_fiction", "Художественная литература"),
                    ("audiobooks_sciencefiction", "Фантастика"),
                    ("audiobooks_mystery", "Детективы"),
                ]),
            ]
        );
        assert_eq!(View::of(&page.sections[1].items[0]), Some(View::Category("audibooks_fiction".into())));
    }

    #[test]
    fn parses_wave_presets() {
        let page = waves(&fixture("waves"));
        assert_eq!(page.sections.len(), 2);
        let Item::Station(station) = &page.sections[0].items[0] else { panic!() };
        assert!(station.seed.contains(':'));
    }

    #[test]
    fn groups_stations_by_category() {
        let page = radio(None, &fixture("stations"));
        assert!(page.sections.len() >= 2);
        assert!(page.sections.iter().all(|section| section.kind == SectionKind::Stations));
    }

    #[test]
    fn parses_history_by_day() {
        let page = history(&fixture("history"));
        assert_eq!(page.sections.len(), 2);
        assert_eq!((page.sections[0].kind, page.sections[0].title.as_str()), (SectionKind::Day, "2026-10-20"));
    }

    #[test]
    fn reads_the_bookshelf_and_where_to_continue() {
        let shelf = bookshelf(&fixture("bookshelf_recent"));
        let titles: Vec<&str> = shelf
            .iter()
            .map(|item| match item {
                Item::Album(album) => album.title.as_str(),
                _ => "",
            })
            .collect();
        assert_eq!(titles, ["Science Hour", "The Long Book"]);
        let last = continue_listening(&fixture("continue_listen")).unwrap();
        assert_eq!((last.id.as_str(), last.album_id.as_str(), last.title.as_str()), ("90077", "10002", "Chapter 7"));
        assert_eq!(continue_listening(&serde_json::json!({ "result": {} })), None);
        assert_eq!(about(&fixture("podcast_about")), "Long description of the show.");
    }

    #[test]
    fn kids_categories_open_the_kids_catalogue() {
        let page = kids(&fixture("kids"));
        let ids: Vec<&str> = page
            .sections
            .iter()
            .flat_map(|section| &section.items)
            .map(|item| match item {
                Item::Category(category) => category.id.as_str(),
                Item::Station(station) => station.seed.as_str(),
                Item::Album(album) => album.id.as_str(),
                _ => "",
            })
            .collect();
        assert_eq!(ids, ["kids:fairytales", "kids:songs", "kids:fairytales", "501", "502"]);
        assert_eq!(
            kids_entry(&fixture("kids")),
            Some(Item::Category(Category { id: "kids".into(), title: "Kids".into() }))
        );
    }

    #[test]
    fn reads_top_artists_and_the_endless_feed() {
        let top = serde_json::json!({ "result": { "artists": [
            { "artist": { "id": 1, "name": "First" }, "listenTimeSeconds": 3775, "top": { "position": 1 } }
        ] } });
        assert_eq!(top_artists(&top)[0].items.len(), 1);
        let endless = serde_json::json!({ "result": { "rows": [
            { "title": "Made for you", "entities": [{ "type": "auto-playlist", "data": { "uid": 1, "kind": 2, "title": "Daily", "owner": { "uid": 1 } } }] },
            { "title": "Jazz", "entities": [{ "type": "playlist", "data": { "uid": 3, "kind": 4, "title": "Jazz mix", "owner": { "uid": 3 } } }] },
            { "title": "Empty", "entities": [] }
        ] } });
        let titles: Vec<String> = infinite_feed(&endless).into_iter().map(|section| section.title).collect();
        assert_eq!(titles, ["Made for you", "Jazz"]);
    }

    #[test]
    fn flattens_the_home_skeleton_without_banners_or_repeats() {
        let titles: Vec<String> = skeleton_blocks(&fixture("skeleton")).into_iter().map(|(title, _)| title).collect();
        assert_eq!(titles, ["New releases", "Music mixes", "Chart"]);
    }

    #[test]
    fn reads_each_kind_of_skeleton_block() {
        let releases = serde_json::json!({ "result": { "newReleases": [
            { "album": { "id": 5, "title": "Fresh" }, "artists": [{ "id": 7, "name": "Singer" }] }
        ] } });
        let sections = skeleton_block("New releases", &releases);
        assert!(
            matches!(&sections[0].items[0], Item::Album(album) if album.artist == "Singer" && album.artist_id == "7")
        );
        let mixes = serde_json::json!({ "items": [
            { "type": "mix_card_item", "data": { "title": "New year", "action": { "weblink": "/tag/newyear" } } },
            { "type": "liked_playlist_item", "data": { "playlist": { "uid": 1, "kind": 2, "title": "List", "owner": { "uid": 1 } } } },
            { "type": "generative_station_item", "data": { "stationId": "x" } }
        ] });
        let items = &skeleton_block("Mixes", &mixes)[0].items;
        assert!(matches!(&items[0], Item::Tag(tag) if tag.id == "newyear"));
        assert!(matches!(&items[1], Item::Playlist(_)));
        assert_eq!(items.len(), 2);
        let chart =
            serde_json::json!({ "chart": { "tracks": [{ "id": "1", "track": { "id": "1", "title": "Hit" } }] } });
        assert_eq!(skeleton_block("Chart", &chart)[0].title, "Chart");
        let waves =
            serde_json::json!({ "waves": [{ "title": "Top", "items": [{ "title": "Summer", "seeds": ["mix:1"] }] }] });
        assert_eq!(skeleton_block("Sets", &waves)[0].title, "Top");
        assert!(skeleton_block("Empty", &serde_json::json!({ "donations": [] })).is_empty());
    }

    #[test]
    fn the_podcasts_page_leaves_recent_listening_to_the_bookshelf() {
        let page = podcasts_catalogue(&fixture("kids"));
        assert_eq!(page.sections.len(), 2);
    }
}
