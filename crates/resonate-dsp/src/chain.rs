use std::{mem, sync::Arc};

use resonate_core::{AppliedGain, StreamSpec, Volume, eq::Profile};

use crate::{BalanceConfig, Easing, Error, ProcessCount, Processor, Recall, Result};

pub struct Chain {
    stages: Vec<Box<dyn Processor>>,
    specs: Vec<StreamSpec>,
    widths: Vec<usize>,
    scratch: [Vec<f64>; 2],
    input: StreamSpec,
    input_channels: usize,
    output_channels: usize,
    max_process_frames: usize,
    max_output_frames: usize,
    max_flush_frames: usize,
    latency: f64,
    back: Back,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Back {
    pub from: usize,
    pub spec: StreamSpec,
    pub frames_in: usize,
    pub draining_in: usize,
}

pub struct Front {
    stages: Vec<Box<dyn Processor>>,
    specs: Vec<StreamSpec>,
    input: StreamSpec,
}

impl Front {
    pub fn output(&self) -> StreamSpec {
        self.specs.last().copied().unwrap_or(self.input)
    }
}

impl Chain {
    pub fn builder(input: StreamSpec) -> ChainBuilder {
        ChainBuilder {
            input,
            front: None,
            stages: Vec::new(),
            max_frames_in: 0,
            draining_in: 0,
            back_from: None,
        }
    }

    pub fn builder_after(front: Front) -> ChainBuilder {
        ChainBuilder {
            input: front.input,
            front: Some(front),
            stages: Vec::new(),
            max_frames_in: 0,
            draining_in: 0,
            back_from: None,
        }
    }

    pub fn rejoined(front: Front, back: Self, max_frames_in: usize) -> Self {
        let back_from = front.stages.len();
        let mut stages = front.stages;
        let mut specs = front.specs;

        stages.extend(back.stages);
        specs.extend(back.specs);
        assembled(front.input, stages, specs, max_frames_in, 0, back_from)
    }

    fn front_len(&self) -> Option<usize> {
        self.stages
            .iter()
            .rposition(|stage| stage.is_carried_across_a_reshape())
            .map(|at| at + 1)
    }

    pub fn max_flush_frames_behind_the_front(&self) -> usize {
        let taken = self.front_len().unwrap_or(0);
        flushed_through(self.stages.get(taken..).unwrap_or_default())
    }

    pub fn take_the_front(&mut self) -> Option<Front> {
        let taken = self.front_len()?;
        Some(self.take_the_first(taken))
    }

    pub fn take_what_comes_before_the_back(&mut self) -> Front {
        self.take_the_first(self.back.from)
    }

    fn take_the_first(&mut self, taken: usize) -> Front {
        let taken = taken.min(self.stages.len());
        let front = Front {
            stages: self.stages.drain(..taken).collect(),
            specs: self.specs.drain(..taken).collect(),
            input: self.input,
        };

        self.widths.drain(..taken);
        self.input = front.output();
        self.input_channels = self.input.channel_count().get() as usize;
        self.max_flush_frames = flushed_through(&self.stages);
        self.latency = 0.0;
        self.back.from = self.back.from.saturating_sub(taken);
        front
    }

    #[cfg(test)]
    pub const fn stage_count(&self) -> usize {
        self.stages.len()
    }

    pub const fn is_transparent(&self) -> bool {
        self.stages.is_empty()
    }

    pub const fn latency_frames(&self) -> f64 {
        self.latency
    }

    pub const fn max_process_frames(&self) -> usize {
        self.max_process_frames
    }

    pub const fn max_output_frames(&self) -> usize {
        self.max_output_frames
    }

    pub const fn max_flush_frames(&self) -> usize {
        self.max_flush_frames
    }

    pub const fn back(&self) -> Back {
        self.back
    }

    pub fn reset(&mut self) {
        for stage in &mut self.stages {
            stage.reset();
        }
    }

    pub fn forget_the_source_heard(&mut self) {
        for stage in &mut self.stages {
            stage.forget_the_source_heard();
        }
    }

    pub fn set_gain(&mut self, volume: Volume, replay_gain: AppliedGain) {
        for stage in &mut self.stages {
            stage.set_gain(volume, replay_gain);
        }
    }

    pub fn frames_it_holds(&self) -> usize {
        let ends_at = f64::from(self.specs.last().unwrap_or(&self.input).rate.hz());
        let off_its_latency: f64 = self
            .stages
            .iter()
            .zip(&self.specs)
            .map(|(stage, spec)| {
                let past = stage.frames_past_its_latency() as f64;
                let short = stage.frames_short_of_its_latency() as f64;
                (past - short) * ends_at / f64::from(spec.rate.hz())
            })
            .sum();
        (self.latency + off_its_latency).round().max(0.0) as usize
    }

    pub fn set_gain_after_what_it_holds(&mut self, volume: Volume, replay_gain: AppliedGain) {
        let held = self
            .frames_it_holds()
            .saturating_sub(self.frames_held_after_the_gain());

        for stage in &mut self.stages {
            stage.set_gain_after(volume, replay_gain, held);
        }
    }

    pub fn frames_before_the_gain_settles(&self) -> usize {
        self.stages
            .iter()
            .map(|stage| stage.frames_before_the_gain_settles())
            .max()
            .unwrap_or(0)
    }

    pub fn set_equalisation(&mut self, profile: &Arc<Profile>) {
        for stage in &mut self.stages {
            stage.set_equalisation(profile);
        }
    }

    pub fn set_balance(&mut self, config: BalanceConfig) {
        for stage in &mut self.stages {
            stage.set_balance(config);
        }
    }

    pub fn gain_amplitude(&self) -> Option<f32> {
        self.stages.iter().find_map(|stage| stage.gain_amplitude())
    }

