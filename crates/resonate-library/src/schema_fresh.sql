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
    walked               TEXT, explicit INTEGER CHECK (explicit IN (0, 1)), album_filed TEXT, composer TEXT,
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
, band_levels BLOB, band_peaks BLOB, felt_under INTEGER, tempo REAL, musical_key INTEGER CHECK (musical_key BETWEEN 0 AND 23), key_confidence REAL, energy REAL CHECK (energy BETWEEN 0 AND 1), measured_alone INTEGER) STRICT;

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
, origin_device BLOB, origin_id INTEGER) STRICT;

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

CREATE TABLE songs_received (
    recording TEXT PRIMARY KEY,
    path      TEXT NOT NULL
, title TEXT, artist TEXT, album TEXT) STRICT;

CREATE TABLE retagged_sheets (
    sheet TEXT NOT NULL,
    file  TEXT NOT NULL,
    scope INTEGER NOT NULL,
    field TEXT NOT NULL,
    was   TEXT,
    wrote TEXT,
    PRIMARY KEY (sheet, scope, field)
) STRICT, WITHOUT ROWID;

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

CREATE TABLE release_credits (
    album_id  INTEGER NOT NULL REFERENCES albums(id) ON DELETE CASCADE,
    position  INTEGER NOT NULL,
    name      TEXT NOT NULL,
    joined_by TEXT NOT NULL,
    mbid      TEXT,
    PRIMARY KEY (album_id, position)
) STRICT, WITHOUT ROWID;

CREATE TABLE zones (
    id     INTEGER PRIMARY KEY CHECK (id > 0),
    name   TEXT NOT NULL,
    device TEXT,
    volume REAL
, speed INTEGER CHECK (speed BETWEEN 50 AND 200), pitch INTEGER CHECK (pitch IN (0, 1)), sing_along INTEGER CHECK (sing_along IN (0, 1))) STRICT;

CREATE TABLE "resume" (
    zone       INTEGER PRIMARY KEY CHECK (zone > 0),
    row        INTEGER NOT NULL,
    at         INTEGER NOT NULL,
    shuffle    INTEGER NOT NULL DEFAULT 0,
    taken      INTEGER NOT NULL,
    next_first INTEGER,
    next_last  INTEGER
, repeat INTEGER CHECK (repeat BETWEEN 0 AND 2)) STRICT;

CREATE TABLE "resume_rows" (
    zone        INTEGER NOT NULL,
    position    INTEGER NOT NULL,
    uri         TEXT NOT NULL,
    span_start  INTEGER NOT NULL DEFAULT 0,
    span_frames INTEGER,
    PRIMARY KEY (zone, position)
) STRICT, WITHOUT ROWID;

CREATE TABLE "resume_order" (
    zone      INTEGER NOT NULL,
    position  INTEGER NOT NULL,
    loaded_at INTEGER NOT NULL,
    PRIMARY KEY (zone, position)
) STRICT, WITHOUT ROWID;

CREATE TABLE songs_deleted (
    recording TEXT PRIMARY KEY,
    deleted   INTEGER NOT NULL
) STRICT;

CREATE TABLE playlist_sources (
    playlist_id INTEGER PRIMARY KEY,
    link        TEXT NOT NULL,
    kept        INTEGER NOT NULL,
    refreshed   INTEGER NOT NULL
) STRICT;

CREATE TABLE profile_sources (
    link      TEXT PRIMARY KEY,
    refreshed INTEGER NOT NULL
) STRICT;

CREATE TABLE profile_playlists (
    profile TEXT NOT NULL REFERENCES profile_sources(link) ON DELETE CASCADE,
    page    TEXT NOT NULL,
    PRIMARY KEY (profile, page)
) STRICT;

CREATE TABLE playlist_shares (
    playlist_id INTEGER NOT NULL,
    created     INTEGER NOT NULL,
    editable    INTEGER NOT NULL,
    PRIMARY KEY (playlist_id, created)
) STRICT;

CREATE TABLE wrapped_years (
    year   INTEGER PRIMARY KEY,
    frozen INTEGER NOT NULL,
    review BLOB NOT NULL
) STRICT;

CREATE TABLE kept_songs (
    id       INTEGER PRIMARY KEY,
    source   TEXT NOT NULL,
    video    TEXT NOT NULL,
    title    TEXT NOT NULL,
    artists   TEXT,
    album    TEXT,
    length   INTEGER,
    playlist TEXT,
    place    INTEGER,
    asked    INTEGER NOT NULL,
    landed   TEXT,
    gone     INTEGER NOT NULL DEFAULT 0,
    tried    INTEGER,
    tries    INTEGER NOT NULL DEFAULT 0, cover TEXT, picture_asked INTEGER, served_catalog TEXT, served_id TEXT, served_suffix TEXT,
    UNIQUE (source, video, playlist)
) STRICT;

