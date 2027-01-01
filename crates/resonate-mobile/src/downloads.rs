use std::{
    collections::{BTreeMap, BTreeSet},
    fmt,
    fs::File,
    io::{self, Read, Write},
    mem,
    os::fd::FromRawFd,
    path::Path,
    sync::{
        Arc, Weak,
        atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering},
        mpsc::{self, RecvTimeoutError},
    },
    thread,
    time::{Duration, SystemTime},
};

use parking_lot::Mutex;
use resonate_core::{Gate, Isrc, Mbid, SourceId};
use resonate_library::{
    ANSWERS_WITHIN, HostedServices, Hosting, Reachable, ServiceAccount, ServiceKind, ServiceOrder,
    planned,
};
use resonate_providers::{
    Asking, Authorizing, Away, Backends, Client, Delivered, Delivery, Identity, Obtained,
    PlaysInPlace, Provider, Providers, Reopened, Roles, SignsIn, TURNED_TO_APART,
    WAITED_ON_AFTER_AN_OFFER,
};

use crate::{
    Error, MobilePlayer, Result,
    apple_music::AppleMusicAccount,
    error::DownloadOp,
    features::SearchSong,
    partials::{Partial, Partials},
    served::PLAYED_IN_PLACE,
    words,
};

const JOBS_SETTLED_KEPT: usize = 16;
const CHUNK_BYTES: usize = 64 * 1024;
const LARGEST_DOWNLOAD: u64 = 8 * 1024 * 1024 * 1024;
const HEEDED_EVERY: Duration = Duration::from_millis(50);
const OFFER_HELD_FOR: Duration = Duration::from_secs(120);
const EXTENSION_UNNAMED: &str = "flac";

#[derive(Clone, Copy)]
struct OfferHeldFor(Duration);

impl Default for OfferHeldFor {
    fn default() -> Self {
        Self(OFFER_HELD_FOR)
    }
}

#[derive(Default)]
pub(crate) struct Downloads {
    partials: Option<Partials>,
    pub(crate) apple_music: AppleMusicAccount,
    jobs: Mutex<BTreeMap<u64, Arc<Job>>>,
    next: AtomicU64,
    parkings: AtomicU64,
    offer_held_for: OfferHeldFor,
    authorizing: Mutex<Option<SigningIn>>,
    sign_ins: AtomicU64,
    quick_connecting: Mutex<Option<QuickConnecting>>,
    quick_connects: AtomicU64,
    refreshed: Arc<Mutex<Option<String>>>,
    minted: Mutex<MintedDevices>,
    hosted_services_declined: AtomicBool,
    backends: Mutex<Backends>,
    order: Mutex<ServiceOrder>,
    stalling: Mutex<Gate>,
    waiting: AtomicUsize,
}

#[derive(Default)]
struct MintedDevices {
    remembered: BTreeMap<(String, String), String>,
    unreported: Vec<MintedJellyfinDevice>,
}

impl MintedDevices {
    fn remembered(&self, server: &str, user: &str) -> Option<String> {
        self.remembered
            .get(&(server.to_owned(), user.to_owned()))
            .cloned()
    }

    fn minted(&mut self, server: &str, user: &str, device: &str) {
        self.remembered
            .insert((server.to_owned(), user.to_owned()), device.to_owned());
        self.unreported.push(MintedJellyfinDevice {
            server: server.to_owned(),
            user: user.to_owned(),
            device: device.to_owned(),
        });
    }
}

#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct MintedJellyfinDevice {
    pub server: String,
    pub user: String,
    pub device: String,
}

struct QuickConnecting {
    attempt: u64,
    asking: resonate_jellyfin::QuickConnect,
    approving: resonate_jellyfin::Approving,
}

struct SigningIn {
    attempt: u64,
    client: Client,
    authorizing: Authorizing,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum MusicProvider {
    Monochrome,
    Subsonic,
    Tidal,
    HifiApi,
    Jellyfin,
    AppleMusic,
}

impl DownloadAccount {
    fn service_account(&self, apple_music: Option<&Path>) -> ServiceAccount {
        let text = Clone::clone;
        match self.provider {
            MusicProvider::Subsonic => ServiceAccount::Subsonic {
                server: text(&self.server),
                user: text(&self.user),
                password: text(&self.password),
            },
            MusicProvider::Jellyfin => ServiceAccount::Jellyfin {
                server: text(&self.server),
                user: text(&self.user),
                password: text(&self.password),
                token: text(&self.token),
                user_id: text(&self.user_id),
                device: text(&self.device),
            },
            MusicProvider::Tidal => ServiceAccount::Tidal {
                client_id: text(&self.client_id),
                client_secret: text(&self.client_secret),
                refresh_token: text(&self.refresh_token),
            },
            MusicProvider::HifiApi => ServiceAccount::HifiApi {
                server: text(&self.server),
                key: text(&self.password),
            },
            MusicProvider::Monochrome => ServiceAccount::Monochrome {
                server: text(&self.server),
            },
            MusicProvider::AppleMusic => ServiceAccount::AppleMusic {
                session: apple_music
                    .map(|session| session.to_string_lossy().into_owned())
                    .unwrap_or_default(),
            },
        }
    }
}

impl fmt::Display for MusicProvider {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Monochrome => "Monochrome",
            Self::Subsonic => words::downloads::subsonic(),
            Self::Tidal => "TIDAL",
            Self::HifiApi => words::downloads::hifi_api(),
            Self::Jellyfin => words::downloads::jellyfin(),
            Self::AppleMusic => "Apple Music",
        })
    }
}

#[derive(Clone, PartialEq, Eq, uniffi::Record)]
pub struct DownloadAccount {
    pub provider: MusicProvider,
    pub server: String,
    pub user: String,
    pub password: String,
    pub client_id: String,
    pub client_secret: String,
    pub refresh_token: String,
    #[uniffi(default = "")]
    pub token: String,
    #[uniffi(default = "")]
    pub user_id: String,
    #[uniffi(default = "")]
    pub device: String,
}

#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct ServiceRoles {
    pub scheme: String,
    pub stream: bool,
    pub download: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct ServiceBackend {
    pub scheme: String,
    pub title: String,
    pub offers_stream: bool,
    pub offers_download: bool,
    pub stream: bool,
    pub download: bool,
    #[uniffi(default = true)]
    pub set_up: bool,
}

pub(crate) struct Planned {
    pub(crate) account: DownloadAccount,
    pub(crate) reachable: Reachable,
    pub(crate) roles: Roles,
}

enum Reached {
    Monochrome(resonate_monochrome::Monochrome),
    Subsonic(resonate_subsonic::Subsonic),
    Tidal(resonate_tidal::Tidal),
    HifiApi(resonate_tidal::HifiApi),
    Jellyfin(resonate_jellyfin::Jellyfin),
    AppleMusic(resonate_apple_music::AppleMusic),
}

impl Reached {
    fn provider(self) -> Box<dyn Provider> {
        match self {
            Self::Monochrome(service) => Box::new(service),
            Self::Subsonic(service) => Box::new(service),
            Self::Tidal(service) => Box::new(service),
            Self::HifiApi(service) => Box::new(service),
            Self::Jellyfin(service) => Box::new(service),
            Self::AppleMusic(service) => Box::new(service),
        }
    }

    fn in_place(self) -> Arc<dyn PlaysInPlace> {
        match self {
            Self::Monochrome(service) => Arc::new(service),
            Self::Subsonic(service) => Arc::new(service),
            Self::Tidal(service) => Arc::new(service),
            Self::HifiApi(service) => Arc::new(service),
            Self::Jellyfin(service) => Arc::new(service),
            Self::AppleMusic(service) => Arc::new(service),
        }
    }
}

#[derive(Clone, Debug, uniffi::Record)]
pub struct DownloadOffer {
    pub job: u64,
    pub extension: String,
    pub name: String,
    pub provider: MusicProvider,
    pub total: Option<u64>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum DownloadPhase {
    Finding,
    Downloading,
    Validating,
    Done,
    Failed,
    Cancelled,
}

impl DownloadPhase {
    const fn is_settled(self) -> bool {
        matches!(self, Self::Done | Self::Failed | Self::Cancelled)
    }
}

#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct DownloadProgress {
    pub phase: DownloadPhase,
    pub received: u64,
    pub total: Option<u64>,
    pub provider: Option<MusicProvider>,
}

#[derive(Clone, Debug, uniffi::Record)]
pub struct JellyfinQuickConnect {
    pub code: String,
}

#[derive(Clone, PartialEq, Eq, uniffi::Record)]
pub struct JellyfinSession {
    pub token: String,
    pub user_id: String,
    pub device: String,
    pub name: String,
}

#[derive(Clone, Debug, uniffi::Record)]
pub struct TidalAuthorization {
    pub user_code: String,
    pub verify_at: String,
}

pub(crate) struct Job {
    id: u64,
    pub(crate) song: SearchSong,
    cancelled: AtomicBool,
    received: AtomicU64,
    standing: Mutex<Standing>,
}

struct Standing {
    phase: DownloadPhase,
    total: Option<u64>,
    provider: Option<MusicProvider>,
    taken_from: Option<String>,
    opened: Option<Parked>,
}

