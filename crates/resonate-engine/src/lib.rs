mod albums;
mod audition;
mod catalog;
mod command;
mod engine;
mod error;
mod heard;
mod impulse;
mod kept;
mod lending;
mod lockstep;
mod looping;
mod measure;
mod pipeline;
mod player;
mod queue;
mod ring;
mod seat;
mod seed;
mod setups;
mod shuffling;
mod sleep;
mod stages;
mod state;
mod streaming;
mod surveying;
mod tap;
mod turns;
mod watched;
mod zones;

pub use resonate_analysis::{
    Analysis, AnalysisOp, Applied, BandGains, CUTS_AT_MOST, Cut, Cutoff, ENVELOPE_LANES, Envelope,
    Error as AnalysisError, Examined, FLOOR_DB, Finding, Judgement, KeptAnalyses, Levels,
    LossyGuess, Loudest, Loudness, LoudnessMeter, Ramp, Reach, SPECTROGRAM_ROWS, Spectrogram,
    Spectrum, Stereo, Study, Verdict, WallReading, Watch, Watching, analyse, study,
};
pub use resonate_audio::{
    AudioSource, Backend, CAST_NODES, CardProfile, Cover, CoverImage, CoverKind, DeviceTime,
    Error as SinkError, GraphTime, HardwareVolume, LatencyRequest, Learning, Learnt, MediaRole,
    Moment, NodeName, Opener, Plays, Plugged, ProfileIndex, RENDERER_NODES, Reshaped, Reshaper,
    SinkChange, SinkFormats, SinkId, SinkInfo, SinkPort, SinkResult, SinkStream, SongShown, Stamp,
    StreamClock, StreamCommand, StreamEvent, StreamRequest, StreamState, StreamVolume, Surveyor,
    Trial, TrialVerdict, Unlearnt, Unplayed, Unreshapable, Words,
};
pub use resonate_codec::{
    BitRate, BoxKind, BoxLayout, Codec, Container, CoverArt, Covers, Credits, Drawing, DsdRate,
    Faststart, FormatHint, Hinting, ImageFormat, LISTED_APART_BY, LocalFiles, Media, MediaInfo,
    MediaProvider, MediaStream, PacketSpan, Packing, Percentiles, Raster, Reading, ReplayGain,
    Sources, StreamProfile, TagSet, TopLevelBox, Variability, WINDOW,
};
pub use resonate_core::{
    Balance, ChannelFold, ChannelSwap, KeptZone, Locator, MediaLocation, PlaybackSpeed, Polarity,
    RepeatMode, Resumable, Resumption, SetupName, Setups, SourceId, Span, Speed, SpeedPitch,
    ZoneId, ZoneName,
    eq::{
        Band, BandGain, BandKind, Biquad, Frequency, MAX_BANDS, Preamp, Profile, Q,
        RESPONSE_POINTS, sweep,
    },
};
pub use resonate_dsp::{
    BalanceConfig, Crossfeed, DitherKind, Error as DspError, FilterPhase, Impulse, NoiseShaping,
    Quality, ReplayGainMode, Restoration, SincParams, Speaker, TruePeakMeter, Tuning,
};

#[cfg(any(target_os = "linux", windows, target_os = "macos"))]
pub use crate::player::desktop_backend;
pub use crate::{
    albums::GainKind,
    audition::{Audition, Contest, ContestLevels, Dithering, Lowered, Resampling, levels_of},
    catalog::{ArtRead, TagsRead},
    command::{Command, CommandKind, Landing, Outcome, PreviousRestarts, SkipUnderRepeat},
    error::{Cause, Error, Result},
    heard::{A_SEEK, COUNTS_AS_HEARD, Counting, Listening, Played},
    impulse::{LONGEST_IMPULSE, PairedReadError, binaural_wave, read_binaural_pair, read_impulse},
    kept::{KEPT_EVERY, Keep, Keeping, resumption_of},
    lockstep::{HeardAt, HeardClock, Stepping},
    looping::{
        LOOP_NUDGED_BY, LOOP_SEAM_BLENDED_OVER, Loop, LoopEdit, LoopEnd, Nudged, SHORTEST_LOOP,
    },
    pipeline::{
        BluetoothWake, Decoded, EngineConfig, Equalisation, Levelling, OutputMode, OutputPlan,
        Paced, Remixing, SingAlongRefused, plan_for, plan_output, resolve_replay_gain,
    },
    player::{Player, cuts_to_fit},
    queue::{Placement, QueueItem, QueueRows, Queued, Unclaimed, stamp_of, unclaimed_id},
    ring::{Entering, FADED_OVER, RingConsumer, RingMonitor, RingProducer, RingStamp, ring},
    seat::{Seat, SeatHeard, Sounding, TakenUp},
    setups::{OutputSetups, Processing, Room, Setup},
    shuffling::{Kin, KinSource, Kinship, ShuffleStyle, SmartShuffle},
    sleep::{Asleep, Until},
    stages::{Stage, Stages},
    state::{
        Event, FirstSurvey, MovesTold, OutputSettings, OutputStatus, PlaybackState, PlayerState,
        Published, Seeks, SingAlongState, SpeedState, Stirred, Stirs, StreamDigest, TrackState,
        TransportState,
    },
    tap::{Caught, Tap, Tapped},
    watched::{Sight, Watched},
    zones::{
        HANDED_OVER_WITHIN, Handover, Held, Opening, Opens, Within, Zone, Zones, holds_its_device,
    },
};
pub(crate) use crate::{
    command::{Reply, Request},
    engine::Engine,
    sleep::Sleeping,
};
