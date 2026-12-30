use std::{
    cell::RefCell,
    ffi::OsString,
    fs,
    path::{Path, PathBuf},
};

use ahash::{AHashMap, AHashSet};
use resonate_core::naming;
use rusqlite::{Connection, Params, Transaction, params};

use crate::{
    enriched,
    error::{Error, Result, StoreOp},
    organise::{self, Move},
    sheeted, store,
};

#[derive(Clone, Debug, Hash, PartialEq, Eq)]
struct Likeness {
    size: i64,
    duration: Option<i64>,
    codec: i64,
    title: Option<String>,
    artist: Option<String>,
}

#[derive(Clone, Debug, Hash, PartialEq, Eq)]
struct Sound {
    frames: i64,
    codec: i64,
    rate: i64,
    channels: i64,
}

#[derive(Clone, Debug)]
struct Row {
    id: i64,
    path: String,
    root: Option<i64>,
    album: Option<i64>,
    likeness: Likeness,
    rate: i64,
    channels: i64,
    cut: (i64, Option<i64>),
    packets: Option<i64>,
    print: Option<String>,
    fresh: bool,
}

#[derive(Clone, Debug, Hash, PartialEq, Eq)]
struct CutLikeness {
    size: i64,
    codec: i64,
    cuts: Vec<(i64, Option<i64>)>,
}

struct Cut {
    path: String,
    rows: Vec<Row>,
}

impl Cut {
    fn likeness(&self) -> CutLikeness {
        CutLikeness {
            size: self.rows[0].likeness.size,
            codec: self.rows[0].likeness.codec,
            cuts: self.rows.iter().map(|row| row.cut).collect(),
        }
    }

    fn named_alike(&self, other: &Self) -> bool {
        let titles = |cut: &Self| {
            cut.rows
                .iter()
                .map(|row| row.likeness.title.clone())
                .collect::<Vec<_>>()
        };
        titles(self) == titles(other)
            || Path::new(&self.path).file_name() == Path::new(&other.path).file_name()
    }
}

impl Row {
    fn sound(&self) -> Option<Sound> {
        Some(Sound {
            frames: self.likeness.duration.filter(|frames| *frames > 0)?,
            codec: self.likeness.codec,
            rate: self.rate,
            channels: self.channels,
        })
    }

    fn named_alike(&self, other: &Self) -> bool {
        let agree = |one: &Option<String>, other: &Option<String>| {
            one.as_deref()
                .zip(other.as_deref())
                .is_some_and(|(one, other)| !one.trim().is_empty() && one == other)
        };

        agree(&self.likeness.title, &other.likeness.title)
            || agree(&self.likeness.artist, &other.likeness.artist)
            || Path::new(&self.path).file_name() == Path::new(&other.path).file_name()
    }
}

struct Paired {
    from: Row,
    to: Row,
    followed: Vec<(i64, i64)>,
    fresh: usize,
}

impl Paired {
    fn whole(from: Row, to: Row) -> Self {
        let followed = vec![(from.id, to.id)];
        let fresh = usize::from(to.fresh);
        Self {
            from,
            to,
            followed,
            fresh,
        }
    }

    fn cut(from: Cut, to: Cut) -> Option<Self> {
        let followed = from
            .rows
            .iter()
            .zip(&to.rows)
            .map(|(from, to)| (from.id, to.id))
            .collect();
        let fresh = to.rows.iter().filter(|row| row.fresh).count();
        Some(Self {
            from: from.rows.into_iter().next()?,
            to: to.rows.into_iter().next()?,
            followed,
            fresh,
        })
    }

    fn rows(&self) -> usize {
        self.followed.len()
    }
}

trait Volume {
    fn exists(&self, path: &Path) -> bool;

    fn names_in(&self, folder: &Path) -> Option<Vec<OsString>>;
}

struct Disc;

impl Volume for Disc {
    fn exists(&self, path: &Path) -> bool {
        path.exists()
    }

    fn names_in(&self, folder: &Path) -> Option<Vec<OsString>> {
        let listed = fs::read_dir(folder).ok()?;
        Some(listed.flatten().map(|entry| entry.file_name()).collect())
    }
}

struct Spelled<'v> {
    volume: &'v dyn Volume,
    listings: RefCell<AHashMap<PathBuf, Option<Vec<OsString>>>>,
}

