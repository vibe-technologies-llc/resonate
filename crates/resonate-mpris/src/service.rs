use std::{
    collections::HashMap,
    mem::ManuallyDrop,
    process,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

use ahash::AHashMap;
use crossbeam_channel::{Receiver, Sender, TrySendError, bounded};
use parking_lot::RwLock;
use resonate_core::{Frames, Speed, TrackId, Volume, ZoneId};
use resonate_engine::{
    CoverArt, MediaInfo, PlaybackState, Player, PlayerState, QueueItem, QueueRows, RepeatMode,
    Seeks, TagsRead, TrackState,
};
use zbus::{
    OwnedObjectPath, OwnedVariant,
    fdo::{NameLostStream, RequestNameFlags, RequestNameReply},
    names::{OwnedUniqueName, WellKnownName},
};

use crate::{
    BusOp, Error, Heard, Host, PlaylistInfo, PlaylistOrder, Playlists, Result,
    art::Pictures,
    blocking::{Arrivals, Connection, InterfaceRef, block_on, connection, fdo::DBusProxy},
    bluez::Headsets,
    desktop::Errands,
    interfaces::{Owed, OwnInterface, PlayerInterface, Root, RowArt, Shared, waiting_to_play},
    notify::{Shown, shown},
    pacing::{Nudge, POLL, Pace, Seen},
    playlists::{PlaylistsInterface, listed, moved},
    reopening::Reopening,
    track::{
        PlaybackStatus, Sleep, metadata, micros, no_track, playing_digest, queued_metadata,
        sleep_status, sounding, track_path,
    },
    tracklist::{Change, Edit, Sample, TrackList, after_row, change_between},
};

pub(crate) const OBJECT_PATH: &str = "/org/mpris/MediaPlayer2";
pub(crate) const BUS_NAME: &str = "org.mpris.MediaPlayer2.resonate";
const HEARD_READ_EVERY: Duration = Duration::from_secs(1);
const WAITING_TELLS: usize = 4;
const ANNOUNCE_BUDGET: Duration = Duration::from_millis(100);
pub(crate) const INSTANCES: u32 = 16;
pub(crate) const ZONE_PREFIX: &str = "zone";

struct Claimed {
    name: RwLock<WellKnownName<'static>>,
    connection: RwLock<Option<Connection>>,
}

impl Claimed {
    fn wanting(name: WellKnownName<'static>) -> Self {
        Self {
            name: RwLock::new(name),
            connection: RwLock::new(None),
        }
    }

    fn name(&self) -> WellKnownName<'static> {
        self.name.read().clone()
    }

    fn moved_to(&self, name: WellKnownName<'static>) {
        *self.name.write() = name;
    }

    fn took(&self, name: WellKnownName<'static>, connection: Connection) {
        *self.name.write() = name;
        *self.connection.write() = Some(connection);
    }

    fn unique_name(&self) -> Option<OwnedUniqueName> {
        self.connection.read().as_ref()?.unique_name().cloned()
    }

    fn let_go(&self) -> Option<Connection> {
        self.connection.write().take()
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Told {
    pub summary: String,
    pub body: String,
    pub picture: Option<CoverArt>,
}

#[derive(Clone)]
pub struct Teller {
    tells: Sender<Told>,
}

impl Teller {
    pub fn tell(&self, told: Told) {
        if let Err(TrySendError::Full(_)) = self.tells.try_send(told) {
            tracing::debug!("the desktop is still being told the last thing it was");
        }
    }
}

pub struct Mpris {
    tells: Sender<Told>,
    service: Service,
    #[cfg(any(windows, target_os = "macos"))]
    transport: Option<JoinHandle<()>>,
    stop: Arc<AtomicBool>,
    shared: Arc<Shared>,
}

enum Service {
    Bus(OnTheBus),
    #[cfg(any(windows, target_os = "macos"))]
    Pipe(OnThePipe),
}

#[cfg(windows)]
type Serving = crate::pipe::Serving;

#[cfg(target_os = "macos")]
type Serving = crate::socket::Serving;

#[cfg(any(windows, target_os = "macos"))]
struct OnThePipe {
    serving: Serving,
    toasts: Option<JoinHandle<()>>,
}

struct OnTheBus {
    claimed: Arc<Claimed>,
    thread: Option<JoinHandle<()>>,
}

impl Mpris {
    pub fn start(
        zone: ZoneId,
        player: Arc<Player>,
        host: Arc<dyn Host>,
        playlists: Option<Arc<dyn Playlists>>,
    ) -> Result<Self> {
        let shared = Arc::new(Shared {
            player,
            host,
            pictures: Pictures::default(),
            owed: Owed::default(),
            nudge: Nudge::default(),
        });
        let stop = Arc::new(AtomicBool::new(false));
        let (tells, told) = bounded(WAITING_TELLS);

        let service = Self::served(zone, &shared, playlists, &told, &stop)?;
        #[cfg(any(windows, target_os = "macos"))]
        let transport = transporting(&shared, &stop);

        Ok(Self {
            tells,
            service,
            #[cfg(any(windows, target_os = "macos"))]
            transport,
            stop,
            shared,
        })
    }

    #[cfg(all(unix, not(target_os = "macos")))]
    fn served(
        zone: ZoneId,
        shared: &Arc<Shared>,
        playlists: Option<Arc<dyn Playlists>>,
        told: &Receiver<Told>,
        stop: &Arc<AtomicBool>,
    ) -> Result<Service> {
        OnTheBus::start(zone, shared, playlists, told, stop).map(Service::Bus)
    }

    #[cfg(any(windows, target_os = "macos"))]
    fn served(
        zone: ZoneId,
        shared: &Arc<Shared>,
        playlists: Option<Arc<dyn Playlists>>,
        told: &Receiver<Told>,
        stop: &Arc<AtomicBool>,
    ) -> Result<Service> {
        match OnTheBus::start(zone, shared, playlists.clone(), told, stop) {
            Ok(bus) => Ok(Service::Bus(bus)),

            Err(error) => {
                tracing::debug!(%error, "no session bus; the player is served on a pipe");

                let answering = Arc::new(crate::answering::Answering::over(
                    Arc::clone(shared),
                    playlists,
                ));
                let serving = Serving::start(zone, answering)?;
                Ok(Service::Pipe(OnThePipe {
                    serving,
                    toasts: toasting(shared, told, stop),
                }))
            }
        }
    }

    pub fn name(&self) -> WellKnownName<'static> {
        match &self.service {
            Service::Bus(bus) => bus.claimed.name(),
            #[cfg(any(windows, target_os = "macos"))]
            Service::Pipe(pipe) => pipe.serving.name(),
        }
    }

    pub fn unique_name(&self) -> Option<OwnedUniqueName> {
        match &self.service {
            Service::Bus(bus) => bus.claimed.unique_name(),
            #[cfg(any(windows, target_os = "macos"))]
            Service::Pipe(_) => None,
        }
    }

    pub fn teller(&self) -> Teller {
        Teller {
            tells: self.tells.clone(),
        }
    }

    pub fn shutdown(mut self) {
        self.stop_thread();
    }

    fn stop_thread(&mut self) {
        self.stop.store(true, Ordering::Release);
        self.shared.nudge.nudge();

        match &mut self.service {
            Service::Bus(bus) => bus.rest(),
            #[cfg(any(windows, target_os = "macos"))]
            Service::Pipe(pipe) => pipe.rest(),
        }

        #[cfg(any(windows, target_os = "macos"))]
        if let Some(transport) = self.transport.take() {
            let _ = transport.join();
        }

        self.shared.pictures.forget();
    }
}

#[cfg(any(windows, target_os = "macos"))]
impl OnThePipe {
    fn rest(&mut self) {
        if let Some(toasts) = self.toasts.take() {
            let _ = toasts.join();
        }

        self.serving.rest();
    }
}

#[cfg(any(windows, target_os = "macos"))]
fn toasting(
    shared: &Arc<Shared>,
    told: &Receiver<Told>,
    stop: &Arc<AtomicBool>,
) -> Option<JoinHandle<()>> {
    let shared = Arc::clone(shared);
    let told = told.clone();
    let stop = Arc::clone(stop);

    let spawned = thread::Builder::new()
        .name("resonate-toasts".to_owned())
        .spawn(move || toast_what_plays(&shared, &told, &stop));

    match spawned {
        Ok(toasts) => Some(toasts),

        Err(error) => {
            tracing::warn!(%error, "a track change will not be told to the desktop");
            None
        }
    }
}

#[cfg(any(windows, target_os = "macos"))]
fn transporting(shared: &Arc<Shared>, stop: &Arc<AtomicBool>) -> Option<JoinHandle<()>> {
    if !shared.host.answers_media_keys() {
        return None;
    }

    let shared = Arc::clone(shared);
    let stop = Arc::clone(stop);

    let spawned = thread::Builder::new()
        .name("resonate-transport".to_owned())
        .spawn(move || transport_what_plays(&shared, &stop));

    match spawned {
        Ok(transport) => Some(transport),

        Err(error) => {
            tracing::warn!(%error, "media keys and the system's media controls are unavailable");
            None
        }
    }
}

#[cfg(windows)]
fn transport_what_plays(shared: &Arc<Shared>, stop: &AtomicBool) {
    if let Err(error) = crate::apartment::enter_the_apartment() {
        tracing::warn!(%error, "media keys and the Windows media controls are unavailable");
        return;
    }

    let mut transport = match crate::smtc::Transport::open(shared) {
        Ok(transport) => transport,

        Err(error) => {
            tracing::warn!(%error, "media keys and the Windows media controls are unavailable");
            return;
        }
    };

    let mut watched = snapshot(shared, None, None);

    transport.tell(controls_of(&watched), true);

    while !stop.load(Ordering::Acquire) {
        thread::sleep(POLL);

        let next = snapshot(shared, None, Some(&watched));

        transport.tell(controls_of(&next), watched.seeks != next.seeks);
        watched = next;
    }

    transport.close();
}

#[cfg(target_os = "macos")]
fn transport_what_plays(shared: &Arc<Shared>, stop: &AtomicBool) {
    let mut transport = crate::nowplaying::Transport::open(shared);

    let mut watched = snapshot(shared, None, None);

    transport.tell(controls_of(&watched), true);

    while !stop.load(Ordering::Acquire) {
        transport.answer_within(POLL);

        let next = snapshot(shared, None, Some(&watched));

        transport.tell(controls_of(&next), watched.seeks != next.seeks);
        watched = next;
    }

    transport.close();
}

#[cfg(any(windows, target_os = "macos"))]
fn controls_of(now: &Watched) -> crate::transport::Controls {
    use crate::transport::{Buttons, Controls, Displayed, Status, Timeline};

    let displayed = now
        .shown
        .as_ref()
        .zip(now.described.info.as_ref())
        .map(|(shown, info)| Displayed::of(&info.tags, &shown.summary, now.described.art.clone()));
    let timeline = now
        .described
        .track
        .zip(now.playhead)
        .map(|(track, playhead)| {
            Timeline::of(
                playhead.position,
                track.duration,
                playhead.rate,
                now.can_seek,
            )
        });

    Controls {
        status: Some(Status::of(now.playback, now.can_play)),
        buttons: Buttons::of(
            now.can_play,
            now.can_pause,
            now.can_go_next,
            now.can_go_previous,
        ),
        #[cfg(any(windows, test))]
        shuffle: now.shuffle,
        #[cfg(any(windows, test))]
        repeat: Some(now.repeat),
        displayed,
        timeline,
    }
}

impl OnTheBus {
    fn start(
        zone: ZoneId,
        shared: &Arc<Shared>,
        playlists: Option<Arc<dyn Playlists>>,
        told: &Receiver<Told>,
        stop: &Arc<AtomicBool>,
    ) -> Result<Self> {
        let linking = Linking {
            zone,
            shared: Arc::clone(shared),
            playlists,
            claimed: Arc::new(Claimed::wanting(preferred_name(zone)?)),
            stop: Arc::clone(stop),
        };
        let claimed = Arc::clone(&linking.claimed);

        let link = linking.open()?;
        let told = told.clone();

        let spawned = thread::Builder::new()
            .name("resonate-mpris".to_owned())
            .spawn(move || announce(&linking, link, &told));

        match spawned {
            Ok(thread) => Ok(Self {
                claimed,
                thread: Some(thread),
            }),

            Err(_) => {
                if let Some(connection) = claimed.let_go() {
                    let _ = connection.close();
                }
                Err(Error::ThreadStopped)
            }
        }
    }

    fn rest(&mut self) {
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }

        if let Some(connection) = self.claimed.let_go() {
            hand_back(&connection, &self.claimed.name());

            let _ = connection.close();
        }
    }
}

