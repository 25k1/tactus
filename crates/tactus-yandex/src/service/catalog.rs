use super::*;

/// The most pages of FM stations to load, 50 each, which covers every region.
const FM_PAGES: usize = 20;

impl YandexService {
    async fn search(&self, query: &str) -> Result<Page> {
        let mixed = |filter: &'static str, kind: &'static str| {
            let query = [("text", query), ("type", kind), ("filter", filter), ("page", "0"), ("pageSize", "20")];
            async move { self.get("search/instant/mixed", &query).await.map_or_default(|value| parse::mixed(&value)) }
        };
        let (all, podcasts, waves, concerts) = tokio::join!(
            self.get("search", &[("text", query), ("type", "all"), ("page", "0"), ("nocorrect", "false")]),
            self.get("search", &[("text", query), ("type", "podcast"), ("page", "0")]),
            mixed("waves", "wave"),
            mixed("concert", "concert"),
        );
        let mut page = parse::search(&all?, &podcasts.unwrap_or_default());
        for (kind, items) in [(SectionKind::Waves, waves), (SectionKind::Concerts, concerts)] {
            if !items.is_empty() {
                page.sections.push(Section::new(kind, "", items));
            }
        }
        Ok(page)
    }

    /// The newer home page: a skeleton of blocks, each fetched from its own source at once.
    async fn home(&self) -> Result<Page> {
        let skeleton = self.get("landing/skeleton/main", &[]).await?;
        let blocks = parse::skeleton_blocks(&skeleton);
        let mut requests = tokio::task::JoinSet::new();
        for (index, (_, source)) in blocks.iter().enumerate() {
            let (path, query) =
                source.trim_start_matches('/').split_once('?').unwrap_or((source.trim_start_matches('/'), ""));
            let query: Vec<(&str, &str)> = query.split('&').filter_map(|pair| pair.split_once('=')).collect();
            let request = self.get(path, &query);
            requests.spawn(async move { (index, request.await) });
        }
        let mut contents: Vec<Option<Value>> = vec![None; blocks.len()];
        // Like the other composite pages, a block that fails to load is left out.
        while let Some(done) = requests.join_next().await {
            if let Ok((index, Ok(value))) = done {
                contents[index] = Some(value);
            }
        }
        let sections = blocks
            .iter()
            .zip(&contents)
            .filter_map(|((title, _), content)| content.as_ref().map(|value| parse::skeleton_block(title, value)))
            .flatten()
            .collect();
        Ok(Page { sections, ..Page::default() })
    }

    async fn for_you(&self) -> Result<Page> {
        let (feed, landing, chart, tree, top, endless) = tokio::join!(
            self.get("feed", &[]),
            self.get("landing3", &[("blocks", "personal-playlists,new-releases,new-playlists,chart,mixes")]),
            self.get("landing3/chart/russia", &[]),
            self.get("metatags", &[]),
            self.get("personal/top/artists/month", &[]),
            self.get("infinite-feed", &[]),
        );
        match (feed, landing, chart) {
            (Err(error), Err(_), Err(_)) => Err(error),
            (feed, landing, chart) => {
                let mut page = parse::for_you(feed.as_ref().ok(), landing.as_ref().ok(), chart.as_ref().ok());
                page.sections.extend(top.map_or_default(|value| parse::top_artists(&value)));
                page.sections.extend(endless.map_or_default(|value| parse::infinite_feed(&value)));
                if let Ok(tree) = &tree {
                    page.sections.push(parse::genres(tree));
                }
                Ok(page)
            }
        }
    }

