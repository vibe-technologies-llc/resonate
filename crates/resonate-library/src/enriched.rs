use std::time::{Duration, SystemTime, UNIX_EPOCH};

use resonate_core::{AlbumId, ArtistId, Frames, MediaLocation, SampleRate, TrackId};
use rusqlite::{
    Connection, OptionalExtension, Row, Transaction, params, params_from_iter, types::Value,
};

use crate::{
    Agreement, AlbumToAsk, ArtistProfile, ArtistRelease, ArtistToAsk, Certainty, CoverArt,
    CoverSource, Credit, Error, Fruitless, HeardAs, ImageFormat, Isrc, Link, Mbid, Medium,
    PERFORMERS_WEIGHED_AT_MOST, Recording, RecordingRelease, Release, ReleaseGroup, ReleaseTrack,
    Result, StoreOp, TrackToAsk, Unfinished, VaultKey, Waits,
    enrich::Pressing,
    model::{CoverFrom, CoverWanted},
    store,
};

const ONE_DISC: u32 = 1;

const UNCOVERED: &str = "albums.cover_print IS NULL AND albums.cover_path IS NULL";

const WAITS_DOUBLE_AT_MOST: u32 = 5;

pub const COVERS_ASKED_AGAIN_AFTER: Duration = Duration::from_secs(30 * 24 * 60 * 60);

pub const PORTRAITS_ASKED_AGAIN_AFTER: Duration = Duration::from_secs(30 * 24 * 60 * 60);

const HOLDS_RELEASE_ROWS: &str =
    "EXISTS (SELECT 1 FROM release_tracks rt WHERE rt.album_id = a.id)";

const HOLDS_AN_UNPAIRED_ROW: &str =
    "EXISTS (SELECT 1 FROM release_tracks rt WHERE rt.album_id = a.id AND rt.track_id IS NULL)";

const HOLDS_AN_UNPAIRED_TRACK: &str = "EXISTS (SELECT 1 FROM tracks t WHERE t.album_id = a.id
                 AND NOT EXISTS (SELECT 1 FROM release_tracks rt WHERE rt.track_id = t.id))";

const IS_PAIRED: &str = "EXISTS (SELECT 1 FROM release_tracks rt WHERE rt.track_id = t.id)";

const HOLDS_A_GROUP_ALONE: &str = "(a.release_group IS NOT NULL AND a.mbid IS NULL)";

const ASKED_NOW: &str = "1";

fn waited_its_turn(row: &str) -> String {
    let earned = doubled("?2", &format!("{row}.asks"));
    let bad_day = doubled("?5", &format!("{row}.refusals"));
    format!("{row}.asked + (CASE WHEN {row}.refusals > 0 THEN {bad_day} ELSE {earned} END) < ?3")
}

pub(crate) fn doubled(wait: &str, count: &str) -> String {
    format!("{wait} * (1 << min(max({count} - 1, 0), {WAITS_DOUBLE_AT_MOST}))")
}

pub fn due_again(row: &str) -> String {
    let waited = waited_its_turn(row);
    format!(
        "(?1 OR {row}.asked IS NULL
                 OR ({row}.answered IS NULL AND {waited})
                 OR ({row}.answered IS NOT NULL AND {row}.answered < ?4
                     AND {row}.asks = 0 AND {row}.refusals = 0)
                 OR ({row}.answered IS NOT NULL
                     AND ({row}.answered < ?4 OR {row}.refusals > 0) AND {waited}))"
    )
}

fn album_due() -> String {
    format!(
        "({} OR ({HOLDS_A_GROUP_ALONE} AND {}))",
        due_again("a"),
        waited_its_turn("a")
    )
}

type Pairing<'a> = &'a dyn Fn(&ReleaseRow, &CatalogRow) -> bool;

struct ReleaseRow {
    id: i64,
    disc: u32,
    position: u32,
    recording: Option<String>,
    track: Option<String>,
    isrc: Option<String>,
    folded: String,
    paired: Option<i64>,
}

struct CatalogRow {
    id: i64,
    recording: Option<String>,
    release_track: Option<String>,
    disc: Option<u32>,
    number: Option<u32>,
    folded: String,
}

struct HeldWant {
    track: Option<String>,
    recording: Option<String>,
    disc: i64,
    position: i64,
    title_words: String,
    wanted: i64,
    tried: Option<i64>,
    offered: Option<String>,
    misses: i64,
    forgotten: Vec<(String, i64)>,
    isrcs: Vec<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Carried {
    Track,
    Recording,
    Seat,
}

impl Carried {
    const RANKED: [Self; 3] = [Self::Track, Self::Recording, Self::Seat];

    fn of(rank: usize) -> Option<Self> {
        Self::RANKED.get(rank).copied()
    }
}

pub(crate) fn folded_title(title: &str) -> String {
    title
        .chars()
        .filter(|glyph| glyph.is_alphanumeric())
        .flat_map(char::to_lowercase)
        .collect()
}

pub(crate) fn stripped_title(title: &str) -> String {
    folded_title(&store::folded_letters(title))
}

pub(crate) fn note_enrichment_began(
    tx: &Transaction<'_>,
    refresh: bool,
    now: SystemTime,
) -> Result<()> {
    tx.execute(
        "INSERT INTO enrichment (id, refresh, began) VALUES (1, ?1, ?2)
         ON CONFLICT(id) DO UPDATE SET refresh = excluded.refresh, began = excluded.began",
        params![i64::from(refresh), store::to_nanos(now)],
    )
    .map(drop)
    .map_err(|source| Error::store(StoreOp::Insert, source))
}

pub(crate) fn note_enrichment_finished(tx: &Transaction<'_>) -> Result<()> {
    tx.execute("DELETE FROM enrichment", [])
        .map(drop)
        .map_err(|source| Error::store(StoreOp::Delete, source))
}

pub(crate) fn unfinished_enrichment(connection: &Connection) -> Result<Option<Unfinished>> {
    connection
        .query_row(
            "SELECT refresh, began FROM enrichment WHERE id = 1",
            [],
            |row| {
                Ok(Unfinished {
                    refresh: row.get::<_, i64>(0)? != 0,
                    began: store::from_nanos(row.get(1)?),
                })
            },
        )
        .optional()
        .map_err(|source| Error::store(StoreOp::Query, source))
}

pub(crate) fn stamp_album_asked(
    tx: &Transaction<'_>,
    album: AlbumId,
    why: Fruitless,
    now: SystemTime,
) -> Result<()> {
    let changed = tx
        .execute(
            "UPDATE albums SET
                 asked    = ?1,
                 asks     = asks + ?2,
                 refusals = CASE WHEN ?3 THEN refusals + 1 ELSE 0 END
             WHERE id = ?4",
            params![
                store::to_nanos(now),
                why.asks(),
                why.refused(),
                album.get() as i64
            ],
        )
        .map_err(|source| Error::store(StoreOp::Update, source))?;

    if changed == 0 {
        return Err(Error::UnknownAlbum(album));
    }
    Ok(())
}

pub(crate) fn land_release(
    tx: &Transaction<'_>,
    album: AlbumId,
    release: &Release,
    pressing: Pressing,
    now: SystemTime,
) -> Result<()> {
    let id = album.get() as i64;
    let (fit, as_held) = match pressing {
        Pressing::Fitted(fit) => (fit.stored(), false),
        Pressing::AsHeld => (None, true),
    };

    let changed = tx
        .execute(
            "UPDATE albums SET
                 mbid           = ?1,
                 release_group  = ?2,
                 release_title  = ?3,
                 date           = ?4,
                 country        = ?5,
                 label          = ?6,
                 catalog_number = ?7,
                 barcode        = ?8,
                 kind           = ?9,
                 disambiguation = ?10,
                 year           = coalesce(year, ?11),
                 front_cover    = ?14,
                 pressing_fit   = CASE WHEN ?16 AND mbid IS ?1 THEN pressing_fit ELSE ?15 END,
                 asks           = 0,
                 refusals       = 0,
                 asked          = ?12,
                 answered       = ?12
             WHERE id = ?13",
            params![
                release.id.as_str(),
                release.group.as_ref().map(Mbid::as_str),
                release.title,
                release.date,
                release.country,
                release.label,
                release.catalog_number,
                release.barcode,
                release.kind,
                release.disambiguation,
                release.date.as_deref().and_then(store::year),
                store::to_nanos(now),
                id,
                release.has_front_cover,
                fit,
                as_held,
            ],
        )
        .map_err(|source| Error::store(StoreOp::Update, source))?;

    if changed == 0 {
        return Err(Error::UnknownAlbum(album));
    }

    gather_under(tx, id, &release.id)?;

    let held = wants_under(tx, id)?;

    tx.execute(
        "DELETE FROM release_tracks WHERE album_id = ?1",
        params![id],
    )
    .map_err(|source| Error::store(StoreOp::Delete, source))?;
    tx.execute("DELETE FROM album_links WHERE album_id = ?1", params![id])
        .map_err(|source| Error::store(StoreOp::Delete, source))?;
    write_links(tx, "album_links", "album_id", id, &release.links)?;
    write_media(tx, id, &release.media)?;
    write_credit(tx, id, &release.credit)?;

    let mut insert = tx
        .prepare(
            "INSERT INTO release_tracks (
                 album_id, disc, position, number, title, artist, recording_mbid, track_mbid,
                 length_ms, isrc, folded
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)
             RETURNING id",
        )
        .map_err(|source| Error::store(StoreOp::Prepare, source))?;

    for medium in &release.media {
        for track in &medium.tracks {
            let row: i64 = insert
                .query_row(
                    params![
                        id,
                        i64::from(medium.position),
                        i64::from(track.position),
                        track.number,
                        track.title,
                        track.artist,
                        track.recording.as_ref().map(Mbid::as_str),
                        track.track.as_ref().map(Mbid::as_str),
                        track
                            .length
                            .map(|length| i64::try_from(length.as_millis()).unwrap_or(i64::MAX)),
                        track.isrcs.first(),
                        release_track_haystack(release, track),
                    ],
                    |row| row.get(0),
                )
                .map_err(|source| Error::store(StoreOp::Insert, source))?;

            code(tx, row, &track.isrcs)?;
            write_links(
                tx,
                "release_track_links",
                "release_track_id",
                row,
                &track.links,
            )?;
        }
    }

    drop(insert);

    want_again(tx, id, held)
}

