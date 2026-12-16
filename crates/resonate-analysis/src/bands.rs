use std::collections::VecDeque;

use parking_lot::Mutex;
use resonate_codec::Sources;
use resonate_core::{
    FrameSpan, MediaLocation, SampleRate, StreamSpec,
    eq::{Frequency, Profile, RESPONSE_FROM_HZ},
};
use resonate_dsp::response_of;
use rustfft::{FftPlanner, num_complex::Complex};

use crate::{
    Error, Result, Spectrum, Watching,
    analysis::{native_format, opened},
    applied::{Applied, Heard},
    coinciding::{GROUP_EDGES, WEIGHINGS, passed_within_each, stays_together},
    conform::Walking,
    crew::{Crew, Noting},
    peaks::{BandPeaks, Heights, NODES, TILES_REACHED_EACH_WAY, TREE, WHOLE},
    spectrum::{FLOOR_DB, Transforming},
    split::{Splitting, TILES_A_SECOND, passed_below},
    tones::{Prices, Solving, Tones, prices_of},
};

pub const BANDS: usize = 29;

const LOWEST_EDGE_HZ: f64 = 25.0;

const BANDS_AN_OCTAVE: f64 = 3.0;

const STEPS_A_DECIBEL: f64 = 2.0;

const SILENT: u8 = u8::MAX;

const LOWEST_REACH_HZ: f64 = Frequency::LOWEST_CENTIHERTZ as f64 / 100.0;

const POINTS_ACROSS_THE_RANGE: usize = 2_048;

const SHARE_HELD_WHOLE_FROM: f64 = 0.25;

const LEVELS_BETWEEN: usize = 8;

const QUIETEST_LEVEL: f64 = 0.25;

const LEVELS_ALIKE_WITHIN: f64 = 1e-4;

const LEVELS_AT_ONCE: usize = (LEVELS_BETWEEN + 2).next_power_of_two();

const BINS_AT_ONCE: usize = 1 << 10;

const SPREAD_BINS_AT_ONCE: usize = 1 << 8;

const SPREAD_LANES: usize = 8;

const HYPOT_SLACK: f64 = 1e-11;

const HYPOT_UPPER: f64 = 1.0 + HYPOT_SLACK;

const HYPOT_LOWER: f64 = 1.0 - HYPOT_SLACK;

const HYPOT_FLOOR: f64 = 1e-148;

const TAPERED_SHARE: usize = 4;

const ENVELOPE_BINS_A_TAP: usize = 32;

const HINTS_KEPT: usize = 4;

const BANDED_BINS_A_TAP: usize = 4;

const BANDED_FRAMES_AT_LEAST: usize = 1 << 15;

const TURNED_WITHIN_A_GROUP_AT_MOST: f64 = 1.1;

const RING_BINS_A_TAP: usize = 8;

const RING_BINS_AT_MOST: usize = 1 << 21;

const RING_SETTLED_WITHIN: f64 = 1e-6;

const SETTLING_AT_LEAST: usize = 1_024;

const SETTLING_BLOCKS: usize = 4;

const SETTLING_SECONDS_AT_MOST: usize = 8;

fn band_of(hertz: f64) -> usize {
    if hertz <= LOWEST_EDGE_HZ {
        return 0;
    }

    let band = ((hertz / LOWEST_EDGE_HZ).log2() * BANDS_AN_OCTAVE).floor();
    (band as usize).min(BANDS - 1)
}

pub(crate) fn edge_of(band: usize) -> f64 {
    LOWEST_EDGE_HZ * 2.0_f64.powf(band as f64 / BANDS_AN_OCTAVE)
}

