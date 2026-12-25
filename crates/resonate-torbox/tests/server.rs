use std::{
    io::{BufRead, BufReader, Read as _, Write as _},
    net::{TcpListener, TcpStream},
    sync::Arc,
    thread,
    time::Duration,
};

use parking_lot::Mutex;
use resonate_torbox::{
    Added, Adding, DownloadId, Error, FileId, Held, Kind, Limit, Op, Patience, Source, State,
    Taking, Torbox, Validators,
};

const KEY: &str = "key-1";
const AUDIO: &[u8] = b"fLaC and the rest of the file";
const LINKED: &str = "/dld/a-song";
const NOTHING_HERE: &str =
    r#"{"success": true, "error": "ITEM_NOT_FOUND", "detail": "None.", "data": null}"#;

#[derive(Clone, Debug)]
struct Asked {
    method: String,
    path: String,
    query: Vec<(String, String)>,
    authorization: Option<String>,
    media_type: Option<String>,
    range: Option<usize>,
    body: Vec<u8>,
}

impl Asked {
    fn said(&self) -> String {
        String::from_utf8_lossy(&self.body).into_owned()
    }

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

    let mut length = 0;
    let mut asked = Asked {
        method: request_line
            .split(' ')
            .next()
            .unwrap_or_default()
            .to_owned(),
        path: path.to_owned(),
        query: query
            .split('&')
            .filter_map(|pair| pair.split_once('='))
            .map(|(name, value)| (name.to_owned(), value.to_owned()))
            .collect(),
        authorization: None,
        media_type: None,
        range: None,
        body: Vec::new(),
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

            "content-type" => asked.media_type = Some(value.trim().to_owned()),

            "content-length" => length = value.trim().parse().unwrap_or(0),

            "range" => {
                asked.range = value
                    .trim()
                    .strip_prefix("bytes=")
                    .and_then(|range| range.trim_end_matches('-').parse().ok());
            }

            _ => {}
        }
    }

    asked.body.resize(length, 0);

    if reader.read_exact(&mut asked.body).is_err() {
        return;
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

const TORRENT: DownloadId = DownloadId {
    kind: Kind::Torrent,
    number: 7,
};
const SONG: FileId = FileId {
    download: TORRENT,
    number: 1,
};

fn torrent(id: u64) -> String {
    format!(
        r#"{{"id": {id}, "hash": "abc", "name": "Slow Water", "size": 2048, "active": true,
            "download_state": "downloading", "progress": 0.25, "download_speed": 512.5,
            "download_present": false, "download_finished": false, "files": null}}"#
    )
}

