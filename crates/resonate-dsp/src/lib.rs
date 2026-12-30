mod balance;
mod chain;
mod convolve;
mod crossfeed;
mod dither;
mod eq;
mod error;
mod fused;
mod gain;
mod kept;
mod overs;
mod peak;
mod phase;
mod recall;
mod remix;
mod resample;
mod restore;
mod sing_along;
mod spectral;
mod stretch;
mod sweep;

pub use crate::{
    balance::{BalanceConfig, Balancer},
    chain::{Back, Chain, ChainBuilder, Front},
    convolve::{CROSSED_RESPONSES, Convolver, Impulse, Speaker, partition_frames_at, response_of},
    crossfeed::{Crossfeed, Crossfeeder},
    dither::{Dither, DitherKind, NoiseShaping},
    eq::{Easing, Equaliser},
    error::{Error, RatioLimits, Result},
    gain::{GainConfig, GainStage, ReplayGainMode},
    overs::Overs,
    peak::{TruePeak, TruePeakMeter},
    phase::FilterPhase,
    recall::Recall,
    remix::Remix,
    resample::{Quality, Resampler, ResamplerConfig, SincParams},
    restore::{Restoration, Restore, RestoreConfig, Tuning},
    sing_along::{CROSSOVER_HZ, SingAlong},
    stretch::Stretch,
    sweep::{
        FRAMES_HEARD_AT_MOST, HEARD_AFTER_THE_SWEEP, Heard, LONGEST_SWEEP, Level, MEASURED_FOR,
        MEASURED_FROM_HZ, MEASURED_TO_HZ, PEAK_OVER_NOISE_AT_LEAST_DB, POINTS_PER_OCTAVE,
        SHORTEST_SWEEP, Sweep,
    },
};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ProcessCount {
    pub frames_in: usize,
    pub frames_out: usize,
}

pub trait Processor: Send {
    fn prepare(&mut self, spec: resonate_core::StreamSpec, max_frames_in: usize) -> Result<usize>;

    fn max_output_frames(&self, frames_in: usize) -> usize {
        frames_in
    }

    fn max_flush_frames(&self) -> usize {
        0
    }

    fn reset(&mut self);

    fn output_spec(&self, input: resonate_core::StreamSpec) -> resonate_core::StreamSpec {
        input
    }

    fn latency_frames(&self) -> f64;

    fn frames_held(&self) -> usize {
        0
    }

    fn frames_short_of_its_latency(&self) -> usize {
        0
    }

    fn frames_past_its_latency(&self) -> usize {
        0
    }

    fn is_transparent(&self) -> bool;

    fn is_carried_across_a_reshape(&self) -> bool {
        false
    }

    fn forget_the_source_heard(&mut self) {}

    fn set_gain(
        &mut self,
        _volume: resonate_core::Volume,
        _replay_gain: resonate_core::AppliedGain,
    ) {
    }

    fn set_gain_after(
        &mut self,
        volume: resonate_core::Volume,
        replay_gain: resonate_core::AppliedGain,
        _frames: usize,
    ) {
        self.set_gain(volume, replay_gain);
    }

    fn frames_before_the_gain_settles(&self) -> usize {
        0
    }

    fn set_equalisation(&mut self, _profile: &std::sync::Arc<resonate_core::eq::Profile>) {}

    fn set_balance(&mut self, _config: BalanceConfig) {}

    fn gain_amplitude(&self) -> Option<f32> {
        None
    }

    fn is_ramping(&self) -> bool {
        false
    }

    fn overs(&self) -> u64 {
        0
    }

    fn ease_equalisation(&mut self, _easing: Easing) {}

    fn process(&mut self, input: &[f64], output: &mut [f64]) -> ProcessCount;

    fn flush(&mut self, output: &mut [f64]) -> usize;
}
