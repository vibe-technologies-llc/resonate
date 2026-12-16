use std::{
    borrow::Cow,
    f64::consts::{PI, TAU},
    num::NonZeroUsize,
    ops::Range,
};

use rayon::iter::{IntoParallelIterator, ParallelIterator};
use resonate_core::{
    SampleRate,
    eq::{Band, BandGain, BandKind, Biquad, Frequency, Q},
};
use resonate_dsp::TruePeakMeter;

use crate::{
    bands::{BANDS, edge_of},
    coinciding::Coinciding,
    crew::Noting,
    peaks::{BandPeaks, Heights, NODES, TREE, WHOLE, grouped},
};

const EDGES: usize = BANDS - 1;

const LEVELS: usize = BANDS + 1;

const SECTIONS_AN_EDGE: usize = 4;

const SECTIONS_OF_THE_ORDER: usize = 2 * SECTIONS_AN_EDGE;

const CHUNKS_A_SECOND: usize = 2;

const MARGINS_A_SECOND: usize = 5;

const FRAMES_A_SEGMENT: usize = 1 << 11;

const PLANES_KEPT_AT_MOST: usize = 1 << 16;

pub(crate) const TILES_A_SECOND: usize = 20;

const TILES_AT_MOST: usize = 1 << 14;

const PROBE_OFFSETS: usize = 64;

const PROBE_FRAMES: isize = 4;

const LEAST_SEEN_OF_A_PEAK: f64 = 0.25;

const LAST_MIDPOINT_FRAMES: usize = 2;

const HISTORY: usize = 3;

const FRAMES_READ_AT_ONCE: usize = 64;

const READ_LANES: usize = 8;

const WIDEST_EDGE_OF_A_BAND_READ: f64 = 0.9;

const OCTAVES_BEYOND_A_BAND_READ: f64 = 2.0 / 3.0;

type Plane = [f64; EDGES];

type Lanes = [f64; BANDS];

struct Coefficients {
    b0: [Plane; SECTIONS_AN_EDGE],
    b1: [Plane; SECTIONS_AN_EDGE],
    b2: [Plane; SECTIONS_AN_EDGE],
    a1: [Plane; SECTIONS_AN_EDGE],
    a2: [Plane; SECTIONS_AN_EDGE],
}

impl Coefficients {
    fn at(rate: SampleRate) -> Self {
        let mut planes = Self {
            b0: [[1.0; EDGES]; SECTIONS_AN_EDGE],
            b1: [[0.0; EDGES]; SECTIONS_AN_EDGE],
            b2: [[0.0; EDGES]; SECTIONS_AN_EDGE],
            a1: [[0.0; EDGES]; SECTIONS_AN_EDGE],
            a2: [[0.0; EDGES]; SECTIONS_AN_EDGE],
        };

        for edge in 0..EDGES {
            for (section, Biquad { b0, b1, b2, a1, a2 }) in sections_at(edge + 1, rate).enumerate()
            {
                planes.b0[section][edge] = b0;
                planes.b1[section][edge] = b1;
                planes.b2[section][edge] = b2;
                planes.a1[section][edge] = a1;
                planes.a2[section][edge] = a2;
            }
        }
        planes
    }
}

fn sections_at(edge: usize, rate: SampleRate) -> impl Iterator<Item = Biquad> {
    let frequency = Frequency::from_hertz(edge_of(edge)).unwrap_or(Frequency::HIGHEST);
    (0..SECTIONS_AN_EDGE).map(move |section| {
        let q = Q::from_units(butterworth_q(section)).unwrap_or(Q::BUTTERWORTH);
        Band::new(BandKind::LowPass, frequency, BandGain::FLAT, q).design(rate)
    })
}

pub(crate) fn passed_below(edge: usize, hertz: f64, rate: SampleRate) -> f64 {
    if edge == 0 {
        return 0.0;
    }

    if edge >= BANDS {
        return 1.0;
    }

    let decibels: f64 = sections_at(edge, rate)
        .map(|section| section.magnitude_db(hertz, rate))
        .sum();
    10_f64.powf(decibels / 10.0)
}

fn butterworth_q(section: usize) -> f64 {
    let angle = PI * (2 * section + 1) as f64 / (2 * SECTIONS_OF_THE_ORDER) as f64;
    1.0 / (2.0 * angle.cos())
}

#[derive(Clone, Copy)]
struct Cascades {
    first: [Plane; SECTIONS_AN_EDGE],
    second: [Plane; SECTIONS_AN_EDGE],
}

impl Cascades {
    const SILENT: Self = Self {
        first: [[0.0; EDGES]; SECTIONS_AN_EDGE],
        second: [[0.0; EDGES]; SECTIONS_AN_EDGE],
    };

    fn step(&mut self, coefficients: &Coefficients, heard: &mut Plane) {
        for section in 0..SECTIONS_AN_EDGE {
            let b0 = &coefficients.b0[section];
            let b1 = &coefficients.b1[section];
            let b2 = &coefficients.b2[section];
            let a1 = &coefficients.a1[section];
            let a2 = &coefficients.a2[section];
            let first = &mut self.first[section];
            let second = &mut self.second[section];

            for edge in 0..EDGES {
                let input = heard[edge];
                let output = b0[edge] * input + first[edge];

                first[edge] = b1[edge] * input - a1[edge] * output + second[edge];
                second[edge] = b2[edge] * input - a2[edge] * output;
                heard[edge] = output;
            }
        }
    }
}

trait Holding {
    fn holding(&mut self, frame: usize) -> &mut [f64; NODES];

    fn frames_left_of_the_tile_holding(&mut self, frame: usize) -> usize;
}

struct Tiles<const WIDTH: usize> {
    frames: usize,
    loudest: Vec<[f64; WIDTH]>,
}

impl<const WIDTH: usize> Tiles<WIDTH> {
    const fn each(frames: usize) -> Self {
        Self {
            frames,
            loudest: Vec::new(),
        }
    }

    fn holding(&mut self, frame: usize) -> &mut [f64; WIDTH] {
        let mut tile = frame / self.frames;

        while tile >= self.loudest.len() {
            self.loudest.push([0.0; WIDTH]);

            if self.loudest.len() > TILES_AT_MOST {
                self.loudest = self
                    .loudest
                    .chunks(2)
                    .map(|pair| {
                        let other = pair.last().unwrap_or(&pair[0]);
                        std::array::from_fn(|node| pair[0][node].max(other[node]))
                    })
                    .collect();
                self.frames *= 2;
                tile = frame / self.frames;
            }
        }
        &mut self.loudest[tile]
    }

