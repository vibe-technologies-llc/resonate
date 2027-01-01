use std::{
    f64::consts::{PI, TAU},
    ops::Range,
    sync::Arc,
};

use parking_lot::Mutex;
use rayon::iter::{IntoParallelIterator, ParallelIterator};
use rustfft::{Fft, FftPlanner, num_complex::Complex};

use crate::crew::Noting;

pub(crate) const SIXTEEN_BIT_STEPS: f32 = 32_768.0;
const SILENT_COEFFICIENT_UP_TO: f32 = 1.0 / 4_096.0;
pub(crate) const QUARTER_OCTAVE_STEPS: f64 = 4.0;

const SEARCHES: usize = 4;
const SEARCHED_EVERY_SECONDS: u64 = 2;
const TRIED_FOR_EACH_SEARCH_AT_MOST: usize = 2;
const BUSY_SHARE: f64 = 0.2;
const CANDIDATES: usize = 4;

const MANTISSA_BITS: u32 = 11;
const MANTISSA_SHIFT: u32 = f32::MANTISSA_DIGITS - 1 - MANTISSA_BITS;
const MANTISSA_BINS: usize = 1 << MANTISSA_BITS;
const EXPONENTS: usize = 256;
const EXPONENT_BIAS: i32 = 127;
const COEFFICIENTS_READ_AT_ONCE: usize = 128;

const AAC_HOP: usize = 1_024;
const AAC_FROM_HZ: f32 = 4_000.0;
const AAC_TO_HZ: f32 = 16_000.0;
const HIGHEST_AAC_RATE: u32 = 96_000;
const LOWEST_DUAL_RATE_AAC: u32 = 32_000;
const HIGHEST_DUAL_RATE_AAC: u32 = 48_000;
const HALF_AAC_FROM_HZ: f32 = 2_000.0;
const HALF_AAC_TO_HZ: f32 = 10_000.0;
const HALFBAND_FLAT_TO: f32 = 0.85;
const HALFBAND_PAIRS: usize = 20;
const HALFBAND_RADIUS: usize = 2 * HALFBAND_PAIRS - 1;
const HALFBAND_BETA: f64 = 9.5;
const KAISER_BESSEL_ALPHA: f64 = 4.0;
const SHORT_KAISER_BESSEL_ALPHA: f64 = 6.0;
const AAC_SHORT_HOP: usize = 128;
const AAC_SHORTS: usize = 8;
const AAC_SHORTS_START: usize = 448;
const AAC_FLAT_END: usize = 1_472;
const LONG_SCALE_FACTOR_BANDS: [usize; 50] = [
    0, 4, 8, 12, 16, 20, 24, 28, 32, 36, 40, 48, 56, 64, 72, 80, 88, 96, 108, 120, 132, 144, 160,
    176, 196, 216, 240, 264, 292, 320, 352, 384, 416, 448, 480, 512, 544, 576, 608, 640, 672, 704,
    736, 768, 800, 832, 864, 896, 928, 1_024,
];
const SHORT_SCALE_FACTOR_BANDS: [usize; 15] =
    [0, 4, 8, 12, 16, 20, 28, 36, 44, 56, 68, 80, 96, 112, 128];
const HALF_LONG_SCALE_FACTOR_BANDS: [usize; 48] = [
    0, 4, 8, 12, 16, 20, 24, 28, 32, 36, 40, 44, 52, 60, 68, 76, 84, 92, 100, 108, 116, 124, 136,
    148, 160, 172, 188, 204, 220, 240, 260, 284, 308, 336, 364, 396, 432, 468, 508, 552, 600, 652,
    704, 768, 832, 896, 960, 1_024,
];
const HALF_SHORT_SCALE_FACTOR_BANDS: [usize; 16] = [
    0, 4, 8, 12, 16, 20, 24, 28, 36, 44, 52, 64, 76, 92, 108, 128,
];
const SIXTEEN_LONG_SCALE_FACTOR_BANDS: [usize; 44] = [
    0, 8, 16, 24, 32, 40, 48, 56, 64, 72, 80, 88, 100, 112, 124, 136, 148, 160, 172, 184, 196, 212,
    228, 244, 260, 280, 300, 320, 344, 368, 396, 424, 456, 492, 532, 572, 616, 664, 716, 772, 832,
    896, 960, 1_024,
];
const SIXTEEN_SHORT_SCALE_FACTOR_BANDS: [usize; 16] = [
    0, 4, 8, 12, 16, 20, 24, 28, 32, 40, 48, 60, 72, 88, 108, 128,
];
const SCALE_FACTOR_BAND_WEIGHT: f32 = 4.0;

const VORBIS_LONG_HOP: usize = 1_024;
const VORBIS_SHORT_HOP: usize = 128;
const VORBIS_FROM_HZ: f32 = 4_000.0;
const VORBIS_TO_HZ: f32 = 16_000.0;
const HIGHEST_VORBIS_RATE: u32 = 48_000;
const VORBIS_FLOOR_OCTAVES_A_STEP: f64 = 0.090_833_967_8;
const VORBIS_TURNS_A_FLOOR_STEP: f64 = 2.0;

#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq)]
pub enum Coding {
    Aac,
    Mp3,
    Mp2,
    Vorbis,
    Opus,
}

impl Coding {
    pub const ALL: [Self; 5] = [Self::Aac, Self::Mp3, Self::Mp2, Self::Vorbis, Self::Opus];

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Aac => "AAC",
            Self::Mp3 => "MP3",
            Self::Mp2 => "MP2",
            Self::Vorbis => "Vorbis",
            Self::Opus => "Opus",
        }
    }
}

#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq)]
pub enum Tell {
    QuantiserSteps,
    IntensityStereo,
}

impl Tell {
    pub const ALL: [Self; 2] = [Self::QuantiserSteps, Self::IntensityStereo];

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::QuantiserSteps => "quantiser steps",
            Self::IntensityStereo => "intensity stereo",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Steps {
    pub coding: Coding,
    pub tell: Tell,
    pub rate: u32,
    pub lattice: f32,
    pub control: f32,
    pub coefficients: u64,
}

#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Tally {
    sum: Complex<f64>,
    banded: Complex<f64>,
    count: u64,
    mass: f64,
    spread: f64,
}

impl Tally {
    pub(crate) fn counted(on: u64, count: u64) -> Self {
        Self {
            sum: Complex::new(on as f64, 0.0),
            banded: Complex::default(),
            count,
            mass: count as f64,
            spread: count as f64,
        }
    }

    pub(crate) fn weighed(phase: Complex<f32>, weight: f32) -> Self {
        Self {
            sum: Complex::new(f64::from(phase.re), f64::from(phase.im)),
            banded: Complex::default(),
            count: u64::from(weight > 0.0),
            mass: f64::from(weight),
            spread: f64::from(weight * weight),
        }
    }

    fn banded(phase: Complex<f32>, weight: f32) -> Self {
        Self {
            sum: Complex::default(),
            banded: Complex::new(f64::from(phase.re), f64::from(phase.im)),
            ..Self::weighed(phase, weight)
        }
    }

    fn reach(self) -> f64 {
        self.sum.norm() + self.banded.norm()
    }

    pub(crate) fn add(&mut self, other: Self) {
        self.sum += other.sum;
        self.banded += other.banded;
        self.count += other.count;
        self.mass += other.mass;
        self.spread += other.spread;
    }

    fn effective(self) -> u64 {
        if self.spread <= 0.0 {
            0
        } else {
            (self.mass * self.mass / self.spread) as u64
        }
    }

    fn resultant(self) -> f64 {
        if self.mass <= 0.0 {
            0.0
        } else {
            self.reach() / self.mass
        }
    }

    pub(crate) fn rayleigh(self) -> f64 {
        if self.spread <= 0.0 {
            0.0
        } else {
            self.reach() * self.reach() / self.spread
        }
    }
}

#[derive(Clone, Copy)]
pub(crate) struct Ramp {
    pub(crate) unit: f32,
    pub(crate) from: f32,
    pub(crate) to: f32,
}

pub(crate) const STEPS_RAMP: Ramp = Ramp {
    unit: 1.0,
    from: 3.0,
    to: 7.0,
};

#[derive(Clone)]
pub(crate) struct Phases {
    mantissas: Box<[Complex<f32>; MANTISSA_BINS]>,
    exponents: Box<[Complex<f32>; EXPONENTS]>,
    from: f32,
    to: f32,
}

impl Phases {
    pub(crate) fn new(steps_an_octave: f64, ramp: Ramp) -> Self {
        let mantissas = Box::new(std::array::from_fn(|bin| {
            let mantissa = 1.0 + (bin as f64 + 0.5) / MANTISSA_BINS as f64;
            turned(1.0, TAU * steps_an_octave * mantissa.log2())
        }));
        let exponents = Box::new(std::array::from_fn(|exponent| {
            let octave = f64::from(exponent as i32 - EXPONENT_BIAS);
            turned(1.0, TAU * (steps_an_octave * octave).fract())
        }));
        let shift = ramp.unit.log2();
        Self {
            mantissas,
            exponents,
            from: ramp.from + shift,
            to: ramp.to + shift,
        }
    }

    fn of(&self, coefficient: f32) -> (Complex<f32>, u32, f32) {
        let magnitude = coefficient.abs();
        let counted = u32::from(magnitude > SILENT_COEFFICIENT_UP_TO);
        let bits = magnitude.to_bits();
        let bin = (bits >> MANTISSA_SHIFT) as usize & (MANTISSA_BINS - 1);
        let exponent = (bits >> (f32::MANTISSA_DIGITS - 1)) as usize & (EXPONENTS - 1);

        let x = (exponent as i32 - EXPONENT_BIAS) as f32 + (bits & 0x7f_ffff) as f32 / 8_388_608.0;
        let t = ((x - self.from) / (self.to - self.from)).clamp(0.0, 1.0);
        let weight = t * t * (3.0 - 2.0 * t) * counted as f32;
        (
            self.mantissas[bin] * self.exponents[exponent] * weight,
            counted,
            weight,
        )
    }
}

