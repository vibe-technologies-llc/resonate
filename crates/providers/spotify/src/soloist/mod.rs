mod mirror;
mod release;
mod socket;

pub use mirror::Mirror;
pub use release::{
    A_BUILD_LASTS_DAYS, ARCHIVE_BYTES_AT_MOST, Build, FETCHED_AGAIN_WITHIN_DAYS,
    PROGRAM_BYTES_AT_MOST, SOLOIST_CDN, Target, build_of, fetched,
};
pub use socket::{Command, EntityKind, Event, Item, Playback, Position, Repeat, Socket, Status};
