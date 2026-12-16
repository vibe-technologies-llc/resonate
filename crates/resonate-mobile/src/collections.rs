use std::{
    collections::BTreeSet,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use resonate_core::{Mbid, folded_letters};
use resonate_library::{
    AlbumLink, ArtistLink, FollowedLink, ListedSong, LookupOp, POLL_AGAIN_AFTER, PlaylistLink,
    REFUSALS_REMEMBERED_FOR, RETRY_WAITS, Reference, TRIES_BEFORE_GIVING_UP,
};
use rusqlite::{Connection, OptionalExtension as _, params};

use crate::{
    Error, MobilePlayer, Result, StoreOp,
    catalog::Catalog,
    downloads::{DownloadPhase, Tried},
    features::{Listing, SearchSong, distinct_takes, search_song},
    one_file::Spelled,
    online_tools::{SearchArtist, SearchRelease},
    replacing::held_losslessly,
    vanished::Absorbing,
    versions::wanted_as_a_version,
};

const WANTED_READ_AT_MOST: usize = 500;

const PLAYLIST_SONGS_READ_AT_MOST: usize = 500;
const ACCOUNT_SONGS_READ_AT_MOST: usize = 50_000;
const FOUND_BY_ITS_ISRC: &str = "SELECT id FROM documents WHERE isrc = ?1 AND missing = 0 AND (?2 IS NULL OR duration_ms IS NULL OR abs(duration_ms - ?2) <= 5000) ORDER BY id LIMIT 1";

#[derive(Clone, Debug, uniffi::Record)]
pub struct OnlineCollection {
    pub name: String,
    pub songs: Vec<SearchSong>,
    pub releases: Vec<SearchRelease>,
    pub artists: Vec<SearchArtist>,
}

#[derive(Clone, Debug, uniffi::Record)]
pub struct ImportedPlaylist {
    pub id: u64,
    pub matched: u32,
    pub missing: u32,
}

#[derive(Clone, Debug, uniffi::Record)]
pub struct WantedSong {
    pub id: u64,
    pub song: SearchSong,
    pub held: bool,
}

#[uniffi::export]
impl MobilePlayer {
    pub fn open_online_link(&self, text: String) -> Result<OnlineCollection> {
        self.require_online()?;

        let mut collection = OnlineCollection {
            name: String::new(),
            songs: Vec::new(),
            releases: Vec::new(),
            artists: Vec::new(),
        };

        match FollowedLink::read(&text) {
            Some(FollowedLink::Song(_)) => collection.songs = self.search_online(text)?,

            Some(FollowedLink::Album(AlbumLink::Release(id))) => {
                collection.songs = self.release_songs(id.to_string())?
            }

            Some(FollowedLink::Album(AlbumLink::Group(id))) => {
                collection.releases = self.online_releases(id.to_string())?
            }

            Some(FollowedLink::Album(link)) => {
                if let Some(names) = self
                    .services
                    .online
                    .album_linked(&link)
                    .map_err(follow_error)?
                {
                    for code in names.barcodes {
                        for release in self
                            .services
                            .online
                            .releases_by_barcode(&code)
                            .map_err(follow_error)?
                        {
                            if collection
                                .releases
                                .iter()
                                .all(|held| held.id != release.release.as_str())
                            {
                                collection.releases.push(SearchRelease {
                                    id: release.release.to_string(),
                                    title: release.title,
                                    date: String::new(),
                                    country: String::new(),
                                    songs: 0,
                                });
                            }
                        }
                    }
                }
            }

            Some(FollowedLink::Artist(ArtistLink::MusicBrainz(id))) => {
                if let Some(artist) = self.services.online.artist(&id).map_err(follow_error)? {
                    collection.artists.push(SearchArtist {
                        id: id.to_string(),
                        name: artist.name,
                        kind: artist.kind.unwrap_or_default(),
                    });
                }
            }

            Some(FollowedLink::Artist(link)) => {
                if let Some(name) = self
                    .services
                    .online
                    .artist_linked(&link)
                    .map_err(follow_error)?
                {
                    collection.artists = self.search_artists_online(name)?;
                }
            }

            Some(FollowedLink::Playlist(link)) => {
                if let Some((name, songs)) = self.songs_of_a_playlist(&link)? {
                    collection.name = name;
                    collection.songs = songs;
                }
            }

            Some(FollowedLink::Profile(_)) | None => {}
        }
        Ok(collection)
    }

    pub fn import_matched_playlist(
        &self,
        name: String,
        songs: Vec<SearchSong>,
    ) -> Result<ImportedPlaylist> {
        let tracks = songs
            .iter()
            .take(500)
            .map(|song| local_match(&self.catalog.0.lock(), song))
            .collect::<Result<Vec<_>>>()?
            .into_iter()
            .flatten()
            .collect::<Vec<_>>();

        if tracks.is_empty() {
            return Err(Error::NoLocalMatches);
        }

        let matched = tracks.len() as u32;
        let id = self.make_playlist(name, tracks)?;
        Ok(ImportedPlaylist {
            id,
            matched,
            missing: songs.len().min(500) as u32 - matched,
        })
    }

    pub fn match_local_song(&self, song: SearchSong) -> Result<Option<crate::Track>> {
        let matched = local_match(&self.catalog.0.lock(), &song)?;
        matched.map(|id| self.catalog.track(id)).transpose()
    }

    pub fn index_download(&self, job: u64, uri: String, name: String) -> Result<crate::Track> {
        let job = self.downloads.job(job)?;

        job.moved_to(DownloadPhase::Validating)?;

        let indexed = self
            .refuse_a_lossy_delivery(&uri, &job.song)
            .and_then(|()| self.indexed_download(uri, name, &job.song));

        if matches!(indexed, Err(Error::WrongSong | Error::LossyForAReplacement))
            && let Some(taken_from) = job.taken_from()
            && let Err(error) = self.catalog.note_refused_offer(&job.song, &taken_from)
        {
            tracing::warn!(%error, "a refused delivery could not be remembered");
        }

        let track = job.settled(indexed)?;

        job.done();

        if let Err(error) = self.catalog.variant_landed(&job.song, track.id) {
            tracing::warn!(%error, "a version downloaded was not kept as its song's variant");
        }

        if let Err(error) = self.catalog.note_downloaded(track.id) {
            tracing::warn!(%error, "a download was not marked to be looked up first");
        }

        self.seek_enrichment(track.id);
        Ok(track)
    }

    pub fn wanted_songs(&self, offset: u32, limit: u32) -> Result<Vec<WantedSong>> {
        self.catalog.wanted(offset, limit)
    }

    pub fn poll_wanted_due(&self) -> Result<Vec<WantedSong>> {
        self.catalog.wanted_due(SystemTime::now())
    }

    pub fn next_wanted_due(&self) -> Result<Option<u64>> {
        Ok(self.catalog.next_wanted_due()?.map(|due| {
            due.duration_since(UNIX_EPOCH)
                .map_or(0, |since| since.as_secs())
        }))
    }

    pub fn save_wanted(&self, songs: Vec<SearchSong>) -> Result<u64> {
        self.catalog.save_wanted(&songs)
    }

    pub fn remove_wanted(&self, id: u64) -> Result<()> {
        self.catalog
            .0
            .lock()
            .execute("DELETE FROM wanted WHERE id = ?1", [id as i64])
            .map_err(write_error)?;
        Ok(())
    }
}

impl MobilePlayer {
    pub(crate) fn songs_of_a_playlist(
        &self,
        link: &PlaylistLink,
    ) -> Result<Option<(String, Vec<SearchSong>)>> {
        let Some(playlist) = self
            .services
            .online
            .playlist_linked(link)
            .map_err(follow_error)?
        else {
            return Ok(None);
        };
        let mut songs = Vec::new();
        let read_at_most = match link {
            PlaylistLink::Spotify(_) | PlaylistLink::SpotifyLiked => ACCOUNT_SONGS_READ_AT_MOST,
            _ => PLAYLIST_SONGS_READ_AT_MOST,
        };

        for song in playlist.songs.into_iter().take(read_at_most) {
            match song {
                ListedSong::Recording(id) => {
                    if let Some(recording) =
                        self.services.online.recording(&id).map_err(follow_error)?
                    {
                        songs.push(search_song(recording.into(), &[]));
                    }
                }

                ListedSong::Named(named) | ListedSong::Uploaded(named) => {
                    if let Some(title) = named.title {
                        songs.push(SearchSong {
                            title,
                            artist: named.artist.unwrap_or_default(),
                            duration_ms: named
                                .length
                                .map(|length| length.as_millis().min(u128::from(u64::MAX)) as u64),
                            isrcs: named.isrcs.iter().map(ToString::to_string).collect(),
                            ..SearchSong::default()
                        });
                    }
                }
            }
        }
        Ok(Some((playlist.name, self.offered(songs, Listing::Listed)?)))
    }
}

impl MobilePlayer {
    pub(crate) fn offered(
        &self,
        songs: Vec<SearchSong>,
        listing: Listing,
    ) -> Result<Vec<SearchSong>> {
        offered(&self.catalog.0.lock(), songs, listing)
    }

    pub(crate) fn indexed_download(
        &self,
        uri: String,
        name: String,
        song: &SearchSong,
    ) -> Result<crate::Track> {
        self.validate_download(uri.clone(), song.duration_ms)?;

        let (track, by_the_file) =
            self.indexed_and_named(uri, name, None, Absorbing::FoundGone, Spelled::AsHeld)?;
        let identified = |id: &str| Mbid::new(id).ok().map(|id| id.to_string());
        let connection = self.catalog.0.lock();

        connection.execute("UPDATE documents SET title = CASE WHEN (?10 OR title = name) AND ?2 != '' THEN ?2 ELSE title END, artist = CASE WHEN (?11 OR artist = '') AND ?3 != '' THEN ?3 ELSE artist END, album = coalesce(nullif(album, ''), ?4), recording = coalesce(recording, ?5), release = coalesce(release, ?6), artist_mbid = coalesce(artist_mbid, ?7), track_number = coalesce(track_number, ?8), disc_number = coalesce(disc_number, ?9) WHERE id = ?1", params![track.id as i64, song.title, song.artist, song.album, identified(&song.recording), identified(&song.release), identified(&song.artist_id), song.position, song.disc, by_the_file.title, by_the_file.artist]).map_err(write_error)?;
        connection
            .execute(
                "UPDATE wanted SET offered_at = unixepoch(), misses = 0 WHERE identity = ?1",
                [wanted_key(song)],
            )
            .map_err(write_error)?;
        drop(connection);
        self.take_the_place_of_missing(track.id, Absorbing::FoundGone)?;
        self.catalog.track(track.id)
    }
}

pub(crate) fn offered(
    connection: &Connection,
    songs: Vec<SearchSong>,
    listing: Listing,
) -> Result<Vec<SearchSong>> {
    let songs = match listing {
        Listing::Searched => distinct_takes(songs),
        Listing::Listed => songs,
    };
    songs
        .into_iter()
        .map(|song| {
            Ok(SearchSong {
                held: local_match(connection, &song)?.is_some(),
                ..song
            })
        })
        .collect()
}

struct WantedRow {
    id: u64,
    song: SearchSong,
    tried: Option<i64>,
    misses: u32,
}

fn wanted_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<WantedRow> {
    Ok(WantedRow {
        id: row.get::<_, i64>(0)? as u64,
        song: SearchSong {
            recording: row.get(1)?,
            title: row.get(2)?,
            artist: row.get(3)?,
            album: row.get(4)?,
            duration_ms: row
                .get::<_, Option<i64>>(5)?
                .map(|value| value.max(0) as u64),
            isrcs: row
                .get::<_, String>(6)?
                .lines()
                .map(str::to_owned)
                .collect(),
            release: row.get(9)?,
            release_group: row.get(10)?,
            artist_id: row.get(11)?,
            disc: row.get(12)?,
            position: row.get(13)?,
            served: row.get(14)?,
            ..SearchSong::default()
        },
        tried: row.get(7)?,
        misses: row.get::<_, i64>(8)?.clamp(0, i64::from(u32::MAX)) as u32,
    })
}

fn held_as_wanted(connection: &Connection, row: &WantedRow) -> Result<bool> {
    match (wanted_as_a_version(connection, row.id)?, &row.song.served) {
        (true, Some(_)) => Ok(false),
        (true, None) => held_losslessly(connection, &row.song.recording),
        (false, Some(_)) => Ok(true),
        (false, None) => Ok(local_match(connection, &row.song)?.is_some()),
    }
}

fn wanted_song(connection: &Connection, row: WantedRow) -> Result<WantedSong> {
    let held = held_as_wanted(connection, &row)?;
    Ok(WantedSong {
        id: row.id,
        song: SearchSong { held, ..row.song },
        held,
    })
}

fn forgotten_before(now: SystemTime) -> i64 {
    now.checked_sub(REFUSALS_REMEMBERED_FOR)
        .and_then(|before| before.duration_since(UNIX_EPOCH).ok())
        .map_or(0, |since| since.as_secs() as i64)
}

fn still_asked(connection: &Connection) -> Result<Vec<WantedRow>> {
    let mut query = connection.prepare("SELECT id, recording, title, artist, album, duration_ms, isrcs, tried, misses, release, release_group, artist_id, disc, position, served FROM wanted WHERE misses < ?1 ORDER BY added, id").map_err(read_error)?;
    query
        .query_map([TRIES_BEFORE_GIVING_UP], wanted_row)
        .map_err(read_error)?
        .collect::<rusqlite::Result<Vec<_>>>()
        .map_err(read_error)
}

fn due_at(tried: Option<i64>, misses: u32) -> Option<SystemTime> {
    let Some(tried) = tried else {
        return Some(UNIX_EPOCH);
    };
    let wait = match misses {
        0 => POLL_AGAIN_AFTER,
        misses => *RETRY_WAITS.get(misses as usize - 1)?,
    };
    (UNIX_EPOCH + Duration::from_secs(tried.max(0) as u64)).checked_add(wait)
}

impl Catalog {
    fn wanted(&self, offset: u32, limit: u32) -> Result<Vec<WantedSong>> {
        let connection = self.0.lock();
        let mut query = connection.prepare("SELECT id, recording, title, artist, album, duration_ms, isrcs, tried, misses, release, release_group, artist_id, disc, position, served FROM wanted ORDER BY added DESC, id DESC LIMIT ?1 OFFSET ?2").map_err(read_error)?;

        let rows = query
            .query_map(params![limit.min(500), offset], wanted_row)
            .map_err(read_error)?
            .collect::<rusqlite::Result<Vec<_>>>()
            .map_err(read_error)?;
        rows.into_iter()
            .map(|row| wanted_song(&connection, row))
            .collect()
    }

    fn wanted_due(&self, now: SystemTime) -> Result<Vec<WantedSong>> {
        let connection = self.0.lock();
        let mut due = Vec::new();

        for row in still_asked(&connection)? {
            if due.len() >= WANTED_READ_AT_MOST {
                break;
            }

            if due_at(row.tried, row.misses).is_none_or(|due_at| due_at > now) {
                continue;
            }

            let wanted = wanted_song(&connection, row)?;

            if !wanted.held {
                due.push(wanted);
            }
        }
        Ok(due)
    }

    fn next_wanted_due(&self) -> Result<Option<SystemTime>> {
        let connection = self.0.lock();
        let mut next: Option<SystemTime> = None;

        for row in still_asked(&connection)? {
            let Some(due) = due_at(row.tried, row.misses) else {
                continue;
            };

            if next.is_some_and(|next| next <= due) {
                continue;
            }

            if !held_as_wanted(&connection, &row)? {
                next = Some(due);
            }
        }
        Ok(next)
    }

    pub(crate) fn note_refused_offer(&self, song: &SearchSong, taken_from: &str) -> Result<()> {
        let connection = self.0.lock();

        connection
            .execute(
                "DELETE FROM refused_offers WHERE refused < ?1",
                [forgotten_before(SystemTime::now())],
            )
            .map_err(write_error)?;
        connection
            .execute(
                "INSERT INTO refused_offers (identity, taken_from, refused) VALUES (?1, ?2, unixepoch()) ON CONFLICT(identity, taken_from) DO UPDATE SET refused = excluded.refused",
                params![wanted_key(song), taken_from],
            )
            .map_err(write_error)?;
        Ok(())
    }

    pub(crate) fn refused_offers(
        &self,
        song: &SearchSong,
        now: SystemTime,
    ) -> Result<BTreeSet<String>> {
        let connection = self.0.lock();
        let mut query = connection
            .prepare("SELECT taken_from FROM refused_offers WHERE identity = ?1 AND refused >= ?2")
            .map_err(read_error)?;
        query
            .query_map(params![wanted_key(song), forgotten_before(now)], |row| {
                row.get(0)
            })
            .map_err(read_error)?
            .collect::<rusqlite::Result<_>>()
            .map_err(read_error)
    }

    pub(crate) fn note_wanted_tried(&self, song: &SearchSong, tried: Tried) -> Result<()> {
        let noted = match tried {
            Tried::Offered => {
                "UPDATE wanted SET tried = unixepoch(), misses = 0 WHERE identity = ?1"
            }

            Tried::Missed => {
                "UPDATE wanted SET tried = unixepoch(), misses = misses + 1 WHERE identity = ?1"
            }

            Tried::Unheard => return Ok(()),
        };

        self.0
            .lock()
            .execute(noted, [wanted_key(song)])
            .map_err(write_error)?;
        Ok(())
    }

    pub(crate) fn save_wanted(&self, songs: &[SearchSong]) -> Result<u64> {
        let mut connection = self.0.lock();

        let transaction = connection.transaction().map_err(write_error)?;
        let mut saved = 0;

        for song in songs.iter().take(500) {
            if song.title.trim().is_empty() {
                return Err(Error::InvalidWantedSong);
            }

            let identity = wanted_key(song);
            let isrcs = song
                .isrcs
                .iter()
                .filter_map(|code| resonate_core::Isrc::new(code).ok())
                .map(|code| code.to_string())
                .collect::<Vec<_>>()
                .join("\n");

            saved += transaction.execute("INSERT INTO wanted(identity, recording, title, artist, album, duration_ms, isrcs, release, release_group, artist_id, disc, position, served) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13) ON CONFLICT(identity) DO NOTHING", params![identity, song.recording, song.title, song.artist, song.album, song.duration_ms.map(|value| value.min(i64::MAX as u64) as i64), isrcs, song.release, song.release_group, song.artist_id, song.disc, song.position, song.served]).map_err(write_error)? as u64;
        }

        transaction.commit().map_err(write_error)?;
        Ok(saved)
    }
}

const LOCAL_MATCH: &str = "SELECT id, coalesce(recording = ?1, 0) FROM documents WHERE missing = 0 AND ((?1 != '' AND recording = ?1) OR ((recording IS NULL OR ?1 = '') AND ?3 != '' AND folded(title) = folded(?2) AND folded(artist) = folded(?3) AND (?4 IS NULL OR abs(duration_ms - ?4) <= 5000))) ORDER BY coalesce(recording = ?1, 0) DESC, id LIMIT 2";

pub(crate) fn local_match(connection: &Connection, song: &SearchSong) -> Result<Option<u64>> {
    let length = song
        .duration_ms
        .map(|value| value.min(i64::MAX as u64) as i64);
    let mut coded = connection
        .prepare_cached(FOUND_BY_ITS_ISRC)
        .map_err(read_error)?;

    for isrc in &song.isrcs {
        let found = coded
            .query_row(
                params![isrc, length],
                |row| Ok(row.get::<_, i64>(0)? as u64),
            )
            .optional()
            .map_err(read_error)?;

        if found.is_some() {
            return Ok(found);
        }
    }

    let mut query = connection.prepare(LOCAL_MATCH).map_err(read_error)?;

    let matches = query
        .query_map(
            params![
                song.recording,
                song.title,
                song.artist,
                song.duration_ms
                    .map(|value| value.min(i64::MAX as u64) as i64)
            ],
            |row| Ok((row.get::<_, i64>(0)? as u64, row.get::<_, bool>(1)?)),
        )
        .map_err(read_error)?
        .collect::<rusqlite::Result<Vec<_>>>()
        .map_err(read_error)?;
    Ok(matches
        .first()
        .and_then(|&(id, coded)| (coded || matches.len() == 1).then_some(id)))
}

pub(crate) fn wanted_key(song: &SearchSong) -> String {
    if let Some(served) = &song.served {
        return format!("served:{served}");
    }

    if let Ok(recording) = Mbid::new(&song.recording) {
        return format!("recording:{recording}");
    }

    let title = folded_letters(song.title.trim());
    let artist = folded_letters(song.artist.trim());
    let album = folded_letters(song.album.trim());
    format!(
        "named:{}:{title}:{}:{artist}:{}:{album}:{}",
        title.len(),
        artist.len(),
        album.len(),
        song.duration_ms.unwrap_or(0)
    )
}

pub(crate) fn follow_error(source: resonate_library::Error) -> Error {
    Error::reference(LookupOp::FollowLink, source)
}
fn read_error(source: rusqlite::Error) -> Error {
    Error::store(StoreOp::Read, source)
}
fn write_error(source: rusqlite::Error) -> Error {
    Error::store(StoreOp::Write, source)
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::*;
    use crate::Track;

    #[test]
    fn an_online_song_resolves_to_the_visible_local_track_for_playback() {
        let harness = crate::harness::Harness::new();
        let track = harness
            .player
            .catalog
            .upsert(Track {
                artist: "Artist".into(),
                ..harness.songs[0].clone()
            })
            .expect("a song");
        let song = SearchSong {
            title: track.title.clone(),
            artist: track.artist.clone(),
            duration_ms: Some(track.duration_ms),
            ..SearchSong::default()
        };

        let matched = harness
            .player
            .match_local_song(song.clone())
            .expect("a match");

        assert_eq!(matched.map(|matched| matched.id), Some(track.id));

        let absent = SearchSong {
            title: "Absent".into(),
            ..song
        };

        assert!(
            harness
                .player
                .match_local_song(absent)
                .expect("no match")
                .is_none()
        );
    }

    #[test]
    fn saved_wants_are_idempotent_and_local_matches_use_identity_or_folded_names_and_length() {
        let catalog = Catalog::open(Path::new(":memory:")).expect("a catalog");
        let song = SearchSong {
            title: "Luna".into(),
            artist: "Sölvi".into(),
            album: "Seabrook".into(),
            duration_ms: Some(30000),
            isrcs: vec!["GBN9Y1100089".into()],
            ..SearchSong::default()
        };

        assert_eq!(
            catalog
                .save_wanted(std::slice::from_ref(&song))
                .expect("a wanted song"),
            1
        );
        assert_eq!(
            catalog
                .save_wanted(std::slice::from_ref(&song))
                .expect("the same want"),
            0
        );
        assert!(!catalog.wanted(0, 500).expect("a missing want")[0].held);

        catalog
            .upsert(Track {
                uri: "content://test/song.flac".into(),
                title: "LÚNA".into(),
                artist: "SOLVI".into(),
                duration_ms: 30000,
                ..Track::default()
            })
            .expect("a local song");

        let wants = catalog.wanted(0, 500).expect("the held want");

        assert!(wants[0].held);
        assert_eq!(wants[0].song.isrcs, song.isrcs);
    }

    #[test]
    fn a_saved_want_keeps_the_release_disc_and_position_it_was_found_on() {
        let catalog = Catalog::open(Path::new(":memory:")).expect("a catalog");
        let song = SearchSong {
            title: "Luna".into(),
            artist: "Sölvi".into(),
            album: "Seabrook".into(),
            release: "b1a9c0e9-d987-4042-ae91-78d6a3267d69".into(),
            release_group: "0c3c3f0a-0000-4000-8000-000000000001".into(),
            artist_id: "87c5dedd-371d-4a53-9f7f-80522fb7f3cb".into(),
            disc: Some(1),
            position: Some(3),
            ..SearchSong::default()
        };

        catalog
            .save_wanted(std::slice::from_ref(&song))
            .expect("a wanted song");

        let kept = &catalog.wanted(0, 500).expect("the wants")[0].song;

        assert_eq!(kept.release, song.release);
        assert_eq!(kept.release_group, song.release_group);
        assert_eq!(kept.artist_id, song.artist_id);
        assert_eq!(kept.disc, Some(1));
        assert_eq!(kept.position, Some(3));
    }

    fn take(title: &str, duration_ms: u64, recording: &str) -> SearchSong {
        SearchSong {
            recording: recording.to_owned(),
            title: title.to_owned(),
            artist: "Sölvi".to_owned(),
            duration_ms: Some(duration_ms),
            ..SearchSong::default()
        }
    }

    #[test]
    fn duplicate_takes_collapse_in_a_search_but_a_listing_keeps_its_repeats_and_both_say_what_is_held()
     {
        let catalog = Catalog::open(Path::new(":memory:")).expect("a catalog");

        catalog
            .upsert(Track {
                uri: "content://test/wavebreak.flac".into(),
                title: "Wavebreak".into(),
                artist: "Solvi".into(),
                duration_ms: 255_000,
                ..Track::default()
            })
            .expect("a local song");

        let luna = "1b5b8f5d-6c3f-4f8b-8d3e-2d1f0a6b9c11";
        let songs = vec![
            take("Lúna", 305_000, ""),
            take("Wavebreak", 255_000, ""),
            take("LUNA", 306_500, luna),
            take("Lúna", 330_000, ""),
            take("Wavebreak", 255_000, ""),
        ];

        let searched = offered(&catalog.0.lock(), songs.clone(), Listing::Searched)
            .expect("the searched songs");
        let listed = offered(&catalog.0.lock(), songs, Listing::Listed).expect("the listed songs");

        assert_eq!(
            searched
                .iter()
                .map(|song| (song.title.as_str(), song.duration_ms, song.held))
                .collect::<Vec<_>>(),
            vec![
                ("LUNA", Some(306_500), false),
                ("Wavebreak", Some(255_000), true),
                ("Lúna", Some(330_000), false),
            ]
        );
        assert_eq!(searched[0].recording, luna);
        assert_eq!(listed.len(), 5);
        assert!(listed[1].held && listed[4].held);
    }

    #[test]
    fn a_refused_delivery_is_declined_for_thirty_days_after_the_catalog_reopens() {
        let path = std::env::temp_dir().join(format!(
            "resonate-refusals-{}.sqlite",
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .expect("a clock")
                .as_nanos()
        ));
        let song = take("Lúna", 305_000, "");
        let other = take("Wavebreak", 255_000, "");
        let taken_from = "monochrome:track/1";
        let catalog = Catalog::open(&path).expect("a catalog");

        catalog
            .note_refused_offer(&song, taken_from)
            .expect("a refusal");
        drop(catalog);

        let reopened = Catalog::open(&path).expect("the reopened catalog");
        let now = SystemTime::now();
        let declined = |at: SystemTime, song: &SearchSong| {
            reopened
                .refused_offers(song, at)
                .expect("the refused offers")
        };

        assert_eq!(
            declined(now, &song),
            BTreeSet::from([taken_from.to_owned()])
        );
        assert!(declined(now, &other).is_empty());
        assert!(
            declined(
                now + REFUSALS_REMEMBERED_FOR + Duration::from_secs(5),
                &song
            )
            .is_empty()
        );

        drop(reopened);
        std::fs::remove_file(path).expect("remove the test catalog");
    }

    #[test]
    fn a_want_missed_waits_its_turn_and_one_missed_every_time_is_given_up() {
        let catalog = Catalog::open(Path::new(":memory:")).expect("a catalog");
        let song = take("Lúna", 305_000, "");

        catalog
            .save_wanted(std::slice::from_ref(&song))
            .expect("a want");

        let now = SystemTime::now();
        let due_now = |catalog: &Catalog| catalog.wanted_due(now).expect("the due wants").len();
        let next_due = |catalog: &Catalog| catalog.next_wanted_due().expect("the next due want");

        assert_eq!(due_now(&catalog), 1);
        assert_eq!(next_due(&catalog), Some(UNIX_EPOCH));

        catalog
            .note_wanted_tried(&song, Tried::Unheard)
            .expect("an unheard try");

        assert_eq!(due_now(&catalog), 1);

        catalog
            .note_wanted_tried(&song, Tried::Missed)
            .expect("a miss");

        assert_eq!(due_now(&catalog), 0);
        assert!(
            next_due(&catalog).is_some_and(
                |due| due > now && due <= now + RETRY_WAITS[0] + Duration::from_secs(5)
            )
        );
        assert_eq!(
            catalog
                .wanted_due(now + RETRY_WAITS[0] + Duration::from_secs(5))
                .expect("the due wants")
                .len(),
            1
        );

        for _ in 1..TRIES_BEFORE_GIVING_UP {
            catalog
                .note_wanted_tried(&song, Tried::Missed)
                .expect("a miss");
        }

        assert_eq!(
            catalog
                .wanted_due(now + Duration::from_secs(365 * 24 * 60 * 60))
                .expect("the due wants")
                .len(),
            0
        );
        assert_eq!(next_due(&catalog), None);

        catalog
            .note_wanted_tried(&song, Tried::Offered)
            .expect("an offer");

        assert_eq!(due_now(&catalog), 0);
        assert_eq!(
            catalog
                .wanted_due(now + POLL_AGAIN_AFTER + Duration::from_secs(5))
                .expect("the due wants")
                .len(),
            1
        );
    }

    #[test]
    fn a_playlist_import_looks_each_song_up_by_index_not_by_scanning_the_catalog() {
        let catalog = Catalog::open(Path::new(":memory:")).expect("a catalog");
        let connection = catalog.0.lock();

        for (sql, index) in [
            (LOCAL_MATCH, "documents_recording"),
            (LOCAL_MATCH, "documents_folded_title"),
            (crate::playlist_files::HELD_AT, "documents_folded_name"),
        ] {
            let mut query = connection
                .prepare(&format!("EXPLAIN QUERY PLAN {sql}"))
                .expect("a plan");

            let unbound = rusqlite::params_from_iter(
                (0..query.parameter_count()).map(|_| rusqlite::types::Value::Text("x".into())),
            );
            let plan = query
                .query_map(unbound, |row| row.get::<_, String>(3))
                .expect("plan rows")
                .collect::<rusqlite::Result<Vec<_>>>()
                .expect("a plan")
                .join("; ");

            assert!(plan.contains(index), "{plan}");
            assert!(!plan.contains("SCAN documents"), "{plan}");
        }
    }
}
