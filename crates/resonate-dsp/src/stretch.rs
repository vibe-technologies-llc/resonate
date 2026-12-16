use std::{f64::consts::TAU, sync::Arc};

use realfft::{ComplexToReal, RealFftPlanner, RealToComplex, num_complex::Complex};
use resonate_core::{SampleRate, StreamSpec};

use crate::{Error, ProcessCount, Processor, Result};

const WINDOW_SECONDS: f64 = 2_048.0 / 48_000.0;
const HOPS_A_WINDOW: usize = 4;
const SQUARED_HANN_SUMS_TO: f64 = 1.5;
const PEAK_REACH_BINS: usize = 2;
const PEAKS_ABOVE_THE_LOUDEST_BY: f64 = 1e-5;
const A_RISE_IS_PAST: f64 = std::f64::consts::SQRT_2;
const A_TRANSIENT_RAISES_A_SHARE_OF_THE_BINS: f64 = 0.35;
const A_TRANSIENT_RAISES_THE_WHOLE_BY: f64 = 1.4;
const STRETCHED_AT_LEAST: f64 = 0.25;
const STRETCHED_AT_MOST: f64 = 4.0;

pub struct Stretch {
    output_rate: SampleRate,
    channels: usize,
    speed: f64,
    size: usize,
    hop: usize,
    bins: usize,
    window: Vec<f64>,
    fft: Option<Arc<dyn RealToComplex<f64>>>,
    ifft: Option<Arc<dyn ComplexToReal<f64>>>,
    forward_scratch: Vec<Complex<f64>>,
    inverse_scratch: Vec<Complex<f64>>,
    frame: Vec<f64>,
    spectra: Vec<Complex<f64>>,
    magnitude: Vec<f64>,
    last_magnitude: Vec<f64>,
    analysed: Vec<f64>,
    last_analysed: Vec<f64>,
    synthesised: Vec<f64>,
    turned: Vec<Complex<f64>>,
    peaks: Vec<usize>,
    held: Vec<f64>,
    capacity: usize,
    held_from: u64,
    overlap: Vec<f64>,
    made: u64,
    last_start: i64,
    taken: u64,
    emitted: u64,
}

impl Stretch {
    pub const fn new(output_rate: SampleRate) -> Self {
        Self {
            output_rate,
            channels: 0,
            speed: 1.0,
            size: 0,
            hop: 0,
            bins: 0,
            window: Vec::new(),
            fft: None,
            ifft: None,
            forward_scratch: Vec::new(),
            inverse_scratch: Vec::new(),
            frame: Vec::new(),
            spectra: Vec::new(),
            magnitude: Vec::new(),
            last_magnitude: Vec::new(),
            analysed: Vec::new(),
            last_analysed: Vec::new(),
            synthesised: Vec::new(),
            turned: Vec::new(),
            peaks: Vec::new(),
            held: Vec::new(),
            capacity: 0,
            held_from: 0,
            overlap: Vec::new(),
            made: 0,
            last_start: 0,
            taken: 0,
            emitted: 0,
        }
    }

    pub fn window_frames_at(rate: SampleRate) -> usize {
        ((f64::from(rate.hz()) * WINDOW_SECONDS).ceil() as usize).next_power_of_two()
    }

    pub fn frames_out_at_most(from: SampleRate, to: SampleRate, frames_in: usize) -> usize {
        let speed = f64::from(from.hz()) / f64::from(to.hz());
        let hop = Self::window_frames_at(to) / HOPS_A_WINDOW;

        (frames_in as f64 / speed).ceil() as usize + hop + 1
    }

    fn least_lag(&self) -> f64 {
        self.size as f64 / HOPS_A_WINDOW as f64 + self.size as f64 / (2.0 * self.speed)
    }

    fn lag(&self) -> f64 {
        self.taken as f64 / self.speed - self.emitted as f64
    }

    fn dropped(&self) -> u64 {
        (self.size - self.hop) as u64
    }

    fn start_of(&self, frame: u64) -> i64 {
        let centre =
            (frame as f64 * self.hop as f64 - self.size as f64 / HOPS_A_WINDOW as f64) * self.speed;
        (centre - self.size as f64 / 2.0).round() as i64
    }

    fn held_len(&self) -> usize {
        self.taken.saturating_sub(self.held_from) as usize
    }

