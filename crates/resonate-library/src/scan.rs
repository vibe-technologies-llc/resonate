use std::{
    collections::BTreeMap,
    ffi::OsStr,
    fs::{self, Metadata},
    io,
    num::{NonZeroU8, NonZeroU32, NonZeroUsize},
    path::{MAIN_SEPARATOR, Path, PathBuf},
    slice,
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    thread,
    time::{SystemTime, UNIX_EPOCH},
};

use ahash::{AHashMap, AHashSet};
use crossbeam_channel::{Receiver, Sender, bounded};
use resonate_analysis::Watch;
use resonate_codec::{
    Codec, CueFile, CueNaming, CueSheet, DEEPEST_FOLDER_A_SHEET_NAMES, MediaInfo, Scanned, Sources,
    TagSet, mend_a_cut_short_write, names_a_cut_short_write, probe_scanned, read_cue,
    the_best_a_cue_names, the_folder_a_cue_names, the_one_a_cue_names,
};
use resonate_core::{MediaLocation, TrackId, naming};
use rusqlite::params;

use crate::{
    Error, Replaced, Result, StoreOp, alternatives,
    db::{Inner, Library, Walk},
    enriched::stripped_title,
    forgetting::{Forgetting, Rows, forget_rows},
    history, loose, moves,
    numerals::{self, SEPARATORS},
    pass::{Cancelling, PassHandle, PassKind, ScanHandle},
    reading, stem,
    store::{self, Cache, TrackRecord},
    undo, volumes,
};

const MAX_DEPTH: NonZeroU8 = match NonZeroU8::new(32) {
    Some(depth) => depth,
    None => panic!("the depth limit must be non-zero"),
};

const PAST_THE_SEPARATOR: char = match char::from_u32(MAIN_SEPARATOR as u32 + 1) {
    Some(next) => next,
    None => panic!("the path separator is followed by a character"),
};

const BATCH: usize = 1_000;
const QUEUE: usize = 1_024;

const SHEET_EXTENSION: &str = "cue";
const HIDDEN_BEGINS: char = '.';
const SYSTEM_FOLDERS: [&str; 3] = ["$RECYCLE.BIN", "System Volume Information", "lost+found"];

pub(crate) const LARGEST_SHEET_ON_DISC: u64 = 1 << 20;

pub(crate) use resonate_core::AUDIO_EXTENSIONS;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ScanOptions {
    pub roots: Vec<PathBuf>,
    pub incremental: bool,
    pub follow_symlinks: bool,
    pub extract_cover_art: bool,
    pub workers: NonZeroUsize,
}

pub trait ScanObserver: Send + Sync {
    fn reaching(&self, file: &Path);
}

#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq)]
pub enum Failure {
    Misnamed,
    Undecodable,
    Unreadable,
}

