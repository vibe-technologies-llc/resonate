use resonate_library::{SearchOrder, SearchSource, ServiceKind};

use crate::{ResonateApp, icons::Icon, views::settings::Group, words};

#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq)]
pub(crate) enum Account {
    Tidal,
    AppleMusic,
    MediaServer,
    YoutubeMusic,
    Spotify,
    Scrobbling,
    Devices,
}

fn given(text: &str) -> bool {
    !text.trim().is_empty()
}

impl Account {
    pub(crate) const ALL: [Self; 7] = [
        Self::Tidal,
        Self::AppleMusic,
        Self::MediaServer,
        Self::YoutubeMusic,
        Self::Spotify,
        Self::Scrobbling,
        Self::Devices,
    ];

    pub(crate) fn offered_in(app: &ResonateApp) -> Vec<Self> {
        Self::ALL
            .into_iter()
            .filter(|account| account.is_offered_in(app))
            .collect()
    }

    pub(crate) const fn needs_the_network(self) -> bool {
        !matches!(self, Self::Devices)
    }

    pub(crate) fn is_offered_in(self, app: &ResonateApp) -> bool {
        let reachable = app.online.enabled || !self.needs_the_network();
        let built = match self {
            Self::Tidal => app.signs_in.is_some(),
            Self::AppleMusic => app.signs_in_to_apple_music.is_some(),
            Self::MediaServer => app.signs_in_to_jellyfin.is_some(),
            Self::YoutubeMusic => app.signs_in_to_youtube_music.is_some(),
            Self::Spotify => app.spotify.is_some(),
            Self::Scrobbling => app.scrobblers.is_some(),
            Self::Devices => app.syncing.is_some(),
        };

        reachable && built
    }

    pub(crate) fn is_linked_in(self, app: &ResonateApp) -> bool {
        let online = &app.online;

        match self {
            Self::Tidal => given(&online.tidal_refresh_token),
            Self::AppleMusic => given(&online.apple_music_session),

            Self::MediaServer => {
                given(&online.jellyfin_token)
                    || (given(&online.subsonic) && given(&online.subsonic_user))
            }

            Self::YoutubeMusic => online.youtube_music && given(&online.youtube_music_cookies),
            Self::Spotify => given(&online.spotify_refresh_token),
            Self::Scrobbling => given(&online.lastfm_session) || given(&online.listenbrainz_token),
            Self::Devices => app.synchronised.enabled,
        }
    }

    pub(crate) const fn services(self) -> &'static [ServiceKind] {
        match self {
            Self::Tidal => &[ServiceKind::Tidal],
            Self::AppleMusic => &[ServiceKind::AppleMusic],
            Self::MediaServer => &[ServiceKind::Jellyfin, ServiceKind::Subsonic],
            Self::YoutubeMusic => &[ServiceKind::YoutubeMusic],
            Self::Spotify | Self::Scrobbling | Self::Devices => &[],
        }
    }

    pub(crate) fn mains_offered_in(app: &ResonateApp) -> Vec<Self> {
        Self::offered_in(app)
            .into_iter()
            .filter(|account| !account.services().is_empty())
            .collect()
    }

    pub(crate) fn leading(order: &SearchOrder) -> Option<Self> {
        let SearchSource::Service(led_by) = *order.sources().first()? else {
            return None;
        };

        Self::ALL
            .into_iter()
            .find(|account| account.services().contains(&led_by))
    }

    fn services_linked_in(self, app: &ResonateApp) -> Vec<ServiceKind> {
        if !self.is_linked_in(app) {
            return Vec::new();
        }

        let reached = app.online.services();

        self.services()
            .iter()
            .copied()
            .filter(|service| reached.iter().any(|reached| reached.kind() == *service))
            .collect()
    }

    pub(crate) fn led_by_this_in(self, app: &ResonateApp) -> Option<SearchOrder> {
        let main = *self.services_linked_in(app).first()?;
        let linked: Vec<ServiceKind> = [self]
            .into_iter()
            .chain(Self::mains_offered_in(app))
            .flat_map(|account| account.services_linked_in(app))
            .collect();

        Some(SearchOrder::led_by(main, &linked))
    }

    pub(crate) const fn groups(self) -> &'static [Group] {
        match self {
            Self::Tidal => &[Group::Tidal],
            Self::AppleMusic => &[Group::AppleMusic],
            Self::MediaServer => &[Group::Jellyfin, Group::Subsonic],
            Self::YoutubeMusic => &[Group::YoutubeMusic],
            Self::Spotify => &[Group::Spotify],
            Self::Scrobbling => &[Group::Lastfm, Group::Submitting],
            Self::Devices => &[Group::Pairing],
        }
    }

    pub(crate) fn name(self) -> &'static str {
        match self {
            Self::Tidal => words::welcome::account_tidal(),
            Self::AppleMusic => words::welcome::account_apple_music(),
            Self::MediaServer => words::welcome::account_media_server(),
            Self::YoutubeMusic => words::welcome::account_youtube_music(),
            Self::Spotify => words::welcome::account_spotify(),
            Self::Scrobbling => words::welcome::account_scrobbling(),
            Self::Devices => words::welcome::account_devices(),
        }
    }

    pub(crate) fn about(self) -> &'static str {
        match self {
            Self::Tidal => words::welcome::account_tidal_about(),
            Self::AppleMusic => words::welcome::account_apple_music_about(),
            Self::MediaServer => words::welcome::account_media_server_about(),
            Self::YoutubeMusic => words::welcome::account_youtube_music_about(),
            Self::Spotify => words::welcome::account_spotify_about(),
            Self::Scrobbling => words::welcome::account_scrobbling_about(),
            Self::Devices => words::welcome::account_devices_about(),
        }
    }

    pub(crate) fn linked_said(self) -> &'static str {
        match self {
            Self::Devices => words::welcome::syncing_on(),
            Self::Tidal
            | Self::AppleMusic
            | Self::MediaServer
            | Self::YoutubeMusic
            | Self::Spotify
            | Self::Scrobbling => words::welcome::signed_in(),
        }
    }

    pub(crate) const fn icon(self) -> Icon {
        match self {
            Self::Tidal => Icon::Globe,
            Self::AppleMusic => Icon::Tracks,
            Self::MediaServer => Icon::Server,
            Self::YoutubeMusic => Icon::Play,
            Self::Spotify => Icon::Playlists,
            Self::Scrobbling => Icon::History,
            Self::Devices => Icon::Sync,
        }
    }

    pub(crate) const fn key(self) -> &'static str {
        match self {
            Self::Tidal => "tidal",
            Self::AppleMusic => "apple-music",
            Self::MediaServer => "media-server",
            Self::YoutubeMusic => "youtube-music",
            Self::Spotify => "spotify",
            Self::Scrobbling => "scrobbling",
            Self::Devices => "devices",
        }
    }
}