pub fn span_of_band(band: usize) -> (f64, f64) {
    let from = if band == 0 {
        RESPONSE_FROM_HZ
    } else {
        edge_of(band)
    };
    let to = if band + 1 >= BANDS {
        f64::INFINITY
    } else {
        edge_of(band + 1)
    };
    (from, to)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BandLevels {
    steps: [u8; BANDS],
}

impl BandLevels {
    pub const SILENT: Self = Self {
        steps: [SILENT; BANDS],
    };

    pub fn of(spectrum: &Spectrum) -> Self {
        let mut powers = [0.0_f64; BANDS];
        let bin_hz = f64::from(spectrum.bin_hz());

        for (bin, level) in spectrum.levels().iter().enumerate().skip(1) {
            if *level > FLOOR_DB {
                powers[band_of(bin as f64 * bin_hz)] += 10_f64.powf(f64::from(*level) / 10.0);
            }
        }

        let loudest = powers.iter().copied().fold(0.0, f64::max);

        if loudest <= 0.0 {
            return Self::SILENT;
        }
        Self {
            steps: powers.map(|power| steps_below(loudest, power)),
        }
    }

    pub fn from_bytes(bytes: &[u8]) -> Option<Self> {
        <[u8; BANDS]>::try_from(bytes)
            .ok()
            .map(|steps| Self { steps })
    }

    pub const fn as_bytes(&self) -> &[u8] {
        &self.steps
    }

    pub fn is_silent(&self) -> bool {
        self.steps.iter().all(|step| *step == SILENT)
    }
}

fn steps_below(loudest: f64, power: f64) -> u8 {
    if power <= 0.0 {
        return SILENT;
    }

    let steps = (10.0 * (loudest / power).log10() * STEPS_A_DECIBEL).round();
    if steps >= f64::from(SILENT) {
        SILENT
    } else {
        steps as u8
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BandFigures {
    pub levels: BandLevels,
    pub peaks: BandPeaks,
}

#[derive(Clone, Debug, PartialEq)]
struct Anchor {
    level: f64,
    reach: Heights,
    apart: Vec<f64>,
    transients: Heights,
}

#[derive(Clone, Debug, PartialEq)]
pub struct BandGains {
    anchors: Vec<Anchor>,
    ringing: Heights,
    tones: Tones,
    stays_together: bool,
    hints: Hints,
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Hint {
    anchor: usize,
    weights: Prices,
}

#[derive(Debug, Default)]
struct Hints(Mutex<VecDeque<Hint>>);

impl Hints {
    fn held(&self) -> Vec<Hint> {
        self.0.lock().iter().copied().collect()
    }

    fn keep(&self, hint: Hint) {
        let mut hints = self.0.lock();

        if hints.len() >= HINTS_KEPT {
            hints.pop_back();
        }

        hints.push_front(hint);
    }
}

impl Clone for Hints {
    fn clone(&self) -> Self {
        Self(Mutex::new(self.0.lock().clone()))
    }
}

impl PartialEq for Hints {
    fn eq(&self, _: &Self) -> bool {
        true
    }
}

impl BandGains {
    pub fn of(applied: &Applied, rate: SampleRate) -> Result<Self> {
        let at_the_rate = applied.at_rate(rate);
        let hertz = points_across(at_the_rate.profile(), rate);
        let shares: Vec<Heights> = hertz.iter().map(|hertz| shares_at(*hertz, rate)).collect();

        let heard = at_the_rate.heard_at(&hertz, rate)?;
        let reached = TILES_REACHED_EACH_WAY * (rate.hz() as usize / TILES_A_SECOND).max(1);
        let lasting = at_the_rate.correction_frames(rate)? + 2 * reached + 1;

        let soon = Soon::within(&at_the_rate.impulse_responses(lasting, rate)?, reached);
        let (near, held) = soon.heard_at(&hertz, rate);
        let later: Vec<Vec<Heard>> = heard
            .iter()
            .zip(&held)
            .map(|(whole, soon)| {
                whole
                    .iter()
                    .zip(soon)
                    .map(|(whole, soon)| (whole.0 - soon.0, whole.1 - soon.1))
                    .collect()
            })
            .collect();

        let tones = Tones::across(rate);
        let levels = levels_of(&heard);

        let spread = soon.spread_over(&levels, tones.spans(), rate);
        let groups: Vec<(usize, usize)> = GROUP_EDGES
            .windows(2)
            .map(|edges| (edges[0], edges[1]))
            .collect();
        let turned_within_a_group = soon.transients_over(&[0.0], &groups, rate)[0]
            .iter()
            .any(|transient| *transient > TURNED_WITHIN_A_GROUP_AT_MOST);
        let stays_together =
            !turned_within_a_group && stays_together(&soon.around_the_lobe(), rate);
        let nodes: Vec<(usize, usize)> = TREE.iter().map(|node| (node.from, node.to)).collect();

        let transients: Vec<Heights> = if stays_together {
            vec![[1.0; NODES]; levels.len()]
        } else {
            soon.transients_over(&levels, &nodes, rate)
                .into_iter()
                .map(|transients| std::array::from_fn(|node| transients[node]))
                .collect()
        };

        Ok(Self {
            anchors: levels
                .into_iter()
                .zip(spread)
                .zip(transients)
                .map(|((level, mut apart), mut transients)| {
                    let swung = soon.swung_by(level);
                    let mut reach = reach_of(&near, &shares, level);

                    let whole = reach[WHOLE].max(swung);

                    for (reach, transient) in reach.iter_mut().zip(&transients) {
                        *reach *= transient;
                    }

                    reach[WHOLE] = whole;

                    let steady = apart.iter().copied().fold(0.0, f64::max);

                    transients[WHOLE] = if steady > 0.0 {
                        (swung / steady).max(1.0)
                    } else {
                        1.0
                    };

                    apart.push(level.abs());
                    Anchor {
                        level,
                        reach,
                        apart,
                        transients,
                    }
                })
                .collect(),
            ringing: ringing_of(&at_the_rate, &soon, lasting, &hertz, &later, &shares, rate)?,
            tones,
            stays_together,
            hints: Hints::default(),
        })
    }

    pub fn bound(&self, peaks: &BandPeaks) -> f64 {
        self.bound_beside(peaks, 0.0)
    }

    pub fn bound_beside(&self, peaks: &BandPeaks, loudest_yet: f64) -> f64 {
        let moments: Vec<Heights> = peaks.moments().collect();
        let whole: Heights = std::array::from_fn(|node| {
            moments
                .iter()
                .fold(0.0, |loudest, heights| f64::max(loudest, heights[node]))
        });
        let mut ranked: Vec<(f64, &Heights)> = moments
            .iter()
            .map(|heights| (self.partitioned(heights), heights))
            .collect();

        ranked.sort_by(|left, right| right.0.total_cmp(&left.0));

        let ring = cheapest(&self.ringing, &whole);
        let floor = loudest_yet - ring;
        let together = self.stays_together.then(|| peaks.together()).flatten();
        let together = together.as_ref();
        let mut held: f64 = 0.0;

        for (partitioned, heights) in ranked {
            if partitioned <= held.max(floor) {
                held = held.max(partitioned);
                break;
            }

            if loudest_yet > 0.0 && self.hinted(heights, together) <= held.max(floor) {
                continue;
            }

            held = held.max(self.solved(heights, together, partitioned, held.max(floor)));
        }
        held + ring
    }

    fn partitioned(&self, heights: &Heights) -> f64 {
        self.anchors
            .iter()
            .map(|anchor| anchor.level.abs() * heights[WHOLE] + cheapest(&anchor.reach, heights))
            .fold(f64::INFINITY, f64::min)
    }

    fn hinted(&self, heights: &Heights, together: Option<&[f64; WEIGHINGS]>) -> f64 {
        self.hints
            .held()
            .iter()
            .filter_map(|hint| {
                let anchor = self.anchors.get(hint.anchor)?;
                let mut prices = prices_of(heights, together);

                for (price, transient) in prices.iter_mut().zip(&anchor.transients) {
                    *price *= transient;
                }
                Some(self.tones.paid_by(&hint.weights, &prices, &anchor.apart))
            })
            .fold(f64::INFINITY, f64::min)
    }

    fn solved(
        &self,
        heights: &Heights,
        together: Option<&[f64; WEIGHINGS]>,
        partitioned: f64,
        floor: f64,
    ) -> f64 {
        let mut solving = Solving::over(&self.tones, &prices_of(heights, together));

        let mut ranked: Vec<(f64, f64, (usize, &Anchor))> = self
            .anchors
            .iter()
            .enumerate()
            .map(|(index, anchor)| {
                let level = anchor.level.abs() * heights[WHOLE];
                let alone = solving.heard_alone(&anchor.apart, &anchor.transients);

                let at_least = if together.is_some() {
                    alone
                } else {
                    level + alone
                };
                (level + alone, at_least, (index, anchor))
            })
            .collect();

        ranked.sort_by(|left, right| left.0.total_cmp(&right.0));

        let mut least = partitioned;
        let mut solved_by = None;

        for (_, at_least, (index, anchor)) in ranked {
            if least <= floor || at_least >= least {
                continue;
            }

            if let Some(paid) = solving.bound(&anchor.apart, &anchor.transients, least, floor)
                && paid.paid < least
            {
                least = paid.paid;
                solved_by = Some(Hint {
                    anchor: index,
                    weights: paid.weights,
                });
            }
        }

        if let Some(hint) = solved_by {
            self.hints.keep(hint);
        }
        least
    }
}

fn levels_of(heard: &[Vec<Heard>]) -> Vec<f64> {
    let (quietest, loudest) = heard
        .iter()
        .flatten()
        .map(|(real, imaginary)| real.hypot(*imaginary))
        .fold((f64::INFINITY, 0.0_f64), |(low, high), gain| {
            (low.min(gain), high.max(gain))
        });
    let mut levels = vec![0.0, 1.0];

    if loudest.is_finite() && loudest > 0.0 {
        let from = quietest.clamp(QUIETEST_LEVEL.min(loudest), loudest);
        let ratio = loudest / from;

        levels.extend(
            (0..LEVELS_BETWEEN)
                .map(|step| from * ratio.powf(step as f64 / (LEVELS_BETWEEN - 1) as f64)),
        );
    }

    levels.sort_by(f64::total_cmp);
    levels.dedup_by(|later, earlier| (*later - *earlier).abs() < LEVELS_ALIKE_WITHIN);
    levels
}

fn ringing_of(
    applied: &Applied,
    soon: &Soon,
    lasting: usize,
    hertz: &[f64],
    later: &[Vec<Heard>],
    shares: &[Heights],
    rate: SampleRate,
) -> Result<Heights> {
    let rung = Rung::of(applied, soon, lasting, rate)?;
    let enveloped: Vec<Vec<f64>> = rung
        .taps
        .iter()
        .zip(&rung.beyond)
        .map(|(taps, beyond)| {
            enveloped_between(taps, hertz, rate)
                .into_iter()
                .map(|held| held + beyond)
                .collect()
        })
        .collect();
    Ok(later.iter().zip(shares).enumerate().fold(
        [0.0; NODES],
        |mut reach, (point, (responses, shares))| {
            let apart = responses
                .iter()
                .zip(&enveloped)
                .map(|((real, imaginary), enveloped)| real.hypot(*imaginary).max(enveloped[point]))
                .fold(0.0, f64::max);

            for (reach, share) in reach.iter_mut().zip(shares) {
                *reach = reach.max(share * apart);
            }
            reach
        },
    ))
}

struct Rung {
    taps: Vec<Vec<f64>>,
    beyond: Vec<f64>,
}

impl Rung {
    fn of(applied: &Applied, soon: &Soon, lasting: usize, rate: SampleRate) -> Result<Self> {
        let longest = rate.hz() as usize * SETTLING_SECONDS_AT_MOST;
        let mut settling = soon
            .taps
            .iter()
            .map(Vec::len)
            .max()
            .unwrap_or(0)
            .max(SETTLING_AT_LEAST);
        loop {
            let frames = lasting + settling;
            let responses = applied.impulse_responses(frames, rate)?;
            let block = settling / SETTLING_BLOCKS;
            let swung = |taps: &[f64]| taps.iter().map(|tap| tap.abs()).sum::<f64>();

            let tails: Vec<(f64, f64, f64)> = responses
                .iter()
                .map(|response| {
                    let end = response.len();
                    let last = swung(&response[end.saturating_sub(block)..]);
                    let before =
                        swung(&response[end.saturating_sub(2 * block)..end.saturating_sub(block)]);
                    (last, before, swung(response))
                })
                .collect();
            let settled = tails
                .iter()
                .all(|(last, _, whole)| *last <= RING_SETTLED_WITHIN * whole);

            if !settled && settling < longest {
                settling *= 2;
                continue;
            }

            let beyond: Vec<f64> = tails
                .iter()
                .map(|(last, before, whole)| {
                    if *last == 0.0 {
                        return 0.0;
                    }

                    let falling = last / before;
                    if falling < 1.0 {
                        last * falling / (1.0 - falling)
                    } else if *last <= RING_SETTLED_WITHIN * whole {
                        *last
                    } else {
                        *whole
                    }
                })
                .collect();
            let (taps, beyond) = responses
                .into_iter()
                .zip(&soon.taps)
                .zip(beyond)
                .map(|((mut response, near), beyond)| {
                    for (whole, near) in response.iter_mut().skip(soon.from).zip(near) {
                        *whole -= near;
                    }

                    let (held, cut) = trimmed(&response);
                    (response[held].to_vec(), beyond + cut)
                })
                .unzip();

            return Ok(Self { taps, beyond });
        }
    }
}

fn trimmed(taps: &[f64]) -> (std::ops::Range<usize>, f64) {
    let whole: f64 = taps.iter().map(|tap| tap.abs()).sum();
    let budget = RING_SETTLED_WITHIN * whole / 2.0;
    let mut cut = 0.0;
    let mut first = 0;

    while let Some(tap) = taps.get(first)
        && cut + tap.abs() <= budget
    {
        cut += tap.abs();
        first += 1;
    }

    let mut cut_after = 0.0;
    let mut last = taps.len();

    while last > first && cut_after + taps[last - 1].abs() <= budget {
        cut_after += taps[last - 1].abs();
        last -= 1;
    }
    (first..last, cut + cut_after)
}

fn enveloped_between(taps: &[f64], hertz: &[f64], rate: SampleRate) -> Vec<f64> {
    let frames = taps.len().max(1);
    let size = (frames * RING_BINS_A_TAP)
        .next_power_of_two()
        .min(RING_BINS_AT_MOST)
        .max((2 * frames).next_power_of_two());
    let fft = FftPlanner::<f64>::new().plan_fft_forward(size);
    let centre = (frames - 1) as f64 / 2.0;

    let sizes_of = |power: i32| -> Vec<f64> {
        let mut heard = vec![Complex::new(0.0, 0.0); size];

        for (at, (into, tap)) in heard.iter_mut().zip(taps).enumerate() {
            *into = Complex::new(tap * (at as f64 - centre).powi(power), 0.0);
        }

        fft.process(&mut heard);
        heard[..=size / 2].iter().map(|bin| bin.norm()).collect()
    };
    let (sizes, slopes, bends) = (sizes_of(0), sizes_of(1), sizes_of(2));
    let loudest = sizes.iter().copied().fold(0.0, f64::max);
    let half_cell = std::f64::consts::PI / size as f64;
    let degree = frames.div_ceil(2) as f64;

    let turned = half_cell * degree;
    let twisted = turned.powi(3) / 6.0 * loudest / turned.cos();
    let near: Vec<f64> = sizes
        .iter()
        .zip(&slopes)
        .zip(&bends)
        .map(|((size, slope), bend)| size + half_cell * slope + half_cell * half_cell / 2.0 * bend)
        .collect();
    let bent = turned * turned / 2.0 * loudest / turned.cos();

    let cells: Vec<f64> = near
        .windows(2)
        .zip(sizes.windows(2))
        .map(|(near, sizes)| (near[0].max(near[1]) + twisted).min(sizes[0].max(sizes[1]) + bent))
        .collect();
    let bins_a_hertz = size as f64 / f64::from(rate.hz());
    let nyquist = f64::from(rate.hz()) / 2.0;
    let mut order: Vec<usize> = (0..hertz.len()).collect();

    order.sort_by(|left, right| hertz[*left].total_cmp(&hertz[*right]));

    let mut enveloped = vec![0.0; hertz.len()];

    for (place, point) in order.iter().enumerate() {
        let below = place
            .checked_sub(1)
            .map_or(0.0, |before| (hertz[order[before]] + hertz[*point]) / 2.0);
        let above = order
            .get(place + 1)
            .map_or(nyquist, |after| (hertz[*after] + hertz[*point]) / 2.0);
        let first = ((below * bins_a_hertz).floor() as usize).min(cells.len() - 1);

        let last = ((above * bins_a_hertz).ceil() as usize).clamp(first + 1, cells.len());

        enveloped[*point] = cells[first..last].iter().copied().fold(0.0, f64::max);
    }
    enveloped
}

fn reach_of(heard: &[Vec<Heard>], shares: &[Heights], level: f64) -> Heights {
    heard
        .iter()
        .zip(shares)
        .fold([0.0; NODES], |mut reach, (responses, shares)| {
            let apart = responses
                .iter()
                .map(|(real, imaginary)| (real - level).hypot(*imaginary))
                .fold(0.0, f64::max);

            for (reach, share) in reach.iter_mut().zip(shares) {
                *reach = reach.max(share * apart);
            }
            reach
        })
}

struct Soon {
    centre: usize,
    from: usize,
    taps: Vec<Vec<f64>>,
}

impl Soon {
    fn within(responses: &[Vec<f64>], reached: usize) -> Self {
        let span = 2 * reached;
        let frames = responses.iter().map(Vec::len).max().unwrap_or(0);
        let loudest_at = |frame: usize| {
            responses
                .iter()
                .filter_map(|response| response.get(frame))
                .fold(0.0_f64, |loudest, tap| loudest.max(tap.abs()))
        };

        let centre = (0..frames).fold(0, |loudest, frame| {
            if loudest_at(frame) > loudest_at(loudest) {
                frame
            } else {
                loudest
            }
        });
        let mut energy = vec![0.0; frames + 1];

        for frame in 0..frames {
            let here: f64 = responses
                .iter()
                .filter_map(|response| response.get(frame))
                .map(|tap| tap * tap)
                .sum();

            energy[frame + 1] = energy[frame] + here;
        }

        let held_from =
            |from: usize| energy[(from + span + 1).min(frames)] - energy[from.min(frames)];
        let earliest = centre.saturating_sub(span - span / TAPERED_SHARE);
        let latest = centre.saturating_sub(span / TAPERED_SHARE);

        let from = (earliest..=latest).fold(earliest, |best, from| {
            if held_from(from) > held_from(best) {
                from
            } else {
                best
            }
        });
        let taps = responses
            .iter()
            .map(|response| {
                let mut taps: Vec<f64> =
                    response.iter().skip(from).take(span + 1).copied().collect();

                faded(&mut taps, from > 0);
                taps
            })
            .collect();
        Self { centre, from, taps }
    }

    fn around_the_lobe(&self) -> Vec<(Vec<f64>, usize)> {
        self.taps
            .iter()
            .map(|taps| (taps.clone(), self.centre - self.from))
            .collect()
    }

    fn swung_by(&self, level: f64) -> f64 {
        let centre = self.centre - self.from;
        self.taps
            .iter()
            .map(|taps| {
                taps.iter()
                    .enumerate()
                    .map(|(at, tap)| {
                        if at == centre {
                            (tap - level).abs()
                        } else {
                            tap.abs()
                        }
                    })
                    .sum::<f64>()
            })
            .fold(0.0, f64::max)
    }

    fn spread_over(&self, levels: &[f64], spans: &[(f64, f64)], rate: SampleRate) -> Vec<Vec<f64>> {
        let mut spread = vec![vec![0.0_f64; spans.len()]; levels.len()];

        if self.taps.is_empty() || levels.is_empty() || spans.is_empty() {
            return spread;
        }

        let longest = self.taps.iter().map(Vec::len).max().unwrap_or(0).max(1);
        let size = (longest * ENVELOPE_BINS_A_TAP).next_power_of_two();
        let fft = FftPlanner::<f64>::new().plan_fft_forward(size);
        let half_bin = std::f64::consts::PI / size as f64;
        let bins_a_hertz = size as f64 / f64::from(rate.hz());
        let last_bin = size / 2;

        let ranges: Vec<(usize, usize)> = spans
            .iter()
            .map(|(from, to)| {
                let first = ((from * bins_a_hertz).round() as usize).min(last_bin);
                let last = ((to * bins_a_hertz).round() as usize).clamp(first, last_bin);
                (first, last)
            })
            .collect();
        let mut heard = vec![Complex::new(0.0, 0.0); size];
        let mut turning = vec![Complex::new(0.0, 0.0); size];
        let mut scratch = vec![Complex::new(0.0, 0.0); fft.get_inplace_scratch_len()];

        for (channel, taps) in self.taps.iter().enumerate() {
            if channel > 0 {
                heard.fill(Complex::new(0.0, 0.0));
                turning.fill(Complex::new(0.0, 0.0));
            }

            let mut bending = 0.0;

            for (into, tap) in taps.iter().enumerate() {
                let offset = (self.from + into) as f64 - self.centre as f64;
                let at = (self.from + into + size - self.centre % size) % size;

                heard[at] = Complex::new(*tap, 0.0);
                turning[at] = Complex::new(offset * tap, 0.0);
                bending += offset * offset * tap.abs();
            }

            fft.process_with_scratch(&mut heard, &mut scratch);
            fft.process_with_scratch(&mut turning, &mut scratch);

            let bent = half_bin * half_bin / 2.0 * bending;

            spread_across(
                &heard[..=last_bin],
                &turning[..=last_bin],
                levels,
                &ranges,
                half_bin,
                bent,
                &mut spread,
            );
        }
        spread
    }

    fn transients_over(
        &self,
        levels: &[f64],
        spans: &[(usize, usize)],
        rate: SampleRate,
    ) -> Vec<Vec<f64>> {
        let longest = self.taps.iter().map(Vec::len).max().unwrap_or(0).max(1);
        let size = (longest * BANDED_BINS_A_TAP)
            .next_power_of_two()
            .max(BANDED_FRAMES_AT_LEAST);
        let mut planner = FftPlanner::<f64>::new();

        let forward = planner.plan_fft_forward(size);
        let inverse = planner.plan_fft_inverse(size);
        let hertz_a_bin = f64::from(rate.hz()) / size as f64;
        let last_bin = size / 2;

        let hertz: Vec<f64> = (0..=last_bin).map(|bin| bin as f64 * hertz_a_bin).collect();
        let mut edges: Vec<usize> = spans.iter().flat_map(|(from, to)| [*from, *to]).collect();

        edges.sort_unstable();
        edges.dedup();

        let within = passed_within_each(&edges, &hertz, rate);
        let passed_within = |edge: usize| &within[edges.partition_point(|held| *held < edge)];
        let passed: Vec<Vec<f64>> = spans
            .iter()
            .map(|(from, to)| {
                passed_within(*to)
                    .iter()
                    .zip(passed_within(*from))
                    .map(|(to, from)| (to - from).max(0.0))
                    .collect()
            })
            .collect();
        let mut scratch = vec![Complex::new(0.0, 0.0); inverse.get_inplace_scratch_len()];

        let mut banded =
            |spectrum: &[Complex<f64>], passed: &[f64], into: &mut Vec<Complex<f64>>| {
                let (rising, falling) = spectrum.split_at(last_bin + 1);

                into.clear();
                into.extend(
                    rising
                        .iter()
                        .zip(passed)
                        .map(|(value, passed)| value * passed),
                );
                into.extend(
                    falling
                        .iter()
                        .zip(passed[1..last_bin].iter().rev())
                        .map(|(value, passed)| value * passed),
                );
                inverse.process_with_scratch(into, &mut scratch);
            };
        let unit = vec![Complex::new(1.0, 0.0); size];
        let mut spectrum = Vec::with_capacity(size);

        let alone: Vec<(Vec<f64>, f64)> = passed
            .iter()
            .map(|passed| {
                banded(&unit, passed, &mut spectrum);

                let alone: Vec<f64> = spectrum
                    .iter()
                    .map(|value| value.re / size as f64)
                    .collect();
                let swung: f64 = alone.iter().map(|tap| tap.abs()).sum();
                let steady = passed.iter().copied().fold(0.0, f64::max);

                let own = if steady > 0.0 { swung / steady } else { 1.0 };
                (alone, own)
            })
            .collect();
        let lanes = in_lanes(levels);
        let mut transients = vec![vec![1.0_f64; spans.len()]; levels.len()];

        for taps in &self.taps {
            let mut heard = vec![Complex::new(0.0, 0.0); size];

            for (into, tap) in taps.iter().enumerate() {
                heard[(self.from + into + size - self.centre % size) % size] =
                    Complex::new(*tap, 0.0);
            }

            forward.process(&mut heard);

            let steady: Vec<Vec<Lanes>> = levels
                .chunks(LEVELS_AT_ONCE)
                .map(|levels| loudest_passed(&heard[..=last_bin], levels, &passed))
                .collect();

            for (span, (passed, (alone, own))) in passed.iter().zip(&alone).enumerate() {
                banded(&heard, passed, &mut spectrum);

                let steady = steady.iter().flat_map(|steady| steady[span]);
                let swung = lanes
                    .iter()
                    .flat_map(|lanes| swung_from(&spectrum, alone, lanes));

                for ((transients, steady), swung) in transients.iter_mut().zip(steady).zip(swung) {
                    if steady <= 0.0 {
                        continue;
                    }

                    transients[span] = transients[span].max(swung / steady / own);
                }
            }
        }
        transients
    }

    fn heard_at(&self, hertz: &[f64], rate: SampleRate) -> (Vec<Vec<Heard>>, Vec<Vec<Heard>>) {
        let summed: Vec<Vec<Heard>> = self
            .taps
            .iter()
            .map(|taps| response_of(taps, hertz, rate))
            .collect();
        let turned_by = |hertz: f64, frames: f64| {
            let angle = std::f64::consts::TAU * hertz / f64::from(rate.hz()) * frames;
            let (imaginary, real) = angle.sin_cos();
            (real, imaginary)
        };

        let (near, held) = hertz
            .iter()
            .enumerate()
            .map(|(at, hertz)| {
                let from_the_centre = turned_by(*hertz, self.from as f64 - self.centre as f64);
                let from_the_start = turned_by(*hertz, self.from as f64);
                summed
                    .iter()
                    .map(|sums| {
                        let sum = sums[at];
                        (product(sum, from_the_centre), product(sum, from_the_start))
                    })
                    .unzip::<Heard, Heard, Vec<Heard>, Vec<Heard>>()
            })
            .unzip();
        (near, held)
    }
}

const fn larger(one: f64, other: f64) -> f64 {
    if one > other { one } else { other }
}

fn spread_across(
    heard: &[Complex<f64>],
    turning: &[Complex<f64>],
    levels: &[f64],
    ranges: &[(usize, usize)],
    half_bin: f64,
    bent: f64,
    spread: &mut [Vec<f64>],
) {
    let mut tile_re = [0.0_f64; SPREAD_BINS_AT_ONCE];
    let mut tile_im_sq = [0.0_f64; SPREAD_BINS_AT_ONCE];
    let mut tile_margins = [0.0_f64; SPREAD_BINS_AT_ONCE];
    let mut tile_approx = [0.0_f64; SPREAD_BINS_AT_ONCE];

    for (span, &(first, last)) in ranges.iter().enumerate() {
        for tile_from in (first..=last).step_by(SPREAD_BINS_AT_ONCE) {
            let tile_to = (tile_from + SPREAD_BINS_AT_ONCE - 1).min(last);
            let tile_len = tile_to - tile_from + 1;
            let tile_heard = &heard[tile_from..=tile_to];
            let tile_turning = &turning[tile_from..=tile_to];

            for (((re, im_sq), margin), (heard, turned)) in tile_re[..tile_len]
                .iter_mut()
                .zip(&mut tile_im_sq[..tile_len])
                .zip(&mut tile_margins[..tile_len])
                .zip(tile_heard.iter().zip(tile_turning))
            {
                *re = heard.re;
                *im_sq = heard.im * heard.im;
                *margin = turned.re * turned.re + turned.im * turned.im;
            }

            for margin in &mut tile_margins[..tile_len] {
                *margin = half_bin * margin.sqrt() + bent;
            }

            let re = &tile_re[..tile_len];
            let im_sq = &tile_im_sq[..tile_len];
            let margins = &tile_margins[..tile_len];
            let approx = &mut tile_approx[..tile_len];

            for (level, spread) in levels.iter().zip(spread.iter_mut()) {
                let held = &mut spread[span];

                if !bent.is_finite() || !level.is_finite() {
                    *held = exact_spread(*held, tile_heard, tile_turning, *level, half_bin, bent);
                    continue;
                }

                let mut peaks = [0.0_f64; SPREAD_LANES];
                let (approx_chunks, approx_tail) = approx.as_chunks_mut::<SPREAD_LANES>();
                let (re_chunks, re_tail) = re.as_chunks::<SPREAD_LANES>();
                let (im_sq_chunks, im_sq_tail) = im_sq.as_chunks::<SPREAD_LANES>();
                let (margin_chunks, margin_tail) = margins.as_chunks::<SPREAD_LANES>();

                for (((into, re), im_sq), margin) in approx_chunks
                    .iter_mut()
                    .zip(re_chunks)
                    .zip(im_sq_chunks)
                    .zip(margin_chunks)
                {
                    for ((((into, peak), re), im_sq), margin) in into
                        .iter_mut()
                        .zip(&mut peaks)
                        .zip(re)
                        .zip(im_sq)
                        .zip(margin)
                    {
                        let real = re - level;
                        let value = (real * real + im_sq).sqrt() + margin;

                        *into = value;
                        *peak = larger(*peak, value);
                    }
                }

                let mut peak = peaks.into_iter().fold(0.0_f64, larger);

                for (((into, re), im_sq), margin) in approx_tail
                    .iter_mut()
                    .zip(re_tail)
                    .zip(im_sq_tail)
                    .zip(margin_tail)
                {
                    let real = re - level;
                    let value = (real * real + im_sq).sqrt() + margin;

                    *into = value;
                    peak = larger(peak, value);
                }

                if !peak.is_finite() {
                    *held = exact_spread(*held, tile_heard, tile_turning, *level, half_bin, bent);
                    continue;
                }

                if peak * HYPOT_UPPER + HYPOT_FLOOR <= *held {
                    continue;
                }

                let floor = held.max(peak * HYPOT_LOWER - HYPOT_FLOOR);
                let cutoff = ((floor - HYPOT_FLOOR) / HYPOT_UPPER - HYPOT_FLOOR) * HYPOT_LOWER;

                for (estimate, (heard, turned)) in
                    approx.iter().zip(tile_heard.iter().zip(tile_turning))
                {
                    if *estimate > cutoff || estimate.is_nan() {
                        let exact =
                            (heard.re - level).hypot(heard.im) + (half_bin * turned.norm() + bent);

                        *held = held.max(exact);
                    }
                }
            }
        }
    }
}

fn exact_spread(
    mut held: f64,
    heard: &[Complex<f64>],
    turning: &[Complex<f64>],
    level: f64,
    half_bin: f64,
    bent: f64,
) -> f64 {
    for (heard, turned) in heard.iter().zip(turning) {
        let exact = (heard.re - level).hypot(heard.im) + (half_bin * turned.norm() + bent);

        held = held.max(exact);
    }
    held
}

type Lanes = [f64; LEVELS_AT_ONCE];

fn in_lanes(levels: &[f64]) -> Vec<Lanes> {
    levels
        .chunks(LEVELS_AT_ONCE)
        .map(|chunk| {
            let mut lanes = [0.0; LEVELS_AT_ONCE];

            lanes[..chunk.len()].copy_from_slice(chunk);
            lanes
        })
        .collect()
}

fn loudest_passed(heard: &[Complex<f64>], levels: &[f64], passed: &[Vec<f64>]) -> Vec<Lanes> {
    let mut loudest = vec![[0.0_f64; LEVELS_AT_ONCE]; passed.len()];
    let mut apart = vec![[0.0_f64; LEVELS_AT_ONCE]; BINS_AT_ONCE];

    for (from, heard) in (0..).step_by(BINS_AT_ONCE).zip(heard.chunks(BINS_AT_ONCE)) {
        for (apart, heard) in apart.iter_mut().zip(heard) {
            for (apart, level) in apart.iter_mut().zip(levels) {
                *apart = (heard.re - level).hypot(heard.im);
            }
        }

        for (loudest, passed) in loudest.iter_mut().zip(passed) {
            let mut held = *loudest;

            for (apart, passed) in apart.iter().zip(&passed[from..from + heard.len()]) {
                for (held, apart) in held.iter_mut().zip(apart) {
                    *held = held.max(apart * passed);
                }
            }

            *loudest = held;
        }
    }
    loudest
}

fn swung_from(through: &[Complex<f64>], alone: &[f64], levels: &Lanes) -> Lanes {
    let size = through.len() as f64;
    let mut swung = [0.0_f64; LEVELS_AT_ONCE];

    for (through, alone) in through.iter().zip(alone) {
        let through = through.re / size;

        for (swung, level) in swung.iter_mut().zip(levels) {
            *swung += (through - level * alone).abs();
        }
    }
    swung
}

fn product(left: Heard, right: Heard) -> Heard {
    (
        left.0 * right.0 - left.1 * right.1,
        left.0 * right.1 + left.1 * right.0,
    )
}

fn faded(taps: &mut [f64], cut_before: bool) {
    let frames = taps.len();
    let across = (frames / TAPERED_SHARE).max(1);
    let fade = |into: usize| 0.5 - 0.5 * (std::f64::consts::PI * into as f64 / across as f64).cos();

    for (into, tap) in taps.iter_mut().rev().take(across).enumerate() {
        *tap *= fade(into);
    }

    if cut_before {
        for (into, tap) in taps.iter_mut().take(across).enumerate() {
            *tap *= fade(into);
        }
    }
}

fn cheapest(reach: &Heights, heights: &Heights) -> f64 {
    let mut costs = [0.0; NODES];

    for index in (0..NODES).rev() {
        let own = reach[index] * heights[index];

        costs[index] = match TREE[index].halves {
            Some((lower, upper)) => own.min(costs[lower] + costs[upper]),
            None => own,
        };
    }
    costs[WHOLE]
}

fn points_across(profile: &Profile, rate: SampleRate) -> Vec<f64> {
    let nyquist = f64::from(rate.hz()) / 2.0;
    let ratio = nyquist / LOWEST_REACH_HZ;
    let last = (POINTS_ACROSS_THE_RANGE - 1) as f64;
    let centres = profile
        .bands()
        .iter()
        .filter(|band| band.applies_at(rate))
        .map(|band| band.frequency.hertz());
    (0..POINTS_ACROSS_THE_RANGE)
        .map(|point| LOWEST_REACH_HZ * ratio.powf(point as f64 / last))
        .chain(centres)
        .collect()
}

fn shares_at(hertz: f64, rate: SampleRate) -> Heights {
    let passed: [f64; BANDS + 1] = std::array::from_fn(|edge| passed_below(edge, hertz, rate));
    let held_whole = |share: f64| (share / SHARE_HELD_WHOLE_FROM).min(1.0);

    let weighed: [f64; BANDS] = std::array::from_fn(|band| {
        let share = (passed[band + 1] - passed[band]).max(0.0);
        held_whole(share) * share
    });
    let all_weighed: f64 = weighed.iter().sum();
    std::array::from_fn(|index| {
        let node = TREE[index];
        let share = (passed[node.to] - passed[node.from]).max(0.0);
        let own = held_whole(share);
        let elsewhere = all_weighed - weighed[node.from..node.to].iter().sum::<f64>();

        let spread = own * share + elsewhere;
        if spread > 0.0 { own / spread } else { 0.0 }
    })
}

pub(crate) struct Transformed<'a>(pub(crate) &'a mut Transforming);

impl Noting for Transformed<'_> {
    fn note(&mut self, interleaved: &[f32]) {
        self.0.note(interleaved, |_| {});
    }
}

pub fn band_figures(
    sources: &Sources,
    location: &MediaLocation,
    span: Option<FrameSpan>,
    watch: &dyn Watching,
) -> Result<BandFigures> {
    let (mut decoder, info) = opened(sources, location, span)?;
    let codec = resonate_codec::Codec::from_id(info.codec);

    let format = native_format(&info, codec);

    decoder.set_output_format(format);
    decoder.follow_format_changes();

    let rate = info.spec.rate;
    let placements = info.speakers.placements(info.spec.channels.count().get());

    let mut transforming = Transforming::new(rate.hz(), &placements);
    let mut splitting = Splitting::new(rate, usize::from(info.spec.channels.count().get()));
    let mut walking = Walking::new(StreamSpec::new(rate, info.spec.channels, format));
    let mut transformed = Transformed(&mut transforming);

    let stages: Vec<&mut dyn Noting> = std::iter::once(&mut transformed as &mut dyn Noting)
        .chain(splitting.stages())
        .collect();
    let samples_a_second = rate.hz() as usize * usize::from(info.spec.channels.count().get());

    Crew::for_watch(watch).fanned(
        samples_a_second,
        stages,
        &|| watch.stopped(),
        |feed| -> Result<()> {
            loop {
                if watch.stopped() {
                    return Err(Error::Stopped);
                }

                let Some(heard) = walking.step(&mut decoder)? else {
                    return Ok(());
                };

                if feed(heard.samples).is_break() {
                    return Ok(());
                }
            }
        },
    )??;

    Ok(BandFigures {
        levels: BandLevels::of(&transforming.finished()),
        peaks: splitting.finished().peaks,
    })
}

#[cfg(test)]
mod tests {
    use std::{sync::Arc, time::Duration};

    use resonate_core::eq::{Band, BandGain, BandKind, Frequency, Preamp, Q};
    use resonate_dsp::Impulse;

    use super::*;
    use crate::coinciding::passed_within;

    const BIN_HZ: f32 = 10.0;

    fn spectrum_sounding_at(hertz: f32, level_db: f32) -> Spectrum {
        let mut levels = vec![FLOOR_DB; 2_049];

        levels[(hertz / BIN_HZ) as usize] = level_db;
        Spectrum::new(BIN_HZ, levels, Duration::from_secs(10))
    }

    fn bell(hertz: f64, decibels: f64, q: f64) -> Arc<Profile> {
        let band = Band::new(
            BandKind::Peaking,
            Frequency::from_hertz(hertz).expect("in range"),
            BandGain::from_decibels(decibels).expect("in range"),
            Q::from_units(q).expect("in range"),
        );
        Arc::new(Profile::new(Preamp::NONE, vec![band]).expect("a profile in range"))
    }

    fn gains_under(profile: &Arc<Profile>) -> BandGains {
        BandGains::of(&Applied::from(Arc::clone(profile)), SampleRate::HZ_44100)
            .expect("gains under a profile")
    }

    fn boosting(hertz: f64, decibels: f64) -> Arc<Profile> {
        bell(hertz, decibels, 2.0)
    }

    #[test]
    fn every_frequency_falls_in_the_band_whose_span_holds_it() {
        for band in 0..BANDS {
            let (from, to) = span_of_band(band);

            let inside = (from * to.min(from * 2.0)).sqrt();

            assert_eq!(band_of(inside), band, "{from} to {to} Hz");
        }

        assert_eq!(band_of(0.0), 0);
        assert_eq!(band_of(96_000.0), BANDS - 1);
    }

    #[test]
    fn a_band_the_music_sounds_in_is_the_loudest_and_the_rest_are_steps_below_it() {
        let levels = BandLevels::of(&spectrum_sounding_at(1_000.0, -6.0));
        let sounding = band_of(1_000.0);

        let steps = levels.as_bytes();

        assert_eq!(steps[sounding], 0);
        assert!(
            steps
                .iter()
                .enumerate()
                .all(|(band, step)| band == sounding || *step == SILENT)
        );
        assert!(!levels.is_silent());
    }

    #[test]
    fn music_that_never_rose_above_the_floor_is_silent_in_every_band() {
        let levels = BandLevels::of(&Spectrum::new(
            BIN_HZ,
            vec![FLOOR_DB; 2_049],
            Duration::ZERO,
        ));

        assert!(levels.is_silent());
        assert_eq!(levels, BandLevels::SILENT);
        assert_eq!(
            gains_under(&boosting(100.0, 6.0)).bound(&BandPeaks::SILENT),
            0.0
        );
    }

    #[test]
    fn levels_read_back_from_their_bytes_and_a_wrong_length_reads_as_nothing() {
        let levels = BandLevels::of(&spectrum_sounding_at(440.0, -3.0));

        assert_eq!(BandLevels::from_bytes(levels.as_bytes()), Some(levels));
        assert_eq!(BandLevels::from_bytes(&levels.as_bytes()[1..]), None);
        assert_eq!(BandLevels::from_bytes(&[]), None);
    }

    fn tone_of(hertz: f64, peak: f64) -> BandPeaks {
        let rate = SampleRate::HZ_44100;
        let shares: [f64; BANDS] = std::array::from_fn(|band| {
            passed_below(band + 1, hertz, rate) - passed_below(band, hertz, rate)
        });
        let heights: Heights = std::array::from_fn(|index| {
            let node = TREE[index];
            shares[node.from..node.to].iter().sum::<f64>() * peak
        });
        BandPeaks::of_moments(&[heights])
    }

    fn decibels_between(bound: f64, peak: f64) -> f64 {
        20.0 * (bound / peak).log10()
    }

    #[test]
    fn a_tone_on_a_boost_is_raised_by_it_and_a_tone_far_from_it_is_not() {
        let gains = gains_under(&boosting(110.0, 6.0));

        let raised = gains.bound(&tone_of(110.0, 0.5));
        let left = gains.bound(&tone_of(5_000.0, 0.5));

        assert!(
            (0.0..0.3).contains(&(decibels_between(raised, 0.5) - 6.0)),
            "{raised}"
        );
        assert!((0.0..0.25).contains(&decibels_between(left, 0.5)), "{left}");
    }

    #[test]
    fn a_cut_lowers_the_bound_and_a_flat_curve_leaves_the_peak_as_it_was() {
        let peaks = tone_of(110.0, 0.8);
        let flat = gains_under(&Arc::new(Profile::flat()));
        let cutting = gains_under(&bell(110.0, -6.0, 0.2));

        assert!((flat.bound(&peaks) - 0.8).abs() < 0.8 * 0.01);
        assert!(cutting.bound(&peaks) < 0.8 * 0.7);
    }

    #[test]
    fn the_loudest_moment_sets_the_bound_and_a_quiet_one_on_the_boost_need_not() {
        let gains = gains_under(&boosting(110.0, 6.0));
        let loud_elsewhere = tone_of(5_000.0, 0.9);
        let quiet_on_the_boost = tone_of(110.0, 0.3);

        let moments: Vec<Heights> = loud_elsewhere
            .moments()
            .chain(quiet_on_the_boost.moments())
            .collect();
        let apart = BandPeaks::of_moments(&moments);
        let together = BandPeaks::of_moments(&[std::array::from_fn(|node| {
            moments[0][node] + moments[1][node]
        })]);

        let bound_apart = gains.bound(&apart);
        let bound_together = gains.bound(&together);

        assert!(decibels_between(bound_apart, 0.9) < 0.2, "{bound_apart}");
        assert!(bound_together > bound_apart + 0.2, "{bound_together}");
    }

    #[test]
    fn a_curve_ringing_past_the_moments_kept_bounds_its_ring_by_the_whole_song() {
        let ringing = gains_under(&bell(25.0, 12.0, 20.0));
        let settled = gains_under(&bell(25.0, 12.0, 1.0));
        let on_the_ring = tone_of(25.0, 0.5);
        let away_from_it = tone_of(5_000.0, 0.5);
        let louder = |peaks: &BandPeaks| peaks.moments().next().expect("a moment");

        let rung = cheapest(&ringing.ringing, &louder(&on_the_ring));
        let rung_away = cheapest(&ringing.ringing, &louder(&away_from_it));
        let settled_ring = cheapest(&settled.ringing, &louder(&on_the_ring));

        assert!(rung > 0.5, "{rung}");
        assert!(rung_away < 0.02, "{rung_away}");
        assert!(settled_ring < rung / 10.0, "{settled_ring}");
        assert!(ringing.bound(&on_the_ring) >= 0.5 * 10_f64.powf(12.0 / 20.0) * 0.99);
    }

    fn corrected_by(profile: &Arc<Profile>, taps: Vec<f64>) -> BandGains {
        let correction = Impulse::new(SampleRate::HZ_44100, vec![taps]).expect("an impulse");
        BandGains::of(
            &Applied::from(Arc::clone(profile)).corrected_by(Some(Arc::new(correction))),
            SampleRate::HZ_44100,
        )
        .expect("gains under a profile and a correction")
    }

    #[test]
    fn a_correction_quieter_than_the_floor_of_the_levels_still_answers_its_levels() {
        let flat = Arc::new(Profile::flat());
        let peaks = tone_of(1_000.0, 0.5);

        let quiet = corrected_by(&flat, vec![0.1]);

        assert!(quiet.bound(&peaks) <= 0.5 * 0.1 * 1.02);
        assert!(quiet.bound(&peaks) > 0.0);
    }

    #[test]
    fn a_correction_scales_the_bound_by_the_gain_it_holds_where_the_music_sounds() {
        let flat = Arc::new(Profile::flat());
        let peaks = tone_of(1_000.0, 0.5);

        let halved = corrected_by(&flat, vec![0.5]).bound(&peaks);
        let doubled = corrected_by(&flat, vec![2.0]).bound(&peaks);

        assert!((halved - 0.25).abs() < 0.25 * 0.02, "{halved}");
        assert!((doubled - 1.0).abs() < 0.02, "{doubled}");
    }

    #[test]
    fn a_correction_boosting_the_bass_raises_the_bound_of_bass_and_a_lowpass_lowers_that_of_treble()
    {
        let flat = Arc::new(Profile::flat());
        let boosting = corrected_by(&flat, vec![1.0, 1.0]);
        let lowpassing = corrected_by(&flat, vec![0.5, 0.5]);

        let bass = boosting.bound(&tone_of(60.0, 0.4));
        let treble = lowpassing.bound(&tone_of(15_000.0, 0.4));
        let bass_left_alone = lowpassing.bound(&tone_of(60.0, 0.4));

        assert!(
            (0.0..0.3).contains(&(decibels_between(bass, 0.4) - 6.0)),
            "{bass}"
        );
        assert!(decibels_between(treble, 0.4) < -3.0, "{treble}");
        assert!(
            (0.0..0.3).contains(&decibels_between(bass_left_alone, 0.4)),
            "{bass_left_alone}"
        );
    }

    #[test]
    fn a_correction_whose_energy_comes_late_is_bounded_where_its_main_lobe_meets_the_music() {
        let flat = Arc::new(Profile::flat());
        let mut late = vec![0.0; 22_052];

        late[22_050] = 1.0;
        late[22_051] = 1.0;

        let gains = corrected_by(&flat, late);
        let bass = tone_of(60.0, 0.45);
        let treble = tone_of(5_000.0, 0.9);

        let moments: Vec<Heights> = bass.moments().chain(treble.moments()).collect();
        let apart = BandPeaks::of_moments(&moments);
        let treble_raised =
            2.0 * (std::f64::consts::PI * 5_000.0 / f64::from(SampleRate::HZ_44100.hz())).cos();

        let alone = gains.bound(&tone_of(1_000.0, 0.5));
        let bound = gains.bound(&apart);

        assert!(alone > 0.5 * 1.9 && alone < 0.5 * 2.0 * 1.05, "{alone}");

        let heard = (0.9 * treble_raised).max(0.45 * 2.0);

        assert!(bound >= heard * 0.99, "{bound} under {heard}");
        assert!(bound < heard * 1.05, "{bound} against {heard}");
    }

    #[test]
    fn a_quiet_band_beside_a_narrow_boost_carries_it_and_the_loud_band_pays_none_of_it() {
        let gains = gains_under(&bell(63.0, 8.0, 4.0));

        let bound = gains.bound(&tone_of(100.0, 0.8));

        assert!(bound >= 0.8 * 0.999, "{bound}");
        assert!(decibels_between(bound, 0.8) < 1.0, "{bound}");
    }

    fn alone_in_the_band_holding(hertz: f64, peak: f64) -> BandPeaks {
        let sounding = band_of(hertz);
        BandPeaks::at_once((0..BANDS).map(|band| if band == sounding { peak } else { 0.0 }))
    }

    #[test]
    fn a_lone_band_under_a_boost_on_it_is_bounded_at_least_at_its_boosted_peak() {
        let boost_db = 6.0;
        let raised = 10_f64.powf(boost_db / 20.0);
        let averaged = corrected_by(&bell(1_000.0, boost_db, 1.0), vec![1.0 / 24.0; 24]);

        for hertz in [100.0, 1_000.0, 5_000.0] {
            let boosted = gains_under(&bell(hertz, boost_db, 1.0));

            for peak in [0.5, 0.9] {
                let bound = boosted.bound(&alone_in_the_band_holding(hertz, peak));

                assert!(
                    bound >= peak * raised * 0.999,
                    "{bound} under {} at {hertz} Hz",
                    peak * raised
                );
            }
        }

        let turn = std::f64::consts::PI * 1_000.0 / f64::from(SampleRate::HZ_44100.hz());
        let averaged_at_the_boost = (24.0 * turn).sin() / (24.0 * turn.sin());
        let heard = averaged.bound(&alone_in_the_band_holding(1_000.0, 0.9));
        let truth = 0.9 * raised * averaged_at_the_boost;

        assert!(heard >= truth * 0.999, "{heard} under {truth}");
    }

    #[test]
    fn a_chain_that_spreads_the_bands_in_time_is_not_bounded_by_what_came_together() {
        let ordinary = [
            boosting(110.0, 6.0),
            bell(63.0, 8.0, 4.0),
            bell(9_000.0, 9.0, 6.0),
            bell(5_000.0, 9.0, 5.0),
        ];
        let turning = Arc::new(
            Profile::new(
                Preamp::NONE,
                (0..8)
                    .map(|step| {
                        Band::new(
                            BandKind::AllPass,
                            Frequency::from_hertz(80.0 * 2_f64.powi(step)).expect("in range"),
                            BandGain::FLAT,
                            Q::from_units(1.0).expect("in range"),
                        )
                    })
                    .collect(),
            )
            .expect("a profile in range"),
        );
        let mut seed = 0x5eed_u64;

        let burst: Vec<f64> = (0..2_000)
            .map(|at| {
                seed ^= seed << 13;
                seed ^= seed >> 7;
                seed ^= seed << 17;

                let white = seed as f64 / u64::MAX as f64 - 0.5;
                white * (-f64::from(at) / 700.0).exp()
            })
            .collect();
        let flat = Arc::new(Profile::flat());

        for profile in &ordinary {
            assert!(gains_under(profile).stays_together);
        }

        assert!(corrected_by(&flat, vec![1.0, 1.0]).stays_together);
        assert!(!gains_under(&turning).stays_together);
        assert!(!corrected_by(&flat, burst).stays_together);
        assert!(!gains_under(&two_narrow_all_passes()).stays_together);
    }

    fn two_narrow_all_passes() -> Arc<Profile> {
        let bands = [300.0, 3_000.0]
            .into_iter()
            .map(|hertz| {
                Band::new(
                    BandKind::AllPass,
                    Frequency::from_hertz(hertz).expect("in range"),
                    BandGain::FLAT,
                    Q::from_units(4.0).expect("in range"),
                )
            })
            .collect();
        Arc::new(Profile::new(Preamp::NONE, bands).expect("a profile in range"))
    }

    fn spread_read_a_level_at_a_time(
        soon: &Soon,
        levels: &[f64],
        spans: &[(f64, f64)],
        rate: SampleRate,
    ) -> Vec<Vec<f64>> {
        let longest = soon.taps.iter().map(Vec::len).max().unwrap_or(0).max(1);
        let size = (longest * ENVELOPE_BINS_A_TAP).next_power_of_two();
        let fft = FftPlanner::<f64>::new().plan_fft_forward(size);
        let half_bin = std::f64::consts::PI / size as f64;
        let bins_a_hertz = size as f64 / f64::from(rate.hz());
        let last_bin = size / 2;

        let ranges: Vec<(usize, usize)> = spans
            .iter()
            .map(|(from, to)| {
                let first = ((from * bins_a_hertz).round() as usize).min(last_bin);
                let last = ((to * bins_a_hertz).round() as usize).clamp(first, last_bin);
                (first, last)
            })
            .collect();
        let mut spread = vec![vec![0.0_f64; spans.len()]; levels.len()];

        for taps in &soon.taps {
            let mut heard = vec![Complex::new(0.0, 0.0); size];
            let mut turning = vec![Complex::new(0.0, 0.0); size];
            let mut bending = 0.0;

            for (into, tap) in taps.iter().enumerate() {
                let offset = (soon.from + into) as f64 - soon.centre as f64;
                let at = (soon.from + into + size - soon.centre % size) % size;

                heard[at] = Complex::new(*tap, 0.0);
                turning[at] = Complex::new(offset * tap, 0.0);
                bending += offset * offset * tap.abs();
            }

            fft.process(&mut heard);
            fft.process(&mut turning);

            let bent = half_bin * half_bin / 2.0 * bending;
            let margins: Vec<f64> = turning[..=last_bin]
                .iter()
                .map(|turned| half_bin * turned.norm() + bent)
                .collect();

            for (level, spread) in levels.iter().zip(&mut spread) {
                let apart: Vec<f64> = heard[..=last_bin]
                    .iter()
                    .zip(&margins)
                    .map(|(heard, margin)| (heard.re - level).hypot(heard.im) + margin)
                    .collect();

                for ((first, last), widest) in ranges.iter().zip(spread.iter_mut()) {
                    let here = apart[*first..=*last].iter().copied().fold(0.0, f64::max);

                    *widest = widest.max(here);
                }
            }
        }
        spread
    }

    fn spread_bits(spread: &[Vec<f64>]) -> Vec<Vec<u64>> {
        spread
            .iter()
            .map(|spans| spans.iter().map(|value| value.to_bits()).collect())
            .collect()
    }

    #[test]
    fn the_spread_is_bit_for_bit_the_one_read_a_level_at_a_time() {
        let rate = SampleRate::HZ_44100;
        let tones = Tones::across(rate);
        let reached = TILES_REACHED_EACH_WAY * (rate.hz() as usize / TILES_A_SECOND);
        let correction = Impulse::new(rate, vec![vec![1.0, 0.3, -0.2], vec![0.8, 0.0, 0.4]])
            .expect("an impulse");
        let chains = [
            Applied::from(boosting(110.0, 6.0)),
            Applied::from(bell(25.0, 12.0, 20.0)),
            Applied::from(two_narrow_all_passes()).corrected_by(Some(Arc::new(correction))),
        ];
        let levels: Vec<f64> = (0..LEVELS_AT_ONCE + 3)
            .map(|step| step as f64 * 0.15)
            .collect();

        for applied in &chains {
            let applied = applied.at_rate(rate);
            let lasting = applied.correction_frames(rate).expect("frames") + 2 * reached + 1;

            let soon = Soon::within(
                &applied.impulse_responses(lasting, rate).expect("responses"),
                reached,
            );

            assert_eq!(
                spread_bits(&soon.spread_over(&levels, tones.spans(), rate)),
                spread_bits(&spread_read_a_level_at_a_time(
                    &soon,
                    &levels,
                    tones.spans(),
                    rate,
                ))
            );
        }

        let spans = [(0.0, 500.0), (500.0, 5_000.0), (5_000.0, 22_050.0)];
        let extremes = [
            (
                Soon {
                    centre: 0,
                    from: 0,
                    taps: vec![vec![0.0; 16]],
                },
                vec![0.0, 1.0],
            ),
            (
                Soon {
                    centre: 1,
                    from: 0,
                    taps: vec![vec![1e-160, -2e-160, 0.5e-160]],
                },
                vec![0.0, 1e-160],
            ),
            (
                Soon {
                    centre: 1,
                    from: 0,
                    taps: vec![vec![1e160, -2e160, 0.5e160]],
                },
                vec![0.0, 1e160],
            ),
        ];

        for (soon, levels) in &extremes {
            assert_eq!(
                spread_bits(&soon.spread_over(levels, &spans, rate)),
                spread_bits(&spread_read_a_level_at_a_time(soon, levels, &spans, rate))
            );
        }

        assert!(extremes[0].0.spread_over(&[], &spans, rate).is_empty());
        assert_eq!(
            extremes[0].0.spread_over(&[0.0, 1.0], &[], rate),
            vec![Vec::new(), Vec::new()]
        );
    }

    fn transients_read_a_band_and_a_level_at_a_time(
        soon: &Soon,
        levels: &[f64],
        spans: &[(usize, usize)],
        rate: SampleRate,
    ) -> Vec<Vec<f64>> {
        let longest = soon.taps.iter().map(Vec::len).max().unwrap_or(0).max(1);
        let size = (longest * BANDED_BINS_A_TAP)
            .next_power_of_two()
            .max(BANDED_FRAMES_AT_LEAST);
        let mut planner = FftPlanner::<f64>::new();

        let forward = planner.plan_fft_forward(size);
        let inverse = planner.plan_fft_inverse(size);
        let hertz_a_bin = f64::from(rate.hz()) / size as f64;
        let last_bin = size / 2;

        let passed: Vec<Vec<f64>> = spans
            .iter()
            .map(|(from, to)| {
                (0..=last_bin)
                    .map(|bin| {
                        let hertz = bin as f64 * hertz_a_bin;
                        (passed_within(*to, hertz, rate) - passed_within(*from, hertz, rate))
                            .max(0.0)
                    })
                    .collect()
            })
            .collect();
        let banded = |spectrum: &[Complex<f64>], passed: &[f64]| -> Vec<f64> {
            let mut heard: Vec<Complex<f64>> = spectrum
                .iter()
                .enumerate()
                .map(|(bin, value)| value * passed[bin.min(size - bin)])
                .collect();

            inverse.process(&mut heard);
            heard.iter().map(|value| value.re / size as f64).collect()
        };
        let unit = vec![Complex::new(1.0, 0.0); size];

        let alone: Vec<(Vec<f64>, f64)> = passed
            .iter()
            .map(|passed| {
                let alone = banded(&unit, passed);
                let swung: f64 = alone.iter().map(|tap| tap.abs()).sum();
                let steady = passed.iter().copied().fold(0.0, f64::max);

                let own = if steady > 0.0 { swung / steady } else { 1.0 };
                (alone, own)
            })
            .collect();
        let mut transients = vec![vec![1.0_f64; spans.len()]; levels.len()];

        for taps in &soon.taps {
            let mut heard = vec![Complex::new(0.0, 0.0); size];

            for (into, tap) in taps.iter().enumerate() {
                heard[(soon.from + into + size - soon.centre % size) % size] =
                    Complex::new(*tap, 0.0);
            }

            forward.process(&mut heard);

            for (span, (passed, (alone, own))) in passed.iter().zip(&alone).enumerate() {
                let through = banded(&heard, passed);

                for (level, transients) in levels.iter().zip(&mut transients) {
                    let steady = heard[..=last_bin]
                        .iter()
                        .zip(passed)
                        .map(|(heard, passed)| (heard.re - level).hypot(heard.im) * passed)
                        .fold(0.0, f64::max);

                    if steady <= 0.0 {
                        continue;
                    }

                    let swung: f64 = through
                        .iter()
                        .zip(alone)
                        .map(|(through, alone)| (through - level * alone).abs())
                        .sum();

                    transients[span] = transients[span].max(swung / steady / own);
                }
            }
        }
        transients
    }

    #[test]
    fn the_transient_factors_are_bit_for_bit_the_ones_read_a_band_and_a_level_at_a_time() {
        let rate = SampleRate::HZ_44100;
        let correction = Impulse::new(rate, vec![vec![1.0, 0.3, -0.2], vec![0.8, 0.0, 0.4]])
            .expect("an impulse");

        let applied = Applied::from(two_narrow_all_passes())
            .corrected_by(Some(Arc::new(correction)))
            .at_rate(rate);
        let reached = TILES_REACHED_EACH_WAY * (rate.hz() as usize / TILES_A_SECOND);

        let lasting = applied.correction_frames(rate).expect("frames") + 2 * reached + 1;
        let soon = Soon::within(
            &applied.impulse_responses(lasting, rate).expect("responses"),
            reached,
        );
        let nodes: Vec<(usize, usize)> = TREE.iter().map(|node| (node.from, node.to)).collect();
        let groups: Vec<(usize, usize)> = GROUP_EDGES
            .windows(2)
            .map(|edges| (edges[0], edges[1]))
            .collect();
        let levels: Vec<f64> = (0..LEVELS_AT_ONCE + 3)
            .map(|step| step as f64 * 0.15)
            .collect();

        assert_eq!(soon.taps.len(), 2);
        assert_eq!(
            soon.transients_over(&levels, &nodes, rate),
            transients_read_a_band_and_a_level_at_a_time(&soon, &levels, &nodes, rate)
        );
        assert_eq!(
            soon.transients_over(&[0.0], &groups, rate),
            transients_read_a_band_and_a_level_at_a_time(&soon, &[0.0], &groups, rate)
        );
    }

    #[test]
    fn a_node_is_priced_at_its_own_transient_gain_only_where_what_came_together_is_refused() {
        let ordinary = gains_under(&bell(5_000.0, 9.0, 5.0));
        let turned = gains_under(&two_narrow_all_passes());

        let loudest_beside_the_whole = |gains: &BandGains| {
            gains
                .anchors
                .iter()
                .flat_map(|anchor| anchor.transients.iter().skip(WHOLE + 1).copied())
                .fold(0.0, f64::max)
        };

        assert_eq!(loudest_beside_the_whole(&ordinary), 1.0);
        assert!(loudest_beside_the_whole(&turned) > 1.5);
        assert!(
            turned
                .anchors
                .iter()
                .flat_map(|anchor| &anchor.transients)
                .all(|transient| *transient >= 1.0)
        );
    }

    #[test]
    fn the_solved_bound_never_passes_the_partition_and_never_falls_under_a_tone_its_peaks_allow() {
        let profiles = [
            boosting(110.0, 6.0),
            bell(63.0, 8.0, 4.0),
            bell(25.0, 12.0, 20.0),
            bell(3_000.0, -9.0, 0.7),
        ];
        let songs = [
            tone_of(110.0, 0.5),
            tone_of(5_000.0, 0.9),
            BandPeaks::at_once((0..BANDS).map(|band| 0.1 + 0.02 * band as f64)),
        ];

        for profile in &profiles {
            let gains = gains_under(profile);

            for song in &songs {
                for heights in song.moments() {
                    let partitioned = gains.partitioned(&heights);
                    let solved = gains.solved(&heights, None, partitioned, 0.0);
                    let alone = gains
                        .anchors
                        .iter()
                        .map(|anchor| {
                            anchor.level.abs() * heights[WHOLE]
                                + Solving::over(&gains.tones, &prices_of(&heights, None))
                                    .heard_alone(&anchor.apart, &anchor.transients)
                        })
                        .fold(f64::INFINITY, f64::min);

                    assert!(solved <= partitioned, "{solved} over {partitioned}");
                    assert!(
                        solved == partitioned || solved >= alone * 0.999,
                        "{solved} under {alone}"
                    );
                }
            }
        }
    }
}
