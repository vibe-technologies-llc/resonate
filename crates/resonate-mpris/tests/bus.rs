use std::{
    collections::HashMap,
    env, fs,
    io::Cursor,
    iter,
    net::{TcpListener, TcpStream},
    path::{Path, PathBuf},
    process::{self, Command as Process},
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering},
    },
    thread,
    time::{Duration, Instant, UNIX_EPOCH},
};

use crossbeam_channel::{Receiver, Sender, unbounded};
use parking_lot::Mutex;
use resonate_codec::{Error as CodecError, Result as CodecResult};
use resonate_core::{
    ChannelLayout, FrameSpan, Frames, Gain, MediaLocation, Meter, Metering, PlaylistId,
    SampleFormat, SampleRate, SourceId, TrackId, Volume, ZoneId,
};
use resonate_engine::{
    AudioSource, Backend, Command, EngineConfig, Media, MediaProvider, NodeName, Opener, Placement,
    PlaybackState, Player, QueueItem, Reading, RepeatMode, SinkChange, SinkFormats, SinkId,
    SinkInfo, SinkResult, SinkStream, Sources, Span, StreamClock, StreamCommand, StreamRequest,
    Surveyor, Until, Words,
};
use resonate_mpris::{
    Answering, Call, Error as MprisError, Fault, Heard, Host, Mpris, Opened, PlaybackStatus,
    PlayerName, PlaylistInfo, PlaylistOrder, Playlists, Queueing, ROWS_A_CALL, Reloadable,
    Reloaded, Running, Seeking, Session, Tunable, Tuned, watch_the_meter,
};
use zbus::{
    OwnedObjectPath, OwnedVariant,
    fdo::ObjectManager,
    interface,
    message::Header,
    names::{BusName, OwnedUniqueName, WellKnownName},
};

use crate::blocking::{Connection, Proxy, connection, fdo::DBusProxy};

const REQUIRED_BY: &str = "RESONATE_MPRIS_BUS_TESTS";
const RATE: u32 = 44_100;
const CHANNELS: u16 = 2;
const SECONDS: usize = 30;
const OBJECT_PATH: &str = "/org/mpris/MediaPlayer2";
const ROOT: &str = "org.mpris.MediaPlayer2";
const PLAYER: &str = "org.mpris.MediaPlayer2.Player";
const TRACK_LIST: &str = "org.mpris.MediaPlayer2.TrackList";
const PLAYLISTS: &str = "org.mpris.MediaPlayer2.Playlists";
const RESONATE: &str = "org.resonate.Player1";
const SET_SLEEP: &str = "SetSleep";
const SLEEP: &str = "Sleep";
const PROPERTIES: &str = "org.freedesktop.DBus.Properties";
const NO_PLAYLIST: &str = "/org/resonate/playlist/none";
const NO_TRACK: &str = "/org/mpris/MediaPlayer2/TrackList/NoTrack";
const BUS_NAME: &str = "org.mpris.MediaPlayer2.resonate";
const BUS_NAME_PREFIX: &str = "org.mpris.MediaPlayer2.resonate.";
const UTF8: u8 = 3;
const FRONT_COVER: u8 = 3;
const PATIENCE: Duration = Duration::from_secs(15);
const SETTLE: Duration = Duration::from_millis(500);
const ON_A_BUS_OF_ITS_OWN: &str = "RESONATE_ON_A_BUS_OF_ITS_OWN";
const NOTIFICATIONS: &str = "org.freedesktop.Notifications";
const NOTIFICATIONS_PATH: &str = "/org/freedesktop/Notifications";
const RAISED: u32 = 41;
const PORTAL: &str = "org.freedesktop.portal.Desktop";
const PORTAL_PATH: &str = "/org/freedesktop/portal/desktop";
const PORTAL_REQUESTS: &str = "/org/freedesktop/portal/desktop/request";
const SUSPEND_AND_IDLE: u32 = 12;
const IDENTITY: &str = "Resonate";
const SYSTEM_BUS_TOO: &str = r#"DBUS_SYSTEM_BUS_ADDRESS="$DBUS_SESSION_BUS_ADDRESS" exec "$@""#;
const NETWORK_MANAGER: &str = "org.freedesktop.NetworkManager";
const NETWORK_MANAGER_PATH: &str = "/org/freedesktop/NetworkManager";
const BLUEZ: &str = "org.bluez";
const FIRST_ADAPTER: &str = "/org/bluez/hci0";
const PLUGGED_IN_LATER: &str = "/org/bluez/hci1";
const A_BUS_WITH_NOTHING_TO_ACTIVATE: &str = r#"<!DOCTYPE busconfig PUBLIC
 "-//freedesktop//DTD D-Bus Bus Configuration 1.0//EN"
 "http://www.freedesktop.org/standards/dbus/1.0/busconfig.dtd">
<busconfig>
  <type>session</type>
  <listen>unix:tmpdir=/tmp</listen>
  <policy context="default">
    <allow send_destination="*"/>
    <allow receive_sender="*"/>
    <allow own="*"/>
  </policy>
</busconfig>
"#;

struct Tree {
    root: PathBuf,
}

impl Tree {
    fn new() -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(0);

        let root = env::temp_dir().join(format!(
            "resonate-mpris-{}-{}",
            process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));

        fs::create_dir_all(&root).expect("a writable temporary directory");
        Self { root }
    }

    fn wav(&self, name: &str) -> PathBuf {
        let path = self.root.join(name);

        fs::write(&path, wav()).expect("a writable temporary file");
        path
    }

    fn linked(&self, name: &str, to: &Path) -> PathBuf {
        let path = self.root.join(name);

        fs::hard_link(to, &path).expect("a hard link inside the temporary folder");
        path
    }

    fn untitled(&self, name: &str) -> PathBuf {
        let path = self.root.join(name);

        fs::write(&path, wav_naming(&[])).expect("a writable temporary file");
        path
    }

    fn pictured(&self, name: &str) -> PathBuf {
        let path = self.root.join(name);

        fs::write(&path, [id3(&png()), wav()].concat()).expect("a writable temporary file");
        path
    }

    fn flac(&self, name: &str, comments: &[(&str, &str)]) -> PathBuf {
        let path = self.root.join(name);

        fs::write(&path, flac(comments)).expect("a writable temporary file");
        path
    }
}

impl Drop for Tree {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

fn wav() -> Vec<u8> {
    wav_naming(&[
        (b"INAM", "Slow Water"),
        (b"IART", "Example Band"),
        (b"IPRD", "Low Tide"),
    ])
}

fn wav_naming(names: &[(&[u8; 4], &str)]) -> Vec<u8> {
    let frames = RATE as usize * SECONDS;
    let mut data = Vec::with_capacity(frames * usize::from(CHANNELS) * 2);

    for n in 0..frames * usize::from(CHANNELS) {
        data.extend_from_slice(&((n % 30_000) as i16).to_le_bytes());
    }

    let align = CHANNELS * 2;
    let mut fmt = Vec::new();

    fmt.extend_from_slice(&1_u16.to_le_bytes());
    fmt.extend_from_slice(&CHANNELS.to_le_bytes());
    fmt.extend_from_slice(&RATE.to_le_bytes());
    fmt.extend_from_slice(&(RATE * u32::from(align)).to_le_bytes());
    fmt.extend_from_slice(&align.to_le_bytes());
    fmt.extend_from_slice(&16_u16.to_le_bytes());

    let mut info = b"INFO".to_vec();

    for (id, value) in names {
        chunk(&mut info, id, &[value.as_bytes(), b"\0"].concat());
    }

    let mut body = b"WAVE".to_vec();

    chunk(&mut body, b"fmt ", &fmt);

    if !names.is_empty() {
        chunk(&mut body, b"LIST", &info);
    }

    chunk(&mut body, b"data", &data);

    let mut file = b"RIFF".to_vec();

    file.extend_from_slice(&(body.len() as u32).to_le_bytes());
    file.extend_from_slice(&body);
    file
}

const FLAC_BLOCK: u32 = 4_096;
const FLAC_BLOCK_OF_4096: u8 = 0b1100;
const FLAC_RATE_OF_44100: u8 = 0b1001;
const FLAC_TWO_CHANNELS_APART: u8 = 0b0001;
const FLAC_SIXTEEN_BITS: u8 = 0b100;
const FLAC_CONSTANT_SUBFRAME: u8 = 0;
const FLAC_STREAMINFO: u8 = 0;
const FLAC_VORBIS_COMMENT: u8 = 4;
const FLAC_LAST_BLOCK: u8 = 0x80;
const FLAC_LEVEL: i16 = 1_000;

fn flac(comments: &[(&str, &str)]) -> Vec<u8> {
    let blocks = (RATE as usize * SECONDS).div_ceil(FLAC_BLOCK as usize);
    let samples = blocks as u64 * u64::from(FLAC_BLOCK);

    let mut info = Vec::new();

    info.extend_from_slice(&(FLAC_BLOCK as u16).to_be_bytes());
    info.extend_from_slice(&(FLAC_BLOCK as u16).to_be_bytes());
    info.extend_from_slice(&[0; 6]);
    info.extend_from_slice(
        &((u64::from(RATE) << 44) | (u64::from(CHANNELS - 1) << 41) | (15 << 36) | samples)
            .to_be_bytes(),
    );
    info.extend_from_slice(&[0; 16]);

    let mut said = Vec::new();
    let vendor = b"resonate";

    said.extend_from_slice(&(vendor.len() as u32).to_le_bytes());
    said.extend_from_slice(vendor);
    said.extend_from_slice(&(comments.len() as u32).to_le_bytes());

    for (field, value) in comments {
        let comment = format!("{field}={value}");

        said.extend_from_slice(&(comment.len() as u32).to_le_bytes());
        said.extend_from_slice(comment.as_bytes());
    }

    let mut file = b"fLaC".to_vec();

    flac_block(&mut file, FLAC_STREAMINFO, &info);
    flac_block(&mut file, FLAC_LAST_BLOCK | FLAC_VORBIS_COMMENT, &said);

    for number in 0..blocks {
        file.extend_from_slice(&flac_frame(number as u32));
    }
    file
}

fn flac_block(into: &mut Vec<u8>, kind: u8, payload: &[u8]) {
    into.push(kind);
    into.extend_from_slice(&(payload.len() as u32).to_be_bytes()[1..]);
    into.extend_from_slice(payload);
}

fn flac_frame(number: u32) -> Vec<u8> {
    let mut frame = vec![
        0xFF,
        0xF8,
        (FLAC_BLOCK_OF_4096 << 4) | FLAC_RATE_OF_44100,
        (FLAC_TWO_CHANNELS_APART << 4) | (FLAC_SIXTEEN_BITS << 1),
    ];
    let mut coded = [0; 4];

    frame.extend_from_slice(
        char::from_u32(number)
            .expect("a frame number short of the surrogates")
            .encode_utf8(&mut coded)
            .as_bytes(),
    );
    frame.push(crc8(&frame));

    for _ in 0..CHANNELS {
        frame.push(FLAC_CONSTANT_SUBFRAME);
        frame.extend_from_slice(&FLAC_LEVEL.to_be_bytes());
    }

    frame.extend_from_slice(&crc16(&frame).to_be_bytes());
    frame
}

fn crc8(bytes: &[u8]) -> u8 {
    bytes.iter().fold(0, |crc, byte| {
        (0..8).fold(crc ^ byte, |crc, _| {
            if crc & 0x80 == 0 {
                crc << 1
            } else {
                (crc << 1) ^ 0x07
            }
        })
    })
}

fn crc16(bytes: &[u8]) -> u16 {
    bytes.iter().fold(0, |crc, byte| {
        (0..8).fold(crc ^ (u16::from(*byte) << 8), |crc, _| {
            if crc & 0x8000 == 0 {
                crc << 1
            } else {
                (crc << 1) ^ 0x8005
            }
        })
    })
}

fn png() -> Vec<u8> {
    let mut bytes = b"\x89PNG\r\n\x1a\n".to_vec();

    bytes.extend((0..512).map(|n| n as u8));
    bytes
}

fn id3(picture: &[u8]) -> Vec<u8> {
    let mut body = vec![UTF8];

    body.extend_from_slice(b"image/png\0");
    body.push(FRONT_COVER);
    body.push(0);
    body.extend_from_slice(picture);

    let mut frames = b"APIC".to_vec();

    frames.extend_from_slice(&synchsafe(body.len() as u32));
    frames.extend_from_slice(&[0, 0]);
    frames.extend_from_slice(&body);

    let mut tag = b"ID3\x04\x00\x00".to_vec();

    tag.extend_from_slice(&synchsafe(frames.len() as u32));
    tag.extend_from_slice(&frames);
    tag
}

fn synchsafe(value: u32) -> [u8; 4] {
    [
        ((value >> 21) & 0x7f) as u8,
        ((value >> 14) & 0x7f) as u8,
        ((value >> 7) & 0x7f) as u8,
        (value & 0x7f) as u8,
    ]
}

fn chunk(into: &mut Vec<u8>, id: &[u8; 4], payload: &[u8]) {
    into.extend_from_slice(id);
    into.extend_from_slice(&(payload.len() as u32).to_le_bytes());
    into.extend_from_slice(payload);

    if payload.len() % 2 == 1 {
        into.push(0);
    }
}

struct Pulling {
    active: Arc<AtomicBool>,
    closed: Arc<AtomicBool>,
}

struct RealtimeSink {
    sinks: Vec<SinkInfo>,
    changes: Receiver<SinkChange>,
    open: Arc<Mutex<Vec<Pulling>>>,
}

impl RealtimeSink {
    fn new() -> Self {
        let (announce, changes) = unbounded();

        drop(announce);
        Self {
            sinks: vec![SinkInfo {
                id: SinkId::new(1),
                name: NodeName::new("alsa_output.fake"),
                aliases: Vec::new(),
                description: "Fake DAC".to_owned(),
                is_default: true,
                is_hardware: true,
                port: None,
                profile: None,
                formats: vec![SinkFormats {
                    format: SampleFormat::S16,
                    words: Words::Whole,
                    rates: vec![SampleRate::HZ_44100],
                    channels: vec![ChannelLayout::Stereo],
                }],
                allowed_rates: vec![SampleRate::HZ_44100],
                current_rate: Some(SampleRate::HZ_44100),
            }],
            changes,
            open: Arc::new(Mutex::new(Vec::new())),
        }
    }
}

struct Standing(Vec<SinkInfo>);

impl Surveyor for Standing {
    fn enumerate_sinks(&self, _timeout: Duration) -> SinkResult<Vec<SinkInfo>> {
        Ok(self.0.clone())
    }
}

struct Pulled(Arc<Mutex<Vec<Pulling>>>);

impl Opener for Pulled {
    fn open(
        &self,
        request: &StreamRequest,
        mut source: Box<dyn AudioSource>,
    ) -> SinkResult<SinkStream> {
        let quantum = 1_024;
        let stride = request.spec.bytes_per_frame().get() as usize;
        let period =
            Duration::from_secs_f64(f64::from(quantum) / f64::from(request.spec.rate.hz()));

        let active = Arc::new(AtomicBool::new(false));
        let closed = Arc::new(AtomicBool::new(false));

        self.0.lock().push(Pulling {
            active: Arc::clone(&active),
            closed: Arc::clone(&closed),
        });

        {
            let active = Arc::clone(&active);
            let closed = Arc::clone(&closed);

            thread::Builder::new()
                .name("fake-graph".to_owned())
                .spawn(move || {
                    let mut block = vec![0_u8; quantum as usize * stride];

                    while !closed.load(Ordering::Acquire) {
                        thread::sleep(period);

                        if active.load(Ordering::Acquire) {
                            source.fill(&mut block);
                        }
                    }
                })
                .map(drop)
                .unwrap_or_default();
        }

        let setter = Arc::clone(&active);
        let closer = Arc::clone(&closed);
        Ok(SinkStream::new(
            unbounded().1,
            Arc::new(StreamClock::default()),
            Box::new(move |command| {
                match command {
                    StreamCommand::SetActive(playing) => setter.store(playing, Ordering::Release),
                    StreamCommand::Drain => {}
                    StreamCommand::Close => closer.store(true, Ordering::Release),
                }
                Ok(())
            }),
        ))
    }
}

impl Backend for RealtimeSink {
    fn subscribe_sinks(&self) -> Receiver<SinkChange> {
        self.changes.clone()
    }

    fn surveyor(&self) -> Arc<dyn Surveyor> {
        Arc::new(Standing(self.sinks.clone()))
    }

    fn opener(&self) -> Arc<dyn Opener> {
        Arc::new(Pulled(Arc::clone(&self.open)))
    }

    fn set_device_volume(&self, _sink: SinkId, _gain: Gain) -> SinkResult<()> {
        Ok(())
    }

    fn set_device_mute(&self, _sink: SinkId, _muted: bool) -> SinkResult<()> {
        Ok(())
    }

    fn shutdown(self: Box<Self>) -> SinkResult<()> {
        for stream in self.open.lock().iter() {
            stream.active.store(false, Ordering::Release);
            stream.closed.store(true, Ordering::Release);
        }
        Ok(())
    }
}

type Catalog = Arc<Mutex<Vec<(MediaLocation, Option<FrameSpan>, Heard)>>>;

struct Desktop {
    identity: Arc<Mutex<String>>,
    quit: Arc<AtomicBool>,
    raised: Arc<AtomicBool>,
    opened: Arc<Mutex<Vec<MediaLocation>>>,
    invited: Arc<Mutex<Vec<String>>>,
    tuned: Arc<Mutex<Vec<(Tunable, String)>>>,
    reloaded: Arc<Mutex<Vec<(Reloadable, String)>>>,
    catalog: Catalog,
    headsets: bool,
}

impl Host for Desktop {
    fn identity(&self) -> String {
        self.identity.lock().clone()
    }

