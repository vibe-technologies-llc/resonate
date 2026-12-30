use std::{
    collections::VecDeque,
    fs, mem,
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    thread,
    time::SystemTime,
};

use ahash::AHashMap;
use resonate_codec::{
    CoverArt, ImageFormat, Pictured, Picturing, Popularity, Rated, Standing, TagEdit, TagField,
    TagSet, TagSink, Writing,
};
use resonate_core::{AlbumId, Feel, MediaLocation, MusicalKey, Tempo, TrackId};
use rusqlite::{OptionalExtension as _, Transaction, params};

use crate::{
    Library, StoreOp,
    error::{Error, Result},
    organise,
    paged::{Paging, ROWS_A_PAGE},
    pass::{Cancelling, PassHandle, PassKind, RetagHandle},
    sheeted::{self, KeptSheet, SheetWrite},
    store, words,
};

#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq)]
pub enum Unwritten {
    Cut,
    Vaulted,
    Unsupported,
    Unreadable,
    Refused,
    Unconfirmed,
    SheetChanged,
    NoLyricsKept,
    NothingMeasured,
}

impl Unwritten {
    pub const fn is_a_failure(self) -> bool {
        matches!(self, Self::Unreadable | Self::Refused | Self::Unconfirmed)
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Cut => words::retag::cut(),
            Self::Vaulted => words::retag::vaulted(),
            Self::Unsupported => words::retag::unsupported(),
            Self::Unreadable => words::retag::unreadable(),
            Self::Refused => words::retag::refused(),
            Self::Unconfirmed => words::retag::unconfirmed(),
            Self::SheetChanged => words::retag::sheet_changed(),
            Self::NoLyricsKept => words::retag::no_lyrics_kept(),
            Self::NothingMeasured => words::retag::nothing_measured(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PassedOver {
    pub path: PathBuf,
    pub why: Unwritten,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Written {
    pub track: TrackId,
    pub path: PathBuf,
    pub edits: Vec<TagEdit>,
    pub taken: Vec<TagField>,
    pub picture: Option<Arc<CoverArt>>,
    pub unpictured: bool,
    pub popularity: Option<Popularity>,
    pub was: Held,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Held {
    pub fields: Vec<(TagField, Option<String>)>,
    pub rated: Option<Rated>,
    pub picture: Option<Arc<CoverArt>>,
}

impl Held {
    fn of(tags: &TagSet, fields: impl IntoIterator<Item = TagField>, rated: Option<Rated>) -> Self {
        Self {
            fields: fields
                .into_iter()
                .map(|field| (field, field.read(tags)))
                .collect(),
            rated,
            picture: None,
        }
    }
}

impl Written {
    fn writing(&self) -> Writing<'_> {
        Writing {
            edits: &self.edits,
            taken: &self.taken,
            picture: self.picture.as_deref(),
            unpictured: self.unpictured,
            popularity: self.popularity,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Retagging {
    pub writes: Vec<Written>,
    pub sheets: Vec<SheetWrite>,
    pub passed_over: Vec<PassedOver>,
}

impl Retagging {
    fn pass_over(&mut self, path: &Path, why: Unwritten, progress: &RetagProgress) {
        RetagProgress::step(&progress.passed_over);
        self.passed_over.push(PassedOver {
            path: path.to_path_buf(),
            why,
        });
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RetagOptions {
    pub roots: Vec<PathBuf>,
    pub apply: bool,
    pub undo: bool,
    pub lyrics: Vec<TrackId>,
    pub tempo_and_key: Vec<TrackId>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct RetagStats {
    pub walked: u64,
    pub written: u64,
    pub fields: u64,
    pub pictures: u64,
    pub ratings: u64,
    pub unchanged: u64,
    pub passed_over: u64,
}

#[derive(Debug, Default)]
pub struct RetagProgress {
    walked: AtomicU64,
    written: AtomicU64,
    fields: AtomicU64,
    pictures: AtomicU64,
    ratings: AtomicU64,
    unchanged: AtomicU64,
    passed_over: AtomicU64,
    cancelled: AtomicBool,
}

impl RetagProgress {
    pub fn snapshot(&self) -> RetagStats {
        RetagStats {
            walked: self.walked.load(Ordering::Relaxed),
            written: self.written.load(Ordering::Relaxed),
            fields: self.fields.load(Ordering::Relaxed),
            pictures: self.pictures.load(Ordering::Relaxed),
            ratings: self.ratings.load(Ordering::Relaxed),
            unchanged: self.unchanged.load(Ordering::Relaxed),
            passed_over: self.passed_over.load(Ordering::Relaxed),
        }
    }

    pub fn cancel(&self) {
        self.cancelled.store(true, Ordering::Relaxed);
    }

    pub fn is_cancelled(&self) -> bool {
        self.cancelled.load(Ordering::Relaxed)
    }

    fn step(counter: &AtomicU64) {
        counter.fetch_add(1, Ordering::Relaxed);
    }
}

impl Cancelling for RetagProgress {
    fn cancel(&self) {
        RetagProgress::cancel(self);
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RetagSummary {
    pub stats: RetagStats,
    pub retagging: Retagging,
    pub cancelled: bool,
}

pub(crate) fn start(
    library: Library,
    tags: Arc<dyn TagSink>,
    options: RetagOptions,
) -> Result<RetagHandle> {
    let walking = library.walk_the_tree()?;
    let progress = Arc::new(RetagProgress::default());
    let owned = Arc::clone(&progress);

    walking.cancelled_by(Arc::clone(&progress) as Arc<dyn Cancelling>);

    let thread = thread::Builder::new()
        .name("resonate-retag".to_owned())
        .spawn(move || {
            let outcome = run(&library, tags.as_ref(), &options, &progress);

            drop(walking);
            outcome
        })
        .map_err(|source| Error::ThreadSpawn { source })?;

    Ok(PassHandle::of(PassKind::Retag, owned, thread))
}

fn run(
    library: &Library,
    tags: &dyn TagSink,
    options: &RetagOptions,
    progress: &RetagProgress,
) -> Result<RetagSummary> {
    let known = library.roots()?;

    for root in &options.roots {
        if !known.contains(root) {
            return Err(Error::NotARoot { path: root.clone() });
        }
    }

    if options.apply {
        organise::sweep_what_a_dead_writer_staged(library);
    }

    let mut noted = Noted::default();

    if options.undo {
        let kept = library.last_retag()?;
        let kept_sheets = library.last_resheet()?;
        let mut retagging = undone(library, &kept, tags, progress)?;
        let (sheets, unread) = sheeted::undone(&kept_sheets);

        progress
            .walked
            .fetch_add(kept_sheets.len() as u64, Ordering::Relaxed);
        retagging.sheets = sheets;

        for (sheet, why) in unread {
            retagging.pass_over(&sheet, why, progress);
        }

        noted.walking_back = Some(
            kept.into_iter()
                .map(|kept| (kept.path.clone(), kept))
                .collect(),
        );
        noted.walking_back_sheets = Some(
            kept_sheets
                .into_iter()
                .map(|kept| (kept.sheet.clone(), kept))
                .collect(),
        );
        noted.begun = true;

        if options.apply {
            let landed = apply(library, tags, &mut retagging, progress, &mut noted)?;
            let finished = retagging.passed_over.is_empty() && !progress.is_cancelled();

            library.retag_walked_back(&landed.files, &landed.sheets, finished)?;
        }

        return Ok(RetagSummary {
            stats: progress.snapshot(),
            retagging,
            cancelled: progress.is_cancelled(),
        });
    }

    if !options.lyrics.is_empty() || !options.tempo_and_key.is_empty() {
        let mut retagging = lyrics_planned(library, &options.lyrics, tags, progress)?;
        let felt = felt_planned(library, &options.tempo_and_key, tags, progress)?;

        retagging.writes.extend(felt.writes);
        retagging.passed_over.extend(felt.passed_over);

        if options.apply {
            apply(library, tags, &mut retagging, progress, &mut noted)?;
        }

        return Ok(RetagSummary {
            stats: progress.snapshot(),
            retagging,
            cancelled: progress.is_cancelled(),
        });
    }

    let totals = library.release_totals()?;
    let mut retagging = Retagging::default();
    let mut sleeve = Sleeve::default();
    let mut paging = Paging::by(ROWS_A_PAGE);

    while !progress.is_cancelled() {
        let Some(page) = paging.next(
            |after, at_most| library.tracks_to_tag_after(&options.roots, after, at_most, &totals),
            |row| row.path.as_path(),
        )?
        else {
            break;
        };

        let mut planned = planned(library, &page, tags, progress, &mut sleeve);

        if options.apply {
            apply(library, tags, &mut planned, progress, &mut noted)?;
        }

        for write in &mut planned.writes {
            write.was.picture = None;
        }

        retagging.writes.append(&mut planned.writes);
        retagging.sheets.append(&mut planned.sheets);
        retagging.passed_over.append(&mut planned.passed_over);
    }

    Ok(RetagSummary {
        stats: progress.snapshot(),
        retagging,
        cancelled: progress.is_cancelled(),
    })
}

#[derive(Clone, Debug)]
pub(crate) struct TrackToTag {
    pub id: TrackId,
    pub path: PathBuf,
    pub album_id: Option<AlbumId>,
    pub cut: bool,
    pub vaulted: bool,
    pub answered: bool,
    pub title: String,
    pub artist: Option<String>,
    pub artist_sort: Option<String>,
    pub artist_mbid: Option<String>,
    pub mbid: Option<String>,
    pub release_track_mbid: Option<String>,
    pub isrc: Option<String>,
    pub track_number: Option<u32>,
    pub disc_number: Option<u32>,
    pub album_answered: bool,
    pub album: Option<String>,
    pub album_artist_answered: bool,
    pub album_artist: Option<String>,
    pub album_artist_sort: Option<String>,
    pub album_artist_mbid: Option<String>,
    pub album_mbid: Option<String>,
    pub release_group: Option<String>,
    pub date: Option<String>,
    pub label: Option<String>,
    pub catalog_number: Option<String>,
    pub barcode: Option<String>,
    pub pressing_fitted: bool,
    pub pressing_counted: bool,
    pub track_total: Option<u32>,
    pub disc_total: Option<u32>,
    pub popularity: Popularity,
    pub span_start: u64,
    pub rate: u32,
    pub sheet_modified: Option<i64>,
}

#[derive(Default)]
struct Sleeve {
    album: Option<AlbumId>,
    picture: Option<Arc<CoverArt>>,
}

impl Sleeve {
    fn of(&mut self, library: &Library, album: AlbumId) -> Option<Arc<CoverArt>> {
        if self.album != Some(album) {
            self.album = Some(album);
            self.picture = match library.cover_art(album) {
                Ok(held) => held.map(Arc::new),

                Err(source) => {
                    tracing::warn!(
                        %source,
                        "an album's cover could not be read, so nothing is written from it"
                    );
                    None
                }
            };
        }

        self.picture.clone()
    }
}

fn planned(
    library: &Library,
    rows: &[TrackToTag],
    tags: &dyn TagSink,
    progress: &RetagProgress,
    sleeve: &mut Sleeve,
) -> Retagging {
    let mut retagging = Retagging::default();

    for group in rows.chunk_by(|one, next| one.path == next.path) {
        if progress.is_cancelled() {
            break;
        }

        RetagProgress::step(&progress.walked);

        if group.iter().any(|row| row.vaulted) {
            retagging.pass_over(&group[0].path, Unwritten::Vaulted, progress);
            continue;
        }

        let [row] = group else {
            sheet_planned(&mut retagging, group, progress);
            continue;
        };

        if row.cut {
            sheet_planned(&mut retagging, group, progress);
            continue;
        }

        if row.vaulted {
            retagging.pass_over(&row.path, Unwritten::Vaulted, progress);
            continue;
        }

        let location = MediaLocation::local(&row.path);

        if !tags.writes(&location) {
            retagging.pass_over(&row.path, Unwritten::Unsupported, progress);
            continue;
        }

        let sleeved = row
            .album_id
            .filter(|_| tags.holds_pictures(&location))
            .and_then(|album| sleeve.of(library, album));
        let picturing = match sleeved {
            Some(_) => Picturing::Copied,
            None => Picturing::Whether,
        };
        let standing = match tags.standing(&location, picturing) {
            Ok(standing) => standing,

            Err(source) => {
                tracing::debug!(
                    path = %row.path.display(),
                    %source,
                    "a file's own tags could not be read, so nothing is written to it"
                );
                retagging.pass_over(&row.path, Unwritten::Unreadable, progress);
                continue;
            }
        };

        let Standing {
            tagged: held,
            rated,
        } = standing;

        let edits = wanted(row, &held.tags);
        let (picture, replaced) = offered_picture(held.picture, sleeved);
        let (popularity, rated) = rated_otherwise(rated, &location, row.popularity);

        if edits.is_empty() && picture.is_none() && popularity.is_none() {
            RetagProgress::step(&progress.unchanged);
            continue;
        }

        let was = Held {
            picture: replaced,
            ..Held::of(
                &held.tags,
                edits.iter().map(|edit| edit.field),
                popularity.and(rated),
            )
        };

        retagging.writes.push(Written {
            track: row.id,
            path: row.path.clone(),
            edits,
            taken: Vec::new(),
            picture,
            unpictured: false,
            popularity,
            was,
        });
    }

    retagging
}

pub(crate) struct LyricsToTag {
    pub path: PathBuf,
    pub cut: bool,
    pub vaulted: bool,
    pub kept: Option<String>,
}

fn lyrics_planned(
    library: &Library,
    tracks: &[TrackId],
    tags: &dyn TagSink,
    progress: &RetagProgress,
) -> Result<Retagging> {
    let mut retagging = Retagging::default();

    for &track in tracks {
        if progress.is_cancelled() {
            break;
        }

        let Some(row) = library.lyrics_to_tag(track)? else {
            continue;
        };

        RetagProgress::step(&progress.walked);

        let why = match (&row.kept, row.cut, row.vaulted) {
            (_, true, _) => Some(Unwritten::Cut),
            (_, _, true) => Some(Unwritten::Vaulted),
            (None, ..) => Some(Unwritten::NoLyricsKept),
            (Some(_), false, false) => None,
        };
        let location = MediaLocation::local(&row.path);

        let why = why.or_else(|| (!tags.writes(&location)).then_some(Unwritten::Unsupported));

        if let Some(why) = why {
            retagging.pass_over(&row.path, why, progress);
            continue;
        }

        let Some(kept) = row.kept.as_deref().map(str::trim) else {
            continue;
        };

        let held = match tags.read(&location, Picturing::Whether) {
            Ok(held) => held.tags,

            Err(source) => {
                tracing::debug!(
                    path = %row.path.display(),
                    %source,
                    "a file's own tags could not be read, so no lyrics are written to it"
                );
                retagging.pass_over(&row.path, Unwritten::Unreadable, progress);
                continue;
            }
        };

        if TagField::Lyrics.read(&held).as_deref() == Some(kept) {
            RetagProgress::step(&progress.unchanged);
            continue;
        }

        retagging.writes.push(Written {
            track,
            path: row.path,
            edits: vec![TagEdit {
                field: TagField::Lyrics,
                value: kept.to_owned(),
            }],
            taken: Vec::new(),
            picture: None,
            unpictured: false,
            popularity: None,
            was: Held::of(&held, [TagField::Lyrics], None),
        });
    }

    Ok(retagging)
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct FeelToTag {
    pub path: PathBuf,
    pub cut: bool,
    pub vaulted: bool,
    pub feel: Option<Feel>,
}

const MEASURED_FIELDS: [TagField; 2] = [TagField::BeatsPerMinute, TagField::InitialKey];

fn felt_planned(
    library: &Library,
    tracks: &[TrackId],
    tags: &dyn TagSink,
    progress: &RetagProgress,
) -> Result<Retagging> {
    let mut retagging = Retagging::default();

    for &track in tracks {
        if progress.is_cancelled() {
            break;
        }

        let Some(row) = library.feel_to_tag(track)? else {
            continue;
        };

        RetagProgress::step(&progress.walked);

        let measured = row
            .feel
            .filter(|feel| feel.tempo.is_some() || feel.key.is_some());
        let why = match (measured, row.cut, row.vaulted) {
            (_, true, _) => Some(Unwritten::Cut),
            (_, _, true) => Some(Unwritten::Vaulted),
            (None, ..) => Some(Unwritten::NothingMeasured),
            (Some(_), false, false) => None,
        };
        let location = MediaLocation::local(&row.path);

        let why = why.or_else(|| (!tags.writes(&location)).then_some(Unwritten::Unsupported));

        if let Some(why) = why {
            retagging.pass_over(&row.path, why, progress);
            continue;
        }

        let Some(feel) = measured else {
            continue;
        };

        let held = match tags.read(&location, Picturing::Whether) {
            Ok(held) => held.tags,

            Err(source) => {
                tracing::debug!(
                    path = %row.path.display(),
                    %source,
                    "a file's own tags could not be read, so no tempo or key is written to it"
                );
                retagging.pass_over(&row.path, Unwritten::Unreadable, progress);
                continue;
            }
        };

        let edits = measured_edits(&feel, &held);

        if edits.is_empty() {
            RetagProgress::step(&progress.unchanged);
            continue;
        }

        retagging.writes.push(Written {
            track,
            path: row.path,
            edits,
            taken: Vec::new(),
            picture: None,
            unpictured: false,
            popularity: None,
            was: Held::of(&held, MEASURED_FIELDS, None),
        });
    }

    Ok(retagging)
}

fn measured_edits(feel: &Feel, held: &TagSet) -> Vec<TagEdit> {
    let tempo = feel
        .tempo
        .map(Tempo::whole_beats)
        .filter(|beats| held.beats_per_minute != Some(*beats))
        .map(|beats| TagEdit {
            field: TagField::BeatsPerMinute,
            value: beats.to_string(),
        });
    let key = feel
        .key
        .map(|heard| heard.key)
        .filter(|key| held.initial_key.as_deref().and_then(MusicalKey::parse) != Some(*key))
        .map(|key| TagEdit {
            field: TagField::InitialKey,
            value: key.spelled(),
        });

    tempo.into_iter().chain(key).collect()
}

fn sheet_planned(retagging: &mut Retagging, rows: &[TrackToTag], progress: &RetagProgress) {
    match sheeted::planned(rows) {
        sheeted::Planned::Write(write) => retagging.sheets.push(write),
        sheeted::Planned::Unchanged => RetagProgress::step(&progress.unchanged),
        sheeted::Planned::PassedOver(why) => retagging.pass_over(&rows[0].path, why, progress),
    }
}

fn rated_otherwise(
    held: resonate_codec::Result<Rated>,
    location: &MediaLocation,
    wanted: Popularity,
) -> (Option<Popularity>, Option<Rated>) {
    match held {
        Ok(held) => (held.differs_from(wanted).then_some(wanted), Some(held)),

        Err(source) => {
            tracing::debug!(
                %location,
                %source,
                "a file's rating could not be read, so none is written to it"
            );
            (None, None)
        }
    }
}

fn offered_picture(
    carried: Pictured,
    sleeved: Option<Arc<CoverArt>>,
) -> (Option<Arc<CoverArt>>, Option<Arc<CoverArt>>) {
    match carried {
        Pictured::Copied(held) if bettered(&held, sleeved.as_deref()) => {
            (sleeved, Some(Arc::new(held)))
        }

        Pictured::Copied(_) | Pictured::Carried => (None, None),
        Pictured::Bare | Pictured::StoodIn => (sleeved, None),
    }
}

fn bettered(held: &CoverArt, sleeved: Option<&CoverArt>) -> bool {
    sleeved.is_some_and(|sleeved| store::betters(sleeved, held))
}

const KEPT_AS_THE_FILE_SPELLS_IT: [TagField; 2] = [TagField::ArtistSort, TagField::AlbumArtistSort];

fn wanted(row: &TrackToTag, held: &TagSet) -> Vec<TagEdit> {
    offered(row)
        .into_iter()
        .filter(|(field, _)| {
            !KEPT_AS_THE_FILE_SPELLS_IT.contains(field) || field.read(held).is_none()
        })
        .filter(|(field, value)| field.read(held).as_deref() != Some(value.as_str()))
        .map(|(field, value)| TagEdit { field, value })
        .collect()
}

pub(crate) fn offered(row: &TrackToTag) -> Vec<(TagField, String)> {
    let mut offered = Vec::new();

    if row.answered {
        offer(&mut offered, TagField::Title, Some(&row.title));
        offer(&mut offered, TagField::Artist, row.artist.as_deref());
    }

    offer(&mut offered, TagField::Isrc, row.isrc.as_deref());
    offer(
        &mut offered,
        TagField::MusicBrainzTrackId,
        row.mbid.as_deref(),
    );
    offer(
        &mut offered,
        TagField::MusicBrainzReleaseTrackId,
        row.release_track_mbid.as_deref(),
    );
    offer(
        &mut offered,
        TagField::MusicBrainzArtistId,
        row.artist_mbid.as_deref(),
    );
    offer(
        &mut offered,
        TagField::ArtistSort,
        row.artist_sort.as_deref(),
    );
    counted(&mut offered, TagField::TrackNumber, row.track_number);
    counted(&mut offered, TagField::DiscNumber, row.disc_number);

    if row.album_answered {
        offer(&mut offered, TagField::Album, row.album.as_deref());
    }

    if row.album_answered && (!row.pressing_fitted || row.pressing_counted) {
        counted(&mut offered, TagField::TrackTotal, row.track_total);
        counted(&mut offered, TagField::DiscTotal, row.disc_total);
    }

    if row.album_artist_answered {
        offer(
            &mut offered,
            TagField::AlbumArtist,
            row.album_artist.as_deref(),
        );
        offer(
            &mut offered,
            TagField::MusicBrainzAlbumArtistId,
            row.album_artist_mbid.as_deref(),
        );
        offer(
            &mut offered,
            TagField::AlbumArtistSort,
            row.album_artist_sort.as_deref(),
        );
    }

    offer(
        &mut offered,
        TagField::MusicBrainzReleaseGroupId,
        row.release_group.as_deref(),
    );
    offer(&mut offered, TagField::Date, row.date.as_deref());
    offer(&mut offered, TagField::Label, row.label.as_deref());

    if !row.pressing_fitted {
        offer_the_pressing(&mut offered, row);
    }
    offered
}

fn offer_the_pressing(into: &mut Vec<(TagField, String)>, row: &TrackToTag) {
    offer(
        into,
        TagField::MusicBrainzAlbumId,
        row.album_mbid.as_deref(),
    );
    offer(into, TagField::CatalogNumber, row.catalog_number.as_deref());
    offer(into, TagField::Barcode, row.barcode.as_deref());
}

fn offer(into: &mut Vec<(TagField, String)>, field: TagField, value: Option<&str>) {
    if let Some(value) = value.map(str::trim).filter(|value| !value.is_empty()) {
        into.push((field, value.to_owned()));
    }
}

fn counted(into: &mut Vec<(TagField, String)>, field: TagField, value: Option<u32>) {
    if let Some(value) = value.filter(|value| *value > 0) {
        into.push((field, value.to_string()));
    }
}

#[derive(Clone, Debug)]
pub(crate) struct Followed {
    pub track: TrackId,
    pub title: Option<Option<String>>,
    pub artist: Option<Option<String>>,
    pub title_sort: Option<Option<String>>,
    pub artist_sort: Option<Option<String>>,
    pub lyrics: Option<Option<String>>,
    pub file_size: u64,
    pub modified: SystemTime,
}

impl Followed {
    const fn renames(&self) -> bool {
        self.title.is_some() || self.artist.is_some()
    }
}

#[derive(Clone, Debug)]
pub(crate) struct Undoing {
    pub path: PathBuf,
    pub pictured: bool,
    pub was: Held,
    pub wrote: Vec<(TagField, Option<String>)>,
}

impl Undoing {
    fn of(write: &Written) -> Self {
        Self {
            path: write.path.clone(),
            pictured: write.picture.is_some() || write.unpictured,
            was: write.was.clone(),
            wrote: write
                .was
                .fields
                .iter()
                .map(|(field, _)| {
                    let wrote = write
                        .edits
                        .iter()
                        .find(|edit| edit.field == *field)
                        .map(|edit| edit.value.clone());
                    (*field, wrote)
                })
                .collect(),
        }
    }

    fn wrote(&self, field: TagField) -> Option<&str> {
        self.wrote
            .iter()
            .find(|(written, _)| *written == field)
            .and_then(|(_, wrote)| wrote.as_deref())
    }
}

#[derive(Default)]
pub(crate) struct Noted {
    begun: bool,
    pictures: KeptPictures,
    walking_back: Option<AHashMap<PathBuf, KeptRetag>>,
    walking_back_sheets: Option<AHashMap<PathBuf, KeptSheet>>,
}

#[derive(Default)]
pub(crate) struct Landed {
    files: Vec<PathBuf>,
    sheets: Vec<PathBuf>,
}

impl Noted {
    fn keeps_a_note_of(&self, why: Unwritten) -> bool {
        self.walking_back.is_none() && why == Unwritten::Unconfirmed
    }

    fn sheets_noted_before(&self, unwritten: &[PathBuf]) -> Option<Vec<KeptSheet>> {
        let kept = self.walking_back_sheets.as_ref()?;

        Some(
            unwritten
                .iter()
                .filter_map(|sheet| kept.get(sheet).cloned())
                .collect(),
        )
    }

    fn noted_before(&self, unwritten: &[PathBuf]) -> Option<Vec<KeptRetag>> {
        let kept = self.walking_back.as_ref()?;

        Some(
            unwritten
                .iter()
                .filter_map(|path| kept.get(path).cloned())
                .collect(),
        )
    }
}

const PICTURES_WEIGHED_AGAINST: usize = 8;

#[derive(Default)]
pub(crate) struct KeptPictures {
    recent: VecDeque<(Arc<CoverArt>, i64)>,
}

impl KeptPictures {
    fn id_of(&mut self, tx: &Transaction<'_>, picture: &Arc<CoverArt>) -> Result<i64> {
        if let Some((_, id)) = self
            .recent
            .iter()
            .find(|(held, _)| Arc::ptr_eq(held, picture) || held.bytes == picture.bytes)
        {
            return Ok(*id);
        }

        tx.prepare_cached("INSERT INTO retagged_pictures (picture) VALUES (?1)")
            .and_then(|mut statement| statement.execute(params![picture.bytes.as_slice()]))
            .map_err(|source| Error::store(StoreOp::Insert, source))?;

        let id = tx.last_insert_rowid();

        self.recent.push_front((Arc::clone(picture), id));
        self.recent.truncate(PICTURES_WEIGHED_AGAINST);
        Ok(id)
    }
}

fn apply(
    library: &Library,
    tags: &dyn TagSink,
    retagging: &mut Retagging,
    progress: &RetagProgress,
    noted: &mut Noted,
) -> Result<Landed> {
    let planned = mem::take(&mut retagging.writes);
    let sheets = mem::take(&mut retagging.sheets);

    if (planned.is_empty() && sheets.is_empty()) || progress.is_cancelled() {
        retagging.writes = planned;
        retagging.sheets = sheets;
        return Ok(Landed::default());
    }

    let undoing: Vec<Undoing> = planned.iter().map(Undoing::of).collect();
    let begins = !noted.begun;

    library.retag_to_be_written(&undoing, &sheets, begins, &mut noted.pictures)?;
    noted.begun = true;

    let mut followed = Vec::with_capacity(planned.len());
    let mut landed = Vec::with_capacity(planned.len());
    let mut unwritten = Vec::new();
    let mut unconfirmed = Vec::new();

    for write in planned {
        if progress.is_cancelled() {
            unwritten.push(write.path.clone());
            retagging.writes.push(write);
            continue;
        }

        match written(tags, &write) {
            Ok(follow) => {
                RetagProgress::step(&progress.written);
                progress.fields.fetch_add(
                    (write.edits.len() + write.taken.len()) as u64,
                    Ordering::Relaxed,
                );

                if write.picture.is_some() {
                    RetagProgress::step(&progress.pictures);
                }

                if write.popularity.is_some() {
                    RetagProgress::step(&progress.ratings);
                }

                followed.push(follow);
                landed.push(write.path.clone());
                retagging.writes.push(write);
            }

            Err(why) => {
                if noted.keeps_a_note_of(why) {
                    unconfirmed.push(write.path.clone());
                } else {
                    unwritten.push(write.path.clone());
                }

                retagging.pass_over(&write.path, why, progress);
            }
        }
    }

    let noted_again = noted.noted_before(&unwritten);

    library.files_retagged(
        &followed,
        &Unlanded {
            unwritten: &unwritten,
            unconfirmed: &unconfirmed,
        },
        noted_again.as_deref(),
    )?;

    let sheets = sheets_written(library, sheets, retagging, progress, noted)?;
    Ok(Landed {
        files: landed,
        sheets,
    })
}

fn sheets_written(
    library: &Library,
    sheets: Vec<SheetWrite>,
    retagging: &mut Retagging,
    progress: &RetagProgress,
    noted: &Noted,
) -> Result<Vec<PathBuf>> {
    let mut followed = Vec::with_capacity(sheets.len());
    let mut landed = Vec::with_capacity(sheets.len());
    let mut unwritten = Vec::new();

    for write in sheets {
        if progress.is_cancelled() {
            unwritten.push(write.sheet.clone());
            retagging.sheets.push(write);
            continue;
        }

        match sheeted::written(library, &write) {
            Ok(follow) => {
                RetagProgress::step(&progress.written);
                progress
                    .fields
                    .fetch_add(write.edits.len() as u64, Ordering::Relaxed);
                followed.push(follow);
                landed.push(write.sheet.clone());
                retagging.sheets.push(write);
            }

            Err(why) => {
                if !noted.keeps_a_note_of(why) {
                    unwritten.push(write.sheet.clone());
                }

                retagging.pass_over(&write.sheet, why, progress);
            }
        }
    }

    let noted_again = noted.sheets_noted_before(&unwritten);

    library.sheets_retagged(&followed, &unwritten, noted_again.as_deref())?;
    Ok(landed)
}

fn written(tags: &dyn TagSink, write: &Written) -> std::result::Result<Followed, Unwritten> {
    let location = MediaLocation::local(&write.path);

    if let Err(source) = tags.write(&location, write.writing()) {
        tracing::warn!(
            path = %write.path.display(),
            %source,
            "a file's tags could not be written"
        );
        return Err(Unwritten::Refused);
    }

    let landed = fs::metadata(&write.path).map_err(|source| {
        tracing::warn!(
            path = %write.path.display(),
            %source,
            "a file could not be stamped after its tags were written"
        );
        Unwritten::Unconfirmed
    })?;

    let picturing = match write.picture {
        Some(_) => Picturing::Copied,
        None => Picturing::Whether,
    };
    let held = tags.read(&location, picturing).map_err(|source| {
        tracing::warn!(
            path = %write.path.display(),
            %source,
            "a file could not be read back after its tags were written"
        );
        Unwritten::Unconfirmed
    })?;

    for edit in &write.edits {
        if edit.field.read(&held.tags).as_deref() != Some(edit.value.as_str()) {
            tracing::warn!(
                path = %write.path.display(),
                field = %edit.field,
                "a tag this build wrote does not read back, so the catalog does not follow it"
            );
            return Err(Unwritten::Unconfirmed);
        }
    }

    for field in &write.taken {
        if field.read(&held.tags).is_some() {
            tracing::warn!(
                path = %write.path.display(),
                %field,
                "a tag this build took away still reads back, so the catalog does not follow it"
            );
            return Err(Unwritten::Unconfirmed);
        }
    }

    if let Some(popularity) = write.popularity {
        let rated = tags.rated(&location).map_err(|source| {
            tracing::warn!(
                path = %write.path.display(),
                %source,
                "a file's rating could not be read back after it was written"
            );
            Unwritten::Unconfirmed
        })?;

        if rated.differs_from(popularity) {
            tracing::warn!(
                path = %write.path.display(),
                "a rating this build wrote does not read back, so the catalog does not follow it"
            );
            return Err(Unwritten::Unconfirmed);
        }
    }

    if let Some(picture) = write.picture.as_deref() {
        let back = held.picture.into_copied();

        if back.as_ref() != Some(picture) {
            tracing::warn!(
                path = %write.path.display(),
                "a picture this build wrote does not read back, so the catalog does not follow it"
            );
            return Err(Unwritten::Unconfirmed);
        }
    }

    Ok(Followed {
        track: write.track,
        title: wrote(write, TagField::Title),
        artist: wrote(write, TagField::Artist),
        title_sort: wrote(write, TagField::TitleSort),
        artist_sort: wrote(write, TagField::ArtistSort),
        lyrics: wrote(write, TagField::Lyrics),
        file_size: landed.len(),
        modified: landed.modified().unwrap_or_else(|_| SystemTime::now()),
    })
}

fn wrote(write: &Written, field: TagField) -> Option<Option<String>> {
    if write.taken.contains(&field) {
        return Some(None);
    }
    write
        .edits
        .iter()
        .find(|edit| edit.field == field)
        .map(|edit| Some(edit.value.clone()))
}

pub(crate) struct Unlanded<'a> {
    pub unwritten: &'a [PathBuf],
    pub unconfirmed: &'a [PathBuf],
}

pub(crate) fn files_retagged(
    tx: &Transaction<'_>,
    followed: &[Followed],
    unlanded: &Unlanded<'_>,
    noted_again: Option<&[KeptRetag]>,
) -> Result<()> {
    let unwritten = unlanded.unwritten;

    for path in unlanded.unconfirmed {
        let path = store::path_text(path);

        tx.prepare_cached("UPDATE retagged_fields SET wrote_known = 0 WHERE path = ?1")
            .and_then(|mut statement| statement.execute(params![path]))
            .map_err(|source| Error::store(StoreOp::Update, source))?;
    }

    let mut statement = tx
        .prepare(
            "UPDATE tracks
                SET tagged_title = CASE WHEN ?2 THEN ?3 ELSE tagged_title END,
                    tagged_artist = CASE WHEN ?4 THEN ?5 ELSE tagged_artist END,
                    title_sort = CASE WHEN ?8 THEN ?9 ELSE title_sort END,
                    artist_sort = CASE WHEN ?10 THEN ?11 ELSE artist_sort END,
                    lyrics = CASE WHEN ?12 THEN ?13 ELSE lyrics END,
                    file_size = ?6,
                    modified = ?7
              WHERE id = ?1",
        )
        .map_err(|source| Error::store(StoreOp::Prepare, source))?;

    let kept = KeptAcross::through(tx)?;

    for follow in followed {
        kept.hold(follow.track, follow.renames())?;
        statement
            .execute(params![
                follow.track.get() as i64,
                follow.title.is_some(),
                follow.title.clone().flatten(),
                follow.artist.is_some(),
                follow.artist.clone().flatten(),
                follow.file_size as i64,
                store::to_nanos(follow.modified),
                follow.title_sort.is_some(),
                follow.title_sort.clone().flatten(),
                follow.artist_sort.is_some(),
                follow.artist_sort.clone().flatten(),
                follow.lyrics.is_some(),
                follow.lyrics.clone().flatten()
            ])
            .map_err(|source| Error::store(StoreOp::Update, source))?;
        kept.put_back(follow.track)?;
    }

    kept.done()?;

    forget_the_notes_of(tx, unwritten)?;
    match noted_again {
        Some(noted_again) => note_again(tx, noted_again),
        None => Ok(()),
    }
}

struct KeptAcross<'t> {
    tx: &'t Transaction<'t>,
}

#[derive(Clone, Copy)]
enum Kept {
    Studies,
    Unstudied,
    Lyrics,
    LyricRefusals,
}

impl Kept {
    const ALL: [Self; 4] = [
        Self::Studies,
        Self::Unstudied,
        Self::Lyrics,
        Self::LyricRefusals,
    ];

    const fn table(self) -> &'static str {
        match self {
            Self::Studies => "track_studies",
            Self::Unstudied => "unstudied",
            Self::Lyrics => "lyrics_kept",
            Self::LyricRefusals => "lyrics_refused",
        }
    }

    const fn rows_of_the_track(self) -> &'static str {
        match self {
            Self::Studies | Self::Unstudied => "SELECT k.* FROM {from} k WHERE k.track_id = ?1",

            Self::Lyrics | Self::LyricRefusals => {
                "SELECT k.* FROM {from} k
                   JOIN main.tracks t ON k.path = t.path AND k.span_start = t.span_start
                  WHERE t.id = ?1"
            }
        }
    }

    const fn outlives_a_new_name(self) -> &'static str {
        match self {
            Self::Studies | Self::Unstudied => "1",
            Self::Lyrics => "k.text IS NOT NULL",
            Self::LyricRefusals => "0",
        }
    }

    fn held(self) -> String {
        format!(
            "INSERT INTO temp.kept_{table} {rows} AND (?2 = 0 OR {outlives})",
            table = self.table(),
            rows = self
                .rows_of_the_track()
                .replace("{from}", &format!("main.{}", self.table())),
            outlives = self.outlives_a_new_name(),
        )
    }

    fn put_back(self) -> String {
        format!(
            "INSERT OR REPLACE INTO main.{table} {rows}",
            table = self.table(),
            rows = self
                .rows_of_the_track()
                .replace("{from}", &format!("temp.kept_{}", self.table())),
        )
    }
}

impl<'t> KeptAcross<'t> {
    fn through(tx: &'t Transaction<'t>) -> Result<Self> {
        for kept in Kept::ALL {
            let table = kept.table();

            tx.execute_batch(&format!(
                "CREATE TEMP TABLE IF NOT EXISTS kept_{table} AS SELECT * FROM main.{table} WHERE 0"
            ))
            .map_err(|source| Error::store(StoreOp::Insert, source))?;
        }
        Ok(Self { tx })
    }

    fn hold(&self, track: TrackId, renamed: bool) -> Result<()> {
        for kept in Kept::ALL {
            self.tx
                .prepare_cached(&kept.held())
                .and_then(|mut statement| statement.execute(params![track.get() as i64, renamed]))
                .map_err(|source| Error::store(StoreOp::Insert, source))?;
        }
        Ok(())
    }

    fn put_back(&self, track: TrackId) -> Result<()> {
        for kept in Kept::ALL {
            self.tx
                .prepare_cached(&kept.put_back())
                .and_then(|mut statement| statement.execute(params![track.get() as i64]))
                .map_err(|source| Error::store(StoreOp::Insert, source))?;
        }
        Ok(())
    }

    fn done(self) -> Result<()> {
        for kept in Kept::ALL {
            self.tx
                .execute_batch(&format!("DROP TABLE temp.kept_{}", kept.table()))
                .map_err(|source| Error::store(StoreOp::Delete, source))?;
        }
        Ok(())
    }
}

pub(crate) fn walked_back(
    tx: &Transaction<'_>,
    written: &[PathBuf],
    sheets: &[PathBuf],
    finished: bool,
) -> Result<()> {
    if !finished {
        forget_the_notes_of(tx, written)?;
        sheeted::forget_the_notes_of(tx, sheets)?;
    }
    sweep_pictures_nothing_names(tx)
}

fn note_again(tx: &Transaction<'_>, kept: &[KeptRetag]) -> Result<()> {
    for held in kept {
        let path = store::path_text(&held.path);

        tx.prepare_cached(
            "INSERT OR REPLACE INTO retagged (path, pictured, rated, picture_id)
             VALUES (?1, ?2, ?3, ?4)",
        )
        .and_then(|mut statement| {
            statement.execute(params![path, held.pictured, held.rated, held.picture])
        })
        .map_err(|source| Error::store(StoreOp::Insert, source))?;

        for kept in &held.fields {
            let (wrote, known) = match &kept.wrote {
                Wrote::Unrecorded => (None, false),
                Wrote::As(wrote) => (wrote.as_deref(), true),
            };

            tx.prepare_cached(
                "INSERT OR REPLACE INTO retagged_fields (path, field, was, wrote, wrote_known)
                 VALUES (?1, ?2, ?3, ?4, ?5)",
            )
            .and_then(|mut statement| {
                statement.execute(params![path, kept.field.as_str(), kept.was, wrote, known])
            })
            .map_err(|source| Error::store(StoreOp::Insert, source))?;
        }
    }
    Ok(())
}

fn sweep_pictures_nothing_names(tx: &Transaction<'_>) -> Result<()> {
    tx.execute(
        "DELETE FROM retagged_pictures
          WHERE id NOT IN (SELECT picture_id FROM retagged WHERE picture_id IS NOT NULL)",
        [],
    )
    .map_err(|source| Error::store(StoreOp::Delete, source))?;
    Ok(())
}

fn forget_the_notes_of(tx: &Transaction<'_>, unwritten: &[PathBuf]) -> Result<()> {
    let mut noted = tx
        .prepare_cached("DELETE FROM retagged WHERE path = ?1")
        .map_err(|source| Error::store(StoreOp::Prepare, source))?;
    let mut fields = tx
        .prepare_cached("DELETE FROM retagged_fields WHERE path = ?1")
        .map_err(|source| Error::store(StoreOp::Prepare, source))?;

    for path in unwritten {
        let path = store::path_text(path);

        for statement in [&mut noted, &mut fields] {
            statement
                .execute(params![path])
                .map_err(|source| Error::store(StoreOp::Delete, source))?;
        }
    }
    Ok(())
}

fn rating_kept(rated: Option<Rated>) -> Option<i64> {
    let counted = |plays: Option<u64>| i64::try_from(plays.unwrap_or(0)).unwrap_or(i64::MAX - 1);
    match rated? {
        Rated::Unrateable => None,
        Rated::Unrated { plays } => Some(-counted(plays) - 1),
        Rated::Favourite { plays } => Some(counted(plays)),
    }
}

fn rating_read(kept: Option<i64>) -> Option<Popularity> {
    let kept = kept?;
    Some(if kept < 0 {
        Popularity {
            favourite: false,
            plays: (-(kept + 1)).unsigned_abs(),
        }
    } else {
        Popularity {
            favourite: true,
            plays: kept.unsigned_abs(),
        }
    })
}

pub(crate) fn note_what_was_there(
    tx: &Transaction<'_>,
    undoing: &[Undoing],
    sheets: &[SheetWrite],
    begins: bool,
    pictures: &mut KeptPictures,
) -> Result<()> {
    if begins {
        tx.execute_batch(
            "DELETE FROM retagged; DELETE FROM retagged_fields; DELETE FROM retagged_pictures;
             DELETE FROM retagged_sheets;",
        )
        .map_err(|source| Error::store(StoreOp::Delete, source))?;
        pictures.recent.clear();
    }

    for held in undoing {
        let path = store::path_text(&held.path);
        let picture = held
            .was
            .picture
            .as_ref()
            .map(|picture| pictures.id_of(tx, picture))
            .transpose()?;

        tx.prepare_cached(
            "INSERT OR REPLACE INTO retagged (path, pictured, rated, picture_id)
             VALUES (?1, ?2, ?3, ?4)",
        )
        .and_then(|mut statement| {
            statement.execute(params![
                path,
                held.pictured,
                rating_kept(held.was.rated),
                picture
            ])
        })
        .map_err(|source| Error::store(StoreOp::Insert, source))?;

        for (field, was) in &held.was.fields {
            tx.execute(
                "INSERT OR REPLACE INTO retagged_fields (path, field, was, wrote, wrote_known)
                 VALUES (?1, ?2, ?3, ?4, 1)",
                params![path, field.as_str(), was, held.wrote(*field)],
            )
            .map_err(|source| Error::store(StoreOp::Insert, source))?;
        }
    }
    sheeted::note_what_was_there(tx, sheets)
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct KeptRetag {
    pub path: PathBuf,
    pub pictured: bool,
    pub rated: Option<i64>,
    pub picture: Option<i64>,
    pub fields: Vec<KeptField>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct KeptField {
    pub field: TagField,
    pub was: Option<String>,
    pub wrote: Wrote,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Wrote {
    Unrecorded,
    As(Option<String>),
}

impl KeptField {
    fn still_as_written(&self, tags: &TagSet) -> bool {
        match &self.wrote {
            Wrote::Unrecorded => true,
            Wrote::As(wrote) => self.field.read(tags) == *wrote,
        }
    }
}

#[derive(Default)]
struct PicturesPutBack {
    read: AHashMap<i64, Option<Arc<CoverArt>>>,
}

impl PicturesPutBack {
    fn of(&mut self, library: &Library, id: i64) -> Result<Option<Arc<CoverArt>>> {
        if let Some(held) = self.read.get(&id) {
            return Ok(held.clone());
        }

        let read = library.retagged_picture(id)?.map(Arc::new);

        self.read.insert(id, read.clone());
        Ok(read)
    }
}

fn undone(
    library: &Library,
    noted: &[KeptRetag],
    tags: &dyn TagSink,
    progress: &RetagProgress,
) -> Result<Retagging> {
    let mut retagging = Retagging::default();
    let mut pictures = PicturesPutBack::default();

    for kept in noted {
        if progress.is_cancelled() {
            break;
        }

        RetagProgress::step(&progress.walked);

        let Some(track) = library.track_at(&kept.path, None)?.map(|track| track.id) else {
            retagging.pass_over(&kept.path, Unwritten::Unreadable, progress);
            continue;
        };
        let location = MediaLocation::local(&kept.path);
        let picturing = match kept.pictured {
            true => Picturing::Copied,
            false => Picturing::Whether,
        };

        let held = match tags.read(&location, picturing) {
            Ok(held) => held,

            Err(source) => {
                tracing::debug!(
                    path = %kept.path.display(),
                    %source,
                    "a file's own tags could not be read, so nothing is put back into it"
                );
                retagging.pass_over(&kept.path, Unwritten::Unreadable, progress);
                continue;
            }
        };
        let popularity = rating_read(kept.rated);
        let put_back = match kept.picture {
            Some(id) => pictures.of(library, id)?,
            None => None,
        };

        let rated = popularity
            .is_some()
            .then(|| tags.rated(&location).ok())
            .flatten();
        let standing: Vec<&KeptField> = kept
            .fields
            .iter()
            .filter(|field| field.still_as_written(&held.tags))
            .collect();

        if standing.len() < kept.fields.len() {
            tracing::debug!(
                path = %kept.path.display(),
                "a field edited since the run wrote it is left as it now stands"
            );
        }

        let (edits, taken): (Vec<&KeptField>, Vec<&KeptField>) = standing
            .iter()
            .copied()
            .partition(|kept| kept.was.is_some());

        retagging.writes.push(Written {
            track,
            path: kept.path.clone(),
            was: Held {
                picture: held.picture.into_copied().map(Arc::new),
                ..Held::of(&held.tags, standing.iter().map(|kept| kept.field), rated)
            },
            edits: edits
                .into_iter()
                .filter_map(|kept| {
                    Some(TagEdit {
                        field: kept.field,
                        value: kept.was.clone()?,
                    })
                })
                .collect(),
            taken: taken.into_iter().map(|kept| kept.field).collect(),
            unpictured: kept.pictured && put_back.is_none(),
            picture: put_back,
            popularity,
        });
    }
    Ok(retagging)
}

pub(crate) fn retagged_picture(
    connection: &rusqlite::Connection,
    id: i64,
) -> Result<Option<CoverArt>> {
    let bytes: Option<Vec<u8>> = connection
        .query_row(
            "SELECT picture FROM retagged_pictures WHERE id = ?1",
            params![id],
            |row| row.get(0),
        )
        .optional()
        .map_err(|source| Error::store(StoreOp::Query, source))?;
    Ok(bytes.and_then(|bytes| {
        Some(CoverArt {
            format: ImageFormat::sniff(&bytes)?,
            bytes,
        })
    }))
}

pub(crate) fn last_retag(connection: &rusqlite::Connection) -> Result<Vec<KeptRetag>> {
    let mut statement = connection
        .prepare(
            "SELECT r.path, r.pictured, r.rated, f.field, f.was, r.picture_id, f.wrote,
                    coalesce(f.wrote_known, 0)
               FROM retagged r LEFT JOIN retagged_fields f ON f.path = r.path
              ORDER BY r.path, f.field",
        )
        .map_err(|source| Error::store(StoreOp::Prepare, source))?;

    let rows = statement
        .query_map([], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, bool>(1)?,
                row.get::<_, Option<i64>>(2)?,
                row.get::<_, Option<String>>(3)?,
                row.get::<_, Option<String>>(4)?,
                row.get::<_, Option<i64>>(5)?,
                row.get::<_, Option<String>>(6)?,
                row.get::<_, bool>(7)?,
            ))
        })
        .and_then(Iterator::collect::<rusqlite::Result<Vec<_>>>)
        .map_err(|source| Error::store(StoreOp::Query, source))?;

    let mut kept: Vec<KeptRetag> = Vec::new();

    for (path, pictured, rated, field, was, picture, wrote, wrote_known) in rows {
        let path = store::path_of(&path);

        if kept.last().is_none_or(|last| last.path != path) {
            kept.push(KeptRetag {
                path,
                pictured,
                rated,
                picture,
                fields: Vec::new(),
            });
        }

        if let (Some(last), Some(field)) =
            (kept.last_mut(), field.as_deref().and_then(TagField::named))
        {
            last.fields.push(KeptField {
                field,
                was,
                wrote: if wrote_known {
                    Wrote::As(wrote)
                } else {
                    Wrote::Unrecorded
                },
            });
        }
    }
    Ok(kept)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row() -> TrackToTag {
        TrackToTag {
            id: TrackId::new(1).expect("a namable track"),
            path: PathBuf::from("/music/lantern.flac"),
            album_id: Some(AlbumId::new(1).expect("a namable album")),
            cut: false,
            vaulted: false,
            answered: true,
            title: "Lantern".to_owned(),
            artist: Some("Example Band".to_owned()),
            artist_sort: None,
            artist_mbid: Some("83d91898-7763-47d7-b03b-b92132375c47".to_owned()),
            mbid: Some("b1a9c0de-1111-4222-8333-444455556666".to_owned()),
            release_track_mbid: None,
            isrc: None,
            track_number: Some(6),
            disc_number: None,
            album_answered: true,
            album: Some("Tideline".to_owned()),
            album_artist_answered: true,
            album_artist: Some("Example Band".to_owned()),
            album_artist_sort: None,
            album_artist_mbid: None,
            album_mbid: Some("1c2d3e4f-5a6b-7c8d-9e0f-1a2b3c4d5e6f".to_owned()),
            release_group: None,
            date: Some("1971-10-30".to_owned()),
            label: None,
            catalog_number: None,
            barcode: None,
            pressing_fitted: false,
            pressing_counted: false,
            track_total: Some(6),
            disc_total: Some(1),
            popularity: Popularity::default(),
            span_start: 0,
            rate: 44_100,
            sheet_modified: None,
        }
    }

    fn fields(edits: &[TagEdit]) -> Vec<TagField> {
        edits.iter().map(|edit| edit.field).collect()
    }

    #[test]
    fn a_tag_the_file_already_carries_is_not_written_again() {
        let row = row();
        let held = TagSet {
            title: Some("Lantern".to_owned()),
            artist: Some("Example Band".to_owned()),
            album: Some("Tideline".to_owned()),
            album_artist: Some("Example Band".to_owned()),
            track_number: Some(6),
            track_total: Some(6),
            disc_number: None,
            disc_total: Some(1),
            date: Some("1971-10-30".to_owned()),
            musicbrainz_track_id: Some("b1a9c0de-1111-4222-8333-444455556666".to_owned()),
            musicbrainz_artist_id: Some("83d91898-7763-47d7-b03b-b92132375c47".to_owned()),
            musicbrainz_album_id: Some("1c2d3e4f-5a6b-7c8d-9e0f-1a2b3c4d5e6f".to_owned()),
            ..TagSet::default()
        };

        assert_eq!(wanted(&row, &held), Vec::new());
    }

    #[test]
    fn a_sort_name_a_lookup_gave_is_written_only_where_the_file_names_none() {
        let row = TrackToTag {
            artist: Some("The Bell Ringers".to_owned()),
            artist_sort: Some("Bell Ringers, The".to_owned()),
            album_artist: Some("The Bell Ringers".to_owned()),
            album_artist_sort: Some("Bell Ringers, The".to_owned()),
            ..row()
        };
        let unsorted = TagSet::default();
        let sorted_by_its_tagger = TagSet {
            artist_sort: Some("Bell Ringers".to_owned()),
            album_artist_sort: Some("Bell Ringers".to_owned()),
            ..TagSet::default()
        };

        let written = fields(&wanted(&row, &unsorted));
        let kept = fields(&wanted(&row, &sorted_by_its_tagger));

        assert!(written.contains(&TagField::ArtistSort), "{written:?}");
        assert!(written.contains(&TagField::AlbumArtistSort), "{written:?}");
        assert!(!kept.contains(&TagField::ArtistSort), "{kept:?}");
        assert!(!kept.contains(&TagField::AlbumArtistSort), "{kept:?}");
    }

    #[test]
    fn an_album_artists_sort_name_waits_for_the_artist_to_be_answered() {
        let row = TrackToTag {
            album_artist_answered: false,
            album_artist_sort: Some("Band, Example".to_owned()),
            ..row()
        };

        assert!(!fields(&wanted(&row, &TagSet::default())).contains(&TagField::AlbumArtistSort));
    }

    #[test]
    fn only_the_fields_that_differ_are_written() {
        let row = row();
        let held = TagSet {
            title: Some("Slow Watr".to_owned()),
            artist: Some("Example Band".to_owned()),
            album: Some("Tideline".to_owned()),
            album_artist: Some("Example Band".to_owned()),
            track_number: Some(6),
            track_total: Some(6),
            disc_total: Some(1),
            date: Some("1971-10-30".to_owned()),
            musicbrainz_track_id: Some("b1a9c0de-1111-4222-8333-444455556666".to_owned()),
            musicbrainz_artist_id: Some("83d91898-7763-47d7-b03b-b92132375c47".to_owned()),
            musicbrainz_album_id: Some("1c2d3e4f-5a6b-7c8d-9e0f-1a2b3c4d5e6f".to_owned()),
            ..TagSet::default()
        };

        assert_eq!(fields(&wanted(&row, &held)), vec![TagField::Title]);
    }

    #[test]
    fn a_row_no_lookup_answered_offers_neither_of_the_names_it_read_off_the_file() {
        let row = TrackToTag {
            answered: false,
            album_answered: false,
            album_artist_answered: false,
            ..row()
        };

        let named = fields(&wanted(&row, &TagSet::default()));

        assert!(!named.contains(&TagField::Title), "{named:?}");
        assert!(!named.contains(&TagField::Artist), "{named:?}");
        assert!(!named.contains(&TagField::Album), "{named:?}");
        assert!(!named.contains(&TagField::AlbumArtist), "{named:?}");
        assert!(
            named.contains(&TagField::MusicBrainzTrackId),
            "an identifier is never a guess and is offered whatever answered: {named:?}"
        );
    }

    #[test]
    fn a_blank_value_names_nothing_and_is_never_written() {
        let row = TrackToTag {
            title: "   ".to_owned(),
            artist: Some(String::new()),
            ..row()
        };

        let named = fields(&wanted(&row, &TagSet::default()));

        assert!(!named.contains(&TagField::Title), "{named:?}");
        assert!(!named.contains(&TagField::Artist), "{named:?}");
    }

    #[test]
    fn a_closest_pressing_names_the_album_but_never_its_totals_or_its_identity() {
        let fitted = TrackToTag {
            pressing_fitted: true,
            release_group: Some("5f2a8b8c-0d9e-4b1f-8a3c-6d7e8f9a0b1c".to_owned()),
            catalog_number: Some("SHVL 795".to_owned()),
            barcode: Some("077774638521".to_owned()),
            track_number: Some(13),
            ..row()
        };

        let withholding: Vec<TagField> = offered(&fitted)
            .into_iter()
            .map(|(field, _)| field)
            .collect();
        let matched: Vec<TagField> = offered(&TrackToTag {
            pressing_fitted: false,
            ..fitted.clone()
        })
        .into_iter()
        .map(|(field, _)| field)
        .collect();

        for withheld in [
            TagField::TrackTotal,
            TagField::DiscTotal,
            TagField::MusicBrainzAlbumId,
            TagField::CatalogNumber,
            TagField::Barcode,
        ] {
            assert!(!withholding.contains(&withheld), "{withheld:?} was offered");
            assert!(matched.contains(&withheld), "{withheld:?} was not offered");
        }

        for kept in [
            TagField::Album,
            TagField::MusicBrainzReleaseGroupId,
            TagField::TrackNumber,
        ] {
            assert!(withholding.contains(&kept), "{kept:?} was not offered");
        }
    }

    #[test]
    fn a_closest_pressing_every_pressing_of_its_group_agrees_with_writes_its_totals_but_not_its_identity()
     {
        let agreed = TrackToTag {
            pressing_fitted: true,
            pressing_counted: true,
            catalog_number: Some("SHVL 795".to_owned()),
            barcode: Some("077774638521".to_owned()),
            ..row()
        };

        let offering: Vec<TagField> = offered(&agreed)
            .into_iter()
            .map(|(field, _)| field)
            .collect();

        for written in [TagField::TrackTotal, TagField::DiscTotal, TagField::Album] {
            assert!(offering.contains(&written), "{written:?} was not offered");
        }

        for withheld in [
            TagField::MusicBrainzAlbumId,
            TagField::CatalogNumber,
            TagField::Barcode,
        ] {
            assert!(!offering.contains(&withheld), "{withheld:?} was offered");
        }
    }

    #[test]
    fn totals_an_album_has_no_answer_for_are_never_offered_however_the_pressing_was_counted() {
        let unanswered = TrackToTag {
            album_answered: false,
            pressing_fitted: true,
            pressing_counted: true,
            ..row()
        };

        let offering: Vec<TagField> = offered(&unanswered)
            .into_iter()
            .map(|(field, _)| field)
            .collect();

        assert!(!offering.contains(&TagField::TrackTotal));
        assert!(!offering.contains(&TagField::DiscTotal));
    }

    #[test]
    fn what_was_written_is_what_the_catalog_follows() {
        let write = Written {
            track: TrackId::new(1).expect("a namable track"),
            path: PathBuf::from("/music/lantern.flac"),
            edits: vec![TagEdit {
                field: TagField::Title,
                value: "Lantern".to_owned(),
            }],
            taken: vec![TagField::Album],
            picture: None,
            unpictured: false,
            popularity: None,
            was: Held::default(),
        };

        assert_eq!(
            wrote(&write, TagField::Title),
            Some(Some("Lantern".to_owned()))
        );
        assert_eq!(wrote(&write, TagField::Album), Some(None));
        assert_eq!(wrote(&write, TagField::Artist), None);
    }

    #[test]
    fn a_rating_is_kept_and_read_back_as_the_popularity_that_puts_it_back() {
        assert_eq!(rating_kept(None), None);
        assert_eq!(rating_kept(Some(Rated::Unrateable)), None);

        for (rated, back) in [
            (Rated::Unrated { plays: None }, Popularity::default()),
            (Rated::Unrated { plays: Some(0) }, Popularity::default()),
            (
                Rated::Unrated { plays: Some(4) },
                Popularity {
                    favourite: false,
                    plays: 4,
                },
            ),
            (
                Rated::Favourite { plays: Some(7) },
                Popularity {
                    favourite: true,
                    plays: 7,
                },
            ),
            (
                Rated::Favourite { plays: None },
                Popularity {
                    favourite: true,
                    plays: 0,
                },
            ),
        ] {
            assert_eq!(rating_read(rating_kept(Some(rated))), Some(back));
        }
    }
}
