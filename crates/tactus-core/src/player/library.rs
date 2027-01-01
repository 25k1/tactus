use super::*;

impl Player {
    pub fn has(&self, target: &Target, relation: Relation) -> bool {
        self.accounts.active.library.has(target, relation)
    }

    pub fn set_relation(&mut self, target: Target, relation: Relation, on: bool) {
        self.set_relations(vec![target], relation, on);
    }

    pub fn set_relations(&mut self, targets: Vec<Target>, relation: Relation, on: bool) {
        let mut undo = Vec::new();
        let changes: Vec<Change> = targets
            .into_iter()
            .filter(|target| !matches!(target, Target::Track(track) if tactus_api::is_live(&track.id)))
            .filter(|target| self.has(target, relation) != on)
            .map(|target| {
                undo.push((target.clone(), relation, !on));
                if on && self.has(&target, relation.opposite()) {
                    undo.push((target.clone(), relation.opposite(), true));
                }
                (target, relation, on)
            })
            .collect();
        if changes.is_empty() {
            return;
        }
        let skip = relation == Relation::Dislike
            && on
            && changes.iter().any(|(target, ..)| {
                matches!((target, &self.track), (Target::Track(track), Some(current)) if track.id == current.id)
            });
        self.relate(changes, Some(Undo::Relations(undo)), Notice::Relation { relation, on });
        if skip {
            self.next();
        }
    }

    pub(super) fn relate(&mut self, changes: Vec<Change>, undo: Option<Undo>, notice: Notice) {
        for (target, relation, on) in &changes {
            self.accounts.active.library.apply(target, *relation, *on);
        }
        self.wave_relation_feedback(&changes);
        self.emit(Event::Library);
        let request = changes.clone();
        self.spawn(
            move |service| {
                Ok(request
                    .into_iter()
                    .filter_map(|change| {
                        service.set_relation(&change.0, change.1, change.2).err().map(|error| (change, error))
                    })
                    .collect::<Vec<_>>())
            },
            move |player, result| {
                let (failed, error) = match result {
                    Ok(failed) => {
                        let mut first = None;
                        let failed: Vec<Change> = failed
                            .into_iter()
                            .map(|(change, error)| {
                                first.get_or_insert(error);
                                change
                            })
                            .collect();
                        (failed, first)
                    }
                    Err(error) => (changes, Some(error)),
                };
                for (target, relation, on) in &failed {
                    player.accounts.active.library.apply(target, *relation, !on);
                }
                match error {
                    None => {
                        player.notice(notice);
                        if let Some(undo) = undo {
                            player.remember_undo(undo);
                        }
                        player.reload(&View::Collection);
                    }
                    Some(error) => {
                        player.emit(Event::Library);
                        player.fail(error);
                    }
                }
            },
        );
    }

    pub fn is_presaved(&self, album_id: &str) -> bool {
        self.accounts.active.library.presaved.contains(album_id)
    }

    pub fn set_presave(&mut self, album_id: String, on: bool) {
        if self.is_presaved(&album_id) == on {
            return;
        }
        let update = |library: &mut Library, id: &str, on: bool| {
            if on {
                library.presaved.insert(id.to_owned());
            } else {
                library.presaved.remove(id);
            }
        };
        update(&mut self.accounts.active.library, &album_id, on);
        self.emit(Event::Library);
        let id = album_id.clone();
        self.spawn(
            move |service| service.set_presave(&id, on),
            move |player, result| match result {
                Ok(()) => {
                    player.notice(Notice::Presaved(on));
                    player.reload(&View::Collection);
                }
                Err(error) => {
                    update(&mut player.accounts.active.library, &album_id, !on);
                    player.emit(Event::Library);
                    player.fail(error);
                }
            },
        );
    }

    pub fn is_pinned(&self, target: &Target) -> bool {
        self.accounts.active.library.is_pinned(target)
    }

    pub fn set_pin(&mut self, item: Item, on: bool) {
        let Some(target) = item.target() else {
            return;
        };
        self.accounts.active.library.set_pinned(&item, on);
        self.emit(Event::Library);
        self.spawn(
            move |service| service.set_pin(&target, on),
            move |player, result| match result {
                Ok(()) => {
                    player.notice(Notice::Pinned(on));
                    player.reload(&View::Collection);
                }
                Err(error) => {
                    player.accounts.active.library.set_pinned(&item, !on);
                    player.emit(Event::Library);
                    player.fail(error);
                }
            },
        );
    }

    pub fn toggle_relation(&mut self, target: Target, relation: Relation) {
        let on = !self.has(&target, relation);
        self.set_relation(target, relation, on);
    }

