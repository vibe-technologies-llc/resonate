use std::{
    net::{IpAddr, Ipv4Addr, SocketAddr},
    num::NonZeroU64,
    sync::{Arc, atomic::Ordering},
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use parking_lot::Mutex;
use quinn::{Endpoint, Incoming, ServerConfig};
use resonate_sync::{
    DeviceId, Duplex, Incoming as Reader, Outgoing as Writer, SpaceId, Token, accepted,
    server_transport,
    wire::{
        FIRST_FRAME_AT_MOST, FromServer, INCARNATION_VERSION, Incarnation, LARGEST_FRAME,
        LARGEST_RECORD, PROTOCOL_VERSION, ROOM_FRAME_AT_MOST, Record, Refusal, SERVER_ALPN,
        SpaceAsked, ToServer,
    },
};
use ring::rand::{SecureRandom, SystemRandom};
use rustls::version::TLS13;
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::{TcpListener, TcpStream},
    sync::{Semaphore, mpsc::Receiver},
    time::{Instant, interval, timeout, timeout_at},
};

use crate::{
    Error, Result,
    credentials::Presented,
    guard::{Admitted, Allowance, Guard},
    hub::{Hub, Joined, Notice, notice_weight, relayed_weight},
    pages,
    reading::{FrameBytes, Read, ReadingAhead, read_ahead, read_the_first},
    relay::Bucket,
    rooms::{self, JoinedRoom, Leaving, NotLetIn, RoomLimits, RoomNotice, Rooms},
    store::{
        Appended, CaughtUp, Claim, Closing, Compacted, Opening, Reading, Staged, StagingId, Store,
    },
};

const HELLO_WITHIN: Duration = Duration::from_secs(10);
const KEEP_EVERY: Duration = Duration::from_secs(30);
const SILENT_FOR: Duration = Duration::from_secs(90);
const RECORDS_PER_FRAME: usize = 256;
const RECORD_BYTES_PER_FRAME: usize = 4 * 1024 * 1024;
const RATE_WINDOW: Duration = Duration::from_secs(60);
const A_PAGE_ASKED_AGAIN_AFTER: Duration = Duration::from_millis(5);
const A_PAGE_ASKER_LEAVES_WITHIN: Duration = Duration::from_secs(2);
const ASKED_BYTES_READ_OUT_AT_ONCE: usize = 4 * 1024;
const LONGEST_SWEEP_WAIT: Duration = Duration::from_secs(60 * 60);
const SWEEPS_AN_IDLE_SPAN: u64 = 30;
const SECONDS_A_DAY: u64 = 24 * 60 * 60;
const IDLE_DAYS_BY_DEFAULT: NonZeroU64 = NonZeroU64::new(365).unwrap();
const UNUSED_SPACE_KEPT_FOR: i64 = 24 * 60 * 60;
const WEB_HANDSHAKES_AT_ONCE: usize = 256;
const WHAT_WAS_SAID_LEAVES_WITHIN: Duration = Duration::from_secs(1);
const A_STAGING_UNTOUCHED_IS_KEPT_FOR: i64 = 60 * 60;

#[derive(Clone, Copy, Debug)]
pub struct Limits {
    pub record_bytes: usize,
    pub space_bytes: u64,
    pub devices: usize,
    pub frames_per_minute: u32,
    pub relay_bytes_per_second: u64,
    pub idle_days: NonZeroU64,
    pub allowance: Allowance,
    pub rooms: usize,
    pub room_members: usize,
    pub host_back_within: Duration,
    pub hello_within: Duration,
    pub room_bytes_per_second: u64,
    pub frame_bytes: usize,
}

struct Knock {
    room: SpaceId,
    token: Token,
    host: Option<Token>,
    member: DeviceId,
    seat: Option<Token>,
}

struct Door {
    version: u16,
    space: SpaceId,
    token: Token,
    viewer: Option<[u8; 32]>,
    device: DeviceId,
    after: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Pass {
    Held,
    Unused,
    Staged,
    Idle,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum SpaceKind {
    Personal,
    Shared,
}

struct Seat {
    space: SpaceId,
    kind: SpaceKind,
    device: DeviceId,
    after: u64,
    seen: SocketAddr,
    tells_incarnation: bool,
}

struct Viewed {
    head: u64,
    incarnation: Option<Incarnation>,
    closed: Option<Vec<u8>>,
}

struct Sent {
    through: u64,
    reading: Option<Reading>,
}

impl Sent {
    const fn after(through: u64) -> Self {
        Self {
            through,
            reading: None,
        }
    }
}

pub struct Server {
    store: Arc<Mutex<Store>>,
    hub: Hub,
    limits: Limits,
    guard: Arc<Guard>,
    rooms: Arc<Rooms>,
    frames: FrameBytes,
    began: Instant,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            record_bytes: LARGEST_RECORD,
            space_bytes: 64 * 1024 * 1024,
            devices: 16,
            frames_per_minute: 240,
            relay_bytes_per_second: 2 * 1024 * 1024,
            idle_days: IDLE_DAYS_BY_DEFAULT,
            allowance: Allowance::default(),
            rooms: 1024,
            room_members: 32,
            host_back_within: Duration::from_secs(30),
            hello_within: HELLO_WITHIN,
            room_bytes_per_second: 512 * 1024,
            frame_bytes: 256 * 1024 * 1024,
        }
    }
}

