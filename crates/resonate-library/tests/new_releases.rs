use std::{
    sync::Arc,
    thread,
    time::{Duration, SystemTime},
};

use resonate_core::gaming;
use resonate_library::{
    ArtistRelease, Favoured, Library, LookupOp, NewFrom, NewRelease, NewReleasesOptions,
    NewReleasesSummary, Reference, Result, Stopped,
};

use crate::support::{
    ADA, ALBUM, ARTIST, Canned, Fake, Fault, HOURS_GROUP, ORBITERS, RELEASE_GROUP, TITLE, Tree,
    Wav, artist_named, artist_release, enrich, learnt_canned, mbid, options, orbits_tree, scan,
};

const TIDAL_GROUP: &str = "c1d2e3f4-a5b6-4c7d-8e9f-0a1b2c3d4e5f";

const UNDERTOW_GROUP: &str = "d1e2f3a4-b5c6-4d7e-8f9a-0b1c2d3e4f5a";

const LATE_GROUP: &str = "e1f2a3b4-c5d6-4e7f-8a9b-0c1d2e3f4a5b";

const LANTERNS_GROUP: &str = "f1a2b3c4-d5e6-4f7a-8b9c-0d1e2f3a4b5c";

const A_DAY: Duration = Duration::from_secs(24 * 60 * 60);

fn the_fourth_of_december() -> SystemTime {
    SystemTime::UNIX_EPOCH + Duration::from_secs(1_796_342_400)
}

fn tidal() -> ArtistRelease {
    artist_release(TIDAL_GROUP, "Tidal", Some("Album"), &[], Some("2026-11-20"))
}

fn undertow() -> ArtistRelease {
    artist_release(UNDERTOW_GROUP, "Undertow", Some("EP"), &[], Some("2027-02"))
}

fn orbiters_lately() -> Vec<ArtistRelease> {
    vec![
        artist_release(
            RELEASE_GROUP,
            "Orbits",
            Some("Album"),
            &[],
            Some("2026-11-28"),
        ),
        tidal(),
        artist_release(
            "a9b8c7d6-e5f4-4a3b-8c2d-1e0f9a8b7c6d",
            "Harbour Lights",
            Some("Single"),
            &[],
            Some("2026-10-01"),
        ),
        artist_release(
            "b9c8d7e6-f5a4-4b3c-8d2e-1f0a9b8c7d6e",
            "Tidal Live",
            Some("Album"),
            &["Live"],
            Some("2026-11-25"),
        ),
        artist_release(
            "c9d8e7f6-a5b4-4c3d-8e2f-1a0b9c8d7e6f",
            "Someday",
            Some("Album"),
            &[],
            None,
        ),
        undertow(),
    ]
}

fn answering(artist_releases: Vec<(&str, Vec<ArtistRelease>)>) -> Arc<Fake> {
    Arc::new(Fake::new(Canned {
        artist_releases: artist_releases
            .into_iter()
            .map(|(artist, releases)| (mbid(artist), releases))
            .collect(),
        ..Canned::default()
    }))
}

fn looked(
    library: &Library,
    fake: &Arc<Fake>,
    from: NewFrom,
    asked_at: SystemTime,
) -> Result<NewReleasesSummary> {
    library
        .look_for_new_releases(
            Arc::clone(fake) as Arc<dyn Reference>,
            NewReleasesOptions { from, asked_at },
        )?
        .join()
}

fn titles(found: &[NewRelease]) -> Vec<&str> {
    found.iter().map(|release| release.title.as_str()).collect()
}

fn the_orbiters_enriched() -> Result<(Tree, Library)> {
    let tree = orbits_tree();
    let library = Library::open_in_memory()?;

    scan(&library, &options(&tree))?;
    enrich(&library, &Arc::new(Fake::new(learnt_canned())), false)?;
    Ok((tree, library))
}

