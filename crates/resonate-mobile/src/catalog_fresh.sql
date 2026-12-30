CREATE TABLE documents (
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
, added INTEGER, packets INTEGER, frames INTEGER, downloaded INTEGER, withdrawn INTEGER NOT NULL DEFAULT 0, composer TEXT NOT NULL DEFAULT '', label TEXT NOT NULL DEFAULT '', catalog_number TEXT NOT NULL DEFAULT '') STRICT;

CREATE TABLE resume (
    id          INTEGER PRIMARY KEY CHECK (id = 1),
    row_at      INTEGER NOT NULL,
    position_ms INTEGER NOT NULL
, shuffle INTEGER NOT NULL DEFAULT 0, next_first INTEGER, next_last INTEGER, repeat INTEGER NOT NULL DEFAULT 0 CHECK (repeat BETWEEN 0 AND 2)) STRICT;

CREATE TABLE queue (
    position INTEGER PRIMARY KEY,
    track    INTEGER NOT NULL REFERENCES documents(id)
, loaded INTEGER) STRICT;

CREATE TABLE lyrics (
    track    INTEGER PRIMARY KEY REFERENCES documents(id),
    text     TEXT,
    document TEXT,
    origin   TEXT NOT NULL,
    asked    INTEGER NOT NULL DEFAULT (unixepoch())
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
, agreement TEXT, band_levels BLOB, studied INTEGER, studied_under INTEGER, cutoff_hz INTEGER, cutoff_drop REAL, lossy_guess TEXT, upsampled_from INTEGER, declared_bits INTEGER, loudness_range REAL, mono_as_stereo INTEGER, print TEXT, print_length INTEGER, recognised INTEGER, heard_as TEXT, heard_score INTEGER, heard_title TEXT, heard_artist TEXT, band_peaks BLOB, felt_under INTEGER, tempo REAL, musical_key INTEGER CHECK (musical_key BETWEEN 0 AND 23), key_confidence REAL, energy REAL CHECK (energy BETWEEN 0 AND 1), measured_alone INTEGER) STRICT;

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
, served TEXT) STRICT;

CREATE TABLE received (
    id          INTEGER PRIMARY KEY,
    path        TEXT NOT NULL UNIQUE,
    extension   TEXT NOT NULL,
    title       TEXT NOT NULL,
    artist      TEXT NOT NULL,
    album       TEXT NOT NULL,
    recording   TEXT,
    duration_ms INTEGER
, packets INTEGER, frames INTEGER, rate INTEGER) STRICT;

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

CREATE TABLE "listens" (
    id            INTEGER PRIMARY KEY AUTOINCREMENT,
    track         INTEGER REFERENCES documents(id),
    began         INTEGER NOT NULL,
    heard_ms      INTEGER NOT NULL,
    counted       INTEGER NOT NULL DEFAULT 0,
    elsewhere     INTEGER NOT NULL DEFAULT 0,
    origin_device BLOB,
    origin_id     INTEGER
, served TEXT) STRICT;

CREATE TABLE playlist_queries (
    playlist INTEGER PRIMARY KEY REFERENCES playlists(id) ON DELETE CASCADE,
    text     TEXT,
    sort     INTEGER NOT NULL,
    reading  INTEGER NOT NULL,
    max_rows INTEGER
) STRICT;

CREATE TABLE unstudied (
    track INTEGER PRIMARY KEY REFERENCES documents(id),
    under INTEGER NOT NULL
) STRICT;

CREATE TABLE songs_received (
    recording TEXT PRIMARY KEY,
    track     INTEGER NOT NULL REFERENCES documents(id)
) STRICT;

CREATE TABLE received_also (
    received  INTEGER NOT NULL REFERENCES received(id) ON DELETE CASCADE,
    recording TEXT NOT NULL,
    PRIMARY KEY (received, recording)
) STRICT;

