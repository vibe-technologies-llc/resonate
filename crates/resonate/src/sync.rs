use std::sync::Arc;
#[cfg(feature = "sync")]
use std::{
    fs::{self, File},
    path::{Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering as Atomically},
    thread,
    time::{Duration, Instant, SystemTime},
};

#[cfg(feature = "sync")]
use crossbeam_channel::{RecvTimeoutError, Sender, bounded};
#[cfg(feature = "sync")]
use parking_lot::Mutex;
use resonate_core::Switch;
#[cfg(feature = "sync")]
use resonate_core::{
    Answer, Frames, Mbid, PlaylistId, Recording, RemoteTrust, SampleRate, SharedLyricsfile,
    SharedPrint, SyncedSongs, TrackId, WholeFile, ZoneId, elapsed,
};
#[cfg(feature = "sync")]
use resonate_engine::{QueueItem, Unclaimed};
use resonate_library::Library;
#[cfg(feature = "sync")]
use resonate_library::{
    Cut, Error as LibraryError, HeldTags, PlaylistName, SongFiled, SyncedBookmark, SyncedPlaylist,
    SyncedQuery, SyncedQueryBody,
};
#[cfg(feature = "sync")]
use resonate_mpris::ZoneAsked;
#[cfg(all(feature = "sync", feature = "ui"))]
use resonate_sync::TransferState;
#[cfg(feature = "sync")]
use resonate_sync::{
    BookmarkBody, Catalog, Controlled, Controlling, DeletedEverywhere, DeviceId, FetchOutcome,
    Follow, Handoff, Held, HeldShare, LocalBookmark, LocalBookmarkId, LocalListen, LocalPlaylist,
    LocalPlaylistId, LocalQuery, Me, Mirror, Nearby, Opened, Platform, QueryBody, Refused,
    RemoteCommand, RemoteListen, RemotePlayback, RemoteRow, RemoteZone, Resumed, Server, Settings,
    SongTags, Standing, Sync, SyncDevice, SyncKey, Watched,
};

use crate::config::Config;
#[cfg(feature = "sync")]
use crate::{Error, Result, config, error::ConfigKey, words};

#[cfg(all(feature = "sync", not(windows), not(target_os = "macos")))]
const DEVICE_NAME: &str = "Linux";
#[cfg(all(feature = "sync", windows))]
const DEVICE_NAME: &str = "Windows";
#[cfg(all(feature = "sync", target_os = "macos"))]
const DEVICE_NAME: &str = "macOS";
#[cfg(all(feature = "sync", not(windows), not(target_os = "macos")))]
const THIS_PLATFORM: Platform = Platform::Linux;
#[cfg(all(feature = "sync", windows))]
const THIS_PLATFORM: Platform = Platform::Windows;
#[cfg(all(feature = "sync", target_os = "macos"))]
const THIS_PLATFORM: Platform = Platform::MacOs;
#[cfg(all(feature = "sync", any(unix, test)))]
const THE_LOCAL_DOMAIN: &str = ".local";
#[cfg(feature = "sync")]
const CONNECTED_WITHIN: Duration = Duration::from_secs(15);
#[cfg(feature = "sync")]
const TRANSFERS_LOOKED_AT_EVERY: Duration = Duration::from_millis(250);
#[cfg(feature = "sync")]
const FETCHED_AT_A_TIME: usize = 100;
#[cfg(feature = "sync")]
const LEDGER: &str = "sync.sqlite";
#[cfg(feature = "sync")]
const STAGING: &str = "sync-staging";
#[cfg(feature = "sync")]
const SYNCING_ALONE: &str = "sync.lock";

#[cfg(feature = "sync")]
const SETTINGS_LOOKED_AT_EVERY: Duration = Duration::from_secs(2);
#[cfg(feature = "sync")]
const START_TRIED_AGAIN_FIRST_AFTER: Duration = Duration::from_secs(2);
#[cfg(feature = "sync")]
const START_TRIED_AGAIN_AT_MOST_AFTER: Duration = Duration::from_secs(30);
#[cfg(feature = "sync")]
const PACE: Pace = Pace {
    looked_at_every: SETTINGS_LOOKED_AT_EVERY,
    tried_again_first_after: START_TRIED_AGAIN_FIRST_AFTER,
    tried_again_at_most_after: START_TRIED_AGAIN_AT_MOST_AFTER,
};

pub(crate) struct Syncing {
    #[cfg(feature = "sync")]
    service: Arc<Service>,
    #[cfg(feature = "sync")]
    watching: Option<Sender<()>>,
}

#[cfg(feature = "sync")]
struct Seat<T> {
    held: Mutex<Seated<T>>,
}

#[cfg(feature = "sync")]
struct Seated<T> {
    running: Option<Arc<T>>,
    left: bool,
}

#[cfg(feature = "sync")]
impl<T> Seat<T> {
    const fn empty() -> Self {
        Self {
            held: Mutex::new(Seated {
                running: None,
                left: false,
            }),
        }
    }

    fn cloned(&self) -> Option<Arc<T>> {
        self.held.lock().running.clone()
    }

    fn seated(&self, running: T) -> Option<Arc<T>> {
        let running = Arc::new(running);
        let taken = {
            let mut held = self.held.lock();

            if !held.left {
                held.running = Some(Arc::clone(&running));
            }
            !held.left
        };
        taken.then_some(running)
    }

    fn left(&self) -> Option<Arc<T>> {
        let mut held = self.held.lock();

        held.left = true;
        held.running.take()
    }
}

#[cfg(feature = "sync")]
trait Ends {
    fn end(&self);
}

#[cfg(feature = "sync")]
impl<T: Ends> Seat<T> {
    fn ended(&self) {
        if let Some(running) = self.left() {
            running.end();
        }
    }

    fn emptied(&self) {
        let running = self.held.lock().running.take();

        if let Some(running) = running {
            running.end();
        }
    }
}

#[cfg(feature = "sync")]
struct Service {
    running: Seat<Running>,
    driven: Mutex<Option<Arc<dyn Controlled>>>,
    trust: Mutex<RemoteTrust>,
    filed_as: Arc<FiledAs>,
}

#[cfg(feature = "sync")]
#[derive(Default)]
struct FiledAs {
    layout: Mutex<Option<String>>,
    changes: AtomicU64,
}

#[cfg(feature = "sync")]
impl FiledAs {
    fn told_by(&self, config: &Config) {
        let layout = config.organise_as().to_string();
        let mut held = self.layout.lock();

        if held.as_deref() != Some(layout.as_str()) {
            *held = Some(layout);
            self.changes.fetch_add(1, Atomically::AcqRel);
        }
    }

    fn layout(&self) -> Option<String> {
        self.layout.lock().clone()
    }

    fn changes(&self) -> u64 {
        self.changes.load(Atomically::Acquire)
    }
}

#[cfg(feature = "sync")]
#[derive(Clone, PartialEq, Eq)]
struct Arrangement {
    syncs: bool,
    key: Option<String>,
    server: Server,
    certificate: Option<PathBuf>,
    stun: Option<String>,
    device: Option<String>,
    follow: Follow,
    trust: RemoteTrust,
    takes_deletions: bool,
}

#[cfg(feature = "sync")]
impl Arrangement {
    fn of(config: &Config) -> Self {
        if !config.syncs() {
            return Self::off();
        }
        Self {
            syncs: true,
            key: config
                .sync_key
                .as_deref()
                .and_then(|code| SyncKey::from_code(code).ok())
                .map(|key| key.code()),
            server: server_of(config),
            certificate: config.sync_server_certificate.clone(),
            stun: config.sync_stun.clone(),
            device: config.sync_device.clone(),
            follow: follow_of(config.sync_songs),
            trust: config.sync_control.unwrap_or_default(),
            takes_deletions: config.is_on(Switch::SyncDeletionsFromOthers),
        }
    }

    fn off() -> Self {
        Self {
            syncs: false,
            key: None,
            server: Server::default(),
            certificate: None,
            stun: None,
            device: None,
            follow: Follow::default(),
            trust: RemoteTrust::default(),
            takes_deletions: Switch::SyncDeletionsFromOthers.on_unless_said(),
        }
    }
}

#[cfg(feature = "sync")]
enum Begun {
    Running(Running),
    Off,
    Busy,
}

#[cfg(feature = "sync")]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Start {
    Running,
    Off,
    Busy,
    Failed,
}

#[cfg(feature = "sync")]
impl Start {
    const fn settled(self) -> bool {
        matches!(self, Self::Running | Self::Off)
    }
}

#[cfg(feature = "sync")]
struct Arranged {
    arrangement: Arrangement,
    awaiting: Option<Config>,
}

#[cfg(feature = "sync")]
impl Arranged {
    fn after(config: Config, start: Start) -> Self {
        Self {
            arrangement: Arrangement::of(&config),
            awaiting: (!start.settled()).then_some(config),
        }
    }
}

#[cfg(feature = "sync")]
#[derive(Clone, Copy)]
struct Pace {
    looked_at_every: Duration,
    tried_again_first_after: Duration,
    tried_again_at_most_after: Duration,
}

#[cfg(feature = "sync")]
struct Retrying {
    config: Config,
    due: Instant,
    after: Duration,
}

#[cfg(feature = "sync")]
impl Retrying {
    fn first(config: Config, now: Instant, pace: Pace) -> Self {
        let after = pace
            .tried_again_first_after
            .min(pace.tried_again_at_most_after);
        Self {
            config,
            due: now + after,
            after,
        }
    }

    fn again(self, config: Config, now: Instant, pace: Pace) -> Self {
        let after = self
            .after
            .saturating_mul(2)
            .min(pace.tried_again_at_most_after);
        Self {
            config,
            due: now + after,
            after,
        }
    }
}

#[cfg(feature = "sync")]
struct Following {
    arranged: Arrangement,
    retrying: Option<Retrying>,
}

#[cfg(feature = "sync")]
impl Following {
    fn from(arranged: Arranged, now: Instant, pace: Pace) -> Self {
        Self {
            arranged: arranged.arrangement,
            retrying: arranged
                .awaiting
                .map(|config| Retrying::first(config, now, pace)),
        }
    }

    fn due(&self, now: Instant) -> Option<Config> {
        self.retrying
            .as_ref()
            .filter(|retrying| now >= retrying.due)
            .map(|retrying| retrying.config.clone())
    }

    fn tried_again(&mut self, arranged: Arranged, now: Instant, pace: Pace) {
        self.arranged = arranged.arrangement;
        self.retrying = match (self.retrying.take(), arranged.awaiting) {
            (Some(before), Some(config)) => Some(before.again(config, now, pace)),
            (None, Some(config)) => Some(Retrying::first(config, now, pace)),
            (_, None) => None,
        };
    }

    fn read(&mut self, config: Config) {
        if let Some(retrying) = self.retrying.as_mut() {
            retrying.config = config;
        }
    }
}

#[cfg(feature = "sync")]
impl Service {
    #[cfg(feature = "ui")]
    fn with<Answer>(&self, absent: Answer, ask: impl FnOnce(&Running) -> Answer) -> Answer {
        let running = self.running.cloned();
        running.as_deref().map_or(absent, ask)
    }

    fn arranged(
        &self,
        config: &Config,
        settings: Option<&Path>,
        library: &Arc<Library>,
    ) -> Arranged {
        let mut config = config.clone();

        let trust = Arrangement::of(&config).trust;

        self.running.emptied();

        *self.trust.lock() = trust;
        self.filed_as.told_by(&config);

        let filed_as = Arc::clone(&self.filed_as);
        let follow = follow_of(config.sync_songs);

        let start = match started(&mut config, settings, library, follow, filed_as) {
            Ok(Begun::Running(running)) => {
                if let Some(driven) = self.driven.lock().clone() {
                    running.sync.control_with(driven, trust);
                }

                if self.running.seated(running).is_none() {
                    tracing::debug!("sync was left while it started, so the run is let go");
                }
                Start::Running
            }

            Ok(Begun::Off) => Start::Off,
            Ok(Begun::Busy) => Start::Busy,

            Err(error) => {
                tracing::warn!(%error, "devices are not synchronised, so the start is tried again");
                Start::Failed
            }
        };
        Arranged::after(config, start)
    }
}

#[cfg(feature = "sync")]
fn modified(path: &Path) -> Option<SystemTime> {
    fs::metadata(path).and_then(|held| held.modified()).ok()
}

#[cfg(feature = "sync")]
struct Settling {
    read_at: Option<SystemTime>,
    moved_to: Option<Option<SystemTime>>,
}

#[cfg(feature = "sync")]
impl Settling {
    fn from(read_at: Option<SystemTime>) -> Self {
        Self {
            read_at,
            moved_to: None,
        }
    }

    fn settled_at(&mut self, stamp: Option<SystemTime>) -> bool {
        if stamp == self.read_at {
            self.moved_to = None;
            return false;
        }

        if self.moved_to != Some(stamp) {
            self.moved_to = Some(stamp);
            return false;
        }

        self.read_at = stamp;
        self.moved_to = None;
        true
    }
}

#[cfg(feature = "sync")]
fn read_once_settled(settings: &Path, stamps: &mut Settling) -> Option<Config> {
    if !stamps.settled_at(modified(settings)) {
        return None;
    }
    config::load(Some(settings))
        .inspect_err(|error| {
            tracing::warn!(
                %error,
                "the sync settings went unread, so the ones held are kept"
            );
        })
        .ok()
}

