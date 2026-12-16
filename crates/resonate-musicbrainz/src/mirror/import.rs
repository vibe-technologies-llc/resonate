use std::{
    collections::{BTreeMap, BTreeSet},
    fs::{self, File},
    io::{self, BufRead, BufReader, Read},
    iter,
    num::NonZero,
    panic::{self, AssertUnwindSafe},
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicU8, AtomicU64, Ordering},
        mpsc,
    },
    thread,
};

use resonate_core::{gaming, writer::Held};
use rusqlite::{Connection, OpenFlags, Statement, params, types::Null};
use zstd::dict::EncoderDictionary;

use super::{
    AMENDED_FILE, BLOCKS_INDEXED, FORMAT, MIRROR_FILE, SCHEMA,
    copy::{
        Archive, FIELDS_SPLIT_BY, ROW_LONGEST_BYTES, Row, SCHEMA_THE_COLUMNS_FOLLOW, TABLES, Table,
        field_read, row_read, table_named,
    },
    documents::{Builders, CODES_JOINED_BY, Document, rows_of, table_of, words_of},
    looked_up::{LookedUp, Shared, read_as_an_id, store_read},
    offered::swept_snapshots,
    replacing::{Replacing, files_removed},
    tables::{Sequenced, TABLES_FILE, kept_beside_the_build},
    weighed::placed_by_weight,
};
use crate::{
    ArchiveOp, Entity, Error, PackOp, Result, Store, StoreOp, bzipped, kept::now, wire::Writer,
};

pub const BLOCK_BYTES: usize = 64 * 1024;
pub const BLOCKS_PACKED_AT: i32 = 3;
pub const DICTIONARY_BYTES: usize = 112 * 1024;
pub const SAMPLED_BYTES: usize = 16 * 1024 * 1024;
const ROWS_BETWEEN_LOOKS: u64 = 65_536;
const READ_AT_ONCE: usize = 1024 * 1024;
const BYTES_BETWEEN_LOOKS: usize = 16 * 1024 * 1024;
const STAGING_FILE: &str = "musicbrainz.staging.sqlite";
const PLACED_FILE: &str = "musicbrainz.placed.sqlite";
const BUILDING_FILE: &str = "musicbrainz.sqlite.building";
const TABLES_BUILDING_FILE: &str = "musicbrainz.tables.sqlite.building";
const BUILDING_LOCK: &str = "musicbrainz.building";
const LEFT_BY_A_BUILD: [&str; 4] = [
    STAGING_FILE,
    PLACED_FILE,
    BUILDING_FILE,
    TABLES_BUILDING_FILE,
];
const STAGING_CACHE_KIB: i64 = 1024 * 1024;
const WORDS_HELD_BEFORE_A_FLUSH: i64 = 64 * 1024 * 1024;
pub(crate) const ROWS_WEIGHED_BY_ANALYZE: i64 = 4096;
const REPLICATION_SEQUENCE: &str = "REPLICATION_SEQUENCE";
const SCHEMA_SEQUENCE: &str = "SCHEMA_SEQUENCE";
const LONGEST_SEQUENCE_FILE: u64 = 64;
const TRACKS_READ_FROM: &str = "track";
const DOCUMENTS_READ_FROM: [&str; 4] = ["release", "recording", "release_group", "artist"];
const SETTLING_STEPS: u64 = 13;

const THREADS_THE_READ_KEEPS: usize = 2;
const IDS_A_CHUNK: i64 = 2048;
const CHUNKS_AHEAD_A_BUILDER: usize = 4;
const BUILDER_CACHE_KIB: i64 = 32 * 1024;

type Tally = BTreeMap<&'static str, u64>;

fn cores() -> usize {
    thread::available_parallelism().map_or(1, NonZero::get)
}

fn all_cores_but(kept: usize) -> usize {
    cores().saturating_sub(kept).max(1)
}

#[derive(Clone, Debug)]
pub struct Archives {
    pub core: PathBuf,
    pub derived: PathBuf,
    pub dump: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    Waiting,
    Downloading,
    Verifying,
    Importing,
    Indexing,
    Placing,
    Writing,
    Settling,
    Done,
}

impl Phase {
    const ALL: [Self; 9] = [
        Self::Waiting,
        Self::Downloading,
        Self::Verifying,
        Self::Importing,
        Self::Indexing,
        Self::Placing,
        Self::Writing,
        Self::Settling,
        Self::Done,
    ];

    pub const fn label(self) -> &'static str {
        match self {
            Self::Waiting => "waiting",
            Self::Downloading => "downloading the dump",
            Self::Verifying => "checking the download",
            Self::Importing => "reading the dump",
            Self::Indexing => "indexing what was read",
            Self::Placing => "placing the tracks with their recordings",
            Self::Writing => "writing the compressed mirror",
            Self::Settling => "settling the index",
            Self::Done => "done",
        }
    }
}

#[derive(Default)]
pub struct Building {
    phase: AtomicU8,
    rows: AtomicU64,
    documents: AtomicU64,
    read: AtomicU64,
    total: AtomicU64,
    cancelled: AtomicBool,
}

impl Building {
    pub fn phase(&self) -> Phase {
        let at = usize::from(self.phase.load(Ordering::Relaxed));
        Phase::ALL.get(at).copied().unwrap_or(Phase::Waiting)
    }

    pub fn enter(&self, phase: Phase) {
        let at = Phase::ALL
            .iter()
            .position(|held| *held == phase)
            .unwrap_or(0);

        self.phase
            .store(u8::try_from(at).unwrap_or(0), Ordering::Relaxed);
        self.read.store(0, Ordering::Relaxed);
        self.total.store(0, Ordering::Relaxed);
    }

    pub fn rows(&self) -> u64 {
        self.rows.load(Ordering::Relaxed)
    }

    pub fn documents(&self) -> u64 {
        self.documents.load(Ordering::Relaxed)
    }

    pub fn bytes(&self) -> (u64, u64) {
        (
            self.read.load(Ordering::Relaxed),
            self.total.load(Ordering::Relaxed),
        )
    }

    pub fn of(&self, total: u64) {
        self.total.store(total, Ordering::Relaxed);
    }

    pub fn reached(&self, read: u64) {
        self.read.store(read, Ordering::Relaxed);
    }

    pub fn cancel(&self) {
        self.cancelled.store(true, Ordering::Relaxed);
    }

    pub fn is_cancelled(&self) -> bool {
        self.cancelled.load(Ordering::Relaxed)
    }

    pub(crate) fn looked_at(&self) -> Result<()> {
        gaming::wait(&|| self.is_cancelled());

        if self.is_cancelled() {
            return Err(Error::Cancelled);
        }
        Ok(())
    }
}

