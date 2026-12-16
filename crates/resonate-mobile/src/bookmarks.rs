use rusqlite::{OptionalExtension as _, params};

use crate::{Error, MobilePlayer, Result, StoreOp, catalog::Catalog};

#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct Bookmark {
    pub id: u64,
    pub track: u64,
    pub at_ms: u64,
    pub name: Option<String>,
}

fn named(name: Option<&str>) -> Option<&str> {
    name.map(str::trim).filter(|name| !name.is_empty())
}

fn stored(value: u64) -> i64 {
    i64::try_from(value).unwrap_or(i64::MAX)
}

fn bookmark_of(row: &rusqlite::Row<'_>) -> rusqlite::Result<Bookmark> {
    Ok(Bookmark {
        id: row.get::<_, i64>(0)? as u64,
        track: row.get::<_, i64>(1)? as u64,
        at_ms: row.get::<_, i64>(2)? as u64,
        name: row.get(3)?,
    })
}

impl Catalog {
    pub(crate) fn add_bookmark(&self, track: u64, at_ms: u64) -> Result<Option<Bookmark>> {
        self.0
            .lock()
            .query_row(
                "INSERT INTO bookmarks (track, at_ms) SELECT id, ?2 FROM documents WHERE id = ?1 RETURNING id, track, at_ms, name",
                params![stored(track), stored(at_ms)],
                bookmark_of,
            )
            .optional()
            .map_err(|source| Error::store(StoreOp::Write, source))
    }

    pub(crate) fn bookmarks_of(&self, track: u64) -> Result<Vec<Bookmark>> {
        let connection = self.0.lock();
        let mut query = connection
            .prepare_cached(
                "SELECT id, track, at_ms, name FROM bookmarks WHERE track = ?1 ORDER BY at_ms, id",
            )
            .map_err(|source| Error::store(StoreOp::Read, source))?;

        query
            .query_map([stored(track)], bookmark_of)
            .and_then(Iterator::collect)
            .map_err(|source| Error::store(StoreOp::Read, source))
    }

    pub(crate) fn bookmark(&self, id: u64) -> Result<Option<Bookmark>> {
        self.0
            .lock()
            .query_row(
                "SELECT id, track, at_ms, name FROM bookmarks WHERE id = ?1",
                [stored(id)],
                bookmark_of,
            )
            .optional()
            .map_err(|source| Error::store(StoreOp::Read, source))
    }

    pub(crate) fn rename_bookmark(&self, id: u64, name: Option<&str>) -> Result<bool> {
        self.0
            .lock()
            .execute(
                "UPDATE bookmarks SET name = ?2 WHERE id = ?1 AND name IS NOT ?2",
                params![stored(id), named(name)],
            )
            .map(|changed| changed > 0)
            .map_err(|source| Error::store(StoreOp::Write, source))
    }

    pub(crate) fn forget_bookmark(&self, id: u64) -> Result<bool> {
        self.0
            .lock()
            .execute("DELETE FROM bookmarks WHERE id = ?1", [stored(id)])
            .map(|changed| changed > 0)
            .map_err(|source| Error::store(StoreOp::Write, source))
    }
}

#[uniffi::export]
impl MobilePlayer {
    pub fn add_bookmark(&self, track: u64, at_ms: u64) -> Result<Option<Bookmark>> {
        self.catalog.add_bookmark(track, at_ms)
    }

    pub fn bookmark_here(&self) -> Result<Option<Bookmark>> {
        let Some(here) = self.heard_in_a_document()? else {
            return Ok(None);
        };

        self.catalog.add_bookmark(here.document, here.at_ms)
    }

    pub fn bookmarks_of(&self, track: u64) -> Result<Vec<Bookmark>> {
        self.catalog.bookmarks_of(track)
    }

    pub fn rename_bookmark(&self, id: u64, name: Option<String>) -> Result<bool> {
        self.catalog.rename_bookmark(id, name.as_deref())
    }

    pub fn forget_bookmark(&self, id: u64) -> Result<bool> {
        self.catalog.forget_bookmark(id)
    }

    pub fn jump_to_bookmark(&self, id: u64) -> Result<bool> {
        let Some(bookmark) = self.catalog.bookmark(id)? else {
            return Ok(false);
        };

        let player = self.playing.player()?;
        let (state, queue) = (player.state(), player.queued());

        let playing = self
            .heard(&state, &queue.rows)
            .current
            .map(|track| track.id);

        if playing != Some(bookmark.track) {
            return Ok(false);
        }

        self.seek(bookmark.at_ms)?;
        Ok(true)
    }
}

struct HeardInADocument {
    document: u64,
    at_ms: u64,
}