#[cfg(feature = "sync")]
fn watching(
    settings: Option<PathBuf>,
    seen: Option<SystemTime>,
    arranged: Arranged,
    pace: Pace,
    filed_as: Arc<FiledAs>,
    mut arrange: impl FnMut(&Config) -> Arranged + Send + 'static,
) -> Option<Sender<()>> {
    let (stop, stopped) = bounded(1);
    let started = thread::Builder::new()
        .name("resonate-sync-settings".to_owned())
        .spawn(move || {
            let mut stamps = Settling::from(seen);
            let mut following = Following::from(arranged, Instant::now(), pace);
            loop {
                match stopped.recv_timeout(pace.looked_at_every) {
                    Err(RecvTimeoutError::Timeout) => {}
                    Ok(()) | Err(RecvTimeoutError::Disconnected) => return,
                }

                let read = settings
                    .as_deref()
                    .and_then(|settings| read_once_settled(settings, &mut stamps));

                if let Some(config) = read {
                    if Arrangement::of(&config) != following.arranged {
                        following = Following::from(arrange(&config), Instant::now(), pace);
                        continue;
                    }

                    filed_as.told_by(&config);
                    following.read(config);
                }

                if let Some(config) = following.due(Instant::now()) {
                    let arranged = arrange(&config);

                    following.tried_again(arranged, Instant::now(), pace);
                }
            }
        });
    match started {
        Ok(_) => Some(stop),

        Err(error) => {
            tracing::warn!(%error, "no thread could be started to follow the sync settings");
            None
        }
    }
}

#[cfg(feature = "sync")]
struct Running {
    sync: Sync,
    #[cfg(feature = "ui")]
    library: Arc<Library>,
    #[cfg(feature = "ui")]
    handed_off: parking_lot::Mutex<Option<(Instant, Vec<Handoff>)>>,
    alone: Mutex<Option<File>>,
}

#[cfg(feature = "sync")]
impl Ends for Running {
    fn end(&self) {
        self.sync.stop();
        drop(self.alone.lock().take());
    }
}

#[cfg(feature = "sync")]
struct Catalogued {
    library: Arc<Library>,
    filed_as: Arc<FiledAs>,
    takes_deletions: bool,
}

impl Syncing {
    pub(crate) fn leave(self) {
        #[cfg(feature = "sync")]
        {
            if let Some(watching) = self.watching {
                let _ = watching.try_send(());
            }

            self.service.running.ended();
        }
    }

    #[cfg(feature = "sync")]
    pub(crate) fn drive(&self, driven: resonate_driven::Driven) {
        let driven = Arc::new(driven) as Arc<dyn Controlled>;

        *self.service.driven.lock() = Some(Arc::clone(&driven));

        let trust = *self.service.trust.lock();

        if let Some(running) = self.service.running.cloned() {
            running.sync.control_with(driven, trust);
        }
    }

    #[cfg(all(feature = "sync", feature = "ui"))]
    pub(crate) fn for_the_window(&self) -> Option<Arc<dyn resonate_ui::Syncing>> {
        Some(Arc::clone(&self.service) as Arc<dyn resonate_ui::Syncing>)
    }

    #[cfg(all(not(feature = "sync"), feature = "ui"))]
    pub(crate) fn for_the_window(&self) -> Option<Arc<dyn resonate_ui::Syncing>> {
        None
    }
}

#[cfg(feature = "sync")]
pub(crate) fn start(config: &Config, settings: Option<&Path>, library: &Arc<Library>) -> Syncing {
    let seen = settings.and_then(modified);
    let service = Arc::new(Service {
        running: Seat::empty(),
        driven: Mutex::new(None),
        trust: Mutex::new(RemoteTrust::default()),
        filed_as: Arc::default(),
    });
    let arranged = service.arranged(config, settings, library);

    #[cfg(feature = "online")]
    {
        let reached = Arc::downgrade(&service);
        let asked = crate::musicbrainz::AskedOfDevices(move |reach: &mut dyn FnMut(&Sync)| {
            let running = reached
                .upgrade()
                .and_then(|service| service.running.cloned());

            if let Some(running) = running {
                reach(&running.sync);
            }
        });

        crate::musicbrainz::consulting_through(Some(Arc::new(
            resonate_musicbrainz::Consulting::new(asked),
        )));
    }

    let followed = settings.is_some() || arranged.awaiting.is_some();
    let watching = followed
        .then(|| {
            let service = Arc::clone(&service);
            let library = Arc::clone(library);
            let own = settings.map(Path::to_path_buf);
            let filed_as = Arc::clone(&service.filed_as);
            watching(own.clone(), seen, arranged, PACE, filed_as, move |config| {
                service.arranged(config, own.as_deref(), &library)
            })
        })
        .flatten();

    Syncing { service, watching }
}

#[cfg(not(feature = "sync"))]
pub(crate) fn start(
    config: &Config,
    _settings: Option<&std::path::Path>,
    _library: &Arc<Library>,
) -> Syncing {
    if config.switches.said(Switch::Sync) == Some(true) || config.sync_key.is_some() {
        tracing::warn!("this build carries no device sync, so nothing is synchronised");
    }
    Syncing {}
}

#[cfg(feature = "sync")]
type Answered<T> = std::result::Result<T, Refused>;

#[cfg(feature = "sync")]
fn follow_of(songs: Option<SyncedSongs>) -> Follow {
    let songs = songs.unwrap_or_default();
    Follow {
        favourites: songs.favourites,
        playlists: songs.playlists,
        everything: songs.everything,
    }
}

#[cfg(feature = "sync")]
fn started(
    config: &mut Config,
    settings: Option<&Path>,
    library: &Arc<Library>,
    follow: Follow,
    filed_as: Arc<FiledAs>,
) -> Result<Begun> {
    if !config.syncs() {
        return Ok(Begun::Off);
    }

    let Some(alone) = alone()? else {
        tracing::debug!("another Resonate synchronises this catalog");
        return Ok(Begun::Busy);
    };
    let key = key_of(config, settings)?;
    let folder = config::private_data_dir()?;
    let ledger = folder.join(LEDGER);

    config::private_store(&ledger)?;

    let settings = Settings {
        server: server_of(config),
        trusted: config.sync_server_certificate.clone(),
        stun: config.sync_stun.clone(),
        key,
        me: Me::called(
            config.sync_device.as_deref().unwrap_or_default(),
            &host_name(),
            THIS_PLATFORM,
            DEVICE_NAME,
        ),
        follow,
        ledger,
        staging: folder.join(STAGING),
        transfers_allowed: true,
        relay_only: false,
        nearby: Some(Nearby::on_the_network()),
    };
    let catalog = Arc::new(Catalogued {
        library: Arc::clone(library),
        filed_as,
        takes_deletions: config.is_on(Switch::SyncDeletionsFromOthers),
    });

    #[cfg(feature = "online")]
    let consulted = crate::musicbrainz::ConsultedHere::of(config);
    let sync = Sync::start(settings, catalog).map_err(Error::Sync)?;

    #[cfg(feature = "online")]
    sync.consult_with(consulted);
    Ok(Begun::Running(Running {
        sync,
        #[cfg(feature = "ui")]
        library: Arc::clone(library),
        #[cfg(feature = "ui")]
        handed_off: parking_lot::Mutex::new(None),
        alone: Mutex::new(Some(alone)),
    }))
}

#[cfg(feature = "sync")]
pub(crate) fn server_of(config: &Config) -> Server {
    if config.is_on(Switch::SyncNearbyOnly) {
        return Server::Nowhere;
    }
    config
        .sync_server
        .clone()
        .map_or(Server::Hosted, Server::At)
}

#[cfg(all(feature = "sync", feature = "ui"))]
pub(crate) fn code_reader() -> Option<fn(&str) -> bool> {
    Some(|code| SyncKey::from_code(code).is_ok())
}

#[cfg(all(not(feature = "sync"), feature = "ui"))]
pub(crate) fn code_reader() -> Option<fn(&str) -> bool> {
    None
}

#[cfg(feature = "sync")]
fn alone() -> Result<Option<File>> {
    alone_in(&config::private_data_dir()?)
}

#[cfg(feature = "sync")]
fn alone_in(folder: &Path) -> Result<Option<File>> {
    let path = folder.join(SYNCING_ALONE);
    let file = File::options()
        .create(true)
        .truncate(false)
        .write(true)
        .open(&path)
        .map_err(|source| Error::SyncLock {
            path: path.clone(),
            source,
        })?;
    match file.try_lock() {
        Ok(()) => Ok(Some(file)),
        Err(fs::TryLockError::WouldBlock) => Ok(None),
        Err(fs::TryLockError::Error(source)) => Err(Error::SyncLock { path, source }),
    }
}

#[cfg(feature = "sync")]
fn key_of(config: &mut Config, settings: Option<&Path>) -> Result<SyncKey> {
    if let Some(code) = &config.sync_key {
        return SyncKey::from_code(code).map_err(Error::Sync);
    }

    let key = SyncKey::minted().map_err(Error::Sync)?;

    if let Some(settings) = settings {
        config::store(settings, ConfigKey::SyncKey, key.code())?;
    }

    config.sync_key = Some(key.code());
    Ok(key)
}

#[cfg(feature = "sync")]
fn local(playlist: SyncedPlaylist) -> LocalPlaylist {
    LocalPlaylist {
        at: LocalPlaylistId {
            id: playlist.id.get().cast_signed(),
            created: playlist.created,
        },
        name: playlist.name,
        entries: playlist.entries,
    }
}

#[cfg(feature = "sync")]
fn local_query(query: SyncedQuery) -> LocalQuery {
    LocalQuery {
        at: LocalPlaylistId {
            id: query.id.get().cast_signed(),
            created: query.created,
        },
        body: QueryBody {
            name: query.body.name,
            text: query.body.text,
            sort: query.body.sort,
            reading: query.body.reading,
            rows: query.body.rows,
        },
    }
}

#[cfg(feature = "sync")]
fn local_bookmark(bookmark: SyncedBookmark) -> LocalBookmark {
    LocalBookmark {
        at: LocalBookmarkId {
            id: bookmark.id.get(),
            made: bookmark.made,
        },
        song: bookmark.track.get().cast_signed(),
        body: BookmarkBody {
            recording: bookmark.recording,
            length: bookmark.length,
            at: bookmark.at,
            name: bookmark.name,
        },
    }
}

#[cfg(feature = "sync")]
fn refused(error: &LibraryError) -> Refused {
    tracing::warn!(%error, "the catalog could not answer the sync");
    Refused::Unavailable
}

#[cfg(feature = "sync")]
fn playlist_id(at: LocalPlaylistId) -> Answered<PlaylistId> {
    PlaylistId::new(at.id.cast_unsigned()).map_err(|_| Refused::NotHere)
}

#[cfg(feature = "sync")]
impl Catalog for Catalogued {
    fn playlists(&self) -> Answered<Vec<LocalPlaylist>> {
        self.library
            .synced_playlists()
            .map(|playlists| playlists.into_iter().map(local).collect())
            .map_err(|error| refused(&error))
    }

    fn write_playlist(
        &self,
        at: Option<LocalPlaylistId>,
        name: &str,
        entries: &[Recording],
    ) -> Answered<LocalPlaylist> {
        let at = at
            .map(|at| playlist_id(at).map(|id| (id, at.created)))
            .transpose()?;
        self.library
            .write_synced_playlist(at, name, entries)
            .map(local)
            .map_err(|error| refused(&error))
    }

    fn remove_playlist(&self, at: LocalPlaylistId) -> Answered<()> {
        self.library
            .remove_synced_playlist(playlist_id(at)?, at.created)
            .map(drop)
            .map_err(|error| refused(&error))
    }

    fn keeps_queries(&self) -> bool {
        true
    }

    fn queries(&self) -> Answered<Vec<LocalQuery>> {
        self.library
            .synced_queries()
            .map(|queries| queries.into_iter().map(local_query).collect())
            .map_err(|error| refused(&error))
    }

    fn write_query(&self, at: Option<LocalPlaylistId>, body: &QueryBody) -> Answered<LocalQuery> {
        let at = at
            .map(|at| playlist_id(at).map(|id| (id, at.created)))
            .transpose()?;
        let body = SyncedQueryBody {
            name: body.name.clone(),
            text: body.text.clone(),
            sort: body.sort,
            reading: body.reading,
            rows: body.rows,
        };
        self.library
            .write_synced_query(at, &body)
            .map_err(|error| refused(&error))?
            .map(local_query)
            .ok_or(Refused::Unwritable)
    }

    fn bookmarks(&self) -> Answered<Vec<LocalBookmark>> {
        self.library
            .synced_bookmarks()
            .map(|bookmarks| bookmarks.into_iter().map(local_bookmark).collect())
            .map_err(|error| refused(&error))
    }

    fn take_bookmark(&self, body: &BookmarkBody) -> Answered<Option<LocalBookmark>> {
        self.library
            .take_synced_bookmark(&body.recording, body.length, body.at, body.name.as_deref())
            .map(|taken| taken.map(local_bookmark))
            .map_err(|error| refused(&error))
    }

    fn rename_bookmark(&self, at: LocalBookmarkId, name: Option<&str>) -> Answered<()> {
        self.library
            .rename_synced_bookmark(at.id, at.made, name)
            .map(drop)
            .map_err(|error| refused(&error))
    }

    fn forget_bookmark(&self, at: LocalBookmarkId) -> Answered<()> {
        self.library
            .forget_synced_bookmark(at.id, at.made)
            .map(drop)
            .map_err(|error| refused(&error))
    }

    fn song_stands(&self, song: i64) -> Answered<bool> {
        let Ok(track) = TrackId::new(song.cast_unsigned()) else {
            return Ok(false);
        };
        self.library
            .track_stands(track)
            .map_err(|error| refused(&error))
    }

    fn favourites(&self) -> Answered<Vec<Recording>> {
        self.library
            .favoured_recordings()
            .map_err(|error| refused(&error))
    }

