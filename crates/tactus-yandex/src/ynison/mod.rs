mod v1;
mod v2;

use crate::parse::Json;
use serde_json::{Map, Value, json};
use std::net::TcpStream;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use tactus_api::error::{Error, Result};
use tactus_api::proxy::encode_component;
use tungstenite::client::IntoClientRequest;
use tungstenite::http::HeaderValue;
use tungstenite::stream::MaybeTlsStream;
use tungstenite::{Message, WebSocket};

const REDIRECTOR: &str = "wss://ynison.music.yandex.ru/redirector.YnisonRedirectService/GetRedirectToYnison";
const APP_NAME: &str = "yandex-music";
const FROM: &str = "desktop_win-own_tracks-track-default";
const READ_TIMEOUT: Duration = Duration::from_millis(250);
const HANDSHAKE_TIMEOUT: Duration = Duration::from_secs(10);
const PING_INTERVAL: Duration = Duration::from_secs(20);
const PING_TIMEOUT: Duration = Duration::from_secs(20);
const DEFAULT_BACKOFF_MS: [u64; 4] = [0, 1000, 5000, 30000];
const JITTER_MS: u64 = 250;
const REBALANCE_SERIES: Duration = Duration::from_secs(60);
const GRPC_UNAUTHENTICATED: i64 = 16;
const GRPC_PERMISSION_DENIED: i64 = 7;
const GRPC_FAILED_PRECONDITION: i64 = 9;
const DEVICE_DISPLACED: &str = "400090001";
const FALLBACK_REQUIRED: &str = "400090004";
const PROTOCOL_UNSUPPORTED: &str = "400090005";
const REBALANCE: [&str; 2] = ["300100001", "300100002"];
const FALLBACK_DETAILS: [(&str, &str); 3] = [
    ("contract_code", "CONTRACT_V1_FALLBACK_REQUIRED"),
    ("reason", "ACTIVE_DEVICE_USES_V1"),
    ("command_applied", "false"),
];

type Socket = WebSocket<MaybeTlsStream<TcpStream>>;

/// The server speaks v2 unless the device that is playing only knows v1.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Protocol {
    V1,
    #[default]
    V2,
}

