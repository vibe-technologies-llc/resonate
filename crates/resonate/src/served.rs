use std::path::PathBuf;
#[cfg(feature = "online")]
use std::sync::Arc;

#[cfg(all(feature = "ui", feature = "online"))]
use parking_lot::Mutex;
#[cfg(feature = "online")]
use parking_lot::RwLock;
use resonate_codec::Sources;
use resonate_core::MediaLocation;
#[cfg(feature = "online")]
use resonate_core::SourceId;
#[cfg(feature = "online")]
use resonate_core::Switch;
#[cfg(feature = "online")]
use resonate_library::PlayedInPlace;
#[cfg(feature = "online")]
use resonate_providers::{Album, Artist, Found, Id, Mix, Named, PlaysInPlace, Song};

#[cfg(feature = "online")]
use crate::providers::{self, InPlace};
use crate::{
    cli::BrowsingArgs,
    config::Config,
    error::{Error, Result},
};
#[cfg(feature = "online")]
use crate::{
    table::Table,
    words::{self, columns},
};

#[cfg(feature = "online")]
const PLAYED_IN_PLACE: [&str; 8] = [
    "subsonic",
    "jellyfin",
    "tidal",
    "resonate",
    "hifi-api",
    "monochrome",
    "ytmusic",
    "dlna",
];

#[cfg(feature = "online")]
const NEVER_STREAMED: [&str; 1] = [resonate_spotify::SCHEME];

#[cfg(feature = "online")]
pub fn is_played_in_place(scheme: &SourceId) -> bool {
    *scheme == SourceId::local() || PLAYED_IN_PLACE.contains(&scheme.as_str())
}

#[cfg(not(feature = "online"))]
pub const fn is_played_in_place(_scheme: &resonate_core::SourceId) -> bool {
    true
}

#[derive(Clone, Default)]
pub struct Served {
    #[cfg(feature = "online")]
    slot: Arc<RwLock<InPlace>>,
    #[cfg(feature = "online")]
    live: bool,
    #[cfg(all(feature = "ui", feature = "online"))]
    settings: Option<PathBuf>,
}

impl Served {
    #[cfg(all(feature = "online", feature = "sync"))]
    pub fn services(&self) -> InPlace {
        self.slot.read().clone()
    }

    #[cfg(all(not(feature = "online"), feature = "sync"))]
    pub fn services(&self) -> Vec<std::sync::Arc<dyn resonate_providers::PlaysInPlace>> {
        Vec::new()
    }

    #[cfg(feature = "online")]
    pub fn of(config: &Config, settings: Option<PathBuf>) -> Self {
        Self::over(providers::in_place_named(config, settings), false)
    }

    #[cfg(not(feature = "online"))]
    pub fn of(_config: &Config, _settings: Option<PathBuf>) -> Self {
        Self {}
    }

    #[cfg(feature = "online")]
    fn over(services: InPlace, live: bool) -> Self {
        Self {
            slot: Arc::new(RwLock::new(services)),
            live,
            #[cfg(feature = "ui")]
            settings: None,
        }
    }

    #[cfg(all(feature = "ui", feature = "online"))]
    pub fn for_the_window(config: &Config, settings: Option<PathBuf>) -> Self {
        Self {
            settings: settings.clone(),
            ..Self::over(
                providers::in_place_named_for_the_window(config, settings),
                true,
            )
        }
    }

    #[cfg(all(feature = "ui", not(feature = "online")))]
    pub fn for_the_window(_config: &Config, _settings: Option<PathBuf>) -> Self {
        Self {}
    }

    #[cfg(feature = "online")]
    fn schemes(&self) -> Vec<SourceId> {
        if self.live {
            return PLAYED_IN_PLACE
                .iter()
                .filter_map(|scheme| SourceId::new(scheme).ok())
                .collect();
        }
        self.slot
            .read()
            .iter()
            .map(|service| service.scheme().clone())
            .filter(|scheme| !NEVER_STREAMED.contains(&scheme.as_str()))
            .collect()
    }

    #[cfg(feature = "online")]
    pub fn sources(&self, sources: Sources) -> Sources {
        self.schemes().into_iter().fold(sources, |sources, scheme| {
            let slot = Arc::clone(&self.slot);
            sources.and(Arc::new(PlayedInPlace::new(scheme, move |scheme| {
                serving(&slot.read(), scheme)
            })))
        })
    }

    #[cfg(not(feature = "online"))]
    pub fn sources(&self, sources: Sources) -> Sources {
        sources
    }

    #[cfg(feature = "online")]
    pub fn songs_at(
        &self,
        location: &MediaLocation,
        cancelled: &(dyn Fn() -> bool + Sync),
    ) -> Option<Vec<MediaLocation>> {
        let service = serving(&self.slot.read(), location.source())?;

        if !service.plays_songs() {
            tracing::warn!(%location, "this service's songs are not played from here");
            return Some(Vec::new());
        }

        let named = service.named_by(location)?;

        if let Named::Song(_) = named {
            return Some(vec![location.clone()]);
        }
        match service.songs_until(&named, cancelled) {
            Ok(songs) => Some(
                songs
                    .into_iter()
                    .map(|song| service.location_of(&Named::Song(song.id)))
                    .collect(),
            ),

            Err(error) => {
                tracing::warn!(%error, %location, "the service did not list what was named");
                Some(Vec::new())
            }
        }
    }

    #[cfg(not(feature = "online"))]
    pub fn songs_at(
        &self,
        _location: &MediaLocation,
        _cancelled: &(dyn Fn() -> bool + Sync),
    ) -> Option<Vec<MediaLocation>> {
        None
    }

    #[cfg(all(feature = "ui", feature = "online"))]
    pub fn serving(&self) -> resonate_ui::Serving {
        let slot = Arc::clone(&self.slot);
        let settings = self.settings.clone();
        let adapted: Mutex<Vec<Arc<ServedBy>>> = Mutex::new(Vec::new());
        resonate_ui::Serving::new(move |online| {
            let services = providers::in_place_given(online, settings.clone());
            let mut held = adapted.lock();

            let serving: Vec<Arc<ServedBy>> = services
                .iter()
                .map(|service| {
                    held.iter()
                        .find(|kept| Arc::ptr_eq(&kept.0, service))
                        .cloned()
                        .unwrap_or_else(|| Arc::new(ServedBy(Arc::clone(service))))
                })
                .collect();

            held.clone_from(&serving);
            *slot.write() = services;
            serving
                .into_iter()
                .map(|served| served as Arc<dyn resonate_ui::Serves>)
                .collect()
        })
    }

    #[cfg(all(feature = "ui", not(feature = "online")))]
    pub fn serving(&self) -> resonate_ui::Serving {
        resonate_ui::Serving::none()
    }
}

#[cfg(feature = "online")]
fn serving(services: &[Arc<dyn PlaysInPlace>], scheme: &SourceId) -> Option<Arc<dyn PlaysInPlace>> {
    services
        .iter()
        .find(|service| service.scheme() == scheme)
        .cloned()
}

#[cfg(all(feature = "ui", feature = "online"))]
struct ServedBy(Arc<dyn PlaysInPlace>);

#[cfg(all(feature = "ui", feature = "online"))]
impl ServedBy {
    fn unreadable(&self) -> resonate_providers::Error {
        resonate_providers::Error::Unreadable {
            provider: self.0.scheme().clone(),
            op: resonate_providers::ProviderOp::Browse,
        }
    }

    fn list_and_songs(
        &self,
        list: &MediaLocation,
        songs: &[MediaLocation],
    ) -> resonate_providers::Result<(Id, Vec<Id>)> {
        let Some(Named::Mix(list)) = self.0.named_by(list) else {
            return Err(self.unreadable());
        };
        let songs = songs
            .iter()
            .map(|song| match self.0.named_by(song) {
                Some(Named::Song(id)) => Ok(id),
                _ => Err(self.unreadable()),
            })
            .collect::<resonate_providers::Result<_>>()?;

        Ok((list, songs))
    }

    fn cover_of(cover: Option<Id>) -> Option<resonate_ui::ServedCover> {
        cover.map(|cover| resonate_ui::ServedCover(cover.as_str().to_owned()))
    }

