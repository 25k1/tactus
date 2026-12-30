use super::*;
use tactus_api::ContextKind;
use tactus_yandex::ynison::{
    Command, Device, Identity, Incoming, Link, LocalQueue, Outgoing, Playable, Playing, Protocol, QueueContext,
    Repeat as SharedRepeat, Shared, Source,
};

const STATUS_INTERVAL: Duration = Duration::from_secs(10);
const SEEK_TOLERANCE_MS: u64 = 3_000;
const REMOTE_SEEK_MS: i64 = 10_000;
const REMOTE_SPEED_STEP: f64 = 0.25;
const REMOTE_TITLES: usize = 300;
const CLAIM_TIMEOUT: Duration = Duration::from_secs(5);

pub trait Remote {
    fn send(&self, outgoing: Outgoing);
    fn take(&self) -> Vec<Incoming>;
}

impl Remote for Link {
    fn send(&self, outgoing: Outgoing) {
        Link::send(self, outgoing);
    }

    fn take(&self) -> Vec<Incoming> {
        Link::take(self)
    }
}

#[derive(Default)]
pub struct Ynison {
    pub remote: Option<Box<dyn Remote>>,
    pub shared: Option<Shared>,
    pub problem: Option<String>,
    /// The other device's own description of the queue now playing here, sent back so it keeps its wave and sources.
    adopted: Option<QueueContext>,
    /// When this device asked to become the active one; until the server agrees, the old queue it echoes is not adopted.
    claimed: Option<Instant>,
    remote_tracks: Vec<Track>,
    sent_queue: Option<LocalQueue>,
    sent_status: Option<Playing>,
    sent_at: Option<Instant>,
}

pub fn default_device_name() -> String {
    format!("Tactus on {}", std::env::var("COMPUTERNAME").unwrap_or_else(|_| "this PC".into()))
}

fn shared_repeat(repeat: Repeat) -> SharedRepeat {
    match repeat {
        Repeat::Off => SharedRepeat::Off,
        Repeat::One => SharedRepeat::One,
        Repeat::All => SharedRepeat::All,
    }
}

fn local_repeat(repeat: SharedRepeat) -> Repeat {
    match repeat {
        SharedRepeat::Off => Repeat::Off,
        SharedRepeat::One => Repeat::One,
        SharedRepeat::All => Repeat::All,
    }
}

fn source(context: &PlayContext) -> Source {
    let id = context.id.clone();
    match context.kind {
        _ if id.is_empty() => Source::Various,
        ContextKind::Various => Source::Various,
        ContextKind::Album => Source::Album(id),
        ContextKind::Artist => Source::Artist(id),
        ContextKind::Playlist => Source::Playlist(id),
        ContextKind::Radio => Source::Wave(id.split(',').map(str::to_owned).collect()),
    }
}

fn ids(queue: &[Playable]) -> Vec<&str> {
    queue.iter().map(|playable| playable.id.as_str()).collect()
}

impl Player {
    pub fn devices(&self) -> &[Device] {
        self.ynison.shared.as_ref().map_or_default(|shared| shared.devices.as_slice())
    }

    pub fn active_device(&self) -> Option<&str> {
        self.ynison.shared.as_ref()?.active.as_deref()
    }

    pub fn device_id(&self) -> &str {
        &self.settings.device_id
    }

    pub fn ynison_problem(&self) -> Option<&str> {
        self.ynison.problem.as_deref()
    }

    /// The queue another device plays, in play order, with the playing position.
    pub fn remote_queue(&self) -> (Vec<String>, Option<usize>) {
        let Some(shared) = &self.ynison.shared else { return (Vec::new(), None) };
        let labels = shared
            .queue
            .iter()
            .map(|playable| match self.ynison.remote_tracks.iter().find(|track| track.id == playable.id) {
                Some(track) if track.artist.is_empty() => track.full_title(),
                Some(track) => format!("{}, {}", track.full_title(), track.artist),
                None if !playable.title.is_empty() => playable.title.clone(),
                None => playable.id.clone(),
            })
            .collect();
        (labels, shared.index)
    }