struct Parked {
    reader: Box<dyn Read + Send>,
    partial: Option<Partial>,
    parking: u64,
    _watched: mpsc::Sender<()>,
}

impl Job {
    fn new(id: u64, song: SearchSong) -> Self {
        Self {
            id,
            song,
            cancelled: AtomicBool::new(false),
            received: AtomicU64::new(0),
            standing: Mutex::new(Standing {
                phase: DownloadPhase::Finding,
                total: None,
                provider: None,
                taken_from: None,
                opened: None,
            }),
        }
    }

    fn is_cancelled(&self) -> bool {
        self.cancelled.load(Ordering::Acquire)
    }

    fn progress(&self) -> DownloadProgress {
        let standing = self.standing.lock();
        DownloadProgress {
            phase: standing.phase,
            received: self.received.load(Ordering::Acquire),
            total: standing.total,
            provider: standing.provider,
        }
    }

    pub(crate) fn moved_to(&self, phase: DownloadPhase) -> Result<()> {
        let mut standing = self.standing.lock();

        if self.is_cancelled() || standing.phase == DownloadPhase::Cancelled {
            standing.phase = DownloadPhase::Cancelled;
            return Err(Error::DownloadCancelled);
        }

        standing.phase = phase;
        Ok(())
    }

    pub(crate) fn settled<T>(&self, result: Result<T>) -> Result<T> {
        let mut standing = self.standing.lock();

        standing.phase = match &result {
            Ok(_) => standing.phase,
            Err(Error::DownloadCancelled) => DownloadPhase::Cancelled,
            Err(_) if self.is_cancelled() => DownloadPhase::Cancelled,
            Err(_) => DownloadPhase::Failed,
        };

        if result.is_err() {
            standing.opened = None;
        }
        result
    }

    pub(crate) fn done(&self) {
        self.standing.lock().phase = DownloadPhase::Done;
    }

    fn expire(&self, parking: u64) {
        let mut standing = self.standing.lock();

        if standing
            .opened
            .as_ref()
            .is_some_and(|parked| parked.parking == parking)
        {
            standing.opened = None;

            if !standing.phase.is_settled() {
                standing.phase = DownloadPhase::Failed;
            }
        }
    }

    pub(crate) fn taken_from(&self) -> Option<String> {
        self.standing.lock().taken_from.clone()
    }

    fn cancel(&self) {
        self.cancelled.store(true, Ordering::Release);

        let mut standing = self.standing.lock();

        standing.opened = None;

        if !standing.phase.is_settled() {
            standing.phase = DownloadPhase::Cancelled;
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Tried {
    Offered,
    Missed,
    Unheard,
}

pub(crate) struct Searched {
    pub(crate) offer: Result<DownloadOffer>,
    pub(crate) tried: Tried,
}

struct Heard {
    provider: MusicProvider,
    failure: Option<Error>,
}

struct Told {
    asked: Box<dyn Provider>,
    provider: MusicProvider,
    heard: Arc<Mutex<Vec<Heard>>>,
}

impl Provider for Told {
    fn source(&self) -> &SourceId {
        self.asked.source()
    }

    fn find(&self, identity: &Identity) -> resonate_providers::Result<Obtained> {
        let found = self.asked.find(identity);
        let failure = found.as_ref().err().map(|error| {
            tracing::warn!(%error, provider = %self.provider, "a download provider refused");
            failure_of(self.provider, error)
        });

        self.heard.lock().push(Heard {
            provider: self.provider,
            failure,
        });
        found
    }
}

pub(crate) fn failure_of(provider: MusicProvider, error: &resonate_providers::Error) -> Error {
    use resonate_providers::Error as Refusal;

    match error {
        Refusal::Io { source, .. } if source.kind() == io::ErrorKind::TimedOut => {
            Error::ProviderAway { provider }
        }

        Refusal::Io { .. } => Error::Unreachable { provider },
        Refusal::Refused { status, .. } => Error::ProviderRefused {
            provider,
            status: *status,
        },
        Refusal::Unwelcome { code, .. } => Error::AccountRefused {
            provider,
            code: *code,
        },
        Refusal::TurnedAway { .. } => Error::NotFound,
        Refusal::Untrusted { .. } => Error::ProviderUntrusted { provider },
        Refusal::Unaddressable { .. }
        | Refusal::NotTheService { .. }
        | Refusal::Redirected { .. } => Error::ProviderMisaddressed { provider },
        Refusal::StillQueued { .. }
        | Refusal::StillArriving { .. }
        | Refusal::Busy { .. }
        | Refusal::ToolFailed { .. }
        | Refusal::ToolNotRun { .. }
        | Refusal::Cancelled { .. } => Error::ProviderAway { provider },
        Refusal::Unreadable { .. }
        | Refusal::OffItsHosts { .. }
        | Refusal::NotOffered { .. }
        | Refusal::TooManyAlbums { .. }
        | Refusal::TooManySongs { .. }
        | Refusal::NotAnExtension => Error::ProviderUnreadable { provider },
        Refusal::AuthorizationLapsed { .. } => Error::SignInLapsed { provider },
        Refusal::AuthorizationDenied { .. } => Error::SignInDenied { provider },
    }
}

pub(crate) fn identity_of(song: &SearchSong) -> Identity {
    Identity {
        recording: Mbid::new(&song.recording).ok(),
        release: Mbid::new(&song.release).ok(),
        isrcs: song
            .isrcs
            .iter()
            .filter_map(|isrc| Isrc::new(isrc).ok())
            .collect(),
        title: song.title.clone(),
        artist: (!song.artist.is_empty()).then(|| song.artist.clone()),
        album: (!song.album.is_empty()).then(|| song.album.clone()),
        length: song.duration_ms.map(Duration::from_millis),
        disc: song.disc,
        position: song.position,
        ..Identity::default()
    }
}

const UNFILEABLE: [char; 9] = ['/', '\\', '?', ':', '*', '"', '<', '>', '|'];

pub(crate) fn file_stem_of(song: &SearchSong) -> String {
    format!("{} - {}", song.artist, song.title)
        .chars()
        .map(|letter| {
            if letter.is_control() || UNFILEABLE.contains(&letter) {
                '_'
            } else {
                letter
            }
        })
        .collect()
}

struct Taken {
    reader: Box<dyn Read + Send>,
    partial: Option<Partial>,
    length: Option<u64>,
    extension: String,
    provider: MusicProvider,
    taken_from: String,
}

enum Unopened {
    Gone,
    Failed(Error),
}

struct Waiting<'a>(&'a AtomicUsize);

impl<'a> Waiting<'a> {
    fn begin(count: &'a AtomicUsize) -> Self {
        count.fetch_add(1, Ordering::AcqRel);
        Self(count)
    }
}

impl Drop for Waiting<'_> {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::AcqRel);
    }
}

impl Downloads {
    pub(crate) fn under(folder: &Path) -> Self {
        let partials = Partials::under(folder);

        partials.sweep(SystemTime::now());
        Self {
            partials: Some(partials),
            apple_music: AppleMusicAccount::under(folder),
            ..Self::default()
        }
    }

    pub(crate) fn stall_by(&self, gate: Gate) {
        *self.stalling.lock() = gate;
    }

    pub(crate) fn are_waiting(&self) -> bool {
        self.waiting.load(Ordering::Acquire) > 0
    }

    fn waits_out_the_meter(&self, job: &Job) -> Result<()> {
        let gate = self.stalling.lock().clone();

        if !gate.is_shut() {
            return Ok(());
        }

        let _waiting = Waiting::begin(&self.waiting);

        while gate.is_shut() {
            if job.is_cancelled() {
                return Err(Error::DownloadCancelled);
            }

            gate.wait_while_shut(HEEDED_EVERY);
        }
        Ok(())
    }

    pub(crate) fn begin(&self, song: SearchSong) -> u64 {
        let id = self.next.fetch_add(1, Ordering::Relaxed);
        let mut jobs = self.jobs.lock();

        let settled: Vec<u64> = jobs
            .iter()
            .filter(|(_, job)| job.standing.lock().phase.is_settled())
            .map(|(id, _)| *id)
            .collect();

        for gone in settled
            .iter()
            .take(settled.len().saturating_sub(JOBS_SETTLED_KEPT))
        {
            jobs.remove(gone);
        }

        jobs.insert(id, Arc::new(Job::new(id, song)));
        id
    }

    pub(crate) fn job(&self, job: u64) -> Result<Arc<Job>> {
        self.jobs
            .lock()
            .get(&job)
            .cloned()
            .ok_or(Error::UnknownDownload)
    }

    pub(crate) fn progress(&self, job: u64) -> Option<DownloadProgress> {
        self.jobs.lock().get(&job).map(|job| job.progress())
    }

    pub(crate) fn cancel(&self, job: u64) {
        if let Some(job) = self.jobs.lock().get(&job) {
            job.cancel();
        }
    }

    pub(crate) fn cancel_every_job(&self) {
        for job in self.jobs.lock().values() {
            job.cancel();
        }
    }

    fn sign_in_asked(&self) -> u64 {
        self.sign_ins.fetch_add(1, Ordering::AcqRel) + 1
    }

    fn sign_in_began(&self, attempt: u64, client: Client, authorizing: Authorizing) {
        let mut slot = self.authorizing.lock();

        if self.sign_ins.load(Ordering::Acquire) == attempt {
            *slot = Some(SigningIn {
                attempt,
                client,
                authorizing,
            });
        }
    }

