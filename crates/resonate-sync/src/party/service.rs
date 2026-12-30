use std::{
    collections::VecDeque,
    hash::{DefaultHasher, Hash, Hasher},
    net::SocketAddr,
    sync::Arc,
    thread::{self, JoinHandle},
    time::Duration,
};

use parking_lot::{Mutex, RwLock};
use quinn::{ClientConfig, Endpoint};
use tokio::{
    runtime,
    sync::mpsc,
    task,
    time::{Instant, interval, sleep, timeout},
};

use crate::{
    DeviceId, Error, Result, SpaceId, Token,
    fresh::wall_seconds,
    key::random_bytes,
    party::{
        clock::ServerClock,
        key::{PartyKey, PartyKeys},
        punch::{PunchHeard, Punches, dialled_toward},
        said::{
            LARGEST_SAID_OPENED, LINES_TOLD_AT_MOST, LONGEST_NAME, PartyChat, PartyHolding,
            PartyLine, PartyNow, PartyPunch, PartySaid, PartyServing, PartySong, PartySource,
        },
        stream::{PartyServed, PartyStreams, Streaming},
        time::{PartyApart, PartyTimed, UtcClock},
        utc::keep_utc,
    },
    quic::{to_the_server, trusted_roots},
    seal::{opened, sealed},
    service::{RELAYED_DATAGRAMS_QUEUED_AT_MOST, dialled_server, within},
    web::{Incoming, Outgoing, connect, to_the_web, web_address},
    wire::{FromServer, PROTOCOL_VERSION, Refusal, ToServer},
};

const PINGS_EVERY: Duration = Duration::from_secs(1);

const PINGS_PLAYING_EVERY: Duration = Duration::from_secs(10);

const PINGS_PAUSED_EVERY: Duration = Duration::from_secs(30);

const PINGS_TO_SETTLE: u32 = 5;

const FIRST_RETRY: Duration = Duration::from_secs(1);

const LAST_RETRY: Duration = Duration::from_secs(15);

const HOST_NAME_FOR_NO_NAME: &str = "";

const WANTS_KEPT_AT_MOST: usize = 32;

const WANTS_KEPT_FROM_ONE_GUEST_AT_MOST: usize = 16;

const SAID_WHILE_AWAY_AT_MOST: usize = 16;

const PEOPLE_TOLD_AT_MOST_EVERY: Duration = Duration::from_secs(3);

const CLOSES_BEFORE_WELCOME_FOR_TOO_OLD: u32 = 3;

const NO_ROOM_ANSWERS_BEFORE_NO_SUCH_PARTY: u32 = 3;

const WHAT_WAS_READ_IS_LOOKED_THROUGH_WITHIN: Duration = Duration::from_secs(1);

pub const CHAT_KEPT_AT_MOST: usize = 200;

const CHAT_OWED_AT_MOST: usize = 256;

pub const CHAT_TOLD_AT_MOST_EVERY: Duration = Duration::from_secs(1);

pub const LINES_A_PERSON_SAYS_AT_MOST: usize = 8;

pub const LINES_COUNTED_OVER: Duration = Duration::from_secs(10);

pub const HANDED_OVER_WITHIN: Duration = Duration::from_secs(10);

pub const TIME_TOLD_EVERY: Duration = Duration::from_secs(10);

pub const SERVED_ON_UNTIL_UNASKED_FOR: Duration = Duration::from_secs(10);

const SILENCE_LOOKED_AT_EVERY: Duration = Duration::from_secs(1);

