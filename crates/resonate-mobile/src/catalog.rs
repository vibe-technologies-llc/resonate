use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
    time::Duration,
};

use parking_lot::Mutex;
use resonate_core::{RecordingKey, RepeatMode, Span, ZoneId, titles::Rating};
use resonate_library::{ExploreStore, NamedByTheFile};
use resonate_providers::{ArtistNames, Id, Song};
use rusqlite::{
    CachedStatement, Connection, OpenFlags, OptionalExtension, TransactionBehavior,
    functions::FunctionFlags, hooks::Action, params,
};

use crate::{
    Error, Reached, Result, StoreOp, Track,
    arranged::{Arranged, Laid},
    served::ServedSong,
};

const LISTENS_NAME_THEIR_ORIGIN: &str = "
ALTER TABLE listens ADD COLUMN origin_device BLOB;
ALTER TABLE listens ADD COLUMN origin_id INTEGER;
CREATE UNIQUE INDEX listens_by_origin ON listens(origin_device, origin_id) WHERE origin_device IS NOT NULL;
";

const LISTENS_NEVER_REUSE_AN_ID: &str = "
CREATE TABLE listens_rebuilt (
    id            INTEGER PRIMARY KEY AUTOINCREMENT,
    track         INTEGER REFERENCES documents(id),
    began         INTEGER NOT NULL,
    heard_ms      INTEGER NOT NULL,
    counted       INTEGER NOT NULL DEFAULT 0,
    elsewhere     INTEGER NOT NULL DEFAULT 0,
    origin_device BLOB,
    origin_id     INTEGER
) STRICT;
INSERT INTO listens_rebuilt (id, track, began, heard_ms, counted, elsewhere, origin_device, origin_id)
    SELECT id, track, began, heard_ms, counted, elsewhere, origin_device, origin_id FROM listens;
DROP TABLE listens;
ALTER TABLE listens_rebuilt RENAME TO listens;
CREATE INDEX listens_track ON listens(track, began);
CREATE UNIQUE INDEX listens_by_origin ON listens(origin_device, origin_id) WHERE origin_device IS NOT NULL;
DELETE FROM sqlite_sequence WHERE name = 'listens';
INSERT INTO sqlite_sequence (name, seq)
    SELECT 'listens', max(
        coalesce((SELECT max(id) FROM listens), 0),
        coalesce((SELECT max(through) FROM submissions), 0)
    );
";

const DOCUMENTS_KEEP_WHEN_THEY_WERE_ADDED: &str = "
ALTER TABLE documents ADD COLUMN added INTEGER;
CREATE TRIGGER documents_dated AFTER INSERT ON documents BEGIN UPDATE documents SET added = unixepoch() WHERE id = new.id AND new.added IS NULL; END;
";

const DOCUMENTS_FROM_BEFORE_DATES_TAKE_THEIR_FILES_TIME: &str = "
UPDATE documents SET added = CASE WHEN modified > 0 THEN min(modified / 1000, unixepoch()) ELSE unixepoch() END WHERE added IS NULL;
";

const STUDIES_KEEP_WHAT_WAS_HEARD: &str = "
ALTER TABLE studies ADD COLUMN agreement TEXT;
CREATE TRIGGER documents_forget_what_was_heard AFTER UPDATE OF size, modified ON documents WHEN old.size IS NOT new.size OR old.modified IS NOT new.modified BEGIN UPDATE studies SET agreement = NULL WHERE track = new.id; END;
";

const PLAYLISTS_FILL_THEMSELVES_FROM_A_SAVED_SEARCH: &str = "
CREATE TABLE playlist_queries (
    playlist INTEGER PRIMARY KEY REFERENCES playlists(id) ON DELETE CASCADE,
    text     TEXT,
    sort     INTEGER NOT NULL,
    reading  INTEGER NOT NULL,
    max_rows INTEGER
) STRICT;
";

const DOCUMENTS_THAT_WILL_NOT_DECODE_ARE_REMEMBERED: &str = "
CREATE TABLE unstudied (
    track INTEGER PRIMARY KEY REFERENCES documents(id),
    under INTEGER NOT NULL
) STRICT;
CREATE TRIGGER documents_forget_what_would_not_decode AFTER UPDATE OF size, modified ON documents WHEN old.size IS NOT new.size OR old.modified IS NOT new.modified BEGIN DELETE FROM unstudied WHERE track = new.id; END;
";

const STUDIES_KEEP_WHERE_THE_MUSIC_SOUNDS: &str = "
ALTER TABLE studies ADD COLUMN band_levels BLOB;
CREATE TRIGGER documents_forget_where_the_music_sounded AFTER UPDATE OF size, modified ON documents WHEN old.size IS NOT new.size OR old.modified IS NOT new.modified BEGIN UPDATE studies SET band_levels = NULL WHERE track = new.id; END;
";

const ANSWERS_TRAVEL: &str = "
ALTER TABLE documents ADD COLUMN packets INTEGER;
ALTER TABLE documents ADD COLUMN frames INTEGER;
CREATE INDEX documents_by_length ON documents(rate, duration_ms) WHERE missing = 0;
CREATE TRIGGER documents_forget_which_file_they_were AFTER UPDATE OF size, modified ON documents WHEN old.size IS NOT new.size OR old.modified IS NOT new.modified BEGIN UPDATE documents SET packets = NULL, frames = NULL WHERE id = new.id; END;
ALTER TABLE studies ADD COLUMN studied INTEGER;
ALTER TABLE studies ADD COLUMN studied_under INTEGER;
ALTER TABLE studies ADD COLUMN cutoff_hz INTEGER;
ALTER TABLE studies ADD COLUMN cutoff_drop REAL;
ALTER TABLE studies ADD COLUMN lossy_guess TEXT;
ALTER TABLE studies ADD COLUMN upsampled_from INTEGER;
ALTER TABLE studies ADD COLUMN declared_bits INTEGER;
ALTER TABLE studies ADD COLUMN loudness_range REAL;
ALTER TABLE studies ADD COLUMN mono_as_stereo INTEGER;
";

const SONGS_RECEIVED_ARE_HELD_BY_WHAT_WAS_ASKED: &str = "
CREATE TABLE songs_received (
    recording TEXT PRIMARY KEY,
    track     INTEGER NOT NULL REFERENCES documents(id)
) STRICT;
CREATE INDEX songs_received_by_track ON songs_received(track);
";

const DOCUMENTS_REMEMBER_WHEN_THEY_WERE_DOWNLOADED: &str = "
ALTER TABLE documents ADD COLUMN downloaded INTEGER;
";

const SONGS_OF_A_WITHDRAWN_FOLDER_STAY_HELD: &str = "
ALTER TABLE documents ADD COLUMN withdrawn INTEGER NOT NULL DEFAULT 0;
CREATE TRIGGER documents_return_from_a_withdrawn_folder AFTER UPDATE OF missing ON documents WHEN new.missing = 0 AND new.withdrawn != 0 BEGIN UPDATE documents SET withdrawn = 0 WHERE id = new.id; END;
";

const SONGS_WAITING_KNOW_THEIR_FILE: &str = "
ALTER TABLE received ADD COLUMN packets INTEGER;
ALTER TABLE received ADD COLUMN frames INTEGER;
ALTER TABLE received ADD COLUMN rate INTEGER;
CREATE TABLE received_also (
    received  INTEGER NOT NULL REFERENCES received(id) ON DELETE CASCADE,
    recording TEXT NOT NULL,
    PRIMARY KEY (received, recording)
) STRICT;
";

const STUDIES_KEEP_THEIR_PRINT_AND_WHAT_IT_WAS_HEARD_AS: &str = "
ALTER TABLE studies ADD COLUMN print TEXT;
ALTER TABLE studies ADD COLUMN print_length INTEGER;
ALTER TABLE studies ADD COLUMN recognised INTEGER;
ALTER TABLE studies ADD COLUMN heard_as TEXT;
ALTER TABLE studies ADD COLUMN heard_score INTEGER;
ALTER TABLE studies ADD COLUMN heard_title TEXT;
ALTER TABLE studies ADD COLUMN heard_artist TEXT;
CREATE TRIGGER documents_forget_what_was_printed AFTER UPDATE OF size, modified ON documents WHEN old.size IS NOT new.size OR old.modified IS NOT new.modified BEGIN UPDATE studies SET print = NULL, print_length = NULL, recognised = NULL, heard_as = NULL, heard_score = NULL, heard_title = NULL, heard_artist = NULL WHERE track = new.id; END;
";

const STUDIES_KEEP_WHERE_THEIR_PEAKS_GATHER: &str = "
ALTER TABLE studies ADD COLUMN band_peaks BLOB;
CREATE TRIGGER documents_forget_where_the_peaks_gathered AFTER UPDATE OF size, modified ON documents WHEN old.size IS NOT new.size OR old.modified IS NOT new.modified BEGIN UPDATE studies SET band_peaks = NULL WHERE track = new.id; END;
";

const PEAKS_KEPT_AS_ONE_MOMENT_ARE_MEASURED_AGAIN: &str = "
UPDATE studies SET band_peaks = NULL WHERE length(band_peaks) = 58;
";

const ZONES_KEEP_THEIR_OWN_QUEUES: &str = "
CREATE TABLE zones (
    id    INTEGER PRIMARY KEY CHECK (id >= 1),
    name  TEXT NOT NULL,
    route TEXT NOT NULL DEFAULT ''
) STRICT;
CREATE TABLE zone_resume (
    zone        INTEGER PRIMARY KEY REFERENCES zones(id) ON DELETE CASCADE,
    row_at      INTEGER NOT NULL,
    position_ms INTEGER NOT NULL
) STRICT;
CREATE TABLE zone_queue (
    zone     INTEGER NOT NULL REFERENCES zones(id) ON DELETE CASCADE,
    position INTEGER NOT NULL,
    track    INTEGER NOT NULL REFERENCES documents(id),
    PRIMARY KEY (zone, position)
) STRICT;
";

const ZONES_KEEP_THEIR_VOLUME: &str = "
ALTER TABLE zones ADD COLUMN volume REAL NOT NULL DEFAULT 1.0 CHECK (volume >= 0.0 AND volume <= 1.0);
";

const QUEUES_KEEP_SONGS_PLAYED_IN_PLACE: &str = "
CREATE TABLE served_rows (
    zone        INTEGER NOT NULL,
    position    INTEGER NOT NULL,
    uri         TEXT NOT NULL,
    title       TEXT NOT NULL,
    artist      TEXT,
    album       TEXT,
    track       INTEGER,
    duration_ms INTEGER,
    format      TEXT,
    cover       TEXT,
    rate        INTEGER,
    PRIMARY KEY (zone, position)
) STRICT;
";

const LISTENS_NAME_THE_SERVED_SONG_THEY_HEARD: &str = "
ALTER TABLE listens ADD COLUMN served TEXT;
";

const ZONES_KEEP_THEIR_RENDERER: &str = "
ALTER TABLE zones ADD COLUMN renderer TEXT;
ALTER TABLE zones ADD COLUMN renderer_name TEXT;
";

const PLAYLISTS_REMEMBER_THEIR_LINK: &str = "
CREATE TABLE playlist_links (
    playlist  INTEGER PRIMARY KEY,
    link      TEXT NOT NULL,
    kept      INTEGER NOT NULL,
    refreshed INTEGER NOT NULL
) STRICT;

CREATE TRIGGER playlists_born_again_hold_no_link AFTER INSERT ON playlists BEGIN
    DELETE FROM playlist_links WHERE playlist = new.id;
END;
";

const PROFILES_ARE_FOLLOWED_WHOLE: &str = "
CREATE TABLE profile_links (
    link      TEXT PRIMARY KEY,
    name      TEXT NOT NULL,
    refreshed INTEGER NOT NULL
) STRICT;

CREATE TABLE profile_pages (
    profile TEXT NOT NULL REFERENCES profile_links(link) ON DELETE CASCADE,
    page    TEXT NOT NULL,
    PRIMARY KEY (profile, page)
) STRICT;
";

const SONGS_DELETED_HERE_ARE_REMEMBERED: &str = "
CREATE TABLE songs_deleted (
    recording TEXT PRIMARY KEY,
    deleted   INTEGER NOT NULL
) STRICT;
";

const ALBUMS_KEEP_THE_SONGS_OF_THEIR_RELEASE: &str = "
CREATE TABLE release_songs (
    album_key     TEXT NOT NULL,
    disc          INTEGER NOT NULL,
    position      INTEGER NOT NULL,
    recording     TEXT NOT NULL,
    title         TEXT NOT NULL,
    artist        TEXT NOT NULL,
    artist_id     TEXT NOT NULL,
    album         TEXT NOT NULL,
    release       TEXT NOT NULL,
    release_group TEXT NOT NULL,
    duration_ms   INTEGER,
    isrcs         TEXT NOT NULL,
    PRIMARY KEY (album_key, disc, position)
) STRICT;
";

const A_PLAYLIST_MAY_BE_SHARED_WITH_OTHER_PEOPLE: &str = "
CREATE TABLE playlist_shares (
    playlist INTEGER PRIMARY KEY REFERENCES playlists(id) ON DELETE CASCADE,
    created  INTEGER NOT NULL,
    editable INTEGER NOT NULL
) STRICT;
";

const ARTISTS_KEEP_THEIR_DISCOGRAPHY: &str = "
CREATE TABLE artist_releases (
    artist        TEXT NOT NULL,
    release_group TEXT NOT NULL,
    title         TEXT NOT NULL,
    kind          TEXT NOT NULL,
    released      TEXT NOT NULL,
    PRIMARY KEY (artist, release_group)
) STRICT;

CREATE TABLE artist_discographies (
    artist  TEXT PRIMARY KEY,
    read_at INTEGER NOT NULL
) STRICT;

CREATE TABLE group_songs (
    release_group TEXT NOT NULL,
    disc          INTEGER NOT NULL,
    position      INTEGER NOT NULL,
    recording     TEXT NOT NULL,
    title         TEXT NOT NULL,
    artist        TEXT NOT NULL,
    artist_id     TEXT NOT NULL,
    album         TEXT NOT NULL,
    release       TEXT NOT NULL,
    duration_ms   INTEGER,
    isrcs         TEXT NOT NULL,
    PRIMARY KEY (release_group, disc, position)
) STRICT;

CREATE TABLE groups_read (
    release_group TEXT PRIMARY KEY,
    read_at       INTEGER NOT NULL
) STRICT;
";

const LISTENS_ARE_READ_BY_WHEN_THEY_BEGAN: &str = "
CREATE INDEX listens_by_when ON listens(began);
";

const UNHELD_RELEASES_KEEP_THEIR_SLEEVE: &str = "
CREATE TABLE unheld_covers (
    release_group TEXT PRIMARY KEY,
    cover         BLOB,
    asked         INTEGER NOT NULL
) STRICT;
";

const DOCUMENTS_ARE_FOUND_BY_THEIR_ISRC: &str = "
CREATE INDEX documents_by_isrc ON documents(isrc) WHERE isrc IS NOT NULL;
";

const A_YEAR_OVER_IS_KEPT_AS_IT_WAS_HEARD: &str = "
CREATE TABLE wrapped_years (
    year   INTEGER PRIMARY KEY,
    frozen INTEGER NOT NULL,
    review BLOB NOT NULL
) STRICT;
";

const QUEUES_KEEP_THEIR_SHUFFLE_LIST_ORDER_AND_ROWS_PLAYED_NEXT: &str = "
ALTER TABLE queue ADD COLUMN loaded INTEGER;
ALTER TABLE zone_queue ADD COLUMN loaded INTEGER;
ALTER TABLE served_rows ADD COLUMN loaded INTEGER;
ALTER TABLE resume ADD COLUMN shuffle INTEGER NOT NULL DEFAULT 0;
ALTER TABLE resume ADD COLUMN next_first INTEGER;
ALTER TABLE resume ADD COLUMN next_last INTEGER;
ALTER TABLE zone_resume ADD COLUMN shuffle INTEGER NOT NULL DEFAULT 0;
ALTER TABLE zone_resume ADD COLUMN next_first INTEGER;
ALTER TABLE zone_resume ADD COLUMN next_last INTEGER;
";

const A_SONG_PLAYS_THE_VERSION_CHOSEN_FOR_IT: &str = "
CREATE TABLE versions_chosen (
    track  INTEGER PRIMARY KEY REFERENCES documents(id) ON DELETE CASCADE,
    held   INTEGER REFERENCES documents(id) ON DELETE CASCADE,
    served TEXT,
    chosen INTEGER NOT NULL,
    CHECK ((held IS NULL) <> (served IS NULL))
) STRICT;
CREATE INDEX versions_chosen_by_held ON versions_chosen(held) WHERE held IS NOT NULL;
";

const RENDERERS_KEEP_WHAT_THEY_PLAYED: &str = "
CREATE TABLE renderers_learnt (
    node   TEXT PRIMARY KEY,
    name   TEXT NOT NULL,
    plays  TEXT NOT NULL,
    learnt INTEGER NOT NULL
) STRICT;
";

const QUEUES_MAY_BE_LEFT_BEHIND_AT_OPENING: &str = "
CREATE TABLE queues_carried_over (
    id      INTEGER PRIMARY KEY CHECK (id = 1),
    carried INTEGER NOT NULL
) STRICT;
";

const FETCHED_COVERS_ARE_ASKED_FOR_A_LARGER_ONE: &str = "
CREATE TABLE larger_covers_wanted (
    since INTEGER
) STRICT;
";