pub fn serving(presented: Arc<Presented>) -> Result<ServerConfig> {
    let mut tls =
        rustls::ServerConfig::builder_with_provider(Arc::new(crate::credentials::ring_provider()))
            .with_protocol_versions(&[&TLS13])
            .map_err(|source| Error::Tls(Box::new(source)))?
            .with_no_client_auth()
            .with_cert_resolver(presented);

    tls.alpn_protocols = vec![SERVER_ALPN.to_vec()];

    let crypto =
        quinn::crypto::rustls::QuicServerConfig::try_from(tls).map_err(|_| Error::QuicCrypto)?;
    let mut config = ServerConfig::with_crypto(Arc::new(crypto));

    config.transport_config(Arc::new(server_transport(KEEP_EVERY, SILENT_FOR)));
    Ok(config)
}

pub fn listening(config: ServerConfig, address: SocketAddr) -> Result<Endpoint> {
    Endpoint::server(config, address).map_err(Error::Listen)
}

impl Server {
    pub fn new(store: Store, limits: Limits) -> Arc<Self> {
        Arc::new(Self {
            store: Arc::new(Mutex::new(store)),
            hub: Hub::default(),
            guard: Guard::new(limits.allowance),
            limits,
            rooms: Arc::new(Rooms::default()),
            frames: FrameBytes::of(limits.frame_bytes),
            began: Instant::now(),
        })
    }

    pub async fn serve(self: Arc<Self>, endpoint: Endpoint) {
        let sweeping = tokio::spawn(Arc::clone(&self).sweep());

        while let Some(incoming) = endpoint.accept().await {
            if !incoming.remote_address_validated() && incoming.may_retry() {
                let _ = incoming.retry();

                continue;
            }

            let Some(admitted) = self.guard.admit(incoming.remote_address().ip()) else {
                incoming.refuse();
                continue;
            };
            let server = Arc::clone(&self);

            tokio::spawn(async move {
                if let Err(error) = server.welcome(incoming, admitted).await {
                    tracing::debug!(%error, "a device's session ended");
                }
            });
        }

        sweeping.abort();
    }

    pub async fn serve_web(self: Arc<Self>, listener: TcpListener, forwarded_by: Option<String>) {
        self.serve_web_claiming(listener, forwarded_by, Vec::new())
            .await;
    }

    pub async fn serve_web_claiming(
        self: Arc<Self>,
        listener: TcpListener,
        forwarded_by: Option<String>,
        android_certificates: Vec<String>,
    ) {
        let handshaking = Arc::new(Semaphore::new(WEB_HANDSHAKES_AT_ONCE));
        let forwarded_by: Option<Arc<str>> = forwarded_by.map(Into::into);
        let android_certificates: Arc<[String]> = android_certificates.into();
        loop {
            let Ok((stream, peer)) = listener.accept().await else {
                tokio::time::sleep(Duration::from_millis(50)).await;
                continue;
            };

            if let Err(error) = stream.set_nodelay(true) {
                tracing::debug!(%error, "a connection could not leave Nagle's algorithm");
            }

            let forwarded_by = header_trusted_from(forwarded_by.as_ref(), peer.ip());
            let admitted = match forwarded_by {
                Some(_) => None,
                None => match self.guard.admit(peer.ip()) {
                    Some(admitted) => Some(admitted),
                    None => continue,
                },
            };
            let Ok(permit) = Arc::clone(&handshaking).try_acquire_owned() else {
                continue;
            };
            let server = Arc::clone(&self);
            let certificates = Arc::clone(&android_certificates);

            let deadline = Instant::now() + self.limits.hello_within;

            tokio::spawn(async move {
                let Some(stream) = answered_as_a_page(stream, &certificates, deadline).await else {
                    return;
                };
                let served = server
                    .welcome_web(stream, forwarded_by, admitted, permit, deadline)
                    .await;

                if let Err(error) = served {
                    tracing::debug!(%error, "a device's web session ended");
                }
            });
        }
    }

    async fn sweep(self: Arc<Self>) {
        let wait = sweep_wait(self.limits.idle_days);
        loop {
            self.sweep_once().await;
            self.guard.forget_quiet_addresses();
            tokio::time::sleep(wait).await;
        }
    }

    async fn sweep_once(&self) {
        let idle = idle_seconds(self.limits.idle_days);
        let held = self.hub.spaces_held();
        let store = Arc::clone(&self.store);

        let touched = in_the_store(move || store.lock().touch(&held, now())).await;
        let staged = Arc::clone(&self.store);
        let swept = in_the_store(move || {
            staged
                .lock()
                .sweep_staged(now().saturating_sub(A_STAGING_UNTOUCHED_IS_KEPT_FOR))
        })
        .await;

        reported(Pass::Staged, swept);

        if let Err(error) = touched {
            tracing::warn!(
                pass = ?Pass::Held,
                %error,
                "the spaces sessions hold could not be marked, so no space is swept this round"
            );
            return;
        }

        let unused = Arc::clone(&self.store);
        let swept = in_the_store(move || {
            unused
                .lock()
                .sweep_unused(now().saturating_sub(UNUSED_SPACE_KEPT_FOR))
        })
        .await;

        reported(Pass::Unused, swept);

        let store = Arc::clone(&self.store);
        let swept = in_the_store(move || store.lock().sweep(now().saturating_sub(idle))).await;

        reported(Pass::Idle, swept);
    }

