use std::{
    io::{BufRead, BufReader, Read as _, Seek as _, SeekFrom, Write as _},
    net::{TcpListener, TcpStream},
    sync::Arc,
    thread,
    time::Duration,
};

use parking_lot::Mutex;
use resonate_providers::{Error, ProviderOp, WhyAway};
use resonate_torbox::{Id, Named, Patience, PlaysInPlace as _, Torbox};

const KEY: &str = "key-1";
const AUDIO: &[u8] = b"fLaC and the rest of the file";
const LINKED: &str = "/dld/a-song";
const NOTHING_HERE: &str =
    r#"{"success": true, "error": "ITEM_NOT_FOUND", "detail": "None.", "data": null}"#;

#[derive(Clone, Debug)]
struct Asked {
    path: String,
    query: Vec<(String, String)>,
    authorization: Option<String>,
    range: Option<usize>,
}

impl Asked {
    fn parameter(&self, name: &str) -> Option<&str> {
        self.query
            .iter()
            .find(|(key, _)| key == name)
            .map(|(_, value)| value.as_str())
    }
}

struct Canned {
    status: u16,
    headers: Vec<(&'static str, String)>,
    body: Vec<u8>,
}

impl Canned {
    fn json(status: u16, body: impl Into<String>) -> Self {
        Self {
            status,
            headers: vec![("Content-Type", "application/json".to_owned())],
            body: body.into().into_bytes(),
        }
    }

    fn data(data: &str) -> Self {
        Self::json(
            200,
            format!(r#"{{"success": true, "error": null, "detail": "Done.", "data": {data}}}"#),
        )
    }

    fn refusal(status: u16, code: &str) -> Self {
        Self::json(
            status,
            format!(r#"{{"success": false, "error": "{code}", "detail": "No.", "data": null}}"#),
        )
    }

    fn audio(range: Option<usize>) -> Self {
        let from = range.unwrap_or(0);
        let mut headers = vec![("Content-Type", "audio/flac".to_owned())];

        if range.is_some() {
            headers.push((
                "Content-Range",
                format!("bytes {from}-{}/{}", AUDIO.len() - 1, AUDIO.len()),
            ));
        }
        Self {
            status: if range.is_some() { 206 } else { 200 },
            headers,
            body: AUDIO[from..].to_vec(),
        }
    }
}

struct Fake {
    url: String,
    heard: Arc<Mutex<Vec<Asked>>>,
}

impl Fake {
    fn serving(answering: impl Fn(&Asked, &str) -> Canned + Send + 'static) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").expect("a local port");
        let url = format!("http://{}", listener.local_addr().expect("a bound address"));
        let heard = Arc::new(Mutex::new(Vec::new()));
        let noted = Arc::clone(&heard);
        let own = url.clone();

        thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                answer(stream, &noted, |asked| answering(asked, &own));
            }
        });
        Self { url, heard }
    }

    fn torbox(&self) -> Torbox {
        Torbox::at(&self.url, KEY).waiting(Patience {
            longest_retry_after: Duration::from_millis(20),
            ..Patience::default()
        })
    }

    fn heard_at(&self, path: &str) -> Vec<Asked> {
        self.heard
            .lock()
            .iter()
            .filter(|asked| asked.path == path)
            .cloned()
            .collect()
    }
}

