use std::{
    collections::BTreeMap,
    io::{self, Read, Seek, SeekFrom},
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    thread,
    time::Duration,
};

use parking_lot::{Mutex, RwLock};
use resonate_analysis::{Study, Watching};
use resonate_codec::{FormatHint, Hinting, Media, MediaProvider, MediaStream, Sources, Walked};
use resonate_core::{FrameSpan, Gain, MediaLocation, Recording, SourceId, TrackHints};
use resonate_engine::QueueItem;
use resonate_library::StudiedHints;
use resonate_sync::party::{PartySong, PartyStreamed, StreamedReader};

use crate::Track;

mod shown;

use shown::Looked;
pub(crate) use shown::streamed_key_of;

const STREAMED_SOURCE: &str = "party";

const WHOLE_LOOKED_FOR_EVERY: Duration = Duration::from_secs(1);

#[derive(Clone)]
enum Measure {
    Measuring,
    Studied(Arc<Study>),
    Unmeasurable,
}

#[derive(Default)]
struct Streamed {
    songs: Mutex<BTreeMap<u64, PartyStreamed>>,
    named: Mutex<BTreeMap<u64, Recording>>,
    measured: Mutex<BTreeMap<u64, Measure>>,
    indices: Mutex<BTreeMap<u64, u64>>,
    looked: Mutex<BTreeMap<u64, Arc<Looked>>>,
    ended: AtomicBool,
}

impl Streamed {
    fn has_ended(&self) -> bool {
        self.ended.load(Ordering::Acquire)
    }