    async fn welcome(self: Arc<Self>, incoming: Incoming, admitted: Arc<Admitted>) -> Result<()> {
        let connection = incoming
            .await
            .map_err(|source| resonate_sync::Error::Connection(Box::new(source)))?;
        let address = connection.remote_address();
        let deadline = Instant::now() + self.limits.hello_within;

        let streams = timeout_at(deadline, connection.accept_bi()).await;
        let Ok(Ok((send, recv))) = streams else {
            return Ok(());
        };

        let served = self
            .hello(
                Writer::Quic(send),
                Reader::Quic(recv),
                address,
                admitted,
                deadline,
            )
            .await;
        let _ = timeout(WHAT_WAS_SAID_LEAVES_WITHIN, connection.closed()).await;
        served
    }

    async fn welcome_web(
        self: Arc<Self>,
        stream: impl Duplex + 'static,
        forwarded_by: Option<Arc<str>>,
        admitted: Option<Arc<Admitted>>,
        handshake: tokio::sync::OwnedSemaphorePermit,
        deadline: Instant,
    ) -> Result<()> {
        let upgraded = timeout_at(deadline, accepted(stream, forwarded_by.as_deref())).await;
        let Ok(upgraded) = upgraded else {
            return Ok(());
        };
        let upgraded = upgraded?;

        drop(handshake);

        let admitted = match (admitted, upgraded.forwarded_for) {
            (Some(admitted), _) => admitted,
            (None, Some(client)) => match self.guard.admit(client) {
                Some(admitted) => admitted,
                None => return Ok(()),
            },
            (None, None) => return Ok(()),
        };
        let unobserved = SocketAddr::new(IpAddr::V4(Ipv4Addr::UNSPECIFIED), 0);
        self.hello(
            upgraded.outgoing,
            upgraded.incoming,
            unobserved,
            admitted,
            deadline,
        )
        .await
    }

    async fn hello(
        &self,
        mut send: Writer,
        mut recv: Reader,
        address: SocketAddr,
        admitted: Arc<Admitted>,
        deadline: Instant,
    ) -> Result<()> {
        let hello = timeout_at(
            deadline,
            read_the_first(&mut recv, FIRST_FRAME_AT_MOST, self.frames.clone()),
        )
        .await;
        let said = match hello {
            Ok(Ok(Some(said))) => said,

            Ok(Err(Error::Sync(resonate_sync::Error::NoRoom { .. }))) => {
                return refuse(&mut send, Refusal::Busy).await;
            }

            Ok(Ok(None) | Err(_)) | Err(_) => return Ok(()),
        };
        let decoded = ToServer::decoded(&said.payload);

        drop(said);

        let Ok(first) = decoded else {
            return Ok(());
        };

        match first {
            ToServer::Hello {
                version,
                space,
                token,
                device,
                after,
            } => {
                let door = Door {
                    version,
                    space,
                    token,
                    viewer: None,
                    device,
                    after,
                };
                self.enter(send, recv, door, address, admitted).await
            }

            ToServer::Share {
                version,
                space,
                token,
                viewer,
                device,
                after,
            } => {
                let door = Door {
                    version,
                    space,
                    token,
                    viewer: Some(viewer),
                    device,
                    after,
                };
                self.enter(send, recv, door, address, admitted).await
            }

            ToServer::View {
                version,
                space,
                token,
                device,
                after,
            } => {
                let door = Door {
                    version,
                    space,
                    token,
                    viewer: None,
                    device,
                    after,
                };
                self.view(send, door, address).await
            }

            ToServer::Heads { version, asked } => self.heads(send, version, asked).await,

            ToServer::Room {
                version,
                room,
                token,
                host,
                member,
                seat,
            } => {
                if version != PROTOCOL_VERSION {
                    return refuse(&mut send, Refusal::Version).await;
                }

                let knock = Knock {
                    room,
                    token,
                    host,
                    member,
                    seat,
                };
                self.room(send, recv, knock, &admitted).await
            }

            ToServer::Append { .. }
            | ToServer::Compact { .. }
            | ToServer::Stage
            | ToServer::Staged { .. }
            | ToServer::CompactStaged { .. }
            | ToServer::Punch { .. }
            | ToServer::Bye
            | ToServer::Relaying
            | ToServer::Relay { .. }
            | ToServer::Close { .. }
            | ToServer::RoomSay { .. }
            | ToServer::RoomPing { .. }
            | ToServer::RoomKick { .. } => Ok(()),
        }
    }

    async fn enter(
        &self,
        mut send: Writer,
        recv: Reader,
        door: Door,
        address: SocketAddr,
        admitted: Arc<Admitted>,
    ) -> Result<()> {
        let Door {
            version,
            space,
            token,
            viewer,
            device,
            after,
        } = door;

        if !matches!(version, PROTOCOL_VERSION | INCARNATION_VERSION) {
            return refuse(&mut send, Refusal::Version).await;
        }

        let kind = match viewer {
            Some(_) => SpaceKind::Shared,
            None => SpaceKind::Personal,
        };
        let store = Arc::clone(&self.store);
        let digest = token.digest();
        let making = Arc::clone(&admitted);

        let claim = in_the_store(move || {
            let mut store = store.lock();

            let claim = store.claim(space, &digest, now(), || match viewer {
                Some(_) => making.may_make_a_shared_space(),
                None => making.may_make_a_space(),
            })?;

            if let (Some(viewer), Claim::Made | Claim::Held) = (viewer.as_ref(), claim) {
                store.allow_viewers(space, viewer)?;
            }

            if viewer.is_none() && claim == Claim::Held && store.is_shared(space)? {
                return Ok(Claim::Refused);
            }
            Ok(claim)
        })
        .await?;

        match claim {
            Claim::Refused => return refuse(&mut send, Refusal::Token).await,
            Claim::Throttled => return refuse(&mut send, Refusal::TooFast).await,
            Claim::Full => return refuse(&mut send, Refusal::Busy).await,
            Claim::Made => tracing::info!("a space was made"),
            Claim::Held => {}
        }

        let Some(joined) = self.hub.join(space, device, address, self.limits.devices) else {
            return refuse(&mut send, Refusal::Busy).await;
        };
        let session = joined.session;
        let seat = Seat {
            space,
            kind,
            device,
            after,
            seen: address,
            tells_incarnation: version == INCARNATION_VERSION,
        };
        let mut staging = None;

        let served = self.session(send, recv, seat, joined, &mut staging).await;

        self.hub.leave(space, device, session);

        if let Some(id) = staging {
            let store = Arc::clone(&self.store);

            in_the_store(move || store.lock().unstage(space, id)).await?;
        }
        served
    }

