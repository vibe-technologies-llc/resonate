use std::time::{SystemTime, UNIX_EPOCH};

use resonate_library::SavedQuery;
use rusqlite::{Connection, OptionalExtension, params};
use unicode_normalization::UnicodeNormalization;

use crate::{
    Error, MobilePlayer, Result, StoreOp, Track,
    catalog::read,
    playlist_links::{PlaylistLinkInfo, info_of},
    saved_searches::{
        SavedSearch, StoredQuery, is_a_saved_search, refuse_a_saved_search, saved_query,
        stored_query, write_stored_query,
    },
};

const COVERS_AT_MOST: i64 = 4;

const THE_COVERS_OF_A_PLAYLIST: &str = "SELECT d.id, min(r.position) AS first
      FROM playlist_rows r JOIN documents d ON d.id = r.track
      WHERE r.playlist = ?1 AND d.missing = 0 AND d.art_revision > 0
      GROUP BY d.album_key
      ORDER BY first
      LIMIT ?2";

#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct MusicPlaylist {
    pub id: u64,
    pub name: String,
    pub songs: u64,
    pub revision: u64,
    #[uniffi(default = [])]
    pub covers: Vec<u64>,
    #[uniffi(default = None)]
    pub search: Option<SavedSearch>,
    #[uniffi(default = None)]
    pub link: Option<PlaylistLinkInfo>,
    #[uniffi(default = false)]
    pub followed: bool,
    #[uniffi(default = false)]
    pub shared: bool,
}

#[derive(Clone)]
struct SavedPlaylist {
    name: String,
    revision: u64,
    created: i64,
    rows: Vec<u64>,
    query: Option<SavedQuery>,
}

pub(crate) struct PlaylistUndo {
    id: u64,
    before: Option<SavedPlaylist>,
    after: Option<u64>,
}

#[uniffi::export]
impl MobilePlayer {
    pub fn playlists(&self) -> Result<Vec<MusicPlaylist>> {
        let listed = {
            let connection = self.catalog.0.lock();
            let mut query = connection.prepare("SELECT id, name, (SELECT count(*) FROM playlist_rows r JOIN documents d ON d.id = r.track WHERE r.playlist = p.id AND d.missing = 0), revision FROM playlists p ORDER BY folded, id").map_err(read_error)?;
            let mut covers = connection
                .prepare(THE_COVERS_OF_A_PLAYLIST)
                .map_err(read_error)?;

            let rows = query
                .query_map([], |row| {
                    let id = row.get::<_, i64>(0)?;
                    Ok(MusicPlaylist {
                        id: id as u64,
                        name: row.get(1)?,
                        songs: row.get::<_, i64>(2)? as u64,
                        revision: row.get::<_, i64>(3)? as u64,
                        covers: covers
                            .query_map(params![id, COVERS_AT_MOST], |cover| {
                                Ok(cover.get::<_, i64>(0)? as u64)
                            })?
                            .collect::<rusqlite::Result<Vec<_>>>()?,
                        search: None,
                        link: None,
                        followed: false,
                        shared: false,
                    })
                })
                .map_err(read_error)?
                .collect::<rusqlite::Result<Vec<_>>>()
                .map_err(read_error)?;
            rows.into_iter()
                .map(|mut playlist| {
                    let query = saved_query(&connection, playlist.id)?;

                    playlist.link = info_of(&connection, playlist.id);
                    playlist.followed = is_followed(&connection, playlist.id)?;
                    playlist.shared = is_shared(&connection, playlist.id)?;
                    Ok((playlist, query))
                })
                .collect::<Result<Vec<_>>>()?
        };

        listed
            .into_iter()
            .map(|(mut playlist, query)| {
                if let Some(query) = query {
                    let measured = self.services.searching.measured(&self.catalog, &query)?;

                    playlist.songs = measured.songs;
                    playlist.covers = measured.covers;
                    playlist.search = Some(SavedSearch::of(&query));
                }
                Ok(playlist)
            })
            .collect()
    }

