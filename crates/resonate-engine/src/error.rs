use std::result;

use resonate_core::{Frames, MediaLocation, Span, StreamSpec, TrackId, ZoneId};
use thiserror::Error;

use crate::{CommandKind, TransportState};

#[derive(Debug, Error)]
pub enum Error {
    #[error("decoding track {track} failed")]
    Decode {
        track: TrackId,
        #[source]
        source: resonate_codec::Error,
    },

    #[error("converting track {track} from {source_spec} to {sink_spec} failed")]
    Convert {
        track: TrackId,
        source_spec: StreamSpec,
        sink_spec: StreamSpec,
        #[source]
        source: resonate_dsp::Error,
    },

    #[error(
        "track {track}'s chain hands on blocks of {block} frames, more than its ring of {capacity} can ever hold"
    )]
    BlockOutgrowsTheRing {
        track: TrackId,
        block: usize,
        capacity: usize,
    },

    #[error(transparent)]
    Sink(#[from] resonate_audio::Error),

    #[error("the queue has no row {rows}; it holds {len}")]
    NoSuchRow { rows: Span, len: usize },

    #[error("{named} rows are not a reordering of the {len} the queue holds")]
    NotAnOrder { named: usize, len: usize },

    #[error("the queue was at revision {now} when the edit was made against revision {seen}")]
    QueueChanged { seen: u64, now: u64 },

    #[error("the queue is empty")]
    QueueEmpty,

    #[error("{attempted:?} is not valid while the transport is {state:?}")]
    InvalidTransition {
        state: TransportState,
        attempted: CommandKind,
    },

    #[error("seek to {requested} is past the {duration}-frame duration of track {track}")]
    SeekOutOfRange {
        track: TrackId,
        requested: Frames,
        duration: Frames,
    },

    #[error(
        "a loop from {a} to {b} on track {track} is shorter than the shortest the engine plays"
    )]
    LoopTooShort {
        track: TrackId,
        a: Frames,
        b: Frames,
    },
    #[error("track {track} has no loop to move")]
    NoLoop { track: TrackId },
    #[error(
        "the graph would not settle on a format for track {track}; it answered {negotiated} to a request for {requested} after {attempts} rebuilds"
    )]
    Renegotiation {
        track: TrackId,
        requested: StreamSpec,
        negotiated: StreamSpec,
        attempts: u8,
    },

    #[error("the engine has not answered {command:?} yet")]
    CommandPending { command: CommandKind },

    #[error("the engine thread stopped")]
    EngineStopped,

    #[error("the thread opening track {track} stopped without an answer")]
    OpenerStopped { track: TrackId },

    #[error("the thread decoding track {track} stopped without an answer")]
    DecoderStopped { track: TrackId },

    #[error("zone {by} holds that device bit-perfect")]
    DeviceHeld { by: ZoneId },

    #[error("there is no zone {zone}")]
    NoSuchZone { zone: ZoneId },

    #[error("the first zone is never taken away")]
    FirstZoneStays,

    #[error("every zone number is taken")]
    NoZoneLeft,

    #[error("zone {zone} cannot hand its playback over to itself")]
    HandedToItself { zone: ZoneId },

    #[error("zone {zone} has nothing queued to hand over")]
    NothingToHandOver { zone: ZoneId },

    #[error("zone {zone} did not start playing what was handed over to it")]
    HandoverUnheard { zone: ZoneId },

    #[error("nothing is playing on a stream an audition can splice into")]
    NothingToAudition,

    #[error("the two arms of the audition render alike on the stream open")]
    ArmsAlike,

    #[error("the loudness of the two arms of the audition could not be measured")]
    LevelsUnmeasured,

    #[error("the two arms of the audition are {millibels} millibels apart, past the widest trim")]
    LevelsTooFarApart { millibels: i32 },
}