impl Drop for Mpris {
    fn drop(&mut self) {
        self.stop_thread();
    }
}

struct Linking {
    zone: ZoneId,
    shared: Arc<Shared>,
    playlists: Option<Arc<dyn Playlists>>,
    claimed: Arc<Claimed>,
    stop: Arc<AtomicBool>,
}

impl Linking {
    fn open(&self) -> Result<Link> {
        let link = Link::over(self.served()?, self.playlists.is_some())?;
        let losses = name_losses(&link.connection);
        let name = claim(&link.connection, self.zone)?;

        self.claimed.took(name, link.connection.clone());

        if let Some(losses) = losses {
            watch_the_name(
                link.connection.clone(),
                self.zone,
                Arc::clone(&self.claimed),
                Arc::clone(&self.stop),
                losses,
            );
        }

        tracing::info!(name = %self.claimed.name(), "the MPRIS interface is on the session bus");
        Ok(link)
    }

    fn served(&self) -> Result<Connection> {
        let mut builder = connection::Builder::session()
            .map_err(|source| Error::bus(BusOp::Connect, source))?
            .serve_at(
                OBJECT_PATH,
                Root {
                    shared: Arc::clone(&self.shared),
                },
            )
            .map_err(|source| Error::bus(BusOp::Serve, source))?
            .serve_at(
                OBJECT_PATH,
                PlayerInterface {
                    shared: Arc::clone(&self.shared),
                },
            )
            .map_err(|source| Error::bus(BusOp::Serve, source))?
            .serve_at(
                OBJECT_PATH,
                TrackList {
                    shared: Arc::clone(&self.shared),
                },
            )
            .map_err(|source| Error::bus(BusOp::Serve, source))?
            .serve_at(
                OBJECT_PATH,
                OwnInterface {
                    shared: Arc::clone(&self.shared),
                },
            )
            .map_err(|source| Error::bus(BusOp::Serve, source))?;

        if let Some(playlists) = self.playlists.clone() {
            builder = builder
                .serve_at(OBJECT_PATH, PlaylistsInterface { playlists })
                .map_err(|source| Error::bus(BusOp::Serve, source))?;
        }

        builder
            .build()
            .map_err(|source| Error::bus(BusOp::Connect, source))
    }