pub(crate) const LOSSY_SONGS_WAIT_TO_BE_REPLACED: &str = "
CREATE TABLE replacements (
    track INTEGER PRIMARY KEY REFERENCES documents(id) ON DELETE CASCADE,
    want  INTEGER NOT NULL REFERENCES wanted(id) ON DELETE CASCADE,
    asked INTEGER NOT NULL
) STRICT;
CREATE INDEX replacements_by_want ON replacements(want);
";

pub(crate) const MIGRATIONS: &[&str] = &[
    V1,
    LISTENS_NAME_THEIR_ORIGIN,
    LISTENS_NEVER_REUSE_AN_ID,
    DOCUMENTS_KEEP_WHEN_THEY_WERE_ADDED,
    DOCUMENTS_FROM_BEFORE_DATES_TAKE_THEIR_FILES_TIME,
    STUDIES_KEEP_WHAT_WAS_HEARD,
    PLAYLISTS_FILL_THEMSELVES_FROM_A_SAVED_SEARCH,
    DOCUMENTS_THAT_WILL_NOT_DECODE_ARE_REMEMBERED,
    STUDIES_KEEP_WHERE_THE_MUSIC_SOUNDS,
    ANSWERS_TRAVEL,
    SONGS_RECEIVED_ARE_HELD_BY_WHAT_WAS_ASKED,
    DOCUMENTS_REMEMBER_WHEN_THEY_WERE_DOWNLOADED,
    SONGS_OF_A_WITHDRAWN_FOLDER_STAY_HELD,
    SONGS_WAITING_KNOW_THEIR_FILE,
    STUDIES_KEEP_THEIR_PRINT_AND_WHAT_IT_WAS_HEARD_AS,
    STUDIES_KEEP_WHERE_THEIR_PEAKS_GATHER,
    PEAKS_KEPT_AS_ONE_MOMENT_ARE_MEASURED_AGAIN,
    ZONES_KEEP_THEIR_OWN_QUEUES,
    ZONES_KEEP_THEIR_VOLUME,
    QUEUES_KEEP_SONGS_PLAYED_IN_PLACE,
    LISTENS_NAME_THE_SERVED_SONG_THEY_HEARD,
    ZONES_KEEP_THEIR_RENDERER,
    SONGS_DELETED_HERE_ARE_REMEMBERED,
    PLAYLISTS_REMEMBER_THEIR_LINK,
    PROFILES_ARE_FOLLOWED_WHOLE,
    ALBUMS_KEEP_THE_SONGS_OF_THEIR_RELEASE,
    LISTENS_ARE_READ_BY_WHEN_THEY_BEGAN,
    A_PLAYLIST_MAY_BE_SHARED_WITH_OTHER_PEOPLE,
    ARTISTS_KEEP_THEIR_DISCOGRAPHY,
    UNHELD_RELEASES_KEEP_THEIR_SLEEVE,
    DOCUMENTS_ARE_FOUND_BY_THEIR_ISRC,
    A_YEAR_OVER_IS_KEPT_AS_IT_WAS_HEARD,
    QUEUES_KEEP_THEIR_SHUFFLE_LIST_ORDER_AND_ROWS_PLAYED_NEXT,
    A_SONG_PLAYS_THE_VERSION_CHOSEN_FOR_IT,
    RENDERERS_KEEP_WHAT_THEY_PLAYED,
    QUEUES_MAY_BE_LEFT_BEHIND_AT_OPENING,
    FETCHED_COVERS_ARE_ASKED_FOR_A_LARGER_ONE,
    LOSSY_SONGS_WAIT_TO_BE_REPLACED,
    SONGS_DELETED_EVERYWHERE_ARE_TOLD_AND_TAKEN,
    LYRICS_KEEP_HOW_FAR_AHEAD_THEY_RUN,
    A_VERSION_IS_KEPT_BESIDE_ITS_SONG,
    EXPLORE_SEARCHES_ARE_KEPT,
    A_RECEIVED_FILE_IS_FORGOTTEN_ONLY_ONCE_REMOVED,
    RECORDINGS_ARE_KEYED_BY_THE_WORDS_OF_THEIR_NAMES,
    PEAKS_MEASURED_IN_PLAYING_ARE_KEPT,
    STUDIES_KEEP_THE_FEEL_OF_THE_MUSIC,
    ZONES_KEEP_WHETHER_THEY_SING_ALONG,
    ZONES_KEEP_THEIR_SPEED,
    STUDIES_KEEP_WHEN_THEY_WERE_MEASURED_ALONE,
    PLACES_IN_A_SONG_ARE_KEPT,
    HELD_ARTISTS_ARE_ASKED_WHAT_THEY_RELEASED,
    EXPLORED_SONGS_NAME_EACH_ARTIST_APART,
    OUTPUTS_KEEP_NAMED_SETUPS,
    OUTPUT_SETUPS_KEEP_THEIR_CHANNELS,
    QUEUES_KEEP_THEIR_REPEAT,
    DOCUMENTS_KEEP_THEIR_COMPOSER_AND_LABEL,
    OUTPUT_SETUPS_KEEP_THEIR_BALANCE_SWAP_AND_POLARITY,
    DOCUMENTS_KEEP_THEIR_CATALOGUE_NUMBER,
];

pub(crate) const DOCUMENTS_KEEP_THEIR_CATALOGUE_NUMBER: &str = "
ALTER TABLE documents ADD COLUMN catalog_number TEXT NOT NULL DEFAULT '';
";

pub(crate) const OUTPUT_SETUPS_KEEP_THEIR_BALANCE_SWAP_AND_POLARITY: &str = "
ALTER TABLE output_setups ADD COLUMN balance INTEGER NOT NULL DEFAULT 0 CHECK (balance BETWEEN -100 AND 100);
ALTER TABLE output_setups ADD COLUMN swap_channels INTEGER NOT NULL DEFAULT 0 CHECK (swap_channels IN (0, 1));
ALTER TABLE output_setups ADD COLUMN invert_polarity TEXT NOT NULL DEFAULT 'none';
";

const DOCUMENTS_KEEP_THEIR_COMPOSER_AND_LABEL: &str = "
ALTER TABLE documents ADD COLUMN composer TEXT NOT NULL DEFAULT '';
ALTER TABLE documents ADD COLUMN label TEXT NOT NULL DEFAULT '';
";

const QUEUES_KEEP_THEIR_REPEAT: &str = "
ALTER TABLE resume ADD COLUMN repeat INTEGER NOT NULL DEFAULT 0 CHECK (repeat BETWEEN 0 AND 2);
ALTER TABLE zone_resume ADD COLUMN repeat INTEGER NOT NULL DEFAULT 0 CHECK (repeat BETWEEN 0 AND 2);
";

pub(crate) const OUTPUT_SETUPS_KEEP_THEIR_CHANNELS: &str = "
ALTER TABLE output_setups ADD COLUMN channels TEXT NOT NULL DEFAULT 'source';
";

pub(crate) const OUTPUTS_KEEP_NAMED_SETUPS: &str = "
CREATE TABLE output_setups (
    route             TEXT NOT NULL CHECK (route <> ''),
    name              TEXT NOT NULL CHECK (trim(name) <> ''),
    curve             TEXT NOT NULL,
    curve_name        TEXT NOT NULL,
    replay_gain       TEXT NOT NULL,
    quality           TEXT NOT NULL,
    phase             TEXT NOT NULL,
    restoration       TEXT NOT NULL,
    crossfeed         TEXT NOT NULL,
    room_correction   INTEGER NOT NULL CHECK (room_correction IN (0, 1)),
    PRIMARY KEY (route, name)
) STRICT;
CREATE TABLE output_setups_chosen (
    route TEXT PRIMARY KEY,
    name  TEXT NOT NULL,
    FOREIGN KEY (route, name) REFERENCES output_setups(route, name)
        ON DELETE CASCADE ON UPDATE CASCADE
) STRICT;
";

pub(crate) const EXPLORED_SONGS_NAME_EACH_ARTIST_APART: &str = "
ALTER TABLE explore_songs RENAME COLUMN artist TO artists;
";

pub(crate) const STUDIES_KEEP_WHEN_THEY_WERE_MEASURED_ALONE: &str = "
ALTER TABLE studies ADD COLUMN measured_alone INTEGER;
";

pub(crate) const PLACES_IN_A_SONG_ARE_KEPT: &str = "
CREATE TABLE bookmarks (
    id    INTEGER PRIMARY KEY,
    track INTEGER NOT NULL REFERENCES documents(id) ON DELETE CASCADE,
    at_ms INTEGER NOT NULL CHECK (at_ms >= 0),
    name  TEXT CHECK (name IS NULL OR trim(name) <> ''),
    made  INTEGER NOT NULL DEFAULT (unixepoch())
) STRICT;
CREATE INDEX bookmarks_by_track ON bookmarks(track, at_ms);
";

pub(crate) const HELD_ARTISTS_ARE_ASKED_WHAT_THEY_RELEASED: &str = "
CREATE TABLE new_releases_asked (
    artist TEXT PRIMARY KEY,
    asked  INTEGER NOT NULL
) STRICT;
CREATE TABLE new_releases (
    release_group  TEXT PRIMARY KEY,
    artist         TEXT NOT NULL,
    artist_name    TEXT NOT NULL,
    title          TEXT NOT NULL,
    kind           TEXT NOT NULL,
    first_released TEXT NOT NULL,
    found          INTEGER NOT NULL,
    told           INTEGER,
    offered        INTEGER,
    dismissed      INTEGER
) STRICT;
";

pub(crate) const ZONES_KEEP_WHETHER_THEY_SING_ALONG: &str = "
ALTER TABLE zones ADD COLUMN sing_along INTEGER NOT NULL DEFAULT 0 CHECK (sing_along IN (0, 1));
";

pub(crate) const ZONES_KEEP_THEIR_SPEED: &str = "
ALTER TABLE zones ADD COLUMN speed INTEGER NOT NULL DEFAULT 100 CHECK (speed BETWEEN 50 AND 200);
ALTER TABLE zones ADD COLUMN pitch INTEGER NOT NULL DEFAULT 0 CHECK (pitch IN (0, 1));
";

pub(crate) const STUDIES_KEEP_THE_FEEL_OF_THE_MUSIC: &str = "
ALTER TABLE studies ADD COLUMN felt_under INTEGER;
ALTER TABLE studies ADD COLUMN tempo REAL;
ALTER TABLE studies ADD COLUMN musical_key INTEGER CHECK (musical_key BETWEEN 0 AND 23);
ALTER TABLE studies ADD COLUMN key_confidence REAL;
ALTER TABLE studies ADD COLUMN energy REAL CHECK (energy BETWEEN 0 AND 1);
CREATE TRIGGER documents_forget_how_they_felt AFTER UPDATE OF size, modified ON documents WHEN old.size IS NOT new.size OR old.modified IS NOT new.modified BEGIN UPDATE studies SET felt_under = NULL, tempo = NULL, musical_key = NULL, key_confidence = NULL, energy = NULL WHERE track = new.id; END;
";

pub(crate) const PEAKS_MEASURED_IN_PLAYING_ARE_KEPT: &str = "
CREATE TABLE measured_peaks (
    track     INTEGER PRIMARY KEY REFERENCES documents(id) ON DELETE CASCADE,
    true_peak REAL NOT NULL,
    measured  INTEGER NOT NULL
) STRICT;
CREATE TRIGGER documents_forget_the_peak_measured AFTER UPDATE OF size, modified ON documents WHEN old.size IS NOT new.size OR old.modified IS NOT new.modified BEGIN DELETE FROM measured_peaks WHERE track = new.id; END;
";

const REFOLDED_KEY: &str = "refolded_key";

pub(crate) fn refolding_on(connection: &Connection) -> rusqlite::Result<()> {
    connection.create_scalar_function(
        REFOLDED_KEY,
        1,
        FunctionFlags::SQLITE_UTF8 | FunctionFlags::SQLITE_DETERMINISTIC,
        |context| {
            let kept: Option<String> = context.get(0)?;
            Ok(kept.map(|kept| RecordingKey::refolded(&kept).as_str().to_owned()))
        },
    )
}

pub(crate) const RECORDINGS_ARE_KEYED_BY_THE_WORDS_OF_THEIR_NAMES: &str = "
CREATE TEMP TABLE refolded AS
    SELECT rowid AS id, recording AS was, refolded_key(recording) AS recording
      FROM songs_received WHERE recording LIKE 'named:%';
DELETE FROM songs_received WHERE rowid IN (
    SELECT older.id FROM temp.refolded older
      JOIN temp.refolded newer ON newer.recording = older.recording AND newer.id > older.id);
UPDATE songs_received SET recording = '#' || rowid
 WHERE rowid IN (SELECT id FROM temp.refolded WHERE recording <> was);
UPDATE songs_received
   SET recording = (SELECT r.recording FROM temp.refolded r WHERE r.id = songs_received.rowid)
 WHERE rowid IN (SELECT id FROM temp.refolded WHERE recording <> was);
DROP TABLE temp.refolded;

CREATE TEMP TABLE refolded AS
    SELECT rowid AS id, received, recording AS was, refolded_key(recording) AS recording
      FROM received_also WHERE recording LIKE 'named:%';
DELETE FROM received_also WHERE rowid IN (
    SELECT older.id FROM temp.refolded older
      JOIN temp.refolded newer ON newer.received = older.received
       AND newer.recording = older.recording AND newer.id > older.id);
UPDATE received_also SET recording = '#' || rowid
 WHERE rowid IN (SELECT id FROM temp.refolded WHERE recording <> was);
UPDATE received_also
   SET recording = (SELECT r.recording FROM temp.refolded r WHERE r.id = received_also.rowid)
 WHERE rowid IN (SELECT id FROM temp.refolded WHERE recording <> was);
DROP TABLE temp.refolded;

CREATE TEMP TABLE refolded AS
    SELECT rowid AS id, recording AS was, refolded_key(recording) AS recording, deleted
      FROM songs_deleted WHERE recording LIKE 'named:%';
DELETE FROM songs_deleted WHERE rowid IN (
    SELECT older.id FROM temp.refolded older
      JOIN temp.refolded newer ON newer.recording = older.recording
       AND (newer.deleted, newer.id) > (older.deleted, older.id));
UPDATE songs_deleted SET recording = '#' || rowid
 WHERE rowid IN (SELECT id FROM temp.refolded WHERE recording <> was);
UPDATE songs_deleted
   SET recording = (SELECT r.recording FROM temp.refolded r WHERE r.id = songs_deleted.rowid)
 WHERE rowid IN (SELECT id FROM temp.refolded WHERE recording <> was);
DROP TABLE temp.refolded;
";

pub(crate) const A_RECEIVED_FILE_IS_FORGOTTEN_ONLY_ONCE_REMOVED: &str = "
CREATE TABLE received_leftovers (
    name TEXT PRIMARY KEY
) STRICT, WITHOUT ROWID;
";

pub(crate) const EXPLORE_SEARCHES_ARE_KEPT: &str = "
CREATE TABLE explore_artists (
    id         INTEGER PRIMARY KEY,
    catalog    TEXT NOT NULL,
    scheme     TEXT NOT NULL,
    artist_key TEXT NOT NULL,
    day        INTEGER NOT NULL,
    UNIQUE (catalog, scheme, artist_key)
) STRICT;
CREATE TABLE explore_songs (
    artist_id  INTEGER NOT NULL REFERENCES explore_artists(id) ON DELETE CASCADE,
    position   INTEGER NOT NULL,
    song_id    TEXT NOT NULL,
    title      TEXT NOT NULL,
    artist     TEXT,
    album      TEXT,
    disc       INTEGER,
    track      INTEGER,
    length_ms  INTEGER,
    suffix     TEXT,
    cover      TEXT,
    favourite  INTEGER,
    rating     INTEGER NOT NULL DEFAULT 0,
    PRIMARY KEY (artist_id, position)
) STRICT, WITHOUT ROWID;
";

pub(crate) const SONGS_DELETED_EVERYWHERE_ARE_TOLD_AND_TAKEN: &str = "
CREATE TABLE songs_deleted_everywhere (
    id      INTEGER PRIMARY KEY,
    title   TEXT NOT NULL,
    artist  TEXT NOT NULL,
    album   TEXT NOT NULL,
    mbid    TEXT,
    length  INTEGER,
    deleted INTEGER NOT NULL
) STRICT;
CREATE TABLE deletions_from_other_devices (
    track INTEGER PRIMARY KEY REFERENCES documents(id) ON DELETE CASCADE,
    told  INTEGER NOT NULL
) STRICT;
";

pub(crate) const LYRICS_KEEP_HOW_FAR_AHEAD_THEY_RUN: &str = "
CREATE TABLE lyrics_ahead (
    track    INTEGER PRIMARY KEY REFERENCES documents(id) ON DELETE CASCADE,
    ahead_ms INTEGER NOT NULL
) STRICT;
";

pub(crate) const A_VERSION_IS_KEPT_BESIDE_ITS_SONG: &str = "
CREATE TABLE versions_held (
    track INTEGER NOT NULL REFERENCES documents(id) ON DELETE CASCADE,
    held  INTEGER NOT NULL REFERENCES documents(id) ON DELETE CASCADE,
    kept  INTEGER NOT NULL,
    PRIMARY KEY (track, held),
    CHECK (track <> held)
) STRICT, WITHOUT ROWID;
CREATE INDEX versions_held_by_held ON versions_held(held);
INSERT OR IGNORE INTO versions_held (track, held, kept)
    SELECT track, held, chosen FROM versions_chosen WHERE held IS NOT NULL AND held <> track;
