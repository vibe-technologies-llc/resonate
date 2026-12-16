use std::{
    cell::RefCell,
    fmt,
    num::NonZeroUsize,
    path::{Path, PathBuf},
    sync::Arc,
    thread,
};

use resonate_library::{
    Cancelling, EnrichOptions, EnrichProgress, EnrichStats, EnrichSummary, Fingerprinters, Library,
    Outcome, PassHandle, PollOptions, PollProgress, PollStats, PollSummary, Reference,
    ScanObserver, ScanOptions, ScanProgress, ScanStats, ScanSummary, Stopped,
};
use resonate_providers::Providers;
use serde::Deserialize;
use serde_json::{Value, json};

use crate::{Error, Result, error::said};

const MOST_ROOTS: usize = 64;

pub struct Lookups {
    pub reference: Option<Arc<dyn Reference>>,
    pub fingerprinters: Arc<Fingerprinters>,
    pub providers: Arc<Providers>,
    pub studies: bool,
    pub lyrics: bool,
    pub after_a_scan: bool,
}

impl Lookups {
    pub fn none() -> Self {
        Self {
            reference: None,
            fingerprinters: Arc::new(Fingerprinters::none()),
            providers: Arc::new(Providers::none()),
            studies: EnrichOptions::default().studies,
            lyrics: EnrichOptions::default().lyrics,
            after_a_scan: false,
        }
    }
}

#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Pass {
    Scan,
    Lookup,
    Poll,
}

impl Pass {
    pub const ALL: [Self; 3] = [Self::Scan, Self::Lookup, Self::Poll];

    pub const fn name(self) -> &'static str {
        match self {
            Self::Scan => "scan",
            Self::Lookup => "lookup",
            Self::Poll => "poll",
        }
    }
}

impl fmt::Display for Pass {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.name())
    }
}

trait Told {
    fn told(&self) -> Value;
}

impl Told for ScanStats {
    fn told(&self) -> Value {
        json!({
            "discovered": self.discovered,
            "processed": self.processed,
            "added": self.added,
            "updated": self.updated,
            "moved": self.moved,
            "removed": self.removed,
            "failed": self.failed.total(),
        })
    }
}

impl Told for EnrichStats {
    fn told(&self) -> Value {
        Value::Object(
            Outcome::ALL
                .into_iter()
                .map(|outcome| (outcome.key().to_owned(), json!(self.of(outcome))))
                .collect(),
        )
    }
}

impl Told for PollStats {
    fn told(&self) -> Value {
        json!({
            "asked": self.asked,
            "offered": self.offered,
            "kept": self.kept,
            "unkept": self.unkept,
            "nothing": self.nothing,
            "refused": self.refused,
            "late": self.late,
        })
    }
}

trait Watched: Cancelling + 'static {
    type Stats: Told;

    fn now(&self) -> Self::Stats;
}

impl Watched for ScanProgress {
    type Stats = ScanStats;

    fn now(&self) -> ScanStats {
        self.snapshot()
    }
}

impl Watched for EnrichProgress {
    type Stats = EnrichStats;

    fn now(&self) -> EnrichStats {
        self.snapshot()
    }
}

impl Watched for PollProgress {
    type Stats = PollStats;

    fn now(&self) -> PollStats {
        self.snapshot()
    }
}

trait Ended {
    fn told(&self) -> Value;

    fn ran_to_its_end(&self) -> bool;
}

impl Ended for ScanSummary {
    fn told(&self) -> Value {
        json!({ "stats": self.stats.told(), "cancelled": self.cancelled })
    }

    fn ran_to_its_end(&self) -> bool {
        !self.cancelled
    }
}

impl Ended for EnrichSummary {
    fn ran_to_its_end(&self) -> bool {
        !self.cancelled
    }

    fn told(&self) -> Value {
        let mut told = json!({ "stats": self.stats.told(), "cancelled": self.cancelled });

        match self.stopped_by {
            Some(Stopped::Unreached(op)) => {
                told["stopped_by"] = json!("unreached");
                told["stopped_asking_for"] = json!(format!("{op:?}"));
            }

            Some(Stopped::RefusedInARow(op)) => {
                told["stopped_by"] = json!("refused_in_a_row");
                told["stopped_asking_for"] = json!(format!("{op:?}"));
            }

            Some(Stopped::Offline) => told["stopped_by"] = json!("offline"),
            Some(Stopped::Metered) => told["stopped_by"] = json!("metered"),
            None => {}
        }
        told
    }
}

impl Ended for PollSummary {
    fn told(&self) -> Value {
        json!({ "stats": self.stats.told(), "cancelled": self.cancelled })
    }

