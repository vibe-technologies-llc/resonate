use std::sync::{Arc, atomic::Ordering};

use gpui::{Modifiers, TestAppContext};
use resonate_library::{ArtistFound, ArtistQuery, Library};
use resonate_providers::Providers;

use super::fixtures::{MARLOW_FENN, MusicBrainz, another_band_by_name, marlow_fenn, mbid};
use crate::{
    Beyond, Supplying,
    driven::{Driven, Folder, Reaching},
    models::Selection,
    views::{
        reorder::{Listed, Shift},
        search::{TopEntry, TopRun},
    },
};

pub(super) fn searching(musicbrainz: &MusicBrainz, cx: &mut TestAppContext) -> Driven {
    let folder = Folder::new();
    let reaching = Reaching {
        reference: Arc::new(musicbrainz.sharing()),
        register: Arc::new(|_: &Supplying<'_>| Providers::none()),
    };
    let library = Arc::new(Library::open_in_memory().expect("a catalog in memory"));

    Driven::reaching(cx, library, &folder, reaching)
}

pub(super) fn typed(driven: &mut Driven, query: &str) {
    let model = driven.read(|root, _| root.library.clone());

    driven.cx.update(|_, cx| {
        model.update(cx, |library, cx| library.set_query(query.to_owned(), cx));
    });
}

pub(super) fn answered(driven: &mut Driven) {
    driven.until(|root, cx| !root.library.read(cx).is_asking_elsewhere());
}

#[gpui::test]
fn words_searched_again_are_answered_from_memory_rather_than_asked_twice(cx: &mut TestAppContext) {
    let musicbrainz = MusicBrainz::new();
    let mut driven = searching(&musicbrainz, cx);

    typed(&mut driven, "Lantern Tonight");
    answered(&mut driven);
    typed(&mut driven, "another band lantern");
    answered(&mut driven);
    typed(&mut driven, "lantern   TONIGHT");

    let at_once = driven.read(|root, cx| root.library.read(cx).found().len());

    answered(&mut driven);

    assert_eq!(at_once, 1, "an answer held in memory waited to be drawn");
    assert_eq!(
        driven.read(|root, cx| root.library.read(cx).found().len()),
        1
    );
    assert_eq!(
        musicbrainz.searched.lock().clone(),
        ["lantern tonight", "another band lantern"]
    );
}

#[gpui::test]
fn songs_found_for_fewer_words_stay_listed_while_more_are_asked_for(cx: &mut TestAppContext) {
    let musicbrainz = MusicBrainz::new();
    let mut driven = searching(&musicbrainz, cx);

    typed(&mut driven, "lantern");
    answered(&mut driven);
    typed(&mut driven, "lantern ton");

    let narrowed = driven.read(|root, cx| {
        let library = root.library.read(cx);
        (library.found().len(), library.is_asking_elsewhere())
    });

    typed(&mut driven, "tideline");

    let unrelated = driven.read(|root, cx| root.library.read(cx).found().len());

    assert_eq!(narrowed, (1, true));
    assert_eq!(unrelated, 0);
}

#[gpui::test]
fn a_search_musicbrainz_refused_says_so_and_is_asked_again_on_a_press(cx: &mut TestAppContext) {
    let musicbrainz = MusicBrainz::new();

    musicbrainz.refusing.store(true, Ordering::Relaxed);

    let mut driven = searching(&musicbrainz, cx);

    typed(&mut driven, "lantern tonight");
    driven.until(|root, cx| root.library.read(cx).elsewhere() == Some(Beyond::Unreached(0)));
    musicbrainz.refusing.store(false, Ordering::Relaxed);
    driven.click("ask-elsewhere-again");
    driven.until(|root, cx| !root.library.read(cx).found().is_empty());

    assert_eq!(
        musicbrainz.searched.lock().clone(),
        ["lantern tonight", "lantern tonight"]
    );
}

fn asked_now(driven: &mut Driven) {
    let model = driven.read(|root, _| root.library.clone());

    driven.cx.update(|_, cx| {
        model.update(cx, |library, cx| library.ask_elsewhere_now(cx));
    });
}

#[gpui::test]
fn songs_found_stand_where_musicbrainz_refused_the_albums_which_are_asked_for_again(
    cx: &mut TestAppContext,
) {
    let musicbrainz = MusicBrainz::new();

    musicbrainz.refusing_albums.store(true, Ordering::Relaxed);

    let mut driven = searching(&musicbrainz, cx);

    typed(&mut driven, "lantern tonight");
    answered(&mut driven);

    let refused = driven.read(|root, cx| {
        let library = root.library.read(cx);
        (
            library.found().len(),
            library.albums_found().len(),
            library.elsewhere(),
        )
    });

    musicbrainz.refusing_albums.store(false, Ordering::Relaxed);
    typed(&mut driven, "another band");
    answered(&mut driven);
    typed(&mut driven, "lantern tonight");
    answered(&mut driven);

    assert_eq!(refused, (1, 0, Some(Beyond::Unreached(1))));
    assert_eq!(
        driven.read(|root, cx| root.library.read(cx).albums_found().len()),
        1
    );
    assert_eq!(
        musicbrainz.albums_searched.lock().clone(),
        ["lantern tonight", "another band", "lantern tonight"]
    );
}

#[gpui::test]
fn a_search_typed_past_does_not_ask_musicbrainz_for_its_albums_or_artists(cx: &mut TestAppContext) {
    let musicbrainz = MusicBrainz::new();
    let mut driven = searching(&musicbrainz, cx);

    typed(&mut driven, "lantern tonight");
    asked_now(&mut driven);
    typed(&mut driven, "another band lantern");
    asked_now(&mut driven);
    answered(&mut driven);

    assert_eq!(
        musicbrainz.searched.lock().clone(),
        ["lantern tonight", "another band lantern"]
    );
    assert_eq!(
        musicbrainz.albums_searched.lock().clone(),
        ["another band lantern"]
    );
    assert_eq!(
        musicbrainz.artists_searched.lock().clone(),
        ["another band lantern"]
    );
}

#[gpui::test]
fn albums_found_stay_listed_while_the_words_are_edited(cx: &mut TestAppContext) {
    let musicbrainz = MusicBrainz::new();
    let mut driven = searching(&musicbrainz, cx);

    typed(&mut driven, "lantern tonight");
    answered(&mut driven);
    typed(&mut driven, "lantern tonigh");

    let while_asked = driven.read(|root, cx| {
        let library = root.library.read(cx);
        (library.albums_found().len(), library.is_asking_elsewhere())
    });

    assert_eq!(while_asked, (1, true));
}

#[gpui::test]
fn every_found_song_below_the_held_ones_can_be_reached_from_the_keyboard(cx: &mut TestAppContext) {
    let musicbrainz = MusicBrainz::new();
    let folder = Folder::new();

    folder.tone("Lantern Tonight.wav", 1);

    let library = Arc::new(Library::open_in_memory().expect("a catalog in memory"));

    Driven::scanned(&library, &folder);

    let reaching = Reaching {
        reference: Arc::new(musicbrainz.sharing()),
        register: Arc::new(|_: &Supplying<'_>| Providers::none()),
    };
    let mut driven = Driven::reaching(cx, library, &folder, reaching);

    typed(&mut driven, "lantern tonight");
    answered(&mut driven);
    driven.until(|root, cx| {
        let library = root.library.read(cx);
        !library.listing().is_empty() && !library.found().is_empty()
    });

    let found =
        driven.read(|root, cx| TopRun::of(root.library.read(cx)).row_of(TopEntry::Found(0)));

    driven.focus(|root| &root.typed.search);

    for _ in 0..=found {
        driven.cx.simulate_keystrokes("down");
    }

    driven.settle();

    assert!(driven.read(|root, cx| root.reaches(Shift::Listing(Listed::Top), found, cx)));

    driven.cx.simulate_keystrokes("enter");
    driven.until(|root, cx| !root.library.read(cx).downloads().is_empty());
}

#[gpui::test]
fn enter_in_the_songs_tab_skips_the_heading_to_activate_a_song_found_online(
    cx: &mut TestAppContext,
) {
    let musicbrainz = MusicBrainz::new();
    let mut driven = searching(&musicbrainz, cx);

    driven.focus(|root| &root.typed.search);
    driven.cx.simulate_input("lantern tonight");
    answered(&mut driven);
    driven.click("search-songs");
    driven.focus(|root| &root.typed.search);
    driven.cx.simulate_keystrokes("enter");
    driven.until(|root, cx| !root.library.read(cx).downloads().is_empty());
}

#[gpui::test]
fn the_artists_songs_and_albums_on_the_top_results_are_one_run_the_keys_walk_and_press(
    cx: &mut TestAppContext,
) {
    let folder = Folder::new();

    folder.tagged(
        "slow water.wav",
        1,
        &[
            (b"INAM", "Slow Water"),
            (b"IART", "Slow Water"),
            (b"IPRD", "Slow Water"),
        ],
    );

    let library = Arc::new(Library::open_in_memory().expect("a catalog in memory"));

    Driven::scanned(&library, &folder);

    let mut driven = Driven::opened_in(cx, library, &folder);

    driven.click("tab-tracks");

    driven.focus(|root| &root.typed.search);
    driven.cx.simulate_input("slow water");
    driven.until(|root, cx| {
        let library = root.library.read(cx);
        !library.listing().is_empty()
            && !library.albums().is_empty()
            && !library.artists().is_empty()
    });

    let run = driven.read(|root, cx| TopRun::of(root.library.read(cx)));
    let top = Shift::Listing(Listed::Top);

    assert_eq!(run.len(), 3);

    driven.cx.simulate_keystrokes("down");
    driven.settle();

    assert!(
        driven.read(|root, cx| root.reaches(top, 0, cx)),
        "the song is not reached first"
    );

    driven.cx.simulate_keystrokes("down down");
    driven.settle();

    assert!(
        driven.read(|root, cx| root.reaches(top, 2, cx)),
        "the album is not reached last"
    );

    driven.cx.simulate_keystrokes("enter");
    driven.settle();

    assert!(matches!(
        driven.read(|root, cx| root.library.read(cx).selection()),
        Selection::Album(_)
    ));
}

#[gpui::test]
fn enter_straight_after_the_last_letter_plays_the_first_result_for_the_new_query(
    cx: &mut TestAppContext,
) {
    let folder = Folder::new();

    folder.tagged(
        "alpha.wav",
        1,
        &[(b"INAM", "Alpha"), (b"IART", "Example Band")],
    );
    folder.tagged(
        "zebra.wav",
        1,
        &[(b"INAM", "Zebra One"), (b"IART", "Example Band")],
    );
    folder.tagged(
        "zebra-two.wav",
        1,
        &[(b"INAM", "Zebra Two"), (b"IART", "Example Band")],
    );

    let library = Arc::new(Library::open_in_memory().expect("a catalog in memory"));

    Driven::scanned(&library, &folder);

    let mut driven = Driven::opened_in(cx, library, &folder);

    driven.click("tab-tracks");

    driven.focus(|root| &root.typed.search);
    driven.cx.simulate_input("zebra");

    assert!(
        driven.read(|root, cx| root.library.read(cx).is_reading_the_search()),
        "the read had settled before enter was pressed"
    );

    driven.cx.simulate_keystrokes("enter");
    driven.until(|root, cx| {
        let listing = root.library.read(cx).listing();
        let player = root.player.read(cx);
        let queue = player.queue();

        listing.len() == 2
            && listing.get(0).is_some_and(|first| {
                player
                    .state()
                    .queue_position
                    .and_then(|at| queue.get(at))
                    .is_some_and(|item| item.id == first.id)
            })
    });
}

#[gpui::test]
fn enter_in_the_search_box_plays_the_row_highlighted_with_the_pointer(cx: &mut TestAppContext) {
    let folder = Folder::new();

    folder.tagged("one.wav", 1, &[(b"INAM", "Zebra One")]);
    folder.tagged("two.wav", 1, &[(b"INAM", "Zebra Two")]);

    let library = Arc::new(Library::open_in_memory().expect("a catalog in memory"));

    Driven::scanned(&library, &folder);

    let mut driven = Driven::opened_in(cx, library, &folder);

    driven.focus(|root| &root.typed.search);
    driven.cx.simulate_input("zebra");
    driven.until(|root, cx| root.library.read(cx).listing().len() == 2);

    let second = driven.read(|root, cx| {
        root.library
            .read(cx)
            .listing()
            .get(1)
            .expect("the second search result")
            .id
    });
    let selector = Box::leak(format!("track-{}", second.get()).into_boxed_str());

    driven.click_with(
        selector,
        Modifiers {
            shift: true,
            ..Modifiers::none()
        },
    );

    assert!(driven.read(|root, cx| root.reaches(Shift::Listing(Listed::Top), 1, cx)));
    assert!(driven.queue().is_empty());

    driven.focus(|root| &root.typed.search);
    driven.cx.simulate_keystrokes("enter");
    driven.until(|root, cx| {
        let player = root.player.read(cx);
        let queue = player.queue();

        player
            .state()
            .queue_position
            .and_then(|at| queue.get(at))
            .is_some_and(|item| item.id == second)
    });
}

#[gpui::test]
fn enter_with_no_search_results_leaves_the_search_page_and_queue_as_they_are(
    cx: &mut TestAppContext,
) {
    let folder = Folder::new();

    folder.tagged("zebra.wav", 1, &[(b"INAM", "Zebra")]);

    let library = Arc::new(Library::open_in_memory().expect("a catalog in memory"));

    Driven::scanned(&library, &folder);

    let mut driven = Driven::opened_in(cx, library, &folder);

    driven.focus(|root| &root.typed.search);
    driven.cx.simulate_input("no such song");
    driven.cx.simulate_keystrokes("enter");
    driven.until(|root, cx| !root.library.read(cx).is_reading_the_search());

    let root = driven.root.clone();

    assert!(
        driven
            .cx
            .update(|window, cx| root.read(cx).focus.is_focused(window))
    );
    assert!(driven.queue().is_empty());
    assert!(driven.read(|root, cx| {
        let library = root.library.read(cx);

        library.narrowing() == Some("no such song")
            && library.selection() == Selection::Everything
            && root.reached(cx).is_none()
    }));
}

#[gpui::test]
fn a_search_inside_an_artist_asks_musicbrainz_nothing(cx: &mut TestAppContext) {
    let folder = Folder::new();

    folder.tagged(
        "harbour.wav",
        1,
        &[(b"INAM", "Harbour"), (b"IART", "Example Band")],
    );

    let musicbrainz = MusicBrainz::new();
    let reaching = Reaching {
        reference: Arc::new(musicbrainz.sharing()),
        register: Arc::new(|_: &Supplying<'_>| Providers::none()),
    };
    let library = Arc::new(Library::open_in_memory().expect("a catalog in memory"));

    Driven::scanned(&library, &folder);

    let artist = library
        .artists(&ArtistQuery::default())
        .expect("the artists held")
        .first()
        .expect("the artist scanned")
        .id;
    let mut driven = Driven::reaching(cx, library, &folder, reaching);

    let model = driven.read(|root, _| root.library.clone());

    driven.cx.update(|_, cx| {
        model.update(cx, |library, cx| {
            library.select(Selection::Artist(artist), cx)
        });
    });
    typed(&mut driven, "lantern tonight");
    asked_now(&mut driven);
    driven.settle();

    assert!(driven.read(|root, cx| root.library.read(cx).selection() == Selection::Artist(artist)));
    assert!(musicbrainz.searched.lock().is_empty());
    assert!(musicbrainz.artists_searched.lock().is_empty());
}

fn typed_in_the_box(driven: &mut Driven, query: &str) {
    let search = driven.read(|root, _| root.typed.search.clone());

    driven.cx.update(|_, cx| {
        search.update(cx, |search, cx| search.set_text(query.to_owned(), cx));
    });
}

fn artists_found(driven: &mut Driven) -> Vec<ArtistFound> {
    driven.read(|root, cx| root.library.read(cx).artists_found().to_vec())
}

#[gpui::test]
fn enter_in_the_artists_tab_opens_the_first_artist_found_online(cx: &mut TestAppContext) {
    let musicbrainz = MusicBrainz::new().knowing(vec![marlow_fenn()]);
    let mut driven = searching(&musicbrainz, cx);

    driven.focus(|root| &root.typed.search);
    driven.cx.simulate_input("marlow fenn");
    answered(&mut driven);
    driven.click("search-artists");
    driven.focus(|root| &root.typed.search);
    driven.cx.simulate_keystrokes("enter");
    driven.until(|root, cx| {
        matches!(root.library.read(cx).selection(), Selection::Artist(_))
            && !root.library.read(cx).albums_not_held().is_empty()
    });
}

#[gpui::test]
fn an_artist_no_song_credits_is_found_by_name_at_the_top_and_opens_on_their_releases_not_held(
    cx: &mut TestAppContext,
) {
    let musicbrainz = MusicBrainz::new().knowing(vec![marlow_fenn()]);
    let mut driven = searching(&musicbrainz, cx);
    let cell: &'static str = Box::leak(format!("artist-found-{MARLOW_FENN}").into_boxed_str());

    typed_in_the_box(&mut driven, "marlow fenn");
    answered(&mut driven);

    let top = driven.read(|root, cx| TopRun::of(root.library.read(cx)));

    assert_eq!(
        artists_found(&mut driven),
        [ArtistFound {
            mbid: mbid(MARLOW_FENN),
            name: "Marlow Fenn".to_owned(),
        }]
    );
    assert_eq!(
        top.at(top.row_of(TopEntry::ArtistFound(0))),
        Some(TopEntry::ArtistFound(0))
    );
    assert_eq!(musicbrainz.artists_searched.lock().clone(), ["marlow fenn"]);

    driven.click(cell);
    driven.until(|root, cx| {
        matches!(root.library.read(cx).selection(), Selection::Artist(_))
            && !root.library.read(cx).albums_not_held().is_empty()
    });

    let not_held = driven.read(|root, cx| {
        root.library
            .read(cx)
            .albums_not_held()
            .iter()
            .map(|album| album.release.title.clone())
            .collect::<Vec<_>>()
    });

    assert_eq!(not_held, ["Quiet Pier"]);
}

#[gpui::test]
fn an_artist_found_by_name_and_credited_on_the_songs_found_is_listed_once(cx: &mut TestAppContext) {
    let musicbrainz = MusicBrainz::new().knowing(vec![another_band_by_name()]);
    let mut driven = searching(&musicbrainz, cx);

    typed(&mut driven, "another band");
    answered(&mut driven);

    assert_eq!(
        artists_found(&mut driven)
            .iter()
            .map(|found| found.name.as_str())
            .collect::<Vec<_>>(),
        ["Another Band"]
    );
}

#[gpui::test]
fn artists_musicbrainz_refused_say_so_beside_what_was_found_and_are_asked_for_again(
    cx: &mut TestAppContext,
) {
    let musicbrainz = MusicBrainz::new().knowing(vec![marlow_fenn()]);

    musicbrainz.refusing_artists.store(true, Ordering::Relaxed);

    let mut driven = searching(&musicbrainz, cx);

    typed_in_the_box(&mut driven, "marlow fenn");
    driven.until(|root, cx| {
        matches!(
            root.library.read(cx).elsewhere(),
            Some(Beyond::Unreached(_))
        )
    });

    let refused = artists_found(&mut driven);

    musicbrainz.refusing_artists.store(false, Ordering::Relaxed);
    driven.click("ask-elsewhere-again");
    answered(&mut driven);

    assert!(refused.is_empty());
    assert_eq!(artists_found(&mut driven).len(), 1);
    assert_eq!(
        musicbrainz.artists_searched.lock().clone(),
        ["marlow fenn", "marlow fenn"]
    );
}
