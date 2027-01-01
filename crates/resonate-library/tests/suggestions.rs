use std::{
    io,
    num::NonZeroU32,
    sync::Arc,
    time::{Duration, SystemTime},
};

use parking_lot::Mutex;
use resonate_core::{AlbumId, SourceId, SuggestionAlgorithm};
use resonate_library::{
    AlbumQuery, CoverArt, ExploreSources, Favoured, ImageFormat, KeptSong, Library, Result,
    SavedQuery, Search, SearchOrder, SearchSource, SearchStanding, SearchWalk, Searchers,
    ServiceKind, SortOrder, Sources, TrackQuery, songs_asked,
};
use resonate_providers::{Error as ProvidedError, ProviderOp, Providers, Result as ProvidedResult};

use crate::support::{
    ALBUM, ARTIST, GENRE, RATE, TITLE, TRACK, TRACKS_OF_A_DECADE, Tree, Wav, YEAR, a_music_folder,
    a_music_folder_on_disk, all, asked, delivering_into, held_as, only_album, options, png_art,
    scan, songs_under, source,
};

#[test]
fn a_suggestion_is_read_against_the_catalog_as_the_scan_left_it() -> Result<()> {
    let tree = Tree::new();

    tree.write("lantern.wav", &Wav::new().text(TITLE, "Lantern").build());

    let library = Library::open_in_memory()?;

    scan(&library, &options(&tree))?;

    assert_eq!(library.did_you_mean("tidline")?, None);

    tree.write(
        "ride.wav",
        &Wav::new()
            .text(TITLE, "Paper Boats")
            .text(ARTIST, "Tideline")
            .build(),
    );
    scan(&library, &options(&tree))?;

    assert_eq!(
        library.did_you_mean("tidline")?,
        Some("Tideline".to_owned()),
        "a suggestion was read against the catalog as it stood before the scan"
    );
    Ok(())
}

fn orbits_from_the_nineties(tree: &Tree) {
    for number in 1..=TRACKS_OF_A_DECADE {
        tree.write(
            &format!("orbits/{number:02}.wav"),
            &Wav::new()
                .text(TITLE, &format!("Orbit {number:02}"))
                .text(ARTIST, "The Orbiters")
                .text(ALBUM, "Orbits")
                .text(GENRE, "Progressive Rock")
                .text(YEAR, "1995")
                .text(TRACK, &number.to_string())
                .build(),
        );
    }
}

#[test]
fn a_thin_catalog_offers_no_suggestion_it_cannot_fill() -> Result<()> {
    let tree = Tree::new();

    for (file, title) in [("a.wav", "Alpha"), ("b.wav", "Beta")] {
        tree.write(
            file,
            &Wav::new()
                .text(TITLE, title)
                .text(ARTIST, "The Orbiters")
                .text(ALBUM, "Orbits")
                .text(GENRE, "Progressive Rock")
                .text(YEAR, "1995")
                .build(),
        );
    }

    let library = Library::open_in_memory()?;

    scan(&library, &options(&tree))?;

    let suggestions = library.suggestions()?;

    assert!(
        suggestions.is_empty(),
        "a catalog of two tracks offered {:?}",
        asked(&suggestions)
    );
    Ok(())
}

#[test]
fn every_suggestion_reads_back_through_the_grammar_it_was_written_in() -> Result<()> {
    let tree = Tree::new();

    orbits_from_the_nineties(&tree);

    let library = Library::open_in_memory()?;

    scan(&library, &options(&tree))?;

    let suggestions = library.suggestions()?;

    assert!(
        !suggestions.is_empty(),
        "a catalog of {TRACKS_OF_A_DECADE} tracks offered nothing"
    );

    for suggestion in suggestions.iter() {
        let text = suggestion
            .query
            .text
            .as_deref()
            .expect("a suggestion asks the catalog something");
        let read = Search::read(text);

        assert!(!read.is_empty(), "{text} reads as no search at all");
        assert_eq!(
            read.to_string(),
            *text,
            "{text} did not read back as what it was written as"
        );
        assert!(suggestion.rows > 0, "{text} was offered filling nothing");
        assert!(!suggestion.name.is_empty());
        assert!(!suggestion.reason.says().is_empty());
    }

    let texts = asked(&suggestions);

    assert!(texts.contains(&"year:1990-1999"), "{texts:?}");
    assert!(texts.contains(&"genre:=\"Progressive Rock\""), "{texts:?}");
    assert!(texts.contains(&"artist:=\"The Orbiters\""), "{texts:?}");
    assert!(texts.contains(&"plays:0"), "{texts:?}");
    Ok(())
}

#[test]
fn a_suggestion_says_how_long_it_runs_and_which_covers_picture_it() -> Result<()> {
    let tree = Tree::new();

    orbits_from_the_nineties(&tree);

    let library = Library::open_in_memory()?;

    scan(&library, &options(&tree))?;

    let bare = library.suggestions()?;

    assert!(
        bare.iter()
            .all(|suggestion| suggestion.pictured_by.is_empty() && suggestion.length.is_some()),
        "a catalog with no cover pictured a suggestion or one ran for no time"
    );

    let album = only_album(&library)?;

    assert!(library.land_archive_cover(album.id, &png_art(64))?);

    let pictured = library.suggestions()?;

    assert!(
        pictured
            .iter()
            .all(|suggestion| suggestion.pictured_by == vec![album.id]),
        "the one covered album did not picture every suggestion it fills"
    );
    Ok(())
}

