use std::{
    cmp::min,
    fs::{self, File},
    io::{self, Read, Seek, SeekFrom},
    mem,
    path::{Path, PathBuf},
    sync::{Arc, mpsc},
    thread,
    time::{Duration, SystemTime},
};

use parking_lot::Mutex;
use resonate_core::{FrameSpan, Gain, MediaLocation, SourceId, TrackHints};

use crate::{CoverArt, Error, Result, TagSet, spool::Spool, walked::Walked};

pub trait MediaStream: Read + Seek + Send + Sync {
    fn is_seekable(&self) -> bool;

    fn byte_len(&self) -> Option<u64>;

    fn is_live(&self) -> bool {
        false
    }

    fn spool(&self) -> Option<Arc<Spool>> {
        None
    }
}

#[derive(Clone, Debug, Hash, PartialEq, Eq)]
pub enum FormatHint {
    Extension(Box<str>),
    MediaType(Box<str>),
}

impl FormatHint {
    pub(crate) fn of(location: &MediaLocation) -> Option<Self> {
        location
            .extension()
            .map(|extension| Self::Extension(Box::from(extension)))
    }
}

pub struct Media {
    pub stream: Box<dyn MediaStream>,
    pub hint: Option<FormatHint>,
}

pub trait MediaProvider: Send + Sync {
    fn source(&self) -> &SourceId;

    fn open(&self, location: &MediaLocation) -> Result<Media>;

    fn kept_on_this_device(&self) -> bool {
        false
    }
}

pub struct Reading<R> {
    inner: R,
    len: Option<u64>,
}

impl<R: Read + Seek> Reading<R> {
    pub fn new(mut inner: R) -> Self {
        let len = measure(&mut inner);
        Self { inner, len }
    }
}

fn measure<R: Seek>(reader: &mut R) -> Option<u64> {
    let here = reader.stream_position().ok()?;
    let end = reader.seek(SeekFrom::End(0)).ok()?;

    reader.seek(SeekFrom::Start(here)).ok()?;
    Some(end)
}

impl<R: Read> Read for Reading<R> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        self.inner.read(buf)
    }
}

impl<R: Seek> Seek for Reading<R> {
    fn seek(&mut self, to: SeekFrom) -> io::Result<u64> {
        self.inner.seek(to)
    }
}

impl<R: Read + Seek + Send + Sync> MediaStream for Reading<R> {
    fn is_seekable(&self) -> bool {
        self.len.is_some()
    }

    fn byte_len(&self) -> Option<u64> {
        self.len
    }
}

pub(crate) struct Replaying {
    head: Vec<u8>,
    at: usize,
    inner: Box<dyn MediaStream>,
}

impl Replaying {
    pub(crate) fn over(inner: Box<dyn MediaStream>, head: Vec<u8>) -> Self {
        Self { head, at: 0, inner }
    }
}

impl Read for Replaying {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let Some(replaying) = self.head.get(self.at..) else {
            return self.inner.read(buf);
        };

        if replaying.is_empty() {
            return self.inner.read(buf);
        }

        let taken = min(replaying.len(), buf.len());
        let (Some(from), Some(into)) = (replaying.get(..taken), buf.get_mut(..taken)) else {
            return Ok(0);
        };

        into.copy_from_slice(from);
        self.at = self.at.saturating_add(taken);
        Ok(taken)
    }
}

impl Seek for Replaying {
    fn seek(&mut self, _: SeekFrom) -> io::Result<u64> {
        Err(io::Error::new(
            io::ErrorKind::Unsupported,
            "this source cannot seek",
        ))
    }
}

impl MediaStream for Replaying {
    fn is_seekable(&self) -> bool {
        false
    }

    fn byte_len(&self) -> Option<u64> {
        None
    }
}

pub struct LocalFiles {
    source: SourceId,
}

impl Default for LocalFiles {
    fn default() -> Self {
        Self {
            source: SourceId::local(),
        }
    }
}

impl MediaProvider for LocalFiles {
    fn source(&self) -> &SourceId {
        &self.source
    }

    fn kept_on_this_device(&self) -> bool {
        true
    }

