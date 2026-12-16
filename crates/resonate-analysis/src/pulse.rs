use std::{f32::consts::PI, sync::Arc};

use resonate_codec::Placement;
use resonate_core::{Energy, Tempo};
use rustfft::{Fft, FftPlanner, num_complex::Complex};

use crate::{crew::Noting, spectrum::heard_channels};

const POINTS_AT_48_KHZ: usize = 1_024;
const POINTS_AT_96_KHZ: usize = 2_048;
const POINTS_AT_192_KHZ: usize = 4_096;
const POINTS_ABOVE: usize = 8_192;
const HOPS_A_TRANSFORM: usize = 2;
const FLUX_FLOOR_HZ: f32 = 30.0;
const FLUX_CEILING_HZ: f32 = 16_000.0;
const FLUX_BANDS_AN_OCTAVE: f32 = 4.0;
const COMPRESSED_BY: f32 = 1_000.0;
const RISE_HEARD_FROM: f32 = 0.01;
const HEARD_BELOW_THE_LOUDEST: f32 = 1e-3;
const ONSETS_KEPT_AT_MOST: usize = 1 << 17;

const TEMPO_FROM_BPM: f64 = 60.0;
const TEMPO_TO_BPM: f64 = 200.0;
const COARSE_STEP_BPM: f64 = 0.05;
const FINE_STEP_BPM: f64 = 0.005;
const REFINED_WITHIN: f64 = 0.03;
const MULTIPLES_WEIGHED: usize = 4;
const TEMPO_HEARD_AT_LEAST_SECONDS: f64 = 8.0;
const MEAN_OVER_SECONDS: f64 = 0.5;
const SMOOTHED_BY: [f32; 5] = [1.0 / 16.0, 4.0 / 16.0, 6.0 / 16.0, 4.0 / 16.0, 1.0 / 16.0];
const DOUBLED_WHERE_AT_LEAST: f64 = 0.9;
const LIKELIEST_BPM: f64 = 120.0;
const LIKELINESS_SPREAD_OCTAVES: f64 = 1.0;
const PULSE_AT_LEAST: f64 = 0.1;
const NOVELTY_AT_LEAST: f64 = 1e-3;
const SECONDS_A_MINUTE: f64 = 60.0;

const SILENT_BELOW: f64 = 1e-8;
const QUIET_DB: f64 = -35.0;
const LOUD_DB: f64 = -9.0;
const ONSET_GAP_SECONDS: f64 = 0.1;
const ONSET_OVER_SPREADS: f64 = 1.0;
const BUSY_ONSETS_A_SECOND: f64 = 8.0;
const FLUX_OF_A_BUSY_SONG: f64 = 0.25;
const LOUDNESS_SHARE: f64 = 0.5;
const DENSITY_SHARE: f64 = 0.25;
const FLUX_SHARE: f64 = 0.25;

const fn points_for(rate: u32) -> usize {
    if rate <= 48_000 {
        POINTS_AT_48_KHZ
    } else if rate <= 96_000 {
        POINTS_AT_96_KHZ
    } else if rate <= 192_000 {
        POINTS_AT_192_KHZ
    } else {
        POINTS_ABOVE
    }
}

