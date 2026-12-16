use std::{collections::BTreeSet, time::Duration};

use rusqlite::{OptionalExtension, params};

use super::{Ledger, Looking, device_from, millis};
use crate::{
    Error, Result, StoreOp,
    catalog::{Catalog, LocalBookmark, LocalBookmarkId},
    change::{BOOKMARK_KEY_BYTES, BookmarkBody, BookmarkKey, BookmarkNote, Stamp},
    wire::{decoded_recording, encoded_recording},
};

pub(super) const BOOKMARKS_TRAVEL: &str = "
CREATE TABLE bookmarks (
    key BLOB PRIMARY KEY,
    local_id INTEGER,
    local_made INTEGER,
    local_song INTEGER,
    recording BLOB,
    length INTEGER,
    at INTEGER,
    name TEXT,
    gone INTEGER NOT NULL DEFAULT 0,
    nanos INTEGER NOT NULL,
    stamped_by BLOB NOT NULL,
    owed INTEGER NOT NULL DEFAULT 0
) STRICT;
CREATE UNIQUE INDEX bookmarks_by_local ON bookmarks(local_id, local_made) WHERE local_id IS NOT NULL;
";

const NOTED: &str =
    "INSERT INTO bookmarks (key, recording, length, at, name, gone, nanos, stamped_by, owed)
     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)
     ON CONFLICT (key) DO UPDATE SET recording = ?2, length = ?3, at = ?4, name = ?5, gone = ?6,
         nanos = ?7, stamped_by = ?8, owed = ?9";

const COLUMNS: &str =
    "key, local_id, local_made, local_song, recording, length, at, name, gone, nanos, stamped_by";

#[derive(Clone, Copy, PartialEq, Eq)]
enum Owed {
    ToTell,
    Heard,
}

struct StoredBookmark {
    key: BookmarkKey,
    local: Option<LocalBookmarkId>,
    song: Option<i64>,
    body: Option<BookmarkBody>,
    stamp: Stamp,
}

struct BookmarkRow {
    key: Vec<u8>,
    local_id: Option<i64>,
    local_made: Option<i64>,
    local_song: Option<i64>,
    recording: Option<Vec<u8>>,
    length: Option<i64>,
    at: Option<i64>,
    name: Option<String>,
    gone: bool,
    nanos: i64,
    stamped_by: Vec<u8>,
}

fn bookmark_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<BookmarkRow> {
    Ok(BookmarkRow {
        key: row.get(0)?,
        local_id: row.get(1)?,
        local_made: row.get(2)?,
        local_song: row.get(3)?,
        recording: row.get(4)?,
        length: row.get(5)?,
        at: row.get(6)?,
        name: row.get(7)?,
        gone: row.get(8)?,
        nanos: row.get(9)?,
        stamped_by: row.get(10)?,
    })
}

fn duration_of(millis: i64) -> Duration {
    Duration::from_millis(millis.cast_unsigned())
}

fn key_from(bytes: &[u8]) -> BookmarkKey {
    let mut key = [0; BOOKMARK_KEY_BYTES];

    let length = bytes.len().min(key.len());

    key[..length].copy_from_slice(&bytes[..length]);
    BookmarkKey(key)
}

impl BookmarkRow {
    fn into_stored(self) -> Result<StoredBookmark> {
        let body = match (self.gone, self.recording, self.length, self.at) {
            (false, Some(recording), Some(length), Some(at)) => Some(BookmarkBody {
                recording: decoded_recording(&recording)?,
                length: duration_of(length),
                at: duration_of(at),
                name: self.name,
            }),
            _ => None,
        };
        Ok(StoredBookmark {
            key: key_from(&self.key),
            local: self
                .local_id
                .zip(self.local_made)
                .map(|(id, made)| LocalBookmarkId { id, made }),
            song: self.local_song,
            body,
            stamp: Stamp {
                nanos: self.nanos,
                device: device_from(&self.stamped_by),
            },
        })
    }
}

fn the_same_place(
    catalog: &dyn Catalog,
    body: &BookmarkBody,
    local: &LocalBookmark,
) -> Result<bool> {
    if millis(body.at) != millis(local.body.at) || !body.lands_on(local.body.length) {
        return Ok(false);
    }

    if body.recording.names_the_same_song_as(&local.body.recording) {
        return Ok(true);
    }
    Ok(catalog
        .held_as(&body.recording)
        .map_err(Error::Catalog)?
        .is_some_and(|own| own.names_the_same_song_as(&local.body.recording)))
}

