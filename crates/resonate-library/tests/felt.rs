use std::{path::PathBuf, time::Duration};

use resonate_analysis::{FELT_UNDER, JUDGED_UNDER, Verdict};
use resonate_core::{MediaLocation, MusicalKey};
use resonate_library::{Direction, Library, Reason, Result, SavedQuery, SortOrder, TrackQuery};
use rusqlite::params;

use crate::support::{ARTIST, TITLE, Tree, Wav, beside, matched, options, scan};

const HEARD: Duration = Duration::from_secs(200);

struct Felt {
    title: &'static str,
    key: &'static str,
    bpm: f64,
    energy: f64,
}

const FELT: [Felt; 5] = [
    Felt {
        title: "Lantern",
        key: "Am",
        bpm: 124.0,
        energy: 0.2,
    },
    Felt {
        title: "Harbour",
        key: "C",
        bpm: 62.0,
        energy: 0.9,
    },
    Felt {
        title: "Ember",
        key: "Em",
        bpm: 128.0,
        energy: 0.55,
    },
    Felt {
        title: "Tide",
        key: "Dm",
        bpm: 140.0,
        energy: 0.7,
    },
    Felt {
        title: "Far",
        key: "F#",
        bpm: 90.0,
        energy: 0.1,
    },
];

const UNSTUDIED: &str = "Unstudied";

const UNFELT: &str = "Unfelt";

struct Catalog {
    tree: Tree,
    library: Library,
    database: PathBuf,
}

impl Catalog {
    fn new() -> Self {
        let tree = Tree::new();
        let database = tree.path().join("library.db");
        let library = Library::open(&database).expect("a catalog on disk");

        Self {
            tree,
            library,
            database,
        }
    }

    fn song(&self, title: &str) -> PathBuf {
        self.tree.write(
            &format!("music/{title}.wav"),
            &Wav::new().text(TITLE, title).text(ARTIST, "Ada").build(),
        )
    }

    fn scanned(self) -> Result<Self> {
        let mut scanning = options(&self.tree);

        scanning.roots = vec![self.tree.path().join("music")];
        scan(&self.library, &scanning)?;
        Ok(self)
    }

    fn studied(&self, file: &PathBuf, felt: Option<&Felt>) -> Result<()> {
        let track = self
            .library
            .track_held(&MediaLocation::local(file), None)?
            .expect("a scanned track");
        let key = felt.map(|felt| {
            MusicalKey::parse(felt.key)
                .expect("a key the reader knows")
                .code()
        });

        beside(&self.database)
            .execute(
                "INSERT INTO track_studies (track_id, studied, studied_under, verdict, peak, rms,
                    true_peak, clipped, mono_as_stereo, felt_under, tempo, musical_key,
                    key_confidence, energy)
                 VALUES (?1, 1, ?2, ?3, 0.5, 0.1, 0.5, 0, 0, ?4, ?5, ?6, 0.8, ?7)",
                params![
                    track.get() as i64,
                    i64::from(JUDGED_UNDER),
                    Verdict::Genuine.as_str(),
                    felt.map(|_| i64::from(FELT_UNDER)),
                    felt.map(|felt| felt.bpm),
                    key,
                    felt.map(|felt| felt.energy),
                ],
            )
            .expect("a study written beside the catalog");
        Ok(())
    }
}

fn felt_catalog() -> Result<Catalog> {
    let catalog = Catalog::new();

    let files: Vec<PathBuf> = FELT.iter().map(|felt| catalog.song(felt.title)).collect();
    let unfelt = catalog.song(UNFELT);

    catalog.song(UNSTUDIED);

    let catalog = catalog.scanned()?;

    for (file, felt) in files.iter().zip(&FELT) {
        catalog.studied(file, Some(felt))?;
    }

    catalog.studied(&unfelt, None)?;

    Ok(catalog)
}

fn sorted(mut titles: Vec<&str>) -> Vec<&str> {
    titles.sort_unstable();
    titles
}

#[test]
fn a_tempo_is_searched_in_whole_beats_by_bound_range_or_neighbour() -> Result<()> {
    let catalog = felt_catalog()?;
    let library = &catalog.library;

    assert_eq!(matched(library, "bpm:120..130")?, vec!["Ember", "Lantern"]);
    assert_eq!(matched(library, "bpm:120-130")?, vec!["Ember", "Lantern"]);
    assert_eq!(matched(library, "bpm:>130")?, vec!["Tide"]);
    assert_eq!(matched(library, "bpm:124")?, vec!["Lantern"]);
    assert_eq!(matched(library, "tempo:..90")?, vec!["Far", "Harbour"]);
    assert_eq!(
        matched(library, "bpm:~124")?,
        vec!["Ember", "Harbour", "Lantern"]
    );
    Ok(())
}

