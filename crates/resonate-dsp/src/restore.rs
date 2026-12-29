use std::{f64::consts::PI, ops::Range, sync::Arc};

use resonate_core::{SampleRate, StreamSpec, eq::Frequency};
use rustfft::{Fft, FftPlanner, num_complex::Complex};

use crate::{ProcessCount, Processor, Result};

#[derive(Clone, Copy, Debug, Default, Hash, PartialEq, Eq)]
pub enum Restoration {
    #[default]
    Off,
    Repair,
    Extend,
}

impl Restoration {
    pub const ALL: [Self; 3] = [Self::Off, Self::Repair, Self::Extend];

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Off => "off",
            Self::Repair => "repair",
            Self::Extend => "extend",
        }
    }

    pub fn named(text: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|kind| kind.as_str() == text)
    }
}

#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq)]
pub enum Tuning {
    Mp3,
    Aac,
    Vorbis,
}

#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq)]
pub struct RestoreConfig {
    pub restoration: Restoration,
    pub tuning: Tuning,
    pub wall: Option<Frequency>,
    pub declared: Option<Frequency>,
}

struct Droop {
    decibels: f64,
    across_hz: f64,
}

struct Holes {
    deeper_than_db: f64,
    filled_below_db: f64,
    a_neighbour_holds_within_db: f64,
    under_the_loudest_db: f64,
}

impl Tuning {
    const fn plausible_walls_hz(self) -> (f64, f64) {
        match self {
            Self::Mp3 => (11_000.0, 20_500.0),
            Self::Aac => (11_000.0, 21_000.0),
            Self::Vorbis => (13_000.0, 21_000.0),
        }
    }

    fn unscaled_band_from_hz(self, rate_hz: u32) -> Option<f64> {
        match self {
            Self::Mp3 => MPEG_ONE_UNSCALED_BAND_FROM_LINE
                .iter()
                .find(|(rate, _)| *rate == rate_hz)
                .map(|(_, line)| line / MPEG_ONE_GRANULE_LINES * f64::from(rate_hz) / 2.0),
            Self::Aac | Self::Vorbis => None,
        }
    }

    const fn wall_under_the_declared_lowpass_hz(self) -> f64 {
        match self {
            Self::Mp3 => 600.0,
            Self::Aac => 200.0,
            Self::Vorbis => 300.0,
        }
    }

    const fn droop(self) -> Droop {
        match self {
            Self::Mp3 => Droop {
                decibels: 2.0,
                across_hz: 1_500.0,
            },
            Self::Aac => Droop {
                decibels: 1.0,
                across_hz: 1_000.0,
            },
            Self::Vorbis => Droop {
                decibels: 1.5,
                across_hz: 1_200.0,
            },
        }
    }

    const fn holes(self) -> Holes {
        match self {
            Self::Mp3 => Holes {
                deeper_than_db: 20.0,
                filled_below_db: 12.0,
                a_neighbour_holds_within_db: 10.0,
                under_the_loudest_db: 12.0,
            },
            Self::Aac => Holes {
                deeper_than_db: 24.0,
                filled_below_db: 18.0,
                a_neighbour_holds_within_db: 6.0,
                under_the_loudest_db: 12.0,
            },
            Self::Vorbis => Holes {
                deeper_than_db: 20.0,
                filled_below_db: 14.0,
                a_neighbour_holds_within_db: 6.0,
                under_the_loudest_db: 16.0,
            },
        }
    }
}

const FRAME_AT_48_KHZ: usize = 1_024;
const HOPS_A_FRAME: usize = 4;
const SYNTHESIS_GAIN: f64 = 2.0 / HOPS_A_FRAME as f64;
const SLICES_REMEMBERED: usize = HOPS_A_FRAME + 1;
const HOPS_BEFORE_A_WINDOW_IS_WHOLE: u64 = HOPS_A_FRAME as u64 - 1;
const LONG_TERM_SECONDS: f64 = 3.0;
const HOLE_MEMORY_SLICES: usize = 17;
const LOOK_FOR_A_WALL_AFTER_SECONDS: f64 = 0.25;
const LOOK_FOR_A_WALL_EVERY_SECONDS: f64 = 0.25;
const WALL_LOCKS_AFTER_SECONDS: f64 = 1.5;
const WALL_MOVES_PAST_HZ: f64 = 300.0;
const RESTORATION_FADES_OVER_SECONDS: f64 = 0.25;
const BAND_HZ: f64 = 100.0;
const BELOW_A_WALL_HZ: f64 = 1_000.0;
const ABOVE_A_WALL_FROM_HZ: f64 = 200.0;
const A_DECLARED_WALL_LIES_FROM_HZ: f64 = -200.0;
const A_DECLARED_WALL_LIES_TO_HZ: f64 = 1_000.0;
const MPEG_ONE_GRANULE_LINES: f64 = 576.0;
const MPEG_ONE_UNSCALED_BAND_FROM_LINE: [(u32, f64); 3] =
    [(32_000, 550.0), (44_100, 418.0), (48_000, 384.0)];
const AN_UNSCALED_BANDS_WALL_WITHIN_HZ: f64 = 400.0;
const EDGE_WITHIN_DB: f64 = 10.0;
const REFERENCE_FROM_HZ: f64 = 2_000.0;
const REFERENCE_TO_HZ: f64 = 10_000.0;
const QUIETEST_REFERENCE_DB: f64 = -100.0;
const HIGHEST_FILLED_NYQUISTS: f64 = 0.97;
const HOLES_FROM_HZ: f64 = 4_000.0;
const HOLE_RUN_HZ: f64 = 450.0;
const NEIGHBOUR_BINS: usize = 4;
const BITS_TO_SPARE_FROM_A_DECLARED_HZ: f64 = 18_000.0;
const A_RUN_DEEPER_THAN_ITS_BINS_DB: f64 = 6.0;
const HOLES_WITHIN_DB_OF_THE_LOUDEST: f64 = 60.0;
const HOLES_ONLY_WHILE_THE_SLICE_HOLDS_DB: f64 = 6.0;
const FILL_FADES_OVER_SLICES: usize = 4;
const EXTRA_ROLLOFF_DB_PER_OCTAVE: f64 = 12.0;
const UNDER_THE_EDGE_DB: f64 = 6.0;
const STEEPEST_SLOPE_DB_PER_OCTAVE: f64 = -24.0;
const PATCH_UNDER_ITS_SOURCE_DB: f64 = 3.0;
const CROSSFADE_HZ: f64 = 500.0;
const SLOPE_FROM_WALLS: f64 = 0.5;
const SLOPE_TO_WALLS: f64 = 0.95;
const EDGE_FROM_WALLS: f64 = 0.9;
const EDGE_TO_WALLS: f64 = 0.97;
const SILENT_POWER: f64 = 1e-30;
const STRIDES_A_HOP: usize = 8;
const SHORT_WINDOW_IS_A_HOP_DIVIDED_BY: usize = 2;
const SHORT_MEMORY_STRIDES: usize = 17;
const SHORT_STEADY_REFRESHED_EVERY_STRIDES: usize = 2;
const SHORT_HOLE_RUN_HZ: f64 = 1_000.0;
const SHORT_HOLES_WITHIN_DB_OF_THE_LOUDEST: f64 = 40.0;
const SHORT_HOLES_ONLY_WHILE_THE_WINDOW_HOLDS_DB: f64 = 12.0;
const SHORT_HOLE_RETURNS_WITHIN_DB: f64 = 10.0;
const HOLE_RETURNS_WITHIN_DB: f64 = 10.0;
const HANN_POWER: f64 = 3.0 / 8.0;
const SHORT_FILL_COMPENSATES_THE_OVERLAP: f64 = 2.0;
const RECENT_SECONDS: f64 = 0.5;
const WALL_FOLLOWED_AFTER_LOOKS: u32 = 8;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Hole {
    Clear,
    Candidate,
    Fresh,
    Confirmed,
}

#[derive(Clone, Copy)]
enum Heard {
    LongTerm,
    Recent,
}

#[derive(Clone, Copy)]
struct Cliff {
    drops_db: f64,
    below_within_db: f64,
}

const A_CLIFF_ANYWHERE: Cliff = Cliff {
    drops_db: 27.0,
    below_within_db: 50.0,
};
const A_CLIFF_WHERE_THE_ENCODER_DECLARED_ONE: Cliff = Cliff {
    drops_db: 20.0,
    below_within_db: 60.0,
};

#[derive(Clone, Copy)]
struct Search {
    from: usize,
    below: usize,
    run: usize,
    deeper: f64,
    deepest: f64,
    within_db_of_the_loudest: f64,
    under_the_loudest_db: Option<f64>,
    a_neighbour_holds_within_db: f64,
    while_it_holds_db: f64,
}

impl Search {
    const fn neighbours_from(from: usize) -> usize {
        from.saturating_sub(NEIGHBOUR_BINS + 1)
    }

    fn stands_alone(&self, spectrum: &[Complex<f64>], steady: &[f64], hole: &Range<usize>) -> bool {
        let beneath = Self::neighbours_from(hole.start)..hole.start.saturating_sub(1);
        let above = hole.end + 1..hole.end + 1 + NEIGHBOUR_BINS;
        let holds = power_of(-self.a_neighbour_holds_within_db);
        let is_held = |side: Range<usize>| {
            power_within(spectrum, side.clone()) >= summed_within(steady, side) * holds
        };

        is_held(beneath) || (above.end <= self.below && is_held(above))
    }
}

struct Voice {
    history: Vec<f64>,
    accumulated: Vec<f64>,
    heard: Vec<f64>,
    heard_at: usize,
    steady: Vec<f64>,
    hollow_levels: Vec<f64>,
    hollow_at: usize,
    slice_states: [Hole; SLICES_REMEMBERED],
    short_heard: Vec<f64>,
    short_heard_at: usize,
    short_steady: Vec<f64>,
    short_levels: Vec<f64>,
    short_states: [Hole; SLICES_REMEMBERED * STRIDES_A_HOP],
}

impl Voice {
    fn steady_of(&self, bin: usize, bins: usize) -> f64 {
        let mut kept = [0.0; HOLE_MEMORY_SLICES];

        for (slice, slot) in kept.iter_mut().enumerate() {
            *slot = self
                .heard
                .get(slice * bins + bin)
                .copied()
                .unwrap_or_default();
        }

        let (_, middle, _) = kept.select_nth_unstable_by(HOLE_MEMORY_SLICES / 2, f64::total_cmp);
        *middle
    }

    fn short_steady_of(&self, bin: usize, bins: usize) -> f64 {
        let mut kept = [0.0; SHORT_MEMORY_STRIDES];

        for (stride, slot) in kept.iter_mut().enumerate() {
            *slot = self
                .short_heard
                .get(stride * bins + bin)
                .copied()
                .unwrap_or_default();
        }

        let (_, middle, _) = kept.select_nth_unstable_by(SHORT_MEMORY_STRIDES / 2, f64::total_cmp);
        *middle
    }

    fn short_at(&self, age: usize, stride: usize) -> Hole {
        self.short_states
            .get(self.row_aged(age) * STRIDES_A_HOP + stride)
            .copied()
            .unwrap_or(Hole::Clear)
    }

    fn row_aged(&self, age: usize) -> usize {
        (self.hollow_at + SLICES_REMEMBERED - age % SLICES_REMEMBERED) % SLICES_REMEMBERED
    }

    fn slice_aged(&self, age: usize) -> Hole {
        self.slice_states
            .get(self.row_aged(age))
            .copied()
            .unwrap_or(Hole::Clear)
    }

    fn marks_a_hole_aged(&self, age: usize) -> bool {
        self.slice_aged(age) != Hole::Clear
    }

    fn fills_a_hole_aged(&self, age: usize) -> bool {
        matches!(self.slice_aged(age), Hole::Fresh | Hole::Confirmed)
    }

    fn clear(&mut self) {
        self.history.fill(0.0);
        self.accumulated.fill(0.0);
        self.heard.fill(0.0);
        self.heard_at = 0;
        self.steady.fill(0.0);
        self.hollow_levels.fill(0.0);
        self.hollow_at = 0;
        self.slice_states = [Hole::Clear; SLICES_REMEMBERED];
        self.short_heard.fill(0.0);
        self.short_heard_at = 0;
        self.short_steady.fill(0.0);
        self.short_levels.fill(0.0);
        self.short_states = [Hole::Clear; SLICES_REMEMBERED * STRIDES_A_HOP];
    }
}