    fn cancel_sign_in(&self) {
        self.sign_ins.fetch_add(1, Ordering::AcqRel);
    }

    fn quick_connect_asked(&self) -> u64 {
        self.quick_connects.fetch_add(1, Ordering::AcqRel) + 1
    }

    fn quick_connect_began(
        &self,
        attempt: u64,
        asking: resonate_jellyfin::QuickConnect,
        approving: resonate_jellyfin::Approving,
    ) {
        let mut slot = self.quick_connecting.lock();

        if self.quick_connects.load(Ordering::Acquire) == attempt {
            *slot = Some(QuickConnecting {
                attempt,
                asking,
                approving,
            });
        }
    }

    fn cancel_quick_connect(&self) {
        self.quick_connects.fetch_add(1, Ordering::AcqRel);
    }

    fn quick_connected(
        &self,
        unreached: &(dyn Fn() -> bool + Sync),
    ) -> Result<Option<JellyfinSession>> {
        let QuickConnecting {
            attempt,
            asking,
            approving,
        } = self
            .quick_connecting
            .lock()
            .take()
            .ok_or(Error::DownloadExpired)?;
        let ended = || self.quick_connects.load(Ordering::Acquire) != attempt || unreached();
        asking
            .approved(&approving, &ended)
            .map(|signed| {
                signed.map(|signed| JellyfinSession {
                    token: signed.session.token,
                    user_id: signed.session.user,
                    device: signed.session.device,
                    name: signed.name,
                })
            })
            .map_err(|source| failure_of(MusicProvider::Jellyfin, &source))
    }

    fn signed_in(
        &self,
        signs_in: &dyn SignsIn,
        unreached: &(dyn Fn() -> bool + Sync),
    ) -> Result<Option<String>> {
        let SigningIn {
            attempt,
            client,
            authorizing,
        } = self
            .authorizing
            .lock()
            .take()
            .ok_or(Error::DownloadExpired)?;
        let ended = || self.sign_ins.load(Ordering::Acquire) != attempt || unreached();
        signs_in
            .authorized(&client, &authorizing, &ended)
            .map(|token| token.map(|token| token.into_string()))
            .map_err(|source| failure_of(MusicProvider::Tidal, &source))
    }

    pub(crate) fn hosted_services_allowed(&self, allowed: bool) {
        self.hosted_services_declined
            .store(!allowed, Ordering::Release);
    }

    fn roles_are(&self, chosen: Vec<ServiceRoles>) {
        let mut backends = Backends::default();

        for service in chosen {
            backends.choose(
                &service.scheme,
                Roles {
                    stream: service.stream,
                    download: service.download,
                },
            );
        }

        *self.backends.lock() = backends;
    }

    pub(crate) fn planned(&self, accounts: Vec<DownloadAccount>) -> Vec<Planned> {
        let hosted =
            HostedServices::allowed(!self.hosted_services_declined.load(Ordering::Acquire));
        let apple_music = self.apple_music.session_held();

        let mut services = planned(
            accounts.into_iter().map(|account| {
                let service = account.service_account(apple_music.as_deref());
                (account, service)
            }),
            hosted,
        );
        let order = self.order.lock().clone();
        let backends = self.backends.lock();

        services.sort_by_key(|(_, reachable)| {
            order
                .kinds()
                .iter()
                .position(|kind| *kind == reachable.kind())
        });
        services
            .into_iter()
            .map(|(account, reachable)| Planned {
                account,
                roles: reachable.offers().and(backends.chosen(reachable.scheme())),
                reachable,
            })
            .collect()
    }

    fn ranked(&self, accounts: Vec<DownloadAccount>) -> Vec<ServiceBackend> {
        let planned = self.planned(accounts);
        let order = self.order.lock().clone();
        let backends = self.backends.lock();
        on_a_phone(&order)
            .map(|kind| {
                let offered = kind.offers();
                let roles = offered.and(backends.chosen(kind.scheme()));
                ServiceBackend {
                    scheme: kind.scheme().to_owned(),
                    title: kind.title().to_owned(),
                    offers_stream: offered.stream,
                    offers_download: offered.download,
                    stream: roles.stream,
                    download: roles.download,
                    set_up: planned
                        .iter()
                        .any(|planned| planned.reachable.kind() == kind),
                }
            })
            .collect()
    }

    fn reached(&self, reachable: &Reachable) -> Option<Reached> {
        Some(match reachable {
            Reachable::Monochrome(Hosting::Custom(server)) => {
                Reached::Monochrome(resonate_monochrome::Monochrome::at(server))
            }

            Reachable::Monochrome(Hosting::Hosted) => {
                Reached::Monochrome(resonate_monochrome::Monochrome::hosted())
            }

            Reachable::Subsonic(login) => {
                Reached::Subsonic(resonate_subsonic::Subsonic::at(resonate_subsonic::Server {
                    url: login.url.clone(),
                    user: login.user.clone(),
                    password: login.password.clone(),
                }))
            }

            Reachable::Jellyfin(login) => {
                let stored = login
                    .install_device
                    .clone()
                    .or_else(|| self.minted.lock().remembered(&login.url, &login.user));

                Reached::Jellyfin(
                    resonate_jellyfin::Jellyfin::at(resonate_jellyfin::Server {
                        url: login.url.clone(),
                        user: login.user.clone(),
                        password: login.password.clone(),
                        kept: login.session.as_ref().map(|session| {
                            resonate_jellyfin::KeptSession {
                                token: session.token.clone(),
                                user: session.user.clone(),
                                device: session.device.clone(),
                            }
                        }),
                    })
                    .keeping_device(stored.as_deref(), |device| {
                        self.minted.lock().minted(&login.url, &login.user, device);
                    }),
                )
            }

            Reachable::Tidal(login) => {
                let refreshed = Arc::clone(&self.refreshed);
                Reached::Tidal(
                    resonate_tidal::Tidal::signed_in(resonate_tidal::Account {
                        client_id: login.client_id.clone(),
                        client_secret: login.client_secret.clone(),
                        refresh_token: login.refresh_token.clone(),
                    })
                    .telling(move |token| {
                        *refreshed.lock() = Some(token.into_string());
                    }),
                )
            }

            Reachable::Resonate(key) => Reached::HifiApi(
                resonate_tidal::HifiApi::at(resonate_tidal::OWN_SERVER)
                    .with_secret(key.as_str())
                    .known_as_resonate(),
            ),

            Reachable::HifiApi(Hosting::Custom(server)) => {
                Reached::HifiApi(resonate_tidal::HifiApi::at(server))
            }

            Reachable::HifiApi(Hosting::Hosted) => {
                Reached::HifiApi(resonate_tidal::HifiApi::hosted())
            }

            Reachable::AppleMusic(login) => {
                let store = resonate_apple_music::SessionStore::new(&login.session);

                match resonate_apple_music::AppleMusic::from_session(store) {
                    Ok(service) => Reached::AppleMusic(service),

                    Err(error) => {
                        tracing::warn!(%error, "the Apple Music session could not be read");
                        return None;
                    }
                }
            }

            Reachable::YoutubeMusic(_) => return None,
        })
    }

    pub(crate) fn in_place_of(&self, reachable: &Reachable) -> Option<Arc<dyn PlaysInPlace>> {
        self.reached(reachable).map(Reached::in_place)
    }

    pub(crate) fn find(
        &self,
        job: &Arc<Job>,
        accounts: Vec<DownloadAccount>,
        refused: &BTreeSet<String>,
        reaching: &(dyn Fn() -> bool + Sync),
    ) -> Searched {
        let planned: Vec<Planned> = self
            .planned(accounts)
            .into_iter()
            .filter(|planned| planned.roles.download)
            .collect();

        if planned.is_empty() {
            return Searched {
                offer: job.settled(Err(Error::NoProvider)),
                tried: Tried::Unheard,
            };
        }

        if let Err(cancelled) = job.moved_to(DownloadPhase::Finding) {
            return Searched {
                offer: Err(cancelled),
                tried: Tried::Unheard,
            };
        }

        job.received.store(0, Ordering::Release);

        if let Err(waited_out) = self.waits_out_the_meter(job) {
            return Searched {
                offer: job.settled(Err(waited_out)),
                tried: Tried::Unheard,
            };
        }

        let heard = Arc::new(Mutex::new(Vec::new()));
        let mut asked = Vec::new();
        let mut providers = Providers::none();

        for planned in planned {
            let provider = planned.account.provider;
            let Some(searching) = self.reached(&planned.reachable).map(Reached::provider) else {
                continue;
            };

            let told = Told {
                asked: searching,
                provider,
                heard: Arc::clone(&heard),
            };

            asked.push((told.source().clone(), provider));
            providers = providers.and(Arc::new(told));
        }

        let cancelled = || job.is_cancelled() || !reaching();
        let declined = |delivered: &Delivered| refused.contains(&delivered.taken_from().to_uri());

        let answer = providers.first(
            &identity_of(&job.song),
            &Asking {
                within: ANSWERS_WITHIN,
                cancelled: &cancelled,
                turning_to: &|_| {},
                declined: &declined,
                passing: &[],
                apart: TURNED_TO_APART,
                grace: WAITED_ON_AFTER_AN_OFFER,
                earlier_rounds_said_no: true,
            },
            &mut Away::default(),
        );

        let tried = if answer.delivered.is_some() {
            Tried::Offered
        } else if answer.heard_from_every_provider() {
            Tried::Missed
        } else {
            Tried::Unheard
        };
        let kind_of = |source: &SourceId| {
            asked
                .iter()
                .find(|(asked, _)| asked == source)
                .map(|(_, provider)| *provider)
        };
        let offers: Vec<Delivered> = answer
            .delivered
            .into_iter()
            .chain(answer.held_back)
            .collect();
        let heard = std::mem::take(&mut *heard.lock());

        let offer = if offers.is_empty() {
            Err(nothing_found(job, reaching, heard, &asked))
        } else {
            self.first_opened(job, offers, &kind_of, reaching)
        };
        Searched {
            offer: job.settled(offer),
            tried,
        }
    }

