use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};

use gpui::{ClipboardItem, ClipboardKind, TestAppContext};
use parking_lot::Mutex;
use resonate_core::SourceId;
use resonate_library::{EnrichOptions, Fingerprinters, Library, MissingTrack};
use resonate_providers::Providers;

use super::fixtures::{
    Asked, LANTERN_TONIGHT, LANTERN_TONIGHT_GROUP, MusicBrainz, NCS_PLAYLIST, Shop,
    lantern_tonight, mbid,
};
use crate::{
    Supplying,
    downloads::Fetching,
    driven::{Driven, Folder, Reaching},
    models::Selection,
    views::menu::Menu,
};

#[gpui::test]
fn a_missing_song_pressed_on_an_album_is_listed_among_the_downloads(cx: &mut TestAppContext) {
    let folder = Folder::new();

    folder.tagged(
        "other.wav",
        1,
        &[
            (b"IART", "Another Band & Third Band"),
            (b"INAM", "Another Song"),
            (b"IPRD", "Lantern Tonight"),
        ],
    );

    let asked = Arc::new(Mutex::new(Vec::new()));
    let told = Arc::clone(&asked);
    let reaching = Reaching {
        reference: Arc::new(MusicBrainz::new()),
        register: Arc::new(move |_: &Supplying<'_>| {
            Providers::none().and(Arc::new(Shop {
                source: SourceId::new("shop").expect("a source name"),
                asked: Arc::clone(&told),
            }))
        }),
    };
    let library = Arc::new(Library::open_in_memory().expect("a catalog in memory"));

    Driven::scanned(&library, &folder);
    library
        .enrich(
            Arc::new(MusicBrainz::new()),
            Arc::new(Fingerprinters::none()),
            EnrichOptions::default(),
        )
        .expect("the enrichment starts")
        .join()
        .expect("the enrichment finishes");

    let mut driven = Driven::reaching(cx, Arc::clone(&library), &folder, reaching);

    let missing = library
        .missing_tracks(None, None)
        .expect("the missing tracks read")
        .remove(0);
    let model = driven.read(|root, _| root.library.clone());

    driven.cx.update(|_, cx| {
        model.update(cx, |library, cx| {
            library.select(Selection::Album(missing.album), cx);
        });
    });
    driven.until(|root, cx| !root.library.read(cx).release_tracks().is_empty());

    driven.cx.update(|_, cx| {
        model.update(cx, |library, cx| library.want(missing.release_track, cx));
    });
    driven.until(|root, cx| !root.library.read(cx).downloads().is_empty());
    driven.until(|_, _| !asked.lock().is_empty());

    let listed = driven.read(|root, cx| {
        root.library
            .read(cx)
            .downloads()
            .iter()
            .map(|download| (download.found.title.clone(), download.found.artist.clone()))
            .collect::<Vec<_>>()
    });

    assert_eq!(
        listed,
        [(
            "Lantern Tonight".to_owned(),
            "Another Band & Third Band".to_owned()
        )]
    );
    assert_eq!(asked.lock()[0].recording, Some(mbid(LANTERN_TONIGHT)));
}

