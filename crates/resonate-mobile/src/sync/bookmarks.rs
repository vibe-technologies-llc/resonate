use std::time::Duration;

use resonate_sync::{BookmarkBody, LocalBookmark, LocalBookmarkId};
use rusqlite::{Connection, OptionalExtension, Row, params};

use super::{Answered, DocumentCatalog, Found, RECORDING_COLUMNS, recording_at, unavailable};

fn listed_at(row: &Row<'_>) -> rusqlite::Result<Option<LocalBookmark>> {
    let recording = recording_at(row, 5)?;
    let Some(length) = recording.length else {
        return Ok(None);
    };

    Ok(Some(LocalBookmark {
        at: LocalBookmarkId {
            id: row.get(0)?,
            made: row.get(1)?,
        },
        song: row.get(2)?,
        body: BookmarkBody {
            recording,
            length,
            at: Duration::from_millis(row.get::<_, i64>(3)?.cast_unsigned()),
            name: row.get(4)?,
        },
    }))
}

fn listed(connection: &Connection, only: Option<i64>) -> rusqlite::Result<Vec<LocalBookmark>> {
    let mut query = connection.prepare_cached(&format!(
        "SELECT b.id, b.made, b.track, b.at_ms, b.name, {RECORDING_COLUMNS}
           FROM bookmarks b JOIN documents d ON d.id = b.track
          WHERE ?1 IS NULL OR b.id = ?1
          ORDER BY b.id"
    ))?;

    let rows = query
        .query_map([only], listed_at)?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(rows.into_iter().flatten().collect())
}

fn named(name: Option<&str>) -> Option<&str> {
    name.map(str::trim).filter(|name| !name.is_empty())
}

fn millis_of(at: Duration) -> i64 {
    i64::try_from(at.as_millis()).unwrap_or(i64::MAX)
}

impl DocumentCatalog {
    pub(super) fn bookmarks_kept(&self) -> Answered<Vec<LocalBookmark>> {
        listed(&self.catalog.0.lock(), None).map_err(unavailable)
    }

    pub(super) fn bookmark_taken(&self, body: &BookmarkBody) -> Answered<Option<LocalBookmark>> {
        let mut copies = self.candidates(&body.recording)?;

        copies.sort_by_key(|found| matches!(found, Found::Withdrawn(_)));

        let connection = self.catalog.0.lock();
        let mut lasting = connection
            .prepare_cached("SELECT duration_ms FROM documents WHERE id = ?1")
            .map_err(unavailable)?;
        let mut taken = None;

        for found in copies {
            let (Found::Visible(id) | Found::Withdrawn(id)) = found;
            let length: Option<i64> = lasting
                .query_row([id.cast_signed()], |row| row.get(0))
                .optional()
                .map_err(unavailable)?;

            if !length
                .and_then(super::length_of)
                .is_some_and(|length| body.lands_on(length))
            {
                continue;
            }

            let kept: i64 = connection
                .query_row(
                    "INSERT INTO bookmarks (track, at_ms, name) VALUES (?1, ?2, ?3) RETURNING id",
                    params![
                        id.cast_signed(),
                        millis_of(body.at),
                        named(body.name.as_deref())
                    ],
                    |row| row.get(0),
                )
                .map_err(unavailable)?;

            taken = listed(&connection, Some(kept))
                .map_err(unavailable)?
                .into_iter()
                .next();
            break;
        }

        drop(lasting);
        drop(connection);

        if taken.is_some() {
            self.arrived();
        }
        Ok(taken)
    }

    pub(super) fn bookmark_renamed(&self, at: LocalBookmarkId, name: Option<&str>) -> Answered<()> {
        let renamed = self
            .catalog
            .0
            .lock()
            .execute(
                "UPDATE bookmarks SET name = ?3 WHERE id = ?1 AND made = ?2 AND name IS NOT ?3",
                params![at.id, at.made, named(name)],
            )
            .map_err(unavailable)?;

        if renamed > 0 {
            self.arrived();
        }
        Ok(())
    }

    pub(super) fn bookmark_forgotten(&self, at: LocalBookmarkId) -> Answered<()> {
        let forgotten = self
            .catalog
            .0
            .lock()
            .execute(
                "DELETE FROM bookmarks WHERE id = ?1 AND made = ?2",
                params![at.id, at.made],
            )
            .map_err(unavailable)?;

        if forgotten > 0 {
            self.arrived();
        }
        Ok(())
    }