    pub fn frames_held_after_the_gain(&self) -> usize {
        let Some(gain) = self
            .stages
            .iter()
            .position(|stage| stage.gain_amplitude().is_some())
        else {
            return 0;
        };
        self.stages
            .iter()
            .skip(gain + 1)
            .map(|stage| stage.frames_held())
            .sum()
    }

    pub fn ease_equalisation(&mut self, easing: Easing) {
        for stage in &mut self.stages {
            stage.ease_equalisation(easing);
        }
    }

    pub fn is_ramping(&self) -> bool {
        self.stages.iter().any(|stage| stage.is_ramping())
    }

    pub fn overs(&self) -> u64 {
        self.stages
            .iter()
            .fold(0, |counted, stage| counted.saturating_add(stage.overs()))
    }

    fn copy(source: &[f64], destination: &mut [f64]) -> usize {
        let samples = source.len().min(destination.len());

        if let (Some(from), Some(into)) = (source.get(..samples), destination.get_mut(..samples)) {
            into.copy_from_slice(from);
        }
        samples
    }

    pub fn process(&mut self, input: &[f64], output: &mut [f64]) -> ProcessCount {
        self.processed(input, output, None)
    }

    pub fn process_recalled(
        &mut self,
        input: &[f64],
        output: &mut [f64],
        recall: &mut Recall,
    ) -> ProcessCount {
        self.processed(input, output, Some(recall))
    }

    fn processed(
        &mut self,
        input: &[f64],
        output: &mut [f64],
        mut recall: Option<&mut Recall>,
    ) -> ProcessCount {
        let widths = &self.widths;
        let back_from = self.back.from;
        let output_channels = self.output_channels;
        let [front, back] = &mut self.scratch;

        let Some((last, leading)) = self.stages.split_last_mut() else {
            let frames = Self::copy(input, output) / self.input_channels;

            if let Some(recall) = recall {
                recall.enter(output.get(..frames * output_channels).unwrap_or_default());
            }

            return ProcessCount {
                frames_in: frames,
                frames_out: frames,
            };
        };

        let mut source = front.as_mut_slice();
        let mut destination = back.as_mut_slice();
        let mut frames_in = None;
        let mut frames = 0;
        let mut channels = self.input_channels;

        for (at, (stage, width)) in leading.iter_mut().zip(widths).enumerate() {
            let taken = match frames_in {
                None => input,
                Some(_) => source.get(..frames * channels).unwrap_or_default(),
            };
            let count = stage.process(taken, destination);

            if at == back_from
                && let Some(recall) = recall.as_deref_mut()
            {
                recall.enter(taken.get(..count.frames_in * channels).unwrap_or_default());
            }

            frames_in.get_or_insert(count.frames_in);
            frames = count.frames_out;
            channels = *width;
            mem::swap(&mut source, &mut destination);
        }

        let taken = match frames_in {
            None => input,
            Some(_) => source.get(..frames * channels).unwrap_or_default(),
        };
        let count = last.process(taken, output);

        if let Some(recall) = recall {
            if back_from == leading.len() {
                recall.enter(taken.get(..count.frames_in * channels).unwrap_or_default());
            } else if back_from > leading.len() {
                recall.enter(
                    output
                        .get(..count.frames_out * output_channels)
                        .unwrap_or_default(),
                );
            }
        }

        ProcessCount {
            frames_in: frames_in.unwrap_or(count.frames_in),
            frames_out: count.frames_out,
        }
    }

    pub fn flush(&mut self, output: &mut [f64]) -> Result<usize> {
        self.flushed(output, None)
    }

    pub fn flush_recalled(&mut self, output: &mut [f64], recall: &mut Recall) -> Result<usize> {
        self.flushed(output, Some(recall))
    }

    fn flushed(&mut self, output: &mut [f64], recall: Option<&mut Recall>) -> Result<usize> {
        let capacity = output.len() / self.output_channels;

        if capacity < self.max_flush_frames {
            return Err(Error::OutputTooSmall {
                capacity,
                required: self.max_flush_frames,
            });
        }
        Ok(self.drained_into(output, recall))
    }

    fn drained_into(&mut self, output: &mut [f64], mut recall: Option<&mut Recall>) -> usize {
        let widths = &self.widths;
        let back_from = self.back.from;
        let output_channels = self.output_channels;
        let stage_count = self.stages.len();
        let [front, back] = &mut self.scratch;

        let Some((last, leading)) = self.stages.split_last_mut() else {
            return 0;
        };
        let Some((first, middle)) = leading.split_first_mut() else {
            let drained = last.flush(output);

            if back_from >= stage_count
                && let Some(recall) = recall
            {
                recall.enter(output.get(..drained * output_channels).unwrap_or_default());
            }

            return drained;
        };

        let mut source = front.as_mut_slice();
        let mut destination = back.as_mut_slice();

        let mut frames = first.flush(destination);
        let mut channels = widths.first().copied().unwrap_or(self.input_channels);

        mem::swap(&mut source, &mut destination);

        for (at, (stage, width)) in middle.iter_mut().zip(widths.iter().skip(1)).enumerate() {
            let taken = source.get(..frames * channels).unwrap_or_default();

            if at + 1 == back_from
                && let Some(recall) = recall.as_deref_mut()
            {
                recall.enter(taken);
            }

            frames = Self::drained_through(stage.as_mut(), taken, destination, *width);
            channels = *width;
            mem::swap(&mut source, &mut destination);
        }

        let taken = source.get(..frames * channels).unwrap_or_default();

        if back_from + 1 == stage_count
            && let Some(recall) = recall.as_deref_mut()
        {
            recall.enter(taken);
        }

        let width = widths.last().copied().unwrap_or(channels);
        let drained = Self::drained_through(last.as_mut(), taken, output, width);

        if back_from >= stage_count
            && let Some(recall) = recall
        {
            recall.enter(output.get(..drained * output_channels).unwrap_or_default());
        }
        drained
    }

