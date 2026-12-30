use resonate_providers::{
    Album, Artist, Error, Found, Id, Named, ProviderOp, Result, Song, not_offered,
};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::{
    Spotify,
    uri::{Kind, SpotifyUri},
    web::{
        asker::Method,
        catalog::PAGES_AT_MOST,
        read::{AlbumRead, ArtistRead, PlaylistRead, ShowRead, Track, id_of},
    },
};

pub(crate) const FAVOURITES_AT_MOST: usize = 500;
const PLAYLISTS_AT_MOST: usize = 500;
const A_PAGE: usize = 50;
const URIS_AN_ASK: usize = 40;
const SONGS_AN_EDIT: usize = 100;
const LIBRARY_MODIFY: &str = "user-library-modify";
const FOLLOW_MODIFY: &str = "user-follow-modify";
const PLAYLIST_MODIFY: &str = "playlist-modify-private";

#[derive(Debug, Default, Deserialize)]
struct Following {
    #[serde(default)]
    artists: Option<Followed>,
}

#[derive(Debug, Default, Deserialize)]
struct Followed {
    #[serde(default)]
    items: Vec<Option<ArtistRead>>,
    #[serde(default)]
    next: Option<String>,
    #[serde(default)]
    cursors: Option<Cursors>,
}

#[derive(Debug, Default, Deserialize)]
struct Cursors {
    #[serde(default)]
    after: Option<String>,
}

#[derive(Debug, Default, Deserialize)]
struct SavedTrack {
    #[serde(default)]
    track: Option<Track>,
}

#[derive(Debug, Default, Deserialize)]
struct SavedAlbum {
    #[serde(default)]
    album: Option<AlbumRead>,
}

#[derive(Debug, Default, Deserialize)]
struct SavedShow {
    #[serde(default)]
    show: Option<ShowRead>,
}

impl Spotify {
    pub(crate) fn followed(&self, at_most: usize) -> Result<Vec<Artist>> {
        let op = ProviderOp::Browse;
        let limit = A_PAGE.to_string();
        let mut gathered = Vec::new();
        let mut after: Option<String> = None;

        for _ in 0..PAGES_AT_MOST {
            let mut asking = vec![("type", "artist"), ("limit", limit.as_str())];

            if let Some(after) = after.as_deref() {
                asking.push(("after", after));
            }

            let answer: Following = self.asker.get(op, "me/following", &asking)?;
            let page = answer.artists.unwrap_or_default();

            gathered.extend(page.items.iter().flatten().filter_map(ArtistRead::artist));
            after = page.cursors.and_then(|cursors| cursors.after);

            if page.items.is_empty() || page.next.is_none() || after.is_none() {
                break;
            }

            if gathered.len() >= at_most {
                break;
            }
        }

        gathered.truncate(at_most);
        Ok(gathered)
    }

    pub(crate) fn kept(&self) -> Result<Found> {
        let op = ProviderOp::Browse;

        let artists = self.section(self.followed(FAVOURITES_AT_MOST))?;

        let saved_albums: Vec<SavedAlbum> =
            self.section(self.paged(op, "me/albums", &[], A_PAGE, FAVOURITES_AT_MOST))?;
        let saved_shows: Vec<SavedShow> =
            self.section(self.paged(op, "me/shows", &[], A_PAGE, FAVOURITES_AT_MOST))?;

        let mut albums: Vec<Album> = saved_albums
            .iter()
            .filter_map(|saved| saved.album.as_ref()?.album())
            .collect();

        albums.extend(
            saved_shows
                .iter()
                .filter_map(|saved| saved.show.as_ref()?.album()),
        );

        let saved_songs: Vec<SavedTrack> =
            self.section(self.paged(op, "me/tracks", &[], A_PAGE, FAVOURITES_AT_MOST))?;
        let songs = saved_songs
            .iter()
            .filter_map(|saved| saved.track.as_ref()?.song(None))
            .map(|song| Song {
                favourite: Some(true),
                ..song
            })
            .collect();

        let playlists: Vec<PlaylistRead> =
            self.section(self.paged(op, "me/playlists", &[], A_PAGE, PLAYLISTS_AT_MOST))?;
        let mut mixes = self.shelves();

        mixes.extend(playlists.iter().filter_map(PlaylistRead::mix));

        Ok(Found {
            artists,
            albums,
            songs,
            mixes,
        })
    }

