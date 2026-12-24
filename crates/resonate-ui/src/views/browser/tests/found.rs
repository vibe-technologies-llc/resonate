use std::{sync::Arc, time::Duration};

use gpui::{
    Modifiers, MouseButton, Pixels, Point, TestAppContext, TestBackgroundExecutorExt as _, point,
    px, size,
};
use parking_lot::Mutex;
use resonate_core::{ArtistId, ArtistsDrawn, MediaLocation, SourceId, TrackId, ZoneId};
use resonate_library::{ARRIVING, ArtistProfile, Genre, Library, LifeSpan, Link};
use resonate_providers::Providers;

use super::{
    fixtures::{
        Delivers, LANTERN_TONIGHT, LANTERN_TONIGHT_GROUP, LANTERN_TONIGHT_RELEASE, LIGHTS_GROUP,
        MARLOW_FENN, MusicBrainz, Streams, Then, marlow_fenn, mbid,
    },
    searching::typed,
};
use crate::{
    Supplying,
    downloads::{Download, Fetching, LANDED_STAYS_FOR},
    driven::{Driven, Folder, Reaching},
    icons::Icon,
    models::Selection,
    motion, theme,
    views::{
        browser::{ArtistShows, DiscographyFilter},
        menu::Menu,
        root::Pane,
        search::SearchShows,
    },
    words,
};

fn a_reach_for_an_album_not_held(cx: &mut TestAppContext) -> Driven {
    let folder = Folder::new();
    let reaching = Reaching {
        reference: Arc::new(MusicBrainz::new()),
        register: Arc::new(|_: &Supplying<'_>| Providers::none()),
    };
    let library = Arc::new(Library::open_in_memory().expect("a catalog in memory"));

    let mut driven = Driven::reaching(cx, library, &folder, reaching);

    typed(&mut driven, "Lantern Tonight");
    driven.until(|root, cx| !root.library.read(cx).albums_found().is_empty());
    driven
}

#[gpui::test]
fn an_album_not_held_opens_its_page_when_the_lookup_lands(cx: &mut TestAppContext) {
    let mut driven = a_reach_for_an_album_not_held(cx);

    driven.root.update(&mut driven.cx, |root, cx| {
        root.open_album_not_held(mbid(LANTERN_TONIGHT_GROUP), cx);
    });
    driven.until(|root, cx| matches!(root.library.read(cx).selection(), Selection::Album(_)));

    assert_eq!(driven.read(|root, _| root.pane), Pane::Tracks);
}

#[gpui::test]
fn a_song_downloaded_on_an_album_opened_from_the_search_stays_on_it_as_the_held_row(
    cx: &mut TestAppContext,
) {
    let folder = Folder::new();
    let music = Folder::new();
    let file = folder.tone("delivered.wav", 1);
    let reaching = Reaching {
        reference: Arc::new(MusicBrainz::new()),
        register: Arc::new(move |_: &Supplying<'_>| {
            Providers::none().and(Arc::new(Delivers {
                source: SourceId::new("shop").expect("a source name"),
                file: file.clone(),
                positions: Arc::default(),
            }))
        }),
    };
    let library = Arc::new(Library::open_in_memory().expect("a catalog in memory"));

    let mut driven = Driven::reaching(cx, Arc::clone(&library), &folder, reaching);
    let music_folder = music.path().to_path_buf();

    driven.cx.update(|_, cx| {
        gpui::GlobalContext::update_global::<crate::ResonateApp, _>(cx, |global, _| {
            global.music_folder = Some(music_folder);
        });
    });

    typed(&mut driven, "Lantern Tonight");
    driven.until(|root, cx| !root.library.read(cx).found().is_empty());
    driven.root.update(&mut driven.cx, |root, cx| {
        root.open_album_not_held(mbid(LIGHTS_GROUP), cx);
    });
    driven.until(|root, cx| root.library.read(cx).release_tracks().len() == 2);

    let opened = driven.read(|root, cx| root.library.read(cx).selection());

    driven.click("unheld-title-1");
    driven.until(|root, cx| {
        root.library
            .read(cx)
            .release_tracks()
            .iter()
            .any(|row| row.title == "Skyline" && row.track.is_some())
    });

    let shown = driven.read(|root, cx| {
        let library = root.library.read(cx);
        (
            library.selection(),
            library
                .listing()
                .iter()
                .map(|track| track.title.clone())
                .collect::<Vec<_>>(),
            library.rows().len(),
        )
    });

    assert_eq!(
        shown,
        (opened, vec!["Skyline".to_owned()], 2),
        "the song downloaded left the album it was pressed on"
    );

    typed(&mut driven, "Lantern");
    driven.until(|root, cx| root.library.read(cx).listing().is_empty());
}

#[gpui::test]
fn an_album_not_held_does_not_open_over_a_pane_the_window_moved_to_while_it_was_asked(
    cx: &mut TestAppContext,
) {
    let mut driven = a_reach_for_an_album_not_held(cx);

    driven.root.update(&mut driven.cx, |root, cx| {
        root.open_album_not_held(mbid(LANTERN_TONIGHT_GROUP), cx);
        root.set_pane(Pane::Queue, cx);
    });
    driven.settle();

    assert_eq!(driven.read(|root, _| root.pane), Pane::Queue);
    assert!(!matches!(
        driven.read(|root, cx| root.library.read(cx).selection()),
        Selection::Album(_)
    ));
}