    fn kept(&self, link: Option<Link>, reopening: &mut Reopening) -> Option<Link> {
        match link {
            Some(link) if !link.connection.is_closed() => Some(link),

            Some(_) => {
                tracing::warn!(
                    "the session bus closed the player's connection; claiming its name again on another"
                );
                self.claimed.let_go();
                self.reopened(reopening)
            }

            None => self.reopened(reopening),
        }
    }

    fn reopened(&self, reopening: &mut Reopening) -> Option<Link> {
        if !reopening.due(Instant::now()) {
            return None;
        }
        self.open()
            .inspect_err(|error| {
                tracing::warn!(%error, "the player could not be put on the session bus again");
            })
            .ok()
    }
}

struct Link {
    connection: Connection,
    root: InterfaceRef<Root>,
    player: InterfaceRef<PlayerInterface>,
    tracks: InterfaceRef<TrackList>,
    ours: InterfaceRef<OwnInterface>,
    collected: Option<InterfaceRef<PlaylistsInterface>>,
}

impl Link {
    fn over(connection: Connection, collects: bool) -> Result<Self> {
        let server = connection.object_server();
        let served = |source| Error::bus(BusOp::Serve, source);

        let root = server.interface(OBJECT_PATH).map_err(served)?;
        let player = server.interface(OBJECT_PATH).map_err(served)?;
        let tracks = server.interface(OBJECT_PATH).map_err(served)?;
        let ours = server.interface(OBJECT_PATH).map_err(served)?;
        let collected = match collects {
            true => Some(server.interface(OBJECT_PATH).map_err(served)?),
            false => None,
        };

        Ok(Self {
            connection,
            root,
            player,
            tracks,
            ours,
            collected,
        })
    }

