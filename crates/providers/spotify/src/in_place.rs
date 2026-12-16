use resonate_core::SourceId;
use resonate_providers::{
    AlbumSongs, Artist, ArtistAlbums, Found, Id, MixSongs, Named, PlaysInPlace, ProviderOp, Result,
    Streamed, not_offered,
};

use crate::{Spotify, web::Shelf};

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
        let album = self.album_songs(id)?;

        Ok(AlbumSongs {
            songs: self.marked(album.songs),
            ..album
        })
    }

    fn mix(&self, id: &Id) -> Result<MixSongs> {
        let mix = match Shelf::of(id) {
            Some(shelf) => self.shelf_songs(shelf)?,
            None => self.playlist_songs(id)?,
        };

        Ok(MixSongs {
            songs: self.marked(mix.songs),
            ..mix
        })
    }

    fn first_page(&self) -> Result<Found> {
        self.kept()
    }

    fn favourites(&self) -> Result<Found> {
        self.kept()
    }

    fn keeps_favourites(&self) -> bool {
        true
    }

    fn favour(&self, song: &Id, favoured: bool) -> Result<()> {
        self.favoured(&Named::Song(song.clone()), favoured)
    }

    fn favour_named(&self, named: &Named, favoured: bool) -> Result<()> {
        self.favoured(named, favoured)
    }

    fn is_favoured(&self, named: &Named) -> Result<Option<bool>> {
        self.known_favoured(named)
    }

    fn edits_lists(&self) -> bool {
        true
    }

    fn make_list(&self, name: &str) -> Result<Named> {
        self.listed_new(name)
    }

    fn add_to_list(&self, list: &Id, songs: &[Id]) -> Result<()> {
        self.list_edited(list, songs, true)
    }

    fn remove_from_list(&self, list: &Id, songs: &[Id]) -> Result<()> {
        self.list_edited(list, songs, false)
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

    fn plays_songs(&self) -> bool {
        false
    }

    fn plays_away(&self) -> bool {
        self.connect.is_some()
    }
}