    fn first_opened(
        &self,
        job: &Arc<Job>,
        offers: Vec<Delivered>,
        kind_of: &dyn Fn(&SourceId) -> Option<MusicProvider>,
        reaching: &(dyn Fn() -> bool + Sync),
    ) -> Result<DownloadOffer> {
        let mut failure = None;

        for offered in offers {
            let Some(provider) = kind_of(&offered.provider) else {
                continue;
            };
            match opened(job, self.partials.as_ref(), offered, provider, reaching)? {
                Ok(taken) => return Ok(self.held_for_a_destination(job, taken)),
                Err(Unopened::Gone) => {}

                Err(Unopened::Failed(error)) => {
                    failure.get_or_insert(error);
                }
            }
        }
        Err(failure.unwrap_or(Error::NotFound))
    }

    pub(crate) fn served(
        &self,
        job: &Arc<Job>,
        streamed: resonate_providers::Streamed,
        extension: String,
        provider: MusicProvider,
        taken_from: String,
    ) -> Result<DownloadOffer> {
        job.moved_to(DownloadPhase::Finding)?;
        self.waits_out_the_meter(job)?;

        let length = streamed.length();
        Ok(self.held_for_a_destination(
            job,
            Taken {
                reader: Box::new(streamed),
                partial: None,
                length,
                extension,
                provider,
                taken_from,
            },
        ))
    }

    fn held_for_a_destination(&self, job: &Arc<Job>, taken: Taken) -> DownloadOffer {
        let name = resonate_core::naming::named_within(
            "",
            std::ffi::OsStr::new(&file_stem_of(&job.song)),
            format!(".{}", taken.extension),
        )
        .to_string_lossy()
        .into_owned();
        let mut standing = job.standing.lock();

        standing.total = taken.length;
        standing.provider = Some(taken.provider);
        standing.taken_from = Some(taken.taken_from);
        standing.opened = Some(self.parked(job, taken.reader, taken.partial));
        DownloadOffer {
            job: job.id,
            extension: taken.extension,
            name,
            provider: taken.provider,
            total: taken.length,
        }
    }

    fn parked(
        &self,
        job: &Arc<Job>,
        reader: Box<dyn Read + Send>,
        partial: Option<Partial>,
    ) -> Parked {
        let parking = self.parkings.fetch_add(1, Ordering::Relaxed);
        let (watched, released) = mpsc::channel::<()>();
        let held_for = self.offer_held_for.0;
        let job = Arc::downgrade(job);

        let watchdog = thread::Builder::new()
            .name("resonate-download-offer".into())
            .spawn(move || expire_unless_taken(&released, &job, parking, held_for));

        if let Err(error) = watchdog {
            tracing::warn!(%error, "an offered download is not watched for being left");
        }
        Parked {
            reader,
            partial,
            parking,
            _watched: watched,
        }
    }

    pub(crate) fn download(
        &self,
        job: &Job,
        mut output: File,
        reaching: &dyn Fn() -> bool,
    ) -> Result<u64> {
        let parked = job.standing.lock().opened.take();
        let Parked {
            mut reader,
            partial,
            ..
        } = parked.ok_or(Error::DownloadExpired)?;

        job.moved_to(DownloadPhase::Downloading)?;

        let from = partial.as_ref().map_or(0, Partial::from);

        job.received.store(from, Ordering::Release);

        let total = partial.as_ref().and_then(|_| job.standing.lock().total);
        let mut bytes = from;
        let mut buffer = vec![0_u8; CHUNK_BYTES];

        let copied = loop {
            if job.is_cancelled() {
                break Err(Error::DownloadCancelled);
            }

            if let Err(cancelled) = self.waits_out_the_meter(job) {
                break Err(cancelled);
            }

            if !reaching() {
                break Err(Error::OnlineOff);
            }

            let count = match reader.read(&mut buffer) {
                Ok(0) if total.is_some_and(|total| bytes < total) => {
                    break Err(Error::DownloadIo {
                        op: DownloadOp::Read,
                        source: io::ErrorKind::UnexpectedEof.into(),
                    });
                }

                Ok(0) => break Ok(bytes),
                Ok(count) => count,
                Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,

                Err(source) => {
                    break Err(Error::DownloadIo {
                        op: DownloadOp::Read,
                        source,
                    });
                }
            };

            bytes = bytes.saturating_add(count as u64);

            if bytes > LARGEST_DOWNLOAD {
                break Err(Error::DownloadTooLarge);
            }

            let written = match &partial {
                Some(partial) => partial.append(&buffer[..count]),
                None => output.write_all(&buffer[..count]),
            };

            if let Err(source) = written {
                break Err(Error::DownloadIo {
                    op: DownloadOp::Write,
                    source,
                });
            }

            job.received.store(bytes, Ordering::Release);
        };
        let delivered = match partial {
            None => copied,
            Some(partial) => handed_over(job, partial, copied, &mut output),
        };
        let finished = delivered.and_then(|bytes| {
            output
                .flush()
                .and_then(|()| output.sync_all())
                .map(|()| bytes)
                .map_err(|source| Error::DownloadIo {
                    op: DownloadOp::Finish,
                    source,
                })
        });
        job.settled(finished)
    }
}

fn handed_over(
    job: &Job,
    partial: Partial,
    streamed: Result<u64>,
    output: &mut File,
) -> Result<u64> {
    let bytes = match streamed {
        Ok(bytes) => bytes,

        Err(Error::DownloadTooLarge) => {
            partial.finished();
            return Err(Error::DownloadTooLarge);
        }

        Err(error) => {
            if let Err(error) = partial.kept() {
                tracing::warn!(%error, "a partial download could not be kept");
            }

            return Err(error);
        }
    };

    partial.kept().map_err(|source| Error::DownloadIo {
        op: DownloadOp::Finish,
        source,
    })?;
    partial.replay(&mut |chunk| {
        if job.is_cancelled() {
            return Err(Error::DownloadCancelled);
        }
        output.write_all(chunk).map_err(|source| Error::DownloadIo {
            op: DownloadOp::Write,
            source,
        })
    })?;
    partial.finished();
    Ok(bytes)
}

fn expire_unless_taken(
    released: &mpsc::Receiver<()>,
    job: &Weak<Job>,
    parking: u64,
    held_for: Duration,
) {
    if matches!(
        released.recv_timeout(held_for),
        Err(RecvTimeoutError::Timeout)
    ) && let Some(job) = job.upgrade()
    {
        job.expire(parking);
    }
}

fn nothing_found(
    job: &Job,
    reaching: &(dyn Fn() -> bool + Sync),
    heard: Vec<Heard>,
    asked: &[(SourceId, MusicProvider)],
) -> Error {
    if job.is_cancelled() {
        return Error::DownloadCancelled;
    }

    if !reaching() {
        return Error::OnlineOff;
    }

    let late = asked
        .iter()
        .map(|(_, provider)| *provider)
        .find(|provider| heard.iter().all(|heard| heard.provider != *provider));

    if let Some(failure) = heard.into_iter().find_map(|heard| heard.failure) {
        return failure;
    }
    late.map_or(Error::NotFound, |provider| Error::ProviderAway { provider })
}

