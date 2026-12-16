use std::{
    fs,
    path::{Path, PathBuf},
    sync::{Arc, OnceLock},
    thread,
    time::{Duration, Instant},
};
#[cfg(feature = "ui")]
use std::{
    sync::atomic::{AtomicBool, Ordering},
    time::{SystemTime, UNIX_EPOCH},
};

#[cfg(feature = "ui")]
use parking_lot::Mutex;
use parking_lot::RwLock;
#[cfg(feature = "ui")]
use resonate_core::Gate;
use resonate_core::Switch;
use resonate_library::{RecordingAsked, Reference, Wording};
#[cfg(feature = "sync")]
use resonate_musicbrainz::Consultation;
use resonate_musicbrainz::{
    AmendedTo, Archives, Asked as Lookup, Building, Heard, KEPT_FILE, Keeping, Kept, Layered,
    Mirror, Mirrored, PacketApplied, Peers, Phase, Replicated, Replicating, built_from,
    download::{self, CORE_ARCHIVE, DERIVED_ARCHIVE},
    held_for_building, mirror_in, removed_beside_the_mirror, replicated, settled,
    swept_beside_the_mirror,
};

use crate::{Error, Result, config, config::Config, metered, words};

const FOLDER: &str = "musicbrainz";
const GIVEN_DUMP: &str = "given";
const STOPPED_FILE: &str = "stopped";
#[cfg(feature = "ui")]
pub const LOOKED_AT_AGAIN_AFTER: Duration = Duration::from_secs(30 * 24 * 60 * 60);
const TOLD_EVERY: Duration = Duration::from_secs(5);
const RECORDINGS_SHOWN: usize = 10;
const BYTES_IN_A_GIGABYTE: f64 = 1_000_000_000.0;
#[cfg(feature = "ui")]
pub const FOLLOWED_EVERY: Duration = Duration::from_secs(60 * 60);
#[cfg(feature = "ui")]
const FOLLOWING_LOOKED_AT_EVERY: Duration = Duration::from_secs(60);

static KEPT: OnceLock<Option<Arc<Kept>>> = OnceLock::new();
static MIRRORED: OnceLock<Arc<Mirrored>> = OnceLock::new();
static PEERS: RwLock<Option<Arc<dyn Peers>>> = RwLock::new(None);
#[cfg(feature = "ui")]
static BUILDING: Mutex<Option<Arc<Building>>> = Mutex::new(None);
#[cfg(feature = "ui")]
static FAILED: Mutex<Option<String>> = Mutex::new(None);
#[cfg(feature = "ui")]
static FOLLOWING: Mutex<Option<Arc<Building>>> = Mutex::new(None);
#[cfg(feature = "ui")]
static STOP_ASKED: AtomicBool = AtomicBool::new(false);
#[cfg(feature = "ui")]
static UPDATING: Mutex<Option<Updating>> = Mutex::new(None);
#[cfg(feature = "ui")]
static UNMADE: Mutex<Option<resonate_ui::UpdateUnmade>> = Mutex::new(None);

#[cfg(feature = "ui")]
#[derive(Clone)]
struct Updating {
    stopping: Arc<Building>,
    replicating: Arc<Replicating>,
}

fn failed(error: resonate_musicbrainz::Error) -> Error {
    Error::Musicbrainz(Box::new(error))
}

pub fn folder() -> Result<PathBuf> {
    Ok(config::data_dir()?.join(FOLDER))
}

pub fn kept() -> Option<Arc<Kept>> {
    KEPT.get_or_init(|| {
        let path = folder().ok()?.join(KEPT_FILE);
        match Kept::open(&path) {
            Ok(kept) => Some(Arc::new(kept)),

            Err(error) => {
                tracing::warn!(%error, "the kept lookup answers could not be opened");
                None
            }
        }
    })
    .clone()
}

fn held_mirror() -> Option<Arc<Mirror>> {
    let path = mirror_in(&folder().ok()?);

    if !path.is_file() {
        return None;
    }
    match Mirror::open(&path) {
        Ok(mirror) => Some(Arc::new(mirror)),

        Err(error) => {
            tracing::warn!(%error, "the copy of MusicBrainz could not be opened");
            None
        }
    }
}

fn current(config: &Config) -> Config {
    config::load(config.read_from.as_deref()).unwrap_or_else(|_| config.clone())
}

#[cfg(feature = "ui")]
fn wanted(config: &Config) -> bool {
    let current = current(config);
    current.is_on(Switch::MusicbrainzMirror) && current.is_on(Switch::Online)
}

fn landed(config: &Config, mirrored: &Mirrored, held: impl FnOnce() -> Option<Arc<Mirror>>) {
    if current(config).is_on(Switch::MusicbrainzMirror) {
        mirrored.hold(held());
    }
}

pub fn mirrored(config: &Config) -> Arc<Mirrored> {
    Arc::clone(MIRRORED.get_or_init(|| {
        let mirrored = Mirrored::default();

        if config.is_on(Switch::MusicbrainzMirror) {
            mirrored.hold(held_mirror());
        }
        Arc::new(mirrored)
    }))
}

#[cfg(feature = "ui")]
pub fn follow(config: &Config, on: bool) {
    let mirrored = mirrored(config);
    if on {
        if mirrored.held().is_none() {
            mirrored.hold(held_mirror());
        }

        if let Ok(folder) = folder() {
            forget_stopped(&folder);
        }

        keep_fresh(config);
    } else {
        stop_building();
        mirrored.hold(None);
        sweep_in_the_background(config);
    }
}

#[cfg(feature = "ui")]
fn sweep_in_the_background(config: &Config) {
    let Ok(folder) = folder() else {
        return;
    };
    let mirroring = current(config).is_on(Switch::MusicbrainzMirror);

    let spawned = thread::Builder::new()
        .name("resonate-musicbrainz-sweep".to_owned())
        .spawn(move || swept_in(&folder, mirroring));

    if let Err(error) = spawned {
        tracing::debug!(%error, "what a build of MusicBrainz left could not be swept");
    }
}

#[cfg(feature = "ui")]
fn swept_in(folder: &Path, mirroring: bool) {
    if !folder.is_dir() {
        return;
    }

    let held = match held_for_building(folder) {
        Ok(held) => held,

        Err(error) => {
            tracing::debug!(%error, "a build of MusicBrainz is under way, so nothing is swept");
            return;
        }
    };

    if let Err(error) = swept_beside_the_mirror(folder, &held) {
        tracing::warn!(%error, "what a build of MusicBrainz left could not be swept");
    }

    if !mirroring {
        download::forget_downloads(folder);
    }
}

#[cfg(feature = "ui")]
pub fn stop_building() {
    if let Some(building) = BUILDING.lock().as_ref() {
        building.cancel();
    }

    if let Some(following) = FOLLOWING.lock().as_ref() {
        following.cancel();
    }

    stop_this_update();
}

#[cfg(feature = "ui")]
fn stop_this_update() -> bool {
    let running = UPDATING.lock();
    let Some(updating) = running.as_ref() else {
        return false;
    };

    updating.stopping.cancel();
    true
}

#[cfg(feature = "ui")]
pub fn stop_this_build() -> bool {
    let running = BUILDING.lock();
    let Some(building) = running.as_ref() else {
        return false;
    };

    STOP_ASKED.store(true, Ordering::Relaxed);
    building.cancel();
    true
}

#[cfg(feature = "ui")]
fn stopped_in(folder: &Path) -> Option<String> {
    let said = fs::read_to_string(folder.join(STOPPED_FILE)).ok()?;
    let dump = said.trim();
    download::is_a_dump_name(dump).then(|| dump.to_owned())
}

