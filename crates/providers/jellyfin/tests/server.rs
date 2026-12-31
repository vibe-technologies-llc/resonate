use std::{
    io::{BufRead, BufReader, Read, Seek, SeekFrom, Write},
    net::{TcpListener, TcpStream},
    sync::{Arc, mpsc},
    thread,
    time::{Duration, Instant},
};

use flate2::{Compression, write::GzEncoder};
use parking_lot::Mutex;
use resonate_core::Mbid;
use resonate_jellyfin::{
    Flavour, Id, Jellyfin, KeptSession, Named, Patience, PlaysInPlace as _, QuickConnect, Server,
};
use resonate_providers::{
    Delivery, Error, Extension, Identity, Obtained, Opened, Provider as _, ProviderOp, Unfollowed,
};

const AUDIO: &[u8] = b"fLaC and the rest of the file";
const TOKEN: &str = "token-1";
const USER_ID: &str = "0a1b2c3d";
const IMPATIENT: Duration = Duration::from_millis(400);
const STALLED_FOR: Duration = Duration::from_secs(10);
const GIVEN_UP_WELL_BEFORE: Duration = Duration::from_secs(5);
const LOWERED_CEILING: Duration = Duration::from_millis(30);
const FAR_PAST_ANY_CEILING: &str = "3600";
const ARTISTS_A_PAGE: usize = 500;
const ARTIST_PAGES_AT_MOST: usize = 40;
const BROWSED_AT_MOST: usize = 20;
const ALBUMS_OF_AN_ARTIST_AT_MOST: usize = 1000;
const SONGS_OF_AN_ALBUM_AT_MOST: usize = 2000;
const CLAIMED_TOTAL: usize = 4_000_000_000;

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
    fn json(body: &str) -> Self {
        Self {
            status: 200,
            headers: vec![("Content-Type", "application/json".to_owned())],
            body: body.as_bytes().to_vec(),
            sent: Sent::Whole,
        }
    }

    fn status(status: u16) -> Self {
        Self {
            status,
            headers: Vec::new(),
            body: Vec::new(),
            sent: Sent::Whole,
        }
    }

    fn audio() -> Self {
        Self {
            status: 200,
            headers: vec![("Content-Type", "audio/flac".to_owned())],
            body: AUDIO.to_vec(),
            sent: Sent::Whole,
        }
    }

    fn audio_from(from: usize) -> Self {
        Self {
            status: 206,
            headers: vec![
                ("Content-Type", "audio/flac".to_owned()),
                (
                    "Content-Range",
                    format!("bytes {from}-{}/{}", AUDIO.len() - 1, AUDIO.len()),
                ),
            ],
            body: AUDIO[from..].to_vec(),
            sent: Sent::Whole,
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

    fn unavailable_for(seconds: &str) -> Self {
        Self {
            status: 503,
            headers: vec![("Retry-After", seconds.to_owned())],
            ..Self::status(503)
        }
    }

    fn picture() -> Self {
        Self {
            status: 200,
            headers: vec![("Content-Type", "image/jpeg".to_owned())],
            body: b"\xff\xd8 a cover".to_vec(),
            sent: Sent::Whole,
        }
    }
}

#[derive(Clone, Debug)]
struct Asked {
    method: String,
    path: String,
    query: Vec<(String, String)>,
    authorization: Option<String>,
    emby_authorization: Option<String>,
    range: Option<usize>,
    accept_encoding: Option<String>,
    body: String,
}

impl Asked {
    fn parameter(&self, name: &str) -> Option<&str> {
        self.query
            .iter()
            .find(|(key, _)| key == name)
            .map(|(_, value)| value.as_str())
    }

    fn is(&self, method: &str, path: &str) -> bool {
        self.method == method && self.path == path
    }

    fn token(&self) -> Option<&str> {
        let one = token_in(self.authorization.as_deref());

        one.filter(|token| token_in(self.emby_authorization.as_deref()) == Some(*token))
    }

    fn is_a_stream(&self) -> bool {
        self.path.ends_with("/stream")
    }

    fn carries_the_token(&self) -> bool {
        self.token() == Some(TOKEN)
            || (self.is_a_stream() && self.parameter("api_key") == Some(TOKEN))
    }
}

fn token_in(header: Option<&str>) -> Option<&str> {
    header
        .and_then(|header| header.split_once(r#"Token=""#))
        .and_then(|(_, rest)| rest.split_once('"'))
        .map(|(token, _)| token)
}

fn unescaped(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = Vec::new();
    let mut at = 0;

    while at < bytes.len() {
        if bytes[at] == b'%'
            && let Some(byte) = text
                .get(at + 1..at + 3)
                .and_then(|hex| u8::from_str_radix(hex, 16).ok())
        {
            out.push(byte);
            at += 3;
        } else {
            out.push(bytes[at]);
            at += 1;
        }
    }
    String::from_utf8_lossy(&out).into_owned()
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

                answer(stream, &noted, answering.as_ref());
            }
        });

        Self { url, heard }
    }

    fn jellyfin(&self) -> Jellyfin {
        Jellyfin::at(Server {
            url: self.url.clone(),
            user: "listener".to_owned(),
            password: "sesame".to_owned(),
            kept: None,
        })
        .paced_apart(Duration::ZERO)
    }

    fn kept(&self) -> Jellyfin {
        Jellyfin::at(Server {
            url: self.url.clone(),
            user: "listener".to_owned(),
            password: String::new(),
            kept: Some(KeptSession {
                token: TOKEN.to_owned(),
                user: USER_ID.to_owned(),
                device: "kept-device".to_owned(),
            }),
        })
        .paced_apart(Duration::ZERO)
    }

    fn impatient(&self) -> Jellyfin {
        self.jellyfin().waiting(Patience {
            answered_within: IMPATIENT,
            broken_off_after: IMPATIENT,
            resumed_after: IMPATIENT / 8,
            ..Patience::default()
        })
    }

    fn ceilinged(&self) -> Jellyfin {
        self.jellyfin().waiting(Patience {
            longest_retry_after: LOWERED_CEILING,
            ..Patience::default()
        })
    }

    fn heard(&self) -> Vec<Asked> {
        self.heard.lock().clone()
    }

    fn heard_at(&self, path: &str) -> Vec<Asked> {
        self.heard()
            .into_iter()
            .filter(|asked| asked.path == path)
            .collect()
    }
}