#[test]
fn a_key_is_searched_by_its_name_its_place_on_a_wheel_or_with_its_neighbours() -> Result<()> {
    let catalog = felt_catalog()?;
    let library = &catalog.library;

    for text in ["key:Am", "key:8A", "key:1m", "key:\"A minor\""] {
        assert_eq!(matched(library, text)?, vec!["Lantern"], "{text}");
    }

    assert_eq!(matched(library, "key:8B")?, vec!["Harbour"]);
    assert_eq!(
        matched(library, "key:~8A")?,
        vec!["Ember", "Harbour", "Lantern", "Tide"]
    );
    assert_eq!(
        matched(library, "key:~Am bpm:~124")?,
        vec!["Ember", "Harbour", "Lantern"]
    );
    Ok(())
}

#[test]
fn an_energy_is_searched_out_of_ten_as_a_study_shows_it() -> Result<()> {
    let catalog = felt_catalog()?;
    let library = &catalog.library;

    assert_eq!(matched(library, "energy:>=7")?, vec!["Harbour", "Tide"]);
    assert_eq!(matched(library, "energy:..3")?, vec!["Far", "Lantern"]);
    assert_eq!(matched(library, "energy:6")?, vec!["Ember"]);
    assert_eq!(matched(library, "energy:4-6")?, vec!["Ember"]);
    Ok(())
}

#[test]
fn a_track_with_no_figure_holds_no_term_of_the_feel_and_holds_its_denial() -> Result<()> {
    let catalog = felt_catalog()?;
    let library = &catalog.library;

    for text in ["bpm:1..1000", "energy:1..10", "key:~8A or key:~2B"] {
        let found = matched(library, text)?;

        assert!(
            !found
                .iter()
                .any(|title| title == UNSTUDIED || title == UNFELT),
            "{text} held {found:?}"
        );
    }

    assert_eq!(
        matched(library, "-bpm:>130")?,
        sorted(vec![
            "Ember", "Far", "Harbour", "Lantern", UNFELT, UNSTUDIED
        ])
    );
    Ok(())
}

#[test]
fn a_saved_query_by_the_feel_fills_itself_and_follows_a_study_landing() -> Result<()> {
    let catalog = felt_catalog()?;
    let library = &catalog.library;
    let saved = library.save_query(
        "Warm up",
        &SavedQuery {
            text: Some("key:~8A bpm:120..130".to_owned()),
            sort: SortOrder::Title,
            reading: SortOrder::Title.reads(),
            limit: None,
        },
    )?;
    let titles = |library: &Library| -> Result<Vec<String>> {
        Ok(library
            .playlist_entries(saved, None)?
            .into_iter()
            .filter_map(|entry| entry.track.map(|track| track.title))
            .collect())
    };

    assert_eq!(titles(library)?, vec!["Ember", "Lantern"]);

    let late = catalog.song("Late");
    let catalog = catalog.scanned()?;

    catalog.studied(
        &late,
        Some(&Felt {
            title: "Late",
            key: "Dm",
            bpm: 126.0,
            energy: 0.5,
        }),
    )?;

    assert_eq!(titles(&catalog.library)?, vec!["Ember", "Lantern", "Late"]);
    Ok(())
}

fn nearest_first(library: &Library, text: &str, reading: Direction) -> Result<Vec<String>> {
    Ok(library
        .tracks(&TrackQuery {
            text: Some(text.to_owned()),
            sort: SortOrder::InTune,
            reading,
            ..TrackQuery::default()
        })?
        .into_iter()
        .map(|track| track.title)
        .collect())
}

#[test]
fn the_same_key_leads_its_neighbours_round_the_wheel_and_they_lead_every_other_key() -> Result<()> {
    let catalog = felt_catalog()?;
    let library = &catalog.library;

    assert_eq!(
        nearest_first(library, "key:~8A bpm:~124", Direction::Ascending)?,
        vec!["Lantern", "Harbour", "Ember"]
    );
    assert_eq!(
        nearest_first(library, "key:~8A or key:F#", Direction::Ascending)?,
        vec!["Lantern", "Ember", "Harbour", "Tide", "Far"]
    );

    library.track_played(
        &MediaLocation::local(catalog.tree.path().join("music/Tide.wav")),
        None,
        HEARD,
    )?;

    assert_eq!(
        nearest_first(library, "key:~8A or key:F#", Direction::Ascending)?,
        vec!["Lantern", "Tide", "Ember", "Harbour", "Far"]
    );
    Ok(())
}

