use std::{
    mem,
    sync::{Arc, Weak, atomic::AtomicBool},
    time::Duration,
};

use crossbeam_channel::{Receiver, Sender, unbounded};
use parking_lot::{Condvar, Mutex, RwLock};
use resonate_audio::{Moment, NodeName, SinkId, SinkInfo, StreamVolume, Words};
use resonate_codec::{BoxLayout, MediaInfo, PacketSpan, StreamProfile};
use resonate_core::{
    AppliedGain, Balance, ChannelFold, ChannelSwap, FrameSpan, Frames, MediaLocation,
    PlaybackSpeed, Polarity, QueueStamp, SampleRate, Speed, StreamSpec, TrackId, Volume,
};

use crate::{
    Asleep, BluetoothWake, CommandKind, Crossfeed, DitherKind, EngineConfig, Equalisation, Error,
    FilterPhase, GainKind, HeardAt, HeardClock, Levelling, Loop, NoiseShaping, OutputMode,
    PreviousRestarts, Quality, Queued, RepeatMode, ReplayGainMode, Restoration, SingAlongRefused,
    SkipUnderRepeat, SmartShuffle, Stages, Stepping, Tapped,
};

const RUNS_ON_AT_MOST: Duration = Duration::from_secs(2);

#[derive(Clone, Copy, Debug, Default, Hash, PartialEq, Eq)]
pub enum PlaybackState {
    #[default]
    Idle,
    Buffering,
    Playing,
    Paused,
    Stopped,
}

