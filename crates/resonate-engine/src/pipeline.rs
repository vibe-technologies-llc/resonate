use std::{collections::BTreeMap, sync::Arc, time::Duration};

use resonate_audio::{NodeName, SinkInfo};
use resonate_codec::{Codec, Delivery, DsdRate, MediaInfo, Packing, ReplayGain};
use resonate_core::{
    AppliedGain, Balance, BitDepth, ChannelFold, ChannelLayout, ChannelSwap, Decibels, Frames,
    Gain, PlaybackSpeed, Polarity, SampleFormat, SampleRate, Silence, Speed, SpeedPitch,
    StreamSpec, Trim, Volume,
    eq::{Frequency, Profile},
};
use resonate_dsp::{
    Back, BalanceConfig, Balancer, Chain, ChainBuilder, Convolver, Crossfeed, Crossfeeder, Dither,
    DitherKind, Equaliser, FilterPhase, Front, GainConfig, GainStage, Impulse, NoiseShaping, Overs,
    Quality, Remix, ReplayGainMode, Resampler, ResamplerConfig, Restoration, Restore,
    RestoreConfig, Result, SingAlong, Stretch, TruePeak, Tuning,
};

use crate::{KinSource, PreviousRestarts, SkipUnderRepeat, SmartShuffle, seed};

#[derive(Clone, Debug, Default, Hash, PartialEq, Eq)]
pub struct Equalisation {
    pub enabled: bool,
    pub bound: BTreeMap<NodeName, Arc<Profile>>,
    pub fallback: Option<Arc<Profile>>,
}

impl Equalisation {
    pub fn for_sink(&self, sink: &SinkInfo) -> Option<&Arc<Profile>> {
        if !self.enabled {
            return None;
        }
        sink.names()
            .find_map(|name| self.bound.get(name))
            .or(self.fallback.as_ref())
    }

    pub fn for_name(&self, name: &NodeName) -> Option<&Arc<Profile>> {
        if !self.enabled {
            return None;
        }
        self.bound.get(name).or(self.fallback.as_ref())
    }

    pub fn auditioning(sink: NodeName, profile: Arc<Profile>) -> Self {
        Self {
            enabled: true,
            bound: BTreeMap::from([(sink, Arc::clone(&profile))]),
            fallback: Some(profile),
        }
    }