    fn frames_left_of_the_tile_holding(&mut self, frame: usize) -> usize {
        self.holding(frame);
        self.frames - frame % self.frames
    }
}

impl Holding for Tiles<NODES> {
    fn holding(&mut self, frame: usize) -> &mut [f64; NODES] {
        Self::holding(self, frame)
    }

    fn frames_left_of_the_tile_holding(&mut self, frame: usize) -> usize {
        Self::frames_left_of_the_tile_holding(self, frame)
    }
}

struct Ranged {
    frames: usize,
    first: usize,
    loudest: Vec<[f64; NODES]>,
}

impl Ranged {
    const fn from_frame(frames: usize, frame: usize) -> Self {
        Self {
            frames,
            first: frame / frames,
            loudest: Vec::new(),
        }
    }

    fn merge_into(self, tiles: &mut Tiles<NODES>) {
        for (nth, more) in self.loudest.iter().enumerate() {
            let held = tiles.holding((self.first + nth) * self.frames);

            for (held, more) in held.iter_mut().zip(more) {
                *held = held.max(*more);
            }
        }
    }
}

impl Holding for Ranged {
    fn holding(&mut self, frame: usize) -> &mut [f64; NODES] {
        let tile = frame / self.frames - self.first;

        if tile >= self.loudest.len() {
            self.loudest.resize(tile + 1, [0.0; NODES]);
        }
        &mut self.loudest[tile]
    }

    fn frames_left_of_the_tile_holding(&mut self, frame: usize) -> usize {
        self.holding(frame);
        self.frames - frame % self.frames
    }
}

fn loudest_apart(
    start: f64,
    to: &[f64],
    from: &[f64],
    midway_to: &[f64],
    midway_from: &[f64],
) -> f64 {
    let mut lanes = [start; READ_LANES];
    let chunks = to
        .as_chunks::<READ_LANES>()
        .0
        .iter()
        .zip(from.as_chunks::<READ_LANES>().0)
        .zip(midway_to.as_chunks::<READ_LANES>().0)
        .zip(midway_from.as_chunks::<READ_LANES>().0);

    for (((to, from), midway_to), midway_from) in chunks {
        for lane in 0..READ_LANES {
            let at = (to[lane] - from[lane]).abs();
            let between = (midway_to[lane] - midway_from[lane]).abs();

            lanes[lane] = larger(lanes[lane], larger(at, between));
        }
    }

    let mut loudest = lanes.into_iter().fold(start, larger);
    let read = to.len() / READ_LANES * READ_LANES;

    for at in read..to.len() {
        loudest = larger(loudest, (to[at] - from[at]).abs());
        loudest = larger(loudest, (midway_to[at] - midway_from[at]).abs());
    }
    loudest
}

const fn larger(one: f64, other: f64) -> f64 {
    if one > other { one } else { other }
}

#[derive(Clone, Copy)]
struct History {
    planes: [Plane; HISTORY],
    heard: [f64; HISTORY],
}

impl History {
    const SILENT: Self = Self {
        planes: [[0.0; EDGES]; HISTORY],
        heard: [0.0; HISTORY],
    };

    fn after(self, planes: &[Plane], heard: &[f64]) -> Self {
        let taken = planes.len().min(HISTORY);
        let mut next = self;

        next.planes.rotate_left(taken);
        next.planes[HISTORY - taken..].copy_from_slice(&planes[planes.len() - taken..]);
        next.heard.rotate_left(taken);
        next.heard[HISTORY - taken..].copy_from_slice(&heard[heard.len() - taken..]);
        next
    }
}

struct Reading {
    levels: Box<[[f64; HISTORY + FRAMES_READ_AT_ONCE]; LEVELS]>,
    midway: Box<[[f64; FRAMES_READ_AT_ONCE]; LEVELS]>,
}

impl Reading {
    fn after(history: &History) -> Self {
        let mut reading = Self {
            levels: Box::new([[0.0; HISTORY + FRAMES_READ_AT_ONCE]; LEVELS]),
            midway: Box::new([[0.0; FRAMES_READ_AT_ONCE]; LEVELS]),
        };

        for (back, plane) in history.planes.iter().enumerate() {
            for (column, lane) in reading.levels[1..BANDS].iter_mut().zip(plane) {
                column[back] = *lane;
            }
        }

        reading.levels[BANDS][..HISTORY].copy_from_slice(&history.heard);
        reading
    }

    fn take_in(&mut self, passed: &[Plane], heard: &[f64]) {
        for (frame, plane) in passed.iter().enumerate() {
            for (column, lane) in self.levels[1..BANDS].iter_mut().zip(plane) {
                column[HISTORY + frame] = *lane;
            }
        }

        self.levels[BANDS][HISTORY..HISTORY + heard.len()].copy_from_slice(heard);
    }

    fn take_in_silence(&mut self, frames: usize) {
        for column in &mut self.levels[1..] {
            column[HISTORY..HISTORY + frames].fill(0.0);
        }
    }

    fn read_into(&mut self, frames: usize, into: &mut Heights) {
        for (midway, column) in self.midway[1..].iter_mut().zip(&self.levels[1..]) {
            let oldest = &column[..frames];
            let older = &column[1..=frames];
            let newer = &column[2..frames + 2];
            let levels = &column[HISTORY..HISTORY + frames];

            let reads = oldest.iter().zip(older).zip(newer).zip(levels);

            for (slot, (((oldest, older), newer), level)) in midway[..frames].iter_mut().zip(reads)
            {
                *slot = (9.0 * (older + newer) - oldest - level) / 16.0;
            }
        }

        for (node, height) in TREE.iter().zip(into.iter_mut()).skip(WHOLE + 1) {
            *height = loudest_apart(
                *height,
                &self.levels[node.to][HISTORY..HISTORY + frames],
                &self.levels[node.from][HISTORY..HISTORY + frames],
                &self.midway[node.to][..frames],
                &self.midway[node.from][..frames],
            );
        }

        for column in &mut self.levels[1..] {
            column.copy_within(frames..frames + HISTORY, 0);
        }
    }
}

