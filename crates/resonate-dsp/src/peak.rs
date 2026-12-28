use std::{collections::VecDeque, num::NonZeroUsize};

use resonate_core::{SampleRate, StreamSpec};
use wide::f32x8;

use crate::{
    ProcessCount, Processor, Result,
    fused::{larger, multiply_add},
    resample::{SincParams, WindowedSinc},
};

const METERED_AT: usize = 8;
const GUARDED_BELOW_FOUR_FOLD_HZ: u32 = 96_000;
const GUARDED_BELOW_TWO_FOLD_HZ: u32 = 176_400;
const INTERPOLATOR: SincParams = SincParams {
    half_taps: 48,
    phases: METERED_AT as u32,
    cutoff: 0.998,
    kaiser_beta: 10.0,
    rejects_db: 99.4,
    clear_taps: 0,
    hop_taps: 0,
    steep_hop_taps: 0,
    window: &[],
};
const REACH: usize = INTERPOLATOR.half_taps as usize;
const TAPS: usize = 2 * REACH;
const HELD_TWICE: usize = 2 * TAPS;
const BOUNDED_FROM_PHASES: usize = 4;
const BOUND_LANES: usize = 8;
const BOUND_BLOCK: usize = 4 * BOUND_LANES;
const CENTRE_STARTS_AT: usize = (TAPS - BOUND_BLOCK) / 2;
const CENTRE_ROUNDS_WITHIN: f64 = 1e-5;
const SUMS_BESIDE: usize = 4;
const BOUND_MARGIN: f64 = 1.0 - 1e-4;
const BOUNDED_FROM_PEAK: f64 = 1e-20;
const LOOKAHEAD_SECONDS: f64 = 0.0015;
const RELEASE_SECONDS: f64 = 0.08;
const CEILING_DECIBELS: f64 = -0.1;
const DECIBELS_PER_DECADE: f64 = 20.0;
const BACK_AT_UNITY_WITHIN: f64 = 1.0 / 4_294_967_296.0;
const ROUNDING_MARGIN: f64 = 1.0 - 1e-9;

#[derive(Clone, Copy)]
struct ReadBound {
    whole: f64,
    past_the_centre: f64,
}

struct Oversampler<const PHASES: usize> {
    weights: [[f64; PHASES]; TAPS],
    centre_weights: [[f32; BOUND_BLOCK]; PHASES],
    gain_at_most: f64,
    reach_at_most: [f32; TAPS],
    magnitudes: Vec<f32>,
    briefs: Vec<f32>,
    held: Vec<f64>,
    newest: usize,
    loud_for: usize,
    channels: usize,
}

impl<const PHASES: usize> Oversampler<PHASES> {
    fn new(channels: usize) -> Self {
        let windowed = WindowedSinc::new(INTERPOLATOR);
        let mut weights = [[0.0; PHASES]; TAPS];

        if let Some(lane) = weights
            .get_mut(REACH - 1)
            .and_then(|lanes| lanes.first_mut())
        {
            *lane = 1.0;
        }

        for phase in 1..PHASES {
            let fraction = phase as f64 / PHASES as f64;
            let row: [f64; TAPS] = std::array::from_fn(|tap| {
                let distance = tap as f64 - (REACH - 1) as f64 - fraction;
                windowed.at(distance.abs())
            });
            let gain: f64 = row.iter().sum();

            for (lanes, weight) in weights.iter_mut().zip(row) {
                if let Some(lane) = lanes.get_mut(phase) {
                    *lane = weight / gain;
                }
            }
        }

        let gain_at_most = (0..PHASES)
            .map(|phase| {
                weights
                    .iter()
                    .filter_map(|lanes| lanes.get(phase))
                    .map(|weight| weight.abs())
                    .sum::<f64>()
            })
            .fold(0.0, f64::max);
        let reach_at_most = std::array::from_fn(|tap| {
            weights.get(tap).map_or(0.0, |lanes| {
                lanes.iter().map(|weight| weight.abs()).fold(0.0, f64::max) as f32
            })
        });
        let centre_weights = std::array::from_fn(|phase| {
            std::array::from_fn(|tap| {
                weights
                    .get(CENTRE_STARTS_AT + tap)
                    .and_then(|lanes| lanes.get(phase))
                    .map_or(0.0, |weight| *weight as f32)
            })
        });

        Self {
            weights,
            centre_weights,
            gain_at_most,
            reach_at_most,
            held: vec![0.0; channels * HELD_TWICE],
            magnitudes: vec![0.0; channels * HELD_TWICE],
            briefs: vec![0.0; channels * HELD_TWICE],
            newest: 0,
            loud_for: 0,
            channels,
        }
    }

    fn quiet_below(&self, ceiling: f64) -> f64 {
        ceiling / self.gain_at_most * ROUNDING_MARGIN
    }

    fn clear(&mut self) {
        self.held.fill(0.0);
        self.magnitudes.fill(0.0);
        self.briefs.fill(0.0);
        self.newest = 0;
        self.loud_for = 0;
    }

    fn loudest_after(&mut self, frame: &[f64]) -> f64 {
        self.hold(frame);

        let loudest = self.read();

        self.advance();
        loudest
    }

    fn loudest_that_could_beat(&mut self, frame: &[f64], beaten: f64) -> f64 {
        let quiet_below = self.quiet_below(beaten);

        if self.hold(frame) > quiet_below {
            self.loud_for = TAPS;
        }

        let loudest = if self.loud_for == 0 {
            0.0
        } else {
            self.loud_for -= 1;
            self.read_what_could_beat(beaten)
        };

        self.advance();
        loudest
    }

