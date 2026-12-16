use std::{fmt, io, path::PathBuf};

use crate::sweep::shown;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("no task named; `cargo xtask help` lists them")]
    NoTask,
    #[error("`{word}` is not a task; `cargo xtask help` lists them")]
    UnknownTask { word: String },
    #[error("`{flag}` is not a flag xtask reads")]
    UnknownFlag { flag: String },
    #[error("`{flag}` needs a value after it")]
    MissingValue { flag: &'static str },
    #[error("`{flag}` does not apply to `{task}`")]
    NotForTask {
        flag: &'static str,
        task: &'static str,
    },
    #[error("ANDROID_HOME is not set; point it at the Android SDK")]
    NoAndroidSdk,
    #[error("cargo-audit is not installed; run `cargo install cargo-audit --locked`")]
    NoCargoAudit,
    #[error("could not start `{program}`")]
    Spawn {
        program: &'static str,
        #[source]
        source: io::Error,
    },
    #[error("asking for {op} failed (exit code {code:?})")]
    Refused { op: Query, code: Option<i32> },
    #[error("could not read {path}")]
    Read {
        path: PathBuf,
        #[source]
        source: io::Error,
    },
    #[error("{path} names no package")]
    Unnamed { path: PathBuf },
    #[error("could not keep a step's output at {path}")]
    Log {
        path: PathBuf,
        #[source]
        source: io::Error,
    },
    #[error("{count} of {of} steps failed")]
    Failed { count: usize, of: usize },
    #[error("`{value}` is not a size for `{flag}`; write one as 40G, 512M or a count of bytes")]
    InvalidSize { flag: &'static str, value: String },
    #[error("`{value}` is not a count of days for `--older-than`")]
    InvalidDays { value: String },
    #[error("`{word}` names no build folder; `cargo xtask help` lists them")]
    UnknownFolder { word: String },
    #[error("could not take the build lock {path}")]
    Lock {
        path: PathBuf,
        #[source]
        source: io::Error,
    },
    #[error("could not remove {path}")]
    Remove {
        path: PathBuf,
        #[source]
        source: io::Error,
    },
    #[error("could not read the free space where {path} is")]
    FreeSpace {
        path: PathBuf,
        #[source]
        source: io::Error,
    },
    #[error(
        "only {} free, under the {} floor; run `cargo xtask sweep`, lower a budget with --budget or remove a folder named above",
        shown(*.free),
        shown(*.floor)
    )]
    UnderTheFloor { free: u64, floor: u64 },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Query {
    WorkspaceRoot,
    MergeBase,
    Differing,
    Untracked,
    Dependents,
    Worktrees,
    FullFeatures,
    HeadlessFeatures,
    HeadlessDirect,
}

impl fmt::Display for Query {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(match self {
            Self::WorkspaceRoot => "where the workspace is",
            Self::MergeBase => "the commit to compare against",
            Self::Differing => "the files changed",
            Self::Untracked => "the files not yet tracked",
            Self::Dependents => "the packages depending on those changed",
            Self::Worktrees => "the checkouts of this repository",
            Self::FullFeatures => "the features the workspace resolves",
            Self::HeadlessFeatures => "the features the headless workspace resolves",
            Self::HeadlessDirect => "the headless packages' direct dependencies",
        })
    }
}

#[cfg(test)]
mod tests {
    use super::Error;

    #[test]
    fn error_stays_small_enough_for_result_large_err() {
        assert!(size_of::<Error>() <= 128, "{}", size_of::<Error>());
    }
}
