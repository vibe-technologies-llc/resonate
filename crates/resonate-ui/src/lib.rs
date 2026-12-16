#[macro_use]
mod keys;
mod analysis;
mod analysis_plot;
mod app;
mod app_menu;
mod asking;
mod backdrop;
mod bus_heard;
#[cfg(target_os = "linux")]
mod clipboard;
#[cfg(not(target_os = "linux"))]
#[path = "clipboard_gpui.rs"]
mod clipboard;
mod connecting;
mod downloads;
mod drawing;
#[cfg(test)]
mod driven;
mod edit;
mod equaliser;
mod error;
mod fonts;
mod format;
mod held;
mod icons;
mod keymap;
mod launcher;
mod listening;
mod lyrics;
mod measure;
mod models;
mod motion;
#[cfg(feature = "lab")]
mod on_stage;
mod pace;
mod recent;
mod serial;
mod served;
mod serving;
mod settings;
mod settling;
mod setups;
mod sleeve;
mod spectrum;
#[cfg(any(test, feature = "lab"))]
mod staged;
mod stereo;
mod system;
mod theme;
mod toast;
mod together;
mod views;
mod wash;
mod words {
    include!(concat!(env!("OUT_DIR"), "/words.rs"));
}
mod wrapped_card;

pub(crate) use resonate_core::ConfigKey;

#[cfg(any(test, feature = "lab"))]
pub use crate::staged::{Staged, lab_root, stage};
pub use crate::{
    app::{Bus, Leaving, Lookups, PlayerModel, ResonateApp, run},
    connecting::{
        ConnectAnswer, ConnectKey, ConnectRefusal, ConnectRepeat, ConnectShown, ConnectSong,
        Connecting, SoloistShown, SpotifyQuality,
    },
    equaliser::{Curve, EqualiserModel, Sounding},
    error::{Error, Result, WindowKind},
    keymap::{ChordSpelling, KeyAction, KeyHolder, KeySpelling, Rebinding},
    launcher::{AppIcon, IconUndrawn, Launcher},
    listening::Listens,
    lyrics::{Look, LyricsModel},
    measure::{Measures, Unmeasured},
    models::{
        Beyond, Consulted, Drawn, Favourited, LibraryModel, ListedRow, MissingRow, Notice, Pass,
        Planned, Portrayed, Pressings, Previewed, RootWaiting, Selection, TellsOfNew, Tone,
    },
    served::{ServedAlbum, ServedArtist, ServedCover, ServedFound, ServedSong, Serves, Serving},
    settings::{
        Asking, Bindings, CaretBlink, CatalogShared, ChecksYoutubeMusic, Continuing, Ephemeral,
        Followed, HandedOff, JellyfinBegun, JellyfinSession, JellyfinSignIn, ListOffered,
        Measurers, MirrorFollowed, MirrorFollows, MirrorStep, MirrorTold, Mirroring, Newer, Online,
        Places, Present, ReachesServices, Registering, RemoteKey, RemoteRowShown, RemoteShown,
        RemoteZoneShown, Renderers, ServiceRoles, Setting, SettingChange, Settings,
        SettingsCategory, SignsInToJellyfin, SignsInToYoutubeMusic, SoloistKeyGiven, Sourcing,
        SpotifySignIn, Stored, Supplying, SyncShown, SyncStanding, SyncedDevice, SyncedPlatform,
        Synchronised, Syncing, Tabs, TidalSignIn, Unkept, UpdateStanding, UpdateStep, UpdateUnmade,
        Updates, WindowButtons, WindowSize, YoutubeMusicConnection, YoutubeMusicSignIn,
    },
    setups::{OutputSetup, SetupsHeld, Standard},
    together::{
        PartyApartSeen, PartyHandingSeen, PartyLineSeen, PartyReached, PartyReaction,
        PartyRequestId, PartyRequestSeen, PartySaying, PartySeen, PartyStanding, SharedPerson,
        SharedReach, SharedSeen, Together,
    },
    views::{Pane, RootView},
};
#[cfg(feature = "lab")]
pub use crate::{
    on_stage::{
        LabPage, LabView, Placing, body_face, carry_the_fonts, lab_application, open_in,
        open_on_stage, settle_in, show_in, speak_in, view_in, wear,
    },
    settling::{Settled, Unsettled, wait_until_settled},
};