    fn favour(&self, recording: &Recording, favoured: bool) -> Answered<bool> {
        self.library
            .favour_recording(recording, favoured)
            .map_err(|error| refused(&error))
    }

    fn listens_after(&self, mark: u64, most: usize) -> Answered<Vec<LocalListen>> {
        self.library
            .listens_to_sync(mark, most)
            .map(|listens| {
                listens
                    .into_iter()
                    .map(|listen| LocalListen {
                        id: listen.id,
                        recording: listen.recording,
                        at: listen.at,
                        heard: listen.heard,
                    })
                    .collect()
            })
            .map_err(|error| refused(&error))
    }

    fn credit(&self, listen: &RemoteListen) -> Answered<bool> {
        self.library
            .credit_listen_elsewhere(
                &listen.recording,
                listen.from.0.as_slice(),
                listen.id,
                listen.at,
                listen.heard,
            )
            .map_err(|error| refused(&error))
    }

    fn resumption(&self) -> Answered<Option<Resumed>> {
        let Some(resumption) = self.library.resumption().map_err(|error| refused(&error))? else {
            return Ok(None);
        };
        let playing = resumption.landing();
        let order = resumption.in_play_order();

        let window = Resumed::window_around(playing, order.len());
        let mut rows = Vec::new();
        let mut at = None;
        let mut playing_named = false;

        for place in window {
            let Some(resumable) = order
                .get(place)
                .and_then(|loaded| resumption.rows.get(*loaded))
            else {
                continue;
            };
            let recording = self
                .library
                .recording_at(&resumable.location, resumable.span)
                .map_err(|error| refused(&error))?;

            if let Some(recording) = recording {
                if place >= playing && at.is_none() {
                    at = Some(rows.len());
                    playing_named = place == playing;
                }

                rows.push(recording);
            }
        }

        let at = at.unwrap_or(rows.len());
        let heard = order
            .get(playing)
            .and_then(|loaded| resumption.rows.get(*loaded));
        let position = heard
            .and_then(|resumable| resumable.location.as_path().map(Path::to_path_buf))
            .and_then(|path| {
                let span = heard.and_then(|row| row.span);
                self.library.track_at(&path, span).ok().flatten()
            })
            .filter(|_| playing_named)
            .map(|track| resumption.at.to_duration(track.spec.rate))
            .unwrap_or_default();
        Ok(Some(Resumed {
            rows,
            at: u32::try_from(at).unwrap_or(u32::MAX),
            position,
            playing: false,
        }))
    }

    fn holds(&self, recording: &Recording) -> Answered<bool> {
        self.library
            .holds_recording(recording)
            .map_err(|error| refused(&error))
    }

    fn deleted_here(&self, recording: &Recording) -> Answered<bool> {
        self.library
            .deleted_recording(recording)
            .map_err(|error| refused(&error))
    }

    fn forgive_deletion(&self, recording: &Recording) -> Answered<()> {
        self.library
            .forgive_deleted_recording(recording)
            .map_err(|error| refused(&error))
    }

    fn forgive_deletions(&self) -> Answered<()> {
        self.library
            .forgive_deleted_recordings()
            .map_err(|error| refused(&error))
    }

    fn deleted_everywhere(&self) -> Answered<Vec<DeletedEverywhere>> {
        self.library
            .deleted_everywhere_to_tell()
            .map(|waiting| {
                waiting
                    .into_iter()
                    .map(|told| DeletedEverywhere {
                        id: told.id,
                        recording: told.recording,
                        at: told.at,
                    })
                    .collect()
            })
            .map_err(|error| refused(&error))
    }

    fn deletions_told(&self, told: &[i64]) -> Answered<()> {
        self.library
            .deletions_told(told)
            .map_err(|error| refused(&error))
    }

    fn takes_deletions(&self) -> bool {
        self.takes_deletions
    }

    fn take_deletion(&self, recording: &Recording, before: i64) -> Answered<u64> {
        self.library
            .take_deletion(recording, before)
            .map(|deleted| deleted.tracks)
            .map_err(|error| refused(&error))
    }

    fn added_by_hand_since(&self, recording: &Recording, since: i64) -> Answered<bool> {
        self.library
            .added_by_hand_since(recording, since)
            .map_err(|error| refused(&error))
    }

    fn held_as(&self, recording: &Recording) -> Answered<Option<Recording>> {
        self.library
            .held_as(recording)
            .map_err(|error| refused(&error))
    }

    fn holdings(&self) -> Answered<Vec<Held>> {
        self.library
            .held_songs()
            .map(|songs| {
                songs
                    .into_iter()
                    .map(|song| Held {
                        extension: song.extension,
                        recording: song.recording,
                        size: song.size,
                    })
                    .collect()
            })
            .map_err(|error| refused(&error))
    }

    fn open(&self, recording: &Recording) -> Answered<Option<Opened>> {
        let cut = self
            .library
            .resolve_recording(recording)
            .map_err(|error| refused(&error))?;
        let Some(path) = cut
            .filter(|cut| cut.span.is_none())
            .and_then(|cut| cut.location.as_path().map(Path::to_path_buf))
        else {
            return Ok(None);
        };
        let opened = self
            .library
            .open_song(&path)
            .map_err(|error| refused(&error))?;

        Ok(opened.map(|song| Opened {
            size: song.size,
            extension: song.extension.clone(),
            reader: Box::new(song),
        }))
    }

    fn tags(&self, recording: &Recording) -> Answered<SongTags> {
        let Some(path) = self
            .library
            .resolve_recording(recording)
            .map_err(|error| refused(&error))?
            .filter(|cut| cut.span.is_none())
            .and_then(|cut| cut.location.as_path().map(Path::to_path_buf))
        else {
            return Ok(SongTags::default());
        };
        let held = self
            .library
            .song_tags(&path)
            .map_err(|error| refused(&error))?;

        Ok(SongTags {
            album_artist: held.album_artist,
            date: held.date,
            track_number: held.track_number,
            track_total: held.track_total,
            disc_number: held.disc_number,
            disc_total: held.disc_total,
            compilation: held.compilation,
        })
    }

    fn land(
        &self,
        recording: &Recording,
        tags: &SongTags,
        extension: &str,
        staged: &Path,
    ) -> Answered<bool> {
        let mut file = File::open(staged).map_err(|_| Refused::Unwritable)?;
        let passed_on = HeldTags {
            album_artist: tags.album_artist.clone(),
            date: tags.date.clone(),
            track_number: tags.track_number,
            track_total: tags.track_total,
            disc_number: tags.disc_number,
            disc_total: tags.disc_total,
            compilation: tags.compilation,
        };
        match self
            .library
            .file_song_from_elsewhere(recording, &passed_on, extension, &mut file)
        {
            Ok(SongFiled::Filed(_) | SongFiled::Vaulted(_)) => Ok(true),
            Ok(SongFiled::Refused) => Ok(false),

            Ok(SongFiled::Nowhere) => {
                tracing::warn!(
                    "a song from another device has nowhere to land: set music-folder to the \
                     folder songs are filed in, or open a vault"
                );
                Err(Refused::Unwritable)
            }

            Err(error) => Err(refused(&error)),
        }
    }

    fn takes_answers(&self) -> bool {
        true
    }

    fn answers_after(
        &self,
        mark: resonate_core::AnswersMark,
        most: usize,
    ) -> Answered<Vec<resonate_core::Answered>> {
        self.library
            .answers_to_share(mark, most)
            .map_err(|error| refused(&error))
    }

    fn take_answer(&self, recording: &Recording, answer: &Answer) -> Answered<bool> {
        self.library
            .take_shared_answer(recording, answer)
            .map_err(|error| refused(&error))
    }

    fn covers_wanted(&self, most: usize) -> Answered<Vec<Mbid>> {
        self.library
            .covers_wanted(most)
            .map_err(|error| refused(&error))
    }

    fn cover(&self, release: &Mbid) -> Answered<Option<Vec<u8>>> {
        self.library
            .cover_to_share(release)
            .map(|art| art.map(|art| art.bytes))
            .map_err(|error| refused(&error))
    }

    fn take_cover(&self, release: &Mbid, picture: &[u8]) -> Answered<bool> {
        self.library
            .take_shared_cover(release, picture)
            .map_err(|error| refused(&error))
    }

    fn lyricsfiles_wanted(&self, skip: usize, most: usize) -> Answered<Vec<Recording>> {
        self.library
            .lyricsfiles_wanted(skip, most)
            .map_err(|error| refused(&error))
    }

    fn lyricsfile(&self, recording: &Recording) -> Answered<Option<SharedLyricsfile>> {
        self.library
            .lyricsfile_to_share(recording)
            .map_err(|error| refused(&error))
    }

    fn take_lyricsfile(
        &self,
        recording: &Recording,
        lyricsfile: &SharedLyricsfile,
    ) -> Answered<bool> {
        self.library
            .take_shared_lyricsfile(recording, lyricsfile)
            .map_err(|error| refused(&error))
    }

    fn prints_wanted(&self, skip: usize, most: usize) -> Answered<Vec<WholeFile>> {
        self.library
            .prints_wanted(skip, most)
            .map_err(|error| refused(&error))
    }

    fn print(&self, file: WholeFile) -> Answered<Option<SharedPrint>> {
        self.library
            .print_to_share(file)
            .map_err(|error| refused(&error))
    }

    fn take_print(&self, file: WholeFile, print: &SharedPrint) -> Answered<bool> {
        self.library
            .take_shared_print(file, print)
            .map_err(|error| refused(&error))
    }

    fn hides_as_shared(&self, at: LocalPlaylistId) -> Answered<bool> {
        crate::together::hides_as_shared(&self.library, at)
    }

    fn shares_here(&self) -> Answered<Option<Vec<HeldShare>>> {
        Ok(crate::together::shares_here())
    }

    fn take_share(&self, share: &HeldShare, _taking_over: Option<LocalPlaylistId>) -> Answered<()> {
        if let Some(shared) = crate::together::running() {
            shared.adopt(share.clone());
        }
        Ok(())
    }

    fn drop_share(&self, code: &str) -> Answered<()> {
        if let Some(shared) = crate::together::running() {
            shared.drop_code(code.to_owned());
        }
        Ok(())
    }

    fn organise_layout(&self) -> Option<String> {
        self.filed_as.layout()
    }

    fn revision(&self) -> u64 {
        self.library
            .catalog_revision()
            .wrapping_add(self.filed_as.changes())
    }
}

#[cfg(feature = "sync")]
pub(crate) enum Asked<'a> {
    Standing,
    Join(&'a str),
    Leave,
    Forget(&'a str),
    Fetch {
        playlist: &'a str,
        from: &'a str,
    },
    Handoff {
        from: &'a str,
    },
    Control {
        device: &'a str,
        zone: Option<ZoneAsked>,
        command: Option<RemoteCommand>,
    },
}

#[cfg(feature = "sync")]
pub(crate) fn asked(
    config: &Config,
    settings: &Path,
    library: Option<Arc<Library>>,
    asked: Asked<'_>,
) -> Result<Option<Handed>> {
    match asked {
        Asked::Join(code) => {
            let key = SyncKey::from_code(code).map_err(Error::Sync)?;

            config::store(settings, ConfigKey::SyncKey, key.code())?;
            said!("{}", words::sync::joins(key.code()));
            Ok(None)
        }

        Asked::Leave => {
            config::clear(settings, ConfigKey::SyncKey)?;
            said!("{}", words::sync::left());
            Ok(None)
        }

        Asked::Forget(name) => {
            let library = library.ok_or(Error::SyncOff)?;
            let running = running(config, settings, &library)?;
            let sync = &running.sync;
            let _ = connected(sync);
            let device = device_named(sync, name)?;

            if device.online {
                return Err(Error::SyncDeviceOnline(name.into()));
            }

            sync.forget(device.id).map_err(Error::Sync)?;
            said!("{}", words::sync::forgotten(device.name.as_str()));
            Ok(None)
        }

        Asked::Standing => {
            let library = library.ok_or(Error::SyncOff)?;
            let running = running(config, settings, &library)?;
            let sync = &running.sync;

            said!("{}\t{}", words::sync::pairing_code(), sync.code());

            let server = words::sync::server();

            match server_of(config) {
                Server::Nowhere => said!("{server}\t{}", words::sync::no_server()),
                Server::At(at) => said!("{server}\t{at}"),
                Server::Hosted => said!("{server}\t{}", resonate_sync::HOSTED_SERVER),
            }

            let standing = connected(sync);

            said!("{}\t{}", words::sync::standing(), standing_of(standing));

            for device in sync.shown().devices {
                let reached = match (device.nearby, device.online) {
                    (true, _) => words::sync::on_this_network(),
                    (false, true) => words::sync::online(),
                    (false, false) => words::sync::away(),
                };

                said!(
                    "{}\t{}",
                    device.name,
                    if device.this {
                        words::sync::this_device(reached)
                    } else {
                        reached.to_owned()
                    }
                );
            }
            Ok(None)
        }

        Asked::Fetch { playlist, from } => {
            let library = library.ok_or(Error::SyncOff)?;
            let held = library
                .playlist_named(playlist)?
                .ok_or_else(|| Error::NoSuchPlaylist(PlaylistName::new(playlist)))?;
            let running = running(config, settings, &library)?;
            let sync = &running.sync;
            let standing = connected(sync);
            let device = device_named(sync, from)?;

            if standing != Standing::Connected && !device.nearby {
                return Err(Error::SyncUnreachable);
            }

            let created = library
                .synced_playlists()?
                .into_iter()
                .find(|synced| synced.id == held.id)
                .map(|synced| synced.created)
                .ok_or_else(|| Error::NoSuchPlaylist(PlaylistName::new(playlist)))?;
            let missing = sync
                .missing_from(LocalPlaylistId {
                    id: held.id.get().cast_signed(),
                    created,
                })
                .map_err(Error::Sync)?;

            if missing.is_empty() {
                said!("{}", words::sync::LacksNothing { from, playlist }.said());
                return Ok(None);
            }

            let outcomes = fetched_in_batches(&missing, |batch| {
                sync.ask_to_fetch(batch, device.id).outcomes()
            });

            said!("{}", came_from_said(from, &outcomes, missing.len()));

            for line in unarrived_lines(&outcomes, from) {
                said!("{line}");
            }
            Ok(None)
        }

        Asked::Handoff { from } => {
            let library = library.ok_or(Error::SyncOff)?;
            let running = running(config, settings, &library)?;
            let sync = &running.sync;
            let _ = connected(sync);
            let device = device_named(sync, from)?;

            let handoff = sync
                .handoffs()
                .map_err(Error::Sync)?
                .into_iter()
                .find(|handoff| handoff.device == device.id)
                .ok_or_else(|| Error::NothingHandedOff(from.into()))?;
            Ok(Some(handed_off(&library, &handoff)?))
        }

        Asked::Control {
            device,
            zone,
            command,
        } => {
            let library = library.ok_or(Error::SyncOff)?;
            let running = running(config, settings, &library)?;

            controlled(&running.sync, device, zone.as_ref(), command)?;
            Ok(None)
        }
    }
}

#[cfg(feature = "sync")]
fn mirrored(sync: &Sync, device: DeviceId, named: &str, since: Instant) -> Result<Mirror> {
    let deadline = Instant::now() + CONNECTED_WITHIN;
    loop {
        sync.watch(device);

        match sync.watched(device) {
            Watched::Mirrored(mirror) if mirror.heard_at >= since => return Ok(mirror),

            Watched::Refused(answer) => {
                return Err(Error::NotControlled {
                    device: named.into(),
                    answer,
                });
            }

            Watched::Waiting | Watched::Mirrored(_) | Watched::Expired { .. } => {}
        }

        if Instant::now() >= deadline {
            return Err(Error::NothingMirrored(named.into()));
        }

        thread::sleep(TRANSFERS_LOOKED_AT_EVERY);
    }
}

#[cfg(feature = "sync")]
fn zone_asked<'a>(
    mirror: &'a Mirror,
    named: &str,
    zone: Option<&ZoneAsked>,
) -> Result<&'a RemoteZone> {
    let found = match zone {
        None => mirror.zones.first(),
        Some(ZoneAsked::Numbered(id)) => mirror.zone(*id),
        Some(ZoneAsked::Named(name)) => mirror
            .zones
            .iter()
            .find(|held| held.name.to_lowercase() == name.to_lowercase()),
    };
    found.ok_or_else(|| Error::NoSuchRemoteZone {
        device: named.into(),
        zone: zone.cloned().unwrap_or(ZoneAsked::Numbered(ZoneId::FIRST)),
    })
}