    fn desktop_entry(&self) -> Option<String> {
        Some("resonate".to_owned())
    }

    fn can_quit(&self) -> bool {
        true
    }

    fn quit(&self) {
        self.quit.store(true, Ordering::Release);
    }

    fn can_raise(&self) -> bool {
        true
    }

    fn raise(&self) {
        self.raised.store(true, Ordering::Release);
    }

    fn answers_headsets(&self) -> bool {
        self.headsets
    }

    fn mime_types(&self) -> Vec<String> {
        vec!["audio/flac".to_owned()]
    }

    fn open(&self, location: &MediaLocation, _span: Option<FrameSpan>) -> Opened {
        self.opened.lock().push(location.clone());
        Opened::Accepted
    }

    fn invited(&self, uri: &str) -> bool {
        let invitation = uri.starts_with(SHARED_LINK) || uri.contains(SHARED_PAGE);

        if invitation {
            self.invited.lock().push(uri.to_owned());
        }
        invitation
    }

    fn tune(&self, setting: Tunable, value: &str) -> Tuned {
        if value == UNTUNABLE {
            return Tuned::Refused;
        }

        self.tuned.lock().push((setting, value.to_owned()));
        Tuned::Applied
    }

    fn reload(&self, group: Reloadable, settings: &str) -> Reloaded {
        if settings == ELSEWHERE {
            return Reloaded::Refused;
        }

        self.reloaded.lock().push((group, settings.to_owned()));
        Reloaded::Applied
    }

    fn heard(&self, location: &MediaLocation, span: Option<FrameSpan>) -> Option<Heard> {
        self.catalog
            .lock()
            .iter()
            .find(|(held, cut, _)| held == location && *cut == span)
            .map(|(_, _, heard)| *heard)
    }

    fn held_as(&self, location: &MediaLocation, span: Option<FrameSpan>) -> Option<TrackId> {
        self.catalog
            .lock()
            .iter()
            .position(|(held, cut, _)| held == location && *cut == span)
            .and_then(|at| TrackId::new(HELD_IDS_FROM + at as u64).ok())
    }
}

const HELD_IDS_FROM: u64 = 4_242;
const SHARED_LINK: &str = "resonate://shared/";
const SHARED_PAGE: &str = "/s/#";
const UNTUNABLE: &str = "nonsense";
const ELSEWHERE: &str = "/elsewhere/config.toml";

struct Shelf {
    rows: Mutex<Vec<PlaylistInfo>>,
    playing: Mutex<Option<PlaylistInfo>>,
    activated: Mutex<Vec<PlaylistId>>,
    revision: AtomicU64,
    polls: AtomicU32,
}

impl Shelf {
    fn new() -> Self {
        Self {
            rows: Mutex::new(
                [(1, "Evening"), (2, "Anything Loud")]
                    .into_iter()
                    .map(|(id, name)| PlaylistInfo {
                        id: PlaylistId::new(id).expect("playlist ids start at one"),
                        name: name.to_owned(),
                    })
                    .collect(),
            ),
            playing: Mutex::new(None),
            activated: Mutex::new(Vec::new()),
            revision: AtomicU64::new(0),
            polls: AtomicU32::new(0),
        }
    }
}

impl Playlists for Shelf {
    fn revision(&self) -> u64 {
        self.polls.fetch_add(1, Ordering::Relaxed);
        self.revision.load(Ordering::Acquire)
    }

    fn count(&self) -> usize {
        self.rows.lock().len()
    }

    fn listing(
        &self,
        order: PlaylistOrder,
        reverse: bool,
        from: usize,
        most: Option<usize>,
    ) -> Vec<PlaylistInfo> {
        let mut rows = self.rows.lock().clone();

        if order == PlaylistOrder::Alphabetical {
            rows.sort_by(|left, right| left.name.cmp(&right.name));
        }

        if reverse {
            rows.reverse();
        }

        rows.into_iter()
            .skip(from)
            .take(most.unwrap_or(usize::MAX))
            .collect()
    }

    fn playing(&self) -> Option<PlaylistInfo> {
        self.playing.lock().clone()
    }

    fn activate(&self, playlist: PlaylistId) -> Opened {
        let Some(found) = self
            .rows
            .lock()
            .iter()
            .find(|row| row.id == playlist)
            .cloned()
        else {
            return Opened::Refused;
        };

        self.activated.lock().push(playlist);
        *self.playing.lock() = Some(found);
        Opened::Accepted
    }
}

struct Harness {
    player: Arc<Player>,
    connection: Connection,
    destination: OwnedUniqueName,
    identity: Arc<Mutex<String>>,
    quit: Arc<AtomicBool>,
    raised: Arc<AtomicBool>,
    opened: Arc<Mutex<Vec<MediaLocation>>>,
    invited: Arc<Mutex<Vec<String>>>,
    tuned: Arc<Mutex<Vec<(Tunable, String)>>>,
    reloaded: Arc<Mutex<Vec<(Reloadable, String)>>>,
    catalog: Catalog,
    shelf: Arc<Shelf>,
    mpris: Option<Mpris>,
}

impl Harness {
    fn start() -> Option<Self> {
        Self::started(Arc::new(Sources::local()))
    }

    fn answering_headsets() -> Option<Self> {
        Self::begun(Arc::new(Sources::local()), true)
    }

    fn started(sources: Arc<Sources>) -> Option<Self> {
        Self::begun(sources, false)
    }

    fn begun(sources: Arc<Sources>, headsets: bool) -> Option<Self> {
        let connection = match Connection::session() {
            Ok(connection) => connection,

            Err(error) => {
                passed_over!("no session bus to talk to ({error})");
                return None;
            }
        };

        let config = EngineConfig {
            buffer: Duration::from_millis(200),
            ..EngineConfig::default()
        };
        let player = Arc::new(
            Player::with_sources_and_backend(config, sources, |_| {
                Ok(Box::new(RealtimeSink::new()))
            })
            .expect("the engine starts behind a fake sink"),
        );

        let identity = Arc::new(Mutex::new(IDENTITY.to_owned()));
        let quit = Arc::new(AtomicBool::new(false));
        let raised = Arc::new(AtomicBool::new(false));
        let opened = Arc::new(Mutex::new(Vec::new()));
        let invited = Arc::new(Mutex::new(Vec::new()));
        let tuned = Arc::new(Mutex::new(Vec::new()));
        let reloaded = Arc::new(Mutex::new(Vec::new()));
        let catalog: Catalog = Arc::new(Mutex::new(Vec::new()));

        let host = Desktop {
            identity: Arc::clone(&identity),
            quit: Arc::clone(&quit),
            raised: Arc::clone(&raised),
            opened: Arc::clone(&opened),
            invited: Arc::clone(&invited),
            tuned: Arc::clone(&tuned),
            reloaded: Arc::clone(&reloaded),
            catalog: Arc::clone(&catalog),
            headsets,
        };
        let shelf = Arc::new(Shelf::new());

        let mpris = Mpris::start(
            ZoneId::FIRST,
            Arc::clone(&player),
            Arc::new(host),
            Some(Arc::clone(&shelf) as Arc<dyn Playlists>),
        )
        .expect("the MPRIS service reaches the session bus");

        Some(Self {
            destination: mpris
                .unique_name()
                .expect("a connection to the bus has a unique name"),
            player,
            connection,
            identity,
            quit,
            raised,
            opened,
            invited,
            tuned,
            reloaded,
            catalog,
            shelf,
            mpris: Some(mpris),
        })
    }

    fn remember(&self, path: &Path, span: Option<FrameSpan>, heard: Heard) {
        let location = MediaLocation::local(path);
        let mut catalog = self.catalog.lock();

        catalog.retain(|(held, cut, _)| *held != location || *cut != span);
        catalog.push((location, span, heard));
    }

    fn load_cut(&self, path: &Path, spans: &[FrameSpan]) {
        let items = spans
            .iter()
            .enumerate()
            .map(|(index, span)| QueueItem {
                id: TrackId::new(index as u64 + 1).expect("a non-zero track id"),
                location: MediaLocation::local(path),
                span: Some(*span),
            })
            .collect();

        self.player
            .send(Command::Load {
                items,
                start_at: 0,
                autoplay: false,
            })
            .expect("the engine takes a queue");
    }