fn opened(
    job: &Job,
    partials: Option<&Partials>,
    offered: Delivered,
    provider: MusicProvider,
    reaching: &(dyn Fn() -> bool + Sync),
) -> Result<std::result::Result<Taken, Unopened>> {
    let taken_from = offered.taken_from().to_uri();
    match offered.delivery {
        Delivery::File(path) => {
            let extension = path
                .extension()
                .and_then(|extension| extension.to_str())
                .unwrap_or(EXTENSION_UNNAMED)
                .to_owned();
            let file = File::open(&path).map_err(|source| Error::DownloadIo {
                op: DownloadOp::Open,
                source,
            })?;
            let length = file.metadata().ok().map(|metadata| metadata.len());
            Ok(Ok(Taken {
                reader: Box::new(file),
                partial: None,
                length,
                extension,
                provider,
                taken_from,
            }))
        }

        Delivery::Stream {
            extension, opening, ..
        } => {
            let claimed = partials
                .filter(|_| opening.is_resumable())
                .and_then(|partials| partials.claim(&job.song, &taken_from));
            let held = claimed.as_ref().and_then(Partial::held);
            let reopened = heeding(job, reaching, move || opening.open_resuming(held))?;
            Ok(match reopened {
                Ok(Reopened::Reading(resumed)) => {
                    let begun = claimed.map(|claimed| {
                        claimed.begun(
                            &job.song,
                            &taken_from,
                            resumed.from,
                            resumed.length,
                            resumed.validators,
                        )
                    });
                    let partial = match begun {
                        Some(Ok(partial)) => Some(partial),

                        Some(Err(source)) if resumed.from > 0 => {
                            return Ok(Err(Unopened::Failed(Error::DownloadIo {
                                op: DownloadOp::Write,
                                source,
                            })));
                        }

                        Some(Err(error)) => {
                            tracing::warn!(%error, "a download is not kept as it arrives");
                            None
                        }

                        None => None,
                    };
                    Ok(Taken {
                        reader: resumed.reader,
                        partial,
                        length: resumed.length,
                        extension: extension.as_str().to_owned(),
                        provider,
                        taken_from,
                    })
                }

                Ok(Reopened::Gone) => {
                    if let Some(claimed) = claimed {
                        claimed.finished();
                    }
                    Err(Unopened::Gone)
                }

                Err(error) => {
                    tracing::warn!(%error, %provider, "an offered download could not be opened");
                    Err(Unopened::Failed(failure_of(provider, &error)))
                }
            })
        }
    }
}

fn heeding<T: Send + 'static>(
    job: &Job,
    reaching: &(dyn Fn() -> bool + Sync),
    work: impl FnOnce() -> T + Send + 'static,
) -> Result<T> {
    let (told, answer) = mpsc::sync_channel(1);

    thread::Builder::new()
        .name("resonate-download-opening".to_owned())
        .spawn(move || {
            let _ = told.send(work());
        })
        .map_err(|source| Error::DownloadIo {
            op: DownloadOp::Open,
            source,
        })?;
    loop {
        match answer.recv_timeout(HEEDED_EVERY) {
            Ok(value) => return Ok(value),

            Err(RecvTimeoutError::Timeout) if job.is_cancelled() => {
                return Err(Error::DownloadCancelled);
            }

            Err(RecvTimeoutError::Timeout) if !reaching() => return Err(Error::OnlineOff),
            Err(RecvTimeoutError::Timeout) => {}

            Err(RecvTimeoutError::Disconnected) => {
                return Err(Error::DownloadIo {
                    op: DownloadOp::Open,
                    source: io::Error::from(io::ErrorKind::BrokenPipe),
                });
            }
        }
    }
}

pub(crate) fn is_on_a_phone(kind: ServiceKind) -> bool {
    PLAYED_IN_PLACE.contains(&kind.scheme())
}

fn on_a_phone(order: &ServiceOrder) -> impl Iterator<Item = ServiceKind> {
    order
        .kinds()
        .iter()
        .copied()
        .filter(|kind| is_on_a_phone(*kind))
}

fn provider_order_of(schemes: &[String]) -> ServiceOrder {
    let named = schemes
        .iter()
        .filter_map(|scheme| ServiceKind::by_scheme(scheme))
        .filter(|kind| is_on_a_phone(*kind));
    let built_in = ServiceKind::ALL
        .into_iter()
        .filter(|kind| is_on_a_phone(*kind));
    ServiceOrder::led_by(named.chain(built_in))
}

#[uniffi::export]
#[must_use]
pub fn provider_order_moved(order: Vec<String>, scheme: String, onto: u32) -> Vec<String> {
    let order = provider_order_of(&order);
    let moved = match ServiceKind::by_scheme(&scheme).filter(|kind| is_on_a_phone(*kind)) {
        Some(kind) => order.moved(kind, (onto as usize).min(PLAYED_IN_PLACE.len() - 1)),
        None => order,
    };
    on_a_phone(&moved)
        .map(|kind| kind.scheme().to_owned())
        .collect()
}

#[uniffi::export]
impl MobilePlayer {
    pub fn begin_download(&self, song: SearchSong) -> u64 {
        self.downloads.begin(song)
    }

    pub fn find_download(&self, job: u64, accounts: Vec<DownloadAccount>) -> Result<DownloadOffer> {
        let job = self.downloads.job(job)?;

        job.settled(self.require_online())?;

        if job.song.served_catalog.is_some() {
            self.serve_from(accounts);
            job.settled(self.check_explore_download(&job.song))?;
            return self
                .found_served(&job, job.song.served.as_deref().unwrap_or_default())
                .offer;
        }

        let client = Arc::clone(self.services.online.client());
        let reaching = move || client.is_reaching();
        let refused = self.catalog.refused_offers(&job.song, SystemTime::now())?;

        let searched = match job.song.served.clone() {
            Some(served) => self.found_served(&job, &served),
            None => self.downloads.find(&job, accounts, &refused, &reaching),
        };

        if let Err(error) = self.catalog.note_wanted_tried(&job.song, searched.tried) {
            tracing::warn!(%error, "a wanted song's try could not be noted");
        }
        searched.offer
    }

    pub fn download_offer(&self, job: u64, descriptor: i32) -> Result<u64> {
        let output = fresh_destination(descriptor)?;
        let job = self.downloads.job(job)?;

        job.settled(self.require_online())?;

        let client = Arc::clone(self.services.online.client());
        self.downloads
            .download(&job, output, &move || client.is_reaching())
    }

    pub fn configure_hosted_services(&self, enabled: bool) {
        self.downloads.hosted_services_allowed(enabled);
    }

    pub fn configure_service_roles(&self, chosen: Vec<ServiceRoles>) {
        self.downloads.roles_are(chosen);
    }

    pub fn service_backends(&self, accounts: Vec<DownloadAccount>) -> Vec<ServiceBackend> {
        self.downloads.ranked(accounts)
    }

    pub fn configure_provider_order(&self, order: Vec<String>) {
        *self.downloads.order.lock() = provider_order_of(&order);
    }

    pub fn download_progress(&self, job: u64) -> Option<DownloadProgress> {
        self.downloads.progress(job)
    }

    pub fn cancel_download(&self, job: u64) {
        self.downloads.cancel(job);
    }

    pub fn authorize_tidal(&self, client_id: String, secret: String) -> Result<TidalAuthorization> {
        self.require_online()?;

        let attempt = self.downloads.sign_in_asked();
        let client = Client {
            id: client_id,
            secret: (!secret.is_empty()).then_some(secret),
        };
        let authorizing = resonate_tidal::TidalSignIn::at(resonate_tidal::Endpoints::tidal())
            .authorizing(&client)
            .map_err(|source| failure_of(MusicProvider::Tidal, &source))?;
        let request = TidalAuthorization {
            user_code: authorizing.user_code.clone(),
            verify_at: authorizing.verify_at.clone(),
        };

        self.downloads.sign_in_began(attempt, client, authorizing);
        Ok(request)
    }

    pub fn finish_tidal_authorization(&self) -> Result<Option<String>> {
        self.require_online()?;
        self.downloads.signed_in(
            &resonate_tidal::TidalSignIn::at(resonate_tidal::Endpoints::tidal()),
            &|| !self.services.online.client().is_reaching(),
        )
    }

    pub fn cancel_tidal_authorization(&self) {
        self.downloads.cancel_sign_in();
    }

    pub fn refreshed_tidal_token(&self) -> Option<String> {
        self.downloads.refreshed.lock().take()
    }

    pub fn minted_jellyfin_devices(&self) -> Vec<MintedJellyfinDevice> {
        mem::take(&mut self.downloads.minted.lock().unreported)
    }

    pub fn begin_jellyfin_quick_connect(&self, server: String) -> Result<JellyfinQuickConnect> {
        self.require_online()?;

        let attempt = self.downloads.quick_connect_asked();
        let asking = resonate_jellyfin::QuickConnect::at(&server);
        let offered = asking
            .offered()
            .map_err(|source| failure_of(MusicProvider::Jellyfin, &source))?;

        if !offered {
            return Err(Error::QuickConnectOff);
        }

        let approving = asking
            .begun()
            .map_err(|source| failure_of(MusicProvider::Jellyfin, &source))?;
        let begun = JellyfinQuickConnect {
            code: approving.code.clone(),
        };

        self.downloads
            .quick_connect_began(attempt, asking, approving);
        Ok(begun)
    }

    pub fn finish_jellyfin_quick_connect(&self) -> Result<Option<JellyfinSession>> {
        self.require_online()?;
        self.downloads
            .quick_connected(&|| !self.services.online.client().is_reaching())
    }

    pub fn cancel_jellyfin_quick_connect(&self) {
        self.downloads.cancel_quick_connect();
    }
}

impl MobilePlayer {
    pub(crate) fn validate_download(&self, uri: String, duration_ms: Option<u64>) -> Result<()> {
        let info = resonate_codec::probe(&self.sources, &crate::documents::location(&uri)?)?;

        if let Some(expected) = duration_ms
            && let Some(frames) = info.duration
            && frames
                .to_duration(info.spec.rate)
                .abs_diff(Duration::from_millis(expected))
                > resonate_providers::LENGTHS_AGREE_WITHIN
        {
            return Err(Error::WrongSong);
        }
        Ok(())
    }
}

