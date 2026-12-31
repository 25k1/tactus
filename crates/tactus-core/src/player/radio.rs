use super::*;
use tactus_api::{Station, StreamEvent, WaveEvent, WaveSettings, is_generated};

const ON_AIR_INTERVAL: Duration = Duration::from_secs(15);

fn seeds_of(seed: &str) -> Vec<String> {
    seed.split(',').map(str::to_owned).collect()
}

impl Player {
    pub fn current_wave(&self) -> Option<Target> {
        (!self.wave.seeds.is_empty()).then(|| Target::Wave(self.wave.seeds.join(",")))
    }

    pub fn toggle_wave_like(&mut self) {
        match self.current_wave() {
            Some(wave) => self.toggle_relation(wave, Relation::Like),
            None => self.notice(Notice::NoWave),
        }
    }

    /// Opens a joint wave room and copies its link so the listener can send it to the other person.
    pub fn create_room(&mut self) {
        self.request(
            |service| {
                let room = service.create_room()?;
                let link = service.share_wave(&seeds_of(&room.seed))?;
                Ok(link)
            },
            |player, link| {
                player.notice(Notice::RoomCreated);
                player.emit(Event::Copy(link));
                player.rooms_changed();
            },
        );
    }

    pub fn rename_room(&mut self, station: &Station, name: &str) {
        let (room, name) = (station.room.clone(), name.to_owned());
        self.request(
            move |service| service.rename_room(&room, &name),
            |player, ()| {
                player.notice(Notice::RoomRenamed);
                player.rooms_changed();
            },
        );
    }

    pub fn leave_room(&mut self, station: &Station) {
        let room = station.room.clone();
        self.request(
            move |service| service.leave_room(&room),
            |player, ()| {
                player.notice(Notice::RoomLeft);
                player.rooms_changed();
            },
        );
    }

    pub fn join_room(&mut self, station: &Station) {
        let seeds = seeds_of(&station.seed);
        self.request(
            move |service| service.join_room(&seeds),
            |player, room| {
                player.notice(Notice::RoomJoined);
                player.start_wave(seeds_of(&room.seed));
                player.rooms_changed();
            },
        );
    }

    /// Picks a wave from a fresh wheel at random and plays it.
    pub fn spin_wheel(&mut self) {
        self.request(
            |service| service.wheel(),
            |player, wheel| {
                let Some(station) = (!wheel.is_empty()).then(|| wheel[(seed() % wheel.len() as u64) as usize].clone())
                else {
                    return player.notice(Notice::NoWave);
                };
                player.notice(Notice::WheelLanded(station.name.clone()));
                player.start_wave(seeds_of(&station.seed));
            },
        );
    }

    fn rooms_changed(&mut self) {
        if self.accounts.active.pages.contains_key(&View::Waves) {
            self.load(&View::Waves, true);
        }
    }

    /// Asks the service for a share link to the wave and hands it to the UI to copy.
    pub fn share_wave(&mut self, seed: &str) {
        let seeds = seeds_of(seed);
        self.request(move |service| service.share_wave(&seeds), |player, link| player.emit(Event::Copy(link)));
    }
}

impl Player {
    pub fn my_wave(&self) -> Vec<String> {
        std::iter::once(MY_WAVE.to_owned()).chain(self.settings.wave_seeds.iter().cloned()).collect()
    }

    pub fn start_my_wave(&mut self) {
        self.start_wave(self.my_wave());
    }

    pub fn wave_options(&self) -> Option<&WaveSettings> {
        self.wave_options.as_ref()
    }

    pub fn set_wave_seeds(&mut self, seeds: Vec<String>) {
        let restart = self.wave.seeds.first().is_some_and(|seed| seed == MY_WAVE);
        self.update_settings(|settings| settings.wave_seeds = seeds);
        if restart {
            self.start_my_wave();
        }
    }

    pub(super) fn load_wave_options(&mut self) {
        self.spawn(
            |service| service.wave_settings(),
            |player, result| match result {
                Ok(options) => player.wave_options = Some(options),
                Err(error) => log::warn(format_args!("wave settings: {error}")),
            },
        );
    }

    pub fn play_last_wave(&mut self) {
        self.request(
            |service| service.last_wave(),
            |player, last| {
                let seeds = if last.seeds.is_empty() { player.my_wave() } else { last.seeds };
                player.start_wave(seeds);
            },
        );
    }

