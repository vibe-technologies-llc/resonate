use std::f32::consts::PI;

use resonate_core::{Mode, MusicalKey, Tonality};

use crate::{Spectrum, spectrum::FLOOR_DB};

const KEY_FROM_HZ: f32 = 200.0;
const KEY_TO_HZ: f32 = 5_000.0;
const PITCH_CLASSES: usize = 12;
const A4_HZ: f32 = 440.0;
const A4_NOTE: f32 = 69.0;
const NOTES_AN_OCTAVE: f32 = 12.0;

const MAJOR_PROFILE: [f32; PITCH_CLASSES] = [
    0.748, 0.060, 0.488, 0.082, 0.670, 0.460, 0.096, 0.715, 0.104, 0.366, 0.057, 0.400,
];
const MINOR_PROFILE: [f32; PITCH_CLASSES] = [
    0.712, 0.084, 0.474, 0.618, 0.049, 0.460, 0.105, 0.747, 0.404, 0.067, 0.133, 0.330,
];

pub(crate) fn pitch_classes(spectrum: &Spectrum) -> [f32; PITCH_CLASSES] {
    let mut classes = [0.0_f32; PITCH_CLASSES];
    let bin_hz = spectrum.bin_hz();

    for (bin, level) in spectrum.levels().iter().enumerate() {
        let hz = bin as f32 * bin_hz;

        if !(KEY_FROM_HZ..=KEY_TO_HZ).contains(&hz) || *level <= FLOOR_DB {
            continue;
        }

        let note = A4_NOTE + NOTES_AN_OCTAVE * (hz / A4_HZ).log2();
        let nearest = note.round();

        let leaning = (PI * (note - nearest)).cos();
        let class = (nearest as i32).rem_euclid(PITCH_CLASSES as i32) as usize;

        classes[class] += 10_f32.powf(level / 20.0) * leaning * leaning;
    }
    classes
}

fn correlated(heard: &[f32; PITCH_CLASSES], profile: &[f32; PITCH_CLASSES], tonic: usize) -> f32 {
    let rotated = |class: usize| profile[(class + PITCH_CLASSES - tonic) % PITCH_CLASSES];
    let heard_mean = heard.iter().sum::<f32>() / PITCH_CLASSES as f32;
    let profile_mean = profile.iter().sum::<f32>() / PITCH_CLASSES as f32;
    let mut together = 0.0;
    let mut heard_spread = 0.0;
    let mut profile_spread = 0.0;

    for (class, level) in heard.iter().enumerate() {
        let off_heard = level - heard_mean;
        let off_profile = rotated(class) - profile_mean;

        together += off_heard * off_profile;
        heard_spread += off_heard * off_heard;
        profile_spread += off_profile * off_profile;
    }
    together / (heard_spread * profile_spread).sqrt()
}

pub(crate) fn key_of(spectrum: &Spectrum) -> Option<Tonality> {
    let heard = pitch_classes(spectrum);
    let loudest = heard.iter().copied().fold(0.0_f32, f32::max);
    let quietest = heard.iter().copied().fold(f32::INFINITY, f32::min);

    if !(loudest > 0.0 && loudest.is_finite() && loudest > quietest) {
        return None;
    }

    (0..PITCH_CLASSES as u8)
        .flat_map(|tonic| {
            [
                (tonic, Mode::Major, &MAJOR_PROFILE),
                (tonic, Mode::Minor, &MINOR_PROFILE),
            ]
        })
        .filter_map(|(tonic, mode, profile)| {
            let key = MusicalKey::new(tonic, mode)?;
            let fit = correlated(&heard, profile, usize::from(tonic));

            fit.is_finite().then_some(Tonality {
                key,
                confidence: fit.max(0.0),
            })
        })
        .fold(None, |best: Option<Tonality>, tried| match best {
            Some(best) if best.confidence >= tried.confidence => Some(best),
            _ => Some(tried),
        })
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;

    const BIN_HZ: f32 = 44_100.0 / 4_096.0;
    const BINS: usize = 2_049;

    fn sounding(notes: &[(f32, f32)]) -> Spectrum {
        let mut power = vec![0.0_f32; BINS];

        for (note, weight) in notes {
            let hz = A4_HZ * 2_f32.powf((note - A4_NOTE) / NOTES_AN_OCTAVE);

            for harmonic in 1..=4 {
                let at = hz * harmonic as f32 / BIN_HZ;
                let bin = at.round() as usize;

                if let Some(slot) = power.get_mut(bin) {
                    *slot += weight / (harmonic * harmonic) as f32;
                }
            }
        }

        let levels = power
            .into_iter()
            .map(|power| {
                if power > 0.0 {
                    10.0 * power.log10()
                } else {
                    FLOOR_DB
                }
            })
            .collect();
        Spectrum::new(BIN_HZ, levels, Duration::from_secs(30))
    }

    fn chords(progression: &[[f32; 3]]) -> Spectrum {
        let notes: Vec<(f32, f32)> = progression
            .iter()
            .flatten()
            .flat_map(|note| [(*note, 1.0), (note + 12.0, 0.5)])
            .collect();
        sounding(&notes)
    }

    #[test]
    fn a_progression_in_a_major_key_is_heard_in_that_key() {
        let c_major = chords(&[
            [60.0, 64.0, 67.0],
            [65.0, 69.0, 72.0],
            [67.0, 71.0, 74.0],
            [60.0, 64.0, 67.0],
        ]);

        let heard = key_of(&c_major).expect("a key");

        assert_eq!(heard.key.spelled(), "C");
        assert!(heard.confidence > 0.7, "{heard:?}");
    }

    #[test]
    fn a_progression_in_a_minor_key_is_heard_in_that_key() {
        let a_minor = chords(&[
            [69.0, 72.0, 76.0],
            [62.0, 65.0, 69.0],
            [64.0, 68.0, 71.0],
            [69.0, 72.0, 76.0],
        ]);

        assert_eq!(key_of(&a_minor).expect("a key").key.spelled(), "Am");
    }

    #[test]
    fn every_key_transposed_is_heard_transposed() {
        for tonic in 0..12_u8 {
            let up = f32::from(tonic);
            let major = chords(&[
                [60.0 + up, 64.0 + up, 67.0 + up],
                [65.0 + up, 69.0 + up, 72.0 + up],
                [67.0 + up, 71.0 + up, 74.0 + up],
                [60.0 + up, 64.0 + up, 67.0 + up],
            ]);

            assert_eq!(
                key_of(&major).map(|heard| heard.key),
                MusicalKey::new(tonic, Mode::Major),
                "{tonic}"
            );
        }
    }

    #[test]
    fn silence_has_no_key() {
        let silence = Spectrum::new(BIN_HZ, vec![FLOOR_DB; BINS], Duration::ZERO);

        assert_eq!(key_of(&silence), None);
    }
}