DELETE FROM versions_chosen WHERE served IS NOT NULL;
ALTER TABLE wanted ADD COLUMN served TEXT;
CREATE TABLE versions_wanted (
    want  INTEGER NOT NULL REFERENCES wanted(id) ON DELETE CASCADE,
    track INTEGER NOT NULL REFERENCES documents(id) ON DELETE CASCADE,
    asked INTEGER NOT NULL,
    PRIMARY KEY (want, track)
) STRICT, WITHOUT ROWID;
CREATE INDEX versions_wanted_by_track ON versions_wanted(track);
INSERT OR IGNORE INTO versions_wanted (want, track, asked)
    SELECT want, track, asked FROM replacements;
DELETE FROM replacements;
";

#[cfg(test)]
pub(crate) const FIRST_VERSION: &str = V1;

const V1: &str = "CREATE TABLE documents (
    id            INTEGER PRIMARY KEY,
    uri           TEXT NOT NULL UNIQUE,
    name          TEXT NOT NULL,
    title         TEXT NOT NULL,
    artist        TEXT NOT NULL,
    album         TEXT NOT NULL,
    duration_ms   INTEGER NOT NULL,
    rate          INTEGER NOT NULL,
    codec         TEXT NOT NULL,
    favourite     INTEGER NOT NULL DEFAULT 0,
    album_artist  TEXT NOT NULL DEFAULT '',
    genre         TEXT NOT NULL DEFAULT '',
    date          TEXT NOT NULL DEFAULT '',
    track_number  INTEGER,
    disc_number   INTEGER,
    bits          INTEGER,
    channels      INTEGER NOT NULL DEFAULT 0,
    recording     TEXT,
    release       TEXT,
    artist_mbid   TEXT,
    art_revision  INTEGER NOT NULL DEFAULT 0,
    asked         INTEGER,
    answered      INTEGER,
    asks          INTEGER NOT NULL DEFAULT 0,
    refusals      INTEGER NOT NULL DEFAULT 0,
    release_group TEXT,
    album_key     TEXT,
    isrc          TEXT,
    art_changed   INTEGER NOT NULL DEFAULT 0,
    missing       INTEGER NOT NULL DEFAULT 0,
    size          INTEGER,
    modified      INTEGER,
    indexed_by    INTEGER
) STRICT;

CREATE TABLE resume (
    id          INTEGER PRIMARY KEY CHECK (id = 1),
    row_at      INTEGER NOT NULL,
    position_ms INTEGER NOT NULL
) STRICT;

CREATE TABLE queue (
    position INTEGER PRIMARY KEY,
    track    INTEGER NOT NULL REFERENCES documents(id)
) STRICT;

CREATE TABLE lyrics (
    track    INTEGER PRIMARY KEY REFERENCES documents(id),
    text     TEXT,
    document TEXT,
    origin   TEXT NOT NULL,
    asked    INTEGER NOT NULL DEFAULT (unixepoch())
) STRICT;

CREATE TABLE listens (
    id        INTEGER PRIMARY KEY,
    track     INTEGER REFERENCES documents(id),
    began     INTEGER NOT NULL,
    heard_ms  INTEGER NOT NULL,
    counted   INTEGER NOT NULL DEFAULT 0,
    elsewhere INTEGER NOT NULL DEFAULT 0
) STRICT;

CREATE TABLE studies (
    track         INTEGER PRIMARY KEY REFERENCES documents(id),
    verdict       TEXT NOT NULL,
    peak          REAL NOT NULL,
    rms           REAL NOT NULL,
    true_peak     REAL NOT NULL,
    loudness      REAL,
    dynamic_range INTEGER,
    clipped       INTEGER NOT NULL,
    bits          INTEGER
) STRICT;

CREATE TABLE playlists (
    id       INTEGER PRIMARY KEY,
    name     TEXT NOT NULL,
    folded   TEXT NOT NULL UNIQUE,
    revision INTEGER NOT NULL DEFAULT 0,
    created  INTEGER NOT NULL DEFAULT 0
) STRICT;

CREATE TABLE playlist_rows (
    playlist INTEGER NOT NULL REFERENCES playlists(id) ON DELETE CASCADE,
    position INTEGER NOT NULL,
    track    INTEGER NOT NULL REFERENCES documents(id),
    PRIMARY KEY(playlist, position)
) STRICT;

CREATE TABLE submissions (
    service TEXT PRIMARY KEY,
    through INTEGER NOT NULL
) STRICT;

CREATE TABLE wanted (
    id            INTEGER PRIMARY KEY,
    identity      TEXT NOT NULL UNIQUE,
    recording     TEXT NOT NULL,
    title         TEXT NOT NULL,
    artist        TEXT NOT NULL,
    album         TEXT NOT NULL,
    duration_ms   INTEGER,
    isrcs         TEXT NOT NULL,
    added         INTEGER NOT NULL DEFAULT (unixepoch()),
    tried         INTEGER,
    misses        INTEGER NOT NULL DEFAULT 0,
    offered_at    INTEGER,
    release       TEXT NOT NULL DEFAULT '',
    release_group TEXT NOT NULL DEFAULT '',
    artist_id     TEXT NOT NULL DEFAULT '',
    disc          INTEGER,
    position      INTEGER
) STRICT;

CREATE TABLE received (
    id          INTEGER PRIMARY KEY,
    path        TEXT NOT NULL UNIQUE,
    extension   TEXT NOT NULL,
    title       TEXT NOT NULL,
    artist      TEXT NOT NULL,
    album       TEXT NOT NULL,
    recording   TEXT,
    duration_ms INTEGER
) STRICT;

CREATE TABLE album_art (
    album_key     TEXT PRIMARY KEY,
    release       TEXT,
    release_group TEXT,
    origin        TEXT,
    cover_asked   INTEGER,
    asked         INTEGER,
    answered      INTEGER,
    asks          INTEGER NOT NULL DEFAULT 0,
    refusals      INTEGER NOT NULL DEFAULT 0,
    picture       INTEGER REFERENCES pictures(id)
) STRICT;

CREATE TABLE artists (
    mbid           TEXT PRIMARY KEY,
    name           TEXT NOT NULL,
    kind           TEXT,
    country        TEXT,
    area           TEXT,
    genres         TEXT,
    links          TEXT,
    portrait       BLOB,
    portrait_asked INTEGER,
    asked          INTEGER,
    answered       INTEGER,
    asks           INTEGER NOT NULL DEFAULT 0,
    refusals       INTEGER NOT NULL DEFAULT 0
) STRICT;

CREATE TABLE enrichment (
    id      INTEGER PRIMARY KEY CHECK (id = 1),
    started INTEGER NOT NULL,
    refresh INTEGER NOT NULL
) STRICT;

CREATE TABLE refused_offers (
    identity   TEXT NOT NULL,
    taken_from TEXT NOT NULL,
    refused    INTEGER NOT NULL,
    PRIMARY KEY(identity, taken_from)
) STRICT;

CREATE TABLE loves_told (
    service   TEXT NOT NULL,
    recording TEXT NOT NULL,
    PRIMARY KEY (service, recording)
) STRICT, WITHOUT ROWID;

CREATE TABLE pictures (
    id    INTEGER PRIMARY KEY,
    crc   INTEGER NOT NULL,
    bytes BLOB NOT NULL
) STRICT;

CREATE TABLE artwork (
    track   INTEGER PRIMARY KEY REFERENCES documents(id),
    picture INTEGER NOT NULL REFERENCES pictures(id),
    origin  TEXT NOT NULL
) STRICT;

CREATE INDEX listens_track ON listens(track, began);

CREATE INDEX documents_album_key ON documents(album_key);

CREATE INDEX documents_art_changed ON documents(art_changed);

CREATE INDEX pictures_crc ON pictures(crc);

CREATE INDEX artwork_picture ON artwork(picture);

CREATE INDEX documents_missing ON documents(id) WHERE missing = 1;

CREATE INDEX documents_folded_name ON documents(folded(name));

CREATE INDEX documents_folded_title ON documents(folded(title));

CREATE INDEX documents_recording ON documents(recording);

CREATE TRIGGER documents_keyed AFTER INSERT ON documents BEGIN UPDATE documents SET album_key = CASE WHEN trim(new.album) = '' THEN NULL ELSE folded(new.album) || char(31) || folded(CASE WHEN trim(new.album_artist) = '' THEN new.artist ELSE new.album_artist END) END WHERE id = new.id; END;

CREATE TRIGGER documents_rekeyed AFTER UPDATE OF album, artist, album_artist ON documents BEGIN UPDATE documents SET album_key = CASE WHEN trim(new.album) = '' THEN NULL ELSE folded(new.album) || char(31) || folded(CASE WHEN trim(new.album_artist) = '' THEN new.artist ELSE new.album_artist END) END WHERE id = new.id; END;

CREATE TRIGGER documents_art_changed AFTER UPDATE OF art_revision ON documents BEGIN UPDATE documents SET art_changed = (SELECT max(art_changed) FROM documents) + 1 WHERE id = new.id; END;
";

const TABLES_SYNC_READS: &[&str] = &[
    "bookmarks",
    "documents",
    "playlists",
    "playlist_rows",
    "playlist_queries",
    "received",
];

pub(crate) struct Catalog(
    pub(crate) Mutex<Connection>,
    Arc<AtomicU64>,
    pub(crate) Mutex<HashMap<(i64, i64), i64>>,
    Mutex<Option<KeptTrack>>,
    Arc<AtomicU64>,
    Arc<Mutex<Option<resonate_sync::CatalogNotifier>>>,
);

struct KeptTrack {
    uri: String,
    revision: u64,
    track: Track,
}

const FRESH: &str = include_str!("catalog_fresh.sql");

const FRESH_FOR_VERSION: usize = 58;

const ROWS_READ_PER_HOLD: usize = 256;

impl Catalog {
    pub(crate) fn open(path: &Path) -> Result<Self> {
        let mut connection =
            Connection::open(path).map_err(|source| Error::store(StoreOp::Open, source))?;

        connection
            .busy_timeout(Duration::from_secs(5))
            .map_err(|source| Error::store(StoreOp::Open, source))?;
        connection
            .create_scalar_function(
                "folded",
                1,
                FunctionFlags::SQLITE_UTF8 | FunctionFlags::SQLITE_DETERMINISTIC,
                |context| Ok(resonate_core::folded_letters(&context.get::<String>(0)?)),
            )
            .map_err(|source| Error::store(StoreOp::Open, source))?;
        connection
            .create_scalar_function(
                "served",
                2,
                FunctionFlags::SQLITE_UTF8 | FunctionFlags::SQLITE_DETERMINISTIC,
                |context| {
                    Ok(crate::offering::served_as(
                        &context.get::<String>(0)?,
                        &context.get::<String>(1)?,
                    )
                    .is_some())
                },
            )
            .map_err(|source| Error::store(StoreOp::Open, source))?;
        refolding_on(&connection).map_err(|source| Error::store(StoreOp::Open, source))?;

        let transaction = connection
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(|source| Error::store(StoreOp::LayOut, source))?;
        let version: u32 = transaction
            .query_row("PRAGMA user_version", [], |row| row.get(0))
            .map_err(|source| Error::store(StoreOp::Read, source))?;
        let laid = usize::try_from(version).unwrap_or(usize::MAX);

        if laid > MIGRATIONS.len() {
            return Err(Error::CatalogVersion { found: version });
        }

        if laid == 0 && FRESH_FOR_VERSION == MIGRATIONS.len() {
            transaction
                .execute_batch(FRESH)
                .map_err(|source| Error::store(StoreOp::LayOut, source))?;
        } else {
            for step in &MIGRATIONS[laid..] {
                transaction
                    .execute_batch(step)
                    .map_err(|source| Error::store(StoreOp::LayOut, source))?;
            }
        }

        transaction
            .pragma_update(
                None,
                "user_version",
                u32::try_from(MIGRATIONS.len()).unwrap_or(u32::MAX),
            )
            .map_err(|source| Error::store(StoreOp::LayOut, source))?;
        transaction
            .commit()
            .map_err(|source| Error::store(StoreOp::LayOut, source))?;
        connection
            .execute_batch(
                "PRAGMA foreign_keys = ON;
                 PRAGMA journal_mode = WAL;
                 PRAGMA synchronous = NORMAL;
                 PRAGMA temp_store = MEMORY;
                 PRAGMA cache_size = -8192;
                 PRAGMA mmap_size = 33554432;
                 PRAGMA analysis_limit = 400;
                 PRAGMA optimize;",
            )
            .map_err(|source| Error::store(StoreOp::Open, source))?;

        let revision = Arc::new(AtomicU64::new(0));
        let written = Arc::clone(&revision);
        let playlists_revision = Arc::new(AtomicU64::new(0));
        let playlists_written = Arc::clone(&playlists_revision);
        let notifier: Arc<Mutex<Option<resonate_sync::CatalogNotifier>>> =
            Arc::new(Mutex::new(None));
        let notified = Arc::clone(&notifier);

        connection
            .update_hook(Some(
                move |action: Action, _database: &str, table: &str, _row: i64| {
                    if table == "playlists" || table == "playlist_tracks" {
                        playlists_written.fetch_add(1, Ordering::AcqRel);
                    }

                    if TABLES_SYNC_READS.contains(&table)
                        || (table == "listens" && action != Action::SQLITE_UPDATE)
                    {
                        written.fetch_add(1, Ordering::AcqRel);

                        if let Some(notifier) = notified.lock().as_ref() {
                            notifier.notify();
                        }
                    }
                },
            ))
            .map_err(|source| Error::store(StoreOp::Open, source))?;
        Ok(Self(
            Mutex::new(connection),
            revision,
            Mutex::new(HashMap::new()),
            Mutex::new(None),
            playlists_revision,
            notifier,
        ))
    }

    pub(crate) fn revision(&self) -> u64 {
        self.1.load(Ordering::Acquire)
    }

    pub(crate) fn playlists_revision(&self) -> u64 {
        self.4.load(Ordering::Acquire)
    }

    pub(crate) fn on_move(&self, notifier: Option<resonate_sync::CatalogNotifier>) {
        *self.5.lock() = notifier;
    }

    pub(crate) fn reader_of_its_own(&self) -> rusqlite::Result<Option<Connection>> {
        let Some(path) = self
            .0
            .lock()
            .path()
            .filter(|path| !path.is_empty())
            .map(PathBuf::from)
        else {
            return Ok(None);
        };
        let reader = Connection::open_with_flags(
            path,
            OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
        )?;

        reader.busy_timeout(Duration::from_secs(5))?;
        reader.execute_batch(
            "PRAGMA temp_store = MEMORY; PRAGMA cache_size = -4096; PRAGMA mmap_size = 33554432;",
        )?;
        Ok(Some(reader))
    }

    pub(crate) fn carries_queues_over(&self) -> Result<bool> {
        self.0
            .lock()
            .query_row(
                "SELECT carried FROM queues_carried_over WHERE id = 1",
                [],
                |row| row.get::<_, bool>(0),
            )
            .optional()
            .map(|carried| carried.unwrap_or(true))
            .map_err(|source| Error::store(StoreOp::Read, source))
    }

    pub(crate) fn carry_queues_over(&self, carried: bool) -> Result<()> {
        self.0
            .lock()
            .execute(
                "INSERT INTO queues_carried_over (id, carried) VALUES (1, ?1)
                 ON CONFLICT (id) DO UPDATE SET carried = excluded.carried",
                [carried],
            )
            .map(drop)
            .map_err(|source| Error::store(StoreOp::Write, source))
    }

    #[cfg(any(test, feature = "lab"))]
    pub(crate) fn stamp_added_at(&self, seconds: i64) -> Result<()> {
        self.0
            .lock()
            .execute("UPDATE documents SET added = ?1", [seconds])
            .map(drop)
            .map_err(|source| Error::store(StoreOp::Write, source))
    }

    #[cfg(test)]
    pub(crate) fn upsert(&self, track: Track) -> Result<Track> {
        let by_the_file = NamedByTheFile {
            title: track.title == track.name,
            artist: false,
        };
        self.upsert_named(track, by_the_file)
    }