impl<'v> Spelled<'v> {
    fn over(volume: &'v dyn Volume) -> Self {
        Self {
            volume,
            listings: RefCell::new(AHashMap::new()),
        }
    }

    fn stands(&self, path: &Path) -> bool {
        self.volume.exists(path) && path.ancestors().all(|named| self.is_listed_as_named(named))
    }

    fn is_listed_as_named(&self, path: &Path) -> bool {
        let (Some(folder), Some(name)) = (path.parent(), path.file_name()) else {
            return true;
        };
        let mut listings = self.listings.borrow_mut();

        let listing = listings
            .entry(folder.to_path_buf())
            .or_insert_with(|| self.volume.names_in(folder));
        let named = naming::composed(PathBuf::from(name));
        listing.as_ref().is_none_or(|names| {
            names
                .iter()
                .any(|listed| naming::composed(PathBuf::from(listed)) == named)
        })
    }
}

fn gone_from_where_spelled(rows: Vec<Row>, spelled: &Spelled<'_>) -> Vec<Row> {
    rows.into_iter()
        .filter(|row| !spelled.stands(&store::path_of(&row.path)))
        .collect()
}

const WHOLE_AND_ALONE: &str = "span_frames IS NULL AND span_start = 0
     AND NOT EXISTS (SELECT 1 FROM tracks o WHERE o.path = t.path AND o.id != t.id)";

const CUT_OR_SHARED: &str = "(span_frames IS NOT NULL OR span_start != 0
     OR EXISTS (SELECT 1 FROM tracks o WHERE o.path = t.path AND o.id != t.id))";

const ARRIVED_AND_REACHED: &str = "t.id IN (SELECT track_id FROM unsettled_arrivals)
     AND t.seen != -?1";

const EVERY_ROW_AT_ITS_PATH_ARRIVED: &str = "NOT EXISTS (SELECT 1 FROM tracks o
     WHERE o.path = t.path
       AND o.id NOT IN (SELECT track_id FROM unsettled_arrivals))";

const NOTE_AN_ARRIVAL: &str = "INSERT OR IGNORE INTO unsettled_arrivals (track_id)
     SELECT id FROM tracks WHERE path = ?1 AND span_start = ?2 AND added >= ?3";

pub(crate) fn note_the_arrival(
    tx: &Transaction<'_>,
    path: &Path,
    span_start: i64,
    generation: i64,
) -> Result<()> {
    store::cached(
        tx,
        NOTE_AN_ARRIVAL,
        params![store::path_text(path), span_start, generation],
    )
    .map(drop)
    .map_err(|source| Error::store(StoreOp::Insert, source))
}

pub(crate) fn settle_the_arrivals(tx: &Transaction<'_>, roots: &[i64]) -> Result<()> {
    if roots.is_empty() {
        return Ok(());
    }
    tx.execute(
        &format!(
            "DELETE FROM unsettled_arrivals
              WHERE track_id IN (SELECT id FROM tracks WHERE root_id IN ({}))",
            scoped(roots)
        ),
        [],
    )
    .map(drop)
    .map_err(|source| Error::store(StoreOp::Delete, source))
}

pub(crate) struct GoneBeside {
    pub(crate) root: i64,
    pub(crate) paths: Vec<PathBuf>,
}

pub(crate) struct Reconciled<'a> {
    pub(crate) walked: &'a [i64],
    pub(crate) beside: &'a [GoneBeside],
    pub(crate) generation: i64,
}

impl Reconciled<'_> {
    fn gone_beside(&self, tx: &Connection, shape: &str) -> Result<Vec<Row>> {
        let narrowed = format!("{GONE_BESIDE_AT} AND {shape}");
        let mut gone = Vec::new();

        for beside in self.beside {
            for path in &beside.paths {
                gone.extend(rows(
                    tx,
                    &narrowed,
                    params![self.generation, beside.root, store::path_text(path)],
                )?);
            }
        }
        Ok(gone)
    }
}

const GONE_BESIDE_AT: &str = "t.root_id = ?2 AND t.path = ?3 AND t.vault_key IS NULL";

