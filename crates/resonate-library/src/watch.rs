use std::{
    collections::{BTreeMap, BTreeSet},
    path::{Path, PathBuf},
    sync::Arc,
    time::{Duration, Instant},
};

use notify::{
    ErrorKind, Event, EventKind, RecommendedWatcher, RecursiveMode, Watcher as _,
    event::{CreateKind, ModifyKind, RemoveKind, RenameMode},
};
use parking_lot::Mutex;

use crate::scan;

const DEFERRED_AT_MOST: Duration = Duration::from_secs(5 * 60);

const OUT_OF_WATCHES_TRIED_AGAIN_AT_MOST: Duration = Duration::from_secs(4 * 60 * 60);

fn wants_more_watches(error: &notify::Error) -> bool {
    matches!(error.kind, ErrorKind::MaxFilesWatch)
}

#[derive(Default)]
struct Moved {
    roots: BTreeSet<PathBuf>,
    last: Option<Instant>,
    since: Option<Instant>,
    gone: BTreeMap<PathBuf, Instant>,
}

impl Moved {
    fn carry(&mut self, left: Self) {
        self.roots.extend(left.roots);
        self.last = self.last.max(left.last);
        self.since = match (self.since, left.since) {
            (Some(held), Some(carried)) => Some(held.min(carried)),
            (held, carried) => held.or(carried),
        };

        for (path, heard) in left.gone {
            let at = self.gone.entry(path).or_insert(heard);

            *at = (*at).max(heard);
        }
    }

    fn changed(&mut self, roots: impl IntoIterator<Item = PathBuf>, at: Instant) {
        self.roots.extend(roots);
        self.last = Some(at);
        self.since.get_or_insert(at);
    }
}

enum Heard {
    Gone,
    Changed,
    Unread,
}

pub struct Overheard {
    roots: Vec<PathBuf>,
    moved: Mutex<Moved>,
}

impl Overheard {
    pub fn over(roots: &[PathBuf]) -> Self {
        Self {
            roots: roots.to_vec(),
            moved: Mutex::new(Moved::default()),
        }
    }

    pub fn hear(&self, event: &Event) {
        if event.need_rescan() {
            self.moved
                .lock()
                .changed(self.roots.iter().cloned(), Instant::now());
            return;
        }

        let heard = heard_as(event);

        if matches!(heard, Heard::Unread) {
            return;
        }

        let under: Vec<&PathBuf> = event
            .paths
            .iter()
            .filter(|path| self.root_of(path).is_some())
            .collect();

        if under.is_empty() {
            return;
        }

        let now = Instant::now();
        let mut moved = self.moved.lock();
        match heard {
            Heard::Gone => {
                for path in under {
                    moved.gone.insert(path.clone(), now);
                }
            }

            Heard::Changed => {
                let touched = under.iter().filter_map(|path| self.root_of(path)).cloned();

                moved.changed(touched, now);
            }

            Heard::Unread => {}
        }
    }

    pub fn has_pending(&self) -> bool {
        let moved = self.moved.lock();
        moved.last.is_some() || !moved.gone.is_empty()
    }

    pub fn settled(&self, quiet: Duration) -> Vec<PathBuf> {
        self.settled_or_deferred_too_long(quiet, DEFERRED_AT_MOST)
    }

    fn settled_or_deferred_too_long(&self, quiet: Duration, at_most: Duration) -> Vec<PathBuf> {
        let mut moved = self.moved.lock();

        let still = moved.last.is_some_and(|last| last.elapsed() >= quiet);
        let deferred_long =
            moved.last.is_some() && moved.since.is_some_and(|since| since.elapsed() >= at_most);

        if !still && !deferred_long {
            return Vec::new();
        }

        moved.last = None;
        moved.since = None;
        self.leave_to_the_scan_what_went_while_settling(&mut moved);
        std::mem::take(&mut moved.roots).into_iter().collect()
    }

    fn leave_to_the_scan_what_went_while_settling(&self, moved: &mut Moved) {
        let Moved { roots, gone, .. } = moved;

        gone.retain(|path, _| match self.root_of(path) {
            Some(root) => {
                roots.insert(root.clone());
                false
            }

            None => true,
        });
    }