    pub fn playlist_tracks(&self, id: u64, offset: u32, limit: u32) -> Result<Vec<Track>> {
        let query = saved_query(&self.catalog.0.lock(), id)?;

        if let Some(query) = query {
            return self.services.searching.saved_page(
                &self.catalog,
                &query,
                offset as usize,
                limit.min(500) as usize,
            );
        }

        let connection = self.catalog.0.lock();
        let mut query = connection.prepare("SELECT d.*, p.position FROM playlist_rows p JOIN documents d ON d.id = p.track WHERE p.playlist = ?1 AND d.missing = 0 ORDER BY p.position LIMIT ?2 OFFSET ?3").map_err(read_error)?;
        query
            .query_map(params![id as i64, limit.min(500), offset], |row| {
                let mut track = read(row)?;

                track.queue_id = Some(row.get::<_, i64>("position")? as u64);
                Ok(track)
            })
            .map_err(read_error)?
            .collect::<rusqlite::Result<Vec<_>>>()
            .map_err(read_error)
    }

    pub fn create_playlist(&self, name: String) -> Result<u64> {
        self.make_playlist(name, Vec::new())
    }

    pub fn rename_playlist(&self, id: u64, revision: u64, name: String) -> Result<()> {
        let name = valid_name(&name)?;
        self.edit_playlist(id, Some(revision), |connection| {
            refuse_duplicate(connection, &name, id)?;
            connection
                .execute(
                    "UPDATE playlists SET name = ?2, folded = ?3 WHERE id = ?1",
                    params![id as i64, name, folded(&name)],
                )
                .map_err(write_error)?;
            Ok(())
        })
    }

    pub fn add_to_playlist(&self, id: u64, tracks: Vec<u64>) -> Result<()> {
        self.edit_playlist(id, None, |connection| {
            refuse_a_saved_search(connection, id)?;

            let first: i64 = connection
                .query_row(
                    "SELECT coalesce(max(position) + 1, 0) FROM playlist_rows WHERE playlist = ?1",
                    [id as i64],
                    |row| row.get(0),
                )
                .map_err(read_error)?;

            for (position, track) in tracks.iter().enumerate() {
                connection
                    .execute(
                        "INSERT INTO playlist_rows(playlist, position, track) VALUES (?1, ?2, ?3)",
                        params![id as i64, first + position as i64, *track as i64],
                    )
                    .map_err(write_error)?;
            }
            Ok(())
        })
    }

    pub fn remove_from_playlist(&self, id: u64, revision: u64, position: u32) -> Result<()> {
        self.edit_playlist(id, Some(revision), |connection| {
            refuse_a_saved_search(connection, id)?;

            let mut rows = playlist_rows(connection, id)?;

            let shown = shown_positions(connection, &rows)?;
            let Some(at) = shown.get(position as usize) else {
                return Err(Error::PlaylistChanged);
            };

            rows.remove(*at);
            replace_rows(connection, id, &rows)
        })
    }

    pub fn move_in_playlist(&self, id: u64, revision: u64, from: u32, to: u32) -> Result<()> {
        self.edit_playlist(id, Some(revision), |connection| {
            refuse_a_saved_search(connection, id)?;

            let mut rows = playlist_rows(connection, id)?;

            let shown = shown_positions(connection, &rows)?;
            let (Some(from), Some(to)) = (shown.get(from as usize), shown.get(to as usize)) else {
                return Err(Error::PlaylistChanged);
            };
            let row = rows.remove(*from);

            rows.insert(*to, row);
            replace_rows(connection, id, &rows)
        })
    }