pub(crate) fn to_be_heard(
    connection: &Connection,
    reconciled: &Reconciled<'_>,
) -> Result<Vec<PathBuf>> {
    if reconciled.walked.is_empty() {
        return Ok(Vec::new());
    }

    let asked = RefCell::new(Vec::new());

    wholes_moved(connection, reconciled, &|path| {
        asked.borrow_mut().push(path.to_path_buf());
        None
    })?;
    Ok(asked.into_inner())
}

fn scoped(roots: &[i64]) -> String {
    roots
        .iter()
        .map(ToString::to_string)
        .collect::<Vec<_>>()
        .join(",")
}

pub(crate) fn follow_the_moved(
    tx: &Transaction<'_>,
    reconciled: &Reconciled<'_>,
    heard: &dyn Fn(&Path) -> Option<String>,
) -> Result<Followed> {
    if reconciled.walked.is_empty() {
        return Ok(Followed::default());
    }

    let mut paired = wholes_moved(tx, reconciled, heard)?;

    paired.extend(cuts_moved(tx, reconciled)?);

    if paired.is_empty() {
        return Ok(Followed::default());
    }

    let moves = follow(tx, &paired, reconciled.generation)?;
    Ok(Followed {
        rows: paired.iter().map(|pair| pair.rows() as u64).sum(),
        arrived_in_this_scan: paired.iter().map(|pair| pair.fresh as u64).sum(),
        moves,
    })
}

#[derive(Default)]
pub(crate) struct Followed {
    pub(crate) rows: u64,
    pub(crate) arrived_in_this_scan: u64,
    pub(crate) moves: Vec<Move>,
}

fn wholes_moved(
    tx: &Connection,
    reconciled: &Reconciled<'_>,
    heard: &dyn Fn(&Path) -> Option<String>,
) -> Result<Vec<Paired>> {
    let scoped = scoped(reconciled.walked);

    let mut gone = gone_from_where_spelled(
        rows(
            tx,
            &format!("seen = -?1 AND root_id IN ({scoped}) AND {WHOLE_AND_ALONE}"),
            params![reconciled.generation],
        )?,
        &Spelled::over(&Disc),
    );

    gone.extend(reconciled.gone_beside(tx, WHOLE_AND_ALONE)?);

    if gone.is_empty() {
        return Ok(Vec::new());
    }

    let arrived = rows(
        tx,
        &format!("{ARRIVED_AND_REACHED} AND root_id IN ({scoped}) AND {WHOLE_AND_ALONE}"),
        params![reconciled.generation],
    )?;

    let (mut paired, gone, arrived) = pairs(gone, arrived);

    paired.extend(pairs_by_sound(gone, arrived, heard));
    Ok(paired)
}

fn cuts_moved(tx: &Connection, reconciled: &Reconciled<'_>) -> Result<Vec<Paired>> {
    let scoped = scoped(reconciled.walked);
    let spelled = Spelled::over(&Disc);
    let mut gone: Vec<Cut> = cuts(rows(
        tx,
        &format!("seen = -?1 AND root_id IN ({scoped}) AND {CUT_OR_SHARED}"),
        params![reconciled.generation],
    )?)
    .into_iter()
    .filter(|cut| !spelled.stands(&store::path_of(&cut.path)))
    .collect();

    gone.extend(cuts(reconciled.gone_beside(tx, CUT_OR_SHARED)?));

    if gone.is_empty() {
        return Ok(Vec::new());
    }

    let arrived = cuts(rows(
        tx,
        &format!(
            "{ARRIVED_AND_REACHED} AND root_id IN ({scoped}) AND {CUT_OR_SHARED}
             AND {EVERY_ROW_AT_ITS_PATH_ARRIVED}"
        ),
        params![reconciled.generation],
    )?);

    let mut left: AHashMap<CutLikeness, Vec<Cut>> = AHashMap::new();

    for cut in gone {
        left.entry(cut.likeness()).or_default().push(cut);
    }

    let mut came: AHashMap<CutLikeness, Vec<Cut>> = AHashMap::new();

    for cut in arrived {
        came.entry(cut.likeness()).or_default().push(cut);
    }

    Ok(left
        .into_iter()
        .filter_map(|(likeness, from)| {
            let to = came.remove(&likeness)?;
            let [from] = <[Cut; 1]>::try_from(from).ok()?;
            let [to] = <[Cut; 1]>::try_from(to).ok()?;

            if !from.named_alike(&to) {
                return None;
            }
            Paired::cut(from, to)
        })
        .collect())
}

