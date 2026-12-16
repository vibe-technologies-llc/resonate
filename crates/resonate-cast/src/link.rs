use std::{
    collections::BTreeMap,
    io::{self, Read, Write},
    net::{Shutdown, SocketAddr, TcpStream},
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicU32, Ordering},
    },
    thread,
    time::{Duration, Instant},
};

use crossbeam_channel::{
    Receiver, RecvTimeoutError, Sender, TrySendError, bounded, select, unbounded,
};
use parking_lot::Mutex;
use rustls::{ClientConnection, pki_types::ServerName};

use crate::{
    Asked, Error, LinkOp, Refusal, Result,
    frame::{self, LENGTH_BYTES, Message, Payload},
    json::Json,
    tls,
};

pub(crate) const RECEIVER: &str = "receiver-0";

const SENDER: &str = "sender-0";

pub(crate) const USER_AGENT: &str = "resonate";

const CONNECTED_WITHIN: Duration = Duration::from_secs(3);

const HANDSHAKEN_WITHIN: Duration = Duration::from_secs(5);

pub(crate) const ANSWERED_WITHIN: Duration = Duration::from_secs(5);

const PINGED_EVERY: Duration = Duration::from_secs(5);

const SILENT_AT_MOST: Duration = Duration::from_secs(16);

const TOLD_AT_MOST: usize = 64;

const READ_AT_ONCE: usize = 16 * 1024;

#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq)]
pub(crate) enum Namespace {
    Connection,
    Heartbeat,
    Receiver,
    Media,
}

impl Namespace {
    const ALL: [Self; 4] = [
        Self::Connection,
        Self::Heartbeat,
        Self::Receiver,
        Self::Media,
    ];

    pub(crate) const fn urn(self) -> &'static str {
        match self {
            Self::Connection => "urn:x-cast:com.google.cast.tp.connection",
            Self::Heartbeat => "urn:x-cast:com.google.cast.tp.heartbeat",
            Self::Receiver => "urn:x-cast:com.google.cast.receiver",
            Self::Media => "urn:x-cast:com.google.cast.media",
        }
    }

    fn named(urn: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|namespace| namespace.urn() == urn)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Told {
    pub(crate) namespace: Namespace,
    pub(crate) from: String,
    pub(crate) said: Json,
}

type Waiting = Arc<Mutex<BTreeMap<u32, Sender<Json>>>>;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Presented(Arc<[u8]>);

impl Presented {
    pub(crate) fn new(certificate: &[u8]) -> Self {
        Self(Arc::from(certificate))
    }
}

pub(crate) struct Link {
    outgoing: Sender<Vec<u8>>,
    waiting: Waiting,
    minted: AtomicU32,
    told: Receiver<Told>,
    alive: Arc<AtomicBool>,
    presented: Option<Presented>,
}

type Tls = Arc<Mutex<ClientConnection>>;

impl Link {
    pub(crate) fn connect(at: SocketAddr) -> Result<Self> {
        Self::connect_within(at, HANDSHAKEN_WITHIN)
    }

