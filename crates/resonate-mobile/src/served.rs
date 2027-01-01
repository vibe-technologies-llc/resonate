use std::{
    collections::{BTreeMap, BTreeSet},
    mem,
    sync::{
        Arc, OnceLock,
        atomic::{AtomicBool, Ordering},
    },
};

use parking_lot::{Mutex, RwLock};
use resonate_codec::Sources;
use resonate_core::{
    MediaLocation, Resumable, Resumption, SourceId, SuggestionAlgorithm, TrackId, titles::Rating,
};
use resonate_engine::{Command, Placement, QueueItem, QueueRows, Unclaimed};
use resonate_library::{ExploreSources, Offers, PlayedInPlace, Reachable, ServiceKind};
use resonate_providers::{
    Album, Artist, Found, Id, Mix, Named, PlaysInPlace, Roled, Roles, Song, SongCatalog,
};
use resonate_ytmusic::{Cookies, Tool, YtMusic};

use crate::{
    Error, MobilePlayer, Result, Track,
    documents::location,
    downloads::{DownloadAccount, MusicProvider, Planned, failure_of},
    explore::ExploreSong,
};

#[derive(Clone, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum QueueSong {
    Library { id: u64 },
    Served { uri: String },
}

pub(crate) const PLAYED_IN_PLACE: [&str; 7] = [
    "subsonic",
    "jellyfin",
    "tidal",
    "apple-music",
    "resonate",
    "hifi-api",
    "monochrome",
];

#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum SuggestedBy {
    Resonate,
    Tidal,
    YoutubeMusic,
}

