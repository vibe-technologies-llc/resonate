#![cfg(unix)]

use std::{
    io::{BufRead, BufReader, Read, Seek, SeekFrom, Write},
    net::{TcpListener, TcpStream},
    sync::Arc,
    thread,
};

use parking_lot::Mutex;
use resonate_fetch::MediaHosts;
use resonate_providers::{Error, Id, PlaysInPlace, ProviderOp};
use resonate_ytmusic::{Cookies, YtMusic, youtube_media};
use support::Fake;

#[allow(dead_code)]
use crate::support;

const THE_FILE_LASTS: usize = 700_000;
const SEEKED_TO: u64 = 1_000;
const READ_AFTER_SEEKING: usize = 4_096;

#[derive(Clone, Debug)]
struct Asked {
    range: Option<u64>,
    test_header: Option<String>,
}

#[derive(Clone, Copy)]
enum Treat {
    Whole,
    Forbid,
    CutAfter(usize),
}

struct Serving {
    url: String,
    asked: Arc<Mutex<Vec<Asked>>>,
}

fn the_file() -> Vec<u8> {
    (0..THE_FILE_LASTS)
        .map(|at| u8::try_from((at * 31 + at / 251) % 256).expect("a byte"))
        .collect()
}

fn asked_of(reader: &mut BufReader<TcpStream>) -> Option<Asked> {
    let mut line = String::new();

    reader.read_line(&mut line).ok()?;

    let mut range = None;
    let mut test_header = None;

    loop {
        let mut header = String::new();

        match reader.read_line(&mut header) {
            Ok(0) | Err(_) => return None,
            Ok(_) if header == "\r\n" => break,
            Ok(_) => {}
        }

        let Some((name, value)) = header.split_once(':') else {
            continue;
        };
        let value = value.trim();
        match name.to_ascii_lowercase().as_str() {
            "range" => {
                range = value
                    .strip_prefix("bytes=")
                    .and_then(|from| from.trim_end_matches('-').parse().ok());
            }

            "x-test" => test_header = Some(value.to_owned()),
            _ => {}
        }
    }
    Some(Asked { range, test_header })
}

fn answered(stream: TcpStream, file: &[u8], asked: &Asked, treat: Treat) {
    let mut stream = stream;
    let (head, body) = match (matches!(treat, Treat::Forbid), asked.range) {
        (true, _) => ("403 Forbidden".to_owned(), Vec::new()),

        (false, Some(from)) => {
            let from = usize::try_from(from).expect("a small offset");
            (
                format!(
                    "206 Partial Content\r\nContent-Range: bytes {from}-{}/{}",
                    file.len() - 1,
                    file.len()
                ),
                file[from..].to_vec(),
            )
        }

        (false, None) => ("200 OK".to_owned(), file.to_vec()),
    };

    let _ = write!(
        stream,
        "HTTP/1.1 {head}\r\nContent-Type: audio/mp4\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        body.len()
    );
    let sent = match treat {
        Treat::CutAfter(bytes) => bytes.min(body.len()),
        Treat::Whole | Treat::Forbid => body.len(),
    };
    let _ = stream.write_all(&body[..sent]);
}

fn serving(treating: impl Fn(usize) -> Treat + Send + 'static) -> Serving {
    let listener = TcpListener::bind("127.0.0.1:0").expect("a loopback port");
    let url = format!(
        "http://{}/audio",
        listener.local_addr().expect("an address")
    );
    let asked = Arc::new(Mutex::new(Vec::new()));
    let kept = Arc::clone(&asked);
    let file = the_file();

    thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let mut reader = BufReader::new(stream);

            let Some(request) = asked_of(&mut reader) else {
                continue;
            };
            let nth = {
                let mut kept = kept.lock();

                kept.push(request.clone());
                kept.len() - 1
            };

            answered(reader.into_inner(), &file, &request, treating(nth));
        }
    });
    Serving { url, asked }
}

