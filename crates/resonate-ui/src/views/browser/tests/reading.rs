use std::sync::Arc;

use gpui::{Bounds, Pixels, Point, TestAppContext, point};
use resonate_core::{ArtistsDrawn, TrackId};
use resonate_library::{Favoured, Library, Track, TrackQuery};
use resonate_words::Language;

use super::asked_to_delete;
use crate::{
    driven::{Driven, Folder},
    views::slider::Handle,
};

const A_QUARTER_ALONG: f32 = 0.25;

const ROUNDED_AWAY: f32 = 0.02;

fn spoken_in(driven: &mut Driven, language: Language) {
    resonate_words::speak(language);
    driven.cx.update(|window, _| window.refresh());
    driven.settle();
}

fn a_quarter_from_the_left(painted: Bounds<Pixels>) -> Point<Pixels> {
    point(
        painted.left() + painted.size.width * A_QUARTER_ALONG,
        painted.center().y,
    )
}

fn only_track(library: &Library) -> Track {
    library
        .tracks(&TrackQuery::default())
        .expect("the tracks read")
        .into_iter()
        .next()
        .expect("the song was scanned")
}

struct Bar {
    playing: Bounds<Pixels>,
    volume: Bounds<Pixels>,
    previous: Bounds<Pixels>,
    next: Bounds<Pixels>,
}

impl Bar {
    fn read(driven: &mut Driven) -> Self {
        Self {
            playing: driven.bounds_of("now-playing"),
            volume: driven.bounds_of("volume"),
            previous: driven.bounds_of("previous"),
            next: driven.bounds_of("next"),
        }
    }
}

#[gpui::test]
fn the_playback_bar_runs_from_the_right_in_hebrew_while_its_media_keys_and_seek_rail_do_not(
    cx: &mut TestAppContext,
) {
    let folder = Folder::new();
    let file = folder.tone("song.wav", 10);
    let mut driven = Driven::opened_in(
        cx,
        Arc::new(Library::open_in_memory().expect("a catalog")),
        &folder,
    );

    driven.play(&[file]);
    spoken_in(&mut driven, Language::English);

    let english = Bar::read(&mut driven);

    spoken_in(&mut driven, Language::Hebrew);

    let hebrew = Bar::read(&mut driven);
    let seek = driven.read(|root, cx| root.rails.read(cx).rail(Handle::Seek).painted_as().get());

    driven.hover(a_quarter_from_the_left(seek));

    let pointed = driven.read(|root, cx| root.rails.read(cx).seek_pointed());
    let volume =
        driven.read(|root, cx| root.rails.read(cx).rail(Handle::Volume).painted_as().get());

    driven.click_at(a_quarter_from_the_left(volume));
    driven.until(|root, cx| {
        (root.player.read(cx).state().volume.get() - (1.0 - A_QUARTER_ALONG)).abs() < ROUNDED_AWAY
    });

    assert!(english.playing.right() <= english.volume.left());
    assert!(english.previous.right() <= english.next.left());
    assert!(hebrew.volume.right() <= hebrew.playing.left());
    assert!(hebrew.previous.right() <= hebrew.next.left());
    assert!(pointed.is_some_and(|share| (share - A_QUARTER_ALONG).abs() < ROUNDED_AWAY));
}

#[gpui::test]
fn a_song_row_runs_from_the_right_in_hebrew_its_length_at_the_left_end(cx: &mut TestAppContext) {
    let folder = Folder::new();

    folder.tone("song.wav", 3);

    let library = Arc::new(Library::open_in_memory().expect("a catalog"));

    Driven::scanned(&library, &folder);
    library
        .favour(Favoured::Track(TrackId::new(1).expect("an id")), true)
        .expect("a favourite kept");

    let mut driven = Driven::opened_in(cx, library, &folder);

    spoken_in(&mut driven, Language::English);

    let english = (
        driven.bounds_of("track-1"),
        driven.bounds_of("track-favourite-0"),
        driven.bounds_of("track-length-0"),
    );

    spoken_in(&mut driven, Language::Hebrew);

    let hebrew = (
        driven.bounds_of("track-1"),
        driven.bounds_of("track-favourite-0"),
        driven.bounds_of("track-length-0"),
    );

    assert!(english.2.left() > english.0.center().x);
    assert!(english.1.right() < english.2.left());
    assert!(
        (f32::from(english.0.right() - english.2.right()) - crate::views::listing::ROW_INSET).abs()
            <= 1.0
    );
    assert!(hebrew.2.right() < hebrew.0.center().x);
    assert!(hebrew.1.left() > hebrew.2.right());
    assert!(
        (f32::from(hebrew.2.left() - hebrew.0.left()) - crate::views::listing::ROW_INSET).abs()
            <= 1.0
    );
}

