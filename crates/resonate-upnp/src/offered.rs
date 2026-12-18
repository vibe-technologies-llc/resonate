use std::{
    fmt::Write as _,
    hash::{BuildHasher, RandomState},
    io::{self, Read, Seek, SeekFrom, Write},
    net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr, SocketAddrV4, TcpStream},
    sync::{
        Arc, Weak,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::{Duration, Instant},
};

use crossbeam_channel::{Receiver, RecvTimeoutError, Sender};
use mio::Waker;
use resonate_core::{AlbumId, TrackId};

use crate::{
    Error, Result, ServeOp, Udn,
    announce::{Announcer, Announcing},
    catalog::{Catalog, Object, Opened, Shelf},
    didl::{COVERS_UNDER, SONGS_UNDER, features_of},
    directory::{self, Answered, Asking, Service},
    door::{BUSY, Door, Doorway, Judged, Limits},
    events::{self, Kept, Subscribers, Subscribing, Telling},
    http::{self, HEADERS_AT_MOST, SERVED_AS},
    naming, neighbours, presented,
    serve::NOT_HERE,
    ssdp::SSDP,
    watched::Watched,
};

const SSDP_PORT: u16 = 1900;

const NAME_CHARS_AT_MOST: usize = 63;

const TOLD_AGAIN_EVERY: Duration = Duration::from_secs(600);

const ANSWERS_AT_MOST: usize = 16;

const ANSWERS_A_NEIGHBOUR_HOLDS_AT_MOST: usize = ANSWERS_AT_MOST / 2;

const HEADS_AT_MOST: usize = 32;

const HEADS_A_NEIGHBOUR_HOLDS_AT_MOST: usize = HEADS_AT_MOST / 4;

const HEAD_ENDS_WITHIN: Duration = Duration::from_secs(5);

const BODY_READ_WITHIN: Duration = Duration::from_secs(5);

const BODY_BYTES_AT_MOST: usize = 64 << 10;

const WRITTEN_WITHIN: Duration = Duration::from_secs(5);

const A_LISTENER_WAITS_AT_MOST: Duration = Duration::from_secs(120);

const COPIED_IN: usize = 64 << 10;

const UUID_GROUPS: [usize; 5] = [8, 4, 4, 4, 12];

const UUID_PREFIX: &str = "uuid:";

const NOT_ALLOWED: &[u8] = b"HTTP/1.1 405 Method Not Allowed\r\nAllow: GET, HEAD, POST, \
      SUBSCRIBE, UNSUBSCRIBE\r\nContent-Length: 0\r\nConnection: close\r\n\r\n";

const MALFORMED: &[u8] =
    b"HTTP/1.1 400 Bad Request\r\nContent-Length: 0\r\nConnection: close\r\n\r\n";

const MISDIRECTED: &[u8] =
    b"HTTP/1.1 421 Misdirected Request\r\nContent-Length: 0\r\nConnection: close\r\n\r\n";

const UNMET: &[u8] =
    b"HTTP/1.1 412 Precondition Failed\r\nContent-Length: 0\r\nConnection: close\r\n\r\n";

const ENDED: &[u8] = b"HTTP/1.1 200 OK\r\nContent-Length: 0\r\nConnection: close\r\n\r\n";

const REVISION_READ_EVERY: Duration = Duration::from_secs(1);

const EVENTS_WAIT_AT_MOST: Duration = Duration::from_millis(250);

const TOO_LARGE: &[u8] =
    b"HTTP/1.1 413 Content Too Large\r\nContent-Length: 0\r\nConnection: close\r\n\r\n";

const LENGTH_WANTED: &[u8] =
    b"HTTP/1.1 411 Length Required\r\nContent-Length: 0\r\nConnection: close\r\n\r\n";

const FAILED: &[u8] =
    b"HTTP/1.1 500 Internal Server Error\r\nContent-Length: 0\r\nConnection: close\r\n\r\n";

const XML: &str = "text/xml; charset=\"utf-8\"";

const TOLD_ON: &str = "resonate-upnp-tell";

const HTTP_1_0: u8 = 0;

#[derive(Clone, Copy)]
pub(crate) struct Bounds {
    pub limits: Limits,
    pub written_within: Duration,
    pub a_listener_waits_at_most: Duration,
    pub told_within: Duration,
}