    fn read_what_could_beat(&self, beaten: f64) -> f64 {
        if PHASES < BOUNDED_FROM_PHASES || beaten < BOUNDED_FROM_PEAK {
            return self.read();
        }

        let bounded_below = beaten * BOUND_MARGIN;
        let mut loudest = 0.0;
        let mut channel = 0;

        while channel < self.channels {
            let first = self.bound_of_a_read(channel);
            let second = if channel + 1 < self.channels {
                Some(self.bound_of_a_read(channel + 1))
            } else {
                None
            };

            if !first.whole.is_finite() || second.is_some_and(|bound| !bound.whole.is_finite()) {
                return self.read();
            }

            let first_could = self.could_reach(channel, first, bounded_below);
            let second_could =
                second.is_some_and(|bound| self.could_reach(channel + 1, bound, bounded_below));

            match second {
                Some(_) if first_could && second_could => {
                    let (left, right) = self.phases_of_a_pair(channel);

                    for (left, right) in left.into_iter().zip(right) {
                        loudest = larger(loudest, larger(left.abs(), right.abs()));
                    }
                }

                _ => {
                    if first_could {
                        for phase in self.phases_of(channel) {
                            loudest = larger(loudest, phase.abs());
                        }
                    }

                    if second_could {
                        for phase in self.phases_of(channel + 1) {
                            loudest = larger(loudest, phase.abs());
                        }
                    }
                }
            }

            channel += 2;
        }
        loudest
    }

    fn could_reach(&self, channel: usize, bound: ReadBound, below: f64) -> bool {
        bound.whole >= below
            && self.loudest_of_the_centre(channel)
                + bound.past_the_centre
                + bound.whole * CENTRE_ROUNDS_WITHIN
                >= below
    }

    fn loudest_of_the_centre(&self, channel: usize) -> f64 {
        let from = channel * HELD_TWICE + self.newest + 1 + CENTRE_STARTS_AT;
        let window = self
            .briefs
            .get(from..from + BOUND_BLOCK)
            .unwrap_or_default();
        let (samples, _) = window.as_chunks::<BOUND_LANES>();
        let mut loudest = 0.0_f32;

        for weights in &self.centre_weights {
            let (weights, _) = weights.as_chunks::<BOUND_LANES>();
            let mut sum = f32x8::ZERO;

            for (weights, samples) in weights.iter().zip(samples) {
                sum = f32x8::from_array(*weights).mul_add(f32x8::from_array(*samples), sum);
            }

            loudest = loudest.max(sum.reduce_add().abs());
        }
        f64::from(loudest)
    }

    fn bound_of_a_read(&self, channel: usize) -> ReadBound {
        let from = channel * HELD_TWICE + self.newest + 1;
        let window = self.magnitudes.get(from..from + TAPS).unwrap_or_default();
        let mut sums = [f32x8::ZERO; TAPS / BOUND_BLOCK];
        let (blocks, _) = window.as_chunks::<BOUND_BLOCK>();
        let (reaches, _) = self.reach_at_most.as_chunks::<BOUND_BLOCK>();

        for ((sum, block), reach) in sums.iter_mut().zip(blocks).zip(reaches) {
            let (block, _) = block.as_chunks::<BOUND_LANES>();
            let (reach, _) = reach.as_chunks::<BOUND_LANES>();

            for (block, reach) in block.iter().zip(reach) {
                *sum = f32x8::from_array(*reach).mul_add(f32x8::from_array(*block), *sum);
            }
        }

        let [before, centre, after] = sums;

        let past_the_centre = f64::from((before + after).reduce_add());
        ReadBound {
            whole: past_the_centre + f64::from(centre.reduce_add()),
            past_the_centre,
        }
    }

    fn hold(&mut self, frame: &[f64]) -> f64 {
        let slot = self.newest;
        let mut loudest: f64 = 0.0;

        for (channel, sample) in frame.iter().enumerate().take(self.channels) {
            let plane = channel * HELD_TWICE;

            for copy in [slot, slot + TAPS] {
                if let Some(held) = self.held.get_mut(plane + copy) {
                    *held = *sample;
                }

                if let Some(held) = self.magnitudes.get_mut(plane + copy) {
                    *held = sample.abs() as f32;
                }

                if let Some(held) = self.briefs.get_mut(plane + copy) {
                    *held = *sample as f32;
                }
            }

            loudest = loudest.max(sample.abs());
        }
        loudest
    }

    fn read(&self) -> f64 {
        if PHASES == 1 {
            return self.centre();
        }

        let mut loudest = [0.0; PHASES];
        let mut channel = 0;

        while channel + 2 <= self.channels {
            let (left, right) = self.phases_of_a_pair(channel);

            for ((loudest, left), right) in loudest.iter_mut().zip(left).zip(right) {
                *loudest = larger(*loudest, larger(left.abs(), right.abs()));
            }

            channel += 2;
        }

        if channel < self.channels {
            for (loudest, phase) in loudest.iter_mut().zip(self.phases_of(channel)) {
                *loudest = larger(*loudest, phase.abs());
            }
        }
        loudest.into_iter().fold(0.0, larger)
    }

    fn centre(&self) -> f64 {
        (0..self.channels)
            .filter_map(|channel| self.window_of(channel).get(REACH - 1))
            .fold(0.0, |loudest, sample| larger(loudest, sample.abs()))
    }

    fn window_of(&self, channel: usize) -> &[f64] {
        let from = channel * HELD_TWICE + self.newest + 1;
        self.held.get(from..from + TAPS).unwrap_or_default()
    }

