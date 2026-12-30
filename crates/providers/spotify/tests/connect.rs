#![cfg(unix)]

use std::{
    fs,
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
    thread,
    time::{Duration, Instant},
};

use resonate_providers::{Error, Id, Named, PlaysInPlace, ProviderOp};
use resonate_spotify::{
    Connect, Key, Spotify,
    soloist::{Launch, Quality, Repeat, Running, Soloist, SoloistKey, Timings},
};
use serde_json::{Value, json};

use crate::support::{
    api::{Asked, Canned, Fake as Api, Tokens},
    fake_ws::Fake as Socket,
    soloist::FakeSoloist,
};

const DEVICE: &str = "Resonate Test";
const MODIFY: &str = "user-modify-playback-state";
const LOGGED_IN: &str = r#"{"type":"auth_state","logged_in":true,"is_active":false}"#;
const AD: &str = include_str!("fixtures/soloist/ad.json");
const PLAYING: &str = r#"{"type":"playback_changed","status":"playing"}"#;
const WITHIN: Duration = Duration::from_secs(8);
const ALBUM: &str = "1DFixLWuPkv3KT3TnV35m3";
const THIRD_SONG: &str = "4uLU6hMCjMI75M1A2tKUQC";
const SHOW: &str = "5CfCWKI5pZ28U0uOzXkDHe";
const EPISODE: &str = "512ojhOuo1ktJprKbVcKyQ";

struct Rig {
    connect: Arc<Connect>,
    soloist: Soloist,
    server: Socket,
    api: Api,
    folder: PathBuf,
}

impl Drop for Rig {
    fn drop(&mut self) {
        self.soloist.stopped();

        let _ = fs::remove_dir_all(&self.folder);
    }
}

