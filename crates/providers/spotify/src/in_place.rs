use resonate_core::SourceId;
use resonate_providers::{
    AlbumSongs, Artist, ArtistAlbums, Found, Id, MixSongs, Named, PlaysInPlace, ProviderOp, Result,
    Streamed, not_offered,
};

use crate::Spotify;

const TITLE: &str = "Spotify";

impl PlaysInPlace for Spotify {
    fn scheme(&self) -> &SourceId {
        &self.source
    }

    fn title(&self) -> &'static str {
        TITLE
    }

    fn artists(&self) -> Result<Vec<Artist>> {
        Ok(Vec::new())
    }

    fn artist(&self, id: &Id) -> Result<ArtistAlbums> {
        self.artist_albums(id)
    }

    fn album(&self, id: &Id) -> Result<AlbumSongs> {
        self.album_songs(id)
    }

    fn mix(&self, id: &Id) -> Result<MixSongs> {
        self.playlist_songs(id)
    }

    fn search(&self, words: &str) -> Result<Found> {
        self.searched(words).map(Found::explicit_first)
    }

    fn streamed(&self, _song: &Id) -> Result<Streamed> {
        Err(not_offered(&self.source, ProviderOp::Stream))
    }

    fn cover(&self, cover: &Id, _side: u32) -> Result<Vec<u8>> {
        self.asker.picture(cover.as_str())
    }

    fn cover_of(&self, named: &Named) -> Result<Id> {
        self.cover_named(named)
    }

    fn plays_away(&self) -> bool {
        true
    }
}