    fn sample(&self, channel: usize, at: i64) -> f64 {
        let Ok(at) = u64::try_from(at) else {
            return 0.0;
        };
        let Some(offset) = at.checked_sub(self.held_from) else {
            return 0.0;
        };

        if offset >= self.held_len() as u64 {
            return 0.0;
        }
        self.held
            .get(channel * self.capacity + offset as usize)
            .copied()
            .unwrap_or(0.0)
    }

    fn let_go_of_what_no_frame_reads(&mut self) {
        let needed = u64::try_from(self.start_of(self.made)).unwrap_or(0);
        let gone = needed
            .saturating_sub(self.held_from)
            .min(self.held_len() as u64) as usize;

        if gone == 0 {
            return;
        }

        let kept = self.held_len() - gone;

        for channel in self.held.chunks_exact_mut(self.capacity.max(1)) {
            channel.copy_within(gone..gone + kept, 0);
        }

        self.held_from += gone as u64;
    }

    fn take(&mut self, frames: &[f64]) {
        let channels = self.channels;
        let at = self.held_len();

        for (offset, frame) in frames.chunks_exact(channels).enumerate() {
            for (channel, sample) in frame.iter().enumerate() {
                if let Some(slot) = self.held.get_mut(channel * self.capacity + at + offset) {
                    *slot = *sample;
                }
            }
        }

        self.taken += (frames.len() / channels) as u64;
    }

    fn analyse(&mut self, start: i64) {
        let bins = self.bins;

        for channel in 0..self.channels {
            for offset in 0..self.size {
                let value = self.sample(channel, start + offset as i64);

                if let (Some(slot), Some(weight)) =
                    (self.frame.get_mut(offset), self.window.get(offset))
                {
                    *slot = value * weight;
                }
            }

            let Some(spectrum) = self.spectra.get_mut(channel * bins..(channel + 1) * bins) else {
                continue;
            };
            let transformed = self.fft.as_ref().is_some_and(|fft| {
                fft.process_with_scratch(&mut self.frame, spectrum, &mut self.forward_scratch)
                    .is_ok()
            });

            if !transformed {
                spectrum.fill(Complex::default());
            }
        }
    }

    fn read_the_reference(&mut self) {
        let bins = self.bins;
        let (first, others) = self.spectra.split_at(bins.min(self.spectra.len()));

        for (bin, (magnitude, analysed)) in self
            .magnitude
            .iter_mut()
            .zip(self.analysed.iter_mut())
            .enumerate()
        {
            let leading = first.get(bin).copied().unwrap_or_default();
            let summed = others
                .chunks_exact(bins.max(1))
                .filter_map(|spectrum| spectrum.get(bin))
                .fold(leading, |sum, value| {
                    if (value * leading.conj()).re >= 0.0 {
                        sum + value
                    } else {
                        sum - value
                    }
                });

            *magnitude = summed.norm();
            *analysed = summed.arg();
        }
    }

    fn is_a_transient(&self) -> bool {
        let loudest = self.magnitude.iter().copied().fold(0.0, f64::max);
        let floor = loudest * PEAKS_ABOVE_THE_LOUDEST_BY;
        let (sounding, risen) = self
            .magnitude
            .iter()
            .zip(&self.last_magnitude)
            .filter(|(now, _)| **now > floor)
            .fold((0_usize, 0_usize), |(sounding, risen), (now, before)| {
                (
                    sounding + 1,
                    risen + usize::from(*now > before * A_RISE_IS_PAST),
                )
            });
        let whole: f64 = self.magnitude.iter().sum();
        let whole_before: f64 = self.last_magnitude.iter().sum();

        sounding > 0
            && risen as f64 > sounding as f64 * A_TRANSIENT_RAISES_A_SHARE_OF_THE_BINS
            && whole > whole_before * A_TRANSIENT_RAISES_THE_WHOLE_BY
    }

    fn find_the_peaks(&mut self) {
        let loudest = self.magnitude.iter().copied().fold(0.0, f64::max);
        let floor = loudest * PEAKS_ABOVE_THE_LOUDEST_BY;
        let magnitude = &self.magnitude;

        self.peaks.clear();

        for (bin, level) in magnitude.iter().enumerate() {
            if *level <= floor {
                continue;
            }

            let reach = bin.saturating_sub(PEAK_REACH_BINS)..=bin + PEAK_REACH_BINS;
            let loudest_near = reach
                .filter(|near| *near != bin)
                .filter_map(|near| magnitude.get(near))
                .all(|near| level > near);

            if loudest_near && self.peaks.len() < self.peaks.capacity() {
                self.peaks.push(bin);
            }
        }
    }