fn an_album_short_of_a_song(
    cx: &mut TestAppContext,
    asked: &Arc<Mutex<Vec<Asked>>>,
    folder: &Folder,
) -> (Driven, Arc<Library>, MissingTrack, &'static str) {
    folder.tagged(
        "other.wav",
        1,
        &[
            (b"IART", "Another Band & Third Band"),
            (b"INAM", "Another Song"),
            (b"IPRD", "Lantern Tonight"),
        ],
    );

    let told = Arc::clone(asked);
    let reaching = Reaching {
        reference: Arc::new(MusicBrainz::new()),
        register: Arc::new(move |_: &Supplying<'_>| {
            Providers::none().and(Arc::new(Shop {
                source: SourceId::new("shop").expect("a source name"),
                asked: Arc::clone(&told),
            }))
        }),
    };
    let library = Arc::new(Library::open_in_memory().expect("a catalog in memory"));

    Driven::scanned(&library, folder);
    library
        .enrich(
            Arc::new(MusicBrainz::new()),
            Arc::new(Fingerprinters::none()),
            EnrichOptions::default(),
        )
        .expect("the enrichment starts")
        .join()
        .expect("the enrichment finishes");

    let mut driven = Driven::reaching(cx, Arc::clone(&library), folder, reaching);

    let missing = library
        .missing_tracks(None, None)
        .expect("the missing tracks read")
        .remove(0);
    let model = driven.read(|root, _| root.library.clone());

    driven.cx.update(|_, cx| {
        model.update(cx, |library, cx| {
            library.select(Selection::Album(missing.album), cx);
        });
    });
    driven.until(|root, cx| !root.library.read(cx).release_tracks().is_empty());

    let at = driven.read(|root, cx| {
        root.library
            .read(cx)
            .release_tracks()
            .iter()
            .position(|row| row.id == missing.release_track)
            .expect("the missing row is on the album")
    });
    let title: &'static str = Box::leak(format!("unheld-title-{at}").into_boxed_str());

    (driven, library, missing, title)
}

#[gpui::test]
fn a_right_press_on_a_missing_song_of_an_album_downloads_it_without_waiting_to_play_it(
    cx: &mut TestAppContext,
) {
    let folder = Folder::new();
    let asked = Arc::new(Mutex::new(Vec::new()));

    let (mut driven, library, _, title) = an_album_short_of_a_song(cx, &asked, &folder);
    let recording = mbid(LANTERN_TONIGHT);

    driven.right_click(title);

    assert!(
        driven.read(|root, cx| root.menu_is_open(cx)),
        "a right press on a missing song opened no menu"
    );
    assert_eq!(
        driven.read(|root, cx| root.menu.read(cx).opened().map(Menu::labels)),
        Some(vec![
            "Download and play".to_owned(),
            String::new(),
            "Download".to_owned(),
            String::new(),
            "Title".to_owned(),
            "Artist name".to_owned(),
        ])
    );

    driven.click("menu-entry-2");
    driven.until(|_, _| !asked.lock().is_empty());

    assert!(driven.read(|root, cx| !root.menu_is_open(cx)));
    assert!(
        driven.read(|root, cx| !root.library.read(cx).is_awaited(&recording)),
        "the song pressed to download was waited on to play"
    );
    assert!(
        driven.read(|root, cx| {
            root.library
                .read(cx)
                .downloads()
                .iter()
                .any(|download| download.found.recording == recording)
        }),
        "the song pressed to download was not listed as a download"
    );
    assert_eq!(library.wants().expect("the wants read").len(), 1);
}

#[gpui::test]
fn a_right_press_on_a_missing_song_of_an_album_can_download_it_and_play_it_once_it_lands(
    cx: &mut TestAppContext,
) {
    let folder = Folder::new();
    let asked = Arc::new(Mutex::new(Vec::new()));

    let (mut driven, library, _, title) = an_album_short_of_a_song(cx, &asked, &folder);
    let recording = mbid(LANTERN_TONIGHT);

    driven.right_click(title);
    driven.click("menu-entry-0");
    driven.until(|_, _| !asked.lock().is_empty());

    assert!(
        driven.read(|root, cx| root.library.read(cx).is_awaited(&recording)),
        "the song pressed to download and play was not waited on"
    );
    assert_eq!(library.wants().expect("the wants read").len(), 1);
}

