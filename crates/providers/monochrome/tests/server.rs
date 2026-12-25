use std::{
    io::{BufRead, BufReader, Read, Seek, SeekFrom, Write},
    net::{TcpListener, TcpStream},
    sync::{Arc, mpsc},
    thread,
    time::{Duration, Instant},
};

use parking_lot::Mutex;
use resonate_core::Isrc;
use resonate_monochrome::{Monochrome, Patience};
use resonate_providers::{
    Delivery, Error, Id, Identity, Named, Obtained, Opened, Opening, PlaysInPlace, Provider,
    ProviderOp, Unfollowed,
};

const SLOW_WATER_ISRC: &str = "GBN9Y1100065";
const SLOW_WATER: &str = "154140652551016448";
const AUDIO: &[u8] = b"fLaC and the rest of a long and lossless file";
const STALLED_FOR: Duration = Duration::from_secs(10);
const IMPATIENT: Duration = Duration::from_millis(400);
const GIVEN_UP_WELL_BEFORE: Duration = Duration::from_secs(5);
const LOWERED_CEILING: Duration = Duration::from_millis(30);
const FAR_PAST_ANY_CEILING: &str = "3600";

enum Sent {
    Whole,
    CutAfter(usize),
    StallingAfter(usize),
    Dripping { bytes: usize, apart: Duration },
}

struct Canned {
    status: u16,
    headers: Vec<(&'static str, String)>,
    body: Vec<u8>,
    sent: Sent,
}

impl Canned {
    fn json(body: String) -> Self {
        Self {
            status: 200,
            headers: vec![("Content-Type", "application/json".to_owned())],
            body: body.into_bytes(),
            sent: Sent::Whole,
        }
    }

    fn audio() -> Self {
        Self {
            status: 200,
            headers: vec![("Content-Type", "application/octet-stream".to_owned())],
            body: AUDIO.to_vec(),
            sent: Sent::Whole,
        }
    }

    fn audio_from(from: usize) -> Self {
        Self {
            status: 206,
            headers: vec![
                ("Content-Type", "application/octet-stream".to_owned()),
                (
                    "Content-Range",
                    format!("bytes {from}-{}/{}", AUDIO.len() - 1, AUDIO.len()),
                ),
            ],
            body: AUDIO[from..].to_vec(),
            sent: Sent::Whole,
        }
    }

    fn status(status: u16) -> Self {
        Self {
            status,
            headers: vec![("Retry-After", "0".to_owned())],
            body: Vec::new(),
            sent: Sent::Whole,
        }
    }

    fn status_for(status: u16, seconds: &str) -> Self {
        Self {
            headers: vec![("Retry-After", seconds.to_owned())],
            ..Self::status(status)
        }
    }

    fn redirecting_to(location: &str) -> Self {
        Self {
            status: 302,
            headers: vec![("Location", location.to_owned())],
            body: Vec::new(),
            sent: Sent::Whole,
        }
    }

