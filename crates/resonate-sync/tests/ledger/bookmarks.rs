use std::time::Duration;

use resonate_core::Recording;
use resonate_sync::Change;

use super::{Device, sync};
use crate::shelf::song;

const SLOW_WATER: Duration = Duration::from_millis(180_000);

fn lasting(length: Duration) -> Recording {
    Recording {
        length: Some(length),
        ..song("Slow Water")
    }
}

fn holding(name: &str, lengths: &[Duration]) -> Device {
    let device = Device::new(name, &[]);

    for length in lengths {
        device
            .shelf
            .add_song(lasting(*length), b"Slow Water".repeat(100));
    }
    device
}

fn marks_of(device: &Device) -> Vec<(Duration, Duration, Option<String>)> {
    device
        .shelf
        .marks()
        .into_iter()
        .map(|(_, length, at, name)| (length, at, name))
        .collect()
}

fn bookmarks_told(changes: &[Change]) -> usize {
    changes
        .iter()
        .filter(|change| matches!(change, Change::Bookmark(_)))
        .count()
}

fn named(name: &str) -> Option<String> {
    Some(name.into())
}

#[test]
fn a_bookmark_set_renamed_and_forgotten_on_one_device_follows_on_another_holding_a_copy_as_long() {
    let longer = SLOW_WATER + Duration::from_millis(400);
    let mut desk = holding("Desk", &[SLOW_WATER]);
    let mut phone = holding("Phone", &[longer]);

    desk.shelf.mark_here(
        "Slow Water",
        SLOW_WATER,
        Duration::from_secs(90),
        Some("Chorus"),
    );
    sync(&mut desk, &mut phone);

    let landed = marks_of(&phone);

    sync(&mut phone, &mut desk);

    let once_on_the_desk = marks_of(&desk).len();

    phone
        .shelf
        .rename_mark(phone.shelf.mark_id("Slow Water"), Some("Hook"));
    sync(&mut phone, &mut desk);

    let renamed = marks_of(&desk);

    desk.shelf.forget_mark(desk.shelf.mark_id("Slow Water"));
    sync(&mut desk, &mut phone);

    let forgotten = marks_of(&phone);
    let told_back = phone.send();

    assert_eq!(landed, [(longer, Duration::from_secs(90), named("Chorus"))]);
    assert_eq!(once_on_the_desk, 1);
    assert_eq!(
        renamed,
        [(SLOW_WATER, Duration::from_secs(90), named("Hook"))]
    );
    assert!(forgotten.is_empty());
    assert_eq!(bookmarks_told(&told_back), 0);
}

#[test]
fn a_bookmark_waits_unseen_beside_a_copy_of_another_length_and_shows_once_one_as_long_arrives() {
    let another_master = SLOW_WATER + Duration::from_secs(3);
    let as_long = SLOW_WATER + Duration::from_millis(900);
    let mut desk = holding("Desk", &[SLOW_WATER]);
    let mut phone = holding("Phone", &[another_master]);
    let mut laptop = holding("Laptop", &[]);

    desk.shelf
        .mark_here("Slow Water", SLOW_WATER, Duration::from_secs(61), None);

    let told = desk.send();

    phone.receive(&told);
    laptop.receive(&told);

    let unseen_beside_another_length = marks_of(&phone);
    let unseen_without_the_song = marks_of(&laptop);

    phone
        .shelf
        .add_song(lasting(as_long), b"another encode".repeat(100));
    phone.ledger.settle(&phone.shelf).expect("settled");
    laptop
        .shelf
        .add_song(lasting(SLOW_WATER), b"Slow Water".repeat(100));
    laptop.ledger.settle(&laptop.shelf).expect("settled");
    sync(&mut phone, &mut desk);

    assert!(unseen_beside_another_length.is_empty());
    assert!(unseen_without_the_song.is_empty());
    assert_eq!(marks_of(&phone), [(as_long, Duration::from_secs(61), None)]);
    assert_eq!(
        marks_of(&laptop),
        [(SLOW_WATER, Duration::from_secs(61), None)]
    );
    assert_eq!(marks_of(&desk).len(), 1);
}