struct Segment {
    start: usize,
    end: usize,
    before: Cascades,
    kept: Option<Vec<Plane>>,
}

struct Grid {
    chunk: usize,
    ends: Vec<usize>,
    longest: usize,
}

impl Grid {
    fn of(chunk: usize) -> Self {
        let segments = chunk.div_ceil(FRAMES_A_SEGMENT);
        Self {
            chunk,
            ends: (1..=segments).map(|nth| nth * chunk / segments).collect(),
            longest: chunk.div_ceil(segments),
        }
    }

    fn segment_ending(&self, start: usize) -> usize {
        let chunk_start = start / self.chunk * self.chunk;
        let into = start - chunk_start;

        chunk_start + self.ends[self.ends.partition_point(|end| *end <= into)]
    }
}

#[derive(Default)]
struct Keeping {
    spare: Vec<Vec<Plane>>,
    buffers: usize,
}

struct Piece {
    from: usize,
    planes: Vec<Plane>,
    kept: bool,
}

impl Piece {
    fn spent(self) -> Option<Vec<Plane>> {
        let mut planes = self.planes;

        planes.clear();
        self.kept.then_some(planes)
    }
}

#[derive(Clone, Copy)]
struct Settling {
    from: usize,
    to: usize,
    ahead: usize,
}

struct Settled {
    ranged: Ranged,
    first: Option<Piece>,
    history: Option<History>,
    spent: Vec<Vec<Plane>>,
}

struct Passing {
    coefficients: Coefficients,
    grid: Grid,
    buffers_at_most: usize,
    heard: Vec<f64>,
    base: usize,
}

impl Passing {
    fn noted(&self) -> usize {
        self.base + self.heard.len()
    }

    fn heard_over(&self, from: usize, frames: usize) -> &[f64] {
        &self.heard[from - self.base..from - self.base + frames]
    }

    fn pass(
        &self,
        forward: &mut Cascades,
        frames: Range<usize>,
        open: Option<&mut Segment>,
        fresh: &mut Vec<Segment>,
        keeping: &mut Keeping,
    ) {
        let mut at = frames.start;

        if let Some(segment) = open {
            let end = segment.end.min(frames.end);

            self.forward_into(forward, segment, at..end);
            at = end;
        }

        while at < frames.end {
            let kept = keeping.spare.pop().or_else(|| {
                (keeping.buffers < self.buffers_at_most).then(|| {
                    keeping.buffers += 1;
                    Vec::with_capacity(self.grid.longest)
                })
            });
            let mut segment = Segment {
                start: at,
                end: self.grid.segment_ending(at),
                before: *forward,
                kept,
            };

            let end = segment.end.min(frames.end);

            self.forward_into(forward, &mut segment, at..end);
            fresh.push(segment);
            at = end;
        }
    }

    fn forward_into(&self, forward: &mut Cascades, segment: &mut Segment, frames: Range<usize>) {
        let heard = self.heard_over(frames.start, frames.len());

        match &mut segment.kept {
            Some(kept) => kept.extend(heard.iter().map(|sample| {
                let mut lanes = [*sample; EDGES];

                forward.step(&self.coefficients, &mut lanes);
                lanes
            })),

            None => {
                for sample in heard {
                    let mut lanes = [*sample; EDGES];

                    forward.step(&self.coefficients, &mut lanes);
                }
            }
        }
    }

    fn passed_again(&self, segment: &Segment, end: usize) -> Vec<Plane> {
        let mut forward = segment.before;

        self.heard_over(segment.start, end - segment.start)
            .iter()
            .map(|sample| {
                let mut lanes = [*sample; EDGES];

                forward.step(&self.coefficients, &mut lanes);
                lanes
            })
            .collect()
    }

    fn passed_over<'segment>(
        &self,
        segment: &'segment Segment,
        until: usize,
    ) -> Cow<'segment, [Plane]> {
        let end = segment.end.min(until);

        match &segment.kept {
            Some(kept) => Cow::Borrowed(&kept[..end - segment.start]),
            None => Cow::Owned(self.passed_again(segment, end)),
        }
    }

    fn piece_of(&self, segment: &mut Segment, until: usize) -> Piece {
        let end = segment.end.min(until);
        let (planes, kept) = match segment.kept.take() {
            Some(mut kept) => {
                kept.truncate(end - segment.start);
                (kept, true)
            }

            None => (self.passed_again(segment, end), false),
        };
        Piece {
            from: segment.start,
            planes,
            kept,
        }
    }

    fn heard_beside(&self, piece: &Piece) -> &[f64] {
        self.heard_over(piece.from, piece.planes.len())
    }

    fn settle(
        &self,
        segments: &mut [Segment],
        jobs: &[Settling],
        history: &mut History,
        tiles: &mut Tiles<NODES>,
    ) -> Vec<Vec<Plane>> {
        let held: &[Segment] = segments;
        let margins = each(jobs.to_vec(), |job| self.margin_before(held, job));

        let mut bodies = Vec::with_capacity(jobs.len());
        let mut rest = segments;

        for job in jobs {
            let count = rest
                .iter()
                .take_while(|segment| segment.start < job.to)
                .count();
            let (body, after) = std::mem::take(&mut rest).split_at_mut(count);

            bodies.push(body);
            rest = after;
        }

        let tile_frames = tiles.frames;
        let settled = each(
            bodies
                .into_iter()
                .zip(jobs.iter().copied())
                .zip(margins)
                .collect(),
            |((body, job), margin)| self.settle_body(body, job, margin, tile_frames),
        );

        let mut firsts = Vec::with_capacity(settled.len());

        for job in settled {
            let primed = *history;

            *history = match (job.history, &job.first) {
                (Some(after), _) => after,
                (None, Some(first)) => history.after(&first.planes, self.heard_beside(first)),
                (None, None) => primed,
            };
            firsts.push((job, primed));
        }

        let read = each(firsts, |(mut job, primed)| {
            if let Some(first) = job.first.take() {
                self.read_piece(&mut job.ranged, &first, &primed);
                job.spent.extend(first.spent());
            }
            job
        });

        let mut spent = Vec::new();

        for job in read {
            job.ranged.merge_into(tiles);
            spent.extend(job.spent);
        }
        spent
    }

    fn margin_before(&self, segments: &[Segment], job: Settling) -> Cascades {
        let mut backward = Cascades::SILENT;

        for segment in segments
            .iter()
            .rev()
            .filter(|segment| segment.start < job.ahead && segment.end > job.to)
        {
            let from = segment.start.max(job.to);
            let passed = self.passed_over(segment, job.ahead);

            for lanes in passed[from - segment.start..].iter().rev() {
                let mut lanes = *lanes;

                backward.step(&self.coefficients, &mut lanes);
            }
        }
        backward
    }

    fn settle_body(
        &self,
        body: &mut [Segment],
        job: Settling,
        mut backward: Cascades,
        tile_frames: usize,
    ) -> Settled {
        let last = body.len() - 1;
        let last_from = body[last].start;
        let mut ranged = Ranged::from_frame(tile_frames, job.from);
        let mut history = None;
        let mut spent = Vec::new();
        let mut upcoming = Some(self.piece_of(&mut body[last], job.to));
        let mut waiting: Option<Piece> = None;
        let mut to_read: Option<(Piece, History)> = None;

        for nth in (0..=last).rev() {
            let Some(mut current) = upcoming.take() else {
                break;
            };
            let earlier = &mut body[..nth];
            let reading = to_read.take();
            let mut read = None;

            all_three(
                || finish_backward(&self.coefficients, &mut current.planes, &mut backward),
                || {
                    upcoming = earlier
                        .last_mut()
                        .map(|segment| self.piece_of(segment, job.to));
                },
                || {
                    read = reading.map(|(piece, primed)| {
                        self.read_piece(&mut ranged, &piece, &primed);
                        piece
                    });
                },
            );
            spent.extend(read.and_then(Piece::spent));

            let primed = History::SILENT.after(&current.planes, self.heard_beside(&current));

            if let Some(later) = waiting.take() {
                if later.from == last_from {
                    history = Some(primed.after(&later.planes, self.heard_beside(&later)));
                }

                to_read = Some((later, primed));
            }

            waiting = Some(current);
        }

        if let Some((piece, primed)) = to_read {
            self.read_piece(&mut ranged, &piece, &primed);
            spent.extend(piece.spent());
        }
        Settled {
            ranged,
            first: waiting,
            history,
            spent,
        }
    }

    fn read_piece(&self, ranged: &mut Ranged, piece: &Piece, primed: &History) {
        read_settled(
            &mut Reading::after(primed),
            ranged,
            &piece.planes,
            self.heard_beside(piece),
            piece.from,
        );
    }
}

