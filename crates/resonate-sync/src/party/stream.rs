use std::{
    collections::{BTreeMap, BTreeSet, VecDeque},
    io::{self, Read, Seek, SeekFrom},
    net::SocketAddr,
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicUsize, Ordering},
        mpsc as handed,
    },
    time::{Duration, Instant},
};

use parking_lot::{Condvar, Mutex, RwLock};
use quinn::{
    AsyncUdpSocket, ClientConfig, Connection, Endpoint, EndpointConfig, RecvStream, Runtime,
    SendStream, TokioRuntime,
};
use resonate_core::{FrameSpan, Frames, MediaLocation, QueueStamp};
use tokio::{
    runtime::Handle,
    sync::{
        Mutex as Dialling, Mutex as Learning, Notify, OwnedSemaphorePermit, Semaphore,
        mpsc::{UnboundedReceiver, UnboundedSender, unbounded_channel},
    },
    task::{JoinHandle, JoinSet},
    time::{sleep_until, timeout, timeout_at},
};

use crate::{
    DeviceId, Error, Result, StreamOp, Token,
    error::Malformed,
    key::random_bytes,
    nearby::{addresses_here, global_addresses_here},
    party::{
        ahead::SONGS_FOUND_AHEAD,
        said::{CANDIDATES_TOLD_AT_MOST, PartyServing, PartySource},
        service::Asked,
    },
    peer::dialled_within,
    quic::{PEER_NAME, PeerIdentity, read_frame_at_most, send_frame},
    service::{
        discovery::{PUBLIC_ADDRESS_KEPT_FOR, Resolver, resolved, resolved_by_the_system},
        peer_socket, resolve, routed_candidates,
    },
    stun::Reflector,
    web::web_address,
    wire::{Reader, Writer},
};

pub const LARGEST_RANGE_SERVED: u32 = 1024 * 1024;

pub const RANGES_SERVED_AT_ONCE: usize = 4;

pub const LARGEST_SONG_STREAMED: u64 = 256 * 1024 * 1024;

pub const SONGS_STREAMED_AT_MOST: usize = SONGS_FOUND_AHEAD + 2;

pub const A_READ_WAITS_AT_MOST: Duration = Duration::from_secs(4);

pub(super) const BLOCK_BYTES: u64 = 256 * 1024;

pub(super) const BLOCKS_ASKED_AT_ONCE: u64 = 4;

const _: () = assert!(BLOCK_BYTES * BLOCKS_ASKED_AT_ONCE <= LARGEST_RANGE_SERVED as u64);

const BLOCKS_HELD_AT_MOST: u64 = LARGEST_SONG_STREAMED / BLOCK_BYTES;

const BLOCKS_KEPT_AT_EITHER_END: u64 = 4;

const BLOCKS_KEPT_BEHIND_THE_READER: u64 = 16;

const _: () = assert!(
    2 * BLOCKS_KEPT_AT_EITHER_END + BLOCKS_KEPT_BEHIND_THE_READER + BLOCKS_ASKED_AT_ONCE
        < BLOCKS_HELD_AT_MOST
);

const SERVING_LEARNT_WITHIN: Duration = Duration::from_secs(5);

const SERVED_BY_KEPT_AT_MOST: usize = 16;

const HEADER_ANSWERED_WITHIN: Duration = Duration::from_secs(20);

const ARRIVING_WAITED_FOR: Duration = Duration::from_secs(12);

const DIRECT_DIAL_WITHIN: Duration = Duration::from_secs(3);

const PUNCH_ANSWER_DIALLED_WITHIN: Duration = Duration::from_secs(5);

const PUNCH_DIALLED_WITHIN: Duration = Duration::from_secs(5);

const RELAY_DIAL_WITHIN: Duration = Duration::from_secs(10);

const RANGE_ANSWERED_WITHIN: Duration = Duration::from_secs(15);

const ASKED_WITHIN: Duration = Duration::from_secs(5);

const FETCHER_LOOKS_EVERY: Duration = Duration::from_secs(1);

const FETCH_TRIED_AGAIN_AFTER: Duration = Duration::from_millis(500);

const ASK_AT_MOST: usize = 128;

const ANSWER_AT_MOST: usize = 8 * 1024;

const ASK_RANGE: u8 = 0;

const ANSWER_SENDING: u8 = 0;

const ANSWER_REFUSED: u8 = 1;

const ANSWER_SENDING_A_CUT: u8 = 2;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PartyCut {
    pub file: u64,
    pub span: FrameSpan,
}

impl PartyCut {
    pub fn of(location: &MediaLocation, span: FrameSpan) -> Self {
        Self {
            file: QueueStamp::of([(location, None::<FrameSpan>)]).value(),
            span,
        }
    }
}

pub trait PartyServed: Send + Sync {
    fn size(&self) -> io::Result<u64>;

    fn extension(&self) -> Option<String>;

    fn read_at(&self, offset: u64, into: &mut [u8]) -> io::Result<usize>;

    fn cut(&self) -> Option<PartyCut> {
        None
    }

