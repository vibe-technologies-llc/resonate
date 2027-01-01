---
paths:
  - "crates/resonate-mobile/**"
  - "crates/resonate-bindgen/**"
  - "android/build-native.py"
  - "ios/build-native.py"
---

# The mobile boundary

`resonate-mobile` is the one native boundary both phone front ends sit on: UniFFI proc-macros export
`MobilePlayer` and its records, and `resonate-bindgen` writes Kotlin (`android.md`) and Swift (`ios.md`) from
the same library metadata. Behaviour that is the boundary's (document catalog, playlists, sync bridge,
downloads, online orchestration, enrichment) is described once in `android.md` and holds for iOS; this file
holds what is the crate's alone. The phones have no vault and none is planned: a song stays the listener's file.

## Unsafe

`resonate-mobile` is one of the four exceptions to the workspace's unsafe prohibition, approved for the native
boundary (the others are `resonate-win32`, `resonate-apple` and `resonate-linux`; `windows.md`,
`dependencies.md`). UniFFI generates the FFI scaffolding. The handwritten `unsafe` is four blocks in three
files, plus the exported `unsafe extern "C" fn qsort_r`.

- **An owned descriptor** (one block each in `documents.rs` and `downloads.rs`): the front end hands Rust a
  descriptor it opened, transferred once and closed by Rust's `File`. Both refuse a negative one themselves, so
  no caller can forget the check: `documents::owned` as `NotFound` for `document_not_found()`, else
  `PermissionDenied`; `downloads::fresh_destination` as `InvalidDescriptor`. The second takes only a newly
  created file (a download, a received song, a lyric sheet made beside a song), never an existing music
  document.
- **`qsort_r` on Android** (two blocks in `bionic.rs`, calling the comparator and slicing the records):
  pure-Rust zstd calls it and bionic exports it only from API 36, so the app at API 34 would not link. The order
  is worked out by safe code over indices (the comparator always reads records where they lie), and where the
  system has its own the loader binds that.
- **The iOS audio unit is not here**: its AudioToolbox calls are `resonate-apple`'s `Unit`, shared with macOS.
  Every other crate stays `forbid`. New errors are typed and bounded (`errors.md`).

## A panic is an error on the phones

The release profile aborts on panic, right for the desktop and wrong across the boundary, where UniFFI's
`catch_unwind` turns a panic into an error the app shows. Both `build-native.py` scripts therefore build with
`CARGO_PROFILE_RELEASE_PANIC=unwind` and `LTO=fat`. The render callbacks abort (`remote_io_render::render`
catches the panic and calls `process::abort`), since an unwind may not cross `extern "C-unwind"`.

**A callback that throws is answered for the front end, never unwound through Rust's threads.** UniFFI panics
where a non-`Result` callback fails, on threads no `catch_unwind` covers, so every call goes through
`foreign::answered`: `open_document`/`rewrite_document` answer `document_refused()`, `prefer_bit_perfect`
refused, `mix_freely`, `moved` and a `Logbook` line done. A failed `Logbook` writes no warning, which would call
it again.

## An error is the sentence the app shows

- **`Error` is `flat_error`**, so a front end sees `Display` alone: a variant a listener meets is a capitalised
  sentence composed from typed fields, never a debug print of an op. `downloads::failure_of` is the one reading
  of a provider's error.
- **Every sentence comes from the crate's catalog** (`words/en/*.ftl`, one area per subject). A foreign error or
  another crate's words (a service's title, a Wrapped slide) are that crate's.
- **Said in the phone's language** (`language.md`): `speak_languages(tags)` takes the platform's preferred
  languages, settles on one spoken here and the region from the first tag. It is a free function, called before
  the player opens and whenever the languages change.
- **A measurement that will not fit says which file** (`Error::Measurement { file, source }`,
  `failure::of_a_measurement`). `fit_measurement` is synchronous CPU work the caller runs off the main thread;
  its result field is `imported`, since `import` is a Swift keyword.
- **A live measurement is two calls and a rate**: `measurement_rate_for`, `measurement_sweep`,
  `fit_recorded_sweep` (`eq.md`).

## A failure is told by its cause

`failure.rs` words `resonate_engine::Cause` as the desktop's toasts do, so a missing file, unsupported format,
damaged file and refused device read differently. `Snapshot.failure` is `would_not_play` or `would_not_do`.
`Error::Player`, `Decode`, `Domain` and `Reference` word through the same.

- **A wait for a device is a state, not a failure** (`Snapshot.waiting`). It stands in every snapshot, paused
  included, until an output is bound again or the transport stops.
- **A snapshot carries `output_rate`, `underruns` and `overs`** (clamped samples), 0 with no stream.
- **`snapshot` drains engine events and takes the failure**; a caller that needs only the transport asks
  `transport`.
- **The engine is hinted from the document catalog** (`hinted.rs`, `Sources::hinted_by`): a studied whole
  document's true peak, lowpass and loudness, and album gain where every document of the album is studied. A
  peak nobody studied is measured as it plays and kept (`measured_peaks`; forgotten by trigger when `size` or
  `modified` moves); a study outranks it. Hinting runs off the engine thread and waits for the catalog at most
  `THE_CATALOG_AWAITED_AT_MOST`, opening unhinted past it.

## The engine's events are heard on a thread of the boundary's

- **`watch_closely(closely)` is a free function**, set before the player opens, letting engine threads nap up to
  `LOOSE_TICK` when nobody looks (`audio.md`).
- **`watching.rs` keeps one thread per player** (a `Weak`, so a dropped player ends it) which **counts
  listening** (on events and every `COUNTED_EVERY_WHILE_PLAYING` while playing, so no front end's poll rate
  decides what is a listen; `snapshot` does not count) and **tells the front end** (`watch_player`, `moved()`
  once for any burst of events, and once for each remote command carried out).
- **`tell_while_playing` lets a backgrounded phone rest its own clock**: `moved()` once per count period while a
  zone plays and once as it stops, and the engine's `Sight` deepens the ring while away.