#[test]
fn a_bookmark_whose_song_leaves_a_device_is_kept_for_it_and_not_forgotten_on_the_others() {
    let mut desk = holding("Desk", &[SLOW_WATER]);
    let mut phone = holding("Phone", &[SLOW_WATER]);

    desk.shelf.mark_here(
        "Slow Water",
        SLOW_WATER,
        Duration::from_secs(12),
        Some("Intro"),
    );
    sync(&mut desk, &mut phone);
    phone.shelf.drop_song("Slow Water", SLOW_WATER);

    let told = phone.send();

    desk.receive(&told);
    phone
        .shelf
        .add_song(lasting(SLOW_WATER), b"Slow Water".repeat(100));
    phone.ledger.settle(&phone.shelf).expect("settled");

    assert_eq!(bookmarks_told(&told), 0);
    assert_eq!(
        marks_of(&desk),
        [(SLOW_WATER, Duration::from_secs(12), named("Intro"))]
    );
    assert_eq!(
        marks_of(&phone),
        [(SLOW_WATER, Duration::from_secs(12), named("Intro"))]
    );
}

#[test]
fn bookmarks_compacted_away_by_a_build_without_them_are_told_to_the_server_again() {
    let mut desk = holding("Desk", &[SLOW_WATER]);

    desk.shelf
        .mark_here("Slow Water", SLOW_WATER, Duration::from_secs(30), None);

    let first = desk.send();
    let again = desk.send();

    desk.ledger.owe_queries().expect("owed");

    let after_the_compaction = desk.send();

    assert_eq!(bookmarks_told(&first), 1);
    assert_eq!(bookmarks_told(&again), 0);
    assert_eq!(bookmarks_told(&after_the_compaction), 1);
}

#[test]
fn a_device_joining_from_a_snapshot_takes_the_bookmarks_and_one_forgotten_stays_forgotten() {
    let mut desk = holding("Desk", &[SLOW_WATER]);
    let mut phone = holding("Phone", &[SLOW_WATER]);
    let mut laptop = holding("Laptop", &[SLOW_WATER]);

    desk.shelf
        .mark_here("Slow Water", SLOW_WATER, Duration::from_secs(20), None);

    let forgotten_id = desk.shelf.mark_here(
        "Slow Water",
        SLOW_WATER,
        Duration::from_secs(40),
        Some("Bridge"),
    );
    let first = desk.send();

    phone.receive(&first);
    desk.shelf.forget_mark(forgotten_id);
    sync(&mut desk, &mut phone);

    let snapshot = phone
        .ledger
        .snapshot()
        .expect("snapshot")
        .into_iter()
        .flatten()
        .collect::<Vec<_>>();

    laptop.receive(&snapshot);
    laptop.receive(&first);

    assert_eq!(bookmarks_told(&snapshot), 2);
    assert_eq!(
        marks_of(&laptop),
        [(SLOW_WATER, Duration::from_secs(20), None)]
    );
    assert_eq!(marks_of(&phone), marks_of(&laptop));
}

#[test]
fn two_names_given_one_bookmark_apart_settle_on_the_later_on_both_devices() {
    let mut desk = holding("Desk", &[SLOW_WATER]);
    let mut phone = holding("Phone", &[SLOW_WATER]);

    desk.shelf
        .mark_here("Slow Water", SLOW_WATER, Duration::from_secs(75), None);
    sync(&mut desk, &mut phone);

    desk.shelf
        .rename_mark(desk.shelf.mark_id("Slow Water"), Some("Solo"));

    let from_the_desk = desk.send();

    phone
        .shelf
        .rename_mark(phone.shelf.mark_id("Slow Water"), Some("Outro"));

    let from_the_phone = phone.send();

    desk.receive(&from_the_phone);
    phone.receive(&from_the_desk);

    assert_eq!(
        marks_of(&desk),
        [(SLOW_WATER, Duration::from_secs(75), named("Outro"))]
    );
    assert_eq!(marks_of(&phone), marks_of(&desk));
}
