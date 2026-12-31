use std::{
    io::{Read, Write},
    net::TcpListener,
    sync::Arc,
    thread,
    time::{SystemTime, UNIX_EPOCH},
};

use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
use resonate_apple_music::{
    AppleClient, AppleMusic, AudioFormat, ClientConfig, Codec, ContentKey, KeySource, Result,
    SampleKind, Session, SessionStore,
};
use resonate_providers::{Id, PlaysInPlace, Rating};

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
            let mut buffer = [0u8; 8192];

            let read = stream.read(&mut buffer).expect("a request");
            let text = String::from_utf8_lossy(&buffer[..read]);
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
