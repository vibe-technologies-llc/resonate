use std::{
    fs::{File, OpenOptions},
    io,
    path::Path,
    process,
    time::{Duration, SystemTime},
};

const RUNNING_PROCESSES: &str = "/proc";

pub const UNHELD_AND_UNTOUCHED_FOR: Duration = Duration::from_secs(10);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Writer {
    Living,
    Gone,
}

pub struct Held(File);

impl Held {
    pub fn made(path: &Path) -> io::Result<Self> {
        Ok(Self::over(File::create_new(path)?))
    }

    pub fn made_closed(path: &Path) -> io::Result<Self> {
        let mut options = OpenOptions::new();

        options.read(true).write(true).create_new(true);
        Ok(Self::over(closing::to_others(&mut options).open(path)?))
    }

    pub fn taken_over(path: &Path) -> io::Result<Self> {
        Self::claimed_and_emptied(path, &mut OpenOptions::new())
    }

    pub fn taken_over_closed(path: &Path) -> io::Result<Self> {
        let held = Self::claimed_and_emptied(path, closing::to_others(&mut OpenOptions::new()))?;

        closing::now(&held.0)?;
        Ok(held)
    }

    fn claimed_and_emptied(path: &Path, options: &mut OpenOptions) -> io::Result<Self> {
        Self::emptied_by(
            path,
            options.read(true).write(true).create(true).truncate(false),
            |path, options| holding::claimed(path, options, Lockless::Refused),
        )
    }

    fn emptied_by(
        path: &Path,
        options: &OpenOptions,
        claim: impl FnOnce(&Path, &OpenOptions) -> io::Result<File>,
    ) -> io::Result<Self> {
        let file = claim(path, options)?;

        file.set_len(0)?;
        Ok(Self(file))
    }

    pub fn resumed(path: &Path) -> io::Result<Self> {
        holding::claimed(
            path,
            OpenOptions::new().read(true).write(true),
            Lockless::Tolerated,
        )
        .map(Self)
    }

    pub fn over(file: File) -> Self {
        holding::hold(&file);
        Self(file)
    }

    pub const fn file(&self) -> &File {
        &self.0
    }
}

pub fn writer_of(path: &Path, stamped: u32) -> Writer {
    match holding::looked_at(path) {
        Looked::Held => Writer::Living,
        Looked::Unheld(file) if unheld_long_enough(&file) => Writer::Gone,
        Looked::Unheld(_) | Looked::Unknowable => by_its_stamp(stamped),
    }
}

#[cfg(unix)]
mod closing {
    use std::{
        fs::{File, OpenOptions, Permissions},
        io,
        os::unix::fs::{OpenOptionsExt as _, PermissionsExt as _},
    };

    const OURS_ALONE: u32 = 0o600;

    pub(super) fn to_others(options: &mut OpenOptions) -> &mut OpenOptions {
        options.mode(OURS_ALONE)
    }

    pub(super) fn now(file: &File) -> io::Result<()> {
        file.set_permissions(Permissions::from_mode(OURS_ALONE))
    }
}

#[cfg(windows)]
mod closing {
    use std::{
        fs::{File, OpenOptions},
        io,
    };

    pub(super) const fn to_others(options: &mut OpenOptions) -> &mut OpenOptions {
        options
    }

    pub(super) const fn now(_: &File) -> io::Result<()> {
        Ok(())
    }
}

#[derive(Clone, Copy)]
enum Lockless {
    Tolerated,
    Refused,
}

enum Looked {
    Held,
    Unheld(File),
    Unknowable,
}

#[cfg(unix)]
mod holding {
    use std::{
        fs::{File, OpenOptions, TryLockError},
        io,
        path::Path,
    };

    use super::{Lockless, Looked};

    pub(super) fn claimed(
        path: &Path,
        options: &OpenOptions,
        lockless: Lockless,
    ) -> io::Result<File> {
        claimed_by(path, options, lockless, File::try_lock)
    }

    pub(super) fn claimed_by(
        path: &Path,
        options: &OpenOptions,
        lockless: Lockless,
        lock: impl FnOnce(&File) -> Result<(), TryLockError>,
    ) -> io::Result<File> {
        let file = options.open(path)?;
        match (lock(&file), lockless) {
            (Ok(()), _) | (Err(TryLockError::Error(_)), Lockless::Tolerated) => Ok(file),
            (Err(TryLockError::Error(error)), Lockless::Refused) => Err(error),
            (Err(TryLockError::WouldBlock), _) => Err(io::ErrorKind::WouldBlock.into()),
        }
    }