    fn phases_of(&self, channel: usize) -> [f64; PHASES] {
        let mut sums = [[0.0; PHASES]; SUMS_BESIDE];
        let (weights, _) = self.weights.as_chunks::<SUMS_BESIDE>();
        let (samples, _) = self.window_of(channel).as_chunks::<SUMS_BESIDE>();

        for (weights, samples) in weights.iter().zip(samples) {
            for ((sums, lanes), sample) in sums.iter_mut().zip(weights).zip(samples) {
                for (sum, weight) in sums.iter_mut().zip(lanes) {
                    *sum = multiply_add(*weight, *sample, *sum);
                }
            }
        }
        joined(sums)
    }

    fn phases_of_a_pair(&self, first: usize) -> ([f64; PHASES], [f64; PHASES]) {
        (self.phases_of(first), self.phases_of(first + 1))
    }

    fn advance(&mut self) {
        self.newest = if self.newest + 1 == TAPS {
            0
        } else {
            self.newest + 1
        };
    }
}

fn joined<const PHASES: usize>(sums: [[f64; PHASES]; SUMS_BESIDE]) -> [f64; PHASES] {
    let [first, second, third, fourth] = sums;

    std::array::from_fn(|phase| (first[phase] + second[phase]) + (third[phase] + fourth[phase]))
}

enum Sampling {
    Octuple(Box<Oversampler<METERED_AT>>),
    Quadruple(Box<Oversampler<4>>),
    Double(Box<Oversampler<2>>),
    Single(Box<Oversampler<1>>),
}

impl Sampling {
    fn finest(channels: usize) -> Self {
        Self::Octuple(Box::new(Oversampler::new(channels)))
    }

    fn at(rate: SampleRate, channels: usize) -> Self {
        let hz = rate.hz();
        if hz < GUARDED_BELOW_FOUR_FOLD_HZ {
            Self::Quadruple(Box::new(Oversampler::new(channels)))
        } else if hz < GUARDED_BELOW_TWO_FOLD_HZ {
            Self::Double(Box::new(Oversampler::new(channels)))
        } else {
            Self::Single(Box::new(Oversampler::new(channels)))
        }
    }

    fn clear(&mut self) {
        match self {
            Self::Octuple(sampler) => sampler.clear(),
            Self::Quadruple(sampler) => sampler.clear(),
            Self::Double(sampler) => sampler.clear(),
            Self::Single(sampler) => sampler.clear(),
        }
    }

    fn loudest_after(&mut self, frame: &[f64]) -> f64 {
        match self {
            Self::Octuple(sampler) => sampler.loudest_after(frame),
            Self::Quadruple(sampler) => sampler.loudest_after(frame),
            Self::Double(sampler) => sampler.loudest_after(frame),
            Self::Single(sampler) => sampler.loudest_after(frame),
        }
    }

    fn loudest_that_could_beat(&mut self, frame: &[f64], beaten: f64) -> f64 {
        match self {
            Self::Octuple(sampler) => sampler.loudest_that_could_beat(frame, beaten),
            Self::Quadruple(sampler) => sampler.loudest_that_could_beat(frame, beaten),
            Self::Double(sampler) => sampler.loudest_that_could_beat(frame, beaten),
            Self::Single(sampler) => sampler.loudest_that_could_beat(frame, beaten),
        }
    }
}

pub struct TruePeakMeter {
    oversampler: Sampling,
    loudest: f64,
    frame: Vec<f64>,
}

impl TruePeakMeter {
    pub fn new(channels: NonZeroUsize) -> Self {
        Self::oversampling(Sampling::finest(channels.get()), channels)
    }

    pub fn at(rate: SampleRate, channels: NonZeroUsize) -> Self {
        Self::oversampling(Sampling::at(rate, channels.get()), channels)
    }

    fn oversampling(oversampler: Sampling, channels: NonZeroUsize) -> Self {
        Self {
            oversampler,
            loudest: 0.0,
            frame: vec![0.0; channels.get()],
        }
    }

    pub fn note(&mut self, interleaved: &[f32]) {
        let channels = self.frame.len();

        for frame in interleaved.chunks_exact(channels) {
            for (slot, sample) in self.frame.iter_mut().zip(frame) {
                *slot = f64::from(*sample);
            }

            let loudest = self
                .oversampler
                .loudest_that_could_beat(&self.frame, self.loudest);

            self.loudest = self.loudest.max(loudest);
        }
    }

    pub fn take(&mut self, interleaved: &[f32]) -> f64 {
        self.loudest = self.loudest_sample_a_read_is_centred_on(interleaved);
        self.note(interleaved);
        self.loudest
    }

    fn loudest_sample_a_read_is_centred_on(&self, interleaved: &[f32]) -> f64 {
        let channels = self.frame.len();
        let frames = interleaved.len() / channels;

        if frames < 2 * REACH {
            return 0.0;
        }

        let whole = &interleaved[..frames * channels];
        let centred = &whole[(REACH - 1) * channels..(frames - REACH) * channels];
        let mut loudest = 0.0_f32;

        for sample in centred {
            loudest = loudest.max(sample.abs());
        }

        let mut finite = true;

        for sample in whole {
            finite &= sample.is_finite();
        }
        if finite { f64::from(loudest) } else { 0.0 }
    }

    pub fn finish(mut self) -> f64 {
        let silence = vec![0.0; self.frame.len()];

        for _ in 0..TAPS {
            let loudest = self.oversampler.loudest_after(&silence);

            self.loudest = self.loudest.max(loudest);
        }
        self.loudest
    }
}