impl Failure {
    pub const ALL: [Self; 3] = [Self::Misnamed, Self::Undecodable, Self::Unreadable];

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Misnamed => "misnamed",
            Self::Undecodable => "undecodable",
            Self::Unreadable => "unreadable",
        }
    }

    fn of(error: &Error) -> Self {
        match error {
            Error::Tags { source, .. } => Self::of_codec(source),
            _ => Self::Unreadable,
        }
    }

    fn of_codec(error: &resonate_codec::Error) -> Self {
        use resonate_codec::Error as Codec;

        match error {
            Codec::UnrecognisedContainer { .. } | Codec::NoAudioTrack { .. } => Self::Misnamed,
            Codec::NoDecoder { .. }
            | Codec::DsdCompressed { .. }
            | Codec::TrackPropertyMissing { .. }
            | Codec::RateNotRepresentable { .. }
            | Codec::LayoutNotRepresentable { .. }
            | Codec::TooManyChannels { .. }
            | Codec::ChannelMaskNotRepresentable { .. }
            | Codec::FormatChanged { .. }
            | Codec::DsdChunkMissing { .. }
            | Codec::DsdFieldNotUsable { .. }
            | Codec::PacketTooLarge { .. }
            | Codec::PacketTooLong { .. }
            | Codec::FrameCountNotRepresentable { .. }
            | Codec::PacketOffsetNotRepresentable { .. }
            | Codec::PacketTableCut { .. }
            | Codec::PacketUndecodable { .. }
            | Codec::Sofa { .. } => Self::Undecodable,
            Codec::Io { .. }
            | Codec::Symphonia { .. }
            | Codec::SheetTooLarge { .. }
            | Codec::SheetUnspellable { .. }
            | Codec::SheetTrackNotNamedOnce { .. }
            | Codec::SheetValueUnwritable { .. }
            | Codec::NoSuchSource { .. }
            | Codec::OpenTookTooLong { .. }
            | Codec::LocatorNotUsable { .. }
            | Codec::NotARegularFile { .. }
            | Codec::SeekOutOfRange { .. }
            | Codec::NotSeekable { .. }
            | Codec::ReadBySeeking { .. }
            | Codec::NoRoomToSpool { .. }
            | Codec::SeekBackwardUnsupported { .. }
            | Codec::SeekInvalidTrack { .. }
            | Codec::ResetRequired { .. }
            | Codec::Unwritable { .. }
            | Codec::Id3ChunkTooLarge { .. }
            | Codec::TagWouldLandInside { .. }
            | Codec::TagsUnread { .. }
            | Codec::TagsUnwritten { .. }
            | Codec::ChangedWhileWritten { .. }
            | Codec::HeldOpenElsewhere { .. }
            | Codec::WrittenBackPartway { .. }
            | Codec::Domain(_) => Self::Unreadable,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Failures {
    pub misnamed: u64,
    pub undecodable: u64,
    pub unreadable: u64,
}

impl Failures {
    pub const fn total(self) -> u64 {
        self.misnamed + self.undecodable + self.unreadable
    }

    pub const fn counted(self, failure: Failure) -> u64 {
        match failure {
            Failure::Misnamed => self.misnamed,
            Failure::Undecodable => self.undecodable,
            Failure::Unreadable => self.unreadable,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ScanStats {
    pub discovered: u64,
    pub processed: u64,
    pub added: u64,
    pub updated: u64,
    pub moved: u64,
    pub removed: u64,
    pub failed: Failures,
}

#[derive(Debug, Default)]
struct FailureCounts {
    misnamed: AtomicU64,
    undecodable: AtomicU64,
    unreadable: AtomicU64,
}

impl FailureCounts {
    fn add(&self, failure: Failure, rows: u64) {
        let counted = match failure {
            Failure::Misnamed => &self.misnamed,
            Failure::Undecodable => &self.undecodable,
            Failure::Unreadable => &self.unreadable,
        };

        counted.fetch_add(rows, Ordering::Relaxed);
    }

    fn snapshot(&self) -> Failures {
        Failures {
            misnamed: self.misnamed.load(Ordering::Relaxed),
            undecodable: self.undecodable.load(Ordering::Relaxed),
            unreadable: self.unreadable.load(Ordering::Relaxed),
        }
    }
}

#[derive(Debug, Default)]
pub struct ScanProgress {
    discovered: AtomicU64,
    processed: AtomicU64,
    added: AtomicU64,
    updated: AtomicU64,
    moved: AtomicU64,
    removed: AtomicU64,
    failed: FailureCounts,
    cancelled: AtomicBool,
}

impl ScanProgress {
    pub fn snapshot(&self) -> ScanStats {
        ScanStats {
            discovered: self.discovered.load(Ordering::Relaxed),
            processed: self.processed.load(Ordering::Relaxed),
            added: self.added.load(Ordering::Relaxed),
            updated: self.updated.load(Ordering::Relaxed),
            moved: self.moved.load(Ordering::Relaxed),
            removed: self.removed.load(Ordering::Relaxed),
            failed: self.failed.snapshot(),
        }
    }

    pub fn cancel(&self) {
        self.cancelled.store(true, Ordering::Relaxed);
    }

    pub fn is_cancelled(&self) -> bool {
        self.cancelled.load(Ordering::Relaxed)
    }
}

impl Cancelling for ScanProgress {
    fn cancel(&self) {
        ScanProgress::cancel(self);
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ScanSummary {
    pub stats: ScanStats,
    pub cancelled: bool,
    pub replaced: Replaced,
    pub arrived: Vec<PathBuf>,
}

fn replaced_after(mut summary: ScanSummary, after: impl FnOnce() -> Replaced) -> ScanSummary {
    if !summary.cancelled {
        summary.replaced = after();
    }
    summary
}

pub(crate) fn start(
    inner: Arc<Inner>,
    options: ScanOptions,
    observer: Option<Arc<dyn ScanObserver>>,
    after: impl FnOnce() -> Replaced + Send + 'static,
) -> Result<ScanHandle> {
    let walking = inner.walk_the_tree()?;
    let progress = Arc::new(ScanProgress::default());
    let owned = Arc::clone(&progress);

    walking.cancelled_by(Arc::clone(&progress) as Arc<dyn Cancelling>);

    let thread = thread::Builder::new()
        .name("resonate-scan".to_owned())
        .spawn(move || {
            let outcome = Library::settle_removals_before_a_scan(&inner, &walking)
                .and_then(|()| roots(&inner, &options.roots))
                .and_then(|roots| {
                    run(&inner, &options, roots, Beside::Tidied, observer, &progress)
                });

            drop(walking);
            outcome.map(|summary| replaced_after(summary, after))
        })
        .map_err(|source| Error::ThreadSpawn { source })?;

    Ok(PassHandle::of(PassKind::Scan, owned, thread))
}

pub(crate) fn start_over_held(
    inner: Arc<Inner>,
    options: ScanOptions,
    after: impl FnOnce() -> Replaced + Send + 'static,
) -> Result<Option<ScanHandle>> {
    let walking = inner.walk_the_tree()?;
    let roots = held_roots(&inner, &options.roots)?;

    if roots.is_empty() {
        return Ok(None);
    }

    let progress = Arc::new(ScanProgress::default());
    let owned = Arc::clone(&progress);

    walking.cancelled_by(Arc::clone(&progress) as Arc<dyn Cancelling>);

    let thread = thread::Builder::new()
        .name("resonate-scan".to_owned())
        .spawn(move || {
            let outcome = Library::settle_removals_before_a_scan(&inner, &walking).and_then(|()| {
                run(
                    &inner,
                    &options,
                    roots,
                    Beside::LeftToTheWatch,
                    None,
                    &progress,
                )
            });

            drop(walking);
            outcome.map(|summary| replaced_after(summary, after))
        })
        .map_err(|source| Error::ThreadSpawn { source })?;

    Ok(Some(PassHandle::of(PassKind::Scan, owned, thread)))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum LandedRead {
    Read,
    OwesTheRootAWalk,
}

enum Landing {
    Probed(Box<Candidate>),
    Unchanged,
    PassedOver,
    OwesAWalk,
}

pub(crate) fn read_the_landed(
    inner: &Arc<Inner>,
    root: &Path,
    landed: &[PathBuf],
    after: impl FnOnce() -> Replaced,
) -> Result<LandedRead> {
    let walking = inner.walk_the_tree()?;
    let read = read_the_landed_while_walking(inner, &walking, root, landed)?;

    drop(walking);

    if read == LandedRead::Read {
        after();
    }
    Ok(read)
}

pub(crate) fn read_the_landed_while_walking(
    inner: &Arc<Inner>,
    walking: &Walk,
    root: &Path,
    landed: &[PathBuf],
) -> Result<LandedRead> {
    Library::settle_removals_before_a_scan(inner, walking)?;

    let Some(root) = every_root(inner)?
        .into_iter()
        .find(|held| held.path == naming::composed(root.to_path_buf()))
    else {
        return Ok(LandedRead::OwesTheRootAWalk);
    };
    let landed: Vec<PathBuf> = landed
        .iter()
        .map(|path| naming::composed(path.clone()))
        .collect();
    let known = Known::at(inner, &landed)?;

    let reading = LandedIn {
        known: &known,
        root: &root,
        vault: inner.vault_root(),
        points: &volumes::MountPoints::read(),
        mounting: &volumes::Mounting::default(),
    };
    let mut candidates = Vec::new();

    for path in &landed {
        match reading.weighed(path) {
            Landing::Probed(candidate) => candidates.push(candidate),
            Landing::Unchanged | Landing::PassedOver => {}
            Landing::OwesAWalk => return Ok(LandedRead::OwesTheRootAWalk),
        }
    }

    let sources = Sources::local();
    let progress = ScanProgress::default();
    let generation = store::to_nanos(SystemTime::now());
    let mut batch: Vec<Outcome> = candidates
        .iter()
        .flat_map(|candidate| match read_candidate(&sources, candidate) {
            Ok(records) => records
                .into_iter()
                .map(|record| Outcome::Store(Box::new(record)))
                .collect(),

            Err(error) => {
                tracing::debug!(%error, path = %candidate.path.display(), "a landed file would not probe, so the next walk reads it");
                Vec::new()
            }
        })
        .collect();

    commit(
        inner,
        &Writing {
            extract_cover_art: true,
            progress: &progress,
            generation,
            mounting: reading.mounting,
            covers_through: &sources,
        },
        &mut Cache::default(),
        &mut batch,
        &mut Vec::new(),
        &mut Vec::new(),
    )?;

    let stats = progress.snapshot();

    if stats.added + stats.updated > 0 {
        inner.write(store::sweep_orphans_if_owed)?;
        inner.write(history::credit_the_unheld)?;
        inner.write(|transaction| {
            loose::gather_the_loose(
                transaction,
                &[root.id],
                loose::Weighed::TitlesWrittenAt(generation),
            )
        })?;
        inner.write(alternatives::settle_if_owed)?;
        inner.restate_the_statistics();
    }
    Ok(LandedRead::Read)
}

pub(crate) fn read_unwalked(
    inner: &Arc<Inner>,
    root: &Path,
    files: &[PathBuf],
    sources: &Sources,
) -> Result<u64> {
    let walking = inner.walk_the_tree()?;

    Library::settle_removals_before_a_scan(inner, &walking)?;

    let root = naming::composed(root.to_path_buf());
    let root_id = inner.write(|transaction| store::register_root(transaction, &root))?;
    let files: Vec<PathBuf> = files
        .iter()
        .map(|path| naming::composed(path.clone()))
        .collect();
    let known = Known::at(inner, &files)?;
    let generation = store::to_nanos(SystemTime::now());
    let progress = ScanProgress::default();
    let mut batch = Vec::with_capacity(files.len());

    for path in &files {
        let file_size = sources
            .open(&MediaLocation::local(path))
            .ok()
            .and_then(|media| media.stream.byte_len())
            .unwrap_or(0);
        let candidate = Candidate {
            root_id,
            path: path.clone(),
            sleeve: None,
            existing: known
                .rows(&store::path_text(path))
                .iter()
                .map(|held| Some(held.id))
                .collect(),
            file_size,
            modified: UNIX_EPOCH,
        };

        batch.extend(
            read_candidate(sources, &candidate)?
                .into_iter()
                .map(|record| Outcome::Store(Box::new(record))),
        );
    }

    commit(
        inner,
        &Writing {
            extract_cover_art: true,
            progress: &progress,
            generation,
            mounting: &volumes::Mounting::default(),
            covers_through: sources,
        },
        &mut Cache::default(),
        &mut batch,
        &mut Vec::new(),
        &mut Vec::new(),
    )?;
    drop(walking);

    let stats = progress.snapshot();

    if stats.added + stats.updated > 0 {
        inner.write(store::sweep_orphans_if_owed)?;
        inner.write(history::credit_the_unheld)?;
        inner.write(|transaction| {
            loose::gather_the_loose(
                transaction,
                &[root_id],
                loose::Weighed::TitlesWrittenAt(generation),
            )
        })?;
        inner.write(alternatives::settle_if_owed)?;
        inner.restate_the_statistics();
    }
    Ok(stats.added + stats.updated)
}

struct LandedIn<'a> {
    known: &'a Known,
    root: &'a Root,
    vault: Option<&'a Path>,
    points: &'a volumes::MountPoints,
    mounting: &'a volumes::Mounting,
}

impl LandedIn<'_> {
    fn weighed(&self, path: &Path) -> Landing {
        let Ok(below) = path.strip_prefix(&self.root.path) else {
            return Landing::OwesAWalk;
        };
        let folders: Vec<&Path> = path
            .ancestors()
            .skip(1)
            .take_while(|folder| folder.starts_with(&self.root.path))
            .collect();

        if below.components().count() > usize::from(MAX_DEPTH.get()) {
            return Landing::OwesAWalk;
        }

        if !is_audio(path)
            || is_passed_over(path)
            || folders
                .iter()
                .any(|folder| *folder != self.root.path && is_passed_over(folder))
            || self.vault.is_some_and(|vault| path.starts_with(vault))
        {
            return Landing::PassedOver;
        }

        let Ok(metadata) = fs::symlink_metadata(path) else {
            return Landing::PassedOver;
        };

        if !metadata.is_file() || !folders.iter().all(|folder| is_a_folder_itself(folder)) {
            return Landing::OwesAWalk;
        }

        if !self.mounted_where_it_was(&folders) || sheets_beside_or_above(&folders) {
            return Landing::OwesAWalk;
        }

        let text = store::path_text(path);
        let rows = self.known.rows(&text);
        let file_size = metadata.len();
        let modified = metadata.modified().unwrap_or(UNIX_EPOCH);

        if !rows.is_empty()
            && rows
                .iter()
                .all(|held| held.unchanged(file_size, modified, None))
        {
            return Landing::Unchanged;
        }
        Landing::Probed(Box::new(Candidate {
            root_id: self.root.id,
            path: path.to_path_buf(),
            sleeve: sleeve(path, &self.root.path),
            existing: rows.iter().map(|held| Some(held.id)).collect(),
            file_size,
            modified,
        }))
    }

    fn mounted_where_it_was(&self, folders: &[&Path]) -> bool {
        folders.iter().all(|folder| {
            if volumes::is_mounted_among(folder, self.points) {
                self.mounting.seen_at(folder);
                true
            } else {
                !self.known.is_a_volume(folder)
            }
        })
    }
}

fn is_a_folder_itself(folder: &Path) -> bool {
    fs::symlink_metadata(folder).is_ok_and(|metadata| metadata.is_dir())
}

fn sheets_beside_or_above(folders: &[&Path]) -> bool {
    folders
        .iter()
        .take(DEEPEST_FOLDER_A_SHEET_NAMES + 1)
        .any(|folder| holds_a_sheet(folder))
}

fn holds_a_sheet(folder: &Path) -> bool {
    let Ok(entries) = fs::read_dir(folder) else {
        return true;
    };

    entries.flatten().any(|entry| {
        let path = entry.path();
        is_a_sheet(&path) && !is_passed_over(&path)
    })
}

struct Root {
    id: i64,
    path: PathBuf,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Beside {
    Tidied,
    LeftToTheWatch,
}

struct Stored {
    id: TrackId,
    file_size: u64,
    modified: SystemTime,
    sheet_modified: Option<SystemTime>,
    probe_again: bool,
}

impl Stored {
    fn unchanged(&self, file_size: u64, modified: SystemTime, sheet: Option<SystemTime>) -> bool {
        !self.probe_again
            && self.file_size == file_size
            && self.modified == modified
            && self.sheet_modified == sheet
    }
}

struct Cut {
    file: PathBuf,
    placed: Placed,
    rows: Vec<TrackId>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Placed {
    Beside,
    Below,
}

const KNOWN_ROWS: &str = "SELECT path, id, file_size, modified, sheet_modified, (probe_again OR
    (coalesce(trim(artist), '') = '' AND EXISTS (SELECT 1 FROM songs_received s WHERE s.path = tracks.path AND s.recording LIKE 'named:%')) OR
    (mbid IS NULL AND EXISTS (SELECT 1 FROM songs_received s WHERE s.path = tracks.path AND s.recording LIKE 'mbid:%'))) FROM tracks";

type KnownRow = (String, i64, i64, i64, Option<i64>, bool);

fn known_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<KnownRow> {
    Ok((
        row.get(0)?,
        row.get(1)?,
        row.get(2)?,
        row.get(3)?,
        row.get(4)?,
        row.get(5)?,
    ))
}

#[derive(Default)]
struct Known {
    rows: BTreeMap<String, Vec<Stored>>,
    volumes: Vec<PathBuf>,
}

impl Known {
    fn under(inner: &Inner, roots: &[Root]) -> Result<Self> {
        let mut known = Self::default();

        inner.read(|connection| {
            known.volumes = volumes::held(connection)?;

            let mut statement = connection
                .prepare(&format!(
                    "{KNOWN_ROWS} WHERE path >= ?1 AND path < ?2 ORDER BY path, span_start"
                ))
                .map_err(|source| Error::store(StoreOp::Prepare, source))?;

            for root in roots {
                let (from, past) = walked_from(&store::path_text(&root.path));

                known.hold(statement.query_map(params![from, past], known_row))?;
            }
            Ok(())
        })?;

        Ok(known)
    }

    fn holds_any_under(&self, root: &Path) -> bool {
        let (from, past) = walked_from(&store::path_text(root));

        self.rows.range(from..past).next().is_some()
    }

    fn at(inner: &Inner, paths: &[PathBuf]) -> Result<Self> {
        let mut known = Self::default();

        inner.read(|connection| {
            known.volumes = volumes::held(connection)?;

            let mut statement = connection
                .prepare(&format!("{KNOWN_ROWS} WHERE path = ?1 ORDER BY span_start"))
                .map_err(|source| Error::store(StoreOp::Prepare, source))?;

            for path in paths {
                known.hold(statement.query_map(params![store::path_text(path)], known_row))?;
            }
            Ok(())
        })?;

        Ok(known)
    }

    fn hold(
        &mut self,
        rows: rusqlite::Result<impl Iterator<Item = rusqlite::Result<KnownRow>>>,
    ) -> Result<()> {
        let rows = rows
            .and_then(Iterator::collect::<rusqlite::Result<Vec<_>>>)
            .map_err(|source| Error::store(StoreOp::Query, source))?;

        for (path, id, file_size, modified, sheet_modified, probe_again) in rows {
            self.rows.entry(path).or_default().push(Stored {
                id: TrackId::new(id as u64)?,
                file_size: file_size as u64,
                modified: store::from_nanos(modified),
                sheet_modified: sheet_modified.map(store::from_nanos),
                probe_again,
            });
        }
        Ok(())
    }

    fn is_a_volume(&self, directory: &Path) -> bool {
        self.volumes.iter().any(|volume| volume == directory)
    }

    fn volumes_under<'a>(&'a self, root: &'a Path) -> impl Iterator<Item = &'a PathBuf> {
        self.volumes
            .iter()
            .filter(move |volume| volume.starts_with(root))
    }

    fn rows(&self, path: &str) -> &[Stored] {
        self.rows.get(path).map_or(&[], Vec::as_slice)
    }

    fn cuts_in(&self, folder: &Path) -> Vec<Cut> {
        let (from, past) = walked_from(&store::path_text(folder));
        self.rows
            .range(from..past)
            .filter_map(|(file, rows)| {
                let file = store::path_of(file);
                let folders_below = file
                    .parent()?
                    .strip_prefix(folder)
                    .ok()?
                    .components()
                    .count();
                let cut: Vec<TrackId> = rows
                    .iter()
                    .filter(|held| held.sheet_modified.is_some())
                    .map(|held| held.id)
                    .collect();
                (folders_below <= DEEPEST_FOLDER_A_SHEET_NAMES && !cut.is_empty()).then_some(Cut {
                    placed: if folders_below == 0 {
                        Placed::Beside
                    } else {
                        Placed::Below
                    },
                    file,
                    rows: cut,
                })
            })
            .collect()
    }

    fn at_or_under(&self, path: &Path) -> Vec<TrackId> {
        let text = store::path_text(path);
        let (from, past) = walked_from(&text);
        self.rows(&text)
            .iter()
            .chain(self.rows.range(from..past).flat_map(|(_, rows)| rows))
            .map(|held| held.id)
            .collect()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Unmounted {
    Kept,
    Retired,
}

pub(crate) fn forget_the_gone(inner: &Arc<Inner>, named: &[PathBuf]) -> Result<u64> {
    let _walking = inner.walk_the_tree()?;
    inner.write(|transaction| forget_at_or_under(transaction, named, Unmounted::Kept))
}

pub(crate) fn retire(inner: &Arc<Inner>, folder: &Path) -> Result<u64> {
    let folder = folder
        .canonicalize()
        .unwrap_or_else(|_| folder.to_path_buf());
    let _walking = inner.walk_the_tree()?;

    inner.write(|transaction| {
        let forgotten =
            forget_at_or_under(transaction, slice::from_ref(&folder), Unmounted::Retired)?;

        volumes::retire_at_or_under(transaction, &folder)?;
        Ok(forgotten)
    })
}

fn is_gone(path: &Path) -> bool {
    matches!(
        reading::metadata(path),
        Err(error) if matches!(error.kind(), io::ErrorKind::NotFound | io::ErrorKind::NotADirectory)
    )
}

fn forget_at_or_under(
    transaction: &rusqlite::Transaction<'_>,
    named: &[PathBuf],
    unmounted: Unmounted,
) -> Result<u64> {
    let absent = match unmounted {
        Unmounted::Kept => volumes::absent(transaction)?,
        Unmounted::Retired => Vec::new(),
    };
    let mut gone: BTreeMap<i64, Vec<PathBuf>> = BTreeMap::new();

    for path in named {
        let text = store::path_text(path);
        let (from, past) = walked_from(&text);

        for (root, held) in store::rooted_paths_at(transaction, &text, &from, &past)? {
            if is_gone(&held) && !volumes::is_on_an_absent_one(&held, &absent) {
                gone.entry(root).or_default().push(held);
            }
        }
    }

    let rows: Vec<Rows<'_>> = gone
        .iter()
        .map(|(root, paths)| Rows::UnvaultedAtPaths { root: *root, paths })
        .collect();
    forget_rows(transaction, Forgetting::Vanished, &rows)
}

pub(crate) fn walked_from(root: &str) -> (String, String) {
    let mut from = root.trim_end_matches(MAIN_SEPARATOR).to_owned();

    from.push(MAIN_SEPARATOR);

    let mut past = from.clone();

    past.pop();
    past.push(PAST_THE_SEPARATOR);
    (from, past)
}

struct Candidate {
    root_id: i64,
    path: PathBuf,
    sleeve: Option<PathBuf>,
    existing: Vec<Option<TrackId>>,
    file_size: u64,
    modified: SystemTime,
}

struct SheetCandidate {
    root_id: i64,
    sleeve: Option<PathBuf>,
    sheet: PathBuf,
    file: PathBuf,
    cut: CueFile,
    existing: Vec<Option<TrackId>>,
    file_size: u64,
    modified: SystemTime,
    sheet_modified: SystemTime,
}

enum Job {
    Known(TrackId),
    Unread(TrackId),
    Probe(Box<Candidate>),
    Sheet(Box<SheetCandidate>),
}

enum Outcome {
    Seen(TrackId),
    Kept(TrackId),
    Store(Box<TrackRecord>),
}

impl Outcome {
    const fn is_counted(&self) -> bool {
        !matches!(self, Self::Kept(_))
    }
}

fn run(
    inner: &Arc<Inner>,
    options: &ScanOptions,
    roots: Vec<Root>,
    beside: Beside,
    observer: Option<Arc<dyn ScanObserver>>,
    progress: &Arc<ScanProgress>,
) -> Result<ScanSummary> {
    resonate_codec::mend_what_was_written_back_from_elsewhere();

    let generation = store::to_nanos(SystemTime::now());
    let ids: Vec<i64> = roots.iter().map(|root| root.id).collect();
    let walked_roots: Vec<PathBuf> = roots.iter().map(|root| root.path.clone()).collect();
    let registered: Vec<PathBuf> = every_root(inner)?
        .into_iter()
        .map(|root| root.path)
        .collect();
    let known = Known::under(inner, &roots)?;
    let first_read: AHashSet<i64> = roots
        .iter()
        .filter(|root| !known.holds_any_under(&root.path))
        .map(|root| root.id)
        .collect();

    let (work_tx, work_rx) = bounded::<Job>(QUEUE);
    let (done_tx, done_rx) = bounded::<Outcome>(QUEUE);
    let mounting = Arc::new(volumes::Mounting::default());

    let mut workers = Vec::with_capacity(options.workers.get());

    for index in 0..options.workers.get() {
        let work_rx = work_rx.clone();
        let done_tx = done_tx.clone();
        let progress = Arc::clone(progress);

        workers.push(
            thread::Builder::new()
                .name(format!("resonate-probe-{index}"))
                .spawn(move || probe_all(&work_rx, &done_tx, &progress))
                .map_err(|source| Error::ThreadSpawn { source })?,
        );
    }

    drop(work_rx);
    drop(done_tx);

    let walker = {
        let options = options.clone();
        let progress = Arc::clone(progress);
        let vault = inner.vault_root().map(Path::to_path_buf);
        let mounting = Arc::clone(&mounting);
        thread::Builder::new()
            .name("resonate-walk".to_owned())
            .spawn(move || {
                let outcome = walk_all(
                    &known,
                    &Rooted {
                        walked: &roots,
                        registered: &registered,
                    },
                    &Walked {
                        options: &options,
                        progress: &progress,
                        work: &work_tx,
                        vault: vault.as_deref(),
                        mounting: &mounting,
                        observer: observer.as_deref(),
                    },
                );

                drop(work_tx);
                outcome
            })
            .map_err(|source| Error::ThreadSpawn { source })?
    };

    let written = write_all(
        inner,
        &Writing {
            extract_cover_art: options.extract_cover_art,
            progress,
            generation,
            mounting: &mounting,
            covers_through: &Sources::local(),
        },
        &done_rx,
    );

    drop(done_rx);

    let mut lost = false;

    for worker in workers {
        lost |= worker.join().is_err();
    }

    let walked = walker.join().unwrap_or(Err(Error::Stopped {
        pass: PassKind::Scan,
    }));
    let Written { reached, arrived } = written?;

    walked?;

    let mounted = mounting.every();

    if lost {
        return Err(Error::Stopped {
            pass: PassKind::Scan,
        });
    }

    let cancelled = progress.is_cancelled();
    let mut followed_onto = AHashSet::new();
    let mut changed =
        progress.added.load(Ordering::Relaxed) + progress.updated.load(Ordering::Relaxed);

    if !cancelled {
        inner.write(|transaction| {
            store::mark_the_unreached(transaction, &ids, generation, &reached)
        })?;

        let gone_beside = match beside {
            Beside::Tidied => gone_from_the_roots_beside(inner, &ids, progress)?,
            Beside::LeftToTheWatch => Vec::new(),
        };
        let reconciled = moves::Reconciled {
            walked: &ids,
            beside: &gone_beside,
            generation,
        };

        let asked = inner.read(|connection| moves::to_be_heard(connection, &reconciled))?;
        let prints: AHashMap<PathBuf, String> = asked
            .into_iter()
            .filter_map(|path| heard_as(&path).map(|print| (path, print)))
            .collect();
        let weighed_against_every_root = walked_every_root_there(inner, &ids)?;

        let moved = inner.write(|transaction| {
            let followed = moves::follow_the_moved(transaction, &reconciled, &|path| {
                prints.get(path).cloned()
            })?;

            if weighed_against_every_root {
                moves::settle_the_arrivals(transaction, &ids)?;
            }
            Ok(followed)
        })?;

        undo::followed(inner, &moved.moves);
        followed_onto.extend(moved.moves.iter().map(|each| each.to.clone()));

        progress.moved.store(moved.rows, Ordering::Relaxed);
        progress
            .added
            .fetch_sub(moved.arrived_in_this_scan, Ordering::Relaxed);
        changed += moved.rows;

        let removed = inner.write(|transaction| store::prune(transaction, &ids, generation))?;

        inner.write(store::sweep_orphans_if_owed)?;
        inner.write(|transaction| volumes::settle(transaction, &walked_roots, &mounted))?;
        inner.write(history::credit_the_unheld)?;

        let tidied = tidy_the_roots_beside(inner, gone_beside, progress)?;

        progress.removed.store(removed + tidied, Ordering::Relaxed);

        if changed > 0 {
            let weighed = match removed + tidied {
                0 => loose::Weighed::TitlesWrittenAt(generation),
                _ => loose::Weighed::EveryAlbum,
            };
            let gathered =
                inner.write(|transaction| loose::gather_the_loose(transaction, &ids, weighed))?;

            if gathered > 0 {
                tracing::debug!(
                    gathered,
                    "albums loose in a root and split by their artists were gathered into one"
                );
            }
        }

        changed += removed + tidied;
    }

    inner.write(alternatives::settle_if_owed)?;

    if changed > 0 {
        inner.restate_the_statistics();
    }

    let arrived = if cancelled {
        Vec::new()
    } else {
        new_songs_among(arrived, &first_read, &followed_onto)
    };

    Ok(ScanSummary {
        stats: progress.snapshot(),
        cancelled,
        replaced: Replaced::default(),
        arrived,
    })
}

fn new_songs_among(
    arrived: Vec<Arrival>,
    first_read: &AHashSet<i64>,
    followed_onto: &AHashSet<PathBuf>,
) -> Vec<PathBuf> {
    let mut named = AHashSet::new();

    arrived
        .into_iter()
        .filter(|arrival| !first_read.contains(&arrival.root_id))
        .map(|arrival| arrival.path)
        .filter(|path| !followed_onto.contains(path))
        .filter(|path| named.insert(path.clone()))
        .collect()
}

fn heard_as(path: &Path) -> Option<String> {
    match resonate_analysis::print(
        &Sources::local(),
        &MediaLocation::local(path),
        None,
        &Watch::default(),
    ) {
        Ok(print) => print.map(|print| print.encoded().to_owned()),

        Err(error) => {
            tracing::debug!(%error, path = %path.display(), "a moved file could not be heard");
            None
        }
    }
}

fn every_root(inner: &Inner) -> Result<Vec<Root>> {
    inner.read(|connection| {
        let mut statement = connection
            .prepare("SELECT id, path FROM roots ORDER BY path")
            .map_err(|source| Error::store(StoreOp::Prepare, source))?;
        statement
            .query_map([], |row| {
                Ok(Root {
                    id: row.get(0)?,
                    path: store::path_of(&row.get::<_, String>(1)?),
                })
            })
            .and_then(|rows| rows.collect::<rusqlite::Result<Vec<_>>>())
            .map_err(|source| Error::store(StoreOp::Query, source))
    })
}

fn held_roots(inner: &Inner, wanted: &[PathBuf]) -> Result<Vec<Root>> {
    Ok(every_root(inner)?
        .into_iter()
        .filter(|root| wanted.is_empty() || wanted.contains(&root.path))
        .filter(is_there)
        .collect())
}

fn roots(inner: &Inner, wanted: &[PathBuf]) -> Result<Vec<Root>> {
    if wanted.is_empty() {
        return held_roots(inner, wanted);
    }
    inner.write(|transaction| {
        let mut resolved: Vec<Root> = Vec::with_capacity(wanted.len());

        for root in wanted {
            if !root.is_dir() {
                return Err(Error::RootNotADirectory { path: root.clone() });
            }

            let path = naming::composed(root.canonicalize().map_err(|source| Error::Io {
                path: root.clone(),
                source,
            })?);
            let id = store::register_root(transaction, &path)?;

            resolved.retain(|held| !held.path.starts_with(&path));

            if !resolved.iter().any(|held| held.id == id) {
                resolved.push(Root { id, path });
            }
        }
        Ok(resolved)
    })
}

fn is_there(root: &Root) -> bool {
    if root.path.is_dir() {
        return true;
    }

    tracing::warn!(
        path = %root.path.display(),
        "leaving a root that is not there alone rather than emptying it"
    );
    false
}

fn roots_beside(inner: &Inner, walked: &[i64]) -> Result<Vec<Root>> {
    Ok(every_root(inner)?
        .into_iter()
        .filter(|root| !walked.contains(&root.id))
        .collect())
}

fn walked_every_root_there(inner: &Inner, walked: &[i64]) -> Result<bool> {
    Ok(!roots_beside(inner, walked)?
        .iter()
        .any(|root| root.path.is_dir()))
}

fn gone_from_the_roots_beside(
    inner: &Arc<Inner>,
    walked: &[i64],
    progress: &ScanProgress,
) -> Result<Vec<moves::GoneBeside>> {
    let mut gone_beside = Vec::new();
    let absent = inner.read(volumes::absent)?;

    for root in roots_beside(inner, walked)? {
        if progress.is_cancelled() {
            break;
        }

        if !is_there(&root) {
            continue;
        }

        let held = inner.read(|connection| store::sized_files_under(connection, root.id))?;
        let gone: Vec<(PathBuf, i64)> = held
            .iter()
            .filter(|(path, _)| is_gone(path) && !volumes::is_on_an_absent_one(path, &absent))
            .cloned()
            .collect();

        if gone.is_empty() {
            continue;
        }

        let catalogued: AHashSet<&Path> = held.iter().map(|(path, _)| path.as_path()).collect();
        let could_have_moved = sizes_of_files_not_catalogued(&root.path, &catalogued);
        let paths: Vec<PathBuf> = gone
            .into_iter()
            .filter(|(_, size)| {
                could_have_moved
                    .as_ref()
                    .is_some_and(|sizes| !sizes.contains(size))
            })
            .map(|(path, _)| path)
            .collect();

        if !paths.is_empty() {
            gone_beside.push(moves::GoneBeside {
                root: root.id,
                paths,
            });
        }
    }
    Ok(gone_beside)
}

fn tidy_the_roots_beside(
    inner: &Arc<Inner>,
    gone_beside: Vec<moves::GoneBeside>,
    progress: &ScanProgress,
) -> Result<u64> {
    let mut tidied = 0;

    for gone in gone_beside {
        if progress.is_cancelled() {
            break;
        }

        tracing::debug!(
            root = gone.root,
            files = gone.paths.len(),
            "tidying a root this scan did not walk"
        );
        tidied += inner.write(|transaction| {
            forget_rows(
                transaction,
                Forgetting::Tidied,
                &[Rows::UnvaultedAtPaths {
                    root: gone.root,
                    paths: &gone.paths,
                }],
            )
        })?;
    }

    if tidied > 0 {
        inner.write(store::sweep_orphans)?;
    }
    Ok(tidied)
}

fn sizes_of_files_not_catalogued(
    root: &Path,
    catalogued: &AHashSet<&Path>,
) -> Option<AHashSet<i64>> {
    let mut sizes = AHashSet::new();
    let mut folders = vec![(root.to_path_buf(), 0_u8)];

    while let Some((folder, depth)) = folders.pop() {
        let entries = match fs::read_dir(&folder) {
            Ok(entries) => entries,

            Err(error) => {
                tracing::debug!(%error, path = %folder.display(), "a folder a tidy could not list");
                return None;
            }
        };

        for entry in entries {
            let entry = entry.ok()?;
            let kind = entry.file_type().ok()?;
            let path = naming::composed(entry.path());

            if is_passed_over(&path) {
                continue;
            }
            if kind.is_dir() && depth < MAX_DEPTH.get() {
                folders.push((path, depth + 1));
            } else if kind.is_file() && is_audio(&path) && !catalogued.contains(path.as_path()) {
                sizes.insert(i64::try_from(entry.metadata().ok()?.len()).ok()?);
            }
        }
    }
    Some(sizes)
}

struct Rooted<'a> {
    walked: &'a [Root],
    registered: &'a [PathBuf],
}

struct Walked<'a> {
    options: &'a ScanOptions,
    progress: &'a ScanProgress,
    work: &'a Sender<Job>,
    vault: Option<&'a Path>,
    mounting: &'a volumes::Mounting,
    observer: Option<&'a dyn ScanObserver>,
}

fn walk_all(known: &Known, roots: &Rooted<'_>, walked: &Walked<'_>) -> Result<()> {
    let mut visited = Visited::default();

    for root in roots.walked {
        let walking = Walking {
            known,
            root,
            registered: roots.registered,
            options: walked.options,
            progress: walked.progress,
            work: walked.work,
            vault: walked.vault,
            observer: walked.observer,
        };

        if !walk(&walking, &mut visited, walked.mounting)? || !kept_the_vanished_volumes(&walking) {
            break;
        }
    }
    Ok(())
}

fn kept_the_vanished_volumes(walking: &Walking<'_>) -> bool {
    walking
        .known
        .volumes_under(&walking.root.path)
        .filter(|volume| !volume.is_dir())
        .all(|volume| {
            tracing::warn!(path = %volume.display(), "keeping what the catalog holds on a volume whose mount point has gone");
            kept_unread(walking, volume)
        })
}

fn mend_what_dead_writers_left(entries: &[fs::DirEntry]) {
    for entry in entries {
        let path = entry.path();

        if !names_a_cut_short_write(&path) {
            continue;
        }

        if let Err(error) = mend_a_cut_short_write(&path) {
            tracing::warn!(%error, path = %path.display(), "a tag write cut short could not be mended");
        }
    }
}

#[derive(Default)]
struct Visited {
    targets: AHashSet<PathBuf>,
    walked: AHashSet<PathBuf>,
}

impl Visited {
    fn first_time_through(&mut self, directory: &Path) -> bool {
        match directory.canonicalize() {
            Ok(canonical) => self.walked.insert(canonical),
            Err(_) => true,
        }
    }
}

fn walk(
    walking: &Walking<'_>,
    visited: &mut Visited,
    mounting: &volumes::Mounting,
) -> Result<bool> {
    let Walking {
        options, progress, ..
    } = *walking;
    let root = &walking.root.path;
    let mut stack = vec![(root.clone(), 1_u8, root.parent().and_then(volumes::device))];
    let mut claimed_from_above = AHashSet::new();
    let points = volumes::MountPoints::read();

    while let Some((directory, depth, outer)) = stack.pop() {
        if progress.is_cancelled() {
            return Ok(false);
        }

        if walking.is_the_vault(&directory) {
            continue;
        }

        if options.follow_symlinks && !visited.first_time_through(&directory) {
            tracing::debug!(
                path = %directory.display(),
                "stepping past a directory this walk has already been through by another link"
            );
            continue;
        }

        let device = volumes::device(&directory);

        if device.is_some() && outer.is_some() && (device != outer || points.hold(&directory)) {
            mounting.seen_at(&directory);
        } else if walking.known.is_a_volume(&directory) {
            tracing::warn!(path = %directory.display(), "keeping what the catalog holds on a volume that is not mounted");

            if !kept_unread(walking, &directory) {
                return Ok(false);
            }

            continue;
        }

        if depth > MAX_DEPTH.get() {
            tracing::warn!(
                path = %directory.display(),
                limit = MAX_DEPTH.get(),
                "keeping what the catalog holds under a directory deeper than the walk reads"
            );

            if !kept_unread(walking, &directory) {
                return Ok(false);
            }

            continue;
        }

        let mut audio = Vec::new();
        let mut sheets = Vec::new();
        let mut subfolders = Vec::new();

        let entries = match reading::directory(&directory)
            .and_then(Iterator::collect::<io::Result<Vec<_>>>)
        {
            Ok(entries) => entries,

            Err(error) => {
                tracing::warn!(%error, path = %directory.display(), "keeping what the catalog holds under a directory it could not list whole");

                if !kept_unread(walking, &directory) {
                    return Ok(false);
                }

                continue;
            }
        };

        mend_what_dead_writers_left(&entries);

        for entry in entries {
            if progress.is_cancelled() {
                return Ok(false);
            }

            let path = naming::composed(entry.path());

            if is_passed_over(&path) {
                continue;
            }

            let kind = match entry.file_type() {
                Ok(kind) => kind,

                Err(error) => {
                    tracing::debug!(%error, path = %path.display(), "keeping what the catalog holds at an entry whose kind could not be read");

                    if !kept_unread(walking, &path) {
                        return Ok(false);
                    }

                    continue;
                }
            };

            if kind.is_symlink() && !options.follow_symlinks {
                continue;
            }

            if kind.is_dir() {
                subfolders.push(path);
                continue;
            }

            if kind.is_file() && !is_a_sheet(&path) && !is_audio(&path) {
                continue;
            }

            let metadata = match fs::metadata(&path) {
                Ok(metadata) => metadata,

                Err(error) => {
                    tracing::debug!(%error, path = %path.display(), "keeping what the catalog holds at an unreadable entry");

                    if !kept_unread(walking, &path) {
                        return Ok(false);
                    }

                    continue;
                }
            };

            if kind.is_symlink() && !metadata.is_dir() {
                continue;
            }

            if kind.is_symlink() && !followed(&path, visited, walking) {
                continue;
            }

            if metadata.is_dir() {
                subfolders.push(path);
                continue;
            }

            if !metadata.is_file() {
                continue;
            }
            if is_a_sheet(&path) {
                sheets.push((path, metadata));
            } else if is_audio(&path) {
                audio.push((path, metadata));
            }
        }

        sheets.sort_by(|first, second| first.0.cmp(&second.0));
        audio.sort_by(|first, second| first.0.cmp(&second.0));
        subfolders.sort();

        stack.extend(
            subfolders
                .into_iter()
                .rev()
                .map(|path| (path, depth.saturating_add(1), device)),
        );

        if !directory_of(walking, &sheets, &audio, &mut claimed_from_above)? {
            return Ok(false);
        }
    }
    Ok(true)
}

fn kept_unread(walking: &Walking<'_>, path: &Path) -> bool {
    walking
        .known
        .at_or_under(path)
        .into_iter()
        .all(|id| walking.work.send(Job::Unread(id)).is_ok())
}

fn followed(path: &Path, visited: &mut Visited, walking: &Walking<'_>) -> bool {
    let Ok(target) = path.canonicalize() else {
        return false;
    };

    if walking.is_the_vault(&target) {
        return false;
    }

    if walking.reaches_a_root(&target) {
        tracing::debug!(
            path = %path.display(),
            target = %target.display(),
            "stepping past a link into a library root, which the walk reads by its own path"
        );
        return false;
    }

    if visited
        .targets
        .iter()
        .any(|walked| target.starts_with(walked))
    {
        tracing::debug!(
            path = %path.display(),
            "stepping past a link to a directory this walk has already been down"
        );
        return false;
    }

    visited.targets.insert(target);
    true
}

struct Walking<'a> {
    known: &'a Known,
    root: &'a Root,
    registered: &'a [PathBuf],
    options: &'a ScanOptions,
    progress: &'a ScanProgress,
    work: &'a Sender<Job>,
    vault: Option<&'a Path>,
    observer: Option<&'a dyn ScanObserver>,
}

impl Walking<'_> {
    fn reaching(&self, file: &Path) {
        if let Some(observer) = self.observer {
            observer.reaching(file);
        }
    }

    fn reaches_a_root(&self, target: &Path) -> bool {
        self.registered
            .iter()
            .any(|root| target.starts_with(root) || root.starts_with(target))
    }

    fn is_the_vault(&self, directory: &Path) -> bool {
        let inside = self.vault.is_some_and(|vault| directory.starts_with(vault));

        if inside {
            tracing::debug!(
                path = %directory.display(),
                "stepping past the vault, whose objects the catalog names by the rows they came from"
            );
        }
        inside
    }
}

fn directory_of(
    walking: &Walking<'_>,
    sheets: &[(PathBuf, Metadata)],
    audio: &[(PathBuf, Metadata)],
    claimed_from_above: &mut AHashSet<PathBuf>,
) -> Result<bool> {
    let mut claimed = AHashSet::new();
    let mut below: AHashMap<PathBuf, Vec<(PathBuf, Metadata)>> = AHashMap::new();

    for (path, metadata) in sheets {
        if walking.progress.is_cancelled() {
            return Ok(false);
        }

        let Some(folder) = path.parent() else {
            continue;
        };
        let sheet = match heard_sheet(path) {
            Heard::Sheet(sheet) => sheet,
            Heard::Blank => continue,

            Heard::Unreadable => {
                if !keep_the_cuts_in(walking, folder, &mut claimed, claimed_from_above) {
                    return Ok(false);
                }

                continue;
            }
        };
        let touched = metadata.modified().unwrap_or(UNIX_EPOCH);

        for cut in sheet
            .files
            .iter()
            .filter(|cut| cut.audio_tracks().next().is_some())
        {
            let within = the_folder_a_cue_names(folder, &cut.named);
            let beside = within == folder;
            let candidates = if beside {
                audio
            } else {
                below
                    .entry(within)
                    .or_insert_with_key(|within| audio_below(walking, within))
                    .as_slice()
            };
            let Some(held) = the_one_a_cue_names(&cut.named, named_in(candidates)) else {
                tracing::debug!(
                    sheet = %path.display(),
                    file = %cut.named,
                    "a cue sheet names a file that is not where it says"
                );
                continue;
            };

            if claimed_from_above.contains(&held.0) {
                tracing::debug!(
                    sheet = %path.display(),
                    file = %held.0.display(),
                    "a cue sheet names a file a sheet in a folder above already cuts"
                );
                continue;
            }

            if claimed.contains(&held.0) {
                tracing::debug!(
                    sheet = %path.display(),
                    file = %held.0.display(),
                    "a cue sheet names a file a sheet before it in its folder already cuts"
                );
                continue;
            }

            if beside {
                claimed.insert(held.0.clone());
            } else {
                claimed_from_above.insert(held.0.clone());
            }

            if !sheet_job(walking, cut, path, held, touched)? {
                return Ok(false);
            }
        }
    }

    for (path, metadata) in audio {
        if walking.progress.is_cancelled() {
            return Ok(false);
        }

        if claimed.contains(path) || claimed_from_above.remove(path) {
            continue;
        }

        if !whole_file_job(walking, path, metadata)? {
            return Ok(false);
        }
    }
    Ok(true)
}

fn audio_below(walking: &Walking<'_>, folder: &Path) -> Vec<(PathBuf, Metadata)> {
    if walking.is_the_vault(folder) {
        return Vec::new();
    }

    let Ok(entries) = fs::read_dir(folder) else {
        return Vec::new();
    };

    entries
        .flatten()
        .filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_file()))
        .map(|entry| naming::composed(entry.path()))
        .filter(|path| is_audio(path) && !is_passed_over(path))
        .filter_map(|path| {
            let metadata = fs::metadata(&path).ok()?;
            metadata.is_file().then_some((path, metadata))
        })
        .collect()
}

fn sheet_job(
    walking: &Walking<'_>,
    cut: &CueFile,
    sheet: &Path,
    held: &(PathBuf, Metadata),
    touched: SystemTime,
) -> Result<bool> {
    let Walking {
        known,
        root,
        options,
        progress,
        work,
        ..
    } = walking;
    let (file, metadata) = held;
    let tracks = cut.audio_tracks().count();

    walking.reaching(file);

    progress
        .discovered
        .fetch_add(tracks as u64, Ordering::Relaxed);

    let text = store::path_text(file);

    let file_size = metadata.len();
    let modified = metadata.modified().unwrap_or(UNIX_EPOCH);

    let rows = known.rows(&text);
    let unchanged = rows.len() == tracks
        && rows
            .iter()
            .all(|held| held.unchanged(file_size, modified, Some(touched)));

    if options.incremental && unchanged {
        for held in rows {
            if work.send(Job::Known(held.id)).is_err() {
                return Ok(false);
            }
        }

        return Ok(true);
    }

    let mut existing: Vec<Option<TrackId>> = rows.iter().map(|held| Some(held.id)).collect();

    existing.resize(tracks, None);

    let job = Job::Sheet(Box::new(SheetCandidate {
        root_id: root.id,
        sleeve: sleeve(sheet, &root.path),
        sheet: sheet.to_path_buf(),
        file: file.clone(),
        cut: cut.clone(),
        existing,
        file_size,
        modified,
        sheet_modified: touched,
    }));
    Ok(work.send(job).is_ok())
}

fn whole_file_job(walking: &Walking<'_>, path: &Path, metadata: &Metadata) -> Result<bool> {
    walking.reaching(path);

    let Walking {
        known,
        root,
        options,
        progress,
        work,
        ..
    } = walking;

    progress.discovered.fetch_add(1, Ordering::Relaxed);

    let text = store::path_text(path);

    let file_size = metadata.len();
    let modified = metadata.modified().unwrap_or(UNIX_EPOCH);

    let rows = known.rows(&text);
    let unchanged = !rows.is_empty()
        && rows
            .iter()
            .all(|held| held.unchanged(file_size, modified, None));

    if options.incremental && unchanged {
        rows_past_the_first(progress, rows.len());

        for held in rows {
            if work.send(Job::Known(held.id)).is_err() {
                return Ok(false);
            }
        }

        return Ok(true);
    }

    let job = Job::Probe(Box::new(Candidate {
        root_id: root.id,
        path: path.to_path_buf(),
        sleeve: sleeve(path, &root.path),
        existing: rows.iter().map(|held| Some(held.id)).collect(),
        file_size,
        modified,
    }));
    Ok(work.send(job).is_ok())
}

fn rows_past_the_first(progress: &ScanProgress, rows: usize) {
    progress
        .discovered
        .fetch_add(rows.saturating_sub(1) as u64, Ordering::Relaxed);
}

pub(crate) fn sleeve(path: &Path, root: &Path) -> Option<PathBuf> {
    let folder = path.parent()?;

    if folder == root {
        return None;
    }

    let one_disc = folder
        .file_name()
        .and_then(OsStr::to_str)
        .and_then(disc_in_folder)
        .is_some();

    if one_disc {
        return folder
            .parent()
            .filter(|up| *up != root)
            .map(Path::to_path_buf);
    }

    Some(folder.to_path_buf())
}

const SPELLINGS: [&str; 10] = [
    "cd", "disc", "disco", "disk", "disque", "dysk", "platte", "schijf", "skiva", "диск",
];

const ONES: [(&str, &str); 9] = [
    ("one", "first"),
    ("two", "second"),
    ("three", "third"),
    ("four", "fourth"),
    ("five", "fifth"),
    ("six", "sixth"),
    ("seven", "seventh"),
    ("eight", "eighth"),
    ("nine", "ninth"),
];
const TEENS: [(&str, &str); 10] = [
    ("ten", "tenth"),
    ("eleven", "eleventh"),
    ("twelve", "twelfth"),
    ("thirteen", "thirteenth"),
    ("fourteen", "fourteenth"),
    ("fifteen", "fifteenth"),
    ("sixteen", "sixteenth"),
    ("seventeen", "seventeenth"),
    ("eighteen", "eighteenth"),
    ("nineteen", "nineteenth"),
];
const TENS: [(&str, &str); 8] = [
    ("twenty", "twentieth"),
    ("thirty", "thirtieth"),
    ("forty", "fortieth"),
    ("fifty", "fiftieth"),
    ("sixty", "sixtieth"),
    ("seventy", "seventieth"),
    ("eighty", "eightieth"),
    ("ninety", "ninetieth"),
];

pub fn disc_in_folder(name: &str) -> Option<NonZeroU32> {
    let folded = numerals::plainly(name);
    numbered_after_the_word(&folded).or_else(|| named_before_the_word(&folded))
}

fn numbered_after_the_word(folded: &str) -> Option<NonZeroU32> {
    let beyond = SPELLINGS
        .iter()
        .filter_map(|spelling| folded.strip_prefix(spelling))
        .min_by_key(|beyond| beyond.len())?;
    let numbered = beyond.trim_start_matches(SEPARATORS);

    if numbered.is_empty() {
        return None;
    }

    if numbered.bytes().all(|digit| digit.is_ascii_digit()) {
        return numbered.parse().ok();
    }

    if numbered.len() == beyond.len() {
        return None;
    }

    counted(numbered).or_else(|| numbered_elsewhere(numbered))
}

fn numbered_elsewhere(word: &str) -> Option<NonZeroU32> {
    numerals::ELSEWHERE.cardinal(word)
}

fn named_before_the_word(folded: &str) -> Option<NonZeroU32> {
    [
        ordinal_at_the_front(folded),
        ordinal_elsewhere_at_the_front(folded),
    ]
    .into_iter()
    .flatten()
    .find_map(|(number, beyond)| {
        let spelling = beyond.trim_start_matches(SEPARATORS);
        let separated = spelling.len() != beyond.len();
        (separated && SPELLINGS.contains(&spelling)).then_some(number)
    })
}

fn counted(word: &str) -> Option<NonZeroU32> {
    if let Some(number) = counted_whole(word) {
        return Some(number);
    }

    let (tens, ones) = word.split_once(SEPARATORS)?;
    let tens = cardinal_of(&TENS, tens, tens_number)?;
    let ones = cardinal_of(&ONES, ones.trim_start_matches(SEPARATORS), ones_number)?;

    Some(numbering(tens.get() + ones.get()))
}

fn counted_whole(word: &str) -> Option<NonZeroU32> {
    cardinal_of(&ONES, word, ones_number)
        .or_else(|| cardinal_of(&TEENS, word, teens_number))
        .or_else(|| cardinal_of(&TENS, word, tens_number))
}

fn ordinal_at_the_front(folded: &str) -> Option<(NonZeroU32, &str)> {
    tens_and_ones_at_the_front(folded)
        .or_else(|| ordinal_at(&TENS, folded, tens_number))
        .or_else(|| ordinal_at(&TEENS, folded, teens_number))
        .or_else(|| ordinal_at(&ONES, folded, ones_number))
}

fn ordinal_elsewhere_at_the_front(folded: &str) -> Option<(NonZeroU32, &str)> {
    numerals::ELSEWHERE.ordinal_at_the_front(folded)
}

fn tens_and_ones_at_the_front(folded: &str) -> Option<(NonZeroU32, &str)> {
    let (tens, beyond) = cardinal_at(&TENS, folded, tens_number)?;
    let joined = beyond.trim_start_matches(SEPARATORS);

    if joined.len() == beyond.len() {
        return None;
    }

    let (ones, beyond) = ordinal_at(&ONES, joined, ones_number)?;
    Some((numbering(tens.get() + ones.get()), beyond))
}

fn cardinal_of(
    table: &[(&str, &str)],
    word: &str,
    number: fn(usize) -> NonZeroU32,
) -> Option<NonZeroU32> {
    table
        .iter()
        .position(|(cardinal, _)| *cardinal == word)
        .map(number)
}

fn cardinal_at<'a>(
    table: &[(&str, &str)],
    folded: &'a str,
    number: fn(usize) -> NonZeroU32,
) -> Option<(NonZeroU32, &'a str)> {
    table
        .iter()
        .enumerate()
        .find_map(|(place, (cardinal, _))| Some((number(place), folded.strip_prefix(cardinal)?)))
}

fn ordinal_at<'a>(
    table: &[(&str, &str)],
    folded: &'a str,
    number: fn(usize) -> NonZeroU32,
) -> Option<(NonZeroU32, &'a str)> {
    table
        .iter()
        .enumerate()
        .find_map(|(place, (_, ordinal))| Some((number(place), folded.strip_prefix(ordinal)?)))
}

fn ones_number(place: usize) -> NonZeroU32 {
    numbering(place as u32 + 1)
}

fn teens_number(place: usize) -> NonZeroU32 {
    numbering(place as u32 + TEENS_BEGIN)
}

fn tens_number(place: usize) -> NonZeroU32 {
    numbering((place as u32 + TENS_BEGIN) * TEN)
}

fn numbering(count: u32) -> NonZeroU32 {
    NonZeroU32::MIN.saturating_add(count.saturating_sub(1))
}

const TEN: u32 = 10;
const TEENS_BEGIN: u32 = 10;
const TENS_BEGIN: u32 = 2;

pub(crate) fn is_a_sheet(path: &Path) -> bool {
    path.extension()
        .and_then(|extension| extension.to_str())
        .is_some_and(|extension| extension.eq_ignore_ascii_case(SHEET_EXTENSION))
}

enum Heard {
    Sheet(CueSheet),
    Blank,
    Unreadable,
}

pub(crate) fn read_sheet(path: &Path) -> Option<CueSheet> {
    match heard_sheet(path) {
        Heard::Sheet(sheet) => Some(sheet),
        Heard::Blank | Heard::Unreadable => None,
    }
}

fn heard_sheet(path: &Path) -> Heard {
    let held = match fs::metadata(path) {
        Ok(held) => held,
        Err(error) => return unheard(path, &error),
    };

    if held.len() > LARGEST_SHEET_ON_DISC {
        tracing::warn!(
            path = %path.display(),
            bytes = held.len(),
            "skipping a cue sheet larger than one is read as being"
        );
        return Heard::Unreadable;
    }

    let bytes = match fs::read(path) {
        Ok(bytes) => bytes,
        Err(error) => return unheard(path, &error),
    };

    if bytes.is_empty() {
        tracing::debug!(path = %path.display(), "a cue sheet read as empty");
        return Heard::Unreadable;
    }

    let sheet = read_cue(&bytes);
    if sheet.is_empty() {
        Heard::Blank
    } else {
        Heard::Sheet(sheet)
    }
}

fn unheard(path: &Path, error: &io::Error) -> Heard {
    if error.kind() == io::ErrorKind::NotFound {
        return Heard::Blank;
    }

    tracing::warn!(%error, path = %path.display(), "keeping what a cue sheet cut, which could not be read");
    Heard::Unreadable
}

fn keep_the_cuts_in(
    walking: &Walking<'_>,
    folder: &Path,
    claimed: &mut AHashSet<PathBuf>,
    claimed_from_above: &mut AHashSet<PathBuf>,
) -> bool {
    for Cut { file, placed, rows } in walking.known.cuts_in(folder) {
        match placed {
            Placed::Beside => claimed.insert(file),
            Placed::Below => claimed_from_above.insert(file),
        };

        if !rows
            .into_iter()
            .all(|id| walking.work.send(Job::Unread(id)).is_ok())
        {
            return false;
        }
    }
    true
}

fn named_in<T>(audio: &[(PathBuf, T)]) -> impl Iterator<Item = (&(PathBuf, T), &str)> {
    audio
        .iter()
        .filter_map(|held| Some((held, held.0.file_name()?.to_str()?)))
}

pub(crate) fn claimed_beside<'a>(named: &str, files: &'a [PathBuf]) -> Option<&'a PathBuf> {
    the_best_a_cue_names(files.iter().map(|file| {
        let naming = file
            .file_name()
            .and_then(|held| held.to_str())
            .and_then(|held| CueNaming::of(named, held))
            .filter(|naming| *naming != CueNaming::ByStem || is_audio(file));
        (file, naming)
    }))
}