fn a_sleeve(side: u32, mirrored: bool) -> CoverArt {
    let drawn = image::RgbImage::from_fn(side, side, |x, y| {
        let across = if mirrored { side - 1 - x } else { x };
        let (u, v) = (across as f32 / side as f32, y as f32 / side as f32);
        if (0.15..0.55).contains(&u) && (0.2..0.6).contains(&v) {
            image::Rgb([220, 40, 30])
        } else {
            image::Rgb([(u * 60.0) as u8, (v * 90.0) as u8, 70])
        }
    });
    let mut written = std::io::Cursor::new(Vec::new());

    drawn
        .write_to(&mut written, image::ImageFormat::Png)
        .expect("a written picture");

    CoverArt {
        format: ImageFormat::Png,
        bytes: written.into_inner(),
    }
}

fn orbits_in_three_editions(tree: &Tree) {
    for (edition, album) in ["Orbits", "Orbits (Expanded)", "Other Orbits"]
        .into_iter()
        .enumerate()
    {
        for number in 1..=TRACKS_OF_A_DECADE / 2 {
            tree.write(
                &format!("orbits-{edition}/{number:02}.wav"),
                &Wav::new()
                    .text(TITLE, &format!("Orbit {number:02}"))
                    .text(ARTIST, "The Orbiters")
                    .text(ALBUM, album)
                    .text(GENRE, "Progressive Rock")
                    .text(YEAR, "1995")
                    .text(TRACK, &number.to_string())
                    .build(),
            );
        }
    }
}

#[test]
fn one_sleeve_saved_at_two_resolutions_pictures_a_suggestion_once() -> Result<()> {
    let tree = Tree::new();

    orbits_in_three_editions(&tree);

    let library = Library::open_in_memory()?;

    scan(&library, &options(&tree))?;

    let album = |title: &str| -> Result<AlbumId> {
        Ok(library
            .albums(&AlbumQuery::default())?
            .into_iter()
            .find(|album| album.title == title)
            .unwrap_or_else(|| panic!("no album called {title}"))
            .id)
    };
    let edition = album("Orbits")?;
    let expanded = album("Orbits (Expanded)")?;
    let other = album("Other Orbits")?;

    assert!(library.land_archive_cover(edition, &a_sleeve(600, false))?);
    assert!(library.land_archive_cover(expanded, &a_sleeve(250, false))?);
    assert!(library.land_archive_cover(other, &a_sleeve(600, true))?);

    let decade = library
        .suggestions()?
        .iter()
        .find(|suggestion| suggestion.query.text.as_deref() == Some("year:1990-1999"))
        .cloned()
        .expect("the catalog suggests its decade");

    assert_eq!(decade.pictured_by.len(), 2, "{:?}", decade.pictured_by);
    assert!(decade.pictured_by.contains(&other));
    assert!(
        decade.pictured_by.contains(&edition) != decade.pictured_by.contains(&expanded),
        "one sleeve filled two tiles, or none: {:?}",
        decade.pictured_by
    );
    Ok(())
}

#[test]
fn suggestions_are_kept_until_a_name_they_were_built_from_moves() -> Result<()> {
    let tree = Tree::new();

    orbits_from_the_nineties(&tree);

    let library = Library::open_in_memory()?;

    scan(&library, &options(&tree))?;

    let first = library.suggestions()?;

    assert!(
        Arc::ptr_eq(&first, &library.suggestions()?),
        "a second ask with nothing moved worked the suggestions out again"
    );

    library.save_query(
        "kept apart",
        &SavedQuery {
            text: Some("plays:0".to_owned()),
            sort: SortOrder::Title,
            reading: SortOrder::Title.reads(),
            limit: None,
        },
    )?;

    assert!(
        Arc::ptr_eq(&first, &library.suggestions()?),
        "a playlist written moved suggestions that read no playlist"
    );

    let cold = all(&library)?
        .into_iter()
        .next()
        .expect("the scan stored the files it walked");

    library.favour(Favoured::Track(cold.id), true)?;

    assert!(
        !Arc::ptr_eq(&first, &library.suggestions()?),
        "a track written was answered with suggestions from before it"
    );
    Ok(())
}

#[test]
fn a_suggestion_saves_as_the_query_it_already_was() -> Result<()> {
    let tree = Tree::new();

    orbits_from_the_nineties(&tree);

    let library = Library::open_in_memory()?;

    scan(&library, &options(&tree))?;

    let suggestion = library
        .suggestions()?
        .first()
        .cloned()
        .expect("the catalog offers a suggestion");
    let saved = library.save_query(&suggestion.name, &suggestion.query)?;
    let playlist = library
        .playlist(saved)?
        .expect("the suggestion was saved as a playlist");

    assert_eq!(playlist.name, suggestion.name);
    assert_eq!(playlist.query, Some(suggestion.query));
    assert_eq!(u64::from(playlist.entries), suggestion.rows);
    Ok(())
}

