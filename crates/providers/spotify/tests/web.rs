use resonate_core::SourceId;
use resonate_providers::{Error, Id, Named, ProviderOp, Unbearing};
use resonate_spotify::{Kind, Method, SpotifyUri};
use serde_json::{Value, json};

use crate::support::api::{Canned, Fake, Tokens};

const SHOW: &str = "5CfCWKI5pZ28U0uOzXkDHe";
const PLAYLIST: &str = "37i9dQZF1DXcBWIGoYBM5M";
const TRACK: &str = "4uLU6hMCjMI75M1A2tKUQC";

#[test]
fn a_spotify_uri_reads_from_either_spelling_and_names_the_seams_location() {
    let show = SpotifyUri::parse(&format!("spotify:show:{SHOW}")).expect("a show");
    let playlist = SpotifyUri::parse(&format!(
        "https://open.spotify.com/playlist/{PLAYLIST}?si=x"
    ))
    .expect("a playlist");

    assert_eq!(show.kind, Kind::Show);
    assert_eq!(
        show.named(),
        Named::Album(Id::new(&format!("show:{SHOW}")).expect("an id"))
    );
    assert_eq!(
        playlist.named(),
        Named::Mix(Id::new(&format!("playlist:{PLAYLIST}")).expect("an id"))
    );
    assert_eq!(SpotifyUri::of(&playlist.named()), Some(playlist));
    assert_eq!(show.to_string(), format!("spotify:show:{SHOW}"));

    assert_eq!(SpotifyUri::parse("spotify:track:tooshort"), None);
    assert_eq!(SpotifyUri::parse(&format!("spotify:podcast:{SHOW}")), None);
    assert_eq!(SpotifyUri::parse(&format!("spotify:track:{SHOW}x")), None);
}

#[test]
fn every_kind_survives_the_seams_ids_and_back() {
    for kind in ["track", "episode", "album", "show", "artist", "playlist"] {
        let uri = SpotifyUri::parse(&format!("spotify:{kind}:{TRACK}")).expect("a uri");

        assert_eq!(SpotifyUri::of(&uri.named()), Some(uri));
    }
}