#[cfg(feature = "sync")]
fn controlled(
    sync: &Sync,
    named: &str,
    zone: Option<&ZoneAsked>,
    command: Option<RemoteCommand>,
) -> Result<()> {
    let _ = connected(sync);
    let device = device_named(sync, named)?;
    let mirror = mirrored(
        sync,
        device.id,
        &device.name,
        Instant::now() - CONNECTED_WITHIN,
    )?;
    let Some(command) = command else {
        let shown: Vec<&RemoteZone> = match zone {
            Some(_) => vec![zone_asked(&mirror, &device.name, zone)?],
            None => mirror.zones.iter().collect(),
        };

        for held in shown {
            said_zone(&mirror, held);
        }

        return Ok(());
    };

    let asked_of = zone_asked(&mirror, &device.name, zone)?;
    let (target, drawn) = (asked_of.zone, asked_of.queue_revision);
    let asked_at = Instant::now();

    match sync
        .ask_to_control(device.id, target, command, drawn)
        .answer()
    {
        Controlling::Done => {}

        answer => {
            return Err(Error::NotControlled {
                device: device.name.as_str().into(),
                answer,
            });
        }
    }

    let after = mirrored(sync, device.id, &device.name, asked_at)?;

    if let Some(held) = after.zone(target) {
        said_zone(&after, held);
    }
    Ok(())
}

#[cfg(feature = "sync")]
fn said_zone(mirror: &Mirror, zone: &RemoteZone) {
    said!("{}\t{} {}", words::sync::zone(), zone.zone, zone.name);
    said!("{}\t{}", words::sync::state(), playback_word(zone.playback));

    if let Some(row) = zone.playing_row() {
        let place = elapsed::clock(mirror.position_of(zone, Instant::now()));
        let length = zone.length.map_or_else(String::new, |length| {
            format!(" / {}", elapsed::clock(length))
        });

        said!(
            "{}\t{}\t{place}{length}",
            words::sync::playing(),
            billed(row)
        );
    }

    said!(
        "{}\t{}",
        words::sync::volume(),
        words::sync::percent((u32::from(zone.volume.get()) + 5) / 10)
    );
    said!(
        "{}\t{}",
        words::sync::queue(),
        words::sync::songs(zone.queue_length)
    );

    for (at, row) in zone.rows.iter().enumerate() {
        let number = zone.first_row + at;
        let mark = if zone.playing == Some(number) {
            ">"
        } else {
            " "
        };

        said!("{mark}{}\t{}", number + 1, billed(row));
    }
}

#[cfg(feature = "sync")]
fn billed(row: &RemoteRow) -> String {
    if row.artist.is_empty() {
        row.title.clone()
    } else {
        words::sync::Billed {
            artist: &row.artist,
            title: &row.title,
        }
        .said()
    }
}

#[cfg(feature = "sync")]
fn playback_word(playback: RemotePlayback) -> &'static str {
    match playback {
        RemotePlayback::Idle => words::sync::idle(),
        RemotePlayback::Playing => words::sync::playing_now(),
        RemotePlayback::Paused => words::sync::paused(),
        RemotePlayback::Stopped => words::sync::stopped(),
    }
}

#[cfg(feature = "sync")]
fn running(config: &Config, settings: &Path, library: &Arc<Library>) -> Result<Running> {
    let filed_as = Arc::new(FiledAs::default());

    filed_as.told_by(config);
    match started(
        &mut config.clone(),
        Some(settings),
        library,
        Follow::default(),
        filed_as,
    )? {
        Begun::Running(running) => Ok(running),
        Begun::Off => Err(Error::SyncOff),
        Begun::Busy => Err(Error::SyncBusy),
    }
}

#[cfg(feature = "sync")]
fn connected(sync: &Sync) -> Standing {
    let deadline = Instant::now() + CONNECTED_WITHIN;
    loop {
        let shown = sync.shown();
        let refused = matches!(shown.standing, Standing::Refused(_));

        if shown.settled || refused || Instant::now() >= deadline {
            return shown.standing;
        }

        thread::sleep(TRANSFERS_LOOKED_AT_EVERY);
    }
}

#[cfg(feature = "sync")]
fn standing_of(standing: Standing) -> &'static str {
    match standing {
        Standing::Starting | Standing::Connecting => words::sync::connecting(),
        Standing::Connected => words::sync::connected(),
        Standing::Unreachable => words::sync::unreachable(),
        Standing::Refused(_) => words::sync::refused(),
        Standing::Nearby => words::sync::nearby(),
    }
}

#[cfg(feature = "sync")]
fn device_named(sync: &Sync, name: &str) -> Result<SyncDevice> {
    let deadline = Instant::now() + CONNECTED_WITHIN;
    loop {
        if let Some(device) = chosen(sync.shown().devices, name)? {
            return Ok(device);
        }

        if Instant::now() >= deadline {
            return Err(Error::NoSuchDevice(name.into()));
        }

        thread::sleep(TRANSFERS_LOOKED_AT_EVERY);
    }
}

#[cfg(feature = "sync")]
fn chosen(devices: Vec<SyncDevice>, wanted: &str) -> Result<Option<SyncDevice>> {
    let wanted = wanted.trim();
    let mut others = devices
        .into_iter()
        .filter(|device| !device.this)
        .collect::<Vec<_>>();

    if let Some(at) = others
        .iter()
        .position(|device| device.id.to_string().eq_ignore_ascii_case(wanted))
    {
        return Ok(Some(others.swap_remove(at)));
    }

    others.retain(|device| device.name.eq_ignore_ascii_case(wanted));

    match others.len() {
        0 => Ok(None),
        1 => Ok(others.pop()),
        _ => Err(Error::AmbiguousDevice {
            name: wanted.into(),
            devices: others.into_iter().map(|device| device.id).collect(),
        }),
    }
}

#[cfg(feature = "sync")]
fn fetched_in_batches(
    missing: &[Recording],
    mut fetch: impl FnMut(Vec<Recording>) -> Vec<(Recording, FetchOutcome)>,
) -> Vec<FetchOutcome> {
    missing
        .chunks(FETCHED_AT_A_TIME)
        .flat_map(|batch| fetch(batch.to_vec()))
        .map(|(_, outcome)| outcome)
        .collect()
}

#[cfg(feature = "sync")]
fn count_of(outcomes: &[FetchOutcome], wanted: FetchOutcome) -> usize {
    outcomes
        .iter()
        .filter(|outcome| **outcome == wanted)
        .count()
}

#[cfg(feature = "sync")]
fn came_from_said(from: &str, outcomes: &[FetchOutcome], missing: usize) -> String {
    words::sync::CameFrom {
        from,
        landed: count_of(outcomes, FetchOutcome::Arrived),
        missing,
    }
    .said()
}

#[cfg(feature = "sync")]
fn unarrived_lines(outcomes: &[FetchOutcome], from: &str) -> Vec<String> {
    let held = count_of(outcomes, FetchOutcome::AlreadyHeld);
    let claimed = count_of(outcomes, FetchOutcome::Claimed);
    let unreachable = count_of(outcomes, FetchOutcome::Unreachable);
    let failed = count_of(outcomes, FetchOutcome::Failed);
    let unanswered = count_of(outcomes, FetchOutcome::Unanswered);

    [
        (held > 0).then(|| words::sync::fetch_already_held(held)),
        (claimed > 0).then(|| words::sync::fetch_claimed(claimed)),
        (unreachable > 0).then(|| {
            words::sync::FetchUnreachable {
                count: unreachable,
                from,
            }
            .said()
        }),
        (failed > 0).then(|| words::sync::fetch_failed(failed)),
        (unanswered > 0).then(|| words::sync::fetch_unanswered(unanswered)),
    ]
    .into_iter()
    .flatten()
    .collect()
}

#[cfg(feature = "sync")]
pub(crate) struct Handed {
    pub(crate) items: Vec<QueueItem>,
    pub(crate) at: Frames,
}

#[cfg(feature = "sync")]
fn continuing(
    library: &Library,
    rows: &[Recording],
    first: u32,
    position: Duration,
) -> resonate_library::Result<(Vec<Cut>, Frames)> {
    let first = usize::try_from(first).unwrap_or_default();
    let mut cuts = Vec::new();
    let mut handed_row_held = false;

    for (row, recording) in rows.iter().enumerate().skip(first) {
        if let Some(cut) = library.resolve_recording(recording)? {
            handed_row_held |= row == first;
            cuts.push(cut);
        }
    }

    let at = cuts
        .first()
        .filter(|_| handed_row_held)
        .and_then(|cut| rate_of(library, cut))
        .map_or(Frames(0), |rate| Frames::from_duration(position, rate));
    Ok((cuts, at))
}

#[cfg(feature = "sync")]
fn rate_of(library: &Library, cut: &Cut) -> Option<SampleRate> {
    let path = cut.location.as_path()?;
    library
        .track_at(path, cut.span)
        .ok()
        .flatten()
        .map(|track| track.spec.rate)
}

#[cfg(feature = "sync")]
fn handed_off(library: &Library, handoff: &Handoff) -> Result<Handed> {
    let (cuts, at) = continuing(library, &handoff.rows, handoff.at, handoff.position)?;

    if cuts.is_empty() {
        return Err(Error::NothingHandedOff(handoff.device.to_string().into()));
    }

    let mut minting = Unclaimed::beside(&[]);

    let items = cuts
        .into_iter()
        .map(|cut| QueueItem {
            id: minting.mint(),
            location: cut.location,
            span: cut.span,
        })
        .collect();
    Ok(Handed { items, at })
}

#[cfg(all(feature = "sync", feature = "ui"))]
const HANDOFFS_READ_EVERY: Duration = Duration::from_secs(5);

#[cfg(all(feature = "sync", feature = "ui"))]
impl Running {
    fn at(&self, playlist: PlaylistId) -> Option<LocalPlaylistId> {
        let held = self.library.playlist(playlist).ok().flatten()?;
        let created = held
            .created
            .duration_since(std::time::UNIX_EPOCH)
            .ok()
            .and_then(|since| i64::try_from(since.as_nanos()).ok())?;
        Some(LocalPlaylistId {
            id: playlist.get().cast_signed(),
            created,
        })
    }

    fn handoffs(&self) -> Vec<Handoff> {
        let mut held = self.handed_off.lock();

        if let Some((read, handoffs)) = held.as_ref()
            && read.elapsed() < HANDOFFS_READ_EVERY
        {
            return handoffs.clone();
        }

        let handoffs = self.sync.handoffs().unwrap_or_else(|error| {
            tracing::debug!(%error, "what other devices were playing could not be read");
            Vec::new()
        });

        *held = Some((Instant::now(), handoffs.clone()));
        handoffs
    }

    fn named(&self, name: &str) -> Option<SyncDevice> {
        self.sync
            .shown()
            .devices
            .into_iter()
            .find(|device| !device.this && device.name == name)
    }
}