pub struct TruePeak {
    ceiling: f64,
    channels: usize,
    oversampler: Option<Sampling>,
    held_for: usize,
    delay: usize,
    release: f64,
    delayed: Vec<f64>,
    write_at: usize,
    taken: u64,
    lows: VecDeque<Low>,
    smallest: Vec<f64>,
    smallest_under: usize,
    smallest_sum: f64,
    per_window: f64,
    ring_at: usize,
    applied: f64,
    silence: Vec<f64>,
}

#[derive(Clone, Copy)]
struct Low {
    at: u64,
    wanted: f64,
}

impl TruePeak {
    pub fn new() -> Self {
        let ceiling = 10_f64.powf(CEILING_DECIBELS / DECIBELS_PER_DECADE);
        Self {
            ceiling,
            channels: 1,
            oversampler: None,
            held_for: 1,
            delay: 0,
            release: 1.0,
            delayed: Vec::new(),
            write_at: 0,
            taken: 0,
            lows: VecDeque::new(),
            smallest: Vec::new(),
            smallest_under: 0,
            smallest_sum: 0.0,
            per_window: 1.0,
            ring_at: 0,
            applied: 1.0,
            silence: Vec::new(),
        }
    }

    fn step(&mut self, frame: &[f64], output: &mut [f64]) -> bool {
        let Some(oversampler) = self.oversampler.as_mut() else {
            return false;
        };
        let loudest = oversampler.loudest_that_could_beat(frame, self.ceiling);
        let wanted = if loudest > self.ceiling {
            self.ceiling / loudest
        } else {
            1.0
        };

        if wanted == 1.0 && self.is_at_rest() {
            self.rest_on();
        } else {
            self.ride(wanted);
        }

        let channels = self.channels;
        let into = self.write_at;
        let out = if into == self.delay { 0 } else { into + 1 };

        if let Some(slot) = self.delayed.get_mut(into * channels..(into + 1) * channels) {
            for (held, sample) in slot.iter_mut().zip(frame) {
                *held = *sample;
            }
        }

        self.write_at = out;
        self.taken += 1;

        if self.taken <= self.delay as u64 {
            return false;
        }

        let ready = self
            .delayed
            .get(out * channels..(out + 1) * channels)
            .unwrap_or_default();

        for (slot, sample) in output.iter_mut().zip(ready) {
            *slot = sample * self.applied;
        }
        true
    }

    fn is_at_rest(&self) -> bool {
        self.applied == 1.0
            && self.smallest_under == 0
            && self.lows.front().is_none_or(|low| low.wanted == 1.0)
    }

    fn rest_on(&mut self) {
        let low = Low {
            at: self.taken,
            wanted: 1.0,
        };

        match self.lows.back_mut() {
            Some(held) => *held = low,
            None => self.lows.push_back(low),
        }

        self.ring_at = if self.ring_at + 1 == self.smallest.len() {
            self.smallest_sum = self.smallest.len() as f64;
            0
        } else {
            self.ring_at + 1
        };
    }

    fn ride(&mut self, wanted: f64) {
        let quietest = self.quietest_with(wanted);
        let smoothed = self.smoothed_with(quietest);
        let recovered = self.applied + (1.0 - self.applied) * self.release;
        let recovered = if 1.0 - recovered < BACK_AT_UNITY_WITHIN {
            1.0
        } else {
            recovered
        };

        self.applied = smoothed.min(recovered);
    }

    fn quietest_with(&mut self, wanted: f64) -> f64 {
        let at = self.taken;

        while self.lows.back().is_some_and(|low| low.wanted >= wanted) {
            self.lows.pop_back();
        }

        self.lows.push_back(Low { at, wanted });

        let window = self.held_for as u64;

        while self.lows.front().is_some_and(|low| low.at + window <= at) {
            self.lows.pop_front();
        }
        self.lows.front().map_or(1.0, |low| low.wanted)
    }

    fn smoothed_with(&mut self, quietest: f64) -> f64 {
        let at = self.ring_at;

        if let Some(slot) = self.smallest.get_mut(at) {
            if *slot < 1.0 {
                self.smallest_under -= 1;
            }

            if quietest < 1.0 {
                self.smallest_under += 1;
            }

            self.smallest_sum += quietest - *slot;
            *slot = quietest;
        }

        self.ring_at = if at + 1 == self.smallest.len() {
            self.smallest_sum = self.smallest.iter().sum();
            0
        } else {
            at + 1
        };
        if self.smallest_under == 0 {
            1.0
        } else {
            self.smallest_sum * self.per_window
        }
    }
}

fn frames_held_beside_a_read(lookahead: usize) -> usize {
    (lookahead / 2).min(REACH)
}

impl Default for TruePeak {
    fn default() -> Self {
        Self::new()
    }
}

impl Processor for TruePeak {
    fn prepare(&mut self, spec: StreamSpec, max_frames_in: usize) -> Result<usize> {
        let channels = usize::from(spec.channel_count().get());
        let rate = f64::from(spec.rate.hz());

        self.channels = channels;

        let oversampler = Sampling::at(spec.rate, channels);

        self.oversampler = Some(oversampler);

        let lookahead = (LOOKAHEAD_SECONDS * rate).ceil() as usize;
        let beside = frames_held_beside_a_read(lookahead);

        let averaged_over = lookahead + 1 - beside;

        self.held_for = averaged_over + 2 * beside;
        self.delay = lookahead + REACH;
        self.release = 1.0 - (-1.0 / (RELEASE_SECONDS * rate)).exp();
        self.delayed = vec![0.0; (self.delay + 1) * channels];
        self.lows = VecDeque::with_capacity(self.held_for + 1);
        self.smallest = vec![1.0; averaged_over];
        self.per_window = 1.0 / averaged_over as f64;
        self.silence = vec![0.0; channels];
        self.reset();
        Ok(max_frames_in)
    }