- **A song being opened is the song a snapshot names** (`row_being_opened`), or a skip would draw an empty
  player. **A seek in that window is kept** and sent as `SeekToMoment`, since a served row's rate is unknown.
  **A save in that window keeps rows and row but not the place** (`place_to_save`): a 0 would overwrite the seek
  still owed.
- **A paused load waits to land** (`Command::Resume` via `command_landed`), so the next queue edit reads the
  load's revision. An autoplaying load is not waited for.

## The catalog does not hold the transport

- Nothing the transport needs waits on the catalog's one connection: `snapshot` copies under the player lock and
  reads the catalog after releasing it, and a steady tick takes no catalog lock (the row's `Track` is kept with
  its URI and catalog revision).
- Long reads are chunked (`ROWS_READ_PER_HOLD` a hold; the search index in pages of 2 000) so a snapshot or a
  favourite gets in. A save passes over a row the catalog no longer holds and heals on the next tick.
- **A walk of pages is read from the index it began on** (`filtered_page`, `saved_search_walk`,
  `pinned`), `WALKS_PINNED_AT_MOST` kept for `A_WALK_PINS_ITS_INDEX_FOR`, so enrichment writing once a second
  does not rebuild per page; a lapsed pin answers the current revision and the walk restarts.
- A playlist file or link's matches take the lock per song over indexes.

## A playlist kept in step with its link

`playlist_links.rs` is the phones' half of `library.md`'s *A playlist remembers the link it came from*.
`playlist_links` has no foreign key and a trigger drops a link when an id is reused, so an undone delete comes
back without it.

- `import_linked_playlist` matches each song (`local_match`) and, kept in step, mirrors the playlist already
  from that link and wants the rest (`save_wanted`, never re-arming a given-up want).
- `refresh_linked_playlist` makes the rows the held songs in the service's order as one undo step; imported
  once, it only appends what is lacking. `playlists_due_a_refresh` uses `KEPT_IN_STEP_EVERY`.
- **A Deezer profile is followed whole** (`profile_links.rs`, `library.md`): each playlist lands under its own
  title, a page gone forgets its link, and one with nothing held is kept in step. A phone names a profile, never
  shows its link, and `profile_link_service`/`playlist_link_service` keep the host lists here.

## A Spotify account on a phone

`spotify.rs` adds what a phone needs to `online.md`'s *A Spotify account*.

- The front end keeps client ID and refresh token in its secret store and hands them over
  (`configure_spotify`); rotations come back through `refreshed_spotify_token`.
- `authorize_spotify` binds the desktop's one `SPOTIFY_REDIRECT` (the address the listener's app registers);
  `finish_spotify_authorization` waits on the caller's thread until the browser answers or
  `cancel_spotify_authorization`. The redirect is caught in-process, so the app must stay alive while the
  browser is up (neither phone has been seen doing it, `docs/BLOCKED.md`).
- A refused token is `SpotifySignInLapsed`. `sign_out_of_spotify` forgets grant, links and following, keeping
  rows.
- **A song is held by its ISRC first** (`local_match`, within 5 s), then by name. A list read through an account
  takes `ACCOUNT_SONGS_READ_AT_MOST`, not a page's limit.

## The songs an album lacks

`album_songs.rs` is the phones' half of `ui.md`'s merged album rows. `release_songs` (no foreign key, since an
album is no row) is written whole whenever a release lands on an album; `learn_album_songs` asks once for an
older one. `album_songs_not_held` leaves out what the album holds by the desktop's passes (recording, title in
place, title anywhere, place, `local_match`), one file answering one song, so a song held under another album is
not offered again.

## The releases and songs an artist lacks

`artist_discography.rs` is the phones' half of `library.md`'s discography, which the document catalog kept
none of. An artist page is keyed by name, so its id is the one most of the songs under that name carry; with
none, nothing is asked. It reuses the desktop's rules (`worth_keeping`, `pressing_of`, `songs_of`).

- `learn_artist_discography` refreshes after `DISCOGRAPHY_KEPT_FOR_SECONDS` (at most `FURTHER_PAGES_AT_MOST`
  further pages); `learn_artist_songs` reads up to `GROUPS_READ_AT_MOST` unheld groups a call, so a front end
  loops until 0. Reads make no request; offline or metered, nothing is sent.
- **A release is held** by a song of its group, a song of its pressing, an album of that title or, for a single,
  a song of that title.
- **Sleeves** (`unheld_covers`): `learn_artist_covers` asks up to `COVERS_ASKED_AT_MOST`; a miss waits
  `COVERS_ASKED_AGAIN_AFTER`, an answer never blanks one held, and a failed ask writes nothing.

## New releases

`new_releases.rs` is the phones' half of `library.md`'s *New releases*, using the library's `new_since`,
`is_new` and `released_on`.

- **A held artist is an id a visible song carries**, never Various Artists.
- **`look_for_new_releases` asks at most `ARTISTS_ASKED_AT_ONCE` a call**, MusicBrainz itself (never the layered
  reference, which would answer what was known), over the yielding client and gated. Offline, metered or
  unreachable end the call leaving the artist due; a refusal counts as asked. Each release is found once.
- **Reads make no request**; `new_releases_untold` with `tell_of_new_releases` tells each once.
- `want_new_release` wants the songs lacked and marks it offered; `dismiss_new_release` is for good.

## Re-compressing a song and the songs by size

`recompressing.rs` is the phones' half of `library.md`'s *Re-compressing a FLAC* and *Files by size*. Rust never
writes a document, so a copy is staged where the front end can take it.

- `largest_songs` pages by size. An unstamped document is measured each time, never stored, since writing
  `size` fires the triggers that forget its studies.
- `recompress_song` stages into `recompress-staging` (held under `writer::Held`). The front end writes it over
  the document and calls `song_recompressed`, which refuses a stage it did not hand out or a length that does
  not match, then re-indexes, keeping the row's id. `forget_recompress_stage` lets one go.