fn flux_bands(bin_hz: f32, highest_bin: usize) -> Vec<(usize, usize)> {
    let octaves = (FLUX_CEILING_HZ / FLUX_FLOOR_HZ).log2();
    let edges = (octaves * FLUX_BANDS_AN_OCTAVE).ceil() as usize;
    let mut bounds: Vec<usize> = (0..=edges)
        .map(|nth| FLUX_FLOOR_HZ * 2_f32.powf(nth as f32 / FLUX_BANDS_AN_OCTAVE))
        .map(|hz| ((hz / bin_hz).round() as usize).clamp(1, highest_bin))
        .collect();

    bounds.dedup();
    bounds.windows(2).map(|pair| (pair[0], pair[1])).collect()
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Pulse {
    pub(crate) onsets: Vec<f32>,
    pub(crate) frames_a_second: f64,
    pub(crate) mean_square: f64,
}

impl Pulse {
    pub(crate) fn tempo(&self) -> Option<Tempo> {
        tempo_of(&self.onsets, self.frames_a_second)
    }

    pub(crate) fn energy(&self) -> Option<Energy> {
        energy_of(&self.onsets, self.frames_a_second, self.mean_square)
    }
}

pub(crate) struct Pulsing {
    points: usize,
    hop: usize,
    fft: Arc<dyn Fft<f32>>,
    window: Vec<f32>,
    buffer: Vec<Complex<f32>>,
    scratch: Vec<Complex<f32>>,
    channels: usize,
    heard: Vec<usize>,
    share: f32,
    partial: Vec<f32>,
    mono: Vec<f32>,
    bands: Vec<(usize, usize)>,
    compressed: Vec<f32>,
    magnitudes: Vec<f32>,
    transformed: bool,
    onsets: Vec<f32>,
    squares: f64,
    frames: u64,
    rate: u32,
}

impl Pulsing {
    pub(crate) fn new(rate: u32, placements: &[Placement]) -> Self {
        let points = points_for(rate);
        let fft = FftPlanner::new().plan_fft_forward(points);
        let scratch = vec![Complex::default(); fft.get_inplace_scratch_len()];
        let heard = heard_channels(placements);
        let bin_hz = rate as f32 / points as f32;

        let bands = flux_bands(bin_hz, points / 2);
        let window = (0..points)
            .map(|nth| 0.5 - 0.5 * (2.0 * PI * nth as f32 / points as f32).cos())
            .collect();

        Self {
            points,
            hop: points / HOPS_A_TRANSFORM,
            fft,
            window,
            buffer: vec![Complex::default(); points],
            scratch,
            channels: placements.len().max(1),
            share: 1.0 / heard.len() as f32,
            heard,
            partial: Vec::new(),
            mono: Vec::with_capacity(points),
            compressed: vec![0.0; bands.len()],
            magnitudes: vec![0.0; bands.len()],
            bands,
            transformed: false,
            onsets: Vec::new(),
            squares: 0.0,
            frames: 0,
            rate,
        }
    }

    pub(crate) fn note(&mut self, interleaved: &[f32]) {
        let mut rest = interleaved;

        if !self.partial.is_empty() {
            let wanted = self.channels - self.partial.len();
            let (taken, left) = rest.split_at(wanted.min(rest.len()));

            self.partial.extend_from_slice(taken);
            rest = left;

            if self.partial.len() < self.channels {
                return;
            }

            let frame = std::mem::take(&mut self.partial);

            self.hear(&frame);
        }

        let (whole, tail) = rest.split_at(rest.len() - rest.len() % self.channels);

        for frame in whole.chunks_exact(self.channels) {
            self.hear(frame);
        }

        self.partial.extend_from_slice(tail);
    }

    fn hear(&mut self, frame: &[f32]) {
        let mixed = self
            .heard
            .iter()
            .map(|channel| frame[*channel])
            .sum::<f32>()
            * self.share;

        self.squares += f64::from(mixed) * f64::from(mixed);
        self.frames += 1;

        if self.onsets.len() >= ONSETS_KEPT_AT_MOST {
            return;
        }

        self.mono.push(mixed);

        if self.mono.len() == self.points {
            self.transform();
            self.mono.drain(..self.hop);
        }
    }

    fn transform(&mut self) {
        for ((slot, sample), weight) in self.buffer.iter_mut().zip(&self.mono).zip(&self.window) {
            *slot = Complex::new(sample * weight, 0.0);
        }

        self.fft
            .process_with_scratch(&mut self.buffer, &mut self.scratch);

        let scale = HOPS_A_TRANSFORM as f32 * 2.0 / self.points as f32;
        let mut flux = 0.0_f32;

        for ((first, past), magnitude) in self.bands.iter().zip(&mut self.magnitudes) {
            let summed: f32 = self.buffer[*first..*past]
                .iter()
                .map(|bin| bin.norm())
                .sum();

            *magnitude = summed * scale / (past - first) as f32;
        }

        let floor =
            self.magnitudes.iter().copied().fold(0.0_f32, f32::max) * HEARD_BELOW_THE_LOUDEST;

        for (magnitude, held) in self.magnitudes.iter().zip(&mut self.compressed) {
            let compressed = (COMPRESSED_BY * magnitude.max(floor)).ln_1p();

            flux += (compressed - *held - RISE_HEARD_FROM).max(0.0);
            *held = compressed;
        }

        let onset = if self.transformed {
            flux / self.bands.len() as f32
        } else {
            0.0
        };

        self.transformed = true;
        self.onsets.push(onset);
    }

    pub(crate) fn finished(self) -> Pulse {
        Pulse {
            frames_a_second: f64::from(self.rate) / self.hop as f64,
            mean_square: if self.frames == 0 {
                0.0
            } else {
                self.squares / self.frames as f64
            },
            onsets: self.onsets,
        }
    }
}

impl Noting for Pulsing {
    fn note(&mut self, interleaved: &[f32]) {
        Self::note(self, interleaved);
    }

    fn hears_any_pieces_alike(&self) -> bool {
        true
    }
}

fn local_means(onsets: &[f32], reach: usize) -> Vec<f32> {
    let mut sums = Vec::with_capacity(onsets.len() + 1);
    let mut running = 0.0_f64;

    sums.push(running);

    for onset in onsets {
        running += f64::from(*onset);
        sums.push(running);
    }

    (0..onsets.len())
        .map(|at| {
            let from = at.saturating_sub(reach);
            let past = (at + reach + 1).min(onsets.len());

            ((sums[past] - sums[from]) / (past - from) as f64) as f32
        })
        .collect()
}

fn novelty(onsets: &[f32], frames_a_second: f64) -> Vec<f32> {
    let reach = ((frames_a_second * MEAN_OVER_SECONDS) / 2.0).round() as usize;
    let means = local_means(onsets, reach.max(1));
    let risen: Vec<f32> = onsets
        .iter()
        .zip(&means)
        .map(|(onset, mean)| (onset - mean).max(0.0))
        .collect();
    let half = SMOOTHED_BY.len() / 2;

    (0..risen.len())
        .map(|at| {
            SMOOTHED_BY
                .iter()
                .enumerate()
                .filter_map(|(nth, weight)| {
                    (at + nth)
                        .checked_sub(half)
                        .and_then(|from| risen.get(from))
                        .map(|risen| risen * weight)
                })
                .sum()
        })
        .collect()
}

struct Correlation {
    shares: Vec<f64>,
}

impl Correlation {
    fn of(novelty: &[f32], longest: usize) -> Option<Self> {
        let heard = novelty.len();
        let mean = novelty.iter().map(|risen| f64::from(*risen)).sum::<f64>() / heard as f64;
        let centred: Vec<f64> = novelty
            .iter()
            .map(|risen| f64::from(*risen) - mean)
            .collect();
        let lags = longest.min(heard.saturating_sub(1));
        let mut shares = Vec::with_capacity(lags + 1);

        for lag in 0..=lags {
            let summed: f64 = centred[..heard - lag]
                .iter()
                .zip(&centred[lag..])
                .map(|(one, other)| one * other)
                .sum();

            shares.push(summed / (heard - lag) as f64);
        }

        let whole = shares.first().copied().filter(|whole| *whole > 0.0)?;

        for share in &mut shares {
            *share /= whole;
        }
        Some(Self { shares })
    }

    fn at(&self, lag: f64) -> Option<f64> {
        let below = lag.floor();
        let first = below as usize;
        let next = self.shares.get(first + 1)?;
        let along = lag - below;

        Some(self.shares[first] * (1.0 - along) + next * along)
    }

    fn pulse(&self, bpm: f64, frames_a_second: f64) -> f64 {
        let lag = frames_a_second * SECONDS_A_MINUTE / bpm;
        let mut weighed = 0.0;
        let mut counted = 0;

        for multiple in 1..=MULTIPLES_WEIGHED {
            let Some(share) = self.at(lag * multiple as f64) else {
                break;
            };

            weighed += share;
            counted += 1;
        }
        if counted == 0 {
            0.0
        } else {
            weighed / f64::from(counted)
        }
    }

    fn strongest(
        &self,
        from: f64,
        to: f64,
        step: f64,
        frames_a_second: f64,
        likely: impl Fn(f64) -> f64,
    ) -> (f64, f64) {
        let steps = ((to - from) / step).round() as usize;

        let (bpm, pulse, _) = (0..=steps)
            .map(|nth| from + nth as f64 * step)
            .map(|bpm| (bpm, self.pulse(bpm, frames_a_second)))
            .fold((from, f64::MIN, f64::MIN), |best, (bpm, pulse)| {
                let weighed = pulse * likely(bpm);

                if weighed > best.2 {
                    (bpm, pulse, weighed)
                } else {
                    best
                }
            });
        (bpm, pulse)
    }

    fn refined(&self, near: f64, frames_a_second: f64) -> (f64, f64) {
        let from = (near * (1.0 - REFINED_WITHIN)).max(TEMPO_FROM_BPM);
        let to = (near * (1.0 + REFINED_WITHIN)).min(TEMPO_TO_BPM);

        self.strongest(from, to, FINE_STEP_BPM, frames_a_second, |_| 1.0)
    }
}

fn likeliness(bpm: f64) -> f64 {
    let octaves_away = (bpm / LIKELIEST_BPM).log2() / LIKELINESS_SPREAD_OCTAVES;

    (-0.5 * octaves_away * octaves_away).exp()
}

pub(crate) fn tempo_of(onsets: &[f32], frames_a_second: f64) -> Option<Tempo> {
    if (onsets.len() as f64) < frames_a_second * TEMPO_HEARD_AT_LEAST_SECONDS {
        return None;
    }

    let novelty = novelty(onsets, frames_a_second);
    let strength = (novelty
        .iter()
        .map(|risen| f64::from(*risen) * f64::from(*risen))
        .sum::<f64>()
        / novelty.len() as f64)
        .sqrt();

    if strength < NOVELTY_AT_LEAST {
        return None;
    }

    let slowest_lag = frames_a_second * SECONDS_A_MINUTE / TEMPO_FROM_BPM;
    let longest = (slowest_lag * MULTIPLES_WEIGHED as f64).ceil() as usize + 1;
    let correlation = Correlation::of(&novelty, longest.min(novelty.len() / 2))?;

    let (coarse, _) = correlation.strongest(
        TEMPO_FROM_BPM,
        TEMPO_TO_BPM,
        COARSE_STEP_BPM,
        frames_a_second,
        likeliness,
    );
    let mut found = correlation.refined(coarse, frames_a_second);

    while found.0 * 2.0 * (1.0 - REFINED_WITHIN) <= TEMPO_TO_BPM {
        let doubled = correlation.refined(found.0 * 2.0, frames_a_second);

        if doubled.1 < found.1 * DOUBLED_WHERE_AT_LEAST {
            break;
        }

        found = doubled;
    }

    if found.1 < PULSE_AT_LEAST {
        return None;
    }
    Tempo::from_bpm(found.0 as f32)
}

fn onsets_a_second(onsets: &[f32], frames_a_second: f64) -> f64 {
    let novelty = novelty(onsets, frames_a_second);
    let heard = novelty.len() as f64;

    let mean = novelty.iter().map(|risen| f64::from(*risen)).sum::<f64>() / heard;
    let spread = (novelty
        .iter()
        .map(|risen| (f64::from(*risen) - mean).powi(2))
        .sum::<f64>()
        / heard)
        .sqrt();

    let over = mean + ONSET_OVER_SPREADS * spread;
    let gap = (frames_a_second * ONSET_GAP_SECONDS).round().max(1.0) as usize;
    let mut last: Option<usize> = None;
    let mut counted = 0_u32;

    for at in 1..novelty.len().saturating_sub(1) {
        let risen = novelty[at];
        let peaks = risen >= novelty[at - 1] && risen > novelty[at + 1];

        if !peaks || f64::from(risen) <= over || last.is_some_and(|last| at - last < gap) {
            continue;
        }

        last = Some(at);
        counted += 1;
    }
    f64::from(counted) * frames_a_second / heard
}

pub(crate) fn energy_of(onsets: &[f32], frames_a_second: f64, mean_square: f64) -> Option<Energy> {
    if mean_square < SILENT_BELOW || onsets.is_empty() {
        return None;
    }

    let level_db = 10.0 * mean_square.log10();
    let loud = ((level_db - QUIET_DB) / (LOUD_DB - QUIET_DB)).clamp(0.0, 1.0);
    let density = (onsets_a_second(onsets, frames_a_second) / BUSY_ONSETS_A_SECOND).clamp(0.0, 1.0);
    let flux = onsets.iter().map(|onset| f64::from(*onset)).sum::<f64>() / onsets.len() as f64;
    let changing = (flux / FLUX_OF_A_BUSY_SONG).clamp(0.0, 1.0);

    Energy::from_fraction(
        (LOUDNESS_SHARE * loud + DENSITY_SHARE * density + FLUX_SHARE * changing) as f32,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    const RATE: u32 = 44_100;

    fn clicks(bpm: f64, seconds: f64, rate: u32) -> Vec<f32> {
        let frames = (seconds * f64::from(rate)) as usize;
        let period = f64::from(rate) * SECONDS_A_MINUTE / bpm;
        let mut signal = vec![0.0_f32; frames];
        let mut beat = 0.0_f64;

        while (beat as usize) < frames {
            let start = beat.round() as usize;

            for (nth, sample) in signal.iter_mut().skip(start).take(441).enumerate() {
                *sample = (-(nth as f32) / 60.0).exp() * ((nth as f32) * 0.9).sin() * 0.8;
            }

            beat += period;
        }
        signal
    }

    fn pulse_of(signal: &[f32], rate: u32) -> Pulse {
        let mut pulsing = Pulsing::new(rate, &[Placement::Front]);

        for piece in signal.chunks(4_093) {
            pulsing.note(piece);
        }
        pulsing.finished()
    }

    #[test]
    fn a_click_track_is_heard_at_its_own_tempo_and_never_half_or_double_it() {
        for bpm in [60.0, 87.5, 90.0, 120.0, 128.0, 140.0, 174.0, 180.0, 199.0] {
            let tempo = pulse_of(&clicks(bpm, 30.0, RATE), RATE)
                .tempo()
                .expect("a tempo");

            assert!(
                (f64::from(tempo.bpm()) - bpm).abs() <= 1.0,
                "{bpm} read as {}",
                tempo.bpm()
            );
        }
    }

    #[test]
    fn a_click_track_at_any_rate_is_heard_at_the_same_tempo() {
        for rate in [48_000, 96_000, 192_000] {
            let tempo = pulse_of(&clicks(124.0, 20.0, rate), rate)
                .tempo()
                .expect("a tempo");

            assert!((tempo.bpm() - 124.0).abs() <= 1.0, "{rate}: {tempo:?}");
        }
    }

    #[test]
    fn silence_a_steady_tone_steady_noise_and_a_short_clip_have_no_tempo() {
        let tone: Vec<f32> = (0..RATE as usize * 20)
            .map(|nth| {
                (nth as f64 * 440.0 * std::f64::consts::TAU / f64::from(RATE)).sin() as f32 * 0.5
            })
            .collect();
        let mut noise = 7_u32;

        let hiss: Vec<f32> = (0..RATE as usize * 20)
            .map(|_| {
                noise = noise.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                ((noise >> 8) as f32 / (1 << 24) as f32 - 0.5) * 0.5
            })
            .collect();

        assert_eq!(pulse_of(&vec![0.0; RATE as usize * 20], RATE).tempo(), None);
        assert_eq!(pulse_of(&tone, RATE).tempo(), None);
        assert_eq!(pulse_of(&hiss, RATE).tempo(), None);
        assert_eq!(pulse_of(&clicks(120.0, 4.0, RATE), RATE).tempo(), None);
    }

    #[test]
    fn a_stream_noted_in_pieces_has_the_pulse_it_has_noted_whole() {
        let signal = clicks(128.0, 12.0, RATE);
        let stereo: Vec<f32> = signal
            .iter()
            .flat_map(|sample| [*sample, sample * 0.5])
            .collect();
        let placements = [Placement::Front, Placement::Front];
        let mut whole = Pulsing::new(RATE, &placements);
        let mut pieces = Pulsing::new(RATE, &placements);

        whole.note(&stereo);

        for piece in stereo.chunks(1_001) {
            pieces.note(piece);
        }

        assert_eq!(whole.finished(), pieces.finished());
    }

    #[test]
    fn loud_busy_music_has_more_energy_than_a_quiet_steady_tone() {
        let mut noise = 1_u32;

        let busy: Vec<f32> = clicks(150.0, 20.0, RATE)
            .into_iter()
            .map(|click| {
                noise = noise.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);

                let white = (noise >> 8) as f32 / (1 << 24) as f32 - 0.5;

                (click + white * 0.6).clamp(-1.0, 1.0)
            })
            .collect();
        let quiet: Vec<f32> = (0..RATE as usize * 20)
            .map(|nth| {
                (nth as f64 * 220.0 * std::f64::consts::TAU / f64::from(RATE)).sin() as f32 * 0.02
            })
            .collect();

        let busy = pulse_of(&busy, RATE).energy().expect("an energy");
        let quiet = pulse_of(&quiet, RATE).energy().expect("an energy");

        assert!(busy.fraction() > 0.6, "{busy:?}");
        assert!(quiet.fraction() < 0.2, "{quiet:?}");
        assert_eq!(pulse_of(&vec![0.0; RATE as usize * 5], RATE).energy(), None);
    }
}