    fn connect_within(at: SocketAddr, within: Duration) -> Result<Self> {
        let failed = |op| move |source| Error::Link { at, op, source };
        let by = Instant::now() + within;

        let socket = TcpStream::connect_timeout(&at, CONNECTED_WITHIN.min(within))
            .map_err(failed(LinkOp::Connect))?;

        socket.set_nodelay(true).map_err(failed(LinkOp::Connect))?;

        let connection =
            ClientConnection::new(tls::config()?, ServerName::IpAddress(at.ip().into())).map_err(
                |source| Error::Tls {
                    source: Box::new(source),
                },
            )?;
        let mut connection = connection;
        let mut socket = socket;

        while connection.is_handshaking() {
            connection
                .complete_io(&mut Deadlined {
                    socket: &mut socket,
                    by,
                })
                .map_err(failed(LinkOp::Handshake))?;
        }

        socket
            .set_read_timeout(Some(SILENT_AT_MOST))
            .map_err(failed(LinkOp::Connect))?;
        socket
            .set_write_timeout(Some(ANSWERED_WITHIN))
            .map_err(failed(LinkOp::Connect))?;

        let presented = connection
            .peer_certificates()
            .and_then(<[_]>::first)
            .map(|certificate| Presented::new(certificate));
        let ping = heartbeat("PING").framed()?;
        let pong = heartbeat("PONG").framed()?;

        let written_to = socket.try_clone().map_err(failed(LinkOp::Connect))?;
        let (outgoing, sent) = unbounded();
        let (tell, told) = bounded(TOLD_AT_MOST);
        let (reader_exits, reader_ended) = bounded::<()>(0);
        let waiting = Waiting::default();
        let alive = Arc::new(AtomicBool::new(true));
        let tls = Arc::new(Mutex::new(connection));

        let link = Self {
            outgoing,
            waiting: Arc::clone(&waiting),
            minted: AtomicU32::new(1),
            told,
            alive: Arc::clone(&alive),
            presented,
        };

        let writer = Writer {
            tls: Arc::clone(&tls),
            socket: written_to,
            sent,
            reader_ended,
            alive: Arc::clone(&alive),
            ping,
        };
        let reader = Reader {
            tls,
            socket,
            waiting,
            tell,
            alive,
            pong,
            _reader_exits: reader_exits,
        };

        thread::Builder::new()
            .name("resonate-cast-link-writer".to_owned())
            .spawn(move || writer.run())
            .map_err(failed(LinkOp::Spawn))?;
        thread::Builder::new()
            .name("resonate-cast-link".to_owned())
            .spawn(move || reader.run())
            .map_err(failed(LinkOp::Spawn))?;

        link.tell(
            Namespace::Connection,
            RECEIVER,
            Json::object([
                ("type", Json::text("CONNECT")),
                ("origin", Json::Object(Vec::new())),
                ("userAgent", Json::text(USER_AGENT)),
            ]),
        )?;
        Ok(link)
    }

    pub(crate) const fn presented(&self) -> Option<&Presented> {
        self.presented.as_ref()
    }

    pub(crate) fn is_alive(&self) -> bool {
        self.alive.load(Ordering::Acquire)
    }

    pub(crate) const fn told(&self) -> &Receiver<Told> {
        &self.told
    }

    pub(crate) fn tell(&self, namespace: Namespace, destination: &str, said: Json) -> Result<()> {
        let framed = Message {
            source: SENDER.to_owned(),
            destination: destination.to_owned(),
            namespace: namespace.urn().to_owned(),
            payload: Payload::Text(said.written()),
        }
        .framed()?;

        let _ = self.outgoing.send(framed);
        Ok(())
    }

    pub(crate) fn ask(
        &self,
        namespace: Namespace,
        destination: &str,
        asked: Asked,
        said: Json,
        within: Duration,
    ) -> Result<Json> {
        let id = self.minted.fetch_add(1, Ordering::Relaxed);
        let (answer, answered) = bounded(1);

        self.waiting.lock().insert(id, answer);

        if !self.is_alive() {
            self.waiting.lock().remove(&id);
            return Err(Error::Closed { asked });
        }

        let told = self.tell(
            namespace,
            destination,
            said.with("type", Json::text(asked.name()))
                .with("requestId", id.into()),
        );

        if let Err(error) = told {
            self.waiting.lock().remove(&id);
            return Err(error);
        }

        let reply = match answered.recv_timeout(within) {
            Ok(reply) => reply,

            Err(RecvTimeoutError::Timeout) => {
                self.waiting.lock().remove(&id);
                return Err(Error::Unanswered { asked });
            }

            Err(RecvTimeoutError::Disconnected) => return Err(Error::Closed { asked }),
        };
        match reply.kind().and_then(Refusal::named) {
            Some(refusal) => Err(Error::Refused { asked, refusal }),
            None => Ok(reply),
        }
    }
}

impl Drop for Link {
    fn drop(&mut self) {
        let _ = self.tell(
            Namespace::Connection,
            RECEIVER,
            Json::object([("type", Json::text("CLOSE"))]),
        );
    }
}

struct Writer {
    tls: Tls,
    socket: TcpStream,
    sent: Receiver<Vec<u8>>,
    reader_ended: Receiver<()>,
    alive: Arc<AtomicBool>,
    ping: Vec<u8>,
}

