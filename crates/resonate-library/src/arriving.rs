use std::{
    io::{self, Read},
    mem,
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering},
    },
    thread,
    time::{Duration, Instant},
};

use parking_lot::{Condvar, Mutex};
use resonate_codec::{
    Arriving, Followed, FormatHint, Heard, Media, MediaProvider, StandIn, StoodIn, TagSet,
};
use resonate_core::{FrameSpan, Gate, Mbid, MediaLocation, SourceId};
use resonate_providers::{Delivered, Delivery, Extension, Opened, Opening};

use crate::{Found, Library, Want, foresight::Unheard, supply::HEEDED_EVERY};

pub const ARRIVING: &str = "arriving";
pub const HEARD_IF_ARRIVING_WITHIN: Duration = Duration::from_secs(30);

const ARRIVALS_HELD: usize = 4;
const CHUNK_BYTES: usize = 64 * 1024;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Arrived {
    Began {
        recording: Mbid,
        at: MediaLocation,
    },
    Kept {
        from: MediaLocation,
        at: MediaLocation,
    },
    Stopped {
        from: MediaLocation,
        title: String,
        let_go: bool,
    },
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Named {
    pub(crate) title: String,
    pub(crate) artist: Option<String>,
    pub(crate) album: Option<String>,
}

impl Found {
    pub(crate) fn named(&self) -> Named {
        Named {
            title: self.title.clone(),
            artist: Some(self.artist.clone()).filter(|artist| !artist.is_empty()),
            album: self.release.as_ref().map(|release| release.title.clone()),
        }
    }
}

impl Want {
    pub(crate) fn named(&self) -> Named {
        Named {
            title: self.title.clone(),
            artist: self.artist.clone(),
            album: Some(self.album_title.clone()).filter(|album| !album.is_empty()),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Stage {
    Opening,
    Reading,
    Gone,
    Refused,
}

struct Reached {
    stage: Stage,
    refusal: Option<resonate_providers::Error>,
}

pub(crate) struct Arrival {
    recording: Mbid,
    location: MediaLocation,
    taken_from: MediaLocation,
    provider: SourceId,
    key: Box<str>,
    extension: Extension,
    named: Named,
    arriving: Arriving,
    reached: Mutex<Reached>,
    opened: Condvar,
    let_go: AtomicBool,
    pumping: AtomicBool,
    settled: AtomicBool,
}

impl Arrival {
    fn is_live(&self) -> bool {
        !self.settled.load(Ordering::Acquire) && !self.let_go.load(Ordering::Acquire)
    }

    fn is_pumping(&self) -> bool {
        self.pumping.load(Ordering::Acquire)
    }

    fn stop(&self, kind: io::ErrorKind) {
        self.let_go.store(true, Ordering::Release);
        self.arriving.stopped(kind);

        let _reached = self.reached.lock();

        self.opened.notify_all();
    }

    fn reach(&self, stage: Stage, refusal: Option<resonate_providers::Error>) {
        let mut reached = self.reached.lock();

        reached.stage = stage;
        reached.refusal = refusal;
        drop(reached);
        self.opened.notify_all();
    }

    fn pumped(self: &Arc<Self>, opening: Opening, gate: &Gate, arrivals: &Arrivals) {
        match opening.open() {
            Ok(Opened::Reading { mut reader, .. }) => {
                self.reach(Stage::Reading, None);
                self.fed_from(&mut *reader, gate, arrivals);
            }

            Ok(Opened::Gone) => {
                self.reach(Stage::Gone, None);
                self.arriving.stopped(io::ErrorKind::NotFound);
            }

            Err(refused) => {
                self.reach(Stage::Refused, Some(refused));
                self.arriving.stopped(io::ErrorKind::NotFound);
            }
        }

        self.pumping.store(false, Ordering::Release);
    }

    fn fed_from(self: &Arc<Self>, reader: &mut dyn Read, gate: &Gate, arrivals: &Arrivals) {
        let mut chunk = vec![0; CHUNK_BYTES];
        let mut began = false;

        loop {
            while gate.is_shut() && !self.let_go.load(Ordering::Acquire) {
                gate.wait_while_shut(HEEDED_EVERY);
            }

            if self.let_go.load(Ordering::Acquire) {
                return;
            }
            match reader.read(&mut chunk) {
                Ok(0) => return self.arriving.ended(),

                Ok(read) => {
                    if let Err(error) = self.arriving.take(&chunk[..read]) {
                        tracing::warn!(%error, from = %self.taken_from, "a song could not be held as it arrived");
                        return self.arriving.stopped(error.kind());
                    }

                    if !began {
                        began = true;
                        arrivals.began(self);
                    }
                }

                Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
                Err(error) => return self.cut_off(error),
            }
        }
    }

    fn cut_off(&self, error: io::Error) {
        let kind = error.kind();
        let carried = error
            .get_ref()
            .is_some_and(|carried| carried.is::<resonate_providers::Error>());

        if carried
            && let Some(Ok(refused)) = error
                .into_inner()
                .map(|carried| carried.downcast::<resonate_providers::Error>())
        {
            self.reached.lock().refusal = Some(*refused);
        }

        self.arriving.stopped(kind);
    }

    fn opened_for_keeping(self: &Arc<Self>) -> resonate_providers::Result<Opened> {
        let mut reached = self.reached.lock();

        while reached.stage == Stage::Opening && !self.let_go.load(Ordering::Acquire) {
            self.opened.wait_for(&mut reached, HEEDED_EVERY);
        }
        match reached.stage {
            Stage::Opening | Stage::Reading => Ok(Opened::Reading {
                reader: Box::new(Keeping {
                    arrival: Arc::clone(self),
                    followed: self.arriving.followed(),
                }),
                length: None,
            }),
            Stage::Gone => Ok(Opened::Gone),
            Stage::Refused => reached.refusal.take().map_or(Ok(Opened::Gone), Err),
        }
    }

    fn offered(self: &Arc<Self>) -> Opening {
        let arrival = Arc::clone(self);

        Opening::new(move || arrival.opened_for_keeping())
    }

    fn told(&self) -> StoodIn {
        StoodIn {
            location: self.location.clone(),
            tags: TagSet {
                title: Some(self.named.title.clone()),
                artist: self.named.artist.clone(),
                album: self.named.album.clone(),
                ..TagSet::default()
            },
            bits: None,
        }
    }

    fn stopped(&self, let_go: bool) -> Arrived {
        Arrived::Stopped {
            from: self.location.clone(),
            title: self.named.title.clone(),
            let_go,
        }
    }
}

struct Keeping {
    arrival: Arc<Arrival>,
    followed: Followed,
}

impl Read for Keeping {
    fn read(&mut self, into: &mut [u8]) -> io::Result<usize> {
        self.followed
            .read(into)
            .map_err(|error| match self.arrival.reached.lock().refusal.take() {
                Some(refused) => io::Error::new(error.kind(), refused),
                None => error,
            })
    }
}

#[derive(Default)]
struct Standing {
    heard: Option<(Mbid, Instant)>,
    held: Vec<Arc<Arrival>>,
    told: Vec<Arrived>,
}

impl Standing {
    fn is_heard(&self, recording: &Mbid) -> bool {
        self.heard.as_ref().is_some_and(|(heard, pressed)| {
            heard == recording && pressed.elapsed() < HEARD_IF_ARRIVING_WITHIN
        })
    }

    fn no_longer_heard(&mut self, recording: &Mbid) {
        if self
            .heard
            .as_ref()
            .is_some_and(|(heard, _)| heard == recording)
        {
            self.heard = None;
        }
    }

    fn live(&self, recording: &Mbid) -> Option<&Arc<Arrival>> {
        self.held
            .iter()
            .rev()
            .find(|arrival| arrival.recording == *recording && arrival.is_live())
    }

    fn make_room(&mut self) {
        while self.held.len() >= ARRIVALS_HELD {
            let passed = self.held.remove(0);

            if passed.is_live() {
                passed.stop(io::ErrorKind::ConnectionAborted);
                self.told.push(passed.stopped(true));
            }
        }
    }
}

pub(crate) struct Arrivals {
    source: SourceId,
    standing: Mutex<Standing>,
    minted: AtomicU64,
    landing: AtomicUsize,
}

impl Default for Arrivals {
    fn default() -> Self {
        Self {
            source: SourceId::new(ARRIVING).unwrap_or_else(|_| SourceId::local()),
            standing: Mutex::default(),
            minted: AtomicU64::new(0),
            landing: AtomicUsize::new(0),
        }
    }
}

pub(crate) struct Landing<'a>(&'a AtomicUsize);

impl Drop for Landing<'_> {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::AcqRel);
    }
}

pub(crate) struct Beginning<'a> {
    pub(crate) recording: &'a Mbid,
    pub(crate) named: Named,
    pub(crate) gate: Gate,
    pub(crate) at_once: usize,
}