    fn drained_through(
        stage: &mut dyn Processor,
        taken: &[f64],
        into: &mut [f64],
        width: usize,
    ) -> usize {
        let carried = stage.process(taken, into).frames_out;
        let drained = into
            .get_mut(carried * width..)
            .map_or(0, |tail| stage.flush(tail));
        carried + drained
    }
}

fn flushed_through(stages: &[Box<dyn Processor>]) -> usize {
    stages.iter().fold(0, |draining, stage| {
        stage
            .max_output_frames(draining)
            .saturating_add(stage.max_flush_frames())
    })
}

pub struct ChainBuilder {
    input: StreamSpec,
    front: Option<Front>,
    stages: Vec<Box<dyn Processor>>,
    max_frames_in: usize,
    draining_in: usize,
    back_from: Option<usize>,
}

struct Measure {
    spec: StreamSpec,
    frames: usize,
    draining: usize,
    samples: usize,
    latency: f64,
}

impl Measure {
    fn from(input: StreamSpec, frames: usize, draining: usize) -> Self {
        let channels = input.channel_count().get() as usize;
        Self {
            spec: input,
            frames,
            draining,
            samples: frames.max(draining).saturating_mul(channels),
            latency: 0.0,
        }
    }

    fn through(&mut self, stage: &dyn Processor, next: StreamSpec) {
        self.draining = stage
            .max_output_frames(self.draining)
            .saturating_add(stage.max_flush_frames());
        self.frames = stage.max_output_frames(self.frames);

        let channels = next.channel_count().get() as usize;

        self.samples = self
            .samples
            .max(self.frames.max(self.draining).saturating_mul(channels));
        self.latency = self.latency * f64::from(next.rate.hz()) / f64::from(self.spec.rate.hz())
            + stage.latency_frames();
        self.spec = next;
    }

    const fn back_from_here(&self, from: usize) -> Back {
        Back {
            from,
            spec: self.spec,
            frames_in: self.frames,
            draining_in: self.draining,
        }
    }
}

fn assembled(
    input: StreamSpec,
    stages: Vec<Box<dyn Processor>>,
    specs: Vec<StreamSpec>,
    max_frames_in: usize,
    draining_in: usize,
    back_from: usize,
) -> Chain {
    let input_channels = input.channel_count().get() as usize;
    let mut measure = Measure::from(input, max_frames_in, draining_in);
    let mut back = None;

    for (at, (stage, next)) in stages.iter().zip(&specs).enumerate() {
        if at == back_from {
            back = Some(measure.back_from_here(at));
        }

        measure.through(stage.as_ref(), *next);
    }

    let back = back.unwrap_or_else(|| measure.back_from_here(stages.len()));

    let widths: Vec<usize> = specs
        .iter()
        .map(|spec| spec.channel_count().get() as usize)
        .collect();
    Chain {
        output_channels: widths.last().copied().unwrap_or(input_channels),
        stages,
        specs,
        widths,
        scratch: [vec![0.0; measure.samples], vec![0.0; measure.samples]],
        input,
        input_channels,
        max_process_frames: measure.frames,
        max_output_frames: measure.frames.max(measure.draining),
        max_flush_frames: measure.draining,
        latency: measure.latency,
        back,
    }
}

impl ChainBuilder {
    #[must_use]
    pub fn push(mut self, stage: Box<dyn Processor>) -> Self {
        self.stages.push(stage);
        self
    }

    #[must_use]
    pub const fn max_frames_in(mut self, frames: usize) -> Self {
        self.max_frames_in = frames;
        self
    }

    #[must_use]
    pub const fn draining_in(mut self, frames: usize) -> Self {
        self.draining_in = frames;
        self
    }

    #[must_use]
    pub fn then_the_back(mut self) -> Self {
        self.back_from = Some(self.stages.len());
        self
    }

    pub const fn input(&self) -> StreamSpec {
        self.input
    }

    pub fn build(self) -> Result<Chain> {
        let mut measure = Measure::from(self.input, self.max_frames_in, self.draining_in);
        let mut stages: Vec<Box<dyn Processor>> = Vec::new();
        let mut specs: Vec<StreamSpec> = Vec::new();

        if let Some(front) = self.front {
            for (stage, next) in front.stages.into_iter().zip(front.specs) {
                measure.through(stage.as_ref(), next);
                stages.push(stage);
                specs.push(next);
            }
        }

        let mut back_from = None;

        for (at, mut stage) in self.stages.into_iter().enumerate() {
            if self.back_from == Some(at) {
                back_from = Some(stages.len());
            }

            if stage.is_transparent() {
                continue;
            }

            let next = stage.output_spec(measure.spec);

            stage.prepare(measure.spec, measure.frames.max(measure.draining))?;
            measure.through(stage.as_ref(), next);
            stages.push(stage);
            specs.push(next);
        }

        let back_from = back_from.unwrap_or(stages.len());

        Ok(assembled(
            self.input,
            stages,
            specs,
            self.max_frames_in,
            self.draining_in,
            back_from,
        ))
    }
}

#[cfg(test)]
mod tests {
    use resonate_core::{
        BitDepth, ChannelLayout, Decibels, Gain, SampleData, SampleFormat, SampleRate, Volume,
    };

    use super::*;
    use crate::{
        Convolver, Dither, DitherKind, FilterPhase, GainConfig, GainStage, Impulse, NoiseShaping,
        Quality, Remix, Resampler, ResamplerConfig, Restoration, Restore, RestoreConfig, TruePeak,
        Tuning,
    };

    const BLOCK: usize = 512;

    fn spec(rate: SampleRate) -> StreamSpec {
        StreamSpec::new(rate, ChannelLayout::Stereo, SampleFormat::F32)
    }

