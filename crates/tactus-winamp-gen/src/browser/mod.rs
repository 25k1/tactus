mod form;
mod pages;
mod window;

pub(crate) use window::{close, deliver, show};

pub(crate) fn account_changed() {
    deliver(Browser::account_changed);
}

/// Opens the browser on `view`, starting it first when it is closed.
pub(crate) fn show_view(view: View, title: String) {
    if window::is_open() {
        deliver(move |browser| browser.open(view, title, true));
    } else {
        *PENDING.guard() = Some((view, title));
    }
    show();
}

use crate::actions;
use crate::downloads::Collection;
use crate::queue::{self, Placement};
use crate::session::Session;
use crate::wave;
use form::*;
use pages::{Navigation, PLACES};
use std::sync::Mutex;
use tactus_api::error::{Error, Result};
use tactus_api::sync::Guard;
use tactus_api::{Destination, Item, Playlist, PlaylistEdit, Relation, Station, Target, Track, View, is_live};
use tactus_stream::download;
use tactus_winamp::text::{self, text, text_with};
use tactus_winamp::ui::controls;
use tactus_winamp::{speech, tracks};
use windows_sys::Win32::Foundation::{HWND, LPARAM};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{GetFocus, IsWindowEnabled};

type Menu = (HWND, Vec<(u16, String)>, (i32, i32));

/// The pages of the last closed browser window and the account they belong to, shown again when it reopens.
static LAST: Mutex<Option<(Option<String>, Navigation)>> = Mutex::new(None);

/// A page asked for while the browser was closed, opened instead of the last pages when it starts.
static PENDING: Mutex<Option<(View, String)>> = Mutex::new(None);

pub(crate) struct Browser {
    session: &'static Session,
    form: Form,
    navigation: Navigation,
    shown: Vec<usize>,
    focus_list: bool,
    /// The listener's own playlists, offered by Add to playlist until one is chosen.
    playlists: Vec<Playlist>,
}

impl Browser {
    fn new(window: HWND, session: &'static Session) -> Self {
        let places: Vec<String> = PLACES.iter().map(|(key, _)| text(key)).collect();
        Self {
            session,
            form: Form::new(window, &places),
            navigation: Navigation::default(),
            shown: Vec::new(),
            focus_list: false,
            playlists: Vec::new(),
        }
    }

    fn start(&mut self) {
        self.form.layout();
        self.render();
        if self.session.connection.signed_in() {
            self.show_signed_in();
        } else {
            self.show_signed_out();
        }
    }

    fn show_signed_in(&mut self) {
        self.show_account();
        self.session.refresh(|| deliver(Browser::show_account));
        let pending = PENDING.guard().take();
        if let Some((view, title)) = pending {
            self.open(view, title, true);
            return controls::focus(self.form.list.control);
        }
        let account = self.session.account_name();
        let last = LAST.guard().take();
        if let Some((_, navigation)) = last.filter(|(owner, last)| *owner == account && last.current().is_some()) {
            self.navigation = navigation;
            if let Some(place) = self.navigation.place() {
                controls::select(self.form.places.control, place);
            }
            self.render();
            controls::focus(self.form.list.control);
        } else {
            self.open_selected_place();
            controls::focus(self.form.places.control);
        }
    }

    pub(super) fn save(&mut self) {
        *LAST.guard() = Some((self.session.account_name(), std::mem::take(&mut self.navigation)));
    }

    /// The selected item, unless the filter hides it.
    fn item(&self) -> Option<&Item> {
        let index = self.navigation.current()?.item;
        self.shown.contains(&index).then(|| self.navigation.item()).flatten()
    }

    /// The list row of the selected item, which the filter can move.
    fn selected_row(&self) -> usize {
        let item = self.navigation.current().map_or(0, |place| place.item);
        self.shown.iter().position(|index| *index == item).unwrap_or(0)
    }

    fn account_changed(&mut self) {
        if self.session.connection.signed_in() {
            return self.show_signed_in();
        }
        self.navigation.clear();
        LAST.guard().take();
        self.render();
        self.show_signed_out();
    }

    fn show_signed_out(&mut self) {
        self.set_status(&text("winamp-browser-signed-out"), false);
        controls::focus(self.form.settings);
    }

