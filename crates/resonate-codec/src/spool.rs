use std::{
    env,
    fs::{File, OpenOptions},
    io::{self, Read, Seek, SeekFrom},
    path::{Path, PathBuf},
    process,
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
        mpsc,
    },
    thread,
    time::Instant,
};

use parking_lot::{Condvar, Mutex};
#[cfg(unix)]
use resonate_core::owner::Owner;
use resonate_core::positioned::FileExt as _;
use thiserror::Error;

use crate::source::{FormatHint, Media, MediaStream};

pub(crate) const SPOOLED_ON_DISC_AT_MOST: u64 = 8 << 30;
const COPIED_AT_A_TIME: usize = 64 << 10;
#[cfg(unix)]
const CHOSEN_TEMPORARY_FOLDER: &str = "TMPDIR";
#[cfg(unix)]
const PER_USER_FOLDER_STEM: &str = "resonate-";
#[cfg(unix)]
const KEPT_ON_DISC: &str = "/var/tmp";
#[cfg(windows)]
const DELETE_ACCESS: u32 = 0x0001_0000;
#[cfg(windows)]
const GENERIC_READ: u32 = 0x8000_0000;
#[cfg(windows)]
const GENERIC_WRITE: u32 = 0x4000_0000;
#[cfg(windows)]
const DELETE_ON_CLOSE: u32 = 0x0400_0000;
#[cfg(any(unix, windows))]
const LEFT_FREE_ON_DISC: u64 = 256 << 20;

static NAMED: AtomicU64 = AtomicU64::new(0);