#[derive(Clone, Copy, Default)]
struct Summing {
    re: f32,
    im: f32,
    mass: f32,
    spread: f32,
    count: u32,
}

struct Reads {
    weights: [f32; COEFFICIENTS_READ_AT_ONCE],
    bins: [u32; COEFFICIENTS_READ_AT_ONCE],
    exponents: [u32; COEFFICIENTS_READ_AT_ONCE],
    weighing: [u32; COEFFICIENTS_READ_AT_ONCE],
}

impl Reads {
    const fn new() -> Self {
        Self {
            weights: [0.0; COEFFICIENTS_READ_AT_ONCE],
            bins: [0; COEFFICIENTS_READ_AT_ONCE],
            exponents: [0; COEFFICIENTS_READ_AT_ONCE],
            weighing: [0; COEFFICIENTS_READ_AT_ONCE],
        }
    }
}

impl Phases {
    fn sum_into(&self, coefficients: &[f32], reads: &mut Reads, summing: &mut Summing) {
        let read = coefficients.len();
        let across = self.to - self.from;
        let mut counted = 0_u32;

        for (((weight, bin), exponent), coefficient) in reads.weights[..read]
            .iter_mut()
            .zip(&mut reads.bins[..read])
            .zip(&mut reads.exponents[..read])
            .zip(coefficients)
        {
            let magnitude = coefficient.abs();
            let heard = u32::from(magnitude > SILENT_COEFFICIENT_UP_TO);
            let bits = magnitude.to_bits();
            let raised = (bits >> (f32::MANTISSA_DIGITS - 1)) & (EXPONENTS as u32 - 1);

            let x = (raised as i32).wrapping_sub(EXPONENT_BIAS) as f32
                + (bits & 0x7f_ffff) as f32 / 8_388_608.0;
            let t = (x - self.from) / across;
            let t = if t > 0.0 { t } else { 0.0 };
            let t = if t < 1.0 { t } else { 1.0 };

            *weight = t * t * (3.0 - 2.0 * t) * heard as f32;
            *bin = (bits >> MANTISSA_SHIFT) & (MANTISSA_BINS as u32 - 1);
            *exponent = raised;
            counted = counted.wrapping_add(heard);
        }

        let mut weighing = 0_usize;

        for (nth, weight) in reads.weights[..read].iter().enumerate() {
            reads.weighing[weighing] = nth as u32;
            weighing = weighing.wrapping_add(usize::from(*weight > 0.0));
        }

        let Summing {
            mut re,
            mut im,
            mut mass,
            mut spread,
            count,
        } = *summing;

        for nth in &reads.weighing[..weighing] {
            let nth = *nth as usize & (COEFFICIENTS_READ_AT_ONCE - 1);
            let weight = reads.weights[nth];
            let mantissa = self.mantissas[reads.bins[nth] as usize & (MANTISSA_BINS - 1)];
            let raised = self.exponents[reads.exponents[nth] as usize & (EXPONENTS - 1)];

            re += (mantissa.re * raised.re - mantissa.im * raised.im) * weight;
            im += (mantissa.re * raised.im + mantissa.im * raised.re) * weight;
            mass += weight;
            spread += weight * weight;
        }

        *summing = Summing {
            re,
            im,
            mass,
            spread,
            count: count + counted,
        };
    }
}

pub(crate) fn phased(
    phases: &Phases,
    lines: Range<usize>,
    left: &[f32],
    right: Option<&[f32]>,
    mid_and_side: bool,
) -> Tally {
    let mut summing = Summing::default();
    let mut reads = Reads::new();
    let left = &left[lines.clone()];

    match right.map(|right| &right[lines]) {
        None => {
            for piece in left.chunks(COEFFICIENTS_READ_AT_ONCE) {
                phases.sum_into(piece, &mut reads, &mut summing);
            }
        }

        Some(right) if mid_and_side => {
            const LANES: usize = 4;

            let mut woven = [0.0_f32; COEFFICIENTS_READ_AT_ONCE];

            for (left, right) in left
                .chunks(COEFFICIENTS_READ_AT_ONCE / LANES)
                .zip(right.chunks(COEFFICIENTS_READ_AT_ONCE / LANES))
            {
                for ((into, one), other) in woven
                    .as_chunks_mut::<LANES>()
                    .0
                    .iter_mut()
                    .zip(left)
                    .zip(right)
                {
                    *into = [*one, *other, (one + other) / 2.0, (one - other) / 2.0];
                }

                phases.sum_into(&woven[..left.len() * LANES], &mut reads, &mut summing);
            }
        }

        Some(right) => {
            const LANES: usize = 2;

            let mut woven = [0.0_f32; COEFFICIENTS_READ_AT_ONCE];

            for (left, right) in left
                .chunks(COEFFICIENTS_READ_AT_ONCE / LANES)
                .zip(right.chunks(COEFFICIENTS_READ_AT_ONCE / LANES))
            {
                for ((into, one), other) in woven
                    .as_chunks_mut::<LANES>()
                    .0
                    .iter_mut()
                    .zip(left)
                    .zip(right)
                {
                    *into = [*one, *other];
                }

                phases.sum_into(&woven[..left.len() * LANES], &mut reads, &mut summing);
            }
        }
    }
    Tally {
        sum: Complex::new(f64::from(summing.re), f64::from(summing.im)),
        banded: Complex::default(),
        count: u64::from(summing.count),
        mass: f64::from(summing.mass),
        spread: f64::from(summing.spread),
    }
}

pub(crate) fn turned(size: f64, angle: f64) -> Complex<f32> {
    let turn = Complex::from_polar(size, angle);
    Complex::new(turn.re as f32, turn.im as f32)
}

#[derive(Clone)]
pub(crate) struct Band {
    pub(crate) first: usize,
    pub(crate) past: usize,
}

impl Band {
    pub(crate) fn of(rate: u32, lines: usize, from_hz: f32, to_hz: f32) -> Self {
        let nyquist = rate as f32 / 2.0;
        let line_hz = nyquist / lines as f32;
        Self {
            first: (from_hz / line_hz) as usize,
            past: ((to_hz.min(nyquist) / line_hz) as usize).min(lines),
        }
    }

    fn is_empty(&self) -> bool {
        self.first >= self.past
    }

    fn width(&self) -> usize {
        self.past - self.first
    }
}

#[derive(Clone, Copy)]
pub(crate) struct Taking {
    pub(crate) lane: usize,
    pub(crate) at: u64,
    pub(crate) shape: usize,
    pub(crate) kind: usize,
}

pub(crate) trait Grid: Clone + Send + Sync {
    const CODING: Coding;
    const RESIDUES_SHARING_POSITIONS_EVERY: usize = 1;
    const TELL: Tell = Tell::QuantiserSteps;
    const HOP: usize;
    const RESIDUES: usize;
    const SPAN: usize;
    const LINES: usize;
    const SHAPES: usize;
    const KINDS: usize = 1;
    const CONTROL_SHIFT: usize;
    const FRAMES_A_SEARCH: usize;
    const CONFIRMED_FRAMES: usize;
    const MID_AND_SIDE: bool;
    const UNDOES: bool = false;
    const PAIRED_ONLY: bool = false;

    fn band(rate: u32) -> Option<Band>;

    fn new(rate: u32, band: &Band) -> Self;

    fn tally(&self, lines: Range<usize>, left: &[f32], right: Option<&[f32]>) -> Tally;

    fn coefficients(
        &mut self,
        lane: usize,
        samples: &[f32],
        at: u64,
        shape: usize,
        into: &mut [f32],
    );

    fn frame(
        &mut self,
        taking: Taking,
        samples: &[f32],
        band: &Band,
        into: &mut [f32],
    ) -> Range<usize> {
        self.coefficients(taking.lane, samples, taking.at, taking.shape, into);
        band.first..band.past
    }

    fn forget(&mut self) {}

    fn searched(_: usize) -> bool {
        true
    }

    fn undone(&mut self, _: u64, _: &[&[f32]]) -> Option<Tally> {
        None
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Pass {
    Searching,
    Confirming,
    Undoing,
}

#[derive(Clone, Copy, Debug)]
struct Candidate {
    shape: usize,
    residue: usize,
}

enum Stage {
    Searching {
        next: u64,
        taken: usize,
        tried: usize,
        tallies: Vec<Tally>,
    },
    Confirming {
        from: u64,
        candidates: Vec<Candidate>,
    },
    Done(Option<Steps>),
}

#[derive(Clone)]
struct Reader<G> {
    grid: G,
    left: Vec<f32>,
    right: Vec<f32>,
}

#[derive(Clone, Copy)]
struct Heard<'a> {
    held: &'a [Vec<f32>; 2],
    held_from: u64,
    paired: bool,
    band: &'a Band,
}

impl<G: Grid> Reader<G> {
    fn new(grid: G) -> Self {
        Self {
            grid,
            left: vec![0.0; G::LINES],
            right: vec![0.0; G::LINES],
        }
    }

    fn tally_frame(&mut self, heard: Heard<'_>, start: usize, shape: usize, pass: Pass) -> Tally {
        let mut chosen = Tally::default();
        let mut chosen_strength = -1.0_f64;

        if pass == Pass::Undoing {
            let at = heard.held_from + start as u64;
            let lanes: Vec<&[f32]> = heard.held[..usize::from(heard.paired) + 1]
                .iter()
                .map(|lane| &lane[start..start + G::SPAN])
                .collect();

            if let Some(tally) = self.grid.undone(at, &lanes) {
                chosen_strength = tally.rayleigh();
                chosen = tally;
            }
        }

        let searching = pass == Pass::Searching;

        for kind in (0..G::KINDS).filter(|kind| !searching || G::searched(*kind)) {
            let tally = self.tally_kind(heard, start, shape, kind);
            let strength = tally.rayleigh();

            if strength > chosen_strength {
                chosen_strength = strength;
                chosen = tally;
            }
        }
        chosen
    }