pub(crate) fn forget_the_match(tx: &Transaction<'_>, album: AlbumId) -> Result<bool> {
    let id = album.get() as i64;
    let matched: Option<(Option<String>, Option<String>)> = tx
        .query_row(
            "SELECT mbid, release_group FROM albums WHERE id = ?1",
            params![id],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .optional()
        .map_err(|source| Error::store(StoreOp::Query, source))?;
    let Some((release, group)) = matched else {
        return Err(Error::UnknownAlbum(album));
    };

    let Some(refused) = release.or(group) else {
        return Ok(false);
    };

    tx.execute(
        "INSERT OR IGNORE INTO refused_releases (album_id, mbid) VALUES (?1, ?2)",
        params![id, refused],
    )
    .map_err(|source| Error::store(StoreOp::Insert, source))?;
    tx.execute(
        "UPDATE tracks SET
             probe_again        = probe_again
                                  OR coalesce(mbid IN (SELECT recording_mbid FROM release_tracks
                                                        WHERE album_id = ?1), 0)
                                  OR coalesce(isrc IN (SELECT isrc FROM release_tracks
                                                        WHERE album_id = ?1), 0),
             title              = coalesce(tagged_title, title),
             artist             = coalesce(tagged_artist, artist),
             release_title      = NULL,
             release_track_mbid = CASE WHEN release_track_mbid IN
                                      (SELECT track_mbid FROM release_tracks WHERE album_id = ?1)
                                  THEN NULL ELSE release_track_mbid END,
             mbid               = CASE WHEN mbid IN
                                      (SELECT recording_mbid FROM release_tracks WHERE album_id = ?1)
                                  THEN NULL ELSE mbid END,
             isrc               = CASE WHEN isrc IN
                                      (SELECT isrc FROM release_tracks WHERE album_id = ?1)
                                  THEN NULL ELSE isrc END,
             asks               = 0,
             refusals           = 0,
             asked              = NULL,
             answered           = NULL
         WHERE album_id = ?1",
        params![id],
    )
    .map_err(|source| Error::store(StoreOp::Update, source))?;
    let_go_of_the_archives_cover(tx, id)?;
    tx.execute(
        "UPDATE albums SET
             mbid           = NULL,
             release_group  = NULL,
             release_title  = NULL,
             date           = NULL,
             country        = NULL,
             kind           = NULL,
             disambiguation = NULL,
             front_cover    = NULL,
             cover_source   = CASE WHEN cover_source = ?2 THEN ?3 ELSE cover_source END,
             asks           = 0,
             refusals       = 0,
             asked          = NULL,
             answered       = NULL
         WHERE id = ?1",
        params![
            id,
            store::cover_source_code(CoverSource::Archive),
            store::cover_source_code(CoverSource::File),
        ],
    )
    .map_err(|source| Error::store(StoreOp::Update, source))?;

    for taken in [
        "DELETE FROM release_tracks WHERE album_id = ?1",
        "DELETE FROM release_media WHERE album_id = ?1",
        "DELETE FROM album_links WHERE album_id = ?1",
        "DELETE FROM release_credits WHERE album_id = ?1",
    ] {
        tx.execute(taken, params![id])
            .map_err(|source| Error::store(StoreOp::Delete, source))?;
    }

    store::reindex_the_tracks_on(tx, id)?;

    Ok(true)
}

pub(crate) fn forget_what_was_fetched_for(
    tx: &Transaction<'_>,
    track: TrackId,
) -> Result<Option<AlbumId>> {
    let id = track.get() as i64;
    let album = tx
        .query_row(
            "UPDATE tracks SET
                 title              = coalesce(tagged_title, title),
                 artist             = coalesce(tagged_artist, artist),
                 release_title      = NULL,
                 release_track_mbid = NULL,
                 asks               = 0,
                 refusals           = 0,
                 asked              = NULL,
                 answered           = NULL
              WHERE id = ?1
             RETURNING album_id",
            params![id],
            |row| row.get::<_, Option<i64>>(0),
        )
        .optional()
        .map_err(|source| Error::store(StoreOp::Update, source))?
        .ok_or(Error::UnknownTrack(track))?;

    if let Some(album) = album {
        let_go_of_the_archives_cover(tx, album)?;
        tx.execute(
            "UPDATE albums SET
                 cover_source = CASE WHEN cover_source = ?2 THEN ?3 ELSE cover_source END,
                 cover_asked  = NULL,
                 asks         = 0,
                 refusals     = 0,
                 asked        = NULL,
                 answered     = NULL
              WHERE id = ?1",
            params![
                album,
                store::cover_source_code(CoverSource::Archive),
                store::cover_source_code(CoverSource::File),
            ],
        )
        .map_err(|source| Error::store(StoreOp::Update, source))?;
    }

    store::reindex_the_track(tx, id)?;

    album
        .map(|album| AlbumId::new(album as u64).map_err(Error::from))
        .transpose()
}

pub(crate) fn forgive(tx: &Transaction<'_>, album: AlbumId, mbid: &Mbid) -> Result<()> {
    tx.execute(
        "DELETE FROM refused_releases WHERE album_id = ?1 AND mbid = ?2",
        params![album.get() as i64, mbid.as_str()],
    )
    .map(drop)
    .map_err(|source| Error::store(StoreOp::Delete, source))
}

pub(crate) fn refuses(tx: &Connection, album: AlbumId, mbid: &Mbid) -> Result<bool> {
    tx.query_row(
        "SELECT EXISTS (SELECT 1 FROM refused_releases WHERE album_id = ?1 AND mbid = ?2)",
        params![album.get() as i64, mbid.as_str()],
        |row| row.get(0),
    )
    .map_err(|source| Error::store(StoreOp::Query, source))
}

fn release_track_haystack(release: &Release, track: &ReleaseTrack) -> String {
    let credited = release.credited_as();
    let artist = track.artist.as_deref().unwrap_or(&credited);

    store::folded_letters(&format!("{} {artist} {}", track.title, release.title))
}

pub(crate) fn land_release_group(
    tx: &Transaction<'_>,
    album: AlbumId,
    group: &ReleaseGroup,
    now: SystemTime,
) -> Result<()> {
    let id = album.get() as i64;
    let changed = tx
        .execute(
            "UPDATE albums SET
                 release_group  = ?1,
                 kind           = coalesce(kind, ?2),
                 date           = coalesce(date, ?3),
                 year           = coalesce(year, ?4),
                 disambiguation = coalesce(disambiguation, ?5),
                 refusals       = 0,
                 answered       = ?6
             WHERE id = ?7",
            params![
                group.id.as_str(),
                group.kind,
                group.first_released,
                group.first_released.as_deref().and_then(store::year),
                group.disambiguation,
                store::to_nanos(now),
                id,
            ],
        )
        .map_err(|source| Error::store(StoreOp::Update, source))?;

    if changed == 0 {
        return Err(Error::UnknownAlbum(album));
    }

    for taken in [
        "DELETE FROM album_links WHERE album_id = ?1",
        "DELETE FROM release_credits WHERE album_id = ?1",
    ] {
        tx.execute(taken, params![id])
            .map_err(|source| Error::store(StoreOp::Delete, source))?;
    }
    write_links(tx, "album_links", "album_id", id, &group.links)
}

fn write_credit(tx: &Transaction<'_>, album: i64, credit: &[Credit]) -> Result<()> {
    tx.execute(
        "DELETE FROM release_credits WHERE album_id = ?1",
        params![album],
    )
    .map_err(|source| Error::store(StoreOp::Delete, source))?;

    let mut insert = tx
        .prepare_cached(
            "INSERT INTO release_credits (album_id, position, name, joined_by, mbid)
             VALUES (?1, ?2, ?3, ?4, ?5)",
        )
        .map_err(|source| Error::store(StoreOp::Prepare, source))?;

    for (position, credited) in credit.iter().enumerate() {
        insert
            .execute(params![
                album,
                i64::try_from(position).unwrap_or(i64::MAX),
                credited.name,
                credited.joined_by,
                credited.mbid.as_ref().map(Mbid::as_str),
            ])
            .map_err(|source| Error::store(StoreOp::Insert, source))?;
    }
    Ok(())
}

fn write_media(tx: &Transaction<'_>, album: i64, media: &[Medium]) -> Result<()> {
    tx.execute(
        "DELETE FROM release_media WHERE album_id = ?1",
        params![album],
    )
    .map_err(|source| Error::store(StoreOp::Delete, source))?;

    let mut insert = tx
        .prepare(
            "INSERT INTO release_media (album_id, position, format, title)
             VALUES (?1, ?2, ?3, ?4)",
        )
        .map_err(|source| Error::store(StoreOp::Prepare, source))?;

    for medium in media {
        insert
            .execute(params![
                album,
                i64::from(medium.position),
                medium.format,
                medium.title
            ])
            .map_err(|source| Error::store(StoreOp::Insert, source))?;
    }

    Ok(())
}

fn gather_under(tx: &Transaction<'_>, album: i64, release: &Mbid) -> Result<()> {
    let key = store::release_key(release.as_str());

    for other in albums_sharing(tx, album, release.as_str(), &key)? {
        gather(tx, album, other)?;
    }

    store::key_album(tx, &key, album)
}

fn albums_sharing(tx: &Transaction<'_>, album: i64, release: &str, key: &str) -> Result<Vec<i64>> {
    let mut statement = tx
        .prepare(
            "SELECT DISTINCT a.id FROM albums a
               LEFT JOIN album_keys k ON k.album_id = a.id
              WHERE a.id != ?1 AND (a.mbid = ?2 OR k.key = ?3)",
        )
        .map_err(|source| Error::store(StoreOp::Prepare, source))?;

    statement
        .query_map(params![album, release, key], |row| row.get(0))
        .and_then(Iterator::collect::<rusqlite::Result<Vec<_>>>)
        .map_err(|source| Error::store(StoreOp::Query, source))
}

fn let_go_of_the_archives_cover(tx: &Transaction<'_>, album: i64) -> Result<()> {
    tx.execute(
        "DELETE FROM album_covers
          WHERE album_id = ?1 AND (SELECT cover_source FROM albums WHERE id = ?1) = ?2",
        params![album, store::cover_source_code(CoverSource::Archive)],
    )
    .map(drop)
    .map_err(|source| Error::store(StoreOp::Delete, source))
}

pub(crate) fn gather(tx: &Transaction<'_>, into: i64, other: i64) -> Result<()> {
    tracing::debug!(
        into,
        other,
        "two albums the catalog grouped apart hold one release and are gathered"
    );

    for moving in [
        "UPDATE tracks SET album_id = ?1 WHERE album_id = ?2",
        "UPDATE release_tracks SET album_id = ?1 WHERE album_id = ?2",
        "UPDATE album_keys SET album_id = ?1 WHERE album_id = ?2",
        "UPDATE OR IGNORE refused_releases SET album_id = ?1 WHERE album_id = ?2",
    ] {
        tx.execute(moving, params![into, other])
            .map_err(|source| Error::store(StoreOp::Update, source))?;
    }

    let uncovered = tx
        .query_row(
            &format!("SELECT {UNCOVERED} FROM albums WHERE id = ?1"),
            params![into],
            |row| row.get::<_, bool>(0),
        )
        .optional()
        .map_err(|source| Error::store(StoreOp::Query, source))?
        .unwrap_or(false);

    tx.execute(
        "UPDATE albums SET
             artist_id     = CASE WHEN albums.artist_id IS o.artist_id THEN albums.artist_id END,
             cover_source  = CASE WHEN ?3 THEN o.cover_source ELSE albums.cover_source END,
             cover_key     = CASE WHEN ?3 THEN o.cover_key ELSE albums.cover_key END,
             cover_path    = CASE WHEN ?3 THEN o.cover_path ELSE albums.cover_path END,
             favourite     = coalesce(min(albums.favourite, o.favourite), albums.favourite, o.favourite),
             year          = coalesce(albums.year, o.year),
             tagged_tracks = coalesce(albums.tagged_tracks, o.tagged_tracks),
             tagged_sort   = coalesce(albums.tagged_sort, o.tagged_sort)
          FROM (SELECT * FROM albums WHERE id = ?2) AS o
         WHERE albums.id = ?1",
        params![into, other, uncovered],
    )
    .map_err(|source| Error::store(StoreOp::Update, source))?;

    if uncovered {
        tx.execute(
            "UPDATE album_covers SET album_id = ?1 WHERE album_id = ?2",
            params![into, other],
        )
        .map_err(|source| Error::store(StoreOp::Update, source))?;
    }

    store::let_go_of_the_cover(tx, other)?;
    tx.execute("DELETE FROM albums WHERE id = ?1", params![other])
        .map(drop)
        .map_err(|source| Error::store(StoreOp::Delete, source))
}

pub(crate) fn code(tx: &Transaction<'_>, release_track: i64, isrcs: &[String]) -> Result<()> {
    let mut insert = tx
        .prepare_cached(
            "INSERT INTO release_track_isrcs (release_track_id, isrc) VALUES (?1, ?2)
             ON CONFLICT DO NOTHING",
        )
        .map_err(|source| Error::store(StoreOp::Prepare, source))?;

    for isrc in isrcs {
        insert
            .execute(params![release_track, isrc])
            .map_err(|source| Error::store(StoreOp::Insert, source))?;
    }
    Ok(())
}

fn wants_under(tx: &Transaction<'_>, album: i64) -> Result<Vec<HeldWant>> {
    let mut statement = tx
        .prepare(
            "SELECT rt.track_mbid, rt.recording_mbid, rt.disc, rt.position, words_of(rt.title),
                    w.wanted, w.tried, w.offered, w.misses, w.id, rt.id
               FROM wants w JOIN release_tracks rt ON rt.id = w.release_track_id
              WHERE rt.album_id = ?1",
        )
        .map_err(|source| Error::store(StoreOp::Prepare, source))?;
    let mut coded_as = tx
        .prepare("SELECT isrc FROM release_track_isrcs WHERE release_track_id = ?1")
        .map_err(|source| Error::store(StoreOp::Prepare, source))?;
    let mut forgotten_for = tx
        .prepare(
            "SELECT taken_from, forgotten FROM forgotten_deliveries
              WHERE want_id = ?1",
        )
        .map_err(|source| Error::store(StoreOp::Prepare, source))?;

    let held = statement
        .query_map(params![album], |row| {
            let want = HeldWant {
                track: row.get(0)?,
                recording: row.get(1)?,
                disc: row.get(2)?,
                position: row.get(3)?,
                title_words: row.get(4)?,
                wanted: row.get(5)?,
                tried: row.get(6)?,
                offered: row.get(7)?,
                misses: row.get(8)?,
                forgotten: Vec::new(),
                isrcs: Vec::new(),
            };
            Ok((row.get::<_, i64>(9)?, row.get::<_, i64>(10)?, want))
        })
        .and_then(Iterator::collect::<rusqlite::Result<Vec<_>>>)
        .map_err(|source| Error::store(StoreOp::Query, source))?;

    held.into_iter()
        .map(|(id, release_track, want)| {
            let forgotten = forgotten_for
                .query_map(params![id], |row| Ok((row.get(0)?, row.get(1)?)))
                .and_then(Iterator::collect::<rusqlite::Result<Vec<_>>>)
                .map_err(|source| Error::store(StoreOp::Query, source))?;
            let isrcs = coded_as
                .query_map(params![release_track], |row| row.get(0))
                .and_then(Iterator::collect::<rusqlite::Result<Vec<_>>>)
                .map_err(|source| Error::store(StoreOp::Query, source))?;
            Ok(HeldWant {
                forgotten,
                isrcs,
                ..want
            })
        })
        .collect()
}

fn want_again(tx: &Transaction<'_>, album: i64, held: Vec<HeldWant>) -> Result<()> {
    let mut landing = Vec::with_capacity(held.len());

    for want in held {
        if let Some((carried, row)) = row_again(tx, album, &want)? {
            landing.push((carried, row, want));
        }
    }

    landing.sort_by_key(|(carried, ..)| *carried);

    let mut insert = tx
        .prepare(
            "INSERT INTO wants (release_track_id, wanted, tried, offered, misses)
             VALUES (?1, ?2, ?3, ?4, ?5)
             ON CONFLICT(release_track_id) DO NOTHING",
        )
        .map_err(|source| Error::store(StoreOp::Prepare, source))?;
    let mut remember = tx
        .prepare(
            "INSERT INTO forgotten_deliveries (want_id, taken_from, forgotten)
             VALUES (?1, ?2, ?3)",
        )
        .map_err(|source| Error::store(StoreOp::Prepare, source))?;

    for (_, row, want) in landing {
        code(tx, row, &want.isrcs)?;

        let landed = insert
            .execute(params![
                row,
                want.wanted,
                want.tried,
                want.offered,
                want.misses
            ])
            .map_err(|source| Error::store(StoreOp::Insert, source))?;

        if landed == 0 {
            continue;
        }

        let id = tx.last_insert_rowid();

        for (taken_from, forgotten) in &want.forgotten {
            remember
                .execute(params![id, taken_from, forgotten])
                .map_err(|source| Error::store(StoreOp::Insert, source))?;
        }
    }

    Ok(())
}

fn row_again(tx: &Transaction<'_>, album: i64, want: &HeldWant) -> Result<Option<(Carried, i64)>> {
    let found: Option<(i64, i64)> = tx
        .query_row(
            "SELECT id,
                    CASE WHEN track_mbid = ?2     THEN 0
                         WHEN recording_mbid = ?3 THEN 1
                         ELSE 2 END
               FROM release_tracks
              WHERE album_id = ?1
                AND (track_mbid = ?2 OR recording_mbid = ?3
                     OR (disc = ?4 AND position = ?5 AND words_of(title) = ?6))
              ORDER BY 2
              LIMIT 1",
            params![
                album,
                want.track,
                want.recording,
                want.disc,
                want.position,
                want.title_words
            ],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .optional()
        .map_err(|source| Error::store(StoreOp::Query, source))?;

    Ok(found.and_then(|(row, rank)| {
        Carried::of(usize::try_from(rank).unwrap_or(usize::MAX)).map(|carried| (carried, row))
    }))
}

fn write_links(
    tx: &Transaction<'_>,
    table: &str,
    column: &str,
    owner: i64,
    links: &[Link],
) -> Result<()> {
    if links.is_empty() {
        return Ok(());
    }

    let mut insert = tx
        .prepare(&format!(
            "INSERT INTO {table} ({column}, relation, provider, url) VALUES (?1, ?2, ?3, ?4)
             ON CONFLICT DO NOTHING"
        ))
        .map_err(|source| Error::store(StoreOp::Prepare, source))?;

    for link in links {
        insert
            .execute(params![
                owner,
                store::relation_code(link.relation),
                store::service_code(link.service),
                link.url,
            ])
            .map_err(|source| Error::store(StoreOp::Insert, source))?;
    }
    Ok(())
}

pub(crate) fn rematch_release_tracks(tx: &Transaction<'_>, album: AlbumId) -> Result<u32> {
    let id = album.get() as i64;
    let rows = release_rows(tx, id)?;
    let tracks = catalog_rows(tx, id)?;
    let discs = rows.iter().map(|row| row.disc).max().unwrap_or(ONE_DISC);

    let mut matched: Vec<Option<i64>> = vec![None; rows.len()];
    let mut taken = vec![false; tracks.len()];
    let at_its_place = |row: &ReleaseRow, track: &CatalogRow| {
        track.number == Some(row.position)
            && track.disc.or((discs == ONE_DISC).then_some(ONE_DISC)) == Some(row.disc)
    };
    let passes: [Pairing<'_>; 5] = [
        &|row, track| row.recording.is_some() && row.recording == track.recording,
        &|row, track| row.track.is_some() && row.track == track.release_track,
        &|row, track| row.folded == track.folded && at_its_place(row, track),
        &|row, track| row.folded == track.folded,
        &at_its_place,
    ];

    for pairs in passes {
        pair(&rows, &tracks, &mut matched, &mut taken, pairs);
    }

    let mut update = tx
        .prepare("UPDATE release_tracks SET track_id = ?1 WHERE id = ?2")
        .map_err(|source| Error::store(StoreOp::Prepare, source))?;
    let mut identify = tx
        .prepare(
            "UPDATE tracks SET mbid = coalesce(mbid, ?1),
                               release_track_mbid = coalesce(release_track_mbid, ?2),
                               isrc = coalesce(isrc, ?3)
              WHERE id = ?4
                AND ((mbid IS NULL AND ?1 IS NOT NULL)
                  OR (release_track_mbid IS NULL AND ?2 IS NOT NULL)
                  OR (isrc IS NULL AND ?3 IS NOT NULL))",
        )
        .map_err(|source| Error::store(StoreOp::Prepare, source))?;
    let mut moved = 0;

    for (row, track) in rows.iter().zip(&matched) {
        if let Some(track) = track {
            identify
                .execute(params![row.recording, row.track, row.isrc, track])
                .map_err(|source| Error::store(StoreOp::Update, source))?;
        }

        if row.paired == *track {
            continue;
        }

        update
            .execute(params![track, row.id])
            .map_err(|source| Error::store(StoreOp::Update, source))?;
        moved += 1;
    }

    Ok(moved)
}

fn pair(
    rows: &[ReleaseRow],
    tracks: &[CatalogRow],
    matched: &mut [Option<i64>],
    taken: &mut [bool],
    pairs: Pairing<'_>,
) {
    for (at, row) in rows.iter().enumerate() {
        if matched[at].is_some() {
            continue;
        }

        let found = tracks
            .iter()
            .enumerate()
            .find(|(candidate, track)| !taken[*candidate] && pairs(row, track));

        if let Some((candidate, track)) = found {
            matched[at] = Some(track.id);
            taken[candidate] = true;
        }
    }
}

fn release_rows(tx: &Transaction<'_>, album: i64) -> Result<Vec<ReleaseRow>> {
    let mut statement = tx
        .prepare(
            "SELECT id, disc, position, recording_mbid, track_mbid, isrc, title, track_id
               FROM release_tracks WHERE album_id = ?1 ORDER BY disc, position",
        )
        .map_err(|source| Error::store(StoreOp::Prepare, source))?;

    statement
        .query_map(params![album], |row| {
            Ok(ReleaseRow {
                id: row.get(0)?,
                disc: row.get(1)?,
                position: row.get(2)?,
                recording: row.get(3)?,
                track: row.get(4)?,
                isrc: row.get(5)?,
                folded: folded_title(&row.get::<_, String>(6)?),
                paired: row.get(7)?,
            })
        })
        .and_then(Iterator::collect::<rusqlite::Result<Vec<_>>>)
        .map_err(|source| Error::store(StoreOp::Query, source))
}

fn catalog_rows(tx: &Transaction<'_>, album: i64) -> Result<Vec<CatalogRow>> {
    let mut statement = tx
        .prepare(
            "SELECT id, mbid, release_track_mbid, disc_number, track_number, title
               FROM tracks WHERE album_id = ?1 ORDER BY disc_number, track_number, id",
        )
        .map_err(|source| Error::store(StoreOp::Prepare, source))?;

    statement
        .query_map(params![album], |row| {
            Ok(CatalogRow {
                id: row.get(0)?,
                recording: row.get(1)?,
                release_track: row.get(2)?,
                disc: row.get(3)?,
                number: row.get(4)?,
                folded: folded_title(&row.get::<_, String>(5)?),
            })
        })
        .and_then(Iterator::collect::<rusqlite::Result<Vec<_>>>)
        .map_err(|source| Error::store(StoreOp::Query, source))
}

pub(crate) fn land_archive_cover(
    tx: &Transaction<'_>,
    album: AlbumId,
    art: &CoverArt,
) -> Result<bool> {
    let bettering = store::held_picture(tx, album.get() as i64, None)?
        .is_some_and(|held| store::betters(art, &held));
    let landed = tx
        .execute(
            "UPDATE albums SET cover_source = ?1
              WHERE id = ?2 AND (cover_print IS NULL OR ?3) AND cover_path IS NULL",
            params![
                store::cover_source_code(CoverSource::Archive),
                album.get() as i64,
                bettering,
            ],
        )
        .map(|changed| changed > 0)
        .map_err(|source| Error::store(StoreOp::Update, source))?;

    if landed {
        store::keep_the_cover(tx, album.get() as i64, art)?;
    }
    Ok(landed)
}

pub(crate) fn land_unheld_cover(
    tx: &Transaction<'_>,
    group: &Mbid,
    art: Option<&CoverArt>,
    at: SystemTime,
) -> Result<()> {
    tx.execute(
        "INSERT INTO unheld_covers (release_group, cover, asked) VALUES (?1, ?2, ?3)
         ON CONFLICT(release_group)
         DO UPDATE SET cover = coalesce(excluded.cover, cover), asked = excluded.asked",
        params![
            group.as_str(),
            art.map(|art| art.bytes.as_slice()),
            store::to_nanos(at)
        ],
    )
    .map(drop)
    .map_err(|source| Error::store(StoreOp::Insert, source))
}

pub(crate) fn covered_by_a_small_cover(
    connection: &rusqlite::Connection,
    album: AlbumId,
) -> Result<bool> {
    Ok(store::held_picture(connection, album.get() as i64, None)?
        .and_then(|held| held.shorter_side())
        .is_some_and(|side| side < store::A_SMALL_COVER_BELOW))
}

pub(crate) fn note_cover_asked(tx: &Transaction<'_>, album: AlbumId, at: SystemTime) -> Result<()> {
    tx.execute(
        "UPDATE albums SET cover_asked = ?1 WHERE id = ?2",
        params![store::to_nanos(at), album.get() as i64],
    )
    .map(drop)
    .map_err(|source| Error::store(StoreOp::Update, source))
}

pub(crate) fn note_portrait_asked(
    tx: &Transaction<'_>,
    artist: ArtistId,
    at: SystemTime,
) -> Result<()> {
    tx.execute(
        "UPDATE artists SET portrait_asked = ?1 WHERE id = ?2",
        params![store::to_nanos(at), artist.get() as i64],
    )
    .map(drop)
    .map_err(|source| Error::store(StoreOp::Update, source))
}

pub(crate) fn portraits_asked_before(now: SystemTime) -> i64 {
    store::to_nanos(now.checked_sub(PORTRAITS_ASKED_AGAIN_AFTER).unwrap_or(now))
}

pub(crate) fn ask_again_for_covers(tx: &Transaction<'_>) -> Result<usize> {
    let cleared = tx
        .execute(
            &format!(
                "UPDATE albums SET cover_asked = NULL WHERE {UNCOVERED} AND cover_asked IS NOT NULL"
            ),
            [],
        )
        .map_err(|source| Error::store(StoreOp::Update, source))?;
    let unmatched = tx
        .execute(
            &format!(
                "UPDATE albums SET asked = NULL
                  WHERE {UNCOVERED} AND mbid IS NULL AND release_group IS NULL
                    AND answered IS NULL AND asked IS NOT NULL"
            ),
            [],
        )
        .map_err(|source| Error::store(StoreOp::Update, source))?;

    Ok(cleared + unmatched)
}

pub(crate) fn albums_wanting_a_cover(
    connection: &Connection,
    now: SystemTime,
) -> Result<Vec<CoverWanted>> {
    let asked_before = store::to_nanos(now.checked_sub(COVERS_ASKED_AGAIN_AFTER).unwrap_or(now));
    let mut statement = connection
        .prepare(&format!(
            "SELECT id, mbid, release_group, front_cover IS NOT 0 FROM albums
              WHERE {UNCOVERED} AND (cover_asked IS NULL OR cover_asked < ?1)
                AND (mbid IS NOT NULL OR release_group IS NOT NULL)
              ORDER BY id"
        ))
        .map_err(|source| Error::store(StoreOp::Prepare, source))?;

    let held = statement
        .query_map([asked_before], |row| {
            Ok((
                row.get::<_, i64>(0)?,
                row.get::<_, Option<String>>(1)?,
                row.get::<_, Option<String>>(2)?,
                row.get::<_, bool>(3)?,
            ))
        })
        .and_then(Iterator::collect::<rusqlite::Result<Vec<_>>>)
        .map_err(|source| Error::store(StoreOp::Query, source))?;

    let mut wanting = Vec::with_capacity(held.len());

    for (album, release, group, may_have_a_front) in held {
        if let Some(wanted) = cover_wanted(album, release, group, may_have_a_front)? {
            wanting.push(wanted);
        }
    }
    Ok(wanting)
}

fn cover_wanted(
    album: i64,
    release: Option<String>,
    group: Option<String>,
    may_have_a_front: bool,
) -> Result<Option<CoverWanted>> {
    let group = store::mbid_in(group.as_deref());
    let release = store::mbid_in(release.as_deref()).filter(|_| may_have_a_front);
    let from = match (release, group) {
        (Some(release), group) => CoverFrom::Release { release, group },
        (None, Some(group)) => CoverFrom::Group(group),
        (None, None) => return Ok(None),
    };
    Ok(Some(CoverWanted {
        album: AlbumId::new(album as u64)?,
        from,
    }))
}

pub(crate) fn albums_owed_a_larger_cover(connection: &Connection) -> Result<Vec<CoverWanted>> {
    if !larger_covers_owed(connection)? {
        return Ok(Vec::new());
    }

    let mut statement = connection
        .prepare(
            "SELECT a.id, a.mbid, a.release_group, a.front_cover IS NOT 0, c.art
               FROM albums a JOIN album_covers c ON c.album_id = a.id
              WHERE a.cover_path IS NULL
                AND (a.mbid IS NOT NULL OR a.release_group IS NOT NULL)
              ORDER BY a.id",
        )
        .map_err(|source| Error::store(StoreOp::Prepare, source))?;

    let mut rows = statement
        .query([])
        .map_err(|source| Error::store(StoreOp::Query, source))?;
    let mut owed = Vec::new();

    while let Some(row) = rows
        .next()
        .map_err(|source| Error::store(StoreOp::Query, source))?
    {
        let (held, album, release, group, may_have_a_front) =
            owed_row(row).map_err(|source| Error::store(StoreOp::Query, source))?;

        if !is_a_small_cover(held) {
            continue;
        }

        if let Some(wanted) = cover_wanted(album, release, group, may_have_a_front)? {
            owed.push(wanted);
        }
    }
    Ok(owed)
}

type OwedRow = (Vec<u8>, i64, Option<String>, Option<String>, bool);

fn owed_row(row: &Row<'_>) -> rusqlite::Result<OwedRow> {
    Ok((
        row.get(4)?,
        row.get(0)?,
        row.get(1)?,
        row.get(2)?,
        row.get(3)?,
    ))
}

fn is_a_small_cover(bytes: Vec<u8>) -> bool {
    ImageFormat::sniff(&bytes)
        .and_then(|format| CoverArt { format, bytes }.shorter_side())
        .is_some_and(|side| side < store::A_SMALL_COVER_BELOW)
}

fn larger_covers_owed(connection: &Connection) -> Result<bool> {
    connection
        .query_row(
            "SELECT EXISTS (SELECT 1 FROM sqlite_master WHERE name = 'larger_covers_wanted')",
            [],
            |row| row.get(0),
        )
        .map_err(|source| Error::store(StoreOp::Query, source))
}

pub(crate) fn larger_covers_asked(tx: &Transaction<'_>) -> Result<()> {
    tx.execute_batch("DROP TABLE IF EXISTS larger_covers_wanted")
        .map_err(|source| Error::store(StoreOp::Delete, source))
}

pub(crate) fn land_vault_cover(
    tx: &Transaction<'_>,
    album: AlbumId,
    key: VaultKey,
    within: &str,
) -> Result<bool> {
    tx.execute(
        "UPDATE albums SET cover_key = ?1, cover_path = ?2, cover_source = ?3
          WHERE id = ?4 AND cover_print IS NULL AND cover_path IS NULL",
        params![
            key.to_string(),
            within,
            store::cover_source_code(CoverSource::Vault),
            album.get() as i64,
        ],
    )
    .map(|changed| changed > 0)
    .map_err(|source| Error::store(StoreOp::Update, source))
}

pub(crate) fn vault_the_cover(
    tx: &Transaction<'_>,
    album: AlbumId,
    key: VaultKey,
    within: &str,
    encoded: &[u8],
) -> Result<bool> {
    let vaulted = tx
        .execute(
            "UPDATE albums SET cover_key = ?1, cover_path = ?2, cover_source = ?3
              WHERE id = ?4 AND cover_path IS NULL
                AND EXISTS (SELECT 1 FROM album_covers c
                             WHERE c.album_id = albums.id AND c.art = ?5)",
            params![
                key.to_string(),
                within,
                store::cover_source_code(CoverSource::Vault),
                album.get() as i64,
                encoded,
            ],
        )
        .map(|changed| changed > 0)
        .map_err(|source| Error::store(StoreOp::Update, source))?;

    if vaulted {
        store::let_go_of_the_cover(tx, album.get() as i64)?;
    }
    Ok(vaulted)
}

pub(crate) fn stamp_track_asked(
    tx: &Transaction<'_>,
    track: TrackId,
    why: Fruitless,
    now: SystemTime,
) -> Result<()> {
    let changed = tx
        .execute(
            "UPDATE tracks SET
                 asked    = ?1,
                 asks     = asks + ?2,
                 refusals = CASE WHEN ?3 THEN refusals + 1 ELSE 0 END
             WHERE id = ?4",
            params![
                store::to_nanos(now),
                why.asks(),
                why.refused(),
                track.get() as i64
            ],
        )
        .map_err(|source| Error::store(StoreOp::Update, source))?;

    if changed == 0 {
        return Err(Error::UnknownTrack(track));
    }
    Ok(())
}

struct HeldNames {
    title: String,
    artist: Option<String>,
    album: Option<String>,
    genre: Option<String>,
    artist_id: Option<i64>,
}

fn held_names(tx: &Transaction<'_>, track: i64) -> Result<Option<HeldNames>> {
    tx.query_row(
        "SELECT t.title, t.artist, a.title, t.genre, t.artist_id
           FROM tracks t LEFT JOIN albums a ON a.id = t.album_id
          WHERE t.id = ?1",
        params![track],
        |row| {
            Ok(HeldNames {
                title: row.get(0)?,
                artist: row.get(1)?,
                album: row.get(2)?,
                genre: row.get(3)?,
                artist_id: row.get(4)?,
            })
        },
    )
    .optional()
    .map_err(|source| Error::store(StoreOp::Query, source))
}

pub(crate) fn land_recording(
    tx: &Transaction<'_>,
    track: TrackId,
    recording: &Recording,
    certainty: Certainty,
    release: Option<&RecordingRelease>,
    now: SystemTime,
) -> Result<bool> {
    let id = track.get() as i64;
    let Some(held) = held_names(tx, id)? else {
        return Err(Error::UnknownTrack(track));
    };

    let lead = recording.credit.first();
    let billing = recording.credited_as();
    let billed = (!billing.trim().is_empty()).then_some(billing);
    let artist_id = match (&billed, lead) {
        (Some(_), Some(lead)) => Some(store::artist_named_in(
            tx,
            &lead.name,
            lead.mbid.as_ref().map(Mbid::as_str),
        )?),
        (Some(_) | None, _) => None,
    };

    if billed.is_some() {
        for member in recording.credit.iter().skip(1) {
            store::artist_named_in(tx, &member.name, member.mbid.as_ref().map(Mbid::as_str))?;
        }
    }

    let (title, artist, filed_under) = tx
        .query_row(
            "UPDATE tracks SET
                 title  = coalesce(CASE WHEN ?1 OR tagged_title  IS NULL THEN ?2 END, title),
                 artist = coalesce(CASE WHEN ?1 OR tagged_artist IS NULL THEN ?3 END, artist),
                 artist_id = CASE WHEN ?1 OR tagged_artist IS NULL
                                  THEN coalesce(?4, artist_id) ELSE artist_id END,
                 track_number = CASE WHEN numbered_by_its_stem
                                     THEN coalesce(?5, track_number)
                                     ELSE coalesce(track_number, ?5) END,
                 numbered_by_its_stem = numbered_by_its_stem AND ?5 IS NULL,
                 disc_number  = coalesce(disc_number,  ?6),
                 mbid = coalesce(mbid, ?7),
                 isrc = coalesce(isrc, ?8),
                 release_title = ?9,
                 asks = 0, refusals = 0, asked = ?10, answered = ?10
              WHERE id = ?11
             RETURNING title, artist, artist_id",
            params![
                certainty == Certainty::Exactly,
                recording.title,
                billed,
                artist_id,
                release.and_then(|release| release.position),
                release.and_then(|release| release.disc),
                recording.id.as_str(),
                recording.isrcs.first().map(Isrc::as_str),
                release.map(|release| release.title.as_str()),
                store::to_nanos(now),
                id,
            ],
            |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, Option<String>>(1)?,
                    row.get::<_, Option<i64>>(2)?,
                ))
            },
        )
        .map_err(|source| Error::store(StoreOp::Update, source))?;

    store::index_row(
        tx,
        id,
        &title,
        artist.as_deref().unwrap_or_default(),
        held.album.as_deref().unwrap_or_default(),
        &store::indexed_genre_of(tx, held.genre.as_deref(), filed_under)?,
    )?;

    Ok(title != held.title || artist != held.artist)
}

