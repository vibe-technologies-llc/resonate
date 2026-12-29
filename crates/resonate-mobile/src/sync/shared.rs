use resonate_core::Recording;
use resonate_sync::{
    LocalPlaylistId, Refused,
    shared::{LocalShared, SharedCatalog},
};
use rusqlite::{Connection, OptionalExtension, params};

use super::{DocumentCatalog, a_free_name, entries_of, unavailable};
use crate::playlists;

fn flagged(connection: &Connection, at: LocalPlaylistId) -> rusqlite::Result<bool> {
    connection.query_row(
        "SELECT EXISTS(SELECT 1 FROM playlist_shares WHERE playlist = ?1 AND created = ?2)",
        params![at.id, at.created],
        |row| row.get(0),
    )
}

fn local_at(connection: &Connection, at: LocalPlaylistId) -> rusqlite::Result<Option<LocalShared>> {
    let name = connection
        .query_row(
            "SELECT name FROM playlists WHERE id = ?1 AND created = ?2",
            params![at.id, at.created],
            |row| row.get::<_, String>(0),
        )
        .optional()?;

    name.map(|name| {
        Ok(LocalShared {
            at,
            name,
            entries: entries_of(connection, at.id)?,
        })
    })
    .transpose()
}

fn shared_at(
    connection: &Connection,
    at: LocalPlaylistId,
) -> rusqlite::Result<Option<LocalShared>> {
    if !flagged(connection, at)? {
        return Ok(None);
    }

    local_at(connection, at)
}

pub(super) fn hides(connection: &Connection, at: LocalPlaylistId) -> rusqlite::Result<bool> {
    flagged(connection, at)
}

impl SharedCatalog for DocumentCatalog {
    fn shared_read(&self, at: LocalPlaylistId) -> Result<Option<LocalShared>, Refused> {
        shared_at(&self.catalog.0.lock(), at).map_err(unavailable)
    }

    fn shared_write(
        &self,
        at: Option<LocalPlaylistId>,
        name: &str,
        entries: &[Recording],
        editable: bool,
        read: Option<&LocalShared>,
    ) -> Result<LocalShared, Refused> {
        let mut connection = self.catalog.0.lock();

        let transaction = connection.transaction().map_err(unavailable)?;

        if let Some(read) = read
            && shared_at(&transaction, read.at)
                .map_err(unavailable)?
                .as_ref()
                != Some(read)
        {
            return Err(Refused::Overtaken);
        }

        let mut rows = Vec::with_capacity(entries.len());

        for entry in entries {
            rows.extend(self.resolved_in(&transaction, entry)?);
        }

        let held = match at {
            Some(at) => transaction
                .query_row(
                    "SELECT id FROM playlists WHERE id = ?1 AND created = ?2",
                    params![at.id, at.created],
                    |row| row.get::<_, i64>(0),
                )
                .optional()
                .map_err(unavailable)?,
            None => None,
        };
        let id = match held {
            Some(id) => id,

            None => {
                let named = a_free_name(&transaction, name, None).map_err(unavailable)?;

                transaction
                    .execute(
                        "INSERT INTO playlists(name, folded, created) VALUES (?1, ?2, ?3)",
                        params![named, playlists::folded(&named), playlists::created_now()],
                    )
                    .map_err(unavailable)?;
                transaction.last_insert_rowid()
            }
        };
        let named = a_free_name(&transaction, name, Some(id)).map_err(unavailable)?;

        transaction
            .execute(
                "UPDATE playlists SET name = ?2, folded = ?3, revision = revision + 1 WHERE id = ?1",
                params![id, named, playlists::folded(&named)],
            )
            .map_err(unavailable)?;
        playlists::replace_rows(&transaction, id as u64, &rows).map_err(|error| {
            tracing::warn!(%error, "a shared playlist could not be written");
            Refused::Unavailable
        })?;

        let created: i64 = transaction
            .query_row("SELECT created FROM playlists WHERE id = ?1", [id], |row| {
                row.get(0)
            })
            .map_err(unavailable)?;

        transaction
            .execute(
                "INSERT INTO playlist_shares(playlist, created, editable) VALUES (?1, ?2, ?3)
                 ON CONFLICT(playlist) DO UPDATE SET created = ?2, editable = ?3",
                params![id, created, editable],
            )
            .map_err(unavailable)?;

        let at = LocalPlaylistId { id, created };
        let written = local_at(&transaction, at)
            .map_err(unavailable)?
            .ok_or(Refused::Unavailable)?;

        transaction.commit().map_err(unavailable)?;
        self.arrived();

        Ok(written)
    }