    fn open(&self, location: &MediaLocation) -> Result<Media> {
        let path = location.as_path().ok_or_else(|| Error::LocatorNotUsable {
            location: location.clone(),
        })?;
        let file = File::open(path).map_err(|source| Error::Io {
            location: location.clone(),
            source,
        })?;

        Ok(Media {
            stream: Box::new(Reading::new(file)),
            hint: FormatHint::of(location),
        })
    }
}

pub trait StandIn: Send + Sync {
    fn stands_in(&self, location: &MediaLocation, span: Option<FrameSpan>) -> Option<StoodIn>;
}

pub trait Hinting: Send + Sync {
    fn hints(&self, location: &MediaLocation, span: Option<FrameSpan>) -> TrackHints;

    fn walked(&self, _location: &MediaLocation) -> Option<Walked> {
        None
    }

    fn measured(&self, _location: &MediaLocation, _span: Option<FrameSpan>, _peak: Gain) {}
}

pub trait Covers: Send + Sync {
    fn cover(&self, _location: &MediaLocation, _span: Option<FrameSpan>) -> Option<CoverArt> {
        None
    }

    fn fallback(&self, _location: &MediaLocation, _span: Option<FrameSpan>) -> Option<CoverArt> {
        None
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct StoodIn {
    pub location: MediaLocation,
    pub tags: TagSet,
    pub bits: Option<u8>,
}

impl StoodIn {
    pub(crate) fn told_over(self, info: &mut crate::MediaInfo) {
        info.tags = self.tags;
        info.cue = None;

        if let Some(bits) = self.bits {
            info.bits_per_coded_sample = Some(bits);
        }
    }
}

pub struct Sources {
    providers: Vec<Arc<dyn MediaProvider>>,
    stand_in: Option<Arc<dyn StandIn>>,
    hinting: Option<Arc<dyn Hinting>>,
    covers: Option<Arc<dyn Covers>>,
    opened_within: Duration,
    read_within: Duration,
    spool_folder: Option<PathBuf>,
}

impl Sources {
    pub const OPENED_WITHIN: Duration = Duration::from_secs(5);
    pub const READ_WITHIN: Duration = Duration::from_secs(5);

    pub fn local() -> Self {
        Self {
            providers: vec![Arc::new(LocalFiles::default())],
            stand_in: None,
            hinting: None,
            covers: None,
            opened_within: Self::OPENED_WITHIN,
            read_within: Self::READ_WITHIN,
            spool_folder: None,
        }
    }

    #[must_use]
    pub fn spooling_under(mut self, folder: PathBuf) -> Self {
        self.spool_folder = Some(folder);
        self
    }

    pub(crate) fn spool_folder(&self) -> Option<&Path> {
        self.spool_folder.as_deref()
    }

    #[must_use]
    pub const fn opening_within(mut self, within: Duration) -> Self {
        self.opened_within = within;
        self
    }

    #[must_use]
    pub const fn reading_within(mut self, within: Duration) -> Self {
        self.read_within = within;
        self
    }

    #[must_use]
    pub fn standing_in(mut self, stand_in: Arc<dyn StandIn>) -> Self {
        self.stand_in = Some(stand_in);
        self
    }

    #[must_use]
    pub fn hinted_by(mut self, hinting: Arc<dyn Hinting>) -> Self {
        self.hinting = Some(hinting);
        self
    }

    #[must_use]
    pub fn covered_by(mut self, covers: Arc<dyn Covers>) -> Self {
        self.covers = Some(covers);
        self
    }

    pub fn cover(&self, location: &MediaLocation, span: Option<FrameSpan>) -> Option<CoverArt> {
        self.covers.as_ref()?.cover(location, span)
    }

    pub fn fallback_cover(
        &self,
        location: &MediaLocation,
        span: Option<FrameSpan>,
    ) -> Option<CoverArt> {
        self.covers.as_ref()?.fallback(location, span)
    }

    pub fn walked(&self, location: &MediaLocation) -> Option<Walked> {
        let walked = self
            .hinting
            .as_ref()
            .and_then(|hinting| hinting.walked(location))?;

        walked.believed_at(live_stamp(location)).then_some(walked)
    }

    pub fn hints(&self, location: &MediaLocation, span: Option<FrameSpan>) -> TrackHints {
        self.hinting
            .as_ref()
            .map_or_else(TrackHints::default, |hinting| hinting.hints(location, span))
    }

    pub fn measured(&self, location: &MediaLocation, span: Option<FrameSpan>, peak: Gain) {
        if let Some(hinting) = &self.hinting {
            hinting.measured(location, span, peak);
        }
    }

    pub(crate) fn stood_in(
        &self,
        location: &MediaLocation,
        span: Option<FrameSpan>,
    ) -> Option<StoodIn> {
        self.stand_in.as_ref()?.stands_in(location, span)
    }

    #[must_use]
    pub fn and(mut self, provider: Arc<dyn MediaProvider>) -> Self {
        self.providers
            .retain(|held| held.source() != provider.source());
        self.providers.push(provider);
        self
    }

    pub fn names(&self) -> Vec<SourceId> {
        self.providers
            .iter()
            .map(|provider| provider.source().clone())
            .collect()
    }

    pub fn provider(&self, source: &SourceId) -> Option<&dyn MediaProvider> {
        self.providers
            .iter()
            .find(|provider| provider.source() == source)
            .map(AsRef::as_ref)
    }

    pub fn kept_on_this_device(&self, location: &MediaLocation) -> bool {
        self.provider(location.source())
            .is_some_and(MediaProvider::kept_on_this_device)
    }

    pub fn open(&self, location: &MediaLocation) -> Result<Media> {
        let Some(provider) = self
            .providers
            .iter()
            .find(|provider| provider.source() == location.source())
        else {
            return Err(Error::NoSuchSource {
                location: location.clone(),
            });
        };

        if provider.source() == &SourceId::local() {
            return provider.open(location);
        }

        let Media { stream, hint } =
            opened_within(Arc::clone(provider), location, self.opened_within)?;

        if stream.spool().is_some() {
            return Ok(Media { stream, hint });
        }
        Ok(Media {
            stream: Deadlined::over(stream, self.read_within),
            hint,
        })
    }
}

fn live_stamp(location: &MediaLocation) -> Option<SystemTime> {
    fs::metadata(location.as_path()?).ok()?.modified().ok()
}

const LARGEST_READ_ASKED: usize = 1 << 20;

enum Asked {
    Read { buffer: Vec<u8>, len: usize },
    Seek(SeekFrom),
}

enum Answered {
    Read {
        buffer: Vec<u8>,
        read: io::Result<usize>,
    },
    Seek(io::Result<u64>),
}

struct Deadlined {
    asks: mpsc::Sender<Asked>,
    answers: Mutex<mpsc::Receiver<Answered>>,
    within: Duration,
    seekable: bool,
    live: bool,
    len: Option<u64>,
    stalled: bool,
    spare: Vec<u8>,
}

impl Deadlined {
    fn over(inner: Box<dyn MediaStream>, within: Duration) -> Box<dyn MediaStream> {
        let seekable = inner.is_seekable();
        let live = inner.is_live();
        let len = inner.byte_len();
        let (asks, asked) = mpsc::channel();
        let (answer, answers) = mpsc::channel();
        let handed = Arc::new(Mutex::new(Some(inner)));
        let taken = Arc::clone(&handed);

        let spawned = thread::Builder::new()
            .name("resonate-read".to_owned())
            .spawn(move || {
                let Some(mut inner) = taken.lock().take() else {
                    return;
                };

                drop(taken);
                serve_the_reads(inner.as_mut(), &asked, &answer);
            });

        if let Err(error) = spawned {
            tracing::warn!(%error, "no thread could be started to read a stream, so it is read here");

            if let Some(inner) = handed.lock().take() {
                return inner;
            }
        }
        Box::new(Self {
            asks,
            answers: Mutex::new(answers),
            within,
            seekable,
            live,
            len,
            stalled: false,
            spare: Vec::new(),
        })
    }

    fn ask(&mut self, asked: Asked) -> io::Result<Answered> {
        if self.stalled {
            return Err(stalled());
        }

        if self.asks.send(asked).is_err() {
            self.stalled = true;
            return Err(stalled());
        }

        let answered = self.answers.lock().recv_timeout(self.within);
        answered.map_err(|_| {
            self.stalled = true;
            stalled()
        })
    }
}

fn stalled() -> io::Error {
    io::Error::new(
        io::ErrorKind::TimedOut,
        "the source did not answer a read in time",
    )
}

fn serve_the_reads(
    inner: &mut dyn MediaStream,
    asked: &mpsc::Receiver<Asked>,
    answer: &mpsc::Sender<Answered>,
) {
    while let Ok(asked) = asked.recv() {
        let answered = match asked {
            Asked::Read { mut buffer, len } => {
                buffer.resize(len, 0);

                let read = inner.read(&mut buffer);
                Answered::Read { buffer, read }
            }

            Asked::Seek(to) => Answered::Seek(inner.seek(to)),
        };

        if answer.send(answered).is_err() {
            return;
        }
    }
}

impl Read for Deadlined {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if buf.is_empty() {
            return Ok(0);
        }

        let asked = Asked::Read {
            buffer: mem::take(&mut self.spare),
            len: buf.len().min(LARGEST_READ_ASKED),
        };
        match self.ask(asked)? {
            Answered::Read { buffer, read } => {
                let taken = min(read?, buf.len());

                buf[..taken].copy_from_slice(&buffer[..taken]);
                self.spare = buffer;
                Ok(taken)
            }

            Answered::Seek(_) => Err(stalled()),
        }
    }
}

impl Seek for Deadlined {
    fn seek(&mut self, to: SeekFrom) -> io::Result<u64> {
        match self.ask(Asked::Seek(to))? {
            Answered::Seek(landed) => landed,
            Answered::Read { .. } => Err(stalled()),
        }
    }
}

impl MediaStream for Deadlined {
    fn is_seekable(&self) -> bool {
        self.seekable
    }

