use std::{
    collections::BTreeMap,
    io::{self, Read, Seek, SeekFrom},
    sync::{
        Arc, LazyLock,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::Duration,
};

use parking_lot::{Mutex, RwLock};
use resonate_analysis::{Study, Watching};
use resonate_codec::{FormatHint, Hinting, Media, MediaProvider, MediaStream, Sources, Walked};
use resonate_core::{FrameSpan, Gain, MediaLocation, SourceId, TrackHints, gaming};
use resonate_library::StudiedHints;
use resonate_sync::party::{PartyStreamed, StreamedReader};

pub(crate) const STREAMED_SOURCE: &str = "party";

const WHOLE_LOOKED_FOR_EVERY: Duration = Duration::from_secs(1);

static STREAMING: LazyLock<RwLock<Option<Arc<Streamed>>>> = LazyLock::new(|| RwLock::new(None));

#[derive(Clone)]
enum Measure {
    Measuring,
    Studied(Arc<Study>),
    Unmeasurable,
}

#[derive(Default)]
struct Streamed {
    songs: Mutex<BTreeMap<u64, PartyStreamed>>,
    measured: Mutex<BTreeMap<u64, Measure>>,
    ended: AtomicBool,
}

impl Streamed {
    fn has_ended(&self) -> bool {
        self.ended.load(Ordering::Acquire)
    }

    fn hold(self: &Arc<Self>, streamed: PartyStreamed) {
        let row = streamed.row();

        {
            let mut songs = self.songs.lock();

            songs.retain(|_, song| !song.let_go());
            songs.insert(row, streamed.clone());
        }

        if !self.begin_measuring(row) {
            return;
        }

        let here = Arc::clone(self);
        let spawned = thread::Builder::new()
            .name("resonate-party-study".to_owned())
            .spawn(move || here.measured_when_whole(&streamed));

        if let Err(error) = spawned {
            tracing::debug!(%error, "the thread that studies a song streamed at a party could not start");
            self.measured.lock().remove(&row);
        }
    }

    fn begin_measuring(&self, row: u64) -> bool {
        let mut measured = self.measured.lock();

        if measured.contains_key(&row) {
            return false;
        }

        measured.insert(row, Measure::Measuring);
        true
    }

    fn held(&self, row: u64) -> Option<PartyStreamed> {
        self.songs.lock().get(&row).cloned()
    }

    fn studied(&self, row: u64) -> Option<Arc<Study>> {
        match self.measured.lock().get(&row)? {
            Measure::Studied(study) => Some(Arc::clone(study)),
            Measure::Measuring | Measure::Unmeasurable => None,
        }
    }

    fn measured_when_whole(&self, streamed: &PartyStreamed) {
        let row = streamed.row();
        let measure = self.studied_once_whole(streamed);
        let mut measured = self.measured.lock();

        match measure {
            Some(measure) => {
                measured.insert(row, measure);
            }

            None => {
                measured.remove(&row);
            }
        }
    }

    fn studied_once_whole(&self, streamed: &PartyStreamed) -> Option<Measure> {
        if streamed.held_in_part() {
            return Some(Measure::Unmeasurable);
        }

        while !streamed.arrived_whole_within(WHOLE_LOOKED_FOR_EVERY) {
            if streamed.let_go() || self.has_ended() {
                return None;
            }
        }

        gaming::wait(&|| self.has_ended());

        let location = location_of(streamed);
        let sources = Sources::local().and(Arc::new(OneStreamed {
            source: streamed_source(),
            streamed: streamed.clone(),
        }));

        match resonate_analysis::study(&sources, &location, streamed.span(), self) {
            Ok(study) => Some(Measure::Studied(Arc::new(study))),
            Err(resonate_analysis::Error::Stopped) => None,

            Err(error) => {
                tracing::debug!(%error, %location, "a song streamed at a party could not be studied");
                Some(Measure::Unmeasurable)
            }
        }
    }
}

impl Watching for Streamed {
    fn stopped(&self) -> bool {
        self.has_ended()
    }

    fn is_background(&self) -> bool {
        true
    }
}

pub(crate) struct StreamedHere {
    streamed: Arc<Streamed>,
}

impl StreamedHere {
    pub(crate) fn begun() -> Self {
        let streamed = Arc::new(Streamed::default());

        *STREAMING.write() = Some(Arc::clone(&streamed));
        Self { streamed }
    }
}

impl Drop for StreamedHere {
    fn drop(&mut self) {
        self.streamed.ended.store(true, Ordering::Release);

        let mut streaming = STREAMING.write();

        if streaming
            .as_ref()
            .is_some_and(|held| Arc::ptr_eq(held, &self.streamed))
        {
            *streaming = None;
        }
    }
}

fn streaming_now() -> Option<Arc<Streamed>> {
    STREAMING.read().clone()
}

pub(crate) fn queued(streamed: PartyStreamed) -> Option<MediaLocation> {
    let here = streaming_now()?;
    let location = location_of(&streamed);

    here.hold(streamed);
    Some(location)
}

fn streamed_source() -> SourceId {
    SourceId::new(STREAMED_SOURCE).unwrap_or_else(|_| SourceId::local())
}

fn location_of(streamed: &PartyStreamed) -> MediaLocation {
    let key = match streamed.extension() {
        Some(extension) => format!("{}.{extension}", streamed.row()),
        None => streamed.row().to_string(),
    };

    MediaLocation::new(streamed_source(), key)
}

pub(crate) fn names(location: &MediaLocation) -> bool {
    location.source().as_str() == STREAMED_SOURCE
}

fn row_streamed_at(location: &MediaLocation) -> Option<u64> {
    if !names(location) {
        return None;
    }

    let key = location.locator().as_key()?;
    let row = key.split_once('.').map_or(key, |(row, _)| row);

    row.parse().ok()
}

struct StreamedStream {
    reader: StreamedReader,
}

impl Read for StreamedStream {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        self.reader.read(buf)
    }
}

