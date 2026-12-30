use std::{
    env,
    fs::{self, File},
    io::ErrorKind,
    net::{IpAddr, Ipv4Addr, SocketAddr, UdpSocket},
    os::fd::IntoRawFd,
    path::{Path, PathBuf},
    process,
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    thread,
    time::{Duration, Instant},
};

use crossbeam_channel::{Receiver, Sender, unbounded};
use parking_lot::Mutex;
use resonate_audio::{
    AudioSource, Backend, Error as SinkError, NodeName, Opener, SinkChange, SinkFormats, SinkId,
    SinkInfo, SinkResult, SinkStream, StreamClock, StreamRequest, Surveyor, Words,
};
use resonate_cast::{Finding, Searching as CastSearching};
use resonate_codec::Sources;
use resonate_core::{
    ChannelLayout, Frames, Gain, Resumable, Resumption, SampleFormat, SampleRate, Span, TrackId,
    ZoneId,
};
use resonate_engine::{Command, EngineConfig, Player, QueueItem};
use resonate_upnp::{Offering, Searching};

use crate::{
    Documents, MobilePlayer, PlaybackPreferences, Snapshot, Track,
    catalog::Catalog,
    documents::{DOCUMENT_NOT_FOUND, DOCUMENT_REFUSED, GrantedFiles, location},
    downloads::Downloads,
    features::Services,
    hinted::Hinted,
    launch::Launch,
    offering::Offered,
    output::{self, Routing},
    rendering::{Kinds, Rendering},
    sync::Syncing,
    zoning::{Engines, Playing},
};

pub(crate) const RATE: u32 = 44_100;
pub(crate) const SECONDS_A_SONG: u32 = 2;
pub(crate) const SETTLED_WITHIN: Duration = Duration::from_secs(10);
pub(crate) const LOOKED_AGAIN_AFTER: Duration = Duration::from_millis(10);
pub(crate) const FOLDER: &str = "content://test/";
pub(crate) const SONGS: [&str; 4] = ["a", "b", "c", "d"];
const LOOPBACK: IpAddr = IpAddr::V4(Ipv4Addr::LOCALHOST);
const IN_MEMORY: &str = ":memory:";

static NEXT_FOLDER: AtomicU64 = AtomicU64::new(0);

fn a_fresh_folder(named: &str) -> PathBuf {
    let folder = env::temp_dir().join(format!(
        "resonate-mobile-{named}-{}-{}",
        process::id(),
        NEXT_FOLDER.fetch_add(1, Ordering::Relaxed)
    ));

    fs::create_dir_all(&folder).expect("a test folder");
    folder
}

pub(crate) struct CatalogFile(PathBuf);

impl CatalogFile {
    pub(crate) fn new() -> Self {
        Self(a_fresh_folder("catalog"))
    }

    pub(crate) fn path(&self) -> PathBuf {
        self.0.join(crate::launch::CATALOG_FILE)
    }
}

impl Drop for CatalogFile {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

pub(crate) struct Folder {
    root: PathBuf,
    opens_held: Arc<AtomicBool>,
}

impl Folder {
    fn wait_while_opens_are_held(&self) {
        let began = Instant::now();

        while self.opens_held.load(Ordering::Acquire) && began.elapsed() < SETTLED_WITHIN {
            thread::sleep(LOOKED_AGAIN_AFTER);
        }
    }
}

impl Documents for Folder {
    fn open_document(&self, uri: String) -> i32 {
        let Some(name) = uri.strip_prefix(FOLDER) else {
            return DOCUMENT_REFUSED;
        };

        self.wait_while_opens_are_held();
        match File::open(self.root.join(name)) {
            Ok(file) => file.into_raw_fd(),
            Err(error) if error.kind() == ErrorKind::NotFound => DOCUMENT_NOT_FOUND,
            Err(_) => DOCUMENT_REFUSED,
        }
    }
}

struct Silent {
    _announces: Sender<SinkChange>,
    changes: Receiver<SinkChange>,
}

struct Nowhere;

impl Surveyor for Nowhere {
    fn enumerate_sinks(&self, _: Duration) -> SinkResult<Vec<SinkInfo>> {
        Ok(Vec::new())
    }
}

impl Opener for Nowhere {
    fn open(&self, _: &StreamRequest, _: Box<dyn AudioSource>) -> SinkResult<SinkStream> {
        Err(SinkError::NoSink)
    }
}

impl Backend for Silent {
    fn subscribe_sinks(&self) -> Receiver<SinkChange> {
        self.changes.clone()
    }

