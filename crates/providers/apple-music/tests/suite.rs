use std::{
    io::{BufRead, BufReader, Read, Write},
    net::{TcpListener, TcpStream},
    sync::Arc,
    thread,
    time::{SystemTime, UNIX_EPOCH},
};

use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
use resonate_apple_music::{
    AppleClient, AppleMusic, AudioFormat, ClientConfig, Codec, ContentKey, KeySource, Result,
    SampleKind, Session, SessionStore,
};
use resonate_providers::{Id, Named, PlaysInPlace, Rating};

fn whole_request(stream: &mut TcpStream) -> String {
    let mut reader = BufReader::new(stream);
    let mut head = String::new();
    let mut body_length = 0;

    loop {
        let mut line = String::new();

        let read = reader.read_line(&mut line).expect("a request line");

        if let Some((name, value)) = line.split_once(':')
            && name.eq_ignore_ascii_case("content-length")
        {
            body_length = value.trim().parse().expect("a body length");
        }

        head.push_str(&line);

        if read == 0 || line == "\r\n" {
            break;
        }
    }

    let mut body = vec![0; body_length];

    reader.read_exact(&mut body).expect("the whole body");
    head
}

fn serving<F: Fn(&str, &str) -> String + Send + 'static>(
    count: usize,
    handler: F,
) -> (String, thread::JoinHandle<()>) {
    let listener = TcpListener::bind("127.0.0.1:0").expect("a port");
    let address = listener.local_addr().expect("an address");
    let base = format!("http://{address}");
    let serving_base = base.clone();

    let handle = thread::spawn(move || {
        for _ in 0..count {
            let (mut stream, _) = listener.accept().expect("a connection");
            let text = whole_request(&mut stream);
            let path = text
                .lines()
                .next()
                .and_then(|line| line.split_whitespace().nth(1))
                .unwrap_or("/");
            let body = handler(path, &serving_base);

            let _ = write!(
                stream,
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                body.len(),
                body
            );
            let _ = stream.flush();
        }
    });
    (base, handle)
}

