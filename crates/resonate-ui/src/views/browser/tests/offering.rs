use std::{
    io,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};

use gpui::{GlobalContext as _, TestAppContext};
use parking_lot::Mutex;
use resonate_core::{MediaLocation, SourceId, titles::Rating};
use resonate_library::{Library, SearchOrder, SearchSource, ServiceKind};
use resonate_providers::{
    Album, AlbumSongs, Artist, ArtistAlbums, ArtistNames, Error, Found, Id, Named, PlaysInPlace,
    ProviderOp, Providers, Result, Song, SongCatalog, Streamed, not_offered,
};

use super::{
    fixtures::MusicBrainz,
    searching::{answered, typed},
};
use crate::{
    Online, ResonateApp, Serves, Serving, Supplying,
    driven::{Driven, Folder, Reaching},
    served::{ServedAlbum, ServedArtist, ServedCover, ServedFound, ServedSong},
    serving::{Page, Place},
    views::root::Pane,
};

fn tidal() -> SourceId {
    SourceId::new(ServiceKind::Tidal.scheme()).expect("a source name")
}

fn id(text: &str) -> Id {
    Id::new(text).expect("an id")
}

fn low_tide() -> Album {
    Album {
        id: id("21"),
        name: "Low Tide".to_owned(),
        artist: Some("Example Band".to_owned()),
        year: Some(1971),
        songs: Some(2),
        cover: None,
        rating: Rating::Unmarked,
    }
}

fn paper(number: u32, title: &str) -> Song {
    Song {
        title: title.to_owned(),
        artists: ArtistNames::one("Example Band"),
        album: Some("Low Tide".to_owned()),
        ..Song::only(id(&number.to_string()))
    }
}

#[derive(Clone)]
struct Streaming {
    source: SourceId,
    asked: Arc<Mutex<Vec<String>>>,
    away: Arc<AtomicBool>,
}

impl Streaming {
    fn new() -> Self {
        Self {
            source: tidal(),
            asked: Arc::default(),
            away: Arc::default(),
        }
    }
}

impl PlaysInPlace for Streaming {
    fn scheme(&self) -> &SourceId {
        &self.source
    }

    fn title(&self) -> &'static str {
        "TIDAL"
    }

    fn artists(&self) -> Result<Vec<Artist>> {
        Ok(Vec::new())
    }

    fn artist(&self, _: &Id) -> Result<ArtistAlbums> {
        Err(not_offered(&self.source, ProviderOp::Browse))
    }

    fn album(&self, _: &Id) -> Result<AlbumSongs> {
        Err(not_offered(&self.source, ProviderOp::Browse))
    }

    fn search(&self, words: &str) -> Result<Found> {
        self.asked.lock().push(words.to_owned());

        if self.away.load(Ordering::Relaxed) {
            return Err(Error::Io {
                provider: self.source.clone(),
                op: ProviderOp::Search,
                source: io::Error::from(io::ErrorKind::ConnectionRefused),
            });
        }
        Ok(Found {
            songs: vec![paper(11, "Paper Boats"), paper(12, "Paper Moons")],
            albums: vec![Album {
                name: "Paper Tides".to_owned(),
                ..low_tide()
            }],
            artists: vec![Artist {
                id: id("31"),
                name: "Paper Band".to_owned(),
                albums: None,
                cover: None,
            }],
            ..Found::default()
        })
    }

    fn streamed(&self, _: &Id) -> Result<Streamed> {
        Err(not_offered(&self.source, ProviderOp::Stream))
    }

    fn cover(&self, _: &Id, _: u32) -> Result<Vec<u8>> {
        Err(not_offered(&self.source, ProviderOp::Cover))
    }

    fn cover_of(&self, _: &Named) -> Result<Id> {
        Err(not_offered(&self.source, ProviderOp::Cover))
    }
}

impl Serves for Streaming {
    fn scheme(&self) -> &SourceId {
        &self.source
    }

    fn title(&self) -> &str {
        "TIDAL"
    }

    fn names(&self, location: &MediaLocation) -> bool {
        location.source() == &self.source
    }

    fn artists(&self) -> Result<Vec<ServedArtist>> {
        Ok(Vec::new())
    }

    fn albums_of(&self, _: &MediaLocation) -> Result<Vec<ServedAlbum>> {
        Ok(Vec::new())
    }

    fn songs_of(&self, _: &MediaLocation) -> Result<Vec<ServedSong>> {
        Ok(vec![ServedSong {
            rating: Rating::Unmarked,
            location: Named::Song(id("11")).location(&self.source),
            title: "Paper Boats".to_owned(),
            artists: ArtistNames::one("Example Band"),
            album: Some("Paper Tides".to_owned()),
            track: Some(1),
            length: None,
            format: None,
            cover: None,
            favourite: None,
        }])
    }

    fn search(&self, _: &str) -> Result<ServedFound> {
        Ok(ServedFound::default())
    }

    fn expand(
        &self,
        named: &MediaLocation,
        _: &(dyn Fn() -> bool + Sync),
    ) -> Result<Vec<MediaLocation>> {
        Ok(vec![named.clone()])
    }

    fn cover(&self, _: &MediaLocation, _: Option<&ServedCover>, _: u32) -> Result<Vec<u8>> {
        Err(not_offered(&self.source, ProviderOp::Cover))
    }
}