    fn resampler(from: SampleRate, to: SampleRate) -> Box<dyn Processor> {
        Box::new(
            Resampler::new(ResamplerConfig {
                input_rate: from,
                output_rate: to,
                channels: ChannelLayout::Stereo,
                quality: Quality::Balanced,
                phase: FilterPhase::Linear,
                max_frames_in: BLOCK,
            })
            .expect("a valid resampler configuration"),
        )
    }

    fn attenuator() -> Box<dyn Processor> {
        Box::new(GainStage::new(GainConfig {
            volume: Volume::new(0.5).expect("in range"),
            ..GainConfig::default()
        }))
    }

    #[test]
    fn a_chain_split_at_its_resampler_goes_on_exactly_where_the_resampler_left_off() {
        const BLOCKS: usize = 8;

        let input: Vec<f64> = (0..BLOCK * BLOCKS * 2)
            .map(|sample| (sample as f64 * 0.01).sin() * 0.8)
            .collect();
        let blocks: Vec<&[f64]> = input.chunks(BLOCK * 2).collect();
        let resampled = || {
            Chain::builder(spec(SampleRate::HZ_44100))
                .max_frames_in(BLOCK)
                .push(resampler(SampleRate::HZ_44100, SampleRate::HZ_48000))
        };
        let run = |chain: &mut Chain, blocks: &[&[f64]]| {
            let mut heard = Vec::new();
            let mut output = vec![0.0; chain.max_output_frames() * 2];

            for block in blocks {
                let count = chain.process(block, &mut output);

                heard.extend_from_slice(&output[..count.frames_out * 2]);
            }
            heard
        };

        let mut whole = resampled().build().expect("a resampler builds");

        let straight = run(&mut whole, &blocks);

        let mut attenuated = resampled()
            .push(attenuator())
            .build()
            .expect("a resampler and a gain build");

        let before = run(&mut attenuated, &blocks[..BLOCKS / 2]);
        let front = attenuated
            .take_the_front()
            .expect("a resampling chain has a front to carry");
        let mut held = vec![0.0; attenuated.max_flush_frames() * 2 + 2];

        assert_eq!(
            attenuated.flush(&mut held).expect("the back flushes"),
            0,
            "a gain stage behind the resampler held frames"
        );

        let mut carried = Chain::builder_after(front)
            .max_frames_in(BLOCK)
            .build()
            .expect("the carried resampler builds alone");

        assert_eq!(carried.latency_frames(), whole.latency_frames());

        let after = run(&mut carried, &blocks[BLOCKS / 2..]);

        assert_eq!(
            after,
            straight[before.len()..],
            "the carried resampler did not pick up where it left off"
        );
    }

    #[test]
    fn a_fresh_guard_behind_a_carried_front_holds_none_of_its_delay_so_the_gain_steps_where_the_front_ends()
     {
        let fronted = || {
            Chain::builder(spec(SampleRate::HZ_44100))
                .max_frames_in(BLOCK)
                .push(resampler(SampleRate::HZ_44100, SampleRate::HZ_48000))
        };
        let backed = |builder: ChainBuilder| {
            builder
                .then_the_back()
                .push(attenuator())
                .push(Box::new(TruePeak::new()))
                .build()
                .expect("a resampler, a gain and a guard build")
        };
        let front_holds = fronted()
            .build()
            .expect("a resampler builds")
            .latency_frames()
            .round() as usize;

        let mut whole = backed(fronted());

        let mut output = vec![0.0; whole.max_output_frames() * 2];

        for _ in 0..4 {
            whole.process(&[0.25; BLOCK * 2], &mut output);
        }

        let warmed = whole.frames_it_holds();
        let whole_latency = whole.latency_frames().round() as usize;
        let front = whole.take_the_front().expect("a resampler is carried");
        let mut carried = backed(Chain::builder_after(front).max_frames_in(BLOCK));

        carried.set_gain_after_what_it_holds(Volume::MAX, AppliedGain::default());

        assert_eq!(warmed, whole_latency);
        assert!(carried.latency_frames().round() as usize > front_holds);
        assert_eq!(
            carried.frames_it_holds(),
            front_holds,
            "a guard that has taken nothing yet was counted as holding its delay"
        );
        assert_eq!(
            carried.frames_before_the_gain_settles(),
            front_holds,
            "the entering gain waits past the last frame the carried front holds"
        );
    }

    #[test]
    fn a_back_run_again_over_what_entered_it_renders_what_the_chain_did_and_joins_its_front() {
        const BLOCKS: usize = 8;

        let input: Vec<f64> = (0..BLOCK * BLOCKS * 2)
            .map(|sample| (sample as f64 * 0.01).sin() * 0.8)
            .collect();
        let blocks: Vec<&[f64]> = input.chunks(BLOCK * 2).collect();
        let fronted = || {
            Chain::builder(spec(SampleRate::HZ_44100))
                .max_frames_in(BLOCK)
                .push(resampler(SampleRate::HZ_44100, SampleRate::HZ_48000))
                .then_the_back()
        };
        let backed = |builder: ChainBuilder| {
            builder
                .push(attenuator())
                .push(Box::new(TruePeak::new()))
                .build()
                .expect("a resampler, a gain and a guard build")
        };

        let mut whole = backed(fronted());
        let mut recall = Recall::new(
            std::num::NonZeroUsize::new(2).expect("two channels"),
            BLOCK * BLOCKS * 4,
        );
        let mut output = vec![0.0; whole.max_output_frames() * 2];
        let mut straight = Vec::new();

        for block in &blocks[..BLOCKS / 2] {
            let count = whole.process_recalled(block, &mut output, &mut recall);

            straight.extend_from_slice(&output[..count.frames_out * 2]);
        }

        let edge = whole.back();

        assert_eq!(edge.from, 1);
        assert_eq!(edge.spec.rate, SampleRate::HZ_48000);

        let mut again = backed(
            Chain::builder(edge.spec)
                .max_frames_in(edge.frames_in)
                .draining_in(edge.draining_in)
                .then_the_back(),
        );
        let mut entering = vec![0.0; edge.frames_in * 2];
        let mut rendered = vec![0.0; again.max_output_frames() * 2];
        let mut heard_again = Vec::new();
        let mut next = 0;

        while next < recall.entered() {
            let frames = recall.recalled(next, &mut entering);

            next += frames as u64;

            let count = again.process(&entering[..frames * 2], &mut rendered);

            heard_again.extend_from_slice(&rendered[..count.frames_out * 2]);
        }

        assert_eq!(
            heard_again, straight,
            "the back run again over what entered it rendered something else"
        );

        let front = whole.take_what_comes_before_the_back();
        let mut joined = Chain::rejoined(front, again, BLOCK);
        let mut reference = backed(fronted());
        let mut expected = Vec::new();
        let mut output = vec![0.0; reference.max_output_frames() * 2];

        for block in &blocks {
            let count = reference.process(block, &mut output);

            expected.extend_from_slice(&output[..count.frames_out * 2]);
        }

        let mut output = vec![0.0; joined.max_output_frames() * 2];

        for block in &blocks[BLOCKS / 2..] {
            let count = joined.process_recalled(block, &mut output, &mut recall);

            heard_again.extend_from_slice(&output[..count.frames_out * 2]);
        }

        assert_eq!(joined.back().from, 1);
        assert_eq!(joined.max_output_frames(), reference.max_output_frames());
        assert_eq!(
            heard_again, expected,
            "the joined chain did not go on where the front and the back each left off"
        );
    }