    fn publish(&self, shared: &Arc<Shared>, before: &Watched, now: &Watched, seeked: Option<i64>) {
        publish(&self.player, before, now);
        publish_root(&self.root, before, now);
        publish_ours(&self.ours, before, now);
        publish_tracks(&self.tracks, shared, before, now);

        if let Some(collected) = self.collected.as_ref() {
            publish_playlists(collected, &before.playlists, &now.playlists);
        }

        if let Some(position) = seeked {
            emit_seeked(&self.player, position);
        }
    }
}

fn preferred_name(zone: ZoneId) -> Result<WellKnownName<'static>> {
    WellKnownName::try_from(bus_name_of(zone))
        .map_err(|source| Error::bus(BusOp::ClaimName, source))
}

fn claim(connection: &Connection, zone: ZoneId) -> Result<WellKnownName<'static>> {
    let preferred = preferred_name(zone)?;

    if owned(connection, &preferred)? {
        return Ok(preferred);
    }

    tracing::debug!(%zone, "another player already owns the preferred bus name");
    instances(connection, zone, preferred)
}

fn instances(
    connection: &Connection,
    zone: ZoneId,
    fallback: WellKnownName<'static>,
) -> Result<WellKnownName<'static>> {
    let mut taken = fallback;

    for attempt in 1..=INSTANCES {
        let name = WellKnownName::try_from(instance_name(zone, attempt))
            .map_err(|source| Error::bus(BusOp::ClaimName, source))?;

        if owned(connection, &name)? {
            return Ok(name);
        }

        taken = name;
    }

    Err(Error::NameTaken { name: taken.into() })
}

fn name_losses(connection: &Connection) -> Option<Arrivals<NameLostStream>> {
    let subscribed = DBusProxy::new(connection)
        .map_err(|source| Error::bus(BusOp::Connect, source))
        .and_then(|bus| {
            bus.receive_name_lost()
                .map_err(|source| Error::bus(BusOp::Listen, source))
        });

    match subscribed {
        Ok(losses) => Some(losses),

        Err(error) => {
            tracing::warn!(%error, "a bus name taken away by another player will go unnoticed");
            None
        }
    }
}

fn watch_the_name(
    connection: Connection,
    zone: ZoneId,
    claimed: Arc<Claimed>,
    stop: Arc<AtomicBool>,
    losses: Arrivals<NameLostStream>,
) {
    let watching = thread::Builder::new()
        .name("resonate-mpris-name".to_owned())
        .spawn(move || {
            let mut losses = ManuallyDrop::new(losses);

            for loss in losses.by_ref() {
                if stop.load(Ordering::Acquire) {
                    break;
                }

                let Ok(args) = loss.args() else {
                    continue;
                };
                let lost = claimed.name();

                if args.name().as_str() != lost.as_str() {
                    continue;
                }
                match instances(&connection, zone, lost.clone()) {
                    Ok(name) => {
                        tracing::warn!(%lost, %name, "another player took the bus name; serving under an instance name instead");
                        claimed.moved_to(name);
                    }

                    Err(error) => {
                        tracing::warn!(%error, %lost, "the bus name was taken away and no instance name was free");
                        break;
                    }
                }
            }
        });

    if watching.is_err() {
        tracing::warn!("a bus name taken away by another player will go unnoticed");
    }
}

fn hand_back(connection: &Connection, name: &WellKnownName<'static>) {
    if let Err(source) = connection.release_name(name.clone()) {
        let error = Error::bus(BusOp::ReleaseName, source);

        tracing::debug!(%error, %name, "the bus name was left to the connection closing rather than handed back");
    }
}

pub(crate) fn bus_name_of(zone: ZoneId) -> String {
    match zone.is_first() {
        true => BUS_NAME.to_owned(),
        false => format!("{BUS_NAME}.{ZONE_PREFIX}{zone}"),
    }
}

pub(crate) fn instance_name(zone: ZoneId, attempt: u32) -> String {
    let instance = match attempt {
        1 => format!("{BUS_NAME}.instance{}", process::id()),
        other => format!("{BUS_NAME}.instance{}-{other}", process::id()),
    };
    match zone.is_first() {
        true => instance,
        false => format!("{instance}.{ZONE_PREFIX}{zone}"),
    }
}

fn owned(connection: &Connection, name: &WellKnownName<'static>) -> Result<bool> {
    let flags = RequestNameFlags::DO_NOT_QUEUE | RequestNameFlags::ALLOW_REPLACEMENT;
    match connection.request_name_with_flags(name.clone(), flags) {
        Ok(reply) => Ok(reply == RequestNameReply::PrimaryOwner),
        Err(zbus::Error::NameTaken) => Ok(false),
        Err(source) => Err(Error::bus(BusOp::ClaimName, source)),
    }
}