    fn hold(self: &Arc<Self>, song: &PartySong, streamed: PartyStreamed) {
        let row = streamed.row();

        {
            let mut songs = self.songs.lock();

            songs.retain(|_, held| !held.let_go());
            songs.insert(row, streamed.clone());
        }

        self.named.lock().insert(row, song.recording.clone());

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

    fn named(&self, row: u64) -> Option<Recording> {
        self.named.lock().get(&row).cloned()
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

#[derive(Default)]
pub(crate) struct PartyStreaming {
    now: RwLock<Option<Arc<Streamed>>>,
    parties: AtomicU64,
}

impl PartyStreaming {
    pub(crate) fn begun(self: &Arc<Self>) -> StreamedHere {
        let streamed = Arc::new(Streamed::default());

        self.parties.fetch_add(1, Ordering::AcqRel);
        *self.now.write() = Some(Arc::clone(&streamed));
        StreamedHere {
            streaming: Arc::clone(self),
            streamed,
        }
    }

    pub(crate) fn playing_from(
        self: &Arc<Self>,
        sources: Sources,
        hinting: Option<Arc<dyn Hinting>>,
    ) -> Sources {
        sources
            .and(Arc::new(PartyStreamedFiles {
                source: streamed_source(),
                streaming: Arc::clone(self),
            }))
            .hinted_by(Arc::new(PartyHinted {
                inner: hinting,
                streaming: Arc::clone(self),
            }))
    }

    pub(crate) fn queued(
        &self,
        song: &PartySong,
        streamed: PartyStreamed,
    ) -> Option<MediaLocation> {
        let here = self.streaming_now()?;
        let location = location_of(&streamed);

        here.hold(song, streamed);
        Some(location)
    }

    pub(crate) fn track_of(&self, item: &QueueItem) -> Track {
        let row = row_streamed_at(&item.location);
        let named = row.and_then(|row| self.streaming_now()?.named(row));
        let track = match named {
            Some(recording) => Track {
                uri: item.location.to_uri(),
                name: recording.title.clone(),
                title: recording.title,
                artist: recording.artist,
                album: recording.album,
                duration_ms: recording.length.map_or(0, |length| {
                    u64::try_from(length.as_millis()).unwrap_or(u64::MAX)
                }),
                art_revision: row.map_or(0, |row| self.revision_of(row)),
                ..Track::default()
            },
            None => Track::gone(&item.location),
        };

        Track {
            queue_id: Some(item.id.get()),
            ..track
        }
    }

    fn streaming_now(&self) -> Option<Arc<Streamed>> {
        self.now.read().clone()
    }

    #[cfg(test)]
    fn studied(&self, row: u64) -> Option<Arc<Study>> {
        self.streaming_now()?.studied(row)
    }

    #[cfg(test)]
    pub(crate) fn held(&self, row: u64) -> Option<PartyStreamed> {
        self.streaming_now()?.held(row)
    }
}

pub(crate) struct StreamedHere {
    streaming: Arc<PartyStreaming>,
    streamed: Arc<Streamed>,
}

impl Drop for StreamedHere {
    fn drop(&mut self) {
        self.streamed.ended.store(true, Ordering::Release);

        let mut now = self.streaming.now.write();

        if now
            .as_ref()
            .is_some_and(|held| Arc::ptr_eq(held, &self.streamed))
        {
            *now = None;
        }
    }
}

pub(crate) fn names(location: &MediaLocation) -> bool {
    location.source().as_str() == STREAMED_SOURCE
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

struct PartyStreamedFiles {
    source: SourceId,
    streaming: Arc<PartyStreaming>,
}

impl MediaProvider for PartyStreamedFiles {
    fn source(&self) -> &SourceId {
        &self.source
    }

    fn open(&self, location: &MediaLocation) -> resonate_codec::Result<Media> {
        row_streamed_at(location)
            .and_then(|row| self.streaming.streaming_now()?.held(row))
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

struct PartyHinted {
    inner: Option<Arc<dyn Hinting>>,
    streaming: Arc<PartyStreaming>,
}

impl Hinting for PartyHinted {
    fn hints(&self, location: &MediaLocation, span: Option<FrameSpan>) -> TrackHints {
        if let Some(row) = row_streamed_at(location) {
            return self
                .streaming
                .streaming_now()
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

    use resonate_core::TrackId;

    use super::*;

    const RATE: u32 = 44_100;
    const CHANNELS: u16 = 2;
    const BITS: u16 = 16;
    const FRAMES: u32 = 90_000;
    const TONE_HZ: f64 = 997.0;
    const HALF_SCALE: f64 = 16_384.0;
    const REFERENCE_LUFS: f32 = -18.0;
    const STUDIED_WITHIN: Duration = Duration::from_secs(60);

    fn tone(frame: u32) -> i16 {
        let phase = TAU * TONE_HZ * f64::from(frame) / f64::from(RATE);

        (HALF_SCALE * phase.sin()).round() as i16
    }

    fn a_tone() -> Vec<u8> {
        let block_align = CHANNELS * BITS / 8;
        let data: Vec<u8> = (0..FRAMES)
            .flat_map(|frame| {
                let sample = tone(frame).to_le_bytes();
                [sample, sample].concat()
            })
            .collect();
        let mut format = Vec::new();

        format.extend_from_slice(&1_u16.to_le_bytes());
        format.extend_from_slice(&CHANNELS.to_le_bytes());
        format.extend_from_slice(&RATE.to_le_bytes());
        format.extend_from_slice(&(RATE * u32::from(block_align)).to_le_bytes());
        format.extend_from_slice(&block_align.to_le_bytes());
        format.extend_from_slice(&BITS.to_le_bytes());

        let mut body = b"WAVE".to_vec();

        for (id, payload) in [(b"fmt ", &format), (b"data", &data)] {
            body.extend_from_slice(id);
            body.extend_from_slice(&u32::try_from(payload.len()).expect("short").to_le_bytes());
            body.extend_from_slice(payload);
        }

        let mut file = b"RIFF".to_vec();

        file.extend_from_slice(&u32::try_from(body.len()).expect("short").to_le_bytes());
        file.extend_from_slice(&body);
        file
    }

    fn a_song(row: u64, title: &str) -> PartySong {
        PartySong {
            row,
            recording: Recording {
                mbid: None,
                title: title.to_owned(),
                artist: "The Host's Band".to_owned(),
                album: "Lamplight".to_owned(),
                length: Some(Duration::from_millis(2_041)),
            },
            isrc: None,
        }
    }

    fn playing(streaming: &Arc<PartyStreaming>) -> Sources {
        streaming.playing_from(Sources::local(), None)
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
        let streaming = Arc::new(PartyStreaming::default());
        let _here = streaming.begun();
        let sources = playing(&streaming);
        let streamed = PartyStreamed::held_whole(7, Some("wav".to_owned()), &a_tone());

        let location = streaming
            .queued(&a_song(7, "Lamplight"), streamed.clone())
            .expect("queued at the party");
        let hints = hinted_within(&sources, &location);
        let studied = streaming.studied(7).expect("the song studied");

        let peak = hints.true_peak.expect("the peak measured").get();
        let gain = hints.measured.track.expect("the loudness measured").get();
        let loudness = studied.loudness.integrated.expect("an integrated loudness");

        assert_eq!(location.to_uri(), "party:7.wav");
        assert!((0.49..0.55).contains(&peak), "the true peak read {peak}");
        assert!((loudness + 6.0).abs() < 1.0, "the loudness read {loudness}");
        assert!((gain - (REFERENCE_LUFS - loudness)).abs() < 0.01);

        assert_eq!(
            streaming.queued(&a_song(7, "Lamplight"), streamed),
            Some(location.clone())
        );
        assert!(Arc::ptr_eq(
            &studied,
            &streaming.studied(7).expect("still studied")
        ));
        assert_eq!(sources.hints(&location, None), hints);
    }

    #[test]
    fn nothing_measured_or_streamed_outlives_the_party() {
        let streaming = Arc::new(PartyStreaming::default());
        let here = streaming.begun();
        let sources = playing(&streaming);
        let streamed = PartyStreamed::held_whole(3, Some("wav".to_owned()), &a_tone());

        let location = streaming
            .queued(&a_song(3, "Lamplight"), streamed)
            .expect("queued at the party");

        hinted_within(&sources, &location);
        drop(here);

        assert_eq!(sources.hints(&location, None), TrackHints::default());
        assert!(sources.open(&location).is_err());
        assert_eq!(
            streaming.queued(
                &a_song(4, "Ember"),
                PartyStreamed::held_whole(4, None, &[0; 16])
            ),
            None
        );
    }

    #[test]
    fn a_streamed_row_is_shown_by_the_names_the_host_told_and_plays_the_hosts_bytes() {
        let streaming = Arc::new(PartyStreaming::default());
        let _here = streaming.begun();
        let sources = playing(&streaming);
        let bytes = a_tone();

        let location = streaming
            .queued(
                &a_song(9, "Lamplight"),
                PartyStreamed::held_whole(9, Some("wav".to_owned()), &bytes),
            )
            .expect("queued at the party");
        let item = QueueItem::whole(TrackId::new(5).expect("an id"), location.clone());
        let stranger = QueueItem::whole(
            TrackId::new(6).expect("an id"),
            MediaLocation::new(streamed_source(), "10.wav"),
        );
        let mut heard = Vec::new();

        sources
            .open(&location)
            .expect("the streamed song opened")
            .stream
            .read_to_end(&mut heard)
            .expect("the song read");

        let shown = streaming.track_of(&item);
        let unknown = streaming.track_of(&stranger);

        assert_eq!(heard, bytes);
        assert_eq!(
            (
                shown.title.as_str(),
                shown.artist.as_str(),
                shown.album.as_str()
            ),
            ("Lamplight", "The Host's Band", "Lamplight")
        );
        assert_eq!(shown.duration_ms, 2_041);
        assert_eq!(shown.uri, "party:9.wav");
        assert_eq!(shown.queue_id, Some(5));
        assert_eq!(unknown.title, "party:10.wav");
        assert_eq!(unknown.queue_id, Some(6));
        assert!(names(&location));
        assert!(!names(&MediaLocation::new(
            SourceId::new("content").expect("a scheme"),
            "//test/a.wav"
        )));
    }
}
