use std::{
    collections::{BTreeMap, BTreeSet},
    fmt, mem,
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    thread::{self, JoinHandle},
    time::Duration,
};

use crossbeam_channel::Sender;
use futures_channel::oneshot;
use gpui::{Pixels, Size, px, size};
use resonate_core::{
    Accent, AppId, ArtistsDrawn, Balance, ChannelFold, ChannelSwap, ConfigKey, Frames, HeadYaw,
    Icon, Pictured, PlaylistId, Polarity, Presence, RemoteTrust, ScrollbarMode, Shown, Sidebar,
    SidebarWidth, SpeakerAngle, SpeakerElevation, Spectral, SpectrumBands, SpectrumFalls,
    SpectrumFloor, SpectrumTilt, Speed, SpeedPitch, SuggestionAlgorithm, Switch, SyncedSongs,
    TextSize, Theme, Trim, Volume,
};
use resonate_engine::{
    Crossfeed, DitherKind, FilterPhase, Learning, Learnt, NodeName, NoiseShaping, Plays,
    PreviousRestarts, Quality, ReplayGainMode, Restoration, Setup, Setups, ShuffleStyle, SinkInfo,
    SkipUnderRepeat, Unlearnt,
};
use resonate_eq::Binding;
use resonate_library::{
    Ceiling, Cut, HistoryKept, HostedServices, MinimumLength, MusicExtensions, Reachable,
    SearchOrder, ServiceAccount, ServiceOrder, reachable,
};
use resonate_listen::Listening;
use resonate_providers::{Providers, Roles};
use resonate_words::{LanguageChoice, RegionChoice};

use crate::{Launcher, Notice, Result, equaliser::Curve, words};

#[derive(Clone, Copy, Debug, Default, Hash, PartialEq, Eq)]
pub enum SettingsCategory {
    #[default]
    Output,
    Processing,
    Equaliser,
    Playback,
    Library,
    Filters,
    Online,
    Recognition,
    Accounts,
    Sync,
    Desktop,
    Appearance,
    Window,
    About,
}

impl SettingsCategory {
    pub const ALL: [Self; 14] = [
        Self::Output,
        Self::Processing,
        Self::Equaliser,
        Self::Playback,
        Self::Library,
        Self::Filters,
        Self::Online,
        Self::Recognition,
        Self::Accounts,
        Self::Sync,
        Self::Desktop,
        Self::Appearance,
        Self::Window,
        Self::About,
    ];

    const SPELT_BY_EARLIER_BUILDS: [(&'static str, Self); 2] = [
        ("enrichment", Self::Library),
        ("scrobbling", Self::Accounts),
    ];

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Output => "output",
            Self::Processing => "processing",
            Self::Equaliser => "equaliser",
            Self::Playback => "playback",
            Self::Library => "library",
            Self::Filters => "filters",
            Self::Online => "online",
            Self::Recognition => "recognition",
            Self::Accounts => "accounts",
            Self::Sync => "sync",
            Self::Desktop => "desktop",
            Self::Appearance => "appearance",
            Self::Window => "window",
            Self::About => "about",
        }
    }

    pub fn parse(text: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|category| category.as_str() == text)
            .or_else(|| {
                Self::SPELT_BY_EARLIER_BUILDS
                    .into_iter()
                    .find_map(|(spelt, category)| (spelt == text).then_some(category))
            })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WindowSize {
    width: u32,
    height: u32,
}

impl WindowSize {
    pub const MIN_WIDTH: u32 = 720;
    pub const MIN_HEIGHT: u32 = 520;
    pub const MAX_DIMENSION: u32 = 8192;

    pub const fn new(width: u32, height: u32) -> Option<Self> {
        if width < Self::MIN_WIDTH
            || height < Self::MIN_HEIGHT
            || width > Self::MAX_DIMENSION
            || height > Self::MAX_DIMENSION
        {
            return None;
        }

        Some(Self { width, height })
    }

    pub const fn width(self) -> u32 {
        self.width
    }

    pub const fn height(self) -> u32 {
        self.height
    }

    pub fn pixels(self) -> Size<Pixels> {
        #[expect(
            clippy::cast_precision_loss,
            reason = "window dimensions are bounded to values exactly represented by f32"
        )]
        let (width, height) = (self.width as f32, self.height as f32);

        size(px(width), px(height))
    }

    pub fn from_pixels(size: Size<Pixels>) -> Option<Self> {
        let width = f64::from(f32::from(size.width).round());
        let height = f64::from(f32::from(size.height).round());

        if !width.is_finite()
            || !height.is_finite()
            || width < f64::from(Self::MIN_WIDTH)
            || height < f64::from(Self::MIN_HEIGHT)
            || width > f64::from(Self::MAX_DIMENSION)
            || height > f64::from(Self::MAX_DIMENSION)
        {
            return None;
        }

        #[expect(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "window dimensions are rounded and bounded above zero"
        )]
        let (width, height) = (width as u32, height as u32);

        Self::new(width, height)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Setting {
    Switched(Switch, bool),
    Sink(Option<NodeName>),
    Quality(Quality),
    FilterPhase(FilterPhase),
    TruePeak(bool),
    Restoration(Restoration),
    Crossfeed(Crossfeed),
    ChannelFold(ChannelFold),
    Balance(Balance),
    ChannelSwap(ChannelSwap),
    Polarity(Polarity),
    Dither(DitherKind),
    NoiseShaping(NoiseShaping),
    ReplayGain(ReplayGainMode),
    PreAmp(Trim),
    Untagged(Trim),
    BitPerfect(bool),
    Dop(bool),
    DsdLikePcm(bool),
    DeviceVolume(bool),
    ForceGraphRate(bool),
    BluetoothWake(bool),
    BluetoothLead(Duration),
    BluetoothAwake(Duration),
    Buffer(Duration),
    Volume(Volume),
    Speed(Speed),
    SpeedPitch(SpeedPitch),
    SingAlong(bool),
    Theme(Theme),
    Accent(Option<Accent>),
    TextSize(TextSize),
    Language(LanguageChoice),
    Region(RegionChoice),
    FollowDesktopScheme(bool),
    FollowDesktopTextSize(bool),
    MusicbrainzReplicationToken(String),
    AcoustidKey(String),
    AuddToken(String),
    ListenbrainzToken(String),
    LastfmKey(String),
    LastfmSecret(String),
    LastfmSession(String),
    ListenFrom(Listening),
    ListenFor(Duration),
    EqualiserFor {
        sink: NodeName,
        binding: Option<Binding>,
    },
    EqualiserProfile(Option<Binding>),
    EqualiserMeasurer(Option<String>),
    EqualiserMeasurerFor {
        sink: NodeName,
        measurer: Option<String>,
    },
    Convolution(Option<PathBuf>),
    SpeakerAngle(SpeakerAngle),
    SpeakerElevation(SpeakerElevation),
    FlacAbove96kFor(BTreeSet<NodeName>),
    FormatsLearntFor {
        sink: NodeName,
        plays: Option<Plays>,
    },
    HeadYaw(HeadYaw),
    HistoryKept(HistoryKept),
    SkipUnderRepeat(SkipUnderRepeat),
    PreviousRestarts(PreviousRestarts),
    ShuffleStyle(ShuffleStyle),
    SuggestionAlgorithm(SuggestionAlgorithm),
    ShuffleSpreadsArtists(bool),
    ShuffleSpreadsAlbums(bool),
    ShuffleFreshFirst(bool),
    OrganiseAs(String),
    RecompressTo(Ceiling),
    UpdateDismissed(String),
    WrappedReminded(i64),
    Welcomed(bool),
    MinimiseButton(bool),
    MaximiseButton(bool),
    ReducedMotion(bool),
    Scrollbars(ScrollbarMode),
    SpectrumTilt(SpectrumTilt),
    SpectrumFloor(SpectrumFloor),
    SpectrumBands(SpectrumBands),
    SpectrumFalls(SpectrumFalls),
    SuggestionsTab(bool),
    MissingTab(bool),
    TabCounts(bool),
    LastTab(crate::Pane),
    ArtistsDrawn(ArtistsDrawn),
    OtherDevicesFolded(bool),
    SidebarWidth(SidebarWidth),
    CompactSidebar(bool),
    WindowSize(WindowSize),
    LastSettingsCategory(SettingsCategory),
    Inbox(PathBuf),
    Vault(PathBuf),
    MusicFolder(PathBuf),
    MusicExtensions(MusicExtensions),
    MinimumLength(MinimumLength),
    Subsonic(String),
    SubsonicUser(String),
    SubsonicPassword(String),
    Jellyfin(String),
    JellyfinUser(String),
    JellyfinPassword(String),
    JellyfinToken(String),
    JellyfinUserId(String),
    JellyfinDevice(String),
    TidalClientId(String),
    TidalClientSecret(String),
    TidalRefreshToken(String),
    AppleMusicSession(String),
    SpotifyClientId(String),
    SpotifyRefreshToken(String),
    HifiApi(String),
    HifiSecret(String),
    TorboxKey(String),
    Monochrome(String),
    YoutubeMusicCookies(String),
    YtDlp(String),
    Roles {
        scheme: String,
        roles: Roles,
    },
    ProviderOrder(ServiceOrder),
    SearchOrder(SearchOrder),
    Discord(bool),
    DiscordApp(Option<AppId>),
    DiscordShows(Shown),
    DiscordArt(Pictured),
    DiscordIcon(Option<Icon>),
    DiscordProgress(bool),
    DiscordPaused(bool),
    SyncServer(String),
    SyncKey(String),
    SyncDevice(String),
    SharedName(String),
    OfferName(String),
    SyncSongs(SyncedSongs),
    SyncControl(RemoteTrust),
    KeysFor {
        action: crate::KeyAction,
        chords: Option<Vec<crate::ChordSpelling>>,
    },
    OutputSetupsFor {
        sink: NodeName,
        setups: Setups<Setup<Binding>>,
    },
}