#[derive(Default)]
struct Collection {
    revision: Option<u64>,
    rows: Arc<[PlaylistInfo]>,
    playing: Option<PlaylistInfo>,
}

struct Watched {
    queue: QueueRows,
    listed: Arc<[Arc<QueueItem>]>,
    rows_revision: u64,
    playlists: Collection,
    playback: PlaybackState,
    repeat: RepeatMode,
    shuffle: bool,
    volume: Volume,
    rate: Speed,
    track: Option<TrackId>,
    metadata: Arc<HashMap<String, OwnedVariant>>,
    described: Described,
    heard: Reading,
    shown: Option<Shown>,
    can_go_next: bool,
    can_go_previous: bool,
    can_play: bool,
    can_pause: bool,
    can_seek: bool,
    seeks: Seeks,
    sleep: Sleep,
    waiting: u32,
    playhead: Option<Playhead>,
    reads: u64,
    identity: String,
    zone: String,
}

impl Watched {
    fn sampled(&self) -> Sample<'_> {
        Sample {
            rows: &self.listed,
            revision: self.rows_revision,
        }
    }
}

#[derive(Clone, Copy)]
struct Playhead {
    position: Frames,
    rate: u32,
}

fn announce(linking: &Linking, link: Link, told: &Receiver<Told>) {
    let shared = &linking.shared;
    let playlists = linking.playlists.as_ref();
    let errands = Errands::start(shared);
    let headsets = Headsets::start(shared);
    let heard_from = told;
    let mut told = None;

    let mut watched = snapshot(shared, playlists, None);
    let mut link = Some(link);
    let mut reopening = Reopening::default();
    let mut pace = Pace::default();
    let mut wait = POLL;

    while !linking.stop.load(Ordering::Acquire) {
        let waited = shared.nudge.waited(wait);

        if linking.stop.load(Ordering::Acquire) {
            break;
        }

        let next = snapshot(shared, playlists, Some(&watched));
        let seeked = next
            .playhead
            .filter(|_| watched.seeks != next.seeks)
            .map(|playhead| micros(playhead.position, playhead.rate));

        link = linking.kept(link, &mut reopening);

        if let Some(link) = link.as_ref() {
            link.publish(shared, &watched, &next, seeked);
        }

        if let Some(headsets) = headsets.as_ref() {
            publish(headsets.player(), &watched, &next);

            if let Some(position) = seeked {
                emit_seeked(headsets.player(), position);
            }
        }

        told = tell_the_desktop(shared, errands.as_ref(), &next, told, heard_from);
        wait = pace.after(seen(&watched, &next), waited);
        watched = next;
    }

    if let Some(errands) = errands {
        errands.rest();
    }

    if let Some(headsets) = headsets {
        headsets.rest();
    }
}

fn tell_the_desktop(
    shared: &Shared,
    errands: Option<&Errands>,
    next: &Watched,
    told: Option<Shown>,
    heard_from: &Receiver<Told>,
) -> Option<Shown> {
    if let Some(errands) = errands {
        errands.follow(next.playback);
    }

    let wanted = Telling::of(shared.host.attended(), shared.host.notifies());
    let told = tell(errands, next, told, wanted);

    for heard in heard_from.try_iter() {
        if let (Telling::Raise, Some(errands)) = (wanted, errands) {
            let art = heard
                .picture
                .as_ref()
                .and_then(|picture| shared.pictures.uri_of(picture));

            errands.tell(Shown::told(heard.summary, heard.body, art));
        }
    }
    told
}