fn jwt(exp: u64) -> String {
    let header = URL_SAFE_NO_PAD.encode(r#"{"alg":"none"}"#);
    let payload = URL_SAFE_NO_PAD.encode(format!(r#"{{"exp":{exp}}}"#));
    format!("{header}.{payload}.sig")
}

fn future_expiry() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("after the epoch")
        .as_secs()
        + 86_400
}

struct NoKeys;

impl KeySource for NoKeys {
    fn key(&self, _adam_id: &str, _uri: &str) -> Result<ContentKey> {
        Err(resonate_apple_music::Error::KeySource("no keys".into()))
    }

    fn describe(&self) -> String {
        "no keys".into()
    }
}

#[test]
fn a_session_is_saved_owner_only_and_read_back() {
    let folder = tempfile::tempdir().expect("a folder");
    let store = SessionStore::new(folder.path().join("session.json"));
    let session = Session::new("media-token", jwt(future_expiry()));

    store.save(&session).expect("saved");

    assert_eq!(store.load(), Some(session));

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;

        let mode = std::fs::metadata(store.path())
            .expect("the file")
            .permissions()
            .mode();

        assert_eq!(mode & 0o777, 0o600);
    }

    store.clear().expect("cleared");

    assert_eq!(store.load(), None);
}

#[test]
fn a_refreshed_session_is_kept_only_over_the_one_it_was_refreshed_from() {
    let folder = tempfile::tempdir().expect("a folder");
    let store = SessionStore::new(folder.path().join("session.json"));
    let first = Session::new("media-token", "first");
    let refreshed = Session::new("media-token", "refreshed");
    let another = Session::new("another-token", "another");

    store.save(&first).expect("saved");
    store.refresh(&first, &refreshed).expect("refreshed");

    let over_its_own = store.load();

    store.save(&another).expect("another account");
    store.refresh(&first, &refreshed).expect("passed over");

    let over_another = store.load();

    store.clear().expect("signed out");
    store.refresh(&another, &refreshed).expect("passed over");

    assert_eq!(over_its_own, Some(refreshed));
    assert_eq!(over_another, Some(another));
    assert_eq!(store.load(), None);
}

#[test]
fn the_web_bundle_names_the_developer_token() {
    let token = jwt(future_expiry());
    let written = token.clone();
    let (base, handle) = serving(2, move |path, _| {
        if path == "/" {
            r#"<script src="/assets/index~abc123.js"></script>"#.to_owned()
        } else {
            format!(r#"const token="{written}";"#)
        }
    });
    let client = AppleClient::new(ClientConfig::default())
        .expect("client")
        .with_web_origin(&base);

    client.sign_in().expect("signed in");

    assert_eq!(client.credentials().developer_token, token);

    handle.join().expect("server");
}

#[test]
fn a_lossless_song_resolves_decrypts_and_streams_its_bytes() {
    let (base, handle) = serving(4, |path, base| {
        if path.starts_with("/v1/catalog/us/songs/42") {
            let url = format!("{base}/master.m3u8");
            format!(
                r#"{{"data":[{{"id":"42","attributes":{{"name":"Lossless Song","artistName":"Ada","albumName":"Album","durationInMillis":5000,"extendedAssetUrls":{{"enhancedHls":"{url}"}}}}}}]}}"#
            )
        } else if path == "/master.m3u8" {
            "#EXTM3U\n#EXT-X-MEDIA:TYPE=AUDIO,GROUP-ID=\"audio-alac-stereo-192000-24\",NAME=\"ALAC\"\n#EXT-X-STREAM-INF:BANDWIDTH=6000000,AUDIO=\"audio-alac-stereo-192000-24\"\nmedia.m3u8\n".to_owned()
        } else if path == "/media.m3u8" {
            "#EXTM3U\n#EXTINF:5.0,\nsegment.mp4\n#EXT-X-ENDLIST\n".to_owned()
        } else {
            "clear audio bytes".to_owned()
        }
    });
    let client = AppleClient::new(ClientConfig {
        host: base.clone(),
        ..ClientConfig::default()
    })
    .expect("client");
    let plan = resonate_apple_music::open_stream(
        &client,
        Arc::new(NoKeys),
        "42",
        None,
        AudioFormat::HiRes,
        true,
    )
    .expect("stream plan");

    assert_eq!(plan.quality().codec, Codec::Alac);
    assert_eq!(plan.quality().sample_rate, 192_000);
    assert_eq!(plan.quality().sample_kind, SampleKind::S24);

    let mut reader = plan.open_reader();
    let mut read = Vec::new();

    reader.read_to_end(&mut read).expect("read");

    assert_eq!(read, b"clear audio bytes");

    handle.join().expect("server");
}

#[test]
fn a_search_lists_the_explicit_take_and_a_playlist_as_a_mix() {
    let folder = tempfile::tempdir().expect("a folder");
    let store = SessionStore::new(folder.path().join("session.json"));
    let mut session = Session::new("media-token", jwt(future_expiry()));

    session.storefront = Some("us".to_owned());
    store.save(&session).expect("saved");

    let (base, handle) = serving(1, |_, _| {
        r#"{"results":{"songs":{"data":[
            {"id":"1","attributes":{"name":"Bad Guy","artistName":"Ada","albumName":"Album","durationInMillis":200000,"contentRating":"clean"}},
            {"id":"2","attributes":{"name":"Bad Guy","artistName":"Ada","albumName":"Album","durationInMillis":200000,"contentRating":"explicit"}}
        ]},"playlists":{"data":[
            {"id":"pl.1","attributes":{"name":"Road Trip","curatorName":"Apple Music"}}
        ]}}}"#
            .to_owned()
    });
    let client = AppleClient::new(ClientConfig {
        host: base,
        ..ClientConfig::default()
    })
    .expect("client");
    let music = AppleMusic::with_parts(client, store, Arc::new(NoKeys), AudioFormat::HiRes);

    let found = music.search("Bad Guy").expect("search");

    assert_eq!(found.songs.len(), 1);
    assert_eq!(found.songs[0].id, Id::new("2").expect("id"));
    assert_eq!(found.songs[0].rating, Rating::Explicit);
    assert_eq!(found.mixes.len(), 1);
    assert_eq!(found.mixes[0].name, "Road Trip");

    let _ = handle;
}