fn answer(stream: TcpStream, heard: &Mutex<Vec<Asked>>, answering: impl Fn(&Asked) -> Canned) {
    let mut reader = BufReader::new(stream);
    let mut request_line = String::new();

    if reader.read_line(&mut request_line).is_err() {
        return;
    }

    let target = request_line.split(' ').nth(1).unwrap_or_default();
    let (path, query) = target.split_once('?').unwrap_or((target, ""));

    let mut asked = Asked {
        path: path.to_owned(),
        query: query
            .split('&')
            .filter_map(|pair| pair.split_once('='))
            .map(|(name, value)| (name.to_owned(), value.to_owned()))
            .collect(),
        authorization: None,
        range: None,
    };

    loop {
        let mut header = String::new();

        if reader.read_line(&mut header).is_err() || header.trim().is_empty() {
            break;
        }

        let Some((name, value)) = header.split_once(':') else {
            continue;
        };
        match name.to_ascii_lowercase().as_str() {
            "authorization" => asked.authorization = Some(value.trim().to_owned()),

            "range" => {
                asked.range = value
                    .trim()
                    .strip_prefix("bytes=")
                    .and_then(|range| range.trim_end_matches('-').parse().ok());
            }

            _ => {}
        }
    }

    let canned = answering(&asked);

    heard.lock().push(asked);

    let mut written = format!(
        "HTTP/1.1 {} Canned\r\nContent-Length: {}\r\nConnection: close\r\n",
        canned.status,
        canned.body.len()
    );

    for (name, value) in &canned.headers {
        written.push_str(&format!("{name}: {value}\r\n"));
    }

    written.push_str("\r\n");

    let mut stream = reader.into_inner();

    let _ = stream.write_all(written.as_bytes());
    let _ = stream.write_all(&canned.body);
}

fn album(id: u64) -> String {
    format!(
        r#"{{"id": {id}, "name": "Example Band - Slow Water {id}", "download_present": true,
            "files": [
                {{"id": 1, "name": "Slow Water/02 - Second.flac"}},
                {{"id": 0, "name": "Slow Water/01 - First.flac"}},
                {{"id": 2, "name": "Slow Water/cover.jpg"}}
            ]}}"#
    )
}