#[gpui::test]
fn a_right_press_on_a_missing_song_already_wanted_offers_to_stop_wanting_it(
    cx: &mut TestAppContext,
) {
    let folder = Folder::new();
    let asked = Arc::new(Mutex::new(Vec::new()));

    let (mut driven, library, missing, title) = an_album_short_of_a_song(cx, &asked, &folder);

    let model = driven.read(|root, _| root.library.clone());

    driven.cx.update(|_, cx| {
        model.update(cx, |library, cx| library.want(missing.release_track, cx));
    });
    driven.until(|root, cx| {
        root.library
            .read(cx)
            .wanted(missing.release_track)
            .is_some()
    });

    driven.right_click(title);

    assert_eq!(
        driven.read(|root, cx| root.menu.read(cx).opened().map(Menu::labels)),
        Some(vec![
            "Stop wanting this track".to_owned(),
            String::new(),
            "Title".to_owned(),
            "Artist name".to_owned(),
        ]),
        "a want already asked for offered more than to stop it and copy its names"
    );

    driven.click("menu-entry-0");
    driven.until(|root, cx| {
        root.library
            .read(cx)
            .wanted(missing.release_track)
            .is_none()
    });

    assert!(library.wants().expect("the wants read").is_empty());
}

fn shop_reaching(asked: &Arc<Mutex<Vec<Asked>>>, open: &Arc<AtomicBool>) -> Reaching {
    let told = Arc::clone(asked);
    let opened = Arc::clone(open);
    Reaching {
        reference: Arc::new(MusicBrainz::new()),
        register: Arc::new(move |_: &Supplying<'_>| {
            if !opened.load(Ordering::Relaxed) {
                return Providers::none();
            }
            Providers::none().and(Arc::new(Shop {
                source: SourceId::new("shop").expect("a source name"),
                asked: Arc::clone(&told),
            }))
        }),
    }
}

fn lantern_tonight_found() -> resonate_library::Found {
    let matched = lantern_tonight();
    resonate_library::Found {
        recording: matched.recording,
        title: matched.title,
        artist: "Another Band & Third Band".to_owned(),
        length: None,
        release: matched.releases.first().cloned(),
        releases: matched.releases,
        performer: None,
        isrcs: Vec::new(),
    }
}

#[gpui::test]
fn a_song_still_wanted_is_listed_among_the_downloads_when_the_window_opens_again(
    cx: &mut TestAppContext,
) {
    let folder = Folder::new();
    let asked = Arc::new(Mutex::new(Vec::new()));
    let open = Arc::new(AtomicBool::new(true));
    let library = Arc::new(Library::open_in_memory().expect("a catalog in memory"));

    library
        .want_found(&MusicBrainz::new(), &lantern_tonight_found())
        .expect("the song is wanted");

    let mut driven = Driven::reaching(cx, library, &folder, shop_reaching(&asked, &open));

    driven.until(|root, cx| !root.library.read(cx).downloads().is_empty());

    let listed = driven.read(|root, cx| {
        let library = root.library.read(cx);
        library
            .downloads()
            .iter()
            .map(|download| {
                (
                    download.found.title.clone(),
                    library.fetching(download).is_underway(),
                )
            })
            .collect::<Vec<_>>()
    });

    assert_eq!(listed, [("Lantern Tonight".to_owned(), true)]);
}

#[gpui::test]
fn a_song_asked_for_before_any_provider_was_set_up_is_fetched_once_one_is(cx: &mut TestAppContext) {
    let folder = Folder::new();
    let asked = Arc::new(Mutex::new(Vec::new()));
    let open = Arc::new(AtomicBool::new(false));
    let library = Arc::new(Library::open_in_memory().expect("a catalog in memory"));

    let mut driven = Driven::reaching(cx, library, &folder, shop_reaching(&asked, &open));

    let model = driven.read(|root, _| root.library.clone());

    driven.cx.update(|_, cx| {
        model.update(cx, |library, cx| {
            library.want_found(lantern_tonight_found(), cx);
        });
    });
    driven.until(|root, cx| {
        let library = root.library.read(cx);
        library
            .downloads()
            .first()
            .is_some_and(|download| library.fetching(download) == Fetching::NoProvider)
    });

    assert!(asked.lock().is_empty());

    open.store(true, Ordering::Relaxed);
    driven.cx.update(|_, cx| {
        model.update(cx, |library, cx| library.sources_moved(cx));
    });
    driven.until(|_, _| !asked.lock().is_empty());

    assert_eq!(asked.lock()[0].recording, Some(mbid(LANTERN_TONIGHT)));
}