struct Slicing {
    forward: Arc<dyn Fft<f64>>,
    window: Vec<f64>,
    spectrum: Vec<Complex<f64>>,
}

pub struct Restore {
    config: RestoreConfig,
    channels: usize,
    rate: f64,
    size: usize,
    hop: usize,
    window: Vec<f64>,
    forward: Option<Arc<dyn Fft<f64>>>,
    inverse: Option<Arc<dyn Fft<f64>>>,
    slicing: Option<Slicing>,
    short: usize,
    stride: usize,
    short_slicing: Option<Slicing>,
    short_inverse: Option<Arc<dyn Fft<f64>>>,
    short_fill: Vec<Complex<f64>>,
    spectrum: Vec<Complex<f64>>,
    fill: Vec<Complex<f64>>,
    scratch: Vec<Complex<f64>>,
    voices: Vec<Voice>,
    long_term: Vec<f64>,
    recent: Vec<f64>,
    heard_this_hop: Vec<f64>,
    bands: Vec<f64>,
    envelope: Vec<f64>,
    filled: usize,
    hops: u64,
    hops_before_a_window_is_whole: u64,
    wall_bin: Option<usize>,
    masters_top: Option<usize>,
    moving_to: Option<usize>,
    wall_locked: bool,
    following: Option<(usize, u32)>,
    presence: f64,
    presence_step: f64,
    noise: u64,
    taken: u64,
    emitted: u64,
    preroll: u64,
    long_term_step: f64,
    recent_step: f64,
    silence: Vec<f64>,
}

fn frame_size_at(rate: SampleRate) -> usize {
    ((FRAME_AT_48_KHZ as f64 * f64::from(rate.hz()) / 48_000.0).round() as usize)
        .next_power_of_two()
        .max(HOPS_A_FRAME * 2)
}

impl Restore {
    pub fn frames_out_at_most(rate: SampleRate, frames_in: usize) -> usize {
        frames_in + frame_size_at(rate) / HOPS_A_FRAME
    }

    pub fn new(config: RestoreConfig) -> Self {
        Self {
            config,
            channels: 1,
            rate: 48_000.0,
            size: 0,
            hop: 0,
            window: Vec::new(),
            forward: None,
            inverse: None,
            slicing: None,
            short: 0,
            stride: 0,
            short_slicing: None,
            short_inverse: None,
            short_fill: Vec::new(),
            spectrum: Vec::new(),
            fill: Vec::new(),
            scratch: Vec::new(),
            voices: Vec::new(),
            long_term: Vec::new(),
            recent: Vec::new(),
            heard_this_hop: Vec::new(),
            bands: Vec::new(),
            envelope: Vec::new(),
            filled: 0,
            hops: 0,
            hops_before_a_window_is_whole: HOPS_BEFORE_A_WINDOW_IS_WHOLE,
            wall_bin: None,
            masters_top: None,
            moving_to: None,
            wall_locked: false,
            following: None,
            presence: 0.0,
            presence_step: 1.0,
            noise: 0x9E37_79B9_7F4A_7C15,
            taken: 0,
            emitted: 0,
            preroll: 0,
            long_term_step: 1.0,
            recent_step: 1.0,
            silence: Vec::new(),
        }
    }

    pub fn wall(&self) -> Option<Frequency> {
        self.moving_to
            .or(self.wall_bin)
            .and_then(|bin| Frequency::from_hertz(self.hertz_of(bin)).ok())
    }

    fn studied_wall(&self) -> Option<usize> {
        self.config.wall.and_then(|wall| {
            let hertz = wall.hertz();
            let (lowest, highest) = self.config.tuning.plausible_walls_hz();
            (lowest..=highest)
                .contains(&hertz)
                .then(|| self.bin_of(hertz))
        })
    }

    fn is_the_masters_own_lowpass(&self, wall: usize) -> bool {
        let hertz = self.hertz_of(wall);
        let under_the_declared = self.config.declared.is_some_and(|declared| {
            hertz < declared.hertz() - self.config.tuning.wall_under_the_declared_lowpass_hz()
        });
        let at_an_unscaled_band = self
            .config
            .tuning
            .unscaled_band_from_hz(self.rate.round() as u32)
            .is_some_and(|from| (hertz - from).abs() <= AN_UNSCALED_BANDS_WALL_WITHIN_HZ);

        under_the_declared && !at_an_unscaled_band
    }

    fn top_of_the_music(&self) -> usize {
        let top = self.highest_bin();
        self.wall_bin.or(self.masters_top).unwrap_or(top).min(top)
    }

    fn hertz_of(&self, bin: usize) -> f64 {
        bin as f64 * self.rate / self.size as f64
    }

    fn bin_of(&self, hertz: f64) -> usize {
        (hertz * self.size as f64 / self.rate).round().max(0.0) as usize
    }

    fn slice_bin_of(&self, hertz: f64) -> usize {
        (hertz * self.hop as f64 / self.rate).round().max(0.0) as usize
    }

    fn slice_bins(&self) -> usize {
        self.hop / 2 + 1
    }

    fn short_bin_of(&self, hertz: f64) -> usize {
        (hertz * self.short as f64 / self.rate).round().max(0.0) as usize
    }

    fn short_bins(&self) -> usize {
        self.short / 2 + 1
    }

    fn highest_bin(&self) -> usize {
        self.bin_of(HIGHEST_FILLED_NYQUISTS * self.rate / 2.0)
            .min(self.size / 2)
    }

    fn push(&mut self, frame: &[f64], output: &mut [f64], produced: &mut usize) {
        let at = self.size - self.hop + self.filled;

        for (voice, sample) in self.voices.iter_mut().zip(frame) {
            if let Some(slot) = voice.history.get_mut(at) {
                *slot = *sample;
            }
        }

        self.filled += 1;

        if self.filled == self.hop {
            self.run_a_hop(output, produced);
        }
    }

    fn run_a_hop(&mut self, output: &mut [f64], produced: &mut usize) {
        self.filled = 0;
        self.hops += 1;
        self.heard_this_hop.fill(0.0);

        for channel in 0..self.channels {
            self.look_for_holes(channel);
            self.look_for_short_holes(channel);
            self.confirm_holes(channel);
            self.confirm_short_holes(channel);
            self.reshape(channel);
            self.fill_the_holes(channel);
            self.fill_the_short_holes(channel);
        }

        self.note();
        self.look_for_a_wall();
        self.walk_the_presence();
        self.shape_the_envelope();

        let (hop, channels) = (self.hop, self.channels);

        for offset in 0..hop {
            self.taken_out(offset, output, produced, channels);
        }

        for voice in &mut self.voices {
            voice.history.copy_within(hop.., 0);
            voice.accumulated.copy_within(hop.., 0);

            let size = voice.accumulated.len();

            if let Some(vacated) = voice.accumulated.get_mut(size - hop..) {
                vacated.fill(0.0);
            }
        }
    }

    fn taken_out(
        &mut self,
        offset: usize,
        output: &mut [f64],
        produced: &mut usize,
        channels: usize,
    ) {
        if self.preroll > 0 {
            self.preroll -= 1;
            return;
        }

        if self.emitted >= self.taken {
            return;
        }

        let Some(slot) = output.get_mut(*produced * channels..(*produced + 1) * channels) else {
            return;
        };

        for (sample, voice) in slot.iter_mut().zip(&self.voices) {
            *sample = voice.accumulated.get(offset).copied().unwrap_or_default();
        }

        *produced += 1;
        self.emitted += 1;
    }

    const fn least_held(&self) -> usize {
        self.size - self.hop
    }

    fn whole_windows_heard(&self) -> u64 {
        self.hops.saturating_sub(self.hops_before_a_window_is_whole)
    }

    fn note(&mut self) {
        let whole = self.whole_windows_heard();

        if whole == 0 {
            return;
        }

        let step = self.long_term_step.max((whole as f64).recip());
        let recent_step = self.recent_step.max((whole as f64).recip());
        let share = (self.channels as f64).recip();

        for (long, heard) in self.long_term.iter_mut().zip(&self.heard_this_hop) {
            *long += (heard * share - *long) * step;
        }

        for (recent, heard) in self.recent.iter_mut().zip(&self.heard_this_hop) {
            *recent += (heard * share - *recent) * recent_step;
        }
    }

    fn look_for_a_wall(&mut self) {
        if self.config.restoration == Restoration::Off {
            return;
        }

        let heard = self.hops as f64 * self.hop as f64 / self.rate;
        let every = (LOOK_FOR_A_WALL_EVERY_SECONDS * self.rate / self.hop as f64).max(1.0) as u64;

        if heard < LOOK_FOR_A_WALL_AFTER_SECONDS || !self.hops.is_multiple_of(every) {
            return;
        }

        if self.wall_locked {
            self.follow_the_wall();
            return;
        }

        let Some(found) = self.wall_in_what_was_heard(Heard::LongTerm) else {
            return;
        };

        let held = self.moving_to.or(self.wall_bin);
        let moves = held.is_none_or(|held| {
            (self.hertz_of(held) - self.hertz_of(found)).abs() > WALL_MOVES_PAST_HZ
        });

        if self.is_the_masters_own_lowpass(found) {
            self.masters_top = Some(found);
        } else if moves {
            match self.wall_bin {
                None => self.wall_bin = Some(found),
                Some(_) => self.moving_to = Some(found),
            }
        }

        self.wall_locked = heard >= WALL_LOCKS_AFTER_SECONDS;
    }

    fn follow_the_wall(&mut self) {
        let held = self.moving_to.or(self.wall_bin);
        let found = self
            .wall_in_what_was_heard(Heard::Recent)
            .filter(|found| !self.is_the_masters_own_lowpass(*found));
        let moved = found.filter(|found| {
            held.is_none_or(|held| {
                (self.hertz_of(held) - self.hertz_of(*found)).abs() > WALL_MOVES_PAST_HZ
            })
        });
        let Some(moved) = moved else {
            self.following = None;
            return;
        };
        let looks = match self.following {
            Some((candidate, looks))
                if (self.hertz_of(candidate) - self.hertz_of(moved)).abs()
                    <= WALL_MOVES_PAST_HZ =>
            {
                looks + 1
            }

            _ => 1,
        };
        if looks >= WALL_FOLLOWED_AFTER_LOOKS {
            self.moving_to = Some(moved);
            self.following = None;
        } else {
            self.following = Some((moved, looks));
        }
    }

