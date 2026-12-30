use std::fmt;

use resonate_providers::{Id, Named};

pub const SCHEME: &str = "spotify";

const OPEN_HOST: &str = "https://open.spotify.com/";
const ID_LENGTH: usize = 22;
const EPISODE_PREFIX: &str = "episode:";
const SHOW_PREFIX: &str = "show:";
const PLAYLIST_PREFIX: &str = "playlist:";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Track,
    Episode,
    Album,
    Show,
    Artist,
    Playlist,
}

impl Kind {
    const ALL: [Self; 6] = [
        Self::Track,
        Self::Episode,
        Self::Album,
        Self::Show,
        Self::Artist,
        Self::Playlist,
    ];

    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Track => "track",
            Self::Episode => "episode",
            Self::Album => "album",
            Self::Show => "show",
            Self::Artist => "artist",
            Self::Playlist => "playlist",
        }
    }

    fn named(text: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|kind| kind.as_str() == text)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SpotifyUri {
    pub kind: Kind,
    pub id: Box<str>,
}

impl SpotifyUri {
    #[must_use]
    pub fn parse(text: &str) -> Option<Self> {
        let text = text.trim();

        if let Some(rest) = text.strip_prefix(OPEN_HOST) {
            let path = rest.split(['?', '#']).next()?;
            let (kind, id) = path.split_once('/')?;

            return Self::of_parts(kind, id);
        }

        let rest = text.strip_prefix(SCHEME)?.strip_prefix(':')?;
        let (kind, id) = rest.split_once(':')?;
        Self::of_parts(kind, id)
    }

    fn of_parts(kind: &str, id: &str) -> Option<Self> {
        let kind = Kind::named(kind)?;
        let is_an_id = id.len() == ID_LENGTH && id.bytes().all(|byte| byte.is_ascii_alphanumeric());
        is_an_id.then(|| Self {
            kind,
            id: Box::from(id),
        })
    }

    pub(crate) fn seam_id(&self) -> Id {
        let prefix = match self.kind {
            Kind::Episode => EPISODE_PREFIX,
            Kind::Show => SHOW_PREFIX,
            Kind::Playlist => PLAYLIST_PREFIX,
            Kind::Track | Kind::Album | Kind::Artist => "",
        };
        Id::new(&format!("{prefix}{}", self.id)).expect("an id that is not empty")
    }

    #[must_use]
    pub fn named(&self) -> Named {
        let id = self.seam_id();
        match self.kind {
            Kind::Track | Kind::Episode => Named::Song(id),
            Kind::Album | Kind::Show => Named::Album(id),
            Kind::Artist => Named::Artist(id),
            Kind::Playlist => Named::Mix(id),
        }
    }

    #[must_use]
    pub fn of(named: &Named) -> Option<Self> {
        let (kind, id) = match named {
            Named::Song(id) => match id.as_str().strip_prefix(EPISODE_PREFIX) {
                Some(rest) => (Kind::Episode, rest),
                None => (Kind::Track, id.as_str()),
            },
            Named::Album(id) => match id.as_str().strip_prefix(SHOW_PREFIX) {
                Some(rest) => (Kind::Show, rest),
                None => (Kind::Album, id.as_str()),
            },
            Named::Artist(id) => (Kind::Artist, id.as_str()),
            Named::Mix(id) => (Kind::Playlist, id.as_str().strip_prefix(PLAYLIST_PREFIX)?),
        };
        Self::of_parts(kind.as_str(), id)
    }
}

impl fmt::Display for SpotifyUri {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{SCHEME}:{}:{}", self.kind.as_str(), self.id)
    }
}