    fn artist(&self, artist: Artist) -> resonate_ui::ServedArtist {
        resonate_ui::ServedArtist {
            location: self.0.location_of(&Named::Artist(artist.id)),
            name: artist.name,
            albums: artist.albums,
            cover: Self::cover_of(artist.cover),
        }
    }

    fn album(&self, album: Album) -> resonate_ui::ServedAlbum {
        resonate_ui::ServedAlbum {
            location: self.0.location_of(&Named::Album(album.id)),
            name: album.name,
            artist: album.artist,
            year: album.year,
            songs: album.songs,
            cover: Self::cover_of(album.cover),
        }
    }

    fn mix(&self, mix: Mix) -> resonate_ui::ServedAlbum {
        resonate_ui::ServedAlbum {
            location: self.0.location_of(&Named::Mix(mix.id)),
            name: mix.name,
            artist: mix.subtitle,
            year: None,
            songs: None,
            cover: None,
        }
    }

    fn found(&self, found: Found) -> resonate_ui::ServedFound {
        resonate_ui::ServedFound {
            artists: found
                .artists
                .into_iter()
                .map(|artist| self.artist(artist))
                .collect(),
            albums: found
                .albums
                .into_iter()
                .map(|album| self.album(album))
                .collect(),
            songs: found
                .songs
                .into_iter()
                .map(|song| self.song(song))
                .collect(),
            mixes: found.mixes.into_iter().map(|mix| self.mix(mix)).collect(),
        }
    }

    fn song(&self, song: Song) -> resonate_ui::ServedSong {
        resonate_ui::ServedSong {
            rating: song.rating,
            location: self.0.location_of(&Named::Song(song.id)),
            title: song.title,
            artists: song.artists,
            album: song.album,
            track: song.track,
            length: song.length,
            format: song.suffix,
            cover: Self::cover_of(song.cover),
            favourite: song.favourite,
        }
    }
}

#[cfg(all(feature = "ui", feature = "online"))]
impl resonate_ui::Serves for ServedBy {
    fn scheme(&self) -> &SourceId {
        self.0.scheme()
    }

    fn title(&self) -> &str {
        self.0.title()
    }

    fn names(&self, location: &MediaLocation) -> bool {
        self.0.named_by(location).is_some()
    }

    fn artists(&self) -> resonate_providers::Result<Vec<resonate_ui::ServedArtist>> {
        Ok(self
            .0
            .artists()?
            .into_iter()
            .map(|artist| self.artist(artist))
            .collect())
    }

    fn albums_of(
        &self,
        artist: &MediaLocation,
    ) -> resonate_providers::Result<Vec<resonate_ui::ServedAlbum>> {
        let Some(Named::Artist(id)) = self.0.named_by(artist) else {
            return Err(self.unreadable());
        };
        Ok(self
            .0
            .artist(&id)?
            .albums
            .into_iter()
            .map(|album| self.album(album))
            .collect())
    }

    fn songs_of(
        &self,
        album: &MediaLocation,
    ) -> resonate_providers::Result<Vec<resonate_ui::ServedSong>> {
        let named = match self.0.named_by(album) {
            Some(named @ (Named::Album(_) | Named::Mix(_))) => named,
            _ => return Err(self.unreadable()),
        };
        Ok(self
            .0
            .songs_of(&named)?
            .into_iter()
            .map(|song| self.song(song))
            .collect())
    }

    fn albums_within(
        &self,
        album: &MediaLocation,
    ) -> resonate_providers::Result<Vec<resonate_ui::ServedAlbum>> {
        let Some(Named::Album(id)) = self.0.named_by(album) else {
            return Err(self.unreadable());
        };
        Ok(self
            .0
            .albums_within(&id)?
            .into_iter()
            .map(|within| self.album(within))
            .collect())
    }

    fn first_page(&self) -> resonate_providers::Result<resonate_ui::ServedFound> {
        Ok(self.found(self.0.first_page()?))
    }

    fn search(&self, words: &str) -> resonate_providers::Result<resonate_ui::ServedFound> {
        Ok(self.found(self.0.search(words)?))
    }

    fn expand(
        &self,
        named: &MediaLocation,
        cancelled: &(dyn Fn() -> bool + Sync),
    ) -> resonate_providers::Result<Vec<MediaLocation>> {
        let Some(named) = self.0.named_by(named) else {
            return Err(self.unreadable());
        };

        if let Named::Song(_) = named {
            return Ok(vec![self.0.location_of(&named)]);
        }
        Ok(self
            .0
            .songs_until(&named, cancelled)?
            .into_iter()
            .map(|song| self.0.location_of(&Named::Song(song.id)))
            .collect())
    }

    fn keeps_favourites(&self) -> bool {
        self.0.keeps_favourites()
    }

    fn plays_songs(&self) -> bool {
        self.0.plays_songs()
    }

    fn delivers_songs(&self) -> bool {
        self.0.delivers_songs()
    }

    fn keeps_songs(&self) -> bool {
        self.0.keeps_songs()
    }

    fn lists_the_network(&self) -> bool {
        self.0.lists_the_network()
    }

    fn favour(&self, song: &MediaLocation, favoured: bool) -> resonate_providers::Result<()> {
        match self.0.named_by(song) {
            Some(Named::Song(id)) => self.0.favour(&id, favoured),
            _ => Err(self.unreadable()),
        }
    }

    fn plays_away(&self) -> bool {
        self.0.plays_away()
    }

    fn favour_named(
        &self,
        named: &MediaLocation,
        favoured: bool,
    ) -> resonate_providers::Result<()> {
        match self.0.named_by(named) {
            Some(named) => self.0.favour_named(&named, favoured),
            None => Err(self.unreadable()),
        }
    }

    fn is_favoured(&self, named: &MediaLocation) -> resonate_providers::Result<Option<bool>> {
        match self.0.named_by(named) {
            Some(named) => self.0.is_favoured(&named),
            None => Err(self.unreadable()),
        }
    }

    fn edits_lists(&self) -> bool {
        self.0.edits_lists()
    }

    fn make_list(&self, name: &str) -> resonate_providers::Result<MediaLocation> {
        let made = self.0.make_list(name)?;
        Ok(self.0.location_of(&made))
    }

    fn add_to_list(
        &self,
        list: &MediaLocation,
        songs: &[MediaLocation],
    ) -> resonate_providers::Result<()> {
        let (list, songs) = self.list_and_songs(list, songs)?;
        self.0.add_to_list(&list, &songs)
    }

    fn remove_from_list(
        &self,
        list: &MediaLocation,
        songs: &[MediaLocation],
    ) -> resonate_providers::Result<()> {
        let (list, songs) = self.list_and_songs(list, songs)?;
        self.0.remove_from_list(&list, &songs)
    }

    fn cover(
        &self,
        of: &MediaLocation,
        known: Option<&resonate_ui::ServedCover>,
        side: u32,
    ) -> resonate_providers::Result<Vec<u8>> {
        let cover = match known {
            Some(known) => Id::new(&known.0).ok_or_else(|| self.unreadable())?,

            None => {
                let named = self.0.named_by(of).ok_or_else(|| self.unreadable())?;
                self.0.cover_of(&named)?
            }
        };
        self.0.cover(&cover, side)
    }
}

#[cfg(feature = "online")]
pub fn browse(
    config: &Config,
    settings: Option<PathBuf>,
    service: Option<&str>,
    wanted: &BrowsingArgs,
) -> Result<()> {
    if !config.is_on(Switch::Online) {
        return Err(Error::OnlineOff);
    }

    let services = providers::in_place_named(config, settings);
    let chosen = chosen(services, service)?;

    for table in tables(chosen.as_ref(), wanted)? {
        said!("{}", table.render());
    }
    Ok(())
}

#[cfg(feature = "online")]
pub fn browse_subsonic(
    config: &Config,
    settings: Option<PathBuf>,
    wanted: &BrowsingArgs,
) -> Result<()> {
    if !config.is_on(Switch::Online) {
        return Err(Error::OnlineOff);
    }

    let services = providers::in_place_named(config, settings);
    let subsonic = chosen(services, Some(SUBSONIC)).map_err(|_| Error::NoSubsonicServer)?;

    for table in tables(subsonic.as_ref(), wanted)? {
        said!("{}", table.render());
    }
    Ok(())
}