#[gpui::test]
fn a_sheet_lays_its_buttons_from_the_right_in_hebrew_the_first_on_the_right(
    cx: &mut TestAppContext,
) {
    let folder = Folder::new();

    folder.tone("doomed.wav", 1);

    let library = Arc::new(Library::open_in_memory().expect("a catalog"));

    Driven::scanned(&library, &folder);

    let mut driven = Driven::opened_in(cx, Arc::clone(&library), &folder);
    let track = only_track(&library);

    spoken_in(&mut driven, Language::English);
    asked_to_delete(&mut driven, &track);

    let english = (
        driven.bounds_of("keep-the-track"),
        driven.bounds_of("delete-the-track"),
    );

    spoken_in(&mut driven, Language::Hebrew);

    let hebrew = (
        driven.bounds_of("keep-the-track"),
        driven.bounds_of("delete-the-track"),
    );

    assert!(english.0.right() <= english.1.left());
    assert!(hebrew.1.right() <= hebrew.0.left());
    assert!(hebrew.1.left() < english.0.left());
}

#[cfg(not(target_os = "macos"))]
mod drawn_text {
    use gpui::TextAlign;

    use super::*;
    use crate::{
        views::{
            kit::drawn::{self, DrawnLine},
            root::Deleting,
        },
        words,
    };

    #[gpui::test]
    fn a_hebrew_sheet_breaks_its_body_within_the_sheet_each_line_from_the_right(
        cx: &mut TestAppContext,
    ) {
        let folder = Folder::new();

        folder.tone("doomed.wav", 1);

        let library = Arc::new(Library::open_in_memory().expect("a catalog"));

        Driven::scanned(&library, &folder);

        let mut shaped = drawn::shaped_as_on_screen(cx);

        resonate_words::speak(Language::Hebrew);

        let mut driven = Driven::opened_in(&mut shaped, Arc::clone(&library), &folder);

        let root = driven.root.clone();
        let deleting = Deleting::of(&only_track(&library)).on_every_device();

        driven.cx.update(|_, cx| {
            root.update(cx, |root, cx| root.ask_to_delete(deleting, cx));
        });
        driven.settle();

        let told = words::root::told_when_sync_next_runs();
        let sheet = driven.bounds_of("delete-sheet");
        let drawn = drawn::last(told);

        resonate_words::speak(Language::English);

        let drawn = drawn.expect("the sheet's body was drawn");

        assert!(drawn.lines.len() > 1, "{:?}", drawn.words());
        assert!(sheet.contains(&drawn.within.origin));
        assert!(drawn.within.right() <= sheet.right());
        assert!(drawn.stays_within_its_box(), "{:?}", drawn.words());
        assert!(drawn.stands_as(TextAlign::Right), "{:?}", drawn.words());
        assert!(drawn.goes_down_a_line_at_a_time());
        assert!(drawn.lines.iter().all(DrawnLine::reads_from_the_right));
        assert!(drawn.says(told), "{:?}", drawn.words());
    }
}

#[gpui::test]
fn an_artists_counts_end_its_row_with_no_gap_after_them(cx: &mut TestAppContext) {
    let folder = Folder::new();

    folder.tagged("song.wav", 1, &[(b"IART", "Example Band")]);

    let library = Arc::new(Library::open_in_memory().expect("a catalog"));

    Driven::scanned(&library, &folder);

    let mut driven = Driven::opened_in(cx, library, &folder);

    let root = driven.root.clone();

    driven.click("tab-artists");
    driven.until(|root, cx| root.library.read(cx).artists_listed() == 1);
    driven.cx.update(|_, cx| {
        root.update(cx, |root, cx| {
            root.draw_the_artists_as(ArtistsDrawn::List, cx);
        });
    });

    let row = driven.bounds_of("artist-1");
    let counts = driven.bounds_of("artist-counts-0");

    let gap = f32::from(row.right() - counts.right());

    assert!((gap - crate::views::listing::ROW_INSET).abs() <= 1.0);
}