pub fn held_for_building(folder: &Path) -> Result<Held> {
    fs::create_dir_all(folder).map_err(Error::archive(folder, ArchiveOp::Stage))?;

    let lock = folder.join(BUILDING_LOCK);
    Held::taken_over(&lock).map_err(|source| {
        if source.kind() == io::ErrorKind::WouldBlock {
            Error::AlreadyBuilding
        } else {
            Error::archive(&lock, ArchiveOp::Stage)(source)
        }
    })
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Keeping {
    TheMirror,
    TheMirrorAndItsTables,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Built {
    pub mirror: PathBuf,
    pub tables: Option<PathBuf>,
}

pub fn swept_beside_the_mirror(folder: &Path, _held: &Held) -> Result<()> {
    for left in LEFT_BY_A_BUILD {
        removed(&folder.join(left))?;
    }

    swept_snapshots(folder);
    Ok(())
}

pub fn built_from(
    archives: &Archives,
    folder: &Path,
    keeping: Keeping,
    building: &Building,
    held: &Held,
) -> Result<Built> {
    let staging_path = folder.join(STAGING_FILE);
    let placed_path = folder.join(PLACED_FILE);
    let building_path = folder.join(BUILDING_FILE);
    let tables_path = folder.join(TABLES_BUILDING_FILE);

    swept_beside_the_mirror(folder, held)?;

    let outcome = (|| {
        let staging = staged(&staging_path)?;
        let mut tally = Tally::new();

        building.enter(Phase::Importing);

        let core = imported(
            &archives.core,
            Archive::Core,
            &staging,
            building,
            &mut tally,
        )?;
        let derived = imported(
            &archives.derived,
            Archive::Derived,
            &staging,
            building,
            &mut tally,
        )?;

        if core != derived {
            return Err(Error::ArchivesApart { core, derived });
        }

        building.enter(Phase::Indexing);
        indexed(&staging, building)?;
        building.enter(Phase::Placing);
        building.of(tally.get(TRACKS_READ_FROM).copied().unwrap_or(0));
        placed_with_their_recordings(&staging, building)?;
        building.enter(Phase::Writing);
        building.of(DOCUMENTS_READ_FROM
            .iter()
            .filter_map(|table| tally.get(table))
            .sum());
        staging
            .execute_batch("PRAGMA locking_mode = NORMAL;")
            .map_err(Error::store(Store::Staging, StoreOp::Configure))?;

        let looked_up = Shared::read(&staging, building)?;

        written(
            &staging_path,
            &looked_up,
            &building_path,
            &placed_path,
            &archives.dump,
            building,
        )?;
        drop(looked_up);

        if keeping == Keeping::TheMirrorAndItsTables {
            let Some(replication) = core else {
                return Err(Error::Unsequenced);
            };
            let sequenced = Sequenced {
                replication,
                schema: SCHEMA_THE_COLUMNS_FOLLOW,
            };

            building.enter(Phase::Settling);
            kept_beside_the_build(&staging, &archives.dump, sequenced)?;
            drop(staging);
            fs::rename(&staging_path, &tables_path)
                .map_err(Error::archive(&staging_path, ArchiveOp::Rename))?;
            return Ok(Some(tables_path.clone()));
        }
        Ok(None)
    })();

    removed(&staging_path)?;
    removed(&placed_path)?;
    match outcome {
        Ok(tables) => {
            building.enter(Phase::Done);
            Ok(Built {
                mirror: building_path,
                tables,
            })
        }

        Err(error) => {
            removed(&building_path)?;
            removed(&tables_path)?;
            Err(error)
        }
    }
}

pub fn settled(built: &Built, folder: &Path) -> Result<PathBuf> {
    settled_stepping(built, folder, || Ok(()))
}

fn settled_stepping(
    built: &Built,
    folder: &Path,
    before: impl FnMut() -> io::Result<()>,
) -> Result<PathBuf> {
    let landed = landed_stepping(built, folder, before);

    if landed.is_err() {
        for left in iter::once(&built.mirror).chain(&built.tables) {
            if let Err(error) = removed(left) {
                tracing::warn!(%error, "a copy that did not settle could not be removed");
            }
        }
    }
    landed
}

fn landed_stepping(
    built: &Built,
    folder: &Path,
    before: impl FnMut() -> io::Result<()>,
) -> Result<PathBuf> {
    let settled = folder.join(MIRROR_FILE);
    let tables = folder.join(TABLES_FILE);
    let mut replacing = Replacing::within(folder, before);

    replacing.synced(&built.mirror)?;

    if let Some(kept) = &built.tables {
        replacing.synced(kept)?;
    }

    replacing.folder_synced()?;
    replacing.placed(&built.mirror, &settled)?;

    match &built.tables {
        Some(kept) => replacing.placed(kept, &tables)?,
        None => replacing.removed(&tables)?,
    }

    replacing.removed(&folder.join(AMENDED_FILE))?;
    Ok(settled)
}

pub fn removed_beside_the_mirror(folder: &Path) -> Result<()> {
    for file in [AMENDED_FILE, TABLES_FILE] {
        removed(&folder.join(file))?;
    }

    swept_snapshots(folder);
    Ok(())
}

pub(crate) fn removed(path: &Path) -> Result<()> {
    files_removed(path).map_err(Error::archive(path, ArchiveOp::Remove))
}

fn scratch(path: &Path, store: Store) -> Result<Connection> {
    let connection = Connection::open(path).map_err(Error::store(store, StoreOp::Open))?;

    connection
        .execute_batch(&format!(
            "PRAGMA journal_mode = OFF; PRAGMA synchronous = OFF; \
             PRAGMA locking_mode = EXCLUSIVE; PRAGMA cache_size = -{STAGING_CACHE_KIB}; \
             PRAGMA temp_store = FILE; PRAGMA threads = {sorters};",
            sorters = all_cores_but(1)
        ))
        .map_err(Error::store(store, StoreOp::Configure))?;
    Ok(connection)
}

fn staged(path: &Path) -> Result<Connection> {
    let staging = scratch(path, Store::Staging)?;

    for table in TABLES {
        staging
            .execute_batch(&format!("CREATE TABLE {} ({});", table.name, table.laid))
            .map_err(Error::store(Store::Staging, StoreOp::LayOut))?;
    }
    Ok(staging)
}

struct Counted<R> {
    inner: R,
    read: u64,
    building: Arc<AtomicU64>,
}

impl<R: Read> Read for Counted<R> {
    fn read(&mut self, into: &mut [u8]) -> io::Result<usize> {
        let read = self.inner.read(into)?;

        self.read += read as u64;
        self.building.store(self.read, Ordering::Relaxed);
        Ok(read)
    }
}

fn sequence_in(entry: impl Read, path: &Path) -> Result<Option<u64>> {
    let mut text = String::new();

    entry
        .take(LONGEST_SEQUENCE_FILE)
        .read_to_string(&mut text)
        .map_err(Error::archive(path, ArchiveOp::Read))?;
    Ok(text.trim().parse().ok())
}

fn drained(mut entry: impl Read, path: &Path, building: &Building) -> Result<()> {
    let mut chunk = vec![0; READ_AT_ONCE];
    let mut since_look = 0;

    loop {
        let read = entry
            .read(&mut chunk)
            .map_err(Error::archive(path, ArchiveOp::Read))?;

        if read == 0 {
            return Ok(());
        }

        since_look += read;

        if since_look >= BYTES_BETWEEN_LOOKS {
            since_look = 0;
            building.looked_at()?;
        }
    }
}

#[derive(Clone, Copy)]
enum Wanted {
    Replication,
    Schema,
    Table(&'static Table),
}

impl Wanted {
    fn of(name: &str, from: Archive) -> Option<Self> {
        match name {
            REPLICATION_SEQUENCE => Some(Self::Replication),
            SCHEMA_SEQUENCE => Some(Self::Schema),
            _ => table_named(name)
                .filter(|table| table.from == from)
                .map(Self::Table),
        }
    }

    const fn entry(self) -> &'static str {
        match self {
            Self::Replication => REPLICATION_SEQUENCE,
            Self::Schema => SCHEMA_SEQUENCE,
            Self::Table(table) => table.name,
        }
    }
}

fn held_once<R: Read>(
    entry: &tar::Entry<'_, R>,
    wanted: Wanted,
    seen: &mut BTreeSet<&'static str>,
) -> Result<()> {
    let named = wanted.entry();

    if !entry.header().entry_type().is_file() {
        return Err(Error::EntryNotAFile { entry: named });
    }

    if !seen.insert(named) {
        return Err(Error::EntryTwice { entry: named });
    }
    Ok(())
}

fn schema_pinned(stated: Option<u64>, path: &Path) -> Result<()> {
    match stated {
        Some(found) if found == u64::from(SCHEMA_THE_COLUMNS_FOLLOW) => Ok(()),
        Some(found) => Err(Error::DumpSchema {
            path: path.to_path_buf(),
            found,
            reads: SCHEMA_THE_COLUMNS_FOLLOW,
        }),
        None => Err(Error::DumpPart {
            path: path.to_path_buf(),
            part: SCHEMA_SEQUENCE,
        }),
    }
}

fn imported(
    path: &Path,
    from: Archive,
    staging: &Connection,
    building: &Building,
    tally: &mut Tally,
) -> Result<Option<u64>> {
    let file = File::open(path).map_err(Error::archive(path, ArchiveOp::Open))?;
    let total = file.metadata().map(|meta| meta.len()).unwrap_or(0);

    building.of(total);
    building.reached(0);

    let progress = Arc::new(AtomicU64::new(0));
    let counted = Counted {
        inner: BufReader::with_capacity(READ_AT_ONCE, file),
        read: 0,
        building: Arc::clone(&progress),
    };
    let decoded = bzipped::decoded_across(counted, all_cores_but(THREADS_THE_READ_KEEPS));
    let mut archive = tar::Archive::new(decoded);

    let entries = archive
        .entries()
        .map_err(Error::archive(path, ArchiveOp::Entry))?;
    let mut seen = BTreeSet::new();
    let mut replication = None;

    for entry in entries {
        let mut entry = entry.map_err(Error::archive(path, ArchiveOp::Entry))?;

        let name = entry
            .path()
            .map_err(Error::archive(path, ArchiveOp::Entry))?
            .to_string_lossy()
            .into_owned();

        let Some(wanted) = Wanted::of(&name, from) else {
            drained(entry, path, building)?;
            continue;
        };

        held_once(&entry, wanted, &mut seen)?;

        let table = match wanted {
            Wanted::Replication => {
                replication = sequence_in(&mut entry, path)?;
                drained(entry, path, building)?;
                continue;
            }

            Wanted::Schema => {
                schema_pinned(sequence_in(&mut entry, path)?, path)?;
                drained(entry, path, building)?;
                continue;
            }

            Wanted::Table(table) => table,
        };

        tracing::info!(table = table.name, "reading a table of the dump");

        let counted = loaded(
            table,
            BufReader::with_capacity(READ_AT_ONCE, &mut entry),
            path,
            staging,
            building,
            &progress,
        )?;

        tally.insert(table.name, counted);
    }

    if !seen.contains(SCHEMA_SEQUENCE) {
        return Err(Error::DumpPart {
            path: path.to_path_buf(),
            part: SCHEMA_SEQUENCE,
        });
    }

    for table in TABLES.iter().filter(|table| table.from == from) {
        if !seen.contains(table.name) {
            return Err(Error::MissingTable { table: table.name });
        }
    }
    Ok(replication)
}

fn loaded(
    table: &'static Table,
    mut rows: impl BufRead,
    path: &Path,
    staging: &Connection,
    building: &Building,
    progress: &AtomicU64,
) -> Result<u64> {
    let wanted = table.columns.iter().max().map_or(0, |last| last + 1);
    let numbered = table.numbered();
    let placeholders = vec!["?"; table.columns.len()].join(", ");
    let mut counted = 0_u64;

    staging
        .execute_batch("BEGIN")
        .map_err(Error::store(Store::Staging, StoreOp::Write))?;

    {
        let mut insert = staging
            .prepare(&format!(
                "INSERT INTO {} VALUES ({placeholders})",
                table.name
            ))
            .map_err(Error::store(Store::Staging, StoreOp::Write))?;
        let mut line = Vec::new();
        let mut since_look = 0;

        loop {
            match row_read(&mut rows, &mut line).map_err(Error::archive(path, ArchiveOp::Read))? {
                Row::End => break,
                Row::Cut => return Err(Error::CutRow { table: table.name }),

                Row::TooLong => {
                    return Err(Error::RowTooLong {
                        table: table.name,
                        longest: ROW_LONGEST_BYTES,
                    });
                }

                Row::Whole => {}
            }

            since_look += line.len();

            if since_look >= BYTES_BETWEEN_LOOKS {
                since_look = 0;
                building.looked_at()?;
            }

            let found = bound(&mut insert, table, &numbered, &line)
                .map_err(Error::store(Store::Staging, StoreOp::Write))?;

            if found < wanted {
                return Err(Error::Columns {
                    table: table.name,
                    found,
                    wanted,
                });
            }

            insert
                .raw_execute()
                .map_err(Error::store(Store::Staging, StoreOp::Write))?;
            counted += 1;

            if counted.is_multiple_of(ROWS_BETWEEN_LOOKS) {
                building
                    .rows
                    .fetch_add(ROWS_BETWEEN_LOOKS, Ordering::Relaxed);
                building.reached(progress.load(Ordering::Relaxed));
                building.looked_at()?;
            }
        }

        building
            .rows
            .fetch_add(counted % ROWS_BETWEEN_LOOKS, Ordering::Relaxed);
    }

    staging
        .execute_batch("COMMIT")
        .map_err(Error::store(Store::Staging, StoreOp::Write))?;
    Ok(counted)
}

fn bound(
    insert: &mut Statement<'_>,
    table: &Table,
    numbered: &[bool],
    line: &[u8],
) -> rusqlite::Result<usize> {
    let mut kept = table.columns.iter().zip(numbered).enumerate().peekable();
    let mut found = 0;

    for (at, field) in line.split(|byte| *byte == FIELDS_SPLIT_BY).enumerate() {
        found = at + 1;

        let Some((place, (_, numbered))) = kept.next_if(|(_, (column, _))| **column == at) else {
            continue;
        };
        let place = place + 1;

        match field_read(field) {
            None => insert.raw_bind_parameter(place, Null)?,
            Some(text) => match numbered.then(|| text.parse::<i64>().ok()).flatten() {
                Some(number) => insert.raw_bind_parameter(place, number)?,
                None => insert.raw_bind_parameter(place, &*text)?,
            },
        }
    }
    Ok(found)
}

fn indexed(staging: &Connection, building: &Building) -> Result<()> {
    let indexes: usize = TABLES.iter().map(|table| table.indexed.len()).sum();

    building.of(indexes as u64 + 1);

    let mut made = 0_u64;

    for table in TABLES {
        for (at, columns) in table.indexed.iter().enumerate() {
            building.looked_at()?;
            staging
                .execute_batch(&format!(
                    "CREATE INDEX {name}_{at} ON {name}({columns});",
                    name = table.name
                ))
                .map_err(Error::store(Store::Staging, StoreOp::LayOut))?;
            made += 1;
            building.reached(made);
        }
    }
    staging
        .execute_batch(&format!(
            "PRAGMA analysis_limit = {ROWS_WEIGHED_BY_ANALYZE}; ANALYZE;"
        ))
        .map_err(Error::store(Store::Staging, StoreOp::LayOut))
}

const TRACKS_PLACED: &str = "
CREATE TABLE placed_track (
    medium INTEGER, position INTEGER, number TEXT, name TEXT, artist_credit INTEGER, gid TEXT,
    length INTEGER, recording INTEGER, recording_gid TEXT, recording_length INTEGER, isrcs TEXT
);
";

const TRACKS_SORTED: &str = "
CREATE TABLE placed_tracks (
    medium INTEGER NOT NULL, position INTEGER, number TEXT, name TEXT, artist_credit INTEGER,
    gid TEXT NOT NULL, length INTEGER, recording INTEGER, recording_gid TEXT,
    recording_length INTEGER, isrcs TEXT,
    PRIMARY KEY (medium, position, gid)
) WITHOUT ROWID;
INSERT OR IGNORE INTO placed_tracks
    SELECT medium, position, number, name, artist_credit, gid, length, recording, recording_gid,
           recording_length, isrcs
    FROM placed_track WHERE medium IS NOT NULL AND gid IS NOT NULL
    ORDER BY medium, position, gid;
DROP TABLE placed_track;
";

type TrackRow = (
    i64,
    Option<i64>,
    Option<i64>,
    Option<String>,
    Option<String>,
    Option<i64>,
    Option<String>,
    Option<i64>,
);

fn placed_with_their_recordings(staging: &Connection, building: &Building) -> Result<()> {
    let failed = store_read(Store::Staging);
    let write = || Error::store(Store::Staging, StoreOp::Write);

    staging.execute_batch(TRACKS_PLACED).map_err(write())?;
    staging.execute_batch("BEGIN").map_err(write())?;

    {
        let mut insert = staging
            .prepare(
                "INSERT INTO placed_track VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)",
            )
            .map_err(write())?;
        let mut tracks_of = staging
            .prepare(
                "SELECT recording, medium, position, number, name, artist_credit, gid, length \
                 FROM track ORDER BY recording",
            )
            .map_err(&failed)?;
        let mut recordings_of = staging
            .prepare("SELECT id, gid, length FROM recording ORDER BY id")
            .map_err(&failed)?;
        let mut codes_of = staging
            .prepare("SELECT recording, isrc FROM isrc ORDER BY recording, isrc")
            .map_err(&failed)?;
        let mut tracks = tracks_of.query([]).map_err(&failed)?;
        let mut recordings = recordings_of.query([]).map_err(&failed)?;
        let mut codes = codes_of.query([]).map_err(&failed)?;
        let mut recording: Option<(i64, Option<String>, Option<i64>)> = None;
        let mut code: Option<(i64, Option<String>)> = None;
        let mut held_codes: (i64, String) = (i64::MIN, String::new());
        let mut counted = 0_u64;

        while let Some(row) = tracks.next().map_err(&failed)? {
            let track: TrackRow = (
                row.get(0).map_err(&failed)?,
                row.get(1).map_err(&failed)?,
                row.get(2).map_err(&failed)?,
                row.get(3).map_err(&failed)?,
                row.get(4).map_err(&failed)?,
                row.get(5).map_err(&failed)?,
                row.get(6).map_err(&failed)?,
                row.get(7).map_err(&failed)?,
            );
            let wanted = track.0;

            while recording.as_ref().is_none_or(|(id, ..)| *id < wanted) {
                match recordings.next().map_err(&failed)? {
                    Some(row) => {
                        recording = Some((
                            row.get(0).map_err(&failed)?,
                            row.get(1).map_err(&failed)?,
                            row.get(2).map_err(&failed)?,
                        ));
                    }

                    None => {
                        recording = Some((i64::MAX, None, None));
                    }
                }
            }

            if held_codes.0 != wanted {
                held_codes = (wanted, String::new());
                loop {
                    if code.is_none() {
                        code = match codes.next().map_err(&failed)? {
                            Some(row) => {
                                Some((row.get(0).map_err(&failed)?, row.get(1).map_err(&failed)?))
                            }

                            None => Some((i64::MAX, None)),
                        };
                    }

                    let Some((at, isrc)) = &code else {
                        break;
                    };

                    if *at > wanted {
                        break;
                    }

                    if *at == wanted
                        && let Some(isrc) = isrc
                    {
                        if !held_codes.1.is_empty() {
                            held_codes.1.push_str(CODES_JOINED_BY);
                        }

                        held_codes.1.push_str(isrc);
                    }

                    code = None;
                }
            }

            let (gid, length) = match &recording {
                Some((id, gid, length)) if *id == wanted => (gid.clone(), *length),
                _ => (None, None),
            };

            insert
                .execute(params![
                    track.1,
                    track.2,
                    track.3,
                    track.4,
                    track.5,
                    track.6,
                    track.7,
                    wanted,
                    gid,
                    length,
                    held_codes.1,
                ])
                .map_err(write())?;
            counted += 1;

            if counted.is_multiple_of(ROWS_BETWEEN_LOOKS) {
                building
                    .rows
                    .fetch_add(ROWS_BETWEEN_LOOKS, Ordering::Relaxed);
                building.reached(counted);
                building.looked_at()?;
            }
        }
    }

    staging.execute_batch("COMMIT").map_err(write())?;
    building.looked_at()?;
    staging.execute_batch(TRACKS_SORTED).map_err(write())
}

struct Packed {
    kind: Entity,
    first: i64,
    unpacked: usize,
    packed: Vec<u8>,
}

type Prepared = Arc<EncoderDictionary<'static>>;

struct Job {
    kind: Entity,
    first: i64,
    bytes: Vec<u8>,
    dictionary: Option<Prepared>,
}

struct Packer<'a> {
    kind: Entity,
    ordinal: i64,
    first: i64,
    block: Writer,
    block_len: usize,
    samples: Option<Vec<Vec<u8>>>,
    sampled: usize,
    waiting: Vec<(i64, Vec<u8>)>,
    dictionary: Option<Prepared>,
    jobs: &'a mpsc::SyncSender<Job>,
    mirror: &'a Connection,
}

impl<'a> Packer<'a> {
    fn new(kind: Entity, jobs: &'a mpsc::SyncSender<Job>, mirror: &'a Connection) -> Self {
        Self {
            kind,
            ordinal: 0,
            first: 1,
            block: Writer::new(),
            block_len: 0,
            samples: Some(Vec::new()),
            sampled: 0,
            waiting: Vec::new(),
            dictionary: None,
            jobs,
            mirror,
        }
    }

    fn add(&mut self, document: Vec<u8>) -> Result<i64> {
        self.ordinal += 1;

        if self.block_len == 0 {
            self.first = self.ordinal;
        }

        let mut entry = Writer::new();

        entry.signed(self.ordinal);
        entry.bytes(&document);

        let entry = entry.finish();

        self.block_len += entry.len();
        self.block.raw(&entry);

        if let Some(samples) = &mut self.samples {
            self.sampled += document.len();
            samples.push(document);
        }

        if self.block_len >= BLOCK_BYTES {
            self.cut()?;
        }

        if self.sampled >= SAMPLED_BYTES && self.samples.is_some() {
            self.trained()?;
        }
        Ok(self.ordinal)
    }

    fn cut(&mut self) -> Result<()> {
        let block = std::mem::take(&mut self.block).finish();

        self.block_len = 0;

        if self.samples.is_some() {
            self.waiting.push((self.first, block));
            return Ok(());
        }
        self.sent(self.first, block)
    }

    fn sent(&self, first: i64, bytes: Vec<u8>) -> Result<()> {
        self.jobs
            .send(Job {
                kind: self.kind,
                first,
                bytes,
                dictionary: self.dictionary.clone(),
            })
            .map_err(|_| Error::Pack {
                op: PackOp::Pack,
                source: io::Error::from(io::ErrorKind::BrokenPipe),
            })
    }

    fn trained(&mut self) -> Result<()> {
        let samples = self.samples.take().unwrap_or_default();

        self.dictionary = match zstd::dict::from_samples(&samples, DICTIONARY_BYTES) {
            Ok(dictionary) => {
                self.mirror
                    .execute(
                        "INSERT INTO dictionaries (kind, bytes) VALUES (?1, ?2)",
                        params![self.kind.code(), dictionary],
                    )
                    .map_err(Error::store(Store::Mirror, StoreOp::Write))?;
                Some(Arc::new(EncoderDictionary::copy(
                    &dictionary,
                    BLOCKS_PACKED_AT,
                )))
            }

            Err(error) => {
                tracing::debug!(%error, kind = ?self.kind, "no dictionary was trained; blocks go without one");
                None
            }
        };

        for (first, block) in std::mem::take(&mut self.waiting) {
            self.sent(first, block)?;
        }
        Ok(())
    }

    fn finish(mut self) -> Result<()> {
        if self.block_len > 0 {
            self.cut()?;
        }

        if self.samples.is_some() {
            self.trained()?;
        }
        Ok(())
    }
}

fn packed_by_a_worker(job: &Job) -> io::Result<Vec<u8>> {
    match &job.dictionary {
        Some(dictionary) => {
            zstd::bulk::Compressor::with_prepared_dictionary(dictionary)?.compress(&job.bytes)
        }

        None => zstd::bulk::compress(&job.bytes, BLOCKS_PACKED_AT),
    }
}

struct Writing<'a> {
    staging: &'a Path,
    looked_up: &'a Shared,
    mirror: &'a Connection,
    placed: &'a Connection,
    building: &'a Building,
}