    fn background<T: Send + 'static>(
        &self,
        work: impl FnOnce(&'static Session) -> Result<T> + Send + 'static,
        done: impl FnOnce(&mut Browser, Result<T>) + Send + 'static,
    ) {
        let session = self.session;
        tactus_net::spawn_blocking(move || {
            let result = work(session);
            deliver(move |browser| done(browser, result));
        });
    }

    fn report<T>(&self, result: Result<T>) -> Option<T> {
        result.map_err(|error| self.fail(&error)).ok()
    }

    fn set_status(&self, message: &str, speak: bool) {
        controls::set_text(self.form.status.control, message);
        if speak {
            speech::say(message);
        }
    }

    fn fail(&self, error: &Error) {
        tactus_winamp::log::write(error);
        self.set_status(&text::error(error), true);
    }

    fn show_account(&mut self) {
        if let Some(name) = self.session.account_name() {
            self.set_status(&text_with("status-signed-in", &[("name", &name)]), false);
        }
    }

    fn focus_search(&mut self) {
        controls::focus(self.form.search.control);
    }

    fn render(&mut self) {
        let place = self.navigation.current();
        let names = place.and_then(|place| place.page.as_ref()).map_or_default(pages::section_names);
        controls::fill_combo(self.form.section.control, &names, place.map_or(0, |place| place.section));
        let title = match place {
            Some(place) => format!("{} — {}", place.title, text("winamp-title")),
            None => text("winamp-title"),
        };
        controls::set_text(self.form.window, &title);
        self.fill_items();
    }

    fn fill_items(&mut self) {
        let filter = controls::text(self.form.filter.control);
        self.shown = self.navigation.section().map_or_default(|section| pages::matching(&section.items, &filter));
        let rows = self
            .navigation
            .section()
            .map_or_default(|section| self.shown.iter().map(|index| pages::row(&section.items[*index])).collect());
        let item = self.navigation.current().map_or(0, |place| place.item);
        let selected = self.shown.iter().position(|index| *index == item).unwrap_or_else(|| {
            if let Some(&first) = self.shown.first() {
                self.navigation.select_item(first);
            }
            0
        });
        controls::fill_list(self.form.list.control, rows, selected);
        self.update_buttons();
    }

    pub(super) fn filter_changed(&mut self) {
        self.fill_items();
    }

    pub(super) fn focus_filter(&mut self) {
        controls::focus(self.form.filter.control);
    }

    fn clear_filter(&self) {
        controls::set_text(self.form.filter.control, "");
    }

    pub(super) fn recent_menu(&self) -> Option<Menu> {
        let places = self.navigation.recent();
        if places.is_empty() {
            speech::say(text("recent-places-empty"));
            return None;
        }
        let items = places.into_iter().zip(1..).map(|((_, title), id)| (id, title)).collect();
        let point = controls::row_point(self.form.list.control, self.selected_row());
        Some((self.form.window, items, point))
    }

    pub(super) fn open_recent(&mut self, id: u16) {
        if let Some((view, title)) = self.navigation.recent().into_iter().nth(usize::from(id).saturating_sub(1)) {
            self.open(view, title, false);
        }
    }

    fn update_buttons(&self) {
        let item = self.item();
        let target = item.and_then(Item::target);
        let has = |relation| target.as_ref().is_some_and(|target| self.session.state().library.has(target, relation));
        let station = matches!(item, Some(Item::Station(_)));
        let playable = item.is_some_and(|item| item.track().is_some() || station || View::of(item).is_some());
        let states = [
            (PLAY, playable),
            (ENQUEUE, playable && !station),
            (NEXT, playable && !station),
            (OPEN, item.is_some() && !station),
            (RADIO, item.and_then(Item::seed).is_some()),
            (LIKE, target.as_ref().is_some_and(|target| !matches!(target, Target::Wave(_)))),
            (DISLIKE, matches!(item, Some(Item::Track(_) | Item::Artist(_)))),
            (ADD_TO_PLAYLIST, matches!(item, Some(Item::Track(_) | Item::Album(_) | Item::Playlist(_)))),
            (MORE, self.navigation.section().is_some_and(|section| section.more.is_some())),
            (BACK, self.navigation.can_go_back()),
            (ABOUT, self.description().is_some()),
            (WAVE, self.session.connection.signed_in()),
        ];
        for (id, enabled) in states {
            controls::enable(self.form.button(id), enabled);
        }
        let labels = [
            (LIKE, has(Relation::Like), "winamp-unlike-item", "winamp-like-item"),
            (DISLIKE, has(Relation::Dislike), "winamp-undislike", "winamp-dislike"),
        ];
        for (id, on, undo, apply) in labels {
            controls::set_text(self.form.button(id), &text(if on { undo } else { apply }));
        }
    }

