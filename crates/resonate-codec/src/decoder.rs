use std::{
    fmt,
    io::{self, Read, Seek},
    mem,
    sync::Arc,
};

use resonate_core::{
    AudioBuffer, FrameSpan, Frames, MediaLocation, SampleData, SampleFormat, SampleRate,
    StreamSpec, eq::Frequency,
};
use symphonia::core::{
    audio::{AudioSpec, GenericAudioSlice},
    codecs::audio::{
        AudioCodecParameters, AudioDecoder, AudioDecoderOptions, well_known::CODEC_ID_VORBIS,
    },
    errors::{self, SeekErrorKind},
    formats::{
        FORMAT_ID_NULL, FormatInfo, FormatReader, MediaInfo as ReaderInfo, SeekMode, SeekTo,
        SeekedTo, Track,
    },
    io::{MediaSourceStream, MediaSourceStreamOptions},
    meta::{Metadata, MetadataLog},
    packet::Packet,
    units::{Duration as Ticks, Timestamp},
};

use crate::{
    AudioCodecId, CodecOp, CueFile, Error, FormatId, Result, Speakers, StreamTrackId, TagSet,
    boxes::BoxLayout,
    container::{self, Opened},
    cue,
    dsd::{self, DSD_BLOCK_FRAMES, DopMarker, Packing},
    mpa::{self, Shape},
    source::{FormatHint, Media, Reading as SourceReading, Sources},
    splices::{Edit, Place, Splices},
    spool::Spool,
    stream::PacketSpan,
    timeline::Timeline,
    walked::Walked,
};

const SILENT_PACKETS_BEFORE_REFUSING: u64 = 64;
const SILENCE_HANDED_OUT_AT_ONCE: usize = 8_192;

#[must_use]
#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq)]
pub enum DecodeStatus {
    Decoded,
    EndOfStream,
    Reformatted(StreamSpec),
}

#[derive(Clone, Copy, Debug, Default, Hash, PartialEq, Eq)]
pub enum Container {
    Wave,
    Aiff,
    Caf,
    Mpeg,
    Adts,
    Ogg,
    Flac,
    Dsf,
    Dff,
    IsoMp4,
    Matroska,
    WavPack,
    MonkeysAudio,
    Rf64,
    Wave64,
    #[default]
    Unknown,
}

impl Container {
    pub fn from_id(id: FormatId) -> Self {
        use symphonia::core::formats::well_known::{
            FORMAT_ID_ADTS, FORMAT_ID_AIFF, FORMAT_ID_CAF, FORMAT_ID_FLAC, FORMAT_ID_ISOMP4,
            FORMAT_ID_MKV, FORMAT_ID_MP1, FORMAT_ID_MP2, FORMAT_ID_MP3, FORMAT_ID_OGG,
            FORMAT_ID_WAVE, FORMAT_ID_WAVPACK,
        };

        if id == crate::dsd::DSF_FORMAT_ID {
            return Self::Dsf;
        }

        if id == crate::dsd::DFF_FORMAT_ID {
            return Self::Dff;
        }

        if id == crate::ape::APE_FORMAT_ID {
            return Self::MonkeysAudio;
        }

        if id == crate::wide::RF64_FORMAT_ID {
            return Self::Rf64;
        }

        if id == crate::wide::WAVE64_FORMAT_ID {
            return Self::Wave64;
        }

        match id {
            FORMAT_ID_WAVE => Self::Wave,
            FORMAT_ID_AIFF => Self::Aiff,
            FORMAT_ID_CAF => Self::Caf,
            FORMAT_ID_MP1 | FORMAT_ID_MP2 | FORMAT_ID_MP3 => Self::Mpeg,
            FORMAT_ID_ADTS => Self::Adts,
            FORMAT_ID_OGG => Self::Ogg,
            FORMAT_ID_FLAC => Self::Flac,
            FORMAT_ID_ISOMP4 => Self::IsoMp4,
            FORMAT_ID_MKV => Self::Matroska,
            FORMAT_ID_WAVPACK => Self::WavPack,
            _ => Self::Unknown,
        }
    }

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Wave => "WAVE",
            Self::Aiff => "AIFF",
            Self::Caf => "CAF",
            Self::Mpeg => "MPEG audio",
            Self::Adts => "ADTS",
            Self::Ogg => "Ogg",
            Self::Flac => "FLAC",
            Self::Dsf => "DSF",
            Self::Dff => "DSDIFF",
            Self::IsoMp4 => "ISO-BMFF",
            Self::Matroska => "Matroska",
            Self::WavPack => "WavPack",
            Self::MonkeysAudio => "Monkey's Audio",
            Self::Rf64 => "RF64",
            Self::Wave64 => "Wave64",
            Self::Unknown => "Unknown",
        }
    }
}

impl fmt::Display for Container {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

#[derive(Clone, Copy, Debug, Default, Hash, PartialEq, Eq)]
pub enum Codec {
    Flac,
    Alac,
    Dsd,
    Pcm,
    Aac,
    Mp3,
    Vorbis,
    Opus,
    WavPack,
    WavPackHybrid,
    MonkeysAudio,
    Adpcm,
    #[default]
    Unknown,
}

impl Codec {
    pub const ALL: [Self; 13] = [
        Self::Flac,
        Self::Alac,
        Self::Dsd,
        Self::Pcm,
        Self::Aac,
        Self::Mp3,
        Self::Vorbis,
        Self::Opus,
        Self::WavPack,
        Self::WavPackHybrid,
        Self::MonkeysAudio,
        Self::Adpcm,
        Self::Unknown,
    ];

    pub const fn is_lossless(self) -> bool {
        match self {
            Self::Flac
            | Self::Alac
            | Self::Dsd
            | Self::Pcm
            | Self::WavPack
            | Self::MonkeysAudio => true,
            Self::Aac
            | Self::Mp3
            | Self::Vorbis
            | Self::Opus
            | Self::WavPackHybrid
            | Self::Adpcm
            | Self::Unknown => false,
        }
    }

    pub fn from_id(id: AudioCodecId) -> Self {
        use symphonia::core::codecs::audio::well_known::{
            CODEC_ID_AAC, CODEC_ID_ADPCM_G722, CODEC_ID_ADPCM_G726, CODEC_ID_ADPCM_G726LE,
            CODEC_ID_ADPCM_IMA_QT, CODEC_ID_ADPCM_IMA_WAV, CODEC_ID_ADPCM_MS, CODEC_ID_ALAC,
            CODEC_ID_FLAC, CODEC_ID_MONKEYS_AUDIO, CODEC_ID_MP1, CODEC_ID_MP2, CODEC_ID_MP3,
            CODEC_ID_OPUS, CODEC_ID_PCM_ALAW, CODEC_ID_PCM_F32BE, CODEC_ID_PCM_F32BE_PLANAR,
            CODEC_ID_PCM_F32LE, CODEC_ID_PCM_F32LE_PLANAR, CODEC_ID_PCM_F64BE,
            CODEC_ID_PCM_F64BE_PLANAR, CODEC_ID_PCM_F64LE, CODEC_ID_PCM_F64LE_PLANAR,
            CODEC_ID_PCM_MULAW, CODEC_ID_PCM_S8, CODEC_ID_PCM_S8_PLANAR, CODEC_ID_PCM_S16BE,
            CODEC_ID_PCM_S16BE_PLANAR, CODEC_ID_PCM_S16LE, CODEC_ID_PCM_S16LE_PLANAR,
            CODEC_ID_PCM_S24BE, CODEC_ID_PCM_S24BE_PLANAR, CODEC_ID_PCM_S24LE,
            CODEC_ID_PCM_S24LE_PLANAR, CODEC_ID_PCM_S32BE, CODEC_ID_PCM_S32BE_PLANAR,
            CODEC_ID_PCM_S32LE, CODEC_ID_PCM_S32LE_PLANAR, CODEC_ID_PCM_U8, CODEC_ID_PCM_U8_PLANAR,
            CODEC_ID_PCM_U16BE, CODEC_ID_PCM_U16BE_PLANAR, CODEC_ID_PCM_U16LE,
            CODEC_ID_PCM_U16LE_PLANAR, CODEC_ID_PCM_U24BE, CODEC_ID_PCM_U24BE_PLANAR,
            CODEC_ID_PCM_U24LE, CODEC_ID_PCM_U24LE_PLANAR, CODEC_ID_PCM_U32BE,
            CODEC_ID_PCM_U32BE_PLANAR, CODEC_ID_PCM_U32LE, CODEC_ID_PCM_U32LE_PLANAR,
            CODEC_ID_VORBIS, CODEC_ID_WAVPACK,
        };

        if id == crate::dsd::DSD_CODEC_ID {
            return Self::Dsd;
        }

        if id == crate::wavpack::HYBRID_CODEC_ID {
            return Self::WavPackHybrid;
        }

        match id {
            CODEC_ID_FLAC => Self::Flac,
            CODEC_ID_ALAC => Self::Alac,
            CODEC_ID_AAC => Self::Aac,
            CODEC_ID_MP1 | CODEC_ID_MP2 | CODEC_ID_MP3 => Self::Mp3,
            CODEC_ID_VORBIS => Self::Vorbis,
            CODEC_ID_OPUS => Self::Opus,
            CODEC_ID_WAVPACK => Self::WavPack,
            CODEC_ID_MONKEYS_AUDIO => Self::MonkeysAudio,
            CODEC_ID_PCM_S32LE
            | CODEC_ID_PCM_S32LE_PLANAR
            | CODEC_ID_PCM_S32BE
            | CODEC_ID_PCM_S32BE_PLANAR
            | CODEC_ID_PCM_S24LE
            | CODEC_ID_PCM_S24LE_PLANAR
            | CODEC_ID_PCM_S24BE
            | CODEC_ID_PCM_S24BE_PLANAR
            | CODEC_ID_PCM_S16LE
            | CODEC_ID_PCM_S16LE_PLANAR
            | CODEC_ID_PCM_S16BE
            | CODEC_ID_PCM_S16BE_PLANAR
            | CODEC_ID_PCM_S8
            | CODEC_ID_PCM_S8_PLANAR
            | CODEC_ID_PCM_U32LE
            | CODEC_ID_PCM_U32LE_PLANAR
            | CODEC_ID_PCM_U32BE
            | CODEC_ID_PCM_U32BE_PLANAR
            | CODEC_ID_PCM_U24LE
            | CODEC_ID_PCM_U24LE_PLANAR
            | CODEC_ID_PCM_U24BE
            | CODEC_ID_PCM_U24BE_PLANAR
            | CODEC_ID_PCM_U16LE
            | CODEC_ID_PCM_U16LE_PLANAR
            | CODEC_ID_PCM_U16BE
            | CODEC_ID_PCM_U16BE_PLANAR
            | CODEC_ID_PCM_U8
            | CODEC_ID_PCM_U8_PLANAR
            | CODEC_ID_PCM_F32LE
            | CODEC_ID_PCM_F32LE_PLANAR
            | CODEC_ID_PCM_F32BE
            | CODEC_ID_PCM_F32BE_PLANAR
            | CODEC_ID_PCM_F64LE
            | CODEC_ID_PCM_F64LE_PLANAR
            | CODEC_ID_PCM_F64BE
            | CODEC_ID_PCM_F64BE_PLANAR
            | CODEC_ID_PCM_ALAW
            | CODEC_ID_PCM_MULAW => Self::Pcm,
            CODEC_ID_ADPCM_MS
            | CODEC_ID_ADPCM_IMA_WAV
            | CODEC_ID_ADPCM_IMA_QT
            | CODEC_ID_ADPCM_G722
            | CODEC_ID_ADPCM_G726
            | CODEC_ID_ADPCM_G726LE => Self::Adpcm,
            _ => Self::Unknown,
        }
    }

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Flac => "FLAC",
            Self::Alac => "ALAC",
            Self::Dsd => "DSD",
            Self::Pcm => "PCM",
            Self::Aac => "AAC",
            Self::Mp3 => "MP3",
            Self::Vorbis => "Vorbis",
            Self::Opus => "Opus",
            Self::WavPack => "WavPack",
            Self::WavPackHybrid => "WavPack hybrid",
            Self::MonkeysAudio => "Monkey's Audio",
            Self::Adpcm => "ADPCM",
            Self::Unknown => "Unknown",
        }
    }
}