    fn wall_in_what_was_heard(&mut self, heard: Heard) -> Option<usize> {
        let spectrum = match heard {
            Heard::LongTerm => &self.long_term,
            Heard::Recent => &self.recent,
        };
        let band_bins = self.bin_of(BAND_HZ).max(1);
        let top = self.highest_bin();

        self.bands.clear();

        let mut start = 0;

        while start + band_bins <= top {
            let power: f64 = spectrum
                .get(start..start + band_bins)
                .unwrap_or_default()
                .iter()
                .sum::<f64>()
                / band_bins as f64;

            self.bands.push(decibels_of_power(power));
            start += band_bins;
        }

        let band_hz = self.hertz_of(band_bins);
        let band_of = |hertz: f64| (hertz / band_hz) as usize;
        let reference = self
            .bands
            .get(band_of(REFERENCE_FROM_HZ)..band_of(REFERENCE_TO_HZ).min(self.bands.len()))
            .unwrap_or_default()
            .iter()
            .copied()
            .fold(f64::NEG_INFINITY, f64::max);

        if reference < QUIETEST_REFERENCE_DB {
            return None;
        }

        let (lowest, highest) = self.config.tuning.plausible_walls_hz();
        let below = band_of(BELOW_A_WALL_HZ);
        let gap = band_of(ABOVE_A_WALL_FROM_HZ);

        let cliff_of = |wanted: Cliff, among: Range<usize>| {
            among.rev().find(|&band| {
                let under = self
                    .bands
                    .get(band.saturating_sub(below)..band)
                    .unwrap_or_default();
                let over = self.bands.get(band + gap..).unwrap_or_default();

                if under.is_empty() || over.is_empty() {
                    return false;
                }

                let under_level = under.iter().sum::<f64>() / under.len() as f64;
                let over_level = over.iter().copied().fold(f64::NEG_INFINITY, f64::max);
                under_level - over_level >= wanted.drops_db
                    && under_level >= reference - wanted.below_within_db
            })
        };
        let plausible = band_of(lowest)..band_of(highest).min(self.bands.len());
        let where_declared = self.config.declared.map(|declared| {
            let near = |offset: f64| band_of((declared.hertz() + offset).max(0.0));
            near(A_DECLARED_WALL_LIES_FROM_HZ).max(plausible.start)
                ..near(A_DECLARED_WALL_LIES_TO_HZ).min(plausible.end)
        });

        let cliff = cliff_of(A_CLIFF_ANYWHERE, plausible).or_else(|| {
            where_declared.and_then(|near| cliff_of(A_CLIFF_WHERE_THE_ENCODER_DECLARED_ONE, near))
        })?;
        let under = self
            .bands
            .get(cliff.saturating_sub(below)..cliff)
            .unwrap_or_default();
        let under_level = under.iter().sum::<f64>() / under.len().max(1) as f64;

        let last_loud = (cliff.saturating_sub(below)..=cliff)
            .rev()
            .find(|band| {
                self.bands
                    .get(*band)
                    .is_some_and(|level| *level >= under_level - EDGE_WITHIN_DB)
            })
            .unwrap_or(cliff);
        Some((last_loud + 1) * band_bins)
    }

    fn walk_the_presence(&mut self) {
        let wanted = if self.wall_bin.is_some() && self.moving_to.is_none() {
            1.0
        } else {
            0.0
        };

        self.presence = if self.presence < wanted {
            (self.presence + self.presence_step).min(wanted)
        } else {
            (self.presence - self.presence_step).max(wanted)
        };

        if self.presence <= 0.0
            && let Some(moved) = self.moving_to.take()
        {
            self.wall_bin = Some(moved);
        }
    }

    fn shape_the_envelope(&mut self) {
        self.envelope.fill(0.0);

        if self.config.restoration != Restoration::Extend || self.presence <= 0.0 {
            return;
        }

        let Some(wall) = self.wall_bin else {
            return;
        };
        let top = self.highest_bin();

        if wall >= top {
            return;
        }

        let width = top - wall;
        let Some(source_from) = wall.checked_sub(width) else {
            return;
        };

        let wall_hz = self.hertz_of(wall);
        let fit_from = self.bin_of(wall_hz * SLOPE_FROM_WALLS).max(1);
        let fit_to = self.bin_of(wall_hz * SLOPE_TO_WALLS);
        let (mut sx, mut sy, mut sxx, mut sxy, mut count) = (0.0, 0.0, 0.0, 0.0, 0.0);

        for bin in fit_from..fit_to {
            let x = (self.hertz_of(bin) / wall_hz).log2();
            let y = decibels_of_power(self.long_term.get(bin).copied().unwrap_or_default());

            sx += x;
            sy += y;
            sxx += x * x;
            sxy += x * y;
            count += 1.0;
        }

        let spread = count * sxx - sx * sx;

        if count < 2.0 || spread.abs() < f64::EPSILON {
            return;
        }

        let slope = ((count * sxy - sx * sy) / spread).clamp(STEEPEST_SLOPE_DB_PER_OCTAVE, 0.0);

        let edge_from = self.bin_of(wall_hz * EDGE_FROM_WALLS);
        let edge_to = self.bin_of(wall_hz * EDGE_TO_WALLS).max(edge_from + 1);

        let edge_db = decibels_of_power(
            self.long_term
                .get(edge_from..edge_to)
                .unwrap_or_default()
                .iter()
                .sum::<f64>()
                / (edge_to - edge_from) as f64,
        ) - UNDER_THE_EDGE_DB;

        let crossfade = self.bin_of(CROSSFADE_HZ).max(1);

        for bin in wall..top {
            let source = source_from + (bin - wall);
            let hertz = self.hertz_of(bin);
            let wanted_db =
                edge_db + (slope - EXTRA_ROLLOFF_DB_PER_OCTAVE) * (hertz / wall_hz).log2();
            let source_db =
                decibels_of_power(self.long_term.get(source).copied().unwrap_or_default());

            let gain = gain_of(wanted_db - source_db).min(gain_of(-PATCH_UNDER_ITS_SOURCE_DB));
            let into = (bin - wall) as f64 / crossfade as f64;
            let faded = if into < 1.0 {
                0.5 - 0.5 * (PI * into).cos()
            } else {
                1.0
            };

            if let Some(slot) = self.envelope.get_mut(bin) {
                *slot = gain * faded * self.presence;
            }
        }
    }

    fn a_hole_lies_under_the_loudest_db(&self) -> Option<f64> {
        self.config
            .declared
            .filter(|declared| declared.hertz() >= BITS_TO_SPARE_FROM_A_DECLARED_HZ)
            .map(|_| self.config.tuning.holes().under_the_loudest_db)
    }

    fn holes_below(&self) -> usize {
        self.slice_bin_of(self.hertz_of(self.top_of_the_music()))
            .min(self.slice_bins())
    }

    fn look_for_holes(&mut self, channel: usize) {
        let from = self.slice_bin_of(HOLES_FROM_HZ);
        let below = self.holes_below();
        let bins = self.slice_bins();
        let run = (HOLE_RUN_HZ * self.hop as f64 / self.rate).ceil().max(1.0) as usize;
        let holes = self.config.tuning.holes();
        let under_the_loudest_db = self.a_hole_lies_under_the_loudest_db();
        let (size, hop) = (self.size, self.hop);
        let (Some(slicing), Some(voice)) = (self.slicing.as_mut(), self.voices.get_mut(channel))
        else {
            return;
        };

        let newest = voice.history.get(size - hop..).unwrap_or_default();

        for ((bin, sample), weight) in slicing.spectrum.iter_mut().zip(newest).zip(&slicing.window)
        {
            *bin = Complex::new(sample * weight, 0.0);
        }

        slicing
            .forward
            .process_with_scratch(&mut slicing.spectrum, &mut self.scratch);

        for bin in Search::neighbours_from(from)..below {
            let steady = voice.steady_of(bin, bins);

            if let Some(slot) = voice.steady.get_mut(bin) {
                *slot = steady;
            }
        }

        voice.hollow_at = (voice.hollow_at + 1) % SLICES_REMEMBERED;

        let row = voice.hollow_at * bins;

        if let Some(cleared) = voice.hollow_levels.get_mut(row..row + bins) {
            cleared.fill(0.0);
        }

        let search = Search {
            from,
            below,
            run,
            deeper: power_of(-holes.deeper_than_db),
            deepest: power_of(-holes.deeper_than_db - A_RUN_DEEPER_THAN_ITS_BINS_DB),
            under_the_loudest_db,
            a_neighbour_holds_within_db: holes.a_neighbour_holds_within_db,
            within_db_of_the_loudest: HOLES_WITHIN_DB_OF_THE_LOUDEST,
            while_it_holds_db: HOLES_ONLY_WHILE_THE_SLICE_HOLDS_DB,
        };
        let mut holds_a_hole = false;

        hollow_runs(&slicing.spectrum, &voice.steady, search, |widened| {
            if let Some(levels) = voice
                .hollow_levels
                .get_mut(row + widened.start..row + widened.end)
                && let Some(steady) = voice.steady.get(widened)
            {
                levels.copy_from_slice(steady);
                holds_a_hole = true;
            }
        });

        if let Some(state) = voice.slice_states.get_mut(voice.hollow_at) {
            *state = if holds_a_hole {
                Hole::Candidate
            } else {
                Hole::Clear
            };
        }

        let kept = voice.heard_at * bins;

        for (slot, bin) in voice
            .heard
            .get_mut(kept..kept + bins)
            .unwrap_or_default()
            .iter_mut()
            .zip(&slicing.spectrum)
        {
            *slot = bin.norm_sqr();
        }

        voice.heard_at = (voice.heard_at + 1) % HOLE_MEMORY_SLICES;
    }

    fn confirm_holes(&mut self, channel: usize) {
        let bins = self.slice_bins();
        let returns = power_of(-HOLE_RETURNS_WITHIN_DB);
        let Some(voice) = self.voices.get_mut(channel) else {
            return;
        };
        let newest = (voice.heard_at + HOLE_MEMORY_SLICES - 1) % HOLE_MEMORY_SLICES;

        for age in 1..HOPS_A_FRAME {
            if voice.slice_aged(age) != Hole::Candidate {
                continue;
            }

            let row = voice.row_aged(age);
            let levels = voice
                .hollow_levels
                .get(row * bins..(row + 1) * bins)
                .unwrap_or_default();
            let heard = voice
                .heard
                .get(newest * bins..(newest + 1) * bins)
                .unwrap_or_default();
            let (expected, now) = levels
                .iter()
                .zip(heard)
                .filter(|(level, _)| **level > 0.0)
                .fold((0.0, 0.0), |(expected, now), (level, heard)| {
                    (expected + level, now + heard)
                });

            if now >= expected * returns
                && let Some(state) = voice.slice_states.get_mut(row)
            {
                *state = Hole::Fresh;
            }
        }
    }

    fn short_holes_below(&self) -> usize {
        self.short_bin_of(self.hertz_of(self.top_of_the_music()))
            .min(self.short_bins())
    }

    fn look_for_short_holes(&mut self, channel: usize) {
        let bins = self.short_bins();
        let holes = self.config.tuning.holes();
        let under_the_loudest_db = self.a_hole_lies_under_the_loudest_db();

        let search = Search {
            from: self.short_bin_of(HOLES_FROM_HZ),
            below: self.short_holes_below(),
            run: (SHORT_HOLE_RUN_HZ * self.short as f64 / self.rate)
                .ceil()
                .max(1.0) as usize,
            deeper: power_of(-holes.deeper_than_db),
            deepest: power_of(-holes.deeper_than_db - A_RUN_DEEPER_THAN_ITS_BINS_DB),
            under_the_loudest_db,
            a_neighbour_holds_within_db: holes.a_neighbour_holds_within_db,
            within_db_of_the_loudest: SHORT_HOLES_WITHIN_DB_OF_THE_LOUDEST,
            while_it_holds_db: SHORT_HOLES_ONLY_WHILE_THE_WINDOW_HOLDS_DB,
        };
        let (size, hop, short, stride) = (self.size, self.hop, self.short, self.stride);
        let (Some(slicing), Some(voice)) =
            (self.short_slicing.as_mut(), self.voices.get_mut(channel))
        else {
            return;
        };

        let row = voice.hollow_at * STRIDES_A_HOP;

        if let Some(states) = voice.short_states.get_mut(row..row + STRIDES_A_HOP) {
            states.fill(Hole::Clear);
        }

        if let Some(levels) = voice
            .short_levels
            .get_mut(row * bins..(row + STRIDES_A_HOP) * bins)
        {
            levels.fill(0.0);
        }

        for in_the_hop in 0..STRIDES_A_HOP {
            let end = size - hop + stride * (in_the_hop + 1);
            let newest = voice.history.get(end - short..end).unwrap_or_default();

            for ((bin, sample), weight) in
                slicing.spectrum.iter_mut().zip(newest).zip(&slicing.window)
            {
                *bin = Complex::new(sample * weight, 0.0);
            }

            slicing
                .forward
                .process_with_scratch(&mut slicing.spectrum, &mut self.scratch);

            if in_the_hop.is_multiple_of(SHORT_STEADY_REFRESHED_EVERY_STRIDES) {
                for bin in Search::neighbours_from(search.from)..search.below {
                    let steady = voice.short_steady_of(bin, bins);

                    if let Some(slot) = voice.short_steady.get_mut(bin) {
                        *slot = steady;
                    }
                }
            }

            let at = (row + in_the_hop) * bins;
            let mut holds_a_hole = false;

            hollow_runs(&slicing.spectrum, &voice.short_steady, search, |widened| {
                if let Some(levels) = voice
                    .short_levels
                    .get_mut(at + widened.start..at + widened.end)
                    && let Some(steady) = voice.short_steady.get(widened)
                {
                    levels.copy_from_slice(steady);
                    holds_a_hole = true;
                }
            });

            if holds_a_hole && let Some(state) = voice.short_states.get_mut(row + in_the_hop) {
                *state = Hole::Candidate;
            }

            let kept = voice.short_heard_at * bins;

            for (slot, bin) in voice
                .short_heard
                .get_mut(kept..kept + bins)
                .unwrap_or_default()
                .iter_mut()
                .zip(&slicing.spectrum)
            {
                *slot = bin.norm_sqr();
            }

            voice.short_heard_at = (voice.short_heard_at + 1) % SHORT_MEMORY_STRIDES;
        }
    }