    async fn collection(&self) -> Result<Page> {
        let base = format!("users/{}", self.uid().await?);
        let (liked, disliked, albums, artists, playlists, disliked_artists, pins) = tokio::join!(
            self.get(&format!("{base}/likes/tracks"), &[]),
            self.get(&format!("{base}/dislikes/tracks"), &[]),
            self.get(&format!("{base}/likes/albums"), &[("rich", "true")]),
            self.get(&format!("{base}/likes/artists"), &[("with-timestamps", "false")]),
            self.get(&format!("{base}/likes/playlists"), &[]),
            self.get(&format!("{base}/dislikes/artists"), &[]),
            self.get("pins", &[]),
        );
        let liked_ids = parse::library_track_ids(&liked?);
        let disliked_ids = parse::library_track_ids(&disliked.unwrap_or_default());
        let (liked, disliked) = tokio::join!(self.fetch_tracks(&liked_ids), self.fetch_tracks(&disliked_ids));
        let mut page = parse::collection(
            liked?,
            &albums.unwrap_or_default(),
            &artists.unwrap_or_default(),
            &playlists.unwrap_or_default(),
            disliked.unwrap_or_default(),
            &disliked_artists.unwrap_or_default(),
        );
        let pinned = parse::pins(&pins.unwrap_or_default());
        if !pinned.is_empty() {
            page.sections.insert(0, Section::new(SectionKind::Pinned, "", pinned));
        }
        let (presaves, waves) = tokio::join!(self.presaves(), self.get("collection/v1/waves", &[("filter", "liked")]));
        let waves = waves.as_ref().map_or_default(parse::liked_waves);
        if !waves.is_empty() {
            page.sections.push(Section::new(SectionKind::LikedWaves, "", waves));
        }
        let presaved: Vec<Item> = presaves.unwrap_or_default().into_iter().map(Item::Album).collect();
        if !presaved.is_empty() {
            page.sections.push(Section::new(SectionKind::Presaves, "", presaved));
        }
        Ok(page)
    }

    async fn artist(&self, id: &str) -> Result<Page> {
        let albums = [("page", "0"), ("page-size", "100"), ("sort-by", "year")];
        let path = |tail: &str| format!("artists/{id}/{tail}");
        let (brief, tracks, direct, discography, also, similar, links, about, concerts, disclaimer, familiar) = tokio::join!(
            self.get(&path("brief-info"), &[]),
            self.get(&path("tracks"), &[("page", "0"), ("page-size", "100")]),
            self.get(&path("direct-albums"), &albums),
            self.get(&path("discography-albums"), &albums),
            self.get(&path("also-albums"), &albums),
            self.get(&path("similar"), &[]),
            self.get(&path("artist-links"), &[]),
            self.get(&path("about-artist"), &[]),
            self.get(&path("concerts"), &[]),
            self.get(&path("disclaimer"), &[]),
            self.get(
                &path("familiar-you"),
                &[("waveTracksLimit", "20"), ("collectionTracksLimit", "20"), ("collectionAlbumsLimit", "20")]
            ),
        );
        let mut page = parse::artist_page(&parse::ArtistData {
            brief: brief?,
            tracks: tracks.ok(),
            albums: direct.ok(),
            discography: discography.ok(),
            also: also.ok(),
            similar: similar.ok(),
            links: links.ok(),
            about: about.ok(),
            concerts: concerts.ok(),
        });
        page.add_disclaimer(&disclaimer.map_or_default(|value| parse::disclaimer(&value)));
        page.sections.extend(familiar.map_or_default(|value| parse::familiar(&value)));
        Ok(page)
    }

    async fn playlist(&self, key: &PlaylistKey) -> Result<Page> {
        let path = format!("users/{}/playlists/{}", key.owner, key.id);
        let suggestions = async {
            if key.owner == self.uid().await.unwrap_or_default().to_string() {
                self.get(&format!("{path}/recommendations"), &[]).await.ok()
            } else {
                None
            }
        };
        let (playlist, suggestions) = tokio::join!(self.get(&path, &[("rich-tracks", "true")]), suggestions);
        let playlist = playlist?;
        let mut page = parse::playlist_page(&playlist, suggestions.as_ref());
        let uuid = parse::result(&playlist).text("playlistUuid");
        if !uuid.is_empty() {
            let uuid = uuid.strip_prefix("lk.").unwrap_or(uuid);
            let similar = self.get(&format!("playlist/{uuid}/similar-entities"), &[]).await;
            page.add_similar(similar.map_or_default(|value| parse::similar_entities(&value)));
        }
        Ok(page)
    }