    fn section<T>(&self, read: Result<Vec<T>>) -> Result<Vec<T>> {
        match read {
            Err(
                error @ (Error::Refused { .. }
                | Error::NotGranted { .. }
                | Error::NotOffered { .. }),
            ) => {
                tracing::debug!(%error, "a section of the account could not be read");
                Ok(Vec::new())
            }

            read => read,
        }
    }

    pub(crate) fn held(&self, uris: &[String]) -> Result<Vec<bool>> {
        let op = ProviderOp::Favourite;
        let mut held = Vec::with_capacity(uris.len());

        for batch in uris.chunks(URIS_AN_ASK) {
            let joined = batch.join(",");
            let answer: Vec<bool> =
                self.asker
                    .get(op, "me/library/contains", &[("uris", joined.as_str())])?;

            if answer.len() != batch.len() {
                return Err(self.unreadable(op));
            }

            held.extend(answer);
        }
        Ok(held)
    }

    pub(crate) fn known_favoured(&self, named: &Named) -> Result<Option<bool>> {
        let Some(uri) = SpotifyUri::of(named).filter(|_| !matches!(named, Named::Mix(_))) else {
            return Ok(None);
        };

        Ok(self.held(&[uri.to_string()])?.first().copied())
    }

    pub(crate) fn marked(&self, songs: Vec<Song>) -> Vec<Song> {
        let uris: Vec<String> = songs
            .iter()
            .filter_map(|song| SpotifyUri::of(&Named::Song(song.id.clone())))
            .map(|uri| uri.to_string())
            .collect();

        if uris.len() != songs.len() || uris.is_empty() {
            return songs;
        }

        match self.held(&uris) {
            Ok(held) => songs
                .into_iter()
                .zip(held)
                .map(|(song, held)| Song {
                    favourite: Some(held),
                    ..song
                })
                .collect(),

            Err(error) => {
                tracing::debug!(%error, "Spotify's saved songs could not be told apart");
                songs
            }
        }
    }

    pub(crate) fn favoured(&self, named: &Named, favoured: bool) -> Result<()> {
        let op = ProviderOp::Favourite;

        let scope = match named {
            Named::Song(_) | Named::Album(_) => LIBRARY_MODIFY,
            Named::Artist(_) => FOLLOW_MODIFY,
            Named::Mix(_) => return Err(not_offered(&self.source, op)),
        };
        let uri = SpotifyUri::of(named).ok_or_else(|| not_offered(&self.source, op))?;
        let method = if favoured {
            Method::Put
        } else {
            Method::Delete
        };

        self.asker.send(
            op,
            method,
            "me/library",
            &[("uris", uri.to_string().as_str())],
            None,
            scope,
        )?;
        Ok(())
    }

    pub(crate) fn listed_new(&self, name: &str) -> Result<Named> {
        let op = ProviderOp::List;

        let made = self.asker.send(
            op,
            Method::Post,
            "me/playlists",
            &[],
            Some(json!({"name": name, "public": false})),
            PLAYLIST_MODIFY,
        )?;

        let id = made
            .as_ref()
            .and_then(|made| made.get("id"))
            .and_then(Value::as_str);

        id_of(Kind::Playlist, id)
            .map(Named::Mix)
            .ok_or_else(|| self.unreadable(op))
    }

    pub(crate) fn list_edited(&self, list: &Id, songs: &[Id], adding: bool) -> Result<()> {
        let op = ProviderOp::List;
        let playlist = SpotifyUri::of(&Named::Mix(list.clone()))
            .filter(|uri| uri.kind == Kind::Playlist)
            .ok_or_else(|| not_offered(&self.source, op))?;

        let uris: Vec<String> = songs
            .iter()
            .map(|song| {
                SpotifyUri::of(&Named::Song(song.clone()))
                    .map(|uri| uri.to_string())
                    .ok_or_else(|| not_offered(&self.source, op))
            })
            .collect::<std::result::Result<_, Error>>()?;

        let path = format!("playlists/{}/items", playlist.id);

        for batch in uris.chunks(SONGS_AN_EDIT) {
            let (method, body) = if adding {
                (Method::Post, json!({"uris": batch}))
            } else {
                let items: Vec<Value> = batch.iter().map(|uri| json!({"uri": uri})).collect();
                (Method::Delete, json!({"items": items}))
            };

            self.asker
                .send(op, method, &path, &[], Some(body), PLAYLIST_MODIFY)?;
        }
        Ok(())
    }
}