#[cfg(feature = "ui")]
fn remember_stopped(folder: &Path, dump: &str) {
    let path = folder.join(STOPPED_FILE);
    let written = fs::create_dir_all(folder).and_then(|()| fs::write(&path, dump));

    if let Err(error) = written {
        tracing::warn!(%error, path = %path.display(), "the stopped build could not be remembered");
    }
}

fn forget_stopped(folder: &Path) {
    match fs::remove_file(folder.join(STOPPED_FILE)) {
        Ok(()) => {}
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(error) => tracing::warn!(%error, "the stopped build could not be forgotten"),
    }
}

struct Registered;

impl Peers for Registered {
    fn consult(&self, asked: &Lookup) -> Option<Heard> {
        let peers = PEERS.read().clone()?;
        peers.consult(asked)
    }
}

#[cfg(feature = "sync")]
pub fn consulting_through(peers: Option<Arc<dyn Peers>>) {
    *PEERS.write() = peers;
}

#[cfg(feature = "sync")]
pub fn consultation(config: &Config) -> Consultation {
    Consultation::new(Some(mirrored(config)), kept())
}

pub fn layered(
    config: &Config,
    fallback: Option<Arc<dyn Reference>>,
) -> Option<Arc<dyn Reference>> {
    let mirrored = mirrored(config);

    if fallback.is_none() && mirrored.held().is_none() {
        return None;
    }
    Some(Arc::new(
        Layered::new()
            .keeping(kept())
            .mirrored(Some(mirrored))
            .consulting(cfg!(feature = "sync").then(|| Arc::new(Registered) as Arc<dyn Peers>))
            .falling_back_on(fallback),
    ))
}

fn given(from: &Path) -> Archives {
    let dump = from
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .filter(|name| download::is_a_dump_name(name))
        .unwrap_or_else(|| GIVEN_DUMP.to_owned());
    Archives {
        core: from.join(CORE_ARCHIVE),
        derived: from.join(DERIVED_ARCHIVE),
        dump,
    }
}

fn keeping(config: &Config) -> Keeping {
    if current(config).musicbrainz_replication_token().is_some() {
        Keeping::TheMirrorAndItsTables
    } else {
        Keeping::TheMirror
    }
}

pub fn build(config: &Config, from: Option<&Path>, building: &Building) -> Result<PathBuf> {
    build_naming(config, from, building, &mut None)
}

fn build_naming(
    config: &Config,
    from: Option<&Path>,
    building: &Building,
    dump: &mut Option<String>,
) -> Result<PathBuf> {
    if from.is_none() && !current(config).is_on(Switch::Online) {
        return Err(Error::OnlineOff);
    }

    let keeping = keeping(config);
    let folder = folder()?;
    let held = held_for_building(&folder).map_err(failed)?;

    let archives = match from {
        Some(from) => given(from),

        None => {
            let agent = download::agent();
            let latest = download::latest(&agent).map_err(failed)?;

            *dump = Some(latest.clone());

            let gate = metered::for_downloads(config);
            download::fetched(&agent, &latest, &folder, &gate, building, &held).map_err(failed)?
        }
    };
    let built = built_from(&archives, &folder, keeping, building, &held).map_err(failed)?;
    let mirrored = mirrored(config);

    mirrored.hold(None);

    let path = settled(&built, &folder).map_err(failed)?;

    if from.is_none() {
        download::forget_downloads(&folder);
    }

    forget_stopped(&folder);
    landed(config, &mirrored, held_mirror);
    Ok(path)
}

fn token_of(config: &Config) -> Result<String> {
    let token = current(config)
        .musicbrainz_replication_token()
        .map(str::to_owned)
        .ok_or(Error::NoReplicationToken)?;

    if !download::is_a_replication_token(&token) {
        return Err(Error::MalformedReplicationToken);
    }
    Ok(token)
}

pub fn replicate(
    config: &Config,
    following: &Building,
    replicating: &Replicating,
) -> Result<Replicated> {
    if !current(config).is_on(Switch::Online) {
        return Err(Error::OnlineOff);
    }

    let token = token_of(config)?;
    let mirror = held_mirror().ok_or(Error::NoMusicbrainzCopy)?;
    let folder = folder()?;
    let held = held_for_building(&folder).map_err(failed)?;
    let agent = download::agent();

    match download::newest_packet(&agent, &token) {
        Ok(newest) => replicating.newest_published(newest),

        Err(error) => {
            tracing::debug!(%error, "the newest replication packet could not be asked for");
        }
    }

    let done = replicated(
        &folder,
        &mirror,
        |sequence| download::packet(&agent, &token, sequence),
        following,
        replicating,
        &held,
    )
    .map_err(failed)?;

    drop(held);

    if done.to != done.from {
        landed(config, &mirrored(config), held_mirror);
    }
    Ok(done)
}

#[cfg(feature = "ui")]
fn follows_the_changes(config: &Config) -> bool {
    let current = current(config);
    current.is_on(Switch::MusicbrainzMirror)
        && current.is_on(Switch::Online)
        && current.musicbrainz_replication_token().is_some()
}

#[cfg(feature = "ui")]
pub fn reached(config: &Config, on: bool) {
    if on {
        follow_the_changes(config);
    } else {
        stop_building();
    }
}

#[cfg(feature = "ui")]
fn begun_following(config: &Config) -> Option<Arc<Building>> {
    let mut current = FOLLOWING.lock();

    let living = current
        .as_ref()
        .is_some_and(|following| !following.is_cancelled());

    if living || !follows_the_changes(config) {
        return None;
    }

    let following = Arc::new(Building::default());

    *current = Some(Arc::clone(&following));
    Some(following)
}

#[cfg(feature = "ui")]
fn still_following(following: &Arc<Building>, config: &Config) -> bool {
    let mut current = FOLLOWING.lock();

    if !following.is_cancelled() && follows_the_changes(config) {
        return true;
    }

    let_go_of(&mut current, following);
    false
}

#[cfg(feature = "ui")]
fn let_go_of(current: &mut Option<Arc<Building>>, following: &Arc<Building>) {
    if current
        .as_ref()
        .is_some_and(|held| Arc::ptr_eq(held, following))
    {
        *current = None;
    }
}

#[cfg(feature = "ui")]
pub fn follow_the_changes(config: &Config) {
    let Some(following) = begun_following(config) else {
        return;
    };
    let held = Arc::clone(&following);
    let config = config.clone();

    let spawned = thread::Builder::new()
        .name("resonate-musicbrainz-follow".to_owned())
        .spawn(move || {
            let lookups = metered::for_lookups(&config);
            let mut last: Option<Instant> = None;

            while still_following(&following, &config) {
                let due = last.is_none_or(|last| last.elapsed() >= FOLLOWED_EVERY);
                let ready = BUILDING.lock().is_none()
                    && !lookups.is_shut()
                    && folder().is_ok_and(|folder| {
                        folder.join(resonate_musicbrainz::TABLES_FILE).is_file()
                    });

                if due
                    && ready
                    && let Some(updating) = begun_updating()
                {
                    last = Some(Instant::now());

                    if following.is_cancelled() {
                        *UPDATING.lock() = None;
                        continue;
                    }
                    match updated(&config, &updating) {
                        Ok(done) => told_updated(&done),

                        Err(error) if was_cancelled(&error) && following.is_cancelled() => {
                            let_go_of(&mut FOLLOWING.lock(), &following);
                            break;
                        }

                        Err(error) => told_unupdated(&error),
                    }
                }

                thread::sleep(FOLLOWING_LOOKED_AT_EVERY);
            }
        });

    if let Err(error) = spawned {
        tracing::debug!(%error, "MusicBrainz's changes could not begin to be followed");
        let_go_of(&mut FOLLOWING.lock(), &held);
    }
}