    /// Whether the other device shuffles and repeats, for labelling the remote controls.
    pub fn remote_modes(&self) -> Option<(bool, Repeat)> {
        self.ynison.shared.as_ref().map(|shared| (shared.shuffle, local_repeat(shared.repeat)))
    }

    pub(super) fn has_remote(&self) -> bool {
        self.ynison.remote.is_some()
    }

    fn is_active_device(&self) -> bool {
        self.active_device() == Some(self.device_id())
    }

    pub fn attach_remote(&mut self, remote: Box<dyn Remote>) {
        self.ynison = Ynison { remote: Some(remote), ..Ynison::default() };
        self.publish_full(false);
    }

    pub(super) fn connect_ynison(&mut self) {
        self.ynison = Ynison::default();
        let owner = self.accounts.owner_profile();
        let supported = self.settings.ynison && owner.capabilities().contains(Capabilities::YNISON);
        let Some(token) = owner.entry.load_token().filter(|_| supported) else {
            return;
        };
        if self.settings.device_id.is_empty() {
            let id = format!("{:012x}", seed() & 0xffff_ffff_ffff);
            self.update_settings(|settings| settings.device_id = id);
        }
        let name = Some(self.settings.device_name.trim()).filter(|name| !name.is_empty());
        let title = name.map_or_else(default_device_name, str::to_owned);
        let identity = Identity { id: self.settings.device_id.clone(), title };
        self.attach_remote(Box::new(Link::start(token, identity, self.settings.ynison_quiet)));
    }

    /// A new local queue no longer belongs to the device it was taken from.
    pub(super) fn forget_remote_context(&mut self) {
        self.ynison.adopted = None;
    }

    fn local_queue(&self) -> LocalQueue {
        let tracks: Vec<Playable> = self
            .queue
            .tracks()
            .iter()
            .filter(|track| !tactus_api::is_live(&track.id))
            .map(|track| Playable { id: track.id.clone(), album_id: track.album_id.clone(), title: track.full_title() })
            .collect();
        LocalQueue {
            index: (!tracks.is_empty()).then(|| self.queue.index().min(tracks.len() - 1)),
            tracks,
            source: source(&self.context),
            repeat: shared_repeat(self.settings.repeat),
            shuffle: self.queue.is_shuffled(),
            context: self.ynison.adopted.clone(),
        }
    }

    fn local_playing(&self) -> Playing {
        Playing {
            paused: !self.playing,
            progress_ms: self.position_ms,
            duration_ms: self.track.as_ref().map_or(0, |track| track.duration_ms),
            speed: f64::from(self.speed()),
        }
    }

    fn send(&mut self, outgoing: Outgoing) {
        if let Some(remote) = &self.ynison.remote {
            remote.send(outgoing);
        }
    }

    fn publish_full(&mut self, active: bool) {
        let queue = self.local_queue();
        let playing = self.local_playing();
        self.ynison.sent_queue = Some(queue.clone());
        self.ynison.sent_status = Some(playing.clone());
        self.ynison.sent_at = Some(Instant::now());
        self.send(Outgoing::Full { queue, playing, active });
    }

    fn publish_status(&mut self) {
        let playing = self.local_playing();
        self.ynison.sent_status = Some(playing.clone());
        self.ynison.sent_at = Some(Instant::now());
        self.send(Outgoing::Status(playing));
    }

    fn claim(&mut self) {
        self.ynison.claimed = Some(Instant::now());
        let id = self.device_id().to_owned();
        self.send(Outgoing::Activate(id));
    }