impl Seek for StreamedStream {
    fn seek(&mut self, to: SeekFrom) -> io::Result<u64> {
        self.reader.seek(to)
    }
}

impl MediaStream for StreamedStream {
    fn is_seekable(&self) -> bool {
        true
    }

    fn byte_len(&self) -> Option<u64> {
        Some(self.reader.size())
    }
}

fn media_of(streamed: &PartyStreamed) -> Media {
    Media {
        stream: Box::new(StreamedStream {
            reader: streamed.reader(),
        }),
        hint: streamed
            .extension()
            .map(|extension| FormatHint::Extension(Box::from(extension))),
    }
}

pub(crate) struct PartyStreamedFiles {
    source: SourceId,
}

impl PartyStreamedFiles {
    pub(crate) fn new() -> Self {
        Self {
            source: streamed_source(),
        }
    }
}

impl MediaProvider for PartyStreamedFiles {
    fn source(&self) -> &SourceId {
        &self.source
    }

    fn open(&self, location: &MediaLocation) -> resonate_codec::Result<Media> {
        row_streamed_at(location)
            .and_then(|row| streaming_now()?.held(row))
            .map(|streamed| media_of(&streamed))
            .ok_or_else(|| resonate_codec::Error::LocatorNotUsable {
                location: location.clone(),
            })
    }
}

struct OneStreamed {
    source: SourceId,
    streamed: PartyStreamed,
}

impl MediaProvider for OneStreamed {
    fn source(&self) -> &SourceId {
        &self.source
    }

    fn open(&self, location: &MediaLocation) -> resonate_codec::Result<Media> {
        if row_streamed_at(location) != Some(self.streamed.row()) {
            return Err(resonate_codec::Error::LocatorNotUsable {
                location: location.clone(),
            });
        }
        Ok(media_of(&self.streamed))
    }

    fn kept_on_this_device(&self) -> bool {
        true
    }
}

pub(crate) struct PartyHinted {
    inner: Option<Arc<dyn Hinting>>,
}

impl PartyHinted {
    pub(crate) fn over(inner: Option<Arc<dyn Hinting>>) -> Self {
        Self { inner }
    }
}

