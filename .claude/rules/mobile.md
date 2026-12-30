---
paths:
  - "crates/resonate-mobile/**"
  - "crates/resonate-bindgen/**"
  - "android/build-native.py"
  - "ios/build-native.py"
---

# The mobile boundary

`resonate-mobile` is the one native boundary both phone front ends sit on: UniFFI proc-macros
export `MobilePlayer` and its records, and `resonate-bindgen` writes Kotlin (`android.md`) and Swift
(`ios.md`) from the same library metadata. Behaviour that is the boundary's (document catalog, playlists, sync bridge, downloads, online
orchestration, enrichment) is described once in `android.md` and holds for iOS unchanged; this file
holds what is the crate's alone.

The phones have no vault and none is planned: the boundary never opens one, and a song stays the
listener's own file.

## Unsafe

`resonate-mobile` is one of the four exceptions to the workspace's unsafe prohibition, explicitly
approved for the native boundary (the others are `resonate-win32`, the Windows calls no safe crate
wraps, `windows.md`, `resonate-apple`, the Core Audio and AudioToolbox calls, and `resonate-linux`,
the file lease and glibc's heap threshold, `dependencies.md`).
UniFFI generates the FFI scaffolding; the handwritten unsafe operations are two. **An owned
descriptor**: the front end hands Rust a descriptor it opened (Android detaches
`ParcelFileDescriptor`, iOS calls `open(2)`), transferred once and closed by Rust's `File`; a
negative descriptor is refused by `documents::owned` itself, which returns `io::Result<File>` (`NotFound` for `document_not_found()`, `PermissionDenied` for any other negative), so no caller can forget the check (a document read through `Documents`, one replaced through `DocumentRewriting` and the deleting identity alike; `a_descriptor_below_zero_is_refused_by_the_transfer_itself`). The same transfer (`downloads::fresh_destination`) owns a newly
created download or received-song destination or a lyric sheet made beside a song (`make_beside`), never an existing music document. **The
`qsort_r` bionic lacks** (`bionic.rs`, Android alone): the pure-Rust zstd (`libzstd-rs-sys`) calls
glibc's `qsort_r` on every Unix for its dictionary builder, and bionic exports it only from API 36,
so the library would not link at the app's API 34. The crate defines it with glibc's argument
order, its order worked out by safe code over indices (`ordered`, so the comparator always reads the
records where they lie and a tie broken by address stays consistent) and the records laid in that
order afterwards (`laid_in`); where the system has its own, the loader binds that one
(`records_are_laid_in_the_order_their_comparison_gives_and_ties_keep_their_places`). **The iOS audio
unit is no longer here**: the AudioToolbox calls that create, configure and dispose a RemoteIO unit,
their sequencing, the render callback and its reading of the system's buffer list are
`resonate-apple`'s (`Unit`, shared with the macOS backend), reached through its safe API, so
`output/remote_io*.rs` holds no `unsafe`. Domain, codec, DSP, engine and all other crates remain under `forbid`. New errors
are typed and bounded as in `errors.md`.

## A panic is an error on the phones

The workspace's release profile aborts on a panic, which is right for the desktop binary and wrong
across the boundary: UniFFI's `catch_unwind` turns a panic in an exported call (a listener's
corrupt file, a catalog row nobody foresaw) into an error the app shows, but only if the library
unwinds. Both `ios/build-native.py` and `android/build-native.py` therefore build `resonate-mobile`
with `CARGO_PROFILE_RELEASE_PANIC=unwind`, so a release build and a debug build fail alike, and
with `CARGO_PROFILE_RELEASE_LTO=fat`, the phones' release library being one that ships. The
render callbacks abort on a panic, as an unwind may not cross them: `AURenderCallback`'s type is
`extern "C-unwind"`, so `remote_io_render::render` catches the panic itself and calls
`process::abort`.

**A callback that throws is answered for the front end, never unwound through Rust's threads.**
UniFFI panics where a callback returning no `Result` fails on the foreign side, and the callbacks
run on the decoder, scan, output, watch and logging threads where no exported call's `catch_unwind`
stands. Every call into one goes through `foreign::answered` (`Callback` names it for the warning),
which catches the unwind and answers in its place: `open_document` and `rewrite_document` as
`document_refused()`, `prefer_bit_perfect` as refused, `mix_freely`, `moved` and a `Logbook` line as
done (a failed `Logbook` writes no warning, which would call it again)
(`a_front_end_that_throws_opening_a_document_refuses_it_and_the_thread_goes_on`,
`a_mixer_that_throws_is_taken_as_refusing_and_the_output_thread_goes_on`,
`a_logbook_that_throws_loses_its_line_and_never_the_thread_that_wrote_it`). The Kotlin
implementations still catch their own failures (`BitPerfectMixer` around every call it makes,
`OpenedFiles.descriptor` answering a kept copy that will not open as refused), so the guard is the
last answer, not the first.

## An error is the sentence the app shows

`Error` is `flat_error`, so a front end sees its `Display` alone: a variant a listener can meet is
written as a capitalised sentence composed from its typed fields (`MusicProvider`'s `Display` names
the service, `DownloadOp`'s says what the download could not be), never a debug print of an op.
`downloads::failure_of` is the one reading of a provider's error into those variants, for a find, an
opening and the TIDAL sign-in alike.

**Every sentence comes out of the crate's catalog** (`words/en/*.ftl`, one area per subject:
`errors` for each variant and the op words its `Display` reads, `failure`, `measurement`,
`downloads`, `equaliser` for the presets' names and lines, `statistics`, `search`, `sync`,
`driving` for `sync_control_offered`, `versions` for *Find another version*): a variant's `#[error]` calls its `words::errors` function
with the typed fields as the variables, a count chooses its form by a Fluent selector, and a
figure whose precision matters (a frequency, a decibel) is passed formatted. A foreign error a
sentence carries (`{ $source }`) and the words another crate hands over (`LookupOp::asked_for`,
`SpotifySignInFailure`, `Reason::says`, a Wrapped
slide, a built-in target's label, a service's title) are that crate's own.