fn the_orbiters_beside_ada() -> Result<(Tree, Library)> {
    let tree = orbits_tree();
    let library = Library::open_in_memory()?;

    tree.write(
        "ada/lantern.wav",
        &Wav::new()
            .text(TITLE, "Lantern")
            .text(ARTIST, "Ada")
            .text(ALBUM, "Lanterns")
            .build(),
    );
    scan(&library, &options(&tree))?;

    let orbiters = artist_named(&library, "The Orbiters")?;
    let ada = artist_named(&library, "Ada")?;

    library.write_artist_mbid(orbiters.id, &mbid(ORBITERS))?;
    library.write_artist_mbid(ada.id, &mbid(ADA))?;
    Ok((tree, library))
}

#[test]
fn a_release_first_out_since_the_last_asking_is_found_once_and_a_held_or_older_one_is_not()
-> Result<()> {
    let (_tree, library) = the_orbiters_enriched()?;
    let now = the_fourth_of_december();
    let fake = answering(vec![(ORBITERS, orbiters_lately())]);

    let first = looked(&library, &fake, NewFrom::EveryArtist, now)?;

    assert_eq!(first.stats.due, 1);
    assert_eq!(first.stats.asked, 1);
    assert_eq!(first.stats.found, 2);
    assert_eq!(first.stopped_by, None);
    assert_eq!(titles(&library.new_releases(None)?), ["Undertow", "Tidal"]);
    assert_eq!(
        library.new_releases(None)?[1].artist,
        artist_named(&library, "The Orbiters")?.id
    );

    let within_the_day = looked(&library, &fake, NewFrom::EveryArtist, now + A_DAY / 2)?;

    assert_eq!(within_the_day.stats.due, 0);
    assert_eq!(fake.called(LookupOp::ReleaseGroupsOfArtist), 1);

    let mut later = orbiters_lately();

    later.push(artist_release(
        LATE_GROUP,
        "Entered Late",
        Some("Single"),
        &[],
        Some("2026-11-10"),
    ));
    later.push(artist_release(
        "d9e8f7a6-b5c4-4d3e-8f2a-1b0c9d8e7f6a",
        "Long Before",
        Some("Single"),
        &[],
        Some("2026-11-01"),
    ));

    let again = answering(vec![(ORBITERS, later)]);
    let two_days_on = looked(&library, &again, NewFrom::EveryArtist, now + 2 * A_DAY)?;

    assert_eq!(two_days_on.stats.asked, 1);
    assert_eq!(two_days_on.stats.found, 1);
    assert_eq!(
        titles(&library.new_releases(None)?),
        ["Undertow", "Tidal", "Entered Late"]
    );
    Ok(())
}

#[test]
fn a_dismissed_release_stays_dismissed_and_one_wanted_leaves_the_strip() -> Result<()> {
    let (_tree, library) = the_orbiters_enriched()?;
    let now = the_fourth_of_december();
    let hours_reissued = artist_release(HOURS_GROUP, "Hours", Some("EP"), &[], Some("2026-11-30"));
    let fake = answering(vec![(
        ORBITERS,
        vec![tidal(), undertow(), hours_reissued.clone()],
    )]);

    looked(&library, &fake, NewFrom::EveryArtist, now)?;

    assert_eq!(
        titles(&library.new_releases_untold()?),
        ["Undertow", "Hours", "Tidal"]
    );
    assert_eq!(library.tell_of_new_releases(&[mbid(TIDAL_GROUP)])?, 1);
    assert_eq!(
        titles(&library.new_releases_untold()?),
        ["Undertow", "Hours"]
    );

    assert!(library.dismiss_new_release(&mbid(TIDAL_GROUP))?);
    assert!(!library.dismiss_new_release(&mbid(TIDAL_GROUP))?);

    let wanted = library.want_album(&Fake::new(learnt_canned()), &mbid(HOURS_GROUP), None)?;

    assert!(!wanted.is_empty());
    assert_eq!(titles(&library.new_releases(None)?), ["Undertow"]);

    let again = answering(vec![(ORBITERS, vec![tidal(), undertow(), hours_reissued])]);

    looked(&library, &again, NewFrom::EveryArtist, now + 2 * A_DAY)?;

    assert_eq!(titles(&library.new_releases(None)?), ["Undertow"]);
    Ok(())
}