CREATE TABLE zones (
    id    INTEGER PRIMARY KEY CHECK (id >= 1),
    name  TEXT NOT NULL,
    route TEXT NOT NULL DEFAULT ''
, volume REAL NOT NULL DEFAULT 1.0 CHECK (volume >= 0.0 AND volume <= 1.0), renderer TEXT, renderer_name TEXT, sing_along INTEGER NOT NULL DEFAULT 0 CHECK (sing_along IN (0, 1)), speed INTEGER NOT NULL DEFAULT 100 CHECK (speed BETWEEN 50 AND 200), pitch INTEGER NOT NULL DEFAULT 0 CHECK (pitch IN (0, 1))) STRICT;

CREATE TABLE zone_resume (
    zone        INTEGER PRIMARY KEY REFERENCES zones(id) ON DELETE CASCADE,
    row_at      INTEGER NOT NULL,
    position_ms INTEGER NOT NULL
, shuffle INTEGER NOT NULL DEFAULT 0, next_first INTEGER, next_last INTEGER, repeat INTEGER NOT NULL DEFAULT 0 CHECK (repeat BETWEEN 0 AND 2)) STRICT;

CREATE TABLE zone_queue (
    zone     INTEGER NOT NULL REFERENCES zones(id) ON DELETE CASCADE,
    position INTEGER NOT NULL,
    track    INTEGER NOT NULL REFERENCES documents(id), loaded INTEGER,
    PRIMARY KEY (zone, position)
) STRICT;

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
    rate        INTEGER, loaded INTEGER,
    PRIMARY KEY (zone, position)
) STRICT;

CREATE TABLE songs_deleted (
    recording TEXT PRIMARY KEY,
    deleted   INTEGER NOT NULL
) STRICT;

CREATE TABLE playlist_links (
    playlist  INTEGER PRIMARY KEY,
    link      TEXT NOT NULL,
    kept      INTEGER NOT NULL,
    refreshed INTEGER NOT NULL
) STRICT;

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

CREATE TABLE playlist_shares (
    playlist INTEGER PRIMARY KEY REFERENCES playlists(id) ON DELETE CASCADE,
    created  INTEGER NOT NULL,
    editable INTEGER NOT NULL
) STRICT;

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

CREATE TABLE unheld_covers (
    release_group TEXT PRIMARY KEY,
    cover         BLOB,
    asked         INTEGER NOT NULL
) STRICT;

CREATE TABLE wrapped_years (
    year   INTEGER PRIMARY KEY,
    frozen INTEGER NOT NULL,
    review BLOB NOT NULL
) STRICT;

CREATE TABLE versions_chosen (
    track  INTEGER PRIMARY KEY REFERENCES documents(id) ON DELETE CASCADE,
    held   INTEGER REFERENCES documents(id) ON DELETE CASCADE,
    served TEXT,
    chosen INTEGER NOT NULL,
    CHECK ((held IS NULL) <> (served IS NULL))
) STRICT;

CREATE TABLE renderers_learnt (
    node   TEXT PRIMARY KEY,
    name   TEXT NOT NULL,
    plays  TEXT NOT NULL,
    learnt INTEGER NOT NULL
) STRICT;

CREATE TABLE queues_carried_over (
    id      INTEGER PRIMARY KEY CHECK (id = 1),
    carried INTEGER NOT NULL
) STRICT;

CREATE TABLE larger_covers_wanted (
    since INTEGER
) STRICT;

