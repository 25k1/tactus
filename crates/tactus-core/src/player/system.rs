use super::*;

impl Player {
    pub fn check_updates(&mut self, manual: bool) {
        self.background(update::latest, move |player, result| match result {
            Ok(Some(release)) => player.emit(Event::UpdateAvailable(Box::new(release))),
            Ok(None) if manual => player.notice(Notice::UpToDate),
            Ok(None) => {}
            Err(error) if manual => player.fail(error),
            Err(error) => log::warn(format_args!("update check: {error}")),
        });
    }

    pub fn install_update(&mut self, release: update::Release) {
        self.save_session();
        self.background(
            move || update::install(&release),
            |player, result| match result {
                Ok(path) => player.emit(Event::Updated(path)),
                Err(error) => player.fail(error),
            },
        );
    }

    pub fn attach_window(&mut self, window: usize) {
        self.media = Some(Media::start(window, self.settings.media_controls));
        if let Some(track) = self.track.clone() {
            self.media(MediaCommand::Track(track));
            self.media_playback();
        }
    }

    pub(super) fn media(&self, command: MediaCommand) {
        if let Some(media) = &self.media {
            media.send(command);
        }
    }

    pub(super) fn media_playback(&self) {
        self.media(MediaCommand::Playback { playing: self.playing, position_ms: self.position_ms });
    }

    pub(super) fn playback_changed(&mut self) {
        self.emit(Event::Playback);
        self.media_playback();
    }

    pub fn update_settings(&mut self, update: impl FnOnce(&mut Settings)) {
        let old = self.settings.clone();
        update(&mut self.settings);
        if old == self.settings {
            return;
        }
        self.settings_changed.get_or_insert_with(Instant::now);
        if old.download_parallel != self.settings.download_parallel {
            self.downloader.set_parallel(self.settings.download_parallel.into());
        }
        if old.volume != self.settings.volume {
            self.audio.set_volume(self.settings.volume);
            self.emit(Event::Volume);
        }
        let spoken = self.track.as_ref().is_some_and(|track| track.episode);
        if old.speed_for(spoken) != self.settings.speed_for(spoken) {
            self.audio.set_speed(self.settings.speed_for(spoken));
            self.emit(Event::Modes);
        }
        if old.active_equalizer() != self.settings.active_equalizer() {
            self.audio.set_equalizer(&self.settings.active_equalizer());
        }
        if old.output_device != self.settings.output_device
            && let Err(error) = self.audio.set_device(&self.settings.output_device)
        {
            self.fail(error);
        }
        if (old.ynison, old.ynison_quiet, &old.device_name)
            != (self.settings.ynison, self.settings.ynison_quiet, &self.settings.device_name)
        {
            self.connect_ynison();
        }
        if old.media_controls != self.settings.media_controls {
            self.media(MediaCommand::Enabled(self.settings.media_controls));
        }
        if old.shuffle != self.settings.shuffle {
            self.queue.set_shuffle(self.settings.shuffle, seed());
            self.emit(Event::Queue);
        }
        if old.repeat != self.settings.repeat || old.shuffle != self.settings.shuffle {
            self.emit(Event::Modes);
        }
    }

    /// Writes pending changes now, for example before the app restarts itself.
    pub fn save_settings(&mut self) {
        self.flush_settings(true);
    }

    pub(super) fn flush_settings(&mut self, force: bool) {
        if !self.persist || !save_due(self.settings_changed, Instant::now(), force) {
            return;
        }
        self.settings_changed = None;
        if let Err(error) = self.settings.save() {
            self.fail(error);
        }
    }
}

/// Dragging the volume slider changes settings many times a second; they are written at most this often.
const SAVE_DELAY: Duration = Duration::from_secs(2);

fn save_due(changed: Option<Instant>, now: Instant, force: bool) -> bool {
    changed.is_some_and(|changed| force || now.duration_since(changed) >= SAVE_DELAY)
}

#[cfg(test)]
mod save_tests {
    use super::*;

    #[test]
    fn settings_are_written_a_while_after_the_first_change() {
        let changed = Instant::now();
        assert!(!save_due(None, changed, true));
        assert!(!save_due(Some(changed), changed + Duration::from_millis(500), false));
        assert!(save_due(Some(changed), changed + SAVE_DELAY, false));
        assert!(save_due(Some(changed), changed, true));
    }
}
