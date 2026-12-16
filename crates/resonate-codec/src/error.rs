use std::{fmt, io, result};

use lofty::error::{FileEncodingError, FileParseError};
use resonate_core::{ChannelCount, Frames, MediaLocation, StreamSpec, TextEncoding};
use symphonia::core::{
    codecs::audio::AudioCodecId,
    errors::{self, SeekErrorKind},
};
use thiserror::Error;

use crate::{
    Container,
    dsd::{DsdChunk, DsdField},
    sheet::SheetField,
    sofa::Fault as SofaFault,
};

#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq, PartialOrd, Ord)]
pub struct StreamTrackId(pub u32);

impl fmt::Display for StreamTrackId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.0)
    }
}

#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq)]
pub enum TrackProperty {
    SampleRate,
    ChannelLayout,
}

impl fmt::Display for TrackProperty {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let name = match self {
            Self::SampleRate => "sample rate",
            Self::ChannelLayout => "channel layout",
        };
        f.write_str(name)
    }
}

#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq)]
pub enum CodecOp {
    Probe,
    ReadPacket,
    Decode,
    Seek,
    Reset,
}

#[derive(Debug, Error)]
pub enum Error {
    #[error("cannot read {location}")]
    Io {
        location: MediaLocation,
        #[source]
        source: io::Error,
    },

    #[error("{location} is not a recognised container")]
    UnrecognisedContainer { location: MediaLocation },

    #[error("{location} contains no audio track")]
    NoAudioTrack { location: MediaLocation },

    #[error("{location} declares {channels} channels, more than a WAVE layout can name")]
    TooManyChannels {
        location: MediaLocation,
        channels: u16,
    },

    #[error("{location} declares {channels} channels over a channel mask of {mask:#x}")]
    ChannelMaskNotRepresentable {
        location: MediaLocation,
        channels: u16,
        mask: u32,
    },

