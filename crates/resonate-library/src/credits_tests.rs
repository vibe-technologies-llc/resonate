use rusqlite::Connection;

use super::*;

const BANDS_WITH_A_JOIN_IN_THEIR_NAME: [&str; 6] = [
    "Simon & Garfunkel",
    "Earth, Wind & Fire",
    "Florence + the Machine",
    "Hall & Oates",
    "Crosby, Stills, Nash & Young",
    "Dance with the Dead",
];

fn billing_as_one(held: &[&str], as_one: &[&str]) -> KnownArtists {
    let mut known = KnownArtists::holding(held.iter().copied());

    for name in as_one {
        let key = folded_letters(name);

        known.held.insert(key.clone());
        known.billed_as_one.insert(key);
    }
    known
}

#[test]
fn a_credit_is_read_as_the_names_its_joins_separate() {
    assert_eq!(
        members_of("Adam Skorupa & Krzysztof Wierzynkiewicz"),
        vec!["Adam Skorupa", "Krzysztof Wierzynkiewicz"]
    );
    assert_eq!(
        members_of("Joris de Man; Julie Elven"),
        vec!["Joris de Man", "Julie Elven"]
    );
    assert_eq!(
        members_of("Percival, Marcin Przybyłowicz and Mikolai Stroinski"),
        vec!["Percival", "Marcin Przybyłowicz", "Mikolai Stroinski"]
    );
    assert_eq!(
        members_of("Kanye West Feat. Jay-Z"),
        vec!["Kanye West", "Jay-Z"]
    );
}

#[test]
fn a_collaboration_naming_one_held_artist_credits_both_however_it_is_joined() {
    let known = KnownArtists::holding(["bbno$"]);

    for (credit, members) in [
        ("bbno$ & Ironmouse", ["bbno$", "Ironmouse"]),
        ("bbno$, Ironmouse", ["bbno$", "Ironmouse"]),
        ("bbno$ x Ironmouse", ["bbno$", "Ironmouse"]),
        ("bbno$ and Ironmouse", ["bbno$", "Ironmouse"]),
        ("Ironmouse feat. bbno$", ["Ironmouse", "bbno$"]),
        ("Ironmouse ft. bbno$", ["Ironmouse", "bbno$"]),
        ("Ironmouse with bbno$", ["Ironmouse", "bbno$"]),
    ] {
        assert_eq!(known.credited(credit), members, "{credit}");
    }
}

#[test]
fn a_guest_is_credited_apart_though_nobody_named_is_held() {
    let known = KnownArtists::default();

    assert_eq!(known.credited("Ada feat. Bea"), vec!["Ada", "Bea"]);
    assert_eq!(known.credited("Ada vs. Bea"), vec!["Ada", "Bea"]);
    assert_eq!(known.credited("Ada × Bea"), vec!["Ada", "Bea"]);
    assert_eq!(
        known.credited("Ada & Bea feat. Cy"),
        vec!["Ada & Bea", "Cy"]
    );
}

#[test]
fn a_band_whose_name_holds_a_join_stays_one_artist_when_none_of_its_parts_is_held() {
    let known = KnownArtists::holding(BANDS_WITH_A_JOIN_IN_THEIR_NAME);

    for band in BANDS_WITH_A_JOIN_IN_THEIR_NAME {
        assert_eq!(known.credited(band), vec![band]);
    }
}

#[test]
fn a_leader_held_alone_does_not_split_the_band_billed_behind_them() {
    let known = KnownArtists::holding(["Florence", "Ada", "Bob"]);

    assert_eq!(
        known.credited("Florence + the Machine"),
        vec!["Florence + the Machine"]
    );
    assert_eq!(
        known.credited("Ada & The Orbiters"),
        vec!["Ada & The Orbiters"]
    );
    assert_eq!(
        known.credited("Bob and His Orchestra"),
        vec!["Bob and His Orchestra"]
    );
    assert_eq!(
        known.credited("The Orbiters & Ada"),
        vec!["The Orbiters", "Ada"]
    );
}

#[test]
fn a_band_held_beside_its_leader_is_credited_apart() {
    let known = KnownArtists::holding(["Ada", "The Orbiters"]);

    assert_eq!(
        known.credited("Ada & The Orbiters"),
        vec!["Ada", "The Orbiters"]
    );
}

#[test]
fn a_credit_musicbrainz_bills_as_one_artist_never_splits() {
    let known = billing_as_one(
        &["Earth", "Chloe", "Halle"],
        &["Earth, Wind & Fire", "Chloe x Halle"],
    );

    assert_eq!(
        known.credited("Earth, Wind & Fire"),
        vec!["Earth, Wind & Fire"]
    );
    assert_eq!(known.credited("Chloe x Halle"), vec!["Chloe x Halle"]);
    assert_eq!(
        known.credited("Chloe x Halle feat. Ada"),
        vec!["Chloe x Halle", "Ada"]
    );
}

#[test]
fn names_a_tag_lists_apart_are_each_an_artist_and_each_is_weighed_for_joins() {
    let known = KnownArtists::holding(["Cy"]);

    assert_eq!(
        known.credited("Ada; Bea & Cy; Dot"),
        vec!["Ada", "Bea", "Cy", "Dot"]
    );
    assert_eq!(
        KnownArtists::default().credited("Ada; Bea & Cy; Dot"),
        vec!["Ada", "Bea & Cy", "Dot"]
    );
}

#[test]
fn one_artist_named_twice_is_credited_once() {
    let known = KnownArtists::default();

    assert_eq!(known.credited("Ada feat. ADA"), vec!["Ada"]);
    assert!(known.credited("  ").is_empty());
}

#[test]
fn the_tracks_of_a_credit_are_found_by_an_index_and_not_by_a_scan() {
    let connection = Connection::open_in_memory().expect("an in-memory catalog");

    crate::schema::lay_out(&connection).expect("the schema applies");

    for statement in [
        "SELECT id, 1 FROM tracks WHERE artist = 'A & B'",
        "UPDATE tracks SET artist_id = 1 WHERE artist = 'A & B'",
        "SELECT id FROM tracks WHERE artist_id = 1",
    ] {
        let plan: Vec<String> = connection
            .prepare(&format!("EXPLAIN QUERY PLAN {statement}"))
            .and_then(|mut plan| {
                plan.query_map([], |row| row.get::<_, String>(3))
                    .and_then(Iterator::collect)
            })
            .expect("a plan");

        assert!(
            plan.iter()
                .any(|step| step.contains("tracks_by_credit") || step.contains("tracks_by_artist")),
            "{statement} reads every track: {plan:?}"
        );
    }
}

#[test]
fn a_name_with_no_join_in_it_is_one_member() {
    assert_eq!(
        members_of("Marcin Przybyłowicz"),
        vec!["Marcin Przybyłowicz"]
    );
    assert_eq!(members_of("Andrew"), vec!["Andrew"]);
    assert_eq!(members_of("Xavier"), vec!["Xavier"]);
    assert!(members_of("  ").is_empty());
}