struct ExploreCatalog {
    source: SourceId,
    suggestions: Vec<resonate_providers::Song>,
    searched: Mutex<Vec<String>>,
    opened: Mutex<Vec<String>>,
    away: bool,
    picks: Option<SuggestionAlgorithm>,
    recommends: Vec<resonate_providers::Song>,
    asked_like: Mutex<Vec<String>>,
}

impl ExploreCatalog {
    fn with(scheme: &str, suggestions: Vec<resonate_providers::Song>) -> Self {
        Self {
            source: source(scheme),
            suggestions,
            searched: Mutex::default(),
            opened: Mutex::default(),
            away: false,
            picks: None,
            recommends: Vec::new(),
            asked_like: Mutex::default(),
        }
    }

    fn recommending(
        scheme: &str,
        picks: SuggestionAlgorithm,
        recommends: Vec<resonate_providers::Song>,
    ) -> Self {
        Self {
            picks: Some(picks),
            recommends,
            ..Self::with(scheme, Vec::new())
        }
    }

    fn named(self: &Arc<Self>, namespace: &str) -> resonate_providers::SongCatalog {
        resonate_providers::SongCatalog::new(namespace.to_owned(), Arc::clone(self) as _)
    }
}

impl resonate_providers::PlaysInPlace for ExploreCatalog {
    fn scheme(&self) -> &SourceId {
        &self.source
    }

    fn title(&self) -> &'static str {
        "Test catalog"
    }

    fn artists(&self) -> ProvidedResult<Vec<resonate_providers::Artist>> {
        Ok(Vec::new())
    }

    fn artist(
        &self,
        _: &resonate_providers::Id,
    ) -> ProvidedResult<resonate_providers::ArtistAlbums> {
        Err(resonate_providers::not_offered(
            &self.source,
            ProviderOp::Browse,
        ))
    }

    fn album(&self, _: &resonate_providers::Id) -> ProvidedResult<resonate_providers::AlbumSongs> {
        Err(resonate_providers::not_offered(
            &self.source,
            ProviderOp::Browse,
        ))
    }

    fn search(&self, words: &str) -> ProvidedResult<resonate_providers::Found> {
        self.searched.lock().push(words.to_owned());

        if self.away {
            return Err(ProvidedError::Busy {
                provider: self.source.clone(),
                op: ProviderOp::Search,
            });
        }
        Ok(resonate_providers::Found {
            songs: self.suggestions.clone(),
            ..Default::default()
        })
    }

    fn picks_as(&self) -> Option<SuggestionAlgorithm> {
        self.picks
    }

    fn recommended(&self, artist: &str) -> ProvidedResult<Vec<resonate_providers::Song>> {
        self.asked_like.lock().push(artist.to_owned());

        if self.away {
            return Err(ProvidedError::Busy {
                provider: self.source.clone(),
                op: ProviderOp::Browse,
            });
        }
        Ok(self.recommends.clone())
    }

    fn streamed(
        &self,
        id: &resonate_providers::Id,
    ) -> ProvidedResult<resonate_providers::Streamed> {
        self.opened.lock().push(id.to_string());

        let audio = Wav::new().frames(RATE as usize).build();
        let length = audio.len() as u64;
        Ok(resonate_providers::Streamed::seeking(
            io::Cursor::new(audio),
            Some(length),
            Some("audio/wav".to_owned()),
        ))
    }

    fn cover(&self, _: &resonate_providers::Id, _: u32) -> ProvidedResult<Vec<u8>> {
        Err(resonate_providers::not_offered(
            &self.source,
            ProviderOp::Cover,
        ))
    }

    fn cover_of(&self, _: &resonate_providers::Named) -> ProvidedResult<resonate_providers::Id> {
        Err(resonate_providers::not_offered(
            &self.source,
            ProviderOp::Cover,
        ))
    }
}

fn searched_on(catalogs: &[resonate_providers::SongCatalog]) -> ExploreSources {
    ExploreSources::new(SuggestionAlgorithm::Resonate, catalogs, &[])
}

fn explore_song(id: &str, title: &str, artist: &str) -> resonate_providers::Song {
    let mut song =
        resonate_providers::Song::only(resonate_providers::Id::new(id).expect("a provider id"));

    song.title = title.to_owned();
    song.artists = resonate_providers::ArtistNames::one(artist);
    song.length = Some(Duration::from_secs(1));
    song.suffix = Some("wav".to_owned());
    song
}

#[test]
fn a_ranked_service_answers_a_search_with_only_what_the_library_does_not_hold() -> Result<()> {
    let (tree, library) = a_music_folder()?;

    held_as(&tree, "held.wav", "Held Song", RATE as usize);
    scan(&library, &options(&tree))?;

    let tidal = Arc::new(ExploreCatalog::with(
        "tidal",
        vec![
            explore_song("held", "Held Song", "The Orbiters"),
            explore_song("new", "A New Song", "The Orbiters"),
        ],
    ));
    let catalogs = [tidal.named("tidal")];
    let order = SearchOrder::of([
        SearchSource::Service(ServiceKind::AppleMusic),
        SearchSource::Service(ServiceKind::Tidal),
        SearchSource::MusicBrainz,
    ]);

    let searchers = Searchers::ranked(&order, None, &catalogs);

    assert_eq!(
        searchers.sources().collect::<Vec<_>>(),
        [SearchSource::Service(ServiceKind::Tidal)]
    );

    let asked = songs_asked("song the orbiters").expect("words worth asking");
    let step = searchers
        .begin(asked)
        .and_then(SearchWalk::step)
        .expect("a service to ask");
    let offers = library.offers_not_held(step.answer.offers)?;

    assert_eq!(step.standing, SearchStanding::Whole);
    assert_eq!(
        offers
            .songs
            .iter()
            .map(|offer| offer.song.title.as_str())
            .collect::<Vec<_>>(),
        ["A New Song"]
    );
    assert_eq!(*tidal.searched.lock(), ["song the orbiters"]);
    Ok(())
}

