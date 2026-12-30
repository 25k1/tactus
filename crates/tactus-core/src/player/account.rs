use super::*;

/// The invite id is the last part of an invite link, or the whole text when it is just the id.
fn family_invite_id(link: &str) -> Option<String> {
    let path = link.trim().split(['?', '#']).next().unwrap_or_default();
    path.rsplit('/').find(|part| !part.is_empty()).filter(|id| !id.contains(':')).map(str::to_owned)
}

impl Player {
    pub fn begin_login(&mut self, kind: ProviderKind) {
        let Some(provider) = self.accounts.provider(kind) else {
            return self.fail(Error::Unsupported);
        };
        self.login = LoginState::Requesting;
        self.emit(Event::Login);
        self.login_generation += 1;
        let (generation, sender) = (self.login_generation, self.sender.clone());
        let set = move |state: LoginState| -> Update {
            Box::new(move |player: &mut Player| {
                if player.login_generation == generation {
                    player.login = state;
                    player.emit(Event::Login);
                }
            })
        };
        tactus_net::spawn_blocking(move || {
            let send = |update: Update| {
                let _ = sender.send(update);
            };
            let mut login = match provider.login() {
                Ok(login) => login,
                Err(error) => return send(set(LoginState::Failed(error.failure()))),
            };
            let prompt = login.prompt().clone();
            send(set(LoginState::Waiting { code: prompt.code, url: prompt.url }));
            let deadline = Instant::now() + prompt.expires;
            while Instant::now() < deadline {
                std::thread::sleep(prompt.interval);
                match login.poll() {
                    Ok(Some(token)) => {
                        return send(Box::new(move |player: &mut Player| {
                            if player.login_generation == generation {
                                player.finish_login(kind, &token);
                            }
                        }));
                    }
                    Ok(None) => {}
                    Err(error) => return send(set(LoginState::Failed(error.failure()))),
                }
            }
            send(set(LoginState::Failed(Error::Expired.failure())));
        });
    }

    pub fn cancel_login(&mut self) {
        self.login_generation += 1;
        self.login = LoginState::Idle;
        self.emit(Event::Login);
    }

    pub fn destination(&self, link: &str) -> Option<tactus_api::Destination> {
        self.accounts.destination(link)
    }

    pub fn share_link(&self, item: Option<&Item>, track: Option<&Track>) -> Option<String> {
        let provider = &self.accounts.active.provider;
        match (item, track) {
            (Some(item), _) => provider.share_link(item),
            (None, Some(track)) => provider.share_link(&Item::Track(track.clone())),
            (None, None) => None,
        }
    }

    pub fn request_account_details(&mut self) {
        self.request(
            |service| service.account_details(),
            |player, details| player.emit(Event::AccountDetails(Box::new(details))),
        );
    }

    /// Looks the invite up first so the listener can see who invites them before joining.
    pub fn check_family_invite(&mut self, link: &str) {
        let Some(id) = family_invite_id(link) else {
            return self.notice(Notice::NoInvite);
        };
        let key = id.clone();
        self.request(
            move |service| service.family_invite(&key),
            move |player, invite| player.emit(Event::FamilyInvite { id, invite }),
        );
    }

    pub fn accept_family_invite(&mut self, id: String) {
        self.request(
            move |service| service.accept_family_invite(&id),
            |player, ()| {
                player.notice(Notice::FamilyJoined);
                player.initialize();
            },
        );
    }

    pub fn capabilities(&self) -> Capabilities {
        self.accounts.active.capabilities()
    }

    pub fn accounts(&self) -> Vec<&Profile> {
        self.accounts.saved()
    }

    pub(super) fn save_accounts(&self) {
        if !self.persist {
            return;
        }
        if let Err(error) = self.accounts.list().save() {
            log::warn(format_args!("accounts: {error}"));
        }
    }

    fn account_changed(&mut self) {
        for event in [Event::Login, Event::Account, Event::Library, Event::Playlists, Event::Queue, Event::Searches] {
            self.emit(event);
        }
    }