    pub(super) fn playlists_changed(&mut self, key: PlaylistKey) {
        self.refresh_playlists();
        self.reload(&View::Playlists);
        self.reload(&View::Playlist(key));
    }

    pub fn create_playlist(&mut self, title: &str, public: bool, tracks: Vec<Track>) {
        let title = title.trim().to_owned();
        if title.is_empty() {
            return;
        }
        self.request(
            move |service| service.create_playlist(&title, public),
            move |player, playlist| {
                player.notice(Notice::PlaylistCreated(playlist.title.clone()));
                player.accounts.active.playlists.insert(0, playlist.clone());
                player.emit(Event::Playlists);
                player.reload(&View::Playlists);
                if !tracks.is_empty() {
                    player.add_to_playlist(&playlist, tracks);
                }
            },
        );
    }

    pub fn add_to_playlist(&mut self, playlist: &Playlist, tracks: Vec<Track>) {
        let (title, count) = (playlist.title.clone(), tracks.len());
        let edit = PlaylistEdit::Insert { at: playlist.track_count, tracks };
        self.edit_playlist(playlist, edit, Notice::AddedToPlaylist { title, count });
    }

    pub fn change_playlist(&mut self, playlist: &Playlist, edit: PlaylistEdit) {
        let notice = match &edit {
            PlaylistEdit::Rename(_) => Notice::PlaylistRenamed,
            PlaylistEdit::Visibility(public) => Notice::PlaylistVisibility(*public),
            PlaylistEdit::Delete => Notice::PlaylistDeleted,
            PlaylistEdit::Insert { tracks, .. } => {
                Notice::AddedToPlaylist { title: playlist.title.clone(), count: tracks.len() }
            }
            PlaylistEdit::Remove(removed) => Notice::RemovedFromPlaylist(removed.len()),
            PlaylistEdit::Restore(_) => Notice::Undone,
            PlaylistEdit::Description(_) => Notice::PlaylistDescribed,
            PlaylistEdit::Move { .. } => Notice::MovedInPlaylist,
            PlaylistEdit::SetCover { .. } => Notice::Cover(true),
            PlaylistEdit::ClearCover => Notice::Cover(false),
            PlaylistEdit::Reposition { .. } => Notice::PlaylistMoved,
        };
        self.edit_playlist(playlist, edit, notice);
    }

    pub fn set_cover(&mut self, playlist: &Playlist, file: std::path::PathBuf) {
        let (key, service_key) = (playlist.key.clone(), playlist.key.clone());
        self.request(
            move |service| {
                let name = file.file_name().map_or_default(|name| name.to_string_lossy().into_owned());
                let data = std::fs::read(&file)?;
                service.edit_playlist(&service_key, &PlaylistEdit::SetCover { name, data })
            },
            move |player, ()| {
                player.notice(Notice::Cover(true));
                player.playlists_changed(key);
            },
        );
    }

    /// Renames an uploaded track and updates every copy of it already on screen or in the queue.
    pub fn change_upload(&mut self, track: &Track, artist: &str, title: &str) {
        let (id, artist, title) = (track.id.clone(), artist.to_owned(), title.to_owned());
        let (service_id, service_artist, service_title) = (id.clone(), artist.clone(), title.clone());
        self.request(
            move |service| service.change_upload(&service_id, &service_artist, &service_title),
            move |player, ()| {
                let rename = |track: &mut Track| {
                    if track.id == id {
                        artist.clone_into(&mut track.artist);
                        title.clone_into(&mut track.title);
                    }
                };
                player.queue.tracks_mut().for_each(rename);
                if let Some(track) = &mut player.track {
                    rename(track);
                }
                let mut changed = Vec::new();
                for (view, state) in &mut player.accounts.active.pages {
                    let PageState::Ready(page) = state else { continue };
                    let tracks =
                        page.sections.iter_mut().flat_map(|section| &mut section.items).filter_map(|item| match item {
                            Item::Track(track) if track.id == id => Some(track),
                            _ => None,
                        });
                    let mut touched = false;
                    for track in tracks {
                        rename(track);
                        touched = true;
                    }
                    if touched {
                        changed.push(view.clone());
                    }
                }
                player.emit(Event::Queue);
                player.emit(Event::Track);
                for view in changed {
                    player.emit(Event::Page(view));
                }
                player.notice(Notice::UploadChanged);
            },
        );
    }

    pub fn duplicate_playlist(&mut self, playlist: &Playlist, title: &str) {
        let title = title.to_owned();
        self.with_page(View::Playlist(playlist.key.clone()), move |player, page| {
            player.create_playlist(&title, false, page.tracks());
        });
    }