impl MobilePlayer {
    fn heard_in_a_document(&self) -> Result<Option<HeardInADocument>> {
        let player = self.playing.player()?;
        let (state, queue) = (player.state(), player.queued());

        if state.current.is_none() {
            return Ok(None);
        }

        let heard = self.heard(&state, &queue.rows);

        Ok(heard
            .current
            .map(|track| track.id)
            .filter(|document| *document != 0)
            .map(|document| HeardInADocument {
                document,
                at_ms: heard.position_ms,
            }))
    }
}

#[cfg(test)]
mod tests {
    use std::{env, fs, process};

    use rusqlite::{Connection, functions::FunctionFlags};

    use super::*;
    use crate::{
        catalog::{MIGRATIONS, PLACES_IN_A_SONG_ARE_KEPT, refolding_on},
        harness::Harness,
        vanished::Absorbing,
    };

    fn names(kept: &[Bookmark]) -> Vec<(u64, Option<&str>)> {
        kept.iter()
            .map(|bookmark| (bookmark.at_ms, bookmark.name.as_deref()))
            .collect()
    }

    fn song(catalog: &Catalog, name: &str) -> crate::Track {
        catalog
            .upsert(crate::Track {
                uri: format!("resonate-folder://local/{name}"),
                name: name.into(),
                title: "Wavebreak".into(),
                artist: "Sölvi".into(),
                album: "Seabrook".into(),
                duration_ms: 255_000,
                ..crate::Track::default()
            })
            .expect("upserted")
    }

    #[test]
    fn a_place_kept_in_a_song_is_listed_in_order_named_renamed_cleared_and_forgotten() {
        let harness = Harness::new();
        let song = harness.song('a').id;

        let late = harness
            .player
            .add_bookmark(song, 90_000)
            .expect("kept")
            .expect("a bookmark");
        let early = harness
            .player
            .add_bookmark(song, 12_000)
            .expect("kept")
            .expect("a bookmark");
        let nowhere = harness.player.add_bookmark(0, 1_000).expect("asked");
        let gone = harness.player.add_bookmark(9_999, 1_000).expect("asked");

        let kept = harness.player.bookmarks_of(song).expect("read");

        let named = harness
            .player
            .rename_bookmark(early.id, Some("  Bridge  ".into()))
            .expect("named");
        let unchanged = harness
            .player
            .rename_bookmark(early.id, Some("Bridge".into()))
            .expect("named alike");
        let bridged = harness.player.bookmarks_of(song).expect("read");
        let blank = harness
            .player
            .rename_bookmark(early.id, Some("   ".into()))
            .expect("cleared");
        let cleared = harness.player.bookmarks_of(song).expect("read");
        let forgotten = harness.player.forget_bookmark(late.id).expect("forgotten");
        let forgotten_again = harness.player.forget_bookmark(late.id).expect("asked");
        let left = harness.player.bookmarks_of(song).expect("read");

        assert_eq!(nowhere, None);
        assert_eq!(gone, None);
        assert_eq!(names(&kept), [(12_000, None), (90_000, None)]);
        assert_eq!((named, unchanged), (true, false));
        assert_eq!(names(&bridged), [(12_000, Some("Bridge")), (90_000, None)]);
        assert!(blank);
        assert_eq!(names(&cleared), [(12_000, None), (90_000, None)]);
        assert_eq!((forgotten, forgotten_again), (true, false));
        assert_eq!(left, [early]);
    }

    #[test]
    fn a_bookmark_jumps_to_its_place_only_while_its_song_plays() {
        let harness = Harness::new();

        harness.resumed("ab", 0, 0);

        let here = harness
            .player
            .add_bookmark(harness.song('a').id, 1_250)
            .expect("kept")
            .expect("a bookmark");
        let elsewhere = harness
            .player
            .add_bookmark(harness.song('b').id, 500)
            .expect("kept")
            .expect("a bookmark");

        let jumped = harness.player.jump_to_bookmark(here.id).expect("asked");
        let landed = harness.settled(|snapshot| snapshot.position_ms == 1_250);
        let not_playing = harness
            .player
            .jump_to_bookmark(elsewhere.id)
            .expect("asked");
        let unknown = harness.player.jump_to_bookmark(9_999).expect("asked");
        let stayed = harness.player.snapshot().expect("a snapshot");

        assert!(jumped);
        assert_eq!(landed.queue_index, 0);
        assert!(!not_playing);
        assert!(!unknown);
        assert_eq!((stayed.queue_index, stayed.position_ms), (0, 1_250));
    }

