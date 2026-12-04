use std::time::{Duration, SystemTime};

use resonate_core::TrackId;
use rusqlite::{OptionalExtension as _, params};

use super::Library;
use crate::{Error, Result, StoreOp, Track, store};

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

fn named(name: Option<&str>) -> Option<&str> {
    name.map(str::trim).filter(|name| !name.is_empty())
}

fn nanos_of(at: Duration) -> i64 {
    i64::try_from(at.as_nanos()).unwrap_or(i64::MAX)
}

impl Library {
    pub fn add_bookmark(
        &self,
        track: TrackId,
        at: Duration,
        name: Option<&str>,
    ) -> Result<Option<BookmarkId>> {
        self.inner.write(|transaction| {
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
        self.inner.write(|transaction| {
            transaction
                .execute(
                    "UPDATE bookmarks SET name = ?2 WHERE id = ?1 AND name IS NOT ?2",
                    params![id.0, named(name)],
                )
                .map(|changed| changed > 0)
                .map_err(|source| Error::store(StoreOp::Update, source))
        })
    }

    pub fn forget_bookmark(&self, id: BookmarkId) -> Result<bool> {
        self.inner.write(|transaction| {
            transaction
                .execute("DELETE FROM bookmarks WHERE id = ?1", params![id.0])
                .map(|changed| changed > 0)
                .map_err(|source| Error::store(StoreOp::Delete, source))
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