#[cfg(not(feature = "online"))]
pub fn browse(
    _config: &Config,
    _settings: Option<PathBuf>,
    _service: Option<&str>,
    _wanted: &BrowsingArgs,
) -> Result<()> {
    Err(Error::NoServed)
}

#[cfg(not(feature = "online"))]
pub fn browse_subsonic(
    _config: &Config,
    _settings: Option<PathBuf>,
    _wanted: &BrowsingArgs,
) -> Result<()> {
    Err(Error::NoServed)
}

#[cfg(feature = "online")]
const SUBSONIC: &str = "subsonic";

#[cfg(feature = "online")]
fn chosen(services: InPlace, asked: Option<&str>) -> Result<Arc<dyn PlaysInPlace>> {
    let Some(asked) = asked else {
        return services
            .into_iter()
            .find(|service| service.scheme().as_str() != resonate_dlna::SCHEME)
            .ok_or(Error::NoServedService);
    };
    let named = asked.trim();
    services
        .into_iter()
        .find(|service| service.scheme().as_str().eq_ignore_ascii_case(named))
        .ok_or_else(|| Error::ServiceNotServed {
            service: named.to_owned(),
        })
}

#[cfg(feature = "online")]
fn tables(service: &dyn PlaysInPlace, wanted: &BrowsingArgs) -> Result<Vec<Table>> {
    if let Some(id) = wanted.artist.as_deref() {
        let held = service.artist(&server_id(service, id)?)?;

        return Ok(vec![albums_table(service, &held.albums)]);
    }

    if let Some(id) = wanted.album.as_deref() {
        let album = server_id(service, id)?;
        let within = service.albums_within(&album)?;
        let held = service.album(&album)?;
        let mut tables = Vec::new();

        if !within.is_empty() {
            tables.push(albums_table(service, &within));
        }

        if !held.songs.is_empty() || tables.is_empty() {
            tables.push(songs_table(service, &held.songs));
        }

        return Ok(tables);
    }

    for (id, favoured) in [
        (wanted.favour.as_deref(), true),
        (wanted.unfavour.as_deref(), false),
    ] {
        if let Some(id) = id {
            let song = server_id(service, id)?;

            service.favour(&song, favoured)?;
            return Ok(vec![favoured_table(service, &song, favoured)]);
        }
    }

    if let Some(id) = wanted.mix.as_deref() {
        let held = service.mix(&server_id(service, id)?)?;

        return Ok(vec![songs_table(service, &held.songs)]);
    }

    let found = match wanted.search.as_deref() {
        Some(words) => service.search(words)?,
        None => service.first_page()?,
    };
    Ok(found_tables(service, &found))
}

#[cfg(feature = "online")]
fn found_tables(service: &dyn PlaysInPlace, found: &Found) -> Vec<Table> {
    let mut tables = Vec::new();

    if !found.artists.is_empty() {
        tables.push(artists_table(service, &found.artists));
    }

    if !found.albums.is_empty() {
        tables.push(albums_table(service, &found.albums));
    }

    if !found.mixes.is_empty() {
        tables.push(mixes_table(service, &found.mixes));
    }

    if !found.songs.is_empty() || tables.is_empty() {
        tables.push(songs_table(service, &found.songs));
    }
    tables
}

#[cfg(feature = "online")]
fn server_id(service: &dyn PlaysInPlace, id: &str) -> Result<Id> {
    let named = MediaLocation::from_uri(id.trim())
        .and_then(|location| service.named_by(&location))
        .map(|named| match named {
            Named::Song(id) | Named::Album(id) | Named::Artist(id) | Named::Mix(id) => id,
        });
    named.or_else(|| Id::new(id)).ok_or(Error::BlankServerId)
}

#[cfg(feature = "online")]
fn uri_of(service: &dyn PlaysInPlace, named: Named) -> String {
    service.location_of(&named).to_uri()
}

#[cfg(feature = "online")]
fn counted(count: Option<u32>) -> String {
    count.map_or_else(|| "-".to_owned(), |count| count.to_string())
}

#[cfg(feature = "online")]
fn artists_table(service: &dyn PlaysInPlace, artists: &[Artist]) -> Table {
    let mut table = Table::new(vec![columns::artist(), columns::albums(), "URI"]);

    for artist in artists {
        table.push(vec![
            artist.name.clone(),
            counted(artist.albums),
            uri_of(service, Named::Artist(artist.id.clone())),
        ]);
    }
    table
}

#[cfg(feature = "online")]
fn albums_table(service: &dyn PlaysInPlace, albums: &[Album]) -> Table {
    let mut table = Table::new(vec![
        columns::album(),
        columns::artist(),
        columns::year(),
        columns::songs(),
        "URI",
    ]);

    for album in albums {
        table.push(vec![
            album.name.clone(),
            album.artist.clone().unwrap_or_else(|| "-".to_owned()),
            album
                .year
                .map_or_else(|| "-".to_owned(), |year| year.to_string()),
            counted(album.songs),
            uri_of(service, Named::Album(album.id.clone())),
        ]);
    }
    table
}

#[cfg(feature = "online")]
fn favoured_table(service: &dyn PlaysInPlace, song: &Id, favoured: bool) -> Table {
    let mut table = Table::new(vec![columns::favourite(), "URI"]);

    table.push(vec![
        if favoured {
            words::served::kept()
        } else {
            words::served::taken_out()
        }
        .to_owned(),
        uri_of(service, Named::Song(song.clone())),
    ]);
    table
}

#[cfg(feature = "online")]
fn mixes_table(service: &dyn PlaysInPlace, mixes: &[Mix]) -> Table {
    let mut table = Table::new(vec![columns::mix(), columns::about(), "URI"]);

    for mix in mixes {
        table.push(vec![
            mix.name.clone(),
            mix.subtitle.clone().unwrap_or_else(|| "-".to_owned()),
            uri_of(service, Named::Mix(mix.id.clone())),
        ]);
    }
    table
}

#[cfg(feature = "online")]
fn songs_table(service: &dyn PlaysInPlace, songs: &[Song]) -> Table {
    let mut table = Table::new(vec![
        "#",
        columns::title(),
        columns::artist(),
        columns::length(),
        columns::format(),
        "URI",
    ]);

    for song in songs {
        table.push(vec![
            counted(song.track),
            song.title.clone(),
            song.artist_line().unwrap_or_else(|| "-".to_owned()),
            crate::playlist::played(song.length),
            song.suffix.clone().unwrap_or_else(|| "-".to_owned()),
            uri_of(service, Named::Song(song.id.clone())),
        ]);
    }
    table
}

#[cfg(all(test, feature = "online"))]
mod tests {
    use std::{
        ffi::OsString,
        io::{self, BufRead, BufReader, Read, Write},
        net::{TcpListener, TcpStream},
        sync::atomic::{AtomicUsize, Ordering},
        thread,
    };

    use base64::{Engine as _, engine::general_purpose::STANDARD};
    use resonate_codec::{DecodeStatus, Decoder, probe};
    use resonate_core::{AudioBuffer, Frames, SampleData, SampleFormat};
    use resonate_monochrome::Monochrome;
    use resonate_subsonic::{Server, Subsonic};
    use resonate_tidal::{Account, Endpoints, HifiApi, MediaHosts, Tidal};

    use super::*;

    const FRAMES_A_BLOCK: usize = 192;
    const BLOCKS: usize = 6;
    const CHANNELS: usize = 2;
    const RATE: u64 = 44_100;
    const BITS: u64 = 16;
    const LAST_STREAMINFO: u8 = 0x80;
    const STREAMINFO_BYTES: u8 = 34;
    const FIXED_BLOCKING: [u8; 2] = [0xFF, 0xF8];
    const A_192_BLOCK_AT_44100: u8 = 0x19;
    const TWO_CHANNELS_OF_16_BITS: u8 = 0x18;
    const VERBATIM: u8 = 0x02;
    const CRC8_POLYNOMIAL: u8 = 0x07;
    const CRC16_POLYNOMIAL: u16 = 0x8005;
    const ALBUM: &str = r#"{"subsonic-response":{"status":"ok","version":"1.16.1","album":{"id":"al-1","name":"Low Tide","song":[{"id":"so-1","title":"One","suffix":"flac"},{"id":"so-2","title":"Two","suffix":"flac"}]}}}"#;
    const TIDAL_ALBUM: &str = r#"{"items":[{"id":11,"title":"One"},{"id":12,"title":"Two"}]}"#;
    const KEY: &str = "Bearer hush";