fn written(
    staging: &Path,
    looked_up: &Shared,
    building_path: &Path,
    placed_path: &Path,
    dump: &str,
    building: &Building,
) -> Result<()> {
    let mirror = scratch(building_path, Store::Mirror)?;

    mirror
        .execute_batch(SCHEMA)
        .map_err(Error::store(Store::Mirror, StoreOp::LayOut))?;

    for kind in Entity::ALL {
        let table = words_of(kind);

        mirror
            .execute_batch(&format!(
                "INSERT INTO {table}({table}, rank) VALUES ('hashsize', {WORDS_HELD_BEFORE_A_FLUSH});"
            ))
            .map_err(Error::store(Store::Mirror, StoreOp::LayOut))?;
    }

    let placed = scratch(placed_path, Store::Staging)?;

    placed
        .execute_batch(
            "CREATE TABLE placed (mbid BLOB NOT NULL, kind INTEGER NOT NULL, ordinal INTEGER NOT NULL);
             CREATE TABLE placed_isrcs (isrc TEXT NOT NULL, ordinal INTEGER NOT NULL);
             CREATE TABLE placed_barcodes (barcode TEXT NOT NULL, ordinal INTEGER NOT NULL);",
        )
        .map_err(Error::store(Store::Staging, StoreOp::LayOut))?;

    for kind in Entity::ALL {
        placed
            .execute_batch(&format!(
                "CREATE TABLE {} (placed INTEGER PRIMARY KEY, words TEXT NOT NULL);",
                words_placed_in(kind)
            ))
            .map_err(Error::store(Store::Staging, StoreOp::LayOut))?;
    }

    for connection in [&mirror, &placed] {
        connection
            .execute_batch("BEGIN")
            .map_err(Error::store(Store::Mirror, StoreOp::Write))?;
    }

    let workers = all_cores_but(1);
    let (jobs, taken) = mpsc::sync_channel::<Job>(workers * 2);
    let (done, packed) = mpsc::channel::<io::Result<Packed>>();
    let taken = Arc::new(parking_lot::Mutex::new(taken));

    let outcome = thread::scope(|scope| {
        for _ in 0..workers {
            let taken = Arc::clone(&taken);
            let done = done.clone();

            scope.spawn(move || {
                loop {
                    let job = taken.lock().recv();
                    let Ok(job) = job else {
                        return;
                    };
                    let packed = packed_by_a_worker(&job).map(|packed| Packed {
                        kind: job.kind,
                        first: job.first,
                        unpacked: job.bytes.len(),
                        packed,
                    });

                    if done.send(packed).is_err() {
                        return;
                    }
                }
            });
        }

        drop(done);

        let writing = Writing {
            staging,
            looked_up,
            mirror: &mirror,
            placed: &placed,
            building,
        };
        let wrote = (|| {
            for kind in Entity::ALL {
                let mut packer = Packer::new(kind, &jobs, &mirror);

                writing.every(&mut packer, &packed)?;
                packer.finish()?;
            }
            Ok::<_, Error>(())
        })();

        drop(jobs);

        let mut kept = wrote;

        for block in packed.iter() {
            if kept.is_ok() {
                kept = block_kept(&mirror, block);
            }
        }
        kept
    });

    outcome?;

    building.enter(Phase::Settling);
    building.of(SETTLING_STEPS);

    let mut settled = 0_u64;

    let mut stepped = || {
        settled += 1;
        building.reached(settled);
        building.looked_at()
    };

    placed
        .execute_batch("COMMIT")
        .map_err(Error::store(Store::Staging, StoreOp::Write))?;
    drop(placed);

    let placed_text = placed_path.to_string_lossy().into_owned();

    mirror
        .execute("ATTACH DATABASE ?1 AS placed", [placed_text])
        .map_err(Error::store(Store::Mirror, StoreOp::Write))?;

    for settling in [
        "INSERT OR IGNORE INTO entities SELECT mbid, kind, ordinal FROM placed.placed ORDER BY mbid;",
        "INSERT OR IGNORE INTO isrcs SELECT isrc, ordinal FROM placed.placed_isrcs ORDER BY isrc, ordinal;",
        "INSERT OR IGNORE INTO barcodes SELECT barcode, ordinal FROM placed.placed_barcodes ORDER BY barcode, ordinal;",
    ] {
        mirror
            .execute_batch(settling)
            .map_err(Error::store(Store::Mirror, StoreOp::Write))?;
        stepped()?;
    }

    mirror
        .execute_batch(BLOCKS_INDEXED)
        .map_err(Error::store(Store::Mirror, StoreOp::LayOut))?;
    stepped()?;

    for kind in Entity::ALL {
        let table = words_of(kind);

        mirror
            .execute_batch(&format!(
                "INSERT INTO {table} (rowid, words) \
                 SELECT placed, words FROM placed.{} ORDER BY placed;",
                words_placed_in(kind)
            ))
            .map_err(Error::store(Store::Mirror, StoreOp::Write))?;
        stepped()?;
    }

    for kind in Entity::ALL {
        let table = words_of(kind);

        mirror
            .execute_batch(&format!(
                "INSERT INTO {table}({table}) VALUES ('optimize');"
            ))
            .map_err(Error::store(Store::Mirror, StoreOp::Write))?;
        stepped()?;
    }

    mirror
        .execute(
            "INSERT INTO made (format, dump, built) VALUES (?1, ?2, ?3)",
            params![FORMAT, dump, i64::try_from(now()).unwrap_or(0)],
        )
        .map_err(Error::store(Store::Mirror, StoreOp::Write))?;
    mirror
        .execute_batch("COMMIT")
        .map_err(Error::store(Store::Mirror, StoreOp::Write))?;
    stepped()?;
    mirror
        .execute_batch("DETACH DATABASE placed; PRAGMA journal_mode = DELETE;")
        .map_err(Error::store(Store::Mirror, StoreOp::Write))?;
    Ok(())
}