const SHIPPED: Bounds = Bounds {
    limits: Limits {
        answers_at_most: ANSWERS_AT_MOST,
        answers_a_peer_holds_at_most: ANSWERS_A_NEIGHBOUR_HOLDS_AT_MOST,
        heads_at_most: HEADS_AT_MOST,
        heads_a_peer_holds_at_most: HEADS_A_NEIGHBOUR_HOLDS_AT_MOST,
        head_ends_within: HEAD_ENDS_WITHIN,
    },
    written_within: WRITTEN_WITHIN,
    a_listener_waits_at_most: A_LISTENER_WAITS_AT_MOST,
    told_within: events::TOLD_WITHIN,
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ServerName(String);

impl ServerName {
    pub fn new(typed: &str) -> Option<Self> {
        let printable: String = typed
            .chars()
            .filter(|letter| letter.is_whitespace() || !letter.is_control())
            .collect();
        let spaced = printable.split_whitespace().collect::<Vec<_>>().join(" ");
        let cut: String = spaced.chars().take(NAME_CHARS_AT_MOST).collect();
        let kept = cut.trim_end();
        (!kept.is_empty()).then(|| Self(kept.to_owned()))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Offering {
    pub heard_on: SocketAddr,
    pub told: SocketAddr,
    pub every: Duration,
    pub serving_on: IpAddr,
    pub name: Option<ServerName>,
}

impl Offering {
    pub const fn on_the_network() -> Self {
        Self {
            heard_on: SocketAddr::V4(SocketAddrV4::new(Ipv4Addr::UNSPECIFIED, SSDP_PORT)),
            told: SSDP,
            every: TOLD_AGAIN_EVERY,
            serving_on: IpAddr::V4(Ipv4Addr::UNSPECIFIED),
            name: None,
        }
    }

    pub fn named(self, name: Option<ServerName>) -> Self {
        Self { name, ..self }
    }
}

impl Udn {
    pub fn minted() -> Self {
        let keys = RandomState::new();
        let high = keys.hash_one(0_u8).to_be_bytes();
        let low = keys.hash_one(1_u8).to_be_bytes();
        let mut bytes = [0; 16];

        bytes[..8].copy_from_slice(&high);
        bytes[8..].copy_from_slice(&low);
        bytes[6] = (bytes[6] & 0x0f) | 0x40;
        bytes[8] = (bytes[8] & 0x3f) | 0x80;

        let hex: String = bytes.iter().map(|byte| format!("{byte:02x}")).collect();
        let mut written = String::from(UUID_PREFIX);
        let mut at = 0;

        for (group, length) in UUID_GROUPS.into_iter().enumerate() {
            if group > 0 {
                written.push('-');
            }

            written.push_str(&hex[at..at + length]);
            at += length;
        }
        Self::new(written)
    }

    pub fn read(text: &str) -> Option<Self> {
        let text = text.trim();
        let groups: Vec<&str> = text.strip_prefix(UUID_PREFIX)?.split('-').collect();
        let well_formed = groups.len() == UUID_GROUPS.len()
            && groups.iter().zip(UUID_GROUPS).all(|(group, length)| {
                group.len() == length && group.bytes().all(|byte| byte.is_ascii_hexdigit())
            });
        well_formed.then(|| Self::new(text))
    }
}

pub struct MediaServer<C: Catalog> {
    announcer: Announcer,
    hall: Arc<Hall<C>>,
    port: u16,
}

impl<C: Catalog> MediaServer<C> {
    pub fn start(catalog: Arc<C>, udn: Udn, offering: Offering) -> Result<Self> {
        Self::start_bounded(catalog, udn, offering, SHIPPED)
    }

    pub(crate) fn start_bounded(
        catalog: Arc<C>,
        udn: Udn,
        offering: Offering,
        bounds: Bounds,
    ) -> Result<Self> {
        let (doorway, opened) = Doorway::bind(offering.serving_on)?;
        let (told, heard) = crossbeam_channel::bounded(1);
        let shared = Arc::new(Shared {
            catalog,
            udn: udn.clone(),
            name: offering.name,
            bounds,
            stopped: AtomicBool::new(false),
            subscribers: Subscribers::default(),
            watched: Watched::default(),
            told,
        });
        let evented = Arc::downgrade(&shared);

        thread::Builder::new()
            .name("resonate-upnp-events".to_owned())
            .spawn(move || tell_each_change(&evented, &heard))
            .map_err(|source| Error::Serve {
                op: ServeOp::Listen,
                source,
            })?;

        let hall = Arc::new(Hall {
            shared,
            waker: opened.waker,
        });

        doorway.open(Arc::downgrade(&hall), bounds.limits, "resonate-upnp-offer")?;

        let announcer = Announcer::start(Announcing {
            heard_on: offering.heard_on,
            told: offering.told,
            every: offering.every,
            serving_on: offering.serving_on,
            port: opened.port,
            udn,
        })?;
        Ok(Self {
            announcer,
            hall,
            port: opened.port,
        })
    }

    pub const fn port(&self) -> u16 {
        self.port
    }

    pub const fn heard_at(&self) -> SocketAddr {
        self.announcer.heard_at()
    }

    pub fn udn(&self) -> &Udn {
        &self.hall.shared.udn
    }
}

impl<C: Catalog> Drop for MediaServer<C> {
    fn drop(&mut self) {
        self.hall.shared.stopped.store(true, Ordering::Release);

        let _ = self.hall.shared.told.try_send(());
    }
}

struct Shared<C> {
    catalog: Arc<C>,
    udn: Udn,
    name: Option<ServerName>,
    bounds: Bounds,
    stopped: AtomicBool,
    subscribers: Subscribers,
    watched: Watched,
    told: Sender<()>,
}

impl<C> Shared<C> {
    fn shown_as(&self) -> &str {
        match &self.name {
            Some(typed) => typed.as_str(),
            None => naming::server_name(),
        }
    }

    fn answering<'a>(&self, stream: &'a TcpStream) -> Before<'a> {
        Before::from_now(stream, self.bounds.written_within)
    }
}

struct Before<'a> {
    stream: &'a TcpStream,
    deadline: Instant,
}