#[test]
fn explore_uses_the_library_and_mix_seeds_and_keeps_new_songs_from_answering_services() -> Result<()>
{
    let (tree, library) = a_music_folder()?;

    held_as(&tree, "held.wav", "Held Song", RATE as usize);
    tree.write(
        "other.wav",
        &Wav::new()
            .frames(RATE as usize)
            .text(ARTIST, "Other Artist")
            .text(TITLE, "Another Song")
            .build(),
    );
    scan(&library, &options(&tree))?;

    let first = Arc::new(ExploreCatalog::with(
        "first",
        vec![
            explore_song("held", "Held Song", "The Orbiters"),
            explore_song("new", "A New Song", "The Orbiters"),
            explore_song("other", "A New Song", "Other Artist"),
            explore_song("else", "Unrelated", "Unrelated Artist"),
        ],
    ));
    let second = Arc::new(ExploreCatalog::with(
        "second",
        vec![explore_song("duplicate", "A New Song", "THE ORBITERS")],
    ));
    let away = Arc::new(ExploreCatalog {
        away: true,
        ..ExploreCatalog::with("away", Vec::new())
    });

    let sources = searched_on(&[
        resonate_providers::SongCatalog::new("first".to_owned(), first.clone()),
        resonate_providers::SongCatalog::new("second".to_owned(), second.clone()),
        resonate_providers::SongCatalog::new("away".to_owned(), away.clone()),
    ]);
    let cache = resonate_library::ExploreCache::default();

    let home = library.explore(None, &sources, &cache, false)?;

    assert_eq!(home.failed, 1);
    assert_eq!(home.songs.len(), 2);
    assert!(home.songs.iter().all(|offer| offer.catalog == "first"));
    assert_eq!(first.searched.lock().len(), 2);
    assert_eq!(away.searched.lock().len(), 1);
    assert!(first.opened.lock().is_empty());
    assert_eq!(library.explore(None, &sources, &cache, false)?, home);
    assert_eq!(first.searched.lock().len(), 2);

    let mix = SavedQuery {
        text: Some("artist:=\"the orbiters\"".to_owned()),
        ..SavedQuery::default()
    };
    let found = library.explore(Some(&mix), &sources, &cache, false)?;

    assert_eq!(found.songs.len(), 1);
    assert_eq!(found.songs[0].song.id.as_str(), "new");
    assert_eq!(first.searched.lock().len(), 2);
    assert_eq!(songs_under(&tree).len(), 2);

    library.explore(Some(&mix), &sources, &cache, true)?;

    assert_eq!(first.searched.lock().len(), 3);
    assert_eq!(
        first.searched.lock().last().map(String::as_str),
        Some("the orbiters")
    );
    Ok(())
}

fn a_library_of_the_orbiters() -> Result<(Tree, Library, std::path::PathBuf)> {
    let (tree, library, database) = a_music_folder_on_disk()?;

    held_as(&tree, "held.wav", "Held Song", RATE as usize);
    scan(&library, &options(&tree))?;
    Ok((tree, library, database))
}

fn ids(found: &resonate_library::ExploreResult) -> Vec<&str> {
    found
        .songs
        .iter()
        .map(|offer| offer.song.id.as_str())
        .collect()
}

#[test]
fn a_service_chosen_to_pick_and_play_is_asked_for_songs_like_an_artist_and_no_other_is_searched()
-> Result<()> {
    let (_tree, library, _database) = a_library_of_the_orbiters()?;
    let tidal = Arc::new(ExploreCatalog::recommending(
        "tidal",
        SuggestionAlgorithm::Tidal,
        vec![
            explore_song("held", "Held Song", "The Orbiters"),
            explore_song("like", "Close Orbit", "Solar Drift"),
        ],
    ));
    let other = Arc::new(ExploreCatalog::with(
        "other",
        vec![explore_song("searched", "Searched", "The Orbiters")],
    ));

    let catalogs = [other.named("other"), tidal.named("tidal")];
    let sources = ExploreSources::new(SuggestionAlgorithm::Tidal, &catalogs, &[]);
    let cache = resonate_library::ExploreCache::default();

    let found = library.explore(None, &sources, &cache, false)?;

    assert_eq!(sources.algorithm(), SuggestionAlgorithm::Tidal);
    assert_eq!(ids(&found), ["like"]);
    assert_eq!(tidal.asked_like.lock().len(), 1);
    assert!(tidal.searched.lock().is_empty());
    assert!(other.searched.lock().is_empty());

    let own = ExploreSources::new(SuggestionAlgorithm::Resonate, &catalogs, &[]);
    let searched = library.explore(None, &own, &cache, false)?;

    assert!(!own.same_sources(&sources));
    assert_eq!(ids(&searched), ["searched"]);
    Ok(())
}

