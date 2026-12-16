use std::path::Path;

use resonate_musicbrainz::{Archives, Building, Keeping, built_from, held_for_building, settled};
use rusqlite::{Connection, types::ValueRef};

use crate::mirror::{Scratch, archive, archives_in, line};

const ARTISTS: u64 = 1_000;
const GROUPS: u64 = 1_500;
const RELEASES: u64 = 2_500;
const LABELS: u64 = 40;
const TAGS: u64 = 30;
const LINKS: u64 = 12;
const AREAS: u64 = 20;
const WORDS: [&str; 24] = [
    "love",
    "night",
    "light",
    "heart",
    "dream",
    "fire",
    "rain",
    "blue",
    "sky",
    "time",
    "road",
    "river",
    "song",
    "sun",
    "moon",
    "star",
    "caf\u{e9}",
    "\u{e9}t\u{e9}",
    "stra\u{df}e",
    "\u{434}\u{43e}\u{43c}",
    "\u{98a8}",
    "echo",
    "golden",
    "midnight",
];
const QUALIFIERS: [&str; 6] = ["", "", "", " (live)", " (remix)", " - radio edit"];
const OFFSET_BASIS: u64 = 0xcbf2_9ce4_8422_2325;
const FNV_PRIME: u64 = 0x100_0000_01b3;

struct Drawn(u64);