impl<'a> Before<'a> {
    fn from_now(stream: &'a TcpStream, within: Duration) -> Self {
        Self {
            stream,
            deadline: Instant::now() + within,
        }
    }
}

impl Write for Before<'_> {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        let left = self.deadline.saturating_duration_since(Instant::now());

        if left.is_zero() {
            return Err(io::ErrorKind::TimedOut.into());
        }

        self.stream.set_write_timeout(Some(left))?;

        let mut stream = self.stream;

        stream.write(bytes).map_err(|error| match error.kind() {
            io::ErrorKind::WouldBlock => io::ErrorKind::TimedOut.into(),
            _ => error,
        })
    }

    fn flush(&mut self) -> io::Result<()> {
        let mut stream = self.stream;
        stream.flush()
    }
}

fn tell_each_change<C: Catalog>(shared: &Weak<Shared<C>>, heard: &Receiver<()>) {
    let mut read_at: Option<Instant> = None;
    let mut revision = 0;
    loop {
        let idle = match shared.upgrade() {
            Some(shared) if shared.stopped.load(Ordering::Acquire) => return,
            Some(shared) => shared.subscribers.is_empty(),
            None => return,
        };
        let arrived = if idle {
            heard.recv().map_err(|_| RecvTimeoutError::Disconnected)
        } else {
            heard.recv_timeout(EVENTS_WAIT_AT_MOST)
        };

        match arrived {
            Ok(()) | Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => return,
        }

        let Some(shared) = shared.upgrade() else {
            return;
        };

        if shared.stopped.load(Ordering::Acquire) {
            return;
        }

        if read_at.is_none_or(|read_at| read_at.elapsed() >= REVISION_READ_EVERY) {
            revision = shared.catalog.revision();
            read_at = Some(Instant::now());
        }

        if shared.subscribers.directory_heard() {
            shared.watched.print_new(shared.catalog.as_ref(), revision);
        }

        let now = Instant::now();

        if shared.subscribers.awaits_a_change(revision, now) {
            let changed = shared.watched.changed(shared.catalog.as_ref(), revision);

            shared.subscribers.note(&changed);
        }

        for telling in shared.subscribers.due(revision, now) {
            told_apart(&shared, telling);
        }
    }
}

fn told_apart<C: Catalog>(shared: &Arc<Shared<C>>, telling: Telling) {
    let held = Arc::downgrade(shared);
    let within = shared.bounds.told_within;
    let kept = telling.clone();

    let spawned = thread::Builder::new()
        .name(TOLD_ON.to_owned())
        .spawn(move || settled(&held, &telling, within));

    if let Err(error) = spawned {
        tracing::debug!(%error, "a subscriber is told on the events thread, since no thread of its own started");
        settled(&Arc::downgrade(shared), &kept, within);
    }
}

fn settled<C>(shared: &Weak<Shared<C>>, telling: &Telling, within: Duration) {
    if shared
        .upgrade()
        .is_none_or(|shared| shared.stopped.load(Ordering::Acquire))
    {
        return;
    }

    let told = events::tell(telling, within);

    if let Some(shared) = shared.upgrade() {
        shared.subscribers.settle(telling, told);
    }
}

struct Hall<C> {
    shared: Arc<Shared<C>>,
    waker: Waker,
}