    pub fn delete_playlist(&self, id: u64, revision: u64) -> Result<()> {
        let mut history = self.playlist_undo.lock();
        let mut connection = self.catalog.0.lock();

        let transaction = connection.transaction().map_err(write_error)?;
        let before = saved_playlist(&transaction, id)?.ok_or(Error::UnknownPlaylist)?;

        if before.revision != revision {
            return Err(Error::PlaylistChanged);
        }

        transaction
            .execute("DELETE FROM playlists WHERE id = ?1", [id as i64])
            .map_err(write_error)?;
        transaction.commit().map_err(write_error)?;
        remember_playlist(
            &mut history,
            PlaylistUndo {
                id,
                before: Some(before),
                after: None,
            },
        );
        Ok(())
    }

    pub fn undo_playlist(&self) -> Result<bool> {
        let mut history = self.playlist_undo.lock();

        let Some(step) = history.last() else {
            return Ok(false);
        };
        let mut connection = self.catalog.0.lock();

        let transaction = connection.transaction().map_err(write_error)?;
        let current = saved_playlist(&transaction, step.id)?;

        if current.as_ref().map(|playlist| playlist.revision) != step.after {
            history.pop();
            return Err(Error::PlaylistChanged);
        }

        match step.before.as_ref() {
            Some(before) => {
                refuse_duplicate(&transaction, &before.name, step.id)?;
                transaction.execute("INSERT INTO playlists(id, name, folded, revision, created) VALUES (?1, ?2, ?3, ?4, ?5) ON CONFLICT(id) DO UPDATE SET name = excluded.name, folded = excluded.folded, revision = excluded.revision, created = excluded.created", params![step.id as i64, before.name, folded(&before.name), before.revision as i64, before.created]).map_err(write_error)?;
                replace_rows(&transaction, step.id, &before.rows)?;
                restore_query(&transaction, step.id, before.query.as_ref())?;
            }

            None => {
                transaction
                    .execute("DELETE FROM playlists WHERE id = ?1", [step.id as i64])
                    .map_err(write_error)?;
            }
        }

        transaction.commit().map_err(write_error)?;
        history.pop();
        Ok(true)
    }
}

impl MobilePlayer {
    pub(crate) fn make_playlist(&self, name: String, tracks: Vec<u64>) -> Result<u64> {
        self.make(name, &tracks, None)
    }

    pub(crate) fn revise_saved_search(
        &self,
        id: u64,
        revision: u64,
        name: String,
        query: &SavedQuery,
    ) -> Result<()> {
        let name = valid_name(&name)?;
        self.edit_playlist(id, Some(revision), |connection| {
            if !is_a_saved_search(connection, id)? {
                return Err(Error::NotASavedSearch);
            }

            refuse_duplicate(connection, &name, id)?;
            connection
                .execute(
                    "UPDATE playlists SET name = ?2, folded = ?3 WHERE id = ?1",
                    params![id as i64, name, folded(&name)],
                )
                .map_err(write_error)?;
            restore_query(connection, id, Some(query))
        })
    }

    pub(crate) fn make_saved_search(&self, name: String, query: &SavedQuery) -> Result<u64> {
        self.make(name, &[], Some(query))
    }

    fn make(&self, name: String, tracks: &[u64], query: Option<&SavedQuery>) -> Result<u64> {
        let name = valid_name(&name)?;
        let mut history = self.playlist_undo.lock();
        let mut connection = self.catalog.0.lock();

        let transaction = connection.transaction().map_err(write_error)?;

        refuse_duplicate(&transaction, &name, 0)?;
        transaction
            .execute(
                "INSERT INTO playlists(name, folded, created) VALUES (?1, ?2, ?3)",
                params![name, folded(&name), created_now()],
            )
            .map_err(write_error)?;

        let id = transaction.last_insert_rowid() as u64;

        replace_rows(&transaction, id, tracks)?;
        restore_query(&transaction, id, query)?;
        transaction.commit().map_err(write_error)?;
        remember_playlist(
            &mut history,
            PlaylistUndo {
                id,
                before: None,
                after: Some(0),
            },
        );
        Ok(id)
    }