    #[test]
    fn a_convolver_is_carried_across_a_reshape_and_picks_up_where_it_left_off() {
        const BLOCKS: usize = 16;

        let input: Vec<f64> = (0..BLOCK * BLOCKS * 2)
            .map(|at| ((at as f64) * 0.013).sin() * 0.5)
            .collect();
        let blocks: Vec<&[f64]> = input.chunks(BLOCK * 2).collect();
        let taps: Vec<f64> = (0..3_000)
            .map(|at| (-(at as f64) / 300.0).exp() * 0.1)
            .collect();
        let impulse = Arc::new(Impulse::new(SampleRate::HZ_48000, vec![taps]).expect("an impulse"));
        let convolved = || {
            Chain::builder(spec(SampleRate::HZ_48000))
                .max_frames_in(BLOCK)
                .push(Box::new(Convolver::new(Arc::clone(&impulse))))
        };
        let run = |chain: &mut Chain, blocks: &[&[f64]]| {
            let mut heard = Vec::new();
            let mut output = vec![0.0; chain.max_output_frames() * 2];

            for block in blocks {
                let count = chain.process(block, &mut output);

                heard.extend_from_slice(&output[..count.frames_out * 2]);
            }
            heard
        };

        let mut whole = convolved().build().expect("a convolver builds");

        let straight = run(&mut whole, &blocks);

        let mut attenuated = convolved()
            .push(attenuator())
            .build()
            .expect("a convolver and a gain build");

        assert_eq!(attenuated.max_process_frames(), BLOCK);
        assert!(attenuated.max_flush_frames() > 3_000);
        assert_eq!(attenuated.max_flush_frames_behind_the_front(), 0);

        let before = run(&mut attenuated, &blocks[..BLOCKS / 2]);
        let front = attenuated
            .take_the_front()
            .expect("a convolving chain has a front to carry");
        let mut carried = Chain::builder_after(front)
            .max_frames_in(BLOCK)
            .build()
            .expect("the carried convolver builds alone");

        let after = run(&mut carried, &blocks[BLOCKS / 2..]);

        for (heard, expected) in after.iter().zip(&straight[before.len()..]) {
            assert!(
                (heard - expected).abs() < 1e-12,
                "the carried convolver did not pick up where it left off"
            );
        }

        assert_eq!(after.len(), straight.len() - before.len());
    }

    #[test]
    fn a_bit_perfect_path_builds_to_a_chain_of_zero_stages() {
        let chain = Chain::builder(spec(SampleRate::HZ_96000))
            .max_frames_in(BLOCK)
            .push(Box::new(Remix::new(
                ChannelLayout::Stereo,
                ChannelLayout::Stereo,
            )))
            .push(resampler(SampleRate::HZ_96000, SampleRate::HZ_96000))
            .build()
            .expect("a transparent chain always builds");

        assert_eq!(chain.stage_count(), 0);
        assert!(chain.is_transparent());
        assert_eq!(chain.latency_frames(), 0.0);
    }

    #[test]
    fn a_gain_stage_the_builder_is_handed_is_kept_even_at_unity() {
        let cancelled = GainStage::new(GainConfig {
            volume: Volume::new(0.5).expect("in range"),
            replay_gain: AppliedGain {
                gain: Some(Decibels::new(20.0).expect("finite")),
                peak: Some(Gain::new(0.125).expect("in range")),
            },
            ..GainConfig::default()
        });

        assert_eq!(
            cancelled.amplitude(),
            1.0,
            "the slider and the capped boost were meant to cancel exactly"
        );

        for stage in [GainStage::new(GainConfig::default()), cancelled] {
            let chain = Chain::builder(spec(SampleRate::HZ_44100))
                .max_frames_in(BLOCK)
                .push(Box::new(stage))
                .build()
                .expect("a gain stage always builds");

            assert_eq!(
                chain.stage_count(),
                1,
                "the builder dropped a gain stage the plan asked for"
            );
        }
    }

    #[test]
    fn a_transparent_chain_passes_samples_through_untouched() {
        let mut chain = Chain::builder(spec(SampleRate::HZ_44100))
            .max_frames_in(BLOCK)
            .build()
            .expect("an empty chain always builds");

        let input: Vec<f64> = (0..BLOCK * 2).map(|n| n as f64 / 1_000.0).collect();
        let mut output = vec![0.0; input.len()];

        let count = chain.process(&input, &mut output);

        assert_eq!(count.frames_in, BLOCK);
        assert_eq!(count.frames_out, BLOCK);
        assert_eq!(output, input);
    }

