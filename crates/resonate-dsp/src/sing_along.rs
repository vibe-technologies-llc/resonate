use std::{f64::consts::PI, sync::Arc};

use realfft::{ComplexToReal, RealFftPlanner, RealToComplex, num_complex::Complex};
use resonate_core::{ChannelLayout, SampleRate, StreamSpec};

use crate::{Error, ProcessCount, Processor, Result};

pub const CROSSOVER_HZ: f64 = 150.0;
const CROSSOVER_SPANS_A_RATIO_OF: f64 = 1.35;
const FRAME_AT_48_KHZ: usize = 4_096;
const HOPS_A_FRAME: usize = 4;
const SYNTHESIS_GAIN: f64 = 2.0 / HOPS_A_FRAME as f64;
const HEARD_OVER_SECONDS: f64 = 0.1;
const NEIGHBOURS_WEIGHED: [f64; 7] = [1.0, 2.0, 3.0, 4.0, 3.0, 2.0, 1.0];
const NEIGHBOURS_REACH: usize = NEIGHBOURS_WEIGHED.len() / 2;
const ATTACK_REACH_HZ: f64 = 220.0;
const ATTACK_RISE: f64 = 0.52;
const FULL_ATTACK_RISE: f64 = 0.70;
const PEAK_OVER_BAND_POWER: f64 = 3.0;
const ATTACK_MAGNITUDE_RATIO: f64 = 1.1;
const QUIETER_CHANNEL_SHARE: f64 = 0.2;
const MINIMUM_SUM_POWER_SHARE: f64 = 0.01;
const KEEP_OF_AN_ATTACK: f64 = 0.95;
const CENTRE_DELAY_SECONDS: f64 = 0.00025;
const TAKEN_WHOLE_WITHIN_DB: f64 = 3.0;
const KEPT_FROM_DB: f64 = 6.0;
const COHERENCE_STEEPNESS: i32 = 8;
const UNDECIDED_SHARE: f64 = 1e-9;
const SILENT_POWER: f64 = 1e-30;
const DENORMAL_FLOOR: f64 = 1e-30;
const CHANNELS: usize = 2;

fn frame_size_at(rate: SampleRate) -> usize {
    ((FRAME_AT_48_KHZ as f64 * f64::from(rate.hz()) / 48_000.0).round() as usize)
        .next_power_of_two()
        .max(HOPS_A_FRAME * 2)
}

fn usable(value: f64) -> f64 {
    if (DENORMAL_FLOOR..f64::INFINITY).contains(&value.abs()) {
        value
    } else {
        0.0
    }
}

fn sine_window(size: usize) -> Vec<f64> {
    (0..size)
        .map(|n| (PI * (n as f64 + 0.5) / size as f64).sin())
        .collect()
}