pub(crate) fn fresh_destination(descriptor: i32) -> Result<File> {
    if descriptor < 0 {
        return Err(Error::InvalidDescriptor);
    }
    Ok(unsafe { File::from_raw_fd(descriptor) })
}

#[cfg(test)]
mod tests {

    #[test]
    fn a_title_holding_what_a_shared_or_fat_folder_refuses_is_a_name_it_takes() {
        let song = SearchSong {
            title: "Why? Who: \"This\" <or> That*|".into(),
            artist: "AB/CD".into(),
            ..SearchSong::default()
        };

        assert_eq!(file_stem_of(&song), "AB_CD - Why_ Who_ _This_ _or_ That__");
    }
    use std::{
        io::{BufRead, BufReader},
        net::{TcpListener, TcpStream},
        path::PathBuf,
        time::{Instant, SystemTime, UNIX_EPOCH},
    };

    use resonate_core::{Meter, Metering};

    use super::*;

    const SLOW_WATER_ISRC: &str = "GBN9Y1100065";
    const SLOW_WATER_TRACK: &str = "154140652551016448";
    const SEARCH_HELD_FOR: Duration = Duration::from_secs(20);
    const CANCEL_HEARD_WITHIN: Duration = Duration::from_secs(2);

    struct Canned {
        status: u16,
        body: Vec<u8>,
        held_for: Duration,
    }

    fn served(answering: impl Fn(&str) -> Canned + Send + Sync + 'static) -> String {
        let listener = TcpListener::bind("127.0.0.1:0").expect("a local port");
        let url = format!("http://{}", listener.local_addr().expect("a bound address"));
        let answering = Arc::new(answering);

        thread::spawn(move || {
            for stream in listener.incoming() {
                let Ok(stream) = stream else {
                    return;
                };
                let answering = Arc::clone(&answering);

                thread::spawn(move || answer(stream, answering.as_ref()));
            }
        });
        url
    }

    fn answer(stream: TcpStream, answering: &dyn Fn(&str) -> Canned) {
        let mut reader = BufReader::new(stream);
        let mut request = String::new();

        if reader.read_line(&mut request).is_err() {
            return;
        }

        loop {
            let mut header = String::new();
            match reader.read_line(&mut header) {
                Ok(0) | Err(_) => return,
                Ok(_) if header == "\r\n" => break,
                Ok(_) => {}
            }
        }

        let target = request.split(' ').nth(1).unwrap_or_default();
        let canned = answering(target);

        thread::sleep(canned.held_for);

        let head = format!(
            "HTTP/1.1 {} Canned\r\nContent-Type: application/octet-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
            canned.status,
            canned.body.len()
        );
        let mut stream = reader.into_inner();

        let _ = stream.write_all(head.as_bytes());
        let _ = stream.write_all(&canned.body);
    }

    fn listing() -> Vec<u8> {
        format!(
            r#"{{"tracks":[{{"id":"{SLOW_WATER_TRACK}","trackId":"{SLOW_WATER_TRACK}","title":"Slow Water","artistNames":["Example Band"],"duration":1412451,"isrc":"{SLOW_WATER_ISRC}","playable":true}}]}}"#
        )
        .into_bytes()
    }

    fn monochrome_serving(audio: &'static [u8], search_held_for: Duration) -> String {
        served(move |target| {
            if target.starts_with("/search/tracks") {
                Canned {
                    status: 200,
                    body: listing(),
                    held_for: search_held_for,
                }
            } else {
                Canned {
                    status: 200,
                    body: audio.to_vec(),
                    held_for: Duration::ZERO,
                }
            }
        })
    }

    fn refusing(status: u16) -> String {
        served(move |_| Canned {
            status,
            body: Vec::new(),
            held_for: Duration::ZERO,
        })
    }

    fn account(provider: MusicProvider, server: &str) -> DownloadAccount {
        DownloadAccount {
            provider,
            server: server.to_owned(),
            user: "listener".to_owned(),
            password: "secret".to_owned(),
            client_id: String::new(),
            client_secret: String::new(),
            refresh_token: String::new(),
            token: String::new(),
            user_id: String::new(),
            device: String::new(),
        }
    }

    fn unreached_address() -> String {
        let listener = TcpListener::bind("127.0.0.1:0").expect("a local port");
        let url = format!("http://{}", listener.local_addr().expect("a bound address"));

        drop(listener);
        url
    }

    fn slow_water() -> SearchSong {
        SearchSong {
            recording: "8f2eb3e7-4ff2-4b14-8c0e-8b7c1e7c2b7d".to_owned(),
            title: "Slow Water".to_owned(),
            artist: "Example Band".to_owned(),
            duration_ms: Some(1_412_451),
            isrcs: vec![SLOW_WATER_ISRC.to_owned()],
            ..SearchSong::default()
        }
    }

    fn reaching() -> bool {
        true
    }

    fn destination(name: &str) -> (PathBuf, File) {
        let unique = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("a clock")
            .as_nanos();
        let path = std::env::temp_dir().join(format!("resonate-download-{name}-{unique}"));
        let file = File::options()
            .write(true)
            .create_new(true)
            .open(&path)
            .expect("a fresh destination");
        (path, file)
    }

    fn found(downloads: &Downloads, job: u64, accounts: Vec<DownloadAccount>) -> Searched {
        downloads.find(
            &downloads.job(job).expect("the job"),
            accounts,
            &BTreeSet::new(),
            &reaching,
        )
    }

    #[test]
    fn the_second_provider_answers_when_the_first_is_away_and_says_how_long_the_song_is() {
        const AUDIO: &[u8] = b"fLaC and the rest of a lossless song";

        let downloads = Downloads::default();
        let job = downloads.begin(slow_water());

        let searched = found(
            &downloads,
            job,
            vec![
                account(MusicProvider::Subsonic, &unreached_address()),
                account(
                    MusicProvider::Monochrome,
                    &monochrome_serving(AUDIO, Duration::ZERO),
                ),
            ],
        );
        let offer = searched.offer.expect("an offer");

        assert_eq!(offer.job, job);
        assert_eq!(offer.provider, MusicProvider::Monochrome);
        assert_eq!(offer.total, Some(AUDIO.len() as u64));
        assert_eq!(offer.extension, "flac");
        assert_eq!(searched.tried, Tried::Offered);
        assert_eq!(
            downloads.progress(job),
            Some(DownloadProgress {
                phase: DownloadPhase::Finding,
                received: 0,
                total: Some(AUDIO.len() as u64),
                provider: Some(MusicProvider::Monochrome),
            })
        );
    }

    #[test]
    fn the_order_chosen_says_which_provider_is_asked_first() {
        const AUDIO: &[u8] = b"fLaC and the rest of a lossless song";

        let accounts = || {
            vec![
                account(MusicProvider::Subsonic, &unreached_address()),
                account(
                    MusicProvider::Monochrome,
                    &monochrome_serving(AUDIO, Duration::ZERO),
                ),
                account(MusicProvider::AppleMusic, ""),
            ]
        };
        let schemes = |downloads: &Downloads| -> Vec<&'static str> {
            downloads
                .planned(accounts())
                .iter()
                .map(|planned| planned.reachable.scheme())
                .collect()
        };
        let downloads = Downloads::default();

        downloads.hosted_services_allowed(false);

        let built_in = schemes(&downloads);

        *downloads.order.lock() =
            provider_order_of(&["nobody".to_owned(), "monochrome".to_owned()]);

        let chosen = schemes(&downloads);
        let listed = downloads.ranked(accounts());
        let job = downloads.begin(slow_water());
        let offer = found(&downloads, job, accounts()).offer.expect("an offer");