    #[test]
    fn only_the_non_transparent_stages_are_kept() {
        let chain = Chain::builder(spec(SampleRate::HZ_44100))
            .max_frames_in(BLOCK)
            .push(resampler(SampleRate::HZ_44100, SampleRate::HZ_48000))
            .push(resampler(SampleRate::HZ_48000, SampleRate::HZ_48000))
            .push(Box::new(GainStage::new(GainConfig::default())))
            .push(Box::new(Dither::new(
                BitDepth::Bits16,
                DitherKind::Triangular,
                NoiseShaping::None,
                1,
            )))
            .build()
            .expect("a valid chain");

        assert_eq!(chain.stage_count(), 3);
        assert!(chain.latency_frames() > 0.0);
    }

    #[test]
    fn a_delay_ahead_of_the_resampler_is_counted_at_the_rate_the_chain_ends_on() {
        let alone = |stage: Box<dyn Processor>| {
            Chain::builder(spec(SampleRate::HZ_44100))
                .max_frames_in(BLOCK)
                .push(stage)
                .build()
                .expect("a valid chain")
                .latency_frames()
        };

        let restoring = alone(restorer());
        let resampling = alone(resampler(SampleRate::HZ_44100, SampleRate::HZ_192000));

        assert!(restoring > 0.0 && resampling > 0.0);

        let both = Chain::builder(spec(SampleRate::HZ_44100))
            .max_frames_in(BLOCK)
            .push(restorer())
            .push(resampler(SampleRate::HZ_44100, SampleRate::HZ_192000))
            .build()
            .expect("a valid chain")
            .latency_frames();

        let wanted = restoring * 192_000.0 / 44_100.0 + resampling;

        assert!(
            (both - wanted).abs() < 1e-9,
            "the chain said {both} frames where {wanted} are held"
        );
    }

    fn restorer() -> Box<dyn Processor> {
        Box::new(Restore::new(RestoreConfig {
            restoration: Restoration::Repair,
            tuning: Tuning::Mp3,
            wall: None,
            declared: None,
        }))
    }

    #[test]
    fn a_chain_restoring_holds_every_frame_taken_and_not_yet_handed_on_and_none_after_a_reset() {
        const PUSHED: [usize; 7] = [100, 512, 512, 37, 300, 511, 256];

        let mut chain = Chain::builder(spec(SampleRate::HZ_44100))
            .max_frames_in(BLOCK)
            .push(restorer())
            .build()
            .expect("a restorer builds");

        let latency = chain.latency_frames() as usize;
        let mut output = vec![0.0; chain.max_output_frames() * 2];
        let mut taken = 0;
        let mut handed_on = 0;
        let mut past_its_latency = false;

        assert_eq!(latency, 768);
        assert_eq!(chain.frames_it_holds(), 0);

        for frames in PUSHED {
            let count = chain.process(&vec![0.25; frames * 2], &mut output);

            taken += count.frames_in;
            handed_on += count.frames_out;
            past_its_latency |= chain.frames_it_holds() > latency;

            assert_eq!(chain.frames_it_holds(), taken - handed_on);
            assert!(chain.frames_it_holds() < latency + 256);
        }

        assert!(past_its_latency, "no push left part of a hop waiting");

        let mut flushed = vec![0.0; chain.max_flush_frames() * 2];
        let held = chain.frames_it_holds();

        assert_eq!(
            chain.flush(&mut flushed).expect("the restorer flushes"),
            held
        );
        assert_eq!(chain.frames_it_holds(), 0);

        chain.process(&[0.25; 200], &mut output);
        chain.reset();

        assert_eq!(
            chain.frames_it_holds(),
            0,
            "a reset restorer was counted as holding its latency"
        );

        chain.process(&[0.25; 200], &mut output);

        assert_eq!(chain.frames_it_holds(), 100);
    }

    #[test]
    fn what_a_restorer_ahead_of_the_resampler_holds_is_counted_at_the_rate_the_chain_ends_on() {
        let mut alone = Chain::builder(spec(SampleRate::HZ_44100))
            .max_frames_in(BLOCK)
            .push(restorer())
            .build()
            .expect("a restorer builds");
        let mut both = Chain::builder(spec(SampleRate::HZ_44100))
            .max_frames_in(BLOCK)
            .push(restorer())
            .push(resampler(SampleRate::HZ_44100, SampleRate::HZ_48000))
            .build()
            .expect("a restorer and a resampler build");

        let resampling = Chain::builder(spec(SampleRate::HZ_44100))
            .max_frames_in(BLOCK)
            .push(resampler(SampleRate::HZ_44100, SampleRate::HZ_48000))
            .build()
            .expect("a resampler builds")
            .latency_frames();
        let at_the_end = |held: usize| (held as f64 * 48_000.0 / 44_100.0 + resampling).round();
        let mut output = vec![0.0; both.max_output_frames() * 2];

        assert_eq!(both.frames_it_holds() as f64, resampling.round());

        for frames in [300, 512, 512, 129] {
            let block = vec![0.25; frames * 2];

            alone.process(&block, &mut output);
            both.process(&block, &mut output);

            assert_eq!(
                both.frames_it_holds() as f64,
                at_the_end(alone.frames_it_holds())
            );
        }

        both.reset();

        assert_eq!(both.frames_it_holds() as f64, resampling.round());
    }

    #[test]
    fn a_single_stage_chain_applies_that_stage() {
        let mut chain = Chain::builder(spec(SampleRate::HZ_44100))
            .max_frames_in(BLOCK)
            .push(attenuator())
            .build()
            .expect("a valid chain");

        let input = vec![1.0; BLOCK * 2];
        let mut output = vec![0.0; BLOCK * 2];

        chain.process(&input, &mut output);

        for sample in output {
            assert!((sample - 0.125).abs() < 1e-6, "got {sample}");
        }
    }