    fn sample(frame: usize, channel: usize) -> i16 {
        i16::try_from((frame * 37 + channel * 1000) % 20_000).expect("a small sample") - 10_000
    }

    fn crc8(bytes: &[u8]) -> u8 {
        bytes.iter().fold(0, |crc, byte| {
            (0..8).fold(crc ^ byte, |crc, _| {
                (crc << 1) ^ if crc & 0x80 == 0 { 0 } else { CRC8_POLYNOMIAL }
            })
        })
    }

    fn crc16(bytes: &[u8]) -> u16 {
        bytes.iter().fold(0, |crc, byte| {
            (0..8).fold(crc ^ (u16::from(*byte) << 8), |crc, _| {
                (crc << 1)
                    ^ if crc & 0x8000 == 0 {
                        0
                    } else {
                        CRC16_POLYNOMIAL
                    }
            })
        })
    }

    fn flac() -> Vec<u8> {
        let frames = (FRAMES_A_BLOCK * BLOCKS) as u64;
        let block = u16::try_from(FRAMES_A_BLOCK).expect("a small block");
        let mut file = b"fLaC".to_vec();

        file.extend_from_slice(&[LAST_STREAMINFO, 0, 0, STREAMINFO_BYTES]);
        file.extend_from_slice(&block.to_be_bytes());
        file.extend_from_slice(&block.to_be_bytes());
        file.extend_from_slice(&[0; 6]);

        let packed = (RATE << 44) | ((CHANNELS as u64 - 1) << 41) | ((BITS - 1) << 36) | frames;

        file.extend_from_slice(&packed.to_be_bytes());
        file.extend_from_slice(&[0; 16]);

        for nth in 0..BLOCKS {
            let mut frame = FIXED_BLOCKING.to_vec();

            frame.extend_from_slice(&[
                A_192_BLOCK_AT_44100,
                TWO_CHANNELS_OF_16_BITS,
                u8::try_from(nth).expect("a frame number under 128"),
            ]);
            frame.push(crc8(&frame));

            for channel in 0..CHANNELS {
                frame.push(VERBATIM);

                for at in 0..FRAMES_A_BLOCK {
                    frame.extend_from_slice(
                        &sample(nth * FRAMES_A_BLOCK + at, channel).to_be_bytes(),
                    );
                }
            }

            frame.extend_from_slice(&crc16(&frame).to_be_bytes());
            file.extend_from_slice(&frame);
        }
        file
    }

    struct Asked {
        line: String,
        range: Option<usize>,
        authorization: Option<String>,
    }

    impl Asked {
        fn path(&self) -> &str {
            let target = self.line.split(' ').nth(1).unwrap_or_default();
            target.split('?').next().unwrap_or_default()
        }
    }

    enum Answer {
        Json(String),
        Song,
        Missing,
    }

    fn asked_of(reader: &mut BufReader<TcpStream>) -> Option<Asked> {
        let mut line = String::new();

        reader.read_line(&mut line).ok()?;

        let mut range = None;
        let mut authorization = None;
        let mut body_length = 0;

        loop {
            let mut header = String::new();

            match reader.read_line(&mut header) {
                Ok(0) | Err(_) => return None,
                Ok(_) if header == "\r\n" => break,
                Ok(_) => {}
            }

            let Some((name, value)) = header.split_once(':') else {
                continue;
            };
            let value = value.trim();
            match name.to_ascii_lowercase().as_str() {
                "range" => {
                    range = value
                        .strip_prefix("bytes=")
                        .and_then(|from| from.trim_end_matches('-').parse().ok());
                }

                "authorization" => authorization = Some(value.to_owned()),
                "content-length" => body_length = value.parse().unwrap_or(0),
                _ => {}
            }
        }

        io::copy(&mut reader.by_ref().take(body_length), &mut io::sink()).ok()?;
        Some(Asked {
            line,
            range,
            authorization,
        })
    }

    fn answered(stream: TcpStream, file: &[u8], route: &dyn Fn(&Asked, &str) -> Answer, own: &str) {
        let mut reader = BufReader::new(stream);

        let Some(asked) = asked_of(&mut reader) else {
            return;
        };
        let (head, body) = match (route(&asked, own), asked.range) {
            (Answer::Json(body), _) => (
                "200 OK\r\nContent-Type: application/json".to_owned(),
                body.into_bytes(),
            ),
            (Answer::Song, Some(from)) => (
                format!(
                    "206 Partial\r\nContent-Type: audio/flac\r\nContent-Range: bytes {from}-{}/{}",
                    file.len() - 1,
                    file.len()
                ),
                file[from..].to_vec(),
            ),
            (Answer::Song, None) => (
                "200 OK\r\nContent-Type: audio/flac".to_owned(),
                file.to_vec(),
            ),
            (Answer::Missing, _) => (
                "404 Not Found\r\nContent-Type: application/json".to_owned(),
                b"{}".to_vec(),
            ),
        };
        let mut stream = reader.into_inner();

        let _ = write!(
            stream,
            "HTTP/1.1 {head}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
            body.len()
        );
        let _ = stream.write_all(&body);
    }

    fn fake(route: impl Fn(&Asked, &str) -> Answer + Send + Sync + 'static) -> String {
        fake_holding(flac(), route)
    }