    fn proxy(&self, interface: &'static str) -> Proxy<'_> {
        Proxy::uncached(
            &self.connection,
            self.destination.clone(),
            OBJECT_PATH,
            interface,
        )
        .expect("the served object answers")
    }

    fn load(&self, path: &Path) {
        self.player
            .send(Command::Load {
                items: vec![QueueItem {
                    id: TrackId::new(1).expect("a non-zero track id"),
                    location: MediaLocation::local(path),
                    span: None,
                }],
                start_at: 0,
                autoplay: true,
            })
            .expect("the engine takes a queue");
    }

    fn load_all(&self, paths: &[PathBuf]) {
        let items = paths
            .iter()
            .enumerate()
            .map(|(index, path)| QueueItem {
                id: TrackId::new(index as u64 + 1).expect("a non-zero track id"),
                location: MediaLocation::local(path),
                span: None,
            })
            .collect();

        self.player
            .send(Command::Load {
                items,
                start_at: 0,
                autoplay: true,
            })
            .expect("the engine takes a queue");
    }

    fn load_alike(&self, path: &Path, rows: usize) {
        let id = TrackId::new(1).expect("a non-zero track id");
        let items = (0..rows)
            .map(|_| QueueItem {
                id,
                location: MediaLocation::local(path),
                span: None,
            })
            .collect();

        self.player
            .send(Command::Load {
                items,
                start_at: 0,
                autoplay: true,
            })
            .expect("the engine takes a queue");
    }

    fn player_signals(&self) -> Receiver<String> {
        self.signals(PLAYER)
    }

    fn playlist_signals(&self) -> Receiver<String> {
        self.signals(PLAYLISTS)
    }

    fn tracklist_signals(&self) -> Receiver<String> {
        self.signals(TRACK_LIST)
    }

    fn changed(&self, property: &'static str) -> Receiver<OwnedVariant> {
        changes(&self.proxy(PROPERTIES), property)
    }

    fn invalidated(&self, property: &'static str) -> Receiver<()> {
        let signals = self
            .proxy(PROPERTIES)
            .receive_signal("PropertiesChanged")
            .expect("the served object announces its property changes");

        let (announced, heard) = unbounded();

        thread::spawn(move || {
            for message in signals {
                let Ok((_, _, invalidated)) =
                    message
                        .body()
                        .deserialize::<(String, HashMap<String, OwnedVariant>, Vec<String>)>()
                else {
                    continue;
                };

                if invalidated.iter().any(|named| named == property) && announced.send(()).is_err()
                {
                    return;
                }
            }
        });
        heard
    }

    fn signals(&self, interface: &'static str) -> Receiver<String> {
        let signals = self
            .proxy(interface)
            .receive_all_signals()
            .expect("the served object announces its changes");

        let (announced, heard) = unbounded();

        thread::spawn(move || {
            for message in signals {
                let name = message
                    .header()
                    .member()
                    .map(ToString::to_string)
                    .unwrap_or_default();

                if announced.send(name).is_err() {
                    return;
                }
            }
        });
        heard
    }

    fn tracks(&self) -> Vec<OwnedObjectPath> {
        self.proxy(TRACK_LIST)
            .get_property::<Vec<OwnedObjectPath>>("Tracks")
            .expect("Tracks is readable")
    }

    fn wait_for(&self, mut ready: impl FnMut(&Self) -> bool, what: &str) {
        let deadline = Instant::now() + PATIENCE;

        while Instant::now() < deadline {
            if ready(self) {
                return;
            }

            thread::sleep(Duration::from_millis(20));
        }

        panic!("timed out waiting for {what}; {}", self.transport());
    }

    fn names(&self) -> Vec<String> {
        let bus = DBusProxy::new(&self.connection).expect("the bus answers about itself");
        bus.list_names()
            .expect("the bus lists the names it holds")
            .into_iter()
            .map(|name| name.to_string())
            .filter(|name| name.starts_with(BUS_NAME))
            .filter(|name| {
                BusName::try_from(name.as_str())
                    .ok()
                    .and_then(|named| bus.get_name_owner(named).ok())
                    .is_some_and(|owner| owner == self.destination)
            })
            .collect()
    }

    fn name(&self) -> String {
        self.names()
            .into_iter()
            .next()
            .expect("the service holds a name of this build")
    }

    fn transport(&self) -> String {
        let state = self.player.state();
        format!(
            "playback {:?}, track {:?} at {:?} seeks {:?} row {:?} of {}, {} rows published",
            state.playback,
            state.current.map(|track| track.id.get()),
            state.current.map(|track| track.position),
            state.seeks,
            state.queue_position,
            state.queue_len,
            self.player.queue().len(),
        )
    }

    fn status(&self) -> String {
        self.proxy(PLAYER)
            .get_property::<String>("PlaybackStatus")
            .expect("PlaybackStatus is readable")
    }

    fn sounding(&self) -> bool {
        self.status() == "Playing" && self.player.state().current.is_some()
    }

    fn metadata(&self) -> HashMap<String, OwnedVariant> {
        self.proxy(PLAYER)
            .get_property::<HashMap<String, OwnedVariant>>("Metadata")
            .expect("Metadata is readable")
    }

    fn position(&self) -> i64 {
        self.proxy(PLAYER)
            .get_property::<i64>("Position")
            .expect("Position is readable")
    }

    fn playing_track(&self) -> OwnedObjectPath {
        self.wait_for(
            |harness| path_of(&harness.metadata()).is_some_and(|path| path.as_str() != NO_TRACK),
            "the metadata to name the track being played",
        );
        path_of(&self.metadata()).expect("a track id")
    }
}

impl Drop for Harness {
    fn drop(&mut self) {
        if let Some(mpris) = self.mpris.take() {
            mpris.shutdown();
        }
    }
}

fn changes(properties: &Proxy<'_>, property: &'static str) -> Receiver<OwnedVariant> {
    let signals = properties
        .receive_signal("PropertiesChanged")
        .expect("the served object announces its property changes");

    let (announced, heard) = unbounded();

    thread::spawn(move || {
        for message in signals {
            let Ok((_, mut changed, _)) =
                message
                    .body()
                    .deserialize::<(String, HashMap<String, OwnedVariant>, Vec<String>)>()
            else {
                continue;
            };
            let Some(value) = changed.remove(property) else {
                continue;
            };

            if announced.send(value).is_err() {
                return;
            }
        }
    });
    heard
}

fn announced(signals: &Receiver<String>, wanted: &str) {
    let deadline = Instant::now() + PATIENCE;

    while let Ok(name) = signals.recv_deadline(deadline) {
        if name == wanted {
            return;
        }
    }

    panic!("no {wanted} reached the bus");
}

fn unannounced(signals: &Receiver<String>, unwanted: &str, within: Duration) {
    let deadline = Instant::now() + within;

    while let Ok(name) = signals.recv_deadline(deadline) {
        assert_ne!(name, unwanted, "{unwanted} reached the bus");
    }
}

fn path_of(fields: &HashMap<String, OwnedVariant>) -> Option<OwnedObjectPath> {
    OwnedObjectPath::try_from(fields.get("mpris:trackid")?.try_clone().ok()?).ok()
}

fn text(fields: &HashMap<String, OwnedVariant>, key: &str) -> Option<String> {
    String::try_from(fields.get(key)?.try_clone().ok()?).ok()
}

fn strings(fields: &HashMap<String, OwnedVariant>, key: &str) -> Option<Vec<String>> {
    Vec::<String>::try_from(fields.get(key)?.try_clone().ok()?).ok()
}

fn count(fields: &HashMap<String, OwnedVariant>, key: &str) -> Option<i32> {
    i32::try_from(fields.get(key)?.try_clone().ok()?).ok()
}

#[test]
fn the_root_interface_names_the_player_the_way_a_desktop_expects() {
    let Some(harness) = Harness::start() else {
        return;
    };
    let root = harness.proxy(ROOT);

    assert_eq!(
        root.get_property::<String>("Identity").expect("Identity"),
        "Resonate"
    );
    assert_eq!(
        root.get_property::<String>("DesktopEntry")
            .expect("DesktopEntry"),
        "resonate"
    );
    assert!(root.get_property::<bool>("CanQuit").expect("CanQuit"));
    assert!(root.get_property::<bool>("CanRaise").expect("CanRaise"));
    assert!(
        root.get_property::<bool>("HasTrackList")
            .expect("HasTrackList")
    );
    assert_eq!(
        root.get_property::<Vec<String>>("SupportedUriSchemes")
            .expect("SupportedUriSchemes"),
        ["file"]
    );

    root.call::<_, _, ()>("Quit", &()).expect("Quit is served");

    assert!(harness.quit.load(Ordering::Acquire));
}

#[test]
fn a_playing_track_is_described_by_its_metadata_and_its_position() {
    let Some(harness) = Harness::start() else {
        return;
    };
    let tree = Tree::new();

    harness.load(&tree.wav("slow water.wav"));

    harness.wait_for(Harness::sounding, "playback to start");
    harness.wait_for(
        |harness| text(&harness.metadata(), "xesam:title").is_some(),
        "the tags to reach the bus",
    );

    let fields = harness.metadata();

    assert_eq!(text(&fields, "xesam:title").as_deref(), Some("Slow Water"));
    assert_eq!(
        strings(&fields, "xesam:artist").as_deref(),
        Some(["Example Band".to_owned()].as_slice())
    );
    assert_eq!(text(&fields, "xesam:album").as_deref(), Some("Low Tide"));
    assert!(
        text(&fields, "xesam:url").is_some_and(|url| url.starts_with("file:///")),
        "no file URI reached the bus"
    );
    assert!(
        OwnedObjectPath::try_from(
            fields
                .get("mpris:trackid")
                .expect("a track id")
                .try_clone()
                .expect("a cloneable value")
        )
        .is_ok(),
        "mpris:trackid was not an object path"
    );

    let player = harness.proxy(PLAYER);

    assert!(player.get_property::<bool>("CanSeek").expect("CanSeek"));
    assert!(player.get_property::<bool>("CanPause").expect("CanPause"));
    assert!(player.get_property::<bool>("CanPlay").expect("CanPlay"));
    assert!(
        !player.get_property::<bool>("CanGoNext").expect("CanGoNext"),
        "a one-track queue offered a next track"
    );

    let first = harness.position();

    harness.wait_for(|harness| harness.position() > first, "the position to move");
}

#[test]
fn a_playing_track_whose_file_names_no_title_is_titled_by_its_file() {
    let Some(harness) = Harness::start() else {
        return;
    };
    let tree = Tree::new();

    harness.load(&tree.untitled("Paper Boats.wav"));

    harness.wait_for(Harness::sounding, "playback to start");
    harness.wait_for(
        |harness| text(&harness.metadata(), "xesam:url").is_some(),
        "the stream to reach the bus",
    );

    assert_eq!(
        text(&harness.metadata(), "xesam:title").as_deref(),
        Some("Paper Boats")
    );
}

#[test]
fn the_transport_methods_a_media_key_sends_reach_the_engine() {
    let Some(harness) = Harness::start() else {
        return;
    };
    let tree = Tree::new();

    harness.load(&tree.wav("slow water.wav"));
    harness.wait_for(Harness::sounding, "playback to start");

    let player = harness.proxy(PLAYER);

    player
        .call::<_, _, ()>("PlayPause", &())
        .expect("PlayPause is served");
    harness.wait_for(|harness| harness.status() == "Paused", "the pause to land");

    player
        .call::<_, _, ()>("Play", &())
        .expect("Play is served");
    harness.wait_for(Harness::sounding, "the resume to land");

    player
        .call::<_, _, ()>("Stop", &())
        .expect("Stop is served");
    harness.wait_for(|harness| harness.status() == "Stopped", "the stop to land");
}

#[test]
fn the_writable_properties_are_pushed_back_into_the_engine() {
    let Some(harness) = Harness::start() else {
        return;
    };
    let tree = Tree::new();

    harness.load(&tree.wav("slow water.wav"));
    harness.wait_for(Harness::sounding, "playback to start");

    let player = harness.proxy(PLAYER);

    player
        .set_property("LoopStatus", "Track")
        .expect("LoopStatus is writable");
    harness.wait_for(
        |harness| harness.player.state().repeat == RepeatMode::Track,
        "the loop status to reach the engine",
    );

    assert_eq!(
        player
            .get_property::<String>("LoopStatus")
            .expect("LoopStatus"),
        "Track"
    );

    player
        .set_property("Shuffle", true)
        .expect("Shuffle is writable");
    harness.wait_for(
        |harness| harness.player.state().shuffle,
        "the shuffle flag to reach the engine",
    );

    player
        .set_property("Volume", 0.5_f64)
        .expect("Volume is writable");
    harness.wait_for(
        |harness| (harness.player.state().volume.get() - 0.5).abs() < 1e-3,
        "the volume to reach the engine",
    );

    player
        .set_property("Rate", 0.0_f64)
        .expect("a rate of nothing is a pause, not a refusal");
    harness.wait_for(
        |harness| harness.status() == "Paused",
        "a rate of nothing to pause the transport",
    );

    assert_eq!(player.get_property::<f64>("Rate").expect("Rate"), 1.0);
}

#[test]
fn the_rate_is_the_zones_speed_read_and_set_between_half_and_twice() {
    let Some(harness) = Harness::start() else {
        return;
    };
    let tree = Tree::new();

    harness.load(&tree.wav("slow water.wav"));
    harness.wait_for(Harness::sounding, "playback to start");

    let player = harness.proxy(PLAYER);
    let announced = harness.changed("Rate");

    assert_eq!(
        player
            .get_property::<f64>("MinimumRate")
            .expect("MinimumRate"),
        0.5
    );
    assert_eq!(
        player
            .get_property::<f64>("MaximumRate")
            .expect("MaximumRate"),
        2.0
    );
    assert_eq!(player.get_property::<f64>("Rate").expect("Rate"), 1.0);

    player
        .set_property("Rate", 1.5_f64)
        .expect("a rate within the range is a speed");
    harness.wait_for(
        |harness| harness.player.state().speed.heard.hundredths() == 150,
        "the speed to reach the engine",
    );

    let deadline = Instant::now() + PATIENCE;
    let reached_the_bus = iter::from_fn(|| announced.recv_deadline(deadline).ok())
        .map(|told| f64::try_from(told).expect("Rate is a double"))
        .any(|told| told == 1.5);

    assert!(reached_the_bus, "the new Rate was never announced");
    assert_eq!(player.get_property::<f64>("Rate").expect("Rate"), 1.5);

    assert!(
        player.set_property("Rate", 2.5_f64).is_err(),
        "a rate past the maximum was accepted"
    );
    assert!(
        player.set_property("Rate", 0.25_f64).is_err(),
        "a rate under the minimum was accepted"
    );
    assert_eq!(player.get_property::<f64>("Rate").expect("Rate"), 1.5);

    player
        .set_property("Rate", 0.0_f64)
        .expect("a rate of nothing is a pause");
    harness.wait_for(
        |harness| harness.status() == "Paused",
        "a rate of nothing to pause the transport",
    );

    assert_eq!(player.get_property::<f64>("Rate").expect("Rate"), 1.5);
}

#[test]
fn a_property_that_was_set_announces_the_value_it_was_set_to() {
    let Some(harness) = Harness::start() else {
        return;
    };
    let announced = harness.changed("Shuffle");
    let player = harness.proxy(PLAYER);

    player
        .set_property("Shuffle", true)
        .expect("Shuffle is writable");

    let told = announced
        .recv_timeout(PATIENCE)
        .expect("a Shuffle change reaches the bus");

    assert!(
        bool::try_from(told).expect("Shuffle is announced as a boolean"),
        "the change announced the shuffle the player was set away from"
    );
}

#[test]
fn a_shuffle_leaves_the_track_list_as_it_stood_and_announces_nothing_of_it() {
    let Some(harness) = Harness::start() else {
        return;
    };
    let tree = Tree::new();
    let paths: Vec<PathBuf> = (0..24).map(|n| tree.wav(&format!("row-{n}.wav"))).collect();

    harness.load_all(&paths);
    harness.wait_for(
        |harness| harness.tracks().len() == paths.len(),
        "the queue to reach the track list",
    );

    let listed = harness.tracks();
    let signals = harness.tracklist_signals();

    harness
        .proxy(PLAYER)
        .set_property("Shuffle", true)
        .expect("Shuffle is writable");
    harness.wait_for(
        |harness| {
            harness
                .player
                .queue()
                .iter()
                .map(|item| item.id.get())
                .ne(1..=24)
        },
        "the play order to be shuffled",
    );

    unannounced(&signals, "TrackListReplaced", SETTLE);

    assert_eq!(harness.tracks(), listed, "a shuffle moved the track list");

    let played_in: Vec<OwnedObjectPath> = harness
        .proxy(RESONATE)
        .get_property("PlayOrder")
        .expect("PlayOrder is readable");
    let drawn: Vec<String> = harness
        .player
        .queue()
        .iter()
        .map(|item| format!("/org/resonate/track/{}", item.id.get()))
        .collect();

    assert_eq!(
        played_in
            .iter()
            .map(|path| path.as_str())
            .collect::<Vec<_>>(),
        drawn,
        "the play order the bus gave is not the order the engine plays in"
    );
    assert_ne!(played_in, listed, "a shuffle left the play order as listed");
}

#[test]
fn settings_handed_over_the_bus_reach_the_host_and_one_it_refuses_is_an_error() {
    let Some(harness) = Harness::start() else {
        return;
    };
    let running = Running::named(&PlayerName::new(harness.name().as_str()))
        .expect("the bus answers")
        .expect("the player is on the bus");

    running
        .tune(&[
            (Tunable::Quality, "very-high".to_owned()),
            (Tunable::BitPerfect, "true".to_owned()),
        ])
        .expect("the host takes the settings");

    let refused = running.tune(&[(Tunable::Dither, UNTUNABLE.to_owned())]);

    assert_eq!(
        *harness.tuned.lock(),
        [
            (Tunable::Quality, "very-high".to_owned()),
            (Tunable::BitPerfect, "true".to_owned()),
        ]
    );
    assert!(refused.is_err(), "a value the host refused was accepted");
}

#[test]
fn a_reload_handed_over_the_bus_reaches_the_host_and_one_it_refuses_is_an_error() {
    let Some(harness) = Harness::start() else {
        return;
    };
    let running = Running::named(&PlayerName::new(harness.name().as_str()))
        .expect("the bus answers")
        .expect("the player is on the bus");

    running
        .reload(Reloadable::Equaliser, Path::new("/home/a/config.toml"))
        .expect("the host takes the reload");

    let refused = running.reload(Reloadable::Equaliser, Path::new(ELSEWHERE));

    assert_eq!(
        *harness.reloaded.lock(),
        [(Reloadable::Equaliser, "/home/a/config.toml".to_owned())]
    );
    assert!(refused.is_err(), "a reload the host refused was accepted");
}

#[test]
fn set_position_seeks_the_track_it_names_and_ignores_any_other() {
    let Some(harness) = Harness::start() else {
        return;
    };
    let tree = Tree::new();

    harness.load(&tree.wav("slow water.wav"));
    harness.wait_for(Harness::sounding, "playback to start");

    let player = harness.proxy(PLAYER);
    let track = harness.playing_track();
    let stale = OwnedObjectPath::try_from("/org/resonate/track/99").expect("a valid path");

    player
        .call::<_, _, ()>("SetPosition", &(&stale, 20_000_000_i64))
        .expect("SetPosition is served");
    thread::sleep(Duration::from_millis(300));

    assert!(
        harness.position() < 10_000_000,
        "a stale track id moved the position"
    );

    player
        .call::<_, _, ()>("SetPosition", &(&track, 20_000_000_i64))
        .expect("SetPosition is served");
    harness.wait_for(
        |harness| harness.position() >= 19_000_000,
        "the seek to land",
    );
}

#[test]
fn the_picture_a_track_carries_is_named_by_a_uri_the_desktop_can_open() {
    let Some(harness) = Harness::start() else {
        return;
    };
    let tree = Tree::new();

    harness.load(&tree.pictured("slow water.wav"));
    harness.wait_for(Harness::sounding, "playback to start");
    harness.wait_for(
        |harness| text(&harness.metadata(), "mpris:artUrl").is_some(),
        "the cover to reach the bus",
    );

    let named = text(&harness.metadata(), "mpris:artUrl").expect("a cover URI");
    let laid = MediaLocation::from_uri(&named).expect("a local location");
    let path = laid.as_path().expect("a path the desktop can open");

    assert_eq!(fs::read(path).expect("the cover reads back"), png());
}

#[test]
fn a_track_carrying_no_picture_names_none_rather_than_an_empty_one() {
    let Some(harness) = Harness::start() else {
        return;
    };
    let tree = Tree::new();

    harness.load(&tree.wav("bare.wav"));
    harness.wait_for(Harness::sounding, "playback to start");
    harness.wait_for(
        |harness| text(&harness.metadata(), "xesam:title").is_some(),
        "the tags to reach the bus",
    );

    thread::sleep(SETTLE);

    assert!(text(&harness.metadata(), "mpris:artUrl").is_none());
}

#[test]
fn set_position_before_the_start_of_a_track_is_ignored_rather_than_seeking_to_it() {
    let Some(harness) = Harness::start() else {
        return;
    };
    let tree = Tree::new();

    harness.load(&tree.wav("slow water.wav"));
    harness.wait_for(Harness::sounding, "playback to start");

    let player = harness.proxy(PLAYER);
    let track = harness.playing_track();

    player
        .call::<_, _, ()>("SetPosition", &(&track, 20_000_000_i64))
        .expect("SetPosition is served");
    harness.wait_for(
        |harness| harness.position() >= 19_000_000,
        "the seek to land",
    );

    player
        .call::<_, _, ()>("SetPosition", &(&track, -5_000_000_i64))
        .expect("SetPosition is served");
    thread::sleep(SETTLE);

    assert!(
        harness.position() >= 19_000_000,
        "a position before the start of the track was seeked to"
    );
}

#[test]
fn a_seek_further_back_than_an_offset_can_name_lands_on_the_start() {
    let Some(harness) = Harness::start() else {
        return;
    };
    let tree = Tree::new();

    harness.load(&tree.wav("slow water.wav"));
    harness.wait_for(Harness::sounding, "playback to start");

    let player = harness.proxy(PLAYER);
    let track = harness.playing_track();

    player
        .call::<_, _, ()>("SetPosition", &(&track, 20_000_000_i64))
        .expect("SetPosition is served");
    harness.wait_for(
        |harness| harness.position() >= 19_000_000,
        "the seek to land",
    );

    player
        .call::<_, _, ()>("Seek", &(i64::MIN,))
        .expect("Seek is served");
    harness.wait_for(
        |harness| harness.position() < 10_000_000,
        "the seek back to the start to land",
    );
}

#[test]
fn a_seek_past_the_end_of_a_track_acts_like_next_the_way_the_spec_says() {
    let Some(harness) = Harness::start() else {
        return;
    };
    let tree = Tree::new();

    harness.load_all(&[tree.wav("first.wav"), tree.wav("second.wav")]);
    harness.wait_for(Harness::sounding, "playback to start");
    harness.wait_for(
        |harness| {
            harness
                .player
                .state()
                .current
                .is_some_and(|track| track.duration.is_some())
        },
        "the length of the track to be known",
    );

    harness
        .proxy(PLAYER)
        .call::<_, _, ()>("Seek", &(60_000_000_i64,))
        .expect("Seek is served");

    harness.wait_for(
        |harness| {
            harness
                .player
                .state()
                .current
                .is_some_and(|track| track.id.get() == 2)
        },
        "the seek past the end to move to the next track",
    );
}

#[test]
fn next_and_previous_do_nothing_where_the_bus_was_told_they_could_not() {
    let Some(harness) = Harness::start() else {
        return;
    };
    let tree = Tree::new();

    harness.load(&tree.wav("slow water.wav"));
    harness.wait_for(Harness::sounding, "playback to start");

    for (method, able) in [("Next", "CanGoNext"), ("Previous", "CanGoPrevious")] {
        let can: bool = harness
            .proxy(PLAYER)
            .get_property(able)
            .expect("the property is served");

        assert!(!can, "{able} said a lone track could be left");

        harness
            .proxy(PLAYER)
            .call::<_, _, ()>(method, &())
            .expect("the method is served");
        thread::sleep(Duration::from_millis(300));

        assert_eq!(harness.status(), "Playing", "{method} stopped the queue");
        assert!(
            harness
                .player
                .state()
                .current
                .is_some_and(|track| track.id.get() == 1)
        );
    }
}

#[test]
fn a_file_the_catalog_holds_is_queued_under_the_catalogs_own_id() {
    let Some(harness) = Harness::start() else {
        return;
    };
    let tree = Tree::new();

    harness.load(&tree.wav("slow water.wav"));
    harness.wait_for(
        |harness| harness.tracks().len() == 1,
        "the track list to publish",
    );

    let held = tree.wav("held.wav");
    let loose = tree.wav("loose.wav");

    harness
        .catalog
        .lock()
        .push((MediaLocation::local(&held), None, Heard::default()));

    let list = harness.proxy(TRACK_LIST);

    for file in [&loose, &held] {
        let tail = harness.tracks().last().cloned().expect("the loaded row");

        list.call::<_, _, ()>(
            "AddTrack",
            &(MediaLocation::local(file).to_uri(), &tail, false),
        )
        .expect("AddTrack is served");
    }

    harness.wait_for(
        |harness| harness.tracks().len() == 3,
        "both files to reach the track list",
    );

    let queue = harness.player.queue();
    let id_of = |file: &Path| {
        queue
            .iter()
            .find(|item| item.location == MediaLocation::local(file))
            .map(|item| item.id.get())
    };

    assert_eq!(id_of(&held), Some(HELD_IDS_FROM));
    assert!(
        id_of(&loose).is_some_and(|id| id != HELD_IDS_FROM),
        "a file the catalog does not hold was not minted an id of its own"
    );
}

#[test]
fn a_cut_added_by_its_frames_is_queued_as_that_cut_and_named_by_them_again() {
    let Some(harness) = Harness::start() else {
        return;
    };
    let tree = Tree::new();

    harness.load(&tree.wav("slow water.wav"));
    harness.wait_for(
        |harness| harness.tracks().len() == 1,
        "the track list to publish",
    );

    let file = tree.wav("side.wav");
    let span = FrameSpan::between(Frames(441), Frames(4_410));

    let uri = MediaLocation::local(&file).to_uri_within(Some(span));
    let list = harness.proxy(TRACK_LIST);
    let tail = harness.tracks().last().cloned().expect("the loaded row");

    list.call::<_, _, ()>("AddTrack", &(&uri, &tail, false))
        .expect("AddTrack is served");
    harness.wait_for(
        |harness| harness.tracks().len() == 2,
        "the cut to reach the track list",
    );

    let added = harness
        .player
        .queue()
        .get(1)
        .cloned()
        .expect("the added row");

    assert_eq!(added.location, MediaLocation::local(&file));
    assert_eq!(
        added.span,
        Some(span),
        "the cut was queued as the whole file"
    );

    let rows = harness.tracks();
    let described = list
        .call::<_, _, Vec<HashMap<String, OwnedVariant>>>("GetTracksMetadata", &rows)
        .expect("GetTracksMetadata is served");

    assert_eq!(
        described
            .get(1)
            .and_then(|fields| text(fields, "xesam:url")),
        Some(uri),
        "the bus named the cut by its file alone"
    );
}

#[test]
fn the_track_list_carries_the_queue_and_takes_edits_back() {
    let Some(harness) = Harness::start() else {
        return;
    };
    let tree = Tree::new();
    let queued = [tree.wav("first.wav"), tree.wav("second.wav")];

    harness.load_all(&queued);

    harness.wait_for(Harness::sounding, "playback to start");
    harness.wait_for(
        |harness| harness.tracks().len() == 2,
        "the track list to publish",
    );
    harness.wait_for(
        |harness| text(&harness.metadata(), "xesam:title").is_some(),
        "the tags to reach the bus",
    );

    let list = harness.proxy(TRACK_LIST);

    assert!(
        list.get_property::<bool>("CanEditTracks")
            .expect("CanEditTracks")
    );

    let rows = harness.tracks();
    let described = list
        .call::<_, _, Vec<HashMap<String, OwnedVariant>>>("GetTracksMetadata", &rows)
        .expect("GetTracksMetadata is served");

    assert_eq!(described.len(), 2);
    assert_eq!(
        text(described.first().expect("the playing row"), "xesam:title").as_deref(),
        Some("Slow Water"),
        "the playing row did not carry the tags the engine decoded"
    );

    let queued = described.get(1).expect("the queued row");

    assert_eq!(
        text(queued, "xesam:title").as_deref(),
        Some("Slow Water"),
        "a queued row the engine never played carries no tags"
    );
    assert_eq!(
        strings(queued, "xesam:artist"),
        Some(vec!["Example Band".to_owned()]),
        "a queued row carried a title but no artist"
    );
    assert!(
        queued.contains_key("mpris:length"),
        "a queued row that was read carries no length"
    );

    let signals = harness.tracklist_signals();
    let invalidated = harness.invalidated("Tracks");

    thread::sleep(SETTLE);
    signals.try_iter().for_each(drop);
    invalidated.try_iter().for_each(drop);

    let added = tree.wav("added.wav");
    let uri = format!("file://{}", added.display());
    let head = OwnedObjectPath::try_from(NO_TRACK).expect("a valid path");

    list.call::<_, _, ()>("AddTrack", &(&uri, &head, false))
        .expect("AddTrack is served");
    announced(&signals, "TrackAdded");
    invalidated
        .recv_timeout(PATIENCE)
        .expect("a row added left Tracks announced as unchanged");
    harness.wait_for(
        |harness| harness.tracks().len() == 3,
        "the added row to reach the track list",
    );

    assert_eq!(
        harness
            .player
            .queue()
            .first()
            .map(|item| item.location.clone()),
        Some(MediaLocation::local(&added)),
        "the row did not land at the head of the list"
    );
    assert_eq!(
        harness.player.state().current.map(|track| track.id.get()),
        Some(1),
        "adding a row moved the track that was playing"
    );

    let last = harness.tracks().last().cloned().expect("a third row");

    list.call::<_, _, ()>("GoTo", &&last)
        .expect("GoTo is served");
    harness.wait_for(
        |harness| harness.player.state().queue_position == Some(2),
        "the jump to the row GoTo named",
    );

    let head = harness.tracks().first().cloned().expect("the added row");

    list.call::<_, _, ()>("RemoveTrack", &&head)
        .expect("RemoveTrack is served");
    announced(&signals, "TrackRemoved");
    harness.wait_for(
        |harness| harness.tracks().len() == 2,
        "the removed row to leave the track list",
    );

    assert_eq!(
        harness.player.state().queue_position,
        Some(1),
        "removing a row above the playing one lost the position"
    );
    assert_eq!(harness.status(), "Playing");
}

#[test]
fn one_file_queued_twice_is_two_rows_the_track_list_can_tell_apart() {
    let Some(harness) = Harness::start() else {
        return;
    };
    let tree = Tree::new();
    let twice = tree.wav("twice.wav");

    harness.load_alike(&twice, 2);

    harness.wait_for(
        |harness| harness.tracks().len() == 2,
        "the track list to publish",
    );

    let rows = harness.tracks();
    let (first, second) = (rows[0].clone(), rows[1].clone());

    assert_ne!(
        first, second,
        "one file queued twice published one path for both rows"
    );

    let list = harness.proxy(TRACK_LIST);

    list.call::<_, _, ()>("RemoveTrack", &&second)
        .expect("RemoveTrack is served");
    harness.wait_for(
        |harness| harness.tracks().len() == 1,
        "the removed row to leave the track list",
    );

    assert_eq!(
        harness.tracks().first(),
        Some(&first),
        "removing the second of two alike rows took the first"
    );
    assert_eq!(harness.status(), "Playing");
}

fn queued_rows(harness: &Harness) -> Vec<MediaLocation> {
    harness
        .player
        .queue()
        .iter()
        .map(|item| item.location.clone())
        .collect()
}

#[test]
fn files_queued_onto_a_running_player_land_after_what_waits_and_before_the_rest() {
    let Some(harness) = Harness::start() else {
        return;
    };
    let tree = Tree::new();
    let playing = tree.wav("playing.wav");
    let rest = tree.wav("rest.wav");

    harness.load_all(&[playing.clone(), rest.clone()]);
    harness.wait_for(
        |harness| harness.tracks().len() == 2,
        "the queue to reach the track list",
    );

    let running = listed_as(&harness);
    let first = tree.wav("first.wav");
    let second = tree.wav("second.wav");
    let third = tree.wav("third.wav");

    let rows = [
        (MediaLocation::local(&first), None),
        (MediaLocation::local(&second), None),
    ];

    assert_eq!(
        running
            .queue(
                &[],
                Queueing {
                    at: Placement::Queued,
                    play: false
                }
            )
            .expect("queueing nothing is nothing to queue"),
        0
    );
    assert_eq!(
        running
            .queue(
                &rows,
                Queueing {
                    at: Placement::Queued,
                    play: false
                }
            )
            .expect("the running player takes the rows"),
        2
    );

    harness.wait_for(
        |harness| harness.tracks().len() == 4,
        "the queued rows to reach the track list",
    );
    running
        .queue(
            &[(MediaLocation::local(&third), None)],
            Queueing {
                at: Placement::Queued,
                play: false,
            },
        )
        .expect("the running player takes the row");

    harness.wait_for(
        |harness| harness.tracks().len() == 5,
        "the last queued row to reach the track list",
    );

    assert_eq!(
        queued_rows(&harness),
        vec![
            MediaLocation::local(&playing),
            MediaLocation::local(&first),
            MediaLocation::local(&second),
            MediaLocation::local(&third),
            MediaLocation::local(&rest),
        ],
        "the rows landed somewhere other than after what was queued, or out of the order they \
         were named in"
    );
    assert_eq!(
        harness.player.state().queue_position,
        Some(0),
        "queueing moved the row being played"
    );
    assert_eq!(harness.status(), "Playing");
}

#[test]
fn a_running_player_told_where_files_went_follows_its_queued_rows_there() {
    let Some(harness) = Harness::start() else {
        return;
    };
    let tree = Tree::new();
    let playing = tree.wav("playing.wav");
    let rest = tree.wav("rest.wav");
    let filed = tree.root.join("filed.wav");

    harness.load_all(&[playing.clone(), rest.clone()]);
    harness.wait_for(
        |harness| harness.tracks().len() == 2,
        "the queue to reach the track list",
    );

    std::fs::rename(&rest, &filed).expect("the file moves");
    listed_as(&harness)
        .relocate(&[(MediaLocation::local(&rest), MediaLocation::local(&filed))])
        .expect("the running player takes the moves");

    harness.wait_for(
        |harness| queued_rows(harness)[1] == MediaLocation::local(&filed),
        "the moved row to follow its file",
    );

    assert_eq!(queued_rows(&harness)[0], MediaLocation::local(&playing));
}

#[test]
fn a_file_queued_next_lands_after_the_row_being_played_and_is_heard_when_it_is_told_to_be() {
    let Some(harness) = Harness::start() else {
        return;
    };
    let tree = Tree::new();
    let paths: Vec<PathBuf> = (0..3).map(|n| tree.wav(&format!("{n}.wav"))).collect();

    harness.load_all(&paths);
    harness.wait_for(
        |harness| harness.tracks().len() == 3,
        "the queue to reach the track list",
    );

    let running = listed_as(&harness);
    let next = tree.wav("next.wav");

    running
        .queue(
            &[(MediaLocation::local(&next), None)],
            Queueing {
                at: Placement::Next,
                play: false,
            },
        )
        .expect("the running player takes the row");

    harness.wait_for(
        |harness| harness.tracks().len() == 4,
        "the queued row to reach the track list",
    );

    assert_eq!(
        queued_rows(&harness).get(1),
        Some(&MediaLocation::local(&next)),
        "a row queued next landed somewhere other than after the row being played"
    );
    assert_eq!(
        harness.player.state().queue_position,
        Some(0),
        "queueing a row next started playing it"
    );

    let heard = tree.wav("heard.wav");

    running
        .queue(
            &[(MediaLocation::local(&heard), None)],
            Queueing {
                at: Placement::Next,
                play: true,
            },
        )
        .expect("the running player takes the row");

    harness.wait_for(
        |harness| harness.player.state().queue_position == Some(1),
        "the row queued to be heard now to be the one playing",
    );

    assert_eq!(
        queued_rows(&harness).get(1),
        Some(&MediaLocation::local(&heard))
    );
}

#[test]
fn an_invitation_handed_to_a_running_window_reaches_it_as_it_was_given_over_either_wire() {
    let Some(harness) = Harness::start() else {
        return;
    };
    let links = [
        "resonate://shared/E-ABCDE-12345?server=wss%3A%2F%2Fmusic.example.org%3A8443%2F".to_owned(),
        "https://music.example.org:8443/s/#E-ABCDE-12345".to_owned(),
    ];

    listed_as(&harness)
        .invite(&links)
        .expect("the window over the bus takes the invitations");
    piped(&harness)
        .invite(&links)
        .expect("the window over a pipe takes the invitations");

    assert_eq!(
        *harness.invited.lock(),
        [links.clone(), links].concat(),
        "an invitation reached the window spelt otherwise than it was given"
    );
    assert!(
        harness.player.queue().is_empty(),
        "an invitation was queued as a song"
    );
}

#[test]
fn a_run_with_an_entry_no_source_opens_still_queues_the_files_beside_it() {
    let Some(harness) = Harness::start() else {
        return;
    };
    let tree = Tree::new();
    let first = tree.wav("first.wav");
    let second = tree.wav("second.wav");
    let nowhere = MediaLocation::new(
        SourceId::new("nowhere").expect("a lowercase name"),
        "nowhere/song.flac",
    );

    let rows = [
        (MediaLocation::local(&first), None),
        (nowhere.clone(), None),
        (MediaLocation::local(&second), None),
    ];
    let queued = Queueing {
        at: Placement::Queued,
        play: false,
    };

    for running in [listed_as(&harness), piped(&harness)] {
        running
            .queue(&rows, queued)
            .expect("the running player takes the rows it can open");

        assert!(
            running.queue(&[(nowhere.clone(), None)], queued).is_err(),
            "a run of nothing the player can open was taken"
        );
    }

    harness.wait_for(
        |harness| harness.player.queue().len() == 4,
        "the files beside the refused entry to be queued",
    );

    assert_eq!(
        queued_rows(&harness),
        [&first, &second, &first, &second].map(MediaLocation::local),
        "the files beside an entry the player cannot open were not queued in order"
    );
}

#[test]
fn a_run_of_files_queued_at_a_row_lands_on_it_in_the_order_they_were_named() {
    let Some(harness) = Harness::start() else {
        return;
    };
    let tree = Tree::new();
    let paths: Vec<PathBuf> = (0..3).map(|n| tree.wav(&format!("{n}.wav"))).collect();

    harness.load_all(&paths);
    harness.wait_for(
        |harness| harness.tracks().len() == 3,
        "the queue to reach the track list",
    );

    let running = listed_as(&harness);
    let first = tree.wav("at-first.wav");
    let second = tree.wav("at-second.wav");

    running
        .queue(
            &[
                (MediaLocation::local(&first), None),
                (MediaLocation::local(&second), None),
            ],
            Queueing {
                at: Placement::At(2),
                play: false,
            },
        )
        .expect("the running player takes the rows");

    harness.wait_for(
        |harness| harness.tracks().len() == 5,
        "the queued rows to reach the track list",
    );

    let rows = queued_rows(&harness);

    assert_eq!(rows.get(2), Some(&MediaLocation::local(&first)));
    assert_eq!(rows.get(3), Some(&MediaLocation::local(&second)));
    assert_eq!(
        rows.get(4),
        Some(&MediaLocation::local(&paths[2])),
        "the rows that were there did not move down past the ones that landed"
    );
}

#[test]
fn a_run_longer_than_one_call_takes_lands_whole_and_in_order() {
    let Some(harness) = Harness::start() else {
        return;
    };
    let tree = Tree::new();
    let playing = tree.wav("playing.wav");

    harness.load_all(std::slice::from_ref(&playing));
    harness.wait_for(
        |harness| harness.tracks().len() == 1,
        "the queue to reach the track list",
    );

    let running = listed_as(&harness);
    let source = tree.wav("source.wav");
    let wanted: Vec<MediaLocation> = (0..ROWS_A_CALL * 2 + 3)
        .map(|n| MediaLocation::local(tree.linked(&format!("row-{n}.wav"), &source)))
        .collect();
    let rows: Vec<_> = wanted
        .iter()
        .cloned()
        .map(|location| (location, None))
        .collect();

    let landed = running
        .queue(
            &rows,
            Queueing {
                at: Placement::Queued,
                play: false,
            },
        )
        .expect("the running player takes every chunk");

    assert_eq!(landed, rows.len());

    harness.wait_for(
        |harness| harness.tracks().len() == 1 + rows.len(),
        "every chunk to reach the track list",
    );

    assert_eq!(queued_rows(&harness)[1..], wanted[..]);
}

fn listed_as(harness: &Harness) -> Running {
    let held = harness.names();
    Running::listed()
        .expect("the bus lists the names it holds")
        .into_iter()
        .find(|player| held.iter().any(|name| player.name().as_str() == name))
        .unwrap_or_else(|| panic!("none of {held:?} was listed among the players of this build"))
}

fn connected_pair() -> (TcpStream, TcpStream) {
    let listener = TcpListener::bind(("127.0.0.1", 0)).expect("a loopback listener");
    let near = TcpStream::connect(listener.local_addr().expect("the listener's address"))
        .expect("a connection to the listener");
    let (far, _) = listener.accept().expect("the connection accepted");

    (near, far)
}

fn piped(harness: &Harness) -> Running {
    let host = Desktop {
        identity: Arc::clone(&harness.identity),
        quit: Arc::clone(&harness.quit),
        raised: Arc::clone(&harness.raised),
        opened: Arc::clone(&harness.opened),
        invited: Arc::clone(&harness.invited),
        tuned: Arc::clone(&harness.tuned),
        reloaded: Arc::clone(&harness.reloaded),
        catalog: Arc::clone(&harness.catalog),
        headsets: false,
    };
    let answering = Answering::new(
        Arc::clone(&harness.player),
        Arc::new(host),
        Some(Arc::clone(&harness.shelf) as Arc<dyn Playlists>),
    );
    let (near, far) = connected_pair();

    thread::spawn(move || answering.serve(far));

    let name = WellKnownName::try_from("org.mpris.MediaPlayer2.resonate.zone2")
        .expect("a well known name");

    Running::through(near, name).expect("a client over the pipe")
}

#[test]
fn a_player_over_a_pipe_answers_the_transport_calls_and_reads_the_queue_a_client_makes() {
    let Some(harness) = Harness::start() else {
        return;
    };
    let tree = Tree::new();
    let paths: Vec<PathBuf> = (0..3)
        .map(|n| tree.wav(&format!("piped-{n}.wav")))
        .collect();

    harness.load_all(&paths);
    harness.wait_for(Harness::sounding, "playback to start");

    let running = piped(&harness);

    assert!(running.can_raise().expect("CanRaise is served"));

    running.raise().expect("Raise is served");

    assert!(harness.raised.load(Ordering::Acquire));
    assert_eq!(running.zone_number(), ZoneId::new(2));
    assert!(!running.zone().expect("the zone is named").is_empty());

    running.pause().expect("Pause is served");
    harness.wait_for(
        |harness| harness.status() == "Paused",
        "the pause to reach the transport",
    );

    assert_eq!(
        running.playback().expect("the status is read"),
        Some(PlaybackStatus::Paused)
    );

    running.play_pause().expect("PlayPause is served");
    harness.wait_for(Harness::sounding, "the toggle to reach the transport");
    running.next().expect("Next is served");
    harness.wait_for(
        |harness| harness.player.state().queue_position == Some(1),
        "the next row to be the one playing",
    );
    running.previous().expect("Previous is served");
    harness.wait_for(
        |harness| harness.player.state().queue_position == Some(0),
        "the row before to be the one playing",
    );

    let half = Volume::new(0.5).expect("a volume between zero and one");

    running.set_volume(half).expect("Volume is writable");
    harness.wait_for(
        |_| running.volume().is_ok_and(|volume| volume == half),
        "the volume to settle",
    );

    assert!(!running.shuffle().expect("Shuffle is readable"));

    harness.wait_for(
        |_| {
            running
                .metadata()
                .is_ok_and(|playing| playing.is_some_and(|playing| playing.location.is_some()))
        },
        "the tags of the track being played to reach the metadata",
    );

    let playing = running
        .metadata()
        .expect("Metadata is readable")
        .expect("a track is playing");

    assert_eq!(playing.location, Some(MediaLocation::local(&paths[0])));
    assert_eq!(playing.title.as_deref(), Some("Slow Water"));
    assert_eq!(playing.artist.as_deref(), Some("Example Band"));

    running
        .seek(Seeking::Forward(Duration::from_secs(10)))
        .expect("Seek is served");
    harness.wait_for(
        |_| {
            running
                .position()
                .is_ok_and(|at| at >= Duration::from_secs(9))
        },
        "the seek to move the position",
    );
    running
        .set_position(playing.track, Duration::from_secs(1))
        .expect("SetPosition is served");
    harness.wait_for(
        |_| {
            running
                .position()
                .is_ok_and(|at| at < Duration::from_secs(9))
        },
        "the position to be set where it was asked for",
    );

    running
        .set_sleep(Some(Until::EndOfQueue))
        .expect("SetSleep is served");
    harness.wait_for(
        |_| {
            running
                .sleep()
                .is_ok_and(|asleep| asleep.is_some_and(|asleep| asleep.until == Until::EndOfQueue))
        },
        "the sleep timer to be read back",
    );
    running.set_sleep(None).expect("SetSleep is served");
    harness.wait_for(
        |_| running.sleep().is_ok_and(|asleep| asleep.is_none()),
        "the sleep timer to be taken off",
    );

    harness.wait_for(
        |_| {
            running.rows().is_ok_and(|rows| {
                rows.len() == 3
                    && rows
                        .iter()
                        .all(|row| row.title.as_deref() == Some("Slow Water"))
            })
        },
        "the tags of every queued row to be read",
    );

    let rows = running.rows().expect("the track list answers");

    assert_eq!(
        rows.iter()
            .map(|row| row.location.clone())
            .collect::<Vec<_>>(),
        paths
            .iter()
            .map(|path| Some(MediaLocation::local(path)))
            .collect::<Vec<_>>()
    );
    assert_eq!(
        running.play_order().expect("the play order is read").len(),
        3
    );
    assert!(
        running
            .playlists(PlaylistOrder::Alphabetical, false, 0, None)
            .expect("the playlists are listed")
            .iter()
            .any(|playlist| playlist.name == "Evening"),
        "the collection the player was served with was not listed"
    );

    let standing = running.standing().expect("the player says how it stands");

    assert_eq!(standing.queued, 3);
    assert_eq!(standing.title.as_deref(), Some("Slow Water"));

    running
        .remove_track(rows[1].track)
        .expect("RemoveTrack is served");

    assert_eq!(
        queued_rows(&harness),
        vec![
            MediaLocation::local(&paths[0]),
            MediaLocation::local(&paths[2])
        ]
    );

    running.stop().expect("Stop is served");
    harness.wait_for(
        |harness| harness.status() == "Stopped",
        "the stop to reach the transport",
    );
    running.play().expect("Play is served");
    harness.wait_for(Harness::sounding, "the play to reach the transport");
}

#[test]
fn files_queued_over_a_pipe_land_where_they_would_over_the_bus() {
    let Some(harness) = Harness::start() else {
        return;
    };
    let tree = Tree::new();
    let playing = tree.wav("playing.wav");
    let rest = tree.wav("rest.wav");

    harness.load_all(&[playing.clone(), rest.clone()]);
    harness.wait_for(Harness::sounding, "playback to start");

    let running = piped(&harness);
    let first = tree.wav("first.wav");
    let second = tree.wav("second.wav");

    let rows = [
        (MediaLocation::local(&first), None),
        (MediaLocation::local(&second), None),
    ];

    let queued = running
        .queue(
            &rows,
            Queueing {
                at: Placement::Queued,
                play: false,
            },
        )
        .expect("the player takes the rows");

    assert_eq!(queued, 2);
    assert_eq!(
        queued_rows(&harness),
        vec![
            MediaLocation::local(&playing),
            MediaLocation::local(&first),
            MediaLocation::local(&second),
            MediaLocation::local(&rest),
        ]
    );
    assert_eq!(harness.player.state().queue_position, Some(0));
}

#[test]
fn a_run_longer_than_one_call_takes_lands_whole_and_in_order_over_a_pipe() {
    let Some(harness) = Harness::start() else {
        return;
    };
    let tree = Tree::new();
    let paths: Vec<PathBuf> = (0..ROWS_A_CALL * 2 + 5)
        .map(|n| tree.wav(&format!("long-{n}.wav")))
        .collect();
    let running = piped(&harness);
    let rows: Vec<(MediaLocation, Option<FrameSpan>)> = paths
        .iter()
        .map(|path| (MediaLocation::local(path), None))
        .collect();

    let queued = running
        .queue(
            &rows,
            Queueing {
                at: Placement::At(0),
                play: false,
            },
        )
        .expect("the player takes the rows");

    assert_eq!(queued, rows.len());
    assert_eq!(
        queued_rows(&harness),
        paths.iter().map(MediaLocation::local).collect::<Vec<_>>()
    );
}

#[test]
fn settings_and_reloads_handed_over_a_pipe_reach_the_host_and_a_refusal_is_named() {
    let Some(harness) = Harness::start() else {
        return;
    };
    let running = piped(&harness);

    running
        .tune(&[
            (Tunable::Quality, "very-high".to_owned()),
            (Tunable::BitPerfect, "true".to_owned()),
        ])
        .expect("the host takes the settings");

    let untuned = running.tune(&[(Tunable::Dither, UNTUNABLE.to_owned())]);

    running
        .reload(Reloadable::Equaliser, Path::new("/home/a/config.toml"))
        .expect("the host takes the reload");

    let unloaded = running.reload(Reloadable::Equaliser, Path::new(ELSEWHERE));
    let unmoved = running.hand_over(ZoneId::new(2).expect("a second zone"));

    assert_eq!(
        *harness.tuned.lock(),
        [
            (Tunable::Quality, "very-high".to_owned()),
            (Tunable::BitPerfect, "true".to_owned()),
        ]
    );
    assert_eq!(
        *harness.reloaded.lock(),
        [(Reloadable::Equaliser, "/home/a/config.toml".to_owned())]
    );

    for (refused, call) in [
        (untuned, Call::Tune),
        (unloaded, Call::Reload),
        (unmoved, Call::HandOver),
    ] {
        assert!(
            matches!(
                refused,
                Err(MprisError::Refused { call: refused_call, fault: Fault::InvalidArgs })
                    if refused_call == call
            ),
            "{call:?} was not refused as invalid arguments"
        );
    }
}

#[test]
fn one_session_serves_every_call_that_looks_for_a_player() {
    let Some(harness) = Harness::start() else {
        return;
    };
    let held = harness.names();
    let name = held.first().expect("the harness holds a name").clone();
    let instance = name
        .strip_prefix(&format!("{BUS_NAME}."))
        .map(PlayerName::new)
        .unwrap_or_else(|| PlayerName::new(name.as_str()));
    let session = Session::open().expect("the session bus is reachable");

    for _ in 0..3 {
        let named = Running::named_in(&session, &instance)
            .expect("the bus lists the names it holds")
            .expect("the player is named");

        assert_eq!(named.name().as_str(), name);

        named.playback().expect("the player answers on the session");
    }

    assert!(
        Running::found_in(&session)
            .expect("the bus lists the names it holds")
            .is_some()
    );
    assert!(
        Running::listed_in(&session)
            .expect("the bus lists the names it holds")
            .iter()
            .any(|player| player.name().as_str() == name)
    );
}

#[test]
fn a_window_on_the_bus_says_it_can_be_raised_and_answers_a_raise() {
    let Some(harness) = Harness::start() else {
        return;
    };
    let running = listed_as(&harness);

    assert!(running.can_raise().expect("CanRaise is served"));

    running.raise().expect("Raise is served");
    harness.wait_for(
        |harness| harness.raised.load(Ordering::Acquire),
        "the raise to reach the window",
    );
}

#[test]
fn a_player_of_this_build_is_listed_with_what_it_is_playing() {
    let Some(harness) = Harness::start() else {
        return;
    };
    let tree = Tree::new();

    harness.load(&tree.wav("listed.wav"));
    harness.wait_for(
        |harness| harness.tracks().len() == 1,
        "the queue to reach the track list",
    );

    let running = listed_as(&harness);

    harness.wait_for(
        |_| {
            running
                .standing()
                .is_ok_and(|standing| standing.title.is_some())
        },
        "the tags of the track being played to reach the metadata",
    );

    let standing = running.standing().expect("the player answers about itself");

    assert!(
        harness
            .names()
            .iter()
            .any(|name| *name == standing.name.as_str())
    );
    assert_eq!(standing.playback, Some(PlaybackStatus::Playing));
    assert_eq!(standing.queued, 1);
    assert_eq!(standing.title.as_deref(), Some("Slow Water"));
    assert_eq!(standing.artist.as_deref(), Some("Example Band"));
}

#[test]
fn a_player_is_named_by_its_whole_bus_name_or_by_the_instance_under_it() {
    let Some(harness) = Harness::start() else {
        return;
    };

    let claimed = harness.name();
    let whole = Running::named(&PlayerName::new(claimed.as_str()))
        .expect("the bus lists the names it holds")
        .expect("the player answers to the name it claimed");

    assert_eq!(whole.name().as_str(), claimed);

    if let Some(instance) = claimed.strip_prefix(BUS_NAME_PREFIX) {
        let under = Running::named(&PlayerName::new(instance))
            .expect("the bus lists the names it holds")
            .expect("the player answers to the instance alone");

        assert_eq!(under.name().as_str(), claimed);
    }

    assert!(
        Running::named(&PlayerName::new("instance-nothing-holds"))
            .expect("the bus lists the names it holds")
            .is_none(),
        "a name no player holds was answered by one anyway"
    );
}

type Listed = (OwnedObjectPath, String, String);

#[test]
fn the_playlists_interface_lists_what_the_collection_holds() {
    let Some(harness) = Harness::start() else {
        return;
    };
    let playlists = harness.proxy(PLAYLISTS);

    assert_eq!(
        playlists
            .get_property::<u32>("PlaylistCount")
            .expect("PlaylistCount"),
        2
    );
    assert_eq!(
        playlists
            .get_property::<Vec<String>>("Orderings")
            .expect("Orderings"),
        [
            "Alphabetical",
            "CreationDate",
            "ModifiedDate",
            "LastPlayDate"
        ]
    );

    let alphabetical = playlists
        .call::<_, _, Vec<Listed>>("GetPlaylists", &(0_u32, 10_u32, "Alphabetical", false))
        .expect("GetPlaylists is served");

    assert_eq!(
        names(&alphabetical),
        vec!["Anything Loud".to_owned(), "Evening".to_owned()]
    );

    let reversed = playlists
        .call::<_, _, Vec<Listed>>("GetPlaylists", &(0_u32, 1_u32, "Alphabetical", true))
        .expect("GetPlaylists is served");

    assert_eq!(names(&reversed), vec!["Evening".to_owned()]);

    let paged = playlists
        .call::<_, _, Vec<Listed>>("GetPlaylists", &(1_u32, 10_u32, "Alphabetical", false))
        .expect("GetPlaylists is served");

    assert_eq!(names(&paged), vec!["Evening".to_owned()]);

    let by_last_play = playlists
        .call::<_, _, Vec<Listed>>("GetPlaylists", &(0_u32, 10_u32, "LastPlayDate", false))
        .expect("an advertised ordering is served");

    assert_eq!(by_last_play.len(), 2);

    assert!(
        playlists
            .call::<_, _, Vec<Listed>>("GetPlaylists", &(0_u32, 10_u32, "UserDefined", false))
            .is_err(),
        "an ordering the player never advertised was served"
    );

    let (valid, _) = playlists
        .get_property::<(bool, Listed)>("ActivePlaylist")
        .expect("ActivePlaylist");

    assert!(!valid, "a playlist was active before one was activated");
}

#[test]
fn activating_a_playlist_reaches_the_collection_and_is_announced() {
    let Some(harness) = Harness::start() else {
        return;
    };
    let playlists = harness.proxy(PLAYLISTS);
    let signals = harness.playlist_signals();

    thread::sleep(SETTLE);

    let evening = OwnedObjectPath::try_from("/org/resonate/playlist/1").expect("a valid path");

    playlists
        .call::<_, _, ()>("ActivatePlaylist", &&evening)
        .expect("ActivatePlaylist is served");

    assert_eq!(
        harness.shelf.activated.lock().first().map(|id| id.get()),
        Some(1)
    );

    let (valid, active) = playlists
        .get_property::<(bool, Listed)>("ActivePlaylist")
        .expect("ActivePlaylist");

    assert!(valid, "the activated playlist is not reported as active");
    assert_eq!(active.0, evening);
    assert_eq!(active.1, "Evening");

    harness.shelf.rows.lock()[0].name = "Late Evening".to_owned();
    harness.shelf.revision.fetch_add(1, Ordering::AcqRel);
    announced(&signals, "PlaylistChanged");

    let gone = OwnedObjectPath::try_from(NO_PLAYLIST).expect("a valid path");

    assert!(
        playlists
            .call::<_, _, ()>("ActivatePlaylist", &&gone)
            .is_err(),
        "a path naming no playlist was activated"
    );
}

fn names(listed: &[Listed]) -> Vec<String> {
    listed.iter().map(|row| row.1.clone()).collect()
}

#[test]
fn open_uri_hands_a_local_file_to_the_front_end_and_refuses_the_rest() {
    let Some(harness) = Harness::start() else {
        return;
    };
    let player = harness.proxy(PLAYER);

    player
        .call::<_, _, ()>("OpenUri", &"file:///music/Example%20Band/Slow%20Water.flac")
        .expect("OpenUri is served");

    assert_eq!(
        harness.opened.lock().first().cloned(),
        Some(MediaLocation::local("/music/Example Band/Slow Water.flac"))
    );

    assert!(
        player
            .call::<_, _, ()>("OpenUri", &"http://example.com/a.mp3")
            .is_err(),
        "a remote URI was accepted"
    );
}

#[test]
fn open_uri_of_a_shared_playlist_link_is_put_to_the_front_end_to_offer_and_opens_nothing() {
    let Some(harness) = Harness::start() else {
        return;
    };
    let player = harness.proxy(PLAYER);
    let links = [
        "resonate://shared/E-ABCDE-12345",
        "https://resonate.tecnio.dev/s/#E-ABCDE-12345",
    ];

    for link in links {
        player
            .call::<_, _, ()>("OpenUri", &link)
            .expect("OpenUri of a link is answered once it is offered");
    }

    assert_eq!(*harness.invited.lock(), links);
    assert!(
        harness.opened.lock().is_empty(),
        "a link was opened as a song"
    );
    assert!(harness.player.queue().is_empty());
}

#[test]
fn a_seek_is_announced_from_the_count_the_engine_publishes_and_nothing_else_is() {
    let Some(harness) = Harness::start() else {
        return;
    };
    let tree = Tree::new();

    harness.load_all(&[tree.wav("first.wav"), tree.wav("second.wav")]);
    harness.wait_for(Harness::sounding, "playback to start");
    harness.wait_for(
        |harness| {
            harness
                .player
                .state()
                .current
                .is_some_and(|track| track.duration.is_some())
        },
        "the length of the track to be known",
    );

    let signals = harness.player_signals();

    thread::sleep(SETTLE);

    let track = harness.playing_track();
    let a_quarter_of_a_second_on = harness.position() + 250_000;

    harness
        .proxy(PLAYER)
        .call::<_, _, ()>("SetPosition", &(&track, a_quarter_of_a_second_on))
        .expect("SetPosition is served");
    announced(&signals, "Seeked");

    harness
        .player
        .send(Command::Seek(Frames(u64::from(RATE) * 120)))
        .expect("the engine takes a seek");
    unannounced(&signals, "Seeked", SETTLE * 4);

    harness
        .proxy(PLAYER)
        .call::<_, _, ()>("Next", &())
        .expect("Next is served");
    harness.wait_for(
        |harness| {
            harness
                .player
                .state()
                .current
                .is_some_and(|track| track.id.get() == 2)
        },
        "the second track to take over",
    );
    unannounced(&signals, "Seeked", SETTLE * 4);
}

#[test]
fn every_id_a_client_asks_about_is_answered_in_the_order_it_asked() {
    let Some(harness) = Harness::start() else {
        return;
    };
    let tree = Tree::new();

    harness.load_all(&[tree.wav("first.wav"), tree.wav("second.wav")]);
    harness.wait_for(Harness::sounding, "playback to start");
    harness.wait_for(
        |harness| harness.tracks().len() == 2,
        "the track list to publish",
    );
    harness.wait_for(
        |harness| text(&harness.metadata(), "xesam:title").is_some(),
        "the tags to reach the bus",
    );

    let rows = harness.tracks();
    let unheld = OwnedObjectPath::try_from("/org/resonate/track/99").expect("a valid path");
    let nothing = OwnedObjectPath::try_from(NO_TRACK).expect("a valid path");

    let asked = vec![unheld, rows[1].clone(), nothing, rows[0].clone()];

    let described = harness
        .proxy(TRACK_LIST)
        .call::<_, _, Vec<HashMap<String, OwnedVariant>>>("GetTracksMetadata", &asked)
        .expect("GetTracksMetadata is served");

    assert_eq!(
        described.len(),
        asked.len(),
        "the reply did not line up with the ids it was asked about"
    );

    for (entry, id) in described.iter().zip(&asked) {
        assert_eq!(
            path_of(entry).as_ref(),
            Some(id),
            "an entry named a row other than the one asked about"
        );
    }

    assert_eq!(
        described[0].len(),
        1,
        "a row the queue does not hold carried more than the id it was asked about"
    );
    assert_eq!(
        described[2].len(),
        1,
        "the no-track path carried more than the id it was asked about"
    );
    assert!(
        text(&described[1], "xesam:title").is_some(),
        "a queued row the player does hold carried no tags"
    );
}

#[test]
fn a_play_counted_while_the_track_plays_is_announced_without_a_track_change() {
    let Some(harness) = Harness::start() else {
        return;
    };
    let tree = Tree::new();
    let counted = tree.wav("counted.wav");

    harness.remember(
        &counted,
        None,
        Heard {
            plays: 3,
            played: None,
            favourite: false,
        },
    );
    harness.load_all(std::slice::from_ref(&counted));
    harness.wait_for(Harness::sounding, "playback to start");
    harness.wait_for(
        |harness| count(&harness.metadata(), "xesam:useCount") == Some(3),
        "the count the catalog holds to reach the bus",
    );

    let announced = harness.changed("Metadata");

    thread::sleep(SETTLE);
    harness.remember(
        &counted,
        None,
        Heard {
            plays: 4,
            played: Some(UNIX_EPOCH + Duration::from_secs(2_000_000_000)),
            favourite: false,
        },
    );

    let deadline = Instant::now() + PATIENCE;
    loop {
        let value = announced
            .recv_deadline(deadline)
            .expect("the play counted under the track was never announced");
        let fields = HashMap::<String, OwnedVariant>::try_from(value)
            .expect("Metadata is announced as a dictionary");

        if count(&fields, "xesam:useCount") == Some(4) {
            break;
        }
    }
}

#[test]
fn what_the_catalog_has_counted_reaches_the_bus_as_a_use_count_and_a_date() {
    let Some(harness) = Harness::start() else {
        return;
    };
    let tree = Tree::new();
    let counted = tree.wav("counted.wav");
    let fresh = tree.wav("fresh.wav");
    let unknown = tree.wav("unknown.wav");

    harness.remember(
        &counted,
        None,
        Heard {
            plays: 12,
            played: Some(UNIX_EPOCH + Duration::from_secs(1_000_000_000)),
            favourite: false,
        },
    );
    harness.remember(
        &fresh,
        None,
        Heard {
            plays: 0,
            played: None,
            favourite: false,
        },
    );

    harness.load_all(&[counted, fresh, unknown]);
    harness.wait_for(Harness::sounding, "playback to start");
    harness.wait_for(
        |harness| harness.tracks().len() == 3,
        "the track list to publish",
    );
    harness.wait_for(
        |harness| text(&harness.metadata(), "xesam:title").is_some(),
        "the tags to reach the bus",
    );

    let playing = harness.metadata();

    assert_eq!(
        count(&playing, "xesam:useCount"),
        Some(12),
        "the playing track carried no play count"
    );
    assert_eq!(
        text(&playing, "xesam:lastUsed").as_deref(),
        Some("2001-09-09T01:46:40Z"),
        "the playing track carried no date it was last played"
    );

    let rows = harness.tracks();
    let described = harness
        .proxy(TRACK_LIST)
        .call::<_, _, Vec<HashMap<String, OwnedVariant>>>("GetTracksMetadata", &rows)
        .expect("GetTracksMetadata is served");

    assert_eq!(described.len(), 3);

    assert_eq!(count(&described[0], "xesam:useCount"), Some(12));
    assert_eq!(
        text(&described[0], "xesam:lastUsed").as_deref(),
        Some("2001-09-09T01:46:40Z")
    );

    assert_eq!(
        count(&described[1], "xesam:useCount"),
        Some(0),
        "a row the catalog holds and nothing has played carried no count"
    );
    assert!(
        !described[1].contains_key("xesam:lastUsed"),
        "a row nothing has played carried a date it was last played"
    );

    assert!(
        !described[2].contains_key("xesam:useCount"),
        "a row the catalog does not hold carried a play count"
    );
    assert!(
        !described[2].contains_key("xesam:lastUsed"),
        "a row the catalog does not hold carried a date it was last played"
    );
}

#[test]
fn two_rows_cut_out_of_one_file_are_counted_apart() {
    let Some(harness) = Harness::start() else {
        return;
    };
    let tree = Tree::new();
    let cut = tree.wav("cut.wav");
    let first = FrameSpan::between(Frames::ZERO, Frames(RATE as u64 * 10));
    let second = FrameSpan::between(Frames(RATE as u64 * 10), Frames(RATE as u64 * 20));

    harness.remember(
        &cut,
        Some(first),
        Heard {
            plays: 7,
            played: None,
            favourite: false,
        },
    );
    harness.remember(
        &cut,
        Some(second),
        Heard {
            plays: 3,
            played: None,
            favourite: false,
        },
    );

    harness.load_cut(&cut, &[first, second]);
    harness.wait_for(
        |harness| harness.tracks().len() == 2,
        "the track list to publish",
    );

    let rows = harness.tracks();
    let described = harness
        .proxy(TRACK_LIST)
        .call::<_, _, Vec<HashMap<String, OwnedVariant>>>("GetTracksMetadata", &rows)
        .expect("GetTracksMetadata is served");

    assert_eq!(count(&described[0], "xesam:useCount"), Some(7));
    assert_eq!(
        count(&described[1], "xesam:useCount"),
        Some(3),
        "both rows of one file answered with the same count"
    );
}

struct Held {
    source: SourceId,
    key: String,
    bytes: Vec<u8>,
    opened: Sender<()>,
    may_serve: Mutex<Receiver<()>>,
}

impl MediaProvider for Held {
    fn source(&self) -> &SourceId {
        &self.source
    }