    pub(crate) fn edit_playlist(
        &self,
        id: u64,
        revision: Option<u64>,
        edit: impl FnOnce(&Connection) -> Result<()>,
    ) -> Result<()> {
        let mut history = self.playlist_undo.lock();
        let mut connection = self.catalog.0.lock();

        let transaction = connection.transaction().map_err(write_error)?;
        let before = saved_playlist(&transaction, id)?.ok_or(Error::UnknownPlaylist)?;

        if revision.is_some_and(|revision| revision != before.revision) {
            return Err(Error::PlaylistChanged);
        }

        if is_followed(&transaction, id)? {
            return Err(Error::PlaylistFollowed);
        }

        edit(&transaction)?;
        transaction
            .execute(
                "UPDATE playlists SET revision = revision + 1 WHERE id = ?1",
                [id as i64],
            )
            .map_err(write_error)?;
        transaction.commit().map_err(write_error)?;
        remember_playlist(
            &mut history,
            PlaylistUndo {
                id,
                after: Some(before.revision + 1),
                before: Some(before),
            },
        );
        Ok(())
    }
}

fn remember_playlist(history: &mut Vec<PlaylistUndo>, step: PlaylistUndo) {
    history.push(step);

    while history.len() > 1
        && (history.len() > 32
            || history
                .iter()
                .filter_map(|step| step.before.as_ref())
                .map(|saved| saved.rows.len())
                .sum::<usize>()
                > 50000)
    {
        history.remove(0);
    }
}

fn is_followed(connection: &Connection, id: u64) -> Result<bool> {
    connection
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM playlist_shares WHERE playlist = ?1 AND editable = 0)",
            [id as i64],
            |row| row.get(0),
        )
        .map_err(read_error)
}

fn is_shared(connection: &Connection, id: u64) -> Result<bool> {
    connection
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM playlist_shares WHERE playlist = ?1)",
            [id as i64],
            |row| row.get(0),
        )
        .map_err(read_error)
}

fn valid_name(name: &str) -> Result<String> {
    let name = name.trim();

    if name.is_empty() || name.len() > 255 {
        return Err(Error::InvalidPlaylistName);
    }
    Ok(name.nfc().collect())
}

pub(crate) fn created_now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .ok()
        .and_then(|since| i64::try_from(since.as_nanos()).ok())
        .unwrap_or_default()
}

pub(crate) fn folded(name: &str) -> String {
    name.to_lowercase().nfc().collect()
}

fn refuse_duplicate(connection: &Connection, name: &str, except: u64) -> Result<()> {
    let exists: bool = connection
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM playlists WHERE folded = ?1 AND id != ?2)",
            params![folded(name), except as i64],
            |row| row.get(0),
        )
        .map_err(read_error)?;
    if exists {
        Err(Error::DuplicatePlaylistName)
    } else {
        Ok(())
    }
}

fn saved_playlist(connection: &Connection, id: u64) -> Result<Option<SavedPlaylist>> {
    let row: Option<(String, i64, i64)> = connection
        .query_row(
            "SELECT name, revision, created FROM playlists WHERE id = ?1",
            [id as i64],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        )
        .optional()
        .map_err(read_error)?;
    row.map(|(name, revision, created)| {
        Ok(SavedPlaylist {
            name,
            revision: revision as u64,
            created,
            rows: playlist_rows(connection, id)?,
            query: stored_query(connection, id)?.and_then(|stored| stored.query()),
        })
    })
    .transpose()
}

fn shown_positions(connection: &Connection, rows: &[u64]) -> Result<Vec<usize>> {
    let mut query = connection
        .prepare("SELECT id FROM documents WHERE missing = 1")
        .map_err(read_error)?;

    let hidden = query
        .query_map([], |row| row.get::<_, i64>(0).map(|id| id as u64))
        .map_err(read_error)?
        .collect::<rusqlite::Result<std::collections::BTreeSet<_>>>()
        .map_err(read_error)?;
    Ok(rows
        .iter()
        .enumerate()
        .filter(|(_, track)| !hidden.contains(track))
        .map(|(at, _)| at)
        .collect())
}