CREATE TABLE replacements (
    track INTEGER PRIMARY KEY REFERENCES documents(id) ON DELETE CASCADE,
    want  INTEGER NOT NULL REFERENCES wanted(id) ON DELETE CASCADE,
    asked INTEGER NOT NULL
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

CREATE TABLE deletions_from_other_devices (
    track INTEGER PRIMARY KEY REFERENCES documents(id) ON DELETE CASCADE,
    told  INTEGER NOT NULL
) STRICT;

CREATE TABLE lyrics_ahead (
    track    INTEGER PRIMARY KEY REFERENCES documents(id) ON DELETE CASCADE,
    ahead_ms INTEGER NOT NULL
) STRICT;

CREATE TABLE versions_held (
    track INTEGER NOT NULL REFERENCES documents(id) ON DELETE CASCADE,
    held  INTEGER NOT NULL REFERENCES documents(id) ON DELETE CASCADE,
    kept  INTEGER NOT NULL,
    PRIMARY KEY (track, held),
    CHECK (track <> held)
) STRICT, WITHOUT ROWID;

CREATE TABLE versions_wanted (
    want  INTEGER NOT NULL REFERENCES wanted(id) ON DELETE CASCADE,
    track INTEGER NOT NULL REFERENCES documents(id) ON DELETE CASCADE,
    asked INTEGER NOT NULL,
    PRIMARY KEY (want, track)
) STRICT, WITHOUT ROWID;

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

CREATE TABLE received_leftovers (
    name TEXT PRIMARY KEY
) STRICT, WITHOUT ROWID;

CREATE TABLE measured_peaks (
    track     INTEGER PRIMARY KEY REFERENCES documents(id) ON DELETE CASCADE,
    true_peak REAL NOT NULL,
    measured  INTEGER NOT NULL
) STRICT;

CREATE TABLE bookmarks (
    id    INTEGER PRIMARY KEY,
    track INTEGER NOT NULL REFERENCES documents(id) ON DELETE CASCADE,
    at_ms INTEGER NOT NULL CHECK (at_ms >= 0),
    name  TEXT CHECK (name IS NULL OR trim(name) <> ''),
    made  INTEGER NOT NULL DEFAULT (unixepoch())
) STRICT;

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
    room_correction   INTEGER NOT NULL CHECK (room_correction IN (0, 1)), channels TEXT NOT NULL DEFAULT 'source', balance INTEGER NOT NULL DEFAULT 0 CHECK (balance BETWEEN -100 AND 100), swap_channels INTEGER NOT NULL DEFAULT 0 CHECK (swap_channels IN (0, 1)), invert_polarity TEXT NOT NULL DEFAULT 'none',
    PRIMARY KEY (route, name)
) STRICT;

CREATE TABLE output_setups_chosen (
    route TEXT PRIMARY KEY,
    name  TEXT NOT NULL,
    FOREIGN KEY (route, name) REFERENCES output_setups(route, name)
        ON DELETE CASCADE ON UPDATE CASCADE
) STRICT;

CREATE INDEX documents_album_key ON documents(album_key);

CREATE INDEX documents_art_changed ON documents(art_changed);

CREATE INDEX pictures_crc ON pictures(crc);

CREATE INDEX artwork_picture ON artwork(picture);

CREATE INDEX documents_missing ON documents(id) WHERE missing = 1;

CREATE INDEX documents_folded_name ON documents(folded(name));

CREATE INDEX documents_folded_title ON documents(folded(title));

CREATE INDEX documents_recording ON documents(recording);

CREATE INDEX listens_track ON listens(track, began);

CREATE UNIQUE INDEX listens_by_origin ON listens(origin_device, origin_id) WHERE origin_device IS NOT NULL;

CREATE INDEX documents_by_length ON documents(rate, duration_ms) WHERE missing = 0;

CREATE INDEX songs_received_by_track ON songs_received(track);

CREATE INDEX listens_by_when ON listens(began);

CREATE INDEX documents_by_isrc ON documents(isrc) WHERE isrc IS NOT NULL;

CREATE INDEX versions_chosen_by_held ON versions_chosen(held) WHERE held IS NOT NULL;

CREATE INDEX replacements_by_want ON replacements(want);

CREATE INDEX versions_held_by_held ON versions_held(held);

CREATE INDEX versions_wanted_by_track ON versions_wanted(track);

CREATE INDEX bookmarks_by_track ON bookmarks(track, at_ms);