    fn confirm_short_holes(&mut self, channel: usize) {
        let bins = self.short_bins();

        if self.short_slicing.is_none() {
            return;
        }

        let returns = power_of(-SHORT_HOLE_RETURNS_WITHIN_DB);
        let strides_a_window = self.short / self.stride;
        let Some(voice) = self.voices.get_mut(channel) else {
            return;
        };
        let row = voice.row_aged(1) * STRIDES_A_HOP;

        for in_the_hop in 0..STRIDES_A_HOP {
            if voice.short_states.get(row + in_the_hop) != Some(&Hole::Candidate) {
                continue;
            }

            let after = in_the_hop + strides_a_window;
            let behind_the_newest = 2 * STRIDES_A_HOP - 1 - after;
            let heard_at = (voice.short_heard_at + SHORT_MEMORY_STRIDES - 1 - behind_the_newest)
                % SHORT_MEMORY_STRIDES;
            let levels = voice
                .short_levels
                .get((row + in_the_hop) * bins..(row + in_the_hop + 1) * bins)
                .unwrap_or_default();
            let heard = voice
                .short_heard
                .get(heard_at * bins..(heard_at + 1) * bins)
                .unwrap_or_default();
            let (expected, now) = levels
                .iter()
                .zip(heard)
                .filter(|(level, _)| **level > 0.0)
                .fold((0.0, 0.0), |(expected, now), (level, heard)| {
                    (expected + level, now + heard)
                });

            let settled = if now >= expected * returns {
                Hole::Fresh
            } else {
                Hole::Clear
            };

            if let Some(state) = voice.short_states.get_mut(row + in_the_hop) {
                *state = settled;
            }
        }
    }

    fn fill_the_short_holes(&mut self, channel: usize) {
        if self.short_slicing.is_none() {
            return;
        }

        for age in 1..HOPS_A_FRAME {
            for in_the_hop in 0..STRIDES_A_HOP {
                let Some(voice) = self.voices.get(channel) else {
                    return;
                };
                let state = voice.short_at(age, in_the_hop);

                if matches!(state, Hole::Clear | Hole::Candidate) || voice.marks_a_hole_aged(age) {
                    continue;
                }

                let windows = if state == Hole::Fresh {
                    0..HOPS_A_FRAME
                } else {
                    0..1
                };

                for window in windows {
                    self.fill_a_short_hole(channel, age, in_the_hop, window);
                }

                if let Some(voice) = self.voices.get_mut(channel) {
                    let at = voice.row_aged(age) * STRIDES_A_HOP + in_the_hop;

                    if let Some(settled) = voice.short_states.get_mut(at) {
                        *settled = Hole::Confirmed;
                    }
                }
            }
        }
    }

    fn fill_a_short_hole(&mut self, channel: usize, age: usize, in_the_hop: usize, window: usize) {
        let filled = gain_of(-self.config.tuning.holes().filled_below_db);
        let bins = self.short_bins();
        let (size, hop, short, stride) = (self.size, self.hop, self.short, self.stride);
        let Some(voice) = self.voices.get_mut(channel) else {
            return;
        };

        let at = (voice.row_aged(age) * STRIDES_A_HOP + in_the_hop) * bins;
        let levels = voice.short_levels.get(at..at + bins).unwrap_or_default();

        self.short_fill.fill(Complex::new(0.0, 0.0));

        for (bin, level) in levels.iter().enumerate().take(bins - 1).skip(1) {
            if *level > 0.0 {
                let amplitude =
                    filled * (level * SHORT_FILL_COMPENSATES_THE_OVERLAP / HANN_POWER).sqrt();
                let angle = 2.0 * PI * drawn(&mut self.noise);

                if let Some(slot) = self.short_fill.get_mut(bin) {
                    *slot = Complex::from_polar(amplitude, angle);
                }
            }
        }

        mirror(&mut self.short_fill);

        if let Some(inverse) = self.short_inverse.as_ref() {
            inverse.process_with_scratch(&mut self.short_fill, &mut self.scratch);
        }

        let unscaled = SYNTHESIS_GAIN / short as f64;
        let end = (size - (age + 1) * hop + stride * (in_the_hop + 1)) as isize;
        let start = end - short as isize;

        for (offset, noise) in self.short_fill.iter().enumerate() {
            let held = start + offset as isize;
            let weighed = held + (window * hop) as isize;

            let (Ok(held), Ok(weighed)) = (usize::try_from(held), usize::try_from(weighed)) else {
                continue;
            };
            let cell = (PI * (offset as f64 + 0.5) / short as f64).sin();
            let weight = self.window.get(weighed).copied().unwrap_or_default();

            if let Some(slot) = voice.accumulated.get_mut(held) {
                *slot += noise.re * cell * weight * unscaled;
            }
        }
    }

    fn reshape(&mut self, channel: usize) {
        let Some(voice) = self.voices.get(channel) else {
            return;
        };

        for ((bin, sample), weight) in self
            .spectrum
            .iter_mut()
            .zip(&voice.history)
            .zip(&self.window)
        {
            *bin = Complex::new(sample * weight, 0.0);
        }

        if let Some(forward) = self.forward.as_ref() {
            forward.process_with_scratch(&mut self.spectrum, &mut self.scratch);
        }

        for (heard, bin) in self.heard_this_hop.iter_mut().zip(&self.spectrum) {
            *heard += bin.norm_sqr();
        }

        let top = self.highest_bin();

        if let Some(wall) = self.wall_bin {
            self.lift_the_droop(wall, &self.config.tuning.droop());
            self.patch_above(wall, top);
        }

        mirror(&mut self.spectrum);

        if let Some(inverse) = self.inverse.as_ref() {
            inverse.process_with_scratch(&mut self.spectrum, &mut self.scratch);
        }

        let unscaled = SYNTHESIS_GAIN / self.size as f64;
        let Some(voice) = self.voices.get_mut(channel) else {
            return;
        };

        for ((held, bin), weight) in voice
            .accumulated
            .iter_mut()
            .zip(&self.spectrum)
            .zip(&self.window)
        {
            *held += bin.re * weight * unscaled;
        }
    }

    fn lift_the_droop(&mut self, wall: usize, droop: &Droop) {
        let wall_hz = self.hertz_of(wall);
        let from = self.bin_of(wall_hz - droop.across_hz);

        for bin in from..wall {
            let across = (self.hertz_of(bin) - (wall_hz - droop.across_hz)) / droop.across_hz;
            let lift = gain_of(droop.decibels * across * across * self.presence);

            if let Some(slot) = self.spectrum.get_mut(bin) {
                *slot *= lift;
            }
        }
    }

    fn fill_the_holes(&mut self, channel: usize) {
        let Some(voice) = self.voices.get(channel) else {
            return;
        };

        if !(0..HOPS_A_FRAME).any(|age| voice.fills_a_hole_aged(age)) {
            return;
        }

        for slice in 0..HOPS_A_FRAME {
            let age = HOPS_A_FRAME - 1 - slice;
            let Some(voice) = self.voices.get(channel) else {
                return;
            };

            let windows = match voice.slice_aged(age) {
                Hole::Fresh => 0..=age,
                Hole::Confirmed => 0..=0,
                Hole::Clear | Hole::Candidate => continue,
            };

            for window in windows {
                self.fill_a_slice(channel, slice, window);
            }

            if let Some(voice) = self.voices.get_mut(channel) {
                let row = voice.row_aged(age);

                if let Some(settled) = voice.slice_states.get_mut(row) {
                    *settled = Hole::Confirmed;
                }
            }
        }
    }

    fn fill_a_slice(&mut self, channel: usize, slice: usize, window: usize) {
        let filled = gain_of(-self.config.tuning.holes().filled_below_db);
        let bins = self.slice_bins();
        let (size, hop) = (self.size, self.hop);
        let half = size / 2;

        let widened = (size / hop) as f64;
        let Some(voice) = self.voices.get_mut(channel) else {
            return;
        };
        let age = HOPS_A_FRAME - 1 - slice;

        let row_index = voice.row_aged(age);
        let reaching = hop / 2;
        let lead = if voice.fills_a_hole_aged(age + 1) {
            0
        } else {
            reaching
        };
        let trail = if age > 0 && voice.fills_a_hole_aged(age - 1) {
            0
        } else {
            reaching
        };
        let row = voice
            .hollow_levels
            .get(row_index * bins..(row_index + 1) * bins)
            .unwrap_or_default();

        self.fill.fill(Complex::new(0.0, 0.0));

        for (slice_bin, steady) in row.iter().enumerate().filter(|(_, level)| **level > 0.0) {
            let level = (steady * widened).sqrt() * filled;
            let from = (slice_bin * HOPS_A_FRAME)
                .saturating_sub(HOPS_A_FRAME / 2)
                .max(1);
            let to = (slice_bin * HOPS_A_FRAME + HOPS_A_FRAME / 2).min(half);

            for bin in from..to {
                let angle = 2.0 * PI * drawn(&mut self.noise);

                if let Some(slot) = self.fill.get_mut(bin) {
                    *slot = Complex::from_polar(level, angle);
                }
            }
        }

        mirror(&mut self.fill);

        if let Some(inverse) = self.inverse.as_ref() {
            inverse.process_with_scratch(&mut self.fill, &mut self.scratch);
        }

        let unscaled = SYNTHESIS_GAIN / size as f64;
        let ramp = (hop / FILL_FADES_OVER_SLICES).max(1);
        let starts = (slice * hop) as f64 - lead as f64;
        let ends = ((slice + 1) * hop + trail) as f64;
        let first = (slice * hop).saturating_sub(lead + ramp / 2);
        let last = ((slice + 1) * hop + trail + ramp / 2).min(size);
        let half_a_ramp = (ramp / 2) as f64;

        for at in first..last {
            let rising = (at as f64 + half_a_ramp + 0.5 - starts) / ramp as f64;
            let falling = (ends + half_a_ramp - at as f64 - 0.5) / ramp as f64;

            let masked = rising.clamp(0.0, 1.0) * falling.clamp(0.0, 1.0);
            let weight = self
                .window
                .get(at + window * hop)
                .copied()
                .unwrap_or_default();
            let noise = self.fill.get(at).map_or(0.0, |bin| bin.re);

            if let Some(held) = voice.accumulated.get_mut(at) {
                *held += noise * weight * masked * unscaled;
            }
        }
    }

    fn patch_above(&mut self, wall: usize, top: usize) {
        if wall >= top {
            return;
        }

        let width = top - wall;
        let Some(source_from) = wall.checked_sub(width) else {
            return;
        };

        for bin in wall..top {
            let gain = self.envelope.get(bin).copied().unwrap_or_default();

            if gain == 0.0 {
                continue;
            }

            let patch = self
                .spectrum
                .get(source_from + (bin - wall))
                .copied()
                .unwrap_or_default();

            if let Some(slot) = self.spectrum.get_mut(bin) {
                *slot += patch * gain;
            }
        }
    }
}