#[cfg(feature = "ui")]
fn begun_updating() -> Option<Updating> {
    let mut current = UPDATING.lock();

    if current.is_some() {
        return None;
    }

    let updating = Updating {
        stopping: Arc::new(Building::default()),
        replicating: Arc::new(Replicating::default()),
    };

    *current = Some(updating.clone());
    Some(updating)
}

#[cfg(feature = "ui")]
fn updated(config: &Config, updating: &Updating) -> Result<Replicated> {
    let done = replicate(config, &updating.stopping, &updating.replicating);

    *UPDATING.lock() = None;
    *UNMADE.lock() = match &done {
        Err(error) if !was_cancelled(error) => Some(unmade_by(error)),
        _ => None,
    };
    done
}

#[cfg(feature = "ui")]
fn told_updated(done: &Replicated) {
    if done.to != done.from {
        tracing::info!(
            to = done.to,
            changes = done.changes,
            documents = done.documents,
            "the copy of MusicBrainz follows the changes published"
        );
    }
}

#[cfg(feature = "ui")]
fn told_unupdated(error: &Error) {
    if was_cancelled(error) {
        tracing::info!("updating the copy of MusicBrainz was stopped");
    } else {
        tracing::warn!(%error, "MusicBrainz's changes could not be followed");
    }
}

#[cfg(feature = "ui")]
fn unmade_by(error: &Error) -> resonate_ui::UpdateUnmade {
    use resonate_musicbrainz::Error as Musicbrainz;
    use resonate_ui::UpdateUnmade;

    match error {
        Error::OnlineOff => UpdateUnmade::OnlineOff,
        Error::NoReplicationToken => UpdateUnmade::NoToken,
        Error::MalformedReplicationToken => UpdateUnmade::MalformedToken,
        Error::NoMusicbrainzCopy => UpdateUnmade::NoCopy,
        Error::Musicbrainz(inner) => match **inner {
            Musicbrainz::AlreadyBuilding => UpdateUnmade::Busy,
            Musicbrainz::TokenRefused { .. } => UpdateUnmade::TokenRefused,

            Musicbrainz::NoTables { .. } | Musicbrainz::TablesOfAnotherExport { .. } => {
                UpdateUnmade::NoTables
            }

            Musicbrainz::PacketSchema { .. } => UpdateUnmade::NewSchema,
            Musicbrainz::Fetch { .. } | Musicbrainz::Refused { .. } => UpdateUnmade::Unreachable,
            _ => UpdateUnmade::Unapplied,
        },
        _ => UpdateUnmade::Unapplied,
    }
}

#[cfg(feature = "ui")]
fn update_refused(config: &Config) -> Option<resonate_ui::UpdateUnmade> {
    if BUILDING.lock().is_some() {
        return Some(resonate_ui::UpdateUnmade::Busy);
    }

    if !current(config).is_on(Switch::Online) {
        return Some(resonate_ui::UpdateUnmade::OnlineOff);
    }
    token_of(config).err().map(|error| unmade_by(&error))
}

#[cfg(feature = "ui")]
fn update_in_the_background(config: &Config) -> bool {
    if let Some(refused) = update_refused(config) {
        *UNMADE.lock() = Some(refused);
        return false;
    }

    let Some(updating) = begun_updating() else {
        return false;
    };

    *UNMADE.lock() = None;

    let config = config.clone();
    let spawned = thread::Builder::new()
        .name("resonate-musicbrainz-update".to_owned())
        .spawn(move || match updated(&config, &updating) {
            Ok(done) => told_updated(&done),
            Err(error) => told_unupdated(&error),
        });

    if let Err(error) = spawned {
        tracing::warn!(%error, "the copy of MusicBrainz could not begin to be updated");
        *UPDATING.lock() = None;
        return false;
    }
    true
}

#[cfg(feature = "ui")]
pub fn build_in_the_background(config: &Config) -> bool {
    let mut current = BUILDING.lock();

    if current.is_some() {
        return false;
    }

    let building = Arc::new(Building::default());

    *current = Some(Arc::clone(&building));
    *FAILED.lock() = None;
    STOP_ASKED.store(false, Ordering::Relaxed);

    let config = config.clone();
    let spawned = thread::Builder::new()
        .name("resonate-musicbrainz".to_owned())
        .spawn(move || {
            let mut dump = None;

            let built = build_naming(&config, None, &building, &mut dump);

            ended(built, dump.as_deref(), folder().ok().as_deref());
            *BUILDING.lock() = None;

            if let Ok(folder) = folder() {
                swept_in(
                    &folder,
                    self::current(&config).is_on(Switch::MusicbrainzMirror),
                );
            }
        });

    if let Err(error) = spawned {
        tracing::warn!(%error, "the copy of MusicBrainz could not begin to be built");
        *current = None;
        return false;
    }
    true
}

#[cfg(feature = "ui")]
fn ended(built: Result<PathBuf>, dump: Option<&str>, folder: Option<&Path>) {
    match built {
        Ok(path) => {
            STOP_ASKED.store(false, Ordering::Relaxed);
            tracing::info!(path = %path.display(), "the copy of MusicBrainz is built");
        }

        Err(error) if was_cancelled(&error) => {
            if STOP_ASKED.load(Ordering::Relaxed)
                && let (Some(dump), Some(folder)) = (dump, folder)
            {
                remember_stopped(folder, dump);
            }

            tracing::info!(dump, "building the copy of MusicBrainz was stopped");
        }

        Err(error) => {
            STOP_ASKED.store(false, Ordering::Relaxed);
            tracing::warn!(%error, "the copy of MusicBrainz could not be built");
            *FAILED.lock() = Some(said_of(&error));
        }
    }
}

#[cfg(feature = "ui")]
fn stopped_here() -> bool {
    STOP_ASKED.load(Ordering::Relaxed) || folder().is_ok_and(|folder| stopped_in(&folder).is_some())
}

#[cfg(feature = "ui")]
fn worth_building(
    latest: &str,
    held: Option<&resonate_musicbrainz::Made>,
    stopped: Option<&str>,
) -> bool {
    held.is_none_or(|made| made.dump != latest) && stopped != Some(latest)
}

#[cfg(feature = "ui")]
fn was_cancelled(error: &Error) -> bool {
    matches!(
        error,
        Error::Musicbrainz(inner) if matches!(**inner, resonate_musicbrainz::Error::Cancelled)
    )
}

#[cfg(feature = "ui")]
fn said_of(error: &Error) -> String {
    let mut said = error.to_string();
    let mut cause = std::error::Error::source(error);

    while let Some(under) = cause {
        said.push_str(": ");
        said.push_str(&under.to_string());
        cause = under.source();
    }
    said
}

#[cfg(feature = "ui")]
fn due_for_a_look(
    config: &Config,
    lookups: &Gate,
    held: Option<&resonate_musicbrainz::Made>,
    at: u64,
) -> bool {
    config.is_on(Switch::MusicbrainzMirror)
        && config.is_on(Switch::Online)
        && !lookups.is_shut()
        && held.is_none_or(|made| {
            download::is_a_dump_name(&made.dump)
                && at.saturating_sub(made.built) >= LOOKED_AT_AGAIN_AFTER.as_secs()
        })
}

