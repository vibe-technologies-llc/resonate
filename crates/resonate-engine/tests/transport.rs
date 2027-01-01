use std::{
    collections::BTreeMap,
    env, fs,
    io::Cursor,
    mem,
    num::NonZeroU32,
    ops::Range,
    path::{Path, PathBuf},
    process,
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering},
    },
    thread,
    time::{Duration, Instant},
};

use crossbeam_channel::{Receiver, Sender, unbounded};
use parking_lot::Mutex;
use resonate_audio::Downstream;
use resonate_codec::{
    Arriving, Error as CodecError, Placement as SpeakerPlacement, Result as CodecResult,
};
use resonate_core::{
    Balance, ChannelFold, ChannelLayout, ChannelSwap, Decibels, FrameSpan, Frames, Gain,
    MeasuredGain, MediaLocation, PlaybackSpeed, Polarity, Ratio, SampleFormat, SampleRate, Span,
    Speed, StreamSpec, TrackHints, TrackId, Volume, abx::Arm,
};
use resonate_engine::{
    AudioSource, Audition, Backend, Band, BandGain, BandKind, Caught, Cause, Command, Contest,
    CoverArt, CoverKind, Covers, DeviceTime, DitherKind, Dithering, EngineConfig, Equalisation,
    Error as EngineError, Event, FADED_OVER, FilterPhase, Frequency, GainKind, GraphTime,
    HardwareVolume, HeardAt, HeardClock, Held, Hinting, ImageFormat, Impulse, Kin, KinSource,
    Kinship, LOOP_NUDGED_BY, LOOP_SEAM_BLENDED_OVER, Loop, LoopEdit, LoopEnd, LoudnessMeter,
    Lowered, Media, MediaProvider, MediaStream, Moment, NodeName, NoiseShaping, Opener, Opening,
    Opens, OutputMode, Placement, PlaybackState, Player, PlayerState, Plugged, Preamp,
    PreviousRestarts, Profile, Q, Quality, QueueItem, QueueRows, Reading, RepeatMode,
    ReplayGainMode, Resampling, Reshaped, Reshaper, Restoration, Result, Resumable, Resumption,
    Seat, Seeks, Sight, SingAlongRefused, SinkChange, SinkError, SinkFormats, SinkId, SinkInfo,
    SinkPort, SinkResult, SinkStream, SkipUnderRepeat, SmartShuffle, SongShown, Sounding, SourceId,
    Sources, SpeedPitch, Stage, Stages, Stepping, Stirred, StreamClock, StreamCommand, StreamEvent,
    StreamRequest, StreamState, StreamVolume, Surveyor, TakenUp, Tapped, Unreshapable, Until,
    Watched, Words, Zone, ZoneId, ZoneName, Zones, stamp_of,
};

const REQUIRED_BY: &str = "RESONATE_ENGINE_FFMPEG_TESTS";

macro_rules! passed_over {
    ($($why:tt)*) => {{
        let why = format!($($why)*);

        assert!(
            std::env::var(REQUIRED_BY).as_deref() != Ok("required"),
            "{why}, and {REQUIRED_BY} asks for it"
        );

        eprintln!("skipped: {why}");
    }};
}
const RATE: u32 = 44_100;
const CHANNELS: u16 = 2;
const FRAMES: usize = 20_000;
const BLOCK_FRAMES: usize = 1_024;
const SHORT_PULL_FRAMES: usize = 64;
const PATIENCE: Duration = Duration::from_secs(20);
const PULL_TIMES_REAL_TIME_AT_MOST: u32 = 64;
const PULLS_CAUGHT_UP_ON_AT_MOST: Duration = Duration::from_millis(50);
const PLAYED_AGAIN_WHILE_THE_RING_RUNS_DRY: usize = 4;
const SHORTEST_PAUSE_BETWEEN_PULLS: Duration = Duration::from_micros(200);
const SECOND_ROW: Frames = Frames(RATE as u64 * 15 / 75);
const A_SHORT_DOZE: Duration = Duration::from_millis(150);
const A_DOZE_A_STALLED_ENGINE_STILL_FADES: Duration = Duration::from_secs(2);
const LONGER_THAN_A_DOZE_PULLED_FAST_SECONDS: usize = 30;
const A_DEVICE_PULLS_AT_REAL_TIME: u32 = 1;
const A_LONG_DOZE: Duration = Duration::from_secs(30);
const RING_DEPTH: Duration = Duration::from_millis(200);
const A_RAMP_AT_MOST: Duration = Duration::from_millis(50);
const LOUD_ENOUGH_TO_READ_A_LEVEL: f64 = 8_192.0;
const A_LEVEL_STEP: f64 = 0.05;
const HALF_SCALE: i16 = 16_384;

struct Tree {
    root: PathBuf,
}

impl Tree {
    fn new() -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(0);

        let root = env::temp_dir().join(format!(
            "resonate-transport-{}-{}",
            process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));

        fs::create_dir_all(&root).expect("a writable temporary directory");
        Self { root }
    }

    fn write(&self, name: &str, bytes: &[u8]) -> PathBuf {
        let path = self.root.join(name);

        fs::write(&path, bytes).expect("a writable temporary file");
        path
    }
}

impl Drop for Tree {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

struct Pcm {
    file: Vec<u8>,
    stream: Vec<u8>,
}

fn pcm(bits: u16, frames: usize) -> Pcm {
    pcm_of(bits, CHANNELS, frames)
}

fn pcm_of(bits: u16, channels: u16, frames: usize) -> Pcm {
    let stride = usize::from(bits / 8);
    let span = 1_i64 << (bits - 1);
    let samples = frames * usize::from(channels);

    let mut data = Vec::with_capacity(samples * stride);
    let mut stream = Vec::with_capacity(samples * stride);

    for n in 0..samples {
        let sample = ((n as i64 % (2 * span - 1)) - span + 1) as i32;
        let encoded = sample.to_le_bytes();

        data.extend_from_slice(&encoded[..stride]);
        stream.extend_from_slice(&encoded[..carried(bits).bytes_per_sample().get() as usize]);
    }

    Pcm {
        file: wave(bits, channels, &data),
        stream,
    }
}

fn steady(level: i16, frames: usize) -> Vec<u8> {
    let data: Vec<u8> = (0..frames * usize::from(CHANNELS))
        .flat_map(|_| level.to_le_bytes())
        .collect();
    wave(16, CHANNELS, &data)
}

fn sixteen_bit_stereo_at(rate: u32, mut file: Vec<u8>) -> Vec<u8> {
    const RATE_AT: Range<usize> = 24..28;
    const BYTES_A_SECOND_AT: Range<usize> = 28..32;

    file[RATE_AT].copy_from_slice(&rate.to_le_bytes());
    file[BYTES_A_SECOND_AT].copy_from_slice(&(rate * 4).to_le_bytes());
    file
}

fn wave(bits: u16, channels: u16, data: &[u8]) -> Vec<u8> {
    let block_align = channels * bits / 8;
    let mut fmt = Vec::new();

    fmt.extend_from_slice(&1_u16.to_le_bytes());
    fmt.extend_from_slice(&channels.to_le_bytes());
    fmt.extend_from_slice(&RATE.to_le_bytes());
    fmt.extend_from_slice(&(RATE * u32::from(block_align)).to_le_bytes());
    fmt.extend_from_slice(&block_align.to_le_bytes());
    fmt.extend_from_slice(&bits.to_le_bytes());

    let mut body = b"WAVE".to_vec();

    chunk(&mut body, b"fmt ", &fmt);
    chunk(&mut body, b"data", data);

    let mut file = b"RIFF".to_vec();

    file.extend_from_slice(&(body.len() as u32).to_le_bytes());
    file.extend_from_slice(&body);
    file
}

const fn carried(bits: u16) -> SampleFormat {
    match bits {
        16 => SampleFormat::S16,
        _ => SampleFormat::S24,
    }
}

fn chunk(into: &mut Vec<u8>, id: &[u8; 4], payload: &[u8]) {
    into.extend_from_slice(id);
    into.extend_from_slice(&(payload.len() as u32).to_le_bytes());
    into.extend_from_slice(payload);

    if payload.len() % 2 == 1 {
        into.push(0);
    }
}

#[derive(Default)]
struct Graph {
    source: Option<Box<dyn AudioSource>>,
    events: Option<Sender<StreamEvent>>,
    requests: Vec<StreamRequest>,
    opens: usize,
    drains: usize,
    reshapes: usize,
    closes: usize,
    active: bool,
    played: Vec<u8>,
    opened_after: Vec<usize>,
    reshaped_after: Vec<usize>,
    sinks: Vec<SinkInfo>,
    enumerations: usize,
    announce: Option<Sender<SinkChange>>,
    turned: Vec<(SinkId, Gain)>,
    muted: Vec<(SinkId, bool)>,
    away: bool,
    unanswering: bool,
    gone_at_open: bool,
    clock: Option<Arc<StreamClock>>,
    survey_gate: Option<Receiver<()>>,
    survey_breaks: bool,
    heard: Vec<(usize, Moment)>,
}

impl Graph {
    fn pause_after_pulling(&self, bytes: usize, times_real_time: u32) -> Duration {
        let Some(request) = self.requests.last() else {
            return SHORTEST_PAUSE_BETWEEN_PULLS;
        };
        let spec = request.spec;
        let frames = spec.bytes_to_frames(bytes as u64).get();

        let heard_for = Duration::from_secs_f64(frames as f64 / f64::from(spec.rate.hz()));

        (heard_for / times_real_time).max(SHORTEST_PAUSE_BETWEEN_PULLS)
    }

    fn pull_heard(&mut self, bytes: usize, due: Moment) {
        if !self.active {
            return;
        }

        let Some(source) = self.source.as_mut() else {
            return;
        };
        let mut block = vec![0_u8; bytes];
        let reading = DeviceTime {
            clock_now: Moment::now().nanos(),
            read_at: due.nanos(),
            ahead: Frames::ZERO,
        };
        let stamp = self
            .clock
            .as_ref()
            .map_or_else(|| reading.stamp(), |clock| clock.stamp_by(Some(reading)));

        let filled = source.fill_stamped(&mut block, stamp);

        block.truncate(filled);

        let offset = self.played.len();

        self.heard.push((offset, due));
        self.played.extend_from_slice(&block);
    }

    fn frames_ready(&self) -> usize {
        self.source
            .as_ref()
            .and_then(|source| source.frames_ready())
            .map_or(0, |ready| ready.get() as usize)
    }

    fn holds_a_whole(&self, block: usize) -> bool {
        self.requests.last().is_some_and(|request| {
            self.frames_ready() as u64 >= request.spec.bytes_to_frames(block as u64).get()
        })
    }

    fn pull(&mut self, bytes: usize) -> usize {
        if !self.active {
            return 0;
        }

        let Some(source) = self.source.as_mut() else {
            return 0;
        };
        let mut block = vec![0_u8; bytes];

        let filled = source.fill(&mut block);

        block.truncate(filled);
        self.played.extend_from_slice(&block);
        filled
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Reshaping {
    Refused,
    Settled,
    NeverSettled,
}

#[derive(Clone)]
struct FakeSink {
    graph: Arc<Mutex<Graph>>,
    changes: Receiver<SinkChange>,
    latency: u64,
    answers_drain: bool,
    lets_go: bool,
    holds_seconds: bool,
    reshaping: Reshaping,
}

impl FakeSink {
    fn new(sinks: Vec<SinkInfo>) -> (Self, Arc<Mutex<Graph>>) {
        Self::with_tail(sinks, 0, false)
    }

    fn with_tail(
        sinks: Vec<SinkInfo>,
        latency: u64,
        answers_drain: bool,
    ) -> (Self, Arc<Mutex<Graph>>) {
        let (announce, changes) = unbounded();
        let graph = Arc::new(Mutex::new(Graph {
            sinks,
            announce: Some(announce),
            ..Graph::default()
        }));
        (
            Self {
                graph: Arc::clone(&graph),
                changes,
                latency,
                answers_drain,
                lets_go: false,
                holds_seconds: false,
                reshaping: Reshaping::Refused,
            },
            graph,
        )
    }

    fn reshaping(self, reshaping: Reshaping) -> Self {
        Self { reshaping, ..self }
    }

    fn letting_go_of_every_ring(self) -> Self {
        Self {
            lets_go: true,
            ..self
        }
    }

    fn holding_seconds_downstream(self) -> Self {
        Self {
            holds_seconds: true,
            ..self
        }
    }
}

struct Surveyed(Arc<Mutex<Graph>>);

impl Surveyor for Surveyed {
    fn enumerate_sinks(&self, _timeout: Duration) -> SinkResult<Vec<SinkInfo>> {
        let (gate, breaks) = {
            let mut graph = self.0.lock();

            graph.enumerations += 1;
            (
                graph.survey_gate.clone(),
                mem::take(&mut graph.survey_breaks),
            )
        };

        if breaks {
            panic!("the fake surveyor breaks as it was told to");
        }

        if let Some(gate) = gate {
            let _ = gate.recv();
        }

        let graph = self.0.lock();

        if graph.away {
            return Err(SinkError::Disconnected);
        }
        Ok(graph.sinks.clone())
    }
}

impl Opener for FakeSink {
    fn open(
        &self,
        request: &StreamRequest,
        source: Box<dyn AudioSource>,
    ) -> SinkResult<SinkStream> {
        let (announce, incoming) = unbounded();

        {
            let mut graph = self.graph.lock();

            if graph.away {
                return Err(SinkError::Disconnected);
            }

            if graph.unanswering {
                return Err(SinkError::OpenUnanswered);
            }

            if graph.gone_at_open {
                return Err(request
                    .target
                    .map_or(SinkError::NoSink, |node| SinkError::SinkGone { node }));
            }

            graph.opens += 1;

            let played = graph.played.len();

            graph.opened_after.push(played);
            graph.requests.push(request.clone());
            graph.source = (!self.lets_go).then_some(source);
            graph.events = Some(announce);
            graph.active = false;
        }

        let clock = Arc::new(StreamClock::behind_by(Frames(self.latency)));

        self.graph.lock().clock = Some(Arc::clone(&clock));

        let control = Arc::clone(&self.graph);
        let answers_drain = self.answers_drain;
        let reshaper = match self.reshaping {
            Reshaping::Refused => None,
            Reshaping::Settled => Some(reshaper(Arc::clone(&self.graph), true)),
            Reshaping::NeverSettled => Some(reshaper(Arc::clone(&self.graph), false)),
        };

        let stream = SinkStream::new(
            incoming,
            clock,
            Box::new(move |command| {
                let mut graph = control.lock();

                match command {
                    StreamCommand::SetActive(active) => graph.active = active,

                    StreamCommand::Drain => {
                        graph.drains += 1;

                        if answers_drain && let Some(events) = graph.events.as_ref() {
                            let _ = events.try_send(StreamEvent::Drained);
                        }
                    }

                    StreamCommand::Close => {
                        graph.closes += 1;
                        graph.active = false;
                        graph.source = None;
                        graph.events = None;
                    }
                }
                Ok(())
            }),
        );
        let stream = if self.holds_seconds {
            stream.holding(Downstream::Seconds)
        } else {
            stream
        };

        Ok(match reshaper {
            Some(reshaper) => stream.reshaped_by(reshaper),
            None => stream,
        })
    }
}

fn reshaper(graph: Arc<Mutex<Graph>>, settles: bool) -> Reshaper {
    Box::new(move |request, source| {
        let mut graph = graph.lock();

        let Some(open) = graph.requests.last().cloned() else {
            return Reshaped::Refused {
                source,
                because: Unreshapable::NoStream,
            };
        };

        if graph.events.is_none() {
            return Reshaped::Refused {
                source,
                because: Unreshapable::NoStream,
            };
        }

        if request.target != open.target {
            return Reshaped::Refused {
                source,
                because: Unreshapable::AnotherTarget,
            };
        }

        graph.reshapes += 1;

        let heard = graph.played.len();

        graph.reshaped_after.push(heard);
        graph.requests.push(request.clone());
        graph.source = Some(source);

        let settled = StreamEvent::FormatChanged {
            spec: request.spec,
            words: Words::offered_for(request.spec.format),
        };

        if settles
            && request.spec != open.spec
            && let Some(events) = graph.events.as_ref()
        {
            let _ = events.try_send(settled);
        }
        Reshaped::Kept
    })
}

impl Backend for FakeSink {
    fn subscribe_sinks(&self) -> Receiver<SinkChange> {
        self.changes.clone()
    }

    fn surveyor(&self) -> Arc<dyn Surveyor> {
        Arc::new(Surveyed(Arc::clone(&self.graph)))
    }

    fn opener(&self) -> Arc<dyn Opener> {
        Arc::new(self.clone())
    }

    fn set_device_volume(&self, sink: SinkId, gain: Gain) -> SinkResult<()> {
        self.graph.lock().turned.push((sink, gain));
        Ok(())
    }

    fn set_device_mute(&self, sink: SinkId, muted: bool) -> SinkResult<()> {
        self.graph.lock().muted.push((sink, muted));
        Ok(())
    }

    fn shutdown(self: Box<Self>) -> SinkResult<()> {
        Ok(())
    }
}

fn sink(rates: &[SampleRate], formats: &[SampleFormat]) -> SinkInfo {
    SinkInfo {
        id: SinkId::new(1),
        name: NodeName::new("alsa_output.fake"),
        aliases: Vec::new(),
        description: "Fake DAC".to_owned(),
        is_default: true,
        is_hardware: true,
        port: None,
        profile: None,
        formats: formats
            .iter()
            .map(|format| SinkFormats {
                format: *format,
                words: Words::offered_for(*format),
                rates: rates.to_vec(),
                channels: vec![ChannelLayout::Stereo],
            })
            .collect(),
        allowed_rates: rates.to_vec(),
        current_rate: rates.first().copied(),
    }
}

fn arriving() -> SinkInfo {
    SinkInfo {
        id: SinkId::new(2),
        name: NodeName::new("alsa_output.usb"),
        aliases: Vec::new(),
        description: "USB DAC".to_owned(),
        is_default: false,
        ..sink(&[SampleRate::HZ_48000], &[SampleFormat::S32])
    }
}

const DSF_BLOCK: usize = 4_096;
const DSD64_HZ: u32 = 2_822_400;

const DSD_BITS_A_DOP_FRAME_CARRIES: usize = 16;

fn dsf_tone() -> Vec<u8> {
    dsf_tone_short_by(0)
}

fn dsf_tone_short_by(dop_frames: usize) -> Vec<u8> {
    let lanes = usize::from(CHANNELS);
    let blocks = 8;
    let per_channel = blocks * DSF_BLOCK;

    let mut planes = vec![Vec::with_capacity(per_channel); lanes];

    for (lane, plane) in planes.iter_mut().enumerate() {
        let mut error = 0.0_f64;
        let mut byte = 0_u8;
        let hertz = 1_000.0 * (lane as f64 + 1.0);

        for n in 0..per_channel * 8 {
            let wanted =
                0.5 * (std::f64::consts::TAU * hertz * n as f64 / f64::from(DSD64_HZ)).sin();

            error += wanted;

            let high = error > 0.0;

            error -= if high { 1.0 } else { -1.0 };

            let within = n % 8;

            byte |= u8::from(high) << within;

            if within == 7 {
                plane.push(byte);
                byte = 0;
            }
        }
    }

    let mut data = Vec::with_capacity(per_channel * lanes);

    for block in 0..blocks {
        for plane in &planes {
            data.extend_from_slice(&plane[block * DSF_BLOCK..(block + 1) * DSF_BLOCK]);
        }
    }

    let mut fmt = Vec::new();

    fmt.extend_from_slice(b"fmt ");
    fmt.extend_from_slice(&52_u64.to_le_bytes());
    fmt.extend_from_slice(&1_u32.to_le_bytes());
    fmt.extend_from_slice(&0_u32.to_le_bytes());
    fmt.extend_from_slice(&u32::from(CHANNELS).to_le_bytes());
    fmt.extend_from_slice(&u32::from(CHANNELS).to_le_bytes());
    fmt.extend_from_slice(&DSD64_HZ.to_le_bytes());
    fmt.extend_from_slice(&1_u32.to_le_bytes());

    let declared = per_channel * 8 - dop_frames * DSD_BITS_A_DOP_FRAME_CARRIES;

    fmt.extend_from_slice(&(declared as u64).to_le_bytes());
    fmt.extend_from_slice(&(DSF_BLOCK as u32).to_le_bytes());
    fmt.extend_from_slice(&0_u32.to_le_bytes());

    let mut chunk = Vec::new();

    chunk.extend_from_slice(b"data");
    chunk.extend_from_slice(&((data.len() + 12) as u64).to_le_bytes());
    chunk.extend_from_slice(&data);

    let total = (28 + fmt.len() + chunk.len()) as u64;
    let mut file = Vec::new();

    file.extend_from_slice(b"DSD ");
    file.extend_from_slice(&28_u64.to_le_bytes());
    file.extend_from_slice(&total.to_le_bytes());
    file.extend_from_slice(&0_u64.to_le_bytes());
    file.extend_from_slice(&fmt);
    file.extend_from_slice(&chunk);
    file
}

fn config() -> EngineConfig {
    EngineConfig {
        buffer: Duration::from_millis(100),
        ..EngineConfig::default()
    }
}

fn player(sinks: Vec<SinkInfo>) -> Result<(Player, Arc<Mutex<Graph>>)> {
    reshaping_player(sinks, Reshaping::Refused)
}

fn reshaping_player(
    sinks: Vec<SinkInfo>,
    reshaping: Reshaping,
) -> Result<(Player, Arc<Mutex<Graph>>)> {
    let (backend, graph) = FakeSink::new(sinks);
    let backend = backend.reshaping(reshaping);
    let player = Player::with_backend(config(), move |_| Ok(Box::new(backend)))?;
    Ok((once_surveyed(player), graph))
}

fn once_surveyed(player: Player) -> Player {
    player.sinks_once_surveyed(PATIENCE);
    player
}

struct InMemory {
    source: SourceId,
    key: String,
    bytes: Vec<u8>,
}

impl MediaProvider for InMemory {
    fn source(&self) -> &SourceId {
        &self.source
    }

    fn open(&self, location: &MediaLocation) -> CodecResult<Media> {
        if location.locator().as_key() != Some(self.key.as_str()) {
            return Err(CodecError::LocatorNotUsable {
                location: location.clone(),
            });
        }

        Ok(Media {
            stream: Box::new(Reading::new(Cursor::new(self.bytes.clone()))),
            hint: None,
        })
    }
}

struct Slowly {
    held: Cursor<Vec<u8>>,
    opened: Arc<AtomicBool>,
}

impl std::io::Read for Slowly {
    fn read(&mut self, into: &mut [u8]) -> std::io::Result<usize> {
        const A_READ_TAKES: Duration = Duration::from_millis(2);
        const A_READ_AT_MOST: usize = 4_096;

        self.opened.store(true, Ordering::Release);
        thread::sleep(A_READ_TAKES);

        let most = into.len().min(A_READ_AT_MOST);
        self.held.read(&mut into[..most])
    }
}

impl std::io::Seek for Slowly {
    fn seek(&mut self, to: std::io::SeekFrom) -> std::io::Result<u64> {
        self.held.seek(to)
    }
}

struct SlowToRead {
    source: SourceId,
    bytes: Vec<u8>,
    opened: Arc<AtomicBool>,
}

impl MediaProvider for SlowToRead {
    fn source(&self) -> &SourceId {
        &self.source
    }

    fn open(&self, _: &MediaLocation) -> CodecResult<Media> {
        Ok(Media {
            stream: Box::new(Reading::new(Slowly {
                held: Cursor::new(self.bytes.clone()),
                opened: Arc::clone(&self.opened),
            })),
            hint: None,
        })
    }
}

struct ServesOnce {
    source: SourceId,
    key: String,
    bytes: Vec<u8>,
    served: AtomicU64,
}

impl MediaProvider for ServesOnce {
    fn source(&self) -> &SourceId {
        &self.source
    }

    fn open(&self, location: &MediaLocation) -> CodecResult<Media> {
        if location.locator().as_key() != Some(self.key.as_str())
            || self.served.fetch_add(1, Ordering::Relaxed) > 0
        {
            return Err(CodecError::LocatorNotUsable {
                location: location.clone(),
            });
        }

        Ok(Media {
            stream: Box::new(Reading::new(Cursor::new(self.bytes.clone()))),
            hint: None,
        })
    }
}

struct Gated {
    source: SourceId,
    bytes: Vec<u8>,
    open: Arc<AtomicBool>,
}

impl MediaProvider for Gated {
    fn source(&self) -> &SourceId {
        &self.source
    }

    fn open(&self, location: &MediaLocation) -> CodecResult<Media> {
        let deadline = Instant::now() + PATIENCE;

        while !self.open.load(Ordering::Acquire) && Instant::now() < deadline {
            thread::sleep(Duration::from_millis(1));
        }

        if location.locator().as_key() == Some("refused") {
            return Err(CodecError::LocatorNotUsable {
                location: location.clone(),
            });
        }
        Ok(Media {
            stream: Box::new(Reading::new(Cursor::new(self.bytes.clone()))),
            hint: None,
        })
    }
}

struct SlowToPrepare {
    source: SourceId,
    bytes: Vec<u8>,
    takes: Duration,
    prepared: Arc<AtomicBool>,
}

impl MediaProvider for SlowToPrepare {
    fn source(&self) -> &SourceId {
        &self.source
    }

    fn open(&self, _: &MediaLocation) -> CodecResult<Media> {
        thread::sleep(self.takes);
        self.prepared.store(true, Ordering::Release);
        Ok(Media {
            stream: Box::new(Reading::new(Cursor::new(self.bytes.clone()))),
            hint: None,
        })
    }
}

const NOT_DELAYED: Duration = Duration::ZERO;
const A_PREPARATION_LONGER_THAN_THE_GRAPH_IS_PULLED_FOR: Duration = Duration::from_millis(600);
const PREPARATIONS: [Duration; 2] = [
    NOT_DELAYED,
    A_PREPARATION_LONGER_THAN_THE_GRAPH_IS_PULLED_FOR,
];
const ENTERING_FRAMES_AHEAD_IN_THE_RING: usize = 1_000;

struct Entering {
    sources: Sources,
    location: MediaLocation,
    prepared: Arc<AtomicBool>,
}

fn prepared_after(preparation: Duration, bytes: Vec<u8>) -> Entering {
    let source = SourceId::new("slow").expect("a lowercase name");
    let prepared = Arc::new(AtomicBool::new(false));

    Entering {
        location: MediaLocation::new(source.clone(), "tracks/entering.wav"),
        sources: Sources::local().and(Arc::new(SlowToPrepare {
            source,
            bytes,
            takes: preparation,
            prepared: Arc::clone(&prepared),
        })),
        prepared,
    }
}

fn item_at(location: MediaLocation, id: u64) -> QueueItem {
    QueueItem {
        id: TrackId::new(id).expect("a non-zero track id"),
        location,
        span: None,
    }
}

fn wait_for_the_boundary_to_wait(
    player: &Player,
    graph: &Arc<Mutex<Graph>>,
    prepared: &AtomicBool,
    leaving_frames: usize,
) {
    let stride = frame_bytes(SampleFormat::S16);

    wait_for(
        player,
        |_| {
            let held = graph.lock();
            let Some(request) = held.requests.last() else {
                return false;
            };

            let ring_full_at_least = frames_in(RING_DEPTH, request.spec.rate) * 9 / 10;
            let played = held.played.len() / stride;
            let ready = held.frames_ready();

            prepared.load(Ordering::Acquire)
                && (played + ready >= leaving_frames + ENTERING_FRAMES_AHEAD_IN_THE_RING
                    || ready >= ring_full_at_least)
        },
        "the entering row to be prepared with the ring written as far as it goes",
    );

    assert!(
        plays(player, 1),
        "the graph read past the boundary while it was awaited"
    );
}

struct Trickling {
    source: SourceId,
    bytes: Vec<u8>,
    held_back_from: usize,
    arrived: Arc<AtomicBool>,
    served: Arc<AtomicU64>,
    live: bool,
}

struct Trickle {
    bytes: Vec<u8>,
    held_back_from: usize,
    at: usize,
    arrived: Arc<AtomicBool>,
    live: bool,
}

impl std::io::Read for Trickle {
    fn read(&mut self, into: &mut [u8]) -> std::io::Result<usize> {
        let until = if self.arrived.load(Ordering::Acquire) {
            self.bytes.len()
        } else {
            self.held_back_from
        };

        if self.at >= until && until < self.bytes.len() {
            thread::sleep(Duration::from_millis(5));
            return Err(std::io::ErrorKind::Interrupted.into());
        }

        let read = into.len().min(until - self.at);

        into[..read].copy_from_slice(&self.bytes[self.at..self.at + read]);
        self.at += read;
        Ok(read)
    }
}

impl std::io::Seek for Trickle {
    fn seek(&mut self, _: std::io::SeekFrom) -> std::io::Result<u64> {
        Err(std::io::ErrorKind::Unsupported.into())
    }
}

impl MediaStream for Trickle {
    fn is_seekable(&self) -> bool {
        false
    }

    fn byte_len(&self) -> Option<u64> {
        None
    }

    fn is_live(&self) -> bool {
        self.live
    }
}

struct ArrivesOnDrop(Arc<AtomicBool>);

impl Drop for ArrivesOnDrop {
    fn drop(&mut self) {
        self.0.store(true, Ordering::Release);
    }
}

impl MediaProvider for Trickling {
    fn source(&self) -> &SourceId {
        &self.source
    }

    fn open(&self, _: &MediaLocation) -> CodecResult<Media> {
        self.served.fetch_add(1, Ordering::AcqRel);
        Ok(Media {
            stream: Box::new(Trickle {
                bytes: self.bytes.clone(),
                held_back_from: self.held_back_from,
                at: 0,
                arrived: Arc::clone(&self.arrived),
                live: self.live,
            }),
            hint: None,
        })
    }
}

struct Breaking {
    source: SourceId,
    bytes: Vec<u8>,
    broken: Arc<AtomicBool>,
    reads_allowed: usize,
}

struct Broken {
    bytes: Vec<u8>,
    broken: Arc<AtomicBool>,
    at: usize,
    reads_allowed: usize,
}

impl std::io::Read for Broken {
    fn read(&mut self, into: &mut [u8]) -> std::io::Result<usize> {
        if self.broken.load(Ordering::Acquire) || self.reads_allowed == 0 {
            return Err(std::io::ErrorKind::InvalidData.into());
        }

        self.reads_allowed -= 1;

        let read = into.len().min(self.bytes.len() - self.at);

        into[..read].copy_from_slice(&self.bytes[self.at..self.at + read]);
        self.at += read;
        Ok(read)
    }
}

impl std::io::Seek for Broken {
    fn seek(&mut self, to: std::io::SeekFrom) -> std::io::Result<u64> {
        let length = self.bytes.len() as i64;
        let at = match to {
            std::io::SeekFrom::Start(at) => at as i64,
            std::io::SeekFrom::End(by) => length + by,
            std::io::SeekFrom::Current(by) => self.at as i64 + by,
        };

        self.at = at.clamp(0, length) as usize;
        Ok(self.at as u64)
    }
}

impl MediaStream for Broken {
    fn is_seekable(&self) -> bool {
        true
    }

    fn byte_len(&self) -> Option<u64> {
        Some(self.bytes.len() as u64)
    }
}

impl MediaProvider for Breaking {
    fn source(&self) -> &SourceId {
        &self.source
    }

    fn open(&self, _: &MediaLocation) -> CodecResult<Media> {
        Ok(Media {
            stream: Box::new(Broken {
                bytes: self.bytes.clone(),
                broken: Arc::clone(&self.broken),
                at: 0,
                reads_allowed: self.reads_allowed,
            }),
            hint: None,
        })
    }
}

fn player_over(sinks: Vec<SinkInfo>, sources: Arc<Sources>) -> Result<(Player, Arc<Mutex<Graph>>)> {
    settled_over(sinks, sources, config())
}

fn settled_over(
    sinks: Vec<SinkInfo>,
    sources: Arc<Sources>,
    config: EngineConfig,
) -> Result<(Player, Arc<Mutex<Graph>>)> {
    let (backend, graph) = FakeSink::new(sinks);
    let player = Player::with_sources_and_backend(config, sources, move |_| Ok(Box::new(backend)))?;
    Ok((once_surveyed(player), graph))
}

fn player_with_tail(
    sinks: Vec<SinkInfo>,
    latency: u64,
    answers_drain: bool,
) -> Result<(Player, Arc<Mutex<Graph>>)> {
    let (backend, graph) = FakeSink::with_tail(sinks, latency, answers_drain);
    let player = Player::with_backend(config(), move |_| Ok(Box::new(backend)))?;
    Ok((once_surveyed(player), graph))
}

fn track(path: &Path, id: u64) -> QueueItem {
    QueueItem {
        id: TrackId::new(id).expect("a non-zero track id"),
        location: MediaLocation::local(path),
        span: None,
    }
}

fn kept(path: &Path) -> Resumable {
    Resumable {
        location: MediaLocation::local(path),
        span: None,
        held: None,
    }
}

fn playing_row(player: &Player) -> Option<MediaLocation> {
    let playing = player.state().current?.id;
    player
        .queue()
        .iter()
        .find(|item| item.id == playing)
        .map(|item| item.location.clone())
}

fn drawn(player: &Player) -> Vec<MediaLocation> {
    player
        .queue()
        .iter()
        .map(|item| item.location.clone())
        .collect()
}

fn frame_bytes(format: SampleFormat) -> usize {
    usize::from(CHANNELS) * usize::from(format.bytes_per_sample().get())
}

fn wait_for(player: &Player, mut ready: impl FnMut(&Player) -> bool, what: &str) {
    let deadline = Instant::now() + PATIENCE;

    while Instant::now() < deadline {
        if ready(player) {
            return;
        }

        thread::sleep(Duration::from_millis(1));
    }

    panic!("timed out waiting for {what}; {}", transport(player));
}

fn heard_as_faded_in(played: &[u8], expected: &[u8]) -> bool {
    let stride = frame_bytes(SampleFormat::S16);
    let Some(expected) = expected.get(..played.len()) else {
        return false;
    };
    let Some(from) = played
        .iter()
        .zip(expected)
        .position(|(one, other)| one != other)
    else {
        return true;
    };

    let from = from / stride * stride;
    let faded = Frames::from_duration(FADED_OVER, SampleRate::HZ_44100).get() as usize * stride;

    let until = (from + faded).min(played.len());
    let samples = |bytes: &[u8]| -> Vec<i16> {
        bytes
            .as_chunks::<2>()
            .0
            .iter()
            .map(|sample| i16::from_le_bytes(*sample))
            .collect()
    };

    let no_louder = samples(&played[from..until])
        .iter()
        .zip(samples(&expected[from..until]))
        .all(|(heard, written)| heard.unsigned_abs() <= written.unsigned_abs());
    no_louder && played[until..] == expected[until..]
}

fn transport(player: &Player) -> String {
    let state = player.state();
    format!(
        "playback {:?}, track {:?} at row {:?} of {}, output {:?} after {} underruns",
        state.playback,
        state.current.map(|track| track.id.get()),
        state.queue_position,
        state.queue_len,
        state.output.map(|output| output.sink),
        state.output.map_or(0, |output| output.underruns),
    )
}

fn pulls(graph: &Graph) -> String {
    format!(
        "graph opened {} streams and closed {}, {} now, {} bytes pulled",
        graph.opens,
        graph.closes,
        if graph.active { "pulling" } else { "idle" },
        graph.played.len(),
    )
}

fn play_until(
    player: &Player,
    graph: &Arc<Mutex<Graph>>,
    block: usize,
    done: impl FnMut(&Player, &Graph) -> bool,
    what: &str,
) {
    play_paced_until(
        player,
        graph,
        block,
        PULL_TIMES_REAL_TIME_AT_MOST,
        done,
        what,
    );
}

fn play_paced_until(
    player: &Player,
    graph: &Arc<Mutex<Graph>>,
    block: usize,
    times_real_time: u32,
    done: impl FnMut(&Player, &Graph) -> bool,
    what: &str,
) {
    play_paced_within(player, graph, block, times_real_time, PATIENCE, done, what);
}

fn play_fed_until(
    player: &Player,
    graph: &Arc<Mutex<Graph>>,
    block: usize,
    done: impl Fn(&Player, &Graph) -> bool,
    what: &str,
) {
    let deadline = Instant::now() + PATIENCE;

    while Instant::now() < deadline {
        let pause = {
            let mut held = graph.lock();

            if done(player, &held) {
                return;
            }

            if held.holds_a_whole(block) {
                held.pull(block);
                held.pause_after_pulling(block, A_DEVICE_PULLS_AT_REAL_TIME)
            } else {
                SHORTEST_PAUSE_BETWEEN_PULLS
            }
        };

        thread::sleep(pause);
    }

    panic!(
        "timed out waiting for {what}; {}, {}",
        transport(player),
        pulls(&graph.lock())
    );
}

fn play_paced_within(
    player: &Player,
    graph: &Arc<Mutex<Graph>>,
    block: usize,
    times_real_time: u32,
    patience: Duration,
    mut done: impl FnMut(&Player, &Graph) -> bool,
    what: &str,
) {
    let began = Instant::now();
    let deadline = began + patience;
    let mut due = began;

    while Instant::now() < deadline {
        let (settled, pause) = {
            let mut held = graph.lock();

            held.pull(block);
            (
                done(player, &held),
                held.pause_after_pulling(block, times_real_time),
            )
        };

        if settled {
            return;
        }

        if times_real_time > A_DEVICE_PULLS_AT_REAL_TIME {
            thread::sleep(pause);
            continue;
        }

        let now = Instant::now();
        let next = due + pause;

        due = now
            .checked_sub(PULLS_CAUGHT_UP_ON_AT_MOST)
            .map_or(next, |oldest| next.max(oldest));
        thread::sleep(due.saturating_duration_since(now));
    }

    panic!(
        "timed out waiting for {what}; {}, {}",
        transport(player),
        pulls(&graph.lock())
    );
}

fn announce(graph: &Arc<Mutex<Graph>>, device: SinkInfo) {
    let mut held = graph.lock();
    let node = device.id;

    held.sinks.push(device);

    let announced = held
        .announce
        .as_ref()
        .map(|announce| announce.send(SinkChange::Added(node)));

    assert!(
        announced.is_some_and(|sent| sent.is_ok()),
        "the fake daemon could not announce its new device"
    );
}

fn playing(player: &Player) -> bool {
    player.state().playback == PlaybackState::Playing
}

fn paused(player: &Player) -> bool {
    player.state().playback == PlaybackState::Paused
}

fn plays(player: &Player, id: u64) -> bool {
    player
        .state()
        .current
        .is_some_and(|track| track.id.get() == id)
}

fn stand_still(player: &Player) {
    player
        .request(Command::Pause)
        .and_then(|outcome| outcome.wait_for(PATIENCE))
        .expect("the transport to take a pause");
    wait_for(player, paused, "the transport to stand still");
}

fn unshared(rows: &QueueRows) -> Vec<QueueItem> {
    rows.iter().map(|row| QueueItem::clone(row)).collect()
}

#[test]
fn a_new_player_answers_with_the_state_it_was_opened_under_before_its_first_pass() -> Result<()> {
    let half = Volume::new(0.5).expect("half is a volume");
    let config = EngineConfig {
        volume: half,
        speed: PlaybackSpeed {
            speed: Speed::FASTEST,
            pitch: SpeedPitch::Tape,
        },
        sing_along: true,
        ..config()
    };
    let (backend, _graph) =
        FakeSink::new(vec![sink(&[SampleRate::HZ_44100], &[SampleFormat::S16])]);

    let player = Player::with_backend(config, move |_| Ok(Box::new(backend)))?;

    let opened = player.state();

    player.request(Command::SetVolume(half))?.wait()?;

    let published = player.state();

    assert_eq!(opened.volume, half);
    assert_eq!(opened.speed.chosen.speed, Speed::FASTEST);
    assert!(opened.sing_along.chosen);
    assert_eq!(opened, published);
    Ok(())
}

#[test]
fn a_track_whose_sink_takes_its_format_reaches_the_graph_byte_for_byte() -> Result<()> {
    for bits in [16_u16, 24] {
        let format = carried(bits);
        let tree = Tree::new();
        let source = pcm(bits, FRAMES);

        let path = tree.write("track.wav", &source.file);

        let (player, graph) = player(vec![sink(&[SampleRate::HZ_44100], &[format])])?;

        player.send(Command::Load {
            items: vec![track(&path, 1)],
            start_at: 0,
            autoplay: true,
        })?;

        let wanted = source.stream.len();

        play_until(
            &player,
            &graph,
            BLOCK_FRAMES * frame_bytes(format),
            |_, graph| graph.played.len() >= wanted,
            "the whole track to reach the graph",
        );

        let graph = graph.lock();

        assert_eq!(
            graph.played, source.stream,
            "{bits}-bit audio did not survive the stream"
        );
        assert_eq!(graph.opens, 1, "{bits}-bit audio reopened the stream");
        assert_eq!(
            graph.requests.first().map(|request| request.spec),
            Some(StreamSpec::new(
                SampleRate::HZ_44100,
                ChannelLayout::Stereo,
                format
            ))
        );
        assert_eq!(
            graph.requests.first().map(|request| request.no_convert),
            Some(true)
        );
    }
    Ok(())
}

const SLEEVE: &[u8] = b"\x89PNG\r\n\x1a\nthe picture on the sleeve";

fn with_an_id3_tag(mut wave: Vec<u8>, frames: &[(&[u8; 4], Vec<u8>)]) -> Vec<u8> {
    let frames: Vec<u8> = frames
        .iter()
        .flat_map(|(id, body)| {
            let size = (body.len() as u32).to_be_bytes();

            [id.as_slice(), &size, &[0, 0], body].concat()
        })
        .collect();
    let synchsafe = [21, 14, 7, 0].map(|shift| (frames.len() >> shift) as u8 & 0x7f);

    let tag = [b"ID3\x03\0\0".as_slice(), &synchsafe, &frames].concat();

    chunk(&mut wave, b"id3 ", &tag);

    let riff = (wave.len() - 8) as u32;

    wave[4..8].copy_from_slice(&riff.to_le_bytes());
    wave
}

fn asked_to_show(path: &Path) -> Result<SongShown> {
    let (player, graph) = player(vec![sink(&[SampleRate::HZ_44100], &[SampleFormat::S16])])?;

    player.send(Command::Load {
        items: vec![track(path, 1)],
        start_at: 0,
        autoplay: true,
    })?;
    play_until(
        &player,
        &graph,
        BLOCK_FRAMES * frame_bytes(SampleFormat::S16),
        |_, graph| !graph.requests.is_empty(),
        "a stream to be asked for",
    );

    let shown = graph.lock().requests[0].shown.clone();

    Ok(shown)
}

#[test]
fn a_stream_is_asked_for_with_what_its_song_is_shown_by_and_a_cover_read_only_when_asked()
-> Result<()> {
    let tree = Tree::new();
    let text = |said: &str| [&[0], said.as_bytes()].concat();

    let tagged = tree.write(
        "tagged.wav",
        &with_an_id3_tag(
            pcm(16, FRAMES).file,
            &[
                (b"TPE1", text("Wren")),
                (b"TALB", text("Harbour")),
                (
                    b"APIC",
                    [b"\0image/png\0\x03\0".as_slice(), SLEEVE].concat(),
                ),
            ],
        ),
    );
    let bare = tree.write("bare.wav", &pcm(16, FRAMES).file);

    let shown = asked_to_show(&tagged)?;
    let unnamed = asked_to_show(&bare)?;

    assert_eq!(shown.artist.as_deref(), Some("Wren"));
    assert_eq!(shown.album.as_deref(), Some("Harbour"));

    let cover = shown.cover.expect("a cover to be read");

    assert!(
        cover.image_if_read().is_none(),
        "the cover was read before it was asked for"
    );

    let image = cover.image().expect("the picture the file carries");

    assert_eq!(image.kind, CoverKind::Png);
    assert_eq!(image.bytes, SLEEVE);
    assert_eq!((unnamed.artist, unnamed.album), (None, None));
    assert!(unnamed.cover.expect("a cover to be read").image().is_none());
    Ok(())
}

#[test]
fn a_seek_opening_a_fresh_stream_reuses_the_cover_already_read() -> Result<()> {
    let tree = Tree::new();
    let path = tree.write(
        "tagged.wav",
        &with_an_id3_tag(
            pcm(16, FRAMES * 8).file,
            &[(
                b"APIC",
                [b"\0image/png\0\x03\0".as_slice(), SLEEVE].concat(),
            )],
        ),
    );
    let (backend, graph) = FakeSink::new(vec![sink(&[SampleRate::HZ_44100], &[SampleFormat::S16])]);
    let backend = backend.holding_seconds_downstream();
    let player = once_surveyed(Player::with_backend(config(), move |_| {
        Ok(Box::new(backend))
    })?);

    player.send(Command::Load {
        items: vec![track(&path, 1)],
        start_at: 0,
        autoplay: true,
    })?;
    play_until(
        &player,
        &graph,
        BLOCK_FRAMES * frame_bytes(SampleFormat::S16),
        |_, graph| !graph.played.is_empty(),
        "the track to be heard",
    );

    let first = graph.lock().requests[0].shown.cover.clone();

    assert!(first.expect("a cover to be read").image().is_some());

    player.send(Command::Seek(Frames(u64::from(RATE) / 2)))?;
    play_until(
        &player,
        &graph,
        BLOCK_FRAMES * frame_bytes(SampleFormat::S16),
        |_, graph| graph.opens == 2,
        "a fresh stream for the seek",
    );

    let again = graph.lock().requests[1].shown.cover.clone();

    assert!(
        again
            .expect("a cover to be read")
            .image_if_read()
            .flatten()
            .is_some(),
        "the cover was to be read a second time"
    );
    Ok(())
}

const JPEG_SLEEVE: &[u8] = b"\xff\xd8\xff\xe0a picture kept in the catalog";

struct ScriptedCovers {
    catalog: Option<CoverArt>,
    fallback: Option<CoverArt>,
    catalog_calls: AtomicUsize,
    fallback_calls: AtomicUsize,
    asked_on: Mutex<Vec<Option<String>>>,
    gate: Option<crossbeam_channel::Receiver<()>>,
}

impl ScriptedCovers {
    fn new(catalog: Option<CoverArt>, fallback: Option<CoverArt>) -> Arc<Self> {
        Arc::new(Self {
            catalog,
            fallback,
            catalog_calls: AtomicUsize::new(0),
            fallback_calls: AtomicUsize::new(0),
            asked_on: Mutex::new(Vec::new()),
            gate: None,
        })
    }

    fn blocked(catalog: Option<CoverArt>, gate: crossbeam_channel::Receiver<()>) -> Arc<Self> {
        Arc::new(Self {
            catalog,
            fallback: None,
            catalog_calls: AtomicUsize::new(0),
            fallback_calls: AtomicUsize::new(0),
            asked_on: Mutex::new(Vec::new()),
            gate: Some(gate),
        })
    }
}

impl Covers for ScriptedCovers {
    fn cover(&self, _: &MediaLocation, _: Option<FrameSpan>) -> Option<CoverArt> {
        self.catalog_calls.fetch_add(1, Ordering::Relaxed);
        self.asked_on
            .lock()
            .push(thread::current().name().map(str::to_owned));

        if let Some(gate) = &self.gate {
            let _ = gate.recv_timeout(Duration::from_secs(5));
        }

        self.catalog.clone()
    }

    fn fallback(&self, _: &MediaLocation, _: Option<FrameSpan>) -> Option<CoverArt> {
        self.fallback_calls.fetch_add(1, Ordering::Relaxed);
        self.asked_on
            .lock()
            .push(thread::current().name().map(str::to_owned));
        self.fallback.clone()
    }
}

fn asked_to_show_with(path: &Path, sources: Arc<Sources>) -> Result<SongShown> {
    let (backend, graph) = FakeSink::new(vec![sink(&[SampleRate::HZ_44100], &[SampleFormat::S16])]);
    let player = once_surveyed(Player::with_sources_and_backend(
        config(),
        sources,
        move |_| Ok(Box::new(backend)),
    )?);

    player.send(Command::Load {
        items: vec![track(path, 1)],
        start_at: 0,
        autoplay: true,
    })?;
    play_until(
        &player,
        &graph,
        BLOCK_FRAMES * frame_bytes(SampleFormat::S16),
        |_, graph| !graph.requests.is_empty(),
        "a stream to be asked for",
    );

    let shown = graph.lock().requests[0].shown.clone();

    Ok(shown)
}

#[test]
fn a_files_own_picture_beats_a_fallback_and_a_catalog_cover_outranks_it() -> Result<()> {
    let tree = Tree::new();
    let tagged = tree.write(
        "tagged.wav",
        &with_an_id3_tag(
            pcm(16, FRAMES).file,
            &[(
                b"APIC",
                [b"\0image/png\0\x03\0".as_slice(), SLEEVE].concat(),
            )],
        ),
    );
    let fallback_only = ScriptedCovers::new(
        None,
        Some(CoverArt {
            format: ImageFormat::Jpeg,
            bytes: JPEG_SLEEVE.to_vec(),
        }),
    );

    let shown = asked_to_show_with(
        &tagged,
        Arc::new(Sources::local().covered_by(Arc::clone(&fallback_only) as Arc<dyn Covers>)),
    )?;
    let image = shown
        .cover
        .expect("a cover")
        .image()
        .expect("the file's own picture")
        .clone();

    assert_eq!(image.kind, CoverKind::Png);
    assert_eq!(image.bytes, SLEEVE);
    assert_eq!(fallback_only.fallback_calls.load(Ordering::Relaxed), 0);

    let from_catalog = ScriptedCovers::new(
        Some(CoverArt {
            format: ImageFormat::Jpeg,
            bytes: JPEG_SLEEVE.to_vec(),
        }),
        None,
    );
    let shown = asked_to_show_with(
        &tagged,
        Arc::new(Sources::local().covered_by(Arc::clone(&from_catalog) as Arc<dyn Covers>)),
    )?;
    let image = shown
        .cover
        .expect("a cover")
        .image()
        .expect("the catalog's cover")
        .clone();

    assert_eq!(image.kind, CoverKind::Jpeg);
    assert_eq!(image.bytes, JPEG_SLEEVE);
    Ok(())
}

#[test]
fn a_song_without_a_picture_asks_the_cover_seam_once_and_off_the_engine_thread() -> Result<()> {
    let tree = Tree::new();
    let bare = tree.write("bare.wav", &pcm(16, FRAMES * 8).file);
    let covers = ScriptedCovers::new(
        None,
        Some(CoverArt {
            format: ImageFormat::Jpeg,
            bytes: JPEG_SLEEVE.to_vec(),
        }),
    );
    let sources = Arc::new(Sources::local().covered_by(Arc::clone(&covers) as Arc<dyn Covers>));
    let (backend, graph) = FakeSink::new(vec![sink(&[SampleRate::HZ_44100], &[SampleFormat::S16])]);
    let backend = backend.holding_seconds_downstream();

    let player = once_surveyed(Player::with_sources_and_backend(
        config(),
        sources,
        move |_| Ok(Box::new(backend)),
    )?);

    player.send(Command::Load {
        items: vec![track(&bare, 1)],
        start_at: 0,
        autoplay: true,
    })?;
    play_until(
        &player,
        &graph,
        BLOCK_FRAMES * frame_bytes(SampleFormat::S16),
        |_, graph| !graph.played.is_empty(),
        "the bare track to play",
    );

    assert_eq!(covers.catalog_calls.load(Ordering::Relaxed), 0);
    assert_eq!(covers.fallback_calls.load(Ordering::Relaxed), 0);

    let first = graph.lock().requests[0]
        .shown
        .cover
        .clone()
        .expect("a cover");

    assert!(first.image_if_read().is_none());

    let image = first.image().expect("the fallback cover").clone();

    assert_eq!(image.kind, CoverKind::Jpeg);
    assert_eq!(image.bytes, JPEG_SLEEVE);
    assert_eq!(covers.catalog_calls.load(Ordering::Relaxed), 1);
    assert_eq!(covers.fallback_calls.load(Ordering::Relaxed), 1);
    assert!(
        covers
            .asked_on
            .lock()
            .iter()
            .all(|name| name.as_deref() != Some("resonate-engine")),
        "the cover seam ran on the engine thread"
    );

    player.send(Command::Seek(Frames(u64::from(RATE) / 2)))?;
    play_until(
        &player,
        &graph,
        BLOCK_FRAMES * frame_bytes(SampleFormat::S16),
        |_, graph| graph.opens == 2,
        "a fresh stream for the seek",
    );

    let again = graph.lock().requests[1]
        .shown
        .cover
        .clone()
        .expect("a cover");

    assert!(again.image_if_read().flatten().is_some());
    assert_eq!(
        again.image().map(|image| image.bytes.as_slice()),
        Some(JPEG_SLEEVE)
    );
    assert_eq!(covers.catalog_calls.load(Ordering::Relaxed), 1);
    assert_eq!(covers.fallback_calls.load(Ordering::Relaxed), 1);
    Ok(())
}

#[test]
fn a_failing_or_slow_cover_seam_never_stops_or_delays_a_song_playing() -> Result<()> {
    let tree = Tree::new();
    let bare = tree.write("bare.wav", &pcm(16, FRAMES * 2).file);

    let failing = ScriptedCovers::new(None, None);
    let shown = asked_to_show_with(
        &bare,
        Arc::new(Sources::local().covered_by(Arc::clone(&failing) as Arc<dyn Covers>)),
    )?;

    assert!(shown.cover.expect("a cover").image().is_none());
    assert_eq!(failing.catalog_calls.load(Ordering::Relaxed), 1);
    assert_eq!(failing.fallback_calls.load(Ordering::Relaxed), 1);

    let (release, blocked) = crossbeam_channel::bounded::<()>(0);
    let slow = ScriptedCovers::blocked(
        Some(CoverArt {
            format: ImageFormat::Jpeg,
            bytes: JPEG_SLEEVE.to_vec(),
        }),
        blocked,
    );
    let sources = Arc::new(Sources::local().covered_by(Arc::clone(&slow) as Arc<dyn Covers>));
    let (backend, graph) = FakeSink::new(vec![sink(&[SampleRate::HZ_44100], &[SampleFormat::S16])]);

    let player = once_surveyed(Player::with_sources_and_backend(
        config(),
        sources,
        move |_| Ok(Box::new(backend)),
    )?);
    let started = Instant::now();

    player.send(Command::Load {
        items: vec![track(&bare, 1)],
        start_at: 0,
        autoplay: true,
    })?;
    play_until(
        &player,
        &graph,
        BLOCK_FRAMES * frame_bytes(SampleFormat::S16),
        |_, graph| !graph.played.is_empty(),
        "the song to play while the cover seam is blocked",
    );

    assert!(started.elapsed() < Duration::from_secs(2));
    assert_eq!(slow.catalog_calls.load(Ordering::Relaxed), 0);

    let cover = graph.lock().requests[0]
        .shown
        .cover
        .clone()
        .expect("a cover");
    let reading = thread::spawn(move || cover.image().cloned());

    drop(release);

    let read = reading
        .join()
        .expect("the reader finishes")
        .expect("a cover");

    assert_eq!(read.kind, CoverKind::Jpeg);
    assert_eq!(read.bytes, JPEG_SLEEVE);
    Ok(())
}

fn surround(rates: &[SampleRate], formats: &[SampleFormat]) -> SinkInfo {
    SinkInfo {
        formats: formats
            .iter()
            .map(|format| SinkFormats {
                format: *format,
                words: Words::offered_for(*format),
                rates: rates.to_vec(),
                channels: vec![ChannelLayout::Stereo, ChannelLayout::Surround51],
            })
            .collect(),
        ..sink(rates, formats)
    }
}

#[test]
fn a_stereo_sink_is_handed_a_stereo_stream_of_a_surround_track() -> Result<()> {
    const SURROUND: u16 = 6;

    let tree = Tree::new();
    let source = pcm_of(16, SURROUND, FRAMES);

    let path = tree.write("surround.wav", &source.file);

    let (player, graph) = player(vec![sink(&[SampleRate::HZ_44100], &[SampleFormat::S16])])?;

    player.send(Command::Load {
        items: vec![track(&path, 1)],
        start_at: 0,
        autoplay: true,
    })?;

    wait_for(&player, playing, "the stream to open");

    let status = player.state().output.expect("an output status");

    assert_eq!(status.negotiated.channels, ChannelLayout::Stereo);
    assert_eq!(status.mode, OutputMode::Converted);

    let wanted = FRAMES * frame_bytes(SampleFormat::S16);

    play_until(
        &player,
        &graph,
        BLOCK_FRAMES * frame_bytes(SampleFormat::S16),
        |_, graph| graph.played.len() >= wanted,
        "the downmixed track to reach the graph",
    );

    let graph = graph.lock();

    assert_eq!(
        graph.requests.first().map(|request| request.spec),
        Some(status.negotiated),
        "the graph was asked for a layout the sink never advertised"
    );
    assert_eq!(graph.opens, 1, "the downmix reopened the stream");
    Ok(())
}

#[test]
fn a_surround_sink_is_handed_every_channel_the_file_carries() -> Result<()> {
    const SURROUND: u16 = 6;

    let tree = Tree::new();
    let source = pcm_of(16, SURROUND, FRAMES);

    let path = tree.write("surround.wav", &source.file);

    let (player, graph) = player(vec![surround(
        &[SampleRate::HZ_44100],
        &[SampleFormat::S16],
    )])?;

    player.send(Command::Load {
        items: vec![track(&path, 1)],
        start_at: 0,
        autoplay: true,
    })?;

    let wanted = source.stream.len();

    play_until(
        &player,
        &graph,
        BLOCK_FRAMES * usize::from(SURROUND) * 2,
        |_, graph| graph.played.len() >= wanted,
        "the whole surround track to reach the graph",
    );

    let status = player.state().output.expect("an output status");

    assert_eq!(status.negotiated.channels, ChannelLayout::Surround51);
    assert_eq!(status.mode, OutputMode::BitPerfect);

    let graph = graph.lock();

    assert_eq!(
        graph.played, source.stream,
        "a sink that takes 5.1 was handed something else"
    );
    Ok(())
}

#[test]
fn a_fold_to_stereo_moves_a_surround_sink_onto_its_stereo_stream_and_back() -> Result<()> {
    const SURROUND: u16 = 6;

    let tree = Tree::new();
    let source = pcm_of(16, SURROUND, FRAMES * 4);

    let path = tree.write("surround.wav", &source.file);

    let (player, graph) = player(vec![surround(
        &[SampleRate::HZ_44100],
        &[SampleFormat::S16],
    )])?;
    let block = BLOCK_FRAMES * usize::from(SURROUND) * 2;

    player.send(Command::Load {
        items: vec![track(&path, 1)],
        start_at: 0,
        autoplay: true,
    })?;
    play_until(
        &player,
        &graph,
        block,
        |player, graph| published_once_opened(player, graph, ChannelLayout::Surround51, 1),
        "the surround stream to open",
    );

    answered(&player, Command::SetChannelFold(ChannelFold::Stereo))?;

    assert_eq!(player.output_settings().channel_fold, ChannelFold::Stereo);

    play_until(
        &player,
        &graph,
        block,
        |player, graph| published_once_opened(player, graph, ChannelLayout::Stereo, 2),
        "the stream to fold to stereo",
    );

    answered(&player, Command::SetChannelFold(ChannelFold::Source))?;
    play_until(
        &player,
        &graph,
        block,
        |player, graph| published_once_opened(player, graph, ChannelLayout::Surround51, 3),
        "the stream to carry every channel again",
    );

    let graph = graph.lock();

    assert_eq!(
        graph
            .requests
            .iter()
            .map(|request| request.spec.channels)
            .collect::<Vec<_>>(),
        [
            ChannelLayout::Surround51,
            ChannelLayout::Stereo,
            ChannelLayout::Surround51
        ]
    );
    Ok(())
}

#[test]
fn changing_balance_swap_or_polarity_while_playing_reaches_the_output_without_reopening()
-> Result<()> {
    const LEFT: i16 = 16_000;
    const RIGHT: i16 = 8_000;
    const TOLERANCE: i32 = 32;

    let tree = Tree::new();
    let data: Vec<u8> = (0..FRAMES * 20)
        .flat_map(|_| [LEFT.to_le_bytes(), RIGHT.to_le_bytes()].concat())
        .collect();

    let path = tree.write("asymmetric.wav", &wave(16, CHANNELS, &data));

    let (player, graph) = player(vec![sink(&[SampleRate::HZ_44100], &[SampleFormat::S16])])?;
    let block = BLOCK_FRAMES * frame_bytes(SampleFormat::S16);

    let last_frame = |graph: &Graph| -> Option<(i16, i16)> {
        let bytes = graph.played.last_chunk::<4>()?;
        Some((
            i16::from_le_bytes([bytes[0], bytes[1]]),
            i16::from_le_bytes([bytes[2], bytes[3]]),
        ))
    };
    let near =
        |actual: i16, expected: i16| (i32::from(actual) - i32::from(expected)).abs() <= TOLERANCE;

    player.send(Command::Load {
        items: vec![track(&path, 1)],
        start_at: 0,
        autoplay: true,
    })?;
    play_until(
        &player,
        &graph,
        block,
        |player, graph| {
            player.state().output.map(|output| output.mode) == Some(OutputMode::BitPerfect)
                && last_frame(graph) == Some((LEFT, RIGHT))
        },
        "neutral stereo to play bit-perfect",
    );

    answered(&player, Command::SetBalance(Balance::LEFT))?;
    play_until(
        &player,
        &graph,
        block,
        |player, graph| {
            player.state().output.map(|output| output.mode) == Some(OutputMode::Converted)
                && last_frame(graph).is_some_and(|(left, right)| near(left, LEFT) && near(right, 0))
        },
        "full left balance to silence the right channel",
    );

    assert_eq!(player.output_settings().balance, Balance::LEFT);

    answered(&player, Command::SetBalance(Balance::CENTER))?;
    answered(&player, Command::SetChannelSwap(ChannelSwap::Swapped))?;
    play_until(
        &player,
        &graph,
        block,
        |_, graph| {
            last_frame(graph).is_some_and(|(left, right)| near(left, RIGHT) && near(right, LEFT))
        },
        "swapped channels to reach the output",
    );

    answered(&player, Command::SetChannelSwap(ChannelSwap::Normal))?;
    answered(&player, Command::SetPolarity(Polarity::InvertLeft))?;
    play_until(
        &player,
        &graph,
        block,
        |_, graph| {
            last_frame(graph).is_some_and(|(left, right)| near(left, -LEFT) && near(right, RIGHT))
        },
        "left polarity inversion to reach the output",
    );

    answered(&player, Command::SetPolarity(Polarity::Normal))?;
    play_until(
        &player,
        &graph,
        block,
        |player, graph| {
            player.state().output.map(|output| output.mode) == Some(OutputMode::BitPerfect)
                && last_frame(graph) == Some((LEFT, RIGHT))
        },
        "returning to neutral to restore bit-perfect playback",
    );

    assert_eq!(
        graph.lock().opens,
        1,
        "changing balance, swap or polarity reopened the stream"
    );
    Ok(())
}

#[test]
fn a_mono_fold_of_a_stereo_song_publishes_its_remix_through_mono_and_the_source_choice_none()
-> Result<()> {
    let tree = Tree::new();
    let source = pcm(16, FRAMES * 4);

    let path = tree.write("stereo.wav", &source.file);

    let (player, graph) = player(vec![sink(&[SampleRate::HZ_44100], &[SampleFormat::S16])])?;
    let block = BLOCK_FRAMES * frame_bytes(SampleFormat::S16);
    let published = |player: &Player| player.state().output.map(|output| output.stages);

    player.send(Command::Load {
        items: vec![track(&path, 1)],
        start_at: 0,
        autoplay: true,
    })?;
    play_until(
        &player,
        &graph,
        block,
        |player, _| published(player).is_some(),
        "the stereo stream to open",
    );

    let opened = published(&player);

    answered(&player, Command::SetChannelFold(ChannelFold::Mono))?;
    play_until(
        &player,
        &graph,
        block,
        |player, _| published(player).is_some_and(|stages| stages.runs(Stage::Remix)),
        "the remix through mono to be published",
    );

    let folded = published(&player);

    answered(&player, Command::SetChannelFold(ChannelFold::Source))?;
    play_until(
        &player,
        &graph,
        block,
        |player, _| published(player).is_some_and(|stages| !stages.runs(Stage::Remix)),
        "the remix to be dropped again",
    );

    let unfolded = published(&player);

    assert_eq!(opened.and_then(Stages::folded_through), None);
    assert_eq!(
        folded.and_then(Stages::folded_through),
        Some(ChannelLayout::Mono)
    );
    assert_eq!(unfolded.and_then(Stages::folded_through), None);
    Ok(())
}

#[test]
fn an_output_is_told_changed_once_the_graph_has_opened_its_stream() -> Result<()> {
    const SURROUND: u16 = 6;

    let tree = Tree::new();
    let source = pcm_of(16, SURROUND, FRAMES * 4);

    let path = tree.write("surround.wav", &source.file);

    let (player, graph) = player(vec![surround(
        &[SampleRate::HZ_44100],
        &[SampleFormat::S16],
    )])?;
    let block = BLOCK_FRAMES * usize::from(SURROUND) * 2;
    let events = player.events().clone();
    let mut told = Vec::new();

    player.send(Command::Load {
        items: vec![track(&path, 1)],
        start_at: 0,
        autoplay: true,
    })?;
    play_until(
        &player,
        &graph,
        block,
        |_, graph| {
            hear_the_outputs_told(&events, graph, &mut told);
            told.last() == Some(&ChannelLayout::Surround51)
        },
        "the surround stream to be told",
    );

    answered(&player, Command::SetChannelFold(ChannelFold::Stereo))?;
    play_until(
        &player,
        &graph,
        block,
        |_, graph| {
            hear_the_outputs_told(&events, graph, &mut told);
            told.last() == Some(&ChannelLayout::Stereo)
        },
        "the stereo stream to be told",
    );

    assert_eq!(
        told.first(),
        Some(&ChannelLayout::Surround51),
        "the surround output was told before its stream opened, or never"
    );
    Ok(())
}

fn hear_the_outputs_told(events: &Receiver<Event>, graph: &Graph, told: &mut Vec<ChannelLayout>) {
    for event in events.try_iter() {
        let Event::OutputChanged(status) = event else {
            continue;
        };
        let opened = graph.requests.last().map(|request| request.spec);

        assert_eq!(
            opened,
            Some(status.negotiated),
            "an output was told changed before the graph opened its stream: {}",
            pulls(graph)
        );

        told.push(status.negotiated.channels);
    }
}

fn published_once_opened(
    player: &Player,
    graph: &Graph,
    layout: ChannelLayout,
    opens: usize,
) -> bool {
    let published = player
        .state()
        .output
        .map(|output| output.negotiated.channels);
    let reads = published == Some(layout);

    assert!(
        !reads || graph.requests.len() >= opens,
        "the status published {layout:?} before the graph was asked to open it: {}",
        pulls(graph)
    );
    reads
}

const FRONT_THREE_AND_REAR_PAIR: u32 = 0x37;
const KSDATAFORMAT_SUBTYPE_PCM: [u8; 16] = [
    0x01, 0x00, 0x00, 0x00, 0x00, 0x00, 0x10, 0x00, 0x80, 0x00, 0x00, 0xAA, 0x00, 0x38, 0x9B, 0x71,
];

fn five_point_oh(frames: usize) -> Pcm {
    const FIVE: u16 = 5;
    const BITS: u16 = 16;

    let block_align = FIVE * BITS / 8;
    let mut fmt = Vec::new();

    fmt.extend_from_slice(&0xFFFE_u16.to_le_bytes());
    fmt.extend_from_slice(&FIVE.to_le_bytes());
    fmt.extend_from_slice(&RATE.to_le_bytes());
    fmt.extend_from_slice(&(RATE * u32::from(block_align)).to_le_bytes());
    fmt.extend_from_slice(&block_align.to_le_bytes());
    fmt.extend_from_slice(&BITS.to_le_bytes());
    fmt.extend_from_slice(&22_u16.to_le_bytes());
    fmt.extend_from_slice(&BITS.to_le_bytes());
    fmt.extend_from_slice(&FRONT_THREE_AND_REAR_PAIR.to_le_bytes());
    fmt.extend_from_slice(&KSDATAFORMAT_SUBTYPE_PCM);

    let stream: Vec<u8> = (0..frames * usize::from(FIVE))
        .flat_map(|n| ((n % 30_000) as i16).to_le_bytes())
        .collect();

    let mut body = b"WAVE".to_vec();

    chunk(&mut body, b"fmt ", &fmt);
    chunk(&mut body, b"data", &stream);

    let mut file = b"RIFF".to_vec();

    file.extend_from_slice(&(body.len() as u32).to_le_bytes());
    file.extend_from_slice(&body);
    Pcm { file, stream }
}

#[test]
fn a_graph_settling_on_the_five_point_oh_it_was_asked_for_leaves_the_stream_alone() -> Result<()> {
    let tree = Tree::new();
    let source = five_point_oh(FRAMES);

    let path = tree.write("five.wav", &source.file);

    let five = SinkInfo {
        formats: vec![SinkFormats {
            format: SampleFormat::S16,
            words: Words::Whole,
            rates: vec![SampleRate::HZ_44100],
            channels: vec![ChannelLayout::Stereo, ChannelLayout::Surround50],
        }],
        ..sink(&[SampleRate::HZ_44100], &[SampleFormat::S16])
    };
    let (player, graph) = player(vec![five])?;

    player.send(Command::Load {
        items: vec![track(&path, 1)],
        start_at: 0,
        autoplay: true,
    })?;
    wait_for(&player, playing, "the stream to open");

    let asked = graph.lock().requests[0].spec;

    assert_eq!(asked.channels, ChannelLayout::Surround50);

    graph
        .lock()
        .events
        .as_ref()
        .expect("an open stream")
        .send(StreamEvent::FormatChanged {
            spec: asked,
            words: Words::Whole,
        })
        .expect("the engine hears the stream");
    wait_for(
        &player,
        |player| player.state().output.and_then(|output| output.words) == Some(Words::Whole),
        "the settled format to be heard",
    );

    let wanted = source.stream.len();

    play_until(
        &player,
        &graph,
        BLOCK_FRAMES * 5 * 2,
        |_, graph| graph.played.len() >= wanted,
        "the whole 5.0 track to reach the graph",
    );

    let graph = graph.lock();

    assert_eq!(
        graph.opens, 1,
        "a graph answering the layout it was asked for had the stream rebuilt"
    );
    assert_eq!(
        graph.played, source.stream,
        "a sink that takes 5.0 was handed something else"
    );
    Ok(())
}

#[test]
fn a_sink_that_cannot_take_the_source_rate_is_asked_for_a_converted_stream() -> Result<()> {
    let tree = Tree::new();
    let source = pcm(16, FRAMES);

    let path = tree.write("track.wav", &source.file);

    let (player, graph) = player(vec![sink(&[SampleRate::HZ_48000], &[SampleFormat::S32])])?;

    player.send(Command::Load {
        items: vec![track(&path, 1)],
        start_at: 0,
        autoplay: true,
    })?;

    wait_for(&player, playing, "the stream to open");

    let status = player.state().output.expect("an output status");

    assert_eq!(status.negotiated.rate, SampleRate::HZ_48000);
    assert_eq!(status.negotiated.format, SampleFormat::S32);
    assert_eq!(status.mode, OutputMode::Converted);
    assert_eq!(
        graph.lock().requests.first().map(|request| request.spec),
        Some(status.negotiated)
    );
    Ok(())
}

#[test]
fn formats_a_device_newly_offers_are_followed_where_the_plan_moves_and_left_alone_where_not()
-> Result<()> {
    let tree = Tree::new();
    let source = pcm(16, FRAMES * 40);

    let path = tree.write("track.wav", &source.file);

    let (player, graph) = player(vec![sink(&[SampleRate::HZ_48000], &[SampleFormat::F32])])?;

    player.send(Command::Load {
        items: vec![track(&path, 1)],
        start_at: 0,
        autoplay: true,
    })?;
    wait_for(&player, playing, "the stream to open");

    let mixed = player.state().output.expect("an output status");

    assert_eq!(mixed.mode, OutputMode::Converted);

    let surveyed = graph.lock().enumerations;

    answered(&player, Command::FollowTheFormats)?;
    wait_for(
        &player,
        |_| graph.lock().enumerations > surveyed,
        "the device to be surveyed again",
    );
    thread::sleep(A_SHORT_DOZE);

    assert_eq!(graph.lock().opens, 1);

    graph.lock().sinks = vec![sink(
        &[SampleRate::HZ_44100, SampleRate::HZ_48000],
        &[SampleFormat::S16, SampleFormat::F32],
    )];
    answered(&player, Command::FollowTheFormats)?;
    wait_for(
        &player,
        |player| {
            player
                .state()
                .output
                .is_some_and(|output| output.mode == OutputMode::BitPerfect)
                && graph.lock().opens == 2
        },
        "the stream to reopen in the song's own format",
    );

    let held = graph.lock();

    assert_eq!(held.opens, 2);
    assert_eq!(
        held.requests.last().map(|request| request.spec),
        Some(StreamSpec::new(
            SampleRate::HZ_44100,
            ChannelLayout::Stereo,
            SampleFormat::S16
        ))
    );
    Ok(())
}

#[test]
fn the_published_stamp_holds_while_the_queue_holds_the_rows_it_was_loaded_with() -> Result<()> {
    let tree = Tree::new();
    let source = pcm(16, FRAMES);

    let first = tree.write("first.wav", &source.file);
    let second = tree.write("second.wav", &source.file);

    let (player, _graph) = player(vec![sink(&[SampleRate::HZ_44100], &[SampleFormat::S16])])?;
    let items = vec![track(&first, 1), track(&second, 2)];
    let as_loaded = stamp_of(&items);

    player.send(Command::Load {
        items,
        start_at: 0,
        autoplay: true,
    })?;
    wait_for(&player, playing, "the stream to open");
    wait_for(
        &player,
        |player| player.state().queue_stamp == as_loaded,
        "the loaded queue to publish the stamp it was loaded with",
    );

    player
        .request(Command::Move {
            rows: Span::one(0),
            to: 1,
        })?
        .wait_for(PATIENCE)?;
    wait_for(
        &player,
        |player| {
            player
                .queue()
                .first()
                .is_some_and(|item| item.id.get() == 2)
        },
        "the moved row to publish",
    );

    assert_eq!(
        player.state().queue_stamp,
        as_loaded,
        "a move took rows out of the queue"
    );

    player
        .request(Command::Insert {
            items: vec![track(&first, 3)],
            at: Placement::Queued,
            play: false,
        })?
        .wait_for(PATIENCE)?;
    wait_for(
        &player,
        |player| player.state().queue_len == 3,
        "the queued row to publish",
    );

    assert_eq!(
        player.state().queue_stamp,
        as_loaded,
        "a row queued to play next took the queue out of what it was playing from"
    );

    player
        .request(Command::Insert {
            items: vec![track(&second, 4)],
            at: Placement::At(0),
            play: false,
        })?
        .wait_for(PATIENCE)?;
    wait_for(
        &player,
        |player| player.state().queue_len == 4,
        "the arriving row to publish",
    );

    assert_ne!(
        player.state().queue_stamp,
        as_loaded,
        "a row put into what plays left the queue stamped as it was loaded"
    );

    player
        .request(Command::Remove(Span::one(0)))?
        .wait_for(PATIENCE)?;
    wait_for(
        &player,
        |player| player.state().queue_len == 3,
        "the dropped row to publish",
    );

    assert_eq!(
        player.state().queue_stamp,
        as_loaded,
        "a queue holding the rows it was loaded with stamped otherwise"
    );
    Ok(())
}

#[test]
fn a_command_answered_is_one_the_published_state_already_says() -> Result<()> {
    let (player, _graph) = player(vec![sink(&[SampleRate::HZ_44100], &[SampleFormat::S16])])?;
    let half = Volume::new(0.5).expect("half is a volume");

    player
        .request(Command::SetShuffle(true))?
        .wait_for(PATIENCE)?;

    assert!(
        player.state().shuffle,
        "a shuffle was answered before it was published"
    );

    player
        .request(Command::SetRepeat(RepeatMode::Track))?
        .wait_for(PATIENCE)?;

    assert_eq!(
        player.state().repeat,
        RepeatMode::Track,
        "a repeat was answered before it was published"
    );

    player
        .request(Command::SetVolume(half))?
        .wait_for(PATIENCE)?;

    assert_eq!(
        player.state().volume,
        half,
        "a volume was answered before it was published"
    );
    Ok(())
}

#[test]
fn pausing_stops_the_graph_and_playing_starts_it_again() -> Result<()> {
    let tree = Tree::new();
    let source = pcm(16, FRAMES);

    let path = tree.write("track.wav", &source.file);

    let (player, graph) = player(vec![sink(&[SampleRate::HZ_44100], &[SampleFormat::S16])])?;

    player.send(Command::Load {
        items: vec![track(&path, 1)],
        start_at: 0,
        autoplay: true,
    })?;
    wait_for(&player, playing, "the stream to open");

    assert!(graph.lock().active);

    player.request(Command::Pause)?.wait_for(PATIENCE)?;

    assert!(!graph.lock().active);

    wait_for(
        &player,
        |player| player.state().playback == PlaybackState::Paused,
        "the transport to report itself paused",
    );

    player.request(Command::Play)?.wait_for(PATIENCE)?;

    assert!(graph.lock().active);

    wait_for(&player, playing, "the transport to report itself playing");

    assert_eq!(graph.lock().opens, 1, "a pause reopened the stream");
    Ok(())
}

#[test]
fn two_players_in_one_process_play_at_once_each_on_its_own_sink_and_steered_alone() -> Result<()> {
    let tree = Tree::new();
    let source = pcm(16, FRAMES);
    let other_source = pcm(16, FRAMES / 2);

    let path = tree.write("track.wav", &source.file);
    let other_path = tree.write("other.wav", &other_source.file);
    let usb = SinkInfo {
        id: SinkId::new(2),
        name: NodeName::new("alsa_output.usb"),
        aliases: Vec::new(),
        is_default: false,
        ..sink(&[SampleRate::HZ_44100], &[SampleFormat::S16])
    };

    let (one, one_graph) = player(vec![sink(&[SampleRate::HZ_44100], &[SampleFormat::S16])])?;
    let (other, other_graph) = player(vec![usb])?;

    one.send(Command::Load {
        items: vec![track(&path, 1)],
        start_at: 0,
        autoplay: true,
    })?;
    other.send(Command::Load {
        items: vec![track(&other_path, 1)],
        start_at: 0,
        autoplay: true,
    })?;
    wait_for(&one, playing, "the first player to play");
    wait_for(&other, playing, "the second player to play");

    let both_pulling = one_graph.lock().active && other_graph.lock().active;

    one.request(Command::Pause)?.wait_for(PATIENCE)?;

    let paused_alone = !one_graph.lock().active && other_graph.lock().active;

    one.request(Command::Play)?.wait_for(PATIENCE)?;

    let block = BLOCK_FRAMES * frame_bytes(SampleFormat::S16);
    let deadline = Instant::now() + PATIENCE;
    let whole =
        |graph: &Arc<Mutex<Graph>>, wanted: &Pcm| graph.lock().played.len() >= wanted.stream.len();

    while !(whole(&one_graph, &source) && whole(&other_graph, &other_source))
        && Instant::now() < deadline
    {
        one_graph.lock().pull(block);
        other_graph.lock().pull(block);
        thread::sleep(SHORTEST_PAUSE_BETWEEN_PULLS);
    }

    let one_graph = one_graph.lock();
    let other_graph = other_graph.lock();

    assert!(both_pulling, "two players were not pulled at once");
    assert!(paused_alone, "pausing one player stood the other down");
    assert!(
        heard_as_faded_in(&one_graph.played, &source.stream)
            && one_graph.played.len() >= source.stream.len(),
        "the first player's track did not reach its own graph whole: {}",
        pulls(&one_graph)
    );
    assert_eq!(
        other_graph.played.get(..other_source.stream.len()),
        Some(other_source.stream.as_slice()),
        "the second player's track did not reach its own graph byte for byte: {}",
        pulls(&other_graph)
    );
    assert_eq!(
        one_graph
            .requests
            .iter()
            .map(|request| request.target)
            .collect::<Vec<_>>(),
        vec![Some(SinkId::new(1))],
        "the first player opened beyond its own sink"
    );
    assert_eq!(
        other_graph
            .requests
            .iter()
            .map(|request| request.target)
            .collect::<Vec<_>>(),
        vec![Some(SinkId::new(2))],
        "the second player opened beyond its own sink"
    );
    Ok(())
}

struct FakeZones {
    sinks: Vec<SinkInfo>,
    graphs: Mutex<BTreeMap<ZoneId, Arc<Mutex<Graph>>>>,
    closed: Mutex<Vec<ZoneId>>,
}

impl FakeZones {
    fn over(sinks: Vec<SinkInfo>) -> Arc<Self> {
        Arc::new(Self {
            sinks,
            graphs: Mutex::new(BTreeMap::new()),
            closed: Mutex::new(Vec::new()),
        })
    }

    fn started(self: &Arc<Self>) -> Result<Arc<Zones>> {
        let first = self.opened(&Opening::anew(ZoneId::FIRST))?;
        Ok(Zones::start(
            first,
            ZoneName::first_given_to(ZoneId::FIRST),
            Arc::clone(self) as Arc<dyn Opens>,
        ))
    }

    fn graph(&self, zone: ZoneId) -> Arc<Mutex<Graph>> {
        Arc::clone(
            self.graphs
                .lock()
                .get(&zone)
                .expect("every zone opened has a graph of its own"),
        )
    }
}

impl Opens for FakeZones {
    fn open(&self, opening: &Opening, alongside: &Player) -> Result<Arc<Player>> {
        let player = self.opened(opening)?;
        let followed = player.output_settings().quality == alongside.output_settings().quality;

        assert!(
            followed,
            "a zone opened apart from the settings the first one holds"
        );
        Ok(player)
    }

    fn closed(&self, zone: &Zone) {
        self.closed.lock().push(zone.id);
    }
}

impl FakeZones {
    fn opened(&self, opening: &Opening) -> Result<Arc<Player>> {
        let (backend, graph) = FakeSink::new(self.sinks.clone());

        self.graphs.lock().insert(opening.id, graph);

        let config = EngineConfig {
            sink: opening.sink.clone(),
            volume: opening.volume,
            ..config()
        };
        Ok(Arc::new(Player::with_backend(config, move |_| {
            Ok(Box::new(backend))
        })?))
    }
}

#[test]
fn zones_added_at_once_from_several_threads_each_take_a_number_of_their_own() -> Result<()> {
    let opened = FakeZones::over(vec![sink(&[SampleRate::HZ_44100], &[SampleFormat::S24])]);
    let zones = opened.started()?;

    let added: Vec<ZoneId> = std::thread::scope(|scope| {
        let adding: Vec<_> = (0..6)
            .map(|_| scope.spawn(|| zones.add().map(|zone| zone.id)))
            .collect();
        adding
            .into_iter()
            .map(|adding| adding.join().expect("an add does not panic"))
            .collect::<Result<_>>()
    })?;
    let mut apart = added.clone();

    apart.sort();
    apart.dedup();

    assert_eq!(
        apart.len(),
        added.len(),
        "two adds took one number: {added:?}"
    );
    assert_eq!(zones.count(), 7);
    Ok(())
}

fn played_from(zones: &Zones, zone: ZoneId, path: &Path) -> Result<()> {
    zones.send(
        zone,
        Command::Load {
            items: vec![track(path, 1)],
            start_at: 0,
            autoplay: true,
        },
    )
}

#[test]
fn two_zones_play_apart_each_steered_alone_while_a_setting_reaches_both() -> Result<()> {
    let tree = Tree::new();
    let path = tree.write("kitchen.wav", &pcm(16, FRAMES * 20).file);
    let other_path = tree.write("study.wav", &pcm(16, FRAMES * 20).file);
    let opened = FakeZones::over(vec![sink(&[SampleRate::HZ_44100], &[SampleFormat::S16])]);
    let zones = opened.started()?;

    let study = zones.add()?;

    played_from(&zones, ZoneId::FIRST, &path)?;
    played_from(&zones, study.id, &other_path)?;

    let first = zones.first().player;

    wait_for(&first, playing, "the first zone to play");
    wait_for(&study.player, playing, "the second zone to play");

    zones.send(ZoneId::FIRST, Command::Pause)?;
    wait_for(&first, paused, "the first zone to pause");

    let half = Volume::new(0.5).expect("half way");

    zones.send(study.id, Command::SetVolume(half))?;
    zones.send(study.id, Command::SetQuality(Quality::LowLatency))?;
    wait_for(
        &first,
        |player| player.output_settings().quality == Quality::LowLatency,
        "the resampler chosen in one zone to reach the first",
    );
    wait_for(
        &study.player,
        |player| player.state().volume == half,
        "the second zone to take its own volume",
    );
    wait_for(
        &study.player,
        |player| player.output_settings().quality == Quality::LowLatency,
        "the resampler chosen in the second zone to reach it on its own thread",
    );

    assert_eq!(study.name.as_str(), "Zone 2");
    assert!(
        playing(&study.player),
        "pausing one zone stood the other down"
    );
    assert_eq!(
        first.state().volume,
        Volume::MAX,
        "one zone's volume moved another's"
    );
    assert_eq!(
        study.player.queue().first().map(|row| row.location.clone()),
        Some(MediaLocation::local(&other_path)),
        "the second zone did not keep a queue of its own"
    );
    assert!(opened.graph(ZoneId::FIRST).lock().opens >= 1);
    assert!(opened.graph(study.id).lock().opens >= 1);
    Ok(())
}

#[test]
fn a_device_another_zone_holds_bit_perfect_is_refused_and_a_mixed_one_is_shared() -> Result<()> {
    let tree = Tree::new();
    let path = tree.write("held.wav", &pcm(16, FRAMES * 40).file);
    let dac = sink(&[SampleRate::HZ_44100], &[SampleFormat::S16]);
    let speakers = arriving();

    let opened = FakeZones::over(vec![dac.clone(), speakers.clone()]);
    let zones = opened.started()?;
    let study = zones.add()?;
    let first = zones.first().player;

    played_from(&zones, ZoneId::FIRST, &path)?;
    wait_for(
        &first,
        |player| {
            player
                .state()
                .output
                .is_some_and(|output| output.mode == OutputMode::BitPerfect)
        },
        "the first zone to play its device bit-perfect",
    );

    let refused = zones.send(study.id, Command::SetSink(Some(dac.name.clone())));
    let refused_by_default = zones.send(study.id, Command::SetSink(None));
    let held = zones.holding(study.id);

    zones.send(ZoneId::FIRST, Command::SetSink(Some(speakers.name.clone())))?;
    wait_for(
        &first,
        |player| {
            player
                .state()
                .output
                .is_some_and(|output| output.sink == speakers.id)
        },
        "the first zone to move to a device it mixes into",
    );

    let shared = zones.send(study.id, Command::SetSink(Some(speakers.name.clone())));
    let freed = zones.send(ZoneId::FIRST, Command::SetSink(Some(speakers.name.clone())));

    assert!(
        matches!(refused, Err(EngineError::DeviceHeld { by }) if by == ZoneId::FIRST),
        "a device held bit-perfect was handed to a second zone: {refused:?}"
    );
    assert!(
        matches!(refused_by_default, Err(EngineError::DeviceHeld { .. })),
        "following the default led a second zone onto a held device: {refused_by_default:?}"
    );
    assert_eq!(
        held,
        vec![Held {
            sink: dac.id,
            by: ZoneId::FIRST
        }]
    );
    assert!(shared.is_ok(), "a mixed device was refused: {shared:?}");
    assert!(freed.is_ok());
    assert!(matches!(
        zones.remove(ZoneId::FIRST),
        Err(EngineError::FirstZoneStays)
    ));
    assert_eq!(zones.remove(study.id)?.id, study.id);
    assert_eq!(*opened.closed.lock(), vec![study.id]);
    assert_eq!(zones.count(), 1);
    Ok(())
}

fn kitchen() -> SinkInfo {
    SinkInfo {
        id: SinkId::new(3),
        name: NodeName::new("alsa_output.kitchen"),
        aliases: Vec::new(),
        description: "Kitchen speakers".to_owned(),
        is_default: false,
        ..sink(&[SampleRate::HZ_44100], &[SampleFormat::S16])
    }
}

fn samples_of(bytes: &[u8]) -> Vec<i16> {
    bytes
        .as_chunks::<2>()
        .0
        .iter()
        .map(|sample| i16::from_le_bytes(*sample))
        .collect()
}

fn heard_as_faded_out(played: &[u8], expected: &[u8]) -> bool {
    let Some(from) = played
        .iter()
        .zip(expected)
        .position(|(one, other)| one != other)
    else {
        return false;
    };
    let heard = samples_of(&played[from..]);
    let written = samples_of(&expected[from..played.len().min(expected.len())]);
    let no_louder = heard
        .iter()
        .zip(&written)
        .all(|(heard, written)| heard.unsigned_abs() <= written.unsigned_abs());
    let ramped = heard.iter().any(|sample| *sample != 0);
    let ends_silent = heard.iter().rev().take(16).all(|sample| *sample == 0);
    from > 0 && no_louder && ramped && ends_silent
}

fn locations(rows: &QueueRows) -> Vec<MediaLocation> {
    rows.iter().map(|row| row.location.clone()).collect()
}

#[test]
fn a_zone_hands_its_song_over_to_another_that_fades_in_where_it_was_heard_while_it_fades_out_and_stops()
-> Result<()> {
    let tree = Tree::new();
    let source = pcm(16, FRAMES * 20);

    let path = tree.write("handed.wav", &source.file);
    let after = tree.write("after.wav", &pcm(16, FRAMES).file);
    let elsewhere = kitchen();
    let opened = FakeZones::over(vec![
        sink(&[SampleRate::HZ_44100], &[SampleFormat::S16]),
        elsewhere.clone(),
    ]);
    let zones = opened.started()?;
    let study = zones.add()?;
    let first = zones.first().player;
    let outgoing = opened.graph(ZoneId::FIRST);

    let incoming = opened.graph(study.id);
    let stride = frame_bytes(SampleFormat::S16);
    let block = SHORT_PULL_FRAMES * stride;

    zones.send(study.id, Command::SetSink(Some(elsewhere.name.clone())))?;
    zones.send(
        ZoneId::FIRST,
        Command::Load {
            items: vec![track(&path, 1), track(&after, 2)],
            start_at: 0,
            autoplay: true,
        },
    )?;
    wait_for(&first, playing, "the first zone to play");
    play_until(
        &first,
        &outgoing,
        block,
        |player, _| {
            player
                .state()
                .current
                .is_some_and(|track| track.position >= Frames(FRAMES as u64))
        },
        "the first zone to be heard a while",
    );

    let queued = locations(&first.queue());
    let heard_at = first.state().current.map(|track| track.position);
    let closed_before = outgoing.lock().closes;

    let handover = zones.hand_over(ZoneId::FIRST, study.id)?;
    let (at, row, sounding) = (handover.at(), handover.row(), handover.sounding());

    play_paced_until(
        &first,
        &outgoing,
        BLOCK_FRAMES * stride,
        A_DEVICE_PULLS_AT_REAL_TIME,
        |player, graph| {
            player.state().playback == PlaybackState::Stopped && graph.closes > closed_before
        },
        "the first zone to fade out and stop",
    );
    handover.wait()?;
    wait_for(
        &first,
        |player| player.queue().is_empty(),
        "the first zone's queue to move away",
    );
    play_until(
        &study.player,
        &incoming,
        block,
        |_, graph| graph.played.len() >= block * 40,
        "the second zone to be heard",
    );

    let played = incoming.lock().played.clone();
    let expected = &source.stream[at.get() as usize * stride..];
    let opening = Frames::from_duration(FADED_OVER, SampleRate::HZ_44100).get() as usize * stride;

    assert!(sounding);
    assert_eq!(row, 0);
    assert!(
        heard_at.is_some_and(|heard| at >= heard),
        "the second zone opened at {at:?}, before {heard_at:?} the first had been heard at"
    );
    assert!(
        heard_as_faded_in(&played, expected),
        "the second zone was not heard fading in from where the first stood"
    );
    assert_ne!(
        played.get(..opening),
        expected.get(..opening),
        "the second zone came in at full level rather than fading in"
    );
    assert!(
        heard_as_faded_out(&outgoing.lock().played, &source.stream),
        "the first zone was cut rather than faded out"
    );
    assert_eq!(
        locations(&study.player.queue()),
        queued,
        "the queue did not move with the song"
    );
    assert_eq!(study.player.state().queue_position, Some(0));
    assert!(playing(&study.player));
    assert_eq!(
        study.player.state().output.map(|output| output.sink),
        Some(elsewhere.id),
        "the second zone did not play on its own device"
    );
    assert_eq!(first.state().playback, PlaybackState::Stopped);
    Ok(())
}

#[test]
fn a_handover_the_other_zone_never_sounds_puts_its_own_queue_back_and_leaves_the_first_playing()
-> Result<()> {
    let tree = Tree::new();
    let handed = tree.write("handed.wav", &pcm(16, FRAMES * 20).file);
    let own = tree.write("own.wav", &pcm(16, FRAMES * 20).file);
    let device = sink(&[SampleRate::HZ_44100], &[SampleFormat::S16]);
    let opened = FakeZones::over(vec![device.clone()]);
    let zones = opened.started()?;
    let study = zones.add()?;
    let first = zones.first().player;

    let incoming = opened.graph(study.id);
    let block = SHORT_PULL_FRAMES * frame_bytes(SampleFormat::S16);

    played_from(&zones, study.id, &own)?;
    play_until(
        &study.player,
        &incoming,
        block,
        |player, _| {
            player
                .state()
                .current
                .is_some_and(|track| track.position >= Frames(FRAMES as u64))
        },
        "the second zone to be heard a while",
    );
    stand_still(&study.player);

    let stood_at = study.player.state().current.map(|track| track.position);

    change_the_graph(&incoming, SinkChange::Removed(device.id), Vec::clear);
    wait_for(
        &study.player,
        |player| player.sinks().is_empty(),
        "the second zone to see its device gone",
    );
    played_from(&zones, ZoneId::FIRST, &handed)?;
    wait_for(&first, playing, "the first zone to play");

    let landed = zones.hand_over(ZoneId::FIRST, study.id)?.wait();

    wait_for(
        &study.player,
        |player| {
            locations(&player.queue()) == vec![MediaLocation::local(&own)]
                && player.state().current.map(|track| track.position) == stood_at
        },
        "the second zone's own queue to come back where it stood",
    );

    assert!(
        landed.is_err(),
        "a handover nothing heard was told as landed"
    );
    assert!(
        playing(&first),
        "the first zone stopped though nothing took over"
    );
    assert_eq!(
        locations(&first.queue()),
        vec![MediaLocation::local(&handed)]
    );
    assert!(
        !playing(&study.player),
        "the second zone played its own queue back"
    );
    Ok(())
}

const QUANTUM_FRAMES: usize = 256;
const S24_STRIDE: usize = 8;
const ALIGNED_WITHIN_FRAMES: i64 = 2;
const MEASURED_PAST_THE_FADE: usize = 64;
const REFERENCE_BEFORE: Duration = Duration::from_millis(30);
const CALLBACKS_LATE_BY_MICROS: [u64; 7] = [0, 2_600, 700, 3_300, 1_500, 400, 2_100];

struct Device {
    graph: Arc<Mutex<Graph>>,
}

impl Device {
    fn pull(&self, due: Moment) {
        self.graph
            .lock()
            .pull_heard(QUANTUM_FRAMES * S24_STRIDE, due);
    }

    fn played(&self) -> Vec<u8> {
        self.graph.lock().played.clone()
    }

    fn heard(&self) -> Vec<(usize, Moment)> {
        self.graph.lock().heard.clone()
    }
}

struct Clocked {
    start: Moment,
    ticks: u64,
}

impl Clocked {
    fn new() -> Self {
        Self {
            start: Moment::now(),
            ticks: 0,
        }
    }

    fn lateness_of(&self, device: usize) -> Duration {
        let turn = (self.ticks as usize + 3 * device) % CALLBACKS_LATE_BY_MICROS.len();
        Duration::from_micros(CALLBACKS_LATE_BY_MICROS[turn])
    }

    fn run_until(&mut self, devices: &[&Device], mut done: impl FnMut() -> bool, what: &str) {
        let deadline = Instant::now() + PATIENCE;

        while Instant::now() < deadline {
            let due = self.start.after_frames(
                (self.ticks * QUANTUM_FRAMES as u64) as f64,
                SampleRate::HZ_44100,
            );
            let mut late: Vec<(Duration, &Device)> = devices
                .iter()
                .enumerate()
                .map(|(index, device)| (self.lateness_of(index), *device))
                .collect();

            late.sort_by_key(|(lateness, _)| *lateness);

            for (lateness, device) in late {
                let called = due.after(lateness);

                while Moment::now() < called {
                    thread::sleep(Duration::from_micros(100));
                }

                device.pull(due);
            }

            self.ticks += 1;

            if done() {
                return;
            }
        }

        panic!("timed out waiting for {what}");
    }
}

fn track_frame_in(played: &[u8], frame: usize) -> Option<i64> {
    let at = frame * S24_STRIDE;
    let left = i32::from_le_bytes(played.get(at..at + 4)?.try_into().ok()?);
    let right = i32::from_le_bytes(played.get(at + 4..at + 8)?.try_into().ok()?);
    (right == left + 1).then_some((i64::from(left) + (1 << 23) - 1) / 2)
}

fn moment_of(heard: &[(usize, Moment)], frame: usize) -> Moment {
    let (offset, at) = heard
        .iter()
        .rev()
        .find(|(offset, _)| offset / S24_STRIDE <= frame)
        .copied()
        .expect("a frame the device pulled");
    at.after_frames((frame - offset / S24_STRIDE) as f64, SampleRate::HZ_44100)
}

fn frame_at(heard: &[(usize, Moment)], moment: Moment) -> usize {
    let (offset, at) = heard
        .iter()
        .rev()
        .find(|(_, at)| *at <= moment)
        .copied()
        .expect("a moment the device was pulled at");
    offset / S24_STRIDE + moment.frames_since(at, SampleRate::HZ_44100).round() as usize
}

#[test]
fn a_zone_handed_the_song_lands_its_first_frame_on_the_frame_the_other_is_heard_at() -> Result<()> {
    let tree = Tree::new();
    let path = tree.write("handed.wav", &pcm(24, RATE as usize * 3).file);
    let at_home = sink(&[SampleRate::HZ_44100], &[SampleFormat::S24]);
    let elsewhere = SinkInfo {
        id: SinkId::new(3),
        name: NodeName::new("alsa_output.kitchen"),
        aliases: Vec::new(),
        description: "Kitchen speakers".to_owned(),
        is_default: false,
        ..sink(&[SampleRate::HZ_44100], &[SampleFormat::S24])
    };

    let opened = FakeZones::over(vec![at_home, elsewhere.clone()]);
    let zones = opened.started()?;
    let study = zones.add()?;
    let first = zones.first().player;
    let outgoing = Device {
        graph: opened.graph(ZoneId::FIRST),
    };

    let incoming = Device {
        graph: opened.graph(study.id),
    };
    let mut clocked = Clocked::new();

    zones.send(study.id, Command::SetSink(Some(elsewhere.name.clone())))?;
    played_from(&zones, ZoneId::FIRST, &path)?;
    clocked.run_until(
        &[&outgoing, &incoming],
        || {
            first
                .state()
                .current
                .is_some_and(|track| track.position >= Frames(u64::from(RATE) / 2))
        },
        "the first zone to be heard a while",
    );

    let handover = zones.hand_over(ZoneId::FIRST, study.id)?;
    let asked_at = handover.at();

    clocked.run_until(
        &[&outgoing, &incoming],
        || {
            first.state().playback == PlaybackState::Stopped
                && matches!(study.player.stepping(), Stepping::Joined(_))
                && incoming.played().len() >= RATE as usize / 2 * S24_STRIDE
        },
        "the second zone to step in and the first to stop",
    );
    handover.wait()?;

    let played_in = incoming.played();
    let played_out = outgoing.played();
    let (heard_in, heard_out) = (incoming.heard(), outgoing.heard());
    let whole = (0..played_in.len() / S24_STRIDE)
        .find(|frame| {
            let here = track_frame_in(&played_in, *frame);
            here.is_some() && track_frame_in(&played_in, frame + 1) == here.map(|at| at + 1)
        })
        .expect("the second zone was heard whole");
    let measured = whole + MEASURED_PAST_THE_FADE;

    let moment = moment_of(&heard_in, measured);
    let reference = frame_at(
        &heard_out,
        Moment::from_nanos(moment.nanos() - REFERENCE_BEFORE.as_nanos() as u64),
    );
    let referenced = track_frame_in(&played_out, reference)
        .expect("the first zone was whole before the handover");

    let first_heard = referenced as f64
        + moment.frames_since(moment_of(&heard_out, reference), SampleRate::HZ_44100);
    let second_heard =
        track_frame_in(&played_in, measured).expect("the second zone was whole past its fade");

    let apart = second_heard - first_heard.round() as i64;

    assert!(
        apart.abs() <= ALIGNED_WITHIN_FRAMES,
        "the second zone was heard {apart} frames from the first at the same moment"
    );
    assert!(
        first_heard.round() as i64 > asked_at.get() as i64,
        "the second zone came in where the first was asked from rather than where it was heard"
    );
    assert!(playing(&study.player));
    Ok(())
}

fn nudged_towards(frames_ahead: i64) -> Result<(i64, bool)> {
    let tree = Tree::new();
    let path = tree.write("nudged.wav", &pcm(24, RATE as usize * 8).file);
    let opened = FakeZones::over(vec![sink(&[SampleRate::HZ_44100], &[SampleFormat::S24])]);
    let zones = opened.started()?;
    let first = zones.first().player;
    let device = Device {
        graph: opened.graph(ZoneId::FIRST),
    };
    let mut clocked = Clocked::new();

    played_from(&zones, ZoneId::FIRST, &path)?;
    clocked.run_until(
        &[&device],
        || {
            first
                .state()
                .current
                .is_some_and(|track| track.position >= Frames(u64::from(RATE)))
                && first.heard_at().is_some()
        },
        "the zone to be heard a while",
    );

    let mut measured = nudged_once(&first, &device, &mut clocked, frames_ahead)?;

    for _ in 1..NUDGES_TRIED_WHILE_THE_RING_RUNS_DRY {
        if !measured.ran_dry {
            break;
        }

        measured = nudged_once(&first, &device, &mut clocked, frames_ahead)?;
    }

    Ok((measured.apart, playing(&first)))
}

const NUDGES_TRIED_WHILE_THE_RING_RUNS_DRY: usize = 3;

struct Nudged {
    apart: i64,
    ran_dry: bool,
}

fn underruns(player: &Player) -> u64 {
    player
        .state()
        .output
        .as_ref()
        .map_or(0, |output| output.underruns)
}

fn nudged_once(
    first: &Player,
    device: &Device,
    clocked: &mut Clocked,
    frames_ahead: i64,
) -> Result<Nudged> {
    let heard = first.heard_at().expect("the zone is heard");
    let underruns_before = underruns(first);
    let afar = HeardClock::default();

    afar.tell(Some(HeardAt {
        frame: Frames(heard.frame.get().saturating_add_signed(frames_ahead)),
        ..heard
    }));

    first
        .request(Command::Nudge(afar.clone()))?
        .wait_for(PATIENCE)?;
    clocked.run_until(
        &[device],
        || matches!(first.stepping(), Stepping::Joined(_)),
        "the zone to step back in",
    );

    let joined_at = match first.stepping() {
        Stepping::Joined(moment) => moment,
        _ => Moment::now(),
    };

    clocked.run_until(
        &[device],
        || {
            first
                .heard_at()
                .is_some_and(|own| own.at.nanos() > joined_at.nanos() + 100_000_000)
        },
        "the zone to be heard past the step",
    );

    let own = first.heard_at().expect("the zone is heard again");
    let wanted = afar.read().expect("told").frame_at(own.at);

    Ok(Nudged {
        apart: own.frame.get() as i64 - wanted.round() as i64,
        ran_dry: underruns(first) > underruns_before,
    })
}

#[test]
fn a_zone_behind_a_clock_told_from_afar_skips_to_it_with_a_fade_and_carries_on() -> Result<()> {
    let (apart, still_playing) = nudged_towards(i64::from(RATE) / 5)?;

    assert!(
        apart.abs() <= ALIGNED_WITHIN_FRAMES,
        "the zone came back {apart} frames from the clock"
    );
    assert!(still_playing);
    Ok(())
}

#[test]
fn a_zone_ahead_of_a_clock_told_from_afar_waits_for_it_and_carries_on() -> Result<()> {
    let (apart, still_playing) = nudged_towards(-i64::from(RATE) / 10)?;

    assert!(
        apart.abs() <= ALIGNED_WITHIN_FRAMES,
        "the zone came back {apart} frames from the clock"
    );
    assert!(still_playing);
    Ok(())
}

#[test]
fn a_seat_takes_up_a_song_part_way_through_in_step_with_the_clock_and_puts_the_queue_back()
-> Result<()> {
    let tree = Tree::new();
    let own = tree.write("own.wav", &pcm(24, RATE as usize * 6).file);
    let told = tree.write("told.wav", &pcm(24, RATE as usize * 10).file);
    let opened = FakeZones::over(vec![sink(&[SampleRate::HZ_44100], &[SampleFormat::S24])]);
    let zones = opened.started()?;
    let first = zones.first().player;
    let device = Device {
        graph: opened.graph(ZoneId::FIRST),
    };
    let mut clocked = Clocked::new();

    played_from(&zones, ZoneId::FIRST, &own)?;
    clocked.run_until(
        &[&device],
        || first.heard_at().is_some(),
        "the listener's own queue to be heard",
    );

    let queue_before = first.queue().len();
    let seat = Seat::on(Arc::clone(&first));
    let row = Resumable {
        location: MediaLocation::local(told),
        span: None,
        held: None,
    };

    assert_eq!(
        seat.take_up(
            std::slice::from_ref(&row),
            Duration::from_secs(2),
            Moment::now(),
            true,
        )?,
        TakenUp::InStep
    );
    assert!(seat.is_taking_part());

    let anchor = HeardAt {
        row: Seat::stamp_of(&row),
        frame: Frames(2 * u64::from(RATE)),
        at: Moment::now(),
        rate: SampleRate::HZ_44100,
        speed: Speed::NORMAL,
    };

    clocked.run_until(
        &[&device],
        || {
            first.heard_at().is_some_and(|heard| {
                heard.row == anchor.row && heard.frame.get() > 3 * u64::from(RATE)
            })
        },
        "the told song to be heard part way through",
    );

    let heard = first.heard_at().expect("the seat is heard");
    let apart = (heard.frame.get() as f64 - anchor.frame_at(heard.at)).abs();

    assert!(
        apart < f64::from(RATE) / 4.0,
        "the seat came in {apart} frames from where it was told"
    );
    assert_eq!(seat.heard().sounding, Sounding::Playing);
    assert_eq!(seat.heard().row, Some(anchor.row));

    seat.put_back()?;
    wait_for(
        &first,
        |player| player.queue().len() == queue_before && player.state().queue_stamp != anchor.row,
        "the listener's own queue to come back",
    );

    assert!(!seat.is_taking_part());
    Ok(())
}

#[test]
fn a_seat_taken_up_over_an_empty_queue_leaves_it_empty_with_its_shuffle_as_it_was() -> Result<()> {
    let tree = Tree::new();
    let told = tree.write("told.wav", &pcm(24, RATE as usize * 10).file);
    let opened = FakeZones::over(vec![sink(&[SampleRate::HZ_44100], &[SampleFormat::S24])]);
    let zones = opened.started()?;
    let first = zones.first().player;

    first.request(Command::SetShuffle(true))?.wait()?;

    let seat = Seat::on(Arc::clone(&first));
    let row = Resumable {
        location: MediaLocation::local(told),
        span: None,
        held: None,
    };

    assert_eq!(
        seat.take_up(
            std::slice::from_ref(&row),
            Duration::ZERO,
            Moment::now(),
            false
        )?,
        TakenUp::InStep
    );
    assert!(!first.state().shuffle);
    assert_eq!(first.queue().len(), 1);

    seat.put_back()?;
    wait_for(
        &first,
        |player| player.queue().is_empty() && player.state().shuffle,
        "the empty queue and shuffle to come back",
    );

    assert!(first.state().current.is_none());
    Ok(())
}

#[test]
fn a_seat_tells_the_rows_moved_under_it_and_puts_back_its_own_queue_where_the_files_went()
-> Result<()> {
    let tree = Tree::new();
    let own = tree.write("own.wav", &pcm(16, RATE as usize * 6).file);
    let told = tree.write("told.wav", &pcm(16, RATE as usize * 6).file);
    let opened = FakeZones::over(vec![sink(&[SampleRate::HZ_44100], &[SampleFormat::S16])]);
    let zones = opened.started()?;
    let first = zones.first().player;
    let seat = Seat::on(Arc::clone(&first));
    let row = Resumable {
        location: MediaLocation::local(told.clone()),
        span: None,
        held: None,
    };

    let told_filed = Resumable {
        location: MediaLocation::local(tree.root.join("filed-told.wav")),
        ..row.clone()
    };
    let own_filed = MediaLocation::local(tree.root.join("filed-own.wav"));

    played_from(&zones, ZoneId::FIRST, &own)?;
    wait_for(
        &first,
        |player| player.queue().len() == 1,
        "the listener's own queue",
    );
    seat.take_up(
        std::slice::from_ref(&row),
        Duration::ZERO,
        Moment::now(),
        false,
    )?;
    first
        .request(Command::Relocate(vec![
            (MediaLocation::local(own), own_filed.clone()),
            (row.location.clone(), told_filed.location.clone()),
        ]))?
        .wait()?;

    let seen = seat.moves_seen();
    let taken = seat.take_the_moves();

    assert_eq!(
        taken,
        vec![(Seat::stamp_of(&row), Seat::stamp_of(&told_filed))]
    );
    assert_eq!(seen, taken);
    assert!(seat.take_the_moves().is_empty());

    seat.put_back()?;
    wait_for(
        &first,
        |player| {
            player
                .queue()
                .iter()
                .map(|item| item.location.clone())
                .eq([own_filed.clone()])
        },
        "the listener's own queue to come back where its file went",
    );
    Ok(())
}

#[test]
fn a_seat_taking_up_rows_whose_first_will_not_start_says_they_stand_in_the_queue() -> Result<()> {
    let tree = Tree::new();
    let long = pcm(16, RATE as usize * 10).file;

    let [a, b] = ["a", "b"].map(|name| tree.write(&format!("{name}.wav"), &long));
    let broken = tree.write("broken.wav", b"not a song at all");
    let opened = FakeZones::over(vec![sink(&[SampleRate::HZ_44100], &[SampleFormat::S16])]);
    let zones = opened.started()?;
    let first = zones.first().player;
    let seat = Seat::on(Arc::clone(&first));

    let [row_a, row_b, row_broken] = [&a, &b, &broken].map(|path| kept(path));

    assert_eq!(
        seat.take_up(
            &[row_a, row_b.clone()],
            Duration::from_secs(1),
            Moment::now(),
            false,
        )?,
        TakenUp::InStep
    );

    let taken = seat.take_up(
        &[row_broken, row_b],
        Duration::from_secs(3),
        Moment::now(),
        false,
    )?;

    assert_eq!(taken, TakenUp::Queued);
    assert_eq!(
        locations(&first.queue()),
        vec![MediaLocation::local(&broken), MediaLocation::local(&b)],
        "the rows taken up stand in the queue whatever the answer"
    );
    assert!(first.state().current.is_none());
    assert_eq!(
        seat.take_up(&[], Duration::ZERO, Moment::now(), false)?,
        TakenUp::Untouched
    );
    assert_eq!(locations(&first.queue()).len(), 2);
    Ok(())
}

#[test]
fn a_seat_keeps_the_queue_behind_the_song_heard_changing_only_what_differs_and_not_near_its_end()
-> Result<()> {
    let tree = Tree::new();
    let long = pcm(16, RATE as usize * 10).file;

    let [a, b, c, d] = ["a", "b", "c", "d"].map(|name| tree.write(&format!("{name}.wav"), &long));
    let opened = FakeZones::over(vec![sink(&[SampleRate::HZ_44100], &[SampleFormat::S16])]);
    let zones = opened.started()?;
    let first = zones.first().player;
    let seat = Seat::on(Arc::clone(&first));

    let [row_a, row_b, row_c, row_d] = [&a, &b, &c, &d].map(|path| kept(path));
    let queue = |player: &Player| locations(&player.queue());
    let here = |paths: &[&PathBuf]| -> Vec<MediaLocation> {
        paths
            .iter()
            .map(|path| MediaLocation::local(*path))
            .collect()
    };

    assert_eq!(
        seat.take_up(
            &[row_a.clone(), row_b.clone(), row_c.clone()],
            Duration::from_secs(1),
            Moment::now(),
            false,
        )?,
        TakenUp::InStep
    );

    let id_of_b = first.queue().iter().nth(1).map(|row| row.id);

    assert!(seat.keep_ahead(&[row_b.clone(), row_c.clone(), row_d.clone()])?);

    wait_for(
        &first,
        |player| queue(player) == here(&[&a, &b, &c, &d]),
        "the song added behind to be queued",
    );

    assert_eq!(
        first.queue().iter().nth(1).map(|row| row.id),
        id_of_b,
        "a row that already stood was neither taken out nor queued again"
    );

    assert!(seat.keep_ahead(&[row_d.clone(), row_c.clone()])?);

    wait_for(
        &first,
        |player| queue(player) == here(&[&a, &d, &c]),
        "the queue behind the song to follow the host's order",
    );

    assert_eq!(first.state().queue_position, Some(0));

    assert!(seat.keep_ahead(&[])?);

    wait_for(
        &first,
        |player| queue(player) == here(&[&a]),
        "everything behind the song to be taken out",
    );

    let near_its_end = Resumable {
        location: MediaLocation::local(&b),
        span: None,
        held: None,
    };

    assert_eq!(
        seat.take_up(
            std::slice::from_ref(&near_its_end),
            Duration::from_secs(9),
            Moment::now(),
            false,
        )?,
        TakenUp::InStep
    );
    assert!(
        !seat.keep_ahead(&[row_c, row_d])?,
        "a song a moment from its end is not edited behind"
    );
    assert_eq!(queue(&first), here(&[&b]));
    Ok(())
}

#[test]
fn a_seat_that_read_the_queue_before_another_edit_changes_nothing_and_keeps_it_on_the_next_look()
-> Result<()> {
    let tree = Tree::new();
    let long = pcm(16, RATE as usize * 10).file;

    let [a, b, c, d] = ["a", "b", "c", "d"].map(|name| tree.write(&format!("{name}.wav"), &long));
    let opened = FakeZones::over(vec![sink(&[SampleRate::HZ_44100], &[SampleFormat::S16])]);
    let zones = opened.started()?;
    let first = zones.first().player;
    let seat = Seat::on(Arc::clone(&first));

    let [row_a, row_b, row_c, row_d] = [&a, &b, &c, &d].map(|path| kept(path));
    let queue = |player: &Player| locations(&player.queue());
    let here = |paths: &[&PathBuf]| -> Vec<MediaLocation> {
        paths
            .iter()
            .map(|path| MediaLocation::local(*path))
            .collect()
    };

    assert_eq!(
        seat.take_up(
            &[row_a, row_b.clone(), row_c],
            Duration::from_secs(1),
            Moment::now(),
            false,
        )?,
        TakenUp::InStep
    );

    let (queued, state) = seat.settled_view().expect("a settled view");

    first
        .request(Command::Remove(Span::one(1)))?
        .wait()
        .expect("removed");

    let after_the_other_edit = queue(&first);

    assert!(!seat.keep_ahead_seen(&queued, &state, &[row_b.clone(), row_d.clone()])?);
    assert_eq!(queue(&first), after_the_other_edit);
    assert_eq!(queue(&first), here(&[&a, &c]));

    assert!(seat.keep_ahead(&[row_b, row_d])?);

    wait_for(
        &first,
        |player| queue(player) == here(&[&a, &b, &d]),
        "the queue behind the song to follow the host's order from a fresh look",
    );
    Ok(())
}

#[test]
fn a_paused_zone_hands_over_paused_where_it_stood_and_a_handover_is_refused_where_it_cannot_land()
-> Result<()> {
    let tree = Tree::new();
    let path = tree.write("held.wav", &pcm(16, FRAMES * 20).file);
    let opened = FakeZones::over(vec![sink(&[SampleRate::HZ_44100], &[SampleFormat::S16])]);
    let zones = opened.started()?;
    let study = zones.add()?;
    let third = zones.add()?;
    let first = zones.first().player;
    let outgoing = opened.graph(ZoneId::FIRST);
    let block = SHORT_PULL_FRAMES * frame_bytes(SampleFormat::S16);

    played_from(&zones, ZoneId::FIRST, &path)?;
    wait_for(
        &first,
        |player| {
            player
                .state()
                .output
                .is_some_and(|output| output.mode == OutputMode::BitPerfect)
        },
        "the first zone to play its device bit-perfect",
    );
    play_until(
        &first,
        &outgoing,
        block,
        |player, _| {
            player
                .state()
                .current
                .is_some_and(|track| track.position >= Frames(FRAMES as u64))
        },
        "the first zone to be heard a while",
    );

    let held = zones.hand_over(ZoneId::FIRST, study.id).err();
    let itself = zones.hand_over(ZoneId::FIRST, ZoneId::FIRST).err();
    let empty = zones.hand_over(study.id, third.id).err();

    stand_still(&first);

    let stood_at = first.state().current.map(|track| track.position);
    let handover = zones.hand_over(ZoneId::FIRST, study.id)?;
    let sounding = handover.sounding();
    let at = handover.at();

    handover.wait()?;
    wait_for(
        &study.player,
        |player| {
            player
                .state()
                .current
                .is_some_and(|track| track.position == at)
        },
        "the second zone to stand where the first stood",
    );
    wait_for(
        &first,
        |player| player.queue().is_empty(),
        "the first zone's queue to move away",
    );

    assert!(
        matches!(held, Some(EngineError::DeviceHeld { by }) if by == ZoneId::FIRST),
        "a zone was handed a device the outgoing one holds bit-perfect: {held:?}"
    );
    assert!(matches!(
        itself,
        Some(EngineError::HandedToItself { zone }) if zone == ZoneId::FIRST
    ));
    assert!(matches!(
        empty,
        Some(EngineError::NothingToHandOver { zone }) if zone == study.id
    ));
    assert!(!sounding);
    assert_eq!(Some(at), stood_at);
    assert!(
        !playing(&study.player),
        "a paused song began playing as it moved"
    );
    assert_eq!(
        locations(&study.player.queue()),
        vec![MediaLocation::local(&path)]
    );
    Ok(())
}

#[test]
fn what_a_starved_graph_went_without_is_published_in_frames() -> Result<()> {
    const A_SECOND: usize = RATE as usize;

    let tree = Tree::new();
    let path = tree.write("long.wav", &steady(1_000, 10 * A_SECOND));

    let (player, graph) = player(vec![sink(&[SampleRate::HZ_44100], &[SampleFormat::S16])])?;

    player.send(Command::Load {
        items: vec![track(&path, 1)],
        start_at: 0,
        autoplay: true,
    })?;
    wait_for(&player, playing, "the stream to open");

    assert_eq!(
        player.state().output.map(|output| output.went_without),
        Some(Frames::ZERO)
    );

    let stride = frame_bytes(SampleFormat::S16);
    let taken = graph.lock().pull(A_SECOND * stride) / stride;

    assert!(taken < A_SECOND, "a ring as deep as a second was asked for");

    wait_for(
        &player,
        |player| {
            player
                .state()
                .output
                .is_some_and(|output| output.underruns > 0)
        },
        "the starve to be counted",
    );

    let output = player.state().output.expect("an open output");

    assert_eq!(
        output.went_without,
        Frames((A_SECOND - taken) as u64),
        "what the graph went without is not what it asked for less what it was handed"
    );
    Ok(())
}

#[test]
fn the_word_the_graph_settled_on_is_published_once_it_says() -> Result<()> {
    let tree = Tree::new();
    let path = tree.write("deep.wav", &pcm(24, FRAMES).file);
    let (player, graph) = player(vec![sink(&[SampleRate::HZ_44100], &[SampleFormat::S24])])?;

    player.send(Command::Load {
        items: vec![track(&path, 1)],
        start_at: 0,
        autoplay: true,
    })?;
    wait_for(&player, playing, "the stream to open");

    assert_eq!(player.state().output.and_then(|output| output.words), None);

    let spec = {
        let graph = graph.lock();
        let spec = graph.requests[0].spec;

        graph
            .events
            .as_ref()
            .expect("an open stream")
            .send(StreamEvent::FormatChanged {
                spec,
                words: Words::Packed,
            })
            .expect("the engine hears the stream");
        spec
    };

    wait_for(
        &player,
        |player| player.state().output.and_then(|output| output.words) == Some(Words::Packed),
        "the settled word to be published",
    );

    assert_eq!(
        player.state().output.map(|output| output.negotiated),
        Some(spec),
        "the word moved the spec it was settled under"
    );
    Ok(())
}

const REBUILDS_ALLOWED: usize = 3;

fn the_other_word_of_the_two(format: SampleFormat) -> SampleFormat {
    match format {
        SampleFormat::S24 => SampleFormat::S16,
        _ => SampleFormat::S24,
    }
}

fn answer_with_the_other_format(graph: &Arc<Mutex<Graph>>) {
    let graph = graph.lock();
    let asked = graph.requests.last().expect("an open stream").spec;
    let answered = StreamSpec::new(
        asked.rate,
        asked.channels,
        the_other_word_of_the_two(asked.format),
    );

    graph
        .events
        .as_ref()
        .expect("an open stream")
        .send(StreamEvent::FormatChanged {
            spec: answered,
            words: Words::Packed,
        })
        .expect("the engine hears the stream");
}

fn two_formats_over_a_deep_track() -> Result<(Player, Arc<Mutex<Graph>>, Tree)> {
    two_formats_over_a_deep_track_reshaped(Reshaping::Refused)
}

fn two_formats_over_a_deep_track_reshaped(
    reshaping: Reshaping,
) -> Result<(Player, Arc<Mutex<Graph>>, Tree)> {
    let tree = Tree::new();
    let path = tree.write("deep.wav", &pcm(24, FRAMES).file);
    let (player, graph) = reshaping_player(
        vec![sink(
            &[SampleRate::HZ_44100],
            &[SampleFormat::S16, SampleFormat::S24],
        )],
        reshaping,
    )?;

    player.send(Command::Load {
        items: vec![track(&path, 1)],
        start_at: 0,
        autoplay: true,
    })?;
    wait_for(&player, playing, "the stream to open");
    Ok((player, graph, tree))
}

#[test]
fn a_graph_answering_another_format_has_the_stream_rebuilt_around_it() -> Result<()> {
    let (player, graph, _tree) = two_formats_over_a_deep_track()?;
    let asked = graph.lock().requests[0].spec;

    answer_with_the_other_format(&graph);
    wait_for(
        &player,
        |_| graph.lock().opens == 2,
        "the stream to be rebuilt around the format the graph chose",
    );

    let graph = graph.lock();

    assert_eq!(
        graph.requests[1].spec.format,
        the_other_word_of_the_two(asked.format)
    );
    assert!(
        !player
            .events()
            .try_iter()
            .any(|event| matches!(event, Event::Failed { .. })),
        "a graph's answer was billed to the row"
    );
    Ok(())
}

#[test]
fn a_graph_answering_another_format_has_the_stream_it_holds_reshaped_rather_than_reopened()
-> Result<()> {
    let (player, graph, _tree) = two_formats_over_a_deep_track_reshaped(Reshaping::Settled)?;
    let asked = graph.lock().requests[0].spec;

    answer_with_the_other_format(&graph);
    wait_for(
        &player,
        |_| graph.lock().reshapes == 1,
        "the stream to be reshaped around the format the graph chose",
    );
    wait_for(&player, playing, "the reshaped stream to play on");

    let graph = graph.lock();

    assert_eq!(
        graph.opens, 1,
        "a renegotiation reopened a stream that could be reshaped"
    );
    assert_eq!(graph.closes, 0, "a reshaped stream was closed");
    assert_eq!(
        graph.requests[1].spec.format,
        the_other_word_of_the_two(asked.format)
    );
    assert!(
        !player
            .events()
            .try_iter()
            .any(|event| matches!(event, Event::Failed { .. })),
        "a reshape was billed to the row"
    );
    Ok(())
}

#[test]
fn a_format_the_graph_settled_while_its_stream_was_kept_is_followed_once_the_stream_is_reshaped_alike()
-> Result<()> {
    let (player, graph, _tree) = two_formats_over_a_deep_track_reshaped(Reshaping::Settled)?;
    let asked = graph.lock().requests[0].spec;
    let deeper = Duration::from_millis(250);
    let block = BLOCK_FRAMES * frame_bytes(asked.format);

    play_until(
        &player,
        &graph,
        block,
        |_, graph| graph.played.len() >= 4 * block,
        "the first blocks to play",
    );
    player.send(Command::SetBuffer(deeper))?;
    wait_for(
        &player,
        |player| player.output_settings().buffer == deeper,
        "the deeper buffer to retire the output",
    );
    answer_with_the_other_format(&graph);
    play_until(
        &player,
        &graph,
        block,
        |_, graph| graph.reshapes == 2,
        "the stream reshaped alike to be reshaped again around the format the graph settled",
    );

    let graph = graph.lock();

    assert_eq!(graph.reshapes, 2);
    assert_eq!(graph.requests[1].spec, asked, "the buffer moved the format");
    assert_eq!(
        graph.requests[2].spec.format,
        the_other_word_of_the_two(asked.format)
    );
    assert_eq!(
        graph.opens, 1,
        "a stream that could be reshaped was reopened"
    );
    Ok(())
}

#[test]
fn a_reshaped_stream_whose_format_the_graph_never_settles_is_reopened() -> Result<()> {
    let (player, graph, _tree) = two_formats_over_a_deep_track_reshaped(Reshaping::NeverSettled)?;

    answer_with_the_other_format(&graph);
    wait_for(
        &player,
        |_| graph.lock().reshapes == 1,
        "the stream to be reshaped",
    );
    wait_for(
        &player,
        |_| graph.lock().opens == 2,
        "the stream to be reopened once the reshaped format went unanswered",
    );

    let graph = graph.lock();

    assert_eq!(
        graph.reshapes, 1,
        "the unanswered stream was reshaped again"
    );
    assert_eq!(graph.closes, 1, "the unanswered stream was not closed");
    Ok(())
}

#[test]
fn a_graph_that_will_not_settle_on_a_format_fails_the_row_once_the_rebuilds_are_spent() -> Result<()>
{
    let (player, graph, _tree) = two_formats_over_a_deep_track()?;

    for rebuilt in 1..=REBUILDS_ALLOWED {
        answer_with_the_other_format(&graph);
        wait_for(
            &player,
            |_| graph.lock().opens == rebuilt + 1,
            "the stream to be rebuilt again",
        );
    }

    assert!(
        !player
            .events()
            .try_iter()
            .any(|event| matches!(event, Event::Failed { .. })),
        "the row failed before the rebuilds were spent"
    );

    answer_with_the_other_format(&graph);

    let mut failure = None;

    wait_for(
        &player,
        |player| {
            failure = player.events().try_iter().find_map(|event| match event {
                Event::Failed { error, .. } => Some(error),
                _ => None,
            });
            failure.is_some()
        },
        "the row to fail",
    );

    assert!(matches!(
        failure,
        Some(EngineError::Renegotiation { attempts, .. })
            if usize::from(attempts) == REBUILDS_ALLOWED + 1
    ));
    assert_eq!(graph.lock().opens, REBUILDS_ALLOWED + 1);
    Ok(())
}

#[test]
fn a_seek_discards_what_the_ring_held_without_reopening_the_stream() -> Result<()> {
    let tree = Tree::new();
    let source = pcm(16, FRAMES);

    let path = tree.write("track.wav", &source.file);
    let stride = frame_bytes(SampleFormat::S16);
    let target = Frames(FRAMES as u64 / 2);

    let (player, graph) = player(vec![sink(&[SampleRate::HZ_44100], &[SampleFormat::S16])])?;

    player.send(Command::Load {
        items: vec![track(&path, 1)],
        start_at: 0,
        autoplay: true,
    })?;
    wait_for(&player, playing, "the stream to open");

    play_until(
        &player,
        &graph,
        BLOCK_FRAMES * stride,
        |_, graph| graph.played.len() >= BLOCK_FRAMES * stride,
        "the first block to play",
    );

    player.request(Command::Seek(target))?.wait_for(PATIENCE)?;

    let tail = source.stream.split_at(target.get() as usize * stride).1;

    play_until(
        &player,
        &graph,
        BLOCK_FRAMES * stride,
        |_, graph| {
            graph
                .played
                .len()
                .checked_sub(tail.len())
                .is_some_and(|from| heard_as_faded_in(&graph.played[from..], tail))
        },
        "the audio after the seek to play",
    );

    let graph = graph.lock();

    assert_eq!(graph.opens, 1, "a seek reopened the stream");
    assert_eq!(graph.closes, 0, "a seek closed the stream");
    assert!(
        graph.played.len() < source.stream.len(),
        "the seek played no less audio than the whole track"
    );
    Ok(())
}

#[test]
fn only_a_seek_that_landed_moves_the_count_the_engine_publishes() -> Result<()> {
    let tree = Tree::new();
    let source = pcm(16, FRAMES);

    let first = tree.write("first.wav", &source.file);
    let second = tree.write("second.wav", &source.file);

    let (player, _graph) = player(vec![sink(&[SampleRate::HZ_44100], &[SampleFormat::S16])])?;

    player.send(Command::Load {
        items: vec![track(&first, 1), track(&second, 2)],
        start_at: 0,
        autoplay: true,
    })?;
    wait_for(&player, playing, "the stream to open");
    wait_for(
        &player,
        |player| {
            player
                .state()
                .current
                .is_some_and(|track| track.duration.is_some())
        },
        "the length of the track to be known",
    );

    let unseeked = player.state().seeks;

    player
        .request(Command::Seek(Frames(FRAMES as u64 / 2)))?
        .wait_for(PATIENCE)?;

    let seeked = player.state().seeks;

    assert_ne!(seeked, unseeked, "a seek that landed was not counted");

    player
        .request(Command::Seek(Frames(FRAMES as u64 * 4)))?
        .wait_for(PATIENCE)
        .expect_err("a seek past the end of the track was taken");

    assert_eq!(
        player.state().seeks,
        seeked,
        "a seek the engine refused was counted"
    );

    player.request(Command::Next)?.wait_for(PATIENCE)?;
    wait_for(&player, |player| plays(player, 2), "the next track to open");

    assert_eq!(
        player.state().seeks,
        seeked,
        "a track change was counted as a seek within the track"
    );
    Ok(())
}

#[test]
fn a_row_heard_again_from_the_start_is_counted_as_a_seek() -> Result<()> {
    let tree = Tree::new();
    let source = pcm(16, 4_000);

    let path = tree.write("short.wav", &source.file);

    let (player, graph) = player(vec![sink(&[SampleRate::HZ_44100], &[SampleFormat::S16])])?;

    player
        .request(Command::SetRepeat(RepeatMode::Track))?
        .wait_for(PATIENCE)?;
    player.send(Command::Load {
        items: vec![track(&path, 1)],
        start_at: 0,
        autoplay: true,
    })?;
    wait_for(&player, playing, "the stream to open");

    let unseeked = player.state().seeks;

    play_until(
        &player,
        &graph,
        BLOCK_FRAMES * frame_bytes(SampleFormat::S16),
        |player, _| player.state().seeks != unseeked,
        "the repeating track to start over as a seek",
    );

    player
        .request(Command::SetRepeat(RepeatMode::Queue))?
        .wait_for(PATIENCE)?;

    let repeated = player.state().seeks;

    play_until(
        &player,
        &graph,
        BLOCK_FRAMES * frame_bytes(SampleFormat::S16),
        |player, _| player.state().seeks != repeated,
        "the only row of a repeating queue to start over as a seek",
    );
    wait_for(
        &player,
        |player| plays(player, 1),
        "the only row to be the one playing again",
    );
    Ok(())
}

#[test]
fn a_relative_seek_past_the_end_moves_on_to_the_next_row() -> Result<()> {
    let tree = Tree::new();
    let source = pcm(16, FRAMES);

    let first = tree.write("first.wav", &source.file);
    let second = tree.write("second.wav", &source.file);

    let (player, _graph) = player(vec![sink(&[SampleRate::HZ_44100], &[SampleFormat::S16])])?;

    player.send(Command::Load {
        items: vec![track(&first, 1), track(&second, 2)],
        start_at: 0,
        autoplay: true,
    })?;
    wait_for(&player, playing, "the stream to open");
    wait_for(
        &player,
        |player| {
            player
                .state()
                .current
                .is_some_and(|track| track.duration.is_some())
        },
        "the length of the track to be known",
    );

    let unseeked = player.state().seeks;

    player
        .request(Command::SeekBy(FRAMES as i64 * 4))?
        .wait_for(PATIENCE)?;
    wait_for(&player, |player| plays(player, 2), "the next row to open");

    assert_eq!(
        player.state().seeks,
        unseeked,
        "moving on to the next row was counted as a seek"
    );
    Ok(())
}

fn without_a_declared_length(file: &[u8]) -> Vec<u8> {
    let at = file
        .windows(4)
        .position(|id| id == b"data")
        .expect("a data chunk")
        + 4;
    let mut open_ended = file.to_vec();

    open_ended[at..at + 4].copy_from_slice(&u32::MAX.to_le_bytes());
    open_ended[4..8].copy_from_slice(&u32::MAX.to_le_bytes());
    open_ended
}

#[test]
fn a_track_of_unknown_length_plays_to_its_end_and_hands_on_to_the_next_row() -> Result<()> {
    let tree = Tree::new();
    let source = pcm(16, FRAMES);

    let first = tree.write("first.wav", &without_a_declared_length(&source.file));
    let second = tree.write("second.wav", &source.file);

    let (player, graph) = player(vec![sink(&[SampleRate::HZ_44100], &[SampleFormat::S16])])?;

    player.send(Command::Load {
        items: vec![track(&first, 1), track(&second, 2)],
        start_at: 0,
        autoplay: true,
    })?;
    wait_for(&player, playing, "the stream to open");

    assert_eq!(
        player.state().current.map(|track| track.duration),
        Some(None),
        "a length nothing declared was published"
    );

    play_until(
        &player,
        &graph,
        BLOCK_FRAMES * frame_bytes(SampleFormat::S16),
        |player, _| plays(player, 2),
        "the next row to open",
    );

    let wanted = source.stream.len();

    play_until(
        &player,
        &graph,
        BLOCK_FRAMES * frame_bytes(SampleFormat::S16),
        |_, graph| graph.played.len() >= wanted * 2,
        "both rows to reach the graph",
    );

    let graph = graph.lock();

    assert_eq!(graph.played[..wanted], source.stream[..]);
    assert_eq!(graph.played[wanted..wanted * 2], source.stream[..]);
    Ok(())
}

#[test]
fn a_load_of_nothing_leaves_the_transport_ready_to_play_what_comes_next() -> Result<()> {
    let tree = Tree::new();
    let source = pcm(16, FRAMES);

    let row = tree.write("row.wav", &source.file);

    let (player, _graph) = player(vec![sink(&[SampleRate::HZ_44100], &[SampleFormat::S16])])?;

    player
        .request(Command::Load {
            items: Vec::new(),
            start_at: 0,
            autoplay: true,
        })?
        .wait_for(PATIENCE)?;

    let refused = player.request(Command::TogglePlayPause)?.wait_for(PATIENCE);

    assert!(
        matches!(refused, Err(EngineError::QueueEmpty)),
        "play over an empty queue answered {refused:?}"
    );

    player
        .request(Command::Insert {
            items: vec![track(&row, 1)],
            at: Placement::Queued,
            play: false,
        })?
        .wait_for(PATIENCE)?;
    player
        .request(Command::TogglePlayPause)?
        .wait_for(PATIENCE)?;
    wait_for(
        &player,
        playing,
        "the row queued after the empty load to play",
    );
    Ok(())
}

#[test]
fn a_seek_while_paused_leaves_the_ring_ready_rather_than_waiting_on_the_graph() -> Result<()> {
    let tree = Tree::new();
    let source = pcm(16, FRAMES);

    let path = tree.write("track.wav", &source.file);
    let stride = frame_bytes(SampleFormat::S16);
    let target = Frames(FRAMES as u64 / 2);
    let block = BLOCK_FRAMES * stride;

    let (player, graph) = player(vec![sink(&[SampleRate::HZ_44100], &[SampleFormat::S16])])?;

    player.send(Command::Load {
        items: vec![track(&path, 1)],
        start_at: 0,
        autoplay: true,
    })?;
    wait_for(&player, playing, "the stream to open");
    play_until(
        &player,
        &graph,
        block,
        |_, graph| graph.played.len() >= block,
        "the first block to play",
    );

    player.request(Command::Pause)?.wait_for(PATIENCE)?;
    wait_for(
        &player,
        |player| player.state().playback == PlaybackState::Paused,
        "the transport to report itself paused",
    );

    player.request(Command::Seek(target))?.wait_for(PATIENCE)?;
    wait_for(
        &player,
        |_| graph.lock().opens == 2,
        "the paused seek to fill a ring the graph is not draining",
    );

    assert_eq!(
        player.state().playback,
        PlaybackState::Paused,
        "a seek started playback that was paused"
    );

    player.request(Command::Play)?.wait_for(PATIENCE)?;

    let played = {
        let mut held = graph.lock();

        held.played.clear();

        assert_eq!(
            held.pull(block),
            block,
            "the first pull after resuming came back empty"
        );
        held.played.clone()
    };

    let tail = source.stream.split_at(target.get() as usize * stride).1;

    assert!(
        heard_as_faded_in(&played, tail),
        "the audio waiting for the graph was not the audio at the seek target"
    );
    Ok(())
}

#[test]
fn a_pause_caught_between_a_seek_and_the_graph_rebuilds_the_ring_rather_than_parking_it()
-> Result<()> {
    let tree = Tree::new();
    let source = pcm(16, FRAMES);

    let path = tree.write("track.wav", &source.file);
    let stride = frame_bytes(SampleFormat::S16);
    let target = Frames(FRAMES as u64 / 2);
    let block = BLOCK_FRAMES * stride;

    let (player, graph) = player(vec![sink(&[SampleRate::HZ_44100], &[SampleFormat::S16])])?;

    player.send(Command::Load {
        items: vec![track(&path, 1)],
        start_at: 0,
        autoplay: true,
    })?;
    wait_for(&player, playing, "the stream to open");
    play_until(
        &player,
        &graph,
        block,
        |_, graph| graph.played.len() >= block,
        "the first block to play",
    );

    player.request(Command::Seek(target))?.wait_for(PATIENCE)?;
    player.request(Command::Pause)?.wait_for(PATIENCE)?;
    wait_for(&player, paused, "the transport to report itself paused");
    wait_for(
        &player,
        |_| graph.lock().opens == 2,
        "the discard no one is pulling to be rebuilt rather than parked",
    );

    player.request(Command::Play)?.wait_for(PATIENCE)?;

    let played = {
        let mut held = graph.lock();

        held.played.clear();

        assert_eq!(
            held.pull(block),
            block,
            "the first pull after resuming came back empty"
        );
        held.played.clone()
    };

    let tail = source.stream.split_at(target.get() as usize * stride).1;

    assert!(
        heard_as_faded_in(&played, tail),
        "the ring a pause caught mid-seek did not hold the audio at the seek target"
    );
    Ok(())
}

#[test]
fn a_graph_that_lets_go_of_the_ring_is_waited_for_and_the_row_plays_on_from_where_it_was_heard()
-> Result<()> {
    let tree = Tree::new();
    let source = pcm(16, FRAMES);

    let path = tree.write("track.wav", &source.file);
    let block = BLOCK_FRAMES * frame_bytes(SampleFormat::S16);

    let (player, graph) = player(vec![sink(&[SampleRate::HZ_44100], &[SampleFormat::S16])])?;

    player.send(Command::Load {
        items: vec![track(&path, 1)],
        start_at: 0,
        autoplay: true,
    })?;
    wait_for(&player, playing, "the stream to open");
    play_until(
        &player,
        &graph,
        block,
        |_, graph| graph.played.len() >= block,
        "the first block to play",
    );

    graph.lock().source = None;

    wait_for(
        &player,
        |_| graph.lock().opens == 2,
        "the row to be bound to the graph again",
    );
    wait_for(&player, playing, "the row to play again");

    let heard = graph.lock().played.len();

    play_until(
        &player,
        &graph,
        block,
        |_, graph| graph.played.len() >= heard + block,
        "the row to play on",
    );

    assert_eq!(player.state().current.map(|track| track.id.get()), Some(1));

    let played = graph.lock().played.clone();

    assert!(
        heard_as_faded_in(&played, &source.stream),
        "the row did not play on from the frame the graph had last been handed"
    );
    assert!(
        !player
            .events()
            .try_iter()
            .any(|event| matches!(event, Event::Failed { .. })),
        "a graph that came back was reported as a failed track"
    );
    Ok(())
}

#[test]
fn a_graph_that_lets_go_just_as_one_row_ends_plays_the_next_row_from_its_start() -> Result<()> {
    let tree = Tree::new();
    let source = pcm(16, FRAMES);

    let first = tree.write("first.wav", &source.file);
    let second = tree.write("second.wav", &source.file);
    let block = BLOCK_FRAMES * frame_bytes(SampleFormat::S16);
    let wanted = source.stream.len();

    let (player, graph) = player(vec![sink(&[SampleRate::HZ_44100], &[SampleFormat::S16])])?;

    player.send(Command::Load {
        items: vec![track(&first, 1), track(&second, 2)],
        start_at: 0,
        autoplay: true,
    })?;
    wait_for(&player, playing, "the stream to open");
    play_until(
        &player,
        &graph,
        block,
        |_, graph| graph.played.len() + block >= wanted,
        "the first row to reach its last block",
    );

    let remaining = wanted - graph.lock().played.len();

    wait_for_the_ring_to_hold(&player, &graph, remaining / frame_bytes(SampleFormat::S16));

    let pulled = graph.lock().pull(remaining);

    graph.lock().source = None;

    assert_eq!(
        pulled, remaining,
        "the graph let go before it was handed the first row's last frames"
    );

    wait_for(
        &player,
        |_| graph.lock().opens >= 2,
        "the stream to be bound to the graph again",
    );
    play_until(
        &player,
        &graph,
        block,
        |_, graph| graph.played.len() >= wanted + block * 4,
        "the next row to play on",
    );

    assert!(plays(&player, 2), "{}", transport(&player));

    let played = graph.lock().played.clone();

    assert_eq!(played[..wanted], source.stream[..]);
    assert!(
        heard_as_faded_in(&played[wanted..wanted + block * 4], &source.stream),
        "the next row did not begin from its first frame"
    );
    assert!(
        !player
            .events()
            .try_iter()
            .any(|event| matches!(event, Event::Failed { .. })),
        "a graph that came back at a boundary was reported as a failed track"
    );
    Ok(())
}

const THE_GRAPH_IS_WAITED_FOR: Duration = Duration::from_secs(10);
const PAST_THE_WAIT_AT_MOST: Duration = Duration::from_secs(5);
const THE_GRAPH_AWAY_FOR_A_WHILE: Duration = Duration::from_secs(2);

fn one_row_the_graph_went_away_from() -> Result<(Player, Arc<Mutex<Graph>>, Instant)> {
    let tree = Tree::new();
    let source = pcm(16, FRAMES);

    let path = tree.write("track.wav", &source.file);
    let block = BLOCK_FRAMES * frame_bytes(SampleFormat::S16);

    let (player, graph) = player(vec![sink(&[SampleRate::HZ_44100], &[SampleFormat::S16])])?;

    player.send(Command::Load {
        items: vec![track(&path, 1)],
        start_at: 0,
        autoplay: true,
    })?;
    wait_for(&player, playing, "the stream to open");
    play_until(
        &player,
        &graph,
        block,
        |_, graph| graph.played.len() >= block,
        "the first block to play",
    );

    {
        let mut held = graph.lock();

        held.away = true;
        held.source = None;
    }

    let lost_at = Instant::now();

    wait_for(
        &player,
        |player| player.state().playback == PlaybackState::Buffering,
        "the row to wait for the graph",
    );
    Ok((player, graph, lost_at))
}

#[test]
fn a_graph_that_stays_away_past_its_wait_fails_the_row_once_rather_than_waiting_again() -> Result<()>
{
    let (player, _graph, lost_at) = one_row_the_graph_went_away_from()?;
    let deadline = lost_at + THE_GRAPH_IS_WAITED_FOR + PAST_THE_WAIT_AT_MOST;

    let mut events = Vec::new();

    while Instant::now() < deadline && player.state().playback != PlaybackState::Stopped {
        events.extend(player.events().try_iter());
        thread::sleep(Duration::from_millis(10));
    }

    let waited = lost_at.elapsed();

    events.extend(player.events().try_iter());

    let failed: Vec<u64> = events
        .iter()
        .filter_map(|event| match event {
            Event::Failed { track, .. } => Some(track.get()),
            _ => None,
        })
        .collect();

    assert_eq!(
        player.state().playback,
        PlaybackState::Stopped,
        "the row still waited for the graph past one wait: {}",
        transport(&player)
    );
    assert!(
        waited >= THE_GRAPH_IS_WAITED_FOR,
        "the row was given up on after {waited:?}, before the graph had been waited for"
    );
    assert_eq!(failed, vec![1], "{events:?}");
    assert!(
        events
            .iter()
            .any(|event| matches!(event, Event::QueueFinished)),
        "{events:?}"
    );
    Ok(())
}

#[test]
fn a_graph_back_within_its_wait_plays_the_row_on_with_nothing_failed() -> Result<()> {
    let (player, graph, _) = one_row_the_graph_went_away_from()?;

    thread::sleep(THE_GRAPH_AWAY_FOR_A_WHILE);

    assert_eq!(
        player.state().playback,
        PlaybackState::Buffering,
        "{}",
        transport(&player)
    );

    graph.lock().away = false;
    wait_for(
        &player,
        playing,
        "the row to play on once the graph is back",
    );

    assert!(plays(&player, 1), "{}", transport(&player));
    assert_eq!(graph.lock().opens, 2, "{}", pulls(&graph.lock()));

    neither_failed_nor_finished(&player);
    Ok(())
}

#[test]
fn a_skip_while_the_graph_is_away_waits_for_it_rather_than_failing_every_row() -> Result<()> {
    let tree = Tree::new();
    let source = pcm(16, FRAMES);

    let first = tree.write("first.wav", &source.file);
    let second = tree.write("second.wav", &source.file);
    let (player, graph) = player(vec![sink(&[SampleRate::HZ_44100], &[SampleFormat::S16])])?;

    player.send(Command::Load {
        items: vec![track(&first, 1), track(&second, 2)],
        start_at: 0,
        autoplay: true,
    })?;
    wait_for(&player, playing, "the stream to open");

    let block = BLOCK_FRAMES * frame_bytes(SampleFormat::S16);

    play_until(
        &player,
        &graph,
        block,
        |_, graph| graph.played.len() >= block,
        "the first block to play",
    );

    {
        let mut held = graph.lock();

        held.away = true;
        held.source = None;
    }

    wait_for(
        &player,
        |player| player.state().playback == PlaybackState::Buffering,
        "the row to wait for the graph",
    );

    let _ = player.request(Command::Next)?.wait_for(PATIENCE);

    thread::sleep(A_SHORT_DOZE);
    neither_failed_nor_finished(&player);

    assert!(plays(&player, 2), "{}", transport(&player));

    graph.lock().away = false;
    wait_for(
        &player,
        |player| playing(player) && plays(player, 2),
        "the second row to play once the graph is back",
    );
    neither_failed_nor_finished(&player);
    Ok(())
}

#[test]
fn a_skip_the_graph_refuses_before_the_engine_has_noticed_it_gone_waits_for_it_too() -> Result<()> {
    let tree = Tree::new();
    let source = pcm(16, FRAMES);

    let first = tree.write("first.wav", &source.file);
    let second = tree.write("second.wav", &source.file);
    let (player, graph) = player(vec![sink(&[SampleRate::HZ_44100], &[SampleFormat::S16])])?;

    player.send(Command::Load {
        items: vec![track(&first, 1), track(&second, 2)],
        start_at: 0,
        autoplay: true,
    })?;
    wait_for(&player, playing, "the stream to open");

    let block = BLOCK_FRAMES * frame_bytes(SampleFormat::S16);

    play_until(
        &player,
        &graph,
        block,
        |_, graph| graph.played.len() >= block,
        "the first block to play",
    );

    graph.lock().away = true;

    let _ = player.request(Command::Next)?.wait_for(PATIENCE);

    thread::sleep(A_SHORT_DOZE);
    neither_failed_nor_finished(&player);

    assert!(plays(&player, 2), "{}", transport(&player));

    graph.lock().away = false;
    wait_for(
        &player,
        |player| playing(player) && plays(player, 2),
        "the second row to play once the graph is back",
    );
    neither_failed_nor_finished(&player);
    Ok(())
}

#[test]
fn a_skip_onto_a_daemon_that_never_answers_the_open_waits_for_it_rather_than_failing_the_row()
-> Result<()> {
    let tree = Tree::new();
    let source = pcm(16, FRAMES);

    let first = tree.write("first.wav", &source.file);
    let second = tree.write("second.wav", &source.file);
    let third = tree.write("third.wav", &source.file);
    let (player, graph) = player(vec![sink(&[SampleRate::HZ_44100], &[SampleFormat::S16])])?;

    player.send(Command::Load {
        items: vec![track(&first, 1), track(&second, 2), track(&third, 3)],
        start_at: 0,
        autoplay: true,
    })?;
    wait_for(&player, playing, "the stream to open");

    let block = BLOCK_FRAMES * frame_bytes(SampleFormat::S16);

    play_until(
        &player,
        &graph,
        block,
        |_, graph| graph.played.len() >= block,
        "the first block to play",
    );

    graph.lock().unanswering = true;

    let _ = player.request(Command::Next)?.wait_for(PATIENCE);

    thread::sleep(A_SHORT_DOZE);
    neither_failed_nor_finished(&player);

    assert!(plays(&player, 2), "{}", transport(&player));

    graph.lock().unanswering = false;
    wait_for(
        &player,
        |player| playing(player) && plays(player, 2),
        "the second row to play once the daemon answers",
    );
    neither_failed_nor_finished(&player);
    Ok(())
}

#[test]
fn a_device_unplugged_between_the_survey_and_the_open_leaves_the_row_waiting_for_it() -> Result<()>
{
    let tree = Tree::new();
    let source = pcm(16, FRAMES);

    let first = tree.write("first.wav", &source.file);
    let device = sink(&[SampleRate::HZ_44100], &[SampleFormat::S16]);
    let (player, graph) = player(vec![device.clone()])?;

    {
        let mut unplugged = graph.lock();

        unplugged.sinks.clear();
        unplugged.gone_at_open = true;
    }

    player.send(Command::Load {
        items: vec![track(&first, 1)],
        start_at: 0,
        autoplay: true,
    })?;
    thread::sleep(A_SHORT_DOZE);
    neither_failed_nor_finished(&player);

    assert!(plays(&player, 1), "{}", transport(&player));
    assert_eq!(graph.lock().opens, 0);
    assert_eq!(bound_to(&player), None);

    graph.lock().gone_at_open = false;
    change_the_graph(&graph, SinkChange::Added(device.id), |sinks| {
        sinks.push(device.clone());
    });
    wait_for(
        &player,
        |player| playing(player) && plays(player, 1),
        "the row to play once the device is back",
    );
    neither_failed_nor_finished(&player);

    assert_eq!(graph.lock().opens, 1);
    Ok(())
}

#[test]
fn a_skip_while_one_track_repeats_goes_on_repeating_the_queue_unless_told_to_keep_the_track()
-> Result<()> {
    let tree = Tree::new();
    let source = pcm(16, FRAMES);

    let rows: Vec<QueueItem> = (1..=3)
        .map(|id| track(&tree.write(&format!("{id}.wav"), &source.file), id))
        .collect();

    let (player, _graph) = player(vec![sink(&[SampleRate::HZ_44100], &[SampleFormat::S16])])?;

    player.send(Command::Load {
        items: rows,
        start_at: 0,
        autoplay: true,
    })?;
    wait_for(&player, playing, "the first row to play");

    assert_eq!(
        player.state().skip_under_repeat,
        SkipUnderRepeat::RepeatsTheQueue
    );

    player
        .request(Command::SetRepeat(RepeatMode::Track))?
        .wait_for(PATIENCE)?;
    player.request(Command::Next)?.wait_for(PATIENCE)?;

    let skipped = player.state();

    assert_eq!(skipped.repeat, RepeatMode::Queue);
    assert_eq!(skipped.loaded_position, Some(1));

    player
        .request(Command::SetSkipUnderRepeat(
            SkipUnderRepeat::KeepsRepeatingTheTrack,
        ))?
        .wait_for(PATIENCE)?;
    player
        .request(Command::SetRepeat(RepeatMode::Track))?
        .wait_for(PATIENCE)?;
    player.request(Command::Previous)?.wait_for(PATIENCE)?;

    let kept = player.state();

    assert_eq!(
        kept.skip_under_repeat,
        SkipUnderRepeat::KeepsRepeatingTheTrack
    );
    assert_eq!(kept.repeat, RepeatMode::Track);
    assert_eq!(kept.loaded_position, Some(0));

    player
        .request(Command::SetRepeat(RepeatMode::Off))?
        .wait_for(PATIENCE)?;
    player.request(Command::Next)?.wait_for(PATIENCE)?;

    assert_eq!(player.state().repeat, RepeatMode::Off);
    Ok(())
}

struct ArtistByThree {
    asked: AtomicUsize,
}

const THE_PLAYING_ROW: u64 = 1;
const AN_ARTIST_OF_ITS_OWN: u64 = 3;
const SHARED_ARTISTS: [u64; 3] = [0, 1, 2];

fn artist_by_three(row: u64) -> u64 {
    if row == THE_PLAYING_ROW {
        AN_ARTIST_OF_ITS_OWN
    } else {
        row % 3
    }
}

impl Kinship for ArtistByThree {
    fn kin_of(&self, rows: &[Arc<QueueItem>]) -> Vec<Option<Kin>> {
        self.asked.fetch_add(1, Ordering::SeqCst);
        rows.iter()
            .map(|row| {
                let artist = artist_by_three(row.id.get());
                Some(Kin {
                    artist: Some(artist),
                    album: Some(artist),
                    heard_lately: false,
                })
            })
            .collect()
    }
}

fn every_artist_kept_apart(player: &Player) -> bool {
    let artists: Vec<u64> = player
        .queue()
        .iter()
        .map(|row| artist_by_three(row.id.get()))
        .collect();

    SHARED_ARTISTS.iter().all(|artist| {
        let rows: Vec<usize> = (0..artists.len())
            .filter(|at| artists[*at] == *artist)
            .collect();
        rows.windows(3).all(|three| {
            let between = &artists[three[0]..three[2]];
            SHARED_ARTISTS
                .iter()
                .filter(|other| *other != artist)
                .all(|other| between.contains(other))
        })
    })
}

#[test]
fn a_smart_shuffle_spreads_the_artists_its_kinship_names_once_their_kin_lands() -> Result<()> {
    let kinship = Arc::new(ArtistByThree {
        asked: AtomicUsize::new(0),
    });
    let smart = SmartShuffle {
        fresh_first: false,
        ..SmartShuffle::default()
    };

    let config = EngineConfig {
        smart_shuffle: smart,
        kinship: KinSource::by(Arc::clone(&kinship) as Arc<dyn Kinship>),
        ..config()
    };
    let (backend, _graph) =
        FakeSink::new(vec![sink(&[SampleRate::HZ_44100], &[SampleFormat::S16])]);

    let player = Player::with_backend(config, move |_| Ok(Box::new(backend)))?;
    let rows: Vec<QueueItem> = (1..=30)
        .map(|id| track(Path::new(&format!("/nowhere/{id}.flac")), id))
        .collect();

    player
        .request(Command::Load {
            items: rows,
            start_at: 0,
            autoplay: false,
        })?
        .wait_for(PATIENCE)?;
    player
        .request(Command::SetShuffle(true))?
        .wait_for(PATIENCE)?;
    wait_for(
        &player,
        |player| kinship.asked.load(Ordering::SeqCst) > 0 && every_artist_kept_apart(player),
        "the artists to be spread apart",
    );

    assert_eq!(player.state().smart_shuffle, smart);
    assert!(player.state().shuffle);
    Ok(())
}

#[test]
fn previous_restarts_a_song_past_its_opening_and_goes_back_while_it_is_still_in_it() -> Result<()> {
    let tree = Tree::new();
    let source = pcm(16, RATE as usize * 8);

    let first = tree.write("first.wav", &source.file);
    let second = tree.write("second.wav", &source.file);
    let past = Frames(u64::from(RATE) * 5);

    let (player, _graph) = player(vec![sink(&[SampleRate::HZ_44100], &[SampleFormat::S16])])?;

    player.send(Command::Load {
        items: vec![track(&first, 1), track(&second, 2)],
        start_at: 1,
        autoplay: true,
    })?;
    wait_for(&player, |player| plays(player, 2), "the second row to play");

    assert_eq!(
        player.state().previous_restarts,
        PreviousRestarts::RestartsTheTrack
    );

    player.request(Command::Previous)?.wait_for(PATIENCE)?;
    wait_for(
        &player,
        |player| plays(player, 1),
        "previous to leave a song still in its opening",
    );

    player.request(Command::Next)?.wait_for(PATIENCE)?;
    wait_for(
        &player,
        |player| plays(player, 2),
        "next to return to the second row",
    );
    player.request(Command::Seek(past))?.wait_for(PATIENCE)?;
    wait_for(
        &player,
        |player| heard_past(player, 3),
        "the seek to pass the opening",
    );

    let seeks = player.state().seeks;

    player.request(Command::Previous)?.wait_for(PATIENCE)?;

    let restarted = player.state();

    assert_eq!(restarted.current.map(|track| track.id.get()), Some(2));
    assert_eq!(restarted.queue_position, Some(1));
    assert!(
        restarted
            .current
            .is_some_and(|track| track.position.get() < u64::from(RATE)),
        "previous past the opening left the song where it was, at {}",
        restarted
            .current
            .map(|track| track.position.get())
            .unwrap_or(0)
    );
    assert_ne!(restarted.seeks, seeks);

    player.request(Command::Seek(past))?.wait_for(PATIENCE)?;
    wait_for(
        &player,
        |player| heard_past(player, 3),
        "the seek before a pause to pass the opening",
    );
    player.request(Command::Pause)?.wait_for(PATIENCE)?;
    wait_for(&player, paused, "the transport to pause");
    player.request(Command::Previous)?.wait_for(PATIENCE)?;
    wait_for(
        &player,
        |player| paused(player) && plays(player, 2) && near_the_start(player),
        "previous while paused to restart the song and stay paused",
    );

    let paused_at_the_start = player.state();

    assert_eq!(paused_at_the_start.playback, PlaybackState::Paused);
    assert_eq!(
        paused_at_the_start.current.map(|track| track.id.get()),
        Some(2)
    );
    assert!(
        paused_at_the_start
            .current
            .is_some_and(|track| track.position.get() < u64::from(RATE)),
        "previous while paused left the song at {}",
        paused_at_the_start
            .current
            .map(|track| track.position.get())
            .unwrap_or(0)
    );

    player.request(Command::Play)?.wait_for(PATIENCE)?;
    wait_for(&player, playing, "play to resume on the restarted song");

    player
        .request(Command::SetRepeat(RepeatMode::Track))?
        .wait_for(PATIENCE)?;
    player.request(Command::Seek(past))?.wait_for(PATIENCE)?;
    wait_for(
        &player,
        |player| heard_past(player, 3),
        "the seek under repeat to pass the opening",
    );
    player.request(Command::Previous)?.wait_for(PATIENCE)?;

    let repeating = player.state();

    assert_eq!(repeating.repeat, RepeatMode::Track);
    assert_eq!(repeating.current.map(|track| track.id.get()), Some(2));

    player
        .request(Command::SetRepeat(RepeatMode::Off))?
        .wait_for(PATIENCE)?;
    player.request(Command::Previous)?.wait_for(PATIENCE)?;
    wait_for(
        &player,
        |player| plays(player, 1),
        "previous inside the opening to go back",
    );

    player.request(Command::Next)?.wait_for(PATIENCE)?;
    wait_for(
        &player,
        |player| plays(player, 2),
        "next to the second row again",
    );
    player
        .request(Command::SetPreviousRestarts(
            PreviousRestarts::AlwaysGoesBack,
        ))?
        .wait_for(PATIENCE)?;

    assert_eq!(
        player.state().previous_restarts,
        PreviousRestarts::AlwaysGoesBack
    );

    player.request(Command::Seek(past))?.wait_for(PATIENCE)?;
    wait_for(
        &player,
        |player| heard_past(player, 3),
        "the seek under the other policy to pass the opening",
    );
    player.request(Command::Previous)?.wait_for(PATIENCE)?;
    wait_for(
        &player,
        |player| plays(player, 1),
        "previous to go back once the restart is off",
    );
    Ok(())
}

#[test]
fn previous_leaves_a_song_shorter_than_the_opening() -> Result<()> {
    let tree = Tree::new();
    let source = pcm(16, FRAMES);

    let first = tree.write("first.wav", &source.file);
    let second = tree.write("second.wav", &source.file);

    let (player, _graph) = player(vec![sink(&[SampleRate::HZ_44100], &[SampleFormat::S16])])?;

    player.send(Command::Load {
        items: vec![track(&first, 1), track(&second, 2)],
        start_at: 1,
        autoplay: true,
    })?;
    wait_for(&player, |player| plays(player, 2), "the second row to play");
    player
        .request(Command::Seek(Frames(FRAMES as u64 / 2)))?
        .wait_for(PATIENCE)?;
    player.request(Command::Previous)?.wait_for(PATIENCE)?;
    wait_for(
        &player,
        |player| plays(player, 1),
        "previous to leave a song shorter than the opening",
    );
    Ok(())
}

fn heard_past(player: &Player, seconds: u64) -> bool {
    player
        .state()
        .current
        .is_some_and(|track| track.position.get() > u64::from(RATE) * seconds)
}

fn near_the_start(player: &Player) -> bool {
    player
        .state()
        .current
        .is_some_and(|track| track.position.get() < u64::from(RATE))
}

#[test]
fn a_track_change_binds_from_the_published_list_rather_than_asking_the_graph_again() -> Result<()> {
    let tree = Tree::new();
    let source = pcm(16, FRAMES);

    let first = tree.write("first.wav", &source.file);
    let second = tree.write("second.wav", &source.file);

    let (player, graph) = player(vec![sink(&[SampleRate::HZ_44100], &[SampleFormat::S16])])?;

    player.send(Command::Load {
        items: vec![track(&first, 1), track(&second, 2)],
        start_at: 0,
        autoplay: true,
    })?;
    wait_for(&player, playing, "the first row to play");

    let taken = graph.lock().enumerations;

    player.request(Command::Next)?.wait_for(PATIENCE)?;
    wait_for(&player, |player| plays(player, 2), "the second row to play");
    player
        .request(Command::Seek(Frames(FRAMES as u64 / 2)))?
        .wait_for(PATIENCE)?;
    player
        .request(Command::SetBuffer(Duration::from_millis(200)))?
        .wait_for(PATIENCE)?;

    assert_eq!(
        graph.lock().enumerations,
        taken,
        "a rebind asked the graph for its devices although none had announced a change"
    );

    announce(&graph, arriving());
    player
        .request(Command::SetSink(Some(NodeName::new("alsa_output.usb"))))?
        .wait_for(PATIENCE)?;
    wait_for(
        &player,
        |player| {
            player
                .state()
                .output
                .is_some_and(|output| output.sink == SinkId::new(2))
        },
        "the device that announced itself to take over",
    );

    assert!(
        graph.lock().enumerations > taken,
        "an announced device was bound without the list being refreshed"
    );
    Ok(())
}

#[test]
fn a_device_that_appears_mid_track_reaches_the_picker_without_reopening_anything() -> Result<()> {
    let tree = Tree::new();
    let source = pcm(16, FRAMES);

    let path = tree.write("track.wav", &source.file);

    let (player, graph) = player(vec![sink(&[SampleRate::HZ_44100], &[SampleFormat::S16])])?;

    player.send(Command::Load {
        items: vec![track(&path, 1)],
        start_at: 0,
        autoplay: true,
    })?;
    wait_for(&player, playing, "the stream to open");
    wait_for(
        &player,
        |player| player.sinks().len() == 1,
        "the first sink list to publish",
    );

    announce(&graph, arriving());

    wait_for(
        &player,
        |player| player.sinks().len() == 2,
        "the device that appeared to reach the picker while a track was playing",
    );

    let graph = graph.lock();

    assert_eq!(graph.opens, 1, "a sink list refresh reopened the stream");
    assert!(graph.active, "a sink list refresh stopped the graph");
    Ok(())
}

#[test]
fn switching_sink_rebuilds_the_stream_around_the_new_device() -> Result<()> {
    let tree = Tree::new();
    let source = pcm(16, FRAMES);

    let path = tree.write("track.wav", &source.file);

    let (player, graph) = player(vec![
        sink(&[SampleRate::HZ_44100], &[SampleFormat::S16]),
        arriving(),
    ])?;

    player.send(Command::Load {
        items: vec![track(&path, 1)],
        start_at: 0,
        autoplay: true,
    })?;
    wait_for(&player, playing, "the stream to open");

    player
        .request(Command::SetSink(Some(NodeName::new("alsa_output.usb"))))?
        .wait_for(PATIENCE)?;
    wait_for(
        &player,
        |player| {
            player
                .state()
                .output
                .is_some_and(|output| output.sink == SinkId::new(2))
                && graph.lock().opens == 2
        },
        "the second sink to take over",
    );

    let graph = graph.lock();

    assert_eq!(graph.closes, 1);
    Ok(())
}

#[test]
fn a_stream_that_cannot_seek_refuses_a_seek_and_keeps_its_stream_until_it_can() -> Result<()> {
    let source = pcm(16, FRAMES);
    let named = SourceId::new("trickling").expect("a lowercase name");
    let arrived = Arc::new(AtomicBool::new(false));

    let sources = Sources::local().and(Arc::new(Trickling {
        source: named.clone(),
        bytes: source.file.clone(),
        held_back_from: source.file.len() - 4 * BLOCK_FRAMES,
        arrived: Arc::clone(&arrived),
        served: Arc::default(),
        live: false,
    }));
    let (player, graph) = player_over(
        vec![sink(&[SampleRate::HZ_48000], &[SampleFormat::S32])],
        Arc::new(sources),
    )?;

    player.send(Command::Load {
        items: vec![QueueItem {
            id: TrackId::new(1).expect("a non-zero track id"),
            location: MediaLocation::new(named, "live.wav"),
            span: None,
        }],
        start_at: 0,
        autoplay: true,
    })?;
    wait_for(&player, playing, "the stream to open");

    let refused = player
        .request(Command::Seek(Frames(FRAMES as u64 / 2)))?
        .wait_for(PATIENCE);

    assert!(
        refused
            .as_ref()
            .is_err_and(|error| error.cause() == Cause::CannotSeek),
        "a seek on a stream that cannot seek answered {refused:?}"
    );

    player
        .request(Command::SetQuality(Quality::LowLatency))?
        .wait_for(PATIENCE)?;

    assert_eq!(
        graph.lock().opens,
        1,
        "a stream that cannot seek was rebuilt, throwing away what its ring held"
    );

    arrived.store(true, Ordering::Release);
    wait_for(
        &player,
        |_| graph.lock().opens == 2,
        "the stream owed a rebuild to be rebuilt once it could seek",
    );
    Ok(())
}

struct StillArriving {
    source: SourceId,
    arriving: Arc<Arriving>,
}

impl MediaProvider for StillArriving {
    fn source(&self) -> &SourceId {
        &self.source
    }

    fn open(&self, _: &MediaLocation) -> CodecResult<Media> {
        Ok(self.arriving.media())
    }
}

const ARRIVING_FRAMES: usize = 8 * FRAMES;

fn a_song_arriving() -> (Arc<Arriving>, Arc<Sources>, MediaLocation) {
    let named = SourceId::new("arriving").expect("a lowercase name");
    let arriving = Arc::new(Arriving::begin(None, None).expect("a temporary folder with room"));

    let sources = Sources::local().and(Arc::new(StillArriving {
        source: named.clone(),
        arriving: Arc::clone(&arriving),
    }));

    (arriving, Arc::new(sources), MediaLocation::new(named, "1"))
}

#[test]
fn a_song_still_arriving_plays_on_byte_for_byte_as_it_lands_and_its_row_follows_where_it_is_kept()
-> Result<()> {
    let tree = Tree::new();
    let source = pcm(16, ARRIVING_FRAMES);
    let header = source.file.len() - source.stream.len();

    let arrived = header + source.stream.len() / 2;
    let (arriving, sources, from) = a_song_arriving();
    let (player, graph) = player_over(
        vec![sink(&[SampleRate::HZ_44100], &[SampleFormat::S16])],
        sources,
    )?;

    arriving
        .take(&source.file[..arrived])
        .expect("the first half is taken");
    player.send(Command::Load {
        items: vec![item_at(from.clone(), 1)],
        start_at: 0,
        autoplay: true,
    })?;
    wait_for(&player, playing, "what has arrived to play");

    let block = BLOCK_FRAMES * frame_bytes(SampleFormat::S16);
    let heard_before_it_landed = source.stream.len() / 4;

    play_until(
        &player,
        &graph,
        block,
        |_, graph| graph.played.len() >= heard_before_it_landed,
        "the song to be heard while it arrives",
    );

    assert!(!arriving.is_whole());

    let kept = MediaLocation::local(tree.write("kept.wav", &source.file));

    arriving
        .take(&source.file[arrived..])
        .expect("the rest is taken");
    arriving.ended();
    player
        .request(Command::Relocate(vec![(from, kept.clone())]))?
        .wait_for(PATIENCE)?;

    let wanted = source.stream.len();

    play_until(
        &player,
        &graph,
        block,
        |_, graph| graph.played.len() >= wanted,
        "the whole song to reach the graph",
    );

    let graph = graph.lock();

    assert!(
        graph.played == source.stream,
        "the song skipped, repeated or fell silent as it landed"
    );
    assert_eq!(
        graph.opens, 1,
        "the stream was opened again as the song landed"
    );
    assert_eq!(drawn(&player), vec![kept]);
    assert!(
        !player
            .events()
            .try_iter()
            .any(|event| matches!(event, Event::Failed { .. })),
        "a song that landed as it played was failed"
    );
    Ok(())
}

#[test]
fn a_song_whose_arrival_stops_as_it_plays_fails_as_unreadable_and_the_queue_plays_on() -> Result<()>
{
    let tree = Tree::new();
    let source = pcm(16, ARRIVING_FRAMES);
    let header = source.file.len() - source.stream.len();

    let arrived = header + source.stream.len() / 2;
    let next = tree.write("next.wav", &pcm(16, FRAMES).file);
    let (arriving, sources, from) = a_song_arriving();
    let (player, graph) = player_over(
        vec![sink(&[SampleRate::HZ_44100], &[SampleFormat::S16])],
        sources,
    )?;

    arriving
        .take(&source.file[..arrived])
        .expect("the first half is taken");
    player.send(Command::Load {
        items: vec![item_at(from.clone(), 1), track(&next, 2)],
        start_at: 0,
        autoplay: true,
    })?;
    wait_for(&player, playing, "what has arrived to play");

    let block = BLOCK_FRAMES * frame_bytes(SampleFormat::S16);

    play_until(
        &player,
        &graph,
        block,
        |_, graph| graph.played.len() >= source.stream.len() / 4,
        "the song to be heard while it arrives",
    );
    arriving.stopped(std::io::ErrorKind::ConnectionReset);

    let mut failure = None;

    play_until(
        &player,
        &graph,
        block,
        |player, _| {
            failure = failure.take().or_else(|| {
                player.events().try_iter().find_map(|event| match event {
                    Event::Failed { track, error } => Some((track, error)),
                    _ => None,
                })
            });
            failure.is_some() && plays(player, 2)
        },
        "the song to fail and the next to play",
    );

    let (track, error) = failure.expect("the failure that was waited for");

    assert_eq!(track.get(), 1);
    assert_eq!(error.cause(), Cause::Unreadable);
    assert_eq!(error.location(), Some(&from));
    Ok(())
}

#[test]
fn a_pipe_that_stops_producing_leaves_the_engine_answering_while_it_waits() -> Result<()> {
    const ANSWERED_WITHIN: Duration = Duration::from_millis(400);
    const STARVED_FOR: Duration = Duration::from_millis(300);

    let source = pcm(16, FRAMES);
    let header = source.file.len() - source.stream.len();
    let arriving = source.stream.len() / 2;
    let named = SourceId::new("trickling").expect("a lowercase name");
    let arrived = Arc::new(AtomicBool::new(false));

    let sources = Sources::local().and(Arc::new(Trickling {
        source: named.clone(),
        bytes: source.file.clone(),
        held_back_from: header + arriving,
        arrived: Arc::clone(&arrived),
        served: Arc::default(),
        live: false,
    }));
    let (player, graph) = player_over(
        vec![sink(&[SampleRate::HZ_44100], &[SampleFormat::S16])],
        Arc::new(sources),
    )?;

    player.send(Command::Load {
        items: vec![QueueItem {
            id: TrackId::new(1).expect("a non-zero track id"),
            location: MediaLocation::new(named, "stalled.wav"),
            span: None,
        }],
        start_at: 0,
        autoplay: true,
    })?;

    let _arrives_whatever_happens = ArrivesOnDrop(Arc::clone(&arrived));

    wait_for(&player, playing, "the stream to open");

    let block = BLOCK_FRAMES * frame_bytes(SampleFormat::S16);
    let short_of_what_arrived = arriving - 2 * block;

    play_until(
        &player,
        &graph,
        block,
        |_, graph| graph.played.len() >= short_of_what_arrived,
        "what arrived to reach the graph",
    );

    let starved_until = Instant::now() + STARVED_FOR;

    play_until(
        &player,
        &graph,
        block,
        |_, _| Instant::now() >= starved_until,
        "the decode to reach where the pipe stopped",
    );

    let asked = Instant::now();

    player.request(Command::Pause)?.wait_for(PATIENCE)?;

    let paused_after = asked.elapsed();
    let asked = Instant::now();

    player.request(Command::Stop)?.wait_for(PATIENCE)?;

    let stopped_after = asked.elapsed();

    assert!(
        paused_after < ANSWERED_WITHIN,
        "a pause waited {paused_after:?} on a pipe that stopped"
    );
    assert!(
        stopped_after < ANSWERED_WITHIN,
        "a stop waited {stopped_after:?} on a pipe that stopped"
    );
    assert_eq!(player.state().playback, PlaybackState::Stopped);
    Ok(())
}

#[test]
fn a_pause_is_answered_while_a_deep_ring_is_still_priming() -> Result<()> {
    const SECONDS_HELD: usize = 30;
    const ANSWERED_WITHIN: Duration = Duration::from_millis(400);

    let source = pcm(16, RATE as usize * SECONDS_HELD);
    let named = SourceId::new("slow").expect("a lowercase name");
    let opened = Arc::new(AtomicBool::new(false));

    let sources = Sources::local().and(Arc::new(SlowToRead {
        source: named.clone(),
        bytes: source.file,
        opened: Arc::clone(&opened),
    }));
    let (player, _graph) = settled_over(
        vec![sink(&[SampleRate::HZ_44100], &[SampleFormat::S16])],
        Arc::new(sources),
        EngineConfig {
            buffer: Duration::from_secs(20),
            ..config()
        },
    )?;

    player.send(Command::Load {
        items: vec![QueueItem {
            id: TrackId::new(1).expect("a non-zero track id"),
            location: MediaLocation::new(named, "slow.wav"),
            span: None,
        }],
        start_at: 0,
        autoplay: true,
    })?;
    wait_for(
        &player,
        |_| opened.load(Ordering::Acquire),
        "the source to be read",
    );
    thread::sleep(Duration::from_millis(100));

    let asked = Instant::now();

    player.request(Command::Pause)?.wait_for(PATIENCE)?;

    let answered_after = asked.elapsed();

    assert!(
        answered_after < ANSWERED_WITHIN,
        "a pause waited {answered_after:?} behind the prime"
    );
    Ok(())
}

#[test]
fn a_pause_on_the_air_stops_and_a_play_opens_the_broadcast_again() -> Result<()> {
    let source = pcm(16, FRAMES);
    let named = SourceId::new("trickling").expect("a lowercase name");
    let served = Arc::new(AtomicU64::new(0));

    let sources = Sources::local().and(Arc::new(Trickling {
        source: named.clone(),
        bytes: source.file.clone(),
        held_back_from: source.file.len() - 4 * BLOCK_FRAMES,
        arrived: Arc::new(AtomicBool::new(false)),
        served: Arc::clone(&served),
        live: true,
    }));
    let (player, graph) = player_over(
        vec![sink(&[SampleRate::HZ_44100], &[SampleFormat::S16])],
        Arc::new(sources),
    )?;
    let is_heard = |player: &Player, _: &Graph| {
        player
            .state()
            .current
            .is_some_and(|track| track.position > Frames::ZERO)
    };
    let block = BLOCK_FRAMES * frame_bytes(SampleFormat::S16);

    answered(
        &player,
        Command::SetSpeed(Speed::from_hundredths(150).expect("a speed in range")),
    )?;
    player.send(Command::Load {
        items: vec![QueueItem {
            id: TrackId::new(1).expect("a non-zero track id"),
            location: MediaLocation::new(named, "live.wav"),
            span: None,
        }],
        start_at: 0,
        autoplay: true,
    })?;
    play_until(
        &player,
        &graph,
        block,
        is_heard,
        "the broadcast to be heard",
    );

    assert_eq!(player.state().speed.heard, Speed::NORMAL);

    let before = served.load(Ordering::Acquire);

    player.request(Command::Pause)?.wait_for(PATIENCE)?;
    wait_for(
        &player,
        |player| player.state().playback == PlaybackState::Stopped,
        "the pause to stop the broadcast",
    );

    assert_eq!(player.queue().len(), 1);

    player.request(Command::Play)?.wait_for(PATIENCE)?;
    play_until(
        &player,
        &graph,
        block,
        is_heard,
        "the broadcast to be heard again",
    );

    assert!(served.load(Ordering::Acquire) > before);
    Ok(())
}

#[test]
fn a_stream_that_cannot_seek_is_opened_again_to_go_back_to_its_start() -> Result<()> {
    let source = pcm(16, FRAMES);
    let named = SourceId::new("trickling").expect("a lowercase name");
    let served = Arc::new(AtomicU64::new(0));

    let sources = Sources::local().and(Arc::new(Trickling {
        source: named.clone(),
        bytes: source.file.clone(),
        held_back_from: source.file.len() - 4 * BLOCK_FRAMES,
        arrived: Arc::new(AtomicBool::new(false)),
        served: Arc::clone(&served),
        live: false,
    }));
    let (player, graph) = player_over(
        vec![sink(&[SampleRate::HZ_44100], &[SampleFormat::S16])],
        Arc::new(sources),
    )?;

    player.send(Command::Load {
        items: vec![QueueItem {
            id: TrackId::new(1).expect("a non-zero track id"),
            location: MediaLocation::new(named, "live.wav"),
            span: None,
        }],
        start_at: 0,
        autoplay: true,
    })?;
    play_until(
        &player,
        &graph,
        BLOCK_FRAMES * frame_bytes(SampleFormat::S16),
        |player, _| {
            player
                .state()
                .current
                .is_some_and(|track| track.position > Frames::ZERO)
        },
        "the stream to be heard",
    );

    let before = served.load(Ordering::Acquire);

    player
        .request(Command::Seek(Frames::ZERO))?
        .wait_for(PATIENCE)?;
    wait_for(
        &player,
        |_| served.load(Ordering::Acquire) > before,
        "the stream to be opened again from its start",
    );
    Ok(())
}

fn bound_by(sink: Option<NodeName>) -> EngineConfig {
    EngineConfig {
        sink,
        ..EngineConfig::default()
    }
}

fn change_the_graph(
    graph: &Arc<Mutex<Graph>>,
    change: SinkChange,
    edit: impl FnOnce(&mut Vec<SinkInfo>),
) {
    let mut held = graph.lock();

    edit(&mut held.sinks);

    let announced = held.announce.as_ref().map(|announce| announce.send(change));

    assert!(
        announced.is_some_and(|sent| sent.is_ok()),
        "the fake daemon could not announce the change"
    );
}

fn make_the_default(sinks: &mut [SinkInfo], id: SinkId) {
    for sink in sinks {
        sink.is_default = sink.id == id;
    }
}

fn bound_to(player: &Player) -> Option<SinkId> {
    player.state().output.map(|output| output.sink)
}

fn playing_one_track_over(config: EngineConfig) -> Result<(Player, Arc<Mutex<Graph>>)> {
    let tree = Tree::new();
    let source = pcm(16, FRAMES);

    let path = tree.write("track.wav", &source.file);

    let (backend, graph) = FakeSink::new(vec![
        sink(&[SampleRate::HZ_44100], &[SampleFormat::S16]),
        arriving(),
    ]);
    let player = Player::with_backend(config, move |_| Ok(Box::new(backend)))?;

    player.send(Command::Load {
        items: vec![track(&path, 1)],
        start_at: 0,
        autoplay: true,
    })?;
    wait_for(&player, playing, "the stream to open");

    assert_eq!(bound_to(&player), Some(SinkId::new(1)));
    Ok((player, graph))
}

#[test]
fn a_stream_following_the_default_moves_when_the_desktop_chooses_another() -> Result<()> {
    let (player, graph) = playing_one_track_over(bound_by(None))?;

    change_the_graph(&graph, SinkChange::DefaultChanged, |sinks| {
        make_the_default(sinks, SinkId::new(2));
    });
    wait_for(
        &player,
        |player| playing(player) && bound_to(player) == Some(SinkId::new(2)),
        "the stream to follow the desktop's new default",
    );

    let graph = graph.lock();

    assert_eq!(graph.opens, 2);
    assert_eq!(
        graph.requests.last().map(|request| request.target),
        Some(Some(SinkId::new(2))),
        "the stream was reopened somewhere other than the new default"
    );
    Ok(())
}

#[test]
fn a_stream_whose_ring_holds_under_a_tenth_of_a_second_still_follows_the_default() -> Result<()> {
    const RATE_AT: Range<usize> = 24..28;
    const BYTES_A_SECOND_AT: Range<usize> = 28..32;
    const HIGH_RATE: u32 = 192_000;

    let tree = Tree::new();
    let mut file = pcm(16, FRAMES).file;

    file[RATE_AT].copy_from_slice(&HIGH_RATE.to_le_bytes());
    file[BYTES_A_SECOND_AT].copy_from_slice(&(HIGH_RATE * 4).to_le_bytes());

    let path = tree.write("high.wav", &file);

    let (backend, graph) = FakeSink::new(vec![
        sink(&[SampleRate::HZ_192000], &[SampleFormat::S16]),
        arriving(),
    ]);
    let player = Player::with_backend(
        EngineConfig {
            buffer: Duration::from_millis(40),
            ..EngineConfig::default()
        },
        move |_| Ok(Box::new(backend)),
    )?;

    player.send(Command::Load {
        items: vec![track(&path, 1)],
        start_at: 0,
        autoplay: true,
    })?;
    wait_for(&player, playing, "the stream to open");

    assert_eq!(bound_to(&player), Some(SinkId::new(1)));

    change_the_graph(&graph, SinkChange::DefaultChanged, |sinks| {
        make_the_default(sinks, SinkId::new(2));
    });
    wait_for(
        &player,
        |player| playing(player) && bound_to(player) == Some(SinkId::new(2)),
        "a stream whose ring never holds 100 ms to follow the new default all the same",
    );
    Ok(())
}

#[test]
fn a_device_chosen_by_name_stays_bound_when_the_desktops_default_moves() -> Result<()> {
    let (player, graph) =
        playing_one_track_over(bound_by(Some(NodeName::new("alsa_output.fake"))))?;
    let enumerated = graph.lock().enumerations;

    change_the_graph(&graph, SinkChange::DefaultChanged, |sinks| {
        make_the_default(sinks, SinkId::new(2));
    });
    wait_for(
        &player,
        |_| graph.lock().enumerations > enumerated,
        "the engine to read the changed graph",
    );

    assert_eq!(bound_to(&player), Some(SinkId::new(1)));
    assert_eq!(
        graph.lock().opens,
        1,
        "a chosen device was left for the default"
    );
    Ok(())
}

#[test]
fn a_stream_whose_device_goes_away_moves_to_the_one_the_desktop_falls_back_to() -> Result<()> {
    let (player, graph) =
        playing_one_track_over(bound_by(Some(NodeName::new("alsa_output.fake"))))?;

    change_the_graph(&graph, SinkChange::Removed(SinkId::new(1)), |sinks| {
        sinks.retain(|sink| sink.id != SinkId::new(1));
        make_the_default(sinks, SinkId::new(2));
    });
    wait_for(
        &player,
        |player| playing(player) && bound_to(player) == Some(SinkId::new(2)),
        "the stream to move off the device that went",
    );
    Ok(())
}

fn fail_the_stream_as_the_graph_becomes(
    graph: &Arc<Mutex<Graph>>,
    edit: impl FnOnce(&mut Vec<SinkInfo>),
) {
    tell_the_stream(
        graph,
        edit,
        StreamEvent::StateChanged {
            from: StreamState::Streaming,
            to: StreamState::Failed,
        },
    );
}

fn tell_the_stream(
    graph: &Arc<Mutex<Graph>>,
    edit: impl FnOnce(&mut Vec<SinkInfo>),
    event: StreamEvent,
) {
    let mut held = graph.lock();

    edit(&mut held.sinks);

    let failed = held.events.as_ref().map(|events| events.send(event));

    assert!(
        failed.is_some_and(|sent| sent.is_ok()),
        "the fake daemon could not fail the stream"
    );
}

fn two_rows_playing_over(sinks: Vec<SinkInfo>) -> Result<(Player, Arc<Mutex<Graph>>, Pcm)> {
    let tree = Tree::new();
    let source = pcm(16, FRAMES);

    let first = tree.write("first.wav", &source.file);
    let second = tree.write("second.wav", &source.file);

    let (player, graph) = player(sinks)?;

    player.send(Command::Load {
        items: vec![track(&first, 1), track(&second, 2)],
        start_at: 0,
        autoplay: true,
    })?;
    wait_for(&player, playing, "the stream to open");
    Ok((player, graph, source))
}

fn neither_failed_nor_finished(player: &Player) -> Vec<Event> {
    let events: Vec<Event> = player.events().try_iter().collect();

    assert!(
        !events
            .iter()
            .any(|event| matches!(event, Event::Failed { .. } | Event::QueueFinished)),
        "a device going was billed to the row: {events:?}"
    );
    events
}

#[test]
fn a_stream_failing_as_its_device_goes_moves_the_row_to_the_fallback_rather_than_skipping_it()
-> Result<()> {
    let (player, graph, _) = two_rows_playing_over(vec![
        sink(&[SampleRate::HZ_44100], &[SampleFormat::S16]),
        arriving(),
    ])?;

    fail_the_stream_as_the_graph_becomes(&graph, |sinks| {
        sinks.retain(|sink| sink.id != SinkId::new(1));
        make_the_default(sinks, SinkId::new(2));
    });
    wait_for(
        &player,
        |player| playing(player) && bound_to(player) == Some(SinkId::new(2)),
        "the row to move to the device left",
    );

    assert!(plays(&player, 1), "{}", transport(&player));

    let events = neither_failed_nor_finished(&player);

    assert!(
        events
            .iter()
            .any(|event| matches!(event, Event::Waiting { .. })),
        "the device going was not told: {events:?}"
    );
    Ok(())
}

#[test]
fn a_device_going_with_none_left_holds_the_row_until_one_comes_and_plays_on_where_it_was_heard()
-> Result<()> {
    let (player, graph, source) =
        two_rows_playing_over(vec![sink(&[SampleRate::HZ_44100], &[SampleFormat::S16])])?;
    let block = BLOCK_FRAMES * frame_bytes(SampleFormat::S16);

    play_until(
        &player,
        &graph,
        block,
        |_, graph| graph.played.len() >= block,
        "the first block to play",
    );

    fail_the_stream_as_the_graph_becomes(&graph, Vec::clear);
    wait_for(
        &player,
        |player| player.state().playback == PlaybackState::Buffering && bound_to(player).is_none(),
        "the row to wait for a device",
    );
    thread::sleep(A_SHORT_DOZE);

    assert!(plays(&player, 1), "{}", transport(&player));

    neither_failed_nor_finished(&player);

    announce(
        &graph,
        SinkInfo {
            id: SinkId::new(3),
            ..sink(&[SampleRate::HZ_44100], &[SampleFormat::S16])
        },
    );
    wait_for(
        &player,
        |player| playing(player) && bound_to(player) == Some(SinkId::new(3)),
        "the row to play on the device that came",
    );

    let heard = graph.lock().played.len();

    play_until(
        &player,
        &graph,
        block,
        |_, graph| graph.played.len() >= heard + block,
        "the row to play on",
    );

    assert!(plays(&player, 1), "{}", transport(&player));

    neither_failed_nor_finished(&player);

    assert!(
        heard_as_faded_in(&graph.lock().played, &source.stream),
        "the row did not play on from the frame the graph had last been handed"
    );
    Ok(())
}

fn every_device_goes_while_the_stream_plays_on(player: &Player, graph: &Arc<Mutex<Graph>>) {
    let announced = {
        let mut held = graph.lock();

        held.sinks.clear();
        held.announce
            .as_ref()
            .map(|announce| announce.send(SinkChange::Removed(SinkId::new(1))))
    };

    assert!(
        announced.is_some_and(|sent| sent.is_ok()),
        "the fake daemon could not announce its device gone"
    );

    wait_for(
        player,
        |player| player.sinks().is_empty(),
        "the engine to see every device gone",
    );

    assert!(
        playing(player) && bound_to(player) == Some(SinkId::new(1)),
        "{}",
        transport(player)
    );
}

fn a_device_comes_and_the_row_plays_on_there(player: &Player, graph: &Arc<Mutex<Graph>>) {
    wait_for(
        player,
        |player| player.state().playback == PlaybackState::Buffering && bound_to(player).is_none(),
        "the row to wait for a device",
    );
    announce(
        graph,
        SinkInfo {
            id: SinkId::new(3),
            ..sink(&[SampleRate::HZ_44100], &[SampleFormat::S16])
        },
    );
    wait_for(
        player,
        |player| playing(player) && bound_to(player) == Some(SinkId::new(3)),
        "the row to play on the device that came",
    );

    assert!(plays(player, 1), "{}", transport(player));

    let events = neither_failed_nor_finished(player);

    assert!(
        events
            .iter()
            .any(|event| matches!(event, Event::Waiting { .. })),
        "the row waiting for a device was not told: {events:?}"
    );
}

#[test]
fn a_setting_that_rebinds_onto_no_device_waits_for_one_rather_than_playing_nothing() -> Result<()> {
    let (player, graph, _) =
        two_rows_playing_over(vec![sink(&[SampleRate::HZ_44100], &[SampleFormat::S16])])?;
    let block = BLOCK_FRAMES * frame_bytes(SampleFormat::S16);

    play_until(
        &player,
        &graph,
        block,
        |_, graph| graph.played.len() >= block,
        "the first block to play",
    );
    every_device_goes_while_the_stream_plays_on(&player, &graph);

    player
        .request(Command::SetForceGraphRate(true))?
        .wait_for(PATIENCE)?;

    a_device_comes_and_the_row_plays_on_there(&player, &graph);
    Ok(())
}

#[test]
fn a_renderer_restarted_onto_no_device_waits_for_one_rather_than_playing_nothing() -> Result<()> {
    let tree = Tree::new();
    let source = pcm(16, FRAMES);

    let path = tree.write("track.wav", &source.file);
    let block = BLOCK_FRAMES * frame_bytes(SampleFormat::S16);

    let (backend, graph) = FakeSink::new(vec![sink(&[SampleRate::HZ_44100], &[SampleFormat::S16])]);
    let backend = backend.holding_seconds_downstream();
    let config = EngineConfig {
        equaliser: equalised(vec![(1_000.0, 3.0, 1.0)]),
        ..config()
    };

    let player = once_surveyed(Player::with_backend(config, move |_| {
        Ok(Box::new(backend))
    })?);

    player.send(Command::Load {
        items: vec![track(&path, 1)],
        start_at: 0,
        autoplay: true,
    })?;
    wait_for(&player, playing, "the stream to open");
    play_until(
        &player,
        &graph,
        block,
        |_, graph| graph.played.len() >= block,
        "the first block to play",
    );
    every_device_goes_while_the_stream_plays_on(&player, &graph);

    player
        .request(Command::SetEqualisation(equalised(vec![(
            1_000.0, 6.0, 1.0,
        )])))?
        .wait_for(PATIENCE)?;

    assert_eq!(
        bound_to(&player),
        Some(SinkId::new(1)),
        "the equaliser rebound the row itself rather than owing the renderer a restart"
    );

    a_device_comes_and_the_row_plays_on_there(&player, &graph);
    Ok(())
}

#[test]
fn a_row_that_found_no_device_to_start_on_is_announced_once_it_plays() -> Result<()> {
    let tree = Tree::new();
    let source = pcm(16, 4_000);

    let first = tree.write("first.wav", &source.file);
    let second = tree.write(
        "second.wav",
        &sixteen_bit_stereo_at(48_000, source.file.clone()),
    );
    let (player, graph) = player(vec![sink(
        &[SampleRate::HZ_44100, SampleRate::HZ_48000],
        &[SampleFormat::S16],
    )])?;

    player.send(Command::Load {
        items: vec![track(&first, 1), track(&second, 2)],
        start_at: 0,
        autoplay: true,
    })?;
    wait_for(&player, playing, "the stream to open");

    {
        let mut held = graph.lock();

        held.sinks.clear();

        let removed = held
            .announce
            .as_ref()
            .map(|announce| announce.send(SinkChange::Removed(SinkId::new(1))));

        assert!(removed.is_some_and(|sent| sent.is_ok()));
    }

    wait_for(
        &player,
        |player| player.sinks().is_empty(),
        "the engine to see the device gone",
    );
    play_until(
        &player,
        &graph,
        BLOCK_FRAMES * frame_bytes(SampleFormat::S16),
        |player, _| {
            plays(player, 2)
                && player.state().playback == PlaybackState::Buffering
                && bound_to(player).is_none()
        },
        "the second row to wait for a device",
    );

    let before: Vec<Event> = player.events().try_iter().collect();

    assert!(
        !before
            .iter()
            .any(|event| matches!(event, Event::Failed { .. })),
        "no device was billed to the row: {before:?}"
    );

    announce(
        &graph,
        SinkInfo {
            id: SinkId::new(3),
            ..sink(
                &[SampleRate::HZ_44100, SampleRate::HZ_48000],
                &[SampleFormat::S16],
            )
        },
    );
    wait_for(
        &player,
        |player| playing(player) && bound_to(player) == Some(SinkId::new(3)),
        "the second row to play on the device that came",
    );

    let after: Vec<Event> = player.events().try_iter().collect();
    let second = TrackId::new(2).expect("a non-zero track id");

    assert!(
        before
            .iter()
            .chain(&after)
            .any(|event| matches!(event, Event::TrackStarted(started) if *started == second)),
        "the row played without ever being announced: {before:?} then {after:?}"
    );
    Ok(())
}

#[test]
fn a_stream_that_fails_to_open_parks_the_row_where_it_was_heard_not_where_it_was_decoded()
-> Result<()> {
    let tree = Tree::new();
    let source = pcm(16, FRAMES);

    let first = tree.write("first.wav", &source.file);
    let second = tree.write("second.wav", &source.file);
    let (player, graph) = player(vec![sink(&[SampleRate::HZ_44100], &[SampleFormat::S16])])?;

    player.send(Command::Load {
        items: vec![track(&first, 1), track(&second, 2)],
        start_at: 0,
        autoplay: true,
    })?;
    wait_for(&player, playing, "the stream to open");

    let block = BLOCK_FRAMES * frame_bytes(SampleFormat::S16);

    play_until(
        &player,
        &graph,
        block,
        |_, graph| graph.played.len() >= block,
        "the first block to play",
    );

    graph.lock().away = true;

    let _ = player.request(Command::Next)?.wait_for(PATIENCE);

    wait_for(
        &player,
        |player| plays(player, 2) && player.state().playback == PlaybackState::Buffering,
        "the second row to wait for the graph",
    );
    thread::sleep(A_SHORT_DOZE);

    assert_eq!(
        player.state().current.map(|track| track.position.get()),
        Some(0),
        "the row was parked past what had been heard"
    );

    let already_played = graph.lock().played.len();

    graph.lock().away = false;
    wait_for(
        &player,
        |player| playing(player) && plays(player, 2),
        "the second row to play once the graph is back",
    );
    play_until(
        &player,
        &graph,
        block,
        |_, graph| graph.played.len() >= already_played + block,
        "the second row to play on",
    );

    assert!(
        heard_as_faded_in(&graph.lock().played[already_played..], &source.stream),
        "the second row did not play from its first frame"
    );
    Ok(())
}

#[test]
fn a_stream_the_system_refuses_to_start_is_lost_like_one_that_failed() -> Result<()> {
    let (player, graph, _) =
        two_rows_playing_over(vec![sink(&[SampleRate::HZ_44100], &[SampleFormat::S16])])?;

    tell_the_stream(
        &graph,
        Vec::clear,
        StreamEvent::Refused {
            from: StreamState::Paused,
            op: resonate_audio::Operation::Start,
            status: -50,
        },
    );
    wait_for(
        &player,
        |player| player.state().playback == PlaybackState::Buffering && bound_to(player).is_none(),
        "the row to wait for a device",
    );

    neither_failed_nor_finished(&player);
    Ok(())
}

#[test]
fn a_device_announced_while_the_survey_is_out_still_binds_the_row_waiting_for_one() -> Result<()> {
    let (player, graph, _) =
        two_rows_playing_over(vec![sink(&[SampleRate::HZ_44100], &[SampleFormat::S16])])?;

    fail_the_stream_as_the_graph_becomes(&graph, Vec::clear);
    wait_for(
        &player,
        |player| player.state().playback == PlaybackState::Buffering && bound_to(player).is_none(),
        "the row to wait for a device",
    );

    let (open_the_gate, gate) = unbounded::<()>();

    graph.lock().survey_gate = Some(gate);

    let asked = graph.lock().enumerations;

    announce(
        &graph,
        SinkInfo {
            id: SinkId::new(3),
            ..sink(&[SampleRate::HZ_44100], &[SampleFormat::S16])
        },
    );
    wait_for(
        &player,
        |_| graph.lock().enumerations > asked,
        "the survey to be asked about the device that appeared",
    );
    announce(
        &graph,
        SinkInfo {
            id: SinkId::new(4),
            ..sink(&[SampleRate::HZ_44100], &[SampleFormat::S16])
        },
    );
    thread::sleep(A_SHORT_DOZE);

    drop(open_the_gate);
    wait_for(
        &player,
        |player| playing(player) && bound_to(player).is_some(),
        "the row to play on a device the surveys found",
    );
    neither_failed_nor_finished(&player);
    Ok(())
}

#[test]
fn a_setting_changed_while_the_row_waits_for_a_device_keeps_where_it_was_heard() -> Result<()> {
    for survey_answered_first in [true, false] {
        a_setting_is_kept_and_answered_ok_while_the_row_waits(survey_answered_first)?;
    }
    Ok(())
}

fn a_setting_is_kept_and_answered_ok_while_the_row_waits(
    survey_answered_first: bool,
) -> Result<()> {
    let (player, graph, source) =
        two_rows_playing_over(vec![sink(&[SampleRate::HZ_44100], &[SampleFormat::S16])])?;
    let block = BLOCK_FRAMES * frame_bytes(SampleFormat::S16);

    play_until(
        &player,
        &graph,
        block,
        |_, graph| graph.played.len() >= block,
        "the first block to play",
    );

    let (open_the_gate, gate) = unbounded::<()>();
    let surveyed = graph.lock().enumerations;

    if !survey_answered_first {
        graph.lock().survey_gate = Some(gate);
    }

    fail_the_stream_as_the_graph_becomes(&graph, Vec::clear);
    wait_for(
        &player,
        |player| player.state().playback == PlaybackState::Buffering && bound_to(player).is_none(),
        "the row to wait for a device",
    );
    wait_for(
        &player,
        |_| graph.lock().enumerations > surveyed,
        "the survey to be asked after the device went",
    );

    if survey_answered_first {
        thread::sleep(A_SHORT_DOZE);
    }

    let waiting_at = player.state().current.map(|current| current.position);
    let deeper = Duration::from_millis(200);

    let forced = player
        .request(Command::SetForceGraphRate(false))?
        .wait_for(PATIENCE);
    let deepened = player
        .request(Command::SetBuffer(deeper))?
        .wait_for(PATIENCE);

    assert!(
        forced.is_ok(),
        "the forced graph rate was answered {forced:?} (survey answered first: {survey_answered_first})"
    );
    assert!(
        deepened.is_ok(),
        "the buffer was answered {deepened:?} (survey answered first: {survey_answered_first})"
    );

    let settings = player.output_settings();

    assert!(
        !settings.force_graph_rate,
        "the forced graph rate was dropped"
    );
    assert_eq!(settings.buffer, deeper, "the buffer was dropped");
    assert_eq!(
        player.state().current.map(|current| current.position),
        waiting_at,
        "a setting moved the waiting row on"
    );

    drop(open_the_gate);
    announce(
        &graph,
        SinkInfo {
            id: SinkId::new(3),
            ..sink(&[SampleRate::HZ_44100], &[SampleFormat::S16])
        },
    );
    wait_for(
        &player,
        |player| playing(player) && bound_to(player) == Some(SinkId::new(3)),
        "the row to play on the device that came",
    );

    let heard = graph.lock().played.len();

    play_until(
        &player,
        &graph,
        block,
        |_, graph| graph.played.len() >= heard + block,
        "the row to play on",
    );

    assert!(
        heard_as_faded_in(&graph.lock().played, &source.stream),
        "the row played on from further than where it was heard"
    );
    Ok(())
}

#[test]
fn a_queued_row_whose_file_was_moved_is_reached_where_it_went() -> Result<()> {
    let tree = Tree::new();
    let source = pcm(16, FRAMES);

    let first = tree.write("first.wav", &source.file);
    let second = tree.write("second.wav", &source.file);
    let filed = tree.root.join("filed.wav");
    let (player, _graph) = player(vec![sink(&[SampleRate::HZ_44100], &[SampleFormat::S16])])?;

    player.send(Command::Load {
        items: vec![track(&first, 1), track(&second, 2)],
        start_at: 0,
        autoplay: true,
    })?;
    wait_for(&player, playing, "the stream to open");

    std::fs::rename(&second, &filed).expect("the file moves");
    player
        .request(Command::Relocate(vec![(
            MediaLocation::local(&second),
            MediaLocation::local(&filed),
        )]))?
        .wait_for(PATIENCE)?;

    assert_eq!(
        player.queued().rows[1].location,
        MediaLocation::local(&filed),
        "the queue kept the path the file left"
    );

    player.request(Command::Next)?.wait_for(PATIENCE)?;
    wait_for(
        &player,
        |player| playing(player) && plays(player, 2),
        "the moved row to play",
    );

    assert!(
        !player
            .events()
            .try_iter()
            .any(|event| matches!(event, Event::Failed { .. })),
        "the moved row failed"
    );
    Ok(())
}

#[test]
fn a_playing_row_whose_file_was_moved_is_heard_as_the_row_it_became() -> Result<()> {
    const PULLED: usize = 256;

    let tree = Tree::new();
    let path = tree.write("playing.wav", &pcm(16, FRAMES).file);
    let filed = tree.root.join("filed.wav");
    let frame = frame_bytes(SampleFormat::S16);
    let left = track(&path, 1);
    let landed = track(&filed, 1);

    let (player, graph) = player(vec![sink(&[SampleRate::HZ_44100], &[SampleFormat::S16])])?;

    player.send(Command::Load {
        items: vec![left.clone()],
        start_at: 0,
        autoplay: true,
    })?;
    wait_for(&player, playing, "the stream to open");

    let start = Moment::now();
    let pull = |pulled: usize| {
        graph.lock().pull_heard(
            PULLED * frame,
            start.after_frames((pulled * PULLED) as f64, SampleRate::HZ_44100),
        );
    };

    pull(0);
    wait_for(
        &player,
        |player| player.heard_at().is_some(),
        "the stream to be heard",
    );

    let before = player.heard_at().map(|heard| heard.row);

    fs::rename(&path, &filed).expect("the file moves");
    player
        .request(Command::Relocate(vec![(
            left.location.clone(),
            landed.location.clone(),
        )]))?
        .wait_for(PATIENCE)?;
    pull(1);
    wait_for(
        &player,
        |player| {
            player
                .heard_at()
                .is_some_and(|heard| heard.row == stamp_of([&landed]))
        },
        "the moved row to be heard as the row the queue now holds",
    );

    assert_eq!(before, Some(stamp_of([&left])));
    Ok(())
}

#[test]
fn a_row_opening_while_its_file_is_moved_lands_where_the_file_went() -> Result<()> {
    const PULLED: usize = 256;

    let named = SourceId::new("gated").expect("a lowercase name");
    let open = Arc::new(AtomicBool::new(false));

    let sources = Sources::local().and(Arc::new(Gated {
        source: named.clone(),
        bytes: pcm(16, FRAMES).file,
        open: Arc::clone(&open),
    }));
    let frame = frame_bytes(SampleFormat::S16);
    let left = QueueItem {
        id: TrackId::new(1).expect("a non-zero track id"),
        location: MediaLocation::new(named.clone(), "refused"),
        span: None,
    };
    let landed = QueueItem {
        location: MediaLocation::new(named, "filed.wav"),
        ..left.clone()
    };

    let (player, graph) = player_over(
        vec![sink(&[SampleRate::HZ_44100], &[SampleFormat::S16])],
        Arc::new(sources),
    )?;

    player.send(Command::Load {
        items: vec![left.clone()],
        start_at: 0,
        autoplay: true,
    })?;
    player
        .request(Command::Relocate(vec![(
            left.location.clone(),
            landed.location.clone(),
        )]))?
        .wait_for(PATIENCE)?;
    open.store(true, Ordering::Release);
    wait_for(&player, playing, "the moved row to open where it went");
    graph.lock().pull_heard(PULLED * frame, Moment::now());
    wait_for(
        &player,
        |player| player.heard_at().is_some(),
        "the stream to be heard",
    );

    assert_eq!(
        player.heard_at().map(|heard| heard.row),
        Some(stamp_of([&landed]))
    );
    assert!(
        !player
            .events()
            .try_iter()
            .any(|event| matches!(event, Event::Failed { .. })),
        "the row opening as it moved failed at the place it left"
    );
    Ok(())
}

#[test]
fn an_edit_made_against_a_queue_another_client_changed_is_refused_and_touches_nothing() -> Result<()>
{
    let tree = Tree::new();
    let source = pcm(16, FRAMES);

    let rows: Vec<QueueItem> = (1..=3)
        .map(|id| track(&tree.write(&format!("{id}.wav"), &source.file), id))
        .collect();
    let added = tree.write("added.wav", &source.file);

    let (player, _graph) = player(vec![sink(&[SampleRate::HZ_44100], &[SampleFormat::S16])])?;

    player.send(Command::Load {
        items: rows,
        start_at: 0,
        autoplay: false,
    })?;
    wait_for(
        &player,
        |player| player.queue().len() == 3,
        "the queue to load",
    );

    let seen = player.queued().revision;

    player
        .request(Command::Insert {
            items: vec![track(&added, 90)],
            at: Placement::At(0),
            play: false,
        })?
        .wait_for(PATIENCE)?;
    wait_for(
        &player,
        |player| player.queue().len() == 4,
        "the insert to land",
    );

    let refused = player
        .request_if_the_queue_is_still(seen, Command::Remove(Span::one(0)))?
        .wait_for(PATIENCE);

    assert!(
        matches!(refused, Err(EngineError::QueueChanged { seen: held, .. }) if held == seen),
        "{refused:?}"
    );
    assert_eq!(player.queue().len(), 4, "the stale removal took a row");
    assert_eq!(player.queue().first().map(|item| item.id.get()), Some(90));
    assert_eq!(
        refused.map_err(|error| error.cause()),
        Err(Cause::QueueMoved)
    );

    let now = player.queued().revision;

    player
        .request_if_the_queue_is_still(now, Command::Remove(Span::one(0)))?
        .wait_for(PATIENCE)?;
    wait_for(
        &player,
        |player| player.queue().len() == 3,
        "the removal to land",
    );

    assert_eq!(player.queue().first().map(|item| item.id.get()), Some(1));
    Ok(())
}

#[test]
fn clearing_keeps_the_playing_row_whichever_row_that_is_when_the_command_lands() -> Result<()> {
    let tree = Tree::new();
    let source = pcm(16, FRAMES);

    let rows: Vec<QueueItem> = (1..=4)
        .map(|id| track(&tree.write(&format!("{id}.wav"), &source.file), id))
        .collect();

    let (player, _graph) = player(vec![sink(&[SampleRate::HZ_44100], &[SampleFormat::S16])])?;

    player.send(Command::Load {
        items: rows,
        start_at: 2,
        autoplay: true,
    })?;
    wait_for(&player, playing, "the third row to play");

    player.request(Command::Clear)?.wait_for(PATIENCE)?;
    wait_for(
        &player,
        |player| player.queue().len() == 1,
        "the clearing to publish",
    );

    assert_eq!(player.queue().first().map(|item| item.id.get()), Some(3));
    assert!(playing(&player), "the playing row stopped");

    player.request(Command::Clear)?.wait_for(PATIENCE)?;

    assert_eq!(player.queue().len(), 1, "a lone row was cleared");
    Ok(())
}

#[test]
fn removing_the_playing_row_under_repeat_plays_what_slides_in_and_keeps_repeating() -> Result<()> {
    let tree = Tree::new();
    let source = pcm(16, FRAMES);

    let rows: Vec<QueueItem> = (1..=3)
        .map(|id| track(&tree.write(&format!("{id}.wav"), &source.file), id))
        .collect();

    let (player, _graph) = player(vec![sink(&[SampleRate::HZ_44100], &[SampleFormat::S16])])?;

    player.send(Command::Load {
        items: rows,
        start_at: 0,
        autoplay: true,
    })?;
    wait_for(&player, playing, "the first row to play");
    player
        .request(Command::SetRepeat(RepeatMode::Track))?
        .wait_for(PATIENCE)?;

    player
        .request(Command::Remove(Span::one(0)))?
        .wait_for(PATIENCE)?;
    wait_for(
        &player,
        |player| playing(player) && plays(player, 2),
        "the row that slid into place to play",
    );

    assert_eq!(player.queue().len(), 2);
    assert_eq!(player.state().repeat, RepeatMode::Track);
    assert_eq!(player.state().queue_position, Some(0));

    player
        .request(Command::Remove(Span::one(0)))?
        .wait_for(PATIENCE)?;
    wait_for(
        &player,
        |player| playing(player) && plays(player, 3),
        "the last row to take over",
    );

    player
        .request(Command::Remove(Span::one(0)))?
        .wait_for(PATIENCE)?;
    wait_for(
        &player,
        |player| player.queue().is_empty() && player.state().current.is_none(),
        "an emptied queue to leave nothing playing",
    );

    assert_ne!(player.state().playback, PlaybackState::Playing);
    Ok(())
}

#[test]
fn a_pause_survives_the_track_changing_under_it() -> Result<()> {
    let tree = Tree::new();
    let source = pcm(16, FRAMES);

    let first = tree.write("first.wav", &source.file);
    let second = tree.write("second.wav", &source.file);
    let third = tree.write("third.wav", &source.file);

    let (player, graph) = player(vec![sink(&[SampleRate::HZ_44100], &[SampleFormat::S16])])?;

    player.send(Command::Load {
        items: vec![track(&first, 1), track(&second, 2), track(&third, 3)],
        start_at: 0,
        autoplay: true,
    })?;
    wait_for(&player, playing, "the first row to play");

    player.request(Command::Pause)?.wait_for(PATIENCE)?;
    wait_for(&player, paused, "the transport to pause");

    player
        .request(Command::Remove(Span::one(0)))?
        .wait_for(PATIENCE)?;
    wait_for(
        &player,
        |player| paused(player) && plays(player, 2),
        "the row that slid into place to be loaded, still paused",
    );

    assert!(
        !graph.lock().active,
        "removing the playing row started the graph"
    );

    player.request(Command::Next)?.wait_for(PATIENCE)?;
    wait_for(
        &player,
        |player| paused(player) && plays(player, 3),
        "the next row to be loaded, still paused",
    );

    assert!(!graph.lock().active, "skipping a row started the graph");

    player.request(Command::Play)?.wait_for(PATIENCE)?;
    wait_for(
        &player,
        playing,
        "the transport to resume where it was asked to",
    );
    Ok(())
}

#[test]
fn a_run_of_paused_skips_binds_nothing_until_the_transport_is_asked_to_play() -> Result<()> {
    let tree = Tree::new();
    let source = pcm(16, FRAMES);

    let first = tree.write("first.wav", &source.file);
    let second = tree.write("second.wav", &source.file);
    let third = tree.write("third.wav", &source.file);

    let (player, graph) = player(vec![sink(&[SampleRate::HZ_44100], &[SampleFormat::S16])])?;

    player.send(Command::Load {
        items: vec![track(&first, 1), track(&second, 2), track(&third, 3)],
        start_at: 0,
        autoplay: true,
    })?;
    wait_for(&player, playing, "the first row to play");

    assert_eq!(graph.lock().opens, 1);

    player.request(Command::Pause)?.wait_for(PATIENCE)?;
    wait_for(&player, paused, "the transport to pause");

    for row in [2, 3] {
        player.request(Command::Next)?.wait_for(PATIENCE)?;
        wait_for(
            &player,
            |player| paused(player) && plays(player, row),
            "the skipped row to be loaded, still paused",
        );

        assert!(
            player.state().output.is_none(),
            "a paused skip bound the row to a sink"
        );
    }

    assert_eq!(
        graph.lock().opens,
        1,
        "a paused skip opened a stream nothing would be heard through"
    );
    assert_eq!(
        graph.lock().closes,
        1,
        "the stream the pause was holding was not given back on the first skip"
    );

    player.request(Command::Play)?.wait_for(PATIENCE)?;
    wait_for(&player, playing, "the row the skips landed on to play");

    assert!(
        plays(&player, 3),
        "playing after a run of paused skips played a different row"
    );
    assert_eq!(
        graph.lock().opens,
        2,
        "playing did not bind the row the skips landed on"
    );
    Ok(())
}

#[test]
fn a_stream_the_graph_runs_at_another_rate_is_not_called_bit_perfect() -> Result<()> {
    let tree = Tree::new();
    let source = pcm(16, FRAMES);

    let path = tree.write("track.wav", &source.file);

    let (player, graph) = player(vec![sink(
        &[SampleRate::HZ_48000, SampleRate::HZ_44100],
        &[SampleFormat::S16],
    )])?;

    player.send(Command::Load {
        items: vec![track(&path, 1)],
        start_at: 0,
        autoplay: true,
    })?;
    wait_for(
        &player,
        playing,
        "the stream to open at the file's own rate",
    );

    assert_eq!(
        player.state().output.map(|output| output.mode),
        Some(OutputMode::BitPerfect)
    );

    let clock = graph.lock().clock.clone().expect("an open stream's clock");

    clock.note(ticking_at(48_000), SampleRate::HZ_44100);
    play_until(
        &player,
        &graph,
        BLOCK_FRAMES * 4,
        |player, _| {
            player
                .state()
                .output
                .is_some_and(|output| output.mode == OutputMode::Converted)
        },
        "the chip to say the graph converts the stream",
    );

    let status = player.state().output.expect("an output status");

    assert!(status.converted_by_the_graph());
    assert_eq!(status.graph_rate, Some(SampleRate::HZ_48000));

    clock.note(ticking_at(44_100), SampleRate::HZ_44100);
    play_until(
        &player,
        &graph,
        BLOCK_FRAMES * 4,
        |player, _| {
            player
                .state()
                .output
                .is_some_and(|output| output.mode == OutputMode::BitPerfect)
        },
        "the chip to say bit-perfect once the graph runs at the stream's rate",
    );
    Ok(())
}

#[test]
fn a_stream_another_client_turned_or_muted_is_not_called_bit_perfect_until_it_is_whole_again()
-> Result<()> {
    let tree = Tree::new();
    let source = pcm(16, FRAMES);

    let path = tree.write("track.wav", &source.file);
    let (player, graph) = player(vec![sink(&[SampleRate::HZ_44100], &[SampleFormat::S16])])?;

    player.send(Command::Load {
        items: vec![track(&path, 1)],
        start_at: 0,
        autoplay: true,
    })?;
    wait_for(&player, playing, "the stream to open");

    let heard_as = |mode: OutputMode| {
        move |player: &Player| {
            player
                .state()
                .output
                .is_some_and(|output| output.mode == mode)
        }
    };

    for volume in [StreamVolume::Scaled, StreamVolume::Muted] {
        tell_the_stream(&graph, |_| {}, StreamEvent::VolumeChanged(volume));
        wait_for(
            &player,
            |player| {
                player
                    .state()
                    .output
                    .is_some_and(|output| output.stream_volume == volume)
            },
            "the engine to hear the stream's own volume",
        );

        let status = player.state().output.expect("an output status");

        assert!(status.scaled_by_the_stream());
        assert_eq!(status.mode, OutputMode::Converted);
        assert_eq!(graph.lock().opens, 1, "the stream's own volume reopened it");
    }

    tell_the_stream(
        &graph,
        |_| {},
        StreamEvent::VolumeChanged(StreamVolume::Unity),
    );
    wait_for(
        &player,
        heard_as(OutputMode::BitPerfect),
        "the chip to say bit-perfect once the stream is back at unity",
    );
    Ok(())
}

fn ticking_at(hz: u32) -> GraphTime {
    GraphTime {
        delay: 0,
        buffered: 0,
        queued: 0,
        tick: Ratio {
            numer: NonZeroU32::MIN,
            denom: NonZeroU32::new(hz).expect("a graph rate"),
        },
    }
}

#[test]
fn following_the_graph_rate_resamples_where_matching_the_file_would_not() -> Result<()> {
    let tree = Tree::new();
    let source = pcm(16, FRAMES);

    let path = tree.write("track.wav", &source.file);

    let (player, graph) = player(vec![sink(
        &[SampleRate::HZ_48000, SampleRate::HZ_44100],
        &[SampleFormat::S16],
    )])?;

    player.send(Command::Load {
        items: vec![track(&path, 1)],
        start_at: 0,
        autoplay: true,
    })?;
    wait_for(
        &player,
        playing,
        "the stream to open at the file's own rate",
    );

    let matched = player.state().output.expect("a stream is open");

    assert_eq!(matched.negotiated.rate, SampleRate::HZ_44100);
    assert_eq!(matched.mode, OutputMode::BitPerfect);

    player
        .request(Command::SetBitPerfect(false))?
        .wait_for(PATIENCE)?;
    wait_for(
        &player,
        |player| {
            player
                .state()
                .output
                .is_some_and(|output| output.negotiated.rate == SampleRate::HZ_48000)
                && graph.lock().opens == 2
        },
        "the stream to reopen at the rate the graph is already running",
    );

    assert_eq!(
        player.state().output.map(|output| output.mode),
        Some(OutputMode::Converted),
        "following the graph left the stream unconverted"
    );
    assert!(!player.output_settings().prefer_bit_perfect);
    assert_eq!(graph.lock().opens, 2);
    Ok(())
}

#[test]
fn a_setting_that_leaves_the_stream_as_it_was_does_not_reopen_it() -> Result<()> {
    let tree = Tree::new();
    let source = pcm(16, FRAMES);

    let path = tree.write("track.wav", &source.file);

    let (player, graph) = player(vec![sink(&[SampleRate::HZ_44100], &[SampleFormat::S16])])?;

    player.send(Command::Load {
        items: vec![track(&path, 1)],
        start_at: 0,
        autoplay: true,
    })?;
    wait_for(&player, playing, "the stream to open");

    answered(&player, Command::SetDop(!config().dop))?;
    answered(&player, Command::SetBitPerfect(false))?;
    answered(&player, Command::SetBuffer(Duration::from_millis(1)))?;
    answered(&player, Command::SetBuffer(Duration::from_millis(2)))?;

    assert_eq!(
        graph.lock().opens,
        1,
        "a setting that asked for the same stream reopened it"
    );
    assert!(playing(&player));
    assert_eq!(
        player.state().output.map(|output| output.mode),
        Some(OutputMode::BitPerfect)
    );
    Ok(())
}

#[test]
fn choosing_the_bound_device_or_a_setting_the_plan_does_not_read_leaves_the_stream_open()
-> Result<()> {
    let tree = Tree::new();
    let source = pcm(16, FRAMES);

    let path = tree.write("track.wav", &source.file);
    let device = sink(&[SampleRate::HZ_44100], &[SampleFormat::S16]);
    let bound = device.name.clone();

    let (player, graph) = player(vec![device])?;

    player.send(Command::Load {
        items: vec![track(&path, 1)],
        start_at: 0,
        autoplay: true,
    })?;
    wait_for(&player, playing, "the stream to open");

    answered(&player, Command::SetSink(Some(bound)))?;
    answered(&player, Command::SetSink(None))?;
    answered(&player, Command::SetQuality(Quality::LowLatency))?;
    answered(&player, Command::SetFilterPhase(FilterPhase::Minimum))?;
    answered(&player, Command::SetDither(DitherKind::Rectangular))?;
    answered(&player, Command::SetRestoration(Restoration::Extend))?;
    answered(&player, Command::SetNoiseShaping(NoiseShaping::Lipshitz))?;
    answered(&player, Command::SetConvolution(None))?;
    answered(&player, Command::SetChannelFold(ChannelFold::Stereo))?;
    thread::sleep(A_SHORT_DOZE);

    assert_eq!(
        graph.lock().opens,
        1,
        "a setting the open plan does not read reopened the stream"
    );
    assert!(playing(&player));
    assert_eq!(
        player.state().output.map(|output| output.mode),
        Some(OutputMode::BitPerfect)
    );
    Ok(())
}

#[test]
fn changing_the_quality_a_resampled_track_is_converted_at_reopens_its_stream() -> Result<()> {
    let tree = Tree::new();
    let source = pcm(16, FRAMES);

    let path = tree.write("track.wav", &source.file);

    let (player, graph) = player(vec![sink(&[SampleRate::HZ_48000], &[SampleFormat::S32])])?;

    player.send(Command::Load {
        items: vec![track(&path, 1)],
        start_at: 0,
        autoplay: true,
    })?;
    wait_for(&player, playing, "the stream to open");

    answered(&player, Command::SetQuality(Quality::LowLatency))?;
    play_until(
        &player,
        &graph,
        BLOCK_FRAMES * frame_bytes(SampleFormat::S32),
        |_, graph| graph.opens == 2,
        "the stream to reopen around the faster resampler",
    );
    Ok(())
}

#[test]
fn leaving_the_graph_rate_to_the_daemon_stops_the_stream_asking_for_it() -> Result<()> {
    let tree = Tree::new();
    let source = pcm(16, FRAMES);

    let path = tree.write("track.wav", &source.file);

    let (player, graph) = player(vec![sink(&[SampleRate::HZ_44100], &[SampleFormat::S16])])?;

    player.send(Command::Load {
        items: vec![track(&path, 1)],
        start_at: 0,
        autoplay: true,
    })?;
    wait_for(&player, playing, "the stream to open");

    assert_eq!(
        graph
            .lock()
            .requests
            .last()
            .map(|request| request.force_graph_rate),
        Some(true),
        "the first stream did not ask the graph to switch"
    );

    player
        .request(Command::SetForceGraphRate(false))?
        .wait_for(PATIENCE)?;
    wait_for(
        &player,
        |player| !player.output_settings().force_graph_rate && graph.lock().opens == 2,
        "the stream to reopen without asking for the graph's rate",
    );

    assert_eq!(
        graph
            .lock()
            .requests
            .last()
            .map(|request| request.force_graph_rate),
        Some(false)
    );
    Ok(())
}

#[test]
fn setting_the_buffer_reopens_the_stream_around_the_new_depth() -> Result<()> {
    let tree = Tree::new();
    let source = pcm(16, FRAMES);

    let path = tree.write("track.wav", &source.file);
    let deeper = Duration::from_millis(250);

    let (player, graph) = player(vec![sink(&[SampleRate::HZ_44100], &[SampleFormat::S16])])?;

    player.send(Command::Load {
        items: vec![track(&path, 1)],
        start_at: 0,
        autoplay: true,
    })?;
    wait_for(&player, playing, "the stream to open");

    assert_eq!(player.output_settings().buffer, config().buffer);

    player
        .request(Command::SetBuffer(deeper))?
        .wait_for(PATIENCE)?;
    wait_for(
        &player,
        |player| player.output_settings().buffer == deeper && graph.lock().opens == 2,
        "the stream to reopen around the deeper buffer",
    );

    wait_for(
        &player,
        playing,
        "the transport to play on once the deeper stream opened",
    );
    Ok(())
}

#[test]
fn a_buffer_moved_mid_track_reshapes_the_stream_and_plays_on_from_where_it_was_heard() -> Result<()>
{
    let tree = Tree::new();
    let source = pcm(16, FRAMES);

    let path = tree.write("track.wav", &source.file);
    let stride = frame_bytes(SampleFormat::S16);
    let deeper = Duration::from_millis(250);

    let (player, graph) = reshaping_player(
        vec![sink(&[SampleRate::HZ_44100], &[SampleFormat::S16])],
        Reshaping::Settled,
    )?;

    player.send(Command::Load {
        items: vec![track(&path, 1)],
        start_at: 0,
        autoplay: true,
    })?;
    wait_for(&player, playing, "the stream to open");
    play_until(
        &player,
        &graph,
        BLOCK_FRAMES * stride,
        |_, graph| graph.played.len() >= 4 * BLOCK_FRAMES * stride,
        "the first blocks to play",
    );

    let heard = graph.lock().played.len();

    player
        .request(Command::SetBuffer(deeper))?
        .wait_for(PATIENCE)?;

    let tail = source.stream.split_at(heard).1;

    play_until(
        &player,
        &graph,
        BLOCK_FRAMES * stride,
        |_, graph| {
            graph.reshapes == 1
                && graph
                    .played
                    .len()
                    .checked_sub(tail.len())
                    .is_some_and(|from| {
                        from >= heard && heard_as_faded_in(&graph.played[from..], tail)
                    })
        },
        "the reshaped stream to play the track on from where it was heard",
    );

    let graph = graph.lock();

    assert_eq!(graph.opens, 1, "a deeper buffer reopened the stream");
    assert_eq!(graph.closes, 0, "a deeper buffer closed the stream");
    assert_eq!(
        graph.requests.last().map(|request| request.spec),
        graph.requests.first().map(|request| request.spec),
        "a deeper buffer moved the stream's format"
    );
    assert_eq!(player.output_settings().buffer, deeper);
    Ok(())
}

#[test]
fn a_device_chosen_mid_track_opens_a_stream_on_it_rather_than_reshaping_the_one_held() -> Result<()>
{
    let tree = Tree::new();
    let path = tree.write("track.wav", &pcm(16, FRAMES).file);

    let (player, graph) = reshaping_player(
        vec![sink(&[SampleRate::HZ_44100], &[SampleFormat::S16])],
        Reshaping::Settled,
    )?;

    player.send(Command::Load {
        items: vec![track(&path, 1)],
        start_at: 0,
        autoplay: true,
    })?;
    wait_for(&player, playing, "the stream to open");
    announce(&graph, arriving());
    wait_for(
        &player,
        |player| player.sinks().len() == 2,
        "the second device to be listed",
    );

    player
        .request(Command::SetSink(Some(arriving().name)))?
        .wait_for(PATIENCE)?;
    wait_for(
        &player,
        |_| graph.lock().opens == 2,
        "a stream to open on the device chosen",
    );

    let graph = graph.lock();

    assert_eq!(
        graph.reshapes, 0,
        "the stream on one device was reshaped onto another"
    );
    assert_eq!(graph.closes, 1);
    assert_eq!(
        graph.requests.last().and_then(|request| request.target),
        Some(arriving().id)
    );
    Ok(())
}

#[test]
fn a_queue_that_runs_out_finishes_every_track_then_stops() -> Result<()> {
    let tree = Tree::new();
    let source = pcm(16, 4_000);

    let first = tree.write("first.wav", &source.file);
    let second = tree.write("second.wav", &source.file);

    let (player, graph) = player(vec![sink(&[SampleRate::HZ_44100], &[SampleFormat::S16])])?;

    player.send(Command::Load {
        items: vec![track(&first, 1), track(&second, 2)],
        start_at: 0,
        autoplay: true,
    })?;

    play_until(
        &player,
        &graph,
        BLOCK_FRAMES * frame_bytes(SampleFormat::S16),
        |player, _| player.state().playback == PlaybackState::Stopped,
        "the queue to run out",
    );

    let mut started = Vec::new();
    let mut finished = Vec::new();
    let mut ended = false;

    for event in player.events().try_iter() {
        match event {
            Event::TrackStarted(id) => started.push(id.get()),
            Event::TrackFinished(id) => finished.push(id.get()),
            Event::QueueFinished => ended = true,
            Event::Failed { error, .. } => panic!("playback failed: {error}"),
            _ => {}
        }
    }

    assert_eq!(started, [1, 2]);
    assert_eq!(finished, [1, 2]);
    assert!(ended, "the queue never reported itself finished");
    assert_eq!(
        graph.lock().played.len(),
        source.stream.len() * 2,
        "both tracks did not reach the graph in full"
    );
    Ok(())
}

#[test]
fn rows_of_one_format_play_on_through_one_stream_with_no_drain_and_not_a_frame_between_them()
-> Result<()> {
    const ENTERING_LEVEL: i16 = 1_234;

    let tree = Tree::new();
    let leaving = pcm(16, FRAMES);

    let first = tree.write("first.wav", &leaving.file);
    let second = tree.write("second.wav", &steady(ENTERING_LEVEL, FRAMES));
    let third = tree.write("third.wav", &leaving.file);
    let mut heard = leaving.stream.clone();

    heard.extend((0..FRAMES * usize::from(CHANNELS)).flat_map(|_| ENTERING_LEVEL.to_le_bytes()));

    let (player, graph) = player_with_tail(
        vec![sink(&[SampleRate::HZ_44100], &[SampleFormat::S16])],
        0,
        true,
    )?;

    player.send(Command::Load {
        items: vec![track(&first, 1), track(&second, 2), track(&third, 3)],
        start_at: 0,
        autoplay: true,
    })?;
    play_until(
        &player,
        &graph,
        BLOCK_FRAMES * frame_bytes(SampleFormat::S16),
        |_, graph| graph.played.len() >= heard.len(),
        "two rows to reach the graph",
    );

    let graph = graph.lock();

    assert!(
        graph.played[..heard.len()] == heard[..],
        "the rows did not reach the graph back to back, frame for frame"
    );
    assert_eq!(graph.opens, 1, "the second row opened a stream of its own");
    assert_eq!(graph.closes, 0, "the stream was closed between the rows");
    assert_eq!(
        graph.drains, 0,
        "the graph was asked to drain between the rows"
    );
    Ok(())
}

#[test]
fn a_row_heard_on_without_a_gap_is_announced_as_the_graph_reaches_it_not_as_it_is_written()
-> Result<()> {
    let tree = Tree::new();
    let source = pcm(16, FRAMES);

    let first = tree.write("first.wav", &source.file);
    let second = tree.write("second.wav", &source.file);
    let boundary = source.stream.len();

    let (player, graph) = player(vec![sink(&[SampleRate::HZ_44100], &[SampleFormat::S16])])?;

    player.send(Command::Load {
        items: vec![track(&first, 1), track(&second, 2)],
        start_at: 0,
        autoplay: true,
    })?;

    let mut finished_at = None;
    let mut started_at = None;
    let mut published_early = None;

    play_until(
        &player,
        &graph,
        SHORT_PULL_FRAMES * frame_bytes(SampleFormat::S16),
        |player, graph| {
            for event in player.events().try_iter() {
                match event {
                    Event::TrackFinished(id) if id.get() == 1 => {
                        finished_at = Some(graph.played.len());
                    }

                    Event::TrackStarted(id) if id.get() == 2 => {
                        started_at = Some(graph.played.len());
                    }

                    Event::Failed { error, .. } => panic!("playback failed: {error}"),
                    _ => {}
                }
            }

            if graph.played.len() < boundary && plays(player, 2) {
                published_early = Some(graph.played.len());
            }
            started_at.is_some()
        },
        "the second row to be announced",
    );

    assert_eq!(
        published_early, None,
        "the second row was published before the graph reached it"
    );
    assert!(
        finished_at.is_some_and(|at| at >= boundary),
        "the first row was finished at {finished_at:?} of {boundary} bytes"
    );
    assert!(
        started_at.is_some_and(|at| at >= boundary),
        "the second row was started at {started_at:?} of {boundary} bytes"
    );
    assert_eq!(graph.lock().opens, 1);
    assert_eq!(player.state().queue_position, Some(1));
    Ok(())
}

const BROKEN_THIS_FAR_BEFORE_THE_BOUNDARY: usize = 3_000;

#[test]
fn a_row_failing_just_after_a_gapless_handover_lets_the_leaving_tail_play_out_whole() -> Result<()>
{
    let tree = Tree::new();
    let source = pcm(16, FRAMES);

    let first = tree.write("first.wav", &source.file);
    let boundary = source.stream.len();
    let named = SourceId::new("breaking").expect("a lowercase name");
    let broken = Arc::new(AtomicBool::new(false));

    let sources = Sources::local().and(Arc::new(Breaking {
        source: named.clone(),
        bytes: source.file.clone(),
        broken: Arc::clone(&broken),
        reads_allowed: usize::MAX,
    }));
    let breaks_at = boundary - BROKEN_THIS_FAR_BEFORE_THE_BOUNDARY * frame_bytes(SampleFormat::S16);

    let (player, graph) = player_over(
        vec![sink(&[SampleRate::HZ_44100], &[SampleFormat::S16])],
        Arc::new(sources),
    )?;

    player.send(Command::Load {
        items: vec![
            track(&first, 1),
            QueueItem {
                id: TrackId::new(2).expect("a non-zero track id"),
                location: MediaLocation::new(named, "second.wav"),
                span: None,
            },
        ],
        start_at: 0,
        autoplay: true,
    })?;

    let mut finished_at = None;
    let mut failed_at = None;

    play_until(
        &player,
        &graph,
        SHORT_PULL_FRAMES * frame_bytes(SampleFormat::S16),
        |player, graph| {
            if graph.played.len() >= breaks_at {
                broken.store(true, Ordering::Release);
            }

            for event in player.events().try_iter() {
                match event {
                    Event::TrackFinished(id) if id.get() == 1 => {
                        finished_at = Some(graph.played.len());
                    }

                    Event::Failed { track, .. } if track.get() == 2 => {
                        failed_at = Some(graph.played.len());
                    }

                    _ => {}
                }
            }
            failed_at.is_some()
        },
        "the row that breaks to fail and the first row's tail to play",
    );

    let played = graph.lock().played.clone();

    assert!(
        played.get(..boundary) == Some(&source.stream[..]),
        "the first row's tail was not heard whole before the failing row was passed over"
    );
    assert!(
        finished_at.is_some_and(|at| at >= boundary),
        "the first row was finished at {finished_at:?} of {boundary} bytes"
    );
    assert!(
        failed_at.is_some_and(|at| at >= boundary),
        "the failing row was passed over at {failed_at:?} of {boundary} bytes"
    );
    Ok(())
}

const READS_BEFORE_THE_HANDED_ON_ROW_BREAKS: usize = 10;
const THE_CHAINS_REACH_FRAMES: usize = 4_096;
const DITHER_AND_ROUNDING_AT_MOST: i32 = 64;

fn heard_with_a_second_row(
    first: &Path,
    second: &MediaLocation,
    sources: Sources,
    until: usize,
) -> Result<(Vec<u8>, Option<usize>)> {
    let (player, graph) = player_over(
        vec![sink(&[SampleRate::HZ_48000], &[SampleFormat::S16])],
        Arc::new(sources),
    )?;

    player.send(Command::Load {
        items: vec![
            track(first, 1),
            QueueItem {
                id: TrackId::new(2).expect("a non-zero track id"),
                location: second.clone(),
                span: None,
            },
        ],
        start_at: 0,
        autoplay: true,
    })?;

    let mut failed_at = None;

    play_until(
        &player,
        &graph,
        SHORT_PULL_FRAMES * frame_bytes(SampleFormat::S16),
        |player, graph| {
            for event in player.events().try_iter() {
                if let Event::Failed { track, .. } = event
                    && track.get() == 2
                {
                    failed_at = Some(graph.played.len());
                }
            }
            failed_at.is_some() || graph.played.len() >= until
        },
        "the second row to fail or the first row's tail to be heard",
    );

    let played = graph.lock().played.clone();
    Ok((played, failed_at))
}

fn played_alone_at_48(path: &Path) -> Result<Vec<u8>> {
    let (player, graph) = player(vec![sink(&[SampleRate::HZ_48000], &[SampleFormat::S16])])?;

    player.send(Command::Load {
        items: vec![track(path, 1)],
        start_at: 0,
        autoplay: true,
    })?;
    play_until(
        &player,
        &graph,
        SHORT_PULL_FRAMES * frame_bytes(SampleFormat::S16),
        |player, _| player.state().playback == PlaybackState::Stopped,
        "the row to play to its end alone",
    );

    let played = graph.lock().played.clone();
    Ok(played)
}

fn widest_step_between(heard: &[u8], meant: &[u8]) -> Option<i32> {
    heard
        .as_chunks::<2>()
        .0
        .iter()
        .zip(meant.as_chunks::<2>().0)
        .map(|(heard, meant)| {
            (i32::from(i16::from_le_bytes(*heard)) - i32::from(i16::from_le_bytes(*meant))).abs()
        })
        .max()
}

#[test]
fn a_row_failing_before_its_frames_pass_the_chains_latency_lets_the_leaving_tail_play_out_whole()
-> Result<()> {
    let tree = Tree::new();
    let song = steady(HALF_SCALE, FRAMES);

    let first = tree.write("first.wav", &song);
    let healthy = tree.write("second.wav", &song);
    let named = SourceId::new("breaking").expect("a lowercase name");
    let breaking = MediaLocation::new(named.clone(), "second.wav");
    let breaks = Sources::local().and(Arc::new(Breaking {
        source: named,
        bytes: song,
        broken: Arc::new(AtomicBool::new(false)),
        reads_allowed: READS_BEFORE_THE_HANDED_ON_ROW_BREAKS,
    }));

    let whole = played_alone_at_48(&first)?.len();
    let (unbroken, _) = heard_with_a_second_row(
        &first,
        &MediaLocation::local(&healthy),
        Sources::local(),
        whole,
    )?;
    let (heard, failed_at) = heard_with_a_second_row(&first, &breaking, breaks, usize::MAX)?;

    assert!(
        failed_at.is_some_and(|at| at >= whole),
        "the failing row was passed over at {failed_at:?} of {whole} bytes"
    );

    let reach = THE_CHAINS_REACH_FRAMES * frame_bytes(SampleFormat::S16);
    let settled = whole - reach;
    let heard_tail = heard
        .get(..settled)
        .expect("the failing row was passed over after the tail");

    let widest = widest_step_between(heard_tail, &unbroken[..settled]);

    assert!(
        widest.is_some_and(|widest| widest <= DITHER_AND_ROUNDING_AT_MOST),
        "the leaving tail was heard {widest:?} steps from what plays on unbroken"
    );
    Ok(())
}

#[test]
fn a_run_of_rows_each_shorter_than_the_ring_plays_on_without_a_gap_each_announced_as_the_graph_reaches_it()
-> Result<()> {
    const SHORT_ROW_FRAMES: usize = 1_500;
    const SHORT_ROWS: u64 = 6;

    let tree = Tree::new();
    let rows: Vec<(u64, Vec<u8>)> = (1..=SHORT_ROWS)
        .map(|id| {
            (
                id,
                steady(
                    i16::try_from(id * 1_000).unwrap_or(i16::MAX),
                    SHORT_ROW_FRAMES,
                ),
            )
        })
        .collect();
    let last = pcm(16, FRAMES);

    let mut items: Vec<QueueItem> = rows
        .iter()
        .map(|(id, file)| track(&tree.write(&format!("{id}.wav"), file), *id))
        .collect();

    items.push(track(&tree.write("last.wav", &last.file), SHORT_ROWS + 1));

    let row_bytes = SHORT_ROW_FRAMES * frame_bytes(SampleFormat::S16);
    let mut heard: Vec<u8> = (1..=SHORT_ROWS)
        .flat_map(|id| {
            let level = i16::try_from(id * 1_000).unwrap_or(i16::MAX);
            (0..SHORT_ROW_FRAMES * usize::from(CHANNELS)).flat_map(move |_| level.to_le_bytes())
        })
        .collect();

    heard.extend_from_slice(&last.stream[..BLOCK_FRAMES * frame_bytes(SampleFormat::S16)]);

    let boundaries: Vec<usize> = (1..=SHORT_ROWS as usize)
        .map(|row| row * row_bytes)
        .collect();

    let (player, graph) = player_with_tail(
        vec![sink(&[SampleRate::HZ_44100], &[SampleFormat::S16])],
        0,
        true,
    )?;

    player.send(Command::Load {
        items,
        start_at: 0,
        autoplay: true,
    })?;

    let pull = SHORT_PULL_FRAMES * frame_bytes(SampleFormat::S16);
    let mut started = Vec::new();
    let mut finished = Vec::new();
    let mut published_early = Vec::new();
    let deadline = Instant::now() + PATIENCE;

    loop {
        let (played, pause) = {
            let mut held = graph.lock();

            held.pull(pull);
            (
                held.played.len(),
                held.pause_after_pulling(pull, PULL_TIMES_REAL_TIME_AT_MOST),
            )
        };
        let passed = boundaries.iter().filter(|at| played > **at).count();

        loop {
            for event in player.events().try_iter() {
                match event {
                    Event::TrackStarted(id) => started.push((id.get(), played)),
                    Event::TrackFinished(id) => finished.push((id.get(), played)),
                    Event::Failed { error, .. } => panic!("playback failed: {error}"),
                    _ => {}
                }
            }

            let announced = passed == 0 || (started.len() > passed && finished.len() >= passed);

            if announced {
                break;
            }

            assert!(
                Instant::now() < deadline,
                "row {} was never announced; {}, {}",
                passed + 1,
                transport(&player),
                pulls(&graph.lock())
            );

            thread::sleep(SHORTEST_PAUSE_BETWEEN_PULLS);
        }

        for (row, boundary) in boundaries.iter().enumerate() {
            let entering = row as u64 + 2;

            if played < *boundary && plays(&player, entering) {
                published_early.push((entering, played));
            }
        }

        if played >= heard.len() && started.last().is_some_and(|(id, _)| *id == SHORT_ROWS + 1) {
            break;
        }

        assert!(
            Instant::now() < deadline,
            "timed out waiting for every short row and the long one after them to be heard; {}, {}",
            transport(&player),
            pulls(&graph.lock())
        );

        thread::sleep(pause);
    }

    let graph = graph.lock();

    assert!(
        graph.played[..heard.len()] == heard[..],
        "the short rows did not reach the graph back to back, frame for frame"
    );
    assert_eq!(graph.opens, 1, "a short row opened a stream of its own");
    assert_eq!(
        graph.closes, 0,
        "the stream was closed between the short rows"
    );
    assert_eq!(
        graph.drains, 0,
        "the graph was asked to drain after a short row"
    );
    assert_eq!(
        published_early,
        [],
        "a row was published before the graph reached it"
    );
    assert_eq!(
        started.iter().map(|(id, _)| *id).collect::<Vec<_>>(),
        (1..=SHORT_ROWS + 1).collect::<Vec<_>>()
    );
    assert_eq!(
        finished.iter().map(|(id, _)| *id).collect::<Vec<_>>(),
        (1..=SHORT_ROWS).collect::<Vec<_>>()
    );

    for (row, boundary) in boundaries.iter().enumerate() {
        let (id, at) = started[row + 1];

        assert!(
            *boundary <= at && at < boundary + row_bytes,
            "row {id} was started at {at} bytes, its first frame at {boundary}"
        );

        let (id, at) = finished[row];

        assert!(
            *boundary <= at && at < boundary + row_bytes,
            "row {id} was finished at {at} bytes, its last frame before {boundary}"
        );
    }
    Ok(())
}

struct QuieterOnOneRow {
    quiet: MediaLocation,
    gain: f32,
}

impl Hinting for QuieterOnOneRow {
    fn hints(&self, location: &MediaLocation, _: Option<FrameSpan>) -> TrackHints {
        TrackHints {
            measured: MeasuredGain {
                track: (*location == self.quiet)
                    .then(|| Decibels::new(self.gain).ok())
                    .flatten(),
                album: None,
            },
            ..TrackHints::default()
        }
    }
}

fn left_words(bytes: &[u8]) -> Vec<i16> {
    words(bytes)
        .chunks_exact(usize::from(CHANNELS))
        .map(|frame| frame[0])
        .collect()
}

fn a_level_asked_while_a_boundary_waits_reaches_each_row_at_its_own_gain(
    asked: Volume,
    leaving_heard: i16,
    entering_heard: i16,
) -> Result<()> {
    for preparation in PREPARATIONS {
        a_level_asked_at_a_boundary_prepared_after(
            preparation,
            asked,
            leaving_heard,
            entering_heard,
        )?;
    }
    Ok(())
}

fn a_level_asked_at_a_boundary_prepared_after(
    preparation: Duration,
    asked: Volume,
    leaving_heard: i16,
    entering_heard: i16,
) -> Result<()> {
    const LEAVING_LEVEL: i16 = 8_000;
    const ENTERING_LEVEL: i16 = 12_000;
    const PULLED_BEFORE_THE_ASK: usize = 14_000;
    const RAMP_AND_MARGIN: usize = 1_000;
    const TOLERANCE: i16 = 16;

    let tree = Tree::new();
    let first = tree.write("first.wav", &steady(LEAVING_LEVEL, FRAMES));
    let entering = prepared_after(preparation, steady(ENTERING_LEVEL, FRAMES));

    let sources = Arc::new(entering.sources.hinted_by(Arc::new(QuieterOnOneRow {
        quiet: MediaLocation::local(&first),
        gain: -6.0206,
    })));
    let frame = frame_bytes(SampleFormat::S16);

    let (player, graph) = settled_over(
        vec![sink(&[SampleRate::HZ_44100], &[SampleFormat::S16])],
        sources,
        EngineConfig {
            replay_gain: ReplayGainMode::Track,
            ..ring_deep()
        },
    )?;

    player.send(Command::Load {
        items: vec![track(&first, 1), item_at(entering.location.clone(), 2)],
        start_at: 0,
        autoplay: true,
    })?;
    play_until(
        &player,
        &graph,
        SHORT_PULL_FRAMES * frame,
        |_, graph| graph.played.len() >= PULLED_BEFORE_THE_ASK * frame,
        "the leaving row to play until its end is in the ring",
    );
    wait_for_the_boundary_to_wait(&player, &graph, &entering.prepared, FRAMES);

    player
        .request(Command::SetVolume(asked))?
        .wait_for(PATIENCE)?;
    play_until(
        &player,
        &graph,
        BLOCK_FRAMES * frame,
        |_, graph| graph.played.len() >= (FRAMES + FRAMES / 2) * frame,
        "the entering row to play",
    );

    let graph = graph.lock();
    let heard = left_words(&graph.played);
    let tail = &heard[PULLED_BEFORE_THE_ASK + RAMP_AND_MARGIN..FRAMES];
    let entering = &heard[FRAMES..FRAMES + FRAMES / 2];

    assert!(
        tail.iter()
            .all(|word| (word - leaving_heard).abs() <= TOLERANCE),
        "the leaving tail did not carry its own gain: {:?}",
        &tail[..8]
    );
    assert!(
        entering
            .iter()
            .all(|word| (word - entering_heard).abs() <= TOLERANCE),
        "the entering row did not carry its own gain: {:?}",
        entering
            .iter()
            .position(|word| (word - entering_heard).abs() > TOLERANCE)
            .map(|at| (at, &entering[at..at + 8]))
    );
    assert_eq!(graph.opens, 1);
    assert_eq!(graph.drains, 0);
    Ok(())
}

#[test]
fn a_volume_asked_while_a_boundary_waits_reaches_the_leaving_tail_and_the_entering_row_at_each_rows_gain()
-> Result<()> {
    a_level_asked_while_a_boundary_waits_reaches_each_row_at_its_own_gain(
        Volume::new(0.5).expect("half volume"),
        500,
        1_500,
    )
}

#[test]
fn a_mute_asked_while_a_boundary_waits_silences_the_leaving_tail_and_the_entering_row() -> Result<()>
{
    a_level_asked_while_a_boundary_waits_reaches_each_row_at_its_own_gain(Volume::MUTE, 0, 0)
}

const LEAVING_LEVEL: i16 = 8_000;
const ENTERING_LEVEL: i16 = 12_000;

fn steady_in_twenty_four_bits(level: i16, frames: usize) -> Vec<u8> {
    let word = (i32::from(level) << 8).to_le_bytes();
    let data: Vec<u8> = (0..frames * usize::from(CHANNELS))
        .flat_map(|_| [word[0], word[1], word[2]])
        .collect();
    wave(24, CHANNELS, &data)
}

#[derive(Clone)]
enum AskedAtTheTurn {
    Nothing,
    Volume(Volume),
    Equaliser(Arc<Equalisation>),
}

impl AskedAtTheTurn {
    const fn pulled_before(&self) -> usize {
        match self {
            Self::Nothing | Self::Volume(_) => 14_000,
            Self::Equaliser(_) => 9_500,
        }
    }

    fn command(self) -> Option<Command> {
        match self {
            Self::Nothing => None,
            Self::Volume(volume) => Some(Command::SetVolume(volume)),
            Self::Equaliser(equalisation) => Some(Command::SetEqualisation(equalisation)),
        }
    }
}

#[test]
fn the_leaving_tail_a_resampler_still_holds_at_a_gapless_turn_is_heard_at_its_own_gain()
-> Result<()> {
    the_leaving_tail_the_chain_holds_at_a_gapless_turn_is_heard_at_its_own_gain(
        &steady(ENTERING_LEVEL, FRAMES),
        AskedAtTheTurn::Nothing,
        [4_000, ENTERING_LEVEL],
    )
}

#[test]
fn a_volume_asked_while_a_boundary_waits_behind_a_resampler_reaches_each_row_at_its_own_gain()
-> Result<()> {
    the_leaving_tail_the_chain_holds_at_a_gapless_turn_is_heard_at_its_own_gain(
        &steady(ENTERING_LEVEL, FRAMES),
        AskedAtTheTurn::Volume(Volume::new(0.5).expect("half volume")),
        [500, 1_500],
    )
}

#[test]
fn an_equaliser_asked_while_the_entering_gain_waits_behind_a_resampler_leaves_each_row_at_its_own_gain()
-> Result<()> {
    the_leaving_tail_the_chain_holds_at_a_gapless_turn_is_heard_at_its_own_gain(
        &steady(ENTERING_LEVEL, FRAMES),
        AskedAtTheTurn::Equaliser(equalised(vec![(1_000.0, -3.0, 1.0)])),
        [4_000, ENTERING_LEVEL],
    )
}

#[test]
fn the_leaving_tail_a_carried_resampler_holds_at_a_gapless_turn_is_heard_at_its_own_gain()
-> Result<()> {
    the_leaving_tail_the_chain_holds_at_a_gapless_turn_is_heard_at_its_own_gain(
        &steady_in_twenty_four_bits(ENTERING_LEVEL, FRAMES),
        AskedAtTheTurn::Nothing,
        [4_000, ENTERING_LEVEL],
    )
}

struct TurnedDown {
    opens: usize,
    last_heard: Vec<i16>,
}

fn a_gapless_turn_from_96_khz_down_to(rate: u32) -> Result<TurnedDown> {
    const ENTERING_PULLED_FOR: usize = 12_000;
    const MEASURED_OVER: usize = 4_000;

    let tree = Tree::new();
    let first = tree.write(
        "first.wav",
        &sixteen_bit_stereo_at(96_000, steady(LEAVING_LEVEL, FRAMES)),
    );
    let second = tree.write(
        "second.wav",
        &sixteen_bit_stereo_at(rate, steady(ENTERING_LEVEL, FRAMES)),
    );
    let frame = frame_bytes(SampleFormat::S16);

    let (player, graph) = player(vec![sink(&[SampleRate::HZ_96000], &[SampleFormat::S16])])?;

    player.send(Command::Load {
        items: vec![track(&first, 1), track(&second, 2)],
        start_at: 0,
        autoplay: true,
    })?;
    play_until(
        &player,
        &graph,
        BLOCK_FRAMES * frame,
        |player, graph| {
            plays(player, 2) && graph.played.len() >= (FRAMES + ENTERING_PULLED_FOR) * frame
        },
        "the row at the lower rate to reach the graph",
    );

    let graph = graph.lock();
    let heard = left_words(&graph.played);
    Ok(TurnedDown {
        opens: graph.opens,
        last_heard: heard[heard.len() - MEASURED_OVER..].to_vec(),
    })
}

fn heard_at_the_entering_level(turned: &TurnedDown) -> bool {
    const TOLERANCE: i16 = 16;

    turned
        .last_heard
        .iter()
        .all(|word| (word - ENTERING_LEVEL).abs() <= TOLERANCE)
}

#[test]
fn a_gapless_turn_to_a_rate_whose_block_outgrows_the_ring_reopens_the_stream_and_plays_on()
-> Result<()> {
    let turned = a_gapless_turn_from_96_khz_down_to(8_000)?;

    assert!(
        heard_at_the_entering_level(&turned),
        "the row at 8 kHz did not reach the graph: {:?}",
        &turned.last_heard[..8]
    );
    assert_eq!(
        turned.opens, 2,
        "the ring too small for the new block was kept"
    );
    Ok(())
}

#[test]
fn a_gapless_turn_to_a_rate_whose_block_fits_the_ring_keeps_the_stream() -> Result<()> {
    let turned = a_gapless_turn_from_96_khz_down_to(48_000)?;

    assert!(
        heard_at_the_entering_level(&turned),
        "the row at 48 kHz did not reach the graph: {:?}",
        &turned.last_heard[..8]
    );
    assert_eq!(
        turned.opens, 1,
        "a turn whose block fits reopened the stream"
    );
    Ok(())
}

fn hushed_for_its_last(level: i16, frames: usize, hushed: usize) -> Vec<u8> {
    let data: Vec<u8> = (0..frames)
        .flat_map(|at| {
            let heard = if at + hushed < frames { level } else { 0 };
            [heard; CHANNELS as usize]
        })
        .flat_map(i16::to_le_bytes)
        .collect();
    wave(16, CHANNELS, &data)
}

#[test]
fn a_carried_resampler_steps_the_entering_gain_where_the_leaving_row_ends_though_its_guard_is_new()
-> Result<()> {
    const HUSHED_FOR: usize = 2_205;
    const HUSHED_FOR_AS_RESAMPLED: usize = 2_400;
    const STEPPED_WITHIN: usize = 4;
    const LEAVING_HEARD: i16 = LEAVING_LEVEL / 2;

    let tree = Tree::new();
    let first = tree.write(
        "first.wav",
        &hushed_for_its_last(LEAVING_LEVEL, FRAMES, HUSHED_FOR),
    );
    let second = tree.write(
        "second.wav",
        &steady_in_twenty_four_bits(LEAVING_LEVEL, FRAMES),
    );
    let sources = Arc::new(Sources::local().hinted_by(Arc::new(QuieterOnOneRow {
        quiet: MediaLocation::local(&first),
        gain: -6.0206,
    })));
    let frame = frame_bytes(SampleFormat::S16);
    let resampled = |frames: usize| frames * 48_000 / RATE as usize;

    let (player, graph) = settled_over(
        vec![sink(&[SampleRate::HZ_48000], &[SampleFormat::S16])],
        sources,
        EngineConfig {
            replay_gain: ReplayGainMode::Track,
            quality: Quality::VeryHigh,
            true_peak: true,
            dither: DitherKind::None,
            ..ring_deep()
        },
    )?;

    player.send(Command::Load {
        items: vec![track(&first, 1), track(&second, 2)],
        start_at: 0,
        autoplay: true,
    })?;
    play_until(
        &player,
        &graph,
        BLOCK_FRAMES * frame,
        |_, graph| graph.played.len() >= resampled(FRAMES + FRAMES / 2) * frame,
        "the entering row to play",
    );

    let graph = graph.lock();
    let heard = left_words(&graph.played);
    let sounding = heard
        .iter()
        .position(|word| *word > LEAVING_HEARD * 3 / 4)
        .expect("the leaving row is heard");

    let hushed = heard
        .iter()
        .skip(sounding)
        .position(|word| *word < LEAVING_HEARD / 4)
        .map(|at| at + sounding)
        .expect("the leaving row's end is hushed");
    let entered = heard
        .iter()
        .skip(hushed)
        .position(|word| *word > LEAVING_LEVEL * 3 / 4)
        .map(|at| at + hushed)
        .expect("the entering row is heard at its own gain");

    assert!(
        (entered - hushed).abs_diff(HUSHED_FOR_AS_RESAMPLED) <= STEPPED_WITHIN,
        "the entering row reached its own gain {} frames after the leaving row's hush began, not {}",
        entered - hushed,
        HUSHED_FOR_AS_RESAMPLED
    );
    assert_eq!(graph.opens, 1);
    assert_eq!(graph.drains, 0);
    Ok(())
}

fn the_leaving_tail_the_chain_holds_at_a_gapless_turn_is_heard_at_its_own_gain(
    entering: &[u8],
    asked: AskedAtTheTurn,
    heard: [i16; 2],
) -> Result<()> {
    let preparations: &[Duration] = match asked {
        AskedAtTheTurn::Nothing => &[NOT_DELAYED],
        AskedAtTheTurn::Volume(_) | AskedAtTheTurn::Equaliser(_) => &PREPARATIONS,
    };

    for &preparation in preparations {
        the_leaving_tail_the_chain_holds_at_a_turn_prepared_after(
            preparation,
            entering,
            asked.clone(),
            heard,
        )?;
    }
    Ok(())
}

fn the_leaving_tail_the_chain_holds_at_a_turn_prepared_after(
    preparation: Duration,
    entering: &[u8],
    asked: AskedAtTheTurn,
    [leaving_heard, entering_heard]: [i16; 2],
) -> Result<()> {
    const PULLED_BEFORE_THE_LEAVING_ROW_ENDS: usize = 14_000;
    const RAMP_AND_MARGIN: usize = 1_000;
    const TURNING_WITHIN: usize = 1_500;
    const MEASURED_OVER: usize = 4_500;
    const TOLERANCE: i16 = 16;

    let tree = Tree::new();
    let first = tree.write("first.wav", &steady(LEAVING_LEVEL, FRAMES));
    let turned_to = prepared_after(preparation, entering.to_vec());

    let sources = Arc::new(turned_to.sources.hinted_by(Arc::new(QuieterOnOneRow {
        quiet: MediaLocation::local(&first),
        gain: -6.0206,
    })));
    let frame = frame_bytes(SampleFormat::S16);
    let resampled = |frames: usize| frames * 48_000 / RATE as usize;

    let (player, graph) = settled_over(
        vec![sink(&[SampleRate::HZ_48000], &[SampleFormat::S16])],
        sources,
        EngineConfig {
            replay_gain: ReplayGainMode::Track,
            quality: Quality::VeryHigh,
            ..ring_deep()
        },
    )?;

    player.send(Command::Load {
        items: vec![track(&first, 1), item_at(turned_to.location.clone(), 2)],
        start_at: 0,
        autoplay: true,
    })?;

    let pulled_before_the_ask = asked.pulled_before();

    play_until(
        &player,
        &graph,
        SHORT_PULL_FRAMES * frame,
        |_, graph| graph.played.len() >= pulled_before_the_ask * frame,
        "the leaving row to play until its end is in the ring",
    );
    wait_for_the_boundary_to_wait(&player, &graph, &turned_to.prepared, resampled(FRAMES));

    if let Some(command) = asked.command() {
        player.request(command)?.wait_for(PATIENCE)?;
    }

    play_until(
        &player,
        &graph,
        BLOCK_FRAMES * frame,
        |_, graph| graph.played.len() >= resampled(FRAMES + FRAMES / 2) * frame,
        "the entering row to play",
    );

    let graph = graph.lock();
    let heard = left_words(&graph.played);
    let searched_from = PULLED_BEFORE_THE_LEAVING_ROW_ENDS + RAMP_AND_MARGIN;

    let turned = heard
        .iter()
        .skip(searched_from)
        .position(|word| *word > (leaving_heard * 2 + entering_heard) / 2)
        .map(|at| at + searched_from)
        .expect("the entering row is heard");
    let tail = &heard[turned - TURNING_WITHIN - MEASURED_OVER..turned - TURNING_WITHIN];
    let entering = &heard[turned + TURNING_WITHIN..turned + TURNING_WITHIN + MEASURED_OVER];

    assert!(
        tail.iter()
            .all(|word| (word - leaving_heard).abs() <= TOLERANCE),
        "the leaving tail was heard at another row's gain: {:?}",
        tail.iter()
            .position(|word| (word - leaving_heard).abs() > TOLERANCE)
            .map(|at| (at, &tail[at..at + 8]))
    );
    assert!(
        entering
            .iter()
            .all(|word| (word - entering_heard).abs() <= TOLERANCE),
        "the entering row was heard at another row's gain: {:?}",
        entering
            .iter()
            .position(|word| (word - entering_heard).abs() > TOLERANCE)
            .map(|at| (at, &entering[at..at + 8]))
    );
    assert_eq!(graph.opens, 1);
    assert_eq!(graph.drains, 0);
    Ok(())
}

fn a_seek_refused_while_a_boundary_waits_leaves_the_handover_gapless(
    first: &Path,
    entering: Entering,
    asked: Frames,
) -> Result<()> {
    const ENTERING_LEVEL: i16 = 12_000;
    const PULLED_BEFORE_THE_ASK: usize = 14_000;
    const TOLERANCE: i16 = 16;

    let frame = frame_bytes(SampleFormat::S16);
    let (player, graph) = settled_over(
        vec![sink(&[SampleRate::HZ_44100], &[SampleFormat::S16])],
        Arc::new(entering.sources),
        ring_deep(),
    )?;

    player.send(Command::Load {
        items: vec![track(first, 1), item_at(entering.location, 2)],
        start_at: 0,
        autoplay: true,
    })?;
    play_until(
        &player,
        &graph,
        SHORT_PULL_FRAMES * frame,
        |_, graph| graph.played.len() >= PULLED_BEFORE_THE_ASK * frame,
        "the leaving row to play until its end is in the ring",
    );
    wait_for_the_boundary_to_wait(&player, &graph, &entering.prepared, FRAMES);

    let seeks = player.state().seeks;

    let refused = player.request(Command::Seek(asked))?.wait_for(PATIENCE);

    assert!(
        refused
            .as_ref()
            .is_err_and(|error| error.cause() == Cause::CannotSeek),
        "the seek was answered {refused:?}"
    );

    play_until(
        &player,
        &graph,
        BLOCK_FRAMES * frame,
        |_, graph| graph.played.len() >= (FRAMES + FRAMES / 2) * frame,
        "the entering row to play",
    );

    let graph = graph.lock();
    let entering = &left_words(&graph.played)[FRAMES..FRAMES + FRAMES / 2];

    assert!(
        entering
            .iter()
            .all(|word| (word - ENTERING_LEVEL).abs() <= TOLERANCE),
        "the entering row did not play on from the ring"
    );
    assert_eq!(graph.opens, 1);
    assert_eq!(graph.drains, 0, "a refused seek drained the stream");
    assert_eq!(player.state().seeks, seeks);
    assert!(plays(&player, 2));
    Ok(())
}

fn the_row_a_boundary_waits_to_enter_is_never_heard_once_an_edit_takes_it_away(
    edit: Command,
    settled: impl Fn(&Player, &[i16]) -> bool,
    what: &str,
) -> Result<()> {
    for preparation in PREPARATIONS {
        a_row_prepared_after_is_never_heard_once_an_edit_takes_it_away(
            preparation,
            edit.clone(),
            &settled,
            what,
        )?;
    }
    Ok(())
}

fn a_row_prepared_after_is_never_heard_once_an_edit_takes_it_away(
    preparation: Duration,
    edit: Command,
    settled: &impl Fn(&Player, &[i16]) -> bool,
    what: &str,
) -> Result<()> {
    const LEAVING_LEVEL: i16 = 8_000;
    const TAKEN_AWAY_LEVEL: i16 = 12_000;
    const PULLED_BEFORE_THE_EDIT: usize = 14_000;
    const TOLERANCE: i16 = 16;

    let tree = Tree::new();
    let leaving = tree.write("leaving.wav", &steady(LEAVING_LEVEL, FRAMES));
    let taken_away = prepared_after(preparation, steady(TAKEN_AWAY_LEVEL, FRAMES));
    let following = tree.write("following.wav", &steady(FOLLOWING_LEVEL, FRAMES));
    let frame = frame_bytes(SampleFormat::S16);

    let (player, graph) = settled_over(
        vec![sink(&[SampleRate::HZ_44100], &[SampleFormat::S16])],
        Arc::new(taken_away.sources),
        ring_deep(),
    )?;

    player.send(Command::Load {
        items: vec![
            track(&leaving, 1),
            item_at(taken_away.location, 2),
            track(&following, 3),
        ],
        start_at: 0,
        autoplay: true,
    })?;
    play_until(
        &player,
        &graph,
        SHORT_PULL_FRAMES * frame,
        |_, graph| graph.played.len() >= PULLED_BEFORE_THE_EDIT * frame,
        "the leaving row to play until its end is in the ring",
    );
    wait_for_the_boundary_to_wait(&player, &graph, &taken_away.prepared, FRAMES);

    player.request(edit)?.wait_for(PATIENCE)?;
    play_until(
        &player,
        &graph,
        SHORT_PULL_FRAMES * frame,
        |player, graph| settled(player, &left_words(&graph.played)),
        what,
    );

    let heard = left_words(&graph.lock().played);
    let (before, past) = heard.split_at(FRAMES);

    assert!(
        before
            .iter()
            .all(|word| (word - LEAVING_LEVEL).abs() <= TOLERANCE),
        "the leaving row was not heard whole up to the boundary"
    );
    assert_eq!(
        past.iter().position(|word| *word > TOLERANCE),
        None,
        "the row taken away was heard past the boundary"
    );
    Ok(())
}

const FOLLOWING_LEVEL: i16 = -8_000;
const FOLLOWING_HEARD_WITHIN: i16 = 16;

fn the_following_row_plays(player: &Player, heard: &[i16]) -> bool {
    plays(player, 3)
        && heard
            .iter()
            .any(|word| (word - FOLLOWING_LEVEL).abs() <= FOLLOWING_HEARD_WITHIN)
}

#[test]
fn removing_the_row_a_boundary_waits_to_enter_leaves_none_of_it_heard() -> Result<()> {
    the_row_a_boundary_waits_to_enter_is_never_heard_once_an_edit_takes_it_away(
        Command::Remove(Span::one(1)),
        the_following_row_plays,
        "the row now following to play",
    )
}

#[test]
fn moving_the_row_a_boundary_waits_to_enter_leaves_none_of_it_heard() -> Result<()> {
    the_row_a_boundary_waits_to_enter_is_never_heard_once_an_edit_takes_it_away(
        Command::Move {
            rows: Span::one(1),
            to: 2,
        },
        the_following_row_plays,
        "the row now following to play",
    )
}

#[test]
fn clearing_the_rows_a_boundary_waits_to_enter_leaves_none_of_them_heard() -> Result<()> {
    the_row_a_boundary_waits_to_enter_is_never_heard_once_an_edit_takes_it_away(
        Command::Clear,
        |player, _| player.state().playback == PlaybackState::Stopped,
        "the queue to run out after the leaving row",
    )
}

#[test]
fn a_seek_past_the_end_refused_while_a_boundary_waits_leaves_the_handover_gapless() -> Result<()> {
    let tree = Tree::new();
    let first = tree.write("first.wav", &steady(8_000, FRAMES));

    for preparation in PREPARATIONS {
        a_seek_refused_while_a_boundary_waits_leaves_the_handover_gapless(
            &first,
            prepared_after(preparation, steady(12_000, FRAMES)),
            Frames(FRAMES as u64 * 4),
        )?;
    }
    Ok(())
}

#[test]
fn a_row_at_another_rate_still_drains_the_stream_and_opens_one_of_its_own() -> Result<()> {
    let tree = Tree::new();
    let source = pcm(16, FRAMES);

    let first = tree.write("first.wav", &source.file);
    let second = tree.write(
        "second.wav",
        &sixteen_bit_stereo_at(48_000, source.file.clone()),
    );

    let (player, graph) = player_with_tail(
        vec![sink(
            &[SampleRate::HZ_44100, SampleRate::HZ_48000],
            &[SampleFormat::S16],
        )],
        0,
        true,
    )?;

    player.send(Command::Load {
        items: vec![track(&first, 1), track(&second, 2)],
        start_at: 0,
        autoplay: true,
    })?;
    play_until(
        &player,
        &graph,
        BLOCK_FRAMES * frame_bytes(SampleFormat::S16),
        |player, graph| graph.opens == 2 && plays(player, 2),
        "the second row to open a stream at its own rate",
    );

    let graph = graph.lock();

    assert!(
        graph.played[..source.stream.len()] == source.stream[..],
        "the first row did not reach the graph whole"
    );
    assert_eq!(graph.drains, 1, "the first row's stream was not drained");
    assert_eq!(
        graph
            .requests
            .iter()
            .map(|request| request.spec.rate)
            .collect::<Vec<_>>(),
        [SampleRate::HZ_44100, SampleRate::HZ_48000],
    );
    Ok(())
}

#[test]
fn a_queue_that_runs_out_says_so_however_many_events_went_undrained_before_it() -> Result<()> {
    const ROWS: u64 = 150;

    let tree = Tree::new();
    let source = pcm(16, 256);

    let path = tree.write("short.wav", &source.file);

    let (player, graph) = player(vec![sink(&[SampleRate::HZ_44100], &[SampleFormat::S16])])?;

    player.send(Command::Load {
        items: (1..=ROWS).map(|id| track(&path, id)).collect(),
        start_at: 0,
        autoplay: true,
    })?;
    play_until(
        &player,
        &graph,
        BLOCK_FRAMES * frame_bytes(SampleFormat::S16),
        |player, _| player.state().playback == PlaybackState::Stopped,
        "the queue to run out",
    );

    let mut finished = 0;
    let mut ended = false;
    let deadline = Instant::now() + PATIENCE;

    while !ended && Instant::now() < deadline {
        for event in player.events().try_iter() {
            match event {
                Event::TrackFinished(_) => finished += 1,
                Event::QueueFinished => ended = true,
                _ => {}
            }
        }

        thread::sleep(Duration::from_millis(10));
    }

    assert!(
        ended,
        "the end of the queue was dropped behind {finished} finished tracks"
    );
    assert_eq!(finished, ROWS);
    Ok(())
}

#[test]
fn a_graph_that_lets_go_of_every_stream_stops_a_repeating_queue_rather_than_looping() -> Result<()>
{
    let tree = Tree::new();
    let source = pcm(16, 4_000);

    let first = tree.write("first.wav", &source.file);
    let second = tree.write("second.wav", &source.file);

    let (backend, graph) = FakeSink::new(vec![sink(&[SampleRate::HZ_44100], &[SampleFormat::S16])]);
    let backend = backend.letting_go_of_every_ring();
    let player = Player::with_backend(config(), move |_| Ok(Box::new(backend)))?;

    player
        .request(Command::SetRepeat(RepeatMode::Queue))?
        .wait_for(PATIENCE)?;
    player.send(Command::Load {
        items: vec![track(&first, 1), track(&second, 2)],
        start_at: 0,
        autoplay: true,
    })?;

    wait_for(
        &player,
        |player| player.state().playback == PlaybackState::Stopped,
        "a queue whose every stream is let go of to stop",
    );

    let failures = player
        .events()
        .try_iter()
        .filter(|event| matches!(event, Event::Failed { .. }))
        .count();

    assert!(
        failures <= 3,
        "a queue of two rows failed {failures} times before it stopped"
    );
    assert!(
        graph.lock().opens <= 4,
        "the graph was asked for {} streams, one to wait out the first loss and one a failure",
        graph.lock().opens
    );
    Ok(())
}

#[test]
fn next_drains_the_current_track_and_opens_the_following_one() -> Result<()> {
    let tree = Tree::new();
    let source = pcm(16, FRAMES);

    let first = tree.write("first.wav", &source.file);
    let second = tree.write("second.wav", &source.file);

    let (player, graph) = player(vec![sink(&[SampleRate::HZ_44100], &[SampleFormat::S16])])?;

    player.send(Command::Load {
        items: vec![track(&first, 1), track(&second, 2)],
        start_at: 0,
        autoplay: true,
    })?;
    wait_for(&player, playing, "the first track to open");

    player.request(Command::Next)?.wait_for(PATIENCE)?;
    wait_for(
        &player,
        |player| {
            player
                .state()
                .current
                .is_some_and(|track| track.id.get() == 2)
                && graph.lock().opens == 2
        },
        "the second track to take over on a stream of its own",
    );

    assert_eq!(player.state().queue_position, Some(1));
    Ok(())
}

#[test]
fn a_track_boundary_ends_when_the_graph_says_it_is_done_not_on_its_own_clock() -> Result<()> {
    let tree = Tree::new();
    let source = pcm(16, 4_000);

    let first = tree.write("first.wav", &source.file);
    let second = tree.write(
        "second.wav",
        &sixteen_bit_stereo_at(48_000, source.file.clone()),
    );

    let unplayable_tail = u64::from(RATE) * 30;
    let (player, graph) = player_with_tail(
        vec![sink(
            &[SampleRate::HZ_44100, SampleRate::HZ_48000],
            &[SampleFormat::S16],
        )],
        unplayable_tail,
        true,
    )?;

    player.send(Command::Load {
        items: vec![track(&first, 1), track(&second, 2)],
        start_at: 0,
        autoplay: true,
    })?;

    play_until(
        &player,
        &graph,
        BLOCK_FRAMES * frame_bytes(SampleFormat::S16),
        |player, graph| {
            graph.opens == 2
                && player
                    .state()
                    .current
                    .is_some_and(|track| track.id.get() == 2)
        },
        "the second track to open without waiting out a thirty-second tail",
    );
    Ok(())
}

#[test]
fn a_rebind_mid_track_never_publishes_a_position_behind_one_already_published() -> Result<()> {
    let tree = Tree::new();
    let source = pcm(16, RATE as usize * 4);

    let path = tree.write("long.wav", &source.file);

    let (player, graph) = player_with_tail(
        vec![sink(&[SampleRate::HZ_44100], &[SampleFormat::S16])],
        u64::from(RATE) / 10,
        true,
    )?;

    player.send(Command::Load {
        items: vec![track(&path, 1)],
        start_at: 0,
        autoplay: true,
    })?;

    let block = BLOCK_FRAMES * frame_bytes(SampleFormat::S16);
    let position = |player: &Player| {
        player
            .state()
            .current
            .map_or(Frames::ZERO, |track| track.position)
    };

    play_until(
        &player,
        &graph,
        block,
        |player, _| position(player) >= Frames(u64::from(RATE)),
        "a second of the track to play",
    );

    let mut furthest = position(&player);

    player
        .request(Command::SetDither(DitherKind::None))?
        .wait_for(PATIENCE)?;

    let mut behind = Vec::new();

    play_until(
        &player,
        &graph,
        block,
        |player, _| {
            let now = position(player);

            if now < furthest {
                behind.push((furthest, now));
            }

            furthest = furthest.max(now);
            now >= Frames(u64::from(RATE) * 2)
        },
        "the rebound track to play on",
    );

    assert!(
        behind.is_empty(),
        "the published position stepped back after a rebind: {behind:?}"
    );
    Ok(())
}

#[test]
fn a_lyric_line_lights_when_its_words_are_heard_past_the_chain_and_the_device_not_when_rendered()
-> Result<()> {
    lit_as_its_words_are_heard(PlaybackSpeed::NORMAL)
}

#[test]
fn a_lyric_line_lights_when_its_words_are_heard_at_twice_the_speed_in_either_pitch() -> Result<()> {
    for pitch in SpeedPitch::ALL {
        lit_as_its_words_are_heard(PlaybackSpeed {
            speed: Speed::FASTEST,
            pitch,
        })?;
    }
    Ok(())
}

fn lit_as_its_words_are_heard(speed: PlaybackSpeed) -> Result<()> {
    const DEVICE_HZ: usize = 48_000;
    const SILENT_FOR: usize = RATE as usize / 2;
    const SUNG_FOR: usize = RATE as usize;
    const SUNG_LEVEL: i16 = 8_000;
    const DEVICE_LATENCY: usize = DEVICE_HZ / 5;
    const PULLED_A_TIME: usize = DEVICE_HZ / 200;
    const CHAIN_ERROR_AT_MOST: usize = DEVICE_HZ / 1_000;
    const LATE_MARGIN: usize = DEVICE_HZ / 1_000;
    const LIT_LATE_BY_AT_MOST: usize = PULLED_A_TIME + CHAIN_ERROR_AT_MOST + LATE_MARGIN;
    const LIT_EARLY_BY_AT_MOST: usize = DEVICE_HZ / 1_000;

    let tree = Tree::new();
    let silent = vec![0_i16; SILENT_FOR * usize::from(CHANNELS)];
    let sung = vec![SUNG_LEVEL; SUNG_FOR * usize::from(CHANNELS)];

    let data: Vec<u8> = silent
        .iter()
        .chain(&sung)
        .flat_map(|sample| sample.to_le_bytes())
        .collect();
    let path = tree.write("sung.wav", &wave(16, CHANNELS, &data));
    let sung_at = Frames(SILENT_FOR as u64).to_duration(SampleRate::HZ_44100);
    let lyrics = resonate_lyrics::Lyrics::synced(
        SourceId::local(),
        vec![resonate_lyrics::LyricLine::sung(sung_at, "the words")],
    )
    .expect("a sheet with a timed line");

    let (backend, graph) = FakeSink::with_tail(
        vec![sink(&[SampleRate::HZ_48000], &[SampleFormat::S16])],
        DEVICE_LATENCY as u64,
        true,
    );
    let player = once_surveyed(Player::with_backend(
        EngineConfig {
            quality: Quality::VeryHigh,
            speed,
            ..config()
        },
        move |_| Ok(Box::new(backend)),
    )?);

    player.send(Command::Load {
        items: vec![track(&path, 1)],
        start_at: 0,
        autoplay: true,
    })?;

    let frame = frame_bytes(SampleFormat::S16);
    let block = PULLED_A_TIME * frame;
    let deadline = Instant::now() + PATIENCE;

    let played = loop {
        assert!(
            Instant::now() < deadline,
            "timed out waiting for the line to light; {}",
            transport(&player)
        );

        let (played, pause) = {
            let mut held = graph.lock();

            held.pull(block);
            (
                held.played.len() / frame,
                held.pause_after_pulling(block, 1),
            )
        };
        let heard = published_after_asking(&player)?
            .current
            .map_or(Duration::ZERO, |track| {
                track.position.to_duration(track.source.rate)
            });

        if lyrics.voices_in_play(heard)[0].is_some() {
            break played;
        }

        thread::sleep(pause);
    };
    let heard_through = played.saturating_sub(DEVICE_LATENCY);
    let reached_the_device_at = left_words(&graph.lock().played)
        .iter()
        .position(|word| *word >= SUNG_LEVEL / 2)
        .expect("the words reached the device");

    assert!(
        reached_the_device_at <= heard_through + LIT_EARLY_BY_AT_MOST,
        "{speed:?}: the line lit at frame {heard_through} heard, before its words at {reached_the_device_at} were"
    );
    assert!(
        heard_through.saturating_sub(reached_the_device_at) <= LIT_LATE_BY_AT_MOST,
        "{speed:?}: the line lit {} frames after its words were heard",
        heard_through.saturating_sub(reached_the_device_at)
    );
    Ok(())
}

fn published_after_asking(player: &Player) -> Result<PlayerState> {
    answered(
        player,
        Command::SetSkipUnderRepeat(SkipUnderRepeat::default()),
    )?;
    Ok(player.state())
}

#[test]
fn a_graph_that_never_reports_a_drain_still_advances_on_the_delay_it_reports() -> Result<()> {
    let tree = Tree::new();
    let source = pcm(16, 4_000);

    let first = tree.write("first.wav", &source.file);
    let second = tree.write(
        "second.wav",
        &sixteen_bit_stereo_at(48_000, source.file.clone()),
    );

    let (player, graph) = player_with_tail(
        vec![sink(
            &[SampleRate::HZ_44100, SampleRate::HZ_48000],
            &[SampleFormat::S16],
        )],
        u64::from(RATE) / 10,
        false,
    )?;

    player.send(Command::Load {
        items: vec![track(&first, 1), track(&second, 2)],
        start_at: 0,
        autoplay: true,
    })?;

    play_until(
        &player,
        &graph,
        BLOCK_FRAMES * frame_bytes(SampleFormat::S16),
        |player, graph| {
            graph.opens == 2
                && player
                    .state()
                    .current
                    .is_some_and(|track| track.id.get() == 2)
        },
        "the second track to open once the reported tail had played out",
    );
    Ok(())
}

#[test]
fn a_pause_while_the_last_buffer_drains_says_paused_and_holds_the_row_until_play() -> Result<()> {
    let tree = Tree::new();
    let source = pcm(16, 4_000);

    let first = tree.write("first.wav", &source.file);
    let second = tree.write(
        "second.wav",
        &sixteen_bit_stereo_at(48_000, source.file.clone()),
    );

    let (player, graph) = player_with_tail(
        vec![sink(
            &[SampleRate::HZ_44100, SampleRate::HZ_48000],
            &[SampleFormat::S16],
        )],
        u64::from(RATE) / 4,
        false,
    )?;

    player.send(Command::Load {
        items: vec![track(&first, 1), track(&second, 2)],
        start_at: 0,
        autoplay: true,
    })?;

    let whole = 4_000 * frame_bytes(SampleFormat::S16);

    play_until(
        &player,
        &graph,
        BLOCK_FRAMES * frame_bytes(SampleFormat::S16),
        |_, graph| graph.played.len() >= whole,
        "the first track to be handed over whole",
    );

    player.request(Command::Pause)?.wait_for(PATIENCE)?;
    wait_for(&player, paused, "the draining row to say it is paused");
    thread::sleep(Duration::from_millis(400));

    assert!(plays(&player, 1), "{}", transport(&player));
    assert!(paused(&player), "{}", transport(&player));

    player.request(Command::Play)?.wait_for(PATIENCE)?;
    play_until(
        &player,
        &graph,
        BLOCK_FRAMES * frame_bytes(SampleFormat::S16),
        |player, graph| graph.opens == 2 && plays(player, 2),
        "the second track to open once the tail played out after the pause",
    );
    Ok(())
}

#[test]
fn the_queue_the_engine_publishes_is_the_order_it_will_play() -> Result<()> {
    let tree = Tree::new();
    let source = pcm(16, FRAMES);

    let paths: Vec<PathBuf> = (0..4)
        .map(|n| tree.write(&format!("{n}.wav"), &source.file))
        .collect();

    let (player, _graph) = player(vec![sink(&[SampleRate::HZ_44100], &[SampleFormat::S16])])?;

    assert!(player.queue().is_empty());

    let items: Vec<QueueItem> = paths
        .iter()
        .enumerate()
        .map(|(index, path)| track(path, index as u64 + 1))
        .collect();

    player
        .request(Command::Load {
            items: items.clone(),
            start_at: 0,
            autoplay: true,
        })?
        .wait_for(PATIENCE)?;
    wait_for(
        &player,
        |player| player.queue().len() == 4,
        "the queue to publish",
    );
    stand_still(&player);

    assert_eq!(unshared(&player.queue()), items);
    assert_eq!(player.state().queue_position, Some(0));

    player
        .request(Command::SetShuffle(true))?
        .wait_for(PATIENCE)?;
    wait_for(
        &player,
        |player| player.state().shuffle,
        "the shuffle to land",
    );

    let shuffled = player.queue();
    let mut seen: Vec<u64> = shuffled.iter().map(|item| item.id.get()).collect();

    seen.sort_unstable();

    assert_eq!(seen, [1, 2, 3, 4], "shuffling lost or duplicated an item");
    assert_eq!(
        player.state().queue_position,
        Some(0),
        "the playing track did not stay at the head of the shuffle"
    );
    assert_eq!(
        shuffled.first().map(|item| item.id),
        player.state().current.map(|track| track.id),
        "the head of the published order is not the track playing"
    );

    player.request(Command::JumpTo(2))?.wait_for(PATIENCE)?;
    wait_for(
        &player,
        |player| player.state().queue_position == Some(2),
        "the jump to land on the row it was given",
    );
    stand_still(&player);

    let jumped = player.state();

    assert_eq!(
        jumped.current.map(|track| track.id),
        shuffled.get(2).map(|item| item.id),
        "jumping by row played a different track"
    );
    assert_eq!(
        jumped.loaded_position,
        items
            .iter()
            .position(|item| Some(item.id) == shuffled.get(2).map(|shuffled| shuffled.id)),
        "the row of the order the queue was loaded in did not follow the shuffled row"
    );

    player
        .request(Command::SetShuffle(false))?
        .wait_for(PATIENCE)?;
    wait_for(
        &player,
        |player| !player.state().shuffle,
        "the shuffle to be turned off",
    );

    let unshuffled = player.state();

    assert_eq!(
        unshared(&player.queue()),
        items,
        "the load order did not come back"
    );
    assert_eq!(
        unshuffled.loaded_position, unshuffled.queue_position,
        "the two rows parted although the play order is the load order"
    );
    Ok(())
}

#[test]
fn editing_the_queue_leaves_the_playing_track_alone_until_its_own_row_goes() -> Result<()> {
    let tree = Tree::new();
    let source = pcm(16, FRAMES);

    let paths: Vec<PathBuf> = (0..3)
        .map(|n| tree.write(&format!("{n}.wav"), &source.file))
        .collect();
    let added = tree.write("added.wav", &source.file);

    let (player, graph) = player(vec![sink(&[SampleRate::HZ_44100], &[SampleFormat::S16])])?;

    player.send(Command::Load {
        items: (0..3).map(|n| track(&paths[n], n as u64 + 1)).collect(),
        start_at: 1,
        autoplay: true,
    })?;
    wait_for(&player, playing, "the second track to open");
    stand_still(&player);

    player
        .request(Command::Insert {
            items: vec![track(&added, 90)],
            at: Placement::At(0),
            play: false,
        })?
        .wait_for(PATIENCE)?;
    wait_for(
        &player,
        |player| player.queue().len() == 4,
        "the inserted row to publish",
    );

    assert_eq!(
        player.queue().first().map(|item| item.id.get()),
        Some(90),
        "the row did not land where it was asked for"
    );
    assert_eq!(player.state().queue_position, Some(2));
    assert_eq!(player.state().current.map(|track| track.id.get()), Some(2));
    assert_eq!(graph.lock().opens, 1, "an insert reopened the stream");

    player
        .request(Command::Remove(Span::one(0)))?
        .wait_for(PATIENCE)?;
    wait_for(
        &player,
        |player| player.queue().len() == 3,
        "the removed row to publish",
    );

    assert_eq!(player.state().queue_position, Some(1));
    assert_eq!(player.state().current.map(|track| track.id.get()), Some(2));
    assert_eq!(graph.lock().opens, 1, "a removal reopened the stream");

    player
        .request(Command::Remove(Span::one(1)))?
        .wait_for(PATIENCE)?;
    wait_for(
        &player,
        |player| {
            player
                .state()
                .current
                .is_some_and(|track| track.id.get() == 3)
        },
        "the row that slid in to take over",
    );

    assert_eq!(player.state().queue_position, Some(1));
    assert_eq!(player.queue().len(), 2);
    assert!(
        player.state().output.is_none(),
        "removing the playing row bound its replacement although nothing was playing"
    );
    assert_eq!(graph.lock().opens, 1);

    player.request(Command::Play)?.wait_for(PATIENCE)?;
    wait_for(&player, playing, "the row that took over to play");

    assert_eq!(graph.lock().opens, 2);

    let outcome = player
        .request(Command::Remove(Span::one(9)))?
        .wait_for(PATIENCE);

    assert!(outcome.is_err(), "a row past the end was removed");
    Ok(())
}

#[test]
fn jumping_between_queued_rows_leaves_the_stamp_of_what_is_playing_from_alone() -> Result<()> {
    let tree = Tree::new();
    let source = pcm(16, FRAMES);

    let first = tree.write("first.wav", &source.file);
    let second = tree.write("second.wav", &source.file);

    let (player, _graph) = player(vec![sink(&[SampleRate::HZ_44100], &[SampleFormat::S16])])?;
    let items = vec![track(&first, 1), track(&second, 2)];
    let as_loaded = stamp_of(&items);

    player.send(Command::Load {
        items,
        start_at: 0,
        autoplay: true,
    })?;
    wait_for(&player, playing, "the stream to open");

    player
        .request(Command::Insert {
            items: vec![track(&first, 90), track(&second, 91)],
            at: Placement::Queued,
            play: false,
        })?
        .wait_for(PATIENCE)?;
    player.request(Command::Next)?.wait_for(PATIENCE)?;
    wait_for(&player, |player| plays(player, 90), "the first queued row");

    assert_eq!(player.state().queue_stamp, as_loaded);

    player.request(Command::JumpTo(2))?.wait_for(PATIENCE)?;
    wait_for(&player, |player| plays(player, 91), "the second queued row");

    assert_eq!(
        player.state().queue_stamp,
        as_loaded,
        "a queued row jumped to was stamped as part of what is playing"
    );
    Ok(())
}

#[test]
fn queueing_a_row_next_leaves_the_track_playing_and_does_not_start_one() -> Result<()> {
    let tree = Tree::new();
    let source = pcm(16, FRAMES);

    let paths: Vec<PathBuf> = (0..3)
        .map(|n| tree.write(&format!("{n}.wav"), &source.file))
        .collect();
    let queued = tree.write("queued.wav", &source.file);

    let (player, graph) = player(vec![sink(&[SampleRate::HZ_44100], &[SampleFormat::S16])])?;

    player.send(Command::Load {
        items: (0..3).map(|n| track(&paths[n], n as u64 + 1)).collect(),
        start_at: 0,
        autoplay: true,
    })?;
    wait_for(&player, playing, "the first track to open");

    player
        .request(Command::Insert {
            items: vec![track(&queued, 90)],
            at: Placement::Next,
            play: false,
        })?
        .wait_for(PATIENCE)?;
    wait_for(
        &player,
        |player| player.queue().len() == 4,
        "the queued row to publish",
    );

    assert_eq!(
        player.queue().get(1).map(|item| item.id.get()),
        Some(90),
        "the row did not land after the one playing"
    );
    assert_eq!(player.state().queue_position, Some(0));
    assert_eq!(player.state().current.map(|track| track.id.get()), Some(1));
    assert_eq!(graph.lock().opens, 1, "queueing reopened the stream");

    player.request(Command::Next)?.wait_for(PATIENCE)?;
    wait_for(
        &player,
        |player| {
            player
                .state()
                .current
                .is_some_and(|track| track.id.get() == 90)
        },
        "the queued row to take over",
    );
    Ok(())
}

#[test]
fn queueing_into_an_empty_queue_waits_for_play() -> Result<()> {
    let tree = Tree::new();
    let source = pcm(16, FRAMES);

    let queued = tree.write("queued.wav", &source.file);

    let (player, graph) = player(vec![sink(&[SampleRate::HZ_44100], &[SampleFormat::S16])])?;

    player
        .request(Command::Insert {
            items: vec![track(&queued, 90)],
            at: Placement::Queued,
            play: false,
        })?
        .wait_for(PATIENCE)?;
    wait_for(
        &player,
        |player| player.queue().len() == 1,
        "the queued row to publish",
    );

    assert_eq!(player.state().current, None, "queueing started a track");
    assert_eq!(graph.lock().opens, 0, "queueing opened the graph");

    player.request(Command::Play)?.wait_for(PATIENCE)?;
    wait_for(&player, playing, "the queued row to open on play");

    assert_eq!(player.state().current.map(|track| track.id.get()), Some(90));
    Ok(())
}

#[test]
fn queueing_into_an_empty_queue_to_hear_it_plays_it_without_a_play() -> Result<()> {
    let tree = Tree::new();
    let source = pcm(16, FRAMES);

    let queued = tree.write("queued.wav", &source.file);

    let (player, graph) = player(vec![sink(&[SampleRate::HZ_44100], &[SampleFormat::S16])])?;

    player
        .request(Command::Insert {
            items: vec![track(&queued, 90)],
            at: Placement::Queued,
            play: true,
        })?
        .wait_for(PATIENCE)?;
    wait_for(&player, playing, "the queued row to open on its own");

    assert_eq!(player.state().current.map(|track| track.id.get()), Some(90));
    assert_eq!(player.state().queue_position, Some(0));
    assert_eq!(
        graph.lock().opens,
        1,
        "queueing to hear it did not open the graph exactly once"
    );
    Ok(())
}

#[test]
fn queueing_a_run_to_hear_it_plays_the_whole_run_before_the_rows_already_queued() -> Result<()> {
    let tree = Tree::new();
    let source = pcm(16, FRAMES);

    let paths: Vec<PathBuf> = (0..3)
        .map(|n| tree.write(&format!("{n}.wav"), &source.file))
        .collect();
    let waiting: Vec<PathBuf> = (0..2)
        .map(|n| tree.write(&format!("waiting{n}.wav"), &source.file))
        .collect();
    let run: Vec<PathBuf> = (0..3)
        .map(|n| tree.write(&format!("run{n}.wav"), &source.file))
        .collect();

    let (player, _graph) = player(vec![sink(&[SampleRate::HZ_44100], &[SampleFormat::S16])])?;

    player.send(Command::Load {
        items: (0..3).map(|n| track(&paths[n], n as u64 + 1)).collect(),
        start_at: 0,
        autoplay: true,
    })?;
    wait_for(&player, playing, "the first track to open");

    player
        .request(Command::Insert {
            items: vec![track(&waiting[0], 80), track(&waiting[1], 81)],
            at: Placement::Queued,
            play: false,
        })?
        .wait_for(PATIENCE)?;
    player
        .request(Command::Insert {
            items: (0..3).map(|n| track(&run[n], 90 + n as u64)).collect(),
            at: Placement::Queued,
            play: true,
        })?
        .wait_for(PATIENCE)?;
    wait_for(&player, |player| plays(player, 90), "the run to start");

    let ids: Vec<u64> = player.queue().iter().map(|item| item.id.get()).collect();

    assert_eq!(ids, [1, 90, 91, 92, 80, 81, 2, 3]);

    for expected in [91, 92, 80, 81, 2] {
        player.request(Command::Next)?.wait_for(PATIENCE)?;
        wait_for(
            &player,
            |player| plays(player, expected),
            "the next row in turn to play",
        );
    }
    Ok(())
}

#[test]
fn queueing_a_row_next_to_hear_it_jumps_to_the_row_that_landed() -> Result<()> {
    let tree = Tree::new();
    let source = pcm(16, FRAMES);

    let paths: Vec<PathBuf> = (0..3)
        .map(|n| tree.write(&format!("{n}.wav"), &source.file))
        .collect();
    let queued = tree.write("queued.wav", &source.file);

    let (player, _graph) = player(vec![sink(&[SampleRate::HZ_44100], &[SampleFormat::S16])])?;

    player.send(Command::Load {
        items: (0..3).map(|n| track(&paths[n], n as u64 + 1)).collect(),
        start_at: 0,
        autoplay: true,
    })?;
    wait_for(&player, playing, "the first track to open");

    player
        .request(Command::Insert {
            items: vec![track(&queued, 90)],
            at: Placement::Next,
            play: true,
        })?
        .wait_for(PATIENCE)?;
    wait_for(
        &player,
        |player| plays(player, 90),
        "the queued row to take over",
    );
    stand_still(&player);

    assert_eq!(player.state().queue_position, Some(1));
    assert_eq!(
        player.queue().get(1).map(|item| item.id.get()),
        Some(90),
        "the row did not land after the one playing"
    );
    assert_eq!(player.queue().len(), 4);
    Ok(())
}

#[test]
fn moving_a_row_reorders_the_queue_without_disturbing_the_stream() -> Result<()> {
    let tree = Tree::new();
    let source = pcm(16, FRAMES);

    let paths: Vec<PathBuf> = (0..3)
        .map(|n| tree.write(&format!("{n}.wav"), &source.file))
        .collect();

    let (player, graph) = player(vec![sink(&[SampleRate::HZ_44100], &[SampleFormat::S16])])?;

    player.send(Command::Load {
        items: (0..3).map(|n| track(&paths[n], n as u64 + 1)).collect(),
        start_at: 0,
        autoplay: true,
    })?;
    wait_for(&player, playing, "the first track to open");

    player
        .request(Command::Move {
            rows: Span::one(2),
            to: 0,
        })?
        .wait_for(PATIENCE)?;
    wait_for(
        &player,
        |player| {
            player
                .queue()
                .first()
                .is_some_and(|item| item.id.get() == 3)
        },
        "the moved row to publish",
    );

    assert_eq!(
        player.state().queue_position,
        Some(1),
        "the playing row did not slide down"
    );
    assert_eq!(player.state().current.map(|track| track.id.get()), Some(1));
    assert_eq!(graph.lock().opens, 1, "a move reopened the stream");
    assert!(playing(&player), "a move stopped the transport");

    let order: Vec<u64> = player.queue().iter().map(|item| item.id.get()).collect();

    assert_eq!(order, vec![3, 1, 2]);

    player
        .request(Command::Move {
            rows: Span::one(1),
            to: 2,
        })?
        .wait_for(PATIENCE)?;
    wait_for(
        &player,
        |player| player.state().queue_position == Some(2),
        "the playing row to follow the move",
    );

    assert_eq!(player.state().current.map(|track| track.id.get()), Some(1));

    let outcome = player
        .request(Command::Move {
            rows: Span::one(0),
            to: 9,
        })?
        .wait_for(PATIENCE);

    assert!(outcome.is_err(), "a row past the end was moved");
    Ok(())
}

#[test]
fn a_named_sink_binds_when_the_device_turns_up_rather_than_at_startup() -> Result<()> {
    let tree = Tree::new();
    let source = pcm(16, FRAMES);

    let first = tree.write("first.wav", &source.file);
    let second = tree.write("second.wav", &source.file);

    let (backend, graph) = FakeSink::new(vec![sink(&[SampleRate::HZ_44100], &[SampleFormat::S16])]);
    let wanted = NodeName::new("alsa_output.usb");

    let player = Player::with_backend(
        EngineConfig {
            sink: Some(wanted.clone()),
            ..config()
        },
        move |_| Ok(Box::new(backend)),
    )?;

    player.send(Command::Load {
        items: vec![track(&first, 1), track(&second, 2)],
        start_at: 0,
        autoplay: true,
    })?;
    wait_for(
        &player,
        playing,
        "the stream to open on the only device there",
    );

    assert_eq!(
        player.state().output.map(|output| output.sink),
        Some(SinkId::new(1)),
        "a device that was not in the graph was bound anyway"
    );

    announce(&graph, arriving());

    player.request(Command::Next)?.wait_for(PATIENCE)?;
    wait_for(
        &player,
        |player| {
            player
                .state()
                .output
                .is_some_and(|output| output.sink == SinkId::new(2))
                && graph.lock().requests.last().map(|request| request.target)
                    == Some(Some(SinkId::new(2)))
        },
        "the named device to take over once it turned up, and the graph to be asked for it",
    );
    Ok(())
}

#[test]
fn a_player_answers_before_its_first_survey_and_says_when_that_survey_has_landed() -> Result<()> {
    const A_GLANCE: Duration = Duration::from_millis(50);

    let tree = Tree::new();
    let source = pcm(16, FRAMES);

    let path = tree.write("track.wav", &source.file);
    let (backend, graph) = FakeSink::new(vec![sink(&[SampleRate::HZ_44100], &[SampleFormat::S16])]);
    let (open_the_gate, gate) = unbounded::<()>();

    graph.lock().survey_gate = Some(gate);

    let (answer, answered) = unbounded();

    thread::spawn(move || {
        let _ = answer.send(Player::with_backend(config(), move |_| {
            Ok(Box::new(backend))
        }));
    });

    let player = answered
        .recv_timeout(PATIENCE)
        .expect("the player to answer while its first survey is out")?;

    player.send(Command::Load {
        items: vec![track(&path, 1)],
        start_at: 0,
        autoplay: true,
    })?;

    assert!(
        player.sinks_once_surveyed(A_GLANCE).is_empty(),
        "the sink list was published before the survey answered"
    );

    graph.lock().survey_gate = None;
    drop(open_the_gate);

    assert_eq!(player.sinks_once_surveyed(PATIENCE).len(), 1);

    wait_for(&player, playing, "the row loaded before the survey to play");
    Ok(())
}

#[test]
fn a_sink_list_with_no_devices_fails_the_load_rather_than_playing_silence() -> Result<()> {
    let tree = Tree::new();
    let source = pcm(16, 4_000);

    let path = tree.write("track.wav", &source.file);

    let (player, graph) = player(Vec::new())?;
    let outcome = player
        .request(Command::Load {
            items: vec![track(&path, 1)],
            start_at: 0,
            autoplay: true,
        })?
        .wait_for(PATIENCE);

    assert!(outcome.is_err(), "a queue with no sink started playing");
    assert_eq!(graph.lock().opens, 0);
    Ok(())
}

#[test]
fn a_load_onto_a_list_with_no_devices_is_refused_without_asking_the_graph_again() -> Result<()> {
    let tree = Tree::new();
    let source = pcm(16, 4_000);

    let path = tree.write("track.wav", &source.file);

    let (player, graph) = player(Vec::new())?;
    let asked = graph.lock().enumerations;
    let outcome = player
        .request(Command::Load {
            items: vec![track(&path, 1)],
            start_at: 0,
            autoplay: true,
        })?
        .wait_for(PATIENCE);

    assert!(outcome.is_err(), "a queue with no sink started playing");
    assert_eq!(
        graph.lock().enumerations,
        asked,
        "a list nothing had announced a change to was asked about again"
    );
    Ok(())
}

#[test]
fn a_load_while_the_survey_is_out_is_answered_at_once_and_bound_once_it_comes_back() -> Result<()> {
    let tree = Tree::new();
    let source = pcm(16, FRAMES);

    let path = tree.write("track.wav", &source.file);

    let (player, graph) = player(Vec::new())?;
    let (open_the_gate, gate) = unbounded::<()>();

    graph.lock().survey_gate = Some(gate);

    let asked = graph.lock().enumerations;

    announce(&graph, sink(&[SampleRate::HZ_44100], &[SampleFormat::S16]));
    wait_for(
        &player,
        |_| graph.lock().enumerations > asked,
        "the survey to be asked about the device that appeared",
    );
    player
        .request(Command::Load {
            items: vec![track(&path, 1)],
            start_at: 0,
            autoplay: true,
        })?
        .wait_for(PATIENCE)?;

    assert_eq!(
        graph.lock().opens,
        0,
        "a stream opened before the survey answered"
    );

    drop(open_the_gate);
    wait_for(
        &player,
        playing,
        "the row to bind once the survey brought the device",
    );

    assert_eq!(graph.lock().opens, 1);
    Ok(())
}

#[test]
fn play_pressed_while_the_survey_is_out_binds_the_row_once_it_comes_back() -> Result<()> {
    let tree = Tree::new();
    let source = pcm(16, FRAMES);

    let path = tree.write("track.wav", &source.file);

    let (player, graph) = player(Vec::new())?;
    let outcome = player
        .request(Command::Load {
            items: vec![track(&path, 1)],
            start_at: 0,
            autoplay: true,
        })?
        .wait_for(PATIENCE);

    assert!(outcome.is_err(), "a queue with no sink started playing");

    let (open_the_gate, gate) = unbounded::<()>();

    graph.lock().survey_gate = Some(gate);

    let asked = graph.lock().enumerations;

    announce(&graph, sink(&[SampleRate::HZ_44100], &[SampleFormat::S16]));
    wait_for(
        &player,
        |_| graph.lock().enumerations > asked,
        "the survey to be asked about the device that appeared",
    );
    player.request(Command::Play)?.wait_for(PATIENCE)?;

    assert_eq!(
        graph.lock().opens,
        0,
        "a stream opened before the survey answered"
    );

    drop(open_the_gate);
    wait_for(
        &player,
        playing,
        "the row to bind once the survey brought the device",
    );
    Ok(())
}

#[test]
fn the_first_play_pause_after_a_load_that_found_no_device_plays() -> Result<()> {
    let tree = Tree::new();
    let source = pcm(16, FRAMES);

    let path = tree.write("track.wav", &source.file);

    let (player, graph) = player(Vec::new())?;
    let outcome = player
        .request(Command::Load {
            items: vec![track(&path, 1)],
            start_at: 0,
            autoplay: true,
        })?
        .wait_for(PATIENCE);

    assert!(outcome.is_err(), "a queue with no sink started playing");

    announce(&graph, sink(&[SampleRate::HZ_44100], &[SampleFormat::S16]));
    thread::sleep(A_SHORT_DOZE);
    player
        .request(Command::TogglePlayPause)?
        .wait_for(PATIENCE)?;

    wait_for(&player, playing, "the first press to play");

    assert_eq!(graph.lock().opens, 1);
    Ok(())
}

#[test]
fn a_pause_while_the_row_waits_for_a_device_says_it_is_paused() -> Result<()> {
    let (player, graph, _) =
        two_rows_playing_over(vec![sink(&[SampleRate::HZ_44100], &[SampleFormat::S16])])?;
    let block = BLOCK_FRAMES * frame_bytes(SampleFormat::S16);

    play_until(
        &player,
        &graph,
        block,
        |_, graph| graph.played.len() >= block,
        "the first block to play",
    );

    fail_the_stream_as_the_graph_becomes(&graph, Vec::clear);
    wait_for(
        &player,
        |player| player.state().playback == PlaybackState::Buffering && bound_to(player).is_none(),
        "the row to wait for a device",
    );
    player
        .request(Command::TogglePlayPause)?
        .wait_for(PATIENCE)?;

    assert!(paused(&player), "{}", transport(&player));
    Ok(())
}

#[test]
fn a_source_that_is_not_the_local_files_reaches_the_graph_the_same_way() -> Result<()> {
    let source = pcm(16, FRAMES);
    let named = SourceId::new("held").expect("a lowercase name");

    let sources = Sources::local().and(Arc::new(InMemory {
        source: named.clone(),
        key: "tracks/1.wav".to_owned(),
        bytes: source.file.clone(),
    }));
    let location = MediaLocation::new(named, "tracks/1.wav");

    let (player, graph) = player_over(
        vec![sink(&[SampleRate::HZ_44100], &[SampleFormat::S16])],
        Arc::new(sources),
    )?;

    player.send(Command::Load {
        items: vec![QueueItem {
            id: TrackId::new(1).expect("a non-zero track id"),
            location: location.clone(),
            span: None,
        }],
        start_at: 0,
        autoplay: true,
    })?;

    let wanted = source.stream.len();

    play_until(
        &player,
        &graph,
        BLOCK_FRAMES * frame_bytes(SampleFormat::S16),
        |_, graph| graph.played.len() >= wanted,
        "a track held in memory to reach the graph",
    );

    assert_eq!(
        graph.lock().played,
        source.stream,
        "a source that is not the local files did not survive the stream"
    );
    assert_eq!(
        player.digest().map(|digest| digest.location.clone()),
        Some(location),
        "the inspector was told a different location than the one that played"
    );
    Ok(())
}

#[test]
fn a_source_slow_to_open_leaves_the_engine_answering_while_it_waits() -> Result<()> {
    const ANSWERED_WITHIN: Duration = Duration::from_millis(500);

    let source = pcm(16, FRAMES);
    let named = SourceId::new("slow").expect("a lowercase name");
    let open = Arc::new(AtomicBool::new(false));

    let sources = Sources::local().and(Arc::new(Gated {
        source: named.clone(),
        bytes: source.file.clone(),
        open: Arc::clone(&open),
    }));

    let (player, graph) = player_over(
        vec![sink(&[SampleRate::HZ_44100], &[SampleFormat::S16])],
        Arc::new(sources),
    )?;
    let loaded = player.request(Command::Load {
        items: vec![QueueItem {
            id: TrackId::new(1).expect("a non-zero track id"),
            location: MediaLocation::new(named, "tracks/1.wav"),
            span: None,
        }],
        start_at: 0,
        autoplay: true,
    })?;

    loaded.wait_for(ANSWERED_WITHIN)?;
    player
        .request(Command::SetVolume(
            Volume::new(0.5).expect("half is a volume"),
        ))?
        .wait_for(ANSWERED_WITHIN)?;

    assert_eq!(
        player.state().playback,
        PlaybackState::Buffering,
        "a track still opening was not said to be loading"
    );
    assert_eq!(graph.lock().opens, 0);

    open.store(true, Ordering::Release);

    let wanted = source.stream.len();

    play_until(
        &player,
        &graph,
        BLOCK_FRAMES * frame_bytes(SampleFormat::S16),
        |_, graph| graph.played.len() >= wanted,
        "a track that opened slowly to reach the graph",
    );
    Ok(())
}

#[test]
fn a_moment_asked_while_a_track_opens_lands_by_the_rate_it_opens_at() -> Result<()> {
    const OPENS_AT: u32 = 8_000;
    const ANSWERED_WITHIN: Duration = Duration::from_millis(500);

    let named = SourceId::new("slow").expect("a lowercase name");
    let open = Arc::new(AtomicBool::new(false));

    let sources = Sources::local().and(Arc::new(Gated {
        source: named.clone(),
        bytes: sixteen_bit_stereo_at(OPENS_AT, pcm(16, FRAMES).file),
        open: Arc::clone(&open),
    }));
    let at_the_rate_it_opens_at = |seconds: u64| Frames(u64::from(OPENS_AT) * seconds);

    let (player, _graph) = player_over(
        vec![sink(&[SampleRate::HZ_44100], &[SampleFormat::S16])],
        Arc::new(sources),
    )?;

    player
        .request(Command::Load {
            items: vec![QueueItem {
                id: TrackId::new(1).expect("a non-zero track id"),
                location: MediaLocation::new(named, "tracks/1.wav"),
                span: None,
            }],
            start_at: 0,
            autoplay: true,
        })?
        .wait_for(ANSWERED_WITHIN)?;
    player.request(Command::Pause)?.wait_for(ANSWERED_WITHIN)?;
    player
        .request(Command::SeekToMoment(Duration::from_secs(1)))?
        .wait_for(ANSWERED_WITHIN)?;

    assert!(player.state().current.is_none());

    open.store(true, Ordering::Release);
    wait_for(
        &player,
        |player| player.state().current.is_some(),
        "the paused track to land",
    );

    let landed = player.state().current.map(|track| track.position);

    player
        .request(Command::SeekToMoment(Duration::from_secs(2)))?
        .wait_for(ANSWERED_WITHIN)?;

    let moved = player.state().current.map(|track| track.position);

    assert_eq!(landed, Some(at_the_rate_it_opens_at(1)));
    assert_eq!(moved, Some(at_the_rate_it_opens_at(2)));
    Ok(())
}

#[test]
fn a_pause_while_a_track_opens_is_published_as_paused_before_it_lands() -> Result<()> {
    const ANSWERED_WITHIN: Duration = Duration::from_millis(500);

    let source = pcm(16, FRAMES);
    let named = SourceId::new("slow").expect("a lowercase name");
    let open = Arc::new(AtomicBool::new(false));

    let sources = Sources::local().and(Arc::new(Gated {
        source: named.clone(),
        bytes: source.file.clone(),
        open: Arc::clone(&open),
    }));

    let (player, graph) = player_over(
        vec![sink(&[SampleRate::HZ_44100], &[SampleFormat::S16])],
        Arc::new(sources),
    )?;

    player
        .request(Command::Load {
            items: vec![QueueItem {
                id: TrackId::new(1).expect("a non-zero track id"),
                location: MediaLocation::new(named, "tracks/1.wav"),
                span: None,
            }],
            start_at: 0,
            autoplay: true,
        })?
        .wait_for(ANSWERED_WITHIN)?;
    player.request(Command::Pause)?.wait_for(ANSWERED_WITHIN)?;

    assert_eq!(
        player.state().playback,
        PlaybackState::Paused,
        "a track paused while it opened was still said to be loading"
    );

    open.store(true, Ordering::Release);
    wait_for(
        &player,
        |player| player.state().current.is_some(),
        "the paused track to land",
    );

    assert_eq!(player.state().playback, PlaybackState::Paused);
    assert_eq!(graph.lock().opens, 0);
    Ok(())
}

#[test]
fn a_sleep_timer_due_while_a_track_opens_leaves_it_paused_once_open() -> Result<()> {
    let source = pcm(16, FRAMES);
    let named = SourceId::new("slow").expect("a lowercase name");
    let open = Arc::new(AtomicBool::new(false));

    let sources = Sources::local().and(Arc::new(Gated {
        source: named.clone(),
        bytes: source.file.clone(),
        open: Arc::clone(&open),
    }));

    let (player, graph) = player_over(
        vec![sink(&[SampleRate::HZ_44100], &[SampleFormat::S16])],
        Arc::new(sources),
    )?;

    player
        .request(Command::Load {
            items: vec![QueueItem {
                id: TrackId::new(1).expect("a non-zero track id"),
                location: MediaLocation::new(named, "tracks/1.wav"),
                span: None,
            }],
            start_at: 0,
            autoplay: true,
        })?
        .wait_for(PATIENCE)?;
    player
        .request(Command::SleepUntil(Some(Until::After(A_SHORT_DOZE))))?
        .wait_for(PATIENCE)?;
    wait_for(
        &player,
        |player| dozing(player).is_none(),
        "the sleep timer to be due",
    );

    open.store(true, Ordering::Release);
    wait_for(
        &player,
        |player| plays(player, 1),
        "the track to open once its source answered",
    );
    thread::sleep(A_SHORT_DOZE);

    assert!(paused(&player), "{}", transport(&player));
    assert!(
        !graph.lock().active,
        "the music played on past the sleep timer"
    );
    Ok(())
}

#[test]
fn a_source_that_refuses_after_a_wait_is_passed_over_for_the_next_row() -> Result<()> {
    let source = pcm(16, FRAMES);
    let named = SourceId::new("slow").expect("a lowercase name");
    let open = Arc::new(AtomicBool::new(false));

    let sources = Sources::local().and(Arc::new(Gated {
        source: named.clone(),
        bytes: source.file.clone(),
        open: Arc::clone(&open),
    }));

    let (player, graph) = player_over(
        vec![sink(&[SampleRate::HZ_44100], &[SampleFormat::S16])],
        Arc::new(sources),
    )?;

    player.send(Command::Load {
        items: vec![
            QueueItem {
                id: TrackId::new(1).expect("a non-zero track id"),
                location: MediaLocation::new(named.clone(), "refused"),
                span: None,
            },
            QueueItem {
                id: TrackId::new(2).expect("a non-zero track id"),
                location: MediaLocation::new(named, "tracks/2.wav"),
                span: None,
            },
        ],
        start_at: 0,
        autoplay: true,
    })?;
    open.store(true, Ordering::Release);

    let wanted = source.stream.len();

    play_until(
        &player,
        &graph,
        BLOCK_FRAMES * frame_bytes(SampleFormat::S16),
        |player, graph| {
            graph.played.len() >= wanted
                && player.state().current.map(|track| track.id.get()) == Some(2)
        },
        "the row after one that would not open to reach the graph",
    );

    assert!(
        player
            .events()
            .try_iter()
            .any(|event| matches!(event, Event::Failed { track, .. } if track.get() == 1)),
        "the row that would not open was not said to have failed"
    );
    Ok(())
}

#[test]
fn a_source_that_serves_one_handle_plays_without_the_layout_the_inspector_draws() -> Result<()> {
    let source = pcm(16, FRAMES);
    let named = SourceId::new("once").expect("a lowercase name");

    let sources = Sources::local().and(Arc::new(ServesOnce {
        source: named.clone(),
        key: "tracks/1.wav".to_owned(),
        bytes: source.file.clone(),
        served: AtomicU64::new(0),
    }));
    let location = MediaLocation::new(named, "tracks/1.wav");

    let (player, graph) = player_over(
        vec![sink(&[SampleRate::HZ_44100], &[SampleFormat::S16])],
        Arc::new(sources),
    )?;

    player.send(Command::Load {
        items: vec![QueueItem {
            id: TrackId::new(1).expect("a non-zero track id"),
            location,
            span: None,
        }],
        start_at: 0,
        autoplay: true,
    })?;

    let wanted = source.stream.len();

    play_until(
        &player,
        &graph,
        BLOCK_FRAMES * frame_bytes(SampleFormat::S16),
        |_, graph| graph.played.len() >= wanted,
        "a track whose second open is refused to reach the graph",
    );

    assert_eq!(
        graph.lock().played,
        source.stream,
        "a source that serves one handle did not survive the stream"
    );
    assert!(
        player
            .digest()
            .is_some_and(|digest| digest.layout.is_none()),
        "a box layout was drawn from a handle the source never served"
    );
    Ok(())
}

#[test]
fn a_queue_row_cut_to_a_span_hands_the_graph_that_span_and_stops() -> Result<()> {
    let source = pcm(16, FRAMES);
    let named = SourceId::new("held").expect("a lowercase name");

    let sources = Sources::local().and(Arc::new(InMemory {
        source: named.clone(),
        key: "album.wav".to_owned(),
        bytes: source.file.clone(),
    }));
    let location = MediaLocation::new(named, "album.wav");

    let start = Frames(1_000);
    let end = Frames(4_000);
    let stride = frame_bytes(SampleFormat::S16);

    let wanted = source.stream[start.get() as usize * stride..end.get() as usize * stride].to_vec();

    let (player, graph) = player_over(
        vec![sink(&[SampleRate::HZ_44100], &[SampleFormat::S16])],
        Arc::new(sources),
    )?;

    player.send(Command::Load {
        items: vec![QueueItem {
            id: TrackId::new(1).expect("a non-zero track id"),
            location: location.clone(),
            span: Some(FrameSpan::between(start, end)),
        }],
        start_at: 0,
        autoplay: true,
    })?;

    play_until(
        &player,
        &graph,
        BLOCK_FRAMES * stride,
        |_, graph| graph.played.len() >= wanted.len(),
        "a span to reach the graph",
    );

    assert_eq!(
        graph.lock().played,
        wanted,
        "the graph was handed something other than the span the row names"
    );
    assert_eq!(
        player.state().current.and_then(|track| track.duration),
        Some(end.saturating_sub(start)),
        "a row cut to a span reported a length that is not the span's"
    );
    Ok(())
}

const SHEET: &str = r#"PERFORMER "Example Band"
TITLE "Low Tide"
FILE "Low Tide.wav" WAVE
  TRACK 01 AUDIO
    TITLE "Paper Boats"
    REM REPLAYGAIN_TRACK_GAIN -3.00 dB
    INDEX 01 00:00:00
  TRACK 02 AUDIO
    TITLE "Slow Water"
    REM REPLAYGAIN_TRACK_GAIN -7.06 dB
    INDEX 01 00:00:15
"#;

const MINUTE_OF_FRAMES: usize = RATE as usize * 60;
const PROFILED_SECONDS: usize = 64;

#[test]
fn a_long_decode_publishes_its_digest_fewer_times_than_it_gains_a_point_and_each_only_adds_to_the_last()
-> Result<()> {
    let tree = Tree::new();
    let path = tree.write("long.wav", &steady(1_000, MINUTE_OF_FRAMES * 3));
    let (player, graph) = player(vec![sink(&[SampleRate::HZ_44100], &[SampleFormat::S16])])?;

    player.send(Command::Load {
        items: vec![track(&path, 1)],
        start_at: 0,
        autoplay: true,
    })?;

    let mut digests = Vec::new();

    play_paced_within(
        &player,
        &graph,
        BLOCK_FRAMES * frame_bytes(SampleFormat::S16),
        PULL_TIMES_REAL_TIME_AT_MOST,
        Duration::from_secs(PROFILED_SECONDS as u64) + PATIENCE,
        |player, _| {
            if let Some(digest) = player.digest()
                && digests
                    .last()
                    .is_none_or(|last| !Arc::ptr_eq(last, &digest))
            {
                digests.push(digest);
            }
            digests.last().is_some_and(|digest| {
                digest
                    .profile
                    .as_ref()
                    .is_some_and(|profile| profile.series.len() >= PROFILED_SECONDS)
            })
        },
        "sixty-four seconds of the stream to be profiled",
    );

    let points = |digest: &Arc<resonate_engine::StreamDigest>| {
        digest
            .profile
            .as_ref()
            .map_or(0, |profile| profile.series.len())
    };
    let gained = points(digests.last().expect("a digest")) - points(&digests[0]);

    assert!(
        digests.len() < gained,
        "{} digests for {gained} points",
        digests.len()
    );

    for pair in digests.windows(2) {
        assert!(pair[1].only_grew_from(&pair[0]));
    }

    let mut elsewhere = (**digests.last().expect("a digest")).clone();

    elsewhere.profiled_from = Frames(RATE as u64);

    assert!(!elsewhere.only_grew_from(&digests[0]));
    Ok(())
}

#[test]
fn a_row_a_sheet_cut_it_out_of_plays_at_the_gain_that_sheet_declares_for_it() -> Result<()> {
    let tree = Tree::new();
    let file = tree.write("Low Tide.wav", &pcm(16, FRAMES).file);

    tree.write("Low Tide.cue", SHEET.as_bytes());

    let (player, graph) = settled_over(
        vec![sink(&[SampleRate::HZ_44100], &[SampleFormat::S16])],
        Arc::new(Sources::local()),
        EngineConfig {
            replay_gain: ReplayGainMode::Track,
            ..config()
        },
    )?;

    player.send(Command::Load {
        items: vec![QueueItem {
            id: TrackId::new(1).expect("a non-zero track id"),
            location: MediaLocation::local(&file),
            span: Some(FrameSpan::between(SECOND_ROW, Frames(FRAMES as u64))),
        }],
        start_at: 0,
        autoplay: true,
    })?;

    play_until(
        &player,
        &graph,
        BLOCK_FRAMES * frame_bytes(SampleFormat::S16),
        |player, _| player.digest().is_some(),
        "the row to be opened",
    );

    let digest = player.digest().expect("a digest for the row being played");

    assert_eq!(
        digest.info.tags.title.as_deref(),
        Some("Slow Water"),
        "the row was billed as the file it was cut out of"
    );
    assert_eq!(
        digest.replay_gain.gain,
        Decibels::new(-7.06).ok(),
        "the row plays at the gain the file declares rather than its own"
    );
    Ok(())
}

const PEAK_NORMALISED: &str = r#"FILE "Normalised.wav" WAVE
  TRACK 01 AUDIO
    TITLE "Full Scale"
    REM REPLAYGAIN_TRACK_GAIN +6.00 dB
    REM REPLAYGAIN_TRACK_PEAK 1.000000
    INDEX 01 00:00:00
"#;

#[test]
fn a_boost_its_full_scale_peak_caps_at_unity_reaches_the_graph_byte_for_byte() -> Result<()> {
    for dither in [DitherKind::None, DitherKind::Triangular] {
        let tree = Tree::new();
        let source = pcm(16, FRAMES);

        let file = tree.write("Normalised.wav", &source.file);

        tree.write("Normalised.cue", PEAK_NORMALISED.as_bytes());

        let (player, graph) = settled_over(
            vec![sink(&[SampleRate::HZ_44100], &[SampleFormat::S16])],
            Arc::new(Sources::local()),
            EngineConfig {
                replay_gain: ReplayGainMode::Track,
                dither,
                ..config()
            },
        )?;

        player.send(Command::Load {
            items: vec![QueueItem {
                id: TrackId::new(1).expect("a non-zero track id"),
                location: MediaLocation::local(&file),
                span: Some(FrameSpan::between(Frames::ZERO, Frames(FRAMES as u64))),
            }],
            start_at: 0,
            autoplay: true,
        })?;

        let wanted = source.stream.len();
        let mut mode = None;
        let mut applied = None;

        play_until(
            &player,
            &graph,
            BLOCK_FRAMES * frame_bytes(SampleFormat::S16),
            |player, graph| {
                if let Some(output) = player.state().output {
                    mode = Some(output.mode);
                }

                if let Some(digest) = player.digest() {
                    applied = Some(digest.replay_gain);
                }
                mode.is_some() && applied.is_some() && graph.played.len() >= wanted
            },
            "the whole track to reach the graph",
        );

        assert_eq!(
            applied.and_then(|applied| applied.gain),
            Decibels::new(6.0).ok(),
            "the sheet's boost never reached the engine, so nothing was proved"
        );
        assert_eq!(
            applied.and_then(|applied| applied.peak),
            Gain::new(1.0).ok()
        );

        let graph = graph.lock();

        assert_eq!(
            graph.played.get(..wanted),
            Some(source.stream.as_slice()),
            "a boost capped at unity changed the samples with {dither:?} dither"
        );
        assert_eq!(
            mode,
            Some(OutputMode::BitPerfect),
            "a boost capped at unity left the bit-perfect path with {dither:?} dither"
        );
        assert_eq!(
            graph.requests.first().map(|request| request.no_convert),
            Some(true)
        );
    }
    Ok(())
}

#[test]
fn a_dsd_track_reaches_a_dop_capable_sink_with_its_markers_intact() -> Result<()> {
    let named = SourceId::new("held").expect("a lowercase name");
    let sources = Sources::local().and(Arc::new(InMemory {
        source: named.clone(),
        key: "tone.dsf".to_owned(),
        bytes: dsf_tone(),
    }));
    let location = MediaLocation::new(named, "tone.dsf");

    let (player, graph) = settled_over(
        vec![sink(&[SampleRate::HZ_176400], &[SampleFormat::S24])],
        Arc::new(sources),
        EngineConfig {
            dop: true,
            ..config()
        },
    )?;

    player.send(Command::Load {
        items: vec![QueueItem::whole(
            TrackId::new(1).expect("a non-zero track id"),
            location,
        )],
        start_at: 0,
        autoplay: true,
    })?;

    let stride = frame_bytes(SampleFormat::S24);

    play_until(
        &player,
        &graph,
        BLOCK_FRAMES * stride,
        |_, graph| graph.played.len() >= 512 * stride,
        "a DoP stream to reach the graph",
    );

    let played = graph.lock().played.clone();
    let words = played.as_chunks::<4>().0.to_vec();

    assert!(
        !words.is_empty(),
        "the graph was handed no DoP words at all"
    );

    for (index, word) in words.iter().enumerate().take(256) {
        let frame = index / usize::from(CHANNELS);
        let wanted = if frame % 2 == 0 { 0x05 } else { 0xFA };

        assert_eq!(
            word[2], wanted,
            "word {index} reached the graph carrying {:#04x} where a DAC reads {wanted:#04x}",
            word[2]
        );
    }
    Ok(())
}

#[test]
fn dop_rows_play_on_through_one_stream_with_no_drain_no_gap_and_the_marker_unbroken_across_them()
-> Result<()> {
    let named = SourceId::new("held").expect("a lowercase name");
    let sources = Sources::local().and(Arc::new(InMemory {
        source: named.clone(),
        key: "odd.dsf".to_owned(),
        bytes: dsf_tone_short_by(1),
    }));
    let location = MediaLocation::new(named, "odd.dsf");
    let row = |id| {
        QueueItem::whole(
            TrackId::new(id).expect("a non-zero track id"),
            location.clone(),
        )
    };
    let lanes = usize::from(CHANNELS);
    let stride = frame_bytes(SampleFormat::S24);

    let (player, graph) = settled_over(
        vec![sink(&[SampleRate::HZ_176400], &[SampleFormat::S24])],
        Arc::new(sources),
        EngineConfig {
            dop: true,
            ..config()
        },
    )?;

    player.send(Command::Load {
        items: vec![row(1), row(2), row(3)],
        start_at: 0,
        autoplay: true,
    })?;
    wait_for(&player, playing, "the first DoP row to open");

    let frames = player
        .state()
        .current
        .and_then(|current| current.duration)
        .map(|duration| duration.get() as usize)
        .expect("a DSF row names its length");

    assert_eq!(
        frames % 2,
        1,
        "an even row cannot break the marker, so nothing was proved"
    );

    play_fed_until(
        &player,
        &graph,
        BLOCK_FRAMES * stride,
        |_, graph| graph.played.len() >= 2 * frames * stride,
        "two DoP rows to reach the graph",
    );

    let graph = graph.lock();
    let words = graph.played.as_chunks::<4>().0;
    let heard = words
        .get(..2 * frames * lanes)
        .expect("both rows were played");
    let (leaving, entering) = heard.split_at(frames * lanes);

    for (index, word) in heard.iter().enumerate() {
        let frame = index / lanes;
        let wanted = if frame % 2 == 0 { 0x05 } else { 0xFA };

        assert_eq!(
            word[2], wanted,
            "word {index} (frame {frame}, the boundary at {frames}) broke the marker sequence"
        );
    }

    for (index, (left, entered)) in leaving.iter().zip(entering).enumerate() {
        assert_eq!(
            [left[0], left[1]],
            [entered[0], entered[1]],
            "word {index} of the entering row was not its own music right behind the leaving row"
        );
    }

    assert_eq!(
        graph.opens, 1,
        "the second DoP row opened a stream of its own"
    );
    assert_eq!(
        graph.closes, 0,
        "the DoP stream was closed between the rows"
    );
    assert_eq!(
        graph.drains, 0,
        "the graph was asked to drain between the DoP rows"
    );
    Ok(())
}

#[test]
fn a_seek_on_a_dop_stream_marks_the_prime_window_rather_than_dropping_the_carrier() -> Result<()> {
    let named = SourceId::new("held").expect("a lowercase name");
    let sources = Sources::local().and(Arc::new(InMemory {
        source: named.clone(),
        key: "tone.dsf".to_owned(),
        bytes: dsf_tone(),
    }));
    let location = MediaLocation::new(named, "tone.dsf");

    let (player, graph) = settled_over(
        vec![sink(&[SampleRate::HZ_176400], &[SampleFormat::S24])],
        Arc::new(sources),
        EngineConfig {
            dop: true,
            buffer: Duration::from_millis(20),
            ..config()
        },
    )?;

    player.send(Command::Load {
        items: vec![QueueItem::whole(
            TrackId::new(1).expect("a non-zero track id"),
            location,
        )],
        start_at: 0,
        autoplay: true,
    })?;

    let stride = frame_bytes(SampleFormat::S24);
    let block = BLOCK_FRAMES * stride;

    play_until(
        &player,
        &graph,
        block,
        |_, graph| graph.played.len() >= block,
        "the first block to play",
    );

    player
        .request(Command::Seek(Frames(4_096)))?
        .wait_for(PATIENCE)?;

    let primed = {
        let mut held = graph.lock();

        held.played.clear();

        assert_eq!(
            held.pull(block),
            block,
            "the prime window handed the graph a gap rather than its carrier"
        );
        held.played.clone()
    };

    for (index, word) in primed.as_chunks::<4>().0.iter().enumerate() {
        let frame = index / usize::from(CHANNELS);
        let wanted = if frame % 2 == 0 { 0x05 } else { 0xFA };

        assert_eq!(
            word[2], wanted,
            "word {index} of the prime window left the marker a DAC locks onto"
        );
        assert_eq!(
            [word[0], word[1]],
            [0x69, 0x69],
            "word {index} of the prime window was not a silent DSD pair"
        );
    }
    Ok(())
}

#[test]
fn a_dop_stream_turned_down_and_back_up_is_marked_again_within_the_track() -> Result<()> {
    let named = SourceId::new("held").expect("a lowercase name");
    let sources = Sources::local().and(Arc::new(InMemory {
        source: named.clone(),
        key: "tone.dsf".to_owned(),
        bytes: dsf_tone(),
    }));
    let location = MediaLocation::new(named, "tone.dsf");

    let (player, graph) = settled_over(
        vec![sink(&[SampleRate::HZ_176400], &[SampleFormat::S24])],
        Arc::new(sources),
        EngineConfig {
            dop: true,
            ..config()
        },
    )?;

    player.send(Command::Load {
        items: vec![QueueItem::whole(
            TrackId::new(1).expect("a non-zero track id"),
            location,
        )],
        start_at: 0,
        autoplay: true,
    })?;

    let stride = frame_bytes(SampleFormat::S24);

    play_until(
        &player,
        &graph,
        BLOCK_FRAMES * stride,
        |player, graph| {
            player.state().output.map(|output| output.mode) == Some(OutputMode::BitPerfect)
                && graph.played.len() >= 64 * stride
        },
        "a DoP stream to reach the graph",
    );

    player
        .request(Command::SetVolume(Volume::new(0.5).expect("half volume")))?
        .wait_for(PATIENCE)?;
    play_until(
        &player,
        &graph,
        BLOCK_FRAMES * stride,
        |player, _| player.state().output.map(|output| output.mode) == Some(OutputMode::Converted),
        "a DoP stream turned down to be decimated",
    );

    player
        .request(Command::SetVolume(Volume::MAX))?
        .wait_for(PATIENCE)?;
    play_until(
        &player,
        &graph,
        BLOCK_FRAMES * stride,
        |player, _| player.state().output.map(|output| output.mode) == Some(OutputMode::BitPerfect),
        "a decimated stream brought back to full volume to be marked again within the track",
    );

    let marked_from = graph.lock().played.len();

    play_until(
        &player,
        &graph,
        BLOCK_FRAMES * stride,
        |_, graph| graph.played.len() >= marked_from + 512 * stride,
        "the stream to play on after it was marked again",
    );

    let played = graph.lock().played.clone();
    let tail = played
        .get(played.len() - 256 * stride..)
        .unwrap_or_default();

    assert!(
        tail.as_chunks::<4>()
            .0
            .windows(2)
            .all(|pair| matches!((pair[0][2], pair[1][2]), (0x05 | 0xFA, 0x05 | 0xFA))),
        "the stream marked again carried no DoP markers"
    );
    Ok(())
}

#[test]
fn a_dop_stream_whose_device_turns_the_volume_keeps_its_stream_across_volume_and_mute_changes()
-> Result<()> {
    let named = SourceId::new("held").expect("a lowercase name");
    let sources = Sources::local().and(Arc::new(InMemory {
        source: named.clone(),
        key: "tone.dsf".to_owned(),
        bytes: dsf_tone(),
    }));
    let location = MediaLocation::new(named, "tone.dsf");
    let hardware = SinkInfo {
        port: Some(SinkPort {
            description: "Headphones".to_owned(),
            plugged: Plugged::Yes,
            hardware_volume: HardwareVolume::Yes,
            volume: Gain::new(1.0).ok(),
            muted: false,
        }),
        ..sink(&[SampleRate::HZ_176400], &[SampleFormat::S24])
    };

    let (player, graph) = settled_over(
        vec![hardware],
        Arc::new(sources),
        EngineConfig {
            dop: true,
            device_volume: true,
            ..config()
        },
    )?;

    player.send(Command::Load {
        items: vec![QueueItem::whole(
            TrackId::new(1).expect("a non-zero track id"),
            location,
        )],
        start_at: 0,
        autoplay: true,
    })?;

    let stride = frame_bytes(SampleFormat::S24);

    play_until(
        &player,
        &graph,
        BLOCK_FRAMES * stride,
        |player, graph| {
            player.state().output.map(|output| output.mode) == Some(OutputMode::BitPerfect)
                && graph.played.len() >= 64 * stride
        },
        "a DoP stream to open on a hardware-volume sink",
    );

    let opened = graph.lock().opens;

    assert_eq!(opened, 1);
    assert!(
        player
            .state()
            .output
            .is_some_and(|output| output.device_turned)
    );

    let half = Volume::new(0.5).expect("half volume");

    answered(&player, Command::SetVolume(half))?;

    assert_eq!(
        graph.lock().turned.last(),
        Some(&(SinkId::new(1), half.to_gain()))
    );

    let after_volume = graph.lock().played.len();

    play_until(
        &player,
        &graph,
        BLOCK_FRAMES * stride,
        |_, graph| graph.played.len() >= after_volume + 256 * stride,
        "the DoP stream to play on after turning the device",
    );

    assert_eq!(graph.lock().opens, opened);
    assert_eq!(
        player.state().output.map(|output| output.mode),
        Some(OutputMode::BitPerfect)
    );

    answered(&player, Command::SetDeviceMute(true))?;

    assert_eq!(graph.lock().muted.last(), Some(&(SinkId::new(1), true)));

    answered(&player, Command::SetDeviceMute(false))?;

    assert_eq!(graph.lock().muted.last(), Some(&(SinkId::new(1), false)));

    answered(&player, Command::SetVolume(Volume::MUTE))?;

    assert_eq!(
        graph.lock().turned.last(),
        Some(&(SinkId::new(1), Gain::SILENT))
    );

    let after_mute = graph.lock().played.len();

    play_until(
        &player,
        &graph,
        BLOCK_FRAMES * stride,
        |_, graph| graph.played.len() >= after_mute + 256 * stride,
        "the DoP stream to feed marked silence while muted",
    );

    assert_eq!(graph.lock().opens, opened);
    assert_eq!(
        player.state().output.map(|output| output.mode),
        Some(OutputMode::BitPerfect)
    );

    let muted_played = graph.lock().played.clone();
    let muted_tail = muted_played
        .get(muted_played.len() - 128 * stride..)
        .unwrap_or_default();

    assert!(
        muted_tail
            .as_chunks::<4>()
            .0
            .iter()
            .all(|word| matches!(word[2], 0x05 | 0xFA) && word[0] == 0x69 && word[1] == 0x69),
        "muting a DoP stream did not keep marked DSD silence on the wire"
    );

    answered(&player, Command::SetVolume(half))?;

    assert_eq!(
        graph.lock().turned.last(),
        Some(&(SinkId::new(1), half.to_gain()))
    );

    let after_unmute = graph.lock().played.len();

    play_until(
        &player,
        &graph,
        BLOCK_FRAMES * stride,
        |_, graph| graph.played.len() >= after_unmute + 256 * stride,
        "the DoP stream to keep playing marked after unmuting",
    );

    assert_eq!(graph.lock().opens, opened);
    assert_eq!(
        player.state().output.map(|output| output.mode),
        Some(OutputMode::BitPerfect)
    );

    let played = graph.lock().played.clone();
    let tail = played
        .get(played.len() - 128 * stride..)
        .unwrap_or_default();

    assert!(
        tail.as_chunks::<4>()
            .0
            .windows(2)
            .all(|pair| matches!((pair[0][2], pair[1][2]), (0x05 | 0xFA, 0x05 | 0xFA))),
        "the DoP stream lost its markers after device volume and mute changes"
    );
    Ok(())
}

#[test]
fn a_mute_asked_of_a_dop_stream_while_a_boundary_waits_silences_the_entering_row_too() -> Result<()>
{
    const LEFT_OF_THE_ROW: usize = 3 * BLOCK_FRAMES;
    const DSD_SILENCE: [u8; 2] = [0x69, 0x69];

    let named = SourceId::new("held").expect("a lowercase name");
    let sources = Sources::local().and(Arc::new(InMemory {
        source: named.clone(),
        key: "tone.dsf".to_owned(),
        bytes: dsf_tone(),
    }));
    let location = MediaLocation::new(named, "tone.dsf");
    let row = |id| {
        QueueItem::whole(
            TrackId::new(id).expect("a non-zero track id"),
            location.clone(),
        )
    };
    let hardware = SinkInfo {
        port: Some(SinkPort {
            description: "Headphones".to_owned(),
            plugged: Plugged::Yes,
            hardware_volume: HardwareVolume::Yes,
            volume: Gain::new(1.0).ok(),
            muted: false,
        }),
        ..sink(&[SampleRate::HZ_176400], &[SampleFormat::S24])
    };
    let stride = frame_bytes(SampleFormat::S24);

    let (player, graph) = settled_over(
        vec![hardware],
        Arc::new(sources),
        EngineConfig {
            dop: true,
            device_volume: true,
            ..config()
        },
    )?;

    player.send(Command::Load {
        items: vec![row(1), row(2)],
        start_at: 0,
        autoplay: true,
    })?;
    wait_for(&player, playing, "the first DoP row to open");

    let frames = player
        .state()
        .current
        .and_then(|current| current.duration)
        .map(|duration| duration.get() as usize)
        .expect("a DSF row names its length");

    play_fed_until(
        &player,
        &graph,
        BLOCK_FRAMES * stride,
        |_, graph| graph.played.len() >= (frames - LEFT_OF_THE_ROW) * stride,
        "the first DoP row to near its end",
    );
    thread::sleep(Duration::from_millis(50));

    answered(&player, Command::SetVolume(Volume::MUTE))?;

    let muted_from = graph.lock().played.len();

    assert!(
        muted_from < frames * stride,
        "the boundary was heard before the mute, so nothing was proved"
    );

    play_fed_until(
        &player,
        &graph,
        BLOCK_FRAMES * stride,
        |_, graph| graph.played.len() >= (frames + BLOCK_FRAMES * 4) * stride,
        "the entering DoP row to be heard",
    );

    let graph = graph.lock();
    let entering = graph.played[frames * stride..].as_chunks::<4>().0;

    assert!(
        entering
            .iter()
            .all(|word| [word[0], word[1]] == DSD_SILENCE && matches!(word[2], 0x05 | 0xFA)),
        "the entering DoP row was heard through the mute"
    );
    assert_eq!(graph.opens, 1);
    Ok(())
}

#[test]
fn moving_balance_off_neutral_and_back_leaves_dop_and_returns_to_it() -> Result<()> {
    let named = SourceId::new("held").expect("a lowercase name");
    let sources = Sources::local().and(Arc::new(InMemory {
        source: named.clone(),
        key: "tone.dsf".to_owned(),
        bytes: dsf_tone(),
    }));
    let location = MediaLocation::new(named, "tone.dsf");

    let (player, graph) = settled_over(
        vec![sink(&[SampleRate::HZ_176400], &[SampleFormat::S24])],
        Arc::new(sources),
        EngineConfig {
            dop: true,
            ..config()
        },
    )?;

    player.send(Command::Load {
        items: vec![QueueItem::whole(
            TrackId::new(1).expect("a non-zero track id"),
            location,
        )],
        start_at: 0,
        autoplay: true,
    })?;

    let stride = frame_bytes(SampleFormat::S24);

    play_until(
        &player,
        &graph,
        BLOCK_FRAMES * stride,
        |player, graph| {
            player.state().output.map(|output| output.mode) == Some(OutputMode::BitPerfect)
                && graph.played.len() >= 64 * stride
        },
        "a DoP stream to reach the graph",
    );

    answered(&player, Command::SetBalance(Balance::LEFT))?;
    play_until(
        &player,
        &graph,
        BLOCK_FRAMES * stride,
        |player, _| player.state().output.map(|output| output.mode) == Some(OutputMode::Converted),
        "moving balance off neutral to decimate a DoP stream",
    );

    answered(&player, Command::SetBalance(Balance::CENTER))?;
    play_until(
        &player,
        &graph,
        BLOCK_FRAMES * stride,
        |player, _| player.state().output.map(|output| output.mode) == Some(OutputMode::BitPerfect),
        "returning balance to neutral to pack DoP again",
    );

    let marked_from = graph.lock().played.len();

    play_until(
        &player,
        &graph,
        BLOCK_FRAMES * stride,
        |_, graph| graph.played.len() >= marked_from + 512 * stride,
        "the stream to play on after returning to DoP",
    );

    let played = graph.lock().played.clone();
    let tail = played
        .get(played.len() - 256 * stride..)
        .unwrap_or_default();

    assert!(
        tail.as_chunks::<4>()
            .0
            .windows(2)
            .all(|pair| matches!((pair[0][2], pair[1][2]), (0x05 | 0xFA, 0x05 | 0xFA))),
        "the stream returning to DoP carried no DoP markers"
    );
    Ok(())
}

#[test]
fn a_dsd_track_a_sink_cannot_take_is_decimated_rather_than_marked() -> Result<()> {
    let named = SourceId::new("held").expect("a lowercase name");
    let sources = Sources::local().and(Arc::new(InMemory {
        source: named.clone(),
        key: "tone.dsf".to_owned(),
        bytes: dsf_tone(),
    }));
    let location = MediaLocation::new(named, "tone.dsf");

    let (player, graph) = settled_over(
        vec![sink(&[SampleRate::HZ_44100], &[SampleFormat::S16])],
        Arc::new(sources),
        EngineConfig {
            dop: true,
            ..config()
        },
    )?;

    player.send(Command::Load {
        items: vec![QueueItem::whole(
            TrackId::new(1).expect("a non-zero track id"),
            location,
        )],
        start_at: 0,
        autoplay: true,
    })?;

    let stride = frame_bytes(SampleFormat::S16);
    let mut negotiated = None;

    play_until(
        &player,
        &graph,
        SHORT_PULL_FRAMES * stride,
        |player, graph| {
            if let Some(output) = player.state().output {
                negotiated = Some(output.negotiated.rate);
            }
            negotiated.is_some() && graph.played.len() >= 256 * stride
        },
        "a decimated DSD stream to reach the graph",
    );

    assert_eq!(
        negotiated,
        Some(SampleRate::HZ_44100),
        "a sink that cannot take the carrier was not resampled to"
    );
    assert!(
        graph.lock().played.iter().any(|byte| *byte != 0),
        "a decimated DSD track reached the graph as silence"
    );
    Ok(())
}

fn ring_deep() -> EngineConfig {
    EngineConfig {
        buffer: RING_DEPTH,
        ..config()
    }
}

fn frames_in(duration: Duration, rate: SampleRate) -> usize {
    Frames::from_duration(duration, rate).get() as usize
}

fn words(bytes: &[u8]) -> Vec<i16> {
    bytes
        .as_chunks::<2>()
        .0
        .iter()
        .map(|word| i16::from_le_bytes(*word))
        .collect()
}

fn loudness(bytes: &[u8]) -> f64 {
    let words = bytes.as_chunks::<4>().0;
    let summed: f64 = words
        .iter()
        .map(|word| f64::from(i32::from_le_bytes(*word)).abs())
        .sum();
    summed / words.len().max(1) as f64
}

fn level_at(heard: &[i16], meant: &[i16], at: usize) -> Option<f64> {
    let meant = f64::from(*meant.get(at)?);
    let heard = f64::from(*heard.get(at)?);
    (meant.abs() >= LOUD_ENOUGH_TO_READ_A_LEVEL).then_some(heard / meant)
}

fn mean_level(heard: &[i16], meant: &[i16], over: Range<usize>) -> f64 {
    let levels: Vec<f64> = over.filter_map(|at| level_at(heard, meant, at)).collect();
    levels.iter().sum::<f64>() / levels.len().max(1) as f64
}

fn steepest_level_change(heard: &[i16], meant: &[i16]) -> f64 {
    let channels = usize::from(CHANNELS);
    (channels..heard.len())
        .filter_map(|at| {
            let now = level_at(heard, meant, at)?;
            let before = level_at(heard, meant, at - channels)?;
            Some((now - before).abs())
        })
        .fold(0.0, f64::max)
}

#[test]
fn turning_a_bit_perfect_track_down_and_back_up_keeps_its_stream_and_every_frame() -> Result<()> {
    let tree = Tree::new();
    let source = pcm(16, 4 * FRAMES);

    let path = tree.write("track.wav", &source.file);
    let rate = SampleRate::HZ_44100;
    let stride = frame_bytes(SampleFormat::S16);
    let sample = usize::from(SampleFormat::S16.bytes_per_sample().get());
    let block = BLOCK_FRAMES * stride;

    let ring = frames_in(RING_DEPTH, rate) * stride;
    let ramp = frames_in(A_RAMP_AT_MOST, rate) * stride;
    let window = 16 * block;
    let half = Volume::new(0.5).expect("in range");

    let (player, graph) = settled_over(
        vec![sink(&[rate], &[SampleFormat::S16])],
        Arc::new(Sources::local()),
        ring_deep(),
    )?;

    player.send(Command::Load {
        items: vec![track(&path, 1)],
        start_at: 0,
        autoplay: true,
    })?;

    let mut mode = None;

    play_until(
        &player,
        &graph,
        block,
        |player, graph| {
            mode = player.state().output.map(|output| output.mode);
            graph.played.len() >= 4 * block
        },
        "the first blocks to play",
    );

    assert_eq!(mode, Some(OutputMode::BitPerfect));

    player
        .request(Command::SetVolume(half))?
        .wait_for(PATIENCE)?;

    assert_eq!(
        player.state().output.map(|output| output.mode),
        Some(OutputMode::Converted),
        "turning a bit-perfect track down left it bit-perfect"
    );

    let turned_down = graph.lock().played.len();

    let attenuated = turned_down + ramp;

    play_until(
        &player,
        &graph,
        block,
        |_, graph| graph.played.len() >= attenuated + window,
        "the turned-down audio to reach the graph",
    );

    player
        .request(Command::SetVolume(Volume::MAX))?
        .wait_for(PATIENCE)?;

    let mut restored = None;

    play_until(
        &player,
        &graph,
        block,
        |player, graph| {
            if player.state().output.map(|output| output.mode) == Some(OutputMode::BitPerfect) {
                restored = Some((graph.played.len(), graph.opens, graph.closes));
            }
            restored.is_some()
        },
        "the ramp back to unity to settle into a bit-perfect chain",
    );

    let Some((restored, opens, closes)) = restored else {
        panic!("the chain never came back bit-perfect");
    };

    assert_eq!(
        (opens, closes),
        (1, 0),
        "turning the track down and back up reopened the stream"
    );

    let wanted = source.stream.len();

    play_until(
        &player,
        &graph,
        block,
        |_, graph| graph.played.len() >= wanted,
        "the whole track to reach the graph",
    );

    let graph = graph.lock();

    assert_eq!(
        graph.opens, 1,
        "the track reopened the stream on its way out"
    );
    assert_eq!(
        graph.played.len(),
        wanted,
        "frames were dropped, doubled or padded across the two reshapes"
    );

    let exact = restored + ring;

    assert!(
        exact + block <= wanted,
        "the ramp back settled too late to leave anything to compare"
    );
    assert!(
        graph.played.get(exact..) == source.stream.get(exact..),
        "the audio after the chain came back bit-perfect is not the file's own at the same offsets"
    );

    let heard = words(&graph.played);
    let meant = words(&source.stream);

    let level = mean_level(
        &heard,
        &meant,
        attenuated / sample..(attenuated + window) / sample,
    );
    let asked = f64::from(half.to_gain().get());

    assert!(
        (level - asked).abs() < 0.01,
        "the turned-down audio reached the graph at {level} where the slider asks for {asked}"
    );

    let steepest = steepest_level_change(&heard, &meant);

    assert!(
        steepest < A_LEVEL_STEP,
        "the level stepped by {steepest} between one frame and the next"
    );
    Ok(())
}

#[test]
fn turning_a_resampled_track_down_retunes_the_stream_it_is_already_playing() -> Result<()> {
    let tree = Tree::new();
    let path = tree.write("steady.wav", &steady(HALF_SCALE, 3 * FRAMES));
    let rate = SampleRate::HZ_48000;
    let stride = frame_bytes(SampleFormat::S32);
    let block = BLOCK_FRAMES * stride;

    let ramp = frames_in(A_RAMP_AT_MOST, rate) * stride;
    let half = Volume::new(0.5).expect("in range");

    let (player, graph) = settled_over(
        vec![sink(&[rate], &[SampleFormat::S32])],
        Arc::new(Sources::local()),
        ring_deep(),
    )?;

    player.send(Command::Load {
        items: vec![track(&path, 1)],
        start_at: 0,
        autoplay: true,
    })?;

    let mut mode = None;

    play_until(
        &player,
        &graph,
        block,
        |player, graph| {
            mode = player.state().output.map(|output| output.mode);
            graph.played.len() >= 8 * block
        },
        "the resampled track to settle",
    );

    assert_eq!(mode, Some(OutputMode::Converted));

    let (before, turned_down) = {
        let held = graph.lock();
        let played = held.played.len();
        (loudness(&held.played[played - block..]), played)
    };

    player
        .request(Command::SetVolume(half))?
        .wait_for(PATIENCE)?;

    let settled = turned_down + ramp + block;

    play_until(
        &player,
        &graph,
        block,
        |_, graph| graph.played.len() >= settled,
        "the turned-down audio to reach the graph",
    );

    let graph = graph.lock();

    assert_eq!(
        graph.opens, 1,
        "turning a resampled track down reopened the stream"
    );
    assert_eq!(
        graph.closes, 0,
        "turning a resampled track down closed the stream"
    );

    let after = loudness(&graph.played[settled - block..settled]);
    let asked = f64::from(half.to_gain().get());

    assert!(
        (after / before - asked).abs() < 0.01,
        "the level went from {before} to {after} where the slider asks for {asked} of it"
    );

    let lefts: Vec<f64> = graph.played[turned_down - block..settled]
        .as_chunks::<8>()
        .0
        .iter()
        .map(|frame| f64::from(i32::from_le_bytes([frame[0], frame[1], frame[2], frame[3]])))
        .collect();
    let steepest = lefts
        .windows(2)
        .map(|pair| ((pair[1] - pair[0]) / pair[0]).abs())
        .fold(0.0, f64::max);

    assert!(
        steepest < A_LEVEL_STEP,
        "the level stepped by {steepest} between one frame and the next"
    );
    Ok(())
}

#[test]
fn muting_is_silent_at_once_and_unmuting_is_heard_at_once_on_the_same_stream() -> Result<()> {
    let tree = Tree::new();
    let source = pcm(16, 4 * FRAMES);

    let path = tree.write("track.wav", &source.file);
    let rate = SampleRate::HZ_44100;
    let stride = frame_bytes(SampleFormat::S16);
    let block = BLOCK_FRAMES * stride;

    let ramp = frames_in(A_RAMP_AT_MOST, rate) * stride;
    let window = 8 * block;

    let (player, graph) = settled_over(
        vec![sink(&[rate], &[SampleFormat::S16])],
        Arc::new(Sources::local()),
        ring_deep(),
    )?;

    player.send(Command::Load {
        items: vec![track(&path, 1)],
        start_at: 0,
        autoplay: true,
    })?;
    play_until(
        &player,
        &graph,
        block,
        |_, graph| graph.played.len() >= 4 * block,
        "the first blocks to play",
    );

    player
        .request(Command::SetVolume(Volume::MUTE))?
        .wait_for(PATIENCE)?;

    assert_eq!(player.state().volume, Volume::MUTE);

    let muted = graph.lock().played.len() + ramp;

    play_until(
        &player,
        &graph,
        block,
        |_, graph| graph.played.len() >= muted + window,
        "the muted audio to reach the graph",
    );

    assert_eq!(
        player.state().output.map(|output| output.mode),
        Some(OutputMode::BitPerfect),
        "muting took a bit-perfect stream off its path"
    );

    {
        let held = graph.lock();

        assert!(
            held.played[muted..muted + window]
                .iter()
                .all(|byte| *byte == 0),
            "muting left sound reaching the graph a ramp after it was asked for"
        );
    }

    player
        .request(Command::SetVolume(Volume::MAX))?
        .wait_for(PATIENCE)?;

    let unmuted = graph.lock().played.len() + ramp;
    let wanted = source.stream.len();

    play_until(
        &player,
        &graph,
        block,
        |_, graph| graph.played.len() >= wanted,
        "the whole track to reach the graph",
    );

    let graph = graph.lock();

    assert_eq!(
        (graph.opens, graph.closes),
        (1, 0),
        "muting and unmuting reopened the stream"
    );
    assert_eq!(
        graph.played.len(),
        wanted,
        "frames were dropped, doubled or padded across the mute"
    );
    assert!(
        unmuted + window <= wanted,
        "the track ended before anything after the unmute could be compared"
    );
    assert!(
        graph.played.get(unmuted..) == source.stream.get(unmuted..),
        "the audio a ramp after unmuting is not the file's own at the same offsets"
    );
    Ok(())
}

fn equalised(bands: Vec<(f64, f64, f64)>) -> Arc<Equalisation> {
    let bands = bands
        .into_iter()
        .map(|(at, gain, q)| {
            Band::new(
                BandKind::Peaking,
                Frequency::from_hertz(at).expect("a frequency in range"),
                BandGain::from_decibels(gain).expect("a gain in range"),
                Q::from_units(q).expect("a Q in range"),
            )
        })
        .collect();

    Arc::new(Equalisation {
        enabled: true,
        bound: BTreeMap::new(),
        fallback: Some(Arc::new(
            Profile::new(Preamp::NONE, bands).expect("a profile in range"),
        )),
    })
}

#[test]
fn a_default_configuration_carries_no_equaliser() {
    let config = config();

    assert!(!config.equaliser.enabled);
    assert!(!config.equaliser.binds_anything());
}

#[test]
fn the_first_band_reshapes_the_chain_in_place_and_switching_off_puts_it_back() -> Result<()> {
    let tree = Tree::new();
    let source = pcm(16, FRAMES);

    let path = tree.write("track.wav", &source.file);

    let (player, graph) = player(vec![sink(&[SampleRate::HZ_44100], &[SampleFormat::S16])])?;

    player.send(Command::Load {
        items: vec![track(&path, 1)],
        start_at: 0,
        autoplay: true,
    })?;
    wait_for(&player, playing, "the stream to open");

    assert_eq!(
        player.state().output.map(|output| output.mode),
        Some(OutputMode::BitPerfect)
    );

    player
        .request(Command::SetEqualisation(equalised(vec![(
            1_000.0, 6.0, 1.0,
        )])))?
        .wait_for(PATIENCE)?;

    assert_eq!(
        player.state().output.map(|output| output.mode),
        Some(OutputMode::Converted),
        "the first band left the stream bit-perfect"
    );
    assert!(playing(&player), "the equaliser left the transport idle");

    {
        let graph = graph.lock();

        assert_eq!(graph.opens, 1, "the first band reopened the stream");
        assert_eq!(graph.closes, 0, "the first band closed the stream");
    }

    player
        .request(Command::SetEqualisation(Arc::new(Equalisation::default())))?
        .wait_for(PATIENCE)?;

    let mut restored = None;

    play_until(
        &player,
        &graph,
        SHORT_PULL_FRAMES * frame_bytes(SampleFormat::S16),
        |player, graph| {
            if player.state().output.map(|output| output.mode) == Some(OutputMode::BitPerfect) {
                restored = Some((graph.opens, graph.closes));
            }
            restored.is_some()
        },
        "the chain to come back bit-perfect without the equaliser",
    );

    assert_eq!(
        restored,
        Some((1, 0)),
        "switching the equaliser off reopened the stream"
    );
    Ok(())
}

#[test]
fn switching_the_equaliser_on_and_off_mid_track_glides_rather_than_steps() -> Result<()> {
    let tree = Tree::new();
    let level = 16_000_i16;

    let path = tree.write("steady.wav", &steady(level, RATE as usize * 2));
    let halved = Arc::new(Equalisation {
        enabled: true,
        bound: BTreeMap::new(),
        fallback: Some(Arc::new(
            Profile::new(
                Preamp::from_decibels(-6.0).expect("in range"),
                vec![Band::new(
                    BandKind::Peaking,
                    Frequency::from_hertz(1_000.0).expect("in range"),
                    BandGain::from_decibels(3.0).expect("in range"),
                    Q::from_units(1.0).expect("in range"),
                )],
            )
            .expect("one band"),
        )),
    });
    let frame = frame_bytes(SampleFormat::S16);
    let (player, graph) = player(vec![sink(&[SampleRate::HZ_44100], &[SampleFormat::S16])])?;

    player.send(Command::Load {
        items: vec![track(&path, 1)],
        start_at: 0,
        autoplay: true,
    })?;
    wait_for(&player, playing, "the stream to open");

    let pulled_past =
        |frames: usize| move |_: &Player, graph: &Graph| graph.played.len() >= frames * frame;

    play_until(
        &player,
        &graph,
        BLOCK_FRAMES,
        pulled_past(2_048),
        "the steady level to play",
    );

    player
        .request(Command::SetEqualisation(halved))?
        .wait_for(PATIENCE)?;
    play_until(
        &player,
        &graph,
        BLOCK_FRAMES,
        pulled_past(24_000),
        "the equaliser to take hold",
    );
    player
        .request(Command::SetEqualisation(Arc::new(Equalisation::default())))?
        .wait_for(PATIENCE)?;
    play_until(
        &player,
        &graph,
        BLOCK_FRAMES,
        pulled_past(64_000),
        "the equaliser to let go",
    );

    let played = graph.lock().played.clone();
    let left: Vec<i32> = played
        .as_chunks::<4>()
        .0
        .iter()
        .map(|frame| i32::from(i16::from_le_bytes([frame[0], frame[1]])))
        .collect();
    let largest_step = left
        .windows(2)
        .map(|pair| (pair[1] - pair[0]).abs())
        .max()
        .unwrap_or_default();
    let halfway = i32::from(level) / 2;

    assert!(
        left.iter().any(|sample| (sample - halfway).abs() < 64),
        "the equaliser never took the level down to half"
    );
    assert_eq!(left.first().copied(), Some(i32::from(level)));
    assert_eq!(left.last().copied(), Some(i32::from(level)));
    assert!(
        largest_step < 64,
        "the level stepped by {largest_step} where the equaliser came and went"
    );
    Ok(())
}

const SINE_PERIOD_FRAMES: usize = 100;
const DITHER_HEARD_AT_MOST: f64 = 32.0;
const SINE_PEAK: f64 = 16_000.0;
const DEEP_RING: Duration = Duration::from_millis(500);
const AN_EQUALISER_HEARD_WITHIN: Duration = Duration::from_millis(60);
const THE_ENGINE_IS_WAITED_FOR: Duration = Duration::from_millis(40);

fn sine_at(frame: usize) -> f64 {
    SINE_PEAK * (std::f64::consts::TAU * frame as f64 / SINE_PERIOD_FRAMES as f64).sin()
}

fn sine(frames: usize) -> Vec<u8> {
    let data: Vec<u8> = (0..frames)
        .flat_map(|frame| {
            let sample = sine_at(frame).round() as i16;
            [sample, sample]
        })
        .flat_map(i16::to_le_bytes)
        .collect();
    wave(16, CHANNELS, &data)
}

fn preamped(decibels: f64) -> Arc<Equalisation> {
    Arc::new(Equalisation {
        enabled: true,
        bound: BTreeMap::new(),
        fallback: Some(Arc::new(
            Profile::new(
                Preamp::from_decibels(decibels).expect("in range"),
                Vec::new(),
            )
            .expect("a profile of a preamp alone"),
        )),
    })
}

fn left_of_the_graph(played: &[u8]) -> Vec<f64> {
    played
        .as_chunks::<4>()
        .0
        .iter()
        .map(|frame| f64::from(i16::from_le_bytes([frame[0], frame[1]])))
        .collect()
}

fn levels_against_the_sine(left: &[f64]) -> Vec<(usize, f64)> {
    left.iter()
        .enumerate()
        .filter(|(frame, _)| sine_at(*frame).abs() > LOUD_ENOUGH_TO_READ_A_LEVEL)
        .map(|(frame, sample)| (frame, sample / sine_at(frame)))
        .collect()
}

fn amplitude_of(decibels: f64) -> f64 {
    10_f64.powf(decibels / 20.0)
}

fn steepest_step(left: &[f64]) -> f64 {
    left.windows(2)
        .map(|pair| (pair[1] - pair[0]).abs())
        .fold(0.0, f64::max)
}

fn steepest_the_sine_climbs() -> f64 {
    SINE_PEAK * std::f64::consts::TAU / SINE_PERIOD_FRAMES as f64
}

fn sine_over_a_deep_ring(seconds: usize) -> Result<(Player, Arc<Mutex<Graph>>, Tree)> {
    let tree = Tree::new();
    let path = tree.write("sine.wav", &sine(RATE as usize * seconds));
    let (backend, graph) = FakeSink::new(vec![sink(&[SampleRate::HZ_44100], &[SampleFormat::S16])]);
    let player = Player::with_backend(
        EngineConfig {
            buffer: DEEP_RING,
            ..config()
        },
        move |_| Ok(Box::new(backend)),
    )?;

    player.send(Command::Load {
        items: vec![track(&path, 1)],
        start_at: 0,
        autoplay: true,
    })?;
    wait_for(&player, playing, "the stream to open");
    Ok((player, graph, tree))
}

#[test]
fn a_volume_scrolled_up_fast_from_zero_is_never_heard_louder_than_where_it_lands() -> Result<()> {
    let (player, graph, _tree) = sine_over_a_deep_ring(4)?;
    let frame = frame_bytes(SampleFormat::S16);
    let ring = frames_in(DEEP_RING, SampleRate::HZ_44100) * frame;
    let nearly_silent = Volume::new(0.004).expect("in range");
    let scrolled = [0.05, 0.1, 0.15, 0.2].map(|position| Volume::new(position).expect("in range"));
    let landed = Volume::new(0.2).expect("in range");

    play_until(
        &player,
        &graph,
        BLOCK_FRAMES,
        |_, graph| graph.played.len() >= 8_192 * frame,
        "the sine to play",
    );

    player
        .request(Command::SetVolume(nearly_silent))?
        .wait_for(PATIENCE)?;
    player
        .request(Command::SetVolume(Volume::MUTE))?
        .wait_for(PATIENCE)?;

    let rendered_nearly_silent = graph.lock().played.len() + 2 * ring;

    play_until(
        &player,
        &graph,
        BLOCK_FRAMES,
        |_, graph| graph.played.len() >= rendered_nearly_silent,
        "the ring to fill with frames rendered nearly silent",
    );

    let turned_up_at = graph.lock().played.len();

    for volume in scrolled {
        player.send(Command::SetVolume(volume))?;
    }

    player
        .request(Command::SetVolume(landed))?
        .wait_for(PATIENCE)?;
    play_until(
        &player,
        &graph,
        BLOCK_FRAMES,
        |_, graph| graph.played.len() >= turned_up_at + 2 * ring,
        "the turned-up ring to play out",
    );

    let landed_peak = SINE_PEAK * f64::from(landed.to_gain().get());
    let loudest_allowed = landed_peak + DITHER_HEARD_AT_MOST;
    let left = left_of_the_graph(&graph.lock().played[turned_up_at..]);
    let loudest = left.iter().map(|sample| sample.abs()).fold(0.0, f64::max);

    assert!(
        loudest <= loudest_allowed,
        "a volume scrolled up from zero to a peak of {landed_peak} was heard at {loudest}"
    );
    assert!(
        loudest >= landed_peak - DITHER_HEARD_AT_MOST,
        "the volume scrolled up to a peak of {landed_peak} was never heard there, only {loudest}"
    );
    Ok(())
}

#[test]
fn an_equaliser_change_is_heard_within_a_few_pulls_rather_than_a_buffer_later_and_keeps_the_music_in_time()
-> Result<()> {
    let (player, graph, _tree) = sine_over_a_deep_ring(3)?;
    let frame = frame_bytes(SampleFormat::S16);
    let pulled_past =
        |frames: usize| move |_: &Player, graph: &Graph| graph.played.len() >= frames * frame;

    play_until(
        &player,
        &graph,
        BLOCK_FRAMES,
        pulled_past(8_192),
        "the sine to play",
    );

    let asked_at = graph.lock().played.len() / frame;

    player
        .request(Command::SetEqualisation(preamped(-6.0)))?
        .wait_for(PATIENCE)?;
    play_until(
        &player,
        &graph,
        BLOCK_FRAMES,
        pulled_past(asked_at + RATE as usize),
        "the equaliser to be heard",
    );

    let graph = graph.lock();
    let left = left_of_the_graph(&graph.played);
    let levels = levels_against_the_sine(&left);
    let halved = amplitude_of(-6.0);
    let changed_at = levels
        .iter()
        .find(|(_, level)| *level < 0.97)
        .map(|(frame, _)| *frame)
        .expect("the equaliser was never heard");
    let within = Frames::from_duration(AN_EQUALISER_HEARD_WITHIN, SampleRate::HZ_44100).get();
    let blended = Frames::from_duration(Duration::from_millis(40), SampleRate::HZ_44100).get();

    assert!(
        levels
            .iter()
            .take_while(|(frame, _)| *frame < asked_at)
            .all(|(_, level)| (level - 1.0).abs() < 1e-3),
        "the sine was not played as the file holds it before the equaliser"
    );
    assert!(
        (changed_at - asked_at) as u64 <= within,
        "the equaliser was heard {} frames after it was asked for under a {} ms ring",
        changed_at - asked_at,
        DEEP_RING.as_millis()
    );
    assert!(
        levels
            .iter()
            .filter(|(frame, _)| *frame as u64 >= changed_at as u64 + blended)
            .all(|(_, level)| (level - halved).abs() < 2e-3),
        "past the blend the sine was not the file's own, halved, at the same frames: \
         a frame was dropped or played twice"
    );
    assert!(
        steepest_step(&left) < steepest_the_sine_climbs() * 1.05,
        "the sine stepped by {} where the equaliser came in",
        steepest_step(&left)
    );
    assert_eq!(graph.opens, 1, "the equaliser reopened the stream");
    assert_eq!(graph.reshapes, 0, "the equaliser reshaped the stream");
    Ok(())
}

#[test]
fn equaliser_changes_asked_for_faster_than_the_graph_reaches_them_end_on_the_last() -> Result<()> {
    let (player, graph, _tree) = sine_over_a_deep_ring(4)?;
    let frame = frame_bytes(SampleFormat::S16);

    play_until(
        &player,
        &graph,
        BLOCK_FRAMES,
        |_, graph| graph.played.len() >= 8_192 * frame,
        "the sine to play",
    );

    player.events().try_iter().for_each(drop);

    for decibels in [-6.0, -12.0, -9.0, -3.0] {
        player
            .request(Command::SetEqualisation(preamped(decibels)))?
            .wait_for(PATIENCE)?;
    }

    let landed_at = play_waiting_on_the_engine(
        &player,
        &graph,
        |_, changes| changes >= 2,
        "the last equaliser to be spliced in",
    );
    let settled_at = landed_at + RATE as usize;

    play_waiting_on_the_engine(
        &player,
        &graph,
        |frames, _| frames >= settled_at,
        "the last equaliser to be heard",
    );

    player.events().try_iter().for_each(drop);

    let off_at = graph.lock().played.len() / frame;

    player
        .request(Command::SetEqualisation(Arc::new(Equalisation::default())))?
        .wait_for(PATIENCE)?;

    let let_go_at = play_waiting_on_the_engine(
        &player,
        &graph,
        |_, changes| changes >= 1,
        "the equaliser to be let go",
    );

    play_waiting_on_the_engine(
        &player,
        &graph,
        |frames, _| frames >= let_go_at + RATE as usize / 2,
        "the sine to play on without the equaliser",
    );

    let graph = graph.lock();
    let left = left_of_the_graph(&graph.played);
    let levels = levels_against_the_sine(&left);
    let last = amplitude_of(-3.0);

    assert!(
        levels
            .iter()
            .filter(|(frame, _)| (landed_at + RATE as usize / 5..off_at).contains(frame))
            .all(|(_, level)| (level - last).abs() < 2e-3),
        "the last of the changes asked for together was not what played a fifth of a second after it was spliced in"
    );
    assert!(
        levels
            .iter()
            .filter(|(frame, _)| *frame >= let_go_at + RATE as usize / 5)
            .all(|(_, level)| (level - 1.0).abs() < 1e-3),
        "the sine did not come back as the file holds it once the equaliser let go"
    );
    assert!(
        steepest_step(&left) < steepest_the_sine_climbs() * 1.05,
        "the sine stepped by {} where the equaliser moved",
        steepest_step(&left)
    );
    assert_eq!(graph.opens, 1, "the equaliser reopened the stream");
    Ok(())
}

fn play_waiting_on_the_engine(
    player: &Player,
    graph: &Arc<Mutex<Graph>>,
    mut done: impl FnMut(usize, usize) -> bool,
    what: &str,
) -> usize {
    let frame = frame_bytes(SampleFormat::S16);
    let changed = |event: &Event| matches!(event, Event::OutputChanged(_));
    let deadline = Instant::now() + PATIENCE;
    let mut changes = 0;

    while Instant::now() < deadline {
        let frames = {
            let mut held = graph.lock();

            held.pull(BLOCK_FRAMES * frame);
            held.played.len() / frame
        };

        changes += player
            .events()
            .recv_timeout(THE_ENGINE_IS_WAITED_FOR)
            .iter()
            .filter(|event| changed(event))
            .count();
        changes += player.events().try_iter().filter(changed).count();

        if done(frames, changes) {
            return frames;
        }
    }

    panic!(
        "timed out waiting for {what}; {}, {}",
        transport(player),
        pulls(&graph.lock())
    );
}

fn correcting_the_room(seconds_of_response: f64) -> EngineConfig {
    let mut taps = vec![0.0; (f64::from(RATE) * seconds_of_response) as usize];

    taps[0] = 1.0;
    EngineConfig {
        convolution: Some(Arc::new(
            Impulse::new(SampleRate::HZ_44100, vec![taps]).expect("a response with taps"),
        )),
        ..config()
    }
}

#[test]
fn a_convolver_leaves_the_ring_as_deep_as_the_buffer_asks_whatever_its_tail() -> Result<()> {
    let tree = Tree::new();
    let path = tree.write("steady.wav", &steady(8_000, RATE as usize * 3));
    let frame = frame_bytes(SampleFormat::S16);
    let (backend, graph) = FakeSink::new(vec![sink(&[SampleRate::HZ_44100], &[SampleFormat::S16])]);
    let player = Player::with_backend(correcting_the_room(2.0), move |_| Ok(Box::new(backend)))?;

    player.send(Command::Load {
        items: vec![track(&path, 1)],
        start_at: 0,
        autoplay: true,
    })?;
    wait_for(&player, playing, "the stream to open");
    thread::sleep(A_SHORT_DOZE);

    let held = graph.lock().pull(RATE as usize * 8 * frame);

    assert!(held > 0, "nothing reached the ring");
    assert!(
        held <= 16_384 * frame,
        "a {} ms buffer held {} frames under a two-second response",
        config().buffer.as_millis(),
        held / frame
    );
    Ok(())
}

#[test]
fn an_equaliser_switched_on_under_a_convolver_takes_hold_mid_track_without_a_gap() -> Result<()> {
    let tree = Tree::new();
    let level = 16_000_i16;

    let path = tree.write("steady.wav", &steady(level, RATE as usize * 4));
    let halved = Arc::new(Equalisation {
        enabled: true,
        bound: BTreeMap::new(),
        fallback: Some(Arc::new(
            Profile::new(
                Preamp::from_decibels(-6.0).expect("in range"),
                vec![Band::new(
                    BandKind::Peaking,
                    Frequency::from_hertz(1_000.0).expect("in range"),
                    BandGain::from_decibels(3.0).expect("in range"),
                    Q::from_units(1.0).expect("in range"),
                )],
            )
            .expect("one band"),
        )),
    });
    let frame = frame_bytes(SampleFormat::S16);
    let (backend, graph) = FakeSink::new(vec![sink(&[SampleRate::HZ_44100], &[SampleFormat::S16])]);
    let player = Player::with_backend(correcting_the_room(0.5), move |_| Ok(Box::new(backend)))?;

    player.send(Command::Load {
        items: vec![track(&path, 1)],
        start_at: 0,
        autoplay: true,
    })?;
    wait_for(&player, playing, "the stream to open");

    let pulled_past =
        |frames: usize| move |_: &Player, graph: &Graph| graph.played.len() >= frames * frame;

    play_until(
        &player,
        &graph,
        BLOCK_FRAMES,
        pulled_past(8_192),
        "the corrected level to play",
    );

    player
        .request(Command::SetEqualisation(halved))?
        .wait_for(PATIENCE)?;

    let asked_at = graph.lock().played.len() / frame;

    play_until(
        &player,
        &graph,
        BLOCK_FRAMES,
        pulled_past(asked_at + 40_000),
        "the equaliser to take hold",
    );

    let played = graph.lock().played.clone();
    let left: Vec<i32> = played
        .as_chunks::<4>()
        .0
        .iter()
        .map(|frame| i32::from(i16::from_le_bytes([frame[0], frame[1]])))
        .collect();
    let music_from = left
        .iter()
        .position(|sample| sample.abs() > i32::from(level) / 4)
        .expect("the music reached the graph");

    let heard = &left[music_from..];
    let largest_step = heard
        .windows(2)
        .map(|pair| (pair[1] - pair[0]).abs())
        .max()
        .unwrap_or_default();
    let halfway = i32::from(level) / 2;

    assert!(
        heard
            .last()
            .is_some_and(|sample| (sample - halfway).abs() < 64),
        "the equaliser had not taken the level down to half {} frames after it was asked for",
        left.len() - asked_at
    );
    assert!(
        largest_step < 64,
        "the level stepped by {largest_step} where the equaliser came in under the convolver"
    );
    Ok(())
}

#[test]
fn an_equaliser_switched_on_while_the_tail_drains_lets_the_whole_tail_play() -> Result<()> {
    let tree = Tree::new();
    let music = RATE as usize / 4;

    let path = tree.write("short.wav", &steady(8_000, music));
    let frame = frame_bytes(SampleFormat::S16);
    let (backend, graph) = FakeSink::new(vec![sink(&[SampleRate::HZ_44100], &[SampleFormat::S16])]);
    let player = Player::with_backend(correcting_the_room(1.0), move |_| Ok(Box::new(backend)))?;

    player.send(Command::Load {
        items: vec![track(&path, 1)],
        start_at: 0,
        autoplay: true,
    })?;
    wait_for(&player, playing, "the stream to open");
    play_until(
        &player,
        &graph,
        BLOCK_FRAMES * frame,
        |_, graph| graph.played.len() >= (music + 4_096) * frame,
        "the music to play out and the tail to begin",
    );

    player
        .request(Command::SetEqualisation(equalised(vec![(
            1_000.0, 6.0, 1.0,
        )])))?
        .wait_for(PATIENCE)?;
    play_until(
        &player,
        &graph,
        BLOCK_FRAMES * frame,
        |player, _| player.state().playback == PlaybackState::Stopped,
        "the queue to finish",
    );

    let played = graph.lock().played.len() / frame;

    assert!(
        played >= music + RATE as usize,
        "{played} frames played of a quarter second's music under a second's response"
    );
    Ok(())
}

#[test]
fn the_first_band_and_every_edit_after_it_leave_the_stream_open() -> Result<()> {
    let tree = Tree::new();
    let source = pcm(16, FRAMES);

    let path = tree.write("track.wav", &source.file);

    let (player, graph) = player(vec![sink(&[SampleRate::HZ_44100], &[SampleFormat::S16])])?;

    player.send(Command::Load {
        items: vec![track(&path, 1)],
        start_at: 0,
        autoplay: true,
    })?;
    wait_for(&player, playing, "the stream to open");

    player
        .request(Command::SetEqualisation(equalised(vec![(
            1_000.0, 3.0, 1.0,
        )])))?
        .wait_for(PATIENCE)?;

    assert_eq!(
        player.state().output.map(|output| output.mode),
        Some(OutputMode::Converted),
        "the first band left the stream bit-perfect"
    );

    for gain in [4.0, 5.0, 6.0, 7.0] {
        let wanted = equalised(vec![(1_000.0, gain, 1.0)]);

        player
            .request(Command::SetEqualisation(Arc::clone(&wanted)))?
            .wait_for(PATIENCE)?;
        wait_for(
            &player,
            |player| player.output_settings().equaliser == wanted,
            "the engine to publish the edited profile",
        );
    }

    let graph = graph.lock();

    assert_eq!(
        graph.opens,
        1,
        "adding or editing a band reopened the stream: {}",
        pulls(&graph)
    );
    assert_eq!(
        graph.closes, 0,
        "adding or editing a band closed the stream"
    );
    Ok(())
}

#[test]
fn switching_the_equaliser_on_and_off_under_a_resampler_keeps_the_stream_and_its_level()
-> Result<()> {
    const SETTLED_AFTER: usize = 4_096;
    const STEPS_AT_MOST: f64 = 64.0 / 32_768.0;

    let tree = Tree::new();
    let level = 16_000_i16;

    let path = tree.write("steady.wav", &steady(level, RATE as usize * 2));
    let frame = frame_bytes(SampleFormat::S32);
    let (player, graph) = player(vec![sink(&[SampleRate::HZ_48000], &[SampleFormat::S32])])?;

    player.send(Command::Load {
        items: vec![track(&path, 1)],
        start_at: 0,
        autoplay: true,
    })?;
    wait_for(&player, playing, "the stream to open");

    let pulled_past =
        |frames: usize| move |_: &Player, graph: &Graph| graph.played.len() >= frames * frame;

    play_until(
        &player,
        &graph,
        BLOCK_FRAMES,
        pulled_past(SETTLED_AFTER * 2),
        "the resampled level to play",
    );

    player
        .request(Command::SetEqualisation(equalised(vec![(
            1_000.0, 3.0, 1.0,
        )])))?
        .wait_for(PATIENCE)?;
    play_until(
        &player,
        &graph,
        BLOCK_FRAMES,
        pulled_past(32_000),
        "the equaliser to take hold",
    );
    player
        .request(Command::SetEqualisation(Arc::new(Equalisation::default())))?
        .wait_for(PATIENCE)?;
    play_until(
        &player,
        &graph,
        BLOCK_FRAMES,
        pulled_past(72_000),
        "the equaliser to let go",
    );

    let graph = graph.lock();

    assert_eq!(
        (graph.opens, graph.closes),
        (1, 0),
        "the equaliser reopened a stream whose resampler it could carry: {}",
        pulls(&graph)
    );

    let left: Vec<f64> = graph
        .played
        .as_chunks::<8>()
        .0
        .iter()
        .map(|frame| {
            f64::from(i32::from_le_bytes([frame[0], frame[1], frame[2], frame[3]]))
                / f64::from(i32::MAX)
        })
        .collect();
    let largest_step = left
        .windows(2)
        .skip(SETTLED_AFTER)
        .map(|pair| (pair[1] - pair[0]).abs())
        .fold(0.0, f64::max);

    assert!(
        largest_step < STEPS_AT_MOST,
        "the level stepped by {largest_step} where the equaliser came and went"
    );
    Ok(())
}

#[test]
fn a_profile_bound_to_another_device_does_not_reach_this_one() -> Result<()> {
    let tree = Tree::new();
    let source = pcm(16, FRAMES);

    let path = tree.write("track.wav", &source.file);

    let (player, graph) = player(vec![sink(&[SampleRate::HZ_44100], &[SampleFormat::S16])])?;

    player.send(Command::Load {
        items: vec![track(&path, 1)],
        start_at: 0,
        autoplay: true,
    })?;
    wait_for(&player, playing, "the stream to open");

    let elsewhere = Arc::new(Equalisation {
        enabled: true,
        bound: [(
            NodeName::new("alsa_output.somewhere-else"),
            Arc::new(
                Profile::new(
                    Preamp::NONE,
                    vec![Band::new(
                        BandKind::Peaking,
                        Frequency::from_hertz(1_000.0).expect("in range"),
                        BandGain::from_decibels(9.0).expect("in range"),
                        Q::from_units(1.0).expect("in range"),
                    )],
                )
                .expect("one band"),
            ),
        )]
        .into_iter()
        .collect(),
        fallback: None,
    });

    player
        .request(Command::SetEqualisation(Arc::clone(&elsewhere)))?
        .wait_for(PATIENCE)?;
    wait_for(
        &player,
        |player| player.output_settings().equaliser == elsewhere,
        "the engine to publish the binding",
    );

    assert_eq!(
        player.state().output.map(|output| output.mode),
        Some(OutputMode::BitPerfect),
        "a profile bound to another device coloured this one"
    );
    assert_eq!(
        graph.lock().opens,
        1,
        "a profile bound to another device reopened this stream"
    );
    Ok(())
}

#[test]
fn a_profile_bound_under_an_alias_of_the_sink_reaches_it_and_one_under_its_name_still_does()
-> Result<()> {
    let tree = Tree::new();
    let source = pcm(16, FRAMES);

    let path = tree.write("track.wav", &source.file);

    let aliased = SinkInfo {
        aliases: vec![NodeName::new("alsa_output.under-its-address")],
        ..sink(&[SampleRate::HZ_44100], &[SampleFormat::S16])
    };
    let (player, _graph) = player(vec![aliased.clone()])?;

    player.send(Command::Load {
        items: vec![track(&path, 1)],
        start_at: 0,
        autoplay: true,
    })?;
    wait_for(&player, playing, "the stream to open");

    let boost = |decibels: f64| {
        Arc::new(
            Profile::new(
                Preamp::NONE,
                vec![Band::new(
                    BandKind::Peaking,
                    Frequency::from_hertz(1_000.0).expect("in range"),
                    BandGain::from_decibels(decibels).expect("in range"),
                    Q::from_units(1.0).expect("in range"),
                )],
            )
            .expect("one band"),
        )
    };
    let bound_under = |name: &NodeName, profile: Arc<Profile>| {
        Arc::new(Equalisation {
            enabled: true,
            bound: [(name.clone(), profile)].into_iter().collect(),
            fallback: None,
        })
    };

    let under_the_alias = bound_under(&aliased.aliases[0], boost(9.0));

    player
        .request(Command::SetEqualisation(Arc::clone(&under_the_alias)))?
        .wait_for(PATIENCE)?;
    wait_for(
        &player,
        |player| player.state().output.map(|output| output.mode) == Some(OutputMode::Converted),
        "the profile bound under the alias to reach the sink",
    );

    let under_the_name = bound_under(&aliased.name, boost(9.0));

    player
        .request(Command::SetEqualisation(under_the_name))?
        .wait_for(PATIENCE)?;
    wait_for(
        &player,
        |player| player.state().output.map(|output| output.mode) == Some(OutputMode::Converted),
        "the profile bound under the name to reach the sink",
    );
    Ok(())
}

#[test]
fn the_bytes_the_graph_is_handed_carry_the_correction() -> Result<()> {
    let tree = Tree::new();
    let source = pcm(16, FRAMES);

    let path = tree.write("track.wav", &source.file);

    let loudness = |equaliser: Option<Arc<Equalisation>>| -> Result<f64> {
        let (player, graph) = player(vec![sink(&[SampleRate::HZ_44100], &[SampleFormat::S16])])?;

        if let Some(equaliser) = equaliser {
            player
                .request(Command::SetEqualisation(equaliser))?
                .wait_for(PATIENCE)?;
        }

        player.send(Command::Load {
            items: vec![track(&path, 1)],
            start_at: 0,
            autoplay: true,
        })?;
        wait_for(&player, playing, "the stream to open");
        play_until(
            &player,
            &graph,
            BLOCK_FRAMES,
            |_, graph| graph.played.len() >= BLOCK_FRAMES * frame_bytes(SampleFormat::S16) * 8,
            "a run of the tone to reach the graph",
        );

        let played = graph.lock().played.clone();

        player.shutdown()?;

        let words = played.as_chunks::<2>().0;
        let energy: f64 = words
            .iter()
            .map(|word| {
                let sample = f64::from(i16::from_le_bytes(*word));
                sample * sample
            })
            .sum();
        Ok((energy / words.len().max(1) as f64).sqrt())
    };

    let shelved = Arc::new(Equalisation {
        enabled: true,
        bound: BTreeMap::new(),
        fallback: Some(Arc::new(
            Profile::new(
                Preamp::NONE,
                vec![Band::new(
                    BandKind::LowShelf,
                    Frequency::from_hertz(200.0).expect("in range"),
                    BandGain::from_decibels(-12.0).expect("in range"),
                    Q::from_units(0.7).expect("in range"),
                )],
            )
            .expect("one band"),
        )),
    });

    let flat = loudness(None)?;
    let cut = loudness(Some(shelved))?;

    assert!(
        flat > 0.0,
        "nothing reached the graph without the equaliser"
    );
    assert!(
        cut < flat / 2.0,
        "a -12 dB shelf under the whole waveform took {flat:.0} only down to {cut:.0}"
    );
    Ok(())
}

fn overs_after_playing(path: &Path, equaliser: Arc<Equalisation>, true_peak: bool) -> Result<u64> {
    let (player, graph) = player(vec![sink(&[SampleRate::HZ_44100], &[SampleFormat::S16])])?;

    player
        .request(Command::SetTruePeak(true_peak))?
        .wait_for(PATIENCE)?;
    player
        .request(Command::SetEqualisation(equaliser))?
        .wait_for(PATIENCE)?;
    player.send(Command::Load {
        items: vec![track(path, 1)],
        start_at: 0,
        autoplay: true,
    })?;
    wait_for(&player, playing, "the stream to open");
    play_until(
        &player,
        &graph,
        BLOCK_FRAMES,
        |_, graph| graph.played.len() >= BLOCK_FRAMES * frame_bytes(SampleFormat::S16) * 8,
        "a run of the tone to reach the graph",
    );

    let overs = player.state().output.map_or(0, |output| output.overs);

    player.shutdown()?;
    Ok(overs)
}

#[test]
fn a_boost_that_reaches_the_clamp_with_true_peak_off_is_counted_and_a_cut_is_not() -> Result<()> {
    let tree = Tree::new();
    let source = pcm(16, FRAMES);

    let path = tree.write("track.wav", &source.file);

    let boosted = overs_after_playing(&path, equalised(vec![(1_000.0, 6.0, 0.3)]), false)?;
    let cut = overs_after_playing(&path, equalised(vec![(1_000.0, -6.0, 0.3)]), false)?;

    assert!(
        boosted > 0,
        "a +6 dB boost over a full-scale ramp clamped nothing"
    );
    assert_eq!(cut, 0, "a cut was counted as clamped");
    Ok(())
}

#[test]
fn with_true_peak_on_the_guard_leaves_nothing_to_clamp_and_so_nothing_to_count() -> Result<()> {
    let tree = Tree::new();
    let source = pcm(16, FRAMES);

    let path = tree.write("track.wav", &source.file);

    let guarded = overs_after_playing(&path, equalised(vec![(1_000.0, 6.0, 0.3)]), true)?;

    assert_eq!(guarded, 0, "the guard let samples past full scale through");
    Ok(())
}

#[test]
fn the_equaliser_survives_a_track_change() -> Result<()> {
    let tree = Tree::new();
    let source = pcm(16, 4_000);

    let first = tree.write("first.wav", &source.file);
    let second = tree.write("second.wav", &source.file);

    let (player, _graph) = player(vec![sink(&[SampleRate::HZ_44100], &[SampleFormat::S16])])?;
    let wanted = equalised(vec![(1_000.0, 6.0, 1.0)]);

    player
        .request(Command::SetEqualisation(Arc::clone(&wanted)))?
        .wait_for(PATIENCE)?;

    player.send(Command::Load {
        items: vec![track(&first, 1), track(&second, 2)],
        start_at: 0,
        autoplay: true,
    })?;
    wait_for(&player, playing, "the first track to open");

    player.request(Command::Next)?.wait_for(PATIENCE)?;
    wait_for(
        &player,
        |player| plays(player, 2) && player.state().output.is_some(),
        "the second track's stream to open",
    );

    assert_eq!(player.output_settings().equaliser, wanted);
    assert_eq!(
        player.state().output.map(|output| output.mode),
        Some(OutputMode::Converted),
        "the equaliser did not follow the track change"
    );
    Ok(())
}

#[test]
fn a_queue_resumed_opens_paused_on_the_row_it_was_left_on_at_that_frame() -> Result<()> {
    let tree = Tree::new();
    let source = pcm(16, FRAMES);

    let paths: Vec<PathBuf> = (0..3)
        .map(|n| tree.write(&format!("{n}.wav"), &source.file))
        .collect();
    let resumed = Frames(FRAMES as u64 / 2);
    let left_on = MediaLocation::local(&paths[1]);

    let (player, graph) = player(vec![sink(&[SampleRate::HZ_44100], &[SampleFormat::S16])])?;

    player
        .request(Command::Resume(Resumption {
            rows: (0..3).map(|n| kept(&paths[n])).collect(),
            order: (0..3).collect(),
            row: 1,
            at: resumed,
            shuffle: false,
            repeat: None,
            next: None,
        }))?
        .wait_for(PATIENCE)?;

    wait_for(
        &player,
        |player| playing_row(player).as_ref() == Some(&left_on),
        "the resumed row to be the one open",
    );

    let state = player.state();

    assert_eq!(
        state.playback,
        PlaybackState::Paused,
        "a queue resumed into started playing on its own"
    );
    assert_eq!(
        state.current.map(|track| track.position),
        Some(resumed),
        "the resumed row did not open where it was left"
    );

    let graph = graph.lock();

    assert!(
        graph.played.is_empty(),
        "a queue resumed into handed the graph audio before anything asked it to"
    );
    assert_eq!(
        graph.opens, 0,
        "a queue resumed into opened a stream before anything asked it to"
    );
    Ok(())
}

#[test]
fn a_queue_resumed_over_another_as_long_names_its_song_by_an_id_the_old_one_never_held()
-> Result<()> {
    let tree = Tree::new();
    let source = pcm(16, FRAMES);

    let old = tree.write("old.wav", &source.file);
    let new = tree.write("new.wav", &source.file);
    let resumed_on = |path: &Path| Resumption {
        rows: vec![kept(path)],
        order: vec![0],
        row: 0,
        at: Frames::ZERO,
        shuffle: false,
        repeat: None,
        next: None,
    };

    let (player, _graph) = player(vec![sink(&[SampleRate::HZ_44100], &[SampleFormat::S16])])?;

    player
        .request(Command::Resume(resumed_on(&old)))?
        .wait_for(PATIENCE)?;

    let before = player.state().current.expect("the old song open");

    player
        .request(Command::Resume(resumed_on(&new)))?
        .wait_for(PATIENCE)?;
    wait_for(
        &player,
        |player| playing_row(player) == Some(MediaLocation::local(&new)),
        "the new song to be the one open",
    );

    let after = player.state().current.expect("the new song open");

    assert_eq!(after.duration, before.duration);
    assert_ne!(
        after.id, before.id,
        "the song of a queue that replaced another took the id the old song held"
    );
    Ok(())
}

#[test]
fn a_queue_loaded_over_another_gives_none_of_its_rows_an_id_the_old_one_held() -> Result<()> {
    let tree = Tree::new();
    let source = pcm(16, FRAMES);

    let old = tree.write("old.wav", &source.file);
    let new = tree.write("new.wav", &source.file);

    let (player, _graph) = player(vec![sink(&[SampleRate::HZ_44100], &[SampleFormat::S16])])?;

    player
        .request(Command::Load {
            items: vec![track(&old, u64::MAX)],
            start_at: 0,
            autoplay: false,
        })?
        .wait_for(PATIENCE)?;

    let before: Vec<TrackId> = player.queue().iter().map(|item| item.id).collect();

    player
        .request(Command::Load {
            items: vec![track(&new, u64::MAX)],
            start_at: 0,
            autoplay: false,
        })?
        .wait_for(PATIENCE)?;

    let after: Vec<TrackId> = player.queue().iter().map(|item| item.id).collect();

    assert_eq!(drawn(&player), vec![MediaLocation::local(&new)]);
    assert!(
        after.iter().all(|id| !before.contains(id)),
        "a row of the new queue took an id a row of the old one held"
    );
    Ok(())
}

#[test]
fn playing_a_resumed_queue_carries_on_from_where_it_was_left() -> Result<()> {
    let tree = Tree::new();
    let source = pcm(16, FRAMES);

    let path = tree.write("track.wav", &source.file);
    let resumed = Frames(FRAMES as u64 / 2);

    let (player, graph) = player(vec![sink(&[SampleRate::HZ_44100], &[SampleFormat::S16])])?;

    player
        .request(Command::Resume(Resumption {
            rows: vec![kept(&path)],
            order: vec![0],
            row: 0,
            at: resumed,
            shuffle: false,
            repeat: None,
            next: None,
        }))?
        .wait_for(PATIENCE)?;
    player.request(Command::Play)?.wait_for(PATIENCE)?;

    let tail = source.stream.len() - resumed.get() as usize * frame_bytes(SampleFormat::S16);

    play_until(
        &player,
        &graph,
        BLOCK_FRAMES * frame_bytes(SampleFormat::S16),
        |_, graph| graph.played.len() >= tail,
        "the rest of the resumed track to reach the graph",
    );

    let graph = graph.lock();

    assert!(
        heard_as_faded_in(
            &graph.played[..tail],
            &source.stream[source.stream.len() - tail..]
        ),
        "a resumed track handed the graph bytes from somewhere other than where it was left"
    );
    Ok(())
}

#[test]
fn a_chain_reshaped_mid_song_behind_a_new_true_peak_guard_is_heard_at_the_frame_it_was()
-> Result<()> {
    const PULLED: usize = 256;
    const PULLS: usize = 4;

    let tree = Tree::new();
    let path = tree.write("track.wav", &pcm(16, FRAMES).file);
    let frame = frame_bytes(SampleFormat::S16);

    let (player, graph) = settled_over(
        vec![sink(&[SampleRate::HZ_44100], &[SampleFormat::S16])],
        Arc::new(Sources::local()),
        EngineConfig {
            true_peak: true,
            ..config()
        },
    )?;

    player.send(Command::Load {
        items: vec![track(&path, 1)],
        start_at: 0,
        autoplay: true,
    })?;
    wait_for(&player, playing, "the stream to open");

    let start = Moment::now();

    for pulled in 0..PULLS {
        graph.lock().pull_heard(
            PULLED * frame,
            start.after_frames((pulled * PULLED) as f64, SampleRate::HZ_44100),
        );
    }

    wait_for(
        &player,
        |player| player.heard_at().is_some(),
        "the stream to be heard",
    );
    player
        .request(Command::SetVolume(Volume::MAX))?
        .wait_for(PATIENCE)?;

    let before = player.heard_at().expect("the stream is heard");
    let opens = graph.lock().opens;

    player
        .request(Command::SetVolume(Volume::new(0.5).expect("a volume")))?
        .wait_for(PATIENCE)?;

    let after = player.heard_at().expect("the stream is heard");

    assert_eq!(graph.lock().opens, opens, "the volume reopened the stream");
    assert_eq!(
        after.frame, before.frame,
        "a guard that has taken nothing yet was counted as holding its delay"
    );
    Ok(())
}

#[test]
fn a_queue_loaded_from_the_top_with_nothing_to_play_opens_no_track() -> Result<()> {
    let tree = Tree::new();
    let source = pcm(16, FRAMES);

    let path = tree.write("track.wav", &source.file);

    let (player, _graph) = player(vec![sink(&[SampleRate::HZ_44100], &[SampleFormat::S16])])?;

    player
        .request(Command::Load {
            items: vec![track(&path, 1)],
            start_at: 0,
            autoplay: false,
        })?
        .wait_for(PATIENCE)?;

    let state = player.state();

    assert_eq!(state.queue_len, 1, "the queue did not take the row");
    assert!(
        state.current.is_none(),
        "a load that was to play nothing and start nowhere opened a track anyway"
    );
    Ok(())
}

#[test]
fn a_shuffled_queue_resumed_plays_as_it_played_and_unshuffles_into_what_it_was_loaded_as()
-> Result<()> {
    let tree = Tree::new();
    let source = pcm(16, FRAMES);

    let paths: Vec<PathBuf> = (0..4)
        .map(|n| tree.write(&format!("{n}.wav"), &source.file))
        .collect();
    let played = [2_usize, 0, 3, 1];

    let (player, _graph) = player(vec![sink(&[SampleRate::HZ_44100], &[SampleFormat::S16])])?;

    player
        .request(Command::Resume(Resumption {
            rows: paths.iter().map(|path| kept(path)).collect(),
            order: played.to_vec(),
            row: 0,
            at: Frames::ZERO,
            shuffle: true,
            repeat: Some(RepeatMode::Queue),
            next: None,
        }))?
        .wait_for(PATIENCE)?;

    assert!(
        player.state().shuffle,
        "a queue resumed under shuffle came back without it"
    );
    assert_eq!(
        player.state().repeat,
        RepeatMode::Queue,
        "a queue resumed under repeat came back without it"
    );
    assert_eq!(
        drawn(&player),
        played
            .iter()
            .map(|n| MediaLocation::local(&paths[*n]))
            .collect::<Vec<_>>(),
        "a resumed queue plays in an order the run that kept it never played"
    );
    assert_eq!(
        playing_row(&player),
        Some(MediaLocation::local(&paths[2])),
        "the resumed row is not the one the queue was left on"
    );

    player
        .request(Command::SetShuffle(false))?
        .wait_for(PATIENCE)?;

    assert_eq!(
        drawn(&player),
        paths.iter().map(MediaLocation::local).collect::<Vec<_>>(),
        "the order the queue was loaded in did not survive the run"
    );
    assert_eq!(
        playing_row(&player),
        Some(MediaLocation::local(&paths[2])),
        "unshuffling a resumed queue took the row it was playing away"
    );
    Ok(())
}

#[test]
fn a_resumption_naming_no_repeat_leaves_the_one_in_force() -> Result<()> {
    let tree = Tree::new();
    let path = tree.write("one.wav", &pcm(16, FRAMES).file);

    let (player, _graph) = player(vec![sink(&[SampleRate::HZ_44100], &[SampleFormat::S16])])?;

    player
        .request(Command::SetRepeat(RepeatMode::Track))?
        .wait_for(PATIENCE)?;
    player
        .request(Command::Resume(Resumption {
            rows: vec![kept(&path)],
            ..Resumption::default()
        }))?
        .wait_for(PATIENCE)?;

    assert_eq!(player.state().queue_len, 1);
    assert_eq!(player.state().repeat, RepeatMode::Track);
    Ok(())
}

#[test]
fn what_the_engine_publishes_beside_the_queue_says_where_each_row_was_loaded() -> Result<()> {
    let tree = Tree::new();
    let source = pcm(16, FRAMES);

    let paths: Vec<PathBuf> = (0..8)
        .map(|n| tree.write(&format!("{n}.wav"), &source.file))
        .collect();

    let (player, _graph) = player(vec![sink(&[SampleRate::HZ_44100], &[SampleFormat::S16])])?;

    player
        .request(Command::Load {
            items: (0..8).map(|n| track(&paths[n], n as u64 + 1)).collect(),
            start_at: 0,
            autoplay: false,
        })?
        .wait_for(PATIENCE)?;

    let loaded = player.queued();

    assert_eq!(
        loaded.rows.loaded_at().collect::<Vec<_>>(),
        (0..8).collect::<Vec<_>>(),
        "a queue nothing has reordered draws itself out of order"
    );

    player
        .request(Command::SetShuffle(true))?
        .wait_for(PATIENCE)?;

    let shuffled = player.queued();

    assert_ne!(
        shuffled.revision, loaded.revision,
        "shuffling published the queue that was drawn before it"
    );
    assert_eq!(shuffled.rows.len(), 8);

    for (row, loaded_at) in shuffled.rows.loaded_at().enumerate() {
        assert_eq!(
            shuffled.rows[row].location,
            MediaLocation::local(&paths[loaded_at]),
            "row {row} says it was loaded somewhere it was not"
        );
    }
    Ok(())
}

#[test]
fn putting_the_queue_in_order_leaves_the_playing_row_playing() -> Result<()> {
    let tree = Tree::new();
    let source = pcm(16, FRAMES);

    let paths: Vec<PathBuf> = (0..4)
        .map(|n| tree.write(&format!("{n}.wav"), &source.file))
        .collect();

    let (player, graph) = player(vec![sink(&[SampleRate::HZ_44100], &[SampleFormat::S16])])?;

    player.send(Command::Load {
        items: (0..4).map(|n| track(&paths[n], n as u64 + 1)).collect(),
        start_at: 1,
        autoplay: true,
    })?;
    wait_for(&player, playing, "the second track to open");
    stand_still(&player);

    player
        .request(Command::Order(vec![3, 2, 1, 0]))?
        .wait_for(PATIENCE)?;
    wait_for(
        &player,
        |player| {
            player
                .queue()
                .first()
                .is_some_and(|item| item.id.get() == 4)
        },
        "the reordered queue to publish",
    );

    assert_eq!(
        player
            .queue()
            .iter()
            .map(|item| item.id.get())
            .collect::<Vec<u64>>(),
        vec![4, 3, 2, 1],
        "the queue was not put in the order it was given"
    );
    assert_eq!(player.state().queue_position, Some(2));
    assert_eq!(player.state().current.map(|track| track.id.get()), Some(2));
    assert_eq!(graph.lock().opens, 1, "a reordering reopened the stream");

    let refused = player
        .request(Command::Order(vec![0, 0, 1, 2]))?
        .wait_for(PATIENCE);

    assert!(
        matches!(refused, Err(EngineError::NotAnOrder { named: 4, len: 4 })),
        "a run naming one row twice was taken as an order: {refused:?}"
    );

    let short = player
        .request(Command::Order(vec![0, 1]))?
        .wait_for(PATIENCE);

    assert!(
        matches!(short, Err(EngineError::NotAnOrder { named: 2, len: 4 })),
        "a run naming half the queue was taken as an order: {short:?}"
    );

    Ok(())
}

fn dozing(player: &Player) -> Option<Until> {
    player.state().sleeping.map(|asleep| asleep.until)
}

fn faulted(player: &Player) -> Vec<String> {
    player
        .events()
        .try_iter()
        .filter_map(|event| match event {
            Event::CommandFailed { command, error } => Some(format!("{command}: {error}")),
            Event::Failed { track, error } => Some(format!("track {track}: {error}")),
            _ => None,
        })
        .collect()
}

#[test]
fn an_event_raised_by_the_last_command_before_the_player_stops_is_still_told() -> Result<()> {
    let (player, _graph) = player(vec![sink(&[SampleRate::HZ_44100], &[SampleFormat::S16])])?;
    let events = player.events().clone();

    player.send(Command::Order(vec![0, 1]))?;
    player.shutdown()?;

    let refused = events
        .try_iter()
        .any(|event| matches!(event, Event::CommandFailed { .. }));

    assert!(
        refused,
        "the refusal of a command sent as the player stopped was never told"
    );
    Ok(())
}

#[test]
fn a_settled_command_lands_with_its_state_published_and_a_refusal_is_still_announced() -> Result<()>
{
    let tree = Tree::new();
    let source = pcm(16, FRAMES);

    let first = tree.write("one.wav", &source.file);
    let second = tree.write("two.wav", &source.file);

    let (player, _graph) = player(vec![sink(&[SampleRate::HZ_44100], &[SampleFormat::S16])])?;

    player
        .settle(Command::Load {
            items: vec![track(&first, 1), track(&second, 2)],
            start_at: 0,
            autoplay: true,
        })?
        .wait_for(PATIENCE)?;

    assert!(
        plays(&player, 1),
        "a settled load had not published its track"
    );

    player.settle(Command::Next)?.wait_for(PATIENCE)?;

    assert!(
        plays(&player, 2),
        "a settled skip had not published its track"
    );

    player.settle(Command::Pause)?.wait_for(PATIENCE)?;

    assert!(paused(&player), "a settled pause had not published itself");

    player
        .settle(Command::Remove(Span::one(9)))?
        .wait_for(PATIENCE)?;

    let refused = faulted(&player);

    assert_eq!(
        refused.len(),
        1,
        "a settled refusal was not announced: {refused:?}"
    );

    player
        .request(Command::Remove(Span::one(9)))?
        .wait_for(PATIENCE)
        .expect_err("a refused removal to answer its refusal");

    assert_eq!(
        faulted(&player),
        Vec::<String>::new(),
        "a refusal handed back to its asker was announced as well"
    );

    Ok(())
}

#[test]
fn a_sleep_timer_pauses_the_transport_when_its_time_is_out() -> Result<()> {
    let tree = Tree::new();
    let source = pcm(16, FRAMES);

    let path = tree.write("track.wav", &source.file);

    let (player, graph) = player(vec![sink(&[SampleRate::HZ_44100], &[SampleFormat::S16])])?;

    player.send(Command::Load {
        items: vec![track(&path, 1)],
        start_at: 0,
        autoplay: true,
    })?;
    wait_for(&player, playing, "the stream to open");

    player
        .request(Command::SleepUntil(Some(Until::After(A_SHORT_DOZE))))?
        .wait_for(PATIENCE)?;
    wait_for(&player, paused, "the sleep timer to pause the transport");

    assert!(
        !graph.lock().active,
        "the graph kept pulling past the timer"
    );
    assert_eq!(
        dozing(&player),
        None,
        "a timer that fired is still published"
    );
    assert!(
        plays(&player, 1),
        "the sleep timer dropped the track rather than pausing it"
    );
    assert_eq!(graph.lock().opens, 1, "the sleep timer reopened the stream");
    Ok(())
}

fn left_channel(played: &[u8]) -> Vec<i32> {
    played
        .as_chunks::<4>()
        .0
        .iter()
        .map(|frame| i32::from(i16::from_le_bytes([frame[0], frame[1]])))
        .collect()
}

fn largest_step(samples: &[i32]) -> i32 {
    samples
        .windows(2)
        .map(|pair| (pair[1] - pair[0]).abs())
        .max()
        .unwrap_or_default()
}

fn a_steady_level_playing(level: i16) -> Result<(Player, Arc<Mutex<Graph>>, Tree)> {
    a_steady_level_playing_for(level, 6)
}

fn a_steady_level_playing_for(
    level: i16,
    seconds: usize,
) -> Result<(Player, Arc<Mutex<Graph>>, Tree)> {
    let tree = Tree::new();
    let path = tree.write("steady.wav", &steady(level, RATE as usize * seconds));
    let (player, graph) = player(vec![sink(&[SampleRate::HZ_44100], &[SampleFormat::S16])])?;

    player.send(Command::Load {
        items: vec![track(&path, 1)],
        start_at: 0,
        autoplay: true,
    })?;
    wait_for(&player, playing, "the stream to open");
    play_until(
        &player,
        &graph,
        BLOCK_FRAMES * frame_bytes(SampleFormat::S16),
        |_, graph| graph.played.len() >= 4_096 * frame_bytes(SampleFormat::S16),
        "the steady level to play",
    );
    Ok((player, graph, tree))
}

#[test]
fn a_pause_fades_the_level_out_and_a_play_fades_it_back_in() -> Result<()> {
    let level = 16_000_i16;
    let (player, graph, _tree) = a_steady_level_playing(level)?;
    let pull = BLOCK_FRAMES * frame_bytes(SampleFormat::S16);

    player.request(Command::Pause)?.wait_for(PATIENCE)?;
    play_until(
        &player,
        &graph,
        pull,
        |_, graph| !graph.active,
        "the graph to stand down once the level had faded out",
    );

    let paused_at = graph.lock().played.len();
    let faded_out = left_channel(&graph.lock().played);

    player.request(Command::Play)?.wait_for(PATIENCE)?;
    play_until(
        &player,
        &graph,
        pull,
        |_, graph| graph.played.len() >= paused_at + 2_048 * frame_bytes(SampleFormat::S16),
        "the level to come back",
    );

    let heard = left_channel(&graph.lock().played);

    assert_eq!(
        faded_out.last().copied(),
        Some(0),
        "the pause cut rather than faded"
    );
    assert!(
        largest_step(&faded_out) < 64,
        "the pause stepped the level by {}",
        largest_step(&faded_out)
    );
    assert_eq!(heard.last().copied(), Some(i32::from(level)));
    assert!(
        largest_step(&heard) < 64,
        "the level stepped by {} where it came back",
        largest_step(&heard)
    );
    Ok(())
}

#[test]
fn a_stop_fades_the_level_out_before_the_stream_closes() -> Result<()> {
    let (player, graph, _tree) = a_steady_level_playing(16_000)?;

    player.request(Command::Stop)?.wait_for(PATIENCE)?;
    play_until(
        &player,
        &graph,
        BLOCK_FRAMES * frame_bytes(SampleFormat::S16),
        |_, graph| graph.closes == 1,
        "the stream to close once the level had faded out",
    );

    let heard = left_channel(&graph.lock().played);

    assert_eq!(
        heard.last().copied(),
        Some(0),
        "the stop cut rather than faded"
    );
    assert!(
        largest_step(&heard) < 64,
        "the stop stepped the level by {}",
        largest_step(&heard)
    );
    Ok(())
}

#[test]
fn shutting_down_a_playing_engine_fades_before_the_stream_closes() -> Result<()> {
    let (player, graph, _tree) = a_steady_level_playing(16_000)?;
    let pull = BLOCK_FRAMES * frame_bytes(SampleFormat::S16);
    let player = Arc::new(player);
    let stopping = Arc::clone(&player);
    let shutting_down = thread::spawn(move || stopping.stop_engine());
    let deadline = Instant::now() + PATIENCE;

    while !shutting_down.is_finished() && Instant::now() < deadline {
        graph.lock().pull(pull);
        thread::sleep(Duration::from_millis(5));
    }

    assert!(shutting_down.is_finished(), "the engine did not shut down");

    shutting_down.join().expect("the engine shuts down");

    assert!(matches!(
        player.send(Command::Play),
        Err(EngineError::EngineStopped)
    ));

    let held = graph.lock();
    let heard = left_channel(&held.played);

    assert_eq!(held.closes, 1);
    assert_eq!(heard.last().copied(), Some(0));
    assert!(largest_step(&heard) < 64);
    Ok(())
}

#[test]
fn a_sleep_timer_fades_the_music_out_before_it_pauses() -> Result<()> {
    let (player, graph, _tree) =
        a_steady_level_playing_for(16_000, LONGER_THAN_A_DOZE_PULLED_FAST_SECONDS)?;

    player
        .request(Command::SleepUntil(Some(Until::After(
            A_DOZE_A_STALLED_ENGINE_STILL_FADES,
        ))))?
        .wait_for(PATIENCE)?;
    play_until(
        &player,
        &graph,
        BLOCK_FRAMES * frame_bytes(SampleFormat::S16),
        |player, graph| paused(player) && !graph.active,
        "the sleep timer to pause the transport and the graph to stand down",
    );

    let heard = left_channel(&graph.lock().played);

    assert_eq!(
        heard.last().copied(),
        Some(0),
        "the timer cut the music rather than faded it"
    );
    assert!(
        largest_step(&heard) < 16,
        "the timer's fade stepped the level by {}",
        largest_step(&heard)
    );
    Ok(())
}

#[test]
fn a_seek_back_under_an_end_of_track_timer_lifts_the_fade_it_had_begun() -> Result<()> {
    let level = 16_000_i32;
    let block = BLOCK_FRAMES * frame_bytes(SampleFormat::S16);
    let (player, graph, _tree) = a_steady_level_playing_for(16_000, 14)?;

    player
        .request(Command::SleepUntil(Some(Until::EndOfTrack)))?
        .wait_for(PATIENCE)?;
    play_until(
        &player,
        &graph,
        block,
        |_, graph| {
            left_channel(&graph.played[graph.played.len().saturating_sub(4)..])
                .last()
                .is_some_and(|sample| *sample < level * 3 / 4)
        },
        "the fade toward sleep to begin",
    );

    player
        .request(Command::Seek(Frames(0)))?
        .wait_for(PATIENCE)?;

    let sought_at = graph.lock().played.len();
    let lifted = level * 9 / 10;

    play_until(
        &player,
        &graph,
        block,
        |_, graph| {
            left_channel(&graph.played[sought_at..])
                .iter()
                .any(|sample| *sample > lifted)
        },
        "the fade to be lifted by the seek",
    );
    Ok(())
}

const A_GRAPH_THAT_STALLS: Duration = Duration::from_millis(120);

#[test]
fn a_seek_back_inside_the_sleep_fade_never_hushes_a_ring_the_graph_has_not_heard() -> Result<()> {
    let level = 16_000_i32;
    let block = BLOCK_FRAMES * frame_bytes(SampleFormat::S16);
    let (player, graph, _tree) = a_steady_level_playing_for(16_000, 6)?;

    player
        .request(Command::SleepUntil(Some(Until::EndOfTrack)))?
        .wait_for(PATIENCE)?;
    play_until(
        &player,
        &graph,
        block,
        |_, graph| {
            left_channel(&graph.played[graph.played.len().saturating_sub(4)..])
                .last()
                .is_some_and(|sample| *sample < level * 3 / 4)
        },
        "the fade toward sleep to begin",
    );

    player
        .request(Command::Seek(Frames(0)))?
        .wait_for(PATIENCE)?;
    thread::sleep(A_GRAPH_THAT_STALLS);
    player
        .request(Command::SleepUntil(Some(Until::EndOfTrack)))?
        .wait_for(PATIENCE)?;

    play_until(
        &player,
        &graph,
        block,
        |player, _| !playing(player),
        "the timer to end the track after the seek back",
    );
    Ok(())
}

#[test]
fn a_sleep_timer_set_to_the_end_of_a_track_leaves_the_queue_on_the_next_row() -> Result<()> {
    let tree = Tree::new();
    let source = pcm(16, 4_000);

    let first = tree.write("first.wav", &source.file);
    let second = tree.write("second.wav", &source.file);

    let (player, graph) = player(vec![sink(&[SampleRate::HZ_44100], &[SampleFormat::S16])])?;

    player
        .request(Command::SleepUntil(Some(Until::EndOfTrack)))?
        .wait_for(PATIENCE)?;
    player.send(Command::Load {
        items: vec![track(&first, 1), track(&second, 2)],
        start_at: 0,
        autoplay: true,
    })?;

    play_until(
        &player,
        &graph,
        BLOCK_FRAMES * frame_bytes(SampleFormat::S16),
        |player, _| paused(player) && plays(player, 2),
        "the timer to leave the second row cued",
    );

    assert_eq!(player.state().queue_position, Some(1));
    assert_eq!(
        dozing(&player),
        None,
        "a timer that fired is still published"
    );

    let graph = graph.lock();

    assert!(
        graph.played.len() >= source.stream.len(),
        "the first track was cut short of the sleep timer"
    );
    assert!(
        graph.played[source.stream.len()..]
            .iter()
            .all(|byte| *byte == 0),
        "the second track played past the sleep timer"
    );
    assert_eq!(graph.opens, 1, "the second row opened a stream anyway");
    Ok(())
}

#[test]
fn an_end_of_track_timer_under_a_long_impulse_or_none_pauses_on_the_next_row() -> Result<()> {
    for room in [Some(4.0), None] {
        let tree = Tree::new();
        let first = tree.write("first.wav", &steady(16_000, RATE as usize * 2));
        let second = tree.write("second.wav", &steady(16_000, RATE as usize * 2));
        let config = room.map_or_else(config, correcting_the_room);

        let (backend, graph) =
            FakeSink::new(vec![sink(&[SampleRate::HZ_44100], &[SampleFormat::S16])]);
        let player = once_surveyed(Player::with_backend(config, move |_| {
            Ok(Box::new(backend))
        })?);

        player
            .request(Command::SleepUntil(Some(Until::EndOfTrack)))?
            .wait_for(PATIENCE)?;
        player.send(Command::Load {
            items: vec![track(&first, 1), track(&second, 2)],
            start_at: 0,
            autoplay: true,
        })?;

        play_until(
            &player,
            &graph,
            BLOCK_FRAMES * frame_bytes(SampleFormat::S16),
            |player, _| paused(player) && plays(player, 2),
            "the timer to end the first track and cue the second",
        );

        assert_eq!(
            dozing(&player),
            None,
            "a timer that fired under {room:?} seconds of response is still published"
        );
    }
    Ok(())
}

#[test]
fn an_end_of_queue_timer_set_while_a_long_response_rings_past_the_music_ends_the_queue()
-> Result<()> {
    let tree = Tree::new();
    let path = tree.write("steady.wav", &steady(16_000, RATE as usize));
    let block = BLOCK_FRAMES * frame_bytes(SampleFormat::S16);

    let (backend, graph) = FakeSink::new(vec![sink(&[SampleRate::HZ_44100], &[SampleFormat::S16])]);
    let player = once_surveyed(Player::with_backend(correcting_the_room(4.0), move |_| {
        Ok(Box::new(backend))
    })?);

    player.send(Command::Load {
        items: vec![track(&path, 1)],
        start_at: 0,
        autoplay: true,
    })?;
    wait_for(&player, playing, "the stream to open");
    play_until(
        &player,
        &graph,
        block,
        |_, graph| graph.played.len() >= RATE as usize * 2 * frame_bytes(SampleFormat::S16),
        "the music to end and its response to ring on",
    );

    assert!(playing(&player), "the response stopped ringing early");

    player
        .request(Command::SleepUntil(Some(Until::EndOfQueue)))?
        .wait_for(PATIENCE)?;
    play_until(
        &player,
        &graph,
        block,
        |player, _| !playing(player),
        "the timer to end the ringing track and the queue",
    );
    Ok(())
}

#[test]
fn an_end_of_track_timer_over_a_dop_stream_plays_the_track_out_and_pauses_on_the_next_row()
-> Result<()> {
    let named = SourceId::new("held").expect("a lowercase name");
    let sources = Sources::local().and(Arc::new(InMemory {
        source: named.clone(),
        key: "tone.dsf".to_owned(),
        bytes: dsf_tone(),
    }));
    let location = MediaLocation::new(named, "tone.dsf");
    let row = |id| {
        QueueItem::whole(
            TrackId::new(id).expect("a non-zero track id"),
            location.clone(),
        )
    };

    let (player, graph) = settled_over(
        vec![sink(&[SampleRate::HZ_176400], &[SampleFormat::S24])],
        Arc::new(sources),
        EngineConfig {
            dop: true,
            ..config()
        },
    )?;

    player
        .request(Command::SleepUntil(Some(Until::EndOfTrack)))?
        .wait_for(PATIENCE)?;
    player.send(Command::Load {
        items: vec![row(1), row(2)],
        start_at: 0,
        autoplay: true,
    })?;

    play_until(
        &player,
        &graph,
        BLOCK_FRAMES * frame_bytes(SampleFormat::S24),
        |player, _| paused(player) && plays(player, 2),
        "the timer to play the DoP track out and cue the next row",
    );

    assert_eq!(
        dozing(&player),
        None,
        "a timer that fired is still published"
    );
    Ok(())
}

#[test]
fn a_sleep_timer_set_to_the_end_of_a_queue_pauses_where_the_queue_wraps() -> Result<()> {
    let tree = Tree::new();
    let source = pcm(16, 4_000);

    let first = tree.write("first.wav", &source.file);
    let second = tree.write("second.wav", &source.file);

    let (player, graph) = player(vec![sink(&[SampleRate::HZ_44100], &[SampleFormat::S16])])?;

    player
        .request(Command::SetRepeat(RepeatMode::Queue))?
        .wait_for(PATIENCE)?;
    player
        .request(Command::SleepUntil(Some(Until::EndOfQueue)))?
        .wait_for(PATIENCE)?;
    player.send(Command::Load {
        items: vec![track(&first, 1), track(&second, 2)],
        start_at: 0,
        autoplay: true,
    })?;
    wait_for(&player, playing, "the first track to open");

    play_until(
        &player,
        &graph,
        BLOCK_FRAMES * frame_bytes(SampleFormat::S16),
        |player, _| paused(player) && plays(player, 1),
        "the repeating queue to wrap onto the timer",
    );

    assert_eq!(player.state().queue_position, Some(0));
    assert_eq!(
        dozing(&player),
        None,
        "a timer that fired is still published"
    );

    let played = &graph.lock().played;

    assert!(
        played.len() >= source.stream.len() * 2,
        "the queue was cut short of its wrap"
    );
    assert!(
        played[source.stream.len() * 2..]
            .iter()
            .all(|byte| *byte == 0),
        "the wrapped queue played a round and a half"
    );
    Ok(())
}

#[test]
fn an_end_of_queue_timer_under_repeat_queue_fades_the_music_out_before_the_wrap() -> Result<()> {
    let tree = Tree::new();
    let path = tree.write("steady.wav", &steady(16_000, RATE as usize * 6));

    let (player, graph) = player(vec![sink(&[SampleRate::HZ_44100], &[SampleFormat::S16])])?;

    player.send(Command::Load {
        items: vec![track(&path, 1)],
        start_at: 0,
        autoplay: true,
    })?;
    wait_for(&player, playing, "the stream to open");

    player
        .request(Command::SetRepeat(RepeatMode::Queue))?
        .wait_for(PATIENCE)?;
    player
        .request(Command::SleepUntil(Some(Until::EndOfQueue)))?
        .wait_for(PATIENCE)?;
    play_until(
        &player,
        &graph,
        BLOCK_FRAMES * frame_bytes(SampleFormat::S16),
        |player, _| paused(player),
        "the repeating queue to wrap onto the timer",
    );

    let heard = left_channel(&graph.lock().played);

    assert_eq!(
        heard.last().copied(),
        Some(0),
        "the timer cut the music rather than faded it"
    );
    assert!(
        largest_step(&heard) < 16,
        "the timer's fade stepped the level by {}",
        largest_step(&heard)
    );
    Ok(())
}

#[test]
fn removing_the_last_row_under_an_end_of_queue_timer_disarms_it() -> Result<()> {
    let tree = Tree::new();
    let source = pcm(16, FRAMES);

    let path = tree.write("track.wav", &source.file);

    let (player, _graph) = player(vec![sink(&[SampleRate::HZ_44100], &[SampleFormat::S16])])?;

    player.send(Command::Load {
        items: vec![track(&path, 1)],
        start_at: 0,
        autoplay: true,
    })?;
    wait_for(&player, playing, "the stream to open");
    player
        .request(Command::SleepUntil(Some(Until::EndOfQueue)))?
        .wait_for(PATIENCE)?;

    assert_eq!(dozing(&player), Some(Until::EndOfQueue));

    player
        .request(Command::Remove(Span::one(0)))?
        .wait_for(PATIENCE)?;
    wait_for(
        &player,
        |player| player.state().playback == PlaybackState::Stopped,
        "the transport to stop",
    );

    assert_eq!(
        dozing(&player),
        None,
        "a timer for the end of a queue that ended is still armed"
    );
    Ok(())
}

#[test]
fn cancelling_a_sleep_timer_leaves_the_transport_playing() -> Result<()> {
    let tree = Tree::new();
    let source = pcm(16, FRAMES);

    let path = tree.write("track.wav", &source.file);

    let (player, _graph) = player(vec![sink(&[SampleRate::HZ_44100], &[SampleFormat::S16])])?;

    player.send(Command::Load {
        items: vec![track(&path, 1)],
        start_at: 0,
        autoplay: true,
    })?;
    wait_for(&player, playing, "the stream to open");

    player
        .request(Command::SleepUntil(Some(Until::After(A_SHORT_DOZE))))?
        .wait_for(PATIENCE)?;
    player
        .request(Command::SleepUntil(None))?
        .wait_for(PATIENCE)?;
    thread::sleep(A_SHORT_DOZE * 4);

    assert!(playing(&player), "a cancelled timer paused the transport");
    assert_eq!(
        dozing(&player),
        None,
        "a cancelled timer is still published"
    );
    Ok(())
}

#[test]
fn a_sleep_timer_says_how_long_is_left_on_it() -> Result<()> {
    let (player, _graph) = player(vec![sink(&[SampleRate::HZ_44100], &[SampleFormat::S16])])?;

    player
        .request(Command::SleepUntil(Some(Until::After(A_LONG_DOZE))))?
        .wait_for(PATIENCE)?;
    wait_for(
        &player,
        |player| player.state().sleeping.is_some(),
        "the sleep timer to publish itself",
    );

    let asleep = player.state().sleeping.expect("a timer that is set");

    assert_eq!(asleep.until, Until::After(A_LONG_DOZE));

    let left = asleep.left.expect("a timer counting down says how long");

    assert!(left <= A_LONG_DOZE && left > Duration::ZERO, "{left:?}");

    thread::sleep(A_SHORT_DOZE * 4);

    let later = player
        .state()
        .sleeping
        .and_then(|asleep| asleep.left)
        .expect("a timer that is still set");

    assert!(later < left, "the countdown stood still at {later:?}");
    Ok(())
}

#[test]
fn a_sleep_timer_firing_against_a_stopped_transport_says_nothing() -> Result<()> {
    let (player, _graph) = player(vec![sink(&[SampleRate::HZ_44100], &[SampleFormat::S16])])?;

    player
        .request(Command::SleepUntil(Some(Until::After(A_SHORT_DOZE))))?
        .wait_for(PATIENCE)?;
    wait_for(
        &player,
        |player| player.state().sleeping.is_none(),
        "the sleep timer to clear itself",
    );

    assert_eq!(player.state().playback, PlaybackState::Idle);
    assert_eq!(faulted(&player), Vec::<String>::new());
    Ok(())
}

const LOOKED_AT: usize = 64;

fn heard_now(player: &Player) -> (Vec<(f32, f32)>, Caught) {
    let Tapped::Samples(tap) = player.tap() else {
        panic!("a PCM output published no tap; {}", transport(player));
    };
    let mut left = vec![f32::NAN; LOOKED_AT];
    let mut right = vec![f32::NAN; LOOKED_AT];

    let caught = tap.around(Instant::now(), &mut left, &mut right);
    (left.into_iter().zip(right).collect(), caught)
}

fn levels_of(bytes: &[u8]) -> Vec<(f32, f32)> {
    words(bytes)
        .as_chunks::<2>()
        .0
        .iter()
        .map(|[left, right]| (f32::from(*left) / 32_768.0, f32::from(*right) / 32_768.0))
        .collect()
}

fn around_the_played(played: usize) -> Range<usize> {
    let stride = frame_bytes(SampleFormat::S16);
    (played - LOOKED_AT / 2) * stride..(played + LOOKED_AT / 2) * stride
}

#[test]
fn what_the_tap_says_is_heard_is_what_the_graph_is_playing_at_that_moment() -> Result<()> {
    let tree = Tree::new();
    let source = pcm(16, FRAMES);

    let path = tree.write("track.wav", &source.file);
    let stride = frame_bytes(SampleFormat::S16);

    let (player, graph) = player(vec![sink(&[SampleRate::HZ_44100], &[SampleFormat::S16])])?;

    player.listen_in(true);
    player.send(Command::Load {
        items: vec![track(&path, 1)],
        start_at: 0,
        autoplay: true,
    })?;
    play_until(
        &player,
        &graph,
        BLOCK_FRAMES * stride,
        |_, graph| graph.played.len() >= 8 * BLOCK_FRAMES * stride,
        "the first blocks to play",
    );
    stand_still(&player);

    let played = graph.lock().played.len() / stride;
    let (heard, caught) = heard_now(&player);

    assert_eq!(
        caught,
        Caught {
            tapped: LOOKED_AT,
            heard: played as u64,
        }
    );
    assert_eq!(heard, levels_of(&source.stream[around_the_played(played)]));
    Ok(())
}

#[test]
fn the_tap_reads_what_the_chain_hands_the_graph_rather_than_what_the_file_holds() -> Result<()> {
    let tree = Tree::new();
    let source = pcm(16, FRAMES);

    let path = tree.write("track.wav", &source.file);
    let stride = frame_bytes(SampleFormat::S16);
    let block = BLOCK_FRAMES * stride;

    let (player, graph) = settled_over(
        vec![sink(&[SampleRate::HZ_44100], &[SampleFormat::S16])],
        Arc::new(Sources::local()),
        EngineConfig {
            volume: Volume::new(0.5).expect("half is a volume"),
            ..config()
        },
    )?;

    player.listen_in(true);
    player.send(Command::Load {
        items: vec![track(&path, 1)],
        start_at: 0,
        autoplay: true,
    })?;
    play_until(
        &player,
        &graph,
        block,
        |_, graph| graph.played.len() >= 8 * block,
        "the first blocks to play",
    );
    stand_still(&player);

    assert_eq!(
        player.state().output.map(|output| output.mode),
        Some(OutputMode::Converted)
    );

    let played = graph.lock().played.len() / stride;
    let (heard, _) = heard_now(&player);

    player.request(Command::Play)?.wait_for(PATIENCE)?;

    let reached = around_the_played(played).end;

    play_until(
        &player,
        &graph,
        block,
        |_, graph| graph.played.len() >= reached,
        "the frames the tap was read around to reach the graph",
    );

    let handed = levels_of(&graph.lock().played[around_the_played(played)]);
    let written = levels_of(&source.stream[around_the_played(played)]);

    assert_eq!(
        heard, handed,
        "the tap and the graph disagree about the chain's output"
    );
    assert_ne!(
        heard, written,
        "the tap read the file rather than the chain"
    );
    Ok(())
}

#[test]
fn nothing_is_tapped_while_nobody_listens_in() -> Result<()> {
    let tree = Tree::new();
    let source = pcm(16, FRAMES);

    let path = tree.write("track.wav", &source.file);
    let stride = frame_bytes(SampleFormat::S16);

    let (player, graph) = player(vec![sink(&[SampleRate::HZ_44100], &[SampleFormat::S16])])?;

    player.send(Command::Load {
        items: vec![track(&path, 1)],
        start_at: 0,
        autoplay: true,
    })?;
    play_until(
        &player,
        &graph,
        BLOCK_FRAMES * stride,
        |_, graph| graph.played.len() >= 4 * BLOCK_FRAMES * stride,
        "the first blocks to play",
    );
    stand_still(&player);

    let (heard, caught) = heard_now(&player);

    assert_eq!(caught.tapped, 0);
    assert!(heard.iter().all(|levels| *levels == (0.0, 0.0)));
    Ok(())
}

#[test]
fn a_dop_stream_publishes_markers_rather_than_a_tap() -> Result<()> {
    let named = SourceId::new("held").expect("a lowercase name");
    let sources = Sources::local().and(Arc::new(InMemory {
        source: named.clone(),
        key: "tone.dsf".to_owned(),
        bytes: dsf_tone(),
    }));
    let location = MediaLocation::new(named, "tone.dsf");

    let (player, _graph) = settled_over(
        vec![sink(&[SampleRate::HZ_176400], &[SampleFormat::S24])],
        Arc::new(sources),
        EngineConfig {
            dop: true,
            ..config()
        },
    )?;

    assert!(matches!(player.tap(), Tapped::Nothing));

    player.listen_in(true);
    player.send(Command::Load {
        items: vec![QueueItem::whole(
            TrackId::new(1).expect("a non-zero track id"),
            location,
        )],
        start_at: 0,
        autoplay: true,
    })?;

    wait_for(
        &player,
        |player| matches!(player.tap(), Tapped::Markers),
        "the DoP output to say it carries markers",
    );
    Ok(())
}

fn events_of(player: &Player) -> (Vec<u64>, Vec<u64>) {
    let mut started = Vec::new();
    let mut failed = Vec::new();

    for event in player.events().try_iter() {
        match event {
            Event::TrackStarted(id) => started.push(id.get()),
            Event::Failed { track, .. } => failed.push(track.get()),
            _ => {}
        }
    }
    (started, failed)
}

#[test]
fn a_row_whose_file_has_gone_is_passed_over_for_the_next_one_that_opens() -> Result<()> {
    let tree = Tree::new();
    let short = pcm(16, 2_000);
    let good = pcm(16, 2_000);

    let first = tree.write("short.wav", &short.file);
    let missing = tree.root.join("missing.wav");
    let last = tree.write("good.wav", &good.file);

    let (player, graph) = player(vec![sink(&[SampleRate::HZ_44100], &[SampleFormat::S16])])?;

    player.send(Command::Load {
        items: vec![track(&first, 1), track(&missing, 2), track(&last, 3)],
        start_at: 0,
        autoplay: true,
    })?;

    play_until(
        &player,
        &graph,
        BLOCK_FRAMES * frame_bytes(SampleFormat::S16),
        |player, _| player.state().playback == PlaybackState::Stopped,
        "the queue to play past the row that will not open",
    );

    let (started, failed) = events_of(&player);

    assert_eq!(
        started,
        [1, 3],
        "the row after the missing one never opened"
    );
    assert_eq!(
        failed,
        [2],
        "the missing row was not reported by its own id"
    );
    Ok(())
}

#[test]
fn next_and_play_on_a_row_that_will_not_open_move_on_to_one_that_does() -> Result<()> {
    let tree = Tree::new();
    let source = pcm(16, FRAMES);
    let missing = tree.root.join("missing.wav");

    let second = tree.write("second.wav", &source.file);
    let third = tree.write("third.wav", &source.file);

    let (player, _graph) = player(vec![sink(&[SampleRate::HZ_44100], &[SampleFormat::S16])])?;

    player
        .request(Command::Load {
            items: vec![track(&missing, 1), track(&second, 2), track(&third, 3)],
            start_at: 0,
            autoplay: false,
        })?
        .wait_for(PATIENCE)?;
    player.request(Command::Play)?.wait_for(PATIENCE)?;
    wait_for(
        &player,
        |player| playing(player) && plays(player, 2),
        "play on a row that will not open to move on to the next",
    );

    player.request(Command::JumpTo(0))?.wait_for(PATIENCE)?;
    wait_for(
        &player,
        |player| playing(player) && plays(player, 2),
        "a jump onto a row that will not open to move on to the next",
    );

    player
        .request(Command::Load {
            items: vec![track(&missing, 1), track(&second, 2), track(&third, 3)],
            start_at: 0,
            autoplay: false,
        })?
        .wait_for(PATIENCE)?;
    player.request(Command::Next)?.wait_for(PATIENCE)?;
    wait_for(
        &player,
        |player| plays(player, 2),
        "next on a row that never opened to reach the following one",
    );
    Ok(())
}

#[test]
fn a_play_after_a_sink_appears_binds_the_track_an_autoplay_found_no_sink_for() -> Result<()> {
    let tree = Tree::new();
    let source = pcm(16, FRAMES);

    let path = tree.write("track.wav", &source.file);

    let (player, graph) = player(Vec::new())?;
    let loaded = player
        .request(Command::Load {
            items: vec![track(&path, 1)],
            start_at: 0,
            autoplay: true,
        })?
        .wait_for(PATIENCE);

    assert!(
        loaded.is_err(),
        "a load with no sink to play through answered Ok"
    );

    announce(&graph, sink(&[SampleRate::HZ_44100], &[SampleFormat::S16]));
    wait_for(
        &player,
        |player| player.sinks().len() == 1,
        "the device that appeared to reach the picker",
    );

    player.request(Command::Pause)?.wait_for(PATIENCE)?;
    player.request(Command::Play)?.wait_for(PATIENCE)?;
    wait_for(
        &player,
        playing,
        "play to bind the track once a sink was there",
    );

    assert_eq!(graph.lock().opens, 1);
    Ok(())
}

#[test]
fn a_resumption_past_the_end_of_a_file_since_cut_shorter_opens_at_its_start() -> Result<()> {
    let tree = Tree::new();
    let source = pcm(16, FRAMES);

    let path = tree.write("track.wav", &source.file);

    let (player, graph) = player(vec![sink(&[SampleRate::HZ_44100], &[SampleFormat::S16])])?;

    player
        .request(Command::Resume(Resumption {
            rows: vec![kept(&path)],
            order: vec![0],
            row: 0,
            at: Frames(FRAMES as u64 * 4),
            shuffle: false,
            repeat: None,
            next: None,
        }))?
        .wait_for(PATIENCE)?;
    wait_for(&player, paused, "the resumed row to open paused");

    assert_eq!(
        player.state().current.map(|track| track.position),
        Some(Frames::ZERO)
    );

    player.request(Command::Play)?.wait_for(PATIENCE)?;
    play_until(
        &player,
        &graph,
        BLOCK_FRAMES * frame_bytes(SampleFormat::S16),
        |_, graph| graph.played.len() >= source.stream.len(),
        "the whole of the shortened file to reach the graph",
    );
    Ok(())
}

#[test]
fn a_block_the_resampler_writes_wider_than_the_buffer_still_primes_the_stream() -> Result<()> {
    const RATE_AT: Range<usize> = 24..28;
    const BYTES_A_SECOND_AT: Range<usize> = 28..32;
    const LOW_RATE: u32 = 8_000;

    let tree = Tree::new();
    let mut file = pcm(16, 8_000).file;

    file[RATE_AT].copy_from_slice(&LOW_RATE.to_le_bytes());
    file[BYTES_A_SECOND_AT].copy_from_slice(&(LOW_RATE * 4).to_le_bytes());

    let path = tree.write("telephone.wav", &file);

    let (player, graph) = player(vec![sink(&[SampleRate::HZ_192000], &[SampleFormat::S32])])?;

    player.send(Command::Load {
        items: vec![track(&path, 1)],
        start_at: 0,
        autoplay: true,
    })?;
    play_until(
        &player,
        &graph,
        BLOCK_FRAMES * frame_bytes(SampleFormat::S32),
        |player, _| playing(player),
        "an 8 kHz file upsampled onto a 192 kHz sink to prime and play",
    );
    Ok(())
}

struct Measured(f32);

impl Hinting for Measured {
    fn hints(&self, _: &MediaLocation, _: Option<FrameSpan>) -> TrackHints {
        TrackHints {
            true_peak: Gain::new(self.0).ok(),
            ..TrackHints::default()
        }
    }
}

struct Loud(f32);

impl Hinting for Loud {
    fn hints(&self, _: &MediaLocation, _: Option<FrameSpan>) -> TrackHints {
        TrackHints {
            measured: MeasuredGain {
                track: Decibels::new(self.0).ok(),
                album: None,
            },
            ..TrackHints::default()
        }
    }
}

#[test]
fn a_track_with_no_replay_gain_tags_is_levelled_by_what_the_catalog_measured() -> Result<()> {
    let tree = Tree::new();
    let source = pcm(16, 4 * FRAMES);

    let path = tree.write("untagged.wav", &source.file);
    let rate = SampleRate::HZ_44100;
    let block = BLOCK_FRAMES * frame_bytes(SampleFormat::S16);
    let sample = usize::from(SampleFormat::S16.bytes_per_sample().get());
    let measured = Arc::new(Sources::local().hinted_by(Arc::new(Loud(-6.0206))));

    for (replay_gain, wanted_level) in [(ReplayGainMode::Track, 0.5), (ReplayGainMode::Off, 1.0)] {
        let (player, graph) = settled_over(
            vec![sink(&[rate], &[SampleFormat::S16])],
            Arc::clone(&measured),
            EngineConfig {
                replay_gain,
                ..ring_deep()
            },
        )?;

        player.send(Command::Load {
            items: vec![track(&path, 1)],
            start_at: 0,
            autoplay: true,
        })?;
        play_until(
            &player,
            &graph,
            block,
            |_, graph| graph.played.len() >= 16 * block,
            "the first blocks to play",
        );

        let graph = graph.lock();
        let level = mean_level(
            &words(&graph.played),
            &words(&source.stream),
            4 * block / sample..12 * block / sample,
        );

        assert!(
            (level - wanted_level).abs() < 0.01,
            "under {replay_gain:?} the untagged track played at {level}"
        );
    }
    Ok(())
}

#[test]
fn a_track_the_catalog_measured_past_full_scale_is_turned_down_under_it() -> Result<()> {
    let tree = Tree::new();
    let source = pcm(16, 4 * FRAMES);

    let path = tree.write("track.wav", &source.file);
    let rate = SampleRate::HZ_44100;
    let block = BLOCK_FRAMES * frame_bytes(SampleFormat::S16);
    let sample = usize::from(SampleFormat::S16.bytes_per_sample().get());
    let measured = Arc::new(Sources::local().hinted_by(Arc::new(Measured(2.0))));

    for (heeded, wanted_mode, wanted_level) in [
        (true, OutputMode::Converted, 0.5),
        (false, OutputMode::BitPerfect, 1.0),
    ] {
        let (player, graph) = settled_over(
            vec![sink(&[rate], &[SampleFormat::S16])],
            Arc::clone(&measured),
            EngineConfig {
                true_peak: heeded,
                ..ring_deep()
            },
        )?;

        player.send(Command::Load {
            items: vec![track(&path, 1)],
            start_at: 0,
            autoplay: true,
        })?;

        let mut mode = None;

        play_until(
            &player,
            &graph,
            block,
            |player, graph| {
                mode = player.state().output.map(|output| output.mode);
                graph.played.len() >= 16 * block
            },
            "the first blocks to play",
        );

        assert_eq!(mode, Some(wanted_mode), "heeding the true peak: {heeded}");

        let graph = graph.lock();
        let level = mean_level(
            &words(&graph.played),
            &words(&source.stream),
            4 * block / sample..12 * block / sample,
        );

        assert!(
            (level - wanted_level).abs() < 0.01,
            "heeding the true peak: {heeded}, the track played at {level}"
        );
    }
    Ok(())
}

fn floating_wave(amplitude: f32, frames: usize) -> Vec<u8> {
    const IEEE_FLOAT: u16 = 3;
    const FLOAT_BITS: u16 = 32;

    let block_align = CHANNELS * FLOAT_BITS / 8;
    let mut fmt = Vec::new();

    fmt.extend_from_slice(&IEEE_FLOAT.to_le_bytes());
    fmt.extend_from_slice(&CHANNELS.to_le_bytes());
    fmt.extend_from_slice(&RATE.to_le_bytes());
    fmt.extend_from_slice(&(RATE * u32::from(block_align)).to_le_bytes());
    fmt.extend_from_slice(&block_align.to_le_bytes());
    fmt.extend_from_slice(&FLOAT_BITS.to_le_bytes());

    let data: Vec<u8> = (0..frames)
        .flat_map(|frame| {
            let phase = frame as f32 * 1_000.0 / RATE as f32 * std::f32::consts::TAU;
            let sample = amplitude * phase.sin();
            [sample, sample]
        })
        .flat_map(f32::to_le_bytes)
        .collect();

    let mut body = b"WAVE".to_vec();

    chunk(&mut body, b"fmt ", &fmt);
    chunk(&mut body, b"data", &data);

    let mut file = b"RIFF".to_vec();

    file.extend_from_slice(&(body.len() as u32).to_le_bytes());
    file.extend_from_slice(&body);
    file
}

fn loudest_float(bytes: &[u8]) -> f32 {
    bytes
        .as_chunks::<4>()
        .0
        .iter()
        .map(|word| f32::from_le_bytes(*word).abs())
        .fold(0.0, f32::max)
}

#[test]
fn a_float_track_over_full_scale_nobody_studied_is_measured_and_turned_down_under_it() -> Result<()>
{
    let tree = Tree::new();
    let path = tree.write("hot.wav", &floating_wave(2.0, 10 * RATE as usize));
    let rate = SampleRate::HZ_44100;
    let block = BLOCK_FRAMES * frame_bytes(SampleFormat::F32);

    let (player, graph) = settled_over(
        vec![sink(&[rate], &[SampleFormat::F32])],
        Arc::new(Sources::local()),
        ring_deep(),
    )?;

    player.send(Command::Load {
        items: vec![track(&path, 1)],
        start_at: 0,
        autoplay: true,
    })?;

    let mut first_mode = None;

    play_until(
        &player,
        &graph,
        block,
        |player, graph| {
            let mode = player.state().output.map(|output| output.mode);

            if first_mode.is_none() {
                first_mode = mode;
            }
            mode == Some(OutputMode::Converted) && !graph.played.is_empty()
        },
        "the measured peak to turn the stream down",
    );

    assert_eq!(
        first_mode,
        Some(OutputMode::BitPerfect),
        "the unstudied track did not open bit-perfect"
    );

    let heard_before = graph.lock().played.len();

    play_until(
        &player,
        &graph,
        block,
        |_, graph| graph.played.len() >= heard_before + 64 * block,
        "the turned-down stream to play on",
    );

    let graph = graph.lock();
    let settled = graph.played.len() - 16 * block..graph.played.len();

    let loudest = loudest_float(&graph.played[settled]);

    assert!(
        loudest <= 1.0,
        "a sample of {loudest} reached the device after the peak was measured"
    );
    Ok(())
}

#[derive(Default)]
struct KeepsWhatWasMeasured {
    kept: Mutex<Vec<Gain>>,
}

impl Hinting for KeepsWhatWasMeasured {
    fn hints(&self, _: &MediaLocation, _: Option<FrameSpan>) -> TrackHints {
        TrackHints {
            true_peak: self.kept.lock().last().copied(),
            ..TrackHints::default()
        }
    }

    fn measured(&self, _: &MediaLocation, _: Option<FrameSpan>, peak: Gain) {
        self.kept.lock().push(peak);
    }
}

fn first_mode_until_turned_down(player: &Player, graph: &Arc<Mutex<Graph>>) -> Option<OutputMode> {
    let block = BLOCK_FRAMES * frame_bytes(SampleFormat::F32);
    let mut first_mode = None;

    play_until(
        player,
        graph,
        block,
        |player, graph| {
            let mode = player.state().output.map(|output| output.mode);

            if first_mode.is_none() {
                first_mode = mode;
            }
            mode == Some(OutputMode::Converted) && !graph.played.is_empty()
        },
        "the peak to turn the stream down",
    );
    first_mode
}

#[test]
fn a_peak_measured_once_is_kept_and_the_next_play_opens_turned_down_without_measuring_again()
-> Result<()> {
    let tree = Tree::new();
    let path = tree.write("hot.wav", &floating_wave(2.0, 10 * RATE as usize));
    let rate = SampleRate::HZ_44100;
    let keeps = Arc::new(KeepsWhatWasMeasured::default());
    let sources = Arc::new(Sources::local().hinted_by(Arc::clone(&keeps) as Arc<dyn Hinting>));

    let mut modes = Vec::new();

    for _ in 0..2 {
        let (player, graph) = settled_over(
            vec![sink(&[rate], &[SampleFormat::F32])],
            Arc::clone(&sources),
            ring_deep(),
        )?;

        player.send(Command::Load {
            items: vec![track(&path, 1)],
            start_at: 0,
            autoplay: true,
        })?;
        modes.push(first_mode_until_turned_down(&player, &graph));
    }

    let kept = keeps.kept.lock();

    assert_eq!(
        modes,
        vec![Some(OutputMode::BitPerfect), Some(OutputMode::Converted)],
        "the second play did not open on the peak kept from the first"
    );
    assert_eq!(kept.len(), 1, "the track was measured again: {kept:?}");
    assert!(kept[0].get() > 1.9, "the peak kept was {}", kept[0].get());
    Ok(())
}

struct KeptHere(InMemory);

impl MediaProvider for KeptHere {
    fn source(&self) -> &SourceId {
        self.0.source()
    }

    fn open(&self, location: &MediaLocation) -> CodecResult<Media> {
        self.0.open(location)
    }

    fn kept_on_this_device(&self) -> bool {
        true
    }
}

#[test]
fn a_document_kept_on_this_device_is_measured_though_it_names_no_path() -> Result<()> {
    let named = SourceId::new("content").expect("a lowercase name");
    let keeps = Arc::new(KeepsWhatWasMeasured::default());

    let sources = Arc::new(
        Sources::local()
            .and(Arc::new(KeptHere(InMemory {
                source: named.clone(),
                key: "hot.wav".to_owned(),
                bytes: floating_wave(2.0, 10 * RATE as usize),
            })))
            .hinted_by(Arc::clone(&keeps) as Arc<dyn Hinting>),
    );
    let rate = SampleRate::HZ_44100;

    let (player, graph) = settled_over(
        vec![sink(&[rate], &[SampleFormat::F32])],
        sources,
        ring_deep(),
    )?;

    player.send(Command::Load {
        items: vec![QueueItem {
            id: TrackId::new(1).expect("a non-zero track id"),
            location: MediaLocation::new(named, "hot.wav"),
            span: None,
        }],
        start_at: 0,
        autoplay: true,
    })?;

    let mode = first_mode_until_turned_down(&player, &graph);
    let kept = keeps.kept.lock();

    assert_eq!(mode, Some(OutputMode::BitPerfect));
    assert_eq!(kept.len(), 1, "the document was not measured: {kept:?}");
    Ok(())
}

fn deepened_while_unwatched() -> EngineConfig {
    EngineConfig {
        buffer: Duration::from_millis(500),
        unwatched_buffer: Duration::from_millis(2_500),
        ..config()
    }
}

#[test]
fn a_deepened_ring_stays_fed_as_watching_stops_and_starts_and_is_filled_a_second_apart()
-> Result<()> {
    assert_eq!(
        fewest_underruns(underruns_of_a_deepened_ring_as_watching_stops_and_starts)?,
        0,
        "a deepened ring ran dry as watching stopped and started"
    );
    Ok(())
}

fn underruns_of_a_deepened_ring_as_watching_stops_and_starts() -> Result<u64> {
    const PLAYED_FOR: Duration = Duration::from_secs(7);
    const LAGS_AT_MOST: Duration = Duration::from_millis(700);

    Watched::Loosely.set();

    let tree = Tree::new();
    let path = tree.write("long.wav", &floating_wave(0.5, 12 * RATE as usize));
    let rate = SampleRate::HZ_44100;
    let block = BLOCK_FRAMES * frame_bytes(SampleFormat::F32);
    let bytes = |duration| frames_in(duration, rate) * frame_bytes(SampleFormat::F32);

    let (player, graph) = settled_over(
        vec![sink(&[rate], &[SampleFormat::F32])],
        Arc::new(Sources::local()),
        deepened_while_unwatched(),
    )?;

    player.send(Command::Load {
        items: vec![track(&path, 1)],
        start_at: 0,
        autoplay: true,
    })?;

    let mut stalest = Duration::ZERO;

    play_paced_until(
        &player,
        &graph,
        block,
        1,
        |player, graph| {
            let played = graph.played.len();

            if played > bytes(Duration::from_secs(5)) {
                Sight::InSight.set();
            } else if played > bytes(Duration::from_secs(1)) {
                Sight::Away.set();
            }

            if let Some(published) = player.state().current {
                let heard = Frames((played / frame_bytes(SampleFormat::F32)) as u64);

                stalest = stalest.max(heard.saturating_sub(published.position).to_duration(rate));
            }

            played >= bytes(PLAYED_FOR)
        },
        "seven seconds to play at real time",
    );

    assert!(
        stalest > LAGS_AT_MOST,
        "the engine woke every {stalest:?} though its ring was deep"
    );
    Ok(underruns(&player))
}

#[test]
fn a_seek_in_sight_is_heard_though_the_ring_could_be_deepened() -> Result<()> {
    const HEARD_WITHIN: Duration = Duration::from_secs(5);

    let tree = Tree::new();
    let mut wave = floating_wave(0.1, 10 * RATE as usize);
    let loud = floating_wave(0.8, 10 * RATE as usize);
    let half = wave.len() / 2;

    wave[half..].copy_from_slice(&loud[half..]);

    let path = tree.write("rises.wav", &wave);
    let rate = SampleRate::HZ_44100;
    let block = BLOCK_FRAMES * frame_bytes(SampleFormat::F32);

    let (player, graph) = settled_over(
        vec![sink(&[rate], &[SampleFormat::F32])],
        Arc::new(Sources::local()),
        deepened_while_unwatched(),
    )?;

    player.send(Command::Load {
        items: vec![track(&path, 1)],
        start_at: 0,
        autoplay: true,
    })?;
    play_paced_until(
        &player,
        &graph,
        block,
        A_DEVICE_PULLS_AT_REAL_TIME,
        |_, graph| graph.played.len() >= 20 * block,
        "the song to be heard",
    );

    let before = graph.lock().played.len();

    player.send(Command::Seek(Frames(8 * u64::from(RATE))))?;
    play_paced_within(
        &player,
        &graph,
        block,
        A_DEVICE_PULLS_AT_REAL_TIME,
        HEARD_WITHIN,
        |_, graph| loudest_float(&graph.played[before..]) > 0.5,
        "the place sought to be heard",
    );
    Ok(())
}

#[test]
fn a_skip_out_of_a_deepened_ring_is_heard_as_soon_as_out_of_a_shallow_one() -> Result<()> {
    const HEARD_WITHIN: Duration = Duration::from_millis(400);

    Watched::Loosely.set();
    Sight::Away.set();

    let tree = Tree::new();
    let quiet = tree.write("quiet.wav", &floating_wave(0.1, 20 * RATE as usize));
    let loud = tree.write("loud.wav", &floating_wave(0.8, 20 * RATE as usize));
    let rate = SampleRate::HZ_44100;
    let block = BLOCK_FRAMES * frame_bytes(SampleFormat::F32);
    let playing_for = frames_in(Duration::from_secs(4), rate) * frame_bytes(SampleFormat::F32);

    let (player, graph) = settled_over(
        vec![sink(&[rate], &[SampleFormat::F32])],
        Arc::new(Sources::local()),
        deepened_while_unwatched(),
    )?;

    player.send(Command::Load {
        items: vec![track(&quiet, 1), track(&loud, 2)],
        start_at: 0,
        autoplay: true,
    })?;
    play_paced_until(
        &player,
        &graph,
        block,
        1,
        |_, graph| graph.played.len() >= playing_for,
        "the first song to fill its ring",
    );

    let skipped = Instant::now();
    let before = graph.lock().played.len();

    player.send(Command::Next)?;
    play_paced_until(
        &player,
        &graph,
        block,
        1,
        |_, graph| loudest_float(&graph.played[before..]) > 0.5,
        "the next song to be heard",
    );

    assert!(
        skipped.elapsed() < HEARD_WITHIN,
        "the skip took {:?}",
        skipped.elapsed()
    );
    Ok(())
}

#[test]
fn a_player_watched_loosely_keeps_a_deep_ring_fed_at_real_time_without_running_dry() -> Result<()> {
    assert_eq!(
        fewest_underruns(underruns_of_a_deep_ring_watched_loosely)?,
        0,
        "a deep ring ran dry while the player was watched loosely"
    );
    Ok(())
}

fn fewest_underruns(mut played: impl FnMut() -> Result<u64>) -> Result<u64> {
    let mut fewest = u64::MAX;

    for _ in 0..PLAYED_AGAIN_WHILE_THE_RING_RUNS_DRY {
        fewest = fewest.min(played()?);

        if fewest == 0 {
            break;
        }
    }
    Ok(fewest)
}

fn underruns_of_a_deep_ring_watched_loosely() -> Result<u64> {
    const PLAYED_FOR: Duration = Duration::from_secs(3);

    Watched::Loosely.set();

    let tree = Tree::new();
    let path = tree.write("long.wav", &floating_wave(0.5, 5 * RATE as usize));
    let rate = SampleRate::HZ_44100;
    let block = BLOCK_FRAMES * frame_bytes(SampleFormat::F32);
    let wanted = frames_in(PLAYED_FOR, rate) * frame_bytes(SampleFormat::F32);

    let (player, graph) = settled_over(
        vec![sink(&[rate], &[SampleFormat::F32])],
        Arc::new(Sources::local()),
        EngineConfig {
            buffer: Duration::from_millis(500),
            ..config()
        },
    )?;

    player.send(Command::Load {
        items: vec![track(&path, 1)],
        start_at: 0,
        autoplay: true,
    })?;

    play_paced_until(
        &player,
        &graph,
        block,
        1,
        |_, graph| graph.played.len() >= wanted,
        "three seconds to play at real time",
    );

    assert!(
        loudest_float(&graph.lock().played[block..]) > 0.4,
        "the loosely watched player played silence"
    );
    Ok(underruns(&player))
}

#[test]
fn a_track_played_in_place_from_a_service_is_opened_once_and_its_peak_left_to_the_guard()
-> Result<()> {
    let named = SourceId::new("once").expect("a lowercase name");
    let once = Arc::new(ServesOnce {
        source: named.clone(),
        key: "hot.wav".to_owned(),
        bytes: floating_wave(2.0, 10 * RATE as usize),
        served: AtomicU64::new(0),
    });
    let served = Arc::clone(&once);
    let sources = Sources::local().and(once);
    let rate = SampleRate::HZ_44100;
    let block = BLOCK_FRAMES * frame_bytes(SampleFormat::F32);

    let (player, graph) = settled_over(
        vec![sink(&[rate], &[SampleFormat::F32])],
        Arc::new(sources),
        ring_deep(),
    )?;

    player.send(Command::Load {
        items: vec![QueueItem {
            id: TrackId::new(1).expect("a non-zero track id"),
            location: MediaLocation::new(named, "hot.wav"),
            span: None,
        }],
        start_at: 0,
        autoplay: true,
    })?;

    let mut asked_since = None;

    play_until(
        &player,
        &graph,
        block,
        |_, graph| {
            let opened = served.served.load(Ordering::Relaxed);
            let played = graph.played.len();

            let since = *asked_since.get_or_insert((opened, played));

            if opened != since.0 {
                asked_since = Some((opened, played));
                return false;
            }
            played >= since.1 + 32 * block
        },
        "the track to play on",
    );

    let opened = served.served.load(Ordering::Relaxed);

    for command in [
        Command::SetTruePeak(false),
        Command::SetTruePeak(true),
        Command::SetReplayGain(ReplayGainMode::Track),
        Command::SetReplayGain(ReplayGainMode::Off),
    ] {
        player.send(command)?;

        let heard_before = graph.lock().played.len();

        play_until(
            &player,
            &graph,
            block,
            |_, graph| graph.played.len() >= heard_before + 16 * block,
            "the stream to play on",
        );
    }

    assert_eq!(
        opened, 1,
        "a track played in place was opened again to measure its peak"
    );
    assert_eq!(
        served.served.load(Ordering::Relaxed),
        1,
        "a setting changed on a track played in place opened it again to measure its peak"
    );
    Ok(())
}

fn turning_its_own_volume(at: f32) -> SinkInfo {
    SinkInfo {
        port: Some(SinkPort {
            description: "Headphones".to_owned(),
            plugged: Plugged::Yes,
            hardware_volume: HardwareVolume::Yes,
            volume: Gain::new(at).ok(),
            muted: false,
        }),
        ..sink(&[SampleRate::HZ_44100], &[SampleFormat::S16])
    }
}

fn handing_the_volume_over(handed: bool) -> EngineConfig {
    EngineConfig {
        device_volume: handed,
        ..config()
    }
}

fn answered(player: &Player, command: Command) -> Result<()> {
    player
        .request(command)
        .and_then(|outcome| outcome.wait_for(PATIENCE))
}

fn heard_near(player: &Player, volume: f32) -> bool {
    (player.state().volume.get() - volume).abs() < 1e-4
}

#[test]
fn a_device_that_turns_its_own_volume_is_turned_and_the_stream_stays_bit_perfect() -> Result<()> {
    let tree = Tree::new();
    let source = pcm(16, FRAMES);

    let path = tree.write("track.wav", &source.file);
    let half = Volume::new(0.5).expect("in range");

    let (backend, graph) = FakeSink::new(vec![turning_its_own_volume(half.to_gain().get())]);
    let player = Player::with_backend(handing_the_volume_over(true), move |_| {
        Ok(Box::new(backend))
    })?;

    player.send(Command::Load {
        items: vec![track(&path, 1)],
        start_at: 0,
        autoplay: true,
    })?;
    wait_for(&player, playing, "the stream to open");
    wait_for(
        &player,
        |player| heard_near(player, 0.5),
        "the slider to take the level the device was already at",
    );

    assert!(
        graph.lock().turned.is_empty(),
        "the device was turned before the listener moved anything"
    );

    let louder = Volume::new(0.8).expect("in range");

    answered(&player, Command::SetVolume(louder))?;

    assert_eq!(
        graph.lock().turned.last(),
        Some(&(SinkId::new(1), louder.to_gain()))
    );

    let wanted = source.stream.len();

    play_until(
        &player,
        &graph,
        BLOCK_FRAMES * usize::from(CHANNELS) * 2,
        |_, graph| graph.played.len() >= wanted,
        "the whole track to reach the graph",
    );

    let status = player.state().output.expect("an output status");

    assert_eq!(status.mode, OutputMode::BitPerfect);
    assert_eq!(
        graph.lock().played,
        source.stream,
        "a volume the device turns reached the samples"
    );
    Ok(())
}

#[test]
fn a_device_turned_from_elsewhere_moves_the_slider_and_its_own_echo_does_not() -> Result<()> {
    let (player, graph) = {
        let tree = Tree::new();
        let source = pcm(16, FRAMES);

        let path = tree.write("track.wav", &source.file);
        let (backend, graph) = FakeSink::new(vec![turning_its_own_volume(1.0)]);
        let player = Player::with_backend(handing_the_volume_over(true), move |_| {
            Ok(Box::new(backend))
        })?;

        player.send(Command::Load {
            items: vec![track(&path, 1)],
            start_at: 0,
            autoplay: true,
        })?;
        wait_for(&player, playing, "the stream to open");
        (player, graph)
    };

    let first = Volume::new(0.3).expect("in range");
    let second = Volume::new(0.6).expect("in range");

    answered(&player, Command::SetVolume(first))?;
    answered(&player, Command::SetVolume(second))?;
    change_the_graph(&graph, SinkChange::Turned(SinkId::new(1)), |sinks| {
        sinks[0] = turning_its_own_volume(first.to_gain().get());
    });

    let enumerated = graph.lock().enumerations;

    wait_for(
        &player,
        |_| graph.lock().enumerations > enumerated,
        "the engine to read the device again",
    );
    thread::sleep(A_SHORT_DOZE);

    assert!(
        heard_near(&player, 0.6),
        "an echo of the engine's own earlier turn moved the slider back"
    );

    change_the_graph(&graph, SinkChange::Turned(SinkId::new(1)), |sinks| {
        sinks[0] = turning_its_own_volume(Volume::new(0.4).expect("in range").to_gain().get());
    });
    wait_for(
        &player,
        |player| heard_near(player, 0.4),
        "the slider to follow the device turned from the desktop",
    );
    Ok(())
}

#[test]
fn a_device_echoing_a_fast_drag_rounded_to_its_own_steps_leaves_the_slider_and_the_mute_alone()
-> Result<()> {
    let (player, graph) = {
        let tree = Tree::new();
        let source = pcm(16, FRAMES);

        let path = tree.write("track.wav", &source.file);
        let (backend, graph) = FakeSink::new(vec![turning_its_own_volume(1.0)]);
        let player = Player::with_backend(handing_the_volume_over(true), move |_| {
            Ok(Box::new(backend))
        })?;

        player.send(Command::Load {
            items: vec![track(&path, 1)],
            start_at: 0,
            autoplay: true,
        })?;
        wait_for(&player, playing, "the stream to open");
        (player, graph)
    };
    let dragged: Vec<Volume> = (0..32)
        .map(|step| Volume::new(0.2 + step as f32 * 0.015).expect("in range"))
        .collect();
    let rounded_to_a_step = |volume: Volume| {
        let sent = volume.to_gain().to_decibels().get();
        Decibels::new((sent / 1.5).round() * 1.5)
            .expect("a finite level")
            .to_gain()
            .get()
    };

    for volume in &dragged {
        answered(&player, Command::SetVolume(*volume))?;
    }

    answered(&player, Command::SetVolume(Volume::MUTE))?;
    change_the_graph(&graph, SinkChange::Turned(SinkId::new(1)), |sinks| {
        sinks[0] = turning_its_own_volume(rounded_to_a_step(dragged[0]));
    });

    let enumerated = graph.lock().enumerations;

    wait_for(
        &player,
        |_| graph.lock().enumerations > enumerated,
        "the engine to read the device again",
    );
    thread::sleep(A_SHORT_DOZE);

    assert_eq!(
        player.state().volume,
        Volume::MUTE,
        "the device's rounded echo of the drag's first turn cleared the mute"
    );

    answered(&player, Command::SetVolume(dragged[31]))?;
    change_the_graph(&graph, SinkChange::Turned(SinkId::new(1)), |sinks| {
        sinks[0] = turning_its_own_volume(rounded_to_a_step(dragged[31]));
    });

    let enumerated = graph.lock().enumerations;

    wait_for(
        &player,
        |_| graph.lock().enumerations > enumerated,
        "the engine to read the device again",
    );
    thread::sleep(A_SHORT_DOZE);

    assert!(
        heard_near(&player, dragged[31].get()),
        "the device's rounded echo snapped the slider to {}",
        player.state().volume.get()
    );
    Ok(())
}

#[test]
fn a_device_muted_from_elsewhere_keeps_the_slider_where_it_was() -> Result<()> {
    let tree = Tree::new();
    let source = pcm(16, FRAMES);

    let path = tree.write("track.wav", &source.file);
    let (backend, graph) = FakeSink::new(vec![turning_its_own_volume(1.0)]);
    let player = Player::with_backend(handing_the_volume_over(true), move |_| {
        Ok(Box::new(backend))
    })?;

    player.send(Command::Load {
        items: vec![track(&path, 1)],
        start_at: 0,
        autoplay: true,
    })?;
    wait_for(&player, playing, "the stream to open");

    let level = Volume::new(0.5).expect("in range");

    answered(&player, Command::SetVolume(level))?;

    let device_muted = |player: &Player| {
        player
            .state()
            .output
            .is_some_and(|output| output.device_muted)
    };
    let muted_at = |muted: bool| SinkInfo {
        port: turning_its_own_volume(level.to_gain().get())
            .port
            .map(|port| SinkPort { muted, ..port }),
        ..turning_its_own_volume(1.0)
    };

    change_the_graph(&graph, SinkChange::Turned(SinkId::new(1)), |sinks| {
        sinks[0] = muted_at(true);
    });
    wait_for(
        &player,
        device_muted,
        "the engine to read the device's mute",
    );

    assert!(
        heard_near(&player, 0.5),
        "a device muted from the desktop pulled the slider to nothing"
    );

    change_the_graph(&graph, SinkChange::Turned(SinkId::new(1)), |sinks| {
        sinks[0] = muted_at(false);
    });
    wait_for(
        &player,
        |player| !device_muted(player),
        "the engine to read the device unmuted",
    );

    assert!(heard_near(&player, 0.5));

    answered(&player, Command::SetDeviceMute(true))?;

    assert_eq!(graph.lock().muted, vec![(SinkId::new(1), true)]);
    Ok(())
}

#[test]
fn a_stream_turning_its_own_volume_leaves_the_devices_mute_alone() -> Result<()> {
    let tree = Tree::new();
    let source = pcm(16, FRAMES);

    let path = tree.write("track.wav", &source.file);
    let (backend, graph) = FakeSink::new(vec![turning_its_own_volume(1.0)]);
    let player = Player::with_backend(handing_the_volume_over(false), move |_| {
        Ok(Box::new(backend))
    })?;

    player.send(Command::Load {
        items: vec![track(&path, 1)],
        start_at: 0,
        autoplay: true,
    })?;
    wait_for(&player, playing, "the stream to open");

    answered(&player, Command::SetDeviceMute(true))?;

    let status = player.state().output.expect("an output status");

    assert!(!status.device_turned);
    assert!(graph.lock().muted.is_empty());
    Ok(())
}

#[test]
fn handing_the_volume_back_to_the_stream_puts_the_gain_stage_back() -> Result<()> {
    let tree = Tree::new();
    let source = pcm(16, RATE as usize * 10);

    let path = tree.write("track.wav", &source.file);

    let (backend, graph) = FakeSink::new(vec![turning_its_own_volume(0.125)]);
    let player = Player::with_backend(handing_the_volume_over(false), move |_| {
        Ok(Box::new(backend))
    })?;

    player.send(Command::Load {
        items: vec![track(&path, 1)],
        start_at: 0,
        autoplay: true,
    })?;
    wait_for(&player, playing, "the stream to open");
    answered(
        &player,
        Command::SetVolume(Volume::new(0.9).expect("in range")),
    )?;

    let mode = |player: &Player| player.state().output.map(|output| output.mode);
    let pulled = BLOCK_FRAMES * usize::from(CHANNELS) * 2;

    play_until(
        &player,
        &graph,
        pulled,
        |player, _| mode(player) == Some(OutputMode::Converted),
        "the stream's own volume to leave the bit-perfect path",
    );

    assert!(graph.lock().turned.is_empty());

    answered(&player, Command::SetDeviceVolume(true))?;
    play_until(
        &player,
        &graph,
        pulled,
        |player, _| mode(player) == Some(OutputMode::BitPerfect) && heard_near(player, 0.5),
        "the device to take the volume, at the level it was already at",
    );

    answered(&player, Command::SetDeviceVolume(false))?;
    play_until(
        &player,
        &graph,
        pulled,
        |player, _| mode(player) == Some(OutputMode::Converted),
        "the stream to take the volume back",
    );

    assert!(heard_near(&player, 0.5));
    Ok(())
}

const LINK_SECONDS: u32 = 1;
const F32_STEREO_FRAME: usize = 8;

#[derive(Clone, Copy)]
struct Link {
    rate: SampleRate,
    channels: u16,
    hertz: u32,
}

impl Link {
    const fn frames(self) -> usize {
        self.rate.hz() as usize * LINK_SECONDS as usize
    }
}

const MONO_AT_CD_RATE: Link = Link {
    rate: SampleRate::HZ_44100,
    channels: 1,
    hertz: 440,
};

const STEREO_AT_DAT_RATE: Link = Link {
    rate: SampleRate::HZ_48000,
    channels: 2,
    hertz: 660,
};

const STEREO_AT_CD_RATE: Link = Link {
    rate: SampleRate::HZ_44100,
    channels: 2,
    hertz: 660,
};

const VORBIS_IN_OGG: [&str; 4] = ["-c:a", "libvorbis", "-f", "ogg"];
const BARE_MP3: [&str; 10] = [
    "-c:a",
    "libmp3lame",
    "-b:a",
    "128k",
    "-write_xing",
    "0",
    "-id3v2_version",
    "0",
    "-f",
    "mp3",
];

fn joined(tree: &Tree, name: &str, links: &[Link], codec: &[&str]) -> Option<PathBuf> {
    let mut whole = Vec::new();

    for (index, link) in links.iter().enumerate() {
        let part = tree.root.join(format!("{index}-{name}"));
        let tone = format!(
            "sine=frequency={}:sample_rate={}:duration={LINK_SECONDS}",
            link.hertz,
            link.rate.hz()
        );

        let made = process::Command::new("ffmpeg")
            .args(["-y", "-v", "error", "-f", "lavfi", "-i", &tone, "-ac"])
            .arg(link.channels.to_string())
            .args(codec)
            .arg(&part)
            .stdout(process::Stdio::null())
            .stderr(process::Stdio::null())
            .status()
            .is_ok_and(|status| status.success());
        let Some(bytes) = made.then(|| fs::read(&part).ok()).flatten() else {
            passed_over!("no ffmpeg to encode a link of {name}");
            return None;
        };

        whole.extend_from_slice(&bytes);
    }
    Some(tree.write(name, &whole))
}

fn sounds(bytes: &[u8]) -> bool {
    bytes
        .as_chunks::<4>()
        .0
        .iter()
        .any(|sample| f32::from_le_bytes(*sample).abs() > 0.05)
}

#[test]
fn a_stream_turning_to_another_rate_reopens_the_output_at_the_turn_and_plays_on_in_the_same_row()
-> Result<()> {
    let tree = Tree::new();
    let links = [MONO_AT_CD_RATE, STEREO_AT_DAT_RATE];

    let Some(path) = joined(&tree, "chained.ogg", &links, &VORBIS_IN_OGG) else {
        return Ok(());
    };
    let (player, graph) = player(vec![sink(
        &[SampleRate::HZ_44100, SampleRate::HZ_48000],
        &[SampleFormat::F32],
    )])?;

    player.send(Command::Load {
        items: vec![track(&path, 1)],
        start_at: 0,
        autoplay: true,
    })?;

    let whole = (links[0].frames() + links[1].frames()) * F32_STEREO_FRAME;
    let mut held_the_row = true;

    play_until(
        &player,
        &graph,
        BLOCK_FRAMES * F32_STEREO_FRAME,
        |player, graph| {
            if graph.opens == 2 {
                held_the_row &= plays(player, 1);
            }
            graph.played.len() >= whole
        },
        "both links to reach the graph",
    );

    let graph = graph.lock();
    let turned_at = graph.opened_after.get(1).copied();

    assert_eq!(
        graph
            .requests
            .iter()
            .map(|request| (request.spec.rate, request.spec.channels))
            .collect::<Vec<_>>(),
        [
            (SampleRate::HZ_44100, ChannelLayout::Stereo),
            (SampleRate::HZ_48000, ChannelLayout::Stereo)
        ]
    );
    assert_eq!(turned_at, Some(links[0].frames() * F32_STEREO_FRAME));
    assert_eq!(graph.played.len(), whole);
    assert!(held_the_row, "the turn was taken for another row");
    assert!(sounds(
        &graph.played[..links[0].frames() * F32_STEREO_FRAME]
    ));
    assert!(sounds(
        &graph.played[links[0].frames() * F32_STEREO_FRAME..]
    ));
    assert!(
        !player
            .events()
            .try_iter()
            .any(|event| matches!(event, Event::Failed { .. })),
        "the turn failed the row"
    );
    Ok(())
}

#[test]
fn a_stream_turning_to_another_rate_has_the_stream_it_drained_reshaped_rather_than_reopened()
-> Result<()> {
    let tree = Tree::new();
    let links = [MONO_AT_CD_RATE, STEREO_AT_DAT_RATE];

    let Some(path) = joined(&tree, "chained.ogg", &links, &VORBIS_IN_OGG) else {
        return Ok(());
    };
    let (backend, graph) = FakeSink::with_tail(
        vec![sink(
            &[SampleRate::HZ_44100, SampleRate::HZ_48000],
            &[SampleFormat::F32],
        )],
        0,
        true,
    );
    let backend = backend.reshaping(Reshaping::Settled);
    let player = Player::with_backend(config(), move |_| Ok(Box::new(backend)))?;

    player.send(Command::Load {
        items: vec![track(&path, 1)],
        start_at: 0,
        autoplay: true,
    })?;

    let whole = (links[0].frames() + links[1].frames()) * F32_STEREO_FRAME;

    play_until(
        &player,
        &graph,
        BLOCK_FRAMES * F32_STEREO_FRAME,
        |_, graph| graph.played.len() >= whole,
        "both links to reach the graph",
    );

    let graph = graph.lock();

    assert_eq!(
        graph.opens, 1,
        "the turn reopened a stream it could reshape"
    );
    assert_eq!(graph.closes, 0, "the drained stream was closed");
    assert_eq!(graph.reshapes, 1, "the turn did not reshape the stream");
    assert_eq!(
        graph
            .requests
            .iter()
            .map(|request| (request.spec.rate, request.spec.channels))
            .collect::<Vec<_>>(),
        [
            (SampleRate::HZ_44100, ChannelLayout::Stereo),
            (SampleRate::HZ_48000, ChannelLayout::Stereo)
        ]
    );
    assert_eq!(
        graph.reshaped_after.first().copied(),
        Some(links[0].frames() * F32_STEREO_FRAME)
    );
    assert_eq!(graph.played.len(), whole);
    assert!(sounds(
        &graph.played[links[0].frames() * F32_STEREO_FRAME..]
    ));
    assert!(
        !player
            .events()
            .try_iter()
            .any(|event| matches!(event, Event::Failed { .. })),
        "the turn failed the row"
    );
    Ok(())
}

#[test]
fn a_stream_turning_from_mono_to_stereo_on_a_stream_that_carries_both_keeps_it_and_loses_no_frame()
-> Result<()> {
    let tree = Tree::new();
    let links = [MONO_AT_CD_RATE, STEREO_AT_CD_RATE];

    let Some(path) = joined(&tree, "turning.mp3", &links, &BARE_MP3) else {
        return Ok(());
    };
    let (player, graph) = player(vec![sink(&[SampleRate::HZ_44100], &[SampleFormat::F32])])?;

    player.send(Command::Load {
        items: vec![track(&path, 1)],
        start_at: 0,
        autoplay: true,
    })?;

    let mut finished = false;

    play_until(
        &player,
        &graph,
        BLOCK_FRAMES * F32_STEREO_FRAME,
        |player, graph| {
            finished |= !graph.played.is_empty() && !plays(player, 1);
            finished
        },
        "the whole row to play",
    );

    let graph = graph.lock();
    let decoded = resonate_codec::probe(&Sources::local(), &MediaLocation::local(&path))
        .ok()
        .and_then(|info| info.duration)
        .map_or(0, |frames| frames.get() as usize);
    let halfway = decoded / 2 * F32_STEREO_FRAME;

    assert_eq!(graph.opens, 1, "the turn reopened the stream");
    assert_eq!(graph.played.len(), decoded * F32_STEREO_FRAME);
    assert!(sounds(&graph.played[..halfway]));
    assert!(sounds(&graph.played[halfway..]));
    assert!(
        !player
            .events()
            .try_iter()
            .any(|event| matches!(event, Event::Failed { .. })),
        "the turn failed the row"
    );
    Ok(())
}

#[test]
fn a_stream_turning_from_mono_to_stereo_under_a_response_longer_than_the_ring_drains_and_plays_on()
-> Result<()> {
    const SECONDS_OF_RESPONSE: f64 = 1.0;

    let tree = Tree::new();
    let links = [MONO_AT_CD_RATE, STEREO_AT_CD_RATE];

    let Some(path) = joined(&tree, "turning.mp3", &links, &BARE_MP3) else {
        return Ok(());
    };
    let (backend, graph) = FakeSink::new(vec![sink(&[SampleRate::HZ_44100], &[SampleFormat::F32])]);
    let player = Player::with_backend(correcting_the_room(SECONDS_OF_RESPONSE), move |_| {
        Ok(Box::new(backend))
    })?;

    player.send(Command::Load {
        items: vec![track(&path, 1)],
        start_at: 0,
        autoplay: true,
    })?;

    let mut finished = false;

    play_until(
        &player,
        &graph,
        BLOCK_FRAMES * F32_STEREO_FRAME,
        |player, graph| {
            finished |= !graph.played.is_empty() && !plays(player, 1);
            finished
        },
        "the whole row to play past its turn",
    );

    let graph = graph.lock();
    let first_link = links[0].frames() * F32_STEREO_FRAME;

    assert!(graph.played.len() > first_link + links[1].frames() * F32_STEREO_FRAME);
    assert!(sounds(&graph.played[..first_link]));
    assert!(sounds(&graph.played[first_link..]));
    assert!(
        !player
            .events()
            .try_iter()
            .any(|event| matches!(event, Event::Failed { .. })),
        "the turn failed the row"
    );
    Ok(())
}

#[test]
fn a_seek_back_across_a_turn_reopens_the_output_for_the_format_it_lands_in() -> Result<()> {
    let tree = Tree::new();
    let links = [MONO_AT_CD_RATE, STEREO_AT_DAT_RATE];

    let Some(path) = joined(&tree, "chained.ogg", &links, &VORBIS_IN_OGG) else {
        return Ok(());
    };
    let (player, graph) = player(vec![sink(
        &[SampleRate::HZ_44100, SampleRate::HZ_48000],
        &[SampleFormat::F32],
    )])?;

    player.send(Command::Load {
        items: vec![track(&path, 1)],
        start_at: 0,
        autoplay: true,
    })?;
    play_until(
        &player,
        &graph,
        BLOCK_FRAMES * F32_STEREO_FRAME,
        |_, graph| graph.opens == 2,
        "the turn to reopen the output",
    );

    player
        .request(Command::Seek(Frames(links[0].frames() as u64 / 4)))?
        .wait_for(PATIENCE)?;
    play_until(
        &player,
        &graph,
        BLOCK_FRAMES * F32_STEREO_FRAME,
        |_, graph| graph.opens == 3,
        "the seek back to reopen the output for the first link",
    );

    let rates: Vec<_> = graph
        .lock()
        .requests
        .iter()
        .map(|request| request.spec.rate)
        .collect();

    assert_eq!(
        rates,
        [
            SampleRate::HZ_44100,
            SampleRate::HZ_48000,
            SampleRate::HZ_44100
        ]
    );
    assert!(plays(&player, 1));
    assert!(
        !player
            .events()
            .try_iter()
            .any(|event| matches!(event, Event::Failed { .. })),
        "the seek across the turn failed the row"
    );
    Ok(())
}

const AUDITIONED_RING: Duration = Duration::from_millis(500);
const AUDITIONS_PULLED_TIMES_REAL_TIME: u32 = 8;
const AUDITIONED_SECONDS: usize = 6;
const A_PERIOD_HOLDS_ITS_PEAK_WITHIN: f64 = 0.03;
const A_STEP_MAY_PASS_THE_SINE_BY: f64 = 1.05;
const DITHER_STEPS_AT_MOST: f64 = 48.0;
const SILENT_RUN_AT_MOST_FRAMES: usize = 32;
const LEVELS_HEARD_MATCHED_WITHIN_DB: f64 = 0.02;
const RESTORATION_MOVES_THE_TONES_BY_AT_LEAST_DB: f64 = 0.08;
const RESTORED_TONES_SECONDS: usize = 14;
const RESTORED_TONE_AMPLITUDE: f64 = 0.04;
const RESTORED_TONES_HZ: [u32; 12] = [
    997, 2_003, 3_001, 4_007, 5_003, 6_007, 7_001, 8_009, 9_001, 10_007, 10_501, 11_003,
];
const HEARD_BEFORE_MEASURING: Duration = Duration::from_secs(4);
const MEASURED_FOR: Duration = Duration::from_secs(3);
const HELD_BEFORE_AN_ARM_IS_SWITCHED: Duration = Duration::from_millis(250);

fn auditioning(
    sinks: Vec<SinkInfo>,
    config: EngineConfig,
    path: &Path,
) -> Result<(Player, Arc<Mutex<Graph>>)> {
    let (backend, graph) = FakeSink::new(sinks);
    let player = Player::with_backend(
        EngineConfig {
            buffer: AUDITIONED_RING,
            ..config
        },
        move |_| Ok(Box::new(backend)),
    )?;

    player.send(Command::Load {
        items: vec![track(path, 1)],
        start_at: 0,
        autoplay: true,
    })?;
    wait_for(&player, playing, "the stream to open");
    Ok((player, graph))
}

fn pull_to(graph: &Arc<Mutex<Graph>>, stride: usize, frame: usize, what: &str) {
    let deadline = Instant::now() + PATIENCE;

    while Instant::now() < deadline {
        let pause = {
            let mut held = graph.lock();

            let left = frame.saturating_sub(held.played.len() / stride);

            if left == 0 {
                return;
            }

            let block = left.min(BLOCK_FRAMES) * stride;

            held.pull(block);
            held.pause_after_pulling(block, AUDITIONS_PULLED_TIMES_REAL_TIME)
        };

        thread::sleep(pause);
    }

    panic!("timed out pulling {what}; {}", pulls(&graph.lock()));
}

fn pull_until_reopened(graph: &Arc<Mutex<Graph>>, stride: usize, opens: usize) -> usize {
    let deadline = Instant::now() + PATIENCE;

    while Instant::now() < deadline {
        let pause = {
            let mut held = graph.lock();

            if let Some(opened) = held.opened_after.get(opens) {
                return opened / stride;
            }

            held.pull(BLOCK_FRAMES * stride);
            held.pause_after_pulling(BLOCK_FRAMES * stride, AUDITIONS_PULLED_TIMES_REAL_TIME)
        };

        thread::sleep(pause);
    }

    panic!(
        "timed out waiting for the audition's stream to open; {}",
        pulls(&graph.lock())
    );
}

fn wait_for_the_ring_to_hold(player: &Player, graph: &Arc<Mutex<Graph>>, frames: usize) {
    let deadline = Instant::now() + PATIENCE;

    while Instant::now() < deadline {
        if graph.lock().frames_ready() >= frames {
            return;
        }

        thread::sleep(SHORTEST_PAUSE_BETWEEN_PULLS);
    }

    panic!(
        "timed out waiting for the engine to write {frames} frames ahead of the graph; {}",
        transport(player)
    );
}

fn audition_of(contest: Contest, heard: Arm, lowered: Lowered) -> Command {
    Command::Audition(Some(Audition {
        contest,
        heard,
        lowered,
    }))
}

struct Switched {
    from: usize,
    switches: Vec<usize>,
    opens: usize,
    spliced: usize,
}

fn spliced_since(player: &Player) -> usize {
    player
        .events()
        .try_iter()
        .filter(|event| matches!(event, Event::OutputChanged(_)))
        .count()
}

fn switched_back_and_forth(
    player: &Player,
    graph: &Arc<Mutex<Graph>>,
    stride: usize,
    contest: Contest,
) -> Result<Switched> {
    let rate = player
        .state()
        .output
        .map_or(RATE, |output| output.negotiated.rate.hz()) as usize;
    let held_to_switch = (rate as f64 * HELD_BEFORE_AN_ARM_IS_SWITCHED.as_secs_f64()) as usize;

    pull_to(graph, stride, rate / 4, "the song to play");

    let opens = graph.lock().opens;

    answered(player, audition_of(contest, Arm::A, Lowered::NOTHING))?;

    let from = pull_until_reopened(graph, stride, opens) + rate;

    pull_to(graph, stride, from, "arm A to be heard");

    let opens = graph.lock().opens;

    spliced_since(player);

    let mut switches = Vec::new();

    for heard in [Arm::B, Arm::A, Arm::B] {
        wait_for_the_ring_to_hold(player, graph, held_to_switch);

        let switched = graph.lock().played.len() / stride;

        switches.push(switched);
        answered(player, audition_of(contest, heard, Lowered::NOTHING))?;
        pull_to(
            graph,
            stride,
            switched + rate / 2,
            "the other arm to be heard",
        );
    }
    Ok(Switched {
        from,
        switches,
        opens,
        spliced: spliced_since(player),
    })
}

fn every_period_holds_its_peak(left: &[f64], from: usize, period: usize, peak: f64) -> bool {
    left[from..].chunks_exact(period).all(|run| {
        let loudest = run
            .iter()
            .fold(0.0_f64, |most, sample| most.max(sample.abs()));
        (loudest / peak - 1.0).abs() < A_PERIOD_HOLDS_ITS_PEAK_WITHIN
    })
}

fn loudest_period(left: &[f64], from: usize, period: usize) -> f64 {
    left[from..from + period]
        .iter()
        .fold(0.0_f64, |most, sample| most.max(sample.abs()))
}

#[test]
fn switching_between_two_resampler_qualities_splices_the_other_without_a_gap_or_a_step()
-> Result<()> {
    let tree = Tree::new();
    let path = tree.write("sine.wav", &sine(RATE as usize * AUDITIONED_SECONDS));
    let (player, graph) = auditioning(
        vec![sink(&[SampleRate::HZ_48000], &[SampleFormat::S16])],
        EngineConfig {
            dither: DitherKind::None,
            ..config()
        },
        &path,
    )?;
    let contest = Contest::Resampling {
        a: Resampling {
            quality: Quality::LowLatency,
            phase: FilterPhase::Linear,
        },
        b: Resampling {
            quality: Quality::VeryHigh,
            phase: FilterPhase::Linear,
        },
    };
    let stride = frame_bytes(SampleFormat::S16);

    let switched = switched_back_and_forth(&player, &graph, stride, contest)?;
    let underruns = player.state().output.map_or(0, |output| output.underruns);

    let graph = graph.lock();
    let left = left_of_the_graph(&graph.played);
    let period = (SINE_PERIOD_FRAMES * 48_000).div_ceil(RATE as usize);
    let climbs = steepest_the_sine_climbs() * f64::from(RATE) / 48_000.0;

    assert!(
        every_period_holds_its_peak(&left, switched.from, period, SINE_PEAK),
        "a period after the audition began fell from the sine's peak: a gap, or two arms out of step blended ({underruns} underruns)"
    );
    assert!(
        steepest_step(&left[switched.from..]) < climbs * A_STEP_MAY_PASS_THE_SINE_BY,
        "the sine stepped by {} across the switches, where it climbs {climbs} at most",
        steepest_step(&left[switched.from..])
    );
    assert_eq!(
        graph.opens, switched.opens,
        "switching the resampler's quality reopened the stream"
    );
    assert_eq!(switched.spliced, 3, "not every switch was spliced in");
    Ok(())
}

#[test]
fn switching_dither_on_and_off_splices_the_other_without_a_gap_or_a_step() -> Result<()> {
    let tree = Tree::new();
    let path = tree.write("sine.wav", &sine(RATE as usize * AUDITIONED_SECONDS));
    let (player, graph) = auditioning(
        vec![sink(&[SampleRate::HZ_44100], &[SampleFormat::S16])],
        EngineConfig {
            volume: Volume::new(0.9).expect("a volume"),
            ..config()
        },
        &path,
    )?;
    let contest = Contest::Dithering {
        a: Dithering {
            kind: DitherKind::Triangular,
            shaping: NoiseShaping::None,
        },
        b: Dithering {
            kind: DitherKind::None,
            shaping: NoiseShaping::None,
        },
    };
    let stride = frame_bytes(SampleFormat::S16);

    let switched = switched_back_and_forth(&player, &graph, stride, contest)?;

    let graph = graph.lock();
    let left = left_of_the_graph(&graph.played);
    let peak = loudest_period(&left, switched.from, SINE_PERIOD_FRAMES);
    let climbs = steepest_the_sine_climbs() * peak / SINE_PEAK;

    assert!(
        every_period_holds_its_peak(&left, switched.from, SINE_PERIOD_FRAMES, peak),
        "a period after the audition began fell from the sine's peak"
    );
    assert!(
        steepest_step(&left[switched.from..])
            < climbs * A_STEP_MAY_PASS_THE_SINE_BY + DITHER_STEPS_AT_MOST,
        "the sine stepped by {} across the switches",
        steepest_step(&left[switched.from..])
    );
    assert_eq!(
        graph.opens, switched.opens,
        "switching the dither reopened the stream"
    );
    assert_eq!(switched.spliced, 3, "not every switch was spliced in");

    let settled =
        Frames::from_duration(Duration::from_millis(100), SampleRate::HZ_44100).get() as usize;
    let repeats_itself = |frames: Range<usize>| {
        frames
            .into_iter()
            .all(|frame| left[frame] == left[frame + SINE_PERIOD_FRAMES])
    };
    let dithered = switched.switches[1] + settled..switched.switches[2];
    let undithered = switched.switches[2] + settled..left.len() - SINE_PERIOD_FRAMES;

    assert!(
        !repeats_itself(dithered),
        "arm A, dithered, came out as the same words every period"
    );
    assert!(
        repeats_itself(undithered),
        "arm B, undithered, did not come out as the same words every period"
    );
    Ok(())
}

fn tones_in_an_mp3(tree: &Tree) -> Option<PathBuf> {
    let path = tree.root.join("tones.mp3");
    let sum = RESTORED_TONES_HZ
        .iter()
        .map(|hertz| format!("{RESTORED_TONE_AMPLITUDE}*sin(2*PI*{hertz}*t)"))
        .collect::<Vec<_>>()
        .join("+");
    let tones =
        format!("aevalsrc={sum}|{sum}:sample_rate={RATE}:duration={RESTORED_TONES_SECONDS}");

    let made = process::Command::new("ffmpeg")
        .args(["-y", "-v", "error", "-f", "lavfi", "-i", &tones])
        .args([
            "-c:a",
            "libmp3lame",
            "-b:a",
            "64k",
            "-cutoff",
            "11500",
            "-id3v2_version",
            "0",
        ])
        .arg(&path)
        .stdout(process::Stdio::null())
        .stderr(process::Stdio::null())
        .status()
        .is_ok_and(|status| status.success());

    if !made {
        passed_over!("no ffmpeg with libmp3lame to encode the tones");
        return None;
    }
    Some(path)
}

fn floats_of_the_graph(played: &[u8]) -> Vec<f32> {
    played
        .as_chunks::<4>()
        .0
        .iter()
        .map(|sample| f32::from_le_bytes(*sample))
        .collect()
}

fn loudness_over(samples: &[f32], frames: Range<usize>) -> f64 {
    let mut meter = LoudnessMeter::new(
        &[SpeakerPlacement::Front, SpeakerPlacement::Front],
        SampleRate::HZ_44100,
    );

    meter.note(&samples[frames.start * 2..frames.end * 2]);
    f64::from(
        meter
            .finished()
            .integrated
            .expect("the tones have a loudness"),
    )
}

fn longest_silence(samples: &[f32]) -> usize {
    samples
        .as_chunks::<2>()
        .0
        .iter()
        .fold((0, 0), |(longest, run), frame| {
            let run = if frame.iter().all(|sample| *sample == 0.0) {
                run + 1
            } else {
                0
            };
            (longest.max(run), run)
        })
        .0
}

#[test]
fn restoration_on_and_off_are_heard_level_matched_and_switched_without_a_gap() -> Result<()> {
    let tree = Tree::new();
    let Some(path) = tones_in_an_mp3(&tree) else {
        return Ok(());
    };
    let (player, graph) = auditioning(
        vec![sink(&[SampleRate::HZ_44100], &[SampleFormat::F32])],
        config(),
        &path,
    )?;
    let contest = Contest::Restoration {
        a: Restoration::Off,
        b: Restoration::Extend,
    };
    let stride = frame_bytes(SampleFormat::F32);
    let rate = RATE as usize;
    let settled =
        Frames::from_duration(HEARD_BEFORE_MEASURING, SampleRate::HZ_44100).get() as usize;
    let measured = Frames::from_duration(MEASURED_FOR, SampleRate::HZ_44100).get() as usize;
    let held_to_switch =
        Frames::from_duration(HELD_BEFORE_AN_ARM_IS_SWITCHED, SampleRate::HZ_44100).get() as usize;
    let auditioned_from = rate / 4;

    let levels = player.levels_of_the_contest(contest, &AtomicBool::new(false))?;
    let lowered = levels.lowered()?;

    pull_to(&graph, stride, auditioned_from, "the song to play");

    let opens = graph.lock().opens;

    answered(&player, audition_of(contest, Arm::A, lowered))?;

    let began = pull_until_reopened(&graph, stride, opens);
    let switched_at = began + settled + measured;

    pull_to(&graph, stride, switched_at, "arm A to be heard");

    let opens = graph.lock().opens;

    spliced_since(&player);
    wait_for_the_ring_to_hold(&player, &graph, held_to_switch);
    answered(&player, audition_of(contest, Arm::B, lowered))?;

    let b_from = switched_at + rate / 2;

    pull_to(&graph, stride, b_from + measured, "arm B to be heard");

    let spliced = spliced_since(&player);
    let graph = graph.lock();
    let samples = floats_of_the_graph(&graph.played);
    let heard_a = loudness_over(&samples, switched_at - measured..switched_at);
    let heard_b = loudness_over(&samples, b_from..b_from + measured);

    assert!(
        levels.apart_db().abs() > RESTORATION_MOVES_THE_TONES_BY_AT_LEAST_DB,
        "restoring the tones moved their loudness by only {} dB, too little to prove a match",
        levels.apart_db()
    );
    assert!(
        (heard_a - heard_b).abs() < LEVELS_HEARD_MATCHED_WITHIN_DB,
        "A was heard at {heard_a:.2} LUFS and B at {heard_b:.2} LUFS, though measured {:.2} dB apart and lowered by {} millibels",
        levels.apart_db(),
        lowered.by.millibels()
    );
    assert!(
        longest_silence(&samples[began * 2..(b_from + measured) * 2]) < SILENT_RUN_AT_MOST_FRAMES,
        "a gap opened while the arms were switched"
    );
    assert_eq!(
        graph.opens, opens,
        "switching restoration reopened the stream"
    );
    assert_eq!(spliced, 1, "the switch to arm B was not spliced in");
    Ok(())
}

const NOISE_SECONDS: usize = 3;
const NOISE_AMPLITUDE: f64 = 0.3;
const WINDOW_FRAMES: usize = 2_048;

struct Encoded<'a> {
    name: &'a str,
    bitrate: &'a str,
    cutoff_hz: u32,
    seed: u32,
}

fn noise_in_an_mp3(tree: &Tree, encoded: &Encoded) -> Option<PathBuf> {
    let path = tree.root.join(encoded.name);
    let noise = format!(
        "anoisesrc=color=white:amplitude={NOISE_AMPLITUDE}:sample_rate={RATE}:duration={NOISE_SECONDS}:seed={}",
        encoded.seed
    );

    let made = process::Command::new("ffmpeg")
        .args(["-y", "-v", "error", "-f", "lavfi", "-i", &noise, "-ac", "2"])
        .args(["-c:a", "libmp3lame", "-b:a", encoded.bitrate, "-cutoff"])
        .arg(encoded.cutoff_hz.to_string())
        .args(["-id3v2_version", "0"])
        .arg(&path)
        .stdout(process::Stdio::null())
        .stderr(process::Stdio::null())
        .status()
        .is_ok_and(|status| status.success());

    if !made {
        passed_over!("no ffmpeg with libmp3lame to encode the noise");
        return None;
    }
    Some(path)
}

fn band_power_db(samples: &[f32], frames: Range<usize>, hertz: Range<f64>) -> f64 {
    let rate = f64::from(RATE);
    let bin_of = |hz: f64| (hz * WINDOW_FRAMES as f64 / rate) as usize;
    let windows = (frames.end - frames.start) / WINDOW_FRAMES;
    let mut power = 0.0;

    for window in 0..windows {
        let from = frames.start + window * WINDOW_FRAMES;
        let left: Vec<f64> = (0..WINDOW_FRAMES)
            .map(|n| {
                let hann =
                    0.5 - 0.5 * (std::f64::consts::TAU * n as f64 / WINDOW_FRAMES as f64).cos();
                f64::from(samples[(from + n) * 2]) * hann
            })
            .collect();

        for bin in bin_of(hertz.start)..bin_of(hertz.end) {
            let step = std::f64::consts::TAU * bin as f64 / WINDOW_FRAMES as f64;
            let (re, im) = left
                .iter()
                .enumerate()
                .fold((0.0, 0.0), |(re, im), (n, sample)| {
                    let angle = step * n as f64;
                    (re + sample * angle.cos(), im - sample * angle.sin())
                });

            power += re * re + im * im;
        }
    }

    let bins = (bin_of(hertz.end) - bin_of(hertz.start)) * windows.max(1);
    10.0 * (power / bins as f64).max(1e-30).log10()
}

#[test]
fn a_row_heard_on_without_a_gap_under_restoration_finds_its_own_wall_rather_than_the_last_rows()
-> Result<()> {
    const ABOVE_THE_NARROW_WALL_HZ: Range<f64> = 16_800.0..19_200.0;
    const UNDER_EVERY_WALL_HZ: Range<f64> = 8_000.0..12_000.0;
    const MEASURED_FROM: Duration = Duration::from_millis(600);
    const MEASURED_FOR: Duration = Duration::from_millis(600);
    const EXTENDED_WITHIN_DB: f64 = 40.0;

    let tree = Tree::new();
    let (Some(wide), Some(narrow)) = (
        noise_in_an_mp3(
            &tree,
            &Encoded {
                name: "wide.mp3",
                bitrate: "320k",
                cutoff_hz: 20_000,
                seed: 1,
            },
        ),
        noise_in_an_mp3(
            &tree,
            &Encoded {
                name: "narrow.mp3",
                bitrate: "128k",
                cutoff_hz: 16_000,
                seed: 2,
            },
        ),
    ) else {
        return Ok(());
    };
    let wide_frames = resonate_codec::probe(&Sources::local(), &MediaLocation::local(&wide))
        .ok()
        .and_then(|info| info.duration)
        .map_or(0, |frames| frames.get() as usize);
    let (backend, graph) = FakeSink::new(vec![sink(&[SampleRate::HZ_44100], &[SampleFormat::F32])]);
    let player = Player::with_backend(
        EngineConfig {
            restoration: Restoration::Extend,
            ..config()
        },
        move |_| Ok(Box::new(backend)),
    )?;
    let stride = frame_bytes(SampleFormat::F32);
    let from = wide_frames + frames_in(MEASURED_FROM, SampleRate::HZ_44100);
    let to = from + frames_in(MEASURED_FOR, SampleRate::HZ_44100);

    player.send(Command::Load {
        items: vec![track(&wide, 1), track(&narrow, 2)],
        start_at: 0,
        autoplay: true,
    })?;
    play_until(
        &player,
        &graph,
        BLOCK_FRAMES * stride,
        |_, graph| graph.played.len() >= to * stride,
        "the narrow row to play past its first half second",
    );

    let graph = graph.lock();
    let samples = floats_of_the_graph(&graph.played);
    let above = band_power_db(&samples, from..to, ABOVE_THE_NARROW_WALL_HZ);
    let under = band_power_db(&samples, from..to, UNDER_EVERY_WALL_HZ);

    assert_eq!(graph.opens, 1, "the rows were not heard on without a gap");
    assert!(
        under - above < EXTENDED_WITHIN_DB,
        "the narrow row was left {:.1} dB under its music above its wall, held at the wide row's",
        under - above
    );
    Ok(())
}

#[test]
fn a_survey_worker_that_ends_leaves_the_engine_answering_the_transport() -> Result<()> {
    let tree = Tree::new();
    let source = pcm(16, FRAMES);

    let path = tree.write("track.wav", &source.file);
    let (player, graph) = player(vec![sink(&[SampleRate::HZ_44100], &[SampleFormat::S16])])?;

    player.send(Command::Load {
        items: vec![track(&path, 1)],
        start_at: 0,
        autoplay: true,
    })?;
    wait_for(&player, playing, "the stream to open");

    let surveyed = {
        let mut held = graph.lock();

        held.survey_breaks = true;
        held.enumerations
    };

    announce(&graph, arriving());
    wait_for(
        &player,
        |_| {
            let held = graph.lock();
            held.enumerations > surveyed && !held.survey_breaks
        },
        "the survey worker to break",
    );
    thread::sleep(A_SHORT_DOZE);

    player.request(Command::Pause)?.wait_for(PATIENCE)?;
    wait_for(&player, paused, "the transport to pause");
    player.request(Command::Play)?.wait_for(PATIENCE)?;
    wait_for(&player, playing, "the transport to play again");
    player.request(Command::Stop)?.wait_for(PATIENCE)?;

    assert_eq!(
        player.state().playback,
        PlaybackState::Stopped,
        "{}",
        transport(&player)
    );
    Ok(())
}

const LONGER: usize = FRAMES * 8;

fn stopped(player: &Player) -> bool {
    player.state().playback == PlaybackState::Stopped
}

#[test]
fn a_zone_at_twice_or_half_the_speed_plays_a_song_in_half_or_twice_its_time_in_either_pitch()
-> Result<()> {
    let stride = frame_bytes(SampleFormat::S16);

    for (hundredths, pitch) in [
        (200, SpeedPitch::Kept),
        (50, SpeedPitch::Kept),
        (200, SpeedPitch::Tape),
        (50, SpeedPitch::Tape),
    ] {
        let tree = Tree::new();
        let source = pcm(16, LONGER);
        let speed = Speed::from_hundredths(hundredths).expect("a speed in range");

        let path = tree.write("track.wav", &source.file);

        let (player, graph) = player(vec![sink(&[SampleRate::HZ_44100], &[SampleFormat::S16])])?;

        player
            .request(Command::SetSpeed(speed))?
            .wait_for(PATIENCE)?;
        player
            .request(Command::SetSpeedPitch(pitch))?
            .wait_for(PATIENCE)?;
        player.send(Command::Load {
            items: vec![track(&path, 1)],
            start_at: 0,
            autoplay: true,
        })?;

        let lasts = (LONGER as f64 / speed.rate()).round() as usize;

        play_until(
            &player,
            &graph,
            BLOCK_FRAMES * stride,
            |player, graph| {
                graph.played.len() >= lasts / 4 * stride
                    && player
                        .state()
                        .current
                        .is_some_and(|track| track.position > Frames::ZERO)
            },
            "a quarter of the song at its speed to reach the graph",
        );

        let heard = graph.lock().played.len() / stride;
        let media = heard as f64 * speed.rate();
        let published_near = |player: &Player| {
            player
                .state()
                .current
                .is_some_and(|track| (track.position.get() as f64 - media).abs() <= 64.0)
        };

        wait_for(
            &player,
            published_near,
            "the position published to be the song's own time heard",
        );

        let state = player.state();

        assert_eq!(state.speed.heard, speed);
        assert!(!state.speed.held);
        assert_eq!(
            state.output.map(|output| output.mode),
            Some(OutputMode::Converted)
        );

        play_until(
            &player,
            &graph,
            BLOCK_FRAMES * stride,
            |player, _| stopped(player),
            "the song to end",
        );

        let played = graph.lock().played.len() / stride;

        assert!(
            played.abs_diff(lasts) <= 2,
            "{hundredths} {pitch:?}: {played} frames played, {lasts} wanted"
        );
    }
    Ok(())
}

#[test]
fn a_speed_takes_a_bit_perfect_stream_off_its_path_and_the_normal_speed_puts_it_back() -> Result<()>
{
    let tree = Tree::new();
    let source = pcm(16, FRAMES * 20);
    let faster = Speed::from_hundredths(150).expect("a speed in range");

    let path = tree.write("track.wav", &source.file);

    let (player, graph) = player(vec![sink(&[SampleRate::HZ_44100], &[SampleFormat::S16])])?;
    let mode = |player: &Player| player.state().output.map(|output| output.mode);
    let block = BLOCK_FRAMES * frame_bytes(SampleFormat::S16);
    let heard_on = |player: &Player, graph: &Graph, speed: Speed, mode: OutputMode, asked| {
        let state = player.state();

        heard_once_asked(graph, asked, state.speed.heard == speed)
            && state.output.map(|output| output.mode) == Some(mode)
    };

    player.send(Command::Load {
        items: vec![track(&path, 1)],
        start_at: 0,
        autoplay: true,
    })?;
    play_until(
        &player,
        &graph,
        block,
        |player, _| playing(player),
        "the stream to open",
    );

    assert_eq!(mode(&player), Some(OutputMode::BitPerfect));

    answered(&player, Command::SetSpeed(faster))?;

    assert_eq!(player.state().speed.chosen.speed, faster);

    play_until(
        &player,
        &graph,
        block,
        |player, graph| heard_on(player, graph, faster, OutputMode::Converted, 2),
        "the faster stream to open converted",
    );

    answered(&player, Command::HoldTheSpeed(true))?;

    let held = player.state().speed;

    assert!(held.held);
    assert_eq!(held.chosen.speed, faster);

    play_until(
        &player,
        &graph,
        block,
        |player, graph| heard_on(player, graph, Speed::NORMAL, OutputMode::BitPerfect, 3),
        "the held speed's stream to open bit-perfect",
    );

    answered(&player, Command::HoldTheSpeed(false))?;
    play_until(
        &player,
        &graph,
        block,
        |player, graph| heard_on(player, graph, faster, OutputMode::Converted, 4),
        "the freed speed's stream to open converted",
    );

    answered(&player, Command::SetSpeed(Speed::NORMAL))?;
    play_until(
        &player,
        &graph,
        block,
        |player, graph| heard_on(player, graph, Speed::NORMAL, OutputMode::BitPerfect, 5),
        "the normal speed's stream to open bit-perfect",
    );
    Ok(())
}

fn heard_once_asked(graph: &Graph, asked: usize, heard: bool) -> bool {
    assert!(
        !heard || graph.requests.len() >= asked,
        "a change was published as heard before the graph was asked for the stream carrying it: {}",
        pulls(graph)
    );
    heard
}

#[test]
fn sing_along_converts_a_stereo_song_and_tells_why_a_mono_one_is_left_as_it_is() -> Result<()> {
    let tree = Tree::new();
    let stereo = pcm(16, FRAMES * 20);
    let mono = pcm_of(16, 1, FRAMES * 20);

    let stereo_path = tree.write("stereo.wav", &stereo.file);
    let mono_path = tree.write("mono.wav", &mono.file);

    let (player, graph) = player(vec![sink(&[SampleRate::HZ_44100], &[SampleFormat::S16])])?;
    let mode = |player: &Player| player.state().output.map(|output| output.mode);

    player.send(Command::Load {
        items: vec![track(&stereo_path, 1)],
        start_at: 0,
        autoplay: true,
    })?;
    play_until(
        &player,
        &graph,
        BLOCK_FRAMES * frame_bytes(SampleFormat::S16),
        |player, _| playing(player),
        "the stream to open",
    );

    assert_eq!(mode(&player), Some(OutputMode::BitPerfect));
    assert!(!player.state().sing_along.chosen);

    answered(&player, Command::SetSingAlong(true))?;

    let chosen = player.state().sing_along;

    assert!(chosen.chosen);
    assert_eq!(chosen.refused, None);

    play_until(
        &player,
        &graph,
        BLOCK_FRAMES * frame_bytes(SampleFormat::S16),
        |player, graph| {
            heard_once_asked(graph, 2, player.state().sing_along.heard)
                && mode(player) == Some(OutputMode::Converted)
        },
        "the sung stream to open converted",
    );

    player
        .request(Command::Load {
            items: vec![track(&mono_path, 2)],
            start_at: 0,
            autoplay: true,
        })?
        .wait_for(PATIENCE)?;
    play_until(
        &player,
        &graph,
        BLOCK_FRAMES * frame_bytes(SampleFormat::S16),
        |player, _| {
            player
                .state()
                .current
                .is_some_and(|current| current.source.channel_count().get() == 1)
                && playing(player)
        },
        "the mono song to play",
    );

    let refused = player.state().sing_along;

    assert!(refused.chosen && !refused.heard);
    assert_eq!(refused.refused, Some(SingAlongRefused::MonoSource));

    player
        .request(Command::SetSingAlong(false))?
        .wait_for(PATIENCE)?;

    assert!(!player.state().sing_along.chosen);
    Ok(())
}

const LOOPED_FROM: u64 = 10_000;
const LOOPED_TO: u64 = 30_000;
const LOOP_FRAMES: usize = (LOOPED_TO - LOOPED_FROM) as usize;
const PASSES_HEARD: usize = 4;
const SEAMS_MEASURED: usize = 3;
const RAMP_RISES_A_FRAME: i32 = 16;
const RAMP_CENTRED_ON: i32 = LONGER as i32 / 2;
const DITHER_STEPS_THE_RAMP_BACK_BY_AT_MOST: f64 = 8.0;

fn quiet_ramp(frames: usize) -> Vec<u8> {
    let mut data = Vec::with_capacity(frames * usize::from(CHANNELS) * 3);

    for frame in 0..frames as i32 {
        let level = (frame - RAMP_CENTRED_ON) * RAMP_RISES_A_FRAME;

        for _ in 0..CHANNELS {
            data.extend_from_slice(&level.to_le_bytes()[..3]);
        }
    }
    wave(24, CHANNELS, &data)
}

fn looping_player() -> Result<(Player, Arc<Mutex<Graph>>)> {
    player(vec![sink(&[SampleRate::HZ_44100], &[SampleFormat::S24])])
}

fn loop_from_to(player: &Player, a: u64, b: u64) -> Result<()> {
    player
        .request(Command::Loop(LoopEdit::StartAt(Frames(a))))?
        .wait_for(PATIENCE)?;
    player
        .request(Command::Loop(LoopEdit::EndAt(Frames(b))))?
        .wait_for(PATIENCE)
}

fn looped(player: &Player) -> Option<Loop> {
    player.state().current.and_then(|track| track.looped)
}

fn opened(player: &Player) -> bool {
    player.state().current.is_some()
}

fn media_frame_in(played: &[u8], frame: usize) -> Option<f64> {
    let at = frame * S24_STRIDE;
    let left = i32::from_le_bytes(played.get(at..at + 4)?.try_into().ok()?);
    Some(f64::from(left) / f64::from(RAMP_RISES_A_FRAME) + f64::from(RAMP_CENTRED_ON))
}

fn seams_crossed(played: &[u8], frames: usize) -> Vec<f64> {
    let middle = (LOOPED_FROM + LOOPED_TO) as f64 / 2.0;
    let mut crossed = Vec::new();

    for frame in 1..frames {
        let (Some(before), Some(after)) = (
            media_frame_in(played, frame - 1),
            media_frame_in(played, frame),
        ) else {
            break;
        };

        let falls_as_a_seam = before - after > DITHER_STEPS_THE_RAMP_BACK_BY_AT_MOST;

        if before >= middle && after < middle && falls_as_a_seam {
            crossed.push(frame as f64 - 1.0 + (before - middle) / (before - after));
        }
    }
    crossed
}

#[test]
fn a_loop_plays_its_passage_again_and_again_with_not_a_frame_lost_or_doubled_at_the_seam()
-> Result<()> {
    let tree = Tree::new();
    let source = pcm(24, LONGER);
    let blended =
        Frames::from_duration(LOOP_SEAM_BLENDED_OVER, SampleRate::HZ_44100).get() as usize;
    let heard = LOOPED_TO as usize + PASSES_HEARD * LOOP_FRAMES;

    let path = tree.write("track.wav", &source.file);
    let (player, graph) = looping_player()?;

    player.send(Command::Load {
        items: vec![track(&path, 1)],
        start_at: 0,
        autoplay: true,
    })?;
    wait_for(&player, opened, "the song to open");
    loop_from_to(&player, LOOPED_FROM, LOOPED_TO)?;
    play_until(
        &player,
        &graph,
        BLOCK_FRAMES * S24_STRIDE,
        |_, graph| graph.played.len() >= heard * S24_STRIDE,
        "four passes of the loop to reach the graph",
    );

    let played = graph.lock().played.clone();
    let straight: Vec<usize> = (0..LOOPED_TO as usize)
        .filter(|frame| track_frame_in(&played, *frame) != Some(*frame as i64))
        .collect();
    let looped_wrong: Vec<(usize, Option<i64>)> = (LOOPED_TO as usize..heard)
        .filter_map(|frame| {
            let into = (frame - LOOPED_TO as usize) % LOOP_FRAMES;
            let wanted = LOOPED_FROM as i64 + into as i64;
            let found = track_frame_in(&played, frame);

            (into >= blended && found != Some(wanted)).then_some((frame, found))
        })
        .collect();
    let blended_wrong: Vec<(usize, Option<i64>)> = (0..blended)
        .filter_map(|into| {
            let weight = (into + 1) as f64 / (blended + 1) as f64;
            let wanted = (LOOPED_TO as f64 + into as f64) * (1.0 - weight)
                + (LOOPED_FROM as f64 + into as f64) * weight;
            let found = track_frame_in(&played, LOOPED_TO as usize + into);

            found
                .is_none_or(|found| (found as f64 - wanted).abs() > 1.0)
                .then_some((into, found))
        })
        .collect();

    assert!(
        straight.is_empty(),
        "the song before the loop strayed at {straight:?}"
    );
    assert!(
        looped_wrong.is_empty(),
        "a pass of the loop lost or doubled frames: {:?}",
        &looped_wrong[..looped_wrong.len().min(8)]
    );
    assert!(
        blended_wrong.is_empty(),
        "the seam did not fade from where the passage ended into its start: {:?}",
        &blended_wrong[..blended_wrong.len().min(8)]
    );

    wait_for(
        &player,
        |player| {
            player.state().current.is_some_and(|track| {
                track.position >= Frames(LOOPED_FROM) && track.position <= Frames(LOOPED_TO)
            })
        },
        "the position published to stay inside the loop",
    );

    let state = player.state();

    assert_ne!(state.seeks, Seeks::default(), "no seam was told as a seek");
    assert_eq!(
        looped(&player),
        Some(Loop {
            a: Frames(LOOPED_FROM),
            b: Some(Frames(LOOPED_TO)),
        })
    );
    Ok(())
}

#[test]
fn a_loop_holds_its_passage_at_half_the_speed_with_not_a_frame_lost_or_doubled_at_the_seam()
-> Result<()> {
    let tree = Tree::new();
    let half = Speed::from_hundredths(50).expect("a speed in range");
    let each_pass = LOOP_FRAMES as f64 / half.rate();

    let heard =
        (LOOPED_TO as f64 / half.rate()) as usize + (SEAMS_MEASURED + 1) * each_pass as usize;

    let path = tree.write("track.wav", &quiet_ramp(LONGER));
    let (player, graph) = looping_player()?;

    player
        .request(Command::SetSpeed(half))?
        .wait_for(PATIENCE)?;
    player
        .request(Command::SetSpeedPitch(SpeedPitch::Tape))?
        .wait_for(PATIENCE)?;
    player.send(Command::Load {
        items: vec![track(&path, 1)],
        start_at: 0,
        autoplay: true,
    })?;
    wait_for(&player, opened, "the song to open");
    loop_from_to(&player, LOOPED_FROM, LOOPED_TO)?;
    play_until(
        &player,
        &graph,
        BLOCK_FRAMES * S24_STRIDE,
        |_, graph| graph.played.len() >= heard * S24_STRIDE,
        "four passes of the loop at half the speed to reach the graph",
    );

    let played = graph.lock().played.clone();
    let crossed = seams_crossed(&played, heard);
    let apart: Vec<f64> = crossed.windows(2).map(|pair| pair[1] - pair[0]).collect();

    assert!(
        crossed.len() >= SEAMS_MEASURED,
        "only {} seams were heard: {crossed:?}",
        crossed.len()
    );
    assert!(
        apart.iter().all(|frames| (frames - each_pass).abs() <= 1.0),
        "a pass at half the speed lasted {apart:?} frames, not {each_pass}"
    );

    wait_for(
        &player,
        |player| {
            player.state().current.is_some_and(|track| {
                track.position >= Frames(LOOPED_FROM) && track.position <= Frames(LOOPED_TO)
            })
        },
        "the position published at half the speed to stay inside the loop",
    );
    Ok(())
}

#[test]
fn a_loop_is_nudged_cleared_and_left_behind_when_the_song_changes() -> Result<()> {
    let tree = Tree::new();
    let source = pcm(24, LONGER);
    let step = Frames::from_duration(LOOP_NUDGED_BY, SampleRate::HZ_44100);
    let heard = LOOPED_TO as usize + LOOP_FRAMES;

    let first = tree.write("first.wav", &source.file);
    let second = tree.write("second.wav", &source.file);
    let (player, graph) = looping_player()?;

    player.send(Command::Load {
        items: vec![track(&first, 1), track(&second, 2)],
        start_at: 0,
        autoplay: true,
    })?;
    wait_for(&player, opened, "the song to open");
    loop_from_to(&player, LOOPED_FROM, LOOPED_TO)?;
    player
        .request(Command::Loop(LoopEdit::Nudge(
            LoopEnd::B,
            resonate_engine::Nudged::Later,
        )))?
        .wait_for(PATIENCE)?;
    player
        .request(Command::Loop(LoopEdit::Nudge(
            LoopEnd::A,
            resonate_engine::Nudged::Earlier,
        )))?
        .wait_for(PATIENCE)?;

    let nudged = looped(&player);
    let too_short = player
        .request(Command::Loop(LoopEdit::EndAt(Frames(LOOPED_FROM))))?
        .wait_for(PATIENCE);

    player
        .request(Command::Loop(LoopEdit::Clear))?
        .wait_for(PATIENCE)?;

    let cleared = looped(&player);

    play_until(
        &player,
        &graph,
        BLOCK_FRAMES * S24_STRIDE,
        |_, graph| graph.played.len() >= heard * S24_STRIDE,
        "the song to play on past where the loop ended",
    );

    let played = graph.lock().played.clone();
    let strayed = (0..heard).find(|frame| track_frame_in(&played, *frame) != Some(*frame as i64));

    loop_from_to(&player, LOOPED_TO * 2, LOOPED_TO * 3)?;

    let set_again = looped(&player);

    player.request(Command::Next)?.wait_for(PATIENCE)?;
    wait_for(
        &player,
        |player| plays(player, 2),
        "the second song to play",
    );

    assert_eq!(
        nudged,
        Some(Loop {
            a: Frames(LOOPED_FROM - step.get()),
            b: Some(Frames(LOOPED_TO + step.get())),
        })
    );
    assert!(matches!(too_short, Err(EngineError::LoopTooShort { .. })));
    assert_eq!(cleared, None);
    assert_eq!(
        strayed, None,
        "the song cleared of its loop did not play on straight"
    );
    assert!(set_again.is_some());
    assert_eq!(looped(&player), None, "the loop outlived its song");
    Ok(())
}

#[test]
fn a_seek_past_the_end_is_refused_without_ending_the_loop_it_was_past() -> Result<()> {
    let tree = Tree::new();
    let source = pcm(24, LONGER);

    let path = tree.write("track.wav", &source.file);
    let (player, _graph) = looping_player()?;

    player.send(Command::Load {
        items: vec![track(&path, 1)],
        start_at: 0,
        autoplay: true,
    })?;
    wait_for(&player, opened, "the song to open");
    loop_from_to(&player, LOOPED_FROM, LOOPED_TO)?;

    let held = looped(&player);
    let seeks = player.state().seeks;

    let refused = player
        .request(Command::Seek(Frames(LONGER as u64 + 1)))?
        .wait_for(PATIENCE);

    let after_the_refusal = (looped(&player), player.state().seeks);

    player
        .request(Command::Seek(Frames(LOOPED_TO)))?
        .wait_for(PATIENCE)?;

    assert!(
        matches!(refused, Err(EngineError::SeekOutOfRange { .. })),
        "the seek was answered {refused:?}"
    );
    assert!(held.is_some());
    assert_eq!(after_the_refusal, (held, seeks));
    assert_eq!(looped(&player), None, "a seek past B kept the loop");
    Ok(())
}

const AUDITIONED_LOOP_FROM: u64 = 20_000;
const AUDITIONED_LOOP_TO: u64 = 60_000;
const SWITCHED_THIS_FAR_BEFORE_THE_SEAM: u64 = 11_000;
const HELD_AHEAD_ACROSS_THE_SEAM: usize = 16_000;
const AUDITIONED_AT: f64 = 0.9;
const A_SEAM_FALLS_A_FRAME_BY_AT_LEAST: i32 = 500;

fn last_left_word(played: &[u8]) -> Option<i32> {
    let at = played.len().checked_sub(S24_STRIDE)?;
    Some(i32::from_le_bytes(played.get(at..at + 4)?.try_into().ok()?))
}

fn first_fall_in(played: &[u8], from: usize) -> Option<usize> {
    lefts_in_24_bits(played)
        .windows(2)
        .enumerate()
        .skip(from)
        .find(|(_, pair)| pair[0] - pair[1] > A_SEAM_FALLS_A_FRAME_BY_AT_LEAST)
        .map(|(before, _)| before + 1)
}

fn lefts_in_24_bits(played: &[u8]) -> Vec<i32> {
    played
        .as_chunks::<S24_STRIDE>()
        .0
        .iter()
        .map(|frame| i32::from_le_bytes([frame[0], frame[1], frame[2], frame[3]]))
        .collect()
}

#[test]
fn switching_a_listening_tests_arms_before_a_loops_seam_notes_the_turn_no_sooner_than_it_is_heard()
-> Result<()> {
    let tree = Tree::new();
    let path = tree.write("ramp.wav", &quiet_ramp(LONGER));
    let (player, graph) = auditioning(
        vec![sink(&[SampleRate::HZ_44100], &[SampleFormat::S24])],
        EngineConfig {
            volume: Volume::new(AUDITIONED_AT as f32).expect("a volume"),
            ..config()
        },
        &path,
    )?;
    let contest = Contest::Dithering {
        a: Dithering {
            kind: DitherKind::Triangular,
            shaping: NoiseShaping::None,
        },
        b: Dithering {
            kind: DitherKind::None,
            shaping: NoiseShaping::None,
        },
    };
    let quarter_second = RATE as usize / 4;
    let ramp_at_the_switch = (AUDITIONED_LOOP_TO - SWITCHED_THIS_FAR_BEFORE_THE_SEAM) as i32;
    let level_at_the_switch =
        (f64::from((ramp_at_the_switch - RAMP_CENTRED_ON) * RAMP_RISES_A_FRAME) * AUDITIONED_AT)
            as i32;

    pull_to(&graph, S24_STRIDE, quarter_second, "the song to play");

    let opens = graph.lock().opens;

    answered(&player, audition_of(contest, Arm::A, Lowered::NOTHING))?;

    let from = pull_until_reopened(&graph, S24_STRIDE, opens) + quarter_second;

    pull_to(&graph, S24_STRIDE, from, "arm A to be heard");
    loop_from_to(&player, AUDITIONED_LOOP_FROM, AUDITIONED_LOOP_TO)?;
    play_until(
        &player,
        &graph,
        SHORT_PULL_FRAMES * S24_STRIDE,
        |_, graph| last_left_word(&graph.played).is_some_and(|word| word >= level_at_the_switch),
        "the passage to come within reach of its seam",
    );
    wait_for_the_ring_to_hold(&player, &graph, HELD_AHEAD_ACROSS_THE_SEAM);

    let switched = graph.lock().played.len() / S24_STRIDE;
    let seeks = player.state().seeks;

    spliced_since(&player);
    answered(&player, audition_of(contest, Arm::B, Lowered::NOTHING))?;

    let spliced = spliced_since(&player);

    let deadline = Instant::now() + PATIENCE;

    while player.state().seeks == seeks {
        assert!(Instant::now() < deadline, "the loop's turn was never noted");

        let pause = {
            let mut held = graph.lock();

            held.pull(BLOCK_FRAMES * S24_STRIDE);
            held.pause_after_pulling(BLOCK_FRAMES * S24_STRIDE, AUDITIONS_PULLED_TIMES_REAL_TIME)
        };

        thread::sleep(pause);
        answered(&player, Command::SetShuffle(false))?;
    }

    let graph = graph.lock();
    let noted = graph.played.len() / S24_STRIDE;
    let heard = first_fall_in(&graph.played, switched);

    assert_eq!(spliced, 1, "the switch was not spliced in");
    assert!(
        heard.is_some_and(|heard| heard < noted),
        "the turn was noted at frame {noted} and the seam heard at {heard:?}, switched at {switched}"
    );
    Ok(())
}

#[test]
fn sing_along_toggled_again_and_again_keeps_the_song_it_was_toggled_on() -> Result<()> {
    for reshaping in [Reshaping::Refused, Reshaping::Settled] {
        let tree = Tree::new();
        let song = pcm(16, FRAMES * 200);
        let after = pcm(16, FRAMES * 200);

        let song_path = tree.write("song.wav", &song.file);
        let after_path = tree.write("after.wav", &after.file);

        let (player, graph) = reshaping_player(
            vec![sink(&[SampleRate::HZ_48000], &[SampleFormat::F32])],
            reshaping,
        )?;
        let block = BLOCK_FRAMES * frame_bytes(SampleFormat::F32);

        player.send(Command::Load {
            items: vec![track(&song_path, 1), track(&after_path, 2)],
            start_at: 0,
            autoplay: true,
        })?;
        play_until(
            &player,
            &graph,
            block,
            |player, _| playing(player),
            "the stream to open",
        );

        for turn in 0..12 {
            player.send(Command::SetSingAlong(turn % 2 == 0))?;
            play_until(
                &player,
                &graph,
                block,
                |_, _| true,
                "a pull between the toggles",
            );
        }

        answered(&player, Command::SetSingAlong(false))?;
        play_until(
            &player,
            &graph,
            block,
            |player, _| playing(player) && !player.state().sing_along.heard,
            "the song to play on unsung",
        );

        let failures: Vec<_> = player
            .events()
            .try_iter()
            .filter_map(|event| match event {
                Event::Failed { error, .. } => Some(error),
                _ => None,
            })
            .collect();

        assert_eq!(
            playing_row(&player),
            Some(MediaLocation::local(&song_path)),
            "{failures:?}"
        );
        assert!(failures.is_empty(), "{failures:?}");
    }
    Ok(())
}

#[test]
fn a_watcher_is_told_once_what_it_asked_for_stands_and_never_of_a_clock_alone() -> Result<()> {
    let (player, _graph) = player(vec![sink(&[SampleRate::HZ_44100], &[SampleFormat::S16])])?;

    player
        .request(Command::SleepUntil(Some(Until::After(A_LONG_DOZE))))?
        .wait_for(PATIENCE)?;
    wait_for(
        &player,
        |player| player.state().sleeping.is_some(),
        "the sleep timer to publish itself",
    );

    let (tell, told) = crossbeam_channel::unbounded();
    let watcher: Arc<Stirred> = Arc::new(move || {
        let _ = tell.send(());
    });

    player.stirs(&watcher);
    thread::sleep(A_SHORT_DOZE * 4);
    while told.try_recv().is_ok() {}

    assert!(told.recv_timeout(A_SHORT_DOZE * 4).is_err());

    player.send(Command::SetShuffle(true))?;

    assert!(told.recv_timeout(PATIENCE).is_ok());
    assert!(player.state().shuffle);

    drop(watcher);
    while told.try_recv().is_ok() {}
    player.send(Command::SetShuffle(false))?;
    wait_for(
        &player,
        |player| !player.state().shuffle,
        "the shuffle to be put back",
    );

    assert!(told.try_recv().is_err());
    Ok(())
}

const SONG_BYTES: usize = FRAMES * 4;
const A_SONG_AT_ITS_OWN_GAIN: i16 = HALF_SCALE / 2;
const A_SONG_AT_ITS_ALBUMS_GAIN: i16 = HALF_SCALE / 4;
const A_SONG_AT_THE_OTHER_ALBUMS_GAIN: i16 = HALF_SCALE / 8;
const HALVED_DB: &str = "-6.0206 dB";
const QUARTERED_DB: &str = "-12.0412 dB";
const EIGHTHED_DB: &str = "-18.0618 dB";

#[derive(Clone, Copy)]
struct Song {
    album: &'static str,
    number: u32,
    album_gain: &'static str,
    rate: u32,
}

const fn low_tide(number: u32) -> Song {
    Song {
        album: "Low Tide",
        number,
        album_gain: QUARTERED_DB,
        rate: RATE,
    }
}

const fn high_water(number: u32) -> Song {
    Song {
        album: "High Water",
        number,
        album_gain: EIGHTHED_DB,
        rate: RATE,
    }
}

fn syncsafe(length: usize) -> [u8; 4] {
    [21, 14, 7, 0].map(|shift| ((length >> shift) & 0x7f) as u8)
}

fn id3_frame(id: &[u8; 4], texts: &[&str]) -> Vec<u8> {
    let mut body = vec![3];

    body.extend_from_slice(texts.join("\0").as_bytes());

    let mut frame = id.to_vec();

    frame.extend_from_slice(&syncsafe(body.len()));
    frame.extend_from_slice(&[0, 0]);
    frame.extend_from_slice(&body);
    frame
}

impl Song {
    fn file(self) -> Vec<u8> {
        let number = self.number.to_string();
        let frames: Vec<u8> = [
            id3_frame(b"TALB", &[self.album]),
            id3_frame(b"TRCK", &[&number]),
            id3_frame(b"TXXX", &["REPLAYGAIN_TRACK_GAIN", HALVED_DB]),
            id3_frame(b"TXXX", &["REPLAYGAIN_ALBUM_GAIN", self.album_gain]),
        ]
        .concat();
        let mut tag = b"ID3\x04\x00\x00".to_vec();

        tag.extend_from_slice(&syncsafe(frames.len()));
        tag.extend_from_slice(&frames);

        let mut file = sixteen_bit_stereo_at(self.rate, steady(HALF_SCALE, FRAMES));

        chunk(&mut file, b"id3 ", &tag);

        let riff_length = (file.len() - 8) as u32;

        file[4..8].copy_from_slice(&riff_length.to_le_bytes());
        file
    }
}

struct Songs {
    _tree: Tree,
    items: Vec<QueueItem>,
}

fn songs(listed: &[Song]) -> Songs {
    let tree = Tree::new();
    let items = listed
        .iter()
        .zip(1..)
        .map(|(song, id)| track(&tree.write(&format!("{id}.wav"), &song.file()), id))
        .collect();

    Songs { _tree: tree, items }
}

fn levelling_by_album(replay_gain: ReplayGainMode) -> EngineConfig {
    EngineConfig {
        replay_gain,
        dither: DitherKind::None,
        ..config()
    }
}

fn levelled_player(replay_gain: ReplayGainMode) -> Result<(Player, Arc<Mutex<Graph>>)> {
    settled_over(
        vec![sink(
            &[SampleRate::HZ_44100, SampleRate::HZ_48000],
            &[SampleFormat::S16],
        )],
        Arc::new(Sources::local()),
        levelling_by_album(replay_gain),
    )
}

fn load(player: &Player, items: Vec<QueueItem>, start_at: usize) -> Result<()> {
    player.send(Command::Load {
        items,
        start_at,
        autoplay: true,
    })
}

fn pull_past_bytes(player: &Player, graph: &Arc<Mutex<Graph>>, bytes: usize) {
    play_until(
        player,
        graph,
        SHORT_PULL_FRAMES * frame_bytes(SampleFormat::S16),
        |_, graph| graph.played.len() >= bytes,
        "the graph to pull that far",
    );
}

fn level_of_each_song(graph: &Arc<Mutex<Graph>>, songs: usize) -> Vec<Vec<i16>> {
    let heard = words(&graph.lock().played);

    (0..songs)
        .map(|song| {
            let from = song * SONG_BYTES / 2;
            let mut levels: Vec<i16> = heard[from..from + SONG_BYTES / 2]
                .iter()
                .map(|word| {
                    [
                        A_SONG_AT_ITS_OWN_GAIN,
                        A_SONG_AT_ITS_ALBUMS_GAIN,
                        A_SONG_AT_THE_OTHER_ALBUMS_GAIN,
                    ]
                    .into_iter()
                    .find(|level| (i32::from(*word) - i32::from(*level)).abs() <= 1)
                    .unwrap_or(*word)
                })
                .collect();

            levels.dedup();
            levels
        })
        .collect()
}

fn levels_heard_of(listed: &[Song], start_at: usize) -> Result<Vec<Vec<i16>>> {
    let songs = songs(listed);
    let (player, graph) = levelled_player(ReplayGainMode::Auto)?;
    let heard = listed.len() - start_at;

    load(&player, songs.items.clone(), start_at)?;
    pull_past_bytes(&player, &graph, heard * SONG_BYTES);
    Ok(level_of_each_song(&graph, heard))
}

fn one_each(levels: &[i16]) -> Vec<Vec<i16>> {
    levels.iter().map(|level| vec![*level]).collect()
}

const OWN: i16 = A_SONG_AT_ITS_OWN_GAIN;
const ALBUM: i16 = A_SONG_AT_ITS_ALBUMS_GAIN;
const OTHER_ALBUM: i16 = A_SONG_AT_THE_OTHER_ALBUMS_GAIN;

#[test]
fn an_album_played_in_order_is_levelled_as_an_album_from_its_first_song_to_its_last() -> Result<()>
{
    let heard = levels_heard_of(&[low_tide(1), low_tide(2), low_tide(3)], 0)?;

    assert_eq!(heard, one_each(&[ALBUM, ALBUM, ALBUM]));
    Ok(())
}

#[test]
fn a_mixed_queue_is_levelled_song_by_song_but_where_two_songs_of_an_album_run_on() -> Result<()> {
    let heard = levels_heard_of(&[high_water(5), low_tide(1), low_tide(2), high_water(9)], 0)?;

    assert_eq!(heard, one_each(&[OWN, ALBUM, ALBUM, OWN]));
    Ok(())
}

#[test]
fn two_albums_back_to_back_are_each_levelled_at_their_own_album_gain() -> Result<()> {
    let heard = levels_heard_of(&[low_tide(1), low_tide(2), high_water(1), high_water(2)], 0)?;

    assert_eq!(heard, one_each(&[ALBUM, ALBUM, OTHER_ALBUM, OTHER_ALBUM]));
    Ok(())
}

#[test]
fn a_song_alone_in_the_queue_is_levelled_on_its_own() -> Result<()> {
    assert_eq!(levels_heard_of(&[low_tide(4)], 0)?, one_each(&[OWN]));
    Ok(())
}

#[test]
fn an_album_played_backwards_or_out_of_order_is_levelled_song_by_song() -> Result<()> {
    let heard = levels_heard_of(&[low_tide(3), low_tide(1), low_tide(4), low_tide(2)], 0)?;

    assert_eq!(heard, one_each(&[OWN, OWN, OWN, OWN]));
    Ok(())
}

#[test]
fn a_queue_entered_in_the_middle_of_an_album_is_levelled_as_the_album() -> Result<()> {
    let heard = levels_heard_of(&[high_water(7), low_tide(2), low_tide(3)], 1)?;

    assert_eq!(heard, one_each(&[ALBUM, ALBUM]));
    Ok(())
}

#[test]
fn a_shuffled_album_is_levelled_as_an_album_only_where_neighbours_stayed_together() -> Result<()> {
    let listed: Vec<Song> = (1..=6).map(low_tide).collect();

    for _ in 0..3 {
        let songs = songs(&listed);
        let (player, graph) = levelled_player(ReplayGainMode::Auto)?;

        player.send(Command::SetSmartShuffle(SmartShuffle::RANDOM))?;
        player.send(Command::SetShuffle(true))?;
        load(&player, songs.items.clone(), 0)?;
        pull_past_bytes(&player, &graph, listed.len() * SONG_BYTES);

        let numbers: Vec<u64> = player.queue().iter().map(|item| item.id.get()).collect();
        let wanted: Vec<i16> = (0..numbers.len())
            .map(|row| {
                let follows = row > 0 && numbers[row - 1] + 1 == numbers[row];
                let runs_on = numbers.get(row + 1) == Some(&(numbers[row] + 1));

                if follows || runs_on { ALBUM } else { OWN }
            })
            .collect();

        assert_eq!(
            level_of_each_song(&graph, listed.len()),
            one_each(&wanted),
            "played in the order {numbers:?}"
        );
    }
    Ok(())
}

#[test]
fn two_songs_of_an_album_whose_formats_differ_are_both_levelled_as_the_album() -> Result<()> {
    let second = Song {
        rate: 48_000,
        ..low_tide(2)
    };

    let heard = levels_heard_of(&[low_tide(1), second], 0)?;

    assert_eq!(heard, one_each(&[ALBUM, ALBUM]));
    Ok(())
}

fn levels_after_an_edit(
    listed: &[Song],
    loaded: usize,
    edit: impl FnOnce(&Songs) -> Command,
    heard: usize,
) -> Result<Vec<Vec<i16>>> {
    let songs = songs(listed);
    let (player, graph) = levelled_player(ReplayGainMode::Auto)?;

    load(&player, songs.items[..loaded].to_vec(), 0)?;
    pull_past_bytes(&player, &graph, SONG_BYTES / 8);
    player.send(edit(&songs))?;
    pull_past_bytes(&player, &graph, heard * SONG_BYTES);
    Ok(level_of_each_song(&graph, heard))
}

#[test]
fn a_song_keeps_its_album_gain_when_the_rest_of_the_album_is_taken_away_under_it() -> Result<()> {
    let heard = levels_after_an_edit(
        &[low_tide(1), low_tide(2), high_water(9)],
        3,
        |_| Command::Remove(Span::between(1, 1)),
        2,
    )?;

    assert_eq!(heard, one_each(&[ALBUM, OWN]));
    Ok(())
}

#[test]
fn a_song_settled_on_its_own_gain_keeps_it_and_the_next_of_its_album_queued_under_it_matches()
-> Result<()> {
    let heard = levels_after_an_edit(
        &[low_tide(1), low_tide(2), low_tide(3)],
        1,
        |songs| Command::Insert {
            items: songs.items[1..].to_vec(),
            at: Placement::Queued,
            play: false,
        },
        3,
    )?;

    assert_eq!(heard, one_each(&[OWN, OWN, OWN]));
    Ok(())
}

#[test]
fn switching_to_the_automatic_mode_under_an_album_levels_it_as_the_album() -> Result<()> {
    let songs = songs(&[low_tide(1), low_tide(2)]);
    let (player, graph) = levelled_player(ReplayGainMode::Track)?;

    load(&player, songs.items.clone(), 0)?;
    pull_past_bytes(&player, &graph, SONG_BYTES / 8);
    player.send(Command::SetReplayGain(ReplayGainMode::Auto))?;
    pull_past_bytes(&player, &graph, 2 * SONG_BYTES);

    let heard = level_of_each_song(&graph, 2);

    assert_eq!(heard[0].first(), Some(&OWN));
    assert_eq!(heard[0].last(), Some(&ALBUM));
    assert_eq!(heard[1], vec![ALBUM]);
    Ok(())
}

#[test]
fn what_the_automatic_mode_took_is_told_beside_the_gain() -> Result<()> {
    for (listed, wanted) in [
        (vec![low_tide(1), low_tide(2)], GainKind::Album),
        (vec![low_tide(1), high_water(2)], GainKind::Track),
    ] {
        let songs = songs(&listed);
        let (player, graph) = levelled_player(ReplayGainMode::Auto)?;

        load(&player, songs.items.clone(), 0)?;
        play_until(
            &player,
            &graph,
            BLOCK_FRAMES * frame_bytes(SampleFormat::S16),
            |player, _| player.digest().is_some(),
            "the first row to be opened",
        );

        let digest = player.digest().expect("a digest of the row playing");

        assert_eq!(digest.replay_gain_mode, ReplayGainMode::Auto);
        assert_eq!(digest.replay_gain_from, Some(wanted));
    }
    Ok(())
}

#[test]
fn a_neighbour_slow_to_say_what_it_is_holds_a_row_back_a_moment_and_no_longer() -> Result<()> {
    let source = SourceId::new("gated").expect("a lowercase name");
    let open = Arc::new(AtomicBool::new(false));
    let songs = songs(&[low_tide(1)]);

    let sources = Sources::local().and(Arc::new(Gated {
        source: source.clone(),
        bytes: low_tide(2).file(),
        open: Arc::clone(&open),
    }));
    let (player, graph) = settled_over(
        vec![sink(&[SampleRate::HZ_44100], &[SampleFormat::S16])],
        Arc::new(sources),
        levelling_by_album(ReplayGainMode::Auto),
    )?;
    let mut items = songs.items.clone();

    items.push(item_at(MediaLocation::new(source, "second.wav"), 2));

    load(&player, items, 0)?;
    pull_past_bytes(&player, &graph, SONG_BYTES / 2);

    let heard = words(&graph.lock().played[..SONG_BYTES / 2]);

    open.store(true, Ordering::Release);

    assert!(
        heard.iter().all(|word| (word - OWN).abs() <= 1),
        "the row did not play at its own gain while its neighbour was silent about itself"
    );
    Ok(())
}