    #[test]
    fn stages_run_in_order_with_the_resampled_rate_reaching_the_gain() {
        let mut chain = Chain::builder(spec(SampleRate::HZ_44100))
            .max_frames_in(BLOCK)
            .push(resampler(SampleRate::HZ_44100, SampleRate::HZ_88200))
            .push(attenuator())
            .build()
            .expect("a valid chain");

        assert_eq!(chain.stage_count(), 2);

        let input = vec![1.0; BLOCK * 2];
        let mut output = vec![0.0; chain.max_output_frames() * 2];
        let mut produced = 0;

        for _ in 0..8 {
            produced = chain.process(&input, &mut output).frames_out;
        }

        assert!(
            produced > BLOCK,
            "upsampling produced only {produced} frames"
        );

        let settled = output.get(..produced * 2).expect("produced frames fit");

        for sample in settled {
            assert!((sample - 0.125).abs() < 1e-3, "got {sample}");
        }
    }

    #[test]
    fn flushing_a_transparent_chain_produces_nothing() {
        let mut chain = Chain::builder(spec(SampleRate::HZ_44100))
            .max_frames_in(BLOCK)
            .build()
            .expect("an empty chain always builds");

        let mut output = vec![0.0; BLOCK * 2];

        assert_eq!(chain.flush(&mut output), Ok(0));
    }

    fn staged_resampler(
        from: SampleRate,
        to: SampleRate,
        max_frames_in: usize,
    ) -> Box<dyn Processor> {
        Box::new(
            Resampler::new(ResamplerConfig {
                input_rate: from,
                output_rate: to,
                channels: ChannelLayout::Stereo,
                quality: Quality::Balanced,
                phase: FilterPhase::Linear,
                max_frames_in,
            })
            .expect("a valid resampler configuration"),
        )
    }

    #[test]
    fn flushing_drains_every_stage_and_not_just_the_first() {
        let mut chain = Chain::builder(spec(SampleRate::HZ_44100))
            .max_frames_in(BLOCK)
            .push(resampler(SampleRate::HZ_44100, SampleRate::HZ_48000))
            .push(staged_resampler(
                SampleRate::HZ_48000,
                SampleRate::HZ_96000,
                BLOCK * 2,
            ))
            .build()
            .expect("a valid chain");

        let input = vec![1.0; BLOCK * 2];
        let mut output = vec![0.0; chain.max_output_frames() * 2];

        let mut consumed = 0;
        let mut produced = 0;

        while consumed < BLOCK * 16 {
            let count = chain.process(&input, &mut output);

            consumed += count.frames_in;
            produced += count.frames_out;
        }

        produced += chain
            .flush(&mut output)
            .expect("the chain's own bound fits");

        let expected = consumed as f64 * 96_000.0 / 44_100.0;

        assert!(
            (produced as f64 - expected).abs() < 8.0,
            "{produced} frames left the chain where about {expected} were fed in"
        );
    }

    fn surround(rate: SampleRate) -> StreamSpec {
        StreamSpec::new(rate, ChannelLayout::Surround51, SampleFormat::F32)
    }

    #[test]
    fn a_stage_that_narrows_the_channels_carries_the_rest_of_the_chain_with_it() {
        let mut chain = Chain::builder(surround(SampleRate::HZ_44100))
            .max_frames_in(BLOCK)
            .push(Box::new(Remix::new(
                ChannelLayout::Surround51,
                ChannelLayout::Stereo,
            )))
            .push(resampler(SampleRate::HZ_44100, SampleRate::HZ_88200))
            .push(attenuator())
            .build()
            .expect("a valid chain");

        assert_eq!(chain.stage_count(), 3);

        let input = vec![1.0; BLOCK * 6];
        let mut output = vec![0.0; chain.max_output_frames() * 2];
        let mut produced = 0;

        for _ in 0..8 {
            produced = chain.process(&input, &mut output).frames_out;
        }

        assert!(produced > BLOCK, "upsampling produced {produced} frames");

        let settled = output
            .get(..produced * 2)
            .expect("the produced frames are two channels wide");

        for sample in settled {
            assert!((sample - 0.125).abs() < 1e-2, "got {sample}");
        }
    }

    #[test]
    fn a_narrowing_stage_still_lets_the_chain_drain() {
        let mut chain = Chain::builder(surround(SampleRate::HZ_44100))
            .max_frames_in(BLOCK)
            .push(Box::new(Remix::new(
                ChannelLayout::Surround51,
                ChannelLayout::Stereo,
            )))
            .push(resampler(SampleRate::HZ_44100, SampleRate::HZ_48000))
            .build()
            .expect("a valid chain");

        let input = vec![1.0; BLOCK * 6];
        let mut output = vec![0.0; chain.max_output_frames() * 2];

        chain.process(&input, &mut output);

        assert!(
            chain
                .flush(&mut output)
                .expect("the chain's own bound fits")
                > 0
        );
    }

    #[test]
    fn flushing_drains_the_resamplers_history() {
        let mut chain = Chain::builder(spec(SampleRate::HZ_44100))
            .max_frames_in(BLOCK)
            .push(resampler(SampleRate::HZ_44100, SampleRate::HZ_48000))
            .build()
            .expect("a valid chain");

        let input = vec![1.0; BLOCK * 2];
        let mut output = vec![0.0; chain.max_output_frames() * 2];

        chain.process(&input, &mut output);

        assert!(
            chain
                .flush(&mut output)
                .expect("the chain's own bound fits")
                > 0
        );
    }