impl From<SuggestedBy> for SuggestionAlgorithm {
    fn from(chosen: SuggestedBy) -> Self {
        match chosen {
            SuggestedBy::Resonate => Self::Resonate,
            SuggestedBy::Tidal => Self::Tidal,
            SuggestedBy::YoutubeMusic => Self::YoutubeMusic,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct ServedService {
    pub scheme: String,
    pub title: String,
    pub favourites: bool,
    pub plays: bool,
    pub downloads: bool,
    #[uniffi(default)]
    pub radio: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct ServedArtist {
    pub uri: String,
    pub name: String,
    pub albums: Option<u32>,
    pub cover: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct ServedAlbum {
    pub uri: String,
    pub name: String,
    pub artist: Option<String>,
    pub year: Option<u16>,
    pub songs: Option<u32>,
    pub cover: Option<String>,
    #[uniffi(default)]
    pub explicit: bool,
    #[uniffi(default)]
    pub station: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct ServedSong {
    pub uri: String,
    pub title: String,
    pub artist: Option<String>,
    pub album: Option<String>,
    pub track: Option<u32>,
    pub duration_ms: Option<u64>,
    pub format: Option<String>,
    pub cover: Option<String>,
    pub favourite: Option<bool>,
    #[uniffi(default)]
    pub explicit: bool,
    #[uniffi(default)]
    pub live: bool,
    #[uniffi(default = true)]
    pub downloads: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, uniffi::Record)]
pub struct ServedFound {
    pub artists: Vec<ServedArtist>,
    pub albums: Vec<ServedAlbum>,
    pub songs: Vec<ServedSong>,
}

#[derive(Clone)]
pub(crate) struct Service {
    account: DownloadAccount,
    reachable: Reachable,
    roles: Roles,
    asked: Arc<dyn PlaysInPlace>,
    pub(crate) plays: Arc<dyn PlaysInPlace>,
}

impl Service {
    fn new(planned: Planned, asked: Arc<dyn PlaysInPlace>) -> Self {
        let Planned {
            account,
            reachable,
            roles,
        } = planned;
        Self {
            account,
            reachable,
            roles,
            plays: Arc::new(Roled::new(Arc::clone(&asked), roles)),
            asked,
        }
    }

    fn is_as_planned(&self, planned: &Planned) -> bool {
        self.reachable == planned.reachable && self.roles == planned.roles
    }

    pub(crate) fn refused(&self, error: &resonate_providers::Error) -> Error {
        failure_of(self.account.provider, error)
    }

    pub(crate) fn uri_of(&self, named: Named) -> String {
        self.plays.location_of(&named).to_uri()
    }

    fn artist_of(&self, artist: Artist) -> ServedArtist {
        ServedArtist {
            uri: self.uri_of(Named::Artist(artist.id)),
            name: artist.name,
            albums: artist.albums,
            cover: cover_name(artist.cover),
        }
    }

    fn album_of(&self, album: Album) -> ServedAlbum {
        ServedAlbum {
            uri: self.uri_of(Named::Album(album.id)),
            name: album.name,
            artist: album.artist,
            year: album.year,
            songs: album.songs,
            cover: cover_name(album.cover),
            explicit: album.rating == Rating::Explicit,
            station: false,
        }
    }

    fn mix_of(&self, mix: Mix) -> ServedAlbum {
        ServedAlbum {
            explicit: false,
            station: self.asked.goes_on(&Named::Mix(mix.id.clone())),
            uri: self.uri_of(Named::Mix(mix.id)),
            name: mix.name,
            artist: mix.subtitle,
            year: None,
            songs: None,
            cover: None,
        }
    }

    pub(crate) fn is_a_station_itself(&self, song: &Id) -> bool {
        self.asked.goes_on(&Named::Mix(song.clone()))
    }

    fn downloads(&self, song: &Id) -> bool {
        self.roles.download
            && !self.is_a_station_itself(song)
            && (!self.asked.keeps_songs() || self.asked.keeps(&Named::Song(song.clone())))
    }

    pub(crate) fn song_of(&self, song: Song) -> ServedSong {
        let on_air = self.is_a_station_itself(&song.id);
        ServedSong {
            explicit: song.rating == Rating::Explicit,
            live: on_air && song.length.is_none(),
            downloads: self.downloads(&song.id),
            artist: song.artist_line(),
            uri: self.uri_of(Named::Song(song.id)),
            title: song.title,
            album: song.album,
            track: song.track,
            duration_ms: song
                .length
                .map(|length| u64::try_from(length.as_millis()).unwrap_or(u64::MAX)),
            format: song.suffix,
            cover: cover_name(song.cover),
            favourite: (self.plays.keeps_favourites() && !on_air)
                .then(|| song.favourite.unwrap_or(false)),
        }
    }

    fn found_of(&self, found: Found) -> ServedFound {
        ServedFound {
            artists: found
                .artists
                .into_iter()
                .map(|artist| self.artist_of(artist))
                .collect(),
            albums: found
                .albums
                .into_iter()
                .map(|album| self.album_of(album))
                .chain(found.mixes.into_iter().map(|mix| self.mix_of(mix)))
                .collect(),
            songs: found
                .songs
                .into_iter()
                .map(|song| self.song_of(song))
                .collect(),
        }
    }

    pub(crate) fn named(&self, uri: &str) -> Result<Named> {
        MediaLocation::from_uri(uri)
            .and_then(|location| self.plays.named_by(&location))
            .ok_or(Error::InvalidUri)
    }
}

type Slot = Arc<RwLock<Vec<Service>>>;

#[derive(Clone, Default)]
struct Leaving(Arc<AtomicBool>);

impl Leaving {
    fn raise(&self) {
        self.0.store(true, Ordering::Relaxed);
    }

    fn is_raised(&self) -> bool {
        self.0.load(Ordering::Relaxed)
    }
}

#[derive(Default)]
pub(crate) struct Served {
    slot: Slot,
    leaving: Mutex<Leaving>,
    known: Mutex<BTreeMap<MediaLocation, ServedSong>>,
    marked: Mutex<BTreeMap<MediaLocation, bool>>,
    explored_songs: Mutex<BTreeMap<MediaLocation, ExploreSong>>,
    algorithm: Mutex<SuggestionAlgorithm>,
    signed_out: OnceLock<Arc<YtMusic>>,
    pub(crate) tuned: crate::radio::Stations,
    pub(crate) explore: resonate_library::ExploreCache,
}

impl Served {
    pub(crate) fn sources(&self, sources: Sources) -> Sources {
        PLAYED_IN_PLACE
            .iter()
            .filter_map(|scheme| SourceId::new(scheme).ok())
            .fold(sources, |sources, scheme| {
                let slot = Arc::clone(&self.slot);
                sources.and(Arc::new(PlayedInPlace::new(scheme, move |scheme| {
                    slot.read()
                        .iter()
                        .find(|service| service.plays.scheme() == scheme)
                        .map(|service| Arc::clone(&service.plays))
                })))
            })
    }

    fn services(&self) -> Vec<Service> {
        self.slot.read().clone()
    }

    pub(crate) fn leaving(&self) -> impl Fn() -> bool + Sync + use<> {
        let leaving = self.leaving.lock().clone();
        move || leaving.is_raised()
    }

    pub(crate) fn playing_services(&self) -> Vec<Arc<dyn PlaysInPlace>> {
        self.services()
            .into_iter()
            .map(|service| service.plays)
            .collect()
    }

    pub(crate) fn downloading_services(&self) -> Vec<Arc<dyn PlaysInPlace>> {
        self.services()
            .into_iter()
            .filter(|service| service.roles.download)
            .map(|service| service.plays)
            .collect()
    }

    pub(crate) fn explore_sources(&self) -> ExploreSources {
        let algorithm = *self.algorithm.lock();
        let catalogs = Self::catalogs_of(&self.slot.read());

        let recommenders = match algorithm {
            SuggestionAlgorithm::YoutubeMusic => vec![self.signed_out_youtube_music()],
            SuggestionAlgorithm::Resonate | SuggestionAlgorithm::Tidal => Vec::new(),
        };
        ExploreSources::new(algorithm, &catalogs, &recommenders)
    }

    fn signed_out_youtube_music(&self) -> SongCatalog {
        let service = self
            .signed_out
            .get_or_init(|| Arc::new(YtMusic::new(Tool::new(None, Cookies::None))));
        SongCatalog::new(
            service.scheme().as_str().to_owned(),
            Arc::clone(service) as Arc<dyn PlaysInPlace>,
        )
    }

    fn catalogs_of(services: &[Service]) -> Vec<SongCatalog> {
        services
            .iter()
            .filter_map(|service| {
                let catalog = SongCatalog::new(
                    service.reachable.song_catalog_namespace()?,
                    Arc::clone(&service.asked),
                );
                Some(catalog.given(service.roles))
            })
            .collect()
    }

    pub(crate) fn catalogs(&self) -> Vec<SongCatalog> {
        Self::catalogs_of(&self.slot.read())
    }

    pub(crate) fn refusal_of(&self, scheme: &str, error: &resonate_providers::Error) -> Error {
        match self.named(scheme) {
            Ok(service) => service.refused(error),
            Err(gone) => gone,
        }
    }

    pub(crate) fn offered(
        &self,
        offers: &Offers,
    ) -> (Vec<ExploreSong>, Vec<ServedAlbum>, Vec<ServedArtist>) {
        let services = self.services();
        let serving = |location: &MediaLocation| {
            services
                .iter()
                .find(|service| service.plays.scheme() == location.source())
        };
        let browsed =
            |location: &MediaLocation| serving(location).filter(|service| service.roles.stream);

        let mut songs: Vec<ExploreSong> = Vec::with_capacity(offers.songs.len());

        for offer in offers.songs.iter() {
            let Some(service) = serving(&offer.location) else {
                continue;
            };
            let mut song = service.song_of(offer.song.clone());

            self.remember(std::slice::from_mut(&mut song));
            songs.push(ExploreSong::offered(offer.clone(), song));
        }

        let albums = offers
            .albums
            .iter()
            .filter_map(|offer| Some(browsed(&offer.location)?.album_of(offer.album.clone())))
            .collect();
        let artists = offers
            .artists
            .iter()
            .filter_map(|offer| Some(browsed(&offer.location)?.artist_of(offer.artist.clone())))
            .collect();
        (songs, albums, artists)
    }

    pub(crate) fn explored(
        &self,
        expected: &ExploreSources,
        offers: Vec<resonate_library::ExploreOffer>,
    ) -> Result<Vec<(resonate_library::ExploreOffer, ServedSong)>> {
        let standing = self.slot.read();
        let current: Vec<SongCatalog> = Self::catalogs_of(&standing)
            .into_iter()
            .filter(SongCatalog::plays)
            .collect();
        let expected = expected.catalogs();

        if current.len() != expected.len()
            || !current
                .iter()
                .zip(expected)
                .all(|(one, other)| one.same_service(other))
        {
            return Err(Error::NoServedServer);
        }

        let mut rows = Vec::with_capacity(offers.len());

        for offer in offers {
            let service = standing
                .iter()
                .find(|service| service.plays.scheme() == offer.location.source())
                .ok_or(Error::NoServedServer)?;
            let mut song = service.song_of(offer.song.clone());

            self.remember(std::slice::from_mut(&mut song));
            rows.push((offer, song));
        }
        Ok(rows)
    }

    pub(crate) fn named(&self, scheme: &str) -> Result<Service> {
        self.slot
            .read()
            .iter()
            .find(|service| service.plays.scheme().as_str() == scheme)
            .cloned()
            .ok_or(Error::NoServedServer)
    }

    pub(crate) fn serving(&self, uri: &str) -> Result<Service> {
        let location = MediaLocation::from_uri(uri).ok_or(Error::InvalidUri)?;

        if !Self::names(&location) {
            return Err(Error::InvalidUri);
        }
        self.named(location.source().as_str())
    }

    fn same_services(held: &[Service], planned: &[Planned]) -> bool {
        held.len() == planned.len()
            && held
                .iter()
                .zip(planned)
                .all(|(service, planned)| service.is_as_planned(planned))
    }

    fn given(
        &self,
        planned: Vec<Planned>,
        made: impl Fn(&Reachable) -> Option<Arc<dyn PlaysInPlace>>,
    ) {
        if Self::same_services(&self.slot.read(), &planned) {
            return;
        }

        let mut held = self.slot.write();

        if Self::same_services(&held, &planned) {
            return;
        }

        let mut services: Vec<Service> = Vec::new();

        for planned in planned {
            let kept = held
                .iter()
                .find(|service| service.reachable == planned.reachable)
                .map(|service| Arc::clone(&service.asked));
            let Some(asked) = kept.or_else(|| made(&planned.reachable)) else {
                continue;
            };

            services.push(Service::new(planned, asked));
        }

        let stays = |service: &Service| {
            services
                .iter()
                .any(|now| now.reachable == service.reachable && now.roles == service.roles)
        };

        if !held.iter().all(stays) {
            mem::take(&mut *self.leaving.lock()).raise();
        }

        let still_served: BTreeSet<SourceId> = services
            .iter()
            .filter(|now| {
                held.iter()
                    .any(|service| service.reachable == now.reachable)
            })
            .map(|now| now.plays.scheme().clone())
            .collect();

        *held = services;
        self.known
            .lock()
            .retain(|location, _| still_served.contains(location.source()));
        self.marked
            .lock()
            .retain(|location, _| still_served.contains(location.source()));
        self.explored_songs
            .lock()
            .retain(|location, _| still_served.contains(location.source()));
    }

    #[cfg(test)]
    pub(crate) fn hold(&self, kind: ServiceKind, roles: Roles, asked: Arc<dyn PlaysInPlace>) {
        let (provider, reachable) = match kind {
            ServiceKind::Tidal => (
                MusicProvider::Tidal,
                Reachable::Tidal(resonate_library::TidalLogin {
                    client_id: "client".to_owned(),
                    client_secret: None,
                    refresh_token: "token".to_owned(),
                }),
            ),

            _ => (
                MusicProvider::AppleMusic,
                Reachable::AppleMusic(resonate_library::AppleMusicLogin {
                    session: "nowhere".to_owned(),
                }),
            ),
        };
        let account = DownloadAccount {
            provider,
            server: String::new(),
            user: String::new(),
            password: String::new(),
            client_id: String::new(),
            client_secret: String::new(),
            refresh_token: String::new(),
            token: String::new(),
            user_id: String::new(),
            device: String::new(),
        };

        self.slot.write().push(Service::new(
            Planned {
                account,
                reachable,
                roles,
            },
            asked,
        ));
    }

    pub(crate) fn forget_service(&self, kind: ServiceKind) {
        let mut held = self.slot.write();

        let standing = held.len();

        held.retain(|service| service.reachable.kind() != kind);

        if held.len() < standing {
            mem::take(&mut *self.leaving.lock()).raise();
        }
    }

    pub(crate) fn remember_explore_songs(&self, songs: &[ExploreSong]) {
        let mut held = self.explored_songs.lock();

        for song in songs {
            if let Some(location) = MediaLocation::from_uri(&song.song.uri) {
                held.insert(location, song.clone());
            }
        }
    }

    pub(crate) fn explore_song_at(&self, uri: &str) -> Option<ExploreSong> {
        let location = MediaLocation::from_uri(uri)?;
        self.explored_songs.lock().get(&location).cloned()
    }

    pub(crate) fn remember(&self, songs: &mut [ServedSong]) {
        let marked = self.marked.lock();
        let mut known = self.known.lock();

        for song in songs {
            let Some(location) = MediaLocation::from_uri(&song.uri) else {
                continue;
            };

            if let (Some(favourite), Some(mark)) = (&mut song.favourite, marked.get(&location)) {
                *favourite = *mark;
            }

            known.insert(location, song.clone());
        }
    }

    fn mark(&self, location: MediaLocation, favoured: bool) {
        if let Some(song) = self.known.lock().get_mut(&location) {
            song.favourite = Some(favoured);
        }

        self.marked.lock().insert(location, favoured);
    }

    pub(crate) fn names(location: &MediaLocation) -> bool {
        PLAYED_IN_PLACE.contains(&location.source().as_str())
    }

    pub(crate) fn is_live(&self, location: &MediaLocation) -> bool {
        let length = self
            .known
            .lock()
            .get(location)
            .and_then(|song| song.duration_ms);
        length.is_none() && self.is_sent_on_air(location)
    }

    fn song_standing<T: Default>(
        &self,
        location: &MediaLocation,
        standing: impl FnOnce(&Service, &Id) -> T,
    ) -> T {
        self.slot
            .read()
            .iter()
            .find(|service| service.plays.scheme() == location.source())
            .and_then(|service| match service.plays.named_by(location)? {
                Named::Song(song) => Some(standing(service, &song)),
                _ => None,
            })
            .unwrap_or_default()
    }

    pub(crate) fn is_sent_on_air(&self, location: &MediaLocation) -> bool {
        self.song_standing(location, Service::is_a_station_itself)
    }

    pub(crate) fn downloads(&self, location: &MediaLocation) -> bool {
        self.song_standing(location, Service::downloads)
    }

    pub(crate) fn song_at(&self, location: &MediaLocation) -> ServedSong {
        let known = self.known.lock().get(location).cloned();
        let on_air = self.is_sent_on_air(location);
        let song = known.unwrap_or_else(|| {
            let uri = location.to_uri();
            ServedSong {
                uri: uri.clone(),
                title: uri,
                artist: None,
                album: None,
                track: None,
                duration_ms: None,
                format: None,
                cover: None,
                favourite: self.marked.lock().get(location).copied(),
                explicit: false,
                live: false,
                downloads: true,
            }
        });
        ServedSong {
            live: on_air && song.duration_ms.is_none(),
            downloads: song.downloads && !on_air,
            ..song
        }
    }

    pub(crate) fn streamed_to_keep(
        &self,
        location: &MediaLocation,
        catalog: Option<&str>,
    ) -> Result<(resonate_providers::Streamed, MusicProvider)> {
        let service = self.named(location.source().as_str())?;

        if let Some(catalog) = catalog
            && service.reachable.song_catalog_namespace().as_deref() != Some(catalog)
        {
            return Err(Error::NoServedServer);
        }

        let Some(Named::Song(id)) = service.plays.named_by(location) else {
            return Err(Error::InvalidUri);
        };
        let provider = service.account.provider;

        if !service.roles.download {
            return Err(Error::NoProvider);
        }

        if !service.downloads(&id) {
            return Err(Error::OnTheAir);
        }

        let streamed = service
            .asked
            .streamed(&id)
            .map_err(|source| failure_of(provider, &source))?;

        if streamed.is_live() {
            return Err(Error::OnTheAir);
        }
        Ok((streamed, provider))
    }

    pub(crate) fn serves(&self, location: &MediaLocation) -> bool {
        Self::names(location)
            && self.named(location.source().as_str()).is_ok_and(|service| {
                service
                    .plays
                    .named_by(location)
                    .is_some_and(|named| matches!(named, Named::Song(_)))
            })
    }

    pub(crate) fn kept(&self, songs: &[ServedSong]) {
        self.remember(&mut songs.to_vec());
    }

    pub(crate) fn track_of(&self, item: &QueueItem) -> Track {
        let song = self.song_at(&item.location);

        Track {
            id: 0,
            uri: song.uri.clone(),
            name: song.title.clone(),
            title: song.title,
            artist: song.artist.unwrap_or_default(),
            album: song.album.unwrap_or_default(),
            duration_ms: song.duration_ms.unwrap_or_default(),
            codec: song.format.unwrap_or_default(),
            track_number: song.track,
            favourite: song.favourite.unwrap_or(false),
            live: song.live,
            queue_id: Some(item.id.get()),
            ..Track::default()
        }
    }
}

fn cover_name(cover: Option<Id>) -> Option<String> {
    cover.map(|cover| cover.as_str().to_owned())
}

#[uniffi::export]
impl MobilePlayer {
    pub fn serve_from(&self, accounts: Vec<DownloadAccount>) {
        let planned = self
            .downloads
            .planned(accounts)
            .into_iter()
            .filter(|planned| planned.roles.any())
            .collect();

        self.served
            .given(planned, |reachable| self.downloads.in_place_of(reachable));
    }

    pub fn configure_suggestion_algorithm(&self, algorithm: SuggestedBy) {
        *self.served.algorithm.lock() = algorithm.into();
    }

    pub fn served_services(&self) -> Vec<ServedService> {
        self.served
            .services()
            .into_iter()
            .map(|service| ServedService {
                scheme: service.plays.scheme().as_str().to_owned(),
                title: service.plays.title().to_owned(),
                favourites: service.plays.keeps_favourites(),
                plays: service.plays.plays_songs(),
                downloads: service.roles.download,
                radio: service.plays.has_a_radio(),
            })
            .collect()
    }

    pub fn served_first_page(&self, service: String) -> Result<ServedFound> {
        self.require_online()?;

        let service = self.served.named(&service)?;
        let first = service
            .plays
            .first_page()
            .map_err(|error| service.refused(&error))?;

        let mut found = service.found_of(first);

        self.served.remember(&mut found.songs);
        Ok(found)
    }

    pub fn served_albums(&self, artist: String) -> Result<Vec<ServedAlbum>> {
        self.require_online()?;

        let service = self.served.serving(&artist)?;
        let Named::Artist(id) = service.named(&artist)? else {
            return Err(Error::InvalidUri);
        };

        let held = service
            .plays
            .artist(&id)
            .map_err(|error| service.refused(&error))?;
        Ok(held
            .albums
            .into_iter()
            .map(|album| service.album_of(album))
            .collect())
    }

    pub fn served_songs(&self, album: String) -> Result<Vec<ServedSong>> {
        self.require_online()?;

        let service = self.served.serving(&album)?;
        let named = service.named(&album)?;

        if !matches!(named, Named::Album(_) | Named::Mix(_)) {
            return Err(Error::InvalidUri);
        }

        let held = service
            .plays
            .songs_of(&named)
            .map_err(|error| service.refused(&error))?;
        let mut songs: Vec<ServedSong> =
            held.into_iter().map(|song| service.song_of(song)).collect();

        self.served.remember(&mut songs);
        Ok(songs)
    }

    pub fn served_search(&self, service: String, words: String) -> Result<ServedFound> {
        self.require_online()?;

        let service = self.served.named(&service)?;
        let found = service
            .plays
            .search(&words)
            .map_err(|error| service.refused(&error))?;

        let mut found = service.found_of(found);

        self.served.remember(&mut found.songs);
        Ok(found)
    }

    pub fn served_song_uris(&self, uri: String) -> Result<Vec<String>> {
        self.require_online()?;

        let service = self.served.serving(&uri)?;
        let named = service.named(&uri)?;

        if let Named::Song(_) = named {
            return Ok(vec![uri]);
        }

        let songs = service
            .plays
            .songs_until(&named, &self.served.leaving())
            .map_err(|error| service.refused(&error))?;
        let mut songs: Vec<ServedSong> = songs
            .into_iter()
            .map(|song| service.song_of(song))
            .collect();

        self.served.remember(&mut songs);
        Ok(songs.into_iter().map(|song| song.uri).collect())
    }

    pub fn served_cover(&self, uri: String, known: Option<String>, side: u32) -> Result<Vec<u8>> {
        self.require_online()?;

        let service = self.served.serving(&uri)?;
        let cover = match known.as_deref().and_then(Id::new) {
            Some(known) => known,
            None => service
                .plays
                .cover_of(&service.named(&uri)?)
                .map_err(|error| service.refused(&error))?,
        };
        service
            .plays
            .cover(&cover, side)
            .map_err(|error| service.refused(&error))
    }

    pub fn downloads_served_song(&self, uri: String) -> bool {
        MediaLocation::from_uri(&uri).is_some_and(|location| self.served.downloads(&location))
    }

    pub fn favour_served_song(&self, uri: String, favoured: bool) -> Result<()> {
        self.require_online()?;

        let service = self.served.serving(&uri)?;
        let Named::Song(id) = service.named(&uri)? else {
            return Err(Error::InvalidUri);
        };
        let location = MediaLocation::from_uri(&uri).ok_or(Error::InvalidUri)?;

        service
            .plays
            .favour(&id, favoured)
            .map_err(|error| service.refused(&error))?;
        self.served.mark(location, favoured);
        Ok(())
    }

    pub fn load_served(&self, uris: Vec<String>, start_at: u32, autoplay: bool) -> Result<()> {
        let items = self.served_items(uris, &QueueRows::default())?;

        if !autoplay {
            return self.command_landed(Command::Resume(paused(items, start_at as usize)));
        }
        self.command(Command::Load {
            items,
            start_at: start_at as usize,
            autoplay,
        })
    }

    pub fn load_songs(&self, songs: Vec<QueueSong>, start_at: u32, autoplay: bool) -> Result<()> {
        let ids: Vec<u64> = songs
            .iter()
            .filter_map(|song| match song {
                QueueSong::Library { id } => Some(*id),
                QueueSong::Served { .. } => None,
            })
            .collect();
        let held = self
            .catalog
            .tracks_by_id(&ids)?
            .into_iter()
            .map(|track| {
                Ok(QueueItem::whole(
                    TrackId::new(track.id)?,
                    location(&track.uri)?,
                ))
            })
            .collect::<Result<Vec<_>>>()?;
        let held = self.as_chosen(held)?;
        let mut minting = Unclaimed::beside(&held);
        let mut held = held.into_iter();

        let items = songs
            .into_iter()
            .filter_map(|song| match song {
                QueueSong::Library { .. } => held.next().map(Ok),
                QueueSong::Served { uri } => Some(self.served_item(&uri, &mut minting)),
            })
            .collect::<Result<Vec<_>>>()?;

        if !autoplay {
            return self.command_landed(Command::Resume(paused(items, start_at as usize)));
        }
        self.command(Command::Load {
            items,
            start_at: start_at as usize,
            autoplay,
        })
    }

    pub fn play_served_next(&self, uris: Vec<String>) -> Result<()> {
        self.queue_served(uris, |_| Placement::Next)
    }

    pub fn add_served_to_queue(&self, uris: Vec<String>) -> Result<()> {
        self.queue_served(uris, Placement::At)
    }

    pub fn queue_songs(&self, songs: Vec<QueueSong>, play_next: bool) -> Result<()> {
        let ids: Vec<u64> = songs
            .iter()
            .filter_map(|song| match song {
                QueueSong::Library { id } => Some(*id),
                QueueSong::Served { .. } => None,
            })
            .collect();
        let held = self
            .catalog
            .tracks_by_id(&ids)?
            .into_iter()
            .map(|track| {
                Ok(QueueItem::whole(
                    TrackId::new(track.id)?,
                    location(&track.uri)?,
                ))
            })
            .collect::<Result<Vec<_>>>()?;
        let held = self.as_chosen(held)?;
        self.edit_queue(|queued, _| {
            let mut existing: Vec<QueueItem> =
                queued.rows.iter().map(|item| (**item).clone()).collect();

            existing.extend(held.iter().cloned());

            let mut minting = Unclaimed::beside(&existing);
            let mut held_iter = held.iter().cloned();

            let items = songs
                .iter()
                .filter_map(|song| match song {
                    QueueSong::Library { .. } => held_iter.next().map(Ok),
                    QueueSong::Served { uri } => Some(self.served_item(uri, &mut minting)),
                })
                .collect::<Result<Vec<_>>>()?;

            if items.is_empty() {
                return Ok(None);
            }

            if queued.rows.is_empty() {
                return Ok(Some(Command::Resume(paused(items, 0))));
            }

            let at = if play_next {
                Placement::Next
            } else {
                Placement::At(queued.rows.len())
            };
            Ok(Some(Command::Insert {
                items,
                at,
                play: false,
            }))
        })
    }
}

impl MobilePlayer {
    fn served_items(&self, uris: Vec<String>, beside: &QueueRows) -> Result<Vec<QueueItem>> {
        let mut minting = Unclaimed::beside(beside.iter().map(Arc::as_ref));
        uris.into_iter()
            .map(|uri| self.served_item(&uri, &mut minting))
            .collect()
    }

    fn served_item(&self, uri: &str, minting: &mut Unclaimed) -> Result<QueueItem> {
        let service = self.served.serving(uri)?;
        let Named::Song(_) = service.named(uri)? else {
            return Err(Error::InvalidUri);
        };
        let location = MediaLocation::from_uri(uri).ok_or(Error::InvalidUri)?;
        Ok(QueueItem::whole(minting.mint(), location))
    }

    fn queue_served(&self, uris: Vec<String>, placed: impl Fn(usize) -> Placement) -> Result<()> {
        self.edit_queue(|queued, _| {
            let items = self.served_items(uris, &queued.rows)?;

            if items.is_empty() {
                return Ok(None);
            }

            if queued.rows.is_empty() {
                return Ok(Some(Command::Resume(paused(items, 0))));
            }
            Ok(Some(Command::Insert {
                items,
                at: placed(queued.rows.len()),
                play: false,
            }))
        })
    }
}

fn paused(items: Vec<QueueItem>, row: usize) -> Resumption {
    Resumption {
        rows: items
            .into_iter()
            .map(|item| Resumable {
                location: item.location,
                span: item.span,
                held: Some(item.id),
            })
            .collect(),
        row,
        ..Resumption::default()
    }
}

#[cfg(test)]
mod tests {
    use std::{
        io::{self, BufRead, BufReader, Read, Write},
        net::{TcpListener, TcpStream},
        sync::atomic::{AtomicBool, Ordering},
        thread,
    };

    use resonate_codec::probe;
    use resonate_core::{
        ChannelLayout, Frames, SampleFormat, SampleRate, StreamSpec, TrackId, ZoneId,
    };
    use resonate_engine::{PlaybackState, PlayerState, TrackState};
    use resonate_providers::Streamed;

    use super::*;
    use crate::{
        catalog::{KeptRow, KeptServed},
        downloads::MusicProvider,
        harness::{Harness, LOOKED_AGAIN_AFTER, RATE, silence},
    };

    const ARTISTS: &str = r#"{"subsonic-response":{"status":"ok","version":"1.16.1","artists":{"index":[{"name":"P","artist":[{"id":"ar-1","name":"Example Band","albumCount":1,"coverArt":"ar-1"}]}]}}}"#;
    const ARTIST: &str = r#"{"subsonic-response":{"status":"ok","version":"1.16.1","artist":{"id":"ar-1","name":"Example Band","album":[{"id":"al-1","name":"Low Tide","artist":"Example Band","year":1971,"songCount":2,"coverArt":"al-1"}]}}}"#;
    const ALBUM: &str = r#"{"subsonic-response":{"status":"ok","version":"1.16.1","album":{"id":"al-1","name":"Low Tide","artist":"Example Band","song":[{"id":"so-1","title":"Paper Boats","artist":"Example Band","album":"Low Tide","track":1,"duration":2,"suffix":"wav","coverArt":"mf-1"},{"id":"so-2","title":"Small Mercies","artist":"Example Band","album":"Low Tide","track":2,"duration":2,"suffix":"wav"}]}}}"#;
    const SEARCH: &str = r#"{"subsonic-response":{"status":"ok","version":"1.16.1","searchResult3":{"song":[{"id":"so-2","title":"Small Mercies"}]}}}"#;
    const MONOCHROME_SEARCH: &str = r#"{"tracks":[{"trackId":77,"title":"Slow Water","artistNames":["Example Band"],"duration":2000,"playable":true},{"trackId":78,"title":"Unplayable","playable":false}]}"#;
    const PICTURE: &[u8] = b"\xFF\xD8 a picture";
    const JELLYFIN_SIGNED_IN: &str = r#"{"AccessToken":"t-1","User":{"Id":"u-1"},"ServerId":"s"}"#;
    const JELLYFIN_ARTISTS: &str =
        r#"{"Items":[{"Id":"jar-1","Name":"Example Band","AlbumCount":1}],"TotalRecordCount":1}"#;
    const JELLYFIN_ARTIST: &str = r#"{"Id":"jar-1","Name":"Example Band","Type":"MusicArtist"}"#;
    const JELLYFIN_ALBUMS: &str = r#"{"Items":[{"Id":"jal-1","Name":"Low Tide","AlbumArtist":"Example Band","ProductionYear":1971}],"TotalRecordCount":1}"#;
    const JELLYFIN_ALBUM: &str = r#"{"Id":"jal-1","Name":"Low Tide","AlbumArtist":"Example Band"}"#;
    const JELLYFIN_SONGS: &str = r#"{"Items":[{"Id":"jso-1","Name":"Paper Boats","Artists":["Example Band"],"Album":"Low Tide","IndexNumber":1,"RunTimeTicks":20000000,"Container":"wav"}],"TotalRecordCount":1}"#;

    const STARRED: &str = r#"{"subsonic-response":{"status":"ok","version":"1.16.1"}}"#;

    fn answered(stream: TcpStream, asked_log: &Mutex<Vec<String>>) {
        let mut reader = BufReader::new(stream);
        let mut asked = String::new();

        if reader.read_line(&mut asked).is_err() {
            return;
        }

        let mut body_bytes = 0;
        let mut authorization = String::new();

        loop {
            let mut header = String::new();
            match reader.read_line(&mut header) {
                Ok(0) | Err(_) => return,
                Ok(_) if header == "\r\n" => break,

                Ok(_) => {
                    if let Some((name, value)) = header.split_once(':')
                        && name.eq_ignore_ascii_case("content-length")
                    {
                        body_bytes = value.trim().parse().unwrap_or(0);
                    } else if let Some((name, value)) = header.split_once(':')
                        && name.eq_ignore_ascii_case("authorization")
                    {
                        authorization = value.trim().to_owned();
                    }
                }
            }
        }

        if io::copy(&mut (&mut reader).take(body_bytes), &mut io::sink()).is_err() {
            return;
        }

        asked_log
            .lock()
            .push(format!("{} {authorization}", asked.trim_end()));

        let (kind, body): (&str, Vec<u8>) = if asked.contains("/Users/AuthenticateByName") {
            ("application/json", JELLYFIN_SIGNED_IN.into())
        } else if asked.contains("/Artists/AlbumArtists") || asked.contains("/Artists?") {
            ("application/json", JELLYFIN_ARTISTS.into())
        } else if asked.contains("/Items/jar-1") {
            ("application/json", JELLYFIN_ARTIST.into())
        } else if asked.contains("/Items/jal-1") {
            ("application/json", JELLYFIN_ALBUM.into())
        } else if asked.contains("IncludeItemTypes=MusicAlbum") {
            ("application/json", JELLYFIN_ALBUMS.into())
        } else if asked.contains("IncludeItemTypes=Audio") {
            ("application/json", JELLYFIN_SONGS.into())
        } else if asked.contains("/Audio/jso-1/stream") {
            ("audio/wav", silence())
        } else if asked.contains("/star") || asked.contains("/unstar") {
            ("application/json", STARRED.into())
        } else if asked.contains("/getArtists") {
            ("application/json", ARTISTS.into())
        } else if asked.contains("/getArtist") {
            ("application/json", ARTIST.into())
        } else if asked.contains("/getAlbum") {
            ("application/json", ALBUM.into())
        } else if asked.contains("/search3") {
            ("application/json", SEARCH.into())
        } else if asked.contains("/search/tracks") {
            ("application/json", MONOCHROME_SEARCH.into())
        } else if asked.contains("/getCoverArt") {
            ("image/jpeg", PICTURE.to_vec())
        } else {
            ("audio/wav", silence())
        };
        let mut stream = reader.into_inner();

        let _ = write!(
            stream,
            "HTTP/1.1 200 OK\r\nContent-Type: {kind}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
            body.len()
        );
        let _ = stream.write_all(&body);
    }

    fn online() -> Harness {
        let harness = Harness::new();

        harness.player.configure_online(true);
        harness
    }

    fn fake_asked() -> (String, Arc<Mutex<Vec<String>>>) {
        fake_held_by(Arc::new(AtomicBool::new(false)))
    }

    fn fake_held_by(held: Arc<AtomicBool>) -> (String, Arc<Mutex<Vec<String>>>) {
        fake_arriving(held, Arc::new(AtomicBool::new(false)))
    }

    fn fake_arriving(
        held: Arc<AtomicBool>,
        arrived: Arc<AtomicBool>,
    ) -> (String, Arc<Mutex<Vec<String>>>) {
        let listener = TcpListener::bind("127.0.0.1:0").expect("a local port");
        let server = format!("http://{}", listener.local_addr().expect("a bound address"));
        let asked = Arc::new(Mutex::new(Vec::new()));
        let log = Arc::clone(&asked);

        thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                arrived.store(true, Ordering::Release);

                while held.load(Ordering::Acquire) {
                    thread::sleep(LOOKED_AGAIN_AFTER);
                }

                answered(stream, &log);
            }
        });
        (server, asked)
    }

    fn fake() -> String {
        fake_asked().0
    }

    fn of(provider: MusicProvider, server: String) -> DownloadAccount {
        DownloadAccount {
            provider,
            server,
            user: "listener".to_owned(),
            password: "sesame".to_owned(),
            client_id: String::new(),
            client_secret: String::new(),
            refresh_token: String::new(),
            token: String::new(),
            user_id: String::new(),
            device: String::new(),
        }
    }

    fn account() -> DownloadAccount {
        of(MusicProvider::Subsonic, fake())
    }

    fn monochrome() -> DownloadAccount {
        DownloadAccount {
            password: String::new(),
            ..of(MusicProvider::Monochrome, fake())
        }
    }

    #[test]
    fn explore_streams_a_suggested_song_and_saves_its_exact_id_on_request() {
        use std::{fs::File, os::fd::IntoRawFd};

        use crate::explore::ExploreScope;

        let harness = online();
        let (server, asked) = fake_asked();
        let account = of(MusicProvider::Jellyfin, server);

        harness.player.serve_from(vec![account.clone()]);

        let mut local = harness.songs[0].clone();

        local.artist = "Example Band".to_owned();
        local.title = "A Local Song".to_owned();
        harness.player.catalog.upsert(local).expect("a seed");

        let feed = harness
            .player
            .explore(ExploreScope::Library, String::new(), 0, false)
            .expect("recommendations are read");

        assert_eq!(feed.services, 1);
        assert_eq!(feed.failed, 0);
        assert_eq!(feed.songs.len(), 1);

        let offer = &feed.songs[0];

        assert_eq!(offer.song.title, "Paper Boats");
        assert_eq!(offer.song.uri, "jellyfin:track/jso-1");
        assert!(!asked.lock().iter().any(|path| path.contains("/stream")));

        let location = MediaLocation::from_uri(&offer.song.uri).expect("a location");

        probe(&harness.player.sources, &location).expect("the stream plays");

        let path = harness.folder.join("explore.wav");

        assert!(!path.exists());

        let (another_server, another_asked) = fake_asked();
        let another_server = of(MusicProvider::Jellyfin, another_server);
        let stale = harness.player.begin_download(offer.download.clone());

        assert!(matches!(
            harness.player.find_download(stale, vec![another_server]),
            Err(Error::NoServedServer)
        ));
        assert!(another_asked.lock().is_empty());

        let before_download = asked.lock().len();

        let job = harness.player.begin_download(offer.download.clone());
        let download = harness
            .player
            .find_download(job, vec![account])
            .expect("the exact song is offered");
        let file = File::create(&path).expect("a destination");

        assert!(
            harness
                .player
                .download_offer(job, file.into_raw_fd())
                .expect("the song is received")
                > 0
        );

        let track = harness
            .player
            .index_download(job, "content://test/explore.wav".to_owned(), download.name)
            .expect("the song is indexed");

        assert_eq!(track.title, "Paper Boats");

        let requests = asked.lock();
        let streamed: Vec<_> = requests[before_download..]
            .iter()
            .filter(|path| path.contains("/stream"))
            .collect();

        assert!(!streamed.is_empty());
        assert!(
            streamed
                .iter()
                .all(|path| path.contains("/Audio/jso-1/stream"))
        );

        drop(requests);

        let found = harness
            .player
            .explore(ExploreScope::Library, String::new(), 0, false)
            .expect("the collected song is read");

        assert!(found.songs.is_empty());

        harness.player.configure_online(false);

        assert!(matches!(
            harness
                .player
                .explore(ExploreScope::Library, String::new(), 0, false),
            Err(Error::OnlineOff)
        ));
    }

    fn roles(scheme: &str, stream: bool, download: bool) -> crate::downloads::ServiceRoles {
        crate::downloads::ServiceRoles {
            scheme: scheme.to_owned(),
            stream,
            download,
        }
    }

    #[test]
    fn each_service_says_the_roles_it_offers_and_the_ones_left_on() {
        let harness = online();
        let accounts = vec![account(), of(MusicProvider::Jellyfin, fake())];

        harness
            .player
            .configure_service_roles(vec![roles("subsonic", true, false)]);

        let told: Vec<_> = harness
            .player
            .service_backends(accounts)
            .into_iter()
            .filter(|service| service.set_up)
            .map(|service| {
                (
                    service.scheme,
                    service.title,
                    [service.offers_stream, service.offers_download],
                    [service.stream, service.download],
                )
            })
            .collect();

        assert_eq!(
            told,
            [
                (
                    "subsonic".to_owned(),
                    "Subsonic".to_owned(),
                    [true, true],
                    [true, false]
                ),
                (
                    "jellyfin".to_owned(),
                    "Jellyfin".to_owned(),
                    [true, true],
                    [true, true]
                ),
            ]
        );
    }

    #[test]
    fn a_service_that_may_not_stream_is_browsed_and_downloaded_from_but_plays_nothing() {
        let harness = online();

        harness.player.serve_from(vec![account()]);

        let before = harness.player.served_services();
        let kept = Arc::clone(&harness.player.served.services()[0].asked);

        harness
            .player
            .configure_service_roles(vec![roles("subsonic", false, true)]);
        harness.player.serve_from(vec![account()]);

        let services = harness.player.served_services();
        let location = MediaLocation::from_uri("subsonic:track/so-1").expect("a location");
        let played = harness.player.served.services()[0]
            .plays
            .streamed(&Id::new("so-1").expect("an id"));

        assert!(before[0].plays && before[0].downloads);
        assert!(!services[0].plays && services[0].downloads);
        assert!(matches!(
            played,
            Err(resonate_providers::Error::NotOffered { .. })
        ));
        assert!(
            harness
                .player
                .served
                .streamed_to_keep(&location, None)
                .is_ok()
        );
        assert!(harness.player.served.explore_sources().is_empty());
        assert_eq!(harness.player.services_to_ask().len(), 1);
        assert!(
            harness
                .player
                .served_first_page("subsonic".to_owned())
                .is_ok()
        );
        assert!(!Arc::ptr_eq(
            &kept,
            &harness.player.served.services()[0].plays
        ));
    }

    #[test]
    fn a_service_that_may_not_download_is_played_and_nothing_is_taken_from_it() {
        let harness = online();

        harness
            .player
            .configure_service_roles(vec![roles("subsonic", true, false)]);
        harness.player.serve_from(vec![account()]);

        let services = harness.player.served_services();
        let location = MediaLocation::from_uri("subsonic:track/so-1").expect("a location");
        let sources = harness.player.served.explore_sources();

        probe(&harness.player.sources, &location).expect("the stream plays");

        assert!(services[0].plays && !services[0].downloads);
        assert!(matches!(
            harness.player.served.streamed_to_keep(&location, None),
            Err(Error::NoProvider)
        ));
        assert!(harness.player.services_to_ask().is_empty());
        assert_eq!(sources.catalogs().len(), 1);
        assert!(!sources.catalogs()[0].keeps());
    }

    #[test]
    fn a_service_with_both_roles_off_is_not_served_at_all() {
        let harness = online();

        harness
            .player
            .configure_service_roles(vec![roles("subsonic", false, false)]);
        harness.player.serve_from(vec![account()]);

        assert!(harness.player.served_services().is_empty());
        assert_eq!(
            harness
                .player
                .service_backends(vec![account()])
                .iter()
                .filter(|service| service.set_up)
                .map(|service| service.scheme.as_str())
                .collect::<Vec<_>>(),
            ["subsonic"]
        );
    }

    #[test]
    fn the_algorithm_chosen_picks_only_where_its_service_can_be_asked() {
        let harness = online();
        let algorithm = || harness.player.served.explore_sources().algorithm();

        harness.player.serve_from(vec![account()]);

        let unchosen = algorithm();

        harness
            .player
            .configure_suggestion_algorithm(SuggestedBy::Tidal);

        let without_tidal = algorithm();

        harness
            .player
            .configure_suggestion_algorithm(SuggestedBy::YoutubeMusic);

        let youtube_music = algorithm();

        harness
            .player
            .serve_from(vec![of(MusicProvider::HifiApi, String::new())]);
        harness
            .player
            .configure_suggestion_algorithm(SuggestedBy::Tidal);

        assert_eq!(unchosen, SuggestionAlgorithm::Resonate);
        assert_eq!(without_tidal, SuggestionAlgorithm::Resonate);
        assert_eq!(youtube_music, SuggestionAlgorithm::YoutubeMusic);
        assert_eq!(algorithm(), SuggestionAlgorithm::Tidal);
    }

    #[test]
    fn without_a_server_nothing_is_browsed() {
        let harness = online();

        assert!(harness.player.served_services().is_empty());
        assert!(matches!(
            harness.player.served_first_page("subsonic".to_owned()),
            Err(Error::NoServedServer)
        ));
    }

    #[test]
    fn a_server_is_browsed_from_its_artists_to_its_songs_and_each_has_its_cover() {
        let harness = online();

        harness.player.serve_from(vec![account()]);

        let artists = harness
            .player
            .served_first_page("subsonic".to_owned())
            .expect("the artists")
            .artists;
        let albums = harness
            .player
            .served_albums(artists[0].uri.clone())
            .expect("the albums");
        let songs = harness
            .player
            .served_songs(albums[0].uri.clone())
            .expect("the songs");
        let found = harness
            .player
            .served_search("subsonic".to_owned(), "pillow".to_owned())
            .expect("a search");
        let picture = harness
            .player
            .served_cover(albums[0].uri.clone(), albums[0].cover.clone(), 300)
            .expect("a cover");
        let expanded = harness
            .player
            .served_song_uris(artists[0].uri.clone())
            .expect("the songs of an artist");

        assert_eq!(artists[0].uri, "subsonic:artist/ar-1");
        assert_eq!(artists[0].albums, Some(1));
        assert_eq!(albums[0].uri, "subsonic:album/al-1");
        assert_eq!(albums[0].year, Some(1971));
        assert_eq!(
            songs
                .iter()
                .map(|song| song.uri.as_str())
                .collect::<Vec<_>>(),
            ["subsonic:track/so-1", "subsonic:track/so-2"]
        );
        assert_eq!(songs[0].duration_ms, Some(2000));
        assert_eq!(found.songs[0].title, "Small Mercies");
        assert_eq!(picture, PICTURE);
        assert_eq!(expanded.len(), 2);
    }

    #[test]
    fn an_artist_being_expanded_stops_before_its_first_album_when_the_accounts_move() {
        let harness = online();
        let held = Arc::new(AtomicBool::new(true));
        let arrived = Arc::new(AtomicBool::new(false));

        let (server, asked) = fake_arriving(Arc::clone(&held), Arc::clone(&arrived));

        harness
            .player
            .serve_from(vec![of(MusicProvider::Subsonic, server)]);

        let expanded = thread::scope(|scope| {
            let expanding = scope.spawn(|| {
                harness
                    .player
                    .served_song_uris("subsonic:artist/ar-1".to_owned())
            });

            while !arrived.load(Ordering::Acquire) {
                thread::sleep(LOOKED_AGAIN_AFTER);
            }

            harness.player.serve_from(Vec::new());
            held.store(false, Ordering::Release);
            expanding.join().expect("the expansion ran")
        });

        assert!(expanded.is_err());
        assert!(
            asked.lock().iter().all(|line| !line.contains("/getAlbum")),
            "an album was asked after the accounts moved"
        );
    }

    fn device_ids_signed_in_under(asked: &Mutex<Vec<String>>) -> Vec<String> {
        asked
            .lock()
            .iter()
            .filter(|line| line.contains("/Users/AuthenticateByName"))
            .filter_map(|line| line.split("DeviceId=\"").nth(1))
            .filter_map(|rest| rest.split('"').next())
            .map(str::to_owned)
            .collect()
    }

    #[test]
    fn a_phone_signing_in_twice_to_jellyfin_sends_one_device_id() {
        let harness = online();
        let (server, asked) = fake_asked();
        let account = of(MusicProvider::Jellyfin, server.clone());

        harness.player.serve_from(vec![account.clone()]);
        harness
            .player
            .served_first_page("jellyfin".to_owned())
            .expect("the first sign-in browses");

        let minted = harness.player.minted_jellyfin_devices();

        assert_eq!(minted.len(), 1);
        assert_eq!(minted[0].server, server);
        assert_eq!(minted[0].user, "listener");
        assert!(harness.player.minted_jellyfin_devices().is_empty());

        let unstored = DownloadAccount {
            password: "another".to_owned(),
            ..account.clone()
        };

        harness.player.serve_from(vec![unstored]);
        harness
            .player
            .served_first_page("jellyfin".to_owned())
            .expect("the second sign-in browses");

        assert!(harness.player.minted_jellyfin_devices().is_empty());

        let stored = DownloadAccount {
            device: minted[0].device.clone(),
            ..account
        };

        harness.player.serve_from(vec![stored]);
        harness
            .player
            .served_first_page("jellyfin".to_owned())
            .expect("the third sign-in browses");

        assert!(harness.player.minted_jellyfin_devices().is_empty());
        assert_eq!(
            device_ids_signed_in_under(&asked),
            vec![minted[0].device.clone(); 3]
        );
    }

    #[test]
    fn a_jellyfin_server_is_browsed_and_its_song_is_queued_and_played() {
        let harness = online();

        harness
            .player
            .serve_from(vec![of(MusicProvider::Jellyfin, fake())]);

        let services = harness.player.served_services();
        let artists = harness
            .player
            .served_first_page("jellyfin".to_owned())
            .expect("the artists")
            .artists;
        let albums = harness
            .player
            .served_albums(artists[0].uri.clone())
            .expect("the albums");
        let songs = harness
            .player
            .served_songs(albums[0].uri.clone())
            .expect("the songs");
        let loaded = harness
            .player
            .load_served(vec![songs[0].uri.clone()], 0, false);

        assert_eq!(
            (services[0].scheme.as_str(), services[0].title.as_str()),
            ("jellyfin", "Jellyfin")
        );
        assert_eq!(artists[0].uri, "jellyfin:artist/jar-1");
        assert_eq!(albums[0].uri, "jellyfin:album/jal-1");
        assert_eq!(songs[0].uri, "jellyfin:track/jso-1");
        assert_eq!(songs[0].duration_ms, Some(2000));
        assert_eq!(songs[0].format.as_deref(), Some("wav"));

        loaded.expect("a paused load");
    }

    #[test]
    fn every_service_set_is_offered_and_each_is_searched_and_played_from_its_own_uris() {
        let harness = online();

        harness
            .player
            .serve_from(vec![account(), monochrome(), account()]);

        let services = harness.player.served_services();
        let first = harness
            .player
            .served_first_page("monochrome".to_owned())
            .expect("a first page");
        let found = harness
            .player
            .served_search("monochrome".to_owned(), "slow water".to_owned())
            .expect("a search");

        harness
            .player
            .add_served_to_queue(vec![found.songs[0].uri.clone()])
            .expect("a song queued");

        let queue = harness.player.queue().expect("the queue");
        let info = probe(
            &harness.player.sources,
            &MediaLocation::from_uri(&found.songs[0].uri).expect("a location"),
        )
        .expect("the song probes off the service");
        let refused = harness
            .player
            .served_albums("monochrome:artist/1".to_owned());

        assert_eq!(
            services,
            [
                ServedService {
                    scheme: "subsonic".to_owned(),
                    title: "Subsonic".to_owned(),
                    favourites: true,
                    plays: true,
                    downloads: true,
                    radio: false,
                },
                ServedService {
                    scheme: "monochrome".to_owned(),
                    title: "Monochrome".to_owned(),
                    favourites: false,
                    plays: true,
                    downloads: true,
                    radio: false,
                },
            ]
        );
        assert_eq!(first, ServedFound::default());
        assert_eq!(
            found
                .songs
                .iter()
                .map(|song| song.uri.as_str())
                .collect::<Vec<_>>(),
            ["monochrome:track/77"]
        );
        assert_eq!(queue[0].title, "Slow Water");
        assert_eq!(queue[0].artist, "Example Band");
        assert_eq!(info.spec.rate.hz(), RATE);
        assert!(matches!(refused, Err(Error::InvalidUri)));
    }

    #[test]
    fn a_service_declined_as_hosted_is_not_served_and_a_service_no_longer_given_goes() {
        let harness = online();
        let hosted = DownloadAccount {
            server: String::new(),
            ..monochrome()
        };

        harness.player.configure_hosted_services(false);
        harness.player.serve_from(vec![account(), hosted.clone()]);

        let declined = harness.player.served_services();

        harness.player.configure_hosted_services(true);
        harness.player.serve_from(vec![hosted]);

        let allowed = harness.player.served_services();

        assert_eq!(declined.len(), 1);
        assert_eq!(declined[0].scheme, "subsonic");
        assert_eq!(allowed.len(), 1);
        assert_eq!(allowed[0].scheme, "monochrome");
        assert!(matches!(
            harness.player.served_first_page("subsonic".to_owned()),
            Err(Error::NoServedServer)
        ));
    }

    #[test]
    fn a_blank_account_serves_nothing_and_a_uri_of_another_kind_is_invalid() {
        let harness = online();

        harness.player.serve_from(vec![DownloadAccount {
            password: " ".to_owned(),
            ..account()
        }]);

        assert!(matches!(
            harness.player.served_first_page("subsonic".to_owned()),
            Err(Error::NoServedServer)
        ));

        harness.player.serve_from(vec![account()]);

        assert!(matches!(
            harness
                .player
                .served_albums("subsonic:album/al-1".to_owned()),
            Err(Error::InvalidUri)
        ));
        assert!(matches!(
            harness
                .player
                .served_albums("content://test/a.wav".to_owned()),
            Err(Error::InvalidUri)
        ));
    }

    #[test]
    fn library_and_served_songs_are_loaded_together_in_the_order_asked() {
        let harness = online();

        harness.player.serve_from(vec![account()]);

        let songs = harness
            .player
            .served_songs("subsonic:album/al-1".to_owned())
            .expect("the songs");

        harness
            .player
            .load_songs(
                vec![
                    QueueSong::Served {
                        uri: songs[0].uri.clone(),
                    },
                    QueueSong::Library {
                        id: harness.song('a').id,
                    },
                    QueueSong::Served {
                        uri: songs[1].uri.clone(),
                    },
                    QueueSong::Library {
                        id: harness.song('b').id,
                    },
                ],
                1,
                false,
            )
            .expect("a mixed load");

        let queue = harness.player.queue().expect("the queue");
        let snapshot = harness.player.snapshot().expect("a snapshot");
        let rows: std::collections::BTreeSet<Option<u64>> =
            queue.iter().map(|track| track.queue_id).collect();

        assert_eq!(
            queue
                .iter()
                .map(|track| track.title.as_str())
                .collect::<Vec<_>>(),
            ["Paper Boats", "a", "Small Mercies", "b"]
        );
        assert_eq!(rows.len(), 4);
        assert!(rows.iter().all(Option::is_some));
        assert_eq!(snapshot.queue_index, 1);
    }

    #[test]
    fn served_songs_are_queued_named_and_opened_by_the_players_sources() {
        let harness = online();

        harness.player.serve_from(vec![account()]);

        let songs = harness
            .player
            .served_songs("subsonic:album/al-1".to_owned())
            .expect("the songs");
        let uris: Vec<String> = songs.iter().map(|song| song.uri.clone()).collect();

        harness
            .player
            .load_served(uris.clone(), 0, false)
            .expect("a paused load");
        harness.settled(|_| harness.player.queue().is_ok_and(|queue| queue.len() == 2));
        harness
            .player
            .add_to_queue(harness.ids("a"))
            .expect("a song of the library");
        harness
            .player
            .add_served_to_queue(vec![uris[1].clone()])
            .expect("an append");
        harness
            .player
            .play_served_next(vec![uris[0].clone()])
            .expect("a play next");

        let queue = harness.player.queue().expect("the queue");
        let info = probe(
            &harness.player.sources,
            &MediaLocation::from_uri(&uris[0]).expect("a location"),
        )
        .expect("the song probes off the server");

        assert_eq!(
            queue
                .iter()
                .map(|track| track.title.as_str())
                .collect::<Vec<_>>(),
            [
                "Paper Boats",
                "Paper Boats",
                "Small Mercies",
                "a",
                "Small Mercies"
            ]
        );
        assert!(queue.iter().all(|track| track.queue_id.is_some()));
        assert_eq!(queue[0].artist, "Example Band");
        assert_eq!(queue[0].duration_ms, 2000);
        assert_eq!(info.spec.rate.hz(), RATE);

        harness
            .player
            .save()
            .expect("a save over a queue holding served songs");
    }

    #[test]
    fn a_queue_holding_served_songs_is_kept_with_their_names_and_resumed_from_their_uris() {
        let harness = online();

        harness.player.serve_from(vec![account()]);

        let songs = harness
            .player
            .served_songs("subsonic:album/al-1".to_owned())
            .expect("the songs");

        harness
            .player
            .load_served(vec![songs[0].uri.clone()], 0, false)
            .expect("a paused load");
        harness
            .player
            .add_to_queue(harness.ids("a"))
            .expect("a song of the library");
        harness
            .player
            .add_served_to_queue(vec![songs[1].uri.clone()])
            .expect("an append");

        harness.settled(|_| {
            harness.player.save().expect("a save");
            !harness
                .player
                .catalog
                .resume_rows_of(ZoneId::FIRST)
                .expect("the kept queue")
                .0
                .is_empty()
        });

        let (arranged, _) = harness
            .player
            .catalog
            .resume_rows_of(ZoneId::FIRST)
            .expect("the kept queue");
        let row = arranged.row;
        let kept: Vec<KeptRow> = arranged.rows.into_iter().map(|laid| laid.row).collect();

        harness.player.serve_from(Vec::new());
        harness.player.serve_from(vec![account()]);
        harness
            .player
            .resume_saved_in(ZoneId::FIRST)
            .expect("a resumption");

        let queue = harness.player.queue().expect("the queue");

        assert_eq!(kept.len(), 3);
        assert_eq!(row, 0);
        assert!(matches!(
            &kept[0],
            KeptRow::Served(KeptServed { song, .. }) if song.title == "Paper Boats"
        ));
        assert!(matches!(kept[1], KeptRow::Document(_)));
        assert_eq!(
            queue
                .iter()
                .map(|track| (track.title.as_str(), track.uri.as_str()))
                .collect::<Vec<_>>(),
            [
                ("Paper Boats", "subsonic:track/so-1"),
                ("a", queue[1].uri.as_str()),
                ("Small Mercies", "subsonic:track/so-2"),
            ]
        );
        assert_eq!(queue[0].artist, "Example Band");
    }

    #[test]
    fn a_song_played_in_place_lands_where_a_jump_or_a_seek_while_it_opens_asks() {
        let held = Arc::new(AtomicBool::new(false));
        let harness = online();

        harness.player.serve_from(vec![of(
            MusicProvider::Subsonic,
            fake_held_by(Arc::clone(&held)).0,
        )]);

        let uris: Vec<String> = harness
            .player
            .served_songs("subsonic:album/al-1".to_owned())
            .expect("the songs")
            .into_iter()
            .map(|song| song.uri)
            .collect();
        let zone_player = harness.player.playing.player().expect("an open player");
        let engine = &zone_player;
        let landed_at = |row: u32| {
            move |snapshot: &crate::Snapshot| {
                snapshot.queue_index == row
                    && snapshot.position_ms > 0
                    && engine.state().current.is_some()
            }
        };

        harness
            .player
            .load_served(uris, 0, false)
            .expect("a paused load");
        harness.settled(|_| engine.state().current.is_some());
        harness
            .player
            .jump_to_at(1, 700)
            .expect("a jump with a place");

        let jumped = harness.settled(landed_at(1));

        held.store(true, Ordering::Release);
        harness.player.jump_to(0).expect("a jump back");

        let opening = harness.settled(|_| engine.state().current.is_none());

        harness
            .player
            .seek(1_200)
            .expect("a seek while the song opens");
        held.store(false, Ordering::Release);

        let sought = harness.settled(landed_at(0));

        assert_eq!(
            jumped.current.as_ref().map(|current| current.rate),
            Some(0),
            "{jumped:?}"
        );
        assert!(
            (650..750).contains(&jumped.position_ms),
            "landed at {}",
            jumped.position_ms
        );
        assert_eq!(opening.queue_index, 0);
        assert!(
            (1_150..1_250).contains(&sought.position_ms),
            "landed at {}",
            sought.position_ms
        );
    }

    #[test]
    fn a_uri_that_is_not_a_song_is_refused_to_the_queue() {
        let harness = online();

        harness.player.serve_from(vec![account()]);

        let loaded = harness
            .player
            .load_served(vec!["subsonic:album/al-1".to_owned()], 0, true);

        assert!(matches!(loaded, Err(Error::InvalidUri)));
    }

    fn listened_to(harness: &Harness, uri: &str, seconds: u64) {
        let rows = harness
            .player
            .playing
            .player()
            .expect("an open player")
            .queued()
            .rows;
        let id: TrackId = rows.get(0).expect("a queue row").id;
        let rate = SampleRate::HZ_44100;
        let frames = |count: u64| Frames(u64::from(rate.hz()) * count);

        for position in [0, seconds / 2, seconds] {
            let state = PlayerState {
                playback: PlaybackState::Playing,
                current: Some(TrackState {
                    id,
                    source: StreamSpec::new(rate, ChannelLayout::Stereo, SampleFormat::S16),
                    position: frames(position),
                    duration: Some(frames(seconds)),
                    looped: None,
                }),
                queue_position: Some(0),
                ..PlayerState::default()
            };

            harness
                .player
                .count_listening(ZoneId::FIRST, &state, &rows)
                .expect("a listen counted");
        }

        assert_eq!(
            harness.player.queue().expect("the queue")[0].uri,
            uri,
            "the queue holds the song heard"
        );
    }

    #[test]
    fn a_song_played_in_place_is_a_counted_listen_in_the_totals_and_the_days_and_told_to_no_one() {
        let harness = online();

        harness.player.serve_from(vec![account()]);

        let uri = "subsonic:track/so-1".to_owned();

        harness
            .player
            .served_songs("subsonic:album/al-1".to_owned())
            .expect("the songs");
        harness
            .player
            .load_served(vec![uri.clone()], 0, false)
            .expect("a paused load");
        harness.settled(|_| harness.player.queue().is_ok_and(|queue| queue.len() == 1));

        listened_to(&harness, &uri, 4);
        harness.player.finish_listening().expect("a listen settled");

        let statistics = harness.player.statistics(0).expect("the statistics");
        let detail = harness
            .player
            .listening_detail(0, 10, "UTC".to_owned(), 0)
            .expect("the detail");
        let kept: Vec<(Option<i64>, Option<String>, i64, i64)> = {
            let connection = harness.player.catalog.0.lock();
            let mut query = connection
                .prepare("SELECT track, served, heard_ms, counted FROM listens ORDER BY id")
                .expect("a query");
            query
                .query_map([], |row| {
                    Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?))
                })
                .expect("listens")
                .collect::<rusqlite::Result<_>>()
                .expect("rows")
        };

        assert_eq!(kept, [(None, Some(uri), 4_000, 1)]);
        assert_eq!(statistics.plays, 1);
        assert_eq!(statistics.listened_ms, 4_000);
        assert!(statistics.top_tracks.is_empty());
        assert_eq!(detail.songs_heard, 1);
        assert_eq!(detail.days.iter().map(|day| day.plays).sum::<u64>(), 1);
        assert!(detail.artists.is_empty() && detail.albums.is_empty());
        assert!(
            harness
                .player
                .catalog
                .0
                .lock()
                .query_row(
                    "SELECT count(*) FROM listens l JOIN documents d ON d.id = l.track",
                    [],
                    |row| row.get::<_, i64>(0)
                )
                .is_ok_and(|joined| joined == 0)
        );
    }