pub(crate) fn is_passed_over(path: &Path) -> bool {
    path.file_name()
        .and_then(|name| name.to_str())
        .is_some_and(|name| {
            name.starts_with(HIDDEN_BEGINS)
                || SYSTEM_FOLDERS
                    .iter()
                    .any(|folder| name.eq_ignore_ascii_case(folder))
        })
}

pub(crate) fn is_audio(path: &Path) -> bool {
    path.extension()
        .and_then(|extension| extension.to_str())
        .is_some_and(|extension| {
            let lowered = extension.to_ascii_lowercase();
            AUDIO_EXTENSIONS.contains(&lowered.as_str())
        })
}

fn probe_all(work: &Receiver<Job>, done: &Sender<Outcome>, progress: &ScanProgress) {
    let sources = Sources::local();

    for job in work {
        if progress.is_cancelled() {
            return;
        }

        let outcomes = match job {
            Job::Known(id) => vec![Outcome::Seen(id)],
            Job::Unread(id) => vec![Outcome::Kept(id)],
            Job::Probe(candidate) => match read_candidate(&sources, &candidate) {
                Ok(records) => {
                    rows_past_the_first(progress, records.len());
                    records
                        .into_iter()
                        .map(|record| Outcome::Store(Box::new(record)))
                        .collect()
                }

                Err(error) => {
                    let failure = Failure::of(&error);

                    tracing::debug!(%error, ?failure, path = %candidate.path.display(), "keeping what the catalog holds of a file that would not probe");
                    progress.failed.add(failure, 1);
                    progress.processed.fetch_add(1, Ordering::Relaxed);
                    kept(&candidate.existing)
                }
            },
            Job::Sheet(candidate) => match read_cut(&sources, &candidate) {
                Ok(records) => records
                    .into_iter()
                    .map(|record| Outcome::Store(Box::new(record)))
                    .collect(),

                Err(error) => {
                    let tracks = candidate.cut.audio_tracks().count() as u64;
                    let failure = Failure::of(&error);

                    tracing::debug!(%error, ?failure, sheet = %candidate.sheet.display(), "keeping what the catalog holds of a cue sheet whose file would not probe");
                    progress.failed.add(failure, tracks);
                    progress.processed.fetch_add(tracks, Ordering::Relaxed);
                    kept(&candidate.existing)
                }
            },
        };

        for outcome in outcomes {
            if done.send(outcome).is_err() {
                return;
            }
        }
    }
}