#[test]
fn only_a_favourite_artist_is_asked_where_the_listener_follows_their_favourites() -> Result<()> {
    let (_tree, library) = the_orbiters_beside_ada()?;
    let now = the_fourth_of_december();
    let ada = artist_named(&library, "Ada")?;
    let lanterns = artist_release(
        LANTERNS_GROUP,
        "Lanterns Again",
        Some("Album"),
        &[],
        Some("2026-12-01"),
    );
    let fake = answering(vec![
        (ORBITERS, vec![tidal()]),
        (ADA, vec![lanterns.clone()]),
    ]);

    library.favour(Favoured::Artist(ada.id), true)?;

    let favourites = looked(&library, &fake, NewFrom::Favourites, now)?;

    assert_eq!(favourites.stats.due, 1);
    assert_eq!(fake.calls().len(), 1);
    assert_eq!(titles(&library.new_releases(None)?), ["Lanterns Again"]);

    let everyone = looked(&library, &fake, NewFrom::EveryArtist, now)?;

    assert_eq!(everyone.stats.due, 1);
    assert_eq!(
        titles(&library.new_releases(None)?),
        ["Lanterns Again", "Tidal"]
    );
    Ok(())
}

#[test]
fn a_metered_or_switched_off_connection_ends_the_look_and_leaves_the_artist_due() -> Result<()> {
    let (_tree, library) = the_orbiters_beside_ada()?;
    let now = the_fourth_of_december();

    for (fault, stopped) in [
        (Fault::Metered, Stopped::Metered),
        (Fault::Offline, Stopped::Offline),
    ] {
        let fake = Arc::new(
            Fake::new(Canned {
                artist_releases: vec![(mbid(ORBITERS), vec![tidal()])],
                ..Canned::default()
            })
            .faulting(LookupOp::ReleaseGroupsOfArtist, 0, fault),
        );

        let summary = looked(&library, &fake, NewFrom::EveryArtist, now)?;

        assert_eq!(summary.stopped_by, Some(stopped));
        assert_eq!(summary.stats.asked, 0);
        assert_eq!(fake.calls().len(), 1);
    }

    let fake = answering(vec![(ORBITERS, vec![tidal()])]);
    let summary = looked(&library, &fake, NewFrom::EveryArtist, now)?;

    assert_eq!(summary.stats.due, 2);
    assert_eq!(summary.stats.asked, 2);
    assert_eq!(titles(&library.new_releases(None)?), ["Tidal"]);
    Ok(())
}

#[test]
fn a_refused_ask_is_counted_as_asked_and_the_look_goes_on_to_the_next_artist() -> Result<()> {
    let (_tree, library) = the_orbiters_beside_ada()?;
    let now = the_fourth_of_december();
    let fake = Arc::new(
        Fake::new(Canned {
            artist_releases: vec![
                (mbid(ORBITERS), vec![tidal()]),
                (mbid(ADA), vec![undertow()]),
            ],
            ..Canned::default()
        })
        .faulting(LookupOp::ReleaseGroupsOfArtist, 0, Fault::Refused),
    );

    let summary = looked(&library, &fake, NewFrom::EveryArtist, now)?;

    assert_eq!(summary.stopped_by, None);
    assert_eq!(summary.stats.asked, 2);
    assert_eq!(summary.stats.found, 1);
    assert_eq!(
        library
            .look_for_new_releases(
                fake as Arc<dyn Reference>,
                NewReleasesOptions {
                    from: NewFrom::EveryArtist,
                    asked_at: now + A_DAY / 2,
                },
            )?
            .join()?
            .stats
            .due,
        0
    );
    Ok(())
}

#[test]
fn a_game_holds_the_look_until_it_ends() -> Result<()> {
    let (_tree, library) = the_orbiters_beside_ada()?;
    let fake = answering(vec![(ORBITERS, vec![tidal()])]);

    gaming::report(true);

    let handle = library.look_for_new_releases(
        Arc::clone(&fake) as Arc<dyn Reference>,
        NewReleasesOptions {
            from: NewFrom::EveryArtist,
            asked_at: the_fourth_of_december(),
        },
    )?;

    thread::sleep(Duration::from_millis(200));

    assert!(fake.calls().is_empty(), "a look asked while a game was on");

    gaming::report(false);

    let summary = handle.join()?;

    assert_eq!(summary.stats.asked, 2);
    assert_eq!(fake.calls().len(), 2);
    Ok(())
}