pub(crate) fn land_what_was_heard(
    tx: &Transaction<'_>,
    track: TrackId,
    now: SystemTime,
) -> Result<Option<HeardAs>> {
    let id = track.get() as i64;
    let Some(held) = held_names(tx, id)? else {
        return Err(Error::UnknownTrack(track));
    };
    let heard = tx
        .query_row(
            "SELECT heard_as, heard_score, heard_title, heard_artist
               FROM track_studies
              WHERE track_id = ?1 AND heard_as IS NOT NULL AND heard_title IS NOT NULL",
            params![id],
            |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, Option<i64>>(1)?,
                    row.get::<_, String>(2)?,
                    row.get::<_, Option<String>>(3)?,
                ))
            },
        )
        .optional()
        .map_err(|source| Error::store(StoreOp::Query, source))?;
    let Some((recording, score, title, artist)) = heard else {
        return Ok(None);
    };
    let Some(recording) = store::mbid_in(Some(&recording)) else {
        return Ok(None);
    };
    let billed = artist.filter(|artist| !artist.trim().is_empty());
    let artist_id = billed
        .as_deref()
        .map(|name| store::artist_named_in(tx, name, None))
        .transpose()?;

    let (title, artist, album) = tx
        .query_row(
            "UPDATE tracks SET
                 title = ?1,
                 artist = coalesce(?2, artist),
                 artist_id = coalesce(?3, artist_id),
                 artist_mbid = CASE WHEN ?2 IS NULL THEN artist_mbid END,
                 mbid = ?4,
                 release_track_mbid = NULL,
                 isrc = NULL,
                 release_title = NULL,
                 track_number = NULL,
                 disc_number = NULL,
                 asks = 0, refusals = 0, asked = NULL, answered = ?5
              WHERE id = ?6
             RETURNING title, artist, album_id",
            params![
                title,
                billed,
                artist_id,
                recording.as_str(),
                store::to_nanos(now),
                id
            ],
            |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, Option<String>>(1)?,
                    row.get::<_, Option<i64>>(2)?,
                ))
            },
        )
        .map_err(|source| Error::store(StoreOp::Update, source))?;

    tx.execute(
        "UPDATE track_studies SET agreement = ?1 WHERE track_id = ?2",
        params![Agreement::Agrees.as_str(), id],
    )
    .map_err(|source| Error::store(StoreOp::Update, source))?;
    seated_where_it_was_heard(tx, id, album)?;

    store::index_row(
        tx,
        id,
        &title,
        artist.as_deref().unwrap_or_default(),
        held.album.as_deref().unwrap_or_default(),
        &store::indexed_genre_of(tx, held.genre.as_deref(), artist_id.or(held.artist_id))?,
    )?;

    Ok(Some(HeardAs {
        recording,
        score: score
            .and_then(|score| u8::try_from(score).ok())
            .unwrap_or_default(),
        title,
        artist,
    }))
}

