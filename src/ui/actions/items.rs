use super::*;

impl Ui {
    pub(super) fn context_tracks(&self) -> Vec<Track> {
        let rows = self.context_rows.borrow().clone();
        self.browser.list.entries(&rows).into_iter().filter_map(|(_, entry)| entry.track().cloned()).collect()
    }

    pub(super) fn target_rows(&self, row: usize) -> Vec<usize> {
        let selection = self.browser.list.selection();
        if selection.len() > 1 && selection.contains(&row) { selection } else { vec![row] }
    }

    pub(super) fn actions_for(&self, rows: &[usize]) -> Vec<Option<ItemAction>> {
        let Some(&first) = rows.first() else {
            return Vec::new();
        };
        let context = self.list_context(first);
        let player = self.player.borrow();
        if let [row] = rows {
            return self
                .browser
                .list
                .entry(*row)
                .map_or_default(|entry| view_model::item_actions(&player, &entry, &context));
        }
        let entries: Vec<Entry> = self.browser.list.entries(rows).into_iter().map(|(_, entry)| entry).collect();
        view_model::selection_actions(&player, &entries, &context)
    }

    pub(super) fn list_context(&self, row: usize) -> ListContext {
        let content = self.content.borrow();
        let player = self.player.borrow();
        ListContext {
            in_queue: *self.location.borrow() == Location::Section(Section::Queue),
            in_playlists: *self.location.borrow() == Location::Section(Section::Playlists),
            own_playlist: match &content.subject {
                Some(Item::Playlist(playlist)) if player.is_own(playlist) => Some(playlist.key.clone()),
                _ => None,
            },
            section: content.sections.get(self.browser.section_index()).map(|section| section.kind),
            index: self.browser.list.origin(row).unwrap_or(row),
            len: self.browser.list.len(),
            arranged: self.browser.arranged(),
        }
    }

    pub(super) fn activate(self: &Rc<Self>, row: usize) {
        if let Some(action) = self.browser.list.entry(row).as_ref().and_then(view_model::default_action) {
            self.run_action(action, row);
        }
    }

    pub(super) fn show_context_menu(self: &Rc<Self>, row: usize) {
        let rows = self.target_rows(row);
        let actions = self.actions_for(&rows);
        if actions.is_empty() {
            return;
        }
        let default = match rows.as_slice() {
            [row] => self.browser.list.entry(*row).as_ref().and_then(view_model::default_action),
            _ => None,
        };
        let keymap = self.keymap();
        let mut menu = Menu::builder().build();
        for action in actions {
            match action {
                None => {
                    menu.append_separator();
                }
                Some(ItemAction::AddToPlaylist) => {
                    let playlists = self.own_playlists();
                    let submenu = Menu::builder().build();
                    for (index, playlist) in playlists.iter().enumerate() {
                        let text = format!(
                            "{} ({})",
                            escape(&playlist.title),
                            fl!("tracks-count", count = playlist.track_count)
                        );
                        submenu.append(MenuId::Playlist(index).id(), &text, "", ItemKind::Normal);
                    }
                    if !playlists.is_empty() {
                        submenu.append_separator();
                    }
                    submenu.append(Command::NewPlaylist.id(), &fl!("menu-new-playlist"), "", ItemKind::Normal);
                    *self.playlist_menu.borrow_mut() = playlists;
                    menu.append_submenu(submenu, &view_model::action_label(ItemAction::AddToPlaylist), "");
                }
                Some(action) => {
                    let text = command::menu_text(
                        view_model::action_label(action),
                        command::action_key(&keymap, action, default),
                    );
                    menu.append(MenuId::Action(action).id(), &text, "", ItemKind::Normal);
                }
            }
        }
        *self.context_rows.borrow_mut() = rows;
        self.browser.list.list.popup_menu(&mut menu, None);
        self.context_rows.borrow_mut().clear();
    }

    pub(super) fn run_selection(self: &Rc<Self>, action: ItemAction, rows: &[usize]) {
        match rows {
            [] => {}
            [row] => self.run_action(action, *row),
            _ => self.apply_selection(action, rows),
        }
    }

    fn apply_selection(self: &Rc<Self>, action: ItemAction, rows: &[usize]) {
        let picked = self.browser.list.entries(rows);
        let placed: Vec<(usize, Track)> =
            picked.iter().filter_map(|(origin, entry)| Some((*origin, entry.track()?.clone()))).collect();
        let targets: Vec<Target> = picked.iter().filter_map(|(_, entry)| entry.item().and_then(Item::target)).collect();
        let origins: Vec<usize> = picked.iter().map(|(origin, _)| *origin).collect();
        let playlist = match &self.content.borrow().subject {
            Some(Item::Playlist(playlist)) => Some(playlist.clone()),
            _ => None,
        };
        let scope =
            SelectionScope { tracks: &placed, targets: &targets, origins: &origins, playlist: playlist.as_ref() };
        let mut handled = false;
        self.act(|player| handled = player.apply_selection(action, scope));
        if handled {
            return;
        }
        let tracks: Vec<Track> = placed.into_iter().map(|(_, track)| track).collect();
        let in_queue = *self.location.borrow() == Location::Section(Section::Queue);
        match action {
            ItemAction::Play if in_queue && let Some(&index) = origins.first() => {
                self.act(|player| player.play_index(index));
            }
            ItemAction::Play => {
                let context = self.play_context();
                self.act(|player| player.play_tracks(tracks, 0, context));
            }
            ItemAction::AddToPlaylist => self.choose_playlist(tracks),
            ItemAction::CopyLink => {
                let links: Vec<String> = picked
                    .iter()
                    .filter_map(|(_, entry)| self.player.borrow().share_link(entry.item(), entry.track()))
                    .collect();
                self.copy(&links.join("\r\n"));
            }
            _ => {}
        }
    }