    fn max_flush_frames(&self) -> usize {
        self.delay
    }

    fn reset(&mut self) {
        if let Some(oversampler) = self.oversampler.as_mut() {
            oversampler.clear();
        }

        self.delayed.fill(0.0);
        self.lows.clear();
        self.smallest.fill(1.0);
        self.smallest_under = 0;
        self.smallest_sum = self.smallest.len() as f64;
        self.write_at = 0;
        self.taken = 0;
        self.ring_at = 0;
        self.applied = 1.0;
    }

    fn latency_frames(&self) -> f64 {
        self.delay as f64
    }

    fn frames_held(&self) -> usize {
        self.taken.min(self.delay as u64) as usize
    }

    fn frames_short_of_its_latency(&self) -> usize {
        self.delay.saturating_sub(self.frames_held())
    }

    fn is_transparent(&self) -> bool {
        false
    }

    fn process(&mut self, input: &[f64], output: &mut [f64]) -> ProcessCount {
        let channels = self.channels;
        let frames = input.len() / channels;
        let room = output.len() / channels;
        let mut produced = 0;
        let mut taken = 0;

        for frame in input.chunks_exact(channels) {
            let held_back = self.taken < self.delay as u64;

            if !held_back && produced >= room {
                break;
            }

            let slot = output
                .get_mut(produced * channels..(produced + 1) * channels)
                .unwrap_or_default();

            if self.step(frame, slot) {
                produced += 1;
            }

            taken += 1;
        }
        ProcessCount {
            frames_in: taken.min(frames),
            frames_out: produced,
        }
    }

    fn flush(&mut self, output: &mut [f64]) -> usize {
        let channels = self.channels;
        let owed = self.taken.min(self.delay as u64) as usize;
        let silence = std::mem::take(&mut self.silence);
        let mut produced = 0;

        for _ in 0..self.delay {
            if produced == owed {
                break;
            }

            let Some(slot) = output.get_mut(produced * channels..(produced + 1) * channels) else {
                break;
            };

            if self.step(&silence, slot) {
                produced += 1;
            }
        }

        self.silence = silence;

        if produced == owed {
            self.reset();
        }
        produced
    }
}

#[cfg(test)]
mod tests {
    use std::f64::consts::{FRAC_PI_4, PI, SQRT_2, TAU};

    use resonate_core::{ChannelLayout, SampleFormat, SampleRate};

    use super::*;

    const BLOCK: usize = 512;
    const READS_WITHIN_DB: f64 = 0.05;
    const NEAR_NYQUIST_READS_WITHIN_DB: f64 = 0.1;
    const FADE_FRAMES: usize = 1_200;

    fn decibels(ratio: f64) -> f64 {
        20.0 * ratio.log10()
    }

    fn sine(hz: f64, amplitude: f64, phase: f64, frames: usize) -> Vec<f64> {
        let step = TAU * hz / 48_000.0;
        (0..frames)
            .flat_map(|n| {
                let sample = amplitude * (step * n as f64 + phase).sin();
                [sample, sample]
            })
            .collect()
    }

    fn sine_at(rate: SampleRate, hz: f64, amplitude: f64, phase: f64, frames: usize) -> Vec<f64> {
        let step = TAU * hz / f64::from(rate.hz());
        (0..frames)
            .flat_map(|n| {
                let sample = amplitude * (step * n as f64 + phase).sin();
                [sample, sample]
            })
            .collect()
    }

    fn faded(mut samples: Vec<f64>) -> Vec<f64> {
        let frames = samples.len() / 2;

        for (frame, pair) in samples.as_chunks_mut::<2>().0.iter_mut().enumerate() {
            let from_an_end = frame.min(frames - 1 - frame);

            if from_an_end < FADE_FRAMES {
                let rising = 0.5 - 0.5 * (PI * from_an_end as f64 / FADE_FRAMES as f64).cos();

                for sample in pair {
                    *sample *= rising;
                }
            }
        }
        samples
    }

    fn metered(samples: &[f64]) -> f64 {
        let mut meter = TruePeakMeter::new(NonZeroUsize::new(2).expect("two channels"));
        let narrow: Vec<f32> = samples.iter().map(|sample| *sample as f32).collect();

        meter.note(&narrow);
        meter.finish()
    }

    fn guarded(input: &[f64]) -> (Vec<f64>, TruePeak) {
        guarded_at(SampleRate::HZ_48000, input)
    }

    fn guarded_at(rate: SampleRate, input: &[f64]) -> (Vec<f64>, TruePeak) {
        let mut stage = TruePeak::new();

        stage
            .prepare(
                StreamSpec::new(rate, ChannelLayout::Stereo, SampleFormat::F32),
                BLOCK,
            )
            .expect("the guard prepares");

        let mut output = Vec::new();
        let mut scratch = vec![0.0; BLOCK * 2];

        for block in input.chunks(BLOCK * 2) {
            let count = stage.process(block, &mut scratch);

            assert_eq!(count.frames_in, block.len() / 2);

            output.extend_from_slice(&scratch[..count.frames_out * 2]);
        }

        let mut tail = vec![0.0; stage.max_flush_frames() * 2];

        let drained = stage.flush(&mut tail);

        output.extend_from_slice(&tail[..drained * 2]);
        (output, stage)
    }