    fn byte_len(&self) -> Option<u64> {
        self.len
    }

    fn is_live(&self) -> bool {
        self.live
    }
}

fn opened_within(
    provider: Arc<dyn MediaProvider>,
    location: &MediaLocation,
    within: Duration,
) -> Result<Media> {
    let (answer, answered) = mpsc::sync_channel(1);
    let asked = location.clone();
    let inline = Arc::clone(&provider);

    let spawned = thread::Builder::new()
        .name("resonate-open".to_owned())
        .spawn(move || {
            let opened = provider.open(&asked);

            if answer.send(opened).is_err() {
                tracing::debug!(location = %asked, "a provider answered after it was given up on");
            }
        });

    if let Err(error) = spawned {
        tracing::warn!(%error, "no thread could be started to wait on a provider, so it is asked here");
        return inline.open(location);
    }
    answered
        .recv_timeout(within)
        .unwrap_or(Err(Error::OpenTookTooLong {
            location: location.clone(),
            waited: within,
        }))
}

impl Default for Sources {
    fn default() -> Self {
        Self::local()
    }
}

#[cfg(test)]
mod tests {
    use std::io::Cursor;

    use resonate_core::Locator;

    use super::*;

    struct Held {
        source: SourceId,
    }

    impl MediaProvider for Held {
        fn source(&self) -> &SourceId {
            &self.source
        }