    /// What the open page says about itself, such as an artist's biography.
    fn description(&self) -> Option<&str> {
        let page = self.navigation.current()?.page.as_ref()?;
        Some(page.description.trim()).filter(|description| !description.is_empty())
    }

    pub(super) fn about(&self) -> Option<(HWND, String, String)> {
        Some((self.form.window, self.navigation.title(), self.description()?.to_owned()))
    }

    fn open(&mut self, view: View, title: String, root: bool) {
        self.clear_filter();
        let ticket = if root {
            self.navigation.root(view.clone(), title.clone())
        } else {
            self.navigation.push(view.clone(), title.clone())
        };
        // SAFETY: GetFocus takes no arguments.
        self.focus_list = !root || unsafe { GetFocus() } == self.form.list.control;
        self.render();
        self.set_status(&text_with("page-loading", &[("title", &title)]), false);
        let requested = view.clone();
        self.background(
            move |session| session.service()?.page(&requested),
            move |browser, result| browser.loaded(ticket, &view, result),
        );
    }

    fn loaded(&mut self, ticket: u64, view: &View, result: Result<tactus_api::Page>) {
        if !self.navigation.awaits(ticket, view) {
            return;
        }
        let page = match result {
            Ok(page) => page,
            Err(error) => {
                let title = self.navigation.title();
                let message = text_with("page-failed", &[("title", &title), ("error", &text::error(&error))]);
                return self.set_status(&message, true);
            }
        };
        let total = page.sections.iter().map(|section| section.items.len() as u64).sum::<u64>();
        let sections = page.sections.iter().filter(|section| !section.items.is_empty()).count() as u64;
        let results = matches!(view, View::Search(_)).then_some(total);
        self.navigation.loaded(ticket, view, page);
        self.render();
        if let Some(count) = results {
            speech::say(text::text_count("notice-search-results", count));
        }
        let focus_list = std::mem::take(&mut self.focus_list);
        match self.navigation.section() {
            None => self.set_status(&text_with("page-empty", &[("title", &self.navigation.title())]), true),
            Some(_) if focus_list || results.is_some() => self.show_account(),
            Some(section) => {
                let title = self.navigation.title();
                let message = if sections > 1 {
                    let counts = [("count", total), ("sections", sections)];
                    text::text_counts("page-loaded-sections", &counts, &[("title", &title)])
                } else {
                    text::text_count_with("page-loaded", section.items.len() as u64, &[("title", &title)])
                };
                self.set_status(&message, true);
            }
        }
        if focus_list {
            controls::focus(self.form.list.control);
        }
    }

    pub(super) fn place_highlighted(&mut self) {
        self.navigation.abandon();
    }

    fn open_selected_place(&mut self) {
        if !self.session.connection.signed_in() {
            return;
        }
        let index = controls::combo_selection(self.form.places.control).unwrap_or(0).min(PLACES.len() - 1);
        let (key, view) = &PLACES[index];
        self.open(view.clone(), text(key), true);
    }

    fn refresh(&mut self) {
        if let Some(place) = self.navigation.current().cloned() {
            self.navigation.back();
            let root = self.navigation.current().is_none_or(|current| current.view == place.view);
            self.open(place.view, place.title, root);
        }
    }

    fn section_changed(&mut self) {
        if let Some(index) = controls::combo_selection(self.form.section.control) {
            self.navigation.select_section(index);
            self.fill_items();
        }
    }

    fn item_changed(&mut self, row: usize) {
        if let Some(&index) = self.shown.get(row) {
            self.navigation.select_item(index);
        }
        self.update_buttons();
    }

    fn enter(&mut self) {
        // SAFETY: GetFocus takes no arguments.
        let focus = unsafe { GetFocus() };
        if focus == self.form.search.control {
            self.search();
        } else if focus == self.form.list.control {
            self.activate();
        } else if focus == self.form.places.control {
            window::cancel_place_timer(self.form.window);
            self.open_selected_place();
        } else {
            window::click(self.form.window, focus);
        }
    }

