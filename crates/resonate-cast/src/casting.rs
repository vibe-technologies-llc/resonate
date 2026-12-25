use std::{
    collections::{BTreeMap, BTreeSet, btree_map::Entry},
    io, iter, mem,
    net::{IpAddr, Ipv4Addr, SocketAddr},
    sync::Arc,
    thread,
    time::{Duration, Instant},
};

use crossbeam_channel::{Receiver, RecvTimeoutError, Sender, unbounded};
use flume::Selector;
use mdns_sd::{ServiceDaemon, ServiceEvent};
use parking_lot::Mutex;
use resonate_audio::{
    AudioSource, HardwareVolume, Learning, Learnt, Plugged, RECEIVER_IDS_FROM, RENDERER_IDS_FROM,
    SinkChange, SinkId, SinkInfo, SinkPort, SinkResult, SinkStream, StreamRequest,
};
use resonate_core::{Gain, Volume};
use resonate_upnp::{FirstSearch, Neighbours, Server};

use crate::{
    CastId, Device, Error, Found, Given, LinkOp, Result,
    bonjour::{self, Admitting, CAST_SERVICE},
    device, learning,
    link::Link,
    stream::{self, Lanes},
    words,
};

const RECEIVERS_AT_MOST: usize = 64;

const UNPROVED_FOR: Duration = Duration::from_secs(300);

const ADDRESSES_TRIED_AGAIN_EVERY: Duration = Duration::from_secs(60);

const TURNING_LINKS_KEPT_FOR: Duration = Duration::from_secs(30);