CREATE TABLE versions_chosen (
    track  INTEGER PRIMARY KEY REFERENCES tracks(id) ON DELETE CASCADE,
    held   INTEGER REFERENCES tracks(id) ON DELETE CASCADE,
    served TEXT,
    chosen INTEGER NOT NULL,
    CHECK ((held IS NULL) <> (served IS NULL))
) STRICT;

CREATE TABLE artists_fold_wanted (
    since INTEGER
) STRICT;

CREATE TABLE "unheld_listens" (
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

CREATE TABLE unheld_credited (
    unheld INTEGER PRIMARY KEY,
    listen INTEGER NOT NULL REFERENCES listens(id) ON DELETE CASCADE
) STRICT;

CREATE TABLE replacements (
    track_id         INTEGER PRIMARY KEY REFERENCES tracks(id) ON DELETE CASCADE,
    release_track_id INTEGER REFERENCES release_tracks(id) ON DELETE SET NULL,
    asked            INTEGER NOT NULL
) STRICT;

CREATE TABLE larger_covers_wanted (
    since INTEGER
) STRICT;

CREATE TABLE replacements_looked_for (
    track_id         INTEGER PRIMARY KEY REFERENCES tracks(id) ON DELETE CASCADE,
    release_track_id INTEGER REFERENCES release_tracks(id) ON DELETE CASCADE,
    offered_by       TEXT,
    offered_at       TEXT,
    looked           INTEGER NOT NULL
) STRICT;

CREATE TABLE replacements_kept (
    track_id INTEGER PRIMARY KEY REFERENCES tracks(id) ON DELETE CASCADE,
    kept_id  INTEGER NOT NULL REFERENCES kept_songs(id) ON DELETE CASCADE
) STRICT;

CREATE TABLE songs_deleted_everywhere (
    id      INTEGER PRIMARY KEY,
    title   TEXT NOT NULL,
    artist  TEXT NOT NULL,
    album   TEXT NOT NULL,
    mbid    TEXT,
    length  INTEGER,
    deleted INTEGER NOT NULL
) STRICT;

CREATE TABLE "discography_songs" (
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

CREATE TABLE lyric_keys_let_go (
    path       TEXT NOT NULL,
    span_start INTEGER NOT NULL,
    PRIMARY KEY (path, span_start)
) STRICT, WITHOUT ROWID;

CREATE TABLE versions_held (
    track INTEGER NOT NULL REFERENCES tracks(id) ON DELETE CASCADE,
    copy  INTEGER NOT NULL REFERENCES tracks(id) ON DELETE CASCADE,
    PRIMARY KEY (track, copy),
    CHECK (track <> copy)
) STRICT, WITHOUT ROWID;

CREATE TABLE versions_kept (
    kept_id  INTEGER PRIMARY KEY REFERENCES kept_songs(id) ON DELETE CASCADE,
    track    INTEGER NOT NULL REFERENCES tracks(id) ON DELETE CASCADE,
    lossless INTEGER NOT NULL
) STRICT;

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
    artists     TEXT,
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

CREATE TABLE found_covers (
    id      INTEGER PRIMARY KEY,
    release TEXT NOT NULL UNIQUE,
    kept    INTEGER NOT NULL,
    picture BLOB NOT NULL
) STRICT;

CREATE TABLE unsettled_arrivals (
    track_id INTEGER PRIMARY KEY REFERENCES tracks(id) ON DELETE CASCADE
) STRICT;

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

CREATE TABLE measured_peaks (
    track_id  INTEGER PRIMARY KEY REFERENCES tracks(id) ON DELETE CASCADE,
    true_peak REAL NOT NULL,
    measured  INTEGER NOT NULL
) STRICT;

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

CREATE TABLE bookmarks (
    id       INTEGER PRIMARY KEY,
    track_id INTEGER NOT NULL REFERENCES tracks(id) ON DELETE CASCADE,
    at       INTEGER NOT NULL CHECK (at >= 0),
    name     TEXT,
    made     INTEGER NOT NULL
) STRICT;

CREATE TABLE collaborations (
    artist_id INTEGER PRIMARY KEY REFERENCES artists(id) ON DELETE CASCADE
) STRICT;

CREATE TABLE artist_portraits (
    artist_id INTEGER PRIMARY KEY REFERENCES artists(id) ON DELETE CASCADE,
    format    INTEGER,
    portrait  BLOB NOT NULL
) STRICT;

CREATE TABLE album_covers (
    album_id INTEGER PRIMARY KEY REFERENCES albums(id) ON DELETE CASCADE,
    format   INTEGER,
    art      BLOB NOT NULL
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

CREATE VIRTUAL TABLE artist_releases_fts USING fts5(
         folded, content = 'artist_releases', content_rowid = 'rowid', tokenize = 'trigram'
     );

CREATE VIRTUAL TABLE artists_key_fts USING fts5(
         key, content = 'artists', content_rowid = 'id', tokenize = 'trigram'
     );

CREATE VIRTUAL TABLE release_tracks_fts USING fts5(
         folded, content = 'release_tracks', content_rowid = 'id', tokenize = 'trigram'
     );

CREATE VIRTUAL TABLE discography_songs_fts USING fts5(
         folded, content = 'discography_songs', content_rowid = 'id', tokenize = 'trigram'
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

CREATE INDEX playlist_plays_by_playlist ON playlist_plays(playlist_id, at);

CREATE INDEX vault_objects_by_sound ON vault_objects(frames, sample_rate, channels);

CREATE INDEX tracks_by_recording ON tracks(mbid);

CREATE INDEX release_tracks_by_recording ON release_tracks(recording_mbid);

CREATE INDEX listens_by_track ON listens(track_id, at);

CREATE INDEX listens_by_time ON listens(at);

CREATE INDEX tracks_by_credit ON tracks(artist);

CREATE INDEX playlist_entries_by_path ON playlist_entries(path);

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

CREATE UNIQUE INDEX listens_by_origin ON listens(origin_device, origin_id) WHERE origin_device IS NOT NULL;

CREATE INDEX songs_received_by_path ON songs_received(path);

CREATE INDEX resume_rows_by_uri ON resume_rows(uri);

CREATE UNIQUE INDEX kept_songs_alone ON kept_songs (source, video) WHERE playlist IS NULL;

CREATE INDEX kept_songs_by_path ON kept_songs (landed) WHERE landed IS NOT NULL;

CREATE INDEX vault_objects_by_origin ON vault_objects (taken_from);

CREATE INDEX object_deliveries_by_origin ON object_deliveries (taken_from);

CREATE INDEX tracks_by_format ON tracks(
    codec IN (1, 2, 5, 10, 11, 12), codec, sample_format, sample_rate, album_id, disc_number,
    track_number
);

CREATE INDEX tracks_hidden ON tracks(title COLLATE NOCASE, id) WHERE hidden = 1;

CREATE INDEX versions_chosen_by_held ON versions_chosen(held) WHERE held IS NOT NULL;

CREATE INDEX unheld_listens_by_path ON unheld_listens(path, span_start);

CREATE INDEX unheld_listens_by_time ON unheld_listens(at);

CREATE INDEX unheld_credited_by_listen ON unheld_credited(listen);

CREATE INDEX wants_by_offered ON wants(offered);

CREATE INDEX retagged_sheets_by_file ON retagged_sheets(file);

CREATE INDEX offered_step_rows_by_path ON offered_step_rows(path);

CREATE INDEX replacements_by_release_track ON replacements(release_track_id);

CREATE INDEX replacements_looked_for_by_release_track
    ON replacements_looked_for(release_track_id);

CREATE INDEX replacements_kept_by_keep ON replacements_kept(kept_id);

CREATE INDEX lyrics_kept_by_taken ON lyrics_kept(taken) WHERE text IS NOT NULL;

CREATE INDEX discography_songs_by_recording ON discography_songs(recording_mbid);

CREATE INDEX versions_held_by_copy ON versions_held(copy);

CREATE INDEX versions_kept_by_track ON versions_kept(track);

CREATE INDEX removal_marks_by_recording ON removal_marks (recording);

CREATE INDEX albums_by_answered ON albums(answered)
    WHERE mbid IS NOT NULL AND release_title IS NOT NULL AND pressing_fit IS NULL;

CREATE INDEX tracks_by_file_size ON tracks(file_size DESC, path);

CREATE INDEX new_releases_by_artist ON new_releases(artist_id);

CREATE INDEX bookmarks_by_track ON bookmarks(track_id, at);

CREATE INDEX track_studies_by_learnt
    ON track_studies(studied_under, coalesce(measured_alone, studied));

CREATE INDEX tracks_by_plays_then_album ON tracks(plays DESC, album_id, disc_number, track_number,
                                                  title_filed COLLATE NOCASE);

CREATE INDEX track_studies_by_feel ON track_studies(track_id, musical_key, tempo, energy);

CREATE INDEX tracks_by_album_name ON tracks(album_filed COLLATE NOCASE, album_id, disc_number,
                                            track_number);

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

CREATE TRIGGER songs_received_go_with_their_file AFTER DELETE ON tracks
WHEN NOT EXISTS (SELECT 1 FROM tracks WHERE path = old.path)
BEGIN
    DELETE FROM songs_received WHERE path = old.path;
END;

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

CREATE TRIGGER measured_peaks_forget_a_changed_file
AFTER UPDATE OF file_size, modified, span_frames ON tracks
WHEN old.file_size IS NOT new.file_size
  OR old.modified IS NOT new.modified
  OR old.span_frames IS NOT new.span_frames
BEGIN
    DELETE FROM measured_peaks WHERE track_id = new.id;
END;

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

CREATE INDEX tracks_by_composer ON tracks(composer) WHERE composer IS NOT NULL;

INSERT INTO sqlite_sequence VALUES ('unheld_listens', 0);

INSERT INTO settle_owed VALUES (1, 1);

INSERT INTO regroup_owed VALUES (1, 1);
