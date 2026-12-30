use resonate_core::RecordingKey;
use rusqlite::{Connection, Transaction, TransactionBehavior, functions::FunctionFlags};

use crate::{Error, Result, SchemaFingerprint, StoreOp, relevance, store};

const UNSTAMPED: u32 = 0;

const FRESH: &str = include_str!("schema_fresh.sql");

const FRESH_FOR_FINGERPRINT: SchemaFingerprint = SchemaFingerprint(0xd2d4_1c86);

const REFOLDED_KEY: &str = "refolded_key";

const RECORDINGS_ARE_KEYED_BY_THE_WORDS_OF_THEIR_NAMES: &str = "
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

CREATE TEMP TABLE refolded AS
    SELECT rowid AS id, path, recording AS was, refolded_key(recording) AS recording, anew
      FROM removal_marks WHERE recording LIKE 'named:%';
DELETE FROM removal_marks WHERE rowid IN (
    SELECT older.id FROM temp.refolded older
      JOIN temp.refolded newer ON newer.path = older.path AND newer.recording = older.recording
       AND (older.anew, newer.id) > (newer.anew, older.id));
UPDATE removal_marks SET recording = '#' || rowid
 WHERE rowid IN (SELECT id FROM temp.refolded WHERE recording <> was);
UPDATE removal_marks
   SET recording = (SELECT r.recording FROM temp.refolded r WHERE r.id = removal_marks.rowid)
 WHERE rowid IN (SELECT id FROM temp.refolded WHERE recording <> was);
DROP TABLE temp.refolded;
UPDATE removal_marks SET anew = 0
 WHERE anew = 1 AND EXISTS (
    SELECT 1 FROM removal_marks earlier
     WHERE earlier.recording = removal_marks.recording AND earlier.anew = 1
       AND earlier.rowid < removal_marks.rowid);
";

const A_PLAYLIST_MAY_BE_SHARED_WITH_OTHER_PEOPLE: &str = "
CREATE TABLE playlist_shares (
    playlist_id INTEGER NOT NULL,
    created     INTEGER NOT NULL,
    editable    INTEGER NOT NULL,
    PRIMARY KEY (playlist_id, created)
) STRICT;
";

const A_YEAR_OVER_IS_KEPT_AS_IT_WAS_HEARD: &str = "
CREATE TABLE wrapped_years (
    year   INTEGER PRIMARY KEY,
    frozen INTEGER NOT NULL,
    review BLOB NOT NULL
) STRICT;
";

const TRACKS_KEEP_THEIR_CONTENT_ADVISORY: &str = "
ALTER TABLE tracks ADD COLUMN explicit INTEGER CHECK (explicit IN (0, 1));
UPDATE tracks SET probe_again = 1;
";

const RELEASES_ARE_READ_IN_THE_ORDER_THEY_WERE_ANSWERED: &str = "
CREATE INDEX albums_by_answered ON albums(answered)
    WHERE mbid IS NOT NULL AND release_title IS NOT NULL AND pressing_fit IS NULL;
";

const TRACKS_KEEP_THEIR_COMPOSER: &str = "
ALTER TABLE tracks ADD COLUMN composer TEXT;
UPDATE tracks SET composer = (SELECT value FROM kept_tags
 WHERE kept_tags.track_id = tracks.id AND kept_tags.field = 'composer');
CREATE INDEX tracks_by_composer ON tracks(composer) WHERE composer IS NOT NULL;
UPDATE tracks SET probe_again = 1;
";

const MIGRATIONS: &[&str] = &[
    LISTENS_NAME_THEIR_ORIGIN,
    SONGS_RECEIVED_NAME_THEIR_RECORDING,
    SONGS_LEARNT_UNTIMED_ARE_LEARNT_AGAIN,
    A_RUN_KEEPS_THE_SHEET_LINES_IT_REPLACED,
    A_MODELS_EDITS_ARE_OFFERED_TO_THE_WINDOW,
    A_STUDY_KEEPS_WHERE_THE_MUSIC_SOUNDS,
    A_RELEASE_KEEPS_ITS_CREDIT,
    RELEASES_LANDED_WITHOUT_THEIR_CREDIT_ARE_ASKED_AGAIN,
    AN_UNHELD_LISTEN_KEEPS_WHAT_IT_WAS,
    A_SONG_RECEIVED_GOES_WITH_ITS_FILE,
    A_STUDY_KEEPS_WHERE_ITS_PEAKS_GATHER,
    A_ZONE_KEEPS_ITS_OWN_QUEUE,
    PEAKS_KEPT_AS_ONE_MOMENT_ARE_MEASURED_AGAIN,
    A_SONG_DELETED_HERE_IS_REMEMBERED,
    A_PLAYLIST_REMEMBERS_THE_LINK_IT_CAME_FROM,
    A_PROFILE_IS_FOLLOWED_WHOLE,
    A_PLAYLIST_MAY_BE_SHARED_WITH_OTHER_PEOPLE,
    A_YEAR_OVER_IS_KEPT_AS_IT_WAS_HEARD,
    TRACKS_KEEP_THEIR_CONTENT_ADVISORY,
    RECEIVED_SONGS_KEEP_THEIR_SPELLING,
    SONGS_KEPT_FROM_A_SERVICE,
    KEPT_SONGS_KEEP_THEIR_PICTURE,
    TRACKS_ARE_READ_IN_FORMAT_ORDER_OFF_AN_INDEX,
    A_KEPT_SONG_IS_ASKED_FOR_ITS_PICTURE_ONCE,
    HIDDEN_TRACKS_ARE_LISTED_OFF_AN_INDEX,
    A_BLANK_TAG_NAMES_NO_ALBUM_OR_ARTIST,
    A_SONG_PLAYS_THE_VERSION_CHOSEN_FOR_IT,
    THE_ARTISTS_ARE_FOLDED_AGAIN_ONCE,
    AN_UNHELD_LISTEN_NEVER_REUSES_ITS_ID,
    THE_PATHS_A_REMOVAL_OR_A_MOVE_LOOKS_UP_ARE_INDEXED,
    A_LOSSY_SONG_WAITS_TO_BE_REPLACED,
    SMALL_COVERS_ARE_ASKED_FOR_A_LARGER_ONE,
    WHERE_A_LOSSLESS_COPY_WAS_LOOKED_FOR_IS_KEPT,
    A_SONG_DELETED_EVERYWHERE_WAITS_TO_BE_TOLD,
    ANSWERS_ARE_READ_IN_THE_ORDER_THEY_WERE_TAKEN,
    A_KEPT_SONG_IS_LOOKED_UP_BY_A_PIECE_OF_A_WORD,
    A_LYRIC_LET_GO_IS_SWEPT_BY_ITS_KEY,
    A_SONG_KEEPS_ITS_VERSIONS_BESIDE_IT,
    A_KEEP_CAN_NAME_ITS_STREAMED_SONG,
    EXPLORE_SEARCHES_ARE_KEPT,
    EXPLORE_COVERS_ARE_KEPT,
    COVERS_FOUND_BEYOND_THE_LIBRARY_ARE_KEPT,
    AN_ARRIVAL_WAITS_FOR_ITS_MOVE_TO_BE_WEIGHED,
    A_REMOVAL_UNDER_WAY_IS_KEPT_UNTIL_SETTLED,
    RELEASES_ARE_READ_IN_THE_ORDER_THEY_WERE_ANSWERED,
    RECORDINGS_ARE_KEYED_BY_THE_WORDS_OF_THEIR_NAMES,
    FILES_ARE_LISTED_LARGEST_FIRST_OFF_AN_INDEX,
    A_PEAK_MEASURED_IN_PLAYING_IS_KEPT,
    A_ZONE_KEEPS_ITS_SPEED,
    A_STUDY_KEEPS_THE_FEEL_OF_THE_MUSIC,
    NEW_RELEASES_ARE_LOOKED_FOR,
    A_PLACE_IN_A_SONG_IS_KEPT,
    A_ZONE_KEEPS_ITS_SING_ALONG,
    A_STUDY_KEEPS_WHEN_IT_WAS_MEASURED_ALONE,
    TRACKS_ARE_READ_MOST_PLAYED_THEN_IN_ALBUM_ORDER_OFF_AN_INDEX,
    STUDIES_ARE_NARROWED_BY_THEIR_FEEL_OFF_AN_INDEX,
    TRACKS_ARE_READ_IN_THE_ORDER_OF_THEIR_ALBUMS_NAMES_OFF_AN_INDEX,
    A_COLLABORATION_IS_CREDITED_TO_ITS_ARTISTS,
    A_KEPT_SONG_NAMES_EACH_ARTIST_APART,
    A_PICTURE_IS_KEPT_APART_FROM_THE_ROW_IT_PICTURES,
    A_QUEUE_KEEPS_ITS_REPEAT,
    TRACKS_KEEP_THEIR_COMPOSER,
];

const A_QUEUE_KEEPS_ITS_REPEAT: &str = "
ALTER TABLE resume ADD COLUMN repeat INTEGER CHECK (repeat BETWEEN 0 AND 2);
";

const A_PICTURE_IS_KEPT_APART_FROM_THE_ROW_IT_PICTURES: &str = "
CREATE TABLE artist_portraits (
    artist_id INTEGER PRIMARY KEY REFERENCES artists(id) ON DELETE CASCADE,
    format    INTEGER,
    portrait  BLOB NOT NULL
) STRICT;

INSERT INTO artist_portraits (artist_id, format, portrait)
SELECT id, portrait_format, portrait FROM artists WHERE portrait IS NOT NULL;

ALTER TABLE artists DROP COLUMN portrait;
ALTER TABLE artists DROP COLUMN portrait_format;

CREATE TABLE album_covers (
    album_id INTEGER PRIMARY KEY REFERENCES albums(id) ON DELETE CASCADE,
    format   INTEGER,
    art      BLOB NOT NULL
) STRICT;

INSERT INTO album_covers (album_id, format, art)
SELECT id, cover_format, cover_art FROM albums WHERE cover_art IS NOT NULL;

DROP TRIGGER albums_print_their_cover_when_added;
DROP TRIGGER albums_print_their_cover_when_changed;

ALTER TABLE albums DROP COLUMN cover_art;
ALTER TABLE albums DROP COLUMN cover_format;

CREATE TRIGGER albums_print_their_cover_when_kept AFTER INSERT ON album_covers
     BEGIN
         UPDATE albums
            SET cover_print = length(new.art) || ':' || hex(substr(new.art, 1, 256))
          WHERE id = new.album_id;
     END;

CREATE TRIGGER albums_print_their_cover_when_changed AFTER UPDATE ON album_covers
     BEGIN
         UPDATE albums SET cover_print = NULL
          WHERE id = old.album_id AND old.album_id IS NOT new.album_id;
         UPDATE albums
            SET cover_print = length(new.art) || ':' || hex(substr(new.art, 1, 256))
          WHERE id = new.album_id;
     END;

CREATE TRIGGER albums_print_their_cover_when_let_go AFTER DELETE ON album_covers
     BEGIN
         UPDATE albums SET cover_print = NULL WHERE id = old.album_id;
     END;
";

const A_KEPT_SONG_NAMES_EACH_ARTIST_APART: &str = "
ALTER TABLE kept_songs RENAME COLUMN artist TO artists;
ALTER TABLE explore_songs RENAME COLUMN artist TO artists;
";

const TRACKS_ARE_READ_IN_THE_ORDER_OF_THEIR_ALBUMS_NAMES_OFF_AN_INDEX: &str = "
ALTER TABLE tracks ADD COLUMN album_filed TEXT;

UPDATE tracks SET album_filed = (
    SELECT coalesce(a.tagged_sort, a.release_title, a.title) FROM albums a
     WHERE a.id = tracks.album_id
);

CREATE TRIGGER tracks_file_their_album_when_added AFTER INSERT ON tracks
    BEGIN
        UPDATE tracks SET album_filed = (
            SELECT coalesce(a.tagged_sort, a.release_title, a.title) FROM albums a
             WHERE a.id = new.album_id
        )
        WHERE id = new.id;
    END;

CREATE TRIGGER tracks_file_their_album_when_placed AFTER UPDATE OF album_id ON tracks
    BEGIN
        UPDATE tracks SET album_filed = (
            SELECT coalesce(a.tagged_sort, a.release_title, a.title) FROM albums a
             WHERE a.id = new.album_id
        )
        WHERE id = new.id;
    END;

CREATE TRIGGER albums_file_their_tracks_when_named AFTER UPDATE OF
        title, release_title, tagged_sort ON albums
    WHEN old.title IS NOT new.title
      OR old.release_title IS NOT new.release_title
      OR old.tagged_sort IS NOT new.tagged_sort
    BEGIN
        UPDATE tracks
           SET album_filed = coalesce(new.tagged_sort, new.release_title, new.title)
         WHERE album_id = new.id;
    END;

CREATE INDEX tracks_by_album_name ON tracks(album_filed COLLATE NOCASE, album_id, disc_number,
                                            track_number);
";

const A_COLLABORATION_IS_CREDITED_TO_ITS_ARTISTS: &str = "
CREATE TABLE collaborations (
    artist_id INTEGER PRIMARY KEY REFERENCES artists(id) ON DELETE CASCADE
) STRICT;
UPDATE settle_owed SET owed = 1;
";

const STUDIES_ARE_NARROWED_BY_THEIR_FEEL_OFF_AN_INDEX: &str = "
CREATE INDEX track_studies_by_feel ON track_studies(track_id, musical_key, tempo, energy);
";

const TRACKS_ARE_READ_MOST_PLAYED_THEN_IN_ALBUM_ORDER_OFF_AN_INDEX: &str = "
CREATE INDEX tracks_by_plays_then_album ON tracks(plays DESC, album_id, disc_number, track_number,
                                                  title_filed COLLATE NOCASE);
";

const A_STUDY_KEEPS_WHEN_IT_WAS_MEASURED_ALONE: &str = "
ALTER TABLE track_studies ADD COLUMN measured_alone INTEGER;
DROP INDEX track_studies_by_studied;
CREATE INDEX track_studies_by_learnt
    ON track_studies(studied_under, coalesce(measured_alone, studied));
";

const A_ZONE_KEEPS_ITS_SING_ALONG: &str = "
ALTER TABLE zones ADD COLUMN sing_along INTEGER CHECK (sing_along IN (0, 1));
";

const A_PLACE_IN_A_SONG_IS_KEPT: &str = "
CREATE TABLE bookmarks (
    id       INTEGER PRIMARY KEY,
    track_id INTEGER NOT NULL REFERENCES tracks(id) ON DELETE CASCADE,
    at       INTEGER NOT NULL CHECK (at >= 0),
    name     TEXT,
    made     INTEGER NOT NULL
) STRICT;
CREATE INDEX bookmarks_by_track ON bookmarks(track_id, at);
";

const NEW_RELEASES_ARE_LOOKED_FOR: &str = "
CREATE TABLE new_releases_asked (
    artist_id INTEGER PRIMARY KEY REFERENCES artists(id) ON DELETE CASCADE,
    asked     INTEGER NOT NULL
) STRICT;
CREATE TABLE new_releases (
    release_group  TEXT PRIMARY KEY,
    artist_id      INTEGER NOT NULL REFERENCES artists(id) ON DELETE CASCADE,
    title          TEXT NOT NULL,
    kind           TEXT,
    first_released TEXT NOT NULL,
    found          INTEGER NOT NULL,
    told           INTEGER,
    offered        INTEGER,
    dismissed      INTEGER
) STRICT;
CREATE INDEX new_releases_by_artist ON new_releases(artist_id);
";

const A_ZONE_KEEPS_ITS_SPEED: &str = "
ALTER TABLE zones ADD COLUMN speed INTEGER CHECK (speed BETWEEN 50 AND 200);
ALTER TABLE zones ADD COLUMN pitch INTEGER CHECK (pitch IN (0, 1));
";

const A_STUDY_KEEPS_THE_FEEL_OF_THE_MUSIC: &str = "
ALTER TABLE track_studies ADD COLUMN felt_under INTEGER;
ALTER TABLE track_studies ADD COLUMN tempo REAL;
ALTER TABLE track_studies ADD COLUMN musical_key INTEGER CHECK (musical_key BETWEEN 0 AND 23);
ALTER TABLE track_studies ADD COLUMN key_confidence REAL;
ALTER TABLE track_studies ADD COLUMN energy REAL CHECK (energy BETWEEN 0 AND 1);
";

const A_PEAK_MEASURED_IN_PLAYING_IS_KEPT: &str = "
CREATE TABLE measured_peaks (
    track_id  INTEGER PRIMARY KEY REFERENCES tracks(id) ON DELETE CASCADE,
    true_peak REAL NOT NULL,
    measured  INTEGER NOT NULL
) STRICT;
CREATE TRIGGER measured_peaks_forget_a_changed_file
AFTER UPDATE OF file_size, modified, span_frames ON tracks
WHEN old.file_size IS NOT new.file_size
  OR old.modified IS NOT new.modified
  OR old.span_frames IS NOT new.span_frames
BEGIN
    DELETE FROM measured_peaks WHERE track_id = new.id;
END;
";

const FILES_ARE_LISTED_LARGEST_FIRST_OFF_AN_INDEX: &str = "
CREATE INDEX tracks_by_file_size ON tracks(file_size DESC, path);
";

const A_REMOVAL_UNDER_WAY_IS_KEPT_UNTIL_SETTLED: &str = "
CREATE TABLE removals_pending (
    path TEXT PRIMARY KEY,
    why  INTEGER NOT NULL CHECK (why IN (0, 1, 2))
) STRICT;
CREATE TABLE removal_marks (
    path      TEXT NOT NULL,
    recording TEXT NOT NULL,
    anew      INTEGER NOT NULL CHECK (anew IN (0, 1)),
    PRIMARY KEY (path, recording)
) STRICT;
CREATE INDEX removal_marks_by_recording ON removal_marks (recording);
";

const AN_ARRIVAL_WAITS_FOR_ITS_MOVE_TO_BE_WEIGHED: &str = "
CREATE TABLE unsettled_arrivals (
    track_id INTEGER PRIMARY KEY REFERENCES tracks(id) ON DELETE CASCADE
) STRICT;
";

const COVERS_FOUND_BEYOND_THE_LIBRARY_ARE_KEPT: &str = "
CREATE TABLE found_covers (
    id      INTEGER PRIMARY KEY,
    release TEXT NOT NULL UNIQUE,
    kept    INTEGER NOT NULL,
    picture BLOB NOT NULL
) STRICT;
";

const EXPLORE_COVERS_ARE_KEPT: &str = "
CREATE TABLE explore_covers (
    id       INTEGER PRIMARY KEY,
    catalog  TEXT NOT NULL,
    scheme   TEXT NOT NULL,
    named    INTEGER NOT NULL,
    cover    TEXT NOT NULL,
    side     INTEGER NOT NULL,
    day      INTEGER NOT NULL,
    picture  BLOB NOT NULL,
    UNIQUE (catalog, scheme, named, cover, side)
) STRICT;
";

const EXPLORE_SEARCHES_ARE_KEPT: &str = "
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

const A_KEEP_CAN_NAME_ITS_STREAMED_SONG: &str = "
ALTER TABLE kept_songs ADD COLUMN served_catalog TEXT;
ALTER TABLE kept_songs ADD COLUMN served_id TEXT;
ALTER TABLE kept_songs ADD COLUMN served_suffix TEXT;
";

const A_SONG_KEEPS_ITS_VERSIONS_BESIDE_IT: &str = "
CREATE TABLE versions_held (
    track INTEGER NOT NULL REFERENCES tracks(id) ON DELETE CASCADE,
    copy  INTEGER NOT NULL REFERENCES tracks(id) ON DELETE CASCADE,
    PRIMARY KEY (track, copy),
    CHECK (track <> copy)
) STRICT, WITHOUT ROWID;
CREATE INDEX versions_held_by_copy ON versions_held(copy);
INSERT OR IGNORE INTO versions_held (track, copy)
    SELECT track, held FROM versions_chosen WHERE held IS NOT NULL AND held <> track;
DELETE FROM versions_chosen WHERE served IS NOT NULL;
CREATE TABLE versions_kept (
    kept_id  INTEGER PRIMARY KEY REFERENCES kept_songs(id) ON DELETE CASCADE,
    track    INTEGER NOT NULL REFERENCES tracks(id) ON DELETE CASCADE,
    lossless INTEGER NOT NULL
) STRICT;
CREATE INDEX versions_kept_by_track ON versions_kept(track);
";

const ANSWERS_ARE_READ_IN_THE_ORDER_THEY_WERE_TAKEN: &str = "
CREATE INDEX track_studies_by_studied ON track_studies(studied_under, studied);
CREATE INDEX lyrics_kept_by_taken ON lyrics_kept(taken) WHERE text IS NOT NULL;
";

const A_KEPT_SONG_IS_LOOKED_UP_BY_A_PIECE_OF_A_WORD: &str = "
CREATE TABLE discography_songs_numbered (
    id             INTEGER PRIMARY KEY,
    release_group  TEXT NOT NULL,
    recording_mbid TEXT NOT NULL,
    release_mbid   TEXT NOT NULL,
    release_title  TEXT NOT NULL,
    released       TEXT,
    kind           TEXT,
    disc           INTEGER NOT NULL,
    position       INTEGER NOT NULL,
    title          TEXT NOT NULL,
    artist         TEXT NOT NULL,
    length_ms      INTEGER,
    words          TEXT NOT NULL,
    folded         TEXT NOT NULL,
    UNIQUE (release_group, recording_mbid)
) STRICT;
INSERT INTO discography_songs_numbered
       (release_group, recording_mbid, release_mbid, release_title, released, kind, disc,
        position, title, artist, length_ms, words, folded)
SELECT release_group, recording_mbid, release_mbid, release_title, released, kind, disc,
       position, title, artist, length_ms, words, folded
  FROM discography_songs;
DROP TABLE discography_songs;
ALTER TABLE discography_songs_numbered RENAME TO discography_songs;
CREATE INDEX discography_songs_by_recording ON discography_songs(recording_mbid);
CREATE VIRTUAL TABLE discography_songs_fts USING fts5(
         folded, content = 'discography_songs', content_rowid = 'id', tokenize = 'trigram'
     );
INSERT INTO discography_songs_fts (discography_songs_fts) VALUES ('rebuild');
CREATE TRIGGER discography_songs_fts_added AFTER INSERT ON discography_songs BEGIN
         INSERT INTO discography_songs_fts (rowid, folded) VALUES (new.id, new.folded);
     END;
CREATE TRIGGER discography_songs_fts_gone AFTER DELETE ON discography_songs BEGIN
         INSERT INTO discography_songs_fts (discography_songs_fts, rowid, folded)
         VALUES ('delete', old.id, old.folded);
     END;
CREATE TRIGGER discography_songs_fts_refolded AFTER UPDATE OF folded ON discography_songs BEGIN
         INSERT INTO discography_songs_fts (discography_songs_fts, rowid, folded)
         VALUES ('delete', old.id, old.folded);
         INSERT INTO discography_songs_fts (rowid, folded) VALUES (new.id, new.folded);
     END;