fn cuts(rows: Vec<Row>) -> Vec<Cut> {
    let mut by_path: AHashMap<String, Vec<Row>> = AHashMap::new();

    for row in rows {
        by_path.entry(row.path.clone()).or_default().push(row);
    }
    by_path
        .into_iter()
        .map(|(path, mut rows)| {
            rows.sort_by_key(|row| row.cut);
            Cut { path, rows }
        })
        .collect()
}

fn rows(tx: &Connection, narrowed: &str, bound: impl Params) -> Result<Vec<Row>> {
    let mut statement = tx
        .prepare_cached(&format!(
            "SELECT t.path, t.root_id, t.album_id, t.file_size, t.duration, t.codec,
                    t.tagged_title, t.tagged_artist, t.sample_rate, t.channels, t.span_start,
                    t.span_frames, s.print, t.packets, t.id, t.added >= ?1
               FROM tracks t
               LEFT JOIN track_studies s ON s.track_id = t.id
              WHERE {narrowed}"
        ))
        .map_err(|source| Error::store(StoreOp::Prepare, source))?;

    statement
        .query_map(bound, |row| {
            Ok(Row {
                path: row.get(0)?,
                root: row.get(1)?,
                album: row.get(2)?,
                likeness: Likeness {
                    size: row.get(3)?,
                    duration: row.get(4)?,
                    codec: row.get(5)?,
                    title: row.get(6)?,
                    artist: row.get(7)?,
                },
                rate: row.get(8)?,
                channels: row.get(9)?,
                cut: (row.get(10)?, row.get(11)?),
                print: row.get(12)?,
                packets: row.get(13)?,
                id: row.get(14)?,
                fresh: row.get(15)?,
            })
        })
        .and_then(Iterator::collect::<rusqlite::Result<Vec<_>>>)
        .map_err(|source| Error::store(StoreOp::Query, source))
}

fn pairs(gone: Vec<Row>, arrived: Vec<Row>) -> (Vec<Paired>, Vec<Row>, Vec<Row>) {
    let mut left: AHashMap<Likeness, Vec<Row>> = AHashMap::new();

    for row in gone {
        left.entry(row.likeness.clone()).or_default().push(row);
    }

    let mut came: AHashMap<Likeness, Vec<Row>> = AHashMap::new();

    for row in arrived {
        came.entry(row.likeness.clone()).or_default().push(row);
    }

    let mut paired = Vec::new();
    let mut unpaired_gone = Vec::new();

    for (likeness, from) in left {
        let Some(to) = came.remove(&likeness) else {
            unpaired_gone.extend(from);
            continue;
        };
        let (found, from_left, to_left) = told_apart(from, to);

        paired.extend(found);
        unpaired_gone.extend(from_left);
        came.insert(likeness, to_left);
    }

    let unpaired_arrived = came.into_values().flatten().collect();

    (paired, unpaired_gone, unpaired_arrived)
}

fn pairs_by_sound(
    gone: Vec<Row>,
    arrived: Vec<Row>,
    heard: &dyn Fn(&Path) -> Option<String>,
) -> Vec<Paired> {
    let mut left: AHashMap<Sound, Vec<Row>> = AHashMap::new();

    for row in gone {
        if let Some(sound) = row.sound() {
            left.entry(sound).or_default().push(row);
        }
    }

    let mut came: AHashMap<Sound, Vec<Row>> = AHashMap::new();

    for row in arrived {
        if let Some(sound) = row.sound() {
            came.entry(sound).or_default().push(row);
        }
    }

    left.into_iter()
        .filter_map(|(sound, from)| {
            let to = came.remove(&sound)?;
            let [from] = <[Row; 1]>::try_from(from).ok()?;
            let [to] = <[Row; 1]>::try_from(to).ok()?;

            (from.named_alike(&to) || sounds_alike(&from, &to, heard))
                .then(|| Paired::whole(from, to))
        })
        .collect()
}

fn sounds_alike(from: &Row, to: &Row, heard: &dyn Fn(&Path) -> Option<String>) -> bool {
    if from.packets.is_some() && to.packets.is_some() {
        return from.packets == to.packets;
    }

    let Some(studied) = from.print.as_deref() else {
        return false;
    };
    heard(&store::path_of(&to.path)).as_deref() == Some(studied)
}