    fn tally_kind(&mut self, heard: Heard<'_>, start: usize, shape: usize, kind: usize) -> Tally {
        let at = heard.held_from + start as u64;
        let taking = Taking {
            lane: 0,
            at,
            shape,
            kind,
        };
        let lines = self.grid.frame(
            taking,
            &heard.held[0][start..start + G::SPAN],
            heard.band,
            &mut self.left,
        );

        if heard.paired {
            self.grid.frame(
                Taking { lane: 1, ..taking },
                &heard.held[1][start..start + G::SPAN],
                heard.band,
                &mut self.right,
            );
        }

        let right = heard.paired.then_some(self.right.as_slice());
        self.grid.tally(lines, &self.left, right)
    }

    fn tally_run(
        &mut self,
        heard: Heard<'_>,
        start: usize,
        frames: usize,
        shape: usize,
        pass: Pass,
    ) -> Tally {
        let mut tally = Tally::default();

        for frame in 0..frames {
            tally.add(self.tally_frame(heard, start + frame * G::HOP, shape, pass));
        }
        tally
    }
}

struct Lent<'a, G> {
    reader: Option<Reader<G>>,
    shelf: &'a Mutex<Vec<Reader<G>>>,
}

impl<G> Drop for Lent<'_, G> {
    fn drop(&mut self) {
        if let Some(reader) = self.reader.take() {
            self.shelf.lock().push(reader);
        }
    }
}

struct Readers<G> {
    first: Option<Reader<G>>,
    shelf: Mutex<Vec<Reader<G>>>,
}

impl<G: Grid> Readers<G> {
    fn of(grid: Option<G>) -> Self {
        Self {
            first: grid.map(Reader::new),
            shelf: Mutex::new(Vec::new()),
        }
    }

    fn lend(&self) -> Option<Lent<'_, G>> {
        let shelved = self.shelf.lock().pop();
        let reader = shelved.or_else(|| self.first.clone())?;
        Some(Lent {
            reader: Some(reader),
            shelf: &self.shelf,
        })
    }

    fn read_each<T, F>(&mut self, count: usize, read: F) -> Vec<Option<T>>
    where
        T: Send,
        F: Fn(&mut Reader<G>, usize) -> T + Sync,
    {
        if rayon::current_thread_index().is_none() {
            let Some(reader) = self.first.as_mut() else {
                return (0..count).map(|_| None).collect();
            };

            return (0..count).map(|nth| Some(read(reader, nth))).collect();
        }

        let readers = &*self;
        (0..count)
            .into_par_iter()
            .map_init(
                || readers.lend(),
                |lent, nth| {
                    lent.as_mut()
                        .and_then(|lent| lent.reader.as_mut())
                        .map(|reader| read(reader, nth))
                },
            )
            .collect()
    }

    fn forget(&mut self) {
        if let Some(reader) = self.first.as_mut() {
            reader.grid.forget();
        }

        self.shelf.get_mut().clear();
    }
}

pub(crate) struct Stepping<G: Grid> {
    searches: usize,
    rate: u32,
    channels: usize,
    paired: bool,
    band: Band,
    every: u64,
    held: [Vec<f32>; 2],
    held_from: u64,
    reached: u64,
    readers: Readers<G>,
    stage: Stage,
}

impl<G: Grid> Noting for Stepping<G> {
    fn note(&mut self, interleaved: &[f32]) {
        Self::note(self, interleaved);
    }
}

impl<G: Grid> Stepping<G> {
    pub(crate) fn new(rate: u32, channels: usize) -> Self {
        Self::searching(rate, channels, SEARCHES)
    }

    pub(crate) fn searching(rate: u32, channels: usize, searches: usize) -> Self {
        let band = G::band(rate)
            .filter(|band| !band.is_empty() && channels > usize::from(G::PAIRED_ONLY))
            .unwrap_or(Band { first: 0, past: 0 });
        let weighable = !band.is_empty();
        let hop = G::HOP as u64;
        let every = (u64::from(rate) * SEARCHED_EVERY_SECONDS).div_ceil(hop) * hop;

        let grid = weighable.then(|| G::new(rate, &band));
        Self {
            searches,
            rate,
            channels,
            paired: channels > 1,
            band,
            every,
            held: [Vec::new(), Vec::new()],
            held_from: 0,
            reached: 0,
            readers: Readers::of(grid),
            stage: if weighable {
                Stage::Searching {
                    next: every,
                    taken: 0,
                    tried: 0,
                    tallies: vec![Tally::default(); G::SHAPES * G::RESIDUES],
                }
            } else {
                Stage::Done(None)
            },
        }
    }

    pub(crate) fn unweighed() -> Self {
        Self::new(0, 0)
    }

    pub(crate) fn is_done(&self) -> bool {
        matches!(self.stage, Stage::Done(_))
    }

    pub(crate) fn note(&mut self, interleaved: &[f32]) {
        if self.is_done() {
            return;
        }

        for frame in interleaved.chunks_exact(self.channels) {
            self.held[0].push(frame[0] * SIXTEEN_BIT_STEPS);

            if self.paired {
                self.held[1].push(frame[1] * SIXTEEN_BIT_STEPS);
            }
        }

        self.reached += (interleaved.len() / self.channels) as u64;
        self.advance();
    }

    const fn searched_through() -> u64 {
        (G::RESIDUES + (G::FRAMES_A_SEARCH - 1) * G::HOP + G::SPAN) as u64
    }

    const fn confirmed_through() -> u64 {
        (G::RESIDUES + G::CONTROL_SHIFT + (G::CONFIRMED_FRAMES - 1) * G::HOP + G::SPAN) as u64
    }

    fn advance(&mut self) {
        loop {
            match &self.stage {
                Stage::Searching { next, .. } => {
                    let next = *next;

                    self.forget_before(next);

                    if self.reached < next + Self::searched_through() {
                        return;
                    }

                    self.search_at(next);
                }

                Stage::Confirming { from, .. } => {
                    let from = *from;

                    self.forget_before(from);

                    if self.reached < from + Self::confirmed_through() {
                        return;
                    }

                    self.confirm();
                }

                Stage::Done(_) => {
                    self.held = [Vec::new(), Vec::new()];
                    self.readers = Readers::of(None);
                    return;
                }
            }
        }
    }

    fn forget_before(&mut self, position: u64) {
        let gone = position.saturating_sub(self.held_from) as usize;
        let gone = gone.min(self.held[0].len());

        for lane in &mut self.held {
            lane.drain(..gone.min(lane.len()));
        }

        self.held_from += gone as u64;
    }

    fn lanes(&self) -> usize {
        match (self.paired, G::MID_AND_SIDE) {
            (false, _) => 1,
            (true, _) if G::PAIRED_ONLY => 1,
            (true, false) => 2,
            (true, true) => 4,
        }
    }

    fn search_at(&mut self, next: u64) {
        let start = (next - self.held_from) as usize;
        let heard = Heard {
            held: &self.held,
            held_from: self.held_from,
            paired: self.paired,
            band: &self.band,
        };
        let classes = G::RESIDUES.min(G::RESIDUES_SHARING_POSITIONS_EVERY);

        let read = self.readers.read_each(G::SHAPES * classes, |reader, task| {
            let shape = task / classes;
            let class = task % classes;
            (class..G::RESIDUES)
                .step_by(classes)
                .map(|residue| {
                    let tally = reader.tally_run(
                        heard,
                        start + residue,
                        G::FRAMES_A_SEARCH,
                        shape,
                        Pass::Searching,
                    );
                    (shape * G::RESIDUES + residue, tally)
                })
                .collect::<Vec<_>>()
        });

        self.readers.forget();

        let mut found = vec![Tally::default(); G::SHAPES * G::RESIDUES];

        for (at, tally) in read.into_iter().flatten().flatten() {
            found[at] = tally;
        }

        let coefficients: u64 = found.iter().map(|tally| tally.count).sum();
        let offered = (found.len() * G::FRAMES_A_SEARCH * self.band.width() * self.lanes()) as f64;

        let busy = coefficients as f64 / offered >= BUSY_SHARE;

        let resume_at = next + Self::searched_through();
        let searches = self.searches;
        let Stage::Searching {
            next,
            taken,
            tried,
            tallies,
        } = &mut self.stage
        else {
            return;
        };

        *tried += 1;

        if busy {
            *taken += 1;

            for (held, more) in tallies.iter_mut().zip(&found) {
                held.add(*more);
            }
        }

        *next += self.every;

        if *taken >= searches || *tried >= TRIED_FOR_EACH_SEARCH_AT_MOST * searches {
            let chosen = (*taken > 0).then(|| chosen_from::<G>(tallies));
            let hop = G::HOP as u64;

            self.stage = match chosen {
                Some(candidates) => Stage::Confirming {
                    from: resume_at.div_ceil(hop) * hop,
                    candidates,
                },
                None => Stage::Done(None),
            };
        }
    }

    fn confirm(&mut self) {
        let Stage::Confirming { from, candidates } = &self.stage else {
            return;
        };
        let start = (*from - self.held_from) as usize;
        let candidates = candidates.clone();
        let room = self.held[0].len().saturating_sub(start);
        let frames = room
            .checked_sub(G::RESIDUES + G::CONTROL_SHIFT + G::SPAN)
            .map_or(0, |left| left / G::HOP + 1)
            .min(G::CONFIRMED_FRAMES);

        let best = self
            .measured(start, frames, &candidates, Pass::Confirming)
            .into_iter()
            .zip(&candidates)
            .max_by(|one, other| one.0.lattice.total_cmp(&other.0.lattice));
        let steps = best
            .map(|(confirmed, candidate)| {
                if G::UNDOES {
                    let undone = self.measured(
                        start,
                        frames,
                        std::slice::from_ref(candidate),
                        Pass::Undoing,
                    );

                    if let Some(undone) = undone.first()
                        && undone.lattice > confirmed.lattice
                    {
                        return *undone;
                    }
                }
                confirmed
            })
            .filter(|steps| steps.coefficients > 0);

        self.stage = Stage::Done(steps);
    }