#[cfg(feature = "ui")]
pub fn keep_fresh(config: &Config) {
    follow_the_changes(config);

    if BUILDING.lock().is_some() {
        return;
    }

    sweep_in_the_background(config);

    let built = mirrored(config).held().map(|mirror| mirror.made().clone());
    let lookups = metered::for_lookups(config);

    if !due_for_a_look(config, &lookups, built.as_ref(), now()) {
        return;
    }

    let stopped = folder().ok().and_then(|folder| stopped_in(&folder));
    let config = config.clone();

    let spawned = thread::Builder::new()
        .name("resonate-musicbrainz-look".to_owned())
        .spawn(move || {
            if built.is_some() || stopped.is_some() {
                if lookups.is_shut() || !wanted(&config) {
                    return;
                }
                match download::latest(&download::agent()) {
                    Ok(latest) if !worth_building(&latest, built.as_ref(), stopped.as_deref()) => {
                        return;
                    }

                    Ok(_) => {}

                    Err(error) => {
                        tracing::debug!(%error, "the newest MusicBrainz export could not be asked for");
                        return;
                    }
                }
            }

            if wanted(&config) {
                build_in_the_background(&config);
            }
        });

    if let Err(error) = spawned {
        tracing::debug!(%error, "the copy of MusicBrainz could not be looked at");
    }
}

pub fn remove(config: &Config) -> Result<bool> {
    let folder = folder()?;
    let held = held_for_building(&folder).map_err(failed)?;

    mirrored(config).hold(None);
    download::forget_downloads(&folder);
    swept_beside_the_mirror(&folder, &held).map_err(failed)?;
    removed_beside_the_mirror(&folder).map_err(failed)?;

    let path = mirror_in(&folder);
    match fs::remove_file(&path) {
        Ok(()) => Ok(true),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(source) => Err(Error::RemoveMirror { path, source }),
    }
}

#[cfg(feature = "ui")]
fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| since.as_secs())
}

fn bytes_of(path: &Path) -> u64 {
    fs::metadata(path).map_or(0, |held| held.len())
}

fn gigabytes(bytes: u64) -> f64 {
    bytes as f64 / BYTES_IN_A_GIGABYTE
}

pub struct Asked<'a> {
    pub build: bool,
    pub replicate: bool,
    pub from: Option<&'a Path>,
    pub remove: bool,
    pub search: Option<&'a str>,
}

fn replicated_now(config: &Config) -> Result<()> {
    let following = Arc::new(Building::default());
    let cancelling = Arc::clone(&following);
    let interrupting = crate::signals::cancel_when_told(move || cancelling.cancel());
    let replicating = Replicating::telling(|applied| said!("{}", packet_applied_said(&applied)));

    let done = replicate(config, &following, &replicating);

    drop(interrupting);

    let done = done?;

    if done.to == done.from {
        said!(
            "{}",
            words::musicbrainz::already_replicated(done.to.to_string())
        );
    } else {
        said!("{}", replicated_said(&done));
    }
    Ok(())
}

fn replicated_said(done: &Replicated) -> String {
    words::musicbrainz::Replicated {
        changes: done.changes,
        documents: done.documents,
        to: done.to.to_string(),
    }
    .said()
}

fn packet_applied_said(applied: &PacketApplied) -> String {
    let sequence = applied.sequence.to_string();

    match applied.newest {
        Some(newest) => words::musicbrainz::PacketApplied {
            changes: applied.changes,
            newest: newest.max(applied.sequence).to_string(),
            sequence,
        }
        .said(),
        None => words::musicbrainz::PacketAppliedToTheNewest {
            changes: applied.changes,
            sequence,
        }
        .said(),
    }
}

fn amended_said(amended: &AmendedTo, now: std::time::SystemTime) -> String {
    let applied = std::time::UNIX_EPOCH + Duration::from_secs(amended.at);

    words::musicbrainz::Amended {
        ago: resonate_core::elapsed::since(applied, now),
        sequence: amended.sequence.to_string(),
    }
    .said()
}

pub fn run(config: &Config, asked: Asked<'_>) -> Result<()> {
    let Asked {
        build: build_now,
        replicate,
        from,
        remove: removing,
        search,
    } = asked;

    if replicate {
        return replicated_now(config);
    }

    if removing {
        if remove(config)? {
            said!("{}", words::musicbrainz::removed());
        } else {
            said!("{}", words::musicbrainz::none_was_held());
        }

        return Ok(());
    }

    if build_now {
        let building = Arc::new(Building::default());
        let watched = Arc::clone(&building);
        let began = Instant::now();

        let built = thread::scope(|scope| {
            let telling = scope.spawn(|| {
                let mut last = Phase::Waiting;
                let mut written = 0;

                while watched.phase() != Phase::Done && !watched.is_cancelled() {
                    thread::sleep(TOLD_EVERY);

                    let phase = watched.phase();
                    let (read, of) = watched.bytes();
                    let documents = watched.documents();

                    if phase != last || of > 0 || documents != written {
                        written = documents;
                        tracing::info!(
                            doing = phase.label(),
                            read = gigabytes(read),
                            of = gigabytes(of),
                            rows = watched.rows(),
                            documents = watched.documents(),
                            "building the copy of MusicBrainz"
                        );
                        last = phase;
                    }
                }
            });
            let cancelling = Arc::clone(&building);
            let interrupting = crate::signals::cancel_when_told(move || cancelling.cancel());
            let built = build(config, from, &building);

            drop(interrupting);
            building.cancel();

            let _ = telling.join();
            built
        })?;

        said!(
            "{}",
            words::musicbrainz::Built {
                gigabytes: format!("{:.1}", gigabytes(bytes_of(&built))),
                minutes: began.elapsed().as_secs() / 60,
                path: built.display().to_string()
            }
            .said()
        );

        if !config.is_on(Switch::MusicbrainzMirror) {
            said!("{}", words::musicbrainz::mirror_off());
        }

        return Ok(());
    }

    let Some(mirror) = held_mirror() else {
        said!("{}", words::musicbrainz::none_held());
        return Ok(());
    };

    if let Some(asked) = search {
        let found = mirror
            .find_recording(&RecordingAsked {
                title: asked.to_owned(),
                artist: None,
                artist_mbid: None,
                release: None,
                length: None,
                wording: Wording::Words,
            })
            .map_err(failed)?;

        for recording in found.iter().take(RECORDINGS_SHOWN) {
            let credited: String = recording
                .credit
                .iter()
                .map(|named| format!("{}{}", named.name, named.joined_by))
                .collect();

            said!(
                "{:>3}  {}  {}",
                recording.score,
                recording.recording,
                words::musicbrainz::Found {
                    credited,
                    title: &recording.title
                }
                .said()
            );
        }

        return Ok(());
    }

    let made = mirror.made();
    let dump = made.dump.to_string();
    let path = mirror.path().display().to_string();
    let weighed = format!("{:.1}", gigabytes(bytes_of(mirror.path())));

    said!(
        "{}",
        if config.is_on(Switch::MusicbrainzMirror) {
            words::musicbrainz::Held {
                dump,
                gigabytes: weighed,
                path,
            }
            .said()
        } else {
            words::musicbrainz::HeldThoughOff {
                dump,
                gigabytes: weighed,
                path,
            }
            .said()
        }
    );

    if let Some(amended) = mirror.amended_to() {
        said!("{}", amended_said(amended, std::time::SystemTime::now()));
    }

    if let Some(kept) = kept() {
        said!(
            "{}",
            words::musicbrainz::answers_kept(kept.counted().map_err(failed)?)
        );
    }
    Ok(())
}

#[cfg(feature = "ui")]
pub struct Mirroring {
    config: Config,
}

#[cfg(feature = "ui")]
impl Mirroring {
    pub fn of(config: &Config) -> Arc<dyn resonate_ui::Mirroring> {
        Arc::new(Self {
            config: config.clone(),
        })
    }
}

