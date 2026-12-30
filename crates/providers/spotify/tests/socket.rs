use std::{net::SocketAddr, time::Duration};

use resonate_providers::Error;
use resonate_spotify::{
    SpotifyUri,
    soloist::{Command, EntityKind, Event, Mirror, Position, Repeat, Socket, Status},
};

use crate::support::fake_ws::Fake;

const TRACK: &str = "spotify:track:4uLU6hMCjMI75M1A2tKUQC";
const ALBUM: &str = "spotify:album:6eUW0wxWtzkFdaEFsTJto6";
const EPISODE: &str = "spotify:episode:4uLU6hMCjMI75M1A2tKUQC";
const PLAYBACK_STATE: &str = include_str!("fixtures/soloist/playback_state.json");
const QUEUE_CHANGED: &str = include_str!("fixtures/soloist/queue_changed.json");
const AD: &str = include_str!("fixtures/soloist/ad.json");

fn uri(text: &str) -> SpotifyUri {
    SpotifyUri::parse(text).expect("a uri")
}

#[test]
fn every_command_is_written_as_soloists_reference_spells_it() {
    let table = [
        (
            Command::Auth,
            r#"{"type":"command","command":"get_auth_state"}"#,
        ),
        (
            Command::State,
            r#"{"type":"command","command":"get_state"}"#,
        ),
        (
            Command::Queue { limit: 10 },
            r#"{"type":"command","command":"get_queue","limit":10}"#,
        ),
        (
            Command::Play(None),
            r#"{"type":"command","command":"play"}"#,
        ),
        (
            Command::Play(Some(uri(ALBUM))),
            &format!(r#"{{"type":"command","command":"play","uri":"{ALBUM}"}}"#),
        ),
        (Command::Pause, r#"{"type":"command","command":"pause"}"#),
        (Command::Next, r#"{"type":"command","command":"skip_next"}"#),
        (
            Command::Previous,
            r#"{"type":"command","command":"skip_prev"}"#,
        ),
        (
            Command::Seek(Duration::from_secs(30)),
            r#"{"type":"command","command":"seek","position_ms":30000}"#,
        ),
        (
            Command::Volume(40),
            r#"{"type":"command","command":"set_volume","volume":40}"#,
        ),
        (
            Command::Shuffle(true),
            r#"{"type":"command","command":"set_shuffle","enabled":true}"#,
        ),
        (
            Command::RepeatContext(false),
            r#"{"type":"command","command":"set_repeat_context","enabled":false}"#,
        ),
        (
            Command::RepeatTrack(true),
            r#"{"type":"command","command":"set_repeat_track","enabled":true}"#,
        ),
        (
            Command::enqueue(uri(TRACK)).expect("a track queues"),
            &format!(r#"{{"type":"command","command":"add_to_queue","uri":"{TRACK}"}}"#),
        ),
        (
            Command::Activate,
            r#"{"type":"command","command":"activate"}"#,
        ),
        (
            Command::Deactivate,
            r#"{"type":"command","command":"deactivate"}"#,
        ),
    ];

    for (command, written) in table {
        assert_eq!(command.json(), written, "{command:?}");
    }
}

#[test]
fn an_episode_or_album_cannot_be_put_in_soloists_queue() {
    assert!(Command::enqueue(uri(EPISODE)).is_none());
    assert!(Command::enqueue(uri(ALBUM)).is_none());
    assert!(Command::enqueue(uri(TRACK)).is_some());
}

#[test]
fn a_playback_state_is_read_whole_into_the_mirror() {
    let event = Event::read(PLAYBACK_STATE).expect("an event");
    let mut mirror = Mirror::default();

    mirror.apply(event, 1000);

    let item = mirror.item.as_ref().expect("an item");

    assert_eq!(mirror.status, Status::Playing);
    assert!(mirror.active);
    assert_eq!(mirror.volume, 64);
    assert!(mirror.shuffle);
    assert_eq!(mirror.repeat, Repeat::Context);
    assert_eq!(item.uri, Some(uri(TRACK)));
    assert_eq!(item.kind, EntityKind::Track);
    assert_eq!(item.name.as_deref(), Some("Never Gonna Give You Up"));
    assert_eq!(item.creators, ["Rick Astley"]);
    assert_eq!(item.parent.as_deref(), Some("Whenever You Need Somebody"));
    assert_eq!(item.length, Some(Duration::from_secs(213)));
    assert_eq!(
        item.cover.as_deref(),
        Some("https://example.invalid/large.jpg")
    );
    assert_eq!(
        mirror.context.as_ref().map(|c| c.kind),
        Some(EntityKind::Other)
    );
    assert!(mirror.seekable());

    let position = mirror.position.expect("a position");

    assert_eq!(position.now(1000), Duration::from_secs(30));

    let queue = Event::read(QUEUE_CHANGED).expect("an event");

    mirror.apply(queue, 1000);

    assert_eq!(mirror.upcoming.len(), 2);
}

#[test]
fn an_item_with_no_decorations_is_still_an_item_and_an_ad_is_neither_seekable_nor_skippable() {
    let Some(Event::Track(Some(item))) = Event::read(AD) else {
        panic!("a track change");
    };

    assert_eq!(item.uri, None);
    assert_eq!(item.kind, EntityKind::Ad);
    assert_eq!(item.name, None);
    assert!(item.creators.is_empty());

    let mut mirror = Mirror::default();

    assert!(!mirror.seekable());
    assert!(mirror.skippable());

    mirror.apply(Event::Track(Some(item)), 1000);

    assert!(!mirror.seekable());
    assert!(!mirror.skippable());
}

#[test]
fn nothing_malformed_panics_the_reader() {
    for text in [
        "{}",
        "[]",
        "null",
        "not json",
        r#"{"type":"playback_state","item":7,"position":"x","volume":"loud","options":null}"#,
        r#"{"type":"track_changed","item":{"uri":5,"entity_type":null,"decorations":[]}}"#,
        r#"{"type":"track_changed","item":{"uri":"spotify:nonsense","entity_type":"track"}}"#,
        r#"{"type":"queue_changed","upcoming":[1,{"item":null}]}"#,
    ] {
        let _ = Event::read(text);
    }

    let Some(Event::Track(Some(item))) = Event::read(
        r#"{"type":"track_changed","item":{"uri":"spotify:nonsense","entity_type":"unknown"}}"#,
    ) else {
        panic!("a track change");
    };

    assert_eq!(item.uri, None);
    assert_eq!(item.kind, EntityKind::Other);
}

#[test]
fn the_position_plays_on_from_its_stamp_at_its_speed_and_stops_at_the_length() {
    let moving = Position {
        at: Duration::from_secs(10),
        stamped_ms: 1000,
        speed: 1.0,
        length: Some(Duration::from_secs(15)),
    };

    assert_eq!(moving.now(1000), Duration::from_secs(10));
    assert_eq!(moving.now(3000), Duration::from_secs(12));
    assert_eq!(moving.now(500), Duration::from_secs(10));
    assert_eq!(moving.now(60_000), Duration::from_secs(15));

    let halved = Position {
        speed: 0.5,
        ..moving
    };

    assert_eq!(halved.now(3000), Duration::from_secs(11));

    let paused = Position {
        speed: 0.0,
        ..moving
    };

    assert_eq!(paused.now(9000), Duration::from_secs(10));

    let unbounded = Position {
        length: None,
        ..moving
    };

    assert_eq!(unbounded.now(101_000), Duration::from_secs(110));
}

#[test]
fn an_event_of_a_type_a_later_build_adds_is_passed_over() {
    assert!(Event::read(r#"{"type":"lyrics_changed","lines":[]}"#).is_none());
    assert!(matches!(
        Event::read(r#"{"type":"command_result","command":"pause"}"#),
        Some(Event::Accepted)
    ));
    assert!(matches!(
        Event::read(r#"{"type":"error","message":"no device"}"#),
        Some(Event::Refused)
    ));
}

#[test]
fn a_socket_to_any_address_but_loopback_is_never_opened() {
    for ip in ["192.0.2.1", "10.0.0.1", "8.8.8.8"] {
        let addr = SocketAddr::new(ip.parse().expect("an ip"), 9);

        let refused = Socket::connect(addr, Duration::from_millis(200));

        assert!(matches!(refused, Err(Error::Untrusted { .. })), "{ip}");
    }
}

#[test]
fn commands_reach_a_live_socket_and_events_come_back_in_order() {
    let fake = Fake::playing(vec![
        r#"{"type":"auth_state","logged_in":true,"is_active":false}"#.to_owned(),
        r#"{"type":"volume_changed","volume":33}"#.to_owned(),
        r#"{"type":"playback_changed","status":"paused"}"#.to_owned(),
    ]);
    let mut socket = Socket::connect(fake.addr(), Duration::from_secs(5)).expect("a socket");

    socket.send(&Command::Pause).expect("sent");
    socket.send(&Command::Volume(33)).expect("sent");

    let mut events = Vec::new();

    while events.len() < 3 {
        events.push(
            socket
                .next(Duration::from_secs(5))
                .expect("a read")
                .expect("an event"),
        );
    }

    assert!(matches!(
        events[0],
        Event::Auth {
            logged_in: true,
            ..
        }
    ));
    assert!(matches!(events[1], Event::Volume(Some(33))));
    assert!(matches!(events[2], Event::Status(Status::Paused)));

    assert_eq!(
        fake.frames_after(2),
        [Command::Pause.json(), Command::Volume(33).json()]
    );

    let quiet = socket.next(Duration::from_millis(50)).expect("a read");

    assert!(quiet.is_none());
}

#[test]
fn a_socket_the_other_end_closed_is_an_error() {
    let fake = Fake::closing(vec![r#"{"type":"volume_changed","volume":5}"#.to_owned()]);
    let mut socket = Socket::connect(fake.addr(), Duration::from_secs(5)).expect("a socket");

    let first = socket.next(Duration::from_secs(5)).expect("a read");
    let second = socket.next(Duration::from_secs(5));

    assert!(matches!(first, Some(Event::Volume(Some(5)))));
    assert!(matches!(second, Err(Error::Io { .. })));
}

#[test]
fn an_item_whose_names_arrive_empty_names_nothing_and_lists_no_creator() {
    let text = r#"{"type":"track_changed","item":{"uri":"spotify:track:4uLU6hMCjMI75M1A2tKUQC","entity_type":"track","decorations":{"identity":{"name":""},"creators":[{"entity":{"decorations":{"identity":{"name":"  "}}}},{"entity":{"decorations":{"identity":{"name":"Real"}}}}],"parent":{"entity":{"decorations":{"identity":{"name":""}}}},"visual_identity":{"cover":[{"url":"","size":"large"}]}}}}"#;

    let Some(Event::Track(Some(item))) = Event::read(text) else {
        panic!("a track change");
    };

    assert_eq!(item.name, None);
    assert_eq!(item.creators, ["Real"]);
    assert_eq!(item.parent, None);
    assert_eq!(item.cover, None);
}

#[test]
fn a_cover_of_named_sizes_is_chosen_in_the_documented_order() {
    let text = r#"{"type":"track_changed","item":{"entity_type":"track","decorations":{"visual_identity":{"cover":[{"url":"s","size":"small"},{"url":"d","size":"default"},{"url":"x","size":"xlarge"}]}}}}"#;

    let Some(Event::Track(Some(item))) = Event::read(text) else {
        panic!("a track change");
    };

    assert_eq!(item.cover.as_deref(), Some("x"));
}

#[test]
fn a_position_whose_speed_is_absurd_or_not_a_number_never_panics_and_does_not_run_away() {
    let base = Position {
        at: Duration::from_secs(1),
        stamped_ms: 0,
        speed: 1.0,
        length: None,
    };

    for speed in [f32::MAX, f32::INFINITY, f32::NAN, -3.0, 1e30] {
        let position = Position { speed, ..base };
        let _ = position.now(u64::MAX);

        assert!(position.now(10_000) <= Duration::from_secs(41), "{speed}");
    }

    let read = Event::read(
        r#"{"type":"position_sync","position":{"position_ms":5,"timestamp_ms":0,"speed":1e300}}"#,
    );
    let Some(Event::Position(position)) = read else {
        panic!("a position");
    };

    assert!(position.speed <= 4.0);
}

#[test]
fn a_position_with_no_stamp_stays_where_it_was_told() {
    let read =
        Event::read(r#"{"type":"position_sync","position":{"position_ms":7000,"speed":1.0}}"#);
    let Some(Event::Position(position)) = read else {
        panic!("a position");
    };

    assert_eq!(position.now(9_000_000), Duration::from_secs(7));
}

#[test]
fn a_new_track_starts_from_nought_until_soloist_says_otherwise() {
    let mut mirror = Mirror::default();

    mirror.apply(Event::read(PLAYBACK_STATE).expect("an event"), 1000);

    assert_eq!(
        mirror.position.expect("a position").now(31_000),
        Duration::from_secs(60)
    );

    let next = Event::read(AD).expect("an event");

    mirror.apply(next, 40_000);

    assert_eq!(
        mirror.position.expect("a position").now(50_000),
        Duration::ZERO
    );
}

#[test]
fn a_paused_position_stays_where_it_paused() {
    let mut mirror = Mirror::default();

    mirror.apply(Event::read(PLAYBACK_STATE).expect("an event"), 1000);

    mirror.apply(Event::Status(Status::Paused), 11_000);

    let position = mirror.position.expect("a position");

    assert_eq!(position.now(11_000), Duration::from_secs(40));
    assert_eq!(position.now(99_000), Duration::from_secs(40));
}