## Logging

`logging.rs` is the phones' `tracing` subscriber: `keep_log(logbook)` installs once at `WARN`, handing lines to
the front end's `Logbook` (no `liblog` binding, no unsafe). Android installs it before the player opens; iOS
installs none.

## The surface is the same on every target

- Every export exists on every target, so host-generated bindings match the device library; what only one uses
  is a no-op elsewhere.
- No exported name is a Swift or Kotlin keyword: UniFFI's backticks leak into the C header (hence
  `open_document`).
- `audio_extensions` is core's list, so no front end keeps its own.

## A song landed where a copy may stand

The boundary, not a front end, says where a copy of a waiting song may already be filed:
`sync_standing_folders` renders the folders from the file's tags through the phone's layout, every layout a
paired device files by (`Sync::layouts`) and the default; `sync_receive_standing` re-renders them and weighs only
documents in those folders or at the root (at most `FILED_COPIES_WEIGHED_AT_MOST`). A phone tells its layout as
a desktop does, so two phones look where the other files.

## A received file is always owned

Every file in `sync-received` is owned by a catalog row or held by the landing writing it (`sync/holding.rs`), so
an interrupted landing or a refused unlink leaves nothing untracked.

- **A landing holds its file from before the rename until the row commits** (`Held::resumed`), and removes the
  copy on any failure after the rename. Fold and new row are one `IMMEDIATE` transaction, so two landings of one
  file wait once.
- **Forgetting removes the file before the last row goes**: the row is replaced by one in `received_leftovers` in
  one transaction, unlinked, then the leftover deleted. A failed unlink keeps it for the sweep.
- **The sweep runs as sync starts**, removing a file no row names once `writer_of` says its writer is gone. Rows
  name the file, not the path, so an iOS container moving keeps them.
- **Keys were refolded once to the words of their names** (`refolded_key`, `sync.md`). A brand-new catalog is
  laid by one pass of `catalog_fresh.sql` where `FRESH_FOR_VERSION` equals the step count, held equivalent by a
  test.

## Granted documents

A document is a URI the front end resolves to a descriptor through the `Documents` callback. `GRANTED_SCHEMES`:
`content` (Android SAF, kept as is so saved locations resolve) and `resonate-folder` (iOS:
`resonate-folder://<root>/<percent-encoded path>`, a security-scoped bookmark or `local`).

- **The key is the URI after `scheme:` with its escaping kept exactly**, and `document_uri` spells it so. Never
  look a location up through `MediaLocation::to_uri`, which escapes `%` and `:` again and names no row.
- Anything else, a bare path or `file:` included, is `InvalidUri`, and so is a `resonate-folder` piece that
  decodes to `.`, `..` or holds `/` or NUL.
- **A vanished document is a confirmed absence, never a failed open alone.** A front end answers
  `document_not_found()` only where the open said so *and* the folder was listed without it; anything ambiguous
  is `document_refused()`. Only `NotFound` hides a song (`is_vanished`), and the sync `holds` rule is the same.
- `hide_unlisted_songs(prefixes, listed)` takes listed URIs to exist without opening them; both hide passes then
  fold rows naming one file, and indexing a URI whose file a row already opens takes that row.

## A day is the phone's zone's