    async fn view(&self, mut send: Writer, door: Door, address: SocketAddr) -> Result<()> {
        let Door {
            version,
            space,
            token,
            device,
            after,
            ..
        } = door;

        if !matches!(version, PROTOCOL_VERSION | INCARNATION_VERSION) {
            return refuse(&mut send, Refusal::Version).await;
        }

        let store = Arc::clone(&self.store);
        let digest = token.digest();
        let Some(viewed) = in_the_store(move || {
            let mut store = store.lock();

            if !store.may_view(space, &digest, now())? {
                return Ok(None);
            }

            Ok(Some(Viewed {
                head: store.head(space)?.0,
                incarnation: store.incarnation(space)?,
                closed: store.closed(space)?,
            }))
        })
        .await?
        else {
            return refuse(&mut send, Refusal::Token).await;
        };
        let Viewed {
            head,
            incarnation,
            closed,
        } = viewed;

        let welcome = FromServer::Welcome {
            online: Vec::new(),
            seen_at: address,
            head,
            incarnation: incarnation.filter(|_| version == INCARNATION_VERSION),
        };

        send.send(&welcome.encoded()).await?;

        let mut sent = Sent::after(after);

        self.send_records(&mut send, space, device, &mut sent)
            .await?;

        if let Some(sealed) = closed {
            send.send(&FromServer::Closed { sealed }.encoded()).await?;
        }

        send.finish().await;

        Ok(())
    }

    async fn heads(&self, mut send: Writer, version: u16, asked: Vec<SpaceAsked>) -> Result<()> {
        if version != PROTOCOL_VERSION {
            return refuse(&mut send, Refusal::Version).await;
        }

        let store = Arc::clone(&self.store);
        let heads = in_the_store(move || store.lock().heads(&asked, now())).await?;

        send.send(&FromServer::Heads { heads }.encoded()).await?;
        send.finish().await;

        Ok(())
    }

    async fn room(
        &self,
        mut send: Writer,
        recv: Reader,
        knock: Knock,
        admitted: &Arc<Admitted>,
    ) -> Result<()> {
        let Knock {
            room,
            token,
            host,
            member,
            seat,
        } = knock;
        let digest = token.digest();
        let host_digest = host.as_ref().map(Token::digest);
        let seat_digest = seat.as_ref().map(Token::digest);

        let asked = rooms::Asked {
            room,
            token: &digest,
            host_token: host_digest.as_ref(),
            member,
            seat: seat_digest.as_ref(),
            from: admitted.source(),
        };
        let limits = RoomLimits {
            rooms: self.limits.rooms,
            members: self.limits.room_members,
        };

        let joined = match self
            .rooms
            .join(&asked, &limits, || admitted.may_host_a_room())
        {
            Ok(joined) => joined,
            Err(NotLetIn::Refused(refusal)) => return refuse(&mut send, refusal).await,

            Err(NotLetIn::TurnedOut) => {
                send.send(&FromServer::RoomEnded.encoded()).await?;
                return Ok(());
            }
        };
        let session = joined.session;

        let served = self.in_the_room(send, recv, room, member, joined).await;

        if let Leaving::TheHostLeft(absence) = self.rooms.leave(room, member, session) {
            let server_rooms = Arc::clone(&self.rooms);
            let grace = self.limits.host_back_within;

            tokio::spawn(async move {
                tokio::time::sleep(grace).await;
                server_rooms.end_unless_the_host_came_back(room, absence);
            });
        }

        served
    }