impl Drawn {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);

        let mut mixed = self.0;

        mixed = (mixed ^ (mixed >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        mixed = (mixed ^ (mixed >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        mixed ^ (mixed >> 31)
    }

    fn below(&mut self, bound: u64) -> u64 {
        self.next() % bound
    }

    fn within(&mut self, low: u64, high: u64) -> u64 {
        low + self.below(high - low + 1)
    }

    fn chance(&mut self, percent: u64) -> bool {
        self.below(100) < percent
    }

    fn gid(&mut self) -> String {
        let high = self.next();
        let low = self.next();

        format!(
            "{:08x}-{:04x}-4{:03x}-8{:03x}-{:012x}",
            high >> 32,
            (high >> 16) & 0xffff,
            high & 0xfff,
            (low >> 48) & 0xfff,
            low & 0xffff_ffff_ffff
        )
    }

    fn title(&mut self, low: u64, high: u64) -> String {
        let count = self.within(low, high);

        (0..count)
            .map(|_| {
                let word = WORDS[usize::try_from(self.below(WORDS.len() as u64)).unwrap_or(0)];
                let mut letters = word.chars();

                letters.next().map_or_else(String::new, |first| {
                    first.to_uppercase().chain(letters).collect()
                })
            })
            .collect::<Vec<_>>()
            .join(" ")
    }

    fn qualifier(&mut self) -> &'static str {
        QUALIFIERS[usize::try_from(self.below(QUALIFIERS.len() as u64)).unwrap_or(0)]
    }
}

fn row(width: usize, set: &[(usize, String)]) -> String {
    let set: Vec<(usize, &str)> = set
        .iter()
        .map(|(at, value)| (*at, value.as_str()))
        .collect();

    line(width, &set)
}

fn named(names: &[&str], width: usize, at: usize) -> Vec<String> {
    names
        .iter()
        .zip(1_u64..)
        .map(|(name, id)| row(width, &[(0, id.to_string()), (at, (*name).to_owned())]))
        .collect()
}

#[derive(Default)]
struct Export {
    core: Vec<(&'static str, Vec<String>)>,
    derived: Vec<(&'static str, Vec<String>)>,
}

impl Export {
    fn core(&mut self, table: &'static str, rows: Vec<String>) {
        self.core.push((table, rows));
    }

    fn derived(&mut self, table: &'static str, rows: Vec<String>) {
        self.derived.push((table, rows));
    }
}

fn artists(drawn: &mut Drawn, export: &mut Export) -> u64 {
    let mut artists = Vec::new();
    let mut aliases = Vec::new();
    let mut credits = Vec::new();
    let mut tags = Vec::new();

    for id in 1..=ARTISTS {
        let name = drawn.title(1, 3);

        artists.push(row(
            19,
            &[
                (0, id.to_string()),
                (1, drawn.gid()),
                (2, name.clone()),
                (3, name.clone()),
                (4, drawn.within(1940, 2020).to_string()),
                (5, drawn.within(1, 12).to_string()),
                (10, drawn.within(1, 3).to_string()),
                (11, drawn.within(1, AREAS).to_string()),
                (12, drawn.within(1, 2).to_string()),
                (13, String::new()),
                (16, if drawn.chance(30) { "t" } else { "f" }.to_owned()),
                (17, drawn.within(1, AREAS).to_string()),
            ],
        ));

        if drawn.chance(20) {
            aliases.push(row(16, &[(1, id.to_string()), (2, drawn.title(1, 2))]));
        }

        if drawn.chance(25) {
            for _ in 0..2 {
                tags.push(row(
                    4,
                    &[
                        (0, id.to_string()),
                        (1, drawn.within(1, TAGS).to_string()),
                        (2, drawn.within(0, 9).to_string()),
                    ],
                ));
            }
        }

        credits.push(row(
            5,
            &[
                (0, id.to_string()),
                (1, "0".to_owned()),
                (2, id.to_string()),
                (3, name),
                (4, String::new()),
            ],
        ));
    }

    let mut held = ARTISTS;

    for _ in 0..ARTISTS / 4 {
        held += 1;

        let (one, other) = (drawn.within(1, ARTISTS), drawn.within(1, ARTISTS));

        credits.push(row(
            5,
            &[
                (0, held.to_string()),
                (1, "0".to_owned()),
                (2, one.to_string()),
                (3, format!("Artist {one}")),
                (4, " feat. ".to_owned()),
            ],
        ));
        credits.push(row(
            5,
            &[
                (0, held.to_string()),
                (1, "1".to_owned()),
                (2, other.to_string()),
                (3, format!("Artist {other}")),
                (4, String::new()),
            ],
        ));
    }

    export.core("artist", artists);
    export.core("artist_alias", aliases);
    export.core("artist_credit_name", credits);
    export.derived("artist_tag", tags);
    held
}

fn groups(drawn: &mut Drawn, export: &mut Export, credits: u64) -> Vec<u64> {
    let mut groups = Vec::new();
    let mut secondary = Vec::new();
    let mut first_released = Vec::new();
    let mut credited = vec![0];

    for id in 1..=GROUPS {
        let credit = drawn.within(1, credits);

        credited.push(credit);
        groups.push(row(
            8,
            &[
                (0, id.to_string()),
                (1, drawn.gid()),
                (2, drawn.title(1, 4)),
                (3, credit.to_string()),
                (4, drawn.within(1, 4).to_string()),
                (5, String::new()),
            ],
        ));

        if drawn.chance(10) {
            secondary.push(row(
                3,
                &[(0, id.to_string()), (1, drawn.within(1, 3).to_string())],
            ));
        }

        if drawn.chance(90) {
            first_released.push(row(
                7,
                &[
                    (0, id.to_string()),
                    (2, drawn.within(1950, 2025).to_string()),
                    (3, drawn.within(1, 12).to_string()),
                    (4, drawn.within(1, 28).to_string()),
                ],
            ));
        }
    }

    export.core("release_group", groups);
    export.core("release_group_secondary_type_join", secondary);
    export.derived("release_group_meta", first_released);
    credited
}

#[derive(Default)]
struct Pressed {
    releases: Vec<String>,
    countries: Vec<String>,
    unknown: Vec<String>,
    labels: Vec<String>,
    covers: Vec<String>,
    media: Vec<String>,
    tracks: Vec<String>,
    recordings: Vec<String>,
    isrcs: Vec<String>,
    held_media: u64,
    held_tracks: u64,
    held_recordings: u64,
}

impl Pressed {
    fn tracked(&mut self, drawn: &mut Drawn, medium: u64, at: u64, credit: u64) {
        self.held_tracks += 1;

        let new = self.held_recordings == 0 || drawn.chance(70);
        let title = format!("{}{}", drawn.title(1, 4), drawn.qualifier());
        let length = drawn.within(60_000, 600_000).to_string();

        let recording = if new {
            self.held_recordings += 1;
            self.recordings.push(row(
                9,
                &[
                    (0, self.held_recordings.to_string()),
                    (1, drawn.gid()),
                    (2, title.clone()),
                    (3, credit.to_string()),
                    (4, length.clone()),
                ],
            ));

            if drawn.chance(20) {
                self.isrcs.push(row(
                    5,
                    &[
                        (1, self.held_recordings.to_string()),
                        (
                            2,
                            format!("GB{:03}{:07}", drawn.below(1000), drawn.below(10_000_000)),
                        ),
                    ],
                ));
            }
            self.held_recordings
        } else {
            drawn.within(1, self.held_recordings)
        };

        self.tracks.push(row(
            12,
            &[
                (0, self.held_tracks.to_string()),
                (1, drawn.gid()),
                (2, recording.to_string()),
                (3, medium.to_string()),
                (4, at.to_string()),
                (5, at.to_string()),
                (6, title),
                (7, credit.to_string()),
                (
                    8,
                    if drawn.chance(10) {
                        "\\N".to_owned()
                    } else {
                        length
                    },
                ),
            ],
        ));
    }

    fn pressed(&mut self, drawn: &mut Drawn, id: u64, group: u64, credit: u64) {
        self.releases.push(row(
            14,
            &[
                (0, id.to_string()),
                (1, drawn.gid()),
                (2, drawn.title(1, 4)),
                (3, credit.to_string()),
                (4, group.to_string()),
                (5, drawn.within(1, 3).to_string()),
                (
                    9,
                    if drawn.chance(60) {
                        drawn.within(100_000_000_000, 999_999_999_999).to_string()
                    } else {
                        String::new()
                    },
                ),
                (10, String::new()),
            ],
        ));

        let dated = [
            (2, drawn.within(1950, 2025).to_string()),
            (3, drawn.within(1, 12).to_string()),
            (4, drawn.within(1, 28).to_string()),
        ];

        match drawn.below(10) {
            0..=7 => {
                let mut event = vec![(0, id.to_string()), (1, drawn.within(1, AREAS).to_string())];

                event.extend(dated);
                self.countries.push(row(5, &event));
            }

            8 => self
                .unknown
                .push(row(4, &[(0, id.to_string()), (1, dated[0].1.clone())])),
            _ => {}
        }

        if drawn.chance(80) {
            self.labels.push(row(
                5,
                &[
                    (1, id.to_string()),
                    (2, drawn.within(1, LABELS).to_string()),
                    (3, format!("CAT {}", drawn.below(99_999))),
                ],
            ));
        }

        self.covers.push(row(
            5,
            &[
                (0, id.to_string()),
                (
                    4,
                    if drawn.chance(50) {
                        "present"
                    } else {
                        "absent"
                    }
                    .to_owned(),
                ),
            ],
        ));

        let discs = if drawn.chance(85) {
            1
        } else {
            drawn.within(2, 3)
        };

        for position in 1..=discs {
            self.held_media += 1;

            let count = drawn.within(1, 16);
            let medium = self.held_media;

            self.media.push(row(
                9,
                &[
                    (0, medium.to_string()),
                    (1, id.to_string()),
                    (2, position.to_string()),
                    (3, drawn.within(1, 3).to_string()),
                    (4, String::new()),
                    (7, count.to_string()),
                ],
            ));

            for at in 1..=count {
                self.tracked(drawn, medium, at, credit);
            }
        }
    }
}

fn releases(drawn: &mut Drawn, export: &mut Export, credited: &[u64]) -> u64 {
    let mut pressed = Pressed::default();

    for id in 1..=RELEASES {
        let group = if drawn.chance(30) {
            drawn.within(1, 12)
        } else {
            drawn.within(1, GROUPS)
        };

        pressed.pressed(
            drawn,
            id,
            group,
            credited[usize::try_from(group).unwrap_or(0)],
        );
    }

    pressed.tracks.sort_by_key(|track| {
        track
            .split('\t')
            .next()
            .and_then(|id| id.parse::<u64>().ok())
    });

    let recordings = pressed.held_recordings;

    export.core("release", pressed.releases);
    export.core("release_country", pressed.countries);
    export.core("release_unknown_country", pressed.unknown);
    export.core("release_label", pressed.labels);
    export.core("medium", pressed.media);
    export.core("track", pressed.tracks);
    export.core("recording", pressed.recordings);
    export.core("isrc", pressed.isrcs);
    export.derived("release_meta", pressed.covers);
    recordings
}

fn linked(drawn: &mut Drawn, export: &mut Export, recordings: u64) {
    let mut urls = Vec::new();

    for (table, owners, percent) in [
        ("l_artist_url", ARTISTS, 90),
        ("l_release_url", RELEASES, 40),
        ("l_recording_url", recordings, 10),
        ("l_release_group_url", GROUPS, 30),
    ] {
        let mut links = Vec::new();

        for owner in 1..=owners {
            if !drawn.chance(percent) {
                continue;
            }

            for _ in 0..drawn.within(1, 3) {
                let url = urls.len() + 1;

                urls.push(row(
                    5,
                    &[
                        (0, url.to_string()),
                        (2, format!("https://example.org/{table}/{owner}/{url}")),
                    ],
                ));
                links.push(row(
                    9,
                    &[
                        (1, drawn.within(1, LINKS).to_string()),
                        (2, owner.to_string()),
                        (3, url.to_string()),
                    ],
                ));
            }
        }

        export.core(table, links);
    }

    export.core("url", urls);
}

fn names(drawn: &mut Drawn, export: &mut Export) {
    export.core(
        "area",
        (1..=AREAS)
            .map(|id| row(14, &[(0, id.to_string()), (2, format!("Area {id}"))]))
            .collect(),
    );
    export.core(
        "iso_3166_1",
        (1..=AREAS)
            .map(|id| {
                let code = format!(
                    "{}{}",
                    char::from(b'A' + u8::try_from(id % 26).unwrap_or(0)),
                    char::from(b'A' + u8::try_from(id / 26).unwrap_or(0))
                );
                row(2, &[(0, id.to_string()), (1, code)])
            })
            .collect(),
    );
    export.core(
        "artist_type",
        named(&["Person", "Group", "Orchestra"], 6, 1),
    );
    export.core("gender", named(&["Male", "Female"], 6, 1));
    export.core(
        "medium_format",
        named(&["CD", "Digital Media", "Vinyl"], 8, 1),
    );
    export.core(
        "release_status",
        named(&["Official", "Promotion", "Bootleg"], 6, 1),
    );
    export.core(
        "release_group_primary_type",
        named(&["Album", "Single", "EP", "Other"], 6, 1),
    );
    export.core(
        "release_group_secondary_type",
        named(&["Compilation", "Live", "Remix"], 6, 1),
    );
    export.core(
        "link_type",
        (1..=LINKS)
            .map(|id| row(16, &[(0, id.to_string()), (6, format!("link type {id}"))]))
            .collect(),
    );
    export.core(
        "link",
        (1..=LINKS)
            .map(|id| row(11, &[(0, id.to_string()), (1, id.to_string())]))
            .collect(),
    );
    export.core(
        "label",
        (1..=LABELS)
            .map(|id| {
                row(
                    16,
                    &[
                        (0, id.to_string()),
                        (2, format!("{} Records", drawn.title(1, 2))),
                    ],
                )
            })
            .collect(),
    );
    export.derived(
        "tag",
        (1..=TAGS)
            .map(|id| {
                row(
                    3,
                    &[(0, id.to_string()), (1, drawn.title(1, 2).to_lowercase())],
                )
            })
            .collect(),
    );
}

pub(crate) fn synthetic_export(into: &Path) -> Archives {
    let mut drawn = Drawn(7);
    let mut export = Export::default();

    names(&mut drawn, &mut export);

    let credits = artists(&mut drawn, &mut export);
    let credited = groups(&mut drawn, &mut export, credits);
    let recordings = releases(&mut drawn, &mut export, &credited);

    linked(&mut drawn, &mut export, recordings);

    let archives = archives_in(into);

    archive(&archives.core, &export.core);
    archive(&archives.derived, &export.derived);
    archives
}

fn folded(hash: &mut u64, bytes: &[u8]) {
    for byte in bytes {
        *hash ^= u64::from(*byte);
        *hash = hash.wrapping_mul(FNV_PRIME);
    }
}

fn folded_value(hash: &mut u64, value: ValueRef<'_>) {
    match value {
        ValueRef::Integer(number) => folded(hash, &number.to_le_bytes()),
        ValueRef::Text(bytes) | ValueRef::Blob(bytes) => folded(hash, bytes),
        ValueRef::Real(number) => folded(hash, &number.to_le_bytes()),
        ValueRef::Null => folded(hash, b"null"),
    }
}

fn digest_of(copy: &Connection, query: &str) -> u64 {
    let mut hash = OFFSET_BASIS;
    let mut statement = copy.prepare(query).expect("a statement");

    let columns = statement.column_count();
    let mut rows = statement.query([]).expect("the rows");

    while let Some(row) = rows.next().expect("a row") {
        for column in 0..columns {
            folded_value(&mut hash, row.get_ref(column).expect("a value"));
        }
    }
    hash
}

fn documents_of(copy: &Connection) -> u64 {
    let dictionaries: Vec<(i64, Vec<u8>)> = copy
        .prepare("SELECT kind, bytes FROM dictionaries")
        .expect("a statement")
        .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))
        .expect("the dictionaries")
        .collect::<rusqlite::Result<_>>()
        .expect("every dictionary");
    let mut hash = OFFSET_BASIS;
    let mut statement = copy
        .prepare("SELECT kind, first, unpacked, packed FROM blocks ORDER BY kind, first")
        .expect("a statement");

    let mut rows = statement.query([]).expect("the blocks");

    while let Some(row) = rows.next().expect("a block") {
        let kind: i64 = row.get(0).expect("a kind");
        let first: i64 = row.get(1).expect("a first ordinal");
        let unpacked: i64 = row.get(2).expect("a size");
        let packed: Vec<u8> = row.get(3).expect("the packed bytes");
        let mut unpacker = match dictionaries.iter().find(|(held, _)| *held == kind) {
            Some((_, dictionary)) => {
                zstd::bulk::Decompressor::with_dictionary(dictionary).expect("an unpacker")
            }

            None => zstd::bulk::Decompressor::new().expect("an unpacker"),
        };

        let bytes = unpacker
            .decompress(&packed, usize::try_from(unpacked).expect("a size held"))
            .expect("a block unpacked");

        folded(&mut hash, &kind.to_le_bytes());
        folded(&mut hash, &first.to_le_bytes());
        folded(&mut hash, &bytes);
    }
    hash
}

fn words_of(copy: &Connection, table: &str) -> u64 {
    copy.execute_batch(&format!(
        "CREATE VIRTUAL TABLE temp.{table}_held USING fts5vocab(main, {table}, instance);"
    ))
    .expect("the words read");
    digest_of(
        copy,
        &format!("SELECT term, doc FROM temp.{table}_held ORDER BY term, doc"),
    )
}

#[derive(Debug, PartialEq, Eq)]
struct Held {
    documents: u64,
    entities: u64,
    isrcs: u64,
    barcodes: u64,
    words: [u64; 4],
}

fn held_by(copy: &Path) -> Held {
    let copy = Connection::open(copy).expect("the copy");

    Held {
        documents: documents_of(&copy),
        entities: digest_of(&copy, "SELECT mbid, kind, id FROM entities ORDER BY mbid"),
        isrcs: digest_of(&copy, "SELECT isrc, id FROM isrcs ORDER BY isrc, id"),
        barcodes: digest_of(
            &copy,
            "SELECT barcode, id FROM barcodes ORDER BY barcode, id",
        ),
        words: [
            "recording_words",
            "release_words",
            "group_words",
            "artist_words",
        ]
        .map(|table| words_of(&copy, table)),
    }
}

fn built_in(scratch: &Scratch, archives: &Archives, keeping: Keeping) -> Held {
    let folder = scratch.0.join("musicbrainz");
    let held = held_for_building(&folder).expect("the building lock");

    let built =
        built_from(archives, &folder, keeping, &Building::default(), &held).expect("a built copy");
    let settled = settled(&built, &folder).expect("the copy settled");

    drop(held);
    held_by(&settled)
}

#[test]
fn a_copy_built_from_a_synthetic_export_holds_what_the_build_wrote_before_it_was_made_faster() {
    let scratch = Scratch::new("synthetic");
    let archives = synthetic_export(&scratch.0);

    let held = built_in(&scratch, &archives, Keeping::TheMirror);

    assert_eq!(
        held,
        Held {
            documents: 12_601_122_824_656_645_223,
            entities: 16_895_652_610_191_021_567,
            isrcs: 6_743_372_791_993_237_853,
            barcodes: 2_411_203_890_112_824_548,
            words: [
                11_345_340_839_967_703_939,
                6_892_138_694_353_768_017,
                8_012_634_714_101_307_615,
                17_767_874_249_158_033_031,
            ],
        }
    );
}