fn seated_where_it_was_heard(tx: &Transaction<'_>, track: i64, album: Option<i64>) -> Result<()> {
    tx.execute(
        "UPDATE release_tracks SET track_id = NULL WHERE track_id = ?1",
        params![track],
    )
    .map_err(|source| Error::store(StoreOp::Update, source))?;

    let Some(album) = album else {
        return Ok(());
    };

    rematch_release_tracks(tx, AlbumId::new(album as u64)?)?;
    tx.execute(
        "UPDATE tracks SET (track_number, disc_number) =
                (SELECT position, disc FROM release_tracks WHERE track_id = ?1 LIMIT 1)
          WHERE id = ?1 AND EXISTS (SELECT 1 FROM release_tracks WHERE track_id = ?1)",
        params![track],
    )
    .map(drop)
    .map_err(|source| Error::store(StoreOp::Update, source))
}

pub(crate) fn stamp_artist_asked(
    tx: &Transaction<'_>,
    artist: ArtistId,
    why: Fruitless,
    now: SystemTime,
) -> Result<()> {
    let changed = tx
        .execute(
            "UPDATE artists SET
                 asked    = ?1,
                 asks     = asks + ?2,
                 refusals = CASE WHEN ?3 THEN refusals + 1 ELSE 0 END
             WHERE id = ?4",
            params![
                store::to_nanos(now),
                why.asks(),
                why.refused(),
                artist.get() as i64
            ],
        )
        .map_err(|source| Error::store(StoreOp::Update, source))?;

    if changed == 0 {
        return Err(Error::UnknownArtist(artist));
    }
    Ok(())
}