fn on_loopback() -> MediaHosts {
    MediaHosts {
        scheme: "http".to_owned(),
        domain: "127.0.0.1".to_owned(),
    }
}

fn music(fake: &Fake) -> YtMusic {
    YtMusic::new(fake.tool(Cookies::None)).media_from(on_loopback())
}

fn a_song() -> Id {
    Id::new("9RfVp-GhKfs").expect("an id")
}

fn located_calls(fake: &Fake) -> usize {
    fake.calls()
        .iter()
        .filter(|call| call.iter().any(|argument| argument.contains("bestaudio")))
        .count()
}

fn refusal_in(error: &std::io::Error) -> Option<(ProviderOp, u16)> {
    match error.get_ref()?.downcast_ref::<Error>()? {
        Error::Refused { op, status, .. } => Some((*op, *status)),
        _ => None,
    }
}

#[test]
fn a_song_is_streamed_from_the_url_yt_dlp_names_with_its_headers_and_seeks() {
    let server = serving(|_| Treat::Whole);
    let fake = Fake::locating(&server.url, "m4a", THE_FILE_LASTS as u64);
    let file = the_file();

    let mut streamed = music(&fake).streamed(&a_song()).expect("a stream");
    let mut whole = Vec::new();

    streamed.read_to_end(&mut whole).expect("the whole song");

    let landed = streamed
        .seek(SeekFrom::Start(SEEKED_TO))
        .expect("a seek back");
    let mut after = vec![0; READ_AFTER_SEEKING];

    streamed.read_exact(&mut after).expect("bytes after a seek");

    let asked = server.asked.lock().clone();
    let from = usize::try_from(SEEKED_TO).expect("a small offset");

    assert_eq!(streamed.media_type.as_deref(), Some("audio/mp4"));
    assert_eq!(streamed.length(), Some(THE_FILE_LASTS as u64));
    assert!(streamed.is_seekable());
    assert_eq!(whole, file);
    assert_eq!(landed, SEEKED_TO);
    assert_eq!(after, file[from..from + READ_AFTER_SEEKING]);
    assert_eq!(asked.last().and_then(|asked| asked.range), Some(SEEKED_TO));
    assert!(
        asked
            .iter()
            .all(|asked| asked.test_header.as_deref() == Some("yes"))
    );
}

#[test]
fn an_opus_in_webm_song_streams_where_no_m4a_is_offered() {
    let server = serving(|_| Treat::Whole);
    let fake = Fake::locating(&server.url, "webm", THE_FILE_LASTS as u64);

    let mut streamed = music(&fake).streamed(&a_song()).expect("a stream");
    let mut whole = Vec::new();

    streamed.read_to_end(&mut whole).expect("the whole song");

    let asked_for = fake.calls();

    assert_eq!(streamed.media_type.as_deref(), Some("audio/webm"));
    assert_eq!(whole, the_file());
    assert!(
        asked_for
            .iter()
            .flatten()
            .any(|argument| argument.contains("bestaudio[ext=m4a]/bestaudio[ext=webm]/bestaudio"))
    );
}

#[test]
fn a_url_that_lapses_mid_song_is_asked_for_again_and_read_on_from_the_same_byte() {
    let server = serving(|nth| {
        if nth == 1 {
            Treat::Forbid
        } else {
            Treat::Whole
        }
    });
    let fake = Fake::locating(&server.url, "m4a", THE_FILE_LASTS as u64);
    let file = the_file();

    let mut streamed = music(&fake).streamed(&a_song()).expect("a stream");
    let mut whole = Vec::new();

    streamed.read_to_end(&mut whole).expect("the whole song");
    streamed
        .seek(SeekFrom::Start(SEEKED_TO))
        .expect("a seek back");

    let mut rest = Vec::new();

    streamed
        .read_to_end(&mut rest)
        .expect("the rest after the lapse");

    let from = usize::try_from(SEEKED_TO).expect("a small offset");

    assert_eq!(whole, file);
    assert_eq!(rest, file[from..]);
    assert_eq!(located_calls(&fake), 2);
    assert_eq!(
        server.asked.lock().last().and_then(|asked| asked.range),
        Some(SEEKED_TO)
    );
}