    fn shared_flag(
        &self,
        at: LocalPlaylistId,
        editable: bool,
    ) -> Result<Option<LocalShared>, Refused> {
        let connection = self.catalog.0.lock();
        let Some(local) = local_at(&connection, at).map_err(unavailable)? else {
            return Ok(None);
        };

        connection
            .execute(
                "INSERT INTO playlist_shares(playlist, created, editable) VALUES (?1, ?2, ?3)
                 ON CONFLICT(playlist) DO UPDATE SET created = ?2, editable = ?3",
                params![at.id, at.created, editable],
            )
            .map_err(unavailable)?;

        Ok(Some(local))
    }

    fn shared_unflag(&self, at: LocalPlaylistId) -> Result<(), Refused> {
        self.catalog
            .0
            .lock()
            .execute(
                "DELETE FROM playlist_shares WHERE playlist = ?1 AND created = ?2",
                params![at.id, at.created],
            )
            .map_err(unavailable)?;

        Ok(())
    }

    fn shared_held_as(&self, recording: &Recording) -> Result<Option<Recording>, Refused> {
        let connection = self.catalog.0.lock();
        let Some(id) = self.resolved_in(&connection, recording)? else {
            return Ok(None);
        };

        connection
            .query_row(
                &format!(
                    "SELECT {} FROM documents d WHERE d.id = ?1",
                    super::RECORDING_COLUMNS
                ),
                [id as i64],
                |row| super::recording_at(row, 0),
            )
            .optional()
            .map_err(unavailable)
    }

    fn shared_revision(&self) -> u64 {
        self.catalog.playlists_revision()
    }
}

#[cfg(test)]
mod tests {
    use resonate_sync::{Catalog, shared::SharedCatalog};

    use super::*;
    use crate::{
        Error, MobilePlayer,
        sync::tests::{documents_of, folder, player, song},
    };

    #[test]
    fn a_list_sharing_leaves_the_personal_view_and_says_it_was_hidden_not_deleted() {
        let there = folder("shared-hides");
        let phone = player(&there);
        let song = song(&phone, "content://test/one.flac", "One", None);
        let id = phone
            .create_playlist("Road Trip".to_owned())
            .expect("a list");

        phone
            .add_to_playlist(id, vec![song.id])
            .expect("a song on it");

        let documents = documents_of(&phone, &there);
        let at = phone.synced_playlist(id).expect("its identity");

        assert_eq!(documents.playlists().expect("listed").len(), 1);
        assert!(!documents.hides_as_shared(at).expect("asked"));

        let local = documents
            .shared_flag(at, true)
            .expect("flagged")
            .expect("the list is there");

        assert_eq!(local.entries.len(), 1, "sharing keeps every song");
        assert!(documents.playlists().expect("listed").is_empty());
        assert!(documents.hides_as_shared(at).expect("asked"));
        assert_eq!(
            phone.playlists().expect("shown").len(),
            1,
            "it is still shown"
        );

        documents.shared_unflag(at).expect("unflagged");

        assert_eq!(documents.playlists().expect("listed").len(), 1);
    }

    #[test]
    fn a_shared_list_is_listed_as_shared_whether_or_not_the_service_runs_and_a_personal_one_is_not()
    {
        let there = folder("shared-listed");
        let phone = player(&there);
        let song = song(&phone, "content://test/three.flac", "Three", None);
        let shared = phone.create_playlist("Shared".to_owned()).expect("a list");
        let followed = phone
            .create_playlist("Followed".to_owned())
            .expect("a list");
        let personal = phone
            .create_playlist("Personal".to_owned())
            .expect("a list");

        for id in [shared, followed, personal] {
            phone.add_to_playlist(id, vec![song.id]).expect("a song");
        }

        let documents = documents_of(&phone, &there);

        documents
            .shared_flag(phone.synced_playlist(shared).expect("identity"), true)
            .expect("flagged");
        documents
            .shared_flag(phone.synced_playlist(followed).expect("identity"), false)
            .expect("flagged");

        let listed = phone.playlists().expect("listed");
        let flags = |id| {
            listed
                .iter()
                .find(|playlist| playlist.id == id)
                .map(|playlist| (playlist.shared, playlist.followed))
        };

        assert!(phone.shared_playlists().is_empty());
        assert_eq!(flags(shared), Some((true, false)));
        assert_eq!(flags(followed), Some((true, true)));
        assert_eq!(flags(personal), Some((false, false)));
    }