    fn measured(
        &mut self,
        start: usize,
        frames: usize,
        candidates: &[Candidate],
        pass: Pass,
    ) -> Vec<Steps> {
        let heard = Heard {
            held: &self.held,
            held_from: self.held_from,
            paired: self.paired,
            band: &self.band,
        };
        let shifts = [0, G::CONTROL_SHIFT];

        let runs = self
            .readers
            .read_each(candidates.len() * shifts.len(), |reader, run| {
                let candidate = candidates[run / shifts.len()];
                let tally = reader.tally_run(
                    heard,
                    start + candidate.residue + shifts[run % shifts.len()],
                    frames,
                    candidate.shape,
                    pass,
                );

                reader.grid.forget();
                tally
            });

        self.readers.forget();
        runs.chunks_exact(shifts.len())
            .map(|pair| {
                let lattice = pair[0].unwrap_or_default();
                let control = pair[1].unwrap_or_default();
                Steps {
                    coding: G::CODING,
                    tell: G::TELL,
                    rate: self.rate,
                    lattice: lattice.resultant() as f32,
                    control: control.resultant() as f32,
                    coefficients: lattice.effective(),
                }
            })
            .collect()
    }

    pub(crate) fn finished(mut self) -> Option<Steps> {
        if matches!(self.stage, Stage::Confirming { .. }) {
            self.confirm();
        }
        match self.stage {
            Stage::Done(steps) => steps,
            Stage::Searching { .. } | Stage::Confirming { .. } => None,
        }
    }
}

fn chosen_from<G: Grid>(tallies: &[Tally]) -> Vec<Candidate> {
    let mut ranked: Vec<(usize, f64)> = tallies
        .iter()
        .map(|tally| tally.rayleigh())
        .enumerate()
        .collect();

    ranked.sort_by(|one, other| other.1.total_cmp(&one.1));
    ranked
        .into_iter()
        .take(CANDIDATES)
        .map(|(at, _)| Candidate {
            shape: at / G::RESIDUES,
            residue: at % G::RESIDUES,
        })
        .collect()
}

#[derive(Clone)]
pub(crate) struct Mdct {
    hop: usize,
    fft: Arc<dyn Fft<f32>>,
    windows: Vec<Vec<f32>>,
    turning_in: Vec<Complex<f32>>,
    turning_out: Vec<Complex<f32>>,
    windowed: Vec<f32>,
    folded: Vec<f32>,
    buffer: Vec<Complex<f32>>,
    scratch: Vec<Complex<f32>>,
}

impl Mdct {
    pub(crate) fn new(hop: usize, windows: Vec<Vec<f64>>) -> Self {
        let folded = hop / 2;
        let fft = FftPlanner::new().plan_fft_forward(folded);
        let scratch = vec![Complex::default(); fft.get_inplace_scratch_len()];
        let scale = (2.0 / hop as f64).sqrt();
        let turning_in = (0..folded)
            .map(|nth| turned(1.0, -PI * (4 * nth + 1) as f64 / (4 * hop) as f64))
            .collect();

        let turning_out = (0..folded)
            .map(|nth| turned(scale, -PI * nth as f64 / hop as f64))
            .collect();
        Self {
            hop,
            fft,
            windows: windows.into_iter().map(narrowed).collect(),
            turning_in,
            turning_out,
            windowed: vec![0.0; 2 * hop],
            folded: vec![0.0; hop],
            buffer: vec![Complex::default(); folded],
            scratch,
        }
    }

    pub(crate) fn coefficients(&mut self, samples: &[f32], shape: usize, into: &mut [f32]) {
        self.coefficients_within(samples, shape, 0..self.hop, into);
    }

    pub(crate) fn coefficients_within(
        &mut self,
        samples: &[f32],
        shape: usize,
        lines: Range<usize>,
        into: &mut [f32],
    ) {
        let hop = self.hop;

        for ((slot, sample), weight) in self
            .windowed
            .iter_mut()
            .zip(samples)
            .zip(&self.windows[shape])
        {
            *slot = sample * weight;
        }

        let (front, back) = self.windowed.split_at(hop);
        let (first, second) = front.split_at(hop / 2);
        let (third, fourth) = back.split_at(hop / 2);
        let (low, high) = self.folded.split_at_mut(hop / 2);

        for ((slot, third), fourth) in low.iter_mut().zip(third.iter().rev()).zip(fourth) {
            *slot = -third - fourth;
        }

        for ((slot, first), second) in high.iter_mut().zip(first).zip(second.iter().rev()) {
            *slot = first - second;
        }

        for (((slot, even), odd), turn) in self
            .buffer
            .iter_mut()
            .zip(self.folded.iter().step_by(2))
            .zip(self.folded.iter().rev().step_by(2))
            .zip(&self.turning_in)
        {
            *slot = Complex::new(*even, *odd) * turn;
        }

        self.fft
            .process_with_scratch(&mut self.buffer, &mut self.scratch);

        let bins = self.bins_reaching(&lines);
        let values = &self.buffer[bins.clone()];
        let turns = &self.turning_out[bins.clone()];

        for (nth, (value, turn)) in (bins.start..).zip(values.iter().zip(turns)) {
            let turned = value * turn;

            into[2 * nth] = turned.re;
            into[hop - 1 - 2 * nth] = -turned.im;
        }
    }

    fn bins_reaching(&self, lines: &Range<usize>) -> Range<usize> {
        let bins = self.hop / 2;

        if lines.is_empty() {
            return 0..0;
        }

        let from_the_front = lines.start.div_ceil(2)..lines.end.div_ceil(2);
        let from_the_back = self.hop.saturating_sub(lines.end).div_ceil(2)
            ..(self.hop.saturating_sub(lines.start + 1) / 2 + 1);

        let first = from_the_front.start.min(from_the_back.start);
        let past = from_the_front.end.max(from_the_back.end);
        first.min(bins)..past.min(bins)
    }

    #[cfg(test)]
    pub(crate) fn window(&self, shape: usize) -> &[f32] {
        &self.windows[shape]
    }
}

fn narrowed(window: Vec<f64>) -> Vec<f32> {
    window.into_iter().map(|weight| weight as f32).collect()
}

pub(crate) fn sine_window(span: usize) -> Vec<f64> {
    (0..span)
        .map(|nth| (PI * (nth as f64 + 0.5) / span as f64).sin())
        .collect()
}

fn bessel_i0(value: f64) -> f64 {
    let quarter_square = value * value / 4.0;
    let mut term = 1.0;
    let mut sum = 1.0;

    for order in 1..64 {
        term *= quarter_square / (order * order) as f64;
        sum += term;

        if term < sum * f64::EPSILON {
            break;
        }
    }
    sum
}

fn kaiser_bessel_window(hop: usize, alpha: f64) -> Vec<f64> {
    let beta = PI * alpha;
    let kaiser: Vec<f64> = (0..=hop)
        .map(|nth| {
            let reach = 2.0 * nth as f64 / hop as f64 - 1.0;
            bessel_i0(beta * (1.0 - reach * reach).max(0.0).sqrt())
        })
        .collect();
    let whole: f64 = kaiser.iter().sum();
    let mut running = 0.0;

    let rising: Vec<f64> = kaiser[..hop]
        .iter()
        .map(|value| {
            running += value;
            (running / whole).sqrt()
        })
        .collect();
    rising
        .iter()
        .copied()
        .chain(rising.iter().rev().copied())
        .collect()
}

fn vorbis_window(span: usize) -> Vec<f64> {
    (0..span)
        .map(|nth| {
            let rising = (PI * (nth as f64 + 0.5) / span as f64).sin();
            (PI / 2.0 * rising * rising).sin()
        })
        .collect()
}

fn starting(long: &[f64], short: &[f64]) -> Vec<f64> {
    (0..long.len())
        .map(|nth| match nth {
            nth if nth < AAC_HOP => long[nth],
            nth if nth < AAC_FLAT_END => 1.0,
            nth if nth < AAC_FLAT_END + AAC_SHORT_HOP => short[AAC_SHORT_HOP + nth - AAC_FLAT_END],
            _ => 0.0,
        })
        .collect()
}

fn stopping(long: &[f64], short: &[f64]) -> Vec<f64> {
    let mut window = starting(long, short);

    window.reverse();
    window
}

#[derive(Clone, Copy)]
enum AacBlock {
    Long,
    Start,
    Stop,
    Eight,
}

const AAC_BLOCKS: [AacBlock; 4] = [
    AacBlock::Long,
    AacBlock::Start,
    AacBlock::Stop,
    AacBlock::Eight,
];

#[derive(Clone)]
pub(crate) struct Aac {
    long: Mdct,
    short: Mdct,
    short_band: Band,
    shorts: Vec<f32>,
    phases: Phases,
    long_groups: Vec<Range<usize>>,
    short_groups: Vec<Range<usize>>,
    eight: bool,
}

impl Aac {
    fn scale_factor_bands(rate: u32) -> Option<(&'static [usize], &'static [usize])> {
        match rate {
            44_100 | 48_000 => Some((&LONG_SCALE_FACTOR_BANDS, &SHORT_SCALE_FACTOR_BANDS)),
            22_050 | 24_000 => Some((
                &HALF_LONG_SCALE_FACTOR_BANDS,
                &HALF_SHORT_SCALE_FACTOR_BANDS,
            )),
            16_000 => Some((
                &SIXTEEN_LONG_SCALE_FACTOR_BANDS,
                &SIXTEEN_SHORT_SCALE_FACTOR_BANDS,
            )),
            _ => None,
        }
    }