";

const A_LYRIC_LET_GO_IS_SWEPT_BY_ITS_KEY: &str = "
CREATE TABLE lyric_keys_let_go (
    path       TEXT NOT NULL,
    span_start INTEGER NOT NULL,
    PRIMARY KEY (path, span_start)
) STRICT, WITHOUT ROWID;
INSERT INTO lyric_keys_let_go (path, span_start)
SELECT path, span_start FROM lyrics_kept
UNION SELECT path, span_start FROM lyrics_refused
UNION SELECT path, span_start FROM lyrics_ahead
EXCEPT SELECT path, span_start FROM tracks;
CREATE TRIGGER lyric_keys_let_go_with_a_track AFTER DELETE ON tracks
     WHEN EXISTS (SELECT 1 FROM lyrics_kept WHERE path = old.path AND span_start = old.span_start)
       OR EXISTS (SELECT 1 FROM lyrics_refused WHERE path = old.path AND span_start = old.span_start)
       OR EXISTS (SELECT 1 FROM lyrics_ahead WHERE path = old.path AND span_start = old.span_start)
     BEGIN
         INSERT INTO lyric_keys_let_go (path, span_start)
         SELECT old.path, old.span_start
          WHERE NOT EXISTS (SELECT 1 FROM lyric_keys_let_go
                             WHERE path = old.path AND span_start = old.span_start);
     END;
CREATE TRIGGER lyric_keys_let_go_as_a_track_moves AFTER UPDATE OF path, span_start ON tracks
     WHEN (old.path IS NOT new.path OR old.span_start IS NOT new.span_start)
      AND (EXISTS (SELECT 1 FROM lyrics_kept WHERE path = old.path AND span_start = old.span_start)
       OR EXISTS (SELECT 1 FROM lyrics_refused WHERE path = old.path AND span_start = old.span_start)
       OR EXISTS (SELECT 1 FROM lyrics_ahead WHERE path = old.path AND span_start = old.span_start))
     BEGIN
         INSERT INTO lyric_keys_let_go (path, span_start)
         SELECT old.path, old.span_start
          WHERE NOT EXISTS (SELECT 1 FROM lyric_keys_let_go
                             WHERE path = old.path AND span_start = old.span_start);
     END;
CREATE TRIGGER lyric_keys_kept_unheld AFTER INSERT ON lyrics_kept
     WHEN NOT EXISTS (SELECT 1 FROM tracks WHERE path = new.path AND span_start = new.span_start)
     BEGIN
         INSERT INTO lyric_keys_let_go (path, span_start)
         SELECT new.path, new.span_start
          WHERE NOT EXISTS (SELECT 1 FROM lyric_keys_let_go
                             WHERE path = new.path AND span_start = new.span_start);
     END;
CREATE TRIGGER lyric_keys_kept_moved_unheld AFTER UPDATE OF path, span_start ON lyrics_kept
     WHEN NOT EXISTS (SELECT 1 FROM tracks WHERE path = new.path AND span_start = new.span_start)
     BEGIN
         INSERT INTO lyric_keys_let_go (path, span_start)
         SELECT new.path, new.span_start
          WHERE NOT EXISTS (SELECT 1 FROM lyric_keys_let_go
                             WHERE path = new.path AND span_start = new.span_start);
     END;
CREATE TRIGGER lyric_keys_refused_unheld AFTER INSERT ON lyrics_refused
     WHEN NOT EXISTS (SELECT 1 FROM tracks WHERE path = new.path AND span_start = new.span_start)
     BEGIN
         INSERT INTO lyric_keys_let_go (path, span_start)
         SELECT new.path, new.span_start
          WHERE NOT EXISTS (SELECT 1 FROM lyric_keys_let_go
                             WHERE path = new.path AND span_start = new.span_start);
     END;
CREATE TRIGGER lyric_keys_refused_moved_unheld AFTER UPDATE OF path, span_start ON lyrics_refused
     WHEN NOT EXISTS (SELECT 1 FROM tracks WHERE path = new.path AND span_start = new.span_start)
     BEGIN
         INSERT INTO lyric_keys_let_go (path, span_start)
         SELECT new.path, new.span_start
          WHERE NOT EXISTS (SELECT 1 FROM lyric_keys_let_go
                             WHERE path = new.path AND span_start = new.span_start);
     END;
CREATE TRIGGER lyric_keys_ahead_unheld AFTER INSERT ON lyrics_ahead
     WHEN NOT EXISTS (SELECT 1 FROM tracks WHERE path = new.path AND span_start = new.span_start)
     BEGIN
         INSERT INTO lyric_keys_let_go (path, span_start)
         SELECT new.path, new.span_start
          WHERE NOT EXISTS (SELECT 1 FROM lyric_keys_let_go
                             WHERE path = new.path AND span_start = new.span_start);
     END;
CREATE TRIGGER lyric_keys_ahead_moved_unheld AFTER UPDATE OF path, span_start ON lyrics_ahead
     WHEN NOT EXISTS (SELECT 1 FROM tracks WHERE path = new.path AND span_start = new.span_start)
     BEGIN
         INSERT INTO lyric_keys_let_go (path, span_start)
         SELECT new.path, new.span_start
          WHERE NOT EXISTS (SELECT 1 FROM lyric_keys_let_go
                             WHERE path = new.path AND span_start = new.span_start);
     END;
";

const A_SONG_DELETED_EVERYWHERE_WAITS_TO_BE_TOLD: &str = "
CREATE TABLE songs_deleted_everywhere (
    id      INTEGER PRIMARY KEY,
    title   TEXT NOT NULL,
    artist  TEXT NOT NULL,
    album   TEXT NOT NULL,
    mbid    TEXT,
    length  INTEGER,
    deleted INTEGER NOT NULL
) STRICT;
";

const SMALL_COVERS_ARE_ASKED_FOR_A_LARGER_ONE: &str = "
CREATE TABLE larger_covers_wanted (
    since INTEGER
) STRICT;
";

const THE_PATHS_A_REMOVAL_OR_A_MOVE_LOOKS_UP_ARE_INDEXED: &str = "
CREATE INDEX wants_by_offered ON wants(offered);
CREATE INDEX retagged_sheets_by_file ON retagged_sheets(file);
CREATE INDEX offered_step_rows_by_path ON offered_step_rows(path);
";

const A_LOSSY_SONG_WAITS_TO_BE_REPLACED: &str = "
CREATE TABLE replacements (
    track_id         INTEGER PRIMARY KEY REFERENCES tracks(id) ON DELETE CASCADE,
    release_track_id INTEGER REFERENCES release_tracks(id) ON DELETE SET NULL,
    asked            INTEGER NOT NULL
) STRICT;
CREATE INDEX replacements_by_release_track ON replacements(release_track_id);
";

const WHERE_A_LOSSLESS_COPY_WAS_LOOKED_FOR_IS_KEPT: &str = "
CREATE TABLE replacements_looked_for (
    track_id         INTEGER PRIMARY KEY REFERENCES tracks(id) ON DELETE CASCADE,
    release_track_id INTEGER REFERENCES release_tracks(id) ON DELETE CASCADE,
    offered_by       TEXT,
    offered_at       TEXT,
    looked           INTEGER NOT NULL
) STRICT;
CREATE INDEX replacements_looked_for_by_release_track
    ON replacements_looked_for(release_track_id);
CREATE TABLE replacements_kept (
    track_id INTEGER PRIMARY KEY REFERENCES tracks(id) ON DELETE CASCADE,
    kept_id  INTEGER NOT NULL REFERENCES kept_songs(id) ON DELETE CASCADE
) STRICT;
CREATE INDEX replacements_kept_by_keep ON replacements_kept(kept_id);
";

const AN_UNHELD_LISTEN_NEVER_REUSES_ITS_ID: &str = "
CREATE TABLE unheld_listens_numbered (
    id            INTEGER PRIMARY KEY AUTOINCREMENT,
    path          TEXT NOT NULL,
    span_start    INTEGER NOT NULL,
    at            INTEGER NOT NULL,
    began         INTEGER,
    heard         INTEGER NOT NULL DEFAULT 0,
    listen_id     INTEGER,
    elsewhere     INTEGER NOT NULL DEFAULT 0,
    origin_device BLOB,
    origin_id     INTEGER
) STRICT;
INSERT INTO unheld_listens_numbered
       (id, path, span_start, at, began, heard, listen_id, elsewhere, origin_device, origin_id)
SELECT rowid, path, span_start, at, began, heard, listen_id, elsewhere, origin_device, origin_id
  FROM unheld_listens;
DROP TABLE unheld_listens;
ALTER TABLE unheld_listens_numbered RENAME TO unheld_listens;
CREATE INDEX unheld_listens_by_path ON unheld_listens(path, span_start);
CREATE INDEX unheld_listens_by_time ON unheld_listens(at);
CREATE TABLE unheld_credited (
    unheld INTEGER PRIMARY KEY,
    listen INTEGER NOT NULL REFERENCES listens(id) ON DELETE CASCADE
) STRICT;
CREATE INDEX unheld_credited_by_listen ON unheld_credited(listen);
";

const THE_ARTISTS_ARE_FOLDED_AGAIN_ONCE: &str = "
CREATE TABLE artists_fold_wanted (
    since INTEGER
) STRICT;
";

const A_SONG_PLAYS_THE_VERSION_CHOSEN_FOR_IT: &str = "
CREATE TABLE versions_chosen (
    track  INTEGER PRIMARY KEY REFERENCES tracks(id) ON DELETE CASCADE,
    held   INTEGER REFERENCES tracks(id) ON DELETE CASCADE,
    served TEXT,
    chosen INTEGER NOT NULL,
    CHECK ((held IS NULL) <> (served IS NULL))
) STRICT;
CREATE INDEX versions_chosen_by_held ON versions_chosen(held) WHERE held IS NOT NULL;
";

const A_BLANK_TAG_NAMES_NO_ALBUM_OR_ARTIST: &str = "
UPDATE tracks SET album_id = NULL
 WHERE album_id IN (SELECT id FROM albums WHERE trim(coalesce(release_title, title)) = '');
UPDATE tracks SET artist_id = NULL
 WHERE artist_id IN (SELECT id FROM artists WHERE trim(name) = '');
UPDATE albums SET artist_id = NULL
 WHERE artist_id IN (SELECT id FROM artists WHERE trim(name) = '');
UPDATE settle_owed SET owed = 1;
";

const HIDDEN_TRACKS_ARE_LISTED_OFF_AN_INDEX: &str = "
CREATE INDEX tracks_hidden ON tracks(title COLLATE NOCASE, id) WHERE hidden = 1;
";

const A_KEPT_SONG_IS_ASKED_FOR_ITS_PICTURE_ONCE: &str = "
ALTER TABLE kept_songs ADD COLUMN picture_asked INTEGER;
";

const TRACKS_ARE_READ_IN_FORMAT_ORDER_OFF_AN_INDEX: &str = "
CREATE INDEX tracks_by_format ON tracks(
    codec IN (1, 2, 5, 10, 11, 12), codec, sample_format, sample_rate, album_id, disc_number,
    track_number
);
";

const KEPT_SONGS_KEEP_THEIR_PICTURE: &str = "
ALTER TABLE kept_songs ADD COLUMN cover TEXT;
";

const RECEIVED_SONGS_KEEP_THEIR_SPELLING: &str = "
ALTER TABLE songs_received ADD COLUMN title TEXT;
ALTER TABLE songs_received ADD COLUMN artist TEXT;
ALTER TABLE songs_received ADD COLUMN album TEXT;
";

const SONGS_KEPT_FROM_A_SERVICE: &str = "
CREATE TABLE kept_songs (
    id       INTEGER PRIMARY KEY,
    source   TEXT NOT NULL,
    video    TEXT NOT NULL,
    title    TEXT NOT NULL,
    artist   TEXT,
    album    TEXT,
    length   INTEGER,
    playlist TEXT,
    place    INTEGER,
    asked    INTEGER NOT NULL,
    landed   TEXT,
    gone     INTEGER NOT NULL DEFAULT 0,
    tried    INTEGER,
    tries    INTEGER NOT NULL DEFAULT 0,
    UNIQUE (source, video, playlist)
) STRICT;
CREATE UNIQUE INDEX kept_songs_alone ON kept_songs (source, video) WHERE playlist IS NULL;
CREATE INDEX kept_songs_by_path ON kept_songs (landed) WHERE landed IS NOT NULL;
CREATE INDEX vault_objects_by_origin ON vault_objects (taken_from);
CREATE INDEX object_deliveries_by_origin ON object_deliveries (taken_from);
";

const STAMPS: [SchemaFingerprint; MIGRATIONS.len() + 1] = stamps();

pub const SCHEMA_FINGERPRINT: SchemaFingerprint = STAMPS[MIGRATIONS.len()];

const FNV_OFFSET_BASIS: u32 = 0x811c_9dc5;

const FNV_PRIME: u32 = 0x0100_0193;

const LISTENS_NAME_THEIR_ORIGIN: &str = "
ALTER TABLE listens ADD COLUMN origin_device BLOB;
ALTER TABLE listens ADD COLUMN origin_id INTEGER;
CREATE UNIQUE INDEX listens_by_origin ON listens(origin_device, origin_id) WHERE origin_device IS NOT NULL;
";

const SONGS_RECEIVED_NAME_THEIR_RECORDING: &str = "
CREATE TABLE songs_received (
    recording TEXT PRIMARY KEY,
    path      TEXT NOT NULL
) STRICT;
CREATE INDEX songs_received_by_path ON songs_received(path);
";

const SONGS_LEARNT_UNTIMED_ARE_LEARNT_AGAIN: &str = "
DELETE FROM discography_songs_read WHERE release_group IN (
    SELECT release_group FROM discography_songs
     GROUP BY release_group
    HAVING count(length_ms) = 0
);
";

const A_RUN_KEEPS_THE_SHEET_LINES_IT_REPLACED: &str = "
CREATE TABLE retagged_sheets (
    sheet TEXT NOT NULL,
    file  TEXT NOT NULL,
    scope INTEGER NOT NULL,
    field TEXT NOT NULL,
    was   TEXT,
    wrote TEXT,
    PRIMARY KEY (sheet, scope, field)
) STRICT, WITHOUT ROWID;
";

const A_MODELS_EDITS_ARE_OFFERED_TO_THE_WINDOW: &str = "
CREATE TABLE offered_steps (
    id             INTEGER PRIMARY KEY,
    edit           INTEGER NOT NULL,
    playlist_id    INTEGER NOT NULL,
    reached        INTEGER NOT NULL,
    first          INTEGER NOT NULL,
    holds          INTEGER NOT NULL,
    leaves         INTEGER NOT NULL,
    left_at        INTEGER,
    name           TEXT NOT NULL,
    was_held       INTEGER NOT NULL,
    created        INTEGER NOT NULL,
    modified       INTEGER NOT NULL,
    played         INTEGER,
    plays          INTEGER NOT NULL,
    pinned         INTEGER,
    kept_order     INTEGER,
    kept_reading   INTEGER,
    queried        INTEGER NOT NULL,
    query_text     TEXT,
    query_sort     INTEGER,
    query_reading  INTEGER,
    query_max_rows INTEGER,
    rows_held      INTEGER NOT NULL,
    row_count      INTEGER NOT NULL
) STRICT;
CREATE TABLE offered_step_rows (
    step        INTEGER NOT NULL REFERENCES offered_steps(id) ON DELETE CASCADE,
    position    INTEGER NOT NULL,
    path        TEXT NOT NULL,
    span_start  INTEGER NOT NULL,
    span_frames INTEGER,
    PRIMARY KEY (step, position)
) STRICT, WITHOUT ROWID;
";

const A_STUDY_KEEPS_WHERE_THE_MUSIC_SOUNDS: &str = "
ALTER TABLE track_studies ADD COLUMN band_levels BLOB;
";

const A_STUDY_KEEPS_WHERE_ITS_PEAKS_GATHER: &str = "
ALTER TABLE track_studies ADD COLUMN band_peaks BLOB;
";

const PEAKS_KEPT_AS_ONE_MOMENT_ARE_MEASURED_AGAIN: &str = "
UPDATE track_studies SET band_peaks = NULL WHERE length(band_peaks) = 58;
";

const A_SONG_DELETED_HERE_IS_REMEMBERED: &str = "
CREATE TABLE songs_deleted (
    recording TEXT PRIMARY KEY,
    deleted   INTEGER NOT NULL
) STRICT;
";

const A_PLAYLIST_REMEMBERS_THE_LINK_IT_CAME_FROM: &str = "
CREATE TABLE playlist_sources (
    playlist_id INTEGER PRIMARY KEY,
    link        TEXT NOT NULL,
    kept        INTEGER NOT NULL,
    refreshed   INTEGER NOT NULL
) STRICT;
";

const A_PROFILE_IS_FOLLOWED_WHOLE: &str = "
CREATE TABLE profile_sources (
    link      TEXT PRIMARY KEY,
    refreshed INTEGER NOT NULL
) STRICT;

CREATE TABLE profile_playlists (
    profile TEXT NOT NULL REFERENCES profile_sources(link) ON DELETE CASCADE,
    page    TEXT NOT NULL,
    PRIMARY KEY (profile, page)
) STRICT;
";

const A_RELEASE_KEEPS_ITS_CREDIT: &str = "
CREATE TABLE release_credits (
    album_id  INTEGER NOT NULL REFERENCES albums(id) ON DELETE CASCADE,
    position  INTEGER NOT NULL,
    name      TEXT NOT NULL,
    joined_by TEXT NOT NULL,
    mbid      TEXT,
    PRIMARY KEY (album_id, position)
) STRICT, WITHOUT ROWID;
";

const RELEASES_LANDED_WITHOUT_THEIR_CREDIT_ARE_ASKED_AGAIN: &str = "
UPDATE albums SET answered = 1
 WHERE answered IS NOT NULL AND mbid IS NOT NULL AND release_title IS NOT NULL
   AND pressing_fit IS NULL
   AND NOT EXISTS (SELECT 1 FROM release_credits c WHERE c.album_id = albums.id);
";

const AN_UNHELD_LISTEN_KEEPS_WHAT_IT_WAS: &str = "
ALTER TABLE unheld_listens ADD COLUMN listen_id INTEGER;
ALTER TABLE unheld_listens ADD COLUMN elsewhere INTEGER NOT NULL DEFAULT 0;
ALTER TABLE unheld_listens ADD COLUMN origin_device BLOB;
ALTER TABLE unheld_listens ADD COLUMN origin_id INTEGER;
";

const A_SONG_RECEIVED_GOES_WITH_ITS_FILE: &str = "
CREATE TRIGGER songs_received_go_with_their_file AFTER DELETE ON tracks
WHEN NOT EXISTS (SELECT 1 FROM tracks WHERE path = old.path)
BEGIN
    DELETE FROM songs_received WHERE path = old.path;
END;
";

const A_ZONE_KEEPS_ITS_OWN_QUEUE: &str = "
CREATE TABLE zones (
    id     INTEGER PRIMARY KEY CHECK (id > 0),
    name   TEXT NOT NULL,
    device TEXT,
    volume REAL
) STRICT;
CREATE TABLE zoned_resume (
    zone       INTEGER PRIMARY KEY CHECK (zone > 0),
    row        INTEGER NOT NULL,
    at         INTEGER NOT NULL,
    shuffle    INTEGER NOT NULL DEFAULT 0,
    taken      INTEGER NOT NULL,
    next_first INTEGER,
    next_last  INTEGER
) STRICT;
INSERT INTO zoned_resume (zone, row, at, shuffle, taken, next_first, next_last)
SELECT 1, row, at, shuffle, taken, next_first, next_last FROM resume;
DROP TABLE resume;
ALTER TABLE zoned_resume RENAME TO resume;
CREATE TABLE zoned_resume_rows (
    zone        INTEGER NOT NULL,
    position    INTEGER NOT NULL,
    uri         TEXT NOT NULL,
    span_start  INTEGER NOT NULL DEFAULT 0,
    span_frames INTEGER,
    PRIMARY KEY (zone, position)
) STRICT, WITHOUT ROWID;
INSERT INTO zoned_resume_rows (zone, position, uri, span_start, span_frames)
SELECT 1, position, uri, span_start, span_frames FROM resume_rows;
DROP TABLE resume_rows;
ALTER TABLE zoned_resume_rows RENAME TO resume_rows;
CREATE INDEX resume_rows_by_uri ON resume_rows(uri);
CREATE TABLE zoned_resume_order (
    zone      INTEGER NOT NULL,
    position  INTEGER NOT NULL,
    loaded_at INTEGER NOT NULL,
    PRIMARY KEY (zone, position)
) STRICT, WITHOUT ROWID;
INSERT INTO zoned_resume_order (zone, position, loaded_at)
SELECT 1, position, loaded_at FROM resume_order;
DROP TABLE resume_order;
ALTER TABLE zoned_resume_order RENAME TO resume_order;
";

const V1: &str = "
CREATE TABLE roots (
    id   INTEGER PRIMARY KEY,
    path TEXT NOT NULL UNIQUE
) STRICT;

CREATE TABLE artists (
    id               INTEGER PRIMARY KEY,
    key              TEXT NOT NULL UNIQUE,
    name             TEXT NOT NULL,
    mbid             TEXT,
    sort_name        TEXT,
    kind             TEXT,
    gender           TEXT,
    country          TEXT,
    area             TEXT,
    began_in         TEXT,
    began            TEXT,
    ended            TEXT,
    has_ended        INTEGER NOT NULL DEFAULT 0,
    disambiguation   TEXT,
    portrait         BLOB,
    portrait_format  INTEGER,
    asked            INTEGER,
    asks             INTEGER NOT NULL DEFAULT 0,
    refusals         INTEGER NOT NULL DEFAULT 0,
    answered         INTEGER,
    favourite        INTEGER,
    releases_unread  INTEGER NOT NULL DEFAULT 0,
    releases_read_to INTEGER NOT NULL DEFAULT 0,
    portrait_asked   INTEGER,
    tagged_sort      TEXT,
    found_elsewhere  INTEGER
) STRICT;

CREATE TABLE albums (
    id              INTEGER PRIMARY KEY,
    title           TEXT NOT NULL,
    release_title   TEXT,
    artist_id       INTEGER REFERENCES artists(id) ON DELETE SET NULL,
    year            INTEGER,
    tagged_tracks   INTEGER,
    cover_art       BLOB,
    cover_format    INTEGER,
    cover_source    INTEGER NOT NULL DEFAULT 0,
    cover_key       TEXT,
    cover_path      TEXT,
    mbid            TEXT,
    release_group   TEXT,
    date            TEXT,
    country         TEXT,
    label           TEXT,
    catalog_number  TEXT,
    barcode         TEXT,
    kind            TEXT,
    disambiguation  TEXT,
    asked           INTEGER,
    asks            INTEGER NOT NULL DEFAULT 0,
    refusals        INTEGER NOT NULL DEFAULT 0,
    answered        INTEGER,
    favourite       INTEGER,
    found_elsewhere INTEGER,
    cover_asked     INTEGER,
    front_cover     INTEGER,
    tagged_sort     TEXT,
    cover_print     TEXT,
    pressing_fit    INTEGER
) STRICT;