CREATE TRIGGER documents_keyed AFTER INSERT ON documents BEGIN UPDATE documents SET album_key = CASE WHEN trim(new.album) = '' THEN NULL ELSE folded(new.album) || char(31) || folded(CASE WHEN trim(new.album_artist) = '' THEN new.artist ELSE new.album_artist END) END WHERE id = new.id; END;

CREATE TRIGGER documents_rekeyed AFTER UPDATE OF album, artist, album_artist ON documents BEGIN UPDATE documents SET album_key = CASE WHEN trim(new.album) = '' THEN NULL ELSE folded(new.album) || char(31) || folded(CASE WHEN trim(new.album_artist) = '' THEN new.artist ELSE new.album_artist END) END WHERE id = new.id; END;

CREATE TRIGGER documents_art_changed AFTER UPDATE OF art_revision ON documents BEGIN UPDATE documents SET art_changed = (SELECT max(art_changed) FROM documents) + 1 WHERE id = new.id; END;

CREATE TRIGGER documents_dated AFTER INSERT ON documents BEGIN UPDATE documents SET added = unixepoch() WHERE id = new.id AND new.added IS NULL; END;

CREATE TRIGGER documents_forget_what_was_heard AFTER UPDATE OF size, modified ON documents WHEN old.size IS NOT new.size OR old.modified IS NOT new.modified BEGIN UPDATE studies SET agreement = NULL WHERE track = new.id; END;

CREATE TRIGGER documents_forget_what_would_not_decode AFTER UPDATE OF size, modified ON documents WHEN old.size IS NOT new.size OR old.modified IS NOT new.modified BEGIN DELETE FROM unstudied WHERE track = new.id; END;

CREATE TRIGGER documents_forget_where_the_music_sounded AFTER UPDATE OF size, modified ON documents WHEN old.size IS NOT new.size OR old.modified IS NOT new.modified BEGIN UPDATE studies SET band_levels = NULL WHERE track = new.id; END;

CREATE TRIGGER documents_forget_which_file_they_were AFTER UPDATE OF size, modified ON documents WHEN old.size IS NOT new.size OR old.modified IS NOT new.modified BEGIN UPDATE documents SET packets = NULL, frames = NULL WHERE id = new.id; END;

CREATE TRIGGER documents_return_from_a_withdrawn_folder AFTER UPDATE OF missing ON documents WHEN new.missing = 0 AND new.withdrawn != 0 BEGIN UPDATE documents SET withdrawn = 0 WHERE id = new.id; END;

CREATE TRIGGER documents_forget_what_was_printed AFTER UPDATE OF size, modified ON documents WHEN old.size IS NOT new.size OR old.modified IS NOT new.modified BEGIN UPDATE studies SET print = NULL, print_length = NULL, recognised = NULL, heard_as = NULL, heard_score = NULL, heard_title = NULL, heard_artist = NULL WHERE track = new.id; END;

CREATE TRIGGER documents_forget_where_the_peaks_gathered AFTER UPDATE OF size, modified ON documents WHEN old.size IS NOT new.size OR old.modified IS NOT new.modified BEGIN UPDATE studies SET band_peaks = NULL WHERE track = new.id; END;

CREATE TRIGGER playlists_born_again_hold_no_link AFTER INSERT ON playlists BEGIN
    DELETE FROM playlist_links WHERE playlist = new.id;
END;

CREATE TRIGGER documents_forget_the_peak_measured AFTER UPDATE OF size, modified ON documents WHEN old.size IS NOT new.size OR old.modified IS NOT new.modified BEGIN DELETE FROM measured_peaks WHERE track = new.id; END;

CREATE TRIGGER documents_forget_how_they_felt AFTER UPDATE OF size, modified ON documents WHEN old.size IS NOT new.size OR old.modified IS NOT new.modified BEGIN UPDATE studies SET felt_under = NULL, tempo = NULL, musical_key = NULL, key_confidence = NULL, energy = NULL WHERE track = new.id; END;

INSERT INTO sqlite_sequence VALUES ('listens', 0);
