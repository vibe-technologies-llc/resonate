use resonate_core::CivilDate;
use resonate_providers::{Id, PlaysInPlace};
use serde_json::{Value, json};

use crate::support::api::{Asked, Canned, Fake, Tokens};

const SCOPES: &str = "user-library-read user-follow-read user-top-read user-read-recently-played";

fn today() -> CivilDate {
    CivilDate {
        year: 2026,
        month: 12,
        day: 16,
    }
}

fn padded(prefix: &str) -> String {
    format!("{prefix:0<22}")
}

fn id(text: &str) -> Id {
    Id::new(text).expect("an id")
}

fn plain(text: &str) -> String {
    text.replace("%3A", ":").replace("%2C", ",")
}

fn uris_of(asked: &Asked) -> Vec<String> {
    asked
        .query
        .split('&')
        .find_map(|part| part.strip_prefix("uris="))
        .map(|uris| plain(uris).split(',').map(str::to_owned).collect())
        .unwrap_or_default()
}

fn album(name: &str, date: &str, precision: &str) -> Value {
    json!({
        "id": padded(name),
        "name": name,
        "release_date": date,
        "release_date_precision": precision,
        "artists": [{"name": "Ada Lind"}],
    })
}

fn expanding(asked: &Asked) -> Option<Canned> {
    let rest = asked
        .path
        .trim_start_matches("/v1/")
        .strip_prefix("albums/")?;

    Some(match rest.strip_suffix("/tracks") {
        Some(album_id) => Canned::json(
            &json!({"items": [{"id": album_id, "name": album_id.trim_end_matches('0'), "artists": [{"name": "Ada Lind"}]}], "next": null})
                .to_string(),
        ),
        None => Canned::json(&json!({"id": rest, "name": rest.trim_end_matches('0')}).to_string()),
    })
}

fn contains(asked: &Asked, saved: &[String]) -> Canned {
    let answers: Vec<bool> = uris_of(asked)
        .iter()
        .map(|uri| saved.iter().any(|held| uri.ends_with(held.as_str())))
        .collect();
    Canned::json(&json!(answers).to_string())
}

#[test]
fn new_from_followed_keeps_only_releases_of_the_last_eight_weeks_newest_first() {
    let artist = padded("ARTIST");
    let albums_path = format!("artists/{artist}/albums");

    let fake = Fake::serving(move |asked, _| {
        let path = asked.path.trim_start_matches("/v1/");

        if path == "me/following" {
            return Canned::json(
                &json!({"artists": {"items": [{"id": artist, "name": "Ada Lind"}], "next": null, "cursors": {"after": null}}})
                    .to_string(),
            );
        }

        if path == albums_path {
            return Canned::json(
                &json!({"items": [
                    album("OCTOBER", "2026-10-25", "day"),
                    album("DECEMBER", "2026-12-01", "day"),
                    album("TOOOLD", "2026-10-01", "day"),
                    album("YEARONLY", "2026", "year"),
                    album("NOVEMBER", "2026-11", "month"),
                ], "next": null})
                .to_string(),
            );
        }

        if path == "me/library/contains" {
            return contains(asked, &[]);
        }
        expanding(asked).unwrap_or_else(|| Canned::status(404))
    });
    let spotify = fake.spotify(Tokens::granting(SCOPES)).dated(today);

    let new = spotify.mix(&id("new")).expect("the new shelf");

    let titles: Vec<&str> = new.songs.iter().map(|song| song.title.as_str()).collect();

    assert_eq!(titles, ["DECEMBER", "NOVEMBER", "OCTOBER"]);
    assert_eq!(new.mix.id, id("new"));
}

#[test]
fn discovery_never_offers_an_album_already_saved() {
    let first = padded("FIRST");
    let second = padded("SECOND");
    let saved = vec![padded("XNEWEST"), padded("YONLY")];

    let fake = Fake::serving(move |asked, _| {
        let path = asked.path.trim_start_matches("/v1/");

        if path == "me/top/artists" {
            return Canned::json(
                &json!({"items": [
                    {"id": first, "name": "First"},
                    {"id": second, "name": "Second"},
                ], "next": null})
                .to_string(),
            );
        }

        if path == format!("artists/{first}/albums") {
            return Canned::json(
                &json!({"items": [
                    album("XOLDER", "2025-01-01", "day"),
                    album("XNEWEST", "2026-06-01", "day"),
                ], "next": null})
                .to_string(),
            );
        }

        if path == format!("artists/{second}/albums") {
            return Canned::json(
                &json!({"items": [album("YONLY", "2024-01-01", "day")], "next": null}).to_string(),
            );
        }

        if path == "me/library/contains" {
            return contains(asked, &saved);
        }
        expanding(asked).unwrap_or_else(|| Canned::status(404))
    });
    let spotify = fake.spotify(Tokens::granting(SCOPES)).dated(today);

    let discovered = spotify
        .mix(&id("discover:albums"))
        .expect("the discover shelf");

    let titles: Vec<&str> = discovered
        .songs
        .iter()
        .map(|song| song.title.as_str())
        .collect();

    assert_eq!(titles, ["XOLDER"]);
}

#[test]
fn recently_played_folds_consecutive_repeats_and_a_top_shelf_asks_its_time_range() {
    let fake = Fake::serving(|asked, _| {
        let track = |at: usize| json!({"id": format!("{at:0>22}"), "name": format!("Track {at}")});

        match asked.path.trim_start_matches("/v1/") {
            "me/player/recently-played" => Canned::json(
                &json!({"items": [
                    {"track": track(1)},
                    {"track": track(1)},
                    {"track": track(2)},
                    {"track": track(1)},
                ]})
                .to_string(),
            ),

            "me/top/tracks" => {
                Canned::json(&json!({"items": [track(9)], "next": null}).to_string())
            }

            "me/library/contains" => Canned::json("[]"),
            _ => Canned::status(404),
        }
    });
    let spotify = fake.spotify(Tokens::granting(SCOPES)).dated(today);

    let recent = spotify.mix(&id("recent")).expect("the recent shelf");
    let top = spotify.mix(&id("top:long")).expect("the long shelf");

    let heard = fake.heard();
    let ranged = heard
        .iter()
        .find(|asked| asked.path == "/v1/me/top/tracks")
        .expect("a top ask");

    assert_eq!(recent.songs.len(), 3);
    assert_eq!(top.songs.len(), 1);
    assert!(
        ranged
            .query
            .split('&')
            .any(|part| part == "time_range=long_term")
    );
}