    fn advance_the_phases(&mut self, analysis_hop: f64, fresh: bool) {
        if fresh || self.peaks.is_empty() {
            self.synthesised.copy_from_slice(&self.analysed);
            self.turned.fill(Complex::new(1.0, 0.0));
            return;
        }

        let size = self.size as f64;
        let synthesis_hop = self.hop as f64;

        for peak in &self.peaks {
            let (Some(now), Some(before), Some(synthesised)) = (
                self.analysed.get(*peak),
                self.last_analysed.get(*peak),
                self.synthesised.get_mut(*peak),
            ) else {
                continue;
            };
            let expected = TAU * *peak as f64 * analysis_hop / size;

            let deviation = wrapped(now - before - expected);

            *synthesised += (expected + deviation) * synthesis_hop / analysis_hop;
        }

        let mut peaks = self.peaks.iter().copied().peekable();

        let mut region = peaks.next();

        for bin in 0..self.bins {
            while let (Some(current), Some(next)) = (region, peaks.peek().copied()) {
                if bin * 2 >= current + next {
                    region = peaks.next();
                } else {
                    break;
                }
            }

            let Some(peak) = region else {
                continue;
            };
            let turn = match (self.synthesised.get(peak), self.analysed.get(peak)) {
                (Some(synthesised), Some(analysed)) => wrapped(synthesised - analysed),
                _ => 0.0,
            };

            if let Some(turned) = self.turned.get_mut(bin) {
                *turned = Complex::from_polar(1.0, turn);
            }
        }

        for ((synthesised, analysed), turned) in self
            .synthesised
            .iter_mut()
            .zip(&self.analysed)
            .zip(&self.turned)
        {
            *synthesised = wrapped(analysed + turned.arg());
        }
    }

    fn synthesise(&mut self) {
        let bins = self.bins;
        let size = self.size;
        let scale = 1.0 / (size as f64 * SQUARED_HANN_SUMS_TO);

        for channel in 0..self.channels {
            let Some(spectrum) = self.spectra.get_mut(channel * bins..(channel + 1) * bins) else {
                continue;
            };

            for (value, turned) in spectrum.iter_mut().zip(&self.turned) {
                *value *= turned;
            }

            if let Some(first) = spectrum.first_mut() {
                first.im = 0.0;
            }

            if let Some(last) = spectrum.last_mut() {
                last.im = 0.0;
            }

            let transformed = self.ifft.as_ref().is_some_and(|ifft| {
                ifft.process_with_scratch(spectrum, &mut self.frame, &mut self.inverse_scratch)
                    .is_ok()
            });

            if !transformed {
                self.frame.fill(0.0);
            }

            let Some(overlap) = self.overlap.get_mut(channel * size..(channel + 1) * size) else {
                continue;
            };

            for ((into, value), weight) in overlap.iter_mut().zip(&self.frame).zip(&self.window) {
                *into += value * weight * scale;
            }
        }
    }

    fn run_a_frame(&mut self, start: i64) {
        let fresh = self.made == 0;
        let analysis_hop = (start - self.last_start).max(1) as f64;

        self.analyse(start);
        self.read_the_reference();

        let transient = !fresh && self.is_a_transient();

        if !transient {
            self.find_the_peaks();
        }

        self.advance_the_phases(analysis_hop, fresh || transient);
        self.synthesise();

        self.last_analysed.copy_from_slice(&self.analysed);
        self.last_magnitude.copy_from_slice(&self.magnitude);
        self.last_start = start;
    }

