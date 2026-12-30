use std::{
    io::{self, Write},
    net::TcpStream,
    num::NonZeroU32,
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    thread,
    time::{Duration, Instant},
};

use parking_lot::{Condvar, Mutex};
use resonate_audio::{AudioSource, GraphTime, StreamClock};
use resonate_core::{Ratio, StreamSpec};

use crate::{Carriage, http::SERVED_AS, wire::Wire};

const QUANTA_A_SECOND: u64 = 25;

const IDLE_TICK: Duration = Duration::from_millis(10);

const SOURCE_HANDED_WITHIN: Duration = Duration::from_secs(2);

pub(crate) const WRITE_WAKES_EVERY: Duration = Duration::from_millis(250);

const NOT_ENDED: u64 = u64::MAX;

const NANOS_A_SECOND: u128 = 1_000_000_000;

const A_WHOLE_SECONDS_READING_SPANS: Duration = Duration::from_secs(1);

const RESET_AWAITED: Duration = Duration::from_millis(250);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PositionRead {
    Exact(Duration),
    CutToTheSecond(Duration),
}

impl PositionRead {
    pub const fn at(self) -> Duration {
        match self {
            Self::Exact(at) | Self::CutToTheSecond(at) => at,
        }
    }

    const fn spans(self) -> Duration {
        match self {
            Self::Exact(_) => Duration::ZERO,
            Self::CutToTheSecond(_) => A_WHOLE_SECONDS_READING_SPANS,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Ahead {
    least: u64,
    most: u64,
}

impl Ahead {
    fn narrowed_by(self, reading: Self) -> Self {
        let least = self.least.max(reading.least);
        let most = self.most.min(reading.most);

        if least > most {
            return reading;
        }
        Self { least, most }
    }

    const fn middle(self) -> u64 {
        self.least + (self.most - self.least) / 2
    }
}

pub struct Feed {
    spec: StreamSpec,
    carriage: Carriage,
    source: Mutex<Option<Box<dyn AudioSource>>>,
    clock: Arc<StreamClock>,
    active: AtomicBool,
    draining: AtomicBool,
    closed: AtomicBool,
    connections: AtomicU64,
    pouring: AtomicU64,
    served: AtomicU64,
    ended_at: AtomicU64,
    ahead: Mutex<Option<Ahead>>,
    wake: (Mutex<()>, Condvar),
}

impl Feed {
    pub fn new(
        spec: StreamSpec,
        carriage: Carriage,
        source: Box<dyn AudioSource>,
        clock: Arc<StreamClock>,
    ) -> Self {
        Self {
            spec,
            carriage,
            source: Mutex::new(Some(source)),
            clock,
            active: AtomicBool::new(false),
            draining: AtomicBool::new(false),
            closed: AtomicBool::new(false),
            connections: AtomicU64::new(0),
            pouring: AtomicU64::new(0),
            served: AtomicU64::new(0),
            ended_at: AtomicU64::new(NOT_ENDED),
            ahead: Mutex::new(None),
            wake: (Mutex::new(()), Condvar::new()),
        }
    }

    pub fn set_active(&self, active: bool) {
        self.active.store(active, Ordering::Release);
        self.notify_all();
    }

    pub fn drain(&self) {
        self.draining.store(true, Ordering::Release);
        self.notify_all();
    }

    pub fn close(&self) {
        self.closed.store(true, Ordering::Release);
        self.notify_all();
    }

    fn notify_all(&self) {
        let _guard = self.wake.0.lock();

        self.wake.1.notify_all();
    }

    pub fn ended_at(&self) -> Option<u64> {
        Some(self.ended_at.load(Ordering::Acquire)).filter(|frames| *frames != NOT_ENDED)
    }

    pub fn frames_of(&self, heard: Duration) -> u64 {
        let frames = heard.as_nanos() * u128::from(self.spec.rate.hz()) / NANOS_A_SECOND;
        u64::try_from(frames).unwrap_or(u64::MAX)
    }

    pub fn fetches(&self) -> u64 {
        self.connections.load(Ordering::Acquire)
    }

    pub fn is_fetched(&self) -> bool {
        self.pouring.load(Ordering::Acquire) > 0
    }

    pub fn served(&self) -> u64 {
        self.served.load(Ordering::Acquire)
    }

    pub fn heard_through(&self, heard: PositionRead) {
        let served = self.served.load(Ordering::Acquire);
        let ahead = self.ahead_by(served, heard);
        let rate = NonZeroU32::new(self.spec.rate.hz()).unwrap_or(NonZeroU32::MIN);

        self.clock.note(
            GraphTime {
                delay: i64::try_from(ahead).unwrap_or(i64::MAX),
                buffered: 0,
                queued: 0,
                tick: Ratio {
                    numer: NonZeroU32::MIN,
                    denom: rate,
                },
            },
            self.spec.rate,
        );
    }

    fn ahead_by(&self, served: u64, heard: PositionRead) -> u64 {
        let latest = heard.at().saturating_add(heard.spans());
        let reading = Ahead {
            least: served.saturating_sub(self.frames_of(latest)),
            most: served.saturating_sub(self.frames_of(heard.at())),
        };
        let mut kept = self.ahead.lock();
        let narrowed = kept.map_or(reading, |kept| kept.narrowed_by(reading));

        *kept = Some(narrowed);
        narrowed.middle()
    }

    pub(crate) fn serve(&self, stream: &mut TcpStream, head_only: bool) -> io::Result<()> {
        stream.set_write_timeout(Some(WRITE_WAKES_EVERY))?;

        if head_only {
            return stream.write_all(self.answer_head().as_bytes());
        }

        let (mut wire, head) = Wire::begin(&self.carriage, self.spec).map_err(io::Error::other)?;

        stream.write_all(self.answer_head().as_bytes())?;

        if has_left(stream)? {
            return Ok(());
        }

        stream.write_all(&head)?;

        let mine = self
            .connections
            .fetch_add(1, Ordering::AcqRel)
            .saturating_add(1);

        self.notify_all();

        let Some(mut source) = self.taken(mine) else {
            return Ok(());
        };

        self.served.store(0, Ordering::Release);
        self.ended_at.store(NOT_ENDED, Ordering::Release);
        *self.ahead.lock() = None;
        self.pouring.fetch_add(1, Ordering::AcqRel);

        let poured = self.pour(stream, source.as_mut(), &mut wire, mine);

        self.pouring.fetch_sub(1, Ordering::AcqRel);
        *self.source.lock() = Some(source);
        poured
    }

    fn answer_head(&self) -> String {
        format!(
            "HTTP/1.1 200 OK\r\nContent-Type: {}\r\nConnection: close\r\nCache-Control: \
             no-cache\r\nAccept-Ranges: none\r\nServer: {SERVED_AS}\r\ntransferMode.dlna.org: \
             Streaming\r\ncontentFeatures.dlna.org: DLNA.ORG_OP=00;DLNA.ORG_CI=0\r\n\r\n",
            self.carriage.kind_of(self.spec)
        )
    }

    fn superseded(&self, mine: u64) -> bool {
        self.closed.load(Ordering::Acquire) || self.connections.load(Ordering::Acquire) != mine
    }

    fn taken(&self, mine: u64) -> Option<Box<dyn AudioSource>> {
        let since = Instant::now();
        loop {
            if let Some(source) = self.source.lock().take() {
                return Some(source);
            }

            if self.superseded(mine) || since.elapsed() > SOURCE_HANDED_WITHIN {
                return None;
            }

            thread::sleep(IDLE_TICK);
        }
    }

    fn pour(
        &self,
        stream: &mut TcpStream,
        source: &mut dyn AudioSource,
        wire: &mut Wire,
        mine: u64,
    ) -> io::Result<()> {
        let rate = u64::from(self.spec.rate.hz());
        let stride = self.spec.bytes_per_frame().get() as usize;
        let quantum = (rate / QUANTA_A_SECOND).max(1);

        let mut ring = vec![0; quantum as usize * stride];
        let mut carried = Vec::new();

        let mut from = Instant::now();
        let mut sent = 0_u64;
        loop {
            if self.superseded(mine) {
                return Ok(());
            }

            if !self.active.load(Ordering::Acquire) {
                let mut guard = self.wake.0.lock();

                while !self.active.load(Ordering::Acquire) && !self.superseded(mine) {
                    self.wake.1.wait(&mut guard);
                }

                drop(guard);
                from = Instant::now();
                sent = 0;
                continue;
            }

            let due = frames_in(from.elapsed(), rate);

            if sent > due {
                let mut guard = self.wake.0.lock();

                if self.active.load(Ordering::Acquire) && !self.superseded(mine) {
                    self.wake.1.wait_for(&mut guard, lasting(sent - due, rate));
                }

                continue;
            }

            if due > sent + quantum {
                from += lasting(due - sent - quantum, rate);
            }

            let filled = source.fill_stamped(&mut ring, self.clock.stamp());
            let whole = filled / stride * stride;
            let pulled = (whole / stride) as u64;
            let ending = self.draining.load(Ordering::Acquire) && filled < ring.len();

            let mut written = wire
                .carry(ring.get(..whole).unwrap_or_default(), pulled, &mut carried)
                .map_err(io::Error::other)?;

            if !self.written(stream, &carried, mine)? {
                return Ok(());
            }

            if ending {
                written += wire.finish(&mut carried).map_err(io::Error::other)?;

                if !self.written(stream, &carried, mine)? {
                    return Ok(());
                }
            }

            sent = sent.saturating_add(pulled);

            let served = self.served.fetch_add(written, Ordering::AcqRel) + written;

            if ending {
                self.ended_at.store(served, Ordering::Release);
                return Ok(());
            }
        }
    }

    fn written(&self, stream: &mut TcpStream, mut bytes: &[u8], mine: u64) -> io::Result<bool> {
        while !bytes.is_empty() {
            match stream.write(bytes) {
                Ok(0) => return Err(io::Error::from(io::ErrorKind::WriteZero)),
                Ok(written) => bytes = bytes.get(written..).unwrap_or_default(),

                Err(error)
                    if matches!(
                        error.kind(),
                        io::ErrorKind::WouldBlock
                            | io::ErrorKind::TimedOut
                            | io::ErrorKind::Interrupted
                    ) =>
                {
                    if self.superseded(mine) {
                        return Ok(false);
                    }
                }

                Err(error) => return Err(error),
            }
        }
        Ok(true)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Peeked {
    Open,
    SendingEnded,
    Broken,
}

fn peeked(stream: &TcpStream) -> io::Result<Peeked> {
    stream.set_nonblocking(true)?;

    let answered = stream.peek(&mut [0]);

    stream.set_nonblocking(false)?;

    Ok(match answered {
        Ok(0) => Peeked::SendingEnded,
        Ok(_) => Peeked::Open,
        Err(error) => match error.kind() {
            io::ErrorKind::WouldBlock | io::ErrorKind::Interrupted => Peeked::Open,
            _ => Peeked::Broken,
        },
    })
}

fn has_left(stream: &TcpStream) -> io::Result<bool> {
    match peeked(stream)? {
        Peeked::Open => Ok(false),
        Peeked::Broken => Ok(true),
        Peeked::SendingEnded => reset_within(stream, RESET_AWAITED),
    }
}

fn reset_within(stream: &TcpStream, awaited: Duration) -> io::Result<bool> {
    let since = Instant::now();
    loop {
        if stream.take_error()?.is_some() || peeked(stream)? == Peeked::Broken {
            return Ok(true);
        }

        if since.elapsed() >= awaited {
            return Ok(false);
        }

        thread::sleep(IDLE_TICK);
    }
}

fn frames_in(elapsed: Duration, rate: u64) -> u64 {
    u64::try_from(elapsed.as_nanos() * u128::from(rate) / NANOS_A_SECOND).unwrap_or(u64::MAX)
}

fn lasting(frames: u64, rate: u64) -> Duration {
    let nanos = u128::from(frames) * NANOS_A_SECOND / u128::from(rate.max(1));
    Duration::from_nanos(u64::try_from(nanos).unwrap_or(u64::MAX))
}

#[cfg(test)]
mod tests {
    use std::{
        io::Read,
        net::{Ipv4Addr, Shutdown, TcpListener},
    };

    use super::*;
    use crate::{
        Wrapping,
        testing::{silent_feed, silent_feed_wrapped},
    };

    const A_QUANTUM_OF_BYTES: u64 = 441 * 4;

    fn fetched_by_a_thread(
        feed: &Arc<Feed>,
        listener: &TcpListener,
    ) -> (TcpStream, thread::JoinHandle<()>) {
        let client =
            TcpStream::connect(listener.local_addr().expect("an address")).expect("connects");
        let (mut served, _) = listener.accept().expect("accepts");
        let feed = Arc::clone(feed);

        let fetch = thread::spawn(move || {
            let _ = feed.serve(&mut served, false);
        });
        (client, fetch)
    }

    fn kept_reading(client: &TcpStream) -> thread::JoinHandle<()> {
        let mut client = client.try_clone().expect("the client's stream again");

        thread::spawn(move || {
            let mut buffer = vec![0; 4096];

            while client.read(&mut buffer).is_ok_and(|taken| taken > 0) {}
        })
    }

    fn waited_for(mut ready: impl FnMut() -> bool) {
        let until = Instant::now() + Duration::from_secs(10);

        while !ready() {
            assert!(Instant::now() < until, "never became ready");

            thread::sleep(Duration::from_millis(5));
        }
    }

    #[test]
    fn a_second_fetch_of_the_stream_counts_its_own_frames_from_zero() {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).expect("binds");
        let feed = silent_feed();

        feed.set_active(true);

        let (first, first_fetch) = fetched_by_a_thread(&feed, &listener);

        waited_for(|| feed.served.load(Ordering::Acquire) > 10 * A_QUANTUM_OF_BYTES);

        let heard_by_the_first = feed.served.load(Ordering::Acquire);

        let (mut second, second_fetch) = fetched_by_a_thread(&feed, &listener);

        first_fetch.join().expect("the first fetch ends");

        let mut buffer = vec![0; 4096];
        let mut read = 0;

        while read < 2048 {
            read += second.read(&mut buffer).expect("the second fetch is read");
        }

        let counted = feed.served.load(Ordering::Acquire);

        assert!(
            counted < heard_by_the_first,
            "{counted} against {heard_by_the_first}"
        );

        feed.close();
        drop(first);
        second_fetch.join().expect("the second fetch ends");
    }

    #[test]
    fn a_head_asked_while_the_stream_pours_is_answered_and_leaves_the_stream_pouring() {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).expect("binds");
        let feed = silent_feed();

        feed.set_active(true);

        let (first, first_fetch) = fetched_by_a_thread(&feed, &listener);
        let first_read = kept_reading(&first);

        waited_for(|| feed.served.load(Ordering::Acquire) > 10 * A_QUANTUM_OF_BYTES);

        let mut head =
            TcpStream::connect(listener.local_addr().expect("an address")).expect("connects");
        let (mut served, _) = listener.accept().expect("accepts");

        feed.serve(&mut served, true).expect("the head is answered");
        drop(served);

        let mut answered = String::new();

        head.read_to_string(&mut answered)
            .expect("the head is read");

        let before = feed.served.load(Ordering::Acquire);

        waited_for(|| feed.served.load(Ordering::Acquire) > before + 10 * A_QUANTUM_OF_BYTES);

        assert!(answered.starts_with("HTTP/1.1 200 OK"), "{answered}");
        assert!(!first_fetch.is_finished());
        assert_eq!(feed.fetches(), 1);
        assert!(feed.is_fetched());

        feed.close();
        drop(first);
        first_fetch.join().expect("the fetch ends");
        first_read.join().expect("the reading ends");
    }

    #[test]
    fn a_second_connection_that_closes_before_it_is_served_leaves_the_first_playing() {
        for wrapping in [Wrapping::Wave, Wrapping::L16] {
            probed_and_left(wrapping);
        }
    }

    fn probed_and_left(wrapping: Wrapping) {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).expect("binds");
        let feed = silent_feed_wrapped(wrapping);

        feed.set_active(true);

        let (first, first_fetch) = fetched_by_a_thread(&feed, &listener);
        let first_read = kept_reading(&first);

        waited_for(|| feed.served.load(Ordering::Acquire) > 10 * A_QUANTUM_OF_BYTES);

        let probe =
            TcpStream::connect(listener.local_addr().expect("an address")).expect("connects");
        let (mut served, _) = listener.accept().expect("accepts");

        drop(probe);

        let sent_before_leaving = served.peek(&mut [0]).expect("the probe's close arrives");

        assert_eq!(sent_before_leaving, 0);

        let _ = feed.serve(&mut served, false);

        assert_eq!(feed.fetches(), 1, "the probe took the stream over");

        let before = feed.served.load(Ordering::Acquire);

        waited_for(|| feed.served.load(Ordering::Acquire) > before + 10 * A_QUANTUM_OF_BYTES);

        assert!(!first_fetch.is_finished());

        feed.close();
        drop(first);
        first_fetch.join().expect("the fetch ends");
        first_read.join().expect("the reading ends");
    }

    #[test]
    fn a_renderer_that_ends_its_sending_after_asking_still_takes_the_stream_over() {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).expect("binds");
        let feed = silent_feed();

        feed.set_active(true);

        let (first, first_fetch) = fetched_by_a_thread(&feed, &listener);

        waited_for(|| feed.served.load(Ordering::Acquire) > 10 * A_QUANTUM_OF_BYTES);

        let mut second =
            TcpStream::connect(listener.local_addr().expect("an address")).expect("connects");
        let (mut served, _) = listener.accept().expect("accepts");

        second.shutdown(Shutdown::Write).expect("ends its sending");

        let second_fetch = {
            let feed = Arc::clone(&feed);

            thread::spawn(move || {
                let _ = feed.serve(&mut served, false);
            })
        };

        first_fetch.join().expect("the first fetch ends");

        let mut buffer = vec![0; 4096];
        let mut read = 0;

        while read < 2048 {
            let taken = second.read(&mut buffer).expect("the second fetch is read");

            assert!(taken > 0, "the second fetch was ended after {read} bytes");

            read += taken;
        }

        assert_eq!(feed.fetches(), 2);

        feed.close();
        drop(first);
        drop(second);
        second_fetch.join().expect("the second fetch ends");
    }

    fn heard_by_a_renderer_counting_whole_seconds(feed: &Feed, at: Duration, behind: Duration) {
        let served = feed.frames_of(at.saturating_add(behind));

        feed.served.store(served, Ordering::Release);
        feed.heard_through(PositionRead::CutToTheSecond(Duration::from_secs(
            at.as_secs(),
        )));
    }

    #[test]
    fn a_renderer_counting_whole_seconds_is_heard_to_well_within_one_once_it_has_said_a_few() {
        const BEHIND: Duration = Duration::from_millis(1_300);
        const HEARD_WITHIN: Duration = Duration::from_millis(100);
        const ASKED_AT_MILLIS: [u64; 8] = [1_100, 1_620, 2_130, 2_650, 3_170, 3_690, 4_210, 4_730];

        let feed = silent_feed();
        let behind = feed.frames_of(BEHIND);
        let within = feed.frames_of(HEARD_WITHIN);

        let first = Duration::from_millis(ASKED_AT_MILLIS[0]);

        heard_by_a_renderer_counting_whole_seconds(&feed, first, BEHIND);

        let after_one = feed.clock.latency().get();

        for at in ASKED_AT_MILLIS
            .into_iter()
            .skip(1)
            .map(Duration::from_millis)
        {
            heard_by_a_renderer_counting_whole_seconds(&feed, at, BEHIND);
        }

        let after_all = feed.clock.latency().get();

        assert!(
            after_one.abs_diff(behind) <= feed.frames_of(Duration::from_millis(500)),
            "one whole second's reading was not taken at its middle: {after_one} against {behind}"
        );
        assert!(
            after_all.abs_diff(behind) <= within,
            "the renderer was heard {after_all} frames behind, not {behind}"
        );
    }

    #[test]
    fn a_reading_finer_than_a_second_is_taken_as_said_and_a_moved_stream_starts_over() {
        let feed = silent_feed();
        let rate = u64::from(feed.spec.rate.hz());

        feed.served.store(10 * rate, Ordering::Release);
        feed.heard_through(PositionRead::Exact(Duration::from_millis(8_250)));

        let finer = feed.clock.latency().get();

        feed.served.store(20 * rate, Ordering::Release);
        feed.heard_through(PositionRead::Exact(Duration::from_millis(19_500)));

        let moved = feed.clock.latency().get();

        assert_eq!(finer, feed.frames_of(Duration::from_millis(1_750)));
        assert_eq!(moved, feed.frames_of(Duration::from_millis(500)));
    }

    #[test]
    fn an_exact_reading_on_a_whole_second_is_not_taken_for_a_cut_one() {
        let feed = silent_feed();
        let rate = u64::from(feed.spec.rate.hz());

        feed.served.store(10 * rate, Ordering::Release);
        feed.heard_through(PositionRead::Exact(Duration::from_secs(8)));

        assert_eq!(
            feed.clock.latency().get(),
            feed.frames_of(Duration::from_secs(2))
        );
    }

    #[test]
    fn frames_and_their_lasting_agree() {
        assert_eq!(frames_in(Duration::from_millis(500), 44_100), 22_050);
        assert_eq!(lasting(44_100, 44_100), Duration::from_secs(1));
        assert_eq!(lasting(441, 44_100), Duration::from_millis(10));
    }
}