    async fn add_about(&self, page: &mut Page) {
        let Some(Item::Album(album)) = &page.subject else {
            return;
        };
        let shelf = match album.kind {
            AlbumKind::Podcast => "podcasts",
            AlbumKind::Audiobook => "books",
            _ => return,
        };
        let about = self.get(&format!("non-music/blocks/{shelf}/{}/about", album.id), &[]).await;
        let about = about.map_or_default(|value| parse::about(&value));
        if about.chars().count() > page.description.chars().count() {
            page.description = about;
        }
    }

    async fn playlist_search(&self, key: &PlaylistKey, query: &str) -> Result<Page> {
        let path = format!("search-playlist/{}/{}", key.owner, key.id);
        let (found, meta) =
            tokio::join!(self.get(&path, &[("part", query)]), self.fetch_playlists(std::slice::from_ref(key)));
        let (found, suggested) = parse::playlist_search(&found?);
        let (found, suggested) = tokio::join!(self.fetch_tracks(&found), self.fetch_tracks(&suggested));
        let tracks = |tracks: Vec<Track>| tracks.into_iter().map(Item::Track).collect::<Vec<_>>();
        let subject = meta.ok().and_then(|playlists| playlists.into_iter().next());
        let sections =
            [(SectionKind::Tracks, tracks(found?)), (SectionKind::Suggestions, tracks(suggested.unwrap_or_default()))];
        Ok(Page {
            title: subject.as_ref().map_or_default(|playlist| playlist.title.clone()),
            subject: subject.map(Item::Playlist),
            sections: sections
                .into_iter()
                .filter(|(_, items)| !items.is_empty())
                .map(|(kind, items)| Section::new(kind, "", items))
                .collect(),
            ..Page::default()
        })
    }

    pub(super) async fn recently_played(&self, id: &str) -> Result<Vec<Track>> {
        let Some((station, stream)) = fm_parts(id) else {
            return Ok(Vec::new());
        };
        let path = format!(
            "radio/v1/stations/{}/streams/{}/recently-played",
            encode_component(station),
            encode_component(stream)
        );
        Ok(parse::on_air(&self.get(&path, &[]).await?))
    }

    async fn fm_radio(&self) -> Result<Page> {
        let region = parse::fm_region(&self.get("radio/v1/user/region", &[]).await?);
        let mut pages = Vec::new();
        let mut next = String::new();
        while pages.len() < FM_PAGES {
            let mut query = vec![("userRegion", region.as_str())];
            if !next.is_empty() {
                query.push(("continueFrom", next.as_str()));
            }
            let page = self.get("radio/v1/stations", &query).await?;
            next = if page.flag("hasNext") { page.text("continueFrom").to_owned() } else { String::new() };
            pages.push(page);
            if next.is_empty() {
                break;
            }
        }
        Ok(parse::fm_page(&pages))
    }

    async fn tag(&self, id: &str) -> Result<Page> {
        let (title, keys) = parse::tag_ids(&self.get(&format!("tags/{id}/playlist-ids"), &[]).await?);
        let playlists = self.fetch_playlists(&keys).await?;
        Ok(Page {
            title,
            sections: vec![Section::new(
                SectionKind::Playlists,
                "",
                playlists.into_iter().map(Item::Playlist).collect(),
            )],
            ..Page::default()
        })
    }
}