pub(crate) fn land_artist(
    tx: &Transaction<'_>,
    artist: ArtistId,
    profile: &ArtistProfile,
    now: SystemTime,
) -> Result<()> {
    let id = artist.get() as i64;
    let changed = tx
        .execute(
            "UPDATE artists SET
                 mbid           = ?1,
                 sort_name      = ?2,
                 kind           = ?3,
                 gender         = ?4,
                 country        = ?5,
                 area           = ?6,
                 began_in       = ?7,
                 began          = ?8,
                 ended          = ?9,
                 has_ended      = ?10,
                 disambiguation = ?11,
                 asks           = 0,
                 refusals       = 0,
                 asked          = ?12,
                 answered       = ?12
             WHERE id = ?13",
            params![
                profile.mbid.as_str(),
                profile.sort_name,
                profile.kind,
                profile.gender,
                profile.country,
                profile.area,
                profile.began_in,
                profile.span.begin,
                profile.span.end,
                profile.span.ended,
                profile.disambiguation,
                store::to_nanos(now),
                id,
            ],
        )
        .map_err(|source| Error::store(StoreOp::Update, source))?;

    if changed == 0 {
        return Err(Error::UnknownArtist(artist));
    }

    tx.execute(
        "DELETE FROM artist_genres WHERE artist_id = ?1",
        params![id],
    )
    .map_err(|source| Error::store(StoreOp::Delete, source))?;

    let mut insert = tx
        .prepare(
            "INSERT INTO artist_genres (artist_id, name, weight) VALUES (?1, ?2, ?3)
             ON CONFLICT(artist_id, name) DO UPDATE SET weight = max(weight, excluded.weight)",
        )
        .map_err(|source| Error::store(StoreOp::Prepare, source))?;

    for genre in &profile.genres {
        insert
            .execute(params![id, genre.name, i64::from(genre.weight)])
            .map_err(|source| Error::store(StoreOp::Insert, source))?;
    }

    drop(insert);
    store::reindex_the_tracks_of(tx, id)?;

    tx.execute("DELETE FROM artist_links WHERE artist_id = ?1", params![id])
        .map_err(|source| Error::store(StoreOp::Delete, source))?;
    write_links(tx, "artist_links", "artist_id", id, &profile.links)
}

const A_SINGLE: &str = "Single";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Discographed {
    Afresh,
    Further,
}

pub(crate) fn land_artist_releases(
    tx: &Transaction<'_>,
    artist: ArtistId,
    releases: &[ArtistRelease],
    (unread, read_to): (u32, u32),
    discographed: Discographed,
) -> Result<usize> {
    let id = artist.get() as i64;
    let known = tx
        .query_row("SELECT 1 FROM artists WHERE id = ?1", params![id], |_| {
            Ok(())
        })
        .optional()
        .map_err(|source| Error::store(StoreOp::Query, source))?;

    if known.is_none() {
        return Err(Error::UnknownArtist(artist));
    }

    if discographed == Discographed::Afresh {
        tx.execute(
            "DELETE FROM artist_releases WHERE artist_id = ?1",
            params![id],
        )
        .map_err(|source| Error::store(StoreOp::Delete, source))?;
    }

    tx.execute(
        "UPDATE artists SET releases_unread = ?2, releases_read_to = ?3 WHERE id = ?1",
        params![id, unread, read_to],
    )
    .map_err(|source| Error::store(StoreOp::Update, source))?;

    let mut insert = tx
        .prepare(
            "INSERT INTO artist_releases (artist_id, mbid, title, kind, first_released, folded,
                                          song)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
             ON CONFLICT(artist_id, mbid) DO NOTHING",
        )
        .map_err(|source| Error::store(StoreOp::Prepare, source))?;
    let mut written = 0;

    for release in releases {
        written += insert
            .execute(params![
                id,
                release.mbid.as_str(),
                release.title,
                release.kind,
                release.first_released,
                spelt_out(release),
                (release.kind.as_deref() == Some(A_SINGLE))
                    .then(|| store::words_of(&release.title))
            ])
            .map_err(|source| Error::store(StoreOp::Insert, source))?;
    }

    Ok(written)
}

fn spelt_out(release: &ArtistRelease) -> String {
    let mut said = release.title.clone();

    for also in [release.kind.as_deref(), release.first_released.as_deref()]
        .into_iter()
        .flatten()
    {
        said.push(' ');
        said.push_str(also);
    }

    store::folded_letters(&said)
}

pub(crate) fn land_portrait(
    tx: &Transaction<'_>,
    artist: ArtistId,
    art: &CoverArt,
) -> Result<bool> {
    tx.execute(
        "INSERT INTO artist_portraits (artist_id, format, portrait)
         SELECT id, ?2, ?3 FROM artists WHERE id = ?1
             ON CONFLICT (artist_id) DO NOTHING",
        params![
            artist.get() as i64,
            store::image_format_code(art.format),
            art.bytes
        ],
    )
    .map(|changed| changed > 0)
    .map_err(|source| Error::store(StoreOp::Insert, source))
}

pub(crate) fn write_artist_mbid(tx: &Transaction<'_>, artist: ArtistId, mbid: &Mbid) -> Result<()> {
    let changed = tx
        .execute(
            "UPDATE artists SET mbid = ?1 WHERE id = ?2",
            params![mbid.as_str(), artist.get() as i64],
        )
        .map_err(|source| Error::store(StoreOp::Update, source))?;

    if changed == 0 {
        return Err(Error::UnknownArtist(artist));
    }
    Ok(())
}

pub fn due_parameters(waits: Waits, refresh: bool, now: SystemTime) -> [Value; 5] {
    let before =
        |ago: Duration| Value::Integer(store::to_nanos(now.checked_sub(ago).unwrap_or(UNIX_EPOCH)));
    let nanos = |wait: Duration| Value::Integer(i64::try_from(wait.as_nanos()).unwrap_or(i64::MAX));
    [
        Value::Integer(i64::from(refresh)),
        nanos(waits.retry_after),
        Value::Integer(store::to_nanos(now)),
        before(waits.refresh_after),
        nanos(waits.refused_again_after),
    ]
}

fn due_for(asked: [Value; 5], id: u64) -> [Value; 6] {
    let [refresh, waited, now, refreshed, refused] = asked;
    [
        refresh,
        waited,
        now,
        refreshed,
        refused,
        Value::Integer(id as i64),
    ]
}

fn asking_albums(due: &str) -> String {
    format!(
        "SELECT a.id, a.title, r.name,
                (SELECT count(*) FROM tracks t WHERE t.album_id = a.id),
                a.year, a.mbid, a.release_group, a.barcode, a.catalog_number,
                a.tagged_tracks, r.mbid, (a.cover_print IS NOT NULL OR a.cover_path IS NOT NULL),
                {HOLDS_RELEASE_ROWS}, {due}
           FROM albums a LEFT JOIN artists r ON r.id = a.artist_id"
    )
}

pub(crate) fn albums_to_ask(
    connection: &Connection,
    waits: Waits,
    refresh: bool,
    now: SystemTime,
) -> Result<Vec<AlbumToAsk>> {
    let album_due = album_due();
    let asking = asking_albums(&album_due);
    let mut statement = connection
        .prepare(&format!(
            "{asking}
              WHERE {album_due}
                 OR ({HOLDS_RELEASE_ROWS} AND ({HOLDS_AN_UNPAIRED_ROW} OR {HOLDS_AN_UNPAIRED_TRACK}))
              ORDER BY a.id"
        ))
        .map_err(|source| Error::store(StoreOp::Prepare, source))?;

    let found = statement
        .query_map(due_parameters(waits, refresh, now), RawAlbumToAsk::read)
        .and_then(Iterator::collect::<rusqlite::Result<Vec<_>>>)
        .map_err(|source| Error::store(StoreOp::Query, source))?;

    found
        .into_iter()
        .map(|raw| raw.into_album(connection))
        .collect()
}

pub(crate) fn album_to_ask(connection: &Connection, id: AlbumId) -> Result<Option<AlbumToAsk>> {
    let asking = asking_albums(ASKED_NOW);
    let found = connection
        .query_row(
            &format!("{asking} WHERE a.id = ?1"),
            [id.get() as i64],
            RawAlbumToAsk::read,
        )
        .optional()
        .map_err(|source| Error::store(StoreOp::Query, source))?;

    found.map(|raw| raw.into_album(connection)).transpose()
}