    pub fn taken_away(&self, quiet: Duration) -> Vec<PathBuf> {
        let mut moved = self.moved.lock();

        if moved.last.is_some() {
            return Vec::new();
        }

        let still: Vec<PathBuf> = moved
            .gone
            .iter()
            .filter(|(_, heard)| heard.elapsed() >= quiet)
            .map(|(path, _)| path.clone())
            .collect();

        for path in &still {
            moved.gone.remove(path);
        }
        still
    }

    fn owe_a_look_at(&self, roots: Vec<PathBuf>) {
        if roots.is_empty() {
            return;
        }

        self.moved.lock().changed(roots, Instant::now());
    }

    fn root_of(&self, path: &Path) -> Option<&PathBuf> {
        self.roots.iter().find(|root| path.starts_with(root))
    }
}

pub struct RootsWatch {
    overheard: Arc<Overheard>,
    watcher: RecommendedWatcher,
    uncovered: Vec<PathBuf>,
    out_of_watches: bool,
}

impl RootsWatch {
    pub fn over(roots: &[PathBuf]) -> Option<Self> {
        let overheard = Arc::new(Overheard::over(roots));
        let heard = Arc::clone(&overheard);

        let watcher =
            notify::recommended_watcher(move |event: notify::Result<Event>| match event {
                Ok(event) => heard.hear(&event),
                Err(error) => tracing::debug!(%error, "a library folder's watch reported a fault"),
            });
        let mut watcher = match watcher {
            Ok(watcher) => watcher,

            Err(error) => {
                tracing::warn!(%error, "the library folders cannot be watched, so a file changed under them waits for a scan");
                return None;
            }
        };

        let mut uncovered = Vec::new();
        let mut out_of_watches = false;

        for root in roots {
            if let Err(error) = watcher.watch(root, RecursiveMode::Recursive) {
                out_of_watches |= wants_more_watches(&error);
                uncovered.push(root.clone());
                tracing::warn!(
                    %error,
                    root = %root.display(),
                    "a library folder cannot be watched, so a file changed under it waits for a scan"
                );
            }
        }

        Some(Self {
            overheard,
            watcher,
            uncovered,
            out_of_watches,
        })
    }

    pub fn over_again(roots: &[PathBuf]) -> Option<Self> {
        let laid = Self::over(roots)?;

        let covered = roots
            .iter()
            .filter(|root| !laid.uncovered.contains(root))
            .cloned()
            .collect();

        laid.overheard.owe_a_look_at(covered);
        Some(laid)
    }

    pub fn leaves_a_root_uncovered(&self) -> bool {
        !self.uncovered.is_empty()
    }

    pub fn ran_out_of_watches(&self) -> bool {
        self.out_of_watches
    }

    pub fn replacing(previous: Self, roots: &[PathBuf]) -> Option<Self> {
        let Self {
            overheard: left,
            watcher: stopped,
            ..
        } = previous;

        drop(stopped);

        let left = std::mem::take(&mut *left.moved.lock());

        let laid = Self::over_again(roots)?;

        laid.overheard.moved.lock().carry(left);
        Some(laid)
    }

    pub fn cover_again(&mut self) {
        self.out_of_watches = false;

        let mut covered = Vec::new();

        for root in std::mem::take(&mut self.uncovered) {
            match self.watcher.watch(&root, RecursiveMode::Recursive) {
                Ok(()) => covered.push(root),

                Err(error) => {
                    self.out_of_watches |= wants_more_watches(&error);
                    tracing::debug!(
                        %error,
                        root = %root.display(),
                        "a library folder is still not covered by the watch"
                    );
                    self.uncovered.push(root);
                }
            }
        }

        self.overheard.owe_a_look_at(covered);
    }

    pub fn tried_again_after(&self, last_wait: Duration, at_first: Duration) -> Duration {
        match self.out_of_watches {
            true => last_wait
                .max(at_first)
                .saturating_mul(2)
                .min(OUT_OF_WATCHES_TRIED_AGAIN_AT_MOST),
            false => at_first,
        }
    }