fn a_listener_at(base: String, folder: &tempfile::TempDir) -> AppleMusic {
    let store = SessionStore::new(folder.path().join("session.json"));
    let mut session = Session::new("media-token", jwt(future_expiry()));

    session.storefront = Some("us".to_owned());
    store.save(&session).expect("saved");

    let client = AppleClient::new(ClientConfig {
        host: base,
        ..ClientConfig::default()
    })
    .expect("client");

    AppleMusic::with_parts(client, store, Arc::new(NoKeys), AudioFormat::HiRes)
}

#[test]
fn a_station_started_from_a_song_gives_its_next_songs_and_goes_on() {
    let (base, handle) = serving(3, |path, _| {
        if path.starts_with("/v1/me/stations/continuous") {
            r#"{"results":{"station":{"id":"ra.cp-1","type":"stations","attributes":{"name":"One Station","playParams":{"format":"tracks"}}}}}"#
        } else if path.starts_with("/v1/me/stations/next-tracks/ra.cp-1") {
            r#"{"data":[{"id":"2","attributes":{"name":"Two","artistName":"Ada","albumName":"Album","durationInMillis":200000}}],"next":{"href":"/v1/me/stations/next-tracks/ra.cp-1"}}"#
        } else {
            r#"{"data":[{"id":"ra.cp-1","type":"stations","attributes":{"name":"One Station","playParams":{"format":"tracks"}}}]}"#
        }
        .to_owned()
    });
    let folder = tempfile::tempdir().expect("a folder");

    let music = a_listener_at(base, &folder);

    let song = Named::Song(Id::new("1").expect("id"));
    let station = music.station_from(&song).expect("a station");
    let named = Named::Mix(station.id.clone());
    let given = music.mix(&station.id).expect("its songs");

    assert!(music.starts_a_station_from(&song));
    assert_eq!(station.name, "One Station");
    assert!(music.goes_on(&named));
    assert!(!music.keeps(&named));
    assert_eq!(given.songs.len(), 1);
    assert_eq!(given.songs[0].title, "Two");

    let _ = handle;
}

#[test]
fn a_live_channel_is_one_song_that_is_never_kept() {
    let (base, handle) = serving(1, |_, _| {
        r#"{"data":[{"id":"ra.9","type":"stations","attributes":{"name":"Apple Music 1","isLive":true,"playParams":{"format":"stream","hasDrm":true}}}]}"#
            .to_owned()
    });
    let folder = tempfile::tempdir().expect("a folder");

    let music = a_listener_at(base, &folder);

    let channel = music.mix(&Id::new("ra.9").expect("id")).expect("a channel");

    assert_eq!(channel.songs.len(), 1);
    assert_eq!(channel.songs[0].title, "Apple Music 1");
    assert_eq!(channel.songs[0].id, Id::new("ra.9").expect("id"));
    assert_eq!(channel.songs[0].length, None);
    assert!(!music.keeps(&Named::Song(channel.songs[0].id.clone())));

    let _ = handle;
}

#[test]
fn a_radio_nobody_answers_for_is_a_failure_and_half_of_one_is_listed() {
    let folder = tempfile::tempdir().expect("a folder");

    let (silent, unanswered) = serving(2, |_, _| "unreadable".to_owned());
    let (halved, half_answered) = serving(2, |path, _| {
        if path.starts_with("/v1/editorial") {
            "unreadable"
        } else {
            r#"{"data":[{"id":"ra.u-1","type":"stations","attributes":{"name":"Own Station","playParams":{"format":"tracks"}}}]}"#
        }
        .to_owned()
    });

    let refused = a_listener_at(silent, &folder).radio();
    let listed = a_listener_at(halved, &folder)
        .radio()
        .expect("its own stations");

    assert!(refused.is_err());
    assert_eq!(listed.stations.len(), 1);
    assert_eq!(listed.stations[0].name, "Own Station");

    let _ = (unanswered, half_answered);
}
