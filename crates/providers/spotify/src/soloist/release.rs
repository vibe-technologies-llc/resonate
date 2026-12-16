use std::{
    fs::{self, File, OpenOptions},
    io::{self, Read, Write},
    path::{Component, Path, PathBuf},
    process::{Command, ExitStatus, Stdio},
    thread,
    time::{Duration, Instant},
};

use flate2::read::GzDecoder;
use resonate_core::{CivilDate, SourceId, writer::Held};
use resonate_fetch::{Ranged, Unfetched};
use resonate_providers::{Error, ProviderOp, Result};
use ureq::Agent;

use crate::SCHEME;

pub const SOLOIST_CDN: &str = "https://soloist-builds.spotifycdn.com/";
pub const A_BUILD_LASTS_DAYS: i64 = 90;
pub const FETCHED_AGAIN_WITHIN_DAYS: i64 = 7;
pub const ARCHIVE_BYTES_AT_MOST: u64 = 256 * 1024 * 1024;
pub const PROGRAM_BYTES_AT_MOST: u64 = 200 * 1024 * 1024;
const VERSION_ASKED_WITHIN: Duration = Duration::from_secs(10);
const LOOKED_AT_EVERY: Duration = Duration::from_millis(20);
const RESUMED_AFTER: Duration = Duration::from_secs(2);
const RANGE_PAST_THE_END: u16 = 416;
const EXPIRED_EXIT_CODE: i32 = 10;
const COPIED_AT_ONCE: usize = 256 * 1024;
const PARTIAL_EXTENSION: &str = ".partial";
const STAGED_EXTENSION: &str = ".staged";
const DATE_DIGITS: usize = 8;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Target {
    LinuxX86_64,
    LinuxArm64,
    LinuxArm32,
    MacArm64,
    WindowsX86_64,
}

impl Target {
    #[must_use]
    pub const fn here() -> Option<Self> {
        if cfg!(all(target_os = "linux", target_arch = "x86_64")) {
            Some(Self::LinuxX86_64)
        } else if cfg!(all(target_os = "linux", target_arch = "aarch64")) {
            Some(Self::LinuxArm64)
        } else if cfg!(all(target_os = "linux", target_arch = "arm")) {
            Some(Self::LinuxArm32)
        } else if cfg!(all(target_os = "macos", target_arch = "aarch64")) {
            Some(Self::MacArm64)
        } else if cfg!(all(target_os = "windows", target_arch = "x86_64")) {
            Some(Self::WindowsX86_64)
        } else {
            None
        }
    }

    #[must_use]
    pub const fn archive(self) -> &'static str {
        match self {
            Self::LinuxX86_64 => "soloist_release_x86_64.tar.gz",
            Self::LinuxArm64 => "soloist_release_arm64.tar.gz",
            Self::LinuxArm32 => "soloist_release_arm32.tar.gz",
            Self::MacArm64 => "soloist_release_osx_arm64.tar.gz",
            Self::WindowsX86_64 => "soloist_release_windows_x86_64.zip",
        }
    }

    #[must_use]
    pub const fn program(self) -> &'static str {
        match self {
            Self::WindowsX86_64 => "soloist.exe",
            _ => "soloist",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Build {
    pub version: Box<str>,
    pub built: CivilDate,
}

impl Build {
    #[must_use]
    pub fn read(line: &str) -> Option<Self> {
        let words: Vec<&str> = line.split_whitespace().collect();
        let at = words.iter().position(|word| *word == "build")?;

        let version = at.checked_sub(1).and_then(|before| words.get(before))?;
        let built = words[at + 1..].iter().find_map(|word| dated(word))?;

        Some(Self {
            version: (*version).into(),
            built,
        })
    }

    fn built_day(&self) -> i64 {
        self.built.day_since_the_epoch().unwrap_or_default()
    }

    #[must_use]
    pub fn expires(&self) -> CivilDate {
        CivilDate::of_day(self.built_day() + A_BUILD_LASTS_DAYS)
    }

    #[must_use]
    pub fn fetch_again(&self, today: CivilDate) -> bool {
        let lapses = self.built_day() + A_BUILD_LASTS_DAYS;

        today
            .day_since_the_epoch()
            .is_some_and(|day| day >= lapses - FETCHED_AGAIN_WITHIN_DAYS)
    }
}

fn dated(word: &str) -> Option<CivilDate> {
    let digits = word.strip_prefix('(')?.strip_suffix(')')?;

    if digits.len() != DATE_DIGITS || !digits.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }

    let date = CivilDate {
        year: digits[..4].parse().ok()?,
        month: digits[4..6].parse().ok()?,
        day: digits[6..].parse().ok()?,
    };

    (CivilDate::of_day(date.day_since_the_epoch()?) == date).then_some(date)
}

