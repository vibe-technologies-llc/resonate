use std::{
    io::Cursor,
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicUsize, Ordering},
    },
    time::Duration,
};

use base64::{Engine as _, engine::general_purpose::STANDARD};
use parking_lot::Mutex;
use resonate_core::{SourceId, titles::Rating};
use resonate_lab::{Broadcast, RADIO};
use resonate_library::ServiceKind;
use resonate_providers::{
    Album, AlbumSongs, Artist, ArtistAlbums, ArtistNames, Found, Id, Mix, MixSongs, Named,
    PlaysInPlace, ProviderOp, Radio, Result, Roles, Song, Streamed, not_offered,
};
use serde_json::{Map, Value, json};

use crate::{
    MobilePlayer,
    beyond::{SearchFound, SearchFrom},
    downloads::{DownloadAccount, MusicProvider},
    explore::ExploreSong,
    features::ConnectionMeter,
    harness::{Harness, silence},
    radio::{Station, StationPage},
    served::{ServedAlbum, ServedArtist, ServedSong},
};

const COVER_SIDE: u32 = 300;
const SEARCHED: &str = "lit window";
const SONGS_AT_A_TIME: usize = 3;
const STATIONS_BEGIN: &str = "ra.";
const SHOW_LASTS: Duration = Duration::from_secs(3_600);

pub(crate) struct Lantern {
    scheme: SourceId,
    title: &'static str,
    away: AtomicBool,
    finds_nothing: AtomicBool,
    given: AtomicUsize,
    pub(crate) asked: Mutex<Vec<String>>,
}

fn id(text: &str) -> Id {
    Id::new(text).expect("an id")
}

fn is_a_station(id: &Id) -> bool {
    id.as_str().starts_with(STATIONS_BEGIN)
}

fn shelf(broadcasts: &[Broadcast]) -> Vec<Mix> {
    broadcasts.iter().map(mix_of).collect()
}

fn mix_of(broadcast: &Broadcast) -> Mix {
    Mix {
        id: id(broadcast.key),
        name: broadcast.name.to_owned(),
        subtitle: Some(broadcast.about.to_owned()),
    }
}

impl Lantern {
    pub(crate) fn lit(kind: ServiceKind) -> Arc<Self> {
        Arc::new(Self {
            scheme: SourceId::new(kind.scheme()).expect("a scheme"),
            title: RADIO.service,
            away: AtomicBool::new(false),
            finds_nothing: AtomicBool::new(false),
            given: AtomicUsize::new(0),
            asked: Mutex::default(),
        })
    }

    pub(crate) fn served_to(harness: &Harness, kind: ServiceKind) -> Arc<Self> {
        Self::served_by(&harness.player, kind)
    }

    fn served_by(player: &MobilePlayer, kind: ServiceKind) -> Arc<Self> {
        let lantern = Self::lit(kind);

        player
            .served
            .hold(kind, Roles::BOTH, Arc::clone(&lantern) as Arc<_>);
        lantern
    }

    pub(crate) fn goes_away(&self) {
        self.away.store(true, Ordering::Release);
    }

    pub(crate) fn finds_nothing(&self) {
        self.finds_nothing.store(true, Ordering::Release);
    }

    fn answering(&self, op: ProviderOp, asked: &str) -> Result<()> {
        self.asked.lock().push(asked.to_owned());

        if self.away.load(Ordering::Acquire) {
            return Err(resonate_providers::Error::Refused {
                provider: self.scheme.clone(),
                op,
                status: 503,
            });
        }
        Ok(())
    }

    fn song(number: usize) -> Song {
        Song {
            title: format!("Lit Window {number}"),
            artists: ArtistNames::one("Mira Okafor"),
            album: Some("Harbour Lights".to_owned()),
            track: u32::try_from(number).ok(),
            length: Some(Duration::from_secs(2)),
            rating: if number == 1 {
                Rating::Explicit
            } else {
                Rating::Unmarked
            },
            ..Song::only(id(&number.to_string()))
        }
    }

    fn songs_next(&self) -> Vec<Song> {
        let from = self.given.fetch_add(SONGS_AT_A_TIME, Ordering::AcqRel) + 1;
        (from..from + SONGS_AT_A_TIME).map(Self::song).collect()
    }
}

impl PlaysInPlace for Lantern {
    fn scheme(&self) -> &SourceId {
        &self.scheme
    }

