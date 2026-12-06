use resonate_library::{Direction, SavedQuery, SortOrder};
use rusqlite::{Connection, OptionalExtension, params};

use crate::{Error, MobilePlayer, Result, StoreOp, playlist_files::NAMES_TRIED};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, uniffi::Enum)]
pub enum SearchOrder {
    #[default]
    Relevance,
    Album,
    Title,
    Artist,
    Added,
    Duration,
    Plays,
    Played,
    Favourites,
    PlaysThisMonth,
    Format,
    InTune,
}

impl From<SearchOrder> for SortOrder {
    fn from(order: SearchOrder) -> Self {
        match order {
            SearchOrder::Relevance => Self::Relevance,
            SearchOrder::Album => Self::AlbumThenTrack,
            SearchOrder::Title => Self::Title,
            SearchOrder::Artist => Self::Artist,
            SearchOrder::Added => Self::DateAdded,
            SearchOrder::Duration => Self::Duration,
            SearchOrder::Plays => Self::Plays,
            SearchOrder::Played => Self::Played,
            SearchOrder::Favourites => Self::Favourited,
            SearchOrder::PlaysThisMonth => Self::PlaysThisMonth,
            SearchOrder::Format => Self::Format,
            SearchOrder::InTune => Self::InTune,
        }
    }
}

impl From<SortOrder> for SearchOrder {
    fn from(sort: SortOrder) -> Self {
        match sort {
            SortOrder::Relevance | SortOrder::Later(_) => Self::Relevance,
            SortOrder::AlbumThenTrack | SortOrder::Album => Self::Album,
            SortOrder::Title => Self::Title,
            SortOrder::Artist => Self::Artist,
            SortOrder::DateAdded => Self::Added,
            SortOrder::Duration => Self::Duration,
            SortOrder::Plays => Self::Plays,
            SortOrder::Played => Self::Played,
            SortOrder::Favourited => Self::Favourites,
            SortOrder::PlaysThisMonth => Self::PlaysThisMonth,
            SortOrder::Format => Self::Format,
            SortOrder::InTune => Self::InTune,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, uniffi::Record)]
pub struct SavedSearch {
    pub text: String,
    pub order: SearchOrder,
    pub descending: bool,
    pub rows: Option<u32>,
    #[uniffi(default = None)]
    pub kept_order: Option<u8>,
}

impl SavedSearch {
    pub(crate) fn query(&self) -> SavedQuery {
        let text = self.text.trim();

        SavedQuery {
            text: (!text.is_empty()).then(|| text.to_owned()),
            sort: self
                .kept_order
                .map_or_else(|| self.order.into(), SortOrder::coded),
            reading: if self.descending {
                Direction::Descending
            } else {
                Direction::Ascending
            },
            limit: self.rows.filter(|rows| *rows > 0).map(|rows| rows as usize),
        }
    }

    pub(crate) fn of(query: &SavedQuery) -> Self {
        Self {
            text: query.text.clone().unwrap_or_default(),
            order: query.sort.into(),
            descending: query.reading == Direction::Descending,
            rows: query
                .limit
                .map(|rows| u32::try_from(rows).unwrap_or(u32::MAX)),
            kept_order: matches!(query.sort, SortOrder::Later(_) | SortOrder::Album)
                .then(|| query.sort.code()),
        }
    }
}

#[uniffi::export]
pub fn search_order_reads_descending(order: SearchOrder) -> bool {
    SortOrder::from(order).reads() == Direction::Descending
}

#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct KeptSearch {
    pub id: u64,
    pub name: String,
}

const THE_PLAYLIST_FILLING_FROM: &str = "SELECT q.playlist, p.name
       FROM playlist_queries q JOIN playlists p ON p.id = q.playlist
      WHERE q.text IS ?1 AND q.sort = ?2 AND q.reading = ?3 AND q.max_rows IS ?4
      ORDER BY q.playlist
      LIMIT 1";

#[uniffi::export]
impl MobilePlayer {
    pub fn save_search(&self, name: String, search: SavedSearch) -> Result<u64> {
        self.make_saved_search(name, &search.query())
    }