    #[test]
    fn a_bookmark_kept_here_is_kept_in_the_song_heard_at_the_place_it_is_heard() {
        let harness = Harness::new();

        let nothing_playing = harness.player.bookmark_here().expect("asked");

        harness.resumed("ab", 1, 1_300);
        harness.settled(|snapshot| snapshot.position_ms == 1_300);

        let here = harness.player.bookmark_here().expect("kept");
        let listed = harness
            .player
            .bookmarks_of(harness.song('b').id)
            .expect("read");

        assert_eq!(nothing_playing, None);
        assert_eq!(
            here.map(|bookmark| (bookmark.track, bookmark.at_ms)),
            Some((harness.song('b').id, 1_300))
        );
        assert_eq!(names(&listed), [(1_300, None)]);
    }

    #[test]
    fn a_bookmark_goes_with_its_song_and_follows_it_to_the_file_that_takes_its_place() {
        let catalog = Catalog::open(std::path::Path::new(":memory:")).expect("a catalog");
        let lost = song(&catalog, "Wavebreak.flac");
        let deleted = song(&catalog, "Luna.flac");

        catalog.add_bookmark(lost.id, 30_000).expect("kept");
        catalog.add_bookmark(deleted.id, 5_000).expect("kept");
        catalog
            .mark_missing(&[lost.id as i64], &[])
            .expect("hidden");

        let back = song(&catalog, "Wavebreak (1).flac");

        catalog
            .take_the_place_of_missing(back.id, Absorbing::EveryHidden)
            .expect("taken over");
        catalog
            .0
            .lock()
            .execute("DELETE FROM documents WHERE id = ?1", [deleted.id as i64])
            .expect("deleted");

        let followed = catalog.bookmarks_of(back.id).expect("read");
        let left_behind = catalog.bookmarks_of(lost.id).expect("read");
        let with_the_deleted = catalog.bookmarks_of(deleted.id).expect("read");

        assert_eq!(names(&followed), [(30_000, None)]);
        assert!(left_behind.is_empty());
        assert!(with_the_deleted.is_empty());
    }

    #[test]
    fn a_catalog_from_before_places_were_kept_keeps_its_songs_and_gains_bookmarks_that_go_with_them()
     {
        let path = env::temp_dir().join(format!(
            "resonate-mobile-bookmarks-{}-{}.sqlite",
            process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .expect("a clock")
                .as_nanos()
        ));
        let before = MIGRATIONS
            .iter()
            .position(|step| *step == PLACES_IN_A_SONG_ARE_KEPT)
            .expect("a step of the chain");
        let connection = Connection::open(&path).expect("a database");

        connection
            .create_scalar_function(
                "folded",
                1,
                FunctionFlags::SQLITE_UTF8 | FunctionFlags::SQLITE_DETERMINISTIC,
                |context| Ok(resonate_core::folded_letters(&context.get::<String>(0)?)),
            )
            .expect("the fold");
        refolding_on(&connection).expect("the refold");

        for step in &MIGRATIONS[..before] {
            connection.execute_batch(step).expect("an earlier step");
        }

        connection
            .execute_batch(
                "INSERT INTO documents (id, uri, name, title, artist, album, duration_ms, rate, codec)
                 VALUES (7, 'content://music/wavebreak.flac', 'wavebreak.flac', 'Wavebreak', 'Sölvi', 'Seabrook', 255000, 44100, 'FLAC')",
            )
            .expect("a song of before");
        connection
            .pragma_update(
                None,
                "user_version",
                u32::try_from(before).expect("a count"),
            )
            .expect("its stamp");
        drop(connection);

        let opened = Catalog::open(&path).expect("migrated");
        let kept_song = opened.track(7).expect("the song of before");
        let kept = opened.add_bookmark(7, 61_000).expect("kept");
        let listed = opened.bookmarks_of(7).expect("read");
        let blank_name = opened
            .0
            .lock()
            .execute("UPDATE bookmarks SET name = '  '", []);
        let before_the_song = opened
            .0
            .lock()
            .execute("UPDATE bookmarks SET at_ms = -1", []);

        opened
            .0
            .lock()
            .execute("DELETE FROM documents WHERE id = 7", [])
            .expect("the song deleted");

        let after = opened.bookmarks_of(7).expect("read");

        assert_eq!(kept_song.title, "Wavebreak");
        assert_eq!(kept.map(|bookmark| bookmark.at_ms), Some(61_000));
        assert_eq!(names(&listed), [(61_000, None)]);
        assert!(blank_name.is_err());
        assert!(before_the_song.is_err());
        assert!(after.is_empty());

        drop(opened);

        let _ = fs::remove_file(path);
    }
}