pub const fn is_the_zones_own(key: ConfigKey) -> bool {
    matches!(
        key,
        ConfigKey::Sink
            | ConfigKey::Volume
            | ConfigKey::Speed
            | ConfigKey::SpeedPitch
            | ConfigKey::SingAlong
    )
}

impl Setting {
    pub const fn key(&self) -> ConfigKey {
        match self {
            Self::Switched(switch, _) => switch.key(),
            Self::Sink(_) => ConfigKey::Sink,
            Self::Quality(_) => ConfigKey::Quality,
            Self::FilterPhase(_) => ConfigKey::FilterPhase,
            Self::TruePeak(_) => ConfigKey::TruePeak,
            Self::Restoration(_) => ConfigKey::RestoreLossy,
            Self::Crossfeed(_) => ConfigKey::Crossfeed,
            Self::ChannelFold(_) => ConfigKey::Channels,
            Self::Balance(_) => ConfigKey::Balance,
            Self::ChannelSwap(_) => ConfigKey::SwapChannels,
            Self::Polarity(_) => ConfigKey::InvertPolarity,
            Self::Dither(_) => ConfigKey::Dither,
            Self::NoiseShaping(_) => ConfigKey::NoiseShaping,
            Self::ReplayGain(_) => ConfigKey::ReplayGain,
            Self::PreAmp(_) => ConfigKey::ReplayGainPreAmp,
            Self::Untagged(_) => ConfigKey::ReplayGainUntagged,
            Self::BitPerfect(_) => ConfigKey::BitPerfect,
            Self::Dop(_) => ConfigKey::Dop,
            Self::DsdLikePcm(_) => ConfigKey::DsdLikePcm,
            Self::DeviceVolume(_) => ConfigKey::DeviceVolume,
            Self::ForceGraphRate(_) => ConfigKey::ForceGraphRate,
            Self::BluetoothWake(_) => ConfigKey::BluetoothWake,
            Self::BluetoothLead(_) => ConfigKey::BluetoothLeadMs,
            Self::BluetoothAwake(_) => ConfigKey::BluetoothAwakeS,
            Self::Buffer(_) => ConfigKey::BufferMs,
            Self::Volume(_) => ConfigKey::Volume,
            Self::Speed(_) => ConfigKey::Speed,
            Self::SpeedPitch(_) => ConfigKey::SpeedPitch,
            Self::SingAlong(_) => ConfigKey::SingAlong,
            Self::Theme(_) => ConfigKey::Theme,
            Self::Accent(_) => ConfigKey::Accent,
            Self::TextSize(_) => ConfigKey::TextSize,
            Self::Language(_) => ConfigKey::Language,
            Self::Region(_) => ConfigKey::Region,
            Self::FollowDesktopScheme(_) => ConfigKey::FollowDesktopScheme,
            Self::FollowDesktopTextSize(_) => ConfigKey::FollowDesktopTextSize,
            Self::MusicbrainzReplicationToken(_) => ConfigKey::MusicbrainzReplicationToken,
            Self::AcoustidKey(_) => ConfigKey::AcoustidKey,
            Self::AuddToken(_) => ConfigKey::AuddToken,
            Self::ListenbrainzToken(_) => ConfigKey::ListenbrainzToken,
            Self::LastfmKey(_) => ConfigKey::LastfmKey,
            Self::LastfmSecret(_) => ConfigKey::LastfmSecret,
            Self::LastfmSession(_) => ConfigKey::LastfmSession,
            Self::ListenFrom(_) => ConfigKey::ListenFrom,
            Self::ListenFor(_) => ConfigKey::ListenFor,
            Self::EqualiserFor { .. } => ConfigKey::EqualiserFor,
            Self::EqualiserProfile(_) => ConfigKey::EqualiserProfile,
            Self::EqualiserMeasurer(_) => ConfigKey::EqualiserMeasurer,
            Self::EqualiserMeasurerFor { .. } => ConfigKey::EqualiserMeasurerFor,
            Self::Convolution(_) => ConfigKey::Convolution,
            Self::SpeakerAngle(_) => ConfigKey::SpeakerAngle,
            Self::SpeakerElevation(_) => ConfigKey::SpeakerElevation,
            Self::FlacAbove96kFor(_) => ConfigKey::FlacAbove96kFor,
            Self::FormatsLearntFor { .. } => ConfigKey::FormatsLearntFor,
            Self::HeadYaw(_) => ConfigKey::HeadYaw,
            Self::HistoryKept(_) => ConfigKey::HistoryKept,
            Self::SkipUnderRepeat(_) => ConfigKey::SkipRepeatsQueue,
            Self::PreviousRestarts(_) => ConfigKey::PreviousRestarts,
            Self::ShuffleStyle(_) => ConfigKey::ShuffleStyle,
            Self::SuggestionAlgorithm(_) => ConfigKey::SuggestionAlgorithm,
            Self::ShuffleSpreadsArtists(_) => ConfigKey::ShuffleSpreadsArtists,
            Self::ShuffleSpreadsAlbums(_) => ConfigKey::ShuffleSpreadsAlbums,
            Self::ShuffleFreshFirst(_) => ConfigKey::ShuffleFreshFirst,
            Self::OrganiseAs(_) => ConfigKey::OrganiseAs,
            Self::RecompressTo(_) => ConfigKey::RecompressTo,
            Self::UpdateDismissed(_) => ConfigKey::UpdateDismissed,
            Self::WrappedReminded(_) => ConfigKey::WrappedReminded,
            Self::Welcomed(_) => ConfigKey::Welcomed,
            Self::MinimiseButton(_) => ConfigKey::MinimiseButton,
            Self::MaximiseButton(_) => ConfigKey::MaximiseButton,
            Self::ReducedMotion(_) => ConfigKey::ReducedMotion,
            Self::Scrollbars(_) => ConfigKey::Scrollbars,
            Self::SpectrumTilt(_) => ConfigKey::SpectrumTilt,
            Self::SpectrumFloor(_) => ConfigKey::SpectrumFloor,
            Self::SpectrumBands(_) => ConfigKey::SpectrumBands,
            Self::SpectrumFalls(_) => ConfigKey::SpectrumFalls,
            Self::SuggestionsTab(_) => ConfigKey::SuggestionsTab,
            Self::MissingTab(_) => ConfigKey::MissingTab,
            Self::TabCounts(_) => ConfigKey::TabCounts,
            Self::LastTab(_) => ConfigKey::LastTab,
            Self::ArtistsDrawn(_) => ConfigKey::ArtistsDrawn,
            Self::OtherDevicesFolded(_) => ConfigKey::OtherDevicesFolded,
            Self::SidebarWidth(_) => ConfigKey::SidebarWidth,
            Self::CompactSidebar(_) => ConfigKey::CompactSidebar,
            Self::WindowSize(_) => ConfigKey::WindowSize,
            Self::LastSettingsCategory(_) => ConfigKey::LastSettingsCategory,
            Self::Inbox(_) => ConfigKey::Inbox,
            Self::Vault(_) => ConfigKey::Vault,
            Self::MusicExtensions(_) => ConfigKey::MusicExtensions,
            Self::MinimumLength(_) => ConfigKey::MinimumLength,
            Self::MusicFolder(_) => ConfigKey::MusicFolder,
            Self::Subsonic(_) => ConfigKey::Subsonic,
            Self::SubsonicUser(_) => ConfigKey::SubsonicUser,
            Self::SubsonicPassword(_) => ConfigKey::SubsonicPassword,
            Self::Jellyfin(_) => ConfigKey::Jellyfin,
            Self::JellyfinUser(_) => ConfigKey::JellyfinUser,
            Self::JellyfinPassword(_) => ConfigKey::JellyfinPassword,
            Self::JellyfinToken(_) => ConfigKey::JellyfinToken,
            Self::JellyfinUserId(_) => ConfigKey::JellyfinUserId,
            Self::JellyfinDevice(_) => ConfigKey::JellyfinDevice,
            Self::TidalClientId(_) => ConfigKey::TidalClientId,
            Self::TidalClientSecret(_) => ConfigKey::TidalClientSecret,
            Self::TidalRefreshToken(_) => ConfigKey::TidalRefreshToken,
            Self::AppleMusicSession(_) => ConfigKey::AppleMusicSession,
            Self::SpotifyClientId(_) => ConfigKey::SpotifyClientId,
            Self::SpotifyRefreshToken(_) => ConfigKey::SpotifyRefreshToken,
            Self::HifiApi(_) => ConfigKey::HifiApi,
            Self::HifiSecret(_) => ConfigKey::HifiSecret,
            Self::TorboxKey(_) => ConfigKey::TorboxKey,
            Self::Monochrome(_) => ConfigKey::Monochrome,
            Self::YoutubeMusicCookies(_) => ConfigKey::YoutubeMusicCookies,
            Self::YtDlp(_) => ConfigKey::YtDlp,
            Self::Roles { .. } => ConfigKey::Backends,
            Self::ProviderOrder(_) => ConfigKey::ProviderOrder,
            Self::SearchOrder(_) => ConfigKey::SearchOrder,
            Self::Discord(_) => ConfigKey::Discord,
            Self::DiscordApp(_) => ConfigKey::DiscordApp,
            Self::DiscordShows(_) => ConfigKey::DiscordShows,
            Self::DiscordArt(_) => ConfigKey::DiscordArt,
            Self::DiscordIcon(_) => ConfigKey::DiscordIcon,
            Self::DiscordProgress(_) => ConfigKey::DiscordProgress,
            Self::DiscordPaused(_) => ConfigKey::DiscordPaused,
            Self::SyncServer(_) => ConfigKey::SyncServer,
            Self::SyncKey(_) => ConfigKey::SyncKey,
            Self::SyncDevice(_) => ConfigKey::SyncDevice,
            Self::SharedName(_) => ConfigKey::SharedName,
            Self::OfferName(_) => ConfigKey::OfferName,
            Self::SyncSongs(_) => ConfigKey::SyncSongs,
            Self::SyncControl(_) => ConfigKey::SyncControl,
            Self::KeysFor { .. } => ConfigKey::Keys,
            Self::OutputSetupsFor { .. } => ConfigKey::OutputSetups,
        }
    }
}