#[cfg(all(feature = "sync", feature = "ui"))]
impl resonate_ui::Syncing for Service {
    fn force(&self) {
        self.with((), <Running as resonate_ui::Syncing>::force);
    }

    fn shown(&self) -> resonate_ui::SyncShown {
        self.with(
            resonate_ui::SyncShown::default(),
            <Running as resonate_ui::Syncing>::shown,
        )
    }

    fn forget(&self, device: &str) -> bool {
        self.with(false, |running| {
            resonate_ui::Syncing::forget(running, device)
        })
    }

    fn missing_from(&self, playlist: PlaylistId) -> usize {
        self.with(0, |running| {
            resonate_ui::Syncing::missing_from(running, playlist)
        })
    }

    fn fetch_missing(&self, playlist: PlaylistId, from: &str) {
        self.with((), |running| {
            resonate_ui::Syncing::fetch_missing(running, playlist, from);
        });
    }

    fn keeps_songs_of(&self, playlist: PlaylistId) -> bool {
        self.with(false, |running| {
            resonate_ui::Syncing::keeps_songs_of(running, playlist)
        })
    }

    fn keep_songs_of(&self, playlist: PlaylistId, keep: bool) {
        self.with((), |running| {
            resonate_ui::Syncing::keep_songs_of(running, playlist, keep);
        });
    }

    fn handed_off(&self) -> Vec<resonate_ui::HandedOff> {
        self.with(Vec::new(), <Running as resonate_ui::Syncing>::handed_off)
    }

    fn continue_from(&self, device: &str) -> resonate_ui::Continuing {
        self.with(resonate_ui::Continuing::default(), |running| {
            resonate_ui::Syncing::continue_from(running, device)
        })
    }

    fn watch(&self, device: &str) -> resonate_ui::RemoteShown {
        self.with(resonate_ui::RemoteShown::Refused, |running| {
            resonate_ui::Syncing::watch(running, device)
        })
    }

    fn unwatch(&self, device: &str) {
        self.with((), |running| resonate_ui::Syncing::unwatch(running, device));
    }

    fn press(
        &self,
        device: &str,
        zone: u32,
        key: resonate_ui::RemoteKey,
        drawn: Option<u64>,
    ) -> bool {
        self.with(false, |running| {
            resonate_ui::Syncing::press(running, device, zone, key, drawn)
        })
    }
}

#[cfg(all(feature = "sync", feature = "ui"))]
impl Running {
    fn other_device(&self, device: &str) -> Option<DeviceId> {
        self.sync
            .shown()
            .devices
            .into_iter()
            .find(|known| !known.this && known.id.to_string() == device)
            .map(|known| known.id)
    }
}

#[cfg(all(feature = "sync", feature = "ui"))]
fn zones_shown(mirror: &Mirror, at: Instant) -> Vec<resonate_ui::RemoteZoneShown> {
    mirror
        .zones
        .iter()
        .map(|zone| zone_shown(mirror, zone, at))
        .collect()
}

#[cfg(all(feature = "sync", feature = "ui"))]
fn zone_shown(mirror: &Mirror, zone: &RemoteZone, at: Instant) -> resonate_ui::RemoteZoneShown {
    resonate_ui::RemoteZoneShown {
        zone: zone.zone.get(),
        name: zone.name.clone(),
        song: zone.playing_row().map(billed),
        sounding: zone.playback == RemotePlayback::Playing,
        position: mirror.position_of(zone, at),
        length: zone.length,
        volume: zone.volume.get(),
        playing: zone.playing,
        queue_length: zone.queue_length,
        first_row: zone.first_row,
        queue_revision: zone.queue_revision,
        rows: zone
            .rows
            .iter()
            .map(|row| resonate_ui::RemoteRowShown {
                title: row.title.clone(),
                artist: row.artist.clone(),
                length: row.length,
            })
            .collect(),
    }
}

#[cfg(all(feature = "sync", feature = "ui"))]
const fn command_of(key: resonate_ui::RemoteKey) -> RemoteCommand {
    match key {
        resonate_ui::RemoteKey::Toggle => RemoteCommand::Toggle,
        resonate_ui::RemoteKey::Next => RemoteCommand::Next,
        resonate_ui::RemoteKey::Previous => RemoteCommand::Previous,

        resonate_ui::RemoteKey::Volume(permille) => {
            RemoteCommand::Volume(resonate_sync::Permille::new(permille))
        }

        resonate_ui::RemoteKey::Seek(at) => RemoteCommand::Seek(at),
        resonate_ui::RemoteKey::Jump(row) => RemoteCommand::Jump(row),
        resonate_ui::RemoteKey::Move { from, to } => RemoteCommand::Move { from, to },
        resonate_ui::RemoteKey::Remove(row) => RemoteCommand::Remove(row),
    }
}

#[cfg(all(feature = "sync", feature = "ui"))]
impl resonate_ui::Syncing for Running {
    fn watch(&self, device: &str) -> resonate_ui::RemoteShown {
        let Some(id) = self.other_device(device) else {
            return resonate_ui::RemoteShown::Refused;
        };

        self.sync.watch(id);
        match self.sync.watched(id) {
            Watched::Waiting => resonate_ui::RemoteShown::Waiting,
            Watched::Refused(_) => resonate_ui::RemoteShown::Refused,

            Watched::Mirrored(mirror) => {
                resonate_ui::RemoteShown::Zones(zones_shown(&mirror, Instant::now()))
            }

            Watched::Expired { mirror, expired_at } => {
                resonate_ui::RemoteShown::Expired(zones_shown(&mirror, expired_at))
            }
        }
    }

    fn unwatch(&self, device: &str) {
        if let Some(id) = self.other_device(device) {
            self.sync.unwatch(id);
        }
    }

    fn press(
        &self,
        device: &str,
        zone: u32,
        key: resonate_ui::RemoteKey,
        drawn: Option<u64>,
    ) -> bool {
        let (Some(id), Some(zone)) = (self.other_device(device), ZoneId::new(zone)) else {
            return false;
        };
        self.sync
            .ask_to_control(id, zone, command_of(key), drawn)
            .answer()
            == Controlling::Done
    }

    fn force(&self) {
        self.sync.force();
    }

    fn shown(&self) -> resonate_ui::SyncShown {
        let shown = self.sync.shown();
        let downloading = shown.downloading();
        let waiting = shown.waiting();
        resonate_ui::SyncShown {
            standing: match shown.standing {
                Standing::Starting | Standing::Connecting => resonate_ui::SyncStanding::Connecting,
                Standing::Connected => resonate_ui::SyncStanding::Connected,
                Standing::Unreachable => resonate_ui::SyncStanding::Unreachable,
                Standing::Refused(_) => resonate_ui::SyncStanding::Refused,
                Standing::Nearby => resonate_ui::SyncStanding::Nearby,
            },
            code: self.sync.code().to_owned(),
            link: self.sync.link(),
            devices: shown
                .devices
                .into_iter()
                .map(|device| resonate_ui::SyncedDevice {
                    id: device.id.to_string(),
                    name: device.name,
                    platform: match device.platform {
                        Platform::Linux => resonate_ui::SyncedPlatform::Linux,
                        Platform::Android => resonate_ui::SyncedPlatform::Android,
                        Platform::Ios => resonate_ui::SyncedPlatform::Ios,
                        Platform::Windows => resonate_ui::SyncedPlatform::Windows,
                        Platform::MacOs => resonate_ui::SyncedPlatform::MacOs,
                        Platform::Other => resonate_ui::SyncedPlatform::Other,
                    },
                    online: device.online,
                    nearby: device.nearby,
                    this: device.this,
                })
                .collect(),
            moving: shown
                .transfers
                .iter()
                .filter(|transfer| {
                    matches!(
                        transfer.state,
                        TransferState::Waiting | TransferState::Moving
                    )
                })
                .count(),
            downloading,
            waiting,
        }
    }

    fn forget(&self, device: &str) -> bool {
        let Some(found) = self
            .sync
            .shown()
            .devices
            .into_iter()
            .find(|known| !known.this && known.id.to_string() == device)
        else {
            return false;
        };
        self.sync.forget(found.id).unwrap_or_else(|error| {
            tracing::warn!(%error, "a device could not be taken off the list");
            false
        })
    }

    fn missing_from(&self, playlist: PlaylistId) -> usize {
        self.at(playlist)
            .and_then(|at| self.sync.missing_from(at).ok())
            .map_or(0, |missing| missing.len())
    }

    fn fetch_missing(&self, playlist: PlaylistId, from: &str) {
        let (Some(at), Some(device)) = (self.at(playlist), self.named(from)) else {
            return;
        };
        match self.sync.missing_from(at) {
            Ok(missing) if !missing.is_empty() => self.sync.fetch(missing, device.id),
            Ok(_) => {}
            Err(error) => tracing::warn!(%error, "a playlist's missing songs could not be read"),
        }
    }

    fn keeps_songs_of(&self, playlist: PlaylistId) -> bool {
        self.at(playlist)
            .and_then(|at| self.sync.kept_songs_of(at).ok())
            .unwrap_or_default()
    }

    fn keep_songs_of(&self, playlist: PlaylistId, keep: bool) {
        if let Some(at) = self.at(playlist)
            && let Err(error) = self.sync.keep_songs_of(at, keep)
        {
            tracing::warn!(%error, "whether a playlist keeps its songs here could not be kept");
        }
    }

    fn handed_off(&self) -> Vec<resonate_ui::HandedOff> {
        offered(self.handoffs(), &self.sync.shown().devices)
    }

    fn continue_from(&self, id: &str) -> resonate_ui::Continuing {
        let Some(handoff) = handoff_of(self.handoffs(), &self.sync.shown().devices, id) else {
            return resonate_ui::Continuing::default();
        };
        match continuing(&self.library, &handoff.rows, handoff.at, handoff.position) {
            Ok((cuts, at)) => resonate_ui::Continuing { cuts, at },

            Err(error) => {
                tracing::debug!(%error, "what another device was playing could not be resolved");
                resonate_ui::Continuing::default()
            }
        }
    }
}

#[cfg(all(feature = "sync", feature = "ui"))]
fn offered(handoffs: Vec<Handoff>, devices: &[SyncDevice]) -> Vec<resonate_ui::HandedOff> {
    handoffs
        .into_iter()
        .filter_map(|handoff| {
            let device = devices
                .iter()
                .find(|device| !device.this && device.id == handoff.device)?;
            let first = usize::try_from(handoff.at).unwrap_or_default();

            Some(resonate_ui::HandedOff {
                id: device.id.to_string(),
                device: device.name.clone(),
                songs: handoff.rows.len().saturating_sub(first),
            })
        })
        .filter(|handed| handed.songs > 0)
        .collect()
}

#[cfg(all(feature = "sync", feature = "ui"))]
fn handoff_of(handoffs: Vec<Handoff>, devices: &[SyncDevice], id: &str) -> Option<Handoff> {
    let device = devices
        .iter()
        .find(|device| !device.this && device.id.to_string() == id)?;

    handoffs
        .into_iter()
        .find(|handoff| handoff.device == device.id)
}

#[cfg(all(feature = "sync", unix))]
fn host_name() -> String {
    let named = rustix::system::uname();
    let named = named.nodename().to_string_lossy();

    match cfg!(target_os = "macos") {
        true => named_without_its_domain(&named).to_owned(),
        false => named.trim().to_owned(),
    }
}

#[cfg(all(feature = "sync", any(unix, test)))]
fn named_without_its_domain(host: &str) -> &str {
    let host = host.trim();
    host.strip_suffix(THE_LOCAL_DOMAIN).unwrap_or(host)
}

#[cfg(all(feature = "sync", windows))]
fn host_name() -> String {
    std::env::var("COMPUTERNAME").unwrap_or_default()
}

#[cfg(all(test, feature = "sync"))]
mod tests {
    use std::sync::atomic::{AtomicUsize, Ordering};

    use resonate_core::{Switch, Switches};

    use super::*;

    #[test]
    fn a_mac_is_named_as_its_host_without_the_domain_bonjour_gives_it() {
        assert_eq!(named_without_its_domain("studio.local\n"), "studio");
        assert_eq!(named_without_its_domain("studio"), "studio");
        assert_eq!(
            named_without_its_domain("studio.example.org"),
            "studio.example.org"
        );
        assert_eq!(named_without_its_domain(""), "");
    }

    fn recording(title: usize) -> Recording {
        Recording {
            mbid: None,
            title: title.to_string(),
            artist: "Artist".into(),
            album: "Album".into(),
            length: None,
        }
    }

    #[test]
    fn a_fetch_asks_for_no_more_songs_at_once_than_the_transfer_list_keeps() {
        let missing = (0..250).map(recording).collect::<Vec<_>>();
        let asked = std::cell::RefCell::new(Vec::new());

        let outcomes = fetched_in_batches(&missing, |batch| {
            asked.borrow_mut().push(batch.len());
            batch
                .into_iter()
                .map(|recording| (recording, FetchOutcome::Arrived))
                .collect()
        });

        assert_eq!(count_of(&outcomes, FetchOutcome::Arrived), 250);
        assert_eq!(*asked.borrow(), [100, 100, 50]);
    }

    #[test]
    fn every_outcome_but_arriving_is_told_once_with_its_count() {
        let outcomes = [
            FetchOutcome::Arrived,
            FetchOutcome::AlreadyHeld,
            FetchOutcome::Claimed,
            FetchOutcome::Claimed,
            FetchOutcome::Unreachable,
            FetchOutcome::Failed,
            FetchOutcome::Unanswered,
        ];

        let told = unarrived_lines(&outcomes, "Desk");

        assert_eq!(told.len(), 5);
        assert!(told[0].contains('1') && told[0].contains("already here"));
        assert!(told[1].contains('2') && told[1].contains("another transfer"));
        assert!(told[2].contains("Desk") && told[2].contains("could not be reached"));
        assert!(told[3].contains("failed to arrive"));
        assert!(told[4].contains("no answer in time"));
        assert!(unarrived_lines(&[FetchOutcome::Arrived], "Desk").is_empty());
    }