impl Protocol {
    fn state_path(self) -> &'static str {
        match self {
            Protocol::V1 => "/ynison_state.YnisonStateService/PutYnisonState",
            Protocol::V2 => "/ynison_state.v2.YnisonStateService/PutYnisonState",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Identity {
    pub id: String,
    pub title: String,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Device {
    pub id: String,
    pub title: String,
    pub kind: String,
    pub volume: f64,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Playing {
    pub paused: bool,
    pub progress_ms: u64,
    pub duration_ms: u64,
    pub speed: f64,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Playable {
    pub id: String,
    pub album_id: String,
    pub title: String,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Repeat {
    #[default]
    Off,
    One,
    All,
}

/// Where the local queue came from, so other devices can show and continue it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Source {
    #[default]
    Various,
    Album(String),
    Artist(String),
    Playlist(String),
    Wave(Vec<String>),
}

/// The server's own description of a queue. Sending it back keeps the wave session and track sources
/// another device set up, instead of rebuilding the queue from bare track ids.
#[derive(Clone, Debug, PartialEq)]
pub struct QueueContext {
    protocol: Protocol,
    queue: Value,
}

impl QueueContext {
    pub fn new(protocol: Protocol, queue: Value) -> Self {
        Self { protocol, queue }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct LocalQueue {
    pub tracks: Vec<Playable>,
    pub index: Option<usize>,
    pub source: Source,
    pub repeat: Repeat,
    pub shuffle: bool,
    pub context: Option<QueueContext>,
}

/// A remote control action. Queue positions count in play order.
#[derive(Clone, Debug, PartialEq)]
pub enum Command {
    Play,
    Pause,
    Next,
    Previous,
    Seek(u64),
    PlayItem(usize),
    Speed(f64),
    Repeat(Repeat),
    Shuffle(bool),
    Remove(Vec<usize>),
    Move { from: usize, to: usize },
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Shared {
    pub devices: Vec<Device>,
    pub active: Option<String>,
    pub queue: Vec<Playable>,
    pub index: Option<usize>,
    pub playing: Playing,
    pub repeat: Repeat,
    pub shuffle: bool,
    pub protocol: Protocol,
    pub context: Option<QueueContext>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Outgoing {
    Full { queue: LocalQueue, playing: Playing, active: bool },
    Status(Playing),
    Queue { queue: LocalQueue, playing: Playing },
    Command(Command),
    Activate(String),
    Volume { device: String, volume: f64 },
}

#[derive(Clone, Debug, PartialEq)]
pub enum Incoming {
    State(Shared),
    /// Another device asks this one, the active player, to do something. Only v2 sends these.
    Command(Command),
    Unavailable(String),
}

/// What the link knows about the shared queue: the raw entries in list order and the order they play in.
#[derive(Clone, Debug, Default)]
struct Known {
    shared: Shared,
    list: Vec<Value>,
    current: Option<usize>,
    shuffle: Vec<usize>,
    order: Vec<usize>,
    revision: String,
}

impl Known {
    fn arrange(&mut self, playables: Vec<Playable>) {
        let order = play_order(playables.len(), &self.shuffle);
        self.shared.shuffle = order.is_some();
        self.order = order.unwrap_or_else(|| (0..playables.len()).collect());
        self.shared.index = self.current.and_then(|current| self.order.iter().position(|index| *index == current));
        self.shared.queue = self.order.iter().filter_map(|index| playables.get(*index).cloned()).collect();
    }

    fn list_index(&self, position: usize) -> Option<usize> {
        self.order.get(position).copied()
    }
}

fn play_order(len: usize, shuffle: &[usize]) -> Option<Vec<usize>> {
    let mut seen = vec![false; len];
    let valid = shuffle.len() == len
        && len > 0
        && shuffle.iter().all(|index| seen.get_mut(*index).is_some_and(|seen| !std::mem::replace(seen, true)));
    valid.then(|| shuffle.to_vec())
}

fn indices(value: &Value) -> Vec<usize> {
    value
        .as_array()
        .map_or_default(Vec::as_slice)
        .iter()
        .filter_map(|index| usize::try_from(index.as_u64()?).ok())
        .collect()
}

fn speed(value: &Value) -> f64 {
    let speed = value.as_f64().or_else(|| value.as_str()?.parse().ok()).unwrap_or(1.0);
    if speed > 0.0 { speed } else { 1.0 }
}

fn now_ms() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |elapsed| elapsed.as_millis() as u64)
}

fn failure(error: impl std::fmt::Display) -> Error {
    Error::Api(format!("ynison: {error}"))
}

pub struct Versions {
    device: String,
    counter: AtomicU64,
}

impl Versions {
    pub fn new(device: &str) -> Self {
        Self { device: device.to_owned(), counter: AtomicU64::new(now_ms() * 1000) }
    }

    fn next(&self) -> Value {
        let version = self.counter.fetch_add(1, Ordering::Relaxed);
        json!({ "device_id": self.device, "version": version, "timestamp_ms": now_ms() })
    }

    /// A random UUID, the form v2 requires for revisions and request ids.
    fn request_id(&self) -> String {
        use std::hash::{BuildHasher, Hasher};
        let count = self.counter.fetch_add(1, Ordering::Relaxed);
        let random = |salt: u64| {
            let mut hasher = std::collections::hash_map::RandomState::new().build_hasher();
            hasher.write_u64(count ^ salt);
            hasher.finish()
        };
        let (high, low) = (random(0), random(u64::MAX));
        let high = (high & !0xf000) | 0x4000;
        let low = (low & !(0b11 << 62)) | (0b10 << 62);
        format!(
            "{:08x}-{:04x}-{:04x}-{:04x}-{:012x}",
            high >> 32,
            (high >> 16) & 0xffff,
            high & 0xffff,
            low >> 48,
            low & 0xffff_ffff_ffff
        )
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ServerError {
    pub message: String,
    pub grpc_code: Option<i64>,
    pub http_code: Option<i64>,
    pub error_code: String,
    pub backoff_ms: Vec<u64>,
    pub go_away_seconds: Option<u64>,
    details: Vec<(String, String)>,
}

impl ServerError {
    fn parse(error: &Value) -> Self {
        let mut details: Vec<(String, String)> = Vec::new();
        for key in ["extra_headers", "details"] {
            for (name, value) in error.at(key).as_object().into_iter().flatten() {
                let value = value.as_str().map_or_else(|| value.to_string(), str::to_owned);
                details.retain(|(known, _)| *known != name.to_lowercase());
                details.push((name.to_lowercase(), value));
            }
        }
        let detail = |name: &str| {
            details.iter().find(|(known, _)| known == name).map_or_default(|(_, value)| value.trim().to_owned())
        };
        let number = |value: &Value| value.as_i64().or_else(|| value.as_str()?.trim().parse().ok());
        Self {
            message: Some(error.text("message"))
                .filter(|message| !message.is_empty())
                .unwrap_or("Ynison error")
                .to_owned(),
            grpc_code: number(error.at("grpc_code")),
            http_code: number(error.at("http_code")),
            error_code: detail("ynison-error-code"),
            backoff_ms: detail("ynison-backoff-millis")
                .split(':')
                .filter_map(|part| part.trim().parse().ok())
                .collect(),
            go_away_seconds: detail("ynison-go-away-for-seconds").parse().ok().filter(|seconds| *seconds > 0),
            details,
        }
    }

    fn detail(&self, name: &str) -> &str {
        self.details.iter().find(|(known, _)| known == name).map_or("", |(_, value)| value.as_str())
    }

    pub fn unauthorized(&self) -> bool {
        matches!(self.grpc_code, Some(GRPC_UNAUTHENTICATED | GRPC_PERMISSION_DENIED))
            || matches!(self.http_code, Some(401 | 403))
    }

    pub fn displaced(&self) -> bool {
        self.error_code == DEVICE_DISPLACED
    }

    /// The server moves this connection to another host and wants it back at once.
    pub fn rebalance(&self) -> bool {
        REBALANCE.contains(&self.error_code.as_str())
    }

    /// The server refuses v2, either outright or because the playing device only speaks v1.
    pub fn wants_v1(&self) -> bool {
        if self.grpc_code != Some(GRPC_FAILED_PRECONDITION) {
            return false;
        }
        self.error_code == PROTOCOL_UNSUPPORTED
            || (self.error_code == FALLBACK_REQUIRED
                && !self.detail("rid").is_empty()
                && FALLBACK_DETAILS.iter().all(|(name, value)| self.detail(name).eq_ignore_ascii_case(value)))
    }
}

pub fn protocol(identity: &Identity, extra: &[(&str, &str)]) -> String {
    let mut fields = Map::new();
    fields.insert("Ynison-Device-Id".into(), identity.id.clone().into());
    fields.insert("Ynison-Device-Info".into(), json!({ "app_name": identity.title, "type": "1" }).to_string().into());
    for (key, value) in extra {
        fields.insert((*key).into(), (*value).into());
    }
    format!("Bearer, v2, {}", encode_component(&Value::Object(fields).to_string()))
}

enum Failure {
    Retry(String),
    Server(Box<ServerError>),
    Unauthorized(String),
}

impl From<Error> for Failure {
    fn from(error: Error) -> Self {
        Failure::Retry(error.to_string())
    }
}

fn open(url: &str, token: &str, protocol: &str) -> std::result::Result<Socket, Failure> {
    let mut request = url.into_client_request().map_err(failure)?;
    let headers = request.headers_mut();
    headers.insert("Sec-WebSocket-Protocol", HeaderValue::from_str(protocol).map_err(failure)?);
    headers.insert("Origin", HeaderValue::from_static("https://music.yandex.ru"));
    headers.insert("Authorization", HeaderValue::from_str(&format!("OAuth {token}")).map_err(failure)?);
    let host = request.uri().host().ok_or_else(|| failure("no host"))?.to_owned();
    let stream = tactus_net::open_stream(&host, 443).map_err(failure)?;
    stream.set_read_timeout(Some(HANDSHAKE_TIMEOUT)).map_err(failure)?;
    match tungstenite::client_tls(request, stream) {
        Ok((socket, _)) => Ok(socket),
        Err(tungstenite::HandshakeError::Failure(tungstenite::Error::Http(response)))
            if matches!(response.status().as_u16(), 401 | 403) =>
        {
            Err(Failure::Unauthorized(format!("ynison: HTTP {}", response.status())))
        }
        Err(error) => Err(Failure::Retry(failure(error).to_string())),
    }
}

enum Frame {
    Json(Value),
    Control,
    Idle,
}

fn read_frame(socket: &mut Socket) -> Result<Frame> {
    match socket.read() {
        Ok(Message::Text(text)) => serde_json::from_str(&text).map(Frame::Json).map_err(failure),
        Ok(Message::Close(frame)) => Err(failure(format!("closed {frame:?}"))),
        Ok(_) => Ok(Frame::Control),
        Err(tungstenite::Error::Io(error))
            if matches!(error.kind(), std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut) =>
        {
            Ok(Frame::Idle)
        }
        Err(error) => Err(failure(error)),
    }
}

fn set_read_timeout(socket: &Socket, timeout: Duration) -> Result<()> {
    if let MaybeTlsStream::NativeTls(stream) = socket.get_ref() {
        stream.get_ref().set_read_timeout(Some(timeout))?;
    }
    Ok(())
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct KeepAlive {
    pub interval: Duration,
    pub timeout: Duration,
}

impl KeepAlive {
    fn parse(params: &Value) -> Self {
        let seconds = |key: &str, default: Duration| {
            params.id(key).parse::<u64>().ok().filter(|seconds| *seconds > 0).map_or(default, Duration::from_secs)
        };
        Self {
            interval: seconds("keep_alive_time_seconds", PING_INTERVAL),
            timeout: seconds("keep_alive_timeout_seconds", PING_TIMEOUT),
        }
    }
}

fn connect(
    token: &str,
    identity: &Identity,
    protocol_version: Protocol,
) -> std::result::Result<(Socket, KeepAlive), Failure> {
    let mut redirect = open(REDIRECTOR, token, &protocol(identity, &[]))?;
    let deadline = Instant::now() + HANDSHAKE_TIMEOUT;
    let target = loop {
        match read_frame(&mut redirect)? {
            Frame::Json(target) => break target,
            _ if Instant::now() >= deadline => return Err(Failure::Retry("ynison: no redirect".into())),
            _ => {}
        }
    };
    let _ = redirect.close(None);
    if let Some(error) = target.get("error") {
        return Err(Failure::Server(Box::new(ServerError::parse(error))));
    }
    let (host, ticket, session) = (target.text("host"), target.text("redirect_ticket"), target.id("session_id"));
    if host.is_empty() || ticket.is_empty() || session.is_empty() {
        return Err(Failure::Retry(failure(target).to_string()));
    }
    let extra = [("Ynison-Redirect-Ticket", ticket), ("Ynison-Session-Id", session.as_str())];
    let url = format!("wss://{host}{}", protocol_version.state_path());
    let socket = open(&url, token, &protocol(identity, &extra))?;
    set_read_timeout(&socket, READ_TIMEOUT)?;
    Ok((socket, KeepAlive::parse(target.at("keep_alive_params"))))
}

pub struct Link {
    commands: Sender<Outgoing>,
    events: Receiver<Incoming>,
    stop: Arc<AtomicBool>,
}

impl Link {
    /// `quiet` asks the server not to send events while another device plays, which saves traffic
    /// but leaves the device list and the other device's state stale until this one plays again.
    pub fn start(token: String, identity: Identity, quiet: bool) -> Link {
        let (commands, inbox) = mpsc::channel();
        let (outbox, events) = mpsc::channel();
        let stop = Arc::new(AtomicBool::new(false));
        let running = stop.clone();
        std::thread::spawn(move || {
            let context = Context {
                identity: &identity,
                versions: Versions::new(&identity.id),
                inbox: &inbox,
                outbox: &outbox,
                stop: &running,
                quiet,
            };
            run(&token, &context);
        });
        Link { commands, events, stop }
    }

    pub fn send(&self, outgoing: Outgoing) {
        let _ = self.commands.send(outgoing);
    }

    pub fn take(&self) -> Vec<Incoming> {
        self.events.try_iter().collect()
    }
}

impl Drop for Link {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

fn pause(stop: &AtomicBool, wait: Duration) {
    let deadline = Instant::now() + wait;
    while !stop.load(Ordering::Relaxed) && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(100).min(deadline - Instant::now()));
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Backoff {
    schedule: Vec<u64>,
    attempt: usize,
    rebalanced: Option<Instant>,
}

impl Default for Backoff {
    fn default() -> Self {
        Self { schedule: DEFAULT_BACKOFF_MS.to_vec(), attempt: 0, rebalanced: None }
    }
}

impl Backoff {
    pub fn reset(&mut self) {
        self.attempt = 0;
    }

    pub fn adopt(&mut self, schedule: &[u64]) {
        if !schedule.is_empty() {
            self.schedule = schedule.to_vec();
        }
    }

    pub fn delay(&mut self) -> Duration {
        self.attempt += 1;
        let base = self.schedule[(self.attempt - 1).min(self.schedule.len() - 1)];
        Duration::from_millis(base + now_ms() % JITTER_MS)
    }

    /// The first rebalance in a minute reconnects at once; a series of them backs off like any failure.
    fn rebalance(&mut self) -> Duration {
        let recent = self.rebalanced.is_some_and(|at| at.elapsed() < REBALANCE_SERIES);
        self.rebalanced = Some(Instant::now());
        if recent { self.delay() } else { Duration::ZERO }
    }
}

enum Verdict {
    Wait(Duration),
    Stop,
}

fn judge(error: &ServerError, backoff: &mut Backoff) -> Verdict {
    backoff.adopt(&error.backoff_ms);
    if error.unauthorized() || error.displaced() {
        return Verdict::Stop;
    }
    if error.rebalance() {
        return Verdict::Wait(backoff.rebalance());
    }
    match error.go_away_seconds {
        Some(seconds) => Verdict::Wait(Duration::from_secs(seconds)),
        None => Verdict::Wait(backoff.delay()),
    }
}

struct Context<'a> {
    identity: &'a Identity,
    versions: Versions,
    inbox: &'a Receiver<Outgoing>,
    outbox: &'a Sender<Incoming>,
    stop: &'a AtomicBool,
    quiet: bool,
}

/// One connection's view of the conversation with the server.
struct Session<'a> {
    context: &'a Context<'a>,
    protocol: Protocol,
    known: Known,
    connected: bool,
    intercept: bool,
    active: bool,
}

impl Session<'_> {
    fn encode(&mut self, outgoing: &Outgoing) -> Vec<Value> {
        let Context { identity, versions, .. } = self.context;
        match self.protocol {
            Protocol::V1 => {
                if let Outgoing::Activate(device) = outgoing
                    && *device == identity.id
                    && self.known.shared.active.is_none()
                {
                    self.intercept = true;
                    return Vec::new();
                }
                let intercept = matches!(outgoing, Outgoing::Full { .. } | Outgoing::Queue { .. })
                    && std::mem::take(&mut self.intercept);
                v1::encode(identity, versions, &self.known, outgoing, intercept).into_iter().collect()
            }
            Protocol::V2 => {
                let message = v2::encode(identity, versions, &self.known, outgoing, self.connected);
                self.connected |= matches!(outgoing, Outgoing::Full { .. });
                message.into_iter().collect()
            }
        }
    }

    fn decode(&mut self, value: &Value) -> std::result::Result<Vec<Incoming>, Box<ServerError>> {
        self.known.shared.protocol = self.protocol;
        match self.protocol {
            Protocol::V1 => v1::decode(value, &mut self.known),
            Protocol::V2 => v2::decode(value, &mut self.known),
        }
    }

    /// Asks the server to hold events once another device takes over, when the user chose that.
    fn quiet_messages(&mut self) -> Vec<Value> {
        let active = self.known.shared.active.as_deref() == Some(self.context.identity.id.as_str());
        let became_passive = std::mem::replace(&mut self.active, active) && !active;
        if self.context.quiet && became_passive { vec![self.session_params()] } else { Vec::new() }
    }

    fn session_params(&self) -> Value {
        match self.protocol {
            Protocol::V1 => v1::session_params(&self.context.versions),
            Protocol::V2 => v2::session_params(&self.context.versions),
        }
    }
}

fn session(
    socket: &mut Socket,
    keep_alive: KeepAlive,
    session: &mut Session<'_>,
    full: &mut Option<Outgoing>,
    backoff: &mut Backoff,
) -> std::result::Result<(), Failure> {
    let Context { inbox, outbox, stop, .. } = session.context;
    let announce = full.clone().unwrap_or(Outgoing::Full {
        queue: LocalQueue::default(),
        playing: Playing { paused: true, speed: 1.0, ..Playing::default() },
        active: false,
    });
    let passive = !matches!(announce, Outgoing::Full { active: true, .. });
    session.active = !passive;
    let mut pending = vec![announce];
    let mut first = true;
    let (mut heard, mut pinged) = (Instant::now(), Instant::now());
    while !stop.load(Ordering::Relaxed) {
        pending.extend(inbox.try_iter());
        let mut frames = Vec::new();
        for outgoing in pending.drain(..) {
            if matches!(outgoing, Outgoing::Full { .. }) {
                *full = Some(outgoing.clone());
            }
            frames.extend(session.encode(&outgoing));
            if std::mem::take(&mut first) && session.context.quiet && passive {
                frames.push(session.session_params());
            }
        }
        for frame in frames {
            socket.send(Message::Text(frame.to_string().into())).map_err(failure)?;
        }
        if pinged.elapsed() >= keep_alive.interval {
            socket.send(Message::Ping(Vec::new().into())).map_err(failure)?;
            pinged = Instant::now();
        }
        match read_frame(socket)? {
            Frame::Json(value) => {
                heard = Instant::now();
                let incoming = session.decode(&value).map_err(Failure::Server)?;
                backoff.reset();
                for frame in session.quiet_messages() {
                    socket.send(Message::Text(frame.to_string().into())).map_err(failure)?;
                }
                for event in incoming {
                    let _ = outbox.send(event);
                }
            }
            Frame::Control => heard = Instant::now(),
            Frame::Idle if heard.elapsed() >= keep_alive.interval + keep_alive.timeout => {
                return Err(Failure::Retry("ynison: the server stopped answering".into()));
            }
            Frame::Idle => {}
        }
    }
    Ok(())
}

fn run(token: &str, context: &Context<'_>) {
    let mut full: Option<Outgoing> = None;
    let mut backoff = Backoff::default();
    let mut protocol_version = Protocol::V2;
    while !context.stop.load(Ordering::Relaxed) {
        let result = connect(token, context.identity, protocol_version).and_then(|(mut socket, keep_alive)| {
            let mut state = Session {
                context,
                protocol: protocol_version,
                known: Known::default(),
                connected: false,
                intercept: false,
                active: false,
            };
            let result = session(&mut socket, keep_alive, &mut state, &mut full, &mut backoff);
            let _ = socket.close(None);
            result
        });
        let verdict = match result {
            Ok(()) => return,
            Err(Failure::Retry(reason)) => {
                let _ = context.outbox.send(Incoming::Unavailable(reason));
                Verdict::Wait(backoff.delay())
            }
            Err(Failure::Unauthorized(reason)) => {
                let _ = context.outbox.send(Incoming::Unavailable(reason));
                Verdict::Stop
            }
            Err(Failure::Server(error)) if protocol_version == Protocol::V2 && error.wants_v1() => {
                protocol_version = Protocol::V1;
                Verdict::Wait(Duration::ZERO)
            }
            Err(Failure::Server(error)) => {
                if !error.rebalance() {
                    let _ = context.outbox.send(Incoming::Unavailable(error.message.clone()));
                }
                judge(&error, &mut backoff)
            }
        };
        match verdict {
            Verdict::Wait(wait) => pause(context.stop, wait),
            Verdict::Stop => return,
        }
    }
}

#[cfg(test)]
mod tests;