#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq)]
pub enum Cause {
    Unreadable,
    Unsupported,
    Damaged,
    NoDevice,
    DeviceGone,
    SoundServer,
    DeviceRefused,
    CannotSeek,
    QueueMoved,
    NothingPlaying,
    PlayerStopped,
    HeldByAnotherZone,
    ZoneRefused,
    NotHandedOver,
    NothingToCompare,
    LoopTooShort,
    NoLoop,
}

impl Cause {
    pub const fn of_a_read(read: &resonate_codec::Error) -> Self {
        cause_of_a_read(read)
    }
}

impl Error {
    pub const fn cause(&self) -> Cause {
        match self {
            Self::Decode { source, .. } => cause_of_a_read(source),
            Self::Convert { .. }
            | Self::BlockOutgrowsTheRing { .. }
            | Self::Renegotiation { .. } => Cause::DeviceRefused,
            Self::Sink(sink) => cause_at_the_sink(sink),

            Self::NoSuchRow { .. } | Self::NotAnOrder { .. } | Self::QueueChanged { .. } => {
                Cause::QueueMoved
            }

            Self::QueueEmpty | Self::InvalidTransition { .. } => Cause::NothingPlaying,
            Self::SeekOutOfRange { .. } => Cause::CannotSeek,
            Self::LoopTooShort { .. } => Cause::LoopTooShort,
            Self::NoLoop { .. } => Cause::NoLoop,
            Self::CommandPending { .. } | Self::EngineStopped => Cause::PlayerStopped,
            Self::OpenerStopped { .. } | Self::DecoderStopped { .. } => Cause::Unreadable,
            Self::DeviceHeld { .. } => Cause::HeldByAnotherZone,
            Self::NoSuchZone { .. } | Self::FirstZoneStays | Self::NoZoneLeft => Cause::ZoneRefused,
            Self::NothingToHandOver { .. } => Cause::NothingPlaying,
            Self::HandedToItself { .. } | Self::HandoverUnheard { .. } => Cause::NotHandedOver,
            Self::NothingToAudition => Cause::NothingPlaying,

            Self::ArmsAlike | Self::LevelsUnmeasured | Self::LevelsTooFarApart { .. } => {
                Cause::NothingToCompare
            }
        }
    }

    pub const fn location(&self) -> Option<&MediaLocation> {
        match self {
            Self::Decode { source, .. } => source.location(),
            Self::Convert { .. }
            | Self::BlockOutgrowsTheRing { .. }
            | Self::Sink(_)
            | Self::NoSuchRow { .. }
            | Self::NotAnOrder { .. }
            | Self::QueueChanged { .. }
            | Self::QueueEmpty
            | Self::InvalidTransition { .. }
            | Self::SeekOutOfRange { .. }
            | Self::LoopTooShort { .. }
            | Self::NoLoop { .. }
            | Self::Renegotiation { .. }
            | Self::CommandPending { .. }
            | Self::EngineStopped
            | Self::OpenerStopped { .. }
            | Self::DecoderStopped { .. }
            | Self::DeviceHeld { .. }
            | Self::NoSuchZone { .. }
            | Self::FirstZoneStays
            | Self::NoZoneLeft
            | Self::HandedToItself { .. }
            | Self::NothingToHandOver { .. }
            | Self::HandoverUnheard { .. }
            | Self::NothingToAudition
            | Self::ArmsAlike
            | Self::LevelsUnmeasured
            | Self::LevelsTooFarApart { .. } => None,
        }
    }

