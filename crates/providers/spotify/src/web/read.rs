use std::time::Duration;

use resonate_core::CivilDate;
use resonate_providers::{Album, Artist, ArtistNames, Id, Mix, Rating, Song};
use serde::Deserialize;
use serde_json::Value;

use crate::uri::{Kind, SCHEME, SpotifyUri};

const IMAGE_DIRECTORY: &str = "image/";
const IMAGE_HOST: &str = "i.scdn.co";
const ARTIST_SEPARATOR: &str = ", ";
const YEAR_DIGITS: usize = 4;
const TRACK: &str = "track";
const EPISODE: &str = "episode";
const DAY_PRECISION: &str = "day";
const MONTH_PRECISION: &str = "month";
const FIRST_OF_THE_MONTH: i64 = 1;

#[derive(Debug, Default, Deserialize)]
pub(crate) struct Image {
    #[serde(default)]
    url: String,
    #[serde(default)]
    width: Option<u32>,
}

#[derive(Debug, Default, Deserialize)]
pub(crate) struct Named {
    #[serde(default)]
    name: String,
}

#[derive(Debug, Default, Deserialize)]
pub(crate) struct Owner {
    #[serde(default)]
    display_name: Option<String>,
}

#[derive(Debug, Deserialize)]
pub(crate) struct Paging<T> {
    #[serde(default = "Vec::new")]
    pub items: Vec<Option<T>>,
    #[serde(default)]
    pub next: Option<String>,
}

#[derive(Debug, Default, Deserialize)]
pub(crate) struct Searched {
    #[serde(default)]
    pub tracks: Option<Paging<Track>>,
    #[serde(default)]
    pub albums: Option<Paging<AlbumRead>>,
    #[serde(default)]
    pub artists: Option<Paging<ArtistRead>>,
    #[serde(default)]
    pub playlists: Option<Paging<PlaylistRead>>,
    #[serde(default)]
    pub shows: Option<Paging<ShowRead>>,
    #[serde(default)]
    pub episodes: Option<Paging<EpisodeRead>>,
}

#[derive(Debug, Default, Deserialize)]
pub(crate) struct ArtistRead {
    #[serde(default)]
    id: Option<String>,
    #[serde(default)]
    name: String,
    #[serde(default)]
    pub images: Vec<Image>,
}

#[derive(Debug, Default, Deserialize)]
pub(crate) struct AlbumRead {
    #[serde(default)]
    id: Option<String>,
    #[serde(default)]
    name: String,
    #[serde(default)]
    artists: Vec<Named>,
    #[serde(default)]
    pub images: Vec<Image>,
    #[serde(default)]
    release_date: Option<String>,
    #[serde(default)]
    release_date_precision: Option<String>,
    #[serde(default)]
    total_tracks: Option<u32>,
}

#[derive(Debug, Default, Deserialize)]
pub(crate) struct Track {
    #[serde(default)]
    id: Option<String>,
    #[serde(default)]
    name: String,
    #[serde(default)]
    artists: Vec<Named>,
    #[serde(default)]
    pub album: Option<AlbumRead>,
    #[serde(default)]
    disc_number: Option<u32>,
    #[serde(default)]
    track_number: Option<u32>,
    #[serde(default)]
    duration_ms: Option<u64>,
    #[serde(default)]
    explicit: bool,
    #[serde(default)]
    is_local: bool,
}

#[derive(Debug, Default, Deserialize)]
pub(crate) struct ShowRead {
    #[serde(default)]
    id: Option<String>,
    #[serde(default)]
    name: String,
    #[serde(default)]
    publisher: Option<String>,
    #[serde(default)]
    total_episodes: Option<u32>,
    #[serde(default)]
    pub images: Vec<Image>,
}

#[derive(Debug, Default, Deserialize)]
pub(crate) struct EpisodeRead {
    #[serde(default)]
    id: Option<String>,
    #[serde(default)]
    name: String,
    #[serde(default)]
    duration_ms: Option<u64>,
    #[serde(default)]
    explicit: bool,
    #[serde(default)]
    pub images: Vec<Image>,
    #[serde(default)]
    pub show: Option<ShowRead>,
    #[serde(default)]
    release_date: Option<String>,
}

#[derive(Debug, Default, Deserialize)]
pub(crate) struct PlaylistRead {
    #[serde(default)]
    id: Option<String>,
    #[serde(default)]
    name: String,
    #[serde(default)]
    owner: Option<Owner>,
}

#[derive(Debug, Default, Deserialize)]
pub(crate) struct PlaylistEntry {
    #[serde(default)]
    item: Option<Value>,
}

pub(crate) fn cover_of(images: &[Image]) -> Option<Id> {
    images
        .iter()
        .filter_map(|image| Some((image.width.unwrap_or_default(), cover_in(&image.url)?)))
        .max_by_key(|(width, _)| *width)
        .map(|(_, cover)| cover)
}

pub(crate) fn is_a_cover_name(name: &str) -> bool {
    !name.is_empty() && name.bytes().all(|byte| byte.is_ascii_alphanumeric())
}

pub(crate) fn cover_in(url: &str) -> Option<Id> {
    let rest = url.strip_prefix("https://")?;
    let (authority, path) = rest.split_once('/')?;

    if !authority.eq_ignore_ascii_case(IMAGE_HOST) {
        return None;
    }

    let name = path.strip_prefix(IMAGE_DIRECTORY)?;
    is_a_cover_name(name).then(|| Id::new(name)).flatten()
}