    fn ran_to_its_end(&self) -> bool {
        !self.cancelled
    }
}

enum Slot<Progress, Summary> {
    Idle,
    Running(PassHandle<Progress, Summary>),
    Finished { told: Value, whole: bool },
}

impl<Progress: Watched, Summary: Ended> Slot<Progress, Summary> {
    fn settled(&mut self) {
        let finished = matches!(self, Self::Running(handle) if handle.is_finished());

        if finished {
            self.joined();
        }
    }

    fn joined(&mut self) {
        let Self::Running(handle) = std::mem::replace(self, Self::Idle) else {
            return;
        };

        *self = match handle.join() {
            Ok(summary) => {
                let mut told = summary.told();

                told["state"] = json!("finished");
                Self::Finished {
                    told,
                    whole: summary.ran_to_its_end(),
                }
            }

            Err(error) => Self::Finished {
                told: json!({ "state": "failed", "error": said(&error) }),
                whole: false,
            },
        };
    }

    fn state(&mut self) -> Value {
        self.settled();
        match self {
            Self::Idle => json!({ "state": "idle" }),
            Self::Running(handle) => json!({
                "state": "running",
                "progress": handle.progress().now().told(),
            }),
            Self::Finished { told, .. } => told.clone(),
        }
    }

    fn ran_whole(&mut self) -> Option<bool> {
        self.settled();
        match self {
            Self::Idle | Self::Running(_) => None,
            Self::Finished { whole, .. } => Some(*whole),
        }
    }

    fn is_running(&mut self) -> bool {
        self.settled();
        matches!(self, Self::Running(_))
    }

    fn stop(&self) {
        if let Self::Running(handle) = self {
            handle.cancel();
        }
    }
}

struct Running {
    scan: Slot<ScanProgress, ScanSummary>,
    lookup: Slot<EnrichProgress, EnrichSummary>,
    poll: Slot<PollProgress, PollSummary>,
    lookup_owed: bool,
}

impl Running {
    fn state(&mut self, pass: Pass) -> Value {
        match pass {
            Pass::Scan => self.scan.state(),
            Pass::Lookup => self.lookup.state(),
            Pass::Poll => self.poll.state(),
        }
    }

    fn is_running(&mut self, pass: Pass) -> bool {
        match pass {
            Pass::Scan => self.scan.is_running(),
            Pass::Lookup => self.lookup.is_running(),
            Pass::Poll => self.poll.is_running(),
        }
    }

    fn stop(&self, pass: Pass) {
        match pass {
            Pass::Scan => self.scan.stop(),
            Pass::Lookup => self.lookup.stop(),
            Pass::Poll => self.poll.stop(),
        }
    }
}

pub struct Passes {
    lookups: Lookups,
    scan_observer: Option<Arc<dyn ScanObserver>>,
    running: RefCell<Running>,
}

impl Passes {
    pub fn over(lookups: Lookups) -> Self {
        Self {
            lookups,
            scan_observer: None,
            running: RefCell::new(Running {
                scan: Slot::Idle,
                lookup: Slot::Idle,
                poll: Slot::Idle,
                lookup_owed: false,
            }),
        }
    }

    #[must_use]
    pub(crate) fn observing_scans(mut self, observer: Option<Arc<dyn ScanObserver>>) -> Self {
        self.scan_observer = observer;
        self
    }

    pub(crate) fn scan_observer(&self) -> Option<Arc<dyn ScanObserver>> {
        self.scan_observer.clone()
    }

    fn free(&self, pass: Pass) -> Result<()> {
        if self.running.borrow_mut().is_running(pass) {
            return Err(Error::AlreadyRunning { pass });
        }
        Ok(())
    }

    pub(crate) fn scan(&self, library: &Library, asked: &ScanAsked) -> Result<Value> {
        let roots = asked.roots.as_slice();

        self.free(Pass::Scan)?;

        if let Some(missing) = roots.iter().find(|root| !root.is_dir()) {
            return Err(Error::NoSuchFolder {
                path: missing.clone(),
            });
        }

        Self::admit(library, roots)?;

        let options = ScanOptions {
            roots: roots.to_vec(),
            incremental: !asked.full,
            follow_symlinks: asked.follow_links,
            extract_cover_art: true,
            workers: thread::available_parallelism().unwrap_or(NonZeroUsize::MIN),
        };
        let handle = match &self.scan_observer {
            Some(observer) => library.scan_observed(options, Arc::clone(observer))?,
            None => library.scan(options)?,
        };
        let looks_up_after = self.lookups.after_a_scan && self.lookups.reference.is_some();
        let mut running = self.running.borrow_mut();

        running.scan = Slot::Running(handle);
        running.lookup_owed = looks_up_after;
        drop(running);

        let walked: Vec<PathBuf> = if roots.is_empty() {
            library.roots()?
        } else {
            roots.to_vec()
        };
        Ok(json!({
            "started": Pass::Scan.name(),
            "roots": walked.iter().map(|root| spoken(root)).collect::<Vec<_>>(),
            "full": asked.full,
            "follow_links": asked.follow_links,
            "lookup_after": looks_up_after,
        }))
    }