    pub(super) fn poll_ynison(&mut self) {
        let incoming = self.ynison.remote.as_ref().map_or_default(|remote| remote.take());
        for event in incoming {
            match event {
                Incoming::State(shared) => self.apply_shared(shared),
                Incoming::Command(command) => self.obey(command),
                Incoming::Unavailable(problem) => {
                    log::warn(format_args!("ynison: {problem}"));
                    self.ynison.problem = Some(problem);
                    self.emit(Event::Devices);
                }
            }
        }
        if self.ynison.remote.is_none() {
            return;
        }
        let claiming = self.ynison.claimed.is_some_and(|at| at.elapsed() < CLAIM_TIMEOUT);
        if self.playing && !self.is_active_device() && !claiming && self.ynison.shared.is_some() {
            self.claim();
            self.publish_full(true);
            return;
        }
        if !self.is_active_device() {
            return;
        }
        let queue = self.local_queue();
        if self.ynison.sent_queue.as_ref() != Some(&queue) {
            let playing = self.local_playing();
            self.ynison.sent_queue = Some(queue.clone());
            self.ynison.sent_status = Some(playing.clone());
            self.ynison.sent_at = Some(Instant::now());
            self.send(Outgoing::Queue { queue, playing });
            return;
        }
        let playing = self.local_playing();
        let paused_changed = self.ynison.sent_status.as_ref().is_none_or(|sent| sent.paused != playing.paused);
        let stale = self.ynison.sent_at.is_none_or(|at| at.elapsed() >= STATUS_INTERVAL);
        if paused_changed || (stale && self.playing) {
            self.publish_status();
        }
    }

    /// Carries out what another device asked of this one while it plays; v2 sends these as commands.
    fn obey(&mut self, command: Command) {
        if !self.is_active_device() {
            return;
        }
        match command {
            Command::Play => self.set_playing(true),
            Command::Pause => self.set_playing(false),
            Command::Next => self.next(),
            Command::Previous => self.previous(),
            Command::Seek(position) => self.seek(position),
            Command::PlayItem(index) => self.play_index(index),
            Command::Speed(speed) => self.set_speed(speed as f32),
            Command::Repeat(repeat) => self.set_repeat(local_repeat(repeat)),
            Command::Shuffle(on) => self.set_shuffle(on),
            Command::Remove(indices) => self.remove_from_queue(&indices),
            Command::Move { from, to } => self.move_in_queue(from, to),
        }
        self.publish_status();
    }

    fn apply_shared(&mut self, shared: Shared) {
        let was_active = self.is_active_device();
        let handover = self.ynison.shared.is_some() && !was_active;
        self.ynison.problem = None;
        self.ynison.shared = Some(shared.clone());
        let active = self.is_active_device();
        let claimed = self.ynison.claimed.is_some_and(|at| at.elapsed() < CLAIM_TIMEOUT);
        if active {
            self.ynison.claimed = None;
        }
        if was_active && !active && self.playing {
            self.set_playing(false);
        }
        self.load_remote_titles(&shared.queue);
        let local = self.local_queue();
        if handover && active && !claimed && !shared.queue.is_empty() && ids(&shared.queue) != ids(&local.tracks) {
            self.take_over(shared);
            return self.emit(Event::Devices);
        }
        if active && shared.protocol == Protocol::V1 {
            self.follow_v1(&shared, &local);
        }
        self.emit(Event::Devices);
    }

    /// v1 has no commands: other devices change the shared state, and the active player follows the difference.
    fn follow_v1(&mut self, shared: &Shared, local: &LocalQueue) {
        let sent_index = self.ynison.sent_queue.as_ref().and_then(|queue| queue.index);
        if shared.index != local.index
            && shared.index != sent_index
            && ids(&shared.queue) == ids(&local.tracks)
            && let Some(index) = shared.index
        {
            self.ynison.sent_queue = Some(LocalQueue { index: Some(index), ..local.clone() });
            self.play_index(index);
        }
        let sent = self.ynison.sent_status.clone().unwrap_or_default();
        if shared.playing.paused != sent.paused && shared.playing.paused == self.playing {
            self.ynison.sent_status = Some(Playing { paused: shared.playing.paused, ..sent.clone() });
            self.set_playing(!shared.playing.paused);
        }
        if shared.playing.progress_ms.abs_diff(sent.progress_ms) > SEEK_TOLERANCE_MS
            && shared.playing.progress_ms.abs_diff(self.position_ms) > SEEK_TOLERANCE_MS
        {
            self.ynison.sent_status = Some(Playing { progress_ms: shared.playing.progress_ms, ..sent });
            self.seek(shared.playing.progress_ms);
        }
    }

