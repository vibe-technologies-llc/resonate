#[cfg(feature = "online")]
use std::{fs, sync::OnceLock, time::SystemTime};
use std::{
    path::{Path, PathBuf},
    sync::Arc,
};

#[cfg(feature = "online")]
use resonate_core::{SpotifyQuality, SuggestionAlgorithm, Switch};
#[cfg(feature = "online")]
use resonate_dlna::Dlna;
use resonate_inbox::Inbox;
#[cfg(feature = "online")]
use resonate_jellyfin::Jellyfin;
#[cfg(feature = "online")]
use resonate_library::{
    HostedServices, Hosting, JellyfinLogin, Key, Reachable, ServiceAccount, SoloistSetup,
    SpotifyLogin, SubsonicLogin, TidalLogin, YoutubeMusicLogin, reachable,
};
#[cfg(feature = "online")]
use resonate_monochrome::Monochrome;
use resonate_providers::Providers;
#[cfg(feature = "online")]
use resonate_providers::{Backends, PlaysInPlace, Roled, Roles, SongCatalog};
#[cfg(all(feature = "ui", feature = "online"))]
use resonate_spotify::soloist::Launch;
#[cfg(feature = "online")]
use resonate_spotify::{Connect, Endpoints, Spotify, soloist::Soloist};
#[cfg(feature = "online")]
use resonate_subsonic::{Server, Subsonic};
#[cfg(feature = "online")]
use resonate_tidal::{Account, HifiApi, Tidal};
#[cfg(feature = "online")]
use resonate_ytmusic::{Cookies, Tool, YtMusic};

use crate::{
    config::Config,
    error::{Error, Result},
};
#[cfg(feature = "online")]
use crate::{
    config::{self, SoloistFolders},
    error::ConfigKey,
    metered, online, signals, spotify,
};

#[cfg(any(feature = "mcp", test))]
pub fn registered(config: &Config, settings: Option<PathBuf>) -> Providers {
    registered_keeping(config, settings).0
}

pub fn registered_keeping(config: &Config, settings: Option<PathBuf>) -> (Providers, Keeping) {
    let made = Made::new(settings);
    let providers = registry(config.inbox.as_deref(), &Accounts::of(config), &made);
    (providers, made.keeping())
}

#[cfg(feature = "online")]
pub struct Keeping(Arc<Renewed>);

#[cfg(feature = "online")]
impl Keeping {
    pub fn unkept(&self) -> Option<Error> {
        self.0.unkept.lock().take()
    }
}

#[cfg(not(feature = "online"))]
pub struct Keeping;

#[cfg(not(feature = "online"))]
impl Keeping {
    pub const fn unkept(&self) -> Option<Error> {
        None
    }
}

#[cfg(all(feature = "ui", feature = "online"))]
pub fn sourced(settings: Option<PathBuf>) -> (resonate_ui::Registering, resonate_ui::Unkept) {
    sourced_over(made_once(settings))
}

#[cfg(all(feature = "ui", not(feature = "online")))]
pub fn sourced(settings: Option<PathBuf>) -> (resonate_ui::Registering, resonate_ui::Unkept) {
    sourced_over(Arc::new(Made::new(settings)))
}

#[cfg(all(feature = "online", not(test)))]
static MADE: OnceLock<Arc<Made>> = OnceLock::new();

#[cfg(all(feature = "online", not(test)))]
fn made_once(settings: Option<PathBuf>) -> Arc<Made> {
    Arc::clone(MADE.get_or_init(|| Arc::new(Made::new(settings))))
}

#[cfg(all(feature = "online", test))]
fn made_once(settings: Option<PathBuf>) -> Arc<Made> {
    thread_local! {
        static MADE: OnceLock<Arc<Made>> = const { OnceLock::new() };
    }
    MADE.with(|made| Arc::clone(made.get_or_init(|| Arc::new(Made::new(settings)))))
}

#[cfg(feature = "online")]
pub type InPlace = Vec<Arc<dyn PlaysInPlace>>;

#[cfg(feature = "online")]
pub fn in_place_named(config: &Config, settings: Option<PathBuf>) -> InPlace {
    in_place(
        &Accounts::of(config).browsing(),
        &made_once(settings),
        config.is_on(Switch::Online),
    )
}

#[cfg(all(feature = "ui", feature = "online"))]
pub fn in_place_named_for_the_window(config: &Config, settings: Option<PathBuf>) -> InPlace {
    in_place(
        &Accounts::of(config),
        &made_once(settings),
        config.is_on(Switch::Online),
    )
}

#[cfg(feature = "online")]
#[cfg_attr(not(any(feature = "ui", test)), expect(dead_code))]
pub fn spotify_connection(settings: Option<PathBuf>) -> Option<(Soloist, Arc<Connect>)> {
    made_once(settings).connection()
}

#[cfg(all(feature = "ui", feature = "online"))]
pub fn spotify_program(settings: Option<PathBuf>) -> Option<PathBuf> {
    made_once(settings)
        .connected
        .lock()
        .as_ref()
        .map(|held| held.launch.program.clone())
}

#[cfg(all(feature = "ui", feature = "online"))]
pub fn spotify_played(settings: Option<PathBuf>) -> Option<Arc<Spotify>> {
    made_once(settings)
        .spotify
        .held
        .lock()
        .as_ref()
        .map(|(_, held)| Arc::clone(held))
}

#[cfg(all(feature = "ui", feature = "online"))]
pub fn spotify_restarted(settings: Option<PathBuf>) -> bool {
    made_once(settings).restart_soloist()
}

#[cfg(all(feature = "ui", feature = "online"))]
pub fn spotify_let_go(settings: Option<PathBuf>) {
    made_once(settings).let_go_of_spotify();
}

#[cfg(feature = "online")]
pub fn youtube_music_named(config: &Config, settings: Option<PathBuf>) -> Option<Arc<YtMusic>> {
    let accounts = Accounts::of(config);
    let login = accounts.youtube_music()?;
    Some(made_once(settings).youtube_music(login))
}

#[cfg(all(feature = "ui", feature = "online"))]
pub fn in_place_given(online: &resonate_ui::Online, settings: Option<PathBuf>) -> InPlace {
    in_place(
        &Accounts::given(online),
        &made_once(settings),
        online.enabled,
    )
}

#[cfg(feature = "online")]
fn in_place(accounts: &Accounts, made: &Made, online: bool) -> InPlace {
    let media_servers = online.then(|| Arc::clone(&made.media_servers) as Arc<dyn PlaysInPlace>);
    let listed = accounts
        .0
        .iter()
        .filter_map(|reachable| {
            let roles = accounts.roles_of(reachable);
            roles
                .any()
                .then(|| made.roled(made.built(reachable).in_place(), roles))
        })
        .chain(media_servers)
        .collect::<InPlace>();

    made.roled.lock().retain(|held| {
        listed
            .iter()
            .any(|service| Arc::ptr_eq(service, &held.roled))
    });

    if !accounts.spotify_is_played() {
        made.let_go_of_spotify();
    }
    listed
}

#[cfg(feature = "online")]
#[derive(Clone)]
enum Built {
    Subsonic(Arc<Subsonic>),
    Jellyfin(Arc<Jellyfin>),
    Tidal(Arc<Tidal>),
    HifiApi(Arc<HifiApi>),
    Monochrome(Arc<Monochrome>),
    YtMusic(Arc<YtMusic>),
    Spotify(Arc<Spotify>),
}

#[cfg(feature = "online")]
impl Built {
    fn in_place(self) -> Arc<dyn PlaysInPlace> {
        match self {
            Self::Subsonic(service) => service,
            Self::Jellyfin(service) => service,
            Self::Tidal(service) => service,
            Self::HifiApi(service) => service,
            Self::Monochrome(service) => service,
            Self::YtMusic(service) => service,
            Self::Spotify(service) => service,
        }
    }

    fn provider(self) -> Option<Arc<dyn resonate_providers::Provider>> {
        match self {
            Self::Subsonic(service) => Some(service),
            Self::Tidal(service) => Some(service),
            Self::HifiApi(service) => Some(service),
            Self::Monochrome(service) => Some(service),
            Self::YtMusic(service) => Some(service),
            Self::Jellyfin(_) | Self::Spotify(_) => None,
        }
    }
}

#[cfg(feature = "online")]
fn the_tool_of(login: &YoutubeMusicLogin) -> (Option<PathBuf>, Cookies) {
    (
        login.program.as_deref().and_then(config::a_path),
        Cookies::read(&login.cookies),
    )
}

#[cfg(all(feature = "ui", feature = "online"))]
pub fn checks_youtube_music(settings: Option<PathBuf>) -> Option<resonate_ui::ChecksYoutubeMusic> {
    use resonate_ytmusic::Connection;

    let made = made_once(settings);
    Some(Arc::new(move |online: &resonate_ui::Online| {
        let accounts = Accounts::given(online);
        let login = accounts.youtube_music()?;
        Some(match made.youtube_music(login).check() {
            Connection::Premium => resonate_ui::YoutubeMusicConnection::Premium,

            Connection::SignedInWithoutPremium => {
                resonate_ui::YoutubeMusicConnection::SignedInWithoutPremium
            }

            Connection::NotSignedIn => resonate_ui::YoutubeMusicConnection::NotSignedIn,
            Connection::ToolMissing => resonate_ui::YoutubeMusicConnection::ToolMissing,
            Connection::CheckSongGone => resonate_ui::YoutubeMusicConnection::CheckSongGone,
            Connection::CouldNotCheck => resonate_ui::YoutubeMusicConnection::CouldNotCheck,
        })
    }))
}

#[cfg(all(feature = "ui", feature = "online"))]
pub fn reaches_services() -> Option<resonate_ui::ReachesServices> {
    Some(Arc::new(|online: &resonate_ui::Online| {
        Accounts::given(online)
            .0
            .iter()
            .map(|reachable| resonate_ui::ServiceRoles {
                scheme: reachable.scheme().to_owned(),
                title: reachable.title(),
                offered: reachable.offers(),
            })
            .collect()
    }))
}

