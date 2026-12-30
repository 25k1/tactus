use super::*;

impl Player {
    pub fn page(&self, view: &View) -> Option<&PageState> {
        self.accounts.active.pages.get(view)
    }

    fn notice_new_episodes(&mut self) {
        let Some(PageState::Ready(page)) = self.accounts.active.pages.get(&View::Podcasts) else {
            return;
        };
        let episodes: Vec<Track> = page
            .sections
            .iter()
            .filter(|section| section.kind == SectionKind::NewEpisodes)
            .flat_map(Section::tracks)
            .cloned()
            .collect();
        let unseen = self.accounts.active.session.unseen_episodes(&episodes);
        if self.settings.episode_notifications && !unseen.is_empty() {
            self.emit(Event::NewEpisodes(unseen));
        }
    }

    pub(super) fn poll_episodes(&mut self) {
        let due = self.last_episode_check.is_none_or(|checked| checked.elapsed() >= EPISODE_CHECK_INTERVAL);
        if self.settings.episode_notifications && self.is_signed_in() && due {
            self.last_episode_check = Some(Instant::now());
            self.load(&View::Podcasts, true);
        }
    }

    pub fn is_played(&self, track: &Track) -> bool {
        track.episode && self.accounts.active.session.played.contains(&track.id)
    }

    pub fn set_played(&mut self, tracks: &[Track], played: bool) {
        let episodes: Vec<&Track> = tracks.iter().filter(|track| track.episode).collect();
        if episodes.is_empty() {
            return;
        }
        for track in &episodes {
            self.accounts.active.session.set_played(&track.id, played);
            let target = Target::Track((*track).clone());
            self.quiet(move |service| service.set_finished(&target, played));
        }
        self.emit(Event::Library);
        self.notice(Notice::Played { count: episodes.len(), played });
    }

    pub fn continue_listening(&mut self) {
        self.request(
            |service| service.continue_listening(),
            |player, last| match last {
                Some(track) if !track.album_id.is_empty() => player.continue_in_album(track),
                Some(track) => player.play_tracks(vec![track], 0, PlayContext::default()),
                None => player.notice(Notice::NothingToContinue),
            },
        );
    }

    fn continue_in_album(&mut self, track: Track) {
        let view = View::Album(track.album_id.clone());
        self.with_page(view.clone(), move |player, page| {
            let tracks = page.tracks();
            let context = PlayContext::of_view(&view, page.title.clone());
            match tracks.iter().position(|candidate| candidate.id == track.id) {
                Some(index) => player.play_tracks(tracks, index, context),
                None => player.play_tracks(vec![track], 0, context),
            }
        });
    }

    pub(super) fn sync_progress(&mut self) {
        let since = self.accounts.active.session.progress_stamp.clone();
        self.spawn(
            move |service| service.sync_progress(&since),
            |player, result| match result {
                Ok(sync) => {
                    let session = &mut player.accounts.active.session;
                    session.apply_progress(&sync.streams);
                    session.progress_stamp = sync.stamp;
                    player.emit(Event::Library);
                }
                Err(Error::Unsupported) => {}
                Err(error) => log::warn(format_args!("progress sync: {error}")),
            },
        );
    }

    pub fn set_hide_played(&mut self, hide: bool) {
        self.update_settings(|settings| settings.hide_played = hide);
        self.emit(Event::Library);
    }

    pub fn searches(&self) -> &[String] {
        &self.accounts.active.session.searches
    }

    pub fn has_search_history(&self) -> bool {
        self.capabilities().contains(Capabilities::SEARCH_HISTORY)
    }

    /// Forgets the typed searches and, when the service keeps one, its history of opened results.
    pub fn clear_searches(&mut self) {
        self.accounts.active.session.searches.clear();
        self.emit(Event::Searches);
        if !self.has_search_history() {
            return;
        }
        self.request(
            |service| service.clear_search_history(),
            |player, ()| {
                player.notice(Notice::SearchHistoryCleared);
                if player.accounts.active.pages.contains_key(&View::SearchHistory) {
                    player.load(&View::SearchHistory, true);
                }
            },
        );
    }

    pub fn load(&mut self, view: &View, force: bool) {
        if let View::Search(query) = view {
            self.accounts.active.session.remember_search(query);
            self.emit(Event::Searches);
        }
        if !force && matches!(self.accounts.active.pages.get(view), Some(PageState::Ready(_) | PageState::Loading)) {
            return;
        }
        self.accounts.active.pages.insert(view.clone(), PageState::Loading);
        self.emit(Event::Page(view.clone()));
        let key = view.clone();
        let target = view.clone();
        self.spawn(
            move |service| service.page(&key),
            move |player, result| {
                let state = match result {
                    Ok(page) => PageState::Ready(page),
                    Err(error) => {
                        let failure = error.failure();
                        player.fail(error);
                        PageState::Failed(failure)
                    }
                };
                if let (View::Search(_), PageState::Ready(page)) = (&target, &state) {
                    let count = page.sections.iter().skip(1).map(|section| section.items.len()).sum();
                    player.notice(Notice::SearchResults(count));
                }
                player.accounts.active.pages.insert(target.clone(), state);
                if target == View::Podcasts {
                    player.notice_new_episodes();
                }
                player.emit(Event::Page(target));
            },
        );
    }