    pub(crate) fn upsert_named(&self, track: Track, by_the_file: NamedByTheFile) -> Result<Track> {
        let connection = self.0.lock();

        connection
            .execute(
                "INSERT INTO documents (uri, name, title, artist, album, duration_ms, rate, codec)
            VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)
            ON CONFLICT(uri) DO UPDATE SET name = excluded.name, title = CASE WHEN ?9 AND documents.title != documents.name THEN documents.title ELSE excluded.title END,
            artist = CASE WHEN ?10 AND documents.artist != '' THEN documents.artist ELSE coalesce(nullif(excluded.artist, ''), documents.artist) END, album = coalesce(nullif(excluded.album, ''), documents.album), duration_ms = excluded.duration_ms,
            rate = excluded.rate, codec = excluded.codec, missing = 0",
                params![
                    track.uri,
                    track.name,
                    track.title,
                    track.artist,
                    track.album,
                    track.duration_ms.min(i64::MAX as u64) as i64,
                    track.rate,
                    track.codec,
                    by_the_file.title,
                    by_the_file.artist
                ],
            )
            .map_err(|source| Error::store(StoreOp::Write, source))?;
        connection
            .query_row("SELECT * FROM documents WHERE uri = ?1", [track.uri], read)
            .map_err(|source| Error::store(StoreOp::Read, source))
    }

    #[cfg(test)]
    pub(crate) fn tracks(&self, text: &str, offset: u32, limit: u32) -> Result<Vec<Track>> {
        let connection = self.0.lock();
        let mut query = connection
            .prepare(
                "SELECT * FROM documents WHERE missing = 0 AND
            instr(folded(title || ' ' || artist || ' ' || album || ' ' || album_artist), folded(?1)) > 0
            ORDER BY title COLLATE NOCASE, id LIMIT ?2 OFFSET ?3",
            )
            .map_err(|source| Error::store(StoreOp::Read, source))?;

        let found = query
            .query_map(params![text, limit.min(500), offset], read)
            .map_err(|source| Error::store(StoreOp::Read, source))?;
        found
            .collect::<rusqlite::Result<Vec<_>>>()
            .map_err(|source| Error::store(StoreOp::Read, source))
    }

    pub(crate) fn uris(&self) -> Result<Vec<String>> {
        let connection = self.0.lock();
        let mut query = connection
            .prepare("SELECT uri FROM documents ORDER BY id")
            .map_err(|source| Error::store(StoreOp::Read, source))?;

        let found = query
            .query_map([], |row| row.get(0))
            .map_err(|source| Error::store(StoreOp::Read, source))?;
        found
            .collect::<rusqlite::Result<Vec<_>>>()
            .map_err(|source| Error::store(StoreOp::Read, source))
    }

    pub(crate) fn track(&self, id: u64) -> Result<Track> {
        let connection = self.0.lock();
        let mut query = connection
            .prepare_cached("SELECT * FROM documents WHERE id = ?1")
            .map_err(|source| Error::store(StoreOp::Read, source))?;

        query
            .query_row([id as i64], read)
            .optional()
            .map_err(|source| Error::store(StoreOp::Read, source))?
            .ok_or(Error::UnknownTrack)
    }

    pub(crate) fn track_uri(&self, uri: &str) -> Result<Track> {
        let connection = self.0.lock();
        let mut query = connection
            .prepare_cached("SELECT * FROM documents WHERE uri = ?1")
            .map_err(|source| Error::store(StoreOp::Read, source))?;

        query
            .query_row([uri], read)
            .optional()
            .map_err(|source| Error::store(StoreOp::Read, source))?
            .ok_or(Error::UnknownTrack)
    }

    pub(crate) fn kept_track_uri(&self, uri: &str) -> Result<Track> {
        let revision = self.revision();
        let mut kept = self.3.lock();

        if let Some(kept) = kept
            .as_ref()
            .filter(|kept| kept.revision == revision && kept.uri == uri)
        {
            return Ok(kept.track.clone());
        }

        let track = self.track_uri(uri)?;

        *kept = Some(KeptTrack {
            uri: uri.to_owned(),
            revision,
            track: track.clone(),
        });
        Ok(track)
    }

    pub(crate) fn tracks_at(&self, uris: &[String]) -> Result<Vec<Track>> {
        self.each_in_holds(
            uris,
            "SELECT * FROM documents WHERE uri = ?1",
            |query, uri| query.query_row([uri], read),
        )
    }

    pub(crate) fn tracks_held_at(&self, uris: &[String]) -> Result<Vec<Option<Track>>> {
        self.each_in_may_hold(
            uris,
            "SELECT * FROM documents WHERE uri = ?1",
            |query, uri| query.query_row([uri], read),
        )
    }

    pub(crate) fn ids_held_at(&self, uris: &[String]) -> Result<Vec<Option<u64>>> {
        self.each_in_may_hold(
            uris,
            "SELECT id FROM documents WHERE uri = ?1",
            |query, uri| query.query_row([uri], |row| row.get::<_, i64>(0).map(|id| id as u64)),
        )
    }

    pub(crate) fn tracks_by_id(&self, ids: &[u64]) -> Result<Vec<Track>> {
        self.each_in_holds(ids, "SELECT * FROM documents WHERE id = ?1", |query, id| {
            query.query_row([*id as i64], read)
        })
    }

    fn each_in_holds<Key, Row>(
        &self,
        keys: &[Key],
        sql: &str,
        asked: impl FnMut(&mut CachedStatement<'_>, &Key) -> rusqlite::Result<Row>,
    ) -> Result<Vec<Row>> {
        self.each_in_may_hold(keys, sql, asked)?
            .into_iter()
            .map(|row| row.ok_or(Error::UnknownTrack))
            .collect()
    }

    fn each_in_may_hold<Key, Row>(
        &self,
        keys: &[Key],
        sql: &str,
        mut asked: impl FnMut(&mut CachedStatement<'_>, &Key) -> rusqlite::Result<Row>,
    ) -> Result<Vec<Option<Row>>> {
        let mut rows = Vec::with_capacity(keys.len());

        for held in keys.chunks(ROWS_READ_PER_HOLD) {
            let connection = self.0.lock();
            let mut query = connection
                .prepare_cached(sql)
                .map_err(|source| Error::store(StoreOp::Read, source))?;

            for key in held {
                rows.push(
                    asked(&mut query, key)
                        .optional()
                        .map_err(|source| Error::store(StoreOp::Read, source))?,
                );
            }
        }
        Ok(rows)
    }

    pub(crate) fn favourite(&self, id: u64, favourite: bool) -> Result<()> {
        self.0
            .lock()
            .execute(
                "UPDATE documents SET favourite = ?2 WHERE id = ?1",
                params![id as i64, favourite],
            )
            .map_err(|source| Error::store(StoreOp::Write, source))?;
        Ok(())
    }

    #[cfg(test)]
    pub(crate) fn save_queue(&self, ids: &[u64], at: u32, position_ms: u64) -> Result<()> {
        self.save_queue_of(ZoneId::FIRST, ids, at, position_ms)
    }

    #[cfg(test)]
    pub(crate) fn save_place(&self, row: u32, position_ms: u64) -> Result<()> {
        self.save_place_of(ZoneId::FIRST, row, Reached::At(position_ms))
    }

    #[cfg(test)]
    pub(crate) fn resume(&self) -> Result<(Vec<u64>, u32, u64)> {
        self.resume_of(ZoneId::FIRST)
    }

    #[cfg(test)]
    pub(crate) fn save_queue_of(
        &self,
        zone: ZoneId,
        ids: &[u64],
        at: u32,
        position_ms: u64,
    ) -> Result<()> {
        let arranged = Arranged {
            row: at as usize,
            ..Arranged::in_play_order(ids.iter().copied().map(KeptRow::Document))
        };
        self.save_rows_of(zone, &arranged, Reached::At(position_ms))
    }

    pub(crate) fn save_rows_of(
        &self,
        zone: ZoneId,
        arranged: &Arranged<KeptRow>,
        reached: Reached,
    ) -> Result<()> {
        let kept = QueueKept::of(zone);
        let mut connection = self.0.lock();

        let transaction = connection
            .transaction()
            .map_err(|source| Error::store(StoreOp::Write, source))?;

        let position_ms = match reached {
            Reached::At(position_ms) => position_ms,
            Reached::StillOpening => reached_before_opening(
                &transaction,
                zone,
                arranged.rows.get(arranged.row).map(|laid| laid.row.song()),
            )
            .map_err(|source| Error::store(StoreOp::Read, source))?,
        };

        transaction
            .execute(kept.cleared, [zone.get()])
            .map_err(|source| Error::store(StoreOp::Write, source))?;
        transaction
            .execute(SERVED_ROWS_CLEARED, [zone.get()])
            .map_err(|source| Error::store(StoreOp::Write, source))?;

        let mut insert_document = transaction
            .prepare_cached(kept.row)
            .map_err(|source| Error::store(StoreOp::Write, source))?;
        let mut insert_served = transaction
            .prepare_cached(
                "INSERT INTO served_rows
                     (zone, position, uri, title, artist, album, track, duration_ms, format, cover, rate, loaded)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)",
            )
            .map_err(|source| Error::store(StoreOp::Write, source))?;

        for (position, laid) in arranged.rows.iter().enumerate() {
            let loaded = laid.loaded as i64;

            match &laid.row {
                KeptRow::Document(id) => insert_document.execute(params![
                    zone.get(),
                    position as i64,
                    *id as i64,
                    loaded,
                ]),
                KeptRow::Served(served) => insert_served.execute(params![
                    zone.get(),
                    position as i64,
                    served.song.uri,
                    served.song.title,
                    served.song.artist,
                    served.song.album,
                    served.song.track,
                    served
                        .song
                        .duration_ms
                        .map(|length| length.min(i64::MAX as u64) as i64),
                    served.song.format,
                    served.song.cover,
                    served.rate,
                    loaded,
                ]),
            }
            .map_err(|source| Error::store(StoreOp::Write, source))?;
        }

        drop(insert_document);
        drop(insert_served);
        transaction
            .execute(
                kept.arranged,
                params![
                    zone.get(),
                    arranged.row as i64,
                    position_ms.min(i64::MAX as u64) as i64,
                    arranged.shuffle,
                    arranged.repeat.code(),
                    arranged.next.map(|next| next.first() as i64),
                    arranged.next.map(|next| next.last() as i64),
                ],
            )
            .map_err(|source| Error::store(StoreOp::Write, source))?;
        transaction
            .commit()
            .map_err(|source| Error::store(StoreOp::Write, source))
    }

    pub(crate) fn save_place_of(&self, zone: ZoneId, row: u32, reached: Reached) -> Result<()> {
        let connection = self.0.lock();

        let position_ms = match reached {
            Reached::At(position_ms) => position_ms,
            Reached::StillOpening => reached_at_the_row_kept(&connection, zone, row)
                .map_err(|source| Error::store(StoreOp::Read, source))?,
        };

        connection
            .execute(
                QueueKept::of(zone).place,
                params![zone.get(), row, position_ms.min(i64::MAX as u64) as i64],
            )
            .map_err(|source| Error::store(StoreOp::Write, source))?;
        Ok(())
    }

    pub(crate) fn keep_served_rate_of(&self, zone: ZoneId, row: u32, rate: u32) -> Result<()> {
        self.0
            .lock()
            .execute(
                "UPDATE served_rows SET rate = ?3 WHERE zone = ?1 AND position = ?2",
                params![zone.get(), row, rate],
            )
            .map_err(|source| Error::store(StoreOp::Write, source))?;
        Ok(())
    }

    #[cfg(test)]
    pub(crate) fn resume_of(&self, zone: ZoneId) -> Result<(Vec<u64>, u32, u64)> {
        let (arranged, position) = self.resume_rows_of(zone)?;
        let at = arranged.row as u32;
        let ids = arranged
            .rows
            .into_iter()
            .filter_map(|laid| match laid.row {
                KeptRow::Document(id) => Some(id),
                KeptRow::Served(_) => None,
            })
            .collect();
        Ok((ids, at, position))
    }

    pub(crate) fn resume_rows_of(&self, zone: ZoneId) -> Result<(Arranged<KeptRow>, u64)> {
        let kept = QueueKept::of(zone);
        let connection = self.0.lock();

        let mut query = connection
            .prepare(kept.rows)
            .map_err(|source| Error::store(StoreOp::Read, source))?;

        let mut rows: Vec<(i64, Laid<KeptRow>)> = query
            .query_map([zone.get()], |row| {
                Ok((
                    row.get(0)?,
                    Laid {
                        row: KeptRow::Document(row.get::<_, i64>(1)? as u64),
                        loaded: row.get::<_, i64>(2)?.max(0) as usize,
                    },
                ))
            })
            .map_err(|source| Error::store(StoreOp::Read, source))?
            .collect::<rusqlite::Result<_>>()
            .map_err(|source| Error::store(StoreOp::Read, source))?;
        let mut served = connection
            .prepare(
                "SELECT position, uri, title, artist, album, track, duration_ms, format, cover, rate, coalesce(loaded, position)
                 FROM served_rows WHERE zone = ?1",
            )
            .map_err(|source| Error::store(StoreOp::Read, source))?;

        rows.extend(
            served
                .query_map([zone.get()], |row| {
                    Ok((
                        row.get(0)?,
                        Laid {
                            row: KeptRow::Served(KeptServed {
                                song: ServedSong {
                                    uri: row.get(1)?,
                                    title: row.get(2)?,
                                    artist: row.get(3)?,
                                    album: row.get(4)?,
                                    track: row.get(5)?,
                                    duration_ms: row
                                        .get::<_, Option<i64>>(6)?
                                        .map(|length| length.max(0) as u64),
                                    format: row.get(7)?,
                                    cover: row.get(8)?,
                                    favourite: None,
                                    explicit: false,
                                    live: false,
                                    downloads: true,
                                },
                                rate: row.get(9)?,
                            }),
                            loaded: row.get::<_, i64>(10)?.max(0) as usize,
                        },
                    ))
                })
                .map_err(|source| Error::store(StoreOp::Read, source))?
                .collect::<rusqlite::Result<Vec<_>>>()
                .map_err(|source| Error::store(StoreOp::Read, source))?,
        );
        rows.sort_by_key(|(position, _)| *position);

        let place = connection
            .query_row(kept.read_arranged, [zone.get()], |row| {
                Ok(KeptPlace {
                    row_at: row.get(0)?,
                    position_ms: row.get::<_, i64>(1)?.max(0) as u64,
                    shuffle: row.get(2)?,
                    repeat: RepeatMode::from_code(row.get(3)?).unwrap_or_default(),
                    next_first: row.get(4)?,
                    next_last: row.get(5)?,
                })
            })
            .optional()
            .map_err(|source| Error::store(StoreOp::Read, source))?
            .unwrap_or_default();
        let (at, position) = place_among_rows(&connection, zone, place.row_at, place.position_ms)
            .map_err(|source| Error::store(StoreOp::Read, source))?;
        let next = place.next_among(rows.iter().map(|(position, _)| *position));

        Ok((
            Arranged {
                rows: rows.into_iter().map(|(_, laid)| laid).collect(),
                row: at,
                shuffle: place.shuffle,
                repeat: place.repeat,
                next,
            },
            position,
        ))
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct KeptPlace {
    row_at: i64,
    position_ms: u64,
    shuffle: bool,
    repeat: RepeatMode,
    next_first: Option<i64>,
    next_last: Option<i64>,
}

impl KeptPlace {
    fn next_among(&self, positions: impl Iterator<Item = i64>) -> Option<Span> {
        let (Some(first), Some(last)) = (self.next_first, self.next_last) else {
            return None;
        };

        let mut held = positions
            .enumerate()
            .filter(|(_, position)| (first..=last).contains(position))
            .map(|(at, _)| at);

        let opening = held.next()?;
        Some(Span::between(opening, held.last().unwrap_or(opening)))
    }
}

const SERVED_ROWS_CLEARED: &str = "DELETE FROM served_rows WHERE zone = ?1";

fn place_kept(connection: &Connection, zone: ZoneId) -> rusqlite::Result<Option<(i64, u64)>> {
    connection
        .query_row(QueueKept::of(zone).read_place, [zone.get()], |row| {
            Ok((row.get::<_, i64>(0)?, row.get::<_, i64>(1)?.max(0) as u64))
        })
        .optional()
}

fn song_kept_at(
    connection: &Connection,
    zone: ZoneId,
    row_at: i64,
) -> rusqlite::Result<Option<KeptSong>> {
    let document = connection
        .query_row(
            QueueKept::of(zone).track_at,
            params![zone.get(), row_at],
            |row| row.get::<_, i64>(0),
        )
        .optional()?;

    if let Some(id) = document {
        return Ok(Some(KeptSong::Document(id as u64)));
    }
    connection
        .query_row(
            "SELECT uri FROM served_rows WHERE zone = ?1 AND position = ?2",
            params![zone.get(), row_at],
            |row| row.get(0).map(KeptSong::Served),
        )
        .optional()
}

fn reached_before_opening(
    connection: &Connection,
    zone: ZoneId,
    opening: Option<KeptSong>,
) -> rusqlite::Result<u64> {
    let Some((row_at, position_ms)) = place_kept(connection, zone)? else {
        return Ok(0);
    };
    let was = song_kept_at(connection, zone, row_at)?;

    Ok(if was.is_some() && was == opening {
        position_ms
    } else {
        0
    })
}

fn reached_at_the_row_kept(
    connection: &Connection,
    zone: ZoneId,
    row: u32,
) -> rusqlite::Result<u64> {
    Ok(place_kept(connection, zone)?
        .filter(|(row_at, _)| *row_at == i64::from(row))
        .map_or(0, |(_, position_ms)| position_ms))
}

pub(crate) fn forget_served_rows_of(
    connection: &rusqlite::Connection,
    zone: ZoneId,
) -> rusqlite::Result<usize> {
    connection.execute(SERVED_ROWS_CLEARED, [zone.get()])
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct KeptServed {
    pub(crate) song: ServedSong,
    pub(crate) rate: Option<u32>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum KeptRow {
    Document(u64),
    Served(KeptServed),
}

impl KeptRow {
    fn song(&self) -> KeptSong {
        match self {
            Self::Document(id) => KeptSong::Document(*id),
            Self::Served(served) => KeptSong::Served(served.song.uri.clone()),
        }
    }
}

#[derive(Debug, PartialEq, Eq)]
enum KeptSong {
    Document(u64),
    Served(String),
}

pub(crate) struct QueueKept {
    cleared: &'static str,
    row: &'static str,
    place: &'static str,
    arranged: &'static str,
    rows: &'static str,
    pub(crate) read_place: &'static str,
    track_at: &'static str,
    read_arranged: &'static str,
    among: &'static str,
    among_documents: &'static str,
    pub(crate) held: &'static str,
    pub(crate) window: &'static str,
}

impl QueueKept {
    const FIRST: Self = Self {
        cleared: "DELETE FROM queue WHERE ?1 = ?1",
        row: "INSERT INTO queue(position, track, loaded) VALUES (?2, ?3, ?4)",
        place: "INSERT INTO resume(id, row_at, position_ms) VALUES (1, ?2, ?3) ON CONFLICT(id) DO UPDATE SET row_at = excluded.row_at, position_ms = excluded.position_ms",
        arranged: "INSERT INTO resume(id, row_at, position_ms, shuffle, repeat, next_first, next_last) VALUES (1, ?2, ?3, ?4, ?5, ?6, ?7) ON CONFLICT(id) DO UPDATE SET row_at = excluded.row_at, position_ms = excluded.position_ms, shuffle = excluded.shuffle, repeat = excluded.repeat, next_first = excluded.next_first, next_last = excluded.next_last",
        rows: "SELECT position, track, coalesce(loaded, position) FROM queue WHERE ?1 = ?1 ORDER BY position",
        read_place: "SELECT row_at, position_ms FROM resume WHERE id = 1 AND ?1 = ?1",
        track_at: "SELECT track FROM queue WHERE position = ?2 AND ?1 = ?1",
        read_arranged: "SELECT row_at, position_ms, shuffle, repeat, next_first, next_last FROM resume WHERE id = 1 AND ?1 = ?1",
        among: "SELECT (SELECT count(*) FROM queue WHERE position < ?2) + (SELECT count(*) FROM served_rows WHERE zone = ?1 AND position < ?2), EXISTS(SELECT 1 FROM queue WHERE position = ?2) OR EXISTS(SELECT 1 FROM served_rows WHERE zone = ?1 AND position = ?2), (SELECT count(*) FROM queue) + (SELECT count(*) FROM served_rows WHERE zone = ?1)",
        among_documents: "SELECT (SELECT count(*) FROM queue WHERE position < ?2), EXISTS(SELECT 1 FROM queue WHERE position = ?2), (SELECT count(*) FROM queue) WHERE ?1 = ?1",
        held: "SELECT count(*) FROM queue q JOIN documents d ON d.id = q.track WHERE ?1 = ?1",
        window: "FROM queue q JOIN documents d ON d.id = q.track WHERE ?1 = ?1 ORDER BY q.position LIMIT ?2 OFFSET ?3",
    };

    const ANOTHER: Self = Self {
        cleared: "DELETE FROM zone_queue WHERE zone = ?1",
        row: "INSERT INTO zone_queue(zone, position, track, loaded) VALUES (?1, ?2, ?3, ?4)",
        place: "INSERT INTO zone_resume(zone, row_at, position_ms) VALUES (?1, ?2, ?3) ON CONFLICT(zone) DO UPDATE SET row_at = excluded.row_at, position_ms = excluded.position_ms",
        arranged: "INSERT INTO zone_resume(zone, row_at, position_ms, shuffle, repeat, next_first, next_last) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7) ON CONFLICT(zone) DO UPDATE SET row_at = excluded.row_at, position_ms = excluded.position_ms, shuffle = excluded.shuffle, repeat = excluded.repeat, next_first = excluded.next_first, next_last = excluded.next_last",
        rows: "SELECT position, track, coalesce(loaded, position) FROM zone_queue WHERE zone = ?1 ORDER BY position",
        read_place: "SELECT row_at, position_ms FROM zone_resume WHERE zone = ?1",
        track_at: "SELECT track FROM zone_queue WHERE zone = ?1 AND position = ?2",
        read_arranged: "SELECT row_at, position_ms, shuffle, repeat, next_first, next_last FROM zone_resume WHERE zone = ?1",
        among: "SELECT (SELECT count(*) FROM zone_queue WHERE zone = ?1 AND position < ?2) + (SELECT count(*) FROM served_rows WHERE zone = ?1 AND position < ?2), EXISTS(SELECT 1 FROM zone_queue WHERE zone = ?1 AND position = ?2) OR EXISTS(SELECT 1 FROM served_rows WHERE zone = ?1 AND position = ?2), (SELECT count(*) FROM zone_queue WHERE zone = ?1) + (SELECT count(*) FROM served_rows WHERE zone = ?1)",
        among_documents: "SELECT (SELECT count(*) FROM zone_queue WHERE zone = ?1 AND position < ?2), EXISTS(SELECT 1 FROM zone_queue WHERE zone = ?1 AND position = ?2), (SELECT count(*) FROM zone_queue WHERE zone = ?1)",
        held: "SELECT count(*) FROM zone_queue q JOIN documents d ON d.id = q.track WHERE q.zone = ?1",
        window: "FROM zone_queue q JOIN documents d ON d.id = q.track WHERE q.zone = ?1 ORDER BY q.position LIMIT ?2 OFFSET ?3",
    };

    pub(crate) const fn of(zone: ZoneId) -> &'static Self {
        if zone.is_first() {
            &Self::FIRST
        } else {
            &Self::ANOTHER
        }
    }
}

pub(crate) fn place_among_rows(
    connection: &rusqlite::Connection,
    zone: ZoneId,
    row_at: i64,
    position_ms: u64,
) -> rusqlite::Result<(usize, u64)> {
    placed_by(
        connection,
        QueueKept::of(zone).among,
        zone,
        row_at,
        position_ms,
    )
}

pub(crate) fn place_among_documents(
    connection: &rusqlite::Connection,
    zone: ZoneId,
    row_at: i64,
    position_ms: u64,
) -> rusqlite::Result<(usize, u64)> {
    placed_by(
        connection,
        QueueKept::of(zone).among_documents,
        zone,
        row_at,
        position_ms,
    )
}

fn placed_by(
    connection: &rusqlite::Connection,
    among: &str,
    zone: ZoneId,
    row_at: i64,
    position_ms: u64,
) -> rusqlite::Result<(usize, u64)> {
    let (before, standing, rows) =
        connection.query_row(among, params![zone.get(), row_at], |row| {
            Ok((
                row.get::<_, i64>(0)?,
                row.get::<_, bool>(1)?,
                row.get::<_, i64>(2)?,
            ))
        })?;
    let before = usize::try_from(before).unwrap_or_default();
    let last = usize::try_from(rows).unwrap_or_default().saturating_sub(1);

    if standing {
        Ok((before, position_ms))
    } else {
        Ok((before.min(last), 0))
    }
}

pub(crate) fn picture_crc(bytes: &[u8]) -> i64 {
    i64::from(crc32fast::hash(bytes))
}

const fn rating_code(rating: Rating) -> i64 {
    match rating {
        Rating::Unmarked => 0,
        Rating::Explicit => 1,
        Rating::Clean => 2,
    }
}

const fn rating_of(code: i64) -> Rating {
    match code {
        1 => Rating::Explicit,
        2 => Rating::Clean,
        _ => Rating::Unmarked,
    }
}

impl ExploreStore for Catalog {
    fn read_cached(
        &self,
        catalog: &str,
        scheme: &str,
        artist_key: &str,
        earliest_day: i64,
        latest_day: i64,
    ) -> Option<(i64, Vec<Song>)> {
        let connection = self.0.lock();
        let read = (|| -> rusqlite::Result<Option<(i64, Vec<Song>)>> {
            let entry: Option<(i64, i64)> = connection
                .query_row(
                    "SELECT id, day FROM explore_artists
                     WHERE catalog = ?1 AND scheme = ?2 AND artist_key = ?3
                       AND day >= ?4 AND day <= ?5",
                    params![catalog, scheme, artist_key, earliest_day, latest_day],
                    |row| Ok((row.get(0)?, row.get(1)?)),
                )
                .optional()?;
            let Some((artist_id, day)) = entry else {
                return Ok(None);
            };
            let mut query = connection.prepare_cached(
                "SELECT song_id, title, artists, album, disc, track, length_ms,
                        suffix, cover, favourite, rating
                 FROM explore_songs
                 WHERE artist_id = ?1
                 ORDER BY position",
            )?;

            let rows = query.query_map(params![artist_id], |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, Option<String>>(2)?,
                    row.get::<_, Option<String>>(3)?,
                    row.get::<_, Option<i64>>(4)?,
                    row.get::<_, Option<i64>>(5)?,
                    row.get::<_, Option<i64>>(6)?,
                    row.get::<_, Option<String>>(7)?,
                    row.get::<_, Option<String>>(8)?,
                    row.get::<_, Option<i64>>(9)?,
                    row.get::<_, i64>(10)?,
                ))
            })?;
            let mut songs = Vec::new();

            for row in rows {
                let (
                    song_id,
                    title,
                    artists,
                    album,
                    disc,
                    track,
                    length_ms,
                    suffix,
                    cover,
                    favourite,
                    rating,
                ) = row?;
                let Some(id) = Id::new(&song_id) else {
                    continue;
                };

                songs.push(Song {
                    id,
                    title,
                    artists: artists.as_deref().and_then(ArtistNames::read_kept),
                    album,
                    disc: disc.and_then(|value| u32::try_from(value).ok()),
                    track: track.and_then(|value| u32::try_from(value).ok()),
                    length: length_ms
                        .and_then(|value| u64::try_from(value).ok())
                        .map(Duration::from_millis),
                    suffix,
                    cover: cover.as_deref().and_then(Id::new),
                    favourite: favourite.map(|value| value != 0),
                    rating: rating_of(rating),
                });
            }
            Ok(Some((day, songs)))
        })();
        match read {
            Ok(cached) => cached,

            Err(error) => {
                tracing::debug!(%error, "an explore cache entry could not be read");
                None
            }
        }
    }

    fn keep_cached(&self, catalog: &str, scheme: &str, artist_key: &str, day: i64, songs: &[Song]) {
        let mut connection = self.0.lock();

        let written = (|| -> rusqlite::Result<()> {
            let transaction =
                connection.transaction_with_behavior(TransactionBehavior::Immediate)?;

            transaction.execute(
                "DELETE FROM explore_artists
                 WHERE catalog = ?1 AND scheme = ?2 AND artist_key = ?3",
                params![catalog, scheme, artist_key],
            )?;
            transaction.execute(
                "INSERT INTO explore_artists (catalog, scheme, artist_key, day)
                 VALUES (?1, ?2, ?3, ?4)",
                params![catalog, scheme, artist_key, day],
            )?;

            let artist_id = transaction.last_insert_rowid();

            {
                let mut insert = transaction.prepare_cached(
                    "INSERT INTO explore_songs
                        (artist_id, position, song_id, title, artists, album, disc,
                         track, length_ms, suffix, cover, favourite, rating)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13)",
                )?;

                for (position, song) in songs.iter().enumerate() {
                    let length_ms = song
                        .length
                        .and_then(|length| i64::try_from(length.as_millis()).ok());

                    insert.execute(params![
                        artist_id,
                        position as i64,
                        song.id.as_str(),
                        song.title,
                        song.artists.as_ref().map(ArtistNames::kept),
                        song.album,
                        song.disc.map(i64::from),
                        song.track.map(i64::from),
                        length_ms,
                        song.suffix,
                        song.cover.as_ref().map(Id::as_str),
                        song.favourite.map(i64::from),
                        rating_code(song.rating),
                    ])?;
                }
            }
            transaction.commit()
        })();

        if let Err(error) = written {
            tracing::debug!(%error, "an explore cache entry could not be kept");
        }
    }

    fn forget_before(&self, earliest_day: i64, latest_day: i64) {
        let mut connection = self.0.lock();

        let pruned = (|| -> rusqlite::Result<()> {
            let transaction =
                connection.transaction_with_behavior(TransactionBehavior::Immediate)?;

            transaction.execute(
                "DELETE FROM explore_artists WHERE day < ?1 OR day > ?2",
                params![earliest_day, latest_day],
            )?;
            transaction.commit()
        })();

        if let Err(error) = pruned {
            tracing::debug!(%error, "stale explore cache entries could not be pruned");
        }
    }
}

