use std::{io, path::PathBuf, result, time::Duration};

use thiserror::Error;

#[cfg(target_os = "linux")]
use crate::shoot::Tool;
use crate::switches::Switch;

#[derive(Debug, Error)]
pub enum Error {
    #[error("no {switch} is spelled {spelled}")]
    Unspelled { switch: Switch, spelled: String },

    #[error("{spelled} is no size; write it as WIDTHxHEIGHT, as 1280x820")]
    UnreadableSize { spelled: String },

    #[error("no scene was opened before, so name one (ui-lab list names them)")]
    NothingToReopen,

    #[error("neither XDG_STATE_HOME nor HOME names a folder to keep the last scene in")]
    NoStateFolder,

    #[error("the last scene could not be read from {path}")]
    StateUnread {
        path: PathBuf,
        #[source]
        source: io::Error,
    },

    #[error("the last scene could not be kept in {path}")]
    StateUnkept {
        path: PathBuf,
        #[source]
        source: io::Error,
    },

    #[error("the logging could not be installed twice")]
    LoggingAlreadyInstalled,

    #[error("the scene could not be staged")]
    Staged(#[source] Box<resonate_ui::Error>),

    #[error("the window over the scene could not be opened")]
    WindowUnopened(#[source] Box<resonate_ui::Error>),

    #[error("the window over the scene was gone before its switches were applied")]
    RootGone,

    #[error("the readiness of the window could not be told through {path}")]
    ReadinessUntold {
        path: PathBuf,
        #[source]
        source: io::Error,
    },

    #[cfg(target_os = "linux")]
    #[error("{tool} is not installed, and a shot is taken through it")]
    ToolMissing { tool: Tool },

    #[cfg(target_os = "linux")]
    #[error("{tool} could not be started")]
    ToolUnstarted {
        tool: Tool,
        #[source]
        source: io::Error,
    },

    #[cfg(target_os = "linux")]
    #[error("{tool} could not be waited on")]
    ToolUnwaited {
        tool: Tool,
        #[source]
        source: io::Error,
    },

    #[cfg(target_os = "linux")]
    #[error("{tool} ended before the shot was taken; its log is in {log}")]
    ToolEnded { tool: Tool, log: PathBuf },

    #[cfg(target_os = "linux")]
    #[error("{tool} was not ready within {waited:?}; its log is in {log}")]
    ToolNotReady {
        tool: Tool,
        waited: Duration,
        log: PathBuf,
    },

    #[cfg(target_os = "linux")]
    #[error(
        "neither XDG_RUNTIME_DIR nor /run/user names a folder the compositor's socket can be in"
    )]
    NoRuntimeFolder,

    #[cfg(target_os = "linux")]
    #[error("the scratch folder {path} could not be made")]
    ScratchUnmade {
        path: PathBuf,
        #[source]
        source: io::Error,
    },

    #[cfg(target_os = "linux")]
    #[error("the folder the shot is written in could not be found from {out}")]
    OutUnplaced {
        out: PathBuf,
        #[source]
        source: io::Error,
    },

    #[cfg(target_os = "linux")]
    #[error("spectacle wrote no picture to {out}; the logs are in {scratch}")]
    NoShot { out: PathBuf, scratch: PathBuf },

    #[cfg(target_os = "linux")]
    #[error("the hosted shot failed; the logs are in {scratch}")]
    HostedShotFailed { scratch: PathBuf },
}

pub type Result<T> = result::Result<T, Error>;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn error_stays_small_enough_for_result_large_err() {
        assert!(size_of::<Error>() <= 128, "{}", size_of::<Error>());
    }
}
