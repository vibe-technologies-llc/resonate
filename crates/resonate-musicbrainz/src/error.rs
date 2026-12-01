use std::{io, path::PathBuf, result};

use thiserror::Error;

use crate::Entity;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Malformed {
    Short,
    Overlong { length: usize },
    Tag { tag: u8 },
    Text,
    Isrc,
    Barcode,
    Number,
    Trailing,
    Unpacked,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StoreOp {
    Open,
    Configure,
    LayOut,
    Read,
    Write,
    Search,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ArchiveOp {
    Open,
    Entry,
    Read,
    Stage,
    Rename,
    Remove,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CopyOp {
    Hold,
    Open,
    Measure,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LandStep {
    SyncFile,
    SyncFolder,
    ClearSidecars,
    Rename,
    Remove,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PackOp {
    Pack,
    Unpack,
}

#[derive(Debug, Error)]
pub enum Error {
    #[error("an encoded lookup is malformed: {0:?}")]
    Malformed(Malformed),

    #[error("the {store} store could not {op:?}")]
    Store {
        store: Store,
        op: StoreOp,
        #[source]
        source: Box<rusqlite::Error>,
    },

    #[error("the kept answers were laid out by a later build (version {found})")]
    KeptVersion { found: u32 },

    #[error("the mirror was built in format {found}, this build reads {reads}")]
    MirrorFormat { found: u32, reads: u32 },

    #[error("no mirror has been built at {path}")]
    NoMirror { path: PathBuf },

    #[error("the copy of MusicBrainz at {path} could not {op:?}")]
    CopyFile {
        path: PathBuf,
        op: CopyOp,
        #[source]
        source: io::Error,
    },

    #[error("a copy of MusicBrainz being put in place could not {step:?} {path}")]
    Landing {
        path: PathBuf,
        step: LandStep,
        #[source]
        source: io::Error,
    },

    #[error("the amendments received at {path} are not of the export {copy} the copy holds")]
    AmendmentsOfAnotherExport { path: PathBuf, copy: String },

    #[error("the dump archive {path} could not {op:?}")]
    Archive {
        path: PathBuf,
        op: ArchiveOp,
        #[source]
        source: io::Error,
    },

    #[error("the dump's {table} table has a row of {found} columns where {wanted} were expected")]
    Columns {
        table: &'static str,
        found: usize,
        wanted: usize,
    },

    #[error("the dump's {table} table ends in a row cut short")]
    CutRow { table: &'static str },

    #[error(
        "the dump's {table} table has a row longer than the {longest} bytes a row is read up to"
    )]
    RowTooLong { table: &'static str, longest: usize },

    #[error(
        "the dump's {table} table holds the id {id}, outside the ids from 0 to {}",
        u32::MAX
    )]
    IdOutOfRange { table: &'static str, id: i64 },

    #[error(
        "the dump's {table} table holds the id {id}, too far past the rest to be held in memory"
    )]
    IdsPastMemory { table: &'static str, id: i64 },

    #[error("the dump lacks its {table} table")]
    MissingTable { table: &'static str },

    #[error("the dump archive {path} lacks its {part}")]
    DumpPart { path: PathBuf, part: &'static str },

    #[error(
        "the dump archive {path} is of schema {found}, and its columns are read as schema {reads}"
    )]
    DumpSchema {
        path: PathBuf,
        found: u64,
        reads: u32,
    },

    #[error(
        "the dump's core archive is of replication sequence {core:?}, its derived archive of {derived:?}"
    )]
    ArchivesApart {
        core: Option<u64>,
        derived: Option<u64>,
    },

    #[error("the dump's {entry} is not a plain file")]
    EntryNotAFile { entry: &'static str },

    #[error("the dump holds its {entry} more than once")]
    EntryTwice { entry: &'static str },

    #[cfg(feature = "download")]
    #[error("the dump archive {file} does not match the checksum its directory lists")]
    Checksum { file: String },

    #[cfg(feature = "download")]
    #[error("the dump directory lists no checksum for {file}")]
    Unlisted { file: String },

    #[error("zstd could not {op:?}")]
    Pack {
        op: PackOp,
        #[source]
        source: io::Error,
    },

    #[error("the build was cancelled")]
    Cancelled,

    #[error("the threads building the mirror's documents stopped")]
    BuildersStopped,

    #[error("the {kind:?} numbered {ordinal} is past what a word table places beside its weight")]
    OrdinalPastWeighing { kind: Entity, ordinal: i64 },

    #[error("another run is building the mirror")]
    AlreadyBuilding,

    #[error("the dump names no replication sequence, so its tables cannot follow the changes")]
    Unsequenced,

    #[error("no tables were kept beside the mirror at {path}")]
    NoTables { path: PathBuf },

    #[error(
        "the tables beside the mirror were laid out in format {found}, this build reads {reads}"
    )]
    TablesFormat { found: u32, reads: u32 },

    #[error("the tables beside the mirror are of the export {tables}, the mirror of {mirror}")]
    TablesOfAnotherExport { tables: String, mirror: String },

    #[error("the {store} store moved its sequence in {changed} rows where it keeps one")]
    SequenceUnkept { store: Store, changed: usize },

    #[error("replication packet {asked} names itself {found}")]
    PacketSequence { asked: u64, found: u64 },

    #[error("replication packet {sequence} is of schema {found}, the tables of {reads}")]
    PacketSchema {
        sequence: u64,
        found: u32,
        reads: u32,
    },

    #[error("replication packet {sequence} is not in the dbmirror2 form")]
    PacketForm { sequence: u64 },

    #[error("replication packet {sequence} lacks its {part}")]
    PacketPart { sequence: u64, part: &'static str },

    #[error(
        "a line of replication packet {sequence} is longer than the {longest} bytes a line is read up to"
    )]
    PacketRowTooLong { sequence: u64, longest: usize },

    #[error(
        "replication packet {sequence} unpacks to more than the {largest} bytes it is read up to"
    )]
    PacketInflated { sequence: u64, largest: u64 },

    #[error("a change to {table} in replication packet {sequence} is malformed at byte {at}")]
    PacketChange {
        sequence: u64,
        table: &'static str,
        at: usize,
    },

    #[error("a change to {table} in replication packet {sequence} lacks the column {column}")]
    PacketColumn {
        sequence: u64,
        table: &'static str,
        column: &'static str,
    },

    #[error(
        "a line of replication packet {sequence} has {found} columns where {wanted} were expected"
    )]
    PacketColumns {
        sequence: u64,
        found: usize,
        wanted: usize,
    },

    #[cfg(feature = "download")]
    #[error("MetaBrainz refused the replication token with status {status}")]
    TokenRefused { status: u16 },

    #[cfg(feature = "download")]
    #[error("the dump could not be fetched: {url}")]
    Fetch {
        url: String,
        #[source]
        source: io::Error,
    },

    #[cfg(feature = "download")]
    #[error("the dump server refused {url} with status {status}")]
    Refused { url: String, status: u16 },

    #[cfg(feature = "download")]
    #[error("the dump server named no latest export")]
    NoLatest,

    #[cfg(feature = "download")]
    #[error("MetaBrainz's replication-info named no newest packet it could be read as")]
    NewestUnnamed,

    #[cfg(feature = "download")]
    #[error(
        "replication packet {sequence} is larger than the {largest} bytes a packet is read up to"
    )]
    PacketTooLarge { sequence: u64, largest: u64 },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Store {
    Mirror,
    Kept,
    Staging,
    Tables,
    Amended,
}

impl std::fmt::Display for Store {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Mirror => "mirror",
            Self::Kept => "kept answers",
            Self::Staging => "staging",
            Self::Tables => "kept tables",
            Self::Amended => "amended",
        })
    }
}

impl Error {
    pub(crate) fn store(store: Store, op: StoreOp) -> impl FnOnce(rusqlite::Error) -> Self {
        move |source| Self::Store {
            store,
            op,
            source: Box::new(source),
        }
    }

    pub(crate) fn archive(path: &std::path::Path, op: ArchiveOp) -> impl FnOnce(io::Error) -> Self {
        let path = path.to_path_buf();
        move |source| Self::Archive { path, op, source }
    }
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