    pub(super) fn hold(file: &File) {
        let _ = file.lock();
    }

    pub(super) fn looked_at(path: &Path) -> Looked {
        let opened = OpenOptions::new()
            .read(true)
            .write(true)
            .open(path)
            .or_else(|_| File::open(path));
        let Ok(file) = opened else {
            return Looked::Unknowable;
        };
        match file.try_lock() {
            Err(TryLockError::WouldBlock) => Looked::Held,
            Err(TryLockError::Error(_)) => Looked::Unknowable,
            Ok(()) => Looked::Unheld(file),
        }
    }
}

#[cfg(windows)]
mod holding {
    use std::{
        fs::{File, OpenOptions},
        io,
        os::windows::fs::OpenOptionsExt as _,
        path::Path,
    };

    use super::{Lockless, Looked};

    const ERROR_SHARING_VIOLATION: i32 = 32;
    const FILE_SHARE_DELETE: u32 = 0x0000_0004;

    pub(super) fn claimed(path: &Path, options: &OpenOptions, _: Lockless) -> io::Result<File> {
        match looked_at(path) {
            Looked::Held => Err(io::ErrorKind::WouldBlock.into()),

            Looked::Unheld(probe) => {
                drop(probe);
                options.open(path)
            }

            Looked::Unknowable => options.open(path),
        }
    }

    pub(super) const fn hold(_: &File) {}

    pub(super) fn looked_at(path: &Path) -> Looked {
        match OpenOptions::new()
            .read(true)
            .share_mode(FILE_SHARE_DELETE)
            .open(path)
        {
            Ok(file) => Looked::Unheld(file),
            Err(error) if error.raw_os_error() == Some(ERROR_SHARING_VIOLATION) => Looked::Held,
            Err(_) => Looked::Unknowable,
        }
    }
}

fn unheld_long_enough(file: &File) -> bool {
    file.metadata()
        .and_then(|held| held.modified())
        .ok()
        .and_then(|modified| SystemTime::now().duration_since(modified).ok())
        .is_some_and(|untouched| untouched >= UNHELD_AND_UNTOUCHED_FOR)
}

fn by_its_stamp(stamped: u32) -> Writer {
    let processes = Path::new(RUNNING_PROCESSES);
    let living = stamped == process::id()
        || !processes.is_dir()
        || processes.join(stamped.to_string()).exists();
    match living {
        true => Writer::Living,
        false => Writer::Gone,
    }
}

#[cfg(test)]
mod tests {
    use std::{env, fs, path::PathBuf};

    use super::*;

    const NEVER_A_PROCESS: u32 = 999_999_999;
    const INIT: u32 = 1;

    struct Scratch(PathBuf);

    impl Scratch {
        fn new(name: &str) -> Self {
            let path = env::temp_dir().join(format!("resonate-writer-{}-{name}", process::id()));
            let _ = fs::remove_file(&path);
            Self(path)
        }