#[derive(Clone, Default, PartialEq, Eq)]
pub struct Online {
    pub enabled: bool,
    pub explore_disabled: bool,
    pub suggestion_algorithm: SuggestionAlgorithm,
    pub after_scan: bool,
    pub enrich_on_metered: bool,
    pub musicbrainz_mirror: bool,
    pub musicbrainz_replication_token: String,
    pub offer_musicbrainz_copy: bool,
    pub download_on_metered: bool,
    pub studies: bool,
    pub lyrics: bool,
    pub new_releases: bool,
    pub new_releases_favourites_only: bool,
    pub acoustid_key: String,
    pub audd_token: String,
    pub listenbrainz_token: String,
    pub lastfm_key: String,
    pub lastfm_secret: String,
    pub lastfm_session: String,
    pub subsonic: String,
    pub subsonic_user: String,
    pub subsonic_password: String,
    pub jellyfin: String,
    pub jellyfin_user: String,
    pub jellyfin_password: String,
    pub jellyfin_token: String,
    pub jellyfin_user_id: String,
    pub jellyfin_device: String,
    pub tidal_client_id: String,
    pub tidal_client_secret: String,
    pub tidal_refresh_token: String,
    pub apple_music_session: String,
    pub spotify_client_id: String,
    pub spotify_refresh_token: String,
    pub hifi_api: String,
    pub hifi_secret: String,
    pub torbox_key: String,
    pub monochrome: String,
    pub hosted_services: bool,
    pub youtube_music: bool,
    pub youtube_music_cookies: String,
    pub yt_dlp: String,
    pub youtube_music_keep_order: bool,
    pub backends: resonate_providers::Backends,
    pub provider_order: ServiceOrder,
    pub search_order: SearchOrder,
}