    #[test]
    fn a_fetch_says_how_many_of_the_missing_songs_came_from_which_device() {
        let outcomes = [
            FetchOutcome::Arrived,
            FetchOutcome::Arrived,
            FetchOutcome::Arrived,
            FetchOutcome::Unreachable,
            FetchOutcome::Unreachable,
        ];

        assert_eq!(
            came_from_said("Desk", &outcomes, 5),
            "3 of 5 songs came from Desk"
        );
        assert_eq!(
            unarrived_lines(&outcomes, "Desk"),
            ["Desk could not be reached for 2 songs"]
        );
    }

    fn key() -> SyncKey {
        SyncKey::minted().expect("a key is minted")
    }

    fn syncing_with(key: &SyncKey) -> Config {
        Config {
            sync_key: Some(key.code()),
            ..Config::default()
        }
    }

    #[test]
    fn a_code_spelled_another_way_is_the_same_arrangement_and_another_code_is_not() {
        let first = key();
        let spelled = Config {
            sync_key: Some(first.code().to_lowercase().replace('-', " ")),
            ..Config::default()
        };

        assert!(Arrangement::of(&syncing_with(&first)) == Arrangement::of(&spelled));
        assert!(Arrangement::of(&syncing_with(&first)) != Arrangement::of(&syncing_with(&key())));
    }

    #[test]
    fn each_setting_the_service_is_started_with_moves_the_arrangement() {
        let held = key();
        let base = syncing_with(&held);

        let moved = |change: fn(&mut Config)| {
            let mut config = syncing_with(&held);

            change(&mut config);
            Arrangement::of(&config) != Arrangement::of(&base)
        };

        assert!(moved(|config| config
            .switches
            .say(Switch::SyncNearbyOnly, true)));
        assert!(moved(|config| {
            config.switches.say(Switch::SyncNearbyOnly, false);
            config.sync_server = Some("example.org".to_owned());
        }));
        assert!(moved(|config| config.sync_device = Some("Study".to_owned())));
        assert!(moved(
            |config| config.sync_stun = Some("stun.example.org".to_owned())
        ));
        assert!(moved(
            |config| config.sync_server_certificate = Some(PathBuf::from("a.pem"))
        ));
        assert!(moved(|config| {
            config.sync_songs = Some(SyncedSongs {
                favourites: true,
                ..SyncedSongs::default()
            });
        }));
        assert!(moved(|config| config.switches.say(Switch::Sync, false)));
        assert!(moved(|config| config.sync_key = None));
    }

    #[test]
    fn a_device_not_syncing_holds_one_arrangement_whatever_else_is_set() {
        let off = Config {
            switches: Switches::UNSAID.with(Switch::Sync, false),
            sync_device: Some("Study".to_owned()),
            sync_key: Some(key().code()),
            ..Config::default()
        };

        assert!(
            Arrangement::of(&off)
                == Arrangement::of(&Config {
                    switches: Switches::UNSAID.with(Switch::Sync, false),
                    ..Config::default()
                })
        );
    }

    #[test]
    fn a_key_minted_at_start_is_the_arrangement_the_file_then_reads_as() {
        let folder = crate::fixtures::scratch("sync-minted");
        let settings = folder.join("config.toml");
        let mut config = Config::default();

        fs::write(&settings, "").expect("a file");

        let unkeyed = Arrangement::of(&config);
        let minted = key_of(&mut config, Some(&settings)).expect("a key is minted");
        let read = config::load(Some(&settings)).expect("the settings read");

        let _ = fs::remove_dir_all(&folder);

        assert_eq!(config.sync_key, Some(minted.code()));
        assert!(Arrangement::of(&config) == Arrangement::of(&read));
        assert!(Arrangement::of(&config) != unkeyed);
    }

    const QUICKLY: Pace = Pace {
        looked_at_every: Duration::from_millis(20),
        tried_again_first_after: Duration::from_millis(20),
        tried_again_at_most_after: Duration::from_millis(80),
    };

    #[test]
    fn only_a_start_refused_or_failed_is_tried_again() {
        let config = syncing_with(&key());

        let tried_again = [Start::Running, Start::Off, Start::Busy, Start::Failed]
            .map(|start| Arranged::after(config.clone(), start).awaiting.is_some());

        assert_eq!(tried_again, [false, false, true, true]);
    }

    #[test]
    fn a_start_is_tried_again_twice_as_late_each_time_up_to_a_ceiling_and_never_before_it_is_due() {
        let pace = Pace {
            looked_at_every: Duration::from_secs(2),
            tried_again_first_after: Duration::from_secs(2),
            tried_again_at_most_after: Duration::from_secs(30),
        };
        let config = syncing_with(&key());
        let began = Instant::now();

        let mut following =
            Following::from(Arranged::after(config.clone(), Start::Busy), began, pace);

        let early = following.due(began + Duration::from_secs(1)).is_some();
        let mut now = began;
        let mut waits = Vec::new();

        for _ in 0..6 {
            let due = following.retrying.as_ref().map(|retrying| retrying.due);
            let waited = due.map(|due| due - now);

            now = due.expect("a start is awaited");
            waits.push(waited.map(|waited| waited.as_secs()));
            following.tried_again(Arranged::after(config.clone(), Start::Failed), now, pace);
        }

        following.tried_again(Arranged::after(config.clone(), Start::Running), now, pace);

        let after_it_runs = following.due(now + Duration::from_secs(60)).is_some();

        assert!(!early);
        assert_eq!(
            waits,
            [Some(2), Some(4), Some(8), Some(16), Some(30), Some(30)]
        );
        assert!(!after_it_runs);
    }

    fn settings_held(name: &str, key: &SyncKey) -> (PathBuf, PathBuf) {
        let folder = crate::fixtures::scratch(name);
        let settings = folder.join("config.toml");

        fs::write(&settings, format!("sync-key = \"{}\"\n", key.code())).expect("a file");
        (folder, settings)
    }

    fn held_within(holding: &Mutex<Option<File>>, within: Duration) -> bool {
        let deadline = Instant::now() + within;

        while Instant::now() < deadline {
            if holding.lock().is_some() {
                return true;
            }

            thread::sleep(Duration::from_millis(10));
        }
        false
    }

    #[test]
    fn a_second_process_begins_syncing_once_the_first_lets_the_lock_go_with_the_settings_unchanged()
    {
        let held = key();
        let (folder, settings) = settings_held("sync-lock-let-go", &held);
        let stamp = modified(&settings);
        let first = alone_in(&folder)
            .expect("the lock is reached")
            .expect("the first process holds it");
        let tried = Arc::new(AtomicUsize::new(0));
        let holding = Arc::new(Mutex::new(None::<File>));

        let second = {
            let folder = folder.clone();
            let tried = Arc::clone(&tried);
            let holding = Arc::clone(&holding);
            move |config: &Config| {
                tried.fetch_add(1, Ordering::AcqRel);

                let start = match alone_in(&folder) {
                    Ok(Some(lock)) => {
                        *holding.lock() = Some(lock);
                        Start::Running
                    }

                    Ok(None) => Start::Busy,
                    Err(_) => Start::Failed,
                };
                Arranged::after(config.clone(), start)
            }
        };
        let refused = second(&syncing_with(&held));

        let stop = watching(
            Some(settings.clone()),
            stamp,
            refused,
            QUICKLY,
            Arc::default(),
            second,
        )
        .expect("a thread follows the settings");

        let refused_again = wait_for(&tried, 3);
        let syncing_while_held = holding.lock().is_some();

        drop(first);

        let syncing = held_within(&holding, Duration::from_secs(5));
        let tried_once_syncing = tried.load(Ordering::Acquire);

        thread::sleep(Duration::from_millis(300));

        let tried_after = tried.load(Ordering::Acquire);
        let stamp_after = modified(&settings);
        let read = fs::read_to_string(&settings).expect("the settings");

        let _ = stop.try_send(());

        drop(holding.lock().take());

        let _ = fs::remove_dir_all(&folder);

        assert!(refused_again);
        assert!(!syncing_while_held);
        assert!(syncing);
        assert_eq!(tried_after, tried_once_syncing);
        assert_eq!(stamp_after, stamp);
        assert_eq!(read, format!("sync-key = \"{}\"\n", held.code()));
    }

    #[test]
    fn a_start_that_failed_for_a_moment_recovers_on_its_own_with_the_settings_it_was_given() {
        const FAILS_BEFORE_IT_STARTS: usize = 2;

        let held = key();
        let (folder, settings) = settings_held("sync-start-failed", &held);
        let stamp = modified(&settings);
        let given = Arrangement::of(&syncing_with(&held));
        let tried = Arc::new(AtomicUsize::new(0));
        let asked_with = Arc::new(Mutex::new(Vec::new()));

        let failing = {
            let tried = Arc::clone(&tried);
            let asked_with = Arc::clone(&asked_with);
            move |config: &Config| {
                asked_with.lock().push(Arrangement::of(config));

                let start = if tried.fetch_add(1, Ordering::AcqRel) < FAILS_BEFORE_IT_STARTS {
                    Start::Failed
                } else {
                    Start::Running
                };
                Arranged::after(config.clone(), start)
            }
        };
        let failed = failing(&syncing_with(&held));

        let stop = watching(
            Some(settings.clone()),
            stamp,
            failed,
            QUICKLY,
            Arc::default(),
            failing,
        )
        .expect("a thread follows the settings");

        let recovered = wait_for(&tried, FAILS_BEFORE_IT_STARTS + 1);

        thread::sleep(Duration::from_millis(300));

        let tried_after = tried.load(Ordering::Acquire);
        let stamp_after = modified(&settings);

        let _ = stop.try_send(());
        let _ = fs::remove_dir_all(&folder);

        assert!(recovered);
        assert_eq!(tried_after, FAILS_BEFORE_IT_STARTS + 1);
        assert!(asked_with.lock().iter().all(|asked| *asked == given));
        assert_eq!(stamp_after, stamp);
    }

    fn wait_for(counted: &AtomicUsize, calls: usize) -> bool {
        let deadline = Instant::now() + Duration::from_secs(10);

        while Instant::now() < deadline {
            if counted.load(Ordering::Acquire) >= calls {
                return true;
            }

            thread::sleep(Duration::from_millis(10));
        }
        false
    }

    fn written_whole(settings: &Path, text: &str) {
        let staged = settings.with_extension("staged");

        fs::write(&staged, text).expect("a file");
        fs::rename(&staged, settings).expect("the file put in place");
    }

    #[test]
    fn a_settings_file_is_read_only_once_its_stamp_has_held_still_for_a_look() {
        let first = SystemTime::UNIX_EPOCH + Duration::from_secs(1);
        let truncated = first + Duration::from_secs(1);
        let written = truncated + Duration::from_millis(1);
        let mut stamps = Settling::from(Some(first));

        let unmoved = stamps.settled_at(Some(first));
        let caught_truncated = stamps.settled_at(Some(truncated));
        let caught_written = stamps.settled_at(Some(written));
        let held_still = stamps.settled_at(Some(written));
        let read_again = stamps.settled_at(Some(written));
        let removed = stamps.settled_at(None);
        let still_removed = stamps.settled_at(None);

        assert!(!unmoved);
        assert!(!caught_truncated);
        assert!(!caught_written);
        assert!(held_still);
        assert!(!read_again);
        assert!(!removed);
        assert!(still_removed);
    }

    #[test]
    fn the_settings_are_followed_and_only_a_change_in_how_the_device_syncs_rearranges_it() {
        const FILED_AS: &str = "{artist}/{year} {album}/{track} {title}";

        let folder = crate::fixtures::scratch("sync-watching");
        let settings = folder.join("config.toml");
        let held = key();
        let joined = key();

        fs::write(&settings, format!("sync-key = \"{}\"\n", held.code())).expect("a file");

        let arranged = Arranged::after(syncing_with(&held), Start::Running);
        let rearranged = Arc::new(AtomicUsize::new(0));
        let counting = Arc::clone(&rearranged);
        let filed_as = Arc::new(FiledAs::default());

        let stop = watching(
            Some(settings.clone()),
            modified(&settings),
            arranged,
            QUICKLY,
            Arc::clone(&filed_as),
            move |config| {
                counting.fetch_add(1, Ordering::AcqRel);
                Arranged::after(config.clone(), Start::Running)
            },
        )
        .expect("a thread follows the settings");

        written_whole(
            &settings,
            &format!("sync-key = \"{}\"\nvolume = 0.5\n", held.code()),
        );
        thread::sleep(Duration::from_millis(300));

        let unmoved = rearranged.load(Ordering::Acquire);
        let changes_before = filed_as.changes();

        written_whole(
            &settings,
            &format!(
                "sync-key = \"{}\"\norganise-as = \"{FILED_AS}\"\n",
                held.code()
            ),
        );

        let deadline = Instant::now() + Duration::from_secs(5);

        while filed_as.layout().as_deref() != Some(FILED_AS) && Instant::now() < deadline {
            thread::sleep(Duration::from_millis(20));
        }

        let filed = filed_as.layout();
        let changes_after = filed_as.changes();
        let unmoved_by_the_layout = rearranged.load(Ordering::Acquire);

        written_whole(&settings, &format!("sync-key = \"{}\"\n", joined.code()));

        let moved = wait_for(&rearranged, 1);

        written_whole(&settings, "sync-key = [\n");
        thread::sleep(Duration::from_millis(300));

        let after_a_bad_file = rearranged.load(Ordering::Acquire);

        let _ = stop.try_send(());
        let _ = fs::remove_dir_all(&folder);

        assert_eq!(unmoved, 0);
        assert_eq!(filed.as_deref(), Some(FILED_AS));
        assert_eq!(changes_after, changes_before + 1);
        assert_eq!(unmoved_by_the_layout, 0);
        assert!(moved);
        assert_eq!(after_a_bad_file, 1);
    }