CREATE TABLE tracks (
    id                   INTEGER PRIMARY KEY,
    root_id              INTEGER REFERENCES roots(id) ON DELETE CASCADE,
    path                 TEXT NOT NULL,
    span_start           INTEGER NOT NULL DEFAULT 0,
    span_frames          INTEGER,
    title                TEXT NOT NULL,
    artist               TEXT,
    artist_id            INTEGER REFERENCES artists(id) ON DELETE SET NULL,
    album_id             INTEGER REFERENCES albums(id) ON DELETE SET NULL,
    track_number         INTEGER,
    disc_number          INTEGER,
    duration             INTEGER,
    sample_rate          INTEGER NOT NULL,
    channels             INTEGER NOT NULL,
    sample_format        INTEGER NOT NULL,
    codec                INTEGER NOT NULL,
    rg_track_gain        REAL,
    rg_track_peak        REAL,
    rg_album_gain        REAL,
    rg_album_peak        REAL,
    file_size            INTEGER NOT NULL,
    modified             INTEGER NOT NULL,
    sheet_modified       INTEGER,
    added                INTEGER NOT NULL,
    seen                 INTEGER NOT NULL,
    plays                INTEGER NOT NULL DEFAULT 0,
    played               INTEGER,
    mbid                 TEXT,
    artist_mbid          TEXT,
    release_track_mbid   TEXT,
    isrc                 TEXT,
    tagged_title         TEXT,
    tagged_artist        TEXT,
    release_title        TEXT,
    genre                TEXT,
    lyrics               TEXT,
    alternative_of       INTEGER REFERENCES tracks(id) ON DELETE SET NULL,
    vault_key            TEXT,
    vault_path           TEXT,
    favourite            INTEGER,
    asked                INTEGER,
    asks                 INTEGER NOT NULL DEFAULT 0,
    refusals             INTEGER NOT NULL DEFAULT 0,
    answered             INTEGER,
    hidden               INTEGER NOT NULL DEFAULT 0,
    probe_again          INTEGER NOT NULL DEFAULT 0,
    named_by_its_stem    INTEGER NOT NULL DEFAULT 0,
    packets              INTEGER,
    title_sort           TEXT,
    artist_sort          TEXT,
    title_filed          TEXT GENERATED ALWAYS AS (
         CASE WHEN title_sort IS NOT NULL AND title IS tagged_title THEN title_sort ELSE title END
     ) VIRTUAL,
    artist_filed         TEXT,
    title_words          TEXT,
    vault_bits           INTEGER,
    numbered_by_its_stem INTEGER NOT NULL DEFAULT 0,
    file_name            TEXT GENERATED ALWAYS AS (
         replace(path, rtrim(path, replace(path, '/', '')), '')
     ) VIRTUAL,
    track_total          INTEGER,
    walked               TEXT,
    UNIQUE (path, span_start)
) STRICT;

CREATE TABLE album_keys (
    key      TEXT PRIMARY KEY,
    album_id INTEGER NOT NULL REFERENCES albums(id) ON DELETE CASCADE
) STRICT;

CREATE TABLE track_studies (
    track_id       INTEGER PRIMARY KEY REFERENCES tracks(id) ON DELETE CASCADE,
    studied        INTEGER NOT NULL,
    studied_under  INTEGER NOT NULL,
    verdict        TEXT NOT NULL,
    cutoff_hz      INTEGER,
    cutoff_drop    REAL,
    lossy_guess    TEXT,
    upsampled_from INTEGER,
    bits_in_use    INTEGER,
    declared_bits  INTEGER,
    peak           REAL NOT NULL,
    rms            REAL NOT NULL,
    true_peak      REAL NOT NULL,
    loudness       REAL,
    loudness_range REAL,
    dynamic_range  INTEGER,
    clipped        INTEGER NOT NULL,
    mono_as_stereo INTEGER NOT NULL,
    print          TEXT,
    print_length   INTEGER,
    recognised     INTEGER,
    heard_as       TEXT,
    heard_score    INTEGER,
    heard_title    TEXT,
    heard_artist   TEXT,
    agreement      TEXT
) STRICT;

CREATE TABLE playlists (
    id           INTEGER PRIMARY KEY,
    name         TEXT NOT NULL,
    folded       TEXT NOT NULL UNIQUE,
    created      INTEGER NOT NULL,
    modified     INTEGER NOT NULL,
    played       INTEGER,
    plays        INTEGER NOT NULL DEFAULT 0,
    kept_order   INTEGER,
    kept_reading INTEGER,
    pinned       INTEGER
) STRICT;

CREATE TABLE playlist_entries (
    playlist_id INTEGER NOT NULL REFERENCES playlists(id) ON DELETE CASCADE,
    position    INTEGER NOT NULL,
    path        TEXT NOT NULL,
    span_start  INTEGER NOT NULL DEFAULT 0,
    span_frames INTEGER,
    PRIMARY KEY (playlist_id, position)
) STRICT;

CREATE TABLE playlist_queries (
    playlist_id INTEGER PRIMARY KEY REFERENCES playlists(id) ON DELETE CASCADE,
    text        TEXT,
    sort        INTEGER NOT NULL,
    max_rows    INTEGER,
    reading     INTEGER NOT NULL DEFAULT 0
) STRICT;

CREATE TABLE release_tracks (
    id             INTEGER PRIMARY KEY,
    album_id       INTEGER NOT NULL REFERENCES albums(id) ON DELETE CASCADE,
    disc           INTEGER NOT NULL,
    position       INTEGER NOT NULL,
    number         TEXT,
    title          TEXT NOT NULL,
    artist         TEXT,
    recording_mbid TEXT,
    track_mbid     TEXT,
    length_ms      INTEGER,
    isrc           TEXT,
    folded         TEXT NOT NULL,
    track_id       INTEGER REFERENCES tracks(id) ON DELETE SET NULL
) STRICT;

CREATE TABLE release_media (
    album_id INTEGER NOT NULL REFERENCES albums(id) ON DELETE CASCADE,
    position INTEGER NOT NULL,
    format   TEXT,
    title    TEXT,
    PRIMARY KEY (album_id, position)
) STRICT;

CREATE TABLE artist_genres (
    artist_id INTEGER NOT NULL REFERENCES artists(id) ON DELETE CASCADE,
    name      TEXT NOT NULL,
    weight    INTEGER NOT NULL,
    PRIMARY KEY (artist_id, name)
) STRICT;

CREATE TABLE artist_links (
    artist_id INTEGER NOT NULL REFERENCES artists(id) ON DELETE CASCADE,
    relation  INTEGER NOT NULL,
    provider  INTEGER NOT NULL,
    url       TEXT NOT NULL,
    PRIMARY KEY (artist_id, url)
) STRICT;

CREATE TABLE artist_releases (
    artist_id      INTEGER NOT NULL REFERENCES artists(id) ON DELETE CASCADE,
    mbid           TEXT NOT NULL,
    title          TEXT NOT NULL,
    kind           TEXT,
    first_released TEXT,
    folded         TEXT NOT NULL,
    song           TEXT,
    PRIMARY KEY (artist_id, mbid)
) STRICT;

CREATE TABLE album_links (
    album_id INTEGER NOT NULL REFERENCES albums(id) ON DELETE CASCADE,
    relation INTEGER NOT NULL,
    provider INTEGER NOT NULL,
    url      TEXT NOT NULL,
    PRIMARY KEY (album_id, url)
) STRICT;

CREATE TABLE release_track_links (
    release_track_id INTEGER NOT NULL REFERENCES release_tracks(id) ON DELETE CASCADE,
    relation         INTEGER NOT NULL,
    provider         INTEGER NOT NULL,
    url              TEXT NOT NULL,
    PRIMARY KEY (release_track_id, url)
) STRICT;

CREATE TABLE wants (
    id               INTEGER PRIMARY KEY,
    release_track_id INTEGER NOT NULL UNIQUE REFERENCES release_tracks(id) ON DELETE CASCADE,
    wanted           INTEGER NOT NULL,
    tried            INTEGER,
    offered          TEXT,
    misses           INTEGER NOT NULL DEFAULT 0
) STRICT;

CREATE TABLE vault_objects (
    key           TEXT PRIMARY KEY,
    form          INTEGER NOT NULL,
    path          TEXT NOT NULL,
    bytes         INTEGER NOT NULL,
    sample_rate   INTEGER NOT NULL,
    channels      INTEGER NOT NULL,
    sample_format INTEGER NOT NULL,
    frames        INTEGER,
    taken_from    TEXT NOT NULL,
    took          INTEGER NOT NULL,
    was_bytes     INTEGER NOT NULL,
    was_codec     INTEGER NOT NULL,
    encoding      INTEGER NOT NULL,
    validated     INTEGER NOT NULL DEFAULT 0
) STRICT;

CREATE TABLE enrichment (
    id      INTEGER PRIMARY KEY CHECK (id = 1),
    refresh INTEGER NOT NULL DEFAULT 0,
    began   INTEGER NOT NULL
) STRICT;

CREATE TABLE corrections_index (
    id    INTEGER PRIMARY KEY CHECK (id = 1),
    text  TEXT NOT NULL,
    taken INTEGER NOT NULL
) STRICT;

CREATE TABLE corrections_kept (
    device TEXT NOT NULL PRIMARY KEY,
    text   TEXT,
    taken  INTEGER NOT NULL
) STRICT;

CREATE TABLE lyrics_kept (
    path       TEXT NOT NULL,
    span_start INTEGER NOT NULL DEFAULT 0,
    text       TEXT,
    synced     INTEGER NOT NULL DEFAULT 0,
    taken      INTEGER NOT NULL,
    lyricsfile TEXT,
    PRIMARY KEY (path, span_start)
) STRICT;

CREATE TABLE resume (
    id         INTEGER PRIMARY KEY CHECK (id = 1),
    row        INTEGER NOT NULL,
    at         INTEGER NOT NULL,
    shuffle    INTEGER NOT NULL DEFAULT 0,
    taken      INTEGER NOT NULL,
    next_first INTEGER,
    next_last  INTEGER
) STRICT;

CREATE TABLE resume_rows (
    position    INTEGER PRIMARY KEY,
    uri         TEXT NOT NULL,
    span_start  INTEGER NOT NULL DEFAULT 0,
    span_frames INTEGER
) STRICT;

CREATE TABLE resume_order (
    position  INTEGER PRIMARY KEY,
    loaded_at INTEGER NOT NULL
) STRICT;

CREATE TABLE track_credits (
    track_id  INTEGER NOT NULL REFERENCES tracks(id) ON DELETE CASCADE,
    artist_id INTEGER NOT NULL REFERENCES artists(id) ON DELETE CASCADE,
    PRIMARY KEY (track_id, artist_id)
) STRICT;

CREATE TABLE staged_writes (
    path TEXT PRIMARY KEY,
    pid  INTEGER NOT NULL
) STRICT;

CREATE TABLE likenesses (
    picture  TEXT PRIMARY KEY,
    likeness BLOB
) STRICT, WITHOUT ROWID;

CREATE TABLE submissions (
    service TEXT PRIMARY KEY,
    through INTEGER NOT NULL,
    began   INTEGER
) STRICT, WITHOUT ROWID;

CREATE TABLE refused_releases (
    album_id INTEGER NOT NULL REFERENCES albums(id) ON DELETE CASCADE,
    mbid     TEXT NOT NULL,
    PRIMARY KEY (album_id, mbid)
) STRICT, WITHOUT ROWID;

CREATE TABLE passes (
    at    INTEGER NOT NULL,
    heard INTEGER NOT NULL
) STRICT;

CREATE TABLE unheld_listens (
    path       TEXT NOT NULL,
    span_start INTEGER NOT NULL,
    at         INTEGER NOT NULL,
    began      INTEGER,
    heard      INTEGER NOT NULL DEFAULT 0
) STRICT;

CREATE TABLE playlist_plays (
    playlist_id INTEGER NOT NULL,
    at          INTEGER NOT NULL
) STRICT;

CREATE TABLE organised (
    position   INTEGER PRIMARY KEY,
    unit       INTEGER NOT NULL,
    part       INTEGER NOT NULL,
    rows       INTEGER NOT NULL,
    moved_from TEXT NOT NULL,
    moved_to   TEXT NOT NULL
) STRICT;

CREATE TABLE retagged (
    path       TEXT PRIMARY KEY,
    pictured   INTEGER NOT NULL,
    rated      INTEGER,
    picture    BLOB,
    picture_id INTEGER
) STRICT, WITHOUT ROWID;

CREATE TABLE retagged_fields (
    path        TEXT NOT NULL,
    field       TEXT NOT NULL,
    was         TEXT,
    wrote       TEXT,
    wrote_known INTEGER NOT NULL DEFAULT 0,
    PRIMARY KEY (path, field)
) STRICT, WITHOUT ROWID;

CREATE TABLE volumes (
    path TEXT PRIMARY KEY
) STRICT, WITHOUT ROWID;

CREATE TABLE retagged_pictures (
    id      INTEGER PRIMARY KEY,
    picture BLOB NOT NULL
) STRICT;

CREATE TABLE unstudied (
    track_id INTEGER PRIMARY KEY REFERENCES tracks(id) ON DELETE CASCADE,
    under    INTEGER NOT NULL
) STRICT;

CREATE TABLE lyrics_refused (
    path       TEXT NOT NULL,
    span_start INTEGER NOT NULL,
    refused    INTEGER NOT NULL,
    refusals   INTEGER NOT NULL,
    PRIMARY KEY (path, span_start)
) STRICT, WITHOUT ROWID;

CREATE TABLE vault_refused (
    track_id INTEGER PRIMARY KEY REFERENCES tracks(id) ON DELETE CASCADE,
    under    INTEGER NOT NULL
) STRICT;

CREATE TABLE dismissed_releases (
    artist_id INTEGER NOT NULL REFERENCES artists(id) ON DELETE CASCADE,
    mbid      TEXT NOT NULL,
    PRIMARY KEY (artist_id, mbid)
) STRICT, WITHOUT ROWID;

CREATE TABLE loves_told (
    service   TEXT NOT NULL,
    recording TEXT NOT NULL,
    PRIMARY KEY (service, recording)
) STRICT, WITHOUT ROWID;

CREATE TABLE index_refold_wanted (
    since INTEGER
) STRICT;

CREATE TABLE discography_songs (
    release_group  TEXT NOT NULL,
    recording_mbid TEXT NOT NULL,
    release_mbid   TEXT NOT NULL,
    release_title  TEXT NOT NULL,
    released       TEXT,
    kind           TEXT,
    disc           INTEGER NOT NULL,
    position       INTEGER NOT NULL,
    title          TEXT NOT NULL,
    artist         TEXT NOT NULL,
    length_ms      INTEGER,
    words          TEXT NOT NULL,
    folded         TEXT NOT NULL,
    PRIMARY KEY (release_group, recording_mbid)
) STRICT, WITHOUT ROWID;

CREATE TABLE discography_songs_read (
    release_group TEXT PRIMARY KEY,
    read          INTEGER NOT NULL,
    refusals      INTEGER NOT NULL
) STRICT, WITHOUT ROWID;

CREATE TABLE unheld_covers (
    release_group TEXT PRIMARY KEY,
    cover         BLOB,
    asked         INTEGER NOT NULL
) STRICT, WITHOUT ROWID;

CREATE TABLE forgotten_deliveries (
    want_id    INTEGER NOT NULL REFERENCES wants(id) ON DELETE CASCADE,
    taken_from TEXT NOT NULL,
    forgotten  INTEGER NOT NULL,
    PRIMARY KEY (want_id, taken_from)
) STRICT, WITHOUT ROWID;

CREATE TABLE dismissed_missing (
    album_id INTEGER NOT NULL REFERENCES albums(id) ON DELETE CASCADE,
    disc     INTEGER NOT NULL,
    position INTEGER NOT NULL,
    folded   TEXT NOT NULL,
    PRIMARY KEY (album_id, disc, position, folded)
) STRICT, WITHOUT ROWID;

CREATE TABLE listens (
    id        INTEGER PRIMARY KEY AUTOINCREMENT,
    track_id  INTEGER NOT NULL REFERENCES tracks(id) ON DELETE CASCADE,
    at        INTEGER NOT NULL,
    heard     INTEGER NOT NULL DEFAULT 0,
    began     INTEGER,
    elsewhere INTEGER NOT NULL DEFAULT 0
) STRICT;

CREATE VIRTUAL TABLE tracks_fts USING fts5(
         title,
         artist,
         album,
         genre,
         lyrics,
         tokenize = 'unicode61 remove_diacritics 2',
         prefix = '1 2'
     );

CREATE TABLE settle_owed (
    id   INTEGER PRIMARY KEY CHECK (id = 1),
    owed INTEGER NOT NULL
) STRICT;

CREATE TABLE regroup_owed (
    id   INTEGER PRIMARY KEY CHECK (id = 1),
    owed INTEGER NOT NULL
) STRICT;

CREATE TABLE refused_offers (
    want_id    INTEGER NOT NULL REFERENCES wants(id) ON DELETE CASCADE,
    taken_from TEXT NOT NULL,
    refused    INTEGER NOT NULL,
    PRIMARY KEY (want_id, taken_from)
) STRICT, WITHOUT ROWID;

CREATE TABLE earlier_submissions (
    service TEXT PRIMARY KEY,
    through INTEGER NOT NULL,
    until   INTEGER NOT NULL
) STRICT;

CREATE TABLE lyrics_ahead (
    path       TEXT NOT NULL,
    span_start INTEGER NOT NULL,
    ahead_ms   INTEGER NOT NULL,
    PRIMARY KEY (path, span_start)
) STRICT, WITHOUT ROWID;

CREATE TABLE title_words_wanted (
    id INTEGER PRIMARY KEY
) STRICT;

CREATE TABLE regroup_owed_tracks (
    track_id INTEGER PRIMARY KEY
) STRICT;

CREATE TABLE object_deliveries (
    key        TEXT NOT NULL REFERENCES vault_objects(key) ON DELETE CASCADE,
    taken_from TEXT NOT NULL,
    took       INTEGER NOT NULL,
    PRIMARY KEY (key, taken_from)
) STRICT, WITHOUT ROWID;

CREATE TABLE kept_tags (
    track_id INTEGER NOT NULL REFERENCES tracks(id) ON DELETE CASCADE,
    field    TEXT NOT NULL,
    value    TEXT NOT NULL,
    PRIMARY KEY (track_id, field)
) STRICT, WITHOUT ROWID;

CREATE TABLE album_keys_composed_wanted (
    since INTEGER
) STRICT;

CREATE TABLE release_track_isrcs (
    release_track_id INTEGER NOT NULL REFERENCES release_tracks(id) ON DELETE CASCADE,
    isrc             TEXT NOT NULL,
    PRIMARY KEY (release_track_id, isrc)
) STRICT, WITHOUT ROWID;

CREATE VIRTUAL TABLE artist_releases_fts USING fts5(
         folded, content = 'artist_releases', content_rowid = 'rowid', tokenize = 'trigram'
     );

CREATE VIRTUAL TABLE artists_key_fts USING fts5(
         key, content = 'artists', content_rowid = 'id', tokenize = 'trigram'
     );

CREATE VIRTUAL TABLE release_tracks_fts USING fts5(
         folded, content = 'release_tracks', content_rowid = 'id', tokenize = 'trigram'
     );

CREATE INDEX album_keys_by_album ON album_keys(album_id);

CREATE INDEX tracks_by_added ON tracks(added DESC);

CREATE INDEX tracks_by_duration ON tracks(duration);

CREATE INDEX tracks_by_artist ON tracks(artist_id);

CREATE INDEX tracks_by_alternative ON tracks(alternative_of);

CREATE INDEX tracks_by_root ON tracks(root_id, seen);

CREATE INDEX tracks_by_asking ON tracks(answered, asked);

CREATE INDEX albums_by_artist ON albums(artist_id);

CREATE INDEX albums_by_asking ON albums(answered, asked);

CREATE INDEX artists_by_asking ON artists(answered, asked);

CREATE INDEX track_studies_by_verdict ON track_studies(verdict);

CREATE INDEX track_studies_by_agreement ON track_studies(agreement);

CREATE INDEX release_tracks_by_album ON release_tracks(album_id, track_id);

CREATE INDEX release_tracks_in_order ON release_tracks(album_id, disc, position);

CREATE INDEX release_tracks_by_track ON release_tracks(track_id);

CREATE INDEX artist_releases_by_group ON artist_releases(mbid);

CREATE INDEX albums_by_release_group ON albums(release_group);

CREATE INDEX vault_objects_by_path ON vault_objects(path);

CREATE INDEX tracks_by_vault ON tracks(vault_key);

CREATE INDEX track_credits_by_artist ON track_credits(artist_id, track_id);

CREATE INDEX passes_by_time ON passes(at);

CREATE INDEX unheld_listens_by_path ON unheld_listens(path, span_start);

CREATE INDEX playlist_plays_by_playlist ON playlist_plays(playlist_id, at);

CREATE INDEX unheld_listens_by_time ON unheld_listens(at);

CREATE INDEX vault_objects_by_sound ON vault_objects(frames, sample_rate, channels);

CREATE INDEX tracks_by_recording ON tracks(mbid);

CREATE INDEX release_tracks_by_recording ON release_tracks(recording_mbid);

CREATE INDEX discography_songs_by_recording ON discography_songs(recording_mbid);

CREATE INDEX listens_by_track ON listens(track_id, at);

CREATE INDEX listens_by_time ON listens(at);

CREATE INDEX tracks_by_credit ON tracks(artist);

CREATE INDEX playlist_entries_by_path ON playlist_entries(path);

CREATE INDEX resume_rows_by_uri ON resume_rows(uri);

CREATE INDEX tracks_by_album ON tracks(album_id, disc_number, track_number,
                                            title_filed COLLATE NOCASE);

CREATE INDEX tracks_by_plays ON tracks(plays DESC, title_filed COLLATE NOCASE);

CREATE INDEX tracks_by_played ON tracks(played DESC, title_filed COLLATE NOCASE);

CREATE INDEX tracks_by_favourite ON tracks(favourite DESC, title_filed COLLATE NOCASE);

CREATE INDEX tracks_by_title ON tracks(title_filed COLLATE NOCASE);

CREATE INDEX tracks_by_artist_name ON tracks(artist_filed COLLATE NOCASE, album_id,
                                                  disc_number, track_number);

CREATE INDEX tracks_by_artist_and_words ON tracks(artist_id, title_words);

CREATE INDEX tracks_by_title_words ON tracks(title_words);

CREATE INDEX tracks_by_isrc ON tracks(isrc);