impl Arrivals {
    pub(crate) fn landing(&self) -> Landing<'_> {
        self.landing.fetch_add(1, Ordering::AcqRel);
        Landing(&self.landing)
    }

    fn underway(&self, standing: &Standing) -> usize {
        let arriving = standing
            .held
            .iter()
            .filter(|arrival| arrival.is_live() && arrival.is_pumping())
            .count();
        self.landing.load(Ordering::Acquire) + arriving
    }

    pub(crate) fn begin(
        self: &Arc<Self>,
        beginning: Beginning<'_>,
        delivered: &mut Delivered,
    ) -> bool {
        let Beginning {
            recording,
            named,
            gate,
            at_once,
        } = beginning;
        let taken_from = delivered.taken_from();
        let Delivery::Stream {
            key,
            extension,
            opening,
        } = &mut delivered.delivery
        else {
            return false;
        };

        let mut standing = self.standing.lock();

        if !standing.is_heard(recording)
            || standing.live(recording).is_some()
            || gate.is_shut()
            || self.underway(&standing) >= at_once
        {
            return false;
        }

        let hint = FormatHint::Extension(Box::from(extension.as_str()));
        let arriving = match Arriving::begin(Some(hint), None) {
            Ok(arriving) => arriving,

            Err(refusal) => {
                tracing::debug!(%refusal, %taken_from, "a song is not heard as it arrives; it plays once it has landed");
                return false;
            }
        };
        let minted = self.minted.fetch_add(1, Ordering::Relaxed) + 1;

        let arrival = Arc::new(Arrival {
            recording: recording.clone(),
            location: MediaLocation::new(self.source.clone(), minted.to_string()),
            taken_from,
            provider: delivered.provider.clone(),
            key: key.clone(),
            extension: extension.clone(),
            named,
            arriving,
            reached: Mutex::new(Reached {
                stage: Stage::Opening,
                refusal: None,
            }),
            opened: Condvar::new(),
            let_go: AtomicBool::new(false),
            pumping: AtomicBool::new(true),
            settled: AtomicBool::new(false),
        });
        let pumped = Arc::clone(&arrival);
        let arrivals = Arc::clone(self);
        let fetched = mem::replace(opening, arrival.offered());

        let spawned = thread::Builder::new()
            .name("resonate-arrival".to_owned())
            .spawn(move || pumped.pumped(fetched, &gate, &arrivals));

        if let Err(error) = spawned {
            tracing::warn!(%error, "no thread could be started to hear a song as it arrives");
            arrival.pumping.store(false, Ordering::Release);
            arrival.reach(Stage::Gone, None);
            arrival.stop(io::ErrorKind::NotFound);
            return false;
        }

        standing.make_room();
        standing.held.push(arrival);
        true
    }

    fn began(&self, arrival: &Arc<Arrival>) {
        let mut standing = self.standing.lock();

        if !standing.is_heard(&arrival.recording) || !arrival.is_live() {
            return;
        }

        standing.heard = None;
        standing.told.push(Arrived::Began {
            recording: arrival.recording.clone(),
            at: arrival.location.clone(),
        });
    }

    pub(crate) fn hear(&self, recording: &Mbid) {
        self.standing.lock().heard = Some((recording.clone(), Instant::now()));
    }

    fn let_go(&self, recording: &Mbid) {
        let mut standing = self.standing.lock();

        standing.no_longer_heard(recording);

        let stopped: Vec<_> = standing
            .held
            .iter()
            .filter(|arrival| arrival.recording == *recording && arrival.is_live())
            .cloned()
            .collect();

        for arrival in stopped {
            arrival.stop(io::ErrorKind::ConnectionAborted);
            standing.told.push(arrival.stopped(true));
        }
    }

    pub(crate) fn kept(&self, recording: &Mbid, at: &MediaLocation) {
        let mut standing = self.standing.lock();

        let landed: Vec<_> = standing
            .held
            .iter()
            .filter(|arrival| arrival.recording == *recording && arrival.is_live())
            .cloned()
            .collect();

        for arrival in landed {
            arrival.settled.store(true, Ordering::Release);
            standing.told.push(Arrived::Kept {
                from: arrival.location.clone(),
                at: at.clone(),
            });
        }
    }

    pub(crate) fn unkept(
        &self,
        recording: &Mbid,
        taken_from: &MediaLocation,
        cancelled: bool,
    ) -> Option<Reoffered> {
        let mut standing = self.standing.lock();

        let arrival = standing
            .live(recording)
            .filter(|arrival| arrival.taken_from == *taken_from)
            .cloned()?;

        if cancelled && arrival.arriving.heard_by(Instant::now()) != Heard::Stopped {
            return Some(Reoffered {
                provider: arrival.provider.clone(),
                offer: Delivered {
                    provider: arrival.provider.clone(),
                    delivery: Delivery::Stream {
                        key: arrival.key.clone(),
                        extension: arrival.extension.clone(),
                        opening: arrival.offered(),
                    },
                },
            });
        }

        arrival.stop(io::ErrorKind::ConnectionAborted);
        standing.told.push(arrival.stopped(false));
        None
    }

    fn take(&self) -> Vec<Arrived> {
        mem::take(&mut self.standing.lock().told)
    }

    fn found(&self, location: &MediaLocation) -> Option<Arc<Arrival>> {
        self.standing
            .lock()
            .held
            .iter()
            .find(|arrival| arrival.location == *location)
            .cloned()
    }
}