const fn words_placed_in(kind: Entity) -> &'static str {
    match kind {
        Entity::Release => "placed_release_words",
        Entity::Recording => "placed_recording_words",
        Entity::Group => "placed_group_words",
        Entity::Artist => "placed_artist_words",
    }
}

const fn words_placed(kind: Entity) -> &'static str {
    match kind {
        Entity::Release => "INSERT INTO placed_release_words (placed, words) VALUES (?1, ?2)",
        Entity::Recording => "INSERT INTO placed_recording_words (placed, words) VALUES (?1, ?2)",
        Entity::Group => "INSERT INTO placed_group_words (placed, words) VALUES (?1, ?2)",
        Entity::Artist => "INSERT INTO placed_artist_words (placed, words) VALUES (?1, ?2)",
    }
}

fn block_kept(mirror: &Connection, block: io::Result<Packed>) -> Result<()> {
    let block = block.map_err(|source| Error::Pack {
        op: PackOp::Pack,
        source,
    })?;

    mirror
        .prepare_cached(
            "INSERT INTO blocks (kind, first, unpacked, packed) VALUES (?1, ?2, ?3, ?4)",
        )
        .and_then(|mut statement| {
            statement.execute(params![
                block.kind.code(),
                block.first,
                i64::try_from(block.unpacked).unwrap_or(i64::MAX),
                block.packed
            ])
        })
        .map_err(Error::store(Store::Mirror, StoreOp::Write))?;
    Ok(())
}