pub(crate) fn id_of(kind: Kind, id: Option<&str>) -> Option<Id> {
    SpotifyUri::parse(&format!("{SCHEME}:{}:{}", kind.as_str(), id?)).map(|uri| uri.seam_id())
}

fn joined(artists: &[Named]) -> Option<String> {
    let names: Vec<&str> = artists
        .iter()
        .map(|artist| artist.name.as_str())
        .filter(|name| !name.is_empty())
        .collect();
    (!names.is_empty()).then(|| names.join(ARTIST_SEPARATOR))
}

fn credited(artists: &[Named]) -> Option<ArtistNames> {
    ArtistNames::of(artists.iter().map(|artist| artist.name.as_str()))
}

fn year_of(date: Option<&str>) -> Option<u16> {
    date?.get(..YEAR_DIGITS)?.parse().ok()
}

fn rating_of(explicit: bool, title: &str) -> Rating {
    Rating::of(Rating::flagged(Some(explicit)), title, None)
}

impl ArtistRead {
    pub(crate) fn artist(&self) -> Option<Artist> {
        Some(Artist {
            id: id_of(Kind::Artist, self.id.as_deref())?,
            name: self.name.clone(),
            albums: None,
            cover: cover_of(&self.images),
        })
    }
}

impl AlbumRead {
    pub(crate) fn released(&self) -> &str {
        self.release_date.as_deref().unwrap_or_default()
    }

    pub(crate) fn release_day(&self) -> Option<i64> {
        let date = self.release_date.as_deref()?;
        let mut parts = date.split('-');

        let year = parts.next()?.parse().ok()?;
        let month = match self.release_date_precision.as_deref()? {
            DAY_PRECISION | MONTH_PRECISION => parts.next()?.parse().ok()?,
            _ => return None,
        };
        let day = match self.release_date_precision.as_deref()? {
            DAY_PRECISION => parts.next()?.parse().ok()?,
            _ => FIRST_OF_THE_MONTH,
        };

        CivilDate { year, month, day }.day_since_the_epoch()
    }

    pub(crate) fn album(&self) -> Option<Album> {
        Some(Album {
            id: id_of(Kind::Album, self.id.as_deref())?,
            name: self.name.clone(),
            artist: joined(&self.artists),
            year: year_of(self.release_date.as_deref()),
            songs: self.total_tracks,
            cover: cover_of(&self.images),
            rating: Rating::Unmarked,
        })
    }
}

impl Track {
    pub(crate) fn song(&self, parent: Option<&AlbumRead>) -> Option<Song> {
        if self.is_local {
            return None;
        }

        let album = self.album.as_ref().or(parent);

        Some(Song {
            title: self.name.clone(),
            artists: credited(&self.artists),
            album: album.map(|album| album.name.clone()),
            disc: self.disc_number,
            track: self.track_number,
            length: self.duration_ms.map(Duration::from_millis),
            suffix: None,
            cover: album.and_then(|album| cover_of(&album.images)),
            favourite: None,
            rating: rating_of(self.explicit, &self.name),
            ..Song::only(id_of(Kind::Track, self.id.as_deref())?)
        })
    }
}

impl ShowRead {
    pub(crate) fn album(&self) -> Option<Album> {
        Some(Album {
            id: id_of(Kind::Show, self.id.as_deref())?,
            name: self.name.clone(),
            artist: self.publisher.clone().filter(|name| !name.is_empty()),
            year: None,
            songs: self.total_episodes,
            cover: cover_of(&self.images),
            rating: Rating::Unmarked,
        })
    }
}

impl EpisodeRead {
    pub(crate) fn released(&self) -> &str {
        self.release_date.as_deref().unwrap_or_default()
    }

    pub(crate) fn song(&self, parent: Option<&ShowRead>) -> Option<Song> {
        let show = self.show.as_ref().or(parent);

        Some(Song {
            title: self.name.clone(),
            artists: show
                .and_then(|show| show.publisher.as_deref())
                .and_then(ArtistNames::one),
            album: show.map(|show| show.name.clone()),
            length: self.duration_ms.map(Duration::from_millis),
            cover: cover_of(&self.images).or_else(|| show.and_then(|show| cover_of(&show.images))),
            rating: rating_of(self.explicit, &self.name),
            ..Song::only(id_of(Kind::Episode, self.id.as_deref())?)
        })
    }
}

impl PlaylistRead {
    pub(crate) fn mix(&self) -> Option<Mix> {
        Some(Mix {
            id: id_of(Kind::Playlist, self.id.as_deref())?,
            name: self.name.clone(),
            subtitle: self
                .owner
                .as_ref()
                .and_then(|owner| owner.display_name.clone())
                .filter(|name| !name.is_empty()),
        })
    }
}

impl PlaylistEntry {
    pub(crate) fn song(&self) -> Option<Song> {
        let item = self.item.as_ref()?;

        match item.get("type")?.as_str()? {
            TRACK => serde_json::from_value::<Track>(item.clone())
                .ok()?
                .song(None),
            EPISODE => serde_json::from_value::<EpisodeRead>(item.clone())
                .ok()?
                .song(None),
            _ => None,
        }
    }
}
