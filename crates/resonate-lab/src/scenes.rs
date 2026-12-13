use std::time::Duration;

use resonate_words::Language;

use crate::{
    Album, Body, Cover, Line, Online, Party, Person, Queue, Reaction, Saying, Scene, SceneName,
    Song, SongId, Sound,
    names::{
        BANDS, EVERY_LAMP_YOU_LIT, FAMILY, GENRES, GIVEN, HEBREW_ALBUMS, HEBREW_ARTISTS,
        HEBREW_TITLES, LANTERNS, LONG_ALBUM, LONG_ARTIST, LONG_SECOND_ALBUM, LONG_SECOND_ARTIST,
        LONG_SECOND_TITLES, LONG_TITLES, MORNING_SONG, PARTY_PEOPLE, PARTY_SAID, QUALITIES,
        SMALL_HOURS, THINGS,
    },
};

pub const HUGE_LIBRARY_ARTISTS: usize = 100;
pub const HUGE_LIBRARY_ALBUMS_AN_ARTIST: usize = 3;
pub const HUGE_LIBRARY_SONGS_AN_ALBUM: usize = 10;

const SHORTEST_SONG_SECONDS: u64 = 130;
const SONG_SECONDS_SPREAD: u64 = 210;
const FIRST_YEAR: u16 = 1968;
const YEARS_SPREAD: u64 = 57;
const SONGS_IN_A_SMALL_ALBUM: usize = 8;

pub(crate) fn built(name: SceneName) -> Scene {
    match name {
        SceneName::Empty => empty(),
        SceneName::HugeLibrary => huge_library(),
        SceneName::LongTitles => long_titles(),
        SceneName::HebrewRtl => hebrew_rtl(),
        SceneName::PlayingWithLyrics => playing_with_lyrics(),
        SceneName::Offline => offline(),
        SceneName::Errors => errors(),
        SceneName::PartyGuest => party_guest(),
    }
}

fn mixed(seed: u64) -> u64 {
    let mut z = seed.wrapping_add(0x9e37_79b9_7f4a_7c15);

    z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    z ^ (z >> 31)
}

fn picked<'a>(from: &[&'a str], seed: u64) -> &'a str {
    from[(mixed(seed) % from.len() as u64) as usize]
}

fn length_of(seed: u64) -> Duration {
    Duration::from_secs(SHORTEST_SONG_SECONDS + mixed(seed) % SONG_SECONDS_SPREAD)
}

fn year_of(seed: u64) -> u16 {
    FIRST_YEAR + (mixed(seed) % YEARS_SPREAD) as u16
}

fn song(title: impl Into<String>, artist: impl Into<String>, number: usize, seed: u64) -> Song {
    Song {
        title: title.into(),
        artist: artist.into(),
        number: number as u32,
        length: length_of(seed),
        lyrics: None,
        body: Body::Sound,
    }
}

fn album_of(
    title: impl Into<String>,
    artist: impl Into<String>,
    seed: u64,
    titles: &[&str],
) -> Album {
    let artist = artist.into();
    let songs = titles
        .iter()
        .enumerate()
        .map(|(at, title)| song(*title, artist.clone(), at + 1, seed * 100 + at as u64))
        .collect();

    Album {
        title: title.into(),
        artist,
        year: year_of(seed),
        genre: picked(&GENRES, seed).to_owned(),
        cover: Cover { seed },
        sound: Sound::CD,
        songs,
    }
}

fn titled(seed: u64) -> String {
    format!(
        "{} {}",
        picked(&QUALITIES, seed),
        picked(&THINGS, seed ^ 0xa5a5)
    )
}

fn titles_of_an_album(seed: u64, count: usize) -> Vec<String> {
    let mut titles: Vec<String> = Vec::with_capacity(count);
    let mut tried = seed;

    while titles.len() < count {
        let title = titled(tried);

        if !titles.contains(&title) {
            titles.push(title);
        }
        tried = tried.wrapping_add(1);
    }
    titles
}

fn small_albums(count: usize, salt: u64) -> Vec<Album> {
    (0..count)
        .map(|at| {
            let seed = salt + at as u64;
            let titles = titles_of_an_album(seed * 31, SONGS_IN_A_SMALL_ALBUM);
            let titles: Vec<&str> = titles.iter().map(String::as_str).collect();

            album_of(titled(seed * 7), BANDS[at % BANDS.len()], seed, &titles)
        })
        .collect()
}

fn queue_of(rows: Vec<SongId>, row: usize, at: Duration, playing: bool) -> Option<Queue> {
    Some(Queue {
        rows,
        row,
        at,
        playing,
    })
}

fn album_rows(album: usize, songs: usize) -> Vec<SongId> {
    (0..songs).map(|song| SongId { album, song }).collect()
}

fn english(name: SceneName, albums: Vec<Album>, queue: Option<Queue>) -> Scene {
    Scene {
        name,
        language: Language::English,
        online: Online::On,
        albums,
        queue,
        party: None,
    }
}

fn empty() -> Scene {
    english(SceneName::Empty, Vec::new(), None)
}