#[cfg(all(feature = "ui", not(feature = "online")))]
pub const fn reaches_services() -> Option<resonate_ui::ReachesServices> {
    None
}

#[cfg(all(feature = "ui", feature = "online"))]
#[derive(Default)]
struct QuickConnects {
    waiting: parking_lot::Mutex<std::collections::HashMap<String, Waiting>>,
}

#[cfg(all(feature = "ui", feature = "online"))]
struct Waiting {
    asking: resonate_jellyfin::QuickConnect,
    approving: resonate_jellyfin::Approving,
    began: std::time::Instant,
}

#[cfg(all(feature = "ui", feature = "online"))]
impl resonate_ui::SignsInToJellyfin for QuickConnects {
    fn begun(&self, address: &str) -> resonate_ui::JellyfinBegun {
        use resonate_ui::JellyfinBegun;

        let asking = resonate_jellyfin::QuickConnect::at(address);

        match asking.offered() {
            Ok(true) => {}
            Ok(false) => return JellyfinBegun::Off,

            Err(error) => {
                tracing::warn!(%error, "the Jellyfin server could not be asked about Quick Connect");
                return JellyfinBegun::Failed;
            }
        }
        match asking.begun() {
            Ok(approving) => {
                let code = approving.code.clone();
                let mut waiting = self.waiting.lock();

                waiting.retain(|_, held| {
                    held.began.elapsed() < resonate_jellyfin::A_QUICK_CONNECT_LAPSES_AFTER
                });
                waiting.insert(
                    code.clone(),
                    Waiting {
                        asking,
                        approving,
                        began: std::time::Instant::now(),
                    },
                );
                JellyfinBegun::Code(code)
            }

            Err(error) => {
                tracing::warn!(%error, "the Jellyfin server gave no Quick Connect code");
                JellyfinBegun::Failed
            }
        }
    }

    fn approved(
        &self,
        code: &str,
        stopped: &std::sync::atomic::AtomicBool,
    ) -> resonate_ui::JellyfinSignIn {
        use std::sync::atomic::Ordering;

        use resonate_providers::Error as Refused;
        use resonate_ui::{JellyfinSession, JellyfinSignIn};

        let Some(Waiting {
            asking, approving, ..
        }) = self.waiting.lock().remove(code)
        else {
            return JellyfinSignIn::Failed;
        };
        match asking.approved(&approving, &|| stopped.load(Ordering::SeqCst)) {
            Ok(Some(signed)) => JellyfinSignIn::SignedIn(JellyfinSession {
                token: signed.session.token,
                user_id: signed.session.user,
                device: signed.session.device,
                name: signed.name,
            }),
            Ok(None) => JellyfinSignIn::Stopped,
            Err(Refused::AuthorizationLapsed { .. }) => JellyfinSignIn::Lapsed,
            Err(Refused::AuthorizationDenied { .. }) => JellyfinSignIn::Denied,

            Err(error) => {
                tracing::warn!(%error, "the Jellyfin Quick Connect did not end signed in");
                JellyfinSignIn::Failed
            }
        }
    }

    fn logged_out(&self, address: &str, session: &resonate_ui::JellyfinSession) {
        let leaving = Jellyfin::at(resonate_jellyfin::Server {
            url: address.to_owned(),
            user: session.name.clone(),
            password: String::new(),
            kept: Some(resonate_jellyfin::KeptSession {
                token: session.token.clone(),
                user: session.user_id.clone(),
                device: session.device.clone(),
            }),
        });

        if let Err(error) = leaving.log_out() {
            tracing::debug!(%error, "the Jellyfin server did not log the session out");
        }
    }
}

#[cfg(all(feature = "ui", feature = "online"))]
pub fn signs_in_to_jellyfin() -> Option<Arc<dyn resonate_ui::SignsInToJellyfin>> {
    Some(Arc::new(QuickConnects::default()))
}

#[cfg(all(feature = "ui", not(feature = "online")))]
pub fn signs_in_to_jellyfin() -> Option<Arc<dyn resonate_ui::SignsInToJellyfin>> {
    None
}

#[cfg(all(feature = "ui", feature = "online"))]
pub fn signs_in_to_youtube_music() -> Option<Arc<dyn resonate_ui::SignsInToYoutubeMusic>> {
    Some(Arc::new(crate::signing_in::FromTheWindow::here()))
}

#[cfg(all(feature = "ui", not(feature = "online")))]
pub fn signs_in_to_youtube_music() -> Option<Arc<dyn resonate_ui::SignsInToYoutubeMusic>> {
    None
}

#[cfg(all(feature = "ui", not(feature = "online")))]
pub fn checks_youtube_music(_settings: Option<PathBuf>) -> Option<resonate_ui::ChecksYoutubeMusic> {
    None
}

#[cfg(feature = "online")]
pub fn stop_the_tools() {
    resonate_ytmusic::stop_the_tools();
    resonate_spotify::soloist::stop_soloist();
    crate::signing_in::stop_signing_in();
}

#[cfg(not(feature = "online"))]
pub const fn stop_the_tools() {}

#[cfg(feature = "ui")]
fn sourced_over(made: Arc<Made>) -> (resonate_ui::Registering, resonate_ui::Unkept) {
    let keeping = made.keeping();
    let register: resonate_ui::Registering =
        Arc::new(move |supplying: &resonate_ui::Supplying<'_>| {
            let every = registry(supplying.inbox, &Accounts::given(supplying.online), &made);
            match (supplying.asking, supplying.inbox) {
                (resonate_ui::Asking::TheInboxAlone, Some(folder)) => {
                    every.only(resonate_providers::Provider::source(&Inbox::at(folder)))
                }

                (resonate_ui::Asking::TheInboxAlone, None) => Providers::none(),
                (resonate_ui::Asking::EveryProvider, _) => every,
            }
        });
    let unkept: resonate_ui::Unkept = Arc::new(move || keeping.unkept().is_some());
    (register, unkept)
}

#[cfg(feature = "online")]
#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct Accounts(Vec<Reachable>, Backends, SuggestionAlgorithm);

#[cfg(not(feature = "online"))]
#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct Accounts;

