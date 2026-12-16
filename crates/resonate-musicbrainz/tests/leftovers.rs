use std::{
    collections::BTreeSet,
    fs,
    path::Path,
    thread,
    time::{Duration, Instant, SystemTime},
};

use resonate_core::gaming;
use resonate_musicbrainz::{
    Building, Error, Keeping, MIRROR_FILE, Phase, TABLES_FILE, built_from, held_for_building,
    settled, swept_beside_the_mirror,
};

use crate::mirror::{Scratch, dump, dump_beside, far_recording};

const HOLD: &str = "musicbrainz.building";
const LEFT_BY_A_KILLED_BUILD: [&str; 8] = [
    "musicbrainz.staging.sqlite",
    "musicbrainz.staging.sqlite-journal",
    "musicbrainz.placed.sqlite",
    "musicbrainz.placed.sqlite-journal",
    "musicbrainz.sqlite.building",
    "musicbrainz.sqlite.building-journal",
    "musicbrainz.tables.sqlite.building",
    "musicbrainz.tables.sqlite.building-wal",
];
const SNAPSHOT_LEFT_BY_A_KILLED_OFFER: &str = "musicbrainz.amended.offered-4194303-0.sqlite";
const LONG_UNTOUCHED: Duration = Duration::from_secs(60);
const LOOKED_AT_EVERY: Duration = Duration::from_millis(5);
const HELD_AT_MOST: Duration = Duration::from_secs(60);

fn held_in(folder: &Path) -> BTreeSet<String> {
    fs::read_dir(folder)
        .expect("the folder")
        .flatten()
        .map(|entry| entry.file_name().to_string_lossy().into_owned())
        .collect()
}

fn named(names: &[&str]) -> BTreeSet<String> {
    names.iter().map(|name| (*name).to_owned()).collect()
}

fn left_by_a_killed_run(folder: &Path) {
    fs::create_dir_all(folder).expect("the folder");

    for left in LEFT_BY_A_KILLED_BUILD {
        fs::write(folder.join(left), b"left by a build that was killed").expect("a leftover");
    }

    let snapshot = folder.join(SNAPSHOT_LEFT_BY_A_KILLED_OFFER);

    fs::write(&snapshot, b"left by an offer that was killed").expect("a snapshot");
    fs::File::options()
        .write(true)
        .open(&snapshot)
        .and_then(|file| file.set_modified(SystemTime::now() - LONG_UNTOUCHED))
        .expect("the snapshot aged");
}

#[test]
fn a_finished_build_leaves_its_copy_its_tables_where_kept_and_its_hold_alone() {
    for (keeping, kept) in [
        (Keeping::TheMirror, named(&[MIRROR_FILE, HOLD])),
        (
            Keeping::TheMirrorAndItsTables,
            named(&[MIRROR_FILE, TABLES_FILE, HOLD]),
        ),
    ] {
        let scratch = Scratch::new(&format!("finished-{keeping:?}"));
        let archives = dump(&scratch.0);
        let folder = scratch.0.join("musicbrainz");
        let held = held_for_building(&folder).expect("the building lock");

        let built = built_from(&archives, &folder, keeping, &Building::default(), &held)
            .expect("a built copy");

        settled(&built, &folder).expect("the copy settled");

        assert_eq!(held_in(&folder), kept, "{keeping:?}");
    }
}

#[test]
fn a_cancelled_build_leaves_nothing_it_made() {
    let scratch = Scratch::new("cancelled");
    let archives = dump(&scratch.0);
    let folder = scratch.0.join("musicbrainz");
    let held = held_for_building(&folder).expect("the building lock");
    let building = Building::default();

    gaming::report(true);

    let outcome = thread::scope(|scope| {
        let build = scope.spawn(|| {
            built_from(
                &archives,
                &folder,
                Keeping::TheMirrorAndItsTables,
                &building,
                &held,
            )
        });

        let given_up_at = Instant::now() + HELD_AT_MOST;

        while building.phase() != Phase::Indexing && Instant::now() < given_up_at {
            thread::sleep(LOOKED_AT_EVERY);
        }

        let staged = held_in(&folder);

        building.cancel();
        (staged, build.join().expect("the build ends"))
    });

    gaming::report(false);

    let (staged, built) = outcome;

    assert!(staged.contains("musicbrainz.staging.sqlite"), "{staged:?}");
    assert!(matches!(built, Err(Error::Cancelled)), "{built:?}");
    assert_eq!(held_in(&folder), named(&[HOLD]));
}

#[test]
fn a_build_failing_while_it_writes_the_copy_leaves_nothing_it_made() {
    let scratch = Scratch::new("failed-writing");
    let far = (1_i64 << 62).to_string();

    let archives = dump_beside(&scratch.0, &[("recording", vec![far_recording(&far)])]);
    let folder = scratch.0.join("musicbrainz");
    let held = held_for_building(&folder).expect("the building lock");

    let refused = built_from(
        &archives,
        &folder,
        Keeping::TheMirrorAndItsTables,
        &Building::default(),
        &held,
    );

    assert!(
        matches!(
            refused,
            Err(Error::IdOutOfRange {
                table: "recording",
                ..
            })
        ),
        "{refused:?}"
    );
    assert_eq!(held_in(&folder), named(&[HOLD]));
}

#[test]
fn what_a_killed_build_left_is_swept_by_the_next_build() {
    let scratch = Scratch::new("killed-then-built");
    let archives = dump(&scratch.0);
    let folder = scratch.0.join("musicbrainz");

    left_by_a_killed_run(&folder);

    let held = held_for_building(&folder).expect("the building lock");
    let built = built_from(
        &archives,
        &folder,
        Keeping::TheMirror,
        &Building::default(),
        &held,
    )
    .expect("a built copy");

    settled(&built, &folder).expect("the copy settled");

    assert_eq!(held_in(&folder), named(&[MIRROR_FILE, HOLD]));
}

#[test]
fn what_a_killed_build_left_is_swept_without_a_build_and_a_copy_held_stays() {
    let scratch = Scratch::new("killed-then-swept");
    let archives = dump(&scratch.0);
    let folder = scratch.0.join("musicbrainz");
    let held = held_for_building(&folder).expect("the building lock");

    let built = built_from(
        &archives,
        &folder,
        Keeping::TheMirrorAndItsTables,
        &Building::default(),
        &held,
    )
    .expect("a built copy");

    settled(&built, &folder).expect("the copy settled");

    let copy = fs::read(folder.join(MIRROR_FILE)).expect("the copy");

    left_by_a_killed_run(&folder);
    swept_beside_the_mirror(&folder, &held).expect("the leftovers swept");

    assert_eq!(held_in(&folder), named(&[MIRROR_FILE, TABLES_FILE, HOLD]));
    assert_eq!(fs::read(folder.join(MIRROR_FILE)).expect("the copy"), copy);
}