impl Writing<'_> {
    fn drained(&self, packed: &mpsc::Receiver<io::Result<Packed>>) -> Result<()> {
        while let Ok(block) = packed.try_recv() {
            block_kept(self.mirror, block)?;
        }
        Ok(())
    }

    fn documented(
        &self,
        packer: &mut Packer<'_>,
        packed: &mpsc::Receiver<io::Result<Packed>>,
        built: Document,
    ) -> Result<()> {
        let kind = packer.kind;
        let ordinal = packer.add(built.bytes)?;
        let write = || Error::store(Store::Staging, StoreOp::Write);

        self.placed
            .prepare_cached("INSERT INTO placed (mbid, kind, ordinal) VALUES (?1, ?2, ?3)")
            .and_then(|mut statement| {
                statement.execute(params![built.gid.to_vec(), kind.code(), ordinal])
            })
            .map_err(write())?;

        let placed_by_weight = placed_by_weight(kind, ordinal, built.weight)?;

        self.placed
            .prepare_cached(words_placed(kind))
            .and_then(|mut statement| statement.execute(params![placed_by_weight, built.words]))
            .map_err(write())?;

        let coded = match kind {
            Entity::Release => {
                Some("INSERT INTO placed_barcodes (barcode, ordinal) VALUES (?1, ?2)")
            }

            Entity::Recording => Some("INSERT INTO placed_isrcs (isrc, ordinal) VALUES (?1, ?2)"),
            Entity::Group | Entity::Artist => None,
        };

        if let Some(coded) = coded {
            for code in &built.codes {
                self.placed
                    .prepare_cached(coded)
                    .and_then(|mut statement| statement.execute(params![code, ordinal]))
                    .map_err(write())?;
            }
        }

        let documents = self.building.documents.fetch_add(1, Ordering::Relaxed) + 1;

        if documents.is_multiple_of(ROWS_BETWEEN_LOOKS) {
            self.building.reached(documents);
            self.drained(packed)?;
            self.building.looked_at()?;
        }
        Ok(())
    }

    fn every(
        &self,
        packer: &mut Packer<'_>,
        packed: &mpsc::Receiver<io::Result<Packed>>,
    ) -> Result<()> {
        let kind = packer.kind;
        let walker = reader_of(self.staging)?;

        if !holds_ids(&walker, kind)? {
            return Ok(());
        }

        let builders = all_cores_but(1);
        let readers = (0..builders)
            .map(|_| reader_of(self.staging))
            .collect::<Result<Vec<_>>>()?;
        let mut walking = walker
            .prepare(&format!(
                "SELECT max(id) FROM (SELECT id FROM {} WHERE id > ?1 ORDER BY id LIMIT {IDS_A_CHUNK})",
                table_of(kind)
            ))
            .map_err(store_read(Store::Staging))?;
        let (ask, asked) = mpsc::channel::<Chunk>();
        let asked = parking_lot::Mutex::new(asked);
        let (told, heard) = mpsc::channel::<(usize, Result<Vec<Document>>)>();
        thread::scope(|scope| {
            let ask = ask;

            for reader in readers {
                let told = told.clone();
                let shared = self.looked_up.clone();
                let asked = &asked;

                scope.spawn(move || built_by_a_builder(&reader, kind, &shared, asked, &told));
            }

            drop(told);

            let ahead = builders * CHUNKS_AHEAD_A_BUILDER;
            let mut seen_up_to = Some(i64::MIN);
            let mut sent = 0;
            let mut next = 0;
            let mut waiting = BTreeMap::new();

            loop {
                while sent < next + ahead
                    && let Some(after) = seen_up_to
                {
                    seen_up_to = last_of_a_chunk(&mut walking, after)?;

                    if let Some(last) = seen_up_to {
                        ask.send(Chunk {
                            at: sent,
                            after,
                            last,
                        })
                        .map_err(|_| Error::BuildersStopped)?;
                        sent += 1;
                    }
                }

                if next == sent {
                    return Ok(());
                }

                let built = loop {
                    if let Some(built) = waiting.remove(&next) {
                        break built;
                    }

                    let (at, built) = heard.recv().map_err(|_| Error::BuildersStopped)?;

                    waiting.insert(at, built);
                };

                for document in built? {
                    self.documented(packer, packed, document)?;
                }

                next += 1;
            }
        })
    }
}