impl Hinting for PartyHinted {
    fn hints(&self, location: &MediaLocation, span: Option<FrameSpan>) -> TrackHints {
        if let Some(row) = row_streamed_at(location) {
            return streaming_now()
                .and_then(|here| here.studied(row))
                .map_or_else(TrackHints::default, |study| hints_of(&study));
        }
        self.inner
            .as_ref()
            .map_or_else(TrackHints::default, |inner| inner.hints(location, span))
    }

    fn walked(&self, location: &MediaLocation) -> Option<Walked> {
        self.inner.as_ref()?.walked(location)
    }

    fn measured(&self, location: &MediaLocation, span: Option<FrameSpan>, peak: Gain) {
        if let Some(inner) = &self.inner {
            inner.measured(location, span, peak);
        }
    }
}

fn hints_of(study: &Study) -> TrackHints {
    StudiedHints {
        true_peak: study.loudness.true_peak,
        cutoff_hz: study.judgement.cutoff.map(|cutoff| cutoff.hz),
        loudness: study.loudness.integrated.map(f64::from),
        album_loudness: None,
    }
    .hints()
}

#[cfg(test)]
mod tests {
    use std::{f64::consts::TAU, time::Instant};

    use png::{BitDepth, ColorType, Encoder};
    use resonate_codec::{DecodeStatus, Decoder, probe, probe_cover_art};
    use resonate_core::{AudioBuffer, Frames, Recording, Resumable};
    use resonate_sync::party::{PartyFinder, PartySong};

    use super::*;

    const RATE: u64 = 44_100;
    const CHANNELS: u64 = 2;
    const BITS: u64 = 16;
    const FRAMES_A_BLOCK: u64 = 4096;
    const BLOCKS: u64 = 22;
    const TONE_HZ: f64 = 997.0;
    const HALF_SCALE: f64 = 16_384.0;
    const STREAMINFO: u8 = 0;
    const VORBIS_COMMENT: u8 = 4;
    const PICTURE: u8 = 6;
    const LAST_BLOCK: u8 = 0x80;
    const FRONT_COVER: u32 = 3;
    const FIXED_BLOCKING: [u8; 2] = [0xFF, 0xF8];
    const A_4096_BLOCK_AT_44100: u8 = 0xC9;
    const TWO_CHANNELS_OF_16_BITS: u8 = 0x18;
    const VERBATIM: u8 = 0x02;
    const CRC8_POLYNOMIAL: u8 = 0x07;
    const CRC16_POLYNOMIAL: u16 = 0x8005;
    const REFERENCE_LUFS: f32 = -18.0;
    const LYRICS: &str = "every lamp you lit";
    const STUDIED_WITHIN: Duration = Duration::from_secs(60);

    fn crc8(bytes: &[u8]) -> u8 {
        bytes.iter().fold(0, |crc, byte| {
            (0..8).fold(crc ^ byte, |crc, _| {
                (crc << 1) ^ if crc & 0x80 == 0 { 0 } else { CRC8_POLYNOMIAL }
            })
        })
    }

    fn crc16(bytes: &[u8]) -> u16 {
        bytes.iter().fold(0, |crc, byte| {
            (0..8).fold(crc ^ (u16::from(*byte) << 8), |crc, _| {
                (crc << 1)
                    ^ if crc & 0x8000 == 0 {
                        0
                    } else {
                        CRC16_POLYNOMIAL
                    }
            })
        })
    }

    fn a_cover() -> Vec<u8> {
        let mut cover = Vec::new();

        let mut encoder = Encoder::new(&mut cover, 2, 2);

        encoder.set_color(ColorType::Rgb);
        encoder.set_depth(BitDepth::Eight);
        encoder
            .write_header()
            .expect("a header")
            .write_image_data(&[200, 40, 40, 40, 200, 40, 40, 40, 200, 200, 200, 40])
            .expect("the pixels");
        cover
    }

    fn metadata_block(kind: u8, last: bool, body: &[u8]) -> Vec<u8> {
        let length = u32::try_from(body.len())
            .expect("a small block")
            .to_be_bytes();
        let mut block = vec![if last { kind | LAST_BLOCK } else { kind }];

        block.extend_from_slice(&length[1..]);
        block.extend_from_slice(body);
        block
    }