        fn open(&self, _location: &MediaLocation) -> Result<Media> {
            Ok(Media {
                stream: Box::new(Reading::new(Cursor::new(b"held".to_vec()))),
                hint: None,
            })
        }
    }

    fn named(name: &str) -> SourceId {
        SourceId::new(name).expect("a lowercase name")
    }

    #[test]
    fn a_registry_starts_with_the_local_files_and_nothing_else() {
        let sources = Sources::local();

        assert_eq!(sources.names(), vec![SourceId::local()]);
        assert!(sources.provider(&named("subsonic")).is_none());
    }

    #[test]
    fn a_location_no_provider_answers_for_is_refused_by_name() {
        let location = MediaLocation::new(named("subsonic"), "track/1");

        let opened = Sources::local().open(&location);

        assert!(matches!(opened, Err(Error::NoSuchSource { .. })));
    }

    #[test]
    fn a_registered_provider_is_the_one_its_own_locations_reach() {
        let sources = Sources::local().and(Arc::new(Held {
            source: named("subsonic"),
        }));
        let location = MediaLocation::new(named("subsonic"), "track/1");

        let mut media = sources.open(&location).expect("the provider answers");
        let mut held = String::new();

        media.stream.read_to_string(&mut held).expect("it reads");

        assert_eq!(held, "held");
        assert_eq!(sources.names().len(), 2);
    }