    pub fn has_more(&self, view: &View, section: usize) -> bool {
        matches!(self.accounts.active.pages.get(view), Some(PageState::Ready(page)) if page.sections.get(section).is_some_and(|section| section.more.is_some()))
    }

    pub fn load_more(&mut self, view: &View, section: usize) {
        let Some(PageState::Ready(page)) = self.accounts.active.pages.get(view) else {
            return;
        };
        let Some((kind, next)) = page.sections.get(section).and_then(|found| Some((found.kind, found.more?))) else {
            return;
        };
        if !self.loading_more.insert((view.clone(), section)) {
            return;
        }
        let (key, target) = (view.clone(), view.clone());
        self.spawn(
            move |service| service.more(&key, kind, next),
            move |player, result| {
                player.loading_more.remove(&(target.clone(), section));
                let paged = match result {
                    Ok(paged) => paged,
                    Err(error) => return player.fail(error),
                };
                let Some(PageState::Ready(page)) = player.accounts.active.pages.get_mut(&target) else {
                    return;
                };
                let Some(found) = page.sections.get_mut(section) else {
                    return;
                };
                let added = found.extend(paged);
                let exhausted = found.more.is_none();
                player.emit(Event::Page(target.clone()));
                match added {
                    0 if !exhausted => player.load_more(&target, section),
                    0 => {}
                    count => player.notice(Notice::MoreLoaded(count)),
                }
            },
        );
    }

    pub(super) fn reload(&mut self, view: &View) {
        if self.accounts.active.pages.contains_key(view) {
            self.load(view, true);
        }
    }

    pub(super) fn with_page(&mut self, view: View, then: impl FnOnce(&mut Player, Page) + Send + 'static) {
        if let Some(PageState::Ready(page)) = self.accounts.active.pages.get(&view) {
            let page = page.clone();
            return then(self, page);
        }
        let key = view.clone();
        self.request(
            move |service| service.page(&key),
            move |player, page| {
                player.accounts.active.pages.insert(view.clone(), PageState::Ready(page.clone()));
                player.emit(Event::Page(view));
                then(player, page);
            },
        );
    }

    pub fn suggest(&mut self, text: &str) {
        let text = text.trim().to_owned();
        if text.is_empty() {
            return;
        }
        let query = text.clone();
        self.spawn(
            move |service| service.suggestions(&query),
            move |player, result| {
                if let Ok(suggestions) = result {
                    player.emit(Event::Suggestions(text, suggestions));
                }
            },
        );
    }

    pub fn open_playlist_link(&mut self, link: tactus_api::PlaylistLink) {
        self.request(
            move |service| service.find_playlist(&link),
            |player, key| player.emit(Event::Open(View::Playlist(key))),
        );
    }

    pub fn join_playlist(&mut self, link: tactus_api::PlaylistLink, token: String) {
        self.request(
            move |service| {
                let key = service.find_playlist(&link)?;
                service.join_collective(&key.owner, &token)?;
                Ok(key)
            },
            |player, key| {
                player.notice(Notice::JoinedPlaylist);
                player.refresh_playlists();
                player.emit(Event::Open(View::Playlist(key)));
            },
        );
    }

    pub fn play_trailer(&mut self, target: Target) {
        self.request(
            move |service| service.trailer(&target),
            |player, tracks| player.play_tracks(tracks, 0, PlayContext::various("trailer")),
        );
    }

    pub fn request_concert_locations(&mut self) {
        self.request(
            |service| service.concert_locations(),
            |player, locations| {
                player.emit(Event::ConcertLocations(locations));
            },
        );
    }

    pub fn concert_location(&self) -> &str {
        self.settings.concert_location.as_ref().map_or("", |location| location.id.as_str())
    }

    pub fn set_concert_location(&mut self, location: Option<tactus_api::ConcertLocation>) {
        self.update_settings(|settings| settings.concert_location = location);
    }

    pub fn request_recap(&mut self) {
        self.request(
            |service| service.recap(),
            |player, recap| {
                if recap.is_empty() {
                    player.notice(Notice::NoRecap);
                } else {
                    player.emit(Event::Recap(recap));
                }
            },
        );
    }

    pub fn request_track_info(&mut self, track: &Track) {
        let id = track.id.clone();
        self.request(
            move |service| service.track_info(&id),
            |player, info| player.emit(Event::TrackInfo(Box::new(info))),
        );
    }
}