pub(crate) fn album_if_due(
    connection: &Connection,
    id: AlbumId,
    waits: Waits,
    refresh: bool,
    now: SystemTime,
) -> Result<Option<AlbumToAsk>> {
    let album_due = album_due();
    let asking = asking_albums(&album_due);
    let found = connection
        .query_row(
            &format!("{asking} WHERE a.id = ?6 AND {album_due}"),
            params_from_iter(due_for(due_parameters(waits, refresh, now), id.get())),
            RawAlbumToAsk::read,
        )
        .optional()
        .map_err(|source| Error::store(StoreOp::Query, source))?;

    found.map(|raw| raw.into_album(connection)).transpose()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct DeclaredDisc {
    total: u32,
    first: Option<u32>,
}

fn declared_whole(connection: &Connection, album: i64) -> Result<Option<u32>> {
    let discs = connection
        .prepare_cached(
            "SELECT coalesce(disc_number, 1) AS disc, max(track_total), min(track_number)
               FROM tracks
              WHERE album_id = ?1 AND track_total > 0
              GROUP BY disc ORDER BY disc",
        )
        .and_then(|mut statement| {
            statement
                .query_map(params![album], |row| {
                    Ok(DeclaredDisc {
                        total: row.get(1)?,
                        first: row.get(2)?,
                    })
                })
                .and_then(Iterator::collect::<rusqlite::Result<Vec<_>>>)
        })
        .map_err(|source| Error::store(StoreOp::Query, source))?;

    Ok(whole_count_of(&discs))
}

fn whole_count_of(discs: &[DeclaredDisc]) -> Option<u32> {
    let [lowest, later @ ..] = discs else {
        return None;
    };

    if later.is_empty() {
        return Some(lowest.total);
    }

    let numbered_straight_on = later
        .iter()
        .any(|disc| disc.first.is_some_and(|first| first > 1));
    if numbered_straight_on {
        discs.iter().map(|disc| disc.total).max()
    } else {
        Some(discs.iter().map(|disc| disc.total).sum())
    }
}

fn performers_of(connection: &Connection, album: i64) -> Result<Vec<String>> {
    connection
        .prepare_cached(
            "SELECT DISTINCT artist FROM tracks
              WHERE album_id = ?1 AND artist IS NOT NULL
              ORDER BY artist LIMIT ?2",
        )
        .and_then(|mut statement| {
            statement
                .query_map(params![album, PERFORMERS_WEIGHED_AT_MOST], |row| row.get(0))
                .and_then(Iterator::collect)
        })
        .map_err(|source| Error::store(StoreOp::Query, source))
}

struct RawAlbumToAsk {
    id: i64,
    title: String,
    owner: Option<String>,
    track_count: u32,
    year: Option<i32>,
    mbid: Option<String>,
    group: Option<String>,
    barcode: Option<String>,
    catalog_number: Option<String>,
    tagged_tracks: Option<u32>,
    owner_mbid: Option<String>,
    has_cover: bool,
    has_release_rows: bool,
    due: bool,
}

impl RawAlbumToAsk {
    fn read(row: &Row<'_>) -> rusqlite::Result<Self> {
        Ok(Self {
            id: row.get(0)?,
            title: row.get(1)?,
            owner: row.get(2)?,
            track_count: row.get(3)?,
            year: row.get(4)?,
            mbid: row.get(5)?,
            group: row.get(6)?,
            barcode: row.get(7)?,
            catalog_number: row.get(8)?,
            tagged_tracks: row.get(9)?,
            owner_mbid: row.get(10)?,
            has_cover: row.get(11)?,
            has_release_rows: row.get(12)?,
            due: row.get(13)?,
        })
    }

    fn into_album(self, connection: &Connection) -> Result<AlbumToAsk> {
        let performers = match self.owner {
            Some(_) => Vec::new(),
            None => performers_of(connection, self.id)?,
        };

        Ok(AlbumToAsk {
            id: AlbumId::new(self.id as u64)?,
            title: self.title,
            owner: self.owner,
            track_count: self.track_count,
            year: self.year,
            mbid: self.mbid.as_deref().map(Mbid::new).transpose()?,
            group: self.group.as_deref().map(Mbid::new).transpose()?,
            barcode: self.barcode,
            catalog_number: self.catalog_number,
            tagged_tracks: declared_whole(connection, self.id)?.or(self.tagged_tracks),
            owner_mbid: owner_mbid_held(self.owner_mbid.as_deref()),
            performers,
            has_cover: self.has_cover,
            has_release_rows: self.has_release_rows,
            rematch_only: !self.due,
        })
    }
}

fn owner_mbid_held(stored: Option<&str>) -> Option<Mbid> {
    let text = stored?;
    match Mbid::new(text) {
        Ok(mbid) => Some(mbid),

        Err(error) => {
            tracing::debug!(%error, text, "an artist's row holds what is not an id");
            None
        }
    }
}

pub(crate) fn tracks_to_ask(
    connection: &Connection,
    waits: Waits,
    refresh: bool,
    now: SystemTime,
) -> Result<Vec<TrackId>> {
    let track_due = due_again("t");
    let mut statement = connection
        .prepare(&format!(
            "SELECT t.id FROM tracks t
              WHERE NOT {IS_PAIRED} AND {track_due}
              ORDER BY t.id"
        ))
        .map_err(|source| Error::store(StoreOp::Prepare, source))?;

    let found = statement
        .query_map(due_parameters(waits, refresh, now), |row| {
            row.get::<_, i64>(0)
        })
        .and_then(Iterator::collect::<rusqlite::Result<Vec<_>>>)
        .map_err(|source| Error::store(StoreOp::Query, source))?;

    found
        .into_iter()
        .map(|id| TrackId::new(id as u64).map_err(Error::from))
        .collect()
}

const HELD_RECORDING: &str = "t.mbid";

const HELD_OR_PAIRED_RECORDING: &str =
    "coalesce(t.mbid, (SELECT rt.recording_mbid FROM release_tracks rt
                                                  WHERE rt.track_id = t.id
                                                    AND rt.recording_mbid IS NOT NULL
                                                  LIMIT 1))";

fn track_read(
    connection: &Connection,
    id: TrackId,
    recording: &str,
    also: &str,
) -> Result<Option<TrackToAsk>> {
    let found = connection
        .query_row(
            &format!(
                "SELECT t.title, t.tagged_title, t.artist, t.tagged_artist, t.album_id,
                        a.answered IS NOT NULL, t.path, t.span_start, t.span_frames,
                        t.duration, t.sample_rate, {recording}, t.isrc, ta.mbid,
                        coalesce(a.release_title, a.title), oa.name, oa.mbid
                   FROM tracks t
                        LEFT JOIN albums a ON a.id = t.album_id
                        LEFT JOIN artists ta ON ta.id = t.artist_id
                        LEFT JOIN artists oa ON oa.id = a.artist_id
                  WHERE t.id = ?1 {also}"
            ),
            [id.get() as i64],
            RawTrackToAsk::read,
        )
        .optional()
        .map_err(|source| Error::store(StoreOp::Query, source))?;

    found.map(|raw| raw.into_track(id)).transpose()
}

pub(crate) fn track_to_ask(connection: &Connection, id: TrackId) -> Result<Option<TrackToAsk>> {
    track_read(
        connection,
        id,
        HELD_RECORDING,
        &format!("AND NOT {IS_PAIRED}"),
    )
}

pub(crate) fn track_as_heard(connection: &Connection, id: TrackId) -> Result<Option<TrackToAsk>> {
    track_read(connection, id, HELD_OR_PAIRED_RECORDING, "")
}

struct RawTrackToAsk {
    title: String,
    tagged_title: Option<String>,
    artist: Option<String>,
    tagged_artist: Option<String>,
    album: Option<i64>,
    album_answered: bool,
    path: String,
    span_start: i64,
    span_frames: Option<i64>,
    duration: Option<i64>,
    sample_rate: u32,
    mbid: Option<String>,
    isrc: Option<String>,
    artist_mbid: Option<String>,
    album_title: Option<String>,
    owner: Option<String>,
    owner_mbid: Option<String>,
}

impl RawTrackToAsk {
    fn read(row: &Row<'_>) -> rusqlite::Result<Self> {
        Ok(Self {
            title: row.get(0)?,
            tagged_title: row.get(1)?,
            artist: row.get(2)?,
            tagged_artist: row.get(3)?,
            album: row.get(4)?,
            album_answered: row.get(5)?,
            path: row.get(6)?,
            span_start: row.get(7)?,
            span_frames: row.get(8)?,
            duration: row.get(9)?,
            sample_rate: row.get(10)?,
            mbid: row.get(11)?,
            isrc: row.get(12)?,
            artist_mbid: row.get(13)?,
            album_title: row.get(14)?,
            owner: row.get(15)?,
            owner_mbid: row.get(16)?,
        })
    }

    fn into_track(self, id: TrackId) -> Result<TrackToAsk> {
        let rate = SampleRate::new(self.sample_rate)?;

        Ok(TrackToAsk {
            id,
            title: self.title,
            tagged_title: self.tagged_title,
            artist: self.artist,
            tagged_artist: self.tagged_artist,
            artist_mbid: owner_mbid_held(self.artist_mbid.as_deref()),
            album: self.album.map(|id| AlbumId::new(id as u64)).transpose()?,
            album_title: self.album_title,
            album_answered: self.album_answered,
            owner: self.owner,
            owner_mbid: owner_mbid_held(self.owner_mbid.as_deref()),
            location: MediaLocation::local(store::path_of(&self.path)),
            span: store::span(self.span_start, self.span_frames),
            length: self
                .duration
                .map(|frames| Frames(frames.max(0) as u64).to_duration(rate)),
            mbid: self.mbid.as_deref().map(Mbid::new).transpose()?,
            isrc: self.isrc.as_deref().map(Isrc::new).transpose()?,
        })
    }
}

pub(crate) fn artist_to_ask(connection: &Connection, id: ArtistId) -> Result<Option<ArtistToAsk>> {
    let found = connection
        .query_row(
            concat!(
                "SELECT name, mbid, ",
                store::portrayed!("artists"),
                " FROM artists WHERE id = ?1"
            ),
            [id.get() as i64],
            |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, Option<String>>(1)?,
                    row.get::<_, bool>(2)?,
                ))
            },
        )
        .optional()
        .map_err(|source| Error::store(StoreOp::Query, source))?;

    found
        .map(|(name, mbid, has_portrait)| {
            Ok(ArtistToAsk {
                id,
                name,
                mbid: mbid.as_deref().map(Mbid::new).transpose()?,
                has_portrait,
            })
        })
        .transpose()
}

pub(crate) fn track_is_due(
    connection: &Connection,
    id: TrackId,
    waits: Waits,
    refresh: bool,
    now: SystemTime,
) -> Result<bool> {
    connection
        .query_row(
            &format!(
                "SELECT 1 FROM tracks t WHERE t.id = ?6 AND NOT {IS_PAIRED} AND {}",
                due_again("t")
            ),
            params_from_iter(due_for(due_parameters(waits, refresh, now), id.get())),
            |_| Ok(()),
        )
        .optional()
        .map(|found: Option<()>| found.is_some())
        .map_err(|source| Error::store(StoreOp::Query, source))
}

pub(crate) fn set_isrc(tx: &Transaction<'_>, track: TrackId, isrc: &Isrc) -> Result<()> {
    let changed = tx
        .execute(
            "UPDATE tracks SET isrc = ?2, asked = NULL, asks = 0, refusals = 0 WHERE id = ?1",
            params![track.get() as i64, isrc.to_string()],
        )
        .map_err(|source| Error::store(StoreOp::Update, source))?;

    if changed == 0 {
        return Err(Error::UnknownTrack(track));
    }
    Ok(())
}

pub(crate) fn artist_is_due(
    connection: &Connection,
    id: ArtistId,
    waits: Waits,
    refresh: bool,
    now: SystemTime,
) -> Result<bool> {
    connection
        .query_row(
            &format!(
                "SELECT 1 FROM artists a WHERE a.id = ?6 AND {}",
                due_again("a")
            ),
            params_from_iter(due_for(due_parameters(waits, refresh, now), id.get())),
            |_| Ok(()),
        )
        .optional()
        .map(|found: Option<()>| found.is_some())
        .map_err(|source| Error::store(StoreOp::Query, source))
}

