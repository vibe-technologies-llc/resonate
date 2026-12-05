use std::{
    collections::BTreeMap,
    io::{self, Read, Seek, SeekFrom},
    net::SocketAddr,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc as handed,
    },
    time::{Duration, Instant},
};

use parking_lot::{Condvar, Mutex, RwLock};
use quinn::{
    AsyncUdpSocket, ClientConfig, Connection, Endpoint, EndpointConfig, RecvStream, Runtime,
    SendStream, TokioRuntime,
};
use tokio::{
    runtime::Handle,
    sync::{
        Mutex as Dialling, Mutex as Learning, Notify, OwnedSemaphorePermit, Semaphore,
        mpsc::{UnboundedReceiver, UnboundedSender, unbounded_channel},
    },
    task::{JoinHandle, JoinSet},
    time::{sleep_until, timeout},
};

use crate::{
    DeviceId, Error, Result, StreamOp, Token,
    error::Malformed,
    key::random_bytes,
    nearby::{addresses_here, global_addresses_here},
    party::{
        ahead::SONGS_FOUND_AHEAD,
        said::{CANDIDATES_TOLD_AT_MOST, PartyServing},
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

const BLOCK_BYTES: u64 = 256 * 1024;

const BLOCKS_ASKED_AT_ONCE: u64 = 4;

const _: () = assert!(BLOCK_BYTES * BLOCKS_ASKED_AT_ONCE <= LARGEST_RANGE_SERVED as u64);

const SERVING_LEARNT_WITHIN: Duration = Duration::from_secs(5);

const HEADER_ANSWERED_WITHIN: Duration = Duration::from_secs(20);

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

pub trait PartyServed: Send + Sync {
    fn size(&self) -> io::Result<u64>;

    fn extension(&self) -> Option<String>;

    fn read_at(&self, offset: u64, into: &mut [u8]) -> io::Result<usize>;
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PartyRefusal {
    NotInTheRoom,
    NotQueued,
    Unreadable,
    Busy,
    Unknown,
}

impl PartyRefusal {
    const fn tag(self) -> u8 {
        match self {
            Self::NotInTheRoom => 0,
            Self::NotQueued => 1,
            Self::Unreadable => 2,
            Self::Busy => 3,
            Self::Unknown => 255,
        }
    }

    const fn from_tag(tag: u8) -> Self {
        match tag {
            0 => Self::NotInTheRoom,
            1 => Self::NotQueued,
            2 => Self::Unreadable,
            3 => Self::Busy,
            _ => Self::Unknown,
        }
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
    },
    Refused(PartyRefusal),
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
            } => {
                writer.byte(ANSWER_SENDING);
                writer.number(*size);
                writer.text(extension.as_deref().unwrap_or_default());
                writer.number(*offset);
                writer.number(u64::from(*length));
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
            ANSWER_SENDING => {
                let size = reader.number()?;
                let extension = reader.text()?;

                Self::Sending {
                    size,
                    extension: (!extension.is_empty()).then_some(extension),
                    offset: reader.number()?,
                    length: reader.small()?,
                }
            }
            ANSWER_REFUSED => Self::Refused(PartyRefusal::from_tag(reader.byte()?)),
            tag => return Err(Error::Malformed(Malformed::Tag { tag })),
        };

        reader.done()?;
        Ok(answer)
    }
}

struct Ticketed {
    member: DeviceId,
    ticket: Token,
    digest: [u8; 32],
    at_once: Arc<Semaphore>,
}

#[derive(Default)]
struct Served {
    rows: RwLock<Vec<(u64, Arc<dyn PartyServed>)>>,
    tickets: Mutex<Vec<Ticketed>>,
}

impl Served {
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
        let permit = at_once
            .try_acquire_owned()
            .map_err(|_| PartyRefusal::Busy)?;

        Ok(Ready {
            song,
            _permit: permit,
        })
    }
}

struct Ready {
    song: Arc<dyn PartyServed>,
    _permit: OwnedSemaphorePermit,
}

struct RangeRead {
    size: u64,
    extension: Option<String>,
    offset: u64,
    bytes: Vec<u8>,
}