        fn aged(&self) {
            let long_ago = SystemTime::now() - UNHELD_AND_UNTOUCHED_FOR * 2;

            File::options()
                .write(true)
                .open(&self.0)
                .and_then(|file| file.set_modified(long_ago))
                .expect("an aged file");
        }
    }

    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = fs::remove_file(&self.0);
        }
    }

    #[test]
    fn a_held_file_is_living_whatever_process_its_stamp_names() {
        let scratch = Scratch::new("held");

        let held = Held::made(&scratch.0).expect("a held file");

        scratch.aged();

        assert_eq!(writer_of(&scratch.0, NEVER_A_PROCESS), Writer::Living);

        drop(held);

        assert_eq!(writer_of(&scratch.0, NEVER_A_PROCESS), Writer::Gone);
    }

    #[test]
    fn an_unheld_file_left_alone_is_gone_though_its_stamp_names_a_running_process() {
        let scratch = Scratch::new("unheld");

        fs::write(&scratch.0, b"left").expect("a file");

        let fresh = writer_of(&scratch.0, INIT);

        scratch.aged();

        let aged = writer_of(&scratch.0, INIT);
        let ours = writer_of(&scratch.0, process::id());

        assert_eq!(fresh, Writer::Living);
        assert_eq!(aged, Writer::Gone);
        assert_eq!(ours, Writer::Gone);
    }

    #[test]
    #[cfg(target_os = "linux")]
    fn a_fresh_unheld_file_is_gone_only_where_its_stamp_names_no_running_process() {
        let scratch = Scratch::new("fresh");

        fs::write(&scratch.0, b"just made").expect("a file");

        assert_eq!(writer_of(&scratch.0, process::id()), Writer::Living);
        assert_eq!(writer_of(&scratch.0, NEVER_A_PROCESS), Writer::Gone);
    }

    #[test]
    fn a_file_taken_over_is_emptied_unless_a_living_writer_holds_it() {
        let scratch = Scratch::new("taken");

        fs::write(&scratch.0, b"what a dead run left").expect("a file");

        let taken = Held::taken_over(&scratch.0).expect("taken over");
        let refused = Held::taken_over(&scratch.0).map(drop);

        assert_eq!(fs::read(&scratch.0).expect("the file"), b"");
        assert_eq!(
            refused.map_err(|error| error.kind()),
            Err(io::ErrorKind::WouldBlock)
        );

        drop(taken);
    }

    #[test]
    #[cfg(unix)]
    fn a_closed_file_is_made_and_taken_over_open_to_nobody_else() {
        use std::os::unix::fs::PermissionsExt as _;

        const OURS_ALONE: u32 = 0o600;
        const OPEN_TO_READERS: u32 = 0o644;

        let made = Scratch::new("made-closed");
        let taken = Scratch::new("taken-closed");

        fs::write(&taken.0, b"what a dead run left").expect("a file");
        fs::set_permissions(&taken.0, fs::Permissions::from_mode(OPEN_TO_READERS))
            .expect("a file open to readers");

        let made_held = Held::made_closed(&made.0).expect("made");
        let taken_held = Held::taken_over_closed(&taken.0).expect("taken over");
        let mode_of =
            |path: &Path| fs::metadata(path).expect("a file").permissions().mode() & 0o777;

        assert_eq!(mode_of(&made.0), OURS_ALONE);
        assert_eq!(mode_of(&taken.0), OURS_ALONE);
        assert_eq!(fs::read(&taken.0).expect("the file"), b"");

        drop((made_held, taken_held));
    }

    #[test]
    #[cfg(unix)]
    fn a_claim_the_filesystem_cannot_lock_is_refused_before_the_file_is_emptied() {
        use std::fs::TryLockError;

        let scratch = Scratch::new("lockless");

        fs::write(&scratch.0, b"what another writer holds").expect("a file");

        let unlockable = |_: &File| Err(TryLockError::Error(io::ErrorKind::Unsupported.into()));
        let options = {
            let mut options = OpenOptions::new();

            options.read(true).write(true).create(true).truncate(false);
            options
        };

        let refused = Held::emptied_by(&scratch.0, &options, |path, options| {
            holding::claimed_by(path, options, Lockless::Refused, unlockable)
        })
        .map(drop);
        let tolerated = holding::claimed_by(&scratch.0, &options, Lockless::Tolerated, unlockable);

        assert_eq!(
            refused.map_err(|error| error.kind()),
            Err(io::ErrorKind::Unsupported)
        );
        assert!(tolerated.is_ok());
        assert_eq!(
            fs::read(&scratch.0).expect("the file"),
            b"what another writer holds"
        );
    }

    #[test]
    fn a_file_resumed_keeps_what_it_held_unless_a_living_writer_holds_it() {
        let scratch = Scratch::new("resumed");

        fs::write(&scratch.0, b"what a dead run left").expect("a file");

        let resumed = Held::resumed(&scratch.0).expect("resumed");
        let refused = Held::resumed(&scratch.0).map(drop);

        assert_eq!(
            fs::read(&scratch.0).expect("the file"),
            b"what a dead run left"
        );
        assert_eq!(
            refused.map_err(|error| error.kind()),
            Err(io::ErrorKind::WouldBlock)
        );

        drop(resumed);

        assert!(Held::resumed(&scratch.0).is_ok());
    }

    #[test]
    fn a_file_that_is_not_there_cannot_be_resumed() {
        let scratch = Scratch::new("absent");

        let refused = Held::resumed(&scratch.0).map(drop);

        assert_eq!(
            refused.map_err(|error| error.kind()),
            Err(io::ErrorKind::NotFound)
        );
    }
}