impl<C> Drop for Hall<C> {
    fn drop(&mut self) {
        if let Err(error) = self.waker.wake() {
            tracing::debug!(%error, "the media server's thread could not be woken to end");
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Route {
    Description,
    Scpd(Service),
    Control(Service),
    Event(Service),
    Song(TrackId),
    Cover(AlbumId),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Method {
    Get,
    Head,
    Post,
    Subscribe,
    Unsubscribe,
}

pub(crate) enum Routed {
    Unreadable,
    NotAllowed,
    NotHere,
    To(Route, Method),
}

pub(crate) fn routed(held: &[u8]) -> Routed {
    let mut headers = [httparse::EMPTY_HEADER; HEADERS_AT_MOST];

    let mut request = httparse::Request::new(&mut headers);

    match request.parse(held) {
        Ok(httparse::Status::Complete(_)) => {}
        Ok(httparse::Status::Partial) | Err(_) => return Routed::Unreadable,
    }

    let method = match request.method.unwrap_or_default() {
        "GET" => Method::Get,
        "HEAD" => Method::Head,
        "POST" => Method::Post,
        "SUBSCRIBE" => Method::Subscribe,
        "UNSUBSCRIBE" => Method::Unsubscribe,
        _ => return Routed::NotAllowed,
    };
    let Some(route) = request.path.and_then(route_of) else {
        return Routed::NotHere;
    };

    let allowed = match route {
        Route::Control(_) => method == Method::Post,
        Route::Event(_) => matches!(method, Method::Subscribe | Method::Unsubscribe),

        Route::Description | Route::Scpd(_) | Route::Song(_) | Route::Cover(_) => {
            matches!(method, Method::Get | Method::Head)
        }
    };

    if !allowed {
        return Routed::NotAllowed;
    }
    Routed::To(route, method)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Addressed {
    Here,
    Elsewhere,
    Unnamed,
}

pub(crate) fn addressed(held: &[u8], arrived_at: SocketAddr) -> Addressed {
    let mut headers = [httparse::EMPTY_HEADER; HEADERS_AT_MOST];

    let mut request = httparse::Request::new(&mut headers);

    match request.parse(held) {
        Ok(httparse::Status::Complete(_)) => {}
        Ok(httparse::Status::Partial) | Err(_) => return Addressed::Unnamed,
    }

    let mut hosts = request
        .headers
        .iter()
        .filter(|header| header.name.eq_ignore_ascii_case("Host"));

    match (hosts.next(), hosts.next()) {
        (None, _) if request.version == Some(HTTP_1_0) => Addressed::Here,
        (Some(host), None) => std::str::from_utf8(host.value).map_or(Addressed::Unnamed, |host| {
            host_named(host.trim(), arrived_at)
        }),
        _ => Addressed::Unnamed,
    }
}

fn host_named(host: &str, arrived_at: SocketAddr) -> Addressed {
    let (address, port) = match host.strip_prefix('[') {
        Some(bracketed) => match bracketed.split_once(']') {
            Some((inside, "")) => (inside, None),
            Some((inside, after)) => match after.strip_prefix(':') {
                Some(port) => (inside, Some(port)),
                None => return Addressed::Unnamed,
            },
            None => return Addressed::Unnamed,
        },
        None => host
            .split_once(':')
            .map_or((host, None), |(address, port)| (address, Some(port))),
    };
    let port = match port.filter(|port| !port.is_empty()) {
        None => None,
        Some(port) => match port.parse::<u16>() {
            Ok(number) if port.bytes().all(|byte| byte.is_ascii_digit()) => Some(number),
            _ => return Addressed::Unnamed,
        },
    };

    if address.is_empty() {
        return Addressed::Unnamed;
    }

    let named = if host.starts_with('[') {
        let unzoned = address
            .split_once('%')
            .map_or(address, |(address, _)| address);
        unzoned.parse::<Ipv6Addr>().map(IpAddr::V6).ok()
    } else {
        address.parse::<Ipv4Addr>().map(IpAddr::V4).ok()
    };
    let here = named.is_some_and(|named| named.to_canonical() == arrived_at.ip().to_canonical())
        && port.is_none_or(|port| port == arrived_at.port());

    if here {
        Addressed::Here
    } else {
        Addressed::Elsewhere
    }
}

pub(crate) fn route_of(path: &str) -> Option<Route> {
    let path = path.split(['?', '#']).next()?;

    if path == presented::DESCRIBED_AT {
        return Some(Route::Description);
    }

    for service in Service::ALL {
        if path == presented::description_path(service) {
            return Some(Route::Scpd(service));
        }

        if path == presented::control_path(service) {
            return Some(Route::Control(service));
        }

        if path == presented::event_path(service) {
            return Some(Route::Event(service));
        }
    }

    if let Some(named) = path.strip_prefix(SONGS_UNDER) {
        let (song, extension) = named.split_once('.')?;
        let well_formed =
            !extension.is_empty() && extension.bytes().all(|byte| byte.is_ascii_alphanumeric());

        return match (well_formed, Object::read(song)?) {
            (true, Object::Song(id)) => Some(Route::Song(id)),
            _ => None,
        };
    }
    match Object::read(path.strip_prefix(COVERS_UNDER)?)? {
        Object::Shelf(Shelf::Album(album)) => Some(Route::Cover(album)),
        _ => None,
    }
}

pub(crate) struct Task<C> {
    shared: Arc<Shared<C>>,
    route: Route,
    method: Method,
}

impl<C: Catalog> Door for Hall<C> {
    type Task = Task<C>;

    const ANSWERED_ON: &'static str = "resonate-upnp-offered";

    fn admits(&self, peer: IpAddr) -> bool {
        neighbours::is_a_neighbour(peer)
    }

    fn judged(&self, held: &[u8], arrived_at: SocketAddr) -> Judged<Task<C>> {
        let routed = routed(held);

        if !matches!(routed, Routed::Unreadable) {
            match addressed(held, arrived_at) {
                Addressed::Here => {}
                Addressed::Elsewhere => return Judged::Refused(MISDIRECTED),
                Addressed::Unnamed => return Judged::Refused(MALFORMED),
            }
        }
        match routed {
            Routed::Unreadable => Judged::Unreadable,
            Routed::NotAllowed => Judged::Refused(NOT_ALLOWED),
            Routed::NotHere => Judged::Refused(NOT_HERE),
            Routed::To(route, method) => Judged::Taken(Task {
                shared: Arc::clone(&self.shared),
                route,
                method,
            }),
        }
    }

    fn answer(task: Task<C>, stream: TcpStream, held: Vec<u8>) -> io::Result<()> {
        let head_only = task.method == Method::Head;
        let shared = &task.shared;

        match task.route {
            Route::Description => {
                let described = presented::device(&shared.udn, shared.shown_as());
                said(
                    &mut shared.answering(&stream),
                    "200 OK",
                    XML,
                    described.as_bytes(),
                    head_only,
                )
            }

            Route::Scpd(service) => {
                let described = presented::service(service);
                said(
                    &mut shared.answering(&stream),
                    "200 OK",
                    XML,
                    described.as_bytes(),
                    head_only,
                )
            }

            Route::Control(service) => controlled(shared, service, &stream, &held),
            Route::Event(service) => subscribed(shared, service, task.method, &stream, &held),
            Route::Song(id) => match shared.catalog.bytes_of(id) {
                Ok(Some(opened)) => {
                    let range = header_in(&held, "Range");
                    poured(shared, &stream, opened, range.as_deref(), head_only)
                }

                Ok(None) => shared.answering(&stream).write_all(NOT_HERE),

                Err(error) => {
                    tracing::warn!(%error, song = id.get(), "a song asked for could not be opened");
                    shared.answering(&stream).write_all(FAILED)
                }
            },
            Route::Cover(album) => match shared.catalog.cover(album) {
                Ok(Some(picture)) => said(
                    &mut shared.answering(&stream),
                    "200 OK",
                    picture.mime,
                    &picture.bytes,
                    head_only,
                ),
                Ok(None) => shared.answering(&stream).write_all(NOT_HERE),

                Err(error) => {
                    tracing::warn!(%error, album = album.get(), "a cover asked for could not be read");
                    shared.answering(&stream).write_all(FAILED)
                }
            },
        }
    }
}

fn header_in(held: &[u8], name: &str) -> Option<String> {
    let mut headers = [httparse::EMPTY_HEADER; HEADERS_AT_MOST];

    let mut request = httparse::Request::new(&mut headers);

    request.parse(held).ok()?;
    request
        .headers
        .iter()
        .find(|header| header.name.eq_ignore_ascii_case(name))
        .and_then(|header| std::str::from_utf8(header.value).ok())
        .map(|value| value.trim().to_owned())
}

fn said(
    stream: &mut impl Write,
    status: &str,
    kind: &str,
    body: &[u8],
    head_only: bool,
) -> io::Result<()> {
    let head = format!(
        "HTTP/1.1 {status}\r\nContent-Type: {kind}\r\nContent-Length: {}\r\nServer: \
         {SERVED_AS}\r\nEXT:\r\nConnection: close\r\n\r\n",
        body.len()
    );

    stream.write_all(head.as_bytes())?;

    if head_only {
        return Ok(());
    }
    stream.write_all(body)
}

fn subscribed<C: Catalog>(
    shared: &Shared<C>,
    service: Service,
    method: Method,
    stream: &TcpStream,
    held: &[u8],
) -> io::Result<()> {
    let method = match method {
        Method::Unsubscribe => events::Method::Unsubscribe,
        Method::Get | Method::Head | Method::Post | Method::Subscribe => events::Method::Subscribe,
    };
    let peer = stream.peer_addr()?.ip();
    let subscribers = &shared.subscribers;
    let mut answering = shared.answering(stream);

    let (sid, kept) = match events::subscribing(held, method, peer) {
        Subscribing::Malformed => return answering.write_all(MALFORMED),
        Subscribing::Unmet => return answering.write_all(UNMET),

        Subscribing::Ended { sid } => {
            if !subscribers.end(service, &sid) {
                return answering.write_all(UNMET);
            }

            return answering.write_all(ENDED);
        }

        Subscribing::Renewed { sid, kept } => match subscribers.renew(service, &sid, kept) {
            Kept::Granted(kept) => (sid, kept),
            Kept::Unknown => return answering.write_all(UNMET),
        },

        Subscribing::New { callback, kept } => {
            match subscribers.subscribe(service, peer, callback, kept) {
                Some(sid) => (sid, kept),
                None => return answering.write_all(BUSY),
            }
        }
    };

    let answered = write_subscribed(&mut answering, &sid, kept);

    subscribers.answered(&sid);

    let _ = shared.told.try_send(());
    answered
}

fn write_subscribed(stream: &mut impl Write, sid: &str, kept: Duration) -> io::Result<()> {
    let head = format!(
        "HTTP/1.1 200 OK\r\nSID: {sid}\r\nTIMEOUT: Second-{}\r\nServer: {SERVED_AS}\r\n\
         Content-Length: 0\r\nConnection: close\r\n\r\n",
        kept.as_secs()
    );

    stream.write_all(head.as_bytes())?;
    stream.flush()
}

fn controlled<C: Catalog>(
    shared: &Shared<C>,
    service: Service,
    stream: &TcpStream,
    held: &[u8],
) -> io::Result<()> {
    let Some(length) = header_in(held, "Content-Length").and_then(|length| length.parse().ok())
    else {
        return shared.answering(stream).write_all(LENGTH_WANTED);
    };

    if length > BODY_BYTES_AT_MOST {
        return shared.answering(stream).write_all(TOO_LARGE);
    }

    let Some(head_ends) = http::head_end(held) else {
        return shared.answering(stream).write_all(FAILED);
    };
    let mut body = held.get(head_ends..).unwrap_or_default().to_vec();
    let mut reading = stream;
    let deadline = Instant::now() + BODY_READ_WITHIN;

    while body.len() < length {
        let left = deadline.saturating_duration_since(Instant::now());

        if left.is_zero() {
            return Err(io::ErrorKind::TimedOut.into());
        }

        stream.set_read_timeout(Some(left))?;

        if http::read_more(&mut reading, &mut body)? == 0 {
            return Err(io::ErrorKind::UnexpectedEof.into());
        }
    }

    body.truncate(length);

    let base = match stream.local_addr()? {
        SocketAddr::V4(at) => format!("http://{at}"),
        SocketAddr::V6(at) => format!("http://[{}]:{}", at.ip(), at.port()),
    };
    let asking = Asking {
        catalog: shared.catalog.as_ref(),
        base: &base,
        name: shared.shown_as(),
        watched: &shared.watched,
    };
    let answered = std::str::from_utf8(&body)
        .ok()
        .and_then(|body| directory::called(body, service))
        .map_or(
            Answered::Faulted(directory::Fault::InvalidAction),
            |called| asking.answer(service, &called),
        );
    let mut answering = shared.answering(stream);

    match answered {
        Answered::Said(envelope) => said(&mut answering, "200 OK", XML, envelope.as_bytes(), false),

        Answered::Faulted(fault) => {
            let envelope = directory::fault_envelope(fault);
            said(
                &mut answering,
                "500 Internal Server Error",
                XML,
                envelope.as_bytes(),
                false,
            )
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Wanted {
    Whole,
    Part { from: u64, to: u64 },
    Unsatisfiable,
}

pub(crate) fn wanted(range: Option<&str>, length: u64) -> Wanted {
    let Some(asked) = range
        .and_then(|range| range.trim().strip_prefix("bytes="))
        .filter(|asked| !asked.contains(','))
    else {
        return Wanted::Whole;
    };
    let Some((from, to)) = asked.trim().split_once('-') else {
        return Wanted::Whole;
    };
    let read = |figure: &str| -> Option<Option<u64>> {
        let figure = figure.trim();

        if figure.is_empty() {
            return Some(None);
        }
        figure
            .bytes()
            .all(|byte| byte.is_ascii_digit())
            .then(|| figure.parse().ok().map(Some))
            .flatten()
    };

    let (Some(from), Some(to)) = (read(from), read(to)) else {
        return Wanted::Whole;
    };
    let last = match length.checked_sub(1) {
        Some(last) => last,
        None => return Wanted::Unsatisfiable,
    };
    match (from, to) {
        (Some(from), _) if from > last => Wanted::Unsatisfiable,
        (Some(from), Some(to)) if to < from => Wanted::Whole,
        (Some(from), to) => Wanted::Part {
            from,
            to: to.map_or(last, |to| to.min(last)),
        },
        (None, Some(0)) => Wanted::Unsatisfiable,
        (None, Some(suffix)) => Wanted::Part {
            from: length.saturating_sub(suffix),
            to: last,
        },
        (None, None) => Wanted::Whole,
    }
}

fn poured<C>(
    shared: &Shared<C>,
    stream: &TcpStream,
    opened: Opened,
    range: Option<&str>,
    head_only: bool,
) -> io::Result<()> {
    let Opened {
        mut bytes,
        kind,
        content,
    } = opened;
    let length = bytes.seek(SeekFrom::End(0))?;
    let mut answering = shared.answering(stream);

    let (status, from, to) = match wanted(range, length) {
        Wanted::Whole => ("200 OK", 0, length.checked_sub(1)),
        Wanted::Part { from, to } => ("206 Partial Content", from, Some(to)),

        Wanted::Unsatisfiable => {
            let refusal = format!(
                "HTTP/1.1 416 Range Not Satisfiable\r\nContent-Range: bytes */{length}\r\n\
                 Content-Length: 0\r\nConnection: close\r\n\r\n"
            );

            return answering.write_all(refusal.as_bytes());
        }
    };
    let carried = to.map_or(0, |to| to - from + 1);

    let mut head = format!(
        "HTTP/1.1 {status}\r\nContent-Type: {}\r\nContent-Length: {carried}\r\n\
         Accept-Ranges: bytes\r\ncontentFeatures.dlna.org: {}\r\n\
         transferMode.dlna.org: Streaming\r\nServer: {SERVED_AS}\r\nConnection: close\r\n",
        kind.mime(),
        features_of(content),
    );

    if let (Wanted::Part { .. }, Some(to)) = (wanted(range, length), to) {
        let _ = write!(head, "Content-Range: bytes {from}-{to}/{length}\r\n");
    }

    head.push_str("\r\n");
    answering.write_all(head.as_bytes())?;

    if head_only || carried == 0 {
        return Ok(());
    }

    bytes.seek(SeekFrom::Start(from))?;

    let mut left = carried;
    let mut buffer = vec![0; COPIED_IN];

    while left > 0 {
        if shared.stopped.load(Ordering::Acquire) {
            return Err(io::ErrorKind::ConnectionAborted.into());
        }

        let wanted_now = usize::try_from(left).unwrap_or(usize::MAX).min(COPIED_IN);
        let read = bytes.read(&mut buffer[..wanted_now])?;

        if read == 0 {
            return Err(io::ErrorKind::UnexpectedEof.into());
        }

        Before::from_now(stream, shared.bounds.a_listener_waits_at_most)
            .write_all(&buffer[..read])?;
        left -= read as u64;
    }
    Ok(())
}

#[cfg(test)]
#[path = "offered_shares_tests.rs"]
mod shares;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_typed_is_trimmed_and_an_empty_one_is_none() {
        assert_eq!(
            ServerName::new("  Study  ")
                .as_ref()
                .map(ServerName::as_str),
            Some("Study")
        );
        assert_eq!(ServerName::new(""), None);
        assert_eq!(ServerName::new("   \t\n "), None);
    }

    #[test]
    fn a_name_has_its_whitespace_folded_and_its_control_characters_dropped() {
        let named = ServerName::new("\u{7} Living\n room\u{7}  Two").expect("a name");

        assert_eq!(named.as_str(), "Living room Two");
        assert_eq!(ServerName::new("\u{7}\u{1b}"), None);
    }

    #[test]
    fn a_long_name_is_cut_on_a_letter_to_fewer_than_sixty_four() {
        let long = "é".repeat(100);
        let cut = ServerName::new(&long).expect("a name");

        assert_eq!(cut.as_str().chars().count(), NAME_CHARS_AT_MOST);
        assert!(cut.as_str().len() > NAME_CHARS_AT_MOST);

        let spaced = format!("{} {}", "a".repeat(NAME_CHARS_AT_MOST - 1), "b".repeat(10));
        let ends_on_a_space = ServerName::new(&spaced).expect("a name");

        assert_eq!(ends_on_a_space.as_str(), "a".repeat(NAME_CHARS_AT_MOST - 1));
    }

    #[test]
    fn a_minted_udn_reads_back_and_a_malformed_one_does_not() {
        let minted = Udn::minted();

        assert_eq!(Udn::read(minted.as_str()), Some(minted.clone()));
        assert_ne!(Udn::minted(), minted);
        assert_eq!(minted.as_str().len(), UUID_PREFIX.len() + 36);

        for unread in [
            "",
            "uuid:",
            "4c1b3a27-0000-4000-8000-000000000001",
            "uuid:4c1b3a27-0000-4000-8000-00000000000g",
            "uuid:4c1b3a27-0000-4000-8000-0000000000001",
            "uuid:4c1b3a27-0000-4000-8000",
        ] {
            assert_eq!(Udn::read(unread), None, "{unread:?}");
        }
    }

    #[test]
    fn a_range_is_read_as_one_span_of_the_file_and_anything_else_asks_for_the_whole() {
        assert_eq!(wanted(None, 100), Wanted::Whole);
        assert_eq!(
            wanted(Some("bytes=0-9"), 100),
            Wanted::Part { from: 0, to: 9 }
        );
        assert_eq!(
            wanted(Some("bytes=90-"), 100),
            Wanted::Part { from: 90, to: 99 }
        );
        assert_eq!(
            wanted(Some("bytes=-10"), 100),
            Wanted::Part { from: 90, to: 99 }
        );
        assert_eq!(
            wanted(Some("bytes=-1000"), 100),
            Wanted::Part { from: 0, to: 99 }
        );
        assert_eq!(
            wanted(Some("bytes=50-1000"), 100),
            Wanted::Part { from: 50, to: 99 }
        );
        assert_eq!(wanted(Some("bytes=100-"), 100), Wanted::Unsatisfiable);
        assert_eq!(wanted(Some("bytes=0-"), 0), Wanted::Unsatisfiable);
        assert_eq!(wanted(Some("bytes=-0"), 100), Wanted::Unsatisfiable);
        assert_eq!(wanted(Some("bytes=0-1,5-6"), 100), Wanted::Whole);
        assert_eq!(wanted(Some("bytes=9-0"), 100), Wanted::Whole);
        assert_eq!(wanted(Some("bytes=+1-2"), 100), Wanted::Whole);
        assert_eq!(wanted(Some("items=0-1"), 100), Wanted::Whole);
    }

    #[test]
    fn only_a_host_naming_the_address_a_request_arrived_at_is_answered() {
        let four: SocketAddr = "192.168.1.5:8200".parse().expect("an address");
        let six: SocketAddr = "[fe80::5]:8200".parse().expect("an address");
        let mapped: SocketAddr = "[::ffff:192.168.1.5]:8200".parse().expect("an address");
        let host = |host: &str, at: SocketAddr| {
            addressed(
                format!("GET / HTTP/1.1\r\nHost: {host}\r\n\r\n").as_bytes(),
                at,
            )
        };

        for (named, at) in [
            ("192.168.1.5:8200", four),
            ("192.168.1.5", four),
            ("192.168.1.5:", four),
            ("[fe80::5]:8200", six),
            ("[fe80::5]", six),
            ("[fe80::5%25eth0]:8200", six),
            ("192.168.1.5:8200", mapped),
            ("[::ffff:192.168.1.5]:8200", four),
        ] {
            assert_eq!(host(named, at), Addressed::Here, "{named}");
        }

        for (named, at) in [
            ("evil.example", four),
            ("evil.example:8200", four),
            ("localhost:8200", four),
            ("192.168.1.6:8200", four),
            ("192.168.1.5:8201", four),
            ("[fe80::6]:8200", six),
            ("[fe80::5]:8200", four),
        ] {
            assert_eq!(host(named, at), Addressed::Elsewhere, "{named}");
        }

        for (named, at) in [
            ("", four),
            (":8200", four),
            ("192.168.1.5:+80", four),
            ("192.168.1.5:99999", four),
            ("192.168.1.5:80:80", four),
            ("fe80::5", six),
            ("[fe80::5", six),
            ("[fe80::5]8200", six),
        ] {
            assert_eq!(host(named, at), Addressed::Unnamed, "{named}");
        }

        let twice = b"GET / HTTP/1.1\r\nHost: 192.168.1.5\r\nHost: 192.168.1.5\r\n\r\n";

        assert_eq!(addressed(twice, four), Addressed::Unnamed);
        assert_eq!(
            addressed(b"GET / HTTP/1.1\r\n\r\n", four),
            Addressed::Unnamed
        );
        assert_eq!(addressed(b"GET / HTTP/1.0\r\n\r\n", four), Addressed::Here);
    }

    #[test]
    fn a_path_is_read_only_as_a_route_the_server_minted() {
        let song = TrackId::new(9).expect("an id");
        let album = AlbumId::new(4).expect("an id");

        assert_eq!(route_of("/description.xml"), Some(Route::Description));
        assert_eq!(
            route_of("/control/ContentDirectory"),
            Some(Route::Control(Service::ContentDirectory))
        );
        assert_eq!(
            route_of("/ConnectionManager.xml"),
            Some(Route::Scpd(Service::ConnectionManager))
        );
        assert_eq!(
            route_of("/event/ContentDirectory"),
            Some(Route::Event(Service::ContentDirectory))
        );
        assert_eq!(route_of("/resonate/song-9.flac"), Some(Route::Song(song)));
        assert_eq!(
            route_of("/resonate/song-9.flac?x=1"),
            Some(Route::Song(song))
        );
        assert_eq!(route_of("/cover/album-4"), Some(Route::Cover(album)));

        for refused in [
            "/",
            "/resonate/song-9",
            "/resonate/song-09.flac",
            "/resonate/album-4.flac",
            "/resonate/../../etc/passwd",
            "/resonate//home/listener/a.flac",
            "/resonate/song-9.fl/ac",
            "/cover/song-9",
            "/etc/passwd",
            "/control/AVTransport",
            "/event/AVTransport",
        ] {
            assert_eq!(route_of(refused), None, "{refused}");
        }
    }
}