#[test]
fn songs_picked_by_a_service_that_does_not_play_are_found_on_the_ones_that_do_and_kept()
-> Result<()> {
    let (_tree, library, database) = a_library_of_the_orbiters()?;
    let picking = Arc::new(ExploreCatalog::recommending(
        "ytmusic",
        SuggestionAlgorithm::YoutubeMusic,
        vec![
            explore_song("video-1", "Close Orbit", "Solar Drift"),
            explore_song("video-2", "Nowhere Else", "Solar Drift"),
        ],
    ));
    let playing = Arc::new(ExploreCatalog::with(
        "first",
        vec![explore_song("like", "Close Orbit", "Solar Drift")],
    ));

    let sources = ExploreSources::new(
        SuggestionAlgorithm::YoutubeMusic,
        &[playing.named("first")],
        &[picking.named("ytmusic")],
    );
    let cache = resonate_library::ExploreCache::default();

    let found = library.explore(None, &sources, &cache, false)?;

    assert_eq!(ids(&found), ["like"]);
    assert_eq!(found.songs[0].catalog, "first");
    assert_eq!(playing.searched.lock().len(), 2);

    drop(library);

    let reopened = Library::open(&database)?;
    let fresh = resonate_library::ExploreCache::default();

    assert_eq!(reopened.explore(None, &sources, &fresh, false)?, found);
    assert_eq!(picking.asked_like.lock().len(), 1);
    assert_eq!(playing.searched.lock().len(), 2);

    reopened.explore(None, &sources, &fresh, true)?;

    assert_eq!(picking.asked_like.lock().len(), 2);
    Ok(())
}

#[test]
fn resonate_picks_where_the_chosen_service_is_away_has_nothing_or_is_not_set_up() -> Result<()> {
    let (_tree, library, _database) = a_library_of_the_orbiters()?;
    let playing = Arc::new(ExploreCatalog::with(
        "first",
        vec![explore_song("searched", "Searched", "The Orbiters")],
    ));
    let away = Arc::new(ExploreCatalog {
        away: true,
        ..ExploreCatalog::recommending("ytmusic", SuggestionAlgorithm::YoutubeMusic, Vec::new())
    });
    let empty = Arc::new(ExploreCatalog::recommending(
        "ytmusic",
        SuggestionAlgorithm::YoutubeMusic,
        Vec::new(),
    ));

    let picked = |recommenders: &[resonate_providers::SongCatalog]| {
        let sources = ExploreSources::new(
            SuggestionAlgorithm::YoutubeMusic,
            &[playing.named("first")],
            recommenders,
        );
        let cache = resonate_library::ExploreCache::default();
        library
            .explore(None, &sources, &cache, true)
            .map(|found| (sources.algorithm(), found))
    };

    let (_, unreached) = picked(&[away.named("ytmusic")])?;
    let (_, nothing) = picked(&[empty.named("ytmusic")])?;
    let (algorithm, unset) = picked(&[])?;

    assert_eq!(ids(&unreached), ["searched"]);
    assert_eq!(unreached.failed, 1);
    assert_eq!(ids(&nothing), ["searched"]);
    assert_eq!(nothing.failed, 0);
    assert_eq!(ids(&unset), ["searched"]);
    assert_eq!(algorithm, SuggestionAlgorithm::Resonate);
    Ok(())
}

#[test]
fn a_service_that_may_not_stream_is_never_suggested_from_and_one_that_may_not_download_says_so()
-> Result<()> {
    let (_tree, library, _database) = a_library_of_the_orbiters()?;
    let silent = Arc::new(ExploreCatalog::with(
        "silent",
        vec![explore_song("unheard", "Unheard", "The Orbiters")],
    ));
    let playing = Arc::new(ExploreCatalog::with(
        "playing",
        vec![explore_song("heard", "Heard", "The Orbiters")],
    ));
    let download_only = resonate_providers::Roles {
        stream: false,
        download: true,
    };
    let stream_only = resonate_providers::Roles {
        stream: true,
        download: false,
    };

    let sources = searched_on(&[
        silent.named("silent").given(download_only),
        playing.named("playing").given(stream_only),
    ]);

    let cache = resonate_library::ExploreCache::default();
    let found = library.explore(None, &sources, &cache, false)?;

    assert_eq!(ids(&found), ["heard"]);
    assert!(!found.songs[0].keeps);
    assert!(silent.searched.lock().is_empty());
    assert!(searched_on(&[silent.named("silent").given(download_only)]).is_empty());
    Ok(())
}

#[test]
fn an_explored_youtube_music_song_is_kept_by_its_video_and_not_from_its_stream() -> Result<()> {
    let (_tree, library) = a_music_folder()?;
    let service = Arc::new(ExploreCatalog::with("ytmusic", Vec::new()));
    let song = explore_song("dQw4w9WgXcQ", "The Chosen Song", "The Orbiters");

    let offer = resonate_library::ExploreOffer {
        catalog: "ytmusic".to_owned(),
        service: "YouTube Music".to_owned(),
        location: resonate_providers::Named::Song(song.id.clone()).location(&service.source),
        keeps: true,
        song,
    };

    assert_eq!(library.keep_explored(offer)?, KeptSong::Queued);
    assert_eq!(library.keeps_queued()?, 1);
    assert_eq!(library.keeps_served_queued()?, 0);
    Ok(())
}