#[derive(Debug, Error)]
pub enum Refusal {
    #[error("the spool could not be made or started")]
    Unwritable(#[source] io::Error),

    #[error("{needed} bytes would be spooled and {room} may be taken of the disc")]
    NoRoom { needed: u64, room: u64 },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Ending {
    Whole,
    Cut,
    Stopped(io::ErrorKind),
}

#[derive(Clone, Copy)]
struct Filled {
    written: u64,
    ended: Option<Ending>,
}

pub struct Spool {
    file: File,
    hint: Option<FormatHint>,
    filled: Mutex<Filled>,
    grown: Condvar,
    fed_at_most: u64,
}

impl Spool {
    #[cfg(test)]
    pub(crate) fn beginning_with(
        head: &[u8],
        rest: Box<dyn MediaStream>,
        hint: Option<FormatHint>,
    ) -> Result<Arc<Self>, (Refusal, Box<dyn MediaStream>)> {
        Self::beginning_with_at_most(head, rest, hint, SPOOLED_ON_DISC_AT_MOST)
    }

    #[cfg(test)]
    pub(crate) fn beginning_with_at_most(
        head: &[u8],
        rest: Box<dyn MediaStream>,
        hint: Option<FormatHint>,
        at_most: u64,
    ) -> Result<Arc<Self>, (Refusal, Box<dyn MediaStream>)> {
        Self::beginning_in(head, rest, hint, at_most, None)
    }

    pub(crate) fn beginning_in(
        head: &[u8],
        rest: Box<dyn MediaStream>,
        hint: Option<FormatHint>,
        at_most: u64,
        folder: Option<&Path>,
    ) -> Result<Arc<Self>, (Refusal, Box<dyn MediaStream>)> {
        Self::beginning_measured(head, rest, hint, at_most, folder, room_on_disc)
    }

    fn beginning_measured(
        head: &[u8],
        rest: Box<dyn MediaStream>,
        hint: Option<FormatHint>,
        at_most: u64,
        folder: Option<&Path>,
        measured: impl Fn(&File, &Path) -> Option<u64>,
    ) -> Result<Arc<Self>, (Refusal, Box<dyn MediaStream>)> {
        let placed = match folder {
            Some(folder) => unnamed_file_in(folder).map(|file| (file, folder.to_path_buf())),
            None => unnamed_file_under(&spooled_under()),
        };
        let (file, folder) = match placed {
            Ok(placed) => placed,
            Err(source) => return Err((Refusal::Unwritable(source), rest)),
        };

        let at_most = match ceiling_for(
            head.len() as u64,
            rest.byte_len(),
            at_most,
            measured(&file, &folder),
        ) {
            Ok(at_most) => at_most,
            Err(refusal) => return Err((refusal, rest)),
        };

        if let Err(source) = file.write_all_at(head, 0) {
            return Err((Refusal::Unwritable(source), rest));
        }

        let spool = Arc::new(Self {
            file,
            hint,
            filled: Mutex::new(Filled {
                written: head.len() as u64,
                ended: None,
            }),
            grown: Condvar::new(),
            fed_at_most: at_most,
        });
        let (handing, handed) = mpsc::sync_channel::<Box<dyn MediaStream>>(1);
        let copying = Arc::clone(&spool);

        let started = thread::Builder::new()
            .name("resonate-spool".to_owned())
            .spawn(move || {
                if let Ok(rest) = handed.recv() {
                    copying.copy_from(rest, at_most);
                }
            });
        match started {
            Ok(_) => {
                let _ = handing.send(rest);
                Ok(spool)
            }

            Err(source) => Err((Refusal::Unwritable(source), rest)),
        }
    }

    pub(crate) fn fed(
        hint: Option<FormatHint>,
        folder: Option<&Path>,
        room_needed: u64,
    ) -> Result<Arc<Self>, Refusal> {
        let placed = match folder {
            Some(folder) => unnamed_file_in(folder).map(|file| (file, folder.to_path_buf())),
            None => unnamed_file_under(&spooled_under()),
        };
        let (file, folder) = placed.map_err(Refusal::Unwritable)?;

        let fed_at_most = ceiling_for(
            room_needed,
            None,
            SPOOLED_ON_DISC_AT_MOST,
            room_on_disc(&file, &folder),
        )?;

        Ok(Arc::new(Self {
            file,
            hint,
            filled: Mutex::new(Filled {
                written: 0,
                ended: None,
            }),
            grown: Condvar::new(),
            fed_at_most,
        }))
    }

    pub(crate) fn take(&self, bytes: &[u8]) -> io::Result<()> {
        let written = {
            let filled = self.filled.lock();

            if filled.ended.is_some() {
                return Err(io::Error::from(io::ErrorKind::BrokenPipe));
            }
            filled.written
        };
        let grown = written.saturating_add(bytes.len() as u64);

        if grown > self.fed_at_most {
            return Err(io::Error::from(io::ErrorKind::StorageFull));
        }

        self.file.write_all_at(bytes, written)?;

        let mut filled = self.filled.lock();

        if filled.ended.is_some() {
            return Err(io::Error::from(io::ErrorKind::BrokenPipe));
        }

        filled.written = grown;
        drop(filled);
        self.grown.notify_all();
        Ok(())
    }

    pub(crate) fn end(&self, ending: Ending) {
        let mut filled = self.filled.lock();

        if filled.ended.is_none() {
            filled.ended = Some(ending);
        }

        drop(filled);
        self.grown.notify_all();
    }

    pub(crate) fn hint(&self) -> Option<FormatHint> {
        self.hint.clone()
    }

    pub(crate) fn written(&self) -> u64 {
        self.filled.lock().written
    }

    pub(crate) fn filled_by(&self, at_least: u64, deadline: Instant) -> (u64, Option<Ending>) {
        let mut filled = self.filled.lock();

        while filled.written < at_least && filled.ended.is_none() {
            if self.grown.wait_until(&mut filled, deadline).timed_out() {
                break;
            }
        }
        (filled.written, filled.ended)
    }

    pub(crate) fn head(&self, at_least: u64, at_most: u64, deadline: Instant) -> Vec<u8> {
        let (written, _) = self.filled_by(at_least, deadline);
        let taking = usize::try_from(written.min(at_most)).unwrap_or(usize::MAX);
        let mut head = vec![0_u8; taking];

        match self.file.read_exact_at(&mut head, 0) {
            Ok(()) => head,

            Err(source) => {
                tracing::debug!(%source, "the head of an arriving source could not be read back");
                Vec::new()
            }
        }
    }

    pub(crate) fn read_at_by(
        &self,
        into: &mut [u8],
        at: u64,
        deadline: Instant,
    ) -> Option<io::Result<usize>> {
        if into.is_empty() {
            return Some(Ok(0));
        }

        let (written, ended) = self.filled_by(at.saturating_add(1), deadline);

        if written <= at && ended.is_none() {
            return None;
        }
        Some(self.read_what_is_held(into, at, written, ended))
    }

    fn read_what_is_held(
        &self,
        into: &mut [u8],
        at: u64,
        written: u64,
        ended: Option<Ending>,
    ) -> io::Result<usize> {
        let held = written.saturating_sub(at);
        let taking = usize::try_from(held).unwrap_or(usize::MAX).min(into.len());

        if taking > 0 {
            return self.file.read_at(&mut into[..taking], at);
        }
        match ended {
            Some(Ending::Stopped(kind)) if !into.is_empty() => Err(io::Error::from(kind)),
            Some(_) | None => Ok(0),
        }
    }

    fn copy_from(self: Arc<Self>, mut rest: Box<dyn MediaStream>, at_most: u64) {
        let mut reading = vec![0_u8; COPIED_AT_A_TIME];

        let ending = loop {
            if Arc::strong_count(&self) == 1 {
                break Ending::Cut;
            }

            let written = self.filled.lock().written;

            if written >= at_most {
                tracing::warn!(
                    bytes = written,
                    "a source that cannot seek ran past what is spooled of one; it plays to there"
                );
                break Ending::Cut;
            }

            let room = usize::try_from(at_most - written)
                .unwrap_or(usize::MAX)
                .min(reading.len());
            match rest.read(&mut reading[..room]) {
                Ok(0) => break Ending::Whole,

                Ok(read) => {
                    if let Err(source) = self.file.write_all_at(&reading[..read], written) {
                        tracing::warn!(%source, "a spooled source could not be written down");
                        break Ending::Cut;
                    }

                    self.filled.lock().written = written + read as u64;
                    self.grown.notify_all();
                }

                Err(source) if source.kind() == io::ErrorKind::Interrupted => {}

                Err(source) => {
                    tracing::debug!(%source, "a spooled source stopped before its end");
                    break Ending::Cut;
                }
            }
        };

        self.filled.lock().ended = Some(ending);
        self.grown.notify_all();
    }

    pub(crate) fn ended_whole(self: &Arc<Self>) -> Option<Media> {
        {
            let mut filled = self.filled.lock();

            while filled.ended.is_none() {
                self.grown.wait(&mut filled);
            }
        }
        self.whole()
    }

    pub(crate) fn is_whole(&self) -> bool {
        self.filled.lock().ended == Some(Ending::Whole)
    }

    pub(crate) fn whole(self: &Arc<Self>) -> Option<Media> {
        let len = {
            let filled = self.filled.lock();
            (filled.ended == Some(Ending::Whole)).then_some(filled.written)?
        };
        Some(Media {
            stream: Box::new(Unspooled {
                spool: Arc::clone(self),
                at: 0,
                len,
            }),
            hint: self.hint.clone(),
        })
    }

    pub(crate) fn streamed(self: &Arc<Self>) -> Spooling {
        Spooling {
            spool: Arc::clone(self),
            at: 0,
        }
    }

    pub(crate) fn read_at(&self, into: &mut [u8], at: u64) -> io::Result<usize> {
        let Filled { written, ended } = {
            let mut filled = self.filled.lock();

            while filled.written <= at && filled.ended.is_none() {
                self.grown.wait(&mut filled);
            }
            *filled
        };

        self.read_what_is_held(into, at, written, ended)
    }
}

#[cfg(windows)]
fn room_on_disc(_: &File, folder: &Path) -> Option<u64> {
    let available = fs4::available_space(folder).ok()?;
    Some(available.saturating_sub(LEFT_FREE_ON_DISC))
}

#[cfg(unix)]
fn room_on_disc(file: &File, _: &Path) -> Option<u64> {
    let stat = rustix::fs::fstatvfs(file).ok()?;
    Some(
        stat.f_bavail
            .saturating_mul(stat.f_frsize)
            .saturating_sub(LEFT_FREE_ON_DISC),
    )
}

fn ceiling_for(
    head: u64,
    whole: Option<u64>,
    at_most: u64,
    room: Option<u64>,
) -> Result<u64, Refusal> {
    let Some(room) = room else {
        return Ok(at_most);
    };
    let needed = whole.map_or(head, |whole| whole.max(head)).min(at_most);

    if needed > room {
        return Err(Refusal::NoRoom { needed, room });
    }
    Ok(at_most.min(room))
}

#[cfg(windows)]
pub(crate) fn spooled_under() -> Vec<PathBuf> {
    vec![env::temp_dir()]
}

#[cfg(unix)]
pub(crate) fn spooled_under() -> Vec<PathBuf> {
    let chosen = env::var_os(CHOSEN_TEMPORARY_FOLDER).filter(|dir| !dir.is_empty());
    let on_disc = chosen.is_none().then(|| PathBuf::from(KEPT_ON_DISC));
    on_disc.into_iter().chain([env::temp_dir()]).collect()
}

#[cfg(windows)]
pub(crate) fn kept_under() -> Vec<PathBuf> {
    spooled_under()
}

#[cfg(windows)]
pub(crate) fn mended_under() -> Vec<PathBuf> {
    spooled_under()
}

#[cfg(unix)]
pub(crate) fn kept_under() -> Vec<PathBuf> {
    let owner = Owner::this_user();
    spooled_under()
        .into_iter()
        .map(|folder| per_user_folder_in(&folder, owner))
        .filter(|folder| owner.keeps_alone(folder).is_ok())
        .collect()
}

#[cfg(unix)]
pub(crate) fn mended_under() -> Vec<PathBuf> {
    let owner = Owner::this_user();
    let shared = spooled_under();

    let kept = shared
        .iter()
        .map(|folder| per_user_folder_in(folder, owner))
        .filter(|folder| owner.is_kept_alone(folder));
    kept.chain(shared.iter().cloned()).collect()
}

#[cfg(unix)]
fn per_user_folder_in(folder: &Path, owner: Owner) -> PathBuf {
    folder.join(format!("{PER_USER_FOLDER_STEM}{}", owner.id()))
}

fn unnamed_file_under(folders: &[PathBuf]) -> io::Result<(File, PathBuf)> {
    let mut refused = io::Error::from(io::ErrorKind::NotFound);

    for folder in folders {
        match unnamed_file_in(folder) {
            Ok(file) => return Ok((file, folder.clone())),
            Err(source) => refused = source,
        }
    }
    Err(refused)
}

#[cfg(windows)]
fn unnamed_file_in(folder: &Path) -> io::Result<File> {
    use std::os::windows::fs::OpenOptionsExt as _;

    let path = folder.join(format!(
        "resonate-spool-{}-{}",
        process::id(),
        NAMED.fetch_add(1, Ordering::Relaxed)
    ));
    OpenOptions::new()
        .read(true)
        .write(true)
        .access_mode(DELETE_ACCESS | GENERIC_READ | GENERIC_WRITE)
        .create_new(true)
        .custom_flags(DELETE_ON_CLOSE)
        .open(&path)
}

#[cfg(unix)]
fn unnamed_file_in(folder: &Path) -> io::Result<File> {
    let path = folder.join(format!(
        "resonate-spool-{}-{}",
        process::id(),
        NAMED.fetch_add(1, Ordering::Relaxed)
    ));
    let file = OpenOptions::new()
        .read(true)
        .write(true)
        .create_new(true)
        .open(&path)?;

    std::fs::remove_file(&path)?;
    Ok(file)
}

pub(crate) struct Spooling {
    spool: Arc<Spool>,
    at: u64,
}

impl Read for Spooling {
    fn read(&mut self, into: &mut [u8]) -> io::Result<usize> {
        let read = self.spool.read_at(into, self.at)?;

        self.at += read as u64;
        Ok(read)
    }
}

impl Seek for Spooling {
    fn seek(&mut self, _: SeekFrom) -> io::Result<u64> {
        Err(io::Error::new(
            io::ErrorKind::Unsupported,
            "this source cannot seek until it has all arrived",
        ))
    }
}

impl MediaStream for Spooling {
    fn is_seekable(&self) -> bool {
        false
    }

    fn byte_len(&self) -> Option<u64> {
        None
    }

    fn spool(&self) -> Option<Arc<Spool>> {
        Some(Arc::clone(&self.spool))
    }
}

struct Unspooled {
    spool: Arc<Spool>,
    at: u64,
    len: u64,
}

impl Read for Unspooled {
    fn read(&mut self, into: &mut [u8]) -> io::Result<usize> {
        let left = usize::try_from(self.len.saturating_sub(self.at)).unwrap_or(usize::MAX);
        let taking = left.min(into.len());

        if taking == 0 {
            return Ok(0);
        }

        let read = self.spool.file.read_at(&mut into[..taking], self.at)?;

        self.at += read as u64;
        Ok(read)
    }
}

impl Seek for Unspooled {
    fn seek(&mut self, to: SeekFrom) -> io::Result<u64> {
        let landed = match to {
            SeekFrom::Start(at) => Some(at),
            SeekFrom::End(by) => self.len.checked_add_signed(by),
            SeekFrom::Current(by) => self.at.checked_add_signed(by),
        };
        let landed = landed.ok_or_else(|| io::Error::from(io::ErrorKind::InvalidInput))?;

        self.at = landed;
        Ok(landed)
    }
}

impl MediaStream for Unspooled {
    fn is_seekable(&self) -> bool {
        true
    }

    fn byte_len(&self) -> Option<u64> {
        Some(self.len)
    }
}

#[cfg(test)]
mod tests {
    use std::{
        fs,
        io::Cursor,
        time::{Duration, Instant},
    };

    use super::*;

    const A_SPOOL_IS_LET_GO_OF_WITHIN: Duration = Duration::from_secs(5);

    struct Piped(Cursor<Vec<u8>>);

    impl Read for Piped {
        fn read(&mut self, into: &mut [u8]) -> io::Result<usize> {
            thread::sleep(Duration::from_millis(1));

            let taking = into.len().min(7);
            self.0.read(&mut into[..taking])
        }
    }

    impl Seek for Piped {
        fn seek(&mut self, _: SeekFrom) -> io::Result<u64> {
            Err(io::Error::from(io::ErrorKind::Unsupported))
        }
    }

    #[test]
    fn a_spool_lands_in_the_first_folder_that_takes_it_and_leaves_no_name_behind() {
        let missing = env::temp_dir().join(format!("resonate-no-such-folder-{}", process::id()));
        let taking = env::temp_dir().join(format!("resonate-spool-folder-{}", process::id()));

        fs::create_dir_all(&taking).expect("a folder to spool into");

        let spooled = unnamed_file_under(&[missing.clone(), taking.clone()]).is_ok();
        let refused = unnamed_file_under(std::slice::from_ref(&missing));
        let left = fs::read_dir(&taking)
            .map(Iterator::count)
            .unwrap_or(usize::MAX);
        let _ = fs::remove_dir(&taking);

        assert!(spooled, "a folder that takes a file was passed over");
        assert!(refused.is_err(), "a folder that is not there took a file");
        assert_eq!(left, 0, "the spool left its name behind");
    }

    #[test]
    fn an_explicit_spool_folder_never_falls_back_to_another_folder() {
        let missing =
            env::temp_dir().join(format!("resonate-explicit-spool-missing-{}", process::id()));
        let refused = Spool::beginning_in(
            &[],
            Box::new(Piped(Cursor::new(Vec::new()))),
            None,
            1024,
            Some(&missing),
        );

        assert!(refused.is_err());

        let taking = env::temp_dir().join(format!("resonate-explicit-spool-{}", process::id()));

        fs::create_dir_all(&taking).expect("a writable spool folder");

        let spool = Spool::beginning_in(
            &[1, 2],
            Box::new(Piped(Cursor::new(vec![3]))),
            None,
            1024,
            Some(&taking),
        )
        .map_err(|(source, _)| source)
        .expect("a spool in the selected folder");
        let mut whole = spool.ended_whole().expect("the whole source").stream;
        let mut bytes = Vec::new();

        whole
            .read_to_end(&mut bytes)
            .expect("readable spooled bytes");
        drop((whole, spool));

        let let_go_of = Instant::now();

        while fs::read_dir(&taking).expect("the selected folder").count() > 0
            && let_go_of.elapsed() < A_SPOOL_IS_LET_GO_OF_WITHIN
        {
            thread::sleep(Duration::from_millis(10));
        }

        assert_eq!(bytes, [1, 2, 3]);
        assert_eq!(
            fs::read_dir(&taking).expect("the selected folder").count(),
            0
        );

        fs::remove_dir(&taking).expect("an unnamed spool leaves an empty folder");
    }

    #[test]
    #[cfg(unix)]
    fn a_copy_is_staged_only_in_a_folder_kept_to_this_user() {
        let owner = Owner::this_user();
        let shared = spooled_under();

        let kept = kept_under();

        assert!(!kept.is_empty(), "no folder to stage in");

        for folder in &kept {
            assert!(owner.is_kept_alone(folder), "{folder:?} is open to others");
            assert!(
                shared.iter().all(|open| open != folder),
                "{folder:?} is a shared folder"
            );
            assert!(
                shared.iter().any(|open| folder.parent() == Some(open)),
                "{folder:?} is not under a shared folder"
            );
        }
    }

    #[test]
    #[cfg(unix)]
    fn a_spool_is_kept_on_disc_unless_a_temporary_folder_was_chosen() {
        let folders = spooled_under();

        if env::var_os(CHOSEN_TEMPORARY_FOLDER).is_some_and(|dir| !dir.is_empty()) {
            assert_eq!(folders, [env::temp_dir()]);
        } else {
            assert_eq!(folders, [PathBuf::from(KEPT_ON_DISC), env::temp_dir()]);
        }
    }

    impl MediaStream for Piped {
        fn is_seekable(&self) -> bool {
            false
        }

        fn byte_len(&self) -> Option<u64> {
            None
        }
    }

    fn bytes() -> Vec<u8> {
        (0..=u8::MAX).cycle().take(5_000).collect()
    }

    #[test]
    fn a_spool_streams_what_arrives_and_becomes_seekable_once_it_has_all_arrived() {
        let all = bytes();
        let (head, rest) = all.split_at(100);

        let spool = Spool::beginning_with(head, Box::new(Piped(Cursor::new(rest.to_vec()))), None)
            .map_err(|(source, _)| source)
            .expect("a writable temporary folder");

        let mut streamed = Vec::new();

        spool
            .streamed()
            .read_to_end(&mut streamed)
            .expect("the spool reads to its end");

        assert_eq!(streamed, all);

        assert!(spool.is_whole());

        let mut whole = spool.whole().expect("a spool that has all arrived").stream;

        assert!(whole.is_seekable());
        assert_eq!(whole.byte_len(), Some(all.len() as u64));

        whole.seek(SeekFrom::End(-10)).expect("a seek from its end");

        let mut tail = Vec::new();

        whole.read_to_end(&mut tail).expect("the tail reads");

        assert_eq!(tail, all[all.len() - 10..]);
    }

    #[test]
    fn a_spool_past_its_ceiling_plays_to_there_and_never_claims_to_be_whole() {
        let all = bytes();
        let spool = Spool::beginning_with_at_most(
            &all[..10],
            Box::new(Piped(Cursor::new(all[10..].to_vec()))),
            None,
            1_000,
        )
        .map_err(|(source, _)| source)
        .expect("a writable temporary folder");

        let mut streamed = Vec::new();

        spool
            .streamed()
            .read_to_end(&mut streamed)
            .expect("the spool reads to where it stopped");

        assert_eq!(streamed, all[..1_000]);
        assert!(!spool.is_whole());
        assert!(spool.whole().is_none());
    }

    struct ClaimsToBe(u64);

    impl Read for ClaimsToBe {
        fn read(&mut self, _: &mut [u8]) -> io::Result<usize> {
            Ok(0)
        }
    }

    impl Seek for ClaimsToBe {
        fn seek(&mut self, _: SeekFrom) -> io::Result<u64> {
            Err(io::Error::from(io::ErrorKind::Unsupported))
        }
    }

    impl MediaStream for ClaimsToBe {
        fn is_seekable(&self) -> bool {
            false
        }

        fn byte_len(&self) -> Option<u64> {
            Some(self.0)
        }
    }

    #[test]
    fn a_source_longer_than_the_disc_has_room_for_is_refused_before_anything_is_written() {
        let refused = Spool::beginning_in(
            &[1, 2, 3],
            Box::new(ClaimsToBe(1 << 62)),
            None,
            u64::MAX,
            None,
        );

        assert!(matches!(
            refused,
            Err((Refusal::NoRoom { needed, .. }, _)) if needed == 1 << 62
        ));
    }

    fn let_go_of(folder: &Path) {
        let let_go_of = Instant::now();

        while fs::read_dir(folder).map_or(0, Iterator::count) > 0
            && let_go_of.elapsed() < A_SPOOL_IS_LET_GO_OF_WITHIN
        {
            thread::sleep(Duration::from_millis(10));
        }

        let _ = fs::remove_dir(folder);
    }

    #[test]
    fn a_spool_is_admitted_by_the_room_on_the_volume_of_the_folder_it_is_placed_in() {
        const ROOMY: u64 = 1 << 40;
        const CRAMPED: u64 = 100;
        const NEEDED: u64 = 1_000;

        let roomy = env::temp_dir().join(format!("resonate-roomy-spool-{}", process::id()));
        let cramped = env::temp_dir().join(format!("resonate-cramped-spool-{}", process::id()));

        fs::create_dir_all(&roomy).expect("a roomy folder to spool into");
        fs::create_dir_all(&cramped).expect("a cramped folder to spool into");

        let reported =
            |_: &File, folder: &Path| Some(if folder == roomy { ROOMY } else { CRAMPED });
        let admitted = Spool::beginning_measured(
            &[1, 2, 3],
            Box::new(ClaimsToBe(NEEDED)),
            None,
            u64::MAX,
            Some(&roomy),
            reported,
        )
        .map_err(|(refusal, _)| refusal)
        .map(|spool| spool.ended_whole().is_some());
        let refused = Spool::beginning_measured(
            &[1, 2, 3],
            Box::new(ClaimsToBe(NEEDED)),
            None,
            u64::MAX,
            Some(&cramped),
            reported,
        )
        .map(|_| ());

        let_go_of(&roomy);
        let_go_of(&cramped);

        assert!(
            matches!(admitted, Ok(true)),
            "the roomy folder was not admitted"
        );
        assert!(matches!(
            refused,
            Err((
                Refusal::NoRoom {
                    needed: NEEDED,
                    room: CRAMPED
                },
                _
            ))
        ));
    }

    #[test]
    fn the_ceiling_is_the_room_on_disc_when_the_length_is_unknown_and_a_known_length_must_fit() {
        const GIB: u64 = 1 << 30;

        assert!(matches!(ceiling_for(10, None, 8 * GIB, None), Ok(ceiling) if ceiling == 8 * GIB));
        assert!(
            matches!(ceiling_for(10, None, 8 * GIB, Some(2 * GIB)), Ok(ceiling) if ceiling == 2 * GIB)
        );
        assert!(
            matches!(ceiling_for(10, Some(GIB), 8 * GIB, Some(2 * GIB)), Ok(ceiling) if ceiling == 2 * GIB)
        );
        assert!(matches!(
            ceiling_for(10, Some(3 * GIB), 8 * GIB, Some(2 * GIB)),
            Err(Refusal::NoRoom { needed, room }) if needed == 3 * GIB && room == 2 * GIB
        ));
        assert!(matches!(
            ceiling_for(100, None, 8 * GIB, Some(50)),
            Err(Refusal::NoRoom {
                needed: 100,
                room: 50
            })
        ));
        assert!(matches!(
            ceiling_for(10, Some(20 * GIB), 8 * GIB, Some(9 * GIB)),
            Ok(ceiling) if ceiling == 8 * GIB
        ));
    }
}