fn scratch(name: &str) -> PathBuf {
    let folder =
        std::env::temp_dir().join(format!("resonate-connect-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&folder);

    fs::create_dir_all(&folder).expect("a scratch folder");
    folder
}

fn launch(fake: &FakeSoloist, data: &Path) -> Launch {
    Launch {
        program: fake.program.clone(),
        key: SoloistKey::new("not-a-real-key"),
        device: DEVICE.to_owned(),
        data: data.to_owned(),
        cache: data.join("cache"),
        output: None,
        quality: Quality::Lossless,
        normalise: true,
    }
}

fn until(what: &str, mut holds: impl FnMut() -> bool) {
    let began = Instant::now();

    while !holds() {
        assert!(began.elapsed() < WITHIN, "waited too long for {what}");

        thread::sleep(Duration::from_millis(10));
    }
}

fn devices(listed: &[(&str, &str)]) -> Canned {
    let devices: Vec<Value> = listed
        .iter()
        .map(|(id, name)| json!({"id": id, "name": name}))
        .collect();
    Canned::json(&json!({"devices": devices}).to_string())
}

fn ready_with(
    name: &str,
    scopes: &'static str,
    answering: impl Fn(&Asked, usize) -> Canned + Send + Sync + 'static,
) -> (Rig, Arc<Tokens>) {
    let folder = scratch(name);
    let data = folder.join("data");

    fs::create_dir_all(&data).expect("a data folder");

    let server = Socket::open();
    let fake = FakeSoloist::lingering(&folder, &data).writing_its_port(server.addr().port(), 20);
    let timings = Timings {
        ended_within: Duration::from_millis(300),
        port_written_within: Duration::from_secs(4),
        restarted_after: Duration::from_millis(40),
        ..Timings::default()
    };

    let soloist = Soloist::started_with(launch(&fake, &data), timings).expect("started");

    until("the socket", || soloist.running() == Running::Pairing);
    server.say(LOGGED_IN);
    until("pairing", || soloist.running() == Running::Ready);

    let api = Api::serving(answering);
    let tokens = Tokens::granting(scopes);

    let connect = Connect::new(soloist.clone(), tokens.clone(), api.endpoints());

    (
        Rig {
            connect,
            soloist,
            server,
            api,
            folder,
        },
        tokens,
    )
}

fn ready(name: &str, answering: impl Fn(&Asked, usize) -> Canned + Send + Sync + 'static) -> Rig {
    ready_with(name, MODIFY, answering).0
}

fn listing_one_device(asked: &Asked, _: usize) -> Canned {
    match asked.path.as_str() {
        "/v1/me/player/devices" => devices(&[("other", "Kitchen"), ("dev1", DEVICE)]),
        _ => Canned::status(204),
    }
}

fn commands_said(rig: &Rig, wanted: usize) -> Vec<String> {
    let began = Instant::now();

    loop {
        let said: Vec<String> = rig
            .server
            .frames_after(0)
            .into_iter()
            .filter(|frame| {
                !frame.contains("get_state")
                    && !frame.contains("get_auth_state")
                    && !frame.contains("get_queue")
            })
            .collect();

        if said.len() >= wanted || began.elapsed() > WITHIN {
            return said;
        }

        thread::sleep(Duration::from_millis(10));
    }
}

fn named_song(id: &str) -> Named {
    Named::Song(Id::new(id).expect("an id"))
}

fn id(text: &str) -> Id {
    Id::new(text).expect("an id")
}

fn put_of(rig: &Rig) -> Vec<Asked> {
    rig.api
        .heard()
        .into_iter()
        .filter(|asked| asked.method == "PUT")
        .collect()
}

#[test]
fn a_song_alone_is_played_by_soloist_itself() {
    let rig = ready("alone", listing_one_device);

    rig.connect
        .play(&named_song(THIRD_SONG), None)
        .expect("played");

    let said = commands_said(&rig, 1);

    assert_eq!(
        said,
        [format!(
            r#"{{"type":"command","command":"play","uri":"spotify:track:{THIRD_SONG}"}}"#
        )]
    );
    assert!(rig.api.heard().is_empty());
}

#[test]
fn an_album_from_its_third_song_is_played_on_this_device_with_an_offset() {
    let rig = ready("offset", listing_one_device);

    rig.connect
        .play(&Named::Album(id(ALBUM)), Some(&id(THIRD_SONG)))
        .expect("played");

    let puts = put_of(&rig);

    assert_eq!(puts.len(), 1);
    assert_eq!(puts[0].path, "/v1/me/player/play");
    assert_eq!(puts[0].query, "device_id=dev1");
    assert_eq!(
        serde_json::from_str::<Value>(&puts[0].body).expect("a body"),
        json!({
            "context_uri": format!("spotify:album:{ALBUM}"),
            "offset": {"uri": format!("spotify:track:{THIRD_SONG}")},
        })
    );
}

fn with_resume(resume: Value) -> impl Fn(&Asked, usize) -> Canned + Send + Sync + 'static {
    move |asked, _| {
        if asked.path == format!("/v1/episodes/{EPISODE}") {
            return Canned::json(&json!({"id": EPISODE, "resume_point": resume}).to_string());
        }
        listing_one_device(asked, 0)
    }
}

#[test]
fn a_half_heard_episode_starts_where_the_listener_left_it() {
    let rig = ready(
        "resume",
        with_resume(json!({"fully_played": false, "resume_position_ms": 123_456})),
    );

    rig.connect
        .play(
            &Named::Album(id(&format!("show:{SHOW}"))),
            Some(&id(&format!("episode:{EPISODE}"))),
        )
        .expect("played");

    let body: Value = serde_json::from_str(&put_of(&rig)[0].body).expect("a body");

    assert_eq!(
        body,
        json!({
            "context_uri": format!("spotify:show:{SHOW}"),
            "offset": {"uri": format!("spotify:episode:{EPISODE}")},
            "position_ms": 123_456,
        })
    );
}

#[test]
fn a_fully_heard_episode_or_one_with_no_resume_point_starts_from_its_beginning() {
    for resume in [
        json!({"fully_played": true, "resume_position_ms": 99}),
        Value::Null,
    ] {
        let rig = ready("heard", with_resume(resume));

        rig.connect
            .play(
                &Named::Album(id(&format!("show:{SHOW}"))),
                Some(&id(&format!("episode:{EPISODE}"))),
            )
            .expect("played");

        let body: Value = serde_json::from_str(&put_of(&rig)[0].body).expect("a body");

        assert!(body.get("position_ms").is_none(), "{body}");
    }
}

#[test]
fn a_shelf_plays_its_first_song_and_queues_the_rest_up_to_fifty() {
    let tracks: Vec<Value> = (0..60)
        .map(|n| json!({"id": format!("{n:022}"), "name": "Song", "artists": [{"name": "Ada"}]}))
        .collect();
    let answered = json!({"items": tracks, "next": null}).to_string();

    let (rig, tokens) = ready_with(
        "shelf",
        "user-modify-playback-state user-top-read",
        move |asked, _| match asked.path.as_str() {
            "/v1/me/top/tracks" => Canned::json(&answered),
            other => listing_one_device(asked, other.len()),
        },
    );

    let spotify = Spotify::at(tokens, rig.api.endpoints(), Some(Arc::clone(&rig.connect)));

    spotify
        .played(&Named::Mix(id("top:short")), None)
        .expect("played");

    assert!(spotify.plays_away());

    let said = commands_said(&rig, 51);

    assert_eq!(said.len(), 51, "{said:?}");
    assert_eq!(
        said[0],
        format!(
            r#"{{"type":"command","command":"play","uri":"spotify:track:{:022}"}}"#,
            0
        )
    );
    assert_eq!(
        said[50],
        format!(
            r#"{{"type":"command","command":"add_to_queue","uri":"spotify:track:{:022}"}}"#,
            50
        )
    );
    assert!(said[1..].iter().all(|frame| frame.contains("add_to_queue")));
}

#[test]
fn an_episode_is_queued_through_the_web_api_and_a_track_through_soloist() {
    let rig = ready("queued", listing_one_device);

    rig.connect
        .enqueue(&id(&format!("episode:{EPISODE}")))
        .expect("queued");
    rig.connect.enqueue(&id(THIRD_SONG)).expect("queued");

    let posts: Vec<Asked> = rig
        .api
        .heard()
        .into_iter()
        .filter(|asked| asked.method == "POST")
        .collect();

    assert_eq!(posts.len(), 1);
    assert_eq!(posts[0].path, "/v1/me/player/queue");
    assert!(
        posts[0].query.contains("device_id=dev1"),
        "{}",
        posts[0].query
    );
    assert!(
        posts[0]
            .query
            .replace("%3A", ":")
            .contains(&format!("uri=spotify:episode:{EPISODE}")),
        "{}",
        posts[0].query
    );
    assert_eq!(
        commands_said(&rig, 1),
        [format!(
            r#"{{"type":"command","command":"add_to_queue","uri":"spotify:track:{THIRD_SONG}"}}"#
        )]
    );
}

#[test]
fn repeating_one_song_turns_context_repeat_off_first() {
    let rig = ready("repeat", listing_one_device);

    rig.connect.press(Key::Repeat(Repeat::Track)).expect("sent");
    rig.connect.press(Key::Repeat(Repeat::Off)).expect("sent");

    let said = commands_said(&rig, 4);

    assert_eq!(
        said,
        [
            r#"{"type":"command","command":"set_repeat_context","enabled":false}"#,
            r#"{"type":"command","command":"set_repeat_track","enabled":true}"#,
            r#"{"type":"command","command":"set_repeat_context","enabled":false}"#,
            r#"{"type":"command","command":"set_repeat_track","enabled":false}"#,
        ]
    );
}

#[test]
fn a_device_spotify_does_not_list_is_one_not_paired_yet() {
    let rig = ready("unlisted", |_, _| devices(&[("other", "Kitchen")]));

    let played = rig
        .connect
        .play(&Named::Album(id(ALBUM)), Some(&id(THIRD_SONG)));

    assert!(matches!(played, Err(Error::NotPaired { .. })), "{played:?}");
    assert!(put_of(&rig).is_empty());
}

#[test]
fn a_play_route_that_forgets_the_device_asks_for_the_devices_once_more() {
    let listed = Arc::new(AtomicUsize::new(0));
    let counting = Arc::clone(&listed);

    let rig = ready("forgotten", move |asked, _| match asked.path.as_str() {
        "/v1/me/player/devices" if counting.fetch_add(1, Ordering::SeqCst) == 0 => {
            devices(&[("dev1", DEVICE)])
        }

        "/v1/me/player/devices" => devices(&[("dev2", DEVICE)]),
        _ if asked.query.contains("dev1") => Canned::status(404),
        _ => Canned::status(204),
    });

    rig.connect
        .play(&Named::Album(id(ALBUM)), Some(&id(THIRD_SONG)))
        .expect("played");

    let queries: Vec<String> = put_of(&rig).into_iter().map(|put| put.query).collect();

    assert_eq!(queries, ["device_id=dev1", "device_id=dev2"]);
    assert_eq!(rig.connect.device_id().expect("cached"), "dev2");
    assert_eq!(listed.load(Ordering::SeqCst), 2);
}

#[test]
fn a_write_without_the_scope_is_refused_before_anything_is_asked() {
    let (rig, _) = ready_with("withheld", "", listing_one_device);

    let played = rig
        .connect
        .play(&Named::Album(id(ALBUM)), Some(&id(THIRD_SONG)));

    assert!(
        matches!(
            played,
            Err(Error::NotGranted {
                op: ProviderOp::Playback,
                scope: MODIFY,
                ..
            })
        ),
        "{played:?}"
    );
    assert!(rig.api.heard().is_empty());

    let from_an_episode = rig.connect.play(
        &Named::Album(id(&format!("show:{SHOW}"))),
        Some(&id(&format!("episode:{EPISODE}"))),
    );

    assert!(
        matches!(from_an_episode, Err(Error::NotGranted { .. })),
        "{from_an_episode:?}"
    );
    assert!(rig.api.heard().is_empty());
}

#[test]
fn no_seek_or_skip_is_sent_while_an_advert_plays() {
    let rig = ready("advert", listing_one_device);

    rig.server.say(AD);
    until("the advert", || !rig.connect.mirror().skippable());

    for key in [Key::Seek(Duration::from_secs(30)), Key::Next, Key::Previous] {
        let pressed = rig.connect.press(key);

        assert!(
            matches!(
                pressed,
                Err(Error::NotOffered {
                    op: ProviderOp::Control,
                    ..
                })
            ),
            "{pressed:?}"
        );
    }

    rig.connect.press(Key::Volume(30)).expect("sent");

    let said = commands_said(&rig, 1);

    assert_eq!(
        said,
        [r#"{"type":"command","command":"set_volume","volume":30}"#]
    );
}

#[test]
fn toggling_plays_a_silent_player_and_pauses_a_playing_one() {
    let rig = ready("toggle", listing_one_device);

    rig.connect.press(Key::Toggle).expect("sent");
    rig.server.say(PLAYING);
    until("playing", || {
        rig.connect.mirror().status == resonate_spotify::soloist::Status::Playing
    });
    rig.connect.press(Key::Toggle).expect("sent");

    assert_eq!(
        commands_said(&rig, 2),
        [
            r#"{"type":"command","command":"play"}"#,
            r#"{"type":"command","command":"pause"}"#,
        ]
    );
}

#[test]
fn a_pause_is_always_a_pause_whatever_the_mirror_says() {
    let rig = ready("pause", listing_one_device);

    rig.connect.press(Key::Pause).expect("sent");
    rig.server.say(PLAYING);
    until("playing", || {
        rig.connect.mirror().status == resonate_spotify::soloist::Status::Playing
    });
    rig.connect.press(Key::Pause).expect("sent");

    assert_eq!(
        commands_said(&rig, 2),
        [
            r#"{"type":"command","command":"pause"}"#,
            r#"{"type":"command","command":"pause"}"#,
        ]
    );
}

#[test]
fn an_artist_plays_its_first_album() {
    let rig = ready("artist", |asked, _| match asked.path.as_str() {
        "/v1/artists/6sFIWsNpZYqfjUpaCgueju/albums" => {
            Canned::json(&json!({"items": [{"id": ALBUM, "name": "Low Tide"}]}).to_string())
        }

        _ => Canned::status(204),
    });

    rig.connect
        .play(&Named::Artist(id("6sFIWsNpZYqfjUpaCgueju")), None)
        .expect("played");

    assert_eq!(
        commands_said(&rig, 1),
        [format!(
            r#"{{"type":"command","command":"play","uri":"spotify:album:{ALBUM}"}}"#
        )]
    );
}

#[test]
fn a_shelf_whose_queueing_fails_midway_still_plays_its_first_song_and_answers_ok() {
    let rig = ready("midway", |asked, _| match asked.method.as_str() {
        "POST" => Canned::status(500),
        _ => listing_one_device(asked, 0),
    });

    let songs = [
        id(THIRD_SONG),
        id(&format!("episode:{EPISODE}")),
        id(&format!("{:022}", 7)),
    ];

    rig.connect.play_songs(&songs).expect("answered ok");
    thread::sleep(Duration::from_millis(200));

    assert_eq!(
        commands_said(&rig, 1),
        [format!(
            r#"{{"type":"command","command":"play","uri":"spotify:track:{THIRD_SONG}"}}"#
        )]
    );
}

#[test]
fn a_shelf_asked_to_start_from_a_song_it_does_not_hold_plays_nothing() {
    let tracks = json!({
        "items": [{"id": format!("{:022}", 1), "name": "Song", "artists": [{"name": "Ada"}]}],
        "next": null
    })
    .to_string();

    let (rig, tokens) = ready_with(
        "absent",
        "user-modify-playback-state user-top-read",
        move |asked, _| match asked.path.as_str() {
            "/v1/me/top/tracks" => Canned::json(&tracks),
            _ => listing_one_device(asked, 0),
        },
    );

    let spotify = Spotify::at(tokens, rig.api.endpoints(), Some(Arc::clone(&rig.connect)));

    let played = spotify.played(&Named::Mix(id("top:short")), Some(&id(THIRD_SONG)));

    thread::sleep(Duration::from_millis(200));

    assert!(
        matches!(
            played,
            Err(Error::NotOffered {
                op: ProviderOp::Control,
                ..
            })
        ),
        "{played:?}"
    );
    assert!(commands_said(&rig, 0).is_empty());
}