    fn surveyor(&self) -> Arc<dyn Surveyor> {
        Arc::new(Nowhere)
    }

    fn opener(&self) -> Arc<dyn Opener> {
        Arc::new(Nowhere)
    }

    fn set_device_volume(&self, _: SinkId, _: Gain) -> SinkResult<()> {
        Ok(())
    }

    fn set_device_mute(&self, _: SinkId, _: bool) -> SinkResult<()> {
        Ok(())
    }

    fn shutdown(self: Box<Self>) -> SinkResult<()> {
        Ok(())
    }
}

struct Sounding {
    _announces: Sender<SinkChange>,
    changes: Receiver<SinkChange>,
    sink: SinkId,
    rate: u32,
}

struct Heard {
    sink: SinkId,
    rate: u32,
}

fn speakers(sink: SinkId, rate: u32) -> SinkInfo {
    let rate = SampleRate::new(rate).expect("a rate");
    SinkInfo {
        id: sink,
        name: NodeName::new("test.speakers"),
        aliases: Vec::new(),
        description: "Test speakers".to_owned(),
        is_default: true,
        is_hardware: true,
        port: None,
        profile: None,
        formats: vec![SinkFormats {
            format: SampleFormat::S16,
            words: Words::offered_for(SampleFormat::S16),
            rates: vec![rate],
            channels: vec![ChannelLayout::Stereo],
        }],
        allowed_rates: vec![rate],
        current_rate: Some(rate),
    }
}

impl Surveyor for Heard {
    fn enumerate_sinks(&self, _: Duration) -> SinkResult<Vec<SinkInfo>> {
        Ok(vec![speakers(self.sink, self.rate)])
    }
}

impl Opener for Heard {
    fn open(&self, _: &StreamRequest, source: Box<dyn AudioSource>) -> SinkResult<SinkStream> {
        let (events, incoming) = unbounded();
        let held = Mutex::new((events, source));
        Ok(SinkStream::new(
            incoming,
            Arc::new(StreamClock::behind_by(Frames(0))),
            Box::new(move |_| {
                let _kept = &held;
                Ok(())
            }),
        ))
    }
}

impl Sounding {
    const fn heard(&self) -> Heard {
        Heard {
            sink: self.sink,
            rate: self.rate,
        }
    }
}

impl Backend for Sounding {
    fn subscribe_sinks(&self) -> Receiver<SinkChange> {
        self.changes.clone()
    }

    fn surveyor(&self) -> Arc<dyn Surveyor> {
        Arc::new(self.heard())
    }

    fn opener(&self) -> Arc<dyn Opener> {
        Arc::new(self.heard())
    }

    fn set_device_volume(&self, _: SinkId, _: Gain) -> SinkResult<()> {
        Ok(())
    }

    fn set_device_mute(&self, _: SinkId, _: bool) -> SinkResult<()> {
        Ok(())
    }