    fn open(&self, location: &MediaLocation) -> CodecResult<Media> {
        if location.locator().as_key() != Some(self.key.as_str()) {
            return Err(CodecError::LocatorNotUsable {
                location: location.clone(),
            });
        }

        let _ = self.opened.send(());
        let _ = self.may_serve.lock().recv();

        Ok(Media {
            stream: Box::new(Reading::new(Cursor::new(self.bytes.clone()))),
            hint: None,
        })
    }
}

struct Refuses {
    source: SourceId,
    opened: Sender<()>,
}

impl MediaProvider for Refuses {
    fn source(&self) -> &SourceId {
        &self.source
    }

    fn open(&self, location: &MediaLocation) -> CodecResult<Media> {
        let _ = self.opened.send(());
        Err(CodecError::LocatorNotUsable {
            location: location.clone(),
        })
    }
}

#[test]
fn a_row_whose_read_answered_nothing_is_told_so_rather_than_owed_for_ever() {
    let named = SourceId::new("refuses").expect("a lowercase name");
    let (opened, has_opened) = unbounded();

    let sources = Sources::local().and(Arc::new(Refuses {
        source: named.clone(),
        opened,
    }));
    let Some(harness) = Harness::started(Arc::new(sources)) else {
        return;
    };
    let signals = harness.tracklist_signals();

    harness
        .player
        .send(Command::Load {
            items: vec![QueueItem {
                id: TrackId::new(1).expect("a non-zero track id"),
                location: MediaLocation::new(named, "refuses/1.wav"),
                span: None,
            }],
            start_at: 0,
            autoplay: false,
        })
        .expect("the engine takes a queue");
    harness.wait_for(
        |harness| harness.tracks().len() == 1,
        "the track list to publish",
    );

    let rows = harness.tracks();
    let described = harness
        .proxy(TRACK_LIST)
        .call::<_, _, Vec<HashMap<String, OwnedVariant>>>("GetTracksMetadata", &rows)
        .expect("GetTracksMetadata is served");

    assert_eq!(described.len(), 1);
    assert!(
        !described[0].contains_key("mpris:length"),
        "a row the source refused answered with a length"
    );

    has_opened
        .recv_timeout(PATIENCE)
        .expect("the tag reader opens the row");

    announced(&signals, "TrackMetadataChanged");
}

#[test]
fn a_row_the_call_could_not_read_in_time_is_announced_when_its_tags_land() {
    let named = SourceId::new("held").expect("a lowercase name");
    let (opened, has_opened) = unbounded();
    let (may_serve, serve) = unbounded();

    let sources = Sources::local().and(Arc::new(Held {
        source: named.clone(),
        key: "held/1.wav".to_owned(),
        bytes: wav(),
        opened,
        may_serve: Mutex::new(serve),
    }));
    let Some(harness) = Harness::started(Arc::new(sources)) else {
        return;
    };

    harness
        .player
        .send(Command::Load {
            items: vec![QueueItem {
                id: TrackId::new(1).expect("a non-zero track id"),
                location: MediaLocation::new(named, "held/1.wav"),
                span: None,
            }],
            start_at: 0,
            autoplay: false,
        })
        .expect("the engine takes a queue");
    harness.wait_for(
        |harness| harness.tracks().len() == 1,
        "the track list to publish",
    );

    let signals = harness.tracklist_signals();
    let rows = harness.tracks();
    let described = harness
        .proxy(TRACK_LIST)
        .call::<_, _, Vec<HashMap<String, OwnedVariant>>>("GetTracksMetadata", &rows)
        .expect("GetTracksMetadata is served");

    assert_eq!(described.len(), 1);
    assert!(
        !described[0].contains_key("mpris:length"),
        "a row whose tags had not been read answered with a length"
    );

    has_opened
        .recv_timeout(PATIENCE)
        .expect("the tag reader opens the row");
    may_serve.send(()).expect("the reader is still waiting");
    announced(&signals, "TrackMetadataChanged");

    let described = harness
        .proxy(TRACK_LIST)
        .call::<_, _, Vec<HashMap<String, OwnedVariant>>>("GetTracksMetadata", &rows)
        .expect("GetTracksMetadata is served");

    assert!(
        described[0].contains_key("mpris:length"),
        "the row that was announced still answered without its tags"
    );
}

fn sleep_reads(harness: &Harness) -> (String, u64) {
    harness
        .proxy(RESONATE)
        .get_property::<(String, u64)>(SLEEP)
        .expect("Sleep is readable")
}

fn set_sleep(harness: &Harness, mode: &str, seconds: u64) {
    harness
        .proxy(RESONATE)
        .call::<_, _, ()>(SET_SLEEP, &(mode, seconds))
        .expect("SetSleep is served");
}

#[test]
fn the_sleep_timer_is_read_back_as_it_was_set_over_the_bus() {
    let Some(harness) = Harness::start() else {
        return;
    };

    let announced = harness.changed(SLEEP);

    set_sleep(&harness, "after", 900);
    announced
        .recv_deadline(Instant::now() + PATIENCE)
        .expect("the poll announced no change to the sleep timer");

    harness.wait_for(
        |harness| sleep_reads(harness).0 == "after",
        "the sleep timer to reach the bus",
    );

    let (_, seconds) = sleep_reads(&harness);

    assert!(
        (880..=900).contains(&seconds),
        "a timer set for 900 seconds read back with {seconds} left"
    );

    for mode in ["end-of-track", "end-of-queue"] {
        set_sleep(&harness, mode, 0);
        harness.wait_for(
            |harness| sleep_reads(harness).0 == mode,
            "the sleep timer to reach the bus",
        );

        assert_eq!(sleep_reads(&harness), (mode.to_owned(), 0));
    }
}

#[test]
fn a_sleep_timer_set_to_nothing_reads_as_off() {
    let Some(harness) = Harness::start() else {
        return;
    };

    assert_eq!(sleep_reads(&harness), ("off".to_owned(), 0));

    set_sleep(&harness, "after", 600);
    harness.wait_for(
        |harness| sleep_reads(harness).0 == "after",
        "the sleep timer to reach the bus",
    );

    set_sleep(&harness, "off", 0);
    harness.wait_for(
        |harness| sleep_reads(harness).0 == "off",
        "the sleep timer to be taken off",
    );

    assert_eq!(sleep_reads(&harness), ("off".to_owned(), 0));
}

#[test]
fn an_unknown_sleep_mode_is_refused_by_name() {
    let Some(harness) = Harness::start() else {
        return;
    };

    let refused = harness
        .proxy(RESONATE)
        .call::<_, _, ()>(SET_SLEEP, &("tomorrow", 0_u64))
        .expect_err("a mode this build does not know is refused");

    let zbus::Error::FDO(refusal) = &refused else {
        panic!("an unknown sleep mode was refused as {refused}");
    };
    let zbus::fdo::Error::InvalidArgs(said) = refusal.as_ref() else {
        panic!("an unknown sleep mode was refused as {refusal}");
    };

    assert!(
        said.contains("tomorrow"),
        "the refusal did not name the mode it was given: {said:?}"
    );
    assert_eq!(sleep_reads(&harness), ("off".to_owned(), 0));
}

#[test]
fn a_running_player_answers_the_transport_calls_a_client_makes() {
    let Some(harness) = Harness::start() else {
        return;
    };
    let tree = Tree::new();
    let paths: Vec<PathBuf> = (0..2)
        .map(|n| tree.wav(&format!("heard-{n}.wav")))
        .collect();

    harness.load_all(&paths);
    harness.wait_for(Harness::sounding, "playback to start");

    let running = listed_as(&harness);

    running.pause().expect("Pause is served");
    harness.wait_for(
        |harness| harness.status() == "Paused",
        "the pause to reach the transport",
    );
    running.play_pause().expect("PlayPause is served");
    harness.wait_for(Harness::sounding, "the toggle to reach the transport");

    running.next().expect("Next is served");
    harness.wait_for(
        |harness| harness.player.state().queue_position == Some(1),
        "the next row to be the one playing",
    );
    running.previous().expect("Previous is served");
    harness.wait_for(
        |harness| harness.player.state().queue_position == Some(0),
        "the row before to be the one playing",
    );

    let half = Volume::new(0.5).expect("a volume between zero and one");

    running.set_volume(half).expect("Volume is writable");
    harness.wait_for(
        |_| running.volume().is_ok_and(|volume| volume == half),
        "the volume to settle",
    );

    harness.wait_for(
        |_| {
            running
                .metadata()
                .is_ok_and(|playing| playing.is_some_and(|playing| playing.location.is_some()))
        },
        "the tags of the track being played to reach the metadata",
    );

    let playing = running
        .metadata()
        .expect("Metadata is readable")
        .expect("a track is playing");

    assert_eq!(playing.location, Some(MediaLocation::local(&paths[0])));
    assert_eq!(playing.title.as_deref(), Some("Slow Water"));
    assert_eq!(playing.artist.as_deref(), Some("Example Band"));
    assert_eq!(playing.album.as_deref(), Some("Low Tide"));

    running
        .seek(Seeking::Forward(Duration::from_secs(10)))
        .expect("Seek is served");
    harness.wait_for(
        |_| {
            running
                .position()
                .is_ok_and(|at| at >= Duration::from_secs(9))
        },
        "the seek to move the position",
    );
    running
        .set_position(playing.track, Duration::from_secs(1))
        .expect("SetPosition is served");
    harness.wait_for(
        |_| {
            running
                .position()
                .is_ok_and(|at| at < Duration::from_secs(9))
        },
        "the position to be set where it was asked for",
    );

    running
        .set_sleep(Some(Until::EndOfQueue))
        .expect("SetSleep is served");
    harness.wait_for(
        |_| {
            running
                .sleep()
                .is_ok_and(|asleep| asleep.is_some_and(|asleep| asleep.until == Until::EndOfQueue))
        },
        "the sleep timer to reach the bus",
    );
    running.set_sleep(None).expect("SetSleep is served");
    harness.wait_for(
        |_| running.sleep().is_ok_and(|asleep| asleep.is_none()),
        "the sleep timer to be taken off",
    );

    running.stop().expect("Stop is served");
    harness.wait_for(
        |harness| harness.status() == "Stopped",
        "the stop to reach the transport",
    );
    running.play().expect("Play is served");
    harness.wait_for(Harness::sounding, "the play to reach the transport");
}

#[test]
fn a_running_player_reads_the_queue_back_through_its_client() {
    let Some(harness) = Harness::start() else {
        return;
    };
    let tree = Tree::new();
    let paths: Vec<PathBuf> = (0..3).map(|n| tree.wav(&format!("row-{n}.wav"))).collect();

    harness.load_all(&paths);
    harness.wait_for(
        |harness| harness.tracks().len() == 3,
        "the queue to reach the track list",
    );

    let running = listed_as(&harness);

    assert!(
        running
            .playlists(PlaylistOrder::Alphabetical, false, 0, None)
            .expect("the playlists are listed")
            .iter()
            .any(|playlist| playlist.name == "Evening"),
        "the collection the service was started with was not listed"
    );

    harness.wait_for(
        |_| {
            running.rows().is_ok_and(|rows| {
                rows.iter()
                    .all(|row| row.title.as_deref() == Some("Slow Water"))
            })
        },
        "the tags of every queued row to reach the track list",
    );

    let rows = running.rows().expect("the track list answers");

    assert_eq!(
        rows.iter()
            .map(|row| row.location.clone())
            .collect::<Vec<_>>(),
        paths
            .iter()
            .map(|path| Some(MediaLocation::local(path)))
            .collect::<Vec<_>>()
    );

    running
        .remove_track(rows[1].track)
        .expect("RemoveTrack is served");
    harness.wait_for(
        |harness| harness.tracks().len() == 2,
        "the row to leave the track list",
    );

    assert_eq!(
        running
            .rows()
            .expect("the track list answers")
            .iter()
            .map(|row| row.location.clone())
            .collect::<Vec<_>>(),
        vec![
            Some(MediaLocation::local(&paths[0])),
            Some(MediaLocation::local(&paths[2])),
        ]
    );
}

#[test]
fn a_transport_call_answers_once_the_engine_has_applied_it() {
    let Some(harness) = Harness::start() else {
        return;
    };
    let tree = Tree::new();
    let paths: Vec<PathBuf> = (0..3).map(|n| tree.wav(&format!("row-{n}.wav"))).collect();

    harness.load_all(&paths);
    harness.wait_for(
        |harness| harness.player.state().queue_position == Some(0),
        "the first row to be the one playing",
    );

    let running = listed_as(&harness);

    running.next().expect("Next is served");

    assert_eq!(harness.player.state().queue_position, Some(1));
    assert_eq!(
        running
            .metadata()
            .expect("Metadata is readable")
            .map(|playing| playing.track),
        TrackId::new(2).ok()
    );

    running.pause().expect("Pause is served");

    assert_eq!(
        running.playback().expect("PlaybackStatus is readable"),
        Some(PlaybackStatus::Paused)
    );

    running
        .seek(Seeking::Forward(Duration::from_secs(10)))
        .expect("Seek is served");

    assert!(
        running
            .position()
            .is_ok_and(|at| at >= Duration::from_secs(9)),
        "the seek had not landed when the call answered"
    );

    let queued = running.queued().expect("the track list answers");

    assert_eq!(queued.len(), 3);

    running
        .remove_track(queued[2])
        .expect("RemoveTrack is served");

    assert_eq!(
        running.queued().expect("the track list answers"),
        queued[..2]
    );
    assert_eq!(
        running
            .described(&queued[..1])
            .expect("the track list answers")
            .iter()
            .map(|row| row.track)
            .collect::<Vec<_>>(),
        queued[..1]
    );
}

#[test]
fn two_rows_added_between_two_polls_are_announced_as_two_additions() {
    let Some(harness) = Harness::start() else {
        return;
    };
    let tree = Tree::new();

    harness.load_all(&[tree.wav("first.wav")]);
    harness.wait_for(
        |harness| harness.tracks().len() == 1,
        "the track list to publish",
    );

    let signals = harness.tracklist_signals();

    thread::sleep(SETTLE);
    signals.try_iter().for_each(drop);

    let list = harness.proxy(TRACK_LIST);
    let head = OwnedObjectPath::try_from(NO_TRACK).expect("a valid path");
    let uris: Vec<String> = ["one.wav", "two.wav"]
        .map(|name| format!("file://{}", tree.wav(name).display()))
        .into();

    for uri in &uris {
        list.call::<_, _, ()>("AddTrack", &(uri, &head, false))
            .expect("AddTrack is served");
    }

    announced(&signals, "TrackAdded");
    announced(&signals, "TrackAdded");
    unannounced(&signals, "TrackListReplaced", SETTLE);

    assert_eq!(harness.tracks().len(), 3);
}

#[test]
fn a_row_moved_is_announced_as_that_row_removed_and_added_again() {
    let Some(harness) = Harness::start() else {
        return;
    };
    let tree = Tree::new();

    harness.load_all(&[
        tree.wav("one.wav"),
        tree.wav("two.wav"),
        tree.wav("three.wav"),
    ]);
    harness.wait_for(
        |harness| harness.tracks().len() == 3,
        "the track list to publish",
    );

    let before = harness.tracks();
    let signals = harness.tracklist_signals();

    thread::sleep(SETTLE);
    signals.try_iter().for_each(drop);

    harness
        .player
        .send(Command::Move {
            rows: Span::one(2),
            to: 0,
        })
        .expect("the engine takes a move");

    announced(&signals, "TrackRemoved");
    announced(&signals, "TrackAdded");
    unannounced(&signals, "TrackListReplaced", SETTLE);

    assert_eq!(
        harness.tracks(),
        vec![before[2].clone(), before[0].clone(), before[1].clone()]
    );
}

struct Raised {
    application: String,
    replaces: u32,
    icon: String,
    summary: String,
    body: String,
    actions: Vec<String>,
    hints: HashMap<String, OwnedVariant>,
    timeout: i32,
}

struct NotificationServer {
    raised: Sender<Raised>,
    markup: bool,
    distinct: bool,
    sent: AtomicU32,
}

impl NotificationServer {
    fn new(raised: Sender<Raised>) -> Self {
        Self {
            raised,
            markup: false,
            distinct: false,
            sent: AtomicU32::new(0),
        }
    }