#[gpui::test]
fn a_lookup_pressed_goes_stale_when_a_pane_a_menu_or_another_lookup_moves_the_window_on(
    cx: &mut TestAppContext,
) {
    let mut driven = a_reach_for_an_album_not_held(cx);

    let stale = driven.root.update(&mut driven.cx, |root, cx| {
        let pressed = root.press_a_lookup();

        assert!(!root.window_has_moved_on_from(pressed, cx));

        root.set_pane(Pane::Queue, cx);

        let after_the_pane = root.window_has_moved_on_from(pressed, cx);

        let pressed = root.press_a_lookup();

        root.open_a_menu(
            Menu::at(Point::default()).does(Icon::Play, "Play", |_, _, _| {}),
            cx,
        );

        let after_a_menu = root.window_has_moved_on_from(pressed, cx);

        let first = root.press_a_lookup();
        let second = root.press_a_lookup();
        (
            after_the_pane,
            after_a_menu,
            root.window_has_moved_on_from(first, cx),
            root.window_has_moved_on_from(second, cx),
        )
    });

    assert_eq!(stale, (true, true, true, false));
}

#[gpui::test]
fn a_found_song_pressed_lands_once_as_the_held_track_and_plays(cx: &mut TestAppContext) {
    let folder = Folder::new();
    let music = Folder::new();
    let file = folder.tone("delivered.wav", 1);
    let positions = Arc::new(Mutex::new(Vec::new()));
    let heard = Arc::clone(&positions);

    let reaching = Reaching {
        reference: Arc::new(MusicBrainz::new()),
        register: Arc::new(move |_: &Supplying<'_>| {
            Providers::none().and(Arc::new(Delivers {
                source: SourceId::new("shop").expect("a source name"),
                file: file.clone(),
                positions: Arc::clone(&heard),
            }))
        }),
    };
    let library = Arc::new(Library::open_in_memory().expect("a catalog in memory"));

    let mut driven = Driven::reaching(cx, Arc::clone(&library), &folder, reaching);
    let music_folder = music.path().to_path_buf();

    driven.cx.update(|_, cx| {
        gpui::GlobalContext::update_global::<crate::ResonateApp, _>(cx, |global, _| {
            global.music_folder = Some(music_folder);
        });
    });

    typed(&mut driven, "Lantern Tonight");
    driven.until(|root, cx| !root.library.read(cx).found().is_empty());
    driven.click("unheld-title-0");
    driven.until(|root, cx| {
        let library = root.library.read(cx);
        !library.listing().is_empty() && library.found().is_empty()
    });

    assert_eq!(
        driven.read(|root, cx| root.library.read(cx).listing().len()),
        1
    );

    driven.until(|root, cx| root.player.read(cx).state().current.is_some());

    assert!(
        driven.read(|root, cx| !root.library.read(cx).is_awaited(&mbid(LANTERN_TONIGHT))),
        "a song pressed and landed within half a minute plays once and is awaited no more"
    );
    assert_eq!(
        positions.lock().clone(),
        vec![None],
        "the one ask began from what the search found, before the release was read"
    );
}

#[gpui::test]
fn a_download_that_landed_leaves_the_sidebar_and_the_panel_on_its_own(cx: &mut TestAppContext) {
    let folder = Folder::new();
    let music = Folder::new();
    let file = folder.tone("delivered.wav", 1);

    let reaching = Reaching {
        reference: Arc::new(MusicBrainz::new()),
        register: Arc::new(move |_: &Supplying<'_>| {
            Providers::none().and(Arc::new(Delivers {
                source: SourceId::new("shop").expect("a source name"),
                file: file.clone(),
                positions: Arc::default(),
            }))
        }),
    };
    let library = Arc::new(Library::open_in_memory().expect("a catalog in memory"));

    let mut driven = Driven::reaching(cx, library, &folder, reaching);
    let music_folder = music.path().to_path_buf();

    driven.cx.update(|_, cx| {
        gpui::GlobalContext::update_global::<crate::ResonateApp, _>(cx, |global, _| {
            global.music_folder = Some(music_folder);
        });
    });

    typed(&mut driven, "Lantern Tonight");
    driven.until(|root, cx| !root.library.read(cx).found().is_empty());
    driven.click("unheld-title-0");
    driven.until(|root, cx| {
        let library = root.library.read(cx);
        library
            .downloads()
            .first()
            .is_some_and(|download| library.fetching(download) == Fetching::Downloaded)
    });
    driven.click("downloads");
    driven.settle();

    let shown_once_landed = driven.cx.debug_bounds("download-0").is_some();

    driven.cx.executor().advance_clock(LANDED_STAYS_FOR);
    driven.settle();

    let leaving = driven.read(|root, cx| {
        root.library
            .read(cx)
            .downloads()
            .first()
            .is_some_and(Download::is_leaving)
    });
    let drawn_as_it_leaves = driven.cx.debug_bounds("download-0").is_some();

    driven.cx.executor().advance_clock(motion::LEAVES_OVER);
    driven.settle();

    let left = driven.read(|root, cx| root.library.read(cx).downloads().is_empty());

    assert!(shown_once_landed, "a landed download was gone at once");
    assert!(leaving, "a landed download stayed past its moment");
    assert!(drawn_as_it_leaves, "a leaving download was not drawn out");
    assert!(left, "a landed download never left the list");
    assert!(driven.cx.debug_bounds("download-0").is_none());
    assert!(
        driven.cx.debug_bounds("downloads").is_none(),
        "the sidebar's row stood with nothing left to follow"
    );

    driven.until(|root, cx| !root.library.read(cx).listing().is_empty());

    assert_eq!(
        driven.read(|root, cx| root.library.read(cx).listing().len()),
        1,
        "the song that left the list was not kept once"
    );
}

