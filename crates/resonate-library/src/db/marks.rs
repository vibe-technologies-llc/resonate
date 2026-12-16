use std::time::{Duration, SystemTime};

use resonate_core::{Recording, TrackId, bookmark_lengths_agree};
use rusqlite::{Connection, OptionalExtension as _, Row as SqlRow, params};

use super::Library;
use crate::{
    Error, Result, StoreOp, Track,
    playlist::Row,
    store,
    synced::{RECORDING_COLUMNS, RECORDING_JOINS, confirmed_copies, recording_at},
};

#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq, PartialOrd, Ord)]
pub struct BookmarkId(i64);

impl BookmarkId {
    pub const fn get(self) -> i64 {
        self.0
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Bookmark {
    pub id: BookmarkId,
    pub track: TrackId,
    pub at: Duration,
    pub name: Option<String>,
    pub made: SystemTime,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SyncedBookmark {
    pub id: BookmarkId,
    pub made: i64,
    pub track: TrackId,
    pub recording: Recording,
    pub length: Duration,
    pub at: Duration,
    pub name: Option<String>,
}

struct Copy {
    track: i64,
    shown: bool,
    recording: Recording,
    length: Duration,
}

fn named(name: Option<&str>) -> Option<&str> {
    name.map(str::trim).filter(|name| !name.is_empty())
}

fn nanos_of(at: Duration) -> i64 {
    i64::try_from(at.as_nanos()).unwrap_or(i64::MAX)
}

fn duration_of(nanos: i64) -> Duration {
    Duration::from_nanos(u64::try_from(nanos).unwrap_or(0))
}

fn synced_at(row: &SqlRow<'_>) -> rusqlite::Result<Option<SyncedBookmark>> {
    let Some(recording) = recording_at(row, 5)? else {
        return Ok(None);
    };
    let Some(length) = recording.length else {
        return Ok(None);
    };
    let Ok(track) = TrackId::new(row.get::<_, i64>(2)?.cast_unsigned()) else {
        return Ok(None);
    };

    Ok(Some(SyncedBookmark {
        id: BookmarkId(row.get(0)?),
        made: row.get(1)?,
        track,
        recording,
        length,
        at: duration_of(row.get(3)?),
        name: row.get(4)?,
    }))
}

fn copies_lasting(
    connection: &Connection,
    recording: &Recording,
    length: Duration,
) -> Result<Vec<Copy>> {
    let mut statement = connection
        .prepare_cached(&format!(
            "SELECT t.id, t.hidden = 0, {RECORDING_COLUMNS} FROM tracks t {RECORDING_JOINS}
              WHERE t.path = ?1 AND t.span_start = ?2"
        ))
        .map_err(|source| Error::store(StoreOp::Prepare, source))?;
    let mut copies = Vec::new();

    for cut in confirmed_copies(connection, recording)? {
        let row = Row::of(&cut)?;
        let held = statement
            .query_row(params![row.path, row.start], |row| {
                Ok((row.get(0)?, row.get(1)?, recording_at(row, 2)?))
            })
            .optional()
            .map_err(|source| Error::store(StoreOp::Query, source))?;

        let Some((track, shown, Some(recording))) = held else {
            continue;
        };

        if let Some(held_for) = recording.length
            && bookmark_lengths_agree(length, held_for)
        {
            copies.push(Copy {
                track,
                shown,
                length: held_for,
                recording,
            });
        }
    }

    copies.sort_by_key(|copy| (!copy.shown, copy.track));
    Ok(copies)
}

impl Library {
    pub fn add_bookmark(
        &self,
        track: TrackId,
        at: Duration,
        name: Option<&str>,
    ) -> Result<Option<BookmarkId>> {
        self.inner
            .write(|transaction| {
                transaction
                    .query_row(
                        "INSERT INTO bookmarks (track_id, at, name, made)
                     SELECT id, ?2, ?3, ?4 FROM tracks WHERE id = ?1
                     RETURNING id",
                        params![
                            track.get() as i64,
                            nanos_of(at),
                            named(name),
                            store::to_nanos(SystemTime::now())
                        ],
                        |row| row.get(0),
                    )
                    .optional()
                    .map(|made| made.map(BookmarkId))
                    .map_err(|source| Error::store(StoreOp::Insert, source))
            })
            .inspect(|made| {
                if made.is_some() {
                    self.inner.bookmarks_changed();
                }
            })
    }

    pub fn bookmarks_of(&self, track: TrackId) -> Result<Vec<Bookmark>> {
        let rows: Vec<(i64, i64, Option<String>, i64)> = self.inner.read(|connection| {
            connection
                .prepare_cached(
                    "SELECT id, at, name, made FROM bookmarks
                      WHERE track_id = ?1 ORDER BY at, id",
                )
                .map_err(|source| Error::store(StoreOp::Prepare, source))?
                .query_map(params![track.get() as i64], |row| {
                    Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?))
                })
                .and_then(|rows| rows.collect())
                .map_err(|source| Error::store(StoreOp::Query, source))
        })?;

        Ok(rows
            .into_iter()
            .map(|(id, at, name, made)| Bookmark {
                id: BookmarkId(id),
                track,
                at: Duration::from_nanos(u64::try_from(at).unwrap_or(0)),
                name,
                made: store::from_nanos(made),
            })
            .collect())
    }

    pub fn rename_bookmark(&self, id: BookmarkId, name: Option<&str>) -> Result<bool> {
        self.inner
            .write(|transaction| {
                transaction
                    .execute(
                        "UPDATE bookmarks SET name = ?2 WHERE id = ?1 AND name IS NOT ?2",
                        params![id.0, named(name)],
                    )
                    .map(|changed| changed > 0)
                    .map_err(|source| Error::store(StoreOp::Update, source))
            })
            .inspect(|renamed| {
                if *renamed {
                    self.inner.bookmarks_changed();
                }
            })
    }

    pub fn forget_bookmark(&self, id: BookmarkId) -> Result<bool> {
        self.inner
            .write(|transaction| {
                transaction
                    .execute("DELETE FROM bookmarks WHERE id = ?1", params![id.0])
                    .map(|changed| changed > 0)
                    .map_err(|source| Error::store(StoreOp::Delete, source))
            })
            .inspect(|forgotten| {
                if *forgotten {
                    self.inner.bookmarks_changed();
                }
            })
    }

    pub fn synced_bookmarks(&self) -> Result<Vec<SyncedBookmark>> {
        let rows = self.inner.read(|connection| {
            connection
                .prepare_cached(&format!(
                    "SELECT b.id, b.made, b.track_id, b.at, b.name, {RECORDING_COLUMNS}
                       FROM bookmarks b JOIN tracks t ON t.id = b.track_id {RECORDING_JOINS}
                      ORDER BY b.id"
                ))
                .map_err(|source| Error::store(StoreOp::Prepare, source))?
                .query_map([], synced_at)
                .and_then(|rows| rows.collect::<rusqlite::Result<Vec<_>>>())
                .map_err(|source| Error::store(StoreOp::Query, source))
        })?;

        Ok(rows.into_iter().flatten().collect())
    }

    pub fn take_synced_bookmark(
        &self,
        recording: &Recording,
        length: Duration,
        at: Duration,
        name: Option<&str>,
    ) -> Result<Option<SyncedBookmark>> {
        let taken = self.inner.write(|transaction| {
            let Some(copy) = copies_lasting(transaction, recording, length)?
                .into_iter()
                .next()
            else {
                return Ok(None);
            };
            let name = named(name);
            let made = store::to_nanos(SystemTime::now());

            let id: i64 = transaction
                .query_row(
                    "INSERT INTO bookmarks (track_id, at, name, made) VALUES (?1, ?2, ?3, ?4)
                     RETURNING id",
                    params![copy.track, nanos_of(at), name, made],
                    |row| row.get(0),
                )
                .map_err(|source| Error::store(StoreOp::Insert, source))?;

            Ok(Some(SyncedBookmark {
                id: BookmarkId(id),
                made,
                track: TrackId::new(copy.track.cast_unsigned())?,
                recording: copy.recording,
                length: copy.length,
                at: duration_of(nanos_of(at)),
                name: name.map(str::to_owned),
            }))
        })?;

        if taken.is_some() {
            self.inner.arrived();
        }
        Ok(taken)
    }

    pub fn rename_synced_bookmark(&self, id: i64, made: i64, name: Option<&str>) -> Result<bool> {
        let renamed = self.inner.write(|transaction| {
            transaction
                .execute(
                    "UPDATE bookmarks SET name = ?3 WHERE id = ?1 AND made = ?2 AND name IS NOT ?3",
                    params![id, made, named(name)],
                )
                .map(|changed| changed > 0)
                .map_err(|source| Error::store(StoreOp::Update, source))
        })?;

        if renamed {
            self.inner.arrived();
        }
        Ok(renamed)
    }

    pub fn forget_synced_bookmark(&self, id: i64, made: i64) -> Result<bool> {
        let forgotten = self.inner.write(|transaction| {
            transaction
                .execute(
                    "DELETE FROM bookmarks WHERE id = ?1 AND made = ?2",
                    params![id, made],
                )
                .map(|changed| changed > 0)
                .map_err(|source| Error::store(StoreOp::Delete, source))
        })?;

        if forgotten {
            self.inner.arrived();
        }
        Ok(forgotten)
    }

    pub fn track_stands(&self, track: TrackId) -> Result<bool> {
        self.inner.read(|connection| {
            connection
                .query_row(
                    "SELECT EXISTS (SELECT 1 FROM tracks WHERE id = ?1)",
                    params![track.get() as i64],
                    |row| row.get(0),
                )
                .map_err(|source| Error::store(StoreOp::Query, source))
        })
    }

    pub fn parts_of_the_file(&self, track: TrackId) -> Result<Vec<Track>> {
        let ids: Vec<i64> = self.inner.read(|connection| {
            connection
                .prepare_cached(
                    "SELECT part.id FROM tracks AS this
                       JOIN tracks AS part ON part.path = this.path
                      WHERE this.id = ?1
                        AND (this.span_frames IS NOT NULL OR this.span_start > 0)
                        AND (part.span_frames IS NOT NULL OR part.span_start > 0)
                      ORDER BY part.span_start",
                )
                .map_err(|source| Error::store(StoreOp::Prepare, source))?
                .query_map(params![track.get() as i64], |row| row.get(0))
                .and_then(|rows| rows.collect())
                .map_err(|source| Error::store(StoreOp::Query, source))
        })?;
        let ids = ids
            .into_iter()
            .map(|id| TrackId::new(id as u64))
            .collect::<std::result::Result<Vec<_>, _>>()?;
        let mut parts = self.tracks_with_ids(&ids)?;

        parts.sort_by_key(|part| part.span.map(|span| span.start()));
        Ok(parts)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(library: &Library, sql: &str) {
        library
            .inner
            .write(|transaction| {
                transaction
                    .execute_batch(sql)
                    .map_err(|source| Error::store(StoreOp::Insert, source))
            })
            .expect("the catalog takes the statements");
    }

    fn a_file_and_a_sheet(library: &Library) {
        run(
            library,
            "INSERT INTO roots (id, path) VALUES (1, '/music');
             INSERT INTO tracks (id, root_id, path, span_start, span_frames, title, duration,
                                 sample_rate, channels, sample_format, codec, file_size,
                                 modified, added, seen)
             VALUES
                 (1, 1, '/music/whole.flac', 0, NULL, 'Whole', 300, 44100, 2, 1, 1, 0, 0, 1, 0),
                 (2, 1, '/music/book.flac', 441000, 441000, 'Second', 10, 44100, 2, 1, 1, 0, 0, 1, 0),
                 (3, 1, '/music/book.flac', 0, 441000, 'First', 10, 44100, 2, 1, 1, 0, 0, 1, 0),
                 (4, 1, '/music/book.flac', 882000, NULL, 'Third', 10, 44100, 2, 1, 1, 0, 0, 1, 0);",
        );
    }

    fn track(id: u64) -> TrackId {
        TrackId::new(id).expect("a track id")
    }

    fn titles(parts: &[Track]) -> Vec<&str> {
        parts.iter().map(|part| part.title.as_str()).collect()
    }

    #[test]
    fn a_place_kept_in_a_song_is_listed_in_order_renamed_and_forgotten() -> Result<()> {
        let library = Library::open_in_memory()?;

        a_file_and_a_sheet(&library);

        let late = library.add_bookmark(track(1), Duration::from_secs(90), Some("  Solo  "))?;
        let early = library.add_bookmark(track(1), Duration::from_secs(12), Some("   "))?;
        let unknown = library.add_bookmark(track(9), Duration::from_secs(1), None)?;

        let kept = library.bookmarks_of(track(1))?;
        let renamed = early.is_some_and(|early| {
            library
                .rename_bookmark(early, Some("Bridge"))
                .expect("a rename")
        });
        let forgotten = late.is_some_and(|late| library.forget_bookmark(late).expect("a forget"));
        let left = library.bookmarks_of(track(1))?;

        assert_eq!(unknown, None);
        assert_eq!(
            kept.iter()
                .map(|mark| (mark.at, mark.name.as_deref()))
                .collect::<Vec<_>>(),
            [
                (Duration::from_secs(12), None),
                (Duration::from_secs(90), Some("Solo")),
            ]
        );
        assert!(renamed);
        assert!(forgotten);
        assert_eq!(
            left.iter()
                .map(|mark| (mark.at, mark.name.as_deref()))
                .collect::<Vec<_>>(),
            [(Duration::from_secs(12), Some("Bridge"))]
        );
        assert!(library.bookmarks_of(track(2))?.is_empty());
        Ok(())
    }

    #[test]
    fn a_place_kept_follows_its_row_through_a_move_and_goes_with_it() -> Result<()> {
        let library = Library::open_in_memory()?;

        a_file_and_a_sheet(&library);
        library.add_bookmark(track(1), Duration::from_secs(30), None)?;
        run(
            &library,
            "UPDATE tracks SET path = '/music/moved/whole.flac' WHERE id = 1;",
        );

        let moved = library.bookmarks_of(track(1))?;

        run(&library, "DELETE FROM tracks WHERE id = 1;");

        let held: i64 = library.inner.read(|connection| {
            connection
                .query_row("SELECT count(*) FROM bookmarks", [], |row| row.get(0))
                .map_err(|source| Error::store(StoreOp::Query, source))
        })?;

        assert_eq!(moved.len(), 1);
        assert_eq!(held, 0);
        Ok(())
    }

    const SLOW_WATER: &str = "83d91898-7763-47d7-b03b-b92132375c47";

    fn two_masters_and_a_sheet(library: &Library) {
        run(
            library,
            &format!(
                "INSERT INTO roots (id, path) VALUES (1, '/music');
                 INSERT INTO tracks (id, root_id, path, span_start, span_frames, title, mbid, duration,
                                     sample_rate, channels, sample_format, codec, file_size,
                                     modified, added, seen, hidden)
                 VALUES
                     (1, 1, '/music/slow water.flac', 0, NULL, 'Slow Water', '{SLOW_WATER}',
                      7938000, 44100, 2, 1, 1, 0, 0, 1, 0, 0),
                     (2, 1, '/music/remaster/slow water.flac', 0, NULL, 'Slow Water', '{SLOW_WATER}',
                      8202600, 44100, 2, 1, 1, 0, 0, 1, 0, 0),
                     (3, 1, '/music/side.flac', 0, 4410000, 'First', NULL, 4410000, 44100, 2, 1, 1,
                      0, 0, 1, 0, 0),
                     (4, 1, '/music/side.flac', 4410000, NULL, 'Second', NULL, 8820000, 44100, 2, 1,
                      1, 0, 0, 1, 0, 0);"
            ),
        );
    }

    fn slow_water(seconds: f64) -> Recording {
        Recording {
            mbid: resonate_core::Mbid::new(SLOW_WATER).ok(),
            title: "Slow Water".into(),
            artist: String::new(),
            album: String::new(),
            length: Some(Duration::from_secs_f64(seconds)),
        }
    }

    fn taken(
        library: &Library,
        seconds: f64,
        name: Option<&str>,
    ) -> Result<Option<SyncedBookmark>> {
        library.take_synced_bookmark(
            &slow_water(seconds),
            Duration::from_secs_f64(seconds),
            Duration::from_secs(90),
            name,
        )
    }

    #[test]
    fn a_bookmark_from_another_device_lands_on_a_copy_as_long_and_on_no_other() -> Result<()> {
        let library = Library::open_in_memory()?;

        two_masters_and_a_sheet(&library);

        let as_long = taken(&library, 180.4, Some("  Chorus "))?;
        let between = taken(&library, 183.0, None)?;
        let remastered = taken(&library, 186.5, Some("   "))?;

        let listed = library.synced_bookmarks()?;

        assert_eq!(
            as_long
                .as_ref()
                .map(|mark| (mark.track, mark.length, mark.at, mark.name.as_deref())),
            Some((
                track(1),
                Duration::from_secs(180),
                Duration::from_secs(90),
                Some("Chorus")
            ))
        );
        assert_eq!(between, None);
        assert_eq!(
            remastered
                .as_ref()
                .map(|mark| (mark.track, mark.length, mark.name.as_deref())),
            Some((track(2), Duration::from_secs(186), None))
        );
        assert_eq!(listed.len(), 2);
        assert!(listed.contains(&as_long.expect("landed")));
        assert_eq!(
            library
                .bookmarks_of(track(1))?
                .iter()
                .map(|mark| (mark.at, mark.name.as_deref()))
                .collect::<Vec<_>>(),
            [(Duration::from_secs(90), Some("Chorus"))]
        );
        Ok(())
    }

    #[test]
    fn a_bookmark_kept_in_a_cut_is_told_with_the_length_of_the_cut() -> Result<()> {
        let library = Library::open_in_memory()?;

        two_masters_and_a_sheet(&library);
        library.add_bookmark(track(4), Duration::from_secs(30), Some("Coda"))?;

        let told = library.synced_bookmarks()?;

        assert_eq!(
            told.iter()
                .map(|mark| (
                    mark.recording.title.as_str(),
                    mark.length,
                    mark.at,
                    mark.name.as_deref()
                ))
                .collect::<Vec<_>>(),
            [(
                "Second",
                Duration::from_secs(200),
                Duration::from_secs(30),
                Some("Coda")
            )]
        );
        Ok(())
    }

    #[test]
    fn a_bookmark_from_another_device_is_renamed_and_forgotten_only_as_the_one_it_was_kept_as()
    -> Result<()> {
        let library = Library::open_in_memory()?;

        two_masters_and_a_sheet(&library);

        let landed = taken(&library, 180.0, None)?.expect("landed");
        let revision = library.catalog_revision();

        let renamed_elsewhere =
            library.rename_synced_bookmark(landed.id.get(), landed.made + 1, Some("Solo"))?;
        let renamed = library.rename_synced_bookmark(landed.id.get(), landed.made, Some("Solo"))?;
        let named_alike =
            library.rename_synced_bookmark(landed.id.get(), landed.made, Some(" Solo "))?;
        let named = library.bookmarks_of(track(1))?;
        let forgotten_elsewhere =
            library.forget_synced_bookmark(landed.id.get(), landed.made + 1)?;
        let forgotten = library.forget_synced_bookmark(landed.id.get(), landed.made)?;

        assert!(!renamed_elsewhere);
        assert!(renamed);
        assert!(!named_alike);
        assert_eq!(
            named.first().and_then(|mark| mark.name.as_deref()),
            Some("Solo")
        );
        assert!(!forgotten_elsewhere);
        assert!(forgotten);
        assert!(library.bookmarks_of(track(1))?.is_empty());
        assert_ne!(library.catalog_revision(), revision);
        assert!(library.track_stands(track(1))?);
        assert!(!library.track_stands(track(9))?);
        Ok(())
    }

    #[test]
    fn a_bookmark_kept_renamed_or_forgotten_here_moves_the_revision_sync_looks_at() -> Result<()> {
        let library = Library::open_in_memory()?;

        a_file_and_a_sheet(&library);

        let before = library.catalog_revision();
        let kept = library
            .add_bookmark(track(1), Duration::from_secs(5), None)?
            .expect("kept");
        let after_keeping = library.catalog_revision();

        library.rename_bookmark(kept, Some("Verse"))?;

        let after_naming = library.catalog_revision();

        library.forget_bookmark(kept)?;

        let after_forgetting = library.catalog_revision();

        assert_ne!(after_keeping, before);
        assert_ne!(after_naming, after_keeping);
        assert_ne!(after_forgetting, after_naming);
        Ok(())
    }

    #[test]
    fn a_cut_of_a_file_is_listed_beside_the_other_parts_and_a_whole_file_has_none() -> Result<()> {
        let library = Library::open_in_memory()?;

        a_file_and_a_sheet(&library);

        let parts = library.parts_of_the_file(track(2))?;
        let whole = library.parts_of_the_file(track(1))?;

        assert_eq!(titles(&parts), ["First", "Second", "Third"]);
        assert!(whole.is_empty());
        Ok(())
    }
}