impl Online {
    #[must_use]
    pub fn services(&self) -> Vec<Reachable> {
        let subsonic = ServiceAccount::Subsonic {
            server: self.subsonic.clone(),
            user: self.subsonic_user.clone(),
            password: self.subsonic_password.clone(),
        };
        let jellyfin = ServiceAccount::Jellyfin {
            server: self.jellyfin.clone(),
            user: self.jellyfin_user.clone(),
            password: self.jellyfin_password.clone(),
            token: self.jellyfin_token.clone(),
            user_id: self.jellyfin_user_id.clone(),
            device: self.jellyfin_device.clone(),
        };
        let tidal = ServiceAccount::Tidal {
            client_id: self.tidal_client_id.clone(),
            client_secret: self.tidal_client_secret.clone(),
            refresh_token: self.tidal_refresh_token.clone(),
        };
        let hifi_api = ServiceAccount::HifiApi {
            server: self.hifi_api.clone(),
            key: self.hifi_secret.clone(),
        };
        let monochrome = ServiceAccount::Monochrome {
            server: self.monochrome.clone(),
        };
        let apple_music = ServiceAccount::AppleMusic {
            session: self.apple_music_session.clone(),
        };
        let youtube_music = self.youtube_music.then(|| ServiceAccount::YoutubeMusic {
            cookies: self.youtube_music_cookies.clone(),
            program: self.yt_dlp.clone(),
        });

        self.provider_order.arranged(reachable(
            [subsonic, jellyfin, tidal, hifi_api, monochrome, apple_music]
                .into_iter()
                .chain(youtube_music),
            HostedServices::allowed(self.hosted_services),
        ))
    }
}

#[derive(Clone, PartialEq, Eq)]
pub struct TidalSignIn {
    pub client_id: String,
    pub client_secret: String,
    pub refresh_token: String,
}

impl fmt::Debug for TidalSignIn {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct(stringify!(TidalSignIn))
            .field("client_id", &self.client_id)
            .field("client_secret", &withheld(&self.client_secret))
            .field("refresh_token", &withheld(&self.refresh_token))
            .finish()
    }
}

#[derive(Clone, PartialEq, Eq)]
pub struct SpotifySignIn {
    pub client_id: String,
    pub refresh_token: String,
}

impl fmt::Debug for SpotifySignIn {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct(stringify!(SpotifySignIn))
            .field("client_id", &self.client_id)
            .field("refresh_token", &withheld(&self.refresh_token))
            .finish()
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Followed {
    Bindings(Bindings),
    Tidal(TidalSignIn),
    Spotify(SpotifySignIn),
    Learnt(Learnt),
    PartyOffered(String),
    ListOffered(ListOffered),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ListOffered {
    pub link: String,
    pub server: String,
    pub own_server: bool,
}

struct Withheld;

impl fmt::Debug for Withheld {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("<withheld>")
    }
}

fn withheld(secret: &str) -> Option<Withheld> {
    (!secret.is_empty()).then_some(Withheld)
}

impl fmt::Debug for Online {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let Self {
            enabled,
            explore_disabled,
            suggestion_algorithm,
            after_scan,
            enrich_on_metered,
            musicbrainz_mirror,
            musicbrainz_replication_token,
            offer_musicbrainz_copy,
            download_on_metered,
            studies,
            lyrics,
            new_releases,
            new_releases_favourites_only,
            acoustid_key,
            audd_token,
            listenbrainz_token,
            lastfm_key,
            lastfm_secret,
            lastfm_session,
            subsonic,
            subsonic_user,
            subsonic_password,
            jellyfin,
            jellyfin_user,
            jellyfin_password,
            jellyfin_token,
            jellyfin_user_id,
            jellyfin_device,
            tidal_client_id,
            tidal_client_secret,
            tidal_refresh_token,
            apple_music_session,
            spotify_client_id,
            spotify_refresh_token,
            hifi_api,
            hifi_secret,
            torbox_key,
            monochrome,
            hosted_services,
            youtube_music,
            youtube_music_cookies,
            yt_dlp,
            youtube_music_keep_order,
            backends,
            provider_order,
            search_order,
        } = self;