    fn marking_up(mut self) -> Self {
        self.markup = true;
        self
    }

    fn numbering(mut self) -> Self {
        self.distinct = true;
        self
    }
}

#[interface(name = "org.freedesktop.Notifications")]
impl NotificationServer {
    fn get_capabilities(&self) -> Vec<String> {
        let mut capabilities = vec!["actions".to_owned(), "body".to_owned()];

        if self.markup {
            capabilities.push("body-markup".to_owned());
        }
        capabilities
    }

    #[expect(
        clippy::too_many_arguments,
        reason = "Notify is eight arguments on the wire"
    )]
    fn notify(
        &self,
        application: String,
        replaces: u32,
        icon: String,
        summary: String,
        body: String,
        actions: Vec<String>,
        hints: HashMap<String, OwnedVariant>,
        timeout: i32,
    ) -> u32 {
        let before = self.sent.fetch_add(1, Ordering::AcqRel);

        let _ = self.raised.send(Raised {
            application,
            replaces,
            icon,
            summary,
            body,
            actions,
            hints,
            timeout,
        });

        if self.distinct {
            RAISED + before
        } else {
            RAISED
        }
    }

    fn close_notification(&self, _id: u32) {}

    fn get_server_information(&self) -> (String, String, String, String) {
        (
            "stand-in".to_owned(),
            "resonate".to_owned(),
            "1".to_owned(),
            "1.2".to_owned(),
        )
    }
}