#[test]
fn a_url_asked_for_again_that_gives_only_an_approximate_size_is_read_on() {
    let server = serving(|nth| {
        if nth == 1 {
            Treat::Forbid
        } else {
            Treat::Whole
        }
    });
    let located = |size: &str| {
        format!(
            "echo '{{\"requested_downloads\":[{{\"url\":\"{}\",\"ext\":\"m4a\",{size}}}]}}'",
            server.url
        )
    };
    let fake = Fake::answering(&format!(
        "n=$(cat \"$here/n\" 2>/dev/null || echo 0)\necho $((n+1)) > \"$here/n\"\nif [ \"$n\" = 0 ]; then {}; else {}; fi",
        located(&format!("\"filesize\":{THE_FILE_LASTS}")),
        located(&format!("\"filesize_approx\":{}", THE_FILE_LASTS + 1_000))
    ));
    let file = the_file();

    let mut streamed = music(&fake).streamed(&a_song()).expect("a stream");
    let mut whole = Vec::new();

    streamed.read_to_end(&mut whole).expect("the whole song");
    streamed
        .seek(SeekFrom::Start(SEEKED_TO))
        .expect("a seek back");

    let mut rest = Vec::new();

    streamed
        .read_to_end(&mut rest)
        .expect("the rest after the lapse");

    let from = usize::try_from(SEEKED_TO).expect("a small offset");

    assert_eq!(rest, file[from..]);
    assert_eq!(located_calls(&fake), 2);
}

#[test]
fn a_url_lapsing_twice_in_a_minute_ends_the_stream_as_refused() {
    let server = serving(|nth| {
        if nth >= 1 {
            Treat::Forbid
        } else {
            Treat::Whole
        }
    });
    let fake = Fake::locating(&server.url, "m4a", THE_FILE_LASTS as u64);

    let mut streamed = music(&fake).streamed(&a_song()).expect("a stream");
    let mut whole = Vec::new();

    streamed.read_to_end(&mut whole).expect("the whole song");
    streamed
        .seek(SeekFrom::Start(SEEKED_TO))
        .expect("a seek back");

    let refused = streamed
        .read(&mut [0; READ_AFTER_SEEKING])
        .expect_err("a url that lapses again");

    assert_eq!(refusal_in(&refused), Some((ProviderOp::Stream, 403)));
    assert_eq!(located_calls(&fake), 2);
}

#[test]
fn a_url_off_youtubes_media_hosts_is_never_fetched() {
    let server = serving(|_| Treat::Whole);
    let fake = Fake::locating(&server.url, "m4a", THE_FILE_LASTS as u64);
    let music = YtMusic::new(fake.tool(Cookies::None));

    let refused = music.streamed(&a_song());

    assert!(matches!(
        refused,
        Err(Error::OffItsHosts {
            op: ProviderOp::Stream,
            ..
        })
    ));
    assert!(server.asked.lock().is_empty());
}

#[test]
fn a_format_the_engine_cannot_decode_is_not_offered() {
    let server = serving(|_| Treat::Whole);
    let fake = Fake::locating(&server.url, "mp3", THE_FILE_LASTS as u64);

    let refused = music(&fake).streamed(&a_song());

    assert!(matches!(
        refused,
        Err(Error::NotOffered {
            op: ProviderOp::Stream,
            ..
        })
    ));
    assert!(server.asked.lock().is_empty());
}