impl CatalogService for YandexService {
    fn page(&self, view: &View) -> Result<Page> {
        tactus_net::block_on(async {
            Ok::<_, Error>(match view {
                View::Search(query) => self.search(query).await?,
                View::Waves => {
                    let (waves, rooms) =
                        tokio::join!(self.get("landing-blocks/waves", &[]), self.get("wave/rooms", &[]));
                    let mut page = parse::waves(&waves?);
                    let rooms = rooms.map_or_default(|value| parse::wave_rooms(&value));
                    if !rooms.is_empty() {
                        page.sections.insert(0, Section::new(SectionKind::WaveRooms, "", rooms));
                    }
                    page
                }
                View::ForYou => self.for_you().await?,
                View::Home => self.home().await?,
                View::Collection => self.collection().await?,
                View::Playlists => Page {
                    sections: vec![Section::new(
                        SectionKind::Playlists,
                        "",
                        parse::playlists(&self.get(&format!("users/{}/playlists/list", self.uid().await?), &[]).await?)
                            .into_iter()
                            .map(Item::Playlist)
                            .collect(),
                    )],
                    ..Page::default()
                },
                View::Radio => {
                    let stream = |index: usize| {
                        let station = GENERATED_STATIONS[index];
                        let request = self.get(&format!("rotor/station/{station}/stream"), &[]);
                        async move { request.await.ok().map(|value| parse::generated_stream(station, &value)) }
                    };
                    let (dashboard, stations, settings, focus, energy, calm, relax) = tokio::join!(
                        self.get("rotor/stations/dashboard", &[]),
                        self.get("rotor/stations/list", &[("language", tactus_net::language())]),
                        self.get("rotor/wave/settings", &[]),
                        stream(0),
                        stream(1),
                        stream(2),
                        stream(3),
                    );
                    let mut page = parse::radio(dashboard.as_ref().ok(), &stations?);
                    let streams: Vec<GeneratedStream> = [focus, energy, calm, relax].into_iter().flatten().collect();
                    let moments = settings.as_ref().map_or_default(parse::wave_settings).contexts;
                    let extra = [
                        (SectionKind::Moments, moments.into_iter().map(Item::Station).collect::<Vec<_>>()),
                        (SectionKind::Generated, streams.iter().map(parse::generated_station).collect()),
                    ];
                    let extra = extra.into_iter().filter(|(_, items)| !items.is_empty());
                    page.sections.splice(0..0, extra.map(|(kind, items)| Section::new(kind, "", items)));
                    page
                }
                View::Podcasts => {
                    let shelf = [("page", "0"), ("pageSize", "50")];
                    let (catalogue, episodes, podcasts, recent, liked, kids) = tokio::join!(
                        self.get("non-music/catalogue", &[]),
                        self.get("non-music/new-episodes", &[]),
                        self.get("landing3/podcasts", &[]),
                        self.get("non-music/bookshelf/recently-played", &shelf),
                        self.get("non-music/bookshelf/liked", &shelf),
                        self.get("children-landing/catalogue", &[]),
                    );
                    let mut page = parse::podcasts_catalogue(&catalogue?);
                    if let Some(entry) = kids.as_ref().ok().and_then(parse::kids_entry) {
                        match page.sections.iter_mut().find(|section| section.kind == SectionKind::Categories) {
                            Some(section) => section.items.push(entry),
                            None => page.sections.push(Section::new(SectionKind::Categories, "", vec![entry])),
                        }
                    }
                    page.sections.splice(0..0, episodes.as_ref().map_or_default(parse::new_episodes));
                    let shelves = [
                        (SectionKind::ContinueListening, recent.as_ref().map_or_default(parse::bookshelf)),
                        (SectionKind::Bookshelf, liked.as_ref().map_or_default(parse::bookshelf)),
                    ];
                    let shelves = shelves.into_iter().filter(|(_, items)| !items.is_empty());
                    page.sections.splice(0..0, shelves.map(|(kind, items)| Section::new(kind, "", items)));
                    let ids = podcasts.map_or_default(|value| parse::landing_ids(&value, "podcasts"));
                    let (first, next) = parse::page_of(&ids, 0);
                    let items = self.fetch_albums(&first).await.unwrap_or_default();
                    if !items.is_empty() {
                        page.sections.push(Section::new(SectionKind::Podcasts, "", items).with_more(next));
                    }
                    page.sections.push(Section::new(
                        SectionKind::Charts,
                        "",
                        vec![Item::Chart(Chart::new("podcasts"))],
                    ));
                    page
                }
                View::Category(id) if id == parse::KIDS => {
                    parse::kids(&self.get("children-landing/catalogue", &[]).await?)
                }
                View::Category(id) => match id.strip_prefix(parse::KIDS).and_then(|rest| rest.strip_prefix(':')) {
                    Some(kids) => parse::kids(&self.get(&format!("children-landing/category/{kids}"), &[]).await?),
                    None => parse::non_music(&self.get(&format!("non-music/category/{id}"), &[]).await?),
                },
                View::History => parse::history(&self.get("music-history", &[("fullModelsCount", "200")]).await?),
                View::Album(id) => {
                    let (album, similar, disclaimer, related, links) = tokio::join!(
                        self.get(&format!("albums/{id}/with-tracks"), &[]),
                        self.get(&format!("albums/{id}/similar-entities"), &[]),
                        self.get(&format!("albums/{id}/disclaimer"), &[]),
                        self.get(&format!("albums/{id}/related-content"), &[]),
                        self.get(&format!("albums/{id}/external-streaming-links"), &[]),
                    );
                    let mut page = parse::album_page(&album?);
                    page.sections.extend(related.map_or_default(|value| parse::related_content(&value)));
                    let links = links.map_or_default(|value| parse::streaming_links(&value));
                    if !links.is_empty() {
                        page.sections.push(Section::new(SectionKind::Links, "", links));
                    }
                    self.add_about(&mut page).await;
                    page.add_disclaimer(&disclaimer.map_or_default(|value| parse::disclaimer(&value)));
                    page.add_similar(similar.map_or_default(|value| parse::similar_entities(&value)));
                    page
                }
                View::Artist(id) => self.artist(id).await?,
                View::Playlist(key) => self.playlist(key).await?,
                View::PlaylistSearch(key, query) => self.playlist_search(key, query).await?,
                View::WaveShare(id) => parse::wave_share(&self.get(&format!("wave/v1/shares/{id}"), &[]).await?),
                View::SearchHistory => {
                    let path = format!("users/{}/search-history", self.uid().await?);
                    parse::search_history(&self.get(&path, &[("supportedTypes", parse::HISTORY_TYPES)]).await?)
                }
                View::Track(id) => {
                    let (full, similar) = tokio::join!(
                        self.get(&format!("tracks/{id}/full-info"), &[]),
                        self.get(&format!("tracks/{id}/similar"), &[]),
                    );
                    parse::track_page(&full?, similar.as_ref().ok())
                }
                View::User(login) => {
                    parse::user_page(login, &self.get(&format!("users/{login}/playlists/list"), &[]).await?)
                }
                View::Chart(region) if RELEASE_CHARTS.contains(&region.as_str()) => {
                    parse::release_chart(&self.get(&format!("chart/{region}"), &[]).await?)
                }
                View::Chart(region) => parse::chart_page(&self.get(&format!("landing3/chart/{region}"), &[]).await?),
                View::Tag(id) => self.tag(id).await?,
                View::Genre(id) => {
                    let albums = format!("metatags/{id}/albums");
                    let (main, popular, fresh, tree, artists, playlists) = tokio::join!(
                        self.get(&format!("metatags/{id}"), &[]),
                        self.get(&albums, &[("sortBy", "popular"), ("offset", "0")]),
                        self.get(&albums, &[("sortBy", "new"), ("offset", "0")]),
                        self.get("metatags", &[]),
                        self.genre_list(id, SectionKind::Artists, 0),
                        self.genre_list(id, SectionKind::Playlists, 0),
                    );
                    parse::genre_page(
                        id,
                        &parse::GenreData {
                            main: main?,
                            popular: popular.unwrap_or_default(),
                            fresh: fresh.unwrap_or_default(),
                            tree: tree.ok(),
                            artists: artists.ok(),
                            playlists: playlists.ok(),
                        },
                    )
                }
                View::Label(id) => {
                    let paging = [("page", "0"), ("pageSize", "100")];
                    let (main, albums, artists) = tokio::join!(
                        self.get(&format!("labels/{id}"), &[]),
                        self.get(&format!("labels/{id}/albums"), &paging),
                        self.get(&format!("labels/{id}/artists"), &paging),
                    );
                    parse::label_page(&main?, albums.as_ref().ok(), artists.as_ref().ok())
                }
                View::FmRadio => self.fm_radio().await?,
                View::OnAir(id) => parse::on_air_page(self.recently_played(id).await?),
                View::Concerts(location) => {
                    let query: Vec<(&str, &str)> =
                        Some(("locations", location.as_str())).filter(|(_, id)| !id.is_empty()).into_iter().collect();
                    parse::concert_page(&self.get("concerts/feed", &query).await?)
                }
            })
        })
    }