pub struct PartySettings {
    pub server: String,
    pub trusted: Option<std::path::PathBuf>,
    pub name: String,
    pub now_nanos: Arc<dyn Fn() -> u64 + Send + Sync>,
    pub time_server: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PartyReach {
    Connecting,
    Here,
    Reconnecting,
    Ended,
    NoSuchParty,
    TurnedAway,
    ServerTooOld,
    HandedOver,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PartyHanding {
    To(DeviceId),
    NotTaken(DeviceId),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PartyPerson {
    pub member: DeviceId,
    pub name: String,
    pub host: bool,
    pub me: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PartyWantingASong {
    pub from: DeviceId,
    pub song: PartySong,
}

const REQUEST_ID_BYTES: usize = 32;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RequestId {
    from: DeviceId,
    row: u64,
    digest: u64,
}

impl RequestId {
    pub fn to_bytes(self) -> [u8; REQUEST_ID_BYTES] {
        let mut bytes = [0; REQUEST_ID_BYTES];

        bytes[..16].copy_from_slice(&self.from.0);
        bytes[16..24].copy_from_slice(&self.row.to_be_bytes());
        bytes[24..].copy_from_slice(&self.digest.to_be_bytes());
        bytes
    }

    pub fn from_bytes(bytes: &[u8]) -> Option<Self> {
        let bytes: &[u8; REQUEST_ID_BYTES] = bytes.try_into().ok()?;
        let (from, rest) = bytes.split_first_chunk::<16>()?;
        let (row, digest) = rest.split_first_chunk::<8>()?;
        Some(Self {
            from: DeviceId(*from),
            row: u64::from_be_bytes(*row),
            digest: u64::from_be_bytes(digest.try_into().ok()?),
        })
    }
}

impl PartyWantingASong {
    pub fn id(&self) -> RequestId {
        let mut hasher = DefaultHasher::new();
        let recording = &self.song.recording;

        recording.title.hash(&mut hasher);
        recording.artist.hash(&mut hasher);
        recording.album.hash(&mut hasher);
        self.song.isrc.hash(&mut hasher);

        RequestId {
            from: self.from,
            row: self.song.row,
            digest: hasher.finish(),
        }
    }
}

#[derive(Clone, Debug)]
pub struct PartyShown {
    pub hosting: bool,
    pub code: String,
    pub link: String,
    pub page: Option<String>,
    pub me: DeviceId,
    pub reach: PartyReach,
    pub people: Vec<PartyPerson>,
    pub now: Option<PartyNow>,
    pub asked_for: Vec<PartyWantingASong>,
    pub round_trip: Option<Duration>,
    pub chat: Vec<PartyLine>,
    pub handing: Option<PartyHanding>,
    pub apart: Option<PartyApart>,
}

fn kept_line(shown: &mut PartyShown, line: PartyLine) -> bool {
    if shown.chat.iter().any(|kept| kept.id == line.id) {
        return false;
    }

    if shown.chat.len() == CHAT_KEPT_AT_MOST {
        shown.chat.remove(0);
    }

    shown.chat.push(line);

    true
}

#[derive(Default)]
struct ChatPacing {
    said: Vec<(DeviceId, VecDeque<Instant>)>,
}

impl ChatPacing {
    fn may_say(&mut self, member: DeviceId, now: Instant) -> bool {
        self.said.retain(|(_, times)| {
            times
                .back()
                .is_some_and(|last| now.saturating_duration_since(*last) < LINES_COUNTED_OVER)
        });

        let at = match self.said.iter().position(|(said, _)| *said == member) {
            Some(at) => at,

            None => {
                self.said.push((member, VecDeque::new()));
                self.said.len() - 1
            }
        };
        let times = &mut self.said[at].1;

        while times
            .front()
            .is_some_and(|first| now.saturating_duration_since(*first) >= LINES_COUNTED_OVER)
        {
            times.pop_front();
        }

        if times.len() >= LINES_A_PERSON_SAYS_AT_MOST {
            return false;
        }

        times.push_back(now);

        true
    }
}

#[derive(Default)]
struct ChatTold {
    owed: VecDeque<PartyLine>,
    last: Option<Instant>,
}

impl ChatTold {
    fn owe(&mut self, line: PartyLine) {
        if self.owed.len() == CHAT_OWED_AT_MOST {
            self.owed.pop_front();
        }

        self.owed.push_back(line);
    }

    fn due(&self, now: Instant) -> Option<Vec<PartyLine>> {
        if self.owed.is_empty() {
            return None;
        }

        if self
            .last
            .is_some_and(|last| now.saturating_duration_since(last) < CHAT_TOLD_AT_MOST_EVERY)
        {
            return None;
        }

        Some(self.owed.iter().take(LINES_TOLD_AT_MOST).cloned().collect())
    }

    fn told(&mut self, count: usize, now: Instant) {
        self.owed.drain(..count.min(self.owed.len()));
        self.last = Some(now);
    }
}

#[derive(Clone)]
pub(crate) enum Asked {
    Now(PartyNow),
    Ask(PartySong),
    Kick(DeviceId),
    TakeAsk(PartyWantingASong),
    Named(String),
    Chat(PartyChat),
    HandOver(DeviceId),
    WouldStream,
    Punch {
        to: DeviceId,
        public: Option<SocketAddr>,
    },
    Holding(Vec<u64>),
    WhoServes(u64),
    Leave,
}

struct Brokered {
    needing: DeviceId,
    serving: DeviceId,
    ticket: Token,
}

pub struct Party {
    asked: mpsc::UnboundedSender<Asked>,
    shown: Arc<RwLock<PartyShown>>,
    clock: Arc<RwLock<ServerClock>>,
    claimed: Mutex<Vec<PartyWantingASong>>,
    streaming: Arc<Streaming>,
    thread: Option<JoinHandle<()>>,
}

fn may_wait(asked_for: &[PartyWantingASong], from: DeviceId) -> bool {
    let waiting_from_them = asked_for
        .iter()
        .filter(|waiting| waiting.from == from)
        .count();

    asked_for.len() < WANTS_KEPT_AT_MOST && waiting_from_them < WANTS_KEPT_FROM_ONE_GUEST_AT_MOST
}

fn taking_ask(shown: &RwLock<PartyShown>, request: &PartyWantingASong) {
    let mut shown = shown.write();

    if let Some(at) = shown.asked_for.iter().position(|asked| asked == request) {
        shown.asked_for.remove(at);
    }
}

pub struct RequestClaim<'a> {
    party: &'a Party,
    request: PartyWantingASong,
}

impl Drop for RequestClaim<'_> {
    fn drop(&mut self) {
        self.party
            .claimed
            .lock()
            .retain(|claimed| *claimed != self.request);
    }
}

impl Party {
    pub fn host(settings: PartySettings) -> Result<Self> {
        let proves_the_host = Token(random_bytes()?);
        let key = PartyKey::hosted_by(&proves_the_host)?;

        Self::begin(settings, key, Some(proves_the_host))
    }

    pub fn join(settings: PartySettings, code: &str) -> Result<Self> {
        let key = PartyKey::from_code(code)?;

        Self::begin(settings, key, None)
    }

    fn begin(settings: PartySettings, key: PartyKey, host: Option<Token>) -> Result<Self> {
        let me = DeviceId::minted()?;
        let hosted_elsewhere =
            (settings.server != crate::HOSTED_SERVER).then(|| settings.server.clone());

        let shown = Arc::new(RwLock::new(PartyShown {
            hosting: host.is_some(),
            code: key.code(),
            link: key.link(hosted_elsewhere.as_deref()),
            page: key.web_link(hosted_elsewhere.as_deref()),
            me,
            reach: PartyReach::Connecting,
            people: Vec::new(),
            now: None,
            asked_for: Vec::new(),
            round_trip: None,
            chat: Vec::new(),
            handing: None,
            apart: None,
        }));
        let clock = Arc::new(RwLock::new(ServerClock::default()));
        let (asked, hearing) = mpsc::unbounded_channel();
        let roots = trusted_roots(settings.trusted.as_deref())?;
        let streaming = Arc::new(Streaming::new(asked.clone(), host.is_some()));

        let running = Running {
            keys: key.keys()?,
            me,
            seat: Token(random_bytes()?),
            host,
            name: settings.name,
            server: settings.server,
            to_web: to_the_web(roots.clone())?,
            to_server: to_the_server(roots)?,
            endpoint: None,
            now_nanos: settings.now_nanos,
            shown: Arc::clone(&shown),
            clock: Arc::clone(&clock),
            names: Vec::new(),
            members: Vec::new(),
            host_id: None,
            told: None,
            waiting: VecDeque::new(),
            closes_before_welcome: 0,
            no_room_answers: 0,
            people_told: PeopleTold::default(),
            lines_minted: u64::from_be_bytes(random_bytes()?),
            chat_told: ChatTold::default(),
            pacing: ChatPacing::default(),
            handed: None,
            handed_on: None,
            left_behind: None,
            time_server: settings.time_server,
            utc: Arc::new(RwLock::new(UtcClock::default())),
            hosts_time: None,
            time_told: None,
            streaming: Arc::clone(&streaming),
            candidates: None,
            relayed_out: None,
            punches: Punches::new(),
            forwarded: Punches::new(),
            held_by: Vec::new(),
            brokered: Vec::new(),
            brokering_paced: ChatPacing::default(),
            holding: Vec::new(),
            holding_told: None,
        };
        let thread = thread::Builder::new()
            .name("resonate-party".to_owned())
            .spawn(move || {
                let built = runtime::Builder::new_current_thread().enable_all().build();
                match built {
                    Ok(runtime) => runtime.block_on(running.run(hearing)),
                    Err(error) => tracing::error!(%error, "a party could not start"),
                }
            })
            .map_err(Error::Thread)?;

        Ok(Self {
            asked,
            shown,
            clock,
            claimed: Mutex::new(Vec::new()),
            streaming,
            thread: Some(thread),
        })
    }

    pub fn streams(&self) -> PartyStreams {
        PartyStreams::of(Arc::clone(&self.streaming))
    }

    pub fn stream_through_the_relay_alone(&self) {
        self.streaming.through_the_relay_alone();
    }

    pub fn learn_the_public_address_from(&self, stun: Option<String>) {
        self.streaming.learn_the_public_address_from(stun);
    }

    pub fn offer_the_public_address_alone(&self) {
        self.streaming.offer_the_public_address_alone();
    }

    pub fn as_a_build_before_guests_served(&self) {
        self.streaming.as_a_build_before_guests_served();
    }

    pub(crate) fn serve(&self, rows: Vec<(u64, Arc<dyn PartyServed>)>, window: Vec<u64>) {
        let held: Vec<u64> = rows.iter().map(|(row, _)| *row).collect();

        self.streaming.serve(rows, window);

        if !self.streaming.is_hosting() {
            let _ = self.asked.send(Asked::Holding(held));
        }
    }

    pub fn shown(&self) -> PartyShown {
        self.shown.read().clone()
    }

    pub fn to_server(&self, here: u64) -> Option<u64> {
        self.clock.read().to_server(here)
    }

    pub fn from_server(&self, there: u64) -> Option<u64> {
        self.clock.read().from_server(there)
    }

    pub fn tell(&self, now: PartyNow) {
        let _ = self.asked.send(Asked::Now(now));
    }

    pub fn ask_for(&self, song: PartySong) {
        let _ = self.asked.send(Asked::Ask(song));
    }

    pub fn claim_a_request(&self, request: &PartyWantingASong) -> Option<RequestClaim<'_>> {
        let mut claimed = self.claimed.lock();

        if claimed.contains(request) {
            return None;
        }

        claimed.push(request.clone());

        Some(RequestClaim {
            party: self,
            request: request.clone(),
        })
    }

    pub fn take_a_request(&self, request: PartyWantingASong) {
        taking_ask(&self.shown, &request);

        let _ = self.asked.send(Asked::TakeAsk(request));
    }

    pub fn turn_out(&self, member: DeviceId) {
        let _ = self.asked.send(Asked::Kick(member));
    }

    pub fn named(&self, name: String) {
        let _ = self.asked.send(Asked::Named(name));
    }

    pub fn say(&self, chat: PartyChat) {
        let _ = self.asked.send(Asked::Chat(chat));
    }

    pub fn hand_over(&self, member: DeviceId) {
        let _ = self.asked.send(Asked::HandOver(member));
    }

    pub fn leave(&mut self) {
        let _ = self.asked.send(Asked::Leave);

        self.streaming.stop();

        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

impl Drop for Party {
    fn drop(&mut self) {
        self.leave();
    }
}

struct Running {
    keys: PartyKeys,
    me: DeviceId,
    seat: Token,
    host: Option<Token>,
    name: String,
    server: String,
    to_web: Arc<rustls::ClientConfig>,
    to_server: ClientConfig,
    endpoint: Option<Endpoint>,
    now_nanos: Arc<dyn Fn() -> u64 + Send + Sync>,
    shown: Arc<RwLock<PartyShown>>,
    clock: Arc<RwLock<ServerClock>>,
    names: Vec<(DeviceId, String)>,
    members: Vec<DeviceId>,
    host_id: Option<DeviceId>,
    told: Option<PartyNow>,
    waiting: VecDeque<Asked>,
    closes_before_welcome: u32,
    no_room_answers: u32,
    people_told: PeopleTold,
    lines_minted: u64,
    chat_told: ChatTold,
    pacing: ChatPacing,
    handed: Option<(DeviceId, Instant)>,
    handed_on: Option<DeviceId>,
    left_behind: Option<LeftBehind>,
    time_server: Option<String>,
    utc: Arc<RwLock<UtcClock>>,
    hosts_time: Option<PartyTimed>,
    time_told: Option<Instant>,
    streaming: Arc<Streaming>,
    candidates: Option<Vec<SocketAddr>>,
    relayed_out: Option<mpsc::Receiver<Vec<u8>>>,
    punches: Punches,
    forwarded: Punches,
    held_by: Vec<(DeviceId, PartyHolding)>,
    brokered: Vec<Brokered>,
    brokering_paced: ChatPacing,
    holding: Vec<u64>,
    holding_told: Option<(DeviceId, PartyHolding)>,
}

#[derive(Default)]
struct PeopleTold {
    last: Option<(Instant, Vec<(DeviceId, String)>)>,
    owed: bool,
}

impl PeopleTold {
    fn due_to_tell(&mut self, names: &[(DeviceId, String)], now: Instant) -> bool {
        match &self.last {
            Some((_, told)) if told == names => {
                self.owed = false;
                return false;
            }

            Some((at, _)) if now.saturating_duration_since(*at) < PEOPLE_TOLD_AT_MOST_EVERY => {
                self.owed = true;
                return false;
            }

            _ => {}
        }

        self.last = Some((now, names.to_vec()));
        self.owed = false;
        true
    }
}

async fn ended_in_what_was_read(frames: &mut mpsc::UnboundedReceiver<Vec<u8>>) -> bool {
    let looked_through = async {
        while let Some(frame) = frames.recv().await {
            if matches!(FromServer::decoded(&frame), Ok(FromServer::RoomEnded)) {
                return true;
            }
        }
        false
    };

    timeout(WHAT_WAS_READ_IS_LOOKED_THROUGH_WITHIN, looked_through)
        .await
        .unwrap_or(false)
}

struct LeftBehind {
    send: Outgoing,
    reading: task::JoinHandle<()>,
    _unread: mpsc::UnboundedReceiver<Vec<u8>>,
}

impl LeftBehind {
    async fn finish(mut self) {
        self.reading.abort();
        self.send.finish().await;
    }
}

impl Drop for LeftBehind {
    fn drop(&mut self) {
        self.reading.abort();
    }
}

enum Ended {
    Lost,
    Over(PartyReach),
    Left,
    TakingOver,
}

impl Running {
    async fn run(mut self, mut hearing: mpsc::UnboundedReceiver<Asked>) {
        let mut retry = FIRST_RETRY;

        let utc_task = self.time_server.clone().map(|server| {
            tokio::spawn(keep_utc(
                server,
                Arc::clone(&self.now_nanos),
                Arc::clone(&self.utc),
            ))
        });

        if let Err(error) = self.streaming.opened(&self.keys.peer_seed) {
            tracing::debug!(%error, "a party's songs cannot pass between its seats");
        }

        loop {
            let began = Instant::now();

            match self.session(&mut hearing).await {
                Ok(Ended::Left) => {
                    if let Some(task) = utc_task {
                        task.abort();
                    }

                    return;
                }

                Ok(Ended::Over(reach)) => {
                    if let Some(task) = utc_task {
                        task.abort();
                    }

                    self.streaming.end();
                    self.shown.write().reach = reach;
                    self.wait_until_left(&mut hearing).await;
                    return;
                }

                Ok(Ended::TakingOver) => {
                    self.shown.write().reach = PartyReach::Connecting;
                    retry = FIRST_RETRY;
                    continue;
                }

                Ok(Ended::Lost) => {}
                Err(error) => tracing::debug!(%error, "a party lost its server"),
            }

            self.shown.write().reach = PartyReach::Reconnecting;

            if began.elapsed() > LAST_RETRY {
                retry = FIRST_RETRY;
            }

            let until = sleep(retry);

            tokio::pin!(until);

            loop {
                tokio::select! {
                    () = &mut until => break,
                    asked = hearing.recv() => {
                        match asked {
                            None | Some(Asked::Leave) => return,
                            Some(asked) => self.remember(asked),
                        }
                    }
                }
            }

            retry = (retry * 2).min(LAST_RETRY);
        }
    }

    async fn wait_until_left(&self, hearing: &mut mpsc::UnboundedReceiver<Asked>) {
        while let Some(asked) = hearing.recv().await {
            if matches!(asked, Asked::Leave) {
                return;
            }
        }
    }

    fn remember(&mut self, asked: Asked) {
        match asked {
            Asked::Now(now) => self.told = Some(now),
            Asked::Named(name) => self.name = name,
            Asked::TakeAsk(request) => self.take_ask(&request),
            Asked::Chat(chat) if self.host.is_some() => self.hosted_line(self.me, chat),
            Asked::Ask(_) | Asked::Kick(_) | Asked::Chat(_) => self.keep_for_the_welcome(asked),
            Asked::Holding(rows) => self.holding = rows,
            Asked::HandOver(_)
            | Asked::WouldStream
            | Asked::Punch { .. }
            | Asked::WhoServes(_)
            | Asked::Leave => {}
        }
    }

    fn hosted_line(&mut self, from: DeviceId, chat: PartyChat) {
        self.lines_minted = self.lines_minted.wrapping_add(1);

        let named = if from == self.me {
            self.name.as_str()
        } else {
            self.names
                .iter()
                .find(|(named, _)| *named == from)
                .map_or(HOST_NAME_FOR_NO_NAME, |(_, name)| name.as_str())
        };
        let line = PartyLine {
            id: self.lines_minted,
            from,
            name: named[..named.floor_char_boundary(LONGEST_NAME)].to_owned(),
            chat,
        };

        kept_line(&mut self.shown.write(), line.clone());
        self.chat_told.owe(line);
    }

    async fn tell_the_chat(&mut self, send: &mut Outgoing) -> Result<()> {
        let now = Instant::now();
        let Some(lines) = self.chat_told.due(now) else {
            return Ok(());
        };

        self.say(send, None, &PartySaid::Chatted(lines.clone()))
            .await?;
        self.chat_told.told(lines.len(), now);

        Ok(())
    }

    async fn tell_the_chat_so_far(&self, send: &mut Outgoing, member: DeviceId) -> Result<()> {
        let lines: Vec<PartyLine> = {
            let shown = self.shown.read();
            let from = shown.chat.len().saturating_sub(LINES_TOLD_AT_MOST);
            shown.chat[from..].to_vec()
        };

        if lines.is_empty() {
            return Ok(());
        }

        self.say(send, Some(member), &PartySaid::Chatted(lines))
            .await
    }

    fn keep_for_the_welcome(&mut self, asked: Asked) {
        if self.waiting.len() == SAID_WHILE_AWAY_AT_MOST {
            self.waiting.pop_front();
        }

        self.waiting.push_back(asked);
    }

    fn take_ask(&self, request: &PartyWantingASong) {
        taking_ask(&self.shown, request);
    }

    async fn send_what_waited(&mut self, send: &mut Outgoing) -> Result<()> {
        while let Some(asked) = self.waiting.pop_front() {
            if let Err(error) = self.asked(asked.clone(), send).await {
                self.waiting.push_front(asked);
                return Err(error);
            }
        }

        Ok(())
    }

    async fn reached(&mut self) -> Result<(Outgoing, Incoming)> {
        if let Some(web) = web_address(&self.server) {
            return within(connect(&web, &self.to_web)).await;
        }

        if self.endpoint.is_none() {
            let any = std::net::SocketAddr::from(([0, 0, 0, 0], 0));

            self.endpoint = Some(Endpoint::client(any).map_err(Error::QuicEndpoint)?);
        }

        let Some(endpoint) = self.endpoint.as_ref() else {
            return Err(Error::SharedStopped);
        };
        let (connection, _) = dialled_server(endpoint, &self.to_server, &self.server).await?;
        let (send, recv) = within(async {
            connection
                .open_bi()
                .await
                .map_err(|source| Error::Connection(Box::new(source)))
        })
        .await?;

        Ok((Outgoing::Quic(send), Incoming::Quic(recv)))
    }

    fn room(&self) -> SpaceId {
        self.keys.room
    }

    async fn say(&self, send: &mut Outgoing, to: Option<DeviceId>, said: &PartySaid) -> Result<()> {
        let sealed = sealed(&self.keys.sealer, self.room(), &said.encoded())?;

        send.send(&ToServer::RoomSay { to, sealed }.encoded()).await
    }

    fn publish_people(&self) {
        let people = self
            .members
            .iter()
            .map(|member| PartyPerson {
                member: *member,
                name: self
                    .names
                    .iter()
                    .find(|(named, _)| named == member)
                    .map_or(HOST_NAME_FOR_NO_NAME, |(_, name)| name.as_str())
                    .to_owned(),
                host: self.host_id == Some(*member),
                me: *member == self.me,
            })
            .collect();

        self.shown.write().people = people;
        self.admit_to_the_relay();
    }

    fn admit_to_the_relay(&self) {
        if self.host.is_some() {
            self.streaming.admit(
                self.members
                    .iter()
                    .copied()
                    .filter(|member| *member != self.me),
            );
        } else {
            self.streaming
                .admit(self.host_id.into_iter().chain(self.streaming.paired()));
        }
    }

    async fn candidates_here(&mut self) -> Vec<SocketAddr> {
        if let Some(candidates) = &self.candidates {
            return candidates.clone();
        }

        let candidates = self.streaming.candidates(&self.server).await;

        self.candidates = Some(candidates.clone());
        candidates
    }

    async fn ask_to_stream(&self, send: &mut Outgoing) -> Result<()> {
        if self.host.is_some() || !self.streaming.wants_to_stream() {
            return Ok(());
        }

        let Some(host) = self.host_id else {
            return Ok(());
        };

        self.say(send, Some(host), &PartySaid::WouldStream).await
    }

    async fn serve_a_guest(&mut self, send: &mut Outgoing, member: DeviceId) -> Result<()> {
        if !self.members.contains(&member) || member == self.me {
            return Ok(());
        }

        let ticket = self.streaming.ticket_for(member)?;
        let serving = PartyServing {
            ticket,
            candidates: self.candidates_here().await,
            relayed: self.streaming.is_relayed_here(),
        };

        self.say(send, Some(member), &PartySaid::Serving(serving))
            .await
    }

    async fn punch(
        &mut self,
        send: &mut Outgoing,
        to: DeviceId,
        public: Option<SocketAddr>,
    ) -> Result<()> {
        let toward = if self.host.is_some() {
            to != self.me && self.members.contains(&to)
        } else {
            self.host_id == Some(to) || self.members.contains(&to) && self.paired_with(to)
        };

        if !toward {
            return Ok(());
        }

        let mut addresses: Vec<SocketAddr> = public.into_iter().collect();

        addresses.extend(self.candidates_here().await);

        let addresses = dialled_toward(addresses);

        if addresses.is_empty() {
            return Ok(());
        }

        let punch = PartyPunch {
            from: self.me,
            to,
            sealed_at: wall_seconds(),
            addresses,
        };

        self.say(send, Some(to), &PartySaid::Punch(punch)).await
    }

    fn paired_with(&self, member: DeviceId) -> bool {
        self.streaming.serves(member) || self.streaming.fetches_from(member)
    }

    fn punched(&mut self, from: DeviceId, punch: PartyPunch, sealed: &[u8]) {
        let hosting = self.host.is_some();

        if hosting && (from == self.me || !self.members.contains(&from)) {
            return;
        }

        let forwarded = !hosting
            && self.host_id == Some(from)
            && punch.from != from
            && self.members.contains(&punch.from)
            && self.paired_with(punch.from);
        let sender = if forwarded { punch.from } else { from };
        let dialling = !hosting && self.streaming.dialling(sender);

        let answering = hosting || forwarded && self.streaming.serves(sender);
        let heard = PunchHeard {
            from: sender,
            me: self.me,
            sealed,
        };
        let addresses = match self.punches.heard(punch, &heard, wall_seconds()) {
            Ok(addresses) => addresses,

            Err(unpunched) => {
                tracing::debug!(%unpunched, "a party's punch was not acted on");
                return;
            }
        };

        if dialling {
            self.streaming
                .punched_by_the_one_dialled(sender, &addresses);
        }

        if !answering {
            return;
        }
        match self.punches.may_answer(sender, std::time::Instant::now()) {
            Ok(()) => self.streaming.punched_by_a_guest(sender, addresses),
            Err(unpunched) => tracing::debug!(%unpunched, "a party's punch was not answered"),
        }
    }

    async fn forward_a_punch(
        &mut self,
        send: &mut Outgoing,
        from: DeviceId,
        punch: &PartyPunch,
        sealed: &[u8],
    ) -> Result<()> {
        let brokered = self.brokered.iter().any(|pair| {
            (pair.needing, pair.serving) == (from, punch.to)
                || (pair.serving, pair.needing) == (from, punch.to)
        });
        let present = |member: DeviceId| member != self.me && self.members.contains(&member);

        if punch.from != from || !present(from) || !present(punch.to) || !brokered {
            return Ok(());
        }

        if let Err(unpunched) = self.forwarded.may_answer(from, std::time::Instant::now()) {
            tracing::debug!(%unpunched, "a punch between two guests was not passed on");
            return Ok(());
        }

        let forwarded = ToServer::RoomSay {
            to: Some(punch.to),
            sealed: sealed.to_vec(),
        };

        send.send(&forwarded.encoded()).await
    }

    fn held_by_a_guest(&mut self, from: DeviceId, holding: PartyHolding) {
        if self.streaming.before_guests_served() || from == self.me || !self.members.contains(&from)
        {
            return;
        }

        self.held_by.retain(|(member, _)| *member != from);

        if !holding.rows.is_empty() {
            self.held_by.push((from, holding));
        }
    }

    fn brokered_ticket(&mut self, needing: DeviceId, serving: DeviceId) -> Result<Token> {
        if let Some(pair) = self
            .brokered
            .iter()
            .find(|pair| pair.needing == needing && pair.serving == serving)
        {
            return Ok(pair.ticket.clone());
        }

        let ticket = Token(random_bytes()?);

        self.brokered.push(Brokered {
            needing,
            serving,
            ticket: ticket.clone(),
        });
        Ok(ticket)
    }

    fn holder_of(&self, needing: DeviceId, row: u64) -> Option<(DeviceId, PartyHolding)> {
        if self.streaming.reads_row(row) || !self.streaming.in_the_window(row) {
            return None;
        }

        self.held_by
            .iter()
            .find(|(member, holding)| {
                *member != needing
                    && *member != self.me
                    && self.members.contains(member)
                    && holding.rows.contains(&row)
            })
            .cloned()
    }

    async fn broker(&mut self, send: &mut Outgoing, needing: DeviceId, row: u64) -> Result<()> {
        if self.streaming.before_guests_served()
            || needing == self.me
            || !self.members.contains(&needing)
        {
            return Ok(());
        }

        let holder = self
            .holder_of(needing, row)
            .filter(|_| self.brokering_paced.may_say(needing, Instant::now()));
        let Some((serving, holding)) = holder else {
            return self
                .say(send, Some(needing), &PartySaid::ServedBy { row, by: None })
                .await;
        };
        let ticket = self.brokered_ticket(needing, serving)?;
        let vouched = PartySaid::Vouched {
            member: needing,
            ticket: ticket.clone(),
        };

        let by = PartySource {
            member: serving,
            serving: PartyServing {
                ticket,
                candidates: holding.candidates,
                relayed: holding.relayed,
            },
        };

        self.say(send, Some(serving), &vouched).await?;
        self.say(
            send,
            Some(needing),
            &PartySaid::ServedBy { row, by: Some(by) },
        )
        .await
    }

    fn told_who_serves(&self, row: u64, by: Option<PartySource>) {
        let by = by.filter(|by| {
            by.member != self.me
                && self.host_id != Some(by.member)
                && self.members.contains(&by.member)
        });

        self.streaming.told_who_serves(row, by);
        self.admit_to_the_relay();
    }

    fn vouched(&self, member: DeviceId, ticket: Token) {
        if self.streaming.before_guests_served()
            || member == self.me
            || !self.members.contains(&member)
        {
            return;
        }

        self.streaming.vouch(member, ticket);
        self.admit_to_the_relay();
    }

    async fn vouch_for_here(&self, send: &mut Outgoing) -> Result<()> {
        for (guest, ticket) in self.streaming.vouch_for_here() {
            if guest != self.me && self.members.contains(&guest) {
                let vouched = PartySaid::Vouched {
                    member: self.me,
                    ticket,
                };

                self.say(send, Some(guest), &vouched).await?;
            }
        }

        Ok(())
    }

    async fn tell_what_is_held(&mut self, send: &mut Outgoing) -> Result<()> {
        if self.host.is_some() || self.streaming.before_guests_served() {
            return Ok(());
        }

        let Some(host) = self.host_id else {
            return Ok(());
        };

        if self.holding.is_empty() && self.holding_told.is_none() {
            return Ok(());
        }

        let candidates = if self.holding.is_empty() {
            Vec::new()
        } else {
            self.candidates_here().await
        };
        let holding = PartyHolding {
            rows: self.holding.clone(),
            candidates,
            relayed: self.streaming.is_relayed_here(),
        };

        if self
            .holding_told
            .as_ref()
            .is_some_and(|(told_to, told)| *told_to == host && *told == holding)
        {
            return Ok(());
        }

        self.say(send, Some(host), &PartySaid::Holding(holding.clone()))
            .await?;
        self.holding_told = Some((host, holding));

        Ok(())
    }

    fn forget_the_member(&mut self, member: DeviceId) {
        self.held_by.retain(|(held, _)| *held != member);
        self.brokered
            .retain(|pair| pair.needing != member && pair.serving != member);

        if self.shown.read().handing != Some(PartyHanding::To(member)) {
            self.streaming.forget_member(member);
        }
    }

    fn relayed_from_here(&mut self) {
        let (out, carried) = mpsc::channel(RELAYED_DATAGRAMS_QUEUED_AT_MOST);

        self.streaming.relay_attached(out);
        self.relayed_out = Some(carried);
    }

    fn relay_let_go(&mut self) {
        self.relayed_out = None;
        self.streaming.relay_detached();
    }

    async fn tell_everyone_who_is_here(&mut self, send: &mut Outgoing) -> Result<()> {
        if self.host.is_none() || !self.people_told.due_to_tell(&self.names, Instant::now()) {
            return Ok(());
        }

        self.say(send, None, &PartySaid::People(self.names.clone()))
            .await
    }

    fn set_own_name(&mut self) {
        self.names.retain(|(member, _)| *member != self.me);
        self.names.push((self.me, self.name.clone()));
    }

    async fn session(&mut self, hearing: &mut mpsc::UnboundedReceiver<Asked>) -> Result<Ended> {
        let left_behind = self.left_behind.take();
        let (mut send, mut recv) = self.reached().await?;

        send.send(
            &ToServer::Room {
                version: PROTOCOL_VERSION,
                room: self.room(),
                token: self.keys.token.clone(),
                host: self.host.clone(),
                member: self.me,
                seat: Some(self.seat.clone()),
            }
            .encoded(),
        )
        .await?;

        let first = within(recv.read()).await;

        if let Some(left_behind) = left_behind {
            left_behind.finish().await;
        }

        match first?.as_deref().map(FromServer::decoded).transpose()? {
            Some(FromServer::RoomWelcome { members, host }) => {
                self.members = members;

                if !self.members.contains(&self.me) {
                    self.members.insert(0, self.me);
                }

                self.host_id = Some(host);
                self.closes_before_welcome = 0;
                self.no_room_answers = 0;
                self.forget_the_servers_clock();
                self.streaming.keep_members(&self.members);

                if self.host.is_some() {
                    let members = &self.members;

                    self.held_by.retain(|(member, _)| members.contains(member));
                    self.brokered.retain(|pair| {
                        members.contains(&pair.needing) && members.contains(&pair.serving)
                    });
                } else {
                    self.streaming.forget_the_serving();
                }

                self.holding_told = None;
            }

            Some(FromServer::Refused(Refusal::NoSuchRoom)) => {
                self.no_room_answers += 1;
                return Ok(
                    if self.no_room_answers >= NO_ROOM_ANSWERS_BEFORE_NO_SUCH_PARTY {
                        Ended::Over(PartyReach::NoSuchParty)
                    } else {
                        Ended::Lost
                    },
                );
            }

            Some(FromServer::Refused(Refusal::Token)) => {
                return Ok(Ended::Over(PartyReach::TurnedAway));
            }

            Some(FromServer::Refused(_)) => return Ok(Ended::Lost),
            Some(FromServer::RoomEnded) => return Ok(Ended::Over(PartyReach::Ended)),
            Some(_) => return Ok(Ended::Lost),

            None => {
                self.closes_before_welcome += 1;
                return Ok(
                    if self.closes_before_welcome >= CLOSES_BEFORE_WELCOME_FOR_TOO_OLD {
                        Ended::Over(PartyReach::ServerTooOld)
                    } else {
                        Ended::Lost
                    },
                );
            }
        }

        self.people_told = PeopleTold::default();
        self.set_own_name();
        self.shown.write().reach = PartyReach::Here;
        self.publish_people();

        if self.host.is_some() {
            self.tell_everyone_who_is_here(&mut send).await?;

            if let Some(told) = self.told.clone() {
                self.say(&mut send, None, &PartySaid::Now(told)).await?;
            }

            self.vouch_for_here(&mut send).await?;
        } else if let Some(host) = self.host_id {
            let hello = PartySaid::Hello {
                name: self.name.clone(),
            };

            self.say(&mut send, Some(host), &hello).await?;
        }

        self.send_what_waited(&mut send).await?;
        send.send(&ToServer::Relaying.encoded()).await?;
        self.ask_to_stream(&mut send).await?;
        self.tell_what_is_held(&mut send).await?;

        let mut pings = interval(PINGS_EVERY);
        let mut ping_count = 0_u32;
        let mut pinged_at = Instant::now() - PINGS_PAUSED_EVERY;
        let (frames_in, mut frames) = mpsc::unbounded_channel();
        let reading = tokio::spawn(async move {
            loop {
                match recv.read().await {
                    Ok(Some(frame)) => {
                        if frames_in.send(frame).is_err() {
                            return;
                        }
                    }

                    Ok(None) | Err(_) => return,
                }
            }
        });

        let ended = loop {
            tokio::select! {
                _ = pings.tick() => {
                    let playing = self.told.as_ref().is_some_and(|now| now.playing)
                        || self.shown.read().now.as_ref().is_some_and(|now| now.playing);
                    let ping_every = if ping_count < PINGS_TO_SETTLE {
                        PINGS_EVERY
                    } else if playing {
                        PINGS_PLAYING_EVERY
                    } else {
                        PINGS_PAUSED_EVERY
                    };
                    if pinged_at.elapsed() >= ping_every {
                        pinged_at = Instant::now();
                        ping_count = ping_count.saturating_add(1);
                        let nonce = (self.now_nanos)();
                        if send.send(&ToServer::RoomPing { nonce }.encoded()).await.is_err() {
                            break Ended::Lost;
                        }
                    }
                    if self.people_told.owed
                        && self.tell_everyone_who_is_here(&mut send).await.is_err()
                    {
                        break Ended::Lost;
                    }
                    if self.host.is_some() && self.tell_the_chat(&mut send).await.is_err() {
                        break Ended::Lost;
                    }
                    if self.host.is_some() && self.tell_the_time(&mut send, None).await.is_err() {
                        break Ended::Lost;
                    }
                    self.weigh_the_time();
                    self.give_up_on_a_handing_untaken();
                }
                frame = frames.recv() => {
                    let Some(frame) = frame else {
                        break Ended::Lost;
                    };
                    match self.heard(&frame, &mut send).await {
                        Ok(None) => {}
                        Ok(Some(ended)) => break ended,
                        Err(error) => {
                            tracing::debug!(%error, "a party's frame could not be read");
                        }
                    }
                    if let Some(new_host) = self.handed_on.take() {
                        break self
                            .served_silently(new_host, &mut send, &mut frames, hearing)
                            .await;
                    }
                }
                Some(datagram) = relayed(self.relayed_out.as_mut()) => {
                    if send.send(&datagram).await.is_err() {
                        break Ended::Lost;
                    }
                }
                asked = hearing.recv() => {
                    let Some(asked) = asked else {
                        break Ended::Left;
                    };
                    let again = matches!(asked, Asked::Ask(_) | Asked::Kick(_) | Asked::Chat(_))
                        .then(|| asked.clone());
                    match self.asked(asked, &mut send).await {
                        Ok(None) => {}
                        Ok(Some(ended)) => break ended,
                        Err(_) => {
                            if let Some(again) = again {
                                self.keep_for_the_welcome(again);
                            }
                            break Ended::Lost;
                        }
                    }
                }
            }
        };

        let ended = match ended {
            Ended::Lost if ended_in_what_was_read(&mut frames).await => {
                Ended::Over(PartyReach::Ended)
            }

            ended => ended,
        };

        self.relay_let_go();

        if matches!(ended, Ended::TakingOver) {
            self.left_behind = Some(LeftBehind {
                send,
                reading,
                _unread: frames,
            });
        } else {
            reading.abort();
            send.finish().await;
        }

        Ok(ended)
    }

    async fn asked(&mut self, asked: Asked, send: &mut Outgoing) -> Result<Option<Ended>> {
        match asked {
            Asked::Leave => return Ok(Some(Ended::Left)),

            Asked::Now(now) => {
                if self.host.is_some() {
                    self.say(send, None, &PartySaid::Now(now.clone())).await?;
                    self.shown.write().now = Some(now.clone());
                    self.told = Some(now);
                }
            }

            Asked::Ask(song) => {
                if let (None, Some(host)) = (&self.host, self.host_id) {
                    self.say(send, Some(host), &PartySaid::Ask(song)).await?;
                }
            }

            Asked::TakeAsk(request) => self.take_ask(&request),

            Asked::Chat(chat) => {
                if self.host.is_some() {
                    self.hosted_line(self.me, chat);
                    self.tell_the_chat(send).await?;
                } else if let Some(host) = self.host_id {
                    self.say(send, Some(host), &PartySaid::Chat(chat)).await?;
                }
            }

            Asked::Kick(member) => {
                if self.host.is_some() {
                    self.forget_the_member(member);
                    send.send(&ToServer::RoomKick { member }.encoded()).await?;
                }
            }

            Asked::WouldStream => self.ask_to_stream(send).await?,

            Asked::Holding(rows) => {
                self.holding = rows;
                self.tell_what_is_held(send).await?;
            }

            Asked::WhoServes(row) => {
                if let (None, Some(host)) = (&self.host, self.host_id) {
                    self.say(send, Some(host), &PartySaid::WhoServes(row))
                        .await?;
                }
            }

            Asked::Punch { to, public } => self.punch(send, to, public).await?,

            Asked::HandOver(member) => {
                if let Some(token) = self.host.clone()
                    && member != self.me
                    && self.members.contains(&member)
                {
                    self.say(send, Some(member), &PartySaid::HandOver(token))
                        .await?;
                    self.handed = Some((member, Instant::now()));
                    self.shown.write().handing = Some(PartyHanding::To(member));
                }
            }

            Asked::Named(name) => {
                self.name = name;
                self.set_own_name();
                self.publish_people();
                if self.host.is_some() {
                    self.tell_everyone_who_is_here(send).await?;
                } else if let Some(host) = self.host_id {
                    let hello = PartySaid::Hello {
                        name: self.name.clone(),
                    };

                    self.say(send, Some(host), &hello).await?;
                }
            }
        }

        Ok(None)
    }

    async fn heard(&mut self, frame: &[u8], send: &mut Outgoing) -> Result<Option<Ended>> {
        match FromServer::decoded(frame)? {
            FromServer::RoomPong { nonce, at_nanos } => {
                let heard_at = (self.now_nanos)();
                let mut clock = self.clock.write();

                clock.answered(nonce, at_nanos, heard_at);
                self.shown.write().round_trip = clock.round_trip();
            }

            FromServer::RoomArrived { member } => {
                if !self.members.contains(&member) {
                    self.members.push(member);
                }

                self.publish_people();

                if self.host.is_some() {
                    self.tell_everyone_who_is_here(send).await?;

                    if let Some(told) = self.told.clone() {
                        self.say(send, Some(member), &PartySaid::Now(told)).await?;
                    }

                    self.tell_the_chat_so_far(send, member).await?;
                    self.tell_the_time(send, Some(member)).await?;
                }
            }

            FromServer::RoomLeft { member } => {
                self.members.retain(|one| *one != member);
                self.names.retain(|(named, _)| *named != member);
                self.forget_the_member(member);
                self.publish_people();

                if self.host.is_some() {
                    self.tell_everyone_who_is_here(send).await?;
                }
            }

            FromServer::RoomEnded => return Ok(Some(Ended::Over(PartyReach::Ended))),

            FromServer::RoomRelaying => {
                self.relayed_from_here();
                self.tell_what_is_held(send).await?;
            }

            FromServer::Relayed { from, datagram } => {
                self.streaming.relayed_arrived(from, datagram);
            }

            FromServer::RoomHeard { from, sealed } => {
                let plain = opened(&self.keys.sealer, self.room(), &sealed, LARGEST_SAID_OPENED)?;

                return self
                    .said_to_me(from, PartySaid::decoded(&plain)?, &sealed, send)
                    .await;
            }

            _ => {}
        }

        Ok(None)
    }

    fn give_up_on_a_handing_untaken(&self) {
        let Some((member, at)) = self.handed else {
            return;
        };

        if at.elapsed() < HANDED_OVER_WITHIN {
            return;
        }

        let mut shown = self.shown.write();

        if shown.handing == Some(PartyHanding::To(member)) {
            shown.handing = Some(PartyHanding::NotTaken(member));

            if !self.members.contains(&member) {
                self.streaming.forget_member(member);
            }
        }
    }

    fn timed_here(&self) -> Option<PartyTimed> {
        let clock = self.clock.read();

        PartyTimed::of(
            clock.server_ahead_by()?,
            clock.round_trip()?,
            &self.utc.read(),
        )
    }

    async fn tell_the_time(&mut self, send: &mut Outgoing, to: Option<DeviceId>) -> Result<()> {
        if to.is_none()
            && self
                .time_told
                .is_some_and(|told| told.elapsed() < TIME_TOLD_EVERY)
        {
            return Ok(());
        }

        let Some(timed) = self.timed_here() else {
            return Ok(());
        };

        self.say(send, to, &PartySaid::Timed(timed)).await?;

        if to.is_none() {
            self.time_told = Some(Instant::now());
        }

        Ok(())
    }

    fn weigh_the_time(&self) {
        if self.host.is_some() {
            return;
        }

        let apart = self
            .timed_here()
            .zip(self.hosts_time)
            .map(|(mine, hosts)| PartyApart::weighed(mine, hosts));

        self.clock
            .write()
            .correct_by(apart.map_or(0, PartyApart::correction));
        self.shown.write().apart = apart;
    }

    fn forget_the_servers_clock(&self) {
        self.clock.write().forget_what_was_measured();
        self.shown.write().round_trip = None;
    }

    fn forget_the_hosts_time(&mut self) {
        self.hosts_time = None;
        self.clock.write().correct_by(0);
        self.shown.write().apart = None;
    }

    async fn served_silently(
        &mut self,
        mut new_host: DeviceId,
        send: &mut Outgoing,
        frames: &mut mpsc::UnboundedReceiver<Vec<u8>>,
        hearing: &mut mpsc::UnboundedReceiver<Asked>,
    ) -> Ended {
        let handed_over = Ended::Over(PartyReach::HandedOver);
        let mut looks = interval(SILENCE_LOOKED_AT_EVERY);

        self.host = None;
        self.shown.write().reach = PartyReach::HandedOver;
        self.streaming.handed_on();

        loop {
            tokio::select! {
                _ = looks.tick() => {
                    if !self.streaming.asked_within(SERVED_ON_UNTIL_UNASKED_FOR) {
                        return handed_over;
                    }
                }
                frame = frames.recv() => {
                    let Some(frame) = frame else {
                        return handed_over;
                    };
                    if !self.heard_in_silence(&frame, &mut new_host) {
                        return handed_over;
                    }
                }
                Some(datagram) = relayed(self.relayed_out.as_mut()) => {
                    if send.send(&datagram).await.is_err() {
                        return handed_over;
                    }
                }
                asked = hearing.recv() => {
                    if matches!(asked, None | Some(Asked::Leave)) {
                        return Ended::Left;
                    }
                }
            }
        }
    }

    fn heard_in_silence(&mut self, frame: &[u8], new_host: &mut DeviceId) -> bool {
        match FromServer::decoded(frame) {
            Ok(FromServer::RoomLeft { member }) => {
                self.members.retain(|one| *one != member);
                self.streaming.forget_member(member);
                member != *new_host
            }

            Ok(FromServer::RoomHeard { from, .. }) => {
                *new_host = from;
                true
            }

            Ok(FromServer::RoomEnded) => false,

            Ok(FromServer::RoomRelaying) => {
                self.relayed_from_here();
                true
            }

            Ok(FromServer::Relayed { from, datagram }) => {
                self.streaming.relayed_arrived(from, datagram);
                true
            }

            Ok(_) => true,

            Err(error) => {
                tracing::debug!(%error, "a party's frame could not be read");
                true
            }
        }
    }

    fn take_over(&mut self, token: Token) -> Ended {
        self.streaming.host_now();
        self.forget_the_hosts_time();
        self.time_told = None;
        self.host = Some(token);
        self.told = None;
        self.waiting
            .retain(|waiting| !matches!(waiting, Asked::Ask(_)));
        self.chat_told = ChatTold::default();
        self.pacing = ChatPacing::default();
        self.held_by.clear();
        self.brokered.clear();
        self.holding_told = None;

        let mut shown = self.shown.write();

        shown.hosting = true;
        shown.asked_for.clear();
        shown.now = None;

        Ended::TakingOver
    }

    fn kept_ask(&self, request: PartyWantingASong) {
        let mut shown = self.shown.write();

        if may_wait(&shown.asked_for, request.from) {
            shown.asked_for.push(request);
        }
    }

    async fn said_to_me(
        &mut self,
        from: DeviceId,
        said: PartySaid,
        sealed: &[u8],
        send: &mut Outgoing,
    ) -> Result<Option<Ended>> {
        let hosting = self.host.is_some();

        if !hosting && self.host_id != Some(from) {
            self.host_id = Some(from);
            self.forget_the_hosts_time();
            self.streaming.hosted_by_another();
            self.publish_people();
            self.ask_to_stream(send).await?;
            self.holding_told = None;
            self.tell_what_is_held(send).await?;
        }

        let from_the_host = !hosting;

        match said {
            PartySaid::People(_) | PartySaid::Now(_) | PartySaid::Chatted(_)
                if hosting && self.handed.is_some() =>
            {
                if !self.streaming.asked_within(SERVED_ON_UNTIL_UNASKED_FOR) {
                    return Ok(Some(Ended::Over(PartyReach::HandedOver)));
                }

                self.handed_on = Some(from);
            }

            PartySaid::HandOver(token) if from_the_host => return Ok(Some(self.take_over(token))),

            PartySaid::Hello { name } if hosting => {
                self.names.retain(|(member, _)| *member != from);
                self.names.push((from, name));
                self.publish_people();
                self.tell_everyone_who_is_here(send).await?;
            }

            PartySaid::People(people) if from_the_host => {
                self.names = people;
                self.publish_people();
            }

            PartySaid::Now(now) if from_the_host => {
                self.shown.write().now = Some(now);
            }

            PartySaid::Ask(song) if hosting => self.kept_ask(PartyWantingASong { from, song }),

            PartySaid::Chat(chat) if hosting => {
                if self.pacing.may_say(from, Instant::now()) {
                    self.hosted_line(from, chat);
                    self.tell_the_chat(send).await?;
                }
            }

            PartySaid::Timed(timed) if from_the_host => {
                self.hosts_time = Some(timed);
                self.weigh_the_time();
            }

            PartySaid::WouldStream if hosting => self.serve_a_guest(send, from).await?,
            PartySaid::Serving(serving) if from_the_host => self.streaming.learn(from, serving),
            PartySaid::Holding(holding) if hosting => self.held_by_a_guest(from, holding),
            PartySaid::WhoServes(row) if hosting => self.broker(send, from, row).await?,
            PartySaid::ServedBy { row, by } if from_the_host => self.told_who_serves(row, by),
            PartySaid::Vouched { member, ticket } if from_the_host => self.vouched(member, ticket),

            PartySaid::Punch(punch) if hosting && punch.to != self.me => {
                self.forward_a_punch(send, from, &punch, sealed).await?;
            }

            PartySaid::Punch(punch) => self.punched(from, punch, sealed),

            PartySaid::Chatted(lines) if from_the_host => {
                let mut shown = self.shown.write();

                for line in lines {
                    kept_line(&mut shown, line);
                }
            }

            _ => {}
        }

        Ok(None)
    }
}

async fn relayed(out: Option<&mut mpsc::Receiver<Vec<u8>>>) -> Option<Vec<u8>> {
    match out {
        Some(out) => out.recv().await,
        None => std::future::pending().await,
    }
}

#[cfg(test)]
mod tests {
    use tokio::net::{TcpListener, TcpStream};

    use super::*;

    const AN_OLD_SERVERS_UPTIME: u64 = 3_600_000_000_000;
    const A_NEW_SERVERS_UPTIME: u64 = 5_000_000_000;
    const PONGS_BEFORE_THE_RESTART: usize = 3;
    const THE_NEW_SERVER_ANSWERS_AFTER: Duration = Duration::from_millis(20);
    const READ_WITHIN: u64 = 500_000_000;
    const THE_RESTART_IS_READ_WITHIN: Duration = Duration::from_secs(10);

    async fn a_session_served(
        stream: TcpStream,
        uptime: u64,
        answering_after: Duration,
        pongs: usize,
    ) {
        let Ok(mut accepted) = crate::web::accepted(stream, None).await else {
            return;
        };
        let Ok(Some(_room)) = accepted.incoming.read().await else {
            return;
        };
        let welcome = FromServer::RoomWelcome {
            members: Vec::new(),
            host: DeviceId([0; 16]),
        };

        if accepted.outgoing.send(&welcome.encoded()).await.is_err() {
            return;
        }

        let mut answered = 0;

        while answered < pongs {
            let Ok(Some(frame)) = accepted.incoming.read().await else {
                return;
            };
            let Ok(ToServer::RoomPing { nonce }) = ToServer::decoded(&frame) else {
                continue;
            };

            sleep(answering_after).await;

            let pong = FromServer::RoomPong {
                nonce,
                at_nanos: nonce + uptime,
            };

            if accepted.outgoing.send(&pong.encoded()).await.is_err() {
                return;
            }

            answered += 1;
        }
    }

    async fn a_server_restarted_after_a_few_pongs(listener: TcpListener) {
        let Ok((first, _)) = listener.accept().await else {
            return;
        };

        a_session_served(
            first,
            AN_OLD_SERVERS_UPTIME,
            Duration::ZERO,
            PONGS_BEFORE_THE_RESTART,
        )
        .await;

        while let Ok((next, _)) = listener.accept().await {
            a_session_served(
                next,
                A_NEW_SERVERS_UPTIME,
                THE_NEW_SERVER_ANSWERS_AFTER,
                usize::MAX,
            )
            .await;
        }
    }

    #[tokio::test]
    async fn a_party_whose_server_restarted_reads_the_new_servers_clock_alone() {
        let listener = TcpListener::bind(("127.0.0.1", 0)).await.expect("bound");
        let port = listener.local_addr().expect("an address").port();
        let serving = tokio::spawn(a_server_restarted_after_a_few_pongs(listener));
        let began = std::time::Instant::now();
        let now = move || u64::try_from(began.elapsed().as_nanos()).unwrap_or(u64::MAX);

        let party = Party::host(PartySettings {
            server: format!("ws://127.0.0.1:{port}/"),
            trusted: None,
            name: String::new(),
            now_nanos: Arc::new(now),
            time_server: None,
        })
        .expect("a party");
        let deadline = Instant::now() + THE_RESTART_IS_READ_WITHIN;

        let read_the_new_clock = loop {
            let here = now();
            let read = party
                .to_server(here)
                .is_some_and(|there| there.abs_diff(here + A_NEW_SERVERS_UPTIME) < READ_WITHIN);

            if read || Instant::now() >= deadline {
                break read;
            }

            sleep(Duration::from_millis(50)).await;
        };

        drop(party);
        serving.abort();

        assert!(read_the_new_clock);
    }

    fn named(of: u8, name: &str) -> (DeviceId, String) {
        (DeviceId([of; 16]), name.to_owned())
    }

    fn asked(from: u8, row: u64, title: &str) -> PartyWantingASong {
        PartyWantingASong {
            from: DeviceId([from; 16]),
            song: PartySong {
                row,
                recording: resonate_core::Recording {
                    mbid: None,
                    title: title.to_owned(),
                    artist: "Artist".to_owned(),
                    album: "Album".to_owned(),
                    length: None,
                },
                isrc: None,
            },
        }
    }

    #[test]
    fn a_request_is_named_by_who_asked_what_and_the_name_reads_back_from_its_bytes() {
        let first = asked(1, 4, "Slow Water");
        let same_row_other_song = asked(1, 4, "Low Tide");
        let other_guest = asked(2, 4, "Slow Water");
        let other_row = asked(1, 5, "Slow Water");

        assert_eq!(first.id(), asked(1, 4, "Slow Water").id());
        assert_ne!(first.id(), same_row_other_song.id());
        assert_ne!(first.id(), other_guest.id());
        assert_ne!(first.id(), other_row.id());
        assert_eq!(
            RequestId::from_bytes(&first.id().to_bytes()),
            Some(first.id())
        );
        assert_eq!(RequestId::from_bytes(&[0; 31]), None);
    }

    fn a_line(id: u64) -> PartyLine {
        PartyLine {
            id,
            from: DeviceId([1; 16]),
            name: "Ada".to_owned(),
            chat: PartyChat::Words("hi".to_owned()),
        }
    }

    #[test]
    fn one_guest_holds_only_its_share_of_the_songs_asked_for() {
        let guest = DeviceId([1; 16]);
        let other = DeviceId([2; 16]);
        let mut waiting: Vec<PartyWantingASong> = (0..WANTS_KEPT_FROM_ONE_GUEST_AT_MOST)
            .map(|row| asked(1, row as u64, "Song"))
            .collect();

        let past_its_share = may_wait(&waiting, guest);
        let another_guest = may_wait(&waiting, other);

        waiting.extend((waiting.len()..WANTS_KEPT_AT_MOST).map(|row| asked(3, row as u64, "Song")));

        let a_full_list = may_wait(&waiting, other);

        assert!(!past_its_share);
        assert!(another_guest);
        assert!(!a_full_list);
    }

    #[test]
    fn a_person_says_only_so_many_lines_in_a_while_and_others_are_counted_apart() {
        let start = Instant::now();
        let ada = DeviceId([1; 16]);
        let bo = DeviceId([2; 16]);
        let mut pacing = ChatPacing::default();

        for _ in 0..LINES_A_PERSON_SAYS_AT_MOST {
            assert!(pacing.may_say(ada, start));
        }

        assert!(!pacing.may_say(ada, start + Duration::from_secs(1)));
        assert!(pacing.may_say(bo, start + Duration::from_secs(1)));
        assert!(pacing.may_say(ada, start + LINES_COUNTED_OVER));
    }

    #[test]
    fn lines_owed_go_at_most_once_a_second_and_stay_owed_until_told() {
        let start = Instant::now();
        let mut told = ChatTold::default();

        assert_eq!(told.due(start), None);

        told.owe(a_line(1));

        assert_eq!(told.due(start), Some(vec![a_line(1)]));
        assert_eq!(told.due(start), Some(vec![a_line(1)]));

        told.told(1, start);
        told.owe(a_line(2));

        assert_eq!(told.due(start + Duration::from_millis(500)), None);
        assert_eq!(
            told.due(start + CHAT_TOLD_AT_MOST_EVERY),
            Some(vec![a_line(2)])
        );
    }

    #[test]
    fn a_line_heard_twice_is_kept_once_and_only_the_latest_are_kept() {
        let mut shown = PartyShown {
            hosting: false,
            code: String::new(),
            link: String::new(),
            page: None,
            me: DeviceId([0; 16]),
            reach: PartyReach::Here,
            people: Vec::new(),
            now: None,
            asked_for: Vec::new(),
            round_trip: None,
            chat: Vec::new(),
            handing: None,
            apart: None,
        };

        assert!(kept_line(&mut shown, a_line(1)));
        assert!(!kept_line(&mut shown, a_line(1)));

        for id in 2..=u64::try_from(CHAT_KEPT_AT_MOST).unwrap() + 1 {
            kept_line(&mut shown, a_line(id));
        }

        assert_eq!(shown.chat.len(), CHAT_KEPT_AT_MOST);
        assert_eq!(shown.chat[0].id, 2);
    }

    #[test]
    fn people_are_told_again_only_where_a_name_changed_and_at_most_every_few_seconds() {
        let start = Instant::now();
        let ada = vec![named(1, "Ada")];
        let ada_and_bo = vec![named(1, "Ada"), named(2, "Bo")];
        let ada_and_cy = vec![named(1, "Ada"), named(2, "Cy")];
        let mut told = PeopleTold::default();

        assert!(told.due_to_tell(&ada, start));
        assert!(!told.due_to_tell(&ada, start + Duration::from_millis(10)));
        assert!(!told.owed);

        assert!(!told.due_to_tell(&ada_and_bo, start + Duration::from_secs(1)));
        assert!(told.owed);
        assert!(!told.due_to_tell(&ada_and_cy, start + Duration::from_secs(2)));
        assert!(told.owed);

        assert!(told.due_to_tell(
            &ada_and_cy,
            start + PEOPLE_TOLD_AT_MOST_EVERY + Duration::from_millis(1)
        ));
        assert!(!told.owed);
        assert!(!told.due_to_tell(&ada_and_cy, start + Duration::from_secs(60)));
    }

    #[test]
    fn a_guest_repeating_hello_under_the_same_name_is_never_told_to_the_room_twice() {
        let start = Instant::now();
        let names = vec![named(1, "Ada"), named(2, "Bo")];
        let mut told = PeopleTold::default();
        let mut sent = 0;

        for second in 0..60 {
            if told.due_to_tell(&names, start + Duration::from_secs(second)) {
                sent += 1;
            }
        }

        assert_eq!(sent, 1);
    }
}