    fn hand_on(&mut self, output: &mut [f64], written: &mut usize, until: Option<u64>) {
        let channels = self.channels;
        let size = self.size;
        let first = self.made * self.hop as u64;

        for offset in 0..self.hop {
            if first + (offset as u64) < self.dropped() {
                continue;
            }

            if until.is_some_and(|until| self.emitted >= until) {
                break;
            }

            let Some(into) = output.get_mut(*written * channels..(*written + 1) * channels) else {
                break;
            };

            for (channel, slot) in into.iter_mut().enumerate() {
                *slot = self
                    .overlap
                    .get(channel * size + offset)
                    .copied()
                    .unwrap_or(0.0);
            }

            *written += 1;
            self.emitted += 1;
        }

        for channel in self.overlap.chunks_exact_mut(size.max(1)) {
            channel.copy_within(self.hop.., 0);

            if let Some(tail) = channel.get_mut(size - self.hop..) {
                tail.fill(0.0);
            }
        }

        self.made += 1;
    }

    fn frames_that_fit(&mut self, output: &mut [f64], written: &mut usize) {
        loop {
            let start = self.start_of(self.made);
            let end = start.saturating_add(self.size as i64);

            if u64::try_from(end).map_or(true, |end| end > self.taken) {
                break;
            }

            self.run_a_frame(start);
            self.hand_on(output, written, None);
        }

        self.let_go_of_what_no_frame_reads();
    }
}

fn wrapped(phase: f64) -> f64 {
    phase - TAU * (phase / TAU).round()
}

fn periodic_hann(size: usize) -> Vec<f64> {
    (0..size)
        .map(|n| 0.5 - 0.5 * (TAU * n as f64 / size as f64).cos())
        .collect()
}

impl Processor for Stretch {
    fn prepare(&mut self, spec: StreamSpec, max_frames_in: usize) -> Result<usize> {
        let speed = f64::from(spec.rate.hz()) / f64::from(self.output_rate.hz());

        if !(STRETCHED_AT_LEAST..=STRETCHED_AT_MOST).contains(&speed) {
            return Err(Error::StretchOutOfRange {
                from: spec.rate,
                to: self.output_rate,
            });
        }

        let channels = usize::from(spec.channel_count().get());
        let size = Self::window_frames_at(self.output_rate);
        let hop = size / HOPS_A_WINDOW;
        let bins = size / 2 + 1;

        let mut planner = RealFftPlanner::<f64>::new();

        let fft = planner.plan_fft_forward(size);
        let ifft = planner.plan_fft_inverse(size);

        self.channels = channels;
        self.speed = speed;
        self.size = size;
        self.hop = hop;
        self.bins = bins;
        self.window = periodic_hann(size);
        self.forward_scratch = fft.make_scratch_vec();
        self.inverse_scratch = ifft.make_scratch_vec();
        self.fft = Some(fft);
        self.ifft = Some(ifft);
        self.frame = vec![0.0; size];
        self.spectra = vec![Complex::default(); channels * bins];
        self.magnitude = vec![0.0; bins];
        self.last_magnitude = vec![0.0; bins];
        self.analysed = vec![0.0; bins];
        self.last_analysed = vec![0.0; bins];
        self.synthesised = vec![0.0; bins];
        self.turned = vec![Complex::new(1.0, 0.0); bins];
        self.peaks = Vec::with_capacity(bins);
        self.capacity = size + (hop as f64 * speed).ceil() as usize + max_frames_in.max(1) + 2;
        self.held = vec![0.0; channels * self.capacity];
        self.overlap = vec![0.0; channels * size];
        self.reset();
        Ok(self.max_output_frames(max_frames_in))
    }

    fn max_output_frames(&self, frames_in: usize) -> usize {
        (frames_in as f64 / self.speed).ceil() as usize + self.hop + 1
    }

    fn max_flush_frames(&self) -> usize {
        (self.size as f64 / 2.0 + self.size as f64 / (2.0 * self.speed)).ceil() as usize + 2
    }

    fn reset(&mut self) {
        self.held.fill(0.0);
        self.overlap.fill(0.0);
        self.magnitude.fill(0.0);
        self.last_magnitude.fill(0.0);
        self.analysed.fill(0.0);
        self.last_analysed.fill(0.0);
        self.synthesised.fill(0.0);
        self.turned.fill(Complex::new(1.0, 0.0));
        self.peaks.clear();
        self.held_from = 0;
        self.made = 0;
        self.last_start = self.start_of(0);
        self.taken = 0;
        self.emitted = 0;
    }

    fn output_spec(&self, input: StreamSpec) -> StreamSpec {
        StreamSpec::new(self.output_rate, input.channels, input.format)
    }