    fn search(&mut self) {
        let query = controls::text(self.form.search.control).trim().to_owned();
        if query.is_empty() || !self.session.connection.signed_in() {
            return;
        }
        match tactus_yandex::destination(&query) {
            Some(Destination::View(view)) => self.open(view, query, true),
            Some(Destination::Playlist(link) | Destination::Join { playlist: link, .. }) => self.background(
                move |session| session.service()?.find_playlist(&link),
                move |browser, result| {
                    if let Some(key) = browser.report(result) {
                        browser.open(View::Playlist(key), query, true);
                    }
                },
            ),
            Some(Destination::FmStation { station, stream }) => self.background(
                move |session| {
                    let page = session.service()?.page(&View::FmRadio)?;
                    tactus_api::fm_station(&page, &station, stream.as_deref()).ok_or(Error::NotFound(station))
                },
                |browser, result| {
                    if let Some(station) = browser.report(result) {
                        browser.play_live(station, Placement::Replace(0));
                    }
                },
            ),
            None => self.open(View::Search(query.clone()), query, true),
        }
    }

    fn activate(&mut self) {
        match self.default_action() {
            PLAY => self.put(Placement::Replace(0)),
            _ => self.open_item(),
        }
    }

    fn button(&mut self, id: u16) {
        match id {
            SEARCH => self.search(),
            PLAY => self.put(Placement::Replace(0)),
            ENQUEUE => self.put(Placement::Append),
            NEXT => self.put(Placement::Next),
            OPEN => self.open_item(),
            RADIO => self.radio(),
            LIKE => self.relation(Relation::Like),
            DISLIKE => self.relation(Relation::Dislike),
            ADD_TO_PLAYLIST => self.choose_playlist(),
            COPY_LINK => self.copy_link(),
            PIN => self.pin(),
            PRESAVE => self.presave(),
            DOWNLOAD => self.download(),
            DOWNLOAD_LIST => self.download_list(),
            MORE => self.more(),
            BACK => self.back(),
            WAVE => actions::my_wave(),
            _ => {}
        }
    }

    fn menu(&self, control: HWND, position: LPARAM) -> Option<Menu> {
        let list = self.form.list.control;
        if control != list || self.item().is_none() {
            return None;
        }
        let point = if position == -1 {
            controls::row_point(list, self.selected_row())
        } else {
            (i32::from((position & 0xffff) as i16), i32::from(((position >> 16) & 0xffff) as i16))
        };
        let items = ITEM_ACTIONS
            .iter()
            .map(|(id, _)| (*id, self.form.button(*id)))
            // SAFETY: user32 validates the handle.
            .filter(|(_, button)| unsafe { IsWindowEnabled(*button) } != 0)
            .map(|(id, button)| {
                let label = text::plain(&controls::text(button));
                (id, if id == self.default_action() { format!("{label}\tEnter") } else { label })
            })
            .chain(self.menu_actions().into_iter().map(|(id, key)| (id, text::plain(&text(key)))))
            .collect();
        Some((self.form.window, items, point))
    }

    /// The actions only the context menu offers, with their label keys.
    fn menu_actions(&self) -> Vec<(u16, &'static str)> {
        let Some(item) = self.item() else {
            return Vec::new();
        };
        let library = &self.session.state().library;
        let mut actions = Vec::new();
        if tracks::item_link(item).is_some() {
            actions.push((COPY_LINK, "menu-copy-link"));
        }
        if matches!(item, Item::Track(_) | Item::Album(_) | Item::Playlist(_)) {
            actions.push((DOWNLOAD, "action-download"));
        }
        if self.navigation.section().is_some_and(|section| section.tracks().nth(1).is_some()) {
            actions.push((DOWNLOAD_LIST, "winamp-download-list"));
        }
        if let Some(target) = item.target() {
            actions.push((PIN, if library.is_pinned(&target) { "action-unpin" } else { "action-pin" }));
        }
        if let Item::Album(album) = item
            && (album.upcoming || library.presaved.contains(&album.id))
        {
            let presaved = library.presaved.contains(&album.id);
            actions.push((PRESAVE, if presaved { "action-remove-presave" } else { "action-presave" }));
        }
        actions
    }

    fn download(&mut self) {
        let Some(item) = self.item().cloned() else {
            return;
        };
        let collection = match View::of(&item) {
            Some(view) => {
                let (kind, key) = download::collection(&view, None);
                Collection { kind, key, title: text::title(&item) }
            }
            None => Collection::tracks(),
        };
        self.background(
            move |session| crate::downloads::start(session, collection, item_tracks(&session.service()?, &item)?),
            Browser::finished,
        );
    }