fn read_range(song: &dyn PartyServed, offset: u64, asked: u32) -> io::Result<RangeRead> {
    let size = song.size()?;
    let offset = offset.min(size);

    let length = u64::from(asked.min(LARGEST_RANGE_SERVED)).min(size - offset);
    let mut bytes = vec![0; usize::try_from(length).unwrap_or(0)];
    let mut filled = 0;

    while filled < bytes.len() {
        let at = offset + u64::try_from(filled).unwrap_or(u64::MAX);
        let read = song.read_at(at, &mut bytes[filled..])?;

        if read == 0 {
            return Err(io::Error::from(io::ErrorKind::UnexpectedEof));
        }
        filled += read;
    }

    Ok(RangeRead {
        size,
        extension: song.extension(),
        offset,
        bytes,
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
    let read =
        tokio::task::spawn_blocking(move || read_range(song.as_ref(), asked.offset, asked.length))
            .await
            .map_err(|_| Error::StreamClosed)?;

    let read = match read {
        Ok(read) => read,
        Err(error) => {
            tracing::debug!(%error, "a party's song could not be read to serve it");
            answered(&mut send, &RangeAnswer::Refused(PartyRefusal::Unreadable)).await?;

            let _ = send.finish();

            return Ok(());
        }
    };

    let answer = RangeAnswer::Sending {
        size: read.size,
        extension: read.extension,
        offset: read.offset,
        length: u32::try_from(read.bytes.len()).unwrap_or(0),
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
    host: DeviceId,
    serving: PartyServing,
}

struct Held {
    blocks: BTreeMap<u64, Arc<[u8]>>,
    cursor: u64,
    waited: bool,
    read_at: Option<Instant>,
    given_up: bool,
}

struct Song {
    row: u64,
    size: u64,
    extension: Option<String>,
    held: Mutex<Held>,
    arrived: Condvar,
}

const fn blocks_in(size: u64) -> u64 {
    size.div_ceil(BLOCK_BYTES)
}

impl Song {
    fn arriving(row: u64, size: u64, extension: Option<String>) -> Self {
        Self {
            row,
            size,
            extension,
            held: Mutex::new(Held {
                blocks: BTreeMap::new(),
                cursor: 0,
                waited: false,
                read_at: None,
                given_up: false,
            }),
            arrived: Condvar::new(),
        }
    }

    fn whole(&self, held: &Held) -> bool {
        u64::try_from(held.blocks.len()).unwrap_or(u64::MAX) >= blocks_in(self.size)
    }

    fn wanted(&self, held: &Held) -> Option<(u64, u32)> {
        let count = blocks_in(self.size);
        let from = (held.cursor / BLOCK_BYTES).min(count);

        let first = (from..count)
            .chain(0..from)
            .find(|index| !held.blocks.contains_key(index))?;
        let run = (first..count)
            .take_while(|index| !held.blocks.contains_key(index))
            .take(usize::try_from(BLOCKS_ASKED_AT_ONCE).unwrap_or(1))
            .count();
        let offset = first * BLOCK_BYTES;

        let length = (u64::try_from(run).unwrap_or(1) * BLOCK_BYTES).min(self.size - offset);

        Some((
            offset,
            u32::try_from(length).unwrap_or(LARGEST_RANGE_SERVED),
        ))
    }

    fn hold(&self, offset: u64, bytes: &[u8]) {
        let mut held = self.held.lock();

        for (at, block) in bytes
            .chunks(usize::try_from(BLOCK_BYTES).unwrap_or(usize::MAX))
            .enumerate()
        {
            let index = offset / BLOCK_BYTES + u64::try_from(at).unwrap_or(0);
            let whole_block =
                (index * BLOCK_BYTES + BLOCK_BYTES).min(self.size) - index * BLOCK_BYTES;

            if u64::try_from(block.len()).unwrap_or(0) == whole_block {
                held.blocks.insert(index, Arc::from(block));
            }
        }
        drop(held);
        self.arrived.notify_all();
    }

    fn give_up(&self) {
        self.held.lock().given_up = true;
        self.arrived.notify_all();
    }
}

pub(crate) struct Streaming {
    served: Arc<Served>,
    hosting: AtomicBool,
    relay_only: AtomicBool,
    wanted: AtomicBool,
    waited_in_vain: AtomicBool,
    relayed_here: AtomicBool,
    peer: Mutex<Option<Arc<Peer>>>,
    runtime: Mutex<Option<Handle>>,
    asked: UnboundedSender<Asked>,
    learnt: Mutex<Option<Learnt>>,
    learning: Condvar,
    songs: Mutex<Vec<Arc<Song>>>,
    wake: Notify,
    fetching: AtomicBool,
    connection: Dialling<Option<Connection>>,
    stun: Mutex<Option<Arc<str>>>,
    resolver: Resolver,
    resolving: Arc<AtomicBool>,
    public: Learning<Option<(Instant, Option<SocketAddr>)>>,
    public_alone: AtomicBool,
    punched: Mutex<Option<(DeviceId, UnboundedSender<Vec<SocketAddr>>)>>,
}

impl Streaming {
    pub(crate) fn new(asked: UnboundedSender<Asked>, hosting: bool) -> Self {
        Self {
            served: Arc::new(Served::default()),
            hosting: AtomicBool::new(hosting),
            relay_only: AtomicBool::new(false),
            wanted: AtomicBool::new(false),
            waited_in_vain: AtomicBool::new(false),
            relayed_here: AtomicBool::new(false),
            peer: Mutex::new(None),
            runtime: Mutex::new(None),
            asked,
            learnt: Mutex::new(None),
            learning: Condvar::new(),
            songs: Mutex::new(Vec::new()),
            wake: Notify::new(),
            fetching: AtomicBool::new(false),
            connection: Dialling::new(None),
            stun: Mutex::new(None),
            resolver: resolved_by_the_system(),
            resolving: Arc::new(AtomicBool::new(false)),
            public: Learning::new(None),
            public_alone: AtomicBool::new(false),
            punched: Mutex::new(None),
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
                if !streaming.hosting.load(Ordering::Acquire) {
                    incoming.refuse();
                    continue;
                }

                let served = Arc::clone(&streaming.served);

                tokio::spawn(async move {
                    match incoming.await {
                        Ok(connection) => serve_a_guest(served, connection).await,
                        Err(error) => tracing::debug!(%error, "a guest did not reach this host"),
                    }
                });
            }
        });

        Ok(())
    }

    fn peer(&self) -> Option<Arc<Peer>> {
        self.peer.lock().clone()
    }

    pub(crate) fn through_the_relay_alone(&self) {
        self.relay_only.store(true, Ordering::Release);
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

    async fn punch_the_host(&self, host: DeviceId) -> bool {
        let Some(public) = self.public_here().await else {
            return false;
        };
        let dialling = self
            .punched
            .lock()
            .as_ref()
            .is_some_and(|(toward, _)| *toward == host);

        dialling
            && self
                .asked
                .send(Asked::Punch {
                    to: host,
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

    pub(crate) fn punched_by_the_host(&self, host: DeviceId, addresses: Vec<SocketAddr>) {
        if let Some((toward, heard)) = self.punched.lock().as_ref()
            && *toward == host
        {
            let _ = heard.send(addresses);
        }
    }

    pub(crate) fn host_now(&self) {
        self.hosting.store(true, Ordering::Release);
        *self.learnt.lock() = None;
        self.learning.notify_all();
    }

    pub(crate) fn admit(&self, members: impl IntoIterator<Item = DeviceId>) {
        if let Some(peer) = self.peer() {
            peer.reflector.relay().admit(members);
        }
    }

    pub(crate) fn relay_attached(&self, out: tokio::sync::mpsc::Sender<Vec<u8>>) {
        if let Some(peer) = self.peer() {
            peer.reflector.relay().attach(out);
            self.relayed_here.store(true, Ordering::Release);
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

    pub(crate) fn serve(&self, rows: Vec<(u64, Arc<dyn PartyServed>)>) {
        *self.served.rows.write() = rows;
    }

    pub(crate) fn ticket_for(&self, member: DeviceId) -> Result<Token> {
        self.served.ticket_for(member)
    }

    pub(crate) fn forget_member(&self, member: DeviceId) {
        self.served.forget(member);
    }

    pub(crate) fn keep_members(&self, members: &[DeviceId]) {
        self.served.keep_only(members);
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
        *self.learnt.lock() = Some(Learnt { host, serving });
        self.waited_in_vain.store(false, Ordering::Release);
        self.learning.notify_all();
        self.wake.notify_one();
    }

    pub(crate) fn forget_the_serving(&self) {
        *self.learnt.lock() = None;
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

    fn song(&self, row: u64) -> Option<Arc<Song>> {
        self.songs
            .lock()
            .iter()
            .find(|song| song.row == row)
            .map(Arc::clone)
    }

    fn handed(self: &Arc<Self>, song: Arc<Song>) -> PartyStreamed {
        PartyStreamed {
            song,
            streaming: Arc::clone(self),
        }
    }

    fn streamed(self: &Arc<Self>, row: u64) -> Option<PartyStreamed> {
        if self.hosting.load(Ordering::Acquire) {
            return None;
        }
        if let Some(song) = self.song(row) {
            return Some(self.handed(song));
        }

        self.want();

        let learnt = {
            let mut learnt = self.learnt.lock();
            let deadline = Instant::now() + SERVING_LEARNT_WITHIN;

            while learnt.is_none() && !self.waited_in_vain.load(Ordering::Acquire) {
                if self.learning.wait_until(&mut learnt, deadline).timed_out() {
                    self.waited_in_vain.store(true, Ordering::Release);
                    break;
                }
            }
            learnt.clone()
        }?;
        let runtime = self.runtime.lock().clone()?;
        let (answer, answered) = handed::channel();
        let streaming = Arc::clone(self);

        runtime.spawn(async move {
            let header = streaming.header_of(&learnt, row).await;
            let _ = answer.send(header);
        });

        let (size, extension) = match answered.recv_timeout(HEADER_ANSWERED_WITHIN) {
            Ok(Ok(header)) => header,
            Ok(Err(error)) => {
                tracing::debug!(%error, row, "the party's host did not stream a song");
                return None;
            }
            Err(_) => return None,
        };

        if size > LARGEST_SONG_STREAMED {
            tracing::debug!(size, row, "a party's song is past the largest one streamed");
            return None;
        }

        let song = {
            let mut songs = self.songs.lock();

            if let Some(song) = songs.iter().find(|song| song.row == row) {
                Arc::clone(song)
            } else {
                if songs.len() >= SONGS_STREAMED_AT_MOST {
                    return None;
                }

                let song = Arc::new(Song::arriving(row, size, extension));

                songs.push(Arc::clone(&song));
                song
            }
        };

        self.fetch_on(&runtime);
        self.wake.notify_one();

        Some(self.handed(song))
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

    pub(crate) fn keep_only(&self, rows: &[u64]) {
        let mut songs = self.songs.lock();

        songs.retain(|song| {
            let kept = rows.contains(&song.row);

            if !kept {
                song.give_up();
            }
            kept
        });
        songs.sort_by_key(|song| rows.iter().position(|row| *row == song.row));
    }

    pub(crate) fn stop(&self) {
        for song in self.songs.lock().drain(..) {
            song.give_up();
        }
        self.learning.notify_all();
    }

    async fn connected(self: &Arc<Self>, learnt: &Learnt) -> Result<Connection> {
        let mut held = self.connection.lock().await;

        if let Some(connection) = held.as_ref()
            && connection.close_reason().is_none()
        {
            return Ok(connection.clone());
        }

        let peer = self.peer().ok_or(Error::Stopped)?;
        let direct = !self.relay_only.load(Ordering::Acquire);
        let mut reached = Err(Error::Unreachable(learnt.host));

        if direct {
            reached = self.dialled_directly(&peer, learnt).await;
        }
        if reached.is_err()
            && learnt.serving.relayed
            && self.is_relayed_here()
            && let Some(through) = peer.reflector.relay().address_of(learnt.host)
        {
            reached = dialled_within(
                &peer.endpoint,
                &peer.dialling,
                &[through],
                learnt.host,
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
        let host = learnt.host;
        let (heard, answers) = unbounded_channel();

        *self.punched.lock() = Some((host, heard));

        let streaming = Arc::clone(self);
        let punching = tokio::spawn(async move { streaming.punch_the_host(host).await });
        let reached = dialled_as_punched(
            &peer.endpoint,
            &peer.dialling,
            Punching {
                host,
                first: learnt.serving.candidates.clone(),
                punching,
                answers,
            },
        )
        .await;

        *self.punched.lock() = None;
        reached
    }

    async fn forget_the_connection(&self) {
        if let Some(connection) = self.connection.lock().await.take() {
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
        .map_err(|_| Error::Unreachable(learnt.host))?
    }

    async fn header_of(
        self: &Arc<Self>,
        learnt: &Learnt,
        row: u64,
    ) -> Result<(u64, Option<String>)> {
        match self.ranged(learnt, row, 0, 0).await {
            Ok((
                RangeAnswer::Sending {
                    size, extension, ..
                },
                _,
            )) => Ok((size, extension)),
            Ok((RangeAnswer::Refused(refusal), _)) => {
                if refusal == PartyRefusal::NotInTheRoom {
                    self.forget_the_serving();
                }
                Err(Error::PartyRefused(refusal))
            }
            Err(error) => {
                self.forget_the_connection().await;
                Err(error)
            }
        }
    }

    fn next_work(&self) -> Option<(Arc<Song>, u64, u32)> {
        let songs = self.songs.lock();
        let open: Vec<(&Arc<Song>, bool, Option<Instant>)> = songs
            .iter()
            .filter_map(|song| {
                let held = song.held.lock();
                (!held.given_up && !song.whole(&held)).then_some((song, held.waited, held.read_at))
            })
            .collect();
        let chosen = open
            .iter()
            .find(|(_, waited, _)| *waited)
            .or_else(|| {
                open.iter()
                    .filter(|(_, _, read_at)| read_at.is_some())
                    .max_by_key(|(_, _, read_at)| *read_at)
            })
            .or_else(|| open.first())
            .map(|(song, _, _)| Arc::clone(song))?;
        let wanted = chosen.wanted(&chosen.held.lock())?;

        Some((chosen, wanted.0, wanted.1))
    }

    async fn fetch(self: Arc<Self>) {
        loop {
            if self.hosting.load(Ordering::Acquire) {
                break;
            }

            let work = self.next_work();
            let learnt = self.learnt();

            let (Some((song, offset, length)), Some(learnt)) = (work, learnt) else {
                let _ = timeout(FETCHER_LOOKS_EVERY, self.wake.notified()).await;

                continue;
            };

            match self.ranged(&learnt, song.row, offset, length).await {
                Ok((RangeAnswer::Sending { offset: at, .. }, bytes)) if at == offset => {
                    song.hold(offset, &bytes);
                }
                Ok((RangeAnswer::Sending { .. }, _)) => song.give_up(),
                Ok((RangeAnswer::Refused(PartyRefusal::NotInTheRoom), _)) => {
                    self.forget_the_serving();

                    let _ = self.asked.send(Asked::WouldStream);

                    tokio::time::sleep(FETCH_TRIED_AGAIN_AFTER).await;
                }
                Ok((RangeAnswer::Refused(PartyRefusal::Busy), _)) => {
                    tokio::time::sleep(FETCH_TRIED_AGAIN_AFTER).await;
                }
                Ok((RangeAnswer::Refused(_), _)) => song.give_up(),
                Err(error) => {
                    tracing::debug!(%error, "a range of a party's song did not arrive");
                    self.forget_the_connection().await;
                    tokio::time::sleep(FETCH_TRIED_AGAIN_AFTER).await;
                }
            }
        }
        self.fetching.store(false, Ordering::Release);
    }
}

struct Punching {
    host: DeviceId,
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
                tracing::debug!(%error, %candidate, "a party's host could not be dialled there");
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

    Err(Error::Unreachable(punching.host))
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

    pub fn keep_only(&self, rows: &[u64]) {
        self.streaming.keep_only(rows);
    }
}

#[derive(Clone)]
pub struct PartyStreamed {
    song: Arc<Song>,
    streaming: Arc<Streaming>,
}

impl PartyStreamed {
    pub fn row(&self) -> u64 {
        self.song.row
    }

    pub fn size(&self) -> u64 {
        self.song.size
    }

    pub fn extension(&self) -> Option<&str> {
        self.song.extension.as_deref()
    }

    pub fn held_whole(row: u64, extension: Option<String>, bytes: &[u8]) -> Self {
        let (asked, _) = unbounded_channel();
        let song = Song::arriving(row, u64::try_from(bytes.len()).unwrap_or(0), extension);

        song.hold(0, bytes);
        Self {
            song: Arc::new(song),
            streaming: Arc::new(Streaming::new(asked, false)),
        }
    }

    pub fn whole(&self) -> bool {
        self.song.whole(&self.song.held.lock())
    }

    pub fn let_go(&self) -> bool {
        self.song.held.lock().given_up
    }

    pub fn arrived_whole_within(&self, within: Duration) -> bool {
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

        let index = self.at / BLOCK_BYTES;
        let within = usize::try_from(self.at - index * BLOCK_BYTES).unwrap_or(0);
        let deadline = Instant::now() + A_READ_WAITS_AT_MOST;
        let mut held = self.song.held.lock();

        held.cursor = self.at;
        held.read_at = Some(Instant::now());

        let block = loop {
            if let Some(block) = held.blocks.get(&index) {
                break Arc::clone(block);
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
                host: HOST,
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
                host: HOST,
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
                host: HOST,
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

    fn a_song(size: u64) -> Song {
        Song::arriving(1, size, Some("flac".to_owned()))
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
            },
            RangeAnswer::Sending {
                size: 0,
                extension: None,
                offset: 0,
                length: 0,
            },
            RangeAnswer::Refused(PartyRefusal::NotQueued),
            RangeAnswer::Refused(PartyRefusal::NotInTheRoom),
            RangeAnswer::Refused(PartyRefusal::Busy),
            RangeAnswer::Refused(PartyRefusal::Unreadable),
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
}