    pub fn binds_anything(&self) -> bool {
        !self.bound.is_empty() || self.fallback.is_some()
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct EngineConfig {
    pub app_name: String,
    pub sink: Option<NodeName>,
    pub buffer: Duration,
    pub unwatched_buffer: Duration,
    pub quality: Quality,
    pub filter_phase: FilterPhase,
    pub true_peak: bool,
    pub restoration: Restoration,
    pub dither: DitherKind,
    pub noise_shaping: NoiseShaping,
    pub replay_gain: ReplayGainMode,
    pub levelling: Levelling,
    pub prefer_bit_perfect: bool,
    pub dop: bool,
    pub dsd_like_pcm: bool,
    pub device_volume: bool,
    pub force_graph_rate: bool,
    pub bluetooth: BluetoothWake,
    pub volume: Volume,
    pub equaliser: Arc<Equalisation>,
    pub convolution: Option<Arc<Impulse>>,
    pub crossfeed: Crossfeed,
    pub channel_fold: ChannelFold,
    pub balance: Balance,
    pub channel_swap: ChannelSwap,
    pub polarity: Polarity,
    pub skip_under_repeat: SkipUnderRepeat,
    pub previous_restarts: PreviousRestarts,
    pub smart_shuffle: SmartShuffle,
    pub kinship: KinSource,
    pub speed: PlaybackSpeed,
    pub speed_held: bool,
    pub sing_along: bool,
}

impl EngineConfig {
    pub const fn speed_in_force(&self) -> PlaybackSpeed {
        if self.speed_held {
            PlaybackSpeed::NORMAL
        } else {
            self.speed
        }
    }
}

#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq)]
pub struct BluetoothWake {
    pub on: bool,
    pub lead: Duration,
    pub awake_for: Duration,
}

impl BluetoothWake {
    pub const LEAD: Duration = Duration::from_millis(750);
    pub const AWAKE_FOR: Duration = Duration::from_secs(5 * 60);
}

impl Default for BluetoothWake {
    fn default() -> Self {
        Self {
            on: false,
            lead: Self::LEAD,
            awake_for: Self::AWAKE_FOR,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, Hash, PartialEq, Eq)]
pub enum Attenuator {
    #[default]
    Stream,
    Device,
}

impl Attenuator {
    pub fn of(config: &EngineConfig, sink: &SinkInfo) -> Self {
        if sink.always_turns_its_own_volume()
            || (config.device_volume && sink.turns_its_own_volume())
        {
            Self::Device
        } else {
            Self::Stream
        }
    }

    pub const fn leaves(self, volume: Volume) -> Volume {
        match self {
            Self::Stream => volume,
            Self::Device => Volume::MAX,
        }
    }

    pub fn hears_the_mute_of(self, sink: &SinkInfo) -> bool {
        self == Self::Device && sink.port.as_ref().is_some_and(|port| port.muted)
    }
}

#[derive(Clone, Copy, Debug, Default, Hash, PartialEq, Eq)]
pub struct Levelling {
    pub pre_amp: Trim,
    pub untagged: Trim,
}

impl Default for EngineConfig {
    fn default() -> Self {
        Self {
            app_name: "Resonate".to_owned(),
            sink: None,
            buffer: Duration::from_millis(500),
            unwatched_buffer: Duration::ZERO,
            quality: Quality::High,
            filter_phase: FilterPhase::Linear,
            true_peak: true,
            restoration: Restoration::Off,
            dither: DitherKind::Triangular,
            noise_shaping: NoiseShaping::Threshold,
            replay_gain: ReplayGainMode::Off,
            levelling: Levelling::default(),
            prefer_bit_perfect: true,
            dop: false,
            dsd_like_pcm: false,
            device_volume: false,
            force_graph_rate: true,
            bluetooth: BluetoothWake::default(),
            volume: Volume::MAX,
            equaliser: Arc::new(Equalisation::default()),
            convolution: None,
            crossfeed: Crossfeed::Off,
            channel_fold: ChannelFold::Source,
            balance: Balance::CENTER,
            channel_swap: ChannelSwap::Normal,
            polarity: Polarity::Normal,
            skip_under_repeat: SkipUnderRepeat::default(),
            previous_restarts: PreviousRestarts::default(),
            smart_shuffle: SmartShuffle::default(),
            kinship: KinSource::default(),
            speed: PlaybackSpeed::NORMAL,
            speed_held: false,
            sing_along: false,
        }
    }
}

#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq)]
pub enum OutputMode {
    BitPerfect,
    Repacked,
    Dithered,
    Converted,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Decoded {
    pub spec: StreamSpec,
    pub packing: Packing,
    pub tuning: Option<Tuning>,
    pub lowpass: Option<Frequency>,
    pub declared_lowpass: Option<Frequency>,
    pub live: bool,
}

impl Decoded {
    pub const fn samples(spec: StreamSpec) -> Self {
        Self {
            spec,
            packing: Packing::Samples,
            tuning: None,
            lowpass: None,
            declared_lowpass: None,
            live: false,
        }
    }

    pub fn of(info: &MediaInfo, lowpass: Option<Frequency>) -> Self {
        Self {
            spec: info.spec,
            packing: info.packing,
            tuning: tuning_of(Codec::from_id(info.codec)),
            lowpass,
            declared_lowpass: info.declared_lowpass,
            live: info.is_live,
        }
    }
}

pub const fn tuning_of(codec: Codec) -> Option<Tuning> {
    match codec {
        Codec::Mp3 => Some(Tuning::Mp3),
        Codec::Aac => Some(Tuning::Aac),
        Codec::Vorbis => Some(Tuning::Vorbis),
        Codec::Flac
        | Codec::Alac
        | Codec::Dsd
        | Codec::Pcm
        | Codec::Opus
        | Codec::WavPack
        | Codec::WavPackHybrid
        | Codec::MonkeysAudio
        | Codec::Adpcm
        | Codec::Unknown => None,
    }
}

#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq)]
pub struct Paced {
    pub speed: Speed,
    pub pitch: SpeedPitch,
    pub from: SampleRate,
    pub fed: SampleRate,
}

impl Paced {
    fn of(speed: PlaybackSpeed, source: SampleRate) -> Option<Self> {
        if speed.is_normal() {
            return None;
        }
        speed.speed.applied_to(source).map(|fed| Self {
            speed: speed.speed,
            pitch: speed.pitch,
            from: source,
            fed,
        })
    }

    const fn resampled_from(self) -> SampleRate {
        match self.pitch {
            SpeedPitch::Kept => self.from,
            SpeedPitch::Tape => self.fed,
        }
    }
}

#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq)]
pub struct Remixing {
    pub from: ChannelLayout,
    pub folded: Option<ChannelLayout>,
    pub to: ChannelLayout,
}

impl Remixing {
    pub const fn direct(from: ChannelLayout, to: ChannelLayout) -> Self {
        Self {
            from,
            folded: None,
            to,
        }
    }

    fn planned(source: ChannelLayout, stream: ChannelLayout, fold: ChannelFold) -> Option<Self> {
        match fold.folds(source) {
            Some(folded) if folded != stream => Some(Self {
                from: source,
                folded: Some(folded),
                to: stream,
            }),
            Some(_) => Some(Self::direct(source, stream)),
            None => (stream.count() != source.count()).then_some(Self::direct(source, stream)),
        }
    }

    pub fn stage(self) -> Remix {
        match self.folded {
            Some(folded) => Remix::through(self.from, folded, self.to),
            None => Remix::new(self.from, self.to),
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct OutputPlan {
    pub stream: StreamSpec,
    pub speed: Option<Paced>,
    pub mode: OutputMode,
    pub packing: Packing,
    pub remix: Option<Remixing>,
    pub restoration: Option<RestoreConfig>,
    pub sing_along: bool,
    pub resample: Option<(SampleRate, SampleRate)>,
    pub equalisation: Option<Arc<Profile>>,
    pub convolution: Option<Arc<Impulse>>,
    pub crossfeed: Option<Crossfeed>,
    pub dither_to: Option<BitDepth>,
    pub shaping: NoiseShaping,
    pub gain: Option<GainConfig>,
    pub balance: Option<BalanceConfig>,
    pub rounds: bool,
    pub decoded_as: SampleFormat,
    pub true_peak: bool,
}

impl OutputPlan {
    pub fn is_transparent(&self) -> bool {
        self.speed.is_none()
            && self.remix.is_none()
            && self.restoration.is_none()
            && !self.sing_along
            && self.resample.is_none()
            && self.equalisation.is_none()
            && self.convolution.is_none()
            && self.crossfeed.is_none()
            && self.gain.is_none()
            && self.balance.is_none()
            && self.dither_to.is_none()
            && !self.rounds
            && !self.true_peak
    }

    pub fn amplitude(&self) -> f32 {
        self.gain
            .as_ref()
            .map_or(Gain::UNITY.get(), GainConfig::amplitude)
    }

    pub fn delivery(&self) -> Delivery {
        match self.packing {
            Packing::DopMarked(rate) => Delivery {
                format: SampleFormat::S24,
                packing: Packing::DopMarked(rate),
            },
            Packing::Samples if self.is_transparent() => Delivery::samples(self.stream.format),
            Packing::Samples => Delivery::samples(self.decoded_as),
        }
    }

    pub fn silence(&self) -> Silence {
        self.packing.silence(self.stream.format)
    }

    pub fn becomes_on_the_same_stream(&self, wanted: &Self) -> bool {
        self.speed == wanted.speed
            && self.resample == wanted.resample
            && self.stream == wanted.stream
            && self.packing == wanted.packing
            && self.remix == wanted.remix
            && convolves_alike(self.convolution.as_ref(), wanted.convolution.as_ref())
            && (!self.has_a_front()
                || (self.restoration == wanted.restoration && self.sing_along == wanted.sing_along))
    }

    pub fn carries_the_front_into(&self, wanted: &Self) -> bool {
        self.has_a_front() && self.becomes_on_the_same_stream(wanted)
    }

    const fn has_a_front(&self) -> bool {
        self.resample.is_some() || self.convolution.is_some()
    }

    pub fn same_shape_as(&self, other: &Self) -> bool {
        self.speed == other.speed
            && self.stream == other.stream
            && self.mode == other.mode
            && self.packing == other.packing
            && self.remix == other.remix
            && self.restoration == other.restoration
            && self.sing_along == other.sing_along
            && self.resample == other.resample
            && self.equalisation.is_some() == other.equalisation.is_some()
            && convolves_alike(self.convolution.as_ref(), other.convolution.as_ref())
            && self.crossfeed == other.crossfeed
            && self.dither_to == other.dither_to
            && self.shaping == other.shaping
            && self.gain.is_some() == other.gain.is_some()
            && self.balance.is_some() == other.balance.is_some()
            && self.rounds == other.rounds
            && self.decoded_as == other.decoded_as
            && self.true_peak == other.true_peak
    }

    pub fn renders_alike(&self, other: &Self) -> bool {
        self.speed == other.speed
            && self.stream == other.stream
            && self.mode == other.mode
            && self.packing == other.packing
            && self.remix == other.remix
            && self.restoration == other.restoration
            && self.sing_along == other.sing_along
            && self.resample == other.resample
            && self.equalisation == other.equalisation
            && convolves_alike(self.convolution.as_ref(), other.convolution.as_ref())
            && self.crossfeed == other.crossfeed
            && self.dither_to == other.dither_to
            && (self.dither_to.is_none() || self.shaping == other.shaping)
            && self.gain == other.gain
            && self.balance == other.balance
            && self.rounds == other.rounds
            && self.decoded_as == other.decoded_as
            && self.true_peak == other.true_peak
    }

    pub const fn resamples(&self) -> bool {
        self.resample.is_some()
    }

    pub const fn dithers(&self) -> bool {
        self.dither_to.is_some()
    }

    pub fn frames_a_block_becomes(&self, block: usize) -> usize {
        let (source_rate, paced) = match self.speed {
            Some(paced) if paced.pitch == SpeedPitch::Kept => (
                paced.from,
                Stretch::frames_out_at_most(paced.fed, paced.from, block),
            ),
            Some(paced) => (paced.fed, block),
            None => (
                self.resample.map_or(self.stream.rate, |(from, _)| from),
                block,
            ),
        };

        let restored = match self.restoration {
            Some(_) => Restore::frames_out_at_most(source_rate, paced),
            None => paced,
        };
        let sung = if self.sing_along {
            SingAlong::frames_out_at_most(source_rate, restored)
        } else {
            restored
        };
        match self.resample {
            Some((from, to)) => Resampler::frames_out_at_most(from, to, sung),
            None => sung,
        }
    }

    pub fn fed_rate(&self, source: SampleRate) -> SampleRate {
        self.speed.map_or(source, |paced| paced.fed)
    }

    pub fn media_frames_of(&self, frames: u64, clock: SampleRate) -> Frames {
        let on_the_clock = Frames(frames).rescaled(self.stream.rate, clock);

        match self.speed {
            Some(paced) => on_the_clock.rescaled(paced.from, paced.fed),
            None => on_the_clock,
        }
    }

    pub fn speed_heard(&self) -> Speed {
        self.speed.map_or(Speed::NORMAL, |paced| paced.speed)
    }

    pub fn build_chain(
        &self,
        source: StreamSpec,
        config: &EngineConfig,
        block: usize,
    ) -> Result<Chain> {
        let carrier = StreamSpec::new(
            self.fed_rate(source.rate),
            source.channels,
            SampleFormat::F32,
        );
        let builder = self.fronted(Chain::builder(carrier).max_frames_in(block), config, block)?;
        self.backed(builder.then_the_back(), config).build()
    }

    pub fn build_chain_after(
        &self,
        front: Front,
        config: &EngineConfig,
        block: usize,
    ) -> Result<Chain> {
        self.backed(
            Chain::builder_after(front)
                .max_frames_in(block)
                .then_the_back(),
            config,
        )
        .build()
    }

    pub fn build_the_back(&self, edge: Back, config: &EngineConfig) -> Result<Chain> {
        self.backed(
            Chain::builder(edge.spec)
                .max_frames_in(edge.frames_in)
                .draining_in(edge.draining_in)
                .then_the_back(),
            config,
        )
        .build()
    }

    pub fn fronts_alike(&self, other: &Self) -> bool {
        self.speed == other.speed
            && self.stream == other.stream
            && self.packing == other.packing
            && self.remix == other.remix
            && self.restoration == other.restoration
            && self.sing_along == other.sing_along
            && self.resample == other.resample
            && convolves_alike(self.convolution.as_ref(), other.convolution.as_ref())
    }

    fn fronted(
        &self,
        mut builder: ChainBuilder,
        config: &EngineConfig,
        block: usize,
    ) -> Result<ChainBuilder> {
        if let Some(remixing) = self.remix {
            builder = builder.push(Box::new(remixing.stage()));
        }

        if let Some(paced) = self.speed.filter(|paced| paced.pitch == SpeedPitch::Kept) {
            builder = builder.push(Box::new(Stretch::new(paced.from)));
        }

        if let Some(restoring) = self.restoration {
            builder = builder.push(Box::new(Restore::new(restoring)));
        }

        if self.sing_along {
            builder = builder.push(Box::new(SingAlong::new()));
        }

        if let Some((from, to)) = self.resample {
            builder = builder.push(Box::new(Resampler::new(ResamplerConfig {
                input_rate: from,
                output_rate: to,
                channels: self.stream.channels,
                quality: config.quality,
                phase: config.filter_phase,
                max_frames_in: block,
            })?));
        }

        if let Some(impulse) = self.convolution.as_ref() {
            builder = builder.push(Box::new(Convolver::new(Arc::clone(impulse))));
        }
        Ok(builder)
    }

    fn backed(&self, mut builder: ChainBuilder, config: &EngineConfig) -> ChainBuilder {
        if let Some(crossfeed) = self.crossfeed {
            builder = builder.push(Box::new(Crossfeeder::new(crossfeed)));
        }

        if let Some(profile) = self.equalisation.as_ref() {
            builder = builder.push(Box::new(Equaliser::new(
                Arc::clone(profile),
                self.stream.rate,
            )));
        }

        if let Some(gain) = self.gain {
            builder = builder.push(Box::new(GainStage::new(gain)));
        }

        if let Some(balance) = self.balance {
            builder = builder.push(Box::new(Balancer::new(balance)));
        }

        if self.true_peak {
            builder = builder.push(Box::new(TruePeak::new()));
        } else if !self.is_transparent() {
            builder = builder.push(Box::new(Overs::new()));
        }

        if let Some(depth) = self.dither_to {
            builder = builder.push(Box::new(Dither::new(
                depth,
                config.dither,
                self.shaping,
                seed::from_clock(),
            )));
        }
        builder
    }
}

fn convolves_alike(one: Option<&Arc<Impulse>>, other: Option<&Arc<Impulse>>) -> bool {
    match (one, other) {
        (Some(one), Some(other)) => Arc::ptr_eq(one, other),
        (None, None) => true,
        _ => false,
    }
}

pub fn plan_output(
    source: Decoded,
    sink: &SinkInfo,
    config: &EngineConfig,
    replay_gain: AppliedGain,
) -> OutputPlan {
    if let Packing::DopMarked(rate) = source.packing
        && dop_survives(source.spec, sink, config, replay_gain)
    {
        return untouched(source.spec, rate);
    }

    let decoded = source;
    let asked = StreamSpec {
        channels: config.channel_fold.asked_of(source.spec.channels),
        ..source.spec
    };
    let target = if config.prefer_bit_perfect {
        sink.best_spec_for(asked)
    } else {
        sink.current_rate
            .and_then(|rate| sink.best_spec_on(asked, rate))
            .or_else(|| sink.best_spec_for(asked))
    }
    .unwrap_or(asked);

    let attenuator = Attenuator::of(config, sink);
    plan_for(decoded, sink, target, config, replay_gain, attenuator)
}

pub fn packs_again(
    source: Decoded,
    open: &OutputPlan,
    sink: &SinkInfo,
    config: &EngineConfig,
    replay_gain: AppliedGain,
) -> bool {
    matches!(source.packing, Packing::DopMarked(_))
        && open.packing == Packing::Samples
        && open.stream == source.spec
        && dop_survives(source.spec, sink, config, replay_gain)
}

pub(crate) fn dop_survives(
    source: StreamSpec,
    sink: &SinkInfo,
    config: &EngineConfig,
    replay_gain: AppliedGain,
) -> bool {
    config.dop
        && config.channel_fold.folds(source.channels).is_none()
        && sink.supports(source)
        && gain_config(config, Attenuator::of(config, sink), replay_gain).is_none()
        && eq_config(config, sink, source.rate).is_none()
        && config.crossfeed == Crossfeed::Off
        && balance_config(config, source).is_none()
}

fn untouched(stream: StreamSpec, rate: DsdRate) -> OutputPlan {
    OutputPlan {
        stream,
        speed: None,
        mode: OutputMode::BitPerfect,
        packing: Packing::DopMarked(rate),
        remix: None,
        restoration: None,
        sing_along: false,
        resample: None,
        equalisation: None,
        convolution: None,
        crossfeed: None,
        dither_to: None,
        shaping: NoiseShaping::None,
        gain: None,
        balance: None,
        rounds: false,
        decoded_as: stream.format,
        true_peak: false,
    }
}

pub fn plan_for(
    source: Decoded,
    sink: &SinkInfo,
    target: StreamSpec,
    config: &EngineConfig,
    replay_gain: AppliedGain,
    attenuator: Attenuator,
) -> OutputPlan {
    let decimates = matches!(source.packing, Packing::DopMarked(_));
    let replay_gain = replay_gain_as_planned(source.packing, config, replay_gain);
    let restoration = source
        .tuning
        .filter(|_| config.restoration != Restoration::Off)
        .map(|tuning| RestoreConfig {
            restoration: config.restoration,
            tuning,
            wall: source.lowpass,
            declared: source.declared_lowpass,
        });
    let pace = if source.live {
        PlaybackSpeed::NORMAL
    } else {
        config.speed_in_force()
    };
    let source = source.spec;
    let stream = target;

    let speed = Paced::of(pace, source.rate);

    let resampled_from = speed.map_or(source.rate, Paced::resampled_from);

    let resample = (stream.rate != resampled_from).then_some((resampled_from, stream.rate));
    let remix = Remixing::planned(source.channels, stream.channels, config.channel_fold);
    let equalisation = eq_config(config, sink, stream.rate);
    let convolution = config.convolution.clone();
    let crossfeed = crossfeed_config(config, stream);
    let balance = balance_config(config, stream);
    let sing_along = config.sing_along && sing_along_refused(source, stream).is_none();

    let converts = speed.is_some()
        || sing_along
        || resample.is_some()
        || remix.is_some()
        || equalisation.is_some()
        || convolution.is_some()
        || crossfeed.is_some()
        || balance.is_some()
        || restoration.is_some();
    let gain = gain_config(config, attenuator, replay_gain)
        .or_else(|| converts.then(|| gain_of(config, attenuator, replay_gain)));

    let stages = converts || gain.is_some();
    let narrows = stream != source && !stream.losslessly_holds(source);

    let dithers =
        (stages || narrows) && config.dither != DitherKind::None && stream.format.is_integer();

    let rounds = narrows && !dithers;
    let true_peak = config.true_peak && (stages || (narrows && !source.format.is_integer()));
    let decoded_as = if decimates || !source.format.is_integer() {
        SampleFormat::F32
    } else {
        source.format
    };

    let mode = if stages || decimates {
        OutputMode::Converted
    } else if stream == source {
        OutputMode::BitPerfect
    } else if !narrows {
        OutputMode::Repacked
    } else if dithers {
        OutputMode::Dithered
    } else {
        OutputMode::Converted
    };

    OutputPlan {
        stream,
        speed,
        mode,
        packing: Packing::Samples,
        remix,
        restoration,
        sing_along,
        resample,
        equalisation,
        convolution,
        crossfeed,
        dither_to: dithers.then(|| stream.format.bit_depth()),
        shaping: config.noise_shaping.at(stream.rate),
        gain,
        balance,
        rounds,
        decoded_as,
        true_peak,
    }
}

pub const DSD_MODULATION_DB: f32 = 6.02;

pub fn replay_gain_as_planned(
    packing: Packing,
    config: &EngineConfig,
    replay_gain: AppliedGain,
) -> AppliedGain {
    let decimates = matches!(packing, Packing::DopMarked(_));
    if decimates && config.dsd_like_pcm {
        raised_like_pcm(replay_gain)
    } else {
        replay_gain
    }
}

fn raised_like_pcm(gain: AppliedGain) -> AppliedGain {
    let raised = gain.gain.map_or(0.0, Decibels::get) + DSD_MODULATION_DB;
    AppliedGain {
        gain: Decibels::new(raised).ok().or(gain.gain),
        ..gain
    }
}

pub fn resolve_replay_gain(
    mode: ReplayGainMode,
    levelling: Levelling,
    tags: &ReplayGain,
) -> AppliedGain {
    let (gain, peak) = match mode {
        ReplayGainMode::Off => (None, None),
        ReplayGainMode::Track | ReplayGainMode::Auto => (
            tags.track_gain.or(tags.album_gain),
            tags.track_peak.or(tags.album_peak),
        ),
        ReplayGainMode::Album => (
            tags.album_gain.or(tags.track_gain),
            tags.album_peak.or(tags.track_peak),
        ),
    };

    let peak = peak.and_then(|peak| Gain::new(peak).ok());
    match (mode, gain) {
        (ReplayGainMode::Off, _) => AppliedGain::default(),
        (_, Some(gain)) => AppliedGain {
            gain: Some(levelling.pre_amp.raised(gain)),
            peak,
        },
        (_, None) => AppliedGain {
            gain: (!levelling.untagged.is_none()).then(|| levelling.untagged.decibels()),
            peak,
        },
    }
}

fn eq_config(config: &EngineConfig, sink: &SinkInfo, rate: SampleRate) -> Option<Arc<Profile>> {
    config
        .equaliser
        .for_sink(sink)
        .map(|profile| profile.at_rate(rate))
        .filter(|profile| !profile.is_transparent())
}

#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq)]
pub enum SingAlongRefused {
    MonoSource,
    SurroundSource,
    OutputNotStereo,
    ReachesTheDeviceUntouched,
}

const A_PAIR: u8 = 2;

fn sing_along_refused(source: StreamSpec, stream: StreamSpec) -> Option<SingAlongRefused> {
    match source.channel_count().get() {
        ..A_PAIR => Some(SingAlongRefused::MonoSource),
        A_PAIR if stream.channel_count().get() == A_PAIR => None,
        A_PAIR => Some(SingAlongRefused::OutputNotStereo),
        _ => Some(SingAlongRefused::SurroundSource),
    }
}

pub fn sing_along_refused_for(source: StreamSpec, plan: &OutputPlan) -> Option<SingAlongRefused> {
    match plan.packing {
        Packing::DopMarked(_) => Some(SingAlongRefused::ReachesTheDeviceUntouched),
        Packing::Samples => sing_along_refused(source, plan.stream),
    }
}

fn crossfeed_config(config: &EngineConfig, stream: StreamSpec) -> Option<Crossfeed> {
    (config.crossfeed != Crossfeed::Off && stream.channels == ChannelLayout::Stereo)
        .then_some(config.crossfeed)
}

fn balance_config(config: &EngineConfig, stream: StreamSpec) -> Option<BalanceConfig> {
    BalanceConfig {
        balance: config.balance,
        swap: config.channel_swap,
        polarity: config.polarity,
    }
    .resolved_for(stream.channels)
}

fn gain_config(
    config: &EngineConfig,
    attenuator: Attenuator,
    replay_gain: AppliedGain,
) -> Option<GainConfig> {
    let attenuated = attenuator.leaves(config.volume) != Volume::MAX;
    (attenuated || replay_gain.adjusts()).then(|| gain_of(config, attenuator, replay_gain))
}

fn gain_of(config: &EngineConfig, attenuator: Attenuator, replay_gain: AppliedGain) -> GainConfig {
    GainConfig {
        volume: attenuator.leaves(config.volume),
        replay_gain,
        prevent_clipping: true,
        guarded_after: config.true_peak,
    }
}

#[cfg(test)]
mod tests {
    use resonate_audio::{HardwareVolume, Plugged, SinkFormats, SinkId, SinkPort, Words};
    use resonate_core::{
        ChannelLayout, Decibels, SampleFormat,
        eq::{Band, BandGain, BandKind, Frequency, MAX_BANDS, Preamp, Q, Target, TargetPoint},
    };

    use super::*;

    const BLOCK: usize = 1024;
    const THIS_SINK: &str = "alsa_output.test";
    const ANOTHER_SINK: &str = "alsa_output.other";

    #[test]
    fn an_auditioned_profile_is_on_for_the_sink_it_names_and_for_every_other() {
        let profile = Arc::new(Profile::flat());

        let auditioning = Equalisation::auditioning(this_sink(), Arc::clone(&profile));

        assert!(auditioning.enabled);
        assert_eq!(auditioning.for_name(&this_sink()), Some(&profile));
        assert_eq!(
            auditioning.for_name(&NodeName::new(ANOTHER_SINK)),
            Some(&profile)
        );
    }

    #[test]
    fn a_profile_bound_under_an_alias_reaches_the_sink_and_the_name_outranks_the_alias() {
        let under_its_name = Arc::new(Profile::flat());
        let under_its_alias = boosting();
        let alias = NodeName::new("cast:at-192-168-1-20-8009");
        let sink = SinkInfo {
            aliases: vec![alias.clone()],
            ..this_sink_info()
        };

        let only_the_alias = Equalisation {
            enabled: true,
            bound: [(alias.clone(), Arc::clone(&under_its_alias))]
                .into_iter()
                .collect(),
            fallback: None,
        };
        let both = Equalisation {
            enabled: true,
            bound: [
                (alias, Arc::clone(&under_its_alias)),
                (this_sink(), Arc::clone(&under_its_name)),
            ]
            .into_iter()
            .collect(),
            fallback: None,
        };

        assert_eq!(only_the_alias.for_sink(&sink), Some(&under_its_alias));
        assert_eq!(only_the_alias.for_sink(&this_sink_info()), None);
        assert_eq!(both.for_sink(&sink), Some(&under_its_name));
    }

    fn this_sink() -> NodeName {
        NodeName::new(THIS_SINK)
    }

    fn this_sink_info() -> SinkInfo {
        named(THIS_SINK, &[], &[], &[])
    }

    fn sink(allowed: &[SampleRate], formats: &[SampleFormat]) -> SinkInfo {
        taking(allowed, formats, &[ChannelLayout::Stereo])
    }

    fn taking(
        allowed: &[SampleRate],
        formats: &[SampleFormat],
        channels: &[ChannelLayout],
    ) -> SinkInfo {
        named(THIS_SINK, allowed, formats, channels)
    }

    fn named(
        name: &str,
        allowed: &[SampleRate],
        formats: &[SampleFormat],
        channels: &[ChannelLayout],
    ) -> SinkInfo {
        SinkInfo {
            id: SinkId::new(1),
            name: NodeName::new(name),
            aliases: Vec::new(),
            description: "Test DAC".to_owned(),
            is_default: true,
            is_hardware: true,
            port: None,
            profile: None,
            formats: formats
                .iter()
                .map(|format| SinkFormats {
                    format: *format,
                    words: Words::offered_for(*format),
                    rates: allowed.to_vec(),
                    channels: channels.to_vec(),
                })
                .collect(),
            allowed_rates: allowed.to_vec(),
            current_rate: Some(SampleRate::HZ_48000),
        }
    }

    fn spec(rate: SampleRate, format: SampleFormat) -> StreamSpec {
        StreamSpec::new(rate, ChannelLayout::Stereo, format)
    }

    fn plan(source: StreamSpec, sink: &SinkInfo, config: &EngineConfig) -> OutputPlan {
        plan_output(
            Decoded::samples(source),
            sink,
            config,
            AppliedGain::default(),
        )
    }

    fn boost(db: f32) -> AppliedGain {
        AppliedGain {
            gain: Some(Decibels::new(db).expect("a finite adjustment")),
            peak: None,
        }
    }

    fn peaking_at(db: f32, peak: f32) -> AppliedGain {
        AppliedGain {
            peak: Some(Gain::new(peak).expect("a declared peak")),
            ..boost(db)
        }
    }

    fn half_volume() -> EngineConfig {
        EngineConfig {
            volume: Volume::new(0.5).expect("in range"),
            ..EngineConfig::default()
        }
    }

    #[test]
    fn a_sink_that_takes_the_source_exactly_yields_a_bit_perfect_plan() {
        let sink = sink(
            &[
                SampleRate::HZ_44100,
                SampleRate::HZ_48000,
                SampleRate::HZ_96000,
            ],
            &[SampleFormat::S24, SampleFormat::S32],
        );
        let plan = plan(
            spec(SampleRate::HZ_96000, SampleFormat::S24),
            &sink,
            &EngineConfig::default(),
        );

        assert_eq!(plan.mode, OutputMode::BitPerfect);
        assert_eq!(plan.stream, spec(SampleRate::HZ_96000, SampleFormat::S24));
        assert!(plan.resample.is_none());
        assert!(plan.dither_to.is_none());
        assert!(plan.gain.is_none());
    }

    #[test]
    fn a_plan_keeps_a_shaping_curve_only_where_the_output_rate_was_designed_for_it() {
        for (configured, rate, expected) in [
            (
                NoiseShaping::Lipshitz,
                SampleRate::HZ_48000,
                NoiseShaping::Lipshitz,
            ),
            (
                NoiseShaping::Lipshitz,
                SampleRate::HZ_96000,
                NoiseShaping::None,
            ),
            (
                NoiseShaping::Threshold,
                SampleRate::HZ_48000,
                NoiseShaping::Threshold,
            ),
            (
                NoiseShaping::Threshold,
                SampleRate::HZ_96000,
                NoiseShaping::Threshold,
            ),
        ] {
            let config = EngineConfig {
                noise_shaping: configured,
                ..EngineConfig::default()
            };
            let sink = sink(&[rate], &[SampleFormat::S16]);

            let plan = plan(
                spec(SampleRate::HZ_44100, SampleFormat::S24),
                &sink,
                &config,
            );

            assert_eq!(plan.stream.rate, rate);
            assert_eq!(
                plan.dither_to,
                Some(BitDepth::Bits16),
                "{rate} did not dither"
            );
            assert_eq!(
                plan.shaping, expected,
                "{configured:?} at {rate} shaped its dither wrongly"
            );
        }
    }

    #[test]
    fn widening_the_format_alone_is_repacked_not_converted() {
        let sink = sink(&[SampleRate::HZ_44100], &[SampleFormat::S32]);
        let plan = plan(
            spec(SampleRate::HZ_44100, SampleFormat::S16),
            &sink,
            &EngineConfig::default(),
        );

        assert_eq!(plan.mode, OutputMode::Repacked);
        assert_eq!(plan.stream.format, SampleFormat::S32);
        assert!(plan.resample.is_none());
        assert!(plan.dither_to.is_none());
    }

    #[test]
    fn a_rate_the_graph_will_not_switch_to_forces_a_resample() {
        let sink = sink(&[SampleRate::HZ_48000], &[SampleFormat::S32]);
        let plan = plan(
            spec(SampleRate::HZ_44100, SampleFormat::S16),
            &sink,
            &EngineConfig::default(),
        );

        assert_eq!(plan.mode, OutputMode::Converted);
        assert_eq!(
            plan.resample,
            Some((SampleRate::HZ_44100, SampleRate::HZ_48000))
        );
    }

    #[test]
    fn attenuation_alone_is_enough_to_leave_the_bit_perfect_path() {
        let sink = sink(&[SampleRate::HZ_44100], &[SampleFormat::S16]);
        let plan = plan(
            spec(SampleRate::HZ_44100, SampleFormat::S16),
            &sink,
            &half_volume(),
        );

        assert_eq!(plan.mode, OutputMode::Converted);
        assert!(plan.gain.is_some());
        assert!(plan.resample.is_none());
    }

    fn turning_its_own(volume: HardwareVolume, sink: SinkInfo) -> SinkInfo {
        SinkInfo {
            port: Some(SinkPort {
                description: "Headphones".to_owned(),
                plugged: Plugged::Yes,
                hardware_volume: volume,
                volume: None,
                muted: false,
            }),
            ..sink
        }
    }

    #[test]
    fn a_device_that_turns_its_own_volume_takes_the_attenuation_and_leaves_the_stream_bit_perfect()
    {
        let cd = spec(SampleRate::HZ_44100, SampleFormat::S16);
        let exact = sink(&[SampleRate::HZ_44100], &[SampleFormat::S16]);
        let handing_over = EngineConfig {
            device_volume: true,
            ..half_volume()
        };

        let hardware = turning_its_own(HardwareVolume::Yes, exact.clone());
        let handed = plan(cd, &hardware, &handing_over);

        assert_eq!(handed.mode, OutputMode::BitPerfect);
        assert!(handed.gain.is_none());

        for (said, heard) in [
            (
                "a device whose volume is software's",
                turning_its_own(HardwareVolume::No, exact.clone()),
            ),
            (
                "a device that says nothing",
                turning_its_own(HardwareVolume::Unsaid, exact.clone()),
            ),
            ("a node with no port", exact),
        ] {
            let kept = plan(cd, &heard, &handing_over);

            assert_eq!(
                kept.mode,
                OutputMode::Converted,
                "{said} was handed the volume"
            );
            assert!(kept.gain.is_some(), "{said} was handed the volume");
        }

        let kept = plan(cd, &hardware, &half_volume());

        assert_eq!(
            kept.mode,
            OutputMode::Converted,
            "the device was handed the volume with the setting off"
        );
    }

    #[test]
    fn a_device_that_always_turns_its_own_volume_takes_it_with_the_setting_off() {
        let cd = spec(SampleRate::HZ_44100, SampleFormat::S16);
        let renderer = turning_its_own(
            HardwareVolume::Always,
            sink(&[SampleRate::HZ_44100], &[SampleFormat::S16]),
        );

        let handed = plan(cd, &renderer, &half_volume());

        assert_eq!(handed.mode, OutputMode::BitPerfect);
        assert!(handed.gain.is_none());
    }

    #[test]
    fn a_device_turning_the_volume_still_leaves_replay_gain_to_the_stream() {
        let cd = spec(SampleRate::HZ_44100, SampleFormat::S16);
        let hardware = turning_its_own(
            HardwareVolume::Yes,
            sink(&[SampleRate::HZ_44100], &[SampleFormat::S16]),
        );
        let handing_over = EngineConfig {
            device_volume: true,
            ..half_volume()
        };
        let levelled = AppliedGain {
            gain: Some(Decibels::new(-6.0).expect("finite")),
            peak: None,
        };

        let plan = plan_output(Decoded::samples(cd), &hardware, &handing_over, levelled);
        let gain = plan
            .gain
            .expect("a ReplayGain adjustment is the stream's own");

        assert_eq!(gain.volume, Volume::MAX);
        assert_eq!(gain.replay_gain, levelled);
    }

    #[test]
    fn narrowing_the_format_dithers_to_the_target_depth() {
        let sink = sink(&[SampleRate::HZ_44100], &[SampleFormat::S16]);
        let plan = plan(
            spec(SampleRate::HZ_44100, SampleFormat::S24),
            &sink,
            &EngineConfig::default(),
        );

        assert_eq!(plan.mode, OutputMode::Dithered);
        assert_eq!(plan.dither_to, Some(BitDepth::Bits16));
        assert!(plan.resample.is_none());
        assert_eq!(plan.stream.rate, SampleRate::HZ_44100);
    }

    #[test]
    fn a_word_length_that_only_narrows_is_dithered_rather_than_converted() {
        let sink = sink(&[SampleRate::HZ_48000], &[SampleFormat::S16]);
        let plan = plan(
            spec(SampleRate::HZ_48000, SampleFormat::S24),
            &sink,
            &EngineConfig::default(),
        );

        assert_eq!(plan.mode, OutputMode::Dithered);
        assert!(
            plan.resample.is_none(),
            "a rate the sink takes was resampled"
        );
        assert!(plan.remix.is_none());
        assert!(plan.gain.is_none());
        assert_eq!(plan.shaping, NoiseShaping::Threshold);
    }

    #[test]
    fn narrowing_with_the_dither_turned_off_is_a_conversion_nothing_covers() {
        let sink = sink(&[SampleRate::HZ_48000], &[SampleFormat::S16]);
        let config = EngineConfig {
            dither: DitherKind::None,
            ..EngineConfig::default()
        };

        let plan = plan(
            spec(SampleRate::HZ_48000, SampleFormat::S24),
            &sink,
            &config,
        );

        assert_eq!(plan.mode, OutputMode::Converted);
        assert_eq!(plan.dither_to, None);
        assert!(
            plan.rounds && !plan.is_transparent(),
            "the narrowing was left to the decoder's floor rather than rounded"
        );
        assert_eq!(plan.delivery().format, SampleFormat::S24);
    }

    #[test]
    fn a_float_source_reaching_an_integer_word_is_rounded_even_with_the_dither_off() {
        let sink = sink(&[SampleRate::HZ_48000], &[SampleFormat::S24]);
        let config = EngineConfig {
            dither: DitherKind::None,
            ..EngineConfig::default()
        };

        let plan = plan(
            spec(SampleRate::HZ_48000, SampleFormat::F32),
            &sink,
            &config,
        );

        assert!(
            plan.rounds,
            "a float source was handed to a truncating cast"
        );
        assert!(!plan.is_transparent());
        assert_eq!(plan.delivery().format, SampleFormat::F32);
    }

    #[test]
    fn a_converting_plan_reads_an_integer_source_in_its_own_words() {
        for format in [SampleFormat::S16, SampleFormat::S24, SampleFormat::S32] {
            let sink = sink(&[SampleRate::HZ_48000], &[SampleFormat::S32]);
            let plan = plan(
                spec(SampleRate::HZ_44100, format),
                &sink,
                &EngineConfig::default(),
            );

            assert!(plan.resample.is_some());
            assert_eq!(
                plan.delivery().format,
                format,
                "a {format} source was narrowed to f32 before the chain"
            );
        }
    }

    #[test]
    fn the_true_peak_guard_rides_on_whatever_converts_and_never_on_a_bit_perfect_stream() {
        let sink = sink(&[SampleRate::HZ_48000], &[SampleFormat::S16]);
        let resampled = plan(
            spec(SampleRate::HZ_44100, SampleFormat::S16),
            &sink,
            &EngineConfig::default(),
        );

        assert!(resampled.true_peak);
        assert!(
            resampled
                .build_chain(
                    spec(SampleRate::HZ_44100, SampleFormat::S16),
                    &EngineConfig::default(),
                    BLOCK
                )
                .expect("a converting chain builds")
                .latency_frames()
                > 0.0
        );

        let float = plan(
            spec(SampleRate::HZ_48000, SampleFormat::F32),
            &sink,
            &EngineConfig::default(),
        );

        assert!(
            float.true_peak,
            "a float source's overs were left to the conversion"
        );

        let untouched = plan(
            spec(SampleRate::HZ_48000, SampleFormat::S16),
            &sink,
            &EngineConfig::default(),
        );

        assert_eq!(untouched.mode, OutputMode::BitPerfect);
        assert!(!untouched.true_peak);

        let off = EngineConfig {
            true_peak: false,
            ..EngineConfig::default()
        };

        assert!(!plan(spec(SampleRate::HZ_44100, SampleFormat::S16), &sink, &off).true_peak);
    }

    #[test]
    fn a_boost_with_no_peak_leaves_its_overs_to_the_guard_wherever_one_follows() {
        let sink = sink(&[SampleRate::HZ_48000], &[SampleFormat::S16]);
        let source = spec(SampleRate::HZ_48000, SampleFormat::S16);
        let off = EngineConfig {
            true_peak: false,
            ..EngineConfig::default()
        };

        let guarded = plan_output(
            Decoded::samples(source),
            &sink,
            &EngineConfig::default(),
            boost(6.0),
        );
        let unguarded = plan_output(Decoded::samples(source), &sink, &off, boost(6.0));

        assert!(guarded.true_peak);
        assert!(guarded.gain.is_some_and(|gain| gain.guarded_after));
        assert!(!unguarded.true_peak);
        assert!(unguarded.gain.is_some_and(|gain| !gain.guarded_after));
    }

    #[test]
    fn a_restored_source_the_sink_cannot_take_at_its_rate_still_builds_a_chain() {
        let sink = sink(&[SampleRate::HZ_48000], &[SampleFormat::S16]);
        let source = spec(SampleRate::HZ_44100, SampleFormat::F32);
        let extending = EngineConfig {
            restoration: Restoration::Extend,
            ..EngineConfig::default()
        };
        let lossy = Decoded {
            tuning: Some(Tuning::Mp3),
            lowpass: Frequency::from_hertz(16_000.0).ok(),
            ..Decoded::samples(source)
        };

        let restored = plan_output(lossy, &sink, &extending, AppliedGain::default());

        assert!(restored.restoration.is_some() && restored.resample.is_some());

        let mut chain = restored
            .build_chain(source, &extending, BLOCK)
            .expect("a restoring, resampling chain builds");

        let input = vec![0.25; BLOCK * 2];
        let mut output = vec![0.0; chain.max_output_frames() * 2];

        let count = chain.process(&input, &mut output);

        assert_eq!(count.frames_in, BLOCK);
    }

    #[test]
    fn the_block_a_plan_is_weighed_by_is_the_block_its_chain_hands_on() {
        let extending = EngineConfig {
            restoration: Restoration::Extend,
            ..EngineConfig::default()
        };
        let singing_along_restored = EngineConfig {
            sing_along: true,
            ..extending.clone()
        };
        let rates = [
            SampleRate::HZ_8000,
            SampleRate::HZ_22050,
            SampleRate::HZ_44100,
            SampleRate::HZ_96000,
            SampleRate::HZ_192000,
        ];

        for to in [SampleRate::HZ_44100, SampleRate::HZ_96000] {
            let sink = sink(&[to], &[SampleFormat::S16]);

            for from in rates {
                let source = spec(from, SampleFormat::F32);
                let lossy = Decoded {
                    tuning: Some(Tuning::Mp3),
                    lowpass: Frequency::from_hertz(3_000.0).ok(),
                    ..Decoded::samples(source)
                };

                for (decoded, config) in [
                    (Decoded::samples(source), EngineConfig::default()),
                    (lossy, extending.clone()),
                    (lossy, singing_along_restored.clone()),
                ] {
                    let planned = plan_output(decoded, &sink, &config, AppliedGain::default());
                    let chain = planned
                        .build_chain(source, &config, BLOCK)
                        .expect("the planned chain builds");

                    assert_eq!(
                        planned.frames_a_block_becomes(BLOCK),
                        chain.max_process_frames(),
                        "{from} onto {to}, restored: {}, sung along: {}",
                        planned.restoration.is_some(),
                        planned.sing_along
                    );
                }
            }
        }
    }

    #[test]
    fn a_lossy_source_is_restored_only_where_it_is_asked_for_and_a_lossless_one_never() {
        let sink = sink(&[SampleRate::HZ_44100], &[SampleFormat::S16]);
        let source = spec(SampleRate::HZ_44100, SampleFormat::F32);
        let extending = EngineConfig {
            restoration: Restoration::Extend,
            ..EngineConfig::default()
        };
        let lossy = Decoded {
            tuning: Some(Tuning::Mp3),
            lowpass: Frequency::from_hertz(16_000.0).ok(),
            declared_lowpass: Frequency::from_hertz(17_000.0).ok(),
            ..Decoded::samples(source)
        };

        let restored = plan_output(lossy, &sink, &extending, AppliedGain::default());

        assert_eq!(
            restored.restoration,
            Some(RestoreConfig {
                restoration: Restoration::Extend,
                tuning: Tuning::Mp3,
                wall: Frequency::from_hertz(16_000.0).ok(),
                declared: Frequency::from_hertz(17_000.0).ok(),
            })
        );
        assert_eq!(restored.mode, OutputMode::Converted);
        assert!(!restored.is_transparent());

        let chain = restored
            .build_chain(source, &extending, BLOCK)
            .expect("a restoring chain builds");

        assert!(chain.latency_frames() > 0.0);

        let unasked = plan_output(
            lossy,
            &sink,
            &EngineConfig::default(),
            AppliedGain::default(),
        );

        assert_eq!(unasked.restoration, None);

        let lossless = plan_output(
            Decoded::samples(spec(SampleRate::HZ_44100, SampleFormat::S16)),
            &sink,
            &extending,
            AppliedGain::default(),
        );

        assert_eq!(lossless.restoration, None);
        assert_eq!(lossless.mode, OutputMode::BitPerfect);
    }

    #[test]
    fn only_the_codecs_that_cut_a_band_away_are_tuned_for() {
        assert_eq!(tuning_of(Codec::Mp3), Some(Tuning::Mp3));
        assert_eq!(tuning_of(Codec::Aac), Some(Tuning::Aac));
        assert_eq!(tuning_of(Codec::Vorbis), Some(Tuning::Vorbis));

        for codec in [
            Codec::Flac,
            Codec::Alac,
            Codec::Pcm,
            Codec::Dsd,
            Codec::Unknown,
        ] {
            assert_eq!(tuning_of(codec), None, "{codec:?}");
        }
    }

    #[test]
    fn a_rate_the_sink_cannot_take_is_converted_however_the_depth_lands() {
        let sink = sink(&[SampleRate::HZ_48000], &[SampleFormat::S24]);
        let plan = plan(
            spec(SampleRate::HZ_44100, SampleFormat::S24),
            &sink,
            &EngineConfig::default(),
        );

        assert_eq!(plan.mode, OutputMode::Converted);
        assert_eq!(
            plan.resample,
            Some((SampleRate::HZ_44100, SampleRate::HZ_48000))
        );
    }

    #[test]
    fn a_32_bit_target_is_dithered_to_its_own_grid_wherever_something_narrows() {
        let sink = sink(&[SampleRate::HZ_48000], &[SampleFormat::S32]);
        let resampled = plan(
            spec(SampleRate::HZ_44100, SampleFormat::S16),
            &sink,
            &EngineConfig::default(),
        );

        assert_eq!(resampled.mode, OutputMode::Converted);
        assert_eq!(resampled.dither_to, Some(BitDepth::Bits32));

        let float = plan(
            spec(SampleRate::HZ_48000, SampleFormat::F32),
            &sink,
            &EngineConfig::default(),
        );

        assert_eq!(float.mode, OutputMode::Dithered);
        assert_eq!(float.dither_to, Some(BitDepth::Bits32));

        let held = plan(
            spec(SampleRate::HZ_48000, SampleFormat::S24),
            &sink,
            &EngineConfig::default(),
        );

        assert_eq!(held.mode, OutputMode::Repacked);
        assert_eq!(held.dither_to, None);
    }

    #[test]
    fn dither_is_omitted_when_the_user_turned_it_off() {
        let sink = sink(&[SampleRate::HZ_44100], &[SampleFormat::S16]);
        let config = EngineConfig {
            dither: DitherKind::None,
            ..EngineConfig::default()
        };

        let plan = plan(
            spec(SampleRate::HZ_44100, SampleFormat::S24),
            &sink,
            &config,
        );

        assert_eq!(plan.mode, OutputMode::Converted);
        assert!(plan.dither_to.is_none());
    }

    #[test]
    fn without_prefer_bit_perfect_the_plan_stays_on_the_graphs_current_rate() {
        let sink = sink(
            &[SampleRate::HZ_44100, SampleRate::HZ_48000],
            &[SampleFormat::S32],
        );
        let config = EngineConfig {
            prefer_bit_perfect: false,
            ..EngineConfig::default()
        };

        let plan = plan(
            spec(SampleRate::HZ_44100, SampleFormat::S32),
            &sink,
            &config,
        );

        assert_eq!(plan.stream.rate, SampleRate::HZ_48000);
        assert_eq!(plan.mode, OutputMode::Converted);
    }

    #[test]
    fn prefer_bit_perfect_switches_the_graph_rate_to_match_the_source() {
        let sink = sink(
            &[SampleRate::HZ_44100, SampleRate::HZ_48000],
            &[SampleFormat::S32],
        );
        let plan = plan(
            spec(SampleRate::HZ_44100, SampleFormat::S32),
            &sink,
            &EngineConfig::default(),
        );

        assert_eq!(plan.stream.rate, SampleRate::HZ_44100);
        assert_eq!(plan.mode, OutputMode::BitPerfect);
    }

    #[test]
    fn replay_gain_leaves_the_bit_perfect_path_but_an_untagged_track_does_not() {
        let sink = sink(&[SampleRate::HZ_44100], &[SampleFormat::S16]);
        let source = spec(SampleRate::HZ_44100, SampleFormat::S16);
        let config = EngineConfig {
            replay_gain: ReplayGainMode::Track,
            ..EngineConfig::default()
        };

        let untagged = plan_output(
            Decoded::samples(source),
            &sink,
            &config,
            AppliedGain::default(),
        );

        assert_eq!(untagged.mode, OutputMode::BitPerfect);
        assert!(untagged.gain.is_none());

        let applied = boost(-7.5);
        let tagged = plan_output(Decoded::samples(source), &sink, &config, applied);

        assert_eq!(tagged.mode, OutputMode::Converted);
        assert_eq!(tagged.gain.map(|gain| gain.replay_gain), Some(applied));
    }

    #[test]
    fn the_album_mode_prefers_the_album_tag_and_falls_back_to_the_track_tag() {
        let track = Decibels::new(-9.0).expect("a finite adjustment");
        let album = Decibels::new(-6.0).expect("a finite adjustment");

        let both = ReplayGain {
            track_gain: Some(track),
            album_gain: Some(album),
            ..ReplayGain::default()
        };

        assert_eq!(
            resolve_replay_gain(ReplayGainMode::Album, Levelling::default(), &both).gain,
            Some(album)
        );
        assert_eq!(
            resolve_replay_gain(ReplayGainMode::Track, Levelling::default(), &both).gain,
            Some(track)
        );

        let track_only = ReplayGain {
            track_gain: Some(track),
            ..ReplayGain::default()
        };

        assert_eq!(
            resolve_replay_gain(ReplayGainMode::Album, Levelling::default(), &track_only).gain,
            Some(track)
        );
        assert_eq!(
            resolve_replay_gain(ReplayGainMode::Off, Levelling::default(), &both),
            AppliedGain::default()
        );
    }

    #[test]
    fn a_pre_amp_raises_a_tagged_gain_and_an_untagged_track_takes_a_gain_of_its_own() {
        let tagged = ReplayGain {
            track_gain: Some(Decibels::new(-9.0).expect("finite")),
            track_peak: Some(0.5),
            ..ReplayGain::default()
        };
        let levelling = Levelling {
            pre_amp: Trim::from_millibels(300).expect("a trim"),
            untagged: Trim::from_millibels(-600).expect("a trim"),
        };

        let raised = resolve_replay_gain(ReplayGainMode::Track, levelling, &tagged);

        assert_eq!(raised.gain, Some(Decibels::new(-6.0).expect("finite")));
        assert_eq!(raised.peak, Gain::new(0.5).ok());

        let untagged =
            resolve_replay_gain(ReplayGainMode::Album, levelling, &ReplayGain::default());

        assert_eq!(untagged.gain, Some(Decibels::new(-6.0).expect("finite")));
        assert_eq!(untagged.peak, None);

        assert_eq!(
            resolve_replay_gain(ReplayGainMode::Off, levelling, &tagged),
            AppliedGain::default(),
            "a pre-amp moved a track with ReplayGain switched off"
        );
    }

    #[test]
    fn a_pre_amp_that_would_push_a_tagged_peak_past_full_scale_is_capped_at_the_peak() {
        let tagged = ReplayGain {
            track_gain: Some(Decibels::new(-1.0).expect("finite")),
            track_peak: Some(0.9),
            ..ReplayGain::default()
        };
        let levelling = Levelling {
            pre_amp: Trim::from_millibels(600).expect("a trim"),
            ..Levelling::default()
        };

        let applied = resolve_replay_gain(ReplayGainMode::Track, levelling, &tagged);

        assert!(applied.is_capped());
        assert!((applied.applied().get() * 0.9 - 1.0).abs() < 1e-4);
    }

    #[test]
    fn the_peak_follows_the_gain_the_mode_chose() {
        let tags = ReplayGain {
            track_gain: Some(Decibels::new(-9.0).expect("finite")),
            track_peak: Some(0.99),
            album_gain: Some(Decibels::new(-6.0).expect("finite")),
            album_peak: Some(1.02),
        };

        let album = resolve_replay_gain(ReplayGainMode::Album, Levelling::default(), &tags);

        assert_eq!(album.gain, tags.album_gain);
        assert_eq!(album.peak, Gain::new(1.02).ok());

        let track = resolve_replay_gain(ReplayGainMode::Track, Levelling::default(), &tags);

        assert_eq!(track.gain, tags.track_gain);
        assert_eq!(track.peak, Gain::new(0.99).ok());

        assert_eq!(
            resolve_replay_gain(ReplayGainMode::Off, Levelling::default(), &tags).peak,
            None
        );
    }

    #[test]
    fn a_peak_that_would_clip_earns_a_gain_stage_even_at_unity() {
        let sink = sink(&[SampleRate::HZ_44100], &[SampleFormat::S16]);
        let source = spec(SampleRate::HZ_44100, SampleFormat::S16);
        let clipping = AppliedGain {
            gain: Some(Decibels::UNITY),
            peak: Gain::new(1.2).ok(),
        };

        let plan = plan_output(
            Decoded::samples(source),
            &sink,
            &EngineConfig::default(),
            clipping,
        );

        assert_eq!(plan.mode, OutputMode::Converted);
        assert!(plan.gain.is_some(), "a clipping source was left untouched");
    }

    #[test]
    fn a_boost_a_full_scale_peak_caps_at_unity_plays_bit_perfect() {
        let sink = sink(&[SampleRate::HZ_44100], &[SampleFormat::S16]);
        let source = spec(SampleRate::HZ_44100, SampleFormat::S16);

        for dither in [DitherKind::None, DitherKind::Triangular] {
            let config = EngineConfig {
                replay_gain: ReplayGainMode::Track,
                dither,
                ..EngineConfig::default()
            };
            let plan = plan_output(
                Decoded::samples(source),
                &sink,
                &config,
                peaking_at(6.0, 1.0),
            );

            assert_eq!(
                plan.mode,
                OutputMode::BitPerfect,
                "a boost capped at unity left the bit-perfect path with {dither:?} dither"
            );
            assert_eq!(plan.gain, None, "a gain stage was asked to multiply by one");
            assert_eq!(
                plan.dither_to, None,
                "{dither:?} dither ran over untouched samples"
            );
            assert_eq!(plan.delivery().format, SampleFormat::S16);
        }
    }

    #[test]
    fn a_renegotiated_stream_takes_the_channel_layout_the_graph_named() {
        let source = spec(SampleRate::HZ_44100, SampleFormat::S24);
        let target = StreamSpec::new(SampleRate::HZ_48000, ChannelLayout::Mono, SampleFormat::F32);

        let plan = plan_for(
            Decoded::samples(source),
            &this_sink_info(),
            target,
            &EngineConfig::default(),
            AppliedGain::default(),
            Attenuator::Stream,
        );

        assert_eq!(plan.stream, target);
        assert_eq!(
            plan.remix,
            Some(Remixing::direct(ChannelLayout::Stereo, ChannelLayout::Mono))
        );
        assert_eq!(plan.mode, OutputMode::Converted);
    }

    #[test]
    fn a_renegotiation_settles_because_the_next_plan_asks_for_what_the_graph_answered() {
        let source = spec(SampleRate::HZ_44100, SampleFormat::S24);
        let negotiated = StreamSpec::new(
            SampleRate::HZ_48000,
            ChannelLayout::Stereo,
            SampleFormat::S32,
        );

        let first = plan_for(
            Decoded::samples(source),
            &this_sink_info(),
            negotiated,
            &EngineConfig::default(),
            AppliedGain::default(),
            Attenuator::Stream,
        );
        let second = plan_for(
            Decoded::samples(source),
            &this_sink_info(),
            first.stream,
            &EngineConfig::default(),
            AppliedGain::default(),
            Attenuator::Stream,
        );

        assert_eq!(first.stream, negotiated);
        assert!(first.same_shape_as(&second));
    }

    #[test]
    fn a_stereo_sink_plans_a_downmix_for_a_surround_source() {
        let sink = taking(
            &[SampleRate::HZ_48000],
            &[SampleFormat::S32],
            &[ChannelLayout::Stereo],
        );
        let source = StreamSpec::new(
            SampleRate::HZ_48000,
            ChannelLayout::Surround51,
            SampleFormat::S32,
        );

        let plan = plan(source, &sink, &EngineConfig::default());

        assert_eq!(plan.stream.channels, ChannelLayout::Stereo);
        assert_eq!(
            plan.remix,
            Some(Remixing::direct(
                ChannelLayout::Surround51,
                ChannelLayout::Stereo
            ))
        );
        assert_eq!(plan.mode, OutputMode::Converted);
        assert!(!plan.is_transparent());
    }

    #[test]
    fn a_surround_sink_leaves_a_surround_source_alone() {
        let sink = taking(
            &[SampleRate::HZ_48000],
            &[SampleFormat::S32],
            &[ChannelLayout::Stereo, ChannelLayout::Surround51],
        );
        let source = StreamSpec::new(
            SampleRate::HZ_48000,
            ChannelLayout::Surround51,
            SampleFormat::S32,
        );

        let plan = plan(source, &sink, &EngineConfig::default());

        assert_eq!(plan.mode, OutputMode::BitPerfect);
        assert!(plan.remix.is_none());
    }

    #[test]
    fn a_downmixing_plan_names_a_spec_the_sink_advertised() {
        let sink = taking(
            &[SampleRate::HZ_44100, SampleRate::HZ_48000],
            &[SampleFormat::S16, SampleFormat::S32],
            &[ChannelLayout::Mono, ChannelLayout::Stereo],
        );

        for channels in [
            ChannelLayout::Mono,
            ChannelLayout::Stereo,
            ChannelLayout::Quad,
            ChannelLayout::Surround51,
            ChannelLayout::Surround71,
        ] {
            let source = StreamSpec::new(SampleRate::HZ_44100, channels, SampleFormat::S24);
            let plan = plan(source, &sink, &EngineConfig::default());

            assert!(
                sink.supports(plan.stream),
                "{channels} was planned onto {stream}, which the sink never advertised",
                stream = plan.stream
            );
        }
    }

    #[test]
    fn a_downmix_and_a_resample_share_one_chain() {
        let sink = taking(
            &[SampleRate::HZ_48000],
            &[SampleFormat::S16],
            &[ChannelLayout::Stereo],
        );
        let source = StreamSpec::new(
            SampleRate::HZ_44100,
            ChannelLayout::Surround51,
            SampleFormat::S24,
        );
        let config = EngineConfig::default();

        let plan = plan(source, &sink, &config);

        assert_eq!(
            plan.remix,
            Some(Remixing::direct(
                ChannelLayout::Surround51,
                ChannelLayout::Stereo
            ))
        );
        assert_eq!(
            plan.resample,
            Some((SampleRate::HZ_44100, SampleRate::HZ_48000))
        );

        let mut chain = plan
            .build_chain(source, &config, BLOCK)
            .expect("a downmixing chain builds");
        let fed = vec![0.25; BLOCK * 6];
        let mut produced = vec![0.0; chain.max_output_frames() * 2];
        let frames_to_wait_through = chain.latency_frames().ceil() as usize + BLOCK;

        let mut frames_out = 0;

        for _ in 0..frames_to_wait_through.div_ceil(BLOCK) {
            let count = chain.process(&fed, &mut produced);

            assert_eq!(count.frames_in, BLOCK);

            frames_out += count.frames_out;
        }

        assert!(frames_out > 0);
    }

    fn folding(fold: ChannelFold) -> EngineConfig {
        EngineConfig {
            channel_fold: fold,
            ..EngineConfig::default()
        }
    }

    fn surround() -> StreamSpec {
        StreamSpec::new(
            SampleRate::HZ_48000,
            ChannelLayout::Surround51,
            SampleFormat::S32,
        )
    }

    #[test]
    fn a_stereo_fold_asks_a_surround_sink_for_its_stereo_and_the_source_layout_does_not() {
        let sink = taking(
            &[SampleRate::HZ_48000],
            &[SampleFormat::S32],
            &[ChannelLayout::Stereo, ChannelLayout::Surround51],
        );

        let standard = plan(surround(), &sink, &EngineConfig::default());
        let folded = plan(surround(), &sink, &folding(ChannelFold::Stereo));
        let mono = plan(surround(), &sink, &folding(ChannelFold::Mono));

        assert_eq!(
            standard,
            plan(surround(), &sink, &folding(ChannelFold::Source))
        );
        assert_eq!(standard.stream.channels, ChannelLayout::Surround51);
        assert!(standard.remix.is_none());
        assert_eq!(folded.stream.channels, ChannelLayout::Stereo);
        assert_eq!(
            folded.remix,
            Some(Remixing::direct(
                ChannelLayout::Surround51,
                ChannelLayout::Stereo
            ))
        );
        assert_eq!(folded.mode, OutputMode::Converted);
        assert_eq!(mono.stream.channels, ChannelLayout::Stereo);
        assert_eq!(
            mono.remix,
            Some(Remixing {
                from: ChannelLayout::Surround51,
                folded: Some(ChannelLayout::Mono),
                to: ChannelLayout::Stereo,
            })
        );
    }

    #[test]
    fn a_stereo_fold_on_a_sink_offering_only_surround_plays_the_pair_into_its_fronts() {
        let sink = taking(
            &[SampleRate::HZ_48000],
            &[SampleFormat::S32],
            &[ChannelLayout::Surround51],
        );
        let config = EngineConfig {
            dither: DitherKind::None,
            ..folding(ChannelFold::Stereo)
        };

        let plan = plan(surround(), &sink, &config);

        assert!(sink.supports(plan.stream));
        assert_eq!(plan.stream.channels, ChannelLayout::Surround51);
        assert_eq!(
            plan.remix,
            Some(Remixing {
                from: ChannelLayout::Surround51,
                folded: Some(ChannelLayout::Stereo),
                to: ChannelLayout::Surround51,
            })
        );

        let mut chain = plan
            .build_chain(surround(), &config, BLOCK)
            .expect("a folding chain builds");
        let fed: Vec<f64> = [0.1, 0.2, 0.3, 0.4, 0.5, 0.6].repeat(BLOCK);
        let mut produced = vec![0.0; chain.max_output_frames() * 6];

        let mut heard = 0;

        for _ in 0..8 {
            let count = chain.process(&fed, &mut produced);

            for frame in produced.chunks(6).take(count.frames_out) {
                assert!(
                    frame.iter().skip(2).all(|rest| *rest == 0.0),
                    "a channel past the pair was fed: {frame:?}"
                );

                heard += usize::from(frame.iter().take(2).all(|front| *front > 0.0));
            }
        }

        assert!(heard > 0, "the pair never sounded");
    }

    #[test]
    fn a_fold_leaves_a_source_no_wider_than_it_untouched() {
        let sink = taking(
            &[SampleRate::HZ_48000],
            &[SampleFormat::S32],
            &[ChannelLayout::Stereo, ChannelLayout::Surround51],
        );
        let stereo = spec(SampleRate::HZ_48000, SampleFormat::S32);

        let folded = plan(stereo, &sink, &folding(ChannelFold::Stereo));

        assert_eq!(folded.mode, OutputMode::BitPerfect);
        assert!(folded.remix.is_none());
    }

    #[test]
    fn a_folding_plan_names_only_a_spec_the_sink_advertised() {
        let sinks = [
            vec![ChannelLayout::Surround51],
            vec![ChannelLayout::Surround71, ChannelLayout::Quad],
            vec![ChannelLayout::Mono],
            vec![ChannelLayout::Stereo, ChannelLayout::Surround51],
        ];

        for channels in sinks {
            let sink = taking(
                &[SampleRate::HZ_44100, SampleRate::HZ_48000],
                &[SampleFormat::S16, SampleFormat::S32],
                &channels,
            );

            for fold in ChannelFold::ALL {
                for source in [ChannelLayout::Stereo, ChannelLayout::Surround71] {
                    let source = StreamSpec::new(SampleRate::HZ_44100, source, SampleFormat::S24);

                    let plan = plan(source, &sink, &folding(fold));

                    assert!(
                        sink.supports(plan.stream),
                        "{fold:?} planned {source} onto {stream}, which the sink never advertised",
                        stream = plan.stream
                    );
                }
            }
        }
    }

    #[test]
    fn a_sink_that_takes_only_more_channels_than_the_source_is_fed_silence_in_the_rest() {
        let sink = taking(
            &[SampleRate::HZ_48000],
            &[SampleFormat::S32],
            &[ChannelLayout::Surround51],
        );
        let source = spec(SampleRate::HZ_48000, SampleFormat::S32);
        let config = EngineConfig::default();

        let plan = plan(source, &sink, &config);

        assert_eq!(plan.stream.channels, ChannelLayout::Surround51);

        let mut chain = plan
            .build_chain(source, &config, BLOCK)
            .expect("an upmixing chain builds");
        let fed = vec![0.5; BLOCK * 2];
        let mut produced = vec![0.0; chain.max_output_frames() * 6];

        chain.process(&fed, &mut produced);

        let frame = produced.get(..6).expect("one frame came out");
        let within_the_dither = 2.0 / f64::from(SampleFormat::S32.full_scale());

        for (made, wanted) in frame.iter().zip([0.5, 0.5, 0.0, 0.0, 0.0, 0.0]) {
            assert!(
                (made - wanted).abs() <= within_the_dither,
                "{frame:?} is not the source on the fronts and silence elsewhere"
            );
        }
    }

    fn dsd64() -> DsdRate {
        DsdRate::new(2_822_400).expect("a representable dsd rate")
    }

    fn packed(spec: StreamSpec) -> Decoded {
        Decoded {
            packing: Packing::DopMarked(dsd64()),
            ..Decoded::samples(spec)
        }
    }

    fn dop_config() -> EngineConfig {
        EngineConfig {
            dop: true,
            ..EngineConfig::default()
        }
    }

    #[test]
    fn a_dop_source_a_sink_takes_exactly_reaches_it_untouched() {
        let sink = sink(&[SampleRate::HZ_176400], &[SampleFormat::S24]);
        let source = spec(SampleRate::HZ_176400, SampleFormat::S24);

        let plan = plan_output(packed(source), &sink, &dop_config(), AppliedGain::default());

        assert_eq!(plan.mode, OutputMode::BitPerfect);
        assert_eq!(plan.packing, Packing::DopMarked(dsd64()));
        assert!(plan.is_transparent());
        assert_eq!(plan.delivery().format, SampleFormat::S24);
        assert!(
            plan.build_chain(source, &dop_config(), BLOCK)
                .expect("a transparent chain always builds")
                .is_transparent()
        );
    }

    fn at_one_and_a_half(pitch: SpeedPitch) -> EngineConfig {
        EngineConfig {
            speed: PlaybackSpeed {
                speed: Speed::from_hundredths(150).expect("a speed in range"),
                pitch,
            },
            ..EngineConfig::default()
        }
    }

    #[test]
    fn a_speed_stretches_before_any_resampler_or_moves_the_rate_it_resamples_from_and_the_normal_speed_does_neither()
     {
        let sink = sink(&[SampleRate::HZ_44100], &[SampleFormat::S16]);
        let source = spec(SampleRate::HZ_44100, SampleFormat::S16);
        let fed = SampleRate::new(66_150).expect("a rate");

        let normal = plan(source, &sink, &EngineConfig::default());
        let kept = plan(source, &sink, &at_one_and_a_half(SpeedPitch::Kept));
        let tape = plan(source, &sink, &at_one_and_a_half(SpeedPitch::Tape));

        assert_eq!(normal.mode, OutputMode::BitPerfect);
        assert_eq!(normal.speed, None);
        assert_eq!(normal.speed_heard(), Speed::NORMAL);
        assert_eq!(kept.mode, OutputMode::Converted);
        assert_eq!(kept.resample, None);
        assert_eq!(kept.fed_rate(SampleRate::HZ_44100), fed);
        assert_eq!(
            kept.speed.map(|paced| paced.resampled_from()),
            Some(SampleRate::HZ_44100)
        );
        assert_eq!(tape.mode, OutputMode::Converted);
        assert_eq!(tape.resample, Some((fed, SampleRate::HZ_44100)));
        assert_eq!(
            tape.media_frames_of(1_000, SampleRate::HZ_44100),
            Frames(1_500)
        );

        for (planned, config) in [
            (kept, at_one_and_a_half(SpeedPitch::Kept)),
            (tape, at_one_and_a_half(SpeedPitch::Tape)),
        ] {
            let chain = planned
                .build_chain(source, &config, BLOCK)
                .expect("the planned chain builds");

            assert_eq!(
                planned.frames_a_block_becomes(BLOCK),
                chain.max_process_frames()
            );
        }
    }

    #[test]
    fn a_held_speed_or_a_stream_that_must_reach_the_device_untouched_plays_at_its_own_speed() {
        let held = EngineConfig {
            speed_held: true,
            ..at_one_and_a_half(SpeedPitch::Kept)
        };
        let marked = EngineConfig {
            dop: true,
            ..at_one_and_a_half(SpeedPitch::Tape)
        };
        let sink_44 = sink(&[SampleRate::HZ_44100], &[SampleFormat::S16]);
        let sink_176 = sink(&[SampleRate::HZ_176400], &[SampleFormat::S24]);
        let dop = spec(SampleRate::HZ_176400, SampleFormat::S24);

        let held = plan(
            spec(SampleRate::HZ_44100, SampleFormat::S16),
            &sink_44,
            &held,
        );
        let untouched = plan_output(packed(dop), &sink_176, &marked, AppliedGain::default());

        assert_eq!(held.mode, OutputMode::BitPerfect);
        assert_eq!(held.speed, None);
        assert_eq!(untouched.mode, OutputMode::BitPerfect);
        assert_eq!(untouched.speed, None);
        assert_eq!(untouched.packing, Packing::DopMarked(dsd64()));
    }

    #[test]
    fn a_marked_plan_carries_a_silence_the_graph_cannot_supply_itself() {
        let sink = sink(&[SampleRate::HZ_176400], &[SampleFormat::S24]);
        let source = spec(SampleRate::HZ_176400, SampleFormat::S24);

        let marked = plan_output(packed(source), &sink, &dop_config(), AppliedGain::default());
        let Silence::Marked {
            word,
            alternate,
            format,
        } = marked.silence()
        else {
            panic!("a DoP plan went silent as plain zeros");
        };

        assert_eq!(format, marked.stream.format);
        assert_eq!(word[2], 0x05);
        assert_eq!(alternate[2], 0xFA);

        let decimated = plan_output(
            packed(source),
            &sink,
            &EngineConfig::default(),
            AppliedGain::default(),
        );

        assert_eq!(decimated.silence(), Silence::Unmarked);
    }

    #[test]
    fn dop_is_off_until_it_is_asked_for() {
        let sink = sink(&[SampleRate::HZ_176400], &[SampleFormat::S24]);
        let source = spec(SampleRate::HZ_176400, SampleFormat::S24);

        let plan = plan_output(
            packed(source),
            &sink,
            &EngineConfig::default(),
            AppliedGain::default(),
        );

        assert_eq!(plan.packing, Packing::Samples);
        assert_eq!(plan.delivery().packing, Packing::Samples);
        assert_eq!(
            plan.mode,
            OutputMode::Converted,
            "a decimation was called bit-perfect because the carrier matched the sink"
        );
    }

    #[test]
    fn a_decimated_stream_is_raised_to_the_pcm_level_only_when_asked_and_dop_is_left_alone() {
        let sink = sink(&[SampleRate::HZ_176400], &[SampleFormat::S24]);
        let source = spec(SampleRate::HZ_176400, SampleFormat::S24);
        let raised = EngineConfig {
            dsd_like_pcm: true,
            ..EngineConfig::default()
        };

        let as_decimated = plan_output(
            packed(source),
            &sink,
            &EngineConfig::default(),
            AppliedGain::default(),
        );
        let like_pcm = plan_output(packed(source), &sink, &raised, AppliedGain::default());
        let asked = like_pcm
            .gain
            .map(|gain| gain.replay_gain.requested())
            .expect("a raised decimation carries a gain stage");

        assert!(
            (asked.to_decibels().get() - DSD_MODULATION_DB).abs() < 1e-3,
            "{asked:?}"
        );
        assert!(
            as_decimated
                .gain
                .is_none_or(|gain| gain.replay_gain.requested().is_unity()),
            "a decimation was raised though nothing asked"
        );

        let marked = plan_output(
            packed(source),
            &sink,
            &EngineConfig {
                dsd_like_pcm: true,
                ..dop_config()
            },
            AppliedGain::default(),
        );

        assert!(matches!(marked.packing, Packing::DopMarked(_)));
    }

    #[test]
    fn the_gain_a_chain_is_retuned_to_is_the_one_its_plan_was_made_with() {
        let raised = EngineConfig {
            dsd_like_pcm: true,
            ..EngineConfig::default()
        };
        let packing = Packing::DopMarked(dsd64());

        let decimated = replay_gain_as_planned(packing, &raised, AppliedGain::default());
        let plain =
            replay_gain_as_planned(packing, &EngineConfig::default(), AppliedGain::default());
        let pcm = replay_gain_as_planned(Packing::Samples, &raised, AppliedGain::default());

        assert!((decimated.requested().to_decibels().get() - DSD_MODULATION_DB).abs() < 1e-3);
        assert!(plain.requested().is_unity());
        assert!(pcm.requested().is_unity());
    }

    #[test]
    fn a_decimated_stream_packs_again_once_nothing_stands_in_the_way() {
        let sink = sink(&[SampleRate::HZ_176400], &[SampleFormat::S24]);
        let source = spec(SampleRate::HZ_176400, SampleFormat::S24);
        let quiet = EngineConfig {
            volume: Volume::new(0.5).expect("half volume"),
            ..dop_config()
        };

        let decimated = plan_output(packed(source), &sink, &quiet, AppliedGain::default());

        assert_eq!(decimated.packing, Packing::Samples);
        assert!(!packs_again(
            packed(source),
            &decimated,
            &sink,
            &quiet,
            AppliedGain::default()
        ));
        assert!(packs_again(
            packed(source),
            &decimated,
            &sink,
            &dop_config(),
            AppliedGain::default()
        ));
        assert!(!packs_again(
            packed(source),
            &decimated,
            &sink,
            &EngineConfig::default(),
            AppliedGain::default()
        ));
    }

    #[test]
    fn a_sink_that_does_not_take_the_carrier_exactly_never_gets_a_marker() {
        let narrow = sink(&[SampleRate::HZ_44100], &[SampleFormat::S16]);
        let wrong_rate = sink(&[SampleRate::HZ_48000], &[SampleFormat::S24]);
        let source = spec(SampleRate::HZ_176400, SampleFormat::S24);

        for sink in [narrow, wrong_rate] {
            let plan = plan_output(packed(source), &sink, &dop_config(), AppliedGain::default());

            assert_eq!(
                plan.packing,
                Packing::Samples,
                "a sink that cannot take the carrier was handed DoP anyway"
            );
        }
    }

    #[test]
    fn no_setting_the_pane_offers_can_produce_a_marked_plan_with_a_stage_in_it() {
        let source = spec(SampleRate::HZ_176400, SampleFormat::S24);
        let sinks = [
            sink(&[SampleRate::HZ_176400], &[SampleFormat::S24]),
            sink(&[SampleRate::HZ_176400], &[SampleFormat::S32]),
            sink(&[SampleRate::HZ_44100], &[SampleFormat::S16]),
            sink(
                &[SampleRate::HZ_44100, SampleRate::HZ_176400],
                &[SampleFormat::S16, SampleFormat::S24],
            ),
        ];
        let gains = [
            AppliedGain::default(),
            boost(-7.5),
            AppliedGain {
                gain: Some(Decibels::UNITY),
                peak: Gain::new(1.2).ok(),
            },
        ];

        let equalisations = [
            Equalisation::default(),
            switched_on(Equalisation {
                fallback: Some(Arc::new(Profile::flat())),
                ..Equalisation::default()
            }),
            switched_on(Equalisation {
                fallback: Some(boosting()),
                ..Equalisation::default()
            }),
            switched_on(Equalisation {
                bound: [(this_sink(), boosting())].into_iter().collect(),
                ..Equalisation::default()
            }),
            switched_on(Equalisation {
                bound: [(NodeName::new(ANOTHER_SINK), boosting())]
                    .into_iter()
                    .collect(),
                ..Equalisation::default()
            }),
        ];

        let mut marked = 0_usize;

        for sink in &sinks {
            for gain in gains {
                for equaliser in &equalisations {
                    for dither in [DitherKind::None, DitherKind::Triangular] {
                        for shaping in [
                            NoiseShaping::None,
                            NoiseShaping::Lipshitz,
                            NoiseShaping::Threshold,
                        ] {
                            for volume in [Volume::MAX, Volume::new(0.5).expect("half volume")] {
                                for replay_gain in [
                                    ReplayGainMode::Off,
                                    ReplayGainMode::Track,
                                    ReplayGainMode::Album,
                                ] {
                                    let config = EngineConfig {
                                        dop: true,
                                        dither,
                                        noise_shaping: shaping,
                                        volume,
                                        replay_gain,
                                        equaliser: Arc::new(equaliser.clone()),
                                        ..EngineConfig::default()
                                    };
                                    let plan = plan_output(packed(source), sink, &config, gain);

                                    if plan.packing == Packing::Samples {
                                        continue;
                                    }

                                    marked += 1;

                                    assert!(
                                        plan.is_transparent(),
                                        "a marked plan carries a stage that would rewrite its \
                                         markers"
                                    );
                                    assert_eq!(plan.mode, OutputMode::BitPerfect);
                                    assert_eq!(plan.delivery().format, SampleFormat::S24);
                                }
                            }
                        }
                    }
                }
            }
        }

        assert!(
            marked > 0,
            "every setting in the cross product refused DoP, so nothing was proved about a \
             marked plan"
        );
    }

    fn switched_on(equalisation: Equalisation) -> Equalisation {
        Equalisation {
            enabled: true,
            ..equalisation
        }
    }

    fn boosting() -> Arc<Profile> {
        Arc::new(
            Profile::new(
                Preamp::NONE,
                vec![Band::new(
                    BandKind::Peaking,
                    Frequency::from_hertz(1_000.0).expect("in range"),
                    BandGain::from_decibels(6.0).expect("in range"),
                    Q::from_units(1.0).expect("in range"),
                )],
            )
            .expect("one band"),
        )
    }

    fn a_graphic_curve() -> Arc<Profile> {
        let point = |hertz: f64, decibels: f64| TargetPoint {
            frequency: Frequency::from_hertz(hertz).expect("in range"),
            gain: BandGain::from_decibels(decibels).expect("in range"),
        };
        let target = Target::new(vec![
            point(20.0, 0.0),
            point(4_000.0, 0.0),
            point(16_000.0, 8.0),
            point(20_000.0, 0.0),
        ])
        .expect("a curve");
        Arc::new(Profile::fitted_to(target))
    }

    #[test]
    fn a_graphic_curve_is_fitted_again_at_the_rate_the_stream_plays_at() {
        let kept = a_graphic_curve();
        let config = EngineConfig {
            equaliser: Arc::new(switched_on(Equalisation {
                fallback: Some(Arc::clone(&kept)),
                ..Equalisation::default()
            })),
            ..EngineConfig::default()
        };
        let planned_at = |rate: SampleRate| {
            plan_output(
                Decoded::samples(spec(rate, SampleFormat::S24)),
                &sink(&[rate], &[SampleFormat::S24]),
                &config,
                AppliedGain::default(),
            )
            .equalisation
            .expect("an equaliser in force")
        };

        let at_48 = planned_at(SampleRate::HZ_48000);

        assert!(Arc::ptr_eq(&at_48, &kept));

        let at_96 = planned_at(SampleRate::HZ_96000);

        assert_ne!(at_96.bands(), kept.bands());

        let wanted = kept.target().expect("a curve").at(16_000.0);
        let heard = |profile: &Profile, rate| {
            profile.magnitude_db(16_000.0, rate) - profile.preamp().decibels()
        };

        let refitted_misses = (heard(&at_96, SampleRate::HZ_96000) - wanted).abs();
        let kept_misses = (heard(&kept, SampleRate::HZ_96000) - wanted).abs();

        assert!(refitted_misses < 0.3, "{refitted_misses}");
        assert!(
            kept_misses > 3.0 * refitted_misses,
            "{kept_misses} against {refitted_misses}"
        );
    }

    #[test]
    fn a_marked_source_loses_its_markers_rather_than_its_equaliser() {
        let source = spec(SampleRate::HZ_176400, SampleFormat::S24);
        let sink = sink(&[SampleRate::HZ_176400], &[SampleFormat::S24]);
        let config = EngineConfig {
            dop: true,
            equaliser: Arc::new(switched_on(Equalisation {
                fallback: Some(boosting()),
                ..Equalisation::default()
            })),
            ..EngineConfig::default()
        };

        let plan = plan_output(packed(source), &sink, &config, AppliedGain::default());

        assert_eq!(plan.packing, Packing::Samples);
        assert!(plan.equalisation.is_some());
        assert_eq!(plan.mode, OutputMode::Converted);
    }

    #[test]
    fn crossfeed_takes_a_stereo_plan_off_the_bit_perfect_path_and_a_mono_one_never() {
        let sink = sink(&[SampleRate::HZ_48000], &[SampleFormat::S24]);
        let config = EngineConfig {
            crossfeed: Crossfeed::Moderate,
            ..EngineConfig::default()
        };
        let stereo = spec(SampleRate::HZ_48000, SampleFormat::S24);
        let mono = StreamSpec::new(SampleRate::HZ_48000, ChannelLayout::Mono, SampleFormat::S24);

        let crossfed = plan(stereo, &sink, &config);
        let mono_sink = named(
            "mono",
            &[SampleRate::HZ_48000],
            &[SampleFormat::S24],
            &[ChannelLayout::Mono],
        );
        let alone = plan(mono, &mono_sink, &config);

        assert_eq!(crossfed.crossfeed, Some(Crossfeed::Moderate));
        assert_eq!(crossfed.mode, OutputMode::Converted);
        assert!(!crossfed.is_transparent());
        assert_eq!(alone.crossfeed, None);
    }

    fn singing_along() -> EngineConfig {
        EngineConfig {
            sing_along: true,
            ..EngineConfig::default()
        }
    }

    fn laid_out(layout: ChannelLayout) -> StreamSpec {
        StreamSpec::new(SampleRate::HZ_48000, layout, SampleFormat::S24)
    }

    fn only(layout: ChannelLayout) -> SinkInfo {
        named(
            THIS_SINK,
            &[SampleRate::HZ_48000],
            &[SampleFormat::S24],
            &[layout],
        )
    }

    #[test]
    fn sing_along_takes_a_stereo_plan_off_the_bit_perfect_path_and_refuses_mono_and_surround() {
        let stereo = laid_out(ChannelLayout::Stereo);
        let mono = laid_out(ChannelLayout::Mono);
        let surround = laid_out(ChannelLayout::Surround51);
        let stereo_sink = only(ChannelLayout::Stereo);

        let sung = plan(stereo, &stereo_sink, &singing_along());
        let plain = plan(stereo, &stereo_sink, &EngineConfig::default());
        let mono_alone = plan(mono, &only(ChannelLayout::Mono), &singing_along());
        let mono_widened = plan(mono, &stereo_sink, &singing_along());
        let surround_folded = plan(surround, &stereo_sink, &singing_along());
        let stereo_spread = plan(stereo, &only(ChannelLayout::Surround51), &singing_along());

        assert!(sung.sing_along);
        assert_eq!(sung.mode, OutputMode::Converted);
        assert!(!sung.is_transparent());
        assert!(!sung.renders_alike(&plain));
        assert!(!sung.same_shape_as(&plain));
        assert_eq!(sing_along_refused_for(stereo, &sung), None);
        assert!(!plain.sing_along);
        assert_eq!(plain.mode, OutputMode::BitPerfect);
        assert_eq!(sing_along_refused_for(stereo, &plain), None);

        for (refused, source, why) in [
            (&mono_alone, mono, SingAlongRefused::MonoSource),
            (&mono_widened, mono, SingAlongRefused::MonoSource),
            (&surround_folded, surround, SingAlongRefused::SurroundSource),
            (&stereo_spread, stereo, SingAlongRefused::OutputNotStereo),
        ] {
            assert!(!refused.sing_along, "{why:?}");
            assert_eq!(sing_along_refused_for(source, refused), Some(why));
        }

        assert_eq!(mono_alone.mode, OutputMode::BitPerfect);
    }

    #[test]
    fn a_stream_that_must_reach_the_device_untouched_holds_the_sing_along_off() {
        let sink = sink(&[SampleRate::HZ_176400], &[SampleFormat::S24]);
        let source = spec(SampleRate::HZ_176400, SampleFormat::S24);
        let config = EngineConfig {
            sing_along: true,
            ..dop_config()
        };

        let untouched = plan_output(packed(source), &sink, &config, AppliedGain::default());

        assert_eq!(untouched.mode, OutputMode::BitPerfect);
        assert!(!untouched.sing_along);
        assert_eq!(
            sing_along_refused_for(source, &untouched),
            Some(SingAlongRefused::ReachesTheDeviceUntouched)
        );
    }

    fn through_the_chain(chain: &mut Chain, input: &[f64]) -> Vec<f64> {
        let mut heard = Vec::new();
        let mut scratch = vec![0.0; BLOCK * 8];

        for block in input.chunks(BLOCK * 2) {
            let counted = chain.process(block, &mut scratch);

            heard.extend_from_slice(&scratch[..counted.frames_out * 2]);
        }
        heard
    }

    fn centred(hz: f64, rate: SampleRate, level: f64) -> Vec<f64> {
        (0..rate.hz() as usize)
            .flat_map(|at| {
                let wave =
                    level * (std::f64::consts::TAU * hz * at as f64 / f64::from(rate.hz())).sin();
                [wave, wave]
            })
            .collect()
    }

    fn settled_level(heard: &[f64]) -> f64 {
        let settled = &heard[heard.len() / 2..];
        let power =
            settled.iter().map(|sample| sample * sample).sum::<f64>() / settled.len() as f64;

        (power * 2.0).sqrt()
    }

    #[test]
    fn a_planned_sing_along_cancels_a_centred_voice_and_keeps_a_centred_bass_through_the_whole_chain()
     {
        let source = StreamSpec::new(
            SampleRate::HZ_44100,
            ChannelLayout::Stereo,
            SampleFormat::F32,
        );
        let sink = sink(&[SampleRate::HZ_48000], &[SampleFormat::F32]);
        let config = singing_along();

        let planned = plan(source, &sink, &config);
        let heard = |input: &[f64]| {
            let mut chain = planned
                .build_chain(source, &config, BLOCK)
                .expect("a chain singing along");

            settled_level(&through_the_chain(&mut chain, input))
        };

        let voice = heard(&centred(1_000.0, source.rate, 0.5));
        let bass = heard(&centred(50.0, source.rate, 0.5));

        assert!(planned.sing_along);
        assert!(planned.resamples());
        assert!(20.0 * (voice / 0.5).log10() < -40.0, "{voice}");
        assert!((20.0 * (bass / 0.5).log10()).abs() < 0.5, "{bass}");
    }

    #[test]
    fn crossfeed_off_leaves_the_plan_the_shape_it_had() {
        let sink = sink(&[SampleRate::HZ_48000], &[SampleFormat::S24]);
        let source = spec(SampleRate::HZ_48000, SampleFormat::S24);

        let plain = plan(source, &sink, &EngineConfig::default());

        assert_eq!(plain.crossfeed, None);
        assert_eq!(plain.mode, OutputMode::BitPerfect);
    }

    #[test]
    fn a_rooms_response_takes_the_plan_off_the_bit_perfect_path_and_into_the_chain() {
        let source = spec(SampleRate::HZ_48000, SampleFormat::S24);
        let sink = sink(&[SampleRate::HZ_48000], &[SampleFormat::S24]);
        let impulse = Arc::new(
            Impulse::new(SampleRate::HZ_48000, vec![vec![1.0, 0.25]]).expect("a response"),
        );
        let config = EngineConfig {
            convolution: Some(Arc::clone(&impulse)),
            ..EngineConfig::default()
        };

        let plan = plan(source, &sink, &config);

        assert_eq!(plan.mode, OutputMode::Converted);
        assert_eq!(plan.convolution, Some(impulse));

        let chain = plan
            .build_chain(source, &config, 1_024)
            .expect("a chain that convolves");

        assert!(
            chain.latency_frames()
                >= resonate_dsp::partition_frames_at(SampleRate::HZ_48000) as f64
        );
    }

    #[test]
    fn a_build_as_it_left_the_workshop_carries_no_equaliser_at_all() {
        let config = EngineConfig::default();

        assert!(!config.equaliser.enabled);
        assert!(!config.equaliser.binds_anything());
        assert_eq!(config.equaliser.for_sink(&this_sink_info()), None);
    }

    #[test]
    fn an_equaliser_that_is_switched_off_leaves_every_plan_the_shape_it_had() {
        let source = spec(SampleRate::HZ_44100, SampleFormat::S24);
        let sinks = [
            sink(&[SampleRate::HZ_44100], &[SampleFormat::S24]),
            sink(&[SampleRate::HZ_48000], &[SampleFormat::S16]),
        ];
        let bound = Equalisation {
            enabled: false,
            bound: [
                (this_sink(), boosting()),
                (NodeName::new(ANOTHER_SINK), boosting()),
            ]
            .into_iter()
            .collect(),
            fallback: Some(boosting()),
        };

        for sink in &sinks {
            let bare = plan_output(
                Decoded::samples(source),
                sink,
                &EngineConfig::default(),
                AppliedGain::default(),
            );
            let with_bindings = plan_output(
                Decoded::samples(source),
                sink,
                &EngineConfig {
                    equaliser: Arc::new(bound.clone()),
                    ..EngineConfig::default()
                },
                AppliedGain::default(),
            );

            assert_eq!(bare, with_bindings);
        }
    }

    #[test]
    fn an_equaliser_switched_on_over_an_empty_profile_is_still_bit_perfect() {
        let source = spec(SampleRate::HZ_44100, SampleFormat::S24);
        let sink = sink(&[SampleRate::HZ_44100], &[SampleFormat::S24]);
        let config = EngineConfig {
            equaliser: Arc::new(switched_on(Equalisation {
                fallback: Some(Arc::new(Profile::flat())),
                ..Equalisation::default()
            })),
            ..EngineConfig::default()
        };

        let plan = plan_output(
            Decoded::samples(source),
            &sink,
            &config,
            AppliedGain::default(),
        );

        assert_eq!(plan.equalisation, None);
        assert_eq!(plan.mode, OutputMode::BitPerfect);
        assert!(plan.is_transparent());
    }

    #[test]
    fn a_profile_is_taken_from_the_device_that_names_one_and_otherwise_from_the_fallback() {
        let source = spec(SampleRate::HZ_44100, SampleFormat::S24);
        let mine = sink(&[SampleRate::HZ_44100], &[SampleFormat::S24]);
        let other = named(
            ANOTHER_SINK,
            &[SampleRate::HZ_44100],
            &[SampleFormat::S24],
            &[ChannelLayout::Stereo],
        );

        let only_mine = EngineConfig {
            equaliser: Arc::new(switched_on(Equalisation {
                bound: [(this_sink(), boosting())].into_iter().collect(),
                ..Equalisation::default()
            })),
            ..EngineConfig::default()
        };
        let plan = |sink: &SinkInfo, config: &EngineConfig| {
            plan_output(
                Decoded::samples(source),
                sink,
                config,
                AppliedGain::default(),
            )
        };

        assert!(plan(&mine, &only_mine).equalisation.is_some());
        assert!(plan(&other, &only_mine).equalisation.is_none());

        let with_fallback = EngineConfig {
            equaliser: Arc::new(switched_on(Equalisation {
                bound: [(this_sink(), boosting())].into_iter().collect(),
                fallback: Some(boosting()),
                ..Equalisation::default()
            })),
            ..EngineConfig::default()
        };

        assert!(plan(&other, &with_fallback).equalisation.is_some());
    }

    #[test]
    fn a_profile_lifting_past_the_bound_is_played_held_to_it() {
        let source = spec(SampleRate::HZ_96000, SampleFormat::S24);
        let sink = sink(&[SampleRate::HZ_96000], &[SampleFormat::S24]);
        let boost = Band::new(
            BandKind::Peaking,
            Frequency::from_hertz(1_000.0).expect("in range"),
            BandGain::from_decibels(40.0).expect("in range"),
            Q::from_units(1.0).expect("in range"),
        );
        let stacked =
            Arc::new(Profile::new(Preamp::NONE, vec![boost; MAX_BANDS]).expect("every band"));
        let config = EngineConfig {
            equaliser: Arc::new(switched_on(Equalisation {
                fallback: Some(Arc::clone(&stacked)),
                ..Equalisation::default()
            })),
            ..EngineConfig::default()
        };

        let plan = plan_output(
            Decoded::samples(source),
            &sink,
            &config,
            AppliedGain::default(),
        );
        let played = plan.equalisation.expect("the equaliser is in force");

        assert!(!stacked.lifts_within_the_bound(SampleRate::HZ_96000));
        assert!(played.lifts_within_the_bound(SampleRate::HZ_96000));
        assert!(played.bands().iter().any(|band| band.on));
    }

    #[test]
    fn editing_a_band_is_not_a_change_of_shape_but_switching_the_equaliser_is() {
        let source = spec(SampleRate::HZ_44100, SampleFormat::S24);
        let sink = sink(&[SampleRate::HZ_44100], &[SampleFormat::S24]);
        let with = |equaliser: Equalisation| EngineConfig {
            equaliser: Arc::new(equaliser),
            ..EngineConfig::default()
        };

        let plan = |config: &EngineConfig| {
            plan_output(
                Decoded::samples(source),
                &sink,
                config,
                AppliedGain::default(),
            )
        };

        let quieter = Arc::new(
            Profile::new(
                Preamp::NONE,
                vec![Band::new(
                    BandKind::Peaking,
                    Frequency::from_hertz(1_000.0).expect("in range"),
                    BandGain::from_decibels(3.0).expect("in range"),
                    Q::from_units(1.0).expect("in range"),
                )],
            )
            .expect("one band"),
        );

        let louder = plan(&with(switched_on(Equalisation {
            fallback: Some(boosting()),
            ..Equalisation::default()
        })));
        let softer = plan(&with(switched_on(Equalisation {
            fallback: Some(quieter),
            ..Equalisation::default()
        })));
        let off = plan(&with(Equalisation::default()));

        assert!(
            louder.same_shape_as(&softer),
            "a band edit reopened the stream"
        );
        assert_ne!(louder.equalisation, softer.equalisation);
        assert!(!louder.same_shape_as(&off));
    }

    #[test]
    fn a_plan_that_says_it_touches_the_signal_builds_a_chain_that_does() {
        let source = spec(SampleRate::HZ_44100, SampleFormat::S24);
        let sinks = [
            sink(&[SampleRate::HZ_44100], &[SampleFormat::S24]),
            sink(&[SampleRate::HZ_48000], &[SampleFormat::S16]),
            sink(&[SampleRate::HZ_44100], &[SampleFormat::S32]),
        ];
        let equalisations = [
            Equalisation::default(),
            switched_on(Equalisation {
                fallback: Some(Arc::new(Profile::flat())),
                ..Equalisation::default()
            }),
            switched_on(Equalisation {
                fallback: Some(boosting()),
                ..Equalisation::default()
            }),
        ];
        let gains = [
            AppliedGain::default(),
            peaking_at(6.0, 1.0),
            peaking_at(6.0, 0.5),
            peaking_at(-6.0, 0.9),
        ];

        for sink in &sinks {
            for equaliser in &equalisations {
                for volume in [Volume::MAX, Volume::new(0.5).expect("half volume")] {
                    for dither in [DitherKind::None, DitherKind::Triangular] {
                        for gain in gains {
                            let config = EngineConfig {
                                volume,
                                dither,
                                replay_gain: ReplayGainMode::Track,
                                equaliser: Arc::new(equaliser.clone()),
                                ..EngineConfig::default()
                            };
                            let plan = plan_output(Decoded::samples(source), sink, &config, gain);

                            let chain = plan
                                .build_chain(source, &config, BLOCK)
                                .expect("every plan the pane can produce builds");

                            assert_eq!(
                                plan.is_transparent(),
                                chain.is_transparent(),
                                "the plan and the chain disagree about whether anything runs \
                                 under {gain:?}"
                            );
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn turning_dop_off_while_it_plays_is_a_change_of_shape() {
        let sink = sink(&[SampleRate::HZ_176400], &[SampleFormat::S24]);
        let source = spec(SampleRate::HZ_176400, SampleFormat::S24);

        let marked = plan_output(packed(source), &sink, &dop_config(), AppliedGain::default());
        let plain = plan_output(
            packed(source),
            &sink,
            &EngineConfig::default(),
            AppliedGain::default(),
        );

        assert!(
            !marked.same_shape_as(&plain),
            "dropping DoP left the stream open and the decoder still marking"
        );
    }

    #[test]
    fn a_bit_perfect_plan_builds_a_chain_with_nothing_in_it() {
        let sink = sink(&[SampleRate::HZ_96000], &[SampleFormat::S24]);
        let source = spec(SampleRate::HZ_96000, SampleFormat::S24);
        let config = EngineConfig::default();

        let chain = plan(source, &sink, &config)
            .build_chain(source, &config, BLOCK)
            .expect("a transparent chain always builds");

        assert!(chain.is_transparent());
    }

    #[test]
    fn every_plan_this_crate_can_produce_builds_a_chain() {
        let sinks = [
            sink(&[SampleRate::HZ_44100], &[SampleFormat::S16]),
            sink(&[SampleRate::HZ_48000], &[SampleFormat::S32]),
            sink(&[SampleRate::HZ_96000], &[SampleFormat::S24]),
            sink(
                &[SampleRate::HZ_44100, SampleRate::HZ_192000],
                &[SampleFormat::F32],
            ),
        ];
        let sources = [
            spec(SampleRate::HZ_44100, SampleFormat::S16),
            spec(SampleRate::HZ_48000, SampleFormat::S24),
            spec(SampleRate::HZ_88200, SampleFormat::S32),
            spec(SampleRate::HZ_192000, SampleFormat::F32),
        ];
        let configs = [EngineConfig::default(), half_volume()];

        for sink in &sinks {
            for source in sources {
                for config in &configs {
                    let plan = plan_output(
                        Decoded::samples(source),
                        sink,
                        config,
                        AppliedGain::default(),
                    );

                    assert!(
                        plan.build_chain(source, config, BLOCK).is_ok(),
                        "{source} -> {stream} did not build",
                        stream = plan.stream
                    );
                }
            }
        }
    }

    #[test]
    fn plans_that_differ_only_in_amplitude_share_a_shape() {
        let sink = sink(&[SampleRate::HZ_44100], &[SampleFormat::S16]);
        let source = spec(SampleRate::HZ_44100, SampleFormat::S16);

        let quiet = plan(source, &sink, &half_volume());
        let quieter = plan(
            source,
            &sink,
            &EngineConfig {
                volume: Volume::new(0.25).expect("in range"),
                ..EngineConfig::default()
            },
        );
        let unity = plan(source, &sink, &EngineConfig::default());

        assert!(quiet.same_shape_as(&quieter));
        assert!(!quiet.same_shape_as(&unity));
    }

    fn equalising() -> EngineConfig {
        EngineConfig {
            equaliser: Arc::new(switched_on(Equalisation {
                fallback: Some(boosting()),
                ..Equalisation::default()
            })),
            ..EngineConfig::default()
        }
    }

    #[test]
    fn every_converting_plan_carries_a_gain_stage_so_the_volume_never_changes_its_shape() {
        let surround = StreamSpec::new(
            SampleRate::HZ_48000,
            ChannelLayout::Surround51,
            SampleFormat::S32,
        );
        let converting = [
            (
                spec(SampleRate::HZ_44100, SampleFormat::S16),
                sink(&[SampleRate::HZ_48000], &[SampleFormat::S32]),
                EngineConfig::default(),
            ),
            (
                surround,
                sink(&[SampleRate::HZ_48000], &[SampleFormat::S32]),
                EngineConfig::default(),
            ),
            (
                spec(SampleRate::HZ_44100, SampleFormat::S16),
                sink(&[SampleRate::HZ_44100], &[SampleFormat::S16]),
                equalising(),
            ),
        ];

        for (source, sink, config) in converting {
            let full = plan(source, &sink, &config);
            let halved = plan(
                source,
                &sink,
                &EngineConfig {
                    volume: Volume::new(0.5).expect("in range"),
                    ..config
                },
            );

            let carried = full
                .gain
                .expect("a converting plan at full volume left its gain stage out");

            assert_eq!(carried.volume, Volume::MAX);
            assert!(!carried.replay_gain.adjusts());
            assert_eq!(full.mode, OutputMode::Converted);
            assert!(
                full.same_shape_as(&halved),
                "moving the volume off full changed the shape of {source} -> {stream}",
                stream = full.stream
            );
        }
    }

    #[test]
    fn a_plan_becomes_another_on_its_own_stream_only_where_no_resampler_holds_history() {
        let exact = sink(&[SampleRate::HZ_44100], &[SampleFormat::S16]);
        let slower = sink(&[SampleRate::HZ_48000], &[SampleFormat::S16]);
        let stereo = sink(&[SampleRate::HZ_48000], &[SampleFormat::S32]);
        let cd = spec(SampleRate::HZ_44100, SampleFormat::S16);
        let studio = spec(SampleRate::HZ_44100, SampleFormat::S24);
        let surround = StreamSpec::new(
            SampleRate::HZ_48000,
            ChannelLayout::Surround51,
            SampleFormat::S32,
        );
        let plain = EngineConfig::default();
        let quiet = half_volume();
        let equalised = equalising();

        let reshaped = [
            ("full to half volume", cd, &exact, &plain, &quiet),
            ("switching the equaliser on", cd, &exact, &plain, &equalised),
            (
                "switching the equaliser off",
                cd,
                &exact,
                &equalised,
                &plain,
            ),
            ("a narrowing turned down", studio, &exact, &plain, &quiet),
            ("a downmix equalised", surround, &stereo, &plain, &equalised),
        ];

        for (what, source, sink, from, to) in reshaped {
            let running = plan(source, sink, from);
            let wanted = plan(source, sink, to);

            assert!(
                !running.same_shape_as(&wanted),
                "{what} was a retune, so it proved nothing about a reshape"
            );
            assert!(
                running.becomes_on_the_same_stream(&wanted),
                "{what} reopened a stream it could have kept"
            );
        }

        let resampled = plan(cd, &slower, &plain);
        let resampled_and_equalised = plan(cd, &slower, &equalised);

        assert!(
            resampled.carries_the_front_into(&resampled_and_equalised),
            "an equaliser switched on under a resampler reopened a stream whose resampler it could carry"
        );
        assert!(
            !plan(cd, &exact, &plain).carries_the_front_into(&plan(cd, &exact, &equalised)),
            "a chain with no resampler claimed a front to carry"
        );

        let renegotiated = plan_for(
            Decoded::samples(cd),
            &this_sink_info(),
            spec(SampleRate::HZ_44100, SampleFormat::S32),
            &plain,
            AppliedGain::default(),
            Attenuator::Stream,
        );

        assert!(!plan(cd, &exact, &plain).becomes_on_the_same_stream(&renegotiated));

        let carrier = spec(SampleRate::HZ_176400, SampleFormat::S24);
        let takes_the_carrier = sink(&[SampleRate::HZ_176400], &[SampleFormat::S24]);

        let marked = plan_output(
            packed(carrier),
            &takes_the_carrier,
            &dop_config(),
            AppliedGain::default(),
        );
        let decimated = plan_output(
            packed(carrier),
            &takes_the_carrier,
            &plain,
            AppliedGain::default(),
        );

        assert!(!marked.becomes_on_the_same_stream(&decimated));
    }

    #[test]
    fn neutral_balance_swap_and_polarity_leave_a_plan_untouched_and_each_alone_converts_it_and_holds_dop_off()
     {
        let stereo_dac = sink(&[SampleRate::HZ_44100], &[SampleFormat::S16]);
        let cd = spec(SampleRate::HZ_44100, SampleFormat::S16);

        let neutral = plan(cd, &stereo_dac, &EngineConfig::default());

        assert_eq!(neutral.mode, OutputMode::BitPerfect);
        assert!(neutral.is_transparent());
        assert_eq!(neutral.balance, None);

        let carrier = spec(SampleRate::HZ_176400, SampleFormat::S24);
        let dop_dac = sink(&[SampleRate::HZ_176400], &[SampleFormat::S24]);

        let dop_neutral = plan_output(
            packed(carrier),
            &dop_dac,
            &dop_config(),
            AppliedGain::default(),
        );

        assert!(matches!(dop_neutral.packing, Packing::DopMarked(_)));
        assert_eq!(dop_neutral.mode, OutputMode::BitPerfect);

        let variants = [
            EngineConfig {
                balance: Balance::clamped(-25),
                ..EngineConfig::default()
            },
            EngineConfig {
                channel_swap: ChannelSwap::Swapped,
                ..EngineConfig::default()
            },
            EngineConfig {
                polarity: Polarity::InvertLeft,
                ..EngineConfig::default()
            },
            EngineConfig {
                polarity: Polarity::InvertRight,
                ..EngineConfig::default()
            },
            EngineConfig {
                polarity: Polarity::InvertBoth,
                ..EngineConfig::default()
            },
        ];

        for variant in variants {
            let pcm_plan = plan(cd, &stereo_dac, &variant);
            let dop_plan = plan_output(
                packed(carrier),
                &dop_dac,
                &EngineConfig {
                    dop: true,
                    ..variant.clone()
                },
                AppliedGain::default(),
            );

            assert_eq!(pcm_plan.mode, OutputMode::Converted);
            assert!(!pcm_plan.is_transparent());
            assert!(pcm_plan.balance.is_some());
            assert_eq!(dop_plan.packing, Packing::Samples);
            assert_eq!(dop_plan.mode, OutputMode::Converted);
            assert!(dop_plan.balance.is_some());
        }
    }

    #[test]
    fn balance_swap_and_polarity_do_nothing_on_mono_or_discrete_and_leave_their_plans_untouched() {
        let active = EngineConfig {
            balance: Balance::LEFT,
            channel_swap: ChannelSwap::Swapped,
            polarity: Polarity::InvertBoth,
            ..EngineConfig::default()
        };
        let discrete =
            ChannelLayout::Discrete(resonate_core::ChannelCount::new(3).expect("3 is in range"));

        for layout in [ChannelLayout::Mono, discrete] {
            let device = taking(&[SampleRate::HZ_44100], &[SampleFormat::S16], &[layout]);
            let source = StreamSpec::new(SampleRate::HZ_44100, layout, SampleFormat::S16);

            let planned = plan(source, &device, &active);

            assert_eq!(planned.mode, OutputMode::BitPerfect);
            assert!(planned.is_transparent());
            assert_eq!(planned.balance, None);
        }
    }
}
