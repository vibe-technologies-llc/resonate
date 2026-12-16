use std::{sync::Arc, time::Duration};

use gpui::{BorrowAppContext, TestAppContext};
use resonate_library::{ArtistQuery, Library};
use resonate_providers::Providers;

use super::fixtures::{FIRST_LIGHT_GROUP, MusicBrainz, ODA_VALE, mbid};
use crate::{
    ResonateApp, Supplying,
    driven::{Driven, Folder, Reaching},
};

const A_LOOK_IS_WAITED_ON_IN_STEPS_OF: Duration = Duration::from_secs(1);

#[gpui::test]
fn a_release_the_window_finds_new_is_shelved_under_suggestions_told_once_and_dismissed_for_good(
    cx: &mut TestAppContext,
) {
    let folder = Folder::new();

    folder.tagged(
        "harbour.wav",
        1,
        &[
            (b"INAM", "Harbour"),
            (b"IART", "Oda Vale"),
            (b"IPRD", "Older Days"),
        ],
    );

    let library = Arc::new(Library::open_in_memory().expect("a catalog in memory"));

    Driven::scanned(&library, &folder);

    let oda = library
        .artists(&ArtistQuery::default())
        .expect("the artists read")
        .into_iter()
        .find(|artist| artist.name == "Oda Vale")
        .expect("the artist was scanned");

    library
        .write_artist_mbid(oda.id, &mbid(ODA_VALE))
        .expect("the artist is named");

    let reaching = Reaching {
        reference: Arc::new(MusicBrainz::new()),
        register: Arc::new(|_: &Supplying<'_>| Providers::none()),
    };
    let mut driven = Driven::reaching(cx, Arc::clone(&library), &folder, reaching);

    let model = driven.read(|root, _| root.library.clone());
    let cell: &'static str = Box::leak(format!("new-release-{FIRST_LIGHT_GROUP}").into_boxed_str());
    let dismiss: &'static str =
        Box::leak(format!("dismiss-new-release-{FIRST_LIGHT_GROUP}").into_boxed_str());

    driven.cx.update(|_, cx| {
        model.update(cx, |library, cx| library.look_for_new_releases(cx));
    });

    let unasked = driven.read(|root, cx| !root.library.read(cx).is_looking_for_new_releases());

    driven.cx.update(|_, cx| {
        cx.update_global::<ResonateApp, _>(|app, _| app.online.new_releases = true);
        model.update(cx, |library, cx| library.look_for_new_releases(cx));
    });
    driven.until_ticking(A_LOOK_IS_WAITED_ON_IN_STEPS_OF, |root, cx| {
        !root.library.read(cx).is_looking_for_new_releases()
    });
    driven.click("tab-suggestions");
    driven.until_drawn(cell);

    assert!(unasked, "a look ran with new-releases off");
    assert!(
        library
            .new_releases_untold()
            .expect("the untold read")
            .is_empty(),
        "what was found was never marked told"
    );

    driven.click(dismiss);
    driven.until(|_, _| {
        library
            .new_releases(None)
            .is_ok_and(|standing| standing.is_empty())
    });
    driven.settle();

    assert!(driven.cx.debug_bounds(cell).is_none());

    driven.cx.update(|_, cx| {
        model.update(cx, |library, cx| library.look_for_new_releases(cx));
    });
    driven.until_ticking(A_LOOK_IS_WAITED_ON_IN_STEPS_OF, |root, cx| {
        !root.library.read(cx).is_looking_for_new_releases()
    });

    assert!(
        library
            .new_releases(None)
            .expect("the standing read")
            .is_empty(),
        "a dismissed release came back"
    );
}