    pub fn switch_account(&mut self, id: &str) {
        if !self.accounts.activate(id) {
            return;
        }
        self.save_accounts();
        self.account_changed();
        self.notice(Notice::AccountSwitched(self.accounts.active.label()));
    }

    pub fn rename_account(&mut self, alias: &str) {
        alias.trim().clone_into(&mut self.accounts.active.entry.alias);
        self.save_accounts();
        self.emit(Event::Account);
    }

    pub fn set_account_overrides(
        &mut self,
        stream_quality: Option<tactus_api::Quality>,
        download_quality: Option<tactus_api::Quality>,
        proxy: Option<tactus_api::proxy::Proxy>,
    ) {
        let reconnect = self.accounts.active.entry.proxy != proxy;
        let entry = &mut self.accounts.active.entry;
        (entry.stream_quality, entry.download_quality, entry.proxy) = (stream_quality, download_quality, proxy);
        self.save_accounts();
        if reconnect {
            self.connect_saved();
        }
    }

    pub(super) fn stream_quality(&self) -> tactus_api::Quality {
        self.accounts.owner_profile().entry.stream_quality.unwrap_or(self.settings.stream_quality)
    }

    pub(super) fn download_quality(&self) -> tactus_api::Quality {
        self.accounts.active.entry.download_quality.unwrap_or(self.settings.download_quality)
    }

    pub(super) fn finish_login(&mut self, kind: ProviderKind, token: &str) {
        let Some(provider) = self.accounts.provider(kind) else {
            return;
        };
        self.login = LoginState::Idle;
        let entry = AccountEntry::new(kind, &self.accounts.entries());
        if let Err(error) = entry.save_token(token) {
            self.login = LoginState::Failed(error.failure());
            return self.emit(Event::Login);
        }
        self.accounts.add(Profile::new(entry, provider));
        self.save_accounts();
        self.account_changed();
        self.connect_with(token);
    }

    pub(super) fn connect_saved(&mut self) {
        if let Some(token) = self.accounts.active.entry.load_token() {
            self.connect_with(&token);
        }
    }

    pub(super) fn connect_with(&mut self, token: &str) {
        match self.accounts.active.provider.connect(token, self.accounts.active.entry.proxy.as_ref()) {
            Ok(service) => {
                self.accounts.active.service = Some(service);
                self.emit(Event::Login);
                self.initialize();
            }
            Err(error) => self.fail(error),
        }
    }

    pub fn sign_out(&mut self) {
        if !self.accounts.active.entry.is_saved() {
            return;
        }
        if let Err(error) = self.accounts.active.entry.forget() {
            self.fail(error);
        }
        if self.accounts.remove_active() {
            self.audio.stop();
            self.queue.clear();
            self.track = None;
            self.playing = false;
            self.lyrics = None;
            self.wave.clear();
            self.remote_queue = None;
            self.stream.generation += 1;
            self.adopt_shelf();
            self.emit(Event::Track);
            self.playback_changed();
        }
        self.save_accounts();
        self.account_changed();
    }

    pub(super) fn poll_connection(&mut self) {
        let due = self.accounts.active.last_connect.is_some_and(|attempt| attempt.elapsed() >= RECONNECT_INTERVAL);
        if self.accounts.active.disconnected
            && self.accounts.active.account.is_none()
            && self.accounts.active.service.is_some()
            && due
        {
            self.initialize();
        }
    }