    #[test]
    fn a_followed_list_refuses_every_edit_and_an_edited_one_takes_them() {
        let there = folder("shared-follow");
        let phone = player(&there);
        let song = song(&phone, "content://test/two.flac", "Two", None);
        let id = phone
            .create_playlist("Followed".to_owned())
            .expect("a list");

        phone
            .add_to_playlist(id, vec![song.id])
            .expect("a song on it");

        let documents = documents_of(&phone, &there);
        let at = phone.synced_playlist(id).expect("its identity");

        documents.shared_flag(at, false).expect("flagged");

        assert!(matches!(
            phone.add_to_playlist(id, vec![song.id]),
            Err(Error::PlaylistFollowed)
        ));

        documents.shared_flag(at, true).expect("made editable");

        assert!(phone.add_to_playlist(id, vec![song.id]).is_ok());
    }

    #[test]
    fn a_followed_list_is_told_from_the_others_with_sync_off() {
        let there = folder("shared-followed-listed");
        let phone = player(&there);
        let song = song(&phone, "content://test/four.flac", "Four", None);
        let followed = phone
            .create_playlist("Followed".to_owned())
            .expect("a list");
        let own = phone.create_playlist("Own".to_owned()).expect("a list");

        phone
            .add_to_playlist(followed, vec![song.id])
            .expect("a song on it");

        let documents = documents_of(&phone, &there);
        let at = phone.synced_playlist(followed).expect("its identity");

        documents.shared_flag(at, false).expect("flagged");

        let listed = phone.playlists().expect("listed");
        let followed_ids: Vec<u64> = listed
            .iter()
            .filter(|list| list.followed)
            .map(|list| list.id)
            .collect();

        assert_eq!(followed_ids, vec![followed]);
        assert!(listed.iter().any(|list| list.id == own && !list.followed));

        documents.shared_flag(at, true).expect("made editable");

        assert!(
            phone
                .playlists()
                .expect("listed")
                .iter()
                .all(|list| !list.followed)
        );
    }

    #[test]
    fn a_shared_list_written_here_is_flagged_as_it_is_made_and_keeps_only_what_is_held() {
        let there = folder("shared-write");
        let phone = player(&there);
        let held = song(&phone, "content://test/three.flac", "Three", None);

        let documents = documents_of(&phone, &there);
        let recording = documents
            .shared_held_as(&Recording {
                mbid: None,
                title: held.title.clone(),
                artist: held.artist.clone(),
                album: held.album.clone(),
                length: None,
            })
            .expect("asked")
            .expect("held");
        let absent = Recording {
            mbid: None,
            title: "Nobody here has this".to_owned(),
            artist: "Nobody".to_owned(),
            album: String::new(),
            length: None,
        };

        let written = documents
            .shared_write(None, "From a friend", &[recording, absent], false, None)
            .expect("written");

        assert_eq!(written.entries.len(), 1);
        assert!(documents.hides_as_shared(written.at).expect("asked"));
        assert!(documents.playlists().expect("listed").is_empty());
    }

    #[test]
    fn a_shared_list_changed_or_deleted_since_it_was_read_is_not_written_over() {
        let there = folder("shared-overtaken");
        let phone = player(&there);

        let documents = documents_of(&phone, &there);
        let read = documents
            .shared_write(None, "Mix", &[], true, None)
            .expect("written");
        let id = read.at.id as u64;
        let revision_of = |phone: &MobilePlayer| phone.playlists().expect("listed")[0].revision;

        phone
            .rename_playlist(id, revision_of(&phone), "Renamed here".to_owned())
            .expect("renamed");

        let over_a_rename =
            documents.shared_write(Some(read.at), "From a friend", &[], true, Some(&read));
        let renamed = documents
            .shared_read(read.at)
            .expect("asked")
            .expect("still shared");

        assert_eq!(over_a_rename, Err(Refused::Overtaken));
        assert_eq!(renamed.name, "Renamed here");

        phone
            .delete_playlist(id, revision_of(&phone))
            .expect("deleted");

        let over_a_deletion =
            documents.shared_write(Some(read.at), "From a friend", &[], true, Some(&renamed));

        assert_eq!(over_a_deletion, Err(Refused::Overtaken));
        assert_eq!(documents.shared_read(read.at), Ok(None));
    }
}