enum Woken {
    Heard(ServiceEvent),
    Located,
    Stopped,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Finding {
    Bonjour,
    BonjourOnLoopback,
    Listed(Vec<Found>),
}

impl Finding {
    const fn admitting(&self) -> Option<Admitting> {
        match self {
            Self::Bonjour => Some(Admitting::Routable),
            Self::BonjourOnLoopback => Some(Admitting::LoopbackToo),
            Self::Listed(_) => None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Searching {
    pub finding: Finding,
    pub within: Duration,
    pub serving_on: IpAddr,
}

impl Searching {
    pub const fn on_the_network() -> Self {
        Self {
            finding: Finding::Bonjour,
            within: Duration::from_secs(2),
            serving_on: IpAddr::V4(Ipv4Addr::UNSPECIFIED),
        }
    }
}

pub struct Casting {
    shared: Arc<Shared>,
    looking: Mutex<Option<Looking>>,
}

enum Signal {
    Stop,
    Located,
}

struct Looking {
    stop: flume::Sender<Signal>,
    daemon: Option<ServiceDaemon>,
    browsing: bool,
}

struct Shared {
    searching: Searching,
    server: Mutex<Option<Arc<Server>>>,
    lanes: Lanes,
    known: Mutex<Known>,
    learnt: Mutex<Learnt>,
    located: Mutex<Located>,
    listeners: Mutex<Vec<Sender<SinkChange>>>,
    kept_for: Duration,
    turns: Mutex<Option<Sender<Turn>>>,
}

#[derive(Default)]
struct Known {
    next: u32,
    held: BTreeMap<SinkId, Arc<Device>>,
    named: BTreeMap<String, CastId>,
    addressed: BTreeSet<SinkId>,
    unproved: BTreeMap<SocketAddr, Instant>,
}

#[derive(Default)]
struct Located {
    given: BTreeSet<Given>,
    resolved: BTreeMap<Given, SocketAddr>,
}

impl Known {
    fn tries(&mut self, at: SocketAddr, now: Instant) -> bool {
        self.unproved
            .retain(|_, since| now.saturating_duration_since(*since) < UNPROVED_FOR);

        if self.unproved.contains_key(&at)
            || self.held.len() + self.unproved.len() >= RECEIVERS_AT_MOST
        {
            return false;
        }

        self.unproved.insert(at, now);
        true
    }

    fn held_as(&self, id: &CastId) -> Option<(SinkId, Arc<Device>)> {
        self.held
            .iter()
            .find(|(_, held)| held.id() == id)
            .map(|(sink, held)| (*sink, Arc::clone(held)))
    }

    fn remember(&mut self, fullname: String, id: CastId) {
        if self.named.len() < RECEIVERS_AT_MOST || self.named.contains_key(&fullname) {
            self.named.insert(fullname, id);
        }
    }
}

impl Located {
    fn addresses(&self) -> BTreeSet<SocketAddr> {
        self.given
            .iter()
            .filter_map(|given| {
                given
                    .address()
                    .or_else(|| self.resolved.get(given).copied())
            })
            .collect()
    }
}

enum Turn {
    Volume(Arc<Device>, Volume),
    Mute(Arc<Device>, bool),
}

impl Casting {
    pub fn start(searching: Searching, first: FirstSearch) -> Result<Self> {
        let casting = Self::resting(searching)?;

        casting.look(first)?;
        Ok(casting)
    }

    pub fn resting(searching: Searching) -> Result<Self> {
        Self::resting_keeping_turning_links_for(searching, TURNING_LINKS_KEPT_FOR)
    }

    pub fn resting_keeping_turning_links_for(
        searching: Searching,
        kept_for: Duration,
    ) -> Result<Self> {
        let shared = Arc::new(Shared {
            searching,
            server: Mutex::new(None),
            lanes: Lanes::default(),
            known: Mutex::new(Known::default()),
            learnt: Mutex::new(Learnt::default()),
            located: Mutex::new(Located::default()),
            listeners: Mutex::new(Vec::new()),
            kept_for,
            turns: Mutex::new(None),
        });

        Ok(Self {
            shared,
            looking: Mutex::new(None),
        })
    }

    pub fn look(&self, first: FirstSearch) -> Result<()> {
        let mut looking = self.looking.lock();

        match looking.take() {
            Some(held) if held.browsing => {
                *looking = Some(held);
                return Ok(());
            }

            Some(held) => {
                let _ = held.stop.send(Signal::Stop);
            }

            None => {}
        }
        self.begin(&mut looking, first, true)
    }

    pub fn look_at_addresses(&self, first: FirstSearch) -> Result<()> {
        let mut looking = self.looking.lock();

        if looking.is_some() {
            return Ok(());
        }
        self.begin(&mut looking, first, false)
    }

    pub fn stop_browsing(&self) {
        let mut looking = self.looking.lock();

        if !looking.as_ref().is_some_and(|held| held.browsing) {
            return;
        }

        if self.shared.located.lock().given.is_empty() {
            drop(looking);
            self.rest();
            return;
        }

        if let Some(held) = looking.take() {
            Self::stop(held);
        }

        let gone = self.shared.forget_unlocated();

        self.shared.announce(&gone);

        if let Err(error) = self.begin(&mut looking, FirstSearch::Behind, false) {
            tracing::warn!(%error, "the Cast receivers given by address could not be reached");
        }
    }

    pub fn rest(&self) {
        let Some(looking) = self.looking.lock().take() else {
            return;
        };

        Self::stop(looking);

        let gone: Vec<SinkChange> = {
            let mut known = self.shared.known.lock();

            known.named.clear();
            known.addressed.clear();
            known.unproved.clear();
            mem::take(&mut known.held)
                .into_keys()
                .map(SinkChange::Removed)
                .collect()
        };

        self.shared.announce(&gone);
    }

    pub fn is_looking(&self) -> bool {
        self.looking
            .lock()
            .as_ref()
            .is_some_and(|held| held.browsing)
    }

    pub fn is_reaching(&self) -> bool {
        self.looking.lock().is_some()
    }

    pub fn teach(&self, learnt: Learnt) {
        *self.shared.learnt.lock() = learnt;

        let changes = self.shared.taught_again();

        self.shared.announce(&changes);
    }

    pub fn learn(&self, sink: SinkId) -> Result<Learning> {
        self.learn_at(sink, resonate_upnp::TrialPace::default())
    }

    pub fn learn_at(&self, sink: SinkId, pace: resonate_upnp::TrialPace) -> Result<Learning> {
        let device = self.device(sink)?;
        let server = self
            .shared
            .server
            .lock()
            .clone()
            .ok_or(Error::NoSuchReceiver(sink))?;

        let learning = learning::learn(&device, sink, &server, &self.shared.lanes, pace)?;
        let named = self
            .receivers()
            .into_iter()
            .find(|(id, _)| *id == sink)
            .map_or_else(|| device.node_name(), |(_, now)| now.node_name());

        self.shared.learnt.lock().insert(named, learning.plays());

        let changes = self.shared.taught_again();

        self.shared.announce(&changes);
        Ok(learning)
    }

    pub fn locate(&self, given: impl Into<Given>) -> Result<()> {
        let given = given.into();

        self.shared.located.lock().given.insert(given.clone());

        if let Some(held) = self.looking.lock().as_ref() {
            let _ = held.stop.send(Signal::Located);
        }

        if !self.is_reaching() {
            return Ok(());
        }
        match given {
            Given::Address(at) => self.shared.reach_address(at),

            named => {
                let shared = Arc::clone(&self.shared);

                thread::Builder::new()
                    .name("resonate-cast-resolve".to_owned())
                    .spawn(move || {
                        if let Err(error) = shared.reach_given(&named) {
                            tracing::debug!(%error, given = %named, "a Cast receiver given by name could not be reached");
                        }
                    })
                    .map_err(spawn_failed)?;
                Ok(())
            }
        }
    }

    pub fn unlocate(&self, given: impl Into<Given>) {
        let given = given.into();
        let forgotten = {
            let mut located = self.shared.located.lock();

            if !located.given.remove(&given) {
                return;
            }

            let at = given.address().or_else(|| located.resolved.remove(&given));
            at.filter(|at| !located.addresses().contains(at))
        };

        if let Some(at) = forgotten {
            let gone = self.shared.forget_at(at);

            self.shared.announce(&gone);
        }
    }

    pub fn located(&self) -> Vec<Given> {
        self.shared.located.lock().given.iter().cloned().collect()
    }

    fn stop(held: Looking) {
        let _ = held.stop.send(Signal::Stop);

        if let Some(daemon) = held.daemon
            && let Err(error) = daemon.shutdown()
        {
            tracing::debug!(%error, "browsing for Cast receivers did not stop cleanly");
        }
    }

    fn begin(&self, looking: &mut Option<Looking>, first: FirstSearch, browse: bool) -> Result<()> {
        {
            let mut server = self.shared.server.lock();

            if server.is_none() {
                *server =
                    Some(Server::start(self.shared.searching.serving_on).map_err(Error::served)?);
            }
        }

        let (stop, stopped) = flume::unbounded();
        let browses = self.shared.searching.finding.admitting().is_some();
        let (daemon, browsing) = match (browses, browse) {
            (true, true) => {
                let browsed = |source| Error::Browse {
                    source: Box::new(source),
                };
                let daemon = ServiceDaemon::new().map_err(browsed)?;

                let browsing = daemon.browse(CAST_SERVICE).map_err(browsed)?;
                (Some(daemon), Some(browsing))
            }

            _ => (None, None),
        };

        if first == FirstSearch::Awaited {
            self.shared.first_round(browsing.as_ref(), browse);
        }

        let searched = Arc::clone(&self.shared);

        thread::Builder::new()
            .name("resonate-cast-browse".to_owned())
            .spawn(move || {
                if first == FirstSearch::Behind {
                    searched.first_round(browsing.as_ref(), browse);
                }

                searched.browse_until(&stopped, browsing.as_ref());
            })
            .map_err(spawn_failed)?;
        *looking = Some(Looking {
            stop,
            daemon,
            browsing: browse,
        });
        Ok(())
    }

    pub fn receivers(&self) -> Vec<(SinkId, Arc<Device>)> {
        self.shared
            .known
            .lock()
            .held
            .iter()
            .map(|(id, device)| (*id, Arc::clone(device)))
            .collect()
    }

    pub fn sinks(&self) -> Vec<SinkInfo> {
        let located = self.shared.located.lock().addresses();
        self.receivers()
            .into_iter()
            .map(|(id, device)| {
                let mut sink = sink_of(id, &device);

                if located.contains(&device.at()) && device.id() != &CastId::at(device.at()) {
                    sink.aliases.push(device.address_node_name());
                }
                sink
            })
            .collect()
    }

    pub const fn owns(sink: SinkId) -> bool {
        sink.get() >= RECEIVER_IDS_FROM && sink.get() < RENDERER_IDS_FROM
    }

    fn device(&self, sink: SinkId) -> Result<Arc<Device>> {
        self.shared
            .known
            .lock()
            .held
            .get(&sink)
            .map(Arc::clone)
            .ok_or(Error::NoSuchReceiver(sink))
    }
}

impl Neighbours for Casting {
    fn owns(&self, sink: SinkId) -> bool {
        Self::owns(sink)
    }

    fn sinks(&self) -> Vec<SinkInfo> {
        Self::sinks(self)
    }

    fn subscribe(&self) -> Receiver<SinkChange> {
        let (announce, changes) = unbounded();

        self.shared.listeners.lock().push(announce);
        changes
    }

    fn open(
        &self,
        request: &StreamRequest,
        source: Box<dyn AudioSource>,
    ) -> SinkResult<SinkStream> {
        let sink = request.target.ok_or(resonate_audio::Error::NoSink)?;
        let device = self.device(sink)?;
        let server = self
            .shared
            .server
            .lock()
            .clone()
            .ok_or(Error::NoSuchReceiver(sink))?;
        stream::open(device, &server, &self.shared.lanes, request, source)
    }

    fn turn_volume(&self, sink: SinkId, gain: Gain) -> SinkResult<()> {
        let device = self.device(sink)?;

        self.shared
            .send_turn(Turn::Volume(device, Volume::heard_at(gain)));
        Ok(())
    }

    fn turn_mute(&self, sink: SinkId, muted: bool) -> SinkResult<()> {
        let device = self.device(sink)?;

        self.shared.send_turn(Turn::Mute(device, muted));
        Ok(())
    }
}

impl Shared {
    fn send_turn(&self, turn: Turn) {
        let sender = {
            let mut slot = self.turns.lock();
            match slot.as_ref() {
                Some(sender) => sender.clone(),

                None => {
                    let (turns, turned) = unbounded();
                    let kept_for = self.kept_for;

                    if let Err(error) = thread::Builder::new()
                        .name("resonate-cast-turns".to_owned())
                        .spawn(move || turn_when_told(&turned, kept_for))
                    {
                        tracing::warn!(%error, "a Cast receiver's volume or mute could not be turned");
                        return;
                    }

                    *slot = Some(turns.clone());
                    turns
                }
            }
        };
        let _ = sender.send(turn);
    }

    fn first_round(&self, browsing: Option<&mdns_sd::Receiver<ServiceEvent>>, browse: bool) {
        if browse {
            self.browse_first(browsing);
        }

        self.reach_located();
    }

    fn browse_first(&self, browsing: Option<&mdns_sd::Receiver<ServiceEvent>>) {
        match (&self.searching.finding, browsing) {
            (Finding::Listed(listed), _) => {
                for found in listed.clone() {
                    let heard_as = found.id.to_string();

                    self.reach(found, Some(heard_as));
                }
            }

            (Finding::Bonjour | Finding::BonjourOnLoopback, Some(browsing)) => {
                let since = Instant::now();

                while let Some(left) = self.searching.within.checked_sub(since.elapsed()) {
                    match browsing.recv_timeout(left) {
                        Ok(event) => self.take(event),
                        Err(_) => return,
                    }
                }
            }

            (Finding::Bonjour | Finding::BonjourOnLoopback, None) => {}
        }
    }

    fn browse_until(
        &self,
        stopped: &flume::Receiver<Signal>,
        browsing: Option<&mdns_sd::Receiver<ServiceEvent>>,
    ) {
        let mut tried = Instant::now();
        let Some(browsing) = browsing else {
            loop {
                let has_given = !self.located.lock().given.is_empty();
                let next = if has_given {
                    stopped.recv_timeout(ADDRESSES_TRIED_AGAIN_EVERY)
                } else {
                    stopped
                        .recv()
                        .map_err(|_| flume::RecvTimeoutError::Disconnected)
                };
                match next {
                    Ok(Signal::Stop) | Err(flume::RecvTimeoutError::Disconnected) => return,
                    Ok(Signal::Located) => {}

                    Err(flume::RecvTimeoutError::Timeout) => {
                        self.reach_located();
                    }
                }
            }
        };
        loop {
            let has_given = !self.located.lock().given.is_empty();
            let woken = if has_given {
                let until_retry = ADDRESSES_TRIED_AGAIN_EVERY.saturating_sub(tried.elapsed());
                Selector::new()
                    .recv(stopped, |signal| match signal {
                        Ok(Signal::Located) => Woken::Located,
                        Ok(Signal::Stop) | Err(_) => Woken::Stopped,
                    })
                    .recv(browsing, |heard| match heard {
                        Ok(event) => Woken::Heard(event),
                        Err(_) => Woken::Stopped,
                    })
                    .wait_timeout(until_retry)
                    .ok()
            } else {
                Some(
                    Selector::new()
                        .recv(stopped, |signal| match signal {
                            Ok(Signal::Located) => Woken::Located,
                            Ok(Signal::Stop) | Err(_) => Woken::Stopped,
                        })
                        .recv(browsing, |heard| match heard {
                            Ok(event) => Woken::Heard(event),
                            Err(_) => Woken::Stopped,
                        })
                        .wait(),
                )
            };

            match woken {
                Some(Woken::Heard(event)) => self.take(event),
                Some(Woken::Located) => tried = Instant::now(),
                Some(Woken::Stopped) => return,
                None => {}
            }

            if has_given && tried.elapsed() >= ADDRESSES_TRIED_AGAIN_EVERY {
                tried = Instant::now();
                self.reach_located();
            }
        }
    }

    fn reach_located(&self) {
        let given: Vec<Given> = self.located.lock().given.iter().cloned().collect();

        for given in given {
            if let Err(error) = self.reach_given(&given) {
                tracing::debug!(%error, %given, "a Cast receiver given by address could not be reached");
            }
        }
    }

    fn reach_given(&self, given: &Given) -> Result<()> {
        let at = given.resolve(self.searching.finding.admitting().is_some())?;
        let moved_from = {
            let mut located = self.located.lock();

            if !located.given.contains(given) {
                return Ok(());
            }
            match given {
                Given::Address(_) => None,
                named => located
                    .resolved
                    .insert(named.clone(), at)
                    .filter(|before| *before != at)
                    .filter(|before| !located.addresses().contains(before)),
            }
        };

        if let Some(before) = moved_from {
            let gone = self.forget_at(before);

            self.announce(&gone);
        }
        self.reach_address(at)
    }

    fn reach_address(&self, at: SocketAddr) -> Result<()> {
        if self
            .known
            .lock()
            .held
            .values()
            .any(|device| device.at() == at)
        {
            return Ok(());
        }

        let device = Device::reached(Found::at(at))?;

        self.admit(device, None, true);
        Ok(())
    }

    fn forget_unlocated(&self) -> Vec<SinkChange> {
        let located = self.located.lock().addresses();
        let mut known = self.known.lock();

        known.named.clear();
        known.unproved.clear();

        let gone: Vec<SinkId> = known
            .held
            .iter()
            .filter(|(_, device)| !located.contains(&device.at()))
            .map(|(id, _)| *id)
            .collect();

        for id in &gone {
            known.held.remove(id);
            known.addressed.remove(id);
        }
        gone.into_iter().map(SinkChange::Removed).collect()
    }

    fn forget_at(&self, at: SocketAddr) -> Vec<SinkChange> {
        let mut known = self.known.lock();

        let browsed: BTreeSet<CastId> = known.named.values().cloned().collect();
        let gone: Vec<SinkId> = known
            .held
            .iter()
            .filter(|(id, device)| {
                device.at() == at && known.addressed.contains(id) && !browsed.contains(device.id())
            })
            .map(|(id, _)| *id)
            .collect();

        for id in &gone {
            known.held.remove(id);
            known.addressed.remove(id);
        }
        gone.into_iter().map(SinkChange::Removed).collect()
    }

    fn take(&self, event: ServiceEvent) {
        match event {
            ServiceEvent::ServiceResolved(resolved) => {
                if let Some(admitting) = self.searching.finding.admitting()
                    && let Some(found) = bonjour::found_in(&resolved, admitting)
                {
                    self.reach(found, Some(resolved.get_fullname().to_owned()));
                }
            }

            ServiceEvent::ServiceRemoved(_, fullname) => self.forget(&fullname),
            _ => {}
        }
    }

    fn reach(&self, found: Found, fullname: Option<String>) {
        let (held_here, held_elsewhere) = {
            let known = self.known.lock();

            let held_here = known
                .held
                .iter()
                .find(|(_, device)| device.at() == found.at)
                .map(|(sink, device)| (*sink, device.id().clone(), known.addressed.contains(sink)));
            let held_elsewhere = known.held_as(&found.id).map(|(sink, held)| Elsewhere {
                addressed: known.addressed.contains(&sink),
                held,
            });
            (held_here, held_elsewhere)
        };

        match held_here {
            Some((_, id, _)) if id == found.id => {
                self.remember(fullname, &found.id);
                return;
            }

            Some((sink, _, true)) => {
                self.relabel(sink, found, fullname);
                return;
            }

            Some(_) | None => {}
        }

        if !self.known.lock().tries(found.at, Instant::now()) {
            tracing::debug!(receiver = %found.id, at = %found.at, "a Cast receiver answering the browse was passed over: enough are held or tried");
            return;
        }

        let device = match Device::reached(found.clone()) {
            Ok(device) => device,

            Err(error) => {
                tracing::debug!(%error, receiver = %found.id, at = %found.at, "a Cast receiver answering the browse could not be reached");
                return;
            }
        };

        if let Some(elsewhere) = held_elsewhere
            && !elsewhere.moves_to(&device, || {
                Device::reached(elsewhere.held.found().clone()).is_ok()
            })
        {
            tracing::debug!(receiver = %found.id, at = %found.at, held_at = %elsewhere.held.at(), "a record names a Cast receiver held elsewhere, and its address does not answer as that receiver");
            return;
        }

        self.known.lock().unproved.remove(&found.at);
        self.admit(device, fullname, false);
    }

    fn remember(&self, fullname: Option<String>, id: &CastId) {
        if let Some(fullname) = fullname {
            self.known.lock().remember(fullname, id.clone());
        }
    }

    fn relabel(&self, sink: SinkId, found: Found, fullname: Option<String>) {
        let changed = {
            let mut known = self.known.lock();

            if let Some(fullname) = fullname {
                known.remember(fullname, found.id.clone());
            }

            let learnt = self.learnt.lock();
            let renamed = known.held.get(&sink).map(|device| {
                let renamed = device.renamed(found);
                let names = [renamed.node_name(), renamed.address_node_name()];
                Arc::new(renamed.taught(learnt.of(&names)))
            });
            renamed.map(|device| {
                known.held.insert(sink, device);
                SinkChange::Reformatted(sink)
            })
        };

        self.announce(changed.as_slice());
    }

    fn admit(&self, device: Device, fullname: Option<String>, by_address: bool) {
        let change = {
            let mut known = self.known.lock();

            if let Some(fullname) = fullname {
                known.remember(fullname, device.id().clone());
            }

            let same = known
                .held_as(device.id())
                .map(|(id, held)| (id, held.at() != device.at()));
            let (id, change) = match same {
                Some((id, true)) => (id, Some(SinkChange::Reformatted(id))),
                Some((id, false)) => (id, None),

                None => {
                    let id = SinkId::new(RECEIVER_IDS_FROM.saturating_add(known.next));

                    known.next = known.next.saturating_add(1);
                    (id, Some(SinkChange::Added(id)))
                }
            };

            if by_address {
                known.addressed.insert(id);
            }

            let names = [device.node_name(), device.address_node_name()];
            let device = device.taught(self.learnt.lock().of(&names));

            known.held.insert(id, Arc::new(device));
            change
        };

        self.announce(change.as_slice());
    }

    fn forget(&self, fullname: &str) {
        let located = self.located.lock().addresses();
        let change = {
            let mut known = self.known.lock();

            let Some(id) = known.named.remove(fullname) else {
                return;
            };
            let held = known
                .held
                .iter()
                .find(|(_, device)| device.id() == &id)
                .map(|(sink, device)| (*sink, device.at()));
            let Some((sink, at)) = held else {
                return;
            };
            if known.addressed.contains(&sink) && located.contains(&at) {
                None
            } else {
                known.held.remove(&sink);
                known.addressed.remove(&sink);
                Some(SinkChange::Removed(sink))
            }
        };

        self.announce(change.as_slice());
    }

    fn taught_again(&self) -> Vec<SinkChange> {
        let learnt = self.learnt.lock().clone();
        let mut known = self.known.lock();
        let mut changes = Vec::new();

        for (id, device) in &mut known.held {
            let names = [device.node_name(), device.address_node_name()];
            let plays = learnt.of(&names).filter(|plays| !plays.is_empty());

            if device.plays() == plays {
                continue;
            }

            *device = Arc::new(device.taught(plays));
            changes.push(SinkChange::Reformatted(*id));
        }
        changes
    }

    fn announce(&self, changes: &[SinkChange]) {
        if changes.is_empty() {
            return;
        }

        self.listeners.lock().retain(|listener| {
            changes
                .iter()
                .all(|change| listener.send(change.clone()).is_ok())
        });
    }
}

struct Elsewhere {
    held: Arc<Device>,
    addressed: bool,
}

impl Elsewhere {
    fn moves_to(&self, reached: &Device, still_answers: impl FnOnce() -> bool) -> bool {
        !self.addressed && (reached.answers_as(&self.held) || !still_answers())
    }
}

fn spawn_failed(source: io::Error) -> Error {
    Error::Link {
        at: (Ipv4Addr::UNSPECIFIED, 0).into(),
        op: LinkOp::Spawn,
        source,
    }
}

fn sink_of(id: SinkId, device: &Device) -> SinkInfo {
    let carriage = device.carriage();
    SinkInfo {
        id,
        name: device.node_name(),
        aliases: Vec::new(),
        description: device.name().to_owned(),
        is_default: false,
        is_hardware: true,
        port: Some(SinkPort {
            description: words::casting::receiver_at(device.at().ip().to_string()),
            plugged: Plugged::Unsaid,
            hardware_volume: HardwareVolume::Always,
            volume: device.volume().map(Volume::to_gain),
            muted: false,
        }),
        profile: None,
        formats: carriage.formats(),
        allowed_rates: carriage.rates(),
        current_rate: None,
    }
}

struct Turning {
    link: Link,
    used_at: Instant,
}

fn turn_when_told(turned: &Receiver<Turn>, kept_for: Duration) {
    let mut links: BTreeMap<SocketAddr, Turning> = BTreeMap::new();
    loop {
        let first = if links.is_empty() {
            match turned.recv() {
                Ok(first) => first,
                Err(_) => return,
            }
        } else {
            match turned.recv_timeout(kept_for) {
                Ok(first) => first,

                Err(RecvTimeoutError::Timeout) => {
                    links.retain(|_, turning| turning.used_at.elapsed() < kept_for);
                    continue;
                }

                Err(RecvTimeoutError::Disconnected) => return,
            }
        };
        let mut volumes: BTreeMap<SocketAddr, (Arc<Device>, Volume)> = BTreeMap::new();
        let mut mutes: BTreeMap<SocketAddr, (Arc<Device>, bool)> = BTreeMap::new();

        for turn in iter::once(first).chain(turned.try_iter()) {
            match turn {
                Turn::Volume(device, volume) => {
                    volumes.insert(device.at(), (device, volume));
                }

                Turn::Mute(device, muted) => {
                    mutes.insert(device.at(), (device, muted));
                }
            }
        }

        for (device, volume) in volumes.into_values() {
            turned_on(&mut links, &device, |link| device::set_volume(link, volume));
        }

        for (device, muted) in mutes.into_values() {
            turned_on(&mut links, &device, |link| device::set_mute(link, muted));
        }

        links.retain(|_, turning| turning.used_at.elapsed() < kept_for);
    }
}

fn turned_on(
    links: &mut BTreeMap<SocketAddr, Turning>,
    device: &Device,
    turn: impl FnOnce(&Link) -> Result<()>,
) {
    let stale = links
        .get(&device.at())
        .is_some_and(|turning| !turning.link.is_alive());

    if stale {
        links.remove(&device.at());
    }

    let turning = match links.entry(device.at()) {
        Entry::Occupied(held) => held.into_mut(),
        Entry::Vacant(free) => match Link::connect(device.at()) {
            Ok(link) => free.insert(Turning {
                link,
                used_at: Instant::now(),
            }),

            Err(error) => {
                tracing::warn!(%error, receiver = %device.id(), "a Cast receiver's volume could not be turned");
                return;
            }
        },
    };

    turning.used_at = Instant::now();

    if let Err(error) = turn(&turning.link) {
        tracing::warn!(%error, receiver = %device.id(), "a Cast receiver's volume could not be turned");
        links.remove(&device.at());
    }
}

#[cfg(test)]
mod tests {
    use crossbeam_channel::TryRecvError;
    use resonate_audio::NodeName;

    use super::*;

    const STOPPED_WITHIN: Duration = Duration::from_millis(200);

    const QUIET_FOR: Duration = Duration::from_millis(400);

    const ID: &str = "0f1e2d3c4b5a69788796a5b4c3d2e1f0";

    const FULLNAME: &str = "Fake-speaker._googlecast._tcp.local.";

    fn address() -> SocketAddr {
        SocketAddr::from(([192, 168, 1, 20], 8009))
    }

    fn heard() -> Found {
        Found {
            id: CastId::new(ID),
            name: "Fake speaker".to_owned(),
            at: address(),
        }
    }

    fn browsing() -> Searching {
        Searching {
            finding: Finding::Listed(Vec::new()),
            within: Duration::from_millis(100),
            serving_on: IpAddr::V4(Ipv4Addr::LOCALHOST),
        }
    }

    fn casting_holding_the_address() -> Casting {
        let casting = Casting::resting(browsing()).expect("rests");

        casting
            .shared
            .located
            .lock()
            .given
            .insert(Given::Address(address()));
        casting
            .shared
            .admit(Device::held_unreached(Found::at(address())), None, true);
        casting
    }

    fn the_receiver(casting: &Casting) -> SinkInfo {
        let mut sinks = casting.sinks();

        assert_eq!(sinks.len(), 1);
        sinks.remove(0)
    }

    fn browse_running(
        casting: &Casting,
        browsing: flume::Receiver<ServiceEvent>,
    ) -> (flume::Sender<Signal>, thread::JoinHandle<()>) {
        let (stop, stopped) = flume::unbounded();
        let shared = Arc::clone(&casting.shared);

        let running = thread::spawn(move || shared.browse_until(&stopped, Some(&browsing)));

        (stop, running)
    }

    fn joined_within(running: thread::JoinHandle<()>, within: Duration) -> bool {
        let by = Instant::now() + within;

        while Instant::now() < by {
            if running.is_finished() {
                return running.join().is_ok();
            }

            thread::sleep(Duration::from_millis(5));
        }
        false
    }

    #[test]
    fn a_browse_hearing_nothing_stays_asleep_and_stops_at_once_when_told() {
        let casting = Casting::resting(browsing()).expect("rests");
        let (_events, browsing) = flume::unbounded();

        let (stop, running) = browse_running(&casting, browsing);

        thread::sleep(QUIET_FOR);

        assert!(!running.is_finished());

        let told = Instant::now();

        stop.send(Signal::Stop).expect("the browse listens");

        assert!(
            joined_within(running, STOPPED_WITHIN),
            "{:?}",
            told.elapsed()
        );
    }

    #[test]
    fn a_browse_whose_stop_is_dropped_ends_at_once() {
        let casting = Casting::resting(browsing()).expect("rests");
        let (_events, browsing) = flume::unbounded();

        let (stop, running) = browse_running(&casting, browsing);

        drop(stop);

        assert!(joined_within(running, STOPPED_WITHIN));
    }

    #[test]
    fn a_browse_whose_daemon_is_gone_ends_at_once() {
        let casting = Casting::resting(browsing()).expect("rests");
        let (events, browsing) = flume::unbounded();

        let (_stop, running) = browse_running(&casting, browsing);

        drop(events);

        assert!(joined_within(running, STOPPED_WITHIN));
    }

    #[test]
    fn a_browse_takes_an_event_the_moment_it_arrives() {
        let casting = Casting::resting(browsing()).expect("rests");
        let (events, browsing) = flume::unbounded();

        let (stop, running) = browse_running(&casting, browsing);

        events
            .send(ServiceEvent::ServiceRemoved(
                CAST_SERVICE.to_owned(),
                FULLNAME.to_owned(),
            ))
            .expect("the browse listens");
        thread::sleep(QUIET_FOR);

        assert!(!running.is_finished());

        stop.send(Signal::Stop).expect("the browse listens");

        assert!(joined_within(running, STOPPED_WITHIN));
    }

    #[test]
    fn receivers_resolved_past_the_cap_are_passed_over_without_being_reached() {
        let casting = Casting::resting(browsing()).expect("rests");

        for number in 0..RECEIVERS_AT_MOST {
            let at = SocketAddr::from(([192, 168, 2, 1], 9000 + number as u16));
            let found = Found {
                id: CastId::new(format!("{number:032x}")),
                name: format!("Speaker {number}"),
                at,
            };

            casting.shared.admit(
                Device::held_unreached(found),
                Some(format!("n{number}")),
                false,
            );
        }

        casting.shared.reach(
            Found {
                id: CastId::new("f".repeat(32)),
                name: "One too many".to_owned(),
                at: SocketAddr::from(([192, 168, 3, 1], 8009)),
            },
            Some("Too-many._googlecast._tcp.local.".to_owned()),
        );

        assert_eq!(casting.sinks().len(), RECEIVERS_AT_MOST);
        assert_eq!(casting.shared.known.lock().named.len(), RECEIVERS_AT_MOST);
    }

    #[test]
    fn a_receiver_the_browse_stops_hearing_keeps_the_name_it_was_given_while_its_address_is_held() {
        let casting = casting_holding_the_address();
        let by_id = NodeName::new(format!("cast:{ID}"));
        let by_address = NodeName::new(format!("cast:{}", CastId::at(address())));

        casting.shared.reach(heard(), Some(FULLNAME.to_owned()));

        let changes = Neighbours::subscribe(&casting);
        let named = the_receiver(&casting);

        casting.shared.forget(FULLNAME);

        let kept = the_receiver(&casting);

        assert_eq!(named.name, by_id);
        assert_eq!(kept, named);
        assert_eq!(kept.aliases, std::slice::from_ref(&by_address));
        assert!(kept.is_named(&by_id));
        assert!(kept.is_named(&by_address));
        assert_eq!(changes.try_recv(), Err(TryRecvError::Empty));
    }

    #[test]
    fn a_receiver_the_browse_stopped_hearing_is_heard_again_under_the_same_name_and_sink() {
        let casting = casting_holding_the_address();

        casting.shared.reach(heard(), Some(FULLNAME.to_owned()));

        let named = the_receiver(&casting);

        casting.shared.forget(FULLNAME);

        let changes = Neighbours::subscribe(&casting);

        casting.shared.reach(heard(), Some(FULLNAME.to_owned()));

        assert_eq!(the_receiver(&casting), named);
        assert_eq!(changes.try_recv(), Err(TryRecvError::Empty));
    }

    #[test]
    fn a_receiver_the_browse_stopped_hearing_goes_with_its_address() {
        let casting = casting_holding_the_address();

        casting.shared.reach(heard(), Some(FULLNAME.to_owned()));

        let named = the_receiver(&casting);

        casting.shared.forget(FULLNAME);

        let changes = Neighbours::subscribe(&casting);

        casting.unlocate(address());

        assert!(casting.sinks().is_empty());
        assert_eq!(changes.try_recv(), Ok(SinkChange::Removed(named.id)));
    }

    #[test]
    fn a_receiver_only_the_browse_held_goes_when_the_browse_stops_hearing_it() {
        let casting = Casting::resting(browsing()).expect("rests");

        casting.shared.admit(
            Device::held_unreached(heard()),
            Some(FULLNAME.to_owned()),
            false,
        );

        let named = the_receiver(&casting);
        let changes = Neighbours::subscribe(&casting);

        casting.shared.forget(FULLNAME);

        assert!(casting.sinks().is_empty());
        assert_eq!(changes.try_recv(), Ok(SinkChange::Removed(named.id)));
    }

    fn hanging_up() -> SocketAddr {
        let listener = std::net::TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).expect("a port");
        let at = listener.local_addr().expect("the port's address");

        thread::spawn(move || listener.incoming().for_each(drop));
        at
    }

    fn record_at(at: SocketAddr, number: usize) -> Found {
        Found {
            id: CastId::new(format!("{number:032x}")),
            name: format!("Speaker {number}"),
            at,
        }
    }

    #[test]
    fn an_attempt_counts_within_the_cap_until_it_is_proved_and_is_not_made_again_meanwhile() {
        let casting = Casting::resting(browsing()).expect("rests");

        for number in 0..RECEIVERS_AT_MOST - 1 {
            let at = SocketAddr::from(([192, 168, 2, 1], 9000 + number as u16));

            casting
                .shared
                .admit(Device::held_unreached(record_at(at, number)), None, false);
        }

        let (first, second) = (hanging_up(), hanging_up());

        casting.shared.reach(record_at(first, 100), None);
        casting.shared.reach(record_at(second, 101), None);

        let tried: Vec<SocketAddr> = casting
            .shared
            .known
            .lock()
            .unproved
            .keys()
            .copied()
            .collect();

        assert_eq!(tried, [first]);
        assert_eq!(casting.sinks().len(), RECEIVERS_AT_MOST - 1);

        let long_ago = Instant::now()
            .checked_sub(UNPROVED_FOR)
            .expect("a moment long enough ago");

        casting.shared.known.lock().unproved.insert(first, long_ago);
        casting.shared.reach(record_at(second, 101), None);

        let tried: Vec<SocketAddr> = casting
            .shared
            .known
            .lock()
            .unproved
            .keys()
            .copied()
            .collect();

        assert_eq!(tried, [second]);
    }

    #[test]
    fn a_receiver_held_elsewhere_moves_only_to_an_address_answering_as_it_or_once_its_own_is_silent()
     {
        let held = Arc::new(Device::held_unreached(heard()).presenting(b"the receiver's own"));
        let moved = Found {
            at: SocketAddr::from(([192, 168, 1, 21], 8009)),
            ..heard()
        };
        let itself = Device::held_unreached(moved.clone()).presenting(b"the receiver's own");
        let another = Device::held_unreached(moved.clone()).presenting(b"another's");
        let anonymous = Device::held_unreached(moved);

        let browsed = Elsewhere {
            held: Arc::clone(&held),
            addressed: false,
        };
        let given = Elsewhere {
            held,
            addressed: true,
        };

        assert!(browsed.moves_to(&itself, || true));
        assert!(!browsed.moves_to(&another, || true));
        assert!(!browsed.moves_to(&anonymous, || true));
        assert!(browsed.moves_to(&another, || false));
        assert!(!given.moves_to(&itself, || false));
    }
}