pub(crate) fn read(row: &rusqlite::Row<'_>) -> rusqlite::Result<Track> {
    Ok(Track {
        id: row.get::<_, i64>(0)? as u64,
        uri: row.get(1)?,
        name: row.get(2)?,
        title: row.get(3)?,
        artist: row.get(4)?,
        album: row.get(5)?,
        duration_ms: row.get::<_, i64>(6)? as u64,
        rate: row.get(7)?,
        codec: row.get(8)?,
        favourite: row.get(9)?,
        album_artist: row.get(10)?,
        genre: row.get(11)?,
        date: row.get(12)?,
        track_number: row.get(13)?,
        disc_number: row.get(14)?,
        bits: row.get(15)?,
        channels: row.get(16)?,
        recording: row.get(17)?,
        release: row.get(18)?,
        artist_mbid: row.get(19)?,
        art_revision: row.get::<_, i64>(20)? as u64,
        queue_id: None,
        live: false,
    })
}

#[cfg(test)]
mod tests {
    use std::{
        env, fs,
        time::{SystemTime, UNIX_EPOCH},
    };

    use resonate_core::Volume;

    use super::*;

    fn laid_before(step: &str) -> usize {
        MIGRATIONS
            .iter()
            .position(|laid| *laid == step)
            .expect("a step of the chain")
    }

    #[test]
    fn rescanning_and_reopening_keep_identity_favourites_and_the_saved_place() {
        let unique = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("a clock")
            .as_nanos();
        let path = env::temp_dir().join(format!("resonate-mobile-{unique}.sqlite"));
        let catalog = Catalog::open(&path).expect("a catalog");
        let first = catalog
            .upsert(Track {
                id: 0,
                uri: "content://music/a.flac".into(),
                name: "a.flac".into(),
                title: "A".into(),
                artist: "Artist".into(),
                album: "Album".into(),
                duration_ms: 3000,
                rate: 44100,
                codec: "FLAC".into(),
                favourite: false,
                ..Track::default()
            })
            .expect("an indexed document");

        catalog.favourite(first.id, true).expect("a favourite");

        let rescanned = catalog
            .upsert(Track {
                title: "Renamed".into(),
                ..first.clone()
            })
            .expect("a rescan");

        assert_eq!(first.id, rescanned.id);
        assert!(rescanned.favourite);

        catalog
            .save_queue(&[first.id], 0, 1500)
            .expect("a saved queue");
        catalog
            .save_place(0, 2000)
            .expect("a moved place keeps the queue");
        drop(catalog);

        let reopened = Catalog::open(&path).expect("an existing catalog");

        assert_eq!(
            reopened.resume().expect("a saved place"),
            (vec![first.id], 0, 2000)
        );
        assert_eq!(
            reopened.tracks("Renamed", 0, 100).expect("a search").len(),
            1
        );
        assert_eq!(
            reopened
                .tracks("missing", 0, 100)
                .expect("an empty search")
                .len(),
            0
        );

        drop(reopened);

        let _ = fs::remove_file(path);
    }

    #[test]
    fn a_deleted_listens_id_is_never_handed_to_the_next_listen() {
        let catalog = Catalog::open(Path::new(":memory:")).expect("a catalog");
        let connection = catalog.0.lock();

        connection
            .execute_batch(
                "INSERT INTO listens (track, began, heard_ms) VALUES (NULL, 1, 1000), (NULL, 2, 1000);
                 DELETE FROM listens WHERE id = 2;
                 INSERT INTO listens (track, began, heard_ms) VALUES (NULL, 3, 1000);",
            )
            .expect("listens written and one deleted");

        let newest: i64 = connection
            .query_row("SELECT max(id) FROM listens", [], |row| row.get(0))
            .expect("the newest id");

        assert_eq!(newest, 3);
    }

    #[test]
    fn a_catalog_whose_listens_reused_ids_is_carried_forward_past_what_was_submitted() {
        let unique = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("a clock")
            .as_nanos();
        let path = env::temp_dir().join(format!("resonate-mobile-listens-{unique}.sqlite"));
        let connection = Connection::open(&path).expect("a database");

        connection
            .create_scalar_function(
                "folded",
                1,
                FunctionFlags::SQLITE_UTF8 | FunctionFlags::SQLITE_DETERMINISTIC,
                |context| Ok(resonate_core::folded_letters(&context.get::<String>(0)?)),
            )
            .expect("the fold");
        connection.execute_batch(V1).expect("the first version");
        connection
            .execute_batch(LISTENS_NAME_THEIR_ORIGIN)
            .expect("the second");
        connection
            .execute_batch(
                "INSERT INTO listens (track, began, heard_ms) VALUES (NULL, 1, 1000), (NULL, 2, 1000);
                 INSERT INTO submissions (service, through) VALUES ('listenbrainz', 5);",
            )
            .expect("listens and a mark");
        connection
            .pragma_update(None, "user_version", 2)
            .expect("its stamp");
        drop(connection);

        let opened = Catalog::open(&path).expect("carried forward");
        let held = opened.0.lock();

        held.execute(
            "INSERT INTO listens (track, began, heard_ms) VALUES (NULL, 3, 1000)",
            [],
        )
        .expect("a listen");

        let next: i64 = held
            .query_row("SELECT max(id) FROM listens", [], |row| row.get(0))
            .expect("the newest id");
        let kept: i64 = held
            .query_row(
                "SELECT count(*) FROM listens WHERE id IN (1, 2)",
                [],
                |row| row.get(0),
            )
            .expect("the old rows");

        assert_eq!(next, 6);
        assert_eq!(kept, 2);

        drop(held);
        drop(opened);

        let _ = fs::remove_file(path);
    }