    fn sent(self, sent: Sent) -> Self {
        Self { sent, ..self }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Asked {
    Search(String),
    Track { id: String, from: Option<usize> },
    Elsewhere(String),
}

fn within<T: Send + 'static>(limit: Duration, work: impl FnOnce() -> T + Send + 'static) -> T {
    let (sender, receiver) = mpsc::channel();

    thread::spawn(move || {
        let _ = sender.send(work());
    });
    receiver
        .recv_timeout(limit)
        .expect("the work was done within its limit")
}

fn decoded(query: &str) -> String {
    let mut decoded = Vec::new();
    let mut bytes = query.bytes();

    while let Some(byte) = bytes.next() {
        if byte == b'%' {
            let high = bytes.next().unwrap_or(b'0');
            let low = bytes.next().unwrap_or(b'0');

            let hex = [high, low];
            let text = std::str::from_utf8(&hex).unwrap_or("00");

            decoded.push(u8::from_str_radix(text, 16).unwrap_or(0));
        } else {
            decoded.push(byte);
        }
    }
    String::from_utf8_lossy(&decoded).into_owned()
}

fn asked_from(target: &str, range: Option<&str>) -> Asked {
    let (path, query) = target.split_once('?').unwrap_or((target, ""));

    if path == "/search/tracks" {
        let words = query
            .split('&')
            .filter_map(|pair| pair.split_once('='))
            .find(|(key, _)| *key == "q")
            .map(|(_, value)| decoded(value))
            .unwrap_or_default();

        return Asked::Search(words);
    }

    if let Some(id) = path.strip_prefix("/track/") {
        let from = range
            .and_then(|range| range.trim().strip_prefix("bytes="))
            .and_then(|range| range.strip_suffix('-'))
            .and_then(|from| from.parse().ok());

        return Asked::Track {
            id: id.to_owned(),
            from,
        };
    }
    Asked::Elsewhere(target.to_owned())
}

type Answering = dyn Fn(&Asked, usize) -> Canned + Send + Sync;

struct Fake {
    url: String,
    heard: Arc<Mutex<Vec<Asked>>>,
}

impl Fake {
    fn serving(answering: impl Fn(&Asked, usize) -> Canned + Send + Sync + 'static) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").expect("a local port");
        let url = format!("http://{}", listener.local_addr().expect("a bound address"));
        let heard = Arc::new(Mutex::new(Vec::new()));
        let noted = Arc::clone(&heard);
        let answering: Arc<Answering> = Arc::new(answering);

        thread::spawn(move || {
            for stream in listener.incoming() {
                let Ok(stream) = stream else {
                    return;
                };
                let noted = Arc::clone(&noted);
                let answering = Arc::clone(&answering);

                thread::spawn(move || answer(stream, &noted, answering.as_ref()));
            }
        });

        Self { url, heard }
    }

    fn monochrome(&self) -> Monochrome {
        Monochrome::at(&self.url).paced_apart(Duration::ZERO)
    }

    fn impatient(&self) -> Monochrome {
        self.monochrome().waiting(Patience {
            answered_within: IMPATIENT,
            broken_off_after: IMPATIENT,
            resumed_after: IMPATIENT / 8,
            ..Patience::default()
        })
    }

    fn ceilinged(&self) -> Monochrome {
        self.monochrome().waiting(Patience {
            longest_retry_after: LOWERED_CEILING,
            ..Patience::default()
        })
    }