fn provider() -> SourceId {
    SourceId::new(SCHEME).expect("a source name that is usable")
}

fn unreadable() -> Error {
    Error::Unreadable {
        provider: provider(),
        op: ProviderOp::Download,
    }
}

fn io_failed(source: io::Error) -> Error {
    Error::Io {
        provider: provider(),
        op: ProviderOp::Download,
        source,
    }
}

pub fn build_of(program: &Path) -> Result<Build> {
    let mut command = Command::new(program);

    command
        .arg("--version")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    without_a_console_window(&mut command);

    let mut child = command.spawn().map_err(|source| Error::ToolNotRun {
        provider: provider(),
        op: ProviderOp::Download,
        source,
    })?;

    let Some(status) = exited_within(&mut child, VERSION_ASKED_WITHIN)? else {
        return Err(Error::ToolFailed {
            provider: provider(),
            op: ProviderOp::Download,
            code: None,
        });
    };

    match status.code() {
        Some(EXPIRED_EXIT_CODE) => {
            return Err(Error::ToolExpired {
                provider: provider(),
            });
        }
        Some(0) => {}
        code => {
            return Err(Error::ToolFailed {
                provider: provider(),
                op: ProviderOp::Download,
                code,
            });
        }
    }

    let mut said = Vec::new();

    if let Some(mut stdout) = child.stdout.take() {
        stdout.read_to_end(&mut said).map_err(io_failed)?;
    }

    String::from_utf8_lossy(&said)
        .lines()
        .find_map(Build::read)
        .ok_or_else(unreadable)
}

fn exited_within(child: &mut std::process::Child, within: Duration) -> Result<Option<ExitStatus>> {
    let began = Instant::now();

    loop {
        if let Some(status) = child.try_wait().map_err(io_failed)? {
            return Ok(Some(status));
        }
        if began.elapsed() >= within {
            let _ = child.kill();
            let _ = child.wait();
            return Ok(None);
        }
        thread::sleep(LOOKED_AT_EVERY);
    }
}

#[cfg(windows)]
fn without_a_console_window(command: &mut Command) {
    use std::os::windows::process::CommandExt;

    const CREATE_NO_WINDOW: u32 = 0x0800_0000;

    command.creation_flags(CREATE_NO_WINDOW);
}

#[cfg(not(windows))]
fn without_a_console_window(_command: &mut Command) {}

pub fn fetched(agent: &Agent, cdn: &str, target: Target, into: &Path) -> Result<PathBuf> {
    fs::create_dir_all(into).map_err(io_failed)?;

    let url = format!("{}/{}", cdn.trim_end_matches('/'), target.archive());
    let partial = into.join(format!("{}{PARTIAL_EXTENSION}", target.archive()));

    downloaded(agent, &url, &partial)?;

    let kept = unpacked(target, &partial, into);
    let _ = fs::remove_file(&partial);
    kept
}

fn downloaded(agent: &Agent, url: &str, partial: &Path) -> Result<()> {
    let mut started_over = false;

    loop {
        let from = fs::metadata(partial).map_or(0, |meta| meta.len());

        match copied(agent, url, partial, from) {
            Ok(()) => return Ok(()),
            Err(Copying::Stale) if !started_over => {
                started_over = true;
                let _ = fs::remove_file(partial);
            }
            Err(Copying::Stale) => return Err(unreadable()),
            Err(Copying::Failed(error)) => return Err(error),
        }
    }
}

enum Copying {
    Stale,
    Failed(Error),
}

impl From<Error> for Copying {
    fn from(error: Error) -> Self {
        Self::Failed(error)
    }
}

fn unfetched(unfetched: Unfetched) -> Error {
    match unfetched {
        Unfetched::Refused(status) | Unfetched::AskedLater { status, .. } => Error::Refused {
            provider: provider(),
            op: ProviderOp::Download,
            status,
        },
        Unfetched::Redirected(redirect) => Error::Redirected {
            provider: provider(),
            op: ProviderOp::Download,
            redirect,
        },
        other => io_failed(other.into_io()),
    }
}