fn kept(existing: &[Option<TrackId>]) -> Vec<Outcome> {
    existing
        .iter()
        .flatten()
        .copied()
        .map(Outcome::Kept)
        .collect()
}

struct Cutting<'a> {
    root_id: i64,
    path: &'a Path,
    sleeve: &'a Option<PathBuf>,
    existing: &'a [Option<TrackId>],
    file_size: u64,
    modified: SystemTime,
    sheet_modified: Option<SystemTime>,
}

fn cut_into_rows(
    cutting: &Cutting<'_>,
    cut: &CueFile,
    info: &MediaInfo,
    embeds_a_picture: bool,
) -> Vec<TrackRecord> {
    let rate = info.spec.rate;
    let codec = Codec::from_id(info.codec);
    let mut records = Vec::new();

    for (held, (index, track)) in cut.audio_tracks().enumerate() {
        let Some(span) = cut.span_of(index, rate, info.duration) else {
            continue;
        };

        records.push(TrackRecord {
            root_id: cutting.root_id,
            path: cutting.path.to_path_buf(),
            sleeve: cutting.sleeve.clone(),
            existing: cutting.existing.get(held).copied().flatten(),
            file_size: cutting.file_size,
            modified: cutting.modified,
            sheet_modified: cutting.sheet_modified,
            spec: info.spec,
            codec,
            duration: span.frames(),
            span: Some(span),
            tags: track.titled(),
            embeds_a_picture,
            named_by_its_stem: false,
            numbered_by_its_stem: false,
            packets: None,
            walked: info.walked.clone(),
        });
    }

    records
}