    fn heard(&self) -> Vec<Asked> {
        self.heard.lock().clone()
    }
}

fn answer(stream: TcpStream, heard: &Mutex<Vec<Asked>>, answering: &Answering) {
    let mut reader = BufReader::new(stream);
    let mut request_line = String::new();

    if reader.read_line(&mut request_line).is_err() {
        return;
    }

    let mut range = None;

    loop {
        let mut header = String::new();
        match reader.read_line(&mut header) {
            Ok(0) | Err(_) => return,
            Ok(_) if header == "\r\n" => break,

            Ok(_) => {
                if let Some((name, value)) = header.split_once(':')
                    && name.eq_ignore_ascii_case("range")
                {
                    range = Some(value.trim().to_owned());
                }
            }
        }
    }

    let target = request_line.split(' ').nth(1).unwrap_or_default();
    let asked = asked_from(target, range.as_deref());
    let canned = {
        let mut heard = heard.lock();

        let canned = answering(&asked, heard.len());

        heard.push(asked);
        canned
    };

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
    match canned.sent {
        Sent::Whole => {
            let _ = stream.write_all(&canned.body);
        }

        Sent::CutAfter(bytes) => {
            let _ = stream.write_all(&canned.body[..bytes]);
            let _ = stream.flush();
        }

        Sent::StallingAfter(bytes) => {
            let _ = stream.write_all(&canned.body[..bytes]);
            let _ = stream.flush();

            thread::sleep(STALLED_FOR);
        }

        Sent::Dripping { bytes, apart } => {
            for drop in canned.body.chunks(bytes) {
                let _ = stream.write_all(drop);
                let _ = stream.flush();

                thread::sleep(apart);
            }
        }
    }
}

fn listing(id: &str, isrc: &str) -> String {
    format!(
        r#"{{"id":"{id}","trackId":"{id}","title":"Slow Water","artistNames":["Example Band"],"duration":1412451,"isrc":"{isrc}","playable":true}}"#
    )
}

fn found(listings: &[String]) -> Canned {
    Canned::json(format!(
        r#"{{"tracks":[{}],"releases":[],"artists":[],"topResults":[],"users":[],"playlists":[]}}"#,
        listings.join(",")
    ))
}

fn slow_water() -> Identity {
    Identity {
        isrcs: vec![Isrc::new(SLOW_WATER_ISRC).expect("an isrc")],
        artist: Some("Example Band".to_owned()),
        ..Identity::named("Slow Water")
    }
}

fn searched(words: &str) -> Asked {
    Asked::Search(words.to_owned())
}

fn track(id: &str, from: Option<usize>) -> Asked {
    Asked::Track {
        id: id.to_owned(),
        from,
    }
}

fn opened(opening: Opening) -> Box<dyn Read + Send> {
    match opening.open().expect("the offer opens") {
        Opened::Reading { reader, .. } => reader,
        Opened::Gone => panic!("the offer was gone when opened"),
    }
}

fn streamed(obtained: Obtained) -> Option<(String, String, Vec<u8>)> {
    match obtained {
        Obtained::Found(Delivery::Stream {
            key,
            extension,
            opening,
        }) => {
            let mut reader = opened(opening);
            let mut bytes = Vec::new();

            reader.read_to_end(&mut bytes).expect("the stream reads");
            Some((key.into_string(), extension.as_str().to_owned(), bytes))
        }

        Obtained::Found(Delivery::File(_)) | Obtained::Nothing => None,
    }
}

fn slow_water_found() -> Canned {
    found(&[
        listing("176742690942394368", "USSM12409270"),
        listing(SLOW_WATER, SLOW_WATER_ISRC),
    ])
}

#[test]
fn the_listing_holding_the_wants_isrc_is_delivered_whole_as_flac() {
    let fake = Fake::serving(|asked, _| match asked {
        Asked::Search(_) => slow_water_found(),
        _ => Canned::audio(),
    });

    let delivered = streamed(fake.monochrome().find(&slow_water()).expect("an answer"));

    assert_eq!(
        delivered,
        Some((
            format!("track/{SLOW_WATER}"),
            "flac".to_owned(),
            AUDIO.to_vec()
        ))
    );
    assert_eq!(
        fake.heard(),
        vec![searched("Slow Water Example Band"), track(SLOW_WATER, None)]
    );
}

#[test]
fn an_opened_download_says_how_long_the_server_said_it_is() {
    let fake = Fake::serving(|asked, _| match asked {
        Asked::Search(_) => slow_water_found(),
        _ => Canned::audio(),
    });

    let Obtained::Found(Delivery::Stream { opening, .. }) =
        fake.monochrome().find(&slow_water()).expect("an answer")
    else {
        panic!("the song was not offered");
    };
    let Opened::Reading { length, .. } = opening.open().expect("the offer opens") else {
        panic!("the offer was gone when opened");
    };

    assert_eq!(length, Some(AUDIO.len() as u64));
}

#[test]
fn a_track_is_searched_for_by_title_and_artist_both_ways_round_and_then_by_title_alone() {
    let fake = Fake::serving(|asked, _| match asked {
        Asked::Search(words) if words == "Slow Water" => slow_water_found(),
        Asked::Search(_) => found(&[]),
        _ => Canned::audio(),
    });

    let delivered = streamed(fake.monochrome().find(&slow_water()).expect("an answer"));

    assert!(delivered.is_some());
    assert_eq!(
        fake.heard(),
        vec![
            searched("Slow Water Example Band"),
            searched("Example Band Slow Water"),
            searched("Slow Water"),
            track(SLOW_WATER, None)
        ]
    );
}

#[test]
fn a_listing_under_another_isrc_is_delivered_only_named_as_the_want_and_as_long_as_it() {
    let another = || found(&[listing("176742690942394368", "USSM12409270")]);
    let measured = |seconds: u64| Identity {
        length: Some(Duration::from_secs(seconds)),
        ..slow_water()
    };

    let fake = Fake::serving(move |asked, _| match asked {
        Asked::Search(_) => another(),
        _ => Canned::audio(),
    });
    let unmeasured = fake.monochrome().find(&slow_water()).expect("an answer");

    assert!(matches!(unmeasured, Obtained::Nothing));
    assert_eq!(
        fake.heard(),
        vec![
            searched("Slow Water Example Band"),
            searched("Example Band Slow Water"),
            searched("Slow Water")
        ]
    );

    let too_long = Fake::serving(move |_, _| another());

    assert!(matches!(
        too_long
            .monochrome()
            .find(&measured(1416))
            .expect("an answer"),
        Obtained::Nothing
    ));

    let alike = Fake::serving(move |asked, _| match asked {
        Asked::Search(_) => another(),
        _ => Canned::audio(),
    });
    let delivered = streamed(alike.monochrome().find(&measured(1413)).expect("an answer"));

    assert_eq!(
        delivered.map(|(key, ..)| key),
        Some("track/176742690942394368".to_owned())
    );
}

#[test]
fn a_want_with_no_code_is_searched_for_by_its_name_and_one_with_no_length_asks_nothing() {
    let named = || Identity {
        artist: Some("Example Band".to_owned()),
        ..Identity::named("Slow Water")
    };
    let unmeasured = Fake::serving(|_, _| slow_water_found());

    let obtained = unmeasured.monochrome().find(&named()).expect("an answer");

    assert!(matches!(obtained, Obtained::Nothing));
    assert!(unmeasured.heard().is_empty());

    let measured = Fake::serving(|asked, _| match asked {
        Asked::Search(_) => slow_water_found(),
        _ => Canned::audio(),
    });
    let delivered = streamed(
        measured
            .monochrome()
            .find(&Identity {
                length: Some(Duration::from_millis(1_412_000)),
                ..named()
            })
            .expect("an answer"),
    );

    assert!(delivered.is_some());
}

#[test]
fn a_track_id_that_is_not_digits_is_never_asked_for() {
    let fake = Fake::serving(|asked, _| match asked {
        Asked::Search(_) => found(&[listing("../admin", SLOW_WATER_ISRC)]),
        _ => Canned::audio(),
    });

    let obtained = fake.monochrome().find(&slow_water()).expect("an answer");

    assert!(matches!(obtained, Obtained::Nothing));
    assert!(
        fake.heard()
            .iter()
            .all(|asked| matches!(asked, Asked::Search(_)))
    );
}

#[test]
fn a_server_asking_to_be_asked_later_is_asked_again_and_then_answers() {
    let fake = Fake::serving(|asked, nth| match (asked, nth) {
        (_, 0) => Canned::status(429),
        (Asked::Search(_), _) => slow_water_found(),
        _ => Canned::audio(),
    });

    let delivered = streamed(fake.monochrome().find(&slow_water()).expect("an answer"));

    assert!(delivered.is_some());
    assert_eq!(fake.heard().len(), 3);
}

#[test]
fn a_retry_after_past_the_ceiling_is_waited_only_to_the_ceiling() {
    let fake = Fake::serving(|asked, nth| match (asked, nth) {
        (_, 0) => Canned::status_for(429, FAR_PAST_ANY_CEILING),
        (Asked::Search(_), _) => slow_water_found(),
        _ => Canned::audio(),
    });
    let monochrome = fake.ceilinged();
    let started = Instant::now();

    let delivered = within(GIVEN_UP_WELL_BEFORE, move || {
        matches!(monochrome.find(&slow_water()), Ok(Obtained::Found(_)))
    });

    assert!(delivered);
    assert!(started.elapsed() < GIVEN_UP_WELL_BEFORE);
    assert_eq!(fake.heard().len(), 2);
}

#[test]
fn a_server_that_stays_unavailable_is_a_refusal_after_a_few_tries_and_the_provider_away() {
    let fake = Fake::serving(|_, _| Canned::status(503));

    let refused = fake.monochrome().find(&slow_water());

    assert!(matches!(
        &refused,
        Err(Error::Refused {
            op: ProviderOp::Search,
            status: 503,
            ..
        })
    ));
    assert!(refused.is_err_and(|error| error.is_the_provider_away()));
    assert_eq!(fake.heard().len(), 4);
}

fn offered(obtained: Obtained) -> Opening {
    match obtained {
        Obtained::Found(Delivery::Stream { opening, .. }) => opening,
        Obtained::Found(Delivery::File(_)) | Obtained::Nothing => panic!("nothing was offered"),
    }
}

#[test]
fn a_search_is_answered_without_the_download_being_asked_for() {
    let fake = Fake::serving(|asked, _| match asked {
        Asked::Search(_) => slow_water_found(),
        _ => Canned::audio(),
    });

    let opening = offered(fake.monochrome().find(&slow_water()).expect("an answer"));
    let asked_before_opening = fake.heard();
    let mut bytes = Vec::new();

    opened(opening)
        .read_to_end(&mut bytes)
        .expect("the stream reads");

    assert!(
        asked_before_opening
            .iter()
            .all(|asked| matches!(asked, Asked::Search(_))),
        "{asked_before_opening:?}"
    );
    assert_eq!(bytes, AUDIO);
}

#[test]
fn a_track_gone_from_the_server_by_the_time_it_is_opened_is_gone() {
    let fake = Fake::serving(|asked, _| match asked {
        Asked::Search(_) => slow_water_found(),
        _ => Canned::status(404),
    });

    let opening = offered(fake.monochrome().find(&slow_water()).expect("an answer"));

    assert!(matches!(opening.open(), Ok(Opened::Gone)));
}

#[test]
fn a_document_answering_a_download_is_unreadable_and_never_a_song() {
    let fake = Fake::serving(|asked, _| match asked {
        Asked::Search(_) => slow_water_found(),
        _ => Canned::json(r#"{"error":"busy"}"#.to_owned()),
    });

    let opening = offered(fake.monochrome().find(&slow_water()).expect("an answer"));

    assert!(matches!(
        opening.open(),
        Err(Error::Unreadable {
            op: ProviderOp::Download,
            ..
        })
    ));
}

#[test]
fn a_download_cut_off_part_way_is_asked_for_again_from_where_it_stopped() {
    let half = AUDIO.len() / 2;
    let fake = Fake::serving(move |asked, _| match asked {
        Asked::Search(_) => slow_water_found(),
        Asked::Track {
            from: Some(from), ..
        } => Canned::audio_from(*from),
        _ => Canned::audio().sent(Sent::CutAfter(half)),
    });

    let delivered = streamed(fake.monochrome().find(&slow_water()).expect("an answer"));

    assert_eq!(delivered.map(|(_, _, bytes)| bytes), Some(AUDIO.to_vec()));
    assert_eq!(
        fake.heard(),
        vec![
            searched("Slow Water Example Band"),
            track(SLOW_WATER, None),
            track(SLOW_WATER, Some(half))
        ]
    );
}

#[test]
fn a_server_resending_the_whole_file_to_a_resume_is_read_past_what_was_held() {
    let half = AUDIO.len() / 2;
    let fake = Fake::serving(move |asked, _| match asked {
        Asked::Search(_) => slow_water_found(),
        Asked::Track { from: Some(_), .. } => Canned::audio(),
        _ => Canned::audio().sent(Sent::CutAfter(half)),
    });

    let delivered = streamed(fake.monochrome().find(&slow_water()).expect("an answer"));

    assert_eq!(delivered.map(|(_, _, bytes)| bytes), Some(AUDIO.to_vec()));
}

#[test]
fn a_download_that_stalls_and_stays_stalled_is_broken_off_rather_than_held() {
    let half = AUDIO.len() / 2;
    let fake = Fake::serving(move |asked, _| match asked {
        Asked::Search(_) => slow_water_found(),
        Asked::Track { from: Some(_), .. } => Canned::audio().sent(Sent::StallingAfter(0)),
        _ => Canned::audio().sent(Sent::StallingAfter(half)),
    });
    let started = Instant::now();

    let Obtained::Found(Delivery::Stream { opening, .. }) =
        fake.impatient().find(&slow_water()).expect("an answer")
    else {
        panic!("no stream was delivered");
    };
    let mut reader = opened(opening);
    let mut bytes = Vec::new();

    let broken_off = reader.read_to_end(&mut bytes);

    assert!(broken_off.is_err());
    assert_eq!(bytes, AUDIO[..half]);
    assert!(started.elapsed() < GIVEN_UP_WELL_BEFORE);
}

#[test]
fn a_download_that_keeps_coming_is_read_however_long_it_takes_in_all() {
    let fake = Fake::serving(|asked, _| match asked {
        Asked::Search(_) => slow_water_found(),
        _ => Canned::audio().sent(Sent::Dripping {
            bytes: 4,
            apart: IMPATIENT / 4,
        }),
    });
    let started = Instant::now();

    let delivered = streamed(fake.impatient().find(&slow_water()).expect("an answer"));

    assert!(started.elapsed() > IMPATIENT);
    assert_eq!(delivered.map(|(_, _, bytes)| bytes), Some(AUDIO.to_vec()));
}

#[test]
fn an_unreachable_server_is_the_provider_away() {
    let listener = TcpListener::bind("127.0.0.1:0").expect("a local port");
    let url = format!("http://{}", listener.local_addr().expect("a bound address"));

    drop(listener);

    let refused = Monochrome::at(&url).find(&slow_water());

    assert!(matches!(
        &refused,
        Err(Error::Io {
            op: ProviderOp::Search,
            ..
        })
    ));
    assert!(refused.is_err_and(|error| error.is_the_provider_away()));
}

fn redirected_elsewhere_while(error: &Error) -> Option<ProviderOp> {
    match error {
        Error::Redirected {
            op,
            redirect: Unfollowed::ElsewhereThanAsked,
            ..
        } => Some(*op),
        _ => None,
    }
}

#[test]
fn a_search_or_a_download_redirected_to_another_port_is_refused_and_that_port_is_never_asked() {
    let elsewhere = Fake::serving(|asked, _| match asked {
        Asked::Search(_) => slow_water_found(),
        _ => Canned::audio(),
    });
    let away = elsewhere.url.clone();
    let searching = Fake::serving(move |_, _| {
        Canned::redirecting_to(&format!("{away}/search/tracks?q=Slow%20Water"))
    });
    let away = elsewhere.url.clone();
    let downloading = Fake::serving(move |asked, _| match asked {
        Asked::Search(_) => slow_water_found(),
        _ => Canned::redirecting_to(&format!("{away}/track/{SLOW_WATER}")),
    });

    let search = searching
        .monochrome()
        .find(&slow_water())
        .expect_err("the search's redirect is refused");
    let Obtained::Found(Delivery::Stream { opening, .. }) = downloading
        .monochrome()
        .find(&slow_water())
        .expect("an answer")
    else {
        panic!("nothing was offered");
    };
    let download = opening
        .open()
        .err()
        .expect("the download's redirect is refused");

    assert_eq!(
        redirected_elsewhere_while(&search),
        Some(ProviderOp::Search),
        "{search:?}"
    );
    assert_eq!(
        redirected_elsewhere_while(&download),
        Some(ProviderOp::Download),
        "{download:?}"
    );
    assert!(search.is_the_provider_away());
    assert_eq!(searching.heard().len(), 1);
    assert!(elsewhere.heard().is_empty());
}

#[test]
fn a_search_played_in_place_lists_the_playable_songs_and_a_song_streams_and_seeks_back() {
    let fake = Fake::serving(|asked, _| match asked {
        Asked::Search(_) => found(&[
            listing(SLOW_WATER, SLOW_WATER_ISRC),
            listing("176742690942394368", "USSM12409270").replace("true", "false"),
        ]),
        Asked::Track {
            from: Some(from), ..
        } => Canned::audio_from(*from),
        Asked::Track { from: None, .. } | Asked::Elsewhere(_) => Canned::audio(),
    });
    let monochrome = fake.monochrome();

    let songs = PlaysInPlace::search(&monochrome, "slow water")
        .expect("a search")
        .songs;
    let mut streamed = PlaysInPlace::streamed(&monochrome, &songs[0].id).expect("a stream");
    let mut head = [0; 20];

    streamed.read_exact(&mut head).expect("the head");
    streamed.seek(SeekFrom::Start(5)).expect("a seek back");

    let mut rest = Vec::new();

    streamed.read_to_end(&mut rest).expect("the rest");

    let album = PlaysInPlace::album(&monochrome, &songs[0].id).map(|_| ());
    let named =
        monochrome.named_by(&monochrome.location_of(&Named::Album(Id::new("1").expect("an id"))));

    assert_eq!(songs.len(), 1);
    assert_eq!(songs[0].artist_line().as_deref(), Some("Example Band"));
    assert_eq!(songs[0].length, Some(Duration::from_millis(1_412_451)));
    assert!(streamed.is_seekable());
    assert_eq!(rest, AUDIO[5..]);
    assert!(matches!(album, Err(Error::NotOffered { .. })));
    assert_eq!(named, None);
    assert_eq!(
        monochrome
            .location_of(&Named::Song(songs[0].id.clone()))
            .to_uri(),
        format!("monochrome:track/{SLOW_WATER}")
    );
    assert_eq!(
        fake.heard(),
        vec![
            searched("slow water"),
            track(SLOW_WATER, None),
            track(SLOW_WATER, Some(5))
        ]
    );
}