    pub const fn track(&self) -> Option<TrackId> {
        match self {
            Self::Decode { track, .. }
            | Self::Convert { track, .. }
            | Self::BlockOutgrowsTheRing { track, .. }
            | Self::SeekOutOfRange { track, .. }
            | Self::Renegotiation { track, .. }
            | Self::OpenerStopped { track }
            | Self::DecoderStopped { track } => Some(*track),
            Self::Sink(_)
            | Self::NoSuchRow { .. }
            | Self::NotAnOrder { .. }
            | Self::QueueChanged { .. }
            | Self::QueueEmpty
            | Self::InvalidTransition { .. }
            | Self::LoopTooShort { .. }
            | Self::NoLoop { .. }
            | Self::CommandPending { .. }
            | Self::EngineStopped
            | Self::DeviceHeld { .. }
            | Self::NoSuchZone { .. }
            | Self::FirstZoneStays
            | Self::NoZoneLeft
            | Self::HandedToItself { .. }
            | Self::NothingToHandOver { .. }
            | Self::HandoverUnheard { .. }
            | Self::NothingToAudition
            | Self::ArmsAlike
            | Self::LevelsUnmeasured
            | Self::LevelsTooFarApart { .. } => None,
        }
    }
}

const fn cause_of_a_read(read: &resonate_codec::Error) -> Cause {
    use resonate_codec::Error as Read;

    match read {
        Read::Io { .. }
        | Read::NoSuchSource { .. }
        | Read::OpenTookTooLong { .. }
        | Read::LocatorNotUsable { .. }
        | Read::NotARegularFile { .. }
        | Read::NoRoomToSpool { .. }
        | Read::Unwritable { .. }
        | Read::Id3ChunkTooLarge { .. }
        | Read::TagWouldLandInside { .. }
        | Read::SheetUnspellable { .. }
        | Read::SheetTrackNotNamedOnce { .. }
        | Read::SheetValueUnwritable { .. } => Cause::Unreadable,
        Read::UnrecognisedContainer { .. }
        | Read::NoAudioTrack { .. }
        | Read::NoDecoder { .. }
        | Read::RateNotRepresentable { .. }
        | Read::LayoutNotRepresentable { .. }
        | Read::TooManyChannels { .. }
        | Read::ChannelMaskNotRepresentable { .. }
        | Read::FormatChanged { .. }
        | Read::DsdCompressed { .. }
        | Read::Sofa { .. } => Cause::Unsupported,
        Read::SeekOutOfRange { .. }
        | Read::NotSeekable { .. }
        | Read::ReadBySeeking { .. }
        | Read::SeekBackwardUnsupported { .. }
        | Read::SeekInvalidTrack { .. } => Cause::CannotSeek,
        Read::TrackPropertyMissing { .. }
        | Read::ResetRequired { .. }
        | Read::Symphonia { .. }
        | Read::DsdChunkMissing { .. }
        | Read::DsdFieldNotUsable { .. }
        | Read::PacketTooLarge { .. }
        | Read::PacketTooLong { .. }
        | Read::FrameCountNotRepresentable { .. }
        | Read::PacketOffsetNotRepresentable { .. }
        | Read::PacketTableCut { .. }
        | Read::PacketUndecodable { .. }
        | Read::SheetTooLarge { .. }
        | Read::TagsUnread { .. }
        | Read::TagsUnwritten { .. }
        | Read::ChangedWhileWritten { .. }
        | Read::HeldOpenElsewhere { .. }
        | Read::WrittenBackPartway { .. }
        | Read::Domain(_) => Cause::Damaged,
    }
}

const fn cause_at_the_sink(sink: &resonate_audio::Error) -> Cause {
    use resonate_audio::Error as Sink;

    match sink {
        Sink::NoSink => Cause::NoDevice,
        Sink::SinkGone { .. } => Cause::DeviceGone,

        Sink::StreamFailed { .. } | Sink::StreamRefused { .. } | Sink::FormatRefused => {
            Cause::DeviceRefused
        }

        Sink::Backend {
            op: resonate_audio::Operation::Format,
            ..
        } => Cause::DeviceRefused,

        Sink::Backend { .. } | Sink::LoopStopped | Sink::Disconnected | Sink::OpenUnanswered => {
            Cause::SoundServer
        }
    }
}

pub type Result<T> = result::Result<T, Error>;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn error_stays_small_enough_for_result_large_err() {
        assert!(size_of::<Error>() <= 128, "{}", size_of::<Error>());
    }
}