    #[test]
    fn registering_a_source_twice_replaces_it_rather_than_shadowing_it() {
        let sources = Sources::local()
            .and(Arc::new(LocalFiles::default()))
            .and(Arc::new(Held {
                source: named("subsonic"),
            }));

        assert_eq!(sources.names(), vec![SourceId::local(), named("subsonic")]);
    }

    #[test]
    fn the_local_provider_refuses_a_locator_that_is_not_a_path() {
        let location = MediaLocation::new(SourceId::local(), "track/1");

        let opened = LocalFiles::default().open(&location);

        assert!(matches!(opened, Err(Error::LocatorNotUsable { .. })));
        assert_eq!(location.locator().as_key(), Some("track/1"));
        assert!(matches!(location.locator(), Locator::Key(_)));
    }

    struct Stalled {
        source: SourceId,
        for_as_long_as: std::time::Duration,
    }

    impl MediaProvider for Stalled {
        fn source(&self) -> &SourceId {
            &self.source
        }

        fn open(&self, _: &MediaLocation) -> Result<Media> {
            thread::sleep(self.for_as_long_as);
            Ok(Media {
                stream: Box::new(Reading::new(Cursor::new(Vec::new()))),
                hint: None,
            })
        }
    }

    #[test]
    fn a_provider_that_does_not_answer_in_time_is_given_up_on_and_one_that_does_is_heard() {
        let source = SourceId::new("elsewhere").expect("a nameable source");
        let location = MediaLocation::new(source.clone(), "a track");
        let within = Duration::from_millis(50);

        let slow = Sources::local()
            .opening_within(within)
            .and(Arc::new(Stalled {
                source: source.clone(),
                for_as_long_as: Duration::from_secs(2),
            }));

        let asked = std::time::Instant::now();

        assert!(matches!(
            slow.open(&location),
            Err(Error::OpenTookTooLong { waited, .. }) if waited == within
        ));
        assert!(
            asked.elapsed() < Duration::from_secs(1),
            "the open was waited on"
        );

        let quick = Sources::local()
            .opening_within(Duration::from_secs(2))
            .and(Arc::new(Stalled {
                source,
                for_as_long_as: Duration::ZERO,
            }));

        assert!(quick.open(&location).is_ok());
    }

    struct StallsAfter {
        head: Cursor<Vec<u8>>,
        then_for: Duration,
    }

    impl Read for StallsAfter {
        fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
            let read = self.head.read(buf)?;

            if read == 0 {
                thread::sleep(self.then_for);
            }
            Ok(read)
        }
    }

    impl Seek for StallsAfter {
        fn seek(&mut self, to: SeekFrom) -> io::Result<u64> {
            self.head.seek(to)
        }
    }

    struct Trickles {
        source: SourceId,
    }

    impl MediaProvider for Trickles {
        fn source(&self) -> &SourceId {
            &self.source
        }

        fn open(&self, _: &MediaLocation) -> Result<Media> {
            Ok(Media {
                stream: Box::new(Reading::new(StallsAfter {
                    head: Cursor::new(b"held".to_vec()),
                    then_for: Duration::from_secs(2),
                })),
                hint: None,
            })
        }
    }

    #[test]
    fn a_read_that_does_not_answer_in_time_fails_and_leaves_the_stream_stalled() {
        let source = SourceId::new("elsewhere").expect("a nameable source");
        let location = MediaLocation::new(source.clone(), "a track");
        let sources = Sources::local()
            .reading_within(Duration::from_millis(50))
            .and(Arc::new(Trickles { source }));

        let mut media = sources.open(&location).expect("the provider answers");

        assert!(media.stream.is_seekable());
        assert_eq!(media.stream.byte_len(), Some(4));

        let mut held = [0_u8; 4];

        media
            .stream
            .read_exact(&mut held)
            .expect("the head arrives");

        assert_eq!(&held, b"held");
        assert_eq!(media.stream.seek(SeekFrom::Start(1)).ok(), Some(1));

        media
            .stream
            .seek(SeekFrom::End(0))
            .expect("the end is reached");

        let asked = std::time::Instant::now();
        let stalled = media.stream.read(&mut held);

        assert!(matches!(stalled, Err(error) if error.kind() == io::ErrorKind::TimedOut));
        assert!(
            asked.elapsed() < Duration::from_secs(1),
            "the stalled read was waited on"
        );
        assert!(media.stream.seek(SeekFrom::Start(0)).is_err());
    }