    async fn in_the_room(
        &self,
        mut send: Writer,
        recv: Reader,
        room: SpaceId,
        member: DeviceId,
        joined: JoinedRoom,
    ) -> Result<()> {
        let JoinedRoom {
            mut notices,
            session,
            members,
            host,
            backlog,
            relayed,
        } = joined;

        send.send(&FromServer::RoomWelcome { members, host }.encoded())
            .await?;

        let (mut frames, reading) = read_ahead(recv, ROOM_FRAME_AT_MOST, self.frames.clone());
        let mut pace = Pace::of(self.limits.frames_per_minute);
        let mut allowance = Bucket::new(self.limits.room_bytes_per_second);
        let mut relay_allowance = Bucket::new(self.limits.relay_bytes_per_second);
        let mut keeping = interval(KEEP_EVERY);

        let ended = loop {
            tokio::select! {
                frame = frames.recv() => {
                    let (frame, _held) = match frame {
                        None => break Ok(()),
                        Some(Read::PassedOver) => {
                            if pace.too_fast() {
                                break refuse(&mut send, Refusal::TooFast).await;
                            }
                            continue;
                        }
                        Some(Read::Frame { frame, held }) => (frame, held),
                    };
                    let frame = match frame {
                        Ok(frame) => frame,
                        Err(Error::Sync(resonate_sync::Error::NoRoom { .. })) => {
                            break refuse(&mut send, Refusal::Busy).await;
                        }
                        Err(_) => break Ok(()),
                    };
                    if let ToServer::Relay { to, datagram } = frame {
                        if relay_allowance.spend(relayed_weight(datagram.len())) {
                            self.rooms.relay(room, member, session, to, datagram);
                        }
                        continue;
                    }
                    if pace.too_fast() {
                        break refuse(&mut send, Refusal::TooFast).await;
                    }
                    match frame {
                        ToServer::Bye => break Ok(()),
                        ToServer::Relaying => {
                            if self.limits.relay_bytes_per_second > 0
                                && self.rooms.relaying(room, member, session)
                            {
                                send.send(&FromServer::RoomRelaying.encoded()).await?;
                            }
                        }
                        ToServer::RoomSay { to, sealed } => {
                            if allowance.spend(sealed.len()) {
                                self.rooms.say(room, member, session, to, &sealed);
                            }
                        }
                        ToServer::RoomPing { nonce } => {
                            let at_nanos = u64::try_from(self.began.elapsed().as_nanos())
                                .unwrap_or(u64::MAX);
                            send.send(&FromServer::RoomPong { nonce, at_nanos }.encoded()).await?;
                        }
                        ToServer::RoomKick { member: kicked } => {
                            self.rooms.kick(room, session, kicked);
                        }
                        ToServer::Close { .. } => self.rooms.end(room, session),
                        ToServer::Hello { .. }
                        | ToServer::Share { .. }
                        | ToServer::View { .. }
                        | ToServer::Heads { .. }
                        | ToServer::Room { .. }
                        | ToServer::Append { .. }
                        | ToServer::Compact { .. }
                        | ToServer::Stage
                        | ToServer::Staged { .. }
                        | ToServer::CompactStaged { .. }
                        | ToServer::Punch { .. }
                        | ToServer::Relay { .. } => {}
                    }
                }
                _ = keeping.tick(), if send.is_web() => send.keep_alive().await?,
                notice = notices.recv() => match notice {
                    None | Some(RoomNotice::Replaced) => break Ok(()),
                    Some(RoomNotice::Ended) => {
                        send.send(&FromServer::RoomEnded.encoded()).await?;
                        break Ok(());
                    }
                    Some(RoomNotice::Arrived(arrived)) => {
                        send.send(&FromServer::RoomArrived { member: arrived }.encoded()).await?;
                    }
                    Some(RoomNotice::Left(left)) => {
                        send.send(&FromServer::RoomLeft { member: left }.encoded()).await?;
                    }
                    Some(RoomNotice::Heard { from, sealed }) => {
                        backlog.fetch_sub(sealed.len(), Ordering::Relaxed);
                        send.send(&FromServer::RoomHeard { from, sealed }.encoded()).await?;
                    }
                    Some(RoomNotice::Relayed { from, datagram }) => {
                        relayed.fetch_sub(relayed_weight(datagram.len()), Ordering::Relaxed);
                        send.send(&FromServer::Relayed { from, datagram }.encoded()).await?;
                    }
                },
            }
        };

        finished_with_nothing_unread(&mut send, frames, reading).await;

        ended
    }