fn hollow_runs(
    spectrum: &[Complex<f64>],
    steady: &[f64],
    search: Search,
    mut marked: impl FnMut(Range<usize>),
) {
    let Search {
        from,
        below,
        run,
        deeper,
        deepest,
        within_db_of_the_loudest,
        under_the_loudest_db,
        while_it_holds_db,
        ..
    } = search;

    let heard = power_within(spectrum, from..below);
    let held = steady.get(from..below).unwrap_or_default();
    let expected: f64 = held.iter().sum();
    let loudest = held.iter().copied().fold(0.0, f64::max);
    let audible = loudest * power_of(-within_db_of_the_loudest);
    let as_loud_as_a_hole_is =
        under_the_loudest_db.map_or(f64::INFINITY, |under| loudest * power_of(-under));

    if heard < expected * power_of(-while_it_holds_db) {
        return;
    }

    let mut run_from = None;

    for bin in from..=below {
        let hollow = bin < below && {
            let now = spectrum.get(bin).map_or(0.0, |bin| bin.norm_sqr());
            let expected = steady.get(bin).copied().unwrap_or_default();
            expected > SILENT_POWER.max(audible) && now < expected * deeper
        };
        match (hollow, run_from) {
            (true, None) => run_from = Some(bin),

            (false, Some(start)) => {
                run_from = None;

                let hole = start..bin;
                let width = hole.len();
                let now = power_within(spectrum, hole.clone());
                let expected = summed_within(steady, hole.clone());

                if width >= run
                    && now < expected * deepest
                    && expected <= as_loud_as_a_hole_is * width as f64
                    && search.stands_alone(spectrum, steady, &hole)
                {
                    marked(start.saturating_sub(1).max(from)..(bin + 1).min(below));
                }
            }

            _ => {}
        }
    }
}

fn power_within(spectrum: &[Complex<f64>], bins: Range<usize>) -> f64 {
    spectrum
        .get(bins)
        .unwrap_or_default()
        .iter()
        .map(|bin| bin.norm_sqr())
        .sum()
}

fn summed_within(steady: &[f64], bins: Range<usize>) -> f64 {
    steady.get(bins).unwrap_or_default().iter().sum()
}

fn mirror(spectrum: &mut [Complex<f64>]) {
    let size = spectrum.len();

    for bin in 1..size / 2 {
        let mirrored = spectrum.get(bin).copied().unwrap_or_default().conj();

        if let Some(slot) = spectrum.get_mut(size - bin) {
            *slot = mirrored;
        }
    }
}

fn drawn(noise: &mut u64) -> f64 {
    *noise ^= *noise << 13;
    *noise ^= *noise >> 7;
    *noise ^= *noise << 17;
    (*noise >> 11) as f64 / (1_u64 << 53) as f64
}

fn decibels_of_power(power: f64) -> f64 {
    10.0 * power.max(SILENT_POWER).log10()
}

fn gain_of(decibels: f64) -> f64 {
    10_f64.powf(decibels / 20.0)
}

fn power_of(decibels: f64) -> f64 {
    10_f64.powf(decibels / 10.0)
}

fn sine_window(size: usize) -> Vec<f64> {
    (0..size)
        .map(|n| (PI * n as f64 / size as f64).sin())
        .collect()
}

fn hann_window(size: usize) -> Vec<f64> {
    (0..size)
        .map(|n| 0.5 - 0.5 * (2.0 * PI * n as f64 / size as f64).cos())
        .collect()
}

impl Processor for Restore {
    fn prepare(&mut self, spec: StreamSpec, max_frames_in: usize) -> Result<usize> {
        let channels = usize::from(spec.channel_count().get());
        let rate = f64::from(spec.rate.hz());
        let size = frame_size_at(spec.rate);
        let hop = size / HOPS_A_FRAME;

        let mut planner = FftPlanner::<f64>::new();

        let forward = planner.plan_fft_forward(size);
        let inverse = planner.plan_fft_inverse(size);
        let slice_forward = planner.plan_fft_forward(hop);
        let short = hop / SHORT_WINDOW_IS_A_HOP_DIVIDED_BY;
        let short_forward = planner.plan_fft_forward(short);
        let short_inverse = planner.plan_fft_inverse(short);

        let scratch = forward
            .get_inplace_scratch_len()
            .max(inverse.get_inplace_scratch_len())
            .max(slice_forward.get_inplace_scratch_len())
            .max(short_forward.get_inplace_scratch_len())
            .max(short_inverse.get_inplace_scratch_len());
        let strided = size >= STRIDES_A_HOP * HOPS_A_FRAME;
        let short_bins = short / 2 + 1;
        let bins = size / 2 + 1;
        let slice_bins = hop / 2 + 1;

        self.channels = channels;
        self.rate = rate;
        self.size = size;
        self.hop = hop;
        self.window = sine_window(size);
        self.forward = Some(forward);
        self.inverse = Some(inverse);
        self.slicing = Some(Slicing {
            forward: slice_forward,
            window: hann_window(hop),
            spectrum: vec![Complex::new(0.0, 0.0); hop],
        });
        self.short = short;
        self.stride = (hop / STRIDES_A_HOP).max(1);
        self.short_slicing = strided.then(|| Slicing {
            forward: short_forward,
            window: hann_window(short),
            spectrum: vec![Complex::new(0.0, 0.0); short],
        });
        self.short_inverse = strided.then_some(short_inverse);
        self.short_fill = vec![Complex::new(0.0, 0.0); short];
        self.spectrum = vec![Complex::new(0.0, 0.0); size];
        self.fill = vec![Complex::new(0.0, 0.0); size];
        self.scratch = vec![Complex::new(0.0, 0.0); scratch];
        self.voices = (0..channels)
            .map(|_| Voice {
                history: vec![0.0; size],
                accumulated: vec![0.0; size],
                heard: vec![0.0; HOLE_MEMORY_SLICES * slice_bins],
                heard_at: 0,
                steady: vec![0.0; slice_bins],
                hollow_levels: vec![0.0; SLICES_REMEMBERED * slice_bins],
                hollow_at: 0,
                slice_states: [Hole::Clear; SLICES_REMEMBERED],
                short_heard: vec![0.0; SHORT_MEMORY_STRIDES * short_bins],
                short_heard_at: 0,
                short_steady: vec![0.0; short_bins],
                short_levels: vec![0.0; SLICES_REMEMBERED * STRIDES_A_HOP * short_bins],
                short_states: [Hole::Clear; SLICES_REMEMBERED * STRIDES_A_HOP],
            })
            .collect();
        self.long_term = vec![0.0; bins];
        self.recent = vec![0.0; bins];
        self.heard_this_hop = vec![0.0; bins];
        self.bands = Vec::with_capacity(bins);
        self.envelope = vec![0.0; bins];
        self.silence = vec![0.0; channels];

        let hops_a_second = rate / hop as f64;

        self.long_term_step = 1.0 - (-1.0 / (LONG_TERM_SECONDS * hops_a_second)).exp();
        self.recent_step = 1.0 - (-1.0 / (RECENT_SECONDS * hops_a_second)).exp();
        self.presence_step = (RESTORATION_FADES_OVER_SECONDS * hops_a_second)
            .max(1.0)
            .recip();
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
        for voice in &mut self.voices {
            voice.clear();
        }

        self.envelope.fill(0.0);
        self.filled = 0;
        self.forget_the_source_heard();
        self.taken = 0;
        self.emitted = 0;
        self.preroll = self.least_held() as u64;
    }

    fn forget_the_source_heard(&mut self) {
        self.long_term.fill(0.0);
        self.recent.fill(0.0);
        self.following = None;
        self.hops = 0;
        self.hops_before_a_window_is_whole =
            HOPS_BEFORE_A_WINDOW_IS_WHOLE + u64::from(self.filled > 0);

        let studied = self.studied_wall();

        self.masters_top = studied.filter(|wall| self.is_the_masters_own_lowpass(*wall));
        self.wall_bin = studied.filter(|wall| !self.is_the_masters_own_lowpass(*wall));
        self.moving_to = None;
        self.wall_locked = self.wall_bin.is_some();
        self.presence = if self.wall_locked { 1.0 } else { 0.0 };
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
        self.config.restoration == Restoration::Off
    }

    fn process(&mut self, input: &[f64], output: &mut [f64]) -> ProcessCount {
        let channels = self.channels;
        let mut produced = 0;
        let mut taken = 0;

        for frame in input.chunks_exact(channels) {
            self.taken += 1;
            self.push(frame, output, &mut produced);
            taken += 1;
        }
        ProcessCount {
            frames_in: taken,
            frames_out: produced,
        }
    }

    fn flush(&mut self, output: &mut [f64]) -> usize {
        let silence = std::mem::take(&mut self.silence);
        let mut produced = 0;
        let mut guard = self.size * 2;

        while self.emitted < self.taken && guard > 0 {
            self.push(&silence, output, &mut produced);
            guard -= 1;
        }

        self.silence = silence;
        produced
    }
}

#[cfg(test)]
mod tests {
    use resonate_core::{ChannelLayout, SampleFormat, SampleRate};

    use super::*;

    const RATE: f64 = 44_100.0;
    const BLOCK: usize = 1_024;
    const MEASURED: usize = 8_192;
    const DROPOUT_FRAMES: usize = 2_048;
    const RETURNING_MEASURED_BEFORE_THE_END: usize = 64;
    const A_COMBS_TEETH_EVERY_HZ: f64 = 344.0;
    const A_COMBS_TOOTH: f64 = 0.02;
    const A_FAINT_WALLS_CLIFF_DB: f64 = 25.0;
    const A_BED_UNDER_THE_MUSIC: f64 = 0.1;
    const A_GATES_SKIRTS: f64 = 0.2;
    const GRANULE_FRAMES: usize = 576;
    const SHORT_MEASURED: usize = 512;
    const FILL_SPILLS_AT_MOST: usize = 160;
    const STEPPED_EVERY: usize = 1_024;
    const STEPPED_OVER: usize = 4_096;
    const STEPPED_BY_AT_MOST: f64 = 0.2;
    const SHORT_BLOCK_FRAMES: usize = 128;
    const NOISE_LEVEL: f64 = 0.5;
    const RENORMALISED_EVERY_FRAMES: usize = 4_096;
    const WALL_MOVES_AT_SECONDS: f64 = 20.0;
    const SWITCH_OVER_SECONDS: f64 = 0.02;
    const AFTER_THE_SWITCH_SECONDS: f64 = 20.2;
    const ABOVE_BOTH_WALLS_FROM_HZ: f64 = 19_600.0;
    const ABOVE_BOTH_WALLS_TO_HZ: f64 = 21_100.0;
    const LOWER_WALL_HZ: Range<f64> = 15_500.0..16_400.0;
    const UPPER_WALL_HZ: Range<f64> = 18_400.0..19_400.0;
    const BRIEF_DIPS: [(f64, f64); 2] = [(20.0, 0.6), (24.0, 2.0)];
    const SHORT_FILL_SPILLS_AT_MOST: usize = 48;
    const SHORT_HOLE_OFFSETS: [usize; 6] = [0, 13, 29, 47, 64, 101];
    const CHAINS_BEGIN_AT: [usize; 5] = [17, 300, 1_024, 11_025, 20_000];
    const SETTLED_FROM: usize = 5 * 44_100;
    const SETTLED_FOR: usize = 3 * 44_100;
    const SETTLED_LEVELS_AGREE_WITHIN_DB: f64 = 0.002;
    const AAC_WALL_UNDER_THIRTEEN_KILOHERTZ: f64 = 11_800.0;
    const ENCODER_FLOOR_UNDER_THE_KEPT_BAND_DB: f64 = 33.0;

    fn restored(restoration: Restoration) -> RestoreConfig {
        RestoreConfig {
            restoration,
            tuning: Tuning::Mp3,
            wall: None,
            declared: None,
        }
    }

    fn tones(frames: usize, lowest: f64, highest: f64, count: usize) -> Vec<f64> {
        let mut seed: u64 = 0x5265_736F_6E61_7465;

        let mut draw = || {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            (seed >> 11) as f64 / (1_u64 << 53) as f64
        };

        let voices: Vec<(f64, f64)> = (0..count)
            .map(|_| (lowest + draw() * (highest - lowest), draw() * 2.0 * PI))
            .collect();
        let level = 0.5 / (count as f64).sqrt();
        (0..frames)
            .flat_map(|n| {
                let t = n as f64 / RATE;
                let sample: f64 = voices
                    .iter()
                    .map(|(hz, phase)| (2.0 * PI * hz * t + phase).sin())
                    .sum::<f64>()
                    * level;
                [sample, sample]
            })
            .collect()
    }