    fn held_at(&self, _offset: u64) -> bool {
        true
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum PartyRefusal {
    #[error("the asker is no member present")]
    NotInTheRoom,
    #[error("the row is not one the host serves now")]
    NotQueued,
    #[error("the host's copy could not be read")]
    Unreadable,
    #[error("ask again shortly")]
    Busy,
    #[error("the host's copy is still arriving from the service and has no length yet")]
    Arriving,
    #[error("the service refused the host a reader for the song")]
    ServiceRefused,
    #[error("the service's delivery of the song broke off")]
    BrokenOff,
    #[error("the song is past the largest one streamed")]
    TooLarge,
    #[error("a refusal this build does not know")]
    Unknown,
}

impl PartyRefusal {
    const fn tag(self) -> u8 {
        match self {
            Self::NotInTheRoom => 0,
            Self::NotQueued => 1,
            Self::Unreadable => 2,
            Self::Busy => 3,
            Self::Arriving => 4,
            Self::ServiceRefused => 5,
            Self::BrokenOff => 6,
            Self::TooLarge => 7,
            Self::Unknown => 255,
        }
    }

    const fn from_tag(tag: u8) -> Self {
        match tag {
            0 => Self::NotInTheRoom,
            1 => Self::NotQueued,
            2 => Self::Unreadable,
            3 => Self::Busy,
            4 => Self::Arriving,
            5 => Self::ServiceRefused,
            6 => Self::BrokenOff,
            7 => Self::TooLarge,
            _ => Self::Unknown,
        }
    }

    pub(super) fn of(error: &io::Error) -> Self {
        if error.kind() == io::ErrorKind::WouldBlock {
            return Self::Busy;
        }

        error
            .get_ref()
            .and_then(|inner| inner.downcast_ref::<Self>())
            .copied()
            .unwrap_or(Self::Unreadable)
    }

    pub(super) fn said(self) -> io::Error {
        io::Error::other(self)
    }

    const fn of_a_copy_that_would_not_read(self) -> bool {
        match self {
            Self::Unreadable | Self::ServiceRefused | Self::BrokenOff | Self::TooLarge => true,

            Self::NotInTheRoom | Self::NotQueued | Self::Busy | Self::Arriving | Self::Unknown => {
                false
            }
        }
    }

    const fn sends_the_asker_elsewhere(self) -> bool {
        matches!(self, Self::NotQueued) || self.of_a_copy_that_would_not_read()
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct RangeAsked {
    ticket: Token,
    row: u64,
    offset: u64,
    length: u32,
}

impl RangeAsked {
    fn encoded(&self) -> Vec<u8> {
        let mut writer = Writer::new();

        writer.byte(ASK_RANGE);
        writer.fixed(&self.ticket.0);
        writer.number(self.row);
        writer.number(self.offset);
        writer.number(u64::from(self.length));
        writer.finish()
    }

    fn decoded(bytes: &[u8]) -> Result<Self> {
        let mut reader = Reader::new(bytes);

        let asked = match reader.byte()? {
            ASK_RANGE => Self {
                ticket: Token(reader.fixed()?),
                row: reader.number()?,
                offset: reader.number()?,
                length: reader.small()?,
            },
            tag => return Err(Error::Malformed(Malformed::Tag { tag })),
        };

        reader.done()?;
        Ok(asked)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum RangeAnswer {
    Sending {
        size: u64,
        extension: Option<String>,
        offset: u64,
        length: u32,
        cut: Option<PartyCut>,
    },
    Refused(PartyRefusal),
}

fn written_cut(writer: &mut Writer, cut: PartyCut) {
    writer.number(cut.file);
    writer.number(cut.span.start().0);
    writer.flag(cut.span.frames().is_some());

    if let Some(frames) = cut.span.frames() {
        writer.number(frames.0);
    }
}

fn read_cut(reader: &mut Reader<'_>) -> Result<PartyCut> {
    let file = reader.number()?;
    let start = reader.number()?;

    let span = if reader.flag()? {
        let end = start
            .checked_add(reader.number()?)
            .ok_or(Error::Malformed(Malformed::Number))?;

        FrameSpan::between(Frames(start), Frames(end))
    } else {
        FrameSpan::starting(Frames(start))
    };

    Ok(PartyCut { file, span })
}

impl RangeAnswer {
    fn encoded(&self) -> Vec<u8> {
        let mut writer = Writer::new();

        match self {
            Self::Sending {
                size,
                extension,
                offset,
                length,
                cut,
            } => {
                writer.byte(if cut.is_some() {
                    ANSWER_SENDING_A_CUT
                } else {
                    ANSWER_SENDING
                });
                writer.number(*size);
                writer.text(extension.as_deref().unwrap_or_default());
                writer.number(*offset);
                writer.number(u64::from(*length));

                if let Some(cut) = cut {
                    written_cut(&mut writer, *cut);
                }
            }

            Self::Refused(refusal) => {
                writer.byte(ANSWER_REFUSED);
                writer.byte(refusal.tag());
            }
        }
        writer.finish()
    }

    fn decoded(bytes: &[u8]) -> Result<Self> {
        let mut reader = Reader::new(bytes);

        let answer = match reader.byte()? {
            tag @ (ANSWER_SENDING | ANSWER_SENDING_A_CUT) => {
                let size = reader.number()?;
                let extension = reader.text()?;
                let offset = reader.number()?;
                let length = reader.small()?;
                let cut = if tag == ANSWER_SENDING_A_CUT {
                    Some(read_cut(&mut reader)?)
                } else {
                    None
                };

                Self::Sending {
                    size,
                    extension: (!extension.is_empty()).then_some(extension),
                    offset,
                    length,
                    cut,
                }
            }

            ANSWER_REFUSED => Self::Refused(PartyRefusal::from_tag(reader.byte()?)),
            tag => return Err(Error::Malformed(Malformed::Tag { tag })),
        };

        reader.done()?;
        Ok(answer)
    }
}

#[cfg(fuzzing)]
pub(crate) fn read_a_range(bytes: &[u8]) {
    if let Ok(asked) = RangeAsked::decoded(bytes) {
        assert_eq!(RangeAsked::decoded(&asked.encoded()).ok(), Some(asked));
    }

    if let Ok(answer) = RangeAnswer::decoded(bytes) {
        assert_eq!(RangeAnswer::decoded(&answer.encoded()).ok(), Some(answer));
    }
}

struct Header {
    size: u64,
    extension: Option<String>,
    cut: Option<PartyCut>,
}

struct Ticketed {
    member: DeviceId,
    ticket: Token,
    digest: [u8; 32],
    at_once: Arc<Semaphore>,
}

struct Answering(Arc<AtomicUsize>);

impl Answering {
    fn begun(answering: &Arc<AtomicUsize>) -> Self {
        answering.fetch_add(1, Ordering::AcqRel);
        Self(Arc::clone(answering))
    }
}

impl Drop for Answering {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::AcqRel);
    }
}

#[derive(Default)]
struct Served {
    rows: RwLock<Vec<(u64, Arc<dyn PartyServed>)>>,
    window: RwLock<Vec<u64>>,
    tickets: Mutex<Vec<Ticketed>>,
    unread: Mutex<Vec<u64>>,
    asked_at: Mutex<Option<Instant>>,
    answering: Arc<AtomicUsize>,
}

impl Served {
    fn vouch(&self, member: DeviceId, ticket: Token) {
        let mut tickets = self.tickets.lock();

        tickets.retain(|held| held.member != member);
        tickets.push(Ticketed {
            member,
            digest: ticket.digest(),
            ticket,
            at_once: Arc::new(Semaphore::new(RANGES_SERVED_AT_ONCE)),
        });
    }

    fn serves(&self, member: DeviceId) -> bool {
        self.tickets.lock().iter().any(|held| held.member == member)
    }

    fn members(&self) -> Vec<DeviceId> {
        self.tickets.lock().iter().map(|held| held.member).collect()
    }

    fn serves_anyone(&self) -> bool {
        !self.tickets.lock().is_empty()
    }

    fn ticket_for(&self, member: DeviceId) -> Result<Token> {
        let mut tickets = self.tickets.lock();

        if let Some(held) = tickets.iter().find(|held| held.member == member) {
            return Ok(held.ticket.clone());
        }

        let ticket = Token(random_bytes()?);

        tickets.push(Ticketed {
            member,
            ticket: ticket.clone(),
            digest: ticket.digest(),
            at_once: Arc::new(Semaphore::new(RANGES_SERVED_AT_ONCE)),
        });
        Ok(ticket)
    }

    fn forget(&self, member: DeviceId) {
        self.tickets.lock().retain(|held| held.member != member);
    }

    fn keep_only(&self, members: &[DeviceId]) {
        self.tickets
            .lock()
            .retain(|held| members.contains(&held.member));
    }

    fn holder_of(&self, ticket: &Token) -> Option<Arc<Semaphore>> {
        let digest = ticket.digest();

        self.tickets
            .lock()
            .iter()
            .find(|held| held.digest == digest)
            .map(|held| Arc::clone(&held.at_once))
    }

    fn would_not_read(&self, row: u64) {
        let mut unread = self.unread.lock();

        if !unread.contains(&row) && self.row(row).is_some() {
            unread.push(row);
        }
    }

    fn read_here(&self, row: u64) -> bool {
        self.row(row).is_some() && !self.unread.lock().contains(&row)
    }

    fn row(&self, row: u64) -> Option<Arc<dyn PartyServed>> {
        self.rows
            .read()
            .iter()
            .find(|(served, _)| *served == row)
            .map(|(_, song)| Arc::clone(song))
    }

    fn refusal_of(&self, asked: &RangeAsked) -> std::result::Result<Ready, PartyRefusal> {
        let at_once = self
            .holder_of(&asked.ticket)
            .ok_or(PartyRefusal::NotInTheRoom)?;
        let song = self.row(asked.row).ok_or(PartyRefusal::NotQueued)?;

        *self.asked_at.lock() = Some(Instant::now());

        let permit = at_once
            .try_acquire_owned()
            .map_err(|_| PartyRefusal::Busy)?;

        Ok(Ready {
            song,
            _permit: permit,
            _answering: Answering::begun(&self.answering),
        })
    }

    fn asked_within(&self, within: Duration) -> bool {
        self.answering.load(Ordering::Acquire) > 0
            || self
                .asked_at
                .lock()
                .is_some_and(|asked| asked.elapsed() < within)
    }
}

struct Ready {
    song: Arc<dyn PartyServed>,
    _permit: OwnedSemaphorePermit,
    _answering: Answering,
}

struct RangeRead {
    size: u64,
    extension: Option<String>,
    offset: u64,
    bytes: Vec<u8>,
    cut: Option<PartyCut>,
}

fn read_range(song: &dyn PartyServed, offset: u64, asked: u32) -> io::Result<RangeRead> {
    let size = song.size()?;
    let offset = offset.min(size);

    let length = u64::from(asked.min(LARGEST_RANGE_SERVED)).min(size - offset);
    let mut bytes = vec![0; usize::try_from(length).unwrap_or(0)];
    let mut filled = 0;

    while filled < bytes.len() {
        let at = offset + u64::try_from(filled).unwrap_or(u64::MAX);

        if filled > 0 && !song.held_at(at) {
            break;
        }

        let read = match song.read_at(at, &mut bytes[filled..]) {
            Ok(0) => return Err(io::Error::from(io::ErrorKind::UnexpectedEof)),
            Ok(read) => read,
            Err(error) if filled > 0 && error.kind() == io::ErrorKind::WouldBlock => break,
            Err(error) => return Err(error),
        };

        filled += read;
    }

    bytes.truncate(filled);

    Ok(RangeRead {
        size,
        extension: song.extension(),
        offset,
        bytes,
        cut: song.cut(),
    })
}

async fn answered(send: &mut SendStream, answer: &RangeAnswer) -> Result<()> {
    send_frame(send, &answer.encoded()).await
}

async fn serve_a_range(
    served: Arc<Served>,
    mut send: SendStream,
    mut recv: RecvStream,
) -> Result<()> {
    let asked = timeout(ASKED_WITHIN, read_frame_at_most(&mut recv, ASK_AT_MOST))
        .await
        .map_err(|_| Error::StreamClosed)??
        .ok_or(Error::StreamClosed)?;
    let asked = RangeAsked::decoded(&asked)?;

    let ready = match served.refusal_of(&asked) {
        Ok(ready) => ready,

        Err(refusal) => {
            answered(&mut send, &RangeAnswer::Refused(refusal)).await?;

            let _ = send.finish();

            return Ok(());
        }
    };

    let song = Arc::clone(&ready.song);
    let row = asked.row;
    let read =
        tokio::task::spawn_blocking(move || read_range(song.as_ref(), asked.offset, asked.length))
            .await
            .map_err(|_| Error::StreamClosed)?;

    let read = match read {
        Ok(read) => read,

        Err(error) => {
            let refusal = PartyRefusal::of(&error);

            tracing::debug!(%error, ?refusal, "a party's song could not be read to serve it");

            if refusal.of_a_copy_that_would_not_read() {
                served.would_not_read(row);
            }

            answered(&mut send, &RangeAnswer::Refused(refusal)).await?;

            let _ = send.finish();

            return Ok(());
        }
    };

    let answer = RangeAnswer::Sending {
        size: read.size,
        extension: read.extension,
        offset: read.offset,
        length: u32::try_from(read.bytes.len()).unwrap_or(0),
        cut: read.cut,
    };

    answered(&mut send, &answer).await?;
    send.write_all(&read.bytes)
        .await
        .map_err(|source| Error::stream(StreamOp::Write, source))?;

    let _ = send.finish();

    drop(ready);

    Ok(())
}

async fn serve_a_guest(served: Arc<Served>, connection: Connection) {
    while let Ok((send, recv)) = connection.accept_bi().await {
        let served = Arc::clone(&served);

        tokio::spawn(async move {
            if let Err(error) = serve_a_range(served, send, recv).await {
                tracing::debug!(%error, "a range of a party's song was not served");
            }
        });
    }
}

struct Peer {
    endpoint: Endpoint,
    reflector: Arc<Reflector>,
    dialling: ClientConfig,
}

#[derive(Clone)]
struct Learnt {
    member: DeviceId,
    serving: PartyServing,
    a_guest: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Copied {
    pub(crate) seat: Option<DeviceId>,
    pub(crate) asked_of_a_guest: bool,
}

pub(super) struct Held {
    pub(super) blocks: BTreeMap<u64, Arc<[u8]>>,
    pub(super) cursor: u64,
    waited: bool,
    read_at: Option<Instant>,
    pub(super) given_up: bool,
    rows: Vec<(u64, Option<FrameSpan>)>,
}

pub(super) struct Song {
    pub(super) size: u64,
    extension: Option<String>,
    file: Option<u64>,
    copy_of: Option<DeviceId>,
    from_a_guest: Option<Learnt>,
    held_at_most: u64,
    pub(super) held: Mutex<Held>,
    pub(super) arrived: Condvar,
}

const fn blocks_in(size: u64) -> u64 {
    size.div_ceil(BLOCK_BYTES)
}

impl Song {
    pub(super) fn arriving(size: u64, extension: Option<String>, file: Option<u64>) -> Self {
        Self {
            size,
            extension,
            file,
            copy_of: None,
            from_a_guest: None,
            held_at_most: BLOCKS_HELD_AT_MOST,
            held: Mutex::new(Held {
                blocks: BTreeMap::new(),
                cursor: 0,
                waited: false,
                read_at: None,
                given_up: false,
                rows: Vec::new(),
            }),
            arrived: Condvar::new(),
        }
    }

    fn for_row(self, row: u64, span: Option<FrameSpan>) -> Self {
        self.held.lock().rows.push((row, span));
        self
    }

    fn copy_of(mut self, host: DeviceId, guest: Option<Learnt>) -> Self {
        self.copy_of = Some(guest.as_ref().map_or(host, |guest| guest.member));
        self.from_a_guest = guest;
        self
    }

    fn arriving_from_the_host(&self, host: DeviceId) -> bool {
        self.from_a_guest.is_none() && self.copy_of == Some(host) && !self.settled()
    }

    fn settled(&self) -> bool {
        let held = self.held.lock();

        held.given_up || self.whole(&held)
    }

    fn copied(&self) -> Copied {
        Copied {
            seat: self.copy_of,
            asked_of_a_guest: self.from_a_guest.is_some(),
        }
    }

    fn served_by_the_guest(&self, member: DeviceId) -> bool {
        self.from_a_guest
            .as_ref()
            .is_some_and(|guest| guest.member == member)
    }

    fn span_of(&self, row: u64) -> Option<Option<FrameSpan>> {
        self.held
            .lock()
            .rows
            .iter()
            .find(|(held, _)| *held == row)
            .map(|(_, span)| *span)
    }

    fn asked_by(&self) -> Option<u64> {
        self.held.lock().rows.last().map(|(row, _)| *row)
    }

    pub(super) fn whole(&self, held: &Held) -> bool {
        u64::try_from(held.blocks.len()).unwrap_or(u64::MAX) >= blocks_in(self.size)
    }

    fn in_part(&self) -> bool {
        blocks_in(self.size) > self.held_at_most
    }

    fn at_either_end(&self, index: u64) -> bool {
        index < BLOCKS_KEPT_AT_EITHER_END
            || index >= blocks_in(self.size).saturating_sub(BLOCKS_KEPT_AT_EITHER_END)
    }

    fn read_ahead(&self) -> u64 {
        self.held_at_most
            .saturating_sub(2 * BLOCKS_KEPT_AT_EITHER_END + BLOCKS_KEPT_BEHIND_THE_READER)
            .max(1)
    }

    fn moves_the_reader(&self, held: &Held, offset: u64) -> bool {
        !self.in_part()
            || !self.at_either_end(offset / BLOCK_BYTES)
            || Self::block_of(held, offset).is_none()
    }

    pub(super) fn wanted(&self, held: &Held) -> Option<(u64, u32)> {
        let count = blocks_in(self.size);
        let from = (held.cursor / BLOCK_BYTES).min(count);
        let missing = |index: &u64| !held.blocks.contains_key(index);

        let (first, until) = if self.in_part() {
            let until = from.saturating_add(self.read_ahead()).min(count);

            ((from..until).find(missing)?, until)
        } else {
            ((from..count).chain(0..from).find(missing)?, count)
        };

        let run = (first..until)
            .take_while(missing)
            .take(usize::try_from(BLOCKS_ASKED_AT_ONCE).unwrap_or(1))
            .count();
        let offset = first * BLOCK_BYTES;

        let length = (u64::try_from(run).unwrap_or(1) * BLOCK_BYTES).min(self.size - offset);

        Some((
            offset,
            u32::try_from(length).unwrap_or(LARGEST_RANGE_SERVED),
        ))
    }

    pub(super) fn hold(&self, offset: u64, bytes: &[u8]) {
        let mut held = self.held.lock();

        for (at, block) in bytes
            .chunks(usize::try_from(BLOCK_BYTES).unwrap_or(usize::MAX))
            .enumerate()
        {
            let index = (offset / BLOCK_BYTES).saturating_add(u64::try_from(at).unwrap_or(0));
            let begins = index.saturating_mul(BLOCK_BYTES);
            let whole_block =
                begins.saturating_add(BLOCK_BYTES).min(self.size) - begins.min(self.size);

            if u64::try_from(block.len()).unwrap_or(0) == whole_block {
                held.blocks.insert(index, Arc::from(block));
            }
        }

        if self.in_part() {
            self.let_go_of_the_farthest(&mut held);
        }

        drop(held);
        self.arrived.notify_all();
    }

    fn let_go_of_the_farthest(&self, held: &mut Held) {
        let at = held.cursor / BLOCK_BYTES;

        while u64::try_from(held.blocks.len()).unwrap_or(u64::MAX) > self.held_at_most {
            let behind = held
                .blocks
                .keys()
                .copied()
                .find(|index| *index < at && !self.at_either_end(*index));
            let ahead = held
                .blocks
                .keys()
                .rev()
                .copied()
                .find(|index| *index > at && !self.at_either_end(*index));

            let Some(farthest) = behind.or(ahead) else {
                return;
            };

            held.blocks.remove(&farthest);
        }
    }

    pub(super) fn give_up(&self) {
        self.held.lock().given_up = true;
        self.arrived.notify_all();
    }

    pub(super) fn block_of(held: &Held, offset: u64) -> Option<(Arc<[u8]>, usize)> {
        let index = offset / BLOCK_BYTES;
        let within = usize::try_from(offset - index * BLOCK_BYTES).unwrap_or(0);

        held.blocks
            .get(&index)
            .map(|block| (Arc::clone(block), within))
    }
}

pub(crate) struct Streaming {
    served: Arc<Served>,
    hosting: AtomicBool,
    relay_only: AtomicBool,
    before_guests_served: AtomicBool,
    wanted: AtomicBool,
    waited_in_vain: AtomicBool,
    brokered_in_vain: AtomicBool,
    relayed_here: AtomicBool,
    over: AtomicBool,
    peer: Mutex<Option<Arc<Peer>>>,
    runtime: Mutex<Option<Handle>>,
    asked: UnboundedSender<Asked>,
    learnt: Mutex<Option<Learnt>>,
    handed_from: Mutex<Vec<Learnt>>,
    vouching_here_since: Mutex<Option<Instant>>,
    learning: Condvar,
    served_by: Mutex<VecDeque<(u64, Option<Learnt>)>>,
    told_who_serves: Notify,
    fetched_from: Mutex<BTreeSet<DeviceId>>,
    songs: Mutex<Vec<Arc<Song>>>,
    wake: Notify,
    fetching: AtomicBool,
    connections: Mutex<BTreeMap<DeviceId, Arc<Dialling<Option<Connection>>>>>,
    stun: Mutex<Option<Arc<str>>>,
    resolver: Resolver,
    resolving: Arc<AtomicBool>,
    public: Learning<Option<(Instant, Option<SocketAddr>)>>,
    public_alone: AtomicBool,
    punched: Mutex<Vec<(DeviceId, UnboundedSender<Vec<SocketAddr>>)>>,
}

impl Streaming {
    pub(crate) fn new(asked: UnboundedSender<Asked>, hosting: bool) -> Self {
        Self {
            served: Arc::new(Served::default()),
            hosting: AtomicBool::new(hosting),
            relay_only: AtomicBool::new(false),
            before_guests_served: AtomicBool::new(false),
            wanted: AtomicBool::new(false),
            waited_in_vain: AtomicBool::new(false),
            brokered_in_vain: AtomicBool::new(false),
            relayed_here: AtomicBool::new(false),
            over: AtomicBool::new(false),
            peer: Mutex::new(None),
            runtime: Mutex::new(None),
            asked,
            learnt: Mutex::new(None),
            handed_from: Mutex::new(Vec::new()),
            vouching_here_since: Mutex::new(None),
            learning: Condvar::new(),
            served_by: Mutex::new(VecDeque::new()),
            told_who_serves: Notify::new(),
            fetched_from: Mutex::new(BTreeSet::new()),
            songs: Mutex::new(Vec::new()),
            wake: Notify::new(),
            fetching: AtomicBool::new(false),
            connections: Mutex::new(BTreeMap::new()),
            stun: Mutex::new(None),
            resolver: resolved_by_the_system(),
            resolving: Arc::new(AtomicBool::new(false)),
            public: Learning::new(None),
            public_alone: AtomicBool::new(false),
            punched: Mutex::new(Vec::new()),
        }
    }

    pub(crate) fn opened(self: &Arc<Self>, seed: &[u8; 32]) -> Result<()> {
        let identity = PeerIdentity::of_seed(seed)?;
        let socket = peer_socket()?;
        let reflector = Reflector::over(TokioRuntime.wrap_udp_socket(socket).map_err(Error::Bind)?);

        let endpoint = Endpoint::new_with_abstract_socket(
            EndpointConfig::default(),
            Some(identity.serving()?),
            Arc::clone(&reflector) as Arc<dyn AsyncUdpSocket>,
            Arc::new(TokioRuntime),
        )
        .map_err(Error::Bind)?;
        let peer = Arc::new(Peer {
            endpoint: endpoint.clone(),
            reflector,
            dialling: identity.dialling()?,
        });

        *self.runtime.lock() = Some(Handle::current());
        *self.peer.lock() = Some(peer);

        let streaming = Arc::clone(self);

        tokio::spawn(async move {
            while let Some(incoming) = endpoint.accept().await {
                if !streaming.serves_anyone() {
                    incoming.refuse();
                    continue;
                }

                let served = Arc::clone(&streaming.served);

                tokio::spawn(async move {
                    match incoming.await {
                        Ok(connection) => serve_a_guest(served, connection).await,
                        Err(error) => tracing::debug!(%error, "a guest did not reach this seat"),
                    }
                });
            }
        });

        Ok(())
    }

    fn serves_anyone(&self) -> bool {
        self.hosting.load(Ordering::Acquire) || self.served.serves_anyone()
    }

    fn peer(&self) -> Option<Arc<Peer>> {
        self.peer.lock().clone()
    }

    pub(crate) fn through_the_relay_alone(&self) {
        self.relay_only.store(true, Ordering::Release);
    }

    pub(crate) fn as_a_build_before_guests_served(&self) {
        self.before_guests_served.store(true, Ordering::Release);
    }

    pub(crate) fn before_guests_served(&self) -> bool {
        self.before_guests_served.load(Ordering::Acquire)
    }

    pub(crate) fn is_hosting(&self) -> bool {
        self.hosting.load(Ordering::Acquire)
    }

    pub(crate) fn learn_the_public_address_from(&self, stun: Option<String>) {
        *self.stun.lock() = stun
            .filter(|stun| !stun.trim().is_empty())
            .map(|stun| Arc::from(stun.trim()));
    }

    pub(crate) fn offer_the_public_address_alone(&self) {
        self.public_alone.store(true, Ordering::Release);
    }

    async fn public_here(&self) -> Option<SocketAddr> {
        let stun = self.stun.lock().clone()?;
        let peer = self.peer()?;
        let mut learnt = self.public.lock().await;

        if let Some((at, public)) = *learnt
            && at.elapsed() < PUBLIC_ADDRESS_KEPT_FOR
        {
            return public;
        }

        let asked = async {
            let server = resolved(&stun, Arc::clone(&self.resolver), &self.resolving).await?;

            peer.reflector.ask(server).await
        };
        let public = match asked.await {
            Ok(public) => Some(public),

            Err(error) => {
                tracing::debug!(%error, %stun, "a party seat could not learn its public address");
                None
            }
        };

        *learnt = Some((Instant::now(), public));
        public
    }

    pub(crate) fn dialling(&self, member: DeviceId) -> bool {
        self.punched
            .lock()
            .iter()
            .any(|(toward, _)| *toward == member)
    }

    async fn punch_toward(&self, member: DeviceId) -> bool {
        let Some(public) = self.public_here().await else {
            return false;
        };

        self.dialling(member)
            && self
                .asked
                .send(Asked::Punch {
                    to: member,
                    public: Some(public),
                })
                .is_ok()
    }

    pub(crate) fn punched_by_a_guest(
        self: &Arc<Self>,
        guest: DeviceId,
        addresses: Vec<SocketAddr>,
    ) {
        let Some(peer) = self.peer() else {
            return;
        };

        if !addresses.is_empty() {
            tokio::spawn(async move {
                let reached = dialled_within(
                    &peer.endpoint,
                    &peer.dialling,
                    &addresses,
                    guest,
                    PUNCH_DIALLED_WITHIN,
                )
                .await;

                if let Ok(connection) = reached {
                    connection.close(0_u32.into(), &[]);
                }
            });
        }

        let streaming = Arc::clone(self);

        tokio::spawn(async move {
            let public = streaming.public_here().await;
            let _ = streaming.asked.send(Asked::Punch { to: guest, public });
        });
    }

    pub(crate) fn punched_by_the_one_dialled(&self, member: DeviceId, addresses: &[SocketAddr]) {
        for (toward, heard) in self.punched.lock().iter() {
            if *toward == member {
                let _ = heard.send(addresses.to_vec());
            }
        }
    }

    pub(crate) fn host_now(&self) {
        self.hosting.store(true, Ordering::Release);

        let host = self.learnt.lock().take();

        if let Some(host) = host {
            self.handed_on_from(host);
        }

        *self.vouching_here_since.lock() = Some(Instant::now());
        self.learning.notify_all();
        self.wake.notify_one();
    }

    pub(crate) fn hosted_by_another(&self) {
        let host = self.learnt.lock().take();

        if let Some(host) = host
            && self.arriving_from_the_host(host.member)
        {
            if let Some(peer) = self.peer() {
                peer.reflector.relay().open_toward(host.member);
            }

            self.handed_on_from(host);
        }

        self.brokered_in_vain.store(false, Ordering::Release);
        self.learning.notify_all();
        self.wake.notify_one();
    }

    fn handed_on_from(&self, host: Learnt) {
        let before: Vec<DeviceId> = self
            .handed_from
            .lock()
            .iter()
            .map(|before| before.member)
            .collect();
        let still_arriving: Vec<DeviceId> = before
            .into_iter()
            .filter(|before| *before != host.member && self.arriving_from_the_host(*before))
            .collect();
        let mut handed_from = self.handed_from.lock();

        handed_from.retain(|before| still_arriving.contains(&before.member));
        handed_from.push(Learnt {
            a_guest: true,
            ..host
        });
    }

    fn arriving_from_the_host(&self, host: DeviceId) -> bool {
        self.songs
            .lock()
            .iter()
            .any(|song| song.arriving_from_the_host(host))
    }

    fn let_go_of_a_host_handed_from_once_nothing_arrives(&self, song: &Song) {
        if let Some(host) = song.copy_of
            && song.from_a_guest.is_none()
            && song.settled()
            && !self.arriving_from_the_host(host)
        {
            self.handed_from
                .lock()
                .retain(|handed_from| handed_from.member != host);
        }
    }

    fn let_go_of_what_the_host_had_not_sent(&self, host: DeviceId) {
        self.songs.lock().retain(|song| {
            let unfinished = song.arriving_from_the_host(host);

            if unfinished {
                song.give_up();
            }
            !unfinished
        });
    }

    pub(crate) fn vouch_for_here(&self) -> Vec<(DeviceId, Token)> {
        let mut serving_here: Vec<(DeviceId, Token)> = Vec::new();

        for song in self.songs.lock().iter() {
            if let Some(guest) = &song.from_a_guest
                && !song.held.lock().given_up
                && !serving_here
                    .iter()
                    .any(|(member, _)| *member == guest.member)
            {
                serving_here.push((guest.member, guest.serving.ticket.clone()));
            }
        }

        if !serving_here.is_empty() {
            *self.vouching_here_since.lock() = Some(Instant::now());
        }
        serving_here
    }

    fn vouching_here(&self) -> bool {
        self.vouching_here_since
            .lock()
            .is_some_and(|since| since.elapsed() < ARRIVING_WAITED_FOR)
    }

    pub(crate) fn handed_on(&self) {
        if let Some(peer) = self.peer() {
            let relay = peer.reflector.relay();

            for member in self.served.members() {
                relay.open_toward(member);
            }
        }
    }

    pub(crate) fn asked_within(&self, within: Duration) -> bool {
        self.served.asked_within(within)
    }

    pub(crate) fn admit(&self, members: impl IntoIterator<Item = DeviceId>) {
        if let Some(peer) = self.peer() {
            peer.reflector.relay().admit(members);
        }
    }

    pub(crate) fn relay_attached(&self, out: tokio::sync::mpsc::Sender<Vec<u8>>) {
        if let Some(peer) = self.peer() {
            let relay = peer.reflector.relay();

            relay.attach(out);
            self.relayed_here.store(true, Ordering::Release);

            if !self.is_hosting() {
                for member in self.served.members() {
                    relay.open_toward(member);
                }
            }
        }
    }

    pub(crate) fn relay_detached(&self) {
        self.relayed_here.store(false, Ordering::Release);

        if let Some(peer) = self.peer() {
            peer.reflector.relay().detach();
        }
    }

    pub(crate) fn relayed_arrived(&self, from: DeviceId, datagram: Vec<u8>) {
        if let Some(peer) = self.peer() {
            peer.reflector.relay().arrived(from, datagram);
        }
    }

    pub(crate) fn is_relayed_here(&self) -> bool {
        self.relayed_here.load(Ordering::Acquire)
    }

    pub(crate) fn serve(&self, rows: Vec<(u64, Arc<dyn PartyServed>)>, window: Vec<u64>) {
        self.served
            .unread
            .lock()
            .retain(|unread| rows.iter().any(|(row, _)| row == unread));
        *self.served.rows.write() = rows;
        *self.served.window.write() = window;
    }

    pub(crate) fn reads_row(&self, row: u64) -> bool {
        self.served.read_here(row)
    }

    pub(crate) fn in_the_window(&self, row: u64) -> bool {
        self.served.window.read().contains(&row)
    }

    pub(crate) fn ticket_for(&self, member: DeviceId) -> Result<Token> {
        self.served.ticket_for(member)
    }

    pub(crate) fn vouch(&self, member: DeviceId, ticket: Token) {
        self.served.vouch(member, ticket);

        if let Some(peer) = self.peer() {
            peer.reflector.relay().open_toward(member);
        }
    }

    pub(crate) fn serves(&self, member: DeviceId) -> bool {
        self.served.serves(member)
    }

    pub(crate) fn fetches_from(&self, member: DeviceId) -> bool {
        self.fetched_from.lock().contains(&member)
    }

    pub(crate) fn paired(&self) -> Vec<DeviceId> {
        let mut paired = self.served.members();
        let fetched_from: Vec<DeviceId> = self.fetched_from.lock().iter().copied().collect();
        let handed_from: Vec<DeviceId> = self
            .handed_from
            .lock()
            .iter()
            .map(|host| host.member)
            .collect();

        for member in fetched_from.into_iter().chain(handed_from) {
            if !paired.contains(&member) {
                paired.push(member);
            }
        }
        paired
    }

    pub(crate) fn told_who_serves(&self, row: u64, by: Option<PartySource>) {
        let by = by.map(|by| Learnt {
            member: by.member,
            serving: by.serving,
            a_guest: true,
        });

        if let Some(by) = &by {
            self.fetched_from.lock().insert(by.member);
        }

        let mut served_by = self.served_by.lock();

        served_by.retain(|(told, _)| *told != row);

        if served_by.len() >= SERVED_BY_KEPT_AT_MOST {
            served_by.pop_front();
        }

        served_by.push_back((row, by));
        drop(served_by);

        self.brokered_in_vain.store(false, Ordering::Release);
        self.told_who_serves.notify_waiters();
    }

    pub(crate) fn forget_member(&self, member: DeviceId) {
        if self.reached_directly_after_handing_on(member) {
            return;
        }

        self.served.forget(member);
        self.served_by
            .lock()
            .retain(|(_, by)| by.as_ref().is_none_or(|by| by.member != member));

        if self.fetched_from.lock().remove(&member) {
            self.songs.lock().retain(|song| {
                let from_them = song.served_by_the_guest(member);

                if from_them {
                    song.give_up();
                }
                !from_them
            });
        }

        let slot = self.connections.lock().remove(&member);

        if let Some(slot) = slot
            && let Ok(mut held) = slot.try_lock()
            && let Some(connection) = held.take()
        {
            connection.close(0_u32.into(), &[]);
        }
    }

    fn reached_directly_after_handing_on(&self, member: DeviceId) -> bool {
        if !self
            .handed_from
            .lock()
            .iter()
            .any(|old| old.member == member)
        {
            return false;
        }

        let slot = self.connections.lock().get(&member).cloned();
        let relay = self.peer().map(|peer| Arc::clone(&peer.reflector));
        let direct = slot.is_some_and(|slot| {
            slot.try_lock().is_ok_and(|held| {
                held.as_ref().is_some_and(|connection| {
                    connection.close_reason().is_none()
                        && relay.as_ref().is_none_or(|relay| {
                            relay.relay().device_at(connection.remote_address()) != Some(member)
                        })
                })
            })
        });

        if !direct {
            self.handed_from.lock().retain(|old| old.member != member);
            self.let_go_of_what_the_host_had_not_sent(member);
        }
        direct
    }

    pub(crate) fn keep_members(&self, members: &[DeviceId]) {
        let gone: Vec<DeviceId> = self
            .paired()
            .into_iter()
            .filter(|member| !members.contains(member))
            .collect();

        self.served.keep_only(members);

        for member in gone {
            self.forget_member(member);
        }
    }

    pub(crate) async fn candidates(&self, server: &str) -> Vec<SocketAddr> {
        let Some(peer) = self.peer() else {
            return Vec::new();
        };
        let Ok(local) = peer.endpoint.local_addr() else {
            return Vec::new();
        };

        if self.public_alone.load(Ordering::Acquire) {
            return Vec::new();
        }

        let port = local.port();
        let mut candidates = Vec::new();

        if let Some(route) = server_route(server).await {
            candidates.extend(routed_candidates(route, port));
        }

        candidates.extend(
            addresses_here()
                .into_iter()
                .map(|address| SocketAddr::new(address, port)),
        );

        if local.is_ipv6() {
            candidates.extend(
                global_addresses_here()
                    .into_iter()
                    .map(|address| SocketAddr::new(address, port)),
            );
        }

        let mut once = Vec::new();

        for candidate in candidates {
            if !once.contains(&candidate) {
                once.push(candidate);
            }
        }

        once.truncate(CANDIDATES_TOLD_AT_MOST);
        once
    }

    pub(crate) fn wants_to_stream(&self) -> bool {
        self.wanted.load(Ordering::Acquire)
    }

    pub(crate) fn learn(&self, host: DeviceId, serving: PartyServing) {
        *self.learnt.lock() = Some(Learnt {
            member: host,
            serving,
            a_guest: false,
        });
        self.waited_in_vain.store(false, Ordering::Release);
        self.learning.notify_all();
        self.wake.notify_one();
    }

    pub(crate) fn forget_the_serving(&self) {
        *self.learnt.lock() = None;
        self.brokered_in_vain.store(false, Ordering::Release);
        self.learning.notify_all();
    }

    fn learnt(&self) -> Option<Learnt> {
        self.learnt.lock().clone()
    }

    fn want(&self) {
        let first = !self.wanted.swap(true, Ordering::AcqRel);

        if first || self.learnt.lock().is_none() {
            let _ = self.asked.send(Asked::WouldStream);
        }
    }

    fn song(&self, row: u64) -> Option<(Arc<Song>, Option<FrameSpan>)> {
        self.songs
            .lock()
            .iter()
            .find_map(|song| song.span_of(row).map(|span| (Arc::clone(song), span)))
    }

    fn handed(
        self: &Arc<Self>,
        song: Arc<Song>,
        row: u64,
        span: Option<FrameSpan>,
    ) -> PartyStreamed {
        PartyStreamed {
            song,
            row,
            span,
            streaming: Arc::clone(self),
        }
    }

    fn streamed(self: &Arc<Self>, row: u64) -> Option<PartyStreamed> {
        if self.hosting.load(Ordering::Acquire) {
            return None;
        }

        if let Some((song, span)) = self.song(row) {
            return Some(self.handed(song, row, span));
        }

        if self.is_over() {
            return None;
        }

        self.want();

        let learnt = {
            let mut learnt = self.learnt.lock();
            let deadline = Instant::now() + SERVING_LEARNT_WITHIN;

            while learnt.is_none()
                && !self.waited_in_vain.load(Ordering::Acquire)
                && !self.is_over()
            {
                if self.learning.wait_until(&mut learnt, deadline).timed_out() {
                    self.waited_in_vain.store(true, Ordering::Release);
                    break;
                }
            }
            learnt.clone().filter(|_| !self.is_over())
        }?;
        let runtime = self.runtime.lock().clone()?;
        let (answer, answered) = handed::channel();
        let streaming = Arc::clone(self);
        let host = learnt.member;

        runtime.spawn(async move {
            let header = streaming.header_from_whoever_serves(&learnt, row).await;
            let _ = answer.send(header);
        });

        let (header, from_a_guest) = match answered.recv_timeout(HEADER_ANSWERED_WITHIN) {
            Ok(Ok(header)) => header,

            Ok(Err(error)) => {
                tracing::debug!(%error, row, "no seat of the party streamed a song");
                return None;
            }

            Err(_) => return None,
        };

        let span = header.cut.map(|cut| cut.span);
        let song = self.held_for(row, header, host, from_a_guest)?;

        self.fetch_on(&runtime);
        self.wake.notify_one();

        Some(self.handed(song, row, span))
    }

    async fn header_from_whoever_serves(
        self: &Arc<Self>,
        host: &Learnt,
        row: u64,
    ) -> Result<(Header, Option<Learnt>)> {
        match self.header_of(host, row).await {
            Err(Error::PartyRefused(refusal))
                if refusal.sends_the_asker_elsewhere() && !self.before_guests_served() =>
            {
                let Some(guest) = self.who_serves(row).await else {
                    return Err(Error::PartyRefused(refusal));
                };

                Ok((self.header_of(&guest, row).await?, Some(guest)))
            }

            header => header.map(|header| (header, None)),
        }
    }

    fn told_for(&self, row: u64) -> Option<Option<Learnt>> {
        let mut served_by = self.served_by.lock();

        let at = served_by.iter().position(|(told, _)| *told == row)?;

        served_by.remove(at).map(|(_, by)| by)
    }

    async fn who_serves(&self, row: u64) -> Option<Learnt> {
        if self.brokered_in_vain.load(Ordering::Acquire) {
            return None;
        }

        self.served_by.lock().retain(|(told, _)| *told != row);

        if self.asked.send(Asked::WhoServes(row)).is_err() {
            return None;
        }

        let deadline = tokio::time::Instant::now() + SERVING_LEARNT_WITHIN;

        loop {
            let told = self.told_who_serves.notified();

            tokio::pin!(told);
            told.as_mut().enable();

            if let Some(by) = self.told_for(row) {
                return by;
            }

            if timeout_at(deadline, told).await.is_err() {
                self.brokered_in_vain.store(true, Ordering::Release);
                return None;
            }
        }
    }

    fn held_for(
        &self,
        row: u64,
        header: Header,
        host: DeviceId,
        from_a_guest: Option<Learnt>,
    ) -> Option<Arc<Song>> {
        let mut songs = self.songs.lock();
        let span = header.cut.map(|cut| cut.span);
        let copy_of = Some(from_a_guest.as_ref().map_or(host, |guest| guest.member));

        if let Some((song, _)) = songs
            .iter()
            .find_map(|song| song.span_of(row).map(|span| (Arc::clone(song), span)))
        {
            return Some(song);
        }

        if let Some(cut) = header.cut
            && let Some(song) = songs.iter().find(|song| {
                song.file == Some(cut.file)
                    && song.copy_of == copy_of
                    && !song.held.lock().given_up
                    && song.size == header.size
                    && song.extension == header.extension
            })
        {
            song.held.lock().rows.push((row, span));
            return Some(Arc::clone(song));
        }

        if songs.len() >= SONGS_STREAMED_AT_MOST {
            return None;
        }

        let song = Arc::new(
            Song::arriving(
                header.size,
                header.extension,
                header.cut.map(|cut| cut.file),
            )
            .for_row(row, span)
            .copy_of(host, from_a_guest),
        );

        songs.push(Arc::clone(&song));
        Some(song)
    }

    fn fetch_on(self: &Arc<Self>, runtime: &Handle) {
        if self.fetching.swap(true, Ordering::AcqRel) {
            return;
        }

        let streaming = Arc::clone(self);

        runtime.spawn(async move { streaming.fetch().await });
    }

    pub(crate) fn holds(&self, row: u64) -> bool {
        self.song(row).is_some()
    }

    fn served_from(&self, row: u64) -> Option<Copied> {
        self.song(row).map(|(song, _)| song.copied())
    }

    pub(crate) fn keep_only(&self, rows: &[u64]) {
        let mut songs = self.songs.lock();

        songs.retain(|song| {
            let mut held = song.held.lock();

            held.rows.retain(|(row, _)| rows.contains(row));

            let kept = !held.rows.is_empty();

            drop(held);

            if !kept {
                song.give_up();
            }
            kept
        });
        songs.sort_by_key(|song| {
            song.held
                .lock()
                .rows
                .iter()
                .filter_map(|(held, _)| rows.iter().position(|row| row == held))
                .min()
        });
    }

    pub(crate) fn stop(&self) {
        for song in self.songs.lock().drain(..) {
            song.give_up();
        }

        self.end();
    }

    pub(crate) fn end(&self) {
        let waiting_to_learn = self.learnt.lock();

        self.over.store(true, Ordering::Release);
        drop(waiting_to_learn);
        self.learning.notify_all();
    }

    fn is_over(&self) -> bool {
        self.over.load(Ordering::Acquire)
    }

    fn slot_of(&self, member: DeviceId) -> Arc<Dialling<Option<Connection>>> {
        Arc::clone(self.connections.lock().entry(member).or_default())
    }

    async fn connected(self: &Arc<Self>, learnt: &Learnt) -> Result<Connection> {
        let slot = self.slot_of(learnt.member);
        let mut held = slot.lock().await;

        if let Some(connection) = held.as_ref()
            && connection.close_reason().is_none()
        {
            return Ok(connection.clone());
        }

        let peer = self.peer().ok_or(Error::Stopped)?;
        let direct = !self.relay_only.load(Ordering::Acquire);
        let mut reached = Err(Error::Unreachable(learnt.member));

        if direct {
            reached = self.dialled_directly(&peer, learnt).await;
        }

        if reached.is_err()
            && learnt.serving.relayed
            && self.is_relayed_here()
            && let Some(through) = peer.reflector.relay().address_of(learnt.member)
        {
            reached = dialled_within(
                &peer.endpoint,
                &peer.dialling,
                &[through],
                learnt.member,
                RELAY_DIAL_WITHIN,
            )
            .await;
        }

        let connection = reached?;

        *held = Some(connection.clone());
        Ok(connection)
    }

    async fn dialled_directly(
        self: &Arc<Self>,
        peer: &Peer,
        learnt: &Learnt,
    ) -> Result<Connection> {
        let toward = learnt.member;
        let (heard, answers) = unbounded_channel();

        self.punched.lock().push((toward, heard));

        let streaming = Arc::clone(self);
        let punching = tokio::spawn(async move { streaming.punch_toward(toward).await });
        let reached = dialled_as_punched(
            &peer.endpoint,
            &peer.dialling,
            Punching {
                toward,
                first: learnt.serving.candidates.clone(),
                punching,
                answers,
            },
        )
        .await;

        self.punched
            .lock()
            .retain(|(dialled, _)| *dialled != toward);
        reached
    }

    async fn forget_the_connection(&self, member: DeviceId) {
        let slot = self.connections.lock().get(&member).cloned();

        if let Some(slot) = slot
            && let Some(connection) = slot.lock().await.take()
        {
            connection.close(0_u32.into(), &[]);
        }
    }

    async fn ranged(
        self: &Arc<Self>,
        learnt: &Learnt,
        row: u64,
        offset: u64,
        length: u32,
    ) -> Result<(RangeAnswer, Vec<u8>)> {
        let connection = self.connected(learnt).await?;
        let asked = RangeAsked {
            ticket: learnt.serving.ticket.clone(),
            row,
            offset,
            length,
        };

        timeout(RANGE_ANSWERED_WITHIN, async {
            let (mut send, mut recv) = connection
                .open_bi()
                .await
                .map_err(|source| Error::Connection(Box::new(source)))?;

            send_frame(&mut send, &asked.encoded()).await?;

            let _ = send.finish();

            let answer = read_frame_at_most(&mut recv, ANSWER_AT_MOST)
                .await?
                .ok_or(Error::StreamClosed)?;
            let answer = RangeAnswer::decoded(&answer)?;
            let RangeAnswer::Sending { length, .. } = answer else {
                return Ok((answer, Vec::new()));
            };

            if length > LARGEST_RANGE_SERVED {
                return Err(Error::Oversized {
                    length: usize::try_from(length).unwrap_or(usize::MAX),
                });
            }

            let mut bytes = vec![0; usize::try_from(length).unwrap_or(0)];

            recv.read_exact(&mut bytes)
                .await
                .map_err(|source| Error::stream(StreamOp::Read, io::Error::other(source)))?;
            Ok((answer, bytes))
        })
        .await
        .map_err(|_| Error::Unreachable(learnt.member))?
    }

    async fn header_of(self: &Arc<Self>, learnt: &Learnt, row: u64) -> Result<Header> {
        let asked_until = tokio::time::Instant::now() + ARRIVING_WAITED_FOR;

        loop {
            match self.ranged(learnt, row, 0, 0).await {
                Ok((
                    RangeAnswer::Sending {
                        size,
                        extension,
                        cut,
                        ..
                    },
                    _,
                )) => {
                    return Ok(Header {
                        size,
                        extension,
                        cut,
                    });
                }

                Ok((RangeAnswer::Refused(refusal), _))
                    if asked_again(refusal, learnt)
                        && tokio::time::Instant::now() + FETCH_TRIED_AGAIN_AFTER < asked_until =>
                {
                    tokio::time::sleep(FETCH_TRIED_AGAIN_AFTER).await;
                }

                Ok((RangeAnswer::Refused(refusal), _)) => {
                    if refusal == PartyRefusal::NotInTheRoom && !learnt.a_guest {
                        self.forget_the_serving();
                    }

                    return Err(Error::PartyRefused(refusal));
                }

                Err(error) => {
                    self.forget_the_connection(learnt.member).await;
                    return Err(error);
                }
            }
        }
    }

    fn next_work(&self) -> Option<(Arc<Song>, u64, u32, Learnt)> {
        let hosts: Vec<Learnt> = self
            .learnt()
            .into_iter()
            .chain(self.handed_from.lock().iter().cloned())
            .collect();
        let songs = self.songs.lock();

        let open: Vec<Open<'_>> = songs
            .iter()
            .filter_map(|song| {
                let learnt = song.from_a_guest.clone().or_else(|| {
                    hosts
                        .iter()
                        .find(|host| song.copy_of == Some(host.member))
                        .cloned()
                })?;
                let held = song.held.lock();

                if held.given_up {
                    return None;
                }

                Some(Open {
                    song,
                    waited: held.waited,
                    read_at: held.read_at,
                    learnt,
                    wanted: song.wanted(&held)?,
                })
            })
            .collect();
        let chosen = open
            .iter()
            .find(|open| open.waited)
            .or_else(|| {
                open.iter()
                    .filter(|open| open.read_at.is_some())
                    .max_by_key(|open| open.read_at)
            })
            .or_else(|| open.first())?;

        Some((
            Arc::clone(chosen.song),
            chosen.wanted.0,
            chosen.wanted.1,
            chosen.learnt.clone(),
        ))
    }

    async fn fetch(self: Arc<Self>) {
        loop {
            let Some((song, offset, length, learnt)) = self.next_work() else {
                let _ = timeout(FETCHER_LOOKS_EVERY, self.wake.notified()).await;

                continue;
            };

            let Some(row) = song.asked_by() else {
                song.give_up();
                continue;
            };

            match self.ranged(&learnt, row, offset, length).await {
                Ok((RangeAnswer::Sending { offset: at, .. }, bytes)) if at == offset => {
                    song.hold(offset, &bytes);
                }

                Ok((RangeAnswer::Sending { .. }, _)) => song.give_up(),

                Ok((RangeAnswer::Refused(PartyRefusal::NotInTheRoom), _)) if !learnt.a_guest => {
                    self.forget_the_serving();

                    let _ = self.asked.send(Asked::WouldStream);

                    tokio::time::sleep(FETCH_TRIED_AGAIN_AFTER).await;
                }

                Ok((RangeAnswer::Refused(PartyRefusal::Busy | PartyRefusal::Arriving), _)) => {
                    tokio::time::sleep(FETCH_TRIED_AGAIN_AFTER).await;
                }

                Ok((RangeAnswer::Refused(PartyRefusal::NotInTheRoom), _))
                    if learnt.a_guest && self.vouching_here() =>
                {
                    tokio::time::sleep(FETCH_TRIED_AGAIN_AFTER).await;
                }

                Ok((RangeAnswer::Refused(_), _)) => song.give_up(),

                Err(error) => {
                    tracing::debug!(%error, "a range of a party's song did not arrive");
                    self.forget_the_connection(learnt.member).await;
                    if learnt.a_guest {
                        song.give_up();
                    } else {
                        tokio::time::sleep(FETCH_TRIED_AGAIN_AFTER).await;
                    }
                }
            }

            self.let_go_of_a_host_handed_from_once_nothing_arrives(&song);
        }
    }
}

struct Open<'a> {
    song: &'a Arc<Song>,
    waited: bool,
    read_at: Option<Instant>,
    learnt: Learnt,
    wanted: (u64, u32),
}

const fn asked_again(refusal: PartyRefusal, learnt: &Learnt) -> bool {
    match refusal {
        PartyRefusal::Arriving | PartyRefusal::Busy => true,
        PartyRefusal::NotInTheRoom => learnt.a_guest,
        PartyRefusal::NotQueued
        | PartyRefusal::Unreadable
        | PartyRefusal::ServiceRefused
        | PartyRefusal::BrokenOff
        | PartyRefusal::TooLarge
        | PartyRefusal::Unknown => false,
    }
}

struct Punching {
    toward: DeviceId,
    first: Vec<SocketAddr>,
    punching: JoinHandle<bool>,
    answers: UnboundedReceiver<Vec<SocketAddr>>,
}

fn dial_each(
    endpoint: &Endpoint,
    config: &ClientConfig,
    candidates: &[SocketAddr],
    dialled: &mut Vec<SocketAddr>,
    attempts: &mut JoinSet<std::result::Result<Connection, quinn::ConnectionError>>,
) -> bool {
    let mut any = false;

    for candidate in candidates {
        if dialled.contains(candidate) {
            continue;
        }

        dialled.push(*candidate);

        match endpoint.connect_with(config.clone(), *candidate, PEER_NAME) {
            Ok(connecting) => {
                attempts.spawn(connecting);
                any = true;
            }

            Err(error) => {
                tracing::debug!(%error, %candidate, "a party's seat could not be dialled there");
            }
        }
    }
    any
}

async fn finished(punching: Option<&mut JoinHandle<bool>>) -> bool {
    match punching {
        Some(punching) => punching.await.unwrap_or(false),
        None => std::future::pending().await,
    }
}

async fn dialled_as_punched(
    endpoint: &Endpoint,
    config: &ClientConfig,
    mut punching: Punching,
) -> Result<Connection> {
    let mut attempts = JoinSet::new();
    let mut dialled = Vec::new();
    let mut until = tokio::time::Instant::now() + DIRECT_DIAL_WITHIN;
    let mut still_punching = Some(punching.punching);
    let mut punched = false;
    let mut answering = true;

    dial_each(
        endpoint,
        config,
        &punching.first,
        &mut dialled,
        &mut attempts,
    );

    while !attempts.is_empty() || still_punching.is_some() || punched {
        tokio::select! {
            attempt = attempts.join_next(), if !attempts.is_empty() => {
                if let Some(Ok(Ok(connection))) = attempt {
                    return Ok(connection);
                }
            }
            sent = finished(still_punching.as_mut()), if still_punching.is_some() => {
                still_punching = None;
                punched = sent;
            }
            answered = punching.answers.recv(), if answering => match answered {
                Some(addresses) => {
                    if dial_each(endpoint, config, &addresses, &mut dialled, &mut attempts) {
                        until = until.max(tokio::time::Instant::now() + PUNCH_ANSWER_DIALLED_WITHIN);
                    }
                }
                None => answering = false,
            },
            () = sleep_until(until) => break,
        }
    }

    Err(Error::Unreachable(punching.toward))
}

async fn server_route(server: &str) -> Option<SocketAddr> {
    if let Some(web) = web_address(server) {
        return tokio::net::lookup_host((web.host.as_str(), web.port))
            .await
            .ok()?
            .next();
    }

    resolve(server).await.ok()?.0.first().copied()
}

#[derive(Clone)]
pub struct PartyStreams {
    streaming: Arc<Streaming>,
}

impl PartyStreams {
    pub(crate) const fn of(streaming: Arc<Streaming>) -> Self {
        Self { streaming }
    }

    pub fn streamed(&self, row: u64) -> Option<PartyStreamed> {
        self.streaming.streamed(row)
    }

    pub fn holds(&self, row: u64) -> bool {
        self.streaming.holds(row)
    }

    pub(crate) fn served_from(&self, row: u64) -> Option<Copied> {
        self.streaming.served_from(row)
    }

    pub fn keep_only(&self, rows: &[u64]) {
        self.streaming.keep_only(rows);
    }
}

#[derive(Clone)]
pub struct PartyStreamed {
    song: Arc<Song>,
    row: u64,
    span: Option<FrameSpan>,
    streaming: Arc<Streaming>,
}

impl PartyStreamed {
    pub const fn row(&self) -> u64 {
        self.row
    }

    pub const fn span(&self) -> Option<FrameSpan> {
        self.span
    }

    pub fn size(&self) -> u64 {
        self.song.size
    }

    pub fn extension(&self) -> Option<&str> {
        self.song.extension.as_deref()
    }

    pub fn held_whole(row: u64, extension: Option<String>, bytes: &[u8]) -> Self {
        let (asked, _) = unbounded_channel();
        let song = Song::arriving(u64::try_from(bytes.len()).unwrap_or(0), extension, None)
            .for_row(row, None);

        song.hold(0, bytes);
        Self {
            song: Arc::new(song),
            row,
            span: None,
            streaming: Arc::new(Streaming::new(asked, false)),
        }
    }

    #[must_use]
    pub const fn cut_to(mut self, span: FrameSpan) -> Self {
        self.span = Some(span);
        self
    }

    pub fn whole(&self) -> bool {
        self.song.whole(&self.song.held.lock())
    }

    pub fn held_in_part(&self) -> bool {
        self.song.in_part()
    }

    pub fn let_go(&self) -> bool {
        self.song.held.lock().given_up
    }

    pub fn arrived_whole_within(&self, within: Duration) -> bool {
        if self.song.in_part() {
            return false;
        }

        let deadline = Instant::now() + within;
        let mut held = self.song.held.lock();

        while !self.song.whole(&held) && !held.given_up {
            if self
                .song
                .arrived
                .wait_until(&mut held, deadline)
                .timed_out()
            {
                break;
            }
        }
        self.song.whole(&held)
    }

    pub fn reader(&self) -> StreamedReader {
        StreamedReader {
            song: Arc::clone(&self.song),
            streaming: Arc::clone(&self.streaming),
            at: 0,
        }
    }
}

pub struct StreamedReader {
    song: Arc<Song>,
    streaming: Arc<Streaming>,
    at: u64,
}

impl StreamedReader {
    pub fn size(&self) -> u64 {
        self.song.size
    }
}

impl Read for StreamedReader {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if self.at >= self.song.size || buf.is_empty() {
            return Ok(0);
        }

        let deadline = Instant::now() + A_READ_WAITS_AT_MOST;
        let mut held = self.song.held.lock();

        if self.song.moves_the_reader(&held, self.at) {
            held.cursor = self.at;
        }

        held.read_at = Some(Instant::now());

        let (block, within) = loop {
            if let Some(found) = Song::block_of(&held, self.at) {
                break found;
            }

            if held.given_up {
                held.waited = false;
                return Err(io::Error::from(io::ErrorKind::NotConnected));
            }

            held.waited = true;
            self.streaming.wake.notify_one();

            if self
                .song
                .arrived
                .wait_until(&mut held, deadline)
                .timed_out()
            {
                held.waited = false;
                return Err(io::Error::from(io::ErrorKind::TimedOut));
            }
        };

        held.waited = false;
        drop(held);

        let available = &block[within.min(block.len())..];
        let taken = available.len().min(buf.len());

        buf[..taken].copy_from_slice(&available[..taken]);
        self.at += u64::try_from(taken).unwrap_or(0);
        Ok(taken)
    }
}

impl Seek for StreamedReader {
    fn seek(&mut self, to: SeekFrom) -> io::Result<u64> {
        let landed = match to {
            SeekFrom::Start(at) => Some(at),
            SeekFrom::End(by) => self.song.size.checked_add_signed(by),
            SeekFrom::Current(by) => self.at.checked_add_signed(by),
        };

        self.at = landed.ok_or_else(|| io::Error::from(io::ErrorKind::InvalidInput))?;
        Ok(self.at)
    }
}

#[cfg(test)]
mod tests {
    use std::thread;

    use tokio::net::UdpSocket;

    use super::*;

    const SEED: [u8; 32] = [3; 32];
    const GUEST: DeviceId = DeviceId([5; 16]);
    const HOST: DeviceId = DeviceId([6; 16]);
    const OTHER_GUEST: DeviceId = DeviceId([7; 16]);
    const QUIC_LONG_HEADER: u8 = 0xC0;

    fn a_seat(hosting: bool) -> (Arc<Streaming>, tokio::sync::mpsc::UnboundedReceiver<Asked>) {
        let (asked, hearing) = unbounded_channel();
        let streaming = Arc::new(Streaming::new(asked, hosting));

        streaming.opened(&SEED).unwrap();
        (streaming, hearing)
    }

    fn port_of(streaming: &Streaming) -> u16 {
        streaming
            .peer()
            .unwrap()
            .endpoint
            .local_addr()
            .unwrap()
            .port()
    }

    #[tokio::test]
    async fn a_host_punched_by_a_guest_sends_toward_its_candidates_and_answers_it() {
        let (host, mut hearing) = a_seat(true);
        let guest = UdpSocket::bind("127.0.0.1:0").await.unwrap();
        let mut datagram = [0; 2048];

        host.punched_by_a_guest(GUEST, vec![guest.local_addr().unwrap()]);

        let (length, from) = timeout(Duration::from_secs(5), guest.recv_from(&mut datagram))
            .await
            .unwrap()
            .unwrap();
        let answered = timeout(Duration::from_secs(5), hearing.recv())
            .await
            .unwrap();

        assert!(length >= 1200);
        assert_eq!(datagram[0] & QUIC_LONG_HEADER, QUIC_LONG_HEADER);
        assert_eq!(from.port(), port_of(&host));
        assert!(matches!(
            answered,
            Some(Asked::Punch {
                to: GUEST,
                public: None
            })
        ));
    }

    #[tokio::test]
    async fn a_guest_dials_where_the_hosts_answer_names_and_waits_no_longer_without_one() {
        let (host, _host_hearing) = a_seat(true);
        let (guest, _guest_hearing) = a_seat(false);
        let peer = guest.peer().unwrap();
        let host_at = SocketAddr::from(([127, 0, 0, 1], port_of(&host)));
        let punching = |sent: bool| tokio::spawn(async move { sent });

        let (heard, answers) = unbounded_channel();

        heard.send(vec![host_at]).unwrap();

        let answered = dialled_as_punched(
            &peer.endpoint,
            &peer.dialling,
            Punching {
                toward: HOST,
                first: Vec::new(),
                punching: punching(true),
                answers,
            },
        )
        .await;

        let (_unanswering, answers) = unbounded_channel();
        let began = Instant::now();
        let unanswered = dialled_as_punched(
            &peer.endpoint,
            &peer.dialling,
            Punching {
                toward: HOST,
                first: Vec::new(),
                punching: punching(true),
                answers,
            },
        )
        .await;
        let waited = began.elapsed();

        let (_unpunched, answers) = unbounded_channel();
        let began = Instant::now();
        let unpunched = dialled_as_punched(
            &peer.endpoint,
            &peer.dialling,
            Punching {
                toward: HOST,
                first: Vec::new(),
                punching: punching(false),
                answers,
            },
        )
        .await;

        assert!(answered.is_ok());
        assert!(matches!(unanswered, Err(Error::Unreachable(HOST))));
        assert!(waited >= DIRECT_DIAL_WITHIN);
        assert!(waited < DIRECT_DIAL_WITHIN + Duration::from_secs(1));
        assert!(matches!(unpunched, Err(Error::Unreachable(HOST))));
        assert!(began.elapsed() < Duration::from_secs(1));
    }

    struct Held(Vec<u8>);

    impl PartyServed for Held {
        fn size(&self) -> io::Result<u64> {
            Ok(u64::try_from(self.0.len()).unwrap())
        }

        fn extension(&self) -> Option<String> {
            Some("flac".to_owned())
        }

        fn read_at(&self, offset: u64, into: &mut [u8]) -> io::Result<usize> {
            let from = usize::try_from(offset).unwrap().min(self.0.len());
            let taken = into.len().min(self.0.len() - from);

            into[..taken].copy_from_slice(&self.0[from..from + taken]);
            Ok(taken)
        }
    }

    fn served_by_a_guest(serving: &Streaming, ticket: &Token) -> Learnt {
        Learnt {
            member: OTHER_GUEST,
            serving: PartyServing {
                ticket: ticket.clone(),
                candidates: vec![SocketAddr::from(([127, 0, 0, 1], port_of(serving)))],
                relayed: false,
            },
            a_guest: true,
        }
    }

    async fn refusal(asking: &Arc<Streaming>, learnt: &Learnt, row: u64) -> Option<PartyRefusal> {
        match asking.ranged(learnt, row, 0, 16).await.unwrap() {
            (RangeAnswer::Refused(refusal), _) => Some(refusal),
            (RangeAnswer::Sending { .. }, _) => None,
        }
    }

    #[tokio::test]
    async fn a_guest_serves_only_a_member_the_host_vouched_for_and_only_the_rows_of_the_partys_window()
     {
        let (serving, _serving_hears) = a_seat(false);
        let (asking, _asking_hears) = a_seat(false);
        let (stranger, _stranger_hears) = a_seat(false);
        let ticket = Token([8; 32]);

        let vouched = served_by_a_guest(&serving, &ticket);
        let unvouched = served_by_a_guest(&serving, &Token([9; 32]));
        let song: Arc<dyn PartyServed> = Arc::new(Held((0..64).collect()));

        serving.serve(vec![(1, song)], Vec::new());

        let before_vouching = stranger.ranged(&vouched, 1, 0, 16).await;

        serving.vouch(GUEST, ticket);

        let (answer, bytes) = asking.ranged(&vouched, 1, 0, 16).await.unwrap();
        let outside_the_window = refusal(&asking, &vouched, 2).await;
        let another_ticket = refusal(&asking, &unvouched, 1).await;

        serving.forget_member(GUEST);

        let after_leaving = refusal(&asking, &vouched, 1).await;
        let dialled_after = stranger.ranged(&vouched, 1, 0, 16).await;

        assert!(
            before_vouching.is_err(),
            "a guest serving nobody was reached"
        );
        assert!(matches!(answer, RangeAnswer::Sending { size: 64, .. }));
        assert_eq!(bytes, (0..16).collect::<Vec<u8>>());
        assert_eq!(outside_the_window, Some(PartyRefusal::NotQueued));
        assert_eq!(another_ticket, Some(PartyRefusal::NotInTheRoom));
        assert_eq!(after_leaving, Some(PartyRefusal::NotInTheRoom));
        assert!(dialled_after.is_err(), "a guest serving nobody was reached");
    }

    fn a_song(size: u64) -> Song {
        Song::arriving(size, Some("flac".to_owned()), None).for_row(1, None)
    }

    fn a_cut() -> PartyCut {
        PartyCut {
            file: 9,
            span: FrameSpan::between(Frames(44_100), Frames(88_200)),
        }
    }

    #[test]
    fn what_is_asked_and_answered_between_seats_reads_back_as_it_was_said() {
        let asked = RangeAsked {
            ticket: Token([3; 32]),
            row: u64::MAX,
            offset: 1 << 40,
            length: LARGEST_RANGE_SERVED,
        };
        let answers = [
            RangeAnswer::Sending {
                size: 40_000_000,
                extension: Some("flac".to_owned()),
                offset: 1 << 20,
                length: 7,
                cut: None,
            },
            RangeAnswer::Sending {
                size: 0,
                extension: None,
                offset: 0,
                length: 0,
                cut: None,
            },
            RangeAnswer::Sending {
                size: 300_000_000,
                extension: Some("flac".to_owned()),
                offset: 0,
                length: 0,
                cut: Some(a_cut()),
            },
            RangeAnswer::Sending {
                size: 1,
                extension: None,
                offset: 0,
                length: 1,
                cut: Some(PartyCut {
                    file: u64::MAX,
                    span: FrameSpan::starting(Frames(7)),
                }),
            },
            RangeAnswer::Refused(PartyRefusal::NotQueued),
            RangeAnswer::Refused(PartyRefusal::NotInTheRoom),
            RangeAnswer::Refused(PartyRefusal::Busy),
            RangeAnswer::Refused(PartyRefusal::Unreadable),
            RangeAnswer::Refused(PartyRefusal::Arriving),
            RangeAnswer::Refused(PartyRefusal::ServiceRefused),
            RangeAnswer::Refused(PartyRefusal::BrokenOff),
            RangeAnswer::Refused(PartyRefusal::TooLarge),
        ];

        assert_eq!(RangeAsked::decoded(&asked.encoded()).unwrap(), asked);

        for answer in answers {
            assert_eq!(RangeAnswer::decoded(&answer.encoded()).unwrap(), answer);
        }

        assert_eq!(
            RangeAnswer::decoded(&[ANSWER_REFUSED, 77]).unwrap(),
            RangeAnswer::Refused(PartyRefusal::Unknown)
        );
        assert!(RangeAsked::decoded(&[9]).is_err());
    }

    #[test]
    fn the_bytes_asked_for_begin_where_the_reader_stands_and_come_round_to_the_start() {
        let song = a_song(BLOCK_BYTES * 10 + 5);

        assert_eq!(
            song.wanted(&song.held.lock()),
            Some((
                0,
                u32::try_from(BLOCK_BYTES * BLOCKS_ASKED_AT_ONCE).unwrap()
            ))
        );

        song.held.lock().cursor = BLOCK_BYTES * 9 + 1;

        assert_eq!(
            song.wanted(&song.held.lock()),
            Some((BLOCK_BYTES * 9, u32::try_from(BLOCK_BYTES + 5).unwrap()))
        );

        song.hold(
            BLOCK_BYTES * 9,
            &vec![1; usize::try_from(BLOCK_BYTES + 5).unwrap()],
        );

        assert_eq!(
            song.wanted(&song.held.lock()),
            Some((
                0,
                u32::try_from(BLOCK_BYTES * BLOCKS_ASKED_AT_ONCE).unwrap()
            ))
        );

        song.hold(0, &vec![2; usize::try_from(BLOCK_BYTES * 9).unwrap()]);

        assert!(song.whole(&song.held.lock()));
        assert_eq!(song.wanted(&song.held.lock()), None);
    }

    #[test]
    fn a_song_held_whole_reads_back_at_once_and_a_song_let_go_waits_no_longer() {
        let bytes: Vec<u8> = (0..600_000_u32).map(|at| (at % 251) as u8).collect();
        let held = PartyStreamed::held_whole(4, Some("flac".to_owned()), &bytes);
        let mut read = Vec::new();

        held.reader().read_to_end(&mut read).unwrap();

        assert!(held.whole());
        assert!(held.arrived_whole_within(Duration::ZERO));
        assert_eq!(read, bytes);

        let arriving = Arc::new(a_song(BLOCK_BYTES * 3));
        let streamed = PartyStreamed {
            song: Arc::clone(&arriving),
            row: 1,
            span: None,
            streaming: Arc::clone(&held.streaming),
        };
        let started = Instant::now();
        let letting_go = thread::spawn(move || {
            thread::sleep(Duration::from_millis(100));
            arriving.give_up();
        });

        assert!(!streamed.arrived_whole_within(Duration::from_secs(10)));
        assert!(streamed.let_go());
        assert!(started.elapsed() < Duration::from_secs(5));

        letting_go.join().unwrap();
    }

    fn a_file_held_in_part(blocks: u64, held_at_most: u64) -> Song {
        Song {
            held_at_most,
            ..Song::arriving(BLOCK_BYTES * blocks, Some("flac".to_owned()), Some(9))
        }
        .for_row(1, None)
    }

    fn blocks(from: u64, until: u64) -> Vec<u8> {
        vec![5; usize::try_from(BLOCK_BYTES * (until - from)).unwrap()]
    }

    fn held_blocks(song: &Song) -> Vec<u64> {
        song.held.lock().blocks.keys().copied().collect()
    }

    #[test]
    fn a_file_past_the_largest_is_held_in_part_ahead_of_the_reader_and_at_either_end() {
        let song = a_file_held_in_part(100, 32);
        let ahead = song.read_ahead();

        assert!(song.in_part());
        assert!(!a_song(BLOCK_BYTES * BLOCKS_HELD_AT_MOST).in_part());
        assert_eq!(ahead, 8);

        song.hold(0, &blocks(0, 4));
        song.hold(BLOCK_BYTES * 96, &blocks(96, 100));

        for from in [40, 50, 60] {
            song.held.lock().cursor = BLOCK_BYTES * from;
            loop {
                let wanted = song.wanted(&song.held.lock());
                let Some((offset, length)) = wanted else {
                    break;
                };

                song.hold(offset, &vec![5; usize::try_from(length).unwrap()]);
            }
        }

        assert_eq!(held_blocks(&song).len(), 32);

        song.held.lock().cursor = BLOCK_BYTES * 70;

        assert_eq!(
            song.wanted(&song.held.lock()),
            Some((
                BLOCK_BYTES * 70,
                u32::try_from(BLOCK_BYTES * BLOCKS_ASKED_AT_ONCE).unwrap()
            ))
        );

        song.hold(BLOCK_BYTES * 70, &blocks(70, 74));

        let held = held_blocks(&song);

        assert_eq!(held.len(), 32);
        assert!(!held.contains(&40) && !held.contains(&43));
        assert!(held.contains(&44) && held.contains(&73));
        assert!([0, 3, 96, 99].iter().all(|end| held.contains(end)));
        assert_eq!(
            song.wanted(&song.held.lock()).map(|(offset, _)| offset),
            Some(BLOCK_BYTES * 74)
        );
        assert!(!song.whole(&song.held.lock()));
    }

    #[test]
    fn a_reader_at_either_end_of_a_file_held_in_part_leaves_the_fetching_where_it_was() {
        let song = Arc::new(a_file_held_in_part(100, 32));
        let (asked, _hearing) = unbounded_channel();

        let streamed = PartyStreamed {
            song: Arc::clone(&song),
            row: 1,
            span: None,
            streaming: Arc::new(Streaming::new(asked, false)),
        };
        let mut head = [0; 16];

        song.hold(0, &blocks(0, 4));
        song.held.lock().cursor = BLOCK_BYTES * 50;
        streamed.reader().read_exact(&mut head).unwrap();

        assert_eq!(song.held.lock().cursor, BLOCK_BYTES * 50);
        assert!(streamed.held_in_part());
        assert!(!streamed.arrived_whole_within(Duration::from_secs(10)));
    }

    #[test]
    fn a_part_short_of_its_block_is_not_taken_for_the_block() {
        let song = a_song(BLOCK_BYTES * 2);

        song.hold(0, &[1; 10]);

        assert!(song.held.lock().blocks.is_empty());
    }

    #[test]
    fn a_host_serves_no_more_than_a_range_and_never_past_the_end() {
        struct Bytes(Vec<u8>);

        impl PartyServed for Bytes {
            fn size(&self) -> io::Result<u64> {
                Ok(u64::try_from(self.0.len()).unwrap())
            }

            fn extension(&self) -> Option<String> {
                None
            }

            fn read_at(&self, offset: u64, into: &mut [u8]) -> io::Result<usize> {
                let from = usize::try_from(offset).unwrap().min(self.0.len());
                let taken = into.len().min(self.0.len() - from).min(1000);

                into[..taken].copy_from_slice(&self.0[from..from + taken]);
                Ok(taken)
            }
        }

        let song = Bytes((0..3_000_000_u32).map(|at| at as u8).collect());

        let first = read_range(&song, 0, u32::MAX).unwrap();
        let tail = read_range(&song, 2_999_990, 100).unwrap();
        let past = read_range(&song, 4_000_000, 100).unwrap();

        assert_eq!(
            first.bytes.len(),
            usize::try_from(LARGEST_RANGE_SERVED).unwrap()
        );
        assert_eq!(first.bytes[..], song.0[..first.bytes.len()]);
        assert_eq!(tail.bytes, song.0[2_999_990..]);
        assert!(past.bytes.is_empty());
        assert_eq!(past.offset, 3_000_000);
    }

    #[test]
    fn a_whole_song_is_answered_in_the_bytes_older_builds_read_and_a_cut_under_a_tag_of_its_own() {
        let whole = RangeAnswer::Sending {
            size: 300,
            extension: Some("flac".to_owned()),
            offset: 0,
            length: 0,
            cut: None,
        };
        let cut = RangeAnswer::Sending {
            size: 300,
            extension: Some("flac".to_owned()),
            offset: 0,
            length: 0,
            cut: Some(a_cut()),
        };

        let cut = cut.encoded();

        assert_eq!(
            whole.encoded(),
            [ANSWER_SENDING, 0xAC, 0x02, 4, b'f', b'l', b'a', b'c', 0, 0]
        );
        assert_eq!(cut[0], ANSWER_SENDING_A_CUT);
        assert_eq!(cut[1..10], whole.encoded()[1..]);
        assert_eq!(
            [
                PartyRefusal::NotInTheRoom,
                PartyRefusal::NotQueued,
                PartyRefusal::Unreadable,
                PartyRefusal::Busy
            ]
            .map(PartyRefusal::tag),
            [0, 1, 2, 3]
        );
        assert_eq!(
            [
                PartyRefusal::Arriving,
                PartyRefusal::ServiceRefused,
                PartyRefusal::BrokenOff,
                PartyRefusal::TooLarge
            ]
            .map(PartyRefusal::tag),
            [4, 5, 6, 7]
        );
    }

    #[test]
    fn a_cut_whose_span_would_run_past_the_last_frame_is_refused() {
        let mut answer = vec![ANSWER_SENDING_A_CUT, 1, 0, 0, 0, 9];
        let mut writer = Writer::new();

        writer.number(u64::MAX);
        writer.flag(true);
        writer.number(2);
        answer.extend(writer.finish());

        assert!(matches!(
            RangeAnswer::decoded(&answer),
            Err(Error::Malformed(Malformed::Number))
        ));
    }

    #[test]
    fn a_refusal_carried_by_a_read_is_answered_as_itself_and_any_other_failure_as_unreadable() {
        assert_eq!(
            PartyRefusal::of(&PartyRefusal::BrokenOff.said()),
            PartyRefusal::BrokenOff
        );
        assert_eq!(
            PartyRefusal::of(&io::Error::from(io::ErrorKind::WouldBlock)),
            PartyRefusal::Busy
        );
        assert_eq!(
            PartyRefusal::of(&io::Error::from(io::ErrorKind::NotFound)),
            PartyRefusal::Unreadable
        );
    }

    #[test]
    fn an_ask_waiting_on_the_host_lets_go_as_the_party_ends_or_is_left_and_none_waits_after() {
        let endings: [fn(&Streaming); 2] = [Streaming::end, Streaming::stop];

        for ending in endings {
            let (asked, mut hearing) = unbounded_channel();
            let streaming = Arc::new(Streaming::new(asked, false));
            let asking = Arc::clone(&streaming);
            let started = Instant::now();
            let waiting = thread::spawn(move || asking.streamed(1).is_none());
            let first_ask = hearing.blocking_recv();

            ending(&streaming);

            let let_go = waiting.join().unwrap();
            let after = streaming.streamed(2);

            assert!(matches!(first_ask, Some(Asked::WouldStream)));
            assert!(let_go);
            assert!(after.is_none());
            assert!(started.elapsed() < SERVING_LEARNT_WITHIN);
            assert!(hearing.try_recv().is_err());
        }
    }

    #[test]
    fn a_party_over_still_hands_back_a_song_it_already_holds() {
        let (asked, _hearing) = unbounded_channel();
        let streaming = Arc::new(Streaming::new(asked, false));
        let header = Header {
            size: BLOCK_BYTES * 2,
            extension: Some("flac".to_owned()),
            cut: None,
        };

        streaming.held_for(3, header, HOST, None).unwrap();
        streaming.end();

        assert!(streaming.streamed(3).is_some());
        assert!(streaming.streamed(4).is_none());
    }

    #[test]
    fn every_host_a_song_still_arrives_from_is_kept_across_handings_until_its_song_is_whole() {
        const SECOND_HOST: DeviceId = DeviceId([8; 16]);
        const THIRD_HOST: DeviceId = DeviceId([9; 16]);

        let (streaming, _hearing) = {
            let (asked, hearing) = unbounded_channel();
            (Arc::new(Streaming::new(asked, false)), hearing)
        };
        let header = || Header {
            size: BLOCK_BYTES * 2,
            extension: Some("flac".to_owned()),
            cut: None,
        };
        let serving = || PartyServing {
            ticket: Token([3; 32]),
            candidates: Vec::new(),
            relayed: false,
        };
        let handed_from = || -> Vec<DeviceId> {
            streaming
                .handed_from
                .lock()
                .iter()
                .map(|host| host.member)
                .collect()
        };

        streaming.learn(HOST, serving());

        let first = streaming.held_for(1, header(), HOST, None).unwrap();

        streaming.hosted_by_another();
        streaming.learn(SECOND_HOST, serving());

        let second = streaming.held_for(2, header(), SECOND_HOST, None).unwrap();

        streaming.hosted_by_another();

        assert_eq!(handed_from(), vec![HOST, SECOND_HOST]);
        assert!(!first.held.lock().given_up);
        assert!(!second.held.lock().given_up);

        first.hold(0, &vec![0; usize::try_from(BLOCK_BYTES * 2).unwrap()]);
        streaming.let_go_of_a_host_handed_from_once_nothing_arrives(&first);

        assert_eq!(handed_from(), vec![SECOND_HOST]);
        assert!(streaming.holds(1));

        streaming.learn(THIRD_HOST, serving());
        streaming.host_now();

        assert_eq!(handed_from(), vec![SECOND_HOST, THIRD_HOST]);
    }

    #[test]
    fn the_rows_of_one_file_share_its_bytes_and_it_is_let_go_once_none_is_kept() {
        let (streaming, _hearing) = {
            let (asked, hearing) = unbounded_channel();
            (Arc::new(Streaming::new(asked, false)), hearing)
        };
        let header = |cut: PartyCut| Header {
            size: BLOCK_BYTES * 2,
            extension: Some("flac".to_owned()),
            cut: Some(cut),
        };
        let second = PartyCut {
            file: 9,
            span: FrameSpan::starting(Frames(88_200)),
        };
        let elsewhere = PartyCut { file: 10, ..second };

        let first = streaming.held_for(11, header(a_cut()), HOST, None).unwrap();
        let shared = streaming.held_for(12, header(second), HOST, None).unwrap();
        let apart = streaming
            .held_for(13, header(elsewhere), HOST, None)
            .unwrap();

        assert!(Arc::ptr_eq(&first, &shared));
        assert!(!Arc::ptr_eq(&first, &apart));
        assert_eq!(streaming.songs.lock().len(), 2);
        assert_eq!(
            streaming.song(12).map(|(_, span)| span),
            Some(Some(second.span))
        );
        assert_eq!(first.asked_by(), Some(12));

        streaming.keep_only(&[12, 13]);

        assert!(!first.held.lock().given_up);
        assert!(!streaming.holds(11));
        assert_eq!(first.asked_by(), Some(12));

        streaming.keep_only(&[13]);

        assert!(first.held.lock().given_up);
        assert_eq!(streaming.songs.lock().len(), 1);
    }

    #[test]
    fn a_range_stops_where_the_hosts_copy_has_not_yet_arrived() {
        struct Arriving {
            song: Song,
        }

        impl PartyServed for Arriving {
            fn size(&self) -> io::Result<u64> {
                Ok(self.song.size)
            }

            fn extension(&self) -> Option<String> {
                None
            }

            fn read_at(&self, offset: u64, into: &mut [u8]) -> io::Result<usize> {
                let (block, within) = Song::block_of(&self.song.held.lock(), offset)
                    .ok_or_else(|| io::Error::from(io::ErrorKind::WouldBlock))?;

                let taken = into.len().min(block.len() - within);

                into[..taken].copy_from_slice(&block[within..within + taken]);
                Ok(taken)
            }

            fn held_at(&self, offset: u64) -> bool {
                Song::block_of(&self.song.held.lock(), offset).is_some()
            }
        }

        let song = Arriving {
            song: Song::arriving(BLOCK_BYTES * 4, None, None),
        };

        song.song
            .hold(0, &vec![1; usize::try_from(BLOCK_BYTES).unwrap()]);

        let read = read_range(&song, 0, LARGEST_RANGE_SERVED).unwrap();
        let unarrived =
            read_range(&song, BLOCK_BYTES, LARGEST_RANGE_SERVED).map(|read| read.bytes.len());

        assert_eq!(read.bytes.len(), usize::try_from(BLOCK_BYTES).unwrap());
        assert_eq!(
            unarrived.map_err(|error| PartyRefusal::of(&error)),
            Err(PartyRefusal::Busy)
        );
    }
}