fn copied(agent: &Agent, url: &str, partial: &Path, from: u64) -> std::result::Result<(), Copying> {
    let mut source = match Ranged::opened_from(agent.clone(), url.to_owned(), from, RESUMED_AFTER) {
        Ok(source) => source,
        Err(Unfetched::Refused(RANGE_PAST_THE_END)) if from > 0 => return Ok(()),
        Err(Unfetched::Changed | Unfetched::Misranged) if from > 0 => return Err(Copying::Stale),
        Err(other) => return Err(unfetched(other).into()),
    };

    let announced = source
        .total()
        .or_else(|| source.length().map(|to_come| to_come + from));

    if announced.is_some_and(|size| size > ARCHIVE_BYTES_AT_MOST) {
        return Err(unreadable().into());
    }

    let mut file = OpenOptions::new()
        .create(true)
        .append(true)
        .open(partial)
        .map_err(io_failed)?;
    let _held = Held::over(file.try_clone().map_err(io_failed)?);

    let mut buffer = vec![0_u8; COPIED_AT_ONCE];
    let mut written = from;

    loop {
        let read = match source.read(&mut buffer) {
            Ok(0) => break,
            Ok(read) => read,
            Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
            Err(error) => return Err(io_failed(error).into()),
        };

        written += read as u64;

        if written > ARCHIVE_BYTES_AT_MOST {
            return Err(unreadable().into());
        }
        file.write_all(&buffer[..read]).map_err(io_failed)?;
    }

    file.sync_all().map_err(io_failed)?;
    Ok(())
}

fn unpacked(target: Target, archive: &Path, into: &Path) -> Result<PathBuf> {
    #[cfg(windows)]
    if target == Target::WindowsX86_64 {
        return zipped(target, archive, into);
    }

    tarred(target, archive, into)
}

fn tarred(target: Target, archive: &Path, into: &Path) -> Result<PathBuf> {
    let file = File::open(archive).map_err(io_failed)?;
    let mut entries = tar::Archive::new(GzDecoder::new(file));

    let mut found = None;

    for entry in entries.entries().map_err(io_failed)? {
        let mut entry = entry.map_err(io_failed)?;
        let path = entry.path().map_err(io_failed)?.into_owned();

        if climbs(&path) {
            return Err(unreadable());
        }
        if !entry.header().entry_type().is_file() || !is_the_program(&path, target) {
            continue;
        }
        if entry.size() > PROGRAM_BYTES_AT_MOST {
            return Err(unreadable());
        }
        found = Some(kept(&mut entry, target, into)?);
    }

    found.ok_or_else(unreadable)
}

#[cfg(windows)]
fn zipped(target: Target, archive: &Path, into: &Path) -> Result<PathBuf> {
    let file = File::open(archive).map_err(io_failed)?;
    let mut entries = zip::ZipArchive::new(file).map_err(|_| unreadable())?;

    let mut found = None;

    for index in 0..entries.len() {
        let mut entry = entries.by_index(index).map_err(|_| unreadable())?;
        let path = entry.enclosed_name().ok_or_else(unreadable)?;

        if !entry.is_file() || !is_the_program(&path, target) {
            continue;
        }
        if entry.size() > PROGRAM_BYTES_AT_MOST {
            return Err(unreadable());
        }
        found = Some(kept(&mut entry, target, into)?);
    }

    found.ok_or_else(unreadable)
}

fn climbs(path: &Path) -> bool {
    path.components()
        .any(|part| matches!(part, Component::ParentDir))
}

fn is_the_program(path: &Path, target: Target) -> bool {
    path.file_name()
        .is_some_and(|name| name == target.program())
}

fn kept(from: &mut impl Read, target: Target, into: &Path) -> Result<PathBuf> {
    let program = into.join(target.program());
    let staged = into.join(format!("{}{STAGED_EXTENSION}", target.program()));

    {
        let held = Held::taken_over(&staged).map_err(io_failed)?;
        let mut file = held.file();
        let written = io::copy(&mut from.take(PROGRAM_BYTES_AT_MOST + 1), &mut file);

        let outcome = match written {
            Ok(written) if written > PROGRAM_BYTES_AT_MOST => Err(unreadable()),
            Ok(_) => file
                .sync_all()
                .and_then(|()| executable(file))
                .map_err(io_failed),
            Err(error) => Err(io_failed(error)),
        };

        if let Err(error) = outcome {
            drop(held);
            let _ = fs::remove_file(&staged);
            return Err(error);
        }
    }

    fs::rename(&staged, &program).map_err(|error| {
        let _ = fs::remove_file(&staged);
        io_failed(error)
    })?;
    Ok(program)
}

#[cfg(unix)]
fn executable(file: &File) -> io::Result<()> {
    use std::os::unix::fs::PermissionsExt;

    const EXECUTABLE_MODE: u32 = 0o755;

    file.set_permissions(fs::Permissions::from_mode(EXECUTABLE_MODE))
}

#[cfg(not(unix))]
fn executable(_file: &File) -> io::Result<()> {
    Ok(())
}