fn a_found_song_streamed_by(cx: &mut TestAppContext, then: Then) -> (Driven, Streams, Folder) {
    let folder = Folder::new();
    let music = Folder::new();
    let streams = Streams::of(&folder.tone("delivered.wav", 4), then);
    let offered = streams.clone();

    let reaching = Reaching {
        reference: Arc::new(MusicBrainz::new()),
        register: Arc::new(move |_: &Supplying<'_>| {
            Providers::none().and(Arc::new(offered.clone()))
        }),
    };
    let library = Arc::new(Library::open_in_memory().expect("a catalog in memory"));

    let mut driven = Driven::reaching(cx, library, &folder, reaching);
    let music_folder = music.path().to_path_buf();

    driven.cx.update(|_, cx| {
        gpui::GlobalContext::update_global::<crate::ResonateApp, _>(cx, |global, _| {
            global.music_folder = Some(music_folder);
        });
    });

    typed(&mut driven, "Lantern Tonight");
    driven.until(|root, cx| !root.library.read(cx).found().is_empty());
    (driven, streams, music)
}

fn queued_first(driven: &mut Driven) -> Option<(TrackId, MediaLocation)> {
    driven.read(|root, cx| {
        root.player
            .read(cx)
            .queue()
            .first()
            .map(|item| (item.id, item.location.clone()))
    })
}

#[gpui::test]
fn a_found_song_pressed_plays_from_what_has_arrived_and_its_row_becomes_the_kept_track_as_it_lands(
    cx: &mut TestAppContext,
) {
    let (mut driven, streams, _music) = a_found_song_streamed_by(cx, Then::Arrives);

    driven.click("unheld-title-0");
    driven.until(|root, cx| root.player.read(cx).state().current.is_some());

    let (arriving, from) = queued_first(&mut driven).expect("the song queued as it arrives");
    let read = from.clone();

    driven.until(move |root, cx| root.player.read(cx).media(&read, None).is_some());

    let named = driven.read(|root, cx| {
        root.player
            .read(cx)
            .media(&from, None)
            .and_then(|info| info.tags.title.clone())
    });
    let (underway, awaited) = driven.read(|root, cx| {
        let library = root.library.read(cx);
        (
            library.is_downloading(),
            library.is_awaited(&mbid(LANTERN_TONIGHT)),
        )
    });

    assert_eq!(from.source().as_str(), ARRIVING);
    assert!(!streams.has_ended(), "the download had finished first");
    assert!(underway, "the song played and its download was not shown");
    assert!(
        !awaited,
        "a song heard as it arrives would play again once landed"
    );
    assert_eq!(named.as_deref(), Some("Lantern Tonight"));

    streams.release();
    driven.until(|root, cx| {
        root.player
            .read(cx)
            .queue()
            .first()
            .is_some_and(|item| item.location.as_path().is_some())
    });
    driven.until(|root, cx| !root.library.read(cx).listing().is_empty());

    let (landed, at) = queued_first(&mut driven).expect("the song still queued");
    let (kept, queued) = driven.read(|root, cx| {
        (
            root.library.read(cx).listing().first().cloned(),
            root.player.read(cx).queue().len(),
        )
    });

    assert_eq!(landed, arriving, "the song was queued again as it landed");
    assert_eq!(queued, 1);
    assert_eq!(kept.map(|track| track.location), Some(at));
}

#[gpui::test]
fn a_download_failing_under_a_song_being_heard_takes_it_out_of_the_queue_and_says_so(
    cx: &mut TestAppContext,
) {
    let (mut driven, streams, _music) = a_found_song_streamed_by(cx, Then::Fails);

    driven.click("unheld-title-0");
    driven.until(|root, cx| root.player.read(cx).state().current.is_some());

    let (_, from) = queued_first(&mut driven).expect("the song queued as it arrives");

    assert_eq!(from.source().as_str(), ARRIVING);

    streams.release();
    driven.until(|root, cx| root.player.read(cx).queue().is_empty());
    driven.until_said(|said| said == words::toast::stopped_arriving("Lantern Tonight"));

    assert!(
        driven.read(|root, cx| root.library.read(cx).listing().is_empty()),
        "a song whose download failed was kept"
    );
}

#[gpui::test]
fn a_found_song_pressed_on_one_zone_plays_there_though_another_is_shown_when_it_lands(
    cx: &mut TestAppContext,
) {
    let folder = Folder::new();
    let music = Folder::new();
    let file = folder.tone("delivered.wav", 1);
    let reaching = Reaching {
        reference: Arc::new(MusicBrainz::new()),
        register: Arc::new(move |_: &Supplying<'_>| {
            Providers::none().and(Arc::new(Delivers {
                source: SourceId::new("shop").expect("a source name"),
                file: file.clone(),
                positions: Arc::default(),
            }))
        }),
    };
    let library = Arc::new(Library::open_in_memory().expect("a catalog in memory"));

    let mut driven = Driven::reaching(cx, Arc::clone(&library), &folder, reaching);
    let music_folder = music.path().to_path_buf();

    driven.cx.update(|_, cx| {
        gpui::GlobalContext::update_global::<crate::ResonateApp, _>(cx, |global, _| {
            global.music_folder = Some(music_folder);
        });
    });
    driven
        .root
        .update(&mut driven.cx, |root, cx| root.add_a_zone(cx));
    driven.until(|root, cx| root.zones.read(cx).switcher().shown().len() == 2);

    let second = driven.read(|root, cx| root.zone_shown(cx));

    driven.root.update(&mut driven.cx, |root, cx| {
        root.show_zone(ZoneId::FIRST, cx);
    });
    driven.settle();

    typed(&mut driven, "Lantern Tonight");
    driven.until(|root, cx| !root.library.read(cx).found().is_empty());
    driven.root.update(&mut driven.cx, |root, cx| {
        let found = root
            .library
            .read(cx)
            .found()
            .first()
            .cloned()
            .expect("a song found on MusicBrainz");
        let zone = root.zone_acted_on(cx);

        root.library
            .update(cx, |library, cx| library.fetch_and_play(found, zone, cx));
        root.show_zone(second, cx);
    });
    driven.until(|root, cx| {
        root.zones
            .read(cx)
            .players()
            .any(|player| !player.read(cx).queue().is_empty())
    });

    let queued_on = |driven: &mut Driven, zone: ZoneId| {
        driven.read(|root, cx| {
            root.zones
                .read(cx)
                .player_of(zone)
                .map_or(0, |player| player.read(cx).queue().len())
        })
    };

    assert_eq!(driven.read(|root, cx| root.zone_shown(cx)), second);
    assert_eq!(queued_on(&mut driven, ZoneId::FIRST), 1);
    assert_eq!(
        queued_on(&mut driven, second),
        0,
        "the zone turned to while it downloaded took the play"
    );
}