impl Writer {
    fn run(self) {
        let mut pinged_at = Instant::now();

        loop {
            let until_ping = PINGED_EVERY.saturating_sub(pinged_at.elapsed());

            select! {
                recv(self.sent) -> framed => match framed {
                    Ok(framed) => {
                        if let Err(error) = sent_whole(&self.tls, &self.socket, &framed) {
                            tracing::debug!(%error, "a Cast receiver could not be written to");
                            break;
                        }
                    }
                    Err(_) => {
                        self.close_politely();
                        break;
                    }
                },
                recv(self.reader_ended) -> _ => break,
                default(until_ping) => {}
            }

            if pinged_at.elapsed() >= PINGED_EVERY {
                pinged_at = Instant::now();

                if let Err(error) = sent_whole(&self.tls, &self.socket, &self.ping) {
                    tracing::debug!(%error, "a Cast receiver could not be pinged");
                    break;
                }
            }
        }

        self.alive.store(false, Ordering::Release);

        let _ = self.socket.shutdown(Shutdown::Both);
    }

    fn close_politely(&self) {
        let mut tls = self.tls.lock();

        tls.send_close_notify();

        let _ = written_out(&mut tls, &self.socket);
    }
}

struct Reader {
    tls: Tls,
    socket: TcpStream,
    waiting: Waiting,
    tell: Sender<Told>,
    alive: Arc<AtomicBool>,
    pong: Vec<u8>,
    _reader_exits: Sender<()>,
}

impl Reader {
    fn run(mut self) {
        let mut held = Vec::new();
        let mut raw = vec![0; READ_AT_ONCE];

        if !self.take_read(&[], &mut held) {
            self.end();
            return;
        }

        loop {
            match self.socket.read(&mut raw) {
                Ok(0) => break,

                Ok(read) => {
                    if !self.take_read(raw.get(..read).unwrap_or_default(), &mut held) {
                        break;
                    }
                }

                Err(error) if error.kind() == io::ErrorKind::Interrupted => {}

                Err(error)
                    if matches!(
                        error.kind(),
                        io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut
                    ) =>
                {
                    tracing::debug!("a Cast receiver fell silent");
                    break;
                }

                Err(error) => {
                    tracing::debug!(%error, "a Cast receiver could not be read");
                    break;
                }
            }
        }

        self.end();
    }

    fn end(&self) {
        self.alive.store(false, Ordering::Release);
        self.waiting.lock().clear();

        let _ = self.socket.shutdown(Shutdown::Both);
    }

    fn take_read(&mut self, mut raw: &[u8], held: &mut Vec<u8>) -> bool {
        let ended = {
            let mut tls = self.tls.lock();

            let taken = loop {
                let read = if raw.is_empty() {
                    0
                } else {
                    match tls.read_tls(&mut raw) {
                        Ok(read) => read,

                        Err(error) => {
                            tracing::debug!(%error, "a Cast receiver could not be read");
                            return false;
                        }
                    }
                };

                if let Err(error) = tls.process_new_packets() {
                    tracing::debug!(%error, "a Cast receiver broke the TLS session");

                    let _ = written_out(&mut tls, &self.socket);

                    return false;
                }

                let ended = match plaintext_of(&mut tls, held) {
                    Ok(ended) => ended,

                    Err(error) => {
                        tracing::debug!(%error, "a Cast receiver could not be read");
                        return false;
                    }
                };

                if ended || raw.is_empty() || read == 0 {
                    break ended;
                }
            };

            if !raw.is_empty() && !taken {
                tracing::debug!("a Cast receiver's TLS records could not be taken in");
                return false;
            }

            if let Err(error) = written_out(&mut tls, &self.socket) {
                tracing::debug!(%error, "a Cast receiver could not be written to");
                return false;
            }
            taken
        };
        self.take_whole(held) && !ended
    }

    fn take_whole(&mut self, held: &mut Vec<u8>) -> bool {
        loop {
            let length = match frame::whole(held) {
                Ok(Some(length)) => length,
                Ok(None) => return true,

                Err(error) => {
                    tracing::debug!(%error, "a Cast receiver's message could not be framed");
                    return false;
                }
            };
            let end = LENGTH_BYTES + length;
            let read = Message::read(held.get(LENGTH_BYTES..end).unwrap_or_default());

            held.drain(..end);
            match read {
                Ok(message) => {
                    if !self.take(message) {
                        return false;
                    }
                }

                Err(error) => tracing::debug!(%error, "a Cast receiver's message was skipped"),
            }
        }
    }

