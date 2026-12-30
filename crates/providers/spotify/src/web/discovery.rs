use resonate_providers::{Album, Id, Mix, MixSongs, Named, ProviderOp, Result, Song};
use serde::Deserialize;

use crate::{
    Spotify,
    uri::{Kind, SpotifyUri},
    web::read::{AlbumRead, ArtistRead, Paging, Track},
    words,
};

const TOP_SONGS_AT_MOST: &str = "50";
const RECENT_SONGS_AT_MOST: &str = "50";
const TOP_ARTISTS_AT_MOST: &str = "20";
const ALBUMS_AN_ARTIST_ASKED: &str = "10";
const ARTISTS_LOOKED_AT_FOR_NEW: usize = 50;
const NEW_WITHIN_DAYS: i64 = 56;
const NEW_SONGS_AT_MOST: usize = 300;
const NEW_RELEASE_GROUPS: &str = "album,single";
const DISCOVER_RELEASE_GROUPS: &str = "album";
const TOP_SCOPE: &str = "user-top-read";
const RECENT_SCOPE: &str = "user-read-recently-played";
const FOLLOW_SCOPE: &str = "user-follow-read";
const DISCOVER_TIME_RANGE: &str = "medium_term";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Shelf {
    TopShort,
    TopMedium,
    TopLong,
    Recent,
    New,
    Discover,
}

impl Shelf {
    pub(crate) const ALL: [Self; 6] = [
        Self::TopShort,
        Self::TopMedium,
        Self::TopLong,
        Self::Recent,
        Self::New,
        Self::Discover,
    ];

    pub(crate) fn id(self) -> &'static str {
        match self {
            Self::TopShort => "top:short",
            Self::TopMedium => "top:medium",
            Self::TopLong => "top:long",
            Self::Recent => "recent",
            Self::New => "new",
            Self::Discover => "discover:albums",
        }
    }

    pub(crate) fn of(id: &Id) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|shelf| shelf.id() == id.as_str())
    }

    fn scope(self) -> &'static str {
        match self {
            Self::TopShort | Self::TopMedium | Self::TopLong | Self::Discover => TOP_SCOPE,
            Self::Recent => RECENT_SCOPE,
            Self::New => FOLLOW_SCOPE,
        }
    }

    fn time_range(self) -> &'static str {
        match self {
            Self::TopShort => "short_term",
            Self::TopMedium => "medium_term",
            _ => "long_term",
        }
    }

    pub(crate) fn mix(self) -> Mix {
        let (name, subtitle) = match self {
            Self::TopShort => (
                words::spotify::top_songs_short(),
                words::spotify::top_songs_short_subtitle(),
            ),
            Self::TopMedium => (
                words::spotify::top_songs_medium(),
                words::spotify::top_songs_medium_subtitle(),
            ),
            Self::TopLong => (
                words::spotify::top_songs_long(),
                words::spotify::top_songs_long_subtitle(),
            ),
            Self::Recent => (
                words::spotify::recently_played(),
                words::spotify::recently_played_subtitle(),
            ),
            Self::New => (
                words::spotify::new_from_followed(),
                words::spotify::new_from_followed_subtitle(),
            ),
            Self::Discover => (
                words::spotify::discover_albums(),
                words::spotify::discover_albums_subtitle(),
            ),
        };

        Mix {
            id: Id::new(self.id()).expect("an id that is not empty"),
            name: name.to_owned(),
            subtitle: Some(subtitle.to_owned()),
        }
    }
}

#[derive(Debug, Default, Deserialize)]
struct Played {
    #[serde(default)]
    items: Vec<Option<PlayedTrack>>,
}

#[derive(Debug, Default, Deserialize)]
struct PlayedTrack {
    #[serde(default)]
    track: Option<Track>,
}

struct Candidate {
    album: Album,
    released: String,
}

impl Spotify {
    pub(crate) fn shelves(&self) -> Vec<Mix> {
        Shelf::ALL
            .into_iter()
            .filter(|shelf| {
                self.asker
                    .requiring(shelf.scope(), ProviderOp::Browse)
                    .is_ok()
            })
            .map(Shelf::mix)
            .collect()
    }

    pub(crate) fn shelf_songs(&self, shelf: Shelf) -> Result<MixSongs> {
        self.asker.requiring(shelf.scope(), ProviderOp::Browse)?;

        let songs = match shelf {
            Shelf::TopShort | Shelf::TopMedium | Shelf::TopLong => self.top_songs(shelf)?,
            Shelf::Recent => self.recent_songs()?,
            Shelf::New => self.new_songs()?,
            Shelf::Discover => self.discovered_songs()?,
        };

        Ok(MixSongs {
            mix: shelf.mix(),
            songs,
        })
    }

