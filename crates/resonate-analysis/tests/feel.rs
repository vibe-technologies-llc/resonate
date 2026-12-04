use std::f64::consts::TAU;

use resonate_analysis::{Watch, feel, study};
use resonate_codec::Sources;
use resonate_core::MusicalKey;

use crate::analysis::Tree;

pub(crate) const SONG_RATE: u32 = 44_100;
pub(crate) const SONG_BPM: f64 = 126.0;
pub(crate) const SONG_KEY: &str = "Am";

const SONG_SECONDS: f64 = 30.0;
const BEATS_A_CHORD: usize = 4;
const HARMONICS: u32 = 4;
const KICK_HZ: f64 = 55.0;
const KICK_FALLS_IN_SECONDS: f64 = 0.06;
const KICK_LEVEL: f64 = 0.5;
const HAT_LEVEL: f64 = 0.15;
const HAT_FALLS_IN_SECONDS: f64 = 0.01;
const CHORD_LEVEL: f64 = 0.06;
const CHORD_FALLS_IN_SECONDS: f64 = 1.2;
const A_MINOR_PROGRESSION: [[f64; 3]; 4] = [
    [57.0, 60.0, 64.0],
    [62.0, 65.0, 69.0],
    [64.0, 68.0, 71.0],
    [57.0, 60.0, 64.0],
];
const TEMPO_WITHIN_BPM: f32 = 1.0;
const FULL_SCALE: f64 = 32_767.0;

fn hertz_of(note: f64) -> f64 {
    440.0 * 2_f64.powf((note - 69.0) / 12.0)
}

pub(crate) fn song(rate: u32) -> Vec<f32> {
    let rate = f64::from(rate);
    let mut noise = 1_u32;
    let beat = 60.0 / SONG_BPM;
    let frames = (SONG_SECONDS * rate) as usize;

    (0..frames)
        .map(|frame| {
            let time = frame as f64 / rate;
            let beats = (time / beat).floor();

            let since_the_beat = time - beats * beat;
            let chord =
                A_MINOR_PROGRESSION[(beats as usize / BEATS_A_CHORD) % A_MINOR_PROGRESSION.len()];
            let since_the_chord = time - (beats - beats % BEATS_A_CHORD as f64) * beat;
            let kick = (TAU * KICK_HZ * since_the_beat).sin()
                * (-since_the_beat / KICK_FALLS_IN_SECONDS).exp()
                * KICK_LEVEL;

            noise = noise.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);

            let white = f64::from(noise >> 8) / f64::from(1_u32 << 24) - 0.5;
            let hat = white * (-since_the_beat / HAT_FALLS_IN_SECONDS).exp() * HAT_LEVEL;
            let chords: f64 = chord
                .iter()
                .flat_map(|note| {
                    (1..=HARMONICS).map(move |harmonic| {
                        let harmonic = f64::from(harmonic);

                        (TAU * hertz_of(*note) * harmonic * time).sin() / harmonic
                    })
                })
                .sum::<f64>()
                * CHORD_LEVEL
                * (-since_the_chord / CHORD_FALLS_IN_SECONDS).exp();

            (kick + hat + chords) as f32
        })
        .collect()
}

fn in_sixteen_bits(mono: &[f32]) -> Vec<i32> {
    mono.iter()
        .flat_map(|sample| {
            let held = (f64::from(*sample) * FULL_SCALE).round() as i32;
            [held, held]
        })
        .collect()
}

#[test]
fn a_song_studied_is_heard_at_its_tempo_in_its_key_and_with_an_energy() {
    let tree = Tree::new();
    let location = tree.wave(
        "song.wav",
        SONG_RATE,
        16,
        &in_sixteen_bits(&song(SONG_RATE)),
    );

    let studied = study(&Sources::local(), &location, None, &Watch::default()).expect("a study");

    let tempo = studied.feel.tempo.expect("a tempo");
    let key = studied.feel.key.expect("a key");

    assert!(
        (f64::from(tempo.bpm()) - SONG_BPM).abs() <= f64::from(TEMPO_WITHIN_BPM),
        "{tempo:?}"
    );
    assert_eq!(Some(key.key), MusicalKey::parse(SONG_KEY), "{key:?}");
    assert!(studied.feel.energy.is_some());
}

#[test]
fn the_feel_measured_alone_is_the_feel_a_whole_study_keeps() {
    let tree = Tree::new();
    let location = tree.wave(
        "song.wav",
        SONG_RATE,
        16,
        &in_sixteen_bits(&song(SONG_RATE)),
    );
    let sources = Sources::local();

    let alone = feel(&sources, &location, None, &Watch::default()).expect("a feel");
    let studied = study(&sources, &location, None, &Watch::default()).expect("a study");

    assert_eq!(alone, studied.feel);
}

#[test]
fn silence_studied_has_no_tempo_no_key_and_no_energy() {
    let tree = Tree::new();
    let location = tree.wave(
        "silence.wav",
        SONG_RATE,
        16,
        &vec![0; SONG_RATE as usize * 20],
    );

    let studied = study(&Sources::local(), &location, None, &Watch::default()).expect("a study");

    assert!(studied.feel.is_unheard(), "{:?}", studied.feel);
}