fn playlist_rows(connection: &Connection, id: u64) -> Result<Vec<u64>> {
    let mut query = connection
        .prepare("SELECT track FROM playlist_rows WHERE playlist = ?1 ORDER BY position")
        .map_err(read_error)?;
    query
        .query_map([id as i64], |row| row.get::<_, i64>(0).map(|id| id as u64))
        .map_err(read_error)?
        .collect::<rusqlite::Result<Vec<_>>>()
        .map_err(read_error)
}

pub(crate) fn replace_rows(connection: &Connection, id: u64, rows: &[u64]) -> Result<()> {
    connection
        .execute("DELETE FROM playlist_rows WHERE playlist = ?1", [id as i64])
        .map_err(write_error)?;

    for (position, track) in rows.iter().enumerate() {
        connection
            .execute(
                "INSERT INTO playlist_rows(playlist, position, track) VALUES (?1, ?2, ?3)",
                params![id as i64, position as i64, *track as i64],
            )
            .map_err(write_error)?;
    }
    Ok(())
}

fn restore_query(connection: &Connection, id: u64, query: Option<&SavedQuery>) -> Result<()> {
    match query {
        Some(query) => {
            write_stored_query(connection, id, &StoredQuery::of(query)).map_err(write_error)
        }

        None => connection
            .execute(
                "DELETE FROM playlist_queries WHERE playlist = ?1",
                [id as i64],
            )
            .map(drop)
            .map_err(write_error),
    }
}

fn read_error(source: rusqlite::Error) -> Error {
    Error::store(StoreOp::Read, source)
}
fn write_error(source: rusqlite::Error) -> Error {
    Error::store(StoreOp::Write, source)
}

#[cfg(test)]
pub(crate) mod tests {
    use std::{env, path::Path, sync::Arc};

    use parking_lot::Mutex;
    use resonate_codec::Sources;

    use super::*;
    use crate::{PlaybackPreferences, catalog::Catalog, features::Services};

    pub(crate) fn player() -> MobilePlayer {
        MobilePlayer {
            playing: crate::zoning::Playing::closed(),
            catalog: Arc::new(Catalog::open(Path::new(":memory:")).expect("a catalog")),
            sources: Arc::new(Sources::local()),
            preferences: Mutex::new(PlaybackPreferences::default()),
            services: Services::default(),
            playlist_undo: Mutex::new(Vec::new()),
            downloads: crate::downloads::Downloads::default(),
            syncing: crate::sync::Syncing::under(env::temp_dir()),
            enriching: crate::enrichment::Enriching::default(),
            room: crate::room::Room::under(std::env::temp_dir()),
            tagging: crate::tagging::Tagging::under(std::env::temp_dir()),
            history_spool: crate::history::Spool::under(std::env::temp_dir()),
            served: Arc::new(crate::served::Served::default()),
            together: crate::together::Together::default(),
            rendering: crate::rendering::Rendering::default(),
            offered: crate::offering::Offered::untold(),
            releases: resonate_online::KeptRelease::in_folder(&std::env::temp_dir()),
        }
    }