    fn groups(rate: u32, band: &Band, short_band: &Band) -> (Vec<Range<usize>>, Vec<Range<usize>>) {
        let Some((long_edges, short_edges)) = Self::scale_factor_bands(rate) else {
            return (Vec::new(), Vec::new());
        };

        let within = |edges: &[usize], band: &Band| {
            edges
                .windows(2)
                .filter(|pair| pair[0] >= band.first && pair[1] <= band.past)
                .map(|pair| pair[0] - band.first..pair[1] - band.first)
                .collect::<Vec<_>>()
        };
        let long = within(
            long_edges,
            &Band {
                first: 0,
                past: band.past,
            },
        )
        .into_iter()
        .filter(|group| group.start >= band.first)
        .collect();
        let width = short_band.width();
        let short = within(short_edges, short_band);

        let shorts = (0..AAC_SHORTS)
            .flat_map(|window| {
                short
                    .iter()
                    .map(move |group| window * width + group.start..window * width + group.end)
            })
            .collect();
        (long, shorts)
    }

    fn within(rate: u32, band: &Band, from_hz: f32, to_hz: f32) -> Self {
        let (longs, shorts) = Self::windows();
        let short_band = Band::of(rate, AAC_SHORT_HOP, from_hz, to_hz);
        let (long_groups, short_groups) = Self::groups(rate, band, &short_band);
        Self {
            long: Mdct::new(AAC_HOP, longs),
            short: Mdct::new(AAC_SHORT_HOP, shorts),
            short_band,
            shorts: vec![0.0; AAC_SHORT_HOP],
            phases: Phases::new(QUARTER_OCTAVE_STEPS, STEPS_RAMP),
            long_groups,
            short_groups,
            eight: false,
        }
    }

    fn normed(&self, left: &[f32], right: Option<&[f32]>) -> Tally {
        let groups = if self.eight {
            &self.short_groups
        } else {
            &self.long_groups
        };
        let mut tally = Tally::default();

        let mut add = |power: f32| {
            let (phase, _, weight) = self.phases.of(power.sqrt());

            tally.add(Tally::banded(
                phase * SCALE_FACTOR_BAND_WEIGHT,
                weight * SCALE_FACTOR_BAND_WEIGHT,
            ));
        };

        for group in groups {
            let left = &left[group.clone()];
            match right {
                Some(right) => {
                    let (mut one, mut other, mut mid, mut side) = (0.0, 0.0, 0.0, 0.0);

                    for (a, b) in left.iter().zip(&right[group.clone()]) {
                        one += a * a;
                        other += b * b;
                        mid += (a + b) * (a + b);
                        side += (a - b) * (a - b);
                    }

                    add(one);
                    add(other);
                    add(mid / 4.0);
                    add(side / 4.0);
                }

                None => add(left.iter().map(|value| value * value).sum()),
            }
        }
        tally
    }

    fn windows() -> (Vec<Vec<f64>>, Vec<Vec<f64>>) {
        let long = [
            sine_window(2 * AAC_HOP),
            kaiser_bessel_window(AAC_HOP, KAISER_BESSEL_ALPHA),
        ];
        let short = [
            sine_window(2 * AAC_SHORT_HOP),
            kaiser_bessel_window(AAC_SHORT_HOP, SHORT_KAISER_BESSEL_ALPHA),
        ];
        let mut longs: Vec<Vec<f64>> = long.to_vec();
        let starts: Vec<Vec<f64>> = long
            .iter()
            .zip(&short)
            .map(|(long, short)| starting(long, short))
            .collect();
        let stops: Vec<Vec<f64>> = long
            .iter()
            .zip(&short)
            .map(|(long, short)| stopping(long, short))
            .collect();

        longs.extend(starts);
        longs.extend(stops);
        (longs, short.to_vec())
    }
}

impl Grid for Aac {
    const CODING: Coding = Coding::Aac;
    const HOP: usize = AAC_HOP;
    const RESIDUES: usize = AAC_HOP;
    const SPAN: usize = 2 * AAC_HOP;
    const LINES: usize = AAC_HOP;
    const SHAPES: usize = 2;
    const KINDS: usize = AAC_BLOCKS.len();
    const CONTROL_SHIFT: usize = AAC_HOP / 2 + AAC_SHORT_HOP / 2;
    const FRAMES_A_SEARCH: usize = 4;
    const CONFIRMED_FRAMES: usize = 400;
    const MID_AND_SIDE: bool = true;

    fn band(rate: u32) -> Option<Band> {
        (rate <= HIGHEST_AAC_RATE).then(|| Band::of(rate, AAC_HOP, AAC_FROM_HZ, AAC_TO_HZ))
    }

    fn new(rate: u32, band: &Band) -> Self {
        Self::within(rate, band, AAC_FROM_HZ, AAC_TO_HZ)
    }

    fn tally(&self, lines: Range<usize>, left: &[f32], right: Option<&[f32]>) -> Tally {
        let mut tally = phased(&self.phases, lines, left, right, Self::MID_AND_SIDE);

        tally.add(self.normed(left, right));
        tally
    }

    fn coefficients(&mut self, _: usize, samples: &[f32], _: u64, shape: usize, into: &mut [f32]) {
        self.long.coefficients(samples, shape, into);
    }

    fn frame(
        &mut self,
        taking: Taking,
        samples: &[f32],
        band: &Band,
        into: &mut [f32],
    ) -> Range<usize> {
        let Taking { shape, kind, .. } = taking;

        self.eight = matches!(AAC_BLOCKS[kind], AacBlock::Eight);
        match AAC_BLOCKS[kind] {
            AacBlock::Long => {
                self.long
                    .coefficients_within(samples, shape, band.first..band.past, into);
                band.first..band.past
            }

            AacBlock::Start => {
                self.long
                    .coefficients_within(samples, 2 + shape, band.first..band.past, into);
                band.first..band.past
            }

            AacBlock::Stop => {
                self.long
                    .coefficients_within(samples, 4 + shape, band.first..band.past, into);
                band.first..band.past
            }

            AacBlock::Eight => {
                let width = self.short_band.width();

                for window in 0..AAC_SHORTS {
                    let from = AAC_SHORTS_START + window * AAC_SHORT_HOP;

                    self.short.coefficients_within(
                        &samples[from..from + 2 * AAC_SHORT_HOP],
                        shape,
                        self.short_band.first..self.short_band.past,
                        &mut self.shorts,
                    );
                    into[window * width..(window + 1) * width]
                        .copy_from_slice(&self.shorts[self.short_band.first..self.short_band.past]);
                }
                0..AAC_SHORTS * width
            }
        }
    }
}

#[derive(Clone)]
pub(crate) struct HalfRateAac {
    aac: Aac,
    core: Vec<f32>,
}

impl HalfRateAac {
    fn limits(rate: u32) -> (u32, f32, f32) {
        let core_rate = rate / 2;
        let core_nyquist = core_rate as f32 / 2.0;
        let to_hz = HALF_AAC_TO_HZ.min(core_nyquist * HALFBAND_FLAT_TO);
        (core_rate, HALF_AAC_FROM_HZ, to_hz)
    }
}

impl Grid for HalfRateAac {
    const CODING: Coding = Coding::Aac;
    const HOP: usize = 2 * AAC_HOP;
    const RESIDUES: usize = 2 * AAC_HOP;
    const SPAN: usize = 4 * AAC_HOP;
    const LINES: usize = AAC_HOP;
    const SHAPES: usize = 2;
    const KINDS: usize = AAC_BLOCKS.len();
    const CONTROL_SHIFT: usize = 2 * Aac::CONTROL_SHIFT;
    const FRAMES_A_SEARCH: usize = 4;
    const CONFIRMED_FRAMES: usize = 200;
    const MID_AND_SIDE: bool = true;

    fn band(rate: u32) -> Option<Band> {
        (LOWEST_DUAL_RATE_AAC..=HIGHEST_DUAL_RATE_AAC)
            .contains(&rate)
            .then(|| {
                let (core_rate, from_hz, to_hz) = Self::limits(rate);
                Band::of(core_rate, AAC_HOP, from_hz, to_hz)
            })
    }

    fn new(rate: u32, band: &Band) -> Self {
        let (core_rate, from_hz, to_hz) = Self::limits(rate);
        Self {
            aac: Aac::within(core_rate, band, from_hz, to_hz),
            core: vec![0.0; 2 * AAC_HOP],
        }
    }

    fn searched(kind: usize) -> bool {
        matches!(AAC_BLOCKS[kind], AacBlock::Long | AacBlock::Eight)
    }

    fn tally(&self, lines: Range<usize>, left: &[f32], right: Option<&[f32]>) -> Tally {
        self.aac.tally(lines, left, right)
    }

    fn coefficients(
        &mut self,
        lane: usize,
        samples: &[f32],
        at: u64,
        shape: usize,
        into: &mut [f32],
    ) {
        for (slot, sample) in self.core.iter_mut().zip(samples.iter().step_by(2)) {
            *slot = *sample;
        }

        self.aac.coefficients(lane, &self.core, at, shape, into);
    }

    fn frame(
        &mut self,
        taking: Taking,
        samples: &[f32],
        band: &Band,
        into: &mut [f32],
    ) -> Range<usize> {
        for (slot, sample) in self.core.iter_mut().zip(samples.iter().step_by(2)) {
            *slot = *sample;
        }

        self.aac.frame(taking, &self.core, band, into)
    }
}

