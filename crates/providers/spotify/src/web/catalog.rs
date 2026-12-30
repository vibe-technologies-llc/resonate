use resonate_providers::{
    ALBUMS_OF_AN_ARTIST_EXPANDED_AT_MOST, Album, AlbumSongs, Artist, ArtistAlbums, Error, Found,
    Id, Mix, MixSongs, Named, ProviderOp, Result, Song, not_offered,
};
use serde::de::DeserializeOwned;

use crate::{
    Spotify,
    uri::{Kind, SpotifyUri},
    web::read::{
        AlbumRead, ArtistRead, EpisodeRead, Image, Paging, PlaylistEntry, PlaylistRead, Searched,
        ShowRead, Track, cover_of,
    },
};

pub(crate) const EPISODES_AT_MOST: usize = 500;
pub(crate) const PLAYLIST_SONGS_AT_MOST: usize = 10_000;
const SEARCHED_AT_MOST: usize = 10;
const A_PAGE_OF_ALBUMS: usize = 50;
const A_PAGE_OF_EPISODES: usize = 50;
const A_PAGE_OF_TRACKS: usize = 50;
const A_PAGE_OF_PLAYLIST_ITEMS: usize = 100;
const SEARCHED_KINDS: &str = "track,album,artist,playlist,show,episode";
const ARTIST_ALBUM_GROUPS: &str = "album,single,compilation";
pub(crate) const PAGES_AT_MOST: usize = 500;

impl Spotify {
    fn uri_of(&self, op: ProviderOp, named: &Named, kind: Kind) -> Result<SpotifyUri> {
        SpotifyUri::of(named)
            .filter(|uri| uri.kind == kind)
            .ok_or_else(|| not_offered(&self.source, op))
    }

    fn uri_in(&self, op: ProviderOp, named: &Named, kinds: &[Kind]) -> Result<SpotifyUri> {
        SpotifyUri::of(named)
            .filter(|uri| kinds.contains(&uri.kind))
            .ok_or_else(|| not_offered(&self.source, op))
    }

    pub(crate) fn unreadable(&self, op: ProviderOp) -> Error {
        Error::Unreadable {
            provider: self.source.clone(),
            op,
        }
    }

    pub(crate) fn paged<T: DeserializeOwned>(
        &self,
        op: ProviderOp,
        path: &str,
        query: &[(&str, &str)],
        page_of: usize,
        at_most: usize,
    ) -> Result<Vec<T>> {
        let limit = page_of.to_string();
        let mut gathered = Vec::new();
        let mut offset = 0_usize;

        for _ in 0..PAGES_AT_MOST {
            let offset_text = offset.to_string();
            let mut asking: Vec<(&str, &str)> = query.to_vec();

            asking.push(("limit", &limit));
            asking.push(("offset", &offset_text));

            let page: Paging<T> = self.asker.get(op, path, &asking)?;
            let read = page.items.len();

            gathered.extend(page.items.into_iter().flatten());

            if read == 0 || page.next.is_none() || gathered.len() >= at_most {
                break;
            }

            offset += read;
        }

        gathered.truncate(at_most);
        Ok(gathered)
    }

    pub(crate) fn searched(&self, words: &str) -> Result<Found> {
        let limit = SEARCHED_AT_MOST.to_string();
        let answer: Searched = self.asker.get(
            ProviderOp::Search,
            "search",
            &[("q", words), ("type", SEARCHED_KINDS), ("limit", &limit)],
        )?;

        let mut songs: Vec<Song> = listed(answer.tracks)
            .iter()
            .filter_map(|track| track.song(None))
            .collect();

        songs.extend(
            listed(answer.episodes)
                .iter()
                .filter_map(|episode| episode.song(None)),
        );

        let mut albums: Vec<Album> = listed(answer.albums)
            .iter()
            .filter_map(AlbumRead::album)
            .collect();

        albums.extend(listed(answer.shows).iter().filter_map(ShowRead::album));

        Ok(Found {
            artists: listed(answer.artists)
                .iter()
                .filter_map(ArtistRead::artist)
                .collect(),
            albums,
            songs,
            mixes: listed(answer.playlists)
                .iter()
                .filter_map(PlaylistRead::mix)
                .collect(),
        })
    }

    pub(crate) fn artist_albums(&self, id: &Id) -> Result<ArtistAlbums> {
        let op = ProviderOp::Browse;
        let uri = self.uri_of(op, &Named::Artist(id.clone()), Kind::Artist)?;

        let artist: ArtistRead = self.asker.get(op, &format!("artists/{}", uri.id), &[])?;
        let albums: Vec<AlbumRead> = self.paged(
            op,
            &format!("artists/{}/albums", uri.id),
            &[("include_groups", ARTIST_ALBUM_GROUPS)],
            A_PAGE_OF_ALBUMS,
            ALBUMS_OF_AN_ARTIST_EXPANDED_AT_MOST,
        )?;

        let albums: Vec<Album> = albums.iter().filter_map(AlbumRead::album).collect();
        let artist = artist.artist().ok_or_else(|| self.unreadable(op))?;

        Ok(ArtistAlbums {
            artist: Artist {
                albums: u32::try_from(albums.len()).ok(),
                ..artist
            },
            albums,
        })
    }