    #[error(
        "{location} declares packets of {bytes_per_packet} bytes, more than their bits can be counted in"
    )]
    PacketTooLarge {
        location: MediaLocation,
        bytes_per_packet: u32,
    },

    #[error(
        "{location} declares packets of {frames_per_packet} frames, more than a decoder is sized for"
    )]
    PacketTooLong {
        location: MediaLocation,
        frames_per_packet: u32,
    },

    #[error(
        "{location} declares {packets} packets of {frames_per_packet} frames, more than a frame count holds"
    )]
    FrameCountNotRepresentable {
        location: MediaLocation,
        packets: u64,
        frames_per_packet: u32,
    },

    #[error("{location} lays out {packets} packets further than an offset reaches")]
    PacketOffsetNotRepresentable {
        location: MediaLocation,
        packets: u64,
    },

    #[error("{location} holds a packet at frame {at} that will not decode, {holes} so far")]
    PacketUndecodable {
        location: MediaLocation,
        at: Frames,
        holes: u64,
    },

    #[error("{location} declares {declared} packets in a packet table holding {held}")]
    PacketTableCut {
        location: MediaLocation,
        declared: u64,
        held: u64,
    },

    #[error("{location} track {track} uses codec {codec}, for which no decoder is registered")]
    NoDecoder {
        location: MediaLocation,
        track: StreamTrackId,
        codec: AudioCodecId,
    },

    #[error("{location} track {track} declares no {property}")]
    TrackPropertyMissing {
        location: MediaLocation,
        track: StreamTrackId,
        property: TrackProperty,
    },

    #[error("{location} track {track} declares {rate} Hz")]
    RateNotRepresentable {
        location: MediaLocation,
        track: StreamTrackId,
        rate: u32,
    },

    #[error(
        "{location} track {track} declares {channels} channels in a layout resonate cannot map"
    )]
    LayoutNotRepresentable {
        location: MediaLocation,
        track: StreamTrackId,
        channels: ChannelCount,
    },

    #[error("seek to {requested} is past the track duration of {duration}")]
    SeekOutOfRange { requested: Frames, duration: Frames },

    #[error("{location} is not seekable")]
    NotSeekable { location: MediaLocation },

    #[error("{location} is {container}, which is read by seeking, on a source that cannot seek")]
    ReadBySeeking {
        location: MediaLocation,
        container: Container,
    },

    #[error(
        "{location} cannot be spooled on disc: {needed} bytes would be taken and {room} may be"
    )]
    NoRoomToSpool {
        location: MediaLocation,
        needed: u64,
        room: u64,
    },

    #[error("{location} can only be seeked forward")]
    SeekBackwardUnsupported { location: MediaLocation },

    #[error("{location} names an invalid track for seeking")]
    SeekInvalidTrack { location: MediaLocation },

    #[error("the decoder for {location} must be reset before decoding continues")]
    ResetRequired { location: MediaLocation },

    #[error("{location} turns from {from} to {to} partway through")]
    FormatChanged {
        location: MediaLocation,
        from: StreamSpec,
        to: StreamSpec,
    },

    #[error("{op:?} failed for {location}")]
    Symphonia {
        op: CodecOp,
        location: MediaLocation,
        #[source]
        source: Box<errors::Error>,
    },

    #[error("{location} declares no {chunk} chunk")]
    DsdChunkMissing {
        location: MediaLocation,
        chunk: DsdChunk,
    },

    #[error("{location} declares a {field} of {value}, which resonate cannot read")]
    DsdFieldNotUsable {
        location: MediaLocation,
        field: DsdField,
        value: u64,
    },

    #[error(
        "{location} is compressed with {}, for which there is no decoder",
        String::from_utf8_lossy(compression)
    )]
    DsdCompressed {
        location: MediaLocation,
        compression: [u8; 4],
    },

    #[error("{location} declares more than {limit} bytes of cue sheet")]
    SheetTooLarge { location: MediaLocation, limit: u64 },

    #[error("nothing in this build answers for the source that names {location}")]
    NoSuchSource { location: MediaLocation },

    #[error("the source that names {location} did not answer within {waited:?}")]
    OpenTookTooLong {
        location: MediaLocation,
        waited: std::time::Duration,
    },

    #[error("{location} is addressed in a way its source cannot open")]
    LocatorNotUsable { location: MediaLocation },

    #[error("{location} is no regular file, so its source does not open it")]
    NotARegularFile { location: MediaLocation },

    #[error(
        "{location} is a sheet in {encoding}, which cannot spell what was to be written into it"
    )]
    SheetUnspellable {
        location: MediaLocation,
        encoding: TextEncoding,
    },

    #[error("{location} does not name track {track} exactly once")]
    SheetTrackNotNamedOnce { location: MediaLocation, track: u32 },

    #[error("{location} cannot hold a {field} that runs over more than one line")]
    SheetValueUnwritable {
        location: MediaLocation,
        field: SheetField,
    },

    #[error("{location} is in a format this build does not write tags to")]
    Unwritable { location: MediaLocation },

    #[error(
        "the ID3 tag {location} would hold takes {bytes} bytes, more than the {most} its chunk is read at, so it was not written"
    )]
    Id3ChunkTooLarge {
        location: MediaLocation,
        bytes: u64,
        most: u64,
    },

    #[error(
        "a tag written into {location} would land at byte {at}, inside what its header declares up to byte {held_to}, so it was not written"
    )]
    TagWouldLandInside {
        location: MediaLocation,
        at: u64,
        held_to: u64,
    },

    #[error("the tags in {location} could not be read to be written")]
    TagsUnread {
        location: MediaLocation,
        #[source]
        source: FileParseError,
    },

    #[error("{location} changed while its tags were being written, so they were not")]
    ChangedWhileWritten { location: MediaLocation },

    #[error(
        "{location} has another name and may be open elsewhere, so tags that would move its audio under a reader were not written"
    )]
    HeldOpenElsewhere { location: MediaLocation },

    #[error("{location} was left part rewritten by a tag write; its whole copy is kept at {}", whole.display())]
    WrittenBackPartway {
        location: MediaLocation,
        whole: std::path::PathBuf,
        #[source]
        source: io::Error,
    },

    #[error("the tags in {location} could not be written")]
    TagsUnwritten {
        location: MediaLocation,
        #[source]
        source: FileEncodingError,
    },

    #[error("{location} is not a set of head-related responses this player reads")]
    Sofa {
        location: MediaLocation,
        #[source]
        source: SofaFault,
    },

    #[error(transparent)]
    Domain(#[from] resonate_core::Error),
}