fn halfband_taps() -> [f32; HALFBAND_PAIRS] {
    let denominator = bessel_i0(HALFBAND_BETA);
    let mut raw = [0.0_f64; HALFBAND_PAIRS];

    for (pair, slot) in raw.iter_mut().enumerate() {
        let offset = (2 * pair + 1) as f64;
        let sign = if pair % 2 == 0 { 1.0 } else { -1.0 };

        let ideal = sign / (PI * offset);
        let reach = offset / (HALFBAND_RADIUS + 1) as f64;
        let window = bessel_i0(HALFBAND_BETA * (1.0 - reach * reach).max(0.0).sqrt()) / denominator;

        *slot = ideal * window;
    }

    let sum: f64 = raw.iter().sum();
    let scale = 0.25 / sum;
    std::array::from_fn(|pair| (raw[pair] * scale) as f32)
}

pub(crate) struct Halved {
    channels: usize,
    lanes: usize,
    taps: [f32; HALFBAND_PAIRS],
    history: [Vec<f32>; 2],
    filtered: Vec<f32>,
    stepping: Stepping<HalfRateAac>,
}

impl Halved {
    pub(crate) fn searching(rate: u32, channels: usize, searches: usize) -> Self {
        let lanes = channels.min(2);
        Self {
            channels,
            lanes,
            taps: halfband_taps(),
            history: [Vec::new(), Vec::new()],
            filtered: Vec::new(),
            stepping: Stepping::searching(rate, lanes, searches),
        }
    }

    pub(crate) fn unweighed() -> Self {
        Self::searching(0, 0, 0)
    }

    pub(crate) fn is_done(&self) -> bool {
        self.stepping.is_done()
    }

    pub(crate) fn note(&mut self, interleaved: &[f32]) {
        if self.stepping.is_done() || self.channels == 0 {
            if !self.history[0].is_empty() {
                self.history = [Vec::new(), Vec::new()];
                self.filtered = Vec::new();
            }

            return;
        }

        for frame in interleaved.chunks_exact(self.channels) {
            self.history[0].push(frame[0]);

            if self.lanes > 1 {
                self.history[1].push(frame[1]);
            }
        }

        let len = self.history[0].len();
        let ready = len.saturating_sub(2 * HALFBAND_RADIUS);

        if ready == 0 {
            return;
        }

        self.filtered.clear();
        self.filtered.reserve(ready * self.lanes);

        for at in HALFBAND_RADIUS..HALFBAND_RADIUS + ready {
            for lane in 0..self.lanes {
                let held = &self.history[lane];
                let mut sum = 0.5 * held[at];

                for (pair, tap) in self.taps.iter().enumerate() {
                    let step = 2 * pair + 1;

                    sum += tap * (held[at - step] + held[at + step]);
                }

                self.filtered.push(sum);
            }
        }

        for lane in 0..self.lanes {
            self.history[lane].drain(..ready);
        }

        self.stepping.note(&self.filtered);
    }

    pub(crate) fn finished(self) -> Option<Steps> {
        self.stepping.finished()
    }
}

impl Noting for Halved {
    fn note(&mut self, interleaved: &[f32]) {
        Self::note(self, interleaved);
    }
}

#[derive(Clone)]
pub(crate) struct Vorbis {
    mdct: Mdct,
    phases: Phases,
}

impl Grid for Vorbis {
    const CODING: Coding = Coding::Vorbis;
    const HOP: usize = VORBIS_SHORT_HOP;
    const RESIDUES: usize = VORBIS_SHORT_HOP;
    const SPAN: usize = 2 * VORBIS_LONG_HOP;
    const LINES: usize = VORBIS_LONG_HOP;
    const SHAPES: usize = 1;
    const CONTROL_SHIFT: usize = VORBIS_SHORT_HOP / 2;
    const FRAMES_A_SEARCH: usize = 32;
    const CONFIRMED_FRAMES: usize = 1_600;
    const MID_AND_SIDE: bool = false;

    fn band(rate: u32) -> Option<Band> {
        (rate <= HIGHEST_VORBIS_RATE)
            .then(|| Band::of(rate, VORBIS_LONG_HOP, VORBIS_FROM_HZ, VORBIS_TO_HZ))
    }

    fn new(_: u32, _: &Band) -> Self {
        Self {
            mdct: Mdct::new(VORBIS_LONG_HOP, vec![vorbis_window(2 * VORBIS_LONG_HOP)]),
            phases: Phases::new(
                VORBIS_TURNS_A_FLOOR_STEP / VORBIS_FLOOR_OCTAVES_A_STEP,
                STEPS_RAMP,
            ),
        }
    }

    fn tally(&self, lines: Range<usize>, left: &[f32], right: Option<&[f32]>) -> Tally {
        phased(&self.phases, lines, left, right, Self::MID_AND_SIDE)
    }

    fn coefficients(&mut self, _: usize, samples: &[f32], _: u64, shape: usize, into: &mut [f32]) {
        self.mdct.coefficients(samples, shape, into);
    }