    pub fn has_pending(&self) -> bool {
        self.overheard.has_pending()
    }

    pub fn settled(&self, quiet: Duration) -> Vec<PathBuf> {
        self.overheard.settled(quiet)
    }

    pub fn taken_away(&self, quiet: Duration) -> Vec<PathBuf> {
        self.overheard.taken_away(quiet)
    }
}

fn heard_as(event: &Event) -> Heard {
    let a_sheet = event.paths.iter().any(|path| scan::is_a_sheet(path));
    let audio_or_a_folder = event
        .paths
        .iter()
        .all(|path| scan::is_audio(path) || path.extension().is_none());
    let no_longer_standing = event
        .paths
        .iter()
        .all(|path| path.symlink_metadata().is_err());

    let taken_away = match event.kind {
        EventKind::Remove(RemoveKind::Folder)
        | EventKind::Modify(ModifyKind::Name(RenameMode::From)) => true,
        EventKind::Modify(ModifyKind::Name(RenameMode::Any)) => no_longer_standing,
        EventKind::Remove(_) => audio_or_a_folder,
        _ => false,
    };
    let made_or_written = matches!(event.kind, EventKind::Create(_) | EventKind::Modify(_));

    if taken_away && !a_sheet {
        return Heard::Gone;
    }

    if made_or_written && no_longer_standing {
        return Heard::Unread;
    }

    if moves_what_a_scan_reads(event) {
        return Heard::Changed;
    }
    Heard::Unread
}

fn moves_what_a_scan_reads(event: &Event) -> bool {
    let folder = matches!(
        event.kind,
        EventKind::Create(CreateKind::Folder) | EventKind::Remove(RemoveKind::Folder)
    );
    let renamed = matches!(event.kind, EventKind::Modify(ModifyKind::Name(_)));
    let written = matches!(
        event.kind,
        EventKind::Create(_) | EventKind::Remove(_) | EventKind::Modify(_)
    );

    folder
        || (renamed && event.paths.iter().any(|path| names_a_folder(path)))
        || (written && event.paths.iter().any(|path| read_by_a_scan(path)))
}

fn names_a_folder(path: &Path) -> bool {
    path.extension().is_none() || path.is_dir()
}

fn read_by_a_scan(path: &Path) -> bool {
    scan::is_a_sheet(path) || scan::is_audio(path)
}

#[cfg(test)]
mod tests {
    use std::{env, fs, process, thread};

    use super::*;

    const QUIET: Duration = Duration::from_millis(100);
    const HEARD_WITHIN: Duration = Duration::from_secs(5);
    const LOOKED_EVERY: Duration = Duration::from_millis(25);
    const EVERY_EVENT_OF_ONE_WRITE_LANDS_WITHIN: Duration = Duration::from_millis(250);

    struct Scratch {
        path: PathBuf,
    }