    #[test]
    fn the_meter_skipping_what_cannot_pass_reads_what_one_reading_every_sample_does() {
        let mut state = 0x9e37_79b9_u32;
        let mut music = Vec::new();

        for frame in 0..48_000 {
            state ^= state << 13;
            state ^= state >> 17;
            state ^= state << 5;

            let hiss = f64::from(state) / f64::from(u32::MAX) - 0.5;
            let swell = 0.1 + 0.8 * (frame as f64 / 48_000.0);
            let tone = (TAU * 3_000.0 * frame as f64 / 48_000.0).sin();

            let left = swell * (0.8 * tone + 0.2 * hiss);

            music.extend([left, -left * 0.9]);
        }

        let narrow: Vec<f32> = music.iter().map(|sample| *sample as f32).collect();

        let mut everywhere = Oversampler::<METERED_AT>::new(2);
        let mut every_read = 0.0_f64;

        for frame in narrow.as_chunks::<2>().0 {
            let widened = [f64::from(frame[0]), f64::from(frame[1])];

            every_read = every_read.max(everywhere.loudest_after(&widened));
        }

        for _ in 0..TAPS {
            every_read = every_read.max(everywhere.loudest_after(&[0.0, 0.0]));
        }

        assert_eq!(metered(&music), every_read);
    }

    fn heavy_tailed(frames: usize, channels: usize) -> Vec<f32> {
        let mut state = 0x2545_f491_u32;

        let mut draw = move || {
            state ^= state << 13;
            state ^= state >> 17;
            state ^= state << 5;
            f64::from(state) / f64::from(u32::MAX)
        };
        let mut samples = Vec::with_capacity(frames * channels);

        for frame in 0..frames {
            let swell = 0.02 + 0.2 * (1.0 + (frame as f64 / 3_000.0).sin());

            for _ in 0..channels {
                let sign = if draw() < 0.5 { -1.0 } else { 1.0 };
                let magnitude = -draw().max(1e-9).ln() * swell;

                samples.push((sign * magnitude).clamp(-1.0, 1.0) as f32);
            }
        }
        samples
    }

    fn peaks_by_reading_every_sample(
        sampling: Sampling,
        channels: usize,
        samples: &[f32],
        chunk_frames: usize,
    ) -> Vec<f64> {
        let mut sampling = sampling;
        samples
            .chunks(chunk_frames * channels)
            .map(|chunk| {
                chunk
                    .chunks_exact(channels)
                    .map(|frame| {
                        let widened: Vec<f64> = frame.iter().map(|s| f64::from(*s)).collect();
                        sampling.loudest_after(&widened)
                    })
                    .fold(0.0, f64::max)
            })
            .collect()
    }

    #[test]
    fn a_tile_taken_alone_peaks_where_reading_every_sample_of_it_does() {
        for (channels, rate) in [
            (1, Some(SampleRate::HZ_44100)),
            (2, Some(SampleRate::HZ_44100)),
            (2, Some(SampleRate::HZ_48000)),
            (3, Some(SampleRate::HZ_44100)),
            (2, Some(SampleRate::HZ_96000)),
            (2, None),
        ] {
            let samples = heavy_tailed(40_000, channels);
            let width = NonZeroUsize::new(channels).expect("a channel");

            for chunk_frames in [2_205, 1_000, 97, 50] {
                let mut meter = match rate {
                    Some(rate) => TruePeakMeter::at(rate, width),
                    None => TruePeakMeter::new(width),
                };

                let taken: Vec<f64> = samples
                    .chunks(chunk_frames * channels)
                    .map(|chunk| meter.take(chunk))
                    .collect();
                let sampling = match rate {
                    Some(rate) => Sampling::at(rate, channels),
                    None => Sampling::finest(channels),
                };

                assert_eq!(
                    taken,
                    peaks_by_reading_every_sample(sampling, channels, &samples, chunk_frames),
                    "{channels} channels at {rate:?} in chunks of {chunk_frames}"
                );
            }
        }
    }

    #[test]
    fn a_meter_given_a_rate_oversamples_as_the_guard_does() {
        const FOLDED_READS_WITHIN_DB: f64 = 0.2;

        let straddled = faded(sine(12_000.0, 1.0, FRAC_PI_4, 4_800));
        let narrow: Vec<f32> = straddled.iter().map(|sample| *sample as f32).collect();
        let sampled = decibels(
            narrow
                .iter()
                .fold(0.0_f64, |loudest, s| loudest.max(f64::from(*s).abs())),
        );
        let finest = decibels(metered(&straddled));

        for rate in [
            SampleRate::HZ_44100,
            SampleRate::HZ_48000,
            SampleRate::HZ_96000,
        ] {
            let mut meter = TruePeakMeter::at(rate, NonZeroUsize::new(2).expect("two channels"));

            meter.note(&narrow);

            let read = decibels(meter.finish());

            assert!(
                (read - finest).abs() < FOLDED_READS_WITHIN_DB,
                "{read:.3} dBTP at {} Hz against {finest:.3}",
                rate.hz()
            );
        }

        let mut single = TruePeakMeter::at(
            SampleRate::HZ_192000,
            NonZeroUsize::new(2).expect("two channels"),
        );

        single.note(&narrow);

        assert_eq!(decibels(single.finish()), sampled);
    }

    #[test]
    fn the_meter_reads_the_peak_between_the_samples() {
        let straddled = faded(sine(12_000.0, 1.0, FRAC_PI_4, 4_800));
        let sampled = straddled
            .iter()
            .fold(0.0_f64, |loudest, s| loudest.max(s.abs()));

        assert!(
            decibels(sampled) < -2.9,
            "the samples already reached {sampled}"
        );

        let read = decibels(metered(&straddled));

        assert!(
            read.abs() < READS_WITHIN_DB,
            "the meter read {read:.3} dBTP"
        );
    }