struct Bank {
    index: usize,
    width: usize,
    margin: usize,
    passing: Passing,
    forward: Cascades,
    segments: Vec<Segment>,
    keeping: Keeping,
    begun: bool,
    forwarded: usize,
    history: History,
    tiles: Tiles<NODES>,
}

impl Noting for Bank {
    fn note(&mut self, interleaved: &[f32]) {
        Self::note(self, interleaved);
    }

    fn hears_any_pieces_alike(&self) -> bool {
        true
    }
}

impl Noting for Metered {
    fn note(&mut self, interleaved: &[f32]) {
        Self::note(self, interleaved);
    }

    fn hears_any_pieces_alike(&self) -> bool {
        true
    }
}

impl Bank {
    fn new(index: usize, width: usize, rate: SampleRate) -> Self {
        Self::keeping(index, width, rate, PLANES_KEPT_AT_MOST)
    }

    fn keeping(index: usize, width: usize, rate: SampleRate, kept_at_most: usize) -> Self {
        let hz = rate.hz() as usize;
        let grid = Grid::of((hz / CHUNKS_A_SECOND).max(1));
        Self {
            index,
            width,
            margin: (hz / MARGINS_A_SECOND).max(1),
            passing: Passing {
                coefficients: Coefficients::at(rate),
                buffers_at_most: kept_at_most / grid.longest,
                grid,
                heard: Vec::new(),
                base: 0,
            },
            forward: Cascades::SILENT,
            segments: Vec::new(),
            keeping: Keeping::default(),
            begun: false,
            forwarded: 0,
            history: History::SILENT,
            tiles: Tiles::each(tile_frames_at(hz)),
        }
    }

    #[cfg(test)]
    fn held_bytes(&self) -> usize {
        let kept = self
            .segments
            .iter()
            .filter_map(|segment| segment.kept.as_ref())
            .chain(&self.keeping.spare)
            .map(|kept| kept.capacity() * size_of::<Plane>())
            .sum::<usize>();

        self.passing.heard.capacity() * size_of::<f64>()
            + self.segments.capacity() * size_of::<Segment>()
            + kept
    }

    fn note(&mut self, interleaved: &[f32]) {
        let width = self.width;

        self.passing.heard.extend(
            interleaved
                .iter()
                .skip(self.index)
                .step_by(width)
                .map(|sample| f64::from(*sample)),
        );

        if !self.begun {
            if self.passing.heard.len() <= self.margin {
                return;
            }

            self.begin();
        }

        self.pass_and_settle();
    }

    fn begin(&mut self) {
        let heard = &self.passing.heard;
        let before = self.margin.min(heard.len().saturating_sub(1));

        for back in (1..=before).rev() {
            let mut lanes = [heard[back]; EDGES];

            self.forward.step(&self.passing.coefficients, &mut lanes);
        }

        self.begun = true;
    }

    fn ready(&self, reached: usize) -> Vec<Settling> {
        let chunk = self.passing.grid.chunk;

        (0..)
            .map(|nth| self.passing.base + nth * chunk)
            .map(|from| Settling {
                from,
                to: from + chunk,
                ahead: from + chunk + self.margin,
            })
            .take_while(|job| job.ahead <= reached)
            .collect()
    }

    fn complete_segments(&self) -> usize {
        let open = self
            .segments
            .last()
            .is_some_and(|segment| segment.end > self.forwarded);

        self.segments.len() - usize::from(open)
    }