CREATE INDEX albums_by_release ON albums(mbid);

CREATE INDEX artists_by_mbid ON artists(mbid);

CREATE INDEX tracks_by_file_name ON tracks(file_name COLLATE NOCASE);

CREATE TRIGGER tracks_fts_gone AFTER DELETE ON tracks BEGIN
    DELETE FROM tracks_fts WHERE rowid = old.id;
END;

CREATE TRIGGER track_studies_forget_a_changed_file
AFTER UPDATE OF file_size, modified, span_frames ON tracks
WHEN old.file_size IS NOT new.file_size
  OR old.modified IS NOT new.modified
  OR old.span_frames IS NOT new.span_frames
BEGIN
    DELETE FROM track_studies WHERE track_id = new.id;
END;

CREATE TRIGGER unstudied_forget_a_changed_file
     AFTER UPDATE OF file_size, modified, span_frames ON tracks
     WHEN old.file_size IS NOT new.file_size
       OR old.modified IS NOT new.modified
       OR old.span_frames IS NOT new.span_frames
     BEGIN
         DELETE FROM unstudied WHERE track_id = new.id;
     END;

CREATE TRIGGER vault_refused_forget_a_changed_file
     AFTER UPDATE OF file_size, modified, span_frames ON tracks
     WHEN old.file_size IS NOT new.file_size
       OR old.modified IS NOT new.modified
       OR old.span_frames IS NOT new.span_frames
     BEGIN
         DELETE FROM vault_refused WHERE track_id = new.id;
     END;

CREATE TRIGGER lyrics_forget_a_changed_file
     AFTER UPDATE OF file_size, modified, span_frames ON tracks
     WHEN old.file_size IS NOT new.file_size
       OR old.modified IS NOT new.modified
       OR old.span_frames IS NOT new.span_frames
     BEGIN
         DELETE FROM lyrics_kept
          WHERE path = old.path AND span_start = old.span_start;
         DELETE FROM lyrics_refused
          WHERE path = old.path AND span_start = old.span_start;
     END;

CREATE TRIGGER tracks_owe_a_settle_when_added AFTER INSERT ON tracks
     BEGIN UPDATE settle_owed SET owed = 1; END;

CREATE TRIGGER tracks_owe_a_settle_when_named AFTER UPDATE OF artist, artist_id, album_id ON tracks
     BEGIN UPDATE settle_owed SET owed = 1; END;

CREATE TRIGGER tracks_owe_a_settle_when_gone AFTER DELETE ON tracks
     BEGIN UPDATE settle_owed SET owed = 1; END;

CREATE TRIGGER artists_owe_a_settle_when_added AFTER INSERT ON artists
     BEGIN UPDATE settle_owed SET owed = 1; END;

CREATE TRIGGER artists_owe_a_settle_when_named AFTER UPDATE OF name, key ON artists
     BEGIN UPDATE settle_owed SET owed = 1; END;

CREATE TRIGGER artists_owe_a_settle_when_gone AFTER DELETE ON artists
     BEGIN UPDATE settle_owed SET owed = 1; END;

CREATE TRIGGER albums_owe_a_settle_when_gone AFTER DELETE ON albums
     BEGIN UPDATE settle_owed SET owed = 1; END;

CREATE TRIGGER tracks_file_their_artist_when_added AFTER INSERT ON tracks
     BEGIN
         UPDATE tracks SET artist_filed = CASE
             WHEN new.artist_sort IS NOT NULL AND new.artist IS new.tagged_artist
                 THEN new.artist_sort
             ELSE coalesce((SELECT coalesce(a.tagged_sort, a.sort_name) FROM artists a
                            WHERE a.id = new.artist_id AND a.name = new.artist COLLATE NOCASE),
                           new.artist)
         END
         WHERE id = new.id;
     END;

CREATE TRIGGER tracks_file_their_artist_when_named AFTER UPDATE OF
         artist, artist_id, artist_sort, tagged_artist ON tracks
     BEGIN
         UPDATE tracks SET artist_filed = CASE
             WHEN new.artist_sort IS NOT NULL AND new.artist IS new.tagged_artist
                 THEN new.artist_sort
             ELSE coalesce((SELECT coalesce(a.tagged_sort, a.sort_name) FROM artists a
                            WHERE a.id = new.artist_id AND a.name = new.artist COLLATE NOCASE),
                           new.artist)
         END
         WHERE id = new.id;
     END;

CREATE TRIGGER artists_file_their_tracks_when_sorted AFTER UPDATE OF
         name, tagged_sort, sort_name ON artists
     WHEN old.name IS NOT new.name
       OR old.tagged_sort IS NOT new.tagged_sort
       OR old.sort_name IS NOT new.sort_name
     BEGIN
         UPDATE tracks SET artist_filed = CASE
             WHEN artist_sort IS NOT NULL AND artist IS tagged_artist THEN artist_sort
             WHEN artist = new.name COLLATE NOCASE
                 THEN coalesce(new.tagged_sort, new.sort_name, artist)
             ELSE artist
         END
         WHERE artist_id = new.id;
     END;

CREATE TRIGGER albums_print_their_cover_when_added AFTER INSERT ON albums
     WHEN new.cover_art IS NOT NULL
     BEGIN
         UPDATE albums
            SET cover_print = length(new.cover_art) || ':' || hex(substr(new.cover_art, 1, 256))
          WHERE id = new.id;
     END;

CREATE TRIGGER albums_print_their_cover_when_changed AFTER UPDATE OF cover_art ON albums
     BEGIN
         UPDATE albums
            SET cover_print = length(new.cover_art) || ':' || hex(substr(new.cover_art, 1, 256))
          WHERE id = new.id;
     END;

CREATE TRIGGER tracks_owe_a_regroup_when_added AFTER INSERT ON tracks
     BEGIN
         INSERT INTO regroup_owed_tracks (track_id)
         SELECT NEW.id WHERE NOT EXISTS (SELECT 1 FROM regroup_owed_tracks WHERE track_id = NEW.id);
     END;

CREATE TRIGGER tracks_owe_a_regroup_when_gone BEFORE DELETE ON tracks
     BEGIN
         INSERT INTO regroup_owed_tracks (track_id)
         SELECT id FROM tracks
          WHERE alternative_of = OLD.id
            AND id NOT IN (SELECT track_id FROM regroup_owed_tracks);
     END;

CREATE TRIGGER tracks_owe_a_regroup_when_moved AFTER UPDATE OF
         album_id, artist, disc_number, track_number, title, duration, sample_rate,
         sample_format, codec, file_size, span_frames ON tracks
     BEGIN
         INSERT INTO regroup_owed_tracks (track_id)
         SELECT id FROM tracks
          WHERE (id = NEW.id OR id = NEW.alternative_of OR alternative_of = NEW.id
                 OR alternative_of = NEW.alternative_of)
            AND id NOT IN (SELECT track_id FROM regroup_owed_tracks);
     END;

CREATE TRIGGER albums_owe_a_regroup_when_named AFTER UPDATE OF
         title, release_title, artist_id ON albums
     BEGIN
         INSERT INTO regroup_owed_tracks (track_id)
         SELECT id FROM tracks
          WHERE album_id = NEW.id AND id NOT IN (SELECT track_id FROM regroup_owed_tracks);
     END;

CREATE TRIGGER artists_owe_a_regroup_when_named AFTER UPDATE OF name ON artists
     BEGIN
         INSERT INTO regroup_owed_tracks (track_id)
         SELECT t.id FROM tracks t JOIN albums a ON a.id = t.album_id
          WHERE a.artist_id = NEW.id AND t.id NOT IN (SELECT track_id FROM regroup_owed_tracks);
     END;

CREATE TRIGGER artist_releases_fts_added AFTER INSERT ON artist_releases BEGIN
         INSERT INTO artist_releases_fts (rowid, folded) VALUES (new.rowid, new.folded);
     END;

CREATE TRIGGER artist_releases_fts_gone AFTER DELETE ON artist_releases BEGIN
         INSERT INTO artist_releases_fts (artist_releases_fts, rowid, folded)
         VALUES ('delete', old.rowid, old.folded);
     END;

CREATE TRIGGER artist_releases_fts_refolded AFTER UPDATE OF folded ON artist_releases BEGIN
         INSERT INTO artist_releases_fts (artist_releases_fts, rowid, folded)
         VALUES ('delete', old.rowid, old.folded);
         INSERT INTO artist_releases_fts (rowid, folded) VALUES (new.rowid, new.folded);
     END;

CREATE TRIGGER artists_key_fts_added AFTER INSERT ON artists BEGIN
         INSERT INTO artists_key_fts (rowid, key) VALUES (new.id, new.key);
     END;

CREATE TRIGGER artists_key_fts_gone AFTER DELETE ON artists BEGIN
         INSERT INTO artists_key_fts (artists_key_fts, rowid, key)
         VALUES ('delete', old.id, old.key);
     END;

CREATE TRIGGER artists_key_fts_rekeyed AFTER UPDATE OF key ON artists BEGIN
         INSERT INTO artists_key_fts (artists_key_fts, rowid, key)
         VALUES ('delete', old.id, old.key);
         INSERT INTO artists_key_fts (rowid, key) VALUES (new.id, new.key);
     END;

CREATE TRIGGER release_tracks_fts_added AFTER INSERT ON release_tracks BEGIN
         INSERT INTO release_tracks_fts (rowid, folded) VALUES (new.id, new.folded);
     END;

CREATE TRIGGER release_tracks_fts_gone AFTER DELETE ON release_tracks BEGIN
         INSERT INTO release_tracks_fts (release_tracks_fts, rowid, folded)
         VALUES ('delete', old.id, old.folded);
     END;

CREATE TRIGGER release_tracks_fts_refolded AFTER UPDATE OF folded ON release_tracks BEGIN
         INSERT INTO release_tracks_fts (release_tracks_fts, rowid, folded)
         VALUES ('delete', old.id, old.folded);
         INSERT INTO release_tracks_fts (rowid, folded) VALUES (new.id, new.folded);
     END;

INSERT INTO settle_owed (id, owed) VALUES (1, 1);

INSERT INTO regroup_owed (id, owed) VALUES (1, 1);

";

const WRITER_PAGE_CACHE_KIB: u32 = 8_192;

const READER_PAGE_CACHE_KIB: u32 = 2_048;

const ROWS_PER_INDEX_SAMPLED: u32 = 400;

const TRIGRAM_INDEXES: [&str; 4] = [
    "discography_songs_fts",
    "artist_releases_fts",
    "artists_key_fts",
    "release_tracks_fts",
];