fn told_apart(from: Vec<Row>, to: Vec<Row>) -> (Vec<Paired>, Vec<Row>, Vec<Row>) {
    if let ([_], [_]) = (from.as_slice(), to.as_slice()) {
        let paired = from
            .into_iter()
            .zip(to)
            .map(|(from, to)| Paired::whole(from, to))
            .collect();

        return (paired, Vec::new(), Vec::new());
    }

    let shared: Vec<Vec<usize>> = from
        .iter()
        .map(|gone| {
            to.iter()
                .map(|came| trailing_names_shared(&gone.path, &came.path))
                .collect()
        })
        .collect();
    let mut taken: Vec<(usize, usize)> = Vec::new();

    for (was, scores) in shared.iter().enumerate() {
        let Some(is) = the_one_best(scores.iter().copied()) else {
            continue;
        };

        if the_one_best(shared.iter().map(|scores| scores[is])) == Some(was) {
            taken.push((was, is));
        }
    }

    let mut from: Vec<Option<Row>> = from.into_iter().map(Some).collect();
    let mut to: Vec<Option<Row>> = to.into_iter().map(Some).collect();

    let paired = taken
        .into_iter()
        .filter_map(|(was, is)| Some(Paired::whole(from[was].take()?, to[is].take()?)))
        .collect();

    (
        paired,
        from.into_iter().flatten().collect(),
        to.into_iter().flatten().collect(),
    )
}

fn the_one_best(scores: impl Iterator<Item = usize>) -> Option<usize> {
    let mut best: Option<(usize, usize)> = None;
    let mut tied = false;

    for (at, score) in scores.enumerate() {
        match best {
            Some((_, held)) if score < held => {}
            Some((_, held)) if score == held => tied = true,

            _ => {
                best = Some((at, score));
                tied = false;
            }
        }
    }
    best.filter(|(_, score)| *score > 0 && !tied)
        .map(|(at, _)| at)
}

fn trailing_names_shared(one: &str, other: &str) -> usize {
    Path::new(one)
        .components()
        .rev()
        .zip(Path::new(other).components().rev())
        .take_while(|(mine, theirs)| mine == theirs)
        .count()
}

fn follow(tx: &Transaction<'_>, paired: &[Paired], generation: i64) -> Result<Vec<Move>> {
    let moves: Vec<Move> = paired
        .iter()
        .map(|pair| Move {
            from: store::path_of(&pair.from.path),
            to: store::path_of(&pair.to.path),
            rows: u32::try_from(pair.rows()).unwrap_or(u32::MAX),
            companions: Vec::new(),
            sidecars: Vec::new(),
        })
        .collect();

    for pair in paired {
        for &(was, is) in &pair.followed {
            refresh_from_the_arrival(tx, was, is)?;
        }
    }

    organise::files_moved(tx, &moves)?;

    for moved in &moves {
        sheeted::notes_follow_a_sheet_moved_beside(tx, &moved.from, &moved.to)?;
    }

    for pair in paired {
        tx.execute(
            "UPDATE tracks SET root_id = ?2, seen = ?3 WHERE path = ?1",
            params![pair.to.path, pair.to.root, generation],
        )
        .map_err(|source| Error::store(StoreOp::Update, source))?;
    }

    let mut into_album: AHashMap<Option<i64>, Vec<&Paired>> = AHashMap::new();

    for pair in paired {
        into_album.entry(pair.to.album).or_default().push(pair);
    }

    for (album, came) in into_album {
        settle_the_album(tx, album, &came)?;
    }

    for pair in paired {
        for &(was, _) in &pair.followed {
            store::reindex_the_track(tx, was)?;
        }
    }
    Ok(moves)
}

const RETAGGED_AS_IT_MOVED: &str = "(NOT (tracks.named_by_its_stem AND arrived.named_by_its_stem)
    AND (tracks.tagged_title  IS NOT arrived.tagged_title
      OR tracks.tagged_artist IS NOT arrived.tagged_artist))";