#[derive(Clone, Copy, Debug, Default, Hash, PartialEq, Eq)]
pub enum TransportState {
    #[default]
    Idle,
    Loading,
    Playing,
    Paused,
    Draining,
    Stopped,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TrackState {
    pub id: TrackId,
    pub source: StreamSpec,
    pub position: Frames,
    pub duration: Option<Frames>,
    pub looped: Option<Loop>,
}

#[derive(Clone, Copy, Debug, Default, Hash, PartialEq, Eq)]
pub struct Seeks(u64);

impl Seeks {
    pub const fn stepped(self) -> Self {
        Self(self.0.wrapping_add(1))
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct OutputStatus {
    pub sink: SinkId,
    pub negotiated: StreamSpec,
    pub words: Option<Words>,
    pub mode: OutputMode,
    pub stages: Stages,
    pub graph_rate: Option<SampleRate>,
    pub latency: Frames,
    pub underruns: u64,
    pub went_without: Frames,
    pub overs: u64,
    pub device_turned: bool,
    pub device_muted: bool,
    pub stream_volume: StreamVolume,
    pub holds_seconds_downstream: bool,
}

impl OutputStatus {
    pub fn converted_by_the_graph(&self) -> bool {
        self.graph_rate
            .is_some_and(|graph| graph != self.negotiated.rate)
    }

    pub fn scaled_by_the_stream(&self) -> bool {
        self.stream_volume != StreamVolume::Unity
    }

    pub(crate) fn hears(&mut self, planned: OutputMode) {
        self.mode = match self.converted_by_the_graph() || self.scaled_by_the_stream() {
            true => OutputMode::Converted,
            false => planned,
        };
    }
}

#[derive(Clone, Copy, Debug, Default, Hash, PartialEq, Eq)]
pub struct SpeedState {
    pub chosen: PlaybackSpeed,
    pub heard: Speed,
    pub held: bool,
}

#[derive(Clone, Copy, Debug, Default, Hash, PartialEq, Eq)]
pub struct SingAlongState {
    pub chosen: bool,
    pub heard: bool,
    pub refused: Option<SingAlongRefused>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct PlayerState {
    pub playback: PlaybackState,
    pub current: Option<TrackState>,
    pub volume: Volume,
    pub speed: SpeedState,
    pub sing_along: SingAlongState,
    pub repeat: RepeatMode,
    pub skip_under_repeat: SkipUnderRepeat,
    pub previous_restarts: PreviousRestarts,
    pub shuffle: bool,
    pub smart_shuffle: SmartShuffle,
    pub queue_position: Option<usize>,
    pub loaded_position: Option<usize>,
    pub queue_len: usize,
    pub queue_stamp: QueueStamp,
    pub seeks: Seeks,
    pub sleeping: Option<Asleep>,
    pub output: Option<OutputStatus>,
}

impl PlayerState {
    pub(crate) fn replaced_by(&mut self, now: Self) -> Replaced {
        let mut was = mem::replace(self, now);

        let playback = was.playback;

        if let (Some(track), Some(now)) = (was.current.as_mut(), self.current) {
            track.position = now.position;
        }

        if let (Some(output), Some(now)) = (was.output.as_mut(), self.output) {
            output.latency = now.latency;
        }

        if let (Some(asleep), Some(now)) = (was.sleeping.as_mut(), self.sleeping) {
            asleep.left = now.left;
        }

        Replaced {
            playback,
            only_the_clock_moved: was == *self,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Replaced {
    pub(crate) playback: PlaybackState,
    pub(crate) only_the_clock_moved: bool,
}

impl Default for PlayerState {
    fn default() -> Self {
        Self {
            playback: PlaybackState::Idle,
            current: None,
            volume: Volume::MAX,
            speed: SpeedState::default(),
            sing_along: SingAlongState::default(),
            repeat: RepeatMode::Off,
            skip_under_repeat: SkipUnderRepeat::default(),
            previous_restarts: PreviousRestarts::default(),
            shuffle: false,
            smart_shuffle: SmartShuffle::default(),
            queue_position: None,
            loaded_position: None,
            queue_len: 0,
            queue_stamp: QueueStamp::default(),
            seeks: Seeks::default(),
            sleeping: None,
            output: None,
        }
    }
}

impl PlayerState {
    pub(crate) fn opened_under(config: &EngineConfig) -> Self {
        Self {
            volume: config.volume,
            speed: SpeedState {
                chosen: config.speed,
                heard: config.speed_in_force().speed,
                held: config.speed_held,
            },
            sing_along: SingAlongState {
                chosen: config.sing_along,
                ..SingAlongState::default()
            },
            skip_under_repeat: config.skip_under_repeat,
            previous_restarts: config.previous_restarts,
            smart_shuffle: config.smart_shuffle,
            ..Self::default()
        }
    }

    pub(crate) fn run_on(mut self, heard: Option<HeardAt>, now: Moment) -> Self {
        if self.playback != PlaybackState::Playing {
            return self;
        }

        let (Some(track), Some(heard)) = (self.current.as_mut(), heard) else {
            return self;
        };

        if track.looped.is_some() || track.source.rate != heard.rate {
            return self;
        }

        let sounding = Frames(heard.frame_at(now).max(0.0) as u64);
        let furthest = track
            .position
            .saturating_add(Frames::from_duration(RUNS_ON_AT_MOST, heard.rate));

        if (track.position..=furthest).contains(&sounding) {
            track.position = track
                .duration
                .map_or(sounding, |whole| sounding.min(whole.max(track.position)));
        }
        self
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OutputSettings {
    pub sink: Option<NodeName>,
    pub quality: Quality,
    pub filter_phase: FilterPhase,
    pub true_peak: bool,
    pub restoration: Restoration,
    pub crossfeed: Crossfeed,
    pub channel_fold: ChannelFold,
    pub balance: Balance,
    pub channel_swap: ChannelSwap,
    pub polarity: Polarity,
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
    pub buffer: Duration,
    pub equaliser: Arc<Equalisation>,
}

impl OutputSettings {
    pub fn of(config: &EngineConfig) -> Self {
        Self {
            sink: config.sink.clone(),
            quality: config.quality,
            filter_phase: config.filter_phase,
            true_peak: config.true_peak,
            restoration: config.restoration,
            crossfeed: config.crossfeed,
            channel_fold: config.channel_fold,
            balance: config.balance,
            channel_swap: config.channel_swap,
            polarity: config.polarity,
            dither: config.dither,
            noise_shaping: config.noise_shaping,
            replay_gain: config.replay_gain,
            levelling: config.levelling,
            prefer_bit_perfect: config.prefer_bit_perfect,
            dop: config.dop,
            dsd_like_pcm: config.dsd_like_pcm,
            device_volume: config.device_volume,
            force_graph_rate: config.force_graph_rate,
            bluetooth: config.bluetooth,
            buffer: config.buffer,
            equaliser: Arc::clone(&config.equaliser),
        }
    }

    pub fn applied_to(&self, config: EngineConfig) -> EngineConfig {
        EngineConfig {
            sink: self.sink.clone(),
            quality: self.quality,
            filter_phase: self.filter_phase,
            true_peak: self.true_peak,
            restoration: self.restoration,
            crossfeed: self.crossfeed,
            channel_fold: self.channel_fold,
            balance: self.balance,
            channel_swap: self.channel_swap,
            polarity: self.polarity,
            dither: self.dither,
            noise_shaping: self.noise_shaping,
            replay_gain: self.replay_gain,
            levelling: self.levelling,
            prefer_bit_perfect: self.prefer_bit_perfect,
            dop: self.dop,
            dsd_like_pcm: self.dsd_like_pcm,
            device_volume: self.device_volume,
            force_graph_rate: self.force_graph_rate,
            bluetooth: self.bluetooth,
            buffer: self.buffer,
            equaliser: Arc::clone(&self.equaliser),
            ..config
        }
    }

    pub fn already_says(&self, config: &EngineConfig) -> bool {
        self.sink == config.sink
            && self.quality == config.quality
            && self.filter_phase == config.filter_phase
            && self.true_peak == config.true_peak
            && self.restoration == config.restoration
            && self.crossfeed == config.crossfeed
            && self.channel_fold == config.channel_fold
            && self.balance == config.balance
            && self.channel_swap == config.channel_swap
            && self.polarity == config.polarity
            && self.dither == config.dither
            && self.noise_shaping == config.noise_shaping
            && self.replay_gain == config.replay_gain
            && self.levelling == config.levelling
            && self.prefer_bit_perfect == config.prefer_bit_perfect
            && self.dop == config.dop
            && self.dsd_like_pcm == config.dsd_like_pcm
            && self.device_volume == config.device_volume
            && self.force_graph_rate == config.force_graph_rate
            && self.bluetooth == config.bluetooth
            && self.buffer == config.buffer
            && self.equaliser == config.equaliser
    }
}

impl Default for OutputSettings {
    fn default() -> Self {
        Self::of(&EngineConfig::default())
    }
}

#[derive(Clone, Default)]
pub struct Published {
    pub state: Arc<RwLock<PlayerState>>,
    pub settings: Arc<RwLock<Arc<OutputSettings>>>,
    pub digest: Arc<RwLock<Option<Arc<StreamDigest>>>>,
    pub queue: Arc<RwLock<Queued>>,
    pub sinks: Arc<RwLock<Arc<[SinkInfo]>>>,
    pub tap: Arc<RwLock<Tapped>>,
    pub listening: Arc<AtomicBool>,
    pub first_survey: Arc<FirstSurvey>,
    pub heard: HeardClock,
    pub stepping: Arc<RwLock<Stepping>>,
    pub moves: Arc<MovesTold>,
    pub stirs: Arc<Stirs>,
}

pub type Stirred = dyn Fn() + Send + Sync;

#[derive(Default)]
pub struct Stirs {
    watching: Mutex<Vec<Weak<Stirred>>>,
}

impl Stirs {
    pub(crate) fn told_to(&self, watcher: &Arc<Stirred>) {
        self.watching.lock().push(Arc::downgrade(watcher));
    }

    pub(crate) fn tell(&self) {
        let mut standing = Vec::new();

        self.watching.lock().retain(|watcher| {
            let watcher = watcher.upgrade();
            let stands = watcher.is_some();

            standing.extend(watcher);
            stands
        });

        for stirred in standing {
            stirred();
        }
    }
}

#[derive(Clone, Debug)]
pub(crate) struct Relocated {
    pub(crate) moved: Arc<[(MediaLocation, MediaLocation)]>,
    pub(crate) rows: Arc<[(QueueStamp, QueueStamp)]>,
}

#[derive(Default)]
pub struct MovesTold {
    watching: Mutex<Vec<Sender<Relocated>>>,
}

impl MovesTold {
    pub(crate) fn watched(&self) -> Receiver<Relocated> {
        let (told, watched) = unbounded();

        self.watching.lock().push(told);
        watched
    }

    pub(crate) fn tell(&self, relocated: &Relocated) {
        self.watching
            .lock()
            .retain(|told| told.send(relocated.clone()).is_ok());
    }
}

#[derive(Default)]
pub struct FirstSurvey {
    answered: Mutex<bool>,
    landed: Condvar,
}

impl FirstSurvey {
    pub(crate) fn answered(&self) {
        *self.answered.lock() = true;
        self.landed.notify_all();
    }

    pub fn waited_for(&self, within: Duration) -> bool {
        let mut answered = self.answered.lock();
        let _ = self
            .landed
            .wait_while_for(&mut answered, |answered| !*answered, within);
        *answered
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct StreamDigest {
    pub track: TrackId,
    pub location: MediaLocation,
    pub span: Option<FrameSpan>,
    pub info: Arc<MediaInfo>,
    pub layout: Option<Arc<BoxLayout>>,
    pub replay_gain_mode: ReplayGainMode,
    pub replay_gain: AppliedGain,
    pub replay_gain_from: Option<GainKind>,
    pub profiled_from: Frames,
    pub decoded: Frames,
    pub packet: Option<PacketSpan>,
    pub profile: Option<StreamProfile>,
}

impl StreamDigest {
    pub fn only_grew_from(&self, earlier: &Self) -> bool {
        let same_layout = match (&self.layout, &earlier.layout) {
            (Some(now), Some(then)) => Arc::ptr_eq(now, then),
            (None, None) => true,
            (Some(_), None) | (None, Some(_)) => false,
        };

        self.track == earlier.track
            && self.location == earlier.location
            && self.span == earlier.span
            && Arc::ptr_eq(&self.info, &earlier.info)
            && same_layout
            && self.replay_gain_mode == earlier.replay_gain_mode
            && self.replay_gain == earlier.replay_gain
            && self.replay_gain_from == earlier.replay_gain_from
            && self.profiled_from == earlier.profiled_from
    }
}

#[derive(Debug)]
pub enum Event {
    TrackStarted(TrackId),
    TrackFinished(TrackId),
    PlaybackChanged(PlaybackState),
    QueueFinished,
    OutputChanged(OutputStatus),
    Underrun { missing: Frames },
    Failed { track: TrackId, error: Error },
    Waiting { track: TrackId, error: Error },
    CommandFailed { command: CommandKind, error: Error },
}

#[cfg(test)]
mod tests {
    use resonate_audio::NodeName;
    use resonate_core::{
        ChannelLayout, SampleFormat, Trim,
        eq::{Band, BandGain, BandKind, Frequency, Preamp, Profile, Q},
    };
    use resonate_dsp::Quality;

    use super::*;

    fn playing_at(position: u64) -> PlayerState {
        PlayerState {
            playback: PlaybackState::Playing,
            current: Some(TrackState {
                id: TrackId::new(1).expect("a non-zero track id"),
                source: StreamSpec::new(
                    SampleRate::HZ_48000,
                    ChannelLayout::Stereo,
                    SampleFormat::S16,
                ),
                position: Frames(position),
                duration: Some(Frames(100_000)),
                looped: None,
            }),
            ..PlayerState::default()
        }
    }

    fn heard_from(frame: u64, at: Moment) -> HeardAt {
        HeardAt {
            row: QueueStamp::default(),
            frame: Frames(frame),
            at,
            rate: SampleRate::HZ_48000,
            speed: Speed::NORMAL,
        }
    }

    fn place_of(state: PlayerState) -> Option<Frames> {
        state.current.map(|track| track.position)
    }

    #[test]
    fn a_playing_songs_place_runs_on_from_when_it_was_heard_and_never_past_its_end() {
        let at = Moment::from_nanos(1_000_000_000);
        let later = at.after(Duration::from_millis(500));

        let run_on = playing_at(48_000).run_on(Some(heard_from(48_000, at)), later);
        let ending = playing_at(90_000).run_on(Some(heard_from(90_000, at)), later);

        assert_eq!(place_of(run_on), Some(Frames(72_000)));
        assert_eq!(place_of(ending), Some(Frames(100_000)));
    }

    #[test]
    fn a_place_stays_as_published_where_the_clock_is_another_songs_or_nothing_plays() {
        let at = Moment::from_nanos(1_000_000_000);
        let later = at.after(Duration::from_millis(500));

        let another = playing_at(48_000).run_on(Some(heard_from(9_000_000, at)), later);
        let behind = playing_at(90_000).run_on(Some(heard_from(0, at)), later);
        let unheard = playing_at(48_000).run_on(None, later);
        let paused = PlayerState {
            playback: PlaybackState::Paused,
            ..playing_at(48_000)
        }
        .run_on(Some(heard_from(48_000, at)), later);

        assert_eq!(place_of(another), Some(Frames(48_000)));
        assert_eq!(place_of(behind), Some(Frames(90_000)));
        assert_eq!(place_of(unheard), Some(Frames(48_000)));
        assert_eq!(place_of(paused), Some(Frames(48_000)));
    }

    #[test]
    fn settings_laid_over_a_config_give_back_the_config_they_were_read_from() {
        let config = EngineConfig {
            sink: Some(NodeName::new("a dac")),
            quality: Quality::LowLatency,
            prefer_bit_perfect: false,
            ..EngineConfig::default()
        };

        assert_eq!(
            OutputSettings::of(&config).applied_to(EngineConfig::default()),
            config
        );
    }

    fn every_field_moved(config: &mut EngineConfig) -> Vec<&'static str> {
        let mut moved = Vec::new();

        let mut note = |named, config: &EngineConfig| {
            if !OutputSettings::of(&EngineConfig::default()).already_says(config) {
                moved.push(named);
            }
        };

        config.sink = Some(NodeName::new("a sink of another name"));
        note("sink", config);
        *config = EngineConfig::default();

        config.quality = Quality::LowLatency;
        note("quality", config);
        *config = EngineConfig::default();

        config.filter_phase = FilterPhase::Minimum;
        note("filter_phase", config);
        *config = EngineConfig::default();

        config.true_peak = !EngineConfig::default().true_peak;
        note("true_peak", config);
        *config = EngineConfig::default();

        config.restoration = Restoration::Extend;
        note("restoration", config);
        *config = EngineConfig::default();

        config.crossfeed = Crossfeed::Strong;
        note("crossfeed", config);
        *config = EngineConfig::default();

        config.channel_fold = ChannelFold::Stereo;
        note("channel_fold", config);
        *config = EngineConfig::default();

        config.balance = Balance::clamped(-25);
        note("balance", config);
        *config = EngineConfig::default();

        config.channel_swap = ChannelSwap::Swapped;
        note("channel_swap", config);
        *config = EngineConfig::default();

        config.polarity = Polarity::InvertBoth;
        note("polarity", config);
        *config = EngineConfig::default();

        config.dither = DitherKind::None;
        note("dither", config);
        *config = EngineConfig::default();

        config.noise_shaping = NoiseShaping::None;
        note("noise_shaping", config);
        *config = EngineConfig::default();

        config.replay_gain = ReplayGainMode::Track;
        note("replay_gain", config);
        *config = EngineConfig::default();

        config.levelling = Levelling {
            pre_amp: Trim::from_millibels(300).expect("a trim"),
            ..Levelling::default()
        };
        note("levelling", config);
        *config = EngineConfig::default();

        config.prefer_bit_perfect = !EngineConfig::default().prefer_bit_perfect;
        note("prefer_bit_perfect", config);
        *config = EngineConfig::default();

        config.dop = !EngineConfig::default().dop;
        note("dop", config);
        *config = EngineConfig::default();

        config.dsd_like_pcm = !EngineConfig::default().dsd_like_pcm;
        note("dsd_like_pcm", config);
        *config = EngineConfig::default();

        config.device_volume = !EngineConfig::default().device_volume;
        note("device_volume", config);
        *config = EngineConfig::default();

        config.bluetooth.on = !EngineConfig::default().bluetooth.on;
        note("bluetooth", config);
        *config = EngineConfig::default();

        config.force_graph_rate = !EngineConfig::default().force_graph_rate;
        note("force_graph_rate", config);
        *config = EngineConfig::default();

        config.buffer = EngineConfig::default().buffer + Duration::from_millis(1);
        note("buffer", config);
        *config = EngineConfig::default();

        config.equaliser = Arc::new(Equalisation {
            enabled: true,
            fallback: Some(Arc::new(
                Profile::new(
                    Preamp::NONE,
                    vec![Band::new(
                        BandKind::Peaking,
                        Frequency::from_centihertz(100_000).expect("a valid frequency"),
                        BandGain::from_milli_decibels(300).expect("a valid gain"),
                        Q::BUTTERWORTH,
                    )],
                )
                .expect("a valid profile"),
            )),
            ..Equalisation::default()
        });
        note("equaliser", config);
        *config = EngineConfig::default();

        moved
    }

    #[test]
    fn every_published_setting_is_one_already_says_compares() {
        let mut config = EngineConfig::default();

        assert!(
            OutputSettings::of(&config).already_says(&config),
            "a settings value built from a config must agree with it"
        );

        let moved = every_field_moved(&mut config);

        assert_eq!(
            moved.len(),
            22,
            "a field OutputSettings publishes but already_says does not compare would stop the \
             engine publishing it; noticed {moved:?}"
        );
    }
}
