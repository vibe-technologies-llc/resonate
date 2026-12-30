use std::{
    io::{self, BufRead, BufReader, Read},
    process::{Child, Command, ExitStatus, Stdio},
    sync::{Arc, Weak},
    thread,
    time::{Duration, Instant},
};

use parking_lot::Mutex;

use super::{launch::SoloistKey, sweep};

const DRAIN_THREAD: &str = "resonate-soloist-out";
const LOOKED_AT_EVERY: Duration = Duration::from_millis(10);
const LINE_BYTES_AT_MOST: u64 = 16 * 1024;
const STOPPED_WITHIN: Duration = Duration::from_secs(3);

struct Living {
    stopped: bool,
    children: Vec<Weak<Mutex<Child>>>,
}

static LIVING: Mutex<Living> = Mutex::new(Living {
    stopped: false,
    children: Vec::new(),
});

pub fn stop_soloist() {
    let children: Vec<Arc<Mutex<Child>>> = {
        let mut living = LIVING.lock();

        living.stopped = true;
        living
            .children
            .drain(..)
            .filter_map(|child| child.upgrade())
            .collect()
    };

    for child in &children {
        asked_to_end(child);
    }

    let began = Instant::now();

    for child in &children {
        while !has_exited(child) && began.elapsed() < STOPPED_WITHIN {
            thread::sleep(LOOKED_AT_EVERY);
        }

        if !has_exited(child) {
            let _ = child.lock().kill();
            let _ = child.lock().wait();
        }
    }
}

pub(super) fn stopped_for_good() -> bool {
    LIVING.lock().stopped
}

fn asked_to_end(child: &Mutex<Child>) {
    let mut child = child.lock();

    if matches!(child.try_wait(), Ok(None)) {
        sweep::asked_to_end(child.id());
    }
}

fn has_exited(child: &Mutex<Child>) -> bool {
    !matches!(child.lock().try_wait(), Ok(None))
}

pub(super) struct Reaped {
    child: Arc<Mutex<Child>>,
    pid: u32,
}

impl Reaped {
    pub(super) fn spawned(command: &mut Command, key: &SoloistKey) -> io::Result<Self> {
        let mut living = LIVING.lock();

        if living.stopped {
            return Err(io::ErrorKind::Interrupted.into());
        }

        without_a_console_window(command);
        command
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());

        let mut child = command.spawn()?;

        let pid = child.id();

        let draining = child
            .stdout
            .take()
            .map(|stdout| drained(stdout, key.clone()))
            .into_iter()
            .chain(
                child
                    .stderr
                    .take()
                    .map(|stderr| drained(stderr, key.clone())),
            )
            .collect::<io::Result<Vec<()>>>();

        if let Err(error) = draining {
            let _ = child.kill();
            let _ = child.wait();

            return Err(error);
        }

        let child = Arc::new(Mutex::new(child));

        living.children.retain(|held| held.strong_count() > 0);
        living.children.push(Arc::downgrade(&child));
        Ok(Self { child, pid })
    }

    pub(super) const fn pid(&self) -> u32 {
        self.pid
    }

    pub(super) fn exit(&self) -> io::Result<Option<ExitStatus>> {
        self.child.lock().try_wait()
    }

    pub(super) fn ended_within(&self, within: Duration) {
        asked_to_end(&self.child);

        let began = Instant::now();

        while !has_exited(&self.child) && began.elapsed() < within {
            thread::sleep(LOOKED_AT_EVERY);
        }

        let mut child = self.child.lock();

        if matches!(child.try_wait(), Ok(None)) {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

impl Drop for Reaped {
    fn drop(&mut self) {
        let mut child = self.child.lock();

        let _ = child.kill();
        let _ = child.wait();
    }
}

fn drained(stream: impl Read + Send + 'static, key: SoloistKey) -> io::Result<()> {
    thread::Builder::new()
        .name(DRAIN_THREAD.to_owned())
        .spawn(move || {
            let mut lines = BufReader::new(stream);
            let mut line = Vec::new();

            loop {
                line.clear();

                match lines
                    .by_ref()
                    .take(LINE_BYTES_AT_MOST)
                    .read_until(b'\n', &mut line)
                {
                    Ok(0) | Err(_) => return,

                    Ok(_) => {
                        let text = String::from_utf8_lossy(&line);
                        let shown = key.withheld_from(text.trim_end());

                        tracing::debug!(line = %shown, "soloist said");
                    }
                }
            }
        })
        .map(drop)
}

#[cfg(windows)]
fn without_a_console_window(command: &mut Command) {
    use std::os::windows::process::CommandExt;

    const CREATE_NO_WINDOW: u32 = 0x0800_0000;

    command.creation_flags(CREATE_NO_WINDOW);
}

#[cfg(not(windows))]
fn without_a_console_window(_command: &mut Command) {}