#[test]
fn an_explored_song_streams_without_a_copy_and_its_exact_download_survives_reopening() -> Result<()>
{
    let (tree, library, database) = a_music_folder_on_disk()?;
    let service = Arc::new(ExploreCatalog::with("exact", Vec::new()));
    let song = explore_song("song-42", "The Chosen Song", "The Orbiters");

    let location = resonate_providers::Named::Song(song.id.clone()).location(&service.source);
    let offer = resonate_library::ExploreOffer {
        catalog: "first".to_owned(),
        service: "Test catalog".to_owned(),
        location: location.clone(),
        keeps: true,
        song,
    };
    let playing = Arc::clone(&service);
    let sources = Sources::local().and(Arc::new(resonate_library::PlayedInPlace::new(
        service.source.clone(),
        move |_: &SourceId| Some(Arc::clone(&playing) as Arc<dyn resonate_providers::PlaysInPlace>),
    )));

    let (decoder, _) =
        resonate_codec::Decoder::open(&sources, &location).expect("the stream plays");

    drop(decoder);

    assert!(songs_under(&tree).is_empty());

    assert_eq!(library.keep_explored(offer.clone())?, KeptSong::Queued);
    assert_eq!(library.keep_explored(offer.clone())?, KeptSong::Queued);
    assert_eq!(library.keeps_served_queued()?, 1);
    assert!(library.kept_explored_locations()?.contains(&location));

    drop(library);

    let library = Library::open(&database)?;

    delivering_into(&library, &tree);

    let changed = Providers::none().with_song_catalog(resonate_providers::SongCatalog::new(
        "another catalog".to_owned(),
        service.clone(),
    ));

    assert_eq!(library.keep_pending(&changed, &|| false)?.landed, 0);
    assert_eq!(*service.opened.lock(), ["song-42"]);

    let providers = changed.with_song_catalog(resonate_providers::SongCatalog::new(
        "first".to_owned(),
        service.clone(),
    ));

    assert_eq!(library.keep_pending(&providers, &|| false)?.landed, 1);
    assert_eq!(*service.opened.lock(), ["song-42", "song-42"]);
    assert_eq!(songs_under(&tree).len(), 1);

    scan(&library, &options(&tree))?;

    let tracks = library.tracks(&TrackQuery::default())?;

    assert_eq!(tracks.len(), 1);
    assert_eq!(tracks[0].title, "The Chosen Song");
    assert_eq!(
        library.keep_explored(offer)?,
        KeptSong::AlreadyHeld(tracks[0].id)
    );
    assert_eq!(library.keeps_served_queued()?, 0);
    Ok(())
}

#[test]
fn explore_rotates_direct_and_related_artists_and_stays_stable_within_the_day() {
    let direct = ["First", "Second", "Third"].map(str::to_owned);
    let kinship = resonate_library::Kinship::of(&[
        ("First".to_owned(), "Jazz".to_owned()),
        ("Kindred One".to_owned(), "Jazz".to_owned()),
        ("Kindred Two".to_owned(), "Jazz".to_owned()),
        ("Kindred Three".to_owned(), "Jazz".to_owned()),
    ]);

    let today = resonate_library::explore_seeds(&direct, &kinship, 0);

    assert_eq!(today, ["First", "Second", "Kindred One", "Kindred Three"]);
    assert_eq!(resonate_library::explore_seeds(&direct, &kinship, 0), today);
    assert_eq!(
        resonate_library::explore_seeds(&direct, &kinship, 1),
        ["Second", "Third", "Kindred Three", "Kindred Two"],
    );
}