fn linking(asked: &Asked, own: &str) -> Canned {
    match asked.path.as_str() {
        LINKED => Canned::audio(asked.range),
        _ => Canned::data(&format!(r#""{own}{LINKED}""#)),
    }
}

#[test]
fn a_magnet_is_added_in_a_form_and_answers_the_download_it_became() {
    let fake = Fake::serving(|_, _| Canned::data(r#"{"hash": "abc", "torrent_id": 7}"#));
    let adding = Adding::of(Source::Magnet("magnet:?xt=urn:btih:abc&dn=a".to_owned()))
        .named("Slow Water")
        .taking(Taking::CachedAlone);

    let added = fake.torbox().add(&adding).expect("a download");
    let asked = fake.heard_at("/v1/api/torrents/createtorrent");
    let said = asked[0].said();

    assert_eq!(added, Added::Held(TORRENT));
    assert_eq!(asked[0].method, "POST");
    assert_eq!(asked[0].authorization.as_deref(), Some("Bearer key-1"));
    assert!(
        asked[0]
            .media_type
            .as_deref()
            .is_some_and(|named| named.starts_with("multipart/form-data; boundary="))
    );
    assert!(said.contains("name=\"magnet\"\r\n\r\nmagnet:?xt=urn:btih:abc&dn=a\r\n"));
    assert!(said.contains("name=\"name\"\r\n\r\nSlow Water\r\n"));
    assert!(said.contains("name=\"add_only_if_cached\"\r\n\r\ntrue\r\n"));
}

#[test]
fn a_file_is_added_byte_for_byte_under_the_kind_it_is() {
    let bytes = b"d8:\r\n\x00\xffannounce".to_vec();

    for (source, route, answered, kind) in [
        (
            Source::TorrentFile(bytes.clone()),
            "/v1/api/torrents/createtorrent",
            r#"{"torrent_id": 7}"#,
            Kind::Torrent,
        ),
        (
            Source::NzbFile(bytes.clone()),
            "/v1/api/usenet/createusenetdownload",
            r#"{"usenetdownload_id": 7}"#,
            Kind::Usenet,
        ),
    ] {
        let fake = Fake::serving(move |_, _| Canned::data(answered));

        let added = fake.torbox().add(&Adding::of(source)).expect("a download");
        let asked = fake.heard_at(route);

        assert_eq!(added, Added::Held(DownloadId { kind, number: 7 }));
        assert!(
            asked[0]
                .body
                .windows(bytes.len())
                .any(|window| window == bytes)
        );
    }
}

#[test]
fn a_web_link_is_added_as_an_encoded_form() {
    let fake = Fake::serving(|_, _| Canned::data(r#"{"webdownload_id": 7}"#));
    let adding = Adding::of(Source::WebLink("https://a.example/b?c=d&e=f".to_owned()))
        .unlocked_by("open sesame");

    let added = fake.torbox().add(&adding).expect("a download");
    let asked = fake.heard_at("/v1/api/webdl/createwebdownload");

    assert_eq!(
        added,
        Added::Held(DownloadId {
            kind: Kind::Web,
            number: 7
        })
    );
    assert_eq!(
        asked[0].said(),
        "link=https%3A%2F%2Fa.example%2Fb%3Fc%3Dd%26e%3Df&password=open%20sesame"
    );
}

#[test]
fn an_addition_torbox_queues_is_named_by_its_hash() {
    let fake = Fake::serving(|_, _| Canned::data(r#"{"hash": "abc", "queued_id": 3}"#));
    let magnet = Adding::of(Source::Magnet("magnet:?xt=urn:btih:abc".to_owned()));

    let added = fake.torbox().add(&magnet).expect("a queued download");

    assert_eq!(
        added,
        Added::Queued {
            hash: "abc".to_owned()
        }
    );
}

#[test]
fn a_download_under_way_says_how_far_it_is_and_one_finished_lists_its_files() {
    let fake = Fake::serving(|asked, _| match asked.parameter("id") {
        Some("7") => Canned::data(&torrent(7)),
        Some("8") => Canned::data(
            r#"{"id": 8, "name": "Done", "download_state": "cached", "progress": 1,
                "download_present": true, "download_finished": true, "files": [
                    {"id": 1, "name": "Done/../01 Song.flac", "size": 30, "mimetype": "audio/flac"},
                    {"id": "odd"},
                    {"id": 2, "name": "Done/bad.exe", "infected": true}
                ]}"#,
        ),
        _ => Canned::json(404, NOTHING_HERE),
    });
    let torbox = fake.torbox();
    let done = DownloadId {
        number: 8,
        ..TORRENT
    };
    let gone = DownloadId {
        number: 9,
        ..TORRENT
    };

    let under_way = torbox.download(TORRENT).expect("a download");
    let finished = torbox.download(done).expect("a download");
    let missing = torbox.download(gone).expect_err("no download");

    assert_eq!(under_way.state, State::Downloading);
    assert_eq!(under_way.hash.as_deref(), Some("abc"));
    assert_eq!(under_way.size, Some(2048));
    assert_eq!(under_way.bytes_a_second, Some(512));
    assert!((under_way.progress - 0.25).abs() < f32::EPSILON);
    assert!(!under_way.is_ready && under_way.files.is_empty());

    assert_eq!(finished.state, State::Cached);
    assert!(finished.is_ready);
    assert_eq!(finished.files.len(), 2);
    assert_eq!(finished.files[0].path, "Done/01 Song.flac");
    assert_eq!(finished.files[0].id.download, done);
    assert!(finished.files[1].is_infected);

    assert!(matches!(missing, Error::NoSuchDownload { download } if download == gone));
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

        let page: Vec<String> = if from == 0 {
            (0..250).map(torrent).collect()
        } else {
            (249..260).map(torrent).collect()
        };
        Canned::data(&format!("[{}]", page.join(",")))
    });
    let torbox = fake.torbox();

    let torrents = torbox.downloads(Kind::Torrent).expect("the torrents");
    let usenet = torbox.downloads(Kind::Usenet).expect("an empty list");

    assert_eq!(torrents.len(), 260);
    assert!(usenet.is_empty());
    assert_eq!(fake.heard_at("/v1/api/torrents/mylist").len(), 2);
}

#[test]
fn a_download_is_deleted_by_the_name_each_kind_goes_by() {
    for (kind, route, body) in [
        (
            Kind::Torrent,
            "/v1/api/torrents/controltorrent",
            r#"{"operation":"delete","torrent_id":7}"#,
        ),
        (
            Kind::Usenet,
            "/v1/api/usenet/controlusenetdownload",
            r#"{"operation":"delete","usenet_id":7}"#,
        ),
        (
            Kind::Web,
            "/v1/api/webdl/controlwebdownload",
            r#"{"operation":"delete","webdl_id":7}"#,
        ),
    ] {
        let fake = Fake::serving(|_, _| Canned::data("null"));

        fake.torbox()
            .delete(DownloadId { kind, number: 7 })
            .expect("a deletion");

        let asked = fake.heard_at(route);

        assert_eq!(asked[0].method, "POST");
        assert_eq!(asked[0].media_type.as_deref(), Some("application/json"));
        assert_eq!(asked[0].said(), body);
    }
}

#[test]
fn a_file_is_fetched_from_its_link_without_the_key_and_read_on_from_what_is_held() {
    let fake = Fake::serving(linking);
    let torbox = fake.torbox();
    let held = Held {
        bytes: 5,
        total: Some(AUDIO.len() as u64),
        validators: Validators::default(),
    };
    let mut whole = Vec::new();
    let mut rest = Vec::new();

    let mut fetching = torbox.fetch(SONG, None).expect("a file");
    let mut resumed = torbox.fetch(SONG, Some(&held)).expect("the rest");

    fetching.read_to_end(&mut whole).expect("the whole");
    resumed.read_to_end(&mut rest).expect("the rest");

    let links = fake.heard_at("/v1/api/torrents/requestdl");
    let fetched = fake.heard_at(LINKED);

    assert_eq!(fetching.length(), Some(AUDIO.len() as u64));
    assert_eq!(whole, AUDIO);
    assert_eq!(resumed.from(), 5);
    assert_eq!(rest, &AUDIO[5..]);
    assert_eq!(links[0].parameter("token"), Some(KEY));
    assert_eq!(links[0].parameter("torrent_id"), Some("7"));
    assert_eq!(links[0].parameter("file_id"), Some("1"));
    assert!(fetched.iter().all(|asked| asked.authorization.is_none()));
}

#[test]
fn what_is_held_of_a_file_that_changed_is_fetched_again_from_the_start() {
    let fake = Fake::serving(linking);
    let held = Held {
        bytes: 5,
        total: Some(9_999),
        validators: Validators::default(),
    };
    let mut whole = Vec::new();

    let mut fetching = fake.torbox().fetch(SONG, Some(&held)).expect("a file");

    fetching.read_to_end(&mut whole).expect("the whole");

    assert_eq!(fetching.from(), 0);
    assert_eq!(whole, AUDIO);
}

#[test]
fn each_kind_of_download_names_itself_as_torbox_asks() {
    for (kind, route, named_by) in [
        (Kind::Torrent, "torrents", "torrent_id"),
        (Kind::Usenet, "usenet", "usenet_id"),
        (Kind::Web, "webdl", "web_id"),
    ] {
        let fake = Fake::serving(linking);
        let file = FileId {
            download: DownloadId { kind, number: 7 },
            number: 1,
        };

        fake.torbox().link_to(file).expect("a link");

        let asked = fake.heard_at(&format!("/v1/api/{route}/requestdl"));

        assert_eq!(asked[0].parameter(named_by), Some("7"));
    }
}

#[test]
fn every_refusal_a_download_feature_acts_on_is_told_apart() {
    let refused = |status, code: &'static str| {
        let fake = Fake::serving(move |_, _| Canned::refusal(status, code));
        let magnet = Adding::of(Source::Magnet("magnet:?xt=urn:btih:abc".to_owned()));

        let error = fake.torbox().add(&magnet).expect_err("a refusal");

        assert!(!format!("{error} {error:?}").contains(KEY));
        assert_eq!(fake.heard.lock().len(), 1);
        error
    };

    assert!(matches!(
        refused(401, "BAD_TOKEN"),
        Error::KeyRefused { op: Op::Add }
    ));
    assert!(matches!(
        refused(403, "PLAN_RESTRICTED_FEATURE"),
        Error::PlanRefused { op: Op::Add }
    ));
    assert!(matches!(
        refused(404, "DOWNLOAD_NOT_CACHED"),
        Error::NotCached
    ));
    assert!(matches!(
        refused(403, "ITEM_NOT_ALLOWED"),
        Error::NotAllowed
    ));
    assert!(matches!(refused(400, "BOZO_TORRENT"), Error::SourceUnread));
    assert!(matches!(
        refused(400, "DOWNLOAD_TOO_LARGE"),
        Error::TooLarge
    ));
    assert!(matches!(
        refused(429, "ACTIVE_LIMIT"),
        Error::LimitReached {
            limit: Limit::ActiveDownloads
        }
    ));
    assert!(matches!(
        refused(503, "DOWN"),
        Error::Refused {
            op: Op::Add,
            status: 503
        }
    ));
}

#[test]
fn a_limit_on_asking_is_waited_out() {
    let times = Mutex::new(0);
    let fake = Fake::serving(move |_, _| {
        let mut times = times.lock();

        *times += 1;

        if *times == 1 {
            Canned::refusal(429, "RATE_LIMIT_EXCEEDED")
        } else {
            Canned::data(r#"{"torrent_id": 7}"#)
        }
    });
    let magnet = Adding::of(Source::Magnet("magnet:?xt=urn:btih:abc".to_owned()));

    let added = fake.torbox().add(&magnet).expect("a download");

    assert_eq!(added, Added::Held(TORRENT));
    assert_eq!(fake.heard.lock().len(), 2);
}

#[test]
fn a_link_that_is_no_plain_web_address_is_never_fetched() {
    for link in [
        "file:///etc/passwd",
        "https://someone@elsewhere.example/a",
        "not an address",
    ] {
        let fake = Fake::serving(move |_, _| Canned::data(&format!(r#""{link}""#)));

        let refused = fake.torbox().fetch(SONG, None).err();

        assert!(
            matches!(refused, Some(Error::LinkRefused)),
            "{link}: {refused:?}"
        );
        assert_eq!(fake.heard.lock().len(), 1);
    }
}

#[test]
fn a_blank_key_or_one_no_header_could_carry_is_turned_away_unasked() {
    let fake = Fake::serving(linking);

    for key in ["", "  ", "clé typed"] {
        let refused = Torbox::at(&fake.url, key).link_to(SONG).err();

        assert!(matches!(refused, Some(Error::KeyRefused { op: Op::Link })));
    }

    assert!(fake.heard.lock().is_empty());
}

#[test]
fn neither_the_key_nor_a_link_nor_what_is_added_is_printed() {
    let fake = Fake::serving(linking);
    let torbox = fake.torbox();
    let adding =
        Adding::of(Source::WebLink("https://a.example/secret".to_owned())).unlocked_by("sesame");

    let link = torbox.link_to(SONG).expect("a link");
    let printed = format!("{torbox:?} {link:?} {adding:?}");

    assert!(link.as_str().ends_with(LINKED));
    assert!(!printed.contains(KEY));
    assert!(!printed.contains(LINKED));
    assert!(!printed.contains("secret") && !printed.contains("sesame"));
}