impl Ledger {
    pub(super) fn look_at_bookmarks(
        &mut self,
        catalog: &dyn Catalog,
        looking: Looking,
    ) -> Result<()> {
        let locals = catalog.bookmarks().map_err(Error::Catalog)?;
        let stored = self.stored_bookmarks("1")?;
        let mut adopted = BTreeSet::new();

        for local in &locals {
            let mapped = stored.iter().find(|synced| synced.local == Some(local.at));

            match mapped {
                Some(synced) => self.bookmark_looked_at(synced, local)?,

                None if looking == Looking::Everything => {
                    self.bookmark_made_here(catalog, &stored, local, &mut adopted)?;
                }

                None => {}
            }
        }

        for synced in &stored {
            let Some(at) = synced.local else {
                continue;
            };

            if !locals.iter().any(|local| local.at == at) {
                self.bookmark_gone_here(catalog, synced)?;
            }
        }
        Ok(())
    }

    fn bookmark_looked_at(&mut self, synced: &StoredBookmark, local: &LocalBookmark) -> Result<()> {
        if synced.song != Some(local.song) {
            self.connection
                .execute(
                    "UPDATE bookmarks SET local_song = ?2 WHERE key = ?1",
                    params![synced.key.0.as_slice(), local.song],
                )
                .map_err(|source| Error::store(StoreOp::Write, source))?;
        }

        let named_alike = synced
            .body
            .as_ref()
            .is_some_and(|body| body.name == local.body.name);

        if named_alike {
            return Ok(());
        }

        let stamp = self.clock.now(self.device);

        self.connection
            .execute(
                "UPDATE bookmarks SET name = ?2, nanos = ?3, stamped_by = ?4, owed = 1 WHERE key = ?1",
                params![
                    synced.key.0.as_slice(),
                    local.body.name,
                    stamp.nanos,
                    stamp.device.0.as_slice()
                ],
            )
            .map_err(|source| Error::store(StoreOp::Write, source))?;
        Ok(())
    }

    fn bookmark_made_here(
        &mut self,
        catalog: &dyn Catalog,
        stored: &[StoredBookmark],
        local: &LocalBookmark,
        adopted: &mut BTreeSet<BookmarkKey>,
    ) -> Result<()> {
        for synced in stored {
            if synced.local.is_some() || adopted.contains(&synced.key) {
                continue;
            }

            let Some(body) = &synced.body else {
                continue;
            };

            if the_same_place(catalog, body, local)? {
                adopted.insert(synced.key);
                self.placed(synced.key, local)?;
                return self.bookmark_looked_at(
                    &StoredBookmark {
                        key: synced.key,
                        local: Some(local.at),
                        song: Some(local.song),
                        body: Some(body.clone()),
                        stamp: synced.stamp,
                    },
                    local,
                );
            }
        }

        let note = BookmarkNote {
            key: BookmarkKey::minted()?,
            stamp: self.clock.now(self.device),
            body: Some(local.body.clone()),
        };

        self.noted(&note, Owed::ToTell)?;
        self.placed(note.key, local)
    }

    fn bookmark_gone_here(&mut self, catalog: &dyn Catalog, synced: &StoredBookmark) -> Result<()> {
        let song_stands = match synced.song {
            Some(song) => catalog.song_stands(song).map_err(Error::Catalog)?,
            None => false,
        };

        if !song_stands {
            self.bookmarks_tried_at = None;
            return self.unplaced(synced.key);
        }

        let forgotten = BookmarkNote {
            key: synced.key,
            stamp: self.clock.now(self.device),
            body: None,
        };

        self.noted(&forgotten, Owed::ToTell)
    }

    pub(super) fn bookmark_arrived(
        &mut self,
        catalog: &dyn Catalog,
        note: &BookmarkNote,
    ) -> Result<bool> {
        let stored = self.stored_bookmark(note.key)?;

        if stored
            .as_ref()
            .is_some_and(|stored| stored.stamp >= note.stamp)
        {
            return Ok(false);
        }

        let local = stored.as_ref().and_then(|stored| stored.local);

        let Some(body) = &note.body else {
            if let Some(at) = local {
                catalog.forget_bookmark(at).map_err(Error::Catalog)?;
            }

            self.noted(note, Owed::Heard)?;
            return Ok(local.is_some());
        };

        if let Some(at) = local {
            let renamed = stored
                .as_ref()
                .and_then(|stored| stored.body.as_ref())
                .is_none_or(|held| held.name != body.name);

            if renamed {
                catalog
                    .rename_bookmark(at, body.name.as_deref())
                    .map_err(Error::Catalog)?;
            }

            self.noted(note, Owed::Heard)?;
            return Ok(renamed);
        }

        self.noted(note, Owed::Heard)?;
        self.bookmarks_tried_at = None;
        self.place_bookmark(catalog, note.key, body, &mut None)
    }