    #[test]
    fn a_service_with_an_account_marks_its_songs_and_one_without_draws_no_star() {
        let harness = online();

        harness.player.serve_from(vec![account(), monochrome()]);

        let services = harness.player.served_services();
        let starring = harness
            .player
            .served_songs("subsonic:album/al-1".to_owned())
            .expect("the songs");
        let unstarring = harness
            .player
            .served_search("monochrome".to_owned(), "slow water".to_owned())
            .expect("a search")
            .songs;

        assert_eq!(
            services
                .iter()
                .map(|service| service.favourites)
                .collect::<Vec<_>>(),
            [true, false]
        );
        assert_eq!(starring[0].favourite, Some(false));
        assert_eq!(unstarring[0].favourite, None);
        assert!(matches!(
            harness
                .player
                .favour_served_song(unstarring[0].uri.clone(), true),
            Err(Error::ProviderUnreadable { .. })
        ));
    }

    #[test]
    fn a_song_is_starred_and_unstarred_by_the_services_own_call_and_drawn_so_until_the_accounts_move()
     {
        let harness = online();
        let (server, asked) = fake_asked();

        harness
            .player
            .serve_from(vec![of(MusicProvider::Subsonic, server)]);

        let uri = "subsonic:track/so-1".to_owned();

        harness
            .player
            .served_songs("subsonic:album/al-1".to_owned())
            .expect("the songs");
        harness
            .player
            .load_served(vec![uri.clone()], 0, false)
            .expect("a paused load");
        harness.settled(|_| harness.player.queue().is_ok_and(|queue| queue.len() == 1));

        harness
            .player
            .favour_served_song(uri.clone(), true)
            .expect("a star");

        let starred = harness
            .player
            .served_songs("subsonic:album/al-1".to_owned())
            .expect("the songs again");
        let playing = harness.player.queue().expect("the queue");

        harness
            .player
            .favour_served_song(uri.clone(), false)
            .expect("a star taken out");

        let unstarred = harness
            .player
            .served_songs("subsonic:album/al-1".to_owned())
            .expect("the songs once more");

        let calls: Vec<String> = asked
            .lock()
            .iter()
            .filter(|call| call.contains("/star") || call.contains("/unstar"))
            .cloned()
            .collect();

        assert_eq!(calls.len(), 2);
        assert!(
            calls[0].contains("/star?") && calls[0].contains("id=so-1"),
            "{calls:?}"
        );
        assert!(
            calls[1].contains("/unstar?") && calls[1].contains("id=so-1"),
            "{calls:?}"
        );
        assert_eq!(starred[0].favourite, Some(true));
        assert_eq!(starred[1].favourite, Some(false));
        assert!(playing[0].favourite);
        assert_eq!(unstarred[0].favourite, Some(false));
    }