    #[test]
    fn a_catalog_of_before_dates_added_dates_its_rows_by_their_files_and_forgets_a_hearing_with_the_file()
     {
        let unique = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("a clock")
            .as_nanos();
        let path = env::temp_dir().join(format!("resonate-mobile-added-{unique}.sqlite"));
        let connection = Connection::open(&path).expect("a database");

        connection
            .create_scalar_function(
                "folded",
                1,
                FunctionFlags::SQLITE_UTF8 | FunctionFlags::SQLITE_DETERMINISTIC,
                |context| Ok(resonate_core::folded_letters(&context.get::<String>(0)?)),
            )
            .expect("the fold");

        for step in [V1, LISTENS_NAME_THEIR_ORIGIN, LISTENS_NEVER_REUSE_AN_ID] {
            connection.execute_batch(step).expect("an earlier version");
        }

        connection
            .execute_batch(
                "INSERT INTO documents (uri, name, title, artist, album, duration_ms, rate, codec, size, modified)
                 VALUES ('content://music/old.flac', 'old.flac', 'Old', 'A', 'B', 1000, 44100, 'flac', 10, 1700000000123);
                 INSERT INTO documents (uri, name, title, artist, album, duration_ms, rate, codec)
                 VALUES ('content://music/unstamped.flac', 'unstamped.flac', 'Unstamped', 'A', 'B', 1000, 44100, 'flac');
                 INSERT INTO documents (uri, name, title, artist, album, duration_ms, rate, codec, size, modified)
                 VALUES ('content://music/future.flac', 'future.flac', 'Future', 'A', 'B', 1000, 44100, 'flac', 10, 99999999999999)",
            )
            .expect("documents of before");
        connection
            .pragma_update(None, "user_version", 3)
            .expect("its stamp");
        drop(connection);

        let opened = Catalog::open(&path).expect("migrated");

        opened
            .upsert(Track {
                uri: "content://music/new.flac".into(),
                name: "new.flac".into(),
                title: "New".into(),
                ..Track::default()
            })
            .expect("a new document");

        let held = opened.0.lock();
        let added = |uri: &str| -> Option<i64> {
            held.query_row("SELECT added FROM documents WHERE uri = ?1", [uri], |row| {
                row.get(0)
            })
            .expect("a document")
        };
        let now: i64 = held
            .query_row("SELECT unixepoch()", [], |row| row.get(0))
            .expect("a clock");

        assert_eq!(added("content://music/old.flac"), Some(1_700_000_000));
        assert!(added("content://music/unstamped.flac").is_some_and(|at| at > 1_700_000_000));
        assert!(added("content://music/future.flac").is_some_and(|at| at <= now));
        assert!(added("content://music/new.flac").is_some_and(|at| at > 0));

        held.execute_batch(
            "INSERT INTO studies (track, verdict, peak, rms, true_peak, clipped, agreement)
             SELECT id, 'genuine', 0.5, 0.1, 0.5, 0, 'disagrees' FROM documents WHERE name = 'old.flac'",
        )
        .expect("a hearing");

        let heard = || -> Option<String> {
            held.query_row(
                "SELECT agreement FROM studies WHERE track = (SELECT id FROM documents WHERE name = 'old.flac')",
                [],
                |row| row.get(0),
            )
            .expect("a study")
        };

        held.execute(
            "UPDATE documents SET title = 'Older' WHERE name = 'old.flac'",
            [],
        )
        .expect("a retitle");

        let after_retitle = heard();

        held.execute("UPDATE documents SET size = 11 WHERE name = 'old.flac'", [])
            .expect("a changed file");

        let after_change = heard();

        assert_eq!(after_retitle.as_deref(), Some("disagrees"));
        assert_eq!(after_change, None);

        drop(held);
        drop(opened);

        let _ = fs::remove_file(path);
    }

    #[test]
    fn peaks_kept_as_one_moment_are_forgotten_and_peaks_kept_over_moments_stay() {
        let unique = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("a clock")
            .as_nanos();
        let path = env::temp_dir().join(format!("resonate-mobile-moments-{unique}.sqlite"));
        let connection = Connection::open(&path).expect("a database");

        connection
            .create_scalar_function(
                "folded",
                1,
                FunctionFlags::SQLITE_UTF8 | FunctionFlags::SQLITE_DETERMINISTIC,
                |context| Ok(resonate_core::folded_letters(&context.get::<String>(0)?)),
            )
            .expect("the fold");

        let before = laid_before(PEAKS_KEPT_AS_ONE_MOMENT_ARE_MEASURED_AGAIN);

        for step in &MIGRATIONS[..before] {
            connection.execute_batch(step).expect("an earlier version");
        }

        connection
            .execute_batch(
                "INSERT INTO documents (uri, name, title, artist, album, duration_ms, rate, codec, size, modified)
                 VALUES ('content://music/one.flac', 'one.flac', 'One', 'A', 'B', 1000, 44100, 'flac', 10, 1700000000123),
                        ('content://music/many.flac', 'many.flac', 'Many', 'A', 'B', 1000, 44100, 'flac', 10, 1700000000123);
                 INSERT INTO studies (track, verdict, peak, rms, true_peak, clipped, band_peaks)
                 SELECT id, 'genuine', 0.5, 0.1, 0.5, 0,
                        CASE name WHEN 'one.flac' THEN zeroblob(58) ELSE zeroblob(472) END
                   FROM documents",
            )
            .expect("studies of before");
        connection
            .pragma_update(
                None,
                "user_version",
                u32::try_from(before).expect("a count"),
            )
            .expect("its stamp");
        drop(connection);

        let opened = Catalog::open(&path).expect("migrated");
        let held = opened.0.lock();
        let peaks = |name: &str| -> Option<i64> {
            held.query_row(
                "SELECT length(s.band_peaks) FROM studies s JOIN documents d ON d.id = s.track
                  WHERE d.name = ?1",
                [name],
                |row| row.get(0),
            )
            .expect("a study")
        };

        assert_eq!(peaks("one.flac"), None);
        assert_eq!(peaks("many.flac"), Some(472));

        drop(held);
        drop(opened);

        let _ = fs::remove_file(path);
    }

    #[test]
    fn a_catalog_of_before_the_feel_keeps_its_studies_unfelt_and_takes_only_a_key_the_wheel_holds()
    {
        let unique = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("a clock")
            .as_nanos();
        let path = env::temp_dir().join(format!("resonate-mobile-felt-{unique}.sqlite"));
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

        let before = laid_before(STUDIES_KEEP_THE_FEEL_OF_THE_MUSIC);

        for step in &MIGRATIONS[..before] {
            connection.execute_batch(step).expect("an earlier version");
        }

        connection
            .execute_batch(
                "INSERT INTO documents (uri, name, title, artist, album, duration_ms, rate, codec, size, modified)
                 VALUES ('content://music/one.flac', 'one.flac', 'One', 'A', 'B', 1000, 44100, 'flac', 10, 1700000000123);
                 INSERT INTO studies (track, verdict, peak, rms, true_peak, clipped, studied, studied_under)
                 SELECT id, 'genuine', 0.5, 0.1, 0.5, 0, 1, 1 FROM documents",
            )
            .expect("a study of before");
        connection
            .pragma_update(
                None,
                "user_version",
                u32::try_from(before).expect("a count"),
            )
            .expect("its stamp");
        drop(connection);

        let opened = Catalog::open(&path).expect("migrated");
        let held = opened.0.lock();

        let kept: (
            String,
            f64,
            Option<i64>,
            Option<f64>,
            Option<i64>,
            Option<f64>,
        ) = held
            .query_row(
                "SELECT verdict, peak, felt_under, tempo, musical_key, energy FROM studies",
                [],
                |row| {
                    Ok((
                        row.get(0)?,
                        row.get(1)?,
                        row.get(2)?,
                        row.get(3)?,
                        row.get(4)?,
                        row.get(5)?,
                    ))
                },
            )
            .expect("the study of before");
        let no_such_key = held.execute("UPDATE studies SET musical_key = 24", []);
        let felt = held.execute(
            "UPDATE studies SET felt_under = 1, tempo = 126.0, musical_key = 21, key_confidence = 0.7, energy = 0.5",
            [],
        );

        assert_eq!(kept, ("genuine".to_owned(), 0.5, None, None, None, None));
        assert!(no_such_key.is_err());
        assert_eq!(felt.ok(), Some(1));

        drop(held);
        drop(opened);

        let _ = fs::remove_file(path);
    }

    #[test]
    fn a_catalog_of_before_studies_kept_when_they_were_measured_alone_stamps_a_feel_measured_later()
    {
        let unique = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("a clock")
            .as_nanos();
        let path = env::temp_dir().join(format!("resonate-mobile-alone-{unique}.sqlite"));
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

        let before = laid_before(STUDIES_KEEP_WHEN_THEY_WERE_MEASURED_ALONE);

        for step in &MIGRATIONS[..before] {
            connection.execute_batch(step).expect("an earlier version");
        }

        connection
            .execute_batch(
                "INSERT INTO documents (uri, name, title, artist, album, duration_ms, rate, codec, size, modified)
                 VALUES ('content://music/one.flac', 'one.flac', 'One', 'A', 'B', 1000, 44100, 'flac', 10, 1700000000123);
                 INSERT INTO studies (track, verdict, peak, rms, true_peak, clipped, studied, studied_under)
                 SELECT id, 'genuine', 0.5, 0.1, 0.5, 0, 7, 1 FROM documents",
            )
            .expect("a study of before");
        connection
            .pragma_update(
                None,
                "user_version",
                u32::try_from(before).expect("a count"),
            )
            .expect("its stamp");
        drop(connection);

        let opened = Catalog::open(&path).expect("migrated");
        let learnt =
            || -> (u64, i64, Option<i64>) {
                opened
                .0
                .lock()
                .query_row(
                    "SELECT track, coalesce(measured_alone, studied), measured_alone FROM studies",
                    [],
                    |row| Ok((row.get::<_, i64>(0)?.cast_unsigned(), row.get(1)?, row.get(2)?)),
                )
                .expect("the study of before")
            };

        let (track, carried, alone) = learnt();

        opened
            .keep_feel(track, &resonate_core::Feel::default())
            .expect("a feel measured alone");

        let (_, felt_at, felt_alone) = learnt();

        drop(opened);

        let _ = fs::remove_file(path);

        assert_eq!((carried, alone), (7, None));
        assert!(felt_at > 7);
        assert_eq!(felt_alone, Some(felt_at));
    }

    #[test]
    fn a_catalog_of_before_the_marks_gains_them_and_forgets_a_mark_with_the_file() {
        let unique = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("a clock")
            .as_nanos();
        let path = env::temp_dir().join(format!("resonate-mobile-unstudied-{unique}.sqlite"));
        let connection = Connection::open(&path).expect("a database");

        connection
            .create_scalar_function(
                "folded",
                1,
                FunctionFlags::SQLITE_UTF8 | FunctionFlags::SQLITE_DETERMINISTIC,
                |context| Ok(resonate_core::folded_letters(&context.get::<String>(0)?)),
            )
            .expect("the fold");

        for step in &MIGRATIONS[..laid_before(DOCUMENTS_THAT_WILL_NOT_DECODE_ARE_REMEMBERED)] {
            connection.execute_batch(step).expect("an earlier version");
        }

        connection
            .execute_batch(
                "INSERT INTO documents (uri, name, title, artist, album, duration_ms, rate, codec, size, modified)
                 VALUES ('content://music/old.flac', 'old.flac', 'Old', 'A', 'B', 1000, 44100, 'flac', 10, 1700000000123)",
            )
            .expect("a document of before");
        connection
            .pragma_update(
                None,
                "user_version",
                u32::try_from(laid_before(DOCUMENTS_THAT_WILL_NOT_DECODE_ARE_REMEMBERED))
                    .expect("a count"),
            )
            .expect("its stamp");
        drop(connection);

        let opened = Catalog::open(&path).expect("migrated");
        let held = opened.0.lock();
        let marks = || -> i64 {
            held.query_row("SELECT count(*) FROM unstudied", [], |row| row.get(0))
                .expect("a count")
        };

        held.execute(
            "INSERT INTO unstudied (track, under) SELECT id, 2 FROM documents",
            [],
        )
        .expect("a mark");
        held.execute("UPDATE documents SET title = 'Older'", [])
            .expect("a retitle");

        let after_retitle = marks();

        held.execute("UPDATE documents SET modified = 1700000000124", [])
            .expect("a touched file");

        let after_touch = marks();

        assert_eq!(after_retitle, 1);
        assert_eq!(after_touch, 0);

        drop(held);
        drop(opened);

        let _ = fs::remove_file(path);
    }

    #[test]
    fn a_catalog_of_before_the_answers_gains_what_they_need_and_forgets_a_file_identity_with_the_file()
     {
        let unique = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("a clock")
            .as_nanos();
        let path = env::temp_dir().join(format!("resonate-mobile-answers-{unique}.sqlite"));
        let connection = Connection::open(&path).expect("a database");

        connection
            .create_scalar_function(
                "folded",
                1,
                FunctionFlags::SQLITE_UTF8 | FunctionFlags::SQLITE_DETERMINISTIC,
                |context| Ok(resonate_core::folded_letters(&context.get::<String>(0)?)),
            )
            .expect("the fold");

        for step in &MIGRATIONS[..laid_before(ANSWERS_TRAVEL)] {
            connection.execute_batch(step).expect("an earlier version");
        }

        connection
            .execute_batch(
                "INSERT INTO documents (uri, name, title, artist, album, duration_ms, rate, codec, size, modified)
                 VALUES ('content://music/old.flac', 'old.flac', 'Old', 'A', 'B', 1000, 44100, 'flac', 10, 1700000000123);
                 INSERT INTO studies (track, verdict, peak, rms, true_peak, clipped)
                 SELECT id, 'genuine', -1.0, -10.0, -1.0, 0 FROM documents",
            )
            .expect("a document and a study of before");
        connection
            .pragma_update(
                None,
                "user_version",
                u32::try_from(laid_before(ANSWERS_TRAVEL)).expect("a count"),
            )
            .expect("its stamp");
        drop(connection);

        let opened = Catalog::open(&path).expect("migrated");
        let held = opened.0.lock();
        let identified = || -> i64 {
            held.query_row(
                "SELECT count(*) FROM documents WHERE packets IS NOT NULL AND frames IS NOT NULL",
                [],
                |row| row.get(0),
            )
            .expect("a count")
        };
        let unjudged: i64 = held
            .query_row(
                "SELECT count(*) FROM studies WHERE studied_under IS NULL AND studied IS NULL",
                [],
                |row| row.get(0),
            )
            .expect("a count");

        held.execute("UPDATE documents SET packets = 7, frames = 44100", [])
            .expect("an identity");
        held.execute("UPDATE documents SET title = 'Older'", [])
            .expect("a retitle");

        let after_retitle = identified();

        held.execute("UPDATE documents SET modified = 1700000000124", [])
            .expect("a touched file");

        let after_touch = identified();

        assert_eq!(unjudged, 1);
        assert_eq!(after_retitle, 1);
        assert_eq!(after_touch, 0);

        drop(held);
        drop(opened);

        let _ = fs::remove_file(path);
    }

    #[test]
    fn a_catalog_of_before_zones_kept_their_volume_gains_a_full_one_for_each() {
        let unique = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("a clock")
            .as_nanos();
        let path = env::temp_dir().join(format!("resonate-mobile-volumes-{unique}.sqlite"));
        let connection = Connection::open(&path).expect("a database");

        connection
            .create_scalar_function(
                "folded",
                1,
                FunctionFlags::SQLITE_UTF8 | FunctionFlags::SQLITE_DETERMINISTIC,
                |context| Ok(resonate_core::folded_letters(&context.get::<String>(0)?)),
            )
            .expect("the fold");

        for step in &MIGRATIONS[..laid_before(ZONES_KEEP_THEIR_VOLUME)] {
            connection.execute_batch(step).expect("an earlier version");
        }

        connection
            .execute_batch(
                "INSERT INTO zones (id, name, route) VALUES (2, 'Kitchen', 'v1:usb:dac')",
            )
            .expect("a zone of before");
        connection
            .pragma_update(
                None,
                "user_version",
                u32::try_from(laid_before(ZONES_KEEP_THEIR_VOLUME)).expect("a count"),
            )
            .expect("its stamp");
        drop(connection);

        let opened = Catalog::open(&path).expect("migrated");
        let kept = opened.kept_zones().expect("the zones");
        let refused = opened.0.lock().execute("UPDATE zones SET volume = 1.5", []);

        assert_eq!(kept.len(), 1);
        assert_eq!(kept[0].volume, Volume::MAX);
        assert!(refused.is_err());

        drop(opened);

        let _ = fs::remove_file(path);
    }

    #[test]
    fn a_catalog_of_before_zones_kept_a_zone_sing_nothing_along() {
        let unique = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("a clock")
            .as_nanos();
        let path = env::temp_dir().join(format!("resonate-mobile-singing-{unique}.sqlite"));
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

        for step in &MIGRATIONS[..laid_before(ZONES_KEEP_WHETHER_THEY_SING_ALONG)] {
            connection.execute_batch(step).expect("an earlier version");
        }

        connection
            .execute_batch("INSERT INTO zones (id, name, route) VALUES (2, 'Kitchen', '')")
            .expect("a zone of before");
        connection
            .pragma_update(
                None,
                "user_version",
                u32::try_from(laid_before(ZONES_KEEP_WHETHER_THEY_SING_ALONG)).expect("a count"),
            )
            .expect("its stamp");
        drop(connection);

        let opened = Catalog::open(&path).expect("migrated");
        let refused = opened
            .0
            .lock()
            .execute("UPDATE zones SET sing_along = 2", []);

        assert_eq!(opened.kept_zones().expect("the zones").len(), 1);
        assert_eq!(opened.zones_singing_along().expect("none"), Vec::new());
        assert!(refused.is_err());

        drop(opened);

        let _ = fs::remove_file(path);
    }

