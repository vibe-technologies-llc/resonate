use resonate_core::{AlbumId, ArtistId};

use crate::{Album, Artist, Track};

#[derive(Clone, Copy, Debug, Default, Hash, PartialEq, Eq)]
pub enum SortOrder {
    #[default]
    Relevance,
    AlbumThenTrack,
    Title,
    Artist,
    DateAdded,
    Duration,
    Plays,
    Played,
    Favourited,
    PlaysThisMonth,
    Format,
    InTune,
    Album,
    Later(LaterOrder),
}

#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq)]
pub struct LaterOrder(u8);

impl LaterOrder {
    pub const fn code(self) -> u8 {
        self.0
    }
}

impl SortOrder {
    pub const HELD_BY_AN_INDEX: [Self; 12] = [
        Self::Relevance,
        Self::AlbumThenTrack,
        Self::Album,
        Self::Title,
        Self::Artist,
        Self::DateAdded,
        Self::Duration,
        Self::Format,
        Self::Plays,
        Self::Played,
        Self::Favourited,
        Self::InTune,
    ];

    pub const ALL: [Self; 13] = [
        Self::Relevance,
        Self::AlbumThenTrack,
        Self::Album,
        Self::Title,
        Self::Artist,
        Self::DateAdded,
        Self::Duration,
        Self::Format,
        Self::Plays,
        Self::Played,
        Self::Favourited,
        Self::PlaysThisMonth,
        Self::InTune,
    ];

    pub const fn code(self) -> u8 {
        match self {
            Self::Relevance => 0,
            Self::AlbumThenTrack => 1,
            Self::Title => 2,
            Self::Artist => 3,
            Self::DateAdded => 4,
            Self::Duration => 5,
            Self::Plays => 6,
            Self::Played => 7,
            Self::Favourited => 8,
            Self::PlaysThisMonth => 9,
            Self::Format => 10,
            Self::InTune => 11,
            Self::Album => 12,
            Self::Later(later) => later.code(),
        }
    }

    pub const fn coded(code: u8) -> Self {
        match code {
            0 => Self::Relevance,
            1 => Self::AlbumThenTrack,
            2 => Self::Title,
            3 => Self::Artist,
            4 => Self::DateAdded,
            5 => Self::Duration,
            6 => Self::Plays,
            7 => Self::Played,
            8 => Self::Favourited,
            9 => Self::PlaysThisMonth,
            10 => Self::Format,
            11 => Self::InTune,
            12 => Self::Album,
            later => Self::Later(LaterOrder(later)),
        }
    }

    pub const fn reads(self) -> Direction {
        match self {
            Self::Relevance
            | Self::AlbumThenTrack
            | Self::Album
            | Self::Title
            | Self::Artist
            | Self::Duration
            | Self::InTune
            | Self::Later(_) => Direction::Ascending,
            Self::DateAdded
            | Self::Plays
            | Self::Played
            | Self::Favourited
            | Self::PlaysThisMonth
            | Self::Format => Direction::Descending,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, Hash, PartialEq, Eq)]
pub enum AlbumOrder {
    #[default]
    Relevance,
    Title,
    Artist,
    Year,
    Tracks,
    Added,
    Favourited,
}

impl AlbumOrder {
    pub const ALL: [Self; 7] = [
        Self::Relevance,
        Self::Title,
        Self::Artist,
        Self::Year,
        Self::Tracks,
        Self::Added,
        Self::Favourited,
    ];

    pub const fn reads(self) -> Direction {
        match self {
            Self::Relevance | Self::Title | Self::Artist => Direction::Ascending,
            Self::Year | Self::Tracks | Self::Added | Self::Favourited => Direction::Descending,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, Hash, PartialEq, Eq)]
pub enum ArtistOrder {
    #[default]
    Relevance,
    Name,
    Albums,
    Tracks,
    Favourited,
}

impl ArtistOrder {
    pub const ALL: [Self; 5] = [
        Self::Relevance,
        Self::Name,
        Self::Albums,
        Self::Tracks,
        Self::Favourited,
    ];