#[cfg(any(windows, target_os = "macos"))]
fn toast_what_plays(shared: &Arc<Shared>, told: &Receiver<Told>, stop: &AtomicBool) {
    let errands = Errands::start(shared);
    let mut toasted = None;
    let mut watched = snapshot(shared, None, None);

    while !stop.load(Ordering::Acquire) {
        thread::sleep(POLL);

        let next = snapshot(shared, None, Some(&watched));

        toasted = tell_the_desktop(shared, errands.as_ref(), &next, toasted, told);
        watched = next;
    }

    if let Some(errands) = errands {
        errands.rest();
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Telling {
    Raise,
    Note,
    Hold,
}

impl Telling {
    const fn of(attended: bool, notifies: bool) -> Self {
        if notifies && !attended {
            Self::Raise
        } else {
            Self::Note
        }
    }
}

fn telling(
    shown: Option<&Shown>,
    told: Option<&Shown>,
    playback: PlaybackState,
    wanted: Telling,
) -> Telling {
    match shown {
        None => Telling::Hold,
        Some(shown) if told == Some(shown) || !sounding(playback) => Telling::Hold,
        Some(_) => wanted,
    }
}

fn tell(
    errands: Option<&Errands>,
    now: &Watched,
    told: Option<Shown>,
    wanted: Telling,
) -> Option<Shown> {
    match telling(now.shown.as_ref(), told.as_ref(), now.playback, wanted) {
        Telling::Hold => told,
        Telling::Note => now.shown.clone(),

        Telling::Raise => {
            if let (Some(errands), Some(shown)) = (errands, now.shown.as_ref()) {
                errands.show(shown);
            }
            now.shown.clone()
        }
    }
}

#[derive(Clone, Default)]
struct Described {
    track: Option<TrackState>,
    info: Option<Arc<MediaInfo>>,
    art: Option<String>,
    heard: Option<Heard>,
}

impl PartialEq for Described {
    fn eq(&self, other: &Self) -> bool {
        self.track == other.track
            && self.art == other.art
            && self.heard == other.heard
            && match (&self.info, &other.info) {
                (Some(ours), Some(theirs)) => Arc::ptr_eq(ours, theirs),
                (None, None) => true,
                _ => false,
            }
    }
}

#[derive(Clone, Copy)]
struct Reading {
    heard: Option<Heard>,
    of: Option<TrackId>,
    at: Instant,
}

impl Reading {
    fn again(
        shared: &Shared,
        state: &PlayerState,
        queue: &QueueRows,
        before: Option<&Self>,
    ) -> Self {
        let of = state.current.map(|current| current.id);
        let now = Instant::now();
        match before {
            Some(held)
                if held.of == of && now.saturating_duration_since(held.at) < HEARD_READ_EVERY =>
            {
                *held
            }

            _ => Self {
                heard: shared.heard(state, queue),
                of,
                at: now,
            },
        }
    }
}

pub(crate) fn can_go_next(state: &PlayerState) -> bool {
    state.current.is_some()
        && (state.repeat != RepeatMode::Off
            || state
                .queue_position
                .is_some_and(|at| at + 1 < state.queue_len))
}

pub(crate) fn can_go_previous(state: &PlayerState) -> bool {
    state.current.is_some()
        && (state.repeat == RepeatMode::Queue || state.queue_position.is_some_and(|at| at > 0))
}

fn described_otherwise(before: &Watched, now: &Watched) -> bool {
    !Arc::ptr_eq(&before.metadata, &now.metadata) && before.metadata != now.metadata
}

fn seen(before: &Watched, now: &Watched) -> Seen {
    if matches!(
        now.playback,
        PlaybackState::Playing | PlaybackState::Buffering
    ) {
        return Seen::Sounding;
    }

    let still = before.playback == now.playback
        && before.track == now.track
        && before.seeks == now.seeks
        && before.rows_revision == now.rows_revision
        && before.reads == now.reads
        && before.repeat == now.repeat
        && before.shuffle == now.shuffle
        && before.volume == now.volume
        && before.sleep == now.sleep
        && before.waiting == now.waiting
        && before.playhead.map(|at| (at.position, at.rate))
            == now.playhead.map(|at| (at.position, at.rate))
        && Arc::ptr_eq(&before.metadata, &now.metadata)
        && before.zone == now.zone
        && before.identity == now.identity;

    if still { Seen::Still } else { Seen::Moved }
}

fn snapshot(
    shared: &Arc<Shared>,
    playlists: Option<&Arc<dyn Playlists>>,
    before: Option<&Watched>,
) -> Watched {
    let state = shared.player.state();
    let digest = shared.player.digest();
    let current = state.current;

    let art = shared.art(&state, digest.as_ref());
    let queued = shared.player.queued();
    let listed = match before {
        Some(held)
            if held.rows_revision == queued.rows_revision
                && held.queue.is_the_same_as(&queued.rows) =>
        {
            Arc::clone(&held.listed)
        }

        _ => Arc::from(queued.in_list_order()),
    };
    let queue = queued.rows;
    let heard = Reading::again(shared, &state, &queue, before.map(|held| &held.heard));

    let described = Described {
        track: current.map(|track| TrackState {
            position: Frames::ZERO,
            looped: None,
            ..track
        }),
        info: playing_digest(&state, digest.as_ref()).map(|playing| Arc::clone(&playing.info)),
        art: art.clone(),
        heard: heard.heard,
    };
    let metadata = match before {
        Some(held) if held.described == described => Arc::clone(&held.metadata),
        _ => Arc::new(metadata(&state, digest.as_ref(), art.clone(), heard.heard)),
    };
    let held_playlists = before.map(|held| &held.playlists);

    Watched {
        queue,
        listed,
        rows_revision: queued.rows_revision,
        playlists: collect(playlists, held_playlists),
        playback: state.playback,
        repeat: state.repeat,
        shuffle: state.shuffle,
        volume: state.volume,
        rate: state.speed.heard,
        track: current.map(|track| track.id),
        metadata,
        described,
        heard,
        shown: playing_digest(&state, digest.as_ref())
            .and_then(|playing| shown(&playing.info.tags, &playing.location, art)),
        can_go_next: can_go_next(&state),
        can_go_previous: can_go_previous(&state),
        can_play: state.queue_len > 0,
        can_pause: current.is_some(),
        can_seek: current.is_some_and(|current| {
            digest.is_some_and(|digest| digest.track == current.id && digest.info.is_seekable)
        }),
        seeks: state.seeks,
        sleep: sleep_status(state.sleeping),
        waiting: waiting_to_play(queued.next, state.queue_position),
        playhead: current.map(|current| Playhead {
            position: current.position,
            rate: current.source.rate.hz(),
        }),
        reads: shared.player.media_revision(),
        identity: shared.host.identity(),
        zone: shared.host.zone().as_str().to_owned(),
    }
}

fn publish(player: &InterfaceRef<PlayerInterface>, before: &Watched, now: &Watched) {
    let emitter = player.signal_emitter();
    let iface = player.get();

    if status_moved(before.playback, now.playback) {
        report(block_on(iface.playback_status_changed(emitter)));
    }

    if before.repeat != now.repeat {
        report(block_on(iface.loop_status_changed(emitter)));
    }

    if before.shuffle != now.shuffle {
        report(block_on(iface.shuffle_changed(emitter)));
    }

    if before.volume != now.volume {
        report(block_on(iface.volume_changed(emitter)));
    }

    if before.rate != now.rate {
        report(block_on(iface.rate_changed(emitter)));
    }

    if before.track != now.track || described_otherwise(before, now) {
        report(block_on(iface.metadata_changed(emitter)));
    }

    if before.can_go_next != now.can_go_next {
        report(block_on(iface.can_go_next_changed(emitter)));
    }

    if before.can_go_previous != now.can_go_previous {
        report(block_on(iface.can_go_previous_changed(emitter)));
    }

    if before.can_play != now.can_play {
        report(block_on(iface.can_play_changed(emitter)));
    }

    if before.can_pause != now.can_pause {
        report(block_on(iface.can_pause_changed(emitter)));
    }

    if before.can_seek != now.can_seek {
        report(block_on(iface.can_seek_changed(emitter)));
    }
}

fn status_moved(before: PlaybackState, now: PlaybackState) -> bool {
    PlaybackStatus::from(before) != PlaybackStatus::from(now)
}

fn publish_root(root: &InterfaceRef<Root>, before: &Watched, now: &Watched) {
    if before.identity != now.identity {
        report(block_on(root.get().identity_changed(root.signal_emitter())));
    }
}

fn publish_ours(ours: &InterfaceRef<OwnInterface>, before: &Watched, now: &Watched) {
    if before.zone != now.zone {
        report(block_on(ours.get().zone_changed(ours.signal_emitter())));
    }

    if before.sleep != now.sleep {
        report(block_on(ours.get().sleep_changed(ours.signal_emitter())));
    }

    if before.waiting != now.waiting {
        report(block_on(
            ours.get().playing_next_changed(ours.signal_emitter()),
        ));
    }
}

fn publish_tracks(
    tracks: &InterfaceRef<TrackList>,
    shared: &Arc<Shared>,
    before: &Watched,
    now: &Watched,
) {
    let emitter = tracks.signal_emitter();

    if !before.queue.is_the_same_as(&now.queue) {
        shared.pictures.keep_rows(&now.queue);
        publish_queue_moves(tracks, shared, before, now);
    }

    if described_otherwise(before, now)
        && let Some(track) = now.track
        && now.queue.iter().any(|item| item.id == track)
    {
        report(block_on(TrackList::track_metadata_changed(
            emitter,
            track_path(track),
            (*now.metadata).clone(),
        )));
    }

    if before.reads != now.reads || shared.owed.is_owing() {
        publish_late_reads(tracks, shared, now);
    }
}

fn publish_queue_moves(
    tracks: &InterfaceRef<TrackList>,
    shared: &Arc<Shared>,
    before: &Watched,
    now: &Watched,
) {
    let emitter = tracks.signal_emitter();

    match change_between(before.sampled(), now.sampled()) {
        Change::Unchanged => {}

        Change::Edited(edits) => {
            let until = Instant::now() + ANNOUNCE_BUDGET;

            for edit in edits {
                match edit {
                    Edit::Removed { at } => {
                        if let Some(item) = before.listed.get(at) {
                            report(block_on(TrackList::track_removed(
                                emitter,
                                track_path(item.id),
                            )));
                        }
                    }

                    Edit::Added { at } => {
                        if let Some(item) = now.listed.get(at) {
                            let patience = until.saturating_duration_since(Instant::now());
                            let media =
                                shared
                                    .player
                                    .media_within(&item.location, item.span, patience);
                            let state = shared.player.state();
                            let digest = shared.player.digest();

                            let playing = shared.art(&state, digest.as_ref());
                            let cover = shared.row_art(item, &state, playing.as_ref());

                            if media.is_none() || matches!(cover, RowArt::NotYet) {
                                shared.owed.note(item.id);
                            }

                            let metadata = queued_metadata(
                                item,
                                &state,
                                digest.as_ref(),
                                media.as_deref(),
                                cover.uri(),
                                shared.host.heard(&item.location, item.span),
                            );

                            report(block_on(TrackList::track_added(
                                emitter,
                                metadata,
                                after_row(&now.listed, at),
                            )));
                        }
                    }
                }
            }
        }

        Change::Replaced => {
            let rows = now.listed.iter().map(|item| track_path(item.id)).collect();

            report(block_on(TrackList::track_list_replaced(
                emitter,
                rows,
                playing_row(now),
            )));
        }
    }

    if !before
        .listed
        .iter()
        .map(|item| item.id)
        .eq(now.listed.iter().map(|item| item.id))
    {
        report(block_on(tracks.get().tracks_invalidate(emitter)));
    }
}

fn publish_late_reads(tracks: &InterfaceRef<TrackList>, shared: &Arc<Shared>, now: &Watched) {
    let owed = shared.owed.taken();

    if owed.is_empty() {
        return;
    }

    let rows: AHashMap<TrackId, &QueueItem> = now
        .queue
        .iter()
        .map(|item| (item.id, item.as_ref()))
        .collect();
    let state = shared.player.state();
    let digest = shared.player.digest();

    let playing = shared.art(&state, digest.as_ref());

    let mut landed = Vec::new();
    let mut waiting = Vec::new();

    for track in owed {
        let Some(item) = rows.get(&track).copied() else {
            continue;
        };
        let media = match shared.player.tags_read(&item.location, item.span) {
            TagsRead::Answered(media) => Some(media),
            TagsRead::Nothing => None,

            TagsRead::NotYet => {
                waiting.push(track);
                continue;
            }
        };
        match shared.row_art(item, &state, playing.as_ref()) {
            RowArt::Settled(cover) => landed.push((track, item, media, cover)),
            RowArt::NotYet => waiting.push(track),
        }
    }

    shared.owed.owed_again(waiting);

    let emitter = tracks.signal_emitter();

    for (track, item, media, cover) in landed {
        let metadata = queued_metadata(
            item,
            &state,
            digest.as_ref(),
            media.as_deref(),
            cover,
            shared.host.heard(&item.location, item.span),
        );

        report(block_on(TrackList::track_metadata_changed(
            emitter,
            track_path(track),
            metadata,
        )));
    }
}

fn collect(playlists: Option<&Arc<dyn Playlists>>, held: Option<&Collection>) -> Collection {
    let Some(playlists) = playlists else {
        return Collection::default();
    };
    let revision = playlists.revision();

    Collection {
        revision: Some(revision),
        rows: match held {
            Some(held) if held.revision == Some(revision) => Arc::clone(&held.rows),
            _ => playlists
                .listing(PlaylistOrder::default(), false, 0, None)
                .into(),
        },
        playing: playlists.playing(),
    }
}

fn publish_playlists(
    collected: &InterfaceRef<PlaylistsInterface>,
    before: &Collection,
    now: &Collection,
) {
    let emitter = collected.signal_emitter();
    let iface = collected.get();

    if before.playing != now.playing {
        report(block_on(iface.active_playlist_changed(emitter)));
    }

    if Arc::ptr_eq(&before.rows, &now.rows) {
        return;
    }

    let moved = moved(&before.rows, &now.rows);

    if moved.arrived_or_left {
        report(block_on(iface.playlist_count_changed(emitter)));
    }

    for row in moved.renamed {
        report(block_on(PlaylistsInterface::playlist_changed(
            emitter,
            listed(row.clone()),
        )));
    }
}

fn playing_row(now: &Watched) -> OwnedObjectPath {
    now.track.map_or_else(no_track, track_path)
}

fn emit_seeked(player: &InterfaceRef<PlayerInterface>, position: i64) {
    report(block_on(PlayerInterface::seeked(
        player.signal_emitter(),
        position,
    )));
}

fn report(outcome: zbus::Result<()>) {
    if let Err(source) = outcome {
        let error = Error::bus(BusOp::Emit, source);

        tracing::debug!(%error, "a property change did not reach the bus");
    }
}

#[cfg(test)]
mod tests {
    use resonate_core::MediaLocation;
    use resonate_engine::TagSet;

    use super::*;

    fn slow_water() -> Shown {
        shown(
            &TagSet {
                title: Some("Slow Water".to_owned()),
                ..TagSet::default()
            },
            &MediaLocation::local("/music/Example Band/Slow Water.flac"),
            None,
        )
        .expect("a titled track is worth telling")
    }

    const UNATTENDED: Telling = Telling::of(false, true);

    #[test]
    fn only_a_move_the_bus_can_see_announces_the_playback_status() {
        assert!(!status_moved(
            PlaybackState::Buffering,
            PlaybackState::Playing
        ));
        assert!(!status_moved(PlaybackState::Idle, PlaybackState::Stopped));
        assert!(status_moved(PlaybackState::Playing, PlaybackState::Paused));
        assert!(status_moved(
            PlaybackState::Buffering,
            PlaybackState::Stopped
        ));
    }

    const ATTENDED: Telling = Telling::of(true, true);

    #[test]
    fn a_track_is_told_once_and_only_while_it_is_sounding() {
        let slow_water = slow_water();

        assert_eq!(
            telling(Some(&slow_water), None, PlaybackState::Playing, UNATTENDED),
            Telling::Raise
        );
        assert_eq!(
            telling(
                Some(&slow_water),
                Some(&slow_water),
                PlaybackState::Playing,
                UNATTENDED
            ),
            Telling::Hold
        );
        assert_eq!(
            telling(Some(&slow_water), None, PlaybackState::Paused, UNATTENDED),
            Telling::Hold
        );
        assert_eq!(
            telling(None, None, PlaybackState::Playing, UNATTENDED),
            Telling::Hold
        );
    }

    #[test]
    fn a_track_the_window_is_already_showing_is_noted_rather_than_raised() {
        let slow_water = slow_water();

        assert_eq!(
            telling(Some(&slow_water), None, PlaybackState::Playing, ATTENDED),
            Telling::Note
        );
        assert_eq!(
            telling(
                Some(&slow_water),
                Some(&slow_water),
                PlaybackState::Playing,
                ATTENDED
            ),
            Telling::Hold
        );
    }

    #[test]
    fn a_host_that_has_notifications_turned_off_notes_a_track_rather_than_raising_it() {
        let slow_water = slow_water();
        let hushed = Telling::of(false, false);

        assert_eq!(
            telling(Some(&slow_water), None, PlaybackState::Playing, hushed),
            Telling::Note,
            "a track started with notifications off raised one anyway"
        );
        assert_eq!(
            telling(
                Some(&slow_water),
                Some(&slow_water),
                PlaybackState::Playing,
                hushed
            ),
            Telling::Hold
        );
        assert_eq!(
            Telling::of(true, false),
            Telling::Note,
            "an attended window with notifications off is still only noted"
        );
    }
}