#[cfg(feature = "ui")]
const fn step_of(phase: Phase) -> resonate_ui::MirrorStep {
    match phase {
        Phase::Waiting => resonate_ui::MirrorStep::Waiting,
        Phase::Downloading => resonate_ui::MirrorStep::Downloading,
        Phase::Verifying => resonate_ui::MirrorStep::Verifying,
        Phase::Importing => resonate_ui::MirrorStep::Reading,
        Phase::Indexing => resonate_ui::MirrorStep::Indexing,
        Phase::Placing => resonate_ui::MirrorStep::Placing,
        Phase::Writing => resonate_ui::MirrorStep::Writing,
        Phase::Settling | Phase::Done => resonate_ui::MirrorStep::Settling,
    }
}

#[cfg(feature = "ui")]
const fn update_step_of(step: resonate_musicbrainz::ReplicationStep) -> resonate_ui::UpdateStep {
    match step {
        resonate_musicbrainz::ReplicationStep::Asking => resonate_ui::UpdateStep::Asking,
        resonate_musicbrainz::ReplicationStep::Applying => resonate_ui::UpdateStep::Applying,
        resonate_musicbrainz::ReplicationStep::Rewriting => resonate_ui::UpdateStep::Rewriting,
    }
}

#[cfg(feature = "ui")]
fn update_standing_of(
    standing: &resonate_musicbrainz::ReplicationStanding,
) -> resonate_ui::UpdateStanding {
    resonate_ui::UpdateStanding {
        step: update_step_of(standing.step),
        packet: standing.packet,
        newest: standing.newest,
        applied: standing.applied,
        due: standing.due(),
        done: (standing.of > 0).then_some((standing.done, standing.of)),
    }
}

#[cfg(feature = "ui")]
const fn follows_with(token: bool, tables: bool) -> resonate_ui::MirrorFollows {
    match (token, tables) {
        (false, _) => resonate_ui::MirrorFollows::NoToken,
        (true, false) => resonate_ui::MirrorFollows::NoTables,
        (true, true) => resonate_ui::MirrorFollows::TheChanges,
    }
}

#[cfg(feature = "ui")]
fn held_told(
    mirror: &Mirror,
    config: &Config,
    unmade: Option<resonate_ui::UpdateUnmade>,
) -> resonate_ui::MirrorTold {
    let current = current(config);
    let tables =
        folder().is_ok_and(|folder| folder.join(resonate_musicbrainz::TABLES_FILE).is_file());

    resonate_ui::MirrorTold::Held {
        dump: mirror.made().dump.clone(),
        bytes: bytes_of(mirror.path()),
        followed: mirror
            .amended_to()
            .map(|amended| resonate_ui::MirrorFollowed {
                packet: amended.sequence,
                at: amended.at,
            }),
        follows: follows_with(current.musicbrainz_replication_token().is_some(), tables),
        offered: cfg!(feature = "sync") && current.is_on(Switch::OfferMusicbrainzCopy),
        unmade,
    }
}

#[cfg(feature = "ui")]
fn told_of(
    building: Option<&Building>,
    updating: Option<&resonate_musicbrainz::ReplicationStanding>,
    failed: Option<String>,
    held: Option<resonate_ui::MirrorTold>,
    stopped: impl FnOnce() -> bool,
) -> resonate_ui::MirrorTold {
    let holds = held.is_some();

    if let Some(building) = building {
        let (read, of) = building.bytes();

        return resonate_ui::MirrorTold::Building {
            step: step_of(building.phase()),
            done: (of > 0).then_some((read, of)),
            held: holds,
        };
    }

    if let Some(standing) = updating {
        return resonate_ui::MirrorTold::Updating(update_standing_of(standing));
    }

    if let Some(why) = failed {
        return resonate_ui::MirrorTold::Failed { why, held: holds };
    }
    match held {
        Some(held) => held,
        None if stopped() => resonate_ui::MirrorTold::Stopped,
        None => resonate_ui::MirrorTold::Absent,
    }
}

#[cfg(feature = "ui")]
impl resonate_ui::Mirroring for Mirroring {
    fn told(&self) -> resonate_ui::MirrorTold {
        let building = BUILDING.lock().clone();
        let updating = UPDATING
            .lock()
            .as_ref()
            .map(|updating| updating.replicating.standing());
        let unmade = *UNMADE.lock();
        let held = mirrored(&self.config)
            .held()
            .or_else(held_mirror)
            .map(|mirror| held_told(&mirror, &self.config, unmade));

        told_of(
            building.as_deref(),
            updating.as_ref(),
            FAILED.lock().clone(),
            held,
            stopped_here,
        )
    }

    fn build(&self) {
        if let Ok(folder) = folder() {
            forget_stopped(&folder);
        }

        build_in_the_background(&self.config);
    }

    fn cancel(&self) {
        stop_this_build();
    }

    fn update(&self) {
        update_in_the_background(&self.config);
    }

    fn stop_updating(&self) {
        stop_this_update();
    }

    fn remove(&self) {
        if let Err(error) = remove(&self.config) {
            tracing::warn!(%error, "the copy of MusicBrainz could not be removed");
        }
    }
}

#[cfg(feature = "sync")]
const ASKED_OF_A_DEVICE_WITHIN: Duration = Duration::from_secs(15);

#[cfg(feature = "sync")]
pub struct ConsultedHere {
    consultation: Consultation,
    config: Config,
}

#[cfg(feature = "sync")]
impl ConsultedHere {
    pub fn of(config: &Config) -> Arc<dyn resonate_sync::Consultable> {
        Arc::new(Self {
            consultation: consultation(config),
            config: config.clone(),
        })
    }
}

#[cfg(feature = "sync")]
fn offers_the_copy(config: &Config) -> bool {
    current(config).is_on(Switch::OfferMusicbrainzCopy)
}

#[cfg(feature = "sync")]
fn offered_unless_withheld(
    offers: bool,
    offered: impl FnOnce() -> Option<resonate_musicbrainz::Offered>,
) -> Option<resonate_musicbrainz::Offered> {
    if offers { offered() } else { None }
}

#[cfg(feature = "sync")]
impl resonate_sync::Consultable for ConsultedHere {
    fn consult(&self, asked: &[u8]) -> Option<resonate_sync::ConsultedAnswer> {
        self.consultation
            .consulted(asked)
            .map(|told| resonate_sync::ConsultedAnswer {
                answer: told.answer,
                at: told.at,
            })
    }

    fn kept_after(
        &self,
        after: u64,
        most: usize,
        asker: resonate_sync::DeviceId,
    ) -> Vec<resonate_sync::KeptAnswer> {
        self.consultation
            .kept_after(after, most, &asker.to_string())
            .into_iter()
            .map(|kept| resonate_sync::KeptAnswer {
                seq: kept.seq,
                at: kept.at,
                key: kept.key,
                packed: kept.packed,
            })
            .collect()
    }

    fn kept_mark(&self, device: resonate_sync::DeviceId) -> u64 {
        self.consultation.kept_mark(&device.to_string())
    }

    fn take_kept(
        &self,
        device: resonate_sync::DeviceId,
        answers: Vec<resonate_sync::KeptAnswer>,
        mark: u64,
    ) {
        let answers: Vec<resonate_musicbrainz::KeptAnswer> = answers
            .into_iter()
            .map(|kept| resonate_musicbrainz::KeptAnswer {
                seq: kept.seq,
                at: kept.at,
                key: kept.key,
                packed: kept.packed,
            })
            .collect();
        let taken = self
            .consultation
            .take_kept(&device.to_string(), &answers, mark);

        if taken > 0 {
            tracing::debug!(taken, "lookup answers another device kept were taken");
        }
    }