pub(crate) struct Reoffered {
    pub(crate) provider: SourceId,
    pub(crate) offer: Delivered,
}

pub(crate) struct ArrivingSongs(pub(crate) Arc<Arrivals>);

impl MediaProvider for ArrivingSongs {
    fn source(&self) -> &SourceId {
        &self.0.source
    }

    fn open(&self, location: &MediaLocation) -> resonate_codec::Result<Media> {
        self.0
            .found(location)
            .map(|arrival| arrival.arriving.media())
            .ok_or_else(|| resonate_codec::Error::LocatorNotUsable {
                location: location.clone(),
            })
    }
}

impl StandIn for ArrivingSongs {
    fn stands_in(&self, location: &MediaLocation, _: Option<FrameSpan>) -> Option<StoodIn> {
        self.0.told(location)
    }
}

impl Arrivals {
    pub(crate) fn told(&self, location: &MediaLocation) -> Option<StoodIn> {
        if *location.source() != self.source {
            return None;
        }
        self.found(location).map(|arrival| arrival.told())
    }
}

impl Library {
    pub fn hear_as_it_arrives(&self, recording: &Mbid) {
        self.arriving().hear(recording);
    }

    pub fn let_go_of_what_arrives(&self, recording: &Mbid) {
        self.arriving().let_go(recording);
        self.forget_foresight(recording);
    }

    pub fn take_what_arrived(&self) -> Vec<Arrived> {
        self.arriving().take()
    }

    pub(crate) fn lands_somewhere(&self) -> bool {
        self.vault().is_some() || self.delivering_into().is_some()
    }

    pub(crate) fn offered_again(&self, recording: &Mbid, reoffered: Reoffered) {
        let Reoffered { provider, offer } = reoffered;

        self.foresight().keep(
            recording.clone(),
            vec![provider],
            vec![offer],
            Unheard::default(),
        );
    }
}
