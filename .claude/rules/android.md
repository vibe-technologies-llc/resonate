---
paths:
  - "android/**"
  - "crates/resonate-mobile/**"
  - "crates/resonate-bindgen/**"
---

# Android

Jetpack Compose with Material 3 (`material3` 1.5, expressive components), in the Gradle project under
`android/`. Android Studio opens `android/` and runs the shared `Resonate Android` configuration
(`android/.run/`), which runs Gradle before deploying and keeps app storage. Gradle builds Rust and the
generated Kotlin bindings before Kotlin.

## The build

- **Minimum Android 14 (API 34)**, which the native libraries link against. Compile SDK 37.1 (Compose 1.13
  needs it), target SDK 36, AGP 9.5, Gradle 9.9, Kotlin 2.5 (built-in, with the Compose and serialization
  compiler plugins at the same version) and NDK 30.0.16248370 are pinned.
- **Prerequisites**: Python 3, Cargo and both Rust Android targets. The debug APK holds ARM64 and x86_64.
  Host binding generation reads ELF metadata and needs no PipeWire.
- **A release is versioned in one place.** `versionName` is the root `Cargo.toml`'s `version`, and
  `versionCode` derives from it (a pre-release's candidate digit, 9 for a final).
- **Each variant owns its native build task.** `build-native.py` builds every ABI of the variant in one
  `cargo build` with a `--target` per triple, so one jobserver keeps the cores busy. Debug builds the ABIs
  of `debugAbis`: the first ABI among `android.injected.build.abi` (Studio's device), else
  `-Presonate.debugAbis` (comma-separated), else both.
- **Debug passes `--lab`** (`resonate-mobile`'s `lab` feature). Release omits it, and `build-native.py`
  refuses `--lab` with `--profile release`. Release uses Cargo's release profile with fat LTO
  (`mobile.md`), its own generated directory and ARM64 alone, never the debug libraries.
- **Release signing is supplied from outside; no key or password is stored in the repository.** The
  `release` signing config exists only where Gradle properties `resonate.signing.storeFile`,
  `.storePassword`, `.keyAlias` and `.keyPassword` (or `RESONATE_SIGNING_STORE_FILE`, `_STORE_PASSWORD`,
  `_KEY_ALIAS`, `_KEY_PASSWORD`) name a keystore. Without them `assembleRelease` is unsigned, never signed
  with the debug key. CI signs in a separate job that built nothing (`release.md`).
- **R8 keeps JNA and the generated `nativecore` boundary**, names, fields, constructors and native entry
  points included (`app/proguard-rules.pro`). Renaming `Pointer.peer` fails JNA's `initIDs` at startup
  with `UnsatisfiedLinkError`, and a debug run cannot catch it. `check-release.py` checks the release APK
  for the kept names, no `org.resonate.android.lab` and no lab scenes in the library; a release is also
  cold-started by hand. Only the four absent `java.awt` types of JNA's desktop helpers are suppressed.
- **NDK libc++ is packaged beside the Rust library.** Native linking rejects undefined symbols and sets a
  16 KB maximum page size; APK libraries are uncompressed and aligned. The emulator playback test must
  load and play audio, not merely install.
- **Kotlin style is ktfmt's Kotlin style** (four spaces, wrapped calls, trailing commas) for handwritten
  Kotlin, tests and Gradle scripts. Generated UniFFI code is left alone.

## Words and direction

**Every word the app shows is a resource** (`language.md`): English in `res/values/strings.xml`, French in
`res/values-fr`, Hebrew in `res/values-iw` (Android matches Hebrew by the legacy `iw`, so `values-he` is
never read), counts as `<plurals>`, the launcher name `@string/app_name`.

- **Language is the system's per-app setting** (`generateLocaleConfig`, `res/resources.properties`'
  `unqualifiedResLocale=en`). `SpokenLanguages` tells the boundary the locales as the player opens and on
  every configuration change (`ResonateApplication.onConfigurationChanged`, once the engine is open).
- **Composables read `stringResource`/`pluralStringResource`; everything else uses the `Words` seam**
  (`Words.kt`). `ResourceWords` serves the app, and JVM tests use `English`, which reads
  `res/values/*.xml`, so logic takes a `Words` and asserts real English without Robolectric.
- **`WordsTest` refuses a prose literal** in Kotlin; `PROPER` names the proper names.

**Text of mixed direction is said once, in `Bidi` and `SuppliedText`.**

- Tag- or listener-supplied text (title, artist, album, playlist or device name) is drawn through
  `SuppliedText` (`TextStyle.supplied`), taking direction from its first strong letter. `Page`'s
  `supplied` does the same for a title that is a name. A collection page's headline (`SleeveHeader`) alone
  follows the layout's side. Catalog words keep the layout's direction.
- A line joined from parts (`Track.byline`, `Track.quality`, a collection summary, output lines) goes
  through `Bidi.joined`, which isolates each part only where the line holds both scripts.
- A figure with a sign or Latin unit (`signedDb`, `hertzLabel`, `kilohertz`, `speedReading`,
  `percentReading` and the like) is wrapped whole by `Bidi.leftToRight` where it is built. The equaliser
  graph labels and exact entry use `TextStyle.leftToRight`.
- **A sentence never writes a figure beside a Latin unit itself** (Hebrew would read the unit first): it
  takes the whole reading as one argument (`millisecondsReading`, `hertzReading`, `gigabytesReading`, ...),
  fixed figures included, with decimals formatted by a resource so French keeps its comma.
- A `values-iw` string carries no direction mark and keeps a Latin run from sitting first beside a comma.
  `BidiTest` refuses a `values-iw` string that writes a figure and its unit apart.
- `CommitSlider`'s 4 dp track is drawn mirrored right to left, loop band included.
- A path in Organise's proposed move uses `Bidi.path`; the editable template is `TextStyle.leftToRight`.
- On Home a device or handoff aligns both lines by the name's first strong letter.

The launcher is the five-bar mauve mark of iOS and `packaging/resonate.svg`. Vector foreground and
monochrome layers share its paths with adaptive-icon safe padding; themed icons use the monochrome layer.

## The app's shape

- **`MainActivity` is a `ComponentActivity`**, edge to edge, that sets `ResonateApp`, keeps the
  `MediaController` connection (made again on start where none is, or it failed or was lost) and implements
  `ui.Host` (pickers, Downloads with its permission, notifications, sharing, links) through
  activity-result launchers.
- **ViewModels never hold an Activity.** `ResonateApplication.resonate` is one `ui.Resonate` per process;
  its host `CurrentActivity` forwards to the Activity attached in `onCreate` and detached in `onDestroy`
  (none: a confirmation answers false).
- **Consent and microphone requests go one at a time under a mutex**; one still open when its Activity is
  destroyed answers false.
- The manifest's `configChanges` lists every change Compose redraws itself, so recreation is rare.
- **The UI calls the repository and generated bindings directly**, with no bridge, so the compiler holds
  the contract. `ui.Resonate` carries the repository, `Playback` (controller actions) and the host, through
  `LocalResonate`. `attempt` runs a native call and says its failure on the status banner; `read` answers a
  `Result`.
- **Each screen has a ViewModel** (`resonateViewModel`, scoped to its navigation entry) with typed
  `StateFlow`s; no screen reads an untyped map or names an action by string.
- Kotlin keeps SAF, encrypted accounts, workers, Media3 and services.

## Widgets

Compact and album RemoteViews widgets with artwork-tinted rounded surfaces and system light/dark colours.
No widget starts a second engine or decodes the music file.

- **A press that must start the service is an explicit immutable foreground-service PendingIntent**
  (`WidgetPresses.startsTheService`, `ResonateWidgets.startPress`). A play drawn while nothing plays
  carries `KEYCODE_MEDIA_PLAY`, so the saved queue resumes through `onPlaybackResumption`. A previous or
  next drawn while no service runs (`PlaybackService.running` at publish) carries `WidgetPresses.PREVIOUS`
  or `NEXT` as its action, since Media3 drops skip keys on a cold session.
- **A cold skip calls `startForeground` at once** (`startedInTheForeground`, a stand-in on Media3's own
  channel and id): the saved queue may take seconds to load and Android crashes a foreground service that
  has not called it within ten. Then, under one mutex (so a quick second press neither resumes again nor is
  lost), it resumes the saved queue (`savedQueue`, as `onPlaybackResumption`), calls `seekToNext` or
  `seekToPrevious` (the boundary's `next`/`previous`), prepares and plays. Playing is what satisfies the
  foreground rule.
- **Nothing resumed and no row held**: give up the foreground and stop (`givenUpTheForeground`); a later
  skip resumes again (`WidgetPresses.skips`). `currentMediaItem` is not asked after the resume, since items
  are built off the main thread.
- A skip finding a row already held, or resumed for an earlier skip, does not resume again
  (`WidgetPresses.resumesBeforeSkipping`).
- **Every other press is a broadcast** (`ResonateWidgets.widgetPress`, `FLAG_RECEIVER_FOREGROUND`, since a
  busy phone's background queue delayed a pause over fifteen seconds) sent through a short-lived Media3
  controller only while `PlaybackService.running`, so a skip beside a paused service stays paused. With no
  service it starts one with the drawn press's intent (`WidgetPresses.pressed`).
- Metadata and the thumbnail are kept in app preferences for launcher refresh after process death; that
  fallback is paused until a live session publishes. Updates deduplicate, skip artwork encoding with no
  widget installed, write preferences only when words or artwork move, never end the process on a failed
  drawing (cover decoded at most 512 px).

## Audio and lifecycle

`MediaLibraryService` owns a Media3 adapter over the Rust player. The UI reads published state and sends
controller actions; **no file, decode, catalog or network work runs on the main thread.**

### The session

- The session activity reopens the Activity from the notification. The current row alone carries artwork,
  decoded off the main thread, at most 384 px and 128 KiB, so repeated songs cannot multiply Binder
  payloads. Art revision and cache generation refresh it after enrichment.
- **Dismissing the task pauses every sounding zone** (`pause_sounding_zones`) and stops the foreground
  service. Going Home keeps playing; an active download may retain the engine but never keeps music playing
  across dismissal.
- **Close (a notification command) stops every zone** (`stop_every_zone`), abandons focus, stops the
  service and clears pending focus resumption. A stopped transport is Media3 idle, which shows no
  notification, even with an Activity bound. Pause keeps the card.
- Controller actions go through one ordered worker, so load, prepare and play cannot race.
- **The queue and place are saved only when `PollSignature` moved** (every 5 s foreground, 30 s
  background), when the Activity stops and on task dismissal (`LibraryRepository.saveNow`), so a kill while
  paused loses nothing.
- **Only the notification, the service's own and platform-trusted controllers connect**
  (`TrustedControllers`, `ControllerInfo.isTrusted`), plus `BrowsingHosts` below.
- `RustMediaPlayer` declares `COMMAND_RELEASE`, so `release()` reaches `handleRelease` once: retain given
  back, collectors and widgets stopped, receiver and focus request removed.

### Several zones

- **The session is held while any zone sounds.** `Snapshot.heard_elsewhere` names the first other zone that
  plays or loads. Focus is asked as the first zone sounds and dropped only when the last falls silent of
  itself (`ZonesHeard.fellSilentOfItself`) unless a transient loss is waiting.
- While the zone shown is silent and another sounds, the session speaks for that one
  (`ZonesHeard.speaksFor`): one item, play and pause only, so the notification stays and pause pauses the
  zones heard.
- Focus loss, becoming noisy and task dismissal pause every sounding zone; a transient loss's regain plays
  them again (`play_zones`). A duck is left to the platform (`setWillPauseWhenDucked(false)`).

### Queue edits and skipping

- A controller's add, move and remove become engine queue edits (`QueueEdits`: an append then moves, a
  removal by queue id).
- **An edit is counted from the queue as it stands when it runs, and is not done until the session holds
  it** (`LibraryRepository.editQueue`, `RustMediaPlayer.queueEdited`). Rows are worked out on the ordered
  worker from a fresh window, the window is published again, and the future completes only once items from
  that read are the session's (`QueueRead.begun`, at most `QUEUE_EDIT_HEARD_WITHIN_MS`). Otherwise
  `SimpleBasePlayer` hands a second edit indices into its placeholder and it is clamped against the old
  window.
- Every queue read takes a ticket and publishes only if no later ticket did (`publishQueue`).
- A `setMediaItems` naming the queue already held (every media id in order, a served song's being its uri,
  `namesTheQueueHeld`) only jumps to row and place, so a headset resume loses no served row. Row and window
  index convert through `QueueWindow.windowIndex`/`row`.
- A controller's `seekTo(index, ms)` is one boundary call (`jump_to_at`), seeking by the rate the landed
  row opens at.
- **Previous and next are the boundary's `previous`/`next`, never a jump to the row Media3 counted**
  (`Seeking`), so Previous restarts past the opening (`previous_restarts`), Next follows repeat
  (`skip_under_repeat`) and a skip while paused stays paused, as on desktop and iOS. `SkippingPlayer` (a
  `ForwardingPlayer`) sends the skip commands to the boundary and offers them while any row stands, since
  `SimpleBasePlayer`'s are final and drop Next at the last row of its window. The player screen calls the
  boundary through `Playback`; a queue sheet row is `jump_to_at` by its row in the whole queue
  (`Seeking.chosenRow`).
- **`onPlaybackResumption` waits at most 8 s** for the engine, the queue resumed paused
  (`resume_saved_in`) and its first snapshot. The engine's close clears both, so a service made again never
  answers the last session's queue at row 0.

### State published to Media3

- The state carries `PlaybackParameters` of `speed_heard`, pitch following only where the pitch follows the
  speed (`Pacing.parameters`), so the notification bar extrapolates right; `Pacing.reached` advances the
  clock at that speed.
- `COMMAND_SET_SPEED_AND_PITCH` is offered: the asked speed, clamped to `speed_steps()` (`Pacing.asked`),
  goes to `set_speed`; the controller's pitch is not read.
- State is invalidated only when transport, place, repeat, shuffle, volume, speed, pitch or song moved, or
  the position jumped over a second from the extrapolation (`positionJumped`). The position is read live.
- **A live song has no length and no seek** (`mobile.md`): its item is dynamic with no duration, its artist reads
  *Live*, and `commandsHeardHere` drops `COMMAND_SEEK_IN_CURRENT_MEDIA_ITEM` (also where `Snapshot.seekable` is
  false) and the speed. A paused channel is `STOPPED` with its song still current, which `playbackStateOf` tells
  as ready, so the notification and lock screen keep it (`LiveSessionTest`).
- The playlist is the read queue window (`QueueRead`: `first`, `total`, rows); `RustMediaPlayer` adds
  `first` back for seek, add, move and jump. Items are built off the main thread.

### Buttons

Button preferences are Shuffle and Close; a car host also gets Repeat. The notification shows five actions,
so a third overflow button pushes Close out. `BackgroundPlaybackTest` reads a paused position only one
background poll after pausing (`PAUSE_HEARD_OUT_AND_POLLED_WITHIN_MS`), since a pause fades over
`FADED_OVER` on frames still pulled (`audio.md`) and a mid-fade snapshot stands until the next poll.

### The browsable library

`LibraryBrowse` serves a root of Albums, Artists, Playlists and Favourites (at most 500 songs a folder).

- **A song is listed as `<id>@<folder id>`**, so a car pick expands to the folder's songs at its place
  (`onSetMediaItems`); a plain catalog id passes through. Added ids are read by `BrowseIds.trackOf`, set
  ids by `BrowseIds.queueSongOf` (a served uri too); others are dropped and the start index follows the
  song named (`BrowseIds.playable`). A song gone from its folder plays alone.
- A voice request (`searchQuery`, or `MEDIA_PLAY_FROM_SEARCH` on `MainActivity`) plays `search_library`'s
  first 100.
- **`BrowsingHosts` (Auto, Assistant, car) are admitted only when the calling uid holds the package and it
  is signed by that name's own release certificates** (`isBrowsingHost`, SHA-256 digests from UAMP's
  allow list), so a sideloaded impostor browses nothing. `automotive_app_desc.xml` declares a media app.
- **Browse rows wear covers by `content://` URI, never bytes** (500 rows would overrun Binder).
  `ArtworkProvider` is exported and read-only, answering only the app, a signed browsing host and a holder
  of `MEDIA_CONTENT_CONTROL` (`ArtworkReaders`, by calling uid). Authority `<applicationId>.art`;
  `/track/<id>` is a JPEG at `ArtworkSizes.BROWSE_EDGE` through a pipe fed off the main thread whose write
  end is always closed: `CoverAnswers` waits for the engine at most `ANSWERED_WITHIN_MS` (8 s) and closes
  with an error otherwise, so no reader waits for ever. A folder wears the cover the catalog names for it.
- `BrowseStyle.ofChildren` hints grids for Albums, Artists and Playlists, lists elsewhere.
- A real car or the Desktop Head Unit is not checked here.

### Engine lifetime and the poll

- An Activity's recreation does not own or close the engine. Playback and download services retain the
  repository; the last release cancels workers, saves, closes the engine off the main thread and clears the
  published snapshot.
- A later service waits for that cleanup. Closing replaces the engine's deferred with a fresh one and
  cancels the old (`AwaitedEngine`), so whoever awaited an engine closed before it opened gets the next one
  rather than holding the action queue for good. A native library that will not load fails it with an
  `IllegalStateException`.
- **Nothing reaches a closed native object** (`OpenEngine`). Every use holds it (`OpenEngine.run` for
  queued actions under `access`; `LibraryRepository.holding` for the poll, queue reader, page walks, lyric
  clock and tools). Close takes `access`, marks closing, shuts down, and frees the object only once the last
  holder lets go. A late holding throws `EngineClosed`, a `CancellationException`.
- Native shutdown stops sync, enrichment (leaving its mark), analysis, downloads and the online client
  before playback; a failed final listen or save is reported after the player stopped.
- Long analysis, enrichment and HTTP work run on separate workers without the controller lock; request
  generations refuse stale results.
- **The poll's pace (`PollPace`)**: 250 ms while playing, loading, analysing, downloading, scanning, or for
  2 s after a `request`; 1 s at rest foreground; 2 s in the background with a download, analysis, scan,
  sync transfer, wait or another sounding zone (a sleep timer is the engine's); every 10 s
  (`BACKGROUND_TOLD_BY_THE_BOUNDARY_MS`) while only the shown zone plays, since the boundary wakes the poll
  every 2 s (`tell_while_playing`, `mobile.md`); no timer otherwise. A request, foreground change and
  `watch_player` wake it early.
- **The engine is told whether anyone looks** (`watchClosely`; `LibraryFeatures.foreground`/`visualize`),
  so the 100 Hz visualiser tap runs only with that screen visible. Services created with no Activity mark
  the features not foreground (`ResonateApplication.inBackgroundUnlessShown`), so engine threads nap.
- `onTrimMemory` evicts cover caches (`trimPictureMemory`), colour seeds (`trimThemeMemory`) and the served
  cache.
- A page or sheet with its own periodic read runs under `repeatOnLifecycle(STARTED)`; renderers are read
  through `holding`, never `request`, so the sheet does not hold the fast pace.
- The poll catches a failing tick and says it once per distinct message; a loop that ends otherwise clears
  `started`, so the next retain reopens.
- **The queue is read off the poll and off `access`** (`readQueues`, conflated `QueueAsk`), so pause, seek
  and skip never wait behind it, and as a window (`queue_window`, `QueueShown`'s 50 heard and 200 ahead,
  widened by 200 through *N earlier/more songs*, `widenQueue`). The whole queue is read only when asked
  (`wholeQueue`). It is re-read only when zone, `Snapshot.queue_revision`, row or window moved, or
  `catalog_revision` moved and 3 s passed (`QueueReads`), since enrichment moves the catalog constantly.
- The position (`PlayerViewModel.position`) runs from `LibraryRepository.place` every 50 ms while playing,
  corrected by the next poll. That tick recomposes only the scrubber slider (mini-player reads it in the
  `progress` lambda and `derivedStateOf`; times follow whole seconds, `ClockSeconds`). A screen collects only
  the snapshot part it reads (`snapshotPart`). The scrubber draft is keyed on the queue row.
- `Snapshot.waiting` becomes the status while it lasts. The expanded player shows the timed, dismissible
  notice above the bottom edge, never in the format label's place.
- With shuffle on, a pressed Search-tab library result plays the whole catalog from it
  (`Playback.playFromSearch`, shuffle sent after the load); off, the results are the queue.
- Lyric words sung in the order typed show as a *Sung in N songs* hint chip (`search_sung_in`).

## The route's formats

- **By default Oboe opens a shared stereo float stream at 48 kHz**, `PerformanceMode::PowerSaving`,
  `ContentType::Music` (the engine's ring is the buffer, so low latency only costs power).
- ***Match the song's sample rate*** (`follow-song-rate` in the `playback` preferences; **off by default**,
  since what it adds are unmixed formats and exclusive runs low-latency) makes the surveyor also offer what
  the route takes unmixed, so the engine picks the song's rate (`prefer_bit_perfect`, `best_spec_for`):
  - **the bit-perfect mixer** (USB): `OutputWatch` reads `getSupportedMixerAttributes` of
    `MIXER_BEHAVIOR_BIT_PERFECT` (`bitPerfectFormats`; PCM 16, 32, float; 1-2 channels) on every route
    change (`output_offers_changed`).
  - **the exclusive stream**: a callback-less exclusive low-latency probe once per route; offered only
    where Android answered exclusive.
- **A stream opens by its `Way`.** Bit-perfect sets `setPreferredMixerAttributes` (`BitPerfectMixer`,
  `MODIFY_AUDIO_SETTINGS`) then opens shared, power-saving and unconverted, falling to mixed where declined.
  Exclusive probes callback-less at exactly the spec first (the callback owns the engine's source, so a
  refused open could not be retried), and otherwise marks the route's exclusive offer refused and opens
  mixed. Mixed lets Oboe convert (`SampleRateConversionQuality::Best`).
- **The mixer preference is given back** as its stream closes (`Routing::closed`, only for the current
  stream), on shutdown and on a failed granted open (`Routing::give_back`, only while that `Claim` holds).
- **A start or pause waits out the stream's transition** (`out_of_its_transition`, up to
  `TRANSITION_WAITED_AT_MOST_NANOS`, 1 s): AAudio refuses a start while pausing, which read as a failed
  stream and skipped songs when reshaping quickly.
- **An open waits at most `OPEN_WITHIN` (3 s)**; a stalled `open_stream` is a timed-out open the engine
  parks, and **it moves nothing**: each open holds a `Claim` the wait abandons, the stream thread tells
  `Routing` only through it (`Routing::answer`), so a late stream closes itself and gives back its grant.
- The output thread waits 10 ms draining, 1 s streaming, otherwise indefinitely, waking on commands or
  device errors
  (`output/waits.rs`). Callbacks stamp fills from Oboe's `getTimestamp(CLOCK_MONOTONIC)` (`realtime.md`).
- The callback is typed by the spec (`f32`, `i16`, `i32`, mono/stereo). 24-bit packed has no Oboe-rs type
  and is never offered.
- The page shows `output_stream()` as *Current stream* (`outputStreamWords`, `outputPathWords`) under *This
  output takes*. The switch or a moved offer sends `Command::FollowTheFormats`, reopening the playing song.
- The emulator offers no exclusive stream or bit-perfect mixer, so it proves the mixed fallback only.
  DoP is not offered (both in `BLOCKED.md`).
- **One output is offered per route** (`oneForEachRoute`, `offeredOutputs`), here, in *Add a zone* and on
  rebinding a kept route: a USB DAC or Bluetooth headset appears as several devices. Among twins the call
  profile and safe speaker come last, then the most rates wins. What is playing is read off the whole list
  (`standsFor`).
- The output page shows the actual route and names a pending one (`pendingOutput`; system default is never
  pending). Android owns the route: no promise of a DAC rate or bit-perfect delivery unless the current
  stream says so. Buffer length is validated 50-2000 ms at the boundary. System default is device id zero.
- The native callback (`output/oboe_render.rs` over `oboe_frames.rs`) is under the realtime lint set:
  preallocated bytes only, no allocation, locks, filesystem, JNI or Kotlin. A short fill is padded with
  silence; drain waits out output latency; device errors are published from a worker.

## Documents and catalog

- **Folders come from the Storage Access Framework, or Downloads through MediaStore**, with persistable
  read/write grants. No all-files access and no guessed filesystem paths.
- Downloads asks `READ_MEDIA_AUDIO` only when reading existing music is requested. Its scan takes audio rows
  beneath `Download/` on the primary volume, excluding pending and trashed, **never filtering by
  `IS_MUSIC`** (unclassified downloads would be missed). All entries use their Files URI, so a rescan keeps
  identity and favourites. The permission grants no sidecar pictures or lyrics.
- The `content` provider preserves the URI's escaping (`%3A`, `%2F`, `%25`) through a saved
  `MediaLocation`. Kotlin opens a descriptor on a worker; Rust uses the same codec and transport as Linux.
  A forward-only document uses the codec's spool, its folder passed through `Sources::spooling_under`,
  never through the environment.
- Queries page at most 500 rows. Folder traversal stops at depth 32 and admits core's extensions.

### The schema

The documents source has its own SQLite catalog, `documents.sqlite` in app-private storage, never paths
invented into the Linux catalog. It runs WAL with `synchronous = NORMAL`, as `resonate-library` does.

- **`V1` then a `MIGRATIONS` chain**, `user_version` the number of steps laid, all in one immediate
  transaction, with no backup copy. Append a step; never edit `V1` or a shipped step. A version past the
  chain is `Error::CatalogVersion`.
- **Shipped steps are held by fingerprint**: `catalog_released_tests.rs` (`STEPS_RELEASED`, name and
  FNV-1a) fails an edited one and carries a catalog stamped at every released count to the last. The release
  that ships a step appends it (`release.md`).
- `V1` holds `documents` (metadata, lookup clocks `asked`/`answered` in nanoseconds with `asks` and
  `refusals`, `release_group`, `isrc`, `album_key`, `art_changed`, `missing`, and the scan stamp `size`,
  `modified`, `indexed_by`), `resume`, `queue`, `lyrics`, `listens` (`elsewhere` marks another device's),
  `studies`, `playlists` (`created` 0 for none, else a nanosecond stamp undo restores), `playlist_rows`,
  `submissions` (ListenBrainz and Last.fm positions), `wanted`, `received` (songs another device sent that
  await a document), `album_art`, `artists`, `enrichment`, `refused_offers`, `loves_told`, `pictures`.
- **Each picture is kept once**: `artwork` and `album_art` hold a `picture` id (`kept_picture` matches crc
  then bytes; `unreferenced_picture_dropped` removes unused ones). `artwork_picture(id)` answers the song's
  own or its album's, whichever is better (`Catalog::better_of`).
- The album key is `folded(album) || char(31) || folded(album artist, else artist)`, empty without an album.
  Triggers set it and stamp `art_changed` when `art_revision` moves, calling the connection's `folded`, so a
  write from a connection that did not register it fails. Statistics count albums by `album_key` and
  artists by `folded(artist)`.

Steps 2 to 37 (later ones in `mobile.md`). "Clears on a change" means a trigger empties it when a document's
`size` or `modified` moves.

| Step | Name | Adds |
|---|---|---|
| 2 | `LISTENS_NAME_THEIR_ORIGIN` | `listens.origin_device`/`origin_id`, unique together |
| 3 | `LISTENS_NEVER_REUSE_AN_ID` | `listens` rebuilt `AUTOINCREMENT` (ledger and scrobbling read `id > mark`) |
| 4 | `DOCUMENTS_KEEP_WHEN_THEY_WERE_ADDED` | `documents.added`, set on insert (`added:` search) |
| 5 | `DOCUMENTS_FROM_BEFORE_DATES_TAKE_THEIR_FILES_TIME` | dates undated rows by file time |
| 6 | `STUDIES_KEEP_WHAT_WAS_HEARD` | `studies.agreement`, clears on a change |
| 7 | `PLAYLISTS_FILL_THEMSELVES_FROM_A_SAVED_SEARCH` | `playlist_queries` (the desktop's columns and codes) |
| 8 | `DOCUMENTS_THAT_WILL_NOT_DECODE_ARE_REMEMBERED` | `unstudied` (`under` = `JUDGED_UNDER`), clears on a change |
| 9 | `STUDIES_KEEP_WHERE_THE_MUSIC_SOUNDS` | `studies.band_levels` (`eq.md`), clears on a change |
| 10 | `ANSWERS_TRAVEL` | `documents.packets`/`frames` and the shared-study figures (`mobile.md`) |
| 11 | `SONGS_RECEIVED_ARE_HELD_BY_WHAT_WAS_ASKED` | `songs_received`, recording keys a landed song was fetched for |
| 12 | `DOCUMENTS_REMEMBER_WHEN_THEY_WERE_DOWNLOADED` | `documents.downloaded`, set by `index_download`; looked up first |
| 13 | `SONGS_OF_A_WITHDRAWN_FOLDER_STAY_HELD` | `documents.withdrawn` (folder removed), cleared when `missing` returns to 0 |
| 14 | `SONGS_WAITING_KNOW_THEIR_FILE` | `received` gets `packets`, `frames`, `rate`; `received_also` |
| 15 | `STUDIES_KEEP_THEIR_PRINT_AND_WHAT_IT_WAS_HEARD_AS` | print and recognition columns, clear on a change |
| 16 | `STUDIES_KEEP_WHERE_THEIR_PEAKS_GATHER` | `studies.band_peaks` (`eq.md`), clears on a change |
| 17 | `PEAKS_KEPT_AS_ONE_MOMENT_ARE_MEASURED_AGAIN` | clears old 58-byte peaks (`BAND_PEAKS_BYTES`, `analysis.md`) |
| 18 | `ZONES_KEEP_THEIR_OWN_QUEUES` | `zones`, `zone_queue`, `zone_resume` |
| 19 | `ZONES_KEEP_THEIR_VOLUME` | `zones.volume` |
| 20 | `QUEUES_KEEP_SONGS_PLAYED_IN_PLACE` | `served_rows` |
| 21 | `LISTENS_NAME_THE_SERVED_SONG_THEY_HEARD` | `listens.served` (`track` NULL) |
| 22 | `ZONES_KEEP_THEIR_RENDERER` | `zones.renderer`, `renderer_name` |
| 23 | `SONGS_DELETED_HERE_ARE_REMEMBERED` | `songs_deleted` (written by `forget_deleted_songs`, `sync.md`) |
| 24 | `PLAYLISTS_REMEMBER_THEIR_LINK` | `playlist_links` |
| 25 | `PROFILES_ARE_FOLLOWED_WHOLE` | `profile_links`, `profile_pages` |
| 26 | `ALBUMS_KEEP_THE_SONGS_OF_THEIR_RELEASE` | `release_songs` |
| 27 | `LISTENS_ARE_READ_BY_WHEN_THEY_BEGAN` | index on `listens(began)` for Wrapped |
| 28 | `A_PLAYLIST_MAY_BE_SHARED_WITH_OTHER_PEOPLE` | `playlist_shares` |
| 29 | `ARTISTS_KEEP_THEIR_DISCOGRAPHY` | `artist_releases`, `artist_discographies`, `group_songs`, `groups_read` |
| 30 | `UNHELD_RELEASES_KEEP_THEIR_SLEEVE` | `unheld_covers` |
| 31 | `DOCUMENTS_ARE_FOUND_BY_THEIR_ISRC` | index on `documents(isrc)` |
| 32 | `A_YEAR_OVER_IS_KEPT_AS_IT_WAS_HEARD` | `wrapped_years` |
| 33 | `QUEUES_KEEP_THEIR_SHUFFLE_LIST_ORDER_AND_ROWS_PLAYED_NEXT` | queue arrangement and `shuffle` |
| 34 | `A_SONG_PLAYS_THE_VERSION_CHOSEN_FOR_IT` | `versions_chosen` |
| 35 | `RENDERERS_KEEP_WHAT_THEY_PLAYED` | `renderers_learnt` (`upnp.md`) |
| 36 | `QUEUES_MAY_BE_LEFT_BEHIND_AT_OPENING` | `queues_carried_over` (no row is yes; *Playback page and sound storage*) |
| 37 | `FETCHED_COVERS_ARE_ASKED_FOR_A_LARGER_ONE` | `larger_covers_wanted` (*Enrichment*) |

### Scanning and identity

- **A song is named as the desktop names it**: no title or artist tag reads through
  `resonate_library::named_by_the_file` (`Artist - Title`, leading number, else the stem, never the
  extension). `upsert_named` keeps a name given elsewhere, so a landed file is never retitled with its
  landing ` (N)`; `Catalog::retagged` does the same. A title that took the whole file name made devices
  rename and refetch each other's copies for ever.
- **A rescan upserts by full URI and never deletes rows for an unavailable or revoked grant.**
- **An unchanged file is not opened**: `scan_document(uri, name, size, modified_ms)` returns the stored row
  where the stamp and `INDEXING_REVISION` match and it is not hidden (unknown size and time, both 0,
  always indexes). Folder cover and sidecar lyrics are still offered. A changed, hidden or unstamped row, or
  a bumped revision, indexes again; `index_document` (no stamp) keeps the stamp and analysis but leaves
  `indexed_by` empty so the next scan confirms it.
- **What may take a hidden row's place depends on who indexed** (`vanished::Absorbing`,
  `take_the_place_of_missing`, read only where `any_missing`): a scan takes any, withdrawn folders' included,
  so re-adding the same songs keeps favourites, playlists and history; a delivery (`indexed_download`, sync
  or download) takes only a row found gone, so granting a withdrawn folder again restores its rows.
- **One file is one row whatever its URI spells** (`one_file.rs`, `spelled_as_held`): before an unknown URI
  is upserted, rows of like probe (rate and duration, or rate and folded name) are asked for the file their
  descriptor opens (`Files::identity_of`: device, inode, length). A scan (`Spelled::AsListed`) moves the row
  to the listed spelling unless a queue holds the URI; a delivery (`Spelled::AsHeld`) keeps it;
  `index_document` (`Spelled::Anew`) asks nothing.
- **Rows naming one file are folded in the catalog alone** whenever missing songs are weighed
  (`hide_unlisted_songs`, `fold_rows_naming_one_file`): keep the playing one, else a queued one, else the
  oldest; others no queue holds fold in (`Catalog::fold_into`). No file is touched, nothing enters
  `songs_deleted`. `MissingSongs::folded` counts them; phones re-read the catalog when non-zero.

### The queue

- The queue resumes paused through the engine's `Resumption`, so the saved position applies during opening,
  not through a racing seek; a new paused queue uses it too.
- Queue-row ids differ from catalog ids; a repeated song has its own timeline uid, resolved by raw URI.
- A save compares queue revision and place: unchanged writes nothing, a moved place updates one row.
- **Edits (`queue_edit.rs`) are engine queue commands**, so the playing row keeps playing. `play_next`
  inserts `Placement::Next`; `add_to_queue` appends `Placement::At` the length (not the desktop's `Queued`);
  into an empty queue they arrive paused and keep the queue's shuffle. `remove_from_queue` names the row by
  `queue_id`. `move_in_queue(from, to)` takes SwiftUI's `onMove` convention. `clear_queue` keeps the playing
  row. Each reads the revision and is refused `QueueChanged` if it moved; also `UnknownQueueRow`,
  `QueueRowOutOfRange`, `Closed`. An edit waits for the engine's answer.
- The snapshot's `current` carries the playing `queue_id`, so history and up next split by row.

## Appearance and playback tools

### Theme

- **Settings › Appearance** (`Appearance.kt`, `AppearanceScreen.kt`): `ThemeMode` (*System*, default,
  *Light*, *Dark*), *Pitch black* (off; MaterialKolor's `isAmoled` black surfaces) and an `Accent` (*Mauve*
  default, the desktop's seven) or none, kept as `theme`, `pitch-black`, `accent` in the `appearance`
  preferences and published by `AppearanceStore`. No accent is the *Wallpaper* swatch, stored by a name of
  its own and seeded from the wallpaper (`wallpaperSeed`). The seven accents are `resonate-ui`'s `RESONATE`
  flavour, held by `AppearanceTest` (`theme.rs` is a declared test input).
- **Never the platform's `dynamic*ColorScheme`**: One UI fills surface-container roles with greys of its
  own, so only the accent hue comes from the system. A MaterialKolor `TonalSpot` scheme (`schemeOf`).
- **The ground is plain grey** (`Neutrals.PLAIN_GREY`, `onPlainGrey`): every neutral role is redrawn as the
  grey of its own luminance (a grey seed tints dark tones green). The accent is for controls, selection and
  meaningful text. A cover's scheme keeps the seed's neutrals (`Neutrals.OF_THE_SEED`, `rememberSchemeOf`).
  `ThemeContrastTest` walks both.
- Type is the system face with tabular figures (`ResonateTypography`). `ResonateShapes` rounds `extraSmall`
  to 12 dp, so no field sets its own shape.
- `ResonateTheme` builds one `MaterialExpressiveTheme` whatever the choice (no rebuild below), provides
  `LocalDarkTheme` and `LocalPitchBlack` (read by `ArtworkTheme`) and re-applies `enableEdgeToEdge`. Widgets
  and launcher follow the system.

### The shell and navigation

- **Roots are Home, Library and Search** (`rootScreens`) in a `NavigationSuiteScaffold` (bottom bar, or rail
  when wide). Settings is a page from the gear (`SettingsAction`). Each root has its own Navigation 3 back
  stack (`Navigator`), kept across recreation. Re-choosing the root pops to base; Back at another root's
  base returns Home. *Find it* and *Search online* use `Navigator.selectAtRoot`. Home stays composed.
- A push slides a sixth of the width and fades (300 ms). The predictive back slides the leaving page off
  opaque (a fading page would show the one beneath).
- **Each page is a `Page`**: Scaffold with a flexible top bar that stays `surface` on scroll. A page led by a
  cover (`overCover`) has a transparent bar with discs behind its buttons (`OverTheCover`), title and ground
  arriving once the headline scrolls past (`SleeveReading`). Titles wrap on medium/large bars
  (`titleLinesAt`).
- **Banners and mini-player overlay pages** above the nav bar, so content scrolls behind them. The footer
  dissolves `surface` (`GROUND_WHOLE_FROM`); a cover-ground page names its colour (`WearFooterGround`) and
  footer, nav bar and rail follow. The measured height feeds each `Page`'s bottom inset and FAB clearance.
- The page never resizes for the keyboard: `Page` shrinks by the covering IME inset.
- **A text field's value is Compose state** (`mutableStateOf` in the view model read through
  `snapshotFlow`, or `rememberSaveable`), never a `StateFlow` collected back into it, which drops edits and
  moves the cursor.
- **`RootBar` is drawn over the pages, its ground under them.** A list row cut off at the foot answers for a
  48 dp touch target past the list's edge, so a page above the bar took the tabs' height from a screen reader
  (`A11ySweepTest`). The ground is drawn by the column holding both, so the mini-player's shadow still falls
  on it.
- `RootBar` is our own 48 dp bar (the library's stands 64), one line per label with ellipsis (at twice text
  size a label wrapped its last letter). The rail is the library's.
- The empty library's *Welcome* scrolls; its two buttons share a row where each has 168 dp.

### The look

Same as iOS's: covers lead, rows are unboxed, one thing acts.

- Colour comes from artwork and the accent on what acts. Nothing that only informs stands on a card:
  `UnboxedRow` on the page ground, bare `IconTile` icons in `onSurface` for actions; a missing cover's
  placeholder is `surfaceContainerHighest`. Hierarchy is weight and size; codec, rate and depth are one
  quiet line (`SleeveType`, `SpecText`). A `SectionHeader` with more to see is itself the link (`onOpen`), not
  a *See all* button.
- Sheets use `SheetTitle` and `SheetSection` (`components/SheetWords.kt`) on `Sizes.gutter`, no dividers, no
  accent on headings; a chosen row keeps its colours (`plainWhenChosen`).
- **A page about one thing is led by its cover** (`SleeveHeader`, `components/Sleeve.kt`; `SleeveShape.kt`,
  `SleeveShapeTest`): full width from the top, dissolving (`SleeveFade`, `dissolvingAtItsFoot`) into a
  ground drawn from it; headline (`HeadlineScale`), credit (`CreditLine`), counts and shared format
  (`QuietLine`). Wide windows put cover beside words. `SleeveTheme` wears the ground (`PageGround`, black
  under pitch black); `ThemeContrastTest` holds 4.5:1 on it for all hues.
- **One primary action a page** (`PlaybackButtons`): *Play* capsule (`PrimaryAction`), *Shuffle* disc
  (`RoundAction`), tagged `play-all`/`shuffle-all`.
- A song row is a 46 dp cover (`Sizes.rowArt`), two lines, heart only on favourites, length, *More*; the
  playing row has accent title and bars. Settings rows stay `ListItem`s for their semantics. `CoverCard`s
  carry no caption but a mix's badge and *Play*. `EmptyState` is a bare icon over words; *Welcome* leads with
  `ResonateMark`. No sparkle or wand icons.
- A sheet over the player (`SheetHost`) wears the player's scheme (`Sheets.worn`). Song details is a spec
  sheet (`DetailRow`, stacked above font scale 1.3). Every slider wears `CommitSlider`'s 4 dp track.

### Settings

Settings is the phones' shared root (`SettingsScreen`, `SettingsCatalog.kt`): a search field, then groups
*Sound* (Equaliser, Sound processing, Audio output, Playback), *Library* (Music folders, Library tools,
Listening statistics, Made for you, Saved for later, Manage storage), *Online & services* (Online features,
Explore, *Suggestions picked by* while Explore is on, Download sources, *Search beyond your library*, Server
while serving, Scrobbling, Spotify), *Devices* (Device sync), *Appearance* and *App* (Playback
notifications, Check for updates (Android only so far), Welcome tour, version).

- The page leads with what the phone plays through (`SoundingThrough`), replacing the *Audio output* row;
  both are tagged `setting-output`.
- Each row is icon, title and a live one-line status where there is one.
- **Search** folds accents and matches word starts across title, line, group, inner settings
  (`Setting.inner`) and names (`Setting.names`), words read from resources first (`matchingSettings`). The
  equaliser's pages are search-only rows (`Setting.onRoot` false), so *ABX* or *microphone* opens them.
- Smoke and a11y tests find the list and rows by `settings-list` and `setting-<name>`.

### Banners and notices

- Three, all `LiveRegion`s: *Reading music folder*, *Syncing*/*Fetching songs* (fixed label, changing count
  cleared from semantics) and the notice. A status fades after 6 s (`StatusNotice`); a failure stays
  (`statusIsFailure`). A device paired with none shows no syncing banner (`syncBanner`).
- **Findings are silent by default**: `tell-findings` (off; `LibraryFeatures.tellsFindings`,
  `FindingNotices.shown`) gates the hidden-gone-files and kept-landed-songs notices. Anything the listener
  asked for, every failure and the scan progress always show. The app starts no scan of its own.
- A liked song shows *Added to favourites* with *Add to playlist*. The song sheet (`SongSheet`) holds the
  actions, adding Equaliser, Output and Visualizer from the player and *Remove from queue* from a queue row.

### The player

- **One `PlayerExpansion`** (saved across recreation), a single `Animatable` driven by tap, drag and
  predictive back, so mini and full player are never two routes.
- The mini-player is a 56 dp capsule (48 dp in a short window) on the footer ground
  (`LIFT_OVER_THE_GROUND`, `LocalFooterGround`). *Play* stands in a progress ring (`RingedByProgress`); the
  box around both says *Song progress*, since Compose drops a covered node from semantics. Title and artist
  keep one line, whole names heard by TalkBack.
- **The cover is the page** where an upright window fits the controls (`PlayerCover.bleeds`, 440 dp,
  `PlayerCover.height`, `BledCover`), dissolved at its foot, *Close*/*More* on discs. Otherwise a framed
  cover. The heart, *Shuffle* and *Repeat* shift by `ICON_INSET` so icons end where the times do.
- Controls take at most two thirds of the safe height; landscape from 640 dp puts them beside the cover. Only
  header and cover drag the player down. Controls scroll if cut. While lyrics show in one column the volume
  row and gaps drop (`roomForLyrics`). `PlayerPresentationTest` checks the capsule and reaches *Zones*
  (`player-zones`) at double text size.
- **Theming** (`ArtworkTheme`, `rememberSeedOf`, 96 px sample; no colour keeps the app primary). A song
  change never passes through the app colour and recomposes once: a seed outlasts its cover
  (`SEED_OUTLASTS_ITS_COVER_MS`, 600 ms), seeds and schemes are made off-thread, cached, and the next song's
  made ahead; only the ground animates (`GROUND_GLIDES`, read in `drawBehind`), since animating the theme
  recomposes the whole player. `ArtworkSeedTest`. Album/artist/playlist pages keep the animated theme.
- The foot is quiet peers (`PlayerActions`, `PlayerPeer`): *Lyrics*, *Zones*, *Queue*. Sleep timer, speed and
  bookmarks are in the song sheet (`Sheets.sleeping`, `pacing`, `marking`); only the countdown shows
  (`SleepReading`).
- **`SpeedSheet`** (`mobile.md`'s *Zones*): `speed_steps()` read by `Pacing.figure`, then *Pitch follows the
  speed*; sets the shown zone. Where `Snapshot.speed_held` names a `SpeedHold`, the sheet and button say why
  and the choice is kept for after.
- **`MarksSheet`** (loop and bookmarks, `mobile.md`'s *An A-B loop and the places kept in a song*):
  `set_loop_start`/`set_loop_end` with no moment (ends land where heard), `nudge_loop`, `bookmark_here`,
  `jump_to_bookmark`, rename (`NameBookmarkDialog`, blank clears) and forget. A song played in place keeps
  none. The seek bar draws the loop (`CommitSlider`'s `band`, `Looping.band`).
- **A live song shows `LiveMark` where the seek bar and its times stand** (`Unscrubbed`, the signal path under
  it), and so does any song not `seekable`, with its time heard. `Playing.seekableMs` is 0 then, so no key or
  skip seeks. It has no download, *Speed* or *Bookmarks*, and the mini-player no ring.
- **Signal path** is one line between the times (`SpecLine`, tag `signal-path`): `SignalWords.compact`,
  route icon, TalkBack says the route (`described`). Pressing opens `SignalPathSheet` (*Source*,
  *Processing* per stage in chain order, *Output*), which updates while open. With no path the line is
  `Track.quality` and opens nothing. Words are `signal_*` resources (`SignalWordsTest`).
- *Player background* strength (`backgroundStrength`, 0.7) and *Now Playing intensity*
  (`now-playing-intensity`, 0.5; `PlayerTone.top` in HCT, same as iOS) are in Appearance; strength 0 is
  uncoloured.

### Zones and renderers

- **The *Zones* sheet** (`ZonesSheet`, `PlayerZones`, `ZonePlan`): a row per zone (tap shows it) with *Hand
  the song over here*, *Rename*, *Remove* (not the first) and *Add a zone on <output>*.
- **A zone keeps its route id** (`OutputRoute.id`), not the device id, which Android reassigns:
  `bindRoutes` (`ZonePlan.deviceFor`) rebinds at `initialize` and on every device change. The *Audio output*
  page binds the shown zone (`select_zone_output`). Zones are re-read when `zone` or `zones_revision` moves,
  and every eighth tick while several (`ZonePlan.due`). The session, notification and widgets follow the
  shown zone, except as in *Several zones*.
- **Network renderers** (`upnp.md`'s *On the phones*): *Find renderers* (`renderers` preference, off;
  `NetworkRenderers.begin` applies it at `initialize` and never turns a search off), read every 2 s while
  open. Zones menu has *Play on a renderer* / *Play on this phone* (`ZonePlan.heardOn`). *Audio output*
  takes its zone off a renderer before binding a device.
- Added by address: `renderer-addresses` and `receiver-addresses` (Cast, `cast.md`) are kept and re-added at
  `begin`, listed with the switch off. *What renderers play* (`RendererFormatsDialog`) tries (`learn`, one at
  a time through `holding`, never the ordered worker, up to 90 s) and forgets (`forgetWhatItPlays`).
- **Multicast locks** (`resonate-renderers` and `resonate-catalog`, apart from sync's): renderers hold
  theirs only while searching in the foreground. **Every lock is a `MulticastHearing`**: it takes only what
  the engine `begin` named asks, and refuses after `stop`, so a late settle never retakes it
  (`MulticastHearingTest`).
- A song played in place holds a `WifiLock` (`StreamingWifi`, `resonate-streaming`, `WAKE_LOCK`) while
  playing or loading in any zone.
- **Catalog on the network** (*Audio output* page): *Offer the catalog on the network*
  (`CatalogOffering.share`, `share-catalog-on-network`, off) and *Name on the network* with *Rename*
  (`offer-name`, empty = *Resonate*). The catalog lock is held exactly while offering
  (`catalogSharedOnNetwork` read back), released at `stop`.

### The queue sheet

Devices that handed off, History, playing row and Up next, windowed (`QueueView.first`, `total`; a jump or
move adds `first`), with `queue_earlier`/`queue_more` rows.

- A drag uses `Reorder`: the drop is named against the list as it stands, beside the neighbour dropped next
  to (`namedMove`, `ReorderTest`), so a song ending mid-drag moves the dragged row; a dragged row that starts
  playing or goes ends the drag. `queueLanding(from, to)` adjusts for `move_in_queue` counting before the move.
- *Save queue as playlist* and *Clear* (asks first; keeps the playing song). A refused swipe restores the row
  (`UNREMOVED_AFTER_MS`).

### Home

`HomeScreen`, `HomeLeadSleeve.kt`, `HomeShelves.kt`, `HomeFeed`, `JumpBackIn.kt`, `ListeningGlance.kt`; iOS's
order (`ios.md`): lead, *Jump back in*, *Made for you*, *Recently added*, *Artists you play*, *Browse your
library*, *Your playlists*, *Your listening*, *Listen together*. An empty catalog shows *Welcome*
(`WelcomeWords`) then playlists and *Listen together*. Pull rescans and re-reads.

- **Lead** (`HomeLead.of`): the loaded song (*Playing now*/*Where you left off*, `home-resume`), else the
  last album, else a greeting title. `HoldAtItsHead` keeps the head in view.
- *Jump back in* is albums of the last 100 songs heard (`SONGS_READ`, `ALBUMS_KEPT` 8). *Browse*
  (`BrowsePlaces`, `browse-tile`) is Favourites, Recently added, Most played, Never heard, High resolution,
  Saved for later. A row shown from its start stays there when an item arrives (`rememberRowHeldAtItsHead`).
- *See all* opens the Library on that shelf and order (`LibraryOpening`, taken once from
  `LibraryFeatures.libraryOpening`).
- *Your listening* is a glance (`ListeningGlance`, `ListeningTrend`, words made at composition) opening
  Statistics. *Your devices* lists paired devices it may drive (`mayDrive`, `SyncDeviceScreen`).
- **One process-lived feed** (`HomeFeed`, keyed by `HomeMoment`: catalog revision and local day): three parts
  read concurrently on IO, each flow set only when it moved, one read at a time, the moment kept only when all
  succeed. Asked on resume, `catalogChanges`, player collapse and pull.

### Library

A pager of Songs, Albums, Artists, Playlists with no app bar (`LibraryHeader.kt`).

- `LibraryMasthead` names the shelves (`Role.Tab`, never moves). `LibraryBand` holds what the shelf plays or
  makes, its facts line (`shelf-facts`) and a capsule of *Search*, *Arrange*, *More* (`LibraryTools`), riding
  away on scroll (`RidingBand`, `BandedShelf`).
- **A page with its own header takes the pinned scroll behaviour**: the collapsing one swallows upward
  scroll with no title bar (`ShelfScrollTest`).
- *Arrange* (`ArrangeMenu`) is orders (choosing the held order flips direction, `MenuEntry.Choice`), plus
  filters on Songs. Playlists is one grid led by *Favourites* (tag `favourites`), *Party* at the foot; pager
  and names show over an empty catalog, since playlists sync before any folder.
- A catalog read never shows a spinner over a held result, so rows and scroll survive reloads. Favourites and
  counts use the whole catalog, never the filtered page. A favourite write updates every holder in place
  (`setFavourite`). A playlist load is a spinner (`playlistLoading`); a failed read is `Loaded.Failed` with
  *Try again*, never an empty playlist. A failed first `refresh()` (`unread`) shows unreadable with retry,
  *Welcome* only after a successful read with no songs.

### Search

One page of library and online, as iOS's: library answers (`search_library`, 500, paged), then *Online* (five
songs, three albums and artists, each *See all*). A link shows only online; with online off a card turns
it on. Each online level keeps its scroll. Ten recent searches (`recent-searches`, never a link) unless
`remember-searches` is off, which clears them. `highlights` is asked once with the answer; `lit` draws
UTF-16 ranges.

- **Online is the ranked walk** (`mobile.md`; `BeyondSearch`, `walkBeyond`), asked 450 ms after typing
  (`asksBeyond`: online, long enough, no link). Each step is the whole answer so far, so it replaces the one
  shown. New words leave the walk, and it is ended however it stops. An answer that is whole with every source
  reached is kept for its spelling (`worthKeeping`), and the kept ones go when who answers changes
  (`whoAnswers`).
- `Beyond` is what the page shows: who is asked, who answered, each source not reached with *Try again*, or that
  nobody is asked, leading to the setting. Offered songs, albums and artists (`beyondLibrary`, `ui/search/`) play,
  queue, download and open the served pages; *See all* widens them in place. MusicBrainz's rows keep their own
  levels (`OnlineView.Found`).

### Artwork

- Asked at the size drawn: `ArtworkSizes.edgeFor` buckets (96 to 1024 px), `LibraryFeatures.artworkBitmap`
  decodes by picture and bucket into a 32 MiB `LruCache` (session JPEGs 16 MiB), so an album decodes one
  image. A cached bitmap draws on the first frame (`cachedArtwork`).
- A cover redraws when song, art revision, generation or the song's stamp moves (`ArtworkClock`,
  `art_changed_since`), so an enrichment refetches only that song.
- Bytes from the boundary (portraits, unheld sleeves, recognised covers) decode into a 16 MiB cache
  (`rememberPicture`), keyed by hash or release group.
- **An artist is drawn by the fetched portrait** (`ArtistPortrait`, `artist_portrait` of `artist_mbid`,
  `ArtistPortraits.drawn` falling back to a cover); `portraitGeneration` re-reads. Scrolling asks no service.
- Online results wear `online_cover`; `OnlineCovers` keeps 8 MiB, shares a request, remembers a miss, asks
  nothing offline.

### Collection pages

Album, artist, playlist, mix and favourites pages lead with the sleeve, count, length, *Play* and *Shuffle*.

- A mix's *Include suggestions* (`ExploreMixToggle`, Explore on) is one `Role.Switch` row under the buttons
  (`CollectionHeader`'s `below`) with the feed state as second line.
- Albums keep disc and track order. An artist page reads its profile through its own `ArtistViewModel` (never
  the shared `LibraryFeatures.artist`).
- **What the discography holds that the library lacks follows, greyed** (`mobile.md`):
  `learn_artist_discography`,
  then `learn_artist_songs` and `learn_artist_covers` until 0, re-reading after each batch; releases
  (`UnheldReleaseCard`, `UnheldReleaseSheet`) and songs (`NotHeldSongRow`). Missing album songs stand at
  their places (`album_songs_not_held`, `learn_album_songs`, `discsOf`, `AlbumRow`). Downloads go through
  `Downloads.request`; *Play*, *Shuffle*, summary and selection read only held songs; offline draws kept
  lists and asks nothing.
- A playlist cover is `MusicPlaylist.covers`: none is an icon tile, one to three the first picture, four a
  2x2 (`PlaylistCover`). *Add songs* opens a multi-song picker. Rows play from the position tapped
  (`Playback.play(tracks, index)`).

### Playlist files

`PlaylistFiles`: *Export playlist* writes `export_playlist`'s text (M3U8, PLS, XSPF), then asks where
(`CreateDocument`), deleting a half-written file. *Import playlist file* reads at most 8 MiB and a byte
off-thread (`import_playlist_file` refuses past 8 MiB). A dismissed picker says nothing.

### Queue removal undo

`QueueUndo` (`LibraryRepository.removeFromQueue`) keeps each row's place and *Undo* reinserts the runs
(`insert_in_queue`). It lapses once a row left behind is gone or another zone is shown, and is not offered
for a non-catalog song or an outside controller's removal. The queue sheet covers the shell's snackbar and
notice, so it shows both itself (`QueueSheetBody`, `QueueUndoOffer`, `queueSheetOpen`) and the shell
suppresses its own so TalkBack reads once.

### Multi-selection

Every song list uses one helper, `Selection<K>` (`Selection.kt`): `begin`, `toggle`, `selectAll`, `retain`
(drops rows that left), `picked` (list order), `row(key)`. A screen owns its `Selection`
(`rememberSelection`) because it swaps its top bar.

- The key is the track id, except where a song can repeat (`PlaylistEntry.key`, the queue's `rowKey`).
- Long press selects; toggling the last row off leaves selection. While selecting the row's *More* is hidden.
  A selected row draws a check, says `selected` and offers a TalkBack action *Select <title>*.
- `Page` (and the collection, search and queue headers) swap in `SongSelectionBar`: count (polite live
  region), clear (Back too), *Select all* of what the list shows, *Play*, *Add to playlist*, favourite
  toggle, and in *More* *Play next*, *Add to queue*, the list's removal (`SelectionRemoval`) and *Delete N
  songs* where every folder is writable (`songDeletable`, `DeleteSongsDialog`). Actions clear it; songs are
  re-read (`findTrack`) so favourite state is live.
- There is no batched favourite or removal at the boundary, so `setFavourites` and `removeAll` loop inside
  one worker request (playlist positions from the last, each against the revision the previous made).
- Home, Statistics and Identical songs do not select. The Library pager clears selection on page change.

### Lyrics

A `LazyColumn` of `LyricLine`s following the native `LyricFrame` (`mobile.md`'s *Lyrics*), computed only
while a pane is open (`watchLyrics`). A drag pauses following for five seconds with *Follow lyrics*; tapping a
timed line seeks. Blur is dropped with animations off or TalkBack exploring (`rememberCalm`). A pane with
no lyrics scrolls its empty state (`NoLyrics`) since large text makes it taller than the room;
`EmptyState` itself cannot scroll.

**The lyrics pane carries the *Sing along* switch** (`SingAlongSwitch`, `SingAlong.kt`, `LyricsPane`), one
`Role.Switch`. It reads the zone's `sing_along` from the snapshot and `ModelLyricsPresses` sends
`setSingAlong`. A `SingAlongRefusal` is said beneath (`sing_along_*` resources) while the switch stays
pressable, so it can be turned off. Kept per zone by the boundary (`mobile.md`).

### The equaliser page

One page, the phones' shared one (`EqualiserScreen`, `eq.md`'s *The phones*): the parametric curve, up to 32
bands, through core's `Profile` and the engine's `Equalisation` fallback. Which curve plays is the route's
business (below).

- Order: *Equaliser* switch and *Only for <output>*; the graph (`EqualiserGraph` in `EqualiserCard`, height
  `graphHeightDp`, labels in `GraphFrame.gutter`); band chips with *Add band* (`BandChips`); `BandCard`;
  *Preamp* with *Fit*; *Presets* chips; *Corrections* rows (`Screen.HeadphoneCorrection`, `Measurement`,
  `RoomCorrection`, `ListeningTest`, and `OutputCurves` only while another output keeps a curve). *Reset
  curve* is in the overflow, confirmed. Sub-pages have their own view models, so a measurement or listening
  test ends when left.
- **A drag starting on a handle edits; anywhere else it scrolls** (`Graph.kt`). A handle's hit area is 48 dp
  (`GraphFrame.held`, nearest on overlap). A move past 2 dp places it (`GraphFrame.placed`) as a draft
  (`hold`) with the range frozen; release commits; a synthetic cancel or lost gesture releases the draft.
  Nothing is added by tapping.
- **Every gesture has an accessibility equivalent**: each handle is a 48 dp node (`band-handle-N`) with
  custom actions for gain (`GAIN_STEP_DB`) and frequency (`HERTZ_STEP_OCTAVES`).
- The band card is the exact way in (`BandEditor.kt`, `Controls.kt`, `Entry.kt`): `MeasureControl`s with
  `CommitSlider`s (frequency and Q on `LogScale`); *Gain* is off for a filter with none. Pressing a value
  opens `ExactEntry`, with a ± button since a decimal keyboard may lack minus (`Measure.accepted`,
  `typedNumber`, `typedHertz`). *Add band* takes the widest gap (`freeHertz`); a band is always chosen while
  the curve has one (`chosenBand`).
- A preset (`equaliser_presets`) enables the equaliser and stores name and curve; boosted presets lower the
  preamp except Bass only. Editing clears the name. An empty curve shows ten octave handles (`editable`),
  creating bands only on a committed edit. An AutoEq or imported profile keeps its own filters.
- *Fit* sends the curve to `fitted_preamp` through the applied room correction (off-thread), and is off with
  no bands.
- **Any edit switches the equaliser on** (`withCurve`); only the switch turns it off; *Reset curve* leaves
  the switch alone. Edits show as a draft over the stored curve, so a rejected curve falls back.
- The graph is drawn at the stream rate (48 kHz with nothing open). The boundary validates the whole curve
  and sends only changed fields. ReplayGain, true-peak prevention, resampling and restoration use engine
  commands, never a platform equaliser beside the Rust chain.

### Playback page and sound storage

- **Settings › Sound › Playback** (`PlaybackScreen`) is the desktop's Playback category: *Carry the queue
  over* (`resume`), *How shuffle orders the queue* (`shuffle-style`, Smart) with `shuffle-spreads-artists`,
  `shuffle-spreads-albums`, `shuffle-fresh-first`, *A skip repeats the queue* (`skip-repeats-queue`) and
  *Previous restarts the song* (`previous-restarts`), all on by default, sent as `PlaybackPreferences`.
- **Sound settings live in app-private `playback` SharedPreferences** (named enum values, unknown falls back
  to native defaults), apart from the document schema; the curve is EqualizerAPO text under
  `equaliser-curve` (unreadable reads flat). The ordered worker restores them before allowing playback
  actions and commits completed gestures off-thread; sliders commit on release.

### Curves, setups and the output page

- **A curve may be kept per output** (`OutputRoutes.kt`, `OutputCurves.kt`). The route is
  `OutputRoute(id, name)`: the stream's device, else `getAudioDevicesForAttributes`'s for media.
  **The id is versioned** (`v1:<kind>:<which>`) and never an `AudioDeviceInfo.id`: `kind` merges both
  speakers and a headset on either Bluetooth profile; `which` is the Bluetooth address, else product name.
- `OutputWatch` (`initialize` to `stop`) tells `LibraryRepository.outputRouteChanged` on the ordered
  worker, which reads the bound curve (else shared), has `worn_output_setup` lay the setup over it
  (`mobile.md`'s *Setups of an output*) and sends what differs (`followRoute`), writing nothing; the setup's
  room goes through `roomWorn`. Each change describes outputs to the boundary (`describeOutputDevices`),
  which is how the signal path names routes.
- `PlaybackPreferencesStore` keeps `equaliser-curve-for.<id>`, `equaliser-curve-name-for.<id>` and
  `equaliser-route-names.<id>` beside the shared keys. While the output is bound every curve edit writes its
  curve. *Only for <output>* binds or unbinds; *Curves for other outputs* (`OutputCurvesScreen`) forgets
  with a notice. Switch and room correction stay one for all outputs, unless a named setup.
- **Setups** (*Setups of <output>*, `OutputScreen`): *Standard* and named radios, *Save as a new setup*,
  *Rename*, *Remove*. While a named setup is chosen, `updatePreferences` keeps changes in it
  (`keep_in_output_setup`, store written `standard_beside_a_setup`), room correction included
  (`roomKeptInSetup`). The name is listener text, drawn through `SuppliedText`.
- *Channels* (`channel-fold`: file's own, stereo, mono) and balance, swap and polarity (`balance`,
  `swap-channels`, `invert-polarity`) sit under the rate switch. The balance slider is `LeftToRight` with a
  centre detent; dragging previews (`previewBalance`) and settling commits (`commitBalance`);
  `BalanceHold`/`keepHeldBalance` writes a drag in progress into the setup it was dragged under before a
  route or setup change.

### Measurement, room correction and listening test

- **Measure with a microphone** (`MeasurementScreen`, `MeasurementViewModel`, `MeasurementAim.kt`): *Fit
  toward* (`measurement_offers` or a target file), *Fit a measurement…* (`readUpTo`, one byte past
  `bytes_at_most` so the boundary's refusal speaks). Fit runs through `fit_measurement` off-thread, commits
  as an import (`fitSentence`). One at a time. Rows draw before the offers arrive so nothing shifts.
- **The room sweep** (`SweepRecorder.kt`, `eq.md`): `Host.allowMicrophone` (refused offers *Open
  Settings*), pauses the engine (`pauseForRecording`), `measurement_sweep` at `measurement_rate_for`, plays
  through its own `AudioTrack` while `AudioRecord` (`UNPROCESSED` where supported) records, so the equaliser
  and room correction are bypassed. Both released in `finally`; *Stop* and leaving cancel. Optional
  *Microphone calibration* file; result committed as `Measured` via `fit_recorded_sweep`.
- **Room correction** (`RoomCorrectionScreen`, `RoomCorrectionState.kt`, `eq.md`): response staged in
  chunks (`begin_room_correction`, `stage_room_correction`, `finish_room_correction`, `abandon_room_correction`
  on failure), never held whole. A pair is read whole (64 MiB cap), `keep_binaural_room_correction`.
  `room-correction` and `room-correction-name` in `playback`; applied at start, a missing file turning it
  off with a notice. One operation at a time. With a response, *The speakers* (angle, elevation, head yaw;
  `speaker_limits`, `set_speaker_angle`, `set_speaker_elevation`, `set_head_yaw`; keys `speaker-angle`,
  `speaker-elevation`, `head-yaw`) is sent at start before the response is read.
- **Listening test** (`ListeningTestScreen`, `ListeningTestView.kt`, `eq.md`): tests the equaliser
  (stored curve) or a setting (`TestedSetting`, `Against`; restoration, resampler, dither;
  `beginSettingTest` off-thread, refusal on the banner). Leaving ends it (`endTest`).
- **The sleep timer is the engine's `Until`**; the UI keeps no timer, and it is not restored.

## Library tools

### Scanning

- Scans keep album artist, genre, date, track/disc numbers, depth, channels and tagged MusicBrainz ids.
  Embedded pictures precede the folder's cover/folder/front image (8 MiB cap); a matching-basename LRC is
  capped at 1 MiB. The boundary enforces its own bounds too (`keep_sidecar_lyrics`/`keep_lyric_text`
  `LyricsTooLarge`, `keep_folder_cover` 8 MiB, `recognise_heard` `ClipTooLong` past 30 s at 192 kHz). A bad
  companion does not refuse playable audio. A directory's cover crosses the boundary once.
- `refresh`/`reload` take `access` one 500-row page at a time (`pagedTracks`), so playback runs between
  pages; an overtaken reload stops at its next page.
- **A walk of pages is read from one index** (`pagedPinned`, `filteredFully`): later pages pass the first's
  revision to `filtered_page`, restarting only if the pin was let go (`PAGE_WALKS_AT_MOST`, 3). Saved
  searches walk the same way (`savedSearchFully`, `saved_search_walk`).
- Albums group by title and album artist, else tagged artist; a song's album opens by `album_key`.
- Grants are listed independently of the catalog, unavailable ones included. Removing access revokes after
  confirmation, leaves files alone and hides the tree's songs as withdrawn (`hide_songs_under`,
  `MusicDocuments.prefix`).

### Hiding vanished files

`LibraryFeatures.forgetMissing`, when the Activity comes forward (at most every 15 s, not during a scan) and
after a scan with no failed song.

- `hide_unlisted_songs` gets only the prefixes of readable folders, so an unreadable grant never hides, and
  the listing (`MusicDocuments.listed`, one query a directory). Only an unlisted song is opened, so
  `NotFound` still decides and a part-failed listing never hides wrongly.
- **A failed open is not proof of absence**: a dead provider, gone volume or unreachable subfolder fails
  alike. `openGranted` asks `MusicDocuments.presence` before `NotFound` (`DocumentPresence`: climb the tree
  toward its root; MediaStore `RowPresence.Absent`). Anything else, `SecurityException` and null descriptor
  included, is a refusal.
- A pass that hid songs re-reads the catalog and open playlist; the notice is a finding.

### Opened files

`OpenedFiles`: `ACTION_VIEW` of `content:` audio plays through `Playback`.

- **The Activity is exported, so refuse other schemes and any authority the app itself declares** before
  reading (`OpenedSources.mayOpen`).
- A document in a granted tree is indexed at the tree's URI and played in place (`OpenedNames.withinTree`).
- Otherwise copy: staged under `cache/opening` with a ceiling (`OpenedCopying.ceiling`, 4 GiB, keeping 1 GiB
  free), deduped byte for byte against kept copies (`OpenedNames.copiesOf`), else moved into `files/opened`
  under a safe name, indexed as `resonate-folder://local/<name>`. A copy that does not index is deleted. A
  temporary grant would not outlive the process.

### Share link

The song sheet's *Share link* (`shareLink`, `share_link` on IO, then `ACTION_SEND`).

### Playlists: saved searches, links, files

**A playlist is a list or a saved search, as on the desktop** (`saved_searches.rs`): a `playlists` row with a
`playlist_queries` row and no `playlist_rows`.

- `SavedSearch` is text (blank asks everything), a `SearchOrder` (the desktop's `SortOrder`s but `Album`,
  names A to Z), `descending`, optional cap (0 = none); `MusicPlaylist.search` is `None` for a list. A later
  build's order reads as `Relevance` and its code is kept (`kept_order`) unless the editor chooses another.
- **It is read when asked, never stored** (`playlist_tracks`, `export_playlist`, `songs`, `covers`) through
  `Searching::saved`, with the desktop's ordering rules (`SortOrder::InTune` via `Tuning::nearer`).
- `save_search` and `revise_search(id, revision, ...)` are one undo step (`NotASavedSearch`,
  `PlaylistChanged`, `DuplicatePlaylistName`), and a revision syncs as the desktop's `revise_query`. List
  edits refuse it with `NotAList`.
- Android saves from Search's Songs scope (`SavedSearchDialog`, `SavedSearchDraft`,
  `search_order_reads_descending`); its page shows *Saved search* and `SavedSearch.reading`, rows without
  swipe, handle or *Add songs*, and *Edit search*. *Add to playlist* lists lists only.

**A playlist pasted as a link is imported once or kept in step** (`playlist_links.rs`).
`playlist_link_service` (the boundary's `PlaylistLink::read`, so no host list in Kotlin) offers *Import once*
and *Keep in step* (`import_linked_playlist`); a song link keeps *Import as playlist*
(`import_matched_playlist`). A linked list shows `LinkedPlaylistWords.line` with refresh, and its menu
`keep_playlist_in_step`/`forget_playlist_link`. `refresh_linked_playlist` runs on the worker, one per
playlist (`claimRefresh`). While visible and online, `keepLinkedPlaylistsInStep` looks a minute after start,
then every ten minutes at `playlists_due_a_refresh` (six hours); a quiet refresh says nothing, a failure
once per message.

**A public profile is followed the same way** (`profile_links.rs`, `profile_link_service`, Deezer):
*Follow profile* or *Move to Resonate once* (`follow_profile`, one per link, `claimProfile`), reading Saved
for later and nudging downloads where an in-step playlist misses songs. The ten-minute loop follows
`profiles_due_a_refresh`. Library tools lists `profiles_followed` with *Stop following* (`unfollow_profile`;
playlists stay).

**Spotify** (`SpotifyScreen`, `SpotifyWords`; `mobile.md`'s *A Spotify account on a phone*): client ID and
refresh token encrypted (`ProviderAccountStore.readSpotify`), `configure_spotify` at start and change.
Sign-in opens the browser (`authorize_spotify`, `finish_spotify_authorization`, `Host.open`, cancellable).
*Follow the account*/*Move once* use `followProfile(spotify_account_link(), ...)`. A rotated token is written
after every read (`keepRenewedSpotifyToken`). *Sign out* clears it and calls `sign_out_of_spotify`. Not seen
on a device whether a backgrounded process hears the browser (`docs/BLOCKED.md`).

**Playlist files** (`playlist_files.rs`): `import_playlist_file(bytes, name)` decodes through
`text::decoded`, reads M3U/PLS/XSPF with `read_sheet`, matches by file name (ties by shared trailing folders,
else unmatched); name from the sheet or stem, numbered if taken, one transaction and undo step
(`PlaylistFileEmpty`, `PlaylistFileTooLarge` past 8 MiB, `NoLocalMatches`). `export_playlist` writes paths
relative to the folder without the root id. `playlist_file_extensions()` is what iOS's `Info.plist`
declares.

### Filters, suggestions, statistics

- Filters combine text, folded artist/genre/album, minimum rate/depth, favourites, unplayed, with seven
  stable orders off the search index.
- Suggestions are the desktop's lists (`suggested_lists`, `mobile.md`'s *Made for you*), turning daily. Home
  shows up to twelve (`SuggestedLists.onHome`, `SuggestionReason.icon`); `SuggestionsScreen` lists all.
  `Screen.Suggested` carries plain values (`SuggestedSearch`, so a restored stack needs no catalog),
  `saved_search_walk`, `measure_saved_search`, and *Keep as a playlist that fills itself*
  (`keep_search_as_playlist`, idempotent). The four filter `Mix`es are also browse tiles.
- `Listening` counts heard time, not seek position, with the half-track or four-minute threshold. Document
  playlists keep repeated songs, revision-check position edits, undo in session, and invent no paths.
- `listening_detail(days, limit, time_zone, utc_offset_seconds)` (`catalog_extras.rs`) gives top albums and
  artists (at most `MOST_LISTENED_AT_MOST`) and counted listens per day, cut at the caller's local midnight
  (`library.md`'s *A day is the listener's*), at most `DAYS_SHOWN_AT_MOST`, excluding hidden songs and
  uncounted listens. `library_breakdown()` gives top eight formats, rates, genres, decades;
  `statistics(days)` the top 25 songs. The page leads with *Time listening* (`FigureCell`, `Figures`);
  Wrapped opens from `wrapped-open`.

### Lyrics, analysis, inspector

- Lyrics prefer saved embedded/sidecar text, fetch LRCLIB and Better Lyrics (`online.md`) only online, and
  keep a richer saved sheet over a poorer or failed refresh. The frame is `read_at`, `active`, `wipes`.
- **A lookup that throws is not retried by itself** (`lyricsUnread`, *Try again*). The frame is computed by
  `followLyrics`, outside `access`, every 33 ms only while a pane is open, forward, playing and synced
  (`keptLyricFrame`, else `lyricFrame`, at the `Place` clock).
- Analysis is the shared whole-track pass (waveform, spectrum, lossless verdict, LUFS, DR, true peak,
  clipping, bit use); eight results cached, invalidated on rescan; a `Watch` cancels. The visualiser
  subscribes only while visible, never involving Kotlin in the callback.
- The inspector probes the original document (`InspectorState`, *Try again* on failure). *Feel* is shown only
  for figures heard (`feelDetails`, `feelMetrics`, `SongFeel.isHeard`), never a blank row. The analysis pane
  shows the pass only for its song (`analysisTrack`).

### Tag writing

Tags are written through the desktop's writer on a copy of the document, then the document is replaced
(`tagging.rs`, `rewriting.rs`, `library.md`'s *Writing the catalog back into the files*). `edit_tags` takes
`SongFile`s (URI and path): iOS passes the resolved path; Android passes one only for a copy in
`files/opened` (`TagFiles.songFile`) and an empty path for SAF/MediaStore, which the boundary stages.

- **The document is replaced only by bytes read back whole.** Each stage under `tag-staging` holds a
  `writer::Held` lock (the sweeper removes only folders with a dead writer and no `pending` record), an
  `original/` and `working/` copy.
- Order: copy to `working/`, plan (`planned`; unchanged ends having written nothing), `set_aside` the
  original with CRC-32, write and read back with `FileTags`, `pend` the `pending` record (`1`, CRC hex, URI;
  synced), then `put_back` through `rewrite_document(uri)` opened `"wt"` (truncates at once), re-read and
  CRC-compared. Only then is the record removed (`Stage::settled`), the row updated, the analysis dropped
  and undo kept, so **the row never claims tags the file does not hold**.
- A failure after the record reads the document: if it still holds the original it is a failed song;
  else the original is written back and verified.
- **An original that cannot be written back is never deleted**: the stage is moved to `tag-unrestored/`
  (`kept_aside`) or stays; `TagsUnrestored` names it.
- **A pending record puts its original back before anything else is written** (`put_back_pending` at
  `rewrite_documents_with` and before every document edit; claimed with `Held::taken_over`, so a live
  rewrite is untouched). A document with an unrestorable record refuses edits. Other record forms and files
  an older release left loose in `tag-unrestored/` are not touched.
- A song costs up to three copies on app storage; a full disk fails as `CopiedAside` before anything is
  touched.
- **MediaStore rows the app does not own need consent**: `TagEditing` probes with a read-write descriptor
  (never `"w"`) and asks `Host.confirmWrite` (`createWriteRequest`) once per batch. Use the row's audio URI
  (`TagFiles.writeUri`): a Files URI is refused as not media. Refusals are reported (`WriteConsent`).
- `rewrite_documents_with(rewriting)` is a separate export Android calls once (`DocumentRewrites`); without it
  a pathless song is `TagsUnwritable`; iOS never calls it. The one `unsafe` descriptor transfer is
  `documents::owned`.
- A file changed externally mid-way is overwritten; a scan during replacement may fail that song once.
- `SongTags` is eleven text fields (`EDITABLE`), `None` leaves, blank clears, numbers above zero
  (`TagNumber`); only differing fields are written. Unwritable formats are `TagsUnwritable`
  (`tags_writable`). Each call is one undo step (last `UNDO_STEPS_KEPT`, 16); `undo_tags` writes back through
  the same route, and a song it left out is requeued.
- **The sheet** (`TagEditor.kt`, `TagEditing`, iOS's): *Edit tags* where kind and folder are writable
  (`songDeletable`), *Edit album tags* on albums. Several songs hide title and number and show *Mixed*
  (500 read). *Save* sends only moved fields (`TagDiff`, shared arithmetic with Swift); unsaved edits veto
  closing. Library tools offers *Undo tag edit*.

### Deleting and identical songs

- **The front end removes the file, then `forget_deleted_songs`** drops queue rows, steps playlist revisions
  and deletes the row with everything referring to it; keys go into `songs_deleted` in the same transaction
  so a follow never refetches (`sync.md`).
- **Only a confirmed absence settles a deletion** (`confirmed_gone`, `NotFound` only), for both this and
  `fold_identical_songs`. A document that opens or is refused keeps its row. A document that opens again
  (a sync refetched it onto the same URI meanwhile) is not forgotten.
- Deleted queue rows leave holes in `queue.position`, so the saved place is read by position
  (`place_among_rows`).
- `identical_songs()` finds byte-identical files (grouped by size, then `identical_among`, confirmed byte for
  byte), keeping the playing copy, else `kept_first`. **Rows opening one file are never copies**
  (`one_row_a_file`), or deleting one would take the only file.
- **A copy is removed only after `confirm_identical_copy(kept, copy)`** reopens both: the kept and copy are
  regular files, inodes differ (`proven_apart_from` reads the inode alone, since Android's FUSE reports the
  lower inode under another device), and the bytes are equal through those descriptors. Refused copies stay.
- `fold_identical_songs` hands favourite, playlist rows, listens, lyrics and studies to the kept one.
- **Android** (`SongDeletion`): *Delete song* and *Identical songs*; `MusicDocuments.delete` (SAF,
  MediaStore, opened copy); only files that went are forgotten. MediaStore `SecurityException`s are asked
  once with `createDeleteRequest` on the audio URI. **A MediaStore delete removing no row settles only when a
  query finds none** (`MediaStoreRemoval.settled`, `RowPresence.Absent`; unknown keeps the file).

### Manage storage and re-compression

`StorageScreen`, `Recompressing.kt` (`mobile.md`). Settings › Library and Library tools.

- `largest_songs` paged 100 by `SizedSongAfter` (`SizedPages`), re-read on `catalogChanges` at most every 2 s.
  Menu: *Re-compress* (a writable FLAC), *Delete from this phone* / *every device* (`DeleteSongsDialog`,
  `SongDeletion`; with sync off the deletion waits in `songs_deleted_everywhere`).
- One ceiling (`RecompressTo`, `recompress-to`, *Lossless only* default). *Re-compress every FLAC* asks,
  then runs largest first with *Stop*.
- `Recompressing` is one per process, one run at a time, asking write consent once, holding
  `LibraryRepository.afterScans` per song. `recompress_song`; a `KeptOriginal` says why.
- **A stage is written over the document only once the original is set aside** (`StageWriting`,
  `WrittenDocuments`): copy to `files/recompress-aside`, write through `"wt"`, sync, `song_recompressed`
  with the modified time; a short write or refusal restores from aside (`forget_recompress_stage` for a
  stage not taken). **Nothing sweeps `recompress-aside`**: it may hold the only copy. *Stop* is never heard
  mid-write (`NonCancellable`).

### Higher quality versions

A plain playlist's menu opens `HigherVersionsSheet` (`mobile.md`): `higher_versions_of`, ticks
(`HigherVersions.ticked`), `keepHigherVersions` then downloads queued (`downloadVersions`). Nothing is
deleted, so no consent.

### Organising a folder

**A folder is organised by the desktop's layout, its files moved by the front end** (`organising.rs`).
`plan_organise(folder, layout, only)` parses `resonate_library::Layout`
(`LayoutUnreadable`, `organise_layout_problem`, `default_organise_layout`, `upgraded_organise_layout` for
old brackets) and renders unhidden documents. Outcomes: `unplaced`, `unchanged`, `taken`, or `FiledSong`.
`only` files a subset while others hold their places; `songs_arrived_under` names only songs added since a
moment, none on a folder's first scan.

- The front end moves files and reports one `documents_moved`: URIs rewritten in one transaction (ids,
  favourites, plays and lyrics stay), `Command::Relocate` sent to every zone (`Engine::follow_the_moves`), a
  followed party's seat stamps included (`party.md`), then saved. A destination a row still holds merges the
  same song, else hides it under `resonate-displaced:<id>`.
- A `content:` folder plans beneath `<folder>%2F`, since SAF encodes the slash (`within_of`).
- **Android** (`OrganiseScreen`, `FolderOrganising`, `FolderFiling`; writable trees, never Downloads):
  layout `organise-pattern` (`KeptLayout` reads the older `organise-layout`), preview 300 ms after typing
  (`MusicDocuments.rootDocument`; a plan stands only for its layout), confirmed *Organise*. It holds
  `afterScans`, moves over `DocumentTree` (`SafTree`, fake-tested by `FolderFilingTest`): case-insensitive
  folders, refuses outside the root or existing destinations, moves a same-stem `.lrc`, removes only empty
  folders it emptied, builds the new URI from the provider's id. *Put files back* lasts the session.
- **Organise new songs as they arrive** (`organise-new-songs`, off; `filesWhatArrivesIn`): scan, download and
  sync-landing paths (`fileWhatArrivedNow`, `fileWhatArrived`), holding back the missing-song pass; moves are
  not kept for undo; the notice is a finding unless a move failed.

## Searching the documents

`search.rs` holds every document row in memory, folded through `folded_letters` (the desktop's fold).
Lyrics' `text` is folded with stamps stripped (never a Lyricsfile document). The index sits behind
`Services::searching`, rebuilt once `Catalog::revision` moves; lyrics are a separate map read only for a
`lyrics:` word and rebuilt when the table's count, `asked` sum or text length moves (outside the update
hook).

- **`Search::read` is the desktop's whole grammar**: every clause holds, any order; a bare word's pieces
  begin words of title, artist, album artist, album or genre, never lyrics. `title:`, `artist:`, `album:`,
  `genre:`, `lyrics:`, `albumartist:` scope; quotes ask a whole-word run; `:=` a whole name; `-` denies;
  `or` alternates. `composer:`, `label:`, `catalogue:` (`catalog:`, `catno:`) narrow only, never rank or match
  inside a word, and `label:`/`catalogue:` are album facts (`AlbumGroup`). `did_you_mean` corrects
  `composer:` and `label:`, never `catalogue:`.
- `year:`, `length:`, `rate:`, `depth:`, `codec:`, `plays:` (`@` windows), `played:`, `is:` and `added:` as on
  the desktop. `is:fake`/`suspect` read `studies` apart from the index (`Studied`), so a study written without
  a revision move is still seen. `is:misnamed` is `studies.agreement` = `disagrees` (unrecognised is not
  misnamed). `is:hidden` holds nothing. Text reading nothing matches nothing. A lone undenied word of three
  or more letters matches inside words, ranked last.
- Ranking takes each word's best fit, the worst deciding (whole name, prefix, whole word, word prefix,
  inside), whole-name-in-any-order lifting; ties by column, favourite, plays, folded title, id.
- `search_library` answers a `LibrarySearch` (tracks to at most 500, full count, albums and artists, chips,
  completions, `did_you_mean` only when nothing matched); `search_tracks` pages; `highlights` is in UTF-16.
- **Albums group in Rust** (`albums_of`, the desktop's `grouping_keys`): folded title plus album artist else
  artist, then keys meeting in a release id or one title and sleeve (`sleeve_of`, disc folders answering
  their parent, loose root songs none) merge; differing owners make *Various artists*, never linked.
  `album(key)` and `album_tracks` take the key back; `album_key()` gives it for one song. Artists group by
  folded name including collaborations (`KnownArtists::credited`). `artist_tracks("")` is the *Unknown
  artist* group only. `filtered_tracks` uses the same index, grammar and folding.

## Online and downloads

Online starts enabled; Settings persists an explicit offline choice. One paced `Online` client serves
MusicBrainz, covers, portraits, lyrics, AutoEq, recognition and scrobbling.

### Enrichment

The desktop's pass on the document catalog (`enrichment.rs`), weighed by `resonate-library`'s own strict
rules, never a copy. `start_enrichment(EnrichmentOptions { refresh, at_most })` runs on `resonate-enrich`
over the client's yielding twin, false while offline or running.

- Order: albums (release lookup and cover per album key, asked where no picture or under
  `A_SMALL_COVER_BELOW`), songs (ISRC, recording id, strict search; `learned` fills empty identities only and
  never moves the album key), artists. `resonate-enrich-pictures` and `resonate-enrich-lyrics` work beside
  it; a richer sheet is kept (`KeptLyrics::richer_of`). `look_again_for_covers` also walks step 37's marker
  once.
- Backoff is the library's `due_again` and `WAITS`; `REFUSALS_THAT_END_A_PASS` in a row ends it.
  `enrichment_status` names how it stopped (`EnrichmentStop`). The `enrichment` mark goes when the pass
  finishes or is stopped; one ended by the reference, network, closing or `pause_enrichment` (background) is
  carried on.
- **A download is looked up first** (newest first, across lookups, lyrics and studies);
  `index_download` seeks it, and a download landing while workers finish gets its cover in the same pass.
- `seek_enrichment(track)` lifts a song; `enrich_track` forces one row's asks. `match_local_song` is the
  want's `local_match`.
- **`refresh_track` (*Clear and fetch again*, `refreshing.rs`)** corrects a wrong match: refused offline or
  metered before clearing, reads the file's tags first (unreadable: refused, match kept), then
  `forget_what_was_fetched` restores the file's own `CarriedIds`, clears clocks and the album's match
  (`album_art`, `release_songs`, other songs' matched ids, re-read at once or by the next scan). Fetched
  lyrics, artist profile and the file's picture stay. One runs at a time with the lookup (`enriching`).
- `artwork` answers the song's picture, else the album's (or the better one); no per-song copy.
  `art_changed_since` names changes. `artist_information` fetches only where none is kept.
  `ask_again_for_covers` also re-asks albums that never matched.
- Automatic lookup defaults on, *Only on Wi-Fi* off. Initialization, scans and new arrivals start a pass
  only when allowed; a metered switch stops a Wi-Fi-only one. Explicit refresh confirms the count and offers
  Stop. Kotlin polls progress every 2 s while visible. The controller awaits the engine before taking its
  mutex, and repeated foreground notes do nothing (the first Activity start can precede the engine).

### The pass studies and recognises beside it

Only with an AcoustID key (`EnrichmentOptions::acoustid_key`); **a blank key decodes nothing**, so a
keyless phone never decodes its library in the background.

- One `resonate-study` thread over `tracks_to_hear`: visible documents lacking `studies.agreement`, and those
  whose print has no `recognised` under this `JUDGED_UNDER` (all under `refresh`), downloads first. It first
  measures missing bands (`measure_the_unmeasured`) and feels (`feel_the_unfelt`, `FELT_UNDER`).
- A kept print is not decoded again; else `resonate_analysis::study`, stoppable within a decode, on the
  background crew unless `hurried` (`analysis.md`), kept with `keep_studied`. Recognition shares
  `recognised_through` with `recognise_track` and keeps `agreement`, so a song is asked once until its file
  changes. A refusal stamps nothing; `RECOGNITIONS_REFUSED_BEFORE_GIVING_UP` in a row or an unreachable
  service ends recognition only.
- **A file that will not decode is noted in `unstudied`** until its `size`/`modified` or `JUDGED_UNDER` moves
  or `refresh`; a stopped study or an out-of-reach file is retried.
- The pass is `running` until the study finishes, under the same online and network gates.

### Folders and deliveries

- A tree holding or inside a granted one is refused (`OpenedNames.treesOverlap`): one file under two URIs
  could be deleted as its own copy.
- The chooser starts at Music. Android refuses the storage root and Downloads as tree grants; *Use Downloads*
  goes through MediaStore instead. New deliveries insert a pending Downloads row under `Download/`, pass its
  descriptor through validation and publish; duplicates get their own files; cleanup deletes only the
  journalled new row. Sync uses Downloads only when explicitly chosen.

### Search online, recognition and accounts

- Search covers songs, albums, artists, releases and their tracks; shared links use the library's resolvers.
  Imports create one playlist in one undo step, uncoded matches must be unique. Saved-for-later recordings
  persist independently of files, deduplicated by recording id or folded identity.
- Recognition from Analysis is explicit (AcoustID print, else `ByEar` Shazam signature). Candidates are
  shown, **never written as a guess**.
- **Listen** (`Listening`, `ListenPlan`, `ListenSheet`; header ear and Library tools): records at once
  (`Microphone`, 12 s mono float 44.1 kHz, `Host.allowMicrophone`, playback paused) into
  `recognise_heard(samples, rate, audd_token)` (`listening.rs`; Shazam, then AudD with a token;
  `HeardAnswer` `Named`/`Missed`/`Silent`/`Unreached`). `ListenPlan.after` retries a miss or silence three
  times; *Keep listening* repeats after 20 s. `audd-token` is kept encrypted; blank asks Shazam only.
- AutoEq and pasted EqualizerAPO/GraphicEQ profiles use the shared parser, every filter kept
  (`EqualiserImport`), into the curve in use.
- ListenBrainz and Last.fm are opt-in and submit counted local listens in the service's batch size
  (`Scrobbler::at_once`) through the library's `told_chunk`: a listen without title or artist is skipped, a
  refused batch is resent one by one, and each durable mark moves past told or skipped listens only.
- History is included only when asked. Last.fm sign-in is its own page (`authorize_lastfm`,
  `finish_lastfm_authorization`, cancellable). `tell_loves(account)` (`loves.rs`, both phones' 30 s loop) tells
  loves and take-backs (`loves_told`, `LOVES_TOLD_AT_ONCE`; `refused_for_good` is noted told, other failures
  wait).
- *Headphone correction* (`HeadphoneCorrectionScreen`) searches AutoEq and applies (confirmed), and *Import a
  profile* takes pasted text (`importSentence`).
- *Listening history* (`mobile.md`): keep-for span (`historySpansOffered`, shorter confirmed,
  `history-kept-days`, `ageHistory`), export (`listens.jsonl`, octet-stream so no provider renames it, `"wt"`,
  `exportHistory`), import file or ListenBrainz/Last.fm (`importHistory`), one at a time (`historyBusy`).

### Song versions, share, credentials

- **Find another version** (`VersionsSheet`; `mobile.md`'s *Another version of a song*): binds served accounts
  first (`LibraryFeatures.served.bind` on IO, as every `serve_from` caller, since it takes a lock),
  `find_versions`; a held version is `choose_version` then play; a served one is queued for download and
  plays once landed. *Variants* (`VariantsSheet`, `variants_of`, `choose_variant`).
- `share_link(id)` (`sharing.rs`) is the desktop's share over a row, `None` without a service or recording.
- Monochrome, hifi-api, Subsonic and TIDAL use the existing provider matching and delivery. **Credentials and
  recognition keys are AES-GCM encrypted under Android Keystore.** TIDAL device sign-in saves the renewed
  refresh token.
- `LibraryFeatures`' background tasks share a `CoroutineExceptionHandler`, and `Resonate.attempt` catches
  every native failure, `LinkageError` included, so a screen never waits for ever.

### The copy of MusicBrainz

`MusicbrainzCopyScreen` (`Setting.MUSICBRAINZ_COPY`; `mobile.md`'s *A copy of MusicBrainz fetched from a
desktop*): state, export date and size, a determinate progress bar read once a second only while receiving
(`MUSICBRAINZ_COPY_READ_EVERY_MS`, through `holding`). *Fetch a copy from my other devices* is
`SyncConfig.musicbrainz_copy` (`sync-musicbrainz-copy-chosen`, on); removing it saves the switch off so it is
not refetched (`afterMusicbrainzCopyRemoved`). Device sync links to the page rather than a second switch.

### Deleting from every device and device sync settings

- While sync is on, the song sheet and selection bar offer *Delete from every device*
  (`forget_songs_deleted_everywhere`). `pollSync` takes `take_deletions_from_other_devices()` and removes
  deletable ones without asking (a MediaStore file awaiting consent stays). *Let my other devices delete
  songs here* (`sync-deletions-from-others`, on).
- *STUN server* (`sync-stun`) and *Server certificate* (`sync_keep_certificate`, bounded) are hidden under
  *This network only* (`mobile.md`'s *Reaching a private server*).

### Download accounts

- **Accounts are a list** (`ProviderAccountBook`, `ProviderAccountRecords`, `ProviderAccountStore`): any
  number of Monochrome, hifi-api, Subsonic and Jellyfin, and at most one TIDAL (the boundary returns one
  renewed token, `refreshed_tidal_token`) and one Apple Music. Asked when on and `Readiness` says ready.
- **Providers are asked in the listener's order** (`provider-order` in `library-features`, `KeptOrders`; none kept
  is the built-in one). It is given at start before any account (`giveOrders`) and again with the accounts
  (`handOver`), and moved by `provider_order_moved`, so the boundary holds the arithmetic.
- Stored form is version 2 in `provider-accounts` (`accounts-version`, `accounts-ids`, per-id keys; secrets
  sealed). Each write replaces all `account-` keys in one commit. The first read migrates the single-account
  store without opening sealed values; an empty store starts with hosted Monochrome. All changes go through
  `ProviderAccountStore.change` under one lock, renewed tokens included.
- Settings › Download sources leads with every provider ranked (`RankedRow`: dragged by its handle, or *Move up*
  and *Move down* for TalkBack). Each says what it is used for; pressing it chooses (`ServiceUse`: both, stream,
  download, nothing; kept as `service-roles`, `KeptServiceRoles`, off entries only), or opens its sign-in where it
  is not set up. The accounts follow, each with a page (`Screen.ProviderAccount`); *Ask the hosted services* is
  one switch. A renewed token updates only its field in a typed-in draft.
- *Search beyond your library* (`SearchingScreen.kt`, `search-order`) ranks who a search asks the same way, with
  add, remove and the original order. Kept empty means nobody is asked; never kept leaves the boundary's default.
- **Apple Music's session is the boundary's, never the phone's store** (`AppleMusicAccount`, `mobile.md`). The book
  keeps an empty account only as its place and switch, and `appleMusicSignedIn`, read at start, makes it ready or
  `SIGNED_OUT`. Signing in adds it, signing out takes it away (`appleMusicSettled`).
- **The Apple ID and password live in the page's view model alone** (`AppleMusicTyped`, never saved state, no
  `toString`): the password goes as soon as the attempt answers, everything as the page is left, which cancels
  the attempt. Each attempt is numbered, so an answer to one left or superseded changes no step. A refusal that
  leaves the code standing keeps the code step; the refusal's sentence is the boundary's.

### Download jobs

Downloads (`downloads.rs`): `begin_download`, `find_download(job, accounts)` (`Providers::first`, fall back on
`Gone` or refusal), `download_offer(job, descriptor)`, `index_download(job, uri, name)`.

- `download_progress` (`DownloadPhase`); `cancel_download` is heard between provider answers, during open and
  between chunks; a cancel before find stays. At most 16 settled jobs.
- **An offer not taken in `OFFER_HELD_FOR` (2 min) is dropped** by a watchdog (`DownloadExpired`), so a
  front end that cannot create a document leaks nothing.
- Failures are typed errors whose message is shown (`NoProvider` through `DownloadCancelled`); the first
  provider failure is told before `NotFound`. A `WrongSong` delivery is declined for
  `REFUSALS_REMEMBERED_FOR` (30 days; `refused_offers`).
- **The queue** (`DownloadQueue`, `DownloadPlan`): at most `AT_ONCE` (2) run, claimed in one update; one
  foreground service is waited for (10 s, `SERVICE_STARTS_WITHIN_MS`); a running job cancels as
  `cancelling`. The service clears `transferServiceRunning` before stopping.
- Each created document is journalled (`unfinished-downloads`) until done. `recover` reads `song_uris` first
  and deletes only a journalled document the catalog lacks; an indexed one is published, and the "created"
  handle is dropped once `index_download` returns. The sync landing's `unfinished-sync-landing` settles the
  same way.
- *Remember this folder* (`download-folder`). Saved for later offers *Download N missing songs* and automatic
  downloads (`download-wants-automatically`, on): only while visible, online, unmetered, with a provider and a
  writable folder, waiting `next_wanted_due` (30 s to 30 min), `poll_wanted_due`, no repeat within 30 min.
- Only a fresh SAF document or pending row is written: URI journalled before streaming, 8 GiB cap, probe and
  duration checked (`LENGTHS_AGREE_WITHIN`) before insert; a failure deletes only that document. A delivery
  fills missing identity and names without writing tags, and stamps the want `offered_at`.

### A download that breaks off resumes

Both phones (`partials.rs`, `Downloads::under`). A resumable offer (Subsonic, Monochrome, keyed hifi-api;
TIDAL segments and remuxes stream straight in) is written to `download-partials/` and copied into the
document once whole.

- The partial is `<stem>.<crc of wanted_key>.resonate-part` with a `.resonate-note` (version 2: wanted key,
  `taken_from`, length, tag and date separately; a version 1 note is read by shape, else ignored). The job
  holds it under `Held::resumed`.
- `Opening::open_resuming` asks for a range only for the same offer with a strong tag (`If-Range`) or known
  length; a `200`, mismatched `Content-Range` or validators, or `412`/`416` restarts from byte 0. `Gone` or
  over 8 GiB deletes it; a short stream fails. Partials idle `STALE_AFTER` (7 days) with no writer are swept
  at open.

### Matching and ranking

- **`searched_songs` hands every recording to `resonate_library::ranked_songs` before any limit**; only then
  are twelve mapped to `SearchSong`. Cutting in service order dropped originals and let remixes lead.
- `SearchSong` carries release, group, artist id, disc, position and `held` (`local_match`); text and
  song-link searches keep one of alike takes (`A_LISTING_NAMED_ALIKE_MAY_DIFFER_BY`). A want's tries count
  as the desktop's `Want::due_at` (`RETRY_WAITS`, `POLL_AGAIN_AFTER`, `TRIES_BEFORE_GIVING_UP`).

### Newer versions of the app

**The sideloaded app says when a newer release is out** (`NewerReleases.kt`, `newer_release()` in
`updates.rs`, paced by `KeptRelease`, `online.md`'s *The latest release*: one ask a day). Nothing is asked
offline or while metered without *Look up on a metered connection*; a build naming no repository says it never
asks. *Check for updates* (`check-for-updates`, on) runs `ReleaseWatch` in the foreground, at once and every
six hours (`LOOKED_AT_AGAIN_EVERY_MS`). A newer release is told once a run and shown under Version
(`newer-release`), dismissible per version (`update-dismissed`). iOS reaches the call but shows nothing yet.

### New releases

**The phone looks for what held artists newly released** (`NewReleases.kt`, `NewReleasesShelf.kt`,
`mobile.md`'s *New releases*). `NewReleasesLook` rests without a timer when off, offline or backgrounded,
waits `FIRST_LOOK_MS` then `LOOKED_AT_EVERY_MS`, calling `look_for_new_releases` until `stopped`
(`NewReleases.mayLook`, `goesOn`). It notifies per release on the `new-releases` channel (tagged by release
group, so wanting or dismissing removes it), or one notice if not allowed. Switch `setting-new-releases`
(`new-releases`, on). Home shows not-held cover cards (`NewReleases.detailLinesAt`: never cut the day).

## Services played in place

**The Server page browses and plays every service that plays in place** (Subsonic, Jellyfin or Emby, TIDAL,
Apple Music, Resonate server, hifi-api, Monochrome; `mobile.md`'s *Services played in place*; `Served.kt`,
`ui/server/`).

- `Served` derives `ServedFrom` from download accounts (`ProviderAccountBook.asked`), online, *Ask the
  hosted services*, roles and order; none while offline. `serve` runs `configure_service_roles`,
  `configure_provider_order` and `serve_from` under one lock, then reads what Settings draws (`RankedServices`);
  each browse binds again first (`Resonate.asked`).
- **Radio** (`RadioScreens.kt`) is a row of the Server page where the chosen service has one (`ServedService.radio`):
  `Screen.Radio` shelves live channels, stations and shows, `Screen.Station` is one under its cover with *Play*
  (`play_station`) and a station of songs lists what comes. Both say when they cannot be reached and try again.
  *Start a station* is in a served song's or artist's menu and the player's song sheet where
  `starts_a_station` says so.
- It is a Settings page (`Setting.SERVER`, `Screen.Server`), listed only while serving; when the last service
  goes the stacks are cut at the first served page (`Navigator.leave`, `Screen.isServed`).
- One service at a time (`FilterChip`s, `ServerViewModel.chosenService`). `served_first_page` and
  `served_search`; `Screen.ServedArtist`/`ServedAlbum` are `CollectionPage`s over `Loaded` (`servedRead`);
  Monochrome and keyed Resonate are searched for songs only.
- A service not allowed to stream lists its songs unpressable (`playSongsOf`). Albums and artists expand
  (`served_song_uris`) off the ordered worker.
- **A served song plays through the controller as a library one** (`Playback.playServed`, media id = uri,
  `BrowseIds.queueSongOf`, `load_songs`).
- **A served row has id 0** (`Track.served`, one of `SERVED_SCHEMES`). Everything keyed by id uses
  `Track.pictureKey`/`rowKey`; `findTrack(0)` is nothing. Covers come from `Served.bitmap` (24 MiB cache,
  failures remembered until accounts move), which the notification and widgets show too. Its song sheet
  offers only the player's entries and *Remove from queue*; lyrics button and title links are off, the heart
  is on only where the service marks favourites, and *Save queue as playlist* leaves served rows out.
- **A party's streamed row** is id 0 with `party:<row>.<ext>` (`Track.streamed`), keyed the same way; covers
  via `streamed_cover` (a failure not remembered); lyrics by `Track.lyricsKey` (`StreamedKey`).
- A served song is counted and starred (`favour_served_song`, reverted with a notice on failure;
  `marksFavouritesOf`).

## Device sync

`sync.rs` bridges `resonate-sync` (`sync.md`): `DocumentCatalog` implements its `Catalog`; `MobilePlayer`
holds at most one `Sync`, started and stopped whole, stopped first at `shutdown`. Ledger `sync.sqlite` and
`sync-staging` sit beside `documents.sqlite`.

### Pairing and settings

- **A pairing code is kept before anything can offer it.** `sync_start` never mints: a blank key with sync on
  is `Error::NoPairingCode`, an unreadable one `SyncOp::ReadCode`, both before the running group is left.
- Kotlin mints (`sync_new_code`) and writes the code first (`SyncSettingsKeeping`, `writeSync`). A write that
  fails hands nothing on (`SyncSettingsTrouble.CODE_UNKEPT`, retried by `keepSyncCodeAgain`).
- The code is encrypted beside the accounts; other choices are plain preferences.
- **A typed code is read before it replaces anything** (`joinSync`, `SyncPairing.joining`,
  `sync_code_spelled`).
- **A start that fails is told** (`SyncStanding::Failed`, `sync_retry`; `SyncStanding.runs` treats it as off).
- **A settings read that throws leaves sync unset**, never a blank key (which would mint a new group over the
  kept one); retried each foreground (`readSyncAgain`). A lost key is started over only by the listener
  (`sync_start_over`, `startSyncOver`, `forgetSyncKey`), warning that every device must be paired again.
- Sync is on unless off and runs only with online, unless *Only this network* (`nearby_only`,
  `Server::Nowhere`, works offline; `sync-nearby-only` off).
- **A setting is kept, shown, then applied, in order** (`SyncSettingsKeeping`: `ask`, `keepAsked`,
  `changeSync`; `applying` and `serving` mutex; passed generations skip). A failed write moves nothing
  (`SyncSettingsUnsaved`). The store is read once; reading, minting and keeping share one lock.

### The catalog

- A song is found by recording id, else folded artist, title, album when named and length within 2 s (desktop
  rule), from an index rebuilt on the catalog revision (an update hook over `documents`, playlist tables,
  `received`, listen inserts and deletes).
- Phones keep saved queries (`keeps_queries`): `playlists` lists only those without a query row, `queries`
  the rest; `write_query` refuses an unreadable reading code and keeps an unknown sort code as is. A synced
  write bumps `playlists.revision`, so older undo is refused.
- Only this device's counted listens are offered (newest after 15 minutes); others are `elsewhere = 1`,
  counted, never scrobbled. Holding size is 0; songs are served by the `content` descriptor.

### Landing a song from another device

Rust cannot write through SAF: `land` moves the staged file into `sync-received`, notes it in `received`
and answers landed (`mobile.md`'s *A received file is always owned*). A waiting song counts as held.

- **A song landed is held by what was asked for**: `note_received_as` records the keys in `songs_received`,
  and `holds`, `open`, playlist writes, favourites, listens and lyrics resolve through it, so a file whose
  tags disagree is not refetched on every follow.
- **Every row a recording resolves to is weighed**; a row holds unless its document reads `NotFound`.
  Refused, out of reach or withdrawn is held, so a card away never triggers a refetch.
- **A song is known by its file**: `land` probes it and, where a visible document or waiting song is the same
  file, records the keys (`received_also`) and lands nothing. Landing is one transaction; `sync_received`
  first drops a waiting song already held, so a kill never lands it twice. `sync_receive` does not recheck
  (the phone creates the destination first).
- **A copy already standing is the song** (as the desktop's `Landed::Standing`): `sync_standing_folders(id,
  layout)` renders candidate parent folders from the file's tags (`standing::folders_filed_in`: this phone's
  layout, paired devices' layouts, `DEFAULT_LAYOUT`, both namings; never a tree walk); then
  `sync_receive_standing` weighs root documents named alike (NFC) and filed ones by name or extension
  (at most `FILED_COPIES_WEIGHED_AT_MOST`), byte for byte or by packet digest. So a reinstall that kept the
  files lands nothing beside them.
- Create documents with the mime type of the extension (`MusicDocuments.mimeOfName`), or the provider appends
  its own (`song.flac.flac`).
- Kotlin: `sync_received`, `sync_standing_folders` with `FolderOrganising.layout`, `sync_receive_standing`
  with `MusicDocuments.standing` (`StandingCopies`), else a new document in the chosen writable folder
  (`SyncLanding.destination`), **never another folder when it is out of reach** (songs wait, notice says so).
- Journal as `unfinished-sync-landing`; a failed landing deletes only the new document, waits a minute, and
  after `LANDING_TRIES_AT_MOST` (3) is dropped (`sync_refuse_received`).
- **Opening the destination lands held songs at once** (`SyncLanding.opened`, `landingMayHaveOpened`;
  `sync_force` only when sync is quiet). A destination out of reach holds no transfer, so the service ends;
  folders are re-read every 30 s.
- All poll state is one `LandingLedger` (`LandingWork` derives notice, transfer flag and pace). **A MediaStore
  publication that fails is not a refusal**: retried every `PUBLICATION_PAUSE_MS` up to
  `PUBLICATION_TRIES_AT_MOST`, then moved to `unpublished-sync-landings` and settled at next start
  (`settleUnpublishedLandings`).
- Received and downloaded names drop FAT/SMB-unsafe characters (`downloads::file_stem_of`).

### Devices, pairing, network

- A device is `SyncedDevice.id` (names repeat after reinstall): `sync_forget_device`, `sync_continue_from`,
  `sync_fetch_missing`.
- The pairing code is hidden (and absent from accessibility) until *Show pairing code*. A computer is paired
  by any QR scanner: `VIEW` of `resonate://pair` (`DEFAULT`, `BROWSABLE`), `offerPairing` asks first
  (`PairingOffer`), `joinWaiting` before settings are read. Resonate never touches the camera.
- Songs move only unmetered unless mobile data is allowed (`watchNetwork`, `ACCESS_NETWORK_STATE`,
  `ConnectionMeters.of`, `report_connection`). `enrich-on-metered` and `download-on-metered` (on; reads older
  `stall-downloads-on-metered` inverted) go to `configureEnrichOnMetered`/`configureDownloadOnMetered`;
  `downloadsWaitOnTheMeter` words the card (`DownloadPlan.meterLine`).
- While sync runs Kotlin holds a `MulticastLock` (foreground or a sync pass) for nearby discovery
  (`sync.md`'s *Nearby*). Status polls every 2 s started, 30 s otherwise with work pending, sleeping when off;
  `arrivals` refreshes the library. The data-sync service holds only while songs move or can land.

### Sync goes on with the app closed

`BackgroundSync.kt`. The engine lives only while something retains `LibraryRepository`; `SyncJobService` is
that owner: retain, `syncUntilQuiet`, release, `jobFinished`.

- **The wake** (`PERIODIC_JOB`) runs every 15 minutes within 5, any network, battery not low, persisted over
  reboot; scheduled only while `sync-in-background` (on), sync and online (or nearby-only) are on, and never
  rescheduled unchanged (it would restart its clock).
- **The carry-on** (`CARRY_ON_JOB`) is scheduled by `onStop` when sync is not quiet or songs can land.
- A pass ends when quiet (`BackgroundSync.quiet`) for `QUIET_FOR_MS` after at least `HEARD_FOR_AT_LEAST_MS`,
  gives up at `RUNS_AT_MOST_MS` (8 of the system's 10), starts no foreground service and **never forces
  sync** (force forgives deletions). Forced test:
  `adb shell cmd jobscheduler run -f org.resonate.android 7101`.

Playlist menus fetch missing songs from an online device; the queue offers continuing what another device
played. Driving another device (`DrivenDevice.kt`, `DrivenWords`) and being driven (`sync-control`,
`SyncControls`, `soundBegan` asks focus; `sync.md`'s *One device drives another's zones*). Remaining desktop
capabilities are open in `docs/BLOCKED.md`.

## The welcome tour

**A fresh install is welcomed once; an install in use never is.** `Welcoming` is built in
`ResonateApplication.onCreate`, before the engine opens a catalog, and reads `welcomed` in
`library-features`. Absent, `Welcomes.welcomed` settles it: any earlier trace (`EarlierInstall.of`: catalog
file, preferences, folder grant) is written as welcomed, so an upgrade never sees the tour. Only finishing or
skipping writes true. *Settings › Welcome tour* reopens it (`Welcoming.again`; Back on the first step
closes).

- The tour is drawn over the shell (`rememberTouring`, `WelcomeHost` with its own back stack,
  `Screen.Welcome`), hiding the shell from accessibility; only `StatusNotice` stands under it.
- Seven steps (`WelcomeStep`, `TOUR_WIDTH`, each scrolls): Hello, Look, Library (host folder flows,
  `scanRead`), Accounts (`TourCard` rows; `AccountsHeld` counts only what the listener brought), the main
  service (`MainService`: the one chosen leads the search order through `search_order_led_by`, again as services are linked, and *None of
  these* restores the default), How it works
  (`GuideCard` canvases moving only while shown, `LeftToRight`), Done (`TourWords`). Steps between have Back,
  Next, *Skip setup* (`TourFlow`). `rememberCalm` snaps moves.
- **Instrumented tests start welcomed** (`WelcomedRunner` writes `welcomed` before the application).
- **UiAutomator waits for idle 1.5 s at most** (`WelcomedRunner`), not its ten: a song playing moves the mini
  player without end, so the app is never idle and each find or press waited the whole ten. What a test waits
  for it polls for itself.
- A test that scrolls stays clear of the mini-player, which a queue left by an earlier test keeps on the
  screen and which a swipe begun on it drags open; CI's emulators are 320 by 640 dp.

## Checks

From the repository root:

- `android/gradlew -p android :app:assembleDebug :app:lintDebug`: both ABIs, Kotlin and manifest checks.
- `:app:testDebugUnitTest`: plain JVM tests (`android/app/src/test`) and the screenshot tests of
  `android/app/src/testDebug` (below).
- `python3 android/check-native.py --sdk "$ANDROID_HOME"`: ELF/APK alignment and clippy for both targets,
  with and without `resonate-mobile`'s `lab`.
- `:app:connectedDebugAndroidTest` (emulator or device): native playback, documents, services, Media3,
  MediaStore, navigation and the rest. CI uses API 34 and 36 x86_64 emulators; the Pixel_10_Pro AVD also
  exercises 16 KB pages. Bluetooth, USB DAC and fidelity claims need real hardware. Write tests use copies.
- `:app:installDebug` installs the app (`run-android` skill).
- `android/print-failures.py` prints failing instrumented tests with traces; CI runs it after each step.

Emulator traps:

- The cached accessibility tree may report the old value; UI checks call `forgetTheCachedTree` per poll.
- Output latency can climb to about six seconds, so the heard position trails, the visualiser tap draws
  silence and a shorter song never finishes; `LibraryFeaturesTest` plays 20 s and waits 40.
- Two `RustMediaPlayer`s steal focus from each other, so a test building its own adapter stops the service
  first (`PlaybackLifecycleTest.stopTheService`: press *Close*, wait for idle, then ask on the main thread);
  otherwise Media3's `startForegroundService` races the stop and Android ends the process.

## Previews and screenshots

**A screen drawn on the JVM takes plain Kotlin state, never the boundary**, since a JVM test cannot load the
native library. Each screen is two composables:

- The wired one collects the view model and `LocalResonate` into a `*State` and implements a `*Presses`
  interface (`Model*Presses`); the plain one (`*Page`, or a `*Screen` overload) draws from those
  alone and makes no native call while composing. **Every new screen follows this.**
- Dialogs and sheets for page actions are hosted by the wired screen; a sheet's `ModalBottomSheet` is owned
  by the wired composable around a plain content composable (`QueueContent`, `ZonesContent`, ...).
- A value that ticks (position) is passed as `State<Long>` and read only where drawn.
- A state carries what a stage must fix (greeting hour, day, time zone, locale, region).
- Plain screens still read `LocalSheets` and `LocalNavigator` (a stage provides them).
- Two seams answer what would reach the catalog: `LocalHeldCovers` (`HeldCovers`; none in the app) and
  `LocalSchemeWork` (`Dispatchers.Default` in the app, inline on a stage so the palette settles before the
  shot).

**Scenes are the state** (`lab.md`). The debug source set (`android/app/src/debug`, let past the root
`.gitignore`) holds `LabScene` (reads `lab/<scene>.json` from debug assets, fed from `src/test/resources`),
`Staged` (scene language and direction via its own configuration context, `LocalProvidableLocaleList`, held
covers, `ResonateTheme` with mauve, light or dark) and one `*OnStage` per screen and sheet, plus
`Unpressed`.

- A stage draws what the scene exported (`LabScene.statistics`, `equaliser` and the like) and makes up only
  what a phone or listener holds (devices, folders, accounts, fixed version so a release changes no
  reference). The scene's online state picks between two states of a page.
- A sheet is staged as its content at full size under a drag handle, never a live `ModalBottomSheet`.
- Live taps and animations are drawn fixed (analysis levels, visualiser angle and bands, reduced motion in
  Welcome).
- `ScenePreviews.kt` gives light and dark Studio previews; `LabSceneNames` and the `*SceneNames` lists pick
  which scenes each screen is drawn in.

**Roborazzi on Robolectric holds them** (`io.github.takahirom.roborazzi`, SDK 36, `GraphicsMode.NATIVE`,
`PHONE` 360 x 760 dp at hdpi). One `*ScenesTest` per screen under `android/app/src/testDebug`, in light and
dark, references in `android/app/src/testDebug/screenshots/<screen>-<scene>-<light|dark>.png`.

- `ServicePagesScenesTest` shoots every `ServicePage` (providers, search order, Apple Music, radio, search beyond,
  live player, tour) in English and Hebrew, at double text size and in landscape.
- The usual scenes are `hebrew-rtl`, `playing-with-lyrics`, `long-titles`, `huge-library`, `empty`,
  `offline`; long pages are shot at top and `-end`.
- `roborazzi.test.verify=true` in `gradle.properties`, so the unit tests fail on a difference or a missing
  reference, leaving `*_compare.png` in `app/build/outputs/roborazzi/`.
- **Record after a deliberate change**, look at the shots and commit them:
  `android/gradlew -p android :app:testDebugUnitTest --tests 'org.resonate.android.lab.*'
  -Proborazzi.test.record=true -Proborazzi.test.verify=false`. The test JVM is capped at 2 GB.

## Lab scenes

- **A debug build opens a scene from an intent extra** (`lab.md`'s *The phones*):
  `adb shell am start -n org.resonate.android/.MainActivity --es lab <scene>` (`LabLaunch.EXTRA`). `Staging`
  (`StageRequest`, `StagedPlayer`) is the seam in `main`, filled by `LabStage` through `labStaging` in
  `src/debug` and a no-op in `src/release`.
- Switching needs no reinstall (`ResonateApplication.stageFrom` on launch and `onNewIntent`): the tour is
  hidden without marking `welcomed`, and `LibraryRepository.stage` restarts a running player
  (`clearForStage`) over a fresh `cacheDir/lab/<scene>`. What cannot be staged logs why under `ResonateLab`
  and opens the ordinary library.
- **A staged library reaches nothing of the listener's** (`initializeStaged`): no online client, accounts,
  sync, scrobbling, enrichment, downloads, renderers or scans.

## Together

`Together.kt`, `PartyService.kt`, `InvitationLinks.kt`, `ui/together/`, `ui/wrapped/` (`shared-playlists.md`,
`party.md`).

- `party_shown` is polled off the main thread. `PartyService` keeps a party foreground; dismissing the task
  leaves it, since a guest would play on unseen.
- `resonate://shared`, `resonate://party` and App Links `https://resonate.tecnio.dev/s/` and `/p/` reach
  `accept_invitation`. Links verify against the server's `[web] android_certificates` (release key), so a
  debug build shows them unverified. QR is `com.google.zxing:core`. The name is `shared-name`.
- A `SharingBlock` (`TogetherWords.sharingBlock`) names why sharing is off and its button goes where the
  sentence says. The sheet knows a list is shared from the catalog (`sharedHere`), not the service; a shared
  list offers no *Delete* (`inShare`).
- An invitation typed into Search is not searched (`invitationIn`); a *Join* card calls `Together.arrive`.

## Wrapped

`WrappedDeck` fits each slide between toolbar (year, copy, share) and page controls, scrolling when needed.
**December recalls the year once as a snackbar** (`WrappedReminded`, `WrappedReminder`,
`year_to_remind_of`, `wrapped-reminded`): shown at a quiet moment (`WrappedReminders.quiet`) with no deck
showing that year; a year told is never told again (`mobile.md`; staging it: `run-android`).

## Accessibility

- Choice dialogs (`ChoiceDialog`) have 48 dp rows that grow and scroll.
- **Helpers in `ui/components/Accessibility.kt`**: `rememberCalm`, `rememberTitleMaxLines` (more lines above
  font scale 1.3), `recommendedTimeoutMs`, `outlinedTrackColors`/`bannerTrackOf` (3:1 tracks).
- **A gesture always has a switch-access equivalent** (`Modifier.reorderActions`, named drag handles,
  `CommitSlider` `stateText` and scrubber skips, `PlayerKeys.kt`).
- **Now Playing hides what is under it** (pane title, snackbar above). Pages carry a pane title and heading.
- Contrast follows `UiModeManager.contrast` joined with *High contrast*; Now Playing drops its wash. Lyrics'
  quiet ink is `QUIET_ALPHA` with the active line bold.
- **Held by** `ThemeContrastTest` (text 4.5:1, non-text 3:1, page ground 4.5:1, body 7:1 at high contrast) and
  `A11ySweepTest` (instrumented: root tabs, settings, the search order and the Apple Music sign-in,
  `fontScale = 2` clipped text after the configuration
  reports the scale, unnamed clickables). Clipped means a line wider than its box or cut off with no ellipsis
  (`ClippedTextTest`).

## Lookups, passes and Explore

- A share lookup failure is a notice; cancellation still propagates.
- **Artwork lookup without a recognition key decodes nothing**; bands are measured only by an opted-in
  recognition pass or an explicit analysis or fit. Progress counts an item when it starts.
- A failing metadata pass cancels its picture, lyric and study workers before joining, keeping the failure and
  its resumable mark; **it supplies its own cancellation only where the caller has not stopped it**, so a
  listener's Stop still removes the mark.

### Explore in Suggestions

Suggestions places Explore playlist cards under the first shelf (`ExplorePlaylistScreen`: Play, Shuffle,
*Download all* where allowed, Refresh). Local mixes offer *Include suggestions* (`ExploreWovenRow`,
`playMixed`). `ExploreDownloadButton` and `MixIntoQueueButton` appear on streamed rows. The Online switch is
on by default; *Suggestions picked by* (`suggestion-algorithm`: Resonate, TIDAL, YouTube Music;
`configure_suggestion_algorithm`).