#[test]
fn explore_blueprints_and_playlists_generate_custom_curated_lists_and_share_cache() -> Result<()> {
    let profile = resonate_library::ExploreProfile {
        recent_artists: vec!["The Orbiters".to_owned(), "Solar Drift".to_owned()],
        favourite_artists: vec!["Lunar Echo".to_owned()],
        top_artists: vec!["The Orbiters".to_owned(), "Solar Drift".to_owned()],
        left_behind_artists: vec!["Old Comet".to_owned()],
        top_genres: vec!["space rock".to_owned()],
    };
    let kinship = resonate_library::Kinship::of(&[
        ("The Orbiters".to_owned(), "space rock".to_owned()),
        ("Solar Drift".to_owned(), "space rock".to_owned()),
        ("Kindred Star".to_owned(), "space rock".to_owned()),
        ("Lunar Echo".to_owned(), "dream pop".to_owned()),
        ("Old Comet".to_owned(), "space rock".to_owned()),
    ]);

    let blueprints = resonate_library::explore_blueprints(&profile, &kinship, 0);

    assert!(
        blueprints
            .iter()
            .any(|bp| bp.kind == resonate_library::ExplorePlaylistKind::DiscoverMix)
    );
    assert!(
        blueprints
            .iter()
            .any(|bp| bp.kind == resonate_library::ExplorePlaylistKind::BeyondArtist)
    );
    assert!(
        blueprints
            .iter()
            .any(|bp| bp.kind == resonate_library::ExplorePlaylistKind::GenreDiscovery)
    );
    assert!(
        blueprints
            .iter()
            .any(|bp| bp.kind == resonate_library::ExplorePlaylistKind::FavouritesExpansion)
    );
    assert!(
        blueprints
            .iter()
            .any(|bp| bp.kind == resonate_library::ExplorePlaylistKind::RediscoverBeyond)
    );

    let (tree, library) = a_music_folder()?;

    held_as(&tree, "held.wav", "Held Song", RATE as usize);
    tree.write(
        "other.wav",
        &Wav::new()
            .frames(RATE as usize)
            .text(ARTIST, "Solar Drift")
            .text(TITLE, "Owned Drift")
            .build(),
    );
    scan(&library, &options(&tree))?;

    let mut song_a = explore_song("a1", "Orbit One", "The Orbiters");

    song_a.album = Some("Album One".to_owned());

    let mut song_b = explore_song("a2", "Orbit Two", "The Orbiters");

    song_b.album = Some("Album One".to_owned());

    let mut song_c = explore_song("a3", "Orbit Three", "The Orbiters");

    song_c.album = Some("Album One".to_owned());

    let song_d = explore_song("b1", "Drift Away", "Solar Drift");
    let song_e = explore_song("b2", "Drift Back", "Solar Drift");

    let service = Arc::new(ExploreCatalog::with(
        "first",
        vec![
            explore_song("held", "Held Song", "The Orbiters"),
            song_a,
            song_b,
            song_c,
            song_d,
            song_e,
        ],
    ));
    let sources = searched_on(&[resonate_providers::SongCatalog::new(
        "first".to_owned(),
        service.clone(),
    )]);
    let cache = resonate_library::ExploreCache::default();

    let first_run = library.explore_playlists(&sources, &cache, false)?;

    assert!(!first_run.playlists.is_empty());

    let searches_after_first = service.searched.lock().len();

    assert_eq!(searches_after_first, 2);

    let discover = &first_run.playlists[0];

    assert_eq!(
        discover.kind,
        resonate_library::ExplorePlaylistKind::DiscoverMix
    );
    assert!(
        discover
            .songs
            .iter()
            .all(|offer| offer.song.title != "Held Song")
    );

    let album_one_count = discover
        .songs
        .iter()
        .filter(|offer| offer.song.album.as_deref() == Some("Album One"))
        .count();

    assert!(album_one_count <= 2);

    let second_run = library.explore_playlists(&sources, &cache, false)?;

    assert_eq!(second_run, first_run);
    assert_eq!(service.searched.lock().len(), searches_after_first);
    Ok(())
}

#[test]
fn weave_mix_interleaves_streamed_suggestions_and_avoids_adjacent_same_artist() {
    let source = SourceId::new("first").expect("a source");
    let make_offer = |id: &str, title: &str, artist: &str| {
        let song = explore_song(id, title, artist);
        let location = resonate_providers::Named::Song(song.id.clone()).location(&source);
        resonate_library::ExploreOffer {
            catalog: "first".to_owned(),
            service: "Test".to_owned(),
            location,
            keeps: true,
            song,
        }
    };

    let local = vec![
        ("L1", "Alpha"),
        ("L2", "Beta"),
        ("L3", "Gamma"),
        ("L4", "Delta"),
        ("L5", "Epsilon"),
        ("L6", "Zeta"),
        ("L7", "Eta"),
    ];
    let suggestions = vec![
        make_offer("s1", "Sug One", "Gamma"),
        make_offer("s2", "Sug Two", "Nova"),
        make_offer("s3", "Sug Three", "Orion"),
    ];

    let woven = resonate_library::weave_mix(local, |(_, artist)| Some(*artist), suggestions);

    assert_eq!(woven.len(), 9);
    assert!(matches!(
        woven[0],
        resonate_library::MixEntry::Local(("L1", _))
    ));
    assert!(matches!(
        woven[1],
        resonate_library::MixEntry::Local(("L2", _))
    ));
    assert!(matches!(
        woven[2],
        resonate_library::MixEntry::Local(("L3", _))
    ));

    match &woven[3] {
        resonate_library::MixEntry::Suggested(offer) => {
            assert_eq!(offer.song.artist_line().as_deref(), Some("Nova"));
        }

        resonate_library::MixEntry::Local(_) => panic!("expected a suggested song after 3 locals"),
    }

    assert!(matches!(
        woven[4],
        resonate_library::MixEntry::Local(("L4", _))
    ));
    assert!(matches!(
        woven[5],
        resonate_library::MixEntry::Local(("L5", _))
    ));
    assert!(matches!(
        woven[6],
        resonate_library::MixEntry::Local(("L6", _))
    ));
    assert!(matches!(woven[7], resonate_library::MixEntry::Suggested(_)));
    assert!(matches!(
        woven[8],
        resonate_library::MixEntry::Local(("L7", _))
    ));
}