    fn latency_frames(&self) -> f64 {
        self.least_lag()
    }

    fn frames_short_of_its_latency(&self) -> usize {
        (self.least_lag() - self.lag()).round().max(0.0) as usize
    }

    fn frames_past_its_latency(&self) -> usize {
        (self.lag() - self.least_lag()).round().max(0.0) as usize
    }

    fn is_transparent(&self) -> bool {
        false
    }

    fn process(&mut self, input: &[f64], output: &mut [f64]) -> ProcessCount {
        let channels = self.channels.max(1);
        let mut written = 0;
        let mut remaining = input
            .get(..input.len() / channels * channels)
            .unwrap_or_default();

        while !remaining.is_empty() {
            let room = self.capacity.saturating_sub(self.held_len());
            let (now, rest) = remaining.split_at((room * channels).min(remaining.len()));

            if now.is_empty() {
                break;
            }

            self.take(now);
            self.frames_that_fit(output, &mut written);
            remaining = rest;
        }

        ProcessCount {
            frames_in: (input.len() - remaining.len()) / channels,
            frames_out: written,
        }
    }

    fn flush(&mut self, output: &mut [f64]) -> usize {
        let until = (self.taken as f64 / self.speed).round() as u64;
        let mut written = 0;

        while self.emitted < until {
            let start = self.start_of(self.made);
            let before = self.emitted;

            self.run_a_frame(start);
            self.hand_on(output, &mut written, Some(until));

            if self.emitted == before && self.made * self.hop as u64 > self.dropped() {
                break;
            }
        }

        self.reset();
        written
    }
}

#[cfg(test)]
mod tests {
    use resonate_core::{ChannelLayout, SampleFormat};

    use super::*;

    const RATE: SampleRate = SampleRate::HZ_48000;
    const TONE_HZ: f64 = 997.0;
    const BLOCK: usize = 509;
    const SECONDS: usize = 2;

    fn fed_at(speed: f64) -> SampleRate {
        SampleRate::new((f64::from(RATE.hz()) * speed).round() as u32).expect("a rate")
    }

    fn tone(channels: usize, frames: usize, sign_of_the_second: f64) -> Vec<f64> {
        (0..frames)
            .flat_map(|frame| {
                let value = 0.5 * (TAU * TONE_HZ * frame as f64 / f64::from(RATE.hz())).sin();
                (0..channels).map(move |channel| {
                    if channel == 1 {
                        value * sign_of_the_second
                    } else {
                        value
                    }
                })
            })
            .collect()
    }

    fn stretched(speed: f64, layout: ChannelLayout, input: &[f64]) -> (Stretch, Vec<f64>) {
        let channels = usize::from(layout.count().get());
        let mut stage = Stretch::new(RATE);

        stage
            .prepare(
                StreamSpec::new(fed_at(speed), layout, SampleFormat::F32),
                BLOCK,
            )
            .expect("the stage prepares");

        let mut scratch = vec![0.0; stage.max_output_frames(BLOCK) * channels];
        let mut heard = Vec::new();

        for block in input.chunks(BLOCK * channels) {
            let count = stage.process(block, &mut scratch);

            assert_eq!(count.frames_in * channels, block.len());
            assert!(count.frames_out <= stage.max_output_frames(BLOCK));

            heard.extend_from_slice(&scratch[..count.frames_out * channels]);

            let claimed = stage.latency_frames() + stage.frames_past_its_latency() as f64
                - stage.frames_short_of_its_latency() as f64;

            assert!(
                (claimed - stage.lag()).abs() <= 1.0,
                "{claimed} against {}",
                stage.lag()
            );
        }

        let mut tail = vec![0.0; stage.max_flush_frames() * channels];

        let flushed = stage.flush(&mut tail);

        heard.extend_from_slice(&tail[..flushed * channels]);
        (stage, heard)
    }

    fn crossings_a_second(samples: &[f64]) -> f64 {
        let crossings = samples
            .windows(2)
            .filter(|pair| pair[0] < 0.0 && pair[1] >= 0.0)
            .count();
        crossings as f64 * f64::from(RATE.hz()) / samples.len() as f64
    }

    fn level(samples: &[f64]) -> f64 {
        (samples.iter().map(|sample| sample * sample).sum::<f64>() / samples.len() as f64).sqrt()
    }