    #[test]
    fn a_run_started_after_sync_was_left_is_let_go_and_one_seated_before_is_taken_by_the_leave() {
        let witness = Arc::new(());
        let seat = Seat::empty();

        let seated_before = seat.seated(Arc::clone(&witness)).is_some();
        let taken = seat.left();
        let seated_after = seat.seated(Arc::clone(&witness));
        let held_after = seat.cloned();

        drop(taken);

        assert!(seated_before);
        assert!(seated_after.is_none());
        assert!(held_after.is_none());
        assert_eq!(Arc::strong_count(&witness), 1);
    }

    #[derive(Default)]
    struct Witness {
        ended: AtomicUsize,
    }

    impl Ends for Witness {
        fn end(&self) {
            self.ended.fetch_add(1, Ordering::AcqRel);
        }
    }

    #[test]
    fn a_leave_ends_the_run_it_takes_though_a_clone_is_still_held_elsewhere() {
        let seat = Seat::empty();

        let elsewhere = seat.seated(Witness::default()).expect("seated");

        seat.ended();

        let ended_while_held = elsewhere.ended.load(Ordering::Acquire);

        seat.ended();

        let ended_again = elsewhere.ended.load(Ordering::Acquire);

        assert_eq!(ended_while_held, 1);
        assert_eq!(ended_again, 1);
        assert!(seat.cloned().is_none());
    }

    #[test]
    fn a_restart_ends_the_run_it_replaces_though_a_clone_is_still_held_elsewhere() {
        let seat = Seat::empty();

        let elsewhere = seat.seated(Witness::default()).expect("seated");

        seat.emptied();

        let ended_while_held = elsewhere.ended.load(Ordering::Acquire);
        let held_after = seat.cloned().is_some();
        let next = seat.seated(Witness::default());

        assert_eq!(ended_while_held, 1);
        assert!(!held_after);
        assert!(
            next.is_some(),
            "a restart leaves the seat open for the next run"
        );
        assert_eq!(next.map(|next| next.ended.load(Ordering::Acquire)), Some(0));
    }

    fn heard(title: &str) -> Recording {
        Recording {
            mbid: None,
            title: title.to_owned(),
            artist: "Artist".to_owned(),
            album: "Album".to_owned(),
            length: Some(Duration::from_millis(100)),
        }
    }

    fn held_song() -> (PathBuf, Library) {
        use crate::fixtures::{ALBUM, ARTIST, TITLE, scanned, scratch, tagged_wave};

        let folder = scratch("sync-continuing");

        fs::write(
            folder.join("held.wav"),
            tagged_wave(&[(TITLE, "Held"), (ARTIST, "Artist"), (ALBUM, "Album")]),
        )
        .expect("a song");

        let library = scanned(&folder);
        (folder, library)
    }

    fn device(id: u8, name: &str, this: bool) -> SyncDevice {
        SyncDevice {
            id: DeviceId([id; resonate_sync::DEVICE_BYTES]),
            name: name.to_owned(),
            platform: Platform::Linux,
            online: true,
            nearby: false,
            this,
        }
    }

    #[cfg(feature = "ui")]
    fn handing(id: u8, titles: &[&str]) -> Handoff {
        let device = DeviceId([id; resonate_sync::DEVICE_BYTES]);

        Handoff {
            device,
            stamp: resonate_sync::Stamp { nanos: 1, device },
            rows: titles.iter().map(|title| heard(title)).collect(),
            at: 0,
            position: Duration::ZERO,
            playing: true,
        }
    }

    #[test]
    fn two_devices_sharing_a_name_are_told_apart_by_their_id_and_refused_by_the_name() {
        let devices = vec![
            device(1, "Phone", false),
            device(2, "Phone", false),
            device(3, "Laptop", true),
            device(4, "Tablet", false),
        ];
        let second = devices[1].id.to_string().to_uppercase();

        let by_id = chosen(devices.clone(), &second).expect("chosen");
        let by_name = chosen(devices.clone(), " tablet ").expect("chosen");
        let nobody = chosen(devices.clone(), "Laptop").expect("chosen");
        let ambiguous = chosen(devices.clone(), "phone");

        assert_eq!(by_id.map(|found| found.id), Some(devices[1].id));
        assert_eq!(by_name.map(|found| found.id), Some(devices[3].id));
        assert!(nobody.is_none());
        assert!(matches!(
            ambiguous,
            Err(Error::AmbiguousDevice { ref devices, .. }) if devices.len() == 2
        ));
    }

    #[cfg(feature = "ui")]
    #[test]
    fn two_same_named_devices_each_continue_their_own_queue() {
        let devices = vec![device(1, "Phone", false), device(2, "Phone", false)];
        let handoffs = vec![handing(1, &["One", "Two"]), handing(2, &["Three"])];

        let offers = offered(handoffs.clone(), &devices);
        let first = handoff_of(handoffs.clone(), &devices, &offers[0].id).expect("a handoff");
        let second = handoff_of(handoffs.clone(), &devices, &offers[1].id).expect("a handoff");
        let unknown = handoff_of(handoffs, &devices, "name");

        assert_eq!(offers.len(), 2);
        assert_ne!(offers[0].id, offers[1].id);
        assert_eq!(offers[0].songs, 2);
        assert_eq!(offers[1].songs, 1);
        assert_eq!(first.rows.len(), 2);
        assert_eq!(second.rows[0].title, "Three");
        assert!(unknown.is_none());
    }

    #[test]
    fn a_handoff_carries_its_place_in_the_song_only_when_that_song_is_held_here() {
        let (folder, library) = held_song();
        let rows = [heard("Missing"), heard("Held")];
        let five_seconds = Duration::from_secs(5);

        let whole = continuing(&library, &rows[1..], 0, five_seconds).expect("resolved");
        let behind_a_missing_one = continuing(&library, &rows, 0, five_seconds).expect("resolved");
        let from_the_held_one = continuing(&library, &rows, 1, five_seconds).expect("resolved");
        let with_no_place_given = continuing(&library, &rows, 0, Duration::ZERO).expect("resolved");

        let _ = fs::remove_dir_all(&folder);

        assert_eq!(whole.0.len(), 1);
        assert_eq!(whole.1, Frames(5 * 44_100));
        assert_eq!(behind_a_missing_one.0.len(), 1);
        assert_eq!(behind_a_missing_one.1, Frames(0));
        assert_eq!(from_the_held_one.1, Frames(5 * 44_100));
        assert_eq!(with_no_place_given.1, Frames(0));
    }

    #[test]
    fn a_handoff_of_songs_none_of_which_is_held_continues_from_nothing() {
        let (folder, library) = held_song();

        let nothing =
            continuing(&library, &[heard("Missing")], 0, Duration::from_secs(5)).expect("resolved");

        let _ = fs::remove_dir_all(&folder);

        assert!(nothing.0.is_empty());
        assert_eq!(nothing.1, Frames(0));
    }

    #[test]
    fn the_layout_organise_files_by_is_told_by_a_look_and_a_new_one_moves_the_revision() {
        use resonate_library::Layout;
        use resonate_sync::{Change, Ledger, SpaceId};

        let (folder, library) = held_song();
        let filed_as = Arc::new(FiledAs::default());

        let catalog = Catalogued {
            library: Arc::new(library),
            filed_as: Arc::clone(&filed_as),
            takes_deletions: true,
        };
        let me = Me {
            name: "Desk".into(),
            platform: Platform::Linux,
        };
        let mut ledger = Ledger::in_memory().expect("a ledger");

        ledger.enter_space(SpaceId([8; 16])).expect("a space");

        let told = |ledger: &mut Ledger| {
            ledger.look(&catalog, &me).expect("a look");

            let owed = ledger.owed().expect("owed").into_iter().flatten();
            let layouts = owed
                .filter_map(|change| match change {
                    Change::Layout(note) => Some(note.layout),
                    _ => None,
                })
                .collect::<Vec<_>>();

            ledger
                .sent(&ledger.owed().expect("owed").concat())
                .expect("sent");
            layouts
        };
        let named = "{artist}/{year} {album}/{track} {title}";

        let untold = told(&mut ledger);

        filed_as.told_by(&Config::default());

        let revision = catalog.revision();

        filed_as.told_by(&Config::default());

        let unmoved = catalog.revision();
        let by_default = told(&mut ledger);

        filed_as.told_by(&Config {
            organise_as: Some(Layout::read(named).expect("a layout")),
            ..Config::default()
        });

        let moved = catalog.revision();
        let renamed = told(&mut ledger);
        let again = told(&mut ledger);

        let _ = fs::remove_dir_all(&folder);

        assert!(untold.is_empty());
        assert_eq!(unmoved, revision);
        assert_eq!(by_default, [Layout::default().to_string()]);
        assert_eq!(moved, revision + 1);
        assert_eq!(renamed, [named]);
        assert!(again.is_empty());
    }

    #[test]
    fn a_hidden_song_is_held_so_no_follow_fetches_it_again_and_one_deleted_by_hand_is_not() {
        let (folder, library) = held_song();
        let path = folder.join("held.wav");

        let track = library
            .track_at(&path, None)
            .expect("read")
            .expect("catalogued");

        library.hide_track(track.id, true).expect("hidden");

        let catalog = Catalogued {
            library: Arc::new(library),
            filed_as: Arc::default(),
            takes_deletions: true,
        };

        let hidden = catalog.holds(&heard("Held")).expect("asked");

        fs::remove_file(&path).expect("the song goes");

        let deleted = catalog.holds(&heard("Held")).expect("asked");

        let _ = fs::remove_dir_all(&folder);

        assert!(hidden);
        assert!(!deleted);
    }

    #[test]
    fn a_song_deleted_through_the_library_is_marked_for_the_sync_and_forgiven_by_it() {
        let (folder, library) = held_song();
        let trash = folder.join("trash");

        fs::create_dir_all(&trash).expect("a trash");
        library.trash_into(Some(trash));

        let track = library
            .track_at(&folder.join("held.wav"), None)
            .expect("read")
            .expect("catalogued");
        let catalog = Catalogued {
            library: Arc::new(library),
            filed_as: Arc::default(),
            takes_deletions: true,
        };

        let before = catalog.deleted_here(&heard("Held")).expect("asked");

        catalog.library.delete_tracks(&[track.id]).expect("deleted");

        let after = catalog.deleted_here(&heard("Held")).expect("asked");
        let held = catalog.holds(&heard("Held")).expect("asked");

        catalog.forgive_deletions().expect("forgiven");

        let forgiven = catalog.deleted_here(&heard("Held")).expect("asked");

        let _ = fs::remove_dir_all(&folder);

        assert!(!before);
        assert!(after);
        assert!(!held);
        assert!(!forgiven);
    }

    fn kept_songs(titles: &[&str]) -> (PathBuf, Library, Vec<resonate_core::MediaLocation>) {
        use crate::fixtures::{ALBUM, ARTIST, TITLE, scanned, scratch, tagged_wave};

        let folder = scratch("sync-handoff-order");

        for title in titles {
            fs::write(
                folder.join(format!("{title}.wav")),
                tagged_wave(&[(TITLE, title), (ARTIST, "Artist"), (ALBUM, "Album")]),
            )
            .expect("a song");
        }

        let library = scanned(&folder);
        let locations = titles
            .iter()
            .map(|title| resonate_core::MediaLocation::local(folder.join(format!("{title}.wav"))))
            .collect();
        (folder, library, locations)
    }

    fn named(entries: &[Option<Recording>]) -> Vec<Option<&str>> {
        entries
            .iter()
            .map(|entry| entry.as_ref().map(|recording| recording.title.as_str()))
            .collect()
    }