    #[test]
    fn a_playlist_shows_up_to_four_covers_one_an_album_in_the_order_of_its_rows() {
        let player = player();
        let song = |name: &str, album: &str, art: Option<u8>| {
            let track = player
                .catalog
                .upsert(Track {
                    uri: format!("content://test/{name}.flac"),
                    title: name.into(),
                    album: album.into(),
                    artist: "Artist".into(),
                    ..Track::default()
                })
                .expect("a song");

            if let Some(art) = art {
                player
                    .catalog
                    .keep_artwork(track.id, &[art], "folder", false)
                    .expect("a cover");
            }
            track.id
        };
        let bare = song("bare", "Bare", None);
        let one = song("one", "One", Some(1));
        let one_again = song("one-again", "One", Some(1));
        let two = song("two", "Two", Some(2));
        let three = song("three", "Three", Some(3));
        let four = song("four", "Four", Some(4));
        let five = song("five", "Five", Some(5));
        let id = player.create_playlist("Mix".into()).expect("a list");
        let empty = player.create_playlist("Empty".into()).expect("a list");

        player
            .add_to_playlist(id, vec![bare, one, one_again, two, three, four, five])
            .expect("rows");

        let playlists = player.playlists().expect("the lists");
        let mix = playlists
            .iter()
            .find(|list| list.id == id)
            .expect("the mix");
        let nothing = playlists
            .iter()
            .find(|list| list.id == empty)
            .expect("the empty list");

        assert_eq!(mix.covers, vec![one, two, three, four]);
        assert!(nothing.covers.is_empty());
    }

    #[test]
    fn document_playlists_keep_duplicates_order_and_restore_one_edit_at_a_time() {
        let player = player();
        let track = player
            .catalog
            .upsert(Track {
                uri: "content://test/song.flac".into(),
                title: "Song".into(),
                ..Track::default()
            })
            .expect("a song");
        let id = player
            .create_playlist("Favourites".into())
            .expect("a new list");

        assert!(matches!(
            player.create_playlist("FAVOURITES".into()),
            Err(Error::DuplicatePlaylistName)
        ));

        player
            .add_to_playlist(id, vec![track.id, track.id])
            .expect("a deliberate repeat");

        assert_eq!(
            player.playlist_tracks(id, 0, 100).expect("the list").len(),
            2
        );

        player
            .remove_from_playlist(id, 1, 0)
            .expect("one row removed");

        assert!(matches!(
            player.remove_from_playlist(id, 1, 0),
            Err(Error::PlaylistChanged)
        ));
        assert!(player.undo_playlist().expect("undo a removal"));
        assert_eq!(
            player
                .playlist_tracks(id, 0, 100)
                .expect("the restored list")
                .len(),
            2
        );

        player
            .rename_playlist(id, 1, "Evening".into())
            .expect("a rename");
        player.delete_playlist(id, 2).expect("discard the list");

        assert!(player.playlists().expect("no lists").is_empty());
        assert!(player.undo_playlist().expect("restore the list"));
        assert_eq!(player.playlists().expect("the list")[0].name, "Evening");
        assert_eq!(
            player.playlist_tracks(id, 0, 100).expect("its rows").len(),
            2
        );
    }

    #[test]
    fn a_playlist_counts_only_the_songs_its_page_shows() {
        let player = player();
        let shown = player
            .catalog
            .upsert(Track {
                uri: "content://test/shown.flac".into(),
                ..Track::default()
            })
            .expect("a song");
        let hidden = player
            .catalog
            .upsert(Track {
                uri: "content://test/hidden.flac".into(),
                ..Track::default()
            })
            .expect("another song");
        let id = player.create_playlist("Mixed".into()).expect("a list");

        player
            .add_to_playlist(id, vec![shown.id, hidden.id, hidden.id])
            .expect("rows");

        assert_eq!(player.playlists().expect("the list")[0].songs, 3);

        player
            .catalog
            .mark_missing(&[hidden.id as i64], &[])
            .expect("hidden");

        assert_eq!(player.playlists().expect("the list")[0].songs, 1);
        assert_eq!(
            player.playlist_tracks(id, 0, 100).expect("its rows").len(),
            1
        );

        player
            .catalog
            .mark_missing(&[shown.id as i64], &[])
            .expect("hidden");

        assert_eq!(player.playlists().expect("the list")[0].songs, 0);
    }
}