    pub fn reset_last_wave(&mut self) {
        self.request(|service| service.reset_last_wave(), |player, ()| player.notice(Notice::LastWaveReset));
    }

    pub(super) fn play_generated(&mut self, station: String) {
        self.request(
            move |service| service.generated_stream(&station),
            |player, stream| player.play_tracks(vec![stream.track()], 0, PlayContext::various(&stream.title)),
        );
    }

    /// Whether a live stream plays, generated music or FM radio, which has no queue to move through.
    pub fn is_live_playing(&self) -> bool {
        self.track.as_ref().is_some_and(|track| tactus_api::is_live(&track.id))
    }

    pub fn current_song(&self) -> Option<&Track> {
        self.on_air.as_ref().filter(|song| !song.id.is_empty() && self.is_live_playing()).or(self.track.as_ref())
    }

    pub(super) fn poll_on_air(&mut self) {
        let Some(id) = self.track.as_ref().map(|track| track.id.clone()).filter(|id| tactus_api::is_fm(id)) else {
            return;
        };
        let due = self.on_air_checked.is_none_or(|at| at.elapsed() >= ON_AIR_INTERVAL);
        if !self.playing || !due || self.on_air_silent.as_ref() == Some(&id) || !self.is_signed_in() {
            return;
        }
        self.on_air_checked = Some(Instant::now());
        let asked = id.clone();
        self.spawn(
            move |service| service.on_air(&asked),
            move |player, result| {
                if player.track.as_ref().is_none_or(|track| track.id != id) {
                    return;
                }
                match result.map(|songs| songs.into_iter().next()) {
                    Ok(Some(song)) => player.set_on_air(song),
                    Ok(None) => player.on_air_silent = Some(id),
                    Err(error) => log::warn(format_args!("on air: {error}")),
                }
            },
        );
    }

    fn set_on_air(&mut self, song: Track) {
        if self.on_air.as_ref().is_some_and(|current| current.title == song.title && current.artist == song.artist) {
            return;
        }
        if let Some(station) = &self.track {
            self.media(MediaCommand::Track(Track { album: station.title.clone(), ..song.clone() }));
            self.media_playback();
        }
        self.on_air = Some(song);
        self.emit(Event::OnAir);
    }

    pub fn play_fm_link(&mut self, station: String, stream: Option<String>) {
        self.request(
            |service| service.page(&View::FmRadio),
            move |player, page| match tactus_api::fm_station(&page, &station, stream.as_deref()) {
                Some(found) => player.play_station(&found),
                None => player.fail(Error::NotFound(station)),
            },
        );
    }

    /// Plays a station: an FM station plays live, any other one starts its wave.
    pub fn play_station(&mut self, station: &Station) {
        if !tactus_api::is_fm(&station.seed) {
            return self.start_wave(seeds_of(&station.seed));
        }
        let track = Track {
            id: station.seed.clone(),
            title: station.name.clone(),
            artist: station.category.clone(),
            ..Track::default()
        };
        self.play_tracks(vec![track], 0, PlayContext::various(&station.name));
    }

    pub(super) fn generated_feedback(&mut self, event: StreamEvent) {
        let Some(station) = self.track.as_ref().map(|track| track.id.clone()).filter(|id| is_generated(id)) else {
            return;
        };
        let stream = self.generated_stream.guard().clone();
        if !stream.is_empty() {
            self.quiet(move |service| service.generated_feedback(&station, &stream, event));
        }
    }

    pub(super) fn wave_relation_feedback(&mut self, changes: &[Change]) {
        if !self.is_owner() {
            return;
        }
        for (target, relation, on) in changes {
            let Target::Track(track) = target else {
                continue;
            };
            if !self.wave.contains(&track.id) {
                continue;
            }
            let current = self.track.as_ref().is_some_and(|current| current.id == track.id);
            let seconds = if current { self.audio.position().as_secs_f64() } else { 0.0 };
            let track_id = track.qualified_id();
            let event = match (relation, on) {
                (Relation::Like, true) => WaveEvent::Like { track_id },
                (Relation::Like, false) => WaveEvent::Unlike { track_id },
                (Relation::Dislike, true) => WaveEvent::Dislike { track_id, seconds },
                (Relation::Dislike, false) => WaveEvent::Undislike { track_id },
            };
            let (session, batch) = (self.wave.session.clone(), self.wave.batch_of(&track.id));
            self.quiet(move |service| service.wave_feedback(&session, &batch, &event));
        }
    }
}