fn huge_library() -> Scene {
    let albums: Vec<Album> = (0..HUGE_LIBRARY_ARTISTS)
        .flat_map(|artist| {
            let name = format!(
                "{} {}",
                GIVEN[artist % GIVEN.len()],
                FAMILY[(artist / GIVEN.len()) % FAMILY.len()]
            );

            let album_titles =
                titles_of_an_album(artist as u64 * 53, HUGE_LIBRARY_ALBUMS_AN_ARTIST);

            album_titles
                .into_iter()
                .enumerate()
                .map(move |(nth, title)| {
                    let seed = (artist * HUGE_LIBRARY_ALBUMS_AN_ARTIST + nth) as u64 + 1_000;
                    let titles = titles_of_an_album(seed * 17, HUGE_LIBRARY_SONGS_AN_ALBUM);
                    let titles: Vec<&str> = titles.iter().map(String::as_str).collect();

                    album_of(title, name.clone(), seed, &titles)
                })
        })
        .collect();
    let queue = queue_of(
        album_rows(0, HUGE_LIBRARY_SONGS_AN_ALBUM),
        0,
        Duration::ZERO,
        false,
    );

    english(SceneName::HugeLibrary, albums, queue)
}

fn long_titles() -> Scene {
    let mut first = album_of(LONG_ALBUM, LONG_ARTIST, 2_001, &LONG_TITLES);
    let second = album_of(
        LONG_SECOND_ALBUM,
        LONG_SECOND_ARTIST,
        2_002,
        &LONG_SECOND_TITLES,
    );

    if let Some(featured) = first.songs.get_mut(3) {
        featured.artist = LONG_SECOND_ARTIST.to_owned();
    }

    let queue = queue_of(
        album_rows(0, first.songs.len()),
        0,
        Duration::from_secs(42),
        true,
    );

    english(SceneName::LongTitles, vec![first, second], queue)
}

fn hebrew_rtl() -> Scene {
    let mut albums: Vec<Album> = HEBREW_ALBUMS
        .iter()
        .zip(HEBREW_ARTISTS)
        .zip(HEBREW_TITLES)
        .enumerate()
        .map(|(at, ((album, artist), titles))| album_of(*album, artist, 3_001 + at as u64, &titles))
        .collect();

    if let Some(morning) = albums.first_mut().and_then(|album| album.songs.first_mut()) {
        morning.lyrics = Some(MORNING_SONG.to_owned());
    }

    let queue = queue_of(
        album_rows(0, HEBREW_TITLES[0].len()),
        0,
        Duration::from_secs(27),
        true,
    );

    Scene {
        language: Language::Hebrew,
        ..english(SceneName::HebrewRtl, albums, queue)
    }
}

fn playing_with_lyrics() -> Scene {
    let mut lanterns = album_of("Lanterns", "Mira Okafor", 4_001, &LANTERNS);

    lanterns.sound = Sound::HI_RES;
    if let Some(lit) = lanterns.songs.get_mut(1) {
        lit.lyrics = Some(EVERY_LAMP_YOU_LIT.to_owned());
        lit.length = Duration::from_secs(222);
    }
    if let Some(small) = lanterns.songs.get_mut(6) {
        small.lyrics = Some(SMALL_HOURS.to_owned());
    }

    let mut albums = vec![lanterns];

    albums.extend(small_albums(2, 4_100));

    let queue = queue_of(
        album_rows(0, LANTERNS.len()),
        1,
        Duration::from_secs(65),
        true,
    );

    english(SceneName::PlayingWithLyrics, albums, queue)
}

fn offline() -> Scene {
    let queue = queue_of(
        album_rows(0, SONGS_IN_A_SMALL_ALBUM),
        2,
        Duration::from_secs(80),
        false,
    );

    Scene {
        online: Online::Off,
        ..english(SceneName::Offline, small_albums(4, 5_000), queue)
    }
}

fn errors() -> Scene {
    let mut albums = small_albums(3, 6_000);

    if let Some(gone) = albums.first_mut().and_then(|album| album.songs.first_mut()) {
        gone.body = Body::Vanishes;
    }

    let queue = queue_of(
        album_rows(0, SONGS_IN_A_SMALL_ALBUM),
        0,
        Duration::ZERO,
        false,
    );

    english(SceneName::Errors, albums, queue)
}

fn party_guest() -> Scene {
    let albums = small_albums(3, 7_000);
    let song = SongId { album: 1, song: 3 };
    let people = PARTY_PEOPLE
        .iter()
        .enumerate()
        .map(|(at, name)| Person {
            id: [at as u8 + 1; 16],
            name: (*name).to_owned(),
            host: at == 0,
            me: at == 2,
        })
        .collect();
    let chat = vec![
        Line {
            id: 1,
            from: 0,
            saying: Saying::Words(PARTY_SAID[0].to_owned()),
        },
        Line {
            id: 2,
            from: 1,
            saying: Saying::Reaction(Reaction::Fire),
        },
        Line {
            id: 3,
            from: 3,
            saying: Saying::Words(PARTY_SAID[1].to_owned()),
        },
        Line {
            id: 4,
            from: 2,
            saying: Saying::Reaction(Reaction::Love),
        },
    ];
    let queue = queue_of(vec![song], 0, Duration::from_secs(48), true);

    Scene {
        party: Some(Party {
            link: "resonate://party/lab-scene#guest".to_owned(),
            people,
            song,
            chat,
            round_trip: Duration::from_millis(38),
        }),
        ..english(SceneName::PartyGuest, albums, queue)
    }
}