    async fn session(
        &self,
        mut send: Writer,
        recv: Reader,
        seat: Seat,
        joined: Joined,
        staging: &mut Option<StagingId>,
    ) -> Result<()> {
        let Seat {
            space,
            kind,
            device,
            after,
            seen,
            tells_incarnation,
        } = seat;
        let Joined {
            mut notices,
            others,
            session,
            backlog,
        } = joined;
        let store = Arc::clone(&self.store);

        let (head, incarnation) = in_the_store(move || {
            let store = store.lock();

            Ok((store.head(space)?.0, store.incarnation(space)?))
        })
        .await?;
        let online = match kind {
            SpaceKind::Personal => others,
            SpaceKind::Shared => Vec::new(),
        };

        let welcome = FromServer::Welcome {
            online,
            seen_at: seen,
            head,
            incarnation: incarnation.filter(|_| tells_incarnation),
        };

        send.send(&welcome.encoded()).await?;

        let mut sent = Sent::after(after);

        self.send_records(&mut send, space, device, &mut sent)
            .await?;

        let store = Arc::clone(&self.store);

        if let Some(sealed) = in_the_store(move || store.lock().closed(space)).await? {
            send.send(&FromServer::Closed { sealed }.encoded()).await?;
        }

        let (mut frames, reading) = read_ahead(recv, LARGEST_FRAME, self.frames.clone());
        let mut pace = Pace::of(self.limits.frames_per_minute);
        let mut allowance = Bucket::new(self.limits.relay_bytes_per_second);
        let mut keeping = interval(KEEP_EVERY);

        let ended = loop {
            tokio::select! {
                frame = frames.recv() => {
                    let (frame, _held) = match frame {
                        None => break Ok(()),
                        Some(Read::PassedOver) => {
                            if pace.too_fast() {
                                break refuse(&mut send, Refusal::TooFast).await;
                            }
                            continue;
                        }
                        Some(Read::Frame { frame, held }) => (frame, held),
                    };
                    let frame = match frame {
                        Ok(frame) => frame,
                        Err(Error::Sync(resonate_sync::Error::NoRoom { .. })) => {
                            break refuse(&mut send, Refusal::Busy).await;
                        }
                        Err(_) => break Ok(()),
                    };
                    let frame = match frame {
                        ToServer::Relay { .. } | ToServer::Relaying | ToServer::Punch { .. }
                            if kind == SpaceKind::Shared =>
                        {
                            break refuse(&mut send, Refusal::Shared).await;
                        }
                        ToServer::Relay { to, datagram } => {
                            if allowance.spend(relayed_weight(datagram.len())) {
                                self.hub.relay(space, device, to, datagram);
                            }
                            continue;
                        }
                        frame => frame,
                    };
                    if pace.too_fast() {
                        break refuse(&mut send, Refusal::TooFast).await;
                    }
                    match frame {
                        ToServer::Bye => break Ok(()),
                        ToServer::Hello { .. }
                        | ToServer::Share { .. }
                        | ToServer::View { .. }
                        | ToServer::Heads { .. }
                        | ToServer::Room { .. }
                        | ToServer::RoomSay { .. }
                        | ToServer::RoomPing { .. }
                        | ToServer::RoomKick { .. }
                        | ToServer::Relay { .. } => {}
                        ToServer::Relaying => {
                            if self.limits.relay_bytes_per_second > 0 {
                                self.hub.relaying(space, device, session);
                            }
                        }
                        ToServer::Close { sealed } => self.close(&mut send, space, sealed).await?,
                        ToServer::Append { blobs } => self.append(&mut send, space, device, blobs).await?,
                        ToServer::Compact { through, parts } => self.compact(&mut send, space, through, parts).await?,
                        ToServer::Stage => self.stage(&mut send, space, staging).await?,
                        ToServer::Staged { parts } => self.staged(&mut send, space, staging, parts).await?,
                        ToServer::CompactStaged { through, parts } => {
                            self.compact_staged(&mut send, space, staging.take(), through, parts).await?;
                        }
                        ToServer::Punch { to, sealed } => {
                            if !self.hub.punch(space, device, to, sealed) {
                                tracing::debug!("a punch named a device that is not here");
                            }
                        }
                    }
                }
                _ = keeping.tick(), if send.is_web() => send.keep_alive().await?,
                notice = notices.recv() => {
                    let Some(notice) = notice else {
                        break Ok(());
                    };
                    backlog.fetch_sub(notice_weight(&notice), Ordering::Relaxed);
                    match notice {
                        Notice::Replaced | Notice::FellBehind => break Ok(()),
                        Notice::Appended => self.send_records(&mut send, space, device, &mut sent).await?,
                        Notice::Arrived(_) | Notice::Left(_) if kind == SpaceKind::Shared => {}
                        Notice::Arrived(other) => send.send(&FromServer::Arrived { device: other }.encoded()).await?,
                        Notice::Left(other) => send.send(&FromServer::Left { device: other }.encoded()).await?,
                        Notice::Relayed { from, datagram } => {
                            send.send(&FromServer::Relayed { from, datagram }.encoded()).await?;
                        }
                        Notice::Punched { device: from, address, sealed } => {
                            let frame = FromServer::Punched { device: from, address, sealed };
                            send.send(&frame.encoded()).await?;
                        }
                        Notice::Closed(sealed) => {
                            send.send(&FromServer::Closed { sealed }.encoded()).await?;
                        }
                        Notice::Compacted(through) => {
                            self.send_records(&mut send, space, device, &mut sent).await?;
                            send.send(&FromServer::Compacted { through }.encoded()).await?;
                        }
                    }
                }
            }
        };

        finished_with_nothing_unread(&mut send, frames, reading).await;
        ended
    }

    async fn append(
        &self,
        send: &mut Writer,
        space: SpaceId,
        device: DeviceId,
        blobs: Vec<Vec<u8>>,
    ) -> Result<()> {
        if blobs
            .iter()
            .any(|blob| blob.len() > self.limits.record_bytes)
        {
            return refuse(send, Refusal::TooLarge).await;
        }

        let count = u32::try_from(blobs.len()).unwrap_or(u32::MAX);
        let store = Arc::clone(&self.store);
        let space_bytes = self.limits.space_bytes;

        let appended = in_the_store(move || {
            store
                .lock()
                .append(space, device, &blobs, space_bytes, now())
        })
        .await?;
        match appended {
            Appended::Full => refuse(send, Refusal::SpaceFull).await,
            Appended::Closed => self.told_it_closed(send, space).await,

            Appended::Through(_) => {
                send.send(&FromServer::Appended { count }.encoded()).await?;
                self.hub.tell_all(space, &Notice::Appended);
                Ok(())
            }
        }
    }

    async fn compact(
        &self,
        send: &mut Writer,
        space: SpaceId,
        through: u64,
        parts: Vec<Vec<u8>>,
    ) -> Result<()> {
        let store = Arc::clone(&self.store);
        let space_bytes = self.limits.space_bytes;

        let compacted = in_the_store(move || {
            store
                .lock()
                .compact(space, through, &parts, space_bytes, now())
        })
        .await?;
        self.told_compacted(send, space, compacted).await
    }

    async fn told_compacted(
        &self,
        send: &mut Writer,
        space: SpaceId,
        compacted: Compacted,
    ) -> Result<()> {
        match compacted {
            Compacted::Through(through) => {
                self.hub.tell_all(space, &Notice::Compacted(through));
                Ok(())
            }

            Compacted::Stale => refuse(send, Refusal::Stale).await,
            Compacted::Full => refuse(send, Refusal::SpaceFull).await,
            Compacted::Closed => self.told_it_closed(send, space).await,
        }
    }