fn answer(stream: TcpStream, heard: &Mutex<Vec<Asked>>, answering: &Answering) {
    let mut reader = BufReader::new(stream);
    let mut request_line = String::new();

    if reader.read_line(&mut request_line).is_err() {
        return;
    }

    let mut asked = Asked {
        method: request_line
            .split(' ')
            .next()
            .unwrap_or_default()
            .to_owned(),
        path: String::new(),
        query: Vec::new(),
        authorization: None,
        emby_authorization: None,
        range: None,
        accept_encoding: None,
        body: String::new(),
    };
    let target = request_line.split(' ').nth(1).unwrap_or_default();
    let (path, query) = target.split_once('?').unwrap_or((target, ""));

    asked.path = path.to_owned();
    asked.query = query
        .split('&')
        .filter_map(|pair| pair.split_once('='))
        .map(|(key, value)| (key.to_owned(), unescaped(value)))
        .collect();

    let mut length = 0;

    loop {
        let mut header = String::new();
        match reader.read_line(&mut header) {
            Ok(0) | Err(_) => return,
            Ok(_) if header == "\r\n" => break,

            Ok(_) => {
                let Some((name, value)) = header.split_once(':') else {
                    continue;
                };
                let value = value.trim().to_owned();
                match name.to_ascii_lowercase().as_str() {
                    "range" => {
                        asked.range = value
                            .strip_prefix("bytes=")
                            .and_then(|range| range.trim_end_matches('-').parse().ok());
                    }

                    "content-length" => length = value.parse().unwrap_or(0),
                    "authorization" => asked.authorization = Some(value),
                    "accept-encoding" => asked.accept_encoding = Some(value),
                    "x-emby-authorization" => asked.emby_authorization = Some(value),
                    _ => {}
                }
            }
        }
    }

    let mut body = vec![0; length];

    if reader.read_exact(&mut body).is_err() {
        return;
    }

    asked.body = String::from_utf8_lossy(&body).into_owned();

    let nth = heard.lock().len();
    let canned = answering(&asked, nth);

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
    match canned.sent {
        Sent::Whole => {
            let _ = stream.write_all(&canned.body);
        }

        Sent::CutAfter(bytes) => {
            let _ = stream.write_all(&canned.body[..bytes]);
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

fn within<T: Send + 'static>(limit: Duration, work: impl FnOnce() -> T + Send + 'static) -> T {
    let (sender, receiver) = mpsc::channel();

    thread::spawn(move || {
        let _ = sender.send(work());
    });
    receiver
        .recv_timeout(limit)
        .expect("the work was done within its limit")
}

fn signed_in() -> Canned {
    Canned::json(&format!(
        r#"{{"AccessToken":"{TOKEN}","User":{{"Id":"{USER_ID}","Name":"listener"}},"ServerId":"s"}}"#
    ))
}

fn items(entries: &str, total: usize) -> Canned {
    Canned::json(&format!(
        r#"{{"Items":[{entries}],"TotalRecordCount":{total},"StartIndex":0}}"#
    ))
}

fn id(id: &str) -> Id {
    Id::new(id).expect("an id")
}

fn library(asked: &Asked, _: usize) -> Canned {
    let user = format!("/Users/{USER_ID}/Items");

    if asked.is("POST", "/Users/AuthenticateByName") {
        return signed_in();
    }

    if asked.is("POST", "/Sessions/Logout") {
        return if asked.token() == Some(TOKEN) {
            Canned::status(204)
        } else {
            Canned::status(401)
        };
    }

    if !asked.carries_the_token() {
        return Canned::status(401);
    }
    match (asked.method.as_str(), asked.path.as_str()) {
        ("GET", "/Artists/AlbumArtists") => items(
            r#"{"Id":"ar-1","Name":"Example Band","Type":"MusicArtist","AlbumCount":2,"ImageTags":{"Primary":"x"}}"#,
            1,
        ),
        ("GET", "/Artists") => items(
            r#"{"Id":"ar-1","Name":"Example Band","Type":"MusicArtist"}"#,
            1,
        ),
        ("GET", path) if path == format!("{user}/ar-1") => Canned::json(
            r#"{"Id":"ar-1","Name":"Example Band","Type":"MusicArtist","AlbumCount":2,"ImageTags":{"Primary":"x"}}"#,
        ),
        ("GET", path) if path == format!("{user}/al-1") => Canned::json(
            r#"{"Id":"al-1","Name":"Low Tide","Type":"MusicAlbum","AlbumArtist":"Example Band","ProductionYear":1971,"ChildCount":2,"ImageTags":{"Primary":"y"}}"#,
        ),
        ("GET", path) if path == format!("{user}/so-1") => Canned::json(
            r#"{"Id":"so-1","Name":"Paper Boats","Type":"Audio","Artists":["Example Band"],"Album":"Low Tide","AlbumId":"al-1","AlbumPrimaryImageTag":"t","IndexNumber":1,"ParentIndexNumber":1,"RunTimeTicks":2860000000,"Container":"flac","UserData":{"IsFavorite":true}}"#,
        ),
        ("GET", path) if path == format!("{user}/so-9") => Canned::status(404),
        ("GET", path) if path == user => match asked.parameter("IncludeItemTypes") {
            Some("MusicAlbum") if asked.parameter("ArtistIds") == Some("ar-1") => items(
                r#"{"Id":"al-1","Name":"Low Tide","Type":"MusicAlbum","AlbumArtist":"Example Band","ProductionYear":1971,"ChildCount":2},
                   {"Id":"al-2","Name":"Obscured by Clouds","Type":"MusicAlbum","ProductionYear":1972}"#,
                2,
            ),

            Some("MusicAlbum") => {
                items(r#"{"Id":"al-1","Name":"Low Tide","Type":"MusicAlbum"}"#, 1)
            }

            Some("Audio") if asked.parameter("ParentId") == Some("al-1") => items(
                r#"{"Id":"so-1","Name":"Paper Boats","Type":"Audio","IndexNumber":1,"Container":"flac"},
                   {"Id":"so-2","Name":"Small Mercies","Type":"Audio","IndexNumber":2,"Container":"mp3"}"#,
                2,
            ),
            Some("Audio") if asked.parameter("ParentId") == Some("al-2") => items(
                r#"{"Id":"so-3","Name":"Wot's... Uh the Deal","Type":"Audio","IndexNumber":1}"#,
                1,
            ),
            Some("Audio") => items(r#"{"Id":"so-2","Name":"Small Mercies","Type":"Audio"}"#, 1),
            _ => Canned::status(400),
        },

        ("GET", path) if path == format!("{user}/al-2") => {
            Canned::json(r#"{"Id":"al-2","Name":"Obscured by Clouds","Type":"MusicAlbum"}"#)
        }

        ("GET", "/Audio/so-1/stream") => match asked.range {
            Some(from) => Canned::audio_from(from),
            None => Canned::audio(),
        },
        ("GET", "/Items/al-1/Images/Primary") => Canned::picture(),

        ("POST", path) if path == format!("/Users/{USER_ID}/FavoriteItems/so-1") => {
            Canned::json(r#"{"IsFavorite":true}"#)
        }

        ("DELETE", path) if path == format!("/Users/{USER_ID}/FavoriteItems/so-1") => {
            Canned::json(r#"{"IsFavorite":false}"#)
        }

        _ => Canned::status(404),
    }
}

#[test]
fn a_sign_in_names_the_build_and_a_generated_device_and_nothing_of_the_listener() {
    let fake = Fake::serving(library);

    fake.jellyfin().artists().expect("the artists");

    let sign_in = &fake.heard_at("/Users/AuthenticateByName")[0];
    let authorization = sign_in.authorization.clone().expect("an authorization");
    let body: serde_json::Value = serde_json::from_str(&sign_in.body).expect("a json body");

    assert!(
        authorization
            .starts_with(r#"MediaBrowser Client="Resonate", Device="Resonate", DeviceId=""#)
    );
    assert!(authorization.ends_with(&format!(r#"Version="{}""#, env!("CARGO_PKG_VERSION"))));
    assert_eq!(sign_in.emby_authorization.as_ref(), Some(&authorization));
    assert!(!authorization.contains("listener"));
    assert_eq!(body["Username"], "listener");
    assert_eq!(body["Pw"], "sesame");
}

#[test]
fn one_sign_in_serves_every_request_and_each_carries_its_token_never_the_password() {
    let fake = Fake::serving(library);
    let jellyfin = fake.jellyfin();

    jellyfin.artists().expect("the artists");
    jellyfin.album(&id("al-1")).expect("an album");

    assert_eq!(fake.heard_at("/Users/AuthenticateByName").len(), 1);
    assert!(
        fake.heard()
            .iter()
            .filter(|asked| asked.path != "/Users/AuthenticateByName")
            .all(|asked| asked.token() == Some(TOKEN)
                && asked.parameter("api_key").is_none()
                && !asked.query.iter().any(|(_, value)| value == "sesame"))
    );
    assert_eq!(jellyfin.flavour(), Some(Flavour::Jellyfin));
}

#[test]
fn a_servers_artists_albums_and_songs_are_browsed_by_their_ids() {
    let fake = Fake::serving(library);
    let jellyfin = fake.jellyfin();

    let artists = jellyfin.artists().expect("the artists");
    let discography = jellyfin.artist(&id("ar-1")).expect("an artist");
    let album = jellyfin.album(&id("al-1")).expect("an album");
    let song = jellyfin.song(&id("so-1")).expect("a song");

    assert_eq!(artists.len(), 1);
    assert_eq!(artists[0].name, "Example Band");
    assert_eq!(artists[0].albums, Some(2));
    assert_eq!(artists[0].cover, Some(id("ar-1")));
    assert_eq!(discography.artist.name, "Example Band");
    assert_eq!(
        discography
            .albums
            .iter()
            .map(|album| (album.name.as_str(), album.year))
            .collect::<Vec<_>>(),
        [("Low Tide", Some(1971)), ("Obscured by Clouds", Some(1972))]
    );
    assert_eq!(album.album.name, "Low Tide");
    assert_eq!(album.album.artist.as_deref(), Some("Example Band"));
    assert_eq!(album.album.cover, Some(id("al-1")));
    assert_eq!(
        album
            .songs
            .iter()
            .map(|song| (song.title.as_str(), song.track, song.suffix.as_deref()))
            .collect::<Vec<_>>(),
        [
            ("Paper Boats", Some(1), Some("flac")),
            ("Small Mercies", Some(2), Some("mp3"))
        ]
    );
    assert_eq!(song.length, Some(Duration::from_secs(286)));
    assert_eq!(song.cover, Some(id("al-1")));
    assert_eq!(song.favourite, Some(true));
}

#[test]
fn a_page_of_artists_is_followed_by_the_next_until_the_total_is_read() {
    let fake = Fake::serving(|asked, nth| {
        if asked.is("POST", "/Users/AuthenticateByName") {
            return signed_in();
        }

        let entries: Vec<String> = (0..500)
            .map(|each| format!(r#"{{"Id":"a-{nth}-{each}","Name":"Artist"}}"#))
            .collect();
        match asked.parameter("StartIndex") {
            Some("0") => items(&entries.join(","), 501),
            _ => items(r#"{"Id":"last","Name":"Last"}"#, 501),
        }
    });

    let artists = fake.jellyfin().artists().expect("the artists");

    assert_eq!(artists.len(), 501);
    assert_eq!(artists[500].id.as_str(), "last");
    assert_eq!(fake.heard_at("/Artists/AlbumArtists").len(), 2);
}

#[test]
fn a_search_asks_for_artists_albums_and_songs_by_the_words() {
    let fake = Fake::serving(library);

    let found = fake.jellyfin().search("small mercies").expect("a search");

    assert_eq!(found.artists.len(), 1);
    assert_eq!(found.albums.len(), 1);
    assert_eq!(found.songs[0].title, "Small Mercies");
    assert!(
        fake.heard()
            .iter()
            .filter(|asked| asked.method == "GET")
            .all(|asked| asked.parameter("SearchTerm") == Some("small mercies"))
    );
}

#[test]
fn an_album_or_an_artist_named_by_its_location_is_the_songs_it_holds_in_order() {
    let fake = Fake::serving(library);
    let jellyfin = fake.jellyfin();
    let album = jellyfin.location_of(&Named::Album(id("al-1")));
    let artist = jellyfin.location_of(&Named::Artist(id("ar-1")));

    let from_album = jellyfin
        .songs_of(&jellyfin.named_by(&album).expect("a named album"))
        .expect("songs");
    let from_artist = jellyfin
        .songs_of(&jellyfin.named_by(&artist).expect("a named artist"))
        .expect("songs");

    assert_eq!(album.to_uri(), "jellyfin:album/al-1");
    assert_eq!(
        from_album
            .iter()
            .map(|song| song.id.as_str())
            .collect::<Vec<_>>(),
        ["so-1", "so-2"]
    );
    assert_eq!(
        from_artist
            .iter()
            .map(|song| song.id.as_str())
            .collect::<Vec<_>>(),
        ["so-1", "so-2", "so-3"]
    );
}

fn a_crowded_artist(albums: usize, songs_in_each: usize) -> impl Fn(&Asked, usize) -> Canned {
    let user = format!("/Users/{USER_ID}/Items");

    move |asked, _| {
        if asked.is("POST", "/Users/AuthenticateByName") {
            return signed_in();
        }

        if !asked.carries_the_token() {
            return Canned::status(401);
        }
        match (asked.method.as_str(), asked.path.as_str()) {
            ("GET", path) if path == user => {
                match asked.parameter("IncludeItemTypes") {
                    Some("MusicAlbum") => {
                        let listed: Vec<String> = (0..albums)
                        .map(|each| {
                            format!(r#"{{"Id":"al-{each}","Name":"Album {each}","Type":"MusicAlbum"}}"#)
                        })
                        .collect();
                        items(&listed.join(","), albums)
                    }

                    Some("Audio") => {
                        let parent = asked.parameter("ParentId").unwrap_or_default();
                        let listed: Vec<String> = (0..songs_in_each)
                        .map(|each| {
                            format!(r#"{{"Id":"{parent}-{each}","Name":"Song {each}","Type":"Audio"}}"#)
                        })
                        .collect();
                        items(&listed.join(","), songs_in_each)
                    }

                    _ => Canned::status(400),
                }
            }

            ("GET", path) if path.starts_with(&format!("{user}/")) => {
                let item = path.rsplit('/').next().unwrap_or_default();
                let kind = if item == "ar-many" {
                    "MusicArtist"
                } else {
                    "MusicAlbum"
                };
                Canned::json(&format!(
                    r#"{{"Id":"{item}","Name":"{item}","Type":"{kind}"}}"#
                ))
            }

            _ => Canned::status(404),
        }
    }
}

fn albums_asked(fake: &Fake) -> usize {
    fake.heard()
        .iter()
        .filter(|asked| asked.parameter("IncludeItemTypes") == Some("Audio"))
        .count()
}

#[test]
fn an_artist_of_five_thousand_albums_is_refused_before_any_album_is_asked() {
    let fake = Fake::serving(a_crowded_artist(5000, 1));

    let refused = fake
        .jellyfin()
        .songs_of(&Named::Artist(id("ar-many")))
        .expect_err("an artist past the cap");

    assert!(matches!(
        refused,
        Error::TooManyAlbums {
            op: ProviderOp::Browse,
            ..
        }
    ));
    assert_eq!(albums_asked(&fake), 0);
}

#[test]
fn an_artist_whose_albums_hold_past_the_most_songs_stops_at_the_album_that_passes_it() {
    let fake = Fake::serving(a_crowded_artist(8, 2000));

    let refused = fake
        .jellyfin()
        .songs_of(&Named::Artist(id("ar-many")))
        .expect_err("songs past the cap");

    assert!(matches!(
        refused,
        Error::TooManySongs {
            op: ProviderOp::Browse,
            ..
        }
    ));
    assert_eq!(albums_asked(&fake), 6);
}

#[test]
fn a_cancel_between_albums_stops_an_artists_expansion() {
    let fake = Fake::serving(a_crowded_artist(20, 2));

    let refused = fake
        .jellyfin()
        .songs_until(&Named::Artist(id("ar-many")), &|| albums_asked(&fake) >= 2)
        .expect_err("a cancelled expansion");

    assert!(matches!(
        refused,
        Error::Cancelled {
            op: ProviderOp::Browse,
            ..
        }
    ));
    assert_eq!(albums_asked(&fake), 2);
}

#[test]
fn a_song_the_server_does_not_hold_is_the_refusal_it_carries() {
    let fake = Fake::serving(library);

    assert!(matches!(
        fake.jellyfin().song(&id("so-9")),
        Err(Error::Refused {
            status: 404,
            op: ProviderOp::Browse,
            ..
        })
    ));
}

#[test]
fn an_id_that_would_leave_its_path_is_never_asked() {
    let fake = Fake::serving(library);

    assert!(matches!(
        fake.jellyfin().song(&id("../../System/Info")),
        Err(Error::Unreadable { .. })
    ));
    assert!(fake.heard().is_empty());
}

#[test]
fn a_wrong_password_is_the_listener_unwelcome_at_the_sign_in() {
    let fake = Fake::serving(|_, _| Canned::status(401));

    assert!(matches!(
        fake.jellyfin().artists(),
        Err(Error::Unwelcome {
            op: ProviderOp::SignIn,
            code: 401,
            ..
        })
    ));
    assert_eq!(fake.heard().len(), 1);
}

#[test]
fn a_token_the_server_turned_down_is_signed_in_for_again_once() {
    let signed = Arc::new(Mutex::new(0));
    let counted = Arc::clone(&signed);
    let fake = Fake::serving(move |asked, _| {
        if asked.is("POST", "/Users/AuthenticateByName") {
            *counted.lock() += 1;
            return signed_in();
        }

        if *counted.lock() < 2 {
            return Canned::status(401);
        }
        library(asked, 0)
    });

    let artists = fake.jellyfin().artists().expect("the artists");

    assert_eq!(artists.len(), 1);
    assert_eq!(*signed.lock(), 2);
}

#[test]
fn a_kept_session_is_asked_with_its_token_and_never_signs_in() {
    let fake = Fake::serving(library);

    let artists = fake.kept().artists().expect("the artists");

    assert_eq!(artists.len(), 1);
    assert!(fake.heard_at("/Users/AuthenticateByName").is_empty());
    assert!(
        fake.heard()
            .iter()
            .all(|asked| asked.token() == Some(TOKEN) && asked.parameter("api_key").is_none())
    );
}

#[test]
fn a_kept_token_turned_away_is_the_account_turned_away_and_not_a_new_sign_in() {
    let fake = Fake::serving(|_, _| Canned::status(401));

    assert!(matches!(
        fake.kept().artists(),
        Err(Error::Unwelcome {
            op: ProviderOp::SignIn,
            code: 401,
            ..
        })
    ));
    assert!(fake.heard_at("/Users/AuthenticateByName").is_empty());
    assert_eq!(fake.heard().len(), 1);
}

#[test]
fn a_token_turned_down_twice_is_a_refusal_and_not_a_loop() {
    let fake = Fake::serving(|asked, _| {
        if asked.is("POST", "/Users/AuthenticateByName") {
            return signed_in();
        }
        Canned::status(401)
    });

    assert!(matches!(
        fake.jellyfin().artists(),
        Err(Error::Refused { status: 401, .. })
    ));
    assert_eq!(fake.heard_at("/Users/AuthenticateByName").len(), 2);
}

#[test]
fn an_emby_server_that_lacks_the_plain_route_is_signed_in_to_under_its_own() {
    let fake = Fake::serving(|asked, nth| match asked.path.strip_prefix("/emby") {
        Some(path) => {
            let mut under = asked.clone();

            under.path = path.to_owned();
            library(&under, nth)
        }

        None => Canned::status(404),
    });
    let jellyfin = fake.jellyfin();

    let artists = jellyfin.artists().expect("the artists");

    assert_eq!(artists.len(), 1);
    assert_eq!(jellyfin.flavour(), Some(Flavour::Emby));
    assert_eq!(
        fake.heard()
            .iter()
            .map(|asked| asked.path.as_str())
            .collect::<Vec<_>>(),
        [
            "/Users/AuthenticateByName",
            "/emby/Users/AuthenticateByName",
            "/emby/Artists/AlbumArtists"
        ]
    );
    assert!(
        fake.heard_at("/emby/Users/AuthenticateByName")[0]
            .emby_authorization
            .is_some()
    );
}

#[test]
fn an_address_that_names_the_emby_route_is_signed_in_to_there_alone() {
    let fake = Fake::serving(|asked, nth| match asked.path.strip_prefix("/emby") {
        Some(path) => {
            let mut under = asked.clone();

            under.path = path.to_owned();
            library(&under, nth)
        }

        None => Canned::status(404),
    });
    let jellyfin = Jellyfin::at(Server {
        url: format!("{}/emby/", fake.url),
        user: "listener".to_owned(),
        password: "sesame".to_owned(),
        kept: None,
    });

    jellyfin.artists().expect("the artists");

    assert_eq!(fake.heard()[0].path, "/emby/Users/AuthenticateByName");
    assert_eq!(jellyfin.flavour(), Some(Flavour::Emby));
}

#[test]
fn a_page_where_the_servers_document_was_asked_is_not_the_service() {
    let fake = Fake::serving(|_, _| Canned {
        status: 200,
        headers: vec![("Content-Type", "text/html".to_owned())],
        body: b"<!DOCTYPE html><html>a router</html>".to_vec(),
        sent: Sent::Whole,
    });

    assert!(matches!(
        fake.jellyfin().artists(),
        Err(Error::NotTheService {
            op: ProviderOp::SignIn,
            ..
        })
    ));
}

#[test]
fn a_server_asking_to_be_asked_later_is_asked_again_and_then_answers() {
    let fake = Fake::serving(|asked, nth| {
        if asked.is("POST", "/Users/AuthenticateByName") {
            return signed_in();
        }

        if nth < 3 {
            return Canned {
                status: 503,
                headers: vec![("Retry-After", "0".to_owned())],
                body: Vec::new(),
                sent: Sent::Whole,
            };
        }
        library(asked, nth)
    });

    assert_eq!(fake.jellyfin().artists().expect("the artists").len(), 1);
}

#[test]
fn a_server_that_never_answers_is_given_up_within_the_patience() {
    let listener = TcpListener::bind("127.0.0.1:0").expect("a local port");
    let url = format!("http://{}", listener.local_addr().expect("an address"));

    thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            thread::sleep(Duration::from_secs(10));
            drop(stream);
        }
    });

    let jellyfin = Jellyfin::at(Server {
        url,
        user: "listener".to_owned(),
        password: "sesame".to_owned(),
        kept: None,
    })
    .waiting(Patience {
        answered_within: IMPATIENT,
        broken_off_after: IMPATIENT,
        resumed_after: IMPATIENT / 8,
        ..Patience::default()
    });
    let started = std::time::Instant::now();

    let refused = jellyfin.artists();

    assert!(matches!(refused, Err(Error::Io { .. })));
    assert!(started.elapsed() < Duration::from_secs(5));
}

#[test]
fn a_song_is_streamed_as_stored_and_a_seek_back_asks_the_server_from_there() {
    let fake = Fake::serving(library);
    let mut streamed = fake.impatient().streamed(&id("so-1")).expect("a stream");
    let mut whole = Vec::new();

    streamed.read_to_end(&mut whole).expect("the whole file");
    streamed.seek(SeekFrom::Start(5)).expect("a seek");

    let mut rest = Vec::new();

    streamed.read_to_end(&mut rest).expect("the rest");

    assert_eq!(whole, AUDIO);
    assert_eq!(rest, &AUDIO[5..]);
    assert_eq!(streamed.length(), Some(AUDIO.len() as u64));
    assert_eq!(streamed.media_type.as_deref(), Some("audio/flac"));

    let asked = fake.heard_at("/Audio/so-1/stream");

    assert_eq!(asked[0].parameter("static"), Some("true"));
    assert_eq!(asked[0].parameter("api_key"), Some(TOKEN));
    assert_eq!(asked[1].parameter("api_key"), Some(TOKEN));
    assert_eq!(asked[1].range, Some(5));
}

#[test]
fn the_token_is_in_a_query_only_where_a_stream_is_reopened_by_its_address() {
    let fake = Fake::serving(library);
    let jellyfin = fake.kept();

    jellyfin.artists().expect("the artists");
    jellyfin.album(&id("al-1")).expect("an album");
    jellyfin.search("low tide").expect("a search");
    jellyfin.cover(&id("al-1"), 300).expect("a cover");
    jellyfin.favour(&id("so-1"), true).expect("a favourite");
    jellyfin.favour(&id("so-1"), false).expect("a favourite");
    jellyfin.streamed(&id("so-1")).expect("a stream");

    let heard = fake.heard();

    assert!(heard.len() > 8);

    for asked in &heard {
        assert_eq!(asked.token(), Some(TOKEN), "{asked:?}");
        assert_eq!(
            asked.parameter("api_key").is_some(),
            asked.is_a_stream(),
            "{asked:?}"
        );
    }
}

#[test]
fn no_error_names_the_token_whichever_way_a_request_failed() {
    let fake = Fake::serving(library);
    let jellyfin = fake.kept();

    let missing = jellyfin.song(&id("so-9")).expect_err("a missing song");
    let stream = jellyfin
        .streamed(&id("so-9"))
        .err()
        .expect("a stream the server does not hold");

    for error in [&missing, &stream] {
        assert!(!format!("{error}").contains(TOKEN), "{error}");
        assert!(!format!("{error:?}").contains(TOKEN), "{error:?}");
    }

    let dropped = Server {
        url: "127.0.0.1:1".to_owned(),
        user: String::new(),
        password: String::new(),
        kept: Some(KeptSession {
            token: TOKEN.to_owned(),
            user: USER_ID.to_owned(),
            device: "kept-device".to_owned(),
        }),
    };
    let unreachable = Jellyfin::at(dropped)
        .streamed(&id("so-1"))
        .err()
        .expect("a server nobody answers");

    assert!(!format!("{unreachable}").contains(TOKEN), "{unreachable}");
    assert!(
        !format!("{unreachable:?}").contains(TOKEN),
        "{unreachable:?}"
    );
}

#[test]
fn a_password_sign_in_names_the_device_this_install_keeps_on_every_launch() {
    let fake = Fake::serving(library);
    let told = Arc::new(Mutex::new(Vec::new()));
    let noted = Arc::clone(&told);

    let minted = fake
        .jellyfin()
        .keeping_device(None, move |device| noted.lock().push(device.to_owned()));

    minted.artists().expect("the artists");

    let device = told.lock().first().cloned().expect("a minted device");

    fake.jellyfin()
        .keeping_device(Some(&device), |_| {
            panic!("a kept device is not minted again")
        })
        .artists()
        .expect("the artists again");

    let signed = fake.heard_at("/Users/AuthenticateByName");

    assert_eq!(signed.len(), 2);
    assert_eq!(signed[0].authorization, signed[1].authorization);
    assert!(
        signed[1]
            .authorization
            .as_deref()
            .is_some_and(|header| header.contains(&format!(r#"DeviceId="{device}""#)))
    );
}

#[test]
fn two_installs_signing_in_as_one_user_name_devices_of_their_own() {
    let fake = Fake::serving(library);

    fake.jellyfin().artists().expect("the first install");
    fake.jellyfin().artists().expect("the second install");

    let signed = fake.heard_at("/Users/AuthenticateByName");

    assert_ne!(signed[0].authorization, signed[1].authorization);
}

#[test]
fn a_kept_session_is_logged_out_with_its_token_in_the_header() {
    let fake = Fake::serving(library);

    fake.kept().log_out().expect("logged out");

    let heard = fake.heard();

    assert_eq!(heard.len(), 1);
    assert!(heard[0].is("POST", "/Sessions/Logout"));
    assert_eq!(heard[0].token(), Some(TOKEN));
    assert!(heard[0].query.is_empty());
}

#[test]
fn a_session_signed_in_by_password_is_logged_out_and_a_fresh_one_never_signs_in_to_log_out() {
    let fake = Fake::serving(library);
    let jellyfin = fake.jellyfin();

    jellyfin.log_out().expect("nothing to log out");

    assert!(fake.heard().is_empty());

    jellyfin.artists().expect("the artists");
    jellyfin.log_out().expect("logged out");

    let heard = fake.heard();

    assert!(
        heard
            .last()
            .expect("a request")
            .is("POST", "/Sessions/Logout")
    );
    assert_eq!(heard.last().and_then(Asked::token), Some(TOKEN));
    assert_eq!(fake.heard_at("/Users/AuthenticateByName").len(), 1);

    jellyfin.artists().expect("signed in again");

    assert_eq!(fake.heard_at("/Users/AuthenticateByName").len(), 2);
}

#[test]
fn a_log_out_the_server_refuses_is_the_refusal_it_carries() {
    let fake = Fake::serving(|_, _| Canned::status(500));
    let jellyfin = fake.kept();

    assert!(matches!(
        jellyfin.log_out(),
        Err(Error::Refused { status: 500, .. })
    ));
}

fn is_redirected_elsewhere(error: &Error, asked: ProviderOp) -> bool {
    matches!(
        error,
        Error::Redirected {
            op,
            redirect: Unfollowed::ElsewhereThanAsked,
            ..
        } if *op == asked
    )
}

#[test]
fn a_stream_or_a_cover_redirected_to_another_port_is_refused_and_that_port_is_never_asked() {
    let elsewhere = Fake::serving(library);
    let away = elsewhere.url.clone();
    let fake = Fake::serving(move |asked, nth| {
        if asked.path.starts_with("/Audio/") || asked.path.starts_with("/Items/al-1/Images") {
            Canned::redirecting_to(&format!("{away}{}", asked.path))
        } else {
            library(asked, nth)
        }
    });
    let jellyfin = fake.jellyfin();

    let stream = jellyfin
        .streamed(&id("so-1"))
        .err()
        .expect("the stream's redirect is refused");
    let cover = jellyfin
        .cover(&id("al-1"), 300)
        .expect_err("the cover's redirect is refused");

    assert!(
        is_redirected_elsewhere(&stream, ProviderOp::Stream),
        "{stream:?}"
    );
    assert!(
        is_redirected_elsewhere(&cover, ProviderOp::Cover),
        "{cover:?}"
    );
    assert!(stream.is_the_provider_away());
    assert_eq!(fake.heard_at("/Audio/so-1/stream").len(), 1);
    assert!(elsewhere.heard().is_empty());
}

#[test]
fn a_stream_redirected_within_the_server_is_followed_with_its_range() {
    let fake = Fake::serving(|asked, nth| {
        let moved = asked.parameter("moved").is_some();
        match asked.path.as_str() {
            "/Audio/so-1/stream" if !moved => {
                Canned::redirecting_to(&format!("/Audio/so-1/stream?moved=1&api_key={TOKEN}"))
            }

            _ => library(asked, nth),
        }
    });

    let mut streamed = fake.impatient().streamed(&id("so-1")).expect("a stream");
    let mut whole = Vec::new();

    streamed.read_to_end(&mut whole).expect("the whole file");
    streamed.seek(SeekFrom::Start(5)).expect("a seek");

    let mut rest = Vec::new();

    streamed.read_to_end(&mut rest).expect("the rest");

    let asked = fake.heard_at("/Audio/so-1/stream");
    let moved: Vec<Option<&str>> = asked.iter().map(|asked| asked.parameter("moved")).collect();

    assert_eq!(whole, AUDIO);
    assert_eq!(rest, &AUDIO[5..]);
    assert_eq!(moved, [None, Some("1"), None, Some("1")]);
    assert_eq!(asked[2].range, Some(5));
    assert_eq!(asked[3].range, Some(5));
}

fn gzipped(body: &[u8]) -> Vec<u8> {
    let mut encoder = GzEncoder::new(Vec::new(), Compression::default());

    encoder.write_all(body).expect("writes to memory");
    encoder.finish().expect("finishes in memory")
}

fn coded_as_asked(asked: &Asked) -> Canned {
    let offers_gzip = asked
        .accept_encoding
        .as_deref()
        .is_some_and(|offered| offered.contains("gzip"));

    if !offers_gzip {
        return match asked.range {
            Some(from) => Canned::audio_from(from),
            None => Canned::audio(),
        };
    }

    let coded = gzipped(AUDIO);
    let from = asked.range.unwrap_or_default();
    let mut headers = vec![
        ("Content-Type", "audio/flac".to_owned()),
        ("Content-Encoding", "gzip".to_owned()),
    ];

    if from > 0 {
        headers.push((
            "Content-Range",
            format!("bytes {from}-{}/{}", coded.len() - 1, coded.len()),
        ));
    }
    Canned {
        status: if from > 0 { 206 } else { 200 },
        headers,
        body: coded[from..].to_vec(),
        sent: Sent::Whole,
    }
}

#[test]
fn a_song_from_a_server_offering_gzip_is_asked_uncoded_from_the_first_request_and_seeks_within_its_length()
 {
    let fake = Fake::serving(|asked, nth| {
        if asked.path == "/Audio/so-1/stream" {
            return coded_as_asked(asked);
        }
        library(asked, nth)
    });
    let mut streamed = fake.impatient().streamed(&id("so-1")).expect("a stream");
    let mut head = [0; 9];

    streamed.read_exact(&mut head).expect("the head");
    streamed.seek(SeekFrom::Start(5)).expect("a seek back");

    let mut rest = Vec::new();

    streamed.read_to_end(&mut rest).expect("the rest");

    assert!(streamed.is_seekable());
    assert_eq!(streamed.length(), Some(AUDIO.len() as u64));
    assert_eq!(head, AUDIO[..9]);
    assert_eq!(rest, &AUDIO[5..]);

    let asked = fake.heard_at("/Audio/so-1/stream");

    assert_eq!(
        asked.iter().map(|asked| asked.range).collect::<Vec<_>>(),
        [None, Some(5)]
    );
    assert!(
        asked
            .iter()
            .all(|asked| asked.accept_encoding.as_deref() == Some("identity")),
        "{asked:?}"
    );
}

#[test]
fn an_error_document_answering_a_stream_is_unreadable_rather_than_streamed() {
    let fake = Fake::serving(|asked, nth| {
        if asked.path.starts_with("/Audio/") {
            return Canned::json(r#"{"title":"Bad Request"}"#);
        }
        library(asked, nth)
    });

    assert!(matches!(
        fake.jellyfin().streamed(&id("so-1")),
        Err(Error::Unreadable {
            op: ProviderOp::Stream,
            ..
        })
    ));
}

#[test]
fn a_cover_is_asked_for_by_the_name_the_server_gives_it_at_a_size() {
    let fake = Fake::serving(library);
    let jellyfin = fake.jellyfin();

    let named = jellyfin
        .cover_of(&Named::Song(id("so-1")))
        .expect("a cover name");
    let bytes = jellyfin.cover(&named, 300).expect("a cover");

    assert_eq!(named, id("al-1"));
    assert_eq!(bytes, b"\xff\xd8 a cover");

    let asked = &fake.heard_at("/Items/al-1/Images/Primary")[0];

    assert_eq!(asked.parameter("maxWidth"), Some("300"));
    assert_eq!(asked.parameter("maxHeight"), Some("300"));
    assert_eq!(
        jellyfin.cover_of(&Named::Album(id("al-1"))).ok(),
        Some(id("al-1"))
    );
}

#[test]
fn a_cover_the_server_does_not_hold_is_the_refusal_it_carries() {
    let fake = Fake::serving(library);

    assert!(matches!(
        fake.jellyfin().cover(&id("al-9"), 300),
        Err(Error::Refused {
            status: 404,
            op: ProviderOp::Cover,
            ..
        })
    ));
}

#[test]
fn a_song_is_marked_a_favourite_and_taken_out_through_the_users_own_favourites() {
    let fake = Fake::serving(library);
    let jellyfin = fake.jellyfin();

    jellyfin.favour(&id("so-1"), true).expect("marked");
    jellyfin.favour(&id("so-1"), false).expect("unmarked");

    let path = format!("/Users/{USER_ID}/FavoriteItems/so-1");
    let asked = fake.heard_at(&path);

    assert_eq!(
        asked
            .iter()
            .map(|asked| asked.method.as_str())
            .collect::<Vec<_>>(),
        ["POST", "DELETE"]
    );
    assert!(jellyfin.keeps_favourites());
}

#[test]
fn a_song_the_server_will_not_mark_is_the_refusal_it_carries() {
    let fake = Fake::serving(library);

    assert!(matches!(
        fake.jellyfin().favour(&id("so-9"), true),
        Err(Error::Refused {
            status: 404,
            op: ProviderOp::Favourite,
            ..
        })
    ));
}

#[test]
fn the_first_page_is_the_servers_artists() {
    let fake = Fake::serving(library);

    let first = fake.jellyfin().first_page().expect("a first page");

    assert_eq!(first.artists.len(), 1);
    assert!(first.songs.is_empty());
}

const SECRET: &str = "quick-secret";
const CODE: &str = "123456";

fn initiated() -> Canned {
    Canned::json(&format!(
        r#"{{"Authenticated":false,"Secret":"{SECRET}","Code":"{CODE}","DeviceId":"d"}}"#
    ))
}

fn connected(approved: bool) -> Canned {
    Canned::json(&format!(
        r#"{{"Authenticated":{approved},"Secret":"{SECRET}","Code":"{CODE}"}}"#
    ))
}

fn signed_in_by_quick_connect() -> Canned {
    Canned::json(&format!(
        r#"{{"AccessToken":"{TOKEN}","User":{{"Id":"{USER_ID}","Name":"listener"}},"ServerId":"s"}}"#
    ))
}

fn quick_connect(approved_after: usize) -> (Fake, Arc<Mutex<usize>>) {
    let polled = Arc::new(Mutex::new(0));
    let counted = Arc::clone(&polled);
    let fake = Fake::serving(move |asked, _| {
        if asked.is("GET", "/QuickConnect/Enabled") {
            return Canned::json("true");
        }

        if asked.is("POST", "/QuickConnect/Initiate") {
            return initiated();
        }

        if asked.is("GET", "/QuickConnect/Connect") && asked.parameter("secret") == Some(SECRET) {
            let mut polled = counted.lock();

            *polled += 1;
            return connected(*polled > approved_after);
        }

        if asked.is("POST", "/Users/AuthenticateWithQuickConnect") {
            return signed_in_by_quick_connect();
        }
        Canned::status(404)
    });
    (fake, polled)
}

fn asking(fake: &Fake) -> QuickConnect {
    QuickConnect::at(&fake.url).asked_every(Duration::from_millis(5))
}

#[test]
fn a_code_approved_elsewhere_signs_in_and_yields_the_session_the_device_was_issued() {
    let (fake, polled) = quick_connect(2);
    let asking = asking(&fake);

    assert!(asking.offered().expect("asked whether it is offered"));

    let approving = asking.begun().expect("a code");
    let signed = asking
        .approved(&approving, &|| false)
        .expect("an answer")
        .expect("signed in");

    assert_eq!(approving.code, CODE);
    assert_eq!(signed.name, "listener");
    assert_eq!(signed.session.token, TOKEN);
    assert_eq!(signed.session.user, USER_ID);
    assert_eq!(*polled.lock(), 3);

    let initiated = fake.heard_at("/QuickConnect/Initiate");
    let named = initiated[0]
        .authorization
        .clone()
        .expect("an authorization");

    assert!(
        named.contains(&format!(r#"DeviceId="{}""#, signed.session.device)),
        "{named}"
    );

    let authenticated = fake.heard_at("/Users/AuthenticateWithQuickConnect");

    assert!(
        authenticated[0].body.contains(SECRET),
        "{}",
        authenticated[0].body
    );
    assert!(authenticated[0].authorization.is_some());
}

#[test]
fn a_code_never_approved_lapses_and_keeps_nothing() {
    let (fake, _) = quick_connect(usize::MAX);
    let lapsing = asking(&fake).lapsing_after(Duration::from_millis(60));
    let approving = lapsing.begun().expect("a code");

    assert!(matches!(
        lapsing.approved(&approving, &|| false),
        Err(Error::AuthorizationLapsed { .. })
    ));
    assert!(
        fake.heard_at("/Users/AuthenticateWithQuickConnect")
            .is_empty()
    );

    let forgotten = Fake::serving(|asked, _| {
        if asked.is("POST", "/QuickConnect/Initiate") {
            return initiated();
        }
        Canned::status(404)
    });
    let asked_again = asking(&forgotten);
    let approving = asked_again.begun().expect("a code");

    assert!(matches!(
        asked_again.approved(&approving, &|| false),
        Err(Error::AuthorizationLapsed { .. })
    ));
}

#[test]
fn a_cancel_ends_the_wait_and_keeps_nothing() {
    let (fake, polled) = quick_connect(usize::MAX);
    let asking = asking(&fake);
    let approving = asking.begun().expect("a code");
    let heard = Arc::clone(&polled);

    let answered = asking.approved(&approving, &move || *heard.lock() >= 1);

    assert!(matches!(answered, Ok(None)), "{answered:?}");
    assert!(
        fake.heard_at("/Users/AuthenticateWithQuickConnect")
            .is_empty()
    );
}

#[test]
fn quick_connect_is_not_offered_by_emby_or_a_server_with_it_off_or_one_answering_a_page() {
    for answer in ["false", "<html><body>Sign in</body></html>", "null"] {
        let fake = Fake::serving(move |_, _| Canned::json(answer));

        assert!(!asking(&fake).offered().expect("asked"), "{answer}");
    }

    let missing = Fake::serving(|_, _| Canned::status(404));

    assert!(!asking(&missing).offered().expect("asked"));

    let emby = Fake::serving(|_, _| Canned::json("true"));

    assert!(
        !QuickConnect::at(&format!("{}/emby", emby.url))
            .offered()
            .expect("asked")
    );
    assert!(emby.heard().is_empty());
}

#[test]
fn an_older_server_is_begun_with_get() {
    let fake = Fake::serving(
        |asked, _| match (asked.method.as_str(), asked.path.as_str()) {
            ("POST", "/QuickConnect/Initiate") => Canned::status(405),
            ("GET", "/QuickConnect/Initiate") => initiated(),
            _ => Canned::status(404),
        },
    );

    let approving = asking(&fake).begun().expect("a code");

    assert_eq!(approving.code, CODE);

    let asked = fake.heard_at("/QuickConnect/Initiate");

    assert_eq!(asked.len(), 2);
    assert!(asked[1].authorization.is_some());
}

#[test]
fn a_code_refused_by_the_server_is_denied_and_the_secret_never_reaches_debug() {
    let refusing = Fake::serving(|_, _| Canned::status(401));

    assert!(matches!(
        asking(&refusing).begun(),
        Err(Error::AuthorizationDenied { .. })
    ));

    let (fake, _) = quick_connect(0);
    let approving = asking(&fake).begun().expect("a code");
    let shown = format!("{approving:?}");

    assert!(!shown.contains(SECRET), "{shown}");
    assert!(shown.contains(CODE), "{shown}");
}

fn a_vast_library(asked: &Asked, _: usize) -> Canned {
    if asked.is("POST", "/Users/AuthenticateByName") {
        return signed_in();
    }

    if !asked.carries_the_token() {
        return Canned::status(401);
    }

    let user = format!("/Users/{USER_ID}/Items");
    let limit: usize = asked
        .parameter("Limit")
        .and_then(|limit| limit.parse().ok())
        .unwrap_or_default();
    let entries = |kind: &str| {
        (0..limit)
            .map(|each| {
                format!(r#"{{"Id":"{kind}-{each}","Name":"{kind} {each}","Type":"{kind}"}}"#)
            })
            .collect::<Vec<_>>()
            .join(",")
    };

    match (asked.method.as_str(), asked.path.as_str()) {
        ("GET", "/Artists/AlbumArtists" | "/Artists") => {
            items(&entries("MusicArtist"), CLAIMED_TOTAL)
        }

        ("GET", path) if path == format!("{user}/ar-1") => {
            Canned::json(r#"{"Id":"ar-1","Name":"Example Band","Type":"MusicArtist"}"#)
        }

        ("GET", path) if path == format!("{user}/al-1") => {
            Canned::json(r#"{"Id":"al-1","Name":"Low Tide","Type":"MusicAlbum"}"#)
        }

        ("GET", path) if path == user => match asked.parameter("IncludeItemTypes") {
            Some("MusicAlbum") => items(&entries("MusicAlbum"), CLAIMED_TOTAL),
            Some("Audio") => items(&entries("Audio"), CLAIMED_TOTAL),
            _ => Canned::status(400),
        },
        _ => Canned::status(404),
    }
}

fn limits_asked(fake: &Fake, kind: &str) -> Vec<Option<String>> {
    fake.heard()
        .iter()
        .filter(|asked| asked.parameter("IncludeItemTypes") == Some(kind))
        .map(|asked| asked.parameter("Limit").map(str::to_owned))
        .collect()
}

#[test]
fn a_server_answering_a_full_page_of_artists_for_ever_is_asked_for_the_most_pages_and_no_more() {
    let fake = Fake::serving(a_vast_library);
    let jellyfin = fake.jellyfin();

    let artists = within(Duration::from_secs(60), move || jellyfin.artists()).expect("the artists");
    let starts: Vec<_> = fake
        .heard_at("/Artists/AlbumArtists")
        .iter()
        .map(|asked| asked.parameter("StartIndex").map(str::to_owned))
        .collect();

    assert_eq!(artists.len(), ARTIST_PAGES_AT_MOST * ARTISTS_A_PAGE);
    assert_eq!(
        starts,
        (0..ARTIST_PAGES_AT_MOST)
            .map(|page| Some((page * ARTISTS_A_PAGE).to_string()))
            .collect::<Vec<_>>()
    );
}

#[test]
fn an_artist_claiming_endless_albums_is_asked_for_the_most_albums_in_one_request() {
    let fake = Fake::serving(a_vast_library);

    let discography = fake.jellyfin().artist(&id("ar-1")).expect("an artist");

    assert_eq!(discography.albums.len(), ALBUMS_OF_AN_ARTIST_AT_MOST);
    assert_eq!(
        limits_asked(&fake, "MusicAlbum"),
        [Some(ALBUMS_OF_AN_ARTIST_AT_MOST.to_string())]
    );
}

#[test]
fn an_album_claiming_endless_songs_is_asked_for_the_most_songs_in_one_request() {
    let fake = Fake::serving(a_vast_library);

    let album = fake.jellyfin().album(&id("al-1")).expect("an album");

    assert_eq!(album.songs.len(), SONGS_OF_AN_ALBUM_AT_MOST);
    assert_eq!(
        limits_asked(&fake, "Audio"),
        [Some(SONGS_OF_AN_ALBUM_AT_MOST.to_string())]
    );
}

#[test]
fn a_search_over_a_vast_library_asks_for_the_most_of_each_kind_and_gets_no_more() {
    let fake = Fake::serving(a_vast_library);

    let found = fake.jellyfin().search("slow water").expect("a search");
    let limits: Vec<_> = fake
        .heard()
        .iter()
        .filter(|asked| asked.parameter("SearchTerm").is_some())
        .map(|asked| asked.parameter("Limit").map(str::to_owned))
        .collect();

    assert_eq!(found.artists.len(), BROWSED_AT_MOST);
    assert_eq!(found.albums.len(), BROWSED_AT_MOST);
    assert_eq!(found.songs.len(), BROWSED_AT_MOST);
    assert_eq!(limits, vec![Some(BROWSED_AT_MOST.to_string()); 3]);
}

#[test]
fn a_retry_after_past_the_ceiling_is_waited_only_to_the_ceiling() {
    let fake = Fake::serving(|asked, nth| {
        if nth == 1 {
            return Canned::unavailable_for(FAR_PAST_ANY_CEILING);
        }
        library(asked, nth)
    });
    let jellyfin = fake.ceilinged();
    let started = Instant::now();

    let artists = within(GIVEN_UP_WELL_BEFORE, move || jellyfin.artists()).expect("the artists");

    assert_eq!(artists.len(), 1);
    assert!(started.elapsed() < GIVEN_UP_WELL_BEFORE);
    assert_eq!(fake.heard_at("/Artists/AlbumArtists").len(), 2);
}

#[test]
fn an_answer_that_stalls_part_way_is_given_up_within_its_deadline() {
    let fake = Fake::serving(|asked, nth| {
        if asked.path == "/Artists/AlbumArtists" {
            return library(asked, nth).sent(Sent::StallingAfter(8));
        }
        library(asked, nth)
    });
    let started = Instant::now();

    let refused = fake.impatient().artists();

    assert!(started.elapsed() < GIVEN_UP_WELL_BEFORE);
    assert!(matches!(
        refused,
        Err(Error::Io {
            op: ProviderOp::Browse,
            ..
        })
    ));
}

#[test]
fn an_answer_cut_off_part_way_is_an_error_and_never_a_shorter_list() {
    let fake = Fake::serving(|asked, nth| {
        if asked.path == "/Artists/AlbumArtists" {
            return library(asked, nth).sent(Sent::CutAfter(8));
        }
        library(asked, nth)
    });

    let refused = fake.impatient().artists();

    assert!(matches!(
        refused,
        Err(Error::Io {
            op: ProviderOp::Browse,
            ..
        })
    ));
}

#[test]
fn a_stream_that_stalls_part_way_is_broken_off_rather_than_held() {
    let half = AUDIO.len() / 2;
    let fake = Fake::serving(move |asked, nth| {
        if asked.is_a_stream() {
            return Canned::audio().sent(Sent::StallingAfter(half));
        }
        library(asked, nth)
    });
    let started = Instant::now();
    let mut streamed = fake.impatient().streamed(&id("so-1")).expect("a stream");
    let mut bytes = Vec::new();

    let broken_off = streamed.read_to_end(&mut bytes);

    assert!(broken_off.is_err());
    assert_eq!(bytes, AUDIO[..half]);
    assert!(started.elapsed() < GIVEN_UP_WELL_BEFORE);
}

#[test]
fn a_stream_cut_off_part_way_is_asked_for_again_from_where_it_stopped() {
    let half = AUDIO.len() / 2;
    let fake = Fake::serving(move |asked, nth| match (asked.is_a_stream(), asked.range) {
        (true, Some(from)) => Canned::audio_from(from),
        (true, None) => Canned::audio().sent(Sent::CutAfter(half)),
        _ => library(asked, nth),
    });
    let mut streamed = fake.impatient().streamed(&id("so-1")).expect("a stream");
    let mut bytes = Vec::new();

    streamed.read_to_end(&mut bytes).expect("the whole file");

    let ranges: Vec<_> = fake
        .heard_at("/Audio/so-1/stream")
        .iter()
        .map(|asked| asked.range)
        .collect();

    assert_eq!(bytes, AUDIO);
    assert_eq!(ranges, [None, Some(half)]);
}

#[test]
fn a_stream_that_keeps_coming_is_read_however_long_it_takes_in_all() {
    let fake = Fake::serving(|asked, nth| {
        if asked.is_a_stream() {
            return Canned::audio().sent(Sent::Dripping {
                bytes: 4,
                apart: IMPATIENT / 4,
            });
        }
        library(asked, nth)
    });
    let started = Instant::now();
    let mut streamed = fake.impatient().streamed(&id("so-1")).expect("a stream");
    let mut bytes = Vec::new();

    streamed.read_to_end(&mut bytes).expect("the whole file");

    assert!(started.elapsed() > IMPATIENT);
    assert_eq!(bytes, AUDIO);
}

const PAPER_BOATS: &str = "83d91898-7763-47d7-b03b-b92132375c47";
const LISTINGS_A_PAGE: usize = 100;
const LISTING_PAGES_AT_MOST: usize = 5;

fn wanted() -> Identity {
    Identity {
        artist: Some("Example Band".to_owned()),
        length: Some(Duration::from_secs(286)),
        ..Identity::named("Paper Boats")
    }
}

fn holding(listed: &'static str, total: usize) -> impl Fn(&Asked, usize) -> Canned {
    move |asked, nth| {
        if asked.parameter("SearchTerm").is_some() && asked.carries_the_token() {
            return items(listed, total);
        }
        library(asked, nth)
    }
}

fn taken(obtained: Obtained) -> (String, Extension, Vec<u8>) {
    let Obtained::Found(Delivery::Stream {
        key,
        extension,
        opening,
    }) = obtained
    else {
        panic!("the server holds the song");
    };
    let Opened::Reading { mut reader, length } = opening.open().expect("the song opens") else {
        panic!("the song is still there");
    };
    let mut bytes = Vec::new();

    reader.read_to_end(&mut bytes).expect("the whole song");

    assert_eq!(length, Some(bytes.len() as u64));
    (key.into(), extension, bytes)
}

#[test]
fn a_song_named_alike_is_delivered_as_the_server_stores_it() {
    let fake = Fake::serving(holding(
        r#"{"Id":"so-7","Name":"Paper Boats","Artists":["Another Band"],"RunTimeTicks":2860000000,"Container":"flac"},
           {"Id":"so-8","Name":"Paper Boats","Artists":["Example Band"],"RunTimeTicks":4000000000,"Container":"flac"},
           {"Id":"so-1","Name":"Paper Boats","Artists":["Example Band"],"RunTimeTicks":2860000000,"Container":"flac"}"#,
        3,
    ));

    let (key, extension, bytes) = taken(fake.jellyfin().find(&wanted()).expect("an answer"));

    assert_eq!(key, "so-1");
    assert_eq!(extension.as_str(), "flac");
    assert_eq!(bytes, AUDIO);
    assert_eq!(
        fake.heard_at("/Audio/so-1/stream")[0].parameter("static"),
        Some("true")
    );
}

#[test]
fn a_song_known_by_its_recording_is_taken_whatever_it_is_named() {
    let fake = Fake::serving(holding(
        r#"{"Id":"so-1","Name":"Paper Boats (take two)","Container":"flac","ProviderIds":{"MusicBrainzRecording":"83d91898-7763-47d7-b03b-b92132375c47"}}"#,
        1,
    ));
    let identity = Identity {
        recording: Mbid::new(PAPER_BOATS).ok(),
        ..Identity::named("Paper Boats")
    };

    let (key, _, _) = taken(fake.jellyfin().find(&identity).expect("an answer"));

    assert_eq!(key, "so-1");
}

#[test]
fn a_song_the_server_holds_only_under_another_artist_is_not_found() {
    let fake = Fake::serving(holding(
        r#"{"Id":"so-7","Name":"Paper Boats","Artists":["Another Band"],"RunTimeTicks":2860000000,"Container":"flac"}"#,
        1,
    ));

    assert!(matches!(
        fake.jellyfin().find(&wanted()),
        Ok(Obtained::Nothing)
    ));
}

#[test]
fn a_song_with_nothing_to_tell_it_by_is_never_asked_for() {
    let fake = Fake::serving(library);

    assert!(matches!(
        fake.jellyfin().find(&Identity::named("Paper Boats")),
        Ok(Obtained::Nothing)
    ));
    assert!(fake.heard().is_empty());
}

#[test]
fn a_search_for_a_song_over_a_vast_library_stops_at_the_most_pages() {
    let fake = Fake::serving(|asked, nth| {
        if asked.parameter("SearchTerm").is_none() || !asked.carries_the_token() {
            return library(asked, nth);
        }

        let entries: Vec<String> = (0..LISTINGS_A_PAGE)
            .map(|song| {
                format!(r#"{{"Id":"x-{nth}-{song}","Name":"Paper Boats","Container":"flac"}}"#)
            })
            .collect();
        items(&entries.join(","), CLAIMED_TOTAL)
    });

    let answer = fake.jellyfin().find(&wanted());
    let starts: Vec<_> = fake
        .heard_at(&format!("/Users/{USER_ID}/Items"))
        .iter()
        .map(|asked| asked.parameter("StartIndex").map(str::to_owned))
        .collect();
    let expected: Vec<_> = (0..LISTING_PAGES_AT_MOST)
        .map(|page| Some((page * LISTINGS_A_PAGE).to_string()))
        .collect();

    assert!(matches!(answer, Ok(Obtained::Nothing)));
    assert_eq!(starts, expected);
}