impl Error {
    pub const fn location(&self) -> Option<&MediaLocation> {
        match self {
            Self::Io { location, .. }
            | Self::UnrecognisedContainer { location }
            | Self::NoAudioTrack { location }
            | Self::TooManyChannels { location, .. }
            | Self::ChannelMaskNotRepresentable { location, .. }
            | Self::PacketTooLarge { location, .. }
            | Self::PacketTooLong { location, .. }
            | Self::FrameCountNotRepresentable { location, .. }
            | Self::PacketOffsetNotRepresentable { location, .. }
            | Self::PacketTableCut { location, .. }
            | Self::PacketUndecodable { location, .. }
            | Self::NoDecoder { location, .. }
            | Self::TrackPropertyMissing { location, .. }
            | Self::RateNotRepresentable { location, .. }
            | Self::LayoutNotRepresentable { location, .. }
            | Self::NotSeekable { location }
            | Self::ReadBySeeking { location, .. }
            | Self::NoRoomToSpool { location, .. }
            | Self::SeekBackwardUnsupported { location }
            | Self::SeekInvalidTrack { location }
            | Self::ResetRequired { location }
            | Self::FormatChanged { location, .. }
            | Self::Symphonia { location, .. }
            | Self::DsdChunkMissing { location, .. }
            | Self::DsdFieldNotUsable { location, .. }
            | Self::DsdCompressed { location, .. }
            | Self::SheetTooLarge { location, .. }
            | Self::SheetUnspellable { location, .. }
            | Self::SheetTrackNotNamedOnce { location, .. }
            | Self::SheetValueUnwritable { location, .. }
            | Self::NoSuchSource { location }
            | Self::OpenTookTooLong { location, .. }
            | Self::LocatorNotUsable { location }
            | Self::NotARegularFile { location }
            | Self::Unwritable { location }
            | Self::Id3ChunkTooLarge { location, .. }
            | Self::TagWouldLandInside { location, .. }
            | Self::TagsUnread { location, .. }
            | Self::ChangedWhileWritten { location }
            | Self::HeldOpenElsewhere { location }
            | Self::WrittenBackPartway { location, .. }
            | Self::TagsUnwritten { location, .. }
            | Self::Sofa { location, .. } => Some(location),
            Self::SeekOutOfRange { .. } | Self::Domain(_) => None,
        }
    }

    pub fn is_out_of_reach(&self) -> bool {
        match self {
            Self::Io { source, .. } => !matches!(
                source.kind(),
                io::ErrorKind::UnexpectedEof | io::ErrorKind::InvalidData
            ),
            Self::NoSuchSource { .. } | Self::OpenTookTooLong { .. } => true,
            _ => false,
        }
    }

    pub(crate) fn from_symphonia(
        source: errors::Error,
        op: CodecOp,
        location: &MediaLocation,
    ) -> Self {
        let location = location.clone();
        match source {
            errors::Error::IoError(source) => Self::Io { location, source },
            errors::Error::SeekError(SeekErrorKind::Unseekable) => Self::NotSeekable { location },

            errors::Error::SeekError(SeekErrorKind::ForwardOnly) => {
                Self::SeekBackwardUnsupported { location }
            }

            errors::Error::SeekError(SeekErrorKind::InvalidTrack) => {
                Self::SeekInvalidTrack { location }
            }

            errors::Error::ResetRequired => Self::ResetRequired { location },
            source => Self::Symphonia {
                op,
                location,
                source: Box::new(source),
            },
        }
    }
}

pub type Result<T> = result::Result<T, Error>;

#[cfg(test)]
mod tests {
    use super::*;

    fn located() -> MediaLocation {
        MediaLocation::local("/music/a.flac")
    }

    #[test]
    fn error_stays_small_enough_for_result_large_err() {
        assert!(size_of::<Error>() <= 128, "{}", size_of::<Error>());
    }

    #[test]
    fn seek_failures_are_lifted_out_of_the_catch_all() {
        let lifted = Error::from_symphonia(
            errors::Error::SeekError(SeekErrorKind::Unseekable),
            CodecOp::Seek,
            &located(),
        );

        assert!(matches!(lifted, Error::NotSeekable { .. }));

        let lifted =
            Error::from_symphonia(errors::Error::ResetRequired, CodecOp::Decode, &located());

        assert!(matches!(lifted, Error::ResetRequired { .. }));
    }

    #[test]
    fn io_failures_carry_the_location_and_the_kind() {
        let location = MediaLocation::local("/music/missing.flac");
        let lifted = Error::from_symphonia(
            errors::Error::IoError(io::Error::from(io::ErrorKind::NotFound)),
            CodecOp::Probe,
            &location,
        );
        match lifted {
            Error::Io {
                location: named,
                source,
            } => {
                assert_eq!(named, location);
                assert_eq!(source.kind(), io::ErrorKind::NotFound);
            }

            other => panic!("expected Io, got {other:?}"),
        }
    }

    #[test]
    fn only_unclassifiable_failures_reach_the_residual() {
        let lifted = Error::from_symphonia(
            errors::Error::DecodeError("bad frame header"),
            CodecOp::Decode,
            &located(),
        );

        assert!(matches!(
            lifted,
            Error::Symphonia {
                op: CodecOp::Decode,
                ..
            }
        ));
    }

    #[test]
    fn a_source_nothing_answers_for_names_the_media_it_refused() {
        let location = MediaLocation::new(
            resonate_core::SourceId::new("subsonic").expect("a lowercase name"),
            "track/1",
        );
        let refused = Error::NoSuchSource {
            location: location.clone(),
        };

        assert!(refused.to_string().contains(&location.to_string()));
    }
}