impl fmt::Display for Codec {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct MediaInfo {
    pub container: FormatId,
    pub codec: AudioCodecId,
    pub spec: StreamSpec,
    pub speakers: Speakers,
    pub duration: Option<Frames>,
    pub whole_file: Option<Frames>,
    pub encoder_delay: u32,
    pub encoder_padding: u32,
    pub playable: Option<FrameSpan>,
    pub splices: Option<Splices>,
    pub bits_per_coded_sample: Option<u8>,
    pub is_seekable: bool,
    pub is_live: bool,
    pub packing: Packing,
    pub tags: TagSet,
    pub cue: Option<CueFile>,
    pub walked: Option<Walked>,
    pub declared_lowpass: Option<Frequency>,
}

impl MediaInfo {
    pub fn priming(&self) -> Frames {
        self.playable.map_or(Frames::ZERO, FrameSpan::start)
    }
}

#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq)]
pub struct Delivery {
    pub format: SampleFormat,
    pub packing: Packing,
}

impl Delivery {
    pub const fn samples(format: SampleFormat) -> Self {
        Self {
            format,
            packing: Packing::Samples,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Holes {
    pub packets: u64,
    pub frames: Frames,
}

impl Holes {
    pub const fn is_none(&self) -> bool {
        self.packets == 0
    }

    fn noted(self, frames: Frames) -> Self {
        Self {
            packets: self.packets.saturating_add(1),
            frames: self.frames.saturating_add(frames),
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Undecodable {
    #[default]
    SilencedUntilNothingSounds,
    Refused,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Changes {
    #[default]
    Refused,
    Followed,
}

#[derive(Clone, Copy, Debug)]
struct Linked {
    index: usize,
    timeline: Timeline,
    rate: SampleRate,
}

impl Linked {
    fn span_of(&self, packet: &Packet, origin: Frames, clock: SampleRate) -> PacketSpan {
        let span = PacketSpan::of(packet, &self.timeline);
        PacketSpan {
            at: origin.saturating_add(span.at.rescaled(self.rate, clock)),
            frames: span.frames.rescaled(self.rate, clock),
            ..span
        }
    }

    fn landing(&self, ts: Timestamp, origin: Frames, target: Frames) -> Landing {
        Landing::InALink {
            origin,
            rate: self.rate,
            at: self.timeline.frames(ts),
            short_of_the_music: self.timeline.short_of_the_music(ts),
            target,
        }
    }
}

static SPENT: FormatInfo = FormatInfo {
    format: FORMAT_ID_NULL,
    short_name: "spent",
    long_name: "a reader given up while another was opened",
};

#[derive(Default)]
struct Spent {
    log: MetadataLog,
    info: ReaderInfo,
}

impl FormatReader for Spent {
    fn format_info(&self) -> &FormatInfo {
        &SPENT
    }

    fn media_info(&self) -> &ReaderInfo {
        &self.info
    }

    fn metadata(&mut self) -> Metadata<'_> {
        self.log.metadata()
    }

    fn seek(&mut self, _: SeekMode, _: SeekTo) -> errors::Result<SeekedTo> {
        Err(errors::Error::SeekError(SeekErrorKind::Unseekable))
    }

    fn tracks(&self) -> &[Track] {
        &[]
    }

    fn next_packet(&mut self) -> errors::Result<Option<Packet>> {
        Ok(None)
    }

    fn into_inner<'s>(self: Box<Self>) -> MediaSourceStream<'s>
    where
        Self: 's,
    {
        MediaSourceStream::new(
            Box::new(io::Cursor::new(Vec::<u8>::new())),
            MediaSourceStreamOptions::default(),
        )
    }
}

struct Coded {
    reader: Box<dyn FormatReader>,
    decoder: Box<dyn AudioDecoder>,
    successor: Option<Box<dyn AudioDecoder>>,
    params: AudioCodecParameters,
    track: StreamTrackId,
    sounding: StreamSpec,
    framing: Option<Shape>,
    linked: Option<Linked>,
    pending: usize,
    consumed: usize,
    unheard: usize,
    unplaced: bool,
    silent: bool,
    holes: Holes,
    sounded: bool,
    last_lasted: Frames,
    undecodable: Undecodable,
    ahead: Option<Packet>,
    trailing: usize,
    first_ts: Option<Timestamp>,
}

impl Coded {
    fn next_packet(&mut self, location: &MediaLocation) -> Result<Option<Packet>> {
        if let Some(packet) = self.ahead.take() {
            return Ok(Some(packet));
        }
        loop {
            match self.reader.next_packet() {
                Ok(Some(packet)) if packet.track_id == self.track.0 => {
                    self.first_ts.get_or_insert(packet.pts);
                    self.place_the_link(&packet);
                    return Ok(Some(packet));
                }

                Ok(Some(_)) => {}
                Ok(None) => return Ok(None),

                Err(errors::Error::IoError(source))
                    if source.kind() == io::ErrorKind::UnexpectedEof =>
                {
                    tracing::debug!("stream ends mid-packet; treating it as the end of the track");
                    return Ok(None);
                }

                Err(errors::Error::ResetRequired) => self.relink(location)?,

                Err(source) => {
                    return Err(Error::from_symphonia(source, CodecOp::ReadPacket, location));
                }
            }
        }
    }

    fn relink(&mut self, location: &MediaLocation) -> Result<()> {
        let (track, params) = container::audio_track(self.reader.as_ref(), location)?;
        let id = StreamTrackId(track.id);

        let spec = container::stream_spec(params, location, id)?;

        self.successor = Some(decoder_for(params, id, location)?);
        self.params = params.clone();
        self.track = id;
        self.framing = None;
        self.unheard = track
            .delay
            .map_or(0, |delay| usize::try_from(delay).unwrap_or(usize::MAX));
        self.linked = Some(Linked {
            index: self.link().saturating_add(1),
            timeline: Timeline::new(track.time_base, Timestamp::ZERO, spec.rate),
            rate: spec.rate,
        });
        self.unplaced = true;
        tracing::debug!(%location, %spec, "a stream chained on to another; its decoder is made afresh");
        Ok(())
    }

    fn place_the_link(&mut self, first: &Packet) {
        if !mem::take(&mut self.unplaced) {
            return;
        }

        if let Some(linked) = &mut self.linked {
            linked.timeline = linked
                .timeline
                .opened_by(first.pts, Frames(self.unheard as u64));
        }
    }

    fn link(&self) -> usize {
        self.linked.map_or(0, |linked| linked.index)
    }

    fn rewind_to_the_head(&mut self, location: &MediaLocation) -> Result<()> {
        let spent = mem::replace(&mut self.reader, Box::new(Spent::default()));

        self.reader = container::reopened(spent, location)?;

        let (track, params) = container::audio_track(self.reader.as_ref(), location)?;
        let id = StreamTrackId(track.id);

        self.decoder = decoder_for(params, id, location)?;
        self.successor = None;
        self.params = params.clone();
        self.track = id;
        self.framing = None;
        self.linked = None;
        self.unplaced = false;
        self.ahead = None;
        Ok(())
    }

    fn walk_to_link(&mut self, index: usize, location: &MediaLocation) -> Result<()> {
        while self.link() < index {
            if self.next_packet(location)?.is_none() {
                break;
            }
        }
        Ok(())
    }

    fn take_on(&mut self, packet: &Packet, location: &MediaLocation) -> Result<()> {
        if let Some(successor) = self.successor.take() {
            self.decoder = successor;
        }

        let Some(shape) = mpa::shape_of(self.params.codec, &packet.data) else {
            return Ok(());
        };

        if self.framing.is_some_and(|seen| seen != shape) {
            tracing::debug!(%location, "an MPEG audio frame changes its rate or channels; its decoder is made afresh");
            self.decoder = decoder_for(&self.params, self.track, location)?;
        }

        self.framing = Some(shape);
        Ok(())
    }

    fn priming_within(&mut self, trimmed: usize, frames: usize) -> usize {
        let unheard = self.unheard.min(frames);

        self.unheard -= unheard;
        trimmed.max(unheard).min(frames)
    }

    fn warm_up(&mut self, location: &MediaLocation) -> Result<Option<Timestamp>> {
        let Some(packet) = self.next_packet(location)? else {
            return Ok(None);
        };
        let link = self.link();

        match self.decoder.decode(&packet) {
            Ok(_) | Err(errors::Error::DecodeError(_)) => {}
            Err(source) => return Err(Error::from_symphonia(source, CodecOp::Decode, location)),
        }

        self.ahead = self.next_packet(location)?;

        Ok(self
            .ahead
            .as_ref()
            .filter(|_| self.link() == link)
            .map(|packet| packet.pts))
    }

    fn is_last(&mut self, location: &MediaLocation) -> bool {
        match self.next_packet(location) {
            Ok(ahead) => {
                self.ahead = ahead;
                self.ahead.is_none()
            }

            Err(source) => {
                tracing::debug!(%source, "a packet read ahead failed; it is read again in turn");
                false
            }
        }
    }
}

enum Held {
    Coded(Box<Coded>),
    Dsd(Box<dsd::Stream>),
}

struct Splicing {
    splices: Splices,
    edit: usize,
    left: Frames,
    music: Frames,
}

impl Splicing {
    fn over(splices: Splices) -> Self {
        Self {
            splices,
            edit: 0,
            left: Frames::ZERO,
            music: Frames::ZERO,
        }
    }

    fn heard(&self) -> Option<Edit> {
        self.splices.edits().get(self.edit).copied()
    }

    fn past_the_last(&self) -> usize {
        self.splices.edits().len()
    }
}

pub struct Decoder {
    location: MediaLocation,
    reading: Held,
    info: MediaInfo,
    timeline: Timeline,
    delivery: Delivery,
    position: Frames,
    origin: Frames,
    limit: Option<Frames>,
    last_packet: Option<PacketSpan>,
    spool: Option<Arc<Spool>>,
    layout: Option<BoxLayout>,
    splicing: Option<Splicing>,
    changes: Changes,
    announced: StreamSpec,
    carried: u64,
    origins: Vec<Frames>,
    in_full: Option<Vec<f64>>,
}

impl Decoder {
    pub fn open(sources: &Sources, location: &MediaLocation) -> Result<(Self, MediaInfo)> {
        if let Some(stood) = Self::stood_in(sources, location, None) {
            return Ok(stood);
        }
        Self::build(container::open_media(sources, location)?, location)
    }

    fn stood_in(
        sources: &Sources,
        location: &MediaLocation,
        span: Option<FrameSpan>,
    ) -> Option<(Self, MediaInfo)> {
        let stood = sources.stood_in(location, span)?;
        let opened = container::open_media(sources, &stood.location)
            .and_then(|opened| Self::build(opened, &stood.location));
        match opened {
            Ok((mut decoder, _)) => {
                stood.told_over(&mut decoder.info);

                let info = decoder.info.clone();
                Some((decoder, info))
            }

            Err(error) => {
                tracing::debug!(%error, %location, "what stands in for a row would not open; decoding the row itself");
                None
            }
        }
    }

    pub fn open_span(
        sources: &Sources,
        location: &MediaLocation,
        span: FrameSpan,
    ) -> Result<(Self, MediaInfo)> {
        if let Some(stood) = Self::stood_in(sources, location, Some(span)) {
            return Ok(stood);
        }

        let (mut decoder, _) = Self::build(container::open_media(sources, location)?, location)?;
        let cut = cue::cut_for(sources, location, &decoder.info);

        let info = decoder.confine(span, cut.as_ref())?;
        Ok((decoder, info))
    }

    pub fn open_reader<R>(reader: R, location: &MediaLocation) -> Result<(Self, MediaInfo)>
    where
        R: Read + Seek + Send + Sync + 'static,
    {
        let media = Media {
            stream: Box::new(SourceReading::new(reader)),
            hint: FormatHint::of(location),
        };
        Self::build(container::open(media, location)?, location)
    }

    #[cfg(test)]
    pub(crate) fn open_reader_span<R>(
        reader: R,
        location: &MediaLocation,
        span: FrameSpan,
    ) -> Result<(Self, MediaInfo)>
    where
        R: Read + Seek + Send + Sync + 'static,
    {
        let (mut decoder, _) = Self::open_reader(reader, location)?;
        let cut = decoder.info.cue.clone();

        let info = decoder.confine(span, cut.as_ref())?;
        Ok((decoder, info))
    }

    fn confine(&mut self, span: FrameSpan, cut: Option<&CueFile>) -> Result<MediaInfo> {
        let held = span.within(self.info.duration.unwrap_or(Frames(u64::MAX)));
        let start = held.start();

        if self.splicing.is_some() {
            self.splice_to(start)?;
        } else if self.info.is_seekable {
            let landed = self.seek_reader(start)?;

            self.land_on(landed, start)?;
        } else if self.position < start {
            self.discard_to(start)?;
        }

        self.origin = start;
        self.limit = held.end();
        self.info.whole_file = self.info.duration;
        self.info.duration = held.frames();

        if let Some(track) = cut.and_then(|cut| cut.cut_at(start, self.info.spec.rate)) {
            self.info.tags = track.titled();
        }
        Ok(self.info.clone())
    }

    fn build(opened: Opened, location: &MediaLocation) -> Result<(Self, MediaInfo)> {
        let info = opened.media_info(location)?;
        let spool = opened.spool();
        let layout = opened.layout();
        let origins = opened
            .chain()
            .as_ref()
            .map(|chain| chain.origins_at(info.spec.rate))
            .unwrap_or_default();

        let (reading, timeline) = match opened {
            Opened::Dsd(held) => {
                let timeline = Timeline::at(info.spec.rate);
                let bytes = dsd::unpacked(held.bytes, &held.layout);
                let stream = dsd::Stream::over(bytes, location.clone(), held.layout, info.packing);
                (Held::Dsd(Box::new(stream)), timeline)
            }

            Opened::Coded(coded) => {
                let (track, params) = container::audio_track(coded.reader.as_ref(), location)?;
                let id = StreamTrackId(track.id);

                let decoder = decoder_for(params, id, location)?;
                let params = params.clone();

                let timeline = container::timeline(track, &info);
                (
                    Held::Coded(Box::new(Coded {
                        reader: coded.reader,
                        decoder,
                        successor: None,
                        params,
                        track: id,
                        sounding: info.spec,
                        framing: None,
                        linked: None,
                        pending: 0,
                        consumed: 0,
                        unheard: 0,
                        unplaced: false,
                        silent: false,
                        holes: Holes::default(),
                        sounded: false,
                        last_lasted: Frames::ZERO,
                        undecodable: Undecodable::default(),
                        ahead: None,
                        trailing: padding_past_an_open_window(&info),
                        first_ts: None,
                    })),
                    timeline,
                )
            }
        };

        let mut decoder = Self {
            location: location.clone(),
            reading,
            delivery: Delivery {
                format: info.spec.format,
                packing: info.packing,
            },
            info: info.clone(),
            timeline,
            position: Frames::ZERO,
            origin: Frames::ZERO,
            limit: None,
            last_packet: None,
            spool,
            layout,
            splicing: None,
            changes: Changes::default(),
            announced: info.spec,
            carried: 0,
            origins,
            in_full: None,
        };

        decoder.open_on_the_music()?;

        Ok((decoder, info))
    }

    fn open_on_the_music(&mut self) -> Result<()> {
        let Some(playable) = self.info.playable else {
            if matches!(self.reading, Held::Dsd(_)) {
                self.limit = self.info.duration;
            }

            return Ok(());
        };

        self.skip(playable.start().get())?;
        self.limit = playable.frames();

        if let Some(splices) = self.info.splices.clone() {
            self.splicing = Some(Splicing::over(splices));
            self.enter(Place {
                edit: 0,
                into: Frames::ZERO,
            })?;
        }
        Ok(())
    }

    pub fn info(&self) -> &MediaInfo {
        &self.info
    }

    pub fn layout(&self) -> Option<&BoxLayout> {
        self.layout.as_ref()
    }

    pub fn settle_the_spool(&mut self) -> Option<&MediaInfo> {
        if !self.spool.as_ref().is_some_and(|spool| spool.is_whole()) {
            return None;
        }

        let media = self.spool.take()?.whole()?;
        match self.settled_over(media) {
            Ok(settled) => {
                *self = settled;
                Some(&self.info)
            }

            Err(error) => {
                tracing::debug!(%error, location = %self.location, "a spooled source would not open whole; it plays on as it arrived");
                None
            }
        }
    }

    fn settled_over(&self, media: Media) -> Result<Self> {
        let (mut settled, whole) =
            Self::build(container::open(media, &self.location)?, &self.location)?;

        settled.deliver(self.delivery);
        settled.changes = self.changes;
        settled.announced = self.announced;
        settled.carried = self.carried;

        let open_ended = self.limit.is_none() && self.origin == Frames::ZERO;
        let mut info = self.info.clone();

        info.is_seekable = whole.is_seekable;

        if open_ended {
            info.duration = whole.duration;
            info.playable = whole.playable;
            info.splices = whole.splices;
        } else {
            settled.limit = self.limit;
        }

        if info.splices.is_none() {
            settled.splicing = None;
        }

        if whole.is_seekable {
            if settled.splicing.is_some() {
                settled.splice_to(self.position)?;
            } else {
                let landed = settled.seek_reader(self.position)?;

                settled.land_on(landed, self.position)?;
            }
        }

        settled.origin = self.origin;
        settled.info = info;
        Ok(settled)
    }

    pub fn position(&self) -> Frames {
        self.position.saturating_sub(self.origin)
    }

    fn remaining(&self) -> Option<u64> {
        self.limit
            .map(|limit| limit.get().saturating_sub(self.position.get()))
    }

    pub const fn timeline(&self) -> Timeline {
        self.timeline
    }

    pub const fn last_packet(&self) -> Option<PacketSpan> {
        self.last_packet
    }

    pub const fn delivery(&self) -> Delivery {
        self.delivery
    }

    pub fn follow_format_changes(&mut self) {
        self.changes = Changes::Followed;
    }

    pub const fn sounding(&self) -> StreamSpec {
        self.announced
    }

    pub fn hear_in_full(&mut self) {
        self.in_full = Some(Vec::new());
    }

    pub fn heard_in_full(&self) -> &[f64] {
        self.in_full.as_deref().unwrap_or_default()
    }

    pub fn set_output_format(&mut self, format: SampleFormat) {
        self.deliver(Delivery::samples(format));
    }

    pub fn deliver(&mut self, delivery: Delivery) {
        let wanted = match &self.reading {
            Held::Coded(_) => Delivery::samples(delivery.format),
            Held::Dsd(_) => match delivery.packing {
                Packing::DopMarked(rate) => Delivery {
                    format: SampleFormat::S24,
                    packing: Packing::DopMarked(rate),
                },
                Packing::Samples => Delivery::samples(delivery.format),
            },
        };

        if wanted == self.delivery {
            return;
        }

        self.delivery = wanted;

        if let Held::Dsd(held) = &mut self.reading {
            held.deliver(wanted.packing);
        }
    }

    pub fn marker_due(&self) -> Option<DopMarker> {
        match (&self.reading, self.delivery.packing) {
            (Held::Dsd(held), Packing::DopMarked(_)) => Some(held.marker_due()),
            _ => None,
        }
    }

    pub fn mark_next_with(&mut self, marker: DopMarker) {
        if let (Held::Dsd(held), Packing::DopMarked(_)) = (&mut self.reading, self.delivery.packing)
        {
            held.mark_next_with(marker);
        }
    }

    pub fn holes(&self) -> Holes {
        match &self.reading {
            Held::Coded(coded) => coded.holes,
            Held::Dsd(_) => Holes::default(),
        }
    }

    pub fn refuse_holes(&mut self) {
        if let Held::Coded(coded) = &mut self.reading {
            coded.undecodable = Undecodable::Refused;
        }
    }

    pub fn next_block(&mut self, out: &mut AudioBuffer) -> Result<DecodeStatus> {
        if let Some(in_full) = &mut self.in_full {
            in_full.clear();
        }

        if self.remaining() == Some(0) {
            out.set_spec(self.output_spec());
            out.set_frames(0);
            return Ok(DecodeStatus::EndOfStream);
        }

        if let Some(sounding) = self.change_ahead()? {
            self.announced = sounding;
            self.carried = 0;
            out.set_spec(self.output_spec());
            out.set_frames(0);
            return Ok(DecodeStatus::Reformatted(sounding));
        }

        out.set_spec(self.output_spec());

        let wanted = self.remaining();
        let frames = match &self.reading {
            Held::Coded(_) if self.splicing.is_some() => self.spliced_block(out, wanted)?,
            Held::Coded(_) => self.coded_block(out, wanted)?,

            Held::Dsd(_) => {
                let frames = self.dsd_block(out, wanted)?;

                if let Some(in_full) = &mut self.in_full {
                    widened_in_full(out.data(), in_full);
                }
                frames
            }
        };

        if frames == 0 {
            out.set_frames(0);
            return Ok(DecodeStatus::EndOfStream);
        }

        let kept = self.on_the_clock(frames);

        self.position = self.position.saturating_add(kept);
        Ok(DecodeStatus::Decoded)
    }

    fn change_ahead(&mut self) -> Result<Option<StreamSpec>> {
        if !matches!(self.reading, Held::Coded(_)) {
            return Ok(None);
        }

        if self.pending() == 0 && self.fill()? == DecodeStatus::EndOfStream {
            return Ok(None);
        }

        let Held::Coded(coded) = &self.reading else {
            return Ok(None);
        };
        let sounding = coded.sounding;

        if sounding.rate == self.announced.rate && sounding.channels == self.announced.channels {
            return Ok(None);
        }
        match self.changes {
            Changes::Refused => Err(Error::FormatChanged {
                location: self.location.clone(),
                from: self.announced,
                to: sounding,
            }),
            Changes::Followed => Ok(Some(StreamSpec {
                format: self.announced.format,
                ..sounding
            })),
        }
    }

    fn clock(&self) -> SampleRate {
        self.info.spec.rate
    }

    fn on_the_clock(&mut self, frames: usize) -> Frames {
        let heard = self.announced.rate;
        let clock = self.clock();

        if heard == clock {
            return Frames(frames as u64);
        }

        let whole = u128::from(frames as u64) * u128::from(clock.hz()) + u128::from(self.carried);
        let per = u128::from(heard.hz());

        self.carried = u64::try_from(whole % per).unwrap_or(0);
        Frames(u64::try_from(whole / per).unwrap_or(u64::MAX))
    }

    fn heard_within(&self, wanted: Option<u64>) -> Option<u64> {
        let left = wanted?;
        let heard = Frames(left)
            .rescaled(self.clock(), self.announced.rate)
            .get();
        Some(if left > 0 { heard.max(1) } else { 0 })
    }

    fn coded_block(&mut self, out: &mut AudioBuffer, wanted: Option<u64>) -> Result<usize> {
        if self.pending() == 0 && self.fill()? == DecodeStatus::EndOfStream {
            return Ok(0);
        }

        let wanted = self.heard_within(wanted);

        let Held::Coded(coded) = &mut self.reading else {
            return Ok(0);
        };
        let taking = match wanted {
            Some(remaining) => (remaining as usize).min(coded.pending),
            None => coded.pending,
        };

        let frames = if coded.silent {
            let taking = taking.min(SILENCE_HANDED_OUT_AT_ONCE);

            out.set_frames(taking);
            silence_out(out.data_mut());

            if let Some(in_full) = &mut self.in_full {
                silence_in_full(out, in_full);
            }
            taking
        } else {
            let decoded = coded.decoder.last_decoded();
            let block = decoded.slice(coded.consumed..coded.consumed + taking);

            out.set_frames(block.frames());
            copy_out(&block, out.data_mut());

            if let Some(in_full) = &mut self.in_full {
                copy_in_full(&block, in_full);
            }
            block.frames()
        };

        coded.consumed = coded.consumed.saturating_add(frames);
        coded.pending = coded.pending.saturating_sub(frames);
        Ok(frames)
    }

    fn spliced_block(&mut self, out: &mut AudioBuffer, wanted: Option<u64>) -> Result<usize> {
        loop {
            let Some(splicing) = self.splicing.as_ref() else {
                return Ok(0);
            };
            let Some(heard) = splicing.heard() else {
                return Ok(0);
            };
            let next = Place {
                edit: splicing.edit.saturating_add(1),
                into: Frames::ZERO,
            };
            let left = splicing.left.get();

            if left == 0 {
                self.enter(next)?;
                continue;
            }

            let taking = wanted.map_or(left, |wanted| wanted.min(left));
            let frames = match heard {
                Edit::Silence { .. } => {
                    let taking = usize::try_from(taking)
                        .unwrap_or(usize::MAX)
                        .min(SILENCE_HANDED_OUT_AT_ONCE);

                    out.set_frames(taking);
                    silence_out(out.data_mut());

                    if let Some(in_full) = &mut self.in_full {
                        silence_in_full(out, in_full);
                    }
                    taking
                }

                Edit::Music { .. } => self.coded_block(out, Some(taking))?,
            };

            if frames == 0 {
                self.enter(next)?;
                continue;
            }

            if let Some(splicing) = self.splicing.as_mut() {
                let handed = Frames(frames as u64);

                splicing.left = splicing.left.saturating_sub(handed);

                if matches!(heard, Edit::Music { .. }) {
                    splicing.music = splicing.music.saturating_add(handed);
                }
            }

            return Ok(frames);
        }
    }

    fn splice_to(&mut self, heard: Frames) -> Result<()> {
        let Some(place) = self
            .splicing
            .as_ref()
            .map(|splicing| splicing.splices.place_of(heard))
        else {
            return Ok(());
        };

        self.enter(place)?;
        self.position = heard;
        Ok(())
    }

    fn enter(&mut self, mut place: Place) -> Result<()> {
        loop {
            let Some(splicing) = self.splicing.as_ref() else {
                return Ok(());
            };
            let standing = splicing.music;
            let past_the_last = splicing.past_the_last();
            let Some(edit) = splicing.splices.edits().get(place.edit).copied() else {
                self.stand_at(past_the_last, Frames::ZERO, standing);
                return Ok(());
            };

            let left = edit.lasting().saturating_sub(place.into);
            let Edit::Music { from, .. } = edit else {
                self.stand_at(place.edit, left, standing);
                return Ok(());
            };
            match self.music_reaching(from.saturating_add(place.into), standing)? {
                Some(reached) => {
                    self.stand_at(place.edit, left, reached);
                    return Ok(());
                }

                None => {
                    tracing::debug!(
                        location = %self.location,
                        edit = place.edit,
                        "an edit reaching back into music a source that cannot seek has passed is left out"
                    );
                    place = Place {
                        edit: place.edit.saturating_add(1),
                        into: Frames::ZERO,
                    };
                }
            }
        }
    }

    fn stand_at(&mut self, edit: usize, left: Frames, music: Frames) {
        if let Some(splicing) = self.splicing.as_mut() {
            splicing.edit = edit;
            splicing.left = left;
            splicing.music = music;
        }
    }

    fn music_reaching(&mut self, to: Frames, standing: Frames) -> Result<Option<Frames>> {
        if to == standing {
            return Ok(Some(standing));
        }

        if self.info.is_seekable {
            let landed = self.seek_reader(to)?;
            let Landing::OnTheClock {
                at,
                short_of_the_music,
            } = landed
            else {
                return Ok(None);
            };

            self.reset();
            self.skip(short_of_the_music.get())?;

            let skipped = self.skip(to.get().saturating_sub(at.get()))?;

            return Ok(Some(at.saturating_add(Frames(skipped))));
        }

        if to < standing {
            return Ok(None);
        }

        let skipped = self.skip(to.get().saturating_sub(standing.get()))?;
        Ok(Some(standing.saturating_add(Frames(skipped))))
    }

    fn dsd_block(&mut self, out: &mut AudioBuffer, wanted: Option<u64>) -> Result<usize> {
        let Held::Dsd(held) = &mut self.reading else {
            return Ok(0);
        };
        held.next_block(out, wanted, DSD_BLOCK_FRAMES)
    }

    fn pending(&self) -> usize {
        match &self.reading {
            Held::Coded(coded) => coded.pending,
            Held::Dsd(_) => 0,
        }
    }

    pub fn seek(&mut self, to: Frames) -> Result<Frames> {
        if !self.info.is_seekable {
            return Err(Error::NotSeekable {
                location: self.location.clone(),
            });
        }

        if let Some(duration) = self.info.duration
            && to > duration
        {
            return Err(Error::SeekOutOfRange {
                requested: to,
                duration,
            });
        }

        let wanted = self.origin.saturating_add(to);

        if self.splicing.is_some() {
            self.splice_to(wanted)?;
        } else {
            let landed = self.seek_reader(wanted)?;

            self.land_on(landed, wanted)?;
        }

        Ok(self.position())
    }

    pub fn reset(&mut self) {
        match &mut self.reading {
            Held::Coded(coded) => {
                if let Some(successor) = coded.successor.take() {
                    coded.decoder = successor;
                }

                coded.decoder.reset();
                coded.pending = 0;
                coded.consumed = 0;
                coded.unheard = 0;
                coded.silent = false;
                coded.ahead = None;
            }

            Held::Dsd(held) => held.reset(),
        }

        self.last_packet = None;
        self.carried = 0;
    }

    fn land_on(&mut self, landed: Landing, wanted: Frames) -> Result<()> {
        self.reset();

        match self.past_the_warm_up(landed)? {
            Landing::OnTheClock {
                at,
                short_of_the_music,
            } => {
                self.position = at;
                self.skip(short_of_the_music.get())?;

                if self.position < wanted {
                    self.discard_to(wanted)?;
                }
            }

            Landing::InALink {
                origin,
                rate,
                at,
                short_of_the_music,
                target,
            } => {
                self.skip_decoded(short_of_the_music.get())?;

                let needed = target.get().saturating_sub(at.get());
                let skipped = self.skip_decoded(needed)?;

                self.position = if skipped == needed && at <= target {
                    wanted
                } else {
                    origin.saturating_add(
                        at.saturating_add(Frames(skipped))
                            .rescaled(rate, self.clock()),
                    )
                };
            }
        }
        Ok(())
    }

    fn past_the_warm_up(&mut self, landed: Landing) -> Result<Landing> {
        let Self {
            location,
            reading,
            info,
            timeline,
            ..
        } = self;
        let Held::Coded(coded) = reading else {
            return Ok(landed);
        };

        if Container::from_id(info.container) != Container::Ogg
            || coded.params.codec != CODEC_ID_VORBIS
        {
            return Ok(landed);
        }

        let Some(heard_from) = coded.warm_up(location)? else {
            return Ok(landed);
        };
        Ok(match (landed, coded.linked) {
            (Landing::InALink { origin, target, .. }, Some(linked)) => {
                linked.landing(heard_from, origin, target)
            }

            _ => Landing::on(timeline, heard_from),
        })
    }

    fn output_spec(&self) -> StreamSpec {
        StreamSpec::new(
            self.announced.rate,
            self.announced.channels,
            self.delivery.format,
        )
    }

    fn fill(&mut self) -> Result<DecodeStatus> {
        let Self {
            location,
            reading,
            info,
            timeline,
            last_packet,
            origins,
            ..
        } = self;
        let clock = info.spec.rate;
        let timeline = *timeline;

        let Held::Coded(coded) = reading else {
            return Ok(DecodeStatus::EndOfStream);
        };

        loop {
            let Some(packet) = coded.next_packet(location)? else {
                return Ok(DecodeStatus::EndOfStream);
            };
            let span = match coded.linked {
                Some(linked) => {
                    let origin = origins.get(linked.index).copied().unwrap_or(Frames::ZERO);
                    linked.span_of(&packet, origin, clock)
                }

                None => PacketSpan::of(&packet, &timeline),
            };
            let trims = match coded.linked {
                Some(_) => Trims::of(&packet),
                None if origins.len() > 1 => Trims::of(&packet).tail_alone(),
                None => Trims::NONE,
            };

            coded.take_on(&packet, location)?;

            let (mut frames, silent) = match coded.decoder.decode(&packet) {
                Ok(decoded) => {
                    if decoded.frames() == 0 {
                        continue;
                    }

                    if let Some(sounding) =
                        sounding_of(decoded.spec(), coded.sounding, location, coded.track)?
                    {
                        coded.sounding = sounding;
                    }

                    coded.sounded = true;
                    coded.last_lasted = Frames(decoded.frames() as u64);
                    (decoded.frames(), false)
                }

                Err(errors::Error::DecodeError(reason)) => {
                    let span = if span.frames == Frames::ZERO {
                        PacketSpan {
                            frames: coded.last_lasted,
                            ..span
                        }
                    } else {
                        span
                    };

                    coded.holes = coded.holes.noted(span.frames);

                    let refused = coded.undecodable == Undecodable::Refused
                        || (!coded.sounded
                            && coded.holes.packets >= SILENT_PACKETS_BEFORE_REFUSING);

                    if refused {
                        return Err(Error::PacketUndecodable {
                            location: location.clone(),
                            at: span.at,
                            holes: coded.holes.packets,
                        });
                    }

                    let lasted = usize::try_from(span.frames.get()).unwrap_or(usize::MAX);

                    tracing::debug!(
                        reason,
                        lasted,
                        "an undecodable packet is played as the silence it would have lasted"
                    );
                    (lasted, true)
                }

                Err(source) => {
                    return Err(Error::from_symphonia(source, CodecOp::Decode, location));
                }
            };
            let lead = coded.priming_within(trims.lead, frames);

            frames = frames.saturating_sub(lead).saturating_sub(trims.tail);

            if frames == 0 {
                continue;
            }

            if coded.trailing > 0 && coded.is_last(location) {
                frames = frames.saturating_sub(coded.trailing);

                if frames == 0 {
                    return Ok(DecodeStatus::EndOfStream);
                }
            }

            coded.pending = frames;
            coded.consumed = lead;
            coded.silent = silent;
            *last_packet = Some(span);
            return Ok(DecodeStatus::Decoded);
        }
    }

    fn discard_to(&mut self, to: Frames) -> Result<()> {
        let skipped = self.skip(to.get().saturating_sub(self.position.get()))?;

        self.position = self.position.saturating_add(Frames(skipped));
        Ok(())
    }

    fn skip(&mut self, frames: u64) -> Result<u64> {
        let mut left = frames;

        while left > 0 {
            let skipped = match &mut self.reading {
                Held::Dsd(held) => held.skip(left),

                Held::Coded(_) => {
                    if self.pending() == 0 && self.fill()? == DecodeStatus::EndOfStream {
                        break;
                    }

                    let clock = self.clock();
                    let Held::Coded(coded) = &mut self.reading else {
                        break;
                    };
                    let heard = coded.sounding.rate;

                    let wanted = Frames(left).rescaled(clock, heard).get().max(1);
                    let taking = wanted.min(coded.pending as u64) as usize;

                    coded.consumed += taking;
                    coded.pending -= taking;
                    Frames(taking as u64)
                        .rescaled(heard, clock)
                        .get()
                        .clamp(1, left)
                }
            };

            if skipped == 0 {
                break;
            }

            left = left.saturating_sub(skipped);
        }

        Ok(frames - left)
    }

    fn skip_decoded(&mut self, frames: u64) -> Result<u64> {
        let mut left = frames;

        while left > 0 {
            let skipped = match &mut self.reading {
                Held::Dsd(held) => held.skip(left),

                Held::Coded(_) => {
                    if self.pending() == 0 && self.fill()? == DecodeStatus::EndOfStream {
                        break;
                    }

                    let Held::Coded(coded) = &mut self.reading else {
                        break;
                    };
                    let taking = left.min(coded.pending as u64) as usize;

                    coded.consumed += taking;
                    coded.pending -= taking;
                    taking as u64
                }
            };

            if skipped == 0 {
                break;
            }

            left = left.saturating_sub(skipped);
        }

        Ok(frames - left)
    }

    fn seek_reader(&mut self, to: Frames) -> Result<Landing> {
        if self.origins.len() > 1 {
            return self.seek_along_the_chain(to);
        }
        self.seek_the_first_link(to)
    }

    fn seek_along_the_chain(&mut self, to: Frames) -> Result<Landing> {
        let clock = self.clock();
        let index = self
            .origins
            .iter()
            .rposition(|origin| *origin <= to)
            .unwrap_or(0);
        let origin = self.origins.get(index).copied().unwrap_or(Frames::ZERO);
        let Self {
            location, reading, ..
        } = self;
        let Held::Coded(coded) = reading else {
            return self.seek_the_first_link(to);
        };

        if index < coded.link() {
            coded.rewind_to_the_head(location)?;
        }

        coded.walk_to_link(index, location)?;

        let Some(linked) = coded.linked.filter(|linked| linked.index == index) else {
            return self.seek_the_first_link(to);
        };

        let target = to.saturating_sub(origin).rescaled(clock, linked.rate);
        let asked = linked.timeline.timestamp(target).unwrap_or(Timestamp::ZERO);
        let rolled = linked
            .timeline
            .rolled_back(asked, pre_roll(coded.params.codec));
        let ts = coded
            .reader
            .tracks()
            .iter()
            .find(|track| track.id == coded.track.0)
            .map_or(rolled, |track| rolled.max(track.start_ts));
        let landed = seek_within(coded.reader.as_mut(), ts, coded.track.0)
            .map_err(|source| Error::from_symphonia(source, CodecOp::Seek, location))?;
        Ok(linked.landing(landed.actual_ts, origin, target))
    }

    fn seek_the_first_link(&mut self, to: Frames) -> Result<Landing> {
        if let Held::Coded(coded) = &mut self.reading
            && coded.link() > 0
        {
            coded.rewind_to_the_head(&self.location)?;
        }

        let Self {
            location,
            reading,
            timeline,
            info,
            ..
        } = self;
        let timeline = *timeline;

        let coded = match reading {
            Held::Dsd(held) => {
                return held.seek(to).map(|at| Landing::OnTheClock {
                    at,
                    short_of_the_music: Frames::ZERO,
                });
            }

            Held::Coded(coded) => coded,
        };
        let lead_in = pre_roll(info.codec);
        let starts_at = coded
            .reader
            .tracks()
            .iter()
            .find(|track| track.id == coded.track.0)
            .map(|track| track.start_ts);

        let asked = timeline.timestamp(to).map(|ts| {
            let rolled = timeline.rolled_back(ts, lead_in);
            starts_at.map_or(rolled, |start| rolled.max(start))
        });
        let to = match asked {
            Some(_) => to,
            None => to.saturating_sub(lead_in),
        };

        let landed = match asked {
            Some(ts) => seek_within(coded.reader.as_mut(), ts, coded.track.0),
            None => coded.reader.seek(
                SeekMode::Accurate,
                SeekTo::Time {
                    time: timeline.elapsed(to),
                    track_id: Some(coded.track.0),
                },
            ),
        }
        .map_err(|source| Error::from_symphonia(source, CodecOp::Seek, location))?;

        let on_the_first_packet = coded.first_ts == Some(landed.actual_ts);
        let short_of_the_music = if on_the_first_packet && !timeline.is_sample_accurate() {
            info.priming()
        } else {
            timeline.short_of_the_music(landed.actual_ts)
        };
        Ok(Landing::OnTheClock {
            at: timeline.frames(landed.actual_ts),
            short_of_the_music,
        })
    }
}

const AAC_PRE_ROLL: Frames = Frames(4 * 1_024);

fn pre_roll(codec: AudioCodecId) -> Frames {
    match Codec::from_id(codec) {
        Codec::Opus => crate::opus::PRE_ROLL,
        Codec::Aac => AAC_PRE_ROLL,
        _ => Frames::ZERO,
    }
}

fn seek_within(
    reader: &mut dyn FormatReader,
    ts: Timestamp,
    track_id: u32,
) -> symphonia::core::errors::Result<SeekedTo> {
    match reader.seek(SeekMode::Accurate, SeekTo::Timestamp { ts, track_id }) {
        Err(errors::Error::SeekError(SeekErrorKind::OutOfRange)) => {
            past_the_readers_own_end(reader, ts, track_id)
        }

        landed => landed,
    }
}

fn past_the_readers_own_end(
    reader: &mut dyn FormatReader,
    ts: Timestamp,
    track_id: u32,
) -> symphonia::core::errors::Result<SeekedTo> {
    let out_of_range = Err(errors::Error::SeekError(SeekErrorKind::OutOfRange));
    let last = reader
        .tracks()
        .iter()
        .find(|track| track.id == track_id)
        .and_then(|track| {
            let frames = track.num_frames?;
            let last_named = Timestamp::ZERO.checked_add(Ticks::new(frames.checked_sub(1)?))?;
            let last_taken = track.start_ts.checked_add(Ticks::new(frames))?;
            Some(last_named.min(last_taken))
        });
    match last {
        Some(last) if ts > last => {
            tracing::debug!(
                "a seek past where the reader reckons the stream ends lands there and decodes on"
            );
            reader.seek(SeekMode::Accurate, SeekTo::Timestamp { ts: last, track_id })
        }

        Some(_) | None => out_of_range,
    }
}

#[derive(Clone, Copy, Debug)]
enum Landing {
    OnTheClock {
        at: Frames,
        short_of_the_music: Frames,
    },
    InALink {
        origin: Frames,
        rate: SampleRate,
        at: Frames,
        short_of_the_music: Frames,
        target: Frames,
    },
}

impl Landing {
    fn on(timeline: &Timeline, ts: Timestamp) -> Self {
        Self::OnTheClock {
            at: timeline.frames(ts),
            short_of_the_music: timeline.short_of_the_music(ts),
        }
    }
}

fn padding_past_an_open_window(info: &MediaInfo) -> usize {
    match info.playable {
        Some(window) if window.frames().is_none() => info.encoder_padding as usize,
        Some(_) | None => 0,
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Trims {
    lead: usize,
    tail: usize,
}

impl Trims {
    const NONE: Self = Self { lead: 0, tail: 0 };

    const fn tail_alone(self) -> Self {
        Self { lead: 0, ..self }
    }

    fn of(packet: &Packet) -> Self {
        Self {
            lead: usize::try_from(packet.trim_start.get()).unwrap_or(usize::MAX),
            tail: usize::try_from(packet.trim_end.get()).unwrap_or(usize::MAX),
        }
    }
}

fn sounding_of(
    spec: &AudioSpec,
    sounding: StreamSpec,
    location: &MediaLocation,
    track: StreamTrackId,
) -> Result<Option<StreamSpec>> {
    let channels = spec.channels();

    if spec.rate() == sounding.rate.hz()
        && channels.count() == usize::from(sounding.channel_count().get())
    {
        return Ok(None);
    }

    let rate = SampleRate::new(spec.rate()).map_err(|_| Error::RateNotRepresentable {
        location: location.clone(),
        track,
        rate: spec.rate(),
    })?;
    let layout = container::laid_out(channels, location, track)?;
    Ok(Some(StreamSpec::new(rate, layout, sounding.format)))
}

fn decoder_for(
    params: &AudioCodecParameters,
    track: StreamTrackId,
    location: &MediaLocation,
) -> Result<Box<dyn AudioDecoder>> {
    crate::registry::codecs()
        .make_audio_decoder(params, &untrimmed())
        .map_err(|source| match source {
            errors::Error::Unsupported(_) => Error::NoDecoder {
                location: location.clone(),
                track,
                codec: params.codec,
            },
            source => Error::from_symphonia(source, CodecOp::Decode, location),
        })
}

fn untrimmed() -> AudioDecoderOptions {
    AudioDecoderOptions::default().gapless(false)
}

fn silence_out(data: &mut SampleData) {
    match data {
        SampleData::S16(samples) => samples.fill(0),
        SampleData::S24(samples) | SampleData::S32(samples) => samples.fill(0),
        SampleData::F32(samples) => samples.fill(0.0),
    }
}

fn silence_in_full(out: &AudioBuffer, in_full: &mut Vec<f64>) {
    in_full.clear();
    in_full.resize(out.data().len(), 0.0);
}

fn copy_in_full(block: &GenericAudioSlice<'_>, in_full: &mut Vec<f64>) {
    in_full.clear();
    in_full.resize(block.frames() * block.spec().channels().count(), 0.0);
    block.copy_to_slice_interleaved::<f64, _>(in_full.as_mut_slice());
}

fn widened_in_full(data: &SampleData, in_full: &mut Vec<f64>) {
    in_full.clear();
    match data {
        SampleData::S16(samples) => in_full.extend(samples.iter().map(|&sample| f64::from(sample))),

        SampleData::S24(samples) | SampleData::S32(samples) => {
            in_full.extend(samples.iter().map(|&sample| f64::from(sample)));
        }

        SampleData::F32(samples) => in_full.extend(samples.iter().map(|&sample| f64::from(sample))),
    }
}

fn copy_out(block: &GenericAudioSlice<'_>, data: &mut SampleData) {
    match data {
        SampleData::S16(samples) => {
            block.copy_to_slice_interleaved::<i16, _>(samples.as_mut_slice())
        }

        SampleData::S32(samples) => {
            block.copy_to_slice_interleaved::<i32, _>(samples.as_mut_slice())
        }

        SampleData::F32(samples) => {
            block.copy_to_slice_interleaved::<f32, _>(samples.as_mut_slice())
        }

        SampleData::S24(samples) => {
            block.copy_to_slice_interleaved::<i32, _>(samples.as_mut_slice());

            for sample in samples {
                *sample >>= 8;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::{
        env, fs,
        io::Cursor,
        path::PathBuf,
        process,
        sync::atomic::{self, AtomicU32},
    };

    use resonate_core::{ChannelLayout, SampleRate, SourceId};

    use super::*;

    const RATE: u32 = 44_100;
    const CHANNELS: u16 = 2;
    const EXTENSIBLE: u16 = 0xFFFE;
    const EXTENSIBLE_EXTRA_BYTES: u16 = 22;
    const STEREO_MASK: u32 = 0x3;
    const PCM_SUBFORMAT: [u8; 16] = [
        0x01, 0x00, 0x00, 0x00, 0x00, 0x00, 0x10, 0x00, 0x80, 0x00, 0x00, 0xAA, 0x00, 0x38, 0x9B,
        0x71,
    ];
    const FRAMES: usize = 40_000;
    const PAST_ANY_HEAD: usize = 1 << 20;

    struct Wav {
        bits: u16,
        valid_bits: Option<u16>,
        float: bool,
        id3: Vec<u8>,
        info: Vec<u8>,
        info_trails: bool,
    }

    impl Wav {
        fn pcm(bits: u16) -> Self {
            Self {
                bits,
                valid_bits: None,
                float: false,
                id3: Vec::new(),
                info: Vec::new(),
                info_trails: false,
            }
        }

        fn using(mut self, valid_bits: u16) -> Self {
            self.valid_bits = Some(valid_bits);
            self
        }

        fn with_info_after_the_data(mut self) -> Self {
            self.info_trails = true;
            self
        }

        fn with_info(mut self, id: &[u8; 4], value: &str) -> Self {
            if self.info.is_empty() {
                self.info.extend_from_slice(b"INFO");
            }

            let mut terminated = value.as_bytes().to_vec();

            terminated.push(0);
            chunk(&mut self.info, id, &terminated);
            self
        }

        fn with_text(mut self, id: &[u8; 4], value: &str) -> Self {
            let mut data = vec![UTF8];

            data.extend_from_slice(value.as_bytes());
            frame(&mut self.id3, id, &data);
            self
        }

        fn with_user_text(mut self, description: &str, value: &str) -> Self {
            let mut data = vec![UTF8];

            data.extend_from_slice(description.as_bytes());
            data.push(0);
            data.extend_from_slice(value.as_bytes());
            frame(&mut self.id3, b"TXXX", &data);
            self
        }

        fn build(&self, samples: &[i32]) -> Cursor<Vec<u8>> {
            let bytes_per_sample = usize::from(self.bits / 8);
            let mut data = Vec::with_capacity(samples.len() * bytes_per_sample);

            for sample in samples {
                if self.float {
                    data.extend_from_slice(&(*sample as f32).to_le_bytes());
                } else {
                    let encoded = sample.to_le_bytes();

                    data.extend_from_slice(&encoded[..bytes_per_sample]);
                }
            }

            let tag = match self.valid_bits {
                Some(_) => EXTENSIBLE,
                None => u16::from(self.float as u8 * 2 + 1),
            };

            let mut fmt = Vec::new();

            fmt.extend_from_slice(&tag.to_le_bytes());
            fmt.extend_from_slice(&CHANNELS.to_le_bytes());
            fmt.extend_from_slice(&RATE.to_le_bytes());

            let block_align = CHANNELS * self.bits / 8;

            fmt.extend_from_slice(&(RATE * u32::from(block_align)).to_le_bytes());
            fmt.extend_from_slice(&block_align.to_le_bytes());
            fmt.extend_from_slice(&self.bits.to_le_bytes());

            if let Some(valid_bits) = self.valid_bits {
                fmt.extend_from_slice(&EXTENSIBLE_EXTRA_BYTES.to_le_bytes());
                fmt.extend_from_slice(&valid_bits.to_le_bytes());
                fmt.extend_from_slice(&STEREO_MASK.to_le_bytes());
                fmt.extend_from_slice(&PCM_SUBFORMAT);
            }

            let mut body = Vec::new();

            body.extend_from_slice(b"WAVE");
            chunk(&mut body, b"fmt ", &fmt);

            if !self.info.is_empty() && !self.info_trails {
                chunk(&mut body, b"LIST", &self.info);
            }

            chunk(&mut body, b"data", &data);

            if !self.info.is_empty() && self.info_trails {
                chunk(&mut body, b"LIST", &self.info);
            }

            let mut file = Vec::new();

            if !self.id3.is_empty() {
                file.extend_from_slice(b"ID3\x04\x00\x00");
                file.extend_from_slice(&synchsafe(self.id3.len() as u32));
                file.extend_from_slice(&self.id3);
            }

            file.extend_from_slice(b"RIFF");
            file.extend_from_slice(&(body.len() as u32).to_le_bytes());
            file.extend_from_slice(&body);
            Cursor::new(file)
        }
    }

    const UTF8: u8 = 3;

    fn frame(into: &mut Vec<u8>, id: &[u8; 4], data: &[u8]) {
        into.extend_from_slice(id);
        into.extend_from_slice(&synchsafe(data.len() as u32));
        into.extend_from_slice(&[0, 0]);
        into.extend_from_slice(data);
    }

    fn synchsafe(value: u32) -> [u8; 4] {
        [
            ((value >> 21) & 0x7f) as u8,
            ((value >> 14) & 0x7f) as u8,
            ((value >> 7) & 0x7f) as u8,
            (value & 0x7f) as u8,
        ]
    }

    fn chunk(into: &mut Vec<u8>, id: &[u8; 4], payload: &[u8]) {
        into.extend_from_slice(id);
        into.extend_from_slice(&(payload.len() as u32).to_le_bytes());
        into.extend_from_slice(payload);

        if payload.len() % 2 == 1 {
            into.push(0);
        }
    }

    fn ramp(bits: u16) -> Vec<i32> {
        let span = 1_i32 << (bits - 1);
        (0..FRAMES * usize::from(CHANNELS))
            .map(|n| (n as i32 % (2 * span - 1)) - span + 1)
            .collect()
    }

    struct Piped(Cursor<Vec<u8>>);

    impl Read for Piped {
        fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
            self.0.read(buf)
        }
    }

    impl Seek for Piped {
        fn seek(&mut self, _: io::SeekFrom) -> io::Result<u64> {
            Err(io::Error::new(io::ErrorKind::Unsupported, "a pipe"))
        }
    }

    fn piped(wav: Cursor<Vec<u8>>) -> (Decoder, MediaInfo) {
        Decoder::open_reader(Piped(wav), &MediaLocation::local("held.wav"))
            .expect("a well-formed wav opens over a pipe")
    }

    fn open(wav: Cursor<Vec<u8>>) -> (Decoder, MediaInfo) {
        Decoder::open_reader(wav, &MediaLocation::local("held.wav"))
            .expect("a well-formed wav opens")
    }

    fn drain(decoder: &mut Decoder, out: &mut AudioBuffer) -> Vec<i32> {
        let mut collected = Vec::new();

        while decoder.next_block(out).expect("a well-formed wav decodes") == DecodeStatus::Decoded {
            collected.extend(integers(out));
        }
        collected
    }

    fn integers(buffer: &AudioBuffer) -> Vec<i32> {
        match buffer.data() {
            SampleData::S16(samples) => samples.iter().map(|sample| i32::from(*sample)).collect(),
            SampleData::S24(samples) | SampleData::S32(samples) => samples.clone(),
            other => panic!("expected an integer format, got {other:?}"),
        }
    }

    #[test]
    fn sixteen_bit_pcm_survives_the_decode_path_sample_for_sample() {
        let samples = ramp(16);
        let (mut decoder, info) = open(Wav::pcm(16).build(&samples));

        assert_eq!(info.spec.rate, SampleRate::HZ_44100);
        assert_eq!(info.spec.channels, ChannelLayout::Stereo);
        assert_eq!(info.spec.format, SampleFormat::S16);
        assert_eq!(info.duration, Some(Frames(FRAMES as u64)));
        assert!(info.is_seekable);

        let mut out = AudioBuffer::empty(info.spec);

        assert_eq!(drain(&mut decoder, &mut out), samples);
        assert_eq!(decoder.position(), Frames(FRAMES as u64));
    }

    #[test]
    fn twenty_four_bit_pcm_arrives_sign_extended_in_the_low_bits_of_an_i32() {
        let samples = ramp(24);
        let (mut decoder, info) = open(Wav::pcm(24).build(&samples));

        assert_eq!(info.spec.format, SampleFormat::S24);
        assert_eq!(info.bits_per_coded_sample, Some(24));

        let mut out = AudioBuffer::empty(info.spec);

        assert_eq!(drain(&mut decoder, &mut out), samples);
    }

    #[test]
    fn a_wav_reports_the_bits_it_uses_rather_than_the_width_it_pads_them_to() {
        let samples = ramp(24);
        let (_, info) = open(Wav::pcm(24).using(20).build(&samples));

        assert_eq!(info.bits_per_coded_sample, Some(20));
        assert_eq!(info.spec.format, SampleFormat::S24);
    }

    #[test]
    fn the_destination_buffer_stops_reallocating_once_warm() {
        let samples = ramp(16);
        let (mut decoder, info) = open(Wav::pcm(16).build(&samples));

        let mut out = AudioBuffer::empty(info.spec);

        assert_eq!(
            decoder.next_block(&mut out).expect("a first block"),
            DecodeStatus::Decoded
        );
        assert_eq!(
            decoder.next_block(&mut out).expect("a second block"),
            DecodeStatus::Decoded
        );

        let store = out.as_bytes().as_ptr();

        for _ in 0..8 {
            assert_eq!(
                decoder.next_block(&mut out).expect("a further block"),
                DecodeStatus::Decoded
            );
            assert_eq!(out.as_bytes().as_ptr(), store, "the block buffer moved");
        }
    }

    #[test]
    fn seeking_lands_on_the_exact_requested_frame() {
        let samples = ramp(16);
        let (mut decoder, info) = open(Wav::pcm(16).build(&samples));
        let mut out = AudioBuffer::empty(info.spec);

        for target in [1_u64, 999, 4_097, 31_337] {
            let landed = decoder.seek(Frames(target)).expect("a seekable wav seeks");

            assert_eq!(landed, Frames(target));
            assert_eq!(decoder.position(), Frames(target));

            assert_eq!(
                decoder
                    .next_block(&mut out)
                    .expect("a block after the seek"),
                DecodeStatus::Decoded
            );

            let first = integers(&out);
            let expected = target as usize * usize::from(CHANNELS);

            assert_eq!(
                first.first().copied(),
                samples.get(expected).copied(),
                "seek to {target} landed on the wrong frame"
            );
        }
    }

    #[test]
    fn a_seek_past_the_end_is_refused_rather_than_clamped() {
        let (mut decoder, _) = open(Wav::pcm(16).build(&ramp(16)));

        let refused = decoder.seek(Frames(FRAMES as u64 + 1));

        assert!(matches!(refused, Err(Error::SeekOutOfRange { .. })));
    }

    #[test]
    fn the_output_format_can_be_forced_to_f32_for_the_dsp_chain() {
        let samples = ramp(16);
        let (mut decoder, info) = open(Wav::pcm(16).build(&samples));

        decoder.set_output_format(SampleFormat::F32);

        let mut out = AudioBuffer::empty(info.spec);

        assert_eq!(
            decoder.next_block(&mut out).expect("a block"),
            DecodeStatus::Decoded
        );

        assert_eq!(out.spec().format, SampleFormat::F32);

        let decoded = out.as_f32().expect("an f32 buffer");
        let expected = samples[0] as f32 / SampleFormat::S16.full_scale();

        assert!((decoded[0] - expected).abs() < 1e-6, "got {}", decoded[0]);
    }

    #[test]
    fn tags_found_ahead_of_the_container_reach_the_tag_set() {
        let wav = Wav::pcm(16)
            .with_text(b"TIT2", "Several Species")
            .with_text(b"TPE1", "Example Band")
            .with_text(b"TALB", "Gumdrop")
            .with_text(b"TRCK", "5")
            .with_text(b"TDRC", "1969-10-25")
            .with_user_text("REPLAYGAIN_TRACK_GAIN", "-7.06 dB")
            .with_user_text("REPLAYGAIN_TRACK_PEAK", "0.98765")
            .build(&ramp(16));

        let (_, info) = open(wav);

        assert_eq!(info.tags.title.as_deref(), Some("Several Species"));
        assert_eq!(info.tags.artist.as_deref(), Some("Example Band"));
        assert_eq!(info.tags.album.as_deref(), Some("Gumdrop"));
        assert_eq!(info.tags.track_number, Some(5));
        assert_eq!(info.tags.date.as_deref(), Some("1969-10-25"));
        assert_eq!(
            info.tags.replay_gain.track_gain,
            Some(resonate_core::Decibels::new(-7.06).expect("finite"))
        );
        assert_eq!(info.tags.replay_gain.track_peak, Some(0.98765));
    }

    fn spanned(wav: Cursor<Vec<u8>>, span: FrameSpan) -> (Decoder, MediaInfo) {
        Decoder::open_reader_span(wav, &MediaLocation::local("held.wav"), span)
            .expect("a well-formed wav opens to a span")
    }

    fn slice_of(samples: &[i32], span: FrameSpan) -> Vec<i32> {
        let channels = usize::from(CHANNELS);
        let start = span.start().get() as usize * channels;
        let end = span
            .end()
            .map_or(samples.len(), |end| end.get() as usize * channels);
        samples[start..end.min(samples.len())].to_vec()
    }

    #[test]
    fn a_decoder_confined_to_a_span_reports_the_span_as_its_whole_length() {
        let span = FrameSpan::between(Frames(1_000), Frames(4_000));
        let (decoder, info) = spanned(Wav::pcm(16).build(&ramp(16)), span);

        assert_eq!(info.duration, Some(Frames(3_000)));
        assert_eq!(decoder.position(), Frames::ZERO);
    }

    #[test]
    fn a_decoder_confined_to_a_span_remembers_how_long_the_whole_file_runs() {
        let span = FrameSpan::between(Frames(1_000), Frames(4_000));
        let samples = ramp(16);

        let (_, info) = spanned(Wav::pcm(16).build(&samples), span);
        let (_, whole) = Decoder::open_reader(
            Wav::pcm(16).build(&samples),
            &MediaLocation::local("held.wav"),
        )
        .expect("a well-formed wav opens");

        assert_eq!(info.whole_file, whole.duration);
        assert_eq!(whole.whole_file, None);
    }

    #[test]
    fn a_decoder_confined_to_a_span_hands_back_exactly_those_frames() {
        let samples = ramp(16);
        let span = FrameSpan::between(Frames(1_000), Frames(4_000));

        let (mut decoder, info) = spanned(Wav::pcm(16).build(&samples), span);

        let mut out = AudioBuffer::empty(info.spec);

        assert_eq!(drain(&mut decoder, &mut out), slice_of(&samples, span));
        assert_eq!(decoder.position(), Frames(3_000));
    }

    #[test]
    fn a_span_with_no_end_runs_to_the_end_of_the_file() {
        let samples = ramp(16);
        let span = FrameSpan::starting(Frames(FRAMES as u64 - 500));

        let (mut decoder, info) = spanned(Wav::pcm(16).build(&samples), span);

        assert_eq!(info.duration, Some(Frames(500)));

        let mut out = AudioBuffer::empty(info.spec);

        assert_eq!(drain(&mut decoder, &mut out), slice_of(&samples, span));
    }

    #[test]
    fn a_span_reaching_past_the_file_is_cut_back_to_what_it_holds() {
        let samples = ramp(16);
        let span = FrameSpan::between(Frames(FRAMES as u64 - 200), Frames(FRAMES as u64 + 9_000));

        let (mut decoder, info) = spanned(Wav::pcm(16).build(&samples), span);

        assert_eq!(info.duration, Some(Frames(200)));

        let mut out = AudioBuffer::empty(info.spec);

        assert_eq!(
            drain(&mut decoder, &mut out).len(),
            200 * usize::from(CHANNELS)
        );
    }

    const SHEET: &str = r#"PERFORMER "Example Band"
TITLE "Low Tide"
FILE "Low Tide.wav" WAVE
  TRACK 01 AUDIO
    TITLE "Small Hours"
    INDEX 01 00:00:00
  TRACK 02 AUDIO
    TITLE "Slow Water"
    REM REPLAYGAIN_TRACK_GAIN -7.06 dB
    INDEX 01 00:00:30
"#;

    struct Rip {
        folder: PathBuf,
    }

    impl Rip {
        fn cut_by(sheet: &str) -> Self {
            static NEXT: AtomicU32 = AtomicU32::new(0);

            let folder = env::temp_dir().join(format!(
                "resonate-rip-{}-{}",
                process::id(),
                NEXT.fetch_add(1, atomic::Ordering::Relaxed)
            ));

            fs::create_dir_all(&folder).expect("a writable temporary folder");
            fs::write(
                folder.join("Low Tide.wav"),
                Wav::pcm(16).build(&ramp(16)).into_inner(),
            )
            .expect("a writable temporary file");
            fs::write(folder.join("Low Tide.cue"), sheet).expect("a writable temporary file");

            Self { folder }
        }

        fn file(&self) -> MediaLocation {
            MediaLocation::local(self.folder.join("Low Tide.wav"))
        }

        fn second_row(&self) -> FrameSpan {
            cue::read(SHEET.as_bytes()).files[0]
                .span_of(1, SampleRate::HZ_44100, Some(Frames(FRAMES as u64)))
                .expect("the sheet cuts a second row")
        }
    }

    impl Drop for Rip {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.folder);
        }
    }

    #[test]
    fn a_row_cut_by_the_sheet_beside_the_file_is_opened_as_the_track_that_sheet_names() {
        let rip = Rip::cut_by(SHEET);
        let span = rip.second_row();

        let (_, info) = Decoder::open_span(&Sources::local(), &rip.file(), span)
            .expect("a wav a sheet beside it cuts");

        assert_eq!(info.tags.title.as_deref(), Some("Slow Water"));
        assert_eq!(info.tags.album.as_deref(), Some("Low Tide"));
        assert_eq!(info.tags.track_number, Some(2));
        assert_eq!(
            info.tags.replay_gain.track_gain,
            resonate_core::Decibels::new(-7.06).ok(),
            "the row plays at the gain the file declares rather than its own"
        );
        assert_eq!(info.duration, span.frames());
    }

    #[test]
    fn a_row_probed_for_its_tags_reads_the_same_as_the_one_opened_to_play() {
        let rip = Rip::cut_by(SHEET);
        let span = rip.second_row();

        let read = crate::probe_span(&Sources::local(), &rip.file(), span)
            .expect("a wav a sheet beside it cuts");
        let (_, opened) = Decoder::open_span(&Sources::local(), &rip.file(), span)
            .expect("a wav a sheet beside it cuts");

        assert_eq!(read.tags, opened.tags);
        assert_eq!(read.duration, opened.duration);
    }

    #[test]
    fn a_file_no_sheet_beside_it_names_keeps_the_tags_it_carries() {
        let rip =
            Rip::cut_by("FILE \"Elsewhere.wav\" WAVE\n TRACK 01 AUDIO\n  INDEX 01 00:00:00\n");
        let span = rip.second_row();

        let read = crate::probe_span(&Sources::local(), &rip.file(), span).expect("a plain wav");

        assert_eq!(read.tags.title, None);
        assert_eq!(read.duration, span.frames());
    }

    #[test]
    fn a_seek_inside_a_span_is_measured_from_where_the_span_starts() {
        let samples = ramp(16);
        let span = FrameSpan::between(Frames(1_000), Frames(4_000));

        let (mut decoder, info) = spanned(Wav::pcm(16).build(&samples), span);

        assert_eq!(
            decoder.seek(Frames(500)).expect("a seek inside"),
            Frames(500)
        );
        assert_eq!(decoder.position(), Frames(500));

        let mut out = AudioBuffer::empty(info.spec);

        let rest = drain(&mut decoder, &mut out);
        let wanted = slice_of(&samples, FrameSpan::between(Frames(1_500), Frames(4_000)));

        assert_eq!(rest, wanted);
    }

    const SPLICE_PRIMING: u64 = 300;

    fn spliced(samples: &[i32], edits: Vec<Edit>) -> (Decoder, MediaInfo) {
        let (mut decoder, _) = open(Wav::pcm(24).build(samples));
        let splices = Splices::of(edits);
        let priming = Frames(SPLICE_PRIMING);

        decoder.info.playable = Some(FrameSpan::between(
            priming,
            priming.saturating_add(splices.lasting()),
        ));
        decoder.info.duration = Some(splices.lasting());
        decoder.info.splices = Some(splices);
        decoder.timeline = Timeline::new(
            symphonia::core::units::TimeBase::try_from_recip(RATE),
            Timestamp::new(SPLICE_PRIMING as i64),
            decoder.info.spec.rate,
        );
        decoder
            .open_on_the_music()
            .expect("a wav opens on its first edit");

        let info = decoder.info.clone();
        (decoder, info)
    }

    fn music(from: u64, lasting: u64) -> Edit {
        Edit::Music {
            from: Frames(from),
            lasting: Frames(lasting),
        }
    }

    fn heard_as(samples: &[i32], edits: &[Edit]) -> Vec<i32> {
        let channels = usize::from(CHANNELS);
        let mut heard = Vec::new();

        for edit in edits {
            match *edit {
                Edit::Music { from, lasting } => {
                    let start = SPLICE_PRIMING + from.get();

                    heard.extend(slice_of(
                        samples,
                        FrameSpan::between(Frames(start), Frames(start + lasting.get())),
                    ));
                }

                Edit::Silence { lasting } => {
                    heard.extend(std::iter::repeat_n(0, lasting.get() as usize * channels));
                }
            }
        }
        heard
    }

    fn cut_reordered_and_silenced() -> Vec<Edit> {
        vec![
            music(20_000, 3_000),
            music(1_000, 2_500),
            Edit::Silence {
                lasting: Frames(10_000),
            },
            music(3_500, 4_000),
            music(30_000, 1_500),
        ]
    }

    #[test]
    fn a_spliced_file_plays_its_edits_in_the_order_they_are_listed() {
        let samples = ramp(24);
        let edits = cut_reordered_and_silenced();

        let (mut decoder, info) = spliced(&samples, edits.clone());

        assert_eq!(info.duration, Some(Frames(21_000)));
        assert_eq!(info.priming(), Frames(SPLICE_PRIMING));

        let mut out = AudioBuffer::empty(info.spec);

        assert_eq!(drain(&mut decoder, &mut out), heard_as(&samples, &edits));
        assert_eq!(decoder.position(), Frames(21_000));
    }

    #[test]
    fn a_seek_into_a_later_edit_lands_where_that_edit_reads() {
        let samples = ramp(24);
        let edits = cut_reordered_and_silenced();

        let (mut decoder, info) = spliced(&samples, edits.clone());
        let mut out = AudioBuffer::empty(info.spec);
        let whole = heard_as(&samples, &edits);
        let channels = usize::from(CHANNELS);

        for target in [4_000_usize, 7_000, 15_500, 19_499, 0, 20_000] {
            assert_eq!(
                decoder.seek(Frames(target as u64)).expect("a seek inside"),
                Frames(target as u64)
            );
            assert_eq!(
                drain(&mut decoder, &mut out),
                whole[target * channels..],
                "a seek to {target} heard something else"
            );
        }

        assert_eq!(
            decoder.seek(Frames(21_000)).expect("a seek to the end"),
            Frames(21_000)
        );
        assert!(drain(&mut decoder, &mut out).is_empty());
    }

    #[test]
    fn a_span_of_a_spliced_file_is_cut_from_what_the_edits_play() {
        let samples = ramp(24);
        let edits = cut_reordered_and_silenced();

        let (mut decoder, _) = spliced(&samples, edits.clone());
        let span = FrameSpan::between(Frames(2_000), Frames(16_000));
        let channels = usize::from(CHANNELS);

        let info = decoder.confine(span, None).expect("a span inside");

        assert_eq!(info.duration, Some(Frames(14_000)));

        let mut out = AudioBuffer::empty(info.spec);

        assert_eq!(
            drain(&mut decoder, &mut out),
            heard_as(&samples, &edits)[2_000 * channels..16_000 * channels]
        );
    }

    #[test]
    fn a_source_that_cannot_seek_skips_forward_to_a_cut_and_leaves_out_an_edit_reaching_back() {
        let samples = ramp(24);
        let edits = vec![
            music(1_000, 2_000),
            music(5_000, 1_000),
            music(0, 4_000),
            music(8_000, 1_000),
        ];

        let (mut decoder, info) = spliced(&samples, edits.clone());

        decoder.info.is_seekable = false;

        let mut out = AudioBuffer::empty(info.spec);
        let kept = [edits[0], edits[1], edits[3]];

        assert_eq!(drain(&mut decoder, &mut out), heard_as(&samples, &kept));
    }

    #[test]
    fn a_seek_past_the_span_is_refused_though_the_file_runs_on() {
        let span = FrameSpan::between(Frames(1_000), Frames(4_000));
        let (mut decoder, _) = spanned(Wav::pcm(16).build(&ramp(16)), span);

        assert!(matches!(
            decoder.seek(Frames(3_500)),
            Ok(Frames(3_500)) | Err(Error::SeekOutOfRange { .. })
        ));
        assert!(matches!(
            decoder.seek(Frames(9_000)),
            Err(Error::SeekOutOfRange { .. })
        ));
    }

    #[test]
    fn a_pipe_too_long_to_hold_is_spooled_on_disc_and_seeks_once_it_has_all_arrived() {
        let samples = ramp(16);
        let location = MediaLocation::local("long.wav");

        let media = Media {
            stream: Box::new(SourceReading::new(Piped(Wav::pcm(16).build(&samples)))),
            hint: FormatHint::of(&location),
        };
        let opened = container::open_spooling(media, &location, 1_024).expect("a pipe opens");
        let (mut decoder, info) = Decoder::build(opened, &location).expect("a pipe decodes");

        assert!(!info.is_seekable, "a long pipe was read whole into memory");

        let mut out = AudioBuffer::empty(info.spec);

        assert_eq!(
            decoder.next_block(&mut out).expect("a block decodes"),
            DecodeStatus::Decoded
        );

        let mut heard = integers(&out);

        let waited = std::time::Instant::now();
        let settled = loop {
            if let Some(settled) = decoder.settle_the_spool() {
                break settled.clone();
            }

            assert!(
                waited.elapsed() < std::time::Duration::from_secs(10),
                "the spool never had it all"
            );

            std::thread::sleep(std::time::Duration::from_millis(5));
        };

        assert!(settled.is_seekable);
        assert_eq!(settled.duration, Some(Frames(FRAMES as u64)));

        heard.extend(drain(&mut decoder, &mut out));

        assert_eq!(
            heard, samples,
            "the stream skipped or repeated as it settled"
        );

        assert_eq!(
            decoder
                .seek(Frames(1_000))
                .expect("a seek once it has all arrived"),
            Frames(1_000)
        );
        assert_eq!(
            drain(&mut decoder, &mut out),
            slice_of(&samples, FrameSpan::starting(Frames(1_000)))
        );
    }

    struct StillArriving {
        source: SourceId,
        arriving: Arc<crate::Arriving>,
    }

    impl crate::MediaProvider for StillArriving {
        fn source(&self) -> &SourceId {
            &self.source
        }

        fn open(&self, _: &MediaLocation) -> Result<Media> {
            Ok(self.arriving.media())
        }
    }

    fn arriving_from(source: &str) -> (Arc<crate::Arriving>, Sources, MediaLocation) {
        let source = SourceId::new(source).expect("a nameable source");
        let arriving = Arc::new(
            crate::Arriving::begin(Some(FormatHint::Extension("wav".into())), None)
                .expect("a temporary folder with room"),
        );

        let sources = Sources::local()
            .reading_within(std::time::Duration::from_millis(20))
            .and(Arc::new(StillArriving {
                source: source.clone(),
                arriving: Arc::clone(&arriving),
            }));
        (arriving, sources, MediaLocation::new(source, "1"))
    }

    #[test]
    fn a_song_still_arriving_is_heard_from_what_has_arrived_and_seeks_once_it_has_all_arrived() {
        const HEAD: usize = 96 << 10;
        const FED_AFTER: std::time::Duration = std::time::Duration::from_millis(120);

        let samples = ramp(16);
        let wave = Wav::pcm(16).build(&samples).into_inner();
        let (arriving, sources, location) = arriving_from("arriving");

        arriving.take(&wave[..HEAD]).expect("the head is taken");

        let (mut decoder, info) =
            Decoder::open(&sources, &location).expect("what has arrived opens");
        let mut out = AudioBuffer::empty(info.spec);

        assert!(!info.is_seekable, "a song still arriving claimed to seek");
        assert_eq!(
            decoder.next_block(&mut out).expect("a block decodes"),
            DecodeStatus::Decoded,
            "nothing was heard before the song had all arrived"
        );
        assert!(decoder.settle_the_spool().is_none());

        let mut heard = integers(&out);
        let rest = wave[HEAD..].to_vec();
        let feeding = Arc::clone(&arriving);

        let fed = std::thread::spawn(move || {
            std::thread::sleep(FED_AFTER);
            feeding.take(&rest).expect("the rest is taken");
            feeding.ended();
        });

        while decoder.settle_the_spool().is_none() {
            match decoder.next_block(&mut out).expect("a block decodes") {
                DecodeStatus::Decoded | DecodeStatus::Reformatted(_) => {
                    heard.extend(integers(&out));
                }

                DecodeStatus::EndOfStream => break,
            }
        }

        heard.extend(drain(&mut decoder, &mut out));
        fed.join().expect("the feeder ends");

        assert_eq!(heard, samples, "the song skipped or repeated as it arrived");
        assert!(decoder.settle_the_spool().is_some() || decoder.info.is_seekable);
        assert_eq!(
            decoder
                .seek(Frames(1_000))
                .expect("a seek once it has all arrived"),
            Frames(1_000)
        );
        assert_eq!(
            drain(&mut decoder, &mut out),
            slice_of(&samples, FrameSpan::starting(Frames(1_000)))
        );
    }

    #[test]
    fn a_song_that_had_all_arrived_before_it_was_opened_seeks_at_once() {
        let samples = ramp(16);
        let wave = Wav::pcm(16).build(&samples).into_inner();
        let (arriving, sources, location) = arriving_from("arrived");

        arriving.take(&wave).expect("the song is taken");
        arriving.ended();

        let (mut decoder, info) = Decoder::open(&sources, &location).expect("the song opens");
        let mut out = AudioBuffer::empty(info.spec);

        assert!(info.is_seekable);
        assert_eq!(info.duration, Some(Frames(FRAMES as u64)));
        assert_eq!(drain(&mut decoder, &mut out), samples);
    }

    #[test]
    fn a_song_whose_arrival_stops_part_way_plays_what_arrived_and_then_fails() {
        const HEAD: usize = 96 << 10;

        let samples = ramp(16);
        let wave = Wav::pcm(16).build(&samples).into_inner();
        let (arriving, sources, location) = arriving_from("stopping");

        arriving.take(&wave[..HEAD]).expect("the head is taken");

        let (mut decoder, info) =
            Decoder::open(&sources, &location).expect("what has arrived opens");
        let mut out = AudioBuffer::empty(info.spec);

        arriving.stopped(io::ErrorKind::ConnectionReset);

        let mut heard = Vec::new();

        let ended = loop {
            match decoder.next_block(&mut out) {
                Ok(DecodeStatus::Decoded | DecodeStatus::Reformatted(_)) => {
                    heard.extend(integers(&out));
                }

                Ok(DecodeStatus::EndOfStream) => break Ok(()),
                Err(error) => break Err(error),
            }
        };

        assert!(!heard.is_empty(), "nothing of what arrived was heard");
        assert_eq!(heard, samples[..heard.len()]);
        assert!(
            ended.is_err(),
            "a song cut off as it arrived ended as though it were whole"
        );
        assert!(decoder.settle_the_spool().is_none());
    }

    #[test]
    fn a_source_that_cannot_seek_is_spooled_and_keeps_even_the_tags_after_its_audio() {
        let wav = Wav::pcm(16)
            .with_info(b"INAM", "Speak to Me")
            .with_info(b"IART", "Example Band")
            .with_info_after_the_data()
            .build(&vec![0; PAST_ANY_HEAD]);

        let (_, piped) = piped(wav.clone());
        let (_, seekable) = open(wav);

        assert!(piped.is_seekable, "a short pipe was not spooled");
        assert_eq!(piped.tags.title.as_deref(), Some("Speak to Me"));
        assert_eq!(piped.tags.artist.as_deref(), Some("Example Band"));
        assert_eq!(piped.tags, seekable.tags);
    }

    #[test]
    fn a_source_that_cannot_seek_still_decodes_every_sample_it_holds() {
        let samples = ramp(16);
        let (mut decoder, info) = piped(Wav::pcm(16).build(&samples));

        let mut out = AudioBuffer::empty(info.spec);

        assert_eq!(drain(&mut decoder, &mut out), samples);
    }

    #[test]
    fn a_riff_info_list_reaches_the_tag_set_symphonia_never_exposes() {
        let wav = Wav::pcm(16)
            .with_info(b"INAM", "Speak to Me")
            .with_info(b"IART", "Example Band")
            .with_info(b"IPRD", "The Far Side of the Lake")
            .with_info(b"IGNR", "Progressive Rock")
            .with_info(b"ICRD", "1973-03-01")
            .with_info(b"ITRK", "1/10")
            .build(&ramp(16));

        let (_, info) = open(wav);

        assert_eq!(info.tags.title.as_deref(), Some("Speak to Me"));
        assert_eq!(info.tags.artist.as_deref(), Some("Example Band"));
        assert_eq!(info.tags.album.as_deref(), Some("The Far Side of the Lake"));
        assert_eq!(info.tags.genre.as_deref(), Some("Progressive Rock"));
        assert_eq!(info.tags.date.as_deref(), Some("1973-03-01"));
        assert_eq!(info.tags.track_number, Some(1));
    }

    #[test]
    fn the_info_ids_that_credit_a_recording_reach_the_tag_set_the_same_way() {
        let wav = Wav::pcm(16)
            .with_info(b"INAM", "Near and Far")
            .with_info(b"IMUS", "Sam Keeper")
            .with_info(b"IWRI", "Another Band")
            .with_info(b"IENG", "Alan Parsons")
            .with_info(b"IPRO", "Example Band")
            .with_info(b"ICOP", "(c) 1973 Harvest")
            .with_info(b"ISFT", "Exact Audio Copy")
            .with_info(b"ICMT", "ripped from the 1994 remaster")
            .build(&ramp(16));

        let (_, info) = open(wav);
        let tags = &info.tags;

        assert_eq!(tags.title.as_deref(), Some("Near and Far"));
        assert_eq!(tags.credits.composer.as_deref(), Some("Sam Keeper"));
        assert_eq!(tags.credits.lyricist.as_deref(), Some("Another Band"));
        assert_eq!(tags.credits.engineer.as_deref(), Some("Alan Parsons"));
        assert_eq!(tags.credits.producer.as_deref(), Some("Example Band"));
        assert_eq!(tags.copyright.as_deref(), Some("(c) 1973 Harvest"));
        assert_eq!(tags.encoder.as_deref(), Some("Exact Audio Copy"));
        assert_eq!(
            tags.comment.as_deref(),
            Some("ripped from the 1994 remaster")
        );
    }

    #[test]
    fn an_id3_tag_outranks_the_info_list_it_shares_a_file_with() {
        let wav = Wav::pcm(16)
            .with_info(b"INAM", "Untitled")
            .with_info(b"IART", "Unknown Artist")
            .with_text(b"TIT2", "Slow Water")
            .build(&ramp(16));

        let (_, info) = open(wav);

        assert_eq!(info.tags.title.as_deref(), Some("Slow Water"));
        assert_eq!(info.tags.artist.as_deref(), Some("Unknown Artist"));
    }

    #[test]
    fn probing_a_file_reports_the_same_stream_the_decoder_will_produce() {
        let path = std::env::temp_dir().join("resonate-probe-agreement.wav");

        std::fs::write(
            &path,
            Wav::pcm(24)
                .with_text(b"TIT2", "Slow Water")
                .build(&ramp(24))
                .into_inner(),
        )
        .expect("a writable temp dir");

        let sources = Sources::local();
        let location = MediaLocation::local(&path);

        let probed = crate::probe(&sources, &location).expect("a well-formed wav probes");
        let (_, opened) = Decoder::open(&sources, &location).expect("a well-formed wav opens");
        let _ = std::fs::remove_file(&path);

        assert_eq!(probed, opened);
        assert_eq!(probed.spec.format, SampleFormat::S24);
        assert_eq!(probed.tags.title.as_deref(), Some("Slow Water"));
    }

    struct Standing {
        row: MediaLocation,
        span: Option<FrameSpan>,
        object: MediaLocation,
        bits: Option<u8>,
    }

    impl crate::StandIn for Standing {
        fn stands_in(
            &self,
            location: &MediaLocation,
            span: Option<FrameSpan>,
        ) -> Option<crate::StoodIn> {
            (*location == self.row && span == self.span).then(|| crate::StoodIn {
                location: self.object.clone(),
                tags: TagSet {
                    title: Some("Slow Water".to_owned()),
                    lyrics: Some("Sunlight the fireflies".to_owned()),
                    ..TagSet::default()
                },
                bits: self.bits,
            })
        }
    }

    #[test]
    fn a_row_something_stands_in_for_is_decoded_from_it_under_the_tags_it_was_given() {
        const SOURCE_BITS: u8 = 12;

        let object = std::env::temp_dir().join(format!("resonate-stood-in-{}.wav", process::id()));
        let samples = ramp(16);

        fs::write(&object, Wav::pcm(16).build(&samples).into_inner()).expect("a writable temp dir");

        let row = MediaLocation::local("/music/gone/Low Tide.flac");
        let span = FrameSpan::between(Frames(44_100), Frames(88_200));

        let sources = Sources::local().standing_in(std::sync::Arc::new(Standing {
            row: row.clone(),
            span: Some(span),
            object: MediaLocation::local(&object),
            bits: Some(SOURCE_BITS),
        }));

        let (mut decoder, info) =
            Decoder::open_span(&sources, &row, span).expect("the object stands in");
        let probed = crate::probe_span(&sources, &row, span).expect("the object stands in");
        let mut out = AudioBuffer::empty(info.spec);

        let decoded = drain(&mut decoder, &mut out);
        let _ = fs::remove_file(&object);

        assert_eq!(
            decoded, samples,
            "the span was applied to an object that is the span"
        );
        assert_eq!(info.tags.title.as_deref(), Some("Slow Water"));
        assert_eq!(info.tags.lyrics.as_deref(), Some("Sunlight the fireflies"));
        assert_eq!(
            info.bits_per_coded_sample,
            Some(SOURCE_BITS),
            "the object's own width was reported for the source's"
        );
        assert_eq!(probed, info);
        assert!(
            Decoder::open(&sources, &row).is_err(),
            "a row read whole was stood in for by a cut's object"
        );
    }

    #[test]
    fn a_stream_that_ends_mid_packet_ends_the_track_rather_than_failing_it() {
        let samples = ramp(16);
        let mut truncated = Wav::pcm(16).build(&samples).into_inner();

        truncated.truncate(truncated.len() / 2);

        let (mut decoder, info) = open(Cursor::new(truncated));
        let mut out = AudioBuffer::empty(info.spec);

        let decoded = drain(&mut decoder, &mut out);

        assert!(!decoded.is_empty(), "nothing decoded before the truncation");
        assert!(decoded.len() < samples.len());
        assert_eq!(decoded.as_slice(), &samples[..decoded.len()]);
    }

    #[test]
    fn a_stream_that_is_not_a_container_is_named_as_such() {
        let opened = Decoder::open_reader(
            Cursor::new(vec![0_u8; 8192]),
            &MediaLocation::local("held.bin"),
        );

        assert!(matches!(opened, Err(Error::UnrecognisedContainer { .. })));
    }
}