#[cfg(feature = "online")]
struct Typed<'a> {
    subsonic: [&'a str; 3],
    jellyfin: [&'a str; 6],
    tidal: [&'a str; 3],
    hifi_api: [&'a str; 2],
    monochrome: &'a str,
    youtube_music: Option<[&'a str; 2]>,
    spotify: SpotifyTyped<'a>,
    hosted_services: bool,
    backends: &'a Backends,
    suggestions: SuggestionAlgorithm,
}

#[cfg(feature = "online")]
struct SpotifyTyped<'a> {
    account: [&'a str; 2],
    soloist: Option<SoloistTyped<'a>>,
}

#[cfg(feature = "online")]
struct SoloistTyped<'a> {
    text: [&'a str; 3],
    quality: SpotifyQuality,
    normalise: bool,
}

#[cfg(feature = "online")]
impl Typed<'_> {
    fn accounts(self) -> Accounts {
        let owned = |text: &str| text.to_owned();
        let [server, user, password] = self.subsonic.map(owned);

        let subsonic = ServiceAccount::Subsonic {
            server,
            user,
            password,
        };
        let [server, user, password, token, user_id, device] = self.jellyfin.map(owned);

        let jellyfin = ServiceAccount::Jellyfin {
            server,
            user,
            password,
            token,
            user_id,
            device,
        };
        let [client_id, client_secret, refresh_token] = self.tidal.map(owned);

        let tidal = ServiceAccount::Tidal {
            client_id,
            client_secret,
            refresh_token,
        };
        let [server, key] = self.hifi_api.map(owned);

        let hifi_api = ServiceAccount::HifiApi { server, key };
        let monochrome = ServiceAccount::Monochrome {
            server: owned(self.monochrome),
        };
        let youtube_music =
            self.youtube_music
                .map(|[cookies, program]| ServiceAccount::YoutubeMusic {
                    cookies: owned(cookies),
                    program: owned(program),
                });

        let [client_id, refresh_token] = self.spotify.account.map(owned);
        let spotify = ServiceAccount::Spotify {
            client_id,
            refresh_token,
            soloist: self.spotify.soloist.and_then(|soloist| {
                let [key, program, device] = soloist.text;

                spotify::setup_of(key, program, device, soloist.quality, soloist.normalise)
            }),
        };

        Accounts(
            reachable(
                [subsonic, jellyfin, tidal, hifi_api, monochrome]
                    .into_iter()
                    .chain(youtube_music)
                    .chain([spotify]),
                HostedServices::allowed(self.hosted_services),
            ),
            self.backends.clone(),
            self.suggestions,
        )
    }
}

#[cfg(feature = "online")]
fn text(value: &Option<String>) -> &str {
    value.as_deref().unwrap_or_default()
}

#[cfg(feature = "online")]
impl Accounts {
    fn of(config: &Config) -> Self {
        if !config.is_on(Switch::Online) {
            return Self::default();
        }
        Typed {
            subsonic: [
                text(&config.subsonic),
                text(&config.subsonic_user),
                text(&config.subsonic_password),
            ],
            jellyfin: [
                text(&config.jellyfin),
                text(&config.jellyfin_user),
                text(&config.jellyfin_password),
                text(&config.jellyfin_token),
                text(&config.jellyfin_user_id),
                text(&config.jellyfin_device),
            ],
            tidal: [
                text(&config.tidal_client_id),
                text(&config.tidal_client_secret),
                text(&config.tidal_refresh_token),
            ],
            hifi_api: [text(&config.hifi_api), text(&config.hifi_secret)],
            monochrome: text(&config.monochrome),
            youtube_music: config
                .is_on(Switch::YoutubeMusic)
                .then(|| [text(&config.youtube_music_cookies), text(&config.yt_dlp)]),
            spotify: SpotifyTyped {
                account: [
                    text(&config.spotify_client_id),
                    text(&config.spotify_refresh_token),
                ],
                soloist: config.is_on(Switch::SpotifySoloist).then(|| SoloistTyped {
                    text: [
                        text(&config.spotify_soloist_key),
                        text(&config.spotify_soloist_path),
                        text(&config.spotify_device),
                    ],
                    quality: config.spotify_quality.unwrap_or_default(),
                    normalise: config.is_on(Switch::SpotifyNormalise),
                }),
            },
            hosted_services: config.is_on(Switch::HostedServices),
            backends: &config.backends,
            suggestions: config.suggestion_algorithm(),
        }
        .accounts()
    }

    #[cfg(feature = "ui")]
    fn given(online: &resonate_ui::Online) -> Self {
        if !online.enabled {
            return Self::default();
        }
        Typed {
            subsonic: [
                &online.subsonic,
                &online.subsonic_user,
                &online.subsonic_password,
            ],
            jellyfin: [
                &online.jellyfin,
                &online.jellyfin_user,
                &online.jellyfin_password,
                &online.jellyfin_token,
                &online.jellyfin_user_id,
                &online.jellyfin_device,
            ],
            tidal: [
                &online.tidal_client_id,
                &online.tidal_client_secret,
                &online.tidal_refresh_token,
            ],
            hifi_api: [&online.hifi_api, &online.hifi_secret],
            monochrome: &online.monochrome,
            youtube_music: online.youtube_music.then_some([
                online.youtube_music_cookies.as_str(),
                online.yt_dlp.as_str(),
            ]),
            spotify: SpotifyTyped {
                account: [&online.spotify_client_id, &online.spotify_refresh_token],
                soloist: online.spotify_soloist.then(|| SoloistTyped {
                    text: [
                        &online.spotify_soloist_key,
                        &online.spotify_soloist_path,
                        &online.spotify_device,
                    ],
                    quality: online.spotify_quality,
                    normalise: online.spotify_normalise,
                }),
            },
            hosted_services: online.hosted_services,
            backends: &online.backends,
            suggestions: online.suggestion_algorithm,
        }
        .accounts()
    }

    fn roles_of(&self, reachable: &Reachable) -> Roles {
        self.1.of(reachable.scheme(), reachable.offers())
    }

    fn youtube_music(&self) -> Option<&YoutubeMusicLogin> {
        self.0.iter().find_map(|reachable| match reachable {
            Reachable::YoutubeMusic(login) => Some(login),
            _ => None,
        })
    }

    fn browsing(mut self) -> Self {
        for reachable in &mut self.0 {
            if let Reachable::Spotify(login) = reachable {
                login.soloist = None;
            }
        }
        self
    }

    fn spotify_is_played(&self) -> bool {
        self.0.iter().any(|reachable| {
            matches!(reachable, Reachable::Spotify(_)) && self.roles_of(reachable).any()
        })
    }
}

#[cfg(not(feature = "online"))]
impl Accounts {
    const fn of(_config: &Config) -> Self {
        Self
    }

    #[cfg(feature = "ui")]
    const fn given(_online: &resonate_ui::Online) -> Self {
        Self
    }
}

#[cfg(feature = "online")]
struct Made {
    subsonic: Kept<SubsonicLogin, Subsonic>,
    jellyfin: Kept<JellyfinLogin, Jellyfin>,
    tidal: Kept<TidalLogin, Tidal>,
    resonate: Kept<Key, HifiApi>,
    hifi: Kept<Hosting, HifiApi>,
    monochrome: Kept<Hosting, Monochrome>,
    ytmusic: Kept<YoutubeMusicLogin, YtMusic>,
    signed_out: OnceLock<Arc<YtMusic>>,
    spotify: Kept<SpotifyLogin, Spotify>,
    connected: parking_lot::Mutex<Option<Connected>>,
    soloist_in: Option<SoloistFolders>,
    media_servers: Arc<Dlna>,
    roled: parking_lot::Mutex<Vec<Roling>>,
    renewed: Arc<Renewed>,
}

#[cfg(feature = "online")]
struct Connected {
    soloist: Soloist,
    connect: Arc<Connect>,
    #[cfg(feature = "ui")]
    launch: Launch,
}

#[cfg(feature = "online")]
fn stopped_apart(held: Connected) {
    let spawned = std::thread::Builder::new()
        .name("resonate-soloist-stop".to_owned())
        .spawn(move || held.soloist.stopped());

    if let Err(error) = spawned {
        tracing::warn!(%error, "Soloist could not be stopped apart");
    }
}

#[cfg(feature = "online")]
struct Roling {
    inner: Arc<dyn PlaysInPlace>,
    roled: Arc<dyn PlaysInPlace>,
    roles: Roles,
}

#[cfg(not(feature = "online"))]
struct Made;

#[cfg(not(feature = "online"))]
impl Made {
    fn new(_settings: Option<PathBuf>) -> Self {
        Self
    }

    const fn keeping(&self) -> Keeping {
        Keeping
    }
}

#[cfg(feature = "online")]
impl Made {
    fn new(settings: Option<PathBuf>) -> Self {
        Self {
            subsonic: Kept::default(),
            jellyfin: Kept::default(),
            tidal: Kept::default(),
            resonate: Kept::default(),
            hifi: Kept::default(),
            monochrome: Kept::default(),
            ytmusic: Kept::default(),
            signed_out: OnceLock::new(),
            spotify: Kept::default(),
            connected: parking_lot::Mutex::new(None),
            soloist_in: config::soloist_folders().ok(),
            media_servers: Arc::new(Dlna::on_the_network()),
            roled: parking_lot::Mutex::new(Vec::new()),
            renewed: Arc::new(Renewed {
                settings,
                rotated: parking_lot::Mutex::new(None),
                unkept: parking_lot::Mutex::new(None),
                read_at: parking_lot::Mutex::new(None),
            }),
        }
    }

    fn keeping(&self) -> Keeping {
        Keeping(Arc::clone(&self.renewed))
    }

    fn roled(&self, service: Arc<dyn PlaysInPlace>, roles: Roles) -> Arc<dyn PlaysInPlace> {
        let mut held = self.roled.lock();
        let standing = held
            .iter()
            .find(|held| Arc::ptr_eq(&held.inner, &service) && held.roles == roles)
            .map(|held| Arc::clone(&held.roled));

        standing.unwrap_or_else(|| {
            let roled: Arc<dyn PlaysInPlace> = Arc::new(Roled::new(Arc::clone(&service), roles));

            held.push(Roling {
                inner: service,
                roled: Arc::clone(&roled),
                roles,
            });
            roled
        })
    }

    fn signed_in(&self, login: &TidalLogin) -> Tidal {
        let account = Account {
            client_id: login.client_id.clone(),
            client_secret: login.client_secret.clone(),
            refresh_token: login.refresh_token.clone(),
        };
        let renewed = Arc::clone(&self.renewed);
        let followed = Arc::clone(&self.renewed);
        let given = account.refresh_token.clone();
        Tidal::signed_in(self.renewed.standing_for(&account))
            .following(move || followed.heard_elsewhere())
            .telling(move |token| renewed.note(given.clone(), token))
    }

    fn youtube_music(&self, login: &YoutubeMusicLogin) -> Arc<YtMusic> {
        self.ytmusic.made_for(login, |login| {
            let (program, cookies) = the_tool_of(login);
            YtMusic::new(Tool::new(program, cookies))
        })
    }

    fn signed_out_youtube_music(&self) -> SongCatalog {
        let service = self
            .signed_out
            .get_or_init(|| Arc::new(YtMusic::new(Tool::new(None, Cookies::None))));
        SongCatalog::new(
            service.scheme().as_str().to_owned(),
            Arc::clone(service) as Arc<dyn PlaysInPlace>,
        )
    }

    fn spotify(&self, login: &SpotifyLogin) -> Arc<Spotify> {
        self.spotify.made_for(login, |login| {
            let bearer =
                online::spotify_bearer_named(&login.client_id, self.renewed.settings.as_deref());
            let connect = self.connected(login.soloist.as_ref(), &bearer);

            Spotify::new(bearer, connect).gated(metered::lookups())
        })
    }

    fn connected(
        &self,
        setup: Option<&SoloistSetup>,
        bearer: &Arc<dyn resonate_providers::Bearer>,
    ) -> Option<Arc<Connect>> {
        let mut connected = self.connected.lock();
        let launch = setup
            .zip(self.soloist_in.as_ref())
            .and_then(|(setup, folders)| spotify::launch_of(setup, folders, None));

        let Some(launch) = launch else {
            if let Some(held) = connected.take() {
                stopped_apart(held);
            }
            return None;
        };

        let soloist = match connected.take() {
            Some(held) => {
                held.soloist.relaunched(launch.clone());
                held.soloist
            }
            None => match Soloist::started(launch.clone()) {
                Ok(started) => started,
                Err(error) => {
                    tracing::warn!(%error, "Soloist could not be started");
                    return None;
                }
            },
        };
        let connect = Connect::new(soloist.clone(), Arc::clone(bearer), Endpoints::spotify());

        *connected = Some(Connected {
            soloist,
            connect: Arc::clone(&connect),
            #[cfg(feature = "ui")]
            launch,
        });
        Some(connect)
    }

    fn connection(&self) -> Option<(Soloist, Arc<Connect>)> {
        self.connected
            .lock()
            .as_ref()
            .map(|held| (held.soloist.clone(), Arc::clone(&held.connect)))
    }

    #[cfg(feature = "ui")]
    fn restart_soloist(&self) -> bool {
        let restarted = self.connected.lock().as_ref().is_some_and(|held| {
            held.soloist.relaunched(held.launch.clone());
            true
        });

        if !restarted {
            *self.spotify.held.lock() = None;
        }
        restarted
    }

    fn let_go_of_spotify(&self) {
        let held = self.connected.lock().take();

        if let Some(held) = held {
            stopped_apart(held);
        }
        *self.spotify.held.lock() = None;
    }

    fn built(&self, reachable: &Reachable) -> Built {
        match reachable {
            Reachable::Subsonic(login) => Built::Subsonic(self.subsonic.made_for(login, |login| {
                Subsonic::at(Server {
                    url: login.url.clone(),
                    user: login.user.clone(),
                    password: login.password.clone(),
                })
            })),
            Reachable::Jellyfin(login) => Built::Jellyfin(self.jellyfin.made_for(login, |login| {
                let minting = Arc::clone(&self.renewed);

                Jellyfin::at(resonate_jellyfin::Server {
                    url: login.url.clone(),
                    user: login.user.clone(),
                    password: login.password.clone(),
                    kept: login
                        .session
                        .as_ref()
                        .map(|session| resonate_jellyfin::KeptSession {
                            token: session.token.clone(),
                            user: session.user.clone(),
                            device: session.device.clone(),
                        }),
                })
                .keeping_device(login.install_device.as_deref(), |device| {
                    minting.keep_device(device);
                })
            })),

            Reachable::Tidal(login) => {
                Built::Tidal(self.tidal.made_for(login, |login| self.signed_in(login)))
            }

            Reachable::Resonate(key) => Built::HifiApi(self.resonate.made_for(key, |key| {
                HifiApi::at(resonate_tidal::OWN_SERVER)
                    .with_secret(key.as_str())
                    .known_as_resonate()
            })),

            Reachable::HifiApi(hosting) => {
                Built::HifiApi(self.hifi.made_for(hosting, |hosting| match hosting {
                    Hosting::Hosted => HifiApi::hosted(),
                    Hosting::Custom(server) => HifiApi::at(server),
                }))
            }

            Reachable::Monochrome(hosting) => {
                Built::Monochrome(self.monochrome.made_for(hosting, |hosting| match hosting {
                    Hosting::Hosted => Monochrome::hosted(),
                    Hosting::Custom(server) => Monochrome::at(server),
                }))
            }

            Reachable::YoutubeMusic(login) => Built::YtMusic(self.youtube_music(login)),
            Reachable::Spotify(login) => Built::Spotify(self.spotify(login)),
        }
    }
}

#[cfg(feature = "online")]
struct Renewed {
    settings: Option<PathBuf>,
    rotated: parking_lot::Mutex<Option<Rotation>>,
    unkept: parking_lot::Mutex<Option<Error>>,
    read_at: parking_lot::Mutex<Option<SystemTime>>,
}

#[cfg(feature = "online")]
#[derive(Clone, Debug, PartialEq, Eq)]
struct Rotation {
    given: String,
    standing: String,
}

#[cfg(feature = "online")]
impl Renewed {
    fn heard_elsewhere(&self) -> Option<String> {
        let settings = self.settings.as_ref()?;
        let moved = fs::metadata(settings).and_then(|file| file.modified()).ok();
        let mut read_at = self.read_at.lock();

        if moved == *read_at {
            return None;
        }
        match config::tidal_refresh_token_in(settings) {
            Ok(token) => {
                *read_at = moved;
                token
            }

            Err(error) => {
                tracing::warn!(%error, "the TIDAL refresh token could not be read again");
                None
            }
        }
    }

    fn standing_for(&self, account: &Account) -> Account {
        let rotated = self.rotated.lock();
        match rotated.as_ref() {
            Some(rotation) if rotation.given == account.refresh_token => Account {
                refresh_token: rotation.standing.clone(),
                ..account.clone()
            },
            Some(_) | None => account.clone(),
        }
    }

    fn keep_device(&self, device: &str) {
        let Some(settings) = &self.settings else {
            return;
        };

        if let Err(error) = config::store(settings, ConfigKey::JellyfinDevice, device.to_owned()) {
            tracing::warn!(%error, "the device this install signs in to Jellyfin as could not be kept");
        }
    }

    fn note(&self, given: String, token: resonate_providers::RefreshToken) {
        let standing = token.into_string();

        *self.rotated.lock() = Some(Rotation {
            given,
            standing: standing.clone(),
        });

        let failure = match &self.settings {
            None => Some(Error::TidalTokenHasNoSettings),
            Some(settings) => config::store(settings, ConfigKey::TidalRefreshToken, standing)
                .err()
                .map(|source| Error::TidalTokenNotKept {
                    path: settings.clone(),
                    source: Box::new(source),
                }),
        };

        if let Some(failure) = &failure {
            tracing::error!(%failure, "the refresh token TIDAL rotated could not be kept");
        }

        *self.unkept.lock() = failure;
    }
}

#[cfg(feature = "online")]
struct Kept<Settings, Made> {
    held: parking_lot::Mutex<Option<(Settings, Arc<Made>)>>,
}

#[cfg(feature = "online")]
impl<Settings, Made> Default for Kept<Settings, Made> {
    fn default() -> Self {
        Self {
            held: parking_lot::Mutex::new(None),
        }
    }
}

#[cfg(feature = "online")]
impl<Settings: Clone + PartialEq, Made> Kept<Settings, Made> {
    fn made_for(&self, settings: &Settings, make: impl FnOnce(&Settings) -> Made) -> Arc<Made> {
        let mut held = self.held.lock();

        if let Some((standing, made)) = held.as_ref()
            && standing == settings
        {
            return Arc::clone(made);
        }

        let made = Arc::new(make(settings));

        *held = Some((settings.clone(), Arc::clone(&made)));
        made
    }
}

#[cfg(feature = "online")]
fn registry(inbox: Option<&Path>, accounts: &Accounts, made: &Made) -> Providers {
    let registered = with_inbox(inbox);
    let beginning = match accounts.2 {
        SuggestionAlgorithm::YoutubeMusic => {
            registered.with_recommender(made.signed_out_youtube_music())
        }

        SuggestionAlgorithm::Resonate | SuggestionAlgorithm::Tidal => registered,
    };
    accounts.0.iter().fold(beginning, |providers, reachable| {
        let roles = accounts.roles_of(reachable);

        let namespace = reachable.song_catalog_namespace();
        let downloads = roles.download && reachable.fetches_for_wants();

        if !roles.any() || (namespace.is_none() && !downloads) {
            return providers;
        }

        let built = made.built(reachable);
        let providers = match namespace {
            Some(namespace) => {
                let given = Roles {
                    stream: roles.stream,
                    download: roles.download || !reachable.offers().download,
                };
                let catalog = SongCatalog::new(namespace, built.clone().in_place());
                providers.with_song_catalog(catalog.given(given))
            }

            None => providers,
        };

        if downloads && let Some(provider) = built.provider() {
            return providers.and(provider);
        }
        providers
    })
}

#[cfg(not(feature = "online"))]
fn registry(inbox: Option<&Path>, _accounts: &Accounts, _made: &Made) -> Providers {
    with_inbox(inbox)
}

#[cfg(all(feature = "online", feature = "ui"))]
pub fn signs_in() -> Option<Arc<dyn resonate_providers::SignsIn>> {
    Some(Arc::new(resonate_tidal::TidalSignIn::default()))
}

#[cfg(all(not(feature = "online"), feature = "ui"))]
pub fn signs_in() -> Option<Arc<dyn resonate_providers::SignsIn>> {
    None
}

#[cfg(feature = "online")]
pub fn sign_in_to_tidal(config: &Config, settings: &Path) -> Result<()> {
    use std::sync::atomic::{AtomicBool, Ordering};

    use resonate_providers::{Client, SignsIn as _};

    if !config.is_on(Switch::Online) {
        return Err(Error::OnlineOff);
    }

    let kept = |held: &Option<String>| {
        held.as_deref()
            .map(str::trim)
            .filter(|held| !held.is_empty())
            .map(str::to_owned)
    };
    let client = Client {
        id: kept(&config.tidal_client_id).ok_or(Error::NoTidalClient)?,
        secret: kept(&config.tidal_client_secret),
    };

    let signs_in = resonate_tidal::TidalSignIn::default();
    let authorizing = signs_in.authorizing(&client)?;

    said!(
        "{}",
        crate::words::providers::OpenToSignIn {
            address: authorizing.verify_at.to_string(),
            code: authorizing.user_code.to_string()
        }
        .said()
    );

    let cancelled = Arc::new(AtomicBool::new(false));
    let stopping = Arc::clone(&cancelled);
    let _interrupting = signals::cancel_when_told(move || stopping.store(true, Ordering::Relaxed));
    let token =
        signs_in.authorized(&client, &authorizing, &|| cancelled.load(Ordering::Relaxed))?;

    let Some(token) = token else {
        return Err(Error::SignInCancelled);
    };

    config::store(settings, ConfigKey::TidalRefreshToken, token.into_string())?;
    said!(
        "{}",
        crate::words::providers::signed_in(settings.display().to_string())
    );
    Ok(())
}

#[cfg(not(feature = "online"))]
pub fn sign_in_to_tidal(_: &Config, _: &Path) -> Result<()> {
    Err(Error::NoSignIn)
}

fn with_inbox(inbox: Option<&Path>) -> Providers {
    let mut providers = Providers::none();

    if let Some(folder) = inbox {
        providers = providers.and(Arc::new(Inbox::at(folder)));
    }
    providers
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    #[cfg(feature = "online")]
    use resonate_core::SourceId;
    use resonate_core::{Switch, Switches};

    use super::*;

    fn named(config: &Config) -> Vec<String> {
        registered(config, None)
            .names()
            .iter()
            .map(|name| name.as_str().to_owned())
            .collect()
    }

    #[cfg(feature = "online")]
    #[test]
    fn a_tidal_sign_in_with_online_off_or_no_client_is_refused_before_anything_is_asked() {
        let nowhere = PathBuf::from("/nowhere/resonate/config.toml");

        let offline = Config {
            switches: Switches::UNSAID.with(Switch::Online, false),
            tidal_client_id: Some("client".to_owned()),
            ..Config::default()
        };

        assert!(matches!(
            sign_in_to_tidal(&offline, &nowhere),
            Err(Error::OnlineOff)
        ));

        for blank in [None, Some("  ".to_owned())] {
            let unregistered = Config {
                tidal_client_id: blank,
                ..Config::default()
            };

            assert!(matches!(
                sign_in_to_tidal(&unregistered, &nowhere),
                Err(Error::NoTidalClient)
            ));
        }
    }

    #[test]
    fn an_inbox_is_registered_even_when_online_services_are_off() {
        let offline = Config {
            switches: Switches::UNSAID.with(Switch::Online, false),
            ..Config::default()
        };

        assert!(!registered(&offline, None).has_a_source());

        let config = Config {
            inbox: Some(PathBuf::from("/music/inbox")),
            ..offline
        };
        let providers = registered(&config, None);

        assert!(providers.has_a_source());
        assert!(named(&config).contains(&"inbox".to_owned()));
    }

    #[cfg(feature = "online")]
    #[test]
    fn a_subsonic_server_is_registered_only_with_its_account_and_while_online() {
        let halfway = Config {
            subsonic: Some("http://music.local:4533".to_owned()),
            subsonic_user: Some("listener".to_owned()),
            ..Config::default()
        };

        assert!(!named(&halfway).contains(&"subsonic".to_owned()));

        let blank = Config {
            subsonic_password: Some("  ".to_owned()),
            ..halfway.clone()
        };

        assert!(!named(&blank).contains(&"subsonic".to_owned()));

        let whole = Config {
            subsonic_password: Some("sesame".to_owned()),
            ..halfway
        };

        assert!(named(&whole).contains(&"subsonic".to_owned()));

        let offline = Config {
            switches: whole.switches.with(Switch::Online, false),
            ..whole
        };

        assert!(!named(&offline).contains(&"subsonic".to_owned()));
    }

    #[cfg(feature = "online")]
    #[test]
    fn a_jellyfin_server_is_played_in_place_only_with_its_account_and_while_online_and_is_no_provider()
     {
        let schemes = |config: &Config| -> Vec<String> {
            in_place(
                &Accounts::of(config),
                &Made::new(None),
                config.is_on(Switch::Online),
            )
            .iter()
            .map(|served| served.scheme().as_str().to_owned())
            .collect()
        };
        let halfway = Config {
            jellyfin: Some("http://music.local:8096".to_owned()),
            jellyfin_user: Some("listener".to_owned()),
            ..Config::default()
        };

        assert!(!schemes(&halfway).contains(&"jellyfin".to_owned()));

        let whole = Config {
            jellyfin_password: Some("sesame".to_owned()),
            ..halfway
        };

        assert!(schemes(&whole).contains(&"jellyfin".to_owned()));
        assert!(!named(&whole).contains(&"jellyfin".to_owned()));

        let offline = Config {
            switches: whole.switches.with(Switch::Online, false),
            ..whole
        };

        assert!(!schemes(&offline).contains(&"jellyfin".to_owned()));
    }

    #[cfg(all(feature = "online", unix))]
    fn soloist_folders_in(folder: &Path) -> (SoloistFolders, PathBuf) {
        use std::os::unix::fs::PermissionsExt as _;

        let folders = SoloistFolders {
            bin: folder.join("bin"),
            data: folder.join("data"),
            cache: folder.join("cache"),
        };
        let program = folder.join("soloist");

        std::fs::create_dir_all(folder).expect("a scratch folder");
        std::fs::write(&program, "#!/bin/sh\nexec sleep 60\n").expect("a program");
        std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o755))
            .expect("a program that runs");
        (folders, program)
    }

    #[cfg(feature = "online")]
    fn of_spotify(served: InPlace) -> InPlace {
        served
            .into_iter()
            .filter(|service| service.scheme().as_str() == "spotify")
            .collect()
    }

    #[cfg(feature = "online")]
    fn spotify_with(soloist: Option<&Path>) -> Config {
        Config {
            spotify_client_id: Some("registered".to_owned()),
            spotify_refresh_token: Some("token".to_owned()),
            switches: Switches::UNSAID.with(Switch::SpotifySoloist, soloist.is_some()),
            spotify_soloist_key: Some("key".to_owned()),
            spotify_soloist_path: soloist.map(|path| path.display().to_string()),
            ..Config::default()
        }
    }

    #[cfg(feature = "online")]
    #[test]
    fn a_spotify_account_is_registered_in_place_but_never_as_a_provider_and_plays_nothing_away_without_soloist()
     {
        let config = spotify_with(None);

        assert!(schemes_in_place(&config).contains(&"spotify".to_owned()));
        assert!(!named(&config).contains(&"spotify".to_owned()));

        let served = of_spotify(in_place(&Accounts::of(&config), &Made::new(None), true));

        assert!(!served[0].plays_away());
        assert!(spotify_connection(None).is_none());
    }

    #[cfg(feature = "online")]
    #[test]
    fn a_spotify_account_needs_its_client_and_its_token_and_while_online() {
        let halfway = Config {
            spotify_client_id: Some("registered".to_owned()),
            ..Config::default()
        };
        let offline = Config {
            switches: Switches::UNSAID.with(Switch::Online, false),
            ..spotify_with(None)
        };

        assert!(!schemes_in_place(&halfway).contains(&"spotify".to_owned()));
        assert!(!schemes_in_place(&offline).contains(&"spotify".to_owned()));
    }

    #[cfg(all(feature = "online", unix))]
    #[test]
    fn a_changed_quality_relaunches_the_same_soloist_once_with_the_new_launch() {
        use std::{
            os::unix::fs::PermissionsExt as _,
            time::{Duration, Instant},
        };

        let folder =
            std::env::temp_dir().join(format!("resonate-soloist-relaunch-{}", std::process::id()));
        let (folders, program) = soloist_folders_in(&folder);
        let starts = folder.join("starts");

        std::fs::write(
            &program,
            format!(
                "#!/bin/sh\necho started >> '{}'\nexec sleep 60\n",
                starts.display()
            ),
        )
        .expect("a program");
        std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o755))
            .expect("a program that runs");

        let prefs = folders.data.join("settings").join("prefs");
        let started = || {
            std::fs::read_to_string(&starts)
                .map(|text| text.lines().count())
                .unwrap_or(0)
        };
        let waiting_for = |holds: &dyn Fn() -> bool| {
            let deadline = Instant::now() + Duration::from_secs(10);

            while !holds() {
                assert!(Instant::now() < deadline, "Soloist never settled");
                std::thread::sleep(Duration::from_millis(20));
            }
        };
        let made = Made {
            soloist_in: Some(folders),
            ..Made::new(None)
        };
        let serving = |config: &Config| of_spotify(in_place(&Accounts::of(config), &made, true));

        let before = spotify_with(Some(&program));

        serving(&before);
        waiting_for(&|| started() == 1);

        let lossless = Config {
            spotify_quality: Some(SpotifyQuality::Lossless),
            ..before
        };

        serving(&lossless);
        waiting_for(&|| {
            started() == 2
                && std::fs::read_to_string(&prefs)
                    .is_ok_and(|text| text.contains("audio.play_bitrate_enumeration=5"))
        });
        std::thread::sleep(Duration::from_millis(600));

        assert_eq!(started(), 2);

        serving(&lossless);
        std::thread::sleep(Duration::from_millis(300));

        assert_eq!(started(), 2);

        made.let_go_of_spotify();
        let _ = std::fs::remove_dir_all(&folder);
    }

    #[cfg(all(feature = "online", feature = "ui", unix))]
    #[test]
    fn a_soloist_fetched_after_spotify_was_built_without_it_is_started_by_the_restart() {
        let folder =
            std::env::temp_dir().join(format!("resonate-soloist-late-{}", std::process::id()));
        let (folders, program) = soloist_folders_in(&folder);
        let later = folder.join("later");
        let made = Made {
            soloist_in: Some(folders),
            ..Made::new(None)
        };
        let config = spotify_with(Some(&later));

        of_spotify(in_place(&Accounts::of(&config), &made, true));
        assert!(made.connection().is_none());

        std::fs::copy(&program, &later).expect("a fetched program");

        assert!(!made.restart_soloist());

        let served = of_spotify(in_place(&Accounts::of(&config), &made, true));

        assert!(served[0].plays_away());
        assert!(made.connection().is_some());

        made.let_go_of_spotify();
        let _ = std::fs::remove_dir_all(&folder);
    }

    #[cfg(all(feature = "online", unix))]
    #[test]
    fn letting_go_of_spotify_never_waits_for_a_soloist_that_ignores_being_asked_to_end() {
        use std::os::unix::fs::PermissionsExt as _;

        let folder =
            std::env::temp_dir().join(format!("resonate-soloist-stuck-{}", std::process::id()));
        let (folders, program) = soloist_folders_in(&folder);

        std::fs::write(&program, "#!/bin/sh\ntrap '' TERM\nsleep 8\n").expect("a program");
        std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o755))
            .expect("a program that runs");

        let made = Made {
            soloist_in: Some(folders),
            ..Made::new(None)
        };
        let config = spotify_with(Some(&program));

        of_spotify(in_place(&Accounts::of(&config), &made, true));
        assert!(made.connection().is_some());
        std::thread::sleep(std::time::Duration::from_millis(300));

        let began = std::time::Instant::now();

        made.let_go_of_spotify();

        assert!(began.elapsed() < std::time::Duration::from_millis(1500));
        assert!(made.connection().is_none());

        let _ = std::fs::remove_dir_all(&folder);
    }

    #[cfg(all(feature = "online", unix))]
    #[test]
    fn a_spotify_account_is_served_in_place_and_plays_away_only_where_soloist_is_set_up() {
        let folder =
            std::env::temp_dir().join(format!("resonate-soloist-set-{}", std::process::id()));
        let (folders, program) = soloist_folders_in(&folder);
        let made = Made {
            soloist_in: Some(folders),
            ..Made::new(None)
        };
        let serving = |config: &Config| of_spotify(in_place(&Accounts::of(config), &made, true));

        let set_up = spotify_with(Some(&program));
        let served = serving(&set_up);

        assert_eq!(served.len(), 1);
        assert!(served[0].plays_away());
        assert!(made.connection().is_some());

        let browsed_only = of_spotify(in_place(&Accounts::of(&set_up).browsing(), &made, true));

        assert!(!browsed_only[0].plays_away());
        assert!(!browsed_only[0].plays_songs());
        assert!(!served[0].plays_songs());
        assert!(made.connection().is_none());

        let again = serving(&set_up);

        assert!(again[0].plays_away());
        assert!(made.connection().is_some());

        let no_key = Config {
            spotify_soloist_key: None,
            ..set_up.clone()
        };

        assert!(!serving(&no_key)[0].plays_away());
        assert!(made.connection().is_none());

        let missing = spotify_with(Some(&folder.join("absent")));

        assert!(!serving(&missing)[0].plays_away());

        let mut stream_off = Backends::default();
        stream_off.choose("spotify", Roles::NONE);

        serving(&set_up);
        assert!(made.connection().is_some());
        assert!(
            of_spotify(in_place(
                &Accounts::of(&Config {
                    backends: stream_off,
                    ..set_up
                }),
                &made,
                true
            ))
            .is_empty()
        );
        assert!(made.connection().is_none());

        let _ = std::fs::remove_dir_all(&folder);
    }

    #[cfg(feature = "online")]
    fn tidal_with(roles: Option<Roles>) -> Config {
        let mut backends = Backends::default();

        if let Some(roles) = roles {
            backends.choose("tidal", roles);
        }
        Config {
            tidal_client_id: Some("id".to_owned()),
            tidal_refresh_token: Some("token".to_owned()),
            backends,
            ..Config::default()
        }
    }

    #[cfg(feature = "online")]
    fn schemes_in_place(config: &Config) -> Vec<String> {
        in_place(
            &Accounts::of(config),
            &Made::new(None),
            config.is_on(Switch::Online),
        )
        .iter()
        .map(|served| served.scheme().as_str().to_owned())
        .collect()
    }

    #[cfg(feature = "online")]
    #[test]
    fn a_service_with_download_turned_off_is_asked_for_no_want() {
        let stream_only = tidal_with(Some(Roles {
            stream: true,
            download: false,
        }));

        assert!(named(&tidal_with(None)).contains(&"tidal".to_owned()));
        assert!(!named(&stream_only).contains(&"tidal".to_owned()));
        assert!(schemes_in_place(&stream_only).contains(&"tidal".to_owned()));
    }

    #[cfg(feature = "online")]
    #[test]
    fn a_service_with_stream_turned_off_is_browsed_but_its_songs_are_not_played() {
        let config = tidal_with(Some(Roles {
            stream: false,
            download: true,
        }));
        let services = in_place(
            &Accounts::of(&config),
            &Made::new(None),
            config.is_on(Switch::Online),
        );
        let tidal = services
            .iter()
            .find(|served| served.scheme().as_str() == "tidal")
            .expect("tidal is still listed");

        assert!(!tidal.plays_songs());
        assert!(matches!(
            tidal.streamed(&resonate_providers::Id::new("1").expect("an id")),
            Err(resonate_providers::Error::NotOffered {
                op: resonate_providers::ProviderOp::Stream,
                ..
            })
        ));
        assert!(named(&config).contains(&"tidal".to_owned()));
    }

    #[cfg(feature = "online")]
    fn has_catalog(config: &Config, namespace: &str) -> bool {
        registered(config, None)
            .song_catalogs()
            .iter()
            .any(|catalog| catalog.namespace() == namespace)
    }

    #[cfg(feature = "online")]
    #[test]
    fn a_jellyfin_server_keeps_its_song_catalog_though_it_downloads_nothing() {
        let config = Config {
            jellyfin: Some("http://music.local:8096".to_owned()),
            jellyfin_user: Some("listener".to_owned()),
            jellyfin_password: Some("sesame".to_owned()),
            ..Config::default()
        };

        assert!(has_catalog(&config, "http://music.local:8096"));
    }

    #[cfg(feature = "online")]
    #[test]
    fn a_service_with_download_off_keeps_its_song_catalog_and_with_both_off_has_none() {
        let stream_only = tidal_with(Some(Roles {
            stream: true,
            download: false,
        }));
        let neither = tidal_with(Some(Roles::NONE));

        assert!(has_catalog(&stream_only, "tidal"));
        assert!(!has_catalog(&neither, "tidal"));
    }

    #[cfg(feature = "online")]
    #[test]
    fn youtube_music_picks_signed_out_only_where_it_is_the_algorithm_chosen() {
        let picking = |algorithm| {
            let config = Config {
                suggestion_algorithm: Some(algorithm),
                ..tidal_with(None)
            };
            registered(&config, None)
                .recommenders()
                .iter()
                .map(|recommender| recommender.service().picks_as())
                .collect::<Vec<_>>()
        };

        assert!(
            registered(&tidal_with(None), None)
                .recommenders()
                .is_empty()
        );
        assert!(picking(SuggestionAlgorithm::Resonate).is_empty());
        assert!(picking(SuggestionAlgorithm::Tidal).is_empty());
        assert_eq!(
            picking(SuggestionAlgorithm::YoutubeMusic),
            [Some(SuggestionAlgorithm::YoutubeMusic)]
        );
    }

    #[cfg(feature = "online")]
    #[test]
    fn a_service_with_download_off_is_not_asked_for_another_version_to_download() {
        let delivers = |config: &Config, scheme: &str| {
            in_place(&Accounts::of(config), &Made::new(None), true)
                .iter()
                .find(|served| served.scheme().as_str() == scheme)
                .is_some_and(|served| served.delivers_songs())
        };
        let jellyfin = Config {
            jellyfin: Some("http://music.local:8096".to_owned()),
            jellyfin_user: Some("listener".to_owned()),
            jellyfin_password: Some("sesame".to_owned()),
            ..Config::default()
        };
        let stream_only = tidal_with(Some(Roles {
            stream: true,
            download: false,
        }));
        let download_only = tidal_with(Some(Roles {
            stream: false,
            download: true,
        }));

        assert!(delivers(&tidal_with(None), "tidal"));
        assert!(delivers(&download_only, "tidal"));
        assert!(!delivers(&stream_only, "tidal"));
        assert!(!delivers(&jellyfin, "jellyfin"));
    }

    #[cfg(feature = "online")]
    #[test]
    fn a_service_with_both_roles_off_is_not_listed() {
        let config = tidal_with(Some(Roles::NONE));

        assert!(!schemes_in_place(&config).contains(&"tidal".to_owned()));
        assert!(!named(&config).contains(&"tidal".to_owned()));
    }

    #[cfg(feature = "online")]
    #[test]
    fn a_role_the_service_does_not_offer_is_ignored_where_it_is_registered() {
        let mut config = tidal_with(None);

        config.backends.choose("jellyfin", Roles::BOTH);
        config.jellyfin = Some("http://music.local:8096".to_owned());
        config.jellyfin_user = Some("listener".to_owned());
        config.jellyfin_password = Some("sesame".to_owned());

        assert!(schemes_in_place(&config).contains(&"jellyfin".to_owned()));
        assert!(!named(&config).contains(&"jellyfin".to_owned()));
    }

    #[cfg(feature = "online")]
    #[test]
    fn a_jellyfin_account_is_ready_with_a_password_or_a_whole_kept_session() {
        let jellyfin_of = |config: &Config| {
            Accounts::of(config)
                .0
                .into_iter()
                .find_map(|reachable| match reachable {
                    Reachable::Jellyfin(login) => Some(login),
                    _ => None,
                })
        };
        let ready = |config: &Config| jellyfin_of(config).is_some();
        let address = Config {
            jellyfin: Some("http://music.local:8096".to_owned()),
            ..Config::default()
        };
        let kept = Config {
            jellyfin_token: Some("token".to_owned()),
            jellyfin_user_id: Some("0a1b".to_owned()),
            jellyfin_device: Some("device".to_owned()),
            ..address.clone()
        };
        let half_kept = Config {
            jellyfin_device: None,
            ..kept.clone()
        };

        assert!(!ready(&address));
        assert!(ready(&kept));
        assert!(!ready(&half_kept));
        assert!(jellyfin_of(&kept).is_some_and(|login| login.session.is_some()));
    }

    #[cfg(feature = "online")]
    #[test]
    fn a_jellyfin_password_account_keeps_the_device_it_mints_and_reuses_the_one_kept() {
        let folder = std::env::temp_dir().join(format!("resonate-device-{}", std::process::id()));

        std::fs::create_dir_all(&folder).expect("a writable temporary directory");

        let settings = folder.join("config.toml");
        let login = |install_device: Option<&str>| {
            Reachable::Jellyfin(JellyfinLogin {
                url: "http://music.local:8096".to_owned(),
                user: "listener".to_owned(),
                password: "sesame".to_owned(),
                session: None,
                install_device: install_device.map(str::to_owned),
            })
        };
        let kept = || {
            std::fs::read_to_string(&settings).ok().and_then(|text| {
                text.lines()
                    .find_map(|line| line.strip_prefix("jellyfin-device = "))
                    .map(|device| device.trim_matches('"').to_owned())
            })
        };

        Made::new(Some(settings.clone())).built(&login(Some("install-1")));

        assert_eq!(kept(), None);

        Made::new(Some(settings.clone())).built(&login(None));

        let minted = kept().expect("a device kept in the settings");

        assert!(!minted.is_empty());

        Made::new(Some(settings.clone())).built(&login(Some(&minted)));

        assert_eq!(kept(), Some(minted));

        std::fs::remove_dir_all(&folder).expect("the temporary directory removed");
    }

    #[cfg(feature = "online")]
    #[test]
    fn a_tidal_account_is_registered_only_with_its_client_and_token_and_while_online() {
        let halfway = Config {
            tidal_client_id: Some("client".to_owned()),
            ..Config::default()
        };

        assert!(!named(&halfway).contains(&"tidal".to_owned()));

        let whole = Config {
            tidal_refresh_token: Some("token".to_owned()),
            ..halfway
        };

        assert!(named(&whole).contains(&"tidal".to_owned()));

        let offline = Config {
            switches: whole.switches.with(Switch::Online, false),
            ..whole
        };

        assert!(!named(&offline).contains(&"tidal".to_owned()));
    }

    #[cfg(all(feature = "ui", feature = "online"))]
    #[test]
    fn the_window_is_told_each_reachable_service_and_the_roles_it_offers_and_a_role_turned_off_is_not_registered()
     {
        let mut online = resonate_ui::Online {
            enabled: true,
            tidal_client_id: "client".to_owned(),
            tidal_client_secret: "secret".to_owned(),
            tidal_refresh_token: "token".to_owned(),
            ..resonate_ui::Online::default()
        };
        let reaches = reaches_services().expect("a build that can say");

        let told = reaches(&online);

        assert_eq!(told.len(), 1);
        assert_eq!(told[0].scheme, "tidal");
        assert_eq!(told[0].offered, Roles::BOTH);

        let kept = |online: &resonate_ui::Online| {
            in_place_given(online, None)
                .iter()
                .any(|service| service.scheme().as_str() == "tidal")
        };

        assert!(kept(&online));

        online.backends.choose(
            "tidal",
            Roles {
                stream: true,
                download: false,
            },
        );

        assert!(kept(&online));

        online.backends.choose("tidal", Roles::NONE);

        assert!(!kept(&online));
    }

    #[cfg(feature = "online")]
    #[test]
    fn a_key_registers_the_resonate_server_beside_whatever_hifi_api_is_named() {
        let keyed = |server: Option<&str>, hosted: bool| Config {
            hifi_api: server.map(str::to_owned),
            hifi_secret: Some(" key ".to_owned()),
            switches: Switches::UNSAID.with(Switch::HostedServices, hosted),
            ..Config::default()
        };

        let alone = keyed(None, false);

        assert!(Accounts::of(&alone).0.iter().any(
            |reachable| matches!(reachable, Reachable::Resonate(key) if key.as_str() == "key")
        ));
        assert!(named(&alone).contains(&"resonate".to_owned()));
        assert!(!named(&alone).contains(&"hifi-api".to_owned()));

        let beside = keyed(Some("https://hifi.home.arpa"), true);

        assert!(
            Accounts::of(&beside)
                .0
                .contains(&Reachable::HifiApi(Hosting::Custom(
                    "https://hifi.home.arpa".to_owned()
                )))
        );

        let order = named(&beside);
        let place = |name: &str| order.iter().position(|each| each == name);

        assert!(place("resonate").is_some());
        assert!(place("resonate") < place("hifi-api"));
        assert!(place("hifi-api") < place("monochrome"));

        assert!(
            Accounts::of(&Config {
                hifi_secret: Some("  ".to_owned()),
                switches: Switches::UNSAID.with(Switch::HostedServices, false),
                ..Config::default()
            })
            .0
            .is_empty()
        );
    }

    #[cfg(feature = "online")]
    #[test]
    fn a_key_is_registered_and_never_prints_its_secret() {
        let config = Config {
            hifi_secret: Some("hush-secret".to_owned()),
            switches: Switches::UNSAID.with(Switch::HostedServices, false),
            ..Config::default()
        };

        assert!(named(&config).contains(&"resonate".to_owned()));
        assert!(!format!("{:?}", Accounts::of(&config)).contains("hush-secret"));
    }

    #[cfg(feature = "online")]
    #[test]
    fn the_hosted_hifi_api_is_registered_only_when_the_listener_allowed_hosted_services() {
        let unasked = Config {
            switches: Switches::UNSAID.with(Switch::HostedServices, false),
            ..Config::default()
        };

        assert!(!named(&unasked).contains(&"hifi-api".to_owned()));

        let allowed = Config {
            switches: Switches::UNSAID.with(Switch::HostedServices, true),
            ..Config::default()
        };

        assert!(named(&allowed).contains(&"hifi-api".to_owned()));

        let blank = Config {
            hifi_api: Some("  ".to_owned()),
            ..allowed.clone()
        };

        assert!(
            Accounts::of(&blank)
                .0
                .contains(&Reachable::HifiApi(Hosting::Hosted))
        );

        let offline = Config {
            switches: allowed.switches.with(Switch::Online, false),
            ..allowed
        };

        assert!(!named(&offline).contains(&"hifi-api".to_owned()));
    }

    #[cfg(feature = "online")]
    #[test]
    fn a_hifi_api_server_the_listener_named_is_registered_without_hosted_services() {
        let whole = Config {
            hifi_api: Some("http://hifi.home.arpa:8000".to_owned()),
            ..Config::default()
        };

        assert!(named(&whole).contains(&"hifi-api".to_owned()));
        assert!(
            Accounts::of(&whole)
                .0
                .iter()
                .any(|reachable| matches!(reachable, Reachable::HifiApi(Hosting::Custom(_))))
        );

        let offline = Config {
            switches: whole.switches.with(Switch::Online, false),
            ..whole
        };

        assert!(!named(&offline).contains(&"hifi-api".to_owned()));
    }

    #[cfg(feature = "online")]
    fn monochrome_of(config: &Config) -> bool {
        Accounts::of(config)
            .0
            .iter()
            .any(|reachable| matches!(reachable, Reachable::Monochrome(_)))
    }

    #[cfg(feature = "online")]
    #[test]
    fn the_hosted_monochrome_is_registered_after_hifi_api_only_when_hosted_services_are_allowed() {
        let unasked = Config {
            switches: Switches::UNSAID.with(Switch::HostedServices, false),
            ..Config::default()
        };

        assert!(!named(&unasked).contains(&"monochrome".to_owned()));
        assert!(!monochrome_of(&unasked));

        let allowed = Config {
            switches: Switches::UNSAID.with(Switch::HostedServices, true),
            ..Config::default()
        };
        let hosted = named(&allowed);

        assert!(hosted.contains(&"monochrome".to_owned()));
        assert_eq!(
            hosted.iter().position(|name| name == "monochrome"),
            hosted
                .iter()
                .position(|name| name == "hifi-api")
                .map(|hifi| hifi + 1)
        );
        assert!(
            Accounts::of(&allowed)
                .0
                .contains(&Reachable::Monochrome(Hosting::Hosted))
        );

        let whole = Config {
            monochrome: Some("https://tracks.home.arpa".to_owned()),
            ..Config::default()
        };

        assert!(named(&whole).contains(&"monochrome".to_owned()));
        assert!(
            Accounts::of(&whole)
                .0
                .contains(&Reachable::Monochrome(Hosting::Custom(
                    "https://tracks.home.arpa".to_owned()
                )))
        );

        let offline = Config {
            switches: whole.switches.with(Switch::Online, false),
            ..whole
        };

        assert!(!named(&offline).contains(&"monochrome".to_owned()));
    }

    #[cfg(feature = "online")]
    #[test]
    fn youtube_music_is_registered_only_where_it_is_turned_on_and_online_is_on() {
        let unasked = Config::default();

        assert!(!named(&unasked).contains(&"ytmusic".to_owned()));
        assert_eq!(Accounts::of(&unasked).youtube_music(), None);

        let turned_off = Config {
            switches: Switches::UNSAID.with(Switch::YoutubeMusic, false),
            youtube_music_cookies: Some("firefox".to_owned()),
            ..Config::default()
        };

        assert!(!named(&turned_off).contains(&"ytmusic".to_owned()));

        let turned_on = Config {
            switches: Switches::UNSAID.with(Switch::YoutubeMusic, true),
            ..Config::default()
        };

        assert!(named(&turned_on).contains(&"ytmusic".to_owned()));

        let offline = Config {
            switches: turned_on.switches.with(Switch::Online, false),
            ..turned_on
        };

        assert!(!named(&offline).contains(&"ytmusic".to_owned()));
    }

    #[cfg(feature = "online")]
    #[test]
    fn youtube_music_is_registered_last() {
        let config = Config {
            switches: Switches::UNSAID
                .with(Switch::YoutubeMusic, true)
                .with(Switch::HostedServices, true),
            subsonic: Some("http://music.local:4533".to_owned()),
            subsonic_user: Some("listener".to_owned()),
            subsonic_password: Some("sesame".to_owned()),
            ..Config::default()
        };

        let providers = registered(&config, None);

        assert_eq!(
            providers.names().last().map(SourceId::as_str),
            Some("ytmusic")
        );
    }

    #[cfg(feature = "online")]
    #[test]
    fn youtube_music_is_served_after_monochrome_only_where_it_is_turned_on() {
        let schemes = |config: &Config| -> Vec<String> {
            in_place(
                &Accounts::of(config),
                &Made::new(None),
                config.is_on(Switch::Online),
            )
            .iter()
            .map(|served| served.scheme().as_str().to_owned())
            .collect()
        };
        let off = Config {
            switches: Switches::UNSAID.with(Switch::HostedServices, true),
            ..Config::default()
        };
        let on = Config {
            switches: off.switches.with(Switch::YoutubeMusic, true),
            ..off.clone()
        };

        assert!(!schemes(&off).contains(&"ytmusic".to_owned()));
        assert_eq!(
            schemes(&on).iter().rev().nth(1).map(String::as_str),
            Some("ytmusic"),
            "{:?}",
            schemes(&on)
        );
        assert_eq!(
            schemes(&on).iter().rev().nth(2).map(String::as_str),
            Some("monochrome")
        );
    }

    #[cfg(feature = "online")]
    #[test]
    fn the_media_servers_on_the_network_are_played_in_place_after_every_account_while_online_alone()
    {
        let schemes = |config: &Config| -> Vec<String> {
            in_place(
                &Accounts::of(config),
                &Made::new(None),
                config.is_on(Switch::Online),
            )
            .iter()
            .map(|served| served.scheme().as_str().to_owned())
            .collect()
        };
        let online = Config {
            subsonic: Some("http://music.local".to_owned()),
            subsonic_user: Some("listener".to_owned()),
            subsonic_password: Some("sesame".to_owned()),
            ..Config::default()
        };
        let offline = Config {
            switches: online.switches.with(Switch::Online, false),
            ..online.clone()
        };

        assert_eq!(schemes(&online).last().map(String::as_str), Some("dlna"));
        assert!(schemes(&offline).is_empty());
        assert!(!named(&online).contains(&"dlna".to_owned()));
    }

    #[cfg(feature = "online")]
    #[test]
    fn a_youtube_music_account_is_named_by_its_cookies_and_program_and_prints_neither_cookie() {
        let config = Config {
            switches: Switches::UNSAID.with(Switch::YoutubeMusic, true),
            youtube_music_cookies: Some(" firefox:/home/a/zen ".to_owned()),
            yt_dlp: Some(" /opt/yt-dlp ".to_owned()),
            ..Config::default()
        };

        let accounts = Accounts::of(&config);
        let login = accounts.youtube_music().expect("an account");

        assert_eq!(
            the_tool_of(login),
            (
                Some(PathBuf::from("/opt/yt-dlp")),
                Cookies::Browser("firefox:/home/a/zen".to_owned()),
            )
        );
        assert!(!format!("{:?}", Accounts::of(&config)).contains("/home/a/zen"));
    }

    #[cfg(feature = "online")]
    #[test]
    fn a_youtube_music_account_with_nothing_given_asks_the_path_and_no_cookies() {
        let accounts = Accounts::of(&Config {
            switches: Switches::UNSAID.with(Switch::YoutubeMusic, true),
            youtube_music_cookies: Some("  ".to_owned()),
            yt_dlp: Some("  ".to_owned()),
            ..Config::default()
        });
        let login = accounts.youtube_music().expect("an account");

        assert_eq!(the_tool_of(login), (None, Cookies::None));
    }

    #[cfg(feature = "online")]
    #[test]
    fn a_rotated_token_that_could_not_be_written_is_told_to_the_listener_once() {
        let rotate = |made: &Made| {
            made.renewed.note(
                "first".to_owned(),
                resonate_providers::RefreshToken::new("second".to_owned()),
            );
            made.keeping().unkept()
        };

        let nowhere = Made::new(None);

        assert!(matches!(
            rotate(&nowhere),
            Some(Error::TidalTokenHasNoSettings)
        ));
        assert!(nowhere.keeping().unkept().is_none());

        let folder = std::env::temp_dir().join(format!("resonate-unkept-{}", std::process::id()));

        std::fs::create_dir_all(&folder).expect("a writable temporary directory");

        let file = folder.join("file");

        std::fs::write(&file, "").expect("a writable temporary directory");

        let beneath_a_file = file.join("config.toml");
        let unwritable = Made::new(Some(beneath_a_file.clone()));
        let failed = rotate(&unwritable);
        let kept = Made::new(Some(folder.join("config.toml")));
        let succeeded = rotate(&kept);

        std::fs::remove_dir_all(&folder).expect("the temporary directory removed");

        assert!(
            matches!(failed, Some(Error::TidalTokenNotKept { path, .. }) if path == beneath_a_file)
        );
        assert!(succeeded.is_none());
    }

    #[cfg(feature = "online")]
    #[test]
    fn a_refresh_token_written_by_another_process_is_heard_once_the_file_moves() {
        let folder = std::env::temp_dir().join(format!("resonate-heard-{}", std::process::id()));

        std::fs::create_dir_all(&folder).expect("a writable temporary directory");

        let file = folder.join("config.toml");

        let nowhere = Made::new(None);

        assert_eq!(nowhere.renewed.heard_elsewhere(), None);

        let made = Made::new(Some(file.clone()));

        assert_eq!(made.renewed.heard_elsewhere(), None);

        std::fs::write(&file, "tidal-refresh-token = \"theirs\"\n")
            .expect("a writable temporary directory");

        assert_eq!(made.renewed.heard_elsewhere(), Some("theirs".to_owned()));
        assert_eq!(made.renewed.heard_elsewhere(), None);

        std::fs::write(&file, "tidal-refresh-token = \"later\"\n")
            .expect("a writable temporary directory");

        let moved_on = std::time::SystemTime::now() + std::time::Duration::from_secs(5);

        std::fs::File::options()
            .write(true)
            .open(&file)
            .and_then(|open| open.set_modified(moved_on))
            .expect("a file whose time can be set");

        assert_eq!(made.renewed.heard_elsewhere(), Some("later".to_owned()));

        std::fs::remove_dir_all(&folder).expect("the temporary directory removed");
    }

    #[cfg(all(feature = "online", feature = "ui"))]
    #[test]
    fn the_window_registers_youtube_music_only_while_its_switch_and_online_are_on() {
        let on = resonate_ui::Online {
            enabled: true,
            youtube_music: true,
            youtube_music_cookies: "firefox".to_owned(),
            yt_dlp: "/opt/yt-dlp".to_owned(),
            ..resonate_ui::Online::default()
        };
        let off = resonate_ui::Online {
            youtube_music: false,
            ..on.clone()
        };
        let offline = resonate_ui::Online {
            enabled: false,
            ..on.clone()
        };

        let accounts = Accounts::given(&on);

        assert_eq!(
            accounts.youtube_music().map(the_tool_of),
            Some((
                Some(PathBuf::from("/opt/yt-dlp")),
                Cookies::Browser("firefox".to_owned()),
            ))
        );
        assert_eq!(Accounts::given(&off).youtube_music(), None);
        assert_eq!(Accounts::given(&offline).youtube_music(), None);
    }

    #[cfg(all(feature = "online", feature = "ui"))]
    #[test]
    fn a_check_is_answered_only_where_the_settings_turn_youtube_music_on() {
        let checks = checks_youtube_music(None).expect("a build that can check");
        let missing = resonate_ui::Online {
            enabled: true,
            youtube_music: true,
            yt_dlp: "/nowhere/at/all/yt-dlp".to_owned(),
            ..resonate_ui::Online::default()
        };
        let off = resonate_ui::Online {
            youtube_music: false,
            ..missing.clone()
        };

        assert_eq!(
            checks(&missing),
            Some(resonate_ui::YoutubeMusicConnection::ToolMissing)
        );
        assert_eq!(checks(&off), None);
    }

    #[cfg(all(feature = "online", feature = "ui"))]
    #[test]
    fn the_window_is_told_of_a_rotated_token_that_could_not_be_written_once() {
        let made = Arc::new(Made::new(None));
        let (_, unkept) = sourced_over(Arc::clone(&made));

        assert!(!unkept());

        made.renewed.note(
            "first".to_owned(),
            resonate_providers::RefreshToken::new("second".to_owned()),
        );

        assert!(unkept());
        assert!(!unkept());
    }

    #[cfg(all(feature = "online", feature = "ui"))]
    #[test]
    fn the_window_registers_what_its_settings_say_now_and_keeps_a_provider_its_settings_left_alone()
    {
        let (register, _) = sourced(None);
        let named = |online: &resonate_ui::Online| -> Vec<String> {
            register(&resonate_ui::Supplying {
                inbox: None,
                online,
                asking: resonate_ui::Asking::EveryProvider,
            })
            .names()
            .iter()
            .map(|name| name.as_str().to_owned())
            .collect()
        };
        let offline = resonate_ui::Online::default();

        assert!(!named(&offline).contains(&"tidal".to_owned()));

        let signed_in = resonate_ui::Online {
            enabled: true,
            tidal_client_id: "client".to_owned(),
            tidal_refresh_token: "token".to_owned(),
            ..resonate_ui::Online::default()
        };

        assert!(named(&signed_in).contains(&"tidal".to_owned()));
        assert!(!named(&signed_in).contains(&"hifi-api".to_owned()));
        assert!(!named(&signed_in).contains(&"monochrome".to_owned()));

        let hosted = resonate_ui::Online {
            hosted_services: true,
            ..signed_in.clone()
        };

        assert!(named(&hosted).contains(&"hifi-api".to_owned()));
        assert!(named(&hosted).contains(&"monochrome".to_owned()));

        let alone = register(&resonate_ui::Supplying {
            inbox: Some(Path::new("/music/inbox")),
            online: &signed_in,
            asking: resonate_ui::Asking::TheInboxAlone,
        });

        assert_eq!(
            alone
                .names()
                .iter()
                .map(|name| name.as_str().to_owned())
                .collect::<Vec<_>>(),
            ["unprovided", "inbox"]
        );

        let made = Made::new(None);
        let accounts = Accounts::given(&signed_in);
        let tidal = |accounts: &Accounts| match accounts
            .0
            .iter()
            .find(|reachable| matches!(reachable, Reachable::Tidal(_)))
            .map(|reachable| made.built(reachable))
        {
            Some(Built::Tidal(tidal)) => tidal,
            _ => panic!("a TIDAL account"),
        };

        let first = tidal(&accounts);

        assert!(Arc::ptr_eq(&first, &tidal(&accounts)));

        let renewed = Accounts::given(&resonate_ui::Online {
            tidal_refresh_token: "another".to_owned(),
            ..signed_in
        });

        assert!(!Arc::ptr_eq(&first, &tidal(&renewed)));
    }
}