        assert_eq!(built_in, ["subsonic", "monochrome"]);
        assert_eq!(chosen, ["monochrome", "subsonic"]);
        assert_eq!(
            listed
                .iter()
                .map(|service| (service.scheme.as_str(), service.set_up))
                .collect::<Vec<_>>(),
            [
                ("monochrome", true),
                ("resonate", false),
                ("subsonic", true),
                ("jellyfin", false),
                ("tidal", false),
                ("apple-music", false),
                ("hifi-api", false),
            ]
        );
        assert_eq!(offer.provider, MusicProvider::Monochrome);
    }

    #[test]
    fn a_provider_moved_lands_where_it_was_dropped_and_no_service_a_phone_lacks_is_named() {
        let moved = provider_order_moved(Vec::new(), "apple-music".to_owned(), 0);
        let last = provider_order_moved(moved.clone(), "apple-music".to_owned(), 99);
        let unknown = provider_order_moved(moved.clone(), "youtube-music".to_owned(), 0);

        assert_eq!(moved[0], "apple-music");
        assert_eq!(moved.len(), PLAYED_IN_PLACE.len());
        assert_eq!(last.last().map(String::as_str), Some("apple-music"));
        assert_eq!(unknown, moved);
    }

    #[test]
    fn a_cancel_during_a_find_is_heard_at_once() {
        let downloads = Arc::new(Downloads::default());
        let job = downloads.begin(slow_water());
        let server = monochrome_serving(b"fLaC", SEARCH_HELD_FOR);

        let finding = {
            let downloads = Arc::clone(&downloads);
            thread::spawn(move || {
                let began = Instant::now();
                let searched = found(
                    &downloads,
                    job,
                    vec![account(MusicProvider::Monochrome, &server)],
                );
                (searched, began.elapsed())
            })
        };

        thread::sleep(Duration::from_millis(300));
        downloads.cancel(job);

        let (searched, took) = finding.join().expect("the find ends");

        assert!(matches!(searched.offer, Err(Error::DownloadCancelled)));
        assert_eq!(searched.tried, Tried::Unheard);
        assert!(took < CANCEL_HEARD_WITHIN, "the cancel took {took:?}");
        assert_eq!(
            downloads.progress(job).map(|progress| progress.phase),
            Some(DownloadPhase::Cancelled)
        );
    }

    #[test]
    fn a_cancel_before_the_find_is_kept() {
        let downloads = Downloads::default();
        let job = downloads.begin(slow_water());

        downloads.cancel(job);

        let searched = found(
            &downloads,
            job,
            vec![account(MusicProvider::Monochrome, &unreached_address())],
        );

        assert!(matches!(searched.offer, Err(Error::DownloadCancelled)));
    }

    fn stalled_while_metered() -> (Downloads, Metering) {
        let metering = Metering::new();

        metering.report(Meter::Metered);

        let downloads = Downloads::default();

        downloads.stall_by(Gate::new(metering.clone(), true));
        (downloads, metering)
    }

    const WAITED_LONG_ENOUGH: Duration = Duration::from_millis(400);

    #[test]
    fn a_find_waits_while_the_connection_is_metered_and_goes_on_when_it_is_not() {
        let (downloads, metering) = stalled_while_metered();
        let downloads = Arc::new(downloads);
        let job = downloads.begin(slow_water());
        let server = monochrome_serving(b"fLaC", Duration::ZERO);

        let finding = {
            let downloads = Arc::clone(&downloads);
            thread::spawn(move || {
                found(
                    &downloads,
                    job,
                    vec![account(MusicProvider::Monochrome, &server)],
                )
            })
        };

        thread::sleep(WAITED_LONG_ENOUGH);

        assert!(downloads.are_waiting());
        assert!(!finding.is_finished());

        metering.report(Meter::Unmetered);

        let searched = finding.join().expect("the find ends");

        assert!(searched.offer.is_ok());
        assert!(!downloads.are_waiting());
    }

    #[test]
    fn a_download_stops_reading_while_the_connection_is_metered_and_finishes_when_it_is_not() {
        const AUDIO: &[u8] = b"fLaC waited for a connection that is not metered";

        let downloads = Arc::new(Downloads::default());
        let job = downloads.begin(slow_water());
        let server = monochrome_serving(AUDIO, Duration::ZERO);

        found(
            &downloads,
            job,
            vec![account(MusicProvider::Monochrome, &server)],
        )
        .offer
        .expect("an offer");

        let metering = Metering::new();

        metering.report(Meter::Metered);
        downloads.stall_by(Gate::new(metering.clone(), true));

        let (path, file) = destination("metered");

        let copying = {
            let downloads = Arc::clone(&downloads);
            thread::spawn(move || {
                downloads.download(&downloads.job(job).expect("the job"), file, &reaching)
            })
        };

        thread::sleep(WAITED_LONG_ENOUGH);

        assert!(downloads.are_waiting());
        assert!(!copying.is_finished());
        assert_eq!(
            downloads.progress(job).map(|progress| progress.received),
            Some(0)
        );

        metering.report(Meter::Unmetered);

        let copied = copying.join().expect("the copy ends");

        assert_eq!(copied.expect("the song downloads"), AUDIO.len() as u64);
        assert_eq!(std::fs::read(&path).expect("the written song"), AUDIO);
        assert!(!downloads.are_waiting());

        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn a_cancel_is_heard_by_a_download_waiting_for_the_connection() {
        let (downloads, _metering) = stalled_while_metered();
        let downloads = Arc::new(downloads);
        let job = downloads.begin(slow_water());

        let finding = {
            let downloads = Arc::clone(&downloads);
            thread::spawn(move || {
                let began = Instant::now();
                let searched = found(
                    &downloads,
                    job,
                    vec![account(MusicProvider::Monochrome, &unreached_address())],
                );
                (searched, began.elapsed())
            })
        };

        thread::sleep(WAITED_LONG_ENOUGH);
        downloads.cancel(job);

        let (searched, took) = finding.join().expect("the find ends");

        assert!(matches!(searched.offer, Err(Error::DownloadCancelled)));
        assert!(took < WAITED_LONG_ENOUGH + CANCEL_HEARD_WITHIN, "{took:?}");
        assert!(!downloads.are_waiting());
    }

    #[test]
    fn a_connection_that_cannot_be_told_holds_no_download() {
        let downloads = Downloads::default();

        downloads.stall_by(Gate::new(Metering::new(), true));

        let job = downloads.begin(slow_water());
        let server = monochrome_serving(b"fLaC", Duration::ZERO);

        let searched = found(
            &downloads,
            job,
            vec![account(MusicProvider::Monochrome, &server)],
        );

        assert!(searched.offer.is_ok());
        assert!(!downloads.are_waiting());
    }

    #[test]
    fn a_refusal_reaches_the_listener_as_the_provider_and_its_status() {
        let downloads = Downloads::default();
        let refused = downloads.begin(slow_water());
        let unreached = downloads.begin(slow_water());
        let unprovided = downloads.begin(slow_water());

        let refusal = found(
            &downloads,
            refused,
            vec![account(MusicProvider::Monochrome, &refusing(401))],
        )
        .offer
        .expect_err("a refusal");
        let away = found(
            &downloads,
            unreached,
            vec![account(MusicProvider::Monochrome, &unreached_address())],
        )
        .offer
        .expect_err("nobody there");
        let nobody = found(&downloads, unprovided, Vec::new())
            .offer
            .expect_err("no provider");

        assert!(matches!(
            refusal,
            Error::ProviderRefused {
                provider: MusicProvider::Monochrome,
                status: 401
            }
        ));
        assert_eq!(refusal.to_string(), "Monochrome refused the request (401)");
        assert!(matches!(
            away,
            Error::Unreachable {
                provider: MusicProvider::Monochrome
            }
        ));
        assert!(matches!(nobody, Error::NoProvider));
        assert_eq!(
            downloads.progress(refused).map(|progress| progress.phase),
            Some(DownloadPhase::Failed)
        );
    }

    #[test]
    fn a_hifi_api_account_with_a_key_is_asked_though_hosted_services_are_declined() {
        let downloads = Downloads::default();

        downloads.hosted_services_allowed(false);

        let keyed = DownloadAccount {
            password: "key".to_owned(),
            ..account(MusicProvider::HifiApi, "")
        };
        let monochrome = account(MusicProvider::Monochrome, "");

        let schemes: Vec<&str> = downloads
            .planned(vec![keyed, monochrome])
            .iter()
            .map(|planned| planned.reachable.scheme())
            .collect();

        assert_eq!(schemes, ["resonate"]);
    }

    #[test]
    fn a_service_whose_download_is_turned_off_is_not_asked_for_a_song() {
        let downloads = Downloads::default();
        let monochrome = || vec![account(MusicProvider::Monochrome, &unreached_address())];
        let stream_only = ServiceRoles {
            scheme: "monochrome".to_owned(),
            stream: true,
            download: false,
        };

        downloads.roles_are(vec![stream_only]);

        let job = downloads.begin(slow_water());
        let turned_off = found(&downloads, job, monochrome())
            .offer
            .expect_err("nothing asked");

        downloads.roles_are(Vec::new());

        let job = downloads.begin(slow_water());
        let turned_on = found(&downloads, job, monochrome())
            .offer
            .expect_err("nobody there");

        assert!(matches!(turned_off, Error::NoProvider));
        assert!(matches!(turned_on, Error::Unreachable { .. }));
    }

    #[test]
    fn declined_hosted_services_leave_a_hosted_account_unasked_and_a_named_server_asked() {
        let downloads = Downloads::default();

        downloads.hosted_services_allowed(false);

        let hosted = downloads.begin(slow_water());
        let named = downloads.begin(slow_water());

        let unasked = found(
            &downloads,
            hosted,
            vec![
                account(MusicProvider::Monochrome, ""),
                DownloadAccount {
                    password: String::new(),
                    ..account(MusicProvider::HifiApi, "  ")
                },
            ],
        )
        .offer
        .expect_err("nothing asked");
        let asked = found(
            &downloads,
            named,
            vec![account(MusicProvider::Monochrome, &unreached_address())],
        )
        .offer
        .expect_err("nobody there");

        assert!(matches!(unasked, Error::NoProvider));
        assert!(matches!(asked, Error::Unreachable { .. }));
    }

    #[test]
    fn every_provider_failure_is_a_sentence_naming_its_cause() {
        let tidal = SourceId::new("tidal").expect("a source");
        let op = resonate_providers::ProviderOp::Search;

        let cases = [
            (
                resonate_providers::Error::Refused {
                    provider: tidal.clone(),
                    op,
                    status: 401,
                },
                "TIDAL refused the request (401)",
            ),
            (
                resonate_providers::Error::Io {
                    provider: tidal.clone(),
                    op,
                    source: io::Error::from(io::ErrorKind::ConnectionRefused),
                },
                "TIDAL could not be reached",
            ),
            (
                resonate_providers::Error::Io {
                    provider: tidal.clone(),
                    op,
                    source: io::Error::from(io::ErrorKind::TimedOut),
                },
                "TIDAL did not answer in time",
            ),
            (
                resonate_providers::Error::Unwelcome {
                    provider: tidal.clone(),
                    op,
                    code: 11003,
                },
                "TIDAL did not accept the account (error 11003)",
            ),
            (
                resonate_providers::Error::TurnedAway {
                    provider: tidal.clone(),
                    op,
                    code: 70,
                },
                "No provider had this song",
            ),
            (
                resonate_providers::Error::Unreadable {
                    provider: tidal,
                    op,
                },
                "TIDAL answered with something that could not be read",
            ),
        ];

        for (refusal, told) in cases {
            assert_eq!(failure_of(MusicProvider::Tidal, &refusal).to_string(), told);
        }
    }

    fn briefly_holding(held_for: Duration) -> Downloads {
        Downloads {
            offer_held_for: OfferHeldFor(held_for),
            ..Downloads::default()
        }
    }

    fn phase_of(downloads: &Downloads, job: u64) -> DownloadPhase {
        downloads.progress(job).expect("the job").phase
    }

    #[test]
    fn an_offer_nobody_takes_is_let_go_and_its_job_fails() {
        const HELD_FOR: Duration = Duration::from_millis(100);
        const LET_GO_WITHIN: Duration = Duration::from_secs(5);

        let downloads = briefly_holding(HELD_FOR);
        let job = downloads.begin(slow_water());
        let server = monochrome_serving(b"fLaC", Duration::ZERO);

        found(
            &downloads,
            job,
            vec![account(MusicProvider::Monochrome, &server)],
        )
        .offer
        .expect("an offer");

        let waited = Instant::now();

        while phase_of(&downloads, job) != DownloadPhase::Failed {
            assert!(
                waited.elapsed() < LET_GO_WITHIN,
                "the offer was never let go"
            );

            thread::sleep(Duration::from_millis(10));
        }

        let (path, file) = destination("let-go");
        let refused = downloads.download(&downloads.job(job).expect("the job"), file, &reaching);

        assert!(matches!(refused, Err(Error::DownloadExpired)));
        assert!(
            downloads
                .job(job)
                .expect("the job")
                .standing
                .lock()
                .opened
                .is_none()
        );

        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn an_offer_taken_in_time_is_not_let_go_afterwards() {
        const AUDIO: &[u8] = b"fLaC taken at once";
        const HELD_FOR: Duration = Duration::from_millis(100);

        let downloads = briefly_holding(HELD_FOR);
        let job = downloads.begin(slow_water());
        let server = monochrome_serving(AUDIO, Duration::ZERO);

        found(
            &downloads,
            job,
            vec![account(MusicProvider::Monochrome, &server)],
        )
        .offer
        .expect("an offer");

        let (path, file) = destination("taken");
        let copied = downloads
            .download(&downloads.job(job).expect("the job"), file, &reaching)
            .expect("the song downloads");

        thread::sleep(HELD_FOR * 4);

        assert_eq!(copied, AUDIO.len() as u64);
        assert_eq!(phase_of(&downloads, job), DownloadPhase::Downloading);

        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn two_jobs_move_on_their_own() {
        const SHORT: &[u8] = b"fLaC short";
        const LONG: &[u8] = b"fLaC a much longer song than the other one";

        let downloads = Downloads::default();
        let short = downloads.begin(slow_water());
        let long = downloads.begin(slow_water());

        for (job, audio) in [(short, SHORT), (long, LONG)] {
            let server = monochrome_serving(audio, Duration::ZERO);

            found(
                &downloads,
                job,
                vec![account(MusicProvider::Monochrome, &server)],
            )
            .offer
            .expect("an offer");
        }

        let (path, file) = destination("short");
        let copied = downloads
            .download(&downloads.job(short).expect("the job"), file, &reaching)
            .expect("the short song downloads");

        assert_eq!(copied, SHORT.len() as u64);
        assert_eq!(std::fs::read(&path).expect("the written song"), SHORT);
        assert_eq!(
            downloads.progress(short),
            Some(DownloadProgress {
                phase: DownloadPhase::Downloading,
                received: SHORT.len() as u64,
                total: Some(SHORT.len() as u64),
                provider: Some(MusicProvider::Monochrome),
            })
        );
        assert_eq!(
            downloads.progress(long),
            Some(DownloadProgress {
                phase: DownloadPhase::Finding,
                received: 0,
                total: Some(LONG.len() as u64),
                provider: Some(MusicProvider::Monochrome),
            })
        );

        downloads.cancel(long);

        let (cancelled_path, cancelled) = destination("long");
        let refused =
            downloads.download(&downloads.job(long).expect("the job"), cancelled, &reaching);

        assert!(matches!(refused, Err(Error::DownloadExpired)));
        assert_eq!(
            downloads.progress(short).map(|progress| progress.phase),
            Some(DownloadPhase::Downloading)
        );
        assert_eq!(
            downloads.progress(long).map(|progress| progress.phase),
            Some(DownloadPhase::Cancelled)
        );

        let _ = std::fs::remove_file(path);
        let _ = std::fs::remove_file(cancelled_path);
    }

    fn unreached_tidal() -> resonate_tidal::TidalSignIn {
        let unreached = unreached_address();
        resonate_tidal::TidalSignIn::at(resonate_tidal::Endpoints {
            auth: unreached.clone(),
            device: unreached,
            ..resonate_tidal::Endpoints::tidal()
        })
    }

    fn waiting_for_a_code() -> Authorizing {
        Authorizing::new(
            "ABCDE".to_owned(),
            "https://link.tidal.com/ABCDE".to_owned(),
            Duration::from_secs(300),
            Duration::from_secs(30),
            "device".to_owned(),
        )
    }

    fn tidal_client() -> Client {
        Client {
            id: "client".to_owned(),
            secret: None,
        }
    }

    #[test]
    fn a_sign_in_cancelled_while_its_code_was_asked_for_is_never_waited_for() {
        let downloads = Downloads::default();
        let tidal = unreached_tidal();

        let attempt = downloads.sign_in_asked();

        downloads.cancel_sign_in();
        downloads.sign_in_began(attempt, tidal_client(), waiting_for_a_code());

        let answer = downloads.signed_in(&tidal, &|| false);

        assert!(matches!(answer, Err(Error::DownloadExpired)));
    }

    #[test]
    fn a_sign_in_cancelled_and_asked_again_waits_for_the_new_code_alone() {
        let downloads = Downloads::default();

        let cancelled = downloads.sign_in_asked();

        downloads.cancel_sign_in();

        let again = downloads.sign_in_asked();

        downloads.sign_in_began(again, tidal_client(), waiting_for_a_code());
        downloads.sign_in_began(cancelled, tidal_client(), waiting_for_a_code());

        let kept = downloads
            .authorizing
            .lock()
            .as_ref()
            .map(|signing| signing.attempt);

        assert_eq!(kept, Some(again));
    }

    #[test]
    fn a_cancel_ends_a_sign_in_waiting_for_its_code() {
        let downloads = Downloads::default();
        let tidal = unreached_tidal();

        let attempt = downloads.sign_in_asked();

        downloads.sign_in_began(attempt, tidal_client(), waiting_for_a_code());

        let began = Instant::now();
        let answer = thread::scope(|scope| {
            scope.spawn(|| {
                thread::sleep(Duration::from_millis(200));
                downloads.cancel_sign_in();
            });
            downloads.signed_in(&tidal, &|| false)
        });

        assert!(matches!(answer, Ok(None)));
        assert!(began.elapsed() < Duration::from_secs(5));
    }

    mod validating {
        use super::*;
        use crate::harness::{FOLDER, Harness, SECONDS_A_SONG};

        fn uri() -> String {
            format!("{FOLDER}a.wav")
        }

        #[test]
        fn a_delivery_of_the_length_the_song_names_is_the_song() {
            let harness = Harness::new();
            let length = u64::from(SECONDS_A_SONG) * 1_000;

            harness
                .player
                .validate_download(uri(), Some(length))
                .expect("a song of its own length");
        }

        #[test]
        fn a_delivery_within_the_slack_the_providers_allow_is_still_the_song() {
            let harness = Harness::new();
            let length = u64::from(SECONDS_A_SONG) * 1_000;
            let slack = resonate_providers::LENGTHS_AGREE_WITHIN.as_millis() as u64;

            harness
                .player
                .validate_download(uri(), Some(length + slack))
                .expect("a song a little long");
        }

        #[test]
        fn a_delivery_of_another_length_is_the_wrong_song() {
            let harness = Harness::new();

            let refused = harness.player.validate_download(uri(), Some(60_000));

            assert!(matches!(refused, Err(Error::WrongSong)), "{refused:?}");
        }

        #[test]
        fn a_song_naming_no_length_asks_none_of_the_delivery() {
            let harness = Harness::new();

            harness
                .player
                .validate_download(uri(), None)
                .expect("no length to disagree with");
        }

        #[test]
        fn a_document_that_will_not_open_is_not_validated() {
            let harness = Harness::new();

            let refused = harness
                .player
                .validate_download(format!("{FOLDER}missing.wav"), Some(2_000));

            assert!(refused.is_err());
        }
    }
}