#[test]
fn explore_playlists_persist_across_restarts_until_refreshed_or_expired() -> Result<()> {
    let (tree, library, database) = a_music_folder_on_disk()?;

    held_as(&tree, "held.wav", "Held Song", RATE as usize);
    tree.write(
        "other.wav",
        &Wav::new()
            .frames(RATE as usize)
            .text(ARTIST, "Solar Drift")
            .text(TITLE, "Owned Drift")
            .build(),
    );
    scan(&library, &options(&tree))?;

    let mut song_a = explore_song("a1", "Orbit One", "The Orbiters");

    song_a.album = Some("Album One".to_owned());
    song_a.disc = Some(1);
    song_a.track = Some(3);
    song_a.cover = resonate_providers::Id::new("cov-1");
    song_a.favourite = Some(true);
    song_a.rating = resonate_core::titles::Rating::Explicit;

    let song_b = explore_song("b1", "Drift Away", "Solar Drift");

    let service = Arc::new(ExploreCatalog::with(
        "first",
        vec![
            explore_song("held", "Held Song", "The Orbiters"),
            song_a,
            song_b,
        ],
    ));
    let sources = searched_on(&[resonate_providers::SongCatalog::new(
        "first".to_owned(),
        service.clone(),
    )]);
    let first_cache = resonate_library::ExploreCache::default();

    let first_run = library.explore_playlists(&sources, &first_cache, false)?;

    assert!(!first_run.playlists.is_empty());

    let searches_after_cold = service.searched.lock().len();

    assert_eq!(searches_after_cold, 2);

    drop(library);

    let reopened = Library::open(&database)?;
    let fresh_cache = resonate_library::ExploreCache::default();

    let warm_run = reopened.explore_playlists(&sources, &fresh_cache, false)?;

    assert_eq!(warm_run, first_run);
    assert_eq!(service.searched.lock().len(), searches_after_cold);

    let other_server = searched_on(&[resonate_providers::SongCatalog::new(
        "second-server".to_owned(),
        service.clone(),
    )]);
    let other_cache = resonate_library::ExploreCache::default();

    let other_run = reopened.explore_playlists(&other_server, &other_cache, false)?;

    assert!(!other_run.playlists.is_empty());
    assert_eq!(service.searched.lock().len(), searches_after_cold + 2);

    let refreshed = reopened.explore_playlists(&sources, &fresh_cache, true)?;

    assert_eq!(refreshed, first_run);
    assert_eq!(service.searched.lock().len(), searches_after_cold + 4);

    let expiry_cache = resonate_library::ExploreCache::default();
    let blueprints = reopened.explore_blueprints()?;
    let day = resonate_core::Calendar::local().day_of(SystemTime::now());

    let still_warm = expiry_cache.hydrate_blueprints_with(
        day + resonate_library::EXPLORE_CACHE_DAYS - 1,
        blueprints.clone(),
        &sources,
        false,
        &reopened,
    );

    assert!(!still_warm.artists().is_empty());
    assert_eq!(service.searched.lock().len(), searches_after_cold + 4);

    let expired_cache = resonate_library::ExploreCache::default();
    let _expired = expired_cache.hydrate_blueprints_with(
        day + resonate_library::EXPLORE_CACHE_DAYS,
        blueprints,
        &sources,
        false,
        &reopened,
    );

    assert_eq!(service.searched.lock().len(), searches_after_cold + 6);
    Ok(())
}

#[test]
fn explore_covers_survive_reopening_and_are_shared_by_cover_id_within_a_catalog() -> Result<()> {
    let (_tree, library, database) = a_music_folder_on_disk()?;
    let source = SourceId::new("test-cover").expect("a source id");
    let offer_of = |id: &str, catalog: &str| {
        let mut song = explore_song(id, "Orbit One", "The Orbiters");

        song.cover = resonate_providers::Id::new("sleeve");
        resonate_library::ExploreOffer {
            catalog: catalog.to_owned(),
            service: "Test".to_owned(),
            location: resonate_providers::Named::Song(song.id.clone()).location(&source),
            keeps: true,
            song,
        }
    };
    let offer = offer_of("one", "first");
    let side = NonZeroU32::new(128).expect("a drawn side");
    let bytes = b"a cover";

    assert!(library.explore_cover(&offer, side).is_none());

    library.keep_explore_cover(&offer, side, bytes);
    drop(library);

    let reopened = Library::open(&database)?;
    let from_same_album = offer_of("two", "first");

    assert_eq!(
        reopened.explore_cover(&from_same_album, side).as_deref(),
        Some(bytes.as_slice())
    );
    assert!(
        reopened
            .explore_cover(&offer_of("one", "second"), side)
            .is_none()
    );
    assert!(
        reopened
            .explore_cover(&offer, side.saturating_mul(side))
            .is_none()
    );

    let connection = rusqlite::Connection::open(&database).expect("the catalog reopens");

    connection
        .execute(
            "UPDATE explore_covers SET day = day - ?1",
            [resonate_library::EXPLORE_CACHE_DAYS],
        )
        .expect("the cover expires");

    assert!(reopened.explore_cover(&offer, side).is_none());

    reopened.keep_explore_cover(&offer, side, bytes);

    assert_eq!(
        reopened.explore_cover(&offer, side).as_deref(),
        Some(bytes.as_slice())
    );
    Ok(())
}
