---
paths:
  - "crates/resonate-library/**/*.rs"
  - "crates/resonate-mpris/**/*.rs"
  - "crates/resonate-ui/src/views/playlists.rs"
  - "crates/resonate/src/playlists.rs"
---

# The catalog and its playlists

`resonate-library` is the local source's catalog only: walks directories, stores paths, returns
local `MediaLocation`s; nothing keyed by source. Another source brings its own catalog; its queue
rows read via `Player::media` like any unscanned row.

**`Library` is one type over many files** (`db/`): `mod.rs` holds the connection pool, the watches
and the schema's triggers, `statements.rs` the SQL every part shares (and its macros, so it is
declared first), `searched.rs` the search compiled to SQL, `ordered.rs` the orderings, `rows.rs` what
reads a row back, and each other file one `impl Library` of a subject (`tracks`, `listed`,
`playlists`, `syncing`, `vault`, `filing`, `following`, `wants`, `enriching`, `studied`, …), its tests
in `db/tests.rs`. A method another file calls is `pub(super)`.

**The integration tests are the one `suite` binary, a file a subject** under `crates/resonate-library/tests`
(`scanning.rs`, `grouping.rs`, `lists.rs`, `sheets.rs`, `cues.rs`, `lossless.rs`, `history.rs`, `undo.rs`,
`stored.rs`, `landing.rs`, `identify.rs`, `passes.rs`, `wants.rs`, `polls.rs`, `keeps.rs`, `organise.rs`,
`retag.rs`, `recompress.rs`, `vault.rs`, `links.rs`, `suggestions.rs`, `finding.rs`, `discography.rs`, `felt.rs`, beside `playlists.rs`,
`scanned.rs`, `search.rs`, `studies.rs` and `synced.rs`). A fixture two files need is written once under
`tests/support/` (`files.rs`, `identities.rs`, `albums.rs`, `fakes.rs`, `setups.rs`), `pub(crate)` through
`support`'s glob re-exports; a helper only one file uses stays beside its tests. A test is named by its
file's module (`keeps::…`), and a test that starts its own binary again asks its thread for its name (`this_test`).

## Schema and grouping

- **Schema = one `V1`, the baseline of 0.1.0, and a `MIGRATIONS` chain after it.** `V1` is the first
  release's schema as one SQL batch and is never edited, since a stamped catalog of a release would be
  stranded; a change appends a step to `MIGRATIONS` (`listens` naming the device and listen a remote
  listen came from is the first, `songs_received` the second, forgetting the read stamp of every learnt group whose songs carry no length the third, `retagged_sheets` the fourth, `offered_steps` the fifth, `track_studies.band_levels` the sixth, `release_credits` the seventh, an album whose release landed exactly before that table made due again by setting its `answered` to 1, so the next lookup lands its credit and the release is shared, the eighth: `a_release_landed_before_its_credit_was_kept_is_asked_again_and_one_with_its_credit_is_not`; `unheld_listens` keeping the listen's own id, `elsewhere` and origin the ninth; the `songs_received_go_with_their_file` trigger, dropping a path's `songs_received` rows once its last `tracks` row goes, the tenth: `sync.md`; `track_studies.band_peaks`, each band's own peak beside `band_levels`, the eleventh: `eq.md`; the `zone` column of the three resume tables and the `zones` table, the twelfth (below); clearing the 58-byte peaks of the layout that kept one moment, so they are measured again over moments, the thirteenth: `analysis.md`; `songs_deleted`, the recording keys of songs the listener deleted from the app, the fourteenth: `sync.md`; `playlist_shares`, flagging a playlist shared with other people by its id and creation: `shared-playlists.md`; `wrapped_years`, a finished year's review kept as it was heard: *Resonate Wrapped* below; `kept_songs`, the queue of what was pressed to keep from a service, with `tried` (when a failure last moved the row to the back, NULL for a row never tried, which goes first) and `tries` (failures that counted, reset by a press), and the `vault_objects_by_origin` and `object_deliveries_by_origin` indexes that find a delivery by its `taken_from`: `providers.md`'s *Keeping a song from a service*; `kept_songs.cover`, the picture its service showed; the `tracks_by_format` index; `kept_songs.picture_asked`, stamping a landed keep once asked for its picture; the `tracks_hidden` index; letting go of every album and artist a blank tag had named (`A_BLANK_TAG_NAMES_NO_ALBUM_OR_ARTIST`: the tracks' and albums' ids to them cleared and the settle owed, so the open's orphan sweep takes them); `versions_chosen`, the version a listener picked for a song: *A song keeps its versions beside it* below; `artists_fold_wanted`, the marker owing the artists' fold once more: below; `unheld_listens` rebuilt under an `AUTOINCREMENT` `id`, each row keeping its rowid, beside `unheld_credited`: *The count is the catalog's* below; `wants_by_offered`, `retagged_sheets_by_file` and `offered_step_rows_by_path`, the indexes on the paths a removal or a move looks up once a path; `replacements`, the lossy songs waiting for a lossless copy (`A_LOSSY_SONG_WAITS_TO_BE_REPLACED`): *Finding higher quality versions* below; `larger_covers_wanted`, the marker owing every album a cover under `A_SMALL_COVER_BELOW` one ask for a larger one (`SMALL_COVERS_ARE_ASKED_FOR_A_LARGER_ONE`): *A cover says where it came from* below; `replacements_looked_for`, what the services answered when asked for a lossless copy and where it was offered, beside `replacements_kept`, the keep downloading one for a song matched nowhere (`WHERE_A_LOSSLESS_COPY_WAS_LOOKED_FOR_IS_KEPT`): *Finding higher quality versions* below; `songs_deleted_everywhere`, the recordings of songs deleted from every device waiting for the sync to tell them (`A_SONG_DELETED_EVERYWHERE_WAITS_TO_BE_TOLD`): *Deleting* below; `track_studies_by_studied` and `lyrics_kept_by_taken`, the order a sync look reads answers in (`ANSWERS_ARE_READ_IN_THE_ORDER_THEY_WERE_TAKEN`): `sync.md`; `discography_songs` rebuilt under an `id INTEGER PRIMARY KEY` beside `discography_songs_fts` and its triggers (`A_KEPT_SONG_IS_LOOKED_UP_BY_A_PIECE_OF_A_WORD`): *A piece of a word* below; `lyric_keys_let_go` and its triggers, seeded with every lyric key no track held (`A_LYRIC_LET_GO_IS_SWEPT_BY_ITS_KEY`): *A lyric fetched once is kept* below; `versions_held` and `versions_kept`, the versions a song keeps beside it and the downloads that will be (`A_SONG_KEEPS_ITS_VERSIONS_BESIDE_IT`): *A song keeps its versions beside it* below; `unsettled_arrivals`, the rows a scan wrote that no completed pass has yet weighed as a move's arrival (`AN_ARRIVAL_WAITS_FOR_ITS_MOVE_TO_BE_WEIGHED`, empty on a catalog it carries forward): *Moved files are followed* below; `removals_pending` and `removal_marks`, a listener's removal under way and the marks it made (`A_REMOVAL_UNDER_WAY_IS_KEPT_UNTIL_SETTLED`): *Deleting* below; `albums_by_answered`, the order a sync look reads releases in (`RELEASES_ARE_READ_IN_THE_ORDER_THEY_WERE_ANSWERED`): `sync.md`; every `named:` recording key `songs_received`, `songs_deleted` and `removal_marks` hold refolded to the words of its names through the `refolded_key` function `lay_out` registers before the steps, one row kept where two now share a key (the latest receipt, the latest deletion; for a path's marks, made anew only where each merged mark was, and a key left made anew by one path alone), `RECORDINGS_ARE_KEYED_BY_THE_WORDS_OF_THEIR_NAMES`: `sync.md`'s *A song's names key it by their words*, `keys_kept_under_the_earlier_fold_are_refolded_and_one_song_keeps_one_row`; the `tracks_by_file_size` index on `(file_size DESC, path)`, the order `largest_files` reads (`FILES_ARE_LISTED_LARGEST_FIRST_OFF_AN_INDEX`: *Files by size* below, `a_catalog_from_before_files_were_listed_by_size_keeps_its_rows_and_gains_the_index`); `measured_peaks`, the true peak the engine measured of a row nobody studied while it played, forgotten by the `measured_peaks_forget_a_changed_file` trigger when its file moves (`A_PEAK_MEASURED_IN_PLAYING_IS_KEPT`: `audio.md`'s *A track nobody studied is measured*, `a_peak_measured_in_playing_is_kept_for_the_row_and_forgotten_once_its_file_changes`); the `speed` and `pitch` columns of `zones` (`A_ZONE_KEEPS_ITS_SPEED`: *Transport state* below, `audio.md`'s *A zone plays at a speed*); `track_studies`' `felt_under`, `tempo`, `musical_key`, `key_confidence` and `energy`, a study's tempo, key and energy, every row kept before them left unfelt so it is measured alone (`A_STUDY_KEEPS_THE_FEEL_OF_THE_MUSIC`: `analysis.md`'s *Tempo, key and energy*, `a_study_kept_before_the_feel_was_measured_keeps_its_figures_and_reads_as_unfelt`); `new_releases_asked`, when each held artist was last asked what it had released, and `new_releases`, the release groups found new and whether each was told, offered or dismissed (`NEW_RELEASES_ARE_LOOKED_FOR`: *New releases* below, `a_catalog_from_before_new_releases_were_looked_for_keeps_its_artists_and_asks_each_afresh`); `bookmarks`, a place kept in a song, under its row's id (`A_PLACE_IN_A_SONG_IS_KEPT`: *Bookmarks* below, `a_catalog_from_before_places_were_kept_keeps_its_rows_and_gains_bookmarks_that_go_with_them`); the `sing_along` column of `zones` (`A_ZONE_KEEPS_ITS_SING_ALONG`: *Transport state* below, `audio.md`'s *A zone sings along*); `track_studies.measured_alone`, when a study's bands or feel were last measured alone, every row carried forward with none, and `track_studies_by_learnt` on `(studied_under, coalesce(measured_alone, studied))` in place of `track_studies_by_studied` (`A_STUDY_KEEPS_WHEN_IT_WAS_MEASURED_ALONE`: `sync.md`'s *A part measured alone is told again*, `a_study_kept_before_what_is_measured_alone_was_stamped_is_read_in_the_order_it_was_studied`); the `tracks_by_plays_then_album` index, the order *Nearest in key and tempo* reads with no seed (`TRACKS_ARE_READ_MOST_PLAYED_THEN_IN_ALBUM_ORDER_OFF_AN_INDEX`: *An order seeded by the query* below, `a_catalog_from_before_the_most_played_were_read_off_an_index_keeps_its_rows_and_gains_it`); the `track_studies_by_feel` index on `(track_id, musical_key, tempo, energy)`, which a `key:`, `bpm:` or `energy:` term and a seeded *Nearest in key and tempo* read in place of each study's row (`STUDIES_ARE_NARROWED_BY_THEIR_FEEL_OFF_AN_INDEX`: *What a study measured is searched* below, `a_catalog_from_before_the_feel_was_read_off_an_index_keeps_its_studies`); `tracks.album_filed`, the name of a track's album as the Albums pane files it, backfilled for every track and kept by three triggers, with the `tracks_by_album_name` index `SortOrder::Album` reads off (`TRACKS_ARE_READ_IN_THE_ORDER_OF_THEIR_ALBUMS_NAMES_OFF_AN_INDEX`: *Every pane order is read off an index* below, `a_catalog_from_before_tracks_were_filed_by_their_albums_keeps_its_rows_and_gains_the_column`); `collaborations`, the artist rows whose names credit several artists, with the settle owed so a catalog is credited again on its first open (`A_COLLABORATION_IS_CREDITED_TO_ITS_ARTISTS`: *A collaboration is listed under every artist it credits* below); `kept_songs.artists` and `explore_songs.artists`, renamed from `artist` to hold each artist a service named apart, so a row kept before reads as its one artist (`A_KEPT_SONG_NAMES_EACH_ARTIST_APART`: `providers.md`'s *Keeping a song from a service*, `a_song_kept_before_each_artist_was_named_apart_reads_as_its_one_artist`); `album_covers` and `artist_portraits`, each cover's and portrait's bytes and format moved out of `albums` and `artists` under the row's id, the four columns dropped and the print's triggers laid on `album_covers` (`A_PICTURE_IS_KEPT_APART_FROM_THE_ROW_IT_PICTURES`: *A picture is kept apart from the row it pictures* below, `a_catalog_from_before_pictures_were_kept_apart_keeps_every_cover_portrait_and_print`); the steps between are in the chain; `tracks.composer` with the `tracks_by_composer` index, taking the composer each vaulted row kept in `kept_tags` and leaving every row to be probed again (`TRACKS_KEEP_THEIR_COMPOSER`: *The search grammar* below, `a_catalog_from_before_composers_takes_the_ones_it_kept_and_reads_its_files_again`), the latest). `PRAGMA user_version` is a hash, not a count: `STAMPS[0]` is
  `fingerprint_of(V1)` (the stamp 0.1.0 wrote) and `STAMPS[n + 1]` hashes `STAMPS[n]` over step `n`'s
  text, in a `const fn`; `SCHEMA_FINGERPRINT` is the last. `lay_out`: `UNSTAMPED` applies the
  single-pass `FRESH` (`schema_fresh.sql`) when `FRESH_FOR_FINGERPRINT` matches
  `SCHEMA_FINGERPRINT`, falling back to `V1` and every step otherwise (verified equivalent by
  `the_fresh_schema_matches_v1_migrated_through_every_step`); this build's stamp opens; a stamp that is an earlier `STAMPS` entry runs the steps after
  it; any other stamp (a later build's, an edited schema's) is `Error::SchemaMismatch`, the one case
  where the catalog is deleted and rescanned. All of it in one `IMMEDIATE` transaction, the stamp read
  inside it (a second process waits, then reads the stamp left). The stamp stays a hash (a counted
  version cannot tell same-count builds apart). `STAMPS_RELEASED` (`schema_released_tests.rs`) is
  every stamp a release wrote, as a literal, so an edit to `V1` or a released step fails
  `every_stamp_a_release_shipped_is_hashed_as_it_shipped` instead of wiping a listener's catalog on
  upgrade (`release.md`). A failed upgrade of a populated file catalog leaves its schema, rows and
  stamp as they were and a retry completes it
  (`a_failed_upgrade_of_a_populated_catalog_on_disk_leaves_it_as_it_was_and_a_retry_completes_it`).
  (`a_catalog_laid_out_at_the_first_release_is_carried_forward_not_refused`,
  `every_step_of_the_chain_stamps_a_catalog_differently`,
  `a_catalog_another_schema_wrote_is_refused_rather_than_read`,
  `a_schema_that_has_changed_is_a_fingerprint_that_has_changed`)
- **A changed probe is carried forward by marking rows.** Once a release exists, a migration step
  sets `tracks.probe_again` on rows the new probe bills differently. An incremental scan treats a
  marked row as changed despite unmoved size/mtime; upsert clears the mark; vault links and lookup
  results stay. Never a whole-catalog rescan.
- **A scan keeps what its open had to walk, so playback need not.** `tracks.walked` is the text of
  `resonate_codec::Walked` (the VBR MP3 frame count, the Matroska cluster tally), written by every
  upsert from `MediaInfo::walked` (each cut of a file carries its file's); `Hinted::walked` answers
  it by path with the row's `file_size` and `modified`, which the codec weighs against the source's own
  length and the file's live modification stamp before believing it (`audio.md`), so a tag write that
  moves the size, the stamp and the row together keeps the count and a file rewritten behind the
  catalog's back, to the same length too, is walked again
  (`a_scan_keeps_the_frames_it_walked_and_the_catalog_hands_them_to_playback`).
- **Transport state = three tables, each moving at its own rate, each keyed by zone.** `resume`: one
  row per zone (queue's row, frame, shuffled, `repeat`, taken, `next_first`/`next_last`). `resume_rows`: one
  row per zone and *loaded*-order position. `resume_order`: one per zone and *playing*-order
  position. `zones`: one row per zone the window holds (`KeptZone`: number, name, and for every zone
  but the first its device's `node.name`, volume, speed and sing-along, `speed` in hundredths, `pitch` 0 kept
  or 1 tape and `sing_along` 0 or 1, each NULL for a zone kept before it had one; the first zone's are the `sink`, `volume`,
  `speed`, `speed-pitch` and `sing-along` keys). The `A_ZONE_KEEPS_ITS_SPEED` step adds the two speed columns, checked
  to the range (`a_catalog_from_before_zones_kept_their_speed_keeps_its_zones_at_their_own_speed`), and
  `A_ZONE_KEEPS_ITS_SING_ALONG` the third, a zone kept before it reading as not singing along
  (`a_catalog_from_before_zones_kept_their_sing_along_keeps_its_zones_singing_as_they_were`). The `A_ZONE_KEEPS_ITS_OWN_QUEUE` step rebuilt the three tables with a `zone` column, the
  rows kept before carried over as zone 1. `keep_resumption`, `keep_order`, `keep_place` and
  `resumption_of` take the `ZoneId`; `resumption` is zone 1's (the handoff's, `sync.md`);
  `keep_zone` upserts a zone's row, `forget_zone` drops it with its queue, `forget_resumption`
  drops every zone (`every_zone_keeps_its_own_name_device_volume_and_queue_and_comes_back_as_it_was_left`).
  The `A_QUEUE_KEEPS_ITS_REPEAT` step adds `resume.repeat`, `RepeatMode::code` (0 off, 1 the track, 2
  the queue), NULL for a queue kept before it, which leaves the repeat as it opens
  (`a_catalog_from_before_queues_kept_their_repeat_names_none_and_holds_one_afterwards`).
  A file moved rewrites `resume_rows` in every zone. `Keeping` (`resonate-engine`
  `kept.rs`) picks the write: unchanged queue = one upsert of the place; reorder/reshuffle =
  `resume_order` only; only rows arriving/leaving rewrite `resume_rows`. `keep_place` writes row and
  frame only, so a place written seconds into a track cannot lose the order; `keep_order` writes
  order, place, shuffle, repeat, next span together. Rows carry `MediaLocation::to_uri`, so a song played
  in place is kept by its URI beside the held rows and resumed through `Sources`, `held` none
  (`a_saved_queue_keeps_a_song_played_in_place_by_its_uri_beside_a_held_one`);
  `span_start`/`span_frames` follow `store::span`, so a cue row resumes as its cut.  A URI no longer
  naming a location drops that row alone (`resumed::Kept` renumbers over the rest; playing row
  dropped = resume at the next row's start in play order, and where it was the last, at the start
  of the row before it, `at` zero either way; no openable row = `None`;
  `a_selected_last_row_that_will_not_open_resumes_the_row_before_it_from_its_start`). Each resumed
  row's `held` is the catalog row of its own path and cut, none for a song played in place or a
  row the catalog no longer holds, the location and span kept all the same
  (`each_restored_queue_row_names_the_catalog_row_of_its_own_cut_and_a_pruned_one_names_none`). `keep_resumption` replaces
  all three in one transaction; `resumption` reads them in one read transaction.
- **A favourite is when, not whether.** `tracks.favourite`, `albums.favourite`, `artists.favourite`
  are nullable nanosecond stamps, so the marking column also orders by when marked.
  `Library::favour` takes one `Favoured` and answers whether the value moved: favouring a favourite
  keeps its stamp and answers false, as does an unknown id. `SortOrder::Favourited` needs
  `tracks_by_favourite` declared `favourite DESC, title_filed COLLATE NOCASE`, exactly as its `ORDER
  BY` reads; album and artist orders need no index.
- **A genre is the track's and its artist's at once, in one column.** `tracks.genre` is the scan's
  `TagSet::genre`; the fourth `tracks_fts` column is it folded through `folded_letters`, joined with
  the artist's `artist_genres` names. `land_artist` writes `artist_genres` long after the scan, so
  `store::reindex_the_tracks_of` runs beside it; `artist_genres` is in `NAMES_MOVED_TRIGGERS` and
  `NAMED_TABLES`, else a landed genre leaves vocabulary and suggestions stale.
- **A pinned playlist leads every order; `undo.rs` is where that is easy to lose.**
  `playlists.pinned` is a nullable stamp; `order_by` prefixes `PINNED_FIRST` onto every
  `PlaylistOrder`. Undo re-creates the whole row from `Held`, so a `playlists` column missed in
  `COLUMNS`, `read`, `Held`, `held_in`, `rewritten` is silently dropped the first time an edit is
  walked back. A pin is no edit: `rewritten` reads it off the live row via `unedited_in`.
  (`a_pin_made_after_an_edit_survives_walking_the_edit_back`)
- **Listening: reads over `listens`, `passes`, `unheld_listens`.** `listens.heard` = nanoseconds
  actually heard; `passes` (`Library::passed`) = time on visits that never earned a play.
  `statistics` and `listening_by_day` add `passes` time and `unheld_listens` to `listens`; tracks,
  albums, artists heard and the most-heard lists read `listens` alone. All are bounded by
  `listens.at >= ?`. **A day is the listener's, not Greenwich's.** `listening_by_day` groups stamps
  by quarter hour in SQL (every offset and transition is whole quarters) and folds each into the day
  `resonate_core::Calendar::local` says (jiff's system zone, from `TZ` or `/etc/localtime`, which
  jiff reads again after five minutes; UTC if unreadable); `Day::at` = the calendar's midnight (23
  or 25 hour days; `Calendar::midnight_of`). **A phone names its zone, never only its offset**:
  `Calendar::named` reads an IANA identifier from the system database (on Android first the
  `com.android.tzdata` module's `etc/tz/tzdata`, under `ANDROID_TZDATA_ROOT`, since jiff looks only
  at the older `/system` and `/data` copies, which mainline updates no longer touch), else from the
  copy of the database the phones bundle (`tzdb-bundle-always`): iOS's sandbox is not known to let
  the zoneinfo folder be listed, and a stale bundled rule is better than a day cut at one offset all
  year. The phones' `listening_detail` folds quarter hours into days the same way
  (`catalog_extras::by_day`); a name neither database holds falls back to the offset the phone
  passes beside it (`the_listeners_calendar`), so the screen still draws, cut as it was before
  (`a_winter_first_of_the_month_counts_in_its_month_while_the_phone_keeps_summer_time`).
- **Resonate Wrapped is a pure value drawn three times.** `resonate_core::wrapped` holds `YearReview` and `YearReview::slides`, so the window, `resonate wrapped` and both phones say the same figures in the same words and draw only what a `Slide` carries (eyebrow, headline, detail, rows, bars). `Library::year_review` (`wrapped.rs`) and the phones' own (`resonate-mobile`'s `wrapped.rs`) fill it over `[from, to)` from `Calendar::year_bounds`, the listener's own midnights, which refuses a year outside `FIRST_YEAR_HELD..=LAST_YEAR_HELD` (what a `Timestamp` holds; on Windows the first is 1601, where a `SystemTime` begins) and a year whose midnights no `SystemTime` holds as `YearNotHeld`; `year_worth_showing` leaves out a year ahead of today. **Time heard counts everything** (listens, passes, unheld listens; on a phone every row of `listens`, counted or not); **plays, rankings and the share of the sound read what still has a row**, since a pass has no track and an unheld listen only a path, and the slide says so. **A slide with nothing to say is left out**, and a year with nothing in it is one slide saying so. **`songs_new` is `None` unless history reaches before the year and was kept whole**: a shorter `history-kept`, or a history that began this year, would read every song as new, so `songs_added` (`tracks.added`, `documents.added`) stands in. Copies of one song count once on the desktop (`coalesce(alternative_of, id)`); collaborators are not split, as the Statistics pane does not. High resolution is lossless above CD by rate or depth, as `is:hires` reads it; a phone's `bits` is another reading of the depth than the desktop's `SampleFormat`, so the two may differ slightly. **A year that is over is frozen the first time it is shown** (the desktop's `wrapped_years`, the phones' step of the same name; `year` primary, `frozen` the moment, `review` the bytes of `YearReview::frozen`, a versioned layout of `resonate_core::wrapped` that `YearReview::unfrozen` reads back or refuses as a typed `Unfrozen`): a year before the listener's current one in `Calendar` that holds something is kept by `year_review`, and every later ask for it answers the kept review, so a deleted song, an aged history or a retitled track no longer moves a past year's rankings. A year still running is read afresh every time and a year with nothing in it is never kept. **`Library::age_the_history` keeps every finished year not yet kept before it forgets a listen**, so a shorter `history-kept` costs the present and not the past. `years_heard` lists a kept year though its listens are gone. A kept year of a layout a later build wrote is shown afresh from what history holds and left as it stands; a damaged one is read afresh and kept again. Nothing syncs a kept year: each device keeps its own (`a_year_over_is_frozen_when_first_shown_and_later_listening_or_forgetting_leaves_it_as_it_was`, `ageing_the_history_freezes_the_years_over_first_so_forgetting_listens_does_not_shrink_them`, `a_year_kept_by_a_later_build_is_shown_afresh_and_left_and_a_damaged_one_is_kept_again`, `a_catalog_of_before_years_were_kept_keeps_what_it_held_and_gains_an_empty_table`). `year_worth_showing` opens last year until December and this year from then on (`a_year_counts_what_was_heard_inside_it_and_nothing_either_side`, `new_songs_are_counted_only_where_history_reaches_before_the_year_and_was_kept_whole`).
- **History is kept as long as the listener says, never past what a service was told, and a service
  signed out of holds nothing back.** Only an explicit sign-out asks `Library::stop_telling` for
  its service: `lastfm --forget` (`lastfm::sign_out`) and the settings pane clearing the
  ListenBrainz token or the Last.fm session (the binary's `settings::File`, given the window's
  catalog by `signing_out_in`, reads each change through `signs_out_of`); its `submissions` and
  `earlier_submissions` rows go (read first, so a reader-only process writes nothing). A run whose
  settings merely hold no account, such as one given `--config` naming another file against the
  shared catalog, leaves every mark, so the window's unsent listens are still told
  (`a_run_whose_settings_hold_no_account_leaves_the_marks_another_run_submits_by`,
  `a_token_cleared_in_the_pane_lets_go_of_its_service_mark_and_a_new_one_keeps_it`,
  `signing_out_of_lastfm_lets_go_of_its_mark_and_leaves_listenbrainzs`). `HistoryKept`
  = `Forever` (default) or days. `Library::age_the_history` deletes `listens`, `unheld_listens`,
  `passes`, `playlist_plays` strictly older than now less the span (`forgotten_before`; a row stamped
  at the cutoff itself stays), a listen only at or behind the lowest `submissions` and
  `earlier_submissions` mark, so the slower service holds the rows it was yet to be told of; an
  unheld listen, a pass and a playlist play age by time alone
  (`a_listen_is_forgotten_only_before_the_cutoff_and_only_once_the_slower_service_was_told`,
  `an_unheld_listen_or_a_pass_is_forgotten_by_age_whatever_a_service_was_told`). `tracks.plays`/`played` are separate counters and stay. The binary ages
  in `open_library_with`; the settings pane arms a shorter span on the first press
  (`Armed::AgeTheHistory`, lowered by `disarm`) and keeps it on the second; a longer span or
  *Forever* is kept at once.
- **The history taken out and brought in** (`traded.rs`). `Library::history_from(HistoryFrom, most)`
  reads `listens` in id order and then `unheld_listens`, a page at a time, each a `HeardOnce`: when it
  began, time heard, `elsewhere`, the `Billed` names a held row carries and its location as a URI (a
  row's path and span, or an unheld listen's path or the URI a song played in place was kept under);
  `HistoryRead::next` names where the next page begins, none once both are read. **An export reads
  one snapshot**: `KeptListens::history_pages` hands back `HistoryPages`, and `Library`'s
  (`PinnedHistory`) holds one checked-out reader inside a read transaction across every page, so a
  scan crediting a retained listen or a removal moving a held one to `unheld_listens` between pages
  neither drops nor repeats a listen; a catalog with no such seam answers `Unpinned`, page by page
  (the phones' pin a reader of their own, `mobile.md`). `Library::bring_in`
  lands a page a service read (`HeardElsewhere`: a moment and a `Recording`) in one write: each is
  resolved strictly as a remote listen is (`synced::resolved`), and a song held is credited as an
  `elsewhere` listen with the service's name as `origin_device` and the unix second as `origin_id`.
  A second already taken is this listen's (`held_already`) where its holder is the same track, a
  track naming the same song (`stands_for_the_same_listen`, a heard recording with no album matching
  any), or a listen whose track has gone to `unheld_listens`, so a song that resolves to another copy
  is not credited again. Only a holder naming another song leads to an id derived from the second and
  the heard recording's key (FNV-1a, `origin_of_two_in_one_second`, with the sign bit set, which no
  unix second has; the phones derive the same one), so two songs reported in one second are both
  credited
  (`two_songs_a_service_reports_in_the_same_second_are_both_credited_and_a_repeat_import_adds_none`,
  `a_listen_brought_in_again_after_its_song_moved_to_another_copy_is_not_counted_again`,
  `a_listen_brought_in_again_after_the_copy_it_was_credited_to_was_removed_is_not_counted_again`),
  so bringing the same history in again counts nothing twice and no service is told it back. **A
  listen already held at that moment is not counted** (`SAME_LISTEN_WITHIN`, 2 s, of any listen of
  the track's `began`): what this player scrobbled itself comes back from the service and is
  `held_already`. Its length is the recording's, else the track's. **A listen of a song not held is
  counted, not kept** (`BroughtIn::unmatched`): an `unheld_listens` row needs a path and the service
  names none, so it is brought in by a later import once the song is held. `History` is the seam a
  service fills (`resonate-online`'s `ListenBrainzHistory` and `LastfmHistory`, `online.md`), paged
  by an opaque `u64` it hands back. **`KeptListens` is the seam a catalog fills** (`kept_listens.rs`):
  `history_from` and `bring_in`, which `Library` and the phones' document catalog both answer
  (`mobile.md`), so `history_lines` (each listen one `line_of`, `LISTENS_READ_AT_ONCE` a page),
  `bring_in_lines` (a file's bytes, as `LINES_READ_AS`), `bring_in_file` (the same read from a path
  a line at a time, so a file of any size holds at most a page of listens:
  `a_file_read_as_it_is_brought_in_holds_no_more_than_a_page_of_listens_at_once`; both check every
  line before landing any, `a_file_with_a_bad_line_past_the_first_page_brings_nothing_in`), `bring_in_stream` (the same over one `BufRead + Seek` that is rewound instead of reopened, for the phones' descriptor, an unreadable stream `Error::Unread`: `a_stream_brought_in_holds_no_more_than_a_page_of_listens_at_once`) and `bring_in_history` (a service's pages until it
  names no next page or the same one again) are written once for the binary and the phones
  (`listens_brought_in_from_a_service_land_once_on_the_songs_held_and_one_already_heard_here_is_not_counted_again`,
  `the_history_is_read_out_whole_the_songs_held_named_and_the_ones_not_held_by_where_they_were`).
  **A file of ListenBrainz JSON lines is written by `line_of` and read by `heard_in_lines`** (`listen_lines.rs`, over
  the crate's own small `json.rs`, since the library links no `serde_json`; `resonate-online`'s
  reader of the service's page cannot be reached without `online`): one listen a line, as
  `history --export` writes and ListenBrainz exports (`listened_at`, `track_metadata`'s names,
  `additional_info`'s or `mbid_mapping`'s `recording_mbid`, `additional_info`'s `duration_ms`),
  into the `HeardElsewhere` the service import builds, a listen naming no song or no artist
  passed over as the service's are. Blank lines and a leading byte-order mark are passed over; a
  line that is not UTF-8, not JSON, not an object, without a whole `listened_at` the clock can hold or without a
  `track_metadata` object is `Error::ListenLine { line, fault }` and the whole file is refused
  (`a_bad_line_is_refused_with_its_number_whatever_the_fault`), the fuzz target `listens` holding
  that it never panics and that a refusal names a line the input has.
- **A service's told-ness is a mark in the history.** `submissions`: per `ListeningService`, id of
  the last `listens` row told. `Library::submit_listens` (`scrobble.rs`) reads listens past the mark
  in id order, `SUBMITTED_AT_ONCE` (100) a batch, each at `listens.began`, joined for the names and
  MusicBrainz ids a `Scrobble` carries, hands them to the `Scrobbler` (library-owned seam;
  `resonate-online`'s `ListenBrainz` fills it) in pieces of at most `Scrobbler::at_once` (default
  `SUBMITTED_AT_ONCE`; Last.fm answers 50) and moves the mark past each piece in a `max`, so a
  later piece failing never retells an earlier one
  (`a_batch_a_service_takes_in_pieces_is_marked_a_piece_at_a_time`).
  `listens.id` is `AUTOINCREMENT` seeded at the greater of its newest id and every mark, so an
  aged-away id is never reissued below a mark. No title or artist = `Submitted::unnamed`, passed
  over. A batch refused as malformed (`Refused`, 400) is retold a listen at a time; a listen refused
  alone = `Submitted::refused`, passed over; any other failure moves the mark only past what was
  told and answers the error. A service with no row yet is marked at the last listen held and told
  nothing (`Submitted::started`). **Asked, it does**: `Library::tell_earlier_listens` notes an
  `earlier_submissions` row (`through` 0, `until` the service's first mark) and every
  `submit_listens` after its own pass tells listens in `(through, until]`, counted in
  `Submitted::earlier`; aging holds back every listen past the lower of both marks. Counting a play
  writes nothing here, so whichever run submits next tells it. `Library::billed_as` = the same names
  for one row, what `playing_now` is told. **One process tells a service at a time**:
  `submit_listens` holds an exclusive `File::try_lock` on `<catalog>.submit-<service>`
  (`submitting_alone`, beside the walk's and the passes' locks, released as the process ends
  however it ends) from reading the mark to moving it past the last piece told; held elsewhere it
  answers `Error::AlreadySubmitting` at once and tells nothing, so the window and `resonate play`
  on one catalog never tell a listen twice
  (`two_processes_submitting_from_one_catalog_tell_each_listen_once`); a catalog in memory takes
  no lock. The binary's `submitting.rs` is the asking
  thread (`online.md`).
- **A suggestion is a named saved query, so it costs almost nothing.** `suggest.rs` answers
  `Suggestion { name, reason, query, rows, length, pictured_by }`; the query is written through
  `Display for Search`, so suggestion and search-box parse cannot drift. Its name, `Reason::says`
  and `Kind::name` are said through `words/en/suggest.ftl` (a decade by the `the-decade` and
  `decade-named` selectors on the year, so a name is the language's own, never a capital put on a
  phrase); a name saved as a playlist keeps the language it was saved in. A genre/artist with no
  letter or digit or containing `"` is not offered. Saving = `Library::save_query`; nothing persists
  until saved; nothing offered below `ENOUGH_TO_OFFER` rows (`ENOUGH_OF_ONE_ARTIST` for a list of one
  artist or a few); `names_a_decade` drops a genre that is only a decade. `Library::suggestions`
  answers an `Arc<[Suggestion]>` kept beside the search vocabulary under a counter the `update_hook`
  steps for any write in `tracks`, `albums`, `artists`, `artist_genres` (plays and favourites count
  too) and under the local day; another process's writes drop both via the data version.
  - **Lists read from listening are still saved queries, so they need nothing the grammar cannot
    say.** *On repeat* (`plays:>=3@1mo`), *Forgotten favourites*, *Old flames*, *Second chances*,
    *Starred, never played*, *Fresh arrivals*, an artist's *deep cuts*, *Discover* (an artist with
    no plays), *Back to* (an artist played often, quiet for half a year), *Unheard* a genre played
    most. Shelves: `Kind::ForYou`, `Rediscover`, then the rest (`Reason::kind`).
  - **More like an artist is a local reading of genres, no network.** `kindred_to` scores every other
    artist by the genres it shares with the seed, a rarer genre weighing more (`1 / ln(2 + holders)`),
    passes over the artists heard lately and asks for the best `KINDRED_ARTISTS_AT_MOST` in one `or`.
    Each artist's genres are a sorted set, so every score is summed in one order and artists sharing
    the same genres tie exactly and are taken by name; a hashed set summed them apart by a last bit,
    and the list and its id changed between two reads of one catalog.
  - **Variety is a turn, not chance.** `taken_in_turn` starts a list at `today % len`, so the genres
    and artists past those always offered, the genre-of-a-decade cards, the seeds of *More like*
    and *deep cuts*, and *Discover* and *Back to* change daily yet read the same all day and in tests.
    A card opened as its turn ends goes back to the shelves, as one the catalog stops offering does.
  - **A list from listening gives way to one holding the same rows** (`Standing::GivesWayToTheSameRows`,
    weighed by count and total length): a small catalog is not offered one set of songs under five
    names, and the plain decade, genre, artist and shape cards, measured first, always stand.
  - **What no play can move is kept apart.** `Filing` (the decades, ranked genres, genres of each
    decade and each artist's genres) is `Inner::filing`, kept under `names_stamp`, so a counted play
    reads only `the_artists_as_heard`, one scan answering the most played, the never played and
    those left behind, and measures the lists. On 300 000 synthetic tracks: about 6 s to read whole,
    about 4 s after a play, on the background executor; a catalog of hundreds of songs, 30 ms.
  - **What a study measured makes three lists.** *In tune with* a song heard lately: the songs with
    a key heard most within `OF_LATE` (`songs_felt_lately`, at most `SONGS_FELT_OF_LATE_AT_MOST`,
    each a `FeltSong`), `IN_TUNE_IN_TURN` of them taken in turn, each asking `key:~8A bpm:~124`
    (its key and the keys beside it, a tempo beside its own; the key alone where no tempo was
    heard), in `SortOrder::InTune`, so the list puts the song's own key first, then the keys a step
    round the wheel, then the nearest tempo (*An order seeded by the query*, below). *Calm* (`energy:<=4`, `CALM_AT_MOST`) and *Lively*
    (`energy:>=7`, `LIVELY_AT_LEAST`) stand among the sounds. A study landing writes only
    `track_studies`, which the `update_hook` does not count, so these follow a study at the next
    change it counts (a scan, a play, a favourite) or the next day
    (`a_song_felt_lately_is_mixed_from_in_turn_by_its_key_and_its_tempo_where_it_has_one`,
    `a_song_played_lately_offers_its_harmonic_neighbours_and_a_mood_offers_its_songs`, which also
    holds the list's order).
  - **Every list is made once and offered by whoever holds the catalog.** `lists_to_offer` (the
    decades, ranked genres, artist mixes, the shape of the catalog, the genres of a decade, the lists
    read from listening, the songs in tune with one heard lately and the sounds, in that order, since `GivesWayToTheSameRows` lets the
    earlier stand) and `worth_offering` (the `enough` floor and the `GivesWayToTheSameRows` rule,
    generic over how a query is weighed) are public and take plain readings, not a connection: a
    `Filing` (`Filing::of`, from the albums' years with their song counts, the genres with theirs,
    the genres of each year and a `Kinship`: artists filed with their genres), the `FeltSong`s
    (the phones read theirs from their own studies, `FeltSong::kept` making one of a title, a key
    code and a tempo on both sides), `ArtistHeard`s
    (`artists_as_heard` sorts them), the artists heard lately (`artists_heard_lately`) and the genres
    played most (`genres_ranked_by`). The desktop fills them from SQL (`Filing::read`,
    `what_you_play`); the phones' document catalog fills them from its search index
    (`mobile.md`'s *Made for you*), so a list means the same on all three and the turn
    (`taken_in_turn` over `today`) is one arithmetic. `Reason::accents` is the accent pair a card wears
    (the desktop's pane and the phones' `named_accents` agree because it is one table).
  `length` is an aggregate with no `ORDER BY` wherever the query has no limit/offset.
  `pictured_by` = `db::pictured_by`: albums holding a picture the search's rows fall on, most rows
  first, up to `PICTURED_BY_AT_MOST` (4), skipping an album whose picture another already stood for,
  then one that merely *looks like* one standing. `store::the_picture_of!` = `coalesce(cover_key,
  cover_print)`, where `albums.cover_print` (length + hex of the first 256 bytes, kept by the
  `albums_print_their_cover_*` triggers on `album_covers`) means a sweep never reads the cover.
  `resonate_codec::Likeness`: cover averaged in linear light onto 8x8 cells; alike within
  `ALIKE_WITHIN_A_ROOT_MEAN_SQUARE_OF` (12 of 255); `likeness::of` keeps it in `likenesses` under
  the picture identity (`ORPHANS` removes rows no album's picture names; `update_hook` ignores the
  table).

(`every_suggestion_reads_back_through_the_grammar_it_was_written_in`)
- **`Library::habits` is what the Statistics pane says beyond the counts.** `Habits` holds a
  `resonate_core::wrapped::Rhythm` read `across` the window's quarter hours (hours, Monday-first
  weekdays, days heard, busiest day, longest run: the type Wrapped reads for one year), the top
  genres and `FormatShares` (`wrapped::genres`, `wrapped::formats`, asked to the end of time). As in
  Wrapped, time counts passes and unheld listens while genres and the sound read what still has a
  row. `Listened` carries `by`, `album` and `has_portrait` so a ranked row is drawn without a read per
  row.
- **A share is the link alone, one for three callers.** `Library::shareable` reads the track and its
  `release_track_links`, `album_links`; `Shared::written` is a pure function over them, so window,
  `resonate share` and others agree. **Song.link's own short page wherever the service has one**:
  `ShortForm::of` writes `https://song.link/<letter>/<id>` (song) or
  `https://album.link/<letter>/<id>`: `s` Spotify, `d` Deezer, `t` Tidal, `i` Apple Music, `y`
  YouTube and YouTube Music. A service with no short page or a URL with no readable id =
  `https://song.link/` + the service URL percent-encoded as one path segment (raw, the server
  collapses `//` and reads `?` as its own query). Candidates: `RELATIONS_SONG_LINK_TAKES` x
  `SERVICES_SONG_LINK_RESOLVES`; recording's links, then album's, each in declared service order.
  **Nothing song.link opens in the catalog: ask the reference where the track streams**:
  `Shared::streamed_where_asked` hands `Reference::streamed_at` a `StreamAsked`, puts the answer
  first; already-linked asks nothing; a failing reference = warning.  Failing all: the MusicBrainz
  recording; failing that, nothing to copy.
- **Every pane order is read off an index; planner knowledge is written after a scan.**
  `tracks_by_album` carries the trailing `title_filed COLLATE NOCASE`; `tracks_by_title`,
  `_artist_name`, `_album_name`, `_added`, `_duration`, `_format`, `_plays`, `_played`, `_favourite` serve the other
  `SortOrder`s (`SortOrder::HELD_BY_AN_INDEX`; `Relevance` needs none), each declared as its `ORDER
  BY` reads, collation and `DESC` included (SQLite walks an index backwards only where the whole
  order runs one way). **`SortOrder::Album`** (`sort` code 12, A to Z by default) reads the album's name the way the Albums pane files it (`coalesce(tagged_sort, release_title, title)`, case folded), then album id, disc, track and track id, off `tracks_by_album_name` over the stored `tracks.album_filed`, which the migration `TRACKS_ARE_READ_IN_THE_ORDER_OF_THEIR_ALBUMS_NAMES_OFF_AN_INDEX` adds and three triggers keep (a track added, a track's `album_id` changed, an album retitled or given a sort title); a track with no album is filed first (`the_album_order_reads_the_albums_names_a_to_z_and_back_and_pages_by_key_either_way`, `a_track_is_filed_under_the_name_its_album_has_now_and_the_sort_title_outranks_it`). `SortOrder::AlbumThenTrack` stays the album-id order the tracks pane opens in. **`SortOrder::Format`** (`sort` code 10, best first by default) reads
  lossless before lossy (`lossless_codecs!`, the codes `Codec::is_lossless` names, held by
  `the_codecs_a_format_order_puts_first_are_the_lossless_ones`), then codec, sample format, rate and
  album order, off `tracks_by_format` (an expression index, migration
  `TRACKS_ARE_READ_IN_FORMAT_ORDER_OFF_AN_INDEX`); the phones' `SearchOrder::Format` compares the
  same tuple in memory (`in_format_order`). `SortOrder::PlaysThisMonth` is outside the list (correlated `count(*)` over
  `listens`, `heard_this_month!`). `SortOrder::InTune` is in it by its unseeded spelling, read off
  `tracks_by_plays_then_album` either way round
  (`an_order_in_tune_with_no_seed_is_read_off_an_index_either_way_round`); a seed prefixes terms
  computed from the query's own text (`ordered::seeded`), which no index holds. **A reversed order
  needs no index**: `order_by` is a `Reading` of
  the natural spelling and its mirror (every term flipped);
  `db::tests::every_order_the_panes_offer_is_read_off_an_index_either_way_round` plans
  `HELD_BY_AN_INDEX` x `Direction::ALL` through `db::listing`, refusing a temporary B-tree.
  `resonate playlist --reverse` turns `--sort` as well as `--order`; without either the grammar
  refuses it. `--sort` names every song order the window offers (`SortArg`, `in-tune` and `format` among them); `in-tune` takes its seed from the query's own `key:` and `bpm:`. **Every order ends on the row's own id** (`tracks.id`; `a.id`, `r.id`; `p.id` for
  playlists): tied rows keep one place, paging neither repeats nor drops one. The id runs as the
  index's rowid tail runs (`track_ids_rising!`, `track_ids_falling!`), so the tie costs no sort.
  (`every_order_ends_on_the_rows_own_id_so_a_page_never_splits_a_tie`)
- **A page of tracks is read from the last row's key, not counted to.** `Library::tracks_from(query,
  at)` answers the rows from `at` (itself first) in the query's order: `keyed::terms` reads the
  `order_by` text term by term (commas inside brackets kept), `key_read` reads those terms off the
  row `at`, and `keyed::seeks` lays one seek a term from the row outwards: tied on every earlier
  term and past this one (`>`/`<`; a `NULL` key `IS NOT NULL` rising and nothing falling; a falling
  term's `NULL`s, which SQLite sorts last, a seek of their own), each ordered by its untied terms
  alone and limited to what is still wanted, all inside one read transaction. Each seek is an index
  range, so paging to the end of 500 000 tracks takes under a second where `LIMIT … OFFSET` took 40 to
  55 (`cargo bench -p resonate-library --bench paging`; `RESONATE_BENCH_OFFSET=1` times the offset
  read beside it; the bench first times the first page of several orders, seeded and not, best of
  seven, and `RESONATE_BENCH_FIRST_PAGES_ONLY=1` stops there). A row gone answers nothing. A ranked
  search, an order no index holds (`PlaysThisMonth`) and a seeded `InTune` (`is_read_by_key`) page
  by `query.offset`, which a caller sets to where `at` stood, so each page of a seeded `InTune`
  ranks the narrowed rows again as its first page does (*An order seeded by the query*); an
  unseeded `InTune` is paged by key as the other orders are
  (`paging_by_the_last_key_reads_every_row_once_in_the_order_read_whole`,
  `an_order_in_tune_pages_by_key_unseeded_and_by_offset_seeded_and_reads_every_row_once`,
  `every_seek_past_a_key_is_read_off_the_orders_index_either_way_round`, where a seek of `IS NULL`
  on a `NOT NULL` column is passed over: SQLite answers it before reading). No index was added for
  it: the order indexes serve every seek.
  **`Library::tracks_counted`** counts what `tracks` lists for a query, cuts of a cue sheet among
  them, so a shelf paged by key knows its total (`upnp.md`'s media server;
  `a_sheets_spans_are_counted_and_paged_by_key_beside_the_whole_files`).
  **A `TrackQuery` narrows to rows on some album or by some artist** beside one album or artist:
  `on_an_album` keeps a row whose `album_id` is set, `by_an_artist` one with an `artist_id` or a
  credit (as `artist` takes one artist's own or credited rows), and an `AlbumQuery`'s
  `by_an_artist` keeps an album by or holding any artist (`BY_OR_HOLDING_AN_ARTIST`, as `artist`
  is one's), each paged by the same keys, so the media server's search under Artists or Albums
  answers exactly what those shelves hold below
  (`a_track_query_narrows_to_rows_on_an_album_or_by_an_artist_and_pages_by_key_within_it`).
  `servable` keeps a row that can be handed over as a file of its own: a whole file whose suffix
  is one of `AUDIO_EXTENSIONS` (`extended_by_one_of`, the music filters' test), or a cut whose
  duration is known, so the media server counts and pages exactly what it serves
  (`a_servable_query_keeps_whole_files_named_as_audio_and_cuts_of_a_known_length`).
  **A playlist's servable rows are counted and paged in SQL** for the same server:
  `Library::playlist_servable` (a page, in the list's order, narrowed by a search as
  `playlist_entries` narrows) and `playlist_servable_counted` keep a row the list holds that is
  shown and `servable` (`SHOWN_AND_SERVABLE`); a list's rows are joined on the cut as
  `playlist_entries` joins them (an alternative copy held by the list stays, no music filter), and
  a saved query's are taken as `playlist_entries` lists them (its own text, order and limit, the
  music filters) and only then held to the test (`listed_then_served`, a subquery of the ids in
  order joined back), so a limit counts the rows the query lists, not the servable ones beyond
  them. `playlists_servable_counted` counts a page of playlists in one statement (a correlated
  count per list, a saved query counted on its own) and answers only the ids that name a
  playlist, an empty one as 0; `playlist_names_within` pages names alone, narrowed as
  `playlist_count` is, so a page of playlists reads no row of any of them
  (`a_playlist_serves_its_shown_rows_a_page_at_a_time_and_counts_them_without_reading_them`,
  `a_page_of_names_is_narrowed_by_the_words_a_name_holds`).
- **Albums and artists panes have orders too, deliberately unindexed.** `AlbumOrder` and
  `ArtistOrder` read those tables, which hold thousands of rows against `tracks`' hundreds of
  thousands, so a temp B-tree beats an index. **An artist files under the name its files sort it
  by**, else MusicBrainz's sort name, else its own: `filed_as!` = `coalesce(tagged_sort, sort_name,
  name)`, tied on by the artists orders and the albums' artist order (`album_owner_filed_as!`).
  `artists.tagged_sort` = the scan's `ARTISTSORT`/`ALBUMARTISTSORT`, taken once a pass per artist,
  never cleared by a file naming none; a billing read as a list's lead takes none. **An album files
  under the title its files sort it by**: `albums.tagged_sort` = `ALBUMSORT`, once a pass per album;
  `album_filed_as!` = `coalesce(a.tagged_sort, a.release_title, a.title)`; `gather` keeps the
  survivor's own, else the absorbed one's. **A track files under the title and artist its file sorts
  it by**: `tracks.title_sort` = `TITLESORT`, `tracks.artist_sort` = `ARTISTSORT` for the whole
  credit; both written by every upsert, followed by a tag write (`files_retagged`). `title_filed` is
  a generated `VIRTUAL` column reading the sort name only while the row is billed as the file names
  it (`title IS tagged_title`). `artist_filed` is a plain column kept by triggers
  (`tracks_file_their_artist_when_added`/`_when_named`, `artists_file_their_tracks_when_sorted`):
  the file's `artist_sort` while billed as the file names it, else the artist's
  `coalesce(tagged_sort, sort_name)` where `artist_id` names an artist whose name is the whole
  credit, else the credit. Pure SQL, so any SQLite keeps it; every track order and order index is
  declared on the two filed columns.
- **A saved query's direction is its own column.** `playlist_queries.sort` = order alone
  (`store::sort_code`/`sort_of`, over `SortOrder::code`/`coded`, the one table the phones' catalog
  and the sync wire read too); `playlist_queries.reading` = direction (`direction_code`/
  `direction_of`; `OrderedColumn::Reading` names it in a refusal). It once rode in `sort` as the order
  plus a descending offset, which an older build misread. **A sort code this build does not know is
  a later build's order, read as relevance and kept as it came**: `SortOrder::coded` is total, a code
  past the known ones being `SortOrder::Later` (a `LaterOrder` holding the code, which `code` writes
  back), ordered and named as `Relevance` and never offered, so a catalog a newer build wrote opens
  with every saved query, a synced body of a later order is written rather than refused, and the
  code goes back out unchanged (only a code outside a byte is refused, `Error::UnknownOrder`)
  (`a_saved_query_remembers_which_way_round_it_was_read`,
  `an_order_a_later_build_added_is_written_read_as_relevance_and_passed_on_as_it_came`). A reading
  code this build does not know is still refused, as before. Builds before 0.20.0 refuse any code
  past 10, `InTune`'s 11 among them: their catalog refuses the playlist and their sync holds the body
  unwritten (`sync.md`), writing it once upgraded. A build before `SortOrder::Album` reads its 12 as
  a later order; the phones offer no such order, keep it as a saved search's `kept_order` and compare
  it as their album order.
- **An order seeded by the query: nearest in key and tempo.** `SortOrder::InTune` (`sort` code 11,
  nearest first by default) reads its seed from the query's own text, so a saved query carries no
  field for it: `Tuning::of` takes the first key (`key:` or `key:~`) and the first tempo (`bpm:~` or
  an exact `bpm:`) the query asks for outside a denial. With a key, a row in that key comes first, then
  one a step round the wheel or its relative (`MusicalKey::neighbours`, what `key:~` admits), then
  any other key, then a row whose key no study heard (`KeyStep`); with a tempo, then the row's tempo in
  whole beats nearest the seed, its half or its double, measured as a share of that centre
  (`tempo_apart`, so 62 is as near 124 as 124 is), an unheard tempo last. The ties are the most played,
  then the album order, then the id. With no seed it is the most played, then the album order, so the
  order is offered everywhere a song order is (the desktop's sort menus and both phones' saved
  searches) rather than only where a seed stands. Descending is the exact mirror, farthest (and
  unheard) first. The SQL (`ordered::track_order`) prefixes `order_by`'s unseeded spelling with a
  correlated `CASE` over `track_studies.musical_key` and a `min()` of the three distances over
  `round(tempo)`, the seed written in as typed numbers; the phones compare the same `HeardFigures`
  in memory through `Tuning::nearer`. **With no seed the order is an index's**,
  `tracks_by_plays_then_album`, laid as the unseeded spelling reads, so the whole tracks pane opens
  as fast in it as in any other order: the first page of 2 000 rows of the `paging` bench's 500 000
  tracks (realistic studies: four in five songs studied, 3 KB prints and band rows) took 132 to 137 ms
  sorted whole, as *Plays this month* still takes 230 to 340, and takes 5 to 7 beside the 5 to 8 of
  *Title* or *Plays* (best of seven on a loaded machine), and paged by key past it, as every order
  `HELD_BY_AN_INDEX` is, the bench's 500 000 rows are read to the end in 1.2 s where paging by
  offset took 71 (one run each, on a machine shared with other builds). A seed is never the whole pane: a `key:` or
  `bpm:` term narrows as it seeds and every narrowed row must be ranked before the first is known,
  so `tracks_by_plays_then_album` serves only the ties then. The narrowing and the ranking both read
  `track_studies_by_feel` rather than each song's study row (*What a study measured is searched*,
  below), so a seeded first page takes 37 ms for `key:8A`, 77 for `key:~8A` and 85 for
  `key:~8A bpm:~124` where reading the study rows took 506, 561 and 556, and *Title* with
  `key:~8A bpm:~124` takes 73 where it took 520 (the best of three runs of the bench's best of
  seven, on a machine shared with other builds)
  (`the_same_key_leads_its_neighbours_round_the_wheel_and_they_lead_every_other_key`,
  `a_tempo_nearer_the_seed_or_its_half_or_double_leads_and_an_unheard_one_comes_last`,
  `an_order_in_tune_with_no_key_or_tempo_asked_is_the_most_played_then_the_album_order`,
  `a_seed_is_the_first_key_and_tempo_the_query_asks_for_and_never_one_it_denies`).
- **The planner is told, and connections are sized to their job.** `schema::restate_the_statistics`
  (`PRAGMA analysis_limit` + `PRAGMA optimize` on the writer after a scan that changed anything, a
  vault import that kept a row, a poll that kept a delivery, a playlist import): with no
  `sqlite_stat1` the planner picks join order from hardcoded guesses. `configure` gives a connection
  a page cache by `schema::Role`: `Writing` `WRITER_PAGE_CACHE_KIB` (8 MiB), `Reading`
  `READER_PAGE_CACHE_KIB` (2 MiB). **No connection maps the catalog file**
  (`a_connection_reads_the_catalog_through_its_page_cache_and_maps_none_of_the_file`): a 256 MiB
  map on each of the nine connections counted every page a listing touched in the window's resident
  size once a connection, the covers and portraits a listing of albums or artists walks past among
  them, so a catalog of 143 albums stood at 378 MB when opened and 641 MB after a walk through every
  pane and one analysis, against 159 and 361 with no map. The map bought no reading time: the
  `paging` bench's first pages and its 500 000 rows paged to the end by key read within 2 % either
  way, twice each.
- **A reader is checked out and handed back; `READER_POOL` (8) is how many may exist, not how many
  are kept.** `Inner::checkout` takes a parked connection, opens one while under the count, else
  waits on `Inner::freed`, at most `READER_AWAITED_AT_MOST` (30 s, `checkout_within`), after which
  the read fails as `Error::NoReaderFreed` rather than hanging behind readers that never come back
  (`a_checkout_waits_no_longer_than_it_is_given_once_every_reader_is_out`). `Reader` returns its
  connection from `Drop`. **A caller that may ask many reads at once from outside takes a
  `ReaderShare`**: a `Turn` per call, at most `ReaderShare::TAKES_AT_MOST` (half the pool, held
  below it at compile time) at once, a turn awaited at most the share's own wait and refused as
  `Error::NoTurnToRead` past it, so the rest of the pool stays the window's
  (`a_share_of_the_readers_hands_out_half_the_pool_and_wakes_a_waiter_as_one_comes_back`). The
  binary's media server is the one such caller (`upnp.md`; a phone's holds a share of its own, its
  catalog being one connection). A call holding a turn reads one reader at a
  time, so the share bounds the readers it holds.
- **Every write begins `IMMEDIATE`.** `Inner::write`, `reconcile_artists`,
  `settle_the_credits_if_owed` take the write lock as the transaction opens, so a second process
  waits its `busy_timeout`; a deferred transaction that read before writing fails at once with
  `SQLITE_BUSY_SNAPSHOT`, which no timeout waits out.
  **A deferred repair is claimed inside its own transaction**: `reconcile_artists`,
  `refold_the_index`, `compose_the_album_keys`, `word_the_titles` and `settle_the_credits_if_owed`
  look at their marker table (or `settle_owed`) outside the lock only to skip the lock when nothing
  is pending, then read it again once `IMMEDIATE` is held, with every input the repair merges, so a
  process that waited behind another's repair finds the marker gone and does nothing instead of
  dropping a missing table.
- **A cue sheet claims the file it names; the scan reads sheets before audio.** `.cue` is a sidecar,
  not in `AUDIO_EXTENSIONS`: `directory_of` reads every sheet in a directory first (name order),
  resolves each `FILE` against the sheet's folder, then probes audio no sheet claimed, so one FLAC
  is not stored as an album's worth of rows plus a whole-file row. A `FILE` cutting no audio track
  claims nothing. A `FILE` naming a folder below the sheet (`cue::folder_named`, `audio.md`) is
  matched against the audio listed there; the claim is kept in `claimed_from_above`, which that
  folder's own pass takes the file out of; a lower sheet naming a file already claimed from above is
  passed over. **Two sheets in one folder naming one file: first in name order keeps it.** A `FILE`
  matches audio beside the sheet by its last component (split on `/` and `\\`) via `cue::Naming`:
  exact name, else any case, else same stem with another extension; closest reading wins, a tie
  names nothing. `organise` resolves claims through the same `scan::claimed_beside`; a file cut by a
  sheet in a folder above = `Refusal::NamedFromAbove`; a sheet naming files in two folders =
  `SharesASheet`; `cue::renamed` rewrites whichever `FILE` line the moved file answered to.
  Incrementality weighs two mtimes: `tracks.modified` = the audio's, `tracks.sheet_modified` = the
  sidecar's (NULL where none cut the row). Editing a sheet rescans its rows; removing it reprobes
  the file and prunes rows the cut no longer names whichever mtime was later.
- **Embedded sheets are cut in the probe worker, not the walk.** A file's chapters are such a sheet
  (`audio.md`): audiobook = row a chapter. `read_candidate` probes then cuts on `MediaInfo::cue`
  where it names audio tracks, sharing `cut_into_rows` with `read_cut`. A sidecar still wins:
  `claimed` removes its audio file from the audio pass before `whole_file_job`.
  `rows_past_the_first` is what the worker adds beyond the one `discovered`.
- **The walk tells an observer of each file before it reads it.** `Library::scan_observed` takes a
  `ScanObserver` whose `reaching` the walker thread calls once per audio file (a file a sheet cuts
  once, by `sheet_job`) before the file is weighed against the catalog, in the order the walk
  reaches it, a folder's files in name order as its cue sheets are, then its subfolders in name order, each walked whole before the next; `Library::scan` passes none, so the shipped path costs one branch. The walker reads
  `ScanProgress::is_cancelled` between the files of a folder, so a scan held in the observer and
  cancelled stops at the next file (`an_observer_is_told_of_each_file_once_in_name_order`).
- **The walk reads the catalog once, bounded by the roots.** `Known::under` takes `(path, id,
  file_size, modified, sheet_modified, probe_again)` per walked root in one indexed range query, as
  a snapshot before the walker starts; safe as no path is walked twice per scan. `Known::rows` =
  every stored row of a path in `span_start` order; unchanged = at least one row, each matching
  size, mtime and sheet mtime, none `probe_again`; `Candidate::existing` carries them all.
- **One pass walks the tree at a time; a second is refused, not queued.** `Inner::walking` is the
  flag, `Walk` the guard. Taken by every pass walking or rewriting the tree: `Library::scan`,
  `organise`, `retag`, `import` (each in its `start`, before the thread spawns), `read_the_landed`, `prune_the_vault`,
  `release_from_vault`, `delete_tracks`; and by the root edits a walk reads under: `add_root`,
  `remove_root`, `forget_the_gone`, `retire`. The thread owns the guard; `Drop` returns it on a
  panic. Taking never waits: `Error::AlreadyWalking` at once. Why: `Known::under` is a snapshot, so
  an organise committing a path rewrite before the walker reached the directory left it probing the
  file as new and the prune taking the rewritten row; two scans each prune what their own walk
  missed. `enrich` and `poll` stay outside.
  - **Across processes**: a catalog on disc also takes an exclusive `File::try_lock` on
    `<catalog>.walk` (`locked_across_processes`), released as its `File` closes (panic or kill
    alike); held elsewhere = `Error::AlreadyWalking`. `Walk`'s `Drop` closes the file before it
    clears the flag and notifies, so whoever `wind_down` or the flag wakes can take the lock.
  - **Wind-down**: `Library::wind_down(patience)` cancels the pass through `Walk::cancelled_by`,
    waits for the guard to drop, answers whether it did.
  - **Lookup and poll** likewise, each with its own lock (`<catalog>.enrich`, `<catalog>.poll`,
    `Library::asking_alone`), refused as `Error::AlreadyAsking`: two processes never ask MusicBrainz
    or a provider about the same rows and double the paced rate.
- **A folder-grouped album is re-keyed in place when its folder moves.** Only the sleeve tier embeds
  a path, so only it can name a vanished folder; a re-probed file would key onto the new folder,
  insert a second `albums` row, and `ORPHANS` would sweep the old row's cover, `mbid`,
  `release_group`, `release_tracks` and `wants`. `organise::re_key_the_sleeves` runs in its own
  transaction once every batch has landed: takes the albums the moved files name, keeps those
  `store::is_keyed_by_its_folder` answers for, writes `store::sleeve_key` of the title and the
  folder its tracks now share (`scan::sleeve`; tracks in several folders, or directly in a root,
  keep the key; an album `album_keys` names more than once is left alone). `album_keys.key` is
  primary, so an album moving into a folder another album names keeps its old key.
  - **What the re-key leaves alone, a probe keeps.** A rescan or a probe of a file whose size/mtime
    moved computes the new folder's key afresh; `store::kept_where_it_was` answers first: where the
    row already belongs to an album of the same title, none of its other names finds an album, and
    its folder's key names another album or none, the row stays and `lend_the_free_names` gives the
    album whichever of its keys nobody holds.
- **A scan says what went wrong with a file.** `ScanStats::failed` = `Failures`, three counts;
  `Failure` decides: `Misnamed` (`UnrecognisedContainer`,
  `NoAudioTrack`), `Undecodable` (`NoDecoder`, `DsdCompressed`, unrepresentable properties or
  packets), `Unreadable` for the rest (`Io`, `Symphonia` residual: where a corrupt file lands). The
  match on `resonate_codec::Error` is exhaustive, so a new codec variant fails to compile here.
- **A Mac's name is kept composed.** HFS+ hands names back decomposed (NFD) and APFS keeps a name
  as it was made, while a typed folder, a tag or a playlist sheet spells it composed; both open a
  file by either form. So on macOS alone `resonate_core::naming::composed` takes a path to NFC
  where the walk names an entry and where a root is registered, and `store::path_text` composes
  every path it binds, so a lookup by a decomposed spelling finds the composed row; elsewhere both
  are the identity, a Linux name being its bytes
  (`a_name_a_mac_hands_back_decomposed_is_catalogued_composed_and_still_opens`).
- **A path is stored as text through `resonate_core::path_text`, so a name that is not UTF-8 is
  catalogued and comes back byte for byte.** `store::path_text(&Path)` is the one way a path becomes
  a bound text (`Cow`, borrowed for every UTF-8 path, so existing rows and the sort order are as
  they were) and `store::path_of(&str)` the one way a column becomes a `PathBuf`; a
  read that builds a `PathBuf` or `MediaLocation::local` from a `String` column without it is the
  defect. Each invalid byte is written `U+FDD0` (a noncharacter) and two hex digits, a genuine
  `U+FDD0` doubled, so two paths never share a text and a folder's text is still a prefix of what
  lies in it (`walked_from`'s range scans hold). Comparing two stored texts (file names in
  `moves`, trailing components) needs no decode; anything touching the filesystem decodes first. A
  cue sheet text is UTF-8 and cannot name such a file, so one is scanned whole. A playlist file
  writes such a path as a `file://` URI of its raw bytes (`sheet::escaped` takes a `Path`;
  `sheet::unescaped` answers a `PathBuf`), the only form a text sheet can hold.
  (`a_file_with_a_name_that_is_not_text_is_catalogued_and_opens_under_the_name_it_has`)
- **Hidden is not music.** `scan::is_passed_over` drops every dot-name (`.Trash-1000`,
  `.stversions`, AppleDouble `._`, a tag write's staged copy) and `$RECYCLE.BIN`, `System Volume
  Information`, `lost+found` from the walk and `audio_below`. A dot-named root is still walked.
- **A root may not be inside a root; a wider one absorbs what it covers.** `store::register_root` is
  the one writer (`Library::add_root` and the scan's `roots`): inside a registered root =
  `Error::RootInsideRoot`; containing registered roots = re-parent their tracks onto itself and drop
  their `roots` rows (not delete: `tracks.root_id` cascades and widening must not cost a play).
- **A row reached unchanged is not written; only what the walk missed is marked.** An upsert stamps
  `tracks.seen` with the scan's `generation`; an unchanged row (`Outcome::Seen`) or kept one only
  lends its id to `store::Reached`, in the writer's memory. Once the walk is whole,
  `store::mark_the_unreached` writes `seen = -generation` on ids under walked roots that `Reached`
  lacks. Prune and `moves` read that mark; one left by a scan killed before its prune is never read.
- **What the scan could not read, it keeps.** The prune takes every unreached row, so a row counts
  reached wherever a gone file cannot be told from an unreadable one.
  - A file whose size/mtime moved and which then would not probe is counted failed; its
    `Candidate::existing` rows are kept as `Outcome::Kept`; likewise a cue-cut file.
  - A directory `read_dir` refuses or whose listing an error cuts short (entries are gathered whole
    first), an entry whose kind cannot be read, an entry whose `stat` fails: every row
    `Known::at_or_under` names at or below the path is kept.
  - A cue sheet that cannot be read (`scan::heard_sheet` answers `Heard::Unreadable`: an `io` error
    but `NotFound`, longer than `LARGEST_SHEET_ON_DISC`, or zero bytes, as a sheet read mid-rewrite):
    it claims nothing, but every row with a `sheet_modified` that `Known::cuts_in` finds on a file
    beside it or in a folder below within `DEEPEST_FOLDER_A_SHEET_NAMES` is kept and its file is not
    probed whole (a file below goes into `claimed_from_above`, so its own folder's pass leaves it,
    and a sheet of that folder's own does not recut it until the upper one reads again). A sheet that
    parses to nothing (`Heard::Blank`) keeps nothing.
    (`a_sheet_read_as_empty_keeps_the_rows_it_cut_in_folders_below_it`)
  - An *empty* folder is guarded only where seen as a volume: keeping every empty folder's rows kept
    `moves::follow_the_moved` from pairing any move out of a folder it emptied.
- **A volume seen mounted is remembered; its rows are kept while it is not.** The walk notes a
  directory whose `st_dev` differs from its parent's, or that `/proc/self/mounts` lists as a mount
  point (`volumes::MountPoints`, read once a walk and a call to `absent`: a bind mount of the same
  filesystem shares its parent's device), root included and a followed link into another
  filesystem, as a volume. (`a_bind_mount_of_the_same_filesystem_is_mounted_where_the_table_lists_it_and_not_otherwise`) **A volume
  is noted with the first batch of tracks on it**: the walk hands each to `volumes::Mounting`
  (`Mounting::seen_at`) before it sends a job from under it, and the writer notes what is
  `Mounting::unnoted` inside the transaction of its next batch, so a scan cancelled or refused a
  write after a batch leaves no row on a volume the catalog does not remember, and an empty mount
  point is kept, not pruned, by the next
  (`a_volume_first_walked_by_a_scan_cancelled_partway_keeps_its_rows_and_favourite_once_unplugged`,
  `a_volume_first_walked_by_a_scan_whose_write_failed_keeps_its_rows_and_favourite_once_unplugged`).
  `volumes::settle` notes every one again after the prune and drops a row for one no longer
  mounted that no track and no playlist row sits under. A noted volume
  whose device is its parent's (empty mount point) or whose directory is gone keeps every row
  `Known::at_or_under` names as `Outcome::Kept` and is not walked; `gone_from_the_roots_beside` and
  `forget_the_gone` skip paths on one.
  - **Retiring a volume for good is the listener's call.** `Library::retire` (takes the `Walk`
    guard) takes a folder at or inside a root, forgets every row at or under it whose file is not
    there, then drops each `volumes` row at or under it holding no track
    (`volumes::retire_at_or_under`). `forget_the_gone` is the same walk with unmounted volumes
    guarded. A file that *is* there keeps its row.
- **Every walk hazard but a lost worker is stepped past.** A directory past `MAX_DEPTH` is warned
  over, not read, every row kept. A symlink is weighed only where it names a directory (and
  `follow_symlinks` is on): one naming a file is never catalogued, switch or not, so a song is
  never held twice and a dedupe or an organise never keeps or moves the link over the file it
  names (`a_link_naming_a_file_is_never_catalogued_whether_links_are_followed_or_not`, the walk and
  `audio_below` alike). A row an older build catalogued for such a link is no longer reached, so
  before `store::prune` forgets it `copies::unreached_links_hand_over_their_history` hands its plays,
  last play, favourite and listens to the row of the same `span_start` at the file the link
  canonically names, wherever that row's root (`history_handed_over`,
  `a_row_an_older_build_catalogued_for_a_link_hands_its_history_to_the_file_it_names`); where that
  file is catalogued nowhere the row goes as any unreached row does, its listens kept as unheld
  ones; every directory is walked once by its canonical path
  (`Visited::first_time_through`). A link whose canonical target is inside a registered root, or
  holds one, is never followed (`Walking::reaches_a_root`, over every root `roots` holds): else
  files are stored twice under both paths or filed under the wrong root. Not stepped past: a
  panicked probe worker. `run` joins every one and answers `Error::Stopped` naming the scan's
  `PassKind` before the prune (short counts would prune rows never reached). A failing commit drops
  the result channel's receiver before any join, so blocked workers wake, the job channel closes
  under the walker, and the scan returns the `Walk` guard.
- **A scan tidies every root, prunes only walked ones, and touches a root not there not at all.**
  Registered roots not walked are weighed in two steps. `gone_from_the_roots_beside`, before the
  moves are followed, reads their distinct paths and
  sizes (`store::sized_files_under`), keeps those still there (a file is gone only where its stat says
  `NotFound` or `NotADirectory`, `scan::is_gone`: a folder readable but not searchable answers `EACCES`,
  which is no verdict) and answers the rest as `moves::GoneBeside`,
  **except a path whose size an audio file nothing catalogues has**: that
  may be a hand move inside that root no walk has paired yet, and forgetting it would cost its history, so it stays
  for the root's own walk (`moves`, then the prune) to pair or forget. The look is a `read_dir`
  of the root (`sizes_of_files_not_catalogued`, dot-names and system folders stepped over,
  links not followed, `MAX_DEPTH`), made only where something is gone; a folder it cannot list
  keeps every gone path of the root
  (`a_scan_naming_one_root_leaves_a_hand_move_inside_another_to_the_walk_that_can_pair_it`).
  **A denied read is injected, not fixtured** (`faults.rs`, the `faults` feature the crate's own
  dev-dependency turns on): `deny_listing` makes the walk's `reading::directory` of a path answer
  `PermissionDenied` and `deny_stat` does the same for `is_gone`'s `reading::metadata`, until the
  returned `Denied` drops, `refusals` counting the reads it refused, so a runner that bypasses mode
  bits (root, a container's override capability) still reaches the assertions that the rows stay
  (`a_folder_the_scan_cannot_read_keeps_every_row_under_it`,
  `a_folder_readable_but_not_searchable_keeps_its_rows_when_another_root_is_scanned`).
  **What is gone beside is weighed as a move into the roots walked**: `moves::Reconciled` hands
  those rows to `to_be_heard` and `follow_the_moved` beside the walked roots' unreached ones, so a
  song moved from one root into the root a scan names alone is paired with its arrival by the one
  matcher (likeness, sound, packets, print) and keeps its id, favourite, listens and queue place
  (`a_song_moved_into_a_root_a_scan_names_alone_keeps_its_row_favourite_listens_and_queue_place`,
  `a_file_a_sheet_cuts_moved_into_a_root_a_scan_names_alone_keeps_every_rows_identity`). Then
  `tidy_the_roots_beside` hands what nothing paired to `forget_rows` as `Forgetting::Tidied`, a
  same-sized stranger gone from the root beside included; `store::sweep_orphans` runs once at the
  end where anything went. A bare `resonate scan` walks
  every root. `is_there` guards both: a registered root whose directory is missing is dropped from
  the walk and stepped over by the tidy (an unmounted drive is not an empty one); a root named on
  the command line is `Error::RootNotADirectory` where missing. A window-watch scan
  (`Library::scan_what_is_held`) walks only the named roots `roots` still holds and that are there,
  registers nothing, tidies no root beside them (`scan::Beside::LeftToTheWatch`), answers `None`
  where none is left; the window takes a root off what it owes only once a scan has taken it.
- **A file landed is read alone, not its root walked.** A song from another device filed without a
  vault (`sync.md`) and a keep's landing (`providers.md`) go through `scan::read_the_landed`: under
  the `Walk` guard, after the removals under way are settled as a scan's start settles them, it
  weighs each named file as the walk would (`LandedIn::weighed`: below a registered root, audio, no
  dot-named folder between, not in the vault, no link on the way) and writes it through the scan's
  own `commit`, so `recover_received`, the arrival noted for `moves` and a cover land as a walk's
  would, then sweeps what an update orphaned, credits the unheld listens, gathers the loose and
  settles the copies and the replacements. It reads only the rows of those paths (`Known::at`) and
  marks no other row, so the prune, the move pairing and the tidy wait for the next walk, the
  arrival left unsettled for it to weigh. **Where reading alone could differ from a walk, the root
  is walked** (`LandedRead::OwesTheRootAWalk`): the folder is no registered root yet (its first
  landing registers and reads it whole), a cue sheet stands beside the file or within
  `DEEPEST_FOLDER_A_SHEET_NAMES` folders above it, a remembered volume on the way is not mounted, a
  link or more than `MAX_DEPTH` folders lie between. A volume mounted on the way is noted with the
  row as a walk notes it
  (`songs_from_another_device_landing_together_are_each_catalogued_by_their_identity_without_walking_the_root`,
  `a_song_from_another_device_landing_below_a_cue_sheet_is_read_by_a_walk_that_weighs_the_sheet`).
- **A per-row statement is prepared once a connection.** `store::cached` runs literal SQL through
  `prepare_cached`; every per-row write uses it; per-row reads and the 39-column track upsert use
  `store::queried`. A scan cycles through more statements than rusqlite's default cache of 16, so
  `connect` raises it to `STATEMENTS_CACHED` (128). `format!`-built SQL stays on `execute`, except where it runs once a path of a removal: `forgetting::forget_rows`'s statements and `deleted::forget_files`'s run through `store::cached` and `prepare_cached`, and `deleted::files_of` reads a deletion's tracks 256 at a time.
- **A read by ids in batches goes through `batched::prepare_batch`.** A full batch of `at_once` ids has one SQL text, so it is `prepare_cached`; the shorter last batch is prepared fresh, since its text varies with its length and would fill the cache with shapes asked once. `Prepared` derefs to the statement either way, and `placeholders` writes the `?` list. Its users are `Library::tracks_with_ids`, `Library::album_titles`, `Library::tracks_among`, `pictures_of_albums`, `servable_counted_each`, `chosen::among` and `deleted::files_of`.
- **A track is keyed by `(path, span_start)`.** N cue rows share a path: `UNIQUE` on the pair,
  `span_start` `NOT NULL DEFAULT 0` (NULLs are distinct in a unique index). Every lookup meaning
  *this row* takes the span beside the path (`Library::track_at`, `Library::track_played`). A
  playlist entry stores `path`, `span_start`, `span_frames` and joins `tracks` on both
  (`ON_THE_SAME_CUT`).
- **Each MusicBrainz id is weighed against the column of its kind.** `tracks.mbid` = *recording* id
  (`TagSet::musicbrainz_track_id`); `release_track_mbid` = `MUSICBRAINZ_RELEASETRACKID`, the track's
  place on one release. `rematch_release_tracks` weighs each against its own (`recording_mbid` vs
  first, `track_mbid` vs second).
- **An artist is keyed by the fold of its name: one spelling, one artist.**
  `resonate_core::folded_letters` (re-exported by `store`) lowercases, decomposes, drops a combining
  mark on a Latin, Greek or Cyrillic letter (`takes_accents` over `ACCENTED_SCRIPTS`), keeps every
  other (kana voicing mark, Indic vowel sign: they change the word), recomposes, and spells out
  letters Unicode does not decompose (`ł`, `ø`, `đ`, `ð`, `þ`, `ß`, `æ`, `œ`, `ı`, …). `tracks_fts`
  is written in the same fold and a typed word folded through it. Not `enriched::folded_title`,
  which keeps marks (against a MusicBrainz title a mark is evidence); `enriched::stripped_title` =
  both, the enrichment's fallback. **A combining mark is part of the word it sits in**
  (`resonate_core::is_lettered`): a typed word is folded whole before it is cut, and a held name is
  cut into highlight runs by the same test; `store::words_of` still cuts at a kept mark. **The
  billed spelling is the one with the marks** (`marks_in`, applied on cache hit as on the row), so
  scan order does not decide the display name. `resonate missing --artist` and the window's
  type-ahead weigh a typed name through the fold.
- **A catalog keyed before the fold is folded back when opened.** `store::reconcile_artists` runs
  once in `Library::build`, after `schema::lay_out`, and reads no artist unless the marker table
  `artists_fold_wanted` stands (the step `THE_ARTISTS_ARE_FOLDED_AGAIN_ONCE` makes it, so does any
  later step that changes `folded_letters`; the pass drops it, so an open that has nothing owed reads
  no artist, as `refold_the_index` and `compose_the_album_keys` already do,
  `the_artists_are_read_for_folding_only_while_a_step_has_left_the_fold_owed`): groups artists by `folded_letters` of the name,
  leaves a group alone where its one row is already keyed by its own fold; otherwise keeps one row
  (with an `mbid`, then lowest id); the rest hand over tracks, albums, genres, links, kept releases,
  credits via `store::take_over_artist` (`UPDATE OR IGNORE` except tracks and albums;
  `dismissed_releases` among them, else a dismissal cascades away; the survivor also takes the
  favourite, portrait and tagged sort name it lacks) and are deleted; the survivor is rekeyed,
  renamed to the most marked spelling, and its tracks indexed again. An invariant kept (a second
  run is a no-op).
  - **A change to the fold asks for the index to be folded again** in a migration step, which creates
    `index_refold_wanted`; `store::refold_the_index` (in `Library::build` after the reconcile)
    rewrites every `tracks_fts` row whose title, artist or album no longer reads as its fold, then
    drops the table. A release's `folded` haystack, a kept release's and a dismissal are rewritten
    when the album is next landed.
- **An album is whatever a grouping key names; several may name one.** `album_keys` (key primary, an
  album holding any number) makes a grouping a *name* for an album. `store::album` reads it rather
  than upserting on a column: a computed key an album holds fills that album, a key nothing holds
  makes a new one.
- **One song held more than once is listed once, as the best copy.** `alternatives.rs` runs at the
  end of every scan that owes it: groups rows by fold of album title, album owner else track artist,
  disc, track number, title; within a group gathers rows with lengths within
  `THE_SAME_LENGTH_WITHIN` (2 s) of the run's shortest, or both lengthless. An album is named both
  ways a row can be billed (release title, tag title) and rows sharing either are one song
  (`one_song_apiece`, union-find). A row with no title or artist names nothing. Best = lossless over
  lossy, then wider word, higher rate, higher bitrate, then row held first; every other copy names
  it in `tracks.alternative_of` whatever its format. Copies are kept whole (plays, playlists,
  files); only listings step past them: `scoped` filters every track listing and saved query on
  `+tracks.alternative_of IS NULL` (`THE_BEST_COPY`; the unary plus keeps the term off the index so
  order indexes still lead), album and artist counts count the best copy alone
  (`holds_a_best_copy`), and an album whose every track is another's alternative leaves the albums
  pane. `Track::alternatives` = copies a row stands for; `Library::alternatives_of` = what
  the menu offers to play instead. A best copy that goes puts `ON DELETE SET NULL` on rows under it;
  the end-of-scan pass and every other removal (`remove_root`, `forget_delivered`, `delete_tracks`:
  each runs `store::sweep_orphans` then `alternatives::settle_if_owed`) crown the next.
  `remove_root` matches a root whose folder has gone by its lexical spelling (`sheet::settled`).
  **Forgetting a folder leaves its vaulted rows and keeps its listens** (`deleted::forget_a_root`):
  a row holding a `vault_key` is left rootless (`root_id` NULL, standing as a delivery's row does,
  `vault.md`), and the listens of every row it forgets are copied into `unheld_listens` first, so
  Statistics, Wrapped and unsent scrobbles keep them and a folder added again is credited back
  (`forgetting_a_folder_leaves_its_vaulted_rows_and_keeps_the_listens_of_the_rows_it_forgets`).
  **Every removal of `tracks` rows goes through `forgetting::forget_rows`**, which takes the
  `Forgetting` reason and the `Rows` to remove (a path, a rootless path, a root's unvaulted rows,
  batches of a root's paths, the rows a scan did not reach, one row). The reason holds what
  differs, in one place: `Deleted` (the listener's delete and a fold, `forget_files`) drops `wants` naming a release
  row the tracks fill or offering the path; `Folder` (`forget_a_root`), `Delivery`
  (`forget_delivered`), `Vanished` (`forget_the_gone`'s walk), `Tidied` (the scan's tidy of a root it
  did not walk), `Unreached` (`store::prune`) and `Superseded` (a vaulted row its file supersedes)
  drop none; `Displaced` (organise's stale row at a move's destination) keeps no listens, since
  the row that moves in takes the path and `history::credit_the_unheld` would credit the displaced
  row's listens to it; a displaced row naming the very file that moves in (another hard link of it)
  has handed its history to the moving row first (below, *Files move before the catalog*). Every other reason copies the listens of the rows into `unheld_listens`
  first, so a file moved off a mount and back, or deleted by hand under a walked root and
  restored, is counted from where it was. The condition is one clause, read by the listens' copy,
  the wants and the `DELETE`, so they cannot name different rows, and a batch caller keeps its
  one statement a chunk of 256 paths. `Deleted`, `Folder`, `Delivery` and `Vanished` sweep
  orphans and settle alternatives once afterwards (`Deleted`, `Delivery` and `Vanished` only where
  a row went, `Folder` always); `Tidied`, `Unreached`, `Superseded` and `Displaced` leave it to
  the scan, which sweeps and settles once after every root, or to organise's own end. **No removal
  notes `songs_deleted`**: only a listener's delete does, in a transaction of its own before the
  file goes (`deleted::note_before_removing`, so a follow meanwhile does not fetch the song back,
  and `deleted::settle` takes them back if the trash refuses), which `forget_rows` cannot do as the rows go
  after the files. `no_source_in_the_library_deletes_tracks_outside_forget_rows`
  (`forgetting.rs`) refuses a `DELETE FROM tracks`, case and whitespace aside, in any source of the
  crate but `forgetting.rs` and test modules
  (`a_file_forgotten_as_gone_keeps_its_listens_and_has_them_back_when_it_returns`,
  `a_file_the_scan_prunes_keeps_its_listens_and_has_them_back_when_it_returns`,
  `a_delivered_row_forgotten_keeps_its_listens`,
  `only_a_song_the_listener_deletes_is_marked_deleted_and_every_forgetting_keeps_the_listens`).
- **A song keeps its versions beside it, and one of them is what plays; nothing is ever streamed in
  its place or deleted for it.** Three tables (`chosen.rs`): `versions_held` (`track` the song,
  `copy` another catalog row held as one of its versions, both `ON DELETE CASCADE`, a row never its
  own version), `versions_chosen` (`track` primary, `held` the copy that plays, `chosen` when; its
  `served` column is left NULL, since no version is a service's stream) and `versions_kept` (a
  `kept_songs` row downloading a version for `track`, `lossless` where only a lossless file may
  land). The step `A_SONG_KEEPS_ITS_VERSIONS_BESIDE_IT` made `versions_held` and `versions_kept`,
  carried every held choice into `versions_held` and dropped every served one, so the song plays its
  own file again (`a_catalog_from_before_versions_were_kept_beside_their_song_keeps_its_choices_and_streams_none`).
  A copy folded into its original (`copies::history_handed_over`) hands over its choice (the
  original's own wins), its place among `versions_held` on both columns and its `versions_kept`
  rows, dropping any that would name the original as its own version. An organise or a followed move keep the row's id and keep its versions; a copy forgotten or
  deleted takes its choice and its place among the versions with it. `Library::choose_version(track,
  copy)` refuses an unheld row (`Error::UnknownTrack`), notes the copy in `versions_held` and makes
  it the one that plays; choosing the song itself forgets the choice and leaves the versions held
  (`forget_the_version_chosen` likewise). `versions_chosen`, `versions_chosen_among` (the choices of
  the tracks asked for alone) and `version_chosen_for` read them; `variants_of` answers a
  `Variants` for a song or any of its versions (the song, every version held best first, the one
  chosen), `Variants::plays` naming the row that plays, and `tracks_with_variants` every song and
  version that has any, which the window reads at each reload to know which menus to read
  `variants_of` for (`ui.md`'s *Versions*).
  **Every caller that queues catalog rows plays a song as its version**: `Library::chosen_among`
  reads the choices of the rows about to be queued alone, with the song's and the copy's rows,
  into a `Chosen`; `Chosen::in_place_of(track, location, span)` answers the `Played` (the copy's id
  and `Cut`) only where the row is still that song's file and cut, so a row the queue minted apart
  for a file of the same id is left alone. The library sees no queue, so each caller maps its own
  rows: the window (`ui.md`'s *Find another version*), the binary's `versions::played_as_chosen`
  (`resonate play`, `resonate playlist`, `queue --playlist`, files the window opens with, whether
  or not `resume` is on, and files handed to a window already running, by a second launch or what
  macOS opens, which `queued_in` maps before sending them over the bus, and a playlist activated
  over the bus, which `play_playlist` reaches;
  `a_file_the_window_opens_or_is_handed_with_resume_off_is_queued_as_the_version_chosen`), and
  MCP's `add_to_queue` (`catalog::rows_played`). A playlist keeps the song itself: only a queue swaps it. The phones keep
  tables of the same shape in their own catalog and swap at the boundary (`mobile.md`'s *Another
  version of a song*).
  **A version a service holds is downloaded beside the song, never played from the service**:
  `Library::keep_as_a_version(track, song, kept)` queues a `kept_songs` row for the service's song
  (refused without a music folder, `Error::NoDeliveryFolder`, or for a track not held) and ties it
  to the track in `versions_kept`, `KeptAs::Lossless` for a higher quality version (the keep pass
  refuses a lossy file and declines an offer named only for lossy sound, as for a replacement) and
  `KeptAs::AsServed` for a rated one. The keep pass treats such a row as kept for a song
  (`for_a_song`: no `copy_of`, no YouTube link, the song's own picture through `picture_of_its_song`
  and `THE_SONG_A_KEEP_IS_FOR`), and once its file is filed and scanned `settle_the_versions_kept`
  (run by `keep_as_a_version` itself and by every `settle_replacements`) finds the landed track
  (`THE_VERSIONS_KEPT_THAT_LANDED`) and chooses it as the song's version.
  **Whether a song is another version of a track is one arithmetic, the library's** (`versions.rs`,
  shared by the window's `better.rs` and the phones' `versions.rs`): `VersionSought::offered_for` (a
  higher quality, and each rating the track is not), `Quality` (lossless, significant bits, rate: a
  lossless copy is above any lossy one, and between two alike in that a copy is above only where no
  count is lower and one is higher), `TheSong` (the folded bare title, artist and length within 3 s
  of a `SongHeard`, and the rating rule: Explicit must be marked, Clean may be unmarked only beside
  an explicit track), `better_held` and `rated_held`
  (`a_lossless_copy_is_above_any_lossy_one_and_otherwise_no_lower_on_any_count_and_higher_on_one`,
  `a_served_song_betters_a_lossy_track_only_where_it_is_lossless_and_the_same_song`,
  `a_clean_version_of_an_explicit_song_may_be_unmarked_and_an_explicit_one_must_be_marked`,
  `a_song_with_a_version_chosen_is_played_as_that_version_only_where_the_row_is_the_song`,
  `a_song_with_a_version_chosen_is_played_as_that_version_from_the_terminal_and_a_playlist`,
  `a_song_with_a_version_chosen_is_queued_as_that_version_and_kept_as_itself_in_a_playlist`,
  `a_version_chosen_for_a_song_is_kept_until_forgotten_and_goes_with_either_track`,
  `a_catalog_from_before_versions_were_chosen_keeps_its_tracks_and_gains_the_table`).
- **Finding higher quality versions of a playlist's songs: a higher quality copy held plays in the
  song's place at once, else a lossless one is wanted or downloaded, and the song, its file and its
  history stay as they are.** `replacements` (`replacing.rs`, `db/replacing.rs`): `track_id` the
  lossy track (primary, `ON DELETE CASCADE`), `release_track_id` the row its want fetches (`ON
  DELETE SET NULL`), `asked`. `Library::songs_to_better_in(playlist)` lists a playlist's whole files
  once each, in its order, as `Replaceable`s: every lossy song, and a lossless one only where a copy
  of higher `Quality` is held, each with the best such copy (`better_copy_held_for`: a lossless whole
  file above the song and the same song by `TheSong` or by recording, its versions held among the
  candidates), the release row the track holds, whether a replacement is `pending`; a song already
  playing a version no worse than the best held is left out (`plays_as_well_already`), so a
  playlist whose every song plays its best lists nothing. The window offers it on every playlist,
  the binary's `--lossy` and `--replace-lossy` and MCP's `playlist_lossy_songs` and
  `replace_lossy_songs` read it (`a_playlists_lossy_songs_are_listed_once_each_with_the_lossless_copy_held`,
  `a_song_playing_a_lesser_copy_is_offered_the_best_and_one_playing_the_best_is_not_listed`).
  `Library::replace(chosen)` moves no file, so it takes no `Walk` and runs beside any pass
  (`a_replacement_is_kept_while_another_pass_walks_the_tree_since_it_moves_no_file`). **No file is
  looked at under a connection**: it reads each row's whole file (path, `vault_path`, whether
  lossless, `file_size`, `modified`), looks for each lossless file or its vault object with no
  connection held (`Evidence::weigh`), so a stalled mount never holds the only writer, then in one
  write weighs each row against that evidence, a row no longer the one read standing `Changed` and
  its tick passed over whole
  (`a_replacement_weighing_a_stalled_file_leaves_the_catalog_writable_meanwhile`,
  `a_copy_scanned_again_while_its_file_was_weighed_is_never_kept_beside_the_song`): a track no
  longer the whole file it named is passed over; a held copy still a lossless whole file above it,
  its file there or its vault object there (`vault_path` under the open vault), is kept beside it (`replacing::kept_beside`: `chosen::choose`, then the
  replacement and its want go); a lossless track is never wanted or kept, only given a held copy of
  higher `Quality`; else a release row the track still holds is wanted (`INSERT OR REPLACE` into
  `replacements`, then `elsewhere::rearmed`, which clears `offered`, `tried` and `misses` of a
  standing want so a lossy delivery that once answered it is not taken as the answer, and keeps its
  `refused_offers`, unlike `want_in`); else it is `unmatched`. `Replacing` counts `beside`,
  `wanted`, `kept`, `unfiled` and `unmatched`
  (`a_lossy_song_with_a_lossless_copy_held_plays_it_by_default_and_keeps_everything_it_had`,
  `a_lossless_song_plays_a_copy_of_higher_resolution_and_never_one_alike`,
  `two_lossy_copies_of_one_song_both_play_the_one_lossless_copy`,
  `a_vaulted_lossy_song_plays_its_lossless_copy_and_keeps_its_file_and_object`,
  `a_lossy_song_is_not_replaced_by_a_lossless_copy_whose_file_is_gone`).
  **Dismissing a replacement's want cancels it**: `unwant` deletes the `replacements` rows naming the
  want's release row in the same write, and the lossy song stays
  (`dismissing_a_replacements_want_cancels_it_and_leaves_the_lossy_song`).
  **Whether a service holds a lossless copy is asked, never fetched**:
  `Library::look_for_replacements(providers, rows, LookingFor)` asks
  `Providers::without_last_resorts` about every row that `can_be_looked_for` (no lossless copy
  held, not pending), in `WANTS_ASKED_AT_ONCE` lanes (`resonate-looking` threads) sharing one
  `Away`. A song paired with a release row is asked by that row's identity (`row_asked`; a want of
  that row lends its refused and forgotten offers, declined as the poll declines them); **a song
  matched nowhere** (a YouTube Music keep, whose file names only a title, an artist and an album)
  is asked by its own tags (`identity_of`: title, artist, length, no code), so a provider's
  named-alike rule decides, as the window's *Find another version* does. No offer is opened, and
  one whose extension names only lossy sound (`NAMED_ONLY_FOR_LOSSY_SOUND`,
  `offered_for_lossy_sound`) is declined, so the provider after it is asked. Each row is told a
  `Looked`: `Offered { by, at }` (the provider and location of the offer the race took; with a
  recording its offers are kept as foresight, so a want asked within `FORESEEN_FOR` takes them
  without searching again), `Unoffered` (every provider heard, none offering) or `Unheard` (one
  refused, ran late or was away). The first two are kept in `replacements_looked_for` (`track_id`
  primary, the `release_track_id` looked for or NULL, `offered_by`, `offered_at`, `looked`), and
  `songs_to_better_in` reads one back as `Replaceable::looked` only while the track still holds that
  same row or none (`release_track_id IS ?`); `Unheard` keeps nothing, and a cancel heard mid-ask
  tells nothing. **A song matched nowhere is bettered by a keep**: `can_be_ticked` takes a row
  `offer`ed, and `replace` writes its `replacements` row with no release row, queues a
  `kept_songs` row for the offer's source and key (`kept_for`, the lossy song's title, artist,
  album and length) and ties the two in `replacements_kept` (`track_id` primary, `kept_id`), counted
  `Replacing::kept`; with no music folder to keep into it is `Replacing::unfiled` and nothing is
  written. The row is `pending` while that keep waits (`A_KEEP_WAITS_FOR_THE_SONG`). The keep pass
  (`providers.md`) takes such a row as kept for a song (`for_a_song`, `lossless_only`), asks its
  provider alone with no YouTube link, declines an offer named only for lossy sound as the look
  does, and refuses a lossy file (`filed::lossless`), giving the row up and leaving the song; the
  file is filed with the lossy song's own picture, else its album's cover (`picture_of_its_song`),
  since a service's lossless file carries none; once filed and scanned, `settle_replacements` finds
  the landed track (`THE_COPY_KEPT_FOR_IT`) ahead of the recording's copies and keeps it beside the
  song as for a want
  (`a_lossy_song_is_found_where_a_provider_offers_it_lossless_and_the_finding_is_kept`,
  `a_lossy_song_offered_only_lossy_is_offered_nowhere_whether_matched_or_not`,
  `a_look_a_provider_could_not_answer_keeps_nothing`,
  `a_song_matched_nowhere_is_found_by_its_tags_kept_from_the_service_and_plays_in_the_lossy_songs_place`,
  `a_song_kept_to_replace_a_lossy_one_that_arrives_lossy_is_refused_and_the_lossy_song_stays`,
  `a_song_kept_to_replace_a_lossy_one_is_never_downloaded_from_an_offer_named_for_lossy_sound`,
  `a_last_resort_is_never_asked_whether_a_lossy_song_is_held_lossless`,
  `a_catalog_from_before_lossless_copies_were_looked_for_keeps_its_waits_and_gains_tables`).
  **A replacement settles once its lossless copy is held, on evidence alone**:
  `Library::settle_replacements` reads, for each pending replacement, the track at its want's
  `offered` path and the tracks holding the recording MBID of the lossy track or of its release row
  (`awaiting`), puts the delivered one first and the rest best first (`Quality::best_first`), and
  keeps the first that `may_be_kept_beside`: the replacement still waits on a row of its own (its
  release row NULL, so only the lossy track's own MBID speaks for it, or held by the lossy track or
  by that copy), the lossy track is still a lossy whole file, the copy a lossless whole file other
  than it with its file there or its vault object there, and the two last alike within
  `LENGTHS_AGREE_WITHIN` where both lengths are known; the files are looked for between the reads
  and the write, with no connection held, and every pair is weighed again against the rows read and
  kept beside in one write (`kept_beside_on`), a pair whose row changed meanwhile left waiting
  (`a_settle_weighing_a_stalled_file_leaves_the_catalog_writable_meanwhile`,
  `a_copy_scanned_again_while_a_settle_weighed_its_file_leaves_the_song_waiting`); it then settles the versions kept (`settle_the_versions_kept`)
  and answers a `Replaced`, `beside` counting both. Nobody is watching, so a copy only named alike
  (`TheSong`) is never taken, nor a lossy copy offered, nor the delivery of a row another song now
  holds, nor a copy of the recording lasting otherwise
  (`a_replacement_whose_row_another_song_now_holds_is_never_settled_by_that_rows_delivery`,
  `a_lossless_copy_of_the_recording_lasting_otherwise_never_replaces_a_song_unattended`,
  `a_vaulted_copy_whose_object_is_gone_never_replaces_a_lossy_song`,
  `the_best_of_two_lossless_copies_of_the_recording_plays_in_the_lossy_songs_place`). It runs once
  a scan's `Walk` guard has dropped, never on a poll's lane: `scan::start` and `start_over_held`
  call the closure `Library::scan` and `scan_what_is_held` hand them (`settle_after_a_scan`, a
  failure traced at warn) after `drop` of the guard and only on an `Ok` outcome not `cancelled`
  (`replaced_after`), its `Replaced` becoming `ScanSummary::replaced`
  (`a_cancelled_scan_settles_no_replacement`). The poll's own scans (`pair_what_was_filed`,
  `scanned_and_paired`) start through `scan_leaving_the_replacements_unsettled`, so nothing is
  settled while other lanes run. With nothing waiting (`ANY_REPLACEMENT_WAITS`: no replacement and
  no version kept) it reads nothing more. It first calls `rejoin_the_replacements`: a replacement
  whose release row was landed again or whose match was forgotten (`land_release` and
  `forget_the_match` delete the rows, `ON DELETE SET NULL`), or whose row its track no longer holds
  (a rematch, *Place on a release…*), is pointed at the row its track now holds and that row wanted
  (`elsewhere::wanted`, `ON CONFLICT DO NOTHING`), and that row's want re-armed
  (`elsewhere::rearmed`) where its `offered` names the lossy track itself, so the lossy delivery that
  once answered it never answers the replacement
  (`a_replacement_rejoining_a_row_whose_want_delivered_the_lossy_song_wants_it_again`); one whose
  track holds no row is never deleted but left with a NULL row for every later rejoin to try again,
  so a settle landing between enrichment's land and rematch writes cancels nothing. Such a row is
  not `pending` (`songs_to_better_in` counts one only where `release_track_id IS NOT NULL`), so the
  listener can tick the song again and `replace` overwrites it (`INSERT OR REPLACE` on `track_id`);
  a copy holding the recording MBID still settles it. The song keeps its own release row and the
  copy its own (`a_lossless_copy_on_another_album_keeps_its_own_row_and_the_lossy_song_keeps_its_own`,
  `a_lossless_copy_delivered_for_a_replacement_plays_in_the_lossy_songs_place`,
  `a_lossless_copy_holding_the_same_recording_plays_in_the_lossy_songs_place`,
  `a_lossless_copy_named_alike_alone_never_replaces_a_song_unattended`,
  `a_lossy_copy_offered_for_a_replacement_is_never_taken_for_it`,
  `a_replacement_whose_release_is_landed_again_rejoins_the_row_its_song_now_holds`,
  `a_replacement_whose_match_is_forgotten_waits_unpending_and_rejoins_once_matched_again`,
  `a_lossy_song_matched_on_musicbrainz_is_wanted_and_waits_while_one_with_neither_is_counted_unmatched`,
  `a_lossy_song_a_want_once_delivered_is_wanted_again_with_its_offer_forgotten_and_its_refusals_kept`,
  `a_catalog_from_before_lossy_songs_were_replaced_keeps_its_rows_and_gains_the_table`).
  The phones' half is `mobile.md`'s *Higher quality versions of a playlist*.
- **Music filters narrow listings, keep the catalog whole.** `MusicFilters` = supported extension
  selection + `MinimumLength` bounded to ten minutes. `Library::filter_music` sets it for this
  opened catalog (the binary fills it from config before any listing), drops the suggestion
  cache and, where the filters differ from those held, moves `catalog_revision`, since every
  listing and count it narrows reads otherwise
  (`the_catalog_revision_moves_when_the_music_filters_change_and_only_then`). Track listings and measurements apply it before ordering and paging; albums, artists, their
  counts and search follow. Extension is matched against the file suffix, case-insensitively; a cue
  row has its backing file's extension and its own duration. Zero = no duration condition (unknown
  lengths kept); positive requires a known length at least as long.
- **A hidden track is kept and only stepped past.** `tracks.hidden`; `Library::hide_track` sets it
  either way, answers whether it moved. Row, file, plays, playlists, favourite stay; a scan never
  touches the column. `scoped` adds `tracks.hidden = 0` beside the best-copy term; album and artist
  counts and `holds_a_best_copy` weigh it alike, and the albums and artists panes' search
  (`narrowed_onto`) matches shown best copies alone, by the same terms. The counts are built per
  query from the music filters (`album_columns`, `artist_columns`, `a_shown_copy`); the count sorts
  order by their `shown_tracks` and `shown_albums` result columns. `Library::hidden_tracks` lists the hidden rows by title, counted apart, off the partial index `tracks_hidden`, and `show_every_hidden_track` clears every one in one statement (`the_hidden_tracks_are_listed_by_title_counted_past_the_list_and_shown_again_at_once`). `is:hidden` is a `Shape`; a search *insisting* on
  it (a clause of that one alternative, not denied) lifts the visibility term
  (`Clause::insists_on`); `-is:hidden` or an alternative beside it lifts nothing.
- **A blank tag names nothing.** An `ARTIST`, `ALBUMARTIST` or `ALBUM` that is empty or only
  whitespace (yt-dlp writes them so) is read as absent by `store::apply` (`stated`), so such a file
  joins no album and bills no artist rather than making an album and an artist with no name; the
  value itself is kept as the file spells it where it says something
  (`an_album_and_an_artist_a_blank_tag_named_are_let_go_and_the_named_ones_stay`).
- **A track names its album every way it can and joins the album the first name finds.**
  `grouping_keys` answers a *run* of keys in precedence order. A MusicBrainz release id stands
  alone. Otherwise: an `ALBUMARTIST` the tagger wrote, on anything not flagged a compilation = one
  name; the track's folder (`TrackRecord::sleeve`) another; `album_key(title, owner)` the fallback.
  A track joins the album the first of its names finds and lends it the rest, so `ALBUMARTIST`
  gathers discs the folders keep apart and a folder gathers an album its files bill to different
  owners. Every key but a release's carries the title, so nothing gathers two albums not called the
  same. Two of a track's names finding *different* albums: first wins, no merge. Tracks of one album
  disagreeing on album artist: the album keeps none; `Album::artist_count` lets a pane draw *Various
  artists*.
- **A sleeve is a folder made to hold an album, not simply the parent.** `scan::sleeve` answers
  `None` for a track directly in a root (a dumping ground); the third tier falls back to the track
  artist. A folder named `CD2`, `Disc 3`, `disk-01` is one disc of a set and answers with its
  parent.
  - **A record filed loose in a root is gathered once the scan has written it.**
    `loose::gather_the_loose` runs after the prune on every walked root where the scan wrote a row
    (weighing only albums titled as one the scan wrote into, `Weighed::TitlesWrittenAt`, unless it
    removed one, `Weighed::EveryAlbum`): albums whose tracks all sit in that root and whose keys are
    all fallback tier, grouped by lowercased title, gather via `enriched::gather` only where
    `one_record` says the numbering makes one (every track numbered, no disc and number taken twice,
    years and declared `TRACKTOTAL`s agreeing, no more tracks than a declared total). Two *Greatest
    Hits* each numbered from one stay apart.
- **Disc words.** `SPELLINGS` (`cd`, `disc`, `disk`, `disque`, `disco`, `dysk`, `platte`, `schijf`,
  `skiva`, `диск`): shortest remainder wins (`disc` prefixes `disco`); `Discovery` stays an album
  (no separator). `scan::disc_in_folder` also reads numbers in words (`Disc One`, `Second Disc`, to
  99; word forms need a separator, digits don't) and, via `numerals.rs`, French, Spanish, Italian,
  German, Dutch and Portuguese cardinals and ordinals composed as that language writes them
  (`ELSEWHERE`, built once; `numerals::plainly` folds through `folded_letters`); languages are not
  told apart. `{disc}` in an organise layout reads such sets via `organise::disc_of`. A set scanned
  as `Second Disc` is keyed by that folder until rescanned.

- **`album_keys.key` format**: changing it means a rescan; `ORPHANS` removes albums nothing points
  at. Every key is NFC-composed (`store::composed`) after lowercasing; a change to the composition
  creates `album_keys_composed_wanted` and `store::compose_the_album_keys` (in `Library::build`)
  rewrites every stored key once.
- **Albums proving to share a release are gathered; both keys name the survivor.** A release id the
  *pass* finds arrives after grouping, so a rip split over two folders can hold one release in two
  albums. `gather_under` (in `land_release`, before wants are read) finds other albums with that
  `mbid` or named by `release_key`; `gather` moves their tracks, release rows, *keys*, refused
  releases to the survivor, fills what it lacks (cover, year, declared count, sort name, favourite),
  keeps the owner only where the two agree, deletes the other. Keys move, not rewrite, so the next
  scan finds each folder's old key in `album_keys` naming the survivor. Nothing joins on a key
  (`tracks.album_id` is the only membership).
- **An album takes the cover and year any track carries, not the first's.** `Cache::covered` holds
  albums holding a picture, so `store::owe_a_cover` is asked per track until one lands. A file's
  picture (`cover_source = 0` or `cover_path`) is never replaced by the archive's
  (`CoverSource::Archive`, 1), which is replaced by a file's. **A thumbnail isn't deliberate**:
  where `store::betters` finds the archive picture's shorter side at least twice a file picture's
  whose shorter side is under `A_SMALL_COVER_BELOW` (1000 px), the archive's stays. The bar is 1000 px, not a thumbnail's 300, because a phone draws a cover across its whole screen and a high-density desktop at twice its points; `BETTERED_BY_AT_LEAST` stays 2, so the archive's 1200 px front takes a 500 or 600 px picture's place and a 700 px one stays (a file's picture is deliberate unless clearly outgrown). A cache hit whose
  album has no year runs `fill_year`. `store::year` reads separator-less dates (`19750601`).
- **A file's picture is learnt on the open its tags came off; the picture is read after the commit,
  outside the write lock.** `probe_scanned` returns `Scanned { info, carries_a_picture, packets }`.
  Inside the batch's transaction `store::owe_a_cover` reads nothing: it notes `(album, path)` in
  `Cache::owed_covers`; once the batch commits, `OwedCovers::read_through` opens the owed files
  with no lock held, through the sources the songs were read by (`Sources::local()` for a scan), and
  `store::land_covers` writes them in a second short transaction, weighing the archive's picture and
  the album's standing again.
- **`Library::read_unwalked` reads songs a scan cannot walk**: files named under a root, opened
  through the `Sources` given (the UI lab's synthesised songs, `lab.md`), each read and committed as
  a scan reads one and the root registered, with no walk, stat or watch and nothing created on disk
  (`songs_held_on_no_disk_are_read_into_the_catalog_through_the_sources_given`).
- **A play is a count, a date and a row.** `Library::track_played` writes in one transaction
  `tracks.plays` stepped, `tracks.played` set, one `listens (track_id, at)` row. `listens` has
  `tracks(id) ON DELETE CASCADE` and `configure` sets `PRAGMA foreign_keys = ON`, so forgetting a
  root takes its plays (else a reused `tracks.id` re-attributes an orphan). History is what
  `plays:@` narrows on; count is what a pane draws. `SortOrder::PlaysThisMonth` (`sort` code 9)
  ranks by correlated `count(*)` of listens in the last thirty days, `tracks.plays` tie-break.
  Playlist twin: `playlist_plays`, a row per play a playlist was loaded for; no cascade from the
  playlist row (`undo.rs` re-creates a playlist); the history span ages it. SQLite reuses a
  discarded playlist's id, so `playlist::created` and the sync's `synced::made` clear `playlist_plays` and `playlist_sources` (a link a removal kept for undo) under the new id (`a_playlist_a_sync_makes_inherits_no_link_from_a_deleted_one_whose_id_it_takes`).
- **Moved files are followed, not forgotten and refound.** A hand rename/move (not `organise`) =
  gone-file row + unnamed file. `moves::follow_the_moved` (before the prune) pairs a whole-file row
  (only row at its path, file missing: **a file stands only as spelled**, `Spelled::stands`: the path
  opens and every component is listed in its folder under exactly that name, so a file or folder
  renamed only in case on a volume that folds case is gone from its old spelling and follows its
  history to the new one, `a_row_renamed_only_in_case_is_gone_though_the_old_spelling_still_opens`) with an arrival alike in `file_size`, `duration`,
  `codec`, `tagged_title`, `tagged_artist`; among several alike, `moves::told_apart` scores paths by
  names shared from the end and pairs only where each is the other's one best, sharing at least the
  file name. **Leftovers: by sound.** `pairs_by_sound` pairs rows sharing a `Sound` (exact decoded
  frames, codec, rate, channels), each the *only* row on its side with it, agreeing on tagged title,
  tagged artist or file name. **No name agrees: the packets decide.** The scan digests the first
  `PACKETS_DIGESTED` (48) coded packets (FNV-1a) into `tracks.packets` (taggers rewrite what
  surrounds the audio, never a packet). **Moved before the scan could read it: the print decides.**
  A gone row whose study kept a Chromaprint pairs with the one new row of its sound where
  `resonate_analysis::print` writes the same print; decoding is only for rows a unique sound leaves
  unnamed, never in a transaction (`moves::to_be_heard` notes the paths on a read connection, the
  scan decodes lock-free, `follow_the_moved` pairs in the write). A pair goes through
  `organise::files_moved` (the old row takes the new path and keeps its id, so plays, listens,
  favourite, enrichment, vault object, playlist rows, kept lyric and queue row follow). **Each old
  row is first refreshed from the arrived one** (`moves::refresh_from_the_arrival`, a pair's
  `followed` ids: one for a whole file, every cut of a file a sheet cuts; the upsert's own retag and unchanged rules over the file's columns: size, mtime, tags, sort
  names, the advisory (`explicit`) and the frames the probe walked (`walked`), the names and ids an
  answered row keeps unless the file was retagged:
  `a_followed_move_takes_the_advisory_and_the_frames_walked_the_arrival_was_probed_with`), and indexed again
  after `settle_the_album` (`store::reindex_the_track`), so a file retagged as it moved is found by
  its new names (`a_file_retagged_past_every_name_as_it_moved_is_followed_by_the_packets_its_scan_digested`);
  `settle_the_album` gathers into the old album via `enriched::gather` when the new folder's album
  holds nothing else and every moved row came from one album. **A cue track whose `INDEX 01` moved
  is the row it was** (`store::follow_a_cut_that_moved`, carrying its dependents, `CUT_FOLLOWERS`; a playlist entry's `span_frames` follows the track's on every upsert, `entries_follow_the_length`);
  **a file a sheet cuts is followed whole** (`cuts_moved`: same size, codec and cuts, every row
  refreshed and reindexed, so a sheet edited as the file moved gives its new titles;
  `a_file_a_sheet_cuts_moved_as_its_sheet_was_edited_takes_the_titles_the_edited_sheet_gives`). `ScanStats::moved` counts rows followed;
  `added` leaves out those that arrived in this scan (`Followed::arrived_in_this_scan`).
  **An arrival waits to be weighed until a whole reconciliation has settled it.** Every row a
  scan's batch inserts is noted in `unsettled_arrivals` in that batch's transaction
  (`moves::note_the_arrival`); a row noted there and reached by this scan (`seen` is not this
  scan's unreached mark) is an arrival, whatever scan wrote it. A completed pass that walked every
  root that is there settles the arrivals of its roots (`moves::settle_the_arrivals`, in the
  transaction that follows the moves); a pass walking fewer roots, a cancelled one or one whose
  write fails settles none, and an arrival paired goes with its row by the cascade. So a scan
  stopped after writing the arrival, or the watch's walking only the root a file moved into,
  leaves the arrival for the next scan to pair, the old row keeping its id, favourite, listens and queue place
  (`a_file_moved_as_a_scan_stopped_short_of_following_it_keeps_its_row_favourite_listens_and_queue_place`,
  `a_file_a_sheet_cuts_moved_as_a_scan_stopped_short_of_following_it_keeps_every_rows_identity`,
  `a_file_moved_into_a_root_the_watch_scanned_alone_is_followed_by_the_next_scan_of_every_root`,
  `a_file_a_sheet_cuts_moved_into_a_root_the_watch_scanned_alone_keeps_every_rows_identity`).
- **The count is the catalog's; a rescan leaves it.** `tracks.plays`, `tracks.played` are absent
  from the upsert's `DO UPDATE SET`. `Library::track_played` answers `None` where a non-local
  location has no row, **but the play is kept against the path.** `unheld_listens` holds path, span
  start, moment, time heard, and for a listen a deletion took off its row what it was (`listen_id`,
  `elsewhere`, `origin_device`, `origin_id`; NULL, 0 for a play counted with no row). **A song
  played in place is counted there under its URI** (`played_in_place`: any location that is not a
  path, span start 0), so its plays and time are in `statistics` and `listening_by_day` without
  pretending it is a row: no row's path is a URI, so `credit_the_unheld` never takes it, and no
  service is told it (`a_song_played_in_place_counts_as_a_listen_against_its_uri_and_never_as_a_row`);
  it is never a favourite of the catalog's (the service's own mark is `providers.md`'s);
  `history::credit_the_unheld` runs after the prune of every completed scan, whatever it added, so
  a song a cancelled scan wrote back is credited by the next scan that completes, once
  (`a_song_back_in_a_scan_cancelled_partway_is_credited_its_listens_once_by_an_unchanged_rescan`),
  and returns once none of the unheld names a row; its count updates only the tracks the join of
  `unheld_listens` to `tracks` names, by id, since SQLite does not turn an `UPDATE`'s `EXISTS` into
  a join (`the_credit_counts_only_the_tracks_an_unheld_listen_names`,
  `an_unheld_listen_whose_track_arrived_is_counted_on_it_and_the_others_wait`): a play whose
  path and start now name a row becomes a `listens` row stamped when heard, **under its own id where
  that is free and with its origin**, so a listen already told to devices and services stays at or
  behind their marks and one credited from elsewhere stays `elsewhere` (one whose origin a credit
  meanwhile landed again is dropped, not counted twice); the row's `plays`, `played` follow. `Counted` carries a `Listen` (`Held` or `Unheld`);
  `Library::listened` spends either; the history span ages unheld plays too. **An unheld listen's
  handle outlives its credit**: `unheld_listens.id` is `AUTOINCREMENT`, so an id a credit freed is
  never handed out again, and `unheld_credited` notes the `listens` id each credited (or dropped)
  unheld row became, its row going with that listen; `history::spent` spends an `Unheld` handle on
  its row, else on what the note says it became, so a song credited by a scan while it plays keeps
  the time heard after, and a `Held` handle on its `listens` row, else on the `unheld_listens` row
  that kept it as `listen_id`, so a song deleted while it plays does too
  (`a_held_listen_whose_song_is_deleted_mid_play_is_still_spent_and_survives_a_restore`,
  `an_unheld_listen_credited_mid_song_is_still_spent_and_never_spends_a_later_one`,
  `unheld_listens_kept_before_their_ids_were_numbered_keep_them_and_never_hand_one_out_again`). `plays:`, `played:`
  narrow on the two columns; `SortOrder::Plays`, `Played` order on them, so *Top 25 most played* is
  a saved query.

- **What another device sent is written without an undo step and never told onward.**
  `synced.rs` serves the sync seam (`sync.md`): list playlists read as recordings (an unscanned row
  reads as none), written whole with `modified` moved past any undo step and the steps dropped
  (`undo::overtaken`, also for steps whose name the arrival now holds), a taken name given the first
  free `NAME (N)`; favourites and recordings resolved by MBID, else the `title_words` of artist, title
  and album with lengths within 2 s, the first best copy; a remote listen is a `listens` row
  with `elsewhere = 1` and the `origin_device` and `origin_id` it came from, unique together, so
  crediting one twice changes nothing and counts nothing (counted in plays and statistics, passed over by `THE_LISTENS_AFTER` and by
  `listens_to_sync`, which stops at the first listen not yet settled: one whose count or last heard moment, `max(at, began + heard)`, falls inside `LISTEN_SETTLES_AFTER` (15 minutes; `settle_listens_after` moves it for a test), since the engine raises `heard` every `TOLD_EVERY` while the song plays and the remote credit is `INSERT OR IGNORE`, so a listen sent mid-song would count short on every device for good: `a_listen_still_being_heard_is_offered_only_once_it_has_settled`). **A saved query is read and
  written as its text, order and reading codes and row cap** (`synced_queries`, `write_synced_query`:
  a taken name aliased like a list's, a query written over a list made anew, an unknown code
  `None`; `a_saved_query_is_read_with_its_text_and_written_on_another_catalog_to_be_asked_there`).
  **What a lookup or study learnt is shared as an answer** (`answers.rs`, `sync.md`): kept words
  and current studies of whole files read out in `at` order, and releases landed exactly, taken back
  only where the recording is held strictly (words, a release: weighed again by the strict rule and
  landed through `land_release`; a release is found through any of its tracks held strictly) or the
  copy is the same file by packets digest, length and rate (a study). **A cover is shared by release
  id, device to device** (`covers_wanted`, `cover_to_share`, `take_shared_cover`): it lands as an
  archive cover (`CoverSource::Archive`, through `land_archive_cover`, so never over a held picture
  and a file's later replaces it) on every album of that id holding none. **A Lyricsfile is shared by
  recording, device to device** (`lyricsfiles_wanted`, `lyricsfile_to_share`, `take_shared_lyricsfile`):
  it lands through `sung::keep` on the copy holding the recording strictly, never over a Lyricsfile.
  `Library::synced_revision`
  counts these writes, which `data_version` cannot see; `catalog_revision` adds every other writer, and where the writer connection is busy it keeps the last `data_version` it read (`written_elsewhere_or_last_seen`), so a busy-to-idle step moves nothing unchanged.

## Enrichment

- **A reference's answer lands beside what the scan read, in columns the scan never rewrites.**
  Artist, album and track rows carry `mbid`, the two clocks `asked`/`answered`, `asks`, and their
  profile or release columns; beside them `release_tracks`, `release_media`, `artist_genres`, link
  tables `artist_links`, `album_links`, `release_track_links` (codes via `store::relation_code`,
  `service_code`; a later build's code is `Error::UnknownLinkCode`), `artist_releases`, `wants`,
  `lyrics_kept`. Scan upserts touch only the ids, the two `tagged_` columns and what tags *declare*
  of a release (`barcode`, `catalog_number`, `label`, `albums.tagged_tracks` from `TRACKTOTAL`), all
  `coalesce`d (`fill_artist_mbid`, `store::Declaration`, `fill_declared`) so a file dropping its
  barcode leaves the held one. `tracks.mbid`, `artist_mbid`, `release_track_mbid`, `isrc` come from
  tags where the file names one and are kept where it names none unless retagged, since lookups also
  *find* them. An *answered* row with unchanged file (size, mtime, sheet mtime, span) keeps all four
  plus `track_number`, `disc_number` whatever the file says (the one write replacing a file's value
  is a listener taking the name its audio was heard as, `analysis.md`). A rescan leaves every other
  enrichment column where it stood; the retagging rule below is the only scan write of
  `tracks.answered`. `asking_albums` hands `catalog_number`, `tagged_tracks` and the owner's
  `artists.mbid` to `AlbumToAsk` beside the barcode. **`AlbumToAsk::tagged_tracks` is the album's
  whole declared count, read off each file's own `tracks.track_total`** (`enriched::declared_whole`),
  not `albums.tagged_tracks` (the first file's, kept as the fallback for a row not yet reprobed): a
  taggers' `TRACKTOTAL` is a disc's count on a set, so the per-disc maxima add up (12 + 10 = 22),
  unless a later disc's numbers do not restart at 1 (numbered straight on: the largest declared is
  the whole).
  (`a_set_declaring_its_track_count_a_disc_at_a_time_is_asked_after_as_the_whole_it_adds_up_to`)
  (`a_rescan_leaves_every_enrichment_column_where_it_stood`)
- **`tagged_title`, `tagged_artist` are what the *file* was read as: how a rescan tells retagging
  from identification.** Enrichment writes `tracks.title`, `tracks.artist` like the scan. The upsert
  keeps an answered row's `title`, `artist`, `artist_id` where both `tagged_` columns return
  unchanged, takes the file's where either moved and sets `answered` to `NULL` so the row is asked
  again; never-answered rows take the file's. They hold what `scan::name_from_stem` left in the
  `TagSet`: `tagged_title IS NULL` means neither tags nor file name said anything. `stem::read`
  takes a leading number as track only where punctuation parts it (`03.`, `03 -`, `7)`, `003_`) or
  it is padded; such a number is a guess, marked `tracks.numbered_by_its_stem`: a lookup's seat
  number replaces it (`land_recording`) and `TRACKS_TO_TAG` reads it as no number; an unpadded
  space-parted number is the title's (*99 Luftballons*). **A name the file's *name* gave is not a
  tag; renaming is not retagging.** `tracks.named_by_its_stem` says the scan took title or artist
  off the stem; `store::RETAGGED` is the one reading of *the file said something else* every upsert
  column weighs. `store::index_row` is shared by scan and `land_recording`, so a corrected title
  reaches `tracks_fts` at once; the upsert answers the names it *left* on the row.
  (`a_rescan_keeps_an_answered_tracks_names_unless_the_file_itself_was_retagged`)
- **The seam is `Reference`; `Library::enrich` walks it.** It speaks `Mbid` (dashed lowercase, else
  `resonate_core::Error::NotAnMbid`) and `Isrc` (twelve characters, upper-cased, dashes stripped,
  else `NotAnIsrc`), both in `resonate-core`. `reference.rs` carries the vocabulary (`Release`,
  `Medium`, `ReleaseTrack`, `Credit`, `Wording` (`Phrase`/`Words`), the `*Asked`/`*Match` pairs,
  `Recording`, `ReleaseGroup`, `ArtistProfile`, `Discography`, `StreamAsked`, `LyricsAsked`,
  `LyricText`) and `LookupOp`, every thing a service can be asked (including `LookupOp::Biography`
  for `Reference::artist_biography`, defaulted to `Ok(None)` so local/offline implementations need
  not fetch summaries). `Album` also reads `albums.kind` so release types (*Album*, *EP*, *Single*,
  *Compilation*) filter and group an artist's discography; `Library::artist_totals` reports total
  `listened` time (`listens.heard`) and `favourites` count alongside track/album counts,
  `Library::artist_top_tracks` ranks an artist's held tracks by plays (then favourites, recency,
  title) with their album title (`ArtistTopTrack`), and `Library::similar_artists` ranks other
  library artists by shared `artist_genres`
  (`an_artists_top_tracks_and_totals_reflect_listens_and_favourites`,
  `similar_artists_rank_by_shared_genres_and_exclude_the_artist`). `Reference` answers `Option`s and
  `Vec`s, nothing about how reached; `resonate-online`'s `Online` is the one implementation and only
  the binary reaches it behind `online`. `enrich.rs` is the pass: a `resonate-enrich` thread behind
  an `EnrichHandle`; `EnrichProgress` counts outcome by outcome and answers `is_cancelled` between
  requests; `EnrichSummary` carries stats, whether cancelled, and `stopped_by`, a `Stopped` saying why the
  reference ended it (`Unreached` and `RefusedInARow` with the `LookupOp`, `Offline`, `Metered`), so
  the window, the CLI and MCP tell a shut gate from an unreachable service
  (`a_pass_a_shut_gate_or_a_switched_off_network_ends_says_so_and_not_unreached`). **The pass tells what
  it did outcome by outcome, one counter each** (`EnrichStats`, snapshotted while it runs and
  carried in the summary): per album asked, matched to a release, to a release group alone, with
  no strict match, left alone as a release the listener refused; per track, identified by each
  `Route` (ISRC, recording id, search, fingerprint) or with no strict match; per artist answered
  or with no exact match; covers and portraits fetched or none to be had; lyrics kept or none held;
  plus the studies' counts and `refused`. **A refusal is not a miss**: `no strict match` counts
  only where `Pass::fruitlessly` says `Missed`, so a service refusing is `refused` and nothing
  else. `outcomes.rs` is the one list (`Outcome::ALL`, each with `key`, `label` and `Section`, the
  label and the section's title said through `words/en/outcomes.ftl`;
  `EnrichStats::of`, `told_by_section`): the CLI, MCP and the window read it, so a counter added
  without an `Outcome` fails the exhaustive `of`, and one with two fails
  `every_counter_is_one_outcome_and_every_outcome_one_counter`. A metered connection is no counter:
  the gated client answers `Error::Metered` (Online off, `Error::Offline`), which ends the pass as
  `Stopped::Metered` (`Stopped::Offline`). Game Mode ends nothing: the pass waits for the game. `EnrichOptions`:
  `refresh`, `at_most` (caps albums, tracks, artists each), `sought`, `studies`, `lyrics`,
  `breadth`. **`Breadth::TheSong` is one song's pass**: its album asked again whatever its clocks
  say (`album_to_ask`; a song its album answers for is paired, so not asked alone), then the song
  where still unpaired and its artist, both as under `refresh`, its lyrics and a study only where
  due; no rematch batch, no songs learnt, no unheld covers, and it neither marks nor clears an
  unfinished pass (`note_began`), so a whole pass left unfinished is still carried on. Its
  `EnrichStats` are that song's alone, which the window reads into what came of it
  (`a_song_looked_up_alone_is_asked_at_once_though_asked_in_vain_and_nothing_else_is`,
  `a_song_on_an_answered_album_is_looked_up_through_its_album_again`).
  Rematch-only albums go first; the rest is one queue of `Ask`s walked in order, albums first
  because a landing album retires every track under it. `tests/passes.rs` and its neighbours drive it via the suite's `Fake`
  (`tests/support/fakes.rs`) that can fault on a chosen call; the online crate proves its mapping over captured fixtures,
  reaching services only under `RESONATE_ONLINE_TESTS`.
- **Both catalogs' passes walk through `walk.rs`, so the queue, the seeks and the picture readers
  are written once.** The desktop's `Pass` and the phones' (`resonate-mobile`'s `enrichment.rs`) each
  fill a small `Walker` (`goes_on`, `named_by` for what a seek names, `still_due`, `lifted`, `ask`)
  over their own catalog and run the one `walk` over a `Queue` (asks keyed, each key asked once a
  run: `Queue::is_spent`) and a `Seeks`; the lyric readers walk the same way. `Readers` is the pool
  of picture threads behind a bounded channel (`PICTURES_WAITING_AT_MOST`, 64), `Reads` what each
  thread does with a picture and after it; `Readers::hand` gives a picture back where no reader
  runs, so it is fetched on the spot, and `Readers::waiting` counts what is still in hand (the
  phones' tail waits on it). `PERFORMERS_WEIGHED_AT_MOST` is the one cap on an album's performers.
  Held by `walk.rs`'s tests (`what_was_sought_is_lifted_to_the_front_and_the_newest_leads`,
  `what_has_been_asked_already_is_left_where_it_is_and_never_asked_twice`,
  `every_picture_handed_over_is_read_once_and_none_waits_once_the_readers_rest`).
- **A picture is fetched beside the pass, never in it.** The desktop runs `PICTURE_READERS` (4)
  `Readers` of `Picture`s (cover, release group's cover, unheld release's cover, portrait), the phones
  one; `Pass::want` is the whole of asking; `Readers::rest` joins readers before the summary. The archive and Wikimedia Commons are not MusicBrainz and
  `Client::pace` keeps a slot per host, so a picture costs the pass only the handover. An
  unfetchable picture is a warning plus a `refused` count.
- **What a listener just reached for is asked next; a seek is spent once.** `Sought` holds a
  `Seeks` shared with whoever started the pass (`Sought::album`, `Sought::artist`); `walk` drains it
  at the top of every queue turn and lifts the named ask to the front of what is *left*, the newest
  seek first. A seek naming nothing the queue holds is *read back* (`Library::album_if_due`,
  `artist_is_due`) and put at the front where still due. What the pass asked *this run* is never
  asked again (`Queue::is_spent`). `LibraryModel` holds one `Sought` for the
  window's run. `LibraryModel::select` seeks the album and its owner; `ask_about_what_is_drawn`
  seeks every album the drawn tracks belong to, then the artist (last pushed is first asked).
- **An artist's row is read when asked, not when the queue was built.** `Ask::Artist` carries an id,
  `Library::artist_to_ask` reads the row, so the `artists.mbid` `Pass::credits` wrote while a
  *later* album landed is what `profile_of` sees. **An artist the pass brings into the catalog is
  asked before it ends**: `Pass::run` re-reads `artists_to_ask` once the queue is walked until
  nothing new is due; a capped run (`--albums`) does not.
- **`asked`, `answered` are the two clocks, `asks`, `refusals` the columns they are read with,
  `Waits` the three waits in one value.** `due_again` writes the clause per table alias. Due: never
  asked; asked, unanswered, longer ago than the wait its `asks` earned; answered over
  `REFRESH_AFTER` (30 days) ago and not asked in vain since; or anything under `refresh`. A landing
  zeroes `asks`, `refusals`, so a row carrying either since its answer is due only once
  `waited_its_turn`. `Waits` carries `retry_after`, `refused_again_after`, `refresh_after`; `WAITS`
  is this build's. Failures, via `Pass::heard`: `Error::Unreachable`, `Offline` and `Metered` end the pass
  and stamp nothing (`EnrichSummary::stopped_by` says which, the first naming the `LookupOp`); `Refused`, `Unreadable` count in
  `refusals`, stamp `asked`, carry on **until `REFUSALS_THAT_END_A_PASS` (10) in a row**
  (`Refusing`, `hearing.rs`, which the phones' pass holds too; any answer resets it; the tenth is
  `Error::RefusedInARow`, ending the pass, the row being asked unstamped). `TooLarge` is a refusal not counting toward the streak. An
  album, track or artist gathered or removed while asked about answers
  `UnknownAlbum`/`UnknownTrack`/`UnknownArtist`, which `passed_over_if_gone` logs and passes over.
  Any other error ending the pass cancels its progress and rests the picture, study and lyric
  workers first.
- **Fruitless asks back off; an answer resets.** `asks` counts stampings without answer
  (`Fruitless::Missed`); `due_again` waits `RETRY_AFTER` (24 h) × 2^(asks−1), capped at
  2^`WAITS_DOUBLE_AT_MOST` (5) = 32 days. `refusals` counts consecutive `Fruitless::Refused` asks:
  refused rows wait `REFUSED_AGAIN_AFTER` (1 h) × 2^(refusals−1) (`waited_its_turn` reads whichever
  count the last ask left). Landings write `asks = 0`; `store::apply` zeroes `asks`/`refusals` and
  nulls `answered` where a track's `tagged_title`/`tagged_artist` changed. `resonate enrich
  --refresh` reaches every row.
- **A running pass leaves a mark; next launch carries on.** The `enrichment` table holds one row
  (starting `refresh`) while a pass runs: `note_began` writes it, `note_finished` removes it when
  the queue ran out or the listener stopped. A pass ended by the reference (`stopped_by` `Some`) or
  never ended leaves it, read by `Library::unfinished_enrichment`; `LibraryModel::new` asks at start
  and carries on if the network is reachable. Headless, the binary's `carrying_on` does the same on
  both ways in (`resonate enrich`; scan handing over).
- **Release by tag or strict match, artist by tag or exact match; near miss writes nothing.**
  `Identified` = `Found` | `Group` | `Nothing`. `albums.mbid` asked directly, `None` → search,
  `Refused` ends the ask; a tagged `albums.release_group` held nowhere → `find_group` likewise.
  `top_release` takes `top_of` weighing `weighed_release` = `(agreed_owner, count_fits, year_agrees,
  score)`, lands only on `matches_strictly`: `agreed_owner` (score ≥ `STRICT_SCORE` 95 + the credit
  agrees with the owner by tagged id or name) and `count_fits` (`track_count` = `declared_count` =
  `tagged_tracks`, else rows held). Owner and score agree, count not, `group` present →
  `Identified::Group`; else `Nothing`. **No owner: weighed on performers**: `AlbumToAsk::performers`
  = distinct artists its tracks bill (≤ `PERFORMERS_WEIGHED_AT_MOST` = 32); `owned_by` agrees a hit
  credited to Various Artists or via `same_credit` to one of them; none billed: score and count
  alone. Artist: `Pass::profile_of` asks a tagged `artists.mbid` directly, → `find_artist` where the
  reference holds nothing; a hit must `matches_exactly`: `EXACT_SCORE` (100) + same name. A
  shortfall logs a debug record; the album/artist is stamped `asked` alone.
- **The strict rules are exported, so the phones weigh with them, not with a copy.** `Identified`,
  `Fit`, `top_release`, `top_group`, `closest_release`, `the_strict_recording` (the strict pick
  `Pass::take_match` makes), `best_recording`, `needs_its_releases_told`, `best_release`,
  `recording_asked` (the titled-enough test and the ask `Pass::by_search` sends), `release_asked`,
  `group_asked`, `REFUSALS_THAT_END_A_PASS`, `due_again` with `due_parameters` (the clause over
  `?1`..`?5` and the values it binds), `COVERS_ASKED_AGAIN_AFTER`, `PORTRAITS_ASKED_AGAIN_AFTER`,
  `A_SMALL_COVER_BELOW` and `betters` are public. `Pass` calls the same functions, so a rule changed
  here changes `resonate-mobile`'s pass too (`android.md`). **So is how an answer is heard**
  (`hearing.rs`): `Refusing::heard` reads a lookup's result into a `Reply` (answered or refused),
  counting `Refused` and `Unreadable` toward the run and ending it, `Refusing::fruitlessly` tells a
  refusal from a miss since a `RefusedBefore`, and `either_way` asks the phrase and then the words;
  both passes hold one `Refusing` and ask through `either_way`, so the stopping and the second
  wording are written once.
- **A rejected match is taken away, never landed again.** `Library::forget_the_match` records the
  album's release (group where landed as group alone) in `refused_releases`; clears the landing's
  writes (ids, release title, date, country, kind, disambiguation, `front_cover`, archive cover);
  removes release rows, media, links; `asked` → never. **Tracks revert**: each regains the
  title/artist its file gave, loses release title and any release-track id naming a removed row,
  returns to never asked, is re-indexed. A recording id or ISRC a release row stamped goes too (else
  the next lookup takes it as tagged); the row is marked `probe_again`. Label, catalogue number,
  barcode stay. `take_release`/`take_group` ask `Library::refuses` first and pass a refused id as
  `nothing_landed`; only the release is refused, not its group; gathering carries refusals to the
  survivor. **Choosing the pressing**: `Library::take_pressing` asks for the release, lifts any
  refusal of it for that album (`enriched::forgive`), lands via `enriched::land_release`, re-pairs.
- **Six ways to agree; `Spelling`'s derived `Ord` is the ranking.** `same_name`: `Marked`
  (`folded_title`s agree), `Stripped` (only `stripped_title`s), `Dequalified` (agree once
  `dequalified` strips a version qualifier from each end). `names_it` weighs a MusicBrainz artist's
  aliases alike (`as_an_alias` → `AliasMarked`/`AliasStripped`). `same_credit` answers `ById` above
  all where a credited artist's `mbid` is the tagged one. Rank `Dequalified < AliasStripped <
  AliasMarked < Stripped < Marked < ById`. `top_of` weighs `(Option<Spelling>, score)`: agreement
  beats none, better spelling beats worse whatever either scored, score decides between equals. A
  credit is weighed twice by `same_credit` (names joined as MusicBrainz bills them, and each artist
  singly), better wins. Only artist routes read aliases; `owned_by` and `matches_a_recording` use
  `same_credit`.
- **A version qualifier is a closed list; anything else names a different recording.**
  `VERSION_QUALIFIERS` (`resonate_core::titles`, shared with the providers' name match: *Album
  Version*, *Radio Edit*, *Explicit*, *Clean*, *Remastered*, *Bonus Track*, …) are what
  `dequalified` strips from a bracketed title's end; `a_dated_qualifier` adds a remaster with a
  four-digit year (*(Remastered 2011)* goes; *(Remastered by Ada)* stays). `(Live)`, `(Remix)`,
  `(feat. …)`, `(Acoustic)`, `(Demo)`, anything unlisted stay. Strips end-inwards, `( )` and `[ ]`
  alike, never leaving nothing. `bare`, the grouping key, strips only a `feat`, `ft` or `featuring`
  bracket (`credits_a_featured_guest`): *(With Me)* is part of a title, so `bare("Stay (With Me)")`
  keeps it, while `without_guests` also takes a `with` bracket off a title asked about elsewhere.
- **An album no pressing matches lands as its release group.** `Pass::album` reads four routes in
  order: `albums.mbid`, `find_release`, `albums.release_group`, `find_group`. `matches_as_a_group`
  weighs score and folded owner, **no track count**; it is also reached from the release search when
  the top hit is strict but for count and names a group. `settle_group` → `closest_release` answers
  a pressing and a `Fit`: `Exact` (`track_count` = `declared_count`), else `Wider` (smallest
  pressing with more tracks than the album), else `Narrower` (widest with no more); earliest dated
  among equals; `land_release` then runs on it. **A wider pressing every pressing of the group lays
  out alike is `WiderAndAgreed`**: `GroupRelease::discs` is each medium's track count (empty where
  any medium's is unknown), and where the album's files declare no total (`tagged_tracks`) and all
  the group's pressings carry one layout, no pressing's counts are a guess (stored `pressing_fit`
  3; `Fit::counts_agreed_by_every_pressing`). **The fit is kept**: `albums.pressing_fit` (NULL
  exact, `Fit::stored` otherwise) is written by every landing as its `enrich::Pressing` says:
  `Fitted` from `settle_group` (`Exact` from a strict release hit, a pressing the listener chose,
  `Library::land_release`), `AsHeld` from the album's own `albums.mbid` and a recording's release,
  which keeps the stored fit where the id is the one landed and is exact otherwise, so a refresh
  never turns a closest pressing into a match (`a_closest_pressing_is_kept_as_one_until_a_pressing_that_matches_lands`). Rows the rip lacks are release rows with no
  `track_id`, so `Album::missing` counts them and the Missing pane lists them. Only where no group
  pressing declares a count does `take_group` run `land_release_group`, deliberately thin
  (`albums.release_group`, `kind`, `date`, `year`, `disambiguation` coalesced; no `albums.mbid`, no
  `release_tracks`). Half an answer, so asking continues: `album_due` = `due_again` or
  (`HOLDS_A_GROUP_ALONE` and `waited_its_turn`). The archive is asked for a cover only in the pass
  that landed the release or its group, only where the album held none or a thumbnail
  (`wants_a_cover`).
- **Phrase first, then words where the phrase *landed* nothing.** `found_either_way` serves
  `find_release`, `find_group`, `Route::Search`: `Wording::Phrase` (fielded query), then
  `Wording::Words` (loose dismax) when weighing the first answer took nothing. A refusal is no
  answer: `found_either_way` returns a `Heard`, so a refused release search ends the album's ladder
  and stamps the refusal; a track's refused search still goes on to its fingerprint (another host).
- **Billed by the release where one landed, by tags until then.** `albums.title` = what the scan
  read, never rewritten by a landing (half of `store::album_key` and `sleeve_key`).
  `albums.release_title` = the reference's answer, written by `land_release` alone; the
  `album_title!` macro in `db/statements.rs`, `coalesce(a.release_title, a.title)`, is the billed title
  listings, sorts, wants and `organise` destinations read.
- **Landing a release is one transaction, pairing its rows a second.** `land_release` writes release
  columns, fills `year` only where the scan left none, stamps `answered`, deletes and reinserts
  `release_tracks`, `release_media`, `album_links`, `release_credits` (the release's credit in order:
name, join phrase, MBID; what a release shared with a paired device is weighed by, `sync.md`; a
group landing and `forget_the_match` clear it), writes each row's `release_track_links`. Wants
  under the album are read first (`wants_under`) and put back after. **A release row keeps every
  code of its recording** in `release_track_isrcs` (`WANTS_UNHELD` reads them into `Want::isrcs`,
  `providers.md`). `Carried` = what a want is put back *by*, most exact first: `Track`, `Recording`,
  `Seat` (`(disc, position)` **where the title's words still agree**); `want_again` lands exact ones
  first; a want whose track the release no longer holds is dropped. `rematch_release_tracks` pairs
  release rows with catalog rows in five passes, each taking only rows earlier ones left: recording
  mbid vs `tracks.mbid`; track mbid vs `tracks.release_track_mbid`; `folded_title` at its place;
  `folded_title` anywhere; place alone (missing disc = 1 only on a one-medium release). Title
  outranks place (else a pressing in another order stamped each file with its neighbour's ids). It
  writes `release_tracks.track_id` where pairing *moved* and answers how many moved
  (`EnrichStats::matched`); for every paired row it fills `tracks.mbid`, `release_track_mbid`,
  `isrc` by `coalesce`, guarded so re-pairing writes no `tracks` row. `AlbumToAsk::rematch_only`
  makes an album holding release rows rematch whether or not due, but `albums_to_ask` offers it only
  where `HOLDS_AN_UNPAIRED_ROW` or `HOLDS_AN_UNPAIRED_TRACK`; a pass rematches
  `ALBUMS_REMATCHED_PER_TRANSACTION` (64) at a time via `Library::rematch_each`.
- **A track is asked about in its own right.** A file with no `ALBUM` tag has `album_id = NULL` and
  was enriched by nothing. `Ask::Track` joins the queue between albums and artists: `tracks_to_ask`
  = `WHERE NOT IS_PAIRED AND due_again("t")` (index `release_tracks_by_track`);
  `Library::track_to_ask` re-checks `NOT IS_PAIRED` when asked, so a track an earlier album landing
  paired retires silently.
- **Four routes, most exact first; the first answer ends the track.** `Route::ALL` = `Isrc`,
  `Recording`, `Search`, `Fingerprint`; `Pass::track` stamps `asked` alone if none answers.
  **ISRC**: `recordings_of_isrc` answers a *list*; `best_recording` separates takes by length and
  answers with a `Certainty`: a lone answer is `Exactly` where lengths agree or either is
  unmeasured, `Nearly` where length disagrees but title agrees by some `Spelling`; several → those
  within `RECORDING_MAY_DIFFER_BY` (5 s), then closest, `Exactly`; a lengthless file takes none of
  several (nothing separates the takes). **Recording**: a `MUSICBRAINZ_TRACKID` is asked directly. **Search**:
  `find_recording` with title, length, `asked_with` (track's artist + mbid, else album owner's), and
  the album's billed title as `release` only where neither is known; weighed by
  `matches_a_recording`: `STRICT_SCORE`, title agreeing by some `Spelling`, credit agreeing via
  `same_credit`, length within 5 s. Refused before the request where `tagged_title` is missing
  **unless the file vouches for the rest**: `named_enough_by_its_file` lets a plain stem be asked
  when tags name an artist, length is measured and the stem `names_something` (≥
  `LETTERS_A_FILE_NAME_HOLDS_AT_LEAST` = 3 letters, not in `PLACEHOLDER_NAMES`: *Track 07* asks
  nothing); also refused where no artist, owner or album is known. A file naming no artist under an
  album naming one is asked as that artist's; under an unowned album, by the album's name.
- **A search answer says where the recording sits, so nothing is asked twice.** `RecordingMatch`
  carries credit and `RecordingRelease`s beside score, title, length; `into_recording` is what
  `take_match` lands, via `told_where_it_sits`: `/recording` is looked up only where the answer
  named no release, or (ISRC case) several with no kind between them (`/isrc` refuses
  `release-groups`, so `needs_its_releases_told` asks the recording whole wherever `meant_release`
  would otherwise choose by date alone). The search index carries a recording's releases and
  `isrcs`, so `coalesce(isrc, ?8)` fills the column: one request per track, not two.
- **What a lookup may overwrite is `Certainty`, a type, not a rule each caller remembers.**
  `Exactly`: a recording id the *file itself* named, or a named ISRC whose take is as long as the
  file. `Nearly`: text search, fingerprint, an ISRC whose
  only take is another length under the same title. `land_recording` reads it in one
  `CASE` per column: a name is filled wherever the file named none; a name the file *did* carry is
  corrected only under `Exactly`. `artist_id` follows the same `CASE` as the billed name. Everything
  else fills, never replaces (`track_number`, `disc_number`, `mbid`, `isrc`, all `coalesce`d),
  except `release_title` (the route's chosen release) and `artist_id` (repointed via
  `store::artist_named_in`). `asked`/`answered` are stamped in the same statement; its `RETURNING`
  is what `EnrichStats::named` counts and `store::index_row` rewrites `tracks_fts` from.
- **A track naming its release lands the album its own pass never reached.** `best_release` picks
  the release the row is filed under: album's `albums.mbid`, then a release whose `folded_title` is
  the album's, then `elsewhere::meant_release`. Album never answered (`TrackToAsk::album_answered`
  false) → `take_recording` goes on to `land_release`; already answered → the track stops at its own
  row.
- **The listener can place a held track on a release over the rule's choice.**
  `Library::recordings_of` (`enrich::recordings_to_place_on`) finds the recordings a track could be:
  the one it is identified as (`tracks.mbid`, else the release row it is paired with), else every
  recording its `tracks.isrc` names whose length agrees (the only one where it is alone, as
  `best_recording` weighs it), else the strict search on its title, artist and length, phrase then
  words; each is told where it sits as enrichment tells it. A guess is never offered. The menu lists
  each release beside the recording it is on (`releases_beside_their_recordings`, a release once,
  `in_the_order_worth_offering` within each), so `place_on` lands that recording
  (`a_track_with_no_recording_id_is_placed_through_its_isrc_and_else_through_a_strict_search`).
  `Library::place_on` lands the recording with the chosen release under `Certainty::Nearly`; a track
  under an album → the album then gets that release via `take_pressing`. A release the recording is
  not on → `false`, nothing written. The track menu offers *Place on a release…* wherever the
  reference is reachable.
- **The listener can treat a track as a recording a near search found.**
  `Library::recordings_like` asks `find_recording` in words, by the typed words (the track's title
  where none are typed, its artist only while the words are the title), with no length, and answers
  the best `LIKELY_RECORDINGS_OFFERED` (8) by score, weighed by no strict rule: the listener
  chooses, so nothing is a guess. `Library::take_recording` tells the chosen recording where it
  sits, lands it under `Certainty::Exactly` (the listener's choice corrects the names the file
  carried) on the first release `in_the_order_worth_offering`, and gives the track's album that
  pressing as `place_on` does
  (`a_song_is_offered_the_recordings_its_words_nearly_name_and_becomes_the_one_chosen`).
- **What a lookup wrote for one song can be forgotten.** `Library::forget_what_was_fetched_for`
  puts the track's title and artist back to what its tags said (`tagged_title`, `tagged_artist`),
  drops its `release_title` and `release_track_mbid` and its clocks (`asks`, `refusals`, `asked`,
  `answered`), and on its album drops a cover the archive gave (`cover_source` Archive; a cover the
  files carry or the vault holds stays), `cover_asked` and the album's clocks, keeping the album's
  release and group ids so the next pass asks it by them; the track's own `mbid` and `isrc` stay,
  since a tag may have given them and they are what it is asked by. It answers the album, so the
  window can let its pictures go, and refuses an unknown track
  (`a_song_whose_fetched_metadata_is_forgotten_reads_as_tagged_and_asks_again_for_its_cover`,
  `forgetting_what_was_fetched_keeps_a_cover_the_files_carry`).
- **The listener can give a track an ISRC, and ask about one track at once.** `Library::set_isrc`
  writes `tracks.isrc` (the upsert's `isrc` arm keeps it across rescans of an unchanged file) and
  clears `asked`, `asks`, `refusals`, so the next lookup asks the track by its code.
  `Sought::track` lifts one track to the front of a pass, and `still_due` keeps the seek a nudge
  (`Library::track_is_due`). The menu offers *Enrich this song* (a pass of `Breadth::TheSong`,
  above) and *Give it an ISRC…* wherever the reference is reachable
  (`an_isrc_typed_for_a_track_is_asked_by_the_next_lookup_though_it_was_asked_in_vain_before`).
- **`fingerprint.rs` is the seam a recogniser fills.** `Fingerprints` answers a `Printed`
  (`Nothing`, or `Recognised` with `RecordingMatch`es) for a `Sounded` (location, span, length, the
  title and artist the *file* said, the study's `Chromaprint`, so no printer decodes).
  `resonate-online`'s `AcoustId` is registered where an `acoustid-key` is set (`analysis.md`).
  `NoFingerprints` is the stub (`unprinted`); `Fingerprinters::none()` holds it alone, `and`
  registers one per name, `has_a_source` asks whether anything real is behind it; `recognise` asks
  each printer in turn for the first non-empty answer and returns a `Recognition` saying whether any
  refused. **A fingerprint is weighed on its score alone**: `recognised` takes the top match at
  `STRICT_SCORE` and asks nothing of title or artist.
- **Open settles credits/sweeps orphans only if owed.** `settle_owed`: one row, set by triggers on
  track/artist added, renamed or removed and album removed; cleared by every `sweep_orphans`.
  `build` runs `settle_the_credits_if_owed`, so a reader-only process writes nothing and takes no
  write lock. A scan asks the same and **regroups copies only if owed, and only the songs owed**:
  triggers note in `regroup_owed_tracks` a track added, a write to a column `EVERY_COPY`
  groups/ranks by (with the copies held under or beside it), every track of an album retitled,
  rebilled or re-owned, of an artist renamed, and the copies under a deleted track. A song's copies
  share `tracks.title_words` (index `tracks_by_title_words`), so `alternatives::settle_if_owed`
  reads only copies sharing an owed track's, unless the `regroup_owed` flag is set, more than
  `REGROUPED_BY_TITLE_AT_MOST` (4 096) tracks are owed or one is not yet worded. A trigger's insert
  names no conflict clause (`NOT IN` the owed set instead): SQLite overrides a trigger's `OR IGNORE`
  with the outer statement's policy. `restate_the_statistics` and the loose gathering run only if
  the scan wrote/removed a row; `credit_the_unheld` only if one arrived.
- **A collaboration is listed under every artist it credits, never as an artist of its own.**
  `track_credits` holds each member; `credits::credit_the_members` rebuilds it from `tracks.artist`
  on every orphan sweep, finding tracks via `tracks_by_credit` (plain index on `tracks(artist)`; the
  `COLLATE NOCASE` one cannot serve a binary `=`). **`KnownArtists::credited` is the one weighing,
  shared by the desktop and the phones**: a credit is cut at its loosest joins first and each side
  weighed again at the tighter ones (`JOINS_LOOSEST_FIRST`): `feat.`/`ft.`/`featuring`, then
  `vs.`, then `x`/`×` (a guest: cut whatever the catalog holds, so *Ironmouse feat. bbno$* is two
  artists though neither is held), then `with`, then `&`, `and`, comma, semicolon, `/`, `+` (one
  bill: cut only where **a side is held** as an artist, so *bbno$ & Ironmouse* splits once bbno$ is
  held, and *Simon & Garfunkel*, *Earth, Wind & Fire*, *Hall & Oates*, *Crosby, Stills, Nash &
  Young* stay one while none of their parts is). `with` and the one-bill joins **yield to a band
  billed behind a leader**: a side after the first that is not held and opens on `the`, `his`,
  `her` or `their` (`A_BAND_IS_BILLED_BY`) keeps the whole, so *Florence + the Machine* or *Bob and
  His Orchestra* stays one though Florence or Bob is held, and *Dance with the Dead* stays one; a
  band held beside its leader is credited apart. **A name MusicBrainz bills as one artist never
  splits**: a landed `release_credits` row with an mbid names it, read before each cut, so a later
  landing gives back a split made on weaker evidence (`a_credit_musicbrainz_bills_as_one_artist_never_splits`).
  *Held* is a row of `artists` as the sweep began (a track's or album's credit, a landed recording's
  or release's member, a member billed by the pass), a `release_credits` name and every value a tag
  lists apart, read once a sweep so the order credits are weighed in changes nothing. A side named
  by no held artist gets a row of its own (`artist_named_in`), as a landed recording makes one for
  every artist it credits. A split track's `artist_id` = its first member unless it names a member
  or its album's owner (an album artist's page keeps a guest's track); text stays the file's
  credit. **A credit that no longer splits takes its tracks back**: a track left on a member by an
  earlier split, and not on its album's owner, names the whole credit's row again
  (`take_back_a_credit_split_before`). **An artist row whose own name splits is a collaboration**
  (an album billed to *bbno$ & Ironmouse* keeps the row, its owner): `collaborations` marks it, its
  tracks are credited to each member and named by the first, and `scoped_artists` leaves it out of
  every artist listing, count and search (`NOT_A_COLLABORATION`), so the Artists pane never holds
  it while the album still reads its credit; a row nothing names is swept.
  Credits are read beside `artist_id` in the artist scope, `artist_albums`, `artist_tracks`,
  `WHAT_AN_ARTIST_HOLDS`, `BY_OR_HOLDING_THE_ARTIST`; `take_over_artist` carries credits across a
  merge. Members also come from a landed recording making a row for *every* artist it credits and,
  where an artist's own lookup lands nothing and its name splits at any join (`members_of`),
  `Pass::bill_the_members` (exact-name rule) and `Library::bill_an_artist`. **Names a tag lists
  apart are artists apart, held or not**: the codec joins multi-valued artist tags with
  `LISTED_APART_BY` (`; `), so such a credit splits whatever the catalog holds, each value then
  weighed for joins of its own. `Billing::of` bills a listed name to its first value, dropping the
  tag's mbid. `hand_each_list_to_its_lead` runs first in every settle, merging an artist row whose
  name holds `; ` into its lead. A catalog from before the weighing is credited again on its first
  open: `A_COLLABORATION_IS_CREDITED_TO_ITS_ARTISTS` lays `collaborations` and owes the settle
  (`a_catalog_from_before_collaborations_were_weighed_credits_each_artist_once_opened`). **A
  service's list of artists reaches the catalog as values listed apart**: the seam's `Song` carries
  every artist its service names (`ArtistNames`, `providers.md`), a keep writes each as an artist
  value of its own, and the scan reads them back joined by `LISTED_APART_BY`, so a song kept from a
  service naming two artists neither held is listed under both
  (`a_song_kept_from_a_service_naming_two_artists_is_tagged_with_each_and_listed_under_both`). **The phones weigh the same way**: `resonate-mobile`'s index files a song
  under each artist `KnownArtists::credited` names in its artist and its album artist, *held* being
  every artist and album artist its songs name whole, and filters by artist over the same members
  (`a_collaboration_is_listed_under_each_artist_it_credits_and_a_band_stays_one`).
- **A credit names an artist the catalog may hold: identified, not asked.** `Pass::credits` walks
  the `Credit`s of a landed release or group; with an mbid and `Library::artist_named` finding the
  folded name, `write_artist_mbid` fills an empty `artists.mbid`, so the next artist ask goes by id.
  The lookup fold must be the column's (`folded_letters`, not `to_lowercase`).
- **A discography is kept once the profile lands; what the catalog lacks is read off it.**
  `Pass::artist` calls `discography` after `land_artist`: `release_groups_of` asks every release
  group the artist is credited on; `worth_keeping` keeps primary type in `KEPT_KINDS` (`Album`,
  `EP`, `Single`) with secondary types none or `Soundtrack` alone. `land_artist_releases`
  (`Discographed::Afresh`) deletes and reinserts `artist_releases` (`EnrichStats::releases_found`).
  *Unheld* = no album's `release_group` is its mbid (`unheld_by_any_album!`). **A single is held
  wherever its song is**: title kept as `artist_releases.song`, weighed against `tracks.title_words`
  (`store::words_of`, a deterministic SQLite function `schema::configure` registers; temp triggers
  `track_worded`/`track_reworded` keep the column; `title:=` reads it too), looked up by
  `tracks_by_artist_and_words`. **What was not read is said, not logged**:
  `Reference::release_groups_of` answers a `Discography` (releases + how many more the service
  credits than the browse cap read), kept as `artists.releases_unread` and `releases_read_to`. **The
  rest is read on request**: `Library::read_the_rest_of` asks from that offset and lands
  `Discographed::Further`; the artist page's *Read the rest* and `resonate missing --artist <NAME>
  --read-the-rest` read a thousand more; an unknown name is `Error::NoSuchArtist` (exit 1).
  `Library::unheld_releases`, `missing_counted` (a `Missing`: unheld releases plus release rows with
  no `track_id`) and `missing_tracks` (with each `WantId`) feed the artist page and `resonate
  missing`. **A discography that did not arrive is asked again within the hour**: `land_artist`
  already stamped the profile `answered`, so a refused `release_groups_of` stamps
  `Fruitless::Refused`, making the row due after `REFUSED_AGAIN_AFTER`.
- **What the catalog lacks can be dismissed; a dismissal outlives the release it was made against.**
  `Library::dismiss_missing`/`dismiss_release` take a missing row/unheld release off every reader
  (`missing_tracks`, `unheld_releases`, `missing_counted`, `unheld_matching`,
  `ArtistDetail::releases_unheld`) via the shared `held_or_wanted!`/`unheld_by_any_album!`. Own
  tables, because what they name is rewritten by every refresh: `dismissed_missing` (album, disc,
  row position, `folded` title/artist/release title; position keeps one dismissed *Interlude* from
  hiding the disc's other) and `dismissed_releases` (artist + release group MBID); both cascade with
  album/artist. **A want and a dismissal undo each other**: dismissing withdraws the want, `want_in`
  clears a dismissal of its row. **A want asked again is due at once**: `want_in` resets
  `tried`/`misses` of a standing, not-yet-offered want and forgets the offers refused for it
  (`refused_offers`), so every provider is heard again (`providers.md`). `Library::dismissed` counts
  dismissed-and-still-missing; `bring_back_dismissed` empties both tables.
- **What the catalog lacks is narrowed by the words typed; each half answers with what it has.** All
  three readers take `Option<&str>`, so list, counts and sidebar narrow together. A missing track
  belongs to a *held* album: `narrowed_onto("album_id", "a.id")` gives it the whole grammar. An
  unheld release has only its own row: `unheld_holding` writes one `r.folded LIKE ? OR ar.key LIKE
  ?` per lone word, folded via `folded_letters`; only lone words are read. **A piece of a word is
  looked up in a trigram index, not scanned for.** `artist_releases_fts` (`folded`),
  `artists_key_fts` (`key`) and `release_tracks_fts` (`folded`) are FTS5 `trigram` tables over the
  tables themselves (`content =`, so no second copy of the text), kept by triggers that run the
  `'delete'` command with the old values; a table with a trigger is never rebuilt by copy-and-rename
  without redoing them. `Infix` writes the one shape every reader shares: `owner IN (SELECT rowid
  FROM <index> WHERE <column> LIKE ?)` with `playlist::anywhere`'s pattern, which FTS5
  re-checks against the text so the answer is the `LIKE`'s own (ASCII case-insensitive, `%` `_` `\`
  literal). **`ESCAPE` is written only where the pattern escapes a letter**
  (`playlist::escapes_a_letter`): SQLite offers a virtual table a two-argument `LIKE` alone, so a
  `LIKE … ESCAPE` reads the whole index row by row; a word holding `%`, `_` or `\` still answers
  letter for letter, unindexed
  (`a_piece_of_a_word_is_looked_up_in_each_trigram_index_and_never_scanned_for`,
  `a_word_holding_a_wildcard_is_still_matched_letter_for_letter`). The owner of the artist half is `r.artist_id`, so a release's two halves are one
  multi-index `OR`, not a join scanned row by row. A piece under three letters cannot be indexed and
  stays a plain `LIKE`. `albums_kept_for` asks the same, a word per `(release OR artist)`.
  `songs_kept_for` asks `discography_songs_fts` (`folded`; the table carries an `id` for it, since
  FTS5 indexes a rowid) through `Infix::holding_every`: every indexed word in one subquery, so FTS5
  intersects their trigrams itself rather than SQLite materialising a list a word.
  **A piece most rows hold is scanned for, not looked up**: a trigram lookup costs about ten times
  a row's scan for each row it finds (the row's text read again to check the `LIKE`), so through
  the index a word in a quarter of the rows is slower than the scan it replaced. Every connection
  makes a `fts5vocab` table over each trigram index in `temp` (`configure`,
  `schema::vocabulary_of`), and `Infix::is_looked_up` reads the document count of the piece's
  trigrams in turn: one in none, or in fewer than one row in `SCANNED_FROM_ONE_ROW_IN` (16, where
  index and scan measured even) of the table's (`max` of its key), sends the piece to the index; a
  piece whose every trigram is that common is matched by `LIKE` on the column. `holding_every`
  asks its longest piece first and stops at the first rare one, which takes every indexed piece
  into the index's subquery as before; only where none is rare are they all scanned for. A count
  costs about a millisecond for a trigram in 75 000 rows and microseconds for a rare one: on
  300 000 kept songs `songs_kept_for` of a word a quarter hold went from 100 ms to 67 ms, a rare
  word stayed at 0.33 ms and the two together at 0.40 ms
  (`a_word_most_kept_songs_hold_is_scanned_for_and_a_rare_one_looked_up_in_the_index`,
  `every_trigram_index_answers_how_many_rows_a_piece_of_a_word_is_in`).
- **A picture is kept apart from the row it pictures.** A cover's bytes and format are an
  `album_covers` row (`album_id` primary, `ON DELETE CASCADE`) and a portrait's an
  `artist_portraits` row (`artist_id` primary, likewise), never columns of `albums` or `artists`:
  SQLite stores a large value on a chain of overflow pages inside its row, and reading any column
  that sits after it walks the whole chain, so a listing of albums read every cover it never asked
  for. On a catalog of 143 albums holding 41 MB of covers, reading the albums' ids, titles, MusicBrainz
  ids, kinds and favourites took 7.06 ms through a 2 MiB page cache and takes 0.09 ms with the
  covers apart, the best of nine each. **Whether an album holds bytes is `cover_print IS NOT
  NULL`**, the print the `albums_print_their_cover_*` triggers keep on every insert, change and
  removal of an `album_covers` row, so no listing joins the pictures; whether an artist holds a
  portrait is `store::portrayed!`, an `EXISTS` on the primary key. `store::keep_the_cover` is the
  one writer of a cover's bytes (an upsert) and `store::let_go_of_the_cover` the one remover;
  `gather` moves the absorbed album's row onto a survivor holding none, `take_over_artist` the
  absorbed artist's portrait likewise, and a deleted album or artist takes its picture by the
  cascade. The step `A_PICTURE_IS_KEPT_APART_FROM_THE_ROW_IT_PICTURES` copies every picture
  across and drops the four columns in the one transaction of `lay_out`; it runs no `VACUUM`, so
  a catalog it carries forward grows by its covers' size once (41 MB on that catalog) and holds
  as many free pages, which later writes fill
  (`an_album_cover_is_printed_once_as_it_is_written_and_reads_as_it_always_did`,
  `an_artist_folded_into_another_hands_on_its_favourite_and_its_portrait`).
- **A cover says where it came from, the file's wins, the archive is asked until it has answered.**
  `albums.cover_source`: `CoverSource::File`/`Archive`/`Vault` (`vault.md`). `land_archive_cover`
  writes where the album holds no cover (`cover_print IS NULL` and `cover_path IS NULL`): a file's
  picture is never overwritten, except a thumbnail the archive's `betters`. `Pass::album` asks in the pass that
  landed the release, where `has_cover` is false or `Library::covered_by_a_small_cover` finds the held
  picture under `A_SMALL_COVER_BELOW`; such an archive cover survives a rescan and is what `resonate
  tag` writes over the file's thumbnail. A vault-held cover is not weighed. `albums.cover_asked` is
  stamped once the archive *answered* (picture or none), never where the fetch failed, was refused
  or was cut off; `Pass::look_again_for_covers` asks at every run's end for each album with a
  release/group, no picture, no stamp, skipping those `Pass::covered` says the run asked. An
  answered-lacking cover is not asked within `COVERS_ASKED_AGAIN_AFTER` (30 days) unless the release
  is refreshed or `Library::ask_again_for_covers` clears the stamps (settings *Look for missing
  covers*). The same call clears `albums.asked` on an uncovered album no release or group ever
  answered, so a release added to MusicBrainz since (one listing no tracks, found by title and
  artist alone) is asked at once rather than after the doubled wait its misses earned. **A catalog held before covers were asked at 1200 px asks each small one once**: the step `SMALL_COVERS_ARE_ASKED_FOR_A_LARGER_ONE` makes the marker table `larger_covers_wanted`; while it stands, `Pass::look_again_for_covers` walks `Library::albums_owed_a_larger_cover` (every album with a release or group whose held picture, the file's or the archive's, has a shorter side under `A_SMALL_COVER_BELOW`, each blob read once), wants a cover for each the run has not asked, and drops the marker (`Library::larger_covers_asked`) only once the walk is through uncancelled (`a_cover_under_the_small_size_held_before_the_step_is_asked_once_for_a_larger_one`). An album the walk missed is still asked when its release is refreshed (`REFRESH_AFTER`), since `wants_a_cover` reads the same bar. **A release MusicBrainz says has no front cover is not asked of the archive**:
  `Release::has_front_cover` (`cover-art-archive.front`) is kept as `albums.front_cover` (`NULL` =
  perhaps); `Pass::cover` asks the group's cover instead where the release names a group, nothing
  where it names none . An album landed as its group asks `group_cover` under the same conditions.
  Portraits, same shape: `land_portrait` writes only where `artist_portraits` holds no row for the artist, asked only where the
  profile's links name a picture; a miss is looked for again from the stored `artist_links`
  (`Library::artists_wanting_a_portrait`, `Pass::look_again_for_portraits`) and remembered in
  `artists.portrait_asked` for `PORTRAITS_ASKED_AGAIN_AFTER` (30 days).
- **A link is a relation, a service and a URL, both names read off the reference's own words.**
  `Relation::of_type` matches the exact MusicBrainz type string (`Relation::TYPES`), else
  `Relation::Other`. `Service::of_url` reads only the host of an `http`/`https` URL (other schemes,
  or an authority with a backslash, → `Other`), lowercases it, drops a leading `www.`, matches it or
  a parent domain against `Service::HOSTS`; `x.com` and `twitter.com` both `Twitter`, any host with
  an `amazon` label `AmazonMusic`, else `Service::Other` keeping the URL. All in `resonate-core`'s
  `link.rs`; tables still name the column `provider`; `store::service_code`/`service_of` encode it.
- **A want is a release row the catalog holds no file for; a provider fills it.** `wants`: one row
  per `release_track_id`; `Library::want` refuses an unheld row with `Error::UnknownReleaseTrack`
  and answers the same `WantId` twice for one row; `unwant` drops; `wants` reads all, newest first.
  `Want::identity` makes the `resonate_providers::Identity` a provider gets; `supply.rs` is the
  pass: `Library::poll` walks wants `Want::due_at` says are due (retries and give-up in
  `providers.md`) on a `resonate-poll` thread, asks `Providers::first`, lands the answer.
  `Delivery::File` → `Vault::keep`, `Delivery::Stream` → `Vault::keep_delivered`; either kept writes
  the `vault_objects` row via `note_delivered` (`taken_from` = file's URI or `<provider>:<key>`) and
  `wants.offered` = the vault object's URI. No vault: filed in the music folder where one is set
  (`providers.md`); with neither, a file's own URI is the offer and a stream is dropped. That, a
  vault refusal, a length disagreeing with the release row's, and a landing after another held the
  row each count `unkept` and offer nothing, so `offered` never names what cannot be opened.
  `note_tried` keeps an earlier offer where the new pass found none, and is not called where a
  provider refused, ran late or was away. `forget_delivered` clears the offer and records it in
  `forgotten_deliveries`, which `wants_under` and `want_again` carry to the want's new row.
- **A lyric fetched once is kept, and so is a miss; what is kept only gets better.** `lyrics_kept`
  is keyed `(path, span_start)`; `text` `NULL` = remembered miss; `taken` = last asked. A kept row,
  and a `lyrics_refused` and `lyrics_ahead` one, goes with its track (`store::ORPHANS`; the
  `lyrics_forget_a_changed_file` trigger when `file_size`, `modified` or `span_frames` moves).
  **The sweep reads only the keys a track let go**: triggers note in `lyric_keys_let_go` the key a
  track deleted or moved off held lyric rows at, and the key a lyric row is written or moved to
  where no track holds it (a song played from outside the catalog); `ORPHANS` drops a noted key a
  track holds again, deletes the three tables' rows at the rest and empties the table, so a key let
  go and held again before the sweep keeps its words as a scan of every row did
  (`a_lyric_goes_with_the_track_that_held_its_key_and_stays_where_one_holds_it_again`,
  `the_orphan_sweep_reads_only_the_lyric_keys_a_track_let_go`). A tag
  run touches no audio, so `files_retagged` holds a written file's kept words across the trigger
  (`KeptAcross`); a remembered miss and a refusal are held only where it wrote no title or artist. A
  kept row is a `KeptLyrics` holding `Option<LyricText>`: text, `synced`, `lyricsfile` (a
  Lyricsfile or Better Lyrics' TTML, kept only where it says more than its lines). `LyricDetail`: `Plain` < `Lines` < `Lyricsfile`; `sung::keep`
  never trades a richer set for a plainer one or a miss, stamps `taken` either way, answers whether
  it improved. `KeptLyrics::is_due`: a miss after `MISSED_AGAIN_AFTER` (a week), a set short of a
  Lyricsfile after `BETTERED_AFTER` (a month), a Lyricsfile never.
  `Library::kept_lyrics`/`keep_lyrics` take `MediaLocation` + `Option<FrameSpan>`, refusing a
  non-local location. The search index is written from `text`, so `lyrics:` never reaches a
  Lyricsfile's YAML.
- **The lookup asks for every track's words beside the pass.** `Reference::lyrics` takes
  `LyricsAsked` (read off the row when asked) and answers `Option<LyricText>`.
  `Library::lyrics_to_ask`: every row with no kept row or a due one (all under `refresh`), cut to
  `at_most`; `EnrichOptions::lyrics` (`fetch-lyrics`) turns it off. `Verses` is one thread walking its tracks through `walk` (the lyric
  services are paced apart from MusicBrainz). A refusal is counted and the row left unkept, not asked on the
  next pass: `lyrics_refused` holds last-refused time and count (`sung::note_refused`, removed by
  `sung::keep`); `lyrics_to_ask` skips a row refused within `REFUSED_AGAIN_AFTER` doubled per
  refusal; its own table because a `lyrics_kept` row's `NULL` text already means a miss the window
  reads. An unreachable service ends the walk, not the pass. `Lyricists::find` walks every provider
  for the most finely timed answer (`lyrics.md`).

## New releases

- **A pass asks MusicBrainz now and then what the held artists have released since it last asked**
  (`Library::look_for_new_releases`, `new_releases.rs`, `db/looking_for_new.rs`). An artist is due
  where it carries an MBID that is not Various Artists, is held (a track, or an album not found
  elsewhere), is a favourite where `NewFrom::Favourites` is asked, and was never asked or asked at
  least `NEW_RELEASES_ASKED_AGAIN_AFTER` (a day) ago, never asked first, then the longest
  waiting. Each is asked once for its whole browse (`release_groups_of`), so the pace is the
  reference's own: one artist a paced request.
- **New is first released on or after a month before the last asking** (`new_since`,
  `A_LATE_ENTRY_STAYS_NEW_FOR`), before now for an artist never asked, so a release MusicBrainz
  learns of late is still found and a long discography is not all new on the first run. A partial
  date is weighed by the first day it could name (`2027` is the first of January), an undated one is
  never new, and what a discography leaves out (`worth_keeping`: a live album, a compilation) is
  never new either. A release group is found once (its MBID is the key), and never where an album
  held already carries it.
- **What stops the pass is what stops a lookup**: offline, metered and unreachable end it with the
  artist left due (`Stopped`), a refusal counts the artist as asked and goes on, and `RefusedInARow`
  ends it. It waits out a game between artists through `gaming::wait`, and is cancelled between
  artists. A pass ended part way is carried on by the next, since each artist's stamp lands with its
  answer (`land_new_releases`).
- **The reference is MusicBrainz itself, never `Layered`**: a kept answer or the local copy of the
  export would answer the browse with what was known before, so the binary hands the pass an
  unlayered `Online` (`musicbrainz_itself`) on the background client, gated like every other
  lookup.
- **A release found stands until it is held, wanted or dismissed** (`Library::new_releases`, newest
  first, `NEW_RELEASES_LISTED_AT_MOST` drawn): wanting it through `want_album` marks it offered,
  `dismiss_new_release` marks it dismissed for good, and an album scanned under its group hides it.
  `new_releases_untold` is what no notice has named yet; `tell_of_new_releases` marks it told, so a
  release is told once
  (`a_dismissed_release_stays_dismissed_and_one_wanted_leaves_the_strip`).
- **The window looks on its own** two minutes after it opens and every hour while `new-releases` is
  on, the network is on and the lookups gate is open (`look_for_new_releases_now_and_then` in the
  UI's `fresh.rs`); `new-releases-favourites-only` narrows it to favourites. What it found untold is
  told once through the desktop's notice (`TellsOfNew`, the binary's `told_in_the_window`) and a
  toast, and drawn as the *New releases* shelf on Home (`new_release_cell`), each
  cell wanting the release whole or dismissing it. `resonate new` lists them, `--look` runs the pass
  in the terminal, `--want` and `--dismiss` act on one by title (`binary.md`).
- **The phones weigh a release by the same rules**: `new_since`, `is_new`, `released_on` and
  `VARIOUS_ARTISTS` are public, so `resonate-mobile`'s look over its document catalog reads what is
  new as this pass does (`mobile.md`'s *New releases*).

## Writing the catalog back into the files

Write-back is a seam; this build writes only what it reads back. `resonate-codec`: `TagField` (a
writable field), `TagEdit`, `Writing` (edits, `taken` fields, optional front cover, `unpictured`,
`popularity`: one call), `TagSink` (seam over `TagSource`), `FileTags` (lofty writes, symphonia
reads, so a write is weighed against what the rest of the build sees). `FileTags::writes` refuses
formats this build would not read back: it answers for AAC, AIFF, DSF, DSDIFF, Monkey's Audio, FLAC,
Matroska audio (`.mka`), MP3, MP4, Ogg Vorbis, Opus, WAV, WavPack (WAV: `riff.rs` reads the `id3 `
chunk lofty writes; DSF and DSDIFF: the DSD reader reads the ID3v2 tag lofty writes, below); `.caf`
and `.oga` are passed over. `Library::retag` is the pass behind `resonate tag`
(preview until `--apply`, like `organise`); the settings pane's *Rescan, refresh and retag* group has the same
preview-then-arm shape as *Organising*.

**Every field the `TagSet` names a writer can reach is a `TagField`** (names, numbers, date, label,
identifiers, genre, seven credits, comment, BPM, initial key, compilation, grouping, copyright, four ReplayGain
values, four sort names, lyrics). `TagField::read` spells each as written, so writes compare in the file's
text (compilation `1`, gain `spelled_gain`'s `+x.xx dB`, peak `spelled_peak`'s six places).
`TagField::key_in` is the lofty key per tag kind, `None` where lofty has none (APE BPM and key, ID3
performer): those are `TagField::unkeyed_in`, written into the concrete tag `saved` converts the
generic one into (APE `BPM` and `Key` items; ID3v2.4 `TMCL` pairs via `credit_performers`, one per name listed
with `; `, a name already credited keeping its instrument). The reader takes every `TMCL` pair's
name as a performer. Names are append-only: the undo record keeps fields by `TagField::as_str`.
**A field edited twice in one `Writing` holds each value**: the first edit replaces what stood and
each later one of the same field is pushed beside it (Vorbis repeats the field, ID3v2.4 separates by
NUL, MP4 holds an atom each, Matroska a `SimpleTag` each), which the reader joins with
`LISTED_APART_BY`; a keep writes a service's artists so
(`a_field_edited_twice_holds_each_value_and_reads_back_as_listed_apart`,
`artists_written_apart_into_a_matroska_or_an_m4a_file_read_back_as_listed_apart`).

- **A guess is never written: a name goes only where a lookup answered for its row.** `tracks.title`
  falls back to the stem, `albums.title` to whatever grouped the folder. `offered` gates track name
  and artist on `tracks.answered`; album name and its two totals on `albums.answered` (offering
  `albums.release_title`, never `albums.title`); **a closest pressing is not written as a match**:
  where `albums.pressing_fit` is set what names the pressing (`albums.mbid`, catalog number,
  barcode) and the totals are withheld, the album name, release group, date and label still go,
  so a 14-track rip on a 12-track pressing never reads `TRACKTOTAL=12` and the next enrichment
  does not take the pressing's id off the files as the album's own
  (`a_closest_pressing_names_the_album_but_never_its_totals_or_its_identity`,
  `an_album_wider_than_every_pressing_of_its_group_lands_the_widest_one`); **the totals alone go
  where every pressing of the group agrees on them** (`WiderAndAgreed`, `TrackToTag::pressing_counted`:
  a rip short of an album every known pressing counts one way is short, not another edition;
  `an_album_every_pressing_of_its_group_counts_alike_is_written_the_totals_but_not_the_pressing`,
  `an_album_the_pressings_of_its_group_count_apart_is_written_no_totals`); an album landed as its
  group alone holds no count, so no totals; album artist, its id and sort name on the
  *artist's* own `answered` (`land_release` never repoints `albums.artist_id`). Identifiers go
  whatever answered: `tracks.mbid`, `release_track_mbid`, `artist_mbid`, `isrc`, `albums.mbid`,
  `release_group`, what the tags declared about the pressing.
- **Fetched lyrics go into a file's tags only when the listener asks, never with a run's names.**
  `offered` never offers `TagField::Lyrics`; `RetagOptions::lyrics` names the songs whose kept
  `lyrics_kept.text` a run writes and nothing else (`lyrics_planned`, reading
  `Library::lyrics_to_tag`): trimmed, since the reader trims what it reads back, and passed over as
  `Unwritten::Cut`, `Vaulted` or `NoLyricsKept` (not a failure) where it has no file of its own or
  nothing is kept. A Vorbis comment takes it as `LYRICS`, MP4 as `©lyr`, APE as `Lyrics`, Matroska
  as `LYRICS`. ID3v2 takes it frame by frame on the concrete tag (`sung_into`, an unkeyed field
  there like the performers), since the read prefers a `SYLT` of words to every `USLT`: every
  `USLT` and every `SYLT` holding lyrics or a transcription (`sylt::holds_words`) goes, other
  `SYLT`s and every other frame stay. A sheet a `SYLT` reads back as itself, byte for byte
  (`sylt::timed`: the reader's own LRC, stamps of three-figure milliseconds, a newline after every
  line), is written as a `SYLT` in milliseconds with its words untimed in a `USLT` beside it;
  anything else, a fetched sheet included, is the `USLT` alone. The frames written take the
  language of the lyric frame they replace (`Voiced`, the `SYLT`'s before a `USLT`'s, else `XXX`),
  and the `SYLT` its text encoding, falling back to UTF-16 with its mark where that encoding cannot
  hold the words. So lyrics written over a `SYLT` read back confirmed, and the walk back, which
  writes the sheet the `SYLT` read as, puts a `SYLT` back as a `SYLT`; a `USLT` that stood beside
  it comes back as the sheet's untimed words, which is what it held where a tagger wrote both
  (`lyrics_written_over_a_timed_frame_read_back_and_the_walk_back_puts_the_timed_frame_back`). The
  write is an ordinary retag write: noted before the file, read back, followed by the catalog
  (`tracks.lyrics` too, so the vault's stand-in and the search read what the file now holds) and
  put back by the walk back
  (`fetched_lyrics_go_into_a_songs_tags_only_when_asked_and_the_walk_back_takes_them_out`).
- **A measured tempo and key go into a file's tags only when the listener asks.** `offered` never
  offers `TagField::BeatsPerMinute` or `TagField::InitialKey`; `RetagOptions::tempo_and_key` names
  the songs whose study's feel a run writes (`felt_planned`, reading `Library::feel_to_tag`): the
  tempo as `Tempo::whole_beats`, the key as `MusicalKey::spelled` (ID3's `TKEY` notation: `Am`,
  `F#`, `Ebm`), each only where the file says otherwise, a key it already holds in any spelling
  `MusicalKey::parse` reads (Camelot's `8A`, Open Key's `1m`, `A minor`) counting as the same. A
  song with no file of its own or nothing measured is passed over as `Unwritten::Cut`, `Vaulted` or
  `NothingMeasured` (not a failure). `InitialKey` is ID3's `TKEY`, a Vorbis comment's `INITIALKEY`,
  MP4's `----:com.apple.iTunes:initialkey`, APE's `Key` item and Matroska's `INITIAL_KEY`; the
  reader also takes `KEY` and `INITIAL_KEY` from a Vorbis comment or an APE tag
  (`a_key_is_read_under_each_name_a_tagger_writes_it_by`). The write is an ordinary retag write,
  put back by the walk back
  (`a_measured_tempo_and_key_go_into_a_songs_tags_only_when_asked_and_the_walk_back_takes_them_out`).
  `resonate tag --tempo-and-key FILE…` and a row's *Tempo and key into the tags* ask it.
- **A sort name is the lookup's, only where the file names none.** `ArtistSort`/`AlbumArtistSort`
  come from the artist's `sort_name` where it answered (the track artist only if it is the whole of
  `tracks.artist`); `KEPT_AS_THE_FILE_SPELLS_IT` drops either where the file has one.
- **Only the difference is written.** `wanted` reads the file's `TagSet` through `TagSource` and
  keeps fields whose value differs: a written library costs one probe a file, no writes
  (`RetagStats::unchanged`).
- **A picture is the catalog's to give, the file's to keep, in the same write.** `offered_picture`
  mirrors `albums.cover_source`'s rule: offered where the file has none or a thumbnail the album's
  cover `betters`. A replaced picture is noted with the run. The plan reads each file once via
  `TagSource::read` (`Picturing::Copied` where the album holds a cover to weigh against, else
  `Whether`); `Sleeve` holds one album's bytes while `TRACKS_TO_TAG` reads in path order. It is
  written as `PictureType::CoverFront` *replacing* every picture the reader takes as the cover
  (`writing::uncovered` removes front cover, `Other`, untyped; lofty reads every MP4 `covr` as
  `Other`). `written` weighs the picture read back against the bytes sent; a container dropping one
  is `Unwritten::Unconfirmed`. `RetagStats::pictures` counts apart from `fields`.
- **A favourite is this build's rating, plays the count every player reads; anybody else's stay.**
  `TrackToTag::popularity` rides in `Writing::popularity`. Favourite: lofty's popularimeter under
  `resonate_codec::RATED_BY` (`resonate`), five stars; non-favourite: this build's rating removed.
  Lands as ID3v2 `POPM` (counter kept), Vorbis `RATING:resonate`, MP4 `rate`, RIFF `IRTD`; WavPack
  and Monkey's Audio carry FMPS `FMPS_RATING` `1.0`, touched only where the favourite changes
  (`Counted::favour_in_ape` weighs `favoured_in_ape` first), so another player's fractional rating
  outlives a count (`a_wavpack_files_fractional_rating_outlasts_a_count_and_still_takes_a_favourite`).
  Another player's rating under its own name stays; where a format names nobody that one is ours. **Plays are written favourite or not**, under
  each tag's FMPS name (`FMPS_PLAYCOUNT` in Vorbis/APE, `TXXX` `FMPS_PlayCount` in ID3v2,
  `----:com.apple.iTunes:FMPS_Playcount` in MP4); zero is removed. lofty's generic `Tag` drops a
  name with no `ItemKey`, so `counted.rs` converts it into the format's own tag, sets the count
  there, saves, and reads it back off the same concrete tag. `TagSink::rated` reads what the file
  holds, not the `TagSet`: a count-keeping format is parsed by its own reader (`Counted::read`).
  **The preview opens a file once:** `TagSink::standing` answers the tags and the rating together
  (`Standing`, the rating its own `Result` so an unreadable one still previews the tags); its
  default is `read` then `rated`, `FileTags` shares one handle (the symphonia read and the lofty
  parse each rewind it) unless the sources stand in for the row.
  `Rated::differs_from` weighs the favourite always, plays wherever the tag keeps a count (RIFF
  `INFO` keeps none). Undo keeps both in one integer: favourite's plays as is, an unfavoured row's
  negated less one. `RetagStats::ratings` counts them.
- **A Matroska write moves no cluster, so no `CueClusterPosition` goes stale.** lofty has no
  Matroska; `matroska_tags::rewritten` walks the Segment's children (clusters are skipped by size,
  never parsed) and answers a `Rewrite`, a list of bytes at offsets `landed` lays on the staged copy
  or an `Overlay` behind `Lands`, confirming the walk and every cluster's place before anything
  settles. Symphonia reads the top level up to the first `Cluster` and follows the first `SeekHead`
  past it, so there are three homes for the one `Tags` element: where the old one sat, with the
  `Void`s after it, where it fits; grown past the file's end where the old one was last; else
  appended after everything with a `Void` of `PADDING_LEFT_FOR_THE_NEXT_EDIT`, the old one (every
  old one, where a file held several) turned to a zeroed `Void`. Only the `Segment` size, the
  `SeekHead` and that tail change. The `SeekHead` is laid again with its positions at their
  narrowest, in its own bytes and the `Void`s after it, which is how YouTube's 63 bytes of
  eight-byte positions take a fourth entry; a rewritten `SeekHead` or `Tags` drops its `CRC-32`
  rather than carry a stale one. **A `Void` is written as its header alone, its body counted and never built** (`void_of` answers a `Void` of a `header` and a `body` length; a `Laid` carries `zeroed`, the stretch of zeros `laid_on` streams from a 64 KiB buffer, which is only what an element left behind inside it or the file's new tail), so a sparse file with a multi-gigabyte `Void` after the `Tags` retags by writing a few bytes (`a_void_after_the_tags_is_never_written_whole_by_a_retag`). **Refused with the file untouched** (`Error::Unwritable`): a
  `Segment` or a child of unknown size, a `Segment` that does not end where the file does, a
  `Segment`-level `CRC-32`, more than one `Attachments` (the write could never be confirmed, `a_file_holding_two_attachments_is_refused_before_its_tags_are_rewritten`), a `Tags` past the first `Cluster` with no `SeekHead` ahead of it and no
  `Void` there to lay one in, a `SeekHead` with no room, a second `SeekHead` where `Tags` move, a
  picture where the file's `Attachments` already hold a file named `cover…` or carrying our
  `FileUID`, or stand anywhere but the segment's tail, or `unpictured` is asked (nothing is taken out).
  `TagSink::rated` answers `Rated::Unrateable` and `TagSink::holds_pictures` false, so a retag
  offers such a file no sleeve and its names still land.
- **A picture is attached to a Matroska file once, after the clusters, and indexed like `Tags`.**
  `matroska_tags::attached` appends one `Attachments` element (`AttachedFile` named `cover.<ext>`,
  the media type, the bytes, a fixed `FileUID`; its size field eight bytes wide so it can grow) at
  the segment's end, the picture's one home; where an `Attachments` already ends the segment holding
  no cover (a font), the `AttachedFile` is added inside it (`attachments_grown`: written after it and
  its size moved, or the element laid again whole with a wide size where its own is too narrow);
  since symphonia finds it only through the `SeekHead` and `probe`'s `attached_cover` takes a file
  whose name begins `cover`; a file whose album or sleeve reads it back needs nothing else. The
  `SeekHead` entry for it takes the room `Tags` left; where the fifth entry does not fit (YouTube's
  head holds four), `laid_in_the_room` lets go of entries that point before the first `Cluster`,
  earliest first, since a reader takes those in order and no index is lost
  (`a_cover_written_into_a_matroska_file_is_read_back_and_leaves_the_audio_and_the_index_whole`).
  A file with no `SeekHead` is given one, naming the element alone, in a `Void` ahead of the first
  `Cluster` (`a_seek_head_laid_in_a_void`;
  `a_matroska_file_with_no_seek_head_is_given_one_in_the_room_before_its_clusters`,
  `a_matroska_file_whose_attachments_hold_no_cover_takes_the_picture_beside_them`).
  **The tags and the picture are one landing.** `written_into_a_matroska` asks
  `matroska_tags::tagged_and_pictured`, which places the tags, then the picture against the file as
  the tags leave it (`Patched`, the file read with the tags' `Laid` bytes over it), and answers one
  `Rewrite` landed once under one `Taken`; so a picture the file refuses takes the tags written with
  it down too, and the file stands byte for byte as it was
  (`tags_written_with_a_picture_a_matroska_file_refuses_leave_the_file_as_it_stood`,
  `tags_and_a_picture_laid_together_land_as_each_laid_in_turn_would`). A keep that cannot take its
  picture is retried without it (`filed::tagged`), so the song is tagged whatever the picture does
  (`a_kept_matroska_whose_own_cover_refuses_the_one_fetched_still_lands_with_its_names`).
- **A Matroska name is spelled so it reads alike under both `tags::Naming`s.** `TITLE` and `ARTIST`
  go in a `Tag` at level 30, since at 50 the container's naming reads them as the album and album
  artist and a Vorbis-only key beside them turns that around; the rest go at level 50 under the
  names `spelling` gives, each either mapped by symphonia or itself in `VORBIS_COMMENT_ONLY`. What
  the old `Tags` held is kept byte for byte unless a field asked for reads from it, as
  `Reading::field_of` works out from its name, level and the naming that revision was read under;
  a `TITLE` or `ARTIST` left at level 50 is moved to the name it read as, so no later edit turns its
  meaning. A nested `SORT_WITH` is read as its sort field: it goes where that field is asked for,
  and where its parent goes it is carried as that field's own name. Each old `Tags` was a revision
  of its own, so a field a later one says, blank aside, leaves the earlier ones before they join
  (`Date` by the rank `tags.rs` weighs, a better date in an earlier one standing). `Tag`s aimed at
  an edition, chapter or attachment are left alone.
- **A field cleared is cleared from every tag the file holds.** lofty edits only the primary tag
  while the reader takes a name from whichever tag still says it: `writing::cleared_elsewhere`
  copies every other tag holding a field in `Writing::taken`, removes it and saves each into the
  same staged copy. A field *set* needs no pass (`audio.md`).
- **An ID3v2.3 tag stays v2.3.** lofty writes v2.4 unless told; `FileTags::write` asks
  `Counted::holds_id3v2_3` and saves through `WriteOptions::use_id3v23` where it was. No tag: v2.4.
- **A write never touches its file until it is whole.** `FileTags::write` copies to a staged sibling
  `.<stem>.<pid>-<n>.<ext>` (`staged_beside`), writes tags into the copy, `sync_all`s, renames over
  the file, syncs the folder, removing the copy on any failure. A killed writer's copy is swept by
  the next write to that track (`sweep_what_a_dead_writer_staged`, via `staged_by` and
  `writer::writer_of`; the copy is `Held` from creation: `rust-style.md`). **The copy lands only
  over the file it was taken from.** `Taken::of` asks `access(W_OK)` first (an unwritable file is
  refused `PermissionDenied`) and holds device, inode, length, mtime; `landed_through` weighs
  `Taken::still_stands` before the rename: an edit another program made meanwhile answers
  `Error::ChangedWhileWritten`. A folder the listener may not create in does not refuse a file they
  may write: `landed_from_elsewhere` stages under `spool::kept_under`, a `resonate-<uid>` folder in each of the
  spool's folders (`/var/tmp`, replaced by `TMPDIR`; then the temp dir), made `0700` and refused
  unless it is a real folder (never a link) owned by the effective uid and closed to others
  (`resonate_core::owner::Owner::keeps_alone`; a Windows or macOS temp folder is the user's own and
  is used as it is), as `.<name>.<pid>-<n>.resonate-staged`, and writes it back into the
  track's own inode. **A copy kept outside the track's folder names its track:** before the write
  back `WholeCopy::kept_elsewhere` appends the stood record and then the track's canonical path
  (FNV-1a check, `AWAY_MAGIC` last) and renames it `.resonate-whole` in the spool; a write back
  failing part way renames it `.resonate-torn` there. Every write and every scan first runs
  `mend_what_was_written_back_from_elsewhere` over `spool::mended_under` (the per-user folders that
  pass that check, then the shared spool folders for what an older build left there), and **only a
  regular file the effective uid owns is looked at** (`Owner::owns_the_file_at`, a link never), since
  a copy's trailer is a hash anyone can compute and `/tmp` is anyone's
  (`a_copy_kept_elsewhere_by_another_user_is_not_finished`): a dead writer's staged copy is
  swept, a dead writer's or torn whole copy is finished over the track its record names (only where
  its file name is the one the copy's name carries, and under the same `Stood::standing` guard), a
  damaged or mismatched record writes nothing and the copy goes, a copy with no such record is not
  this build's to touch (`a_track_torn_by_a_dead_writer_is_finished_from_the_whole_copy_kept_outside_its_folder`,
  `only_a_dead_writers_copy_staged_outside_the_tracks_folder_is_swept`). The copy is a clone
  (`cloned_beside`: `FICLONE` on Linux, `resonate_apple::clone_file` on macOS, which `clonefile`s
  to the fresh staged name and then holds it, a volume that is not APFS refusing) where the
  filesystem shares extents. **Where it cannot clone, an edit
  that leaves the audio where it is lands in the file itself**: `landed_in_place` has lofty write
  into an `Overlay` (4 KiB in-memory pages); `Overlay::land` writes back only the differing pages
  and `sync_data`s, at most `MOST_BYTES_WRITTEN_IN_PLACE` (32 MiB) of them. **The overlay holds
  what differs, not what lofty wrote:** WAVE, AIFF, WavPack and Monkey's Audio tags sit at the end
  and lofty reads the whole file, truncates it to nothing and writes it all back, so a whole
  aligned page equal to the file's own is only noted (`Slot::Stood`, read from the file) and
  never held, and a read the file can serve is served in one `pread`. **A tail that grows or
  shrinks lands as it is:** the file is extended by the writes or cut by `set_len` after them,
  and a page the file no longer supplies (a truncation, regrown) is landed as the zeros it reads
  as. **No page lands in place without an undo:** where the track's folder refuses one,
  `Undo::kept_beside_or_away` keeps it under `spool::kept_under` instead, and where neither will take
  one the landing (whatever its length) goes through a whole staged copy, which is itself refused
  where nothing can be staged.
  **A failure after staging is injected, not fixtured** (`faults.rs`, test builds only):
  `once_staged_do` runs a closure in `landed_by` once the copy is filled and before `Taken::still_stands`
  (another program changing the file mid-save, on a plain copy and on a rechunked WAVE's), and
  `laying_fails_after` fails `laid_over` after that many runs have landed, so a write back is torn
  with the track part rewritten and its whole copy kept as `.resonate-torn`
  (`a_write_back_torn_partway_keeps_a_whole_copy_the_next_write_finishes_over_the_track`); every
  such write leaves the original whole or as the other program changed it, and no staged copy.
  **A head is rebuilt, not rewritten.** For FLAC, ID3v2 (an untagged MPEG file too: a head of
  length zero), Ogg Vorbis and Opus, `Head` has lofty write into an in-memory copy of the head
  (FLAC and ID3v2 with up to `LEEWAY_PAST_THE_HEAD` of what follows, Ogg the header pages alone) and
  `Head::rebuilt(written, Room)` lays the result out again: `Held` in the length the head had
  (FLAC's padding block and ID3v2's zeros take up the slack, an Ogg comment packet is padded with
  zeros to the length it had), `Generous` in whatever length the tag needs plus
  `PADDING_LEFT_FOR_THE_NEXT_EDIT` (8 KiB), `Blocks(b)` in exactly the old length plus whole
  filesystem blocks with at least that padding. Each answers `None` where the tag will not fit.
  **An Ogg head keeps its audio pages byte for byte while its page count stays:** `ogg.rs` reads
  the header pages (`Headers`: serial, packets, page count, length; refused unless the pages are
  numbered from zero, the first begins the stream, and the last header packet ends its page) and
  pages them again as lofty does (`paginated`: a page a packet up to 32 segments, a nil page after
  a packet of exactly that, checksums mended), so a comment padded to its old length is the same
  length in the same number of pages and the audio's sequence numbers and CRCs stay true. OpusTags
  may be followed by padding (RFC 7845), and a Vorbis comment packet is padded after its framing
  bit, which libvorbis, ffmpeg and symphonia read past
  (`an_ogg_comment_grown_and_shrunk_keeps_its_audio_and_lands_in_place_once_it_has_room`). **lofty pads no
  Ogg comment** (`Saving::options` writes Opus, Vorbis and Speex under `preferred_padding(0)`):
  from 0.25.5 its default 1 KiB of padding is rounded up to whole pages inside the packet, which
  left no `Blocks` length a grown comment could be laid out in; the head lays every padding itself. A head
  another muxer laid out differently (a comment sharing a page with the setup header) is not
  `Held`: the first write is a copy that lays it out as lofty does, with padding.
  **A head that outgrew its room is lengthened where the filesystem can insert a range.** After
  `Held` fails `landed_in_place` tries `insert::lengthened` through a `Shifting` (`Fallocate`:
  ext4, XFS and F2FS by `fstatfs`, the block size from `fstatvfs`; a test double stands in
  elsewhere), only where nothing but the head changes and the head is no larger than
  `MOST_BYTES_WRITTEN_IN_PLACE`, and only while no other handle holds the file open (`Shifting::while_alone`, which runs the lengthening or answers `None`), so a decoder playing the track, ours or another player's, is never handed bytes shifted under it; such a track takes the copy, a new inode its readers never see. On Linux and Android the insert runs under a write lease (`resonate_linux::Lease`, `dependencies.md`): the kernel grants it only where no other open of the file stands, in any process and under any account, root's included, this process's other handles too (`Error::OpenElsewhere`), and while it is held a program opening the track waits until the head is written and the lease dropped, so none reads it half shifted (`a_track_is_worked_on_alone_only_while_no_other_handle_holds_it`, `a_file_nobody_else_opens_is_leased_and_a_newcomer_waits_until_it_is_released`). Where no lease can be taken (a track another account owns, which needs `CAP_LEASE`, or a filesystem without leases) every readable `/proc/<pid>/fd` is looked at for the file's device and inode instead; a process whose folder cannot be read counts as holding the file, unless its `/proc/<pid>/status` says root runs it (every non-root program reads root's folders as closed, so counting those would end the in-place path on every machine; a root program reading another account's track is the risk taken there, `a_track_another_handle_reads_is_held_open_elsewhere`, `a_process_whose_handles_cannot_be_read_holds_the_track_unless_root_runs_it`). `FALLOC_FL_INSERT_RANGE` opens whole blocks at offset zero, the
  head is rebuilt to exactly the old length plus them (`Blocks`; an Ogg head only where its page
  count stays) and written over the old head and the inserted room, so the audio behind it never
  moves. The order is the crash safety: journal written and synced, range inserted and
  `sync_all`ed (the head's in-place writes must never reach disc ahead of the insertion), head
  written, `sync_data`, journal removed. A refusal before the insertion leaves nothing and falls
  back to the copy; a failure after it is taken back (the old head written at its shifted place,
  then the range collapsed, so a crash between is still a file the journal mends) and answers the
  error. **A page landed in place can be taken back:** before the first page `Undo::kept_beside`
  writes and syncs a journal (`.<name>.<pid>-<n>.resonate-undo`: the length before and after, how
  far the audio was shifted, each changed page's bytes before and after, which may differ in
  length at a tail, FNV-1a check; `RSUNDO01`), removed once pages sync; a failure rolls back at once (`set_len` back, then the
  old bytes). **An undo kept under the spool names its track:** `RSUNDA01` in place of `RSUNDO01`
  and the track's canonical path in place of its bare name (`Journalled::Away`; a journal beside a
  track must carry the bare name and one in the spool the path, each refused read as the other); it
  is mended with the spool's whole copies by `mend_what_was_written_back_from_elsewhere`, under the
  same owner check, and only where the track it names carries the name the journal's own name does
  (`a_page_landed_where_the_folder_refuses_an_undo_keeps_one_under_the_spool`,
  `a_write_cut_short_whose_undo_was_kept_under_the_spool_is_rolled_back_whole`,
  `an_undo_kept_under_the_spool_by_another_user_is_not_rolled_back`,
  `an_undo_kept_under_the_spool_naming_another_track_than_its_name_writes_nothing`). A dead
  writer's journal is mended by the next write to that track and by the scan, which looks in each
  folder before reading a file there. **Beside the track the spool's guards hold too:** a journal
  or whole copy is looked at only where it is a regular file this user owns
  (`cut_short_and_left_by`, then `ours_to_mend`, which opens it without following a link and asks
  the owner of what it opened), so another account's planted undo in a shared folder, or a link
  named as one, is `Mended::NotOurs` and left where it is
  (`what_another_user_left_beside_the_track_is_passed_over`,
  `a_whole_copy_another_user_left_beside_the_track_is_passed_over`,
  `a_journal_that_is_a_link_is_passed_over`); and the track a journal or copy names, beside or
  under the spool, is opened without following a link (`track_reached`: `OFlags::NOFOLLOW` on Unix, a
  `symlink_metadata` refusal elsewhere), so a link standing in its place writes nothing through it
  (`Mended::TrackNotAFile`, `a_whole_copy_beside_a_link_writes_nothing_through_it`,
  `a_journal_beside_a_link_rolls_nothing_back_through_it`). The writer resolves a link before it
  keeps anything, so what it leaves always names the file itself. **A write mends before it stamps and reads:**
  `FileTags::write` runs `mend_what_dead_writers_left` (the track's journal and whole copies, the
  spool's, a dead writer's staging) before `Taken` stamps the track and before anything reads it,
  on every path (the `id3 ` rechunk and Matroska too), so the mend never moves the stamp the write
  is weighed against nor leaves a dead writer's copy standing beside the track it just rewrote
  (`the_first_write_after_a_crash_finishes_what_the_dead_writer_left_and_then_lands`,
  `the_first_write_after_a_crash_finishes_a_wave_behind_an_id3_tag_before_moving_the_tag_in`). A journal is weighed thus: a length between the two and every byte
  the journal's before or after (a byte past the file's end is not counted) → rolled back, unless
  all after; other length or bytes is another program's, left alone. **A shifted journal is
  carried on, not rolled back:** at the old length with the old head the file is untouched; at the
  landed length every byte of the head must be the old head behind zeros (the room just inserted)
  or the new head, and the new head is then written (`Mended::CarriedOn`); any other length or
  byte is another program's (`insert::tests`).
  **The staged copy is laid out by `Head` too** (`Saving::staged_into`): `Held`, else `Generous`,
  so a write that had to copy leaves the room the next edit lands in place in. **A head that
  outgrew its room is laid while the copy is made, not after** (`outgrown_head`,
  `copied_with_head`): the copy is the new head followed by the audio from where the old head
  ended, read, for an Ogg head whose page count changed, renumbered and sealed again
  (`ogg::renumbered`: only the pages of the rewritten stream's serial, shifted from its first, up to its end-of-stream page, so an interleaved stream and a chained Ogg's later links keep their own numbers), so the audio moves once and `staged_into` finds a head that already holds
  (`a_copy_of_a_head_that_outgrew_its_room_is_made_with_the_grown_head_and_the_audio_whole`);
  `moved` (chunked, backwards where the head grew) remains for a head that outgrows the staged
  copy after all, `laid_head` then renumbering the moved audio where it stands. **Renumbering reads a
  page at a time** between a reader and a sink, so a multi-gigabyte Opus or Vorbis file is never held
  whole (`a_head_that_changes_its_page_count_lands_its_audio_renumbered_as_a_whole_tail_was` and
  `renumbering_a_page_at_a_time_writes_what_renumbering_the_whole_tail_did` hold both against the
  whole-tail renumbering they replaced). Where the head has no layout (a file `Head` does not recognise) lofty writes as
  before.
  **What the rename would lose is kept.** A symlinked track is written where the link points. The
  staged copy is made `0600` (`Held::made_closed`), so a private song's bytes are never open to
  another reader while they are copied, and only once whole gets the file's owner, mode and extended attributes (`carries_what_the_file_did`:
  `chown`, `set_permissions`, every `listxattr` name, via `rustix`). Where any is refused, and
  wherever the file has a second name (`nlink` over one), the whole tagged copy is written back into
  the file's own inode instead (`settled_over`). **On Linux and Android a write back at another
  length waits for the track's readers:** a copy whose length differs from the track's (a head
  grown or shrunk moves the audio behind it) is laid only inside `Shifting::while_alone`, under the
  same write lease as a lengthening, so a decoder holding the track through either name is never
  handed shifted bytes and a newcomer waits until the copy is laid (at most the kernel's lease
  break time); where another handle holds the track nothing is written, the copy goes and the
  write answers `codec::Error::HeldOpenElsewhere`, the tags waiting for a later write
  (`a_track_with_two_names_a_reader_holds_is_not_shifted_under_it`,
  `a_whole_copy_at_another_length_waits_while_a_reader_holds_the_track`). **macOS and Windows
  cannot learn who holds a file** (`Shifting::readers_can_be_asked` is false there), so there the
  copy is written back over the same inode as before, and a player reading the track while its
  head grows may be handed the audio shifted under it: a known limit, chosen over refusing every
  such write. A write back at the track's own length lays only the pages that differ and moves no
  audio, so it goes ahead whoever reads, everywhere
  (`a_whole_copy_at_the_tracks_length_is_laid_whoever_reads_it`). The spool's write back follows
  the same rule. Before that window the synced copy is renamed
  `.<name>.<pid>-<n>.resonate-whole` (`journal::WholeCopy`); a write-back failing part way renames
  it `.resonate-torn` and answers `codec::Error::WrittenBackPartway`. **A kept name is never taken
  from another writer:** a pid is not unique across pid namespaces (Flatpak), so a journal, whole or
  torn name may already stand. The journal is made `create_new` and the copy renamed without
  replacing (`resonate_core::unreplacing::renamed_over_nothing`, the move the library shares: `renameat2(RENAME_NOREPLACE)`, else a hard link then
  unlink, else a name reserved by `File::create_new` and renamed onto, never a name checked and
  renamed over
  (`a_move_with_no_exclusive_rename_and_no_link_keeps_a_competing_name_and_lands_under_a_fresh_one`)); a name found taken is left as it stands and the next count tried
  (`under_a_fresh_name`, `NAMES_TRIED_AT_MOST` of them, then the write is refused as
  `AlreadyExists`), and only a file this writer made is removed when its own write fails, so what
  another writer kept stays for the sweep and the mend
  (`a_journal_name_another_writer_holds_is_left_whole_and_a_fresh_one_taken`,
  `a_whole_copy_name_another_writer_holds_is_left_whole_and_a_fresh_one_taken`,
  `a_whole_copy_kept_elsewhere_leaves_another_writers_under_the_same_name`,
  `a_torn_name_another_writer_holds_is_left_whole_and_a_fresh_one_taken`,
  `a_write_finding_every_journal_name_taken_is_refused_and_leaves_each_as_it_was`). **The whole copy says what the
  track was:** `stood_beside` appends an FNV-1a hash of each 4 KiB page of the track as it stood,
  both lengths and a check, `STOOD_MAGIC` last; the write-back lays the copy over in page-aligned
  chunks (`laid_over`, writing only the runs of pages that differ from the track). A dead writer's whole or torn copy is finished by the next write to that
  track or the scan of its folder, never swept as left over, and only over the one track its name
  resolves to (`track_named_by`; a name cut to fit the limit that two tracks of the folder share
  names none, so the copy stays `Unplaced` whichever track is being written,
  `a_whole_copy_cut_to_a_name_two_tracks_share_is_finished_over_neither`), and only over a track still between the
  two (`Stood::standing`): `Mended::WrittenBack`, `Finished`, `ChangedSince` (a page neither:
  another program's edit, copy dropped), `Unreadable` (record failing its check, or no record at
  all, `Record::Absent`, writes nothing and the copy goes: every release writes the record, so a
  copy without one is planted or another program's, and an empty one would otherwise cut the
  track to nothing, `a_whole_copy_that_records_nothing_of_the_track_writes_nothing_over_it`).
- **A row cut out of a shared file is written into the sheet that cuts it, never into the file.**
  A path with more than one row, or one row carrying a span, is planned by `sheeted.rs` as one
  `SheetWrite` (`Retagging::sheets`): a cut a file embeds (no `sheet_modified`) or whose sheet is not
  found stays `Unwritten::Cut`; a sheet whose mtime is not the rows' `sheet_modified` is
  `Unwritten::SheetChanged` (a scan has not read it). `sheeted::cutting` finds the sheet as the scan
  claims it: the two folders above first, farthest first, then the file's own, sheets in name order,
  each `FILE` resolved through `the_folder_a_cue_names` and `scan::claimed_beside`. A row is its
  sheet track by `CueFile::cut_at` (span start, sample rate). `offered` is weighed against the
  track's settled `TagSet` and mapped by `SheetField::of`: title, artist (`PERFORMER`), composer
  (`SONGWRITER`), ISRC, comment on the track; album (`TITLE`), album artist (`PERFORMER`), barcode
  (`CATALOG`) on the disc; date, genre, disc number and total (`REM`) on the track where its block
  says one already, else on the disc. A disc field the rows disagree on goes to each track where
  the field may (`Placing::Either`) and nowhere where it may not. MusicBrainz ids, sort names,
  numbers and totals have no line and are not written.
- **A sheet is edited line by line, in its own encoding, every other byte kept.**
  `resonate_codec::SheetText` splits the bytes into lines in encoding units (a UTF-16 sheet in pairs,
  the mark left), scopes each line as `cue::read` does (a `FILE` line ends a track that has said no
  `INDEX 01`, else it is the disc's) and answers `own(scope, field)`, the last line saying it.
  `edited` replaces the value after the command (and `REM` name), keeping the line's own bytes up to
  it and its quoting; a field the scope lacks becomes a new line, a track's after its `TRACK` line's
  run before its first `INDEX`, indented as the block is, the disc's ahead of the first `FILE` or
  `TRACK`; `None` removes every line saying it. New text goes through `text::encoded` in the sheet's
  own encoding and line ending: a letter the code page lacks is `codec::Error::SheetUnspellable`
  (refused, never carried into UTF-8 as a renamed `FILE` line is), a value with a line break
  `SheetValueUnwritable`, a track named twice or not at all `SheetTrackNotNamedOnce`.
- **A sheet lands as a held staged copy, checked, renamed over, read back.** `sheeted::written`
  re-reads the sheet and refuses it where any line no longer says what the plan read (`was`);
  `landed` writes `.<name>.<pid>.resonate-staging` beside where a link points, noted in
  `staged_writes` and `Held` from creation, `sync_all`s it, carries owner, mode and xattrs, weighs
  the sheet's bytes once more against those it edited (`ChangedWhileWritten`), renames it over and
  syncs the folder; `retag::run` under `--apply` sweeps a dead writer's staging first
  (`organise::sweep_what_a_dead_writer_staged`). **Read back from the sheet**: every edited line
  must say its value and every offered field read back off the track `cut_at` names, else
  `Unwritten::Unconfirmed`. The catalog follows (`sheets_retagged`): every row of the file takes the
  new `sheet_modified` and the `tagged_title`/`tagged_artist` its track now reads as (`titled`), so
  the next scan reads it unchanged and keeps `answered`
  (`a_name_answered_for_a_cue_cut_row_is_written_into_its_track_of_the_sheet`,
  `a_sheet_in_a_code_page_is_written_in_it_and_a_name_it_cannot_spell_is_refused`,
  `a_sheet_edited_since_the_scan_read_it_is_not_written_over`).
- **A sheet write is on the same undo as the files.** `retagged_sheets` (the fourth migration step)
  keeps `(sheet, scope, field)` (scope `-1` the disc, else the track number), the audio file it cuts,
  the line's own value before (`was`, `None` where the scope said none) and what was written,
  noted in the transaction `retag_to_be_written` notes the files in and cleared with them when a
  run begins; a sheet that failed loses its notes, or has the old ones put back on a walk back.
  `sheeted::undone` plans each sheet from them, keeping only lines still saying what was written,
  so an untouched sheet comes back byte for byte and walking the walk back writes the run again
  (`a_tag_run_written_into_a_sheet_is_put_back_byte_for_byte`); `retag_walks_back` asks both
  tables. **The notes follow the sheet and the file** (`sheeted::notes_follow_the_sheet`,
  `notes_follow_the_file`): `organise::files_moved` rekeys `sheet` by each move's sidecars and `file`
  by each file it moves (a note at the destination dropped first), organise's walk back through the
  same reversed moves; the scan's move pairing rekeys `file` through the same call and, as it cannot
  see a sheet, `notes_follow_a_sheet_moved_beside` carries the old sheet's place to the audio's
  (the folders they no longer share, the sheet's place within them) and rekeys only where the sheet
  is gone from where it stood and a file stands at the new place; a sheet that moved by itself, or
  to a place that does not mirror its audio's, keeps its old key and is put back by nothing
  (`a_tag_run_written_into_a_sheet_is_put_back_after_organise_moved_the_sheet_and_its_file`,
  `a_tag_run_written_into_a_sheet_is_put_back_after_a_hand_move_the_scan_followed`).
- **The catalog follows the file, which the next scan reads.** A write changes size and mtime, so
  `files_retagged` writes both back (next walk: row unchanged), stamped as `TagSink::write` returns
  and before the read-back, so another program's edit landing while the write is read back leaves
  the row behind the file and the next scan reads it
  (`an_edit_another_program_lands_while_a_write_is_read_back_is_read_by_the_next_scan`), and `tagged_title`, `tagged_artist`,
  `title_sort`, `artist_sort`, only for fields it wrote (an unrecorded corrected title would read as
  the tagger moving it and null `answered`). A written file's `track_studies` and `unstudied` rows
  are held across the follow (`analysis.md`).
- **A write is confirmed by reading it back; an unconfirmed one is not followed.** `written`
  re-reads through `TagSource` after `TagSink::write`, weighing every edit, taken field, rating and
  picture; a mismatch leaves `Unwritten::Unconfirmed`, catalog unmoved. **A WAV whose ID3v2 tag
  stands before its `RIFF` header has the tag moved into the RIFF** (lofty does not recognise such a
  file): `FileTags::write` stages a copy that is the RIFF plus the tag's bytes as an `id3 ` chunk
  and settles that copy in the file's place, staged beside the file or, where its folder refuses a
  new file, under `spool::kept_under` and written back into the track's own inode as any other
  copy kept elsewhere (`Rechunked`,
  `a_wave_behind_an_id3_tag_in_a_folder_nothing_may_be_created_in_is_written_all_the_same`); **a copy that stops short of the size its `RIFF` declares
  is refused** (`chunked` answers `InvalidData`), since the chunk would land inside the `data` chunk's
  declared span and play as noise (`a_wave_cut_short_behind_an_id3_tag_is_refused_and_never_gets_its_chunk_inside_the_audio`).
  **The chunk lands on a word:** RIFF chunks are word-aligned and both `riff.rs` and lofty step over
  a pad byte after an odd chunk, so where the `RIFF` size is odd `chunked` writes the pad byte first
  (taking up a zero the file holds there uncounted, so no stray byte is left past the RIFF) and
  counts it in the size it writes; the tag moved in is then read by both
  (`a_tag_moved_in_from_before_a_riff_of_odd_size_lands_on_a_word_the_riff_counts`,
  `a_wave_of_odd_size_behind_an_id3_tag_keeps_its_tags_when_one_is_written`).
  **Writer and reader share one bound on that chunk**: `riff.rs`'s `MAX_ID3_CHUNK_BYTES` is lofty's
  read allocation limit (`GlobalOptions::DEFAULT_ALLOCATION_LIMIT`, 16 MiB), so a chunk the writer
  lays down is one both readers take. A leading tag past it is refused before anything is staged,
  and so is a tag (a picture, mostly) that would grow a WAVE's or AIFF's chunk past it, its size
  measured by dumping the tag as it would be saved (`Saving::id3_bytes`; a DSF's or DSDIFF's tag is
  held to the same bound by `chunks_its_id3`, since lofty reads theirs under the same limit): both answer
  `Error::Id3ChunkTooLarge`, naming the size and the bound, rather than lofty's `TagsUnread` on
  the staged copy
  (`a_leading_id3_tag_past_what_its_chunk_is_read_at_is_refused_by_its_size_before_anything_is_staged`,
  `a_picture_that_would_grow_a_waves_id3_chunk_past_what_it_is_read_at_is_refused_before_anything_is_staged`,
  `a_waves_id3_chunk_is_read_up_to_the_bound_its_writer_keeps_to_and_passed_over_past_it`).
- **A DSF or DSDIFF file takes its tags as an ID3v2 tag, lofty's writer laying it where the DSD
  reader looks**: a DSF's at the end of the file, the header's metadata pointer and total size
  rewritten to it; a DSDIFF's as an `ID3 ` chunk at the end of the `FRM8` form, the form's size
  rewritten (an `ID3 ` chunk elsewhere is taken out and the new one appended, so it is the last,
  the one the reader reads). Both take the same staged or in-place landing, undo and read-back as
  every other format; the sound, DST frames included, stays byte for byte
  (`every_field_two_artists_and_a_cover_written_into_a_dsd_file_read_back_with_its_sound_whole`,
  `a_dsd_files_tag_grows_and_shrinks_where_it_stands_with_its_sound_whole`,
  `a_dsd_write_cut_short_where_it_stands_is_rolled_back_by_its_undo_to_the_bytes_it_had`).
  **A header that would put the tag inside what the file holds is refused before anything is
  written**: lofty lays a DSF's tag where the metadata pointer points, else at the declared total
  size, and a DSDIFF's at the end of the form, trusting either, so a total short of the `data`
  chunk or a form ending inside a chunk would splice the tag into the sound. `lands_clear_of_the_sound`
  reads where it would land and how far the header declares the file to reach (`tag_room` in
  `dsd/dsf.rs` and `dsd/dff.rs`, a `TagRoom`) and answers `Error::TagWouldLandInside`
  (`a_dsd_file_whose_header_would_put_its_tag_inside_what_it_holds_is_refused_and_left_whole`).
  **A DSDIFF's edited-master chunk (`DIIN`) is left as it is but for what is taken away**: the
  reader prefers the ID3 tag and `DIIN` fills only what it leaves empty (`audio.md`), so a title or
  artist edited into the ID3 tag reads back as the edit with `DIIN` untouched, the master's own
  words kept as it wrote them, and nothing past `DIIN` moved. A title or artist
  *taken* would read back from `DIIN`, so `cleared_elsewhere` takes it out of `DIIN` too (lofty
  rewrites the chunk's `DITI` or `DIAR`)
  (`a_title_edited_in_a_dsdiff_file_its_edited_master_names_reads_back_as_the_edit`). Another
  player reading `DIIN` first still sees the master's own title.
- **`Library::retag` takes the `Walk` guard** (the pass rewrites sizes and mtimes a scan's snapshot
  was taken against); a second caller gets `Error::AlreadyWalking`. A vaulted row is
  `Unwritten::Vaulted` (`vault.md`).
- **The preview is the plan.** One `Retagging` is built, handed to the apply or not; a failing write
  moves from `Retagging::writes` to `passed_over`. The tags part of *Rescan, refresh and retag* draws the same plan
  (`ui.md`).
- **The last applied run can be put back.** Every write carries a `Held`: each touched field as read
  before, the rating where changed, a replaced picture. The apply notes it in `retagged` and
  `retagged_fields` with whether the write added the album's cover; a run's first page writing
  anything clears the previous run's notes. **Note before files**: `apply` notes every planned write
  of a page (`Library::retag_to_be_written`) before touching one, then follows the catalog and
  forgets the notes of failed or cancelled writes in one transaction (`files_retagged`); an
  unwritable note stops the run before any file. A write that landed but reads back otherwise keeps
  its note (`Noted::keeps_a_note_of`). The note keeps what the run wrote beside what it replaced
  (`retagged_fields.wrote`), and the walk back leaves a field whose file no longer holds what was
  written. `RetagOptions::undo` plans from that record, not the catalog: each field read before
  written back, one the run added removed (`Writing::taken`), an added cover taken out
  (`Writing::unpictured`), rating put back; through the same `apply`, so putting the walk back
  writes the run again, a walk back noting the cover its file held just before (or none) so that
  undoing the undo returns the file to it
  (`undoing_an_undo_that_took_a_cover_away_puts_the_cover_back_and_one_that_put_a_cover_back_takes_it_off_again`,
  `undoing_an_undo_that_put_a_cover_back_over_another_returns_the_file_to_the_cover_it_held`). **A walk back cut short leaves the rest to the next**: `Noted::walking_back`
  holds the record read; a write that fails or reads back otherwise has its old note put back
  (`note_again`); unless every noted file was put back (`retag::walked_back`) the files that were
  lose their notes; a cancellation, a refusal and a file gone missing each keep the notes of the files
  left unfinished, through a sink that holds or refuses a write
  (`a_tag_walk_back_cancelled_between_files_keeps_the_notes_of_those_it_did_not_reach`,
  `a_tag_walk_back_that_a_file_refuses_keeps_that_files_notes_for_the_next_one`,
  `a_tag_walk_back_that_finds_a_file_missing_keeps_its_notes_until_the_file_is_back`). `resonate tag --undo` previews, `--undo --apply` writes; the tags part of *Rescan, refresh and retag*
  offers *Put the last run back* behind a second press wherever `Library::retag_walks_back` says a
  run is noted. **A replaced picture is kept once**: `retagged_pictures`, `retagged.picture_id`:
  `KeptPictures` weighs each against the last eight kept (`PICTURES_WEIGHED_AGAINST`), by pointer
  then bytes; `run` drops `Held::picture` from every write once its page is applied; the walk back
  reads each picture by id as a file first asks for it (`PicturesPutBack`).
- **The record follows the file.** `retagged` and `retagged_fields` are keyed by path, so
  `organise::files_moved` (organise's apply and its walk back, the scan's move pairing in
  `moves::follow`) moves both to the new path beside `tracks.path`, a record the destination held
  dropped first: a tag run organised or moved by hand afterwards is still put back
  (`a_tag_run_is_put_back_after_organise_moved_the_files_it_wrote`,
  `a_tag_run_is_put_back_after_a_hand_move_the_scan_followed`).
- **Rows are read a page at a time; a file is never split across two.** `retag::run` walks the
  catalog through `paged::Paging`: `ROWS_A_PAGE` (2 048) rows in path order past the last path
  handed out, the rows of the file a page ended in held back for the next, the page doubled where
  one file's cue rows fill it. Each page is planned and, under `--apply`, written and followed
  before the next is read; release totals are read once. Memory holds only the plan's writes.

## Deleting

- **A deleted track goes to the trash with its own sidecars; its listens stay in the totals.**
  `Library::delete_tracks` (`deleted.rs`): `Walk` guard; distinct paths of the tracks
  (`Error::UnknownTrack` for an unheld id); each file moved to the freedesktop trash
  (`trash::send`, hand-written to the Trash spec, pure Rust, its `DeletionDate` the wall clock at that moment, `Calendar::second_of_the_day`, so a day the clocks change is dated as the clock read; refused:
  logged, `Deleted::kept`, rows left). **Already gone needs evidence**: a trash answering
  `Removal::AlreadyGone` settles the file as removed only where `OutOfReach::has_gone` agrees (the
  same weighing as a playlist's `gone_from`: the stat says `NotFound` or `NotADirectory`, on no
  volume the catalog finds unmounted, under no root whose folder is missing and no desktop mount
  point nothing stands at, its folder or the nearest standing one above holding something), so a
  file on an unplugged drive or behind a refused stat (a Mac's and Windows's trash answer gone
  where `exists` is false, which a refused stat also is) is `Deleted::kept` with its rows, its
  marks taken back
  (`a_song_deleted_on_a_drive_not_plugged_in_keeps_its_row_and_mark_and_one_gone_by_hand_is_settled`,
  `a_file_the_trash_called_gone_though_its_stat_was_refused_keeps_its_row_and_mark`). **A desktop's trash can stand in**: `Library::trash_through`
  takes a `Trashes` (answering a `Removal`) that replaces the hand-written bin for every file and
  sidecar, so a sandbox whose own `XDG_DATA_HOME` is not the desktop's trash does not hide a
  deleted song; the binary registers one under Flatpak (`/.flatpak-info`, `trashing.rs`) over
  `resonate_mpris::trash_through_the_portal` (`org.freedesktop.portal.Trash.TrashFile`, the file's
  descriptor passed, never a symlink's: `mpris.md`; zbus is not a library dependency), a portal that refuses or cannot be
  reached being `Kept` (`a_file_the_desktops_trash_would_not_take_is_kept_with_its_row`).
  **A Mac's is always Finder's Trash** (`trashing::FindersTrash`, the binary's: the `trash` crate
  told `DeleteMethod::NsFileManager`, so `trashItemAtURL` moves the file and no Automation
  permission is asked, at the cost of Finder's *Put Back* on some systems), since the freedesktop
  bin this crate writes by hand would hide a deleted song in `~/.local/share/Trash`, a folder no Mac
  shows; the hand-written bin still compiles and is tested there, and nothing reaches it.
  **No trash is no deletion**: a file that cannot be trashed
  (`Error::Trash`, `Error::NoTrashFor`) is kept with its rows, never removed for good. The bin is
  `$XDG_DATA_HOME/Trash` (else `~/.local/share/Trash`; `Library::trash_into` overrides the data
  home, which tests set) where it is on the file's device, else `$topdir/.Trash-$uid` at the
  file's mount point (the shared `$topdir/.Trash` is not used); folders `0700`. **The device is
  compared before the home trash is made** (`trash::would_lie_on`, the device of the nearest existing
  ancestor of it), so a file on another disc reaches its own disc's trash where the home trash could
  not be made there, and a home trash that cannot be made on the file's own disc still reports its
  error (`a_file_on_another_disc_reaches_its_own_discs_trash_when_the_home_trash_cannot_be_made`,
  `a_home_trash_that_cannot_be_made_on_the_files_own_disc_still_reports_its_error`). **A volume's
  `.Trash-$uid` is used only where it and its `files` and `info` are real folders (never a link)
  owned by the uid and closed to group and others** (`Owner::keeps_alone`, as the spool's,
  `trash::kept_alone`), else `TrashOp::KeepAlone` and the file is kept, since on a shared or second
  disk another user may have made that folder first
  (`a_volumes_trash_that_is_a_link_or_open_to_others_is_refused`). A name is
  `named_within`-cut to leave room for `.trashinfo` and a discriminator (`name`, `name.1`, ...),
  its `info/<name>.trashinfo` created `create_new` first, written, synced and its folder synced,
  then the file moved by `unreplacing::renamed_over_nothing`, which never replaces a file trashed
  meanwhile (that name's record is taken back and the next discriminator tried:
  `a_name_taken_in_the_trash_meanwhile_is_never_moved_over_and_its_record_is_taken_back`), the
  record removed if the rename fails, and `files` and the folder the file left synced after; a deletion run holds one `deleted::Run`, whose `trash::Suffixes` remembers per `info` folder and name the next discriminator to try, so a batch of same-named files starts there instead of replaying every occupied one, and a single `send` or a later run starts at the plain name (`a_batch_of_same_named_files_takes_a_bounded_number_of_attempts_each_and_keeps_every_record`, `a_run_that_begins_again_starts_from_the_plain_name`); `Path=`
  percent-encoded (relative to `$topdir` there), `DeletionDate` the listener's local time.
  **Sidecars go with the file that was removed** (`deleted::sidecars_of`): a `<stem>.lrc`
  (any case) unless another audio file in the folder shares the stem, and a `.cue` in the same
  folder every `FILE` of which names this file and no other (`scan::claimed_beside`); a sheet that
  also cuts another file, names another folder or cannot be read stays. A sidecar the trash
  refuses beside a file it took stays where it is and is named in `Deleted::sidecars_kept`, which
  the window's toast counts and `resonate dedupe` lists
  (`lyrics_the_trash_refused_beside_a_song_it_took_stay_and_are_told_as_kept`). **The folders the files
  left are pruned** up to, never including, a root, by `organise::prune_the_emptied` (only a
  folder with nothing in it). Per path gone, one transaction: drop `wants` naming a release row
  its tracks fill or offering the path (else the next poll refetches it), **copy the path's
  `listens` into `unheld_listens`** (so `Statistics` plays and time stay; tracks, albums and
  artists heard and the most-heard lists read `listens` alone and shrink; a file restored from the
  trash and rescanned is credited again by `history::credit_the_unheld`, as the listens it was,
  told to nobody twice:
  `a_track_deleted_and_restored_gets_back_its_listens_as_they_were_and_tells_none_of_them_again`), drop every `tracks`
  row at it (plays, listens, studies cascade), then `store::sweep_orphans` and
  `alternatives::settle`. **A deletion is remembered for the sync**: before the first file goes a
  transaction of its own notes the keys of each row and of its `songs_received` rows in
  `songs_deleted` (the fourteenth migration step; `synced::keys_deleted_with`,
  `deleted::note_before_removing`), since a row whose file is gone reads as not held, and a file the
  trash refused has its keys taken back after the pass (`deleted::settle`), so a followed playlist or favourite does not
  fetch the song back from another device. **A removal under way is kept in the catalog until it
  settles**: the same transaction notes each path in `removals_pending` (`why`: a fold 0, a delete
  1, a delete from every device 2) and each key it marked in `removal_marks` (`anew` where the key
  was not marked before), and one transaction after the files were tried takes back the marks of
  the files kept (a key `anew` and held by no other removal under way; a file settled as removed
  clears `anew` on the keys it shares with a removal still pending), queues what every device
  is told, forgets the rows of the files gone and drops their pending rows together, so each
  happens once. A run that ends between the two leaves its paths pending: the next deletion,
  under the `Walk` guard, the catalog's open, where it can take the guard
  (`settle_removals_left_under_way`; another process walking leaves them), and the start of a
  scan, under its guard before it walks (`settle_removals_before_a_scan`, so a scan never prunes
  the row of a file a removal moved before the notice for every device was queued), weigh each file
  (`deleted::found_at`): standing is kept, gone by `OutOfReach::has_gone` is settled as removed,
  and out of reach stays pending
  (`a_removal_left_out_of_reach_waits_and_never_takes_back_a_mark_a_removed_copy_shares`,
  `a_run_ended_before_the_file_moved_takes_its_mark_back_once_reopened_and_tells_no_device`,
  `a_run_ended_once_the_file_moved_is_settled_once_reopened_and_tells_every_device_once`,
  `a_run_ended_once_the_file_moved_is_settled_before_the_next_deletion_of_the_same_catalog`,
  `a_run_ended_once_the_file_moved_is_settled_by_a_scan_when_the_open_met_another_walker_and_tells_every_device_once`).
  `forgive_deletion` and `forgive_deletions` pass over a key `removal_marks` holds, since the
  song is still held while its file moves (`sync.md`); folding a copy (`Why::Folded`) notes nothing, and the
  mark is forgiven by *Sync now* or once the song is held again (`sync.md`)
  (`a_song_deleted_from_the_app_is_remembered_and_one_folded_into_its_twin_is_not`). **A song deleted from every device**
  (`Library::delete_tracks_everywhere`, `Why::DeletedEverywhere`) is the same deletion, marks
  included, and in the transaction that forgets the files `deleted::settle` reads the recordings at each
  file still catalogued (`synced::recordings_at`) and queues the recording of each
  file that went (removed or already gone, never one the trash kept) in `songs_deleted_everywhere`
  with the wall time of the delete in nanoseconds (`deleted`), which the sync reads
  (`deleted_everywhere_to_tell`, the time as `DeletedEverywhere::at`) and empties once its ledger
  holds them (`deletions_told`, `sync.md`). The queue asks nothing of the sync, so a deletion made
  while sync is off or never set up waits there for the first look that runs, which stamps it when
  it was made. **A deletion another device told** (`Library::take_deletion(recording,
  before)`) deletes through `delete_tracks` only the copies holding the recording (every row
  `synced::every_row_holding` finds, hidden ones too, kept by `everywhere::copies_of` under
  `Naming::Surely` only where every recording at the path is one `Recording::surely_names`:
  `sync.md`) whose `tracks.added` is
  before the moment the ledger passes (the earlier of the tombstone's stamp and when this device
  heard it, `sync.md`) and that are a whole file alone at their path, so a song added again
  after the deletion stays and a cut never takes the other songs of its file;
  `added_by_hand_since` answers whether a copy was added after a moment by anything but a sync
  landing (a path `songs_received` names), which answers the deletion for every device
  (`a_song_deleted_everywhere_waits_to_be_told_and_one_the_trash_refused_or_deleted_here_does_not`,
  `a_deletion_another_device_told_takes_only_the_copies_older_than_it`,
  `a_deletion_named_without_a_recording_id_takes_only_the_copy_of_its_album_and_length`,
  `a_song_landed_from_another_device_is_never_added_by_hand`,
  `a_catalog_from_before_songs_were_deleted_everywhere_keeps_its_marks_and_tells_nothing`). A vault object no row names leaves the vault; one that will not go
  waits for `prune_the_vault`. The window asks first (`ui.md`).
  (`deleting_a_track_removes_its_file_and_its_row_and_leaves_the_rest`,
  `deleting_a_track_takes_its_lyrics_and_the_sheet_that_cuts_it_alone_and_the_folder_it_emptied_and_keeps_the_listens`,
  `a_file_with_no_trash_to_go_to_is_kept_with_its_row`)

- **Files holding the same bytes are folded into one song.** `Library::identical_copies` (`copies.rs`)
  reads every whole-file row (one row at the path, no span, not vaulted, a size above zero) and
  groups them by the catalogued `file_size`, so only files sharing a size are ever read. Each such
  group goes through `identical_among` (`identical.rs`, the phones' `identical_songs` calls it too,
  over documents): every file is digested (a streamed hash of the whole file; a file that will not
  open is left out), files sharing a digest are confirmed byte for byte against their class's first
  (so a collision never folds), and a class of two or more is
  a song and its copies, whatever the names or folders. Which file is kept is deterministic: a
  name not ending ` (N)` before one that does, then the path that sorts first, so the choice does
  not depend on scan order or row ids (`kept_first` over `names_a_numbered_copy`, `identical.rs`); the
  phones keep the song playing, else by the same `kept_first` on the file's name. What a fold hands
  over stays each catalog's own (`copies::handed_over` over `tracks` by path, the phones' over
  `documents` and the tables referring to one), since the two schemas share no row. A file ending
  ` (N)` that joins no class is `Copies::differing` and stays. It is a plain call to run off
  the window's thread (the CLI and `LibraryModel::find_identical_songs` do). **A fold weighs each
  pair again before it changes either**: `fold_copies` takes the `Walk` guard, then
  `copies::still_identical` reads both rows by id (still at the previewed paths, whole files,
  sharing a catalogued size) and the two files (regular files of that size, byte for byte the
  same); a pair that fails any of it was edited, moved or forgotten since the preview, is left
  as it is and named in `Deleted::changed_since_found`, which the window's toast counts and
  `resonate dedupe` lists, while every other pair still folds
  (`a_pair_changed_or_forgotten_since_it_was_found_is_not_folded_and_the_rest_still_are`). For
  the pairs that stand it hands each copy's plays, last
  play, favourite, listens, playlist entries, queue rows and `songs_received` row to the song in
  one transaction (`copies::handed_over`, which zeroes the copy's `plays` once they are the song's, so a copy the trash refuses and the next run finds again adds nothing twice, `a_copy_the_trash_refused_is_folded_again_without_adding_its_plays_twice`), then trashes the copies as any deletion under the same guard.
  `resonate dedupe` previews, `--apply` folds
  (`a_copy_numbered_beside_its_song_is_folded_into_it_and_one_that_differs_is_left`,
  `files_holding_the_same_bytes_under_different_names_are_folded_into_the_one_not_numbered`,
  `files_of_one_size_holding_other_bytes_are_not_identical`). The window's
  *Identical songs* page (`ui.md`) calls the same two functions, so the terminal and the window
  fold the same copies.

## Re-compressing a FLAC

`recompress.rs` writes a FLAC again, smaller or under a lower ceiling, and keeps the original
whenever the copy is not both verified and smaller. `recompressing.rs` is the pass over the
library, `db/recompressing.rs` the rows it reads.

- **`Ceiling` is the highest quality kept**: `Kept` (bit for bit), `Studio` (96 kHz, 24 bits),
  `High` (48 kHz, 24 bits), `Cd` (44.1 kHz, 16 bits). `Ceiling::as_str` spells each as the terminal's `--to` does
  (`kept`, `96k`, `48k`, `cd`), which the `recompress-to` key the window keeps is read through
  (`Ceiling::parse`, `a_ceiling_reads_back_from_its_spelling_and_no_other`). `Ceiling::shape_for` takes the source's
  `SoundShape` and answers the shape written: the depth is the lesser of the source's and the
  ceiling's; a rate within the ceiling is kept, one above it takes the highest rate of its own
  family that fits (44.1 kHz's: 44.1, 88.2, 176.4; 48 kHz's: 48, 96, 192), so 192 kHz under
  `Studio` is 96 kHz and 176.4 kHz is 88.2 kHz, and `Cd` is always 44.1 kHz. A source the encoder
  cannot write (above 96 kHz or 24 bits) under `Kept` is `KeptOriginal::BeyondTheEncoder`
  (`a_ceiling_takes_the_highest_rate_of_the_sources_family_under_it_and_the_lesser_depth`).
- **One seam, two callers**: `recompress_into(sources, location, RecompressStage, ceiling, halt)`
  reads a location through `Sources` into a stage the caller made and holds, so the phones stage
  outside the document (`mobile.md`); it answers `Recompressed::Smaller(Shrunk)` (bytes before and
  after, the shapes from and to) or `Recompressed::Kept(KeptOriginal)`, and removes the stage
  itself unless it answers `Smaller`. The desktop's `recompress_in_place` stages beside the file
  (`.<name>.<pid>-<n>.resonate-recompress`, cut by `naming::named_within`, held under
  `writer::Held` for its whole life, a dead writer's swept at the next run) and swaps it over the
  file with `file_facts::replace` only where the file's size and modification stamp are as read
  (`ChangedMeanwhile`), it has no other hard link (`HeldUnderOtherNames`, since the other names
  would keep the old bytes) and the copy carries its owner, mode and attributes
  (`carries_what_the_file_did`, else `AttributesNotCarried`).
- **The header is carried, not rewritten**: `resonate_vault::FlacHead` reads every metadata block
  (bounded at 64 MiB and 1024 blocks, the tags around the stream counted in) and the copy carries
  each one byte for byte but the seek table, which names places in the old frames, so every Vorbis
  comment and picture is kept as it was. A file that is no FLAC is `NotAFlac`; one whose head or
  tags cannot be measured is `HeadUnread(HeadFault)`, `TagBeforeTheStream` where an `ID3` opening
  leads to no `fLaC` and `TagAfterTheStream` where the tags at the end claim more than the file
  holds.
- **The tags around the stream are carried whole**: the ID3v2 tags before `fLaC` (`FlacHead::ahead`)
  and the ID3v1, enhanced ID3v1, APE, Lyrics3 and footed ID3v2 tags after the last frame
  (`FlacHead::after`) are measured by the codec's walkers (`past_leading_tags`,
  `before_trailing_tags`, the ones the codec bounds a FLAC's decode with and `bare.rs` sheds them
  with) and held as bytes. The copy is written
  as the original was laid out: `ahead` first, then the stream (`FlacWriter::over` starts at the
  file's position and rewrites its header there), then `after`, so a reader that knows those tags
  reads them as before (`tags_before_and_after_the_stream_are_carried_byte_for_byte_and_still_read`).
  The encoder's size ceiling is the original's less both, so `Shrunk::after` is the whole copy. The
  source is decoded through `Decoder::open`, which already ends a FLAC before the tags after its
  frames (`audio.md`), so the last frame is heard; the copy is verified before `after` is written,
  then `after` is appended and synced.
- **A cue sheet follows the rate**: under a new depth alone the CUESHEET block is carried as it
  was; under a new rate `rescaled.rs` reads it (`CueSheet::read`, refusing a body whose tracks and
  indices do not add up to its length as `TiedToTheSamples(BlockKind::CueSheet)` before decoding)
  and, once the encoder has the new length (`FlacWriter::frames_pushed`), writes it anew at the
  same length through `FlacWriter::finish_carrying`, which refuses a header of another size
  (`HeadResized`). Every place moves to the nearest sample of the new rate in integer arithmetic,
  half rounded up; an index, relative to its track, is moved as the absolute place it names and
  taken back off the moved track, so a track and its indices round alike; a place past the new end
  is held at it; the lead-out (the last track) is the new length. A sheet flagged CD-DA stays one
  only where the new rate is 44.1 kHz and the new length a whole number of CD frames (588
  samples), its places then rounded to the nearest frame; otherwise the flag is cleared, the
  lead-in made 0 and a lead-out numbered 170 renumbered 255, as a sheet that is no disc's is
  written, since a disc's frames mean nothing at another rate and the places stay exact for a
  player (`a_cue_sheet_under_a_new_rate_has_every_place_moved_to_it_and_its_lead_out_at_the_new_end`,
  `a_disc_sheet_landing_on_44_khz_keeps_its_flag_with_every_place_on_a_disc_frame`). A FLAC whose
  embedded sheet names audio tracks is cut into rows by the scan, so `Library::recompress` refuses
  it as `CutBySheet` before this; the phones' `recompress_into` and a sheet naming no audio track
  reach it.
- **An application block keeps the original under a new shape**: its body belongs to another
  program and may describe the samples, so a new rate or depth with one is
  `TiedToTheSamples(BlockKind::Application)`; kept bit for bit it is carried
  (`an_application_block_is_carried_as_it_was_and_keeps_the_original_under_a_new_shape`).
- **Verified both ways before it is kept**: the source's decoded samples are hashed as FLAC hashes
  them (`SampleDigest`) and must match the MD5 and frame count its STREAMINFO declares
  (`DisagreesWithItsDigest`); kept bit for bit, the copy's digest must be the source's; and the
  copy is decoded whole (`heard_at_depth`) and must hash to the digest and frames the encoder
  wrote (`Unverified`). A resampled copy goes through `resonate-dsp`'s `Resampler` at
  `Quality::VeryHigh`, linear phase, then triangular dither (`NoiseShaping::Threshold` at 16 bits
  and below). The encoder (the vault's `FlacWriter`) stops writing once the copy reaches the
  original's size (`NoSmaller`), so a file already tight costs one decode
  (`a_flac_the_encoder_wrote_already_is_kept_byte_for_byte`). A halt is `KeptOriginal::Halted`,
  never an error.
- **`Library::recompress(track, ceiling, halt)`** refuses a cut of a cue sheet (`CutBySheet`), a
  vaulted row (`Vaulted`, since the vault holds its own copy), a codec other than FLAC
  (`NotAFlac`) and a row under no root (`OutsideTheLibrary`) before reading anything, takes the
  `Walk` guard for the swap, and on `Smaller` reads the file back through
  `scan::read_the_landed_while_walking` under the same guard, so the row keeps its id, plays,
  favourite, playlists and listens and its size, format and stamp follow; the studies of a file
  whose size moved are forgotten by `track_studies_forget_a_changed_file` and studied again.
  **`Library::recompress_all(ceiling)`** is a `PassKind::Recompress` pass over
  `recompress_candidates` (every whole FLAC row under a root, not vaulted, not cut), a
  `RecompressHandle` whose `RecompressProgress` counts weighed, smaller, kept and failed files
  and the bytes before and after (`RecompressStats::saved`), reading the files that shrank back
  `LANDED_READ_AT_ONCE` (32) at a time; a file that fails is warned and counted, the pass goes on
  (`a_flac_written_plainly_is_compressed_smaller_bit_for_bit_and_keeps_its_tags_picture_and_row`,
  `a_96_khz_24_bit_flac_under_the_cd_ceiling_becomes_44_khz_16_bit`,
  `a_copy_that_does_not_read_back_as_it_went_in_keeps_the_original`,
  `a_cue_sheets_cut_and_a_vaulted_row_are_refused_and_their_files_left`,
  `a_pass_over_the_library_shrinks_what_it_can_and_counts_what_it_saved`). A copy is spoiled for
  the test of its verification through `faults::spoil_the_copies_of`.

## Bookmarks

- **A bookmark is a place in one row, kept under the row's id.** `bookmarks` holds `track_id`
  (`REFERENCES tracks(id) ON DELETE CASCADE`), `at` (nanoseconds into the row, as the row plays it:
  a cut's place counts from its own start), an optional `name` (blank is none) and `made`.
  Keyed by the row's id as a favourite or a study is, it follows the row through a rescan and a
  move (both keep the id) and goes with it when the row is forgotten
  (`a_place_kept_follows_its_row_through_a_move_and_goes_with_it`); a copy folded into its original
  (`dedupe`, an organise that merges copies, a link that reaches its file) hands its places over to the
  original, leaving one already there at the same `at` with the same name
  (`a_copy_folded_into_its_original_hands_over_its_bookmarks_and_the_versions_it_stood_in`). `Library::add_bookmark` answers
  `None` for a row the catalog no longer holds; `bookmarks_of` lists them in order,
  `rename_bookmark` and `forget_bookmark` answer whether anything moved
  (`a_place_kept_in_a_song_is_listed_in_order_renamed_and_forgotten`). **Chapters are a file's other
  cuts**: a file whose chapters were cut into rows (`chapters.rs`, as a cue sheet's) lists them by
  `parts_of_the_file`, every row on the same path with a span, in the order they start; a whole file
  has none (`a_cut_of_a_file_is_listed_beside_the_other_parts_and_a_whole_file_has_none`).
- **A bookmark travels to the listener's other devices** (`sync.md`'s *A bookmark travels*).
  `Library::synced_bookmarks` lists every bookmark as a `SyncedBookmark`: its id and `made`, the row,
  the row's recording and length (a cut's own span, so a bookmark kept in a cut carries the cut's
  length) and the place; `take_synced_bookmark` keeps one from another device on the first copy
  `confirmed_copies` finds for the recording whose length agrees within core's
  `BOOKMARK_LENGTHS_AGREE_WITHIN`, a shown row before a hidden one, and keeps nothing where no copy is
  as long; `rename_synced_bookmark` and `forget_synced_bookmark` touch only the bookmark of that id
  and `made`, and `track_stands` tells sync whether a bookmark's row is still held. Keeping, naming or
  forgetting one here moves `catalog_revision` (`bookmarks_changed`), so a look follows; a write from
  another device moves `synced_revision` too
  (`a_bookmark_from_another_device_lands_on_a_copy_as_long_and_on_no_other`,
  `a_bookmark_kept_in_a_cut_is_told_with_the_length_of_the_cut`,
  `a_bookmark_from_another_device_is_renamed_and_forgotten_only_as_the_one_it_was_kept_as`,
  `a_bookmark_kept_renamed_or_forgotten_here_moves_the_revision_sync_looks_at`). The catalog needs
  no step for it: the key and the bookmarks shown nowhere are the ledger's.

## Files by size

`Library::largest_files(after, limit)` (`db/sized.rs`) lists the files the catalog holds, largest
first, a page at a time: one `SizedFile` a file (path, bytes, codec, `StreamSpec`, `vaulted`, and
every track id it holds in `span_start` order, so a file a sheet cuts is one entry), ordered by
`file_size DESC, path` off `tracks_by_file_size` and paged from the last one's `SizedFile::key`
(`SizedAfter`), never by offset. A vaulted row is listed by its own file's size and flagged, since
the file is still the listener's; the vault's objects are not listed
(`the_largest_files_are_listed_first_a_page_at_a_time_with_a_sheets_cuts_as_one_file`). The window's *Manage storage* page pages through it (`ui.md`).

## Organising

`Library::organise` files every scanned track under a layout (`organise-layout` key, `--as` per run) via
`resonate organise` and the settings pane's *Organising* group. It takes `Library::scan`'s `Walk`
guard and re-keys a sleeve-keyed album after moves land.

- **`Layout`: segments split before pieces are read.** `Layout::read` splits on `/`, then reads
  `Piece::Literal`s and `Piece::Named(Field)`s, so no `/` reaches a literal or field. Empty segment:
  `LayoutFault::EmptySegment`; `.`/`..`: `Error::LayoutEscapes`; `{{`/`}}` write a brace; unclosed
  `{`: `LayoutFault::Unclosed`; unknown name: `Error::UnknownLayoutField`. Refused when
  `organise-layout` is *read*, so a typo is a startup error, never a half-moved library. With
  `as_one_component` writing a value's `/` as `-`, neither a tagger's text nor the template can name
  a path outside the file's root. `DEFAULT_LAYOUT` = `{albumartist}/{album}/{disc}{track} {title}`
  is asserted against `Display for Layout`.
- **The fields** are album artist, artist, album, title, year, disc, track, genre, composer, label,
  codec and extension (`Field`). Genre and composer are the first of a list (`LISTED_APART_BY`),
  label the album's (`albums.label`), codec `Codec::as_str`, an `Unknown` one holding nothing. A
  delivery filed by `filed.rs` and a song landed from another device know none of genre, composer,
  label or codec, so those write nothing there.
- **`[ … ]` is an optional part** (`Piece::Optional`), written only when every field inside it
  writes something; it never crosses a `/`, holds a field and no other part, and `[[`/`]]` write a
  square bracket. A run of `]` inside a part closes it where the run is odd, so brackets beside a
  part's delimiters stay outside it. Refusals are `LayoutBracketUnclosed`,
  `LayoutBracketUnopened`, `LayoutOptionalNested` and `LayoutOptionalNamesNoField`. A segment whose
  only content is a missing part is dropped like any empty one, and `{ext}` inside a missing part
  leaves the extension appended (`an_optional_part_is_written_only_when_every_field_inside_it_is_held`,
  `a_folder_of_nothing_but_a_missing_optional_part_is_not_made`,
  `the_extension_inside_a_missing_optional_part_is_appended_after_all`).
- **A pattern kept before optional parts keeps its brackets as letters**
  (`Layout::brackets_as_letters` doubles them): the settings file's old `organise-as` key
  (`binary.md`), a phone's old preference (`android.md`, `ios.md`) and a layout a paired device told
  unmarked (`sync.md`). `Layout::told` marks a layout with brackets `{optional-parts}`, which an
  older build refuses as an unknown field, and `read_told` upgrades every unmarked one.
- **A component is what a filesystem takes; a segment resolving to nothing is dropped.**
  `as_one_component`: `/` to `-`, control characters dropped, whitespace and dots trimmed at both
  ends (a scan passes a dot-name over and would prune what was filed there), cut to
  `COMPONENT_BYTES` (255) on a character boundary. The extension is appended only if the layout
  lacks `{ext}`; the last segment's budget is 255 less it (`written_ahead_of_the_extension`),
  else a cut name loses its extension and the next scan prunes the file with its plays. A middle
  segment resolving to nothing is skipped; the *last*: `Refusal::Unidentified`. **Volume limits are
  per root**: `Naming::of` finds the root's mount in `/proc/self/mounts`, and on macOS, which has no
  such table, asks the root's own volume its type (`rustix::fs::statfs`'s `f_fstypename`, read by
  `type_named_in`; `a_volume_that_says_its_own_type_is_named_in_what_that_type_takes`); `vfat`, `msdos`, `exfat`,
  `ntfs`, `ntfs3`, `fuseblk`, `fat`, `cifs`, `smb3`, `smbfs` give `Naming::Portable` (and every root on
  Windows, which has no mount table), also writing `\ : * ? " < > |` as `-` and a component whose stem
  (up to the first dot, less trailing spaces) is a reserved device (`CON`, `PRN`, `AUX`, `NUL`, `COM1`-`9`,
  `LPT1`-`9`, the superscript forms, `CONIN$`, `CONOUT$`, any case) with a `_` after the stem, the
  extension included (`Con_/Nul_.flac`: `a_portable_name_never_is_one_of_the_devices_a_windows_volume_reserves`). **On Windows the whole path obeys `MAX_PATH` too**: a root's `Volume` is its `Naming` and its `Reach` (`reach.rs`, `windows.md`); `Layout::rendered_within` collects the components, then `Reach::fit` takes a letter at a time off the longest one (the extension kept, a device name's `_` counted, trailing dots and spaces trimmed again) until root and destination fit 211 UTF-16 units, so a long album under a deep root is shortened, never refused, and only a root that leaves no letter a folder is `Refusal::OutOfReach`; `Layout::render` is the same with no limit, and off Windows `Reach::of` is unlimited (`a_destination_whose_whole_path_passes_the_windows_limit_is_cut_to_fit_it_with_its_extension`, `a_cut_is_weighed_after_a_device_name_is_written_apart`). A multi-row group files under the folder its rows agree on and keeps the file's own name, which `Reach::admits` weighs whole. A delivery filed in the music folder is rendered the same way (`Unfiled::OutOfReach`). **Derived names obey the 255 bytes**: `noted_staging` cuts the file name
  to fit `.resonate-staging`, `a_place_to_park` the stem to fit `.resonate-parked-<pid>`;
  `in_the_way` treats a destination file name over a component as untakeable.
- **`{albumartist}` falls back to nothing, never `{artist}`** (an album whose tracks disagree has
  none; the track artist would scatter a compilation into a folder per singer). `{disc}`: `N-` only
  if the album has more than one disc.
- **Disc is read as the scan reads it; `max(disc_number)` alone is not enough.**
  `scan::disc_in_folder` has two callers: `scan::sleeve` and `organise::disc_in` (via `disc_of`). A
  set filed as `CD1`, `CD2` with no disc tags has no `disc_number`; `Planner::knows` raises each
  album's count (per album, so every track of a set agrees) to the larger of stored
  `max(disc_number)` and what the folders spell.
- **Library-wide reads are lean and paged; no path of the library is kept.** Only a root's `Naming`
  and an album's disc count are library-wide: `Planner::knows` is fed `Filing`s (path, root, album,
  disc) by a cursor collecting nothing; rows come via retag's `paged::Paging`. Whether a path is a
  scanned track (a destination a track may vacate, a sidecar candidate, a picture folder's
  tracks) is asked of the catalog through the `Tracked` seam (`Library::tracks_among`, under the
  run's roots, 512 paths a query), one query for a destination that exists and one per folder
  listing, never from a set of every path. **A listing lives while its folder is planned**: rows
  arrive in path order, so everything under a folder is one run and `keep_listings_around` drops
  each `Beside` and each folder's read sheets that is not the current folder or one above it; a
  folder revisited is listed afresh. `settle` lists a folder again only to decide its pictures and
  whether it empties, one at a time. `filed` holds only the files a sheet tied ahead of the cursor
  (a group removes its own entry), and a path named twice in `OrganiseOptions::only` is planned
  once. A failing catalog question is held by `Catalogued` (answering "tracked", the careful
  side) and ends the plan as its error at the next group. A sheet tying files is followed across a
  page. The plan stays whole.
- **The preview is the plan the apply performs.** `organise::run` builds one `Plan` and hands it to
  `apply` only if `OrganiseOptions::apply`; the pane's `Pass::Preview`/`Pass::Apply` are one call
  with one flag. A preview still reads the filesystem (`symlink_metadata` per destination,
  `read_dir` per source folder). `prune` takes landed moves' source folders and `climb_out_of` walks
  each upward removing while empty, stopping at the first non-empty folder or the root,
  `deepest_first`.
- **Files move before the catalog, in batches; an unfinishable batch is put back.** `apply`:
  `MOVES_PER_BATCH` (256) at a time, cut by `batches` only between units (a unit is one move, or a
  whole cycle, below); cancel heard before each unit, never inside one. Per move: `standing` re-weigh
  (vanished source `SourceGone`, destination now taken `Collided`), rename with sidecars, record in
  `done`. **Every rename refuses an existing name**: `unreplacing::renamed_over_nothing` (`resonate-core`'s, shared with the codec's journal) is
  `renameat2(RENAME_NOREPLACE)` (`renameatx_np(RENAME_EXCL)` on a Mac, both through rustix; Windows begins at the link), where
  the volume offers no such rename falling back to `hard_link` then unlink, and where it offers no
  link either to a name reserved by `File::create_new` and renamed onto
  (`renamed_onto_a_name_reserved`, the reservation given back if the move fails), never a name
  checked and then renamed over, so a file appearing at the destination meanwhile is refused as
  `AlreadyExists` and both stay
  (`a_move_with_no_link_to_reserve_its_name_refuses_a_destination_that_appeared_and_keeps_both`;
  also used by a delivery's filing and the drop-in); an unlink refused takes the new link back before
  its error is answered, so a move refused is never left under two names
  (`a_link_whose_source_cannot_be_unlinked_is_taken_back_and_the_source_left`). **A destination that is another hard link of
  the same file is no rename** (`another_link_of`): it lands as `Landing::Linked`, the source's name
  taken away once the catalog committed. A row catalogued at that name is the same song, so before
  it goes as `Displaced` `files_moved` hands each one's plays, last play, favourite and listens to
  the moving row of the same `span_start` and its `songs_received` rows to the moving path, as a
  dedupe fold does (`copies::history_handed_over`,
  `organising_a_second_name_onto_the_filed_copy_of_its_file_keeps_the_filed_rows_history`). Sidecars are weighed apart: gone since: dropped;
  destination now taken: stays; the track moves without. `Library::files_moved`, one transaction,
  rewrites `tracks.path`, `playlist_entries.path` (touching those playlists' `modified`),
  `lyrics_kept.path`, `lyrics_ahead.path`, `lyrics_refused.path`, `kept_songs.landed` (so a song
  organised after it landed still seats what lands after it), `resume_rows.uri`, `offered_step_rows.path`, after first
  deleting any `tracks`, lyric or `songs_received` row at the destination (path-keyed). **The undo and redo stacks follow too** (`undo::followed`, after the commit, from `Library::files_moved` and from the scan's move pairing): a step's `Held.rows` are the rows an edit took out, and a row removed before its file moved, then put back by an undo, would otherwise return under a path no file or row carries; a step another process offered is rewritten in `offered_step_rows` by the same transaction (`a_row_removed_and_then_followed_to_its_new_path_is_put_back_there_by_an_undo_and_a_redo`, `a_row_a_model_removed_and_the_catalog_then_followed_is_put_back_at_its_new_path`). The open queue follows: the
  window sends `Command::Relocate`, `resonate organise --apply` reaches every bus player via
  `org.resonate.Player1`'s `Relocate` (`mpris.md`); `Queue::relocate` follows each row through the
  moves in landing order (`queue::landed_at`). A failing rename puts back only its own unit's steps,
  in reverse, refused as `Refusal::Unmoved` with the volume's `io::ErrorKind`, batch going on. A failing catalog
  write runs `put_back` over all of `done` in reverse; the whole batch counts `failed`. Files before
  catalog: a crash between leaves a moved file the next scan reconciles; the reverse would leave the
  catalog naming absent files.
- **A batch takes back the folders it made and did not fill.** `not_there_yet` records the missing
  levels walking up from the destination's parent; `batch_moved` runs `take_back_the_empty` over
  them whatever the outcome, removing only an empty folder, deepest first, never an already-standing
  empty one.
- **A chain is ordered; only a cycle is refused.** `Planner::in_the_way`: `InTheWay::Stands` for a
  destination another planned move claimed or one the filesystem holds that no scanned row names
  (except a file moved onto itself, same device and inode); the claims (`Claims`) are keyed
  case-folded where the destination's nearest standing folder holds a name and its case-flipped
  twin as one file (`case_blind_beside`), so a second destination differing in case is refused in
  the preview (`a_casefold_folder_collides_names_differing_in_case_beside_one_that_does_not` reruns
  its binary under `unshare --user --map-root-user --mount` on a tmpfs mounted `casefold`, one folder
  with `chattr +F` beside one without, and skips where the kernel or the namespace refuses; a
  casefold folder holding nothing is probed by its own name in its parent, which is the parent's
  rule, so it reads as sensitive); `InTheWay::MayGo` for a scanned row. **A
  destination that is the track's own entry is reduced to its own name in its own folder**: on a
  case-insensitive volume a case-only layout difference changes only the file name's case. Only
  that: `as_the_volume_names_it` narrows where the destination differs from the track only in case
  or names its own directory entry (`Sameness::ItsOwnName`), never where it is another name of the
  file elsewhere (`Sameness::AnotherName`, a download client's hard link beside the filed copy),
  which lands on the filed name as `Landing::Linked`, its own name taken away and the catalog left
  one row with both rows' history
  (`organising_a_second_name_in_another_folder_lands_it_on_the_filed_name_with_both_rows_history`,
  `a_casefold_folder_renames_a_track_only_in_case_in_place_and_files_a_second_name_elsewhere`).
  `Planner::order_the_chains`: a move waits on at most one other, so `walked` follows each chain to
  its end, deepest first. **A cycle is broken through a parked name.** `parked_out_of_their_cycles`
  splits one cycle of single-file moves: its file goes first to `<stem>.resonate-parked-<pid>.<ext>`
  (`PARKED`) beside where it stood, then to its destination, so files filed under each other's names
  trade places in one run. The catalog follows each step in the batch's one transaction. **A cycle
  lands whole or not at all**: `parked_out_of_their_cycles` names each cycle's moves in landing
  order (park, each move onto a name the one before freed, landing) and `each_cycle_together`
  keeps them one run in the plan, so `unit_length` reads a unit from a move that parks to the move
  out of its parked name (a walk back's reversed cycle the same; a park with no landing, as an
  older note may hold, is a unit alone). `batches` never cuts a unit, a unit longer than a batch
  being a batch alone, and a cancel is heard only between units. A refusal anywhere in the unit
  (`standing`, a rename, its landing's sidecar) puts back every step it took in reverse
  (`taken_back`): the file that failed is refused with its reason and every other `Collided` with
  its destination (`unit_refused`), the parked name gone and the catalog untouched
  (`a_swap_whose_landing_is_refused_puts_both_files_back_and_the_catalog_names_them_where_they_stood`,
  `a_swap_a_cancel_reaches_once_it_has_begun_lands_whole_and_the_catalog_follows_both_files`,
  `a_swap_beginning_at_a_batch_boundary_whose_catalog_write_is_refused_is_put_back_whole`). A step
  that cannot be put back (a stranger took the name it left) stops the putting back there: the
  steps before it stand, and the moves they carried land with the batch, so the catalog names each
  file where it stands, a parked name included
  (`a_swap_put_back_onto_a_name_a_stranger_took_keeps_what_stands_and_the_catalog_follows_it`). A
  cycle crossing a volume is put back whole every time: a copy's source stands until the commit, so
  the landing meets it at `standing`.
  `Move::parks` names the first half (listed by the preview, counted as moved by nothing). A run
  killed between rename and commit leaves a file the next scan follows by `moves::follow_the_moved`.
  A move leading into a cycle a unit sits in, and every move waiting on a row that stays, is still
  `Collided`; a refused move releases its source and sidecars from `going`. `Refusal`:
  `Unidentified`, `Loose` (destination with no folder between it and the root), `Collided`,
  `SharesASheet`, `NamedFromAbove`, `SourceGone`, `Unmoved`.
- **A rename crossing a filesystem is a copy; the source goes only once the catalog has followed.**
  `landed_onto` reads `io::ErrorKind::CrossesDevices` off `fs::rename` and falls back to `copying`:
  copy into a stage made `0600` (`Held::taken_over_closed`, so a private song is never open to
  another reader while its bytes arrive: `a_copy_is_open_to_nobody_else_while_its_bytes_arrive`),
  then carry the source's mode, owner and extended attributes (`codec::carries_what_the_file_did`,
  refusals logged, never failing the copy) and mtime onto the copy (so the next scan reads the known file), `sync_all`,
  written as destination name plus `STAGED` and renamed into place once whole. Nothing is deleted
  inside the batch: `put_back` undoes a copy by *removing* it; `left_behind` removes sources only
  after `Library::files_moved` committed, and only once `settle` has synced every folder a file
  left or landed in and the parent of every folder the batch made, deepest first
  (`folders_to_settle`), so after a power cut the unlinked source never stands without the
  `Artist/Album` its copy landed in
  (`every_folder_a_move_made_is_settled_into_its_parent_deepest_first_before_the_source_goes`). A run killed after the rename, before the commit, leaves
  the whole copy beside its source; `already_copied` reads it next run (another device, same size,
  same mtime, same bytes in `COMPARED_AT_ONCE` pieces once the cheap readings agree) and it lands as
  `Landing::Copied`; hence no refusal for a move across devices. `tests/organise.rs` holds all three onto a
  `/dev/shm` folder linked into the root (skipped where it shares the root's volume):
  `a_file_organised_onto_another_volume_lands_whole_before_the_catalog_follows_and_its_source_goes_after`,
  `a_copy_a_killed_run_landed_on_another_volume_is_taken_as_copied_and_one_that_differs_is_not`,
  `a_catalog_that_will_not_follow_a_copy_onto_another_volume_keeps_the_source_and_takes_the_copy`
  (a trigger refusing the path rewrite).
- **A staging file is noted before it is written, so a killed run's is swept by the next.** It sits
  beside a destination the next run may never plan again. `noted_staging` (its name cut on a letter through `naming::named_within`, `a_staging_name_beside_a_longest_name_of_multibyte_letters_is_cut_on_a_letter`) writes its path and this
  process's pid into `staged_writes`, committed before a byte is written; `staged_left` removes the
  file where it stands and drops the row. The copy holds its file from creation to rename
  (`Held::taken_over`, `rust-style.md`). A run that applies begins with
  `sweep_what_a_dead_writer_staged`: removes each noted regular file whose name ends `STAGED`,
  skipping one `writer::writer_of` reads as still written (a window, a poll's delivery and `resonate
  organise --apply` may all be copying).
- **The last applied run can be walked back.** `organised` holds what the last apply landed (units,
  companions and sidecars, landing order), each apply replacing it, **noted batch by batch in the
  transaction the catalog follows the files in** (`organise::Noting`: the first batch landing
  anything clears the last run's note, later ones append), so a run killed part way leaves the note
  of what it moved. `OrganiseOptions::walk_back` plans from it, not a layout: units in reverse, each
  `Move::reversed`, through the same `apply`. What the walk back landed is noted in turn. A run cut
  short keeps the units not put back (`still_to_walk_back` matches a unit by its main file's two paths, not the whole `Move`: `apply` trims sidecars that were gone, so a unit put back without one is still put back). `resonate organise --undo` previews, `--undo --apply` makes
  it; *Organising* offers *Put the last run back* behind a second press wherever
  `Library::walks_back` says a run is kept. A file moved or gone since is refused at `standing`.
- **A run given files files those alone.** `OrganiseOptions::only` empty is every row; named paths
  read just those rows via `tracks_to_file_at`. Every file is still *known* to the planner; a sheet
  naming a file not given still reads it as a member.
- **A folder's pictures follow its tracks where every track leaves for one folder.**
  `Planner::pictures_follow_their_folders`, after chains are ordered: each picture
  (`names_a_picture`) in a source folder all of whose scanned tracks go, all into one folder
  (`FolderLanding`), is a sidecar of the last move out. Noted with the run.
- **A run files the roots it is given; one the catalog does not hold is refused.**
  `OrganiseOptions::roots` empty is every root; named roots put `roots.path IN (…)` on the
  `TRACKS_TO_FILE` queries. The held-root check (`Error::NotARoot`) runs on the pass thread, not
  `organise::start`, which may not read the catalog before taking the `Walk` guard (the read blocks
  behind a writer the guard waits on). `--as` is the one-run layout, read via `Layout::read`.
- **A file beside a track sharing its name travels with it.** `Planner::sidecars`: files in the
  track's folder that are not scanned rows, named stem plus `.` and more, extension not audio
  (`Lowtide.cue`, `Lowtide.wav.log` follow `Lowtide.wav`); one also carrying a longer-named audio
  file's stem is left to that one. Rows cut from one file are filed by the folder their layouts
  agree on and keep their name; rows of one file naming two folders are `Unidentified`. A sheet
  cutting *one* row from a file renders by the layout like any other, so `sheets_follow_their_audio`
  rewrites the landed sheet after the batch's catalog write via `codec::cue::renamed`: it reads the
  sheet's encoding, checks exactly one `FILE` line names that file and splices the one byte run
  following a `FILE` command (one encoding unit at a time: a UTF-16 sheet is walked in pairs;
  `REM`/`TITLE` lines are left alone), so BOM, line endings and every other byte survive;
  `staged_over` holds its noted stage under `Held::taken_over` from creation to rename (a stage a
  living writer holds refuses the rewrite and is left to it:
  `a_sheet_rewritten_beside_a_moved_file_stands_back_from_a_stage_a_living_writer_holds`), gives it
  the sheet's mode, owner and extended attributes (`codec::carries_what_the_file_did`), renames it
  over the sheet and syncs the folder. A file two `FILE` lines name leaves the sheet
  alone. A name the sheet's legacy code page cannot hold carries the sheet into UTF-8 with a
  byte-order mark (`carried_into_unicode`).
- **A sheet cutting a file travels with it whatever it is called; one naming several files takes
  them all as one move.** `Planner::sheets_in` reads each source folder's sheets once via the scan's
  `read_sheet` and `claimed_beside`; `sheets_travelling` weighs every sheet naming the moving file:
  one naming only it is a sidecar that must land (a destination it cannot take refuses the move as
  `Collided`). A sheet naming several existing files ties them (`Planner::tied_by_sheets`):
  `file_together` plans them as **one `Move`** (first file `from`/`to`, rest `companions`, sheet a
  sidecar) that a batch never splits; `renamed_onto` puts every file back where one fails,
  `files_moved` follows each file, `sheets_follow_their_audio` renames every `FILE` line. The layout
  must land every file in one folder and every file must be one this pass files, else each is
  `Refusal::SharesASheet`. **A unit is a link in a chain like any move**: `Planned::waits_for` is
  every source standing where the move lands; `walked` is an iterative depth-first topological
  order; meeting a cycle or a doomed move dooms every move on the walk (`Collided`); a unit whose
  member lands where another member stands waits on itself and is doomed.
- **New songs are organised as they arrive where `organise-new-songs` says so** (off by default):
  organise runs once when asked, so songs arriving later stayed where they landed. A scan names what
  it brought in `ScanSummary::arrived`: the paths its `commit` inserted as new rows, less three kinds
  (`new_songs_among`): a root's first reading (`Known::holds_any_under` says the catalog held
  nothing under it before the walk, so a folder just added keeps the collection it already had), a
  path a move was followed onto (the listener filed it there by hand, and organising it would fight
  them) and every arrival of a cancelled scan (the move pairing never ran). The window and `resonate
  scan` hand that list to `Library::organise` as `OrganiseOptions::only` with `apply` on
  (`a_scan_names_the_songs_that_arrived_and_not_a_folders_first_reading_or_a_move`). A keep's or
  poll's delivery is already filed in the music folder by `filed::filed_for` and a vault's is
  rootless, so neither needs the pass. **A song from another device lands under the whole layout**:
  `synced::file_song` fills `Named` from the sender's `HeldTags` (album artist, the date's year,
  disc, disc count and track), not the title, artist and album alone
  (`a_song_from_another_device_is_filed_by_the_whole_layout_its_sender_declares`).

## Taking files in

`take_in(TakeInOptions { paths, into })` (`take_in.rs`, dropping songs on the window) starts a
`resonate-take-in` thread behind a `TakeInHandle` (`PassKind::TakeIn`) answering a `TakeInSummary`
(`landed`, `passed` as typed `Passing`s). No catalog, so no `Walk` guard; the window follows with a
scan. `Error::DestinationNotADirectory` is the one refusal before the thread starts.

- **Taken: what the scan reads, plus companions; names kept, nothing overwritten.** File:
  `names_audio` or `.cue`. Folder: walked (`.`-names and links skipped, `DEEPEST_FOLDER` levels).
  Companions: anywhere in a dropped folder a picture (`resonate_core::names_a_picture`) and lyric
  sheet (`LYRIC_ENDINGS`); in any folder holding audio, a file named after a track
  (`is_named_after`, organise's sidecar rule). A folder yielding only companions: `NothingInside`; a
  loose file is a companion (`Looks::Companion`) only if the same drop takes audio from its folder;
  else `NotAudio`. Landing is `<into>/<name>`, folders merging: file inside `into`: `AlreadyThere`;
  same bytes: `AlreadyHeld` (neither is a refusal, `Passing::is_a_refusal`); a different file under
  the name: `name (2).ext` and on (to 999, then `Unwritable`).
- **A copy is whole, read back, then named.** Bytes go to hidden `.<name>.<pid>-<n>.resonate-part`
  (`n` a count the process keeps, so two drops of one name into one folder never share a stage:
  `two_drops_of_one_name_into_one_folder_are_staged_apart`), created `create_new` under
  `Held::made` while written, so a filesystem refusing `flock` still never has two writers in one
  stage; a run sweeps every folder it lands in once, taking
  `.resonate-part` files whose writer `writer::writer_of` reads as gone. Compared in
  `COMPARED_AT_ONCE` (256 KiB) pieces, synced, `hard_link`ed to the name (refuses an existing name
  atomically), `rename` where no links; the staged file is always removed. Not reading back:
  `Unverified`, not kept.
- **What travels with a track follows its landed name.** `Renames` notes each audio whose name moved
  (`name (2).ext`, or held byte for byte under one: `Stood::Held`) by source folder. Sheets and
  companions from that folder follow: one named after the track takes the new stem
  (`following_its_audio`, longest stem wins; a lyric sheet in a `lyrics`/`lyric`/`lrc` folder also
  follows the folder above's renames); a sheet whose `FILE` line names a renamed track is rewritten
  by `resonate_codec::renamed_cue` (over `LARGEST_SHEET_REWRITTEN`, 1 MiB, copied as is), landed as
  `Content::Rewritten`. The source is never touched.

## The search grammar

- **Words and terms; a term's meaning is typed.** `Search::read` is the whole grammar. A token is a
  word unless it names a field: `title:`, `artist:`, `album:`, `genre:`, `lyrics:` (or `lyric:`),
  `albumartist:` (or `album-artist:`), `composer:`, `label:`, `catalogue:` (or `catalog:`, `catno:`;
  the other spellings are `COLUMN_ALIASES`, and `Display` writes the first of each) scope words; `year:`, `added:`, `plays:`, `played:`, `length:`, `rate:`, `depth:`,
  `codec:`, `is:`, `bpm:`, `key:`, `energy:` are `Term`s, with `KEYS` aliases `heard:`, `duration:`,
  `samplerate:`, `bits:`, `format:`, `tempo:`. An unknown field or unreadable value reads as the words as written: never a parse
  failure. Numeric readers are overflow-safe. `Display for Term` is canonical and reads back as the
  same term. `is:hires` = lossless above CD (`CD_SAMPLE_RATE` 44 100, `CD_SAMPLE_DEPTH` 16, in
  `db/statements.rs`); `depth:` reads the stored `SampleFormat` (24 valid bits for float).
- **Terms narrow on what the catalog stored; two are ages.** `added:`, `played:` measure from query
  time (month 30 days, year 365), so a saved query answers differently tomorrow. `plays:` is a count
  (`plays:0` never heard); `heard:` = `played:`. `@` windows the count over `listens`, not the
  lifetime column: `plays:>20@30d`; ranges carry the window on both bounds; two `Plays` terms fold
  into a range only with agreeing windows; unreadable window: plain word. It costs the one term no
  index serves, so it narrows, never orders. `year:` is the *album's*. `rate:`, `depth:` are what
  the file is, not the sink request. `is:lossy` = codecs known lossy, so an unnamed codec is in
  neither it nor `is:lossless`. No rating term; a term sorts nothing, but for `key:` and `bpm:` seeding `SortOrder::InTune`.
- **Four keys read what the catalog stores and the index does not.** `Column::is_indexed` is false
  for `albumartist:`, `composer:`, `label:` and `catalogue:`, so no word of theirs is ever ranked or
  sent to `tracks_fts`: `db::named` compiles each to a condition, a word or phrase through the SQL
  function `holds_words` (`store::holds_words`: folded and split as `search::pieces_of` splits, a
  piece beginning any word, a phrase consecutive whole words) and `=` through `lists_words`, so a
  listed composer is one name each. A bare word reaches none of them. `composer:` reads
  `tracks.composer` (the file's `COMPOSER`, joined with `LISTED_APART_BY`; no lookup names one),
  weighed once for each distinct value off the partial index `tracks_by_composer`, so 500,000 rows
  are not folded one by one. `label:` and `catalogue:` read the album's `label` and
  `catalog_number`, which a tag declares and a release lands. `albumartist:` reads the album's owner
  (`albums.artist_id`) and every name of its `release_credits`. A song with no album holds none of
  the three, and a denial holds every song holding none. `Search::lit` lights an `albumartist:` word
  in the artist column, which names the owner on an album's row. `did_you_mean` corrects
  `albumartist:` against the artists and `composer:` and `label:` against vocabularies of their own,
  and never a catalogue number. No unheld release row answers any of them
  (`a_composer_is_searched_by_a_word_a_phrase_or_one_listed_name`,
  `a_label_and_a_catalogue_number_are_searched_under_every_spelling_of_the_key`,
  `an_album_artist_is_searched_apart_from_the_artist_of_the_song`,
  `enrichment_brings_a_label_a_catalogue_number_and_the_credited_artists`).
- **What a study measured is searched; a song with no figure holds none of it.** `bpm:`, `key:` and
  `energy:` read `track_studies` (`analysis.md`'s *Tempo, key and energy*) through `felt_as`, an
  `IN` over `track_studies_by_feel`, a covering index of the study's id and its three figures:
  they narrow, and order only as the seed of `SortOrder::InTune`, whose correlated subqueries read
  the same index (`FEEL_OF_THE_ROW`). Both name it with `INDEXED BY`, since the planner would
  otherwise look a row's figures up by the study's primary key, and a study row is a page of its
  own (a 3 KB print, band rows), the figures past them in the record. A probe of each row's study
  (an `EXISTS` on the primary key, as `is:fake` still is) made a seeded first page of the `paging`
  bench take 0.5 to 0.6 s, the index 37 to 85 ms (*An order seeded by the query*, above). Its cost
  is a write: every study kept, felt again or forgotten writes one more entry of about 23 bytes
  (9 MB beside the 1.9 GB of study rows on the bench's 400 000 studies)
  (`a_term_of_the_feel_narrows_and_orders_off_its_index_as_each_row_probed_did` holds the rows and
  order to the probe's, denials and `~` among them). `bpm:` is in whole beats as a study shows them: `bpm:128` holds `Tempo::read_as` (127.5 to
  128.5, what `Tempo::whole_beats` rounds to 128), with the five comparisons and ranges, 1 to 1 000.
  `energy:` is out of ten as shown: a level holds `Energy::read_as`, the fractions
  `Energy::on_a_scale_of_ten` rounds to it, 1 to 10. `key:` reads a name, a Camelot or an Open Key
  code (`MusicalKey::parse`: `key:Am`, `key:8A`, `key:1m`, `key:"A minor"`) and is written back in
  the spelling typed (`KeySpelling`: `key:8a` writes `key:8A`, `key:"A minor"` writes `key:Am`).
  **A leading `~` takes the neighbours too**, what a DJ mixes into: `key:~8A` (`Term::KeyBeside`)
  holds the key, its relative and a step either way round the wheel (`MusicalKey::neighbours`);
  `bpm:~124` (`Term::TempoBeside`) a tempo within `TEMPO_BESIDE_WITHIN` (4%) of 124, of its half
  or of its double (`Tempo::beside`), since a song at 62 beats mixes over one at 124. A study with
  a NULL figure (never felt, or felt and not heard) or no study at all holds none, and a denial
  holds it (`-bpm:>130` keeps an unstudied song, as `-year:` keeps a song with no album). **The
  file's own BPM and initial key tags are not read**: the catalog keeps no column of them, the
  enrichment studies every song, and taking a tagger's figure where no study stood would make one
  term answer two methods that disagree (a tag's key may be any spelling, a tag's tempo the half a
  listener tapped); reading them would also mean a new column and every file probed again. The phones'
  `term_holds` answers them from the same columns of their own studies, with the same bounds
  (`mobile.md`'s *Checks*)
  (`a_tempo_is_searched_in_whole_beats_by_bound_range_or_neighbour`,
  `a_key_is_searched_by_its_name_its_place_on_a_wheel_or_with_its_neighbours`,
  `an_energy_is_searched_out_of_ten_as_a_study_shows_it`,
  `a_track_with_no_figure_holds_no_term_of_the_feel_and_holds_its_denial`,
  `a_saved_query_by_the_feel_fills_itself_and_follows_a_study_landing`).
- **Everything holds, unless `-` denies or `or` alternates.** `Search` = `Clause`s all holding;
  `Clause` = `Asked` alternatives, one must; `Asked` = one token's `Condition`s plus denied. A range
  is a shape: `year:1970-1979` two bounds both holding; `-year:1970-1979` each bound denied in one
  clause (De Morgan at the parse); `Display for Asked` folds an undenied bound pair back. `-` denies
  only at an unquoted token's start (`well-known` untouched); `or` joins only between two unquoted
  undenied tokens, else the word written. No bracketing: a denial reaches one token, an alternation
  one flat run. `and` is no word. **A search asking nothing holds everything**: a word is a
  condition only where `search::pieces_of` finds a letter or digit (`!!!`, `+/-`, `artist:?` drop at
  the parse, an `or` closing the gap); `db::matching` skips a clause-less `Search`; `cuts_matching`
  answers `Narrowed` (`Unasked`, `To`, `Nothing`): a list narrowed by blank text holds every row, by
  text a search reads nothing in (`!!!`) `Nothing`; a drop takes only `To`.
- **A number is read as meant, to the precision typed.** `Term::Length` carries a `Grain` (finest
  `ClockUnit` named, decimals written) and weighs the length cut to it: `length:3:30` and
  `length:3m30s` hold 210 <= s < 211; `length:3m` any 3-minute-and-some track; `length:<=3:30` below
  3:31; `length:>3:30` from 3:31. `Display for Term` writes a length to its grain. A range typed
  high end first is the range named (`bounded`). Every numbered term reads `..` as it reads `-`
  (`bpm:120..130` is `bpm:120-130`), and `..` may leave either end open (`bpm:..90` is `bpm:<=90`,
  `energy:7..` is `energy:>=7`); `Display` writes the `-` and the comparison
  (`an_open_end_of_a_range_is_the_bound_on_its_other_side`). A bare rate below
  `A_BARE_RATE_IS_IN_KILOHERTZ_BELOW` (1 000) is kilohertz (`rate:44.1` = 44 100 Hz).
- **`=` asks a whole name; a word or phrase a run inside one.** A phrase matches tokens anywhere in
  a column (`artist:"Kestrel"` holds *Kestrel Hill*); `artist:=Kestrel` is `Reach::Whole` (beside `Begins`,
  `Phrase`); `=` inside quotes is phrase text; `lyrics:` takes no whole name. `db::named` weighs it
  through the `words_of` SQL function: artist by id (`tracks.artist_id` or a `track_credits` member
  of that name); album by billed or scanned title; title by the column behind the phrase's
  `INDEX_LOOKUP`; genre (track's or its artist's) by the same lookup, the track's column read as a
  list (`store::lists_words`, the SQL `lists_words`: `genre:=House` holds `House; Disco`, cut on
  `LISTED_APART_BY`, each item through `words_of`). Never ranked: reaches the `WHERE` as a denial
  does. `suggest.rs` artist mixes and genre cards are whole names (`genre:="Rock"` holds no
  *Rockabilly*); a genre list is tallied item by item, so no card is a list.
- **`tracks_fts` holds the fold of a name; the query is folded with it.** Indexed: `folded_letters`
  of title, billed artist (with the album's owner beside it, read by `store::index_row` itself via
  `album_owner_of`, so scan, enrichment and every reindex write the album artist alike), album,
  genres (lyrics apart); `db::indexed` folds every piece of a typed word likewise. Why: `unicode61
  remove_diacritics 2` folds `Ç` to `c`, `İ` to `i`, not dotless `ı`; `remove_diacritics` stays.
  `prefix = '1 2'` answers a one- or two-letter word from a prefix index. The four name columns
  are read back only by the ranking (below), which splits them as the query is split. An index
  from before the fold holds spellings no folded query matches, so a catalog stamped otherwise is
  deleted and rescanned.
- **Lighting reads the name, not the index.** `Search::lit` answers the byte runs of a display
  string a search matched, for one `Column`. FTS5 `highlight`/`snippet` answer the stored (folded)
  column, so the name is split on `char::is_alphanumeric`, each token folded whole keeping its
  original byte range and weighed against the `search::pieces_of` that `db::indexed` builds the
  `MATCH` from. Lit = matched: prefix for a bare word, consecutive tokens for a phrase, nothing for
  a denied word or a term, a column-scoped word nothing in another column. Words are taken before
  the name: `lit` runs per drawn cell per frame.
- **What a track sings is indexed; only a word asking reaches it.** `tracks_fts`' fifth column
  `lyrics` is filled by `store::index_row`: `sung_by` reads `tracks.lyrics` or, where the file had
  none, the fetched `lyrics_kept`; `sung_words` drops `[…]` and `<…>` runs before folding.
  `Library::keep_lyrics` rewrites the column in the keeping transaction. A bare word is `{title
  artist album genre} : "…"*` (`Column::NAMES`), so *love* does not return every song singing it;
  `lyrics:` says the words are meant. `Search::as_sung` turns a search of plain words alone into one
  phrase `lyrics:"…"`, counted by `Library::sung` so the window can offer it. `spelling.rs` has no
  vocabulary for the column. Also a rescan for a catalog stamped otherwise.
- **A search reaches what the catalog lacks.** `release_tracks.folded` = title, artist, release
  title, through `folded_letters` by `land_release`. `Library::unheld_matching` asks it one `Infix`
  (the trigram index above) per piece of every word asked by name (`elsewhere::words_asked`: lone
  words, bare or scoped to title, artist, album); a term, denial, genre or lyric answers nothing on an unheld row. Wanted
  rows first; it and the Missing pane share `SHORT_OF_WHAT_IS_HELD_OR_WANTED` (a release row is
  missing where its album holds a track or the row is wanted).
- **A song is placed on the album it was meant for, not whatever came out first.**
  `elsewhere::meant_release` weighs `Issued`: `Standing` (official, then unstated status, then
  bootleg/promotion/withdrawn), then `Meant` (album, soundtrack counting, then EP, single, unstated
  kind, then compilation/live/any other secondary type), only then date, undated last. It is what
  `best_release` falls back to and what a found song is wanted from.
- **Found elsewhere: `Library::found_elsewhere`.** Sends the words asked by name to
  `Reference::find_songs`, answers `Found`s: recording, title, credit, length, the release meant,
  `performer` (first credited artist MusicBrainz names by id, `Performer::Elsewhere`). Leaves out
  recordings a file holds (`tracks.mbid`, or a `release_tracks.recording_mbid` paired with a
  `track_id`) and recordings on bootlegs alone naming no ISRC (`is_worth_offering`). **A recording
  the catalog only learnt is still offered**: wanting a song lands its release rows before any file,
  and the search draws no unheld rows, so counting those as held took a pressed song out of the
  search at once and kept it out after a failed download. **Of the takes of one folded title and credit
  it offers the one a provider can deliver** (`the_take_worth_offering`: ISRC first, then the best
  standing and kind of release, then the most releases). **Songs are ranked before the cap**:
  `found_among` orders groups by `Fit` (`Named`, `SpeltTitle`, `Answered`, `Partly`), then by the
  distinct releases the group's takes are on, then first place in the answer; to
  `FOUND_ELSEWHERE_AT_MOST` (12). **An artist the words name whole fits as well as a title they
  name whole** (`is_by_the_artist_named`: the whole credit or one credited name is the words, in
  any order), so the releases decide between an artist's own songs and songs titled after it:
  *marlow fenn* lists Marlow Fenn's songs released most, not the tributes titled *Marlow Fenn*,
  while a title on more releases still leads an artist of that name
  (`an_artist_the_words_name_whole_leads_with_its_songs_released_most_however_the_words_are_ordered`,
  `a_song_titled_with_the_words_still_leads_an_artist_named_after_them_on_fewer_releases`). The
  answer it ranks is up to a hundred recordings (`online.md`), where the original of a title many
  artists recorded sits far down MusicBrainz's order of equal scores yet leads on its releases
  (`a_song_on_the_most_releases_leads_a_hundred_answers_however_far_down_they_put_it`). A title
  is weighed through `titles::without_guests` after removing its rating, keeping radio edits, remasters, remixes and
  live takes distinct while dropping a featured guest. Title plus each individual credit is
  weighed beside the whole credit, so an untyped featured artist never demotes the original.
  A whole title spelt nearly alike leads a partial match, and a release counts once even when
  several search routes return the same recording. **A found song carries the codes of every take
  of it as long as it** (`Found::isrcs`, within
  `LENGTHS_AGREE_WITHIN`). `ranked_songs` exports the same grouping and ranking as
  `RecordingMatch` values with those compatible codes, so both phones rank the whole answer
  before mapping it, while `found_among` applies the catalog's held-recording filter first.
  Words are weighed by `resonate_core::words_of_a_name` (`Found::answers`,
  `still_answering`, `artists_named_by`, `albums_named_by`, `albums_kept_named_by`: *cant* answers
  *Can't*); the SQL haystacks keep their stored splitting. Halves are public apart (the window keeps
  the reference's answer and reweighs it): `songs_asked` = title, artist, album words only,
  lower-cased, single-spaced, `None` under three letters; `Library::unheld_among` asks the catalog
  about those recordings alone; a link's ISRC, an album's release id and an artist's id are found
  off `tracks_by_isrc`, `albums_by_release`, `artists_by_mbid`; `still_answering` narrows songs
  found for one search to those every word of another begins a word of.
- **Songs of unheld releases are learnt in the lookup pass.** `Pass::learn_the_songs` runs after the
  album, track and artist lookups, before `cover_the_unheld`, **artist by artist**:
  `artists_whose_songs_are_due` (every artist with a group due, most played first); due groups are
  re-read on reaching the artist (`songs_due_for`) and each group again before asking
  (`songs_still_due`), so a group an artist's page landed meanwhile is not asked twice; `at_most`
  caps groups asked. Due: unheld by `unheld_by_any_album!` and never read, refused longer ago than
  `REFUSED_AGAIN_AFTER`, or read longer ago than `REFRESH_AFTER` less `spread_of` its artist (SQL
  function from `schema::configure`: Fibonacci hash of the artist id into `[0, REFRESH_SPREAD)`, ten
  days), so a first pass does not fall due all at once a month later while one artist's groups still
  fall due together and can share a browse.
- **One browse of the artist's pressings where that costs fewer requests.**
  `learning::learn_the_songs_of` is the walk the pass and an artist's page share (`Learner`). With
  an artist mbid and `BROWSED_FROM_GROUPS_DUE` (3) or more groups due,
  `Reference::releases_of_artist` is read page by page keeping only due groups' pressings, while
  pages left < due groups not yet seen. Every group gathered lands through `pressing_of` as if read
  alone; each the browse never reached is asked alone (`Reference::releases_of_group`) after
  `songs_still_due`. A refused or unreadable browse lands nothing and falls back to the groups.
  `songs::pressing_of` takes the pressing whose track count most pressings share (fewer tracks on a
  tie); of those **the one whose songs carry the most codes, then the most lengths**
  (`songs::identified`), and only then the earliest, full date before bare year: a song learnt off a
  pressing with neither cannot be searched for by any provider, so a press on it was a miss
  (`of_pressings_alike_the_one_whose_songs_carry_codes_is_read_over_an_earlier_one`). Groups learnt
  before that rule whose songs carry no length are learnt again
  (`SONGS_LEARNT_UNTIMED_ARE_LEARNT_AGAIN`).
- **Landing songs.** `songs::land` replaces the group's `discography_songs` rows and stamps
  `discography_songs_read`; no pressing: stamped read with nothing; a refusal counts in `refusals`;
  an unreachable reference ends the pass. `EnrichStats::songs` counts rows. **An artist's page does
  not wait for the pass**: `Library::learn_the_songs_of_artist` walks the same due rule over that
  artist's groups (`songs_due_for`, `songs_still_due`, same `learning` walk), telling the `Learning`
  it is handed of each group as it lands and asking nothing more once it says `abandoned`. **Sleeves
  of those releases are kept in the same pass, each as its songs land**: `Pass::cover_as_landed`
  hands a group whose songs just landed to the picture readers where `unheld_cover_is_due` says so
  (`unheld_covered` remembers); `Pass::cover_the_unheld` runs after `learn_the_songs` for the rest
  (`unheld_covers_due`: unheld, no cover held, none asked within `COVERS_ASKED_AGAIN_AFTER`, most
  played artist first, `at_most` caps) as `Picture::OfAnUnheldRelease`: `Reference::cover` for the
  pressing its songs were read off, else `group_cover`. `land_unheld_cover` writes `unheld_covers`
  for either answer, never for a failed or refused fetch; an empty answer never blanks a held
  picture; `Library::unheld_cover` reads one back.
- **Wanting.** `Library::want_album` wants every song of a group not held by recording or title:
  lands the optional named `pressing` first, reads the group's pressings where the pass never
  reached it, then `want_from_landed` (as `want_found` via `want_from_release`): release read and
  landed once, each recording's row wanted, cover asked once. `Library::want_missing_tracks` (album
  already in the catalog) `want_in`s release rows without a held track in disc and position order
  under one write transaction; an existing want is due again.
- **`Library::want_found` is the want.** The release the `Found` names, or where the search gave
  none the one `meant_release` picks from `Reference::recording`'s releases, is read whole through
  `Reference::release`. An album already carrying that mbid is taken as is; else a new one (billed
  to `store::artist_named`, stamped `albums.found_elsewhere`), `land_release` writing rows as
  enrichment does. Wanted artist: track credit where present, else landed release artist. If the
  landed release advertises front art or has a release group and the album has no picture,
  `want_found_uncovered` answers a `Covering` and the caller asks `cover_what_was_wanted` after the
  want is out; a failed fetch does not cancel the want. Errors: `Error::UnknownRelease`,
  `Unreleased`, `NotOnTheRelease`; **a release answering either of the first and last is not the
  end**: the next of the recording's releases in the order worth offering is tried, up to
  `RELEASES_TRIED_AFTER_THE_FIRST` (3). The want's row is given every code of `Found::isrcs`.
  `store::ORPHANS` spares a trackless album only where found elsewhere and still wanted; the albums
  pane never shows one (`holds_a_best_copy` asks for a track). **Which release is the listener's to
  say**: a `Found` carries every release of its recording, ordered by
  `Found::in_the_order_worth_offering`; the found row's *Want* mark opens them as a menu; a press is
  `want_found` with `Found::from` that release.
  **The providers are not kept waiting for that release**: the window asks them from the `Found` while
  it is read (`Library::foresee`, `providers.md`).
- **A search is asked of a ranked list of sources** (`searching.rs`). A `SearchSource` is
  `MusicBrainz` or a `Service(ServiceKind)`; a `SearchOrder` holds those in use alone, best first, and
  is `[MusicBrainz]` as built (`search-order`, `binary.md`): a source left out is never asked, and an
  empty order searches the library alone. `Searcher` is the seam, one over a `Reference` (three
  `SearchPart`s: songs, albums, artists) and one over a service's `SongCatalog` (`Everything` in one
  request); `Searchers::ranked` keeps those that can be asked, so a service with no account, or with
  both its roles off, is passed over. `SearchWalk::step` runs on a background thread, a request at a
  time, and answers a `SearchStep`. **A source that answers ends the walk; the next is asked only
  where the one before found nothing or could not be reached**, and answers of two sources are never
  merged. `unreached` names those that failed, and a walk that found nothing with one unreached is
  `Refused`, so it is asked again. **A service's hits stay its own** (`Offers`: `ExploreOffer` songs, `OfferedAlbum`,
  `OfferedArtist`): they carry no MusicBrainz id, so none is made a `Found`, wanted by id or matched on a
  guess; `Library::offers_not_held` drops the songs held
  (`a_ranked_service_answers_a_search_with_only_what_the_library_does_not_hold`).
- **An album or artist the words name is found beside the songs.** `Reference::find_albums` is a
  release-group search (`AlbumMatch`), asked after `find_songs`, failing without failing it.
  `Library::unheld_albums_among` keeps an `AlbumFound` per album or EP (soundtrack counts) every
  folded word of which begins a word of title or credit, once per folded title and credit, to
  `ALBUMS_FOUND_ELSEWHERE_AT_MOST` (12), dropping one the catalog holds by `albums.release_group` or
  folded title under an artist of the same key. Opening or wanting one is `open_album_uncovered` and
  `want_album`. **What the lookup kept answers first, offline**: `Library::albums_kept_for` reads
  albums and EPs of library artists' discographies held by no album, and the window lists them ahead
  of MusicBrainz's answer. **An artist is found by name first, then by the songs' credits**:
  `elsewhere::artists_named_by` takes the `find_artist` matches of the typed words (asked as the
  third half, after the albums, `ui.md`) whose folded name or one alias has a word begun by every
  word typed, highest score first, so a band no song title names is still found; then the credits
  of the `find_songs` matches: a credit with a MusicBrainz id answering the words alike, heaviest
  first by the releases of the distinct recordings credited to it
  (`the_artists_a_search_names_lead_by_the_releases_their_songs_are_on_and_a_namesake_is_left_out`).
  Each artist is listed once by id and once by folded name, so one named and credited, or a
  namesake of one before it, is left out, since a found artist shows its name alone and two alike
  cannot be told apart
  (`the_artists_found_by_name_lead_those_the_songs_credit_and_none_is_named_twice`);
  `Library::unheld_artists_among` drops those held by id or key, up to
  `ARTISTS_FOUND_ELSEWHERE_AT_MOST` (4)
  (`an_artist_found_by_name_is_offered_once_beside_the_credits_and_never_when_held`);
  `Library::open_artist_found` bills it through `store::artist_named` under the id, stamps
  `artists.found_elsewhere` where it holds no track, album or credit, lands the profile
  (`land_artist`) and release groups (`land_artist_releases`). **`ORPHANS` spares an artist stamped
  `found_elsewhere`.**
- **Song link: followed to its recording by ISRC; by title and artist only under the strict rule.**
  `linked.rs`. `SongLink::read` takes one whitespace-free token: `MusicBrainz` recording URL,
  `Deezer`, or `Elsewhere` (a song page on a streaming service or song.link); nothing for an album,
  artist, playlist, other host or text with a space. `Library::follow_link` answers a `Linked`:
  `Held` (a recording link checked against `tracks.mbid`, a link elsewhere against `tracks.isrc` for
  every code `Reference::song_linked` names), `Found` or `Unnamed`. Each code goes to
  `recordings_of_isrc` in turn until one names a take; `the_take_linked` keeps takes within
  `LENGTHS_AGREE_WITHIN` (5 s) of the link's length, the closest. **No code names a take**:
  `LinkNames` carries the billed title and artist; `the_song_searched_for` asks `find_recording`
  with them and the link's length, phrase then words, accepting only under
  `enrich::the_recording_named` (the track identification's `matches_a_recording` weighing; no rule
  of its own). **Upload titles are read as billed**: `readings_of` reads *Artist - Song* where the
  part before the dash agrees with the channel (`- Topic` stripped); else (a `…VEVO` channel) the
  upload's own billing is asked first, the whole title under the channel second. `VIDEO_QUALIFIERS`
  is a closed list like `VERSION_QUALIFIERS` (*Official Video*, *Lyric Video*, *HD*, *4K*, …)
  stripped by `enrich::without_brackets_that`; *(Live)*, *(Remix)* stay. **A video may run past its
  song**: for a YouTube page (`linked::Footage::of`) where the strict search named nothing, the
  readings are asked again with no length and `enrich::the_recording_a_video_names` takes a take
  agreeing on title and credit that the video could have played whole (no longer than the video by
  more than `RECORDING_MAY_DIFFER_BY`, no shorter by more than
  `A_VIDEO_MAY_RUN_LONGER_THAN_ITS_SONG_BY`, 4 min).
- **Album link: followed to its release group by identifier, never title.** `AlbumLink::read`:
  `Release`/`Group` (`musicbrainz.org/release/<mbid>`, `/release-group/<mbid>`), `Deezer`,
  `Elsewhere` (album pages on Spotify, TIDAL, Apple Music, YouTube Music, Amazon Music, album.link).
  `FollowedLink::read` tries song, album, then artist. `Library::follow_album_link` settles a
  `NamedAlbum` via `linked::album_named`: group link asks `Reference::release_group`, release link
  `Reference::release` and takes its group; else `Reference::album_linked` gives the `Barcode`s the
  album is sold under (8 to 14 digits), each in turn to `Reference::releases_by_barcode`;
  `the_release_barcoded` takes a release only where its barcode is that code (`Barcode::names`:
  UPC-A and EAN-13 are one GTIN) and every release so barcoded is in one group. A held album
  carrying the group or release (`album_held`) gives `Linked::HeldAlbum`; else `Linked::Album`, both
  handed to `want_album` (a named pressing is read whole and its songs landed as the group's; a
  group-only link is wanted from the pressing most of its pressings share). **Playlist link**:
  `PlaylistLink::read` takes Deezer, ListenBrainz, Spotify (`open.spotify.com/collection/tracks` is
  `SpotifyLiked`, the signed-in account's liked songs), TIDAL (`tidal.com` or `listen.tidal.com`, a `/playlist/<uuid>` read whole as a UUID and kept lowercase), Apple Music and YouTube playlists (never
  an `OLAK5uy_` album list or a `watch` link carrying a `list`); `Reference::playlist_linked`
  answers a `LinkedPlaylist` of `ListedSong`s (`Recording`, `Named` (`LinkNames`; Spotify's and Apple Music's are
  followed by the strict search, TIDAL's by its ISRC first) or `Uploaded` (YouTube));
  `Library::follow_playlist_link` follows each as `follow_link` would;
  `Library::fill_playlist_named` (`playlist::fill`) puts held tracks into the list of that name
  (folded), only rows it lacks, else starts one under a free name (`Filled`). **Artist link**:
  `ArtistLink::read` takes `musicbrainz.org/artist/<mbid>` and `deezer.com/[lang/]artist/<n>`;
  `Library::follow_artist_link` answers `Linked::HeldArtist` or `Linked::Artist` with the
  `ArtistFound` MusicBrainz names. **An artist link elsewhere is followed by its page, never the
  name it shows**: `ArtistLink::Elsewhere` holds the page as MusicBrainz stores it (`artist_page`;
  `SOUNDCLOUD_PAGES_NAMING_NO_ARTIST` are no artist), `ArtistLink::pages` lists the pages to ask
  (Apple Music in another storefront also as `us`), `Reference::artist_at` says which artist
  MusicBrainz files a page under, taken only where exactly one; a Deezer artist is asked that way
  first, by name only where MusicBrainz files its page under nobody.
- **Lone word ranked; denied or alternated word looked up.** Unnegated, unalternated, non-`=` words
  are what `indexed` folds into the single FTS5 `MATCH` the index is joined for. Any other word is
  `INDEX_LOOKUP` in the `WHERE` (a subquery on the same index, scoring nothing); a search with every
  word denied or alternated has no join and relevance falls back to album order.
- **Relevance is weighed by where a word lands, never by FTS5's `bm25`.** `bm25` measures a row's
  length across every column, lyrics included, so a song with words sank below the songs of its
  own album (*toxicity* put *Arto* over *Toxicity*), and it cannot tell a word typed whole from one
  it only begins (*numb* put *I Didn't Change My Number* over *Numb*). The match set is the
  `MATCH`'s alone; only the order is `relevance.rs`: `Matching::join` joins `(SELECT rowid AS id,
  relevance(title, artist, album, genre, ?, leading) AS rank FROM tracks_fts WHERE tracks_fts
  MATCH ?) ranked`, binding the ranked words as `Sought::written` before the `MATCH` text, so every
  statement placing the join keeps its binds in order, and `rank` is `ranked.rank` everywhere
  (grouped listings take `min(ranked.rank)`). `weigh_on` registers the function on every
  connection; the `Sought` is read once a statement through SQLite's auxiliary data. Each piece of a
  plain word (a phrase as one run, a `lyrics:` word weighing nothing) lands on the token it is
  (`EXACT`) or begins (`PREFIX_FLOOR` plus `PREFIX_SPAN` times the share of the token typed), in
  the column where weight times landing is best; a column then earns its weight times the share of
  its tokens the words landed on, plus `OPENING` where they landed on its first. Landing counts
  `LANDING_OVER_COVERING` times covering, so a title holding the word leads a title the word only
  begins. `Leading` sets the weights: a song list leads with the title (title 4, artist 3, album 2,
  genre 1), the albums pane with the album, the artists pane with the artist, so *numb* lists an
  album called *Numb* over the album holding the song. Rows weighed alike are ordered favourites
  first, then most played, then in album order (`order_by`), so an artist's songs or an album's
  read as listeners know them
  (`a_song_named_by_the_words_leads_the_songs_of_an_album_named_alike`,
  `a_word_typed_whole_leads_a_word_it_only_begins`,
  `a_title_holding_the_word_leads_a_title_the_word_only_begins`,
  `an_album_list_leads_with_the_album_named_over_an_album_holding_a_song_named`). Denial is `NOT coalesce(…, 0)`: a row unable to
  answer (no album for `year:`, no duration for `length:`) satisfies it. `Matching::grouped` carries
  the lot into album and artist listings.
- **Words naming a title by an artist are read so, against the artists held.** `meant.rs`.
  `ByArtist::read` takes words with no grammar, split at the last standalone *by* (*Stand by Me by
  Ben E. King* keeps its title) or a spaced dash, artist first, each side holding a word.
  `Library::meant` weighs the artist half through `Spellings::artist_named` (the name the vocabulary
  holds whole, or nearest within `furthest_from`'s budget) and answers a `Meant` (the search
  `ByArtist::searched_as` writes: title words scoped `title:`, artist `artist:=`) only where that
  search holds a track; else words are searched as typed. The window reads every page through it
  (`Asked::meant` beside `Asked::text`) and offers the words as typed (`ui.md`). `words_asked` drops
  the *by* and the dash from the songs asked elsewhere; `songs_asked` carries the reading beside the
  words. **MusicBrainz's answer is weighed here, only where it bears the reading out**: where no
  match is `ByArtist::answered_by` the answer passes unweighed, the reading being wrong (*stand by
  me* is not *stand* by *me*); else `weighed_for` keeps matches whose credit is nearest the typed
  artist, of those the titles matching the typed title likewise.
- **A search matching nothing is answered in the catalog's own spelling; only then is the catalog
  read.** `spelling.rs`. `Spellings` = four `Vocabulary`s (titles, artists, albums, genres), each
  mapping a folded word to its drawn spelling and row count (`store::spellings`, through the
  `search::runs_in` splitting that lights a matched run). `Spellings::did_you_mean` corrects words
  of the parsed `Search` in place; terms, denials, phrases, scopes survive (`title:` weighs its word
  against titles alone); the result is the whole query rewritten via `Display for Search` (what the
  *Reads* chips draw). **Correct only where the catalog cannot already match, and never further than
  affordable**: `Vocabulary::holds` passes over a run the index would find (held outright, or
  beginning a held word: *exampl* is not corrected to *Example*, *exampke* is). `furthest_from` is the
  budget: under four letters never, up to seven (`ONE_LETTER_WRONG_UNTIL`) one letter wrong, longer
  two (`FURTHEST`); `apart_by` is a bounded optimal-string-alignment distance. Nearest wins, then
  the word most rows hold; the marked spelling is drawn. A suggestion is only ever a held word.
  **Run-together and split are corrections too; neither invents a word.** `Spellings::whole` is the
  *exact* reading; `run_together` where two runs joined name one held word and the two apart do not
  both, `split_apart` where one run cuts into held words (*exampleband* is **Example Band**). Order:
  join, nearest word, split. A split cuts into up to `MOST_PIECES` (4): fewest pieces win, then most
  rows. `run_tokens_together` joins across two plain undenied same-scope *tokens*; a scoped split is
  written as a phrase so `artist:` reaches both halves; `worth_asking` weighs an adjacent pair
  joined as well as each run alone. **A phrase, or a run of tokens, is weighed as a whole name
  before a word at a time**: `Vocabulary` holds multi-run names beside words; `instead_of_the_whole`
  weighs a quoted token against them first under the budget its whole length earns (`names` is
  `holds`'s counterpart); unquoted, `name_the_tokens` gathers adjacent same-scope plain tokens
  (longest run to two, `MOST_TOKENS_IN_A_NAME`) for `instead_of_the_name`, but `beyond_a_word`
  weighs a run as a name only where a token is a word the catalog neither holds nor can spell nearer
  (*the long walk in teh rain* is **The Long Walk in the Rain**, *example bnad* is still
  **example Band**). The budget is in letters (`letters_in`), not bytes.
- **The read is the cost: paid once, kept until a name could have moved.** `Library::did_you_mean`
  walks every title, artist and album name, so the window asks only where albums, artists, tracks
  and lyric matches (`sung`) all came back empty, on the background executor, and
  `spelling::worth_asking` refuses before the read where no word is long enough to correct.
  `Inner::vocabulary` stamps the `Spellings` with a counter and returns an `Arc` until the counter
  moves. **SQLite itself moves the counter.** `watch_the_names` lays `NAMES_MOVED_TRIGGERS` on the
  writer: `TEMP` triggers (that connection alone; never the schema or another program)
  step a row of a `TEMP` table wherever a row of `tracks`, `albums`, `artists` or `artist_genres` is
  inserted or deleted, or a column the vocabulary reads takes another value; an `update_hook` on the
  writer sees that row move and steps the counter. Invalidation is per *column*: a counted play, a
  favourite, a scan writing a title back unchanged drop nothing. Another process's writer is
  invisible to the hook: that half is `PRAGMA data_version`, read off the writer connection beside
  the counter into one `CatalogStamp { named, written_elsewhere }` (`Inner::names_stamp`), under
  `try_lock` (a search must not wait on a scan batch; a busy writer is this process writing, so the
  counter alone decides). Every delete on the four tables carries a `WHERE`, so SQLite's truncate
  optimisation (which skips the hook) cannot arise. `Library::written_elsewhere` hands the same
  reading out as a `WrittenElsewhere`, what the window watches (`ui.md`).
- **Which rows a name moved is journalled, not only that one did.** `renamed.rs`: temp triggers on
  `tracks` (`RENAMED_TRIGGERS`) insert-then-delete a row of `temp.titles_moved` or
  `temp.titles_added` keyed by the track id, so the update hook hears the id; the hook steps the
  names counter itself and notes `(counter after the step, id, added)` in `Inner::renamed`, a
  `Renamed` journal of at most `RENAMED_HELD_AT_MOST` (16 384) notes, oldest let go first.
  `Library::names_moved_since(a stamp)` answers `NamesMoved`: `Nothing` where the stamp still holds;
  `Everything` where another process wrote or a note after the stamp was let go; else `These {
  retitled, added }`.

## Playlists

- **A playlist is a list of cuts, not library rows.** `Cut` = `MediaLocation` + `Option<FrameSpan>`
  (the pair `Track`, `QueueItem`, `Resumable` carry); `playlist_entries` stores `path`,
  `span_start`, `span_frames` (`store::span` convention). Unscanned files are rows; a file leaving
  the library leaves its playlists named but unresolved. Read back = `LEFT JOIN tracks` on `path`
  *and* `span_start`: a `PlaylistEntry` has its `Cut` always, a `Track` only where cataloged. Local
  files only: `add_to_playlist` refuses another source's `MediaLocation`. `Cut::of` = catalog row to
  cut; `Cut::whole` = a sheet's path, command-line file, bus `AddTrack` (no region vocabulary in
  those formats). Folding doubles reads the whole cut: two cuts of one file = two rows, one cut
  twice = one.
- **Edits write only rows they move.** Append at `max(position) + 1`; remove shifts rows after; move
  shifts the span between ends; tidy rewrites from the first gone file. A shift parks rows at `-1 -
  position` and unparks in a second statement (`PRIMARY KEY (playlist_id, position)` refuses
  transient collisions). `position` stays dense, so spans are weighed against the list, never cast
  to `i64`: `move_in_playlist` answers false where either span end or the drop row is past the end,
  or the drop row is inside the span; `remove_from_playlist` takes first-named to list end, refusing
  a span starting past it. **Rows chosen apart are one edit.** `remove_runs_from_playlist` drops
  every row any of several spans holds (`Going::Rows`, the pass `remove_matching` uses) and
  `gather_in_playlist` takes the rows of several spans and sets them down together, in their order,
  at a drop row (`Span::gathered`, core: before the drop row when it lies above the first chosen row,
  after it otherwise, so one span lands as `Span::landing` says; answers false for a drop row that
  is chosen or past the end, and `KeptInOrder` refuses it as it does `move_in_playlist`). Both write
  from the first changed place on and are `Reach::Whole`, so each is one undo step.
- **A name is one name however written.** `playlists.folded` = `playlist::folded` (`to_lowercase`,
  all alphabets unlike SQLite `NOCASE`; then NFC, not NFKC) with the `UNIQUE`: two spellings cannot
  coexist; one function for stored and asked names (`Library::playlist_named`, `HOLDS_THE_WORD`,
  `PlaylistOrder::Name`). `Library::rename_playlist` refuses a spelling another playlist holds via
  `refuse_duplicate`, which excludes the renamed one. **A name has a length**: `wanted_name`, which
  every create, rename and fill passes, refuses a trimmed name past `MOST_PLAYLIST_NAME_CHARS` (256
  characters, counted without walking past the limit) as `Error::PlaylistNameTooLong`, so a name
  of megabytes never reaches the catalog, a sync or every `resources/list`; a name already stored
  longer stays (`a_playlist_name_past_its_limit_is_refused_wherever_it_is_given`).
- **Every row edit refuses inside its transaction.** `only_a_list` checks existence and not-a-query
  against the transaction (`Error::UnknownPlaylist`, `Error::NotAList` never stale). Dropping
  passes: `Going` = the question (`Gone`, `Doubled`, `Unwanted`, `Matching`); `asked_of` asks it of
  rows `numbered` read inside the transaction. Only the filesystem is asked outside: `gone_from`
  stats each distinct path first through a reader (a downed mount holds no write lock). A refused
  edit still pays the restore point. `copy_playlist` reads its source outside its transaction by
  design.
- **An edit by position names the rows it was drawn over, and the transaction refuses it once they
  have moved.** `AsDrawn` holds the `PlaylistEntry`s a window drew (`AsDrawn::whole`, or
  `AsDrawn::narrowed` under a search, whose rows stand at their own positions);
  `insert_into_playlist_as_drawn`, `remove_from_playlist_as_drawn`,
  `remove_runs_from_playlist_as_drawn`, `gather_in_playlist_as_drawn` and
  `move_in_playlist_as_drawn` ask `stands_as_drawn` beside `only_a_list`: every drawn row must
  still hold its cut at its position (and a whole drawing the whole length), else
  `Error::PlaylistMovedSinceDrawn` and nothing is written, so a sync merge, another device's edit
  or one of the window's own landing first never has a position strike the wrong row
  (`an_edit_by_position_is_refused_once_the_playlist_has_moved_since_it_was_drawn`,
  `an_edit_by_position_lands_where_the_playlist_still_stands_as_drawn`). No schema step: the
  stamp is what was drawn, read against `numbered`. The plain forms (MPRIS, MCP, the phones,
  `keeps.rs`) name no drawing and check nothing.
- **A playlist holds a list or fills itself from a query; both answer via `playlist_entries`.** A
  `playlist_queries` row = saved query: text, `SortOrder`, reading, row cap.
  `Library::playlist_entries` runs it instead of reading the table (queue, pane, MPRIS, sheet
  writers see an ordinary playlist); listing counts are the query's, **measured once a minute and a
  catalog move**: `measured_narrowed` (every `Library::measured`, so the browse panes' counts as well as
  a smart playlist's, through `Inner::measured_saved`) keeps each unnarrowed answer in a
  `KeptMeasurements` keyed by the query's SQL and binds, under the rows stamp the suggestions use
  (`Library::rows_stamp`; `track_credits` is among the tables that move it), the music filters and
  `MEASUREMENTS_KEPT_FOR`, since `added:`/`played:` windows slide with the clock, at most
  `MEASUREMENTS_KEPT_AT_MOST` answers, so listing every smart playlist or re-reading a page is not a
  whole-catalog count apiece (`a_saved_query_measured_twice_is_counted_once_until_the_catalog_moves`,
  `a_listing_measured_twice_is_counted_once_until_a_row_of_the_catalog_moves`). **The rows stamp
  moves for a row a listing could read, the heard counter for listening**: `track_rows_moved_triggers`
  lays temp triggers on `tracks` at open, over every column `pragma_table_xinfo` names (so a column a
  migration adds is watched unasked) but `NEVER_LISTED` (`seen`, `asked`, `asks`, `refusals`: a scan
  seeing a row again, a lookup's pacing) and `LISTENING` (`plays`, `played`, `favourite`), which step
  `Inner::heard` instead; the other `NAMED_TABLES` move it on any write. An answer that reads
  listening (`db::reads_listening`: any text, which may say `plays:`, or a listening order cut by a
  limit or offset) keys on the heard counter as well: a measurement in its key, a playlist's pictures
  in its `Pictured`, the suggestions always
  (`a_counted_play_or_a_row_seen_again_moves_only_what_reads_the_listening`). **A playlist's pictures
  are kept the same way** (`playlist::pictures`: a `KeptPictures` per playlist and `at_most` under the
  rows stamp, the playlists' revision and the music filters,
  `a_playlists_pictures_are_read_once_until_the_catalog_or_the_playlists_move`). A query refuses with
  `Error::NotAList`: `add`, `remove_rows`, `move_rows`, `prune`, `sort_playlist`, `remove_matching`,
  `fold_doubles`, `copy_playlist` into it, keeping in order; rename, play, export, drop work.
  `Library::revise_query` rewrites text, sort, cap, reading in place, renaming in the same step
  (undoable, `Edit::Revised`); a list refuses it with `Error::NotAQuery`. No album/artist id is
  held, so saving with an album selected cannot silently widen: *Save this search* appears only
  where the search box scoped the pane; CLI `--query` saves under an unused name and revises the one
  named. A query is read when asked (can differ twice running); a queue loaded from one is a
  snapshot. `Library::playlist_lists` (the picker for putting rows in a list): grouped pass, queries
  excluded in SQL, no `count(*)`.
- **A list is put in order by the library, not a row at a time.** `Library::sort_playlist(RowOrder,
  Direction)` rewrites in place (one `DELETE`, dense reinsert from the first moved row), answers
  rows moved: an ordered list costs no write. `RowOrder::Album`/`Artist`/`Title`/`Length` read the
  catalog via the tracks pane's order columns, unscanned last either way; `File` reads the path. An
  edit, not a property: a list in hand still appends at the end. **A list is in hand or kept in an
  order**: `Library::keep_playlist_in_order(Option<Kept>)` (`Kept` = `RowOrder` + `Direction`)
  writes `playlists.kept_order`/`kept_reading` and orders rows in the same transaction;
  `playlist::add` re-runs the pass, so hand adds, `--add`, imported sheets land where the order
  says. Kept refuses `move_in_playlist` and `sort_playlist` with `Error::KeptInOrder`; `None` = back
  in hand, rows stay; no change writes nothing (`Change::Nothing`). The window's
  `views/playlists.rs::Rows` is `InHand` (moved, edited), `Kept` (edited), `Narrowed` (edited),
  `Matched` (neither); movers, drag, reach, ✕ each ask one question, not "is it a query". CLI
  `--order <ORDER> [--reverse]`, `--keep`, `--by-hand`.

- **What a search showed is what a drop removes; nothing empties a list in one gesture.**
  `Library::remove_matching` reads matched positions and rewrites from the first that goes
  (`prune_playlist`'s pass, both `dropped_where`). It takes `&str`, not `Option<&str>`, so no call
  empties a list (emptied = discard). *Drop shown* only under `Rows::Narrowed`; CLI `--matching
  <TEXT> --drop` (`--drop` requires `--matching`). A narrowing a search reads nothing in (`???`,
  `!!!`) matches nothing, not no condition (`db::asks_for_nothing_it_can_read`); blank = no
  narrowing.
- **A doubled row is folded away, first of each staying.** `Library::fold_doubles` drops each row
  naming a cut (path+span) an earlier row named, via `dropped_where`; nothing folds on its own (a
  file twice is deliberate in `add_to_playlist`). `Library::tidy_playlist` asks gone and
  earlier-live-row-names-it (`Going::Unwanted`), dropping the union in one `Edit::Tidied` step (the
  pane's *Tidy*, one undo). CLI `--tidy` (missing files, `prune_playlist`), `--fold` (doubles),
  refused together. **A playlist is copied into another, never moved**: `Library::copy_playlist`
  reads rows (all, or search-matched) and lands them via `add_to_playlist`; `Error::IntoItself`
  refuses one playlist both sides; out of a query freezes a search into a list (CLI `--into <OTHER>`
  only, creating OTHER if absent). **Duplicated whole, one undo step**:
  `Library::duplicate_playlist` names the copy the first free of *NAME (copy)*, *NAME (copy 2)*, ...
  in one `undo::started_under_a_name_found` step (name weighed inside the taking write, so
  concurrent duplicators each get a name); a list keeps rows as stored plus kept order, a saved
  query its search, order, cap; pin, plays, when-played stay with the source.
- **A playlist's picture: the covered albums its rows reach first.** `Library::playlist_pictures`
  answers at most the covers asked, one per distinct picture (`pictured_by` identity and likeness).
  List: own order; saved query without cap: `pictured_by` over its search; with cap: the rows the
  cap leaves. `Library::pinned_playlists`: pinned ids and names, most lately pinned first, no join.
- **A playlist remembers the link it came from, imported once or kept in step.** `sourced.rs`;
  `playlist_sources` (no foreign key, as `playlist_plays`: a `Whole` undo deletes and rewrites the
  playlist row under its id, and a cascade would lose the source; `created` forgets the source of a
  reused id, and every read joins `playlists`) holds the link as `PlaylistLink::page` (read back by
  `PlaylistLink::read`, `a_playlists_page_reads_back_as_the_link_it_was_written_from`), the
  `Upkeep` and when it was last read. `Playlist::source` rides the listing's `LEFT JOIN`.
  `Library::fill_from_the_link` is the one write: `Upkeep::Once` is `playlist::fill` (the list of
  that name gains what it lacks; the source is written only where the playlist was started or had
  none), `Upkeep::InStep` finds the playlist already following that link and mirrors it, else starts
  one under a free name, so a kept playlist never takes over a hand-made one of the same name.
  **Mirroring is one undo step** (`playlist::mirror`, `Edit::Refreshed`, `Reach::Whole`): the rows
  become the held songs in the service's order, counted as added and taken out as multisets, a kept
  order applied after; equal rows write nothing. `Library::refresh_playlist` reads the link again
  (`Error::NoPlaylistSource` without one): once = fill by id (`playlist::fill_into`), in step =
  mirror; it stamps `refreshed` and hands back only found songs **no want already names**
  (`is_recording_wanted`), so a timed refresh never makes a given-up want due again. A link naming
  nothing now answers `None` and leaves the rows. `playlists_due_a_refresh` = in step and
  `KEPT_IN_STEP_EVERY` (6 h) since the last read
  (`a_playlist_kept_in_step_with_its_link_takes_what_the_service_added_and_drops_what_it_took_out`,
  `a_playlist_imported_once_keeps_what_the_service_took_out_and_can_be_kept_in_step_later`).
- **A Deezer profile is followed whole, or moved to Resonate once.** `ProfileLink`
  (`deezer.com/[lang/]profile/<id>`, a fourth `FollowedLink`; `spotify:account`, the signed-in Spotify
  account, is the same thing read through the listener's sign-in: `online.md`'s *A Spotify account*)
  is answered by `Reference::profile_linked` with the playlists the profile made and its loved tracks
  (`LinkedProfile`). `Library::follow_profile` imports each through `import_playlist_link` under its
  own title. In step it remembers the profile (`profile_sources`, and in `profile_playlists` every
  page it listed, the step `A_PROFILE_IS_FOLLOWED_WHOLE`), so the next follow imports only what is
  new there, refreshes what is still kept, **never revives a playlist the listener let go** (a page
  known before whose playlist is no longer kept in step is counted `let_go` and passed over) and
  forgets the link of one deleted there (`gone`; the rows stay). Once, every playlist is imported and
  its link forgotten, and the profile is followed no longer. Songs already wanted are not handed back
  to be wanted again (`not_yet_wanted`, as `refresh_playlist`). `profiles_due_a_refresh` = followed
  and `KEPT_IN_STEP_EVERY` since the last follow
  (`a_profile_followed_takes_its_new_playlists_lets_go_of_its_deleted_ones_and_never_revives_one_let_go`,
  `a_profile_moved_once_leaves_its_playlists_with_no_link_and_is_not_followed`).
- **A search narrows a playlist; shown = played.** `Library::playlists` matches each standalone word
  against the name; a term is passed over; no standalone word = whole index.
  `Library::playlist_entries` runs the whole text against the catalog: an unscanned row falls out; a
  saved query's text and the typed one are read *beside* each other (`db::matching` takes both
  texts, asks their clauses together) under the query's cap; listing count stays the query's.
  `PlaylistEntry` carries `position`, so a narrowed row's number and ✕ are the list's;
  `Rows::Narrowed` is edited, not reached/moved (narrowing broke the adjacency a `Span` needs).
  Whole regardless of search: Rename, Sort, Tidy, Export, Discard. What is shown: Play, Play next,
  Add to queue, Copy, Drop shown, row gestures. Playing a narrowed playlist leaves
  `Library::playing_playlist` unset.
- **A listing is an order and a `Direction`; its drawer picks both.** `Library::playlists` takes
  both, `order_by` writes the sense into SQL (pinned first, ties by id), so a reading is the
  query's, not a `reverse()`: never-played sits last in *Most recent first*, first in *Longest ago
  first*. `PlaylistOrder::reads` = the direction an order *opens* at: ascending `Name`, descending
  the other five (`Created`, `Modified`, `Played`, `Plays`, `PlaysThisMonth`); the pane's *Reading*
  row and `resonate playlists --reverse` flip it. The bus opens ascending always (MPRIS defines
  `CreationDate`, `ModifiedDate`, `LastPlayDate` oldest first) and maps `reverseOrder` to
  `Direction::Descending`.
- **Which playlist is in play is the library's, kept by the queue it was loaded as.**
  `Library::playing_playlist` = a cell beside the catalog holding a `Playing`: `PlaylistId` + the
  `QueueStamp` `engine::stamp_of` reads off the loaded rows (locations and spans, not handed ids);
  it answers only where stamps agree. The queue restamps on every row arriving/leaving (a sum of a
  term a row, each hashed with its load-order place: `audio.md`);
  `Queue::playing_from` stamps the rows outside the queued-next run, which the engine
  publishes as `PlayerState::queue_stamp`: an `Insert` into the playlist's rows or a `Remove` takes
  the badge off wherever it came from; rows queued next leave it; `Queue::split` restamps;
  reordering the same rows stamps the same (read off `items`, not `order`).  `QueueItem` derives no
  `Hash`: `engine::stamp_of` is the only stamping path. Only held playlists: `set_playing_playlist`
  fills the cell from whether `played_now` counted the play (`counted_a_play`). Not persisted (as
  the queue); the same call writes `playlists.played` and steps `playlists.plays`; loading twice
  counts twice. `Library::playlists_revision` = companion cell bumped by every playlist write,
  watched by a 200 ms bus poll; the engine publishes after applying the load, so the badge trails
  the queue by a poll.

## Undo

**A followed copy of a shared playlist refuses every edit**: `undo::edited` answers
`Error::PlaylistReadOnly` for all but `Edit::Discarded`, which is leaving (`shared-playlists.md`).

- **A playlist edit is one undoable step: the playlist as it stood.** `undo.rs` is all of it.
  `undo::edited` wraps every mutator's transaction: reads name, kept order, saved query and the rows
  its `Reach` names; keeps the restore point only if the change moved something (`Change::Made`, not
  `Change::Nothing`). `undo::started` is the twin for gestures creating a playlist. `Library::undo`
  writes the newest step back; a `Whole` step = one `DELETE` of the playlist row (cascades entries
  and query) then a dense rewrite, so a discarded playlist returns under its id. `played`, `plays`,
  `pinned` are read off the row, not restored; the date last changed is restored.
  `Library::start_playlist` and `Library::revise_query` are single calls (two calls = two steps).
  Stack `Inner::steps`: 32 steps (`STEPS_HELD`), 50 000 rows (`ROWS_HELD`), per run (command line:
  no undo); the newest step is always kept.
- **A step holds only the rows its edit could have moved.** The mutator names a `Reach`;
  `Reach::settled` makes the step's `Reached` inside the transaction: `Unmoved` (rename, revision):
  no rows; `From(len)` (`Reach::Appended`): rows from the old length on; `Window`: the run an edit
  replaced (`Reach::Emptied`, `Reach::Shuffled`), clipped by `clipped` in signed arithmetic;
  `Whole`: discard, sort, keep, row-dropping passes, append to a kept list. Restore: `Unmoved` =
  `written_over` (the playlist row, query rewritten if any); `From` = `written_over` +
  `rewritten_from`; `Window` = `written_over` + `rewritten_within` (delete the `leaves` rows, shift
  later rows via `closed_up`'s park-and-unpark, write `holds` rows into the gap); only `Whole` takes
  the cascading `DELETE`. `undo::walk` reads the standing it overwrites through `Reached::turned`,
  so the inverse holds the same stretch.
- **A step is walked either way; walking writes it back the other way.** `undo::walk` serves
  `Library::undo` and `redo`: pop a step, read the standing it will overwrite, apply, push what was
  read onto the other stack (`Inner::walked`, with its own 32-step / 50 000-row bound); no step
  carries an inverse. No playlist under a step's id = `Standing::Fresh`; walking one that discards
  the playlist in play clears `playing_playlist`. The next edit ends a redo (`undo::note` clears
  `walked`). Ids stay safe: undo is strictly last-first, so a step on `walked` never names a
  playlist SQLite has since given the id to.  **Walked only over the playlist its edit left.**
  `Step::left_at` = the playlist's `modified` stamp as the edit finished (`None` if it discarded the
  playlist); `walk` re-reads it in the restoring transaction; any other value =
  `Error::PlaylistChanged`: step dropped, nothing written. The command line, MCP or a second
  instance adding a row, and `organise::files_moved` rewriting row paths, end the steps under them.
- **A model's edit is offered to the window through the catalog; the window takes it onto its
  stack.** A process that called `Library::offer_edits_as_a_model` (`resonate mcp` alone) writes
  every step it stacks, in the edit's own transaction (`offered::offered_if_asked`), into
  `offered_steps` (the `Step` column by column: edit code `Edit::code`, the `Reached` as a code
  and three numbers, `left_at`, the `Held` or the fresh name) and `offered_step_rows` (its rows),
  keeping the newest `STEPS_HELD` and `ROWS_HELD` (`offered::trimmed`; a step over `ROWS_HELD`
  is not offered). Its undo withdraws the offer in the restoring transaction; its redo offers the
  inverse. `Library::take_what_a_model_offered` (a non-offering process: the window) reads and
  deletes every offer in one write and keeps those `undo::still_standing` finds still walkable,
  newest first per playlist: a step whose `left_at` is the playlist's `modified` now, then one
  whose `left_at` is the stamp the kept step put back (`Step::left_before`); the first that does
  not chain drops it and every older step of that playlist (another process wrote over it). Kept
  steps go onto the stack oldest first through `note`, as `Maker::AModel`, which
  `Undoable::made_by` carries through undo and redo. An offer with a code this build does not
  know is passed over with a warning. A step taken by the window stays on the model's own stack
  too; whichever walks it first moves `modified`, so the other's walk is
  `Error::PlaylistChanged` (`an_edit_a_model_made_is_taken_onto_the_windows_undo_and_walked_back_there`,
  `an_edit_a_model_undid_or_another_process_wrote_over_is_not_taken`).

## Sheets

- **A playlist leaves and arrives as M3U, PLS or XSPF; a sheet names files, not tracks.** `sheet.rs`
  is the seam (`Library::import_playlist` / `export_playlist`): reads bytes, settles encoding,
  decides from the *text* which format, hands `m3u.rs`, `pls.rs` or `xspf.rs` the job;
  `sheet::parse` reads a sheet with no file. Shared there: the relative-or-absolute path rule,
  percent escaping both ways, and the staged rename over the target. **An export lands where a
  linked sheet points** (`sheet::landing_of` canonicalises the target, so a symlinked `.m3u` stays a
  link: `a_playlist_exported_over_a_linked_sheet_rewrites_what_the_link_names_and_keeps_the_link`;
  a link naming nothing yet is followed hop by hop, at most `LINKS_FOLLOWED_AT_MOST`, to the name
  it points at, so a dangling link stays a link too:
  `a_playlist_exported_over_a_link_naming_no_sheet_yet_writes_where_it_points_and_keeps_the_link`);
  rows are still written relative to the path as given. **An export names its format by the path's
  extension** (`PlaylistFormat::named_by`); one that names none is `Error::NoPlaylistFormatNamed`, so a
  `notes.txt` is never written over as M3U
  (`an_export_over_a_file_that_names_no_playlist_format_is_refused_and_leaves_it_alone`). The stage is a hidden sibling of the landing
  (`.<name>.<pid>-<n>` and `organise::STAGED`), noted in `staged_writes` before a byte is written
  and held under `Held::made` until renamed, so a kill's stage is swept by the next
  `sweep_what_a_dead_writer_staged`; it carries the replaced file's mode, owner and extended
  attributes, is `sync_all`ed, the folder synced after the rename, and `staged_left` removes it on
  any failure. Writing picks the
  format by the target's extension (M3U where it declares nothing); reading picks by content.
  - **Track facts are never believed**: a row is a path, so `#EXTINF:`, `TitleN`/`LengthN`,
    `<title>`/`<creator>`/`<duration>` are written, never read. XSPF text is unescaped in one pass
    (`&` looks for its `;` only within `LONGEST_ENTITY` bytes).
  - **Non-`file://` rows** are counted, not refused. Scheme and `localhost` authority are read per
    RFC 3986 (`FILE:///a.wav`, `file:/a.wav` local; `file:track.flac` relative). A row empty once
    trimmed names nothing.
  - **Encoding**: byte-order mark (UTF-8; UTF-16 either way, odd length refused), else valid UTF-8,
    else the code page `resonate_core::text` detects (`rust-style.md`), unless the name declares
    UTF-8 (`.m3u8`, `.xspf`) or the bytes hold a NUL; either refusal =
    `Error::UnreadablePlaylistFile`. A line ends at `\n`, `\r\n` or a bare `\r` (`sheet::lines_of`).
  - **Import reconciles by count, not set**: a row the playlist holds counts as already there (a
    sheet read twice is a no-op); a file the *sheet* names twice is two rows. A taken name is
    appended to, not refused.
  - **A row is written as a path only where `sheet::as_a_row` finds it reads back as itself**, else
    as an escaped `file://` URI.
  - **Settling**: the parse settles lexically (`settled`). `playlist::cuts_of` settles each row
    against the catalog: the path as written where a track holds it, else the path under a root a
    folder of it resolves to, else its canonical path (canonical for every row would lose a file a
    `follow_symlinks` scan stored through its link), or lexical where the file is absent. A row
    naming a file nowhere on this machine is reconnected by trailing components: the one catalogued
    path whose last components agree with the most of the row's, at least two; a tie leaves the row
    as written. The candidates are read off `tracks_by_file_name` (the generated `tracks.file_name`,
    matched `COLLATE NOCASE`, so ASCII case only), one probe per distinct lost file name; a name
    beyond ASCII alone scans the catalog once, lowercased by Unicode as the components are
    (`a_sheet_naming_a_file_in_another_case_beyond_ascii_still_reconnects_it`).
  - **Windows rows**: backslash and no forward slash = a Windows path; `forward_separated` turns the
    separators, and off Windows `reads_back_as_itself` refuses a row it would turn (`AC\DC.wav` is written as an
    escaped `file://` URI). A literal backslash cannot stand in a `file://` URI or XSPF location
    (writers escape it `%5C`), so `sheet::forward_escaped` turns every literal one into a separator
    *before* unescaping.
  - **Written on Windows**: a file is named from the sheet's folder by `path_text::beneath`, which
    weighs both without a `\\?\` prefix (`\\?\C:\` against `C:\`, `\\?\UNC\nas\share` against
    `\\nas\share`, the drive letter in either case), and the row keeps Windows' `\` (an XSPF
    location its `/`). There a backslash is a separator, so `separated_as_read` passes it, but only a
    row of plain components is a path: a file elsewhere is a `file:///D:/…` or `file://nas/share/…`
    URI, `sheet::escaped` being core's `uri_rest_of_path`, and `local_file` reads a share's authority
    back as the share. `sheet::resolved` joins a relative row to the folder spelled plainly, so
    either separator resolves under a verbatim folder, and answers the verbatim spelling the scan
    stores (`every_format_written_on_windows_reads_back_the_files_it_named`, run on Windows).
  - **Size**: the 64 MiB ceiling (`LARGEST_PLAYLIST_FILE`) is weighed against the declared size, the
    read size and what an export would write (`read_back_within` refuses past it as
    `PlaylistFileTooLarge` before a byte lands).
  - **Short and missing**: `Library::prune_playlist` drops rows whose files have gone (asked for).
    PLS `NumberOfEntries` is weighed against the text, shortfall in `Imported::short`; M3U and XSPF
    declare no count.
  - **A tidy drops only what is surely gone.** `gone_from` weighs a file gone where the stat
    succeeds on a non-file, or answers `NotFound`/`NotADirectory` (other failures keep the row) and
    the path is on no volume `volumes::is_mounted` finds unmounted, under no root whose directory is
    missing, under no desktop mount point nothing stands at
    (`volumes::is_under_a_mount_point_not_there`: `/run/media`, `/media`, `/mnt`; on macOS
    `/Volumes`), under none
    `/etc/fstab` lists that `/proc/self/mounts` does not (`volumes::listed_and_not_mounted`), and
    either the file's own folder stands or, its folder gone too, the nearest standing folder above
    holds something. **A row notes its volume as added**: `start`, `add`, `import` find the mount
    point above each row's folder (highest folder sharing the nearest standing one's `st_dev`;
    `volumes::under`) and `volumes::note` writes it beside the rows, so a hand-mounted drive no
    table lists is out of reach once unplugged.
- **A cue row leaves as its file plus VLC's times, and returns as the cut.**
  `#EXTVLCOPT:start-time=` / `stop-time=` lines before an M3U row; the same two options as
  `<vlc:option>` in a track's VLC `<extension>` in XSPF. Seconds = the cut's frames at the track's
  rate; reading back takes the rate the catalog holds for the row's path, or probes the file once on
  import (`probed_rate`), and lands on the written frame. A row whose file the catalog lacks and
  will not probe, or a PLS row, is the whole file. `Sheet::locations` holds `Listed` rows (a
  location and its `Timed`): the parse stays I/O-free and the fuzz target reaches it.
- **`xspf.rs` reads its own markup; every leniency is deliberate.** A tag ends at the first `>`
  *outside* a quoted attribute value. `xml:base` resolves down an element stack: a relative
  `<location>` answers to the base in force; a non-`file://` base makes every relative row under it
  count as elsewhere. A track's `<location>`s are alternates: the first naming a local file is the
  row; none = one `elsewhere`.  `<album>`, `<image>`, `<annotation>`, `<meta>` stay unread on
  purpose (a sheet is never a source of tags). Writing is strict where reading is lenient:
  `marked_up` escapes the five entities and drops every character XML 1.0 forbids.

## The MPRIS seam

- **`resonate-mpris` reaches playlists through a seam, never the library.** `Playlists` is the trait
  `Mpris::start` takes beside `Host`, filled by the binary with a `Collection` over the `Library`
  and `Player`. The interface is served only when one is supplied: no catalog = no
  `org.mpris.MediaPlayer2.Playlists` advertised at all.
  - `Orderings` comes from `mpris::PlaylistOrder::ALL` (Alphabetical, CreationDate, ModifiedDate,
    LastPlayDate: the spec's four, distinct from the library's six): an unadvertised ordering is
    refused, not answered under another; `UserDefined` is among them.
  - `PlaylistCount`, `ActivePlaylist`, `PlaylistChanged` are diffed from the player properties' 200
    ms poll, against a listing re-read only when `Library::playlists_revision` moves. `moved` asks
    of every row: a playlist held under another name = `PlaylistChanged`; one that arrived or left =
    `PlaylistCount` announced, even where an addition and a removal in one sample leave the count
    equal (the spec has no signal for a playlist made or gone).
  - Neither seam read is `Library::playlists`: `Playlists::count` = `Library::playlist_count`, one
    `count(*)` over `playlists`; `Playlists::listing` = `Library::playlist_names`, id and name with
    no join, `GetPlaylists`' `index` and `maxCount` as `OFFSET` and `LIMIT`. Both query SQLite on
    the bus thread. The bus cannot ask for a narrowing, so the seam takes none.

A track keeps its file content advisory as nullable `tracks.explicit`: true for explicit, false for a censored take and null for unmarked. The appended `TRACKS_KEEP_THEIR_CONTENT_ADVISORY` migration marks existing rows `probe_again`, so the next incremental scan reads their advisory without discarding library metadata. A rescan replaces the advisory with what the file now says.

`Reference::share_file` optionally uploads a whole local file and returns its public URL; references without upload support return nothing. This explicit file sharing action is separate from `Shared::written`, which still produces streaming links alone.

### Explore

`explore_blueprints` plans daily discovery playlists (`ExplorePlaylistKind`: `DiscoverMix`,
`BeyondArtist`, `GenreDiscovery`, `FavouritesExpansion`, `RediscoverBeyond`) purely from the
listener's local `ExploreProfile` (artists heard over the last ninety days, favourites,
largest artist groups, left-behind artists, top genres) and the `Kinship` graph with a daily
turn. `ExploreCache` caches search results per `(artist, SongCatalog)` in memory and persists them
through `ExploreStore` (`EXPLORE_SEARCHES_ARE_KEPT`: `explore_artists` and `explore_songs`) for
`EXPLORE_CACHE_DAYS` (seven days), keyed by `(catalog, scheme, artist_key)`, so restarting the app
curates Explore playlists and mixes without re-querying providers over the network while explicit
refresh bypasses and overwrites the cache and expired rows are pruned. `HydratedBlueprints::curate`
excludes held copies (`ExploreTrack::is_the_song`), spreads albums and spaces artists across
playlists; `weave_mix` interleaves streamed `ExploreOffer`s into local mix tracks (`MixEntry`) at a
bounded cadence while avoiding adjacent duplicate artists. `Library::kept_explored_locations` reports
queued served keeps for UI state. An absent service costs its offers and the other results still
stand.

**Whose algorithm picks** is `ExploreSources`: the chosen `SuggestionAlgorithm`, the catalogs whose
service may stream (`SongCatalog::plays`) and the recommenders the registry holds. *Resonate* (the
default) is what is written above: the listener's own kinship, each artist searched on every
catalog. *Tidal* or *YouTube Music* asks that service for the songs like the artists a blueprint or
mix is seeded with (`PlaysInPlace::recommended`, `providers.md`'s *Songs a service recommends*). A
service that both picks and plays offers its own songs and no other is searched
(`a_service_chosen_to_pick_and_play_is_asked_for_songs_like_an_artist_and_no_other_is_searched`);
one that picks and does not play has its songs looked for on the catalogs that do, at most
`RECOMMENDATIONS_LOOKED_FOR_AT_MOST` asked after and `RECOMMENDATIONS_PLAYED_AT_MOST` taken
(`songs_picked_by_a_service_that_does_not_play_are_found_on_the_ones_that_do_and_kept`). Where the
chosen service is not set up, is away or names nothing, Resonate picks, so the shelf is never empty
for the choice
(`resonate_picks_where_the_chosen_service_is_away_has_nothing_or_is_not_set_up`). What an algorithm
picked is cached apart from another's, in memory and in the store, where the catalog's name is led
by the algorithm's, so no step was needed and changing the choice never shows the last one's songs.
`ExploreOffer::keeps` says whether the service may download the song, so a front end draws no
Download that would do nothing
(`a_service_that_may_not_stream_is_never_suggested_from_and_one_that_may_not_download_says_so`).

### Covers found beyond the library

`COVERS_FOUND_BEYOND_THE_LIBRARY_ARE_KEPT` appends `found_covers`: the bytes a reference answered for
a release a search found (a found song's or album's sleeve), keyed by the release's id.
`Library::keep_found_cover` keeps one (never one over `FOUND_COVER_BYTES_AT_MOST`, 2 MiB) and prunes
in the same write what is older than `FOUND_COVERS_KEPT_FOR` (30 days, the kept answers' month) and
all but the newest `FOUND_COVERS_HELD` (512) within `FOUND_COVERS_BUDGET` (64 MiB);
`Library::found_cover` reads one back while its month lasts. A miss is not kept, so a release with
no cover is asked again on the next run
(`a_found_cover_is_read_back_until_its_month_is_out`,
`the_newest_found_covers_are_kept_and_the_oldest_give_way`, `a_cover_too_large_to_keep_is_left_unkept`).

### Explore covers

`EXPLORE_COVERS_ARE_KEPT` appends `explore_covers` to the desktop catalog. Artwork is kept for
`EXPLORE_CACHE_DAYS` by catalog, source scheme, cover ID and drawn side, with the song ID as a
separate key where the service has to find its cover. A write prunes expired entries and keeps the
newest 256 responses within 64 MiB. A response over 2 MiB can be drawn without being kept.