fn last_of_a_chunk(walking: &mut Statement<'_>, after: i64) -> Result<Option<i64>> {
    walking
        .query_row([after], |row| row.get(0))
        .map_err(store_read(Store::Staging))
}

struct Chunk {
    at: usize,
    after: i64,
    last: i64,
}

fn reader_of(staging: &Path) -> Result<Connection> {
    let reader = Connection::open_with_flags(
        staging,
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )
    .map_err(Error::store(Store::Staging, StoreOp::Open))?;

    reader
        .execute_batch(&format!(
            "PRAGMA cache_size = -{BUILDER_CACHE_KIB}; PRAGMA temp_store = MEMORY;"
        ))
        .map_err(Error::store(Store::Staging, StoreOp::Configure))?;
    Ok(reader)
}

fn holds_ids(reader: &Connection, kind: Entity) -> Result<bool> {
    let table = table_of(kind);
    let span: (Option<i64>, Option<i64>) = reader
        .query_row(
            &format!("SELECT min(id), max(id) FROM {table}"),
            [],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .map_err(store_read(Store::Staging))?;
    let Some((lowest, highest)) = span.0.zip(span.1) else {
        return Ok(false);
    };

    read_as_an_id(table, lowest)?;
    read_as_an_id(table, highest)?;
    Ok(true)
}

fn built_between(
    builders: &mut Builders<'_>,
    rows_of: &mut Statement<'_>,
    kind: Entity,
    looked_up: &LookedUp<'_>,
    chunk: &Chunk,
) -> Result<Vec<Document>> {
    let failed = store_read(Store::Staging);
    let mut rows = rows_of
        .query(params![chunk.after, chunk.last])
        .map_err(&failed)?;
    let mut built = Vec::new();

    while let Some(row) = rows.next().map_err(&failed)? {
        if let Some(document) = builders.built(kind, looked_up, row)? {
            built.push(document);
        }
    }
    Ok(built)
}

fn built_by_a_builder(
    reader: &Connection,
    kind: Entity,
    shared: &Shared,
    asked: &parking_lot::Mutex<mpsc::Receiver<Chunk>>,
    told: &mpsc::Sender<(usize, Result<Vec<Document>>)>,
) {
    let looked_up = shared.looked_up();
    let prepared = Builders::prepared(reader).and_then(|builders| {
        reader
            .prepare(&format!(
                "{} WHERE id > ?1 AND id <= ?2 ORDER BY id",
                rows_of(kind)
            ))
            .map(|rows_of| (builders, rows_of))
            .map_err(store_read(Store::Staging))
    });
    let (mut builders, mut rows_of) = match prepared {
        Ok(prepared) => prepared,

        Err(error) => {
            if let Ok(chunk) = asked.lock().recv() {
                told.send((chunk.at, Err(error))).ok();
            }

            return;
        }
    };
    loop {
        let Ok(chunk) = asked.lock().recv() else {
            return;
        };
        let built = panic::catch_unwind(AssertUnwindSafe(|| {
            built_between(&mut builders, &mut rows_of, kind, &looked_up, &chunk)
        }))
        .unwrap_or(Err(Error::BuildersStopped));

        if told.send((chunk.at, built)).is_err() {
            return;
        }
    }
}

#[cfg(test)]
mod tests {
    use std::{env, io::Cursor, process};

    use super::*;
    use crate::mirror::{FORMAT, Mirror, amended::made_at, tables::opened};

    const OLD_EXPORT: &str = "20261104-002222";
    const NEW_EXPORT: &str = "20261111-002335";
    const OLD_SEQUENCE: u32 = 7;

    fn a_copy_of(path: &Path, dump: &str) {
        let copy = Connection::open(path).expect("a copy");

        copy.execute_batch(SCHEMA).expect("the copy laid out");
        copy.execute(
            "INSERT INTO made (format, dump, built) VALUES (?1, ?2, 0)",
            params![FORMAT, dump],
        )
        .expect("the copy made");
    }

    fn tables_of(path: &Path, dump: &str) {
        let tables = Connection::open(path).expect("the tables");

        tables
            .execute_batch(
                "CREATE TABLE kept (format INTEGER NOT NULL, dump TEXT NOT NULL, \
                 sequence INTEGER NOT NULL, schema INTEGER NOT NULL);",
            )
            .expect("the tables laid out");
        tables
            .execute(
                "INSERT INTO kept (format, dump, sequence, schema) VALUES (?1, ?2, ?3, ?4)",
                params![
                    super::super::tables::TABLES_FORMAT,
                    dump,
                    OLD_SEQUENCE,
                    SCHEMA_THE_COLUMNS_FOLLOW
                ],
            )
            .expect("the tables kept");
    }

    fn a_folder_holding_an_amended_copy_and_a_new_build(
        named: &str,
        keeping: Keeping,
    ) -> (PathBuf, Built) {
        let folder = env::temp_dir().join(format!(
            "resonate-musicbrainz-settling-{named}-{}",
            process::id()
        ));
        let _ = fs::remove_dir_all(&folder);

        fs::create_dir_all(&folder).expect("a scratch folder");
        a_copy_of(&folder.join(MIRROR_FILE), OLD_EXPORT);
        tables_of(&folder.join(TABLES_FILE), OLD_EXPORT);
        made_at(
            &folder.join(AMENDED_FILE),
            OLD_EXPORT,
            u64::from(OLD_SEQUENCE),
            1,
        )
        .expect("the amendments laid out");

        let built = Built {
            mirror: folder.join(BUILDING_FILE),
            tables: (keeping == Keeping::TheMirrorAndItsTables)
                .then(|| folder.join(TABLES_BUILDING_FILE)),
        };

        a_copy_of(&built.mirror, NEW_EXPORT);

        if let Some(tables) = &built.tables {
            tables_of(tables, NEW_EXPORT);
        }
        (folder, built)
    }

    #[derive(Debug, PartialEq, Eq)]
    enum Held {
        TheOldCopyWithItsAmendments,
        TheNewCopyWhole { tables: Option<String> },
    }

    fn held_in(folder: &Path) -> Held {
        let copy = Mirror::open(&folder.join(MIRROR_FILE)).expect("a copy opens");
        let tables = opened(&folder.join(TABLES_FILE))
            .ok()
            .map(|(_, kept)| kept.dump);

        if copy.made().dump == OLD_EXPORT {
            assert_eq!(
                copy.amended_to().map(|to| to.sequence),
                Some(u64::from(OLD_SEQUENCE)),
                "the old copy lost its amendments"
            );
            assert_eq!(tables.as_deref(), Some(OLD_EXPORT));

            return Held::TheOldCopyWithItsAmendments;
        }

        assert_eq!(copy.made().dump, NEW_EXPORT);
        assert_eq!(copy.amended_to(), None);
        Held::TheNewCopyWhole { tables }
    }

    #[test]
    fn a_settling_failing_at_each_step_leaves_the_old_copy_with_its_amendments_or_the_new_whole() {
        for keeping in [Keeping::TheMirrorAndItsTables, Keeping::TheMirror] {
            let (folder, built) =
                a_folder_holding_an_amended_copy_and_a_new_build("count", keeping);
            let mut steps = 0;

            settled_stepping(&built, &folder, || {
                steps += 1;
                Ok(())
            })
            .expect("settled");

            let landed = held_in(&folder);
            let amended_left = folder.join(AMENDED_FILE).exists();

            let _ = fs::remove_dir_all(&folder);

            let mut seen = Vec::new();

            for failing_at in 0..steps {
                let (folder, built) =
                    a_folder_holding_an_amended_copy_and_a_new_build("failing", keeping);
                let mut step = 0;

                let failed = settled_stepping(&built, &folder, || {
                    step += 1;
                    if step > failing_at {
                        Err(io::Error::from(io::ErrorKind::StorageFull))
                    } else {
                        Ok(())
                    }
                });
                let held = held_in(&folder);

                let _ = fs::remove_dir_all(&folder);

                assert!(
                    matches!(failed, Err(Error::Landing { .. })),
                    "{keeping:?} at {failing_at}: {failed:?}"
                );

                seen.push(held);
            }

            let new_tables =
                (keeping == Keeping::TheMirrorAndItsTables).then(|| NEW_EXPORT.to_owned());

            assert_eq!(
                landed,
                Held::TheNewCopyWhole {
                    tables: new_tables.clone()
                }
            );
            assert!(!amended_left);
            assert_eq!(seen.first(), Some(&Held::TheOldCopyWithItsAmendments));
            assert_eq!(
                seen.last(),
                Some(&Held::TheNewCopyWhole { tables: new_tables })
            );
        }
    }

    fn area() -> &'static Table {
        table_named("mbdump/area").expect("the area table")
    }

    fn laid_out() -> Connection {
        let staging = Connection::open_in_memory().expect("a staging store");

        staging
            .execute_batch(&format!("CREATE TABLE area ({});", area().laid))
            .expect("the area table laid out");
        staging
    }

    fn read(rows: &[u8], staging: &Connection) -> Result<u64> {
        loaded(
            area(),
            Cursor::new(rows.to_vec()),
            Path::new("mbdump.tar.bz2"),
            staging,
            &Building::default(),
            &AtomicU64::new(0),
        )
    }

    fn areas(staging: &Connection) -> Vec<(i64, Option<String>)> {
        staging
            .prepare("SELECT id, name FROM area ORDER BY id")
            .expect("a statement")
            .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))
            .expect("the rows")
            .collect::<std::result::Result<_, _>>()
            .expect("every row")
    }

    #[test]
    fn a_row_is_read_with_its_escapes_its_nulls_and_the_columns_it_does_not_keep_left_out() {
        let staging = laid_out();
        let rows = b"1\tgid\tCaf\\303\\251\\ttab\\nline\tx\n2\tgid\t\\N\tx\n3\tgid\t\tx\n";

        read(rows, &staging).expect("whole rows");

        assert_eq!(
            areas(&staging),
            [
                (1, Some("Caf\u{e9}\ttab\nline".to_owned())),
                (2, None),
                (3, Some(String::new())),
            ]
        );
    }

    #[test]
    fn a_number_bound_as_one_is_kept_as_the_text_read_as_a_number_would_be() {
        let staging = laid_out();
        let ids = [
            "7",
            "+5",
            "-0",
            "007",
            "1e3",
            " 12",
            "12 ",
            "0x10",
            "x",
            "",
            "1.5",
            "9223372036854775807",
            "9223372036854775808",
            "-9223372036854775809",
        ];
        let rows: String = ids
            .iter()
            .map(|id| format!("{id}\tgid\tname\tx\n"))
            .collect();

        read(rows.as_bytes(), &staging).expect("the rows");
        staging
            .execute_batch("CREATE TABLE asked (id INTEGER, name TEXT);")
            .expect("a table read as text");

        for id in ids {
            staging
                .execute("INSERT INTO asked VALUES (?1, 'name')", [id])
                .expect("a row read as text");
        }

        let kept = |table: &str| -> Vec<(String, String)> {
            staging
                .prepare(&format!(
                    "SELECT typeof(id), quote(id) FROM {table} ORDER BY rowid"
                ))
                .expect("a statement")
                .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))
                .expect("the rows")
                .collect::<std::result::Result<_, _>>()
                .expect("every row")
        };

        assert_eq!(kept("area"), kept("asked"));
    }

    #[test]
    fn a_row_with_fewer_columns_than_the_table_keeps_is_refused_with_what_it_had() {
        let staging = laid_out();

        let refused = read(b"1\tgid\n", &staging);

        assert!(matches!(
            refused,
            Err(Error::Columns {
                table: "area",
                found: 2,
                wanted: 3
            })
        ));
    }

    #[test]
    fn a_final_row_with_no_line_end_is_a_cut_row_and_is_not_kept() {
        let staging = laid_out();

        let refused = read(b"1\tgid\tOne\tx\n2\tgid\tTw", &staging);

        assert!(matches!(refused, Err(Error::CutRow { table: "area" })));
    }

    #[test]
    fn a_row_past_the_longest_row_is_refused_as_too_long_and_one_at_it_is_read() {
        let staging = laid_out();
        let mut at_most = b"1\tgid\t".to_vec();

        at_most.resize(ROW_LONGEST_BYTES, b'x');
        at_most.push(b'\n');

        let mut past = at_most.clone();

        past.pop();
        past.extend_from_slice(b"x\n");

        read(&at_most, &staging).expect("a row at the longest");

        let refused = read(&past, &laid_out());

        assert!(matches!(
            refused,
            Err(Error::RowTooLong {
                table: "area",
                longest: ROW_LONGEST_BYTES
            })
        ));
    }

    #[test]
    fn a_row_with_no_line_end_for_the_longest_row_and_more_is_refused_as_too_long() {
        let staging = laid_out();
        let rows = vec![b'x'; ROW_LONGEST_BYTES * 2];

        let refused = read(&rows, &staging);

        assert!(matches!(
            refused,
            Err(Error::RowTooLong { table: "area", .. })
        ));
    }

    #[test]
    fn an_entry_nobody_wants_is_read_through_checking_the_cancel_it_is_handed() {
        let building = Building::default();
        let entry = vec![0_u8; BYTES_BETWEEN_LOOKS * 2];
        let path = Path::new("mbdump.tar.bz2");

        drained(entry.as_slice(), path, &building).expect("an entry read to its end");
        building.cancel();

        let cancelled = drained(entry.as_slice(), path, &building);

        assert!(matches!(cancelled, Err(Error::Cancelled)));
    }

    #[test]
    fn a_table_with_no_rows_loads_nothing() {
        let staging = laid_out();

        read(b"", &staging).expect("an empty table");

        assert!(areas(&staging).is_empty());
    }
}