    pub(super) fn document_stands(&self, song: i64) -> Answered<bool> {
        self.catalog
            .0
            .lock()
            .query_row(
                "SELECT EXISTS (SELECT 1 FROM documents WHERE id = ?1)",
                [song],
                |row| row.get(0),
            )
            .map_err(unavailable)
    }
}

#[cfg(test)]
mod tests {
    use std::fs;

    use resonate_core::Recording;
    use resonate_sync::{
        BookmarkKey, BookmarkNote, Catalog as _, Change, DeviceId, Ledger, Me, SpaceId, Stamp,
    };

    use super::*;
    use crate::{
        MobilePlayer, Track,
        sync::{
            Platform,
            tests::{documents_of, folder, player, song},
        },
    };

    fn ledger() -> Ledger {
        let mut ledger = Ledger::in_memory().expect("a ledger");

        ledger.enter_space(SpaceId([6; 16])).expect("a space");
        ledger
    }

    fn told_by(ledger: &mut Ledger, documents: &DocumentCatalog) -> Vec<Change> {
        let me = Me {
            name: "Phone".into(),
            platform: Platform::Android,
        };

        ledger.look(documents, &me).expect("a look");

        let told = ledger
            .owed()
            .expect("owed")
            .into_iter()
            .flatten()
            .collect::<Vec<_>>();

        ledger.sent(&told).expect("sent");
        told
    }

    fn bookmarks_in(told: &[Change]) -> Vec<BookmarkNote> {
        told.iter()
            .filter_map(|change| match change {
                Change::Bookmark(note) => Some(note.clone()),
                _ => None,
            })
            .collect()
    }

    fn lasting(player: &MobilePlayer, uri: &str, title: &str, duration_ms: u64) -> Track {
        player
            .catalog
            .upsert(Track {
                uri: uri.into(),
                name: format!("{title}.flac"),
                title: title.into(),
                artist: "Sölvi".into(),
                album: "Seabrook".into(),
                duration_ms,
                rate: 44_100,
                codec: "FLAC".into(),
                ..Track::default()
            })
            .expect("an indexed song")
    }

    fn places(player: &MobilePlayer, track: u64) -> Vec<(u64, Option<String>)> {
        player
            .bookmarks_of(track)
            .expect("read")
            .into_iter()
            .map(|bookmark| (bookmark.at_ms, bookmark.name))
            .collect()
    }

    fn told_from_the_desk(title: &str, length_ms: u64, at_ms: u64, name: &str) -> Change {
        Change::Bookmark(BookmarkNote {
            key: BookmarkKey([title.len() as u8; 16]),
            stamp: Stamp {
                nanos: resonate_sync::wall_nanos(),
                device: DeviceId([9; 16]),
            },
            body: Some(BookmarkBody {
                recording: Recording {
                    mbid: None,
                    title: title.into(),
                    artist: "Sölvi".into(),
                    album: "Seabrook".into(),
                    length: Some(Duration::from_millis(length_ms)),
                },
                length: Duration::from_millis(length_ms),
                at: Duration::from_millis(at_ms),
                name: Some(name.into()),
            }),
        })
    }

    #[test]
    fn a_bookmark_from_the_desk_shows_on_a_song_as_long_and_waits_unseen_beside_one_that_is_not() {
        let folder = folder("bookmarks-arriving");
        let player = player(&folder);
        let luna = song(&player, "content://test/luna.flac", "Lúna", None);
        let mooring = song(&player, "content://test/mooring.flac", "Mooring", None);

        let documents = documents_of(&player, &folder);
        let mut ledger = ledger();

        ledger
            .arrived(
                &documents,
                &[
                    told_from_the_desk("Lúna", 305_600, 61_000, "Chorus"),
                    told_from_the_desk("Mooring", 307_400, 30_000, "Drop"),
                ],
            )
            .expect("arrived");

        let shown = places(&player, luna.id);
        let unseen = places(&player, mooring.id);

        let as_long = lasting(&player, "content://test/mooring-1.flac", "Mooring", 307_000);

        ledger.settle(&documents).expect("settled");

        let echoed = bookmarks_in(&told_by(&mut ledger, &documents));

        assert_eq!(shown, [(61_000, Some("Chorus".into()))]);
        assert!(unseen.is_empty());
        assert_eq!(places(&player, as_long.id), [(30_000, Some("Drop".into()))]);
        assert!(places(&player, mooring.id).is_empty());
        assert!(echoed.is_empty());

        let _ = fs::remove_dir_all(folder);
    }