    fn more(&self, view: &View, kind: SectionKind, page: u32) -> Result<Paged> {
        let number = page.to_string();
        tactus_net::block_on(async {
            match (view, kind) {
                (View::Search(query), kind) => {
                    let (search, _) = parse::search_type(kind).ok_or(Error::Unsupported)?;
                    let value = self
                        .get("search", &[("text", query.as_str()), ("type", search), ("page", number.as_str())])
                        .await?;
                    Ok(parse::search_more(&value, kind, page))
                }
                (
                    View::Artist(id),
                    SectionKind::Tracks | SectionKind::Albums | SectionKind::Discography | SectionKind::AppearsOn,
                ) => {
                    let size = parse::ARTIST_PAGE.to_string();
                    let paging = [("page", number.as_str()), ("page-size", size.as_str())];
                    let tail = match kind {
                        SectionKind::Tracks => "tracks",
                        SectionKind::Discography => "discography-albums",
                        SectionKind::AppearsOn => "also-albums",
                        _ => "direct-albums",
                    };
                    let path = format!("artists/{id}/{tail}");
                    let value = if kind == SectionKind::Tracks {
                        self.get(&path, &paging).await?
                    } else {
                        self.get(&path, &[paging[0], paging[1], ("sort-by", "year")]).await?
                    };
                    Ok(parse::artist_more(&value, kind))
                }
                (View::Genre(id), SectionKind::Artists | SectionKind::Playlists) => {
                    let value = self.genre_list(id, kind, page).await?;
                    Ok(if kind == SectionKind::Artists {
                        parse::genre_artists(&value, page)
                    } else {
                        parse::genre_playlists(&value, page)
                    })
                }
                (View::Label(id), SectionKind::Albums | SectionKind::Artists) => {
                    let tail = if kind == SectionKind::Albums { "albums" } else { "artists" };
                    let paging = [("page", number.as_str()), ("pageSize", "100")];
                    Ok(parse::label_more(&self.get(&format!("labels/{id}/{tail}"), &paging).await?, kind))
                }
                (View::ForYou, SectionKind::NewReleases) => {
                    let ids = parse::landing_ids(&self.get("landing3/new-releases", &[]).await?, "newReleases");
                    let (ids, next) = parse::page_of(&ids, page);
                    Ok(Paged { items: self.fetch_albums(&ids).await?, next })
                }
                (View::ForYou, SectionKind::NewPlaylists) => {
                    let keys = parse::landing_playlists(&self.get("landing3/new-playlists", &[]).await?);
                    let (keys, next) = parse::page_of(&keys, page);
                    let items = self.fetch_playlists(&keys).await?.into_iter().map(Item::Playlist).collect();
                    Ok(Paged { items, next })
                }
                (View::Podcasts, SectionKind::Podcasts) => {
                    let ids = parse::landing_ids(&self.get("landing3/podcasts", &[]).await?, "podcasts");
                    let (ids, next) = parse::page_of(&ids, page);
                    Ok(Paged { items: self.fetch_albums(&ids).await?, next })
                }
                (View::Genre(id), SectionKind::Albums | SectionKind::GenreReleases) => {
                    let sort = if kind == SectionKind::Albums { "popular" } else { "new" };
                    let offset = (page * parse::GENRE_PAGE).to_string();
                    let value = self
                        .get(&format!("metatags/{id}/albums"), &[("sortBy", sort), ("offset", offset.as_str())])
                        .await?;
                    Ok(parse::genre_more(&value, page))
                }
                _ => Err(Error::Unsupported),
            }
        })
    }