    pub(crate) fn carry_on(&self, library: &Library) {
        let mut running = self.running.borrow_mut();

        if !running.lookup_owed {
            return;
        }

        let Some(whole) = running.scan.ran_whole() else {
            return;
        };

        running.lookup_owed = false;
        drop(running);

        if !whole {
            return;
        }

        if let Err(error) = self.look_up(library, false) {
            tracing::warn!(error = %said(&error), "the lookup a scan hands over to did not start");
        }
    }

    fn admit(library: &Library, roots: &[PathBuf]) -> Result<()> {
        let held = library.roots()?;
        let mut kept = held.clone();

        for root in roots {
            let canonical = root
                .canonicalize()
                .map_err(|_| Error::NoSuchFolder { path: root.clone() })?;

            if canonical.parent().is_none() {
                return Err(Error::FilesystemRoot { path: canonical });
            }

            if !kept.contains(&canonical) {
                kept.push(canonical);
            }
        }

        if kept.len() > MOST_ROOTS && kept.len() > held.len() {
            return Err(Error::TooManyRoots {
                held: held.len(),
                limit: MOST_ROOTS,
            });
        }
        Ok(())
    }

    pub(crate) fn forget_folder(&self, library: &Library, folder: &Path) -> Result<Value> {
        if !library.remove_root(folder)? {
            return Err(Error::NotARoot {
                path: folder.to_path_buf(),
            });
        }

        Ok(json!({
            "forgotten": spoken(folder),
            "roots": library.roots()?.iter().map(|root| spoken(root)).collect::<Vec<_>>(),
        }))
    }

    pub(crate) fn reference(&self) -> Result<&dyn Reference> {
        self.lookups.reference.as_deref().ok_or(Error::NoReference)
    }

    pub(crate) fn look_up(&self, library: &Library, refresh: bool) -> Result<Value> {
        self.free(Pass::Lookup)?;

        let reference = self.lookups.reference.clone().ok_or(Error::NoReference)?;

        let left = if refresh {
            None
        } else {
            library.unfinished_enrichment()?
        };
        let refreshing = left.as_ref().map_or(refresh, |left| left.refresh);
        let handle = library.enrich(
            reference,
            Arc::clone(&self.lookups.fingerprinters),
            EnrichOptions {
                refresh: refreshing,
                studies: self.lookups.studies,
                lyrics: self.lookups.lyrics,
                ..EnrichOptions::default()
            },
        )?;

        self.running.borrow_mut().lookup = Slot::Running(handle);

        Ok(json!({
            "started": Pass::Lookup.name(),
            "refresh": refreshing,
            "carrying_on": left.is_some(),
        }))
    }

    pub(crate) fn poll(&self, library: &Library, again: bool) -> Result<Value> {
        self.free(Pass::Poll)?;

        let options = if again {
            PollOptions::ASKING_EVERY_WANT
        } else {
            PollOptions::default()
        };
        let handle = library.poll(Arc::clone(&self.lookups.providers), options)?;

        self.running.borrow_mut().poll = Slot::Running(handle);

        Ok(json!({
            "started": Pass::Poll.name(),
            "a_provider_is_registered": self.lookups.providers.has_a_source(),
        }))
    }

    pub(crate) fn states(&self) -> Value {
        let mut running = self.running.borrow_mut();
        let mut states = serde_json::Map::new();

        for pass in Pass::ALL {
            states.insert(pass.name().to_owned(), running.state(pass));
        }
        Value::Object(states)
    }

    pub(crate) fn stop(&self, pass: Pass) -> Value {
        let mut running = self.running.borrow_mut();

        running.stop(pass);
        running.state(pass)
    }

    pub fn drain(&self) {
        let mut running = self.running.borrow_mut();

        running.lookup_owed = false;
        running.scan.stop();
        running.lookup.stop();
        running.poll.stop();
        running.scan.joined();
        running.lookup.joined();
        running.poll.joined();
    }
}

impl Drop for Passes {
    fn drop(&mut self) {
        self.drain();
    }
}

pub(crate) struct ScanAsked {
    pub(crate) roots: Vec<PathBuf>,
    pub(crate) full: bool,
    pub(crate) follow_links: bool,
}

fn spoken(path: &Path) -> String {
    path.display().to_string()
}