    fn pass_and_settle(&mut self) {
        let complete = self.complete_segments();
        let reached = self
            .segments
            .get(complete)
            .map_or(self.forwarded, |segment| segment.start);
        let jobs = self.ready(reached);
        let frames = self.forwarded..self.passing.noted();

        let passing = &self.passing;
        let (done, open) = self.segments.split_at_mut(complete);
        let (forward, keeping) = (&mut self.forward, &mut self.keeping);
        let (history, tiles) = (&mut self.history, &mut self.tiles);
        let mut fresh = Vec::new();
        let mut spent = Vec::new();

        together(
            || {
                passing.pass(
                    forward,
                    frames.clone(),
                    open.first_mut(),
                    &mut fresh,
                    keeping,
                )
            },
            || spent = passing.settle(done, &jobs, history, tiles),
        );

        self.segments.append(&mut fresh);
        self.keeping.spare.append(&mut spent);
        self.forwarded = frames.end;

        if let Some(job) = jobs.last() {
            self.let_go_before(job.to);
        }
    }

    fn forward_to(&mut self, end: usize) {
        let complete = self.complete_segments();
        let mut fresh = Vec::new();

        self.passing.pass(
            &mut self.forward,
            self.forwarded..end,
            self.segments[complete..].first_mut(),
            &mut fresh,
            &mut self.keeping,
        );
        self.segments.append(&mut fresh);
        self.forwarded = end;
    }

    fn let_go_before(&mut self, frame: usize) {
        let settled = self
            .segments
            .iter()
            .take_while(|segment| segment.start < frame)
            .count();

        self.segments.drain(..settled);
        self.passing.heard.drain(..frame - self.passing.base);
        self.passing.base = frame;
    }

    fn finished(mut self) -> Tiles<NODES> {
        if !self.begun {
            self.begin();
        }

        let total = self.passing.noted();

        self.forward_to(total);

        let mut jobs = self.ready(total);

        let tail_from = jobs.last().map_or(self.passing.base, |job| job.to);
        let held = total - tail_from;
        let after = self.margin.min(held.saturating_sub(1));
        let mirrored: Vec<f64> = (1..=after)
            .map(|ahead| self.passing.heard[total - 1 - ahead - self.passing.base])
            .collect();

        self.passing.heard.extend(mirrored);
        self.forward_to(total + after);

        if held > 0 {
            jobs.push(Settling {
                from: tail_from,
                to: total,
                ahead: total + after,
            });
        }

        self.passing.settle(
            &mut self.segments,
            &jobs,
            &mut self.history,
            &mut self.tiles,
        );

        let mut reading = Reading::after(&self.history);

        reading.take_in_silence(LAST_MIDPOINT_FRAMES);
        reading.read_into(
            LAST_MIDPOINT_FRAMES,
            self.tiles.holding(total.saturating_sub(1)),
        );
        self.tiles
    }
}

fn on_the_crew() -> bool {
    rayon::current_thread_index().is_some()
}

fn together(one: impl FnOnce() + Send, other: impl FnOnce() + Send) {
    if on_the_crew() {
        rayon::join(one, other);
    } else {
        one();
        other();
    }
}

fn all_three(one: impl FnOnce() + Send, two: impl FnOnce() + Send, three: impl FnOnce() + Send) {
    together(one, || together(two, three));
}

fn each<T: Send, U: Send>(items: Vec<T>, work: impl Fn(T) -> U + Send + Sync) -> Vec<U> {
    if items.len() > 1 && on_the_crew() {
        items.into_par_iter().map(work).collect()
    } else {
        items.into_iter().map(work).collect()
    }
}

fn finish_backward(coefficients: &Coefficients, settled: &mut [Plane], backward: &mut Cascades) {
    for lanes in settled.iter_mut().rev() {
        backward.step(coefficients, lanes);
    }
}

fn read_settled(
    reading: &mut Reading,
    tiles: &mut impl Holding,
    settled: &[Plane],
    heard: &[f64],
    base: usize,
) {
    let frames = settled.len();
    let mut at = 0;

    while at < frames {
        let frame = base + at;
        let run = tiles
            .frames_left_of_the_tile_holding(frame)
            .min(FRAMES_READ_AT_ONCE)
            .min(frames - at);

        reading.take_in(&settled[at..at + run], &heard[at..at + run]);
        reading.read_into(run, tiles.holding(frame));
        at += run;
    }
}

struct Metered {
    width: usize,
    meter: TruePeakMeter,
    metered: Vec<f32>,
    metered_from: usize,
    tile_frames: usize,
    noted: usize,
    tiles: Tiles<1>,
}

impl Metered {
    fn new(rate: SampleRate, width: usize) -> Self {
        let tile_frames = tile_frames_at(rate.hz() as usize);
        Self {
            width,
            meter: TruePeakMeter::at(rate, NonZeroUsize::new(width).unwrap_or(NonZeroUsize::MIN)),
            metered: Vec::new(),
            metered_from: 0,
            tile_frames,
            noted: 0,
            tiles: Tiles::each(tile_frames),
        }
    }

    fn note(&mut self, interleaved: &[f32]) {
        let mut left = interleaved;

        while left.len() >= self.width {
            if self.metered.is_empty() {
                self.metered_from = self.noted;
            }

            let room = self.tile_frames - self.noted % self.tile_frames;
            let taken = room.min(left.len() / self.width);
            let (these, rest) = left.split_at(taken * self.width);

            self.metered.extend_from_slice(these);
            self.noted += taken;
            left = rest;

            if self.noted.is_multiple_of(self.tile_frames) {
                self.read_what_was_metered();
            }
        }
    }

    fn read_what_was_metered(&mut self) {
        let peak = self.meter.take(&self.metered);
        let [whole] = self.tiles.holding(self.metered_from);

        *whole = whole.max(peak);
        self.metered.clear();
    }

    fn finished(mut self) -> Tiles<1> {
        if !self.metered.is_empty() {
            self.read_what_was_metered();
        }

        let ringing = self.meter.finish();
        let [whole] = self.tiles.holding(self.noted.saturating_sub(1));

        *whole = whole.max(ringing);
        self.tiles
    }
}

pub(crate) struct Split {
    pub(crate) peaks: BandPeaks,
    pub(crate) true_peak: f64,
}

pub(crate) struct Splitting {
    banks: Vec<Bank>,
    metered: Metered,
    shortfalls: Lanes,
    coinciding: Coinciding,
}

impl Splitting {
    pub(crate) fn new(rate: SampleRate, channels: usize) -> Self {
        let channels = channels.max(1);
        Self {
            banks: (0..channels)
                .map(|index| Bank::new(index, channels, rate))
                .collect(),
            metered: Metered::new(rate, channels),
            shortfalls: shortfalls_at(rate),
            coinciding: Coinciding::new(rate, channels),
        }
    }