fn share_cancelled_at(hertz: f64) -> f64 {
    let lowest = CROSSOVER_HZ / CROSSOVER_SPANS_A_RATIO_OF;
    let across = (hertz.max(f64::MIN_POSITIVE) / lowest).ln()
        / (CROSSOVER_SPANS_A_RATIO_OF * CROSSOVER_SPANS_A_RATIO_OF).ln();

    0.5 - 0.5 * (PI * across.clamp(0.0, 1.0)).cos()
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Heard {
    left: f64,
    right: f64,
    between: Complex<f64>,
}

impl Heard {
    fn of(left: Complex<f64>, right: Complex<f64>) -> Self {
        Self {
            left: left.norm_sqr(),
            right: right.norm_sqr(),
            between: left * right.conj(),
        }
    }

    fn eased_towards(self, now: Self, step: f64) -> Self {
        let eased = |was: f64, is: f64| usable(was + (is - was) * step);

        Self {
            left: eased(self.left, now.left),
            right: eased(self.right, now.right),
            between: Complex::new(
                eased(self.between.re, now.between.re),
                eased(self.between.im, now.between.im),
            ),
        }
    }

    fn weighed(self, weight: f64) -> Self {
        Self {
            left: self.left * weight,
            right: self.right * weight,
            between: self.between * weight,
        }
    }

    fn plus(self, other: Self) -> Self {
        Self {
            left: self.left + other.left,
            right: self.right + other.right,
            between: self.between + other.between,
        }
    }

    fn power(self) -> f64 {
        self.left + self.right
    }

    fn centre_present(self) -> f64 {
        let power = self.power().max(SILENT_POWER);
        let balanced = self.left.min(self.right) / (QUIETER_CHANNEL_SHARE * power);
        let in_both = (1.0 + 2.0 * self.between.re / power) / MINIMUM_SUM_POWER_SHARE;

        balanced.min(in_both).clamp(0.0, 1.0)
    }

    fn taken(self, least_alignment: f64, share: f64) -> Taken {
        let total = self.left + self.right;
        let lesser = self.left.min(self.right);
        let alike = self.between.norm_sqr().sqrt();

        if !(total > SILENT_POWER && alike > 0.0 && lesser > 0.0) {
            return Taken::NOTHING;
        }

        let coherence = (alike * alike / (self.left * self.right)).min(1.0);
        let alignment = self.between.re / alike;
        let too_late = ((least_alignment - alignment) * 2.0).clamp(0.0, 1.0);

        let diffuse = (1.0 - coherence) * ((1.0 - alignment) * 3.0).clamp(0.0, 1.0);
        let in_step = Complex::new(self.between.re.max(0.0), 0.0);

        let aligned = in_step + (self.between - in_step) * coherence;
        let together = in_step.re + (alike - in_step.re) * coherence;

        let length = aligned.norm_sqr().sqrt();

        if together <= 0.0 || length <= 0.0 {
            return Taken::NOTHING;
        }

        let turned = aligned / length;

        let one_source = coherence.powi(COHERENCE_STEEPNESS);

        let taken_whole = if one_source > SILENT_POWER {
            one_source * share_taken_off_the_centre(10.0 * (self.left / self.right).log10().abs())
        } else {
            0.0
        };
        let [from_left, from_right] = self
            .shared_centre(lesser, together)
            .map(|weight| weight * (1.0 - one_source));

        Taken {
            left_from_left: from_left + taken_whole,
            right_from_right: from_right + taken_whole,
            left_from_right: turned * from_right,
            right_from_left: turned.conj() * from_left,
        }
        .scaled(share * (1.0 - too_late.max(diffuse)))
    }

    fn shared_centre(self, lesser: f64, together: f64) -> [f64; CHANNELS] {
        let total = self.left + self.right;
        let centred = together.min(lesser);
        let only_left = self.left - centred;
        let only_right = self.right - centred;

        let undecided = UNDECIDED_SHARE * centred * total;

        let whole = centred * (only_left + only_right) + only_left * only_right + 2.0 * undecided;

        if whole <= 0.0 {
            return [0.0; CHANNELS];
        }

        let taken = if together > lesser {
            share_taken_off_the_centre(20.0 * (together / lesser).log10())
        } else {
            1.0
        };
        let weight = |other_alone: f64| (centred * other_alone + undecided) / whole * taken;

        [weight(only_right), weight(only_left)]
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Taken {
    left_from_left: f64,
    right_from_right: f64,
    left_from_right: Complex<f64>,
    right_from_left: Complex<f64>,
}

impl Taken {
    const NOTHING: Self = Self {
        left_from_left: 0.0,
        right_from_right: 0.0,
        left_from_right: Complex::new(0.0, 0.0),
        right_from_left: Complex::new(0.0, 0.0),
    };

    fn scaled(self, by: f64) -> Self {
        Self {
            left_from_left: self.left_from_left * by,
            right_from_right: self.right_from_right * by,
            left_from_right: self.left_from_right * by,
            right_from_left: self.right_from_left * by,
        }
    }
}

fn share_taken_off_the_centre(decibels: f64) -> f64 {
    let across = (decibels - TAKEN_WHOLE_WITHIN_DB) / (KEPT_FROM_DB - TAKEN_WHOLE_WITHIN_DB);

    0.5 + 0.5 * (PI * across.clamp(0.0, 1.0)).cos()
}

#[derive(Clone, Copy, Default)]
struct Band {
    rise: f64,
    magnitude: f64,
    recent: f64,
}

impl Band {
    fn include(&mut self, power: f64, recent: f64) {
        self.rise += power / (power + recent + SILENT_POWER);
        self.magnitude += power.sqrt();
        self.recent += recent.sqrt();
    }

    fn attack(self, before: Self, bins: usize, power: f64) -> f64 {
        let rise = (self.rise - before.rise) / bins as f64;
        let onset = ((rise - ATTACK_RISE) / (FULL_ATTACK_RISE - ATTACK_RISE)).clamp(0.0, 1.0);
        let magnitude = self.magnitude - before.magnitude;
        let growth = magnitude / (self.recent - before.recent).max(SILENT_POWER);
        let rising = ((growth - ATTACK_MAGNITUDE_RATIO) * 4.0).clamp(0.0, 1.0);
        let average = magnitude / bins as f64;
        let broadband =
            (PEAK_OVER_BAND_POWER * average * average / power.max(SILENT_POWER)).min(1.0);

        KEEP_OF_AN_ATTACK * onset * rising * broadband
    }
}

struct Bin {
    cancelled: f64,
    least_alignment: f64,
    now: Heard,
    recent: Heard,
}

struct Ear {
    history: Vec<f64>,
    accumulated: Vec<f64>,
    spectrum: Vec<Complex<f64>>,
}

impl Ear {
    fn sized(size: usize, bins: usize) -> Self {
        Self {
            history: vec![0.0; size],
            accumulated: vec![0.0; size],
            spectrum: vec![Complex::default(); bins],
        }
    }

    fn clear(&mut self) {
        self.history.fill(0.0);
        self.accumulated.fill(0.0);
        self.spectrum.fill(Complex::default());
    }
}

pub struct SingAlong {
    size: usize,
    hop: usize,
    window: Vec<f64>,
    bins: Vec<Bin>,
    bands: Vec<Band>,
    reach: usize,
    forward: Option<Arc<dyn RealToComplex<f64>>>,
    inverse: Option<Arc<dyn ComplexToReal<f64>>>,
    forward_scratch: Vec<Complex<f64>>,
    inverse_scratch: Vec<Complex<f64>>,
    frame: Vec<f64>,
    ears: [Ear; CHANNELS],
    taking: Vec<Taken>,
    step: f64,
    filled: usize,
    taken: u64,
    emitted: u64,
    preroll: u64,
}

impl SingAlong {
    pub fn frames_out_at_most(rate: SampleRate, frames_in: usize) -> usize {
        frames_in + frame_size_at(rate) / HOPS_A_FRAME
    }

    pub fn new() -> Self {
        Self {
            size: 0,
            hop: 0,
            window: Vec::new(),
            bins: Vec::new(),
            bands: Vec::new(),
            reach: 0,
            forward: None,
            inverse: None,
            forward_scratch: Vec::new(),
            inverse_scratch: Vec::new(),
            frame: Vec::new(),
            ears: [Ear::sized(0, 0), Ear::sized(0, 0)],
            taking: Vec::new(),
            step: 1.0,
            filled: 0,
            taken: 0,
            emitted: 0,
            preroll: 0,
        }
    }

    const fn least_held(&self) -> usize {
        self.size - self.hop
    }

    fn push(&mut self, frame: [f64; CHANNELS], output: &mut [f64], produced: &mut usize) {
        let at = self.size - self.hop + self.filled;

        for (ear, sample) in self.ears.iter_mut().zip(frame) {
            if let Some(slot) = ear.history.get_mut(at) {
                *slot = usable(sample);
            }
        }

        self.filled += 1;

        if self.filled == self.hop {
            self.run_a_hop(output, produced);
        }
    }

    fn run_a_hop(&mut self, output: &mut [f64], produced: &mut usize) {
        self.filled = 0;
        self.analyse();
        self.listen();
        self.weigh();
        self.cancel_the_centre();
        self.synthesise();

        for offset in 0..self.hop {
            self.taken_out(offset, output, produced);
        }

        let hop = self.hop;

        for ear in &mut self.ears {
            ear.history.copy_within(hop.., 0);
            ear.accumulated.copy_within(hop.., 0);

            let size = ear.accumulated.len();

            if let Some(vacated) = ear.accumulated.get_mut(size - hop..) {
                vacated.fill(0.0);
            }
        }
    }

    fn analyse(&mut self) {
        for ear in &mut self.ears {
            for ((slot, sample), weight) in
                self.frame.iter_mut().zip(&ear.history).zip(&self.window)
            {
                *slot = sample * weight;
            }

            let transformed = self.forward.as_ref().is_some_and(|forward| {
                forward
                    .process_with_scratch(
                        &mut self.frame,
                        &mut ear.spectrum,
                        &mut self.forward_scratch,
                    )
                    .is_ok()
            });

            if !transformed {
                ear.spectrum.fill(Complex::default());
            }
        }
    }

    fn listen(&mut self) {
        let [left, right] = &self.ears;
        let mut band = Band::default();

        for (((bin, through), left), right) in self
            .bins
            .iter_mut()
            .zip(self.bands.iter_mut().skip(1))
            .zip(&left.spectrum)
            .zip(&right.spectrum)
        {
            bin.now = Heard::of(*left, *right);
            bin.recent = bin.recent.eased_towards(bin.now, self.step);
            band.include(bin.now.power(), bin.recent.power());
            *through = band;
        }
    }

    fn weigh(&mut self) {
        let last = self.bins.len().saturating_sub(1);

        for (at, (taken, bin)) in self.taking.iter_mut().zip(&self.bins).enumerate() {
            if bin.cancelled <= 0.0 {
                *taken = Taken::NOTHING;
                continue;
            }

            let mut now = Heard::default();
            let mut recent = Heard::default();

            for (offset, weight) in NEIGHBOURS_WEIGHED.iter().enumerate() {
                let index = (at + offset).saturating_sub(NEIGHBOURS_REACH).min(last);

                if let Some(neighbour) = self.bins.get(index) {
                    now = now.plus(neighbour.now.weighed(*weight));
                    recent = recent.plus(neighbour.recent.weighed(*weight));
                }
            }

            let start = at.saturating_sub(self.reach);
            let end = (at + self.reach + 1).min(self.bins.len());

            let attack = match (self.bands.get(start), self.bands.get(end)) {
                (Some(before), Some(through)) => {
                    through.attack(*before, end - start, bin.now.power())
                }

                _ => 0.0,
            };
            let share = bin.cancelled * now.centre_present() * (1.0 - attack);

            *taken = recent.taken(bin.least_alignment, share);
        }
    }

    fn cancel_the_centre(&mut self) {
        let [left, right] = &mut self.ears;

        for ((left, right), taken) in left
            .spectrum
            .iter_mut()
            .zip(right.spectrum.iter_mut())
            .zip(&self.taking)
        {
            let (heard_left, heard_right) = (*left, *right);

            *left -= heard_left * taken.left_from_left + heard_right * taken.left_from_right;
            *right -= heard_right * taken.right_from_right + heard_left * taken.right_from_left;
        }
    }

    fn synthesise(&mut self) {
        let scale = SYNTHESIS_GAIN / self.size as f64;

        for ear in &mut self.ears {
            if let Some(first) = ear.spectrum.first_mut() {
                first.im = 0.0;
            }

            if let Some(last) = ear.spectrum.last_mut() {
                last.im = 0.0;
            }

            let transformed = self.inverse.as_ref().is_some_and(|inverse| {
                inverse
                    .process_with_scratch(
                        &mut ear.spectrum,
                        &mut self.frame,
                        &mut self.inverse_scratch,
                    )
                    .is_ok()
            });

            if !transformed {
                self.frame.fill(0.0);
            }

            for ((into, value), weight) in ear
                .accumulated
                .iter_mut()
                .zip(&self.frame)
                .zip(&self.window)
            {
                *into = usable(*into + value * weight * scale);
            }
        }
    }

    fn taken_out(&mut self, offset: usize, output: &mut [f64], produced: &mut usize) {
        if self.preroll > 0 {
            self.preroll -= 1;
            return;
        }

        if self.emitted >= self.taken {
            return;
        }

        let Some(slot) = output.get_mut(*produced * CHANNELS..(*produced + 1) * CHANNELS) else {
            return;
        };

        for (sample, ear) in slot.iter_mut().zip(&self.ears) {
            *sample = ear.accumulated.get(offset).copied().unwrap_or_default();
        }

        *produced += 1;
        self.emitted += 1;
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

        let rate = f64::from(spec.rate.hz());
        let size = frame_size_at(spec.rate);
        let hop = size / HOPS_A_FRAME;
        let bins = size / 2 + 1;

        let mut planner = RealFftPlanner::<f64>::new();

        let forward = planner.plan_fft_forward(size);
        let inverse = planner.plan_fft_inverse(size);

        self.size = size;
        self.hop = hop;
        self.window = sine_window(size);

        let bin_hz = rate / size as f64;

        self.reach = (ATTACK_REACH_HZ / bin_hz).round() as usize;
        self.bands = vec![Band::default(); bins + 1];
        self.bins = (0..bins)
            .map(|bin| {
                let hz = bin as f64 * bin_hz;
                Bin {
                    cancelled: share_cancelled_at(hz),
                    least_alignment: (2.0 * PI * CENTRE_DELAY_SECONDS * hz).min(PI).cos(),
                    now: Heard::default(),
                    recent: Heard::default(),
                }
            })
            .collect();
        self.forward_scratch = forward.make_scratch_vec();
        self.inverse_scratch = inverse.make_scratch_vec();
        self.forward = Some(forward);
        self.inverse = Some(inverse);
        self.frame = vec![0.0; size];
        self.ears = [Ear::sized(size, bins), Ear::sized(size, bins)];
        self.taking = vec![Taken::NOTHING; bins];
        self.step = 1.0 - (-(hop as f64) / (HEARD_OVER_SECONDS * rate)).exp();
        self.reset();
        Ok(self.max_output_frames(max_frames_in))
    }

    fn max_output_frames(&self, frames_in: usize) -> usize {
        frames_in + self.hop
    }

    fn max_flush_frames(&self) -> usize {
        self.size
    }

    fn reset(&mut self) {
        for ear in &mut self.ears {
            ear.clear();
        }

        for bin in &mut self.bins {
            bin.recent = Heard::default();
        }

        self.taking.fill(Taken::NOTHING);
        self.filled = 0;
        self.taken = 0;
        self.emitted = 0;
        self.preroll = self.least_held() as u64;
    }

    fn latency_frames(&self) -> f64 {
        self.least_held() as f64
    }

    fn frames_held(&self) -> usize {
        self.taken.saturating_sub(self.emitted) as usize
    }

    fn frames_short_of_its_latency(&self) -> usize {
        self.least_held().saturating_sub(self.frames_held())
    }

    fn frames_past_its_latency(&self) -> usize {
        self.frames_held().saturating_sub(self.least_held())
    }

    fn is_transparent(&self) -> bool {
        false
    }

    fn process(&mut self, input: &[f64], output: &mut [f64]) -> ProcessCount {
        let (heard, _) = input.as_chunks::<CHANNELS>();
        let mut produced = 0;

        for frame in heard {
            self.taken += 1;
            self.push(*frame, output, &mut produced);
        }
        ProcessCount {
            frames_in: heard.len(),
            frames_out: produced,
        }
    }

    fn flush(&mut self, output: &mut [f64]) -> usize {
        let mut produced = 0;
        let mut guard = self.size * 2;

        while self.emitted < self.taken && guard > 0 {
            self.push([0.0; CHANNELS], output, &mut produced);
            guard -= 1;
        }
        produced
    }
}

#[cfg(test)]
mod tests {
    use std::f64::consts::TAU;

    use resonate_core::SampleFormat;

    use super::*;

    const RATE: SampleRate = SampleRate::HZ_48000;
    const SECONDS: usize = 2;
    const SEED: u64 = 0x5EED_0FA0_C01A_D00D;

    fn prepared(rate: SampleRate, frames: usize) -> SingAlong {
        let mut stage = SingAlong::new();

        stage
            .prepare(
                StreamSpec::new(rate, ChannelLayout::Stereo, SampleFormat::F32),
                frames,
            )
            .expect("a stage");
        stage
    }

    fn sung(rate: SampleRate, input: &[f64]) -> Vec<f64> {
        let frames = input.len() / CHANNELS;
        let mut stage = prepared(rate, frames);

        let mut out = vec![0.0; stage.max_output_frames(frames) * CHANNELS];
        let mut tail = vec![0.0; stage.max_flush_frames() * CHANNELS];

        let counted = stage.process(input, &mut out);
        let flushed = stage.flush(&mut tail);

        out.truncate(counted.frames_out * CHANNELS);
        out.extend_from_slice(&tail[..flushed * CHANNELS]);

        assert_eq!(out.len(), input.len());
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

    fn noise(frames: usize, seed: u64) -> Vec<f64> {
        let mut state = seed;

        (0..frames)
            .map(|_| {
                state ^= state << 13;
                state ^= state >> 7;
                state ^= state << 17;
                (state >> 11) as f64 / (1_u64 << 53) as f64 - 0.5
            })
            .collect()
    }

    fn interleaved(left: &[f64], right: &[f64]) -> Vec<f64> {
        left.iter().zip(right).flat_map(|(l, r)| [*l, *r]).collect()
    }

    fn channel(signal: &[f64], of: usize) -> Vec<f64> {
        signal.iter().skip(of).step_by(CHANNELS).copied().collect()
    }

    fn settled_power(samples: &[f64]) -> f64 {
        let settled = &samples[samples.len() / 4..samples.len() * 3 / 4];

        settled.iter().map(|sample| sample * sample).sum::<f64>() / settled.len() as f64
    }

    fn level(signal: &[f64], of: usize) -> f64 {
        (settled_power(&channel(signal, of)) * 2.0).sqrt()
    }

    fn decibels(amplitude: f64) -> f64 {
        20.0 * amplitude.log10()
    }

    fn power_decibels(power: f64) -> f64 {
        10.0 * power.log10()
    }

    fn difference(heard: &[f64], meant: &[f64]) -> Vec<f64> {
        heard.iter().zip(meant).map(|(a, b)| a - b).collect()
    }

    #[test]
    fn a_centred_voice_above_the_crossover_is_cancelled_by_more_than_forty_decibels() {
        for rate in [SampleRate::HZ_44100, RATE, SampleRate::HZ_192000] {
            for hz in [300.0, 1_000.0, 3_000.0, 8_000.0] {
                let out = sung(rate, &tone(hz, rate, [0.5, 0.5]));

                for of in 0..CHANNELS {
                    let left_over = decibels(level(&out, of) / 0.5);

                    assert!(left_over < -40.0, "{hz} Hz at {rate}: {left_over} dB");
                }
            }
        }
    }

    #[test]
    fn a_hard_panned_tone_keeps_its_level_and_its_place_and_leaves_the_other_channel_silent() {
        for hz in [60.0, 1_000.0, 3_000.0, 8_000.0] {
            for (panned, own) in [([0.5, 0.0], 0), ([0.0, 0.5], 1)] {
                let input = tone(hz, RATE, panned);

                let out = sung(RATE, &input);

                let kept = decibels(level(&out, own) / 0.5);
                let strayed = level(&out, 1 - own);
                let moved = settled_power(&difference(&out, &input));

                assert!(kept.abs() < 0.01, "{hz} Hz: {kept} dB");
                assert!(strayed < 1e-9, "{hz} Hz: {strayed}");
                assert!(moved < 1e-18, "{hz} Hz: {moved}");
            }
        }
    }

    #[test]
    fn a_centred_bass_tone_under_the_crossover_keeps_its_level_within_half_a_decibel() {
        for rate in [SampleRate::HZ_44100, RATE, SampleRate::HZ_192000] {
            for hz in [40.0, 60.0, 70.0] {
                let out = sung(rate, &tone(hz, rate, [0.5, 0.5]));

                for of in 0..CHANNELS {
                    let kept = decibels(level(&out, of) / 0.5);

                    assert!(kept.abs() < 0.5, "{hz} Hz at {rate}: {kept} dB");
                }
            }
        }
    }

    #[test]
    fn a_source_panned_six_decibels_off_the_centre_keeps_its_level_within_half_a_decibel() {
        for hz in [500.0, 2_000.0] {
            let out = sung(RATE, &tone(hz, RATE, [0.5, 0.25]));

            for (of, meant) in [(0, 0.5), (1, 0.25)] {
                let kept = decibels(level(&out, of) / meant);

                assert!(kept.abs() < 0.5, "{hz} Hz, channel {of}: {kept} dB");
            }
        }
    }

    #[test]
    fn a_centred_voice_is_cancelled_and_a_hard_panned_one_beside_it_is_kept_in_its_place() {
        let frames = RATE.hz() as usize * SECONDS * 2;
        let voice = noise(frames, SEED);
        let guitar = noise(frames, SEED.rotate_left(17));
        let silence = vec![0.0; frames];

        let mixed: Vec<f64> = voice.iter().zip(&guitar).map(|(v, g)| v + g).collect();

        let out = sung(RATE, &interleaved(&mixed, &voice));

        let left = channel(&out, 0);
        let right = channel(&out, 1);

        let voice_left_in_the_right = power_decibels(settled_power(&right) / settled_power(&voice));
        let guitar_moved =
            power_decibels(settled_power(&difference(&left, &guitar)) / settled_power(&guitar));
        let guitar_kept = power_decibels(settled_power(&left) / settled_power(&guitar));
        let alone = sung(RATE, &interleaved(&guitar, &silence));

        let untouched = power_decibels(
            settled_power(&difference(&channel(&alone, 0), &guitar)) / settled_power(&guitar),
        );

        assert!(
            voice_left_in_the_right < -12.0,
            "{voice_left_in_the_right} dB"
        );
        assert!(guitar_moved < -12.0, "{guitar_moved} dB");
        assert!(guitar_kept.abs() < 1.0, "{guitar_kept} dB");
        assert!(untouched < -200.0, "{untouched} dB");
    }

    fn sung_voice(fundamental: f64, rate: SampleRate, frames: usize) -> Vec<f64> {
        let hz = f64::from(rate.hz());
        let mut phases = [0.0_f64; 12];

        (0..frames)
            .map(|at| {
                let seconds = at as f64 / hz;
                let wobble = 2_f64.powf(0.5 / 12.0 * (TAU * 5.5 * seconds).sin());
                let syllable = 0.6 + 0.4 * (TAU * 3.0 * seconds).sin().abs();

                phases
                    .iter_mut()
                    .enumerate()
                    .map(|(harmonic, phase)| {
                        let partial = fundamental * (harmonic + 1) as f64 * wobble;

                        *phase += TAU * partial / hz;

                        if partial < hz / 2.0 {
                            phase.sin() / (harmonic + 1) as f64
                        } else {
                            0.0
                        }
                    })
                    .sum::<f64>()
                    * syllable
                    * 0.2
            })
            .collect()
    }

    fn voice_left_over(fundamental: f64, tilt_db: f64, late_by: usize) -> f64 {
        let frames = RATE.hz() as usize * SECONDS * 2;
        let tilt = 10_f64.powf(tilt_db / 40.0);
        let voice = sung_voice(fundamental, RATE, frames + late_by);

        let left_bed: Vec<f64> = noise(frames, SEED).iter().map(|b| b * 0.3).collect();
        let right_bed: Vec<f64> = noise(frames, SEED.rotate_left(29))
            .iter()
            .map(|b| b * 0.3)
            .collect();
        let left_voice: Vec<f64> = voice[..frames].iter().map(|v| v * tilt).collect();
        let right_voice: Vec<f64> = voice[late_by..].iter().map(|v| v / tilt).collect();

        let left: Vec<f64> = left_voice
            .iter()
            .zip(&left_bed)
            .map(|(v, b)| v + b)
            .collect();
        let right: Vec<f64> = right_voice
            .iter()
            .zip(&right_bed)
            .map(|(v, b)| v + b)
            .collect();

        let out = sung(RATE, &interleaved(&left, &right));

        let bed = interleaved(&left_bed, &right_bed);
        let voiced = interleaved(&left_voice, &right_voice);

        power_decibels(settled_power(&difference(&out, &bed)) / settled_power(&voiced))
    }

    #[test]
    fn a_high_voice_off_balance_or_late_in_one_channel_is_cancelled_as_well_as_a_low_one() {
        for (tilt_db, late_by) in [(0.0, 0), (2.0, 0), (3.0, 0), (0.0, 5), (0.0, 10)] {
            let low = voice_left_over(220.0, tilt_db, late_by);
            let high = voice_left_over(880.0, tilt_db, late_by);

            assert!(
                low < -12.0,
                "220 Hz, {tilt_db} dB, {late_by} late: {low} dB"
            );
            assert!(
                high < -12.0,
                "880 Hz, {tilt_db} dB, {late_by} late: {high} dB"
            );
            assert!(
                high - low < 3.0,
                "{tilt_db} dB, {late_by} late: {high} against {low}"
            );
        }
    }

    #[test]
    fn a_centred_tone_off_balance_or_a_little_late_in_one_channel_is_cancelled() {
        for hz in [1_000.0, 3_000.0, 8_000.0] {
            for (tilt_db, late_by) in [(2.0, 0), (3.0, 0), (0.0, 10)] {
                let tilt = 10_f64.powf(tilt_db / 40.0);
                let frames = RATE.hz() as usize * SECONDS;
                let wave = |at: usize| (TAU * hz * at as f64 / f64::from(RATE.hz())).sin() * 0.5;

                let input: Vec<f64> = (0..frames)
                    .flat_map(|at| [wave(at + late_by) * tilt, wave(at) / tilt])
                    .collect();

                let out = sung(RATE, &input);

                for of in 0..CHANNELS {
                    let left_over = decibels(level(&out, of) / 0.5);

                    assert!(
                        left_over < -40.0,
                        "{hz} Hz, {tilt_db} dB, {late_by} late: {left_over} dB"
                    );
                }
            }
        }
    }

    #[test]
    fn a_wide_pair_of_unrelated_sources_is_left_much_as_it_was() {
        let frames = RATE.hz() as usize * SECONDS * 2;
        let left = noise(frames, SEED);
        let right = noise(frames, SEED.rotate_left(29));

        let input = interleaved(&left, &right);

        let out = sung(RATE, &input);

        let changed =
            power_decibels(settled_power(&difference(&out, &input)) / settled_power(&input));

        assert!(changed < -14.0, "{changed} dB");
    }

    #[test]
    fn a_centred_drum_hit_survives_under_a_sustained_voice() {
        for rate in [SampleRate::HZ_44100, RATE, SampleRate::HZ_192000] {
            let second = rate.hz() as usize;
            let mut drums = vec![0.0; second * SECONDS];
            let hit = noise(second / 100, SEED);

            for start in [second, second + second / 4, second + second / 2] {
                drums[start..start + hit.len()].copy_from_slice(&hit);
            }

            let voice = tone(1_000.0, rate, [0.2; CHANNELS]);
            let drums = interleaved(&drums, &drums);

            let mix: Vec<_> = drums.iter().zip(&voice).map(|(d, v)| d + v).collect();
            let out = sung(rate, &mix);
            let error = difference(&out, &drums);
            let relative = power_decibels(settled_power(&error) / settled_power(&drums));

            assert!(relative < -10.0, "{rate}: {relative} dB");
        }
    }

    #[test]
    fn a_wide_low_note_is_not_taken_for_a_slightly_delayed_voice() {
        let input: Vec<_> = (0..RATE.hz() * SECONDS as u32)
            .flat_map(|at| {
                let phase = TAU * 500.0 * f64::from(at) / f64::from(RATE.hz());
                [phase.sin(), phase.cos()]
            })
            .collect();

        let out = sung(RATE, &input);
        let error =
            power_decibels(settled_power(&difference(&out, &input)) / settled_power(&input));

        assert!(error < -40.0, "{error} dB");
    }

    #[test]
    fn opposite_polarities_keep_the_side_of_the_mix() {
        for hz in [440.0, 3_000.0, 8_000.0] {
            let input = tone(hz, RATE, [0.5, -0.5]);
            let out = sung(RATE, &input);

            assert!(settled_power(&difference(&out, &input)) < 1e-18, "{hz} Hz");
        }
    }

    #[test]
    fn a_quieter_instrument_on_one_side_follows_a_voice_on_the_same_note() {
        let mut input = tone(880.0, RATE, [0.5; CHANNELS]);

        let turn = input.len() / 2;

        for [left, right] in input[turn..].as_chunks_mut::<CHANNELS>().0 {
            *left *= 0.1;
            *right = 0.0;
        }

        let out = sung(RATE, &input);
        let start = turn + RATE.hz() as usize / 10 * CHANNELS;
        let end = start + RATE.hz() as usize / 5 * CHANNELS;

        let error = difference(&out[start..end], &input[start..end]);
        let relative = power_decibels(settled_power(&error) / settled_power(&input[start..end]));

        assert!(relative < -40.0, "{relative} dB");
    }

    #[test]
    fn what_it_hands_on_lines_up_with_what_it_took() {
        let mut stage = prepared(RATE, 512);
        let input = tone(1_000.0, RATE, [0.5, 0.0]);

        let mut heard = Vec::new();
        let mut taken = 0;
        let mut scratch = vec![0.0; stage.max_output_frames(512) * CHANNELS];

        for block in input.chunks(512 * CHANNELS) {
            let counted = stage.process(block, &mut scratch);

            taken += counted.frames_in;
            heard.extend_from_slice(&scratch[..counted.frames_out * CHANNELS]);

            assert_eq!(stage.frames_held(), taken - heard.len() / CHANNELS);
            assert!(stage.frames_held() < stage.max_flush_frames());
        }

        let mut tail = vec![0.0; stage.max_flush_frames() * CHANNELS];

        let flushed = stage.flush(&mut tail);

        heard.extend_from_slice(&tail[..flushed * CHANNELS]);

        assert_eq!(heard.len(), input.len());
        assert_eq!(stage.frames_held(), 0);
        assert!(heard.iter().zip(&input).all(|(a, b)| (a - b).abs() < 1e-12));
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
            let mut stage = prepared(RATE, 20_000);

            let mut out = vec![0.0; stage.max_output_frames(20_000) * CHANNELS];

            let counted = stage.process(&[corrupt; 40_000], &mut out);

            assert!(
                out[..counted.frames_out * CHANNELS]
                    .iter()
                    .all(|sample| sample.is_finite())
            );

            let counted = stage.process(&[0.0; 40_000], &mut out);

            assert!(
                out[..counted.frames_out * CHANNELS]
                    .iter()
                    .all(|sample| *sample == 0.0),
                "{corrupt} rang on"
            );
        }
    }

    #[test]
    fn reset_forgets_what_was_heard() {
        let mut stage = prepared(RATE, 20_000);

        let mut out = vec![0.0; stage.max_output_frames(20_000) * CHANNELS];

        stage.process(&tone(1_000.0, RATE, [1.0, 0.3])[..40_000], &mut out);
        stage.reset();

        assert_eq!(stage.frames_held(), 0);

        let mut quiet = vec![1.0; stage.max_output_frames(20_000) * CHANNELS];

        let counted = stage.process(&[0.0; 40_000], &mut quiet);

        assert!(
            quiet[..counted.frames_out * CHANNELS]
                .iter()
                .all(|sample| *sample == 0.0)
        );
    }

    #[test]
    fn the_crossover_keeps_the_bass_cancels_above_it_and_meets_halfway_at_its_frequency() {
        assert_eq!(share_cancelled_at(0.0), 0.0);
        assert_eq!(share_cancelled_at(100.0), 0.0);
        assert!((share_cancelled_at(CROSSOVER_HZ) - 0.5).abs() < 1e-12);
        assert_eq!(share_cancelled_at(250.0), 1.0);
        assert_eq!(share_cancelled_at(20_000.0), 1.0);
    }

    #[test]
    fn a_source_within_three_decibels_of_the_centre_is_taken_whole_and_one_past_six_is_kept() {
        assert_eq!(share_taken_off_the_centre(0.0), 1.0);
        assert_eq!(share_taken_off_the_centre(TAKEN_WHOLE_WITHIN_DB), 1.0);
        assert!((share_taken_off_the_centre(4.5) - 0.5).abs() < 1e-12);
        assert_eq!(share_taken_off_the_centre(KEPT_FROM_DB), 0.0);
        assert_eq!(share_taken_off_the_centre(20.0), 0.0);
    }
}