    fn top_songs(&self, shelf: Shelf) -> Result<Vec<Song>> {
        let top: Paging<Track> = self.asker.get(
            ProviderOp::Browse,
            "me/top/tracks",
            &[
                ("time_range", shelf.time_range()),
                ("limit", TOP_SONGS_AT_MOST),
            ],
        )?;

        Ok(top
            .items
            .iter()
            .flatten()
            .filter_map(|track| track.song(None))
            .collect())
    }

    fn recent_songs(&self) -> Result<Vec<Song>> {
        let played: Played = self.asker.get(
            ProviderOp::Browse,
            "me/player/recently-played",
            &[("limit", RECENT_SONGS_AT_MOST)],
        )?;

        let mut songs: Vec<Song> = played
            .items
            .iter()
            .flatten()
            .filter_map(|played| played.track.as_ref()?.song(None))
            .collect();

        songs.dedup_by(|later, earlier| later.id == earlier.id);
        Ok(songs)
    }

    fn albums_of_artist(&self, artist: &Id, groups: &str) -> Result<Vec<AlbumRead>> {
        let uri = SpotifyUri::of(&Named::Artist(artist.clone()))
            .filter(|uri| uri.kind == Kind::Artist)
            .ok_or_else(|| self.unreadable(ProviderOp::Browse))?;

        let albums: Paging<AlbumRead> = self.asker.get(
            ProviderOp::Browse,
            &format!("artists/{}/albums", uri.id),
            &[
                ("include_groups", groups),
                ("limit", ALBUMS_AN_ARTIST_ASKED),
            ],
        )?;

        Ok(albums.items.into_iter().flatten().collect())
    }

    fn new_songs(&self) -> Result<Vec<Song>> {
        let today = (self.today)()
            .day_since_the_epoch()
            .ok_or_else(|| self.unreadable(ProviderOp::Browse))?;
        let artists = self.followed(ARTISTS_LOOKED_AT_FOR_NEW)?;

        let mut fresh: Vec<(i64, Album)> = Vec::new();

        for artist in artists.iter().take(ARTISTS_LOOKED_AT_FOR_NEW) {
            let albums = match self.albums_of_artist(&artist.id, NEW_RELEASE_GROUPS) {
                Ok(albums) => albums,

                Err(error) => {
                    tracing::debug!(%error, "an artist's releases could not be read");
                    continue;
                }
            };

            for album in albums {
                let Some(day) = album.release_day() else {
                    continue;
                };
                let Some(album) = album.album() else {
                    continue;
                };

                if today - day <= NEW_WITHIN_DAYS
                    && fresh.iter().all(|(_, held)| held.id != album.id)
                {
                    fresh.push((day, album));
                }
            }
        }

        fresh.sort_by_key(|(day, _)| std::cmp::Reverse(*day));

        self.expanded(fresh.into_iter().map(|(_, album)| album))
    }

    fn discovered_songs(&self) -> Result<Vec<Song>> {
        let top: Paging<ArtistRead> = self.asker.get(
            ProviderOp::Browse,
            "me/top/artists",
            &[
                ("time_range", DISCOVER_TIME_RANGE),
                ("limit", TOP_ARTISTS_AT_MOST),
            ],
        )?;

        let mut per_artist: Vec<Vec<Candidate>> = Vec::new();

        for artist in top.items.iter().flatten().filter_map(ArtistRead::artist) {
            let mut candidates: Vec<Candidate> = self
                .albums_of_artist(&artist.id, DISCOVER_RELEASE_GROUPS)?
                .iter()
                .filter_map(|read| {
                    Some(Candidate {
                        album: read.album()?,
                        released: read.released().to_owned(),
                    })
                })
                .collect();

            candidates.sort_by(|one, other| other.released.cmp(&one.released));
            per_artist.push(candidates);
        }

        let uris: Vec<String> = per_artist
            .iter()
            .flatten()
            .filter_map(|candidate| SpotifyUri::of(&Named::Album(candidate.album.id.clone())))
            .map(|uri| uri.to_string())
            .collect();
        let held = self.held(&uris)?;

        let mut saved = held.into_iter();
        let mut chosen: Vec<Album> = Vec::new();

        for candidates in per_artist {
            let mut picked = None;

            for candidate in candidates {
                let is_saved = saved.next().unwrap_or(false);

                if picked.is_none()
                    && !is_saved
                    && chosen.iter().all(|held| held.id != candidate.album.id)
                {
                    picked = Some(candidate.album);
                }
            }

            chosen.extend(picked);
        }

        self.expanded(chosen.into_iter())
    }

    fn expanded(&self, albums: impl Iterator<Item = Album>) -> Result<Vec<Song>> {
        let mut songs = Vec::new();

        for album in albums {
            if songs.len() >= NEW_SONGS_AT_MOST {
                break;
            }

            songs.extend(self.album_songs(&album.id)?.songs);
        }

        songs.truncate(NEW_SONGS_AT_MOST);
        Ok(songs)
    }
}