    fn title(&self) -> &'static str {
        self.title
    }

    fn artists(&self) -> Result<Vec<Artist>> {
        Ok(Vec::new())
    }

    fn artist(&self, _: &Id) -> Result<ArtistAlbums> {
        Err(not_offered(&self.scheme, ProviderOp::Browse))
    }

    fn album(&self, _: &Id) -> Result<AlbumSongs> {
        Err(not_offered(&self.scheme, ProviderOp::Browse))
    }

    fn search(&self, words: &str) -> Result<Found> {
        self.answering(ProviderOp::Search, words)?;

        if self.finds_nothing.load(Ordering::Acquire) {
            return Ok(Found::default());
        }
        Ok(Found {
            songs: vec![Self::song(1), Self::song(2)],
            albums: vec![Album {
                id: id("harbour"),
                name: "Harbour Lights".to_owned(),
                artist: Some("Mira Okafor".to_owned()),
                year: Some(2026),
                songs: Some(9),
                cover: None,
                rating: Rating::Explicit,
            }],
            artists: vec![Artist {
                id: id("mira"),
                name: "Mira Okafor".to_owned(),
                albums: None,
                cover: None,
            }],
            mixes: Vec::new(),
        })
    }

    fn mix(&self, station: &Id) -> Result<MixSongs> {
        self.answering(ProviderOp::Browse, station.as_str())?;

        let broadcast = RADIO
            .find(station.as_str())
            .ok_or_else(|| not_offered(&self.scheme, ProviderOp::Browse))?;
        let whole = |length| {
            vec![Song {
                title: broadcast.name.to_owned(),
                length,
                ..Song::only(station.clone())
            }]
        };

        let songs = if RADIO.live.contains(broadcast) {
            whole(None)
        } else if RADIO.shows.contains(broadcast) {
            whole(Some(SHOW_LASTS))
        } else {
            self.songs_next()
        };
        Ok(MixSongs {
            mix: mix_of(broadcast),
            songs,
        })
    }

    fn goes_on(&self, named: &Named) -> bool {
        matches!(named, Named::Mix(id) if is_a_station(id))
    }

    fn has_a_radio(&self) -> bool {
        true
    }

    fn radio(&self) -> Result<Radio> {
        self.answering(ProviderOp::Browse, "radio")?;
        Ok(Radio {
            live: shelf(RADIO.live),
            stations: shelf(RADIO.stations),
            shows: shelf(RADIO.shows),
        })
    }

    fn starts_a_station_from(&self, named: &Named) -> bool {
        match named {
            Named::Song(id) => !is_a_station(id),
            Named::Artist(_) => true,
            Named::Album(_) | Named::Mix(_) => false,
        }
    }

    fn station_from(&self, _: &Named) -> Result<Mix> {
        Ok(mix_of(&RADIO.stations[1]))
    }

    fn streamed(&self, song: &Id) -> Result<Streamed> {
        let sounded = silence();
        let length = sounded.len() as u64;
        let media_type = Some("audio/wav".to_owned());
        Ok(if is_a_station(song) {
            Streamed::live(Cursor::new(sounded), media_type)
        } else {
            Streamed::seeking(Cursor::new(sounded), Some(length), media_type)
        })
    }

    fn cover(&self, cover: &Id, _: u32) -> Result<Vec<u8>> {
        RADIO
            .find(cover.as_str())
            .and_then(|broadcast| broadcast.cover.png().ok())
            .ok_or_else(|| not_offered(&self.scheme, ProviderOp::Cover))
    }

    fn cover_of(&self, named: &Named) -> Result<Id> {
        match named {
            Named::Song(id) | Named::Mix(id) => Ok(id.clone()),
            Named::Album(_) | Named::Artist(_) => Err(not_offered(&self.scheme, ProviderOp::Cover)),
        }
    }

    fn keeps_songs(&self) -> bool {
        true
    }

    fn keeps(&self, named: &Named) -> bool {
        !matches!(named, Named::Song(id) | Named::Mix(id) if is_a_station(id))
    }
}

fn signed_in(provider: MusicProvider) -> DownloadAccount {
    DownloadAccount {
        provider,
        server: "https://music.example.com".to_owned(),
        user: "listener".to_owned(),
        password: "sesame".to_owned(),
        client_id: "client".to_owned(),
        client_secret: String::new(),
        refresh_token: "refresh".to_owned(),
        token: String::new(),
        user_id: String::new(),
        device: String::new(),
    }
}

fn song_exported(song: &ServedSong) -> Value {
    json!({
        "uri": song.uri,
        "title": song.title,
        "artist": song.artist,
        "album": song.album,
        "track": song.track,
        "durationMs": song.duration_ms,
        "format": song.format,
        "cover": song.cover,
        "favourite": song.favourite,
        "explicit": song.explicit,
        "live": song.live,
        "downloads": song.downloads,
    })
}

fn album_exported(album: &ServedAlbum) -> Value {
    json!({
        "uri": album.uri,
        "name": album.name,
        "artist": album.artist,
        "year": album.year,
        "songs": album.songs,
        "cover": album.cover,
        "explicit": album.explicit,
        "station": album.station,
    })
}

fn artist_exported(artist: &ServedArtist) -> Value {
    json!({
        "uri": artist.uri,
        "name": artist.name,
        "albums": artist.albums,
        "cover": artist.cover,
    })
}

