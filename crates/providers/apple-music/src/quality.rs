#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq)]
pub enum AudioFormat {
    Normal,
    Lossless,
    HiRes,
    Dolby,
}

#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq)]
pub enum Codec {
    Flac,
    Alac,
    Aac,
    Ac3,
    Ec3,
    Mp3,
    Pcm,
    Vorbis,
    Opus,
}

impl Codec {
    pub const fn is_lossless(self) -> bool {
        matches!(self, Self::Flac | Self::Alac | Self::Pcm)
    }

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Flac => "flac",
            Self::Alac => "alac",
            Self::Aac => "aac",
            Self::Ac3 => "ac3",
            Self::Ec3 => "ec3",
            Self::Mp3 => "mp3",
            Self::Pcm => "pcm",
            Self::Vorbis => "vorbis",
            Self::Opus => "opus",
        }
    }
}

#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq)]
pub enum SampleKind {
    S16,
    S24,
    S32,
}

impl SampleKind {
    pub const fn bit_depth(self) -> Option<u32> {
        match self {
            Self::S16 => Some(16),
            Self::S24 => Some(24),
            Self::S32 => Some(32),
        }
    }
}

#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq)]
pub enum ChannelLayout {
    Mono,
    Stereo,
}

#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq)]
pub struct SourceQuality {
    pub codec: Codec,
    pub sample_kind: SampleKind,
    pub sample_rate: u32,
    pub channels: ChannelLayout,
    pub bitrate: Option<u32>,
    pub dolby: bool,
}

impl SourceQuality {
    pub const fn new(
        codec: Codec,
        sample_kind: SampleKind,
        sample_rate: u32,
        channels: ChannelLayout,
    ) -> Self {
        Self {
            codec,
            sample_kind,
            sample_rate,
            channels,
            bitrate: None,
            dolby: false,
        }
    }

    pub const fn bit_depth(self) -> Option<u32> {
        self.sample_kind.bit_depth()
    }

    pub const fn is_lossless(self) -> bool {
        self.codec.is_lossless()
    }

    pub const fn is_high_res(self) -> bool {
        self.sample_rate > 48_000
    }
}
