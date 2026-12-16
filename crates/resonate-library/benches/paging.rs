use std::{
    fs,
    hint::black_box,
    path::{Path, PathBuf},
    process,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

use resonate_library::{Direction, Library, SortOrder, TrackQuery};
use rusqlite::{Connection, params};

const TRACKS: usize = 500_000;
const ALBUMS: usize = 60_000;
const ARTISTS: usize = 50_000;
const PAGE: usize = 2_000;
const SEED: u64 = 0x5265_736F_6E61_7465;
const ORDERS: [(SortOrder, Direction); 8] = [
    (SortOrder::Relevance, Direction::Ascending),
    (SortOrder::Album, Direction::Ascending),
    (SortOrder::DateAdded, Direction::Descending),
    (SortOrder::Title, Direction::Ascending),
    (SortOrder::Artist, Direction::Descending),
    (SortOrder::Plays, Direction::Descending),
    (SortOrder::Played, Direction::Descending),
    (SortOrder::InTune, Direction::Ascending),
];
const STUDIED_IN_TWENTY: i64 = 16;
const KEY_HEARD_IN_TWENTY: i64 = 18;
const TEMPO_HEARD_IN_TWENTY: i64 = 19;
const KEYS: usize = 24;
const SLOWEST_TEMPO: usize = 60;
const TEMPO_SPREAD: usize = 130;
const LISTENS_SPREAD_OVER_DAYS: usize = 90;
const NANOSECONDS_A_DAY: i64 = 86_400 * 1_000_000_000;
const PRINT_AT_LEAST: usize = 2_800;
const PRINT_SPREAD: usize = 1_100;
const PRINT_LETTERS: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
const PRINTED_SECONDS: i64 = 120;
const BAND_LEVELS_BYTES: i64 = 29;
const BAND_PEAKS_BYTES: i64 = 554;
const FILLING_CACHE_KIB: i64 = -512 * 1024;
const FIRST_PAGE_TRIES: usize = 7;
const FIRST_PAGES: [(SortOrder, Option<&str>); 11] = [
    (SortOrder::Relevance, None),
    (SortOrder::Album, None),
    (SortOrder::Title, None),
    (SortOrder::Plays, None),
    (SortOrder::PlaysThisMonth, None),
    (SortOrder::Title, Some("key:~8A")),
    (SortOrder::Title, Some("key:~8A bpm:~124")),
    (SortOrder::InTune, None),
    (SortOrder::InTune, Some("key:8A")),
    (SortOrder::InTune, Some("key:~8A")),
    (SortOrder::InTune, Some("key:~8A bpm:~124")),
];

struct Noise(u64);

impl Noise {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }

    fn below(&mut self, bound: usize) -> i64 {
        (self.next() % bound as u64) as i64
    }
}

struct Scratch(PathBuf);

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn filled(catalog: &Path) {
    let mut connection = Connection::open(catalog).expect("the catalog opens beside the library");

    connection
        .pragma_update(None, "cache_size", FILLING_CACHE_KIB)
        .and_then(|()| connection.pragma_update(None, "journal_mode", "DELETE"))
        .expect("the filling connection is set up");

    let filling = connection.transaction().expect("a transaction begins");
    let mut noise = Noise(SEED);

    {
        let mut artist = filling
            .prepare("INSERT INTO artists (id, key, name) VALUES (?1, ?2, ?3)")
            .expect("artists are written");

        for id in 1..=ARTISTS as i64 {
            artist
                .execute(params![id, format!("artist {id}"), format!("Artist {id}")])
                .expect("an artist is written");
        }

        let mut album = filling
            .prepare("INSERT INTO albums (id, title, artist_id) VALUES (?1, ?2, ?3)")
            .expect("albums are written");

        for id in 1..=ALBUMS as i64 {
            album
                .execute(params![
                    id,
                    format!("Album {}", noise.below(ALBUMS)),
                    1 + noise.below(ARTISTS)
                ])
                .expect("an album is written");
        }

        let mut track = filling
            .prepare(
                "INSERT INTO tracks (path, title, artist, artist_id, album_id, track_number,
                                     disc_number, duration, sample_rate, channels, sample_format,
                                     codec, file_size, modified, added, seen, plays, played)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, 1, ?7, 44100, 2, 1, 1, 1, 0, ?8, 0, ?9, ?10)",
            )
            .expect("tracks are written");
        let mut study = filling
            .prepare(
                "INSERT INTO track_studies (track_id, studied, studied_under, verdict, peak, rms,
                                            true_peak, clipped, mono_as_stereo, print,
                                            print_length, felt_under, musical_key, tempo,
                                            band_levels, band_peaks)
                 VALUES (?1, 0, 1, 'genuine', 0.9, 0.2, 0.9, 0, 0, ?2, ?3, 1, ?4, ?5,
                         zeroblob(?6), zeroblob(?7))",
            )
            .expect("studies are written");
        let mut listen = filling
            .prepare("INSERT INTO listens (track_id, at) VALUES (?1, ?2)")
            .expect("listens are written");
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("the clock is past the epoch")
            .as_nanos() as i64;
        let print: String = (0..PRINT_AT_LEAST + PRINT_SPREAD)
            .map(|_| char::from(PRINT_LETTERS[noise.below(PRINT_LETTERS.len()) as usize]))
            .collect();

        for at in 0..TRACKS {
            let artist = 1 + noise.below(ARTISTS);
            let plays = match noise.below(5) {
                0 => noise.below(40),
                _ => 0,
            };

            track
                .execute(params![
                    format!("/music/{at}.flac"),
                    format!("Song {}", noise.below(TRACKS)),
                    format!("Artist {artist}"),
                    artist,
                    1 + noise.below(ALBUMS),
                    1 + noise.below(14),
                    44_100 * (60 + noise.below(400)),
                    noise.below(1 << 30),
                    plays,
                    (plays > 0).then(|| noise.below(1 << 30)),
                ])
                .expect("a track is written");

            let id = filling.last_insert_rowid();

            if noise.below(20) < STUDIED_IN_TWENTY {
                let key = (noise.below(20) < KEY_HEARD_IN_TWENTY).then(|| noise.below(KEYS));
                let tempo = (noise.below(20) < TEMPO_HEARD_IN_TWENTY).then(|| {
                    (SLOWEST_TEMPO as f64) + (noise.below(TEMPO_SPREAD * 100) as f64) / 100.0
                });
                let printed = PRINT_AT_LEAST + noise.below(PRINT_SPREAD) as usize;

                study
                    .execute(params![
                        id,
                        &print[..printed],
                        PRINTED_SECONDS,
                        key,
                        tempo,
                        BAND_LEVELS_BYTES,
                        BAND_PEAKS_BYTES
                    ])
                    .expect("a study is written");
            }

            for _ in 0..plays {
                let ago = noise.below(LISTENS_SPREAD_OVER_DAYS) * NANOSECONDS_A_DAY;

                listen
                    .execute(params![id, now - ago])
                    .expect("a listen is written");
            }
        }
    }

    filling.commit().expect("the catalog is filled");
    connection
        .execute_batch("ANALYZE")
        .expect("the planner is told");
}