#[test]
fn every_ask_carries_the_bearer_and_the_resonate_agent() {
    let fake = Fake::serving(|_, _| Canned::json(r#"{"ok":true}"#));
    let asker = fake.asker(Tokens::granting("user-library-read"));

    let answer: Value = asker
        .get(
            ProviderOp::Search,
            "search",
            &[("q", "slow water"), ("limit", "10")],
        )
        .expect("an answer");

    assert_eq!(answer, json!({"ok": true}));

    let heard = fake.heard();

    assert_eq!(heard.len(), 1);
    assert_eq!(heard[0].path, "/v1/search");
    assert_eq!(heard[0].query, "q=slow%20water&limit=10");
    assert_eq!(heard[0].authorization.as_deref(), Some("Bearer token-1"));
    assert_eq!(heard[0].user_agent.as_deref(), Some("resonate"));
}

#[test]
fn a_token_refused_once_is_lapsed_and_asked_with_the_next() {
    let fake = Fake::serving(|_, before| {
        if before == 0 {
            Canned::status(401)
        } else {
            Canned::json(r#"{"ok":true}"#)
        }
    });
    let tokens = Tokens::granting("user-library-read");

    let asker = fake.asker(tokens.clone());

    let answer: Value = asker
        .get(ProviderOp::Browse, "me/tracks", &[])
        .expect("an answer");

    assert_eq!(answer, json!({"ok": true}));
    assert_eq!(tokens.refused_tokens(), ["token-1"]);

    let heard = fake.heard();

    assert_eq!(heard[0].authorization.as_deref(), Some("Bearer token-1"));
    assert_eq!(heard[1].authorization.as_deref(), Some("Bearer token-2"));
}

#[test]
fn a_token_refused_twice_is_a_lapsed_authorization() {
    let fake = Fake::serving(|_, _| Canned::status(401));
    let asker = fake.asker(Tokens::granting("user-library-read"));

    let error = asker
        .get::<Value>(ProviderOp::Browse, "me/tracks", &[])
        .expect_err("a lapse");

    assert!(matches!(error, Error::AuthorizationLapsed { .. }));
    assert_eq!(fake.heard().len(), 2);
}

#[test]
fn a_write_the_grant_does_not_allow_is_refused_before_it_is_asked() {
    let fake = Fake::serving(|_, _| Canned::json("{}"));
    let asker = fake.asker(Tokens::granting("user-library-read"));

    let refused = asker
        .requiring("user-library-modify", ProviderOp::Favourite)
        .expect_err("a missing scope");

    assert!(matches!(
        refused,
        Error::NotGranted {
            op: ProviderOp::Favourite,
            scope: "user-library-modify",
            ..
        }
    ));

    let sent = asker.send(
        ProviderOp::Favourite,
        Method::Put,
        "me/library",
        &[("uris", "spotify:track:x")],
        None,
        "user-library-modify",
    );

    assert!(matches!(sent, Err(Error::NotGranted { .. })));
    assert!(fake.heard().is_empty());
}

#[test]
fn a_write_the_grant_allows_is_sent_with_its_body_and_a_403_is_a_plain_refusal() {
    let fake = Fake::serving(|asked, _| match asked.method.as_str() {
        "POST" => Canned::json(r#"{"snapshot_id":"abc"}"#),
        _ => Canned::status(403),
    });
    let asker = fake.asker(Tokens::granting("playlist-modify-private"));

    let answer = asker
        .send(
            ProviderOp::List,
            Method::Post,
            "playlists/x/items",
            &[],
            Some(json!({"uris": ["spotify:track:y"]})),
            "playlist-modify-private",
        )
        .expect("an answer");

    assert_eq!(answer, Some(json!({"snapshot_id": "abc"})));

    let refused = asker
        .send(
            ProviderOp::List,
            Method::Delete,
            "playlists/x/items",
            &[],
            None,
            "playlist-modify-private",
        )
        .expect_err("a refusal");

    assert!(matches!(refused, Error::Refused { status: 403, .. }));

    let heard = fake.heard();

    assert_eq!(heard[0].method, "POST");
    assert_eq!(heard[0].body, r#"{"uris":["spotify:track:y"]}"#);
    assert_eq!(heard[1].method, "DELETE");
}

#[test]
fn a_read_never_checks_the_grant_and_a_403_or_404_is_typed() {
    let fake = Fake::serving(|asked, _| {
        Canned::status(if asked.path.ends_with("gone") {
            404
        } else {
            403
        })
    });
    let asker = fake.asker(Tokens::granting(""));

    let forbidden = asker
        .get::<Value>(ProviderOp::Browse, "me/tracks", &[])
        .expect_err("a refusal");
    let missing = asker
        .get::<Value>(ProviderOp::Browse, "albums/gone", &[])
        .expect_err("a miss");

    assert!(matches!(forbidden, Error::Refused { status: 403, .. }));
    assert!(matches!(missing, Error::NotOffered { .. }));
}

#[test]
fn a_429_waits_out_retry_after_and_one_past_the_most_is_turned_away() {
    let waited = Fake::serving(|_, before| {
        if before == 0 {
            Canned::retry_after(429, "1")
        } else {
            Canned::json(r#"{"ok":true}"#)
        }
    });

    let began = std::time::Instant::now();
    let answer: Value = waited
        .asker(Tokens::granting(""))
        .get(ProviderOp::Search, "search", &[])
        .expect("an answer");

    assert_eq!(answer, json!({"ok": true}));
    assert!(began.elapsed() >= std::time::Duration::from_secs(1));
    assert_eq!(waited.heard().len(), 2);

    let far = Fake::serving(|_, _| Canned::retry_after(429, "999"));

    let began = std::time::Instant::now();
    let error = far
        .asker(Tokens::granting(""))
        .get::<Value>(ProviderOp::Search, "search", &[])
        .expect_err("turned away");

    assert!(matches!(error, Error::TurnedAway { code: 429, .. }));
    assert!(began.elapsed() < std::time::Duration::from_secs(1));
    assert_eq!(far.heard().len(), 1);
}

#[test]
fn a_signed_out_or_lapsed_account_asks_nothing_and_an_unreached_one_is_busy() {
    let fake = Fake::serving(|_, _| Canned::json("{}"));

    for unbearing in [Unbearing::SignedOut, Unbearing::Lapsed] {
        let error = fake
            .asker(Tokens::unable(unbearing))
            .get::<Value>(ProviderOp::Browse, "me/tracks", &[])
            .expect_err("no bearing");

        assert!(matches!(error, Error::AuthorizationLapsed { .. }));
    }

    let busy = fake
        .asker(Tokens::unable(Unbearing::Unreached))
        .get::<Value>(ProviderOp::Browse, "me/tracks", &[])
        .expect_err("no bearing");

    assert!(matches!(busy, Error::Busy { .. }));
    assert!(fake.heard().is_empty());

    let source = SourceId::new("spotify").expect("a source");

    assert!(matches!(busy, Error::Busy { provider, .. } if provider == source));
}

#[test]
fn a_read_held_by_a_metered_connection_asks_nothing_and_a_write_still_goes() {
    use resonate_core::{Gate, Meter, Metering};

    let fake = Fake::serving(|_, _| Canned::json("{}"));
    let metering = Metering::new();
    let gate = Gate::new(metering.clone(), true);

    let asker = fake
        .asker(Tokens::granting("playlist-modify-private"))
        .gated(gate.clone());

    metering.report(Meter::Metered);

    let held = asker
        .get::<Value>(ProviderOp::Browse, "me/tracks", &[])
        .expect_err("held by the meter");
    let cover = asker.picture("ab67616d0000b273").expect_err("held too");

    assert!(matches!(
        held,
        Error::Metered {
            op: ProviderOp::Browse,
            ..
        }
    ));
    assert!(matches!(
        cover,
        Error::Metered {
            op: ProviderOp::Cover,
            ..
        }
    ));
    assert!(fake.heard().is_empty());

    asker
        .send(
            ProviderOp::List,
            Method::Put,
            "playlists/x/items",
            &[],
            None,
            "playlist-modify-private",
        )
        .expect("a write the listener asked for is not held");

    gate.shut_while_metered(false);

    asker
        .get::<Value>(ProviderOp::Browse, "me/tracks", &[])
        .expect("read once the gate lets metered reads through");

    assert_eq!(fake.heard().len(), 2);
}