    fn comments(tags: &[(&str, &str)]) -> Vec<u8> {
        let vendor = b"resonate";
        let mut body = u32::try_from(vendor.len())
            .expect("short")
            .to_le_bytes()
            .to_vec();

        body.extend_from_slice(vendor);
        body.extend_from_slice(&u32::try_from(tags.len()).expect("few").to_le_bytes());

        for (key, value) in tags {
            let comment = format!("{key}={value}");

            body.extend_from_slice(&u32::try_from(comment.len()).expect("short").to_le_bytes());
            body.extend_from_slice(comment.as_bytes());
        }
        body
    }

    fn picture(cover: &[u8]) -> Vec<u8> {
        let mime = b"image/png";
        let mut body = FRONT_COVER.to_be_bytes().to_vec();

        body.extend_from_slice(&u32::try_from(mime.len()).expect("short").to_be_bytes());
        body.extend_from_slice(mime);
        body.extend_from_slice(&0_u32.to_be_bytes());

        for figure in [2_u32, 2, 24, 0] {
            body.extend_from_slice(&figure.to_be_bytes());
        }

        body.extend_from_slice(&u32::try_from(cover.len()).expect("small").to_be_bytes());
        body.extend_from_slice(cover);
        body
    }

    fn tone(frame: u64) -> i16 {
        let phase = TAU * TONE_HZ * frame as f64 / RATE as f64;

        (HALF_SCALE * phase.sin()).round() as i16
    }

    fn a_tagged_flac(cover: &[u8]) -> Vec<u8> {
        let frames = FRAMES_A_BLOCK * BLOCKS;
        let block = u16::try_from(FRAMES_A_BLOCK)
            .expect("a block")
            .to_be_bytes();
        let mut streaminfo = Vec::new();

        streaminfo.extend_from_slice(&block);
        streaminfo.extend_from_slice(&block);
        streaminfo.extend_from_slice(&[0; 6]);
        streaminfo.extend_from_slice(
            &((RATE << 44) | ((CHANNELS - 1) << 41) | ((BITS - 1) << 36) | frames).to_be_bytes(),
        );
        streaminfo.extend_from_slice(&[0; 16]);

        let mut file = b"fLaC".to_vec();

        file.extend(metadata_block(STREAMINFO, false, &streaminfo));
        file.extend(metadata_block(
            VORBIS_COMMENT,
            false,
            &comments(&[
                ("TITLE", "Lamplight"),
                ("ARTIST", "The Host's Band"),
                ("LYRICS", LYRICS),
            ]),
        ));
        file.extend(metadata_block(PICTURE, true, &picture(cover)));

        for nth in 0..BLOCKS {
            let mut frame = FIXED_BLOCKING.to_vec();

            frame.extend_from_slice(&[
                A_4096_BLOCK_AT_44100,
                TWO_CHANNELS_OF_16_BITS,
                u8::try_from(nth).expect("a frame number under 128"),
            ]);
            frame.push(crc8(&frame));

            let subframe: Vec<u8> = [VERBATIM]
                .into_iter()
                .chain(
                    (0..FRAMES_A_BLOCK)
                        .flat_map(|at| tone(nth * FRAMES_A_BLOCK + at).to_be_bytes()),
                )
                .collect();

            for _ in 0..CHANNELS {
                frame.extend_from_slice(&subframe);
            }

            frame.extend_from_slice(&crc16(&frame).to_be_bytes());
            file.extend_from_slice(&frame);
        }
        file
    }

    fn playing() -> Sources {
        Sources::local()
            .and(Arc::new(PartyStreamedFiles::new()))
            .hinted_by(Arc::new(PartyHinted::over(None)))
    }

    fn hinted_within(sources: &Sources, location: &MediaLocation) -> TrackHints {
        let deadline = Instant::now() + STUDIED_WITHIN;

        loop {
            let hints = sources.hints(location, None);

            if hints.true_peak.is_some() || Instant::now() > deadline {
                return hints;
            }

            thread::sleep(Duration::from_millis(50));
        }
    }