const UNCHANGED_AS_IT_MOVED: &str = "tracks.answered IS NOT NULL
    AND tracks.file_size      =  arrived.file_size
    AND tracks.modified       =  arrived.modified
    AND tracks.sheet_modified IS arrived.sheet_modified
    AND tracks.span_frames    IS arrived.span_frames";

const THE_FILE_AS_IT_ARRIVED: &str = "UPDATE tracks SET
         title = CASE
             WHEN tracks.answered IS NULL OR {RETAGGED} THEN arrived.title
             ELSE tracks.title END,
         artist = CASE
             WHEN tracks.answered IS NULL OR {RETAGGED} THEN arrived.artist
             ELSE tracks.artist END,
         artist_id = CASE
             WHEN tracks.answered IS NULL OR {RETAGGED} THEN arrived.artist_id
             ELSE tracks.artist_id END,
         track_number = CASE WHEN {UNCHANGED} THEN tracks.track_number ELSE arrived.track_number END,
         numbered_by_its_stem = CASE
             WHEN {UNCHANGED} THEN tracks.numbered_by_its_stem
             ELSE arrived.numbered_by_its_stem END,
         disc_number = CASE WHEN {UNCHANGED} THEN tracks.disc_number ELSE arrived.disc_number END,
         mbid = CASE
             WHEN {UNCHANGED} THEN tracks.mbid
             WHEN arrived.mbid IS NOT NULL THEN arrived.mbid
             WHEN {RETAGGED} THEN NULL
             ELSE tracks.mbid END,
         artist_mbid = CASE
             WHEN {UNCHANGED} THEN tracks.artist_mbid
             WHEN arrived.artist_mbid IS NOT NULL THEN arrived.artist_mbid
             WHEN {RETAGGED} THEN NULL
             ELSE tracks.artist_mbid END,
         release_track_mbid = CASE
             WHEN {UNCHANGED} THEN tracks.release_track_mbid
             WHEN arrived.release_track_mbid IS NOT NULL THEN arrived.release_track_mbid
             WHEN {RETAGGED} THEN NULL
             ELSE tracks.release_track_mbid END,
         isrc = CASE
             WHEN {UNCHANGED} THEN tracks.isrc
             WHEN arrived.isrc IS NOT NULL THEN arrived.isrc
             WHEN {RETAGGED} THEN NULL
             ELSE tracks.isrc END,
         vault_key = CASE
             WHEN tracks.file_size = arrived.file_size AND tracks.modified = arrived.modified
              THEN tracks.vault_key
             ELSE NULL END,
         vault_path = CASE
             WHEN tracks.file_size = arrived.file_size AND tracks.modified = arrived.modified
              THEN tracks.vault_path
             ELSE NULL END,
         vault_bits = CASE
             WHEN tracks.file_size = arrived.file_size AND tracks.modified = arrived.modified
              THEN tracks.vault_bits
             ELSE NULL END,
         asks = CASE WHEN {RETAGGED} THEN 0 ELSE tracks.asks END,
         refusals = CASE WHEN {RETAGGED} THEN 0 ELSE tracks.refusals END,
         answered = CASE WHEN {RETAGGED} THEN NULL ELSE tracks.answered END,
         duration = arrived.duration,
         sample_rate = arrived.sample_rate,
         channels = arrived.channels,
         sample_format = arrived.sample_format,
         codec = arrived.codec,
         rg_track_gain = arrived.rg_track_gain,
         rg_track_peak = arrived.rg_track_peak,
         rg_album_gain = arrived.rg_album_gain,
         rg_album_peak = arrived.rg_album_peak,
         file_size = arrived.file_size,
         modified = arrived.modified,
         sheet_modified = arrived.sheet_modified,
         tagged_title = arrived.tagged_title,
         tagged_artist = arrived.tagged_artist,
         named_by_its_stem = arrived.named_by_its_stem,
         packets = arrived.packets,
         track_total = arrived.track_total,
         title_sort = arrived.title_sort,
         artist_sort = arrived.artist_sort,
         genre = arrived.genre,
         lyrics = arrived.lyrics,
         walked = arrived.walked,
         explicit = arrived.explicit,
         composer = arrived.composer,
         probe_again = 0
       FROM tracks arrived
      WHERE tracks.id = ?1 AND arrived.id = ?2";