    pub(crate) fn album_songs(&self, id: &Id) -> Result<AlbumSongs> {
        let op = ProviderOp::Browse;
        let uri = self.uri_in(op, &Named::Album(id.clone()), &[Kind::Album, Kind::Show])?;

        match uri.kind {
            Kind::Show => self.show_episodes(&uri),
            _ => self.album_tracks(&uri),
        }
    }

    fn album_tracks(&self, uri: &SpotifyUri) -> Result<AlbumSongs> {
        let op = ProviderOp::Browse;

        let album: AlbumRead = self.asker.get(op, &format!("albums/{}", uri.id), &[])?;
        let tracks: Vec<Track> = self.paged(
            op,
            &format!("albums/{}/tracks", uri.id),
            &[],
            A_PAGE_OF_TRACKS,
            usize::MAX,
        )?;

        let songs = tracks
            .iter()
            .filter_map(|track| {
                let mut song = track.song(Some(&album))?;

                song.cover = cover_of(&album.images);
                Some(song)
            })
            .collect();

        Ok(AlbumSongs {
            album: album.album().ok_or_else(|| self.unreadable(op))?,
            songs,
        })
    }

    fn show_episodes(&self, uri: &SpotifyUri) -> Result<AlbumSongs> {
        let op = ProviderOp::Browse;

        let show: ShowRead = self.asker.get(op, &format!("shows/{}", uri.id), &[])?;
        let mut episodes: Vec<EpisodeRead> = self.paged(
            op,
            &format!("shows/{}/episodes", uri.id),
            &[],
            A_PAGE_OF_EPISODES,
            EPISODES_AT_MOST,
        )?;

        episodes.sort_by(|one, other| other.released().cmp(one.released()));

        Ok(AlbumSongs {
            album: show.album().ok_or_else(|| self.unreadable(op))?,
            songs: episodes
                .iter()
                .filter_map(|episode| episode.song(Some(&show)))
                .collect(),
        })
    }

    pub(crate) fn playlist_songs(&self, id: &Id) -> Result<MixSongs> {
        let op = ProviderOp::Browse;
        let uri = self.uri_of(op, &Named::Mix(id.clone()), Kind::Playlist)?;

        let playlist: PlaylistRead = self.asker.get(op, &format!("playlists/{}", uri.id), &[])?;
        let entries: Vec<PlaylistEntry> = self.paged(
            op,
            &format!("playlists/{}/items", uri.id),
            &[],
            A_PAGE_OF_PLAYLIST_ITEMS,
            PLAYLIST_SONGS_AT_MOST,
        )?;

        let mix: Mix = playlist.mix().ok_or_else(|| self.unreadable(op))?;

        Ok(MixSongs {
            mix,
            songs: entries.iter().filter_map(PlaylistEntry::song).collect(),
        })
    }

    pub(crate) fn cover_named(&self, named: &Named) -> Result<Id> {
        let op = ProviderOp::Cover;
        let uri = SpotifyUri::of(named).ok_or_else(|| not_offered(&self.source, op))?;

        let path = match uri.kind {
            Kind::Track => format!("tracks/{}", uri.id),
            Kind::Episode => format!("episodes/{}", uri.id),
            Kind::Album => format!("albums/{}", uri.id),
            Kind::Show => format!("shows/{}", uri.id),
            Kind::Artist => format!("artists/{}", uri.id),
            Kind::Playlist => format!("playlists/{}", uri.id),
        };

        let answer: Covered = self.asker.get(op, &path, &[])?;

        answer
            .images()
            .and_then(cover_of)
            .ok_or_else(|| not_offered(&self.source, op))
    }
}

fn listed<T>(paging: Option<Paging<T>>) -> Vec<T> {
    paging
        .map(|paging| paging.items.into_iter().flatten().collect())
        .unwrap_or_default()
}

#[derive(Debug, Default, serde::Deserialize)]
struct Covered {
    #[serde(default)]
    images: Vec<Image>,
    #[serde(default)]
    album: Option<AlbumRead>,
    #[serde(default)]
    show: Option<ShowRead>,
}

impl Covered {
    fn images(&self) -> Option<&[Image]> {
        let own = (!self.images.is_empty()).then_some(self.images.as_slice());
        own.or_else(|| self.album.as_ref().map(|album| album.images.as_slice()))
            .or_else(|| self.show.as_ref().map(|show| show.images.as_slice()))
    }
}