**The sentence is said in the phone's language** (`language.md`): `speak_languages(tags)`
(`language.rs`) takes the platform's preferred languages, settles on the first spoken here
(`resonate_words::negotiated`, English otherwise), makes it the process's and answers its tag, so
every sentence the boundary words afterwards (an error, a failure, a preset's name) is in it, and settles the region (`language.md`'s *The region*) from the first tag, so the counts and dates the boundary words (Wrapped, an error's figures) are grouped and ordered as the phone's own first choice reads them. It is
a free function, called before the player opens and whenever the phone's languages move.

**A measurement that will not fit says which file** (`measurement.rs`): `Error::Measurement { file,
source }` carries `MeasuredFile::{Measurement, Target}` and the boxed `resonate_eq::Error`, and
`failure::of_a_measurement` words each refusal (too large, no point, too few points, a span that
misses 500 Hz to 2 kHz, nothing to correct) as a sentence naming the file; a built-in target no one
is called is `UnknownTarget { name }`. `fit_measurement` takes the measurement's bytes and a
`MeasurementTarget` (a built-in's name or a document's bytes), is synchronous CPU work for the
caller to run off its main thread, and `measurement_offers()` hands over the built-ins and the byte
limit (`eq.md`'s *A measurement of your own*). Its result field is `imported`, not `import`, a Swift
keyword. **A live measurement is two calls and a rate**: `measurement_rate_for(output_rate)`,
`measurement_sweep(rate)` (a `MeasurementSweep` of `rate`, `samples` and `recorded_frames`) and
`fit_recorded_sweep(recorded, rate, calibration, target, name)`, which fit what a phone's microphone
heard of the sweep played beside the engine (`eq.md`). A recording that cannot be measured is
`Error::Sweep { source }`, the `resonate_dsp::Error` worded by `failure::of_a_sweep`, and a
calibration file that will not read is `Error::Measurement` naming `MeasuredFile::Calibration`.

## A failure is told by its cause

`failure.rs` reads `resonate_engine::Cause` (the desktop's reading of an engine error, with
`Cause::of_a_read` for a codec error) into the sentences the desktop's toast says, worded for songs:
`Snapshot.failure` is `would_not_play` (naming the song's title where the queue row and catalog still
know it) or `would_not_do` for a refused command, and `Error::Player` and `Error::Decode` display
`of_a_command` and `of_a_read`, so a missing file, an unsupported format, a damaged file and a refused
device read differently. `Error::Domain` displays `of_a_domain`, one sentence of the `domain` area (or
the `errors` ones the listening test and the band count already have) for each `resonate_core::Error`
with its typed figures, so a refused Wrapped year reads in the phone's language. `Error::Reference` displays `of_a_lookup` (what was asked, through
`LookupOp::asked_for`, and how it failed), and `StoreOp`, `SyncOp` and `ReceivedOp` implement `Display`,
so no variant prints an op with `{:?}`. The report text the phones show is `Finding::told` and
`Container`'s `Display`, never a debug print.

**A wait for a device is a state, not a failure.** `Event::Waiting` (the output went, the row is held
at its frame and plays on once a device is there) becomes `Snapshot.waiting`, the desktop's toast
sentence (`waits_for_a_device`: no speakers or headphones, or the device stopped playing, each
*playing on once one is there*). It stands in every snapshot, a pause included, until an output is
bound again or the transport stops (`waiting_is_over`), so a front end shows it while it is true and
takes it down when playback goes on
(`a_snapshot_says_there_is_no_device_to_play_through_until_the_transport_stops`).

**A snapshot carries the open stream's figures** (`OutputFigures::of`): `output_rate`, `underruns`
and `overs`, the samples the chain clamped at full scale (the desktop inspector's *clamped
samples*, `audio.md`), all 0 with no stream open
(`a_snapshot_carries_the_clamped_samples_of_the_open_stream_and_none_without_one`). Android's
*Audio output* page shows `overs` as a *Clamped samples* row only once it is above 0
(`clampedSamplesWords`); iOS's output page shows the same in *Current stream*, read from `PlayClock`.

`snapshot` consumes (it drains engine events and takes the failure), so a caller that
only needs the transport asks `transport`, which reads the engine's state and nothing else.

**The engine is hinted from the document catalog, as the desktop's is from the library**
(`hinted.rs`, installed by `launch.rs` through `Sources::hinted_by`): `Hinted::hints` reads a whole
document's study (by `document_uri`, a cut is never hinted) into the library's `StudiedHints`, its
true peak, its wall as the lowpass and its loudness as the track's measured gain, the album's
gain over every document of its `album_key` through `album_loudness_of` (none where one of them is
unstudied), so a studied song opens turned down where it would clip and is never decoded again for
its peak. A song nobody studied is measured by the engine as it plays and the peak is handed back
through `Hinting::measured`, kept in `measured_peaks` (step 45, `PEAKS_MEASURED_IN_PLAYING_ARE_KEPT`,
forgotten by the `documents_forget_the_peak_measured` trigger when `size` or `modified` moves), so
the next play opens hinted; a study's peak outranks it. Both run on the track-open and peak
threads, never the engine's, and wait for the catalog's lock at most
`THE_CATALOG_AWAITED_AT_MOST` (100 ms), opening unhinted (and so measured) past it
(`a_studied_song_is_hinted_with_its_peak_its_wall_and_the_gains_of_it_and_its_album`,
`an_album_holding_a_song_nobody_studied_gives_no_album_gain`,
`a_peak_measured_in_playing_is_kept_until_the_file_changes`,
`a_study_outranks_a_peak_measured_in_playing`).

## The engine's events are heard on a thread of the boundary's

**`watch_closely(closely)` tells the engine whether anyone is looking.** A free function, so it is
told before the player opens: it sets `Watched` (`resonate-engine`, `audio.md`'s run loop), whose
`Loosely` lets every zone's engine thread nap up to `LOOSE_TICK` between fills rather than
`PUBLISH_TICK`. iOS tells it from `Features.foreground` (`ios.md`), Android from `LibraryFeatures.foreground`
once the engine opens (`android.md`).

`watching.rs` keeps one thread per player (`resonate-watch`, holding a `Weak` so a dropped player
ends it, and ending when the engine's event channel closes), which owns two jobs a front end's poll
used to do. **It counts listening**: on each engine event (including `PlaybackChanged`, so a paused or
idle zone blocks with no timed wake until playback resumes) and every two seconds while playing
(`COUNTED_EVERY_WHILE_PLAYING`, safely inside `A_SEEK`), it reads the
state and queue under the player lock and hands them to `Listening::heard`; a failure to store a
listen is warned once until counting recovers. `snapshot` does not count, so no front end's poll
rate decides what a listen is. **It tells the front end**: `watch_player(PlayerWatch)` registers a
callback whose `moved()` is called, off every lock, when an event that changes what is shown arrives
(`TrackStarted`, `TrackFinished`, `QueueFinished`, `OutputChanged`, `Failed`, `Waiting`,
`CommandFailed`, however many arrive at once: one call), and once for each command another device
sends a zone that is carried out (`Telling`, the `Controlled` the phones hand to sync around
`Driven`, so a play, pause, seek, volume or queue edit from a driving device is seen with no held
poll; a refused one tells nothing), so a front end need not poll fast to see a song change the
engine already knows. The thread and `snapshot` both drain the events (whichever
reads one stores its failure or wait through `take_in`); a poll that finds none was just told
(`engine_events_that_change_what_is_shown_tell_the_watch_once_however_many_arrive`,
`an_underrun_alone_does_not_wake_the_watch`,
`a_command_another_device_carried_out_tells_the_watch_and_a_refused_one_does_not`). **A front end
may rest its own clock on the watch's**: `tell_while_playing(told)`, a free function (a process-wide
flag, off by default), makes every zone's watch also call `moved()` once each
`COUNTED_EVERY_WHILE_PLAYING` while that zone plays and once as it stops playing (`WatchPace`; a tell
an event already made counts as the period's), after the count, so a backgrounded phone wakes once
per period rather than once for the count and again for its own poll. iOS sets it while its scene is
in the background (`ios.md`) and Android while its Activity is out of sight (`android.md`), and the same call sets the engine's `Sight`, which deepens its ring
while the front end is away (`audio.md`'s run loop)
(`a_front_end_resting_its_own_clock_is_told_once_each_count_period_while_a_zone_plays`,
`a_zone_that_stops_playing_tells_once_and_then_rests`,
`a_front_end_keeping_its_own_clock_is_told_nothing_while_a_zone_plays_or_stops`). Listening is
counted exactly as without it.

**A song being opened is the song a snapshot names.** The engine opens every row off its thread and
publishes no `current` meanwhile (`audio.md`'s *Every track opens off the engine thread*), so a
poll landing in a skip read no song and the phones drew an empty player, then the next song with
nothing to animate from. Where the engine names no track while buffering or paused, `current` is the
queue row at `queue_position` (`row_being_opened`), at position 0 with the catalog's length, until
the opening lands (`a_row_still_opening_is_the_song_a_snapshot_names`). **A seek in that window is kept**:
wherever a song plays or opens (`holds_a_place_to_seek`), `seek` sends the time asked as
`Command::SeekToMoment`, never frames, and the engine turns it into frames by the rate the song opens
at, so a row whose rate the boundary does not know (a song played in place from a service, whose
`Track` carries a rate of 0) lands where it was asked
(`a_seek_in_a_row_still_opening_is_sent_and_one_with_nothing_to_play_is_not`,
`a_song_played_in_place_lands_where_a_jump_or_a_seek_while_it_opens_asks`). **A save in that window
keeps the rows and the row, and waits for the place** (`place_to_save`, `Reached::StillOpening`): the
queue's edits and the row being opened are written as any save writes them, and the moment is the one
the catalog already kept where its kept row names the same song (`save_rows_of` and `save_place_of`
compare the song, a document's id or a served song's uri, before they rewrite), else 0, since a place
of 0 would overwrite the seek the opening still owes (a resumed place, a jump's) and the moment kept
stays true until the row publishes its own
(`a_save_while_a_row_opens_keeps_its_row_and_waits_for_the_row_to_publish_its_place`,
`a_place_still_opening_keeps_the_moment_kept_for_its_song_and_another_song_starts_at_its_beginning`,
`a_queue_edited_while_its_song_opens_is_kept_through_a_shutdown_and_reopens_where_it_was_owed`).

**A paused load waits to land, and its refusal is still told by the snapshot.** `load` and
`load_served` without autoplay send `Command::Resume` through `command_landed` (`Player::settle`),
which waits for the engine to publish the queue and leaves a refusal an announced event, so the next
queue edit reads the revision the load made and never meets `QueueChanged`
(`a_queue_holding_served_songs_is_kept_with_their_names_and_resumed_from_their_uris`,
`a_failure_the_engine_reports_is_told_by_one_snapshot_and_by_no_other`). An autoplaying load is not waited for.

## The catalog does not hold the transport

Nothing the transport needs waits on the catalog's one connection. `snapshot` copies the engine's
events, state and queue under the player lock and reads the catalog after releasing it (and
`store_counting` takes the connection only with something to store), so a long catalog hold delays
the poll alone, never play, pause or seek (`a_snapshot_waiting_on_the_catalog_does_not_hold_up_the_transport`).
A steady tick takes no catalog lock at all: the playing row's `Track` is kept with the URI and the
catalog revision it was read at (`Catalog::kept_track_uri`), read again only when either moves
(`a_snapshot_keeps_the_playing_song_until_the_catalog_moves`). `save` copies the place and rows
under the player lock and turns URIs into ids after releasing it. A run of rows by URI or id
(`tracks_at`, `ids_held_at`, `tracks_by_id`: the queue read, a save, `load`, the resumption at open; a save passes over a row whose document the catalog no longer holds, the place moved past it, and keeps the queue whole again on the next tick) is
read `ROWS_READ_PER_HOLD` (256) to a hold, so a whole-library queue lets a snapshot or a favourite
in between (`rows_read_across_several_holds_keep_the_order_asked`).
The long holds themselves are short: the search index is read in pages of 2 000 rows with the lock
taken per page (stamped with the revision read before the first, so a write between pages makes the
next ask rebuild). **A walk of the library's pages is read from the index it began on**:
`filtered_page(filter, offset, limit, pinned)` answers a `TrackPage` (the songs and the revision of
the index they came from); a walk asks its first page with no pin and every later one with the
revision the first answered, and `Searching::walked` keeps up to `WALKS_PINNED_AT_MOST` (2) indexes a
walk asked within `A_WALK_PINS_ITS_INDEX_FOR` (10 s), so enrichment writing once a second rebuilds
the index once a walk, not once a page; a page whose pin was let go answers the current revision and
the walk starts again (`a_walk_of_pages_reads_every_page_from_the_index_it_began_on_while_the_catalog_moves`,
`a_walk_whose_index_is_no_longer_pinned_is_answered_from_the_catalog_as_it_stands`). A saved search's
pages are walked the same way (`saved_search_walk(search, offset, limit, pinned)` over
`Searching::saved_walked`, which sorts the matches from the pinned index and numbers each by its place
in them as `saved_search_page` does:
`a_walk_of_a_saved_searchs_pages_reads_every_page_from_the_index_it_began_on`,
`a_walk_of_a_saved_searchs_pages_whose_index_is_no_longer_pinned_starts_from_the_catalog_as_it_stands`).
Android's `pagedPinned` and iOS's `Paging.pinned` are those walks. A playlist file or a link's matches take the lock per song over the
`folded(name)`, `folded(title)` and `recording` indexes
(`a_playlist_import_looks_each_song_up_by_index_not_by_scanning_the_catalog`).

## A playlist kept in step with its link

`playlist_links.rs` is the phones' half of `library.md`'s *A playlist remembers the link it came
from*, over the document catalog. Step 24 (`PLAYLISTS_REMEMBER_THEIR_LINK`) made `playlist_links`
(`playlist` primary, the link as `PlaylistLink::page`, `kept`, `refreshed` in Unix seconds) with no
foreign key and the `playlists_born_again_hold_no_link` trigger, so an id SQLite hands out again
holds no stranger's link (an undone delete comes back without its link).
`import_linked_playlist(link, name, songs, kept_in_step)` matches each listed song by `local_match`
(per song, as a link's matches always were) and makes the playlist under a free name; kept in step
it is made even with nothing held, mirrors the playlist already kept from that link, and saves the
songs not held as wants (`save_wanted`, `ON CONFLICT DO NOTHING`, so a given-up want is never armed
again). `refresh_linked_playlist(id)` reads the link through `songs_of_a_playlist` (the reading
`open_online_link` shares): kept in step, the rows become the held songs in the service's order
through `edit_playlist` (one undo step, the revision stepped) and the unheld are wanted; imported
once, it only appends what the playlist lacks. `playlists_due_a_refresh` names the kept ones read
`KEPT_IN_STEP_EVERY` ago; `keep_playlist_in_step` and `forget_playlist_link` change or drop the
link; `MusicPlaylist.link` carries `PlaylistLinkInfo` (service, page, kept, refreshed) in the
listing (`a_playlist_kept_in_step_takes_the_services_songs_and_order_and_wants_what_is_not_held`,
`a_playlist_imported_once_only_gains_what_it_lacks_and_wants_nothing`,
`a_link_is_kept_in_step_due_once_its_hours_pass_and_forgotten_on_asking`).

**A Deezer profile is followed whole, as on the desktop** (`profile_links.rs`, `library.md`'s *A
Deezer profile is followed whole*). Step 25 (`PROFILES_ARE_FOLLOWED_WHOLE`) made `profile_links`
(`link` primary, the profile's `name` as Deezer last billed it, `refreshed` in Unix seconds) and `profile_pages` (the playlist pages it listed,
cascading with it). `follow_profile(link, kept_in_step)` asks `Reference::profile_linked`, reads each
playlist through `songs_of_a_playlist` and lands it through `import_linked_playlist` under its own
title: in step, a page known before with no playlist still kept from it is let go, a page gone from
the profile has its playlist's link forgotten, and the profile and its pages are kept; once, each
link is forgotten as it lands and the profile is followed no longer. A playlist nothing of which is
held is `unread` once (`NoLocalMatches`) and made kept in step.
`profiles_due_a_refresh`, `profiles_followed` (a `ProfileFollowed` of link, name and service, so a
phone names a profile, never shows its link) and `unfollow_profile` serve the timers and the list;
`profile_link_service` and `playlist_link_service` say which service a pasted text names, so neither
phone keeps a host list of its own
(`a_profile_followed_is_due_once_its_hours_pass_and_unfollowed_on_asking`,
`a_profile_link_names_its_service_and_anything_else_names_none`,
`a_playlist_link_names_its_service_and_any_other_text_names_none`).

## A Spotify account on a phone

`spotify.rs` holds what a phone adds to `online.md`'s *A Spotify account*. The front end keeps the
client ID and the refresh token in its own secret store (Android Keystore, iOS's keychain) and hands
them over at start (`configure_spotify`, either blank being no account), so `Services::online` carries
one `SpotifyAccount` over `KeptByThePhone`. A rotation is taken up at once and handed back through
`refreshed_spotify_token`, taken once, for the phone to write. `authorize_spotify(client_id)` binds
the same `SPOTIFY_REDIRECT` the desktop does (`spotify_redirect`, one address the app registers) and
answers the address to open; `finish_spotify_authorization` waits for the browser on the caller's
thread and `cancel_spotify_authorization` ends it. The boundary's listener answers in-process, so the
phone must stay running while the browser is up: Android has a browser in front and the process
alive, iOS an `ASWebAuthenticationSession` over the app (neither seen on a device, `docs/BLOCKED.md`).
`spotify_account_link` is what `follow_profile` takes (`profile_link_service` offers it to no search);
signed out it is `NotSignedInToSpotify`, a refused token `SpotifySignInLapsed`.
`sign_out_of_spotify` forgets the grant, the account's links and the following, keeping the rows.
**A song is held by its ISRC first**: step 31 (`DOCUMENTS_ARE_FOUND_BY_THEIR_ISRC`) indexes
`documents(isrc)`, and `local_match` takes a visible document of a song's code within 5 s of its length
before the name match, so a song tagged with a code is found whatever its name reads; a song neither
answers for stays wanted. A list read through an account takes `ACCOUNT_SONGS_READ_AT_MOST` (50 000), not
a pasted page's `PLAYLIST_SONGS_READ_AT_MOST`.

## The songs an album lacks

`album_songs.rs` is the phones' half of `ui.md`'s *Album rows = catalog rows merged with the release's
missing ones*, and a phone's catalog keeps nothing else of a release. Step 26
(`ALBUMS_KEEP_THE_SONGS_OF_THEIR_RELEASE`) made `release_songs` (`album_key`, `disc`, `position` primary,
beside what a `SearchSong` carries; no foreign key, since an album is no row of its own), written whole
whenever a release lands on an album: by the enrichment pass (`land_album_release`, in its transaction,
so a new album's list is there offline) and by `learn_album_songs(key)`, for an album matched before
this step: where the album names a release (`album_art.release`, else a song's tagged `release`), keeps
no song of it and online reaches, it asks `Reference::release` once and answers whether songs landed,
a refusal being `Error::Reference`. `album_songs_not_held(key)` reads the list, no network, and leaves
out what the album holds, by the desktop's passes each taking only what the earlier left and one file
answering for one song: recording, title at its place, title anywhere, place alone (a file with no disc
is on the first of a one-medium release), then `local_match`, so a song held under another album is not
offered again. `SearchSong` carries disc and position, so a row is a download as any online row is, and
`release_songs` (the export) and the list share `songs_of`
(`a_kept_release_lists_only_the_songs_the_album_does_not_hold_in_their_order`,
`a_song_is_held_by_its_recording_its_title_or_its_place`,
`one_file_answers_for_one_song_of_a_name_a_release_holds_twice`,
`a_song_landed_under_another_album_is_held_by_its_recording`,
`an_album_with_a_release_is_asked_once_and_one_without_is_never_asked`,
`a_catalog_of_before_albums_kept_their_songs_keeps_its_rows_and_owes_each_matched_album_a_read`). Both phones draw them (`ios.md`'s
*Collection header*, `android.md`'s *Collection pages*).

## The releases and songs an artist lacks

`artist_discography.rs` is the phones' half of `ui.md`'s *What an artist's discography holds that the
library does not is on the artist's page, greyed* and `library.md`'s *A discography is kept once the
profile lands*, over the document catalog, which kept no discography. Step 29
(`ARTISTS_KEEP_THEIR_DISCOGRAPHY`) made `artist_releases` (the artist's MusicBrainz id and the release
group, with its title, kind and first release date), `artist_discographies` (when an artist's was read),
`group_songs` (the songs of the pressing read for a release group, the shape of `release_songs`) and
`groups_read` (a group read, though it held nothing). An artist page is keyed by name, so the artist's id
is the one most of the songs under that folded name carry (`documents.artist_mbid`); a name with no id
asks and shows nothing. Everything reuses the desktop's rules: `worth_keeping` (Album, EP and Single with
no secondary type but Soundtrack) keeps a release group, `pressing_of` picks the pressing whose songs are
read, and a song is offered with the disc and position `songs_of` gives it, so a row is a download as
any online row is.

`learn_artist_discography(name)` asks `Reference::release_groups_of` (the first page and at most three
further, `FURTHER_PAGES_AT_MOST`) when none was kept within thirty days
(`DISCOGRAPHY_KEPT_FOR_SECONDS`) and answers whether releases were kept; `learn_artist_songs(name)` reads
the pressing (`releases_of_group`) of up to eight unheld groups not yet read (`GROUPS_READ_AT_MOST`)
and answers how many it read, so a front end asks again until it answers 0, reading its lists between
the batches and stopping when the page leaves; `learn_release_songs(group)` reads one group for the sheet
of a release. Each is `Ok(false)` or `Ok(0)` while online is off, and a metered connection's shut gate is
the client's own `Error::Metered` (`online.md`), so a lookup the listener's settings forbid is never sent.
The reads below make no request.

`artist_releases_not_held(name)` lists the kept release groups the library does not hold, Albums before
EPs before Singles and each newest first, with the songs of each still lacking (`ReleaseNotHeld`,
`songs_read` false until its pressing was read). **A release is held by** any of the artist's songs
carrying its group (`documents.release_group`, or the group of an album matched through `album_art`), a
song of its pressing the library holds (`documents.release`, which a download sets), an album of the
same folded title, or, for a single, a song of the same folded title. `artist_songs_not_held(name)` lists
the songs of those releases the library lacks, a song on two releases once (by recording, else by folded
title) and left out when the artist holds a song of its title or `local_match` finds it, and
`release_songs_not_held(artist, group)` the same for one release
(`a_release_the_albums_group_or_title_names_is_held_and_the_rest_are_listed_newest_first`,
`a_single_is_held_wherever_its_song_is_and_a_live_album_is_never_kept`,
`the_songs_of_an_unheld_release_are_read_once_and_listed_without_what_is_held`,
`a_song_on_two_releases_is_offered_once_and_a_release_with_no_pressing_is_read_empty`,
`a_song_downloaded_from_a_release_makes_the_release_held`,
`a_discography_is_asked_once_a_month_and_an_artist_without_an_id_is_never_asked`,
`a_discography_with_more_to_read_is_followed_a_few_pages_and_kept_whole`,
`a_catalog_of_before_discographies_were_kept_keeps_its_songs_and_gains_empty_tables`). Both phones draw
them (`ios.md`'s *Collection header*, `android.md`'s *Collection pages*).

**A release not held wears its sleeve** as on the desktop (`library.md`'s *Sleeves of those releases*).
Step 30 (`UNHELD_RELEASES_KEEP_THEIR_SLEEVE`) made `unheld_covers` (`release_group`, `cover`, `asked` in
Unix seconds), the desktop's table. `learn_artist_covers(name)` asks, for up to eight
(`COVERS_ASKED_AT_MOST`) of the artist's unheld releases with no sleeve held and none asked within
`COVERS_ASKED_AGAIN_AFTER`, `Reference::cover` for the pressing its songs were read off
(`group_songs.release`), else `Reference::group_cover`, and answers how many it asked, so a front end
asks again until it answers 0 after the songs are read; it is `Ok(0)` while online is off and the
client's own `Error::Metered` stops it as it stops every lookup. A miss is kept as an ask with no
bytes (the next try waits the month), an answer never blanks a sleeve held, and a failed or refused ask
writes nothing. `ReleaseNotHeld.covered` says a sleeve is held and `unheld_release_cover(group)` reads
its bytes (only what `ImageFormat::sniff` knows), no network
(`a_release_not_held_is_asked_for_its_sleeve_by_the_pressing_read_else_by_its_group`,
`a_sleeve_is_kept_and_not_asked_again_and_a_miss_waits_a_month`,
`a_failed_ask_for_a_sleeve_is_not_remembered_and_a_later_miss_never_blanks_one_held`,
`a_release_that_becomes_held_is_no_longer_asked_for_and_an_artist_without_an_id_is_never_asked`,
`a_catalog_of_before_unheld_sleeves_were_kept_keeps_its_discography_and_gains_an_empty_table`).

## New releases

`new_releases.rs` is the phones' half of `library.md`'s *New releases*, over the document catalog,
weighing what is new by the library's own `new_since`, `is_new` and `released_on`, never a copy of
them. The step `HELD_ARTISTS_ARE_ASKED_WHAT_THEY_RELEASED` made `new_releases_asked` (an artist's
MusicBrainz id and when it was last asked, in Unix seconds) and `new_releases` (the release group,
the artist's id and the name it was found under, title, kind, first release date, `found`, and the
`told`, `offered` and `dismissed` stamps), with no foreign key, since an artist is no row of its own
here (`a_catalog_from_before_new_releases_were_looked_for_keeps_its_songs_and_asks_each_artist_afresh`).

- **A held artist is an id a visible song carries** (`documents.artist_mbid`), never Various Artists
  (`VARIOUS_ARTISTS`), due where never asked or asked at least `NEW_RELEASES_ASKED_AGAIN_AFTER` ago,
  never asked first, then the longest waiting; its name is its profile's, else the one most of its
  songs carry, so the release opens the artist page that name keys
  (`an_artist_of_no_song_held_or_various_artists_is_never_asked`,
  `an_artist_is_asked_again_only_a_day_later_and_then_from_a_month_before_it_was_last_asked`).
- **`look_for_new_releases` asks at most `ARTISTS_ASKED_AT_ONCE` (8) artists a call** and answers
  `NewReleasesLooked` (`asked`, `found`, and `stopped`, an `EnrichmentStop`: `None` while artists
  are still due, so a front end calls again, `Finished` once none is). It asks MusicBrainz itself,
  never the layered reference (a kept answer would answer with what was known before), over the
  shared client's yielding twin, gated like every lookup: online off answers `Offline` asking
  nothing; offline, metered and unreachable end the call with the artist left due; a refusal counts
  the artist as asked, and a call whose every artist was refused (or `RefusedInARow`) ends `Refused`
  (`a_look_offline_or_metered_ends_at_once_and_leaves_the_artist_due`,
  `a_refusal_counts_the_artist_as_asked_and_a_look_refused_whole_ends`,
  `more_artists_than_one_look_asks_leave_the_look_to_go_on`). A release group is found once, never
  where a visible song or a matched album (`album_art`) carries it, and after the artists the call
  asks the Cover Art Archive for the sleeves of up to eight found releases with none held and none
  asked within `COVERS_ASKED_AGAIN_AFTER`, kept in `unheld_covers` as an artist page's are
  (`a_new_release_is_asked_for_its_sleeve_once`).
- **The reads make no request.** `new_releases` lists what stands (not told away, wanted, dismissed
  or held since: `a_release_found_and_then_held_leaves_the_shelf`), newest first, at most
  `NEW_RELEASES_LISTED_AT_MOST`, each a `NewReleaseFound` (group, artist, title, kind, `released`
  worded as the desktop's cell words it, the day in the phone's language and region or the year
  alone, and `covered`, its sleeve read by `unheld_release_cover`); `new_releases_untold` is what
  no notice has named, and `tell_of_new_releases(groups)` marks those told, so each is told once
  (`a_held_artists_new_release_is_found_listed_newest_first_and_told_once`).
- **`want_new_release(group)` wants it as a phone wants an album**: the group's pressing is read
  where it was not (`learned_group`, refused with `OnlineOff` while offline), the songs the library
  lacks (`release_songs_not_held`) are saved as wants and the release is marked offered, answering
  how many were saved; `dismiss_new_release(group)` takes it off for good
  (`wanting_a_new_release_wants_the_songs_not_held_and_dismissing_one_takes_it_off_for_good`,
  `a_release_unread_is_not_wanted_while_offline`). Both phones draw them on Home and look now and
  then (`android.md`'s *New releases*, `ios.md`'s *New releases*).

## Re-compressing a song and the songs by size

`recompressing.rs` is the phones' half of `library.md`'s *Re-compressing a FLAC* and *Files by
size*; Rust never writes a document, so a copy is staged where the front end can take it.

- **`largest_songs(after, limit)`** answers `SizedSong`s (the `Track` and its bytes) of every
  visible document, largest first, ties by id, paged from the last one's `SizedSongAfter`
  (`bytes`, `id`). A document whose row holds no size (one indexed with no stamp: an open-with, a
  download, a landing) is measured through the provider (`measured`) on each ask and never
  stored, since writing `documents.size` would fire the triggers that forget a song's studies
  when its stamp moves
  (`the_largest_songs_are_listed_first_a_page_at_a_time_measured_where_unstamped`).
- **`recompress_song(id, ceiling)`** (blocking, for the caller's worker) re-compresses the song
  through `resonate_library::recompress_into` into a stage of the player folder's
  `recompress-staging` (`<pid>-<n>.flac`, held under `writer::Held` from creation until the stage
  is taken or forgotten; a stage whose writer is gone is swept as the next one is made). It answers
  `RecompressStaged::Staged { stage_path, before, after }` or `KeptOriginal { reason, said }`, the
  reason a `RecompressKept` and `said` the `recompress` area's sentence; `RecompressCeiling` is
  `Kept`, `Studio`, `High` and `Cd`. The front end writes the stage over the document (Android a
  `"wt"` descriptor, iOS a coordinated replace) and then calls **`song_recompressed(id, stage_path,
  modified_ms)`**, which refuses a stage it did not hand out (`UnknownRecompressStage`) and a
  document whose length is not the stage's (`RecompressNotWritten`, the stage kept for another
  try), then lets the stage go and indexes the document again under the new stamp, so the row
  keeps its id and its studies are forgotten by the stamp's triggers.
  **`forget_recompress_stage(stage_path)`** lets a stage go unused
  (`a_song_recompressed_is_staged_written_over_its_document_and_indexed_anew`,
  `a_song_that_is_no_flac_is_kept_and_says_why_and_a_stage_forgotten_is_gone`). Both phones
  draw it as *Manage storage* (`android.md`, `ios.md`).

## Logging

`logging.rs` is the phones' `tracing` subscriber, safe code only: `keep_log(logbook)` installs once
per process (`false` when a subscriber already stands) a `fmt` subscriber at `WARN` whose writer
hands each finished line, with its `LogLevel`, to the front end's `Logbook` callback, so there is no
`liblog` binding and no unsafe. Android installs it before the player opens (`Logcat.install`, tag
`ResonateNative`, mapped to `Log.e`/`w`/`i`/`d`), so an engine, library or sync warning reaches
logcat; iOS installs none yet
(`a_warning_reaches_the_logbook_with_its_level_and_a_debug_line_does_not`).

## The surface is the same on every target

Every export exists on every target, so bindings generated from the host library match the device
library (`ios/build-native.py` falls back to the host build where library mode cannot read the iOS
archive). What only one platform uses is a no-op elsewhere: `select_output`/`output_device`,
`select_zone_output`'s device,
`set_follow_song_rate`, `output_offers_changed`, `output_stream` and `watch_output_mixer` act on
Android's Oboe routing (iOS asks its session for the song's rate in Swift, so its `Routing` follows
nothing and offers nothing); `output_route_changed(rate, latency_ms, rebind)` feeds iOS's route.
`audio_extensions` is core's `AUDIO_EXTENSIONS`, so a front end never keeps its own list. No
exported name is a Swift or Kotlin keyword: UniFFI backtick-escapes one in Swift and the backticks
leak into the generated C header, which then fails to compile (hence `Documents::open_document`).

## A song landed where a copy may stand

The boundary, not a front end, says where a copy of a waiting song may already be filed:
`sync_standing_folders(id, layout)` renders the folders from the waiting file's tags through the
phone's layout, every layout a paired device files by (`Sync::layouts`, the `Change::Layout` notes of
`sync.md`, newest first, read by `Layout::read_told`, one that does not read passed over) and `DEFAULT_LAYOUT`, and
`sync_receive_standing(id, layout, standing)` renders them again and weighs only documents from the root (named alike) or from those folders (named alike or of
the landing's extension, at most `FILED_COPIES_WEIGHED_AT_MOST`), whatever a front end hands it, so
each phone lists a few folders and never decides which. The folders, the bound and the tests are
`android.md`'s *Device sync*. **A phone tells its own layout as a desktop does**: the layout a
landing or `plan_organise` is handed, where it reads, is kept in `Syncing` (`files_by`) and answered
by `DocumentCatalog`'s `organise_layout`, so two phones look where the other files too; the platform
calls are unchanged. A copy a desktop filed under a layout of its own is found once that desktop's
note has arrived
(`a_song_whose_audio_a_desk_filed_under_its_own_layout_is_taken_as_that_file_once_the_layout_arrives`).

## A received file is always owned

Every file in the app-private `sync-received` folder is owned by a catalog row or held by the
landing writing it, so an interrupted landing or a refused unlink never leaves bytes nothing
tracks (`sync/holding.rs`).

- **A landing holds its file from before the rename until the row commits.** `landed_in_holding`
  takes `Held::resumed` on the staged file, renames it in under `{pid}-{nanoseconds}-{nth}.{ext}`,
  probes it, and only then decides: known by its file (`songs_received` noted, the copy removed),
  folded into a waiting song of the same file, or kept waiting. The fold and the new `received` row
  are one `IMMEDIATE` transaction that reads the waiting rows itself, so two landings of the same
  file at once wait once, the second's keys going into `received_also`, and a fold never targets a
  row a landing just forgot
  (`the_same_file_landed_at_once_under_many_spellings_waits_once_and_leaves_nothing_untracked`).
  Any failure after the rename, the alias write included, removes the copy before letting go of the
  hold (`a_failed_alias_write_after_the_rename_leaves_the_received_file_tracked_or_reclaimed`).
- **Forgetting removes the file before the last row goes.** Landing a waiting song and
  `sync_refuse_received` delete its `received` row and write the file's name into
  `received_leftovers` in one transaction (step 43, `A_RECEIVED_FILE_IS_FORGOTTEN_ONLY_ONCE_REMOVED`),
  then unlink (`NotFound` counting as done), and only then delete the leftover row
  (`holding::let_go`). A failed unlink keeps that row for the sweep and is not the caller's failure
  (`a_failed_unlink_keeps_a_row_the_next_sweep_removes_with_its_file`).
- **The keys a phone kept are refolded once to the words of their names** (step 44,
  `RECORDINGS_ARE_KEYED_BY_THE_WORDS_OF_THEIR_NAMES`, `sync.md`'s *A song's names key it by their
  words*): `Catalog::open` registers `refolded_key` beside `folded` before the steps run (and for a
  brand-new catalog at version 0 applies the single-pass `FRESH` (`catalog_fresh.sql`) when
  `FRESH_FOR_VERSION` equals `MIGRATIONS.len()`, verified equivalent by
  `the_fresh_schema_matches_v1_migrated_through_every_step`), and every
  `named:` key in `songs_received`, `received_also` and `songs_deleted` is refolded, one row kept
  where two now share a key (the later receipt, the later spelling folded into one waiting song, the
  latest deletion)
  (`keys_received_and_deleted_under_the_earlier_fold_are_refolded_and_one_song_keeps_one_row`). The
  in-memory `Index` a recording is resolved through keys its documents by the `title_words` of the
  artist and the album, as `named_key` does.
- **The sweep runs as the sync starts** (`holding::swept`, in `started`), in one `IMMEDIATE`
  transaction: each leftover's file is unlinked and its row dropped, and a file no `received` or
  leftover row names is removed once `writer_of` says its writer is gone (the pid in its name, or
  none for a name from before, which is two parts). A row names its file by the file's name in the
  holding folder, never the whole stored path, so a container the system moved (iOS) keeps its
  waiting songs, which `waiting_songs` resolves the same way (`holding::kept_at`;
  `a_catalog_of_before_leftovers_keeps_its_waiting_songs_and_its_orphans_are_swept`). A row
  whose file is gone stays waiting until the front end lands or refuses it.

## Granted documents

A document is a URI the front end resolves to a descriptor through the `Documents` callback.
`GRANTED_SCHEMES` lists the schemes a `GrantedFiles` provider is registered for, one `SourceId` each:
`content` (Android's SAF URIs, kept as they are so saved locations still resolve) and
`resonate-folder` (iOS: `resonate-folder://<root>/<percent-encoded relative path>`, the root a
security-scoped bookmark the app keeps, or `local` for its own Documents folder). The key is the URI
after `scheme:` with its escaping kept exactly, and `document_uri` is that spelling again: a queued
location is looked up in `documents` through it, never through `MediaLocation::to_uri`, which
escapes the key's `%` and `:` a second time and so names no row of an SAF URI or an iOS name with a
space (`song_of`, `unmeasured`:
`a_document_whose_uri_holds_an_escape_is_named_to_the_party_by_its_catalog_row`,
`a_document_whose_uri_holds_an_escape_is_measured_by_its_kept_peaks`). Anything else, a bare path or a `file:` URI
included, is `InvalidUri`, and so is a `resonate-folder` URI with a piece that, once percent-decoded, is `.` or `..` or holds a `/` or NUL (`a%2F..%2Fx`), the same refusal as the iOS app's `FolderURI.components(of:)`
(`a_folder_uri_climbing_out_of_its_root_by_any_spelling_is_refused`). A negative descriptor says why: `document_not_found()` reads as
`NotFound`, `document_refused()` as `PermissionDenied`, and **a vanished document is a confirmed
absence, never a failed open alone**: a front end answers `document_not_found()` only where the
open said no such document (Android's `FileNotFoundException` or `IllegalArgumentException`, iOS's
`ENOENT` in the POSIX domain, `FileRemoval.saysNoSuchFile`) and the folder that should hold it was
listed and does not, or a folder on the way was listed without the next one (for Android's
Downloads, a MediaStore query finds no row) (`DocumentPresence` on
both phones, `RowPresence.Absent`, `OpenFailure.NotFound`; `DocumentPresenceTest`,
`DocumentPresenceTests`). Everything ambiguous is `document_refused()`: a bookmark that no longer
resolves or a root no longer there, a revoked grant, a provider that answers no listing, a subfolder
that cannot be listed though its parent names it, a document its folder still lists, a document id
that does not name its folders (an opaque provider's), and any other error. `is_vanished` takes
only a `NotFound`, so `hide_missing_songs` hides, and drops from the queue, only a confirmed absence,
and a provider's or a bookmark's transient failure leaves the row and its queue rows as they were
(`only_a_document_that_is_not_found_reads_as_not_found`,
`a_file_the_provider_refuses_is_not_a_file_that_is_gone`), and the sync catalog's `holds` reads only a
`NotFound` as not held, the same rule (`android.md`'s *Device sync*). `hide_unlisted_songs(prefixes, listed)` is
the same pass given the URIs the front end saw listed: those are taken to exist and never opened
(`a_document_the_listing_shows_is_not_opened_and_the_rest_are`); `hide_missing_songs` is it with
none listed. Both then fold, in the catalog alone, the visible rows that open one file
(`fold_rows_naming_one_file`, `MissingSongs::folded`; `android.md`'s *Documents and catalog*), and
an index of a URI no row holds takes the row already opening its file rather than adding a second
(`spelled_as_held`), whatever spelling, root or provider made the two URIs.

## A day is the phone's zone's

`listening_detail` takes the phone's IANA zone by name beside its current offset, and cuts each day
at that zone's own midnight through `resonate_core::Calendar::named`, so a winter day read in summer
still begins at its winter midnight; the offset is only the fallback for a name no zone database
holds. iOS passes `TimeZone.current.identifier`; Android's `StatisticsScreen` passes
`TimeZone.getDefault()`'s id and its offset now, beside `statistics(days)` for the totals. Which database each target reads, and why the phones bundle one
behind the system's, is `library.md`'s *A day is the listener's*.

## The listening test

`abx.rs` hands the phones core's ABX session (`eq.md`'s *The listening test*): `ListeningTest` is a
UniFFI object holding the `Session`, the levelled `Arms` and the arm heard; `MobilePlayer` sends the
arms (`hear_in_listening_test`) and puts the preferences' equaliser back (`end_listening_test`), so
the object never touches the engine itself and a front end holds one per run. Refusals are
`Error::ListeningTest*` sentences; the core errors it cannot name pass as `Domain`. The object
compares either the equaliser's `Arms` or a setting (`Compared`): `begin_setting_test` takes a
`TestedSetting` to the engine's audition (`eq.md`), measuring restoration's levels on the caller's
thread, and the engine's refusals pass as `Error::Player`, worded by `failure::of_a_player`
(`NothingToAudition`, `ArmsAlike`, `LevelsUnmeasured` and `LevelsTooFarApart` each their sentence, the
rest by `Cause`). `TestStanding.levels` says how the arms were levelled (`TestLevels`), and
`setting_test_by_default(SettingKind, PlaybackPreferences)` is the `TestedSetting` a phone begins
from: A the preferences' restoration, or quality and phase, or the dither the phones play
(triangular under `Threshold`, `TestedDither::Shaped`), B the opposite (extend or off, low latency or very
high with the phase kept, no dither). Both phones draw the choice (`eq.md`'s *The phones*).

## Lyrics

`lyrics.rs` hands a phone what the desktop pane reads, so neither phone keeps lyric arithmetic of
its own. `LyricSheet` is the sheet once: `detail`, `two_voices`, `end` (the *END OF LYRICS* row,
`lines.len()`), `written_end`, and per row `blank`, `written` (written lines before it, the
falloff's ordinal) and `breathes` (`Lyrics::breathes_before`: room for the dots). `lyric_frame` is
asked at display rate, so it is a lock, a lookup among at most `SHEETS_KEPT` (16) and the
arithmetic: `line` (`line_at`) and `active` stay for Android; `voice_one`/`voice_two`
(`voices_in_play`); `read_at` (`waiting.next`, else `end` once `has_ended`, else `line_at`); `reads`
chosen exactly as `LyricsModel::follow_the_track` chooses (`Evenly` unsynced; `At` the latest lit
line, else the end, else, with no wait, `read_at`; else `Spent`); `waiting`; `ended`; and a
`LyricWipe` per lit line with words, `Sweep::wiped` turned from UTF-8 bytes into UTF-16 code units,
how Swift and Kotlin index a string (`a_wipe_counts_both_halves_of_a_surrogate_pair`).

**A sheet that runs early or late is moved for its song, as the desktop's pane moves one.**
`nudge_lyrics(id, LyricNudge)` steps `resonate-library`'s `LyricsAhead` (`Earlier`, `Later` by
`STEP_MS`, within `MOST_MS`; `AsWritten` back to none) and answers the sheet again. The phones keep
it in their own catalog, `lyrics_ahead` (the `LYRICS_KEEP_HOW_FAR_AHEAD_THEY_RUN` step: `track`
keyed to `documents(id)`, `ahead_ms`; no row is none), read and written in one hold of the
connection, not synced, as the desktop's `lyrics_ahead` is not. A kept sheet holds its move beside
it (`Held`), so `lyric_frame` and `kept_lyric_frame` read every line at `LyricsAhead::read` of the
position heard and stay a lookup; `LyricRow.heard_at_ms` (`LyricsAhead::back` of `at_ms`) is where
a line pressed seeks, and `LyricSheet.timing` (`LyricTiming`: `ahead_ms`, `moved`, `said` from the
crate's `lyrics.ftl`, signed as the desktop's reading is, minus for sooner) is what the control
shows. Android's `LyricTiming` under the lyrics screen and iOS's `LyricTimingControl` above the
attribution are minus, the reading (pressed to put the timing back, faint at none) and plus, shown
only for a timed sheet
(`a_sheet_moved_earlier_lights_its_lines_sooner_and_seeks_to_where_they_are_heard`,
`a_sheet_moved_later_is_kept_for_its_song_and_put_back_as_written`).

**Words typed bare are offered as the lyrics that sing them**, as the desktop's search offers them: `search_library` answers `LibrarySearch.sung`, a `SungOffer` (the `lyrics:"…"` query and how many songs it finds) where every clause is a lone word with no column or quote and some song's kept words hold them in that order (`Searching::sung_offer`, over the library's `Search::as_sung`), and no *did you mean* is offered beside it; a bare word still never ranks a song by its lyrics (`words_typed_bare_are_offered_as_the_lyrics_that_sing_them`). Android draws it as a chip among the search's hints and iOS as a chip of `SearchHints`, each searching the query when pressed.

`kept_lyric_frame` is the same frame answered only from a kept sheet (`None` where none is, unlit
for a `Wordless` song), never the catalog, so a front end may ask it inside a display tick
(`a_kept_frame_answers_only_from_a_sheet_already_held`).

The kept sheets are least recently *read* first out (`KeptSheets`; a frame reads, so the playing
sheet is never the one dropped: `a_sheet_read_lately_outlasts_the_sheets_remembered_after_it`). A
frame for a sheet not kept reads it from the catalog again rather than answering nothing; a song
the catalog holds no words for is kept `Wordless`, so its frames ask SQLite once, while
`cached_lyrics` (behind `lyrics` and the keeping calls) reads the catalog again past `Wordless`. A catalog read that
fails is not kept: the frame is unlit for that call and the next frame asks again
(`a_failed_reread_is_asked_again_by_the_next_frame`).

**A zone sings along on its own** (`singing.rs`, `audio.md`'s *A zone sings along*). `set_sing_along(on)`
sends `Command::SetSingAlong` to the zone shown and keeps the choice in the catalog's `zones` row
(the `ZONES_KEEP_WHETHER_THEY_SING_ALONG` step: `sing_along`, 0 or 1, none by default), upserting the
row as `keep_volume` does without touching its name, route or volume (`keep_sing_along`), so the first
zone, which has no row until something is given, gets one. `MobilePlayer::new` sends it again to each
zone that kept it once every kept zone is open (`restore_sing_along`, `zones_singing_along`), since
`OutputSettings::applied_to` carries none of it; a zone added later starts off. The snapshot publishes
the shown zone's `SingAlongState` as `sing_along` (what was chosen), `sing_along_heard` and
`sing_along_refused`, a `SingAlongRefusal` (`MonoSource`, `SurroundSource`, `OutputNotStereo`,
`ReachesTheDeviceUntouched`) the phone words from its own resources, as the desktop's pane words
`SingAlongRefused`; the boundary makes no sentence of it
(`a_zone_sings_along_on_its_own_and_the_choice_is_published_for_the_zone_shown`,
`a_zone_that_sang_along_sings_along_again_after_a_relaunch_and_one_that_did_not_does_not`,
`a_catalog_of_before_zones_kept_a_zone_sing_nothing_along`,
`every_reason_the_engine_gives_is_a_reason_the_phones_can_word`).

## Saving lyrics beside a song or into its tags

`saving_lyrics.rs` is the desktop's *Lyrics beside the file* and `tag --lyrics` at the boundary, both
answered from the words the catalog keeps for the song (`Error::NoLyricsKept` where none are) and
told as a `LyricsSaved` (`Written`, `AlreadySaid`, `SheetStands`, `SheetOutranked`) the front end
words itself.

- **Into the tags**: `save_lyrics_into_tags(song)` is a retag (`tagging.rs`) whose `Change` carries
  `lyrics` beside the `SongTags`: the kept text, trimmed, as `TagField::Lyrics` (so ID3's frames are
  `library.md`'s), through the same staged copy and read back as `edit_tags`, kept as one undo
  step, so `undo_tags` puts back what the file held, taking the frame out where there was none
  (`fetched_lyrics_go_into_the_songs_tags_read_back_and_one_undo_takes_them_out`).
- **Beside the song**, always as `<stem>.lrc` (the phones' scans read back only an `.lrc`), under
  the desktop's refusals (`lyrics.md`): a sheet named after the song beside it or in a lyric
  folder is `SheetStands` unless `LyricsStanding::Replaced`, a richer one beside is
  `SheetOutranked` even then. `save_lyrics_beside(song, standing)` takes a song with a path (iOS's
  `withPaths`) to `write_beside`, staged and renamed in its folder
  (`lyrics_saved_beside_a_file_read_back_as_its_sheet_and_leave_one_of_the_listeners_alone`);
  one with none goes through the `SheetsBeside` callback (`write_sheets_beside_with`):
  `sheets_beside` lists the `DocumentBeside`s of the song's folder and its lyric folders
  (`lyric_folders`, compared ignoring case), `None` where the folder lets none be made;
  `make_beside` creates a sibling and hands its descriptor (`MadeBeside`), `rewrite_beside` opens
  one standing for replacing, and `remove_beside` takes away a sheet whose write failed. An
  existing sheet is compared by reading it through the granted documents
  (`lyrics_saved_beside_a_granted_document_are_made_as_a_sibling_and_replaced_only_when_asked`,
  `a_sheet_in_a_lyrics_folder_or_a_richer_one_beside_a_document_is_never_hidden`). No callback, or
  one answering `None`, is `Error::LyricsCannotStandBeside`, never a silent nothing
  (`a_document_whose_folder_lets_no_sibling_be_made_is_refused_with_its_reason`).
- **Each phone offers only what can work there.** Android's `SheetsBesideTree` reaches a Storage
  Access Framework tree document alone (`SheetPlaces.reachable`; the parent through
  `findDocumentPath`, a sheet made as `application/octet-stream` so no provider appends an
  extension), never a MediaStore song, whose folder's sidecars the music permission cannot read;
  the lyrics screen's `SaveLyricsMenu` offers *Beside the song* and *Over a sheet already there*
  there, and *Into the song's tags* where `TagEditing.writable` holds (consent asked as a tag edit
  asks it). iOS's `SaveLyricsMenu` in the lyrics view's options offers beside where the song's folder
  is writable (`songDeletable`) and into the tags where `tagsWritable` holds; it passes the song's
  path for both, so iOS registers no `SheetsBeside`.

## MusicBrainz asked of another device

**A phone asks a device holding MusicBrainz, keeps what it learns, and may keep a copy fetched from
one** (`musicbrainz.md`):

- `Asking::layered_by` wraps the enrichment pass's `Online` in a `resonate_musicbrainz::Layered` with
  the kept answers (`kept.sqlite` under the sync folder's `musicbrainz/`, opened on first use), the
  copy held (`Layers::mirrored`, the `Mirrored` of `sync/copied.rs`, empty without one) and the
  online devices (`sync/consulted.rs`, `Consulting` over the running `Sync`). Every page and search
  asks the same layers through `MobilePlayer::lookups` (`musicbrainz.md`).
- Every `start` hands the `Sync` a `Consultable` over the copy and the kept answers
  (`ConsultedHere::of`), so a phone answers another device from what it holds, offers its copy
  onward as a desktop does, and the answers both kept travel when they meet.

## A copy of MusicBrainz fetched from a desktop

**A phone never builds the copy (some 50 GB of room, a gigabyte of memory and an hour); it fetches
the one a device built** (`sync/copied.rs`, over `sync.md`'s *A copy of MusicBrainz between
devices*). `SyncConfig.musicbrainz_copy` (default on) starts `Copied::keep`, a
`resonate-musicbrainz-copy` thread while sync runs: whenever transfers are allowed (unmetered, or
mobile data allowed) it asks the online devices, nearby first, for `ExportPart::Copy` stating the
export it holds, so a device holding the same dump answers `AlreadyHeld` and sends nothing. Each
ask carries an `ExportReceiving::judged_by` of its own (`Copied::judge`), which weighs the offer's
header before a byte moves: a copy whose dump is not `exported_after` the one held, or amendments of
the held dump at an earlier packet, are `ExportDeclined::NotNewer` and the next device is asked; an
offer whose remaining bytes (its size less the part already received) would leave less than
`ROOM_LEFT_AT_LEAST` free beside the copy kept is `ExportDeclined::NoRoom`. Either way the copy held
stands as it was (told `Held`, or `NoRoom` where none is held), so a copy is replaced only by a later
export that fits beside it (`an_earlier_export_offered_leaves_the_copy_held_as_it_was`,
`a_later_export_with_no_room_beside_the_copy_leaves_the_copy_held_as_it_was`,
`a_later_export_with_room_beside_the_copy_replaces_it`). A copy
received whole into `musicbrainz.sqlite.received` (resumed from a `.received-from` note across
calls and restarts) is opened as a `Mirror` before `received_copy` renames it over `MIRROR_FILE`,
removing the amendments of the dump before. The note goes once the file is whole, and a file that
is no copy is removed, so neither outlives a landing or a refusal
(`a_received_file_that_is_no_copy_goes_with_its_note_and_the_copy_held_stays`); a part is kept
only while it may be resumed. Then `ExportPart::Amendments` is asked (at once, and
every `AMENDMENTS_ASKED_EVERY`, an hour, counted from the last request actually made by `AmendmentTimer`, so a wake that
finds the copy unchanged inside the hour asks for none and neither restarts the hour nor rests longer than what is left of it:
`wakes_within_the_hour_that_ask_for_nothing_leave_the_next_due_tick_asking`,
`a_look_not_yet_due_for_amendments_asks_for_none_and_one_due_asks`), landing through `received_amendments`, which refuses a
file not of the copy's dump (`AmendmentsOfAnotherExport`). The `Mirrored` is swapped as each lands,
so lookups answer from it at once. Before a copy is fetched `room_in` (`fs4::available_space`) must
leave `ROOM_LEFT_AT_LEAST` (2 GB) past `ROOM_A_COPY_TAKES` (12 GB, the copy being about 10.6 GB at zstd
level 3, `musicbrainz.md`) less what is already received,
else `MusicbrainzCopyStanding::NoRoom`; the tests weigh it through `Copied::measures_room_by`, so
whether a copy is fetched never rests on the room left on the machine running them
(`a_phone_without_room_for_a_copy_asks_no_desk_for_one`).

**A device arriving is what starts a look, not a timer.** The keeper's first look runs as sync
starts, before any device is online, so `Sync::when_a_device_arrives` (`sync.md`) wakes it, as
`sync_network` does once the transfer gate has moved. A wake is kept (`Keeper::woken`) until the next
rest, so one that comes during a look is not lost, and it starts the waits over
(`a_desk_met_after_the_phone_found_none_is_asked_without_anything_else_waking_the_phone`,
`a_wake_that_comes_during_a_look_is_not_lost_to_the_rest_after_it`). `NoDeviceHoldsOne` is told only
where a device online was asked and none offered a copy the phone could take: with no device online, or
where an ask or a transfer failed (`Looked::Unreached`), the standing is `Looking`
(`a_desk_that_cannot_be_asked_is_not_told_as_holding_no_copy`). A failed one is asked again after
`UNREACHED_ASKED_AGAIN_AFTER` (30 s), doubling to `LOOKED_AT_AGAIN_AFTER` (5 minutes), and a miss after
those 5 minutes, doubling to `LOOKED_AT_AGAIN_AT_MOST` (an hour)
(`a_device_that_could_not_be_asked_is_asked_again_sooner_than_one_holding_no_copy`). `Receiving` is
told once an offer is taken, never while a device is only being asked. `sync_stop` and turning the
switch off end the keeper (a transfer under way stops at its next chunk, the part kept for the next ask).
`musicbrainz_copy()` answers a `MusicbrainzCopy` (the standing, the dump, its bytes, the packet its
amendments follow to and when, and while receiving the bytes so far and of how many);

**Removing the copy is the listener's decision, kept.** `remove_musicbrainz_copy()` (`Copied::remove`)
holds the keeper's `settling` lock, under which an ask begins and a received part lands, so neither
happens meanwhile. It marks the copy removed (`REMOVED_BY_THE_LISTENER`, a file beside the copy that
`Copied::under` reads back), which ends the keeper; calls the receive under way off
(`ExportReceiving::call_off`, which the transfer heeds at once, removing its own part and answering
`ExportFetched::CalledOff`) and waits up to `A_RECEIVE_CALLED_OFF_SETTLES_WITHIN` (10 s) for its
answer; and only then lets the `Mirrored` go and removes the copy, its amendments and any part
received (`removed_copy`, `MusicbrainzCopyNotRemoved`; a mark that could not be written is
`MusicbrainzCopyRemovalNotKept`). A part answered whole meanwhile is not landed. While removed,
`Copied::keep` keeps nothing and tells `Off` whatever `SyncConfig.musicbrainz_copy` says, across
restarts; a `sync_start` with `musicbrainz_copy` off forgets the removal (`Copied::forget_removal`), so
the switch turned off and on again asks for the copy once more; both phones save the switch off
after a removal (`SyncPairing.afterMusicbrainzCopyRemoved`, `SyncConfig.afterMusicbrainzCopyRemoved`), so
it reads off and turning it on is what fetches. Where sync is off or offline no `sync_start` runs,
so both phones' apply of the sync settings calls `sync_forget_musicbrainz_removal` beside
`sync_stop` while the switch is off (`SyncPairing.forgetsMusicbrainzRemoval`,
`SyncConfig.forgetsMusicbrainzRemoval`), and the switch turned on afterwards fetches whatever the sync state
(`a_copy_removed_while_received_calls_the_receive_off_and_is_fetched_again_only_once_turned_back_on`,
`a_removal_forgotten_with_sync_never_started_lets_the_copy_be_kept_again`,
`a_copy_turned_off_in_the_settings_forgets_that_it_was_removed`,
`a_phone_keeping_a_copy_fetches_it_from_a_desk_and_serves_lookups_from_it`).

**Taken by default.** A phone keeps a copy unless the listener turns it off, since lookups answered on
the phone are quicker, work without the internet and spare MusicBrainz's servers, and the room
check and the transfer gate already keep it from a phone without the room or off Wi-Fi. The first
switch was kept as `sync-musicbrainz-copy`, written on every save of the sync settings whatever was
touched, so a stored `false` cannot tell a listener who turned it off from one who saved anything
else while the default was off. The choice therefore moved to `sync-musicbrainz-copy-chosen`, read
as on where it is absent, and the old key is removed on the next save: a phone whose listener had
turned the copy off before this change takes it once, and turning it off again is kept. iOS's
`AccountStore.readSync` and Android's `StoredChoices.musicbrainzCopy` read it
(`aCopyOfMusicbrainzIsTakenWhereTheFirstSwitchSavedItsDefaultAndKeptOffOnceChosenOff`,
`aCopyOfMusicbrainzIsTakenUnlessChosenOffWhateverTheFirstSwitchSaved`). A desktop may withhold its
copy (`offer-musicbrainz-copy`, `musicbrainz.md`), which the phone tells as no device holding one.

## Answers from other devices

`DocumentCatalog` takes answers (`takes_answers` true) by the rules the desktop's `answers.rs`
keeps (`sync.md`), over the document catalog, in `sync/answers.rs`. A release (`Answer::Release`)
is settled and written nowhere, since the document catalog keeps no release a strict landing could
weigh; the ledger still passes it on in its snapshot.

- **Words.** `lyrics_to_share` lists every `lyrics` row with text of a visible document, in
  `(asked, track)` order (`at` is `asked` in nanoseconds, the `id` of `AnswerKind::id_of_row` the
  document's), timed or not by `is_synced`, travelling or not (the ledger's look leaves out what
  `Answer::travels` refuses); studies, their peaks and their feel are listed the same way at
  `coalesce(measured_alone, studied)`, so answers kept in one second are listed past a page
  (`answers_kept_in_one_second_are_listed_past_a_page_by_their_document_and_kind`). `take_lyrics` lands only on a document the recording is held strictly by (the in-memory
  `Indexed` resolves it, else `songs_received` does, through `resolved_in`, then the document's recording id is the recording's, or both lengths are
  known and within 2 s), parsed first, as a row with no Lyricsfile and origin `SHARED_LYRICS`, and
  never where the row keeps words as rich already (`LyricText::detail`). `SHARED_LYRICS` is due for
  the pass's Lyricsfile retry as `FETCHED_LYRICS` is. The kept sheet is dropped from `KeptSheets`
  (shared with the player as an `Arc`), so a pane never draws what landing replaced.
- **A study is the file it measured.** The catalog never knew a file by its packets, so
  `documents.packets` and `documents.frames` (the first-packets digest and frame count
  `probe_scanned` reads, the desktop's `tracks.packets` and `tracks.duration`) are kept by the
  study pass right after it studies (`Hearer::keep_identity`) and by landing, which probes a
  document only when its length (`documents_by_length`: rate and `duration_ms` within a
  millisecond) could be the study's and its identity is not yet kept; the identity goes with the
  file (`documents_forget_which_file_they_were` clears it when `size` or `modified` moves).
  `studies` gained `studied`, `studied_under` (`JUDGED_UNDER`) and the figures the catalog lacked
  (`cutoff_hz`, `cutoff_drop`, `lossy_guess`, `upsampled_from`, `declared_bits`,
  `loudness_range`, `mono_as_stereo`), all written by `keep_studied`, which the analysis pane
  calls too with the study it drew from, so opening the pane keeps a studied song's
  `studied_under`, findings, print and recognition and writes a song never studied one that is
  shared (`opening_the_analysis_pane_on_a_song_studied_before_keeps_its_study_print_and_recognition`,
  `opening_the_analysis_pane_on_a_song_never_studied_writes_a_study_that_is_shared`); a print
  already kept is never replaced by the pane's. `studies_to_share` lists a row
  judged under this build with whole band levels (the file-change trigger clears them) on a
  document with a kept identity; a study from before the migration is listed once its song is
  studied again. `take_study` lands on every visible document whose rate, frame count and
  packets digest are the study's, never over a row `studied_under` this build (a row with no
  `studied_under` is a study from before and stays too), over one of another judgement it replaces and
  clears its `agreement`. A verdict, lossy guess, judgement or band layout this build cannot
  name is settled and written nowhere. **The band peaks travel as an answer of their own**
  (step 16's `band_peaks`, whole at `BAND_PEAKS_BYTES` since step 17 cleared the one-moment
  layout, `sync.md`): `band_peaks_to_share` lists a row judged under this build with whole peaks on a document with a kept identity, the same `WholeFile` as the study, and
  `take_band_peaks` writes them on every visible copy of that file studied under this judgement
  whose peaks are not already whole, never over peaks held; a judgement or length this build cannot
  read is settled and written nowhere, and a copy not yet studied takes nothing (the study is
  listed first, so it lands first; a phone that missed it measures its own peaks alone). A study
  landed without peaks reads as unmeasured to `bands_to_measure` until they arrive or the pass
  measures them (`the_peaks_of_a_study_land_on_every_studied_copy_of_the_same_file_and_never_over_peaks_held`,
  `peaks_of_another_encode_judgement_or_layout_are_written_nowhere`,
  `the_peaks_a_phone_kept_are_listed_beside_its_study_with_the_file_it_measured`).
  **The tempo, key and energy travel as an answer of their own too** (`SharedFeel`, `sync.md`): step
  46 (`STUDIES_KEEP_THE_FEEL_OF_THE_MUSIC`) gave `studies` the desktop's `felt_under`, `tempo`,
  `musical_key` (0 to 23, held by a `CHECK`), `key_confidence` and `energy` (0 to 1), all cleared by
  the `documents_forget_how_they_felt` trigger when a document's `size` or `modified` moves, a study
  kept before it reading as never felt
  (`a_catalog_of_before_the_feel_keeps_its_studies_unfelt_and_takes_only_a_key_the_wheel_holds`).
  `keep_studied` writes the feel its study measured under `FELT_UNDER`, so the pass's study and the
  analysis pane's both keep it; `land_study` clears it where it replaces a study of another
  judgement. `feel_to_share` lists a row judged under this build and felt under this `FELT_UNDER` on
  a document with a kept identity, after its study and peaks, and `take_feel` writes it on every
  visible copy of that file studied under this judgement whose feel is not already this
  `FELT_UNDER`'s (`land_feel`), never over one; another method, a key no wheel holds or a figure out
  of range is settled and written nowhere, and a copy not yet studied takes nothing
  (`the_feel_of_a_study_lands_on_every_studied_copy_of_the_same_file_and_never_over_a_feel_held`,
  `a_feel_of_another_encode_another_method_or_a_figure_out_of_range_is_written_nowhere`,
  `the_feel_a_phone_measured_is_listed_beside_its_study_with_the_file_it_measured`). **A study kept
  unfelt is felt alone, as the desktop's `felt_now` does**: a study kept before the step, or felt
  under another `FELT_UNDER`, is measured by the pass's study thread (`feel_the_unfelt`, `android.md`'s
  *The pass studies and recognises beside it*) through `resonate_analysis::feel` and written by
  `keep_feel`, which leaves every other figure of the study and its `studied` stamp where they stood
  and stamps `measured_alone` (`keep_bands` does the same for bands measured alone, a whole study
  clearing it). The `STUDIES_KEEP_WHEN_THEY_WERE_MEASURED_ALONE` step added the column, every study
  carried forward with none
  (`a_catalog_of_before_studies_kept_when_they_were_measured_alone_stamps_a_feel_measured_later`), so
  a device told the study before is told the feel or the peaks measured alone once, and what is
  read again with them unchanged is not owed (`sync.md`'s *A part measured alone is told again*,
  `a_study_kept_unfelt_is_felt_alone_and_then_listed_beside_it_with_the_file_it_measured`,
  `a_feel_felt_alone_after_its_study_was_told_is_told_once_and_not_sent_back`,
  `peaks_measured_alone_after_their_study_was_told_are_told_once`).
  **What the phones show of it** is `SongFeel`, carried by the `Inspector` a song's details read
  (`Catalog::feel_kept`, nothing where the study was never felt) and by the `AnalysisReport` the
  analysis pane draws (the feel its study measured): the tempo as whole beats
  (`Tempo::whole_beats`), the key as `HeardKey` (its name said by core's catalog in the language
  spoken, so a phone never spells a key itself, its Camelot form and `Tonality::sure_percent`) and
  the energy as `Energy::on_a_scale_of_ten`, each absent where it was not heard
  (`the_details_say_the_feel_a_study_kept_and_nothing_where_none_was_felt`,
  `a_feel_heard_without_a_tempo_or_a_key_hands_the_phones_only_what_was_heard`,
  `the_analysis_pane_says_the_feel_it_measured_and_the_details_then_say_the_same`). The figures'
  words (*BPM*, *out of 10*, *sure*) are each phone's own (`android.md`, `ios.md`).
  (`a_study_lands_on_every_copy_that_is_the_same_file_and_on_no_other_encode`,
  `a_study_of_another_encode_another_length_or_another_rate_is_never_written`,
  `a_study_never_lands_over_one_at_this_judgement_but_replaces_one_of_another`,
  `words_land_only_on_a_song_held_strictly_and_never_over_as_rich_words`,
  `landed_studies_are_listed_for_sending_exactly_as_they_arrived_beside_kept_words`,
  `a_study_the_phone_kept_itself_is_listed_with_the_file_it_measured`).
- **A print and its recognition are kept beside the study and asked of a device, not told.** The
  catalog's step 15 (`STUDIES_KEEP_THEIR_PRINT_AND_WHAT_IT_WAS_HEARD_AS`) gave `studies` the
  desktop's `print`, `print_length`, `recognised` (nanoseconds) and `heard_as`, `heard_score`,
  `heard_title`, `heard_artist`, all cleared by the `documents_forget_what_was_printed` trigger when a
  document's `size` or `modified` moves. The pass's `keep_studied` keeps the print its study made, never replacing one already kept; `land_study`
  clears them where it replaces a study of another judgement. `recognised_through` (the pass and
  `recognise_track`) keeps the top match heard (`HeardAs::top_of`) and stamps `recognised` through
  `keep_recognition`; a study that made no print is `Unheard` with `recognised` left null, so a print
  landed later is still heard. The seam is the desktop's (`sync.md`), its shared halves
  `resonate-library`'s `KeptPrint::shared` and `weighed_again`: `prints_wanted` lists the
  `WholeFile`s (`documents.packets`, `frames`, `rate`) of visible documents studied under this
  `JUDGED_UNDER` whose `print` or `recognised` is null, one entry a file, the most lately studied
  first; `print` answers the print of such a copy, a recognised one first; `take_print` lands the
  print on each copy of that file studied under this judgement whose `print` is null, never over one,
  and the recognition on each whose `recognised` is null, weighed again against the copy's own name
  (`named_on_the_phone`). The service asks connected devices on the desktop's pacing. **The pass skips
  the second decode once a print is kept**: `Hearer::hear` recognises from `kept_print` without
  studying, and `tracks_to_hear` takes a row whose print is kept and recognition owed even where its
  own study left it `Unheard`
  (`a_print_and_its_recognition_from_another_device_land_on_every_copy_and_are_weighed_against_the_phones_own_names`,
  `a_print_and_recognition_the_phone_made_answer_another_device_lacking_them`,
  `a_print_alone_leaves_the_recognition_owed_and_one_that_heard_nothing_lands_as_unheard`,
  `a_print_kept_beside_a_study_is_forgotten_when_its_file_changes`,
  `a_print_landed_from_another_device_is_heard_without_decoding_the_song_again`).

## Playback behaviour

`PlaybackPreferences` carries the desktop's Playback category beside the sound settings:
`skip_repeats_the_queue`, `previous_restarts` and a `ShuffleStyle` with its three Smart switches go
to every zone as `SetSkipUnderRepeat`, `SetPreviousRestarts` and `SetSmartShuffle` where they moved
(`commands`), and a zone opened later is sent them as it opens (`zone_opened`, `behaviour`), since
`OutputSettings::applied_to` carries none of them. `carries_the_queue_over` is decided before the
front end's preferences arrive, so `configure_playback` keeps it in the catalog
(`carry_queues_over`, step 36's `queues_carried_over`) and `MobilePlayer::new` takes up the saved
queues of every zone only where `carries_queues_over` says so. The queues are still saved while it
is off (a handoff to another device reads them), as on the desktop. The phones give no kinship, so
Smart shuffles as Random until they do (`audio.md`'s *Shuffle orders by kin*).

**The channels asked of the output are a preference like crossfeed**: `PlaybackPreferences`'
`channel_fold` is the boundary's `ChannelFold` (`Source`, the default, `Stereo`, `Mono`), sent as
`SetChannelFold` where it moved (`audio.md`'s *Channel layout*;
`a_channel_fold_is_sent_where_it_moved_and_reads_as_the_files_own_channels_until_chosen`) and kept
in a named setup (*Setups of an output*). Each phone stores it as `channel-fold` beside `crossfeed`,
a missing or unknown value reading `Source`, and offers it on its output page.

**Left/right balance, channel swap and polarity inversion follow the same shape**:
`PlaybackPreferences`' `balance` (`i8` hundredths `-100..=100`, 0 by default, clamped with
`Balance::clamped`), `swap_channels` (`false` by default) and `invert_polarity` (the boundary's
`Polarity`: `Normal`, `InvertLeft`, `InvertRight`, `InvertBoth`, `Normal` by default) are sent as
`SetBalance`, `SetChannelSwap` and `SetPolarity` only where each moved
(`balance_swap_and_polarity_are_sent_where_they_moved_and_read_neutral_until_chosen`) and kept in a
named setup. Each phone stores them as `balance`, `swap-channels` and `invert-polarity` beside
`channel-fold`, a missing or unreadable value reading neutral.

## An A-B loop and the places kept in a song

**The loop is the engine's, on the zone shown, in milliseconds at the boundary** (`looping.rs`,
`audio.md`'s *An A-B loop*): `set_loop_start(at_ms)` and `set_loop_end(at_ms)` send `Command::Loop`
with `StartAt` or `EndAt`, a moment named turned into frames at the rate the playing song opened at
(`TrackState::source`, the clock `position_ms` is read by) and none naming the frame the zone is
heard at now (`TrackState::position`), which is what both phones send for *here*, since the place
they draw is a poll old; with no song open nothing is sent, as `seek` sends nothing. `nudge_loop(LoopSide, LoopNudge)` moves either end by `LOOP_NUDGED_BY` and
`clear_loop()` lets it go. The engine's arithmetic stands alone (`Loop::edited`): an end too near the
start or a nudge with no loop is refused through `Cause::LoopTooShort` or `Cause::NoLoop`, which
`Snapshot.failure` says as any refused command, and the loop ends with its row. `Snapshot.looped` is
a `LoopedPassage` (`start_ms`, `end_ms` once B is set, `LoopedPassage::of` the published
`TrackState::looped` read back at that rate), `None` while no loop is held
(`a_loop_set_on_the_zone_shown_is_published_by_its_ends_in_milliseconds`,
`a_loop_set_with_no_moment_named_is_set_where_the_zone_is_heard`,
`a_loop_is_nudged_a_step_at_either_end_and_cleared`,
`an_end_too_near_the_start_is_refused_by_a_sentence_and_the_loop_stays`,
`a_loop_ends_with_its_song`).

**A bookmark is a place in one document, kept under its id as the desktop's is under its row's**
(`bookmarks.rs`, `library.md`'s *Bookmarks*). The catalog step `PLACES_IN_A_SONG_ARE_KEPT` made
`bookmarks` (`id`, `track` referring to `documents(id)` `ON DELETE CASCADE`, `at_ms` from the song's
start, `name` NULL or not blank, `made`) and `bookmarks_by_track`, so a deleted song takes its
bookmarks with it and a document handed over to the file that takes its place (`handed_over`,
which moves every table `referring_tables` finds) brings them along
(`a_bookmark_goes_with_its_song_and_follows_it_to_the_file_that_takes_its_place`,
`a_catalog_from_before_places_were_kept_keeps_its_songs_and_gains_bookmarks_that_go_with_them`).
`add_bookmark(track, at_ms)` answers the `Bookmark` kept, unnamed, or `None` for a document the
catalog does not hold (a song played in place has none); `bookmark_here()` keeps one in the document
the zone shown plays, where it is heard now (`heard_in_a_document`), and answers `None` with no song
open or one played in place; `bookmarks_of(track)` lists them by place;
`rename_bookmark(id, name)` trims the name, a blank one clearing it back to the time alone, and
`forget_bookmark(id)` answer whether anything moved; `jump_to_bookmark(id)` seeks the zone shown to
the place only while that document is what it plays (the row being opened included) and answers
whether it did
(`a_place_kept_in_a_song_is_listed_in_order_named_renamed_cleared_and_forgotten`,
`a_bookmark_kept_here_is_kept_in_the_song_heard_at_the_place_it_is_heard`,
`a_bookmark_jumps_to_its_place_only_while_its_song_plays`). **A bookmark travels as the desktop's
does** (`sync.md`'s *A bookmark travels*): `bookmarks` is one of the tables sync reads
(`TABLES_SYNC_READS`), so keeping, naming or forgetting one moves the catalog's revision, and the
phones' half of the seam (`sync/bookmarks.rs`) lists each with its document's recording and
`duration_ms`, keeps one from another device on a document the recording resolves to (a visible
one before a withdrawn one) whose length agrees within `BOOKMARK_LENGTHS_AGREE_WITHIN`, and renames
or forgets only the bookmark of that `id` and `made`. One kept on a copy of another length is not
listed, so neither phone's sheet draws it, until a document as long arrives; it waits in the
ledger, so the catalog took no step for it
(`a_bookmark_from_the_desk_shows_on_a_song_as_long_and_waits_unseen_beside_one_that_is_not`,
`a_bookmark_kept_on_the_phone_is_told_with_its_songs_length_and_a_name_given_elsewhere_reaches_it`,
`a_bookmark_kept_on_one_phone_reaches_another_and_leaves_with_a_deleted_song_unforgotten`).

## The equaliser

The room correction reads a SOFA set at the speaker pair the boundary holds (`room.rs`:
`speaker_angle`, `speaker_elevation`, `head_yaw` and their setters, `speaker_limits()` for the
bounds; `eq.md`).

The phones' curve, its bounds, the drawn response, imports and stored form are `eq.md`'s *The
phones* (`equaliser.rs`); `playback.rs` sends it with the other sound preferences. Both phones draw it
as the one page `eq.md`'s *The phones* lays out (the graph with the chosen band's card docked under
it, corrections on pages of their own), every call that page needs already on this boundary
(`equaliser_limits`, `response_curve`, `parse_eq_profile`, `measurement_offers`, `fit_measurement`,
`fit_recorded_sweep`, `fitted_preamp`, AutoEq's search and profile, room correction and the listening
test).

## Setups of an output

An output route keeps named setups (`eq.md`'s *Setups of one output*) in the catalog, so both
phones share one model: Step 53 (`OUTPUTS_KEEP_NAMED_SETUPS`) made `output_setups` (a route's id,
the name, the curve as EqualizerAPO text and its name, ReplayGain's mode, quality, phase,
restoration and crossfeed spelt as words, and whether room correction is on) and
`output_setups_chosen` (a route's chosen setup, gone with it); Step 54
(`OUTPUT_SETUPS_KEEP_THEIR_CHANNELS`) added `channels`, the setup's `ChannelFold` spelt as the
desktop's `channels` key is (`source`, `stereo`, `mono`), a setup kept before it reading `source`
(`a_setup_kept_before_setups_held_their_channels_plays_the_files_own_and_keeps_the_rest`), and
Step 57 (`OUTPUT_SETUPS_KEEP_THEIR_BALANCE_SWAP_AND_POLARITY`) added `balance` (integer hundredths
`-100..=100`, default 0), `swap_channels` (`0` or `1`, default `0`) and `invert_polarity` (`none`,
`left`, `right`, `both`, default `none`), a setup kept before it reading neutral
(`a_setup_kept_before_setups_held_their_balance_swap_and_polarity_reads_neutral_and_keeps_the_rest`). A curve
or name that will not read passes the setup over and a word no build knows reads as its default
(`a_catalog_laid_before_setups_opens_with_its_data_and_none_kept`). `output_setups.rs` is the
boundary, every rule of a name being core's `Setups`: `output_setups(route)`,
`save_output_setup(route, name, room_correction)` (what plays now, chosen), `rename_output_setup`,
`forget_output_setup`, `choose_output_setup(route, name)` (`None` the standard settings),
`worn_output_setup(route, standard)` (the chosen setup laid over the standard preferences, and its
room, `None` where the standard plays), `keep_in_output_setup(route, preferences, room)` (a change
made while a setup is chosen kept in it, `true` where one was; a room of `None` leaves the setup's)
and `standard_beside_a_setup(changed, standard)` (what a phone writes to its own store then: the
change, but for the setup's values, which stay the standard's). A switch is `configure_playback`
with what `worn_output_setup` answers, so `PlaybackPreferences::commands` sends only what moved
(`a_second_setup_kept_for_a_route_is_worn_over_the_standard_and_its_switch_sends_what_moved`,
`two_setups_apart_only_in_their_channels_switch_by_that_one_command`,
`two_setups_apart_only_in_balance_swap_or_polarity_switch_by_only_those_commands`,
`a_setting_changed_while_a_setup_is_chosen_is_kept_in_it_and_the_standard_keeps_its_own`,
`a_setup_is_renamed_refused_a_clashing_name_and_forgotten`). Each phone follows its route through
it (`android.md`, `ios.md`): a phone with no setup kept plays its stored preferences as before.

## Output

`output/mod.rs` picks one backend per target behind `output::player` and one `Routing`:

- **Android**: Oboe, music-typed, opened in whichever of three ways the plan's spec is offered by
  (`android.md`'s *The route's formats*). The boundary's vocabulary is `output/formats.rs`, on every
  target: `OutputFormat` (rate, `OutputEncoding` `Pcm16`/`Pcm32`/`Float`, one or two channels),
  `OutputPath` (`Mixed`, `Exclusive`, `BitPerfect`), `OutputStream` (what opened and how) and the
  `OutputMixer` callback (`prefer_bit_perfect(device, format)`, `mix_freely(device)`). What decides
  is compiled on the host as well, so its tests run there: `output/oboe_offers.rs` (`Offers`: the
  shared mixer's `MIXED`, 48 kHz stereo float, always, and while following the song the route's
  bit-perfect formats and its probed exclusive one, each its own `SinkFormats` entry so no rate and
  word are crossed; `Way` for a spec), `output/oboe_state.rs` (`Routing`: the requested and actual
  device, the switch, the offers, the probe made once per chosen device and route, the mixer
  preference held and given back by the open that holds it, the stream told by a number so a late
  close never clears the next, and each open's `Claim`, abandoned by a wait that gave up so the
  late stream moves nothing) and `output/oboe_frames.rs` (the callback's fill, realtime). The output thread's waits and
  the bounded open are `output/waits.rs`. **The stream is kept across a rebind** (`audio.md`):
  `output/oboe_reshape.rs` holds `Order` (what the output thread is sent: a `StreamCommand`, or
  `Reshaped`, which calls off a drain standing from before), `Opened` (the spec, the effective `Way`
  after the open's fallbacks and the device asked, sent back with the open) and `reshaper`, which
  keeps the stream only where the request is `Opened`'s spec, `Routing::requested` is its device and
  `Routing::way_for` its `Way`, handing the callback the new source through `output/handover.rs`;
  anything else is refused (`AnotherFormat`, `AnotherTarget`, `AnotherPath`) and the engine reopens
  (`a_stream_asked_for_the_shape_it_holds_is_given_the_new_source_and_kept`,
  `a_device_chosen_since_the_stream_opened_is_refused_so_the_stream_opens_on_it`,
  `a_route_that_now_offers_the_song_its_own_way_is_refused_so_the_stream_opens_that_way`).
- **iOS**: RemoteIO at the session's hardware rate, interleaved Float32 stereo; the engine resamples
  into it. **The unit is `resonate_apple::Unit` and the fill `resonate_coreaudio::Rendering`, both
  shared with the macOS backend**; what is the phone's alone stays here and is compiled on the host
  too, so its tests run there. `resonate-apple` holds the sequence (`Sequenced<T: Toolbox>` over
  the AudioToolbox calls a unit takes: find the component, make an instance, set the format, set the
  callback, initialize, start, stop, uninitialize, dispose; every refused step an `Error::Refused`
  naming its `Op` and the `OsStatus`, a unit made taken down by `Drop` in the order stop,
  uninitialize, dispose and what the callback was handed freed exactly once however far the open
  got), the callback's `extern "C-unwind"` shell and its reading of the system's buffer list
  (`buffers::rendered`: the buffer filled up to the bytes it declares and no further, a null list, a
  buffer with no memory, one declaring no bytes, the list's size and alignment; `guarded` is the
  panic catch, taking what to do on a panic, `process::abort` in `render`), all tested on the host
  against a fake `Toolbox`. `resonate-coreaudio` holds `Rendering::fill` (a short fill zeroed, the
  `empty` flag set exactly when the source gave nothing, the stamp) and `Drain` (when a drain is
  over: the latency after the ring empties, never under 20 ms, restarted by a source that fills
  again). `output/remote_io_state.rs` holds `Routing` (the rate, latency and sink-change atomics and
  channels); `remote_io_stream.rs` holds `Hardware` (start, stop and `reformat(rate)`), `launch` (the
  format check, the open thread, the `UNIT_WITHIN`-bounded wait for the unit, the close that waits
  for disposal) and `serve` (the commands, a refused start or stop told as `StreamEvent::Refused`
  with the status, the drain, the moved latency), tested against a fake `Hardware`; `remote_io.rs`
  is `cfg(target_os = "ios")` and holds `IosAudio`, the `Hardware` over `resonate_apple::Unit`
  (`Component::RemoteIo`, no device, Float32 stereo at the route's rate) and the reading of a
  `resonate_apple::Error` into `Error::Backend` naming `Operation::Open` (a missing component
  `NotFound`). **The unit is kept across a rebind and a turn of the route's rate**: `reformat` is
  `Unit::reformatted` (stop, uninitialize, set the format, initialize, stopping at the
  first step the system refuses and returning its status), and `launch` gives the stream a
  `Reshaper` that sends the output thread `Order::Reshape { rate }` (the route's rate now), waits at
  most `UNIT_WITHIN` for its status and only then hands the source to the render callback through
  `handover.rs`, so a refused reformat hands the source back and the engine closes the stream and
  opens another; the thread calls off a drain standing from before, reformats only where the rate
  moved and then announces `FormatChanged` (and the pause the reformat made)
  (`a_stream_asked_for_the_shape_it_holds_takes_the_new_source_and_the_unit_is_left_alone`,
  `a_drain_asked_before_a_reshape_is_called_off_so_the_new_source_is_not_drained`,
  `a_stream_that_drained_is_reshaped_and_started_again_rather_than_reopened`,
  `a_rate_the_route_took_since_the_unit_opened_reformats_the_unit_and_says_so`,
  `a_reformat_the_system_refuses_hands_the_source_back_and_announces_nothing`; in `resonate-apple`,
  `a_unit_reformatted_is_stopped_uninitialised_set_and_initialised_again_at_the_new_rate`; a unit
  reformatted on a device is not proved, below). The shape is still the route's alone
  (`a_shape_other_than_the_routes_is_refused_before_the_unit_is_touched`).
  Their other tests (`a_step_refused_after_the_instance_took_the_unit_down_and_frees_the_render_once`,
  `a_refused_start_is_told_with_its_status_and_leaves_the_stream_failed`,
  `an_open_that_never_answers_times_out_and_the_late_unit_is_disposed_by_its_own_thread`,
  `closing_returns_only_once_the_unit_is_disposed`,
  `a_callback_that_panics_is_caught_and_answered_by_the_abort_alone`,
  `a_short_fill_zeroes_the_rest_and_leaves_the_flag_down`,
  `a_drain_waits_the_latency_after_the_ring_empties_and_then_settles_once`,
  `a_moved_rate_is_announced_once_and_an_unmoved_one_is_not`). Swift reports the rate and the output latency (`outputLatency + ioBufferDuration`)
  through `output_route_changed` (after asking the session for the playing song's rate, `ios.md`'s
  `NowPlaying`); a moved rate announces `SinkChange::Reformatted` and sends
  `Command::FollowTheFormats`, so the engine reopens at the new rate once the survey has read it
  (`audio.md`), and `rebind` sends `SetSink(None)` (a media-services reset).
  A refused `AudioOutputUnitStart` or stop is a `StreamEvent::Refused` carrying the `OSStatus`, so the
  engine's failure names the operation and the status (an inactive session, an interruption not yet
  ended). The output thread sleeps until a command or a moved latency (`Routing::route_changed`) wakes it, and polls every 10 ms only while draining. The render callback writes the source's bytes straight into the system's buffer and zeroes a short
  fill; the stream clock is the reported latency, and a fill is stamped at the buffer's
  `AudioTimeStamp::mHostTime` (where `HostTimeValid`, read in nanoseconds through the
  `mach_timebase_info` read as the unit opens, `HostClock`, against `mach_absolute_time` in the callback) plus that latency
  less the buffer's own frames (the `ioBufferDuration` the host time already counts; `realtime.md`).
  Drain waits that latency after the ring empties.
  `close` returns once the output thread has disposed the unit (waiting at most 3 s), so a rebind
  never opens the next unit beside a living one, and an open waits at most as long for the unit
  (`UNIT_WITHIN`): a media-services stall in `AudioComponentInstanceNew` is a timed-out open that
  the engine parks, not a blocked engine thread, and the late unit is disposed by its own thread.
- **Elsewhere** (host tests): PipeWire through `Player::with_sources`.

On both phones `output::beside` wraps the platform's backend in `resonate_upnp::Beside` over the one
`Network` and the one `Casting` a `MobilePlayer` holds (`rendering::Kinds`), so every zone's engine
also lists the renderers and Google Cast receivers found; the host build leaves PipeWire unwrapped
and its tests wrap their fake backends instead (`upnp.md`'s *On the phones*, `cast.md`'s *On the
phones*).

## The signal path

**What reaches the output is one record, `Snapshot.signal_path`** (`signal_path.rs`), so both
phones draw the same path from the same facts and it moves with the snapshot the watch already
tells: a song change (`TrackStarted`), a reopened or reshaped stream and a setting that adds or
drops a stage (`OutputChanged`, `audio.md`'s *The stages a plan runs are published with it*). A
`SignalPath` is the `SignalSource` (codec, lossless, rate, coded depth, channels, from the playing
row's `StreamDigest`, so it is `None` until the digest names the row the engine plays), the
`SignalStage`s the plan runs in the chain's order (`OutputStatus::stages`), `folded_through` (the
channel count a remix folded through, `Stages::folded_through`, `None` for a direct remix or none:
`a_stereo_song_folded_to_mono_for_a_stereo_route_names_the_fold_its_remix_passes_through`), `balance`
(the `SignalBalance` in force when `SignalStage::Balance` runs, `Stages::balance`, `None` when
neutral: `a_stereo_song_with_balance_swap_or_polarity_names_the_stage_and_what_is_in_force`), a `SignalMode` and the
`SignalRoute`: its `RouteKind` and name where known, the negotiated `SignalFormat` (rate, valid bits,
float, channels) and Android's `OutputPath` while an Oboe stream is open. **The mode is the engine's
unless the system mixes**: an Android stream opened `Mixed` is `SignalMode::Mixed` whatever the plan
did, since the mixer has the last word on the samples
(`a_system_mixer_between_the_stream_and_the_route_is_the_mode_whatever_the_plan_did`).

**A renderer names itself; a phone's device is described by the phone.** A sink named as a UPnP
renderer or a Cast receiver (`names_a_upnp_renderer`, `names_a_cast_receiver`) is the route,
`RouteKind::Renderer` or `CastReceiver`, named by its `SinkInfo` description (its friendly name).
Anything else is the phone's: `describe_output_devices` hands the boundary every output as an
`OutputDevice` (the Android device id, 0 on iOS, its kind, its name and whether the system chose it
for music), kept in `Services` (`Devices`), and a zone's route is the device its `Routing` opened on,
else the one it asked for, else the system's choice (`Devices::reached`); with none described the
kind and name are `None`. A description that differs from the last tells the watch once, so a USB DAC
plugged in or Bluetooth taken up is drawn with no poll waiting; the same list told again tells
nothing (`a_song_the_route_takes_as_it_is_reaches_it_bit_perfect_with_nothing_done_to_it`,
`a_song_resampled_for_the_route_with_the_equaliser_on_names_each_stage_in_the_chains_order`,
`a_route_described_anew_tells_the_watch_once_and_the_path_names_it`,
`the_device_a_zone_opened_on_names_its_route_before_the_one_the_system_would_choose`,
`a_zone_playing_on_a_renderer_names_it_as_the_route_and_the_phone_again_once_it_comes_back`). The
record carries no words: each platform says it from its own resources (`android.md`, `ios.md`).

## Zones

**The boundary owns a `Zones`, never one player** (`zoning.rs`, `audio.md`'s zones). `Playing` holds
the `Zones`, the zone shown (`shown`, the first until another is chosen) and a `Zoned` per zone: its
own output `Routing`, failure, waiting, `Keeping` (the place last saved and a restore still owed) and `Listening`, and the route string it was bound
for. Every call the phones made before addresses the zone shown (`Playing::player`, `send` through
`Zones::send`, so a setting, the equaliser and room correction reach every zone and a transport
command the shown one); the snapshot names it (`Snapshot.zone`) with `Zones::revision`
(`zones_revision`), so a front end reads a zone's queue again when another is shown, though its
revision may equal the last. `zones()` lists each zone as a `PlayerZone` (id, name, route, requested
device, shown, volume, transport and the title it plays), `show_zone`, `add_zone(name, device, route)` (a
blank name is *Zone N*), `rename_zone` (blank is `ZoneUnnamed`), `remove_zone` (the first is
`FirstZoneStays`; a listening party seated on it is left first, `party_left_on`, as the window's
`leave_a_party_seated_on` does, so no party drives a player `zones()` no longer lists and the next
zone added under the same id follows nothing; its listen is settled and its catalog rows go), `select_zone_output(zone, device,
route)` and `hand_over_to(zone)`, which hands the shown zone's song to another through
`Zones::hand_over` (`lockstep.rs`; the boundary does not wait on the handover thread) and shows that
zone. `select_output` and `output_device`/`output_stream` read the shown zone's `Routing`; follow-song-rate,
the route's bit-perfect offers, the mixer and iOS's route reports reach every zone's (`Outputs` keeps
the last of each for a zone opened later) and `FollowTheFormats` goes to the zones whose route moved. **What holds the phone's session reaches every zone** (`sounding.rs`): the snapshot names the
first zone other than the one shown that plays or loads, with its song and place
(`heard_elsewhere`, a `HeardElsewhere`), so a front end keeps audio focus and its playback
notification while any zone sounds; `any_zone_sounds` answers whether any zone plays or loads
from each zone's published state alone, draining no event and naming no song, for a front end that
asks only that (iOS before it gives up its session); `pause_sounding_zones` pauses each zone that sounds and answers
their ids, `play_zones` plays those again (a removed zone passed over) and `stop_every_zone` stops
every zone, whichever is shown (`a_zone_playing_unseen_is_heard_in_the_snapshot_of_the_zone_shown`,
`the_zones_that_sound_are_paused_whichever_is_shown_and_named_so_they_play_again`,
`a_zone_sounds_while_any_plays_unseen_and_none_once_every_zone_is_stopped`,
`every_zone_is_stopped_though_another_is_shown`).

**A zone opens over a `Routing` of its own** (`Opener`, the `Opens` the boundary hands `Zones`): the
first zone's sink is `OUTPUT`, a later one `Routing::serving(SinkId::new(zone))`, so the zones are
never one sink to `Zones::holder_of` (the phones' system mixes, and one zone's bit-perfect stream
refused every other zone a `SetSink`); its device is the id it was added or bound with (Oboe's
`setDeviceId`, 0 the system's choice), its engine the first zone's `OutputSettings::applied_to`, and
the room correction applied is sent to it once open. iOS has one route: every zone's RemoteIO unit
plays into it (`BLOCKED.md`), so a renderer is the only other room an iPhone's zone reaches.

**A zone may play on a network renderer** (`upnp.md`'s *On the phones*): `Zoned.renderer` is the one it
was bound to, and every `SetSink` the boundary sends (`select_output`, `select_zone_output`, the
`rebind` of `output_route_changed`) sends the zone's wanted sink (`Zoned::wanted_sink`: the
renderer's node, else none), so choosing an Android device or a route reset never takes a zone off
its renderer; `select_zone_renderer(zone, None)` does. The catalog's step 22
(`ZONES_KEEP_THEIR_RENDERER`) gave `zones` a `renderer` (the node) and `renderer_name`, kept by
`keep_zone`; a zone reopens wanting it (`Bound`, and `first_zones_sink` for the first) and
`MobilePlayer::new` searches where any kept zone names one. A renderer the search cannot hear is
added by the address of its description (`add_renderer_address`, `remove_renderer_address`,
`renderer_addresses`; `upnp.md`'s *On the phones*): the `Network` holds the addresses and reaches
them with no search, the host keeps the list (the zones sheet's *Add a renderer by address*) and adds
it again at start; *Find renderers* off only stops the search. **A Google Cast receiver is a renderer
to the boundary** (`cast.md`'s *On the phones*): `renderers()` lists both kinds (`NetworkRenderer.kind`),
`select_zone_renderer` takes either (a node answering as an alias of a listed receiver is kept as
its current name) and a receiver the search cannot hear is added by `add_receiver_address`,
`remove_receiver_address` and `receiver_addresses`, the host keeping that list apart
(`receiver-addresses`) beside the renderers' and adding it again at start. **What a renderer or
receiver plays is tried here and kept in the catalog** (`learnt.rs`: `learn_what_renderer_plays`,
`renderers_learnt`, `forget_what_renderer_plays`, step 35 `RENDERERS_KEEP_WHAT_THEY_PLAYED`;
`upnp.md`'s *On the phones*).

**A device another zone holds bit-perfect is refused, as the desktop refuses it** (`audio.md`'s
`Zones::holding`): each zone's sink being its own, `Zones::send` never sees two zones on one sink, so
the boundary compares the Android device ids. `Playing::holder_of(asking, device)` takes the zones
`Zones::holding` names (a zone whose settings prefer bit-perfect and whose output mode is
`BitPerfect` or `Repacked`) and finds one whose `Routing` requested `device`, or (for a device other
than 0, the system's choice) opened on it (`reaches`); `add_zone`, `select_zone_output`,
`select_output` and `hand_over_to` refuse it with `resonate_engine::Error::DeviceHeld { by }`
(`Cause::HeldByAnotherZone`'s sentence), a handover also where the holder is the zone handing over
and means to sound (`handover_clashes`, the engine's own rule). Two zones on a mixed device share it,
and a zone that turns bit-perfect after another chose the device is not undone, as on the desktop;
iOS holds no device per zone (one route) and refuses nothing (`OUTPUTS_ARE_HELD_PER_DEVICE`). The host's
`Routing` remembers the device selected so the rule is proved there
(`a_device_another_zone_holds_bit_perfect_is_refused_to_every_way_of_binding_a_zone_to_it`,
`a_device_is_reached_by_the_choice_made_or_the_one_the_system_gave`,
`a_handover_onto_a_held_device_is_refused_unless_the_holder_is_the_zone_handing_over_and_silent`).

**Each zone's queue is kept under its `ZoneId`**: the catalog's step 18
(`ZONES_KEEP_THEIR_OWN_QUEUES`) made `zones` (id, name, route), `zone_queue` and `zone_resume`
(keyed to `zones(id)` with `ON DELETE CASCADE`; `zone_queue.track` references `documents`, so
forgetting and handing over songs reach it as they reach `queue`). The first zone keeps `queue` and
`resume`, its `zones` row holding only a name, route or volume given;
`save_rows_of`, `save_place_of`, `resume_rows_of` and `place_among_rows` read either through `QueueKept`.
`save` saves every zone; `MobilePlayer::new` resumes the first zone, then opens each kept zone at the
system's device with its kept queue paused and at its kept volume (`restore_zones`); the front end
binds a kept route to the device it now names (`select_zone_output`). **A zone's kept queue waits for
its restore**: `resume_saved_in` sends `Command::Resume` unwaited, so it notes the queue revision it
was sent over (`restore_in`, `Keeping::restore_sent`) and `save_zone` writes nothing for that zone
until the engine's revision moves past it (`Keeping::waits_on_its_restore`); a save or a shutdown
before the engine takes the Resume up leaves the kept queue as it was, never the fresh engine's empty
one (`a_restore_still_on_its_way_leaves_every_saved_queue_as_it_was_through_a_save_and_a_shutdown`).
**Each zone is saved on its own and a removed zone stays removed**: `save_while` saves every zone
listed and answers the first failure after the rest are saved; a zone's `Keeping` lock is held across
its whole save (volume, rows, place), and `remove_zone` takes it across `Zones::remove` and
`forget_zone`, as `rename_zone` and `select_zone_output` do across their `keep_zone`, so no write in
flight lands after the zone's rows are forgotten; a zone gone or reopened under its id by the time
its save takes the lock is passed over (`Playing::still_holds`)
(`a_zone_removed_while_a_save_goes_round_stays_gone_on_disk_and_every_other_zone_is_saved`,
`a_save_holding_a_zone_finishes_before_its_removal_forgets_it`). A song gone or deleted leaves every zone's queue
(`drop_from_queue`, every run of its rows in one `Command::RemoveAll`, asked again where the queue moved meanwhile), and `documents_moved` sends `Command::Relocate` to every zone, a party's following one included (its seat follows the moved stamps, `party.md`), whatever its state (a row still opening included), then saves every zone but the following one (`android.md`). One
`resonate-watch` thread follows each zone's events, counting that zone's listening and telling the
watch (`watching::keep(player, zone)`; it ends when the zone's engine goes)
(`a_zone_added_keeps_a_queue_of_its_own_and_every_call_follows_the_zone_shown`,
`each_zones_queue_is_kept_under_its_id_and_goes_with_the_zone`,
`a_zone_renamed_keeps_its_new_name_and_a_blank_name_or_the_first_zones_removal_is_refused`,
`the_song_handed_to_another_zone_plays_there_and_leaves_the_zone_it_came_from`,
`a_route_serving_another_zone_announces_its_own_sink`).

**A queue comes back as it was arranged, as the desktop's `Resumption` does** (`arranged.rs`): the
catalog's step 33 (`QUEUES_KEEP_THEIR_SHUFFLE_LIST_ORDER_AND_ROWS_PLAYED_NEXT`) gave `queue`,
`zone_queue` and `served_rows` a `loaded` (the row's place in the list order, the engine's
`QueueRows::in_load_order`) and `resume` and `zone_resume` a `shuffle`, `next_first` and `next_last`
(the rows played next, as play positions). `save_zone` keeps the rows in play order with each one's
`loaded`, the shuffle and `Queued::next` as one `Arranged`, and saves them again where the queue's
revision, the shuffle or the repeat moved (`SavedPlace::arranged_as`); `resume_saved_in` reads it back
(`resume_rows_of`; a row read before the step lists in play order unshuffled through
`coalesce(loaded, position)`) and sends `Arranged::resumption`: the rows in list order, each
row's place in it as `order`, the shuffle and the rows played next. A row passed over on either
side (`Arranged::retained`) moves the place and the rows played next down with it, and a kept gap
(a forgotten song's row) is read as the rows that are left (`KeptPlace::next_among`)
(`a_shuffled_queue_comes_back_shuffled_with_its_list_order_and_the_rows_played_next`,
`a_catalog_of_before_queues_kept_their_order_resumes_them_in_play_order_unshuffled`,
`rows_played_next_follow_the_rows_left_when_a_kept_row_is_gone`). Step 55 (`QUEUES_KEEP_THEIR_REPEAT`)
gave `resume` and `zone_resume` a `repeat` (`RepeatMode::code`, off for a queue kept before it), kept
and taken up with the shuffle, so each zone reopens repeating as it was left
(`a_shuffled_repeating_zone_reopens_as_it_was_and_its_neighbour_neither_shuffled_nor_repeating`). The phones change nothing: the
snapshot's `shuffle`, `repeat`, `next_first` and `next_count` already follow the engine.

**Each document keeps its composer, label and catalogue number**: step 56
(`DOCUMENTS_KEEP_THEIR_COMPOSER_AND_LABEL`) gave `documents` `composer` and `label`, and step 58
(`DOCUMENTS_KEEP_THEIR_CATALOGUE_NUMBER`) gave it `catalog_number`, all three filled from the file's
tags (`TagSet::catalog_number` for the last) as it is read, with `INDEXING_REVISION` moved so every
file is read once again. `Catalog::credited` answers `composer` and `label` to `organise`, which
keeps them out of `Track`, and `search.rs` interns all three for `composer:`, `label:` and
`catalogue:`. A composer edited on the phone is written by `Catalog::retagged` with the rest
(`a_composer_edited_on_the_phone_is_searched_for_at_once_and_an_undo_lets_it_go`,
`a_phone_files_a_song_by_the_genre_composer_label_and_codec_its_file_carries`,
`a_layout_another_device_told_before_optional_parts_names_the_folder_with_its_brackets`,
`a_catalog_from_before_catalogue_numbers_migrates_reads_stamped_songs_again_and_answers_search`).

**Each zone's volume is kept beside its device**, as the desktop's: the catalog's step 19
(`ZONES_KEEP_THEIR_VOLUME`) gave `zones` a `volume` (0 to 1, full by default). `save` keeps a zone's
volume (`keep_volume_of`) when the engine's has moved more than `VOLUME_KEPT_WITHIN` from the one
last kept, upserting the zone's row without touching its name or route (so the first zone, which has
no row until something is given, gets one only when its volume leaves full); `MobilePlayer::new`
starts the first zone's engine at it (`first_zones_volume`) and `zone_opened` opens each later zone
at its row's, so `set_volume`, which addresses the zone shown, is each zone's own and survives the
next start. `save` reads the engine's published volume, which a new engine answers from its config
before its first pass (`audio.md`), so a save as the player opens keeps the volume it opened at
rather than full
(`a_player_saved_as_it_opens_keeps_each_zones_volume_where_it_was_left`). `PlayerZone.volume` hands it to a front end; iOS reads its slider's first position from it and keeps no
volume preference of its own
(`each_zones_volume_is_kept_where_it_moved_and_a_zone_opens_at_the_volume_it_was_kept_at`,
`the_first_zone_reopens_at_the_volume_kept_beside_it_and_full_without_one`,
`a_catalog_of_before_zones_kept_their_volume_gains_a_full_one_for_each`).

**Each zone plays at a speed of its own, kept beside its volume** (`pacing.rs`, `audio.md`'s *A zone
plays at a speed*): `set_speed(rate)` takes the rate as a phone's media session hands it (Android's
`setPlaybackSpeed`, iOS's `changePlaybackRateCommand`), read to the hundredth by `Speed::from_rate` and
refused outside 0.5 to 2 as `Error::SpeedOutOfRange`, and `set_pitch_follows_speed(follows)` chooses
`SpeedPitch::Tape` or `Kept`; both send to the zone shown (`Command::SetSpeed`, `SetSpeedPitch`) and
keep the choice at once (`Catalog::keep_speed`, under the zone's `Keeping` lock and only while the
zone is listed, as `select_zone_output` keeps its route), so a speed outlives the next start as
the desktop's `speed` key does. `speed_steps()` is `Speed::STEPS`' rates, the nine the desktop steps
faster and slower through, so a front end never keeps its own list. The catalog's step 48 (`ZONES_KEEP_THEIR_SPEED`) gave `zones` a
`speed` in hundredths (50 to 200, 100 by default) and a `pitch` (0 kept, 1 as a tape, `KeptSpeed`);
`MobilePlayer::new` starts the first zone's engine at it (`first_zones_speed`) and `zone_opened`
opens each later zone at its row's (`Opening::speed`)
(`a_speed_and_its_pitch_reach_the_zone_shown_and_the_snapshot_says_what_is_heard`,
`each_zone_reopens_at_the_speed_and_pitch_it_was_left_at`,
`a_catalog_from_before_zones_kept_their_speed_keeps_its_zones_at_the_normal_speed`). **The snapshot
says what is heard and why a speed is held**: `Snapshot.speed` and `pitch_follows_speed` are the
zone's `SpeedState::chosen`, `speed_heard` its `heard` (what the position advances at, so a front
end extrapolates by it), and `speed_held` a `SpeedHold` where `SpeedState::held` is set: `Party`
where a listening party is seated on the zone (`party_seated_on`), `ListeningTest` while a setting
test the boundary began runs on it (`Zoned::auditioning`, set by `begin_setting_test` and cleared by
`end_listening_test`), else `Stream` (a DoP stream or a speed the plan refused). A chosen speed is
kept through a hold, so the zone plays at it again once the party or the test is over
(`a_seat_holds_its_zones_speed_and_the_snapshot_says_a_party_holds_it`,
`a_setting_test_holds_the_speed_at_normal_and_says_so_until_it_ends`). `HeardElsewhere.speed_heard`
is the other zone's, for a lock screen speaking for it.

**Another device drives every zone, not the zone shown** (`MobilePlayer::driven`, `sync.md`'s *A phone is driven too*): it reaches each through `Zones::send`, and the watch, the save and the front end's poll follow as for a press here.

**A handover to another device is sync's**: the phones already continue another device's queue
(`sync_continue_from`, into the zone shown) and offer the zone shown's queue and place
(`DocumentCatalog::resumption` reads the shown zone's `QueueKept` through the `shown` cell `Playing`
shares with it, the first zone's `queue` and `resume` while it is shown;
`a_handoff_offers_the_queue_and_place_of_the_zone_shown_and_not_the_first_zones`). Showing a zone
whose queue is empty answers no resumption, so a queue handed off before is withdrawn as a cleared
one is (`sync.md`'s *A cleared queue withdraws its handoff*).

## The catalog offered on the network

**A phone offers its catalog as the desktop does** (`offering.rs`, `upnp.md`'s *On the phones*):
`Shelves` is a `resonate_upnp::Catalog` over the document catalog and the search index, so the
boundary's `Searching` is held behind an `Arc` in `Services` and shared with it, and a song's bytes
are read through the player's `Sources`, the granted documents included. `MobilePlayer` holds one
`Offered` (the running `MediaServer`, the folder its UDN is kept in and the name typed); the
boundary's switch is `share_catalog_on_network(on)` and `catalog_shared_on_network()`, its name
`name_catalog_on_network(name)` (answering the name kept, empty for the catalog word, and
restarting a running server under it), and `shutdown` stops it, so the
server lives exactly as long as the player the service holds. The test `Harness` builds its player
with a loopback `Offering` told to a socket it keeps (`Harness.told`), and every other test player
with `Offered::untold`, so no host test announces anything to the network.

## TIDAL sign-in

`authorize_tidal` asks TIDAL for a device code and `finish_tidal_authorization` waits for it on the
caller's thread, as the seam's `SignsIn::authorized` does. Each `authorize_tidal` is an attempt
numbered before anything is asked (`Downloads::sign_ins`); `cancel_tidal_authorization` moves the
number on, so the wait's cancel (`Ok(None)`, heard within the seam's `LOOKED_AT_EVERY`) ends it, and
an attempt cancelled while its code was still being asked never stores the code a later attempt
would wait on (`a_sign_in_cancelled_and_asked_again_waits_for_the_new_code_alone`,
`a_cancel_ends_a_sign_in_waiting_for_its_code`).

## Last.fm on a phone

`authorize_lastfm(key, secret)` answers the Last.fm page to allow Resonate on (`online.md`'s
*Last.fm*), keeping the wait in `Services::lastfm_signing`; `finish_lastfm_authorization` waits on the
caller's thread, ending on a cancel, the client no longer reaching or the lapse, and answers a
`LastfmSignedIn` (`name`, `session`) or none; `cancel_lastfm_authorization` ends it. The password
sign-in (`lastfm_sign_in`) is gone. Both phones open the page in the system browser and keep the
session as before.

## The listening history taken out, brought in and aged

`history.rs` gives the phones the desktop's `history --export`, `--import-file` and `--import` over
the library's own seam: `PhoneListens` fills `KeptListens` (`library.md`'s *The history taken out
and brought in*) over the document catalog, so the JSON-lines writer (`line_of`), its reader
(`heard_in_lines`), the paging (`history_lines`, `bring_in_lines`, `bring_in_history`) and
`resonate-online`'s `ListenBrainzHistory` and `LastfmHistory` are the desktop's. `history_from`
reads the counted listens of documents (`HistoryFrom::Held`, a document's `Track` read as the
scrobbler bills it) and then those of songs played in place (`HistoryFrom::Unheld`, the served
URI as the location); a pass (`counted = 0`) is not a listen and is not written. **An export
reads one snapshot without holding the catalog**: `history_pages` opens a read-only connection of
its own on the catalog's file (`Catalog::reader_of_its_own`, the lock taken only to read the path)
and begins a read transaction on it, so every page (`PinnedListens`) is read from the WAL snapshot
the export began on while the player's one connection stays free to count, forget and play; a
listen counted or forgotten between pages is neither written nor missed
(`an_export_reads_one_snapshot_whatever_is_counted_or_forgotten_between_its_pages_and_leaves_the_catalog_free`).
A catalog in memory (the tests') has no file to open a second connection on and answers `Unpinned`.
`bring_in` resolves each recording strictly as a synced listen is (`SongsHeld`, the index
`resolved_in` reads), and lands a song held as a counted `elsewhere` listen with the service's name
as `origin_device` and the unix second as `origin_id`, `held_already` where the document has a
listen within `SAME_LISTEN_WITHIN` of that moment, `unmatched` where no document holds it, all of a
page in one transaction. A second already taken is this listen's (`held_already`) where its holder
is the same document, a document naming the same song (the library's `stands_for_the_same_listen`,
so a song that resolves to another copy is not credited again) or a row with no document; only
another song's holder leads to the id the desktop derives too (`origin_of_two_in_one_second`,
negative, which nothing on a phone reads but the `listens_by_origin` index), so two songs reported in
one second are both credited
(`two_songs_a_service_reports_in_the_same_second_are_both_credited_and_a_repeat_import_adds_none`,
`a_listen_brought_in_again_after_its_song_moved_to_another_copy_is_not_counted_again`,
`a_listen_brought_in_again_after_the_copy_it_was_credited_to_went_is_not_counted_again`)
(`a_history_exported_from_one_phone_lands_on_another_once_and_a_pass_stays_behind`,
`lastfm_scrobbles_land_on_the_songs_held_once_and_one_scrobbled_from_here_is_not_counted_again`).

`export_history(descriptor)` writes every line into a document the phone created (Android's
`CreateDocument`, iOS a file of its temporary folder handed to `fileExporter`), through
`fresh_destination`, and answers the count; `import_history_file(descriptor)` reads a document
the picker granted through `owned`, a bad line refusing the whole file as `Error::History` naming
it. **The descriptor is read a page of `LISTENS_READ_AT_ONCE` listens at a time** through
`bring_in_stream`, the library's reader over one `BufRead + Seek` (it cannot reopen by path as
`bring_in_file` does, so it rewinds: once to check every line, once to land the pages), so the
file's size is never held
(`a_file_of_more_than_a_page_of_listens_is_read_from_its_descriptor_a_page_at_a_time`); a descriptor
that cannot be rewound (a provider's pipe) is first copied to a staged file of the data folder's
`history-spool`, held under `resonate_core::writer::Held` for its life, removed when the import
ends and swept by the next import where its writer is gone (`Spool`), and that file is read the
same way, since the check and the landing are two passes and the spool is what lets the second
one rewind (`a_pipe_of_more_than_a_page_of_listens_is_brought_in_a_page_at_a_time_from_a_held_spool`,
`a_spool_left_by_a_run_that_is_gone_is_swept_and_one_held_by_a_living_writer_is_not`); a read
that fails past the open, or a spool that cannot be written, is `HistoryFile` as the open's is; `import_history(service, user, account)` needs online, takes the user named or else the
account's own (`token_held`), and refuses `NoHistoryUser` or, for Last.fm without a key and
secret, `NoLastfmApplication` (`a_service_import_asks_for_online_a_user_and_for_lastfm_an_application`).
Each answers a `HistoryBroughtIn`.

**Ageing is the desktop's `history-kept`** (`ageing.rs`). `history_spans_offered()` is `HistoryKept::OFFERED`
as `KeptHistory` (`Forever` or `Days`); each phone keeps the choice (`history-kept-days`, absent for
forever) and calls `age_history(kept, time_zone, utc_offset_seconds)` as the player opens and on a
change, which is when the desktop ages. It keeps the span in `Services::history_kept`, so Wrapped's
`songs_new` is `None` under a shorter one, freezes every finished year not yet kept in the
listener's calendar (`freeze_the_finished_years`), then deletes the counted listens older than
the span at or behind the lowest `submissions` mark and every pass older than it, answering an
`AgedHistory` (`ageing_forgets_listens_and_passes_past_the_span_but_not_a_listen_a_service_is_owed`,
`ageing_keeps_a_year_over_as_it_was_heard_before_forgetting_its_listens`). A shorter span asks
first on both phones. Both phones show the section in Scrobbling (`android.md`, `ios.md`).

## Jellyfin Quick Connect

`begin_jellyfin_quick_connect(server)` answers the code (`JellyfinQuickConnect`; `QuickConnectOff`
where the server has it off or is Emby), `finish_jellyfin_quick_connect` waits on the caller's thread
for a `JellyfinSession` (token, user id, device, name) or a cancel, and `cancel_jellyfin_quick_connect`
moves the attempt number on, as TIDAL's sign-in does. `DownloadAccount` carries `token`, `user_id` and
`device` (`#[uniffi(default = "")]`, so a front end's construction stands); the plan
(`providers.md`'s *Writing one*) takes a server and either a login or the whole session, and
`Downloads::reached` hands it to the provider as `KeptSession`.
Both phones keep the three sealed beside the other fields (Android's records stay version 2, the keys
optional; iOS's keychain item decodes them as optional), save the account on approval with the
server's user name and no password, and let the session go when a password is typed.

## Downloads keep what they received

`downloads.rs` writes a resumable offer into `partials.rs`' folder (`download-partials/` under the
player's folder) before copying it to the descriptor, and a later job for the same want resumes it
with `Range`; `android.md`'s *A download that breaks off resumes* has the whole design. The sweep at
`MobilePlayer::new` is `Downloads::under`, and `Downloads::default()` (no folder) keeps nothing.
`Held::resumed` (core) is the lock on an existing partial that does not empty it.

## Metered connections on the phones

The boundary holds the same two gates as the desktop's `metered.rs`, over one `Metering` in
`Services`: `report_connection(ConnectionMeter)` is how a phone says what its network is (`Unknown`
where it cannot tell, which is not metered), `configure_enrich_on_metered(allowed)` (default off,
so lookups are skipped while metered, but for what a copy of MusicBrainz held here answers, `musicbrainz.md`) and `configure_download_on_metered(allowed)` (default
on) are the two switches, each meaning allowed while metered as the desktop's do, and `downloads_wait_on_the_meter()` says whether a download is
waiting. The lookup gate is on the one `Client` (`online.md`) and ends an enrichment pass
`Metered` (each phone saying *Stopped: the connection is metered*), and one song's lookup
`Error::LookupsHeldByTheMeter`; `Downloads::waits_out_the_meter` holds `find` before it searches and `download` before
each chunk, ends on a cancel, and leaves the partial for the next job to resume. A song played in
place is not a download.

Each phone reports its network and keeps the two switches (`enrich-on-metered`, off, and
`download-on-metered`, on, in the phone's own settings store, handed to the boundary at start and on
a change). A phone that kept the earlier `stall-downloads-on-metered` reads it the other way round
until the switch is next changed, which writes `download-on-metered` and removes the old key (iOS's
`MeteredDownloads`, Android's `StoredChoices.downloadOnMetered`). Android's default-network callback reports a network without
`NET_CAPABILITY_NOT_METERED` as `Metered`, one with it as `Unmetered` and `onLost` as `Unknown`
(`ConnectionMeters.of`); iOS's `NWPathMonitor` reports an expensive or constrained satisfied path as
`Metered`, another satisfied path as `Unmetered` and an unsatisfied one as `Unknown`
(`ConnectionMeters.of(satisfied:expensive:constrained:)`). Each phone reports every path change, the
latest meter read when the call runs, and polls `downloads_wait_on_the_meter()` beside its download
progress to show the waiting line *Waiting for a network that is not metered*; the switches sit beside
*Only on Wi-Fi* (library tools) and the hosted-services switch (download sources), which are the
phone's own gates and stay.

## Reading document rows

`catalog::read` takes a document row by position, the first columns of `documents` in `V1`'s
order; a later step only appends columns, so `SELECT *`/`d.*` stays readable. A query adding its own
columns after `d.*` reads them by name (`position`, `listen_id`), never by index, since a later
step would move them.

## Checks

`cargo nextest run -p resonate-mobile` runs on the host.
`search_parity.rs` (test-only) scans a table of songs into a real `resonate-library` catalog, shapes their
rows by SQL, builds the same songs in the document catalog and asks both every kind of term the grammar
reads (`added`, `plays` with and without a window, `played`, `year`, `length`, `rate`, `depth`, every
`Codec`, every `Shape`, the feel's `bpm`, `key` and `energy` with their `~` forms (a table of songs
felt, one felt and heard nothing, a few never studied), each under all five comparisons, ranges,
denials and mixes), requiring the same songs back from the desktop's SQL and the phones' `term_holds`
and `shaped` (`the_desktops_sql_and_the_phones_memory_answer_every_term_of_the_grammar_alike`); a `Term`
added to one and not the other fails there, and the table must ask every kind
(`the_table_asks_every_kind_of_term_the_grammar_has`). The phones read the feel from `Studied`, the
studies the search keeps in memory under a stamp of their verdicts, agreements and figures, and
weigh a tempo or an energy against the bounds the desktop binds (`Tempo::read_as`, `Tempo::beside`,
`Energy::read_as`, compared as the column's `f64`), so a song at a bound falls on the same side
(`songs_are_found_by_the_tempo_key_and_energy_their_study_heard_and_a_new_feel_is_seen_at_once`).
The two reads of a year differ by design (the album's
and the song's own `date`), so the table gives an album one song.
`every_word_the_phones_show_is_said_through_the_catalog` refuses a prose literal anywhere in the
crate's sources (`language.md`'s *The checks*). The queue edit tests drive a real engine over
a backend with no device (a paused queue never binds a stream; `Harness::sounding` lists one sink
whose stream nothing pulls, for a queue that plays) and WAVE documents through the
`content` provider; that `Harness` (`harness.rs`, test-only) is shared by the organise, inspector,
analysis, snapshot and listening tests. `Harness::over_the_catalog_in` opens it over a catalog file
(`CatalogFile`, a folder of its own that outlives each harness), so a save and shutdown are read back
by the next harness as by the next start. `Harness::launched_over` goes the whole way a start does: `MobilePlayer::launched`
(`launch.rs`, which `MobilePlayer::new` calls with `Launch::on_the_phone`: the network rendering, the offering,
the platform's engine, the catalog file and no provider beside the documents; `MobilePlayer::staged` passes an
in-memory catalog and a lab scene's songs instead, `lab.md`) opens the catalog, resumes the first zone and opens each kept zone, the harness giving
`Launch` a backend with no device and no network, so `relaunch_tests.rs` reads each zone's queue, shuffle order,
play-next span, volume and the carry-over switch off a new player over the saved catalog. A snapshot names
the row still opening as `current` with a position of 0, so a test that reads where a restore landed waits on
`position_ms`, never on `current` alone. A listen counted for a song the catalog no longer holds
stores nothing and settles nothing: `store_counting` keeps no visit unless the insert changed a row
(`a_listen_counted_for_a_song_the_catalog_lost_does_not_settle_over_another_listen`). The enrichment tests drive the pass over a fake `Reference` through `Asking`
(the reference and the client whose switch it reads): one cover per album, a miss left alone until
its wait is over, a prompt stop, the mark kept on closing, the album key and the artwork fallback.
Its documents tests cover both
schemes and
`the_ios_document_types_admit_what_a_scan_admits` holds `ios/Resonate/Info.plist`'s declared
extensions to `AUDIO_EXTENSIONS`. `a_two_word_search_over_twenty_thousand_songs_answers_within_its_budget`
holds the search index (`android.md`) to 30 ms, the best of five, over 20 000 rows (150 ms with
debug assertions, where the workspace's optimised debug profile still runs it). Target clippy runs through `android/check-native.py` and, for
iOS, `cargo clippy -p resonate-mobile --target aarch64-apple-ios` with the environment
`ios/build-native.py` sets. The layering job refuses PipeWire, GPUI, MPRIS, Discord and Oboe in
`resonate-mobile`'s iOS tree.

## Services played in place

`served.rs` is the phones' half of `providers.md`'s *A Subsonic server played in place*, *A Jellyfin or Emby server
played in place* and *Other services played in place*: Subsonic, Jellyfin or Emby, TIDAL, the keyed Resonate server, hifi-api and Monochrome
browsed and played where they are, never copied into the document catalog. The front end hands the
download accounts that are on and ready (`serve_from(Vec<DownloadAccount>)`, the list a download is
given; empty while online is off). `Downloads::planned` turns the accounts into the desktop's plan (`DownloadAccount::service_account`,
then `resonate_library::planned` under the hosted switch, each service tagged with the account it came
from, `providers.md`'s *Writing one*: readiness, a hifi-api key as the `resonate` service beside the
`hifi-api` the account names, one fixed order, the first account of a scheme kept), and
`Downloads::in_place_of` builds each service as a download would (`Downloads::reached`, one
construction for both; a TIDAL account hands a rotated token to `refreshed_tidal_token`, a Jellyfin password account the device id it minted to `minted_jellyfin_devices`, which the front end keeps as the account's `device`). Jellyfin is
in-place only: `Reachable::offers` gives it no download role, which leaves it out of `find`, so a want is never asked of it (`a_jellyfin_server_is_browsed_and_its_song_is_queued_and_played_and_is_never_asked_for_a_want`).
The plan is compared with the one held, so a call with the same accounts and roles builds nothing and every
read may bind first; a service whose account stands keeps its `Arc` (one TIDAL session). One slot
(`Arc<RwLock<Vec<Service>>>`) is read on each open by a `resonate_library::PlayedInPlace` per scheme of
`PLAYED_IN_PLACE`, each a `MediaProvider` registered in every `Sources` the boundary makes
(`Served::sources`), so a stream of known length is probed and seeked by range and one read onward
is spooled (the binary registers the same provider over its own slot; no provider crate may
see `resonate-codec`). `served_services` lists them (`ServedService`: scheme, title, whether it keeps favourites, and
`plays` and `downloads`, the roles left on, which decide the presses a front end draws).
`served_first_page(service)` (a Subsonic server's artists, a TIDAL account's favourites with its
favourite mixes among the albums as records of the same shape, a mix's uri being `<scheme>:mix/<id>`,
else nothing) and `served_search(service, words)` take the scheme; `served_albums(artist uri)`,
`served_songs(album or mix uri)`, `served_song_uris(any uri)` and `served_cover(uri, known name, side)`
reach the service the uri's scheme names. Each needs online (`OnlineOff`), the service
(`NoServedServer`) and a uri it names (`InvalidUri`), and a provider failure is
`downloads::failure_of` under the account's `MusicProvider`. The records carry URIs
(`<scheme>:track/<id>`), the cover name as an opaque string, and a song's length in milliseconds.
`load_served`, `play_served_next` and `add_served_to_queue` put songs by uri in the queue as
`load`, `play_next` and `add_to_queue` put catalog ids, with ids minted beside the queue's own
(`every_service_set_is_offered_and_each_is_searched_and_played_from_its_own_uris`,
`a_service_declined_as_hosted_is_not_served_and_a_service_no_longer_given_goes`).

**The queue is read whole or as a window.** `queue()` answers every row; `queue_window(heard_at_most,
ahead_at_most)` answers a `QueueWindow` (`first`, `total` and the rows from `first`), the rows
around the one playing (`Shown::around`), so a front end keeping a long queue in view reads a few
hundred rows rather than every row's catalog lookup
(`the_queue_is_read_as_a_window_around_the_row_playing`). **A list of library and served songs loads
as one queue**: `load_songs(songs, start_at, autoplay)` takes `QueueSong::Library { id }` and
`QueueSong::Served { uri }` in the order given, the served rows' ids minted beside the library's, as
`load` and `load_served` each do for their own kind
(`library_and_served_songs_are_loaded_together_in_the_order_asked`).

**A row whose catalog row is gone stays in the queue, and a saved row that does not read is passed
over.** `queue()` reads through `tracks_held_at`, so a row whose document was deleted is listed as a
`Track::gone` (its uri, its file name as the title, id 0) and every later row keeps its index;
`resume_saved_in` skips a kept row whose uri does not read (a `resonate-displaced:` row organise left)
and moves the kept place down by the rows it skipped before it
(`a_queue_row_whose_catalog_row_is_gone_stays_listed_beside_the_rows_that_are_held`,
`a_saved_row_whose_uri_does_not_read_is_passed_over_and_the_place_follows_the_song`). **`jump_to_at(index,
ms)` jumps and seeks in one call**, the seek a `Command::SeekToMoment` the engine lands by the rate
the row opens at, not the catalog's
(`a_jump_with_a_place_lands_there_whatever_rate_the_catalog_names`). **`shutdown` waits up to three
seconds for a zone's last other holder** (`sole_holder`, the listening thread holds one a moment)
before stopping the engine, so a service made at once never opens a second engine beside a running one.

**A served row is not a document, but it is kept.** `Served::names` is the scheme alone; `queue()`
and the snapshot's `current` give such a row a `Track` with id 0 made from what the browse returned
(`served_first_page`, `served_songs`, `served_search` and `served_song_uris` remember the songs they
listed, cleared when the accounts change; a song not remembered is titled by its uri), carrying its
`queue_id` like any row. **A queue holding one is saved**: the catalog's step 20
(`QUEUES_KEEP_SONGS_PLAYED_IN_PLACE`) made `served_rows` (zone, position, uri, the names the browse
gave, and `rate`, the playing row's sample rate where it was the one playing), beside `queue` and
`zone_queue` at the same positions; `save_rows_of` writes both in one transaction, `resume_rows_of`
reads them back in order (`KeptRow`), `place_among_rows` counts both, and `resume_saved_in` resumes
a served row from its uri with its names remembered, at its kept place where its rate was kept, else
from its start. `forget_zone` drops its rows (no foreign key: the first zone has no `zones` row). The
handoff to another device names catalog rows alone (`place_among_documents`)
(`a_queue_holding_served_songs_is_kept_with_their_names_and_resumed_from_their_uris`). **A listen of
one is not counted** (`store_counting`): the phones' `listens` name a document, and a favourite, play
count or playlist belongs to a song the library holds (`docs/BLOCKED.md`). Both phones draw it
(`android.md`'s and `ios.md`'s *Services played in place*), each recognising a served row as id 0 with a served
scheme and keying its cover by the uri
(`a_server_is_browsed_from_its_artists_to_its_songs_and_each_has_its_cover`,
`served_songs_are_queued_named_and_opened_by_the_players_sources`,
`a_blank_account_serves_nothing_and_a_uri_of_another_kind_is_invalid`).

**A song played in place is a counted listen, and the service's own mark is its star.** `store_counting`
writes a listen of a served row (`Served::names`) with `track` NULL and `listens.served` its URI (the
catalog's step 21, `LISTENS_NAME_THE_SERVED_SONG_THEY_HEARD`), counted like a document's (the same
`Listening` thresholds) and settled on the same row as it grows. `statistics(days)`'s `plays` and
`listened_ms`, `listening_detail`'s days and `songs_heard` read `(d.missing = 0 OR l.served IS NOT NULL)`
over a `LEFT JOIN documents`, so a served listen is in the totals and the days; the top songs, albums
and artists name documents and leave it out, and the scrobbler and the sync ledger join `documents` and
never see it, as on the desktop (`library.md`'s *The count is the catalog's*)
(`a_song_played_in_place_is_a_counted_listen_in_the_totals_and_the_days_and_told_to_no_one`).
`ServedSong.favourite` is `Some` only where the service keeps a mark (`PlaysInPlace::keeps_favourites`;
a song the service did not say is starred reads `Some(false)`) and `ServedService.favourites` says the
same of the service. `favour_served_song(uri, favoured)` needs online, a served song uri and the
service, writes the mark through `PlaysInPlace::favour` (a refusal is `failure_of`'s sentence; a service
with none is `ProviderUnreadable`), and only then records it in `Served::marked`, which every later
browse and the playing row's `Track.favourite` read over what the service said, until the accounts
change. Nothing is rated into a file or synced (`providers.md`'s *A song played in place is a
favourite in the service's own mark*)
(`a_song_is_starred_and_unstarred_by_the_services_own_call_and_drawn_so_until_the_accounts_move`,
`a_service_with_an_account_marks_its_songs_and_one_without_draws_no_star`,
`a_star_is_refused_for_a_uri_that_is_no_song_and_while_online_is_off`).

## Another version of a song

`versions.rs` is the phones' half of `ui.md`'s *Find another version*, the matching the library's own
(`library.md`'s *A song keeps its versions beside it*). **A version is never streamed and nothing is deleted**: a version
picked is kept as a file beside the song and played in its place. `version_searches(id)` answers the
searches the song is offered (`VersionSearchOffered`: `VersionSearch::{Better, Clean, Explicit}` and its
label, said through the `versions` area); `find_versions(id, search)` (blocking, for the caller's worker)
weighs the songs the search index ranks for the bare title and artist (`HELD_WEIGHED_AT_MOST`, 64) through
`better_held`: for quality those that name the same song and whose `Quality` (lossless by
`search::codec_named`, the document's `bits`, 16 where none is kept, and rate) is above the song's, best
first, for a rating those `TheSong::held_as` it; then, while online reaches, every service played in place
whose songs may be downloaded is searched for the same words (`asked_for_versions`), since a served
version is a download. It answers `FoundVersions`: each
version (`SongVersion::Held { id }` or `Served { uri }`, a served one labelled *Download … from
{service}*) with its label, `said` and `trouble` (the services that could not be asked).

**A held version is a variant at once; a served one is downloaded first.** Step 34
(`A_SONG_PLAYS_THE_VERSION_CHOSEN_FOR_IT`) made `versions_chosen` (`track` primary, `held` or `served`,
`chosen` in Unix seconds); step 41 (`A_VERSION_IS_KEPT_BESIDE_ITS_SONG`) made `versions_held` (`track`,
`held`, both to `documents` with `ON DELETE CASCADE`, `kept`; every variant a song holds, seeded from the
held choices), dropped every served choice (one was only ever streamed), gave `wanted` a `served` (the
service's song uri a want is downloaded from) and made `versions_wanted` (`want` to `wanted`, `track` to
`documents`, both cascading, `asked`), the link from a download to the song it becomes a variant of,
seeded from the `replacements` rows step 38 (`LOSSY_SONGS_WAIT_TO_BE_REPLACED`) made for the lossy songs a playlist once replaced, which it empties. `choose_version(id, version)` answers a
`VersionChosen` (`said`, and `download`): a held version goes through `kept_as_a_variant` into
`versions_held` and `versions_chosen` (*{title} plays this version from now on*; the song itself as the
version forgets the choice); a served one is `served_version_wanted` (its service must be served, else
`NoServedServer`), a `SearchSong` carrying `served`, saved by `want_a_version` (the want under
`wanted_key`'s `served:{uri}`, re-armed, and its `versions_wanted` row) and answered as `download`
with *Downloading this version of {title}* for the front end to queue at once. The download job of
such a want takes the service's own stream (`find_download` routes it to `found_served`, which opens
`Served::streamed_to_keep` and hands it to `Downloads::served`), never a search, and `index_download`
lands it through `variant_landed`: the landed document is kept as a variant of each song
`versions_wanted` names and chosen, and the want and its links go. `held_as_wanted` reads a served
want as held only once its song is gone (`wanted_as_a_version`), so an orphan is never downloaded
(`a_want_whose_song_is_gone_is_held_and_never_downloaded`). `version_chosen(id)` reads a held choice;
`forget_version_chosen(id)` drops it and keeps every variant.

**The track menu's *Variants*** is `variants_of(id)` (a variant's own id resolves to its song): the
original first, then every variant held, each a `SongVariant` (`id`, `label`, `original`, `default`),
the default the one chosen; empty where the song holds none, so a front end shows the entry only then
(`songs_with_variants` lists every song and variant that would). `choose_variant(song, variant)` makes
one the default; the original forgets the choice; a copy not kept as its variant is
`Error::NotAVariant`. **Every call that queues catalog ids plays a song as its version**
(`MobilePlayer::as_chosen`): `load`, `load_songs`, `play_next`, `add_to_queue` and `insert_in_queue`
queue the chosen variant (a visible document) by its id, never a served location. A playlist keeps the
song itself; only a queue swaps it
(`a_version_chosen_is_kept_beside_its_song_and_queued_in_its_place`,
`the_variants_name_the_original_and_each_copy_kept_with_the_default_checked`,
`a_variant_forgotten_takes_its_choice_and_leaves_the_song_playing_itself`,
`a_served_version_is_never_queued_and_one_of_no_service_is_refused`,
`a_version_downloaded_lands_beside_its_song_and_plays_from_then_on`,
`a_catalog_of_before_versions_were_chosen_keeps_its_songs_and_gains_the_table`,
`a_catalog_of_before_versions_were_kept_beside_their_songs_carries_its_choices_and_waits`). Both phones
draw it (`android.md`'s and `ios.md`'s *Find another version*).

## A song deleted from every device

**Rust never deletes a phone's file; it names the songs and the front end removes them**
(`deleting.rs`, `sync/everywhere.rs`, over `sync.md`'s tombstone). `forget_songs_deleted_everywhere(ids)`
is `forget_deleted_songs` for songs the listener deleted from every device: the same forgetting and
`songs_deleted` marks, and in the same transaction the recording of each forgotten song goes into
`songs_deleted_everywhere` (the `SONGS_DELETED_EVERYWHERE_ARE_TOLD_AND_TAKEN` step, which also made
`deletions_from_other_devices`) with the wall time of the forgetting in nanoseconds (`deleted`),
which the sync reads (`Catalog::deleted_everywhere`, the time as `DeletedEverywhere::at`, so the
ledger stamps the deletion when it was made) and empties once its ledger holds them. A deletion another device told, while `SyncConfig.takes_deletions` (default on,
*Let my other devices delete songs here*) lets it, puts each visible document of the recording added
before the moment the ledger passes (`documents.added`, Unix seconds, against the earlier of the
tombstone's stamp and when this device heard it, `sync.md`) and surely named by it (`Recording::surely_names`
over the document's own recording, `sync.md`) into `deletions_from_other_devices`;
**A row waits until its file is gone**: `take_deletions_from_other_devices()` hands the rows of visible
documents to the front end as `Track`s and leaves the table as it is, each row once a run
(`HandedForRemoval`, in memory, so a file refused is not tried at every poll and is handed again when
the player next opens); the front end removes each file it may (a writable folder's, as its own
*Delete*) and forgets those through `forget_deleted_songs`, and forgetting the document takes its row.
A file it cannot remove, a folder withdrawn or an app ended before it forgot keeps the row, so the
removal is asked again after a restart. The ledger settles the deletion only once no copy waits
(`deletion_waits`: a row for any document the recording names, `deletion_still_waits`), weighing it
again at every settle meanwhile (`sync.md`), and a newer word withdraws the rows
(`withdraw_deletion`, `deletion_withdrawn`): an answer from another device, the song added again by
hand here or asked back, or *Let my other devices delete songs here* switched off. `added_by_hand_since`
answers whether a visible copy was added since a moment by anything but a sync landing (no
`songs_received` row), which answers the deletion for every device
(`a_song_deleted_from_every_device_waits_to_be_told_and_one_deleted_here_does_not`,
`a_deletion_another_device_told_waits_for_the_platform_only_for_a_copy_older_than_it`,
`a_deletion_named_without_a_recording_id_waits_only_for_the_copy_of_its_album_and_length`,
`a_deletion_naming_no_album_length_or_recording_id_waits_for_nothing`,
`a_song_one_phone_deletes_from_every_device_waits_for_the_other_unless_it_refuses`,
`a_removal_the_platform_refuses_waits_over_a_reopen_and_one_that_succeeds_settles_once`,
`a_removal_waiting_for_the_platform_is_cancelled_by_the_song_added_again_anywhere`).

## Higher quality versions of a playlist

`replacing.rs` is the phones' half of the desktop's *Find higher quality versions*, over the document
catalog: what the track menu's *Find a higher quality version* does, for every song of a playlist, and
nothing is deleted. `higher_versions_of(playlist)` lists the playlist's visible songs once each, in its
order, as `HigherVersion`s: the best copy held above the song (`best_copy_held_above`: the documents
sharing its recording and those the search index ranks for its title and artist that name the same
song, whose `Quality` `is_above` the song's, `best_first`), else, for a lossy song, the first lossless
version a service played in place offers (`asked_for_versions` of `VersionSearch::Better`), with
`chosen` (that version is already the default) and `pending` (`a_version_waits_for`: a download is
under way). A lossless song with nothing above it is left out; a lossy one with nothing found is listed
so the sheet says so, and `HigherVersions.trouble` names the services that could not be asked.
`keep_higher_versions(picked)` takes `HigherVersionPicked`s and does for each what `choose_version`
does: a held copy, weighed again as above the song, is kept as its variant and chosen; a served one is
wanted (`served_version_wanted`, `want_a_version`) and answered in `HigherVersionsKept.downloading`
for the front end to download; anything gone or no longer above is `passed_over`. A step 38
replacement migrated into `versions_wanted` (a want of no `served`) still asks a lossless copy:
`held_as_wanted` reads it held only where a visible lossless document carries its recording
(`held_losslessly`), and `refuse_a_lossy_delivery` refuses a lossy file for it before indexing
(`Error::LossyForAReplacement`)
(`a_playlists_songs_are_offered_the_best_copy_held_above_them_once_each`,
`the_versions_ticked_are_kept_beside_their_songs_and_nothing_is_deleted`,
`a_service_version_of_no_service_is_passed_over_and_wants_nothing`,
`a_lossy_delivery_is_refused_only_where_it_answers_a_lossless_copy_wanted`,
`a_version_waiting_is_kept_across_a_reopen`). Both phones draw it (`android.md`'s and `ios.md`'s
*Find higher quality versions*).

## Reaching a private server

`SyncConfig.stun` (a `host` or `host:port`, blank asks none) and `SyncConfig.certificate` (the name of the
certificate kept, blank trusting none) are the desktop's `sync-stun` and `sync-server-certificate`
(`sync.md`). The certificate's PEM is the boundary's: `sync_keep_certificate(pem)` stages it beside the
ledger under a name of its own (the process and a counter before `STAGED_CERTIFICATE`, held under `Held::made`, and a
stage whose writer is gone swept at the next import), syncs the bytes, requires `resonate_sync::check_trusted_certificate`
to find at least one certificate every root store accepts and only then renames it over
`sync-server-certificate.pem` and syncs the folder before it answers, so racing imports leave one whole certificate
and a refused file (`Error::SyncCertificate`) leaves the one kept as it was
(`racing_imports_and_refused_ones_leave_one_complete_certificate_installed`,
`a_stage_a_dead_writer_left_is_swept_and_a_living_one_is_left_alone`); `sync_forget_certificate` removes it. `sync_start`,
called with sync on or off, records the pair as `Syncing::reaching` (`Reaching::of`: the kept file's path when
`certificate` is named, the trimmed STUN or none), which `Sync` and shared playlists receive as `trusted` and
`stun` and a party as `trusted`, so a `resonate-server` behind a private authority pairs a phone and a phone on
a `ws` or `wss` server offers its public address. A certificate named but gone fails the start with the sync
crate's `TrustedCertificate`
(`a_certificate_kept_is_trusted_by_sync_and_by_parties_and_one_forgotten_is_not`,
`a_file_that_is_no_certificate_is_refused_and_leaves_the_kept_one_alone`,
`a_certificate_named_but_gone_stops_sync_from_starting`). Both phones keep the name and the STUN in their
sync preferences and choose the PEM as a document (`android.md`, `ios.md`).

## Hosted services on the phones

**`configure_hosted_services(enabled)` is the desktop's `hosted-services` on a phone** (default on, kept
by each phone beside its online switch and applied at start): `Downloads::find` drops a Monochrome or
hifi-api account whose server is blank while it is off, so a named server is still asked and nothing
else is, and an empty remainder is `NoProvider`
(`declined_hosted_services_leave_a_hosted_account_unasked_and_a_named_server_asked`). The switch is
*Ask the hosted services* on each phone's provider screen.

## Stream and download on a phone

**`configure_service_roles(Vec<ServiceRoles>)` is the desktop's `[backends]`** (`providers.md`'s
*Writing one*): `ServiceRoles` names a scheme, `stream` and `download`; a scheme not named keeps
both. `Downloads::planned` answers each service with the roles left on, so `find` asks only one
whose download is on and `serve_from` leaves out one with both off. The roles take effect for
playing at the next `serve_from`, which a front end calls after a change.
`service_backends(accounts)` answers a `ServiceBackend` for each service those accounts make (scheme,
title, the roles it offers and the ones on), which is all a settings screen draws, so neither phone
holds a list of its own. A service with stream off is browsed and downloaded from and its songs are
`NotOffered`; one with download off plays, and a download, a keep of its song or another version
from it is `NoProvider`; a service that offers no download (Jellyfin) is never said to be off
(`each_service_says_the_roles_it_offers_and_the_ones_left_on`,
`a_service_that_may_not_stream_is_browsed_and_downloaded_from_but_plays_nothing`,
`a_service_that_may_not_download_is_played_and_nothing_is_taken_from_it`,
`a_service_with_both_roles_off_is_not_served_at_all`,
`a_service_whose_download_is_turned_off_is_not_asked_for_a_song`).

## Shared playlists and parties

`together.rs` is the surface, and `sync/shared.rs` the catalog's half of the seam. Step 28, `playlist_shares`
keyed by `playlist` and `created`, leaves a flagged list out of `Catalog::playlists`; a list written for a
friend is flagged in the transaction that writes it, a followed one refuses `edit_playlist`
(`Error::PlaylistFollowed`), and `shared.sqlite` lives beside the ledger, started and stopped by `sync_start`
and `sync_stop`, so sync must be on. `together_named` keeps the typed name, empty until asked. `together_server(server)` keeps the server the sync settings name whether sync runs or not (each phone tells it whenever it applies those settings), so a party reaches the listener's own server with sync off: an invitation's server, else the running sync's, else this, else the hosted one (`a_party_reaches_the_server_chosen_even_while_sync_has_never_run`). `playlists()` marks a followed one (`MusicPlaylist.followed`, the flag `edit_playlist` refuses by), so a front end hides its edit controls with sync off too (`a_followed_list_is_told_from_the_others_with_sync_off`). `MusicPlaylist.shared` is any `playlist_shares` row, so a front end knows a list is shared while `shared_playlists()` is empty with sync off (`a_shared_list_is_listed_as_shared_whether_or_not_the_service_runs_and_a_personal_one_is_not`). A party
follows the zone shown when it began, and `save_zone` leaves that zone's kept queue alone while following
(`shared-playlists.md`, `party.md`). A song streamed from the host is a `party:` row, opened and hinted
through the `PartyStreaming` that `Together` holds and every playing `Sources` is made through, named by
the host's tags and never saved or counted, its cover and lyrics read off the streamed bytes
(`streamed_cover`, the lyric calls under a `StreamedKey`; `party.md`); a phone host serves its whole
granted documents, and a phone guest serves them to another guest the host points to it (`party.md`'s
*A song the guest holds no copy of*). The test of two phones at one party starts a
`resonate-server` on loopback in-process, so `resonate-server` and `tokio` are this crate's
dev-dependencies (`dependencies.md`).

## Made for you

`mixes.rs` offers the desktop's suggested lists over the document catalog, the code of `library.md`'s
*A suggestion is a named saved query* and not a copy of it. `suggested_lists(time_zone, utc_offset_seconds)`
reads the search index (`Index::artists_heard`, `genres_of_artists`, `genres_played`, `years_held`,
`genres_held`, `genres_of_years`), the artists heard in the last ninety days from `listens` (counted
listens, by heard time), hands them to `resonate_library::lists_to_offer` through a `Filing`, weighs every candidate query with
`Searching::measured` (the grammar the phones already run: `plays:>=3@1mo`, `artist:="X" plays:<=1`,
`or` over kindred artists) and keeps what `worth_offering` keeps. The day is the phone's zone's
(`the_listeners_calendar`), so the turn of *Discover*, *More like*, *deep cuts* and *Back to* moves at the
listener's midnight. The answer is kept under the index it was read from and the day (`KeptOffer`), so
a catalog that has not moved and a day that has not turned cost one comparison; any write that moves
the index, a counted listen included, offers again. Lists come in the desktop's shelf order
(`SuggestionKind::ALL`, `SuggestedList.shelf` and `shelf_name`), each with its `SuggestionReason` (a
front end draws its mark), `detail` (`Reason::says`), `accents`, song count, length, up to four covers
and the `SavedSearch` it is, so opening one is `saved_search_page(search, offset, limit)` and its header
`measure_saved_search(search)`; nothing is stored, and a list the catalog stops offering still opens as
the query it was. The phones offer every shelf the desktop does (*Made for you*, *Rediscover*, *From
your listening*, *Eras*, *Genres*, *Artists*, *Sound*). Where the phones' reading is poorer than the
desktop's: the artists are the index's groups (an album artist's songs count for the artist, as
`artist:` reads them), not the desktop's `artists` rows; a year is the song's own `date` (its first
four digits), not the album's release year; and the ranked genres and the genres each artist is filed
under are the songs' own `genre` tags alone, since the phones keep no enriched `artist_genres`, so a
genre only an artist's profile names is neither offered nor a kinship. The songs felt lately are
`Searching::felt_lately`: the songs with a key heard most within `OF_LATE` by counted listens, at most
`SONGS_FELT_OF_LATE_AT_MOST`, each made a `FeltSong` by `FeltSong::kept` as the desktop makes its own,
so *In tune with* (opened in `SortOrder::InTune`, the song's key first, then its neighbours round the
wheel, then the nearest tempo, compared in memory as `android.md`'s saved search says), *Calm* and
*Lively* are offered as on the desktop, each with a `SuggestionReason` of
its own (`InTune`, `Calm`, `Lively`), which Android draws as a piano, a spa and a bolt and iOS as
`pianokeys`, `leaf.fill` and `bolt.fill`. A study's figures move no index, so the offer is kept under
the `Studied` it was weighed with too, and a feel landing or measured offers again
(`songs_heard_lately_with_a_key_are_mixed_from_and_the_calm_and_lively_are_offered_each_with_its_own_reason`).
**A list opened is kept as a
playlist that fills itself** by `keep_search_as_playlist(name, search)`: it answers the playlist
already filling itself from that same search (`playlist_filling_from`, so keeping twice makes one),
else makes the saved search under the first free `Name`, `Name (2)`, ... (`KeptSearch`: its id and the
name taken). Held by `the_eras_genres_artists_and_sounds_of_the_catalog_are_offered_as_the_desktop_offers_them`,
`a_list_kept_fills_itself_under_a_free_name_and_is_kept_once`,
`what_the_phone_heard_decides_the_lists_it_is_offered`, `a_list_holds_as_many_songs_when_it_is_opened_as_it_said`,
`what_is_offered_to_discover_turns_a_day_at_a_time_and_reads_the_same_all_day` and the rest of `mixes.rs`'s tests.

## Resonate Wrapped

`MobilePlayer::wrapped(year, time_zone, utc_offset_seconds)` answers a `WrappedYear` (the year, every year heard, `WrappedSlide`s, the summary) or nothing where no listen was ever kept; `resonate-mobile`'s `wrapped.rs` fills `resonate_core::wrapped::YearReview` from the document catalog (`library.md`), and the screens draw the slides as they come. The catalog's twenty-seventh step indexes `listens(began)`, since a year is read by time alone. Its thirty-second step, `A_YEAR_OVER_IS_KEPT_AS_IT_WAS_HEARD`, made `wrapped_years` (`library.md`'s *A year that is over is frozen*): `Catalog::wrapped` answers a kept year's review, keeps a finished year that holds something the first time it is shown, and lists kept years among those heard, the same rules as the desktop's (`a_year_over_is_frozen_when_first_shown_and_a_later_listen_or_deleted_song_leaves_it_as_it_was`, `a_year_still_running_is_read_afresh_and_a_year_with_nothing_in_it_is_never_kept`, `a_year_kept_by_a_later_build_is_shown_afresh_and_left_and_a_damaged_one_is_kept_again`, `a_catalog_of_before_years_were_kept_keeps_its_listens_and_gains_an_empty_table`). Neither phone changes: a front end still asks for a year and draws the slides.

**Wrapped is recalled once in December, as the desktop recalls it** (`ui.md`): `MobilePlayer::year_to_remind_of(reminded, time_zone, utc_offset_seconds)` answers core's `year_to_remind_of` on the phone's calendar, reading `years_heard` only where `reminder_due` finds December with its year not yet reminded, so the other eleven months and a year already told ask the catalog nothing (`the_year_heard_is_recalled_in_december_until_it_was_reminded`, `a_december_with_nothing_heard_that_year_recalls_nothing`, `outside_december_or_once_reminded_the_catalog_is_not_read`). The year reminded is passed in, never kept here: each phone keeps it as `wrapped-reminded` in its own `library-features` preferences, beside its other one-shot choices, as the desktop keeps it in its settings file, so the catalog took no step for it (`android.md`, `ios.md`).

A share lookup propagates service failures to the caller instead of returning an empty share after logging them.

A failed enrichment band measurement in an opted-in recognition pass is marked in `unstudied` under `JUDGED_UNDER`, as a failed whole study is. The bands query excludes that mark until refresh, a new judgement, or a changed file clears it. An out-of-reach document and cancellation leave no mark, so a drive or File Provider returning still gets its bands. This prevents a damaged document being fully decoded on every enrichment pass.

### Explore in mixes

`MobilePlayer::explore_playlists` builds generated Explore playlists from the document catalog
using `explore_blueprints` and the shared per-artist `ExploreCache` backed by `Catalog`'s
`ExploreStore` (step 42, `EXPLORE_SEARCHES_ARE_KEPT`, `explore_artists` and `explore_songs`) so
cached provider artist searches survive app restarts for `EXPLORE_CACHE_DAYS` without blocking on
the network, while `ExploreScope` still seeds per-mix discovery from the catalogue, a saved search,
or a built-in mix filter. `MobilePlayer::weave_mix_queue` interleaves streamed `ExploreSong`s into
local track IDs as `QueueSong`s for mixed playback, `MobilePlayer::mix_suggestions_into_queue`
weaves streamed suggestions into the active queue, and `MobilePlayer::explore_download_for` hands
back the remembered download payload (carrying the original catalog namespace so replacing a service
account's server cannot silently substitute another song under the same ID) for queue and Now
Playing download buttons. Step 52 (`EXPLORED_SONGS_NAME_EACH_ARTIST_APART`) renamed
`explore_songs.artist` to `artists`, every artist the service named one a line
(`ArtistNames::kept`), so a song cached before reads as its one artist
(`a_song_explored_before_each_artist_was_named_apart_reads_as_its_one_artist`). The boundary
carries no list: `ServedSong::artist` is the joined line (`Song::artist_line`), and an offer a phone
hands back carries that line as one name.

**`configure_suggestion_algorithm(SuggestedBy)` is the desktop's `suggestion-algorithm`**
(`library.md`'s *Whose algorithm picks*), `Resonate` until told. `Served::explore_sources` joins it
to the services served: TIDAL picks where an account or the hosted hifi-api is served, and YouTube
Music through one signed-out client the player makes on first use, no account and no `yt-dlp`, whose
picks are found on the services that play since a phone plays nothing of YouTube Music's
(`the_algorithm_chosen_picks_only_where_its_service_can_be_asked`). `ExploreSong::downloads` is
`ExploreOffer::keeps`.