    fn trailer(&self, target: &Target) -> Result<Vec<Track>> {
        let path = match target {
            Target::Album(id) => format!("albums/{id}/trailer"),
            Target::Artist(id) => format!("artists/{id}/trailer"),
            Target::Playlist(key) => format!("users/{}/playlists/{}/trailer", key.owner, key.id),
            Target::Track(track) => format!("tracks/{}/trailer", track.id),
            Target::Wave(_) => return Err(Error::Unsupported),
        };
        let tracks = parse::trailer(&tactus_net::block_on(self.get(&path, &[]))?);
        if tracks.is_empty() {
            return Err(Error::NotFound(path));
        }
        Ok(tracks)
    }

    fn continue_listening(&self) -> Result<Option<Track>> {
        let value = tactus_net::block_on(self.get("landing-blocks/non-music/continue-listen", &[("type", "ALL")]))?;
        Ok(parse::continue_listening(&value))
    }

    fn wheel(&self) -> Result<Vec<Station>> {
        let body = json!({ "context": { "type": "EMPTY" }, "feedbacks": [] });
        Ok(parse::wheel(&tactus_net::block_on(self.post_json("wheel/new", &body))?))
    }

    fn recap(&self) -> Result<Vec<String>> {
        let request = self.http.get(url("recap-slides/user")).header("X-Yandex-Music-Client", RECAP_CLIENT);
        Ok(parse::recap(&tactus_net::block_on(send(request))?))
    }