    fn download_list(&mut self) {
        let (Some(place), Some(section)) = (self.navigation.current(), self.navigation.section()) else {
            return;
        };
        let tracks: Vec<Track> = section.tracks().cloned().collect();
        let (kind, key) = download::collection(&place.view, Some(section.kind));
        let title = match (kind, key.as_str()) {
            (download::Kind::Tracks, _) => String::new(),
            (_, download::LIKED) => text("download-liked-title"),
            _ => self.navigation.title(),
        };
        let collection = Collection { kind, key, title };
        self.background(move |session| crate::downloads::start(session, collection, tracks), Browser::finished);
    }

    fn copy_link(&self) {
        if let Some(link) = self.item().and_then(tracks::item_link) {
            controls::copy(self.form.window, &link);
            speech::say(text("notice-link-copied"));
        }
    }

    fn pin(&mut self) {
        let Some(item) = self.item().cloned() else {
            return;
        };
        let Some(target) = item.target() else {
            return;
        };
        let on = !self.session.state().library.is_pinned(&target);
        self.background(
            move |session| {
                session.service()?.set_pin(&target, on)?;
                session.state().library.set_pinned(&item, on);
                Ok(on)
            },
            |browser, result| {
                if let Some(on) = browser.report(result) {
                    browser.set_status(&text(if on { "notice-pinned" } else { "notice-unpinned" }), true);
                }
            },
        );
    }

    fn presave(&mut self) {
        let Some(Item::Album(album)) = self.item() else {
            return;
        };
        let id = album.id.clone();
        let on = !self.session.state().library.presaved.contains(&id);
        self.background(
            move |session| {
                session.service()?.set_presave(&id, on)?;
                let presaved = &mut session.state().library.presaved;
                if on {
                    presaved.insert(id);
                } else {
                    presaved.remove(&id);
                }
                Ok(on)
            },
            |browser, result| {
                if let Some(on) = browser.report(result) {
                    browser.set_status(&text(if on { "notice-presaved" } else { "notice-presave-removed" }), true);
                }
            },
        );
    }

    fn put(&mut self, placement: Placement) {
        let Some(item) = self.item().cloned() else {
            return;
        };
        match item {
            Item::Station(station) if is_live(&station.seed) => self.play_live(station, placement),
            Item::Station(station) => wave::start(vec![station.seed]),
            Item::Track(track) => {
                let (tracks, placement) = match placement {
                    Placement::Replace(_) => {
                        let (tracks, start) = self.navigation.tracks_from_selection(&self.shown);
                        (tracks, Placement::Replace(start))
                    }
                    other => (vec![track], other),
                };
                self.background(move |session| queue::put(session, &tracks, placement), Browser::finished);
            }
            item => {
                let Some(view) = View::of(&item) else {
                    return;
                };
                self.background(
                    move |session| queue::put(session, &session.service()?.page(&view)?.tracks(), placement),
                    Browser::finished,
                );
            }
        }
    }

    fn play_live(&mut self, station: Station, placement: Placement) {
        let placement = if matches!(placement, Placement::Replace(_)) { Placement::Replace(0) } else { placement };
        let track = Track { id: station.seed, title: station.name, artist: station.category, ..Track::default() };
        self.background(move |session| queue::put(session, &[track], placement), Browser::finished);
    }

    fn finished(&mut self, result: Result<()>) {
        self.report(result);
    }

    fn open_item(&mut self) {
        let Some(item) = self.item().cloned() else {
            return;
        };
        match &item {
            Item::Track(track) => self.open(View::Track(track.id.clone()), track.full_title(), false),
            Item::Link(link) => controls::open_url(&link.url),
            Item::Concert(concert) => controls::open_url(&concert.url),
            item => {
                if let Some(view) = View::of(item) {
                    self.open(view, text::title(item), false);
                }
            }
        }
    }

    fn radio(&mut self) {
        match self.item().cloned() {
            Some(Item::Station(station)) if is_live(&station.seed) => {
                self.play_live(station, Placement::Replace(0));
            }
            Some(item) => {
                if let Some(seed) = item.seed() {
                    wave::start(vec![seed]);
                }
            }
            None => {}
        }
    }