fn probed(sources: &Sources, path: &Path) -> resonate_codec::Result<Scanned> {
    probe_scanned(sources, &MediaLocation::local(path))
}

fn read_cut(sources: &Sources, candidate: &SheetCandidate) -> Result<Vec<TrackRecord>> {
    let Scanned {
        info,
        carries_a_picture: embeds_a_picture,
        ..
    } = probed(sources, &candidate.file).map_err(|source| Error::Tags {
        path: candidate.file.clone(),
        source: Box::new(source),
    })?;

    Ok(cut_into_rows(
        &Cutting {
            root_id: candidate.root_id,
            path: &candidate.file,
            sleeve: &candidate.sleeve,
            existing: &candidate.existing,
            file_size: candidate.file_size,
            modified: candidate.modified,
            sheet_modified: Some(candidate.sheet_modified),
        },
        &candidate.cut,
        &info,
        embeds_a_picture,
    ))
}

fn names_the_same_title(tagged: Option<&str>, parsed: &str) -> bool {
    match tagged {
        None => true,
        Some(tagged) => stripped_title(tagged) == stripped_title(parsed),
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct NamedByTheFile {
    pub title: bool,
    pub artist: bool,
}

pub fn named_by_the_file(file_name: &str, tags: &mut TagSet) -> NamedByTheFile {
    let path = Path::new(file_name);
    let tagged_title = tags.title.is_some();
    let tagged_artist = tags.artist.is_some();

    name_from_stem(path, tags);

    if tags.title.is_none() {
        tags.title = path
            .file_stem()
            .map(|stem| stem.to_string_lossy().into_owned());
    }

    NamedByTheFile {
        title: !tagged_title && tags.title.is_some(),
        artist: !tagged_artist && tags.artist.is_some(),
    }
}

#[derive(Clone, Copy, Default)]
struct Stemmed {
    named: bool,
    numbered: bool,
}

fn name_from_stem(path: &Path, tags: &mut TagSet) -> Stemmed {
    let mut stemmed = Stemmed::default();

    if tags.title.is_some() && tags.artist.is_some() {
        return stemmed;
    }

    let Some(stem) = path.file_stem() else {
        return stemmed;
    };
    let Some(named) = stem::read(&stem.to_string_lossy()) else {
        return stemmed;
    };

    if tags.artist.is_none() && names_the_same_title(tags.title.as_deref(), &named.title) {
        stemmed.named |= named.artist.is_some();
        tags.artist = named.artist;
    }

    if tags.track_number.is_none() {
        stemmed.numbered = named.track_number.is_some();
        tags.track_number = named.track_number;
    }

    if tags.title.is_none() {
        tags.title = Some(named.title);
        stemmed.named = true;
    }
    stemmed
}

fn read_candidate(sources: &Sources, candidate: &Candidate) -> Result<Vec<TrackRecord>> {
    let Scanned {
        mut info,
        carries_a_picture: embeds_a_picture,
        packets,
    } = probed(sources, &candidate.path).map_err(|source| Error::Tags {
        path: candidate.path.clone(),
        source: Box::new(source),
    })?;

    let cutting = Cutting {
        root_id: candidate.root_id,
        path: &candidate.path,
        sleeve: &candidate.sleeve,
        existing: &candidate.existing,
        file_size: candidate.file_size,
        modified: candidate.modified,
        sheet_modified: None,
    };

    if let Some(cut) = info
        .cue
        .as_ref()
        .filter(|cut| cut.audio_tracks().next().is_some())
    {
        return Ok(cut_into_rows(&cutting, cut, &info, embeds_a_picture));
    }

    let stemmed = name_from_stem(&candidate.path, &mut info.tags);

    Ok(vec![TrackRecord {
        root_id: candidate.root_id,
        path: candidate.path.clone(),
        sleeve: candidate.sleeve.clone(),
        existing: candidate.existing.first().copied().flatten(),
        file_size: candidate.file_size,
        modified: candidate.modified,
        sheet_modified: None,
        spec: info.spec,
        codec: Codec::from_id(info.codec),
        duration: info.duration,
        span: None,
        tags: info.tags,
        embeds_a_picture,
        named_by_its_stem: stemmed.named,
        numbered_by_its_stem: stemmed.numbered,
        packets,
        walked: info.walked,
    }])
}

struct Writing<'a> {
    extract_cover_art: bool,
    progress: &'a ScanProgress,
    generation: i64,
    mounting: &'a volumes::Mounting,
    covers_through: &'a Sources,
}

struct Written {
    reached: store::Reached,
    arrived: Vec<Arrival>,
}

struct Arrival {
    root_id: i64,
    path: PathBuf,
}

fn write_all(inner: &Inner, writing: &Writing<'_>, done: &Receiver<Outcome>) -> Result<Written> {
    let mut cache = Cache::default();
    let mut batch = Vec::with_capacity(BATCH);
    let mut reached = Vec::new();
    let mut arrived = Vec::new();

    for outcome in done {
        batch.push(outcome);

        if batch.len() >= BATCH {
            commit(
                inner,
                writing,
                &mut cache,
                &mut batch,
                &mut reached,
                &mut arrived,
            )?;
        }
    }

    commit(
        inner,
        writing,
        &mut cache,
        &mut batch,
        &mut reached,
        &mut arrived,
    )?;
    Ok(Written {
        reached: store::Reached::of(reached),
        arrived,
    })
}

fn commit(
    inner: &Inner,
    writing: &Writing<'_>,
    cache: &mut Cache,
    batch: &mut Vec<Outcome>,
    reached: &mut Vec<i64>,
    arrived: &mut Vec<Arrival>,
) -> Result<()> {
    let Writing {
        extract_cover_art,
        progress,
        generation,
        mounting,
        covers_through,
    } = *writing;

    if batch.is_empty() {
        return Ok(());
    }

    let mut added = 0;
    let mut updated = 0;

    for outcome in batch.iter() {
        if let Outcome::Seen(id) | Outcome::Kept(id) = outcome {
            reached.push(id.get() as i64);
        }
    }

    let stores = batch
        .iter()
        .any(|outcome| matches!(outcome, Outcome::Store(_)));

    if stores {
        let unnoted = mounting.unnoted();

        inner.write(|transaction| {
            volumes::note(transaction, &unnoted)?;

            for outcome in batch.iter_mut() {
                match outcome {
                    Outcome::Seen(_) | Outcome::Kept(_) => {}

                    Outcome::Store(record) => {
                        crate::synced::recover_received(transaction, record)?;

                        let stored = store::apply(
                            transaction,
                            cache,
                            record,
                            generation,
                            extract_cover_art,
                        )?;

                        if !stored {
                            continue;
                        }
                        if record.existing.is_some() {
                            updated += 1;
                        } else {
                            let (span_start, _) = store::span_columns(record.span);

                            moves::note_the_arrival(
                                transaction,
                                &record.path,
                                span_start,
                                generation,
                            )?;
                            arrived.push(Arrival {
                                root_id: record.root_id,
                                path: record.path.clone(),
                            });
                            added += 1;
                        }
                    }
                }
            }
            Ok(())
        })?;

        let covers = cache.take_owed_covers().read_through(covers_through);

        if !covers.is_empty() {
            inner.write(|transaction| store::land_covers(transaction, cache, covers))?;
        }
    }

    let counted = batch.iter().filter(|outcome| outcome.is_counted()).count();

    progress
        .processed
        .fetch_add(counted as u64, Ordering::Relaxed);
    progress.added.fetch_add(added, Ordering::Relaxed);
    progress.updated.fetch_add(updated, Ordering::Relaxed);
    batch.clear();
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_folder_spelling_one_disc_of_a_set_answers_with_the_number_it_spells() {
        let spelt = |name: &str| disc_in_folder(name).map(NonZeroU32::get);

        assert_eq!(spelt("CD1"), Some(1));
        assert_eq!(spelt("Disc 2"), Some(2));
        assert_eq!(spelt("disk-03"), Some(3));
        assert_eq!(spelt("  cd_11  "), Some(11));
        assert_eq!(spelt("DISC.4"), Some(4));

        assert_eq!(spelt("The Lighthouse"), None);
        assert_eq!(spelt("cd"), None);
        assert_eq!(spelt("Discography"), None);
    }

    #[test]
    fn a_disc_numbered_in_words_is_read_either_side_of_the_word_it_numbers() {
        let spelt = |name: &str| disc_in_folder(name).map(NonZeroU32::get);

        assert_eq!(spelt("CD Two"), Some(2));
        assert_eq!(spelt("Disc One"), Some(1));
        assert_eq!(spelt("disk_three"), Some(3));
        assert_eq!(spelt("DISC-TWELVE"), Some(12));
        assert_eq!(spelt("cd twenty"), Some(20));

        assert_eq!(spelt("Second Disc"), Some(2));
        assert_eq!(spelt("First CD"), Some(1));
        assert_eq!(spelt("  third-disk  "), Some(3));
        assert_eq!(spelt("TWELFTH.DISC"), Some(12));
    }

    #[test]
    fn a_disc_past_twenty_is_read_from_the_two_words_that_number_it() {
        let spelt = |name: &str| disc_in_folder(name).map(NonZeroU32::get);

        assert_eq!(spelt("Disc Twenty One"), Some(21));
        assert_eq!(spelt("CD twenty-one"), Some(21));
        assert_eq!(spelt("disk_thirty_two"), Some(32));
        assert_eq!(spelt("DISC.FORTY.FIVE"), Some(45));
        assert_eq!(spelt("cd ninety nine"), Some(99));
        assert_eq!(spelt("cd sixty"), Some(60));

        assert_eq!(spelt("Twenty-First Disc"), Some(21));
        assert_eq!(spelt("FORTY-SECOND.CD"), Some(42));
        assert_eq!(spelt("Fiftieth Disc"), Some(50));
        assert_eq!(spelt("ninety ninth disk"), Some(99));

        assert_eq!(spelt("Disc Twenty Bonus"), None);
        assert_eq!(spelt("Disc One Hundred"), None);
        assert_eq!(spelt("Twenty Disc"), None);
        assert_eq!(spelt("Twentyfirst Disc"), None);
    }

    #[test]
    fn a_disc_is_read_by_the_word_every_language_files_it_under() {
        let spelt = |name: &str| disc_in_folder(name).map(NonZeroU32::get);

        assert_eq!(spelt("Disque 2"), Some(2));
        assert_eq!(spelt("Disco 3"), Some(3));
        assert_eq!(spelt("Platte 4"), Some(4));
        assert_eq!(spelt("Schijf 5"), Some(5));
        assert_eq!(spelt("Skiva-6"), Some(6));
        assert_eq!(spelt("dysk_7"), Some(7));
        assert_eq!(spelt("Диск 8"), Some(8));
    }

    #[test]
    fn a_disc_numbered_in_another_language_is_the_same_disc() {
        let spelt = |name: &str| disc_in_folder(name).map(NonZeroU32::get);

        assert_eq!(spelt("Disc Un"), Some(1));
        assert_eq!(spelt("CD Dos"), Some(2));
        assert_eq!(spelt("Disque Deux"), Some(2));
        assert_eq!(spelt("Disco Tre"), Some(3));
        assert_eq!(spelt("CD Vier"), Some(4));
        assert_eq!(spelt("Platte Fünf"), Some(5));
        assert_eq!(spelt("Schijf Twaalf"), Some(12));
        assert_eq!(spelt("Disco Zwölf"), Some(12));
    }

    #[test]
    fn a_disc_named_by_an_ordinal_in_another_language_is_the_same_disc() {
        let spelt = |name: &str| disc_in_folder(name).map(NonZeroU32::get);

        assert_eq!(spelt("Zweite CD"), Some(2));
        assert_eq!(spelt("Erste Platte"), Some(1));
        assert_eq!(spelt("Deuxième disque"), Some(2));
        assert_eq!(spelt("Premier Disque"), Some(1));
        assert_eq!(spelt("Primer Disco"), Some(1));
        assert_eq!(spelt("Primera-CD"), Some(1));
        assert_eq!(spelt("Secondo Disco"), Some(2));
        assert_eq!(spelt("Tweede Schijf"), Some(2));
        assert_eq!(spelt("Terceiro Disco"), Some(3));
        assert_eq!(spelt("Zwölfte CD"), Some(12));
        assert_eq!(spelt("Zweitedisc"), None);
        assert_eq!(spelt("Zweite CD Bonus"), None);
        assert_eq!(spelt("Prima Donna"), None);
    }

    #[test]
    fn a_disc_noun_is_read_at_its_longest_so_a_longer_one_is_not_cut_short() {
        let spelt = |name: &str| disc_in_folder(name).map(NonZeroU32::get);

        assert_eq!(
            spelt("Disco 2"),
            Some(2),
            "the shorter noun was stripped and left a letter before the number"
        );
        assert_eq!(spelt("Discovery"), None);
        assert_eq!(spelt("Disconnected"), None);
        assert_eq!(spelt("Discography"), None);
    }

    #[test]
    fn a_disc_past_twelve_is_composed_in_every_language_it_is_numbered_in() {
        let spelt = |name: &str| disc_in_folder(name).map(NonZeroU32::get);

        assert_eq!(spelt("Disque Treize"), Some(13));
        assert_eq!(spelt("Disque Vingt-et-un"), Some(21));
        assert_eq!(spelt("Disco Treinta y Uno"), Some(31));
        assert_eq!(spelt("Disco Ventidue"), Some(22));
        assert_eq!(spelt("CD Einundzwanzig"), Some(21));
        assert_eq!(spelt("Schijf Dertien"), Some(13));
        assert_eq!(spelt("Disco Vinte e Dois"), Some(22));

        assert_eq!(spelt("Dreizehnte CD"), Some(13));
        assert_eq!(spelt("Vingt-et-unième Disque"), Some(21));
        assert_eq!(spelt("Vigésimo Primero Disco"), Some(21));
        assert_eq!(spelt("Ventunesimo Disco"), Some(21));
        assert_eq!(spelt("Twintigste Schijf"), Some(20));
        assert_eq!(spelt("Décimo Terceiro Disco"), Some(13));

        assert_eq!(spelt("Disco Treinta y Uno Bonus"), None);
        assert_eq!(spelt("Vigésimo Disco Primero"), None);
    }

    #[test]
    fn a_word_run_together_with_the_one_beside_it_names_no_disc() {
        let spelt = |name: &str| disc_in_folder(name).map(NonZeroU32::get);

        assert_eq!(spelt("Discone"), None);
        assert_eq!(spelt("seconddisc"), None);
        assert_eq!(spelt("Discovery"), None);
        assert_eq!(spelt("Disconnected"), None);
        assert_eq!(spelt("Second Disc Bonus"), None);
        assert_eq!(spelt("CD One Bonus"), None);
        assert_eq!(spelt("One"), None);
        assert_eq!(spelt("First"), None);
    }
}