    #[test]
    fn a_bookmark_kept_on_the_phone_is_told_with_its_songs_length_and_a_name_given_elsewhere_reaches_it()
     {
        let folder = folder("bookmarks-told");
        let player = player(&folder);
        let luna = song(&player, "content://test/luna.flac", "Lúna", None);

        let documents = documents_of(&player, &folder);
        let mut ledger = ledger();

        told_by(&mut ledger, &documents);

        let before = documents.revision();
        let kept = player
            .add_bookmark(luna.id, 12_000)
            .expect("kept")
            .expect("a bookmark");
        let moved = documents.revision() != before;

        let told = bookmarks_in(&told_by(&mut ledger, &documents));
        let body = told[0].body.clone().expect("a place");

        let renamed_elsewhere = BookmarkNote {
            key: told[0].key,
            stamp: Stamp {
                nanos: told[0].stamp.nanos + 1,
                device: DeviceId([9; 16]),
            },
            body: Some(BookmarkBody {
                name: Some("Hook".into()),
                ..body.clone()
            }),
        };

        ledger
            .arrived(&documents, &[Change::Bookmark(renamed_elsewhere)])
            .expect("arrived");

        let renamed = places(&player, luna.id);

        player.forget_bookmark(kept.id).expect("forgotten");

        let forgotten = bookmarks_in(&told_by(&mut ledger, &documents));

        assert!(moved);
        assert_eq!(told.len(), 1);
        assert_eq!(body.recording.title, "Lúna");
        assert_eq!(body.length, Duration::from_millis(305_000));
        assert_eq!(body.at, Duration::from_millis(12_000));
        assert_eq!(body.name, None);
        assert_eq!(renamed, [(12_000, Some("Hook".into()))]);
        assert_eq!(forgotten.len(), 1);
        assert_eq!(forgotten[0].key, told[0].key);
        assert_eq!(forgotten[0].body, None);

        let _ = fs::remove_dir_all(folder);
    }

    #[test]
    fn a_bookmark_kept_on_one_phone_reaches_another_and_leaves_with_a_deleted_song_unforgotten() {
        let here = folder("bookmarks-here");
        let there = folder("bookmarks-there");

        let (keeping, taking) = (player(&here), player(&there));
        let kept_in = song(&keeping, "content://test/luna.flac", "Lúna", None);
        let taken_in = song(&taking, "content://test/luna.flac", "Lúna", None);

        let (keeping_documents, taking_documents) =
            (documents_of(&keeping, &here), documents_of(&taking, &there));
        let (mut keeping_ledger, mut taking_ledger) = (ledger(), ledger());

        keeping
            .add_bookmark(kept_in.id, 90_000)
            .expect("kept")
            .expect("a bookmark");

        let told = told_by(&mut keeping_ledger, &keeping_documents);

        taking_ledger
            .arrived(&taking_documents, &told)
            .expect("arrived");

        let landed = places(&taking, taken_in.id);

        taking
            .catalog
            .0
            .lock()
            .execute(
                "DELETE FROM documents WHERE id = ?1",
                [taken_in.id.cast_signed()],
            )
            .expect("the song deleted");

        let after_the_deletion = bookmarks_in(&told_by(&mut taking_ledger, &taking_documents));
        let back = song(&taking, "content://test/luna-again.flac", "Lúna", None);

        taking_ledger.settle(&taking_documents).expect("settled");

        assert_eq!(landed, [(90_000, None)]);
        assert!(after_the_deletion.is_empty());
        assert_eq!(places(&taking, back.id), [(90_000, None)]);
        assert_eq!(places(&keeping, kept_in.id), [(90_000, None)]);

        let _ = fs::remove_dir_all(here);
        let _ = fs::remove_dir_all(there);
    }
}