    #[test]
    fn a_flush_into_less_room_than_the_chain_drains_is_refused_rather_than_cut_short() {
        let mut chain = Chain::builder(spec(SampleRate::HZ_44100))
            .max_frames_in(BLOCK)
            .push(resampler(SampleRate::HZ_44100, SampleRate::HZ_48000))
            .build()
            .expect("a valid chain");

        let input = vec![1.0; BLOCK * 2];
        let mut output = vec![0.0; chain.max_output_frames() * 2];

        chain.process(&input, &mut output);

        let bound = chain.max_flush_frames();

        assert!(bound > 0, "a resampler drains a tail");

        let mut short = vec![0.0; (bound - 1) * 2];

        assert_eq!(
            chain.flush(&mut short),
            Err(Error::OutputTooSmall {
                capacity: bound - 1,
                required: bound,
            })
        );
        assert!(chain.max_output_frames() >= bound);
    }

    #[test]
    fn only_what_a_stage_behind_the_gain_holds_back_was_rendered_ahead_of_the_output() {
        let build = |stages: Vec<Box<dyn Processor>>| {
            stages
                .into_iter()
                .fold(
                    Chain::builder(spec(SampleRate::HZ_48000)).max_frames_in(BLOCK),
                    ChainBuilder::push,
                )
                .build()
                .expect("a gain and a guard always build")
        };
        let mut guarded = build(vec![attenuator(), Box::new(TruePeak::new())]);
        let mut unattenuated = build(vec![Box::new(TruePeak::new())]);
        let delay = guarded.latency_frames() as usize;
        let few = (delay / 2).max(1);
        let mut output = vec![0.0; 2 * BLOCK];

        assert_eq!(guarded.frames_held_after_the_gain(), 0);

        guarded.process(&vec![0.25; 2 * few], &mut output);
        unattenuated.process(&vec![0.25; 2 * few], &mut output);

        assert_eq!(guarded.frames_held_after_the_gain(), few);
        assert_eq!(unattenuated.frames_held_after_the_gain(), 0);

        guarded.process(&vec![0.25; 2 * BLOCK], &mut output);

        assert_eq!(guarded.frames_held_after_the_gain(), delay);
    }

    const NON_FINITE_BLOCKS: usize = 32;
    const HEARD_IN_WINDOWS_OF: usize = 256;
    const AUDIBLE_AT_LEAST: f64 = 1e-3;

    fn widened_with_one_non_finite_sample(frames: usize, which: f32) -> Vec<f64> {
        let mut samples: Vec<f32> = (0..frames * 2)
            .map(|at| ((at / 2) as f32 * 0.013).sin() * 0.5)
            .collect();

        samples[frames] = which;

        let decoded = SampleData::F32(samples);

        let mut wide = vec![0.0; frames * 2];

        decoded.widen_into(0, &mut wide);
        wide
    }

    fn heard_through(chain: &mut Chain, input: &[f64]) -> Vec<f64> {
        let mut heard = Vec::new();
        let mut output = vec![0.0; chain.max_output_frames() * 2];

        for block in input.chunks(BLOCK * 2) {
            let count = chain.process(block, &mut output);

            heard.extend_from_slice(&output[..count.frames_out * 2]);
        }
        heard
    }

    fn assert_every_frame_is_heard_in_both_channels(heard: &[f64]) {
        assert!(
            heard.iter().all(|sample| sample.is_finite()),
            "a non-finite sample reached the output"
        );

        let first_heard = heard
            .iter()
            .position(|sample| sample.abs() > AUDIBLE_AT_LEAST)
            .expect("the chain was heard at all");
        let (windows, _) = heard[first_heard / 2 * 2..].as_chunks::<{ HEARD_IN_WINDOWS_OF * 2 }>();
        let settled = &windows[1..windows.len() - 1];

        for (at, window) in settled.iter().enumerate() {
            for channel in 0..2 {
                let loudest = window
                    .iter()
                    .skip(channel)
                    .step_by(2)
                    .fold(0.0_f64, |most, sample| most.max(sample.abs()));

                assert!(
                    loudest > AUDIBLE_AT_LEAST,
                    "window {at} of channel {channel} fell silent around the non-finite sample"
                );
            }
        }
    }

    #[test]
    fn one_non_finite_float_sample_leaves_every_resampled_frame_heard_in_both_channels() {
        for which in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
            let input = widened_with_one_non_finite_sample(BLOCK * NON_FINITE_BLOCKS, which);
            let mut chain = Chain::builder(spec(SampleRate::HZ_44100))
                .max_frames_in(BLOCK)
                .push(Box::new(
                    Resampler::new(ResamplerConfig {
                        input_rate: SampleRate::HZ_44100,
                        output_rate: SampleRate::HZ_48000,
                        channels: ChannelLayout::Stereo,
                        quality: Quality::High,
                        phase: FilterPhase::Linear,
                        max_frames_in: BLOCK,
                    })
                    .expect("a valid resampler configuration"),
                ))
                .build()
                .expect("a resampler builds");

            let heard = heard_through(&mut chain, &input);

            assert_every_frame_is_heard_in_both_channels(&heard);
        }
    }

    #[test]
    fn one_non_finite_float_sample_leaves_every_convolved_frame_heard_in_both_channels() {
        let taps: Vec<f64> = (0..3_000)
            .map(|at| (-(at as f64) / 300.0).exp() * 0.1)
            .collect();
        let impulse = Arc::new(Impulse::new(SampleRate::HZ_48000, vec![taps]).expect("an impulse"));

        for which in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
            let input = widened_with_one_non_finite_sample(BLOCK * NON_FINITE_BLOCKS, which);
            let mut chain = Chain::builder(spec(SampleRate::HZ_48000))
                .max_frames_in(BLOCK)
                .push(Box::new(Convolver::new(Arc::clone(&impulse))))
                .build()
                .expect("a convolver builds");

            let heard = heard_through(&mut chain, &input);

            assert_every_frame_is_heard_in_both_channels(&heard);
        }
    }
}