    fn clear_search_history(&self) -> Result<()> {
        tactus_net::block_on(async {
            // The service clears the history on a GET.
            self.get(&format!("users/{}/search-history/clear", self.uid().await?), &[]).await.map(drop)
        })
    }

    fn concert_locations(&self) -> Result<Vec<ConcertLocation>> {
        Ok(parse::concert_locations(&tactus_net::block_on(self.get("concerts/locations", &[]))?))
    }

    fn tracks(&self, ids: &[String]) -> Result<Vec<Track>> {
        tactus_net::block_on(self.fetch_tracks(ids))
    }

    fn suggestions(&self, part: &str) -> Result<Suggestions> {
        Ok(parse::suggestions(&tactus_net::block_on(self.get("search/suggest", &[("part", part)]))?))
    }

    fn track_info(&self, id: &str) -> Result<TrackInfo> {
        tactus_net::block_on(async {
            let (full, credits, disclaimer) = tokio::join!(
                self.get(&format!("tracks/{id}/full-info"), &[]),
                self.get(&format!("tracks/{id}/credits"), &[]),
                self.get(&format!("tracks/{id}/disclaimer"), &[]),
            );
            let mut info = parse::track_info(&full?).ok_or_else(|| Error::NotFound(id.to_owned()))?;
            info.credits = credits.map_or_default(|value| parse::credits(&value));
            info.disclaimer = disclaimer.map_or_default(|value| parse::disclaimer(&value));
            Ok(info)
        })
    }

    fn lyrics(&self, id: &str) -> Result<Option<Lyrics>> {
        tactus_net::block_on(async {
            match self.lyrics_text(id, "LRC").await {
                Ok(Some(lyrics)) => Ok(Some(lyrics)),
                _ => Ok(self.lyrics_text(id, "TEXT").await.ok().flatten()),
            }
        })
    }

    fn find_playlist(&self, link: &PlaylistLink) -> Result<PlaylistKey> {
        let path = match link {
            PlaylistLink::Owner { owner, kind } => format!("users/{owner}/playlists/{kind}"),
            PlaylistLink::Shared(id) => format!("playlist/{id}"),
        };
        let value = tactus_net::block_on(self.get(&path, &[]))?;
        parse::playlist_key(parse::result(&value)).ok_or(Error::NotFound(path))
    }
}