    fn fake_holding(
        file: Vec<u8>,
        route: impl Fn(&Asked, &str) -> Answer + Send + Sync + 'static,
    ) -> String {
        let listener = TcpListener::bind("127.0.0.1:0").expect("a local port");
        let url = format!("http://{}", listener.local_addr().expect("a bound address"));
        let own = url.clone();

        thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                answered(stream, &file, &route, &own);
            }
        });
        url
    }

    fn subsonic_url() -> String {
        fake(|asked, _| {
            if asked.path() == "/rest/getAlbum" {
                Answer::Json(ALBUM.to_owned())
            } else {
                Answer::Song
            }
        })
    }

    fn subsonic_at(url: String) -> Arc<dyn PlaysInPlace> {
        Arc::new(Subsonic::at(Server {
            url,
            user: "listener".to_owned(),
            password: "sesame".to_owned(),
        }))
    }

    fn serving() -> Served {
        Served::over(vec![subsonic_at(subsonic_url())], false)
    }

    fn on_loopback() -> MediaHosts {
        MediaHosts {
            scheme: "http".to_owned(),
            domain: "127.0.0.1".to_owned(),
        }
    }

    fn one_flac_playback(own: &str) -> String {
        let manifest = STANDARD.encode(format!(
            r#"{{"mimeType":"audio/flac","codecs":"flac","encryptionType":"NONE","urls":["{own}/media/whole.flac"]}}"#
        ));
        format!(
            r#"{{"assetPresentation":"FULL","manifestMimeType":"application/vnd.tidal.bts","manifest":"{manifest}"}}"#
        )
    }

    fn tidal_serving() -> Served {
        let url = fake(|asked, own| match asked.path() {
            "/auth/token" => Answer::Json(
                r#"{"access_token":"fresh","expires_in":3600,"user":{"countryCode":"GB"}}"#
                    .to_owned(),
            ),
            "/api/albums/7/tracks" => Answer::Json(TIDAL_ALBUM.to_owned()),
            "/api/tracks/11/playbackinfopostpaywall" => Answer::Json(one_flac_playback(own)),
            "/media/whole.flac" => Answer::Song,
            _ => Answer::Missing,
        });
        Served::over(vec![Arc::new(tidal_at(&url))], false)
    }

    fn tidal_at(url: &str) -> Tidal {
        Tidal::at(
            Account {
                client_id: "client".to_owned(),
                client_secret: None,
                refresh_token: "sesame".to_owned(),
            },
            Endpoints {
                auth: format!("{url}/auth/token"),
                device: format!("{url}/auth/device"),
                api: format!("{url}/api/"),
                openapi: format!("{url}/openapi/"),
                images: format!("{url}/images/"),
                media: on_loopback(),
            },
        )
    }

    fn browsing() -> BrowsingArgs {
        BrowsingArgs {
            artist: None,
            album: None,
            mix: None,
            search: None,
            favour: None,
            unfavour: None,
        }
    }

    #[test]
    fn the_terminal_browses_the_service_named_and_a_tidal_accounts_first_page_is_its_favourites() {
        let url = fake(|asked, _| {
            match asked.path() {
            "/auth/token" => Answer::Json(
                r#"{"access_token":"fresh","expires_in":3600,"user":{"countryCode":"GB","userId":42}}"#
                    .to_owned(),
            ),
            "/api/users/42/favorites/albums" => Answer::Json(
                r#"{"items":[{"item":{"id":7,"title":"Low Tide","artist":{"name":"Example Band"}}}]}"#
                    .to_owned(),
            ),
            "/api/users/42/favorites/tracks" => Answer::Json(
                r#"{"items":[{"item":{"id":12,"title":"Slow Water","duration":1412,"artist":{"name":"Example Band"}}}]}"#
                    .to_owned(),
            ),
            _ => Answer::Missing,
        }
        });
        let services: InPlace = vec![subsonic_at(subsonic_url()), Arc::new(tidal_at(&url))];

        let first = chosen(services.clone(), None).expect("the first service set");
        let tidal = chosen(services.clone(), Some(" TIDAL ")).expect("the service named");
        let unset = chosen(services, Some("monochrome"));
        let none = chosen(Vec::new(), None);
        let only_on_the_network =
            chosen(vec![Arc::new(resonate_dlna::Dlna::on_the_network())], None);
        let rendered: Vec<String> = tables(tidal.as_ref(), &browsing())
            .expect("the first page")
            .iter()
            .map(Table::render)
            .collect();

        assert_eq!(first.scheme().as_str(), "subsonic");
        assert_eq!(tidal.scheme().as_str(), "tidal");
        assert!(
            matches!(unset, Err(Error::ServiceNotServed { service }) if service == "monochrome")
        );
        assert!(matches!(none, Err(Error::NoServedService)));
        assert!(matches!(only_on_the_network, Err(Error::NoServedService)));
        assert_eq!(rendered.len(), 2);
        assert!(rendered[0].contains("Low Tide") && rendered[0].contains("tidal:album/7"));
        assert!(rendered[1].contains("Slow Water") && rendered[1].contains("tidal:track/12"));
    }

    #[test]
    fn a_tidal_accounts_favourite_mixes_are_listed_and_browsed_and_a_song_is_favoured_at_the_terminal()
     {
        let url = fake(|asked, _| {
            match asked.path() {
            "/auth/token" => Answer::Json(
                r#"{"access_token":"fresh","expires_in":3600,"user":{"countryCode":"GB","userId":42}}"#
                    .to_owned(),
            ),
            "/api/users/42/favorites/mixes" => Answer::Json(
                r#"{"items":[{"id":"0a1b","title":"My Mix 1","subTitle":"Example Band and more"}]}"#
                    .to_owned(),
            ),
            "/api/mixes/0a1b/items" => Answer::Json(
                r#"{"items":[{"item":{"id":12,"title":"Slow Water","duration":1412,"artist":{"name":"Example Band"}},"type":"track"}]}"#
                    .to_owned(),
            ),
            "/api/users/42/favorites/tracks" => Answer::Json("{}".to_owned()),
            _ => Answer::Missing,
        }
        });
        let tidal = Arc::new(tidal_at(&url));

        let first = tables(tidal.as_ref(), &browsing()).expect("the first page");
        let mix = tables(
            tidal.as_ref(),
            &BrowsingArgs {
                mix: Some("0a1b".to_owned()),
                ..browsing()
            },
        )
        .expect("a mix");
        let favoured = tables(
            tidal.as_ref(),
            &BrowsingArgs {
                favour: Some("12".to_owned()),
                ..browsing()
            },
        )
        .expect("a favourite kept");

        assert_eq!(first.len(), 1);
        assert!(first[0].render().contains("My Mix 1"));
        assert!(first[0].render().contains("Example Band and more"));
        assert!(first[0].render().contains("tidal:mix/0a1b"));
        assert!(
            mix[0].render().contains("Slow Water") && mix[0].render().contains("tidal:track/12")
        );
        assert!(favoured[0].render().contains("kept"));
        assert!(favoured[0].render().contains("tidal:track/12"));
    }

    #[test]
    fn a_subsonic_servers_first_page_at_the_terminal_is_its_album_by_id_and_a_search_finding_nothing_is_one_empty_table()
     {
        let url = fake(|asked, _| match asked.path() {
            "/rest/getAlbum" => Answer::Json(ALBUM.to_owned()),
            "/rest/search3" => Answer::Json(
                r#"{"subsonic-response":{"status":"ok","version":"1.16.1","searchResult3":{}}}"#
                    .to_owned(),
            ),
            _ => Answer::Missing,
        });
        let subsonic = subsonic_at(url);

        let album = tables(
            subsonic.as_ref(),
            &BrowsingArgs {
                album: Some("al-1".to_owned()),
                ..browsing()
            },
        )
        .expect("an album");
        let nothing = tables(
            subsonic.as_ref(),
            &BrowsingArgs {
                search: Some("nothing".to_owned()),
                ..browsing()
            },
        )
        .expect("a search");
        let blank = tables(
            subsonic.as_ref(),
            &BrowsingArgs {
                artist: Some(" ".to_owned()),
                ..browsing()
            },
        );

        assert!(album[0].render().contains("subsonic:track/so-2"));
        assert_eq!(nothing.len(), 1);
        assert!(matches!(blank, Err(Error::BlankServerId)));
    }

    fn monochrome_serving() -> Served {
        let url = fake(|asked, _| match asked.path() {
            "/track/154140652551016448" => Answer::Song,
            _ => Answer::Missing,
        });
        Served::over(vec![Arc::new(Monochrome::at(&url))], false)
    }

    fn keyed_serving() -> Served {
        let url = fake(|asked, _| match asked.path() {
            "/file/" if asked.authorization.as_deref() == Some(KEY) => Answer::Song,
            _ => Answer::Missing,
        });
        let keyed = HifiApi::at(&url).with_secret("hush").known_as_resonate();
        Served::over(vec![Arc::new(keyed)], false)
    }

    fn decoded(decoder: &mut Decoder) -> Vec<i16> {
        decoder.set_output_format(SampleFormat::S16);

        let mut block = AudioBuffer::empty(decoder.info().spec);
        let mut samples = Vec::new();

        while decoder.next_block(&mut block).expect("a clean decode") == DecodeStatus::Decoded {
            match block.data() {
                SampleData::S16(held) => samples.extend_from_slice(held),
                other => panic!("the decoder ignored the format asked for: {other:?}"),
            }
        }
        samples
    }

    fn written(from: usize) -> Vec<i16> {
        (from..FRAMES_A_BLOCK * BLOCKS)
            .flat_map(|frame| (0..CHANNELS).map(move |channel| sample(frame, channel)))
            .collect()
    }

    fn decodes_bit_for_bit_and_seeks_back(served: &Served, uri: &str) {
        let sources = served.sources(Sources::local());
        let location = MediaLocation::from_uri(uri).expect("a uri");

        let (mut decoder, opened) = Decoder::open(&sources, &location).expect("the song opens");
        let whole = decoded(&mut decoder);
        let landed = decoder
            .seek(Frames(FRAMES_A_BLOCK as u64 * 2))
            .expect("a seek back");
        let rest = decoded(&mut decoder);

        assert!(opened.is_seekable, "{uri} is seekable by range");
        assert_eq!(whole, written(0), "{uri}");

        let from = usize::try_from(landed.0).expect("a small frame");

        assert_eq!(rest, written(from), "{uri}");
    }

    #[test]
    fn an_album_on_the_server_is_queued_as_its_songs_and_each_decodes_as_streamed_bit_for_bit() {
        let served = serving();
        let sources = served.sources(Sources::local());

        let queued =
            crate::arguments::queue_items_served(&[OsString::from("subsonic:album/al-1")], &served);
        let uris: Vec<_> = queued.iter().map(|item| item.location.to_uri()).collect();
        let info = probe(&sources, &queued[0].location).expect("the song probes");
        let (mut decoder, opened) =
            Decoder::open(&sources, &queued[1].location).expect("the song opens");
        let whole = decoded(&mut decoder);

        assert_eq!(uris, ["subsonic:track/so-1", "subsonic:track/so-2"]);
        assert_eq!(info.bits_per_coded_sample, Some(16));
        assert_eq!(
            info.duration,
            Some(Frames((FRAMES_A_BLOCK * BLOCKS) as u64))
        );
        assert!(
            opened.is_seekable,
            "a stream of known length seeks by range"
        );
        assert_eq!(whole, written(0));
    }

    struct OneAlbum;

    const SERVER_UDN: &str = "uuid:5e7a1b00-0000-4000-8000-00000000d1a7";

    fn album_shelf() -> resonate_upnp::Shelf {
        resonate_upnp::Shelf::Album(resonate_core::AlbumId::new(1).expect("an id"))
    }

    fn album_held() -> resonate_upnp::Held {
        resonate_upnp::Held {
            shelf: album_shelf(),
            title: "Low Tide".to_owned(),
            artist: Some("Example Band".to_owned()),
            children: 2,
            cover: None,
        }
    }

    fn served_song(raw: u64) -> resonate_upnp::Song {
        resonate_upnp::Song {
            id: resonate_core::TrackId::new(raw).expect("an id"),
            title: ["One", "Two"][usize::try_from(raw - 1).expect("a small id")].to_owned(),
            artist: Some("Example Band".to_owned()),
            album: Some("Low Tide".to_owned()),
            cover: None,
            genre: None,
            track_number: u32::try_from(raw).ok(),
            duration: None,
            kind: resonate_upnp::AudioKind::Flac,
            content: resonate_upnp::Content::Untouched,
            size: u64::try_from(flac().len()).ok(),
            rate: 44_100,
            channels: 2,
            bits: Some(16),
        }
    }

    impl resonate_upnp::Catalog for OneAlbum {
        type Failure = io::Error;

        fn searched(
            &self,
            _: resonate_upnp::Kind,
            _: resonate_upnp::Within,
            _: &resonate_upnp::Query,
            _: resonate_upnp::Page,
        ) -> io::Result<resonate_upnp::Searched> {
            Ok(resonate_upnp::Searched::Unanswered)
        }

        fn shelved(
            &self,
            shelf: resonate_upnp::Shelf,
            _: resonate_upnp::Page,
        ) -> io::Result<Option<resonate_upnp::Shelved>> {
            let held = if shelf == album_shelf() {
                (1..=2)
                    .map(|raw| resonate_upnp::Entry::Song(served_song(raw)))
                    .collect()
            } else if shelf == resonate_upnp::Shelf::Albums {
                vec![resonate_upnp::Entry::Shelf(album_held())]
            } else if matches!(
                shelf,
                resonate_upnp::Shelf::Artists
                    | resonate_upnp::Shelf::Songs
                    | resonate_upnp::Shelf::Playlists
            ) {
                Vec::new()
            } else {
                return Ok(None);
            };
            Ok(Some(resonate_upnp::Shelved {
                total: u32::try_from(held.len()).expect("a few"),
                held,
            }))
        }

        fn shelf(&self, shelf: resonate_upnp::Shelf) -> io::Result<Option<resonate_upnp::Held>> {
            Ok((shelf == album_shelf()).then(album_held))
        }

        fn song(&self, id: resonate_core::TrackId) -> io::Result<Option<resonate_upnp::Song>> {
            Ok((1..=2).map(served_song).find(|song| song.id == id))
        }

        fn bytes_of(
            &self,
            id: resonate_core::TrackId,
        ) -> io::Result<Option<resonate_upnp::Opened>> {
            Ok(self.song(id)?.map(|song| resonate_upnp::Opened {
                bytes: Box::new(io::Cursor::new(flac())),
                kind: song.kind,
                content: song.content,
            }))
        }

        fn cover(&self, _: resonate_core::AlbumId) -> io::Result<Option<resonate_upnp::Picture>> {
            Ok(None)
        }

        fn revision(&self) -> u32 {
            1
        }
    }

    fn offered_on_loopback() -> resonate_upnp::MediaServer<OneAlbum> {
        let loopback = std::net::IpAddr::V4(std::net::Ipv4Addr::LOCALHOST);
        resonate_upnp::MediaServer::start(
            Arc::new(OneAlbum),
            resonate_upnp::Udn::new(SERVER_UDN),
            resonate_upnp::Offering {
                heard_on: std::net::SocketAddr::new(loopback, 0),
                told: std::net::SocketAddr::new(loopback, 9),
                every: std::time::Duration::from_secs(60),
                serving_on: loopback,
                name: resonate_upnp::ServerName::new("Shelf"),
            },
        )
        .expect("the server starts")
    }

    fn media_servers_at(server: &resonate_upnp::MediaServer<OneAlbum>) -> Arc<dyn PlaysInPlace> {
        Arc::new(resonate_dlna::Dlna::searching(
            server.heard_at(),
            std::time::Duration::from_millis(800),
        ))
    }

    #[test]
    fn an_album_on_a_media_server_on_the_network_is_queued_as_its_songs_and_each_decodes_bit_for_bit()
     {
        let server = offered_on_loopback();
        let served = Served::over(vec![media_servers_at(&server)], false);
        let album = format!(
            "dlna:album/{}/album-1",
            resonate_core::uri_escaped(SERVER_UDN.as_bytes())
        );

        let queued = crate::arguments::queue_items_served(&[OsString::from(album)], &served);
        let uris: Vec<_> = queued.iter().map(|item| item.location.to_uri()).collect();

        assert_eq!(
            uris,
            [
                "dlna:track/uuid%3A5e7a1b00-0000-4000-8000-00000000d1a7/song-1",
                "dlna:track/uuid%3A5e7a1b00-0000-4000-8000-00000000d1a7/song-2"
            ]
        );

        decodes_bit_for_bit_and_seeks_back(&served, &uris[1]);
    }

    #[test]
    fn the_terminal_lists_the_media_servers_on_the_network_and_browses_one_by_the_uris_it_prints() {
        let server = offered_on_loopback();
        let service = media_servers_at(&server);

        let first: Vec<String> = tables(service.as_ref(), &browsing())
            .expect("the network is searched")
            .iter()
            .map(Table::render)
            .collect();
        let top: Vec<String> = tables(
            service.as_ref(),
            &BrowsingArgs {
                artist: Some(format!("dlna:artist/{SERVER_UDN}")),
                ..browsing()
            },
        )
        .expect("the server's top")
        .iter()
        .map(Table::render)
        .collect();
        let albums: Vec<String> = tables(
            service.as_ref(),
            &BrowsingArgs {
                album: Some(format!("{SERVER_UDN}/albums")),
                ..browsing()
            },
        )
        .expect("a shelf")
        .iter()
        .map(Table::render)
        .collect();
        let songs: Vec<String> = tables(
            service.as_ref(),
            &BrowsingArgs {
                album: Some(format!("dlna:album/{SERVER_UDN}/album-1")),
                ..browsing()
            },
        )
        .expect("an album")
        .iter()
        .map(Table::render)
        .collect();

        assert_eq!(first.len(), 1);
        assert!(first[0].contains("Shelf"), "{}", first[0]);
        assert!(
            first[0].contains("dlna:artist/uuid%3A5e7a1b00"),
            "{}",
            first[0]
        );
        assert!(top[0].contains("Albums"), "{}", top[0]);
        assert!(top[0].contains("Playlists"), "{}", top[0]);
        assert_eq!(albums.len(), 1);
        assert!(albums[0].contains("Low Tide"), "{}", albums[0]);
        assert_eq!(songs.len(), 1);
        assert!(songs[0].contains("Two"), "{}", songs[0]);
        assert!(songs[0].contains("dlna:track/"), "{}", songs[0]);
    }

    #[test]
    fn a_streamed_song_seeks_back_and_decodes_on_from_where_it_landed() {
        decodes_bit_for_bit_and_seeks_back(&serving(), "subsonic:track/so-1");
    }

    #[test]
    fn a_song_uri_is_a_file_here_unless_a_server_is_named_and_then_it_is_queued_as_named() {
        let named = OsString::from("subsonic:track/so-1");

        let unserved =
            crate::arguments::queue_items_served(std::slice::from_ref(&named), &Served::default());
        let served = crate::arguments::queue_items_served(std::slice::from_ref(&named), &serving());

        assert!(unserved[0].location.is_local());
        assert_eq!(served[0].location.to_uri(), "subsonic:track/so-1");
    }

    #[test]
    fn a_tidal_album_is_queued_as_its_songs_and_a_song_in_one_flac_file_decodes_and_seeks() {
        let served = tidal_serving();

        let queued =
            crate::arguments::queue_items_served(&[OsString::from("tidal:album/7")], &served);
        let uris: Vec<_> = queued.iter().map(|item| item.location.to_uri()).collect();

        assert_eq!(uris, ["tidal:track/11", "tidal:track/12"]);

        decodes_bit_for_bit_and_seeks_back(&served, "tidal:track/11");
    }

    #[test]
    fn a_monochrome_song_decodes_bit_for_bit_and_seeks() {
        decodes_bit_for_bit_and_seeks_back(
            &monochrome_serving(),
            "monochrome:track/154140652551016448",
        );
    }

    #[test]
    fn a_song_the_keyed_server_sends_decodes_bit_for_bit_and_seeks_with_the_key() {
        decodes_bit_for_bit_and_seeks_back(&keyed_serving(), "resonate:track/11");
    }

    #[test]
    fn a_uri_of_a_service_not_set_is_a_file_here() {
        let named = OsString::from("tidal:track/11");

        let queued = crate::arguments::queue_items_served(std::slice::from_ref(&named), &serving());

        assert!(queued[0].location.is_local());
    }

    const ALBUMS_OF_A_CROWDED_ARTIST: usize = 5;

    fn a_crowded_artist() -> (String, Arc<AtomicUsize>) {
        let albums_asked = Arc::new(AtomicUsize::new(0));
        let counting = Arc::clone(&albums_asked);

        let url = fake(move |asked, _| match asked.path() {
            "/rest/getArtist" => {
                let listed: Vec<String> = (0..ALBUMS_OF_A_CROWDED_ARTIST)
                    .map(|each| format!(r#"{{"id":"al-{each}","name":"Album {each}"}}"#))
                    .collect();
                Answer::Json(format!(
                    r#"{{"subsonic-response":{{"status":"ok","version":"1.16.1","artist":{{"id":"ar-many","name":"Many","album":[{}]}}}}}}"#,
                    listed.join(",")
                ))
            }

            "/rest/getAlbum" => {
                counting.fetch_add(1, Ordering::SeqCst);
                Answer::Json(ALBUM.to_owned())
            }

            _ => Answer::Missing,
        });
        (url, albums_asked)
    }

    #[test]
    fn a_queued_artists_expansion_stops_before_the_next_album_once_cancelled() {
        let (url, albums_asked) = a_crowded_artist();
        let served = Served::over(vec![subsonic_at(url)], false);
        let artist = MediaLocation::from_uri("subsonic:artist/ar-many").expect("a uri");
        let cancelled = || albums_asked.load(Ordering::SeqCst) >= 1;

        let cancelled_after_one = served.songs_at(&artist, &cancelled);
        let asked_when_cancelled = albums_asked.load(Ordering::SeqCst);

        let never_cancelled = served.songs_at(&artist, &|| false).expect("an artist");

        assert_eq!(cancelled_after_one, Some(Vec::new()));
        assert_eq!(asked_when_cancelled, 1);
        assert_eq!(never_cancelled.len(), ALBUMS_OF_A_CROWDED_ARTIST * 2);
    }

    #[cfg(feature = "ui")]
    #[test]
    fn the_windows_expansion_of_an_artist_stops_before_the_next_album_once_cancelled() {
        use resonate_ui::Serves as _;

        let (url, albums_asked) = a_crowded_artist();
        let adapted = ServedBy(subsonic_at(url));
        let artist = MediaLocation::from_uri("subsonic:artist/ar-many").expect("a uri");

        let refused = adapted
            .expand(&artist, &|| albums_asked.load(Ordering::SeqCst) >= 1)
            .expect_err("a cancelled expansion");

        assert!(matches!(
            refused,
            resonate_providers::Error::Cancelled { .. }
        ));
        assert_eq!(albums_asked.load(Ordering::SeqCst), 1);
    }

    fn kept_only(program: Option<std::path::PathBuf>) -> Served {
        let tool = resonate_ytmusic::Tool::new(program, resonate_ytmusic::Cookies::None);
        Served::over(
            vec![Arc::new(resonate_providers::Roled::new(
                Arc::new(resonate_ytmusic::YtMusic::new(tool)),
                resonate_providers::Roles {
                    stream: false,
                    download: true,
                },
            ))],
            false,
        )
    }

    #[test]
    fn a_song_of_a_service_that_plays_no_song_is_queued_as_nothing() {
        let served = kept_only(None);
        let location = MediaLocation::from_uri("ytmusic:track/abc").expect("a uri");
        let named = OsString::from("ytmusic:track/abc");

        assert_eq!(served.songs_at(&location, &|| false), Some(Vec::new()));
        assert!(
            crate::arguments::queue_items_served(std::slice::from_ref(&named), &served).is_empty()
        );
    }

    #[cfg(unix)]
    #[test]
    fn a_mix_of_a_service_that_plays_no_song_is_not_listed_to_be_queued() {
        use std::os::unix::fs::PermissionsExt as _;

        let folder =
            std::env::temp_dir().join(format!("resonate-served-mix-{}", std::process::id()));

        std::fs::create_dir_all(&folder).expect("a folder");

        let program = folder.join("yt-dlp");
        let ran = folder.join("ran");

        std::fs::write(&program, format!("#!/bin/sh\ntouch {}\n", ran.display()))
            .expect("the fake tool");
        std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o755))
            .expect("the fake tool made executable");

        let location = MediaLocation::from_uri("ytmusic:mix/LM").expect("a uri");

        let songs = kept_only(Some(program)).songs_at(&location, &|| false);
        let asked = ran.exists();

        std::fs::remove_dir_all(&folder).expect("the folder removed");

        assert_eq!(songs, Some(Vec::new()));
        assert!(!asked, "a mix was listed in argument expansion");
    }

    #[cfg(feature = "ui")]
    #[test]
    fn a_service_with_stream_turned_off_is_browsed_but_its_songs_are_not_played() {
        use resonate_providers::{Roled, Roles};
        use resonate_ui::Serves as _;

        let roled = |roles| {
            ServedBy(Arc::new(Roled::new(
                Arc::new(resonate_ytmusic::YtMusic::new(resonate_ytmusic::Tool::new(
                    None,
                    resonate_ytmusic::Cookies::None,
                ))),
                roles,
            )))
        };
        let stream_off = roled(Roles {
            stream: false,
            download: true,
        });
        let download_off = roled(Roles {
            stream: true,
            download: false,
        });

        assert!(!stream_off.plays_songs());
        assert!(stream_off.keeps_songs());
        assert!(!download_off.keeps_songs());
    }

    #[cfg(feature = "online")]
    #[test]
    fn a_spotify_song_never_reaches_the_engine_or_the_bus_whatever_is_registered() {
        let spotify = SourceId::new("spotify").expect("a scheme");
        let service: Arc<dyn PlaysInPlace> = Arc::new(resonate_spotify::Spotify::new(
            crate::online::spotify_bearer_named("registered", None),
            None,
        ));
        let registered = Served::over(vec![service], false);

        assert!(!is_played_in_place(&spotify));
        assert!(!registered.schemes().contains(&spotify));
        assert!(!Served::over(Vec::new(), true).schemes().contains(&spotify));
    }

    #[test]
    fn a_youtube_music_scheme_is_played_in_place_beside_the_others_and_an_unknown_one_is_not() {
        for played in ["ytmusic", "tidal", "subsonic", "dlna"] {
            assert!(
                is_played_in_place(&SourceId::new(played).expect("a scheme")),
                "{played}"
            );
        }

        assert!(is_played_in_place(&SourceId::local()));
        assert!(!is_played_in_place(
            &SourceId::new("elsewhere").expect("a scheme")
        ));
    }

    #[cfg(unix)]
    const FFMPEG_REQUIRED_BY: &str = "RESONATE_YTMUSIC_FFMPEG_TESTS";
    #[cfg(unix)]
    const SECONDS_OF_TONE: u32 = 3;
    #[cfg(unix)]
    const OPUS_RATE: u64 = 48_000;
    #[cfg(unix)]
    const BLOCKS_HEARD_FIRST: usize = 20;
    #[cfg(unix)]
    const LOUD_AT_LEAST: i16 = 1_000;

    #[cfg(unix)]
    fn youtube_music_serving(file: Vec<u8>, ext: &str) -> (Served, std::path::PathBuf) {
        use std::os::unix::fs::PermissionsExt as _;

        let url = fake_holding(file, |asked, _| match asked.path() {
            "/media/song" => Answer::Song,
            _ => Answer::Missing,
        });
        let folder = std::env::temp_dir().join(format!(
            "resonate-served-stream-{}-{ext}",
            std::process::id()
        ));

        std::fs::create_dir_all(&folder).expect("a folder");

        let program = folder.join("yt-dlp");

        std::fs::write(
            &program,
            format!(
                "#!/bin/sh\necho '{{\"requested_downloads\":[{{\"url\":\"{url}/media/song\",\"ext\":\"{ext}\",\"http_headers\":{{}}}}]}}'\n"
            ),
        )
        .expect("the fake tool");
        std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o755))
            .expect("the fake tool made executable");

        let music = resonate_ytmusic::YtMusic::new(resonate_ytmusic::Tool::new(
            Some(program),
            resonate_ytmusic::Cookies::None,
        ))
        .media_from(on_loopback());
        (Served::over(vec![Arc::new(music)], false), folder)
    }

    #[cfg(unix)]
    #[test]
    fn a_youtube_music_song_queued_plays_in_place_and_can_still_be_kept() {
        let (served, folder) = youtube_music_serving(flac(), "m4a");
        let music = resonate_ytmusic::YtMusic::new(resonate_ytmusic::Tool::new(
            None,
            resonate_ytmusic::Cookies::None,
        ));

        let queued =
            crate::arguments::queue_items_served(&[OsString::from("ytmusic:track/abc")], &served);
        let uris: Vec<_> = queued.iter().map(|item| item.location.to_uri()).collect();

        decodes_bit_for_bit_and_seeks_back(&served, "ytmusic:track/abc");

        std::fs::remove_dir_all(&folder).expect("the folder removed");

        assert!(music.plays_songs() && music.keeps_songs());
        assert_eq!(uris, ["ytmusic:track/abc"]);
    }

    #[cfg(unix)]
    fn tone_in(encoder: &[&str], ext: &str, rate: u64) -> Option<Vec<u8>> {
        let file = std::env::temp_dir().join(format!(
            "resonate-served-tone-{}-{ext}.{ext}",
            std::process::id()
        ));
        let made = std::process::Command::new("ffmpeg")
            .args(["-v", "error", "-y", "-f", "lavfi", "-i"])
            .arg(format!("sine=frequency=440:duration={SECONDS_OF_TONE}"))
            .args(["-ac", "2", "-ar"])
            .arg(rate.to_string())
            .args(encoder)
            .arg(&file)
            .status()
            .ok()?;
        let bytes = std::fs::read(&file).ok();

        let _ = std::fs::remove_file(&file);
        bytes.filter(|bytes| made.success() && !bytes.is_empty())
    }

    #[cfg(unix)]
    fn a_real_stream_decodes_and_seeks_back(file: Vec<u8>, ext: &str, rate: u64) {
        let (served, folder) = youtube_music_serving(file, ext);
        let sources = served.sources(Sources::local());
        let location = MediaLocation::from_uri("ytmusic:track/abc").expect("a uri");

        let (mut decoder, opened) = Decoder::open(&sources, &location).expect("the song opens");

        decoder.set_output_format(SampleFormat::S16);

        let mut block = AudioBuffer::empty(decoder.info().spec);
        let mut heard = Vec::new();

        for _ in 0..BLOCKS_HEARD_FIRST {
            assert_eq!(
                decoder.next_block(&mut block).expect("a clean decode"),
                DecodeStatus::Decoded
            );

            if let SampleData::S16(held) = block.data() {
                heard.extend_from_slice(held);
            }
        }

        let landed = decoder
            .seek(Frames(rate))
            .expect("a seek back into the song");
        let rest = decoded(&mut decoder);

        std::fs::remove_dir_all(&folder).expect("the folder removed");

        let seconds = |samples: &[i16]| samples.len() / CHANNELS / rate as usize;

        assert!(opened.is_seekable, "{ext} is seekable by range");
        assert!(heard.iter().any(|sample| sample.abs() > LOUD_AT_LEAST));
        assert!(
            landed.0.abs_diff(rate) <= rate / 2,
            "{ext} landed at {landed:?}"
        );
        assert!(seconds(&rest) >= SECONDS_OF_TONE as usize - 2, "{ext}");
        assert!(rest.iter().any(|sample| sample.abs() > LOUD_AT_LEAST));
    }

    #[cfg(unix)]
    fn ffmpeg_fixture(encoder: &[&str], ext: &str, rate: u64) {
        let Some(file) = tone_in(encoder, ext, rate) else {
            assert!(
                std::env::var(FFMPEG_REQUIRED_BY).as_deref() != Ok("required"),
                "ffmpeg would not make a {ext} fixture, and {FFMPEG_REQUIRED_BY} asks for it"
            );

            tracing::warn!(ext, "skipped: ffmpeg would not make the fixture");
            return;
        };

        a_real_stream_decodes_and_seeks_back(file, ext, rate);
    }

    #[cfg(unix)]
    #[test]
    fn a_youtube_music_aac_in_fragmented_mp4_streams_decodes_and_seeks_back() {
        ffmpeg_fixture(
            &[
                "-c:a",
                "aac",
                "-f",
                "mp4",
                "-movflags",
                "+frag_keyframe+empty_moov+default_base_moof",
                "-frag_duration",
                "1000000",
            ],
            "m4a",
            RATE,
        );
    }

    #[cfg(unix)]
    #[test]
    fn a_youtube_music_opus_in_webm_streams_decodes_and_seeks_back() {
        ffmpeg_fixture(&["-c:a", "libopus"], "webm", OPUS_RATE);
    }

    #[cfg(feature = "ui")]
    #[test]
    fn a_window_plays_a_server_once_an_account_is_given_and_not_before() {
        let url = subsonic_url();
        let window = Served::for_the_window(&crate::config::Config::default(), None);
        let sources = window.sources(Sources::local());
        let location = MediaLocation::from_uri("subsonic:track/so-1").expect("a uri");
        let account = resonate_ui::Online {
            enabled: true,
            subsonic: url,
            subsonic_user: "listener".to_owned(),
            subsonic_password: "sesame".to_owned(),
            ..resonate_ui::Online::default()
        };

        let before = probe(&sources, &location);
        let opened = window.serving().opened(&account);
        let after = probe(&sources, &location);
        let withdrawn = window.serving().opened(&resonate_ui::Online::default());
        let again = probe(&sources, &location);

        assert!(before.is_err());
        assert_eq!(
            opened
                .iter()
                .map(|served| served.scheme().as_str())
                .collect::<Vec<_>>(),
            ["subsonic", "dlna"]
        );
        assert!(after.is_ok());
        assert!(withdrawn.is_empty());
        assert!(again.is_err());
    }

    #[cfg(feature = "ui")]
    #[test]
    fn a_window_offers_every_service_set_and_keeps_each_while_its_settings_stand() {
        let window = Served::for_the_window(&crate::config::Config::default(), None);
        let serving = window.serving();
        let account = resonate_ui::Online {
            enabled: true,
            subsonic: "http://127.0.0.1:9".to_owned(),
            subsonic_user: "listener".to_owned(),
            subsonic_password: "sesame".to_owned(),
            jellyfin: "http://127.0.0.1:9".to_owned(),
            jellyfin_user: "listener".to_owned(),
            jellyfin_password: "sesame".to_owned(),
            tidal_client_id: "client".to_owned(),
            tidal_refresh_token: "token".to_owned(),
            monochrome: "http://127.0.0.1:9".to_owned(),
            ..resonate_ui::Online::default()
        };

        let opened = serving.opened(&account);
        let again = serving.opened(&account);
        let titles: Vec<_> = opened
            .iter()
            .map(|served| served.title().to_owned())
            .collect();

        assert_eq!(
            titles,
            ["Subsonic", "Jellyfin", "TIDAL", "Monochrome", "DLNA"]
        );
        assert!(
            opened
                .iter()
                .zip(&again)
                .all(|(opened, again)| Arc::ptr_eq(opened, again))
        );
    }
}