fn searching_tidal_first(
    cx: &mut TestAppContext,
    musicbrainz: &MusicBrainz,
    service: &Streaming,
    streams: bool,
) -> Driven {
    let folder = Folder::new();
    let searched = service.clone();
    let reaching = Reaching {
        reference: Arc::new(musicbrainz.sharing()),
        register: Arc::new(move |_: &Supplying<'_>| {
            Providers::none().with_song_catalog(SongCatalog::new(
                "tidal".to_owned(),
                Arc::new(searched.clone()),
            ))
        }),
    };
    let library = Arc::new(Library::open_in_memory().expect("a catalog in memory"));
    let browsed: Vec<Arc<dyn Serves>> = match streams {
        true => vec![Arc::new(service.clone())],
        false => Vec::new(),
    };

    let mut driven = Driven::reaching(cx, library, &folder, reaching);

    driven.cx.update(|_, cx| {
        cx.update_global::<ResonateApp, _>(|app, _| {
            app.serving = Serving::new(move |_| browsed.clone());
            app.online = Online {
                enabled: true,
                search_order: SearchOrder::of([
                    SearchSource::Service(ServiceKind::Tidal),
                    SearchSource::MusicBrainz,
                ]),
                ..Online::default()
            };
        });
    });
    driven.settle();
    driven
}

#[gpui::test]
fn a_service_ranked_first_answers_the_search_and_musicbrainz_is_not_asked(cx: &mut TestAppContext) {
    let musicbrainz = MusicBrainz::new();
    let service = Streaming::new();

    let mut driven = searching_tidal_first(cx, &musicbrainz, &service, true);

    typed(&mut driven, "paper");
    answered(&mut driven);
    driven.settle();

    assert_eq!(*service.asked.lock(), ["paper"]);
    assert!(musicbrainz.searched.lock().is_empty());
    assert!(driven.cx.debug_bounds("offered-song-0").is_some());
    assert!(driven.cx.debug_bounds("offered-song-1").is_some());
    assert!(driven.cx.debug_bounds("offered-album-0").is_some());
    assert!(driven.cx.debug_bounds("offered-artist-0").is_some());

    driven.click("offered-song-1");
    driven.until(|root, cx| root.player.read(cx).queue().len() == 2);

    let playing = driven.read(|root, cx| {
        root.player
            .read(cx)
            .queue()
            .iter()
            .map(|item| item.location.to_uri())
            .collect::<Vec<_>>()
    });

    assert_eq!(playing, ["tidal:track/11", "tidal:track/12"]);
}

#[gpui::test]
fn a_song_of_a_service_that_only_downloads_is_kept_when_it_is_pressed(cx: &mut TestAppContext) {
    let musicbrainz = MusicBrainz::new();
    let service = Streaming::new();

    let music = Folder::new();
    let music_folder = music.path().to_path_buf();
    let mut driven = searching_tidal_first(cx, &musicbrainz, &service, false);

    driven.cx.update(|_, cx| {
        cx.update_global::<ResonateApp, _>(|app, _| app.music_folder = Some(music_folder));
    });

    typed(&mut driven, "paper");
    answered(&mut driven);
    driven.settle();

    driven.click("offered-song-0");
    driven.until(|root, cx| {
        let library = root.library.read(cx);

        library
            .offered()
            .songs
            .first()
            .is_some_and(|offer| library.is_explored_queued(&offer.location))
    });

    assert!(driven.read(|root, cx| root.player.read(cx).queue().is_empty()));
}

#[gpui::test]
fn an_album_a_service_offers_opens_its_page_and_the_way_back_is_the_search(
    cx: &mut TestAppContext,
) {
    let musicbrainz = MusicBrainz::new();
    let service = Streaming::new();

    let mut driven = searching_tidal_first(cx, &musicbrainz, &service, true);

    typed(&mut driven, "paper");
    answered(&mut driven);
    driven.settle();

    let searched_from = driven.read(|root, _| root.pane);

    driven.click("offered-album-0");
    driven.until(|root, cx| matches!(root.server.read(cx).page(), Page::Read(_)));

    assert_eq!(driven.read(|root, _| root.pane), Pane::Server);
    assert!(driven.read(|root, cx| {
        matches!(root.server.read(cx).place(), Place::Album { name, .. } if name == "Paper Tides")
    }));

    driven.click("server-back");
    driven.settle();

    assert_eq!(driven.read(|root, _| root.pane), searched_from);
    assert_eq!(
        driven.read(|root, cx| root.library.read(cx).query().to_owned()),
        "paper"
    );
    assert!(driven.cx.debug_bounds("offered-album-0").is_some());
}

#[gpui::test]
fn a_service_that_cannot_be_reached_hands_the_search_to_the_next_and_says_so(
    cx: &mut TestAppContext,
) {
    let musicbrainz = MusicBrainz::new();
    let service = Streaming::new();

    service.away.store(true, Ordering::Relaxed);

    let mut driven = searching_tidal_first(cx, &musicbrainz, &service, true);

    typed(&mut driven, "Lantern Tonight");
    answered(&mut driven);
    driven.until(|root, cx| !root.library.read(cx).found().is_empty());

    assert_eq!(service.asked.lock().len(), 1);
    assert_eq!(
        driven.read(|root, cx| root.library.read(cx).unreached().to_vec()),
        [SearchSource::Service(ServiceKind::Tidal)]
    );
    assert!(driven.cx.debug_bounds("offered-song-0").is_none());
}