    fn play_context(&self) -> PlayContext {
        let content = self.content.borrow();
        PlayContext::of(content.subject.as_ref(), &content.title)
    }

    pub(super) fn run_action(self: &Rc<Self>, action: ItemAction, row: usize) {
        let Some(entry) = self.browser.list.entry(row) else {
            return;
        };
        self.apply_action(action, &entry, Some(row));
    }

    pub(super) fn apply_action(self: &Rc<Self>, action: ItemAction, entry: &Entry, row: Option<usize>) {
        let item = entry.item();
        let track = entry.track();
        let view = item.and_then(View::of);
        let in_queue = *self.location.borrow() == Location::Section(Section::Queue);
        let origin = row.and_then(|row| self.browser.list.origin(row));
        let playlist = match &self.content.borrow().subject {
            Some(Item::Playlist(playlist)) => Some(playlist.clone()),
            _ => None,
        };
        let scope = ItemScope { item, track, playlist: playlist.as_ref(), origin };
        let mut handled = false;
        self.act(|player| handled = player.apply_item(action, scope));
        if handled {
            return;
        }
        let navigate = |view: View| self.navigate(Location::View(view), true);
        match (action, item) {
            (ItemAction::Open, Some(Item::Link(Link { url, .. }) | Item::Concert(Concert { url, .. }))) => {
                launch_default_browser(url, BrowserLaunchFlags::Default);
            }
            (ItemAction::Open, _) if let Some(view) = &view => navigate(view.clone()),
            (ItemAction::Play, Some(Item::Track(_))) if let Some(row) = row => {
                if in_queue {
                    let index = origin.unwrap_or(row);
                    self.act(|player| player.play_index(index));
                } else {
                    let (tracks, start) = self.browser.list.tracks_from(row);
                    let context = self.play_context();
                    self.act(|player| player.play_tracks(tracks, start, context));
                }
            }
            (ItemAction::Play, None)
                if matches!(entry, Entry::Download(_))
                    && let Some(row) = row =>
            {
                let (tracks, start) = self.browser.list.tracks_from(row);
                self.act(|player| player.play_tracks(tracks, start, PlayContext::various(fl!("nav-downloads"))));
            }
            (ItemAction::Play, Some(Item::Station(station))) => {
                let station = station.clone();
                self.act(|player| player.play_station(&station));
            }
            (ItemAction::Play, _) if let Some(view) = &view => self.act(|player| player.play_view(view.clone())),
            (ItemAction::AddToPlaylist, _) if let Some(track) = track => self.choose_playlist(vec![track.clone()]),
            (ItemAction::MoveUp | ItemAction::MoveDown, _)
                if let Some(row) = row
                    && let Some(target) = match action {
                        ItemAction::MoveUp => row.checked_sub(1),
                        _ => Some(row + 1),
                    }
                    && target < self.browser.list.len() =>
            {
                match (in_queue, &playlist, track, item) {
                    (true, _, _, _) => self.act(|player| player.move_in_queue(row, target)),
                    (false, Some(playlist), Some(track), _) => {
                        let edit = PlaylistEdit::Move { from: row, to: target, track: track.clone() };
                        self.act(|player| player.change_playlist(playlist, edit));
                    }
                    (false, None, None, Some(Item::Playlist(moved))) => {
                        let edit = PlaylistEdit::Reposition { from: row, to: target };
                        self.act(|player| player.change_playlist(moved, edit));
                    }
                    _ => return,
                }
                self.browser.list.select(target);
            }
            (ItemAction::Similar, _) if let Some(track) = track => navigate(View::Track(track.id.clone())),
            (ItemAction::GoToAlbum, _)
                if let Some(track) = track
                    && !track.album_id.is_empty() =>
            {
                navigate(View::Album(track.album_id.clone()));
            }
            (ItemAction::GoToLabel, Some(Item::Album(album))) if !album.label_id.is_empty() => {
                navigate(View::Label(album.label_id.clone()));
            }
            (ItemAction::GoToArtist, Some(Item::Album(album))) if !album.artist_id.is_empty() => {
                navigate(View::Artist(album.artist_id.clone()));
            }
            (ItemAction::GoToArtist, _)
                if let Some(track) = track
                    && !track.artist_id.is_empty() =>
            {
                navigate(View::Artist(track.artist_id.clone()));
            }
            (ItemAction::CopyLink, Some(Item::Station(station))) if !tactus_api::is_fm(&station.seed) => {
                self.act(|player| player.share_wave(&station.seed));
            }
            (ItemAction::CopyLink, _) if let Some(link) = self.player.borrow().share_link(item, track) => {
                self.copy(&link);
            }
            (ItemAction::Rename, Some(Item::Playlist(playlist))) => {
                let prompt = fl!("playlist-rename-prompt");
                if let Some(title) =
                    dialogs::ask_text(&self.frame, &prompt, &view_model::action_label(action), &playlist.title)
                {
                    self.act(|player| player.change_playlist(playlist, PlaylistEdit::Rename(title)));
                }
            }
            (ItemAction::SetCover, Some(Item::Playlist(playlist))) => {
                let dialog = FileDialog::builder(&self.frame)
                    .with_message(&fl!("cover-title"))
                    .with_wildcard(&fl!("cover-wildcard"))
                    .with_style(FileDialogStyle::Open | FileDialogStyle::FileMustExist)
                    .build();
                if dialog.show_modal() == ID_OK
                    && let Some(file) = dialog.get_path()
                {
                    self.act(|player| player.set_cover(playlist, file.into()));
                }
            }
            (ItemAction::RenameRoom, Some(Item::Station(station))) => {
                let label = view_model::action_label(action);
                if let Some(name) = dialogs::ask_text(&self.frame, &fl!("room-name-prompt"), &label, &station.name)
                    && !name.trim().is_empty()
                {
                    self.act(|player| player.rename_room(station, name.trim()));
                }
            }
            (ItemAction::LeaveRoom, Some(Item::Station(station))) => {
                let question = fl!("room-leave-confirm", name = station.name.as_str());
                if dialogs::confirm(&self.frame, &question, &view_model::action_label(action)) {
                    self.act(|player| player.leave_room(station));
                }
            }
            (ItemAction::JoinRoom, Some(Item::Station(station))) => self.act(|player| player.join_room(station)),
            (ItemAction::EditUpload, Some(Item::Track(track))) => {
                let label = view_model::action_label(action);
                if let Some(title) = dialogs::ask_text(&self.frame, &fl!("upload-title-prompt"), &label, &track.title)
                    && let Some(artist) =
                        dialogs::ask_text(&self.frame, &fl!("upload-artist-prompt"), &label, &track.artist)
                    && !title.trim().is_empty()
                {
                    self.act(|player| player.change_upload(track, artist.trim(), title.trim()));
                }
            }
            (ItemAction::SearchInPlaylist, Some(Item::Playlist(playlist))) => {
                let prompt = fl!("playlist-search-prompt");
                if let Some(query) = dialogs::ask_text(&self.frame, &prompt, &view_model::action_label(action), "")
                    && !query.trim().is_empty()
                {
                    navigate(View::PlaylistSearch(playlist.key.clone(), query.trim().to_owned()));
                }
            }
            (ItemAction::ClearCover, Some(Item::Playlist(playlist))) => {
                self.act(|player| player.change_playlist(playlist, PlaylistEdit::ClearCover));
            }
            (ItemAction::EditDescription, Some(Item::Playlist(playlist))) => {
                let prompt = fl!("playlist-description-prompt");
                if let Some(text) =
                    dialogs::ask_text(&self.frame, &prompt, &view_model::action_label(action), &playlist.description)
                {
                    self.act(|player| player.change_playlist(playlist, PlaylistEdit::Description(text)));
                }
            }
            (ItemAction::Duplicate, Some(Item::Playlist(playlist))) => {
                let suggested = fl!("playlist-copy-title", title = playlist.title.as_str());
                if let Some(title) = dialogs::ask_text(
                    &self.frame,
                    &fl!("playlist-new-prompt"),
                    &view_model::action_label(action),
                    &suggested,
                ) {
                    self.act(|player| player.duplicate_playlist(playlist, &title));
                }
            }
            (ItemAction::Delete, Some(Item::Playlist(playlist))) => {
                let question = fl!("playlist-delete-confirm", title = playlist.title.clone());
                if dialogs::confirm(&self.frame, &question, &view_model::action_label(action)) {
                    self.act(|player| player.change_playlist(playlist, PlaylistEdit::Delete));
                }
            }
            (ItemAction::CancelDownload, _) if let Entry::Download(download) = entry => {
                let id = download.id;
                self.act(|player| player.cancel_download(id));
            }
            (ItemAction::OpenFile, _)
                if let Entry::Download(download) = entry
                    && let Some(path) = download.file() =>
            {
                if !launch_default_application(&path.to_string_lossy()) {
                    let path = path.display().to_string();
                    self.report_failure(&fl!("open-failed", path = path, error = fl!("open-no-app")));
                }
            }
            (ItemAction::ShowFile, _)
                if let Entry::Download(download) = entry
                    && let Some(path) = download.file() =>
            {
                if let Err(error) = crate::platform::show_in_folder(path) {
                    let path = path.display().to_string();
                    self.report_failure(&fl!("open-failed", path = path, error = error.to_string()));
                }
            }
            _ => {}
        }
    }
}