    #[test]
    fn a_song_streamed_whole_is_studied_once_and_opens_hinted_with_its_peak_and_loudness() {
        let here = StreamedHere::begun();
        let sources = playing();
        let streamed =
            PartyStreamed::held_whole(7, Some("flac".to_owned()), &a_tagged_flac(&a_cover()));

        let location = queued(streamed.clone()).expect("queued at the party");
        let hints = hinted_within(&sources, &location);
        let studied = here.streamed.studied(7).expect("the song studied");

        let peak = hints.true_peak.expect("the peak measured").get();
        let gain = hints.measured.track.expect("the loudness measured").get();
        let loudness = studied.loudness.integrated.expect("an integrated loudness");

        assert!((0.49..0.55).contains(&peak), "the true peak read {peak}");
        assert!((loudness + 6.0).abs() < 1.0, "the loudness read {loudness}");
        assert!((gain - (REFERENCE_LUFS - loudness)).abs() < 0.01);

        assert_eq!(queued(streamed), Some(location.clone()));
        assert!(Arc::ptr_eq(
            &studied,
            &here.streamed.studied(7).expect("still studied")
        ));
        assert_eq!(sources.hints(&location, None), hints);
    }

    #[test]
    fn nothing_measured_or_streamed_outlives_the_party() {
        let here = StreamedHere::begun();
        let sources = playing();
        let streamed =
            PartyStreamed::held_whole(3, Some("flac".to_owned()), &a_tagged_flac(&a_cover()));

        let location = queued(streamed).expect("queued at the party");

        hinted_within(&sources, &location);
        drop(here);

        assert_eq!(sources.hints(&location, None), TrackHints::default());
        assert!(sources.open(&location).is_err());
        assert_eq!(queued(PartyStreamed::held_whole(4, None, &[0; 16])), None);
    }

    #[test]
    fn a_streamed_song_shows_its_tags_cover_and_carried_lyrics_as_a_song_played_in_place() {
        let _here = StreamedHere::begun();
        let sources = playing();
        let cover = a_cover();
        let streamed =
            PartyStreamed::held_whole(9, Some("flac".to_owned()), &a_tagged_flac(&cover));

        let location = queued(streamed).expect("queued at the party");
        let info = probe(&sources, &location).expect("the song probed off its head");
        let art = probe_cover_art(&sources, &location)
            .expect("the pictures read")
            .expect("a cover");

        assert_eq!(location.to_uri(), "party:9.flac");
        assert_eq!(info.tags.title.as_deref(), Some("Lamplight"));
        assert_eq!(info.tags.artist.as_deref(), Some("The Host's Band"));
        assert_eq!(info.tags.lyrics.as_deref(), Some(LYRICS));
        assert_eq!(art.bytes, cover);
    }

    #[test]
    fn a_cut_streamed_is_queued_as_its_span_and_heard_as_the_cut_alone() {
        let _here = StreamedHere::begun();
        let sources = playing();
        let span = FrameSpan::between(Frames(FRAMES_A_BLOCK * 4), Frames(FRAMES_A_BLOCK * 9));
        let streamed =
            PartyStreamed::held_whole(5, Some("flac".to_owned()), &a_tagged_flac(&a_cover()))
                .cut_to(span);
        let finder = crate::party::Finder {
            library: None,
            services: Vec::new(),
        };
        let song = PartySong {
            row: 5,
            recording: Recording {
                mbid: None,
                title: "Lamplight".to_owned(),
                artist: "The Host's Band".to_owned(),
                album: String::new(),
                length: None,
            },
            isrc: None,
        };

        let Resumable {
            location,
            span: queued_as,
            ..
        } = finder
            .streamed(&song, streamed)
            .expect("queued at the party");
        let (mut decoder, info) =
            Decoder::open_span(&sources, &location, span).expect("the cut opens");
        let mut block = AudioBuffer::empty(info.spec);
        let mut heard = 0;

        while decoder.next_block(&mut block).expect("a block decoded") != DecodeStatus::EndOfStream
        {
            heard += u64::try_from(block.frames()).expect("a count");
        }

        assert_eq!(queued_as, Some(span));
        assert_eq!(info.duration, Some(Frames(FRAMES_A_BLOCK * 5)));
        assert_eq!(heard, FRAMES_A_BLOCK * 5);
    }
}