    fn export(&self, part: resonate_sync::ExportPart) -> Option<resonate_sync::OfferedExport> {
        let part = match part {
            resonate_sync::ExportPart::Copy => resonate_musicbrainz::CopyPart::TheCopy,
            resonate_sync::ExportPart::Amendments => resonate_musicbrainz::CopyPart::ItsAmendments,
        };
        let offered = offered_unless_withheld(offers_the_copy(&self.config), || {
            self.consultation.offered(part)
        })?;
        Some(resonate_sync::OfferedExport {
            dump: offered.dump,
            sequence: offered.sequence,
            size: offered.size,
            reader: Box::new(offered.file),
        })
    }
}

#[cfg(feature = "sync")]
pub struct AskedOfDevices<F>(pub F);

#[cfg(feature = "sync")]
impl<F> resonate_musicbrainz::Ask for AskedOfDevices<F>
where
    F: Fn(&mut dyn FnMut(&resonate_sync::Sync)) + Send + std::marker::Sync,
{
    fn devices(&self) -> Vec<String> {
        let mut devices = Vec::new();

        (self.0)(&mut |sync| {
            let mut online: Vec<resonate_sync::SyncDevice> = sync
                .shown()
                .devices
                .into_iter()
                .filter(|device| device.online && !device.this)
                .collect();

            online.sort_by_key(|device| !device.nearby);
            devices = online.iter().map(|device| device.id.to_string()).collect();
        });
        devices
    }

    fn ask(&self, device: &str, asked: Vec<u8>) -> resonate_musicbrainz::Asking {
        let Some(id) = device_named(device) else {
            return resonate_musicbrainz::Asking::Unanswered;
        };
        let mut asking = None;

        (self.0)(&mut |sync| asking = Some(sync.ask_to_consult(id, asked.clone())));
        match asking.map(|asking| asking.answer(ASKED_OF_A_DEVICE_WITHIN)) {
            Some(resonate_sync::Consulting::Answered { answer, at }) => {
                resonate_musicbrainz::Asking::Answered { answer, at }
            }

            Some(resonate_sync::Consulting::Unconsulted) => {
                resonate_musicbrainz::Asking::Unconsulted
            }

            Some(resonate_sync::Consulting::Unanswered) | None => {
                resonate_musicbrainz::Asking::Unanswered
            }
        }
    }
}

#[cfg(feature = "sync")]
fn device_named(hex: &str) -> Option<resonate_sync::DeviceId> {
    let mut id = resonate_sync::DeviceId([0; resonate_sync::DEVICE_BYTES]);

    if hex.len() != id.0.len() * 2 {
        return None;
    }

    for (at, byte) in id.0.iter_mut().enumerate() {
        *byte = u8::from_str_radix(hex.get(at * 2..at * 2 + 2)?, 16).ok()?;
    }
    Some(id)
}

#[cfg(test)]
mod tests {
    use std::{
        process,
        sync::atomic::{AtomicU64, Ordering},
    };

    #[cfg(feature = "ui")]
    use resonate_core::{Meter, Metering};
    use resonate_core::{Switch, Switches};
    #[cfg(feature = "sync")]
    use resonate_sync::{Consultable, ExportPart};

    use super::*;

    static SERIAL: AtomicU64 = AtomicU64::new(0);

    fn settings_file(text: &str) -> PathBuf {
        let path = std::env::temp_dir().join(format!(
            "resonate-musicbrainz-settings-{}-{}.toml",
            process::id(),
            SERIAL.fetch_add(1, Ordering::Relaxed)
        ));

        fs::write(&path, text).expect("a settings file");
        path
    }

    fn started_with(online: bool, mirror: bool, file: &Path) -> Config {
        Config {
            switches: Switches::UNSAID
                .with(Switch::Online, online)
                .with(Switch::MusicbrainzMirror, mirror),
            read_from: Some(file.to_path_buf()),
            ..Config::default()
        }
    }

    #[test]
    fn a_replication_says_its_packet_then_its_changes_and_then_its_entries() {
        let done = Replicated {
            from: 9_000,
            to: 12_345,
            changes: 7,
            documents: 3,
        };

        assert_eq!(
            replicated_said(&done),
            "The copy of MusicBrainz follows the changes up to packet 12345 (7 changes, 3 entries rewritten)."
        );
    }

    #[test]
    fn each_packet_is_said_as_it_is_applied_with_the_newest_where_it_is_known() {
        let known = PacketApplied {
            sequence: 12_345,
            changes: 1,
            newest: Some(12_350),
        };
        let unknown = PacketApplied {
            newest: None,
            changes: 40,
            ..known
        };

        assert_eq!(
            packet_applied_said(&known),
            "Packet 12345 of 12350 applied (1 change)."
        );
        assert_eq!(
            packet_applied_said(&unknown),
            "Packet 12345 applied (40 changes)."
        );
    }

    #[cfg(feature = "ui")]
    #[test]
    fn an_update_asked_is_refused_while_a_build_runs_while_online_is_off_and_with_no_token() {
        let followed = settings_file(FOLLOWING_THE_CHANGES);
        let offline = settings_file(
            "online = false\nmusicbrainz-mirror = true\n\
             musicbrainz-replication-token = \"metabrainz-sesame\"\n",
        );
        let tokenless = settings_file("online = true\nmusicbrainz-mirror = true\n");
        let running = Arc::new(Building::default());

        *BUILDING.lock() = Some(Arc::clone(&running));

        let while_building = update_in_the_background(&started_with(true, true, &followed));
        let busy = *UNMADE.lock();

        *BUILDING.lock() = None;

        let while_offline = update_in_the_background(&started_with(true, true, &offline));
        let offline_said = *UNMADE.lock();
        let without_a_token = update_in_the_background(&started_with(true, true, &tokenless));
        let tokenless_said = *UNMADE.lock();
        let with_a_malformed_token = update_in_the_background(&started_with(true, true, &followed));
        let malformed_said = *UNMADE.lock();

        for file in [&followed, &offline, &tokenless] {
            let _ = fs::remove_file(file);
        }

        assert!(!while_building);
        assert_eq!(busy, Some(resonate_ui::UpdateUnmade::Busy));
        assert!(!while_offline);
        assert_eq!(offline_said, Some(resonate_ui::UpdateUnmade::OnlineOff));
        assert!(!without_a_token);
        assert_eq!(tokenless_said, Some(resonate_ui::UpdateUnmade::NoToken));
        assert!(!with_a_malformed_token);
        assert_eq!(
            malformed_said,
            Some(resonate_ui::UpdateUnmade::MalformedToken)
        );
        assert!(UPDATING.lock().is_none());
    }

    #[cfg(feature = "ui")]
    #[test]
    fn a_failed_update_is_told_by_its_cause_and_a_stop_by_none() {
        let refused = failed(resonate_musicbrainz::Error::TokenRefused { status: 401 });
        let unpublished_schema = failed(resonate_musicbrainz::Error::PacketSchema {
            sequence: 9,
            found: 32,
            reads: 31,
        });
        let stopped = failed(resonate_musicbrainz::Error::Cancelled);

        assert_eq!(unmade_by(&refused), resonate_ui::UpdateUnmade::TokenRefused);
        assert_eq!(
            unmade_by(&unpublished_schema),
            resonate_ui::UpdateUnmade::NewSchema
        );
        assert_eq!(
            unmade_by(&Error::NoMusicbrainzCopy),
            resonate_ui::UpdateUnmade::NoCopy
        );
        assert!(was_cancelled(&stopped));
    }