pub(crate) fn vocabulary_of(index: &str) -> String {
    format!("temp.{index}_vocabulary")
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Role {
    Writing,
    Reading,
}

impl Role {
    const fn page_cache_kib(self) -> u32 {
        match self {
            Self::Writing => WRITER_PAGE_CACHE_KIB,
            Self::Reading => READER_PAGE_CACHE_KIB,
        }
    }
}

pub fn configure(connection: &Connection, role: Role) -> Result<()> {
    let page_cache_kib = role.page_cache_kib();

    connection
        .create_scalar_function(
            store::WORDS_OF,
            1,
            FunctionFlags::SQLITE_UTF8 | FunctionFlags::SQLITE_DETERMINISTIC,
            |context| {
                let text: Option<String> = context.get(0)?;
                Ok(text.map(|text| store::words_of(&text)))
            },
        )
        .map_err(|source| Error::store(StoreOp::Open, source))?;
    connection
        .create_scalar_function(
            store::LISTS_WORDS,
            2,
            FunctionFlags::SQLITE_UTF8 | FunctionFlags::SQLITE_DETERMINISTIC,
            |context| {
                let list: Option<String> = context.get(0)?;
                let words: String = context.get(1)?;
                Ok(list.map(|list| store::lists_words(&list, &words)))
            },
        )
        .map_err(|source| Error::store(StoreOp::Open, source))?;
    connection
        .create_scalar_function(
            store::HOLDS_WORDS,
            3,
            FunctionFlags::SQLITE_UTF8 | FunctionFlags::SQLITE_DETERMINISTIC,
            |context| {
                let text: Option<String> = context.get(0)?;
                let pieces: String = context.get(1)?;
                let phrased: bool = context.get(2)?;
                Ok(text.map(|text| store::holds_words(&text, &pieces, phrased)))
            },
        )
        .map_err(|source| Error::store(StoreOp::Open, source))?;
    connection
        .create_scalar_function(
            store::SPREAD_OF,
            1,
            FunctionFlags::SQLITE_UTF8 | FunctionFlags::SQLITE_DETERMINISTIC,
            |context| Ok(store::spread_of(context.get(0)?)),
        )
        .map_err(|source| Error::store(StoreOp::Open, source))?;
    relevance::weigh_on(connection).map_err(|source| Error::store(StoreOp::Open, source))?;
    connection
        .execute_batch(&format!(
            "PRAGMA journal_mode = WAL;
             PRAGMA synchronous = NORMAL;
             PRAGMA foreign_keys = ON;
             PRAGMA temp_store = MEMORY;
             PRAGMA busy_timeout = 10000;
             PRAGMA cache_size = -{page_cache_kib};"
        ))
        .map_err(|source| Error::store(StoreOp::Open, source))?;

    for index in TRIGRAM_INDEXES {
        connection
            .execute_batch(&format!(
                "CREATE VIRTUAL TABLE IF NOT EXISTS {} USING fts5vocab(main, {index}, row);",
                vocabulary_of(index)
            ))
            .map_err(|source| Error::store(StoreOp::Open, source))?;
    }

    Ok(())
}

pub fn restate_the_statistics(connection: &Connection) -> Result<()> {
    connection
        .execute_batch(&format!(
            "PRAGMA analysis_limit = {ROWS_PER_INDEX_SAMPLED};
             PRAGMA optimize;"
        ))
        .map_err(|source| Error::store(StoreOp::Analyse, source))
}

pub fn lay_out(connection: &Connection) -> Result<()> {
    if stamped(connection)? == Some(SCHEMA_FINGERPRINT) {
        return Ok(());
    }

    let transaction = Transaction::new_unchecked(connection, TransactionBehavior::Immediate)
        .map_err(|source| Error::store(StoreOp::Transaction, source))?;

    let laid = match stamped(&transaction)? {
        Some(found) if found == SCHEMA_FINGERPRINT => return Ok(()),

        Some(found) => {
            STAMPS
                .iter()
                .position(|stamp| *stamp == found)
                .ok_or(Error::SchemaMismatch {
                    found,
                    expected: SCHEMA_FINGERPRINT,
                })?
        }

        None if FRESH_FOR_FINGERPRINT == SCHEMA_FINGERPRINT => {
            transaction
                .execute_batch(FRESH)
                .map_err(|source| Error::store(StoreOp::LayOut, source))?;
            MIGRATIONS.len()
        }

        None => {
            transaction
                .execute_batch(V1)
                .map_err(|source| Error::store(StoreOp::LayOut, source))?;
            0
        }
    };

    if laid < MIGRATIONS.len() {
        refolding_on(&transaction)?;

        for step in &MIGRATIONS[laid..] {
            transaction
                .execute_batch(step)
                .map_err(|source| Error::store(StoreOp::LayOut, source))?;
        }
    }

    transaction
        .pragma_update(None, "user_version", as_signed(SCHEMA_FINGERPRINT.0))
        .map_err(|source| Error::store(StoreOp::LayOut, source))?;
    transaction
        .commit()
        .map_err(|source| Error::store(StoreOp::Transaction, source))
}

fn refolding_on(connection: &Connection) -> Result<()> {
    connection
        .create_scalar_function(
            REFOLDED_KEY,
            1,
            FunctionFlags::SQLITE_UTF8 | FunctionFlags::SQLITE_DETERMINISTIC,
            |context| {
                let kept: Option<String> = context.get(0)?;
                Ok(kept.map(|kept| RecordingKey::refolded(&kept).as_str().to_owned()))
            },
        )
        .map_err(|source| Error::store(StoreOp::LayOut, source))
}

fn stamped(connection: &Connection) -> Result<Option<SchemaFingerprint>> {
    connection
        .query_row("PRAGMA user_version", [], |row| row.get::<_, i32>(0))
        .map(|stamp| stamp.cast_unsigned())
        .map(|stamp| (stamp != UNSTAMPED).then_some(SchemaFingerprint(stamp)))
        .map_err(|source| Error::store(StoreOp::Query, source))
}

const fn as_signed(stamp: u32) -> i32 {
    stamp.cast_signed()
}

const fn fingerprint_of(schema: &str) -> SchemaFingerprint {
    SchemaFingerprint(never_unstamped(hashed_on(FNV_OFFSET_BASIS, schema)))
}

const fn stamps() -> [SchemaFingerprint; MIGRATIONS.len() + 1] {
    let mut stamps = [fingerprint_of(V1); MIGRATIONS.len() + 1];
    let mut step = 0;

    while step < MIGRATIONS.len() {
        stamps[step + 1] =
            SchemaFingerprint(never_unstamped(hashed_on(stamps[step].0, MIGRATIONS[step])));
        step += 1;
    }

    stamps
}

const fn hashed_on(from: u32, text: &str) -> u32 {
    let letters = text.as_bytes();
    let mut hashed = from;
    let mut at = 0;

    while at < letters.len() {
        hashed ^= letters[at] as u32;
        hashed = hashed.wrapping_mul(FNV_PRIME);
        at += 1;
    }

    hashed
}

const fn never_unstamped(hashed: u32) -> u32 {
    match hashed {
        UNSTAMPED => FNV_PRIME,
        stamped => stamped,
    }
}

#[cfg(test)]
mod tests {
    use resonate_providers::ArtistNames;
    use rusqlite::params;

    use super::*;

    fn opened() -> Connection {
        let connection = Connection::open_in_memory().expect("a database in memory");

        configure(&connection, Role::Writing).expect("the pragmas apply");
        connection
    }

    #[test]
    fn a_move_followed_finds_the_rows_naming_a_path_by_an_index() {
        let connection = opened();

        lay_out(&connection).expect("the schema applies");

        for (statement, index) in [
            (
                "UPDATE playlist_entries SET path = 'b' WHERE path = 'a'",
                "playlist_entries_by_path",
            ),
            (
                "UPDATE resume_rows SET uri = 'b' WHERE uri = 'a'",
                "resume_rows_by_uri",
            ),
            (
                "UPDATE kept_songs SET landed = 'b' WHERE landed = 'a'",
                "kept_songs_by_path",
            ),
            (
                "UPDATE playlists SET modified = 1 WHERE id IN
                 (SELECT playlist_id FROM playlist_entries WHERE path = 'a')",
                "playlist_entries_by_path",
            ),
        ] {
            let plan: Vec<String> = connection
                .prepare(&format!("EXPLAIN QUERY PLAN {statement}"))
                .and_then(|mut plan| {
                    plan.query_map([], |row| row.get::<_, String>(3))
                        .and_then(Iterator::collect)
                })
                .expect("a plan");

            assert!(
                plan.iter().any(|step| step.contains(index)),
                "{statement} reads every row: {plan:?}"
            );
        }
    }

    #[test]
    fn a_catalog_from_before_zones_kept_their_sing_along_keeps_its_zones_singing_as_they_were() {
        let connection = opened();

        refolding_on(&connection).expect("the refolding function");
        connection.execute_batch(V1).expect("the baseline");

        let before = MIGRATIONS
            .iter()
            .position(|step| *step == A_ZONE_KEEPS_ITS_SING_ALONG)
            .expect("the zone sing-along migration");

        for step in &MIGRATIONS[..before] {
            connection
                .execute_batch(step)
                .expect("an earlier migration");
        }

        connection
            .execute_batch(
                "INSERT INTO zones (id, name, device, volume, speed, pitch)
                      VALUES (2, 'Study', 'alsa_output.usb', 0.5, 125, 1);",
            )
            .expect("a catalog keeping a zone");
        connection
            .pragma_update(None, "user_version", as_signed(STAMPS[before].0))
            .expect("the earlier stamp");

        lay_out(&connection).expect("the zone sing-along migration");

        let kept: (String, Option<f64>, Option<i64>, Option<i64>, Option<bool>) = connection
            .query_row(
                "SELECT name, volume, speed, pitch, sing_along FROM zones WHERE id = 2",
                [],
                |row| {
                    Ok((
                        row.get(0)?,
                        row.get(1)?,
                        row.get(2)?,
                        row.get(3)?,
                        row.get(4)?,
                    ))
                },
            )
            .expect("the zone kept");
        let refused = connection.execute("UPDATE zones SET sing_along = 2 WHERE id = 2", []);

        assert_eq!(
            kept,
            ("Study".to_owned(), Some(0.5), Some(125), Some(1), None)
        );
        assert!(refused.is_err());
    }

    #[test]
    fn a_catalog_from_before_zones_kept_their_speed_keeps_its_zones_at_their_own_speed() {
        let connection = opened();

        refolding_on(&connection).expect("the refolding function");
        connection.execute_batch(V1).expect("the baseline");

        let before = MIGRATIONS
            .iter()
            .position(|step| *step == A_ZONE_KEEPS_ITS_SPEED)
            .expect("the zone speed migration");

        for step in &MIGRATIONS[..before] {
            connection
                .execute_batch(step)
                .expect("an earlier migration");
        }

        connection
            .execute_batch(
                "INSERT INTO zones (id, name, device, volume)
                      VALUES (2, 'Study', 'alsa_output.usb', 0.5);",
            )
            .expect("a catalog keeping a zone");
        connection
            .pragma_update(None, "user_version", as_signed(STAMPS[before].0))
            .expect("the earlier stamp");

        lay_out(&connection).expect("the zone speed migration");

        let kept: (
            String,
            Option<String>,
            Option<f64>,
            Option<i64>,
            Option<i64>,
        ) = connection
            .query_row(
                "SELECT name, device, volume, speed, pitch FROM zones WHERE id = 2",
                [],
                |row| {
                    Ok((
                        row.get(0)?,
                        row.get(1)?,
                        row.get(2)?,
                        row.get(3)?,
                        row.get(4)?,
                    ))
                },
            )
            .expect("the zone kept");
        let refused = connection.execute("UPDATE zones SET speed = 300 WHERE id = 2", []);

        assert_eq!(
            kept,
            (
                "Study".to_owned(),
                Some("alsa_output.usb".to_owned()),
                Some(0.5),
                None,
                None
            )
        );
        assert!(refused.is_err());
    }

    #[test]
    fn a_catalog_from_before_places_were_kept_keeps_its_rows_and_gains_bookmarks_that_go_with_them()
    {
        let connection = opened();

        refolding_on(&connection).expect("the refolding function");
        connection.execute_batch(V1).expect("the baseline");

        let before = MIGRATIONS
            .iter()
            .position(|step| *step == A_PLACE_IN_A_SONG_IS_KEPT)
            .expect("the bookmarks migration");

        for step in &MIGRATIONS[..before] {
            connection
                .execute_batch(step)
                .expect("an earlier migration");
        }

        connection
            .execute_batch(
                "INSERT INTO tracks (id, path, title, artist, sample_rate, channels, sample_format, codec, file_size, modified, added, seen)
                      VALUES (7, '/music/long.flac', 'Long', 'Ada', 44100, 2, 16, 1, 100, 1, 1, 1);",
            )
            .expect("a catalog holding a song");
        connection
            .pragma_update(None, "user_version", as_signed(STAMPS[before].0))
            .expect("the earlier stamp");

        lay_out(&connection).expect("the bookmarks migration");

        let title: String = connection
            .query_row("SELECT title FROM tracks WHERE id = 7", [], |row| {
                row.get(0)
            })
            .expect("the song kept");

        connection
            .execute_batch(
                "INSERT INTO bookmarks (track_id, at, name, made) VALUES (7, 90000000000, 'Solo', 1);
                 DELETE FROM tracks WHERE id = 7;",
            )
            .expect("a place kept in the song, then the song forgotten");

        let left: i64 = connection
            .query_row("SELECT count(*) FROM bookmarks", [], |row| row.get(0))
            .expect("the bookmarks counted");
        let refused = connection.execute(
            "INSERT INTO bookmarks (track_id, at, name, made) VALUES (8, -1, NULL, 1)",
            [],
        );

        assert_eq!(title, "Long");
        assert_eq!(left, 0);
        assert!(refused.is_err());
        assert_eq!(
            connection
                .pragma_query_value(None, "user_version", |row| row.get::<_, i32>(0))
                .expect("the stamp"),
            as_signed(SCHEMA_FINGERPRINT.0)
        );
    }

    #[test]
    fn a_catalog_from_before_files_were_listed_by_size_keeps_its_rows_and_gains_the_index() {
        let connection = opened();

        refolding_on(&connection).expect("the refolding function");
        connection.execute_batch(V1).expect("the baseline");

        let before = MIGRATIONS
            .iter()
            .position(|step| *step == FILES_ARE_LISTED_LARGEST_FIRST_OFF_AN_INDEX)
            .expect("the size index migration");

        for step in &MIGRATIONS[..before] {
            connection
                .execute_batch(step)
                .expect("an earlier migration");
        }

        connection
            .execute_batch(
                "INSERT INTO tracks (path, title, artist, sample_rate, channels, sample_format, codec, file_size, modified, added, seen)
                      VALUES ('/music/small.flac', 'Small', 'Ada', 44100, 2, 16, 1, 100, 1, 1, 1),
                             ('/music/large.flac', 'Large', 'Ada', 96000, 2, 24, 1, 900, 1, 1, 1);",
            )
            .expect("a catalog holding two files");
        connection
            .pragma_update(None, "user_version", as_signed(STAMPS[before].0))
            .expect("the earlier stamp");

        lay_out(&connection).expect("the size index migration");

        let plan: Vec<String> = connection
            .prepare("EXPLAIN QUERY PLAN SELECT path FROM tracks ORDER BY file_size DESC, path")
            .and_then(|mut plan| {
                plan.query_map([], |row| row.get::<_, String>(3))
                    .and_then(Iterator::collect)
            })
            .expect("a plan");
        let paths: Vec<String> = connection
            .prepare("SELECT path FROM tracks ORDER BY file_size DESC, path")
            .and_then(|mut read| {
                read.query_map([], |row| row.get::<_, String>(0))
                    .and_then(Iterator::collect)
            })
            .expect("the rows");

        assert!(
            plan.iter().any(|step| step.contains("tracks_by_file_size")),
            "{plan:?}"
        );
        assert!(
            !plan.iter().any(|step| step.contains("TEMP B-TREE")),
            "{plan:?}"
        );
        assert_eq!(paths, ["/music/large.flac", "/music/small.flac"]);
    }

    #[test]
    fn a_catalog_from_before_the_most_played_were_read_off_an_index_keeps_its_rows_and_gains_it() {
        let connection = opened();

        refolding_on(&connection).expect("the refolding function");
        connection.execute_batch(V1).expect("the baseline");

        let before = MIGRATIONS
            .iter()
            .position(|step| *step == TRACKS_ARE_READ_MOST_PLAYED_THEN_IN_ALBUM_ORDER_OFF_AN_INDEX)
            .expect("the most played index migration");

        for step in &MIGRATIONS[..before] {
            connection
                .execute_batch(step)
                .expect("an earlier migration");
        }

        connection
            .execute_batch(
                "INSERT INTO albums (id, title) VALUES (1, 'One'), (2, 'Two');
                 INSERT INTO tracks (path, title, artist, album_id, track_number, sample_rate, channels, sample_format, codec, file_size, modified, added, seen, plays)
                      VALUES ('/music/unheard.flac', 'Unheard', 'Ada', 1, 1, 44100, 2, 16, 1, 100, 1, 1, 1, 0),
                             ('/music/second.flac', 'Second', 'Ada', 2, 2, 44100, 2, 16, 1, 100, 1, 1, 1, 3),
                             ('/music/first.flac', 'First', 'Ada', 2, 1, 44100, 2, 16, 1, 100, 1, 1, 1, 3);",
            )
            .expect("a catalog holding three files");
        connection
            .pragma_update(None, "user_version", as_signed(STAMPS[before].0))
            .expect("the earlier stamp");

        lay_out(&connection).expect("the most played index migration");

        for order in [
            "plays DESC, album_id, disc_number, track_number, title_filed COLLATE NOCASE, id",
            "plays, album_id DESC, disc_number DESC, track_number DESC, \
             title_filed COLLATE NOCASE DESC, id DESC",
        ] {
            let plan: Vec<String> = connection
                .prepare(&format!(
                    "EXPLAIN QUERY PLAN SELECT path FROM tracks ORDER BY {order}"
                ))
                .and_then(|mut plan| {
                    plan.query_map([], |row| row.get::<_, String>(3))
                        .and_then(Iterator::collect)
                })
                .expect("a plan");

            assert!(
                plan.iter()
                    .any(|step| step.contains("tracks_by_plays_then_album")),
                "{plan:?}"
            );
            assert!(
                !plan.iter().any(|step| step.contains("TEMP B-TREE")),
                "{plan:?}"
            );
        }

        let paths: Vec<String> = connection
            .prepare(
                "SELECT path FROM tracks ORDER BY plays DESC, album_id, disc_number, \
                 track_number, title_filed COLLATE NOCASE, id",
            )
            .and_then(|mut read| {
                read.query_map([], |row| row.get::<_, String>(0))
                    .and_then(Iterator::collect)
            })
            .expect("the rows");

        assert_eq!(
            paths,
            [
                "/music/first.flac",
                "/music/second.flac",
                "/music/unheard.flac"
            ]
        );
    }

    #[test]
    fn a_catalog_from_before_tracks_were_filed_by_their_albums_keeps_its_rows_and_gains_the_column()
    {
        let connection = opened();

        refolding_on(&connection).expect("the refolding function");
        connection.execute_batch(V1).expect("the baseline");

        let before = MIGRATIONS
            .iter()
            .position(|step| {
                *step == TRACKS_ARE_READ_IN_THE_ORDER_OF_THEIR_ALBUMS_NAMES_OFF_AN_INDEX
            })
            .expect("the album name migration");

        for step in &MIGRATIONS[..before] {
            connection
                .execute_batch(step)
                .expect("an earlier migration");
        }

        connection
            .execute_batch(
                "INSERT INTO albums (id, title, release_title, tagged_sort)
                      VALUES (1, 'plain', NULL, NULL),
                             (2, 'Sorted', 'Released', 'Aardvark'),
                             (3, 'Pressed', 'Re-pressed', NULL);
                 INSERT INTO tracks (path, title, artist, album_id, track_number, sample_rate, channels, sample_format, codec, file_size, modified, added, seen)
                      VALUES ('/music/plain.flac', 'Plain', 'Ada', 1, 1, 44100, 2, 16, 1, 100, 1, 1, 1),
                             ('/music/sorted.flac', 'Sorted', 'Ada', 2, 1, 44100, 2, 16, 1, 100, 1, 1, 1),
                             ('/music/pressed.flac', 'Pressed', 'Ada', 3, 1, 44100, 2, 16, 1, 100, 1, 1, 1),
                             ('/music/loose.flac', 'Loose', 'Ada', NULL, NULL, 44100, 2, 16, 1, 100, 1, 1, 1);",
            )
            .expect("a catalog holding four files");
        connection
            .pragma_update(None, "user_version", as_signed(STAMPS[before].0))
            .expect("the earlier stamp");

        lay_out(&connection).expect("the album name migration");

        let filed: Vec<(String, Option<String>)> = connection
            .prepare("SELECT title, album_filed FROM tracks ORDER BY id")
            .and_then(|mut read| {
                read.query_map([], |row| Ok((row.get(0)?, row.get(1)?)))
                    .and_then(Iterator::collect)
            })
            .expect("the rows");
        let albums: i64 = connection
            .query_row("SELECT count(*) FROM albums", [], |row| row.get(0))
            .expect("the albums counted");
        let indexed: i64 = connection
            .query_row(
                "SELECT count(*) FROM sqlite_master
                  WHERE type = 'index' AND name = 'tracks_by_album_name'",
                [],
                |row| row.get(0),
            )
            .expect("the index looked for");

        assert_eq!(albums, 3);
        assert_eq!(
            filed,
            [
                ("Plain".to_owned(), Some("plain".to_owned())),
                ("Sorted".to_owned(), Some("Aardvark".to_owned())),
                ("Pressed".to_owned(), Some("Re-pressed".to_owned())),
                ("Loose".to_owned(), None),
            ]
        );
        assert_eq!(indexed, 1);

        connection
            .execute_batch(
                "UPDATE albums SET title = 'Renamed' WHERE id = 1;
                 UPDATE tracks SET album_id = 1 WHERE path = '/music/loose.flac';",
            )
            .expect("an album renamed and a track placed");

        let again: Vec<Option<String>> = connection
            .prepare("SELECT album_filed FROM tracks WHERE album_id = 1 ORDER BY id")
            .and_then(|mut read| {
                read.query_map([], |row| row.get(0))
                    .and_then(Iterator::collect)
            })
            .expect("the rows");

        assert_eq!(
            again,
            [Some("Renamed".to_owned()), Some("Renamed".to_owned())]
        );
        assert_eq!(
            connection
                .pragma_query_value(None, "user_version", |row| row.get::<_, i32>(0))
                .expect("the stamp"),
            as_signed(SCHEMA_FINGERPRINT.0)
        );
    }

    type FeltRow = (
        String,
        Option<i64>,
        Option<f64>,
        Option<f64>,
        Option<String>,
    );

    #[test]
    fn a_catalog_from_before_the_feel_was_read_off_an_index_keeps_its_studies() {
        let connection = opened();
        let before = MIGRATIONS
            .iter()
            .position(|step| *step == STUDIES_ARE_NARROWED_BY_THEIR_FEEL_OFF_AN_INDEX)
            .expect("the step that narrows by the feel off an index");

        refolding_on(&connection).expect("the refolding function");
        connection.execute_batch(V1).expect("the baseline");

        for step in &MIGRATIONS[..before] {
            connection.execute_batch(step).expect("an earlier step");
        }

        connection
            .execute_batch(
                "INSERT INTO tracks (path, title, artist, sample_rate, channels, sample_format, codec, file_size, modified, added, seen)
                      VALUES ('/music/felt.flac', 'Felt', 'Ada', 44100, 2, 16, 1, 100, 1, 1, 1),
                             ('/music/unfelt.flac', 'Unfelt', 'Ada', 44100, 2, 16, 1, 100, 1, 1, 1),
                             ('/music/unstudied.flac', 'Unstudied', 'Ada', 44100, 2, 16, 1, 100, 1, 1, 1);
                 INSERT INTO track_studies (track_id, studied, studied_under, verdict, peak, rms,
                                            true_peak, clipped, mono_as_stereo, print,
                                            band_levels, felt_under, musical_key, tempo, energy)
                 VALUES (1, 50, 9, 'genuine', 0.5, 0.1, 0.5, 0, 0, 'AQAA', zeroblob(29), 1, 14,
                         124.4, 0.7),
                        (2, 30, 9, 'genuine', 0.5, 0.1, 0.5, 0, 0, 'AQAB', zeroblob(29), NULL,
                         NULL, NULL, NULL);",
            )
            .expect("a catalog holding studies felt and not");
        connection
            .pragma_update(None, "user_version", as_signed(STAMPS[before].0))
            .expect("the earlier stamp");

        lay_out(&connection).expect("the feel index migration");

        let plan: Vec<String> = connection
            .prepare(
                "EXPLAIN QUERY PLAN SELECT t.path FROM tracks t
                  WHERE t.id IN (SELECT s.track_id FROM track_studies s
                                  WHERE s.musical_key = 14 AND s.tempo >= 120.0)",
            )
            .and_then(|mut plan| {
                plan.query_map([], |row| row.get::<_, String>(3))
                    .and_then(Iterator::collect)
            })
            .expect("a plan");
        let felt: Vec<FeltRow> = connection
            .prepare(
                "SELECT t.path, s.musical_key, s.tempo, s.energy, s.print
                       FROM tracks t LEFT JOIN track_studies s ON s.track_id = t.id
                      ORDER BY t.id",
            )
            .and_then(|mut read| {
                read.query_map([], |row| {
                    Ok((
                        row.get(0)?,
                        row.get(1)?,
                        row.get(2)?,
                        row.get(3)?,
                        row.get(4)?,
                    ))
                })
                .and_then(Iterator::collect)
            })
            .expect("the rows carried forward");

        assert!(
            plan.iter()
                .any(|step| step.contains("COVERING INDEX track_studies_by_feel")),
            "{plan:?}"
        );
        assert_eq!(
            felt,
            [
                (
                    "/music/felt.flac".to_owned(),
                    Some(14),
                    Some(124.4),
                    Some(0.7),
                    Some("AQAA".to_owned())
                ),
                (
                    "/music/unfelt.flac".to_owned(),
                    None,
                    None,
                    None,
                    Some("AQAB".to_owned())
                ),
                ("/music/unstudied.flac".to_owned(), None, None, None, None),
            ]
        );
    }

    #[test]
    fn a_fresh_catalog_is_laid_out_and_stamped_with_what_this_build_writes() {
        let connection = opened();

        lay_out(&connection).expect("the schema applies");

        assert_eq!(
            stamped(&connection).expect("the stamp reads back"),
            Some(SCHEMA_FINGERPRINT)
        );
    }

    #[test]
    fn a_catalog_this_build_wrote_is_opened_again_without_being_laid_out_twice() {
        let connection = opened();

        lay_out(&connection).expect("the schema applies");

        assert!(
            lay_out(&connection).is_ok(),
            "a catalog this build wrote was not opened again"
        );
    }

    #[test]
    fn a_catalog_laid_out_at_the_first_release_is_carried_forward_not_refused() {
        let connection = opened();

        connection
            .execute_batch(V1)
            .expect("the first release's schema");
        connection
            .pragma_update(None, "user_version", as_signed(fingerprint_of(V1).0))
            .expect("the first release's stamp");

        lay_out(&connection).expect("the catalog is carried forward");

        let columns: Vec<String> = connection
            .prepare("SELECT name FROM pragma_table_info('listens')")
            .and_then(|mut query| {
                query
                    .query_map([], |row| row.get::<_, String>(0))
                    .and_then(Iterator::collect)
            })
            .expect("the columns");

        assert!(columns.contains(&"origin_device".to_owned()));
        assert!(columns.contains(&"origin_id".to_owned()));

        let kept: Vec<String> = connection
            .prepare("SELECT name FROM pragma_table_info('unheld_listens')")
            .and_then(|mut query| {
                query
                    .query_map([], |row| row.get::<_, String>(0))
                    .and_then(Iterator::collect)
            })
            .expect("the columns");

        for column in ["listen_id", "elsewhere", "origin_device", "origin_id"] {
            assert!(
                kept.contains(&column.to_owned()),
                "an unheld listen keeps no {column}"
            );
        }

        assert!(
            studies_hold_their_bands(&connection),
            "a study kept at the first release was not given a place for its bands and their peaks"
        );
        assert_eq!(
            stamped(&connection).expect("the stamp reads back"),
            Some(SCHEMA_FINGERPRINT)
        );
        assert!(lay_out(&connection).is_ok());
    }

    #[test]
    fn an_existing_catalog_reads_content_advisories_on_its_next_scan() {
        let connection = Connection::open_in_memory().expect("a catalog");

        connection.execute_batch(V1).expect("the baseline");

        let before = MIGRATIONS
            .iter()
            .position(|step| *step == TRACKS_KEEP_THEIR_CONTENT_ADVISORY)
            .expect("the advisory migration");

        for step in &MIGRATIONS[..before] {
            connection
                .execute_batch(step)
                .expect("an earlier migration");
        }

        connection.execute_batch("INSERT INTO tracks (path, title, sample_rate, channels, sample_format, codec, file_size, modified, added, seen) VALUES ('/music/song.flac', 'A song', 44100, 2, 16, 1, 100, 1, 1, 1);").expect("an existing song");
        connection
            .pragma_update(None, "user_version", as_signed(STAMPS[before].0))
            .expect("the earlier stamp");
        lay_out(&connection).expect("the advisory migration");

        let kept = connection
            .query_row(
                "SELECT title, explicit, probe_again FROM tracks",
                [],
                |row| {
                    Ok((
                        row.get::<_, String>(0)?,
                        row.get::<_, Option<bool>>(1)?,
                        row.get::<_, bool>(2)?,
                    ))
                },
            )
            .expect("the carried song");

        assert_eq!(kept, ("A song".to_owned(), None, true));
    }

    #[test]
    fn an_existing_catalog_has_its_artists_folded_once_more_on_its_next_open() {
        let connection = Connection::open_in_memory().expect("a catalog");

        connection.execute_batch(V1).expect("the baseline");

        let before = MIGRATIONS
            .iter()
            .position(|step| *step == THE_ARTISTS_ARE_FOLDED_AGAIN_ONCE)
            .expect("the fold migration");

        for step in &MIGRATIONS[..before] {
            connection
                .execute_batch(step)
                .expect("an earlier migration");
        }

        connection
            .execute_batch(
                "DROP TABLE IF EXISTS artists_fold_wanted;
                 INSERT INTO artists (id, key, name) VALUES (1, 'adam skórupa', 'Adam Skórupa');",
            )
            .expect("an existing artist");
        connection
            .pragma_update(None, "user_version", as_signed(STAMPS[before].0))
            .expect("the earlier stamp");

        lay_out(&connection).expect("the fold migration");

        let owed: bool = connection
            .query_row(
                "SELECT EXISTS (SELECT 1 FROM sqlite_master WHERE name = 'artists_fold_wanted')",
                [],
                |row| row.get(0),
            )
            .expect("the schema reads back");

        assert!(owed, "the fold was not owed after the step");
    }

    #[test]
    fn an_existing_catalog_owes_its_small_covers_a_larger_one_once_and_keeps_them_meanwhile() {
        let connection = Connection::open_in_memory().expect("a catalog");

        connection.execute_batch(V1).expect("the baseline");

        let before = MIGRATIONS
            .iter()
            .position(|step| *step == SMALL_COVERS_ARE_ASKED_FOR_A_LARGER_ONE)
            .expect("the larger covers migration");

        for step in &MIGRATIONS[..before] {
            connection
                .execute_batch(step)
                .expect("an earlier migration");
        }

        connection
            .execute_batch(
                "INSERT INTO albums (id, title, mbid, cover_art, cover_format, cover_source)
                 VALUES (1, 'Orbits', 'aadf62d6-d475-42e0-b622-e6da7a59fdf7',
                         x'89504e47', 1, 1);",
            )
            .expect("an album holding the archive's cover");
        connection
            .pragma_update(None, "user_version", as_signed(STAMPS[before].0))
            .expect("the earlier stamp");

        lay_out(&connection).expect("the larger covers migration");

        let owed: bool = connection
            .query_row(
                "SELECT EXISTS (SELECT 1 FROM sqlite_master WHERE name = 'larger_covers_wanted')",
                [],
                |row| row.get(0),
            )
            .expect("the schema reads back");
        let kept: Vec<u8> = connection
            .query_row(
                "SELECT art FROM album_covers WHERE album_id = 1",
                [],
                |row| row.get(0),
            )
            .expect("the album's cover");

        assert!(owed, "the larger covers were not owed after the step");
        assert_eq!(kept, b"\x89PNG", "the step took a held cover away");
    }

    #[test]
    fn unheld_listens_kept_before_their_ids_were_numbered_keep_them_and_never_hand_one_out_again() {
        type KeptUnheld = (i64, String, i64, i64, Option<i64>, bool, Option<Vec<u8>>);

        let connection = opened();

        connection.execute_batch(V1).expect("the baseline");

        let before = MIGRATIONS
            .iter()
            .position(|step| *step == AN_UNHELD_LISTEN_NEVER_REUSES_ITS_ID)
            .expect("the numbering migration");

        for step in &MIGRATIONS[..before] {
            connection
                .execute_batch(step)
                .expect("an earlier migration");
        }

        connection
            .execute_batch(
                "INSERT INTO unheld_listens
                        (rowid, path, span_start, at, began, heard, listen_id, elsewhere,
                         origin_device, origin_id)
                 VALUES (3, '/music/a.flac', 0, 10, 9, 500, NULL, 0, NULL, NULL),
                        (7, '/music/b.flac', 44100, 20, 19, 700, 12, 1, x'0102', 4);",
            )
            .expect("unheld listens of the older shape");
        connection
            .pragma_update(None, "user_version", as_signed(STAMPS[before].0))
            .expect("the earlier stamp");

        lay_out(&connection).expect("the numbering migration");

        let kept: Vec<KeptUnheld> = connection
            .prepare(
                "SELECT id, path, span_start, heard, listen_id, elsewhere, origin_device
                   FROM unheld_listens ORDER BY id",
            )
            .and_then(|mut query| {
                query
                    .query_map([], |row| {
                        Ok((
                            row.get(0)?,
                            row.get(1)?,
                            row.get(2)?,
                            row.get(3)?,
                            row.get(4)?,
                            row.get(5)?,
                            row.get(6)?,
                        ))
                    })
                    .and_then(Iterator::collect)
            })
            .expect("the unheld listens read back");

        connection
            .execute("DELETE FROM unheld_listens WHERE id = 7", [])
            .expect("the latest unheld listen is credited");

        let next: i64 = connection
            .query_row(
                "INSERT INTO unheld_listens (path, span_start, at)
                 VALUES ('/music/c.flac', 0, 30) RETURNING id",
                [],
                |row| row.get(0),
            )
            .expect("a later unheld listen");
        let noted = connection
            .execute(
                "INSERT INTO unheld_credited (unheld, listen) VALUES (3, 1)",
                [],
            )
            .is_err();

        assert_eq!(
            kept,
            vec![
                (3, "/music/a.flac".to_owned(), 0, 500, None, false, None),
                (
                    7,
                    "/music/b.flac".to_owned(),
                    44_100,
                    700,
                    Some(12),
                    true,
                    Some(vec![1, 2])
                ),
            ]
        );
        assert_eq!(next, 8, "the id of a listen gone was handed out again");
        assert!(noted, "a note named a listen the catalog does not hold");
        assert_eq!(
            stamped(&connection).expect("the stamp reads back"),
            Some(SCHEMA_FINGERPRINT)
        );
    }

    #[test]
    fn a_queue_kept_before_zones_is_read_back_as_the_first_zones() {
        let connection = Connection::open_in_memory().expect("a catalog");

        connection.execute_batch(V1).expect("the baseline");

        let before = MIGRATIONS
            .iter()
            .position(|step| *step == A_ZONE_KEEPS_ITS_OWN_QUEUE)
            .expect("the zones migration");

        for step in &MIGRATIONS[..before] {
            connection
                .execute_batch(step)
                .expect("an earlier migration");
        }

        connection
            .execute_batch(
                "INSERT INTO resume (id, row, at, shuffle, taken, next_first, next_last)
                     VALUES (1, 2, 3500, 1, 7, 4, 9);
                 INSERT INTO resume_rows (position, uri, span_start, span_frames)
                     VALUES (0, 'file:///music/one.flac', 0, NULL),
                            (1, 'file:///music/two.flac', 44100, 88200),
                            (2, 'file:///music/three.flac', 0, NULL);
                 INSERT INTO resume_order (position, loaded_at) VALUES (0, 10), (1, 20), (2, 30);",
            )
            .expect("a queue in the older shape");
        connection
            .pragma_update(None, "user_version", as_signed(STAMPS[before].0))
            .expect("the earlier stamp");

        lay_out(&connection).expect("the zones migration");

        let position = connection
            .query_row(
                "SELECT zone, row, at, shuffle, taken, next_first, next_last FROM resume",
                [],
                |row| {
                    Ok((
                        row.get::<_, i64>(0)?,
                        row.get::<_, i64>(1)?,
                        row.get::<_, i64>(2)?,
                        row.get::<_, i64>(3)?,
                        row.get::<_, i64>(4)?,
                        row.get::<_, Option<i64>>(5)?,
                        row.get::<_, Option<i64>>(6)?,
                    ))
                },
            )
            .expect("the first zone's position");
        let rows: Vec<(i64, i64, String, i64, Option<i64>)> = connection
            .prepare(
                "SELECT zone, position, uri, span_start, span_frames FROM resume_rows
                  ORDER BY zone, position",
            )
            .expect("a statement")
            .query_map([], |row| {
                Ok((
                    row.get(0)?,
                    row.get(1)?,
                    row.get(2)?,
                    row.get(3)?,
                    row.get(4)?,
                ))
            })
            .expect("the rows")
            .collect::<std::result::Result<_, rusqlite::Error>>()
            .expect("every row");
        let order: Vec<(i64, i64, i64)> = connection
            .prepare("SELECT zone, position, loaded_at FROM resume_order ORDER BY position")
            .expect("a statement")
            .query_map([], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))
            .expect("the order")
            .collect::<std::result::Result<_, rusqlite::Error>>()
            .expect("every order row");

        assert_eq!(position, (1, 2, 3500, 1, 7, Some(4), Some(9)));
        assert_eq!(
            rows,
            [
                (1, 0, "file:///music/one.flac".to_owned(), 0, None),
                (
                    1,
                    1,
                    "file:///music/two.flac".to_owned(),
                    44100,
                    Some(88200)
                ),
                (1, 2, "file:///music/three.flac".to_owned(), 0, None),
            ]
        );
        assert_eq!(order, [(1, 0, 10), (1, 1, 20), (1, 2, 30)]);
        assert_eq!(
            stamped(&connection).expect("the stamp reads back"),
            Some(SCHEMA_FINGERPRINT)
        );
    }

    #[test]
    fn a_catalog_from_before_queues_kept_their_repeat_names_none_and_holds_one_afterwards() {
        let connection = Connection::open_in_memory().expect("a catalog");

        refolding_on(&connection).expect("the refold");
        connection.execute_batch(V1).expect("the baseline");

        let before = MIGRATIONS
            .iter()
            .position(|step| *step == A_QUEUE_KEEPS_ITS_REPEAT)
            .expect("the repeat migration");

        for step in &MIGRATIONS[..before] {
            connection
                .execute_batch(step)
                .expect("an earlier migration");
        }

        connection
            .execute_batch(
                "INSERT INTO resume (zone, row, at, shuffle, taken) VALUES (1, 2, 3500, 1, 7);",
            )
            .expect("a place in the older shape");
        connection
            .pragma_update(None, "user_version", as_signed(STAMPS[before].0))
            .expect("the earlier stamp");

        lay_out(&connection).expect("the repeat migration");

        let kept: (i64, i64, i64, Option<i64>) = connection
            .query_row("SELECT row, at, shuffle, repeat FROM resume", [], |row| {
                Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?))
            })
            .expect("the place kept");
        let held = connection.execute("UPDATE resume SET repeat = 2", []);
        let refused = connection.execute("UPDATE resume SET repeat = 3", []);

        assert_eq!(kept, (2, 3500, 1, None));
        assert_eq!(held, Ok(1));
        assert!(refused.is_err(), "a repeat no mode names was kept");
        assert_eq!(
            stamped(&connection).expect("the stamp reads back"),
            Some(SCHEMA_FINGERPRINT)
        );
    }

    #[test]
    fn an_album_and_an_artist_a_blank_tag_named_are_let_go_and_the_named_ones_stay() {
        let connection = Connection::open_in_memory().expect("a catalog");

        connection.execute_batch(V1).expect("the baseline");

        let before = MIGRATIONS
            .iter()
            .position(|step| *step == A_BLANK_TAG_NAMES_NO_ALBUM_OR_ARTIST)
            .expect("the blank-tag migration");

        for step in &MIGRATIONS[..before] {
            connection
                .execute_batch(step)
                .expect("an earlier migration");
        }

        connection
            .execute_batch(
                "INSERT INTO artists (id, key, name) VALUES (1, '', ''), (2, 'ada', 'Ada');
                 INSERT INTO albums (id, title, artist_id) VALUES (1, ' ', 1), (2, 'Takk', 2);
                 INSERT INTO tracks (path, title, artist, artist_id, album_id, sample_rate, channels, sample_format, codec, file_size, modified, added, seen)
                      VALUES ('/music/blank.opus', 'Blank', '', 1, 1, 48000, 2, 16, 3, 100, 1, 1, 1),
                             ('/music/named.flac', 'Named', 'Ada', 2, 2, 44100, 2, 16, 1, 100, 1, 1, 1);
                 UPDATE settle_owed SET owed = 0;",
            )
            .expect("a catalog holding a blank album and artist");
        connection
            .pragma_update(None, "user_version", as_signed(STAMPS[before].0))
            .expect("the earlier stamp");

        lay_out(&connection).expect("the blank-tag migration");
        connection
            .execute_batch(store::ORPHANS)
            .expect("the orphans swept");

        let read = |sql: &str| -> Vec<(Option<i64>, Option<i64>)> {
            let mut statement = connection.prepare(sql).expect("the query");
            statement
                .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))
                .expect("the rows")
                .collect::<rusqlite::Result<_>>()
                .expect("each row")
        };
        let owed: bool = connection
            .query_row("SELECT owed FROM settle_owed", [], |row| row.get(0))
            .expect("the settle mark");

        assert_eq!(
            read("SELECT artist_id, album_id FROM tracks ORDER BY id"),
            vec![(None, None), (Some(2), Some(2))]
        );
        assert_eq!(
            read("SELECT id, artist_id FROM albums"),
            vec![(Some(2), Some(2))]
        );
        assert_eq!(read("SELECT id, id FROM artists"), vec![(Some(2), Some(2))]);
        assert!(owed);
    }

    #[test]
    fn a_catalog_from_before_collaborations_were_weighed_credits_each_artist_once_opened() {
        let mut connection = opened();
        let before = MIGRATIONS
            .iter()
            .position(|step| *step == A_COLLABORATION_IS_CREDITED_TO_ITS_ARTISTS)
            .expect("the step weighing collaborations");

        refolding_on(&connection).expect("the refolding function");
        connection.execute_batch(V1).expect("the baseline");

        for step in &MIGRATIONS[..before] {
            connection.execute_batch(step).expect("an earlier step");
        }

        connection
            .execute_batch(
                "INSERT INTO artists (id, key, name) VALUES (1, 'bbno$', 'bbno$'),
                                                            (2, 'bbno$ & ironmouse', 'bbno$ & Ironmouse');
                 INSERT INTO albums (id, title, artist_id) VALUES (1, 'Two', 1), (2, 'Both', 2);
                 INSERT INTO tracks (path, title, artist, artist_id, album_id, sample_rate, channels, sample_format, codec, file_size, modified, added, seen)
                      VALUES ('/music/two.flac', 'Two', 'bbno$', 1, 1, 44100, 2, 16, 1, 100, 1, 1, 1),
                             ('/music/both.flac', 'Both', 'bbno$ & Ironmouse', 2, 2, 44100, 2, 16, 1, 100, 1, 1, 1);
                 UPDATE settle_owed SET owed = 0;",
            )
            .expect("a catalog holding a collaboration as one artist");
        connection
            .pragma_update(None, "user_version", as_signed(STAMPS[before].0))
            .expect("the earlier stamp");

        lay_out(&connection).expect("the step weighing collaborations");

        let owed: bool = connection
            .query_row("SELECT owed FROM settle_owed", [], |row| row.get(0))
            .expect("the settle mark");

        store::settle_the_credits_if_owed(&mut connection).expect("the credits settled");

        let credited: Vec<(String, String)> = connection
            .prepare(
                "SELECT t.title, r.name FROM track_credits c
                   JOIN tracks t ON t.id = c.track_id JOIN artists r ON r.id = c.artist_id
                  ORDER BY t.title, r.name",
            )
            .and_then(|mut read| {
                read.query_map([], |row| Ok((row.get(0)?, row.get(1)?)))
                    .and_then(Iterator::collect)
            })
            .expect("the credits");
        let billed: (String, String, i64) = connection
            .query_row(
                "SELECT t.artist, r.name, (SELECT count(*) FROM collaborations WHERE artist_id = 2)
                   FROM tracks t JOIN artists r ON r.id = t.artist_id WHERE t.title = 'Both'",
                [],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
            )
            .expect("the collaboration's track");

        assert!(owed);
        assert_eq!(
            credited,
            vec![
                ("Both".to_owned(), "Ironmouse".to_owned()),
                ("Both".to_owned(), "bbno$".to_owned()),
            ]
        );
        assert_eq!(
            billed,
            ("bbno$ & Ironmouse".to_owned(), "bbno$".to_owned(), 1)
        );
    }

    #[test]
    fn a_song_kept_before_each_artist_was_named_apart_reads_as_its_one_artist() {
        let connection = opened();
        let before = MIGRATIONS
            .iter()
            .position(|step| *step == A_KEPT_SONG_NAMES_EACH_ARTIST_APART)
            .expect("the step naming each artist apart");

        refolding_on(&connection).expect("the refolding function");
        connection.execute_batch(V1).expect("the baseline");

        for step in &MIGRATIONS[..before] {
            connection.execute_batch(step).expect("an earlier step");
        }

        connection
            .execute_batch(
                "INSERT INTO kept_songs (source, video, title, artist, album, asked)
                      VALUES ('tube', 'abc123', 'Harbour Lights', 'The Orbiters, Guest', 'Kept', 1),
                             ('tube', 'def456', 'Low Tide', NULL, NULL, 1);
                 INSERT INTO explore_artists (id, catalog, scheme, artist_key, day)
                      VALUES (1, 'subsonic', 'subsonic', 'the orbiters', 1);
                 INSERT INTO explore_songs (artist_id, position, song_id, title, artist)
                      VALUES (1, 0, 's1', 'Harbour Lights', 'The Orbiters');",
            )
            .expect("songs kept under one line of artists");
        connection
            .pragma_update(None, "user_version", as_signed(STAMPS[before].0))
            .expect("the earlier stamp");

        lay_out(&connection).expect("the step naming each artist apart");

        let kept: Vec<Option<ArtistNames>> = connection
            .prepare("SELECT artists FROM kept_songs ORDER BY id")
            .and_then(|mut read| {
                read.query_map([], |row| {
                    Ok(row
                        .get::<_, Option<String>>(0)?
                        .as_deref()
                        .and_then(ArtistNames::read_kept))
                })
                .and_then(Iterator::collect)
            })
            .expect("the kept songs");
        let explored: Option<String> = connection
            .query_row("SELECT artists FROM explore_songs", [], |row| row.get(0))
            .expect("the explored song");

        assert_eq!(kept, vec![ArtistNames::one("The Orbiters, Guest"), None]);
        assert_eq!(
            explored.as_deref().and_then(ArtistNames::read_kept),
            ArtistNames::one("The Orbiters")
        );
        assert_eq!(
            stamped(&connection).expect("the stamp reads back"),
            Some(SCHEMA_FINGERPRINT)
        );
    }

    #[test]
    fn a_catalog_from_before_pictures_were_kept_apart_keeps_every_cover_portrait_and_print() {
        type Pictured = (i64, Option<i64>, Vec<u8>);

        let connection = opened();
        let before = MIGRATIONS
            .iter()
            .position(|step| *step == A_PICTURE_IS_KEPT_APART_FROM_THE_ROW_IT_PICTURES)
            .expect("the step keeping pictures apart");
        let cover: Vec<u8> = (0..300_000_u32).map(|at| (at % 251) as u8).collect();
        let portrait: Vec<u8> = (0..90_000_u32).map(|at| (at % 241) as u8).collect();
        let pictured = |statement: &str| -> Vec<Pictured> {
            connection
                .prepare(statement)
                .and_then(|mut read| {
                    read.query_map([], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))
                        .and_then(Iterator::collect)
                })
                .expect("the pictures read back")
        };
        let prints = || -> Vec<Option<String>> {
            connection
                .prepare("SELECT cover_print FROM albums ORDER BY id")
                .and_then(|mut read| {
                    read.query_map([], |row| row.get(0))
                        .and_then(Iterator::collect)
                })
                .expect("the prints read back")
        };

        refolding_on(&connection).expect("the refolding function");
        connection.execute_batch(V1).expect("the baseline");

        for step in &MIGRATIONS[..before] {
            connection.execute_batch(step).expect("an earlier step");
        }

        connection
            .execute(
                "INSERT INTO albums (id, title, mbid, cover_art, cover_format, cover_source)
                      VALUES (1, 'Orbits', 'aadf62d6-d475-42e0-b622-e6da7a59fdf7', ?1, 2, 1),
                             (2, 'Tideline', NULL, ?2, NULL, 0),
                             (3, 'Bare', NULL, NULL, NULL, 0)",
                params![cover, &cover[..40]],
            )
            .expect("albums of before");
        connection
            .execute(
                "INSERT INTO artists (id, key, name, portrait, portrait_format, favourite)
                      VALUES (1, 'the orbiters', 'The Orbiters', ?1, 1, 7),
                             (2, 'unseen', 'Unseen', NULL, NULL, NULL)",
                params![portrait],
            )
            .expect("artists of before");
        connection
            .pragma_update(None, "user_version", as_signed(STAMPS[before].0))
            .expect("the earlier stamp");

        let printed_before = prints();

        lay_out(&connection).expect("the step keeping pictures apart");

        let left_in_the_rows: i64 = connection
            .query_row(
                "SELECT (SELECT count(*) FROM pragma_table_info('albums')
                          WHERE name IN ('cover_art', 'cover_format'))
                      + (SELECT count(*) FROM pragma_table_info('artists')
                          WHERE name IN ('portrait', 'portrait_format'))",
                [],
                |row| row.get(0),
            )
            .expect("the columns");
        let kept_beside: (String, i64, i64) = connection
            .query_row(
                "SELECT a.mbid, a.cover_source, r.favourite FROM albums a, artists r
                  WHERE a.id = 1 AND r.id = 1",
                [],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
            )
            .expect("what the rows held beside their pictures");

        assert_eq!(
            pictured("SELECT album_id, format, art FROM album_covers ORDER BY album_id"),
            vec![(1, Some(2), cover.clone()), (2, None, cover[..40].to_vec())]
        );
        assert_eq!(
            pictured("SELECT artist_id, format, portrait FROM artist_portraits ORDER BY artist_id"),
            vec![(1, Some(1), portrait)]
        );
        assert_eq!(left_in_the_rows, 0);
        assert_eq!(
            kept_beside,
            ("aadf62d6-d475-42e0-b622-e6da7a59fdf7".to_owned(), 1, 7)
        );
        assert_eq!(prints(), printed_before);
        assert!(printed_before[0].is_some() && printed_before[2].is_none());

        connection
            .execute(
                "UPDATE album_covers SET art = ?1 WHERE album_id = 1",
                params![&cover[..40]],
            )
            .expect("a cover replaced");

        assert_eq!(prints()[0], printed_before[1]);
        assert_eq!(
            stamped(&connection).expect("the stamp reads back"),
            Some(SCHEMA_FINGERPRINT)
        );
    }

    fn studies_hold_their_bands(connection: &Connection) -> bool {
        connection
            .query_row(
                "SELECT count(*) FROM pragma_table_info('track_studies') WHERE name IN ('band_levels', 'band_peaks')",
                [],
                |row| row.get::<_, i64>(0),
            )
            .expect("the columns")
            == 2
    }

    #[test]
    fn a_release_landed_before_its_credit_was_kept_is_asked_again_and_one_with_its_credit_is_not() {
        let connection = opened();
        let before = MIGRATIONS
            .iter()
            .position(|step| *step == RELEASES_LANDED_WITHOUT_THEIR_CREDIT_ARE_ASKED_AGAIN)
            .expect("the step that asks again");

        connection
            .execute_batch(V1)
            .expect("the first release's schema");

        for step in &MIGRATIONS[..before] {
            connection.execute_batch(step).expect("an earlier step");
        }

        connection
            .pragma_update(None, "user_version", as_signed(STAMPS[before].0))
            .expect("the earlier stamp");
        connection
            .execute_batch(
                "INSERT INTO albums (id, title, mbid, release_title, answered)
                 VALUES (1, 'Uncredited', 'b84ee12a-09ef-421b-82de-0441a926375b', 'Tideline', 500),
                        (2, 'Credited', 'a5bdf1b3-0cd8-3a1e-9e3a-0a4b1a4c4f0e', 'Seasons', 500),
                        (3, 'Never answered', NULL, NULL, NULL);
                 INSERT INTO release_credits (album_id, position, name, joined_by)
                 VALUES (2, 0, 'Example Band', '');",
            )
            .expect("albums landed earlier");

        lay_out(&connection).expect("the catalog is carried forward");

        let answered = |id: i64| -> Option<i64> {
            connection
                .query_row("SELECT answered FROM albums WHERE id = ?1", [id], |row| {
                    row.get(0)
                })
                .expect("an album")
        };

        assert_eq!(answered(1), Some(1));
        assert_eq!(answered(2), Some(500));
        assert_eq!(answered(3), None);
    }

    #[test]
    fn a_catalog_from_before_its_answers_and_kept_songs_were_indexed_keeps_them_and_finds_them() {
        let connection = Connection::open_in_memory().expect("a catalog");

        connection.execute_batch(V1).expect("the baseline");

        let before = MIGRATIONS
            .iter()
            .position(|step| *step == ANSWERS_ARE_READ_IN_THE_ORDER_THEY_WERE_TAKEN)
            .expect("the first indexing step");

        for step in &MIGRATIONS[..before] {
            connection
                .execute_batch(step)
                .expect("an earlier migration");
        }

        connection
            .execute_batch(
                "INSERT INTO tracks (path, title, sample_rate, channels, sample_format, codec,
                                     file_size, modified, added, seen)
                 VALUES ('/music/held.flac', 'Held', 44100, 2, 16, 1, 100, 1, 1, 1);
                 INSERT INTO lyrics_kept (path, span_start, text, taken)
                 VALUES ('/music/held.flac', 0, 'la', 1), ('/music/gone.flac', 0, 'la', 1);
                 INSERT INTO lyrics_ahead (path, span_start, ahead_ms)
                 VALUES ('/music/ahead.flac', 0, 50);
                 INSERT INTO discography_songs
                        (release_group, recording_mbid, release_mbid, release_title, released, kind,
                         disc, position, title, artist, length_ms, words, folded)
                 VALUES ('g', 'r1', 'm', 'Odes', '1999', 'Album', 1, 1, 'Daybreak', 'Ada', 180000,
                         'daybreak', ' daybreak ada odes '),
                        ('g', 'r2', 'm', 'Odes', '1999', 'Album', 1, 2, 'Nightfall', 'Ada', NULL,
                         'nightfall', ' nightfall ada odes ');",
            )
            .expect("a catalog of the earlier shape");
        connection
            .pragma_update(None, "user_version", as_signed(STAMPS[before].0))
            .expect("the earlier stamp");

        lay_out(&connection).expect("the indexing steps");

        let strings = |sql: &str| -> Vec<String> {
            connection
                .prepare(sql)
                .and_then(|mut query| {
                    query
                        .query_map([], |row| row.get(0))
                        .and_then(Iterator::collect)
                })
                .expect("the rows")
        };
        let indexes = strings("SELECT name FROM sqlite_master WHERE type = 'index' ORDER BY name");

        assert!(indexes.contains(&"track_studies_by_learnt".to_owned()));
        assert!(indexes.contains(&"lyrics_kept_by_taken".to_owned()));
        assert!(indexes.contains(&"discography_songs_by_recording".to_owned()));
        assert_eq!(
            strings(
                "SELECT recording_mbid || ':' || title || ':' || coalesce(length_ms, '-')
                   FROM discography_songs ORDER BY release_group, recording_mbid"
            ),
            vec!["r1:Daybreak:180000".to_owned(), "r2:Nightfall:-".to_owned()]
        );
        assert_eq!(
            strings(
                "SELECT s.recording_mbid FROM discography_songs s
                  WHERE s.id IN (SELECT rowid FROM discography_songs_fts WHERE folded LIKE '% nigh%')"
            ),
            vec!["r2".to_owned()]
        );
        assert_eq!(
            strings("SELECT path FROM lyric_keys_let_go ORDER BY path"),
            vec![
                "/music/ahead.flac".to_owned(),
                "/music/gone.flac".to_owned()
            ]
        );

        connection
            .execute_batch(
                "DELETE FROM discography_songs WHERE recording_mbid = 'r2';
                 INSERT INTO discography_songs
                        (release_group, recording_mbid, release_mbid, release_title, disc,
                         position, title, artist, words, folded)
                 VALUES ('h', 'r3', 'n', 'Later', 1, 1, 'Nightjar', 'Ada', 'nightjar',
                         ' nightjar ada later ');",
            )
            .expect("a discography landed again");
        connection
            .execute_batch(store::ORPHANS)
            .expect("the orphans swept");

        assert_eq!(
            strings(
                "SELECT s.recording_mbid FROM discography_songs s
                  WHERE s.id IN (SELECT rowid FROM discography_songs_fts WHERE folded LIKE '% nigh%')"
            ),
            vec!["r3".to_owned()]
        );
        assert_eq!(
            strings("SELECT path FROM lyrics_kept"),
            vec!["/music/held.flac".to_owned()]
        );
        assert!(strings("SELECT path FROM lyrics_ahead").is_empty());
    }

    fn plan_of(connection: &Connection, sql: &str) -> String {
        connection
            .prepare(&format!("EXPLAIN QUERY PLAN {sql}"))
            .and_then(|mut statement| {
                statement
                    .query_map([], |row| row.get::<_, String>(3))?
                    .collect::<rusqlite::Result<Vec<_>>>()
            })
            .expect("a plan")
            .join("; ")
    }

    #[test]
    fn a_catalog_laid_before_the_lookup_indexes_keeps_its_rows_and_gains_them() {
        let connection = opened();
        let before = MIGRATIONS
            .iter()
            .position(|step| *step == THE_PATHS_A_REMOVAL_OR_A_MOVE_LOOKS_UP_ARE_INDEXED)
            .expect("the step that indexes them");

        connection
            .execute_batch(V1)
            .expect("the first release's schema");

        for step in &MIGRATIONS[..before] {
            connection.execute_batch(step).expect("an earlier step");
        }

        connection
            .pragma_update(None, "user_version", as_signed(STAMPS[before].0))
            .expect("the earlier stamp");
        connection
            .execute_batch(
                "INSERT INTO retagged_sheets (sheet, file, scope, field, was, wrote)
                 VALUES ('a.cue', 'a.flac', -1, 'TITLE', NULL, 'Tideline');",
            )
            .expect("a note kept earlier");

        assert!(
            plan_of(
                &connection,
                "SELECT 1 FROM retagged_sheets WHERE file = 'a.flac'"
            )
            .contains("SCAN")
        );

        lay_out(&connection).expect("the catalog is carried forward");

        let kept: i64 = connection
            .query_row("SELECT count(*) FROM retagged_sheets", [], |row| row.get(0))
            .expect("the notes");

        assert_eq!(kept, 1);

        for (sql, index) in [
            (
                "DELETE FROM wants WHERE offered = 'file:///a.flac'",
                "wants_by_offered",
            ),
            (
                "UPDATE retagged_sheets SET file = 'b.flac' WHERE file = 'a.flac'",
                "retagged_sheets_by_file",
            ),
            (
                "UPDATE offered_step_rows SET path = 'b.flac' WHERE path = 'a.flac'",
                "offered_step_rows_by_path",
            ),
        ] {
            let plan = plan_of(&connection, sql);

            assert!(plan.contains(index), "{sql} was planned as {plan}");
        }
    }

    #[test]
    fn a_study_kept_before_the_feel_was_measured_keeps_its_figures_and_reads_as_unfelt() {
        let connection = opened();
        let before = MIGRATIONS
            .iter()
            .position(|step| *step == A_STUDY_KEEPS_THE_FEEL_OF_THE_MUSIC)
            .expect("the step that keeps the feel");

        refolding_on(&connection).expect("the refolding function");
        connection
            .execute_batch(V1)
            .expect("the first release's schema");

        for step in &MIGRATIONS[..before] {
            connection.execute_batch(step).expect("an earlier step");
        }

        connection
            .pragma_update(None, "user_version", as_signed(STAMPS[before].0))
            .expect("the earlier stamp");
        connection
            .execute_batch(
                "PRAGMA foreign_keys = OFF;
                 INSERT INTO track_studies (track_id, studied, studied_under, verdict, peak, rms,
                                            true_peak, loudness, clipped, mono_as_stereo,
                                            band_levels, band_peaks)
                 VALUES (1, 1, 9, 'genuine', 0.5, 0.1, 0.5, -9.5, 0, 0, zeroblob(29),
                         zeroblob(554));
                 PRAGMA foreign_keys = ON;",
            )
            .expect("a study kept earlier");

        lay_out(&connection).expect("the catalog is carried forward");

        let (loudness, peaks, felt, tempo): (f64, i64, Option<i64>, Option<f64>) = connection
            .query_row(
                "SELECT loudness, length(band_peaks), felt_under, tempo FROM track_studies",
                [],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
            )
            .expect("the study carried forward");
        let refused = connection.execute(
            "UPDATE track_studies SET felt_under = 1, musical_key = 24, energy = 0.5",
            [],
        );

        assert_eq!(loudness, -9.5);
        assert_eq!(peaks, 554);
        assert_eq!(felt, None);
        assert_eq!(tempo, None);
        assert!(refused.is_err(), "a key no wheel holds was kept");
    }

    #[test]
    fn a_study_kept_before_what_is_measured_alone_was_stamped_is_read_in_the_order_it_was_studied()
    {
        let connection = opened();
        let before = MIGRATIONS
            .iter()
            .position(|step| *step == A_STUDY_KEEPS_WHEN_IT_WAS_MEASURED_ALONE)
            .expect("the step that stamps what is measured alone");

        refolding_on(&connection).expect("the refolding function");
        connection
            .execute_batch(V1)
            .expect("the first release's schema");

        for step in &MIGRATIONS[..before] {
            connection.execute_batch(step).expect("an earlier step");
        }

        connection
            .pragma_update(None, "user_version", as_signed(STAMPS[before].0))
            .expect("the earlier stamp");
        connection
            .execute_batch(
                "PRAGMA foreign_keys = OFF;
                 INSERT INTO track_studies (track_id, studied, studied_under, verdict, peak, rms,
                                            true_peak, clipped, mono_as_stereo, band_levels,
                                            band_peaks, felt_under, tempo)
                 VALUES (1, 50, 9, 'genuine', 0.5, 0.1, 0.5, 0, 0, zeroblob(29), zeroblob(554),
                         1, 126.0),
                        (2, 30, 9, 'fake', 0.5, 0.1, 0.5, 0, 0, zeroblob(29), zeroblob(554),
                         NULL, NULL);
                 PRAGMA foreign_keys = ON;",
            )
            .expect("studies kept earlier");

        lay_out(&connection).expect("the catalog is carried forward");

        let read = |sql: &str| -> Vec<(i64, i64, Option<i64>)> {
            connection
                .prepare(sql)
                .and_then(|mut query| {
                    query
                        .query_map([], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))
                        .and_then(Iterator::collect)
                })
                .expect("the studies carried forward")
        };
        let learnt = read(
            "SELECT track_id, coalesce(measured_alone, studied), measured_alone
               FROM track_studies ORDER BY coalesce(measured_alone, studied)",
        );
        let indexes: Vec<String> = connection
            .prepare("SELECT name FROM sqlite_master WHERE type = 'index' ORDER BY name")
            .and_then(|mut query| {
                query
                    .query_map([], |row| row.get(0))
                    .and_then(Iterator::collect)
            })
            .expect("the indexes");

        assert_eq!(learnt, [(2, 30, None), (1, 50, None)]);
        assert!(indexes.contains(&"track_studies_by_learnt".to_owned()));
        assert!(!indexes.contains(&"track_studies_by_studied".to_owned()));
    }

    #[test]
    fn a_catalog_from_before_new_releases_were_looked_for_keeps_its_artists_and_asks_each_afresh() {
        let connection = opened();
        let before = MIGRATIONS
            .iter()
            .position(|step| *step == NEW_RELEASES_ARE_LOOKED_FOR)
            .expect("the step that looks for new releases");

        refolding_on(&connection).expect("the refolding function");
        connection
            .execute_batch(V1)
            .expect("the first release's schema");

        for step in &MIGRATIONS[..before] {
            connection.execute_batch(step).expect("an earlier step");
        }

        connection
            .pragma_update(None, "user_version", as_signed(STAMPS[before].0))
            .expect("the earlier stamp");
        connection
            .execute_batch(
                "INSERT INTO artists (id, key, name, mbid, favourite)
                      VALUES (4, 'the orbiters', 'The Orbiters',
                              'b1c2d3e4-f5a6-4b7c-8d9e-0f1a2b3c4d5e', 7);",
            )
            .expect("a catalog holding an artist");

        lay_out(&connection).expect("the catalog is carried forward");

        let kept: (String, Option<i64>) = connection
            .query_row(
                "SELECT name, favourite FROM artists WHERE id = 4",
                [],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .expect("the artist carried forward");
        let asked: i64 = connection
            .query_row("SELECT count(*) FROM new_releases_asked", [], |row| {
                row.get(0)
            })
            .expect("the asked stamps");
        let found = connection.execute(
            "INSERT INTO new_releases (release_group, artist_id, title, first_released, found)
                  VALUES ('c1d2e3f4-a5b6-4c7d-8e9f-0a1b2c3d4e5f', 4, 'Tidal', '2026-11-20', 1)",
            [],
        );
        let undated = connection.execute(
            "INSERT INTO new_releases (release_group, artist_id, title, found)
                  VALUES ('d1e2f3a4-b5c6-4d7e-8f9a-0b1c2d3e4f5a', 4, 'Undated', 1)",
            [],
        );

        connection
            .execute("DELETE FROM artists WHERE id = 4", [])
            .expect("the artist let go");

        let left: i64 = connection
            .query_row("SELECT count(*) FROM new_releases", [], |row| row.get(0))
            .expect("what was found");

        assert_eq!(kept, ("The Orbiters".to_owned(), Some(7)));
        assert_eq!(asked, 0);
        assert_eq!(found.ok(), Some(1));
        assert!(undated.is_err(), "a release with no date was kept as new");
        assert_eq!(left, 0);
    }

    #[test]
    fn peaks_kept_as_one_moment_are_forgotten_and_peaks_kept_over_moments_stay() {
        let connection = opened();
        let before = MIGRATIONS
            .iter()
            .position(|step| *step == PEAKS_KEPT_AS_ONE_MOMENT_ARE_MEASURED_AGAIN)
            .expect("the step that forgets them");

        connection
            .execute_batch(V1)
            .expect("the first release's schema");

        for step in &MIGRATIONS[..before] {
            connection.execute_batch(step).expect("an earlier step");
        }

        connection
            .pragma_update(None, "user_version", as_signed(STAMPS[before].0))
            .expect("the earlier stamp");
        connection
            .execute_batch(
                "PRAGMA foreign_keys = OFF;
                 INSERT INTO track_studies (track_id, studied, studied_under, verdict, peak, rms,
                                            true_peak, clipped, mono_as_stereo, band_levels, band_peaks)
                 VALUES (1, 1, 1, 'genuine', 0.5, 0.1, 0.5, 0, 0, zeroblob(29), zeroblob(58)),
                        (2, 1, 1, 'genuine', 0.5, 0.1, 0.5, 0, 0, zeroblob(29), zeroblob(472));
                 PRAGMA foreign_keys = ON;",
            )
            .expect("studies kept earlier");

        lay_out(&connection).expect("the catalog is carried forward");

        let peaks = |id: i64| -> Option<i64> {
            connection
                .query_row(
                    "SELECT length(band_peaks) FROM track_studies WHERE track_id = ?1",
                    [id],
                    |row| row.get(0),
                )
                .expect("a study")
        };

        assert_eq!(peaks(1), None);
        assert_eq!(peaks(2), Some(472));
    }

    #[test]
    fn a_catalog_of_before_years_were_kept_keeps_what_it_held_and_gains_an_empty_table() {
        let connection = opened();
        let before = MIGRATIONS
            .iter()
            .position(|step| *step == A_YEAR_OVER_IS_KEPT_AS_IT_WAS_HEARD)
            .expect("the step that keeps a year");

        connection
            .execute_batch(V1)
            .expect("the first release's schema");

        for step in &MIGRATIONS[..before] {
            connection.execute_batch(step).expect("an earlier step");
        }

        connection
            .pragma_update(None, "user_version", as_signed(STAMPS[before].0))
            .expect("the earlier stamp");
        connection
            .execute("INSERT INTO roots (id, path) VALUES (1, '/music')", [])
            .expect("a root held before");

        lay_out(&connection).expect("the catalog is carried forward");

        let count = |table: &str| -> i64 {
            connection
                .query_row(&format!("SELECT count(*) FROM {table}"), [], |row| {
                    row.get(0)
                })
                .expect("the table")
        };

        assert_eq!(count("roots"), 1);
        assert_eq!(count("wrapped_years"), 0);
        assert_eq!(
            stamped(&connection).expect("the stamp reads back"),
            Some(SCHEMA_FINGERPRINT)
        );
    }

    #[test]
    fn a_catalog_from_before_versions_were_kept_beside_their_song_keeps_its_choices_and_streams_none()
     {
        let connection = opened();
        let before = MIGRATIONS
            .iter()
            .position(|step| *step == A_SONG_KEEPS_ITS_VERSIONS_BESIDE_IT)
            .expect("the step that keeps versions beside their song");

        connection
            .execute_batch(V1)
            .expect("the first release's schema");

        for step in &MIGRATIONS[..before] {
            connection.execute_batch(step).expect("an earlier step");
        }

        connection
            .pragma_update(None, "user_version", as_signed(STAMPS[before].0))
            .expect("the earlier stamp");
        connection
            .execute_batch(
                "INSERT INTO tracks (id, path, title, sample_rate, channels, sample_format, codec, file_size, modified, added, seen)
                 VALUES (1, 'lantern.opus', 'Lantern', 48000, 2, 1, 7, 10, 1, 1, 1),
                        (2, 'lantern.flac', 'Lantern', 44100, 2, 1, 1, 10, 1, 1, 1),
                        (3, 'time.opus', 'Time', 48000, 2, 1, 7, 10, 1, 1, 1);
                 INSERT INTO versions_chosen (track, held, served, chosen)
                 VALUES (1, 2, NULL, 1), (3, NULL, 'tidal:track/7', 1);",
            )
            .expect("versions chosen before");

        lay_out(&connection).expect("the catalog is carried forward");

        let held: Vec<(i64, i64)> = connection
            .prepare("SELECT track, copy FROM versions_held")
            .and_then(|mut statement| {
                statement
                    .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))
                    .and_then(|rows| rows.collect())
            })
            .expect("the versions held");
        let chosen: Vec<(i64, Option<i64>)> = connection
            .prepare("SELECT track, held FROM versions_chosen ORDER BY track")
            .and_then(|mut statement| {
                statement
                    .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))
                    .and_then(|rows| rows.collect())
            })
            .expect("the versions chosen");
        let kept: i64 = connection
            .query_row("SELECT count(*) FROM versions_kept", [], |row| row.get(0))
            .expect("the versions kept");

        assert_eq!(held, [(1, 2)]);
        assert_eq!(chosen, [(1, Some(2))]);
        assert_eq!(kept, 0);
    }

    #[test]
    fn a_catalog_from_before_versions_were_chosen_keeps_its_tracks_and_gains_the_table() {
        let connection = opened();
        let before = MIGRATIONS
            .iter()
            .position(|step| *step == A_SONG_PLAYS_THE_VERSION_CHOSEN_FOR_IT)
            .expect("the step that keeps a chosen version");

        connection
            .execute_batch(V1)
            .expect("the first release's schema");

        for step in &MIGRATIONS[..before] {
            connection.execute_batch(step).expect("an earlier step");
        }

        connection
            .pragma_update(None, "user_version", as_signed(STAMPS[before].0))
            .expect("the earlier stamp");
        connection
            .execute_batch(
                "INSERT INTO tracks (id, path, title, sample_rate, channels, sample_format, codec, file_size, modified, added, seen)
                 VALUES (1, 'lantern.opus', 'Lantern', 48000, 2, 1, 7, 10, 1, 1, 1),
                        (2, 'lantern.flac', 'Lantern', 44100, 2, 1, 1, 10, 1, 1, 1);",
            )
            .expect("tracks held before");

        lay_out(&connection).expect("the catalog is carried forward");

        connection
            .execute_batch(
                "INSERT INTO versions_chosen (track, held, served, chosen) VALUES (1, 2, NULL, 1);
                 DELETE FROM tracks WHERE id = 2;",
            )
            .expect("a version is chosen and its copy taken away");

        let count = |table: &str| -> i64 {
            connection
                .query_row(&format!("SELECT count(*) FROM {table}"), [], |row| {
                    row.get(0)
                })
                .expect("the table")
        };

        assert_eq!(count("tracks"), 1);
        assert_eq!(count("versions_chosen"), 0);
        assert!(
            connection
                .execute(
                    "INSERT INTO versions_chosen (track, held, served, chosen) VALUES (1, NULL, NULL, 1)",
                    [],
                )
                .is_err(),
            "a version that names nothing was kept"
        );
        assert_eq!(
            stamped(&connection).expect("the stamp reads back"),
            Some(SCHEMA_FINGERPRINT)
        );
    }

    #[test]
    fn a_catalog_from_before_keeps_is_carried_forward() {
        let connection = opened();
        let before = MIGRATIONS
            .iter()
            .position(|step| *step == SONGS_KEPT_FROM_A_SERVICE)
            .expect("the step that keeps a song");

        connection
            .execute_batch(V1)
            .expect("the first release's schema");

        for step in &MIGRATIONS[..before] {
            connection.execute_batch(step).expect("an earlier step");
        }

        connection
            .pragma_update(None, "user_version", as_signed(STAMPS[before].0))
            .expect("the earlier stamp");
        connection
            .execute("INSERT INTO roots (id, path) VALUES (1, '/music')", [])
            .expect("a root held before");

        lay_out(&connection).expect("the catalog is carried forward");

        let kept = |playlist: Option<&str>| {
            connection.execute(
                "INSERT INTO kept_songs (source, video, title, playlist, asked)
                 VALUES ('tube', 'abc123', 'Harbour Lights', ?1, 1)",
                params![playlist],
            )
        };

        kept(None).expect("a song kept alone");
        kept(Some("Mix")).expect("the same song in a list");
        kept(Some("Other Mix")).expect("the same song in another list");

        assert!(kept(None).is_err(), "a song was kept alone twice");
        assert!(kept(Some("Mix")).is_err(), "a list kept a song twice");

        let held: i64 = connection
            .query_row("SELECT count(*) FROM roots", [], |row| row.get(0))
            .expect("the table");

        assert_eq!(held, 1);
        assert_eq!(
            stamped(&connection).expect("the stamp reads back"),
            Some(SCHEMA_FINGERPRINT)
        );
    }

    #[test]
    fn a_catalog_from_before_lossy_songs_were_replaced_keeps_its_rows_and_gains_the_table() {
        let connection = opened();
        let before = MIGRATIONS
            .iter()
            .position(|step| *step == A_LOSSY_SONG_WAITS_TO_BE_REPLACED)
            .expect("the step that makes the table");

        connection
            .execute_batch(V1)
            .expect("the first release's schema");

        for step in &MIGRATIONS[..before] {
            connection.execute_batch(step).expect("an earlier step");
        }

        connection
            .pragma_update(None, "user_version", as_signed(STAMPS[before].0))
            .expect("the earlier stamp");

        lay_out(&connection).expect("the catalog is carried forward");

        let waiting: i64 = connection
            .query_row("SELECT count(*) FROM replacements", [], |row| row.get(0))
            .expect("the table stands");

        assert_eq!(waiting, 0);
        assert!(
            plan_of(
                &connection,
                "SELECT track_id FROM replacements WHERE release_track_id = 1"
            )
            .contains("replacements_by_release_track")
        );
    }

    #[test]
    fn a_catalog_from_before_songs_were_deleted_everywhere_keeps_its_marks_and_tells_nothing() {
        let connection = opened();
        let before = MIGRATIONS
            .iter()
            .position(|step| *step == A_SONG_DELETED_EVERYWHERE_WAITS_TO_BE_TOLD)
            .expect("the step that makes the table");

        connection
            .execute_batch(V1)
            .expect("the first release's schema");

        for step in &MIGRATIONS[..before] {
            connection.execute_batch(step).expect("an earlier step");
        }

        connection
            .execute_batch(
                "INSERT INTO songs_deleted (recording, deleted) VALUES ('named:a|b|c', 11);",
            )
            .expect("a song deleted here before the step");
        connection
            .pragma_update(None, "user_version", as_signed(STAMPS[before].0))
            .expect("the earlier stamp");

        lay_out(&connection).expect("the catalog is carried forward");

        let marked: i64 = connection
            .query_row("SELECT deleted FROM songs_deleted", [], |row| row.get(0))
            .expect("the mark is carried");
        let waiting: i64 = connection
            .query_row("SELECT count(*) FROM songs_deleted_everywhere", [], |row| {
                row.get(0)
            })
            .expect("the table stands");

        assert_eq!(marked, 11);
        assert_eq!(waiting, 0);
    }

    #[test]
    fn a_catalog_from_before_lossless_copies_were_looked_for_keeps_its_waits_and_gains_tables() {
        let connection = opened();
        let before = MIGRATIONS
            .iter()
            .position(|step| *step == WHERE_A_LOSSLESS_COPY_WAS_LOOKED_FOR_IS_KEPT)
            .expect("the step that makes the tables");

        connection
            .execute_batch(V1)
            .expect("the first release's schema");

        for step in &MIGRATIONS[..before] {
            connection.execute_batch(step).expect("an earlier step");
        }

        connection
            .pragma_update(None, "foreign_keys", false)
            .expect("the replacement below names no song this catalog holds");
        connection
            .execute_batch(
                "INSERT INTO replacements (track_id, release_track_id, asked) VALUES (7, 3, 11);",
            )
            .expect("a replacement waiting before the step");
        connection
            .pragma_update(None, "user_version", as_signed(STAMPS[before].0))
            .expect("the earlier stamp");

        lay_out(&connection).expect("the catalog is carried forward");

        let waiting: (i64, Option<i64>, i64) = connection
            .query_row(
                "SELECT track_id, release_track_id, asked FROM replacements",
                [],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
            )
            .expect("the replacement is carried");
        let looked: i64 = connection
            .query_row("SELECT count(*) FROM replacements_looked_for", [], |row| {
                row.get(0)
            })
            .expect("the looks stand");
        let row_required: bool = connection
            .query_row(
                "SELECT \"notnull\" FROM pragma_table_info('replacements_looked_for')
                  WHERE name = 'release_track_id'",
                [],
                |row| row.get(0),
            )
            .expect("the column stands");

        assert_eq!(waiting, (7, Some(3), 11));
        assert_eq!(looked, 0);
        assert!(
            !row_required,
            "a song matched nowhere could not be looked for"
        );
        assert!(
            plan_of(
                &connection,
                "SELECT track_id FROM replacements_looked_for WHERE release_track_id = 1"
            )
            .contains("replacements_looked_for_by_release_track")
        );
        assert!(
            plan_of(
                &connection,
                "SELECT track_id FROM replacements_kept WHERE kept_id = 1"
            )
            .contains("replacements_kept_by_keep")
        );
    }

    #[test]
    fn every_step_of_the_chain_stamps_a_catalog_differently() {
        assert_eq!(STAMPS[0], fingerprint_of(V1));

        for pair in STAMPS.windows(2) {
            assert_ne!(pair[0], pair[1]);
        }
    }

    #[test]
    fn a_catalog_another_schema_wrote_is_refused_rather_than_read() {
        let connection = opened();

        lay_out(&connection).expect("the schema applies");

        let elsewhere = SchemaFingerprint(SCHEMA_FINGERPRINT.0.wrapping_add(1));

        connection
            .pragma_update(None, "user_version", as_signed(elsewhere.0))
            .expect("the stamp is written");

        assert!(
            matches!(
                lay_out(&connection),
                Err(Error::SchemaMismatch { found, expected })
                    if found == elsewhere && expected == SCHEMA_FINGERPRINT
            ),
            "a catalog written to another schema was not refused"
        );
    }

    #[test]
    fn a_fingerprint_past_what_a_signed_stamp_holds_reads_back_whole() {
        let connection = opened();
        let highest = SchemaFingerprint(u32::MAX);

        connection
            .pragma_update(None, "user_version", as_signed(highest.0))
            .expect("the stamp is written");

        assert_eq!(
            stamped(&connection).expect("the stamp reads back"),
            Some(highest),
            "a fingerprint above i32::MAX did not survive the pragma"
        );
    }

    fn trigram_hits(connection: &Connection, index: &str, column: &str, piece: &str) -> Vec<i64> {
        connection
            .prepare(&format!(
                "SELECT rowid FROM {index} WHERE {column} LIKE ?1 ESCAPE '\\' ORDER BY rowid"
            ))
            .and_then(|mut statement| {
                statement
                    .query_map([format!("%{piece}%")], |row| row.get(0))?
                    .collect()
            })
            .expect("the index reads back")
    }

    fn unfinished_indexes(connection: &Connection) -> Vec<String> {
        [
            "artist_releases_fts",
            "artists_key_fts",
            "release_tracks_fts",
        ]
        .into_iter()
        .filter(|index| {
            connection
                .execute(
                    &format!("INSERT INTO {index} ({index}) VALUES ('integrity-check')"),
                    [],
                )
                .is_err()
        })
        .map(str::to_owned)
        .collect()
    }

    #[test]
    fn the_discography_index_follows_every_row_added_renamed_or_removed() {
        let connection = opened();

        lay_out(&connection).expect("the schema applies");
        connection
            .execute_batch(
                "INSERT INTO artists (id, key, name) VALUES (1, 'silvo mor', 'Silvo Mor');
                 INSERT INTO artist_releases (artist_id, mbid, title, folded)
                 VALUES (1, 'a', 'Agaet Dogun', 'agaet dogun');
                 INSERT INTO albums (id, title, artist_id) VALUES (1, 'Glima', 1);
                 INSERT INTO release_tracks (id, album_id, disc, position, title, folded)
                 VALUES (4, 1, 1, 1, 'Rosolin', 'rosolin');",
            )
            .expect("the rows are stored");

        connection
            .execute_batch(
                "UPDATE artists SET key = 'silvo mora' WHERE id = 1;
                 UPDATE artist_releases SET folded = 'sumarland' WHERE mbid = 'a';
                 UPDATE release_tracks SET folded = 'hlidabrun' WHERE id = 4;",
            )
            .expect("the rows are renamed");

        assert_eq!(
            trigram_hits(&connection, "artists_key_fts", "key", "mora"),
            [1]
        );
        assert_eq!(
            trigram_hits(&connection, "artist_releases_fts", "folded", "suma"),
            [1]
        );
        assert!(trigram_hits(&connection, "artist_releases_fts", "folded", "dogu").is_empty());
        assert_eq!(
            trigram_hits(&connection, "release_tracks_fts", "folded", "hlida"),
            [4]
        );
        assert!(trigram_hits(&connection, "release_tracks_fts", "folded", "oso").is_empty());

        connection
            .execute_batch("DELETE FROM artists WHERE id = 1; DELETE FROM albums WHERE id = 1;")
            .expect("the rows cascade away");

        assert!(trigram_hits(&connection, "artists_key_fts", "key", "mora").is_empty());
        assert!(trigram_hits(&connection, "artist_releases_fts", "folded", "suma").is_empty());
        assert!(trigram_hits(&connection, "release_tracks_fts", "folded", "hlida").is_empty());
        assert!(unfinished_indexes(&connection).is_empty());
    }

    #[test]
    fn only_a_write_to_what_the_grouping_reads_owes_a_regroup_and_of_the_copies_it_touches() {
        let connection = opened();

        lay_out(&connection).expect("the schema applies");
        connection
            .execute_batch(
                "INSERT INTO albums (id, title) VALUES (1, 'Tideline'), (2, 'Seasons');
                 INSERT INTO tracks (id, path, title, album_id, alternative_of, sample_rate, channels, sample_format, codec, file_size, modified, added, seen)
                 VALUES (1, 'lantern.flac', 'Lantern', 1, NULL, 44100, 2, 1, 1, 10, 1, 1, 1),
                        (2, 'lantern.mp3', 'Lantern', 1, 1, 44100, 2, 1, 1, 10, 1, 1, 1),
                        (3, 'dogs.flac', 'Dogs', 2, NULL, 44100, 2, 1, 1, 10, 1, 1, 1);
                 UPDATE regroup_owed SET owed = 0;
                 DELETE FROM regroup_owed_tracks;",
            )
            .expect("the rows are stored");

        let owed = || -> (bool, Vec<i64>) {
            let whole = connection
                .query_row("SELECT owed FROM regroup_owed", [], |row| row.get(0))
                .expect("the flag reads back");
            let tracks = connection
                .prepare("SELECT track_id FROM regroup_owed_tracks ORDER BY track_id")
                .and_then(|mut statement| statement.query_map([], |row| row.get(0))?.collect())
                .expect("the owed tracks read back");
            (whole, tracks)
        };
        let forgive = || {
            connection
                .execute_batch("DELETE FROM regroup_owed_tracks;")
                .expect("the owed tracks are forgiven");
        };

        connection
            .execute_batch(
                "UPDATE tracks SET plays = 3, played = 2, favourite = 1, seen = 2 WHERE id = 1;
                 UPDATE albums SET cover_asked = 1 WHERE id = 1;",
            )
            .expect("the counts are written");

        assert_eq!(
            owed(),
            (false, Vec::new()),
            "a play, a favourite or a scan's stamp owed a regroup"
        );

        connection
            .execute(
                "UPDATE albums SET release_title = 'Tideline' WHERE id = 1",
                [],
            )
            .expect("the release is billed");

        assert_eq!(
            owed(),
            (false, vec![1, 2]),
            "an album billed under its release owed the regroup of its tracks alone"
        );

        forgive();
        connection
            .execute("UPDATE tracks SET title = 'Small Mercies' WHERE id = 2", [])
            .expect("the copy is renamed");

        assert_eq!(
            owed(),
            (false, vec![1, 2]),
            "a copy renamed away did not owe the regroup of the song it was held under"
        );

        forgive();
        connection
            .execute("DELETE FROM tracks WHERE id = 3", [])
            .expect("a lone track goes");

        assert_eq!(
            owed(),
            (false, Vec::new()),
            "a lone track gone owed a regroup"
        );

        connection
            .execute("DELETE FROM tracks WHERE id = 1", [])
            .expect("the best copy goes");

        assert_eq!(
            owed(),
            (false, vec![2]),
            "the best copy gone owed nothing of the copy held under it"
        );
    }

    #[test]
    fn a_track_is_filed_by_its_sort_names_only_while_it_is_billed_as_its_file_names_it() {
        let connection = opened();

        lay_out(&connection).expect("the schema applies");
        connection
            .execute_batch(
                "INSERT INTO tracks (path, title, artist, tagged_title, tagged_artist, title_sort, artist_sort, sample_rate, channels, sample_format, codec, file_size, modified, added, seen)
                 VALUES ('as-tagged.flac', 'The End', 'The Doors', 'The End', 'The Doors', 'End, The', 'Doors, The', 44100, 2, 1, 1, 10, 1, 1, 1),
                        ('renamed.flac', 'The Lighthouse', 'Example Band', 'the lighthous', 'exampel band', 'Lighthous, The', 'Band, Exampel', 44100, 2, 1, 1, 10, 1, 1, 1),
                        ('unsorted.flac', 'Angel', 'Another Band', 'Angel', 'Another Band', NULL, NULL, 44100, 2, 1, 1, 10, 1, 1, 1);",
            )
            .expect("the rows are stored");

        let filed: Vec<(String, String, String)> = connection
            .prepare("SELECT path, title_filed, artist_filed FROM tracks ORDER BY path")
            .and_then(|mut statement| {
                statement
                    .query_map([], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))?
                    .collect()
            })
            .expect("the tracks read back");

        assert_eq!(
            filed,
            [
                (
                    "as-tagged.flac".to_owned(),
                    "End, The".to_owned(),
                    "Doors, The".to_owned()
                ),
                (
                    "renamed.flac".to_owned(),
                    "The Lighthouse".to_owned(),
                    "Example Band".to_owned()
                ),
                (
                    "unsorted.flac".to_owned(),
                    "Angel".to_owned(),
                    "Another Band".to_owned()
                ),
            ]
        );
    }

    #[test]
    fn an_album_cover_is_printed_once_as_it_is_written_and_reads_as_it_always_did() {
        let connection = opened();
        let cover: Vec<u8> = (0..1_000_u32).map(|at| (at % 251) as u8).collect();
        let printed_as_before = |id: i64| -> (Option<String>, Option<String>) {
            connection
                .query_row(
                    "SELECT a.cover_print,
                            (SELECT length(c.art) || ':' || hex(substr(c.art, 1, 256))
                               FROM album_covers c WHERE c.album_id = a.id)
                       FROM albums a WHERE a.id = ?1",
                    [id],
                    |row| Ok((row.get(0)?, row.get(1)?)),
                )
                .expect("the album reads back")
        };

        lay_out(&connection).expect("the schema applies");
        connection
            .execute_batch(
                "INSERT INTO albums (id, title) VALUES (1, 'Kept'), (2, 'New'), (3, 'Bare'), (4, 'Gathered');",
            )
            .expect("four albums");
        connection
            .execute(
                "INSERT INTO album_covers (album_id, format, art) VALUES (1, 1, ?1)",
                [&cover],
            )
            .expect("a cover kept");

        let (carried_print, carried_before) = printed_as_before(1);

        assert!(carried_print.is_some());
        assert_eq!(carried_print, carried_before);

        connection
            .execute(
                "INSERT INTO album_covers (album_id, format, art) VALUES (2, 1, ?1)",
                [&cover[..10]],
            )
            .expect("a shorter cover kept");

        let (added, added_before) = printed_as_before(2);

        assert!(added.is_some());
        assert_eq!(added, added_before);
        assert_eq!(printed_as_before(3), (None, None));

        connection
            .execute(
                "UPDATE album_covers SET art = ?1 WHERE album_id = 2",
                [&cover],
            )
            .expect("a cover bettered");
        connection
            .execute(
                "UPDATE album_covers SET album_id = 4 WHERE album_id = 2",
                [],
            )
            .expect("a cover handed to another album");
        connection
            .execute("DELETE FROM album_covers WHERE album_id = 1", [])
            .expect("a cover dropped");

        assert_eq!(printed_as_before(4).0, carried_print);
        assert_eq!(printed_as_before(4).1, carried_print);
        assert_eq!(printed_as_before(2), (None, None));
        assert_eq!(printed_as_before(1), (None, None));

        connection
            .execute("DELETE FROM albums WHERE id = 4", [])
            .expect("an album gone");

        let left: i64 = connection
            .query_row("SELECT count(*) FROM album_covers", [], |row| row.get(0))
            .expect("the covers left");

        assert_eq!(left, 0);
    }

    #[test]
    fn a_track_its_file_does_not_sort_is_filed_under_its_artists_sort_name() {
        let connection = opened();

        lay_out(&connection).expect("the schema applies");

        let filed = |path: &str| -> Option<String> {
            connection
                .query_row(
                    "SELECT artist_filed FROM tracks WHERE path = ?1",
                    [path],
                    |row| row.get(0),
                )
                .expect("the track reads back")
        };

        connection
            .execute_batch(
                "INSERT INTO artists (id, key, name, tagged_sort) VALUES (1, 'the doors', 'The Doors', 'Doors, The');
                 INSERT INTO artists (id, key, name) VALUES (2, 'the bell ringers', 'The Bell Ringers');
                 INSERT INTO tracks (path, title, artist, artist_id, tagged_title, tagged_artist, sample_rate, channels, sample_format, codec, file_size, modified, added, seen)
                 VALUES ('untagged.flac', 'The End', 'The Doors', 1, 'The End', 'The Doors', 44100, 2, 1, 1, 10, 1, 1, 1),
                        ('featuring.flac', 'Riders', 'The Doors & Friends', 1, 'Riders', 'The Doors & Friends', 44100, 2, 1, 1, 10, 1, 1, 1),
                        ('bellringers.flac', 'Help!', 'The Bell Ringers', 2, 'Help!', 'The Bell Ringers', 44100, 2, 1, 1, 10, 1, 1, 1);",
            )
            .expect("the rows are stored");

        assert_eq!(filed("untagged.flac").as_deref(), Some("Doors, The"));
        assert_eq!(
            filed("featuring.flac").as_deref(),
            Some("The Doors & Friends")
        );
        assert_eq!(
            filed("bellringers.flac").as_deref(),
            Some("The Bell Ringers")
        );

        connection
            .execute_batch("UPDATE artists SET sort_name = 'Bell Ringers, The' WHERE id = 2;")
            .expect("a lookup sorts the artist");

        assert_eq!(
            filed("bellringers.flac").as_deref(),
            Some("Bell Ringers, The")
        );

        connection
            .execute_batch(
                "UPDATE tracks SET artist_sort = 'Fab Four' WHERE path = 'bellringers.flac';",
            )
            .expect("the file names a sort of its own");

        assert_eq!(filed("bellringers.flac").as_deref(), Some("Fab Four"));

        connection
            .execute_batch(
                "UPDATE tracks SET artist = 'Bell Ringers', artist_id = NULL WHERE path = 'bellringers.flac';",
            )
            .expect("a lookup renames the credit");

        assert_eq!(filed("bellringers.flac").as_deref(), Some("Bell Ringers"));
    }

    #[test]
    fn a_schema_that_has_changed_is_a_fingerprint_that_has_changed() {
        assert_ne!(
            fingerprint_of(V1),
            fingerprint_of(&V1.replace("cover_source", "cover_origin")),
            "two schemas differing by a column name fingerprint the same"
        );
        assert_ne!(
            never_unstamped(UNSTAMPED),
            UNSTAMPED,
            "a schema hashing to nothing reads as a catalog nothing has stamped"
        );
        assert_eq!(never_unstamped(FNV_OFFSET_BASIS), FNV_OFFSET_BASIS);
    }

    #[test]
    fn a_catalog_from_before_arrivals_waited_to_be_weighed_keeps_its_songs_and_waits_on_none() {
        let connection = opened();
        let before = MIGRATIONS
            .iter()
            .position(|step| *step == AN_ARRIVAL_WAITS_FOR_ITS_MOVE_TO_BE_WEIGHED)
            .expect("the step that makes the table");

        connection
            .execute_batch(V1)
            .expect("the first release's schema");

        for step in &MIGRATIONS[..before] {
            connection.execute_batch(step).expect("an earlier step");
        }

        connection
            .execute_batch(
                "INSERT INTO tracks (id, path, title, sample_rate, channels, sample_format, codec,
                                     file_size, modified, added, seen)
                 VALUES (7, '/music/song.flac', 'A song', 44100, 2, 16, 1, 100, 1, 1, 1);",
            )
            .expect("a song catalogued before the step");
        connection
            .pragma_update(None, "user_version", as_signed(STAMPS[before].0))
            .expect("the earlier stamp");

        lay_out(&connection).expect("the catalog is carried forward");

        let carried: String = connection
            .query_row("SELECT title FROM tracks WHERE id = 7", [], |row| {
                row.get(0)
            })
            .expect("the song is carried");
        let waiting: i64 = connection
            .query_row("SELECT count(*) FROM unsettled_arrivals", [], |row| {
                row.get(0)
            })
            .expect("the table stands");

        assert_eq!(carried, "A song");
        assert_eq!(waiting, 0);

        connection
            .execute_batch(
                "INSERT INTO unsettled_arrivals (track_id) VALUES (7);
                 DELETE FROM tracks WHERE id = 7;",
            )
            .expect("an arrival noted and its song forgotten");

        let left: i64 = connection
            .query_row("SELECT count(*) FROM unsettled_arrivals", [], |row| {
                row.get(0)
            })
            .expect("the table stands");

        assert_eq!(left, 0, "a forgotten song left its arrival waiting");
    }

    #[test]
    fn a_catalog_from_before_removals_were_kept_under_way_keeps_its_marks_and_has_none_pending() {
        let connection = opened();
        let before = MIGRATIONS
            .iter()
            .position(|step| *step == A_REMOVAL_UNDER_WAY_IS_KEPT_UNTIL_SETTLED)
            .expect("the step that makes the tables");

        connection
            .execute_batch(V1)
            .expect("the first release's schema");

        for step in &MIGRATIONS[..before] {
            connection.execute_batch(step).expect("an earlier step");
        }

        connection
            .execute_batch(
                "INSERT INTO tracks (id, path, title, sample_rate, channels, sample_format, codec,
                                     file_size, modified, added, seen)
                 VALUES (7, '/music/song.flac', 'A song', 44100, 2, 16, 1, 100, 1, 1, 1);
                 INSERT INTO songs_deleted (recording, deleted) VALUES ('gone', 5);",
            )
            .expect("a song and a deletion kept before the step");
        connection
            .pragma_update(None, "user_version", as_signed(STAMPS[before].0))
            .expect("the earlier stamp");

        lay_out(&connection).expect("the catalog is carried forward");

        let count = |table: &str| -> i64 {
            connection
                .query_row(&format!("SELECT count(*) FROM {table}"), [], |row| {
                    row.get(0)
                })
                .expect("the table stands")
        };

        assert_eq!(count("tracks"), 1);
        assert_eq!(count("songs_deleted"), 1);
        assert_eq!(count("removals_pending"), 0);
        assert_eq!(count("removal_marks"), 0);
    }

    #[test]
    fn the_fresh_schema_matches_v1_migrated_through_every_step() {
        assert_eq!(
            FRESH_FOR_FINGERPRINT, SCHEMA_FINGERPRINT,
            "FRESH_FOR_FINGERPRINT and schema_fresh.sql must be refreshed when a migration is appended"
        );

        let migrated = opened();

        migrated.execute_batch(V1).expect("V1 applies");
        refolding_on(&migrated).expect("refolding registers");

        for step in MIGRATIONS {
            migrated.execute_batch(step).expect("every step applies");
        }

        let fresh = opened();

        lay_out(&fresh).expect("the fresh schema applies");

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

        assert_eq!(schema_of(&fresh), schema_of(&migrated));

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

        assert_eq!(sequence_of(&fresh), sequence_of(&migrated));

        for table in ["settle_owed", "regroup_owed"] {
            let owed = |connection: &Connection| -> Vec<(i64, i64)> {
                connection
                    .prepare(&format!("SELECT id, owed FROM {table} ORDER BY id"))
                    .and_then(|mut statement| {
                        statement
                            .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?
                            .collect()
                    })
                    .expect("initial rows read back")
            };

            assert_eq!(owed(&fresh), owed(&migrated), "{table} initial rows differ");
        }
    }

    #[test]
    fn keys_kept_under_the_earlier_fold_are_refolded_and_one_song_keeps_one_row() {
        let connection = opened();
        let before = MIGRATIONS
            .iter()
            .position(|step| *step == RECORDINGS_ARE_KEYED_BY_THE_WORDS_OF_THEIR_NAMES)
            .expect("the refold step");
        let quoted = "named:rum n' raisin\u{1f}harbour city\u{1f}hunger for reasons";
        let plain = "named:rum n raisin\u{1f}harbour city\u{1f}hunger for reasons!";
        let refolded = "named:rum n raisin\u{1f}harbour city\u{1f}hunger for reasons";
        let identified = "mbid:83d91898-7763-47d7-b03b-b92132375c47";

        connection
            .execute_batch(V1)
            .expect("the first release's schema");

        for step in &MIGRATIONS[..before] {
            connection.execute_batch(step).expect("an earlier step");
        }

        connection
            .execute(
                "INSERT INTO songs_received (recording, path, title, artist, album) VALUES
                     (?1, '/music/quoted.flac', 'Harbour City', 'Rum N'' Raisin', NULL),
                     (?2, '/music/plain.flac', 'Harbour City', 'Rum N Raisin', NULL),
                     (?3, '/music/quoted.flac', NULL, NULL, NULL)",
                params![quoted, plain, identified],
            )
            .expect("songs received the old way");
        connection
            .execute(
                "INSERT INTO songs_deleted (recording, deleted) VALUES (?1, 9), (?2, 5), (?3, 7)",
                params![quoted, plain, identified],
            )
            .expect("songs deleted the old way");
        connection
            .execute(
                "INSERT INTO removal_marks (path, recording, anew) VALUES
                     ('/music/a.flac', ?1, 1), ('/music/a.flac', ?2, 0),
                     ('/music/b.flac', ?1, 1), ('/music/c.flac', ?3, 1)",
                params![quoted, plain, identified],
            )
            .expect("removals marked the old way");
        connection
            .pragma_update(None, "user_version", as_signed(STAMPS[before].0))
            .expect("the earlier stamp");

        lay_out(&connection).expect("the catalog is carried forward");

        let rows = |query: &str| -> Vec<(String, String)> {
            connection
                .prepare(query)
                .and_then(|mut statement| {
                    statement
                        .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?
                        .collect::<rusqlite::Result<Vec<_>>>()
                })
                .expect("the rows read back")
        };

        assert_eq!(
            rows("SELECT recording, path FROM songs_received ORDER BY recording"),
            [
                (identified.to_owned(), "/music/quoted.flac".to_owned()),
                (refolded.to_owned(), "/music/plain.flac".to_owned())
            ]
        );
        assert_eq!(
            rows("SELECT recording, CAST(deleted AS TEXT) FROM songs_deleted ORDER BY recording"),
            [
                (identified.to_owned(), "7".to_owned()),
                (refolded.to_owned(), "9".to_owned())
            ]
        );
        assert_eq!(
            rows(
                "SELECT path || ' ' || recording, CAST(anew AS TEXT) FROM removal_marks ORDER BY path, recording"
            ),
            [
                (format!("/music/a.flac {refolded}"), "0".to_owned()),
                (format!("/music/b.flac {refolded}"), "1".to_owned()),
                (format!("/music/c.flac {identified}"), "1".to_owned())
            ]
        );
    }
}

#[cfg(test)]
#[path = "schema_released_tests.rs"]
mod released;