    fn middle(samples: &[f64]) -> &[f64] {
        &samples[samples.len() / 4..samples.len() * 3 / 4]
    }

    #[test]
    fn a_tone_keeps_its_pitch_and_its_level_at_half_and_twice_the_speed() {
        let frames = RATE.hz() as usize * SECONDS;
        let input = tone(1, frames, 1.0);

        for speed in [0.5, 0.75, 1.25, 2.0] {
            let (_, heard) = stretched(speed, ChannelLayout::Mono, &input);

            let pitch = crossings_a_second(middle(&heard));
            let level_db = 20.0 * (level(middle(&heard)) / level(middle(&input))).log10();

            assert!(
                (pitch - TONE_HZ).abs() < TONE_HZ * 0.002,
                "{speed}: heard at {pitch} Hz"
            );
            assert!(level_db.abs() < 0.5, "{speed}: {level_db} dB");
        }
    }

    #[test]
    fn a_note_beginning_in_the_track_is_heard_where_the_speed_puts_it() {
        let frames = RATE.hz() as usize * SECONDS;
        let begins = frames / 3;

        let input: Vec<f64> = tone(1, frames, 1.0)
            .into_iter()
            .enumerate()
            .map(|(frame, sample)| if frame < begins { 0.0 } else { sample })
            .collect();

        for speed in [0.5, 2.0] {
            let (stage, heard) = stretched(speed, ChannelLayout::Mono, &input);

            let loud = level(middle(&input[begins..])) / 2.0;
            let heard_from = heard
                .windows(64)
                .position(|window| level(window) > loud)
                .expect("the note is heard");
            let wanted = begins as f64 / speed;

            assert!(
                (heard_from as f64 - wanted).abs() < stage.hop as f64,
                "{speed}: heard from {heard_from}, wanted {wanted}"
            );
        }
    }

    #[test]
    fn a_track_lasts_its_length_divided_by_the_speed() {
        for (speed, frames) in [(2.0, 48_001), (0.5, 9_999), (1.5, 300), (0.75, 1)] {
            let input = tone(2, frames, 1.0);

            let (_, heard) = stretched(speed, ChannelLayout::Stereo, &input);

            assert_eq!(
                heard.len() / 2,
                (frames as f64 / speed).round() as usize,
                "{speed} over {frames} frames"
            );
            assert!(heard.iter().all(|sample| sample.is_finite()));
        }
    }

    #[test]
    fn a_pair_in_opposite_phase_keeps_its_image() {
        let frames = RATE.hz() as usize;
        let input = tone(2, frames, -1.0);

        let (_, heard) = stretched(1.5, ChannelLayout::Stereo, &input);

        let (pairs, _) = heard.as_chunks::<2>();
        let summed: Vec<f64> = pairs.iter().map(|[left, right]| left + right).collect();
        let left: Vec<f64> = pairs.iter().map(|[left, _]| *left).collect();

        assert!(level(middle(&summed)) < level(middle(&left)) * 1e-9);
    }

    #[test]
    fn a_reset_plays_the_same_frames_again_and_a_second_flush_gives_none() {
        let input = tone(2, 20_000, 1.0);

        let (mut stage, first) = stretched(1.75, ChannelLayout::Stereo, &input);
        let mut tail = vec![0.0; stage.max_flush_frames() * 2];

        assert_eq!(stage.flush(&mut tail), 0);

        stage.reset();

        let mut scratch = vec![0.0; stage.max_output_frames(BLOCK) * 2];
        let mut again = Vec::new();

        for block in input.chunks(BLOCK * 2) {
            let count = stage.process(block, &mut scratch);

            again.extend_from_slice(&scratch[..count.frames_out * 2]);
        }

        let flushed = stage.flush(&mut tail);

        again.extend_from_slice(&tail[..flushed * 2]);

        assert_eq!(first, again);
    }

    #[test]
    fn a_stretch_past_a_quarter_or_four_times_is_refused() {
        let mut stage = Stretch::new(RATE);

        let refused = stage.prepare(
            StreamSpec::new(
                SampleRate::HZ_8000,
                ChannelLayout::Stereo,
                SampleFormat::F32,
            ),
            BLOCK,
        );

        assert!(matches!(refused, Err(Error::StretchOutOfRange { .. })));
    }
}
