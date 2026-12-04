use std::f64::consts::{FRAC_1_SQRT_2, TAU};

use resonate_core::{ChannelLayout, SampleRate, StreamSpec, eq::Biquad};

use crate::{Error, ProcessCount, Processor, Result, fused::multiply_add};

pub const CROSSOVER_HZ: f64 = 150.0;
const BUTTERWORTH_Q: f64 = FRAC_1_SQRT_2;
const DENORMAL_FLOOR: f64 = 1e-30;
const CHANNELS: usize = 2;
const SECTIONS_A_BAND: usize = 2;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Side {
    Low,
    High,
}

fn butterworth(side: Side, rate: SampleRate) -> Biquad {
    let angle = TAU * CROSSOVER_HZ / f64::from(rate.hz());
    let (sine, cosine) = angle.sin_cos();
    let alpha = sine / (2.0 * BUTTERWORTH_Q);
    let below = 1.0 + alpha;

    let (outer, middle) = match side {
        Side::Low => ((1.0 - cosine) / 2.0, 1.0 - cosine),
        Side::High => ((1.0 + cosine) / 2.0, -(1.0 + cosine)),
    };

    Biquad {
        b0: outer / below,
        b1: middle / below,
        b2: outer / below,
        a1: -2.0 * cosine / below,
        a2: (1.0 - alpha) / below,
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Section {
    behind_in: f64,
    further_behind_in: f64,
    behind_out: f64,
    further_behind_out: f64,
}

impl Section {
    fn run(&mut self, filter: &Biquad, sample: f64) -> f64 {
        let fed_forward = multiply_add(
            filter.b2,
            self.further_behind_in,
            multiply_add(filter.b1, self.behind_in, filter.b0 * sample),
        );
        let settled = multiply_add(-filter.a2, self.further_behind_out, fed_forward);
        let out = usable(multiply_add(-filter.a1, self.behind_out, settled));

        self.further_behind_in = self.behind_in;
        self.behind_in = sample;
        self.further_behind_out = self.behind_out;
        self.behind_out = out;
        out
    }
}

#[derive(Clone, Copy, Debug)]
struct Band {
    filter: Biquad,
    sections: [Section; SECTIONS_A_BAND],
}

impl Band {
    fn of(side: Side, rate: SampleRate) -> Self {
        Self {
            filter: butterworth(side, rate),
            sections: [Section::default(); SECTIONS_A_BAND],
        }
    }

    fn run(&mut self, sample: f64) -> f64 {
        let filter = self.filter;

        self.sections
            .iter_mut()
            .fold(sample, |carried, section| section.run(&filter, carried))
    }

    fn clear(&mut self) {
        self.sections = [Section::default(); SECTIONS_A_BAND];
    }
}

fn usable(value: f64) -> f64 {
    if (DENORMAL_FLOOR..f64::INFINITY).contains(&value.abs()) {
        value
    } else {
        0.0
    }
}

pub struct SingAlong {
    low_left: Band,
    low_right: Band,
    high_apart: Band,
}

impl SingAlong {
    pub fn new() -> Self {
        Self::at(SampleRate::HZ_48000)
    }

    fn at(rate: SampleRate) -> Self {
        Self {
            low_left: Band::of(Side::Low, rate),
            low_right: Band::of(Side::Low, rate),
            high_apart: Band::of(Side::High, rate),
        }
    }
}

impl Default for SingAlong {
    fn default() -> Self {
        Self::new()
    }
}

impl Processor for SingAlong {
    fn prepare(&mut self, spec: StreamSpec, max_frames_in: usize) -> Result<usize> {
        if spec.channel_count() != ChannelLayout::Stereo.count() {
            return Err(Error::ChannelMismatch {
                expected: ChannelLayout::Stereo.count(),
                actual: spec.channel_count(),
            });
        }
        *self = Self::at(spec.rate);
        Ok(max_frames_in)
    }

    fn reset(&mut self) {
        for band in [
            &mut self.low_left,
            &mut self.low_right,
            &mut self.high_apart,
        ] {
            band.clear();
        }
    }

    fn latency_frames(&self) -> f64 {
        0.0
    }

    fn is_transparent(&self) -> bool {
        false
    }

    fn process(&mut self, input: &[f64], output: &mut [f64]) -> ProcessCount {
        let (heard, _) = input.as_chunks::<CHANNELS>();
        let (written, _) = output.as_chunks_mut::<CHANNELS>();

        let frames = heard.len().min(written.len());

        for (&[left, right], out) in heard.iter().zip(written.iter_mut()) {
            let (left, right) = (usable(left), usable(right));

            let apart = self.high_apart.run(left - right);

            *out = [
                self.low_left.run(left) + apart,
                self.low_right.run(right) - apart,
            ];
        }
        ProcessCount {
            frames_in: frames,
            frames_out: frames,
        }
    }

    fn flush(&mut self, _output: &mut [f64]) -> usize {
        0
    }
}

#[cfg(test)]
mod tests {
    use resonate_core::SampleFormat;

    use super::*;

    const RATE: SampleRate = SampleRate::HZ_48000;
    const SECONDS: usize = 2;

    fn sung(rate: SampleRate, input: &[f64]) -> Vec<f64> {
        let mut stage = SingAlong::new();

        stage
            .prepare(
                StreamSpec::new(rate, ChannelLayout::Stereo, SampleFormat::F32),
                input.len(),
            )
            .expect("a stage");

        let mut out = vec![0.0; input.len()];

        let counted = stage.process(input, &mut out);

        assert_eq!(counted.frames_out * CHANNELS, input.len());
        out
    }

    fn tone(hz: f64, rate: SampleRate, panned: [f64; CHANNELS]) -> Vec<f64> {
        let frames = rate.hz() as usize * SECONDS;

        (0..frames)
            .flat_map(|at| {
                let wave = (TAU * hz * at as f64 / f64::from(rate.hz())).sin();
                panned.map(|share| wave * share)
            })
            .collect()
    }

    fn level(signal: &[f64], channel: usize) -> f64 {
        let (frames, _) = signal.as_chunks::<CHANNELS>();

        let settled = &frames[frames.len() / 2..];
        let power = settled
            .iter()
            .map(|frame| frame[channel] * frame[channel])
            .sum::<f64>()
            / settled.len() as f64;

        (power * 2.0).sqrt()
    }

    fn decibels(amplitude: f64) -> f64 {
        20.0 * amplitude.log10()
    }

    fn summed_band_level(hz: f64, rate: SampleRate) -> f64 {
        let mut low = Band::of(Side::Low, rate);
        let mut high = Band::of(Side::High, rate);

        let frames = rate.hz() as usize * SECONDS;
        let summed: Vec<f64> = (0..frames)
            .map(|at| {
                let sample = (TAU * hz * at as f64 / f64::from(rate.hz())).sin();
                low.run(sample) + high.run(sample)
            })
            .collect();

        summed[frames / 2..]
            .iter()
            .fold(0.0, |loudest, sample| sample.abs().max(loudest))
    }

    #[test]
    fn a_centred_voice_above_the_crossover_is_cancelled_by_more_than_forty_decibels() {
        for rate in [SampleRate::HZ_44100, RATE, SampleRate::HZ_192000] {
            for hz in [1_000.0, 3_000.0, 8_000.0] {
                let out = sung(rate, &tone(hz, rate, [0.5, 0.5]));

                for channel in 0..CHANNELS {
                    let left_over = decibels(level(&out, channel) / 0.5);

                    assert!(left_over < -40.0, "{hz} Hz at {rate}: {left_over} dB");
                }
            }
        }
    }

    #[test]
    fn a_hard_panned_tone_keeps_its_level_in_its_own_channel() {
        for hz in [1_000.0, 3_000.0, 8_000.0] {
            for (panned, own) in [([0.5, 0.0], 0), ([0.0, 0.5], 1)] {
                let out = sung(RATE, &tone(hz, RATE, panned));

                let kept = decibels(level(&out, own) / 0.5);

                assert!(kept.abs() < 0.05, "{hz} Hz: {kept} dB");
            }
        }
    }

    #[test]
    fn a_centred_bass_tone_under_the_crossover_keeps_its_level_within_half_a_decibel() {
        for rate in [SampleRate::HZ_44100, RATE, SampleRate::HZ_192000] {
            for hz in [40.0, 60.0, 70.0] {
                let out = sung(rate, &tone(hz, rate, [0.5, 0.5]));

                for channel in 0..CHANNELS {
                    let kept = decibels(level(&out, channel) / 0.5);

                    assert!(kept.abs() < 0.5, "{hz} Hz at {rate}: {kept} dB");
                }
            }
        }
    }

    #[test]
    fn the_two_bands_of_the_crossover_sum_flat() {
        for rate in [SampleRate::HZ_44100, RATE, SampleRate::HZ_192000] {
            for hz in [30.0, 100.0, CROSSOVER_HZ, 200.0, 400.0, 1_000.0, 10_000.0] {
                let summed = decibels(summed_band_level(hz, rate));

                assert!(summed.abs() < 0.01, "{hz} Hz at {rate}: {summed} dB");
            }
        }
    }

    #[test]
    fn the_bands_meet_at_the_crossover_six_decibels_down_and_in_phase() {
        let low = butterworth(Side::Low, RATE);
        let high = butterworth(Side::High, RATE);

        let low_db = 2.0 * low.magnitude_db(CROSSOVER_HZ, RATE);
        let high_db = 2.0 * high.magnitude_db(CROSSOVER_HZ, RATE);

        assert!((low_db + 6.02).abs() < 0.01, "{low_db}");
        assert!((high_db + 6.02).abs() < 0.01, "{high_db}");
    }

    #[test]
    fn a_stage_given_anything_but_stereo_is_refused() {
        for layout in [ChannelLayout::Mono, ChannelLayout::Surround51] {
            let spec = StreamSpec::new(RATE, layout, SampleFormat::F32);

            let refused = SingAlong::new().prepare(spec, 64);

            assert!(matches!(refused, Err(Error::ChannelMismatch { .. })));
        }
    }

    #[test]
    fn a_sample_that_is_not_a_number_or_infinite_leaves_nothing_behind() {
        for corrupt in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
            let mut stage = SingAlong::new();

            stage
                .prepare(
                    StreamSpec::new(RATE, ChannelLayout::Stereo, SampleFormat::F32),
                    1_000,
                )
                .expect("a stage");

            let mut out = vec![0.0; 2_000];

            stage.process(&[corrupt; 2_000], &mut out);

            assert!(out.iter().all(|sample| sample.is_finite()));

            stage.process(&[0.0; 2_000], &mut out);

            assert!(out.iter().all(|sample| *sample == 0.0), "{corrupt} rang on");
        }
    }

    #[test]
    fn reset_forgets_what_was_heard() {
        let mut stage = SingAlong::new();

        stage
            .prepare(
                StreamSpec::new(RATE, ChannelLayout::Stereo, SampleFormat::F32),
                1_000,
            )
            .expect("a stage");

        let mut out = vec![0.0; 2_000];

        stage.process(&tone(60.0, RATE, [1.0, 0.0])[..2_000], &mut out);
        stage.reset();

        let mut quiet = vec![1.0; 2_000];

        stage.process(&[0.0; 2_000], &mut quiet);

        assert!(quiet.iter().all(|sample| *sample == 0.0));
    }
}
