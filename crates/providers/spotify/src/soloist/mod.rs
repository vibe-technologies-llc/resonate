mod daemon;
mod launch;
mod mirror;
mod prefs;
mod reaped;
mod release;
mod socket;
mod sweep;

pub use daemon::{Running, Soloist, Timings};
pub use launch::{Launch, SoloistKey, device_name};
pub use mirror::Mirror;
pub use prefs::{Quality, prefs_written};
pub use reaped::stop_soloist;
pub use release::{
    A_BUILD_LASTS_DAYS, ARCHIVE_BYTES_AT_MOST, Build, FETCHED_AGAIN_WITHIN_DAYS,
    PROGRAM_BYTES_AT_MOST, SOLOIST_CDN, Target, build_of, fetched, fetched_by_default,
};
pub use socket::{Command, EntityKind, Event, Item, Playback, Position, Repeat, Socket, Status};
pub use sweep::running_in;
