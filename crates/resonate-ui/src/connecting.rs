use std::time::Duration;

pub use resonate_core::SpotifyQuality;
use resonate_core::{CivilDate, MediaLocation};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SoloistShown {
    Unoffered,
    Missing,
    Fetching,
    Stopped,
    Pairing {
        device: String,
    },
    Ready {
        build: Option<String>,
        expires: Option<CivilDate>,
    },
    Expired {
        expired: Option<CivilDate>,
    },
    Failed,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ConnectRepeat {
    Off,
    Context,
    Track,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ConnectKey {
    Toggle,
    Next,
    Previous,
    Seek(Duration),
    Volume(u16),
    Shuffle(bool),
    Repeat(ConnectRepeat),
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ConnectSong {
    pub title: Option<String>,
    pub artist: Option<String>,
    pub album: Option<String>,
    pub cover: Option<String>,
    pub advert: bool,
    pub location: Option<MediaLocation>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ConnectShown {
    pub soloist: SoloistShown,
    pub song: Option<ConnectSong>,
    pub playing: bool,
    pub position: Duration,
    pub length: Option<Duration>,
    pub volume: u16,
    pub shuffle: bool,
    pub repeat: ConnectRepeat,
    pub upcoming: Vec<ConnectSong>,
    pub seekable: bool,
    pub skippable: bool,
}

impl ConnectShown {
    #[must_use]
    pub const fn resting(soloist: SoloistShown) -> Self {
        Self {
            soloist,
            song: None,
            playing: false,
            position: Duration::ZERO,
            length: None,
            volume: 0,
            shuffle: false,
            repeat: ConnectRepeat::Off,
            upcoming: Vec::new(),
            seekable: false,
            skippable: false,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ConnectRefusal {
    SignInAgain,
    NotPaired,
    NotTaken,
}

pub type ConnectAnswer = Result<(), ConnectRefusal>;

pub trait Connecting: Send + Sync {
    fn shown(&self) -> ConnectShown;

    fn press(&self, key: ConnectKey) -> ConnectAnswer;

    fn play(&self, what: &MediaLocation, from: Option<&MediaLocation>) -> ConnectAnswer;

    fn enqueue(&self, song: &MediaLocation) -> ConnectAnswer;

    fn fetch(&self) -> bool;

    fn start(&self) -> bool;

    fn stop(&self) -> bool;
}
