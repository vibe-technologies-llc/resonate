use std::path::Path;

use resonate_core::{ChannelLayout, SampleRate};
use resonate_dsp::SingAlong;

use crate::{
    analysis::fidelity::{Feed, MIDDLE_DBFS, response, spread_db},
    error::Result,
    lab::{
        metric::{Better, Metric, Reading, Shown, Tolerance},
        pair::Pair,
        readings::{Curve, Measured, find},
        subject::{Subject, SubjectName},
        suite::{Outcome, Suite},
    },
    report::plot::{Across, Frame, SERIES_CLASSES, Series, chart, written},
    subjects::stage::Stage,
};

const NAMED: &str = "Sing-along";
const BASS_HZ: f64 = 50.0;
const VOICE_HZ: f64 = 1_000.0;
const CENTRED: &str = "centred";
const PANNED_ACROSS: &str = "panned-across";
const PLOTTED_AT: Pair = Pair::at(SampleRate::HZ_48000);

pub const CENTRE_BASS: Metric = Metric::new(
    "centre-50-hz-db",
    "A centred source at 50 Hz (dB)",
    Better::Same,
    Tolerance::FINE_DECIBELS,
    Shown::Digits(2),
);
pub const CENTRE_VOICE: Metric = Metric::new(
    "centre-1-khz-db",
    "A centred source at 1 kHz (dB)",
    Better::Lower,
    Tolerance::DECIBELS,
    Shown::Digits(1),
);
pub const PANNED_SPREAD: Metric = Metric::new(
    "panned-spread-db",
    "A hard-panned source's own channel, spread 20 Hz–20 kHz (dB)",
    Better::Lower,
    Tolerance::FINE_DECIBELS,
    Shown::Digits(2),
);
pub const PANNED_ACROSS_VOICE: Metric = Metric::new(
    "panned-across-1-khz-db",
    "A hard-panned source in the other channel at 1 kHz (dB)",
    Better::Lower,
    Tolerance::DECIBELS,
    Shown::Digits(1),
);

const METRICS: [&Metric; 4] = [
    &CENTRE_BASS,
    &CENTRE_VOICE,
    &PANNED_SPREAD,
    &PANNED_ACROSS_VOICE,
];

fn nearest(points: &[(f64, f64)], hz: f64) -> f64 {
    points
        .iter()
        .min_by(|a, b| (a.0 / hz).ln().abs().total_cmp(&(b.0 / hz).ln().abs()))
        .map_or(f64::NAN, |&(_, db)| db)
}

pub struct SingingAlong;

impl Suite for SingingAlong {
    fn name(&self) -> &'static str {
        "sing-along"
    }

    fn title(&self) -> &'static str {
        "Sing-along"
    }

    fn about(&self) -> &'static str {
        "the centre cancelled above the crossover and kept under it, and a hard-panned source kept in its own channel and out of the other"
    }

    fn subjects(&self) -> Result<Vec<Box<dyn Subject>>> {
        Ok(vec![Box::new(
            Stage::new(NAMED.to_owned(), |_, _| Ok(Box::new(SingAlong::new())))
                .taking(ChannelLayout::Stereo),
        )])
    }

    fn pairs(&self) -> Vec<Pair> {
        [
            SampleRate::HZ_44100,
            SampleRate::HZ_48000,
            SampleRate::HZ_96000,
            SampleRate::HZ_192000,
        ]
        .map(Pair::at)
        .to_vec()
    }

    fn metrics(&self) -> &'static [&'static Metric] {
        &METRICS
    }

    fn measure(&self, subject: &dyn Subject, pair: Pair) -> Result<Outcome> {
        let centred = response(
            subject,
            pair,
            Feed::every(ChannelLayout::Stereo),
            MIDDLE_DBFS,
        )?
        .remove(0);
        let mut panned = response(
            subject,
            pair,
            Feed::only(ChannelLayout::Stereo, 0),
            MIDDLE_DBFS,
        )?;

        let across = panned.pop().unwrap_or_default();
        let own = panned.pop().unwrap_or_default();

        Ok(Outcome {
            readings: vec![
                Reading::of(&CENTRE_BASS, nearest(&centred, BASS_HZ)),
                Reading::of(&CENTRE_VOICE, nearest(&centred, VOICE_HZ)),
                Reading::of(&PANNED_SPREAD, spread_db(&own)),
                Reading::of(&PANNED_ACROSS_VOICE, nearest(&across, VOICE_HZ)),
            ],
            curves: vec![
                Curve {
                    name: CENTRED,
                    points: centred,
                },
                Curve {
                    name: PANNED_ACROSS,
                    points: across,
                },
            ],
        })
    }

    fn plotted(&self, directory: &Path, measured: &[Measured]) -> Result<()> {
        let case = find(measured, &SubjectName(NAMED.to_owned()), PLOTTED_AT);
        let series: Vec<Series> = [
            (CENTRED, "A centred source"),
            (PANNED_ACROSS, "A hard-panned source, the other channel"),
        ]
        .into_iter()
        .zip(SERIES_CLASSES)
        .filter_map(|((curve, name), class)| {
            case.and_then(|case| case.curve(curve)).map(|curve| Series {
                name: name.to_owned(),
                class,
                points: curve.points.clone(),
            })
        })
        .collect();
        let frame = Frame {
            from_hz: 20.0,
            to_hz: 20_000.0,
            floor_db: -80.0,
            ceiling_db: 6.0,
            across: Across::Octaves,
        };

        written(
            &directory.join("sing-along-48.svg"),
            &chart(
                &format!("What sings along, {PLOTTED_AT}"),
                &frame,
                &[],
                &series,
            ),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lab::suite::measured_as;

    #[test]
    fn the_centre_is_cancelled_above_the_crossover_and_kept_under_it() {
        let heard = measured_as(&SingingAlong, NAMED, Pair::at(SampleRate::HZ_48000));

        assert!(heard.value(&CENTRE_VOICE) < -40.0);
        assert!(heard.value(&CENTRE_BASS).abs() < 0.5);
        assert!(heard.value(&PANNED_SPREAD) < 0.01);
        assert!(heard.value(&PANNED_ACROSS_VOICE) < -100.0);
    }
}