    #[test]
    fn a_bookmark_kept_on_one_desktop_is_kept_named_and_forgotten_on_another_holding_the_song() {
        use resonate_sync::{Ledger, SpaceId};

        let (desk_folder, desk_library, desk_songs) = kept_songs(&["Slow Water"]);
        let (laptop_folder, laptop_library, laptop_songs) = kept_songs(&["Slow Water"]);
        let track_of = |library: &Library, songs: &[resonate_core::MediaLocation]| {
            library
                .track_at(songs[0].as_path().expect("a file"), None)
                .expect("read")
                .expect("a row")
                .id
        };

        let desk_track = track_of(&desk_library, &desk_songs);
        let laptop_track = track_of(&laptop_library, &laptop_songs);
        let desk = Catalogued {
            library: Arc::new(desk_library),
            filed_as: Arc::default(),
            takes_deletions: true,
        };
        let laptop = Catalogued {
            library: Arc::new(laptop_library),
            filed_as: Arc::default(),
            takes_deletions: true,
        };
        let me = |name: &str| Me {
            name: name.into(),
            platform: Platform::Linux,
        };
        let ledger = || {
            let mut ledger = Ledger::in_memory().expect("a ledger");

            ledger.enter_space(SpaceId([7; 16])).expect("a space");
            ledger
        };
        let mut desk_ledger = ledger();
        let mut laptop_ledger = ledger();
        let told = |ledger: &mut Ledger, catalog: &Catalogued, name: &str| {
            ledger.look(catalog, &me(name)).expect("a look");

            let owed = ledger
                .owed()
                .expect("owed")
                .into_iter()
                .flatten()
                .collect::<Vec<_>>();

            ledger.sent(&owed).expect("sent");
            owed
        };
        let places = |catalog: &Catalogued, track| {
            catalog
                .library
                .bookmarks_of(track)
                .expect("read")
                .into_iter()
                .map(|mark| (mark.at, mark.name))
                .collect::<Vec<_>>()
        };

        desk.library
            .add_bookmark(desk_track, Duration::from_millis(1_250), Some("Chorus"))
            .expect("kept");

        let from_the_desk = told(&mut desk_ledger, &desk, "Desk");

        laptop_ledger
            .arrived(&laptop, &from_the_desk)
            .expect("arrived");

        let landed = places(&laptop, laptop_track);
        let mark = laptop
            .library
            .bookmarks_of(laptop_track)
            .expect("read")
            .remove(0)
            .id;

        laptop
            .library
            .rename_bookmark(mark, Some("Hook"))
            .expect("renamed");

        let from_the_laptop = told(&mut laptop_ledger, &laptop, "Laptop");

        desk_ledger
            .arrived(&desk, &from_the_laptop)
            .expect("arrived");

        let renamed = places(&desk, desk_track);

        laptop.library.forget_bookmark(mark).expect("forgotten");

        let forgotten = told(&mut laptop_ledger, &laptop, "Laptop");

        desk_ledger.arrived(&desk, &forgotten).expect("arrived");

        assert_eq!(
            landed,
            [(Duration::from_millis(1_250), Some("Chorus".to_owned()))]
        );
        assert_eq!(
            renamed,
            [(Duration::from_millis(1_250), Some("Hook".to_owned()))]
        );
        assert!(places(&desk, desk_track).is_empty());

        let _ = fs::remove_dir_all(desk_folder);
        let _ = fs::remove_dir_all(laptop_folder);
    }

    #[test]
    fn a_song_from_another_device_named_otherwise_stays_in_its_playlist_and_favourites_and_settles_once()
     {
        use std::io::Cursor;

        use resonate_library::{DeliveryFolder, Layout};
        use resonate_sync::{Change, Ledger, SpaceId};

        use crate::fixtures::{ALBUM, ARTIST, TITLE, tagged_wave};

        let (folder, there, locations) = kept_songs(&["The Lighthouse (2011 Remaster)"]);

        there
            .start_playlist("Mix", &[Cut::whole(locations[0].clone())])
            .expect("a playlist");

        let sender = Catalogued {
            library: Arc::new(there),
            filed_as: Arc::default(),
            takes_deletions: true,
        };
        let asked = sender.playlists().expect("the playlists")[0].entries[0]
            .clone()
            .expect("a named song");

        sender.favour(&asked, true).expect("a favourite");

        let received = folder.join("received");

        fs::create_dir_all(&received).expect("a music folder");

        let here = Library::open_in_memory().expect("a catalog");

        here.deliver_into(Some(DeliveryFolder {
            path: received,
            layout: Layout::default(),
        }));

        let filed = here
            .file_song_from_elsewhere(
                &asked,
                &HeldTags::default(),
                "wav",
                &mut Cursor::new(tagged_wave(&[
                    (TITLE, "The Lighthouse"),
                    (ARTIST, "Artist"),
                    (ALBUM, "Album"),
                ])),
            )
            .expect("a song filed");
        let receiver = Catalogued {
            library: Arc::new(here),
            filed_as: Arc::default(),
            takes_deletions: true,
        };
        let me = |name: &str| Me {
            name: name.into(),
            platform: Platform::Linux,
        };
        let ledger = || {
            let mut ledger = Ledger::in_memory().expect("a ledger");

            ledger.enter_space(SpaceId([7; 16])).expect("a space");
            ledger
        };
        let mut sending = ledger();
        let mut receiving = ledger();

        sending.look(&sender, &me("Desk")).expect("a look");

        let told = sending
            .owed()
            .expect("owed")
            .into_iter()
            .flatten()
            .collect::<Vec<_>>();

        receiving.arrived(&receiver, &told).expect("arrived");

        let written_at = receiver.revision();
        let settled = receiving.settle(&receiver).expect("settled");

        receiving.look(&receiver, &me("Laptop")).expect("a look");

        let echoed = receiving
            .owed()
            .expect("owed")
            .into_iter()
            .flatten()
            .collect::<Vec<_>>();
        let settled_again = receiving.settle(&receiver).expect("settled");

        let _ = fs::remove_dir_all(&folder);

        assert!(matches!(filed, SongFiled::Filed(_)), "{filed:?}");
        assert_eq!((settled, settled_again), (0, 0));
        assert_eq!(receiver.revision(), written_at);
        assert_eq!(
            named(&receiver.playlists().expect("the playlists")[0].entries),
            [Some("The Lighthouse")]
        );
        assert_eq!(
            receiver
                .favourites()
                .expect("the favourites")
                .iter()
                .map(|recording| recording.title.as_str())
                .collect::<Vec<_>>(),
            ["The Lighthouse"]
        );
        assert!(
            !echoed
                .iter()
                .any(|change| matches!(change, Change::Playlist(_) | Change::Favourite(_))),
            "{echoed:?}"
        );
    }

    struct TakenAtOnce;

    impl resonate_library::Trashes for TakenAtOnce {
        fn trash(&self, file: &Path) -> resonate_library::Removal {
            fs::remove_file(file).expect("the file is taken");
            resonate_library::Removal::Removed
        }
    }

    #[test]
    fn a_song_deleted_from_every_desktop_goes_from_the_one_that_lets_it_and_stays_on_the_one_that_does_not()
     {
        use resonate_sync::{Ledger, SpaceId};

        let desktop = |takes_deletions: bool| {
            let (folder, library, locations) = kept_songs(&["A", "B"]);

            library.trash_through(Some(Arc::new(TakenAtOnce)));

            let catalog = Catalogued {
                library: Arc::new(library),
                filed_as: Arc::default(),
                takes_deletions,
            };
            let mut ledger = Ledger::in_memory().expect("a ledger");

            ledger.enter_space(SpaceId([9; 16])).expect("a space");
            (folder, catalog, locations, ledger)
        };
        let me = Me {
            name: "Desk".into(),
            platform: Platform::Linux,
        };
        let track_of = |catalog: &Catalogued, location: &resonate_core::MediaLocation| {
            let path = location.as_path().expect("a file");
            catalog
                .library
                .track_at(path, None)
                .expect("a read")
                .map(|track| track.id)
        };
        let (desk_folder, desk, desk_songs, mut desk_ledger) = desktop(true);
        let (laptop_folder, laptop, laptop_songs, mut laptop_ledger) = desktop(true);
        let (study_folder, study, study_songs, mut study_ledger) = desktop(false);

        let a = track_of(&desk, &desk_songs[0]).expect("scanned");
        let b = track_of(&desk, &desk_songs[1]).expect("scanned");

        desk.library.delete_tracks(&[b]).expect("deleted here");
        desk.library
            .delete_tracks_everywhere(&[a])
            .expect("deleted everywhere");
        desk_ledger.look(&desk, &me).expect("a look");

        let told = desk_ledger
            .owed()
            .expect("owed")
            .into_iter()
            .flatten()
            .collect::<Vec<_>>();

        laptop_ledger.arrived(&laptop, &told).expect("arrived");
        study_ledger.arrived(&study, &told).expect("arrived");

        let laptop_a = track_of(&laptop, &laptop_songs[0]);
        let laptop_b = track_of(&laptop, &laptop_songs[1]);
        let study_a = track_of(&study, &study_songs[0]);
        let a_on_disk = [&laptop_songs[0], &study_songs[0]]
            .map(|location| location.as_path().is_some_and(Path::exists));
        let refused_marked = study_ledger.deleted_everywhere(&heard("A"));

        for folder in [desk_folder, laptop_folder, study_folder] {
            let _ = fs::remove_dir_all(&folder);
        }

        assert!(laptop_a.is_none());
        assert!(laptop_b.is_some());
        assert!(study_a.is_some());
        assert_eq!(a_on_disk, [false, true]);
        assert!(refused_marked.expect("asked"));
        assert!(
            laptop
                .library
                .deleted_recording(&heard("A"))
                .expect("asked")
        );
    }

    fn handed_titles(resumed: &Resumed) -> Vec<&str> {
        resumed.rows.iter().map(|row| row.title.as_str()).collect()
    }

    #[test]
    fn a_shuffled_queue_is_handed_off_in_the_order_it_plays_at_the_song_heard() {
        let (folder, library, locations) = kept_songs(&["A", "B", "C"]);
        let rows = locations
            .into_iter()
            .map(|location| resonate_core::Resumable {
                location,
                span: None,
                held: None,
            })
            .collect();

        library
            .keep_resumption(
                resonate_core::ZoneId::FIRST,
                &resonate_core::Resumption {
                    rows,
                    order: vec![2, 0, 1],
                    row: 1,
                    at: Frames(3 * 44_100),
                    shuffle: true,
                    repeat: None,
                    next: None,
                },
            )
            .expect("a resumption kept");

        let catalogued = Catalogued {
            library: Arc::new(library),
            filed_as: Arc::default(),
            takes_deletions: true,
        };

        let resumed = catalogued
            .resumption()
            .expect("answered")
            .expect("a resumption");

        let _ = fs::remove_dir_all(&folder);

        assert_eq!(handed_titles(&resumed), ["C", "A", "B"]);
        assert_eq!(resumed.at, 1);
        assert_eq!(resumed.position, Duration::from_secs(3));
    }

    #[test]
    fn a_queue_cleared_on_the_desktop_withdraws_its_handoff_and_an_older_note_never_brings_it_back()
    {
        use resonate_sync::{Change, Handoff, Ledger, SpaceId};

        let (folder, library, locations) = kept_songs(&["A", "B", "C"]);
        let rows = locations
            .into_iter()
            .map(|location| resonate_core::Resumable {
                location,
                span: None,
                held: None,
            })
            .collect();
        let catalogued = Catalogued {
            library: Arc::new(library),
            filed_as: Arc::default(),
            takes_deletions: true,
        };
        let me = Me {
            name: "Desk".into(),
            platform: Platform::Linux,
        };
        let ledger = || {
            let mut ledger = Ledger::in_memory().expect("a ledger");

            ledger.enter_space(SpaceId([6; 16])).expect("a space");
            ledger
        };
        let mut desk = ledger();
        let mut laptop = ledger();

        let told = |desk: &mut Ledger| {
            desk.look(&catalogued, &me).expect("a look");

            let owed = desk
                .owed()
                .expect("owed")
                .into_iter()
                .flatten()
                .collect::<Vec<_>>();

            desk.sent(&owed).expect("sent");
            owed
        };
        let handed_to = |laptop: &Ledger, desk: &Ledger| -> Option<Handoff> {
            laptop
                .handoffs()
                .expect("handoffs")
                .into_iter()
                .find(|handoff| handoff.device == desk.device())
        };

        catalogued
            .library
            .keep_resumption(
                resonate_core::ZoneId::FIRST,
                &resonate_core::Resumption {
                    rows,
                    order: vec![2, 0, 1],
                    row: 1,
                    at: Frames(3 * 44_100),
                    shuffle: true,
                    repeat: None,
                    next: None,
                },
            )
            .expect("a resumption kept");

        let handed = told(&mut desk);

        laptop.arrived(&catalogued, &handed).expect("arrived");

        let held = handed_to(&laptop, &desk).expect("the queue handed off");

        catalogued
            .library
            .keep_resumption(
                resonate_core::ZoneId::FIRST,
                &resonate_core::Resumption::default(),
            )
            .expect("a cleared queue kept");

        let withdrawn = told(&mut desk);

        laptop.arrived(&catalogued, &withdrawn).expect("arrived");

        let cleared = handed_to(&laptop, &desk).expect("the withdrawal");

        laptop.arrived(&catalogued, &handed).expect("arrived again");

        let after_the_older_note = handed_to(&laptop, &desk).expect("the withdrawal");

        let _ = fs::remove_dir_all(&folder);

        assert_eq!(
            held.rows
                .iter()
                .map(|row| row.title.as_str())
                .collect::<Vec<_>>(),
            ["C", "A", "B"]
        );
        assert_eq!(held.at, 1);
        assert_eq!(held.position, Duration::from_secs(3));
        assert!(
            withdrawn
                .iter()
                .any(|change| matches!(change, Change::Handoff(_)))
        );
        assert!(cleared.rows.is_empty());
        assert_eq!(after_the_older_note, cleared);
    }

    #[test]
    fn a_song_heard_that_the_catalog_cannot_name_hands_off_the_next_one_named_from_its_start() {
        let (folder, library, locations) = kept_songs(&["A", "C"]);
        let unscanned = resonate_core::MediaLocation::local(folder.join("B.wav"));

        let rows = [locations[0].clone(), unscanned, locations[1].clone()]
            .into_iter()
            .map(|location| resonate_core::Resumable {
                location,
                span: None,
                held: None,
            })
            .collect();

        library
            .keep_resumption(
                resonate_core::ZoneId::FIRST,
                &resonate_core::Resumption {
                    rows,
                    order: vec![0, 1, 2],
                    row: 1,
                    at: Frames(3 * 44_100),
                    shuffle: false,
                    repeat: None,
                    next: None,
                },
            )
            .expect("a resumption kept");

        let catalogued = Catalogued {
            library: Arc::new(library),
            filed_as: Arc::default(),
            takes_deletions: true,
        };

        let resumed = catalogued
            .resumption()
            .expect("answered")
            .expect("a resumption");

        let _ = fs::remove_dir_all(&folder);

        assert_eq!(handed_titles(&resumed), ["A", "C"]);
        assert_eq!(resumed.at, 1);
        assert_eq!(resumed.position, Duration::ZERO);
    }
}