`listening_detail` takes the phone's IANA zone by name beside its current offset (`Calendar::named`), so a winter
day read in summer still begins at winter midnight. The offset is only a fallback (`library.md`'s *A day is the
listener's* on which database).

## The listening test

`abx.rs` hands the phones core's ABX session (`eq.md`). `ListeningTest` holds the session and levelled arms and
never touches the engine; `MobilePlayer` sends arms and restores the equaliser. It compares equaliser arms or a
`TestedSetting` (`begin_setting_test`; `setting_test_by_default`).

## Lyrics

`lyrics.rs` hands a phone what the desktop pane reads, so neither phone keeps lyric arithmetic.

- `LyricSheet` is the sheet once; `lyric_frame` is asked at display rate (a lock, a lookup among `SHEETS_KEPT`,
  arithmetic), `reads` chosen exactly as the desktop's `follow_the_track`. `LyricWipe` offsets are UTF-16 units,
  how Swift and Kotlin index a string.
- **A sheet moved early or late is moved for its song** (`nudge_lyrics`, `LyricsAhead`), kept in the phone's
  `lyrics_ahead`, not synced.
- **Words typed bare are offered as the lyrics that sing them** (`SungOffer`); a bare word never ranks by
  lyrics.
- `kept_lyric_frame` answers only from a kept sheet, so a display tick may call it. Kept sheets are dropped
  least recently read first; a missing sheet is read again, a `Wordless` one is kept, a failed read is not.
- **A zone sings along on its own** (`singing.rs`, `audio.md`): the choice is kept in `zones.sing_along` and
  resent at open, and the snapshot gives `sing_along`, heard and a `SingAlongRefusal` the phone words itself.

## Saving lyrics beside a song or into its tags

`saving_lyrics.rs` is the desktop's *Lyrics beside the file* and `tag --lyrics`, from the kept words
(`NoLyricsKept` without), answered as `LyricsSaved`.

- **Into tags**: a retag carrying the kept text as `TagField::Lyrics`, one undo step.
- **Beside the song** is always `<stem>.lrc`, under the desktop's refusals (`lyrics.md`): iOS passes a path to
  `write_beside`; Android reaches only a Storage Access Framework tree through `SheetsBeside` (never a MediaStore
  song, whose sidecars the music permission cannot read). No callback is `LyricsCannotStandBeside`, never silent.

## MusicBrainz asked of another device

A phone asks a device holding MusicBrainz, keeps what it learns, and may keep a copy (`musicbrainz.md`).
`Asking::layered_by` and `MobilePlayer::lookups` wrap `Online` in `Layered`, and each `start` hands `Sync` a
`Consultable` over copy and kept answers, so a phone answers others and offers its copy onward.

## A copy of MusicBrainz fetched from a desktop

**A phone never builds the copy** (50 GB of room, a gigabyte of memory, an hour); it fetches the one a device
built (`sync/copied.rs`, `sync.md`).

- `SyncConfig.musicbrainz_copy` (default on) starts a keeper thread that, while transfers are allowed, asks
  nearby devices first, stating the export held. `judged_by` weighs the offer's header before a byte moves: not
  newer is `NotNewer`, not fitting (leaving under `ROOM_LEFT_AT_LEAST` past it) `NoRoom`, and the held copy
  stands.
- The copy is received to `.received` (resumable), opened as a `Mirror` before renaming; a file that is no copy
  is removed. Amendments are asked hourly (`AMENDMENTS_ASKED_EVERY`), counted from the last request made.
  Before fetching, `fs4` must leave room past `ROOM_A_COPY_TAKES` (12 GB).
- **A device arriving starts a look** (`when_a_device_arrives`), since the first look runs before any is online.
  `NoDeviceHoldsOne` is said only where an online device was asked and none offered; otherwise `Looking`.
  Unreached backs off from 30 s, a miss from 5 min to an hour.
- **Removing the copy is the listener's decision, kept** (`remove_musicbrainz_copy`): a mark ends the keeper, the
  receive under way is called off and waited for, then copy, amendments and parts go. It holds across restarts
  until the switch is turned off and on again; both phones save the switch off after removal. With sync off or
  offline no `sync_start` runs, so both phones call `sync_forget_musicbrainz_removal` while the switch is off.
- **Taken by default.** Lookups on the phone are quicker, work offline and spare MusicBrainz, and room and Wi-Fi
  checks guard it. The first switch stored `false` on every save, so the choice moved to
  `sync-musicbrainz-copy-chosen`, read as on when absent.
- A desktop may withhold its copy (`offer-musicbrainz-copy`), which a phone tells as no device holding one.

## Answers from other devices

`DocumentCatalog` takes answers (`takes_answers`) by the desktop's rules (`sync.md`), over the document catalog
(`sync/answers.rs`). A release is settled and written nowhere, since no strict landing could weigh it.

- **Words** land only on a document the recording is held strictly by, and never over words as rich. They are
  due a Lyricsfile retry like fetched ones, and the kept sheet is dropped.
- **A study is the file it measured.** The analysis pane writes through `keep_studied` too, and never replaces
  a print already kept. `documents.packets`/`frames` identify it (kept by the study pass and by
  landing, cleared by trigger when the file moves). A study lands on every visible document of that rate, frame
  count and digest, never over one of this judgement. A study is listed for sending once it has a kept identity
  and whole band levels.
- **Peaks and feel travel as answers of their own**, written on copies already studied under this judgement and
  never over whole ones; another layout, method or out-of-range figure is written nowhere.
- **A study kept unfelt is felt alone** (`feel_the_unfelt`) and stamped `measured_alone`, so a device told the
  study earlier is told once more (`sync.md`'s *A part measured alone is told again*).
- `SongFeel` is what phones show: whole BPM, key from core's catalog (a phone never spells a key), energy out
  of ten, absent where not heard.
- **A print and its recognition are asked of a device, not told** (`prints_wanted`, `print`, `take_print`): land
  only where null, the recognition weighed again against the copy's own name. A moved `size` or `modified`
  clears print and recognition by trigger. The pass skips a second decode
  once a print is kept.

## Playback behaviour

- `PlaybackPreferences` carries the desktop's Playback category. Each is sent only where it moved, and again to
  a zone opened later.
- `carry_queues_over` is kept in the catalog since the decision is made before preferences arrive; queues are
  saved even while it is off (handoff reads them).
- Phones give no kinship, so Smart shuffle acts as Random.
- `channel_fold`, balance, `swap_channels` and `invert_polarity` are preferences like crossfeed, neutral when
  missing or unknown, and kept in named setups.

## An A-B loop and the places kept in a song

- **The loop is the engine's, on the zone shown, in ms** (`looping.rs`): `set_loop_start`/`end` with no moment
  means where the zone is heard now (what phones send, since their drawn place is a poll old). `nudge_loop`,
  `clear_loop`, `Snapshot.looped`.
- **A bookmark is kept under its document's id** (`bookmarks.rs`), cascading with the song and following a
  file that takes its place. A served song has none; `jump_to_bookmark` seeks only while that document plays.
- **A bookmark travels as the desktop's does** (`sync.md`): it is listed only on a copy whose length agrees
  (`BOOKMARK_LENGTHS_AGREE_WITHIN`) and otherwise waits in the ledger.

## The equaliser

The room correction reads a SOFA set at the speaker pair the boundary holds (`room.rs`, `eq.md`). The curve,
bounds, drawn response, imports and stored form are `eq.md`'s *The phones* (`equaliser.rs`); every call the
page needs is on this boundary.

## Setups of an output

An output route keeps named setups (`eq.md`'s *Setups of one output*) in the catalog so both phones share one
model; naming rules are core's `Setups` (`output_setups.rs`). A curve or name that will not read skips the setup;
an unknown word reads its default, and older setups read neutral channels, balance, swap and polarity.
`worn_output_setup` lays the chosen one over the standard, `keep_in_output_setup` keeps changes in it, and
`standard_beside_a_setup` keeps the setup's values out of the standard store. A switch is `configure_playback`,
so only what moved is sent.

## Output

`output/mod.rs` picks a backend per target behind `output::player` and one `Routing`.

- **Android**: Oboe, opened in whichever of three ways the plan's spec is offered by (`android.md`'s *The
  route's formats*). The vocabulary is `output/formats.rs` (all targets), and `oboe_offers.rs`, `oboe_state.rs`
  and `oboe_frames.rs` compile on the host so their tests run there.
- **The stream is kept across a rebind** (`oboe_reshape.rs`): only where the spec, device and `Way` are those it
  was opened with; else refused and reopened.
- **iOS**: RemoteIO at the session's hardware rate, Float32 stereo; the engine resamples. The unit is
  `resonate_apple::Unit` and the fill `resonate_coreaudio::Rendering`, shared with macOS; the sequence, callback
  shell and buffer reading are there and tested against a fake `Toolbox`. `remote_io.rs` is `cfg(ios)`,
  `remote_io_state.rs` and `remote_io_stream.rs` host-tested.
- **The unit is kept across a rebind and a rate change** (`reformatted`: stop, uninitialize, set format,
  initialize). A refused reformat hands the source back and the engine reopens. Not proved on a device.
- Swift reports rate and latency through `output_route_changed`; a moved rate announces `Reformatted` and
  `FollowTheFormats`, and `rebind` sends `SetSink(None)` (media-services reset). A refused start or stop is a
  `StreamEvent::Refused` with the `OSStatus`.
- The fill writes straight into the system buffer and zeroes a short fill; drain waits the latency (at least
  20 ms) after the ring empties; `close` returns once the unit is disposed, and an open waits at most
  `UNIT_WITHIN`, so a stall is a timed-out open, not a blocked engine.
- **Elsewhere** (host tests): PipeWire. On both phones `output::beside` wraps the backend in
  `resonate_upnp::Beside` with one `Network` and `Casting` (`upnp.md`, `cast.md`).

## The signal path

**What reaches the output is one record, `Snapshot.signal_path`** (`signal_path.rs`), so both phones draw the
same facts and it moves with the watch: source (`None` until the digest names the engine's row), stages in chain
order, fold channel count, balance, mode and route.

- **The mode is the engine's unless the system mixes**: an Oboe `Mixed` stream is `Mixed` whatever the plan did.
- **A renderer names itself** (its friendly name); a phone device is described by the phone
  (`describe_output_devices`), and a changed description tells the watch once. The record carries no words.

## Zones

**The boundary owns a `Zones`, never one player** (`zoning.rs`, `audio.md`). Every call addresses the zone
shown; settings, equaliser and room reach every zone. The snapshot names the zone and `zones_revision`, so a
front end reads a queue again when another is shown.

- `add_zone`, `rename_zone`, `remove_zone` (the first stays; a party seated on it is left first) and
  `hand_over_to`, which does not wait on the handover and shows the zone.
- **What holds the phone's session reaches every zone** (`sounding.rs`): `heard_elsewhere`, `any_zone_sounds`,
  `pause_sounding_zones`/`play_zones`, `stop_every_zone`, so a zone playing unseen keeps audio focus and the
  notification.
- **A later zone opens over a `Routing` of its own**, or `Zones::holder_of` would see one sink and one zone's
  bit-perfect stream would refuse all others. iOS has one route, so its zones play into one unit and only a
  renderer is another room (`BLOCKED.md`).
- **A device held bit-perfect by another zone is refused** (`holder_of` compares Android device ids, since each
  zone's sink is its own; `DeviceHeld`), as the desktop refuses it. iOS holds none.
- **A zone may play on a renderer or Cast receiver** (`upnp.md`, `cast.md`): every `SetSink` sends the zone's
  wanted sink, so picking a device never takes it off; only `select_zone_renderer(zone, None)` does. Manual
  addresses are kept by the host for both kinds.
- **A zone's queue is kept under its `ZoneId`** (`zones`, `zone_queue`, `zone_resume`); the first zone keeps
  `queue` and `resume`.
- One `resonate-watch` thread follows each zone's events, counting its listening and telling the front end,
  and ends when the zone's engine goes.
- A queue row passed over on restore moves the place and the play-next rows down with it.
- **A kept queue waits for its restore**: nothing is saved until the engine's revision passes the one the
  restore was sent over, so a save or shutdown never writes a fresh engine's empty queue.
- **Each zone is saved on its own, and a removed zone stays removed** (its `Keeping` lock is held across save
  and remove).
- A deleted song leaves every zone's queue; `documents_moved` relocates every zone, a following party's
  included.
- **A queue comes back as arranged** (`arranged.rs`): rows carry `loaded`, resume carries shuffle, play-next
  span and repeat.
- **Each zone keeps its own volume** (`zones.volume`, saved past `VOLUME_KEPT_WITHIN`) and **speed and pitch**
  (`pacing.rs`: 0.5 to 2, `SpeedOutOfRange`; `speed_steps` is core's). `Snapshot` says chosen and heard speed and
  why it is held (`SpeedHold`: party, listening test, stream); a held speed is kept.
- Another device drives every zone through `Zones::send` (`sync.md`'s *A phone is driven too*). A handover to
  another device continues the zone shown's queue; showing a zone with an empty queue withdraws the handoff.
- **Documents keep composer, label and catalogue number** (`INDEXING_REVISION` moved so files are reread), used
  by `composer:`, `label:`, `catalogue:` and organise.

## The catalog offered on the network

A phone offers its catalog as the desktop does (`offering.rs`, `upnp.md`'s *On the phones*): `Shelves` is the
`Catalog` over documents and search index, reading songs through the player's `Sources`. `shutdown` stops it.
Test harnesses announce to a loopback socket or not at all, so no host test reaches the network.

## TIDAL sign-in

`authorize_tidal` asks a device code and `finish_tidal_authorization` waits on the caller's thread. Attempts are
numbered before anything is asked, so a cancelled one never stores a code a later one waits on.

## Last.fm on a phone

`authorize_lastfm` answers the approval page, `finish_lastfm_authorization` waits, ending on cancel, offline or
lapse, and `cancel_lastfm_authorization` ends it (`online.md`).

## The listening history taken out, brought in and aged

`history.rs` fills the library's `KeptListens` over the document catalog, so the JSON-lines writer and reader,
paging and the history clients are the desktop's.

- **An export reads one snapshot on a read-only connection of its own**, so counting and playing continue.
- **Importing** resolves strictly; a held song lands as a counted `elsewhere` listen, once, never twice for a
  song resolving to another copy, and two songs in one second are both credited.
- The file is read a page at a time (never whole), checked in one pass and landed in another; a pipe is spooled
  under `writer::Held` to be rewound.
- **Ageing is `history-kept`** (`ageing.rs`): the phone calls `age_history` at open and on change, which freezes
  finished years first, then drops listens older than the span but not past the lowest `submissions` mark.
  A shorter span asks first.

## Jellyfin Quick Connect

`begin_`/`finish_`/`cancel_jellyfin_quick_connect` (`QuickConnectOff` where unavailable) follow TIDAL's shape.
`DownloadAccount` carries `token`, `user_id`, `device`; both phones seal them and drop the session when a
password is typed.

## An Apple Music account on a phone

- **The boundary owns the session, the phone keeps only that the account exists.** `apple_music.rs` keeps
  `apple-music/apple-music-session.json` (0600), the device state and the FairPlay certificate in the app's
  data folder. An Apple Music `DownloadAccount` carries blanks; `Downloads::planned` gives it the session's path,
  and with no session file it is passed over, so a phone restored from a backup shows signed out
  (`apple_music_signed_in`,
  `an_account_kept_by_the_phone_is_set_up_only_while_the_session_file_is_here`). iOS leaves the folder out of
  backups.
- **Attempts are numbered as TIDAL's are**: beginning, cancelling and signing out each raise the number, and a
  session is saved under the same lock only while its attempt is current
  (`an_attempt_cancelled_or_superseded_while_its_code_is_checked_lands_nothing`).
- **A refusal is an answer, not an error** (`AppleMusicSignIn::Refused` with an `AppleMusicRefusal`, its sentence and
  `code_stands`). A wrong code, a lost network or a busy server leaves the code standing; a locked account ends the
  attempt.
- **Signing in or out drops the service built over the old session** (`forget_service`), since the plan compares
  equal (the session's path never changes). The app calls `serve_from` again.

## Downloads keep what they received

`downloads.rs` writes a resumable offer into `download-partials/` (`partials.rs`) before copying to the
descriptor; a later job resumes it with `Range` (`android.md`'s *A download that breaks off resumes*).
`Held::resumed` locks a partial without emptying it.

## Metered connections on the phones

The same two gates as the desktop over one `Metering`: `report_connection` (`Unknown` is not metered),
`configure_enrich_on_metered` (default off; a held copy of MusicBrainz still answers) and
`configure_download_on_metered` (default on), with `downloads_wait_on_the_meter()`. A download holds before
searching and before each chunk, and leaves the partial. Playing in place is not a download. Android reports
`NET_CAPABILITY_NOT_METERED` networks as unmetered and iOS expensive or constrained paths as metered; an older
`stall-downloads-on-metered` is read inverted until changed.

## Reading document rows

`catalog::read` takes a `documents` row by position, in `V1`'s column order; later steps only append, so `d.*`
stays readable. A query's own extra columns are read by name.

## Catalog steps

Steps 1 to 23 are listed with their reasons in `android.md`. A released step is pinned by hash in
`catalog_released_tests.rs`. From 24, by number (`V1` is step 1):

- Step 24 (`PLAYLISTS_REMEMBER_THEIR_LINK`), step 25 (`PROFILES_ARE_FOLLOWED_WHOLE`), step 26
  (`ALBUMS_KEEP_THE_SONGS_OF_THEIR_RELEASE`), step 27 (`LISTENS_ARE_READ_BY_WHEN_THEY_BEGAN`).
- Step 28 (`A_PLAYLIST_MAY_BE_SHARED_WITH_OTHER_PEOPLE`), step 29 (`ARTISTS_KEEP_THEIR_DISCOGRAPHY`), step 30
  (`UNHELD_RELEASES_KEEP_THEIR_SLEEVE`), step 31 (`DOCUMENTS_ARE_FOUND_BY_THEIR_ISRC`).
- Step 32 (`A_YEAR_OVER_IS_KEPT_AS_IT_WAS_HEARD`), step 33
  (`QUEUES_KEEP_THEIR_SHUFFLE_LIST_ORDER_AND_ROWS_PLAYED_NEXT`), step 34
  (`A_SONG_PLAYS_THE_VERSION_CHOSEN_FOR_IT`), step 35 (`RENDERERS_KEEP_WHAT_THEY_PLAYED`), step 36
  (`QUEUES_MAY_BE_LEFT_BEHIND_AT_OPENING`), step 37 (`FETCHED_COVERS_ARE_ASKED_FOR_A_LARGER_ONE`).
- Step 38 (`LOSSY_SONGS_WAIT_TO_BE_REPLACED`), step 39 (`SONGS_DELETED_EVERYWHERE_ARE_TOLD_AND_TAKEN`), step 40
  (`LYRICS_KEEP_HOW_FAR_AHEAD_THEY_RUN`), step 41 (`A_VERSION_IS_KEPT_BESIDE_ITS_SONG`), step 42
  (`EXPLORE_SEARCHES_ARE_KEPT`).
- Step 43 (`A_RECEIVED_FILE_IS_FORGOTTEN_ONLY_ONCE_REMOVED`), step 44
  (`RECORDINGS_ARE_KEYED_BY_THE_WORDS_OF_THEIR_NAMES`), step 45 (`PEAKS_MEASURED_IN_PLAYING_ARE_KEPT`), step 46
  (`STUDIES_KEEP_THE_FEEL_OF_THE_MUSIC`), step 47 (`ZONES_KEEP_WHETHER_THEY_SING_ALONG`), step 48
  (`ZONES_KEEP_THEIR_SPEED`).
- Step 49 (`STUDIES_KEEP_WHEN_THEY_WERE_MEASURED_ALONE`), step 50 (`PLACES_IN_A_SONG_ARE_KEPT`), step 51
  (`HELD_ARTISTS_ARE_ASKED_WHAT_THEY_RELEASED`), step 52 (`EXPLORED_SONGS_NAME_EACH_ARTIST_APART`).
- Step 53 (`OUTPUTS_KEEP_NAMED_SETUPS`), step 54 (`OUTPUT_SETUPS_KEEP_THEIR_CHANNELS`), step 55
  (`QUEUES_KEEP_THEIR_REPEAT`), step 56 (`DOCUMENTS_KEEP_THEIR_COMPOSER_AND_LABEL`), step 57
  (`OUTPUT_SETUPS_KEEP_THEIR_BALANCE_SWAP_AND_POLARITY`), step 58 (`DOCUMENTS_KEEP_THEIR_CATALOGUE_NUMBER`).

## Checks

- `cargo nextest run -p resonate-mobile` runs on the host.
- **`search_parity.rs` holds the phones' in-memory search to the desktop's SQL** for every term of the grammar
  and every shape, including the feel's bounds, so a `Term` added to one and not the other fails.
- `every_word_the_phones_show_is_said_through_the_catalog` refuses a prose literal (`language.md`).
- Queue tests drive a real engine over a backend with no device (`harness.rs`, `Harness::sounding` for a queue
  that plays; `over_the_catalog_in` and `launched_over` replay a start, `relaunch_tests.rs`). A restore is waited
  on `position_ms`, not `current` (a row still opening is named at 0).
- The search index answers two words over 20 000 songs within 30 ms (150 ms with debug assertions), held by a
  test.
- `the_ios_document_types_admit_what_a_scan_admits` holds `Info.plist` to `AUDIO_EXTENSIONS`.
- Target clippy: `android/check-native.py`; iOS `cargo clippy -p resonate-mobile --target aarch64-apple-ios` with
  `ios/build-native.py`'s environment. The layering job refuses PipeWire, GPUI, MPRIS, Discord and Oboe in the
  iOS tree.

## Services played in place

`served.rs` is the phones' half of `providers.md`'s *A Subsonic server played in place*, *A Jellyfin or Emby
server* and *Other services played in place*, never copied into the document catalog. The front end hands the
download accounts on and ready (`serve_from`; empty while offline).

- `Downloads::planned` runs the desktop's plan (`providers.md`'s *Writing one*) and `in_place_of` builds each
  service as a download would, handing rotated tokens and minted device ids back. The plan is compared, so an
  unchanged set builds nothing and one TIDAL session stands.
- **A service that stays keeps the names, marks and offers it gave**, so re-ranking the providers does not blank
  a queue; only one that left or changed loses them.
- One slot is read on each open by a `PlayedInPlace` per scheme, in every `Sources`.
- Calls take a scheme or a uri (`served_first_page`, `served_search`, `served_albums`, `served_songs`,
  `served_song_uris`, `served_cover`) and need online (`OnlineOff`), the service (`NoServedServer`) and a uri it
  names (`InvalidUri`). `load_served`, `play_served_next`, `add_served_to_queue` and `load_songs` (library and
  served mixed) queue them.
- **`queue_window` answers only the rows around the one playing**, so a long queue is cheap.
- **A row whose catalog row is gone stays listed** (`Track::gone`, id 0) so indexes hold; a saved row that does
  not read is skipped and the place moved. `jump_to_at` jumps and seeks in one call. `shutdown` waits up to 3 s
  for a zone's last holder so a new engine never runs beside an old one.
- **A served row is not a document, but is kept**: its `Track` (id 0) carries the names the browse gave, and
  `served_rows` saves uri, names and playing rate beside the queue. Handoff names catalog rows alone. A
  favourite, play count or playlist belongs to a library song (`docs/BLOCKED.md`).
- **A served song is a counted listen** (`listens.served`), counted in totals and days but not the top lists,
  scrobbling or sync, as on the desktop.
- **The service's mark is its star**: `ServedSong.favourite` is `Some` only where the service keeps one;
  `favour_served_song` writes through the service, then records it until that service's
  account changes. Nothing is rated into a
  file or synced.

## The order providers are asked in

`configure_provider_order` holds the schemes, first asked first: unknown ones are passed over, missing ones follow in
the built-in order, and YouTube Music is not listed, being recommendations alone. `Downloads::planned` sorts by it, so
downloads, services played in place and Explore share one order. `provider_order_moved` answers the order after a drag.

## A search asked of ranked sources

`beyond.rs` walks the library's `SearchWalk` for the phones. `configure_search_order` holds the sources (`musicbrainz` or a
scheme; MusicBrainz alone by default, and an empty order asks nobody).

- **`begin_search_beyond` answers a walk and who is asked first; each `step_search_beyond` asks one part** and answers
  the whole of what was found so far, its standing, who went unreached and who is asked next. The next source is
  asked only where the one before found nothing or was away. `None` is a walk ended or dropped.
- **A MusicBrainz row is the one `search_online` gives**; a service's are `ExploreSong`s, `ServedAlbum`s and
  `ServedArtist`s, so they play, download and open as Explore's do. A song of the library is marked `held`.
- A pasted song link is one MusicBrainz step.

## The radio on a phone

`radio.rs`: `served_radio` answers live, stations and shows apart and refuses where nobody answered;
`served_station` says whether a station is of songs, live or a show.

- **The boundary keeps a station going**, not the app: the zone's watch thread asks for more once under
  `SONGS_LEFT_BEFORE_MORE` rows are left and appends them at the queue's end, against the revision it read. It stops once
  the queue holds none of the station's songs, or a load replaces it. What plays next is the listener's own list, which
  outlives a load, so a station's songs never go there; one begun on its last song is asked for more first
  (`a_station_begun_on_its_last_song_is_asked_for_the_next_before_it_sounds`). A feed does not outlive the app.
- **A song is on the air where its own id is a station that goes on, and live where it also has no length**, worked
  out as it is asked and never stored. It is never kept (`Error::OnTheAir`).
- **A live row is not sought, has no length and is saved at 0 with no rate.** Pausing one ends the stream: the engine
  stands `Stopped`, `Snapshot.current` keeps the row, and play begins it again where the channel now is.

## Another version of a song

`versions.rs` is the phones' half of `ui.md`'s *Find another version* (matching is the library's). **A version
is never streamed and nothing is deleted**: a picked version is kept beside the song and played in its place.

- `version_searches` offers `Better`, `Clean`, `Explicit`; `find_versions` (blocking) offers held versions above
  the song's `Quality` or held as the rating, then, online, what services with download on offer.
- **A held version is a variant at once; a served one is downloaded first** (`choose_version`): it is wanted
  (`served_version_wanted`, carrying the service uri), the job streams that uri, and `variant_landed` keeps it
  beside the song and chooses it. A want whose song is gone is held and never downloaded.
- `variants_of` lists original then variants with the default; `choose_variant` sets it. **Every call queuing
  catalog ids plays a song as its version** (`as_chosen`); playlists keep the song.

## A song deleted from every device

**Rust never deletes a phone's file; it names songs and the front end removes them** (`deleting.rs`,
`sync/everywhere.rs`, over `sync.md`'s tombstone).

- `forget_songs_deleted_everywhere` forgets and records each recording with its time, which the sync reads and
  empties once its ledger holds them.
- Another device's deletion (while `takes_deletions`) marks visible documents added before the deletion and
  surely named by it (`surely_names`). A copy added by hand since (one with no `songs_received` row, so not a
  sync landing) answers the deletion for every device.
- **A row waits until its file is gone**: handed once a run, asked again after a restart if the file could not be
  removed. The ledger settles only once no copy waits; a newer word (re-added, asked back, or the switch off)
  withdraws it.

## Higher quality versions of a playlist

`replacing.rs` is the phones' half of *Find higher quality versions*: for each visible song of a playlist, the
best held copy above it, else for a lossy song the first lossless version a service offers. A lossless song with
nothing above it is left out; a lossy one with nothing found is listed. `keep_higher_versions` keeps held copies
as variants and wants served ones; nothing is deleted. A step 38 replacement still wants a lossless copy and
refuses a lossy delivery (`LossyForAReplacement`).

## Reaching a private server

`SyncConfig.stun` and `certificate` are the desktop's settings (`sync.md`). `sync_keep_certificate(pem)` stages,
checks with `check_trusted_certificate` and renames over the one kept, so a refused file leaves it;
`sync_forget_certificate` removes it. `sync_start` records the pair for sync, shared playlists and parties. A
certificate named but gone fails the start (`TrustedCertificate`).

## Hosted services on the phones

`configure_hosted_services` is the desktop's `hosted-services` (default on): off drops a Monochrome or hifi-api
account with a blank server, and an empty remainder is `NoProvider`.

## Stream and download on a phone

`configure_service_roles` is the desktop's `[backends]` (`providers.md`'s *Writing one*): a scheme not named
keeps both roles, playing takes effect at the next `serve_from`, and `service_backends` is all a settings screen
draws: every service the phones have in the order they are asked, `set_up` saying whether an account reaches it. Stream off: browsed and downloaded, songs `NotOffered`. Download off: plays, but a download, keep or
version from it is `NoProvider`.

## Shared playlists and parties

`together.rs` is the surface and `sync/shared.rs` the catalog's half of the seam.

- `playlist_shares` keeps flagged lists out of `Catalog::playlists`; a followed one refuses `edit_playlist`
  (`PlaylistFollowed`). `shared.sqlite` lives beside the ledger, so sync must be on.
- `together_server` keeps the configured server whether sync runs or not, so a party reaches the listener's
  own server with sync off.
- A party follows the zone shown when it began, and `save_zone` leaves that zone's kept queue alone while
  following. A streamed song is a `party:` row through `PartyStreaming`, never saved or counted (`party.md`).
- The two-phones test runs `resonate-server` in-process (dev-dependencies, `dependencies.md`).

## Made for you

`mixes.rs` offers the desktop's suggested lists over the document catalog with `lists_to_offer` and
`worth_offering` (`library.md`'s *A suggestion is a named saved query*), weighing queries with
`Searching::measured`. The day is the phone's zone, the offer is kept under the index, day and studies it was
read from, and nothing is stored: a list opens as the saved search it is (`saved_search_page`).
`keep_search_as_playlist` keeps one that fills itself, once.

- The phones read artists as the index's groups, a year as the song's own `date` and genres from the songs' own
  tags, since they keep no enriched `artist_genres`.
- *In tune with*, *Calm* and *Lively* come from `felt_lately`, each with its own reason and glyph.

## Resonate Wrapped

`MobilePlayer::wrapped` fills `resonate_core::wrapped::YearReview` from the document catalog (`library.md`),
freezing a finished year the first time it is shown (`wrapped_years`), with the desktop's rules. The December
reminder (`year_to_remind_of`) reads years only when due; each phone keeps `wrapped-reminded` itself. A share
lookup propagates service failures rather than returning an empty share. A failed band measurement in an
opted-in recognition pass is marked `unstudied` until refresh, a new judgement or a changed file; an
out-of-reach document and cancellation leave no mark.

### Explore in mixes

`explore_playlists` builds Explore mixes with `explore_blueprints` and the `ExploreCache`, so provider artist
searches survive restarts for `EXPLORE_CACHE_DAYS`. `weave_mix_queue` and `mix_suggestions_into_queue` mix
streamed songs into local queues; `explore_download_for` hands back the download with its original catalog
namespace, so a replaced account cannot substitute another song under one ID. `explore_songs.artists` holds each
named artist a line; `ServedSong::artist` is the joined line, and an offer handed back carries it as one name.

**`configure_suggestion_algorithm` is `suggestion-algorithm`** (`library.md`'s *Whose algorithm picks*),
`Resonate` until told: TIDAL picks where an account or hosted hifi-api is served, YouTube Music through one
signed-out client, its picks found on the services that play (a phone plays nothing of YouTube Music's).
