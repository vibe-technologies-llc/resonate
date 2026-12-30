use std::{
    collections::VecDeque,
    fs,
    net::{Ipv4Addr, SocketAddr},
    process::Command as Process,
    sync::Arc,
    thread::{self, JoinHandle},
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

use parking_lot::{Condvar, Mutex};
use resonate_core::SourceId;
use resonate_providers::{Error, ProviderOp, Result};

use super::{
    launch::Launch,
    mirror::Mirror,
    prefs::prefs_written,
    reaped::{Reaped, stopped_for_good},
    socket::{Command, Event, Socket},
    sweep,
};
use crate::SCHEME;

const SUPERVISOR_THREAD: &str = "resonate-soloist";
const EXPIRED_EXIT_CODE: i32 = 10;
const PORT_FILE: &str = "ws.port";
const ADDRESS_FILE: &str = "ws.addr";
const QUEUE_LIMIT: u8 = 10;
const POLLED_EVERY: Duration = Duration::from_millis(20);
const CONNECTED_WITHIN: Duration = Duration::from_secs(2);
const EXIT_AWAITED_AFTER_A_LOST_SOCKET: Duration = Duration::from_millis(500);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Running {
    Stopped,
    Starting,
    Pairing,
    Ready,
    Expired,
    Failed,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Timings {
    pub ended_within: Duration,
    pub port_written_within: Duration,
    pub restarted_after: Duration,
    pub restarts_at_most: usize,
    pub restarts_counted_over: Duration,
}

impl Default for Timings {
    fn default() -> Self {
        Self {
            ended_within: Duration::from_secs(3),
            port_written_within: Duration::from_secs(10),
            restarted_after: Duration::from_secs(2),
            restarts_at_most: 3,
            restarts_counted_over: Duration::from_secs(5 * 60),
        }
    }
}

struct State {
    running: Running,
    mirror: Mirror,
    generation: u64,
    connected: bool,
    launch: Launch,
    launches: u64,
    stopping: bool,
    outbox: VecDeque<Command>,
}

struct Shared {
    state: Mutex<State>,
    changed: Condvar,
    timings: Timings,
}

enum Interruption {
    Stop,
    Relaunch,
}

enum Outcome {
    Stopped,
    Relaunched,
    Expired,
    Failed,
}

impl Shared {
    fn changed_by(&self, change: impl FnOnce(&mut State)) {
        let mut state = self.state.lock();

        change(&mut state);
        state.generation += 1;
        self.changed.notify_all();
    }

    fn interruption(&self, launches: u64) -> Option<Interruption> {
        let state = self.state.lock();

        if state.stopping {
            Some(Interruption::Stop)
        } else if state.launches != launches {
            Some(Interruption::Relaunch)
        } else {
            None
        }
    }

    fn interrupted_within(&self, launches: u64, within: Option<Duration>) -> Option<Interruption> {
        let deadline = within.and_then(|within| Instant::now().checked_add(within));
        let mut state = self.state.lock();

        while !state.stopping && state.launches == launches {
            match deadline {
                Some(deadline) => {
                    if self.changed.wait_until(&mut state, deadline).timed_out() {
                        break;
                    }
                }

                None => self.changed.wait(&mut state),
            }
        }

        if state.stopping {
            Some(Interruption::Stop)
        } else if state.launches != launches {
            Some(Interruption::Relaunch)
        } else {
            None
        }
    }

    fn running_as(&self, running: Running) {
        self.changed_by(|state| {
            state.running = running;

            if matches!(
                running,
                Running::Starting | Running::Stopped | Running::Expired | Running::Failed
            ) {
                state.mirror = Mirror::default();
                state.connected = false;
                state.outbox.clear();
            }
        });
    }
}

struct Inner {
    shared: Arc<Shared>,
    supervisor: Mutex<Option<JoinHandle<()>>>,
}

impl Inner {
    fn stopped(&self) {
        self.shared.changed_by(|state| state.stopping = true);

        let supervisor = self.supervisor.lock().take();

        if let Some(supervisor) = supervisor
            && supervisor.thread().id() != thread::current().id()
        {
            let _ = supervisor.join();
        }
    }
}

impl Drop for Inner {
    fn drop(&mut self) {
        self.stopped();
    }
}

#[derive(Clone)]
pub struct Soloist {
    inner: Arc<Inner>,
}

fn provider() -> SourceId {
    SourceId::new(SCHEME).expect("a source name that is usable")
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| {
            u64::try_from(since.as_millis()).unwrap_or(u64::MAX)
        })
}

impl Soloist {
    pub fn started(launch: Launch) -> Result<Self> {
        Self::started_with(launch, Timings::default())
    }

    pub fn started_with(launch: Launch, timings: Timings) -> Result<Self> {
        let shared = Arc::new(Shared {
            state: Mutex::new(State {
                running: Running::Starting,
                mirror: Mirror::default(),
                generation: 0,
                connected: false,
                launch,
                launches: 0,
                stopping: false,
                outbox: VecDeque::new(),
            }),
            changed: Condvar::new(),
            timings,
        });

        let supervised = Arc::clone(&shared);
        let supervisor = thread::Builder::new()
            .name(SUPERVISOR_THREAD.to_owned())
            .spawn(move || supervise(&supervised))
            .map_err(|source| Error::Io {
                provider: provider(),
                op: ProviderOp::Control,
                source,
            })?;

        Ok(Self {
            inner: Arc::new(Inner {
                shared,
                supervisor: Mutex::new(Some(supervisor)),
            }),
        })
    }

    #[must_use]
    pub fn running(&self) -> Running {
        self.inner.shared.state.lock().running
    }

    #[must_use]
    pub fn device(&self) -> String {
        self.inner.shared.state.lock().launch.device.clone()
    }

    #[must_use]
    pub fn mirror(&self) -> Mirror {
        self.inner.shared.state.lock().mirror.clone()
    }

    pub fn send(&self, command: Command) -> Result<()> {
        let shared = &self.inner.shared;
        let mut state = shared.state.lock();

        if state.running != Running::Ready {
            return Err(Error::NotPaired {
                provider: provider(),
            });
        }

        if !state.connected {
            return Err(Error::Busy {
                provider: provider(),
                op: ProviderOp::Control,
            });
        }

        state.outbox.push_back(command);
        Ok(())
    }

    pub fn relaunched(&self, launch: Launch) {
        self.inner.shared.changed_by(|state| {
            let given_up = matches!(state.running, Running::Expired | Running::Failed);

            if !state.stopping && (given_up || state.launch != launch) {
                state.launch = launch;
                state.launches += 1;
            }
        });
    }

    pub fn stopped(&self) {
        self.inner.stopped();
    }

    #[must_use]
    pub fn changed_since(&self, seen: u64, within: Duration) -> u64 {
        let shared = &self.inner.shared;
        let deadline = Instant::now() + within;
        let mut state = shared.state.lock();

        while state.generation <= seen {
            if shared.changed.wait_until(&mut state, deadline).timed_out() {
                break;
            }
        }

        state.generation
    }
}

fn supervise(shared: &Shared) {
    let timings = shared.timings;
    let mut failures: VecDeque<Instant> = VecDeque::new();

    loop {
        let (launch, launches) = {
            let state = shared.state.lock();

            if state.stopping {
                break;
            }
            (state.launch.clone(), state.launches)
        };

        let parked = match run(shared, &launch, launches) {
            Outcome::Stopped => break,

            Outcome::Relaunched => {
                failures.clear();
                continue;
            }

            Outcome::Expired => {
                shared.running_as(Running::Expired);
                true
            }

            Outcome::Failed => {
                failures.retain(|failed| failed.elapsed() < timings.restarts_counted_over);
                failures.push_back(Instant::now());

                if failures.len() > timings.restarts_at_most {
                    shared.running_as(Running::Failed);
                    true
                } else {
                    shared.running_as(Running::Starting);
                    false
                }
            }
        };

        let wait = (!parked).then_some(timings.restarted_after);

        match shared.interrupted_within(launches, wait) {
            Some(Interruption::Stop) => break,
            Some(Interruption::Relaunch) => failures.clear(),
            None => {}
        }
    }

    shared.running_as(Running::Stopped);
}

fn run(shared: &Shared, launch: &Launch, launches: u64) -> Outcome {
    let timings = shared.timings;

    if let Err(error) = private_folder(&launch.data).and_then(|()| private_folder(&launch.cache)) {
        tracing::warn!(%error, "soloist's folders could not be made");
        return Outcome::Failed;
    }

    sweep::ended(&launch.data, &launch.program, timings.ended_within);

    if let Err(error) = prefs_written(&launch.data, launch.quality, launch.normalise) {
        tracing::warn!(%error, "soloist's prefs could not be written");
        return Outcome::Failed;
    }

    let _ = fs::remove_file(launch.data.join(PORT_FILE));
    let _ = fs::remove_file(launch.data.join(ADDRESS_FILE));

    shared.running_as(Running::Starting);

    let mut process = Process::new(&launch.program);

    process.args(launch.arguments());

    let reaped = match Reaped::spawned(&mut process, &launch.key) {
        Ok(reaped) => reaped,

        Err(error) if stopped_for_good() => {
            tracing::debug!(%error, "soloist is not started past a stop");
            return Outcome::Stopped;
        }

        Err(error) => {
            tracing::warn!(%error, "soloist could not be started");
            return Outcome::Failed;
        }
    };

    sweep::written(&launch.data, reaped.pid(), &launch.program);

    let outcome = served(shared, launch, launches, &reaped);

    reaped.ended_within(timings.ended_within);
    sweep::forgotten(&launch.data);
    outcome
}

enum Over {
    Interrupted(Interruption),
    Exited(Option<i32>),
    Lost,
}

fn served(shared: &Shared, launch: &Launch, launches: u64, reaped: &Reaped) -> Outcome {
    let over = match connected(shared, launch, launches, reaped) {
        Ok(socket) => listened(shared, launches, reaped, socket),
        Err(over) => over,
    };

    let over = match over {
        Over::Lost => exit_awaited(reaped).map_or(Over::Lost, Over::Exited),
        other => other,
    };

    match over {
        Over::Interrupted(Interruption::Stop) => Outcome::Stopped,
        Over::Interrupted(Interruption::Relaunch) => Outcome::Relaunched,
        _ if stopped_for_good() => Outcome::Stopped,
        Over::Exited(Some(EXPIRED_EXIT_CODE)) => Outcome::Expired,
        Over::Exited(_) | Over::Lost => Outcome::Failed,
    }
}

#[cfg(unix)]
fn private_folder(folder: &std::path::Path) -> std::io::Result<()> {
    use std::os::unix::fs::DirBuilderExt as _;

    fs::DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(folder)
}

#[cfg(not(unix))]
fn private_folder(folder: &std::path::Path) -> std::io::Result<()> {
    fs::create_dir_all(folder)
}

fn exit_awaited(reaped: &Reaped) -> Option<Option<i32>> {
    let began = Instant::now();

    loop {
        if let Ok(Some(status)) = reaped.exit() {
            return Some(status.code());
        }

        if began.elapsed() >= EXIT_AWAITED_AFTER_A_LOST_SOCKET {
            return None;
        }

        thread::sleep(POLLED_EVERY);
    }
}

fn checked(shared: &Shared, launches: u64, reaped: &Reaped) -> Option<Over> {
    if let Some(interruption) = shared.interruption(launches) {
        return Some(Over::Interrupted(interruption));
    }

    match reaped.exit() {
        Ok(None) => None,
        Ok(Some(status)) => Some(Over::Exited(status.code())),
        Err(_) => Some(Over::Lost),
    }
}

fn port_written(data: &std::path::Path) -> Option<u16> {
    fs::read_to_string(data.join(PORT_FILE))
        .ok()?
        .trim()
        .parse()
        .ok()
        .filter(|port| *port != 0)
}

fn connected(
    shared: &Shared,
    launch: &Launch,
    launches: u64,
    reaped: &Reaped,
) -> std::result::Result<Socket, Over> {
    let deadline = Instant::now() + shared.timings.port_written_within;

    loop {
        if let Some(over) = checked(shared, launches, reaped) {
            return Err(over);
        }

        if Instant::now() >= deadline {
            tracing::warn!("soloist wrote no port in time");
            return Err(Over::Lost);
        }

        if let Some(port) = port_written(&launch.data) {
            let addr = SocketAddr::from((Ipv4Addr::LOCALHOST, port));

            if let Ok(socket) = Socket::connect(addr, CONNECTED_WITHIN) {
                return Ok(socket);
            }
        }

        thread::sleep(POLLED_EVERY);
    }
}

fn listened(shared: &Shared, launches: u64, reaped: &Reaped, mut socket: Socket) -> Over {
    shared.changed_by(|state| {
        state.running = Running::Pairing;
        state.connected = true;
    });

    if socket
        .send(&Command::Auth)
        .and(socket.send(&Command::State))
        .is_err()
    {
        return Over::Lost;
    }

    loop {
        if let Some(over) = checked(shared, launches, reaped) {
            return over;
        }

        let outgoing: Vec<Command> = shared.state.lock().outbox.drain(..).collect();

        for command in &outgoing {
            if socket.send(command).is_err() {
                return Over::Lost;
            }
        }

        match socket.next(POLLED_EVERY) {
            Ok(Some(event)) => {
                if took(shared, &mut socket, event).is_err() {
                    return Over::Lost;
                }
            }

            Ok(None) => {}

            Err(error) => {
                tracing::debug!(%error, "soloist's socket ended");
                return Over::Lost;
            }
        }
    }
}

fn follow_ups(event: &Event) -> Vec<Command> {
    match event {
        Event::Status(_) => vec![Command::State],
        Event::Track(_) => vec![Command::State, Command::Queue { limit: QUEUE_LIMIT }],
        Event::Auth {
            logged_in: true, ..
        } => vec![Command::State],
        _ => Vec::new(),
    }
}

fn took(shared: &Shared, socket: &mut Socket, event: Event) -> Result<()> {
    let follow_ups = follow_ups(&event);
    let said_so = match &event {
        Event::Auth { logged_in, .. } => Some(*logged_in),
        _ => None,
    };

    shared.changed_by(|state| {
        state.mirror.apply(event, now_ms());

        if let Some(logged_in) = said_so {
            state.running = if logged_in {
                Running::Ready
            } else {
                Running::Pairing
            };
        }
    });

    follow_ups
        .iter()
        .try_for_each(|command| socket.send(command))
}