    fn through(config: RestoreConfig, input: &[f64]) -> (Vec<f64>, Restore) {
        let mut stage = Restore::new(config);

        let most = stage
            .prepare(
                StreamSpec::new(
                    SampleRate::HZ_44100,
                    ChannelLayout::Stereo,
                    SampleFormat::F32,
                ),
                BLOCK,
            )
            .expect("the stage prepares");
        let mut scratch = vec![0.0; most * 2];
        let mut output = Vec::new();

        for block in input.chunks(BLOCK * 2) {
            let count = stage.process(block, &mut scratch);

            assert_eq!(count.frames_in, block.len() / 2, "a frame was left untaken");

            output.extend_from_slice(&scratch[..count.frames_out * 2]);
        }

        let mut tail = vec![0.0; stage.max_flush_frames() * 2];

        let drained = stage.flush(&mut tail);

        output.extend_from_slice(&tail[..drained * 2]);
        (output, stage)
    }

    fn band_db(samples: &[f64], from_frame: usize, from_hz: f64, to_hz: f64, frames: usize) -> f64 {
        let mut planner = FftPlanner::<f64>::new();

        let fft = planner.plan_fft_forward(frames);
        let mut spectrum: Vec<Complex<f64>> = (0..frames)
            .map(|n| {
                let left = samples
                    .get((from_frame + n) * 2)
                    .copied()
                    .unwrap_or_default();
                let hann = 0.5 - 0.5 * (2.0 * PI * n as f64 / frames as f64).cos();
                Complex::new(left * hann, 0.0)
            })
            .collect();

        fft.process(&mut spectrum);

        let bin = |hz: f64| (hz * frames as f64 / RATE) as usize;
        let power: f64 = spectrum[bin(from_hz)..bin(to_hz)]
            .iter()
            .map(|bin| bin.norm_sqr())
            .sum();
        decibels_of_power(power / ((bin(to_hz) - bin(from_hz)) * frames) as f64)
    }

    #[test]
    fn with_nothing_to_restore_the_stage_hands_back_what_it_took_exactly_and_whole() {
        let input = tones(3 * 44_100, 100.0, 21_900.0, 300);
        let (output, stage) = through(restored(Restoration::Extend), &input);

        assert_eq!(
            output.len(),
            input.len(),
            "the stage changed the stream's length"
        );
        assert_eq!(stage.wall(), None, "a full-band stream was read as cut");

        let worst = output
            .iter()
            .zip(&input)
            .map(|(made, taken)| (made - taken).abs())
            .fold(0.0, f64::max);

        assert!(worst < 1e-12, "the overlap-add strayed by {worst:e}");
    }

    #[test]
    fn a_wall_is_found_where_an_encoder_cut() {
        let input = tones(3 * 44_100, 100.0, 16_000.0, 300);
        let (_, stage) = through(restored(Restoration::Repair), &input);
        let wall = f64::from(stage.wall().expect("a wall").centihertz()) / 100.0;

        assert!(
            (15_900.0..=16_300.0).contains(&wall),
            "the wall was read at {wall} Hz"
        );
    }

    #[test]
    fn a_wall_learnt_from_one_source_is_forgotten_for_the_next_and_a_studied_one_kept() {
        let input = tones(3 * 44_100, 100.0, 16_000.0, 300);
        let (_, mut learnt) = through(restored(Restoration::Extend), &input);
        let studied = RestoreConfig {
            wall: Frequency::from_hertz(18_000.0).ok(),
            declared: None,
            ..restored(Restoration::Extend)
        };

        let (_, mut kept) = through(studied, &input);

        assert!(learnt.wall().is_some(), "no wall was learnt to forget");

        learnt.forget_the_source_heard();
        kept.forget_the_source_heard();

        assert_eq!(learnt.wall(), None);

        let wall = f64::from(kept.wall().expect("the studied wall").centihertz()) / 100.0;

        assert!((17_900.0..=18_100.0).contains(&wall), "{wall} Hz was kept");
    }

    #[test]
    fn the_next_source_is_read_for_its_wall_without_the_window_that_still_held_the_last() {
        const PAST_A_HOP: usize = 204;
        const HEARD_AFTER_THE_TURN: usize = 44_100 * 6 / 10;

        let wide = tones(3 * 44_100 + PAST_A_HOP, 100.0, 20_000.0, 300);
        let narrow = tones(HEARD_AFTER_THE_TURN, 100.0, 16_000.0, 300);
        let mut stage = Restore::new(restored(Restoration::Extend));

        let most = stage
            .prepare(
                StreamSpec::new(
                    SampleRate::HZ_44100,
                    ChannelLayout::Stereo,
                    SampleFormat::F32,
                ),
                BLOCK,
            )
            .expect("the stage prepares");
        let mut scratch = vec![0.0; most * 2];

        for block in wide.chunks(BLOCK * 2) {
            stage.process(block, &mut scratch);
        }

        stage.forget_the_source_heard();

        for block in narrow.chunks(BLOCK * 2) {
            stage.process(block, &mut scratch);
        }

        let wall = f64::from(stage.wall().expect("a wall of its own").centihertz()) / 100.0;

        assert!(
            (15_900.0..=16_300.0).contains(&wall),
            "the wall was read at {wall} Hz"
        );
    }

    fn declaring(hertz: f64) -> RestoreConfig {
        RestoreConfig {
            declared: Frequency::from_hertz(hertz).ok(),
            ..restored(Restoration::Extend)
        }
    }

    #[test]
    fn a_wall_well_under_the_encoders_declared_lowpass_is_the_masters_and_left_alone() {
        let input = tones(3 * 44_100, 100.0, 17_000.0, 300);

        let (output, stage) = through(declaring(19_500.0), &input);

        assert_eq!(
            stage.wall(),
            None,
            "a master's own lowpass was taken for a wall"
        );

        let over_the_master =
            |samples: &[f64]| band_db(samples, 2 * 44_100, 17_500.0, 19_000.0, 4_096);

        assert!(
            (over_the_master(&output) - over_the_master(&input)).abs() < 0.01,
            "the band over a master's own lowpass was extended"
        );
    }

    #[test]
    fn a_wall_at_the_encoders_declared_lowpass_is_still_found() {
        let input = tones(3 * 44_100, 100.0, 16_000.0, 300);

        for declared in [16_000.0, 16_500.0] {
            let (_, stage) = through(declaring(declared), &input);
            let wall = stage.wall().map(Frequency::hertz);

            assert!(
                wall.is_some_and(|wall| (15_900.0..=16_300.0).contains(&wall)),
                "under a lowpass declared at {declared} Hz the wall was read at {wall:?} Hz"
            );
        }
    }

    #[test]
    fn a_master_close_under_a_declared_lowpass_is_told_apart_by_how_low_its_encoder_cuts() {
        let input = tones(3 * 44_100, 100.0, 18_000.0, 300);

        let found = |tuning: Tuning, declared: f64| {
            let config = RestoreConfig {
                tuning,
                ..declaring(declared)
            };

            through(config, &input).1.wall().map(Frequency::hertz)
        };

        assert!(found(Tuning::Mp3, 18_500.0).is_some());
        assert_eq!(found(Tuning::Mp3, 18_900.0), None);
        assert_eq!(found(Tuning::Aac, 18_500.0), None);
        assert_eq!(found(Tuning::Vorbis, 18_700.0), None);
        assert!(found(Tuning::Aac, 18_100.0).is_some());
        assert!(found(Tuning::Vorbis, 18_200.0).is_some());
    }

    #[test]
    fn an_mp3_wall_where_the_unscaled_band_begins_is_the_encoders_under_any_lowpass() {
        let input = tones(3 * 44_100, 100.0, 16_000.0, 300);

        let (_, stage) = through(declaring(22_050.0), &input);
        let wall = stage.wall().map(Frequency::hertz);

        assert!(
            wall.is_some_and(|wall| (15_900.0..=16_300.0).contains(&wall)),
            "a wall where MPEG audio stops scaling its bands was read at {wall:?} Hz"
        );

        let aac = RestoreConfig {
            tuning: Tuning::Aac,
            ..declaring(22_050.0)
        };
        let (_, stage) = through(aac, &input);

        assert_eq!(
            stage.wall(),
            None,
            "an AAC wall at 16 kHz under its encoder's lowpass was kept"
        );
    }

    #[test]
    fn a_studied_wall_well_under_the_declared_lowpass_is_not_taken() {
        let studied = |wall: f64, declared: f64| RestoreConfig {
            wall: Frequency::from_hertz(wall).ok(),
            ..declaring(declared)
        };
        let prepared = |config: RestoreConfig| {
            let mut stage = Restore::new(config);

            stage
                .prepare(
                    StreamSpec::new(
                        SampleRate::HZ_44100,
                        ChannelLayout::Stereo,
                        SampleFormat::F32,
                    ),
                    BLOCK,
                )
                .expect("the stage prepares");
            stage
        };

        assert_eq!(prepared(studied(17_100.0, 22_050.0)).wall(), None);
        assert!(prepared(studied(17_000.0, 17_000.0)).wall().is_some());
    }

    #[test]
    fn a_studied_wall_is_taken_from_the_start_and_an_implausible_one_is_not() {
        let studied = |hertz: f64| RestoreConfig {
            wall: Frequency::from_hertz(hertz).ok(),
            declared: None,
            ..restored(Restoration::Extend)
        };
        let mut stage = Restore::new(studied(16_000.0));

        stage
            .prepare(
                StreamSpec::new(
                    SampleRate::HZ_44100,
                    ChannelLayout::Stereo,
                    SampleFormat::F32,
                ),
                BLOCK,
            )
            .expect("the stage prepares");

        assert!(stage.wall().is_some());

        let mut implausible = Restore::new(studied(6_000.0));

        implausible
            .prepare(
                StreamSpec::new(
                    SampleRate::HZ_44100,
                    ChannelLayout::Stereo,
                    SampleFormat::F32,
                ),
                BLOCK,
            )
            .expect("the stage prepares");

        assert_eq!(implausible.wall(), None);
    }

    #[test]
    fn extending_fills_the_band_above_the_wall_under_the_band_below_it() {
        let input = tones(4 * 44_100, 100.0, 16_000.0, 300);
        let late = 3 * 44_100;
        let (repaired, _) = through(restored(Restoration::Repair), &input);
        let (extended, _) = through(restored(Restoration::Extend), &input);

        let below = band_db(&extended, late, 13_000.0, 15_500.0, MEASURED);
        let above_repaired = band_db(&repaired, late, 17_000.0, 20_000.0, MEASURED) - below;
        let above_extended = band_db(&extended, late, 17_000.0, 20_000.0, MEASURED) - below;

        assert!(
            above_repaired < -60.0,
            "repairing alone put {above_repaired:.1} dB above the wall"
        );
        assert!(
            (-45.0..=-3.0).contains(&above_extended),
            "the extension sits at {above_extended:.1} dB against the band below the wall"
        );
    }

    #[test]
    fn a_transient_is_not_taken_for_a_hole_in_what_follows_it() {
        let mut input = tones(3 * 44_100, 100.0, 21_900.0, 200);
        let struck = 2 * 44_100;

        for frame in struck..struck + 3 {
            input[frame * 2] += 0.8;
            input[frame * 2 + 1] += 0.8;
        }

        let (output, _) = through(restored(Restoration::Repair), &input);
        let worst = output
            .iter()
            .zip(&input)
            .map(|(made, taken)| (made - taken).abs())
            .fold(0.0, f64::max);

        assert!(
            worst < 1e-12,
            "the strike was followed by {worst:e} of fill"
        );
    }

    #[test]
    fn a_band_zeroed_for_longer_than_the_window_is_filled_where_it_comes_back() {
        let frames = 3 * 44_100;
        let gap = 2 * 44_100..2 * 44_100 + DROPOUT_FRAMES;

        let input = with_a_band_zeroed(frames, &gap);
        let (output, _) = through(restored(Restoration::Repair), &input);

        let before = band_db(
            &output,
            gap.start - MEASURED - 2_048,
            8_100.0,
            8_900.0,
            MEASURED,
        );
        let ending = gap.end - SHORT_MEASURED - RETURNING_MEASURED_BEFORE_THE_END;

        let taken = band_db(&input, ending, 8_100.0, 8_900.0, SHORT_MEASURED) - before;
        let heard = band_db(&output, ending, 8_100.0, 8_900.0, SHORT_MEASURED) - before;

        assert!(taken < -60.0, "the gap in the input reads {taken:.1} dB");
        assert!(
            heard > -30.0,
            "the end of the gap was left at {heard:.1} dB rather than filled"
        );
    }