fn refresh_from_the_arrival(tx: &Transaction<'_>, was: i64, is: i64) -> Result<()> {
    let sql = THE_FILE_AS_IT_ARRIVED
        .replace("{RETAGGED}", RETAGGED_AS_IT_MOVED)
        .replace("{UNCHANGED}", UNCHANGED_AS_IT_MOVED);
    tx.execute(&sql, params![was, is])
        .map(drop)
        .map_err(|source| Error::store(StoreOp::Update, source))
}

fn settle_the_album(tx: &Transaction<'_>, album: Option<i64>, came: &[&Paired]) -> Result<()> {
    let from: AHashSet<Option<i64>> = came.iter().map(|pair| pair.from.album).collect();

    if let (Some(album), [Some(from)]) = (album, from.into_iter().collect::<Vec<_>>().as_slice())
        && *from != album
        && holds_nothing(tx, album)?
    {
        return enriched::gather(tx, *from, album);
    }

    for pair in came {
        tx.execute(
            "UPDATE tracks SET album_id = ?2 WHERE path = ?1",
            params![pair.to.path, album],
        )
        .map_err(|source| Error::store(StoreOp::Update, source))?;
    }
    Ok(())
}

fn holds_nothing(tx: &Transaction<'_>, album: i64) -> Result<bool> {
    tx.query_row(
        "SELECT NOT EXISTS (SELECT 1 FROM tracks WHERE album_id = ?1)",
        params![album],
        |row| row.get(0),
    )
    .map_err(|source| Error::store(StoreOp::Query, source))
}

#[cfg(test)]
mod tests {
    use super::*;

    struct FoldingVolume {
        spelled: Vec<PathBuf>,
    }

    impl FoldingVolume {
        fn new(spelled: &[&str]) -> Self {
            Self {
                spelled: spelled.iter().map(PathBuf::from).collect(),
            }
        }
    }

    impl Volume for FoldingVolume {
        fn exists(&self, path: &Path) -> bool {
            let folded = path.to_string_lossy().to_lowercase();
            self.spelled
                .iter()
                .any(|held| held.to_string_lossy().to_lowercase() == folded)
        }

        fn names_in(&self, folder: &Path) -> Option<Vec<OsString>> {
            let names: Vec<OsString> = self
                .spelled
                .iter()
                .filter(|held| held.parent() == Some(folder))
                .filter_map(|held| held.file_name().map(OsString::from))
                .collect();
            Some(names)
        }
    }

    fn row(path: &str) -> Row {
        Row {
            id: 1,
            path: path.to_owned(),
            root: Some(1),
            album: None,
            likeness: Likeness {
                size: 10,
                duration: None,
                codec: 1,
                title: None,
                artist: None,
            },
            rate: 44_100,
            channels: 2,
            cut: (0, None),
            packets: None,
            print: None,
            fresh: true,
        }
    }

    fn paths(rows: &[Row]) -> Vec<&str> {
        rows.iter().map(|row| row.path.as_str()).collect()
    }

    #[test]
    fn a_name_the_volume_finds_only_by_folding_case_is_not_a_file_standing() {
        let volume = FoldingVolume::new(&[
            "/music",
            "/music/album",
            "/music/album/song.flac",
            "/music/Other",
            "/music/Other/Kept.flac",
        ]);
        let spelled = Spelled::over(&volume);

        assert!(spelled.stands(Path::new("/music/album/song.flac")));
        assert!(spelled.stands(Path::new("/music/Other/Kept.flac")));
        assert!(!spelled.stands(Path::new("/music/album/Song.flac")));
        assert!(!spelled.stands(Path::new("/music/Album/song.flac")));
        assert!(!spelled.stands(Path::new("/music/album/missing.flac")));
    }

    #[test]
    fn a_row_renamed_only_in_case_is_gone_though_the_old_spelling_still_opens() {
        let volume = FoldingVolume::new(&[
            "/music",
            "/music/album",
            "/music/album/song.flac",
            "/music/album/same.flac",
        ]);
        let rows = vec![
            row("/music/Album/song.flac"),
            row("/music/album/Song.flac"),
            row("/music/album/same.flac"),
        ];

        let gone = gone_from_where_spelled(rows, &Spelled::over(&volume));

        assert_eq!(
            paths(&gone),
            ["/music/Album/song.flac", "/music/album/Song.flac"]
        );
    }
}
