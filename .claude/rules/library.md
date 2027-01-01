---
paths:
  - "crates/resonate-library/**/*.rs"
  - "crates/resonate-mpris/**/*.rs"
  - "crates/resonate-ui/src/views/playlists.rs"
  - "crates/resonate/src/playlists.rs"
---

# The catalog and its playlists

`resonate-library` is the local source's catalog only: it walks directories, stores paths and returns local
`MediaLocation`s. Nothing is keyed by source. Another source brings its own catalog, and its queue rows are
read through `Player::media` like any unscanned row.

- **`Library` is one type over many files** (`db/`). `mod.rs` holds the pool, watches and triggers,
  `statements.rs` the shared SQL and macros (declared first), `searched.rs` search compiled to SQL,
  `ordered.rs` the orderings, `rows.rs` the row readers, and each other file one `impl Library` of a subject.
  Its tests are `db/tests.rs`. A method another file calls is `pub(super)`.
- **The integration tests are one `suite` binary**, a file a subject under `tests/`. A fixture two files
  need lives once under `tests/support/`; a helper one file uses stays beside its tests. A test that starts
  its own binary again asks its thread for its name (`this_test`).

## Schema and grouping

### The migration chain

- **The schema is `V1`, the 0.1.0 baseline, plus the `MIGRATIONS` chain.** `V1` and every existing step
  are never edited, since a released catalog stamped with them would be stranded. A change appends a step.
- **`PRAGMA user_version` is a hash, not a count**, because a count cannot tell two builds with as many
  steps apart. `STAMPS[0]` is `fingerprint_of(V1)`, each later one hashes the one before over the step's
  text, and `SCHEMA_FINGERPRINT` is the last.
- **`lay_out` runs in one `IMMEDIATE` transaction**, reading the stamp inside it. An unstamped file gets the
  one-pass `FRESH` script (`schema_fresh.sql`); this build's stamp just opens; an earlier `STAMPS` entry runs
  the steps after it; any other stamp is `Error::SchemaMismatch`, the one case where the catalog is deleted
  and rescanned. A failed upgrade leaves schema, rows and stamp as they were, and a retry completes it.
- **Appending a step**: refresh `schema_fresh.sql` and `FRESH_FOR_FINGERPRINT` (
  `the_fresh_schema_matches_v1_migrated_through_every_step` fails otherwise) and test the step against a
  catalog of the older shape. Once a release ships it, its stamp goes into `STAMPS_RELEASED`
  (`schema_released_tests.rs`, `release.md`), so an edit to a released step fails
  `every_stamp_a_release_shipped_is_hashed_as_it_shipped` instead of wiping a listener's catalog.
- **Steps run with `refolded_key` registered** (`refolding_on`), which
  `RECORDINGS_ARE_KEYED_BY_THE_WORDS_OF_THEIR_NAMES` needs (`sync.md`'s *A song's names key it by their
  words*).
- **A repair SQL cannot express leaves a marker table** that `Library::build` acts on once and drops:
  `artists_fold_wanted`, `index_refold_wanted`, `album_keys_composed_wanted`, and `larger_covers_wanted`
  (acted on by a lookup pass). A step that changes `folded_letters` or the key composition makes the
  matching marker.
- **A changed probe is carried forward by marking rows.** A step sets `tracks.probe_again` on rows the new
  probe reads differently. An incremental scan treats a marked row as changed despite unmoved size and
  mtime, and the upsert clears the mark. Never a whole-catalog rescan.
- **A table with triggers is never rebuilt by copy-and-rename without redoing the triggers**, and a step
  backfills what it adds, so a catalog carried forward reads as a fresh one does.

### What a scan stores for playback

- **A scan keeps what its open had to walk.** `tracks.walked` is the text of `resonate_codec::Walked` (VBR
  MP3 frame count, Matroska cluster tally). `Hinted::walked` answers it by path with `file_size` and
  `modified`, which the codec checks against the live file before believing it (`audio.md`), so a file
  rewritten behind the catalog, even to the same length, is walked again.
- **A file's content advisory is nullable `tracks.explicit`**: true explicit, false a censored take, null
  unmarked. A rescan replaces it with what the file now says.

### Transport state