    #[cfg(feature = "ui")]
    #[test]
    fn stopping_an_update_cancels_that_run_alone_and_a_switch_cancels_it_too() {
        let following = Arc::new(Building::default());

        *FOLLOWING.lock() = Some(Arc::clone(&following));

        let asked = begun_updating().expect("an update begun");
        let a_second = begun_updating();
        let mirroring = Mirroring {
            config: Config::default(),
        };

        resonate_ui::Mirroring::stop_updating(&mirroring);

        let stopped_alone = asked.stopping.is_cancelled() && !following.is_cancelled();

        *UPDATING.lock() = None;

        let switched = begun_updating().expect("another update begun");

        stop_building();

        let switched_off = switched.stopping.is_cancelled() && following.is_cancelled();

        *UPDATING.lock() = None;
        *FOLLOWING.lock() = None;

        assert!(a_second.is_none());
        assert!(stopped_alone);
        assert!(switched_off);
    }

    #[cfg(feature = "ui")]
    #[test]
    fn an_update_running_is_told_with_its_standing_and_a_copy_held_through_a_build_and_a_failure() {
        let standing = resonate_musicbrainz::ReplicationStanding {
            step: resonate_musicbrainz::ReplicationStep::Applying,
            from: 100,
            packet: 102,
            newest: Some(104),
            applied: 1,
            done: 30,
            of: 120,
        };
        let held = resonate_ui::MirrorTold::Held {
            dump: "20261111-002335".to_owned(),
            bytes: 1,
            followed: None,
            follows: follows_with(true, true),
            offered: false,
            unmade: None,
        };

        let updating = told_of(None, Some(&standing), None, Some(held.clone()), || false);
        let failed = told_of(
            None,
            None,
            Some("unread".to_owned()),
            Some(held.clone()),
            || false,
        );
        let building = told_of(Some(&Building::default()), None, None, Some(held), || false);

        assert_eq!(
            updating,
            resonate_ui::MirrorTold::Updating(resonate_ui::UpdateStanding {
                step: resonate_ui::UpdateStep::Applying,
                packet: 102,
                newest: Some(104),
                applied: 1,
                due: Some(4),
                done: Some((30, 120)),
            })
        );
        assert!(failed.holds_a_copy());
        assert!(building.holds_a_copy());
        assert_eq!(
            follows_with(false, true),
            resonate_ui::MirrorFollows::NoToken
        );
        assert_eq!(
            follows_with(true, false),
            resonate_ui::MirrorFollows::NoTables
        );
    }

    #[test]
    fn an_amended_copy_says_its_packet_and_how_long_ago_it_was_applied() {
        let now = std::time::UNIX_EPOCH + Duration::from_secs(40 * 365 * 24 * 60 * 60);
        let amended = AmendedTo {
            dump: "20260301-001001".to_owned(),
            sequence: 4_821,
            at: 40 * 365 * 24 * 60 * 60 - 5 * 60 * 60,
        };

        assert_eq!(
            amended_said(&amended, now),
            "It follows MusicBrainz's changes up to packet 4821, applied 5 hours ago."
        );
    }

    #[test]
    fn a_download_is_refused_when_the_settings_now_say_online_is_off_whatever_they_said_at_start() {
        let file = settings_file("online = false\n");
        let config = started_with(true, true, &file);

        let refused = build(&config, None, &Building::default());
        let _ = fs::remove_file(&file);

        assert!(matches!(refused, Err(Error::OnlineOff)));
        assert!(config.is_on(Switch::Online));
    }

    #[test]
    fn the_settings_as_they_stand_are_read_not_the_copy_made_at_start() {
        let file = settings_file("online = true\nmusicbrainz-mirror = false\n");
        let config = started_with(false, true, &file);

        let live = current(&config);
        let _ = fs::remove_file(&file);

        assert!(live.is_on(Switch::Online));
        assert!(!live.is_on(Switch::MusicbrainzMirror));
    }

    #[test]
    fn settings_that_will_not_read_leave_the_start_as_it_was() {
        let missing = std::env::temp_dir().join("resonate-musicbrainz-no-such-settings.toml");
        let config = started_with(true, true, &missing);

        let live = current(&config);

        assert!(live.is_on(Switch::Online));
        assert!(live.is_on(Switch::MusicbrainzMirror));
    }

    #[test]
    fn a_build_landing_after_the_mirror_was_switched_off_is_not_held() {
        let off = settings_file("musicbrainz-mirror = false\n");
        let on = settings_file("musicbrainz-mirror = true\n");
        let mirrored = Mirrored::default();
        let looked_at = AtomicU64::new(0);
        let held = || {
            looked_at.fetch_add(1, Ordering::Relaxed);
            None
        };

        landed(&started_with(true, true, &off), &mirrored, held);

        let after_off = looked_at.load(Ordering::Relaxed);

        landed(&started_with(true, false, &on), &mirrored, held);

        let after_on = looked_at.load(Ordering::Relaxed);
        let _ = fs::remove_file(&off);
        let _ = fs::remove_file(&on);

        assert_eq!(after_off, 0);
        assert_eq!(after_on, 1);
    }

    #[cfg(feature = "ui")]
    #[test]
    fn switching_online_or_the_mirror_off_cancels_the_build_running() {
        let running = Arc::new(Building::default());

        *BUILDING.lock() = Some(Arc::clone(&running));

        let before = running.is_cancelled();

        stop_building();

        let after = running.is_cancelled();

        let following = Arc::new(Building::default());

        *BUILDING.lock() = Some(Arc::clone(&following));
        follow(&Config::default(), false);

        let followed = following.is_cancelled();

        let kept_on = Arc::new(Building::default());

        *BUILDING.lock() = Some(Arc::clone(&kept_on));

        let untouched = !kept_on.is_cancelled();

        *BUILDING.lock() = None;

        assert!(!before);
        assert!(after);
        assert!(followed);
        assert!(untouched);
    }

    #[cfg(feature = "ui")]
    const FOLLOWING_THE_CHANGES: &str = "online = true\nmusicbrainz-mirror = true\n\
        musicbrainz-replication-token = \"metabrainz-sesame\"\n";

    #[cfg(feature = "ui")]
    fn followed() -> Option<Arc<Building>> {
        FOLLOWING.lock().clone()
    }

    #[cfg(feature = "ui")]
    #[test]
    fn a_follower_stopped_by_online_going_off_is_begun_again_when_it_comes_back_on() {
        let file = settings_file(FOLLOWING_THE_CHANGES);
        let config = started_with(true, true, &file);
        let a_build_keeps_any_follower_from_replicating = Arc::new(Building::default());

        *BUILDING.lock() = Some(Arc::clone(&a_build_keeps_any_follower_from_replicating));

        reached(&config, true);

        let first = followed().expect("following begun");

        reached(&config, false);

        let first_stopped = first.is_cancelled();

        reached(&config, true);

        let successor = followed().expect("following begun again");
        let successor_living = !successor.is_cancelled();

        stop_building();

        let _ = fs::remove_file(&file);

        assert!(first_stopped);
        assert!(!Arc::ptr_eq(&first, &successor));
        assert!(successor_living);
    }

    #[cfg(feature = "ui")]
    #[test]
    fn a_cancelled_follower_leaving_cannot_let_go_of_the_hold_of_the_one_begun_after_it() {
        let file = settings_file(FOLLOWING_THE_CHANGES);
        let config = started_with(true, true, &file);

        let first = begun_following(&config).expect("following begun");

        stop_building();

        let successor = begun_following(&config).expect("following begun again");
        let first_goes_on = still_following(&first, &config);
        let held_after_the_first_left = followed();
        let successor_goes_on = still_following(&successor, &config);

        stop_building();

        let successor_goes_on_once_stopped = still_following(&successor, &config);
        let held_after_the_successor_left = followed();
        let _ = fs::remove_file(&file);

        assert!(!first_goes_on);
        assert!(held_after_the_first_left.is_some_and(|held| Arc::ptr_eq(&held, &successor)));
        assert!(successor_goes_on);
        assert!(!successor_goes_on_once_stopped);
        assert!(held_after_the_successor_left.is_none());
    }