    fn frame(
        &mut self,
        taking: Taking,
        samples: &[f32],
        band: &Band,
        into: &mut [f32],
    ) -> Range<usize> {
        let lines = band.first..band.past;

        self.mdct
            .coefficients_within(samples, taking.shape, lines.clone(), into);
        lines
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use std::sync::Arc;

    use rayon::prelude::*;
    use rustfft::{Fft, FftPlanner, num_complex::Complex};

    use super::*;
    use crate::{
        celt::{Coupling, Opus},
        crew::Crew,
        granules::Mp3,
        subbands::Mp2,
    };

    pub(crate) struct FastImdct {
        hop: usize,
        inverse: Arc<dyn Fft<f64>>,
        turned_in: Vec<Complex<f64>>,
        turned_out: Vec<Complex<f64>>,
        held: Vec<Complex<f64>>,
    }

    impl FastImdct {
        pub(crate) fn new(hop: usize) -> Self {
            let span = 2 * hop;
            let shift = 0.5 + hop as f64 / 2.0;
            let inverse = FftPlanner::<f64>::new().plan_fft_inverse(span);
            let turned_in = (0..hop)
                .map(|line| Complex::from_polar(1.0, PI * shift * line as f64 / hop as f64))
                .collect();

            let turned_out = (0..span)
                .map(|nth| Complex::from_polar(1.0, PI * (nth as f64 + shift) / span as f64))
                .collect();

            Self {
                hop,
                inverse,
                turned_in,
                turned_out,
                held: vec![Complex::default(); span],
            }
        }

        pub(crate) fn add_windowed(
            &mut self,
            coefficients: &[f64],
            scale: f64,
            window: impl Fn(usize) -> f64,
            out: &mut [f64],
        ) {
            self.held.fill(Complex::default());

            for ((slot, turn), coefficient) in self
                .held
                .iter_mut()
                .zip(&self.turned_in)
                .zip(coefficients)
                .take(self.hop)
            {
                *slot = *turn * *coefficient;
            }

            self.inverse.process(&mut self.held);

            for ((nth, sample), (turn, value)) in out
                .iter_mut()
                .enumerate()
                .zip(self.turned_out.iter().zip(&self.held))
            {
                *sample += (*turn * *value).re * scale * window(nth);
            }
        }
    }

    pub(crate) const RATE: u32 = 44_100;
    const SECONDS: usize = 14;

    pub(crate) struct Wandering(pub(crate) u64);

    impl Wandering {
        pub(crate) fn next(&mut self) -> f64 {
            self.0 ^= self.0 << 13;
            self.0 ^= self.0 >> 7;
            self.0 ^= self.0 << 17;
            (self.0 >> 11) as f64 / (1_u64 << 53) as f64
        }

        pub(crate) fn laplacian(&mut self, scale: f64) -> f64 {
            let drawn = self.next() - 0.5;
            -scale * drawn.signum() * (1.0 - 2.0 * drawn.abs()).max(f64::MIN_POSITIVE).ln()
        }
    }

    fn cosine_at(nth: usize, bin: usize) -> f64 {
        (PI / AAC_HOP as f64 * (nth as f64 + 0.5 + AAC_HOP as f64 / 2.0) * (bin as f64 + 0.5)).cos()
    }

    fn naive(samples: &[f64]) -> Vec<f64> {
        (0..AAC_HOP)
            .map(|bin| {
                samples
                    .iter()
                    .enumerate()
                    .map(|(nth, sample)| sample * cosine_at(nth, bin))
                    .sum()
            })
            .collect()
    }

    fn synthesised(coefficients: impl FnMut(usize) -> f64, shape: usize) -> Vec<f32> {
        let aac = Aac::new(RATE, &Band { first: 0, past: 0 });
        synthesised_under(aac.long.window(shape), coefficients)
    }

    const BLOCK_SEQUENCE: [AacBlock; 6] = [
        AacBlock::Long,
        AacBlock::Long,
        AacBlock::Start,
        AacBlock::Eight,
        AacBlock::Eight,
        AacBlock::Stop,
    ];

    fn synthesised_blocks(mut coefficients: impl FnMut(usize) -> f64, shape: usize) -> Vec<f32> {
        let aac = Aac::new(RATE, &Band { first: 0, past: 0 });
        let frames = SECONDS * RATE as usize / AAC_HOP;
        let long_scale = (2.0 / AAC_HOP as f64).sqrt() / f64::from(SIXTEEN_BIT_STEPS);
        let short_scale = (2.0 / AAC_SHORT_HOP as f64).sqrt() / f64::from(SIXTEEN_BIT_STEPS);
        let short_window = aac.short.window(shape);
        let mut long_imdct = FastImdct::new(AAC_HOP);
        let mut short_imdct = FastImdct::new(AAC_SHORT_HOP);
        let mut long_held = vec![0.0_f64; AAC_HOP];
        let mut short_held = vec![0.0_f64; AAC_SHORT_HOP];

        let mut out = vec![0.0_f64; (frames + 1) * AAC_HOP];

        for frame in 0..frames {
            let block = BLOCK_SEQUENCE[frame % BLOCK_SEQUENCE.len()];
            match block {
                AacBlock::Eight => {
                    for window in 0..AAC_SHORTS {
                        for (bin, slot) in short_held.iter_mut().enumerate() {
                            *slot = coefficients(bin);
                        }

                        let from = frame * AAC_HOP + AAC_SHORTS_START + window * AAC_SHORT_HOP;

                        short_imdct.add_windowed(
                            &short_held,
                            short_scale,
                            |nth| f64::from(short_window[nth]),
                            &mut out[from..from + 2 * AAC_SHORT_HOP],
                        );
                    }
                }

                AacBlock::Long | AacBlock::Start | AacBlock::Stop => {
                    let which = match block {
                        AacBlock::Long => shape,
                        AacBlock::Start => 2 + shape,
                        _ => 4 + shape,
                    };
                    let window = aac.long.window(which);

                    for (bin, slot) in long_held.iter_mut().enumerate() {
                        *slot = coefficients(bin);
                    }

                    let from = frame * AAC_HOP;

                    long_imdct.add_windowed(
                        &long_held,
                        long_scale,
                        |nth| f64::from(window[nth]),
                        &mut out[from..from + 2 * AAC_HOP],
                    );
                }
            }
        }
        out.iter()
            .map(|sample| {
                (sample * f64::from(SIXTEEN_BIT_STEPS)).round() as f32 / SIXTEEN_BIT_STEPS
            })
            .collect()
    }

    fn synthesised_under(window: &[f32], mut coefficients: impl FnMut(usize) -> f64) -> Vec<f32> {
        let frames = SECONDS * RATE as usize / AAC_HOP;
        let scale = (2.0 / AAC_HOP as f64).sqrt() / f64::from(SIXTEEN_BIT_STEPS);
        let mut imdct = FastImdct::new(AAC_HOP);
        let mut held = vec![0.0_f64; AAC_HOP];

        let mut out = vec![0.0_f64; (frames + 1) * AAC_HOP];

        for frame in 0..frames {
            for (bin, slot) in held.iter_mut().enumerate() {
                *slot = coefficients(bin);
            }

            let from = frame * AAC_HOP;

            imdct.add_windowed(
                &held,
                scale,
                |nth| f64::from(window[nth]),
                &mut out[from..from + 2 * AAC_HOP],
            );
        }
        out.iter()
            .map(|sample| {
                (sample * f64::from(SIXTEEN_BIT_STEPS)).round() as f32 / SIXTEEN_BIT_STEPS
            })
            .collect()
    }

    pub(crate) fn step_of(bin: usize) -> f64 {
        2_f64.powf((bin / 32 % 8) as f64 / 4.0) * 24.0
    }

    pub(crate) fn quantised(seed: u64) -> impl FnMut(usize) -> f64 {
        let mut wandering = Wandering(seed);
        move |bin| {
            let level = wandering.laplacian(1.2).round();
            level.signum() * level.abs().powf(4.0 / 3.0) * step_of(bin)
        }
    }

    pub(crate) fn unquantised(seed: u64) -> impl FnMut(usize) -> f64 {
        let mut wandering = Wandering(seed);
        move |bin| wandering.laplacian(1.2) * step_of(bin)
    }

    pub(crate) fn stepped<G: Grid>(left: &[f32], right: &[f32], skipped: usize) -> Option<Steps> {
        let interleaved: Vec<f32> = left[skipped..]
            .iter()
            .zip(&right[skipped..])
            .flat_map(|(left, right)| [*left, *right])
            .collect();

        let mut stepping = Stepping::<G>::new(RATE, 2);

        for block in interleaved.chunks(4_096 * 2) {
            stepping.note(block);
        }
        stepping.finished()
    }

    fn taken_alone_and_on_a_crew<G: Grid>(rate: u32, interleaved: &[f32]) -> [Option<Steps>; 2] {
        let mut alone = Stepping::<G>::new(rate, 2);

        for block in interleaved.chunks(4_096 * 2) {
            alone.note(block);
        }

        let mut crewed = Stepping::<G>::new(rate, 2);

        Crew::AsTheMachineAllows
            .fanned(rate as usize * 2, vec![&mut crewed], &|| false, |feed| {
                for block in interleaved.chunks(4_096 * 2) {
                    let _ = feed(block);
                }
            })
            .expect("a pass");
        [alone.finished(), crewed.finished()]
    }

    fn halved_alone_and_on_a_crew(rate: u32, interleaved: &[f32]) -> [Option<Steps>; 2] {
        let mut alone = Halved::searching(rate, 2, 2);

        for block in interleaved.chunks(4_096 * 2) {
            alone.note(block);
        }

        let mut crewed = Halved::searching(rate, 2, 2);

        Crew::AsTheMachineAllows
            .fanned(rate as usize * 2, vec![&mut crewed], &|| false, |feed| {
                for block in interleaved.chunks(4_096 * 2) {
                    let _ = feed(block);
                }
            })
            .expect("a pass");
        [alone.finished(), crewed.finished()]
    }

    #[test]
    fn every_grid_reads_the_same_alone_as_on_a_crew() {
        let mut wandering = Wandering(11);

        let noise: Vec<f32> = (0..2 * 24 * RATE as usize)
            .map(|_| (wandering.next() as f32 - 0.5) * 0.5)
            .collect();

        type StepsCheck = fn(&[f32]) -> [Option<Steps>; 2];

        let checks: [StepsCheck; 7] = [
            |noise| taken_alone_and_on_a_crew::<Aac>(RATE, noise),
            |noise| halved_alone_and_on_a_crew(RATE, noise),
            |noise| taken_alone_and_on_a_crew::<Vorbis>(RATE, noise),
            |noise| taken_alone_and_on_a_crew::<Mp3>(RATE, noise),
            |noise| taken_alone_and_on_a_crew::<Mp2>(RATE, noise),
            |noise| taken_alone_and_on_a_crew::<Opus>(48_000, noise),
            |noise| taken_alone_and_on_a_crew::<Coupling>(48_000, noise),
        ];

        checks.par_iter().for_each(|check| {
            let [alone, crewed] = check(&noise);

            assert!(alone.is_some());
            assert_eq!(alone, crewed);
        });
    }

    #[test]
    fn the_folded_transform_is_the_mdct_by_its_definition() {
        let mut wandering = Wandering(7);

        let samples: Vec<f32> = (0..2 * AAC_HOP)
            .map(|_| wandering.next() as f32 - 0.5)
            .collect();
        let mut aac = Aac::new(RATE, &Band { first: 0, past: 0 });
        let mut fast = vec![0.0; AAC_HOP];
        let scale = (2.0 / AAC_HOP as f64).sqrt();

        for shape in 0..Aac::SHAPES {
            aac.long.coefficients(&samples, shape, &mut fast);

            let windowed: Vec<f64> = samples
                .iter()
                .zip(aac.long.window(shape))
                .map(|(sample, weight)| f64::from(*sample) * f64::from(*weight))
                .collect();

            let slow = naive(&windowed);

            for (fast, slow) in fast.iter().zip(&slow) {
                assert!((f64::from(*fast) - slow * scale).abs() < 1e-5);
            }
        }
    }

    #[test]
    fn the_lines_of_a_band_are_the_lines_the_whole_transform_gives() {
        let mut wandering = Wandering(11);

        for hop in [AAC_SHORT_HOP, AAC_HOP, 960, 2 * AAC_HOP] {
            let samples: Vec<f32> = (0..2 * hop)
                .map(|_| (wandering.next() as f32 - 0.5) * 3.0)
                .collect();
            let mut mdct = Mdct::new(hop, vec![sine_window(2 * hop)]);
            let mut whole = vec![0.0; hop];

            mdct.coefficients(&samples, 0, &mut whole);

            let bands = [
                0..hop,
                0..1,
                hop - 1..hop,
                1..2,
                hop / 2..hop / 2 + 1,
                hop / 2 - 1..hop / 2,
                hop / 5..hop * 3 / 4,
                hop * 9 / 100..hop * 36 / 100 + 1,
                hop / 3..hop / 3 + 7,
                hop / 4 + 1..hop,
                0..hop / 2,
                hop / 2..hop,
                3..hop - 3,
                hop / 4..hop / 4,
                hop..hop,
            ];

            for band in bands {
                let mut within = vec![f32::NAN; hop];

                mdct.coefficients_within(&samples, 0, band.clone(), &mut within);

                for line in band.clone() {
                    assert_eq!(
                        within[line].to_bits(),
                        whole[line].to_bits(),
                        "line {line} of {band:?} at hop {hop}"
                    );
                }
            }
        }
    }

    #[test]
    fn a_band_the_grids_read_is_turned_in_fewer_bins_than_the_whole_transform() {
        let mdct = Mdct::new(AAC_HOP, vec![sine_window(2 * AAC_HOP)]);
        let band = Band::of(RATE, AAC_HOP, AAC_FROM_HZ, AAC_TO_HZ);

        let bins = mdct.bins_reaching(&(band.first..band.past));

        assert!(bins.len() < AAC_HOP / 2 * 7 / 10, "{bins:?}");
        assert_eq!(mdct.bins_reaching(&(0..AAC_HOP)), 0..AAC_HOP / 2);
        assert_eq!(mdct.bins_reaching(&(5..5)), 0..0);
    }

    #[test]
    fn each_window_meets_its_mirror_in_power() {
        let aac = Aac::new(RATE, &Band { first: 0, past: 0 });
        let vorbis = Vorbis::new(RATE, &Band { first: 0, past: 0 });

        let windows = [
            aac.long.window(0),
            aac.long.window(1),
            vorbis.mdct.window(0),
        ];

        for window in windows {
            let hop = window.len() / 2;

            for nth in 0..hop {
                let sum = window[nth] * window[nth] + window[nth + hop] * window[nth + hop];

                assert!((sum - 1.0).abs() < 1e-6, "{sum}");
            }
        }
    }

    #[test]
    fn a_phase_is_the_same_whole_turns_apart_and_opposite_half_a_turn_apart() {
        let quarter = Phases::new(QUARTER_OCTAVE_STEPS, STEPS_RAMP);
        let floor = Phases::new(
            VORBIS_TURNS_A_FLOOR_STEP / VORBIS_FLOOR_OCTAVES_A_STEP,
            STEPS_RAMP,
        );
        let apart = |phases: &Phases, octaves: f64| {
            let value = 300.0_f32;
            let moved = (f64::from(value) * octaves.exp2()) as f32;
            (phases.of(value).0 - phases.of(moved).0).norm()
        };

        assert!(apart(&quarter, 0.5) < 0.1);
        assert!(apart(&quarter, 0.125) > 1.9);
        assert!(apart(&floor, VORBIS_FLOOR_OCTAVES_A_STEP * 1.5) < 0.1);
        assert!(apart(&floor, VORBIS_FLOOR_OCTAVES_A_STEP * 0.25) > 1.9);
        assert_eq!(quarter.of(0.0).1, 0);
    }

    #[test]
    fn coefficients_on_the_quantiser_steps_are_found_at_any_frame_offset_and_free_ones_are_not() {
        (0..Aac::SHAPES).into_par_iter().for_each(|shape| {
            let left = synthesised(quantised(11), shape);
            let right = synthesised(quantised(23), shape);
            let free_left = synthesised(unquantised(11), shape);
            let free_right = synthesised(unquantised(23), shape);

            [0, 300, usize::MAX].into_par_iter().for_each(|skipped| {
                if skipped == usize::MAX {
                    let steps = stepped::<Aac>(&free_left, &free_right, 0).expect("weighed");

                    assert!(steps.lattice < 0.01, "{shape} {steps:?}");
                } else {
                    let steps = stepped::<Aac>(&left, &right, skipped).expect("weighed");

                    assert!(steps.lattice > 0.15, "{shape} {skipped} {steps:?}");
                    assert!(steps.control < steps.lattice / 10.0, "{steps:?}");
                    assert!(steps.coefficients > 100_000, "{steps:?}");
                    assert_eq!(steps.coding, Coding::Aac);
                }
            });
        });
    }

    #[test]
    fn coefficients_on_the_steps_are_found_through_long_start_stop_and_eight_short_blocks() {
        (0..Aac::SHAPES).into_par_iter().for_each(|shape| {
            let left = synthesised_blocks(quantised(11), shape);
            let right = synthesised_blocks(quantised(23), shape);
            let free_left = synthesised_blocks(unquantised(11), shape);
            let free_right = synthesised_blocks(unquantised(23), shape);

            [0, 300, usize::MAX].into_par_iter().for_each(|skipped| {
                if skipped == usize::MAX {
                    let steps = stepped::<Aac>(&free_left, &free_right, 0).expect("weighed");

                    assert!(steps.lattice < 0.01, "{shape} {steps:?}");
                } else {
                    let steps = stepped::<Aac>(&left, &right, skipped).expect("weighed");

                    assert!(steps.lattice > 0.15, "{shape} {skipped} {steps:?}");
                    assert!(steps.control < steps.lattice / 10.0, "{steps:?}");
                    assert_eq!(steps.coding, Coding::Aac);
                }
            });
        });
    }

    fn on_vorbis_floor(seed: u64) -> impl FnMut(usize) -> f64 {
        let mut wandering = Wandering(seed);
        move |bin| {
            let floor = (bin / 16 % 24) as f64 * VORBIS_FLOOR_OCTAVES_A_STEP;
            wandering.laplacian(1.2).round() * floor.exp2() * 24.0
        }
    }

    fn off_vorbis_floor(seed: u64) -> impl FnMut(usize) -> f64 {
        let mut wandering = Wandering(seed);
        move |bin| {
            let floor = (bin / 16 % 24) as f64 * VORBIS_FLOOR_OCTAVES_A_STEP;
            wandering.laplacian(1.2) * floor.exp2() * 24.0
        }
    }

    #[test]
    fn residues_on_vorbis_floor_are_found_on_any_short_block_grid_and_free_ones_are_not() {
        let vorbis = Vorbis::new(RATE, &Band { first: 0, past: 0 });
        let window = vorbis.mdct.window(0);
        let left = synthesised_under(window, on_vorbis_floor(11));
        let right = synthesised_under(window, on_vorbis_floor(23));

        for skipped in [0, 300] {
            let steps = stepped::<Vorbis>(&left, &right, skipped).expect("weighed");

            assert!(steps.lattice > 0.05, "{skipped} {steps:?}");
            assert!(steps.control < steps.lattice / 10.0, "{steps:?}");
            assert!(steps.coefficients > 100_000, "{steps:?}");
            assert_eq!(steps.coding, Coding::Vorbis);
        }

        let left = synthesised_under(window, off_vorbis_floor(11));
        let right = synthesised_under(window, off_vorbis_floor(23));

        let steps = stepped::<Vorbis>(&left, &right, 0).expect("weighed");

        assert!(steps.lattice < 0.01, "{steps:?}");
    }

    #[test]
    fn a_rate_no_aac_stream_carries_is_not_weighed() {
        let stepping = Stepping::<Aac>::new(192_000, 2);

        assert!(stepping.finished().is_none());
    }

    fn upsampled_with_high_band(core: &[f32], noise_seed: u64) -> Vec<f32> {
        let taps = halfband_taps();
        let doubled = core.len() * 2;
        let mut stuffed = vec![0.0_f32; doubled];

        for (nth, sample) in core.iter().enumerate() {
            stuffed[2 * nth] = *sample;
        }

        let mut wandering = Wandering(noise_seed);

        let white: Vec<f32> = (0..doubled)
            .map(|_| (wandering.next() as f32 - 0.5) * 0.4)
            .collect();

        let filter = |input: &[f32], at: usize| -> f32 {
            let mut sum = 0.5 * input[at];

            for (pair, tap) in taps.iter().enumerate() {
                let step = 2 * pair + 1;

                sum += tap * (input[at - step] + input[at + step]);
            }
            sum
        };

        (HALFBAND_RADIUS..doubled - HALFBAND_RADIUS)
            .map(|at| {
                let low = 2.0 * filter(&stuffed, at);
                let high = white[at] - filter(&white, at);

                let sample = (low + high).clamp(-1.0, 1.0);
                (sample * SIXTEEN_BIT_STEPS).round() / SIXTEEN_BIT_STEPS
            })
            .collect()
    }

    fn halved_stepped(rate: u32, left: &[f32], right: &[f32], skipped: usize) -> Option<Steps> {
        let interleaved: Vec<f32> = left[skipped..]
            .iter()
            .zip(&right[skipped..])
            .flat_map(|(left, right)| [*left, *right])
            .collect();

        let mut halved = Halved::searching(rate, 2, 2);

        for block in interleaved.chunks(4_096 * 2) {
            halved.note(block);
        }
        halved.finished()
    }

    #[test]
    fn dual_rate_aac_core_is_found_at_even_and_odd_offsets_through_high_band_noise_and_free_ones_are_not()
     {
        (0..HalfRateAac::SHAPES).into_par_iter().for_each(|shape| {
            let core_left = synthesised_blocks(quantised(11), shape);
            let core_right = synthesised_blocks(quantised(23), shape);
            let left = upsampled_with_high_band(&core_left, 101);
            let right = upsampled_with_high_band(&core_right, 202);

            let free_core_left = synthesised_blocks(unquantised(11), shape);
            let free_core_right = synthesised_blocks(unquantised(23), shape);
            let free_left = upsampled_with_high_band(&free_core_left, 303);
            let free_right = upsampled_with_high_band(&free_core_right, 404);

            [0, 1, 300, 301, usize::MAX]
                .into_par_iter()
                .for_each(|skipped| {
                    if skipped == usize::MAX {
                        let steps =
                            halved_stepped(RATE, &free_left, &free_right, 0).expect("weighed");

                        assert!(steps.lattice < 0.01, "{shape} {steps:?}");
                    } else {
                        let steps = halved_stepped(RATE, &left, &right, skipped).expect("weighed");

                        assert!(steps.lattice > 0.15, "{shape} {skipped} {steps:?}");
                        assert!(steps.control < steps.lattice / 10.0, "{steps:?}");
                        assert!(steps.coefficients > 100_000, "{steps:?}");
                        assert_eq!(steps.coding, Coding::Aac);
                        assert_eq!(steps.rate, RATE);
                    }
                });
        });
    }

    #[test]
    fn dual_rate_aac_weighs_only_sbr_rates_and_free_signals_stay_below_the_floor() {
        for rate in [16_000, 22_050, 24_000, 88_200, 96_000, 192_000] {
            let halved = Halved::searching(rate, 2, 2);

            assert!(halved.is_done(), "{rate}");
            assert!(halved.finished().is_none(), "{rate}");
        }

        [32_000_u32, 44_100, 48_000]
            .into_par_iter()
            .for_each(|rate| {
                let mut wandering = Wandering(u64::from(rate) ^ 0x5eed_cafe);
                let frames = 16 * rate as usize;

                let left: Vec<f32> = (0..frames)
                    .map(|_| (wandering.next() as f32 - 0.5) * 0.6)
                    .collect();
                let right: Vec<f32> = (0..frames)
                    .map(|_| (wandering.next() as f32 - 0.5) * 0.6)
                    .collect();

                let steps = halved_stepped(rate, &left, &right, 0).expect("weighed");

                assert_eq!(steps.coding, Coding::Aac);
                assert_eq!(steps.rate, rate);
                assert!(steps.lattice < 0.01, "{rate} {steps:?}");
            });
    }
}