    #[cfg(test)]
    pub(crate) fn note(&mut self, interleaved: &[f32]) {
        self.coinciding.note(interleaved);
        self.metered.note(interleaved);

        for bank in &mut self.banks {
            bank.note(interleaved);
        }
    }

    pub(crate) fn stages(&mut self) -> impl Iterator<Item = &mut dyn Noting> {
        self.banks
            .iter_mut()
            .map(|bank| bank as &mut dyn Noting)
            .chain(std::iter::once(&mut self.metered as &mut dyn Noting))
            .chain(self.coinciding.stages())
    }

    pub(crate) fn finished(self) -> Split {
        if self.metered.noted == 0 {
            return Split {
                peaks: BandPeaks::SILENT,
                true_peak: 0.0,
            };
        }

        let mut tiles = Vec::new();

        for bank in self.banks {
            let finished = bank.finished();
            if tiles.is_empty() {
                tiles = finished.loudest;
            } else {
                for (held, more) in tiles.iter_mut().zip(&finished.loudest) {
                    let held: &mut Heights = held;

                    for (held, more) in held.iter_mut().zip(more) {
                        *held = held.max(*more);
                    }
                }
            }
        }

        let metered = self.metered.finished().loudest;
        let metered_peak = metered
            .iter()
            .fold(0.0, |loudest, [whole]| f64::max(loudest, *whole));

        for (heights, [whole]) in tiles.iter_mut().zip(metered) {
            heights[WHOLE] = whole;
        }

        for heights in &mut tiles {
            for (height, node) in heights.iter_mut().zip(&TREE).skip(WHOLE + 1) {
                *height /= self.shortfalls[node.to - 1];
            }
        }

        let true_peak = tiles
            .iter()
            .fold(0.0, |loudest, heights| f64::max(loudest, heights[WHOLE]));
        Split {
            peaks: grouped(&tiles).held_together(self.coinciding.finished(true_peak).as_ref()),
            true_peak: metered_peak,
        }
    }
}

fn tile_frames_at(hz: usize) -> usize {
    (hz / TILES_A_SECOND).max(1)
}

fn shortfalls_at(rate: SampleRate) -> Lanes {
    let hz = f64::from(rate.hz());
    let nyquist = hz / 2.0;
    std::array::from_fn(|band| {
        let upper = if band + 1 < BANDS {
            edge_of(band + 1) * 2.0_f64.powf(OCTAVES_BEYOND_A_BAND_READ)
        } else {
            nyquist
        };
        let angle = TAU * upper.min(WIDEST_EDGE_OF_A_BAND_READ * nyquist) / hz;
        shortfall(angle).max(LEAST_SEEN_OF_A_PEAK)
    })
}