#[derive(Debug)]
struct Inhibited {
    window: String,
    flags: u32,
    reason: Option<String>,
    token: Option<String>,
    request: String,
}

#[derive(Debug)]
enum Portaled {
    Inhibited(Inhibited),
    Closed(String),
}

struct Request {
    path: String,
    events: Sender<Portaled>,
}

#[interface(name = "org.freedesktop.portal.Request")]
impl Request {
    fn close(&self) {
        let _ = self.events.send(Portaled::Closed(self.path.clone()));
    }
}

struct Portal {
    events: Sender<Portaled>,
}

fn request_path(sender: &str, token: &str) -> String {
    format!(
        "{PORTAL_REQUESTS}/{}/{token}",
        sender.trim_start_matches(':').replace('.', "_")
    )
}

#[interface(name = "org.freedesktop.portal.Inhibit")]
impl Portal {
    async fn inhibit(
        &self,
        window: String,
        flags: u32,
        options: HashMap<String, OwnedVariant>,
        #[zbus(header)] header: Header<'_>,
        #[zbus(connection)] connection: &zbus::Connection,
    ) -> zbus::fdo::Result<OwnedObjectPath> {
        let token = text(&options, "handle_token");
        let sender = header.sender().map(ToString::to_string).unwrap_or_default();

        let request = request_path(&sender, token.as_deref().unwrap_or_default());
        let path = OwnedObjectPath::try_from(request.clone())
            .map_err(|error| zbus::fdo::Error::InvalidArgs(error.to_string()))?;

        connection
            .object_server()
            .at(
                path.clone(),
                Request {
                    path: request.clone(),
                    events: self.events.clone(),
                },
            )
            .await?;

        let _ = self.events.send(Portaled::Inhibited(Inhibited {
            window,
            flags,
            reason: text(&options, "reason"),
            token,
            request,
        }));

        Ok(path)
    }
}