    struct Bytes {
        source: SourceId,
        bytes: Vec<u8>,
    }

    impl MediaProvider for Bytes {
        fn source(&self) -> &SourceId {
            &self.source
        }

        fn open(&self, _: &MediaLocation) -> Result<Media> {
            Ok(Media {
                stream: Box::new(Reading::new(Cursor::new(self.bytes.clone()))),
                hint: None,
            })
        }
    }

    struct Walks(Option<Walked>);

    impl Hinting for Walks {
        fn hints(&self, _: &MediaLocation, _: Option<FrameSpan>) -> TrackHints {
            TrackHints::default()
        }

        fn walked(&self, _: &MediaLocation) -> Option<Walked> {
            self.0.clone()
        }
    }

    fn a_variable_rate_stream() -> Vec<u8> {
        let mut file = Vec::new();

        for (header, length, count) in [
            ([0xff, 0xfb, 0x10, 0x00], 104, 40),
            ([0xff, 0xfb, 0xe0, 0x00], 1_044, 60),
        ] {
            for _ in 0..count {
                file.extend_from_slice(&header);
                file.resize(file.len() + length - header.len(), 0);
            }
        }
        file
    }

    fn duration_through(bytes: &[u8], walked: Option<Walked>) -> Option<resonate_core::Frames> {
        let source = named("elsewhere");
        let location = MediaLocation::new(source.clone(), "a track");
        let sources = Sources::local()
            .and(Arc::new(Bytes {
                source,
                bytes: bytes.to_vec(),
            }))
            .hinted_by(Arc::new(Walks(walked)));

        crate::probe(&sources, &location)
            .expect("a stream of frames probes")
            .duration
    }

    #[test]
    fn a_walk_the_catalog_kept_is_what_an_open_reads_in_place_of_walking_the_frames() {
        let bytes = a_variable_rate_stream();
        let length = bytes.len() as u64;
        let walked = duration_through(&bytes, None);
        let kept = |frames: &str| Walked::read(&format!("1 {frames} - - - - -"), length);

        let told_the_same = duration_through(&bytes, kept("115200"));
        let told_less = duration_through(&bytes, kept("57600"));
        let told_of_another_size = duration_through(&bytes, Walked::read("1 57600 - - - - -", 1));

        assert!(walked.is_some());
        assert_eq!(told_the_same, walked);
        assert!(told_less < walked);
        assert_eq!(told_of_another_size, walked);
    }

    fn noise(len: usize) -> Vec<u8> {
        let mut state = 0x2545_f491_u32;
        (0..len)
            .map(|_| {
                state ^= state << 13;
                state ^= state >> 17;
                state ^= state << 5;
                state.to_le_bytes()[0]
            })
            .collect()
    }

    #[test]
    fn the_bytes_a_deadlined_stream_serves_are_the_bytes_the_source_held_whatever_the_buffer_asked_with()
     {
        let source = named("elsewhere");
        let location = MediaLocation::new(source.clone(), "a track");
        let bytes = noise((LARGEST_READ_ASKED * 5) / 2 + 7);

        let sources = Sources::local().and(Arc::new(Bytes {
            source,
            bytes: bytes.clone(),
        }));
        let mut media = sources.open(&location).expect("the provider answers");

        let mut served = Vec::new();
        let mut sizes = [3_usize, 4096, LARGEST_READ_ASKED + 5, 1, 70_000]
            .into_iter()
            .cycle();

        while served.len() < bytes.len() {
            let mut buffer = vec![0xAA_u8; sizes.next().expect("cycled")];

            let read = media.stream.read(&mut buffer).expect("it reads");

            assert!(read > 0);
            assert!(read <= buffer.len());

            served.extend_from_slice(&buffer[..read]);
        }

        assert_eq!(served, bytes);

        media
            .stream
            .seek(SeekFrom::Start(1000))
            .expect("it seeks back");

        let mut again = vec![0_u8; 20_000];

        media.stream.read_exact(&mut again).expect("it reads again");

        assert_eq!(again, bytes[1000..21_000]);

        let mut rest = Vec::new();

        media.stream.read_to_end(&mut rest).expect("it reads on");

        assert_eq!(rest, bytes[21_000..]);
    }
}