    #[test]
    fn a_meter_taken_a_block_at_a_time_reads_each_block_alone_and_carries_its_history() {
        let straddled: Vec<f32> = faded(sine(12_000.0, 1.0, FRAC_PI_4, 4_800))
            .iter()
            .map(|sample| *sample as f32)
            .collect();
        let silence = vec![0.0_f32; 2 * BLOCK];
        let mut meter = TruePeakMeter::new(NonZeroUsize::new(2).expect("two channels"));

        let halves: Vec<f64> = straddled
            .chunks(straddled.len() / 2)
            .map(|half| meter.take(half))
            .collect();
        let tail = meter.take(&silence);
        let after = meter.take(&silence);

        assert!(
            halves.iter().all(|read| decibels(*read) > -1.0),
            "{halves:?}"
        );
        assert!(decibels(tail) < -40.0, "the faded tail read {tail}");
        assert_eq!(after, 0.0);
    }

    #[test]
    fn a_tone_at_nine_tenths_of_nyquist_is_read_at_its_peak() {
        let high = faded(sine(21_600.0, 1.0, 0.0, 48_000));
        let read = decibels(metered(&high));

        assert!(
            read.abs() < NEAR_NYQUIST_READS_WITHIN_DB,
            "the meter read {read:.3} dBTP"
        );
    }

    #[test]
    fn every_phase_passes_a_tone_at_nineteen_twentieths_of_nyquist_within_a_tenth_of_a_decibel() {
        const FRACTION_OF_NYQUIST: f64 = 0.95;

        let omega = PI * FRACTION_OF_NYQUIST;
        let weights = Oversampler::<METERED_AT>::new(1).weights;

        for phase in 1..METERED_AT {
            let (real, imaginary) =
                weights
                    .iter()
                    .enumerate()
                    .fold((0.0, 0.0), |(real, imaginary), (tap, lanes)| {
                        let weight = lanes[phase];
                        let turned = omega * tap as f64;
                        (
                            real + weight * turned.cos(),
                            imaginary - weight * turned.sin(),
                        )
                    });

            let passed = decibels(real.hypot(imaginary));

            assert!(
                passed.abs() < NEAR_NYQUIST_READS_WITHIN_DB,
                "phase {phase} passed the tone at {passed:.3} dB"
            );
        }
    }

    #[test]
    fn the_detector_skips_only_frames_no_phase_could_carry_over_the_ceiling() {
        let ceiling = 10_f64.powf(CEILING_DECIBELS / DECIBELS_PER_DECADE);
        let mut exact = Oversampler::<METERED_AT>::new(2);
        let mut skipping = Oversampler::<METERED_AT>::new(2);

        let quiet_below = skipping.quiet_below(ceiling);
        let quiet = sine(18_000.0, quiet_below, 0.4, 3_000);
        let moderate = sine(1_000.0, 0.35, 0.3, 3_000);
        let loud = sine(18_000.0, 1.3, 0.4, 3_000);
        let mut skipped = 0;

        let frames = [&quiet, &moderate, &loud, &quiet]
            .into_iter()
            .flat_map(|run| run.as_chunks::<2>().0);

        for frame in frames {
            let read = exact.loudest_after(frame);
            let guarded = skipping.loudest_that_could_beat(frame, ceiling);
            if guarded == 0.0 {
                skipped += 1;

                assert!(read <= ceiling, "a skipped frame read {read}");
            } else if read > ceiling {
                assert_eq!(guarded, read);
            } else {
                assert!(
                    guarded <= ceiling,
                    "a quiet frame read {guarded} against {read}"
                );
            }
        }

        assert!(skipped > 7_500, "only {skipped} frames were skipped");
    }

    #[test]
    fn a_stream_that_never_nears_full_scale_passes_through_exactly_and_whole() {
        let quiet = sine(997.0, 0.5, 0.3, 9_000);
        let (output, stage) = guarded(&quiet);

        assert_eq!(
            output.len(),
            quiet.len(),
            "the guard changed the stream's length"
        );
        assert_eq!(output, quiet, "a stream under the ceiling was touched");
        assert!(stage.latency_frames() > 0.0);
    }

    #[test]
    fn a_stream_shorter_than_the_lookahead_is_flushed_whole() {
        for frames in [1, 40, 50, 95, 96, 97] {
            let short = sine(997.0, 0.5, 0.3, frames);
            let (output, _) = guarded(&short);

            assert_eq!(output, short, "{frames} frames came back otherwise");
        }
    }

    #[test]
    fn an_over_between_the_samples_is_ridden_down_under_the_ceiling() {
        let hot = sine(12_000.0, 1.25, FRAC_PI_4, 48_000);
        let before = decibels(metered(&hot));

        assert!(before > 1.8, "the test tone read only {before:.2} dBTP");

        let (output, _) = guarded(&hot);
        let after = decibels(metered(&output));

        assert!(
            after <= CEILING_DECIBELS + READS_WITHIN_DB,
            "the guard let {after:.3} dBTP through"
        );
    }

    #[test]
    fn a_single_fold_read_is_the_loudest_sample_at_the_centre_of_the_window() {
        let signal = sine(997.0, 0.9, 0.3, 600);
        let mut interpolating = Oversampler::<1>::new(2);
        let mut sample_peak = std::collections::VecDeque::from(vec![[0.0_f64; 2]; REACH]);

        for frame in signal.as_chunks::<2>().0 {
            sample_peak.push_back(*frame);

            let delayed = sample_peak.pop_front().expect("a delayed frame");
            let expected = delayed[0].abs().max(delayed[1].abs());

            assert_eq!(interpolating.loudest_after(frame), expected);
        }
    }