#[gpui::test]
fn a_playlist_link_pasted_into_the_search_wants_every_song_it_holds_that_is_not_held(
    cx: &mut TestAppContext,
) {
    let folder = Folder::new();
    let asked = Arc::new(Mutex::new(Vec::new()));
    let told = Arc::clone(&asked);
    let reaching = Reaching {
        reference: Arc::new(MusicBrainz::new()),
        register: Arc::new(move |_: &Supplying<'_>| {
            Providers::none().and(Arc::new(Shop {
                source: SourceId::new("shop").expect("a source name"),
                asked: Arc::clone(&told),
            }))
        }),
    };
    let library = Arc::new(Library::open_in_memory().expect("a catalog in memory"));

    let mut driven = Driven::reaching(cx, Arc::clone(&library), &folder, reaching);

    let search = driven.read(|root, _| root.typed.search.clone());

    driven.cx.update(|window, cx| {
        cx.write_clipboard(
            ClipboardKind::Standard,
            ClipboardItem::new_string(format!("https://www.deezer.com/en/playlist/{NCS_PLAYLIST}")),
        );
        search.update(cx, |search, cx| search.pastes(window, cx));
    });
    driven.until(|_, _| !asked.lock().is_empty());

    assert_eq!(
        driven.read(|root, cx| root.typed.search.read(cx).text().to_owned()),
        ""
    );
    assert_eq!(asked.lock()[0].recording, Some(mbid(LANTERN_TONIGHT)));
    assert_eq!(library.wants().expect("the wants read").len(), 1);
    assert!(
        library
            .playlist_named("NCS")
            .expect("the playlists read")
            .is_none(),
        "a playlist was made of songs none of which is held"
    );
}

#[gpui::test]
fn a_song_link_pasted_into_the_search_is_downloaded_and_leaves_the_box_as_it_was(
    cx: &mut TestAppContext,
) {
    let folder = Folder::new();
    let asked = Arc::new(Mutex::new(Vec::new()));
    let told = Arc::clone(&asked);
    let reaching = Reaching {
        reference: Arc::new(MusicBrainz::new()),
        register: Arc::new(move |_: &Supplying<'_>| {
            Providers::none().and(Arc::new(Shop {
                source: SourceId::new("shop").expect("a source name"),
                asked: Arc::clone(&told),
            }))
        }),
    };
    let library = Arc::new(Library::open_in_memory().expect("a catalog in memory"));

    let mut driven = Driven::reaching(cx, Arc::clone(&library), &folder, reaching);

    let search = driven.read(|root, _| root.typed.search.clone());

    driven.cx.update(|window, cx| {
        cx.write_clipboard(
            ClipboardKind::Standard,
            ClipboardItem::new_string(
                "https://open.spotify.com/track/4cOdK2wGLETKBW3PvgPWqT?si=a1".to_owned(),
            ),
        );
        search.update(cx, |search, cx| search.pastes(window, cx));
    });
    driven.until(|_, _| !asked.lock().is_empty());

    assert_eq!(
        driven.read(|root, cx| root.typed.search.read(cx).text().to_owned()),
        "",
        "the link was neither kept in the box nor swapped for the song's name"
    );
    assert_eq!(
        driven.read(|root, cx| root.library.read(cx).downloads().len()),
        1
    );
    assert_eq!(asked.lock()[0].recording, Some(mbid(LANTERN_TONIGHT)));

    let wants = library.wants().expect("the wants read");

    assert_eq!(wants.len(), 1);
    assert_eq!(wants[0].title, "Lantern Tonight");
}