    fn take(&mut self, message: Message) -> bool {
        let Some(namespace) = Namespace::named(&message.namespace) else {
            return true;
        };
        let Payload::Text(text) = message.payload else {
            return true;
        };
        let Some(said) = Json::read(&text) else {
            tracing::debug!(namespace = %message.namespace, "a Cast receiver said something that is not JSON");
            return true;
        };

        match (namespace, said.kind()) {
            (Namespace::Heartbeat, Some("PING")) => {
                return match sent_whole(&self.tls, &self.socket, &self.pong) {
                    Ok(()) => true,

                    Err(error) => {
                        tracing::debug!(%error, "a Cast receiver's ping could not be answered");
                        false
                    }
                };
            }

            (Namespace::Heartbeat, _) => return true,
            (Namespace::Connection, Some("CLOSE")) if message.source == RECEIVER => return false,
            _ => {}
        }

        let request = said
            .get("requestId")
            .and_then(Json::as_number)
            .filter(|id| *id >= 1.0 && *id <= f64::from(u32::MAX))
            .map(|id| id as u32);

        if let Some(waiter) = request.and_then(|id| self.waiting.lock().remove(&id)) {
            let _ = waiter.send(said);

            return true;
        }
        match self.tell.try_send(Told {
            namespace,
            from: message.source,
            said,
        }) {
            Ok(()) | Err(TrySendError::Full(_) | TrySendError::Disconnected(_)) => true,
        }
    }
}

fn sent_whole(tls: &Tls, mut socket: &TcpStream, framed: &[u8]) -> io::Result<()> {
    let mut tls = tls.lock();

    tls.writer().write_all(framed)?;
    written_out(&mut tls, socket)?;
    socket.flush()
}

fn plaintext_of(tls: &mut ClientConnection, held: &mut Vec<u8>) -> io::Result<bool> {
    let mut buffer = [0; READ_AT_ONCE];

    loop {
        match tls.reader().read(&mut buffer) {
            Ok(0) => return Ok(true),
            Ok(read) => held.extend_from_slice(buffer.get(..read).unwrap_or_default()),
            Err(error) if error.kind() == io::ErrorKind::WouldBlock => return Ok(false),
            Err(error) => return Err(error),
        }
    }
}

fn written_out(tls: &mut ClientConnection, mut socket: &TcpStream) -> io::Result<()> {
    while tls.wants_write() {
        tls.write_tls(&mut socket)?;
    }
    Ok(())
}

struct Deadlined<'a> {
    socket: &'a mut TcpStream,
    by: Instant,
}

impl Deadlined<'_> {
    fn left(&self) -> io::Result<Duration> {
        self.by
            .checked_duration_since(Instant::now())
            .filter(|left| !left.is_zero())
            .ok_or_else(|| io::ErrorKind::TimedOut.into())
    }
}

impl Read for Deadlined<'_> {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        let left = self.left()?;

        self.socket.set_read_timeout(Some(left))?;
        self.socket.read(buffer)
    }
}

impl Write for Deadlined<'_> {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        let left = self.left()?;

        self.socket.set_write_timeout(Some(left))?;
        self.socket.write(bytes)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.socket.flush()
    }
}

fn heartbeat(kind: &str) -> Message {
    Message {
        source: SENDER.to_owned(),
        destination: RECEIVER.to_owned(),
        namespace: Namespace::Heartbeat.urn().to_owned(),
        payload: Payload::Text(Json::object([("type", Json::text(kind))]).written()),
    }
}

#[cfg(test)]
mod tests {
    use std::net::TcpListener;

    use rustls::{
        ServerConfig, ServerConnection, StreamOwned,
        pki_types::{CertificateDer, PrivateKeyDer, PrivatePkcs8KeyDer},
    };

    use super::*;

    const CLOSED_WITHIN: Duration = Duration::from_millis(250);

    const IDLE_FOR: Duration = Duration::from_millis(300);

    const DEADLINE: Duration = Duration::from_millis(400);

    const GIVEN_UP_WITHIN: Duration = Duration::from_millis(1500);

    const TRICKLED_EVERY: Duration = Duration::from_millis(100);

    const A_HANDSHAKE_RECORD_OF_SIXTEEN_KIB: [u8; 5] = [0x16, 0x03, 0x03, 0x40, 0x00];

    fn a_peer(answer: impl FnOnce(TcpStream) + Send + 'static) -> SocketAddr {
        let listener = TcpListener::bind("127.0.0.1:0").expect("a loopback listener");
        let at = listener.local_addr().expect("the peer's address");

        thread::spawn(move || {
            if let Ok((stream, _)) = listener.accept() {
                answer(stream);
            }
        });
        at
    }

    fn given_up(at: SocketAddr) -> (Duration, Result<Link>) {
        let since = Instant::now();
        let connected = Link::connect_within(at, DEADLINE);

        (since.elapsed(), connected)
    }