    async fn stage(
        &self,
        send: &mut Writer,
        space: SpaceId,
        staging: &mut Option<StagingId>,
    ) -> Result<()> {
        let id = StagingId(staging_id()?);
        let store = Arc::clone(&self.store);

        let opening = in_the_store(move || store.lock().stage(space, id, now())).await?;

        *staging = Some(id);
        match opening {
            Opening::Opened => {
                send.send(&FromServer::Staging.encoded()).await?;
                Ok(())
            }

            Opening::Closed => self.told_it_closed(send, space).await,
        }
    }

    async fn staged(
        &self,
        send: &mut Writer,
        space: SpaceId,
        staging: &mut Option<StagingId>,
        parts: Vec<Vec<u8>>,
    ) -> Result<()> {
        let Some(id) = *staging else {
            return Ok(());
        };
        let store = Arc::clone(&self.store);
        let space_bytes = self.limits.space_bytes;

        let staged =
            in_the_store(move || store.lock().staged(space, id, &parts, space_bytes, now()))
                .await?;
        match staged {
            Staged::Taken => Ok(()),

            Staged::Unstaged => {
                *staging = None;
                Ok(())
            }

            Staged::Full => {
                *staging = None;
                refuse(send, Refusal::SpaceFull).await
            }

            Staged::Closed => self.told_it_closed(send, space).await,
        }
    }

    async fn compact_staged(
        &self,
        send: &mut Writer,
        space: SpaceId,
        staging: Option<StagingId>,
        through: u64,
        parts: Vec<Vec<u8>>,
    ) -> Result<()> {
        let Some(id) = staging else {
            return refuse(send, Refusal::Stale).await;
        };
        let store = Arc::clone(&self.store);
        let space_bytes = self.limits.space_bytes;

        let compacted = in_the_store(move || {
            store
                .lock()
                .compact_staged(space, id, through, &parts, space_bytes, now())
        })
        .await?;
        self.told_compacted(send, space, compacted).await
    }

    async fn close(&self, send: &mut Writer, space: SpaceId, sealed: Vec<u8>) -> Result<()> {
        if sealed.len() > self.limits.record_bytes {
            return refuse(send, Refusal::TooLarge).await;
        }

        let store = Arc::clone(&self.store);
        let space_bytes = self.limits.space_bytes;

        match in_the_store(move || store.lock().close(space, &sealed, space_bytes, now())).await? {
            Closing::Now(kept) => self.hub.tell_all(space, &Notice::Closed(kept)),

            Closing::Before(first) => {
                send.send(&FromServer::Closed { sealed: first }.encoded())
                    .await?
            }

            Closing::Full => return refuse(send, Refusal::SpaceFull).await,
        }

        Ok(())
    }

    async fn told_it_closed(&self, send: &mut Writer, space: SpaceId) -> Result<()> {
        let store = Arc::clone(&self.store);

        if let Some(sealed) = in_the_store(move || store.lock().closed(space)).await? {
            send.send(&FromServer::Closed { sealed }.encoded()).await?;
        }

        Ok(())
    }

    async fn send_records(
        &self,
        send: &mut Writer,
        space: SpaceId,
        device: DeviceId,
        sent: &mut Sent,
    ) -> Result<()> {
        loop {
            let store = Arc::clone(&self.store);
            let after = sent.through;
            let reading = sent.reading;

            let caught = in_the_store(move || {
                store.lock().catch_up(
                    space,
                    after,
                    reading,
                    RECORDS_PER_FRAME,
                    RECORD_BYTES_PER_FRAME,
                )
            })
            .await?;
            match caught {
                CaughtUp::Snapshot(snapshot) => {
                    let told_through = match snapshot.next {
                        Some(next) => {
                            sent.reading = Some(Reading {
                                through: snapshot.through,
                                next,
                            });
                            sent.through
                        }

                        None => {
                            sent.reading = None;
                            snapshot.through
                        }
                    };
                    let frame = FromServer::Snapshot {
                        through: told_through,
                        parts: snapshot.parts,
                    };

                    send.send(&frame.encoded()).await?;
                    sent.through = told_through;
                }

                CaughtUp::Records(stored) => {
                    let Some(last) = stored.last().map(|record| record.seq) else {
                        return Ok(());
                    };
                    let entries = stored
                        .into_iter()
                        .map(|record| Record {
                            seq: record.seq,
                            blob: (record.device != device).then_some(record.blob),
                        })
                        .collect();

                    send.send(&FromServer::Records { entries }.encoded())
                        .await?;
                    sent.through = last;
                }
            }
        }
    }
}

async fn answered_as_a_page(
    mut stream: TcpStream,
    certificates: &[String],
    deadline: Instant,
) -> Option<TcpStream> {
    let asked = timeout_at(deadline, page_asked_of(&stream))
        .await
        .ok()
        .flatten();
    let Some(asked) = asked else {
        return Some(stream);
    };

    let answer = pages::answer(asked, certificates);

    if let Ok(Ok(())) = timeout(HELLO_WITHIN, stream.write_all(&answer)).await {
        let _ = stream.shutdown().await;
        let _ = timeout(A_PAGE_ASKER_LEAVES_WITHIN, read_out(&mut stream)).await;
    }

    None
}