fn serve_notifications(server: NotificationServer) -> Connection {
    connection::Builder::session()
        .and_then(|builder| builder.name(NOTIFICATIONS))
        .and_then(|builder| builder.serve_at(NOTIFICATIONS_PATH, server))
        .and_then(connection::Builder::build)
        .expect("a stand-in notification server on the private bus")
}

fn serve_portal() -> (Connection, Receiver<Portaled>) {
    let (events, portaled) = unbounded();
    let portal = connection::Builder::session()
        .and_then(|builder| builder.name(PORTAL))
        .and_then(|builder| builder.serve_at(PORTAL_PATH, Portal { events }))
        .and_then(connection::Builder::build)
        .expect("a stand-in portal on the private bus");

    (portal, portaled)
}

fn portal_said(portaled: &Receiver<Portaled>) -> Portaled {
    portaled
        .recv_timeout(PATIENCE)
        .expect("the portal was called")
}

fn inhibited(portaled: &Receiver<Portaled>) -> Inhibited {
    match portal_said(portaled) {
        Portaled::Inhibited(inhibited) => inhibited,
        other => panic!("the session was asked to stay awake, not {other:?}"),
    }
}

fn closed_request(portaled: &Receiver<Portaled>) -> String {
    match portal_said(portaled) {
        Portaled::Closed(request) => request,
        other => panic!("the request to stay awake was closed, not {other:?}"),
    }
}

struct Registered {
    sender: String,
    adapter: String,
    player: OwnedObjectPath,
    properties: HashMap<String, OwnedVariant>,
}

struct Adapter {
    registered: Sender<Registered>,
}

#[interface(name = "org.bluez.Media1")]
impl Adapter {
    fn register_player(
        &self,
        #[zbus(header)] header: Header<'_>,
        player: OwnedObjectPath,
        properties: HashMap<String, OwnedVariant>,
    ) {
        let _ = self.registered.send(Registered {
            sender: header.sender().map(ToString::to_string).unwrap_or_default(),
            adapter: header.path().map(ToString::to_string).unwrap_or_default(),
            player,
            properties,
        });
    }
}

fn flag(fields: &HashMap<String, OwnedVariant>, key: &str) -> Option<bool> {
    bool::try_from(fields.get(key)?.try_clone().ok()?).ok()
}

fn on_a_bus_of_its_own() -> bool {
    if env::var_os(ON_A_BUS_OF_ITS_OWN).is_some() {
        return true;
    }

    let test = crate::this_test();
    let tree = Tree::new();
    let config = tree.root.join("session.conf");
    let report = tree.root.join("report.txt");

    fs::write(&config, A_BUS_WITH_NOTHING_TO_ACTIVATE).expect("a writable bus configuration");

    let started = Process::new("dbus-run-session")
        .arg(format!("--config-file={}", config.display()))
        .args(["--", "sh", "-c", SYSTEM_BUS_TOO, "sh"])
        .arg(env::current_exe().expect("the test binary names itself"))
        .args(["--exact", test.as_str(), "--nocapture"])
        .env(ON_A_BUS_OF_ITS_OWN, "1")
        .stdout(fs::File::create(&report).expect("a report to write"))
        .spawn();
    let mut running = match started {
        Ok(running) => running,

        Err(error) => {
            passed_over!("no dbus-run-session to host a bus ({error})");
            return false;
        }
    };

    let deadline = Instant::now() + PATIENCE * 4;

    loop {
        if let Some(status) = running
            .try_wait()
            .expect("the run on its own bus is watched")
        {
            let said = fs::read_to_string(&report).unwrap_or_default();

            print!("{said}");

            assert!(status.success(), "{test} failed on a bus of its own");
            assert!(
                crate::ran_one_test(&said),
                "{test} was not found to run on a bus of its own"
            );

            break;
        }

        if Instant::now() > deadline {
            let _ = running.kill();

            panic!("{test} did not finish on a bus of its own");
        }

        thread::sleep(Duration::from_millis(50));
    }
    false
}

#[test]
fn a_press_on_a_notification_button_reaches_the_transport() {
    if !on_a_bus_of_its_own() {
        return;
    }

    let (raised, notifications) = unbounded();
    let server = serve_notifications(NotificationServer::new(raised));
    let Some(harness) = Harness::start() else {
        return;
    };
    let tree = Tree::new();

    harness.load_all(&[
        tree.wav("one.wav"),
        tree.wav("two.wav"),
        tree.wav("three.wav"),
    ]);

    let offered = notifications
        .recv_timeout(PATIENCE)
        .expect("the track playing was told to the desktop")
        .actions;

    assert_eq!(
        offered,
        [
            "previous",
            "Previous",
            "play-pause",
            "Play/Pause",
            "next",
            "Next"
        ]
    );

    thread::sleep(SETTLE);

    let press = |notification: u32, key: &str| {
        server
            .emit_signal(
                None::<()>,
                NOTIFICATIONS_PATH,
                NOTIFICATIONS,
                "ActionInvoked",
                &(notification, key),
            )
            .expect("a press is sent");
    };

    press(RAISED + 1, "next");
    thread::sleep(SETTLE);

    assert_eq!(harness.player.state().queue_position, Some(0));

    press(RAISED, "next");
    harness.wait_for(
        |harness| harness.player.state().queue_position == Some(1),
        "a press on Next to move the transport",
    );
    press(RAISED, "play-pause");
    harness.wait_for(
        |harness| harness.player.state().playback == PlaybackState::Paused,
        "a press on Play/Pause to pause",
    );
}

#[test]
fn a_title_holding_a_nul_is_published_and_told_without_it_and_the_bus_stays_up() {
    if !on_a_bus_of_its_own() {
        return;
    }

    let (raised, notifications) = unbounded();
    let _server = serve_notifications(NotificationServer::new(raised));
    let Some(harness) = Harness::start() else {
        return;
    };
    let tree = Tree::new();
    let sprawling = "la ".repeat(100_000);

    harness.load_all(&[
        tree.flac(
            "nul.flac",
            &[
                ("TITLE", "a\0b"),
                ("ARTIST", "Example\u{1}Band"),
                ("COMMENT", sprawling.as_str()),
                ("LYRICS", sprawling.as_str()),
            ],
        ),
        tree.flac("after.flac", &[("TITLE", "After")]),
    ]);

    let told = notifications
        .recv_timeout(PATIENCE)
        .expect("the track holding a NUL was told to the desktop");

    harness.wait_for(
        |harness| text(&harness.metadata(), "xesam:title").as_deref() == Some("ab"),
        "the title to reach the bus without its NUL",
    );

    let fields = harness.metadata();
    let comment = strings(&fields, "xesam:comment").expect("the comment reached the bus");
    let lyrics = text(&fields, "xesam:asText").expect("the lyrics reached the bus");

    assert_eq!(told.summary, "ab");
    assert_eq!(
        strings(&fields, "xesam:artist").as_deref(),
        Some(["ExampleBand".to_owned()].as_slice())
    );
    assert!(
        comment.iter().map(String::len).sum::<usize>() <= 4 * 1024,
        "a comment of {} bytes reached the bus",
        comment.iter().map(String::len).sum::<usize>()
    );
    assert!(sprawling.starts_with(comment[0].as_str()));
    assert!(
        lyrics.len() <= 32 * 1024 && lyrics.len() > 4 * 1024,
        "lyrics of {} bytes reached the bus",
        lyrics.len()
    );

    harness
        .player
        .send(Command::Next)
        .expect("the engine takes a skip");

    let after = notifications
        .recv_timeout(PATIENCE)
        .expect("the desktop is still told what plays");

    harness.wait_for(
        |harness| text(&harness.metadata(), "xesam:title").as_deref() == Some("After"),
        "the next track to reach the bus",
    );

    assert_eq!(after.summary, "After");
    assert_eq!(harness.names(), [BUS_NAME]);
}

#[test]
fn the_idle_inhibit_is_held_while_sound_plays_and_let_go_when_it_pauses_stops_or_ends() {
    if !on_a_bus_of_its_own() {
        return;
    }

    let (_portal, portaled) = serve_portal();
    let Some(harness) = Harness::start() else {
        return;
    };
    let tree = Tree::new();

    harness.load(&tree.wav("slow water.wav"));

    let playing = inhibited(&portaled);

    assert_eq!(playing.window, "");
    assert_eq!(playing.flags, SUSPEND_AND_IDLE);
    assert_eq!(playing.reason.as_deref(), Some("Resonate is playing"));
    assert_eq!(playing.token.as_deref(), Some("resonate_1"));
    assert!(
        portaled.recv_timeout(SETTLE).is_err(),
        "the session was asked once for a track that kept playing"
    );

    harness
        .player
        .send(Command::Pause)
        .expect("the engine takes a pause");

    assert_eq!(closed_request(&portaled), playing.request);

    harness
        .player
        .send(Command::Play)
        .expect("the engine takes a play");

    let resumed = inhibited(&portaled);

    assert_eq!(resumed.token.as_deref(), Some("resonate_2"));
    assert_ne!(resumed.request, playing.request);

    harness
        .player
        .send(Command::Stop)
        .expect("the engine takes a stop");

    assert_eq!(closed_request(&portaled), resumed.request);
    assert!(
        portaled.recv_timeout(SETTLE).is_err(),
        "the stopped session was let go of again"
    );

    harness
        .player
        .send(Command::Play)
        .expect("the engine takes a play");

    let again = inhibited(&portaled);

    assert_eq!(again.token.as_deref(), Some("resonate_3"));

    harness.wait_for(
        |harness| {
            harness
                .player
                .state()
                .current
                .is_some_and(|track| track.duration.is_some())
        },
        "the length of the track to be known",
    );
    harness
        .proxy(PLAYER)
        .call::<_, _, ()>("Seek", &(60_000_000_i64,))
        .expect("Seek is served");

    harness.wait_for(
        |harness| harness.status() == "Stopped",
        "the end of the queue to stop playback",
    );

    assert_eq!(closed_request(&portaled), again.request);
}