    fn server_config() -> Arc<ServerConfig> {
        let certified = rcgen::generate_simple_self_signed(vec!["fake-cast.local".to_owned()])
            .expect("a certificate");
        let chain = vec![CertificateDer::from(certified.cert.der().to_vec())];
        let key = PrivateKeyDer::Pkcs8(PrivatePkcs8KeyDer::from(
            certified.signing_key.serialize_der(),
        ));

        Arc::new(
            ServerConfig::builder_with_provider(Arc::new(crate::tls::ring_provider()))
                .with_safe_default_protocol_versions()
                .expect("TLS versions")
                .with_no_client_auth()
                .with_single_cert(chain, key)
                .expect("a server config"),
        )
    }

    fn a_receiver(
        answer: impl FnOnce(StreamOwned<ServerConnection, TcpStream>) + Send + 'static,
    ) -> SocketAddr {
        let config = server_config();

        a_peer(move |stream| {
            let connection = ServerConnection::new(config).expect("a TLS connection");
            let mut tls = StreamOwned::new(connection, stream);

            while tls.conn.is_handshaking() {
                if tls.conn.complete_io(&mut tls.sock).is_err() {
                    return;
                }
            }

            answer(tls);
        })
    }

    fn dead_within(link: &Link, within: Duration) -> bool {
        let by = Instant::now() + within;

        while Instant::now() < by {
            if !link.is_alive() {
                return true;
            }

            thread::sleep(Duration::from_millis(5));
        }
        false
    }

    #[test]
    fn a_link_dropped_closes_its_connection_at_once_though_nothing_was_said() {
        let (closed, closing) = bounded::<Instant>(1);
        let at = a_receiver(move |mut tls| {
            let mut buffer = [0; 4096];

            while let Ok(read) = tls.read(&mut buffer) {
                if read == 0 {
                    break;
                }
            }

            let _ = closed.send(Instant::now());
        });

        let link = Link::connect(at).expect("a link");

        thread::sleep(IDLE_FOR);

        let dropped = Instant::now();

        drop(link);

        let closed_at = closing
            .recv_timeout(CLOSED_WITHIN)
            .expect("the connection closed");

        assert!(closed_at.duration_since(dropped) < CLOSED_WITHIN);
    }

    #[test]
    fn a_link_whose_receiver_hangs_up_is_dead_at_once_and_an_ask_is_closed() {
        let (hang_up, hung_up) = bounded::<()>(0);
        let at = a_receiver(move |tls| {
            let _ = hung_up.recv();

            drop(tls);
        });

        let link = Link::connect(at).expect("a link");

        thread::sleep(IDLE_FOR);

        assert!(link.is_alive());

        let hung_up_at = Instant::now();

        drop(hang_up);

        assert!(
            dead_within(&link, CLOSED_WITHIN),
            "{:?}",
            hung_up_at.elapsed()
        );

        let asked = link.ask(
            Namespace::Receiver,
            RECEIVER,
            Asked::Status,
            Json::object([]),
            ANSWERED_WITHIN,
        );

        assert!(matches!(asked, Err(Error::Closed { .. })));
    }

    #[test]
    fn a_peer_trickling_its_handshake_a_byte_at_a_time_is_given_up_within_the_deadline() {
        let at = a_peer(|mut stream| {
            let _ = stream.write_all(&A_HANDSHAKE_RECORD_OF_SIXTEEN_KIB);

            for _ in 0..50 {
                thread::sleep(TRICKLED_EVERY);

                if stream.write_all(&[0]).is_err() {
                    return;
                }
            }
        });

        let (took, connected) = given_up(at);

        assert!(took < GIVEN_UP_WITHIN, "took {took:?}");
        assert!(matches!(
            connected,
            Err(Error::Link {
                op: LinkOp::Handshake,
                ..
            })
        ));
    }

    #[test]
    fn a_peer_that_says_nothing_is_given_up_within_the_deadline() {
        let (hold, held) = bounded::<()>(0);
        let at = a_peer(move |stream| {
            let _ = held.recv();

            drop(stream);
        });

        let (took, connected) = given_up(at);

        drop(hold);

        assert!(took >= DEADLINE, "took {took:?}");
        assert!(took < GIVEN_UP_WITHIN, "took {took:?}");
        assert!(matches!(
            connected,
            Err(Error::Link {
                op: LinkOp::Handshake,
                ..
            })
        ));
    }
}
