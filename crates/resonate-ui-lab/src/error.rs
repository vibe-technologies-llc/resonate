use std::{fmt, io, path::PathBuf, result, time::Duration};

#[cfg(target_os = "linux")]
use resonate_lab::SceneName;
use thiserror::Error;

use crate::switches::Switch;
#[cfg(target_os = "linux")]
use crate::{references::Reference, shoot::Tool};

#[cfg(target_os = "linux")]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Unsettled(pub resonate_ui::Unsettled);

#[cfg(target_os = "linux")]
impl fmt::Display for Unsettled {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(match self.0 {
            resonate_ui::Unsettled::Catalog => "the catalog read",
            resonate_ui::Unsettled::Player => "the player state",
            resonate_ui::Unsettled::Covers => "cover decoding",
            resonate_ui::Unsettled::Lyrics => "lyrics loading",
            resonate_ui::Unsettled::Layout => "layout measurement",
            resonate_ui::Unsettled::Motion => "motion",
            resonate_ui::Unsettled::Scrollbar => "a scrollbar fade",
        })
    }
}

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
        "the scene {scene} did not settle within {waited:?} ({because} still running); its log is in {log}"
    )]
    SceneUnsettled {
        scene: SceneName,
        because: Unsettled,
        waited: Duration,
        log: PathBuf,
    },

    #[cfg(target_os = "linux")]
    #[error("the window's readiness could not be read from {path}")]
    ReadinessUnread {
        path: PathBuf,
        #[source]
        source: io::Error,
    },

    #[cfg(target_os = "linux")]
    #[error("the window's readiness in {path} was unreadable")]
    ReadinessUnreadable { path: PathBuf },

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

    #[cfg(target_os = "linux")]
    #[error("no reference is named {spelled} (ui-lab list names them)")]
    NoSuchReference { spelled: String },

    #[cfg(target_os = "linux")]
    #[error("the reference {reference} could not be shot")]
    ReferenceUnshot { reference: Reference },

    #[cfg(target_os = "linux")]
    #[error("the references kept in {folder} could not be listed")]
    ReferencesUnlisted {
        folder: PathBuf,
        #[source]
        source: io::Error,
    },

    #[cfg(target_os = "linux")]
    #[error("the stale reference {path} could not be removed")]
    StaleUnremoved {
        path: PathBuf,
        #[source]
        source: io::Error,
    },

    #[cfg(target_os = "linux")]
    #[error("{path} could not be opened")]
    PictureUnopened {
        path: PathBuf,
        #[source]
        source: io::Error,
    },

    #[cfg(target_os = "linux")]
    #[error("{path} could not be read as a PNG")]
    PictureUnread {
        path: PathBuf,
        #[source]
        source: Box<png::DecodingError>,
    },

    #[cfg(target_os = "linux")]
    #[error("{path} is {colour:?} at {depth:?}, and a reference is compared as 8-bit colour")]
    PictureUnsupported {
        path: PathBuf,
        colour: png::ColorType,
        depth: png::BitDepth,
    },

    #[cfg(target_os = "linux")]
    #[error("{path} holds fewer bytes than its pixels")]
    PictureTruncated { path: PathBuf },

    #[cfg(target_os = "linux")]
    #[error("{path} could not be created")]
    PictureUncreated {
        path: PathBuf,
        #[source]
        source: io::Error,
    },

    #[cfg(target_os = "linux")]
    #[error("{path} could not be written as a PNG")]
    PictureUnwritten {
        path: PathBuf,
        #[source]
        source: Box<png::EncodingError>,
    },

    #[cfg(target_os = "linux")]
    #[error(
        "references no longer matching the screen: {changed}; the shots and marked changes are in {scratch}, and cargo ui-lab record takes the new ones"
    )]
    ScreensChanged { changed: usize, scratch: PathBuf },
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