pub(crate) fn artists_to_ask(
    connection: &Connection,
    waits: Waits,
    refresh: bool,
    now: SystemTime,
) -> Result<Vec<ArtistId>> {
    let mut statement = connection
        .prepare(&format!(
            "SELECT a.id FROM artists a WHERE {} ORDER BY a.id",
            due_again("a")
        ))
        .map_err(|source| Error::store(StoreOp::Prepare, source))?;

    let found = statement
        .query_map(due_parameters(waits, refresh, now), |row| {
            row.get::<_, i64>(0)
        })
        .and_then(Iterator::collect::<rusqlite::Result<Vec<_>>>)
        .map_err(|source| Error::store(StoreOp::Query, source))?;

    found
        .into_iter()
        .map(|id| ArtistId::new(id as u64).map_err(Error::from))
        .collect()
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use resonate_codec::{Codec, TagSet};
    use resonate_core::{ChannelLayout, SampleFormat, SampleRate, StreamSpec};
    use rusqlite::Connection;

    use super::*;
    use crate::{
        Medium, ReleaseTrack,
        enrich::Fit,
        schema,
        store::{Cache, TrackRecord},
    };

    const EXACTLY: Pressing = Pressing::Fitted(Fit::Exact);

    const RELEASE: &str = "1c2d3e4f-5a6b-7c8d-9e0f-1a2b3c4d5e6f";
    const RECORDING: &str = "83d91898-7763-47d7-b03b-b92132375c47";
    const TRACK: &str = "3e7f0f5c-4d8a-4a7e-9b2a-0d3f6b6f9c11";
    const ALBUM: &str = "Tideline";
    const GROUP: &str = "2f6a1b3c-7d8e-4f90-a1b2-c3d4e5f60718";

    fn scanned(title: &str, number: Option<u32>, recording: Option<&str>) -> TrackRecord {
        TrackRecord {
            root_id: 1,
            path: PathBuf::from(format!("/music/Tideline/{title}.wav")),
            sleeve: Some(PathBuf::from("/music/Tideline")),
            existing: None,
            file_size: 0,
            modified: UNIX_EPOCH,
            sheet_modified: None,
            spec: StreamSpec::new(
                SampleRate::HZ_44100,
                ChannelLayout::Stereo,
                SampleFormat::S16,
            ),
            codec: Codec::Pcm,
            duration: None,
            span: None,
            tags: TagSet {
                title: Some(title.to_owned()),
                album: Some(ALBUM.to_owned()),
                track_number: number,
                musicbrainz_track_id: recording.map(str::to_owned),
                ..TagSet::default()
            },
            embeds_a_picture: false,
            named_by_its_stem: false,
            numbered_by_its_stem: false,
            packets: None,
            walked: None,
        }
    }

    fn tagged(title: &str, recording: Option<&str>, release_track: Option<&str>) -> TrackRecord {
        let mut record = scanned(title, None, recording);

        record.tags.musicbrainz_release_track_id = release_track.map(str::to_owned);
        record
    }

    fn row(position: u32, title: &str, recording: Option<&str>) -> ReleaseTrack {
        ReleaseTrack {
            position,
            number: position.to_string(),
            title: title.to_owned(),
            artist: None,
            recording: recording.map(|id| Mbid::new(id).expect("a well-formed mbid")),
            track: None,
            length: None,
            isrcs: Vec::new(),
            links: Vec::new(),
        }
    }

    fn row_of_the_release(position: u32, title: &str, track: &str) -> ReleaseTrack {
        ReleaseTrack {
            track: Some(Mbid::new(track).expect("a well-formed mbid")),
            ..row(position, title, None)
        }
    }

    fn low_tide(tracks: Vec<ReleaseTrack>) -> Release {
        Release {
            id: Mbid::new(RELEASE).expect("a well-formed mbid"),
            group: None,
            title: ALBUM.to_owned(),
            credit: Vec::new(),
            date: Some("1971-10-30".to_owned()),
            country: None,
            label: None,
            catalog_number: None,
            barcode: None,
            kind: None,
            disambiguation: None,
            has_front_cover: false,
            links: Vec::new(),
            media: vec![Medium {
                position: 1,
                format: None,
                title: None,
                tracks,
            }],
        }
    }

    const A_DAY: Duration = Duration::from_secs(24 * 60 * 60);
    const AN_HOUR: Duration = Duration::from_secs(60 * 60);
    const A_MONTH: Duration = Duration::from_secs(30 * 24 * 60 * 60);
    const A_MOMENT: Duration = Duration::from_secs(1);
    const WAITED: Waits = Waits {
        retry_after: A_DAY,
        refused_again_after: AN_HOUR,
        refresh_after: A_MONTH,
    };

    fn one_album(tx: &Transaction<'_>) -> AlbumId {
        let mut cache = Cache::default();

        store::apply(
            tx,
            &mut cache,
            &scanned("Small Mercies", Some(1), None),
            0,
            false,
        )
        .expect("the track is stored");

        let grouped: i64 = tx
            .query_row("SELECT id FROM albums", [], |row| row.get(0))
            .expect("one album was grouped");

        AlbumId::new(grouped as u64).expect("a non-zero id")
    }

    #[test]
    fn an_album_that_answers_nothing_waits_twice_as_long_before_it_is_asked_again() {
        let mut connection = Connection::open_in_memory().expect("an in-memory database");

        schema::configure(&connection, schema::Role::Writing).expect("the functions register");
        schema::lay_out(&connection).expect("the schema applies");
        connection
            .execute("INSERT INTO roots (id, path) VALUES (1, '/music')", [])
            .expect("a root is stored");

        let tx = connection.transaction().expect("a transaction");
        let album = one_album(&tx);
        let asked = UNIX_EPOCH + A_MONTH;
        let due_at = |now: SystemTime| {
            !albums_to_ask(&tx, WAITED, false, now)
                .expect("the albums read back")
                .is_empty()
        };

        assert!(
            due_at(asked),
            "an album nothing has asked about is due at once"
        );

        stamp_album_asked(&tx, album, Fruitless::Missed, asked).expect("the album is stamped");

        assert!(!due_at(asked + A_MOMENT));
        assert!(due_at(asked + A_DAY + A_MOMENT));

        stamp_album_asked(&tx, album, Fruitless::Missed, asked)
            .expect("the album is stamped again");

        assert!(
            !due_at(asked + A_DAY + A_MOMENT),
            "an album asked twice in vain was asked again after one wait"
        );
        assert!(due_at(asked + A_DAY * 2 + A_MOMENT));

        stamp_album_asked(&tx, album, Fruitless::Missed, asked)
            .expect("the album is stamped a third time");

        assert!(!due_at(asked + A_DAY * 2 + A_MOMENT));
        assert!(due_at(asked + A_DAY * 4 + A_MOMENT));
    }

    #[test]
    fn looking_again_for_covers_asks_again_about_an_album_nothing_matched() {
        let mut connection = Connection::open_in_memory().expect("an in-memory database");

        schema::configure(&connection, schema::Role::Writing).expect("the functions register");
        schema::lay_out(&connection).expect("the schema applies");
        connection
            .execute("INSERT INTO roots (id, path) VALUES (1, '/music')", [])
            .expect("a root is stored");

        let tx = connection.transaction().expect("a transaction");
        let album = one_album(&tx);
        let asked = UNIX_EPOCH + A_MONTH;
        let due_at = |now: SystemTime| {
            !albums_to_ask(&tx, WAITED, false, now)
                .expect("the albums read back")
                .is_empty()
        };

        stamp_album_asked(&tx, album, Fruitless::Missed, asked).expect("the album is stamped");

        assert!(!due_at(asked + A_MOMENT));

        assert_eq!(
            ask_again_for_covers(&tx).expect("the covers are asked again"),
            1
        );
        assert!(due_at(asked + A_MOMENT));
    }

    #[test]
    fn an_album_the_reference_refused_is_asked_again_without_the_wait_a_miss_earns() {
        let mut connection = Connection::open_in_memory().expect("an in-memory database");

        schema::configure(&connection, schema::Role::Writing).expect("the functions register");
        schema::lay_out(&connection).expect("the schema applies");
        connection
            .execute("INSERT INTO roots (id, path) VALUES (1, '/music')", [])
            .expect("a root is stored");

        let tx = connection.transaction().expect("a transaction");
        let album = one_album(&tx);
        let asked = UNIX_EPOCH + A_MONTH;
        let due_at = |now: SystemTime| {
            !albums_to_ask(&tx, WAITED, false, now)
                .expect("the albums read back")
                .is_empty()
        };

        stamp_album_asked(&tx, album, Fruitless::Refused, asked).expect("the album is stamped");

        assert!(
            !due_at(asked + A_MOMENT),
            "a refusal is not asked again in the same breath"
        );
        assert!(
            due_at(asked + AN_HOUR + A_MOMENT),
            "a refusal waits the hour a service is given to come back"
        );

        stamp_album_asked(&tx, album, Fruitless::Refused, asked)
            .expect("the album is refused again");

        assert!(
            !due_at(asked + AN_HOUR + A_MOMENT),
            "a second refusal in a row waits twice the hour the first one did"
        );
        assert!(due_at(asked + AN_HOUR * 2 + A_MOMENT));

        stamp_album_asked(&tx, album, Fruitless::Missed, asked).expect("the album is missed");

        assert!(
            !due_at(asked + AN_HOUR + A_MOMENT),
            "a miss after a refusal waits the day a first miss earns"
        );
        assert!(due_at(asked + A_DAY + A_MOMENT));
    }

    #[test]
    fn a_service_that_refuses_a_row_for_ever_is_asked_about_it_less_and_less_often() {
        let mut connection = Connection::open_in_memory().expect("an in-memory database");

        schema::configure(&connection, schema::Role::Writing).expect("the functions register");
        schema::lay_out(&connection).expect("the schema applies");
        connection
            .execute("INSERT INTO roots (id, path) VALUES (1, '/music')", [])
            .expect("a root is stored");

        let tx = connection.transaction().expect("a transaction");
        let album = one_album(&tx);
        let asked = UNIX_EPOCH + A_MONTH;
        let due_at = |now: SystemTime| {
            !albums_to_ask(&tx, WAITED, false, now)
                .expect("the albums read back")
                .is_empty()
        };

        for refusals in 1..=WAITS_DOUBLE_AT_MOST + 3 {
            stamp_album_asked(&tx, album, Fruitless::Refused, asked).expect("the album is refused");

            let earned = AN_HOUR * (1 << u32::min(refusals - 1, WAITS_DOUBLE_AT_MOST));

            assert!(
                !due_at(asked + earned),
                "refusal {refusals} was asked again before the wait it had earned"
            );
            assert!(
                due_at(asked + earned + A_MOMENT),
                "refusal {refusals} was not asked again once its wait was out"
            );
        }
    }

    fn the_group(releases: Vec<crate::GroupRelease>) -> ReleaseGroup {
        ReleaseGroup {
            id: Mbid::new(GROUP).expect("a well-formed mbid"),
            title: ALBUM.to_owned(),
            credit: Vec::new(),
            kind: Some("Album".to_owned()),
            first_released: Some("1971-10-30".to_owned()),
            disambiguation: None,
            links: Vec::new(),
            releases,
        }
    }

    #[test]
    fn an_album_landed_as_its_group_alone_is_asked_again_for_a_pressing() {
        let mut connection = Connection::open_in_memory().expect("an in-memory database");

        schema::configure(&connection, schema::Role::Writing).expect("the functions register");
        schema::lay_out(&connection).expect("the schema applies");
        connection
            .execute("INSERT INTO roots (id, path) VALUES (1, '/music')", [])
            .expect("a root is stored");

        let tx = connection.transaction().expect("a transaction");
        let album = one_album(&tx);
        let asked = UNIX_EPOCH + A_MONTH;

        let due_at = |now: SystemTime| {
            albums_to_ask(&tx, WAITED, false, now)
                .expect("the albums read back")
                .iter()
                .any(|found| found.id == album && !found.rematch_only)
        };

        stamp_album_asked(&tx, album, Fruitless::Missed, asked).expect("the album is stamped");
        land_release_group(&tx, album, &the_group(Vec::new()), asked).expect("the group lands");

        assert!(
            !due_at(asked + A_MOMENT),
            "an album asked a moment ago is due again"
        );
        assert!(
            due_at(asked + A_DAY + A_MOMENT),
            "an album holding a group and no pressing waited for the refresh to go stale"
        );

        stamp_album_asked(&tx, album, Fruitless::Missed, asked)
            .expect("the album is stamped again");
        land_release_group(&tx, album, &the_group(Vec::new()), asked)
            .expect("the group lands again");

        assert!(
            !due_at(asked + A_DAY + A_MOMENT),
            "an album asked twice for a pressing was asked again after one wait"
        );
        assert!(due_at(asked + A_DAY * 2 + A_MOMENT));

        land_release(
            &tx,
            album,
            &low_tide(vec![row(1, "Small Mercies", None)]),
            EXACTLY,
            asked,
        )
        .expect("the pressing lands");

        assert!(
            !due_at(asked + A_DAY * 4),
            "an album whose pressing landed is still being asked for one"
        );
    }

    #[test]
    fn a_release_that_lands_puts_the_wait_back_to_where_it_started() {
        let mut connection = Connection::open_in_memory().expect("an in-memory database");

        schema::configure(&connection, schema::Role::Writing).expect("the functions register");
        schema::lay_out(&connection).expect("the schema applies");
        connection
            .execute("INSERT INTO roots (id, path) VALUES (1, '/music')", [])
            .expect("a root is stored");

        let tx = connection.transaction().expect("a transaction");
        let album = one_album(&tx);
        let asked = UNIX_EPOCH + A_MONTH;

        let due_at = |now: SystemTime| {
            albums_to_ask(&tx, WAITED, false, now)
                .expect("the albums read back")
                .iter()
                .any(|found| found.id == album && !found.rematch_only)
        };

        for _ in 0..3 {
            stamp_album_asked(&tx, album, Fruitless::Missed, asked).expect("the album is stamped");
        }

        land_release(
            &tx,
            album,
            &low_tide(vec![row(1, "Small Mercies", None)]),
            EXACTLY,
            asked,
        )
        .expect("the release lands");

        assert!(
            !due_at(asked + A_DAY * 4),
            "an album the reference answered is asked again before it is stale"
        );

        stamp_album_asked(&tx, album, Fruitless::Missed, asked)
            .expect("the album is stamped once more");

        assert!(
            !due_at(asked + A_MOMENT),
            "an album asked a moment ago is due again"
        );
        assert!(
            due_at(asked + A_MONTH + A_MOMENT),
            "an answer that went stale did not make the album due"
        );
    }

    #[test]
    fn a_closest_pressing_is_kept_as_one_until_a_pressing_that_matches_lands() {
        let mut connection = Connection::open_in_memory().expect("an in-memory database");

        schema::configure(&connection, schema::Role::Writing).expect("the functions register");
        schema::lay_out(&connection).expect("the schema applies");
        connection
            .execute("INSERT INTO roots (id, path) VALUES (1, '/music')", [])
            .expect("a root is stored");

        let tx = connection.transaction().expect("a transaction");
        let album = one_album(&tx);
        let release = low_tide(vec![row(1, "Small Mercies", None)]);

        let fit = || -> Option<i64> {
            tx.query_row(
                "SELECT pressing_fit FROM albums WHERE id = ?1",
                params![album.get() as i64],
                |row| row.get(0),
            )
            .expect("the album reads back")
        };

        land_release(
            &tx,
            album,
            &release,
            Pressing::Fitted(Fit::Narrower),
            UNIX_EPOCH,
        )
        .expect("the closest pressing lands");

        let fitted = fit();

        land_release(&tx, album, &release, Pressing::AsHeld, UNIX_EPOCH)
            .expect("the pressing the album holds lands again");

        let held = fit();

        land_release(&tx, album, &release, EXACTLY, UNIX_EPOCH).expect("a match lands");

        let matched = fit();

        assert_eq!(fitted, Fit::Narrower.stored());
        assert_eq!(held, Fit::Narrower.stored());
        assert_eq!(matched, None);
    }

    #[test]
    fn a_stale_answer_asked_again_in_vain_waits_its_turn_like_any_other_ask() {
        let mut connection = Connection::open_in_memory().expect("an in-memory database");

        schema::configure(&connection, schema::Role::Writing).expect("the functions register");
        schema::lay_out(&connection).expect("the schema applies");
        connection
            .execute("INSERT INTO roots (id, path) VALUES (1, '/music')", [])
            .expect("a root is stored");

        let tx = connection.transaction().expect("a transaction");
        let album = one_album(&tx);
        let landed = UNIX_EPOCH + A_MONTH;

        let due_at = |now: SystemTime| {
            albums_to_ask(&tx, WAITED, false, now)
                .expect("the albums read back")
                .iter()
                .any(|found| found.id == album && !found.rematch_only)
        };

        land_release(
            &tx,
            album,
            &low_tide(vec![row(1, "Small Mercies", None)]),
            EXACTLY,
            landed,
        )
        .expect("the release lands");

        let stale = landed + A_MONTH + A_MOMENT;

        assert!(due_at(stale), "an answer gone stale is not asked again");

        stamp_album_asked(&tx, album, Fruitless::Missed, stale).expect("the album is missed");

        assert!(
            !due_at(stale + A_MOMENT),
            "a stale answer asked again in vain is due again on the very next pass"
        );
        assert!(due_at(stale + A_DAY + A_MOMENT));

        stamp_album_asked(&tx, album, Fruitless::Refused, stale).expect("the album is refused");

        assert!(!due_at(stale + A_MOMENT));
        assert!(due_at(stale + AN_HOUR + A_MOMENT));
    }

    #[test]
    fn an_answer_whose_companion_ask_was_refused_is_asked_again_once_it_has_waited() {
        let mut connection = Connection::open_in_memory().expect("an in-memory database");

        schema::configure(&connection, schema::Role::Writing).expect("the functions register");
        schema::lay_out(&connection).expect("the schema applies");
        connection
            .execute("INSERT INTO roots (id, path) VALUES (1, '/music')", [])
            .expect("a root is stored");

        let tx = connection.transaction().expect("a transaction");
        let album = one_album(&tx);
        let landed = UNIX_EPOCH + A_MONTH;

        let due_at = |now: SystemTime| {
            albums_to_ask(&tx, WAITED, false, now)
                .expect("the albums read back")
                .iter()
                .any(|found| found.id == album && !found.rematch_only)
        };

        land_release(
            &tx,
            album,
            &low_tide(vec![row(1, "Small Mercies", None)]),
            EXACTLY,
            landed,
        )
        .expect("the release lands");
        stamp_album_asked(&tx, album, Fruitless::Refused, landed + A_MOMENT)
            .expect("what was asked beside the answer is refused");

        assert!(!due_at(landed + A_MOMENT * 2));
        assert!(
            due_at(landed + AN_HOUR + A_MOMENT * 2),
            "an answer with a refusal beside it waited out the month"
        );
    }

    #[test]
    fn a_recording_id_matches_a_row_before_its_position_or_its_title_can_mislead() {
        let mut connection = Connection::open_in_memory().expect("an in-memory database");

        schema::configure(&connection, schema::Role::Writing).expect("the functions register");
        schema::lay_out(&connection).expect("the schema applies");
        connection
            .execute("INSERT INTO roots (id, path) VALUES (1, '/music')", [])
            .expect("a root is stored");

        let tx = connection.transaction().expect("a transaction");
        let mut cache = Cache::default();

        for record in [
            scanned("Small Mercies", Some(3), Some(RECORDING)),
            scanned("A Quilt of Winds", Some(2), None),
            scanned("Paper Boats!", None, None),
        ] {
            store::apply(&tx, &mut cache, &record, 0, false).expect("the track is stored");
        }

        let grouped: i64 = tx
            .query_row("SELECT id FROM albums", [], |row| row.get(0))
            .expect("one album was grouped");
        let album = AlbumId::new(grouped as u64).expect("a non-zero id");

        land_release(
            &tx,
            album,
            &low_tide(vec![
                row(1, "Small Mercies", Some(RECORDING)),
                row(2, "A Quilt of Winds", None),
                row(3, "Paper Boats", None),
                row(4, "Harbour Lights", None),
            ]),
            EXACTLY,
            UNIX_EPOCH,
        )
        .expect("the release lands");

        let matched = rematch_release_tracks(&tx, album).expect("the rows are matched");

        assert_eq!(matched, 3);

        let mut statement = tx
            .prepare(
                "SELECT rt.position, t.title FROM release_tracks rt
                   LEFT JOIN tracks t ON t.id = rt.track_id ORDER BY rt.position",
            )
            .expect("the pairing is readable");

        let paired: Vec<(u32, Option<String>)> = statement
            .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))
            .and_then(Iterator::collect::<rusqlite::Result<Vec<_>>>)
            .expect("the pairing reads back");

        assert_eq!(
            paired,
            vec![
                (1, Some("Small Mercies".to_owned())),
                (2, Some("A Quilt of Winds".to_owned())),
                (3, Some("Paper Boats!".to_owned())),
                (4, None),
            ]
        );
    }

    #[test]
    fn matching_an_album_again_writes_no_track_whose_identifiers_it_already_holds() {
        let mut connection = Connection::open_in_memory().expect("an in-memory database");

        schema::configure(&connection, schema::Role::Writing).expect("the functions register");
        schema::lay_out(&connection).expect("the schema applies");
        connection
            .execute("INSERT INTO roots (id, path) VALUES (1, '/music')", [])
            .expect("a root is stored");

        let tx = connection.transaction().expect("a transaction");
        let mut cache = Cache::default();

        store::apply(
            &tx,
            &mut cache,
            &scanned("Small Mercies", Some(1), None),
            0,
            false,
        )
        .expect("the track is stored");

        let grouped: i64 = tx
            .query_row("SELECT id FROM albums", [], |row| row.get(0))
            .expect("one album was grouped");
        let album = AlbumId::new(grouped as u64).expect("a non-zero id");

        land_release(
            &tx,
            album,
            &low_tide(vec![row(1, "Small Mercies", Some(RECORDING))]),
            EXACTLY,
            UNIX_EPOCH,
        )
        .expect("the release lands");

        rematch_release_tracks(&tx, album).expect("the rows are matched");

        let identified: Option<String> = tx
            .query_row("SELECT mbid FROM tracks", [], |row| row.get(0))
            .expect("the track reads back");
        let changes = tx.total_changes();
        let moved = rematch_release_tracks(&tx, album).expect("the rows are matched again");

        assert_eq!(identified.as_deref(), Some(RECORDING));
        assert_eq!(moved, 0);
        assert_eq!(tx.total_changes(), changes);
    }

    #[test]
    fn a_release_track_id_is_weighed_against_the_column_that_holds_one_and_not_the_recordings() {
        let mut connection = Connection::open_in_memory().expect("an in-memory database");

        schema::configure(&connection, schema::Role::Writing).expect("the functions register");
        schema::lay_out(&connection).expect("the schema applies");
        connection
            .execute("INSERT INTO roots (id, path) VALUES (1, '/music')", [])
            .expect("a root is stored");

        let tx = connection.transaction().expect("a transaction");
        let mut cache = Cache::default();

        for record in [
            tagged("Small Mercies", Some(TRACK), None),
            tagged("A Quilt of Winds", None, Some(TRACK)),
        ] {
            store::apply(&tx, &mut cache, &record, 0, false).expect("the track is stored");
        }

        let grouped: i64 = tx
            .query_row("SELECT id FROM albums", [], |row| row.get(0))
            .expect("one album was grouped");
        let album = AlbumId::new(grouped as u64).expect("a non-zero id");

        land_release(
            &tx,
            album,
            &low_tide(vec![row_of_the_release(1, "Harbour Lights", TRACK)]),
            EXACTLY,
            UNIX_EPOCH,
        )
        .expect("the release lands");

        assert_eq!(
            rematch_release_tracks(&tx, album).expect("the rows are matched"),
            1
        );

        let paired: Option<String> = tx
            .query_row(
                "SELECT t.title FROM release_tracks rt
                   LEFT JOIN tracks t ON t.id = rt.track_id",
                [],
                |row| row.get(0),
            )
            .expect("the pairing reads back");

        assert_eq!(paired.as_deref(), Some("A Quilt of Winds"));
    }

    #[test]
    fn a_title_is_folded_to_its_letters_and_digits_lowercased() {
        assert_eq!(folded_title("Paper Boats!"), "paperboats");
        assert_eq!(folded_title("Lantern (Live) — Pt. 2"), "lanternlivept2");
        assert_eq!(folded_title("SLÓW WATER"), "slówwater");
        assert_eq!(folded_title("   "), "");
    }

    #[test]
    fn a_count_declared_a_disc_at_a_time_adds_up_unless_the_numbers_run_straight_on() {
        let disc = |total, first| DeclaredDisc {
            total,
            first: Some(first),
        };

        assert_eq!(whole_count_of(&[]), None);
        assert_eq!(whole_count_of(&[disc(12, 1)]), Some(12));
        assert_eq!(whole_count_of(&[disc(12, 1), disc(10, 1)]), Some(22));
        assert_eq!(whole_count_of(&[disc(12, 1), disc(12, 1)]), Some(24));
        assert_eq!(whole_count_of(&[disc(22, 1), disc(22, 13)]), Some(22));
    }
}