    #[test]
    fn a_star_is_refused_for_a_uri_that_is_no_song_and_while_online_is_off() {
        let harness = online();

        harness.player.serve_from(vec![account()]);

        let album = harness
            .player
            .favour_served_song("subsonic:album/al-1".to_owned(), true);
        let document = harness
            .player
            .favour_served_song("content://test/a.wav".to_owned(), true);

        harness.player.configure_online(false);

        let offline = harness
            .player
            .favour_served_song("subsonic:track/so-1".to_owned(), true);

        assert!(matches!(album, Err(Error::InvalidUri)));
        assert!(matches!(document, Err(Error::InvalidUri)));
        assert!(matches!(offline, Err(Error::OnlineOff)));
    }

    struct Mixing;

    impl PlaysInPlace for Mixing {
        fn scheme(&self) -> &resonate_core::SourceId {
            static TIDAL: std::sync::LazyLock<resonate_core::SourceId> =
                std::sync::LazyLock::new(|| resonate_core::SourceId::new("tidal").expect("a name"));
            &TIDAL
        }

        fn title(&self) -> &'static str {
            "TIDAL"
        }

        fn artists(&self) -> resonate_providers::Result<Vec<Artist>> {
            Ok(Vec::new())
        }

        fn artist(&self, _: &Id) -> resonate_providers::Result<resonate_providers::ArtistAlbums> {
            Err(resonate_providers::not_offered(
                self.scheme(),
                resonate_providers::ProviderOp::Browse,
            ))
        }

