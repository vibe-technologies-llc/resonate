use std::{
    io::{self, ErrorKind},
    net::{SocketAddr, TcpStream},
    time::{Duration, Instant},
};

use resonate_core::SourceId;
use resonate_providers::{Error, ProviderOp, Result};
use serde_json::{Value, json};
use tungstenite::{Message, WebSocket};

use crate::{SCHEME, SpotifyUri, uri::Kind};

const SMALLEST_READ: Duration = Duration::from_millis(1);
const COVER_SIZES_BEST_FIRST: [&str; 4] = ["xlarge", "large", "default", "small"];
const SPEED_AT_MOST: f32 = 4.0;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Command {
    Auth,
    State,
    Queue { limit: u8 },
    Play(Option<SpotifyUri>),
    Pause,
    Next,
    Previous,
    Seek(Duration),
    Volume(u8),
    Shuffle(bool),
    RepeatContext(bool),
    RepeatTrack(bool),
    Enqueue(SpotifyUri),
    Activate,
    Deactivate,
}

impl Command {
    #[must_use]
    pub fn enqueue(uri: SpotifyUri) -> Option<Self> {
        (uri.kind == Kind::Track).then_some(Self::Enqueue(uri))
    }

    #[must_use]
    pub fn json(&self) -> String {
        let named = |command: &str| format!(r#"{{"type":"command","command":"{command}"}}"#);
        let with = |command: &str, key: &str, value: Value| {
            format!(r#"{{"type":"command","command":"{command}","{key}":{value}}}"#)
        };

        match self {
            Self::Auth => named("get_auth_state"),
            Self::State => named("get_state"),
            Self::Queue { limit } => with("get_queue", "limit", json!(limit)),
            Self::Play(None) => named("play"),
            Self::Play(Some(uri)) => with("play", "uri", json!(uri.to_string())),
            Self::Pause => named("pause"),
            Self::Next => named("skip_next"),
            Self::Previous => named("skip_prev"),
            Self::Seek(to) => with("seek", "position_ms", json!(to.as_millis() as u64)),
            Self::Volume(volume) => with("set_volume", "volume", json!(volume)),
            Self::Shuffle(enabled) => with("set_shuffle", "enabled", json!(enabled)),
            Self::RepeatContext(enabled) => with("set_repeat_context", "enabled", json!(enabled)),
            Self::RepeatTrack(enabled) => with("set_repeat_track", "enabled", json!(enabled)),
            Self::Enqueue(uri) => with("add_to_queue", "uri", json!(uri.to_string())),
            Self::Activate => named("activate"),
            Self::Deactivate => named("deactivate"),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    Idle,
    Playing,
    Paused,
    Buffering,
}

impl Status {
    fn read(text: &str) -> Option<Self> {
        match text {
            "idle" => Some(Self::Idle),
            "playing" => Some(Self::Playing),
            "paused" => Some(Self::Paused),
            "buffering" => Some(Self::Buffering),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Repeat {
    Off,
    Context,
    Track,
}

impl Repeat {
    fn read(text: &str) -> Self {
        match text {
            "context" => Self::Context,
            "track" => Self::Track,
            _ => Self::Off,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EntityKind {
    Track,
    Episode,
    Ad,
    Other,
}

impl EntityKind {
    fn read(text: &str) -> Self {
        match text {
            "track" => Self::Track,
            "episode" => Self::Episode,
            "ad" => Self::Ad,
            _ => Self::Other,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Item {
    pub uri: Option<SpotifyUri>,
    pub kind: EntityKind,
    pub name: Option<String>,
    pub creators: Vec<String>,
    pub parent: Option<String>,
    pub length: Option<Duration>,
    pub cover: Option<String>,
}

impl Item {
    fn read(entity: &Value) -> Self {
        let decorations = &entity["decorations"];

        Self {
            uri: entity["uri"].as_str().and_then(SpotifyUri::parse),
            kind: EntityKind::read(entity["entity_type"].as_str().unwrap_or_default()),
            name: identity_name(decorations),
            creators: decorations["creators"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(creator_name)
                .collect(),
            parent: spoken(&decorations["parent"]["entity"]["decorations"]["identity"]["name"])
                .or_else(|| spoken(&decorations["parent"]["name"])),
            length: decorations["playback"]["duration_ms"]
                .as_u64()
                .map(Duration::from_millis),
            cover: cover_of(&decorations["visual_identity"]["cover"]),
        }
    }
}

fn spoken(value: &Value) -> Option<String> {
    value
        .as_str()
        .map(str::trim)
        .filter(|text| !text.is_empty())
        .map(str::to_owned)
}

fn identity_name(decorations: &Value) -> Option<String> {
    spoken(&decorations["identity"]["name"])
}

fn creator_name(creator: &Value) -> Option<String> {
    identity_name(&creator["entity"]["decorations"])
        .or_else(|| identity_name(&creator["decorations"]))
        .or_else(|| spoken(&creator["name"]))
}

fn cover_rank(cover: &Value) -> usize {
    match &cover["size"] {
        Value::String(name) => COVER_SIZES_BEST_FIRST
            .iter()
            .position(|known| known == name)
            .unwrap_or(COVER_SIZES_BEST_FIRST.len()),
        other => usize::MAX - other.as_u64().map_or(0, |size| size as usize),
    }
}

fn cover_of(covers: &Value) -> Option<String> {
    covers
        .as_array()?
        .iter()
        .filter(|cover| spoken(&cover["url"]).is_some())
        .min_by_key(|cover| cover_rank(cover))
        .and_then(|cover| spoken(&cover["url"]))
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Position {
    pub at: Duration,
    pub stamped_ms: u64,
    pub speed: f32,
    pub length: Option<Duration>,
}

impl Position {
    fn read(position: &Value) -> Option<Self> {
        let stamp = position["timestamp_ms"].as_u64();
        let speed = position["speed"].as_f64().unwrap_or(0.0) as f32;

        position.is_object().then(|| Self {
            at: Duration::from_millis(position["position_ms"].as_u64().unwrap_or(0)),
            stamped_ms: stamp.unwrap_or(0),
            speed: if stamp.is_some() { sane(speed) } else { 0.0 },
            length: None,
        })
    }

    #[must_use]
    pub fn now(&self, now_ms: u64) -> Duration {
        let elapsed_ms = now_ms.saturating_sub(self.stamped_ms) as f64;
        let advanced =
            Duration::try_from_secs_f64(elapsed_ms * f64::from(sane(self.speed)) / 1000.0)
                .unwrap_or(Duration::ZERO);
        let at = self.at.saturating_add(advanced);

        self.length.map_or(at, |length| at.min(length))
    }

    pub(crate) fn frozen(&self, now_ms: u64) -> Self {
        Self {
            at: self.now(now_ms),
            stamped_ms: now_ms,
            speed: 0.0,
            length: self.length,
        }
    }

    pub(crate) fn nought(now_ms: u64, length: Option<Duration>) -> Self {
        Self {
            at: Duration::ZERO,
            stamped_ms: now_ms,
            speed: 0.0,
            length,
        }
    }
}

fn sane(speed: f32) -> f32 {
    if speed.is_finite() {
        speed.clamp(0.0, SPEED_AT_MOST)
    } else {
        0.0
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Playback {
    pub status: Status,
    pub item: Option<Item>,
    pub context: Option<Item>,
    pub position: Option<Position>,
    pub volume: Option<u8>,
    pub active: bool,
    pub shuffle: bool,
    pub repeat: Repeat,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Event {
    Auth { logged_in: bool, active: bool },
    Playback(Box<Playback>),
    Track(Option<Item>),
    Status(Status),
    Position(Position),
    Queue { upcoming: Vec<Item> },
    Volume(Option<u8>),
    Device { active: bool },
    Context(Option<Item>),
    Options { shuffle: bool, repeat: Repeat },
    Accepted,
    Refused,
}

fn entity(value: &Value) -> Option<Item> {
    value.is_object().then(|| Item::read(value))
}

fn volume(value: &Value) -> Option<u8> {
    value["volume"].as_u64().map(|volume| volume.min(100) as u8)
}

fn active(value: &Value) -> bool {
    value["is_active"]
        .as_bool()
        .or_else(|| value["active"].as_bool())
        .unwrap_or(false)
}

fn options(value: &Value) -> (bool, Repeat) {
    let options = if value["options"].is_object() {
        &value["options"]
    } else {
        value
    };

    (
        options["shuffle"].as_bool().unwrap_or(false),
        Repeat::read(options["repeat"].as_str().unwrap_or_default()),
    )
}

fn status(value: &Value) -> Status {
    value["status"]
        .as_str()
        .and_then(Status::read)
        .unwrap_or(Status::Idle)
}

impl Event {
    #[must_use]
    pub fn read(text: &str) -> Option<Self> {
        let value: Value = serde_json::from_str(text).ok()?;
        let kind = value["type"].as_str()?;

        let event = match kind {
            "auth_state" => Self::Auth {
                logged_in: value["logged_in"].as_bool().unwrap_or(false),
                active: active(&value),
            },

            "playback_state" => {
                let (shuffle, repeat) = options(&value);
                Self::Playback(Box::new(Playback {
                    status: status(&value),
                    item: entity(&value["item"]),
                    context: entity(&value["context"]),
                    position: Position::read(&value["position"]),
                    volume: volume(&value),
                    active: active(&value),
                    shuffle,
                    repeat,
                }))
            }

            "track_changed" => Self::Track(entity(&value["item"])),
            "playback_changed" => Self::Status(status(&value)),
            "position_sync" => Self::Position(Position::read(&value["position"])?),
            "queue_changed" => Self::Queue {
                upcoming: value["upcoming"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(|entry| entity(&entry["item"]))
                    .collect(),
            },
            "volume_changed" => Self::Volume(volume(&value)),
            "device_changed" => Self::Device {
                active: active(&value),
            },
            "context_changed" => Self::Context(entity(&value["context"])),

            "options_changed" => {
                let (shuffle, repeat) = options(&value);
                Self::Options { shuffle, repeat }
            }

            "command_result" => Self::Accepted,

            "error" => {
                tracing::warn!(
                    message = value["message"].as_str().unwrap_or_default(),
                    "soloist refused a command"
                );
                Self::Refused
            }

            other => {
                tracing::debug!(kind = other, "a soloist event this build does not read");
                return None;
            }
        };

        Some(event)
    }
}

pub struct Socket {
    inner: WebSocket<TcpStream>,
}

fn provider() -> SourceId {
    SourceId::new(SCHEME).expect("a source name that is usable")
}

fn io_failed(source: io::Error) -> Error {
    Error::Io {
        provider: provider(),
        op: ProviderOp::Control,
        source,
    }
}

fn closed() -> Error {
    io_failed(io::Error::from(ErrorKind::ConnectionAborted))
}

fn failed(error: tungstenite::Error) -> Error {
    match error {
        tungstenite::Error::Io(source) => io_failed(source),
        tungstenite::Error::ConnectionClosed | tungstenite::Error::AlreadyClosed => closed(),
        other => io_failed(io::Error::other(other)),
    }
}

fn timed_out(error: &tungstenite::Error) -> bool {
    matches!(
        error,
        tungstenite::Error::Io(source)
            if matches!(source.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut)
    )
}

impl Socket {
    pub fn connect(addr: SocketAddr, within: Duration) -> Result<Self> {
        if !addr.ip().is_loopback() {
            return Err(Error::Untrusted {
                provider: provider(),
                op: ProviderOp::Control,
            });
        }

        let within = within.max(SMALLEST_READ);
        let stream = TcpStream::connect_timeout(&addr, within).map_err(io_failed)?;

        stream.set_read_timeout(Some(within)).map_err(io_failed)?;
        stream.set_write_timeout(Some(within)).map_err(io_failed)?;

        let (inner, _) = tungstenite::client(format!("ws://{addr}/"), stream)
            .map_err(|error| io_failed(io::Error::other(error)))?;

        Ok(Self { inner })
    }

    pub fn send(&mut self, command: &Command) -> Result<()> {
        self.inner
            .send(Message::text(command.json()))
            .map_err(failed)
    }

    pub fn next(&mut self, within: Duration) -> Result<Option<Event>> {
        let deadline = Instant::now() + within;

        loop {
            let left = deadline
                .saturating_duration_since(Instant::now())
                .max(SMALLEST_READ);

            self.inner
                .get_ref()
                .set_read_timeout(Some(left))
                .map_err(io_failed)?;

            match self.inner.read() {
                Ok(Message::Text(text)) => {
                    if let Some(event) = Event::read(text.as_str()) {
                        return Ok(Some(event));
                    }
                }

                Ok(Message::Close(_)) => return Err(closed()),
                Ok(_) => {}
                Err(error) if timed_out(&error) => return Ok(None),
                Err(error) => return Err(failed(error)),
            }

            if Instant::now() >= deadline {
                return Ok(None);
            }
        }
    }
}