    pub fn playlist_filling_from(&self, search: SavedSearch) -> Result<Option<KeptSearch>> {
        let stored = StoredQuery::of(&search.query());

        self.catalog
            .0
            .lock()
            .query_row(
                THE_PLAYLIST_FILLING_FROM,
                params![stored.text, stored.sort, stored.reading, stored.rows],
                |row| {
                    Ok(KeptSearch {
                        id: row.get::<_, i64>(0)? as u64,
                        name: row.get(1)?,
                    })
                },
            )
            .optional()
            .map_err(|source| Error::store(StoreOp::Read, source))
    }

    pub fn keep_search_as_playlist(&self, name: String, search: SavedSearch) -> Result<KeptSearch> {
        if let Some(kept) = self.playlist_filling_from(search.clone())? {
            return Ok(kept);
        }

        let wanted = name.trim();
        let query = search.query();
        let mut attempt = 1;
        loop {
            let named = if attempt == 1 {
                wanted.to_owned()
            } else {
                format!("{wanted} ({attempt})")
            };
            match self.make_saved_search(named.clone(), &query) {
                Err(Error::DuplicatePlaylistName) if attempt < NAMES_TRIED => attempt += 1,
                made => return made.map(|id| KeptSearch { id, name: named }),
            }
        }
    }

    pub fn revise_search(
        &self,
        id: u64,
        revision: u64,
        name: String,
        search: SavedSearch,
    ) -> Result<()> {
        self.revise_saved_search(id, revision, name, &search.query())
    }
}

pub(crate) struct StoredQuery {
    pub(crate) text: Option<String>,
    pub(crate) sort: u8,
    pub(crate) reading: u8,
    pub(crate) rows: Option<u32>,
}

impl StoredQuery {
    pub(crate) fn of(query: &SavedQuery) -> Self {
        Self {
            text: query.text.clone(),
            sort: query.sort.code(),
            reading: query.reading.code(),
            rows: query
                .limit
                .map(|rows| u32::try_from(rows).unwrap_or(u32::MAX)),
        }
    }

    pub(crate) fn query(&self) -> Option<SavedQuery> {
        Some(SavedQuery {
            text: self.text.clone(),
            sort: SortOrder::coded(self.sort),
            reading: Direction::coded(self.reading)?,
            limit: self.rows.map(|rows| rows as usize),
        })
    }
}

pub(crate) fn stored_query(connection: &Connection, id: u64) -> Result<Option<StoredQuery>> {
    connection
        .query_row(
            "SELECT text, sort, reading, max_rows FROM playlist_queries WHERE playlist = ?1",
            [id as i64],
            |row| {
                Ok(StoredQuery {
                    text: row.get(0)?,
                    sort: row.get(1)?,
                    reading: row.get(2)?,
                    rows: row.get(3)?,
                })
            },
        )
        .optional()
        .map_err(|source| Error::store(StoreOp::Read, source))
}

pub(crate) fn saved_query(connection: &Connection, id: u64) -> Result<Option<SavedQuery>> {
    Ok(stored_query(connection, id)?.and_then(|stored| stored.query()))
}

pub(crate) fn is_a_saved_search(connection: &Connection, id: u64) -> Result<bool> {
    connection
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM playlist_queries WHERE playlist = ?1)",
            [id as i64],
            |row| row.get(0),
        )
        .map_err(|source| Error::store(StoreOp::Read, source))
}

pub(crate) fn refuse_a_saved_search(connection: &Connection, id: u64) -> Result<()> {
    if is_a_saved_search(connection, id)? {
        Err(Error::NotAList)
    } else {
        Ok(())
    }
}