    pub(super) fn settle_bookmarks(&mut self, catalog: &dyn Catalog) -> Result<usize> {
        let revision = catalog.revision();

        if self.bookmarks_tried_at == Some(revision) {
            return Ok(0);
        }

        let unplaced = self.stored_bookmarks("local_id IS NULL AND gone = 0")?;
        let mut locals = None;
        let mut placed = 0;

        for synced in &unplaced {
            if let Some(body) = &synced.body {
                placed +=
                    usize::from(self.place_bookmark(catalog, synced.key, body, &mut locals)?);
            }
        }

        self.bookmarks_tried_at = Some(revision);
        Ok(placed)
    }

    fn place_bookmark(
        &mut self,
        catalog: &dyn Catalog,
        key: BookmarkKey,
        body: &BookmarkBody,
        unmapped: &mut Option<Vec<LocalBookmark>>,
    ) -> Result<bool> {
        if unmapped.is_none() {
            let mapped: BTreeSet<LocalBookmarkId> = self
                .stored_bookmarks("local_id IS NOT NULL")?
                .into_iter()
                .filter_map(|synced| synced.local)
                .collect();
            let locals = catalog.bookmarks().map_err(Error::Catalog)?;

            *unmapped = Some(
                locals
                    .into_iter()
                    .filter(|local| !mapped.contains(&local.at))
                    .collect(),
            );
        }

        let orphans = unmapped.get_or_insert_with(Vec::new);
        let mut orphaned = None;

        for (at, local) in orphans.iter().enumerate() {
            if the_same_place(catalog, body, local)? {
                orphaned = Some(at);
                break;
            }
        }

        if let Some(at) = orphaned {
            let local = orphans.remove(at);

            self.placed(key, &local)?;
            return Ok(false);
        }

        let Some(local) = catalog.take_bookmark(body).map_err(Error::Catalog)? else {
            return Ok(false);
        };

        self.placed(key, &local)?;
        Ok(true)
    }

    fn placed(&self, key: BookmarkKey, local: &LocalBookmark) -> Result<()> {
        self.connection
            .execute(
                "UPDATE bookmarks SET local_id = ?2, local_made = ?3, local_song = ?4 WHERE key = ?1",
                params![key.0.as_slice(), local.at.id, local.at.made, local.song],
            )
            .map(drop)
            .map_err(|source| Error::store(StoreOp::Write, source))
    }

    fn unplaced(&self, key: BookmarkKey) -> Result<()> {
        self.connection
            .execute(
                "UPDATE bookmarks SET local_id = NULL, local_made = NULL, local_song = NULL WHERE key = ?1",
                params![key.0.as_slice()],
            )
            .map(drop)
            .map_err(|source| Error::store(StoreOp::Write, source))
    }

    fn noted(&self, note: &BookmarkNote, owed: Owed) -> Result<()> {
        let body = note.body.as_ref();

        self.connection
            .execute(
                NOTED,
                params![
                    note.key.0.as_slice(),
                    body.map(|body| encoded_recording(&body.recording)),
                    body.map(|body| millis(body.length)),
                    body.map(|body| millis(body.at)),
                    body.and_then(|body| body.name.as_deref()),
                    body.is_none(),
                    note.stamp.nanos,
                    note.stamp.device.0.as_slice(),
                    owed == Owed::ToTell,
                ],
            )
            .map_err(|source| Error::store(StoreOp::Write, source))?;

        if body.is_none() {
            self.unplaced(note.key)?;
        }
        Ok(())
    }

    fn stored_bookmark(&self, key: BookmarkKey) -> Result<Option<StoredBookmark>> {
        self.connection
            .query_row(
                &format!("SELECT {COLUMNS} FROM bookmarks WHERE key = ?1"),
                params![key.0.as_slice()],
                bookmark_row,
            )
            .optional()
            .map_err(|source| Error::store(StoreOp::Read, source))?
            .map(BookmarkRow::into_stored)
            .transpose()
    }

    fn stored_bookmarks(&self, condition: &str) -> Result<Vec<StoredBookmark>> {
        let mut statement = self
            .connection
            .prepare(&format!(
                "SELECT {COLUMNS} FROM bookmarks WHERE {condition} ORDER BY nanos, key"
            ))
            .map_err(|source| Error::store(StoreOp::Read, source))?;

        let rows = statement
            .query_map([], bookmark_row)
            .and_then(|rows| rows.collect::<rusqlite::Result<Vec<_>>>())
            .map_err(|source| Error::store(StoreOp::Read, source))?;
        rows.into_iter().map(BookmarkRow::into_stored).collect()
    }

    pub(super) fn bookmark_notes(&self, condition: &str) -> Result<Vec<BookmarkNote>> {
        Ok(self
            .stored_bookmarks(condition)?
            .into_iter()
            .map(|stored| BookmarkNote {
                key: stored.key,
                stamp: stored.stamp,
                body: stored.body,
            })
            .collect())
    }
}