#[gpui::test]
fn an_album_link_pasted_into_the_search_wants_every_song_of_the_album_it_names(
    cx: &mut TestAppContext,
) {
    let folder = Folder::new();
    let asked = Arc::new(Mutex::new(Vec::new()));
    let told = Arc::clone(&asked);
    let reaching = Reaching {
        reference: Arc::new(MusicBrainz::new()),
        register: Arc::new(move |_: &Supplying<'_>| {
            Providers::none().and(Arc::new(Shop {
                source: SourceId::new("shop").expect("a source name"),
                asked: Arc::clone(&told),
            }))
        }),
    };
    let library = Arc::new(Library::open_in_memory().expect("a catalog in memory"));

    let mut driven = Driven::reaching(cx, Arc::clone(&library), &folder, reaching);

    let search = driven.read(|root, _| root.typed.search.clone());

    driven.cx.update(|window, cx| {
        cx.write_clipboard(
            ClipboardKind::Standard,
            ClipboardItem::new_string(format!(
                "https://musicbrainz.org/release-group/{LANTERN_TONIGHT_GROUP}"
            )),
        );
        search.update(cx, |search, cx| search.pastes(window, cx));
    });
    driven.until(|_, _| !asked.lock().is_empty());

    assert_eq!(
        driven.read(|root, cx| root.typed.search.read(cx).text().to_owned()),
        "",
        "the album link was taken for words to search"
    );
    assert_eq!(
        driven.read(|root, cx| root.library.read(cx).downloads().len()),
        1
    );
    assert_eq!(asked.lock()[0].recording, Some(mbid(LANTERN_TONIGHT)));

    let wants = library.wants().expect("the wants read");

    assert_eq!(wants.len(), 1);
    assert_eq!(wants[0].album_title, "Lantern Tonight");
}

fn the_downloads_are_drawn(driven: &mut Driven) -> bool {
    driven.settle();
    driven.cx.debug_bounds("download-0").is_some()
}

#[gpui::test]
fn the_downloads_panel_opens_by_its_row_and_closes_by_its_row_its_close_escape_or_a_press_beside_it(
    cx: &mut TestAppContext,
) {
    let folder = Folder::new();
    let asked = Arc::new(Mutex::new(Vec::new()));
    let open = Arc::new(AtomicBool::new(true));
    let library = Arc::new(Library::open_in_memory().expect("a catalog in memory"));

    library
        .want_found(&MusicBrainz::new(), &lantern_tonight_found())
        .expect("the song is wanted");

    let mut driven = Driven::reaching(cx, library, &folder, shop_reaching(&asked, &open));

    driven.until(|root, cx| !root.library.read(cx).downloads().is_empty());

    let closed_at_first = !the_downloads_are_drawn(&mut driven);

    driven.click("downloads");

    let opened_by_its_row = the_downloads_are_drawn(&mut driven);

    driven.click("downloads");

    let closed_by_its_row = !the_downloads_are_drawn(&mut driven);

    driven.click("downloads");
    driven.click("close-downloads");

    let closed_by_its_close = !the_downloads_are_drawn(&mut driven);

    driven.click("downloads");
    driven.cx.simulate_keystrokes("escape");

    let closed_by_escape = !the_downloads_are_drawn(&mut driven);

    driven.click("downloads");

    let opened_again = the_downloads_are_drawn(&mut driven);

    driven.click("tab-visualiser");

    let closed_by_a_press_beside_it = !the_downloads_are_drawn(&mut driven);

    assert!(closed_at_first, "the panel stood before it was asked for");
    assert!(opened_by_its_row, "the row did not open the panel");
    assert!(
        closed_by_its_row,
        "a press on the row closed the panel and opened it again"
    );
    assert!(closed_by_its_close, "the close button left the panel open");
    assert!(closed_by_escape, "escape left the panel open");
    assert!(opened_again, "the row did not open the panel again");
    assert!(
        closed_by_a_press_beside_it,
        "a press beside the panel left it open"
    );
}
