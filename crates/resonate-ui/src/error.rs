use std::result;

use thiserror::Error;

use crate::{ChordSpelling, ConfigKey, KeyAction, KeyHolder, KeySpelling};

#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq)]
pub enum WindowKind {
    Main,
}

#[derive(Debug, Error)]
pub enum Error {
    #[error("the {kind:?} window could not be opened")]
    WindowOpen { kind: WindowKind },

    #[error("the {key:?} setting could not be saved")]
    SettingNotStored { key: ConfigKey },

    #[error("{action} is not an action a key can be bound to")]
    KeyActionUnknown { action: KeySpelling },

    #[error("{chord} for {action} is not one key and the keys held with it")]
    ChordUnread {
        action: KeyAction,
        chord: ChordSpelling,
    },

    #[error("{chord} is bound both to {one} and to {other}")]
    KeysCollide {
        chord: ChordSpelling,
        one: KeyAction,
        other: KeyHolder,
    },

    #[error(transparent)]
    Engine(#[from] resonate_engine::Error),

    #[error(transparent)]
    Library(#[from] resonate_library::Error),

    #[cfg(any(test, feature = "lab"))]
    #[error("the {scene} scene could not be built")]
    Scene {
        scene: resonate_lab::SceneName,
        #[source]
        source: resonate_lab::Error,
    },

    #[cfg(any(test, feature = "lab"))]
    #[error("the songs of the {scene} scene could not be read into its catalog")]
    SceneCatalog {
        scene: resonate_lab::SceneName,
        #[source]
        source: Box<resonate_library::Error>,
    },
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
