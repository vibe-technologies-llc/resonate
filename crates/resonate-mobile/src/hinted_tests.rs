use std::{path::Path, sync::Arc};

use resonate_codec::Hinting;
use resonate_core::{Gain, MediaLocation, TrackHints};

use super::Hinted;
use crate::catalog::Catalog;

const FIRST: &str = "content://music/first.flac";
const SECOND: &str = "content://music/second.flac";

fn catalog_of_two_songs() -> Arc<Catalog> {
    let catalog = Arc::new(Catalog::open(Path::new(":memory:")).expect("a catalog"));

    catalog
        .0
        .lock()
        .execute_batch(&format!(
            "INSERT INTO documents (uri, name, title, artist, album, duration_ms, rate, codec, size, modified)
             VALUES ('{FIRST}', 'first.flac', 'First', 'Ada', 'Orbits', 60000, 44100, 'flac', 10, 1),
                    ('{SECOND}', 'second.flac', 'Second', 'Ada', 'Orbits', 180000, 44100, 'flac', 10, 1);"
        ))
        .expect("two songs of one album");
    catalog
}

fn studied(catalog: &Catalog, uri: &str, true_peak: f64, loudness: Option<f64>) {
    catalog
        .0
        .lock()
        .execute(
            "INSERT INTO studies (track, verdict, peak, rms, true_peak, clipped, loudness, cutoff_hz)
             SELECT id, 'genuine', 0.5, 0.1, ?2, 0, ?3, 16000 FROM documents WHERE uri = ?1",
            rusqlite::params![uri, true_peak, loudness],
        )
        .expect("a study");
}

fn location(uri: &str) -> MediaLocation {
    MediaLocation::from_uri(uri).expect("a document's location")
}

#[test]
fn a_studied_song_is_hinted_with_its_peak_its_wall_and_the_gains_of_it_and_its_album() {
    let catalog = catalog_of_two_songs();

    studied(&catalog, FIRST, 1.25, Some(-10.0));
    studied(&catalog, SECOND, 0.9, Some(-14.0));

    let hints = Hinted::over(Arc::clone(&catalog)).hints(&location(FIRST), None);
    let album_loudness =
        10.0 * ((60.0 * 10_f64.powf(-1.0) + 180.0 * 10_f64.powf(-1.4)) / 240.0).log10();

    assert_eq!(hints.true_peak, Gain::new(1.25).ok());
    assert_eq!(
        hints.lowpass.map(|wall| wall.centihertz() / 100),
        Some(16_000)
    );
    assert!(
        (f64::from(hints.measured.track.expect("the song's gain").get()) - -8.0).abs() < 1e-3,
        "{:?}",
        hints.measured.track
    );
    assert!(
        (f64::from(hints.measured.album.expect("the album's gain").get())
            - (-18.0 - album_loudness))
            .abs()
            < 1e-3,
        "{:?}",
        hints.measured.album
    );
}

#[test]
fn an_album_holding_a_song_nobody_studied_gives_no_album_gain() {
    let catalog = catalog_of_two_songs();

    studied(&catalog, FIRST, 1.25, Some(-10.0));

    let hints = Hinted::over(catalog).hints(&location(FIRST), None);

    assert!(hints.measured.track.is_some());
    assert_eq!(hints.measured.album, None);
}

#[test]
fn a_peak_measured_in_playing_is_kept_until_the_file_changes() {
    let catalog = catalog_of_two_songs();
    let hinted = Hinted::over(Arc::clone(&catalog));
    let peak = Gain::new(1.5).expect("a peak");

    assert_eq!(hinted.hints(&location(FIRST), None), TrackHints::default());

    hinted.measured(&location(FIRST), None, peak);
    hinted.measured(&location("content://music/absent.flac"), None, peak);

    assert_eq!(hinted.hints(&location(FIRST), None).true_peak, Some(peak));
    assert_eq!(hinted.hints(&location(SECOND), None).true_peak, None);

    catalog
        .0
        .lock()
        .execute("UPDATE documents SET size = 11 WHERE uri = ?1", [FIRST])
        .expect("the file changed");

    assert_eq!(hinted.hints(&location(FIRST), None).true_peak, None);
}

#[test]
fn a_study_outranks_a_peak_measured_in_playing() {
    let catalog = catalog_of_two_songs();
    let hinted = Hinted::over(Arc::clone(&catalog));

    hinted.measured(&location(FIRST), None, Gain::new(1.5).expect("a peak"));
    studied(&catalog, FIRST, 1.1, None);

    assert_eq!(
        hinted.hints(&location(FIRST), None).true_peak,
        Gain::new(1.1).ok()
    );
}