    #[test]
    fn a_band_that_ends_and_never_comes_back_is_not_filled() {
        let frames = 3 * 44_100;
        let ended = 2 * 44_100..frames;

        let input = with_a_band_zeroed(frames, &ended);

        for tuning in [Tuning::Mp3, Tuning::Aac, Tuning::Vorbis] {
            let (output, _) = through(tuned(Restoration::Repair, tuning), &input);
            let touched = touched_frames(&output, &input);

            assert!(
                touched.is_empty(),
                "{tuning:?}: {} frames were filled after the band ended, from {:?}",
                touched.len(),
                touched.first()
            );
        }
    }

    #[derive(Clone, Copy)]
    struct Dipping {
        band: f64,
        beside_it_dips_to: f64,
    }

    fn comb(frames: usize, lowest: f64, highest: f64) -> Vec<f64> {
        let count = ((highest - lowest) / A_COMBS_TEETH_EVERY_HZ) as usize;
        let mut seed: u64 = 0x5265_736F_6E61_7465;

        let teeth: Vec<(f64, f64)> = (0..count)
            .map(|tooth| {
                (
                    lowest + tooth as f64 * A_COMBS_TEETH_EVERY_HZ,
                    2.0 * PI * drawn(&mut seed),
                )
            })
            .collect();

        (0..frames)
            .map(|n| {
                teeth
                    .iter()
                    .map(|(hz, phase)| (2.0 * PI * hz * n as f64 / RATE + phase).sin())
                    .sum::<f64>()
                    * A_COMBS_TOOTH
            })
            .collect()
    }

    fn is_filled(config: RestoreConfig, dipping: Dipping, lasting: usize) -> bool {
        let frames = 3 * 44_100;
        let gap = 2 * 44_100..2 * 44_100 + lasting;

        let music = comb(frames, 1_000.0, 5_500.0);
        let beneath = comb(frames, 5_500.0, 8_000.0);
        let band = comb(frames, 8_000.0, 9_000.0);
        let above = comb(frames, 9_000.0, 10_600.0);

        let input: Vec<f64> = (0..frames)
            .flat_map(|at| {
                let (band_gain, beside_gain) = if gap.contains(&at) {
                    (0.0, dipping.beside_it_dips_to)
                } else {
                    (1.0, 1.0)
                };

                let sample = music[at]
                    + band[at] * dipping.band * band_gain
                    + (beneath[at] + above[at]) * A_BED_UNDER_THE_MUSIC * beside_gain;
                [sample, sample]
            })
            .collect();
        let (output, _) = through(config, &input);

        !touched_frames(&output, &input).is_empty()
    }

    fn with_a_band_zeroed(frames: usize, gap: &std::ops::Range<usize>) -> Vec<f64> {
        let mut input = tones(frames, 1_000.0, 5_500.0, 120);
        let band = tones(frames, 8_000.0, 9_000.0, 40);

        for (frame, pair) in input.as_chunks_mut::<2>().0.iter_mut().enumerate() {
            if !gap.contains(&frame) {
                pair[0] += band[frame * 2];
                pair[1] += band[frame * 2 + 1];
            }
        }
        input
    }

    #[test]
    fn a_band_that_dips_with_what_lies_beside_it_is_the_musics_own_and_left_alone() {
        let hole = Dipping {
            band: A_BED_UNDER_THE_MUSIC,
            beside_it_dips_to: 1.0,
        };
        let gate = Dipping {
            beside_it_dips_to: A_GATES_SKIRTS,
            ..hole
        };

        for tuning in [Tuning::Mp3, Tuning::Aac, Tuning::Vorbis] {
            let config = tuned(Restoration::Repair, tuning);

            assert!(
                is_filled(config, hole, GRANULE_FRAMES),
                "{tuning:?}: a hole between bands that held was left"
            );

            for lasting in [GRANULE_FRAMES, SHORT_BLOCK_FRAMES] {
                assert!(
                    !is_filled(config, gate, lasting),
                    "{tuning:?}: a gate {lasting} frames long was filled"
                );
            }
        }
    }

    #[test]
    fn a_band_among_the_loudest_is_a_hole_only_where_the_encoder_was_short_of_bits() {
        let loud = Dipping {
            band: 1.0,
            beside_it_dips_to: 1.0,
        };
        let declaring = |tuning, hertz| RestoreConfig {
            declared: Frequency::from_hertz(hertz).ok(),
            ..tuned(Restoration::Repair, tuning)
        };

        for tuning in [Tuning::Mp3, Tuning::Aac, Tuning::Vorbis] {
            assert!(
                is_filled(declaring(tuning, 15_000.0), loud, GRANULE_FRAMES),
                "{tuning:?}: a loud hole under a low lowpass was left"
            );
            assert!(
                !is_filled(declaring(tuning, 20_000.0), loud, GRANULE_FRAMES),
                "{tuning:?}: the loudest band dipping under a high lowpass was filled"
            );
        }
    }

    #[test]
    fn a_hole_one_granule_long_is_filled_where_it_falls_and_nowhere_else() {
        let frames = 3 * 44_100;
        let gap = 2 * 44_100..2 * 44_100 + GRANULE_FRAMES;

        let input = with_a_band_zeroed(frames, &gap);
        let (output, _) = through(restored(Restoration::Repair), &input);

        let before = band_db(
            &output,
            gap.start - MEASURED - 2_048,
            8_100.0,
            8_900.0,
            MEASURED,
        );
        let inside = gap.start + 64;

        let taken = band_db(&input, inside, 8_100.0, 8_900.0, SHORT_MEASURED) - before;
        let heard = band_db(&output, inside, 8_100.0, 8_900.0, SHORT_MEASURED) - before;

        assert!(taken < -60.0, "the gap in the input reads {taken:.1} dB");
        assert!(
            heard > -30.0,
            "a hole shorter than the window was left at {heard:.1} dB"
        );

        let touched: Vec<usize> = output
            .iter()
            .zip(&input)
            .enumerate()
            .filter(|(_, (made, taken))| (*made - *taken).abs() > 1e-12)
            .map(|(at, _)| at / 2)
            .collect();
        let first = touched.first().copied().expect("something was filled");
        let last = touched.last().copied().expect("something was filled");

        assert!(
            first + FILL_SPILLS_AT_MOST >= gap.start && last <= gap.end + FILL_SPILLS_AT_MOST,
            "the fill reached from frame {first} to {last} around a hole from {} to {}",
            gap.start,
            gap.end
        );
    }

    fn above_against_below(samples: &[f64], from_frame: usize, frames: usize) -> f64 {
        band_db(samples, from_frame, 17_000.0, 20_000.0, frames)
            - band_db(samples, from_frame, 13_000.0, 15_500.0, frames)
    }

    #[test]
    fn an_unstudied_track_is_extended_from_its_first_half_second() {
        let input = tones(4 * 44_100, 100.0, 16_000.0, 300);
        let (extended, stage) = through(restored(Restoration::Extend), &input);
        let wall = f64::from(stage.wall().expect("a wall").centihertz()) / 100.0;

        assert!(
            (15_900.0..=16_300.0).contains(&wall),
            "the wall was read at {wall} Hz"
        );

        let early = above_against_below(&extended, 44_100 / 2, MEASURED);

        assert!(
            (-45.0..=-3.0).contains(&early),
            "half a second in the extension sits at {early:.1} dB"
        );
    }

    #[test]
    fn the_level_an_extension_settles_at_is_the_same_wherever_its_chain_begins() {
        let song = tones(SETTLED_FROM + SETTLED_FOR, 100.0, 11_000.0, 60);
        let settled = |begun: usize| {
            let (extended, stage) = through(restored(Restoration::Extend), &song[begun * 2..]);
            let heard = &extended[(SETTLED_FROM - begun) * 2..];
            let power =
                heard.iter().map(|sample| sample * sample).sum::<f64>() / heard.len() as f64;
            (decibels_of_power(power), stage.wall())
        };

        let (from_the_start, wall) = settled(0);

        assert!(wall.is_some(), "no wall was found from the song's start");

        for begun in CHAINS_BEGIN_AT {
            let (level, found) = settled(begun);

            assert_eq!(
                found, wall,
                "a chain begun {begun} frames in found another wall"
            );
            assert!(
                (level - from_the_start).abs() < SETTLED_LEVELS_AGREE_WITHIN_DB,
                "a chain begun {begun} frames in settled {:.4} dB from one begun at the start",
                level - from_the_start
            );
        }
    }

    #[test]
    fn the_extension_rises_and_settles_without_a_step() {
        let input = tones(4 * 44_100, 100.0, 16_000.0, 300);
        let (extended, _) = through(restored(Restoration::Extend), &input);
        let settled = above_against_below(&extended, 3 * 44_100, MEASURED);

        let shares: Vec<f64> = (0..3 * 44_100 / STEPPED_EVERY)
            .map(|step| {
                gain_of(
                    above_against_below(&extended, step * STEPPED_EVERY, STEPPED_OVER) - settled,
                )
            })
            .collect();
        let worst = shares
            .windows(2)
            .map(|pair| (pair[1] - pair[0]).abs())
            .fold(0.0, f64::max);

        assert!(
            worst < STEPPED_BY_AT_MOST,
            "the extension stepped by {worst:.2} of its settled level between neighbouring windows"
        );
    }

    fn tuned(restoration: Restoration, tuning: Tuning) -> RestoreConfig {
        RestoreConfig {
            tuning,
            ..restored(restoration)
        }
    }

    fn touched_frames(output: &[f64], input: &[f64]) -> Vec<usize> {
        output
            .iter()
            .zip(input)
            .enumerate()
            .filter(|(_, (made, taken))| (*made - *taken).abs() > 1e-12)
            .map(|(at, _)| at / 2)
            .collect()
    }

    #[test]
    fn a_hole_one_short_block_long_is_filled_wherever_it_falls_and_nowhere_else() {
        let frames = 3 * 44_100;

        for tuning in [Tuning::Mp3, Tuning::Aac, Tuning::Vorbis] {
            for offset in SHORT_HOLE_OFFSETS {
                let start = 2 * 44_100 + offset;
                let gap = start..start + SHORT_BLOCK_FRAMES;
                let input = with_a_band_zeroed(frames, &gap);
                let (output, _) = through(tuned(Restoration::Repair, tuning), &input);

                let before = band_db(
                    &output,
                    gap.start - MEASURED - 2_048,
                    8_100.0,
                    8_900.0,
                    MEASURED,
                );
                let taken =
                    band_db(&input, gap.start, 8_100.0, 8_900.0, SHORT_BLOCK_FRAMES) - before;
                let heard =
                    band_db(&output, gap.start, 8_100.0, 8_900.0, SHORT_BLOCK_FRAMES) - before;

                assert!(
                    taken < -60.0,
                    "{tuning:?} at {offset}: the gap in the input reads {taken:.1} dB"
                );
                assert!(
                    heard > -35.0,
                    "{tuning:?} at {offset}: a hole one short block long was left at {heard:.1} dB"
                );

                let touched = touched_frames(&output, &input);
                let first = touched.first().copied().expect("something was filled");
                let last = touched.last().copied().expect("something was filled");

                assert!(
                    first + SHORT_FILL_SPILLS_AT_MOST >= gap.start
                        && last <= gap.end + SHORT_FILL_SPILLS_AT_MOST,
                    "{tuning:?} at {offset}: the fill reached from frame {first} to {last} around a hole from {} to {}",
                    gap.start,
                    gap.end
                );
            }
        }
    }

