use std::{sync::Arc, time::Duration};

use resonate_core::{MediaLocation, SourceId};
use resonate_providers::{ArtistNames, ProviderOp, Result, not_offered};

use crate::settings::Online;

#[derive(Clone, Debug, Hash, PartialEq, Eq)]
pub struct ServedCover(pub String);

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ServedArtist {
    pub location: MediaLocation,
    pub name: String,
    pub albums: Option<u32>,
    pub cover: Option<ServedCover>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ServedAlbum {
    pub location: MediaLocation,
    pub name: String,
    pub artist: Option<String>,
    pub year: Option<u16>,
    pub songs: Option<u32>,
    pub cover: Option<ServedCover>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ServedSong {
    pub rating: resonate_core::titles::Rating,
    pub location: MediaLocation,
    pub title: String,
    pub artists: Option<ArtistNames>,
    pub album: Option<String>,
    pub track: Option<u32>,
    pub length: Option<Duration>,
    pub format: Option<String>,
    pub cover: Option<ServedCover>,
    pub favourite: Option<bool>,
}

impl ServedSong {
    pub fn artist_line(&self) -> Option<String> {
        self.artists.as_ref().map(ArtistNames::joined)
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ServedFound {
    pub artists: Vec<ServedArtist>,
    pub albums: Vec<ServedAlbum>,
    pub songs: Vec<ServedSong>,
    pub mixes: Vec<ServedAlbum>,
}

pub trait Serves: Send + Sync {
    fn scheme(&self) -> &SourceId;

    fn title(&self) -> &str;

    fn names(&self, location: &MediaLocation) -> bool;

    fn artists(&self) -> Result<Vec<ServedArtist>>;

    fn first_page(&self) -> Result<ServedFound> {
        Ok(ServedFound {
            artists: self.artists()?,
            ..ServedFound::default()
        })
    }

    fn albums_of(&self, artist: &MediaLocation) -> Result<Vec<ServedAlbum>>;

    fn songs_of(&self, album: &MediaLocation) -> Result<Vec<ServedSong>>;

    fn albums_within(&self, _album: &MediaLocation) -> Result<Vec<ServedAlbum>> {
        Ok(Vec::new())
    }

    fn search(&self, words: &str) -> Result<ServedFound>;

    fn expand(
        &self,
        named: &MediaLocation,
        cancelled: &(dyn Fn() -> bool + Sync),
    ) -> Result<Vec<MediaLocation>>;

    fn keeps_favourites(&self) -> bool {
        false
    }

    fn plays_songs(&self) -> bool {
        true
    }

    fn delivers_songs(&self) -> bool {
        true
    }

    fn keeps_songs(&self) -> bool {
        false
    }

    fn lists_the_network(&self) -> bool {
        false
    }

    fn favour(&self, _song: &MediaLocation, _favoured: bool) -> Result<()> {
        Err(not_offered(self.scheme(), ProviderOp::Favourite))
    }

    fn plays_away(&self) -> bool {
        false
    }

    fn favour_named(&self, _named: &MediaLocation, _favoured: bool) -> Result<()> {
        Err(not_offered(self.scheme(), ProviderOp::Favourite))
    }

    fn is_favoured(&self, _named: &MediaLocation) -> Result<Option<bool>> {
        Ok(None)
    }

    fn edits_lists(&self) -> bool {
        false
    }

    fn make_list(&self, _name: &str) -> Result<MediaLocation> {
        Err(not_offered(self.scheme(), ProviderOp::List))
    }

    fn add_to_list(&self, _list: &MediaLocation, _songs: &[MediaLocation]) -> Result<()> {
        Err(not_offered(self.scheme(), ProviderOp::List))
    }

    fn remove_from_list(&self, _list: &MediaLocation, _songs: &[MediaLocation]) -> Result<()> {
        Err(not_offered(self.scheme(), ProviderOp::List))
    }

    fn cover(&self, of: &MediaLocation, known: Option<&ServedCover>, side: u32) -> Result<Vec<u8>>;
}

type Opening = dyn Fn(&Online) -> Vec<Arc<dyn Serves>> + Send + Sync;

#[derive(Clone)]
pub struct Serving {
    opens: Arc<Opening>,
}

impl Serving {
    pub fn new(opens: impl Fn(&Online) -> Vec<Arc<dyn Serves>> + Send + Sync + 'static) -> Self {
        Self {
            opens: Arc::new(opens),
        }
    }

    pub fn none() -> Self {
        Self::new(|_| Vec::new())
    }

    pub fn opened(&self, online: &Online) -> Vec<Arc<dyn Serves>> {
        (self.opens)(online)
    }
}

impl Default for Serving {
    fn default() -> Self {
        Self::none()
    }
}