    #[test]
    fn the_guard_oversamples_less_as_the_rate_rises() {
        let folds = |rate: SampleRate| match Sampling::at(rate, 2) {
            Sampling::Octuple(_) => 8,
            Sampling::Quadruple(_) => 4,
            Sampling::Double(_) => 2,
            Sampling::Single(_) => 1,
        };

        assert_eq!(folds(SampleRate::HZ_44100), 4);
        assert_eq!(folds(SampleRate::HZ_48000), 4);
        assert_eq!(folds(SampleRate::HZ_96000), 2);
        assert_eq!(folds(SampleRate::HZ_192000), 1);
    }

    #[test]
    fn an_over_between_the_samples_is_ridden_down_at_every_rate_the_guard_oversamples_for() {
        const FOLDED_READS_WITHIN_DB: f64 = 0.2;

        for rate in [
            SampleRate::HZ_44100,
            SampleRate::HZ_48000,
            SampleRate::HZ_96000,
            SampleRate::HZ_192000,
        ] {
            let hot = sine_at(rate, 12_000.0, 1.25, FRAC_PI_4, rate.hz() as usize);

            let (output, _) = guarded_at(rate, &hot);
            let after = decibels(metered(&output));

            assert!(
                after <= CEILING_DECIBELS + FOLDED_READS_WITHIN_DB,
                "the guard let {after:.3} dBTP through at {} Hz",
                rate.hz()
            );
        }
    }

    fn quarter_rate_between_its_samples(rate: SampleRate) -> Vec<f64> {
        sine_at(
            rate,
            f64::from(rate.hz()) / 4.0,
            SQRT_2,
            FRAC_PI_4,
            rate.hz() as usize,
        )
    }

    #[test]
    fn a_quarter_rate_over_with_its_samples_at_full_scale_leaves_at_the_ceiling() {
        const TURNING_GAIN_WITHIN_DB: f64 = 1e-4;

        for rate in [
            SampleRate::HZ_44100,
            SampleRate::HZ_48000,
            SampleRate::HZ_96000,
        ] {
            let over = quarter_rate_between_its_samples(rate);
            let sampled = over
                .iter()
                .fold(0.0_f64, |loudest, sample| loudest.max(sample.abs()));

            assert!(
                decibels(sampled).abs() < 1e-9,
                "the samples reached {sampled}"
            );
            assert!(decibels(metered(&over)) > 3.0);

            let (output, _) = guarded_at(rate, &over);
            let after = decibels(metered(&output));

            assert!(
                after <= CEILING_DECIBELS + TURNING_GAIN_WITHIN_DB,
                "the guard let {after:.5} dBTP through at {} Hz",
                rate.hz()
            );
        }
    }

    #[test]
    fn a_loud_busy_stream_is_held_under_the_ceiling_on_the_guards_own_grid() {
        const TURNING_GAIN_WITHIN_DB: f64 = 1e-3;

        for rate in [
            SampleRate::HZ_44100,
            SampleRate::HZ_48000,
            SampleRate::HZ_96000,
        ] {
            let mut state = 0x2545_f491_u32;
            let mut busy = Vec::new();

            for frame in 0..rate.hz() as usize / 2 {
                state ^= state << 13;
                state ^= state >> 17;
                state ^= state << 5;

                let drawn = f64::from(state) / f64::from(u32::MAX) * 2.0 - 1.0;
                let swell = 0.5 + 0.9 * (frame as f64 / 2_000.0).sin().abs();

                busy.extend([drawn * swell, -drawn * swell * 0.8]);
            }

            let (output, _) = guarded_at(rate, &busy);
            let narrow: Vec<f32> = output.iter().map(|sample| *sample as f32).collect();
            let mut meter = TruePeakMeter::at(rate, NonZeroUsize::new(2).expect("two channels"));

            meter.note(&narrow);

            let after = decibels(meter.finish());

            assert!(
                after <= CEILING_DECIBELS + TURNING_GAIN_WITHIN_DB,
                "the guard let {after:.5} dBTP through at {} Hz",
                rate.hz()
            );
        }
    }

    #[test]
    fn a_lone_transient_is_attenuated_ahead_of_itself_and_released_after() {
        let mut signal = sine(440.0, 0.3, 0.0, 4 * 48_000);

        for frame in 12_000..12_004 {
            signal[frame * 2] = 1.4;
            signal[frame * 2 + 1] = 1.4;
        }

        let (output, _) = guarded(&signal);
        let loudest = output
            .iter()
            .fold(0.0_f64, |loudest, s| loudest.max(s.abs()));

        assert!(
            decibels(loudest) <= CEILING_DECIBELS + 1e-9,
            "a sample reached {loudest}"
        );

        let settled = &output[output.len() - 2_000..];
        let original = &signal[signal.len() - 2_000..];

        assert_eq!(
            settled, original,
            "the guard never let go after the transient"
        );
    }

    #[test]
    fn a_guard_that_rested_a_while_rides_the_next_over_as_a_new_one_does() {
        let mut over = sine(440.0, 0.3, 0.0, 24_000);

        for frame in 12_000..12_004 {
            over[frame * 2] = 1.4;
            over[frame * 2 + 1] = 1.4;
        }

        let rested = sine(440.0, 0.3, 0.0, 48_000);
        let after_a_rest: Vec<f64> = rested.iter().chain(&over).copied().collect();

        let (fresh, _) = guarded(&over);
        let (later, _) = guarded(&after_a_rest);

        for (later, fresh) in later[rested.len()..].iter().zip(&fresh) {
            assert!((later - fresh).abs() < 1e-12, "{later} beside {fresh}");
        }
    }
}