#[gpui::test]
fn a_title_by_an_artist_is_searched_as_that_title_by_that_artist(cx: &mut TestAppContext) {
    let folder = Folder::new();

    folder.tagged("1.wav", 1, &[(b"IART", "Mira Vale"), (b"INAM", "Hey A.B.")]);
    folder.tagged(
        "2.wav",
        1,
        &[(b"IART", "Somebody Else"), (b"INAM", "Hey A.B.")],
    );

    let library = Arc::new(Library::open_in_memory().expect("a catalog in memory"));

    Driven::scanned(&library, &folder);

    let reaching = Reaching {
        reference: Arc::new(MusicBrainz::new()),
        register: Arc::new(|_: &Supplying<'_>| Providers::none()),
    };
    let mut driven = Driven::reaching(cx, library, &folder, reaching);

    let search = driven.read(|root, _| root.typed.search.clone());

    driven.cx.update(|_, cx| {
        search.update(cx, |search, cx| {
            search.set_text("Hey A B by mira vale".to_owned(), cx);
        });
    });
    driven.until(|root, cx| root.library.read(cx).meant().is_some());

    let artists = |driven: &mut Driven| {
        driven.read(|root, cx| {
            root.library
                .read(cx)
                .listing()
                .iter()
                .map(|track| track.artist.clone().unwrap_or_default())
                .collect::<Vec<_>>()
        })
    };

    assert_eq!(artists(&mut driven), ["Mira Vale"]);

    driven.click("search-as-typed");
    driven.until(|root, cx| root.library.read(cx).meant().is_none());

    assert!(
        artists(&mut driven).is_empty(),
        "the words as typed hold the word by and a misspelt name"
    );
}

#[gpui::test]
fn a_search_begun_on_any_pane_opens_the_top_results(cx: &mut TestAppContext) {
    let folder = Folder::new();

    folder.tagged(
        "one.wav",
        1,
        &[
            (b"IART", "Another Band"),
            (b"INAM", "Lantern"),
            (b"IPRD", "Album"),
        ],
    );

    let library = Arc::new(Library::open_in_memory().expect("a catalog in memory"));

    Driven::scanned(&library, &folder);

    let mut driven = Driven::opened_in(cx, library, &folder);

    let search = driven.read(|root, _| root.typed.search.clone());

    for sidebar in [
        "queue",
        "tab-albums",
        "tab-artists",
        "tab-tracks",
        "tab-settings",
    ] {
        driven.click(sidebar);
        driven.cx.update(|_, cx| {
            search.update(cx, |search, cx| search.set_text("lantern".to_owned(), cx));
        });
        driven.until(|root, cx| root.search_in_front(cx).is_some());

        let (pane, shows) = driven.read(|root, cx| (root.pane, root.search_in_front(cx)));

        assert_eq!(shows, Some(SearchShows::Top), "searching from {sidebar}");
        assert!(
            matches!(pane, Pane::Albums | Pane::Artists | Pane::Tracks),
            "searching from {sidebar} left the pane at {pane:?}"
        );

        driven.cx.update(|_, cx| {
            search.update(cx, |search, cx| search.clear(cx));
        });
        driven.until(|root, cx| root.search_in_front(cx).is_none());
    }
}

#[gpui::test]
fn songs_not_in_the_library_stand_on_the_first_page_however_many_it_holds(cx: &mut TestAppContext) {
    let folder = Folder::new();

    for number in 0..40 {
        let title = format!("Lantern {number}");

        folder.tagged(
            &format!("{number:02}.wav"),
            1,
            &[(b"IART", "Another Band"), (b"INAM", title.as_str())],
        );
    }

    let library = Arc::new(Library::open_in_memory().expect("a catalog in memory"));

    Driven::scanned(&library, &folder);

    let reaching = Reaching {
        reference: Arc::new(MusicBrainz::new()),
        register: Arc::new(|_: &Supplying<'_>| Providers::none()),
    };
    let mut driven = Driven::reaching(cx, library, &folder, reaching);

    let search = driven.read(|root, _| root.typed.search.clone());

    driven.cx.update(|_, cx| {
        search.update(cx, |search, cx| search.set_text("lantern".to_owned(), cx));
    });
    driven.until(|root, cx| {
        let library = root.library.read(cx);
        library.listing().len() == 40 && !library.found().is_empty()
    });

    let found = driven.bounds_of("found-0");
    let seen = driven.cx.update(|window, _| window.viewport_size());

    assert!(
        found.bottom() <= seen.height,
        "the song found elsewhere was drawn below the window, at {found:?}"
    );
    assert_eq!(
        driven.read(|root, cx| root.search_in_front(cx)),
        Some(SearchShows::Top)
    );

    driven.click("search-songs");

    assert_eq!(
        driven.read(|root, cx| (root.pane, root.search_in_front(cx))),
        (Pane::Tracks, Some(SearchShows::Songs))
    );

    let (held, found) = driven.read(|root, cx| {
        let library = root.library.read(cx);
        (library.listing().len(), library.found().len())
    });
    let rows = driven.read(|root, cx| root.library.read(cx).rows());

    assert_eq!(rows.len(), held + 1 + found);
    assert_eq!(rows[held], crate::ListedRow::NotHeld(found));
    assert!(
        rows.iter()
            .skip(held + 1)
            .enumerate()
            .all(|(at, row)| *row == crate::ListedRow::Found(at)),
        "the songs found follow the songs held, under their own heading"
    );
    assert!(driven.read(|root, cx| root.library.read(cx).found_at(held + 1).is_some()));

    driven.click("search-top");
    driven.bounds_of("found-0");

    driven.click("unheld-title-0");
    driven.until(|root, cx| !root.library.read(cx).downloads().is_empty());
}

#[gpui::test]
fn an_album_found_elsewhere_stands_under_the_albums_held_and_in_the_top_results(
    cx: &mut TestAppContext,
) {
    let folder = Folder::new();

    folder.tagged(
        "lantern.wav",
        1,
        &[
            (b"IART", "Another Band"),
            (b"INAM", "Lantern Again"),
            (b"IPRD", "Lantern"),
        ],
    );

    let library = Arc::new(Library::open_in_memory().expect("a catalog in memory"));

    Driven::scanned(&library, &folder);

    let reaching = Reaching {
        reference: Arc::new(MusicBrainz::new()),
        register: Arc::new(|_: &Supplying<'_>| Providers::none()),
    };
    let mut driven = Driven::reaching(cx, library, &folder, reaching);
    let cell: &'static str =
        Box::leak(format!("album-found-{LANTERN_TONIGHT_GROUP}").into_boxed_str());

    let search = driven.read(|root, _| root.typed.search.clone());

    driven.cx.update(|_, cx| {
        search.update(cx, |search, cx| search.set_text("lantern".to_owned(), cx));
    });
    driven.until(|root, cx| !root.library.read(cx).albums_found().is_empty());

    let seen = driven.cx.update(|window, _| window.viewport_size());

    assert!(driven.bounds_of(cell).bottom() <= seen.height);

    driven.click("search-albums");

    assert_eq!(
        driven.read(|root, cx| (root.pane, root.search_in_front(cx))),
        (Pane::Albums, Some(SearchShows::Albums))
    );
    assert!(driven.bounds_of(cell).bottom() <= seen.height);
    assert_eq!(
        driven.read(|root, cx| root.library.read(cx).albums().len()),
        1,
        "the album held is still the grid"
    );
}

#[gpui::test]
fn the_album_a_found_song_is_on_opens_from_its_title_beside_the_song(cx: &mut TestAppContext) {
    let mut driven = a_reach_for_an_album_not_held(cx);

    driven.until(|root, cx| !root.library.read(cx).found().is_empty());
    driven.until_drawn("found-release-0");

    let found = driven.read(|root, cx| root.library.read(cx).found()[0].clone());

    driven.click("found-release-0");
    driven.until(|root, cx| matches!(root.library.read(cx).selection(), Selection::Album(_)));

    let opened = driven.read(|root, cx| {
        let library = root.library.read(cx);
        (
            root.pane,
            library
                .release_tracks()
                .iter()
                .map(|row| row.title.clone())
                .collect::<Vec<_>>(),
            library.fetching_found(&found).is_some(),
        )
    });

    assert_eq!(
        opened,
        (Pane::Tracks, vec!["Lantern Tonight".to_owned()], false),
        "the album title beside a found song did not open {LANTERN_TONIGHT_RELEASE} alone"
    );
}

#[gpui::test]
fn the_albums_not_held_stand_right_under_the_albums_held_rather_than_at_the_foot_of_the_pane(
    cx: &mut TestAppContext,
) {
    let folder = Folder::new();

    folder.tagged(
        "lantern.wav",
        1,
        &[
            (b"IART", "Another Band"),
            (b"INAM", "Lantern Again"),
            (b"IPRD", "Lantern"),
        ],
    );

    let library = Arc::new(Library::open_in_memory().expect("a catalog in memory"));

    Driven::scanned(&library, &folder);

    let reaching = Reaching {
        reference: Arc::new(MusicBrainz::new()),
        register: Arc::new(|_: &Supplying<'_>| Providers::none()),
    };
    let mut driven = Driven::reaching(cx, library, &folder, reaching);
    let found: &'static str =
        Box::leak(format!("album-found-{LANTERN_TONIGHT_GROUP}").into_boxed_str());

    typed(&mut driven, "lantern");
    driven.until(|root, cx| !root.library.read(cx).albums_found().is_empty());
    driven.root.update(&mut driven.cx, |root, cx| {
        root.show_in_the_search(SearchShows::Albums, cx);
    });

    let held = driven.read(|root, cx| root.library.read(cx).albums()[0].id);
    let held: &'static str = Box::leak(format!("album-{}", held.get()).into_boxed_str());
    let row = driven.read(|root, _| root.grid_row());

    let gap = driven.bounds_of(found).top() - driven.bounds_of(held).bottom();

    assert!(
        gap < px(row),
        "the albums not held stood {gap:?} under the albums held"
    );
}

#[gpui::test]
fn the_artists_not_held_stand_right_under_the_artists_held_rather_than_at_the_foot_of_the_pane(
    cx: &mut TestAppContext,
) {
    let folder = Folder::new();

    folder.tagged(
        "marlow.wav",
        1,
        &[(b"IART", "Marlow Quay"), (b"INAM", "Harbour")],
    );

    let library = Arc::new(Library::open_in_memory().expect("a catalog in memory"));

    Driven::scanned(&library, &folder);

    let reaching = Reaching {
        reference: Arc::new(MusicBrainz::new().knowing(vec![marlow_fenn()])),
        register: Arc::new(|_: &Supplying<'_>| Providers::none()),
    };
    let mut driven = Driven::reaching(cx, library, &folder, reaching);
    let found: &'static str = Box::leak(format!("artist-found-{MARLOW_FENN}").into_boxed_str());

    typed(&mut driven, "marlow");
    driven.until(|root, cx| {
        !root.library.read(cx).artists_found().is_empty()
            && !root.library.read(cx).artists().is_empty()
    });
    driven.root.update(&mut driven.cx, |root, cx| {
        root.show_in_the_search(SearchShows::Artists, cx);
    });

    let held = driven.read(|root, cx| root.library.read(cx).artists()[0].id);
    let held: &'static str = Box::leak(format!("artist-{}", held.get()).into_boxed_str());

    let gap = driven.bounds_of(found).top() - driven.bounds_of(held).bottom();

    assert!(
        gap < px(crate::theme::grid_row()),
        "the artists not held stood {gap:?} under the artists held"
    );
}

#[gpui::test]
fn top_results_draws_a_top_result_card_with_a_context_menu_and_opens_the_match(
    cx: &mut TestAppContext,
) {
    let folder = Folder::new();

    folder.tagged(
        "ida.wav",
        1,
        &[
            (b"IART", "Ida Fenn"),
            (b"INAM", "Quiet Water"),
            (b"IPRD", "Harbour"),
        ],
    );

    let library = Arc::new(Library::open_in_memory().expect("a catalog in memory"));

    Driven::scanned(&library, &folder);

    let mut driven = Driven::opened_in(cx, library, &folder);

    typed(&mut driven, "Ida Fenn");
    driven.until(|root, cx| !root.library.read(cx).artists().is_empty());

    assert!(
        driven.cx.debug_bounds("top-result-card").is_some(),
        "top results did not draw the top result spotlight card"
    );

    driven.right_click("top-result-card");

    let labels = driven
        .read(|root, cx| root.menu.read(cx).opened().map(Menu::labels))
        .expect("right-clicking the top result card opened no menu");

    assert!(labels.contains(&words::menu::play().to_owned()));
    assert!(labels.contains(&words::menu::shuffle().to_owned()));
    assert!(labels.contains(&words::menu::add_to_playlist().to_owned()));
    assert!(labels.contains(&words::menu::copy_artist().to_owned()));

    driven.cx.simulate_keystrokes("escape");
    driven.settle();

    driven.click("top-result-card");
    driven.until(|root, cx| matches!(root.library.read(cx).selection(), Selection::Artist(_)));
}

#[gpui::test]
fn searching_artists_toggles_between_grid_and_list_with_unheld_artists_and_menus_in_both(
    cx: &mut TestAppContext,
) {
    let folder = Folder::new();

    folder.tagged(
        "marlow.wav",
        1,
        &[(b"IART", "Marlow Quay"), (b"INAM", "Harbour")],
    );

    let library = Arc::new(Library::open_in_memory().expect("a catalog in memory"));

    Driven::scanned(&library, &folder);

    let reaching = Reaching {
        reference: Arc::new(MusicBrainz::new().knowing(vec![marlow_fenn()])),
        register: Arc::new(|_: &Supplying<'_>| Providers::none()),
    };
    let mut driven = Driven::reaching(cx, library, &folder, reaching);
    let found: &'static str = Box::leak(format!("artist-found-{MARLOW_FENN}").into_boxed_str());

    typed(&mut driven, "marlow");
    driven.until(|root, cx| {
        !root.library.read(cx).artists_found().is_empty()
            && !root.library.read(cx).artists().is_empty()
    });
    driven.root.update(&mut driven.cx, |root, cx| {
        root.show_in_the_search(SearchShows::Artists, cx);
    });
    driven.settle();

    assert!(
        driven.cx.debug_bounds(found).is_some(),
        "found artist missing in Grid mode"
    );

    driven.right_click(found);

    let labels = driven
        .read(|root, cx| root.menu.read(cx).opened().map(Menu::labels))
        .expect("found artist right click opened no menu");

    assert!(labels.contains(&words::menu::open_artist().to_owned()));
    assert!(labels.contains(&words::menu::copy_artist().to_owned()));

    driven.cx.simulate_keystrokes("escape");
    driven.settle();

    driven.root.update(&mut driven.cx, |root, cx| {
        root.draw_the_artists_as(ArtistsDrawn::List, cx);
    });
    driven.settle();

    assert_eq!(
        driven.read(|root, _| root.shows.artists),
        ArtistsDrawn::List
    );
    assert!(
        driven.cx.debug_bounds(found).is_some(),
        "found artist missing after switching Artists search to List mode"
    );
}

#[gpui::test]
fn a_found_album_menu_opens_its_unheld_album_page_with_a_download_album_action(
    cx: &mut TestAppContext,
) {
    let mut driven = a_reach_for_an_album_not_held(cx);
    let found: &'static str =
        Box::leak(format!("album-found-{LANTERN_TONIGHT_GROUP}").into_boxed_str());

    driven.root.update(&mut driven.cx, |root, cx| {
        root.show_in_the_search(SearchShows::Albums, cx);
    });
    driven.settle();

    driven.right_click(found);

    let labels = driven
        .read(|root, cx| root.menu.read(cx).opened().map(Menu::labels))
        .expect("found album right click opened no menu");

    let opening = labels
        .iter()
        .position(|label| label == words::menu::open_album())
        .expect("the menu offers to open the album");
    let downloading = labels
        .iter()
        .position(|label| label == words::menu::download_album())
        .expect("the menu offers to download the album");

    assert!(downloading < opening);
    assert!(labels.contains(&words::menu::copy_album().to_owned()));

    driven.click(Box::leak(format!("menu-entry-{opening}").into_boxed_str()));
    driven.until(|root, cx| matches!(root.library.read(cx).selection(), Selection::Album(_)));
    driven.until(|root, cx| {
        let Selection::Album(id) = root.library.read(cx).selection() else {
            return false;
        };
        root.library
            .read(cx)
            .album_of(id)
            .is_some_and(|album| album.missing > 0)
    });

    assert!(
        driven.cx.debug_bounds("download-album-missing").is_some(),
        "an unheld album page did not render its primary Download album CTA"
    );
}

#[gpui::test]
fn an_artist_page_opens_on_overview_with_most_listened_similar_artists_bio_and_discography_filters(
    cx: &mut TestAppContext,
) {
    let folder = Folder::new();

    for (index, title) in ["First", "Second", "Third", "Fourth", "Fifth", "Sixth"]
        .into_iter()
        .enumerate()
    {
        folder.tagged(
            &format!("ida-{index}.wav"),
            1,
            &[
                (b"IART", "Ida Fenn"),
                (b"INAM", title),
                (b"IPRD", "Harbour"),
            ],
        );
    }

    folder.tagged(
        "omar.wav",
        1,
        &[
            (b"IART", "Omar Pike"),
            (b"INAM", "Estuary"),
            (b"IPRD", "Tides"),
        ],
    );

    let library = Arc::new(Library::open_in_memory().expect("a catalog in memory"));

    Driven::scanned(&library, &folder);

    let artists = library
        .artists(&resonate_library::ArtistQuery::default())
        .expect("artists read");
    let ida = artists
        .iter()
        .find(|artist| artist.name == "Ida Fenn")
        .expect("Ida Fenn scanned")
        .id;
    let omar = artists
        .iter()
        .find(|artist| artist.name == "Omar Pike")
        .expect("Omar Pike scanned")
        .id;

    let third = MediaLocation::local(folder.path().join("ida-2.wav"));

    library
        .track_played(&third, None, Duration::from_secs(120))
        .expect("play recorded");
    library
        .track_played(&third, None, Duration::from_secs(120))
        .expect("play recorded");

    let profile = |id_hex: &str, name: &str, links: Vec<Link>| ArtistProfile {
        mbid: mbid(id_hex),
        name: name.to_owned(),
        sort_name: Some(name.to_owned()),
        kind: Some("Person".to_owned()),
        gender: None,
        country: None,
        area: Some("Bristol".to_owned()),
        began_in: None,
        span: LifeSpan::default(),
        disambiguation: None,
        aliases: Vec::new(),
        genres: vec![Genre {
            name: "ambient".to_owned(),
            weight: 5,
        }],
        links,
    };

    library
        .land_artist(
            ida,
            &profile(
                "11111111-1111-4111-8111-111111111111",
                "Ida Fenn",
                vec![Link::new(
                    "wikipedia",
                    "https://en.wikipedia.org/wiki/Ida_Fenn".to_owned(),
                )],
            ),
        )
        .expect("Ida profile landed");
    library
        .land_artist(
            omar,
            &profile("22222222-2222-4222-8222-222222222222", "Omar Pike", vec![]),
        )
        .expect("Omar profile landed");

    let reaching = Reaching {
        reference: Arc::new(
            MusicBrainz::new().with_biography("Ida Fenn is an ambient composer from Bristol."),
        ),
        register: Arc::new(|_: &Supplying<'_>| Providers::none()),
    };
    let mut driven = Driven::reaching(cx, library, &folder, reaching);

    driven.root.update(&mut driven.cx, |root, cx| {
        root.opened(Selection::Artist(ida), cx);
    });
    driven.until(|root, cx| {
        let around = root.around_the_rows(cx);
        !around.top_tracks.is_empty() && !around.similar.is_empty()
    });
    driven.settle();

    assert_eq!(
        driven.read(|root, _| root.shows.artist),
        ArtistShows::Overview
    );
    assert_eq!(
        driven.read(|root, cx| root.around_the_rows(cx).top_tracks[0].track.title.clone()),
        "Third"
    );

    let first_row = driven.bounds_of("artist-top-track-0");
    let second_row = driven.bounds_of("artist-top-track-1");

    assert!(
        first_row.size.height >= px(crate::theme::top_track_height()),
        "most listened track row was too cramped for two lines: {:?}",
        first_row.size.height
    );
    assert!(
        second_row.top() - first_row.bottom() > px(0.0),
        "most listened track rows had no spacing between hover highlights"
    );

    let heard = driven.bounds_of("artist-top-plays-0");
    let unheard = driven.bounds_of("artist-top-plays-1");

    assert_eq!(heard.left(), unheard.left());
    assert!(heard.size.width >= px(crate::theme::row_plays()));

    assert!(driven.cx.debug_bounds("artist-top-track-4").is_some());
    assert!(driven.cx.debug_bounds("artist-top-track-5").is_none());

    driven.click("artist-top-toggle");
    driven.settle();

    assert!(driven.cx.debug_bounds("artist-top-track-5").is_some());

    driven.until(|root, cx| root.library.read(cx).cached_biography(ida).is_some());
    driven.settle();

    let about_card = driven.bounds_of("artist-about-card");
    let listening_card = driven.bounds_of("artist-listening-card");

    assert_ne!(
        about_card.size.height, listening_card.size.height,
        "about and listening cards stretched to match heights instead of hugging their own content"
    );
    assert!(
        listening_card.size.height < px(280.0),
        "listening card kept excessive empty space at the bottom: {:?}",
        listening_card.size.height
    );

    assert_eq!(
        driven
            .read(|root, cx| root.library.read(cx).cached_biography(ida))
            .as_deref(),
        Some("Ida Fenn is an ambient composer from Bristol.")
    );

    driven.root.update(&mut driven.cx, |root, cx| {
        root.shows.artist = ArtistShows::Records;
        root.shows.discography = DiscographyFilter::Albums;
        cx.notify();
    });
    driven.settle();

    assert_eq!(
        driven.read(|root, _| root.shows.artist),
        ArtistShows::Records
    );
    assert_eq!(
        driven.read(|root, _| root.shows.discography),
        DiscographyFilter::Albums
    );
}

#[gpui::test]
fn an_unheld_artist_opened_from_search_hides_play_and_shuffle_controls(cx: &mut TestAppContext) {
    let folder = Folder::new();
    let library = Arc::new(Library::open_in_memory().expect("a catalog in memory"));
    let reaching = Reaching {
        reference: Arc::new(MusicBrainz::new().knowing(vec![marlow_fenn()])),
        register: Arc::new(|_: &Supplying<'_>| Providers::none()),
    };

    let mut driven = Driven::reaching(cx, library, &folder, reaching);
    let found: &'static str = Box::leak(format!("artist-found-{MARLOW_FENN}").into_boxed_str());

    typed(&mut driven, "Marlow Fenn");
    driven.until(|root, cx| !root.library.read(cx).artists_found().is_empty());

    driven.click(found);
    driven.until(|root, cx| matches!(root.library.read(cx).selection(), Selection::Artist(_)));
    driven.settle();

    assert!(
        driven.cx.debug_bounds("play-listed").is_none(),
        "an unheld artist with zero held tracks should not show Play"
    );
    assert!(
        driven.cx.debug_bounds("shuffle-listed").is_none(),
        "an unheld artist with zero held tracks should not show Shuffle"
    );
}

fn an_artist_of_twelve_records(cx: &mut TestAppContext) -> (Folder, Driven, ArtistId) {
    let folder = Folder::new();

    for index in 0..12 {
        folder.tagged(
            &format!("record-{index}.wav"),
            1,
            &[
                (b"IART", "Ida Fenn"),
                (b"INAM", "Opening"),
                (b"IPRD", &format!("Record {index}")),
            ],
        );
    }

    let library = Arc::new(Library::open_in_memory().expect("a catalog in memory"));

    Driven::scanned(&library, &folder);

    let ida = library
        .artists(&resonate_library::ArtistQuery::default())
        .expect("artists read")
        .iter()
        .find(|artist| artist.name == "Ida Fenn")
        .expect("Ida Fenn scanned")
        .id;
    let mut driven = Driven::open(cx, library);

    driven.cx.simulate_resize(size(px(900.0), px(1060.0)));
    driven.root.update(&mut driven.cx, |root, cx| {
        root.opened(Selection::Artist(ida), cx);
    });
    driven.until(|root, cx| root.around_the_rows(cx).records.len() == 12);
    driven.settle();

    (folder, driven, ida)
}

fn on_the_second_record(driven: &mut Driven) -> Point<Pixels> {
    let strip = driven.bounds_of("artist-overview-discography");
    let cover = px(theme::shelf_cover());

    strip.origin + point(cover * 2.0, cover / 2.0)
}

fn the_strip_stands_at(driven: &mut Driven) -> Point<Pixels> {
    driven.read(|root, cx| {
        root.browsing
            .read(cx)
            .shelf("artist-overview-discography")
            .offset()
    })
}

#[gpui::test]
fn a_wheel_turned_over_the_discography_scrolls_the_artist_page_and_leaves_the_strip(
    cx: &mut TestAppContext,
) {
    let (_folder, mut driven, _) = an_artist_of_twelve_records(cx);

    driven.scroll("artist-overview-discography", 120.0);

    let strip = the_strip_stands_at(&mut driven);
    let page = driven.read(|root, cx| root.scrolls(cx).artist_overview.offset());

    assert_eq!(
        strip.x,
        px(0.0),
        "a wheel turned over the discography moved the strip sideways"
    );
    assert!(
        page.y < px(0.0),
        "a wheel turned over the discography left the artist page where it stood: {:?}",
        page.y
    );
}

#[gpui::test]
fn the_discography_pulled_sideways_by_the_hand_moves_and_opens_nothing(cx: &mut TestAppContext) {
    let (_folder, mut driven, ida) = an_artist_of_twelve_records(cx);
    let held = on_the_second_record(&mut driven);

    driven.drag(held, held - point(px(160.0), px(4.0)));

    assert_eq!(the_strip_stands_at(&mut driven).x, px(-160.0));
    assert_eq!(
        driven.read(|root, cx| root.library.read(cx).selection()),
        Selection::Artist(ida)
    );

    driven.drag(held, held + point(px(600.0), px(0.0)));

    assert_eq!(the_strip_stands_at(&mut driven).x, px(0.0));
}

#[gpui::test]
fn a_record_of_the_discography_is_lifted_upright_and_opened_by_a_press(cx: &mut TestAppContext) {
    let (_folder, mut driven, _) = an_artist_of_twelve_records(cx);
    let held = on_the_second_record(&mut driven);

    driven
        .cx
        .simulate_mouse_down(held, MouseButton::Left, Modifiers::none());

    for up in [4.0, 12.0, 24.0] {
        driven.cx.simulate_mouse_move(
            held - point(px(0.0), px(up)),
            Some(MouseButton::Left),
            Modifiers::none(),
        );
        driven.settle();
    }

    assert!(driven.cx.update(|_, cx| cx.has_active_drag()));
    assert_eq!(the_strip_stands_at(&mut driven).x, px(0.0));

    driven.cx.simulate_mouse_up(
        held - point(px(0.0), px(24.0)),
        MouseButton::Left,
        Modifiers::none(),
    );
    driven.settle();
    driven.click_at(held);

    driven.until(|root, cx| matches!(root.library.read(cx).selection(), Selection::Album(_)));
}