    impl Scratch {
        fn new(named: &str) -> Self {
            let path = env::temp_dir().join(format!("resonate-watch-{}-{named}", process::id()));
            let _ = fs::remove_dir_all(&path);

            fs::create_dir_all(path.join("album")).expect("a writable temporary directory");
            Self { path }
        }
    }

    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.path);
        }
    }

    fn heard_a_write_first(watch: &RootsWatch, scratch: &Scratch) {
        let proof = scratch.path.join("album/heard first.flac");

        fs::write(&proof, b"fLaC").expect("a file");

        let started = Instant::now();

        while watch.overheard.moved.lock().roots.is_empty() {
            assert!(
                started.elapsed() < HEARD_WITHIN,
                "the watch never heard the write that proves it listens"
            );

            thread::sleep(LOOKED_EVERY);
        }

        thread::sleep(EVERY_EVENT_OF_ONE_WRITE_LANDS_WITHIN);
        watch.settled(Duration::ZERO);
    }

    fn settled_within(watch: &RootsWatch, wait: Duration) -> Vec<PathBuf> {
        let started = Instant::now();

        while started.elapsed() < wait {
            let settled = watch.settled(QUIET);

            if !settled.is_empty() {
                return settled;
            }

            thread::sleep(LOOKED_EVERY);
        }
        Vec::new()
    }

    #[test]
    fn a_folder_that_never_goes_quiet_is_handed_out_once_it_has_been_deferred_long_enough() {
        let scratch = Scratch::new("steady");
        let file = scratch.path.join("album/log.flac");
        let watch = RootsWatch::over(std::slice::from_ref(&scratch.path)).expect("a watch");
        let never_quiet = Duration::from_secs(3_600);

        fs::write(&file, b"fLaC").expect("a file");

        let started = Instant::now();

        while watch.overheard.moved.lock().roots.is_empty() {
            assert!(
                started.elapsed() < HEARD_WITHIN,
                "the write was never heard"
            );

            thread::sleep(LOOKED_EVERY);
        }

        thread::sleep(EVERY_EVENT_OF_ONE_WRITE_LANDS_WITHIN);

        assert!(
            watch
                .overheard
                .settled_or_deferred_too_long(never_quiet, never_quiet)
                .is_empty()
        );
        assert_eq!(
            watch
                .overheard
                .settled_or_deferred_too_long(never_quiet, Duration::ZERO),
            vec![scratch.path.clone()]
        );
        assert!(
            watch
                .overheard
                .settled_or_deferred_too_long(never_quiet, Duration::ZERO)
                .is_empty(),
            "a change was handed out twice"
        );
    }

    #[test]
    fn a_root_the_watch_could_lay_leaves_none_uncovered_and_one_it_could_not_is_said() {
        let scratch = Scratch::new("covered");
        let watch = RootsWatch::over(std::slice::from_ref(&scratch.path)).expect("a watch");

        assert!(!watch.leaves_a_root_uncovered());

        let missing = scratch.path.join("not-there");
        let watch = RootsWatch::over(&[scratch.path.clone(), missing]).expect("a watch");

        assert!(watch.leaves_a_root_uncovered());
    }

    #[test]
    fn a_root_missing_is_tried_again_at_the_same_pace_and_one_out_of_watches_ever_more_slowly() {
        let scratch = Scratch::new("tried-again");
        let at_first = Duration::from_secs(5 * 60);
        let mut watch = RootsWatch::over(&[scratch.path.join("not-there")]).expect("a watch");

        assert!(!watch.ran_out_of_watches());
        assert_eq!(watch.tried_again_after(at_first, at_first), at_first);

        watch.out_of_watches = true;

        let mut waited = Vec::new();
        let mut wait = Duration::ZERO;

        for _ in 0..8 {
            wait = watch.tried_again_after(wait, at_first);
            waited.push(wait.as_secs() / 60);
        }

        assert_eq!(waited, [10, 20, 40, 80, 160, 240, 240, 240]);
    }

    const CAPPED_AT: &str = "RESONATE_INOTIFY_CAPPED";
    const WATCHES_LEFT: usize = 8;
    const FOLDERS_PAST_THE_CAP: usize = 3 * WATCHES_LEFT;

    fn ran_under_a_capped_namespace() -> bool {
        if env::var_os(CAPPED_AT).is_some() {
            return false;
        }

        let this_test = std::thread::current()
            .name()
            .expect("a test runs on a thread named for it")
            .to_owned();

        let capped = format!(
            "echo {WATCHES_LEFT} > /proc/sys/user/max_inotify_watches && exec \"$0\" \"$@\""
        );
        let ran = process::Command::new("unshare")
            .args(["--user", "--map-root-user", "sh", "-c", &capped])
            .arg(env::current_exe().expect("the test binary"))
            .args([this_test.as_str(), "--exact", "--nocapture"])
            .env(CAPPED_AT, "1")
            .output();
        match ran {
            Ok(ran) if ran.status.code() == Some(0) => {
                let said = String::from_utf8_lossy(&ran.stdout);

                print!("{said}");

                assert!(
                    said.contains(" 1 passed;"),
                    "{this_test} was not found to run under a capped namespace"
                );
                true
            }

            Ok(ran) => {
                let status = ran.status;

                assert!(
                    status.code().is_some(),
                    "the run under a capped namespace died: {status}"
                );

                let refused = process::Command::new("unshare")
                    .args(["--user", "--map-root-user", "true"])
                    .status()
                    .is_ok_and(|status| !status.success());

                assert!(refused, "the run under a capped namespace failed");

                eprintln!("skipped: no user namespace to cap inotify in");
                true
            }

            Err(_) => {
                eprintln!("skipped: no unshare to cap inotify with");
                true
            }
        }
    }

    #[test]
    fn a_root_past_the_inotify_limit_is_said_uncovered_and_the_root_watched_before_it_still_hears()
    {
        if ran_under_a_capped_namespace() {
            return;
        }

        let covered = Scratch::new("under-the-cap");
        let crowded = Scratch::new("past-the-cap");

        for folder in 0..FOLDERS_PAST_THE_CAP {
            fs::create_dir_all(crowded.path.join(format!("disc {folder}"))).expect("a folder");
        }

        let mut watch = RootsWatch::over(&[covered.path.clone(), crowded.path.clone()])
            .expect("a watch with watches left to lay");

        assert!(
            watch.leaves_a_root_uncovered(),
            "a root of {FOLDERS_PAST_THE_CAP} folders fit under a cap of {WATCHES_LEFT} watches"
        );
        assert_eq!(watch.uncovered, std::slice::from_ref(&crowded.path));
        assert!(watch.ran_out_of_watches());

        watch.cover_again();

        assert!(watch.ran_out_of_watches(), "the cap still stands");

        fs::write(covered.path.join("album/lantern.flac"), b"fLaC").expect("a file");

        assert_eq!(
            settled_within(&watch, HEARD_WITHIN),
            vec![covered.path.clone()],
            "the root watched before the cap stopped hearing"
        );
    }

    #[test]
    fn a_rename_that_names_neither_side_and_a_making_since_undone_are_weighed_against_the_disc() {
        let scratch = Scratch::new("undirected");
        let before = scratch.path.join("album/lantern.flac");
        let after = scratch.path.join("album/06 Lantern.flac");

        fs::write(&after, b"fLaC").expect("a file");

        let renamed = EventKind::Modify(ModifyKind::Name(RenameMode::Any));
        let heard = Overheard::over(std::slice::from_ref(&scratch.path));

        heard.hear(&Event::new(EventKind::Create(CreateKind::File)).add_path(before.clone()));

        assert!(
            heard.moved.lock().last.is_none(),
            "a file made and taken away before it was heard held back what was taken away"
        );

        heard.hear(&Event::new(renamed).add_path(before.clone()));
        heard.hear(&Event::new(renamed).add_path(after));

        let moved = heard.moved.lock();

        assert_eq!(moved.gone.keys().collect::<Vec<_>>(), [&before]);
        assert_eq!(
            moved.roots.iter().collect::<Vec<_>>(),
            [&scratch.path],
            "the side a rename left was not left to the scan"
        );
    }

    #[test]
    fn a_file_dropped_under_a_root_names_that_root_once_the_folder_is_quiet() {
        let scratch = Scratch::new("taken");
        let file = scratch.path.join("album/lantern.flac");
        let watch = RootsWatch::over(std::slice::from_ref(&scratch.path)).expect("a watch");

        fs::write(&file, b"fLaC").expect("a file");

        assert_eq!(
            settled_within(&watch, HEARD_WITHIN),
            vec![scratch.path.clone()]
        );
        assert!(
            watch.settled(QUIET).is_empty(),
            "a change was handed out twice"
        );
    }

    fn taken_away_within(watch: &RootsWatch, wait: Duration) -> Vec<PathBuf> {
        let started = Instant::now();

        while started.elapsed() < wait {
            let gone = watch.taken_away(QUIET);

            if !gone.is_empty() {
                return gone;
            }

            thread::sleep(LOOKED_EVERY);
        }
        Vec::new()
    }

    #[test]
    fn a_file_taken_away_is_named_on_its_own_without_waiting_on_the_whole_root() {
        let scratch = Scratch::new("gone");
        let first = scratch.path.join("album/lantern.flac");
        let second = scratch.path.join("album/time.flac");

        fs::write(&first, b"fLaC").expect("a file");
        fs::write(&second, b"fLaC").expect("a file");

        let watch = RootsWatch::over(std::slice::from_ref(&scratch.path)).expect("a watch");

        heard_a_write_first(&watch, &scratch);

        fs::remove_file(&first).expect("the file taken away");
        fs::remove_file(&second).expect("the file taken away");

        let mut gone = taken_away_within(&watch, HEARD_WITHIN);

        gone.extend(watch.taken_away(Duration::ZERO));
        gone.sort();

        assert_eq!(gone, vec![first, second]);
        assert!(
            watch.settled(Duration::ZERO).is_empty(),
            "a file taken away set off a scan of the whole root"
        );
    }

    #[test]
    fn a_file_renamed_under_a_root_is_left_to_the_scan_rather_than_forgotten_first() {
        let scratch = Scratch::new("renamed");
        let before = scratch.path.join("album/lantern.flac");
        let after = scratch.path.join("album/06 Lantern.flac");

        fs::write(&before, b"fLaC").expect("a file");

        let watch = RootsWatch::over(std::slice::from_ref(&scratch.path)).expect("a watch");

        heard_a_write_first(&watch, &scratch);

        fs::rename(&before, &after).expect("the file renamed");

        thread::sleep(QUIET * 2);

        assert!(
            watch.taken_away(Duration::ZERO).is_empty(),
            "a renamed file was forgotten before the scan could follow it"
        );
        assert_eq!(
            settled_within(&watch, HEARD_WITHIN),
            vec![scratch.path.clone()]
        );
        assert!(
            watch.taken_away(Duration::ZERO).is_empty(),
            "the side a rename left was forgotten beside the scan that follows it"
        );
    }

    #[test]
    fn a_folder_renamed_with_a_dot_in_its_name_is_left_to_the_scan_rather_than_forgotten_first() {
        let scratch = Scratch::new("dotted");
        let before = scratch.path.join("Dr. Dre");
        let after = scratch.path.join("Dr. Dre (2001)");

        fs::create_dir_all(&before).expect("a folder");
        fs::write(before.join("still.flac"), b"fLaC").expect("a file");

        let watch = RootsWatch::over(std::slice::from_ref(&scratch.path)).expect("a watch");

        fs::rename(&before, &after).expect("the folder renamed");

        thread::sleep(QUIET * 2);

        assert!(
            watch.taken_away(Duration::ZERO).is_empty(),
            "a renamed folder was forgotten before the scan could follow it"
        );
        assert_eq!(
            settled_within(&watch, HEARD_WITHIN),
            vec![scratch.path.clone()]
        );
        assert!(
            watch.taken_away(Duration::ZERO).is_empty(),
            "the folder a rename left was forgotten beside the scan that follows it"
        );
    }

    #[test]
    fn a_sheet_taken_away_is_scanned_for_rather_than_forgotten() {
        let scratch = Scratch::new("sheet");
        let sheet = scratch.path.join("album/rip.cue");

        fs::write(&sheet, b"FILE \"rip.flac\" WAVE").expect("a sheet");

        let watch = RootsWatch::over(std::slice::from_ref(&scratch.path)).expect("a watch");

        fs::remove_file(&sheet).expect("the sheet taken away");

        assert_eq!(
            settled_within(&watch, HEARD_WITHIN),
            vec![scratch.path.clone()]
        );
        assert!(watch.taken_away(Duration::ZERO).is_empty());
    }

    fn heard_anything(watch: &RootsWatch, wait: Duration) -> bool {
        let started = Instant::now();

        while started.elapsed() < wait {
            let moved = watch.overheard.moved.lock();

            if moved.last.is_some() || !moved.gone.is_empty() {
                return true;
            }

            drop(moved);
            thread::sleep(LOOKED_EVERY);
        }
        false
    }

    #[test]
    fn a_watch_laid_again_hands_out_what_the_one_it_replaced_had_heard() {
        let scratch = Scratch::new("laid-again");
        let elsewhere = Scratch::new("laid-again-elsewhere");
        let taken = scratch.path.join("album/lantern.flac");

        fs::write(&taken, b"fLaC").expect("a file");

        let first = RootsWatch::over(std::slice::from_ref(&scratch.path)).expect("a watch");

        fs::remove_file(&taken).expect("the file taken away");

        assert!(heard_anything(&first, HEARD_WITHIN));

        fs::write(scratch.path.join("album/time.flac"), b"fLaC").expect("a file");
        thread::sleep(QUIET / 2);

        let second =
            RootsWatch::replacing(first, std::slice::from_ref(&elsewhere.path)).expect("a watch");

        let mut settled = settled_within(&second, HEARD_WITHIN);

        settled.sort();

        let mut both = vec![scratch.path.clone(), elsewhere.path.clone()];

        both.sort();

        assert_eq!(settled, both);
        assert_eq!(taken_away_within(&second, HEARD_WITHIN), vec![taken]);
    }

    #[test]
    fn a_watch_laid_in_place_of_another_owes_every_root_it_covers_a_look() {
        let scratch = Scratch::new("replaced");
        let missing = scratch.path.join("not-there");
        let first = RootsWatch::over(std::slice::from_ref(&scratch.path)).expect("a watch");

        heard_a_write_first(&first, &scratch);

        let second =
            RootsWatch::replacing(first, &[scratch.path.clone(), missing]).expect("a watch");

        assert_eq!(
            settled_within(&second, HEARD_WITHIN),
            vec![scratch.path.clone()],
            "what changed while no watch was laid waits for the next file to change"
        );
        assert!(
            RootsWatch::over(std::slice::from_ref(&scratch.path))
                .expect("a watch")
                .settled(Duration::ZERO)
                .is_empty(),
            "the first watch laid owed a look the opening scan already takes"
        );
    }

    #[test]
    fn a_root_covered_again_is_owed_a_look_for_what_changed_while_it_was_not() {
        let scratch = Scratch::new("recovered");
        let elsewhere = Scratch::new("recovered-elsewhere");
        let late = elsewhere.path.join("late");

        let mut watch = RootsWatch::over(&[scratch.path.clone(), late.clone()]).expect("a watch");

        assert!(watch.leaves_a_root_uncovered());

        fs::create_dir_all(&late).expect("the folder appears");
        fs::write(late.join("lantern.flac"), b"fLaC").expect("a file no watch heard");

        watch.cover_again();

        assert!(!watch.leaves_a_root_uncovered());

        let until = Instant::now() + HEARD_WITHIN;

        while !settled_within(&watch, until.saturating_duration_since(Instant::now()))
            .contains(&late)
        {
            assert!(
                Instant::now() < until,
                "a file changed while its root was uncovered waits for another to change"
            );
        }
    }

    #[test]
    fn a_root_that_appears_after_the_watch_was_laid_is_covered_on_the_same_watch() {
        let scratch = Scratch::new("covered-late");
        let elsewhere = Scratch::new("covered-late-elsewhere");
        let late = elsewhere.path.join("late");

        let mut watch = RootsWatch::over(&[scratch.path.clone(), late.clone()]).expect("a watch");

        assert!(watch.leaves_a_root_uncovered());

        heard_a_write_first(&watch, &scratch);

        watch.cover_again();

        assert!(
            watch.leaves_a_root_uncovered(),
            "a folder not there was covered"
        );

        fs::create_dir_all(&late).expect("the folder appears");
        watch.cover_again();

        assert!(!watch.leaves_a_root_uncovered());

        fs::write(late.join("lantern.flac"), b"fLaC").expect("a file");

        let until = Instant::now() + HEARD_WITHIN;

        while !settled_within(&watch, until.saturating_duration_since(Instant::now()))
            .contains(&late)
        {
            assert!(
                Instant::now() < until,
                "the newly covered root was not heard"
            );
        }
    }

    #[test]
    fn a_file_no_scan_reads_moves_nothing() {
        let scratch = Scratch::new("unread");
        let watch = RootsWatch::over(std::slice::from_ref(&scratch.path)).expect("a watch");

        heard_a_write_first(&watch, &scratch);

        fs::write(scratch.path.join("album/notes.txt"), b"liner notes").expect("a file");

        assert!(settled_within(&watch, QUIET * 10).is_empty());
    }
}