    #[test]
    fn silence_and_a_strike_one_short_block_long_are_not_taken_for_holes() {
        let mut input = tones(3 * 44_100, 100.0, 21_900.0, 200);
        let silent = 2 * 44_100..2 * 44_100 + SHORT_BLOCK_FRAMES;

        for frame in silent.clone() {
            input[frame * 2] = 0.0;
            input[frame * 2 + 1] = 0.0;
        }

        let struck = 2 * 44_100 + 4_096;

        for frame in struck..struck + SHORT_BLOCK_FRAMES {
            let swing = if frame % 2 == 0 { 0.7 } else { -0.7 };

            input[frame * 2] += swing;
            input[frame * 2 + 1] += swing;
        }

        for tuning in [Tuning::Mp3, Tuning::Aac, Tuning::Vorbis] {
            let (output, _) = through(tuned(Restoration::Repair, tuning), &input);
            let touched = touched_frames(&output, &input);

            assert!(
                touched.is_empty(),
                "{tuning:?}: {} frames were filled, from {:?}",
                touched.len(),
                touched.first()
            );
        }
    }

    fn noise(frames: usize, seed: u64) -> Vec<f64> {
        let mut state = seed;
        (0..frames)
            .flat_map(|_| {
                let sample = (drawn(&mut state) - 0.5) * NOISE_LEVEL;
                [sample, sample]
            })
            .collect()
    }

    #[test]
    fn steady_material_is_left_exactly_as_it_came() {
        let frames = 4 * 44_100;
        let steady = [
            with_a_band_zeroed(frames, &(0..0)),
            noise(frames, 0x1234_5678_9ABC_DEF1),
            tones(frames, 100.0, 21_900.0, 200),
        ];

        for tuning in [Tuning::Mp3, Tuning::Aac, Tuning::Vorbis] {
            for input in &steady {
                let (output, _) = through(tuned(Restoration::Repair, tuning), input);
                let touched = touched_frames(&output, input);

                assert!(
                    touched.is_empty(),
                    "{tuning:?}: {} frames of steady material were filled, from {:?}",
                    touched.len(),
                    touched.first()
                );
            }
        }
    }

    struct Band {
        lowest: f64,
        highest: f64,
        count: usize,
    }

    fn banded(frames: usize, bands: &[Band], gain: impl Fn(usize, f64) -> f64) -> Vec<f64> {
        let mut seed: u64 = 0x5265_736F_6E61_7465;

        let mut draw = || {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            (seed >> 11) as f64 / (1_u64 << 53) as f64
        };

        let mut phasors: Vec<Vec<(Complex<f64>, Complex<f64>)>> = bands
            .iter()
            .map(|band| {
                (0..band.count)
                    .map(|_| {
                        let hertz = band.lowest + draw() * (band.highest - band.lowest);
                        let phase = draw() * 2.0 * PI;
                        let step = 2.0 * PI * hertz / RATE;
                        (
                            Complex::from_polar(1.0, phase),
                            Complex::from_polar(1.0, step),
                        )
                    })
                    .collect()
            })
            .collect();
        let level = 0.5 / (bands.iter().map(|band| band.count).sum::<usize>() as f64).sqrt();
        let mut output = Vec::with_capacity(frames * 2);

        for frame in 0..frames {
            let seconds = frame as f64 / RATE;
            let mut sample = 0.0;

            for (index, tones) in phasors.iter_mut().enumerate() {
                let mut sum = 0.0;

                for (phasor, step) in tones.iter_mut() {
                    sum += phasor.im;
                    *phasor *= *step;
                }

                sample += sum * gain(index, seconds);
            }

            if frame % RENORMALISED_EVERY_FRAMES == 0 {
                for (phasor, _) in phasors.iter_mut().flatten() {
                    *phasor /= phasor.norm();
                }
            }

            let heard = sample * level;

            output.push(heard);
            output.push(heard);
        }
        output
    }

    fn ramp(seconds: f64, from: f64, over: f64) -> f64 {
        ((seconds - from) / over).clamp(0.0, 1.0)
    }

    fn walls_heard(config: RestoreConfig, input: &[f64]) -> (Vec<f64>, Vec<(f64, Option<f64>)>) {
        let mut stage = Restore::new(config);

        let most = stage
            .prepare(
                StreamSpec::new(
                    SampleRate::HZ_44100,
                    ChannelLayout::Stereo,
                    SampleFormat::F32,
                ),
                BLOCK,
            )
            .expect("the stage prepares");
        let mut scratch = vec![0.0; most * 2];
        let mut output = Vec::new();
        let mut walls = Vec::new();

        for (index, block) in input.chunks(BLOCK * 2).enumerate() {
            let count = stage.process(block, &mut scratch);

            output.extend_from_slice(&scratch[..count.frames_out * 2]);

            let seconds = (index * BLOCK) as f64 / RATE;
            let wall = stage
                .wall()
                .map(|wall| f64::from(wall.centihertz()) / 100.0);

            walls.push((seconds, wall));
        }
        (output, walls)
    }

    fn walls_between(
        walls: &[(f64, Option<f64>)],
        from: f64,
        to: f64,
    ) -> impl Iterator<Item = Option<f64>> {
        walls
            .iter()
            .filter(move |(seconds, _)| (from..to).contains(seconds))
            .map(|(_, wall)| *wall)
    }

    fn above_both_walls(samples: &[f64], seconds: f64) -> f64 {
        band_db(
            samples,
            (seconds * RATE) as usize,
            ABOVE_BOTH_WALLS_FROM_HZ,
            ABOVE_BOTH_WALLS_TO_HZ,
            STEPPED_OVER,
        )
    }

    fn worst_step_against(samples: &[f64], from: f64, to: f64, against: f64) -> f64 {
        let steps = ((to - from) * RATE) as usize / STEPPED_EVERY;
        let shares: Vec<f64> = (0..steps)
            .map(|step| {
                let seconds = from + (step * STEPPED_EVERY) as f64 / RATE;
                gain_of(above_both_walls(samples, seconds) - against)
            })
            .collect();
        shares
            .windows(2)
            .map(|pair| (pair[1] - pair[0]).abs())
            .fold(0.0, f64::max)
    }

    const LOWER: Band = Band {
        lowest: 100.0,
        highest: 16_000.0,
        count: 120,
    };
    const UPPER: Band = Band {
        lowest: 16_300.0,
        highest: 19_000.0,
        count: 40,
    };

    #[test]
    fn a_wall_that_moves_up_late_in_a_song_is_followed_without_a_step() {
        let frames = 26 * 44_100;
        let input = banded(frames, &[LOWER, UPPER], |band, seconds| {
            if band == 0 {
                1.0
            } else {
                ramp(seconds, WALL_MOVES_AT_SECONDS, SWITCH_OVER_SECONDS)
            }
        });
        let (output, walls) = walls_heard(restored(Restoration::Extend), &input);

        let before = walls_between(&walls, 3.0, WALL_MOVES_AT_SECONDS);

        for wall in before {
            let wall = wall.expect("a wall");

            assert!(
                LOWER_WALL_HZ.contains(&wall),
                "the wall strayed to {wall} Hz before it moved"
            );
        }

        let after = walls_between(&walls, 24.0, 26.0);

        for wall in after {
            let wall = wall.expect("a wall");

            assert!(
                UPPER_WALL_HZ.contains(&wall),
                "the wall was followed only to {wall} Hz"
            );
        }

        let settled = above_both_walls(&output, 24.0);
        let worst = worst_step_against(&output, AFTER_THE_SWITCH_SECONDS, 25.0, settled);

        assert!(
            worst < STEPPED_BY_AT_MOST,
            "the extension stepped by {worst:.2} of its settled level while the wall moved"
        );
    }

    #[test]
    fn a_wall_that_moves_down_late_in_a_song_is_followed_without_a_step() {
        let frames = 32 * 44_100;
        let input = banded(frames, &[LOWER, UPPER], |band, seconds| {
            if band == 0 {
                1.0
            } else {
                1.0 - ramp(seconds, WALL_MOVES_AT_SECONDS, SWITCH_OVER_SECONDS)
            }
        });
        let (output, walls) = walls_heard(restored(Restoration::Extend), &input);

        for wall in walls_between(&walls, 3.0, WALL_MOVES_AT_SECONDS) {
            let wall = wall.expect("a wall");

            assert!(
                UPPER_WALL_HZ.contains(&wall),
                "the wall strayed to {wall} Hz before it moved"
            );
        }

        for wall in walls_between(&walls, 30.0, 32.0) {
            let wall = wall.expect("a wall");

            assert!(
                LOWER_WALL_HZ.contains(&wall),
                "the wall was followed only to {wall} Hz"
            );
        }

        let settled = above_both_walls(&output, 30.0);
        let worst = worst_step_against(&output, AFTER_THE_SWITCH_SECONDS, 31.0, settled);

        assert!(
            worst < STEPPED_BY_AT_MOST,
            "the extension stepped by {worst:.2} of its settled level while the wall moved"
        );
    }

    #[test]
    fn a_steady_wall_with_the_high_frequencies_gone_for_a_moment_is_not_moved() {
        let frames = 30 * 44_100;
        let lower = Band {
            highest: 12_000.0,
            count: 90,
            ..LOWER
        };
        let upper = Band {
            lowest: 12_100.0,
            highest: 16_000.0,
            count: 40,
        };

        let input = banded(frames, &[lower, upper], |band, seconds| {
            let gone = BRIEF_DIPS
                .iter()
                .any(|(from, length)| (*from..from + length).contains(&seconds));
            if band == 1 && gone { 0.0 } else { 1.0 }
        });
        let (_, walls) = walls_heard(restored(Restoration::Extend), &input);

        for wall in walls_between(&walls, 3.0, 30.0) {
            let wall = wall.expect("a wall");

            assert!(
                LOWER_WALL_HZ.contains(&wall),
                "the wall was moved to {wall} Hz by a dip"
            );
        }
    }

    #[test]
    fn a_wall_an_aac_encoder_set_under_thirteen_kilohertz_is_found() {
        let input = tones(3 * 44_100, 100.0, AAC_WALL_UNDER_THIRTEEN_KILOHERTZ, 300);
        let (_, stage) = through(tuned(Restoration::Extend, Tuning::Aac), &input);
        let wall = f64::from(stage.wall().expect("a wall").centihertz()) / 100.0;

        assert!(
            (11_700.0..=12_100.0).contains(&wall),
            "the wall was read at {wall} Hz"
        );
    }

    #[test]
    fn a_wall_less_than_thirty_decibels_over_the_encoder_floor_is_found_within_a_second() {
        let kept = Band {
            lowest: 100.0,
            highest: 16_000.0,
            count: 800,
        };
        let encoder_floor = Band {
            lowest: 16_300.0,
            highest: 22_000.0,
            count: 285,
        };

        let input = banded(3 * 44_100, &[kept, encoder_floor], |band, _| {
            if band == 0 {
                1.0
            } else {
                gain_of(-ENCODER_FLOOR_UNDER_THE_KEPT_BAND_DB)
            }
        });
        let (_, walls) = walls_heard(tuned(Restoration::Extend, Tuning::Aac), &input);

        for wall in walls_between(&walls, 1.0, 3.0) {
            let wall = wall.expect("a wall within a second");

            assert!(
                (15_900.0..=16_300.0).contains(&wall),
                "the wall was read at {wall} Hz"
            );
        }
    }
    #[test]
    fn a_faint_wall_is_taken_where_the_encoder_declared_it_and_nowhere_else() {
        let kept = Band {
            lowest: 100.0,
            highest: 16_000.0,
            count: 800,
        };
        let beyond = Band {
            lowest: 16_300.0,
            highest: 22_000.0,
            count: 285,
        };

        let input = banded(3 * 44_100, &[kept, beyond], |band, _| {
            if band == 0 {
                1.0
            } else {
                gain_of(-A_FAINT_WALLS_CLIFF_DB)
            }
        });
        let found = |declared: Option<f64>| {
            let (_, stage) = through(
                RestoreConfig {
                    declared: declared.and_then(|hertz| Frequency::from_hertz(hertz).ok()),
                    ..tuned(Restoration::Extend, Tuning::Aac)
                },
                &input,
            );
            stage.wall().map(|wall| wall.hertz())
        };

        let told = found(Some(15_900.0)).expect("the wall the encoder declared");

        assert!(
            (15_900.0..=16_300.0).contains(&told),
            "the wall was read at {told} Hz"
        );
        assert_eq!(found(None), None);
        assert_eq!(found(Some(20_000.0)), None);
    }
}