        fn album(&self, _: &Id) -> resonate_providers::Result<resonate_providers::AlbumSongs> {
            Err(resonate_providers::not_offered(
                self.scheme(),
                resonate_providers::ProviderOp::Browse,
            ))
        }

        fn mix(&self, id: &Id) -> resonate_providers::Result<resonate_providers::MixSongs> {
            Ok(resonate_providers::MixSongs {
                mix: Mix {
                    id: id.clone(),
                    name: "My Mix 1".to_owned(),
                    subtitle: None,
                },
                songs: vec![Song {
                    title: "Slow Water".to_owned(),
                    ..Song::only(Id::new("12").expect("an id"))
                }],
            })
        }

        fn search(&self, _: &str) -> resonate_providers::Result<Found> {
            Ok(Found::default())
        }

        fn streamed(&self, _: &Id) -> resonate_providers::Result<Streamed> {
            Err(resonate_providers::not_offered(
                self.scheme(),
                resonate_providers::ProviderOp::Stream,
            ))
        }

        fn cover(&self, _: &Id, _: u32) -> resonate_providers::Result<Vec<u8>> {
            Ok(Vec::new())
        }

        fn cover_of(&self, _: &Named) -> resonate_providers::Result<Id> {
            Err(resonate_providers::not_offered(
                self.scheme(),
                resonate_providers::ProviderOp::Cover,
            ))
        }
    }

    #[test]
    fn a_mix_is_shown_to_the_phones_among_the_albums_and_opens_to_its_songs_by_its_uri() {
        let service = Service::new(
            Planned {
                account: of(MusicProvider::Tidal, String::new()),
                reachable: Reachable::Tidal(resonate_library::TidalLogin {
                    client_id: "client".to_owned(),
                    client_secret: None,
                    refresh_token: "token".to_owned(),
                }),
                roles: Roles::BOTH,
            },
            Arc::new(Mixing),
        );
        let found = Found {
            mixes: vec![Mix {
                id: Id::new("0a1b").expect("an id"),
                name: "My Mix 1".to_owned(),
                subtitle: Some("Example Band and more".to_owned()),
            }],
            ..Found::default()
        };

        let shown = service.found_of(found);
        let named = service.named(&shown.albums[0].uri).expect("a mix");
        let songs = service.plays.songs_of(&named).expect("the mix's songs");

        assert_eq!(shown.albums[0].uri, "tidal:mix/0a1b");
        assert_eq!(shown.albums[0].name, "My Mix 1");
        assert_eq!(
            shown.albums[0].artist.as_deref(),
            Some("Example Band and more")
        );
        assert!(matches!(named, Named::Mix(_)));
        assert_eq!(songs[0].title, "Slow Water");
    }

    #[test]
    fn explore_playlists_weave_mix_queue_and_remember_downloads_for_streamed_songs() {
        let mut harness = online();
        let (server, asked) = fake_asked();
        let account = of(MusicProvider::Jellyfin, server);

        harness.player.serve_from(vec![account.clone()]);

        let mut local = harness.songs[0].clone();

        local.artist = "Example Band".to_owned();
        local.title = "A Local Song".to_owned();
        local.genre = "Progressive Rock".to_owned();
        harness
            .player
            .catalog
            .upsert(local.clone())
            .expect("a seed");

        let feed = harness
            .player
            .explore_playlists(String::new(), 0, false)
            .expect("explore playlists are generated");
        let calls_after_first = asked.lock().len();

        assert!(calls_after_first > 0);
        assert_eq!(feed.services, 1);
        assert_eq!(feed.failed, 0);
        assert!(!feed.playlists.is_empty());

        let first = &feed.playlists[0];

        assert_eq!(first.id, "discover-mix");
        assert_eq!(first.songs.len(), 1);

        let offer = &first.songs[0];

        assert_eq!(offer.song.uri, "jellyfin:track/jso-1");

        let remembered = harness
            .player
            .explore_download_for(offer.song.uri.clone())
            .expect("the download offer is remembered for queue and now playing");

        assert_eq!(remembered.song.title, "Paper Boats");
        assert_eq!(
            remembered.download.served.as_deref(),
            Some("jellyfin:track/jso-1")
        );

        let woven = harness
            .player
            .weave_mix_queue(vec![local.id], vec![offer.clone()], false)
            .expect("local and streamed songs weave together");

        assert_eq!(
            woven,
            vec![
                QueueSong::Library { id: local.id },
                QueueSong::Served {
                    uri: "jellyfin:track/jso-1".to_owned(),
                },
            ]
        );

        Arc::get_mut(&mut harness.player)
            .expect("the sole holder of the player")
            .served = Arc::new(Served::default());
        harness.player.serve_from(vec![account]);

        let cached = harness
            .player
            .explore_playlists(String::new(), 0, false)
            .expect("fresh in-memory cache reads persisted explore playlists from catalog");

        assert_eq!(cached, feed);
        assert_eq!(asked.lock().len(), calls_after_first);

        let refreshed = harness
            .player
            .explore_playlists(String::new(), 0, true)
            .expect("explicit refresh queries the service again");

        assert_eq!(refreshed, feed);
        assert!(asked.lock().len() > calls_after_first);
    }
}