    #[cfg(feature = "ui")]
    fn a_folder(named: &str) -> PathBuf {
        let folder = std::env::temp_dir().join(format!(
            "resonate-musicbrainz-{named}-{}-{}",
            process::id(),
            SERIAL.fetch_add(1, Ordering::Relaxed)
        ));

        fs::create_dir_all(&folder).expect("a folder");
        folder
    }

    #[cfg(feature = "ui")]
    fn cancelled() -> Result<PathBuf> {
        Err(failed(resonate_musicbrainz::Error::Cancelled))
    }

    #[cfg(feature = "ui")]
    fn left_by_a_killed_build(folder: &Path) -> [PathBuf; 2] {
        let staging = folder.join("musicbrainz.staging.sqlite");
        let download = folder.join("downloads").join("20261111-002335");

        fs::create_dir_all(&download).expect("a download folder");
        fs::write(&staging, b"left by a build that was killed").expect("a staging file");
        fs::write(download.join(format!("{CORE_ARCHIVE}.part")), b"part").expect("a part");
        [staging, download]
    }

    #[cfg(feature = "ui")]
    #[test]
    fn a_killed_build_is_swept_once_none_runs_and_its_downloads_go_once_the_copy_is_off() {
        let folder = a_folder("swept");
        let [staging, download] = left_by_a_killed_build(&folder);

        let held = held_for_building(&folder).expect("a build under way");

        swept_in(&folder, false);

        let swept_while_building = !staging.exists() || !download.exists();

        drop(held);
        swept_in(&folder, true);

        let staging_left = staging.exists();
        let download_kept_while_on = download.exists();

        swept_in(&folder, false);

        let download_left_once_off = download.exists();
        let _ = fs::remove_dir_all(&folder);

        assert!(!swept_while_building);
        assert!(!staging_left);
        assert!(download_kept_while_on);
        assert!(!download_left_once_off);
    }

    #[cfg(feature = "ui")]
    #[test]
    fn a_stop_asked_through_the_pane_cancels_the_build_and_is_told_as_stopped_not_failed() {
        let dump = "20261111-002335";
        let folder = a_folder("stopped");
        let running = Arc::new(Building::default());
        let mirroring = Mirroring {
            config: Config::default(),
        };

        *BUILDING.lock() = Some(Arc::clone(&running));

        resonate_ui::Mirroring::cancel(&mirroring);

        let cancelled_by_the_pane = running.is_cancelled();

        ended(cancelled(), Some(dump), Some(&folder));
        *BUILDING.lock() = None;

        let told = told_of(None, None, FAILED.lock().clone(), None, stopped_here);
        let remembered = stopped_in(&folder);

        forget_stopped(&folder);

        let forgotten = stopped_in(&folder);
        let _ = fs::remove_dir_all(&folder);

        assert!(cancelled_by_the_pane);
        assert_eq!(told, resonate_ui::MirrorTold::Stopped);
        assert_eq!(remembered.as_deref(), Some(dump));
        assert_eq!(forgotten, None);
    }

    #[cfg(feature = "ui")]
    #[test]
    fn a_build_cancelled_by_a_switch_is_not_remembered_as_stopped() {
        let folder = a_folder("switched");
        let running = Arc::new(Building::default());

        *BUILDING.lock() = Some(Arc::clone(&running));

        stop_building();
        ended(cancelled(), Some("20261111-002335"), Some(&folder));
        *BUILDING.lock() = None;

        let remembered = stopped_in(&folder);
        let failed = FAILED.lock().clone();
        let _ = fs::remove_dir_all(&folder);

        assert!(running.is_cancelled());
        assert_eq!(remembered, None);
        assert_eq!(failed, None);
    }

    #[cfg(feature = "ui")]
    #[test]
    fn nothing_to_stop_is_no_stop_asked() {
        *BUILDING.lock() = None;

        let stopped = stop_this_build();

        assert!(!stopped);
        assert!(!STOP_ASKED.load(Ordering::Relaxed));
    }

    #[cfg(feature = "ui")]
    #[test]
    fn a_stopped_build_is_begun_again_by_itself_only_for_a_newer_export() {
        let stopped = "20261111-002335";
        let newer = "20261114-001836";
        let held = resonate_musicbrainz::Made {
            dump: "20261028-002217".to_owned(),
            built: 0,
        };

        let same_again = worth_building(stopped, None, Some(stopped));
        let next_export = worth_building(newer, None, Some(stopped));
        let held_and_stopped = worth_building(stopped, Some(&held), Some(stopped));
        let held_and_newer = worth_building(newer, Some(&held), Some(stopped));
        let only_held = worth_building(&held.dump, Some(&held), None);

        assert!(!same_again);
        assert!(next_export);
        assert!(!held_and_stopped);
        assert!(held_and_newer);
        assert!(!only_held);
    }

    #[cfg(feature = "sync")]
    #[test]
    fn a_copy_withheld_in_the_settings_is_refused_as_one_never_held() {
        let withholding = settings_file("offer-musicbrainz-copy = false\n");
        let offering = settings_file("online = true\n");
        let withheld = ConsultedHere {
            consultation: Consultation::new(None, None),
            config: started_with(true, true, &withholding),
        };
        let mut asked = false;

        let read_off = offers_the_copy(&started_with(true, true, &withholding));
        let read_on = offers_the_copy(&started_with(true, true, &offering));
        let unasked = offered_unless_withheld(false, || {
            asked = true;
            None
        });
        let copy = withheld.export(ExportPart::Copy);
        let amendments = withheld.export(ExportPart::Amendments);
        let _ = fs::remove_file(&withholding);
        let _ = fs::remove_file(&offering);

        assert!(!read_off);
        assert!(read_on);
        assert!(unasked.is_none());
        assert!(!asked);
        assert!(copy.is_none());
        assert!(amendments.is_none());
    }

    #[cfg(feature = "ui")]
    #[test]
    fn a_look_at_the_newest_export_waits_for_the_lookup_gate_the_setting_and_the_age_of_the_copy() {
        let metering = Metering::new();
        let gate = Gate::new(metering.clone(), true);
        let wanting = Config {
            switches: Switches::UNSAID
                .with(Switch::Online, true)
                .with(Switch::MusicbrainzMirror, true),
            ..Config::default()
        };
        let silent = Config {
            switches: wanting.switches.with(Switch::Online, false),
            ..wanting.clone()
        };
        let not_mirroring = Config {
            switches: wanting.switches.with(Switch::MusicbrainzMirror, false),
            ..wanting.clone()
        };
        let built = 1_000_000;
        let old = resonate_musicbrainz::Made {
            dump: "20260101-000000".to_owned(),
            built,
        };
        let later = built + LOOKED_AT_AGAIN_AFTER.as_secs();

        let open = due_for_a_look(&wanting, &gate, None, later);
        let old_is_due = due_for_a_look(&wanting, &gate, Some(&old), later);
        let fresh_is_not = !due_for_a_look(&wanting, &gate, Some(&old), later - 1);
        let offline_is_not = !due_for_a_look(&silent, &gate, None, later);
        let not_mirroring_is_not = !due_for_a_look(&not_mirroring, &gate, None, later);

        metering.report(Meter::Metered);

        let metered_is_not = !due_for_a_look(&wanting, &gate, None, later)
            && !due_for_a_look(&wanting, &gate, Some(&old), later);

        assert!(open);
        assert!(old_is_due);
        assert!(fresh_is_not);
        assert!(offline_is_not);
        assert!(not_mirroring_is_not);
        assert!(metered_is_not);
    }
}