async fn read_out(stream: &mut TcpStream) {
    let mut asked = [0; ASKED_BYTES_READ_OUT_AT_ONCE];

    while let Ok(read) = stream.read(&mut asked).await
        && read > 0
    {}
}

async fn page_asked_of(stream: &TcpStream) -> Option<pages::Asked> {
    let mut seen = vec![0; pages::reads_at_most()];
    loop {
        let read = stream.peek(&mut seen).await.ok()?;

        if read == 0 {
            return None;
        }

        if seen[..read].contains(&b'\n') || read == seen.len() {
            return pages::asked_of(&seen[..read]);
        }

        tokio::time::sleep(A_PAGE_ASKED_AGAIN_AFTER).await;
    }
}

fn header_trusted_from(forwarded_by: Option<&Arc<str>>, peer: IpAddr) -> Option<Arc<str>> {
    forwarded_by
        .filter(|_| peer.to_canonical().is_loopback())
        .cloned()
}

struct Pace {
    window: Instant,
    counted: u32,
    most: u32,
}

impl Pace {
    fn of(most: u32) -> Self {
        Self {
            window: Instant::now(),
            counted: 0,
            most,
        }
    }

    fn too_fast(&mut self) -> bool {
        if self.window.elapsed() >= RATE_WINDOW {
            self.window = Instant::now();
            self.counted = 0;
        }

        self.counted = self.counted.saturating_add(1);
        self.counted > self.most
    }
}

async fn finished_with_nothing_unread(
    send: &mut Writer,
    mut frames: Receiver<Read>,
    reading: ReadingAhead,
) {
    send.finish().await;

    let _ = timeout(WHAT_WAS_SAID_LEAVES_WITHIN, async {
        while frames.recv().await.is_some() {}
    })
    .await;

    drop(reading);
}

async fn refuse(send: &mut Writer, refusal: Refusal) -> Result<()> {
    send.send(&FromServer::Refused(refusal).encoded()).await?;
    Ok(())
}

async fn in_the_store<T: Send + 'static>(
    work: impl FnOnce() -> Result<T> + Send + 'static,
) -> Result<T> {
    tokio::task::spawn_blocking(work)
        .await
        .map_err(|_| Error::Worker)?
}

fn reported(pass: Pass, swept: Result<usize>) {
    match swept {
        Ok(0) => {}
        Ok(swept) => tracing::info!(?pass, swept, "a sweep took away what was left untouched"),
        Err(error) => tracing::warn!(?pass, %error, "a sweep failed"),
    }
}

fn sweep_wait(idle_days: NonZeroU64) -> Duration {
    Duration::from_secs(idle_days.get().saturating_mul(SECONDS_A_DAY) / SWEEPS_AN_IDLE_SPAN)
        .min(LONGEST_SWEEP_WAIT)
}

fn idle_seconds(idle_days: NonZeroU64) -> i64 {
    i64::try_from(idle_days.get().saturating_mul(SECONDS_A_DAY)).unwrap_or(i64::MAX)
}

fn staging_id() -> Result<u64> {
    let mut id = [0; 8];

    SystemRandom::new()
        .fill(&mut id)
        .map_err(|_| Error::Random)?;
    Ok(u64::from_le_bytes(id))
}

fn now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|since| i64::try_from(since.as_secs()).unwrap_or(i64::MAX))
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use std::net::Ipv6Addr;

    use super::*;

    #[test]
    fn a_sweep_waits_a_thirtieth_of_the_idle_limit_and_never_more_than_an_hour() {
        let a_day = sweep_wait(NonZeroU64::MIN);
        let a_week = sweep_wait(NonZeroU64::new(7).expect("days"));
        let a_year = sweep_wait(IDLE_DAYS_BY_DEFAULT);
        let forever = sweep_wait(NonZeroU64::MAX);

        assert_eq!(a_day, Duration::from_secs(48 * 60));
        assert_eq!(a_week, LONGEST_SWEEP_WAIT);
        assert_eq!(a_year, LONGEST_SWEEP_WAIT);
        assert_eq!(forever, LONGEST_SWEEP_WAIT);
        assert_eq!(idle_seconds(NonZeroU64::MIN), 24 * 60 * 60);
        assert_eq!(idle_seconds(NonZeroU64::MAX), i64::MAX);
    }

    #[test]
    fn the_proxys_header_is_trusted_only_from_a_peer_on_this_machine() {
        let header: Arc<str> = Arc::from("CF-Connecting-IP");
        let trusted = |peer: IpAddr| header_trusted_from(Some(&header), peer);

        assert_eq!(
            trusted(IpAddr::V4(Ipv4Addr::LOCALHOST)).as_deref(),
            Some("CF-Connecting-IP")
        );
        assert_eq!(
            trusted(IpAddr::V6(Ipv6Addr::LOCALHOST)).as_deref(),
            Some("CF-Connecting-IP")
        );
        assert_eq!(
            trusted(IpAddr::V6(Ipv4Addr::LOCALHOST.to_ipv6_mapped())).as_deref(),
            Some("CF-Connecting-IP")
        );
        assert_eq!(trusted(IpAddr::V4(Ipv4Addr::new(203, 0, 113, 9))), None);
        assert_eq!(
            trusted(IpAddr::V6(Ipv6Addr::new(0x2001, 0xdb8, 0, 0, 0, 0, 0, 1))),
            None
        );
        assert_eq!(
            header_trusted_from(None, IpAddr::V4(Ipv4Addr::LOCALHOST)),
            None
        );
    }
}