    fn shutdown(self: Box<Self>) -> SinkResult<()> {
        Ok(())
    }
}

struct Fixtures {
    folder: PathBuf,
    opens_held: Arc<AtomicBool>,
    documents: Arc<dyn Documents>,
    told: UdpSocket,
    offering: Offering,
}

impl Fixtures {
    fn made() -> Self {
        let folder = a_fresh_folder("queue");

        for name in SONGS {
            fs::write(folder.join(format!("{name}.wav")), silence()).expect("a song");
        }

        let opens_held = Arc::new(AtomicBool::new(false));
        let documents: Arc<dyn Documents> = Arc::new(Folder {
            root: folder.clone(),
            opens_held: Arc::clone(&opens_held),
        });
        let told =
            UdpSocket::bind(SocketAddr::new(LOOPBACK, 0)).expect("a socket told of the server");

        told.set_read_timeout(Some(LOOKED_AGAIN_AFTER))
            .expect("a read timeout");

        let offering = Offering {
            heard_on: SocketAddr::new(LOOPBACK, 0),
            told: told.local_addr().expect("the told address"),
            every: Duration::from_secs(3_600),
            serving_on: LOOPBACK,
            name: None,
        };

        Self {
            folder,
            opens_held,
            documents,
            told,
            offering,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Device {
    None,
    Speakers(u32),
}

pub(crate) struct Harness {
    pub(crate) player: Arc<MobilePlayer>,
    pub(crate) songs: Vec<Track>,
    pub(crate) folder: PathBuf,
    pub(crate) told: UdpSocket,
    opens_held: Arc<AtomicBool>,
}

impl Drop for Harness {
    fn drop(&mut self) {
        self.let_opens_through();
        self.player.offered.leave();

        if let Some(zones) = self.player.playing.take() {
            let _ = crate::zoning::shut_down(zones);
        }

        let _ = fs::remove_dir_all(&self.folder);
    }
}

impl Harness {
    pub(crate) fn new() -> Self {
        Self::over(Device::None)
    }

    pub(crate) fn sounding() -> Self {
        Self::sounding_at(RATE)
    }

    pub(crate) fn sounding_at(rate: u32) -> Self {
        Self::over(Device::Speakers(rate))
    }

    pub(crate) fn beside_renderers(searching: Searching) -> Self {
        let fast_trials = resonate_upnp::TrialPace {
            lasts_at_most: Duration::from_secs(2),
            pulled_at_least: Duration::from_millis(80),
            clock_moved_at_least: Duration::from_millis(80),
            asked_every: Duration::from_millis(15),
            settled_between: Duration::from_millis(10),
        };
        Self::beside(
            Device::Speakers(RATE),
            Rendering::resting_trying_at(searching, nothing_to_browse(), fast_trials),
            Path::new(IN_MEMORY),
        )
    }

    pub(crate) fn over_the_catalog_in(file: &CatalogFile) -> Self {
        Self::beside(Device::None, Rendering::default(), &file.path())
    }

    fn over(device: Device) -> Self {
        Self::beside(device, Rendering::default(), Path::new(IN_MEMORY))
    }

    fn beside(device: Device, rendering: Rendering, catalog: &Path) -> Self {
        let Fixtures {
            folder,
            opens_held,
            documents,
            told,
            offering,
        } = Fixtures::made();
        let catalog = Arc::new(Catalog::open(catalog).expect("a catalog"));
        let served = crate::served::Served::default();
        let files = Arc::clone(&documents);
        let together = crate::together::Together::default();

        let sources = Arc::new(
            together
                .playing_from(
                    served.sources(Sources::local().and(Arc::new(
                        GrantedFiles::new(documents, "content").expect("a granted provider"),
                    ))),
                    None,
                )
                .covered_by(Arc::new(Hinted::over(Arc::clone(&catalog)))),
        );

        let kinds = rendering.kinds();
        let engines: Box<Engines> = {
            let sources = Arc::clone(&sources);
            let kinds = kinds.clone();
            Box::new(
                move |zone: ZoneId, config: EngineConfig, _: &Arc<Routing>| {
                    engine_over(device, zone, config, Arc::clone(&sources), kinds.clone())
                },
            )
        };
        let engine = engine_over(
            device,
            ZoneId::FIRST,
            EngineConfig::default(),
            Arc::clone(&sources),
            kinds,
        )
        .expect("an engine over the backend");

        let player = Arc::new(MobilePlayer {
            playing: Playing::start(engine, Arc::new(Routing::new()), None, engines),
            catalog,
            sources,
            preferences: Mutex::new(PlaybackPreferences::default()),
            services: Services::default(),
            playlist_undo: Mutex::new(Vec::new()),
            downloads: Downloads::default(),
            syncing: Syncing::under(folder.clone()),
            enriching: crate::enrichment::Enriching::default(),
            room: crate::room::Room::under(std::env::temp_dir()),
            tagging: crate::tagging::Tagging::under(std::env::temp_dir()),
            history_spool: crate::history::Spool::under(std::env::temp_dir()),
            served: Arc::new(served),
            together,
            rendering,
            offered: Offered::on(folder.clone(), offering),
            releases: resonate_online::KeptRelease::in_folder(&folder),
        });

        player.services.files.reach_through(files);

        Self::with_songs_indexed(player, folder, told, opens_held)
    }

    pub(crate) fn launched_over(file: &CatalogFile) -> Self {
        let Fixtures {
            folder,
            opens_held,
            documents,
            told,
            offering,
        } = Fixtures::made();

        let launch = Launch {
            rendering: Rendering::default(),
            offered: Offered::on(folder.clone(), offering),
            engine: Arc::new(move |zone, config, sources, _, kinds| {
                engine_over(Device::None, zone, config, Arc::clone(sources), kinds)
            }),
            catalog: file.path(),
            beside: None,
        };
        let player = MobilePlayer::launched(
            file.0.to_str().expect("a folder named in text"),
            documents,
            launch,
        )
        .expect("a launched player");

        Self::with_songs_indexed(player, folder, told, opens_held)
    }

    fn with_songs_indexed(
        player: Arc<MobilePlayer>,
        folder: PathBuf,
        told: UdpSocket,
        opens_held: Arc<AtomicBool>,
    ) -> Self {
        let songs = SONGS
            .iter()
            .map(|name| {
                player
                    .index_document(format!("{FOLDER}{name}.wav"), format!("{name}.wav"))
                    .expect("an indexed song")
            })
            .collect();

        Self {
            player,
            songs,
            folder,
            told,
            opens_held,
        }
    }

    pub(crate) fn hold_opens(&self) {
        self.opens_held.store(true, Ordering::Release);
    }

    pub(crate) fn let_opens_through(&self) {
        self.opens_held.store(false, Ordering::Release);
    }

    pub(crate) fn ids(&self, names: &str) -> Vec<u64> {
        names.chars().map(|name| self.song(name).id).collect()
    }

    pub(crate) fn song(&self, name: char) -> &Track {
        self.songs
            .iter()
            .find(|song| song.title.starts_with(name))
            .expect("a song of that name")
    }

    pub(crate) fn resumed(&self, names: &str, row: usize, at_ms: u64) {
        let rows = self
            .ids(names)
            .into_iter()
            .map(|id| Resumable {
                location: location(&self.player.catalog.track(id).expect("a song").uri)
                    .expect("a document"),
                span: None,
                held: Some(TrackId::new(id).expect("an id")),
            })
            .collect();
        let resumption = Resumption {
            rows,
            row,
            at: Frames::from_duration(
                Duration::from_millis(at_ms),
                SampleRate::new(RATE).expect("a rate"),
            ),
            ..Resumption::default()
        };

        self.player
            .playing
            .player()
            .expect("an open player")
            .request(Command::Resume(resumption))
            .expect("a resumption sent")
            .wait_for(SETTLED_WITHIN)
            .expect("a resumption");
        self.settled(|snapshot| snapshot.current.is_some());
    }

    pub(crate) fn queued(&self) -> String {
        self.player
            .queue()
            .expect("the queue")
            .iter()
            .map(name_of)
            .collect()
    }

    pub(crate) fn arrangement(&self) -> (String, String, bool, Option<Span>) {
        let player = self.player.playing.player().expect("an open player");
        let queued = player.queued();
        let titled = |item: &QueueItem| {
            self.songs
                .iter()
                .find(|song| location(&song.uri).ok().as_ref() == Some(&item.location))
                .map_or('?', name_of)
        };

        (
            self.queued(),
            queued
                .in_list_order()
                .iter()
                .map(|item| titled(item))
                .collect(),
            player.state().shuffle,
            queued.next,
        )
    }

    pub(crate) fn queued_as(&self, names: &str) {
        let began = Instant::now();

        while self.queued() != names {
            assert!(
                began.elapsed() < SETTLED_WITHIN,
                "the queue never became {names}: {}",
                self.queued()
            );

            thread::sleep(LOOKED_AGAIN_AFTER);
        }
    }

    pub(crate) fn queue_ids(&self) -> Vec<u64> {
        self.player
            .queue()
            .expect("the queue")
            .iter()
            .map(|track| track.queue_id.expect("a queue row id"))
            .collect()
    }

    pub(crate) fn settled(&self, until: impl Fn(&Snapshot) -> bool) -> Snapshot {
        let began = Instant::now();
        loop {
            let snapshot = self.player.snapshot().expect("a snapshot");

            if until(&snapshot) {
                return snapshot;
            }

            assert!(
                began.elapsed() < SETTLED_WITHIN,
                "never settled: {snapshot:?}"
            );

            thread::sleep(LOOKED_AGAIN_AFTER);
        }
    }

    pub(crate) fn playing(&self) -> (char, u32, u64) {
        let snapshot = self.player.snapshot().expect("a snapshot");
        let current = snapshot.current.expect("a current song");

        (
            name_of(&current),
            snapshot.queue_index,
            snapshot.position_ms,
        )
    }
}

fn nothing_to_browse() -> CastSearching {
    CastSearching {
        finding: Finding::Listed(Vec::new()),
        within: Duration::from_millis(300),
        serving_on: IpAddr::V4(Ipv4Addr::LOCALHOST),
    }
}

fn engine_over(
    device: Device,
    zone: ZoneId,
    config: EngineConfig,
    sources: Arc<Sources>,
    kinds: Option<Kinds>,
) -> resonate_engine::Result<Player> {
    Player::with_sources_and_backend(config, sources, move |_| {
        let (announces, changes) = unbounded();

        let backend: Box<dyn Backend> = match device {
            Device::None => Box::new(Silent {
                _announces: announces,
                changes,
            }),
            Device::Speakers(rate) => Box::new(Sounding {
                _announces: announces,
                changes,
                sink: SinkId::new(zone.get()),
                rate,
            }),
        };
        Ok(output::beside(backend, kinds))
    })
}

pub(crate) fn name_of(track: &Track) -> char {
    track.title.chars().next().expect("a titled song")
}

pub(crate) fn silence() -> Vec<u8> {
    let channels = 2_u16;
    let bits = 16_u16;

    let block_align = channels * bits / 8;
    let data = vec![0_u8; (RATE * SECONDS_A_SONG) as usize * usize::from(block_align)];

    let mut format = Vec::new();

    format.extend_from_slice(&1_u16.to_le_bytes());
    format.extend_from_slice(&channels.to_le_bytes());
    format.extend_from_slice(&RATE.to_le_bytes());
    format.extend_from_slice(&(RATE * u32::from(block_align)).to_le_bytes());
    format.extend_from_slice(&block_align.to_le_bytes());
    format.extend_from_slice(&bits.to_le_bytes());

    let mut body = b"WAVE".to_vec();

    for (id, payload) in [(b"fmt ", &format), (b"data", &data)] {
        body.extend_from_slice(id);
        body.extend_from_slice(&(payload.len() as u32).to_le_bytes());
        body.extend_from_slice(payload);
    }

    let mut file = b"RIFF".to_vec();

    file.extend_from_slice(&(body.len() as u32).to_le_bytes());
    file.extend_from_slice(&body);
    file
}