#[test]
fn a_tempo_nearer_the_seed_or_its_half_or_double_leads_and_an_unheard_one_comes_last() -> Result<()>
{
    let catalog = felt_catalog()?;
    let library = &catalog.library;

    assert_eq!(
        nearest_first(library, "bpm:~124 or artist:ada", Direction::Ascending)?,
        vec![
            "Harbour", "Lantern", "Ember", "Tide", "Far", UNFELT, UNSTUDIED
        ]
    );
    assert_eq!(
        nearest_first(library, "bpm:~124 or artist:ada", Direction::Descending)?,
        vec![
            UNSTUDIED, UNFELT, "Far", "Tide", "Ember", "Lantern", "Harbour"
        ]
    );
    Ok(())
}

#[test]
fn an_order_in_tune_with_no_key_or_tempo_asked_is_the_most_played_then_the_album_order()
-> Result<()> {
    let catalog = felt_catalog()?;
    let library = &catalog.library;

    library.track_played(
        &MediaLocation::local(catalog.tree.path().join("music/Far.wav")),
        None,
        HEARD,
    )?;

    assert_eq!(
        nearest_first(library, "artist:ada", Direction::Ascending)?,
        vec![
            "Far", "Ember", "Harbour", "Lantern", "Tide", UNFELT, UNSTUDIED
        ]
    );
    Ok(())
}

const MIXING: usize = 12;
const LIVELY_OF_THEM: usize = 10;
const QUIET: usize = 11;
const WHEEL_AROUND_A_MINOR: [&str; 4] = ["Am", "Em", "Dm", "C"];

#[test]
fn a_song_played_lately_offers_its_harmonic_neighbours_and_a_mood_offers_its_songs() -> Result<()> {
    let catalog = Catalog::new();

    let mixing: Vec<PathBuf> = (1..=MIXING)
        .map(|number| catalog.song(&format!("Mixing {number:02}")))
        .collect();
    let quiet: Vec<PathBuf> = (1..=QUIET)
        .map(|number| catalog.song(&format!("Quiet {number:02}")))
        .collect();

    catalog.song(UNSTUDIED);

    let catalog = catalog.scanned()?;

    for (at, file) in mixing.iter().enumerate() {
        catalog.studied(
            file,
            Some(&Felt {
                title: "",
                key: WHEEL_AROUND_A_MINOR[at % WHEEL_AROUND_A_MINOR.len()],
                bpm: if at == 0 {
                    124.0
                } else {
                    121.0 + (at % 6) as f64
                },
                energy: if at < LIVELY_OF_THEM { 0.9 } else { 0.5 },
            }),
        )?;
    }

    for file in &quiet {
        catalog.studied(
            file,
            Some(&Felt {
                title: "",
                key: "F#",
                bpm: 90.0,
                energy: 0.1,
            }),
        )?;
    }

    let library = &catalog.library;

    library.track_played(&MediaLocation::local(&mixing[0]), None, HEARD)?;

    let suggestions = library.suggestions()?;
    let offered = |reason: Reason| {
        suggestions
            .iter()
            .find(|suggestion| suggestion.reason == reason)
            .unwrap_or_else(|| panic!("no {reason:?} among {suggestions:?}"))
    };

    let in_tune = offered(Reason::InTune);
    let calm = offered(Reason::Calm);
    let lively = offered(Reason::Lively);

    assert_eq!(in_tune.name, "In tune with Mixing 01");
    assert_eq!(in_tune.query.text.as_deref(), Some("key:~8A bpm:~124"));
    assert_eq!(in_tune.query.sort, SortOrder::InTune);
    assert_eq!(
        library
            .tracks(&TrackQuery::from(&in_tune.query))?
            .into_iter()
            .map(|track| track.title)
            .collect::<Vec<_>>(),
        [1, 5, 9, 4, 10, 3, 11, 2, 6, 8, 12, 7]
            .map(|number| format!("Mixing {number:02}"))
            .to_vec()
    );
    assert_eq!(in_tune.rows, MIXING as u64);
    assert_eq!(calm.query.text.as_deref(), Some("energy:<=4"));
    assert_eq!(calm.rows, QUIET as u64);
    assert_eq!(lively.query.text.as_deref(), Some("energy:>=7"));
    assert_eq!(lively.rows, LIVELY_OF_THEM as u64);
    Ok(())
}