    fn relation(&mut self, relation: Relation) {
        let Some(target) = self.item().and_then(Item::target) else {
            return;
        };
        self.background(
            move |session| actions::toggle(session, &target, relation),
            |browser, result| {
                browser.report(result);
                browser.update_buttons();
            },
        );
    }

    fn more(&mut self) {
        let (Some(place), Some(section)) = (self.navigation.current(), self.navigation.section()) else {
            return;
        };
        let Some(page) = section.more else {
            return;
        };
        let (view, kind) = (place.view.clone(), section.kind);
        let requested = view.clone();
        self.background(
            move |session| session.service()?.more(&requested, kind, page),
            move |browser, result| {
                if let Some(paged) = browser.report(result) {
                    let added = browser.navigation.extend(&view, kind, paged);
                    browser.render();
                    speech::say(text::text_count("tracks-count", added as u64));
                }
            },
        );
    }

    fn back(&mut self) {
        if self.navigation.back() {
            self.clear_filter();
            self.render();
            controls::focus(self.form.list.control);
        }
    }

    fn forward(&mut self) {
        if self.navigation.forward() {
            self.clear_filter();
            self.render();
            controls::focus(self.form.list.control);
        }
    }

    /// What Enter and a double click do on the selected item.
    fn default_action(&self) -> u16 {
        match self.item() {
            Some(Item::Track(_) | Item::Station(_)) => PLAY,
            _ => OPEN,
        }
    }

    fn choose_playlist(&mut self) {
        self.background(
            |session| {
                let owner = session.state().account.as_ref().map_or_default(|account| account.id.clone());
                let playlists = session.service()?.playlists()?;
                Ok(own_playlists(playlists, &owner))
            },
            |browser, result| {
                let Some(playlists) = browser.report(result) else {
                    return;
                };
                if playlists.is_empty() {
                    return speech::say(text("winamp-no-playlists"));
                }
                browser.playlists = playlists;
                window::ask_for_playlist(browser.form.window);
            },
        );
    }

    pub(super) fn playlist_menu(&self) -> Option<Menu> {
        if self.playlists.is_empty() {
            return None;
        }
        let items = self.playlists.iter().zip(1..).map(|(playlist, id)| (id, playlist.title.clone())).collect();
        let point = controls::row_point(self.form.list.control, self.selected_row());
        Some((self.form.window, items, point))
    }

    pub(super) fn add_to_playlist(&mut self, chosen: Option<u16>) {
        let playlists = std::mem::take(&mut self.playlists);
        let Some(playlist) = chosen.and_then(|id| playlists.into_iter().nth(usize::from(id).checked_sub(1)?)) else {
            return;
        };
        let Some(item) = self.item().cloned() else {
            return;
        };
        self.background(
            move |session| {
                let service = session.service()?;
                let tracks = item_tracks(&service, &item)?;
                let count = tracks.len() as u64;
                service.edit_playlist(&playlist.key, &PlaylistEdit::Insert { at: playlist.track_count, tracks })?;
                Ok(text::text_count_with("notice-added-to-playlist", count, &[("title", &playlist.title)]))
            },
            |browser, result| {
                if let Some(message) = browser.report(result) {
                    browser.set_status(&message, true);
                }
            },
        );
    }
}

/// The tracks an item stands for: itself, or the tracks on its page.
fn item_tracks(service: &tactus_api::Service, item: &Item) -> Result<Vec<Track>> {
    match item {
        Item::Track(track) => Ok(vec![track.clone()]),
        item => View::of(item).map_or(Ok(Vec::new()), |view| service.page(&view).map(|page| page.tracks())),
    }
}

/// The playlists the account can add tracks to, which are the ones it owns.
fn own_playlists(playlists: Vec<Playlist>, owner: &str) -> Vec<Playlist> {
    playlists.into_iter().filter(|playlist| !owner.is_empty() && playlist.key.owner == owner).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use tactus_api::PlaylistKey;

    fn playlist(owner: &str) -> Playlist {
        Playlist { key: PlaylistKey { owner: owner.into(), id: "1".into() }, ..Playlist::default() }
    }

    #[test]
    fn only_owned_playlists_take_tracks() {
        let playlists = vec![playlist("me"), playlist("someone"), playlist("me")];
        assert_eq!(own_playlists(playlists.clone(), "me").len(), 2);
        assert!(own_playlists(playlists, "").is_empty());
    }
}