        f.debug_struct(stringify!(Online))
            .field("enabled", enabled)
            .field("explore_disabled", explore_disabled)
            .field("suggestion_algorithm", suggestion_algorithm)
            .field("after_scan", after_scan)
            .field("enrich_on_metered", enrich_on_metered)
            .field("musicbrainz_mirror", musicbrainz_mirror)
            .field(
                "musicbrainz_replication_token",
                &withheld(musicbrainz_replication_token),
            )
            .field("offer_musicbrainz_copy", offer_musicbrainz_copy)
            .field("download_on_metered", download_on_metered)
            .field("studies", studies)
            .field("lyrics", lyrics)
            .field("new_releases", new_releases)
            .field("new_releases_favourites_only", new_releases_favourites_only)
            .field("acoustid_key", &withheld(acoustid_key))
            .field("audd_token", &withheld(audd_token))
            .field("listenbrainz_token", &withheld(listenbrainz_token))
            .field("lastfm_key", &withheld(lastfm_key))
            .field("lastfm_secret", &withheld(lastfm_secret))
            .field("lastfm_session", &withheld(lastfm_session))
            .field("subsonic", subsonic)
            .field("subsonic_user", subsonic_user)
            .field("subsonic_password", &withheld(subsonic_password))
            .field("jellyfin", jellyfin)
            .field("jellyfin_user", jellyfin_user)
            .field("jellyfin_password", &withheld(jellyfin_password))
            .field("jellyfin_token", &withheld(jellyfin_token))
            .field("jellyfin_user_id", jellyfin_user_id)
            .field("jellyfin_device", jellyfin_device)
            .field("tidal_client_id", tidal_client_id)
            .field("tidal_client_secret", &withheld(tidal_client_secret))
            .field("tidal_refresh_token", &withheld(tidal_refresh_token))
            .field("apple_music_session", apple_music_session)
            .field("spotify_client_id", spotify_client_id)
            .field("spotify_refresh_token", &withheld(spotify_refresh_token))
            .field("hifi_api", hifi_api)
            .field("hifi_secret", &withheld(hifi_secret))
            .field("torbox_key", &withheld(torbox_key))
            .field("monochrome", monochrome)
            .field("hosted_services", hosted_services)
            .field("youtube_music", youtube_music)
            .field("youtube_music_cookies", &withheld(youtube_music_cookies))
            .field("yt_dlp", yt_dlp)
            .field("youtube_music_keep_order", youtube_music_keep_order)
            .field("backends", backends)
            .field("provider_order", provider_order)
            .field("search_order", search_order)
            .finish()
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Supplying<'a> {
    pub inbox: Option<&'a Path>,
    pub online: &'a Online,
    pub asking: Asking,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Asking {
    #[default]
    EveryProvider,
    TheInboxAlone,
}

pub type Registering = Arc<dyn Fn(&Supplying<'_>) -> Providers + Send + Sync>;

pub type Unkept = Arc<dyn Fn() -> bool + Send + Sync>;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum YoutubeMusicConnection {
    Premium,
    SignedInWithoutPremium,
    NotSignedIn,
    ToolMissing,
    CheckSongGone,
    CouldNotCheck,
}

pub type ChecksYoutubeMusic = Arc<dyn Fn(&Online) -> Option<YoutubeMusicConnection> + Send + Sync>;

#[derive(Clone, PartialEq, Eq)]
pub struct JellyfinSession {
    pub token: String,
    pub user_id: String,
    pub device: String,
    pub name: String,
}

impl fmt::Debug for JellyfinSession {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct(stringify!(JellyfinSession))
            .field("token", &"<withheld>")
            .field("user_id", &self.user_id)
            .field("device", &self.device)
            .field("name", &self.name)
            .finish()
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum JellyfinBegun {
    Code(String),
    Off,
    Failed,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum JellyfinSignIn {
    SignedIn(JellyfinSession),
    Lapsed,
    Denied,
    Stopped,
    Failed,
}

pub trait SignsInToJellyfin: Send + Sync {
    fn begun(&self, address: &str) -> JellyfinBegun;

    fn approved(&self, code: &str, stopped: &AtomicBool) -> JellyfinSignIn;

    fn logged_out(&self, address: &str, session: &JellyfinSession);
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AppleMusicCode {
    ToTrustedDevices,
    Texted(Option<String>),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AppleMusicRefusal {
    WrongPassword,
    WrongCode,
    Locked,
    Busy,
    Unreached,
    NotKept,
    Failed,
}

impl AppleMusicRefusal {
    #[must_use]
    pub const fn leaves_the_code_standing(self) -> bool {
        matches!(self, Self::WrongCode | Self::Busy | Self::Unreached)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AppleMusicAnswer {
    SignedIn { session: String },
    CodeSent(AppleMusicCode),
    Refused(AppleMusicRefusal),
}

pub trait SignsInToAppleMusic: Send + Sync {
    fn begun(&self, apple_id: &str, password: &str) -> AppleMusicAnswer;

    fn texted(&self) -> AppleMusicAnswer;

    fn verified(&self, code: &str) -> AppleMusicAnswer;

    fn gave_up(&self);

    fn signed_out(&self, session: &str) -> bool;
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum YoutubeMusicSignIn {
    SignedIn { cookies: String },
    Closed,
    ProgramMissing,
    Failed,
}

pub trait SignsInToYoutubeMusic: Send + Sync {
    fn is_offered(&self) -> bool;

    fn sign_in(&self) -> YoutubeMusicSignIn;

    fn sign_out(&self) -> bool;

    fn names_the_window_jar(&self, cookies: &str) -> bool;
}

#[derive(Clone)]
pub struct Sourcing {
    pub inbox: Option<PathBuf>,
    pub register: Registering,
    pub unkept: Unkept,
}

impl Sourcing {
    pub(crate) fn unkept_notice(&self) -> Option<Notice> {
        (self.unkept)()
            .then(|| Notice::Trouble(words::settings_file::tidal_token_not_kept().to_owned()))
    }

    pub fn providers(&self, online: &Online, asking: Asking) -> Providers {
        (self.register)(&Supplying {
            inbox: self.inbox.as_deref(),
            online,
            asking,
        })
    }
}

impl Default for Sourcing {
    fn default() -> Self {
        Self {
            inbox: None,
            register: Arc::new(|_| Providers::none()),
            unkept: Arc::new(|| false),
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Measurers {
    pub fallback: Option<String>,
    pub by_sink: BTreeMap<NodeName, String>,
}

impl Measurers {
    pub fn carried_to(&self, sinks: &[SinkInfo]) -> Vec<Carry> {
        carried_to_the_names_of(|name| self.by_sink.contains_key(name), sinks)
    }

    pub fn for_sink(&self, sink: Option<&NodeName>) -> Option<&str> {
        sink.and_then(|sink| self.by_sink.get(sink))
            .or(self.fallback.as_ref())
            .map(String::as_str)
    }

    pub fn of_the_device(&self, sink: &NodeName) -> Option<&str> {
        self.by_sink.get(sink).map(String::as_str)
    }

    pub fn is_empty(&self) -> bool {
        self.fallback.is_none() && self.by_sink.is_empty()
    }

    pub fn prefer_for_every_device(&mut self, measurer: Option<String>) {
        self.fallback = measurer;
    }

    pub fn prefer_for(&mut self, sink: NodeName, measurer: Option<String>) {
        match measurer {
            Some(measurer) => {
                self.by_sink.insert(sink, measurer);
            }

            None => {
                self.by_sink.remove(&sink);
            }
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Bindings {
    pub enabled: bool,
    pub fallback: Option<Binding>,
    pub by_sink: Vec<(NodeName, Binding)>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Carry {
    pub from: NodeName,
    pub to: NodeName,
}

fn carried_to_the_names_of(held: impl Fn(&NodeName) -> bool, sinks: &[SinkInfo]) -> Vec<Carry> {
    sinks
        .iter()
        .filter(|sink| !held(&sink.name))
        .filter_map(|sink| {
            sink.aliases
                .iter()
                .find(|alias| held(alias))
                .map(|alias| Carry {
                    from: alias.clone(),
                    to: sink.name.clone(),
                })
        })
        .collect()
}

impl Bindings {
    pub fn carried_to(&self, sinks: &[SinkInfo]) -> Vec<Carry> {
        carried_to_the_names_of(|name| self.of_the_device(name).is_some(), sinks)
    }

    fn of_the_device(&self, sink: &NodeName) -> Option<&Binding> {
        self.by_sink
            .iter()
            .find(|(held, _)| held == sink)
            .map(|(_, binding)| binding)
    }

    pub fn bound_to(&self, sink: Option<&NodeName>) -> Option<Curve> {
        let own = sink
            .and_then(|sink| {
                self.of_the_device(sink)
                    .map(|binding| (Some(sink), binding))
            })
            .or_else(|| self.fallback.as_ref().map(|binding| (None, binding)));
        own.map(|(owner, binding)| Curve::of(owner, binding))
    }

    pub fn named(&self, sink: Option<&NodeName>) -> Option<&Binding> {
        match sink {
            Some(sink) => self.of_the_device(sink),
            None => self.fallback.as_ref(),
        }
    }

    pub fn curves(&self) -> impl Iterator<Item = Curve> + '_ {
        self.by_sink
            .iter()
            .map(|(sink, binding)| Curve::of(Some(sink), binding))
            .chain(self.fallback.iter().map(|binding| Curve::of(None, binding)))
    }

    pub fn bind(&mut self, sink: Option<&NodeName>, binding: Option<Binding>) {
        match sink {
            Some(sink) => {
                self.by_sink.retain(|(held, _)| held != sink);

                if let Some(binding) = binding {
                    self.by_sink.push((sink.clone(), binding));
                }

                self.by_sink.sort_by(|one, other| one.0.cmp(&other.0));
            }

            None => self.fallback = binding,
        }
    }

    pub fn binds_anything(&self) -> bool {
        self.fallback.is_some() || !self.by_sink.is_empty()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WindowButtons {
    pub minimise: bool,
    pub maximise: bool,
}

impl WindowButtons {
    pub const SHOWN: Self = Self {
        minimise: true,
        maximise: true,
    };
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Tabs {
    pub suggestions: bool,
    pub missing: bool,
    pub counts: bool,
}

impl Tabs {
    pub const AS_BUILT: Self = Self {
        suggestions: true,
        missing: false,
        counts: false,
    };
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Places {
    pub config: PathBuf,
    pub library: PathBuf,
    pub equaliser: PathBuf,
}

pub struct Stored {
    pub settings: Arc<dyn Settings>,
    pub caret: CaretBlink,
    pub places: Places,
    pub resume: bool,
    pub history_kept: HistoryKept,
    pub organise_as: String,
    pub recompress_to: Ceiling,
    pub notify: Arc<AtomicBool>,
    pub by_sound: Arc<AtomicBool>,
    pub lyrics_by_the_locale: Arc<AtomicBool>,
    pub flac_above_96k_for: BTreeSet<NodeName>,
    pub formats_learnt_for: Learnt,
    pub convolution: Option<PathBuf>,
    pub setups: crate::SetupsHeld,
    pub speaker_angle: SpeakerAngle,
    pub speaker_elevation: SpeakerElevation,
    pub head_yaw: HeadYaw,
    pub music_folder: Option<PathBuf>,
    pub file_dropped: bool,
    pub organise_new_songs: bool,
    pub window_buttons: WindowButtons,
    pub scroll_volume: bool,
    pub mouse_navigation: bool,
    pub reduced_motion: bool,
    pub scrollbars: ScrollbarMode,
    pub language: LanguageChoice,
    pub region: RegionChoice,
    pub spectral: Spectral,
    pub tabs: Tabs,
    pub remember_tab: bool,
    pub last_tab: Option<crate::Pane>,
    pub artists_drawn: ArtistsDrawn,
    pub other_devices_folded: bool,
    pub sidebar: Sidebar,
    pub remember_window_size: bool,
    pub window_size: Option<WindowSize>,
    pub remember_settings_category: bool,
    pub last_settings_category: SettingsCategory,
    pub presence: Presence,
    pub present: Arc<dyn Present>,
    pub renderers: Option<Arc<dyn Renderers>>,
    pub catalog_shared: Option<Arc<dyn CatalogShared>>,
    pub synchronised: Synchronised,
    pub syncing: Option<Arc<dyn Syncing>>,
    pub together: Option<Arc<dyn crate::Together>>,
    pub reads_as_a_code: Option<fn(&str) -> bool>,
    pub launcher: Arc<dyn Launcher>,
    pub updates: Option<Arc<dyn Updates>>,
    pub check_for_updates: bool,
    pub update_dismissed: Option<String>,
    pub wrapped_reminded: Option<i64>,
    pub welcome: bool,
    pub keys: crate::Rebinding,
}

#[derive(Clone, Debug)]
pub struct CaretBlink {
    half: Arc<AtomicU64>,
}

const STEADY: u64 = 0;
const HALF_A_BLINK_AS_BUILT: Duration = Duration::from_millis(500);

impl CaretBlink {
    pub fn as_built() -> Self {
        Self {
            half: Arc::new(AtomicU64::new(millis(HALF_A_BLINK_AS_BUILT))),
        }
    }

    pub fn steady(&self) {
        self.half.store(STEADY, Ordering::Relaxed);
    }

    pub fn every(&self, half: Duration) {
        self.half.store(millis(half).max(1), Ordering::Relaxed);
    }

    pub(crate) fn half(&self) -> Option<Duration> {
        match self.half.load(Ordering::Relaxed) {
            STEADY => None,
            half => Some(Duration::from_millis(half)),
        }
    }
}

fn millis(duration: Duration) -> u64 {
    u64::try_from(duration.as_millis()).unwrap_or(u64::MAX)
}

pub trait Present: Send + Sync {
    fn follow(&self, presence: &Presence);
}

pub trait CatalogShared: Send + Sync {
    fn shared(&self) -> bool;
    fn share(&self, on: bool);
    fn name(&self) -> String;
    fn rename(&self, typed: &str);
}

pub trait Renderers: Send + Sync {
    fn looking(&self) -> bool;
    fn look(&self, on: bool);
    fn vouch(&self, renderers: &BTreeSet<NodeName>);
    fn learn(&self, sink: &NodeName) -> std::result::Result<Learning, Unlearnt>;
    fn teach(&self, learnt: &Learnt);
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Synchronised {
    pub enabled: bool,
    pub nearby_only: bool,
    pub server: String,
    pub device: String,
    pub shared_name: String,
    pub songs: SyncedSongs,
    pub control: RemoteTrust,
    pub takes_deletions: bool,
}

impl Default for Synchronised {
    fn default() -> Self {
        Self {
            enabled: true,
            nearby_only: false,
            server: String::new(),
            device: String::new(),
            shared_name: String::new(),
            songs: SyncedSongs::default(),
            control: RemoteTrust::default(),
            takes_deletions: Switch::SyncDeletionsFromOthers.on_unless_said(),
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SyncStanding {
    #[default]
    Waiting,
    Connecting,
    Connected,
    Unreachable,
    Refused,
    Nearby,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SyncedPlatform {
    Linux,
    Android,
    Ios,
    Windows,
    MacOs,
    Other,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SyncedDevice {
    pub id: String,
    pub name: String,
    pub platform: SyncedPlatform,
    pub online: bool,
    pub nearby: bool,
    pub this: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SyncShown {
    pub standing: SyncStanding,
    pub code: String,
    pub link: String,
    pub devices: Vec<SyncedDevice>,
    pub moving: usize,
    pub downloading: usize,
    pub waiting: usize,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HandedOff {
    pub id: String,
    pub device: String,
    pub songs: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RemoteKey {
    Toggle,
    Next,
    Previous,
    Volume(u16),
    Seek(Duration),
    Jump(usize),
    Move { from: usize, to: usize },
    Remove(usize),
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RemoteRowShown {
    pub title: String,
    pub artist: String,
    pub length: Option<Duration>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RemoteZoneShown {
    pub zone: u32,
    pub name: String,
    pub song: Option<String>,
    pub sounding: bool,
    pub position: Duration,
    pub length: Option<Duration>,
    pub volume: u16,
    pub playing: Option<usize>,
    pub queue_length: usize,
    pub first_row: usize,
    pub queue_revision: Option<u64>,
    pub rows: Vec<RemoteRowShown>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum RemoteShown {
    #[default]
    Waiting,
    Zones(Vec<RemoteZoneShown>),
    Expired(Vec<RemoteZoneShown>),
    Refused,
}

#[derive(Clone, Debug, Default)]
pub struct Continuing {
    pub cuts: Vec<Cut>,
    pub at: Frames,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Newer {
    pub version: String,
    pub page: String,
}

pub trait Updates: Send + Sync {
    fn newer(&self, reaching: bool) -> Option<Newer>;
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MirrorStep {
    Waiting,
    Downloading,
    Verifying,
    Reading,
    Indexing,
    Placing,
    Writing,
    Settling,
}

impl MirrorStep {
    pub const TAKEN: [Self; 7] = [
        Self::Downloading,
        Self::Verifying,
        Self::Reading,
        Self::Indexing,
        Self::Placing,
        Self::Writing,
        Self::Settling,
    ];

    pub const fn counts_bytes(self) -> bool {
        matches!(self, Self::Downloading | Self::Verifying | Self::Reading)
    }

    pub fn place(self) -> usize {
        Self::TAKEN
            .iter()
            .position(|taken| *taken == self)
            .unwrap_or(0)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MirrorFollows {
    TheChanges,
    NoToken,
    NoTables,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MirrorFollowed {
    pub packet: u64,
    pub at: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UpdateStep {
    Asking,
    Applying,
    Rewriting,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct UpdateStanding {
    pub step: UpdateStep,
    pub packet: u64,
    pub newest: Option<u64>,
    pub applied: u64,
    pub due: Option<u64>,
    pub done: Option<(u64, u64)>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UpdateUnmade {
    Busy,
    OnlineOff,
    NoToken,
    MalformedToken,
    TokenRefused,
    NoCopy,
    NoTables,
    NewSchema,
    Unreachable,
    Unapplied,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MirrorTold {
    Absent,
    Building {
        step: MirrorStep,
        done: Option<(u64, u64)>,
        held: bool,
    },
    Updating(UpdateStanding),
    Held {
        dump: String,
        bytes: u64,
        followed: Option<MirrorFollowed>,
        follows: MirrorFollows,
        offered: bool,
        unmade: Option<UpdateUnmade>,
    },
    Stopped,
    Failed {
        why: String,
        held: bool,
    },
}

impl MirrorTold {
    pub const fn holds_a_copy(&self) -> bool {
        match self {
            Self::Absent | Self::Stopped => false,
            Self::Updating(_) | Self::Held { .. } => true,
            Self::Building { held, .. } | Self::Failed { held, .. } => *held,
        }
    }
}

pub trait Mirroring: Send + Sync {
    fn told(&self) -> MirrorTold;

    fn build(&self);

    fn cancel(&self);

    fn update(&self);

    fn stop_updating(&self);

    fn remove(&self);
}

pub trait Syncing: Send + Sync {
    fn shown(&self) -> SyncShown;

    fn force(&self);

    fn forget(&self, device: &str) -> bool;

    fn missing_from(&self, playlist: PlaylistId) -> usize;

    fn fetch_missing(&self, playlist: PlaylistId, from: &str);

    fn keeps_songs_of(&self, playlist: PlaylistId) -> bool;

    fn keep_songs_of(&self, playlist: PlaylistId, keep: bool);

    fn handed_off(&self) -> Vec<HandedOff>;

    fn continue_from(&self, id: &str) -> Continuing;

    fn watch(&self, _device: &str) -> RemoteShown {
        RemoteShown::Refused
    }

    fn unwatch(&self, _device: &str) {}

    fn press(&self, _device: &str, _zone: u32, _key: RemoteKey, _drawn: Option<u64>) -> bool {
        false
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum SettingChange {
    Store(Setting),
    Forget(ConfigKey),
}

impl SettingChange {
    pub fn key(&self) -> ConfigKey {
        match self {
            Self::Store(setting) => setting.key(),
            Self::Forget(key) => *key,
        }
    }
}

pub trait Settings: Send + Sync {
    fn apply(&self, changes: &[SettingChange]) -> Result<()>;
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Ephemeral;

impl Settings for Ephemeral {
    fn apply(&self, _changes: &[SettingChange]) -> Result<()> {
        Ok(())
    }
}

const SETTINGS_WRITER_THREAD: &str = "resonate-settings";

struct Batch {
    changes: Vec<SettingChange>,
    landed: Option<oneshot::Sender<Result<()>>>,
}

impl Batch {
    fn written_by(self, settings: &dyn Settings) {
        let written = settings.apply(&self.changes);
        match self.landed {
            Some(landed) => {
                let _ = landed.send(written);
            }

            None => {
                if let Err(error) = written {
                    tracing::error!(%error, "the settings changed at the close could not be saved");
                }
            }
        }
    }
}

pub(crate) struct SettingsWriter {
    settings: Arc<dyn Settings>,
    pending: Vec<SettingChange>,
    writing: bool,
    sent: Option<Sender<Batch>>,
    worker: Option<JoinHandle<()>>,
}

impl SettingsWriter {
    pub(crate) fn over(settings: Arc<dyn Settings>) -> Self {
        let (sent, heard) = crossbeam_channel::unbounded::<Batch>();
        let writing = Arc::clone(&settings);

        let worker = thread::Builder::new()
            .name(SETTINGS_WRITER_THREAD.to_owned())
            .spawn(move || {
                for batch in heard {
                    batch.written_by(writing.as_ref());
                }
            })
            .inspect_err(|error| {
                tracing::warn!(%error, "no thread writes the settings, so the window writes them itself");
            })
            .ok();

        Self {
            settings,
            pending: Vec::new(),
            writing: false,
            sent: worker.is_some().then_some(sent),
            worker,
        }
    }

    #[cfg(test)]
    pub(crate) fn in_place(settings: Arc<dyn Settings>) -> Self {
        Self {
            settings,
            pending: Vec::new(),
            writing: false,
            sent: None,
            worker: None,
        }
    }

    pub(crate) fn change(&mut self, change: SettingChange) {
        self.pending.push(change);
    }

    pub(crate) fn next_batch(&mut self) -> Option<oneshot::Receiver<Result<()>>> {
        if self.writing || self.pending.is_empty() {
            return None;
        }

        let (landed, heard) = oneshot::channel();
        let batch = Batch {
            changes: mem::take(&mut self.pending),
            landed: Some(landed),
        };
        let unsent = match &self.sent {
            Some(sent) => sent.send(batch).err().map(|unsent| unsent.0),
            None => Some(batch),
        };

        if let Some(batch) = unsent {
            batch.written_by(self.settings.as_ref());
        }

        self.writing = true;
        Some(heard)
    }

    pub(crate) const fn landed(&mut self) {
        self.writing = false;
    }
}

impl Drop for SettingsWriter {
    fn drop(&mut self) {
        let changes = mem::take(&mut self.pending);
        let batch = (!changes.is_empty()).then_some(Batch {
            changes,
            landed: None,
        });
        let unsent = match (self.sent.take(), batch) {
            (Some(sent), Some(batch)) => sent.send(batch).err().map(|unsent| unsent.0),
            (None, batch) => batch,
            (Some(_), None) => None,
        };

        if let Some(batch) = unsent {
            batch.written_by(self.settings.as_ref());
        }

        if let Some(worker) = self.worker.take()
            && worker.join().is_err()
        {
            tracing::error!("the thread writing the settings panicked");
        }
    }
}

#[cfg(test)]
mod tests {
    use resonate_eq::ProfileName;

    use super::*;

    macro_rules! a_remembered_page_opens {
        ($($test:ident: $spelt:literal => $category:ident),+ $(,)?) => {
            $(
                #[test]
                fn $test() {
                    assert_eq!(
                        SettingsCategory::parse($spelt),
                        Some(SettingsCategory::$category)
                    );
                }
            )+
        };
    }

    a_remembered_page_opens! {
        a_remembered_output_page_opens_output: "output" => Output,
        a_remembered_processing_page_opens_processing: "processing" => Processing,
        a_remembered_equaliser_page_opens_the_equaliser: "equaliser" => Equaliser,
        a_remembered_library_page_opens_the_library: "library" => Library,
        a_remembered_filters_page_opens_the_filters: "filters" => Filters,
        a_remembered_enrichment_page_opens_the_library_that_now_holds_it: "enrichment" => Library,
        a_remembered_accounts_page_opens_the_accounts: "accounts" => Accounts,
        a_remembered_online_page_opens_online: "online" => Online,
        a_remembered_recognition_page_opens_recognition: "recognition" => Recognition,
        a_remembered_scrobbling_page_opens_the_accounts_that_now_hold_it: "scrobbling" => Accounts,
        a_remembered_sync_page_opens_sync: "sync" => Sync,
        a_remembered_desktop_page_opens_the_desktop: "desktop" => Desktop,
        a_remembered_appearance_page_opens_the_appearance: "appearance" => Appearance,
        a_remembered_about_page_opens_about: "about" => About,
    }

    #[test]
    fn every_category_reads_back_as_it_is_written_and_nothing_else_reads() {
        for category in SettingsCategory::ALL {
            assert_eq!(SettingsCategory::parse(category.as_str()), Some(category));
        }

        assert_eq!(SettingsCategory::parse("Output"), None);
        assert_eq!(SettingsCategory::parse("scrobble"), None);
    }

    fn kept(name: &str) -> Binding {
        Binding::Profile(ProfileName::new(name).expect("a usable name"))
    }

    fn sink_answering_to(name: &str, aliases: &[&str]) -> SinkInfo {
        SinkInfo {
            id: resonate_engine::SinkId::new(1),
            name: NodeName::new(name),
            aliases: aliases.iter().map(|alias| NodeName::new(*alias)).collect(),
            description: String::new(),
            is_default: false,
            is_hardware: true,
            port: None,
            profile: None,
            formats: Vec::new(),
            allowed_rates: Vec::new(),
            current_rate: None,
        }
    }

    #[test]
    fn a_binding_held_under_an_alias_is_carried_to_the_sinks_name_unless_the_name_holds_one() {
        let address = NodeName::new("cast:at-192-168-1-20-8009");
        let id = NodeName::new("cast:abc123");

        let sinks = [sink_answering_to(id.as_str(), &[address.as_str()])];
        let mut bindings = Bindings::default();

        bindings.bind(Some(&address), Some(kept("HD 650")));

        assert_eq!(
            bindings.carried_to(&sinks),
            vec![Carry {
                from: address.clone(),
                to: id.clone()
            }]
        );

        bindings.bind(Some(&id), Some(Binding::Own));

        assert_eq!(bindings.carried_to(&sinks), Vec::new());

        let apart = [sink_answering_to("alsa_output.dac", &[])];

        assert_eq!(Bindings::default().carried_to(&apart), Vec::new());
    }

    #[test]
    fn a_measurer_held_under_an_alias_is_carried_to_the_sinks_name() {
        let address = NodeName::new("cast:at-192-168-1-20-8009");
        let id = NodeName::new("cast:abc123");

        let sinks = [sink_answering_to(id.as_str(), &[address.as_str()])];
        let mut measurers = Measurers::default();

        measurers.prefer_for(address.clone(), Some("crinacle".to_owned()));

        assert_eq!(
            measurers.carried_to(&sinks),
            vec![Carry {
                from: address,
                to: id
            }]
        );
    }

    #[test]
    fn a_rotated_token_that_could_not_be_kept_is_told_once_to_the_listener() {
        let left = Arc::new(AtomicBool::new(true));
        let sourcing = Sourcing {
            unkept: Arc::new({
                let left = Arc::clone(&left);
                move || left.swap(false, Ordering::Relaxed)
            }),
            ..Sourcing::default()
        };

        assert!(matches!(sourcing.unkept_notice(), Some(Notice::Trouble(_))));
        assert_eq!(sourcing.unkept_notice(), None);
        assert_eq!(Sourcing::default().unkept_notice(), None);
    }

    #[test]
    fn the_online_settings_print_no_secret() {
        let online = Online {
            subsonic_user: "listener".to_owned(),
            subsonic_password: "subsonic-sesame".to_owned(),
            jellyfin_password: "jellyfin-sesame".to_owned(),
            torbox_key: "torbox-sesame".to_owned(),
            tidal_client_secret: "tidal-hush".to_owned(),
            tidal_refresh_token: "tidal-sesame".to_owned(),
            spotify_refresh_token: "spotify-sesame".to_owned(),
            lastfm_secret: "lastfm-hush".to_owned(),
            lastfm_session: "lastfm-sesame".to_owned(),
            listenbrainz_token: "listenbrainz-sesame".to_owned(),
            ..Online::default()
        };
        let supplying = Supplying {
            inbox: None,
            online: &online,
            asking: Asking::EveryProvider,
        };

        let printed = format!("{supplying:?}");

        assert!(printed.contains("listener"));
        assert!(printed.contains("<withheld>"));

        for secret in [
            "subsonic-sesame",
            "jellyfin-sesame",
            "torbox-sesame",
            "tidal-hush",
            "tidal-sesame",
            "spotify-sesame",
            "lastfm-hush",
            "lastfm-sesame",
            "listenbrainz-sesame",
        ] {
            assert!(!printed.contains(secret), "{secret} was printed");
        }
    }

    #[test]
    fn a_device_given_its_own_curve_is_shown_its_own_and_every_other_the_fallbacks() {
        let headphones = NodeName::new("bluez_output.headphones");
        let speakers = NodeName::new("alsa_output.speakers");
        let mut bindings = Bindings::default();

        assert_eq!(bindings.bound_to(Some(&headphones)), None);

        bindings.bind(Some(&headphones), Some(Binding::Own));
        bindings.bind(None, Some(Binding::Own));

        assert_eq!(
            bindings.bound_to(Some(&headphones)),
            Some(Curve::Own(Some(headphones.clone())))
        );
        assert_eq!(bindings.bound_to(Some(&speakers)), Some(Curve::Own(None)));
        assert_eq!(bindings.bound_to(None), Some(Curve::Own(None)));

        bindings.bind(Some(&speakers), Some(kept("HD 650")));

        assert_eq!(
            bindings.bound_to(Some(&speakers)),
            Some(Curve::Kept(
                ProfileName::new("HD 650").expect("a usable name")
            ))
        );
        assert_eq!(bindings.named(Some(&headphones)), Some(&Binding::Own));

        let curves: Vec<Curve> = bindings.curves().collect();

        assert_eq!(curves.len(), 3);
        assert!(curves.contains(&Curve::Own(Some(headphones.clone()))));
        assert!(curves.contains(&Curve::Own(None)));

        bindings.bind(Some(&headphones), None);

        assert_eq!(bindings.bound_to(Some(&headphones)), Some(Curve::Own(None)));
    }
}