fn account(asked: &Asked, own: &str) -> Canned {
    match asked.path.as_str() {
        "/v1/api/torrents/mylist" => Canned::data(&format!("[{}, {{\"id\": \"odd\"}}]", album(7))),

        "/v1/api/webdl/mylist" => Canned::data(
            r#"[{"id": 7, "name": "one.mp3", "files": [{"id": 0, "name": "one.mp3"}]}]"#,
        ),

        "/v1/api/torrents/myitem" if asked.parameter("id") == Some("7") => Canned::data(&album(7)),

        "/v1/api/torrents/requestdl" => Canned::data(&format!(r#""{own}{LINKED}?token=once""#)),
        LINKED => Canned::audio(asked.range),
        _ => Canned::json(404, NOTHING_HERE),
    }
}

fn id(id: &str) -> Id {
    Id::new(id).expect("an id")
}

#[test]
fn what_the_account_holds_is_listed_as_albums_and_a_shelf_with_nothing_is_empty() {
    let fake = Fake::serving(account);

    let found = fake.torbox().first_page().expect("a first page");
    let listed: Vec<(&str, &str)> = found
        .albums
        .iter()
        .map(|album| (album.id.as_str(), album.name.as_str()))
        .collect();

    assert_eq!(
        listed,
        [
            ("torrents-7", "Example Band - Slow Water 7"),
            ("webdl-7", "one.mp3"),
        ]
    );
    assert_eq!(fake.heard_at("/v1/api/usenet/mylist").len(), 1);

    for asked in fake.heard.lock().iter() {
        assert_eq!(asked.authorization.as_deref(), Some("Bearer key-1"));
        assert_eq!(asked.parameter("token"), None);
    }
}

#[test]
fn an_album_is_its_songs_in_order_and_one_the_account_lost_is_refused() {
    let fake = Fake::serving(account);
    let torbox = fake.torbox();

    let songs = torbox.album(&id("torrents-7")).expect("an album").songs;
    let lost = torbox.album(&id("torrents-8"));

    let titles: Vec<(Option<u32>, &str)> = songs
        .iter()
        .map(|song| (song.track, song.title.as_str()))
        .collect();

    assert_eq!(titles, [(Some(1), "First"), (Some(2), "Second")]);
    assert!(matches!(lost, Err(Error::Refused { status: 404, .. })));
}

#[test]
fn a_search_reads_the_names_listed_and_asks_nothing_more_within_moments() {
    let fake = Fake::serving(account);
    let torbox = fake.torbox();

    torbox.first_page().expect("a first page");

    let asked = fake.heard.lock().len();
    let by_song = torbox.search("second WATER").expect("a search");
    let by_album = torbox.search("band").expect("a search");
    let blank = torbox.search("  ").expect("a search");

    assert_eq!(by_song.songs.len(), 1);
    assert!(by_song.albums.is_empty());
    assert_eq!((by_album.albums.len(), by_album.songs.len()), (1, 2));
    assert!(blank.songs.is_empty() && blank.albums.is_empty());
    assert_eq!(fake.heard.lock().len(), asked);
}

#[test]
fn a_song_streams_from_the_link_asked_for_and_a_seek_asks_there_without_the_key() {
    let fake = Fake::serving(account);

    let mut streamed = fake
        .torbox()
        .streamed(&id("torrents-7-1"))
        .expect("a stream");
    let mut whole = Vec::new();
    let mut tail = Vec::new();

    streamed.read_to_end(&mut whole).expect("the song");
    streamed.seek(SeekFrom::Start(5)).expect("a seek back");
    streamed.read_to_end(&mut tail).expect("the rest");

    let links = fake.heard_at("/v1/api/torrents/requestdl");
    let fetched = fake.heard_at(LINKED);

    assert!(streamed.is_seekable());
    assert_eq!(streamed.length(), Some(AUDIO.len() as u64));
    assert_eq!(whole, AUDIO);
    assert_eq!(tail, &AUDIO[5..]);
    assert_eq!(links.len(), 1);
    assert_eq!(links[0].parameter("token"), Some(KEY));
    assert_eq!(links[0].parameter("torrent_id"), Some("7"));
    assert_eq!(links[0].parameter("file_id"), Some("1"));
    assert_eq!(fetched.len(), 2);
    assert_eq!(fetched[1].range, Some(5));
    assert!(fetched.iter().all(|asked| asked.authorization.is_none()));
}

#[test]
fn each_kind_of_download_names_itself_as_torbox_asks() {
    for (song, route, named_by) in [
        ("torrents-7-1", "torrents", "torrent_id"),
        ("usenet-7-1", "usenet", "usenet_id"),
        ("webdl-7-1", "webdl", "web_id"),
    ] {
        let fake = Fake::serving(|asked, own| match asked.path.as_str() {
            LINKED => Canned::audio(asked.range),
            _ => Canned::data(&format!(r#""{own}{LINKED}""#)),
        });

        fake.torbox().streamed(&id(song)).expect("a stream");

        let asked = fake.heard_at(&format!("/v1/api/{route}/requestdl"));

        assert_eq!(asked[0].parameter(named_by), Some("7"));
    }
}

#[test]
fn a_key_turned_away_and_a_plan_without_the_api_are_told_apart() {
    for (status, code, why) in [
        (401, "BAD_TOKEN", WhyAway::SignInLapsed),
        (403, "BAD_TOKEN", WhyAway::SignInLapsed),
        (403, "PLAN_RESTRICTED_FEATURE", WhyAway::SubscriptionLapsed),
        (403, "AUTH_ERROR", WhyAway::NotAnswering),
    ] {
        let fake = Fake::serving(move |_, _| Canned::refusal(status, code));

        let error = fake.torbox().first_page().expect_err("a refusal");

        assert_eq!(error.why_away(), why, "{status} {code}");
        assert!(!format!("{error} {error:?}").contains(KEY));
    }
}

#[test]
fn a_shelf_the_plan_leaves_out_does_not_hide_the_others() {
    let fake = Fake::serving(|asked, own| {
        if asked.path.contains("usenet") {
            Canned::refusal(403, "PLAN_RESTRICTED_FEATURE")
        } else {
            account(asked, own)
        }
    });

    let found = fake.torbox().first_page().expect("the other shelves");

    assert_eq!(found.albums.len(), 2);
}

#[test]
fn a_limit_on_asking_is_waited_out_and_a_days_bandwidth_spent_is_not() {
    let fake = Fake::serving(|asked, own| match asked.path.as_str() {
        LINKED => Canned::audio(asked.range),
        "/v1/api/usenet/requestdl" => Canned::refusal(429, "DAILY_BANDWIDTH_LIMIT_EXCEEDED"),

        _ => {
            static ASKED: Mutex<u32> = Mutex::new(0);

            let mut times = ASKED.lock();

            *times += 1;

            if *times == 1 {
                Canned::refusal(429, "RATE_LIMIT_EXCEEDED")
            } else {
                Canned::data(&format!(r#""{own}{LINKED}""#))
            }
        }
    });
    let torbox = fake.torbox();

    torbox.streamed(&id("torrents-7-1")).expect("a stream");

    let spent = torbox.streamed(&id("usenet-7-1")).err().expect("a refusal");

    assert_eq!(fake.heard_at("/v1/api/torrents/requestdl").len(), 2);
    assert_eq!(fake.heard_at("/v1/api/usenet/requestdl").len(), 1);
    assert!(matches!(
        spent,
        Error::Refused {
            status: 429,
            op: ProviderOp::Stream,
            ..
        }
    ));
}

#[test]
fn a_link_that_is_no_plain_web_address_is_never_fetched() {
    for link in [
        "file:///etc/passwd",
        "https://someone@elsewhere.example/a",
        "not an address",
    ] {
        let fake = Fake::serving(move |_, _| Canned::data(&format!(r#""{link}""#)));

        let refused = fake.torbox().streamed(&id("torrents-7-1")).err();

        assert!(
            matches!(refused, Some(Error::OffItsHosts { .. })),
            "{link}: {refused:?}"
        );
        assert_eq!(fake.heard.lock().len(), 1);
    }
}

#[test]
fn a_link_answered_with_a_document_is_no_song() {
    let fake = Fake::serving(|asked, own| match asked.path.as_str() {
        LINKED => Canned::json(200, "{}"),
        _ => Canned::data(&format!(r#""{own}{LINKED}""#)),
    });

    let refused = fake.torbox().streamed(&id("torrents-7-1")).err();

    assert!(matches!(refused, Some(Error::Unreadable { .. })));
}

#[test]
fn an_account_past_a_page_is_read_page_by_page_and_one_repeated_is_listed_once() {
    let fake = Fake::serving(|asked, _| {
        let from: u64 = asked
            .parameter("offset")
            .and_then(|offset| offset.parse().ok())
            .unwrap_or(0);

        if asked.path != "/v1/api/torrents/mylist" {
            return Canned::json(404, NOTHING_HERE);
        }

        let to = if from == 0 { 251 } else { 260 };
        let page: Vec<String> = (from..to).map(album).collect();
        Canned::data(&format!("[{}]", page.join(",")))
    });

    let found = fake.torbox().first_page().expect("a first page");

    assert_eq!(found.albums.len(), 260);
    assert_eq!(fake.heard_at("/v1/api/torrents/mylist").len(), 2);
}

#[test]
fn an_id_that_names_no_file_is_never_asked_and_only_songs_and_albums_are_named() {
    let fake = Fake::serving(account);
    let torbox = fake.torbox();

    assert!(torbox.streamed(&id("torrents-7&zip_link=true-1")).is_err());
    assert!(torbox.album(&id("../user/me")).is_err());
    assert!(fake.heard.lock().is_empty());

    for (named, is_named) in [
        (Named::Song(id("torrents-7-1")), true),
        (Named::Album(id("torrents-7")), true),
        (Named::Artist(id("a")), false),
        (Named::Mix(id("a")), false),
    ] {
        let location = torbox.location_of(&named);

        assert_eq!(torbox.named_by(&location), is_named.then_some(named));
    }
}

#[test]
fn a_key_that_no_header_could_carry_is_turned_away_unasked() {
    let fake = Fake::serving(account);

    let error = Torbox::at(&fake.url, "clé typed").first_page().err();

    assert!(matches!(error, Some(Error::Unwelcome { .. })));
    assert!(fake.heard.lock().is_empty());
}