    pub const fn reads(self) -> Direction {
        match self {
            Self::Relevance | Self::Name => Direction::Ascending,
            Self::Albums | Self::Tracks | Self::Favourited => Direction::Descending,
        }
    }
}

#[derive(Clone, Debug, Default, Hash, PartialEq, Eq)]
pub struct SavedQuery {
    pub text: Option<String>,
    pub sort: SortOrder,
    pub reading: Direction,
    pub limit: Option<usize>,
}

impl From<&SavedQuery> for TrackQuery {
    fn from(saved: &SavedQuery) -> Self {
        Self {
            album: None,
            artist: None,
            on_an_album: false,
            by_an_artist: false,
            servable: false,
            text: saved.text.clone(),
            sort: saved.sort,
            reading: saved.reading,
            limit: saved.limit,
            offset: 0,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, Hash, PartialEq, Eq)]
pub enum PlaylistOrder {
    #[default]
    Name,
    Created,
    Modified,
    Played,
    Plays,
    PlaysThisMonth,
}

impl PlaylistOrder {
    pub const ALL: [Self; 6] = [
        Self::Name,
        Self::Created,
        Self::Modified,
        Self::Played,
        Self::Plays,
        Self::PlaysThisMonth,
    ];

    pub const fn reads(self) -> Direction {
        match self {
            Self::Name => Direction::Ascending,

            Self::Created | Self::Modified | Self::Played | Self::Plays | Self::PlaysThisMonth => {
                Direction::Descending
            }
        }
    }
}

#[derive(Clone, Copy, Debug, Default, Hash, PartialEq, Eq)]
pub enum RowOrder {
    #[default]
    Album,
    Artist,
    Title,
    Length,
    File,
}

impl RowOrder {
    pub const ALL: [Self; 5] = [
        Self::Album,
        Self::Artist,
        Self::Title,
        Self::Length,
        Self::File,
    ];

    pub const fn reads_the_catalog(self) -> bool {
        !matches!(self, Self::File)
    }
}

#[derive(Clone, Copy, Debug, Default, Hash, PartialEq, Eq)]
pub struct Kept {
    pub order: RowOrder,
    pub reading: Direction,
}

#[derive(Clone, Copy, Debug, Default, Hash, PartialEq, Eq)]
pub enum Direction {
    #[default]
    Ascending,
    Descending,
}

impl Direction {
    pub const ALL: [Self; 2] = [Self::Ascending, Self::Descending];

    pub const fn code(self) -> u8 {
        match self {
            Self::Ascending => 0,
            Self::Descending => 1,
        }
    }

    pub const fn coded(code: u8) -> Option<Self> {
        match code {
            0 => Some(Self::Ascending),
            1 => Some(Self::Descending),
            _ => None,
        }
    }

    pub const fn flipped(self) -> Self {
        match self {
            Self::Ascending => Self::Descending,
            Self::Descending => Self::Ascending,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TrackQuery {
    pub album: Option<AlbumId>,
    pub artist: Option<ArtistId>,
    pub on_an_album: bool,
    pub by_an_artist: bool,
    pub servable: bool,
    pub text: Option<String>,
    pub sort: SortOrder,
    pub reading: Direction,
    pub limit: Option<usize>,
    pub offset: usize,
}

impl Default for TrackQuery {
    fn default() -> Self {
        let sort = SortOrder::default();

        Self {
            album: None,
            artist: None,
            on_an_album: false,
            by_an_artist: false,
            servable: false,
            text: None,
            sort,
            reading: sort.reads(),
            limit: None,
            offset: 0,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ArtistQuery {
    pub text: Option<String>,
    pub sort: ArtistOrder,
    pub reading: Direction,
    pub limit: Option<usize>,
    pub offset: usize,
}

impl Default for ArtistQuery {
    fn default() -> Self {
        let sort = ArtistOrder::default();

        Self {
            text: None,
            sort,
            reading: sort.reads(),
            limit: None,
            offset: 0,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AlbumQuery {
    pub artist: Option<ArtistId>,
    pub by_an_artist: bool,
    pub text: Option<String>,
    pub sort: AlbumOrder,
    pub reading: Direction,
    pub limit: Option<usize>,
    pub offset: usize,
}

impl Default for AlbumQuery {
    fn default() -> Self {
        let sort = AlbumOrder::default();

        Self {
            artist: None,
            by_an_artist: false,
            text: None,
            sort,
            reading: sort.reads(),
            limit: None,
            offset: 0,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct SearchResults {
    pub tracks: Vec<Track>,
    pub albums: Vec<Album>,
    pub artists: Vec<Artist>,
}