fn shortfall(angle: f64) -> f64 {
    (0..PROBE_OFFSETS)
        .map(|step| {
            let offset = angle * step as f64 / PROBE_OFFSETS as f64;
            let tone: Vec<f64> = (-PROBE_FRAMES..=PROBE_FRAMES)
                .map(|frame| (angle * frame as f64 - offset).cos())
                .collect();
            tone.windows(4)
                .flat_map(|four| {
                    let midway = (9.0 * (four[1] + four[2]) - four[0] - four[3]) / 16.0;
                    [four[3].abs(), midway.abs()]
                })
                .fold(0.0, f64::max)
        })
        .fold(f64::INFINITY, f64::min)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::crew::Crew;

    const RATE: SampleRate = SampleRate::HZ_44100;

    fn faded_tone(hertz: f64, amplitude: f64, channels: usize) -> Vec<f32> {
        let frames = RATE.hz() as usize * 2;
        (0..frames)
            .flat_map(|frame| {
                let position = frame as f64 / frames as f64;
                let envelope = (PI * position).sin().powi(2);
                let sample = (TAU * hertz * frame as f64 / f64::from(RATE.hz())).sin()
                    * amplitude
                    * envelope;
                vec![sample as f32; channels]
            })
            .collect()
    }

    fn peaks_of(signal: &[f32], channels: usize, piece: usize) -> BandPeaks {
        let mut splitting = Splitting::new(RATE, channels);

        for part in signal.chunks(piece * channels) {
            splitting.note(part);
        }
        splitting.finished().peaks
    }

    fn peaks_on_a_crew(signal: &[f32], channels: usize, crew: Crew) -> BandPeaks {
        let mut splitting = Splitting::new(RATE, channels);

        crew.fanned(
            RATE.hz() as usize * channels,
            splitting.stages().collect(),
            &|| false,
            |feed| {
                for part in signal.chunks(4_096 * channels) {
                    let _ = feed(part);
                }
            },
        )
        .expect("a pass");
        splitting.finished().peaks
    }

    fn leaves(peaks: &BandPeaks) -> Vec<f64> {
        (0..BANDS)
            .map(|band| {
                let leaf = TREE
                    .iter()
                    .position(|node| node.halves.is_none() && node.from == band)
                    .expect("a leaf");
                peaks
                    .moments()
                    .map(|heights| heights[leaf])
                    .fold(0.0, f64::max)
            })
            .collect()
    }

    fn whole(peaks: &BandPeaks) -> f64 {
        peaks
            .moments()
            .map(|heights| heights[WHOLE])
            .fold(0.0, f64::max)
    }

    fn noisy_planes(frames: usize) -> (Vec<Plane>, Vec<f64>) {
        let mut state = 0x9e37_79b9_u32;

        let mut next = move || {
            state ^= state << 13;
            state ^= state >> 17;
            state ^= state << 5;
            f64::from(state) / f64::from(u32::MAX) * 2.0 - 1.0
        };

        let planes = (0..frames)
            .map(|frame| {
                let swell = (frame as f64 / 3_000.0).sin().abs();
                std::array::from_fn(|_| next() * swell)
            })
            .collect();
        let heard = (0..frames).map(|_| next()).collect();
        (planes, heard)
    }

    fn pool_of(threads: usize) -> rayon::ThreadPool {
        rayon::ThreadPoolBuilder::new()
            .num_threads(threads)
            .build()
            .expect("a pool")
    }

    fn bits_of(tiles: &Tiles<NODES>) -> Vec<Vec<u64>> {
        tiles
            .loudest
            .iter()
            .map(|heights| heights.iter().map(|height| height.to_bits()).collect())
            .collect()
    }

    fn history_of(reading: &Reading) -> Vec<Vec<u64>> {
        reading
            .levels
            .iter()
            .map(|column| column[..HISTORY].iter().map(|at| at.to_bits()).collect())
            .collect()
    }

    fn read_whole(tiles: &mut Tiles<NODES>, planes: &[Plane], heard: &[f64]) -> Reading {
        let mut reading = Reading::after(&History::SILENT);

        read_settled(&mut reading, tiles, planes, heard, 0);
        reading
    }

    fn read_in_pieces_backwards(
        tiles: &mut Tiles<NODES>,
        planes: &[Plane],
        heard: &[f64],
        cuts: &[usize],
    ) -> Reading {
        let edges: Vec<usize> = std::iter::once(0)
            .chain(cuts.iter().copied())
            .chain(std::iter::once(planes.len()))
            .collect();
        let tile_frames = tiles.frames;

        let pieces: Vec<Ranged> = edges
            .windows(2)
            .rev()
            .map(|edge| {
                let (from, to) = (edge[0], edge[1]);
                let primed = History::SILENT.after(&planes[..from], &heard[..from]);
                let mut ranged = Ranged::from_frame(tile_frames, from);

                read_settled(
                    &mut Reading::after(&primed),
                    &mut ranged,
                    &planes[from..to],
                    &heard[from..to],
                    from,
                );
                ranged
            })
            .collect();

        for ranged in pieces {
            ranged.merge_into(tiles);
        }
        Reading::after(&History::SILENT.after(planes, heard))
    }

    #[test]
    fn a_reading_parted_into_primed_pieces_is_the_reading_made_whole() {
        let (planes, heard) = noisy_planes(40_000);

        for tile_frames in [1, 97, 2_205] {
            let mut whole = Tiles::each(tile_frames);
            let mut parted = Tiles::each(tile_frames);

            let whole_reading = read_whole(&mut whole, &planes, &heard);
            let parted_reading =
                read_in_pieces_backwards(&mut parted, &planes, &heard, &[2, 17_001, 17_004]);

            assert_eq!(whole.frames, parted.frames, "{tile_frames}");
            assert_eq!(bits_of(&whole), bits_of(&parted), "{tile_frames}");
            assert_eq!(
                history_of(&whole_reading),
                history_of(&parted_reading),
                "{tile_frames}"
            );
        }
    }

    #[test]
    fn tiles_that_doubled_while_a_reading_was_parted_are_the_tiles_that_doubled_whole() {
        let (planes, heard) = noisy_planes(TILES_AT_MOST + 5_000);
        let mut whole = Tiles::each(1);
        let mut parted = Tiles::each(1);

        read_whole(&mut whole, &planes, &heard);
        read_in_pieces_backwards(&mut parted, &planes, &heard, &[4_096, TILES_AT_MOST - 3]);

        assert!(whole.frames > 1);
        assert_eq!(whole.frames, parted.frames);
        assert_eq!(bits_of(&whole), bits_of(&parted));
    }

    #[test]
    fn a_stream_noted_on_a_wide_pool_has_the_peaks_it_has_noted_alone() {
        for channels in [1, 2] {
            let signal = loud_and_bright(channels);

            let alone = peaks_of(&signal, channels, 4_096);
            let wide = pool_of(6).install(|| peaks_of(&signal, channels, 4_096));
            let wide_in_odd_pieces = pool_of(3).install(|| peaks_of(&signal, channels, 7_919));

            assert_eq!(alone, wide, "{channels} channels");
            assert_eq!(alone, wide_in_odd_pieces, "{channels} channels");
        }
    }

    fn tiles_of_banks(
        signal: &[f32],
        channels: usize,
        piece: usize,
        kept: usize,
    ) -> Vec<Vec<Vec<u64>>> {
        let mut banks: Vec<Bank> = (0..channels)
            .map(|index| Bank::keeping(index, channels, RATE, kept))
            .collect();

        for part in signal.chunks(piece * channels) {
            for bank in &mut banks {
                bank.note(part);
            }
        }
        banks
            .into_iter()
            .map(|bank| bits_of(&bank.finished()))
            .collect()
    }

    #[test]
    fn a_bank_keeping_no_planes_settles_the_bits_one_keeping_every_plane_does() {
        let signal = loud_and_bright(2);
        let pool = pool_of(4);

        for piece in [1_000, 7_919, RATE.hz() as usize] {
            let every = tiles_of_banks(&signal, 2, piece, usize::MAX);

            for kept in [0, 3 * FRAMES_A_SEGMENT, PLANES_KEPT_AT_MOST] {
                let alone = tiles_of_banks(&signal, 2, piece, kept);
                let on_a_pool = pool.install(|| tiles_of_banks(&signal, 2, piece, kept));

                assert!(alone == every, "{kept} planes kept, pieces of {piece}");
                assert!(
                    on_a_pool == every,
                    "{kept} planes kept on a pool, pieces of {piece}"
                );
            }
        }
    }

    fn most_held_by_a_bank(rate: SampleRate, seconds: usize, slab: usize) -> usize {
        let mut bank = Bank::new(0, 1, rate);
        let hz = rate.hz() as usize;
        let slab: Vec<f32> = (0..slab)
            .map(|frame| (TAU * 40.0 * frame as f64 / hz as f64).sin() as f32 * 0.5)
            .collect();
        let mut most = 0;

        for _ in 0..seconds * hz / slab.len() {
            bank.note(&slab);
            most = most.max(bank.held_bytes());

            assert!(bank.keeping.buffers * bank.passing.grid.longest <= PLANES_KEPT_AT_MOST);
        }
        most
    }

    #[test]
    fn a_bank_holds_under_its_bound_at_any_rate() {
        const BYTES_A_BANK_HOLDS_AT_MOST: usize = 24 << 20;

        for rate in [
            SampleRate::HZ_44100,
            SampleRate::HZ_96000,
            SampleRate::HZ_192000,
        ] {
            let hz = rate.hz() as usize;

            for slab in [hz / 4, hz + 1_000] {
                let most = most_held_by_a_bank(rate, 20, slab);

                assert!(
                    most <= BYTES_A_BANK_HOLDS_AT_MOST,
                    "{most} bytes at {hz} Hz in slabs of {slab}"
                );
            }
        }
    }

    #[test]
    fn a_tone_is_held_between_the_bands_around_it_and_they_hold_no_more_than_it_does() {
        let measured = peaks_of(&faded_tone(1_000.0, 0.8, 2), 2, 4_096);
        let peaks = leaves(&measured);

        let together: f64 = peaks.iter().sum();
        let loudest = peaks.iter().copied().fold(0.0, f64::max);

        assert!((0.8..0.8 * 1.05).contains(&together), "{together}");
        assert!(loudest < 0.8 * 0.6, "{loudest}");
        assert!((whole(&measured) - 0.8).abs() < 0.8 * 0.02, "{measured:?}");
    }

    fn loud_and_bright(channels: usize) -> Vec<f32> {
        let frames = RATE.hz() as usize * 3;
        let mut state = 0x2545_f491_u32;
        (0..frames)
            .flat_map(|frame| {
                state ^= state << 13;
                state ^= state >> 17;
                state ^= state << 5;

                let hiss = f64::from(state) / f64::from(u32::MAX) - 0.5;
                let swell = 0.2 + 0.7 * (PI * frame as f64 / frames as f64).sin().powi(2);
                (0..channels).map(move |channel| {
                    let tone = (TAU * (9_000.0 + 2_300.0 * channel as f64) * frame as f64
                        / f64::from(RATE.hz()))
                    .sin();
                    (swell * (0.7 * tone + 0.3 * hiss)) as f32
                })
            })
            .collect()
    }

    #[test]
    fn the_peak_of_the_tiles_is_the_one_a_true_peak_meter_reads_over_the_whole_song() {
        for channels in [1, 2, 6] {
            let signal = loud_and_bright(channels);
            let mut meter =
                TruePeakMeter::at(RATE, NonZeroUsize::new(channels).expect("a channel"));

            meter.note(&signal);

            let read_whole = meter.finish();
            let sampled = signal.iter().fold(0.0_f64, |loudest, sample| {
                loudest.max(f64::from(sample.abs()))
            });

            assert!(read_whole > sampled, "{read_whole} against {sampled}");

            for piece in [signal.len() / channels, 1_000, 7_919] {
                let mut splitting = Splitting::new(RATE, channels);

                for part in signal.chunks(piece * channels) {
                    splitting.note(part);
                }

                assert_eq!(
                    splitting.finished().true_peak.to_bits(),
                    read_whole.to_bits(),
                    "{channels} channels in pieces of {piece}",
                );
            }
        }
    }

    #[test]
    fn a_song_with_no_frames_has_no_true_peak() {
        assert_eq!(Splitting::new(RATE, 2).finished().true_peak, 0.0);
    }

    #[test]
    fn a_stream_noted_in_pieces_has_the_peaks_it_has_noted_whole() {
        let signal = faded_tone(250.0, 0.6, 2);

        let whole = peaks_of(&signal, 2, signal.len() / 2);
        let in_blocks = peaks_of(&signal, 2, 1_000);
        let in_odd_blocks = peaks_of(&signal, 2, 7_919);

        assert_eq!(whole, in_blocks);
        assert_eq!(whole, in_odd_blocks);
    }

    #[test]
    fn a_stream_heard_on_a_crew_has_the_peaks_it_has_heard_alone() {
        let signal = faded_tone(250.0, 0.6, 2);
        let long: Vec<f32> = signal
            .iter()
            .chain(&signal)
            .chain(&signal)
            .copied()
            .collect();

        let alone = peaks_of(&long, 2, 4_096);

        assert_eq!(alone, peaks_on_a_crew(&long, 2, Crew::Background));
        assert_eq!(alone, peaks_on_a_crew(&long, 2, Crew::AsTheMachineAllows));
    }

    #[test]
    fn the_louder_of_two_channels_sets_the_peak_of_each_band_and_silence_has_none() {
        let mut stereo = Vec::new();

        for (loud, quiet) in faded_tone(500.0, 0.7, 1)
            .into_iter()
            .zip(faded_tone(500.0, 0.1, 1))
        {
            stereo.extend([quiet, loud]);
        }

        let silence = vec![0.0_f32; RATE.hz() as usize * 2];

        let heard = peaks_of(&stereo, 2, 4_096);
        let mono_of_the_louder = peaks_of(&faded_tone(500.0, 0.7, 1), 1, 4_096);

        assert_eq!(heard, mono_of_the_louder);
        assert!(peaks_of(&silence, 1, 4_096).is_silent());
    }

    #[test]
    fn a_stream_shorter_than_the_margin_still_has_its_peaks() {
        let signal: Vec<f32> = (0..300)
            .map(|frame| {
                (TAU * 1_000.0 * f64::from(frame) / f64::from(RATE.hz())).sin() as f32 * 0.5
            })
            .collect();

        let peaks = peaks_of(&signal, 1, 100);

        assert!(!peaks.is_silent());
    }

    #[test]
    fn a_burst_is_kept_apart_from_a_tone_heard_long_after_it() {
        let rate = f64::from(RATE.hz());
        let signal: Vec<f32> = (0..RATE.hz() as usize * 3)
            .map(|frame| {
                let seconds = frame as f64 / rate;
                let burst = if (0.5..0.6).contains(&seconds) {
                    (TAU * 60.0 * seconds).sin() * 0.7
                } else {
                    0.0
                };
                let tone = if (2.0..2.5).contains(&seconds) {
                    (TAU * 6_000.0 * seconds).sin() * 0.6
                } else {
                    0.0
                };
                (burst + tone) as f32
            })
            .collect();
        let low = TREE
            .iter()
            .position(|node| node.from == 0 && node.to == BANDS / 2)
            .expect("the lower half");
        let high = TREE
            .iter()
            .position(|node| node.from == BANDS / 2 && node.to == BANDS)
            .expect("the upper half");

        let peaks = peaks_of(&signal, 1, 4_096);

        assert!(peaks.moments().count() >= 2);
        assert!(
            peaks
                .moments()
                .all(|heights| heights[low] < 0.2 || heights[high] < 0.2),
            "{peaks:?}"
        );
    }
}