#[test]
fn media_is_taken_only_from_googlevideo_over_https() {
    let hosts = youtube_media();

    for held in [
        "https://rr1---sn-abc.googlevideo.com/videoplayback?expire=1",
        "https://googlevideo.com/videoplayback",
        "HTTPS://RR2.GOOGLEVIDEO.COM/x",
    ] {
        assert!(hosts.holds(held), "{held} was refused");
    }

    for refused in [
        "http://rr1.googlevideo.com/x",
        "https://googlevideo.com.elsewhere.example/x",
        "https://notgooglevideo.com/x",
        "https://someone@rr1.googlevideo.com/x",
        "https://elsewhere.example/googlevideo.com",
        "file:///etc/passwd",
        "googlevideo.com",
    ] {
        assert!(!hosts.holds(refused), "{refused} was taken");
    }
}

const CUT_AFTER: usize = 100_000;
const SKIPPED_OVER: i64 = 120_000;
const READ_FIRST: usize = 10;

#[test]
fn a_connection_that_dies_mid_read_resumes_on_a_fresh_url_from_the_same_byte() {
    let server = serving(|nth| match nth {
        0 => Treat::CutAfter(CUT_AFTER),
        1 => Treat::Forbid,
        _ => Treat::Whole,
    });
    let fake = Fake::locating(&server.url, "m4a", THE_FILE_LASTS as u64);

    let mut streamed = music(&fake).streamed(&a_song()).expect("a stream");
    let mut whole = Vec::new();

    streamed.read_to_end(&mut whole).expect("the whole song");

    let asked = server.asked.lock().clone();

    assert_eq!(whole, the_file());
    assert_eq!(located_calls(&fake), 2);
    assert_eq!(
        asked.last().and_then(|asked| asked.range),
        Some(CUT_AFTER as u64)
    );
}

#[test]
fn a_short_skip_over_a_lapsed_url_asks_again_and_lands_on_the_right_byte() {
    let server = serving(|nth| match nth {
        0 => Treat::CutAfter(CUT_AFTER / 2),
        1 | 2 => Treat::Forbid,
        _ => Treat::Whole,
    });
    let fake = Fake::locating(&server.url, "m4a", THE_FILE_LASTS as u64);
    let file = the_file();

    let mut streamed = music(&fake).streamed(&a_song()).expect("a stream");
    let mut first = [0; READ_FIRST];

    streamed.read_exact(&mut first).expect("the first bytes");

    let landed = streamed
        .seek(SeekFrom::Current(SKIPPED_OVER))
        .expect("a short seek forward");
    let at = usize::try_from(landed).expect("a small offset");
    let mut after = vec![0; READ_AFTER_SEEKING];

    streamed
        .read_exact(&mut after)
        .expect("bytes after the skip");

    assert_eq!(first, file[..READ_FIRST]);
    assert_eq!(landed, READ_FIRST as u64 + SKIPPED_OVER as u64);
    assert_eq!(after, file[at..at + READ_AFTER_SEEKING]);
    assert_eq!(located_calls(&fake), 2);
}

#[test]
fn a_url_asked_for_again_that_names_another_file_ends_the_stream_as_refused() {
    let server = serving(|nth| {
        if nth == 1 {
            Treat::Forbid
        } else {
            Treat::Whole
        }
    });
    let located = |ext: &str| {
        format!(
            "echo '{{\"requested_downloads\":[{{\"url\":\"{}\",\"ext\":\"{ext}\",\"filesize\":{THE_FILE_LASTS}}}]}}'",
            server.url
        )
    };
    let fake = Fake::answering(&format!(
        "n=$(cat \"$here/n\" 2>/dev/null || echo 0)\necho $((n+1)) > \"$here/n\"\nif [ \"$n\" = 0 ]; then {}; else {}; fi",
        located("m4a"),
        located("webm")
    ));

    let mut streamed = music(&fake).streamed(&a_song()).expect("a stream");
    let mut whole = Vec::new();

    streamed.read_to_end(&mut whole).expect("the whole song");
    streamed
        .seek(SeekFrom::Start(SEEKED_TO))
        .expect("a seek back");

    let refused = streamed
        .read(&mut [0; READ_AFTER_SEEKING])
        .expect_err("another file on the second ask");

    assert_eq!(refusal_in(&refused), Some((ProviderOp::Stream, 403)));
}