    pub(super) fn edit_playlist(&mut self, playlist: &Playlist, edit: PlaylistEdit, notice: Notice) {
        let key = playlist.key.clone();
        let service_key = key.clone();
        let deleting = edit == PlaylistEdit::Delete;
        let undo = match &edit {
            PlaylistEdit::Remove(removed) => Some(Undo::Playlist(playlist.clone(), removed.clone())),
            _ => None,
        };
        self.request(
            move |service| service.edit_playlist(&service_key, &edit),
            move |player, ()| {
                player.notice(notice);
                if let Some(undo) = undo {
                    player.remember_undo(undo);
                }
                if deleting {
                    player.accounts.active.playlists.retain(|playlist| playlist.key != key);
                    player.accounts.active.pages.remove(&View::Playlist(key.clone()));
                }
                player.playlists_changed(key);
            },
        );
    }

    pub fn upload(&mut self, playlist: &Playlist, files: Vec<std::path::PathBuf>) {
        let (key, service_key) = (playlist.key.clone(), playlist.key.clone());
        self.spawn(
            move |service| {
                let mut sent = 0;
                for file in &files {
                    let name = file.file_name().map_or_default(|name| name.to_string_lossy().into_owned());
                    service.upload(&service_key, &name, std::fs::read(file)?)?;
                    sent += 1;
                }
                Ok(sent)
            },
            move |player, result| match result {
                Ok(sent) => {
                    player.notice(Notice::Uploaded(sent));
                    player.playlists_changed(key);
                }
                Err(error) => {
                    player.fail(error);
                    player.playlists_changed(key);
                }
            },
        );
    }

    pub fn save_queue_as_playlist(&mut self, title: &str) {
        let tracks = self.queue.tracks().to_vec();
        self.create_playlist(title, false, tracks);
    }

    pub fn download(&mut self, tracks: Vec<Track>) {
        self.download_as(download::Kind::Tracks, "tracks".to_owned(), String::new(), tracks);
    }

    pub fn download_as(&mut self, kind: download::Kind, collection: String, title: String, tracks: Vec<Track>) {
        let tracks: Vec<Track> = tracks.into_iter().filter(|track| !tactus_api::is_live(&track.id)).collect();
        if tracks.is_empty() {
            return;
        }
        let Some(service) = self.accounts.active.service.clone() else {
            return self.fail(Error::SignedOut);
        };
        let request = download::Request {
            kind,
            collection,
            title,
            tracks,
            folder: self.settings.download_folder(),
            pattern: self.settings.download_patterns.of(kind).to_owned(),
            quality: self.download_quality(),
            cover: self.settings.embed_cover,
            service,
        };
        let queued = self.downloader.enqueue(request, self.offline.index_mut());
        let count = queued.downloads.len();
        self.downloads.extend(queued.downloads);
        self.save_offline();
        self.emit(Event::Downloads);
        self.notice(Notice::DownloadQueued { count, kept: queued.kept });
    }

    pub fn download_view(&mut self, view: View) {
        let (kind, collection) = download::collection(&view, None);
        self.with_page(view, move |player, page| {
            player.download_as(kind, collection, page.title.clone(), page.tracks());
        });
    }

    pub fn cancel_download(&mut self, id: u64) {
        if self.downloads.iter().any(|download| download.id == id && !download.is_done()) {
            self.downloader.cancel(id);
            self.notice(Notice::DownloadsCancelled(1));
        }
    }

    pub fn cancel_downloads(&mut self) {
        let count = self.downloader.cancel_all();
        self.notice(Notice::DownloadsCancelled(count));
    }

    fn save_offline(&self) {
        if self.persist
            && let Err(error) = self.offline.save()
        {
            log::warn(format_args!("downloads index: {error}"));
        }
    }

    pub fn clear_finished_downloads(&mut self) {
        self.downloads.retain(|download| !download.is_done());
        self.emit(Event::Downloads);
    }

    pub(super) fn apply_download(&mut self, report: download::Report) {
        let update = match report {
            download::Report::Changed(update) => update,
            download::Report::Finished(summary) => {
                if summary.worth_saying() {
                    self.notice(Notice::DownloadsFinished {
                        title: summary.title,
                        downloaded: summary.downloaded,
                        failed: summary.failed,
                        cancelled: summary.cancelled,
                    });
                }
                return;
            }
        };
        if let Some(download) = self.downloads.iter_mut().find(|download| download.id == update.id) {
            download.state = update.state.clone();
        }
        self.emit(Event::Downloads);
        let title = update.track.full_title();
        match update.state {
            DownloadState::Finished(path) => {
                self.offline.add(&update.collection, &update.track, &path);
                self.save_offline();
                if update.alone {
                    self.notice(Notice::Downloaded(title));
                }
            }
            DownloadState::Failed(error) if update.alone => self.notice(Notice::DownloadFailed { title, error }),
            _ => {}
        }
    }
}