fn offered_exported(offered: &ExploreSong) -> Value {
    json!({
        "song": song_exported(&offered.song),
        "service": offered.service,
        "downloads": offered.downloads,
        "held": offered.download.held,
    })
}

fn from_exported(from: &SearchFrom) -> Value {
    json!({ "source": from.source, "title": from.title })
}

fn found_exported(found: &SearchFound) -> Value {
    json!({
        "answeredBy": from_exported(&found.answered_by),
        "standing": format!("{:?}", found.standing),
        "offeredSongs": found.offered_songs.iter().map(offered_exported).collect::<Vec<_>>(),
        "offeredAlbums": found.offered_albums.iter().map(album_exported).collect::<Vec<_>>(),
        "offeredArtists": found.offered_artists.iter().map(artist_exported).collect::<Vec<_>>(),
        "unreached": found.unreached.iter().map(from_exported).collect::<Vec<_>>(),
        "refusal": found.refusal,
        "asking": found.asking.as_ref().map(from_exported),
    })
}

fn station_exported(station: &Station) -> Value {
    json!({
        "uri": station.uri,
        "name": station.name,
        "tagline": station.tagline,
    })
}

fn shelf_exported(stations: &[Station]) -> Value {
    stations.iter().map(station_exported).collect()
}

fn page_exported(page: &StationPage) -> Value {
    json!({
        "station": station_exported(&page.station),
        "kind": format!("{:?}", page.kind),
        "songs": page.songs.iter().map(song_exported).collect::<Vec<_>>(),
    })
}

fn radio_exported(player: &Arc<MobilePlayer>) -> Value {
    let scheme = ServiceKind::AppleMusic.scheme();
    let shelves = player.served_radio(scheme.to_owned()).expect("the radio");
    let page = |station: &Station| {
        page_exported(
            &player
                .served_station(station.uri.clone())
                .expect("the station's page"),
        )
    };

    let pages = json!([
        page(&shelves.stations[1]),
        page(&shelves.live[0]),
        page(&shelves.shows[0]),
    ]);

    let covers: Map<String, Value> = [&shelves.live, &shelves.stations, &shelves.shows]
        .into_iter()
        .flatten()
        .map(|station| {
            let cover = player
                .served_cover(station.uri.clone(), None, COVER_SIDE)
                .expect("the station's cover");
            (station.uri.clone(), json!(STANDARD.encode(cover)))
        })
        .collect();

    json!({
        "service": scheme,
        "live": shelf_exported(&shelves.live),
        "stations": shelf_exported(&shelves.stations),
        "shows": shelf_exported(&shelves.shows),
        "pages": pages,
        "covers": covers,
    })
}

fn search_exported(player: &Arc<MobilePlayer>) -> Value {
    let begun = player
        .begin_search_beyond(SEARCHED.to_owned())
        .expect("a walk")
        .expect("a source to ask");
    let mut steps = Vec::new();

    while let Some(step) = player.step_search_beyond(begun.walk).expect("a step") {
        steps.push(found_exported(&step));
    }

    json!({
        "text": SEARCHED,
        "asking": from_exported(&begun.asking),
        "steps": steps,
    })
}

fn rankings_exported(player: &Arc<MobilePlayer>) -> Value {
    let accounts = || {
        vec![
            signed_in(MusicProvider::Tidal),
            signed_in(MusicProvider::Subsonic),
        ]
    };
    let providers: Vec<Value> = player
        .service_backends(accounts())
        .iter()
        .map(|service| {
            json!({
                "scheme": service.scheme,
                "title": service.title,
                "offersStream": service.offers_stream,
                "offersDownload": service.offers_download,
                "stream": service.stream,
                "download": service.download,
                "setUp": service.set_up,
            })
        })
        .collect();
    let places: Vec<Value> = player
        .search_places(accounts())
        .iter()
        .map(|place| {
            json!({
                "source": place.source,
                "title": place.title,
                "rank": place.rank,
                "answers": format!("{:?}", place.answers),
            })
        })
        .collect();

    json!({ "providers": providers, "searchPlaces": places })
}

pub(crate) fn exported(player: &Arc<MobilePlayer>) -> Value {
    let searched_first = Lantern::served_by(player, ServiceKind::Tidal);
    let _radio = Lantern::served_by(player, ServiceKind::AppleMusic);
    let order = ["tidal", "apple-music", "musicbrainz"].map(str::to_owned);

    player.configure_enrich_on_metered(false);
    player.report_connection(ConnectionMeter::Metered);
    player.configure_online(true);
    player.configure_provider_order(order.to_vec());
    player.configure_search_order(order.to_vec());
    searched_first.finds_nothing();

    let radio = radio_exported(player);
    let search = search_exported(player);
    let rankings = rankings_exported(player);

    player.configure_online(false);

    json!({
        "radio": radio,
        "searchBeyond": search,
        "rankings": rankings,
    })
}