    pub(super) fn initialize(&mut self) {
        self.accounts.active.last_connect = Some(Instant::now());
        self.spawn(
            |service| service.account(),
            |player, result| {
                let account = match result {
                    Ok(account) => account,
                    Err(error) if error.kind() == ErrorKind::Network => {
                        if !player.accounts.active.disconnected {
                            player.accounts.active.disconnected = true;
                            player.notice(Notice::Offline);
                            player.emit(Event::Account);
                        }
                        return;
                    }
                    Err(error) => return player.fail(error),
                };
                if std::mem::take(&mut player.accounts.active.disconnected) {
                    player.notice(Notice::Online);
                    let failed: Vec<View> = player
                        .accounts
                        .active
                        .pages
                        .iter()
                        .filter(|(_, state)| matches!(state, PageState::Failed(_)))
                        .map(|(view, _)| view.clone())
                        .collect();
                    for view in failed {
                        player.load(&view, true);
                    }
                }
                player.accounts.active.account = Some(account);
                player.emit(Event::Account);
                player.refresh_library();
                player.refresh_playlists();
                player.spawn(
                    |service| service.account_settings(),
                    |player, result| {
                        if let Ok(settings) = result {
                            player.accounts.active.account_settings = settings;
                            player.emit(Event::AccountSettings);
                        }
                    },
                );
                if player.accounts.active.capabilities().contains(Capabilities::WAVE) {
                    player.load_wave_options();
                }
                player.sync_progress();
                if player.is_owner() {
                    player.restore();
                    if player.settings.ynison && !player.has_remote() {
                        player.connect_ynison();
                    }
                }
            },
        );
    }

    pub(super) fn restore(&mut self) {
        let restart = self.restart.take();
        let autoplay = restart.unwrap_or(self.settings.autoplay);
        if (self.settings.resume_session || restart.is_some()) && !self.accounts.active.session.tracks.is_empty() {
            let session = self.accounts.active.session.clone();
            self.queue.replace(session.tracks, session.index);
            self.wave.seeds = session.wave;
            self.emit(Event::Queue);
            self.open_current(autoplay, session.position_ms);
        } else if self.settings.sync_queue {
            self.spawn(
                |service| {
                    let Some(queue) = service.active_queue()? else {
                        return Ok(None);
                    };
                    Ok(Some((service.tracks(&queue.track_ids)?, queue)))
                },
                move |player, result| match result {
                    Ok(Some((tracks, queue))) if !tracks.is_empty() => {
                        player.queue.replace(tracks, queue.index);
                        player.remote_queue = Some(queue.id);
                        player.emit(Event::Queue);
                        player.open_current(autoplay, 0);
                    }
                    _ => player.begin_wave(player.my_wave(), autoplay),
                },
            );
        } else {
            self.begin_wave(self.my_wave(), autoplay);
        }
    }

    pub fn refresh_library(&mut self) {
        self.spawn(
            |service| service.library(),
            |player, result| match result {
                Ok(library) => {
                    player.accounts.active.library = library;
                    player.emit(Event::Library);
                }
                Err(error) => log::warn(format_args!("library: {error}")),
            },
        );
    }

    pub fn refresh_playlists(&mut self) {
        self.spawn(
            |service| service.playlists(),
            |player, result| {
                if let Ok(playlists) = result {
                    player.accounts.active.playlists = playlists;
                    player.emit(Event::Playlists);
                }
            },
        );
    }

    pub fn is_own(&self, playlist: &Playlist) -> bool {
        self.accounts
            .active
            .account
            .as_ref()
            .is_some_and(|account| !account.id.is_empty() && playlist.key.owner == account.id)
    }

    pub fn set_account_option(&mut self, option: AccountOption, enabled: bool) {
        self.request(
            move |service| service.set_account_option(option, enabled),
            move |player, ()| {
                match player.accounts.active.account_settings.iter_mut().find(|(candidate, _)| *candidate == option) {
                    Some(entry) => entry.1 = enabled,
                    None => player.accounts.active.account_settings.push((option, enabled)),
                }
                player.emit(Event::AccountSettings);
                player.notice(Notice::AccountUpdated);
            },
        );
    }

    pub fn consume_promo_code(&mut self, code: &str) {
        let code = code.trim().to_owned();
        if code.is_empty() {
            return;
        }
        self.request(
            move |service| service.consume_promo_code(&code),
            |player, status| {
                player.notice(Notice::Promo(status));
                player.request(
                    |service| service.account(),
                    |player, account| {
                        player.accounts.active.account = Some(account);
                        player.emit(Event::Account);
                    },
                );
            },
        );
    }
}