#[test]
fn shutting_down_an_idle_bus_player_wakes_its_poll_and_releases_its_name() {
    let Some(mut harness) = Harness::start() else {
        return;
    };
    let name = harness.name();

    harness.wait_for(
        |harness| harness.shelf.polls.load(Ordering::Relaxed) >= 7,
        "the first idle poll at the slower pace",
    );

    let began = Instant::now();

    harness.mpris.take().expect("a running service").shutdown();

    assert!(began.elapsed() < Duration::from_millis(750));
    assert!(!harness.names().contains(&name));
}

#[test]
fn a_session_shut_down_while_sound_plays_lets_the_inhibit_go() {
    if !on_a_bus_of_its_own() {
        return;
    }

    let (_portal, portaled) = serve_portal();
    let Some(mut harness) = Harness::start() else {
        return;
    };
    let tree = Tree::new();

    harness.load(&tree.wav("slow water.wav"));

    let playing = inhibited(&portaled);

    harness
        .mpris
        .take()
        .expect("the service is running")
        .shutdown();

    assert_eq!(closed_request(&portaled), playing.request);
}

struct Tagged {
    title: String,
    artist: Option<String>,
    album: Option<String>,
}

impl Tagged {
    fn new(title: &str, artist: Option<&str>, album: Option<&str>) -> Self {
        Self {
            title: title.to_owned(),
            artist: artist.map(str::to_owned),
            album: album.map(str::to_owned),
        }
    }

    fn comments(&self) -> Vec<(&str, &str)> {
        [
            Some(("TITLE", self.title.as_str())),
            self.artist.as_deref().map(|artist| ("ARTIST", artist)),
            self.album.as_deref().map(|album| ("ALBUM", album)),
        ]
        .into_iter()
        .flatten()
        .collect()
    }
}

fn hostile_tracks() -> Vec<Tagged> {
    vec![
        Tagged::new("Slow Water", Some("Example Band"), Some("Low Tide")),
        Tagged::new("a\0b", Some("Simon & Garfunkel <live>"), None),
        Tagged::new("<b>Tom & Jerry</b>", Some("\0"), Some("&amp;")),
        Tagged::new("one\ntwo\r\nthree", None, None),
        Tagged::new("\0", Some("\0"), Some("Low Tide")),
        Tagged::new(
            &"x".repeat(10_000),
            Some(&format!("a{}", "\u{e9}".repeat(5_000))),
            None,
        ),
    ]
}

fn told_of(markup: bool, tracks: &[Tagged]) -> Option<Vec<Raised>> {
    let (raised, notifications) = unbounded();
    let server = NotificationServer::new(raised).numbering();
    let _server = serve_notifications(if markup { server.marking_up() } else { server });
    let harness = Harness::start()?;
    let tree = Tree::new();
    let files: Vec<PathBuf> = tracks
        .iter()
        .enumerate()
        .map(|(index, track)| tree.flac(&format!("{index}.flac"), &track.comments()))
        .collect();

    harness.load_all(&files);

    let mut told = Vec::new();

    for index in 0..tracks.len() {
        if index > 0 {
            harness
                .player
                .send(Command::Next)
                .expect("the engine takes a skip");
        }

        told.push(
            notifications
                .recv_timeout(PATIENCE)
                .unwrap_or_else(|_| panic!("track {index} was told to the desktop")),
        );
    }
    Some(told)
}

fn long_artist_body() -> String {
    format!("a{}", "\u{e9}".repeat(2_047))
}

#[test]
fn what_a_notification_says_is_the_tags_text_fitted_and_each_one_replaces_the_last() {
    if !on_a_bus_of_its_own() {
        return;
    }

    let Some(told) = told_of(false, &hostile_tracks()) else {
        return;
    };
    let summaries: Vec<&str> = told.iter().map(|raised| raised.summary.as_str()).collect();
    let bodies: Vec<&str> = told.iter().map(|raised| raised.body.as_str()).collect();
    let long_body = long_artist_body();

    assert_eq!(
        summaries[..5],
        [
            "Slow Water",
            "ab",
            "<b>Tom & Jerry</b>",
            "one\ntwo\r\nthree",
            "4"
        ]
    );
    assert_eq!(summaries[5], "x".repeat(4 * 1024));
    assert_eq!(
        bodies[..5],
        [
            "Example Band\nLow Tide",
            "Simon & Garfunkel <live>",
            "&amp;",
            "",
            "Low Tide"
        ]
    );
    assert_eq!(bodies[5], long_body);
    assert!(!told.iter().any(|raised| raised.summary.contains('\0')));
    assert!(!told.iter().any(|raised| raised.body.contains('\0')));

    let replaced: Vec<u32> = told.iter().map(|raised| raised.replaces).collect();

    assert_eq!(
        replaced,
        [0, RAISED, RAISED + 1, RAISED + 2, RAISED + 3, RAISED + 4],
        "each notification names the one before it"
    );
}

#[test]
fn a_body_is_escaped_only_for_a_server_that_says_it_reads_markup() {
    if !on_a_bus_of_its_own() {
        return;
    }

    let Some(told) = told_of(true, &hostile_tracks()) else {
        return;
    };

    assert_eq!(told[0].body, "Example Band\nLow Tide");
    assert_eq!(told[1].summary, "ab");
    assert_eq!(told[1].body, "Simon &amp; Garfunkel &lt;live&gt;");
    assert_eq!(told[2].summary, "<b>Tom & Jerry</b>");
    assert_eq!(told[2].body, "&amp;amp;");
    assert_eq!(told[4].summary, "4");
    assert_eq!(told[4].body, "Low Tide");
    assert_eq!(told[5].body, long_artist_body());
}

#[test]
fn a_notification_carries_the_hints_and_buttons_the_desktop_reads() {
    if !on_a_bus_of_its_own() {
        return;
    }

    let Some(told) = told_of(false, &hostile_tracks()[..1]) else {
        return;
    };
    let first = &told[0];

    assert_eq!(first.application, IDENTITY);
    assert_eq!(first.icon, "resonate");
    assert_eq!(first.timeout, -1);
    assert_eq!(first.actions.len(), 6);
    assert_eq!(flag(&first.hints, "transient"), Some(true));
    assert_eq!(
        text(&first.hints, "desktop-entry").as_deref(),
        Some("resonate")
    );
    assert_eq!(
        first
            .hints
            .get("urgency")
            .and_then(|urgency| u8::try_from(urgency.try_clone().ok()?).ok()),
        Some(0)
    );
    assert!(!first.hints.contains_key("image-path"));
}

#[test]
fn a_player_whose_connection_the_bus_closed_claims_its_name_again_and_answers_on_it() {
    if !on_a_bus_of_its_own() {
        return;
    }

    let Some(harness) = Harness::start() else {
        return;
    };
    let tree = Tree::new();
    let bus = DBusProxy::new(&harness.connection).expect("the bus answers about itself");
    let closed = BusName::try_from(harness.destination.as_str()).expect("a unique name");
    let served = BusName::try_from(BUS_NAME).expect("the player's name");

    harness.load(&tree.flac("before.flac", &[("TITLE", "Before")]));
    harness.wait_for(
        |harness| text(&harness.metadata(), "xesam:title").as_deref() == Some("Before"),
        "the track to reach the bus",
    );

    *harness.identity.lock() = format!("{IDENTITY}\0");
    harness.wait_for(
        |_| !bus.name_has_owner(closed.clone()).expect("the bus answers"),
        "the bus to close the connection that sent it a NUL",
    );
    *harness.identity.lock() = IDENTITY.to_owned();
    harness.wait_for(
        |harness| {
            bus.get_name_owner(served.clone())
                .is_ok_and(|owner| owner != harness.destination)
        },
        "the player's name to be claimed again on another connection",
    );

    let owner = bus.get_name_owner(served).expect("the name has an owner");
    let player = Proxy::new(&harness.connection, BUS_NAME, OBJECT_PATH, PLAYER)
        .expect("the player answers under its name again");
    let properties = Proxy::new(&harness.connection, BUS_NAME, OBJECT_PATH, PROPERTIES)
        .expect("the player's properties answer again");
    let statuses = changes(&properties, "PlaybackStatus");

    let fields = player
        .get_property::<HashMap<String, OwnedVariant>>("Metadata")
        .expect("Metadata is readable again");

    assert_eq!(text(&fields, "xesam:title").as_deref(), Some("Before"));
    assert_eq!(
        harness.mpris.as_ref().and_then(Mpris::unique_name).as_ref(),
        Some(&owner)
    );

    player
        .call_method("Pause", &())
        .expect("a media key reaches the player again");

    let status = statuses
        .recv_timeout(PATIENCE)
        .expect("the pause is announced on the new connection");

    assert_eq!(
        String::try_from(status).expect("a status is a string"),
        "Paused"
    );
    assert_eq!(harness.player.state().playback, PlaybackState::Paused);
}

#[test]
fn a_headsets_press_reaches_the_transport_through_the_player_registered_with_bluez() {
    if !on_a_bus_of_its_own() {
        return;
    }

    let (registered, registrations) = unbounded();
    let bluez = connection::Builder::system()
        .and_then(|builder| builder.name(BLUEZ))
        .and_then(|builder| {
            builder.serve_at(
                FIRST_ADAPTER,
                Adapter {
                    registered: registered.clone(),
                },
            )
        })
        .and_then(|builder| builder.serve_at("/", ObjectManager))
        .and_then(connection::Builder::build)
        .expect("a stand-in BlueZ on the private bus");
    let Some(harness) = Harness::answering_headsets() else {
        return;
    };
    let tree = Tree::new();

    let first = registrations
        .recv_timeout(PATIENCE)
        .expect("the player was registered with the adapter standing");

    assert_eq!(first.adapter, FIRST_ADAPTER);
    assert_eq!(first.player.as_str(), OBJECT_PATH);
    assert_eq!(flag(&first.properties, "CanControl"), Some(true));
    assert_eq!(
        text(&first.properties, "PlaybackStatus").as_deref(),
        Some("Stopped")
    );
    assert_eq!(
        text(&first.properties, "Identity").as_deref(),
        Some("Resonate")
    );

    bluez
        .object_server()
        .at(PLUGGED_IN_LATER, Adapter { registered })
        .expect("a second adapter is served");

    let later = registrations
        .recv_timeout(PATIENCE)
        .expect("an adapter plugged in later was registered with too");

    assert_eq!(later.adapter, PLUGGED_IN_LATER);

    let told = Proxy::new(&bluez, first.sender.as_str(), OBJECT_PATH, PROPERTIES)
        .expect("the registered player answers on the bus BlueZ is on")
        .receive_signal("PropertiesChanged")
        .expect("the registered player announces its property changes");
    let (statuses, heard) = unbounded();

    thread::spawn(move || {
        for message in told {
            let Ok((_, mut changed, _)) =
                message
                    .body()
                    .deserialize::<(String, HashMap<String, OwnedVariant>, Vec<String>)>()
            else {
                continue;
            };
            let Some(status) = changed
                .remove("PlaybackStatus")
                .and_then(|value| String::try_from(value).ok())
            else {
                continue;
            };

            if statuses.send(status).is_err() {
                return;
            }
        }
    });
    harness.load_all(&[tree.wav("one.wav"), tree.wav("two.wav")]);
    harness.wait_for(Harness::sounding, "playback to start");

    assert_eq!(
        heard.recv_timeout(PATIENCE).as_deref(),
        Ok("Playing"),
        "BlueZ was not told the player started"
    );

    let pressed = Proxy::new(&bluez, first.sender.as_str(), OBJECT_PATH, PLAYER)
        .expect("BlueZ reaches the registered player");

    pressed
        .call_method("Pause", &())
        .expect("a press on the headset is answered");
    harness.wait_for(
        |harness| harness.player.state().playback == PlaybackState::Paused,
        "a headset's pause to reach the transport",
    );

    assert_eq!(
        heard.recv_timeout(PATIENCE).as_deref(),
        Ok("Paused"),
        "BlueZ was not told the player paused, so the next press would pause again"
    );

    pressed
        .call_method("Next", &())
        .expect("a double press on the headset is answered");
    harness.wait_for(
        |harness| harness.player.state().queue_position == Some(1),
        "a headset's skip to move the transport",
    );
}

#[test]
fn a_queued_row_carrying_a_picture_is_described_with_a_cover_the_desktop_can_open() {
    let Some(harness) = Harness::start() else {
        return;
    };
    let tree = Tree::new();

    harness.load_all(&[tree.wav("bare.wav"), tree.pictured("next.wav")]);
    harness.wait_for(Harness::sounding, "playback to start");
    harness.wait_for(
        |harness| harness.tracks().len() == 2,
        "the track list to publish",
    );

    let list = harness.proxy(TRACK_LIST);
    let rows = harness.tracks();

    let described = || {
        list.call::<_, _, Vec<HashMap<String, OwnedVariant>>>("GetTracksMetadata", &rows)
            .expect("GetTracksMetadata is served")
    };

    harness.wait_for(
        |_| {
            described()
                .get(1)
                .and_then(|fields| text(fields, "mpris:artUrl"))
                .is_some()
        },
        "the queued row's cover to reach the bus",
    );

    let fields = described();
    let named = fields
        .get(1)
        .and_then(|fields| text(fields, "mpris:artUrl"))
        .expect("a cover URI");
    let laid = MediaLocation::from_uri(&named).expect("a local location");

    assert_eq!(
        fs::read(laid.as_path().expect("a path")).expect("the cover reads back"),
        png()
    );
    assert!(
        fields
            .first()
            .and_then(|fields| text(fields, "mpris:artUrl"))
            .is_none(),
        "the playing row, carrying no picture, was named the next row's cover"
    );
}

struct NetworkManager {
    metered: Arc<AtomicU32>,
}

#[interface(name = "org.freedesktop.NetworkManager")]
impl NetworkManager {
    #[zbus(property)]
    fn metered(&self) -> u32 {
        self.metered.load(Ordering::SeqCst)
    }
}

fn network_manager_on_the_bus(first: u32) -> (Connection, Arc<AtomicU32>) {
    let metered = Arc::new(AtomicU32::new(first));
    let manager = connection::Builder::system()
        .and_then(|builder| builder.name(NETWORK_MANAGER))
        .and_then(|builder| {
            builder.serve_at(
                NETWORK_MANAGER_PATH,
                NetworkManager {
                    metered: Arc::clone(&metered),
                },
            )
        })
        .and_then(connection::Builder::build)
        .expect("a stand-in NetworkManager on the private bus");
    (manager, metered)
}

fn manager_says(manager: &Connection, changed: Option<u32>, invalidated: &[&str]) {
    let fields: HashMap<String, OwnedVariant> = changed
        .map(|value| ("Metered".to_owned(), OwnedVariant::from(value)))
        .into_iter()
        .collect();

    manager
        .emit_signal(
            None::<&str>,
            NETWORK_MANAGER_PATH,
            PROPERTIES,
            "PropertiesChanged",
            &(NETWORK_MANAGER, fields, invalidated.to_vec()),
        )
        .expect("the stand-in NetworkManager announces a change");
}

fn becomes(metering: &Metering, wanted: Meter) {
    let deadline = Instant::now() + PATIENCE;

    while metering.meter() != wanted {
        assert!(
            Instant::now() < deadline,
            "the connection stayed {:?}, not {wanted:?}",
            metering.meter()
        );

        thread::sleep(Duration::from_millis(20));
    }
}

#[test]
fn the_meter_follows_what_network_manager_says_of_the_connection() {
    if !on_a_bus_of_its_own() {
        return;
    }

    let (manager, metered) = network_manager_on_the_bus(1);
    let metering = Metering::new();

    watch_the_meter(metering.clone()).expect("the system bus is reached");

    assert_eq!(metering.meter(), Meter::Metered);

    metered.store(2, Ordering::SeqCst);
    manager_says(&manager, Some(2), &[]);
    becomes(&metering, Meter::Unmetered);

    metered.store(3, Ordering::SeqCst);
    manager_says(&manager, Some(3), &[]);
    becomes(&metering, Meter::Metered);

    metered.store(4, Ordering::SeqCst);
    manager_says(&manager, None, &["Metered"]);
    becomes(&metering, Meter::Unmetered);

    metered.store(0, Ordering::SeqCst);
    manager_says(&manager, Some(0), &[]);
    becomes(&metering, Meter::Unknown);
}

#[test]
fn a_connection_is_not_metered_where_no_network_manager_answers() {
    if !on_a_bus_of_its_own() {
        return;
    }

    let metering = Metering::new();

    watch_the_meter(metering.clone()).expect("the system bus is reached");
    thread::sleep(SETTLE);

    assert_eq!(metering.meter(), Meter::Unknown);
    assert!(!metering.is_metered());
}