    #[test]
    fn a_catalog_of_before_shared_playlists_keeps_its_playlists_and_learns_the_flag() {
        let unique = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("a clock")
            .as_nanos();
        let path = env::temp_dir().join(format!("resonate-mobile-shares-{unique}.sqlite"));
        let connection = Connection::open(&path).expect("a database");

        connection
            .create_scalar_function(
                "folded",
                1,
                FunctionFlags::SQLITE_UTF8 | FunctionFlags::SQLITE_DETERMINISTIC,
                |context| Ok(resonate_core::folded_letters(&context.get::<String>(0)?)),
            )
            .expect("the fold");

        for step in &MIGRATIONS[..laid_before(A_PLAYLIST_MAY_BE_SHARED_WITH_OTHER_PEOPLE)] {
            connection.execute_batch(step).expect("an earlier version");
        }

        connection
            .execute(
                "INSERT INTO playlists (name, folded, created) VALUES ('Old', 'old', 5)",
                [],
            )
            .expect("a playlist of before");
        connection
            .pragma_update(
                None,
                "user_version",
                u32::try_from(laid_before(A_PLAYLIST_MAY_BE_SHARED_WITH_OTHER_PEOPLE))
                    .expect("a count"),
            )
            .expect("its stamp");
        drop(connection);

        let opened = Catalog::open(&path).expect("migrated");
        let connection = opened.0.lock();
        let kept: i64 = connection
            .query_row("SELECT count(*) FROM playlists", [], |row| row.get(0))
            .expect("read");
        let flagged: i64 = connection
            .query_row("SELECT count(*) FROM playlist_shares", [], |row| row.get(0))
            .expect("the flag's table");

        assert_eq!((kept, flagged), (1, 0));

        drop(connection);
        drop(opened);
        fs::remove_file(path).ok();
    }

    #[test]
    fn a_catalog_of_before_discographies_were_kept_keeps_its_songs_and_gains_empty_tables() {
        let unique = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("a clock")
            .as_nanos();
        let path = env::temp_dir().join(format!("resonate-mobile-discographies-{unique}.sqlite"));
        let connection = Connection::open(&path).expect("a database");

        connection
            .create_scalar_function(
                "folded",
                1,
                FunctionFlags::SQLITE_UTF8 | FunctionFlags::SQLITE_DETERMINISTIC,
                |context| Ok(resonate_core::folded_letters(&context.get::<String>(0)?)),
            )
            .expect("the fold");

        for step in &MIGRATIONS[..laid_before(ARTISTS_KEEP_THEIR_DISCOGRAPHY)] {
            connection.execute_batch(step).expect("an earlier version");
        }

        connection
            .execute(
                "INSERT INTO documents (uri, name, title, artist, album, duration_ms, rate, codec)
                 VALUES ('content://music/one.flac', 'one.flac', 'One', 'Band', 'Album', 1000, 44100, 'FLAC')",
                [],
            )
            .expect("a song of before");
        connection
            .pragma_update(
                None,
                "user_version",
                u32::try_from(laid_before(ARTISTS_KEEP_THEIR_DISCOGRAPHY)).expect("a count"),
            )
            .expect("its stamp");
        drop(connection);

        let opened = Catalog::open(&path).expect("migrated");
        let connection = opened.0.lock();
        let count = |table: &str| -> i64 {
            connection
                .query_row(&format!("SELECT count(*) FROM {table}"), [], |row| {
                    row.get(0)
                })
                .expect("the table")
        };

        assert_eq!(count("documents"), 1);
        assert_eq!(count("artist_releases"), 0);
        assert_eq!(count("artist_discographies"), 0);
        assert_eq!(count("group_songs"), 0);
        assert_eq!(count("groups_read"), 0);

        drop(connection);
        drop(opened);
        fs::remove_file(path).ok();
    }

    #[test]
    fn a_catalog_of_before_unheld_sleeves_were_kept_keeps_its_discography_and_gains_an_empty_table()
    {
        let unique = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("a clock")
            .as_nanos();
        let path = env::temp_dir().join(format!("resonate-mobile-sleeves-{unique}.sqlite"));
        let connection = Connection::open(&path).expect("a database");

        connection
            .create_scalar_function(
                "folded",
                1,
                FunctionFlags::SQLITE_UTF8 | FunctionFlags::SQLITE_DETERMINISTIC,
                |context| Ok(resonate_core::folded_letters(&context.get::<String>(0)?)),
            )
            .expect("the fold");

        for step in &MIGRATIONS[..laid_before(UNHELD_RELEASES_KEEP_THEIR_SLEEVE)] {
            connection.execute_batch(step).expect("an earlier version");
        }

        connection
            .execute(
                "INSERT INTO artist_releases (artist, release_group, title, kind, released)
                 VALUES ('artist', 'group', 'Lacked', 'Album', '2010')",
                [],
            )
            .expect("a release of before");
        connection
            .pragma_update(
                None,
                "user_version",
                u32::try_from(laid_before(UNHELD_RELEASES_KEEP_THEIR_SLEEVE)).expect("a count"),
            )
            .expect("its stamp");
        drop(connection);

        let opened = Catalog::open(&path).expect("migrated");
        let connection = opened.0.lock();
        let count = |table: &str| -> i64 {
            connection
                .query_row(&format!("SELECT count(*) FROM {table}"), [], |row| {
                    row.get(0)
                })
                .expect("the table")
        };

        assert_eq!(count("artist_releases"), 1);
        assert_eq!(count("unheld_covers"), 0);

        drop(connection);
        drop(opened);
        fs::remove_file(path).ok();
    }

    #[test]
    fn a_catalog_of_before_years_were_kept_keeps_its_listens_and_gains_an_empty_table() {
        let unique = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("a clock")
            .as_nanos();
        let path = env::temp_dir().join(format!("resonate-mobile-wrapped-years-{unique}.sqlite"));
        let connection = Connection::open(&path).expect("a database");

        connection
            .create_scalar_function(
                "folded",
                1,
                FunctionFlags::SQLITE_UTF8 | FunctionFlags::SQLITE_DETERMINISTIC,
                |context| Ok(resonate_core::folded_letters(&context.get::<String>(0)?)),
            )
            .expect("the fold");

        for step in &MIGRATIONS[..laid_before(A_YEAR_OVER_IS_KEPT_AS_IT_WAS_HEARD)] {
            connection.execute_batch(step).expect("an earlier version");
        }

        connection
            .execute(
                "INSERT INTO listens (began, heard_ms) VALUES (1000, 2000)",
                [],
            )
            .expect("a listen of before");
        connection
            .pragma_update(
                None,
                "user_version",
                u32::try_from(laid_before(A_YEAR_OVER_IS_KEPT_AS_IT_WAS_HEARD)).expect("a count"),
            )
            .expect("its stamp");
        drop(connection);

        let opened = Catalog::open(&path).expect("migrated");
        let connection = opened.0.lock();
        let count = |table: &str| -> i64 {
            connection
                .query_row(&format!("SELECT count(*) FROM {table}"), [], |row| {
                    row.get(0)
                })
                .expect("the table")
        };

        assert_eq!(count("listens"), 1);
        assert_eq!(count("wrapped_years"), 0);

        drop(connection);
        drop(opened);
        fs::remove_file(path).ok();
    }

    #[test]
    fn a_catalog_of_before_versions_were_chosen_keeps_its_songs_and_gains_the_table() {
        let unique = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("a clock")
            .as_nanos();
        let path = env::temp_dir().join(format!("resonate-mobile-versions-{unique}.sqlite"));
        let connection = Connection::open(&path).expect("a database");

        connection
            .create_scalar_function(
                "folded",
                1,
                FunctionFlags::SQLITE_UTF8 | FunctionFlags::SQLITE_DETERMINISTIC,
                |context| Ok(resonate_core::folded_letters(&context.get::<String>(0)?)),
            )
            .expect("the fold");

        for step in &MIGRATIONS[..laid_before(A_SONG_PLAYS_THE_VERSION_CHOSEN_FOR_IT)] {
            connection.execute_batch(step).expect("an earlier version");
        }

        for (id, uri) in [(1, "content://song/1"), (2, "content://song/2")] {
            connection
                .execute(
                    "INSERT INTO documents (id, uri, name, title, artist, album, duration_ms, rate, codec)
                     VALUES (?1, ?2, 'slow water.flac', 'Slow Water', 'Example Band', 'Low Tide', 1000, 44100, 'FLAC')",
                    params![id, uri],
                )
                .expect("a song of before");
        }

        connection
            .pragma_update(
                None,
                "user_version",
                u32::try_from(laid_before(A_SONG_PLAYS_THE_VERSION_CHOSEN_FOR_IT))
                    .expect("a count"),
            )
            .expect("its stamp");
        drop(connection);

        let opened = Catalog::open(&path).expect("migrated");
        let connection = opened.0.lock();
        let count = |table: &str| -> i64 {
            connection
                .query_row(&format!("SELECT count(*) FROM {table}"), [], |row| {
                    row.get(0)
                })
                .expect("the table")
        };
        let both = connection.execute(
            "INSERT INTO versions_chosen (track, held, served, chosen) VALUES (1, 2, 'tidal:track/7', 0)",
            [],
        );
        let neither = connection.execute(
            "INSERT INTO versions_chosen (track, held, served, chosen) VALUES (1, NULL, NULL, 0)",
            [],
        );

        connection
            .execute(
                "INSERT INTO versions_chosen (track, held, served, chosen) VALUES (1, 2, NULL, 0)",
                [],
            )
            .expect("a version chosen");
        connection
            .execute("DELETE FROM documents WHERE id = 2", [])
            .expect("the copy forgotten");

        assert_eq!(count("documents"), 1);
        assert!(both.is_err());
        assert!(neither.is_err());
        assert_eq!(count("versions_chosen"), 0);

        drop(connection);
        drop(opened);
        fs::remove_file(path).ok();
    }

    #[test]
    fn a_catalog_of_before_lyrics_were_moved_keeps_its_words_and_holds_a_move_for_each_song() {
        let unique = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("a clock")
            .as_nanos();
        let path = env::temp_dir().join(format!("resonate-mobile-lyrics-ahead-{unique}.sqlite"));
        let connection = Connection::open(&path).expect("a database");

        connection
            .create_scalar_function(
                "folded",
                1,
                FunctionFlags::SQLITE_UTF8 | FunctionFlags::SQLITE_DETERMINISTIC,
                |context| Ok(resonate_core::folded_letters(&context.get::<String>(0)?)),
            )
            .expect("the fold");

        for step in &MIGRATIONS[..laid_before(LYRICS_KEEP_HOW_FAR_AHEAD_THEY_RUN)] {
            connection.execute_batch(step).expect("an earlier version");
        }

        for (id, uri) in [(1, "content://song/1"), (2, "content://song/2")] {
            connection
                .execute(
                    "INSERT INTO documents (id, uri, name, title, artist, album, duration_ms, rate, codec)
                     VALUES (?1, ?2, 'slow water.flac', 'Slow Water', 'Example Band', 'Low Tide', 1000, 44100, 'FLAC')",
                    params![id, uri],
                )
                .expect("a song of before");
            connection
                .execute(
                    "INSERT INTO lyrics (track, text, origin) VALUES (?1, '[00:01.00]la', 'embedded')",
                    [id],
                )
                .expect("its words");
        }

        connection
            .pragma_update(
                None,
                "user_version",
                u32::try_from(laid_before(LYRICS_KEEP_HOW_FAR_AHEAD_THEY_RUN)).expect("a count"),
            )
            .expect("its stamp");
        drop(connection);

        let opened = Catalog::open(&path).expect("migrated");
        let untouched = opened.lyrics_ahead(1).expect("a read");
        let moved = opened
            .nudge_lyrics(2, resonate_library::LyricsAhead::earlier)
            .expect("a move kept");
        let kept = opened.lyrics_ahead(2).expect("a read");
        let words = opened.lyric_text(2).expect("a read");

        opened
            .0
            .lock()
            .execute("DELETE FROM lyrics WHERE track = 2", [])
            .expect("its words forgotten");
        opened
            .0
            .lock()
            .execute("DELETE FROM documents WHERE id = 2", [])
            .expect("the song forgotten");

        let left: i64 = opened
            .0
            .lock()
            .query_row("SELECT count(*) FROM lyrics_ahead", [], |row| row.get(0))
            .expect("the table");

        assert_eq!(untouched, resonate_library::LyricsAhead::ZERO);
        assert_eq!(moved.millis(), resonate_library::LyricsAhead::STEP_MS);
        assert_eq!(kept, moved);
        assert!(words.is_some_and(|(text, _, _)| text.as_deref() == Some("[00:01.00]la")));
        assert_eq!(left, 0);

        drop(opened);
        fs::remove_file(path).ok();
    }

    #[test]
    fn a_song_explored_before_each_artist_was_named_apart_reads_as_its_one_artist() {
        let unique = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("a clock")
            .as_nanos();
        let path = env::temp_dir().join(format!("resonate-mobile-explored-{unique}.sqlite"));
        let connection = Connection::open(&path).expect("a database");
        let before = laid_before(EXPLORED_SONGS_NAME_EACH_ARTIST_APART);

        connection
            .create_scalar_function(
                "folded",
                1,
                FunctionFlags::SQLITE_UTF8 | FunctionFlags::SQLITE_DETERMINISTIC,
                |context| Ok(resonate_core::folded_letters(&context.get::<String>(0)?)),
            )
            .expect("the fold");
        refolding_on(&connection).expect("the refolding function");

        for step in &MIGRATIONS[..before] {
            connection.execute_batch(step).expect("an earlier version");
        }

        connection
            .execute_batch(
                "INSERT INTO explore_artists (id, catalog, scheme, artist_key, day)
                      VALUES (1, 'subsonic', 'subsonic', 'example band', 20000);
                 INSERT INTO explore_songs (artist_id, position, song_id, title, artist)
                      VALUES (1, 0, 's1', 'Slow Water', 'Example Band, Guest');",
            )
            .expect("a song explored before");
        connection
            .pragma_update(
                None,
                "user_version",
                u32::try_from(before).expect("a count"),
            )
            .expect("its stamp");
        drop(connection);

        let opened = Catalog::open(&path).expect("migrated");
        let (_, songs) = opened
            .read_cached("subsonic", "subsonic", "example band", 20000, 20000)
            .expect("the song kept");
        let two = ArtistNames::of(["Ada", "Grace"]);

        opened.keep_cached(
            "subsonic",
            "subsonic",
            "ada",
            20000,
            &[Song {
                artists: two.clone(),
                ..Song::only(Id::new("s2").expect("an id"))
            }],
        );

        let (_, kept) = opened
            .read_cached("subsonic", "subsonic", "ada", 20000, 20000)
            .expect("the song kept");

        assert_eq!(songs[0].artists, ArtistNames::one("Example Band, Guest"));
        assert_eq!(kept[0].artists, two);

        drop(opened);
        fs::remove_file(path).ok();
    }

    #[test]
    fn a_catalog_of_before_renderers_were_tried_keeps_its_songs_and_gains_the_table() {
        let unique = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("a clock")
            .as_nanos();
        let path = env::temp_dir().join(format!("resonate-mobile-renderers-{unique}.sqlite"));
        let connection = Connection::open(&path).expect("a database");

        connection
            .create_scalar_function(
                "folded",
                1,
                FunctionFlags::SQLITE_UTF8 | FunctionFlags::SQLITE_DETERMINISTIC,
                |context| Ok(resonate_core::folded_letters(&context.get::<String>(0)?)),
            )
            .expect("the fold");

        for step in &MIGRATIONS[..laid_before(RENDERERS_KEEP_WHAT_THEY_PLAYED)] {
            connection.execute_batch(step).expect("an earlier version");
        }

        connection
            .execute(
                "INSERT INTO documents (id, uri, name, title, artist, album, duration_ms, rate, codec)
                 VALUES (1, 'content://song/1', 'slow water.flac', 'Slow Water', 'Example Band', 'Low Tide', 1000, 44100, 'FLAC')",
                [],
            )
            .expect("a song of before");
        connection
            .pragma_update(
                None,
                "user_version",
                u32::try_from(laid_before(RENDERERS_KEEP_WHAT_THEY_PLAYED)).expect("a count"),
            )
            .expect("its stamp");
        drop(connection);

        let opened = Catalog::open(&path).expect("migrated");
        let connection = opened.0.lock();
        let count = |table: &str| -> i64 {
            connection
                .query_row(&format!("SELECT count(*) FROM {table}"), [], |row| {
                    row.get(0)
                })
                .expect("the table")
        };

        assert_eq!(count("documents"), 1);
        assert_eq!(count("renderers_learnt"), 0);

        drop(connection);
        drop(opened);
        fs::remove_file(path).ok();
    }