    fn load_remote_titles(&mut self, queue: &[Playable]) {
        let wanted: Vec<String> = queue
            .iter()
            .take(REMOTE_TITLES)
            .filter(|playable| !self.ynison.remote_tracks.iter().any(|track| track.id == playable.id))
            .map(|playable| playable.id.clone())
            .collect();
        if wanted.is_empty() || self.is_active_device() || self.accounts.active.service.is_none() {
            return;
        }
        self.spawn(
            move |service| service.tracks(&wanted),
            |player, result| match result {
                Ok(tracks) => {
                    player.ynison.remote_tracks.extend(tracks);
                    let excess = player.ynison.remote_tracks.len().saturating_sub(REMOTE_TITLES);
                    player.ynison.remote_tracks.drain(..excess);
                    player.emit(Event::Devices);
                }
                Err(error) => log::warn(format_args!("ynison titles: {error}")),
            },
        );
    }

    /// Plays the shared queue here, from where the other device was.
    fn take_over(&mut self, shared: Shared) {
        let ids: Vec<String> = shared.queue.iter().map(|playable| playable.id.clone()).collect();
        let (index, position, playing) =
            (shared.index.unwrap_or_default(), shared.playing.progress_ms, !shared.playing.paused);
        let context = shared.context;
        self.request(
            move |service| service.tracks(&ids),
            move |player, tracks| {
                player.claim_queue();
                player.queue.replace(tracks, index);
                player.ynison.adopted = context;
                player.emit(Event::Queue);
                player.open_current(playing, position);
                player.publish_full(true);
            },
        );
    }

    pub fn play_here(&mut self) {
        let Some(shared) = self.ynison.shared.clone() else { return };
        if shared.queue.is_empty() {
            return;
        }
        self.claim();
        let shared = Shared { playing: Playing { paused: false, ..shared.playing.clone() }, ..shared };
        self.take_over(shared);
    }

    pub fn move_to(&mut self, device: &str) {
        self.publish_full(false);
        self.send(Outgoing::Activate(device.to_owned()));
        if self.playing {
            self.set_playing(false);
        }
    }

    fn command(&mut self, command: Command) {
        if self.ynison.shared.is_some() {
            self.send(Outgoing::Command(command));
        }
    }

    pub fn remote_toggle(&mut self) {
        let Some(paused) = self.ynison.shared.as_ref().map(|shared| shared.playing.paused) else { return };
        self.command(if paused { Command::Play } else { Command::Pause });
    }

    pub fn remote_skip(&mut self, forward: bool) {
        self.command(if forward { Command::Next } else { Command::Previous });
    }

    pub fn remote_seek(&mut self, forward: bool) {
        let Some(progress) = self.ynison.shared.as_ref().map(|shared| shared.playing.progress_ms) else { return };
        let delta = if forward { REMOTE_SEEK_MS } else { -REMOTE_SEEK_MS };
        self.command(Command::Seek(progress.saturating_add_signed(delta)));
    }

    pub fn remote_speed(&mut self, faster: bool) {
        let Some(speed) = self.ynison.shared.as_ref().map(|shared| shared.playing.speed) else { return };
        let step = if faster { REMOTE_SPEED_STEP } else { -REMOTE_SPEED_STEP };
        self.command(Command::Speed((speed + step).clamp(0.5, 2.0)));
    }

    pub fn remote_repeat(&mut self) {
        let Some(repeat) = self.ynison.shared.as_ref().map(|shared| local_repeat(shared.repeat)) else { return };
        self.command(Command::Repeat(shared_repeat(repeat.cycle())));
    }

    pub fn remote_shuffle(&mut self) {
        let Some(shuffle) = self.ynison.shared.as_ref().map(|shared| shared.shuffle) else { return };
        self.command(Command::Shuffle(!shuffle));
    }

    pub fn remote_play_item(&mut self, index: usize) {
        self.command(Command::PlayItem(index));
    }

    pub fn remote_remove(&mut self, index: usize) {
        self.command(Command::Remove(vec![index]));
    }

    pub fn remote_move(&mut self, from: usize, to: usize) {
        self.command(Command::Move { from, to });
    }
}