fn asked(sort: SortOrder, reading: Direction) -> TrackQuery {
    TrackQuery {
        sort,
        reading,
        ..TrackQuery::default()
    }
}

fn by_offset(library: &Library, sort: SortOrder, reading: Direction) -> usize {
    let mut held: usize = 0;
    loop {
        let overlapping = held.saturating_sub(1);
        let page = library
            .tracks(&TrackQuery {
                limit: Some(PAGE + 1),
                offset: overlapping,
                ..asked(sort, reading)
            })
            .expect("a page is read");
        let grown = page.len().saturating_sub(usize::from(held > 0));

        held += grown;

        if page.len() < PAGE + 1 {
            return held;
        }
    }
}

fn by_key(library: &Library, sort: SortOrder, reading: Direction) -> usize {
    let mut held: usize = 0;
    let mut last = None;
    loop {
        let query = TrackQuery {
            limit: Some(PAGE + 1),
            offset: held.saturating_sub(1),
            ..asked(sort, reading)
        };
        let page = match last {
            Some(last) => library.tracks_from(&query, last),
            None => library.tracks(&query),
        }
        .expect("a page is read");
        let grown = page.len().saturating_sub(usize::from(last.is_some()));

        held += grown;
        last = page.last().map(|track| track.id);

        if page.len() < PAGE + 1 {
            return held;
        }
    }
}

fn first_page(library: &Library, sort: SortOrder, reading: Direction, text: Option<&str>) {
    let query = TrackQuery {
        text: text.map(str::to_owned),
        limit: Some(PAGE),
        ..asked(sort, reading)
    };

    let (best, rows) = (0..FIRST_PAGE_TRIES)
        .map(|_| {
            let started = Instant::now();
            let rows = black_box(library.tracks(&query).expect("a first page is read")).len();

            (started.elapsed(), rows)
        })
        .min()
        .unwrap_or_default();
    let what = format!("first page: {sort:?} {reading:?} {}", text.unwrap_or("-"));

    println!(
        "{what:<48} {rows:>8} rows {:>10.1} ms",
        best.as_secs_f64() * 1e3
    );
}

fn timed(what: &str, run: impl FnOnce() -> usize) {
    let started = Instant::now();
    let rows = black_box(run());
    let took: Duration = started.elapsed();

    println!(
        "{what:<48} {rows:>8} rows {:>10.1} ms",
        took.as_secs_f64() * 1e3
    );
}

fn main() {
    let scratch = Scratch(std::env::temp_dir().join(format!("resonate-paging-{}", process::id())));

    fs::create_dir_all(&scratch.0).expect("a scratch folder is made");

    let catalog = scratch.0.join("library.db");

    let started = Instant::now();

    drop(Library::open(&catalog).expect("the library opens"));
    filled(&catalog);
    println!(
        "{:<48} {:>10.1} ms",
        "building a catalog of 500k tracks",
        started.elapsed().as_secs_f64() * 1e3
    );

    let library = Library::open(&catalog).expect("the library opens again");

    for (sort, text) in FIRST_PAGES {
        for reading in Direction::ALL {
            first_page(&library, sort, reading, text);
        }
    }

    if std::env::var_os("RESONATE_BENCH_FIRST_PAGES_ONLY").is_some() {
        return;
    }

    for (sort, reading) in ORDERS {
        let order = format!("{sort:?} {reading:?}");

        timed(&format!("to the end by key: {order}"), || {
            by_key(&library, sort, reading)
        });

        if std::env::var_os("RESONATE_BENCH_OFFSET").is_some() {
            timed(&format!("to the end by offset: {order}"), || {
                by_offset(&library, sort, reading)
            });
        }
    }
}