    #[test]
    fn a_catalog_of_before_listens_were_read_by_time_keeps_them_and_answers_a_read_off_the_index() {
        let unique = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("a clock")
            .as_nanos();
        let path = env::temp_dir().join(format!("resonate-mobile-listens-by-time-{unique}.sqlite"));
        let connection = Connection::open(&path).expect("a database");

        connection
            .create_scalar_function(
                "folded",
                1,
                FunctionFlags::SQLITE_UTF8 | FunctionFlags::SQLITE_DETERMINISTIC,
                |context| Ok(resonate_core::folded_letters(&context.get::<String>(0)?)),
            )
            .expect("the fold");

        for step in &MIGRATIONS[..laid_before(LISTENS_ARE_READ_BY_WHEN_THEY_BEGAN)] {
            connection.execute_batch(step).expect("an earlier version");
        }

        connection
            .execute(
                "INSERT INTO listens (began, heard_ms) VALUES (1000, 2000)",
                [],
            )
            .expect("a listen of before");
        connection
            .pragma_update(
                None,
                "user_version",
                u32::try_from(laid_before(LISTENS_ARE_READ_BY_WHEN_THEY_BEGAN)).expect("a count"),
            )
            .expect("its stamp");
        drop(connection);

        let opened = Catalog::open(&path).expect("migrated");
        let connection = opened.0.lock();
        let kept: i64 = connection
            .query_row("SELECT sum(heard_ms) FROM listens", [], |row| row.get(0))
            .expect("the listen");
        let plan: String = connection
            .query_row(
                "EXPLAIN QUERY PLAN SELECT id FROM listens WHERE began >= 1 AND began < 2",
                [],
                |row| row.get(3),
            )
            .expect("a plan");

        drop(connection);
        drop(opened);
        std::fs::remove_file(&path).ok();

        assert_eq!(kept, 2000);
        assert!(plan.contains("listens_by_when"), "read by {plan}");
    }

    #[test]
    fn a_catalog_of_before_songs_were_found_by_their_isrc_keeps_its_rows_and_answers_by_it() {
        let folder =
            std::env::temp_dir().join(format!("resonate-isrc-step-{}", std::process::id()));

        std::fs::create_dir_all(&folder).expect("a folder");

        let path = folder.join("documents.sqlite");
        let connection = Connection::open(&path).expect("a database");

        connection
            .create_scalar_function(
                "folded",
                1,
                FunctionFlags::SQLITE_UTF8 | FunctionFlags::SQLITE_DETERMINISTIC,
                |context| Ok(resonate_core::folded_letters(&context.get::<String>(0)?)),
            )
            .expect("the fold");

        for step in &MIGRATIONS[..laid_before(DOCUMENTS_ARE_FOUND_BY_THEIR_ISRC)] {
            connection.execute_batch(step).expect("an earlier version");
        }

        connection
            .execute(
                "INSERT INTO documents (uri, name, title, artist, album, duration_ms, rate, codec, isrc)
                 VALUES ('content://music/one.flac', 'one.flac', 'One', 'Band', 'Album', 200000, 44100, 'FLAC', 'USRC17607839')",
                [],
            )
            .expect("a song of before");
        connection
            .pragma_update(
                None,
                "user_version",
                u32::try_from(laid_before(DOCUMENTS_ARE_FOUND_BY_THEIR_ISRC)).expect("a count"),
            )
            .expect("its stamp");
        drop(connection);

        let opened = Catalog::open(&path).expect("migrated");
        let indexed: i64 = opened
            .0
            .lock()
            .query_row(
                "SELECT count(*) FROM sqlite_master WHERE type = 'index' AND name = 'documents_by_isrc'",
                [],
                |row| row.get(0),
            )
            .expect("the schema reads");

        assert_eq!(indexed, 1);
        assert_eq!(opened.tracks("One", 0, 10).expect("the rows").len(), 1);

        let _ = std::fs::remove_dir_all(&folder);
    }

    #[test]
    fn a_catalog_of_before_albums_kept_their_songs_keeps_its_rows_and_owes_each_matched_album_a_read()
     {
        let unique = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("a clock")
            .as_nanos();
        let path = env::temp_dir().join(format!("resonate-mobile-release-songs-{unique}.sqlite"));
        let release = "11111111-1111-4111-8111-111111111111";
        let connection = Connection::open(&path).expect("a database");

        connection
            .create_scalar_function(
                "folded",
                1,
                FunctionFlags::SQLITE_UTF8 | FunctionFlags::SQLITE_DETERMINISTIC,
                |context| Ok(resonate_core::folded_letters(&context.get::<String>(0)?)),
            )
            .expect("the fold");

        for step in &MIGRATIONS[..laid_before(ALBUMS_KEEP_THE_SONGS_OF_THEIR_RELEASE)] {
            connection.execute_batch(step).expect("an earlier version");
        }

        connection
            .execute(
                "INSERT INTO documents (uri, name, title, artist, album, duration_ms, rate, codec)
                 VALUES ('content://music/one.flac', 'one.flac', 'One', 'Band', 'Album', 1000, 44100, 'FLAC')",
                [],
            )
            .expect("a song of before");

        let key: String = connection
            .query_row(
                "SELECT album_key FROM documents WHERE uri = 'content://music/one.flac'",
                [],
                |row| row.get(0),
            )
            .expect("its album");

        connection
            .execute(
                "INSERT INTO album_art (album_key, release) VALUES (?1, ?2)",
                rusqlite::params![key, release],
            )
            .expect("an album matched before");
        connection
            .pragma_update(
                None,
                "user_version",
                u32::try_from(laid_before(ALBUMS_KEEP_THE_SONGS_OF_THEIR_RELEASE))
                    .expect("a count"),
            )
            .expect("its stamp");
        drop(connection);

        let opened = Catalog::open(&path).expect("migrated");

        assert_eq!(opened.tracks("One", 0, 10).expect("the rows").len(), 1);
        assert!(
            opened
                .album_songs_not_held(&key)
                .expect("nothing kept yet")
                .is_empty()
        );
        assert_eq!(
            opened.release_not_yet_read(&key).expect("a release owed"),
            resonate_core::Mbid::new(release).ok()
        );

        drop(opened);

        let _ = fs::remove_file(path);
    }

    #[test]
    fn rows_read_across_several_holds_keep_the_order_asked() {
        let catalog = Catalog::open(Path::new(":memory:")).expect("a catalog");
        let songs = (0..ROWS_READ_PER_HOLD * 2 + 3)
            .map(|at| {
                catalog
                    .upsert(Track {
                        uri: format!("content://music/{at}.flac"),
                        name: format!("{at}.flac"),
                        title: format!("{at}"),
                        ..Track::default()
                    })
                    .expect("an indexed document")
            })
            .rev()
            .collect::<Vec<_>>();
        let uris = songs
            .iter()
            .map(|song| song.uri.clone())
            .collect::<Vec<_>>();
        let ids = songs.iter().map(|song| song.id).collect::<Vec<_>>();

        let read = catalog.tracks_at(&uris).expect("rows by uri");
        let numbered = catalog.ids_held_at(&uris).expect("ids by uri");
        let found = catalog.tracks_by_id(&ids).expect("rows by id");

        assert_eq!(read.iter().map(|song| song.id).collect::<Vec<_>>(), ids);
        assert_eq!(numbered, ids.iter().copied().map(Some).collect::<Vec<_>>());
        assert_eq!(
            found
                .iter()
                .map(|song| song.uri.clone())
                .collect::<Vec<_>>(),
            uris
        );
        assert_eq!(
            catalog
                .ids_held_at(&["content://music/none.flac".into()])
                .expect("an answer"),
            [None]
        );
    }

    #[test]
    fn a_place_still_opening_keeps_the_moment_kept_for_its_song_and_another_song_starts_at_its_beginning()
     {
        let catalog = Catalog::open(Path::new(":memory:")).expect("a catalog");
        let ids = ["a", "b", "c"].map(|name| {
            catalog
                .upsert(Track {
                    uri: format!("content://music/{name}.flac"),
                    name: format!("{name}.flac"),
                    title: name.to_uppercase(),
                    rate: 44100,
                    codec: "FLAC".into(),
                    ..Track::default()
                })
                .expect("a document")
                .id
        });
        let kitchen = ZoneId::new(2).expect("a zone");

        catalog
            .keep_zone(&crate::zoning::KeptZone {
                id: kitchen,
                name: "Kitchen".into(),
                route: String::new(),
                volume: Volume::MAX,
                speed: resonate_core::PlaybackSpeed::NORMAL,
                renderer: None,
            })
            .expect("a kept zone");

        let moved = [ids[2], ids[0], ids[1]];
        let opening = |row| Arranged {
            row,
            ..Arranged::in_play_order(moved.map(KeptRow::Document))
        };

        for zone in [ZoneId::FIRST, kitchen] {
            catalog
                .save_queue_of(zone, &ids, 1, 500)
                .expect("a saved queue");
            catalog
                .save_rows_of(zone, &opening(2), Reached::StillOpening)
                .expect("rows saved while their song opens");

            let same_song = catalog.resume_of(zone).expect("read");

            catalog
                .save_rows_of(zone, &opening(0), Reached::StillOpening)
                .expect("rows saved while another song opens");

            let another_song = catalog.resume_of(zone).expect("read");

            catalog
                .save_queue_of(zone, &ids, 1, 500)
                .expect("a saved queue");
            catalog
                .save_place_of(zone, 1, Reached::StillOpening)
                .expect("the row kept while it opens");

            let same_row = catalog.resume_of(zone).expect("read");

            catalog
                .save_place_of(zone, 2, Reached::StillOpening)
                .expect("another row kept while it opens");

            let another_row = catalog.resume_of(zone).expect("read");

            assert_eq!(same_song, (moved.to_vec(), 2, 500));
            assert_eq!(another_song, (moved.to_vec(), 0, 0));
            assert_eq!(same_row, (ids.to_vec(), 1, 500));
            assert_eq!(another_row, (ids.to_vec(), 2, 0));
        }
    }

    fn kept_rows(arranged: &Arranged<KeptRow>) -> Vec<(KeptRow, usize)> {
        arranged
            .rows
            .iter()
            .map(|laid| (laid.row.clone(), laid.loaded))
            .collect()
    }

    #[test]
    fn a_catalog_of_before_queues_kept_their_order_resumes_them_in_play_order_unshuffled() {
        let unique = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("a clock")
            .as_nanos();
        let path = env::temp_dir().join(format!("resonate-mobile-arranged-{unique}.sqlite"));
        let step = laid_before(QUEUES_KEEP_THEIR_SHUFFLE_LIST_ORDER_AND_ROWS_PLAYED_NEXT);
        let connection = Connection::open(&path).expect("a database");

        connection
            .create_scalar_function(
                "folded",
                1,
                FunctionFlags::SQLITE_UTF8 | FunctionFlags::SQLITE_DETERMINISTIC,
                |context| Ok(resonate_core::folded_letters(&context.get::<String>(0)?)),
            )
            .expect("the fold");

        for laid in &MIGRATIONS[..step] {
            connection.execute_batch(laid).expect("an earlier version");
        }

        connection
            .execute_batch(
                "INSERT INTO documents (id, uri, name, title, artist, album, duration_ms, rate, codec)
                     VALUES (7, 'content://a/7', '7', '7', '', '', 0, 44100, 'FLAC'),
                            (8, 'content://a/8', '8', '8', '', '', 0, 44100, 'FLAC'),
                            (9, 'content://a/9', '9', '9', '', '', 0, 44100, 'FLAC');
                 INSERT INTO queue VALUES (0, 7), (1, 8), (3, 9);
                 INSERT INTO resume VALUES (1, 1, 2500);
                 INSERT INTO served_rows (zone, position, uri, title) VALUES (1, 2, 'subsonic:track/x', 'X');
                 INSERT INTO zones (id, name) VALUES (2, 'Kitchen');
                 INSERT INTO zone_queue VALUES (2, 0, 9), (2, 1, 7);
                 INSERT INTO zone_resume VALUES (2, 1, 900);",
            )
            .expect("queues of before");
        connection
            .pragma_update(None, "user_version", u32::try_from(step).expect("a count"))
            .expect("its stamp");
        drop(connection);

        let kitchen = ZoneId::new(2).expect("a zone");

        let opened = Catalog::open(&path).expect("migrated");
        let (first, first_at) = opened
            .resume_rows_of(ZoneId::FIRST)
            .expect("the first queue");
        let (other, other_at) = opened.resume_rows_of(kitchen).expect("the kitchen's queue");

        assert_eq!(
            kept_rows(&first)
                .into_iter()
                .map(|(row, loaded)| (
                    match row {
                        KeptRow::Document(id) => id,
                        KeptRow::Served(_) => 0,
                    },
                    loaded
                ))
                .collect::<Vec<_>>(),
            vec![(7, 0), (8, 1), (0, 2), (9, 3)]
        );
        assert_eq!(
            (first.row, first.shuffle, first.repeat, first.next, first_at),
            (1, false, RepeatMode::Off, None, 2500)
        );
        assert_eq!(
            kept_rows(&other),
            vec![(KeptRow::Document(9), 0), (KeptRow::Document(7), 1)]
        );
        assert_eq!(
            (other.row, other.shuffle, other.repeat, other.next, other_at),
            (1, false, RepeatMode::Off, None, 900)
        );

        let shuffled = Arranged {
            rows: vec![
                Laid {
                    row: KeptRow::Document(9),
                    loaded: 2,
                },
                Laid {
                    row: KeptRow::Document(7),
                    loaded: 0,
                },
                Laid {
                    row: KeptRow::Document(8),
                    loaded: 1,
                },
            ],
            row: 1,
            shuffle: true,
            repeat: RepeatMode::Track,
            next: Some(Span::one(2)),
        };

        opened
            .save_rows_of(kitchen, &shuffled, Reached::At(1200))
            .expect("a shuffled queue saved");
        opened
            .save_place_of(kitchen, 2, Reached::At(300))
            .expect("a later place");

        let (kept, at) = opened.resume_rows_of(kitchen).expect("the shuffled queue");

        assert_eq!(kept_rows(&kept), kept_rows(&shuffled));
        assert_eq!(
            (kept.row, kept.shuffle, kept.repeat, kept.next, at),
            (2, true, RepeatMode::Track, Some(Span::one(2)), 300)
        );

        drop(opened);

        let _ = fs::remove_file(path);
    }

    #[test]
    fn the_fresh_schema_matches_v1_migrated_through_every_step() {
        assert_eq!(
            FRESH_FOR_VERSION,
            MIGRATIONS.len(),
            "FRESH_FOR_VERSION and catalog_fresh.sql must be refreshed when a migration is appended"
        );

        let migrated = Connection::open_in_memory().expect("an in-memory database");

        migrated
            .create_scalar_function(
                "folded",
                1,
                FunctionFlags::SQLITE_UTF8 | FunctionFlags::SQLITE_DETERMINISTIC,
                |context| Ok(resonate_core::folded_letters(&context.get::<String>(0)?)),
            )
            .expect("folded registers");
        migrated
            .create_scalar_function(
                "served",
                2,
                FunctionFlags::SQLITE_UTF8 | FunctionFlags::SQLITE_DETERMINISTIC,
                |context| {
                    Ok(crate::offering::served_as(
                        &context.get::<String>(0)?,
                        &context.get::<String>(1)?,
                    )
                    .is_some())
                },
            )
            .expect("served registers");
        refolding_on(&migrated).expect("refolding registers");

        for step in MIGRATIONS {
            migrated.execute_batch(step).expect("every step applies");
        }

        let fresh = Catalog::open(Path::new(":memory:")).expect("a fresh catalog");
        let fresh_conn = fresh.0.lock();

        let schema_of = |connection: &Connection| -> Vec<(String, String, String, String)> {
            connection
                .prepare(
                    "SELECT type, name, tbl_name, sql FROM sqlite_schema
                      WHERE sql IS NOT NULL ORDER BY type, name",
                )
                .and_then(|mut statement| {
                    statement
                        .query_map([], |row| {
                            Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?))
                        })?
                        .collect()
                })
                .expect("sqlite_schema reads back")
        };

        assert_eq!(schema_of(&fresh_conn), schema_of(&migrated));

        let sequence_of = |connection: &Connection| -> Vec<(String, i64)> {
            connection
                .prepare("SELECT name, seq FROM sqlite_sequence ORDER BY name")
                .and_then(|mut statement| {
                    statement
                        .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?
                        .collect()
                })
                .expect("sqlite_sequence reads back")
        };

        assert_eq!(sequence_of(&fresh_conn), sequence_of(&migrated));
    }

    #[test]
    fn rows_played_next_follow_the_rows_left_when_a_kept_row_is_gone() {
        let catalog = Catalog::open(Path::new(":memory:")).expect("a catalog");

        catalog
            .0
            .lock()
            .execute_batch(
                "PRAGMA foreign_keys = OFF;
                 INSERT INTO queue (position, track, loaded) VALUES (0, 7, 0), (2, 9, 2), (3, 10, 3);
                 INSERT INTO resume (id, row_at, position_ms, shuffle, next_first, next_last) VALUES (1, 3, 40, 0, 1, 2);",
            )
            .expect("a queue whose second row went");

        let (kept, at) = catalog.resume_rows_of(ZoneId::FIRST).expect("the queue");

        assert_eq!(kept.rows.len(), 3);
        assert_eq!(kept.row, 2);
        assert_eq!(kept.next, Some(Span::one(1)));
        assert_eq!(at, 40);
    }
}

#[cfg(test)]
#[path = "catalog_released_tests.rs"]
mod released;