- **Three tables, each moving at its own rate, each keyed by zone.** `resume` is one row a zone (queue row,
  frame, shuffled, `repeat`, taken, the queued-next run), `resume_rows` one row a zone and loaded-order
  position, `resume_order` one a zone and playing-order position. `zones` holds each zone's number and name,
  and for every zone but the first its device, volume, speed and sing-along (the first's are settings keys).
  A NULL in a kept column (an older queue's repeat, an older zone's speed) leaves what the player opens with.
- **`Keeping` (`resonate-engine`'s `kept.rs`) picks the write**: an unchanged queue upserts the place only,
  a reorder or reshuffle rewrites `resume_order` only, and only rows arriving or leaving rewrite
  `resume_rows`. So a place written seconds into a track cannot lose the order.
- `resumption` is zone 1's (the handoff's, `sync.md`); `forget_resumption` drops every zone.
- **Rows carry `MediaLocation::to_uri`**, so a song played in place is kept and resumed through `Sources`.
  A URI no longer naming a location drops that row alone; where it was the playing row, resume at the next
  row in play order, else the row before, from its start. A resumed row's `held` is the catalog row of its
  own path and cut, or none.

### Favourites, genres, pins

- **A favourite is when, not whether**: a nullable stamp on tracks, albums and artists, so one column marks
  and orders. Favouring a favourite keeps its stamp and answers false. `tracks_by_favourite` is declared
  exactly as `SortOrder::Favourited`'s `ORDER BY` reads.
- **A genre is the track's and its artist's at once.** The fourth `tracks_fts` column is `tracks.genre`
  folded, joined with the artist's `artist_genres`. `land_artist` writes genres long after the scan, so
  `store::reindex_the_tracks_of` runs beside it, and `artist_genres` is in `NAMES_MOVED_TRIGGERS` and
  `NAMED_TABLES` so a landed genre does not leave vocabulary and suggestions stale.
- **A pinned playlist leads every order.** Undo re-creates the whole row from `Held`, so a `playlists`
  column missed in `COLUMNS`, `read`, `Held`, `held_in` or `rewritten` is silently dropped the first time an
  edit is walked back. A pin is no edit: `rewritten` reads it off the live row.

### Listening and statistics

- **Listening reads three tables.** `listens.heard` is time actually heard, `passes` the time on visits
  that never earned a play, `unheld_listens` plays with no row. Time and day totals count all three; tracks,
  albums, artists and most-heard lists read `listens` alone.
- **A day is the listener's, not Greenwich's.** Stamps are grouped by quarter hour in SQL (every offset and
  transition is whole quarters) and folded into the day `resonate_core::Calendar::local` says. **A phone
  names its zone, never only its offset**: `Calendar::named` reads the IANA database (on Android the
  `com.android.tzdata` module first, since jiff looks only at stale `/system` copies), else the bundled
  copy. A name neither holds falls back to the passed offset (`the_listeners_calendar`).
- **Resonate Wrapped is a pure value drawn three times.** `resonate_core::wrapped`'s `YearReview` and
  `slides` give the window, `resonate wrapped` and both phones the same figures and words; a front end draws
  only what a `Slide` carries. `Library::year_review` and the phones' fill it over the listener's own year
  bounds (`Calendar::year_bounds` refuses years no `Timestamp` or `SystemTime` holds).
  - Time heard counts everything; plays, rankings and the share of the sound read only what still has a row,
    and the slide says so. A slide with nothing to say is left out.
  - **`songs_new` is `None` unless history reaches before the year and was kept whole**, else every song
    would read as new; `songs_added` stands in.
  - Copies of one song count once on the desktop; collaborators are not split, as the Statistics pane does.
- **A year that is over is frozen the first time it is shown** (`wrapped_years`; the bytes of
  `YearReview::frozen`, a versioned layout read back by `unfrozen`), so a later delete or retitle cannot
  move a past year's rankings. A running year is read afresh and an empty one never kept.
  **`Library::age_the_history` freezes every finished year before forgetting a listen**, so a shorter
  `history-kept` costs the present and not the past. A later build's layout is shown afresh and left as it
  stands; a damaged one is read and kept again. Nothing syncs a kept year.
- **`Library::habits` is what the Statistics pane says beyond counts**: a `Rhythm` (hours, weekdays, days,
  busiest day, longest run), top genres and `FormatShares`.
- **A share is the link alone, one for three callers.** `Library::shareable` plus the pure `Shared::written`.
  Song.link's short page (`ShortForm::of`) is used wherever the service has one, else
  `https://song.link/` plus the service URL percent-encoded as one segment (raw, the server collapses `//`).
  Where nothing song.link opens is linked, the reference is asked where the track streams
  (`Shared::streamed_where_asked`), else the MusicBrainz recording, else nothing.
- `Reference::share_file` optionally uploads a whole file and answers its URL; it is a separate explicit
  action from `Shared::written`.

### History

- **History is kept as long as the listener says (`HistoryKept`), never past what a service was told.**
  `Library::age_the_history` drops `listens`, `unheld_listens`, `passes` and `playlist_plays` older than the
  span; a listen only at or behind the lowest `submissions` and `earlier_submissions` mark, so the slower
  service keeps what it is owed. `tracks.plays` and `played` stay. The binary ages at open; the pane asks
  twice before a shorter span.
- **Only an explicit sign-out stops telling a service** (`Library::stop_telling`: `lastfm --forget`, or the
  pane clearing a token or session). A run whose settings merely hold no account (another `--config` over
  the shared catalog) leaves every mark, so another run's unsent listens are still told.
- **The history taken out and brought in** (`traded.rs`, `KeptListens` in `kept_listens.rs`, which the
  phones' catalog answers too).
  - **An export reads one snapshot** (`HistoryPages` holds one reader in a read transaction), so a scan or
    removal between pages neither drops nor repeats a listen.
  - `bring_in` resolves each listen strictly as a remote one is (`synced::resolved`) and credits it as an
    `elsewhere` listen keyed by the service name and unix second, so bringing the same history twice counts
    nothing. Two songs in one second get a derived id with the sign bit set
    (`origin_of_two_in_one_second`, which the phones derive alike).
  - A listen within `SAME_LISTEN_WITHIN` of one already held is `held_already`, which catches what this
    player scrobbled itself. A song not held is counted `unmatched`, not kept (an unheld listen needs a
    path), and a later import brings it in once held.
  - **A JSON-lines file** is written by `line_of` and read by `heard_in_lines` (over the crate's own
    `json.rs`: the library links no `serde_json`). Every line is checked before any lands; a bad one refuses
    the file naming its line (`Error::ListenLine`), which the `listens` fuzz target holds. A file or stream
    is read a page at a time, so any size is bounded.
- **A service's told-ness is a mark in the history.** `submissions` holds the last `listens` id told per
  `ListeningService`; `submit_listens` tells past it in batches (`SUBMITTED_AT_ONCE`, or the
  `Scrobbler::at_once` of the service) and moves the mark past each piece with a `max`, so a later failure
  retells nothing.
  - `listens.id` is `AUTOINCREMENT` seeded past every mark, so an aged-away id is never reissued below one.
  - A batch refused as malformed is retold one at a time and a listen refused alone passed over; any other
    failure moves the mark only past what was told.
  - A service new to the catalog starts at the last listen held and is told nothing earlier, unless
    `tell_earlier_listens` asks (`earlier_submissions`).
  - **One process tells a service at a time**, by a `try_lock` on `<catalog>.submit-<service>`
    (`Error::AlreadySubmitting`), so window and `resonate play` never tell a listen twice.

### Suggestions

- **A suggestion is a named saved query, so it costs almost nothing.** `suggest.rs` writes the query through
  `Display for Search`, so suggestion and search box cannot drift; saving is `Library::save_query`. Nothing
  is offered below `ENOUGH_TO_OFFER` rows (`ENOUGH_OF_ONE_ARTIST` for artist lists). A genre or artist with
  no letter or digit, or holding `"`, is not offered. Names and reasons are said through the catalog, and a
  saved list keeps the language it was saved in.
- **Lists read from listening are saved queries too**, needing nothing the grammar cannot say (*On repeat* is
  `plays:>=3@1mo`).
- **More like an artist is a local reading of genres** (`kindred_to`): shared genres weighted by rarity.
  Genre sets are sorted so tied artists stay tied and ordered by name; a hashed set summed them apart by a
  last bit and the list changed between two reads.
- **Variety is a daily turn, not chance** (`taken_in_turn`), so lists read the same all day and in tests.
- **A list from listening gives way to one holding the same rows** (`Standing::GivesWayToTheSameRows`), so a
  small catalog is not offered one set of songs under five names; plain cards are measured first and stand.
- **What no play can move is kept apart** (`Filing`, kept under the names stamp), so a counted play re-reads
  only the listening half.
- **Felt lists** (*In tune with* a recent song, *Calm*, *Lively*) read `track_studies`, which the
  `update_hook` does not count, so they follow a study at the next counted change or the next day.
- **Every list is made once and offered by whoever holds the catalog.** `lists_to_offer` and
  `worth_offering` take plain readings, not a connection, so the phones fill `Filing`, `FeltSong` and
  `ArtistHeard` from their own index (`mobile.md`'s *Made for you*) and the turn and the accent table
  (`Reason::accents`) agree across all three.
- `Library::suggestions` is cached under a counter the `update_hook` steps for writes to tracks, albums,
  artists and genres, and under the local day.
- `pictured_by` picks up to four covers, skipping a picture already standing or one that merely looks like
  it (`resonate_codec::Likeness`, cached in `likenesses`). `albums.cover_print` (kept by triggers) means a
  sweep never reads cover bytes.

### Orders and paging

- **Every pane order is read off an index.** Each `SortOrder` in `HELD_BY_AN_INDEX` has one declared as its
  `ORDER BY` reads, collation and `DESC` included; `SortOrder::Relevance` needs none and `PlaysThisMonth`
  is a correlated count outside the list. **A reversed order needs no index**: `order_by` writes the mirror
  of the natural spelling and SQLite walks the index backwards.
  `every_order_the_panes_offer_is_read_off_an_index_either_way_round` refuses a temporary B-tree.
- **Every order ends on the row's id** (`a.id`, `r.id`, `p.id` likewise), so tied rows keep one place and
  paging neither repeats nor drops one.
- `SortOrder::Album` reads the album's filed name (`tracks.album_filed`, kept by triggers);
  `AlbumThenTrack` is the album-id order. `SortOrder::Format` reads lossless first via `lossless_codecs!`,
  which must match `Codec::is_lossless`.
- **A page of tracks is read from the last row's key, not counted to** (`Library::tracks_from`, `keyed.rs`):
  one seek an order term, each an index range, in one read transaction. Paging 500,000 rows to the end takes
  about a second where `LIMIT … OFFSET` took tens. A ranked search, `PlaysThisMonth` and a seeded `InTune`
  page by offset instead. No index exists for paging itself.
- **`TrackQuery` narrows** to `on_an_album`, `by_an_artist` (own or credited rows) and `servable` (a whole
  file with an audio suffix, or a cut of known length). `tracks_counted`, `playlist_servable`,
  `playlist_servable_counted`, `playlists_servable_counted` and `playlist_names_within` count and page in SQL
  for the media server (`upnp.md`).
- **Albums and artists orders are deliberately unindexed**: thousands of rows, so a temp B-tree wins.
- **Files are filed by their own sort names.** An artist files under the tagged sort name, else
  MusicBrainz's, else its name (`filed_as!`); an album under `ALBUMSORT`, else its billed title
  (`album_filed_as!`); a track under `TITLESORT` and `ARTISTSORT` through the generated `title_filed` and
  trigger-kept `artist_filed`, which use the sort name only while the row is billed as the file names it.
  All track orders are declared on those two columns.

### The saved query's direction, and order codes

- **A saved query's direction is its own column.** `playlist_queries.sort` is the order alone
  (`store::sort_code`/`sort_of` over `SortOrder::code`/`coded`, shared with the phones and the sync wire) and
  `reading` the direction.
- **A sort code this build does not know is a later build's order**: it reads as relevance, is never
  offered, and the code is written back unchanged (`SortOrder::Later`), so a newer catalog opens and syncs.
  An unknown `reading` code is refused. Builds before 0.20.0 refuse any code past 10 and hold such a sync
  body unwritten until upgraded (`sync.md`).

### An order seeded by the query

- **`SortOrder::InTune` seeds from the query's own text** (`Tuning::of`: first `key:`/`key:~` and first
  `bpm:~` or exact `bpm:` outside a denial), so a saved query carries no field for it. Rows rank by key step
  round the Camelot wheel (`KeyStep`, unheard last), then tempo nearness as a share of the seed, half or
  double counting (`tempo_apart`), then most played, album order, id. With no seed it is most played then
  album order, so the order is offered everywhere. Descending is the exact mirror. The phones compare the
  same `HeardFigures` in memory through `Tuning::nearer`.
- **Unseeded it reads off `tracks_by_plays_then_album`**, so the whole pane opens as fast as any other
  order (about 6 ms a first page on 500,000 rows against 135 ms sorted whole). A seed narrows as it seeds,
  so every narrowed row is ranked; both narrowing and ranking read `track_studies_by_feel` rather than the
  study row (*What a study measured is searched*).

### Connections and transactions

- **The planner is told after a change.** `restate_the_statistics` (`PRAGMA optimize`) runs after a scan,
  import, poll delivery or playlist import that changed something; without `sqlite_stat1` join order is a
  guess.
- **No connection maps the catalog file.** A 256 MiB map per connection counted every cover a listing
  walked past in resident size and bought no read time. Page caches are sized by `schema::Role`.
- **Readers are checked out, at most `READER_POOL`**, and a checkout gives up with `Error::NoReaderFreed`
  after `READER_AWAITED_AT_MOST` rather than hang. **A caller taking outside requests takes a
  `ReaderShare`** (at most half the pool, `Error::NoTurnToRead` past its wait), so the window's readers stay;
  the media server is the one such caller.
- **Every write begins `IMMEDIATE`**, so a second process waits out `busy_timeout`; a deferred read-then-write
  fails at once with `SQLITE_BUSY_SNAPSHOT`.
- **A deferred repair is claimed inside its own transaction**: check the marker or `settle_owed` unlocked
  only to skip the lock, then re-read it and every input once `IMMEDIATE` is held, so a process that waited
  behind another's repair does nothing.
- `store::cached` and `store::queried` prepare per-row statements once a connection (`STATEMENTS_CACHED`
  raised accordingly). `format!`-built SQL uses `execute`, except where it runs once a path of a removal.
  Reads by id batches go through `batched::prepare_batch`, which caches only the full batch's text.
- **A track is keyed by `(path, span_start)`**, `span_start` `NOT NULL DEFAULT 0` because NULLs are distinct
  in a unique index. Every lookup meaning *this row* takes the span; a playlist entry joins on both
  (`ON_THE_SAME_CUT`).
- **Each MusicBrainz id is weighed against its own column**: `tracks.mbid` is the recording,
  `release_track_mbid` the place on one release.

### The scan

- **A cue sheet claims the file it names, so sheets are read before audio.** `.cue` is a sidecar, not in
  `AUDIO_EXTENSIONS`. Each directory's sheets (name order) claim their files and only unclaimed audio is
  probed, so one FLAC is never both an album of rows and a whole-file row. A `FILE` cutting no audio track
  claims nothing; one naming a folder below is matched there (`claimed_from_above`); the first of two sheets
  naming one file keeps it. Matching is by exact name, else any case, else same stem with another extension
  (`cue::Naming`); a tie names nothing. `organise` resolves claims through the same `scan::claimed_beside`.
- Incrementality weighs the audio's mtime and the sheet's (`tracks.sheet_modified`), so editing or removing
  a sheet rescans the rows.
- **Embedded sheets and chapters are cut in the probe worker** (`audio.md`); a sidecar outranks them.
- `Library::scan_observed` tells a `ScanObserver` each file before it is weighed, in walk order, and the
  walker hears cancellation between files.
- **The walk reads the catalog once**, a snapshot per root (`Known::under`).
- **One pass walks or rewrites the tree at a time; a second is refused, not queued** (`Inner::walking`,
  `Walk` guard, `Error::AlreadyWalking`): scan, organise, retag, import, recompress, deletion, vault
  prune/release and root edits. Otherwise an organise could rewrite a path under the walker's snapshot and
  the prune take the row. `enrich` and `poll` stay outside.
  - Across processes the same through a `try_lock` on `<catalog>.walk`. Enrich and poll each have their own
    lock (`Error::AlreadyAsking`), so two processes never double the paced rate.
  - `Library::wind_down` cancels the pass and waits for the guard.
- **A folder-grouped album is re-keyed in place when its folder moves.** Only the sleeve tier embeds a path;
  a re-probed file would key onto the new folder, make a second album row and let `ORPHANS` take the old
  one's cover, ids and wants. `organise::re_key_the_sleeves` rewrites the key once the batches land, and a
  rescan leaves a row in its album where the new folder's key names none or another
  (`store::kept_where_it_was`).
- `ScanStats::failed` counts `Misnamed`, `Undecodable` and `Unreadable`; the match on the codec's error is
  exhaustive.
- **A Mac's names are kept composed** (NFC) by `resonate_core::naming::composed` at the walk, root
  registration and `store::path_text`, since HFS+ hands names back decomposed. Elsewhere it is identity.
- **A path is stored as text through `store::path_text` and read back through `store::path_of`**; a
  `PathBuf` built from a column without it is the defect. Invalid bytes are written as `U+FDD0` and hex
  (`resonate_core::path_text`), so a non-UTF-8 name round-trips and prefix scans still hold. A playlist file
  writes such a path as a `file://` URI of its bytes.
- **Hidden is not music**: dot-names, `$RECYCLE.BIN`, `System Volume Information` and `lost+found` are
  passed over. A dot-named root is still walked.
- **A root may not be inside a root; a wider one absorbs what it covers** (`store::register_root`). Tracks
  are re-parented, never deleted by cascade, so widening costs no play.
- **A row reached unchanged is not written.** Reached ids are held in memory (`store::Reached`) and only
  what the walk missed is marked (`seen = -generation`) once the walk is whole; the prune and move matcher
  read that mark.

### What the scan keeps when it cannot read

- **The prune takes every unreached row, so a row counts as reached wherever a gone file cannot be told
  from an unreadable one**: a changed file that will not probe, a directory or entry that cannot be listed
  or statted, and a cue sheet that cannot be read (io error, too large, or empty mid-rewrite), which keeps
  every sheet-cut row beside or below it and does not probe its file whole. A sheet that parses to nothing
  keeps nothing. An empty folder is guarded only where it is a volume, else no move out of an emptied folder
  could be paired.
- **A volume seen mounted is remembered, and its rows kept while it is not.** A directory on another device,
  or listed in `/proc/self/mounts` (a bind mount shares its parent's device), is noted as a volume **with the
  first batch of tracks on it**, so a cancelled or failed scan leaves no row on an unremembered volume. Its
  rows are kept and not walked while absent, and tidy passes skip them. It is forgotten only once unmounted
  with no track or playlist row under it.
- **Retiring a volume is the listener's call** (`Library::retire`, `forget_the_gone`): rows whose file is
  not there go; a file that is there keeps its row.
- A directory past `MAX_DEPTH` is warned over with rows kept. A symlink is weighed only where it names a
  directory and `follow_symlinks` is on; one naming a file is never catalogued, so a dedupe or organise never
  keeps or moves a link over its target. A row an older build made for such a link hands its history to the
  target's row before it goes. A link reaching into a registered root is not followed.
- **A panicked probe worker fails the scan** (`Error::Stopped`) before the prune, since short counts would
  prune rows never reached.
- **A scan tidies every root, prunes only walked ones, and touches a missing root not at all** (an unmounted
  drive is not an empty one; a named missing root is `Error::RootNotADirectory`). For roots not walked, a file
  is gone only where stat says `NotFound` or `NotADirectory` (`EACCES` is no verdict), and a gone path whose
  size some uncatalogued audio file in that root has is left for that root's walk to pair. What is gone beside
  is weighed as a move into the roots walked, by the one matcher. The window's watch scan walks only named,
  present, registered roots and tidies none beside them. A folder the look for uncatalogued files cannot list
  keeps every gone path of that root.
- `faults.rs` injects denied listings and stats, so the keeping is tested even where mode bits are bypassed.
- **A file landed is read alone, not its root walked** (`scan::read_the_landed`: a song from another device,
  a keep's landing), under the `Walk` guard after pending removals settle. It marks no other row. Where
  reading alone could differ from a walk (unregistered root, a cue sheet above, an unmounted volume, a link
  or depth in between) the root is walked instead (`LandedRead::OwesTheRootAWalk`).
- **`Library::read_unwalked`** reads songs on no disk (the UI lab, `lab.md`).

### Copies, hiding, removal

- **One song held more than once is listed once, as the best copy** (`alternatives.rs`). Copies share folded
  album, owner or artist, disc, track and title with lengths within `THE_SAME_LENGTH_WITHIN`. Best is
  lossless, then wider, higher rate and bitrate, then held first; the others name it in
  `tracks.alternative_of`. Copies are kept whole; only listings step past them (`scoped`,
  `+tracks.alternative_of IS NULL`, the plus keeping the term off the index). A removal of the best crowns
  the next.
- **Forgetting a folder leaves its vaulted rows and keeps its listens.** A vaulted row is left rootless
  (`vault.md`) and every forgotten row's listens are copied into `unheld_listens`.
- **Every removal of `tracks` rows goes through `forgetting::forget_rows`** with a `Forgetting` reason, which
  decides in one place: `Deleted` also drops wants the rows fill; `Folder`, `Delivery`, `Vanished`,
  `Tidied`, `Unreached` and `Superseded` drop none; `Displaced` (organise's stale destination row) keeps no
  listens, since the moving row takes the path and would be credited them. Every other reason copies the
  listens to `unheld_listens`. No removal marks `songs_deleted`: only a listener's delete does, before the
  file goes. `no_source_in_the_library_deletes_tracks_outside_forget_rows` enforces it.
- **A blank `ARTIST`, `ALBUMARTIST` or `ALBUM` names nothing** (`store::apply`).
- **Music filters narrow listings and keep the catalog whole** (`Library::filter_music`: extensions and a
  minimum length). Changing them drops the suggestion cache and moves `catalog_revision`.
- **A hidden track is kept and only stepped past** (`tracks.hidden`; a scan never touches it). Listings,
  counts and pane searches skip it; only a search *insisting* on `is:hidden` lifts the term
  (`Clause::insists_on`).

### A song keeps its versions beside it

- **A song keeps its versions beside it, and one of them plays; nothing is streamed in its place or deleted
  for it.** `versions_held` (song, copy held as a version), `versions_chosen` (the copy that plays; its
  `served` column is left NULL) and `versions_kept` (a download for a version, `lossless` where only a
  lossless file may land). Folding a copy hands over its choice and versions; a move keeps the row's id; a
  deleted copy takes its place with it. Choosing the song itself forgets the choice but keeps the versions.
- **Every caller that queues catalog rows plays a song as its version**: `Library::chosen_among` into
  `Chosen::in_place_of`, which answers only where the row is still that song's file and cut. The library sees
  no queue, so window, CLI, MCP and bus each map their own rows. A playlist keeps the song itself. The phones
  swap at their own boundary (`mobile.md`'s *Another version of a song*).
- **A version a service holds is downloaded beside the song** (`keep_as_a_version` queues `kept_songs` and
  `versions_kept`; refused with no music folder), and `settle_the_versions_kept` chooses the landed file.
- **Whether a song is another version is one arithmetic** (`versions.rs`, shared with the phones):
  `Quality` (lossless, bits, rate; a copy is above only where no count is lower and one higher), `TheSong`
  (folded title, artist, length, and the explicit/clean rule), `VersionSought::offered_for`.

### Finding higher quality versions of a playlist's songs

- **Finding higher quality versions of a playlist's songs: a higher copy held plays in the song's place at
  once, else a lossless one is wanted or downloaded; the song, its file and its history stay.**
  `replacements` holds the lossy track, the release row wanted (NULL possible) and when.
  `songs_to_better_in` lists each lossy song, and a lossless one only where a higher held copy exists;
  `replace` moves no file, so takes no `Walk`.
- **No file is looked at while a connection is held.** `replace` and `settle_replacements` read rows, stat
  files and vault objects unlocked, then write weighing each row against that evidence; a changed row is
  passed over, so a stalled mount never holds the writer.
- `replace` takes a held lossless copy if it is still there; else wants the track's release row and re-arms
  a standing want (`elsewhere::rearmed`), so a lossy delivery that once answered it is not taken; a lossless
  track is never wanted; else `unmatched`. `unwant` deletes the replacement with the want.
- **Whether a service holds a lossless copy is asked, never fetched** (`look_for_replacements`, over
  `Providers::without_last_resorts`). A matched song is asked by its release row; **a song matched nowhere
  by its own tags**, named-alike deciding. Offers named only for lossy sound are declined. `Offered` and
  `Unoffered` are kept (`replacements_looked_for`); `Unheard` keeps nothing.
- **A song matched nowhere is bettered by a keep** (`replacements_kept`), filed with the lossy song's
  picture, and the keep pass refuses a lossy file. With no music folder it is `unfiled`.
- **A replacement settles on evidence alone**, since nobody watches: the delivered file or a copy of the
  recording MBID, still lossless, with its file there, and alike in length within `LENGTHS_AGREE_WITHIN`.
  A merely named-alike copy is never taken. It runs after a scan's guard has dropped and only on a completed
  scan, never on a poll lane (`scan_leaving_the_replacements_unsettled`).
- **A replacement whose row moved is rejoined** (`rejoin_the_replacements`: release landed again, rematch,
  forgotten match). One whose track holds no row is kept NULL for later, not deleted, so a settle landing
  mid-enrichment cancels nothing; it may be ticked again. The phones' half is `mobile.md`'s *Higher quality
  versions of a playlist*.

### Albums and grouping

- **An album is whatever a grouping key names; several keys may name one** (`album_keys`).
- **A track names its album every way it can and joins the album the first name finds.** A MusicBrainz
  release id stands alone; else an `ALBUMARTIST` on a non-compilation, then the folder
  (`TrackRecord::sleeve`), then title and owner. It lends the album its other names, so `ALBUMARTIST`
  gathers discs and a folder gathers mixed billing. Every non-release key carries the title. Tracks that
  disagree on album artist leave the album none.
- **A sleeve is a folder made to hold an album**: none for a track directly in a root; a `CD2`/`Disc 3`
  folder answers its parent.
  - **A record filed loose in a root is gathered after the prune** (`loose::gather_the_loose`) only where the
    numbering says one record, so two *Greatest Hits* stay apart.
- **Disc words** are read in many languages, as words or numbers (`scan::disc_in_folder`, `numerals.rs`);
  *Discovery* stays an album. `{disc}` in a layout reads the same sets.
- **`album_keys.key` changes mean a rescan.** Keys are NFC-composed after lowercasing.
- **Albums proving to share a release are gathered, and both keys name the survivor** (`gather_under`,
  `gather`: tracks, release rows, keys, refusals, missing cover and year). Keys move, not rewrite, so a
  rescan finds each folder's old key.
- **An album takes the cover and year any track carries.** A file's picture is never replaced by the
  archive's, **except a thumbnail**: under `A_SMALL_COVER_BELOW` (1000 px, since phones and HiDPI draw large)
  with the archive's at least twice the side.
- **A file's picture is read after the commit, outside the write lock** (`OwedCovers::read_through`).

### Plays and moves

- **A play is a count, a date and a row** (`Library::track_played`: `tracks.plays`, `played`, a `listens`
  row). `listens` cascades from `tracks` with foreign keys on, so a reused id cannot inherit an orphan.
  `playlist_plays` has no cascade (undo re-creates playlists), so creating a playlist clears a reused id's
  `playlist_plays` and `playlist_sources`.
- **Moved files are followed, not forgotten and refound.** A gone row is paired with an arrival alike in size,
  duration, codec and tags (ties by path names), then by sound where unique, then by a digest of the first
  coded packets (`tracks.packets`, which taggers do not rewrite), then by a kept Chromaprint. A file stands
  only as spelled (`Spelled::stands`), so a case-only rename is a move. Only a row that is alone at its path
  with its file missing is paired. Among several alike, a pair needs each to be the other's one best, sharing
  at least the file name; a pairing by sound also needs a tag or the file name to agree. Guessing wrong would
  move a history to another song.
  - No file is decoded inside a transaction (`moves::to_be_heard` notes paths, the scan decodes lock-free,
    `follow_the_moved` writes).
  - The pair goes through `organise::files_moved`, so the row keeps id, plays, favourite, playlists, lyric
    and queue place. The old row is first refreshed from the arrival and reindexed, so a file retagged as it
    moved is found by its new names. A cue file is followed whole and a cut whose `INDEX 01` moved keeps its
    row (`store::follow_a_cut_that_moved`).
  - **An arrival waits in `unsettled_arrivals` until a whole reconciliation has settled it**, so a stopped
    or partial scan (the watch's) leaves it for the next scan to pair.
- **The count is the catalog's; a rescan leaves it.** A play of a row not held goes to `unheld_listens`
  (a non-path location under its URI, never credited and never told to a service).
  `history::credit_the_unheld`, after every completed scan, turns one whose path and start now name a row
  back into a `listens` row **under its own id and origin**, so a listen already told stays told.
  - `unheld_listens.id` is `AUTOINCREMENT` and `unheld_credited` remembers what each became, so a handle held
    while a song plays is spent correctly across a credit or a deletion.
- **What another device sent is written without an undo step and never told onward** (`synced.rs`,
  `sync.md`). Playlists and saved queries are written whole, a taken name aliased. A remote listen is
  `elsewhere`, unique on origin, and **a listen is offered only once settled** (`LISTEN_SETTLES_AFTER`),
  since the engine raises `heard` while the song plays and the remote insert ignores repeats.
- **What a lookup or study learnt is shared as an answer** (`answers.rs`), taken only where the recording is
  held strictly or the file is the same by packet digest. A cover lands as an archive cover by release id and
  a Lyricsfile by recording.
- `Library::synced_revision` counts sync writes, which `data_version` cannot see; `catalog_revision` adds
  other writers and keeps its last reading while the writer is busy.

## Enrichment

### What a lookup may write

- **A reference's answer lands beside what the scan read, in columns the scan never rewrites** (`mbid`,
  clocks, profile and release columns, and the release, link, genre, discography and want tables). A scan
  writes only the ids and what tags declare of a release, `coalesce`d. The ids and track and disc numbers of
  an answered row with an unchanged file are kept whatever the file says (only taking the name its audio was
  heard as replaces a file's value, `analysis.md`). Ids the file names none of are kept unless it was
  retagged, since lookups find them too.
- **`tagged_title` and `tagged_artist` are what the file was read as**, which is how a rescan tells
  retagging from identification: an answered row keeps its names while both return unchanged, else takes the
  file's and is asked again (`answered` nulled). A name taken off the stem is not a tag
  (`named_by_its_stem`, `store::RETAGGED`), and a padded or punctuated leading stem number is a guess
  (`numbered_by_its_stem`) that a lookup replaces and no tag write reads.
- **A guess is never written; a near miss writes nothing** (below).
- **What a lookup may overwrite is `Certainty`, a type.** `Exactly` (a recording id the file named, an ISRC
  of the file's length) may correct a name the file carried. `Nearly` (text search, fingerprint, ISRC take
  of another length) only fills blanks. Everything else fills and never replaces, except `release_title` and
  `artist_id`.
- **Billed by the release where one landed, by tags until then.** `albums.title` is never rewritten by a
  landing (it keys the album); `release_title` is the reference's, billed by `album_title!`.

### The pass

- **The seam is `Reference`** (vocabulary in `reference.rs`, `LookupOp`, `Mbid` and `Isrc` in core);
  `resonate-online`'s `Online` implements it. `Reference` answers `Option`s and `Vec`s and says nothing of
  how it reached them. `enrich.rs` walks it on a `resonate-enrich` thread.
- **The pass tells what it did outcome by outcome, one counter each** (`EnrichStats`, `outcomes.rs`'
  `Outcome::ALL`, which CLI, MCP and window read). A counter without an `Outcome` fails the exhaustive
  match. **A refusal is not a miss**: `no strict match` counts only where the reference missed.
- `EnrichSummary::stopped_by` says why the reference ended a pass (unreached, refused in a row, offline,
  metered). Game Mode ends nothing: the pass waits.
- The online crate's mapping is proved over captured fixtures; passes are driven by a faulting `Fake`
  (`tests/support/fakes.rs`), so no test needs a service.
- `Breadth::TheSong` asks one song's album, track, artist, lyrics and study again at once and neither marks
  nor clears an unfinished pass.
- **Both catalogs' passes walk through `walk.rs`** (`Walker`, `Queue`, `Seeks`, `Readers`), so queue, seeks
  and picture readers are written once. A queue key is asked once a run.
- **A picture is fetched beside the pass, never in it** (`PICTURE_READERS`, one on a phone), since the
  picture hosts are paced apart from MusicBrainz.
- **What a listener just reached for is asked next** (`Sought`): the newest seek is lifted to the front of
  what is left, once.
- `Ask::Artist` reads the artist's row when asked, so an mbid credited by a later album landing is used, and
  artists the pass brings in are asked before it ends (a capped run does not).
- Albums go first, since a landing album retires the tracks under it; rematch-only albums first of all.
- **`asked` and `answered` are the clocks; `asks` and `refusals` the back-off.** Due: never asked; unanswered
  past the doubling wait (`RETRY_AFTER`, capped at `WAITS_DOUBLE_AT_MOST`); answered over `REFRESH_AFTER`
  ago; or `refresh`. A refused row waits `REFUSED_AGAIN_AFTER` doubled.
- `Unreachable`, `Offline` and `Metered` end the pass and stamp nothing. Refusals carry on until
  `REFUSALS_THAT_END_A_PASS` in a row (`hearing.rs`); `TooLarge` does not count toward the streak. A row
  gone while asked about is passed over.
- **A running pass leaves a mark** (`enrichment` table); a pass the reference ended or that never ended is
  carried on at next launch, if the network is reachable (window and headless alike).
- **The strict rules and the hearing of answers are exported** (`top_release`, `the_strict_recording`,
  `due_again`, `Refusing`, `either_way` and their neighbours), so the phones weigh with them, not a copy
  (`android.md`). A rule changed here changes the phones' pass.

### Matching

- **Release by tag or strict match, artist by tag or exact match.** `albums.mbid` is asked directly, else
  searched; a strict release needs score `STRICT_SCORE`, the credit agreeing with the owner by id or name,
  and the track count equal to the declared count. Owner and score but not count, with a group, lands as the
  group. With no owner, the performers billed by the tracks are weighed. An artist needs `EXACT_SCORE` and
  the same name.
- **`AlbumToAsk::tagged_tracks` is the album's whole declared count** (`enriched::declared_whole`): a
  `TRACKTOTAL` is per disc on a set, so per-disc maxima add up unless a later disc numbers straight on.
- **Six ways to agree, ranked by `Spelling`'s derived `Ord`**: marked fold, stripped of marks, version
  qualifier dropped, each also through an alias, and above all `ById`. Agreement beats none, better spelling
  beats worse whatever the scores, score decides between equals.
- **A version qualifier is a closed list** (`VERSION_QUALIFIERS` in `resonate_core::titles`, shared with the
  providers): *(Remastered 2011)* goes, *(Live)*, *(Remix)*, *(feat. …)* and anything unlisted stay. The
  grouping key strips only a featured-guest bracket, since *(With Me)* is part of a title.
- **Phrase first, then words where the phrase landed nothing** (`found_either_way`). A refusal is no answer:
  a refused release search ends the album's ladder, a refused track search still goes on to its
  fingerprint.
- **An album no pressing matches lands as its release group**: `albums.mbid`, release search,
  `albums.release_group`, group search. `matches_as_a_group` weighs score and owner, no track count.
  `closest_release` takes a pressing and a `Fit` (`Exact`, `Wider`, `Narrower`), kept as
  `albums.pressing_fit` so a refresh never turns a closest pressing into a match. **Where every pressing of
  the group counts alike and the files declare no total, the counts are no guess** (`WiderAndAgreed`).
  Rows the rip lacks are release rows with no `track_id`. With no pressing counting anything, only a thin
  `land_release_group` runs, and asking continues.
- **A track is asked about in its own right** (a file with no `ALBUM` tag has no album). `Ask::Track` covers
  unpaired tracks; one an album landing paired retires silently.
- **Four routes, most exact first** (`Route::ALL`: ISRC, recording id, search, fingerprint). Search needs
  title, credit and length within `RECORDING_MAY_DIFFER_BY`, and is refused without a `tagged_title` unless
  the file names an artist and length and its stem says something (`named_enough_by_its_file`: *Track 07*
  asks nothing), or where no artist is known.
- A search answer carries the recording's releases and ISRCs, so `/recording` is asked only where it named
  none or (ISRC) several with no kind between them (`/isrc` refuses `release-groups`).
- A track naming its release lands the album where the album's own pass never answered.
- **`fingerprint.rs` is the recogniser seam** (`Fingerprints`, handed the study's print so no printer
  decodes). **A fingerprint is weighed on score alone** (`STRICT_SCORE`).

### Landing

- **Landing a release is one transaction, pairing its rows a second.** Wants under the album are read first
  and put back by track, recording, then seat where titles still agree. Release rows keep every ISRC.
  `release_credits` (the credit in order with MBIDs) is what a shared release is weighed by (`sync.md`). A
  want whose track the release no longer holds is dropped.
- `rematch_release_tracks` pairs release rows to catalog rows in passes: recording id, track id, title at its
  place, title anywhere, place alone. **Title outranks place**, else a pressing in another order stamps each
  file with its neighbour's ids. Rematching writes only where pairing moved.
- **A credit names an artist the catalog may hold**: identified by mbid (`write_artist_mbid`) through the
  column's fold, not asked.

### Choosing, refusing and forgetting

- **A rejected match is taken away, never landed again** (`Library::forget_the_match`): it is kept in
  `refused_releases`, the landing's writes cleared, and **tracks revert** to what their files said, including
  any release-stamped recording id or ISRC (the row is marked `probe_again`). Only the release is refused,
  not its group. `take_pressing` lifts the refusal and lands the chosen pressing. Gathering two
  albums carries their refusals to the survivor.
- **The listener can place a held track on a release** (`recordings_of`, `place_on`), choosing only among
  recordings that are strictly its own (the identified one, an ISRC's, or the strict search).
- **The listener can take a recording a near search found** (`recordings_like`, weighed by no strict rule;
  `take_recording` lands it as `Exactly`).
- **`forget_what_was_fetched_for`** puts a track's names back to its tags and clears what the lookup added,
  keeping album ids and the track's `mbid` and `isrc` (a tag may have given them). A cover the files carry or
  the vault holds stays.
- `set_isrc` writes a typed ISRC and clears the clocks, so the next lookup asks by it.
- **Missing and dismissed**: a release row with no file or an unheld release can be dismissed
  (`dismissed_missing` by position and folded names, `dismissed_releases` by group MBID; both outlive a
  refresh). **A want and a dismissal undo each other**, and `want_in` on a standing want makes it due again
  and forgets refused offers (`providers.md`).

### Artists and credits

- **An artist is keyed by the fold of its name** (`folded_letters`: lowercased, accents dropped on Latin,
  Greek and Cyrillic only, since a kana or Indic mark changes the word, plus `ł`, `ø` and the like).
  `tracks_fts` holds the same fold. The billed spelling is the one with the most marks, so scan order does
  not decide it. `enriched::folded_title` is another fold that keeps marks, as evidence.
- **A catalog keyed before a fold change is folded back when opened** (`store::reconcile_artists`, gated by
  `artists_fold_wanted`): one row kept per fold, the rest handing over tracks, albums, genres, links,
  releases, dismissals, credits, favourite, portrait and sort name.
- **A collaboration is listed under every artist it credits, never as an artist of its own**
  (`track_credits`, rebuilt on every orphan sweep).
  - `KnownArtists::credited` is the one weighing, shared with the phones. `feat.`, `vs.` and `x` always cut;
    `with`, `&`, comma and the rest cut only where **a side is held** as an artist, and not before a side
    opening on *the*, *his*, *her* or *their* (*Florence + the Machine*).
  - **A name MusicBrainz bills as one never splits** (`release_credits`), and a split that no longer holds
    takes its tracks back. **Names a tag lists apart** (`LISTED_APART_BY`) are artists apart, held or not.
  - A split track's `artist_id` is its first member unless it names a member or the album's owner. An artist
    row whose own name splits is marked in `collaborations` and left out of listings, while the album still
    reads its credit.
- **A discography is kept once the profile lands** (`release_groups_of`; `worth_keeping` keeps albums, EPs,
  singles and soundtracks). *Unheld* means no album has the group's mbid, and **a single is held wherever
  its song is** (`artist_releases.song` against `tracks.title_words`). What the browse cap left unread is
  recorded (`releases_unread`) and read on request (`read_the_rest_of`). A refused discography is due again
  within the hour.
- **Missing tracks and unheld releases are narrowed by the words typed**, through one shape (`Infix`) over
  FTS5 `trigram` tables.
- **A piece of a word is looked up in a trigram index, not scanned for**, with rules that cost time to learn:
  - The indexes are `content=` tables kept by triggers.
  - **`ESCAPE` is written only where the pattern escapes a letter**: SQLite gives a virtual table only a
    two-argument `LIKE`, so `LIKE … ESCAPE` reads the whole index.
  - A piece under three letters is a plain `LIKE`.
  - **A piece most rows hold is scanned, not looked up** (an index hit costs about ten row scans):
    `Infix::is_looked_up` asks the `fts5vocab` count against `SCANNED_FROM_ONE_ROW_IN`.

### Open, settle and pictures

- **Open settles credits and sweeps orphans only if owed** (`settle_owed`, set by triggers), so a
  reader-only process takes no write lock.
- **A scan regroups copies only for the songs owed** (`regroup_owed_tracks`), whole only past
  `REGROUPED_BY_TITLE_AT_MOST`. A trigger's insert names no conflict clause (`NOT IN` instead), since SQLite
  overrides its `OR IGNORE` with the outer statement's policy.
- **A picture is kept apart from the row it pictures** (`album_covers`, `artist_portraits`, cascading):
  SQLite keeps a large value on overflow pages that any later column read walks, which made album listings
  read every cover. `cover_print IS NOT NULL` is *has bytes*; `store::keep_the_cover` and
  `let_go_of_the_cover` are the only writers. The migration runs no `VACUUM`, so the file grows once.
- **A cover says where it came from** (`albums.cover_source`), the file's wins over the archive's except a
  thumbnail, and a vault cover is not weighed. `cover_asked` is stamped once the archive *answered*, never
  on a failed fetch; `look_again_for_covers` asks unanswered ones each run. `ask_again_for_covers` clears the
  stamps (and `asked` on an uncovered album never answered). A release MusicBrainz says has no front cover
  asks the group's instead. Portraits follow the same shape (`portrait_asked`).
- **A link is a relation, a service and a URL** (`resonate-core`'s `link.rs`): the relation by MusicBrainz's
  exact type string, the service by the URL's host.

### Wants and lyrics

- **A want is a release row the catalog holds no file for; a provider fills it** (`Library::poll`,
  `providers.md`). A file or stream is kept in the vault (or filed in the music folder; a stream with neither
  is dropped), and `offered` only ever names something that can be opened: an unkept delivery, a wrong length
  or a row already taken offers nothing. `forget_delivered` remembers the forgotten delivery so it is not
  taken again. A later pass that finds nothing keeps the earlier offer, and a refused, late or absent provider
  counts as no try.
- **A lyric fetched once is kept, and so is a miss; what is kept only gets better** (`lyrics_kept`, keyed by
  path and span). `LyricDetail` never trades down (`Plain` < `Lines` < `Lyricsfile`); a miss is due after
  `MISSED_AGAIN_AFTER`, a short one after `BETTERED_AFTER`.
  - Rows go with their track, and when size, mtime or span moves. A tag write touches no audio, so
    `files_retagged` holds the words across the trigger.
  - The sweep reads only keys a track let go (`lyric_keys_let_go`).
- **The lookup asks for every track's words beside the pass** (`Verses`). A refusal is noted in
  `lyrics_refused`, apart from a `NULL` text, which means a miss the window reads (`lyrics.md`).
- `lyrics:` searches `text` only, never a Lyricsfile's YAML.

## New releases

- **A pass asks MusicBrainz now and then what held artists have released since last asked**
  (`look_for_new_releases`, `new_releases.rs`). Due: an mbid artist held (not Various Artists; a favourite
  where asked for favourites), never asked or not within `NEW_RELEASES_ASKED_AGAIN_AFTER`.
- **New means first released on or after `A_LATE_ENTRY_STAYS_NEW_FOR` before the last asking** (before now
  for a first ask), so a late entry is found and a long discography is not all new. An undated release is
  never new. A group is found once, never where held.
- What stops a lookup stops this pass; a refusal counts the artist as asked; a pass ended part way carries on
  next time, each artist's stamp landing with its answer.
- **The reference is MusicBrainz itself, never `Layered`**: a kept or mirrored answer would say what was
  known before (`musicbrainz_itself`).
- A found release stands until held, wanted or dismissed; `new_releases_untold` is told once.
- The window looks shortly after opening and hourly while `new-releases` is on and the gates open;
  `resonate new` is the terminal's (`binary.md`). The phones share `new_since`, `is_new` and `released_on`
  (`mobile.md`'s *New releases*).

## Writing the catalog back into the files

`resonate-codec` holds the seam (`TagField`, `Writing`, `TagSink`, `FileTags`: lofty writes, symphonia
reads, so a write is weighed against what the rest of the build sees). `Library::retag` is the pass behind
`resonate tag` (preview until `--apply`) and the pane's *Rescan, refresh and retag* group. It takes the
`Walk` guard, and a vaulted row is `Unwritten::Vaulted`.

`FileTags::writes` refuses formats the build would not read back. Read as written: AAC, AIFF, DSF, DSDIFF,
Monkey's Audio, FLAC, Matroska audio, MP3, MP4, Ogg Vorbis, Opus, WAV, WavPack. `.caf` and `.oga` are not.

### What is written

- **Every `TagSet` field a writer can reach is a `TagField`**, compared in the file's own spelling. A field
  with no lofty key in a tag kind (APE BPM and key, ID3 performer) is written into the concrete tag
  (`TagField::unkeyed_in`). **Names are append-only**: the undo record keeps them by `TagField::as_str`.
- A field edited twice in one `Writing` holds each value, which the reader joins with `LISTED_APART_BY`.
- **A guess is never written.** Track name and artist need `tracks.answered`, album names and totals
  `albums.answered`, album artist the artist's own `answered`. **A closest pressing is not written as a
  match**: its ids, barcode and totals are withheld, so a 14-track rip on a 12-track pressing never reads 12
  and the next lookup does not take it as the album's own. The totals alone go where every pressing agrees
  (`WiderAndAgreed`). A group landed alone has no totals. Identifiers go whatever answered.
- **A sort name is the lookup's only where the file names none.**
- **Only the difference is written** (one probe a file, no writes for a written library).
- **A picture is the catalog's to give, the file's to keep**, under `albums.cover_source`'s rule, replacing
  every picture the reader takes as the cover (`writing::uncovered`) and weighed against the bytes read back.
- **A favourite is this build's rating, plays the count every player reads; anybody else's stay.** The rating
  is under `resonate_codec::RATED_BY`; plays go under the FMPS name. FMPS rating (WavPack, Monkey's Audio) is
  touched only where the favourite changes, so another player's fraction outlives a count. lofty's generic
  tag drops unknown names, so `counted.rs` writes them in the concrete tag and reads them back there.
- **Fetched lyrics go into a file's tags only when the listener asks** (`RetagOptions::lyrics`), never with a
  run's names. ID3v2 takes them frame by frame (`sung_into`): a sheet a `SYLT` reads back byte for byte is
  written as `SYLT` plus untimed `USLT`, else `USLT` alone, keeping language and encoding, so the walk back
  restores a `SYLT` as a `SYLT`.
- **A measured tempo and key go into a file's tags only when asked** (`RetagOptions::tempo_and_key`,
  `resonate tag --tempo-and-key`), a key the file already holds in any spelling counting as the same.

### What a write never does to a file

- **A field cleared is cleared from every tag the file holds** (`writing::cleared_elsewhere`), since the
  reader takes a name from whichever tag says it. A field set needs no pass (`audio.md`).
- **An ID3v2.3 tag stays v2.3.**
- **A write never touches its file until it is whole**: a staged sibling, synced, renamed over, the folder
  synced. The stage is `Held` (`rust-style.md`), and a dead writer's is swept by the next write.
- **The copy lands only over the file it was taken from** (`Taken`: writable, same device, inode, length,
  mtime), else `Error::ChangedWhileWritten`. A file the listener may not write is refused up front
  (`PermissionDenied`), though a rename would have succeeded.
- **What a rename would lose is kept**: symlinks written where they point; owner, mode and xattrs carried; a
  file with a second name, or whose attributes cannot be carried, is written back into its own inode. The
  staged copy is `0600` until whole.
- **A write mends before it stamps and reads** (`mend_what_dead_writers_left`), so a mend never moves the
  stamp the write is weighed against.
- **A write is confirmed by reading it back**; a mismatch is `Unwritten::Unconfirmed` and the catalog is not
  followed. A write that landed but reads back otherwise keeps its undo note.

### Landing and crash safety

The order of attempts: a clone where the filesystem shares extents, landed as a staged copy; else in place
(lengthening the head where it outgrew its room); else a full staged copy.

- **In place** (`landed_in_place`): lofty writes into an `Overlay`, only differing pages land, at most
  `MOST_BYTES_WRITTEN_IN_PLACE`. **No page lands without an undo journal** (`resonate-undo`: both lengths, old
  and new bytes, a check), written and synced first; where neither the folder nor the spool will take one, a
  staged copy is used instead. A failure part way rolls back at once.
- **A head is rebuilt, not rewritten** (`Head`, for FLAC, ID3v2, Ogg Vorbis and Opus): padding absorbs the
  change in the old length, or the tag grows with `PADDING_LEFT_FOR_THE_NEXT_EDIT` of room. **An Ogg head
  keeps its audio pages byte for byte while its page count stays**; where it changes, later pages of that
  serial alone are renumbered, a page at a time. **lofty pads no Ogg comment** (`preferred_padding(0)`: its
  own padding is rounded to pages and left grown comments with no fitting length).
- **A grown head is lengthened by inserting a range** (`insert::lengthened`, `FALLOC_FL_INSERT_RANGE` on
  ext4, XFS, F2FS) only while nobody else has the file open (`Shifting::while_alone`: a write lease,
  `dependencies.md`, else, as for another account's track without `CAP_LEASE`, `/proc/<pid>/fd`; root's
  unreadable processes are assumed not to hold it), so a decoder is never handed
  shifted bytes. **The order is the crash safety**: journal synced, range inserted and synced, head written
  and synced, journal removed. A shifted journal is carried forward, not rolled back.
- **The staged copy is laid out by `Head` too**, and a head that outgrew its room is laid while copying, so
  the audio moves once.
- **A write back at another length waits for the track's readers** on Linux and Android, else
  `codec::Error::HeldOpenElsewhere`. **macOS and Windows cannot learn who holds a file**, so a player reading
  there may be handed shifted audio: a known limit, chosen over refusing every such write. A write back at
  the same length lays only differing pages and goes ahead everywhere.
- **A whole copy says what the track was** (page hashes, lengths, check). A dead writer's `.resonate-whole` or
  `.resonate-torn` copy is finished over the one track its name resolves to, and only while the track is still
  between the two; without that record nothing is written. Before a copy is written back into the track's own
  inode it is renamed `.resonate-whole`, and `.resonate-torn` if that fails part way (`WrittenBackPartway`). A
  page matching neither side is another program's edit (`ChangedSince`, copy dropped), and a cut name two
  tracks share is finished over neither.
- **A copy kept away from the track's folder names its track** (`spool::kept_under`, a per-user `0700` folder;
  used where the folder refuses new files). Journals and copies there and beside the track are mended only
  where a regular file this user owns (never a link), since a trailer is a hash anyone can compute and shared
  folders are anyone's. A track named by a journal is opened without following a link. The spool folder is
  used only where it is a real folder, owned and closed to others.
- **A journal is weighed before it is applied**: it rolls back only where the file's length lies between the
  two it records and every byte is its before or after. Anything else is another program's file and is left
  alone.
- **A kept name is never taken from another writer** (a pid is not unique across Flatpak namespaces):
  `create_new` or `unreplacing::renamed_over_nothing`, trying further names.
- `faults.rs` injects a mid-save change and a torn write back, since fixtures cannot.

### WAV, DSD and Matroska specifics

- **A WAV whose ID3v2 tag stands before `RIFF` has it moved into the RIFF** as an `id3 ` chunk (word
  aligned). A copy short of its declared size is refused, or the chunk would land inside the audio. Writer and
  reader share `MAX_ID3_CHUNK_BYTES` (`Error::Id3ChunkTooLarge`).
- **DSF and DSDIFF take an ID3v2 tag where the DSD reader looks.** **A header that would put the tag inside
  what the file holds is refused before writing** (`Error::TagWouldLandInside`), since lofty trusts the
  declared sizes. A DSDIFF's `DIIN` is left as it is, except that a taken title or artist is removed from it
  too, or it would read back.
- **A Matroska write moves no cluster**, so no `CueClusterPosition` goes stale
  (`matroska_tags`, our own: lofty has none). The one `Tags` element goes where the old one sat, else at the end with a `Void`, and the
  `SeekHead` is rewritten in place. A rewritten element drops its `CRC-32`; a `Void` is written as its header
  only, so a multi-gigabyte one costs nothing. **Refused, file untouched**: unknown sizes, a segment CRC,
  two `Attachments`, a `SeekHead` with no room, and the other layouts `matroska_tags::rewritten` lists.
- **A picture is attached once, after the clusters, indexed like `Tags`** (`matroska_tags::attached`),
  joining an existing `Attachments` that holds no cover (refused where an `AttachedFile` already
  carries a cover's name or our `FileUID`), and evicting `SeekHead` entries pointing before the
  first cluster if room is short. **Tags and picture are one landing**, so a refused picture leaves the file
  byte for byte; a keep then retries without it.
- **A Matroska name is spelled so it reads alike under both `tags::Naming`s**: `TITLE` and `ARTIST` in a
  level-30 `Tag`, the rest at level 50. Old content is kept byte for byte unless a written field reads from it.

### Sheets

- **A row cut out of a shared file is written into the cue sheet, never into the file** (`sheeted.rs`). An
  embedded cut, or a sheet unfound or changed since the scan (`Unwritten::Cut`, `SheetChanged`), is passed
  over. Disc fields rows disagree on go per track where the field allows.
- **A sheet is edited line by line in its own encoding, every other byte kept**
  (`resonate_codec::SheetText`). Text the code page cannot spell is refused (`SheetUnspellable`), not
  carried into UTF-8.
- **A sheet lands as a held staged copy, checked, renamed over and read back**, and the catalog follows
  (`sheets_retagged`), so the next scan sees it unchanged.
- **A sheet write is on the same undo** (`retagged_sheets`), which keeps only lines still saying what was
  written. The notes follow the sheet and file through organise and scan moves; a sheet moved by itself is
  put back by nothing.

### Following, undoing and the plan

- **The catalog follows the file, before the read-back** (`files_retagged`: size, mtime, tagged and sort
  names for fields written), so another program's edit meanwhile is still read by the next scan. A written
  file's studies are held across it (`analysis.md`).
- **The preview is the plan**: one `Retagging` is built and applied or not. Rows are read a page at a time
  (`paged::Paging`) and a file is never split across pages.
- **The last applied run can be put back** (`retagged`, `retagged_fields`, `retag_walks_back`).
  - **Notes are written before files**, and a failed or cancelled write's note is dropped. A note that cannot
    be written stops the run before any file, and a run's first page that writes anything clears the previous
    run's notes.
  - The note keeps what was written beside what was replaced; the walk back leaves a field the file no
    longer holds, and plans from the record, not the catalog, so undoing the undo works too.
  - A walk back cut short keeps the notes of files left unfinished.
  - A replaced picture is kept once (`retagged_pictures`).
  - The records are keyed by path, so `organise::files_moved` moves them.

## Deleting

- **A deleted track goes to the trash with its own sidecars; its listens stay in the totals**
  (`Library::delete_tracks`, `deleted.rs`, under the `Walk` guard).
- **Already gone needs evidence**: a trash saying gone settles the removal only where `OutOfReach::has_gone`
  agrees, so a file on an unplugged drive or behind a refused stat keeps its rows.
- **No trash is no deletion**: a file that cannot be trashed is kept with its rows.
- **The trash** is the freedesktop one written by hand (`trash::send`): the home trash where on the file's
  device, else `.Trash-$uid` at its mount, **used only as real folders owned by the user and closed to
  others**, since another user may have made it first. It never replaces an entry already there, and its
  `DeletionDate` is the listener's local time. `Library::trash_through` substitutes another: Flatpak's portal
  (`trashing.rs`, `mpris.md`), and on macOS always Finder's (`FindersTrash`, since a hand-written bin is a
  folder no Mac shows). The file's device is compared before the home trash is made. The `.trashinfo` is
  created with `create_new` and synced before the file moves, and removed if the move fails.
- **Sidecars go with the file removed** (`deleted::sidecars_of`): the `.lrc` unless another audio file
  shares the stem, and a `.cue` naming this file alone. A sidecar the trash refuses is reported as kept.
  Emptied folders are pruned up to, never including, a root.
- Per removed path, in one transaction: drop the wants it fills (else the next poll refetches it), copy its
  listens into `unheld_listens` (a restored file is credited again, told to nobody twice), drop the rows and
  sweep. So plays and time stay in the statistics, while most-heard lists shrink.
- **A deletion is remembered for the sync before the first file goes** (`songs_deleted`), since a row whose
  file is gone reads as not held and a followed playlist would fetch it back. A kept file's marks are taken
  back. Folding a copy marks nothing. `forgive_deletion` passes over a key a removal under way still holds.
- **A removal under way is kept in the catalog until settled** (`removals_pending`, `removal_marks`). A run
  that dies between is finished by the next deletion, the open, or the start of a scan, which weighs each
  file: standing is kept, gone settles, out of reach stays pending. A held key is not forgiven while its
  file moves.
- **Delete from every device** (`delete_tracks_everywhere`) also queues the recording of each file that went
  in `songs_deleted_everywhere` with the delete's time, waiting for sync even while it is off. `take_deletion`
  removes only copies surely the recording (`Recording::surely_names`), added before the moment given, and
  whole files alone at their path; a song added again by hand afterwards stays (`added_by_hand_since`,
  `sync.md`). A vault object no row names leaves the vault (one that will not go waits for prune), and the
  window asks first.
- **Files holding the same bytes are folded into one song** (`identical_copies`, `identical.rs`, which the
  phones call too): grouped by size, confirmed by digest then byte for byte. The kept one is chosen
  deterministically (`kept_first`: no ` (N)` suffix, then path). **`fold_copies` weighs each pair again before
  touching it**, hands history, playlists and queue rows to the song (`copies::handed_over`), then trashes the
  copies. `resonate dedupe` and the *Identical songs* page call the same two functions. A pair that changed
  since the preview is left and named (`Deleted::changed_since_found`), and a handed-over copy's plays are
  zeroed, so a copy the trash refused adds nothing twice.

## Re-compressing a FLAC

`recompress.rs` writes a FLAC again, smaller or under a lower ceiling, and **keeps the original unless the
copy is both verified and smaller**. `recompressing.rs` is the library pass.

- **`Ceiling`** (`Kept`, `Studio`, `High`, `Cd`) is the highest quality kept; a rate above it takes the
  highest of its own family that fits. A source the encoder cannot write under `Kept` is kept.
- **One seam, two callers**: `recompress_into` (the phones stage outside the document, `mobile.md`) and the
  desktop's `recompress_in_place`, which swaps only where size and mtime are as read, the file has no other
  hard link and attributes carry.
- **The header is carried, not rewritten** (`resonate_vault::FlacHead`): every metadata block but the seek
  table, and the tags before and after the stream, byte for byte.
- **A cue sheet follows a changed rate** (`rescaled.rs`, positions in integer arithmetic; CD-DA flag kept
  only where the result is still one). **An application block keeps the original under a new shape**, since
  its body may describe samples.
- **Verified both ways**: the source must match its own STREAMINFO MD5, and the copy must decode to what the
  encoder wrote. Resampling is `resonate-dsp`'s at very high quality with dither. The encoder stops once the
  copy reaches the original's size.
- `Library::recompress` refuses a cue cut, a vaulted row, a non-FLAC and a row outside the roots before
  reading, and reads the result back through `read_the_landed_while_walking`, so the row keeps its identity
  and studies are redone.

## Bookmarks

- **A bookmark is a place in one row, kept under the row's id** (`bookmarks`: `at` as the row plays it, an
  optional name), so it follows the row through rescans and moves, goes with it, and is handed to the
  original when a copy is folded. A file's chapters cut into rows are its other parts
  (`parts_of_the_file`).
- **A bookmark travels to the listener's other devices** (`sync.md`'s *A bookmark travels*): kept on the
  first confirmed copy whose length agrees within `BOOKMARK_LENGTHS_AGREE_WITHIN`, and renamed or forgotten
  only as the bookmark of that id and `made`. Local changes move `catalog_revision`; no catalog step.

## Files by size

`Library::largest_files` lists files largest first off `tracks_by_file_size`, one entry a file (a cue file
once, with its track ids), paged by key, never offset. A vaulted row is listed by its own file and flagged;
vault objects are not listed. The window's *Manage storage* page reads it.

## Organising

`Library::organise` files tracks under a layout (`organise-layout`, `--as`), under the `Walk` guard, and
re-keys sleeve albums after the moves.

### The layout

- **Segments are split before pieces are read**, and `as_one_component` writes a value's `/` as `-`, so no
  tag or template can name a path outside the root. A bad layout is refused when *read*, never half-way
  through a library. `DEFAULT_LAYOUT` is asserted against `Display`.
- `[ … ]` is an optional part, written only when every field inside writes something.
- **A pattern kept before optional parts keeps its brackets as letters** (`brackets_as_letters`): the old
  `organise-as` key, a phone's old preference, a layout a peer told unmarked. `Layout::told` marks new ones
  so an older build refuses them.
- `{albumartist}` falls back to nothing, never the track artist, which would scatter a compilation.
  `{disc}` is read as the scan reads it (tags and folder names both), only where the album has more than one.
- **A component is what a filesystem takes**: control characters, edge dots and spaces trimmed (a scan
  passes dot-names over and would prune them), cut to `COMPONENT_BYTES`; the extension's room is reserved in
  the last segment, else a cut name is pruned with its plays. A last segment resolving to nothing is
  `Refusal::Unidentified`.
- **Volume limits are per root** (`Naming::of`): FAT, NTFS, SMB and every Windows root get `Portable`
  (reserved characters and device names), and Windows also obeys `MAX_PATH` by shortening components
  (`reach.rs`, `windows.md`). Derived staging and parking names are cut to fit 255 bytes.

### Planning and moving

- **The preview is the plan the apply performs.** Only root namings and album disc counts are library-wide;
  everything else is read paged and a folder's listing dropped once passed (`Tracked` asks the catalog about
  paths, 512 at a time), so memory does not grow with the library.
- **Files move before the catalog, in batches** (`MOVES_PER_BATCH`): a crash leaves a moved file the next scan
  follows, whereas the reverse would name absent files. A failing rename puts back its own unit; a failing
  catalog write puts back the whole batch. A step that cannot be put back (a stranger took the old name) stops
  the putting back there, and the catalog names each file where it stands.
- Each move is weighed again as it is made (a source gone, a destination taken meanwhile), and a cancel is
  heard between units, never inside one. Folders a batch made and did not fill are removed.
- **Every rename refuses an existing name** (`unreplacing::renamed_over_nothing`: `renameat2(RENAME_NOREPLACE)`, else
  link and unlink, else a reserved name), never check-then-rename. Two planned destinations differing only in
  case collide on a folder that folds case, already in the preview. Other refusals include `Loose` (no folder
  between the file and the root), `Collided`, `SourceGone` and `Unmoved`.
- **A destination that is another hard link of the file** lands as `Landing::Linked`, and a row catalogued
  there hands its history to the moving one. A case-only change on a case-insensitive volume renames the
  file in place, but never where the destination is another name of it elsewhere.
- **Follow-on state is rewritten in one transaction** (`Library::files_moved`): tracks, playlist entries,
  lyrics, kept songs, queue rows, offered undo steps; then undo stacks (`undo::followed`) and the live queue
  (`Command::Relocate`, over the bus from the CLI).
- **A chain is ordered; a cycle is broken through a parked name** and **lands whole or not at all**: the
  whole cycle is one unit, never split by a batch or a cancel, and any refusal puts every step back.
- **A rename across filesystems is a copy**, staged `0600`, attributes and mtime carried, synced and renamed.
  **The source is removed only after the catalog committed** and every folder touched is synced. A run
  killed in between is recognised next time (`already_copied`).
- **A staging file is noted before it is written** (`staged_writes`), so a killed run's is swept by the next
  apply, unless a living writer holds it.
- **The last applied run can be walked back** (`organised`, noted batch by batch with the moves,
  `walks_back`), in reverse through the same `apply`. A file moved or gone since is refused, and a walk back
  cut short keeps the units not yet put back.
- `OrganiseOptions::only` files named paths, `roots` named roots (`Error::NotARoot`, checked on the pass
  thread since reading before the guard could deadlock a writer).

### What travels with a file

- Sidecars sharing the stem, unless a longer audio name claims them. A folder's pictures follow where every
  track leaves for one folder.
- **A cue sheet travels whatever it is called.** Naming one file it is rewritten for the new name
  (`codec::cue::renamed`: one byte run, everything else kept; carried into UTF-8 with a mark if its code page
  cannot hold the name). **Naming several files, they move as one `Move`** that a batch never splits, all in
  one folder, else `Refusal::SharesASheet`. A file a sheet above cuts is `NamedFromAbove`.
- **New songs are organised as they arrive** where `organise-new-songs` is on: `ScanSummary::arrived` leaves
  out a root's first reading, followed moves and cancelled scans. A delivery is already filed, and a song
  from another device is filed under the whole layout from the sender's `HeldTags`.

## Taking files in

`take_in` (drop on the window) runs on its own thread with no catalog, so no `Walk` guard; a scan follows.

- **Taken: what the scan reads, plus companions** (cue sheets, pictures, lyrics, files named after a track);
  names are kept and nothing overwritten (`name (2).ext`; identical bytes are `AlreadyHeld`).
- **A copy is whole, read back, then named**: staged under `Held`, synced, `hard_link`ed (refusing an existing
  name), `rename` where no links. A run sweeps dead writers' `.resonate-part` files in the folders it lands
  in; a copy that does not read back is `Unverified` and not kept.
- **What travels with a track follows its landed name**, including `FILE` lines of sheets
  (`renamed_cue`). The source is never touched.

## The search grammar

### Words and terms

- **`Search::read` is the whole grammar.** A token is a word unless it names a field: column words
  (`title:`, `artist:`, `album:`, `genre:`, `lyrics:`, `albumartist:`, `composer:`, `label:`, `catalogue:`,
  with spellings in `COLUMN_ALIASES`) or terms (`year:`, `added:`, `plays:`, `played:`, `length:`, `rate:`,
  `depth:`, `codec:`, `is:`, `bpm:`, `key:`, `energy:`). An unknown field or value reads as words, never a
  parse failure. `Display` is canonical and reads back, which suggestions and saved queries rely on.
- `added:` and `played:` measure from query time, so a saved query answers differently tomorrow.
  `plays:>20@30d` counts over `listens`, the one term no index serves, so it narrows and never orders.
  `year:` is the album's; `rate:` and `depth:` the file's. `is:hires` is lossless above `CD_SAMPLE_RATE` or
  `CD_SAMPLE_DEPTH`.
- **`albumartist:`, `composer:`, `label:` and `catalogue:` are not indexed** (`Column::is_indexed`): they
  narrow through the SQL functions `holds_words` and `lists_words`, and a bare word reaches none. A song
  with no album holds none of them, and a denial holds every such song.
- **What a study measured is searched; a song with no figure holds none of it**, and a denial holds it.
  `bpm:` is in whole beats, `energy:` out of ten, `key:` a name, Camelot or Open Key, written back in the
  spelling typed. A leading `~` takes the neighbours (`key:~8A`: relative and a step round the wheel;
  `bpm:~124`: within 4% of it, its half or double). The file's own BPM and key tags are not read, so one
  term never answers two methods that disagree.
  - They read `track_studies_by_feel` with `INDEXED BY`, since the planner would otherwise read each study
    row, a page of its own (seeded first page 0.5 s against under 0.1 s). The phones answer them from their
    own studies.
- **Everything holds, unless `-` denies or `or` alternates**: one flat level, no brackets. **A search asking
  nothing holds everything**, but a narrowing by blank text holds every row and by unreadable text (`!!!`)
  nothing (`Narrowed`).
- A number is read to the precision typed (`Term::Length` carries a `Grain`); ranges take `-` or `..` with
  either end open; a bare rate below `A_BARE_RATE_IS_IN_KILOHERTZ_BELOW` is kilohertz.
- `=` asks a whole name (`Reach::Whole`, via `words_of`; a genre list item by item); a phrase, a run.

### The index and ranking

- **`tracks_fts` holds the fold of a name and the query is folded with it**: title, artist (with the album's
  owner), album, genres, with lyrics apart in a fifth column that only `lyrics:` reaches (else *love* returns
  every song singing it). A catalog stamped otherwise is rescanned.
- **Lighting reads the name, not the index** (`Search::lit` over the display string, per drawn cell).
- **Relevance is weighed by where a word lands, never by `bm25`** (`relevance.rs`): `bm25` sank songs with
  lyrics and could not tell a whole word from a prefix. The match set is the `MATCH`'s; only order is ours,
  weighted by what the pane lists (`Leading`), ties by favourite, plays, album order.
- Only unnegated, unalternated plain words go into the ranked `MATCH`; others are looked up in the `WHERE`.
  A denial is `NOT coalesce(…, 0)`.
- **Words naming a title by an artist are read so, against the artists held** (`meant.rs`: *by* or a spaced
  dash), only where that search holds something; the reference's answer is weighed only where it bears the
  reading out.

### Spelling correction

- **A search matching nothing is answered in the catalog's own spelling, and only then is the catalog read**
  (`spelling.rs`). A suggestion is only ever a held word, within an edit budget by length, never replacing
  what the index would already find. Words are joined and split, and a phrase or run is weighed as a whole
  name first. Terms and denials are kept as typed.
- **The read is paid once** and kept until a name could have moved: temp triggers (`NAMES_MOVED_TRIGGERS`)
  and an `update_hook` step a per-column counter; `PRAGMA data_version` covers other processes (read with
  `try_lock`).
- **Which rows moved is journalled** (`renamed.rs`, `names_moved_since`), falling back to *everything* where
  another process wrote or the journal overflowed.

### Finding what is not held

- **A search reaches what the catalog lacks**: `unheld_matching` over `release_tracks.folded` by words
  asked by name; a term, denial, genre or lyric answers nothing there.
- **A song is placed on the album it was meant for** (`meant_release`: official before bootleg, album before
  single before compilation, then date).
- **`found_elsewhere` asks the reference** and leaves out recordings a file holds. **A recording the catalog
  only learnt is still offered**, else a wanted song left the search for good after a failed download. One
  take is offered per title and credit, the one a provider can deliver; songs are ranked before the cap, and
  an artist named whole fits as well as a title named whole. A found song carries every ISRC of takes as
  long as it.
- **A search is asked of a ranked list of sources** (`searching.rs`; `search-order`, default MusicBrainz
  alone, empty searching the library only). The first source that answers ends the walk; answers are never
  merged. A service's hits stay its own: no MusicBrainz id, so none is wanted by id or matched on a guess.
- **Albums and artists the words name** are found beside songs: `find_albums`, and the lookup's kept
  discographies offline; artists by name first, then by song credits, each once by id and folded name.
  Opening one stamps `found_elsewhere`, and **`ORPHANS` spares such rows**.
- **Songs of unheld releases are learnt in the lookup pass** (`learn_the_songs`), artist by artist, spread
  over `REFRESH_SPREAD` so a first pass does not all fall due at once, by one browse of the artist's pressings
  where that is cheaper (`BROWSED_FROM_GROUPS_DUE`). The pressing read is the commonest track count with the
  most ISRCs and lengths, since a song with neither cannot be searched by a provider. **Sleeves of those
  releases are kept in the same pass** (`cover_the_unheld`, `unheld_covers`). A failed or refused fetch
  records nothing, and an empty answer never blanks a held picture.
- **Wanting.** `want_album` and `want_found` land the release as enrichment does and want its rows; another
  release of the recording is tried where one has none of the song. The providers are asked from the `Found`
  while the release is read (`Library::foresee`, `providers.md`).

### Links

- **A song link is followed by ISRC; by title and artist only under the strict rule** (`linked.rs`).
  Upload titles are read as billed (`Artist - Song`, `- Topic`, VEVO), `VIDEO_QUALIFIERS` stripped, and a
  video may run past its song (`A_VIDEO_MAY_RUN_LONGER_THAN_ITS_SONG_BY`).
- **An album link is followed by identifier, never title** (MusicBrainz id, else barcode, which must name
  one group).
- **A playlist link** (Deezer, ListenBrainz, Spotify with `SpotifyLiked`, TIDAL, Apple Music, YouTube) is
  followed song by song and filled into the list of that name (`fill_playlist_named`). Only rows the list
  lacks are added.
- **An artist link elsewhere is followed by its page, never the name it shows** (`artist_at`, only where
  exactly one artist is filed under it).

## Playlists

### Rows and edits

- **A playlist is a list of cuts, not library rows** (`Cut` = location plus span; entries join tracks on
  both). Unscanned files are rows, and a file leaving leaves its rows named. Local files only.
- Positions stay dense; edits write only rows they move, parking rows at negative positions so the key never
  collides. Rows chosen apart are one edit (`remove_runs_from_playlist`, `gather_in_playlist`).
- **A name is one name however written** (`playlist::folded`: lowercase across alphabets, NFC), at most
  `MOST_PLAYLIST_NAME_CHARS` (an existing longer name stays).
- Every row edit checks existence and list-ness inside its transaction.
- **An edit by position names the rows it was drawn over** (`AsDrawn`, the `*_as_drawn` methods) and is
  refused as `PlaylistMovedSinceDrawn` once they moved, so a merge or another edit landing first never
  strikes the wrong row.

### Saved queries and list operations

- **A playlist is a list or a saved query** (`playlist_queries`: text, order, reading, cap), and
  `playlist_entries` answers both, so queue, pane, MPRIS and sheets see one kind. A query refuses row edits
  (`Error::NotAList`); `revise_query` rewrites it (`NotAQuery` for a list). No album or artist id is held, so
  saving with a selection cannot silently widen.
- **Counts of a query are measured once a minute and a catalog move** (`KeptMeasurements`,
  `MEASUREMENTS_KEPT_FOR`, since ages slide). Rows and listening have separate stamps
  (`track_rows_moved_triggers` over every column but `NEVER_LISTED` and `LISTENING`), so a counted play or a
  row seen again does not re-measure what cannot see it. A playlist's pictures are cached the same way.
- **A list is in hand or kept in an order** (`keep_playlist_in_order`): kept, appends re-sort and manual
  moves are refused (`KeptInOrder`).
- **What a search showed is what a drop removes; nothing empties a list in one gesture** (`remove_matching`
  takes a `&str`, and unreadable text matches nothing).
- `fold_doubles`, `tidy_playlist` (gone plus doubled, one step), `copy_playlist` (never moves; a query
  copied freezes into a list) and `duplicate_playlist` (the copy gets the first free *(copy)* name; pin and
  plays stay with the source).
- A search narrows a playlist and **shown is played**; whole-list actions ignore the narrowing.
- `playlist_pictures` picks covers by what rows reach first; listings take an order and a `Direction` (the
  bus opens ascending, as MPRIS defines it).
- **Which playlist is in play is the library's, kept by the queue it was loaded as** (a `QueueStamp` from
  `engine::stamp_of`): a row arriving or leaving takes the badge off, rows queued next and reordering do not.
  Not persisted.

### Links and profiles

- **A playlist remembers the link it came from** (`sourced.rs`, `playlist_sources`, no foreign key since
  undo rewrites the row under its id), imported once or `InStep`. A kept playlist never takes over a
  hand-made one of the same name. **Mirroring is one undo step**; `refresh_playlist` returns only found songs
  no want already names, so a timed refresh never revives a given-up want. Due every `KEPT_IN_STEP_EVERY`.
- **A Deezer profile is followed whole, or moved once** (`ProfileLink`; `spotify:account` is the same).
  In step, it **never revives a playlist the listener let go**, imports only what is new and forgets the
  link of one deleted there.

## Undo

**A followed copy of a shared playlist refuses every edit** but leaving (`Error::PlaylistReadOnly`,
`shared-playlists.md`).

- **A playlist edit is one undoable step: the playlist as it stood** (`undo.rs`). `undo::edited` wraps every
  mutator's transaction, keeping a step only if something moved. A step holds only the rows its `Reach`
  could have moved. A discarded playlist returns under its id. `played`, `plays` and `pinned` are not
  restored. The stack is per run, bounded by `STEPS_HELD` and `ROWS_HELD`.
- **A step is walked either way only over the playlist its edit left** (`Step::left_at`): any other writer
  since (CLI, MCP, sync, organise) gives `Error::PlaylistChanged` and the step is dropped. The next edit
  ends a redo.
- **A model's edit is offered to the window through the catalog** (`offer_edits_as_a_model`,
  `offered_steps`, `offered_step_rows`, `take_what_a_model_offered`): the window keeps those that still chain
  to the playlist's `modified`, as `Maker::AModel`. Whichever side walks a step first invalidates the other's.

## Sheets

- **A playlist leaves and arrives as M3U, PLS or XSPF; a sheet names files, not tracks** (`sheet.rs`).
  Reading picks by content, writing by extension; **a path naming no playlist format is refused**
  (`NoPlaylistFormatNamed`), so `notes.txt` is never overwritten.
- An export lands where a linked sheet points, keeping the link, through a noted, held, attribute-carrying
  stage.
- **Track facts are never believed**: titles and lengths (`#EXTINF:`, `TitleN`, `LengthN`) are written,
  never read.
- **Encoding**: BOM, else UTF-8, else the detected code page (`rust-style.md`), except where the name
  declares UTF-8.
- **Import reconciles by count**, so reading a sheet twice is a no-op while a file named twice is two rows.
- A row is written as a path only where it reads back as itself, else an escaped `file://` URI. Rows that do
  not resolve are settled against the catalog, then reconnected by trailing path components (at least two,
  ties left). Windows backslash rows and verbatim paths are handled (`forward_separated`, `path_text::beneath`).
- `LARGEST_PLAYLIST_FILE` bounds read and write.
- **A tidy drops only what is surely gone** (`gone_from`): not on an unmounted or remembered volume, an
  unmounted fstab entry or a mount point nothing stands at, and with its folder or an ancestor still holding
  something. A row notes its volume as added.
- **A cue row leaves as its file plus VLC start and stop times and returns as the cut.**
- **`xspf.rs` reads its own markup**, leniently on purpose (quoted `>`, `xml:base`, alternate locations) and
  writes strictly.

## The MPRIS seam

- **`resonate-mpris` reaches playlists through a seam (`Playlists`), never the library**; without a catalog
  the interface is not advertised at all. It advertises only the spec's orderings and refuses others.
  Count, active and changed are diffed against `playlists_revision`, asking every row so an add and remove in
  one poll are still announced.

### Explore

`explore_blueprints` plans daily discovery playlists from the local `ExploreProfile` and `Kinship`.
`ExploreCache` keeps searches per `(artist, SongCatalog)` in memory and in `explore_artists`/`explore_songs`
for `EXPLORE_CACHE_DAYS`, so a restart asks nothing; explicit refresh bypasses it. `curate` leaves out held
copies and spaces artists; `weave_mix` interleaves streamed offers into local mixes.

- **Whose algorithm picks** (`ExploreSources`): Resonate's own kinship by default, else the service asked for
  songs like the seed artists (`PlaysInPlace::recommended`). A service that picks and plays offers only its
  own; one that picks but does not play has its songs looked for on those that do. Where the service is away,
  unset or empty, Resonate picks, so the shelf is never empty. Each algorithm's picks are cached apart.
- `ExploreOffer::keeps` says whether the service may download, so no front end draws a useless Download.

### Covers found beyond the library

`found_covers` keeps what a reference answered for a found release (`keep_found_cover`), bounded in size,
count, budget and a month. A miss is not kept.

### Explore covers

`explore_covers` keeps Explore artwork for `EXPLORE_CACHE_DAYS` by catalog, scheme, cover id and size,
bounded in count and bytes; an oversize response is drawn without being kept.