pub(crate) fn write_stored_query(
    connection: &Connection,
    id: u64,
    stored: &StoredQuery,
) -> rusqlite::Result<()> {
    connection.execute(
        "INSERT INTO playlist_queries(playlist, text, sort, reading, max_rows) VALUES (?1, ?2, ?3, ?4, ?5)
         ON CONFLICT(playlist) DO UPDATE SET text = excluded.text, sort = excluded.sort, reading = excluded.reading, max_rows = excluded.max_rows",
        params![id as i64, stored.text, stored.sort, stored.reading, stored.rows],
    )?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        Track,
        playlists::{MusicPlaylist, tests::player},
    };

    fn song(player: &MobilePlayer, name: &str, genre: &str, favourite: bool) -> u64 {
        let track = player
            .catalog
            .upsert(Track {
                uri: format!("content://test/{name}.flac"),
                title: name.into(),
                artist: "Artist".into(),
                rate: 96_000,
                codec: "flac".into(),
                ..Track::default()
            })
            .expect("a song");

        player
            .catalog
            .0
            .lock()
            .execute(
                "UPDATE documents SET genre = ?2, favourite = ?3 WHERE id = ?1",
                rusqlite::params![track.id as i64, genre, favourite],
            )
            .expect("tags");
        track.id
    }

    fn titles(player: &MobilePlayer, id: u64) -> Vec<String> {
        player
            .playlist_tracks(id, 0, 100)
            .expect("its songs")
            .into_iter()
            .map(|track| track.title)
            .collect()
    }

    #[test]
    fn a_saved_search_answers_from_the_catalog_in_its_order_and_under_its_cap() {
        let player = player();

        song(&player, "Bravo", "Jazz", false);
        song(&player, "Alpha", "Jazz", true);
        song(&player, "Charlie", "Rock", false);
        song(&player, "Delta", "Jazz", false);

        let jazz = player
            .save_search(
                "Jazz".into(),
                SavedSearch {
                    text: "genre:jazz".into(),
                    order: SearchOrder::Title,
                    descending: true,
                    rows: Some(2),
                    kept_order: None,
                },
            )
            .expect("saved");
        let loved = player
            .save_search(
                "Loved first".into(),
                SavedSearch {
                    order: SearchOrder::Favourites,
                    descending: true,
                    ..SavedSearch::default()
                },
            )
            .expect("saved");

        assert_eq!(titles(&player, jazz), ["Delta", "Bravo"]);
        assert_eq!(titles(&player, loved)[0], "Alpha");
        assert_eq!(titles(&player, loved).len(), 4);

        let listed = player.playlists().expect("the playlists");
        let shown = listed
            .iter()
            .find(|playlist| playlist.id == jazz)
            .expect("the saved search");

        assert_eq!(shown.songs, 2);
        assert_eq!(
            shown.search.as_ref().map(|search| search.text.as_str()),
            Some("genre:jazz")
        );

        song(&player, "Echo", "Jazz", false);

        assert_eq!(titles(&player, jazz), ["Echo", "Delta"]);
    }

    #[test]
    fn a_saved_search_refuses_list_edits_and_is_renamed_deleted_and_restored_whole() {
        let player = player();
        let one = song(&player, "One", "Jazz", false);
        let id = player
            .save_search(
                "Jazz".into(),
                SavedSearch {
                    text: "genre:jazz".into(),
                    ..SavedSearch::default()
                },
            )
            .expect("saved");

        assert!(matches!(
            player.add_to_playlist(id, vec![one]),
            Err(Error::NotAList)
        ));
        assert!(matches!(
            player.remove_from_playlist(id, 0, 0),
            Err(Error::NotAList)
        ));
        assert!(matches!(
            player.create_playlist("JAZZ".into()),
            Err(Error::DuplicatePlaylistName)
        ));

        player
            .rename_playlist(id, 0, "Smooth".into())
            .expect("renamed");
        player.delete_playlist(id, 1).expect("deleted");

        assert!(player.playlists().expect("none").is_empty());
        assert!(player.undo_playlist().expect("restored"));

        let restored = player.playlists().expect("the playlists");

        assert_eq!(restored[0].name, "Smooth");
        assert_eq!(
            restored[0]
                .search
                .as_ref()
                .map(|search| search.text.as_str()),
            Some("genre:jazz")
        );
        assert_eq!(titles(&player, id), ["One"]);
    }

    #[test]
    fn every_order_reads_back_through_its_stored_codes() {
        for sort in SortOrder::ALL
            .into_iter()
            .filter(|sort| *sort != SortOrder::Album)
        {
            let order = SearchOrder::from(sort);
            let search = SavedSearch {
                text: "is:hires".into(),
                order,
                descending: search_order_reads_descending(order),
                rows: Some(25),
                kept_order: None,
            };
            let stored = StoredQuery::of(&search.query());

            assert_eq!(SortOrder::from(order), sort);
            assert_eq!(stored.query().as_ref().map(SavedSearch::of), Some(search));
        }
    }

    #[test]
    fn the_desktops_album_name_order_is_offered_as_album_order_and_kept_as_it_came() {
        let query = SavedQuery {
            text: Some("is:hires".into()),
            sort: SortOrder::Album,
            reading: Direction::Descending,
            limit: None,
        };
        let saved = SavedSearch::of(&query);

        assert_eq!(saved.order, SearchOrder::Album);
        assert_eq!(saved.kept_order, Some(SortOrder::Album.code()));
        assert_eq!(saved.query(), query);
    }

    #[test]
    fn an_order_a_later_build_added_is_read_as_relevance_and_kept_as_it_came() {
        const LATER: u8 = 200;

        let stored = StoredQuery {
            text: Some("is:hires".into()),
            sort: LATER,
            reading: 0,
            rows: None,
        };

        let query = stored.query().expect("a later order still reads");

        assert_eq!(query.sort.code(), LATER);
        assert_eq!(SavedSearch::of(&query).order, SearchOrder::Relevance);
        assert_eq!(SavedSearch::of(&query).kept_order, Some(LATER));
        assert_eq!(StoredQuery::of(&query).sort, LATER);
        assert!(
            StoredQuery {
                reading: LATER,
                ..stored
            }
            .query()
            .is_none()
        );
    }

    fn stored_sort(player: &MobilePlayer, id: u64) -> u8 {
        let connection = player.catalog.0.lock();

        stored_query(&connection, id)
            .expect("read")
            .expect("a saved search")
            .sort
    }

    #[test]
    fn a_later_order_survives_a_revision_in_which_the_listener_chose_no_other() {
        const LATER: u8 = 200;

        let player = player();

        let id = player
            .save_search(
                "Later".into(),
                SavedSearch {
                    text: "genre:jazz".into(),
                    kept_order: Some(LATER),
                    ..SavedSearch::default()
                },
            )
            .expect("saved");
        let read = listed(&player, id).search.expect("a saved search");

        assert_eq!(read.kept_order, Some(LATER));
        assert_eq!(stored_sort(&player, id), LATER);

        player
            .revise_search(
                id,
                listed(&player, id).revision,
                "Later, retitled".into(),
                SavedSearch {
                    text: "genre:rock".into(),
                    rows: Some(5),
                    ..read
                },
            )
            .expect("revised");

        let revised = listed(&player, id);

        assert_eq!(stored_sort(&player, id), LATER);
        assert_eq!(
            revised.search.map(|search| search.kept_order),
            Some(Some(LATER))
        );
    }

    #[test]
    fn an_order_the_listener_chooses_replaces_a_later_one() {
        const LATER: u8 = 200;

        let player = player();

        let id = player
            .save_search(
                "Later".into(),
                SavedSearch {
                    kept_order: Some(LATER),
                    ..SavedSearch::default()
                },
            )
            .expect("saved");

        player
            .revise_search(
                id,
                listed(&player, id).revision,
                "Later".into(),
                SavedSearch {
                    order: SearchOrder::Relevance,
                    kept_order: None,
                    ..SavedSearch::default()
                },
            )
            .expect("revised");

        assert_eq!(stored_sort(&player, id), SortOrder::Relevance.code());
        assert_eq!(
            listed(&player, id).search.map(|search| search.kept_order),
            Some(None)
        );

        player
            .revise_search(
                id,
                listed(&player, id).revision,
                "Later".into(),
                SavedSearch {
                    order: SearchOrder::Title,
                    ..SavedSearch::default()
                },
            )
            .expect("revised");

        assert_eq!(stored_sort(&player, id), SortOrder::Title.code());
    }

    fn felt(player: &MobilePlayer, track: u64, key: &str, bpm: Option<f64>) {
        player
            .catalog
            .0
            .lock()
            .execute(
                "INSERT INTO studies (track, verdict, peak, rms, true_peak, clipped, felt_under, tempo, musical_key, key_confidence, energy)
                 VALUES (?1, 'genuine', 0.5, 0.1, 0.5, 0, 1, ?2, ?3, 0.5, 0.5)",
                rusqlite::params![
                    track as i64,
                    bpm,
                    resonate_core::MusicalKey::parse(key).map(resonate_core::MusicalKey::code)
                ],
            )
            .expect("a feel");
    }

    #[test]
    fn a_saved_search_in_tune_puts_the_same_key_first_then_its_neighbours_then_by_tempo() {
        let player = player();

        for (name, key, bpm) in [
            ("Apart", "F#", Some(124.0)),
            ("Beside far", "Em", Some(130.0)),
            ("Beside near", "C", Some(62.0)),
            ("Same", "Am", Some(150.0)),
            ("Same unheard", "Am", None),
        ] {
            let track = song(&player, name, "Jazz", false);

            felt(&player, track, key, bpm);
        }

        let in_tune = |text: &str, descending: bool| {
            let id = player
                .save_search(
                    format!("{text} {descending}"),
                    SavedSearch {
                        text: text.into(),
                        order: SearchOrder::InTune,
                        descending,
                        rows: None,
                        kept_order: None,
                    },
                )
                .expect("saved");
            titles(&player, id)
        };

        assert!(!search_order_reads_descending(SearchOrder::InTune));
        assert_eq!(
            in_tune("key:~8A or key:F# bpm:~124 or artist:artist", false),
            ["Same", "Same unheard", "Beside near", "Beside far", "Apart"]
        );
        assert_eq!(
            in_tune("key:~8A or key:F# bpm:~124 or artist:artist", true),
            ["Apart", "Beside far", "Beside near", "Same unheard", "Same"]
        );
    }

    fn listed(player: &MobilePlayer, id: u64) -> MusicPlaylist {
        player
            .playlists()
            .expect("the playlists")
            .into_iter()
            .find(|playlist| playlist.id == id)
            .expect("the playlist")
    }

    #[test]
    fn a_saved_search_is_revised_in_text_order_cap_and_name_as_one_undoable_step() {
        let player = player();

        song(&player, "Bravo", "Jazz", false);
        song(&player, "Alpha", "Jazz", false);
        song(&player, "Charlie", "Rock", false);

        let id = player
            .save_search(
                "Jazz".into(),
                SavedSearch {
                    text: "genre:jazz".into(),
                    order: SearchOrder::Title,
                    ..SavedSearch::default()
                },
            )
            .expect("saved");
        let before = listed(&player, id);
        let revised = SavedSearch {
            text: "genre:rock or genre:jazz".into(),
            order: SearchOrder::Title,
            descending: true,
            rows: Some(2),
            kept_order: None,
        };

        assert_eq!(titles(&player, id), ["Alpha", "Bravo"]);

        player
            .revise_search(id, before.revision, "Everything".into(), revised.clone())
            .expect("revised");

        let after = listed(&player, id);

        assert_eq!(after.name, "Everything");
        assert_eq!(after.search, Some(revised));
        assert_eq!(after.songs, 2);
        assert!(after.revision > before.revision);
        assert_eq!(titles(&player, id), ["Charlie", "Bravo"]);

        assert!(player.undo_playlist().expect("undone"));

        let undone = listed(&player, id);

        assert_eq!(undone.name, "Jazz");
        assert_eq!(undone.search, before.search);
        assert_eq!(titles(&player, id), ["Alpha", "Bravo"]);
    }

    #[test]
    fn a_revision_of_a_stale_a_taken_or_a_list_playlist_is_refused_and_changes_nothing() {
        let player = player();
        let one = song(&player, "One", "Jazz", false);
        let jazz = player
            .save_search(
                "Jazz".into(),
                SavedSearch {
                    text: "genre:jazz".into(),
                    ..SavedSearch::default()
                },
            )
            .expect("saved");
        let rock = player
            .save_search(
                "Rock".into(),
                SavedSearch {
                    text: "genre:rock".into(),
                    ..SavedSearch::default()
                },
            )
            .expect("saved");
        let list = player.create_playlist("Mix".into()).expect("a list");

        player.add_to_playlist(list, vec![one]).expect("added");

        let revision = listed(&player, jazz).revision;
        let search = SavedSearch {
            text: "genre:blues".into(),
            ..SavedSearch::default()
        };

        assert!(matches!(
            player.revise_search(jazz, revision + 1, "Jazz".into(), search.clone()),
            Err(Error::PlaylistChanged)
        ));
        assert!(matches!(
            player.revise_search(jazz, revision, "rock".into(), search.clone()),
            Err(Error::DuplicatePlaylistName)
        ));
        assert!(matches!(
            player.revise_search(jazz, revision, "  ".into(), search.clone()),
            Err(Error::InvalidPlaylistName)
        ));
        assert!(matches!(
            player.revise_search(list, listed(&player, list).revision, "Mix".into(), search),
            Err(Error::NotASavedSearch)
        ));

        let held = listed(&player, jazz);

        assert_eq!(held.revision, revision);
        assert_eq!(
            held.search.map(|search| search.text),
            Some("genre:jazz".into())
        );
        assert_eq!(listed(&player, rock).name, "Rock");
        assert_eq!(titles(&player, list), ["One"]);
    }

    #[test]
    fn a_list_kept_fills_itself_under_a_free_name_and_is_kept_once() {
        let player = player();

        song(&player, "One", "Jazz", false);

        let jazz = SavedSearch {
            text: "genre:jazz".into(),
            ..SavedSearch::default()
        };
        let rock = SavedSearch {
            text: "genre:rock".into(),
            ..SavedSearch::default()
        };

        player.create_playlist("Genres".into()).expect("a list");

        let nothing_yet = player.playlist_filling_from(jazz.clone()).expect("asked");
        let kept = player
            .keep_search_as_playlist("genres".into(), jazz.clone())
            .expect("kept");
        let again = player
            .keep_search_as_playlist("Genres".into(), jazz.clone())
            .expect("kept again");
        let other = player
            .keep_search_as_playlist("Genres".into(), rock.clone())
            .expect("another kept");

        assert_eq!(nothing_yet, None);
        assert_eq!(kept.name, "genres (2)");
        assert_eq!(again, kept);
        assert_eq!(other.name, "Genres (3)");
        assert_ne!(other.id, kept.id);
        assert_eq!(
            player.playlist_filling_from(jazz).expect("asked"),
            Some(kept.clone())
        );
        assert_eq!(titles(&player, kept.id), ["One"]);
        assert_eq!(player.playlists().expect("the playlists").len(), 3);
    }

    #[test]
    fn a_cap_of_none_or_zero_asks_every_row() {
        let player = player();

        song(&player, "One", "Jazz", false);
        song(&player, "Two", "Jazz", false);

        let id = player
            .save_search(
                "Jazz".into(),
                SavedSearch {
                    text: "genre:jazz".into(),
                    rows: Some(1),
                    kept_order: None,
                    ..SavedSearch::default()
                },
            )
            .expect("saved");

        assert_eq!(titles(&player, id).len(), 1);

        player
            .revise_search(
                id,
                listed(&player, id).revision,
                "Jazz".into(),
                SavedSearch {
                    text: "genre:jazz".into(),
                    rows: Some(0),
                    kept_order: None,
                    ..SavedSearch::default()
                },
            )
            .expect("revised");

        assert_eq!(titles(&player, id).len(), 2);
        assert_eq!(
            listed(&player, id).search.and_then(|search| search.rows),
            None
        );
    }
}
