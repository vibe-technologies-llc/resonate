---
paths:
  - "android/**"
  - "crates/resonate-mobile/**"
  - "crates/resonate-bindgen/**"
---

# Android

The Android front end is Jetpack Compose with Material 3 (`material3` 1.5, expressive components),
in the Gradle project under `android/`. Android Studio opens `android/` and runs the shared
`Resonate Android` configuration in `android/.run/` (or the generated `app` configuration), which
runs Gradle before deploying the default Activity, preserving app storage. Gradle builds Rust and
the generated Kotlin bindings before Kotlin. Android 14 (API 34) is the minimum, and the native libraries link against it. ARM64 phones and
x86_64 emulators share the debug APK; compile SDK 37.1 (required by Compose 1.13), target SDK 36,
AGP 9.5, Gradle 9.9, Kotlin 2.5 (built-in
Kotlin, with the Compose and serialization compiler plugins at the same version) and NDK
30.0.16248370 are pinned. Python 3, Cargo and both Rust Android targets are build prerequisites.
Host binding generation reads ELF metadata and needs no PipeWire. `versionName` is the root
`Cargo.toml`'s `version` read by Gradle, and `versionCode` is derived from it (a pre-release's
candidate digit, 9 for a final), so a release is versioned in one place.

**Every word the app shows is a resource** (`language.md`): English in `res/values/strings.xml`,
French in `res/values-fr/strings.xml` and Hebrew in `res/values-iw/strings.xml` (Android's runtime matches Hebrew by the legacy `iw`, so a `values-he` folder is never read; `generateLocaleConfig` writes `iw`, which the per-app picker lists as Hebrew), with `<plurals>` for a count, the launcher's name `@string/app_name`; `generateLocaleConfig` and `res/resources.properties`
(`unqualifiedResLocale=en`) make the language the system's per-app setting, and `SpokenLanguages`
tells the boundary the configuration's locales as the player opens and on every configuration change
(`ResonateApplication.onConfigurationChanged`, once the engine is open). Composables read
`stringResource` and `pluralStringResource`; everything else says its words through the `Words` seam
(`Words.kt`: `string(id, args)` and `plural(id, count, args)`), `ResourceWords` over `Resources` in the
app (`LibraryRepository.words`, `words()` in a composable) and, in JVM tests, `English`, which reads
`res/values/*.xml` and formats each resource as Android does for English, so logic tested on the JVM
(`DeletionSentences`, `SyncWords`, `TagSentences` and the rest) takes a `Words` and its tests assert the
same English without Robolectric. `WordsTest` refuses a prose literal in any Kotlin source; `PROPER`
names the literals that are proper names.

**Text of mixed direction is said once, in `Bidi` and `SuppliedText`.** A song's title, artist and
album, a playlist's or a device's name and any text a tag or a listener supplied is drawn through
`SuppliedText` (`TextStyle.supplied`, Compose's `TextDirection.Content`), so it takes its direction
and its side from its first strong letter, not from the layout's: *Three A.M.* keeps its final dot
and a Latin title sits at the left in a Hebrew layout, as on the desktop. `Page`'s `supplied` does
the same for a title that is a name. A collection page's headline (`SleeveHeader`) alone takes its side from the layout, so it stands over the eyebrow, the credit and *Play* below it. Words a catalog said keep the layout's direction, since a
Hebrew sentence that opens on a Latin word would otherwise turn left to right. A line joined from
parts (`Track.byline`, `Track.quality`, a collection's summary) goes through `Bidi.joined`, which
puts a first-strong isolate around each part only where the line holds both scripts, so English and
single-script lines are byte for byte as before and a figure beside its Hebrew unit stays together
(*FLAC · 44.1 kHz · סיביות 16*); the *Audio output* page's *Current stream*, *This output takes* and
device lines and a room response's line are joined the same way. A figure with a sign or a Latin unit
(`signedDb`, `hertzLabel`, `qLabel`, `signed`, `kilohertz` and a range of rates, `speedReading`,
`percentReading`, `bufferReading`, `degreesReading`, a megabyte, hertz, LUFS or BPM reading) is
wrapped by `Bidi.leftToRight` as a whole where it is built, so `+3.0 dB`, `-15`, *70 %*, *500 ms* and
*0.5×* never reorder beside a Hebrew word; the equaliser graph draws its labels with
`TextStyle.leftToRight`, and the exact entry's field the same. **A sentence never writes a figure
beside a Latin unit itself**, since Hebrew would read it unit first (*kHz 48*): it takes the whole
reading as one argument, built in Kotlin and already isolated (`millisecondsReading`, `kibibytes`,
`decibelsReading`, `decibelsToTenths`, `hertzReading`, `kilohertz`, `gigabytesReading`), a figure
that is fixed included, and English and French take the same arguments; a decimal such a figure
carries is formatted by its resource (`unit_decibels_tenths`), so French keeps its comma. A string
of `values-iw` is worded so a Latin run is not the first thing next to a comma
(*דגימה מחדש, ReplayGain ומניעת חיתוך*), and it carries no direction mark. `BidiTest` pins the
helpers and refuses a `values-iw` string that writes a figure and its unit apart. `CommitSlider`'s own 4 dp track is drawn mirrored in a
right-to-left layout, so it fills from the side its thumb starts from, loop band and all
(`CommitSliderDirectionTest`).

Organise draws the editable template with `TextStyle.leftToRight`, leaving the field's label and
help in the layout's direction. Both paths in a proposed move use `Bidi.path`, which isolates
the whole path left to right and bounds right-to-left components and the filename extension so
the slashes and the extension stay in their written order. On Home a device or handoff aligns
both lines to the side picked by the name's first strong letter, falling back to the layout's
start for a name with no strong letter. The status or song count keeps the catalog's direction.

`MainActivity` is a `ComponentActivity` that draws edge to edge and sets `ResonateApp`; it keeps
the `MediaController` connection (made again on start where none is, or the last one failed or was
lost) and implements `ui.Host` (folder and room-response pickers,
Downloads with its permission, notifications, sharing, opening a link) through activity-result
launchers. **ViewModels never hold an Activity**: `ResonateApplication.resonate` is one `ui.Resonate`
for the process, its host `CurrentActivity`, which forwards to the Activity attached in `onCreate` and
detached in `onDestroy` (none: a confirmation answers false), and its `Playback` reads the controller
the current Activity connected. Consent and microphone requests are asked one at a time under a
mutex, and one still open when its Activity is destroyed answers false, so none waits for ever. The
manifest's `configChanges` lists every change a Compose UI redraws for itself, so recreation is rare. The UI calls the repository and the generated bindings directly: there is no bridge,
so the compiler holds the contract. `ui.Resonate` carries the repository, `Playback` (controller
actions: play a list from a row, toggle, seek, jump, shuffle, repeat, volume) and the host, through
`LocalResonate`; `attempt` runs a native call and says its failure on the status banner, `read`
answers a `Result`. Each screen has a ViewModel (`resonateViewModel`, scoped to its navigation
entry) exposing typed `StateFlow`s; no screen reads an untyped map or names an action by string.
Kotlin retains SAF, encrypted accounts, workers, Media3 and services.
Compact and album home-screen widgets use RemoteViews with rounded,
artwork-tinted surfaces and system light/dark colors. A press that must start the service is an
explicit, immutable foreground-service PendingIntent to `PlaybackService`
(`WidgetPresses.startsTheService`, `ResonateWidgets.startPress`): a play drawn while nothing plays
carries the headset's `KEYCODE_MEDIA_PLAY`, so the service starts in the foreground and resumes the
saved queue through `onPlaybackResumption` as a headset's play does, after the task was swiped away
or the process ended; a previous or next drawn while no service runs (the drawn song's `held`,
`PlaybackService.running` when it was published, so a service starting or ending redraws the
widget) carries the widget's own `WidgetPresses.PREVIOUS` or `NEXT` as the intent's action, since
Media3 passes a next or previous key on a cold session over (its notification controller not yet
connected) or hands it to a player holding no queue, either way skipping nothing and never reaching
the foreground. `PlaybackService.onStartCommand` reads that action
(`WidgetPresses.coldSkip`), first calls `startForeground` at once (`startedInTheForeground`, a stand-in
notification on Media3's own channel and id, so its first real notification replaces it), since the
saved queue may take seconds to load and Android crashes a service started with
`startForegroundService` that has not called it within ten (a skip that finds no row held and resumes
no saved queue hands the foreground back and stops the service, `givenUpTheForeground`; Media3's
`currentMediaItem` is not asked after the resume, since `RustMediaPlayer` builds its items off the main
thread and a fresh resume still reads none), adds the session to the service so its notification can take the
foreground, and under one mutex, so a second quick press neither resumes again nor is lost to the
first's jump, resumes the saved queue the way `onPlaybackResumption` answers it (`savedQueue`, the
same 8 s wait, its `setMediaItems` naming the held queue and so only jumping to the row), then
calls the session player's `seekToNext` or `seekToPrevious`, which `SkippingPlayer` makes the
boundary's `next` or `previous`, then prepares and plays: a cold skip with rows ends playing, which is
what meets the foreground-service rule. Where the queue could not be resumed or was empty and the
session holds no row, it gives up the foreground and sends no seek, prepare or play, and a later
skip resumes again (`WidgetPresses.skips`). A cold previous is therefore the boundary's own previous
on the resumed row: the row before where the row was left within its first seconds, a restart of
the row past them with *Previous restarts the song* on, as the same press on a warm paused player
does. A skip that finds the session already holding a row, or one resumed for an earlier skip,
does not resume again (`WidgetPresses.resumesBeforeSkipping`, the earlier one counting only where
it brought rows): it skips once and plays, as a play
key reaching a held queue only plays. Every other press is a broadcast (`ResonateWidgets.widgetPress`, marked
`FLAG_RECEIVER_FOREGROUND`, since the background queue of a busy phone held a pause past
fifteen seconds) the provider sends through a
short-lived Media3 controller only while `PlaybackService.running`, the service being held by
something other than that controller, so a skip beside a paused service stays paused; a broadcast
finding no service (a press drawn before the process ended) starts it with the same intent a drawn
press would have carried (`WidgetPresses.pressed`, `WidgetPressesTest`), never binding a service
only to let it go mid-resumption (`PlaybackLifecycleTest`'s cold next, cold previous and held-queue
skip). Metadata and the bounded session thumbnail are kept in app preferences for
launcher refresh after process death; that fallback is paused until a live session publishes.
Widget updates deduplicate metadata, artwork and playing state instead of sending polling ticks
to the launcher, skip artwork encoding and preference writes when no widget is installed on the home
screen, and write the preferences only when the words or the artwork move, never for a
play or a pause; a drawing that fails (a launcher refusing the views, a cover too big for memory, the
cover decoded at most 512 px) is logged and never ends the process. No widget starts a second engine or decodes the original music file.

Each APK variant owns its native build task. `build-native.py` builds every ABI the variant packages in one `cargo build` with a `--target` per triple (each triple's linker, `CC`, `CXX` and `AR` named in one environment), so one jobserver keeps the cores busy across both graphs where two runs left them idle while one ABI's last crates compiled and linked. The debug variant builds the ABIs `debugAbis` names: the first ABI the app ships among those Android Studio passes for the device it deploys to (`android.injected.build.abi`), else `-Presonate.debugAbis` (a comma-separated list), else both, so a run from Studio or the `run-android` skill compiles one. Debug passes `--lab` to `build-native.py`, building
`resonate-mobile` with its `lab` feature; release omits it (and `build-native.py --lab` refuses
`--profile release`), uses Cargo's release profile, including optimization, with fat LTO over the workspace's thin (`mobile.md`), in a
separate generated directory and packages ARM64 alone without emulator binaries; it never packages
the debug variant's native libraries. Native symbols remain until binding generation finishes;
Android packaging strips the APK's libraries afterward. Release signing is supplied separately, with no signing
key or password stored in the repository: the `release` signing config exists only where Gradle
properties `resonate.signing.storeFile`, `.storePassword`, `.keyAlias` and `.keyPassword` (or the
environment variables `RESONATE_SIGNING_STORE_FILE`, `_STORE_PASSWORD`, `_KEY_ALIAS` and
`_KEY_PASSWORD`) name a keystore, and without them `assembleRelease` leaves the APK unsigned, never
signed with the debug key. `.github/workflows/release.yml` builds that unsigned APK with no signing
variable set, and a job of its own that built nothing aligns it, signs it with `apksigner` and
verifies it from a version tag, the keystore and passwords coming from the `release-signing`
environment (`release.md`); the Gradle signing config serves a signed build by hand. Release enables R8 and resource shrinking with
`proguard-android-optimize.txt` and `app/proguard-rules.pro`. Those rules preserve JNA and the generated `nativecore` boundary,
including names, fields, constructors and native entry points used through JNI and reflection.
The four absent `java.awt` types referenced by JNA's desktop-only helpers have explicit warning
suppressions; no missing Android or native-boundary type is suppressed.
Keeping only Java references is insufficient: renaming `Pointer.peer` makes JNA's `initIDs`
fail at startup with `UnsatisfiedLinkError`, before the Rust player opens. Debug startup cannot
verify these rules; CI checks the release APK's DEX for the kept names and the absence of
`org.resonate.android.lab`, and its native library for the absence of lab scenes (`check-release.py`), and
release validation by hand cold-starts the signed release APK through native player initialization.

The native boundary is `resonate-mobile`, shared with iOS (`mobile.md`). On Android the owned
descriptor arrives detached from Kotlin's `ParcelFileDescriptor`. Kotlin bindings are generated
under `app/build/`, never checked in or edited; only the foreign presentation flattens error
display text for Kotlin.
Core validation failures retain their specific error text across this boundary so a settings
banner can name the rejected value instead of reporting a generic domain failure.

Handwritten Kotlin, Android tests and Gradle Kotlin scripts use ktfmt's Kotlin language style:
four-space indentation, wrapped calls, trailing commas and one statement per line. Generated
UniFFI code stays outside formatting passes.

The launcher uses the same five-bar mauve mark as iOS and `packaging/resonate.svg`.
Android vector foreground and monochrome layers share its paths and use adaptive-icon safe
padding over the same dark background. The launcher supplies its own mask, including Samsung's
shape; themed icons use the monochrome layer rather than a tinted full-color tile.

## Audio and lifecycle

`MediaLibraryService` owns a Media3 adapter over the Rust player. The UI reads published state
and sends controller actions; it performs no file, decode, catalog or network work on the main
thread. The adapter
publishes metadata and transport state to notifications, media keys and lock-screen controls.
The session activity opens or reuses the main Activity when its notification is tapped. Current
artwork is decoded off the main thread and encoded into a thumbnail bounded at 384 pixels and
128 KiB; only the current queue row carries it, so repeated songs cannot multiply image payloads
across a Binder timeline. Art revision and cache generation refresh the session after enrichment.
Dismissing the app task pauses every zone that sounds (`pause_sounding_zones`) and stops the
foreground service. Going Home
keeps playback running; an active download may retain the engine but never keeps music playing
across task dismissal. The media notification offers Close as a session command: it stops every zone (`stop_every_zone`), abandons audio focus and
stops the started service. A stopped transport is Media3 idle and idle players show no notification, so the card
disappears even while an Activity or another controller remains bound. Playing again restores it;
pausing keeps the card. Stop clears pending audio-focus resumption so a later focus gain cannot
restart music after Close.
Controller actions enter one ordered worker, so load/prepare/play cannot race one another. The queue and
place are saved only when `PollSignature` moved — every fifth second in the foreground, every 30 s in
the background, and also when the Activity stops and when the task is
dismissed (`LibraryRepository.saveNow`, through that worker without bumping the fast-poll window), so a process kill while paused loses
nothing. **The session is held while any zone sounds**, not only the zone shown: the snapshot
names the first other zone that plays or loads (`Snapshot.heard_elsewhere`), and audio focus is asked
when the first zone begins to sound and given up only when the last falls silent of itself (sleep
timer, end of the queue, a failure) unless a transient loss is waiting to resume
(`ZonesHeard.fellSilentOfItself`, `ZonesHeardTest`). While the zone shown is silent and another
sounds, the session speaks for that one (`ZonesHeard.speaksFor`): one item, its song and place,
playing, with play and pause alone among the transport commands, so the notification and the
foreground state stay while a zone on a USB DAC plays behind an empty zone shown, and its pause
pauses the zones heard. A focus loss, becoming noisy and the task's dismissal pause every zone that
sounds (`pause_sounding_zones`, answering the zones it paused, which a transient loss's regain
plays again through `play_zones`), and *Close* stops every zone.
`RustMediaPlayer` declares `COMMAND_RELEASE`, so `release()` reaches `handleRelease` once (media3
ignores a second): the service's retain is given back, its collectors and the widgets stop, and the
receiver and focus request are removed. Only the service's own controllers, the media
notification and controllers the platform trusts (`ControllerInfo.isTrusted`) may connect
(`TrustedControllers`); a controller's add, move and remove become engine queue edits
(`QueueEdits`: an append then moves, a range as moves of the rows it passes, a removal by queue id).
**An edit is counted from the queue as it stands when it runs and is not done until the session
holds it** (`LibraryRepository.editQueue`, `RustMediaPlayer.queueEdited`): its rows are worked out on
the ordered worker against a window read just before it, the window is read and published again just
after, and the future Media3 waits on completes only once the items built from that read are the
session's (`QueueRead.begun`, at most `QUEUE_EDIT_HEARD_WITHIN_MS`). `SimpleBasePlayer` shows its own
placeholder while the future is open and hands a second edit indices into it, so a controller's quick
second edit lands where it asked; an already-completed future made it fall back at once to the window
read before the first edit, and the second was clamped against that (`PlaybackLifecycleTest`'s
queue edits). Every queue read takes a ticket before it reads and is published only when no later
ticket was (`publishQueue`), so the reader's slower read never puts back the queue an edit replaced.
A headset, Bluetooth or lock-screen play reaches a service that is gone through the manifest's
`MediaButtonReceiver`, which starts it; a `setMediaItems` that names the queue the engine already holds
(`namesTheQueueHeld`, every item's media id in order, a served song's being its uri) only jumps to
its row and place and reloads nothing, so a queue of library and served songs resumed from a headset
loses no row, the saved row and the Media3 window index each way being `QueueWindow.windowIndex` and `QueueWindow.row` over the window read (`ResumedQueueTest`), and a controller's `seekTo(index, ms)` is one boundary call
(`jump_to_at`) that seeks by the rate the row it lands on opens at, while a previous or next, by whichever command Media3 names it (`COMMAND_SEEK_TO_PREVIOUS`, `COMMAND_SEEK_TO_NEXT` or their media-item forms: a notification, a headset, a car, the widget), is the boundary's `previous` or `next` and never a jump to the row Media3 counted (`Seeking`, `SeekingTest`), so Previous restarts a song past its opening (`previous_restarts`), Next follows the repeat mode (`skip_under_repeat`) and a skip while paused stays paused, as on the desktop and iOS; the player screen's buttons call the boundary's `previous` and `next` straight (`Playback`), past Media3's own reckoning of whether a row lies before or after, and a row tapped in the queue sheet is the boundary's `jump_to_at` by its row in the whole queue (`Seeking.chosenRow`), never a Media3 index the session would count from the window shown a second time, and the session is built over a `SkippingPlayer` (a `ForwardingPlayer`, `SkippingPlayerTest`) that sends `seekToPrevious`, `seekToNext` and their media-item forms to the boundary and offers both skips while any row stands, since `SimpleBasePlayer`'s are final and drop a Next at the last row of the slice it was shown (repeat off or one) before `handleSeek` hears it; `onPlaybackResumption` waits at most 8 s for the engine, the
queue it resumed paused (`resume_saved_in`) and its first snapshot, and answers that queue at its row and
position (the engine's close clears both, so a service made again in a living process never answers the
last session's queue at row 0), so the key
plays where the listener left off (checked on the emulator by force-stopping the app and pressing
`KEYCODE_MEDIA_PLAY`).
**The library is browsable** (`LibraryBrowse`, the session's `onGetLibraryRoot`, `onGetChildren`,
`onGetItem`, `onSearch`, `onGetSearchResult`): a root of Albums, Artists, Playlists and Favourites over
`albums`, `artists`, `playlists`, `album_tracks`, `artist_tracks`, `playlist_tracks` and `filtered_tracks`
(at most 500 songs a folder). A song is listed as `<id>@<folder id>`, so one the car picks arrives with
the folder it was listed in and `onSetMediaItems` expands it to that folder's songs at its place, as
the app's own tap does; a plain catalog id passes through. Every id a controller adds is read
by `BrowseIds.trackOf` (a folder song or a plain id), and every id it sets by `BrowseIds.queueSongOf`
(a served song's uri too); anything else is left out and the start index
follows the song it named (`BrowseIds.playable`), and a song no longer in its folder (a search result
listed under the root, a playlist past row 500) plays alone. A voice request (`requestMetadata.searchQuery`,
or `MEDIA_PLAY_FROM_SEARCH` on `MainActivity`) plays `search_library`'s first 100 songs. Android Auto, the
Assistant, the car-assistant and the Auto simulator connect as controllers beside the trusted ones
(`BrowsingHosts`), each admitted only when the calling uid holds the package and the package is signed
by one of that name's own release certificates (`PackageManager.hasSigningCertificate` by SHA-256, the
digests Google publishes in UAMP's `allowed_media_browser_callers.xml`; `isBrowsingHost`,
`BrowsingHostsTest`), so an app sideloaded under one of those names browses nothing, and `automotive_app_desc.xml` declares the media app
(`BrowseIdsTest`, `LibraryBrowseTest`). Every browse row wears a cover by `content://` URI, never bytes
(a Binder payload of 500 rows would be too large): `ArtworkProvider` (exported, read-only, answering only the app itself, a signed browsing host and a caller
holding `MEDIA_CONTENT_CONTROL`, `ArtworkReaders`, by the calling uid, so no other installed app reads
a cover, authority
`<applicationId>.art`, `ArtworkUris`) answers `/track/<id>` with the JPEG `artworkJpeg` encodes at
`ArtworkSizes.BROWSE_EDGE` through a pipe fed off the main thread whose write end is always closed (`CoverAnswers.answer`: the engine is waited for at most `ANSWERED_WITHIN_MS`, 8 s, since the provider retains none, and no cover, a failed read or the engine closing closes it with an error, so no reader and no descriptor waits for ever, `CoverAnswersTest`), and a folder wears the cover of the
track the catalog names for it (`AlbumHit.artworkTrack`, `ArtistHit.artworkTrack`, a playlist's first
`covers`; none, none). `BrowseStyle.ofChildren` hints Albums, Artists and Playlists as grids and every
other level as lists in each folder's extras, and `onGetLibraryRoot` answers params that say content
styles are supported and carry the root's hints. The session's button preferences
are Shuffle and Close; a car host's own preferences add Repeat (session commands that toggle the player,
rebuilt per controller when the mode moves). The notification shows five actions, so a third overflow
button pushes Close out of it (`BackgroundPlaybackTest`). That test reads the paused position only a background poll after the pause (`PAUSE_HEARD_OUT_AND_POLLED_WITHIN_MS`): a pause fades out over `FADED_OVER` on frames the graph still pulls (`audio.md`), so the heard place moves on some tens of milliseconds after the transport reads Paused, and the snapshot taken mid-fade is published as the paused one until the next poll, two seconds later in the background. Tests: `ArtworkUrisTest`, `BrowseStyleTest`. A real car or the Desktop Head Unit is not checked here.
Audio focus loss and noisy-output events pause playback; a transient loss resumes on regaining
focus if the engine was playing or loading, and a duck is left to the platform
(`setWillPauseWhenDucked(false)`). **The session plays at the speed heard**: the state carries
`PlaybackParameters` of `speed_heard`, the pitch moved with it only where the pitch follows the speed
(`Pacing.parameters`; the zone heard elsewhere's own `speed_heard` while the session speaks for it),
so the system extrapolates the notification's bar at 1.5× as the engine plays, and
`COMMAND_SET_SPEED_AND_PITCH` is offered: `handleSetPlaybackParameters` sends the speed asked,
held within the first and last of `speed_steps()` (`Pacing.asked`), to `set_speed`, and the pitch a
controller sends is not read (the app's switch alone chooses it). The `Place` clock and
`positionJumped` advance at the speed heard (`Pacing.reached`). The Media3 state is invalidated only when the transport, queue
place, repeat, shuffle, volume, speed heard, pitch or song moved, or the position jumped more than a second from where
the last snapshot and the time since put it (`positionJumped`: a seek or a restart within the song,
which the system session would otherwise go on extrapolating past); the position is read live from
the latest snapshot, so *previous* past 3 s restarts the song and the notification's bar moves, and its playlist is
the window of the queue the repository read (`QueueRead`: `first`, `total` and the rows), its items
built off the main thread as each read lands and only the playing row's cover set on the main
thread, so a controller's index is the window's and `RustMediaPlayer` adds `first` back for a seek,
an add, a move or a jump onto the rows the controller handed back. An Activity's recreation does not own or close the
audio engine. Playback and download services each retain the repository; the last
release cancels its workers and saves and closes the engine off the main thread, then clears the
published snapshot, so a service made afterwards never draws the playing state the closed engine last
had (`PlaybackLifecycleTest`). A later service
waits for that cleanup before opening another. Closing replaces the engine's deferred with a fresh one and cancels the one it replaces (`AwaitedEngine`),
so nothing awaits a closed native player, and whoever awaited an engine closed before it opened (a service
released while the last engine is still shutting down) waits for the next: left uncancelled it held the
queue of actions for good (`whoeverAwaitsAnEngineClosedBeforeItOpenedIsHandedTheNextOne`); a native library that will not load fails it with an
`IllegalStateException` and the repository's scope logs anything else that escapes. A seek within
the current song only seeks, and a seek to another row compares against the place read on the main
thread when it was asked. `refresh()` reads on the IO dispatcher whoever calls it. The snapshot's `waiting` (`mobile.md`) becomes the status when it begins and is cleared when it
ends, if still shown; the expanded player shows the same timed, dismissible notice as every page,
with the full message wrapped above the bottom edge. It never replaces the format label between
the elapsed and remaining times, where a waiting sentence was clipped and stayed until the route
returned. Dismissing or timing out a notice leaves the engine's wait and recovery alone.
`LibraryRepository.place` is the position the poll last read with the time it was read at; the player's position (`PlayerViewModel.position`: scrubber, mini-player progress) runs from it every 50 ms while the transport plays, clamped to the duration, and is corrected by the next poll at a seek, a skip or a pause. That tick recomposes the scrubber's slider alone: the mini-player reads it in its indicator's `progress` lambda and its percent through `derivedStateOf`, and the expanded player's elapsed and remaining texts follow whole seconds (`ClockSeconds`). A screen collects only the part of the snapshot it reads (`snapshotPart`: the catalog revision for *Explore*, the playing song for the lyrics and the visualiser). The scrubber's draft and drag are keyed on the playing queue row and a release commits only for the song it began on.
The poll runs at the pace `PollPace` gives: 250 ms while the transport plays or loads, an analysis, a
download or a scan runs, or for two seconds after any `request` (so a press is answered at once);
once a second at rest in the foreground; every two seconds in the background while a
download, analysis, a scan, a sync transfer, a wait or another sounding zone is active (a sleep timer
is none of these: the engine runs it, and the boundary's `watch_player` wakes the poll while anything
plays); every ten seconds in the background
while the zone shown only plays (`BACKGROUND_TOLD_BY_THE_BOUNDARY_MS`), since the boundary then wakes
the poll itself every two (`tell_while_playing`, `mobile.md`, called with `watchClosely` as the engine
opens and as the foreground changes, which also lets the engine deepen its ring), the ten a fallback
(`aBackgroundPlayerOnlyPlayingIsToldByTheBoundaryAndReadEveryTenSeconds`); and resting
without a timer in the background when none of those runs. A request, a
foreground change and the boundary's `watch_player` (registered once the engine opens, told of a track
started or finished, an output change, a failure or a wait) wake it early, as on iOS. **The engine is told whether anyone looks** (`watchClosely`, `mobile.md`): `LibraryFeatures.foreground` and `LibraryFeatures.visualize` tell it once the engine opens (`initialize`) and at every change (`foreground && visualizing`), so the 100 Hz render-thread visualizer tap runs only while the visualizer screen is active in the foreground, and `PlaybackService`, `PartyService`, `DownloadService` and `SyncJobService` mark the features not in the foreground as each is created where no Activity is attached (`ResonateApplication.inBackgroundUnlessShown`), so a media button, a widget, a party, a download or a sync begun with no window lets every engine thread nap as a backgrounded app's does. `ResonateApplication.onTrimMemory` evicts decoded cover caches (`trimPictureMemory`), artwork color seeds (`trimThemeMemory`) and the served cache under memory pressure. A page's or sheet's own periodic read (the *Zones* sheet's renderers, a driven device, the sharing sheet, a party) runs under `repeatOnLifecycle(STARTED)`, and the renderers are read through `holding`, never `request`, so the sheet never holds the poll at its fast pace. The poll catches a failing tick (a snapshot, queue read, save or listening count refused by
a full disk) and says it once per distinct message, so one error never ends the loop; a loop that
ends for any other reason clears `started`, so the next retain reopens the engine. The queue is read
off the poll and off `access`, by a reader of its own (`readQueues`, sent each tick's `QueueAsk` on a
conflated channel), so pause, seek and skip never wait behind it, and as a window (`queue_window`)
of `QueueShown`'s 50 rows heard and 200 ahead around the playing row, widened 200 at a time by the
queue sheet's *N earlier songs* and *N more songs* rows (`widenQueue`), as iOS's `QueueParts` shows
it; a whole queue is read only when asked (*Save queue as playlist*, `wholeQueue`). It is read
again only when the zone, `Snapshot.queue_revision`, the playing row or the window moved, or
`catalog_revision` moved and three seconds have passed since the last read (`QueueReads`, as iOS's
`catalogRereadAfter`), since every enrichment step, scan upsert and favourite moves the catalog.
**Nothing reaches a closed native object** (`OpenEngine`): every use of the engine holds it
(`OpenEngine.run` for a queued action, under `access`; `LibraryRepository.holding` for the poll, the
queue reader, a page walk, the lyric clock and every feature, tool and page), and the close takes
`access`, marks the engine closing inside it, shuts it down and asks `closed`, which closes the
native object at once where nobody holds it and otherwise when the last holder lets go. A holding
asked once the engine is closing throws `EngineClosed`, a `CancellationException`, so a late read
ends quietly instead of reporting a failure, and a queued action that lost the race is dropped.
Native shutdown stops sync, then the enrichment pass
(leaving its mark to carry on), analysis, downloads and the shared online client before releasing
playback; a failed final listen or save is answered after the player has stopped, never in its place. Long analysis, enrichment and HTTP work run on
separate workers without holding the controller lock; request generations refuse stale results.

**The route's formats.** By default Oboe opens a shared stereo float stream at 48 kHz in
`PerformanceMode::PowerSaving` with `ContentType::Music` (the engine's ring is the buffer, so low
latency buys nothing and costs power); the engine converts into it. *Match the song's sample rate*
on the output page (`follow-song-rate` in the `playback` preferences, iOS's name; **off by default
here**, since the only formats it adds are unmixed ones and an exclusive stream runs in low-latency
mode) has the surveyor offer, beside that mixer format, what the route takes unmixed, so the engine's
plan (`prefer_bit_perfect`, `best_spec_for`) picks the song's own rate and a word that holds it whole
(a 24-bit song in a 32-bit word is `Repacked`) where one is offered, and resamples into the mixer
where none is: **the bit-perfect mixer** (USB): `OutputWatch` reads the route's
`AudioManager.getSupportedMixerAttributes` of `MIXER_BEHAVIOR_BIT_PERFECT` (`bitPerfectFormats`, PCM
16, 32 and float, one or two channels) on every route change and hands them over with the route's
device id (`output_offers_changed`; used only while the system default or that device is chosen);
**the exclusive stream**: the surveyor probes the chosen device once per route with a callback-less
exclusive, low-latency stereo stream asking nothing else and no conversion, and offers its native
spec where Android answered exclusive. A stream opens by its `Way`: bit-perfect asks the
`OutputMixer` (`BitPerfectMixer`: `setPreferredMixerAttributes` for media on that device with the
matching attributes, under the install-time `MODIFY_AUDIO_SETTINGS`) and then opens shared, power-saving and unconverted on that device, falling to
mixed where Android declines; exclusive first opens a callback-less probe at exactly the spec (the
callback owns the engine's source, so a refused open could not be retried) and opens for real only
where it came back exclusive in that spec, else marks the route's exclusive offer refused (offered
no longer, announced, not probed again, and only while the open's `Claim` is not abandoned,
`an_opening_abandoned_before_it_is_refused_exclusive_leaves_the_next_ones_offer`) and opens mixed; mixed opens shared and lets Oboe convert
(`SampleRateConversionQuality::Best`), and gives back any bit-perfect preference
(`clearPreferredMixerAttributes`), as the stream that held it closes (`Routing::closed`, only for the
stream still current, so a late close of an earlier stream leaves the next one's preference), as
the backend shuts down, and as an open that was granted one fails (`Routing::give_back`, only while
that open's `Claim` still holds it, so a preference another open took since is kept). **A start or pause waits out the stream's transition** (`out_of_its_transition`): a reshape
pauses the kept stream and starts it again at once, and AAudio refuses a start while the stream
is still pausing (or starting, stopping, flushing), which read as a failed stream; a second such
failure within `GRAPH_BACK_WITHIN` failed the row, so toggling *Sing along* quickly skipped songs.
The output thread waits up to `TRANSITION_WAITED_AT_MOST_NANOS` (1 s) for the stream to leave
that state before asking. The callback is typed by the spec (`f32`, `i16`, `i32`, mono or
stereo); 24-bit packed has no Oboe-rs type, so it is never offered. `output_stream()` says what is
open (`OutputStream`), which the page shows as *Current stream* (`outputStreamWords`,
`outputPathWords`) under *This output takes* (the route's `AudioDeviceInfo` rates, depths and channel
counts, `outputTakes`); the switch and an offer that moved send `Command::FollowTheFormats`, so the
playing song reopens at once where its plan moves, and every later song opens at its own rate. The
emulator offers no exclusive stream and no bit-perfect mixer, so it proves the mixed fallback alone
(`BLOCKED.md`). DoP is not offered (`BLOCKED.md`). The output thread waits on its commands as
`output/waits.rs` says: 10 ms while draining, 1 s while streaming (the latency is read again
each time; the callback stamps each fill from Oboe's own `getTimestamp(CLOCK_MONOTONIC)` and
`getFramesWritten` instead, `realtime.md`) and indefinitely otherwise, waking immediately on a command
or a device error over its error channel. An open waits at most
`OPEN_WITHIN` (3 s) for the stream thread, so a stalled `open_stream` on a route change is a
timed-out open the engine parks, not a blocked engine thread, and the late stream closes itself
(`an_open_that_never_answers_times_out_instead_of_blocking`). **An open that timed out moves nothing**:
each open holds a `Claim` that the wait abandons as it gives up, and the stream thread asks the mixer
and tells `Routing` the device and the stream only through it (`Routing::answer`, which tells and
answers under the claim's lock, so an answer either lands before the wait gives up or not at all), so
a late stream closes itself and gives back what it was granted without overwriting the device,
the stream told or the next stream's preference
(`a_stream_that_opens_after_its_open_timed_out_moves_nothing_and_is_not_told`,
`an_opening_abandoned_before_it_answers_leaves_the_device_the_stream_and_the_mixer_as_the_next_one_set_them`).
The output pane lists `AudioManager` devices and sends a chosen device id to Oboe before
rebinding; system default is id zero. **One output is offered a route** (`oneForEachRoute`, `offeredOutputs`), on this pane, in *Add a zone* and when a kept route is bound again: Android lists a USB DAC as a device and a headset, or as several PCM devices, and a Bluetooth headset once a profile, and all of them are one `OutputRoute`. Of such twins the call profile and the safe speaker come last, then the most rates wins. What is playing is still read off the whole list, since a stream can stand on a twin not offered, and a row stands for its twins (`standsFor`).
The pane shows the actual route in a status card and names a different requested route when one
is pending (`pendingOutput`); asking for the system default is never pending, since Android then
reports the device it chose. Android owns the physical route, and this is no promise of a DAC's rate or
bit-perfect delivery unless the current stream says so. Buffer length is validated from 50 to 2000 ms at the native boundary.
The native callback is `output/oboe_render.rs` over `oboe_frames.rs`, under the realtime lint set: preallocated bytes only,
no allocations, locks, filesystem, JNI or Kotlin calls. A short fill is padded with PCM silence.
Drain waits for the output latency after the ring ends before reporting completion. Device errors
are published from a worker through the existing stream events.

NDK libc++ is packaged beside the Rust library. Native linking rejects undefined symbols and
sets a 16 KB maximum page size; APK native libraries are uncompressed and aligned by AGP.
The emulator's native playback test must load and play audio, not merely install the APK.

Words a song's lyrics sing in the order typed are offered as a *Sung in N songs* chip among the search's hints (`search_sung_in`, `LibrarySearch.sung`, `mobile.md`'s *Lyrics*), which searches its `lyrics:"…"` query.

With shuffle on, a song pressed in the Search tab's library results plays the whole catalog (`Playback.playFromSearch`) from that song, shuffle sent after the load (the load resumes with shuffle off) and so left on, the results themselves where the song is not in the catalog; with shuffle off the results are the queue.

## Documents and catalog

The user chooses folders through the Storage Access Framework or enables Downloads through
MediaStore. Persistable read/write grants survive restart; neither all-files access nor guessed
filesystem paths are used. Downloads asks for `READ_MEDIA_AUDIO` only when reading existing
music is requested. Its scan queries audio rows beneath `Download/` on the primary volume,
excluding pending and trashed files; it does not filter by `IS_MUSIC`, which misses unclassified
downloads. All MediaStore entries use their Files URI, including new deliveries, so rescanning
the same file preserves its catalog identity and favourites. Embedded artwork remains available;
the music permission does not grant access to separate picture or lyric sidecars.
The `content` media provider preserves the document URI's escaping exactly, including `%3A`,
`%2F` and `%25`, through a saved `MediaLocation`. Kotlin opens a descriptor on a worker; Rust
uses the same codec and transport as Linux. A forward-only document uses the codec's spool,
with its writable folder passed explicitly through `Sources::spooling_under`, never by mutating
the process environment.

The document source has its own SQLite catalog, `documents.sqlite` in app-private storage;
it does not put invented paths in the Linux catalog. Its schema is `V1` and a `MIGRATIONS` chain after it,
`user_version` the number of steps laid, all run in one immediate transaction (a fresh file lays them
all, a 0.1.0 file the steps after `V1`); there is no copy kept before one. A later change appends a
step and never edits `V1`; step 2 (`LISTENS_NAME_THEIR_ORIGIN`) gave `listens` the `origin_device` and `origin_id` a remote listen
is credited by, unique together, and step 3 (`LISTENS_NEVER_REUSE_AN_ID`) rebuilt `listens` with `AUTOINCREMENT`, as the desktop's is, so a deleted
song's listen ids are never handed to the next listen (the ledger and scrobbling read `id > mark`), seeding the
sequence past the highest `submissions.through`; step 4 (`DOCUMENTS_KEEP_WHEN_THEY_WERE_ADDED`) gave `documents` an `added` (Unix seconds) that the `documents_dated` trigger sets on every insert, which the search index reads for `added:`; step 5 (`DOCUMENTS_FROM_BEFORE_DATES_TAKE_THEIR_FILES_TIME`) dates the rows step 4 found undated by their file's modification time (`modified` in ms, capped at now) and, for one never stamped, by the migration's own time, so no row is undated; step 6 (`STUDIES_KEEP_WHAT_WAS_HEARD`) gave `studies` an `agreement` (what `resonate_library::agreement` said of the audio against the song's name) that the `documents_forget_what_was_heard` trigger clears when a document's `size` or `modified` moves; step 7 (`PLAYLISTS_FILL_THEMSELVES_FROM_A_SAVED_SEARCH`) made `playlist_queries` (`playlist` keyed to `playlists(id)` with `ON DELETE CASCADE`, `text`, `sort`, `reading`, `max_rows`: the desktop's columns and codes), the saved search a playlist fills itself from; step 8 (`DOCUMENTS_THAT_WILL_NOT_DECODE_ARE_REMEMBERED`) made `unstudied` (`track` keyed to `documents(id)`, `under` the `JUDGED_UNDER` that failed it), the songs the enrichment pass could not decode, which the `documents_forget_what_would_not_decode` trigger clears when a document's `size` or `modified` moves; step 9 (`STUDIES_KEEP_WHERE_THE_MUSIC_SOUNDS`) gave `studies` a `band_levels` (the 29 bytes `eq.md` describes, written by every study the pass and the analysis pane keep, and measured alone by the pass for a study kept before this step, `eq.md`) that the `documents_forget_where_the_music_sounded` trigger clears when a document's `size` or `modified` moves. Step 10 (`ANSWERS_TRAVEL`) gave `documents` the `packets` and `frames` that say which file a row is (cleared by the `documents_forget_which_file_they_were` trigger when `size` or `modified` moves) with the `documents_by_length` index, and `studies` the `studied`, `studied_under` and figures a study shared with another device carries (`mobile.md`'s *Answers from other devices*). Step 11 (`SONGS_RECEIVED_ARE_HELD_BY_WHAT_WAS_ASKED`) made `songs_received` (`recording` primary, `track` keyed to `documents(id)`), the recording keys (`Recording::key` and `named_key`) a landed song was fetched for. Step 12 (`DOCUMENTS_REMEMBER_WHEN_THEY_WERE_DOWNLOADED`) gave `documents` a `downloaded` (Unix seconds) that `index_download` sets on a song a download landed (search, wants, a playlist's missing songs; never a song from another device), which the enrichment pass reads to look those songs up first. Step 13 (`SONGS_OF_A_WITHDRAWN_FOLDER_STAY_HELD`) gave `documents` a `withdrawn` flag that `hide_songs_under` sets beside `missing` (a folder the listener removed, apart from a file found gone), which the `documents_return_from_a_withdrawn_folder` trigger clears whenever `missing` goes back to 0 (a scan's upsert, a restore). Step 14 (`SONGS_WAITING_KNOW_THEIR_FILE`) gave `received` the `packets`, `frames` and `rate` of the waiting file and made `received_also` (`received` keyed to `received(id)` with `ON DELETE CASCADE`, `recording`), the keys of a second spelling folded into a waiting song. Step 15 (`STUDIES_KEEP_THEIR_PRINT_AND_WHAT_IT_WAS_HEARD_AS`) gave `studies` the `print`, `print_length`, `recognised` and `heard_as`, `heard_score`, `heard_title`, `heard_artist` a study's print and recognition travel as, which the `documents_forget_what_was_printed` trigger clears when a document's `size` or `modified` moves (`mobile.md`'s *Answers from other devices*). Step 16 (`STUDIES_KEEP_WHERE_THEIR_PEAKS_GATHER`) gave `studies` a `band_peaks` (the figures the preamp fit bounds from, `eq.md`) that the `documents_forget_where_the_peaks_gathered` trigger clears when a document's `size` or `modified` moves. Step 17 (`PEAKS_KEPT_AS_ONE_MOMENT_ARE_MEASURED_AGAIN`) clears the 58-byte peaks of the layout that kept each band's peak as one moment, so the pass measures them again as the `BAND_PEAKS_BYTES` of up to eight moments of the band tree (`analysis.md`). Step 18 (`ZONES_KEEP_THEIR_OWN_QUEUES`) made `zones`, `zone_queue` and `zone_resume`, each zone's queue beside the first zone's `queue` and `resume` (`mobile.md`'s *Zones*). Step 19 (`ZONES_KEEP_THEIR_VOLUME`) gave `zones` a `volume`, each zone's own level (`mobile.md`'s *Zones*). Step 20 (`QUEUES_KEEP_SONGS_PLAYED_IN_PLACE`) made `served_rows` (zone, position, uri, the names the browse gave and the playing row's rate), the songs played in place a saved queue holds beside its catalog rows (`mobile.md`'s *Services played in place*). Step 21 (`LISTENS_NAME_THE_SERVED_SONG_THEY_HEARD`) gave `listens` a `served` (the uri of a song played in place, its `track` NULL) so statistics count it. Step 22 (`ZONES_KEEP_THEIR_RENDERER`) gave `zones` a `renderer` (the node) and `renderer_name`, the network renderer a zone is kept on (`upnp.md`'s *On the phones*). Step 23 (`SONGS_DELETED_HERE_ARE_REMEMBERED`) made `songs_deleted` (`recording` primary, `deleted` in nanoseconds), the keys of a song the listener deleted from the app, which `forget_deleted_songs` writes and the sync reads (`sync.md`). Step 24 (`PLAYLISTS_REMEMBER_THEIR_LINK`) made `playlist_links` (`playlist` primary, the link, `kept`, `refreshed`) with the `playlists_born_again_hold_no_link` trigger, the link a playlist was imported from (`mobile.md`'s *A playlist kept in step with its link*). Step 25 (`PROFILES_ARE_FOLLOWED_WHOLE`) made `profile_links` and `profile_pages`, a profile followed whole and the playlist pages it listed (`mobile.md`'s *A playlist kept in step with its link*). Step 26 (`ALBUMS_KEEP_THE_SONGS_OF_THEIR_RELEASE`) made `release_songs`, the songs of the release an album landed on (`mobile.md`'s *The songs an album lacks*). Step 27 (`LISTENS_ARE_READ_BY_WHEN_THEY_BEGAN`) indexes `listens(began)`, since a year of Wrapped is read by time alone. Step 28 (`A_PLAYLIST_MAY_BE_SHARED_WITH_OTHER_PEOPLE`) made `playlist_shares`, the lists shared with other people (`mobile.md`'s *Shared playlists and parties*). Step 29 (`ARTISTS_KEEP_THEIR_DISCOGRAPHY`) made `artist_releases`, `artist_discographies`, `group_songs` and `groups_read`, the discography an artist's page greys in (`mobile.md`'s *The releases and songs an artist lacks*). Step 30 (`UNHELD_RELEASES_KEEP_THEIR_SLEEVE`) made `unheld_covers`, the sleeves of the releases it greys (`mobile.md`). Step 31 (`DOCUMENTS_ARE_FOUND_BY_THEIR_ISRC`) indexes `documents(isrc)` for a song a service names by its code (`mobile.md`'s *A Spotify account on a phone*). Step 32 (`A_YEAR_OVER_IS_KEPT_AS_IT_WAS_HEARD`) made `wrapped_years`, a finished year's Wrapped kept as it was heard (`library.md`, `mobile.md`). Step 33 (`QUEUES_KEEP_THEIR_SHUFFLE_LIST_ORDER_AND_ROWS_PLAYED_NEXT`) gave `queue`, `zone_queue` and `served_rows` a `loaded` and `resume` and `zone_resume` a `shuffle`, `next_first` and `next_last`, so a queue comes back as it was arranged (`mobile.md`'s *Zones*). Step 34 (`A_SONG_PLAYS_THE_VERSION_CHOSEN_FOR_IT`) made `versions_chosen`, the version a listener picked for a song (`mobile.md`'s *Another version of a song*). Step 35 (`RENDERERS_KEEP_WHAT_THEY_PLAYED`) made `renderers_learnt`, what a network renderer or Cast receiver was heard to play (`upnp.md`'s *What a renderer plays is tried and kept on the phones too*). Step 36 (`QUEUES_MAY_BE_LEFT_BEHIND_AT_OPENING`) made `queues_carried_over`, one row saying whether the saved queues are taken up when the player opens (*Playback* below; no row is yes). Step 37 (`FETCHED_COVERS_ARE_ASKED_FOR_A_LARGER_ONE`) made `larger_covers_wanted`, the marker owing every album whose fetched cover is under `A_SMALL_COVER_BELOW` one ask for a larger one (*Enrichment* below). A version past the chain is `Error::CatalogVersion`. **What a release laid is held by its fingerprint**: `catalog_released_tests.rs` keeps each step a tagged release shipped as its name and FNV-1a of its text (`STEPS_RELEASED`, every step through 0.11.0, `V1` among them, read off the tags), so an edit to a shipped step fails `every_step_a_release_shipped_is_laid_as_it_shipped`, and a catalog stamped at each released count opens and is carried to the last (`a_catalog_stamped_at_any_released_step_opens_and_is_carried_to_the_last`), a populated first-release catalog keeping its songs, queue, favourites and listens through every step (`a_populated_first_release_catalog_keeps_its_songs_queue_favourites_and_listens_across_every_step`); a step lands free and is appended to the list by the release that ships it (`release.md`). `V1` holds `documents` (the metadata, the lookup's clocks `asked`/`answered`
as nanosecond stamps with `asks` and `refusals`, `release_group`, `isrc` kept from tags on index,
`album_key`, `art_changed`, `missing`, and `size`, `modified` and `indexed_by`, the stamp a scan saw
the file by and the `INDEXING_REVISION` that read it), `resume`, `queue`, `lyrics`, `listens`
(`elsewhere` marks another device's listen), `studies` (summaries), `playlists` (`created` is 0 for
none, else a nanosecond stamp that undo restores) and `playlist_rows`, `submissions` (independent
successful-submission positions for ListenBrainz and Last.fm), `wanted` (saved recordings, separate
from playable documents, with `tried`, `misses`, `offered_at` and the `release`, `release_group`,
`artist_id`, `disc` and `position` a want downloaded from the Wanted list is asked with),
`received` (the songs another device sent that wait for a document), `album_art` (one release,
group, `picture` and cover per album key, with its own clocks and `cover_asked`), `artists` (a kept
profile and portrait per artist id, with its clocks and `portrait_asked`), the one-row `enrichment`
mark, `refused_offers` (identity, `taken_from`, `refused` stamp), `loves_told` (the loves told per
listening service) and `pictures` (id, a crc, the bytes), each picture kept once however many songs
and albums show it: `artwork` and `album_art` hold a `picture` id, not bytes (`kept_picture` finds
a picture by crc and then bytes, so a crc collision costs a comparison and never a wrong picture;
`unreferenced_picture_dropped` removes one nothing shows). `artwork_picture(id)` answers the picture
the song shows, its own or its album's, whichever `betters` says (the pair of ids decided once and
remembered, `Catalog::better_of`), `picture(id)` its bytes, and `keep_folder_cover(ids, bytes)` keeps
one folder cover for every song of a folder in one transaction. The indexes are those the scans and
imports look songs up by: a partial one on the hidden rows, and on `folded(name)`, `folded(title)`
and `recording`. The connection runs WAL with `synchronous = NORMAL`, as `resonate-library` does: a
scan's autocommits no longer sync the WAL to flash each, and a power loss costs the last
transactions, never the file. The album key is `folded(album) || char(31) || folded(album artist, else
artist)`, empty for a song without an album: the apps' grouping, folded. Triggers keep it on every
insert and on any write of `album`, `artist` or `album_artist`, and stamp `art_changed` with the
next catalog-wide number whenever `art_revision` moves; both call the connection's `folded`, which
`Catalog::open` registers before the schema runs, so a write from a connection without it fails.
**A song is named as the desktop names it**: a file whose tags name no title or artist is read through `resonate_library::named_by_the_file` (the scan's `Artist - Title` and leading-number reading of the stem, else the bare stem, never the extension), and `upsert_named` keeps a title or artist the file names none of where the row holds one given elsewhere (a sync landing's or a download's, `indexed_download`), so a rescan of a landed file never titles it with the ` (N)` its landing name took. A title that was the whole file name, extension and all, made every device a song travelled through name it afresh (`Song.opus (2)`, `(3)`, ...), so each fetched the other's copy back for ever; `INDEXING_REVISION` 2 reads every file once more under the new naming. A retag names a song the same way (`Catalog::retagged` reads the written tags through `named_by_the_file`), so a file left with no title or artist tag keeps the stem's title and artist and never takes the document's name, extension and all. `statistics(days)` counts albums by `documents.album_key` (a blank album names none) and artists by `folded(artist)` (a blank artist names none), so an album or an artist spelled two ways is counted once, as the desktop counts them.
Rescanning upserts by the full URI; it never deletes rows on an unavailable or revoked grant. A scan
asks `scan_document(uri, name, size, modified_ms)` (both phones, with what the folder listing already
holds: iOS's resource values, SAF's `COLUMN_SIZE` and `COLUMN_LAST_MODIFIED`, MediaStore's `SIZE`
and `DATE_MODIFIED` in seconds made milliseconds), which answers the
stored row untouched where its stamp and `INDEXING_REVISION` match and it is not hidden, so an
unchanged library is neither opened, probed nor written (the catalog revision stays, and the search
index with it) and an unknown size and time (both 0) always indexes; the folder's cover and sidecar
lyrics are still offered for the known row. A file changed from outside, a hidden row, a row with no stamp
and a bump of `INDEXING_REVISION` all index again, and `index_document` (no stamp) keeps the stamp the row holds, with the analysis it guards (`Catalog::tagged` answers `Restamped`, and only `Moved` drops the in-memory analysis; the stored study falls to the `size`/`modified` triggers only when a stamp differs), yet leaves `indexed_by` empty so the next scan confirms the file against its stamp and a change found then resets the analysis.
`take_the_place_of_missing` reads the hidden rows only where one exists (`any_missing`, a covering
partial index), so a scan is not quadratic in the library. **What it may take the place of depends on
who indexed** (`vanished::Absorbing`): a scan (`index_document`, `scan_document`) takes any hidden
row's place, a withdrawn folder's included, so a listener who removes one folder and adds another
holding the same songs keeps their favourites, playlists and history; a delivery (`indexed_download`:
a sync landing or a download) takes only the place of a row found gone, so a song landed while its
folder is withdrawn stays a row of its own and granting the folder again restores the withdrawn row
with its history (`a_song_of_a_withdrawn_folder_stays_held_and_only_a_scan_of_another_folder_takes_its_place`,
`a_folder_granted_again_restores_its_withdrawn_rows_with_their_history`).
**One file is one row whatever its URI spells.** Before a URI no row holds is upserted, the visible
rows lasting alike (the probe's rate and `duration_ms`; for a file of no known length, the rate and
the `folded` name, so neither a shelf of songs of unknown length nor of names like `01.flac` is
opened at every index) are asked for the file their descriptor opens (`Files::identity_of`: device, inode and length, regular files alone), and a
row opening the same file is the row indexed (`one_file.rs`, `spelled_as_held`): a scan
(`scan_document`, `Spelled::AsListed`) moves it to the spelling the listing gave, so the next scan
finds it unchanged, unless a queue holds its URI; a delivery (`indexed_download`, `Spelled::AsHeld`:
a landing on a standing file, a download) keeps its spelling; `index_document` (`Spelled::Anew`)
asks nothing, and a row it makes for a file held already is folded by the next pass below
(`a_landed_song_indexed_again_under_another_spelling_of_its_file_stays_one_row`). **Rows already
naming one file are folded in the catalog alone** each time the missing songs are weighed
(`hide_unlisted_songs`, `fold_rows_naming_one_file`): the visible rows sharing a rate and length (or,
of no known length, a rate and folded name) are gathered by the file they open, the one playing is kept, else one a queue holds, else the oldest,
and every other row no queue holds is handed to it through `Catalog::fold_into` (favourite, playlist
rows, listens, lyrics, studies, `songs_received`; nothing goes into `songs_deleted`). No file is
written or removed, so this needs no confirmation, unlike *Identical songs*, which deletes; a queued
row waits for a later pass, since its queue row names it by URI. `MissingSongs::folded` counts them
and both phones read the catalog again when it is not zero
(`rows_naming_one_file_are_folded_into_the_first_and_the_file_and_its_true_copies_stay`,
`of_rows_naming_one_file_the_one_queued_is_kept`).
Queries page at most 500 rows at a time. Folder traversal stops at depth 32 and admits the same
extensions as core. The queue resumes paused through the engine's `Resumption` command, so the
saved position is applied during opening rather than racing a subsequent seek. A newly prepared
paused queue uses the same command, so its selected song has opened metadata before being
published. Queue-row ids remain distinct from catalog ids: repeated songs have separate timeline
uids and shuffle/jump/save resolve the document through its raw URI. A save compares
queue revision and place: an unchanged save writes nothing, a moved place updates the singleton
row alone, and only a changed queue rewrites its entries.

The queue is edited in place by `queue_edit.rs`, every edit an engine queue command, so the playing
row keeps playing at its position and the revision moves for the next save. `play_next` inserts
catalog documents as `Placement::Next` (right after the playing row); `add_to_queue` appends them
(`Placement::At` the queue's length, after the rest of the loaded order, unlike the desktop's
`Queued`); both build rows as `load` does, and into an empty queue they arrive paused on its first
row through `Resumption`, carrying the queue's shuffle so the listener's setting stays on
(`an_empty_queue_filled_by_add_to_queue_or_play_next_keeps_shuffle_on`). `remove_from_queue` names the row by the queue snapshot's `queue_id`;
removing the playing row moves on as the engine's removal does. `move_in_queue(from, to)` takes
SwiftUI's `onMove` convention, `to` being the row it lands before counted before the move (the
queue's length for the end), turned into the engine's landing row. `clear_queue` keeps the playing
row alone (Apple Music's Clear empties Up Next), everything where nothing is current. Each edit
reads the queue's revision and is refused `QueueChanged` if it moved before the command lands; an
unknown queue id is `UnknownQueueRow`, a row or gap outside the queue `QueueRowOutOfRange`, a
closed player `Closed`. An edit waits for the engine's answer, so the next `queue()` shows it.
The snapshot's `current` carries the playing row's `queue_id`, as `queue()` does, so a front end
splits history from up next by row, a repeated song included
(`the_playing_song_names_its_queue_row_as_the_queue_does`).

## Appearance and playback tools

**Theme and accent are Settings › Appearance** (`Appearance.kt`, `AppearanceScreen.kt`): `ThemeMode`
(*System*, the default, *Light*, *Dark*), *Pitch black* (off by default; where the theme is dark it
asks MaterialKolor for its `isAmoled` scheme, black surfaces, and blacks the player's base) and an
`Accent` (*Mauve*, the default, as on the desktop) or none, kept as `theme`, `pitch-black` and `accent` in the `appearance` preferences and published by `AppearanceStore` (`LibraryFeatures.appearance`). No
accent is the *Wallpaper* swatch, kept by a name of its own so it is told from nothing chosen yet
(`the_wallpaper_once_chosen_is_kept_apart_from_nothing_chosen`), and its seed is the wallpaper's
(`wallpaperSeed`, `system_accent1_500`); an accent is one of the
desktop's seven (`resonate-ui`'s `RESONATE` flavour, held equal by `AppearanceTest`, whose reading of `theme.rs` is a declared input of the unit tests, so a palette change is never answered from Gradle's build cache). The accent swatches are four to a row, spread across the page, and *Player background*'s two percentages are `CommitSlider`s with the player's 4 dp track. Either seeds a
MaterialKolor `TonalSpot` scheme (`schemeOf`), never the platform's `dynamic*ColorScheme`: One UI fills
the system surface-container roles with flat greys of its own, which greyed the mini player and the
scrolled top bars, so only the accent hue is taken from the system. **The ground is one of its own, not the accent's**: `schemeOf` (`Neutrals.PLAIN_GREY`) draws every neutral role of MaterialKolor's scheme again in the plain grey of its own luminance (`onPlainGrey`), as the desktop's neutral themes are, so every surface is a grey near-black or a grey paper with no hue of its own (`every_ground_is_a_plain_grey_whatever_the_accent`; a grey seed for its neutral palette is no answer, since the palette holds a grey's trace of chroma at every tone and tints the dark ones green) and the accent is left to controls, selection and text that means something; the tone ladder is MaterialKolor's own, so the contrast bars hold as they did. A cover's own scheme keeps the seed's neutrals (`Neutrals.OF_THE_SEED`, what `rememberSchemeOf` asks for), so the player's ground is the cover's, and `ThemeContrastTest` walks both. Type is the system face with tabular figures in every style (`ResonateTypography`, `tnum`, as the desktop's `theme::ui`), so clocks, lengths and counts line up down a list; row titles are tracked at 0.15 sp and headings a little tight. `ResonateShapes` rounds `extraSmall` to 12 dp, which is what an outlined text field, a menu and a snackbar wear, so no field sets a shape of its own. `ResonateTheme` builds one scheme and one `MaterialExpressiveTheme`
whatever the choice, so changing it never rebuilds the content below; it provides `LocalDarkTheme`, which
`ArtworkTheme` reads in place of the system's, as it reads `LocalPitchBlack`, and re-applies `enableEdgeToEdge` so the system bars' icon
colours follow the chosen theme rather than the phone's. Widgets and the launcher keep following the
system.

**The shell** (`ResonateApp`): the roots are Home, Library and Search (`rootScreens`) in a
`NavigationSuiteScaffold`, a bottom bar on a phone and a rail on a wide window; Settings is a page,
opened from the gear (`SettingsAction`) in each root's header. Each root has its own Navigation 3
back stack (`Navigator`), kept across Activity recreation with the selected root: choosing the
current root pops it to its base, and Back at the base of a root other than Home returns to Home; *Find it*
and *Search online* open Search at its base (`Navigator.selectAtRoot`), the online trail rooted again by
`SearchViewModel.search`.
Home stays composed beside the selected root. A pushed page slides a sixth of the width and fades
(300 ms), and the pop reverses it; the system's back swipe (`predictivePopTransitionSpec`) slides the leaving page wholly off, opaque, over the one beneath shifting a sixth of the width, since a fading or shrinking leaving page shows the page beneath through it; each page is a `Page`, a Scaffold with a large, medium or small
flexible top bar that stays `surface` when content scrolls under it (no scrolled container colour), a large or medium title in `ExtraBold`. A page led by a cover (`Page`'s `overCover`) has a small bar with no ground of its own over it: a veil of the page's ground, 60 % at the top, keeps the clock legible over any cover, *Back* and the actions stand on discs of the same ground (`OverTheCover`), and the title and the bar's ground arrive only once the headline has scrolled past (`SleeveReading`). A title
on a medium or large bar with no subtitle wraps to a second line rather than being cut, the bar growing
to hold it (*Measure with a microphone* on a 360 dp phone); a small bar's and a subtitled one's stay on
one line until the text is scaled up (`titleLinesAt`). Above the navigation bar sit the banners and the mini-player, so they show
on every page. They overlay the pages in a transparent bottom-aligned column, so page content
continues behind the mini-player's outer padding instead of ending at an opaque strip. The footer draws the page's `surface` behind itself, clear at its top and whole from 70 % of its height down (`GROUND_WHOLE_FROM`), so a row passing under the mini-player dissolves instead of showing as a cut sliver between it and the navigation bar. A page on a cover's ground names it (`WearFooterGround`, `FooterGround`), and the footer, the navigation bar and the rail glide to that colour, so no neutral strip lies under a tinted page. The measured
banner and mini-player height supplies each `Page`'s bottom content inset and floating-action-button
clearance, so the last items can scroll above the controls. The page is edge to edge, so the window
never resizes for the keyboard: `Page` shrinks itself by the part of the IME inset that covers it and
lowers its bottom inset by as much, so a focused field low on a page scrolls above the keyboard and the
mini-player's room is not counted twice. A text field's value is Compose state (a view model's
`mutableStateOf`, read on as a `snapshotFlow` where typing drives work, or `rememberSaveable`), never a
`StateFlow` collected back into it, whose frame of lag drops keyboard edits and moves the cursor. Each banner carries its own 8 dp above it and the column none,
and the mini player floats 12 dp clear of the bar under it (`CLEAR_OF_THE_ROOT_BAR`). The root labels take
one line each (`RootBar`, a 48 dp bar of our own over the gesture inset, icon over name with the accent alone marking the one shown, since the library's bar stands 64 dp; a rail is still the library's) with space between them and an ellipsis where needed, since at twice the text size
the last letter of *Bibliothèque* stood on a line of its own beside *Rechercher*.
The empty library's *Welcome* scrolls, so the banners arriving on a first scan never squeeze its
buttons. *Add music folder* and *Use Downloads* share a row where each has at least 168 dp and
both labels fit, leaving the full touch targets above the sync banner on a medium phone. A longer
translation or larger text can send the second button to a line of its own.

**The look is iOS's: covers lead, rows are unboxed, one thing acts.** Colour comes from artwork and from the accent on what acts; chrome is neutral and little of it is drawn. Nothing that only informs stands on a card or a tile: a row is an `UnboxedRow` on the page's own ground, an `IconTile` standing where a row's cover would for something to do (*New playlist*, *Add songs*) is the bare icon in `onSurface`, while one standing for a cover nobody has (a song or an album found online, a suggested list) is on the ground a missing cover has, `surfaceContainerHighest`, and the settings, the verdict and the readings of *Analysis*, the figures of *Statistics*, *Audio output*'s route and the welcome tour's entries are words on the page. Hierarchy is weight and size: headlines, section titles and figures are heavy with tight tracking, and technical facts (codec, rate, depth) are one quiet line in the text's own face (`SleeveType`, `SpecText`). A `SectionHeader` that has more to see is itself the link, its chevron after its title (`onOpen`), never a *See all* button beside it.

**A sheet is titled and divided in one voice** (`components/SheetWords.kt`): `SheetTitle` is its name in the heading's face with an optional quiet line under it and its actions at the trailing edge, `SheetSection` a smaller heading with its one action beside it (*Clear the loop*), both on `Sizes.gutter`, where the rows under them start and end; no divider stands under either and no section is worded in the accent, which is for what acts. In a sheet of choices the chosen row keeps the colours of the rest (`plainWhenChosen`), its check or radio saying it.

**A page about one thing is led by its cover** (`SleeveHeader`, `components/Sleeve.kt`; its arithmetic in `SleeveShape.kt`, held by `SleeveShapeTest`): album, artist, playlist, mix, *Favourites*, the served pages and Home's lead. The cover runs the page's whole width from the top of the screen, under the status bar, and dissolves at its foot (`SleeveFade`, smoothstep between 56 and 94 % of its height, `dissolvingAtItsFoot`) into a still ground drawn from it; the headline starts where the cover has gone, a size down past 24 letters and another past 48 (`HeadlineScale`), then the credit (`CreditLine`, the artist opening its page), a quiet line of counts and the shared format (`QuietLine`, `SpecText`). From 600 dp across, or in a short wide window, the cover stands beside the words, faded toward them and, off the window's edge, on its near side too; past a font scale of 1.3 it is shorter. **`SleeveTheme` wears the ground**: the scheme of the cover's seed with `surface` moved toward `primaryContainer` (`PageGround`, 60 % in the light, 38 % in the dark, black under *Pitch black*), gliding once over 280 ms; `ThemeContrastTest` holds both inks at 4.5:1 on it for seeds round the whole hue circle, at either contrast. **One primary action a page** (`PlaybackButtons`): *Play* the accent capsule (`PrimaryAction`), *Shuffle* a neutral disc beside it (`RoundAction`), tagged `play-all` and `shuffle-all`.

**Rows are dense**: a song is a 46 dp cover (`Sizes.rowArt`), two lines, a heart only on a favourite, the length and *More*; the playing row has its title in the accent and bars over its darkened cover. Settings rows stay `ListItem`s for their semantics, their icons in `onSurface`. `CoverCard`s carry no caption on the cover but a mix's reason badge and *Play* (*Home*, below). `EmptyState` is a bare icon over its words, with no tile behind it; *Welcome* leads with the five-bar mark (`ResonateMark`, the launcher's paths drawn in `primary`). No icon is a sparkle or a wand: statistics is a bar chart, a mix a queue, analysis a chart under a glass, restoration a plaster, *Never heard* a struck play. A sheet opened over the player (`SheetHost`) wears the player's scheme (`Sheets.worn`, set while `NowPlaying` is composed), so the song sheet matches the queue and zones sheets beside it. Song details are a specification sheet (`DetailRow`): the label in a 36 % column, the value beside it and a 48 dp slot for *Copy* in every row so the values line up, stacked above a font scale of 1.3. Every slider wears `CommitSlider`'s 4 dp track, the playback buffer's included.

**Settings is a page of navigation rows in six groups, the phones' shared root** (`SettingsScreen`,
`SettingsCatalog.kt`): a search field, then *Sound* (Equaliser, Sound processing, Audio output, Playback),
*Library* (Music folders, Library tools, Listening statistics, Made for you, Saved for later, Manage storage), *Online &
services* (Online features and Explore, the root's switches; *Suggestions picked by*, only while Explore is on; Download sources; Server, only while serving;
Scrobbling; Spotify), *Devices* (Device sync), *Appearance* (Appearance) and *App* (Playback
notifications, with *Allow* while refused; Check for updates, Android's alone so far; Welcome tour, opening the first-launch tour again; and the version, a
newer release told under it). Under the search the page leads with what the phone plays through (`SoundingThrough`: the route named large over the stream's format, opening *Audio output*), so *Sound* lists no *Audio output* row while it shows; a typed query hides the lead and finds the row, and both carry the tag `setting-output`. Every row is an icon, its page's title and
a one-line status, live where there is one to tell (the equaliser's *On · <curve>* or *Off*, the output
in use, the theme and accent). Search folds accents and matches word starts across a row's title, line,
group, the settings its page holds (`Setting.inner`, the one matched named in place of the line) and the
proper names it answers to (`Setting.names`), each row's words read from the resources first (`matchingSettings(words, query)`);
the equaliser's pages (*Headphone correction*, *Measure with a microphone*, *Room correction*,
*Listening test*, *Curves for other outputs* while one is kept) are rows only search lists
(`Setting.onRoot` false, their line led by *Equaliser ·*), so *AutoEq*, *room*, *ABX* or *microphone*
opens that page directly (`SettingsCatalogTest`). `UiSmokeTest` and `A11ySweepTest` find the list and
its rows by `settings-list` and `setting-<name>`.

**Banners** are three, all `LiveRegion`s: *Reading music folder*, *Syncing with your devices* or
*Fetching songs from your devices* (progress; a fixed label with the changing count and the bar
cleared from the semantics, so a count is never read again at every step) and the notice, which
says a failure or a status: a status fades after 6 s (`StatusNotice`, as iOS's notice), a failure stays until dismissed (`LibraryRepository.statusIsFailure`), and a later message replaces either. **A device paired with no other shows no *Syncing* banner as it connects** (`syncBanner`), only a sync asked for or songs on their way. **What the library finds by itself is silent by default**: *Tell me what the library finds by itself* in Library tools (`tell-findings` in `library-features`, off by default, `LibraryFeatures.tellsFindings`) gates the two notices the app raises with nobody asking, the songs hidden because their files are gone and the songs a sync landing kept, through `FindingNotices.shown` (`FindingNoticesTest`). Everything the listener asked for (a scan's *Read N songs*, filing, tags, deletion) and every failure is shown whatever the switch says, as is the live *Reading music folder* progress; the app starts no scan of its own. A liked song
shows *Added to favourites* on the snackbar with *Add to playlist*; the song sheet (`SongSheet`)
holds the song's actions, adding Equaliser, Audio output and Visualizer when opened from the
player, and *Remove from queue* from a queue row.

**The player** is one `PlayerExpansion` (saved across recreation, reopening expanded), a single `Animatable` the mini-player's tap or upward drag
and the system's predictive back all drive: `NowPlaying` is drawn while it is above zero, so the
mini-player and the page beneath are never two routes with two exit animations. The mini-player is
a 56 dp capsule (48 dp in a short window) lifted off the ground the footer wears, `onSurface` at 12 % over it
(`LIFT_OVER_THE_GROUND`, `LocalFooterGround`), so it takes a cover's tint and is never a neutral grey on a tinted page, raised by
a soft shadow (`CAPSULE_RISE`) and a hairline lit from above (`LIT_EDGE_ALPHA`, fading to `FAR_EDGE_ALPHA`; the pages stand over `RootBar`, `OVER_THE_ROOT_BAR`, so the bar never cuts that shadow), with the
cover a disc as large as the ring around *Play* (`DISC_SIZE`), as far from the capsule's end as from its top and foot, the title, artist, previous, play and next. *Play* stands in a thin ring that fills with the song
(`RingedByProgress`). The box holding both ring and button says *Song progress* with its percentage, never the ring
itself: the button covers the ring whole, and Compose leaves a node another covers out of what a screen reader finds. The title
and artist each keep one line at every text size, with the whole names still heard by TalkBack.
At twice the text size six lines in the capsule hid most of the first song in Library.

**The player's cover is the page** where an upright window has room for the controls beneath it (`PlayerCover.bleeds`, 440 dp, held by `SleeveShapeTest`): the screen's width from its very top (`BledCover`), a square or as much taller as the controls leave, up to three tenths over its width with its sides cropped (`PlayerCover.height`), veiled a little under the clock and dissolved at its foot, with no corner or shadow, *Close* and *More* on discs over it and the title standing on the dissolve. A shorter window, large text and landscape keep the framed cover and the header naming the album. *Play* is one solid 76 dp disc in the primary ink, and the room that still leaves is shared out in small parts, a double one above the titles (`SPARE_ABOVE_THE_TITLES`) and one below each group, so no single gap opens among the controls. The heart, *Shuffle* and *Repeat* are moved out by their buttons' own inset (`ICON_INSET`), so the icons end where the times and the titles do.

**The player leaves room for the cover or lyrics.** In one column the controls take at most two
thirds of the safe height. In landscape from 640 dp across they sit beside the cover, taking three
parts to its two below 480 dp high and half otherwise. Only the header and cover drag the player
down, so a drag on the lyrics scrolls them in either layout. The controls scroll when their last
row would fall outside the window. A short window loses the extra gaps around the transport
while its buttons keep their 48 dp targets.
At large text the title takes up to two lines, the artist one and the signal path up to two. **The lyrics take the room the volume leaves**: in one column, while the lyrics
show, the controls drop the volume row and the extra gaps (`roomForLyrics`), and the *Sing along*
row lines up with the lyric lines, so a pane on a phone holds several lines and its empty state's
button is never cut. `PlayerPresentationTest` checks the capsule and reaches *Zones*
(`player-zones`, the row's last button) in a short window at ordinary and double text size.

`NowPlaying` wears an `ArtworkTheme`
of the scheme of a 96-pixel sample of the cover (`rememberSeedOf`, `rememberSchemeOf`; a cover with no colour keeps the
app's primary). **A song change never passes through the app's own colour and recomposes the player once**: a seed outlasts its cover by `SEED_OUTLASTS_ITS_COVER_MS` (600 ms), since a cover still decoding reads as none; seeds and schemes are made off the main thread and kept (`LruCache`s), and the next song's cover, seed and scheme are made ahead, so a skip wears them on its first frame; the scheme steps with the cover and the title, and the ground alone glides, three `animateColorAsState`s read only in `drawBehind` (450 ms, `GROUND_GLIDES`), since a theme animated colour by colour changes a static composition local every frame and so recomposed the whole player (`ArtworkSeedTest`). Album, artist and playlist pages, which change colour once, keep the animated theme. It shows the cover or the lyrics, and opens the queue as a sheet. Its foot is a row of quiet peers with no label or container (`PlayerActions`, `PlayerPeer`): *Lyrics*, *Zones* and *Queue*, the open one a solid disc, each named to TalkBack (*Zones* with the zone shown where there are several). The sleep timer, the speed and the bookmarks are in the player's song sheet (*Sleep timer*, *Playback speed* and *Bookmarks*: `Sheets.sleeping`, `Sheets.pacing`, `Sheets.marking`), and only the sleep timer's countdown shows (`SleepReading`), while a timer runs. **The speed opens `SpeedSheet`** (`mobile.md`'s
*Zones*): the nine `speed_steps()` as a choice of one, each read as `Pacing.figure` writes it in the
listener's locale (*0,75×* in French), then *Pitch follows the speed*, a switch; a choice goes to the
zone shown (`set_speed`, `set_pitch_follows_speed`) and the sheet stays open. Where `Snapshot.speed_held`
names a `SpeedHold` the sheet says why above the choices (`Pacing.heldBy`: a listening party, a
listening test, an output that plays the song at its own speed) and the button speaks it, and a choice
made then is kept for after (`PacingTest`). **Bookmarks opens `MarksSheet`, the loop and the song's
bookmarks** (`mobile.md`'s *An A-B loop and the places kept in a song*): *Loop from here* and *Loop to
here* send `set_loop_start` and `set_loop_end` with no moment, so the ends land where the zone is heard
rather than where the last poll drew it; while a loop is held the sheet reads it (`Looping.reading`),
offers each end a little earlier or later (`nudge_loop`, B's only once set) and *Clear the loop*.
*Bookmark this moment* is `bookmark_here()` (off for a song played in place, which says it keeps
none); each bookmark is its time, or *1:23 · Chorus* once named (`Looping.named`), a press seeking to
it (`jump_to_bookmark`) and its menu offering *Name* (`NameBookmarkDialog`, a blank name clearing it
back to the time alone, `Looping.nameKept`) and *Forget*; the list is read again after each change.
**The seek bar draws the loop**: `CommitSlider`'s `band` (`Looping.band`, A and B as shares of the
length) lays a `tertiary` band over the 4 dp track, `LOOP_BAND_SEEN_THROUGH` opaque so the played
part shows through, with an edge (`LOOP_EDGE`) at each end set (`LoopingTest`). **The signal path
is one line between the times** (beneath them at large text), shrinking before it is cut (`SpecLine`, tag `signal-path`): while `Snapshot.signal_path` names one it reads the
source and the mode (`SignalWords.compact`, *FLAC · 44.1 kHz · 16 bit · Bit-perfect*, the mixer's
mode said short as *Mixed* by `SignalWords.shortMode` so the line fits a phone), wears the
route's icon (`SignalWords.icon`: phone, headphones, USB, Bluetooth, HDMI, car, renderer, Cast) and
says the route too to TalkBack (`SignalWords.described`); a press opens `SignalPathSheet`, which reads
the same flow so it moves while open: *Source* (codec, rate, depth, channels), *Processing* (each
stage in the chain's order, a resample or remix saying what it went from and to (a remix through a
fold naming the fold between, *stereo to mono to stereo*, `signal_from_through_to`), a balance
stage naming each active adjustment (`SignalWords.balanceDetail`: side and percent, swapped
channels, inverted polarity) and a dither or
rounding the depth it went to, or *Nothing is done to the signal*), *Output* (the route's name under
its kind where the two differ, `SignalWords.kindAbove`, the negotiated format, the Oboe path in the
output settings' words where it passes the mixer by, `SignalWords.way` and `outputPathWords`, since a
mixed path is the mode already, and the mode with a sentence of what it means). With no path (nothing open yet) the line is the song's
`Track.quality` and opens nothing. Its words are the `signal_*` resources
(`SignalWordsTest`). The title opens the album and the artist the artist; sliders draw a 4 dp track (`CommitSlider`'s `trackHeight`). The cover's gradient strength is *Player background* in Settings › Appearance (`backgroundStrength`, 0.7 by default, kept in the `appearance` preferences); at 0 the player has no coloured background, and with *Pitch black* it is black. *Now Playing intensity* (`nowPlayingIntensity`, 0.5 by default, `now-playing-intensity` in the same preferences, the slider under it with *Reset to default*) darkens or enriches that colour as iOS's does (`PlayerTone.top`, in HCT: at 0.5 the colour as it was, below it the tone dimmed by up to half in the dark theme and a quarter in the light and the chroma down to 0.6, above it the tone up 12 % to at most 95 and the chroma up 50 %), applied to the gradient's top before the strength sets its alpha (`PlayerToneTest`).
Album, artist and playlist pages wear the same theme from their first cover.

**Zones are the player's *Zones* sheet** (`ZonesSheet`, `PlayerZones`, `ZonePlan`; `mobile.md`'s
*Zones*): each zone a row with a radio (tap shows it), its output and what it plays
(`ZonePlan.line`), and a menu of *Hand the song over here* (another zone, while the shown one holds a
queue), *Rename* and *Remove* (not the first, confirmed); below, *Add a zone on <output>* for the
system default and every output offered, named after the output (`ZonePlan.nameFor`
numbers a taken name). A zone is added with the output's `AudioDeviceInfo` id and its route id
(`OutputRoute.id`), which is what is kept: `PlayerZones.bindRoutes` (at `initialize` and on every
device change) finds each kept route's current device id (`ZonePlan.deviceFor`) and binds it, since
Android hands ids out afresh. The *Audio output* page binds the shown zone (`selectOutput` is
`select_zone_output` with the route), so the first zone's output is kept too. `LibraryFeatures.tick`
reads the zones when `zone` or `zones_revision` moves and every eighth tick while there are several
(`ZonePlan.due`), and `QueueReads` reads the queue again when the shown zone moves. The media session,
notification and widgets read the snapshot, so they follow the zone shown (`ZonePlanTest`,
`QueueReadsTest`), save that the session speaks for a zone heard elsewhere while the one shown is
silent (*Audio and lifecycle* above).

**A zone may play on a network renderer** (`upnp.md`'s *On the phones*). The sheet's *Network
renderers* section is a *Find renderers* row with a switch (`NetworkRenderers.look`, kept as the
`renderers` preference, off by default, and applied at `initialize` by `begin`, which never turns a
search off: a zone kept on a renderer had the boundary search already); its supporting line counts
those found, read every two seconds while the switch is on and the sheet open. Each zone's menu has
*Play on a renderer* (a dialog of the renderers found, a radio on the one it plays to, each with its
host) and, on one, *Play on this phone*; the row names the renderer before the device
(`ZonePlan.heardOn`). The *Audio output* page takes its zone off a renderer before binding the device.
Kotlin holds a `WifiManager.MulticastLock` (`resonate-renderers`, apart from sync's) while the
boundary searches and the app is in the foreground (`NetworkRenderers.foreground`), released in the
background and at `stop`. **Every multicast lock is a `MulticastHearing`**, which takes,
under one monitor, only what the engine `begin` named asks and refuses everything once `stop` ran, so a
settle that ends after `stop` behind a native call cancellation cannot stop never takes the lock again,
and an earlier engine's late answer moves nothing the open one set (`MulticastHearingTest`). A song played in place holds a `WifiLock` (`StreamingWifi`,
`resonate-streaming`, under `WAKE_LOCK`) while the transport plays or loads it (including on another
zone named by `heardElsewhere`), released at pause, stop
and `handleRelease`, so power saving with the screen off does not starve a hi-res stream
(`StreamingWifiTest`). Below the switch, *Add a renderer by address*
(`RendererAddressDialog`) takes the address of a renderer's description and lists those added, each
with *Remove*; `NetworkRenderers.add` and `forget` keep the boundary's list in the `renderers`
preferences as `renderer-addresses` (a string set) and `begin` adds it again, so a renderer
given by address is listed and offered to a zone with the switch off. **Cast receivers are in the
same section** (`cast.md`'s *On the phones*): *Find renderers* looks for them too (the same
`MulticastLock`), the dialog of renderers lists them with their host under *Google Cast ·*
(`ZonePlan.rendererLine`), and *Add a receiver by address* (the same dialog, an address or host
name) is kept by `NetworkRenderers.addReceiver` and `forgetReceiver` as `receiver-addresses` and
added again at `begin`. *What renderers play* (`RendererFormatsDialog`) lists every renderer found
and every one tried (`NetworkRenderers.learnt`, read at `begin`), with *Try* (`NetworkRenderers.learn`,
one at a time on `LibraryFeatures`' scope through `holding`, never the ordered worker, since a run
lasts up to a minute and a half) and *Forget* (`forgetWhatItPlays`), showing each trial's sentence as
it comes back (`upnp.md`'s *On the phones*).

**The catalog is offered on the network from the *Audio output* page** (`upnp.md`'s *On the
phones*): under *The catalog on the network*, *Offer the catalog on the network* is a switch
(`CatalogOffering.share`, kept as `share-catalog-on-network` in the `library-features` preferences,
off by default, and applied at `initialize` by `begin`), its note saying what a control point on the
Wi-Fi can do with it. *Name on the network* is a field under it with *Rename* (`CatalogOffering.rename`,
enabled while the text differs from the name kept; the name the boundary answers is kept as
`offer-name` in the same preferences, empty for *Resonate*, and told by `begin` before the switch). Kotlin holds a `WifiManager.MulticastLock` of its own (`resonate-catalog`,
apart from the renderers' and sync's) exactly while the boundary offers, read back from
`catalogSharedOnNetwork` after every change, and released at `stop`; the server itself lives as long
as the player the service holds (`mobile.md`). The settings search finds the page by *Offer the
catalog on the network*, *Name on the network*, *Media server*, *UPnP* and *DLNA*.

**The queue sheet** lists the devices that handed off (one row), History, the playing row and Up
next, the window the repository read (`QueueView.first`, `total`; the header counts the whole queue
and a jump or move adds `first`), each end a row counting the rest (`queue_earlier`, `queue_more`)
that widens it; a handle drags a row (`Reorder`; rows that leave the list mid-drag leave the dragged one's way, and
the drop is named against the list and anchor as they stand, beside the neighbour it was dropped next
to (`namedMove`, `ReorderTest`), so a song ending mid-drag moves the row dragged; a dragged row that
itself begins playing or is removed ends the drag with no move; a drop over a list that changed
meanwhile shows the engine's order), sent as `queueLanding(from, to)` since the engine's
`move_in_queue` counts the landing row before the move, so a downward drag adds one and the end is
the queue's length. *Save queue as playlist* and *Clear* sit in its header; *Clear* asks first (history and up next go, the playing song stays), and a swipe the engine refuses puts its row back after `UNREMOVED_AFTER_MS`, as a playlist row does.

**Home is the listening feed in iOS's order** (`HomeScreen`, `HomeLeadSleeve.kt`, `HomeShelves.kt`, `HomeFeed`, `JumpBackIn.kt`, `ListeningGlance.kt`, `ListeningGlanceCard.kt`; `ios.md`): the lead, *Jump back in*, *Made for you*, *Recently added*, *Artists you play*, *Browse your library*, *Your playlists*, *Your listening* and *Listen together* (the party, the paired devices, *Remote control* and the handoffs); an empty catalog shows *Welcome* (`WelcomeWords`, the words and buttons without their own scroll, so they sit in the feed's `LazyColumn`), then the playlists if any and *Listen together*. A pull rescans, loads the playlists and reads the feed afresh (`HomeViewModel.pull`, `PullToRefreshBox`). **The lead** (`HomeLead.of`, `HomeLeadSleeve`) is the song loaded, playing or where it was left, as a sleeve: *Playing now* or *Where you left off*, the title (opening the player), the artist and *Pause* or *Resume* (`home-resume`); with nothing loaded, the album heard last with *Play*; with neither, the page is titled by the greeting, which under a lead is the bar's title once the headline has scrolled past. A lead arriving over a feed standing at its head keeps the head in view (`HoldAtItsHead`). **Jump back in** is a shelf of the albums of the last `SONGS_READ` (100) songs heard (`JumpBackIn.heardLately` over the default filter), each album once at its latest song (`HeardAlbum`), keyed by `album_key` and cut to `ALBUMS_KEPT` (8) (`JumpBackIn.albums`), absent with none. **Browse** (`BrowsePlaces`, tag `browse-tile`, the empty Search page's too) is *Favourites*, *Recently added*, *Most played*, *Never heard*, *High resolution* and *Saved for later* as an icon and a name each, two across, three from 600 dp and one past a font scale of 1.3; **Made for you** is `HomeFeed.mixes` as `CoverCard`s with *Play* on the cover (`PlayOnCover`, *Play <name>*), its *See all* `Screen.Suggestions`; **Recently added** a snapping row of large album cards (the edge 200 dp scaled by the font, at most 260 dp), each with its *Play*, and a row shown from its start stays at its start when an album arrives at its head, as every `Shelf` does (`rememberRowHeldAtItsHead`, `ShelfHeadTest`), where a row keyed by item would hold on the item it showed and leave the new one off its leading edge; **Artists you play** the most played artists with their play count. **See all opens the Library on its shelf and order** (`LibraryOpening`, `LibraryShelf`, `showLibrary`): *Recently added* the Albums by recently added, *Artists you play* the Artists by most played, *Your playlists* the Playlists, as a shared playlist's invitation arriving does; `LibraryFeatures.libraryOpening` carries it and the Library screen takes it once (`LibraryOpeningTest`). **Your listening is a glance** (`ListeningGlance`, `ListeningTrend`, iOS's port through the `Words` seam): the last seven days' time with its pace a day and the trend on the week before, a chart of the seven days ending today (today in `primary`, a dashed average line), and the facts (a run of days, the weekday heard most, all time, songs heard); a listener away this week reads all time and when they last heard, with no chart; it opens Statistics, and its words are made at composition from the raw `ListeningGlance.Heard`, so a new language reaches them. **Your devices** lists the paired devices this phone may drive (`mayDrive`), each opening `Screen.SyncDevice` (`SyncDeviceScreen`, the zones of that device alone), then *Remote control* (`Screen.Sync`) and the handoffs (`HandoffRow`, shared with the queue sheet); **Listen together** opens the party. **The feed is one process-lived read** (`HomeFeed`, `LibraryFeatures.home`), keyed by `HomeMoment` (the catalog revision and the local day): its three parts (the shelves, the suggestions, the listening) are read concurrently on the IO dispatcher, each `StateFlow` set only when its value moved, one read at a time (an ask meanwhile is owed once and awaited), and the moment kept only when all three succeed, so a failed part is read again. It is asked on resume, on every `catalogChanges` (which a counted play moves), when the player collapses over Home and by the pull; Home no longer reads `statistics` for itself (`JumpBackInTest`, `HomeMomentTest`, `ListeningGlanceTest`).

**Library** is a pager of Songs, Albums, Artists and Playlists under two lines of its own and no app bar (`LibraryHeader.kt`). **The first names the shelves and is the title at once** (`LibraryMasthead`): the four in heavy type spread across the width, the chosen one in `onSurface` and the rest quiet, scrolling sideways where they do not fit, each a `Role.Tab`. It never moves. **The second is the band** (`LibraryBand`): what the shelf plays or makes (*Play* and *Shuffle* on Songs, *New playlist* on Playlists: create, import, paste a link), under it a line of what it holds (`FactsLine`, tag `shelf-facts`: beside the buttons the count and the length were cut), and one capsule of *Search*, *Arrange* and *More* in the same places on every shelf (`LibraryTools`; *More* holds Settings, the folder, rescan and Library tools); it rides away as the rows scroll and returns on a scroll back (`RidingBand`, `BandedShelf`). **A page with a header of its own takes the pinned scroll behaviour** (`Page`): the collapsing one learns how far it may collapse from the title bar it draws, and with none drawn it swallows every upward scroll (`ShelfScrollTest`). *Arrange* (`ArrangeMenu`) is the shelf's orders, and on Songs the filters too, tinted while one is set, the active ones as chips under the band. **Playlists** is one grid led by *Favourites*, a heart on the solid accent (tag `favourites`), a *New playlist* tile beside it while there are none, then `PlaylistCard`s as wide as Albums' (a shared, followed or saved-search list says so before its count) and *Party* a row at the foot. The pager and the names stand over an empty catalog too, since playlists arrive from other devices before any folder is granted. **A sort menu lists only the orders**, in compact 48 dp rows (`MenuEntry.Choice`): choosing the order already held flips its direction, which its arrow shows (a *Descending* switch under seven rows made the popup overrun the list and the notice). A catalog read (`catalogRead`) never emits a spinner over a result it held, so a page subscribed again
keeps its rows, and the Albums and Artists tabs keep their scroll across a reload. Favourites and the counts read the repository's whole catalog, never the
song browser's filtered page. A completed favourite write updates the catalog, the browser, the
queue, the snapshot and the open playlist in place (`setFavourite`) before the catalog is read
again. A playlist is a spinner until its rows arrive (`playlistLoading`; selecting one clears the
previous rows at once); a read that throws is `Loaded.Failed` with *Try again* (`playlistUnread`), never an
empty playlist offering *Add songs*. Likewise a catalog whose first `refresh()` failed (`LibraryRepository.unread`)
draws Home and Library as unreadable with *Try again* (`reread`), and *Welcome* only once a read has succeeded with no songs.

**Search is one page of the library and online**, as iOS's: the library's answer (songs, albums and
artists, `search_library`, at most 500, the *Songs* chip saying how many it lists, *Show more* reading on,
one page at a time behind a spinner, rows kept once by id)
then an *Online* section of the best five songs and three albums and artists, each with *See all*
(`OnlineView.Found`, a nested page with Back) and a line naming what is still awaited. Typing asks the three
online kinds in a chain after 450 ms (`SearchViewModel.askTop`, an answer per spelling kept); a link shows
the online page alone; its header stays `surface` under a scrolled list, as a `Page`'s bar does, and its actions wear the same `onSurfaceVariant`; with online off the section, and a link's page, is one card that turns it on. Each
level of the online trail keeps its own scroll, so Back returns to where that page was. The last ten queries are
kept in `library-features` as `recent-searches` (`keepRecentSearches`, `keptSearch` puts a typed one first
and never a link) unless *Remember recent searches* in Library tools is off (`remember-searches`, on by
default; turning it off clears them); a library search asks `highlights` once for every title, artist, album
and artist name it shows, waited for with the answer so rows never light late, and `lit` draws the
UTF-16 ranges emphasised over the rest.

**Artwork** is asked at the size drawn (a bitmap already decoded is drawn on the first frame, `cachedArtwork`, so a cover scrolled back into view never flashes its placeholder): `ArtworkSizes.edgeFor` picks the bucket (96, 192, 384, 512,
768 or 1024 px) holding the composable's size in pixels, and `LibraryFeatures.artworkBitmap` decodes
by *picture* and bucket into a 32 MiB `LruCache` (JPEGs for the session thumbnail in 16 MiB), so
the twelve songs of an album decode one image and a picture never goes stale. A cover redraws when
its song, art revision, the generation or the song's stamp moves (`ArtworkClock`): the stamp moves
for the songs `art_changed_since` names, so an enrichment finding one cover refetches that song's
alone, and the generation moves only where everything may have changed (a scan, an explicit
refresh). Missing art is a quiet `surfaceContainerHighest` square with a note. A picture the boundary
hands over as bytes (an artist's portrait, the sleeve of a release the library lacks, a recognised
song's cover) is decoded at the bucket drawn into a 16 MiB `LruCache` (`rememberPicture`), keyed by the
bytes' hash or by the release group, so a sleeve scrolled back into view is neither fetched nor decoded
again.

**An artist is drawn by the fetched portrait** in every list and shelf of artists and in the search
(`ArtistPortrait`, over `rememberArtistPortrait`), the song's cover where none is kept
(`ArtistPortraits.drawn`), as on iOS. The portrait is `artist_portrait` of the song's `artist_mbid`, a
catalog read through `rememberPicture`, so scrolling a list asks no service for anything; the
portraits are read again when the enrichment reports another count (`portraitGeneration`).

**Online search results wear their covers** (`online_cover`): a song by its release and group, an
album by its group, an edition by its release, the row's icon standing as the placeholder and where
there is none or the request fails (`CoverTile`); a release's numbered track list keeps its numbers.
`OnlineCovers` keeps at most 8 MiB of the thumbnails, shares one request between rows asking at once,
remembers a release with no cover, asks again after a failure and asks nothing with online off
(`OnlineCoversTest`).

**Collection pages** (album, artist, playlist, mix, favourites) are led by their sleeve (above) with the song
count and length and *Play* and *Shuffle*. A mix's or suggested list's *Include suggestions* (`ExploreMixToggle`, while Explore is on) is one row in the header under Play and Shuffle (`CollectionHeader`'s `below`), as wide as they are: the Explore mark, the words with the feed's state as their second line (offline, finding, failed with *Retry*, no service, nothing found) and a switch, with no card, toggled as one `Role.Switch` target; never a chip centred over empty sides or a note on a line of its own. Albums keep disc and track order (`album_tracks`); an artist
page lists their albums and songs, its profile read by its own `ArtistViewModel` (never the shared
`LibraryFeatures.artist` that Details reads, so another artist's page cannot lend it theirs) and each link
listed once, its album cards saying the year alone, since the page names the artist. **What the artist's discography holds that the library lacks follows, greyed** (`mobile.md`'s *The releases and songs an artist lacks*): `ArtistViewModel` asks `learn_artist_discography` and then `learn_artist_songs` until it answers 0, then `learn_artist_covers` the same way, reading the page again (`Retry`) after each batch, and the page follows the albums with *Not in your library · N releases* (`UnheldReleaseCard`, the release's sleeve (`unheldReleaseCover`, read when `ReleaseNotHeld.covered`) at half strength, a placeholder until it arrives or where none was found; a press opens `UnheldReleaseSheet`, which reads the release's songs and offers *Download N songs*, *Save N songs for later* and a row for each) and the songs with *Not in your library · N songs* (`NotHeldSongRow`, the first twenty and *Show all*, each a press to download through `Downloads.request`, its *More* the online song sheet). Play, Shuffle, the summary and the selection read the songs held alone; offline the lists kept are drawn and nothing is asked (`firstOf`, `releaseLine`). An album's rows are a tracklist:
the number, the title and the length at the trailing edge (`TrackRow`'s `TrackNumber`), the song's artist as its second line, every row (a favourite's heart sits beside the length). **The songs of its release the album lacks stand at their places, greyed** (`mobile.md`'s *The songs an album lacks*): `AlbumViewModel` reads `album_songs_not_held` with the album's songs and, once for the page it opens (`init`), asks `learn_album_songs`, reading again (`Retry`) where songs landed; `discsOf(tracks, notHeld)` lays each in by disc and position as an `AlbumRow.NotHeld` among the `AlbumRow.Held` ones (a disc holding no song yet standing in its order, and the headings shown once the release has more than one disc, `LibraryLogicTest`), and `NotHeldSongRow` is the number, the title and its artist and length in `onSurfaceVariant`, a download button and *More* (the online song sheet: *Save for later*, *Download…*); a press downloads through `Downloads.request` as an online row does, the row says *Finding the song…* or *Downloading…* while its job stands (`DownloadPlan.standing`) and TalkBack hears *Not in your library*. Play, Shuffle, the summary and the selection read the songs held alone; offline, or for an album no strict lookup matched, the page is as it was (`NotHeldRowsTest`). A playlist cover is `MusicPlaylist.covers`: none shows an icon on `secondaryContainer`, a designed tile rather than missing art,
one to three the first song's picture, four a 2 by 2 (`PlaylistCover`). A playlist adds songs through
a searchable multi-song picker over the batched add seam, opened from an *Add songs* row aligned with the songs under Play and Shuffle, or from the button in the empty playlist's words; rename, revision-checked moves and removal,
delete and undo are the native calls. A row plays its list from the position tapped
(`Playback.play(tracks, index)`), so a repeated song selects the row pressed.

**A playlist is written to a file and read from one** with the system's document pickers
(`PlaylistFiles`): *Export playlist* in a playlist's menu asks for M3U8, PLS or XSPF, writes
`export_playlist`'s text and then asks where with `CreateDocument`, a half written file deleted;
*Import playlist file* in the *New playlist* menu reads an `OpenDocument` pick off the main thread, no
more than 8 MiB and a byte (`import_playlist_file` refuses past 8 MiB), opens the playlist made and
says how many of the listed songs were found. A picker dismissed or absent says nothing.

**A song removed from the queue can be put back** (`QueueUndo`, `LibraryRepository.removeFromQueue`):
the removal keeps each row's place in the whole queue, and a snackbar offers *Undo*, which inserts
the runs at those places (`insert_in_queue`), several coming back whole. It lapses, saying so, once a
row left behind is gone or another zone is shown, and is not offered where a removed row is no song
of the catalog (a served or streamed one). The queue sheet covers the shell's snackbar host and
notice, so while it stands it shows the offer and `StatusNotice` stacked at its bottom above the
navigation bar (`QueueSheetBody`, `QueueUndoOffer`, `queueSheetOpen`), padding the list's end by
the overlay's height so the last row scrolls clear while the shell suppresses its own notice so
TalkBack reads it once. A removal by
an outside controller offers none (`QueueUndoTest`).

**Songs are multi-selected from every list of songs** with one helper, `Selection<K>` (`Selection.kt`):
a set of row keys, `begin`, `toggle`, `selectAll`, `retain` (rows that left the list are dropped, so a
delete or a filter never leaves a ghost), `picked(items, keyOf)` (the chosen items in the order the
list shows them) and `row(key)`, the `RowSelection` a `TrackRow` takes. A screen owns its `Selection`
(`rememberSelection`) because it must swap its own top bar; the key is the track id, except where a
song can repeat (a playlist's `PlaylistEntry.key`, the queue's `rowKey`). A long press on a row
(haptic `LongPress`) selects it, a tap toggles while any row is selected, and toggling the last row off
leaves selection; the row's trailing *More* button is hidden while selecting and is how a row's menu
stays reachable otherwise. A selected row draws a check over its cover (or number) on `secondaryContainer`
and says `selected` to TalkBack, which also gets a custom action *Select <title>*. While selecting,
`Page` (and `CollectionPage`, the Search scaffold and the queue sheet's header) show `SongSelectionBar`
in place of the title bar: *N selected* (a polite live region), *Clear selection* (Back does the
same), *Select all* (of what the list shows: the artist page's folded five, Search's songs of the
chosen scope), *Play* (the selection, in list order), *Add to playlist*, *Add to favourites* or
*Remove from favourites* (the latter when every selected song is one), and in *More* *Play next*, *Add
to queue*, the list's own removal (*Remove from playlist* on a list playlist, *Remove from queue* in
the queue; `SelectionRemoval`) and *Delete N songs* where every song's folder is writable
(`songDeletable`; confirmed by the one `DeleteSongsDialog`). Every action clears the selection. The
songs are re-read from the catalog (`findTrack`) first so the favourite state is live. The boundary has
no batched favourite or removal, so `LibraryRepository.setFavourites`, `PlaylistViewModel.removeAll`
(positions from the last, each against the revision the one before made) and `PlayerViewModel.removeAll`
loop the single native call inside one worker request; queue inserts, add-to-playlist and deletion
are the existing batches. Songs, Album, Artist, Favourites, mixes, a playlist, Search's songs and the
queue select; Home, Statistics and Identical songs do not. The Library pager clears the selection
when the page changes (`SelectionTest`).

**Lyrics** are a `LazyColumn` of `LyricLine`s following the native `LyricFrame` (`mobile.md`'s
*Lyrics*; the frame is computed only while a lyrics pane is open, `watchLyrics`). The active line is
full size and ink, the rest 0.94 scale at 38 % alpha with the distant ones blurred, a wipe colouring
each line's words by their UTF-16 ranges, the edges faded. A drag pauses following for five seconds
and offers *Follow lyrics*; tapping a timed line seeks. Blur is dropped where animations are off
(`ANIMATOR_DURATION_SCALE` zero) or TalkBack is exploring (`rememberCalm`). A pane with no lyrics scrolls its empty state (`NoLyrics`), since large text makes it taller than the room above the controls and an unscrolled column squeezes its last child, the button; `EmptyState` itself cannot scroll, as many callers put it in a `LazyColumn` item.

**The player's lyrics pane carries the *Sing along* switch** (`SingAlongSwitch`, `SingAlong.kt`, under
the lyric lines in `LyricsPane`): a row with a Material switch, toggled as one `Role.Switch` target.
The wired pane reads the shown zone's `sing_along` from the snapshot (`singingAlong`, through
`snapshotPart`) and `ModelLyricsPresses` presses `setSingAlong` through `LibraryRepository.request`,
so the switch shows what the engine published. A refusal (`SingAlongRefusal`, worded by `words` into `sing_along_mono`,
`sing_along_surround`, `sing_along_not_stereo` and `sing_along_untouched`) is said beneath it while the
switch stays pressable, so a choice made on a mono song can still be turned off
(`SingAlongWordsTest`). The choice is kept per zone by the boundary (`mobile.md`'s *Lyrics*).

**The equaliser is one page, the curve drawn and shaped where it is drawn, the phones' shared page**
(`EqualiserScreen`, `eq.md`'s *The phones*): the boundary's parametric curve, any number of bands up to
32, through core's `Profile` and the engine's `Equalisation` fallback. The engine holds one curve at a
time; which one is the route's business (below). From the top: *Equaliser* (the switch, its line the
curve's name and *Every output* or the output keeping it, *Off · Original sound* when off) and *Only for
<output>* while the route is known (`SwitchRow`s); the graph, always shown (`EqualiserGraph` in an
`EqualiserCard`, its height 10/16 of its width held to 180 to 340 dp, `graphHeightDp`, the level labels
in a gutter of their own, `GraphFrame.gutter`, so no handle covers them); the band chips `1 … n`
(`BandChips`, a `LazyRow` keeping the chosen chip in view, faded over its last 24 dp while it scrolls
on, `fadedTowardTheEnd`) with *Add band* fixed at its end. The gutter belongs to the outer row so the
scrolling chips stay inside the edges of the graph and band card at either end of the list. Below
them are the chosen band's card (`BandCard`); *Preamp* (*Level*, its value, *Fit* and the note *Fit brings
the queue's loudest peak to full scale.*); *Presets* (a `LazyRow` of `FilterChip`s opening on the chosen
one, its line beneath, or *Your own sound, shaped on the graph above.*); *Corrections*, rows to the
pages `Screen.HeadphoneCorrection`, `Measurement`, `RoomCorrection`, `ListeningTest` and, only while
another output keeps a curve, `OutputCurves`, each with a line (room correction's `roomStatus`: *No
response chosen*, *On · <name>*, *Off · <name>*). *Reset curve* is the top bar's overflow menu,
confirmed (`ConfirmDialog`). Every page is a `SettingsList` of `SettingsParts.kt`'s rows, and each
sub-page has its own ViewModel scoped to its entry, so a measurement or a listening test ends when its
page is left. On the medium phone the graph and the band card fit one screen above the mini-player once
the top bar has collapsed.

**A drag that starts on a handle edits it; one that starts anywhere else scrolls the page**
(`Graph.kt`). A handle's hit area is the 48 dp square around it (`GraphFrame.held`, the nearest where
squares overlap, as the ten octave handles of a 411 dp phone do; `EqualiserScalesTest`). A press inside
one consumes the gesture and chooses the band, and a move past 2 dp places it (`GraphFrame.placed`:
sideways the frequency, up and down the gain, a gainless filter keeping its gain), shown as a draft
(`hold`) with the drawn range frozen at the press; a press anywhere else consumes nothing, so the list
scrolls, and nothing is added by a tap. Release commits; an up the gesture did not see (the synthetic
cancel, which arrives consumed), a pointer gone or the gesture's coroutine cancelled releases the draft
instead (`release`). **Every gesture has an accessibility equivalent**: each handle is a 48 dp
semantics node (`band-handle-N`, *Band N*, its type, frequency and gain) whose click chooses it and
whose custom actions *Raise the gain* and *Lower the gain* (`GAIN_STEP_DB`, half a decibel, for a
filter that carries gain) and *Raise the frequency* and *Lower the frequency* (`HERTZ_STEP_OCTAVES`, a
third of an octave) commit at once (`withNudgedGain`, `withNudgedHertz`), so TalkBack and Switch Access
reach what a drag does; the chips, *Add band* and the card's sliders are the rest of the way in.

**The band card is the exact way in** (`BandEditor.kt`, `Controls.kt`, `Entry.kt`): *Band N · <type
▾>* (a menu of the eight filters) and *Remove*, wrapping under the title where the line is too narrow,
then *Gain*, *Frequency* and *Width* as `MeasureControl`s: a label, the value as a `TextButton` and the
shared `components.CommitSlider` with its 4 dp track (`centred` for gain and the preamp, filled from
0 dB; frequency and Q on a log scale, `LogScale`), whose inactive part is `outline`, 3:1 against the
card; *Gain* is off and reads *Not used by notch* (and so on) for a filter that carries none. Pressing
a value opens `ExactEntry`: the value selected, its unit, its reach (*From -24.0 dB to +24.0 dB*), a ±
button for a signed value, since a decimal keyboard need not offer a minus, and *Set* only while the
text reads inside the bounds (`Measure.accepted`; `typedNumber` takes a sign, `dB` and either decimal
mark, `typedHertz` also `Hz`, `kHz` and `k`; `EntryTest`). *Add band* puts a peaking band at 0 dB and
Q 1 in the middle, on a log scale, of the widest gap between the bands and the 20 Hz and 20 kHz ends,
the gap nearest 1 kHz and then the lower winning a tie (`freeHertz`: 1 kHz on an empty curve, 707 Hz
beside the octave layout), appends it and chooses it; *Remove* chooses its neighbour
(`chosenAfterRemoving`). A band is always chosen while the curve shows any (`chosenBand`), so the card
stands from the first frame (`EqualiserCurvesTest`).

Selecting one of the boundary's named presets (`equaliser_presets`, handed over in `equaliserInfo`;
`eq.md`'s *The phones*) enables the equaliser and stores its name and curve through the existing
preferences; boosted presets lower the preamp to leave headroom, except Bass only: it raises the three
lowest octave bands, leaves every other band flat and the preamp at zero, so the rest is never lowered.
Editing a band or the preamp clears that preset name. An empty flat curve shows ten octave handles and
chips (31.25 Hz to 16 kHz, Q sqrt(2), `editable`), creating the bands only on a committed edit. An
AutoEq or imported profile keeps its filters, frequencies, Q and preamp; its bands are the handles as
they are, never converted to the octave layout. *Fit* beside the preamp's level sends the shown curve to
the player's `fitted_preamp` at the stream rate, through the room correction applied (`fittedPreamp`,
off the main thread) and commits the answer as a preamp edit, clearing the preset name; it is off with
no bands. Every edit of a band or the preamp (a handle, the card, an accessibility action, an added or
removed band, an exact value, *Fit*) switches the equaliser on, as a preset does (`withCurve`); only the
switch turns it off, and confirmed *Reset curve* removes every band and returns the preamp to zero
without changing that switch. An edit is shown at once as a draft over the stored curve; the draft goes
once the repository has tried it, so a rejected curve falls back to the stored one. The drawn response is
the stage's arithmetic at the stream rate (48 kHz with nothing open, so the graph never reads empty);
the native boundary validates the whole curve before sending any commands, and sends only fields
that changed. ReplayGain, true-peak clip
prevention, resampling quality/phase and experimental lossy restoration use existing engine
commands, never a platform equaliser running beside the Rust chain.

**Playback is a page of its own, the desktop's Playback category** (`PlaybackScreen`, Settings ›
Sound › Playback): *Carry the queue over* (`resume`, on), *How shuffle orders the queue* (`shuffle-style`,
Smart) with Smart's three switches (`shuffle-spreads-artists`, `shuffle-spreads-albums`,
`shuffle-fresh-first`, each on, shown only under Smart), *A skip repeats the queue*
(`skip-repeats-queue`, on) and *Previous restarts the song* (`previous-restarts`, on), the desktop's
keys and defaults, kept in `playback` beside the sound settings and sent as `PlaybackPreferences`
(`mobile.md`'s *Playback behaviour*).
Sound settings live in app-private `playback` SharedPreferences with named enum values, separate
from the document schema; the curve is EqualizerAPO text under `equaliser-curve`. Unknown enum values fall back to the native defaults;
an unreadable curve reads flat. The ordered repository worker restores these preferences before
allowing playback actions, sends edits and commits each completed gesture off the main thread.
Sliders keep an in-progress value locally and commit on release, avoiding a file write or stream
rebuild for each motion event.

**A curve may be kept for one output, as iOS's** (`OutputRoutes.kt`, `OutputCurves.kt`). The route in
use is `OutputRoute(id, name)`: the output the Oboe stream opened on (`output_device`), else the one
`AudioManager.getAudioDevicesForAttributes` says media would take (so the right curve is read before
the first song opens and while paused), found among `audioOutputs` by device id. The id is versioned
(`v1:<kind>:<which>`) and never holds an `AudioDeviceInfo.id`, which Android hands out afresh: `kind` is
speaker (both speaker types), earpiece, wired headphones, wired headset, bluetooth (A2DP, SCO, BLE, hearing aid, so
a headset on either profile is one route), usb or hdmi, and `which` is the Bluetooth address, else the
product name (a USB card number moves between plugs; neither needs a permission). The name shown is
the output page's title (`outputName`). `OutputWatch` (started by `LibraryFeatures.initialize`, stopped
by `stop`) registers an `AudioDeviceCallback` and is told the stream's device every tick; each change
reaches `LibraryRepository.outputRouteChanged` on the ordered worker, which reads the stored
preferences with the bound curve, else the shared one, has `worn_output_setup` lay the route's chosen
setup over them (`mobile.md`'s *Setups of an output*) and sends them where they differ from what
plays (`followRoute`), writing nothing; the setup's room reaches `RoomCorrectionState` through
`LibraryRepository.roomWorn`, applied without touching the stored switch. Each change also describes
every output to the boundary (`outputDevices`: the device id, its `RouteKind` by `routeKindOf`, its
`outputName`, and whether `getAudioDevicesForAttributes` names it for music;
`LibraryRepository.describeOutputDevices`), which is how the signal path names the route
(`mobile.md`'s *The signal path*, `OutputRoutesTest`).
`PlaybackPreferencesStore` keeps a bound curve in `playback` beside the shared one:
`equaliser-curve-for.<id>` (EqualizerAPO text), `equaliser-curve-name-for.<id>` and
`equaliser-route-names.<id>`. While the output in use is bound every edit (graph, band card, AutoEq,
import, measurement, reset) writes its curve and the other choices still go to the shared keys
(`write(preferences, route)`); an unreadable bound curve reads as the shared one. *Only for <output>*
on the equaliser page binds the curve playing to that output or unbinds it, falling back to the shared
curve at once; *Curves for other outputs* (`OutputCurvesScreen`, a Corrections row shown only while
another output keeps one) lists the rest, each *Forget* confirmed and told in a notice (Android's idiom, where iOS offers Undo). The equaliser switch and
room correction stay one for every output, as on the desktop and iOS
(`OutputRoutesTest`, `OutputCurvesTest`, `PlaybackPreferencesTest`), but for a named setup.

**Setups of the output in use are chosen on the output page** (`OutputScreen`, *Setups of <output>*):
*Standard* and each named setup as radios, a name field, *Save as a new setup* (what plays now, room
correction's switch included), *Rename* and *Remove* (confirmed) for the chosen one. While a named
setup is chosen, `updatePreferences` keeps the change in it (`keep_in_output_setup`) and writes the
store `standard_beside_a_setup`, so the standard choices stay as they were; room correction turned
on or off is kept in the setup too (`roomKeptInSetup`). A setup's name is the listener's own text, so
its row draws it through `SuppliedText` (`RadioRow`'s `titleSupplied`, full width so a Latin name sits at
the left in a Hebrew layout). Created, chosen, renamed, removed and kept over a restart on the emulator
(English, Hebrew, dark and at font scale 2).

**The channels asked of the output sit under the song rate switch** (`OutputScreen`, *Channels*: *The file's
own channels*, *Fold to stereo*, *Fold to mono*, `channelFoldChoices`), stored as `channel-fold` in
`playback` and changed through `updatePreferences`, so with a named setup chosen the choice is kept
in that setup and switching setups sends it (`mobile.md`'s *Playback behaviour*).

**Balance, channel swap and polarity inversion sit under Channels** (`OutputScreen`, `balanceControls`):
a centred `CommitSlider` wrapped in `LeftToRight` (so left stays on the left in Hebrew) with a
centre detent (`snappedBalance`, `BALANCE_CENTRE_DETENT`), a *Centre* button and TalkBack's spoken
reading (`balanceWords`), a *Swap left and right* `SwitchRow` and an *Invert polarity* `ChoiceRow`
(`polarityChoices`). Stored as `balance`, `swap-channels` and `invert-polarity` in `playback`
(`PlaybackPreferencesStore`). Dragging the slider previews live through `LibraryRepository.previewBalance`
without writing the store or setup, and settling commits through `LibraryRepository.commitBalance`;
`BalanceHold` remembers a drag still in progress so `keepHeldBalance` writes it into the setup it
was dragged under before an output route or setup change applies the next one (`BalanceControlsTest`).

**A measurement of the listener's own is fitted on *Measure with a microphone*** (`MeasurementScreen`,
its own `MeasurementViewModel`, `MeasurementAim.kt`): *Fit toward* is a row opening a `ChoiceDialog`
of the boundary's built-in targets (`measurement_offers`, the recommended one chosen first) and *A file
of your own…* (`TargetChoice.File`), which opens `ActivityResultContracts.OpenDocument` and reads the
target through `ContentResolver.readUpTo` (`DocumentReads.kt`, at most the offers' `bytes_at_most` and
one byte, so the boundary's refusal speaks for a larger one); *A measurement file* holds *Fit a
measurement…*, which opens the picker for the measurement itself. The file and microphone actions
are full-width settings rows with their descriptions as supporting text, so each action and its
explanation read together. `MeasurementViewModel.fitFrom` reads
on `Dispatchers.IO`, fits on `Dispatchers.Default` through `fit_measurement`, then commits the fitted
curve as an import does (it switches the equaliser on, binds to the output in use) and says
`fitSentence`: the bands, the target, the error before and after and any lines passed over, kept at the
page's foot under a progress bar while it runs. `MeasurementView` holds the offers, the aim
(`Aim.BuiltIn` or `Aim.Document`), whether a fit is running and the last sentence; a second fit is
refused while one runs, and a refusal reaches the status line as the boundary's sentence
(`MeasurementAimTest`). The page draws every row before the offers are read (*Reading the targets…*,
the buttons off), so nothing shifts when they arrive.

**The room is measured from the same page** (*The microphone*'s *Measure*, `MeasurementViewModel.measure`,
`SweepRecorder.kt`; `eq.md`'s *A measurement of your own*): it asks `Host.allowMicrophone` (refused:
the section says so and offers *Open Settings*, `MeasurementView.denied`), pauses a playing engine
(`LibraryRepository.pauseForRecording`, which Listen shares), asks `measurement_rate_for` of
`AudioTrack.getNativeOutputSampleRate` and `measurement_sweep` of that, and `SweepRecorder.measure`
plays the sweep through a short-lived `AudioTrack` of its own (`MODE_STATIC`, float mono, media
usage) while an `AudioRecord` (`UNPROCESSED` where `PROPERTY_SUPPORT_AUDIO_SOURCE_UNPROCESSED` says
the phone has it, else `MIC`; float mono at the same rate) fills `recorded_frames` on the IO
dispatcher, the sweep never passing the engine and so the equaliser and room correction in force.
Both are released in `finally`, so *Stop* (which cancels the job; the read loop checks every tenth of
a second), leaving the page (`onCleared` cancels it too) and a failure leave nothing open. The recording goes to `fit_recorded_sweep` on
`Dispatchers.Default` with the aim and the optional *Microphone calibration* file (a row that
chooses one, with a button that forgets it; `Calibration`, kept in `MeasurementView` until forgotten), and the fitted curve is committed as a
fitted measurement is, named `Measured`, with `fitSentence`. A second *Measure* is refused while one
runs (`MeasurementView.sounding`, `MeasurementAimTest`).

**Room correction is a page of its own** (`RoomCorrectionScreen`, `RoomCorrectionViewModel`,
`RoomCorrectionState.kt`): *Correct for the room* (a `SwitchRow`, off until a response is kept, its line
the response's name and `describeRoom`), then *The response*, whose introduction precedes the
single-response and pair picker rows. *Choose a response* opens the system document picker for audio
(`ACTION_OPEN_DOCUMENT`). The chosen file is read in `room_correction_chunk_bytes()` chunks off the
main thread and staged through
`begin_room_correction`, `stage_room_correction` and `finish_room_correction` (a failure calls
`abandon_room_correction`), never held whole, then switched on; the switch, the response's channels, rate and length and
*Forget the response* (confirmed) follow, as `eq.md`'s *Room correction* says. `room-correction` (on)
and `room-correction-name` live in the `playback` preferences, as iOS's suite; the kept response is
applied at start (`initialize`), a missing file turning correction off with a notice. *Choose a
pair* opens `ActivityResultContracts.OpenDocument` of audio for the left speaker's file, kept in
`RoomView.left` (`RoomHalf`: its URI and display name) while the page shows it with *Choose the
right speaker's response* and *Cancel*; the right file chosen, both are read whole, up to 64 MiB and one byte, and
kept through `keep_binaural_room_correction` (`RoomCorrectionState.chooseRight`, `eq.md`'s *Crossfeed
and binaural responses*; `RoomPairNamesTest`). Choosing,
applying, forgetting and restoring run one at a time under one mutex. **The page ends in *The
speakers*, shown only once a response is kept**: the speaker angle, elevation and the head turned
(`SpeakerSetting`, a `SettingRow` with its reading and steppers, `RoomView.angle`, `elevation` and `yaw`,
bounds from `speaker_limits()`), each with the desktop's chips beneath (`ANGLE_PRESETS`,
`ELEVATION_PRESETS`, `YAW_PRESETS`), sent as
`set_speaker_angle`, `set_speaker_elevation` and `set_head_yaw` (a set that will not read there
leaves the trio standing and the failure on the banner) and kept in `playback` as `speaker-angle`,
`speaker-elevation` and `head-yaw`, sent at start before the kept response is read (`eq.md`).

**The listening test tests a setting as well as the equaliser** (`ListeningTestScreen`, its own
`ListeningTestViewModel`, `ListeningTestView.kt`; `eq.md`'s *The listening test*): `FilterChip`s choose
`Testing` (*Equaliser*, *Restoration*, *Resampler*, *Dither*) and, for a setting,
`ListeningTestViewModel.chooseTesting` asks `settingTestByDefault(kind, preferences)` for the
`TestedSetting` to begin from, drawn as *A is …* with chips for B (`Against`; the labels are
Processing's `restorationChoices`, `qualityChoices` and `phaseChoices` and the section's
`ditherChoices`, A left out of B's restoration and dither choices). `beginTest` calls
`beginSettingTest` on `Dispatchers.Default` where a setting is chosen, the begin buttons reading
*Measuring…* (restoration) or *Starting…* while it runs, and an engine refusal is `Resonate.attempt`'s
banner carrying the boundary's sentence. The equaliser is tested on the stored curve, and the test
ends when the page is left (`onCleared` calls `endTest`). The words are `ListeningTestView.kt`'s, the
levels sentence from `TestLevels` (`ListeningTestViewTest`).

The sleep timer is the engine's `Until`: elapsed time, end of song or end of queue, with cancellation
and the existing fade into a pause. Snapshot polling carries the remaining time; the UI keeps no
timer, so the countdown and pause continue with the Activity in the background. A timer is not
restored into a later engine session.

## Library tools

Scanning keeps album artist, genre, date, track/disc numbers, depth, channel count and tagged
MusicBrainz ids. Embedded pictures precede the folder's cover/folder/front JPEG or PNG, bounded at
8 MiB; a matching-basename LRC is bounded at 1 MiB and decoded through core's text reader.
The boundary refuses past the same bound itself (`keep_sidecar_lyrics`, `keep_lyric_text`:
`LyricsTooLarge`), as `keep_folder_cover` does past 8 MiB and `recognise_heard` past 30 s of
samples at 192 kHz (`ClipTooLong`), so a front end's own cap is not the only one. A bad
companion does not refuse playable audio. A directory's cover crosses the boundary once, for every
song the scan indexed there (`keep_folder_cover`), not once a song. Albums group by title and album artist, falling back
to the tagged artist. Songs resolve by id through the repository's index (`findTrack`), not a scan of the catalog per
request. `refresh()` and `reload()` take the repository's `access` lock one 500-row page at a time
(`pagedTracks`), so the poll and queued transport actions run between the pages of a big library's
read, and a `reload` a newer request overtook stops at its next page. **A walk of the library's pages is read from one index** (`pagedPinned`, also `filteredFully`): each page after the first asks `filtered_page` with the revision the first answered, so the boundary reads it from the index the walk began on however the catalog moves meanwhile (`mobile.md`), and only a page whose pin was let go starts the walk over, at most `PAGE_WALKS_AT_MOST` (3) times; each song is kept once by id, so a scan or sync landing between pages neither skips a row nor doubles one into a lazy list's key. A saved search's pages are the same walk (`savedSearchFully`, over `saved_search_walk`), so a mix opens on one index too (`PagedWalkTest`). A song's album page opens by `album_key` (`albumKey`), so a song with
another spelling, no album artist or a shared title opens its own album, and the song sheet's
heart reads the live favourite, not the map the row was fetched with. Folder names and grants are listed independently of the catalog, including
unavailable grants; removing access revokes a grant after confirmation, leaving music files
untouched, and hides the songs under a tree as withdrawn (`hide_songs_under` its prefix, `MusicDocuments.prefix`:
`<tree>/document/`) while Downloads keeps its entries.

**A song whose file has gone is hidden, as on iOS** (`LibraryFeatures.forgetMissing`): when the
Activity comes forward (at most every fifteen seconds, so a trip to a file manager and back finds
the deletions, and not during a scan) and after a scan that
failed on no song, `hide_unlisted_songs` is given the prefixes of the readable folders (a tree whose
root answers a query, and MediaStore's Files collection while Downloads is on), so an unreadable
grant never hides its songs, and the documents those folders list (`MusicDocuments.listed`: one
query a directory, not one open a song): only a song the listing does not show is opened, so
`NotFound` still decides, and a listing that fails part-way costs opens, never a wrong hiding. A
deleted document under a tree grant fails to open with an `IllegalArgumentException`, from
`FileSystemProvider.isChildDocument`, as well as a `FileNotFoundException`, but so does a document
whose provider died, whose volume went or whose subfolder cannot be reached, so `openGranted` asks
`MusicDocuments.presence` before answering `NotFound` (`DocumentPresence.failure`): a tree
document's folder is listed by its path-shaped document id, climbing toward the tree's root while a
folder will not list (`DocumentPresence.inTree`, absent only where a folder that lists lacks the next
step), and a MediaStore row is queried (`RowPresence.Absent` where the query finds none); anything
else, a `SecurityException` and a null descriptor included, is a refusal (`mobile.md`). A pass that hid songs reads the catalog again, reloads the open
playlist and, only when *Tell me what the library finds by itself* is on, says *N songs whose files are gone were hidden*; one that fails is reported once per
distinct text. The queue drops hidden rows through the boundary's own `left_the_queue`.

**A file opened from elsewhere is played at once** (`OpenedFiles`): `MainActivity` takes `ACTION_VIEW` of
a `content:` audio URI (`audio/*`, `application/ogg`), as iOS's `onOpenURL` does, and once the controller is
connected plays it through `Playback`. The activity is exported, so an explicit intent reaches it whatever
its filter says: any other scheme (`file:` into the app's own files included) and any authority the app
itself declares (its providers' and its libraries', a `<user>@` prefix and case ignored) is refused
before anything is read (`OpenedSources.mayOpen`, `OpenedSourcesTest`). A document that lies in a granted tree (the same authority and a
tree document id holding it, the most specific tree winning, `OpenedNames.withinTree`) is indexed at the
URI that tree reaches it by and played where it is; any other is copied, first into a staging file under
`cache/opening` that stops and is deleted past `OpenedCopying.ceiling` (4 GiB, and never leaving less
than 1 GiB free), then compared byte for byte with the copies already kept under its name
(`OpenedNames.copiesOf`, `name.ext` and `name (n).ext`): an identical one is indexed again in its place, as
iOS's `Folders.localCopy`, and only a new file is moved into `files/opened` under its display name made
safe (`safeName`; `name (2).ext` where taken), under one lock so two opens never take one name. It is indexed as
`resonate-folder://local/<escaped name>`, a URI `Documents.openDocument` resolves to that file before it
asks the resolver (iOS's `local` folder); a new copy that does not index (damaged, unsupported) is deleted,
so nothing is kept that no list shows (`OpenedFilesTest`). The copy is kept as a song of the library; a
temporary grant would not outlive the process.

The song sheet holds *Share link* (`shareLink`: `share_link(id)` on the
IO dispatcher, then the system `ACTION_SEND` chooser with the link as text; no link is a notice) and,
from a queue row's *More* button, *Remove from queue* by `queueId`; the swipe stays.

**A playlist is a list or a saved search, as on the desktop** (`saved_searches.rs`). A saved search
is a `playlists` row with a `playlist_queries` row beside it, holding no `playlist_rows`; the boundary's
`SavedSearch` is its text (blank asks every song), a `SearchOrder` (every `SortOrder` the desktop offers, `InTune` among them, but for `SortOrder::Album`, the albums' names A to Z, which reads as `Album`; a later build's order
reads as `Relevance`, and both ride their code in `kept_order`, which `SavedSearch::query` writes back unless the editor clears it by
choosing an order: `a_later_order_survives_a_revision_in_which_the_listener_chose_no_other`,
`an_order_the_listener_chooses_replaces_a_later_one`),
`descending` and an optional row cap, and `MusicPlaylist.search` carries it (`None` for a list). It is
read when asked, never stored as rows: `playlist_tracks`, `export_playlist` and the listing's `songs`
and `covers` run it through the search index (`Searching::saved`: the grammar's every clause, then
`SortOrder::Relevance` ranks as `search_library` does where the text has lone words and is the album
order otherwise, `SortOrder::InTune` compares each row's studied key and tempo with the search's own
seed through `Tuning::nearer`, then the most played, then the album order, as the desktop does
(`a_saved_search_in_tune_puts_the_same_key_first_then_its_neighbours_then_by_tempo`), the other
orders read the index's columns with the desktop's tie on the title, the
reading reverses, the cap cuts), so it answers differently once the catalog or the clock moves; a
page's `queue_id` is the row's place in the answer. `save_search(name, search)` makes one (one undo
step) and `revise_search(id, revision, name, search)` rewrites its name, text, order, direction and cap
in place as one revision-checked, undoable step (`Error::NotASavedSearch` for a list,
`PlaylistChanged` for a stale revision, `DuplicatePlaylistName` for a taken name; the next sync offers
the new body as the desktop's `revise_query` is offered, `a_saved_search_revised_on_the_phone_is_offered_to_the_other_devices_in_its_new_form`);
a cap of 0 is no cap, since a search asking no row would only be empty
(`a_saved_search_is_revised_in_text_order_cap_and_name_as_one_undoable_step`,
`a_revision_of_a_stale_a_taken_or_a_list_playlist_is_refused_and_changes_nothing`,
`a_cap_of_none_or_zero_asks_every_row`); rename, delete and undo are a list's calls (undo restores the query with the row); `add_to_playlist`,
`remove_from_playlist` and `move_in_playlist` refuse it with `NotAList`
(`a_saved_search_answers_from_the_catalog_in_its_order_and_under_its_cap`,
`a_saved_search_refuses_list_edits_and_is_renamed_deleted_and_restored_whole`).
`search_order_reads_descending(order)` is the desktop's `SortOrder::reads`. Android saves a search from
Search's Songs scope (*Save as playlist*) in `SavedSearchDialog`: a name, the search text, an order
menu of every `SearchOrder` (choosing one takes `search_order_reads_descending`), a *Descending*
switch and a *Limit* (`SavedSearchDraft`: blank for every row, else a whole number above zero, which
`capped` holds; a search holding a `keptOrder` shows *Kept: an order this version does not offer* in the menu
and in `SavedSearch.reading`, and `ordered` clears it); its playlist page shows *Saved search*, the text and the order, direction and cap
(`SavedSearch.reading`), plain rows without swipe, handle or *Add songs*, and its menu offers *Edit
search* (the same dialog, `revise_search`) beside rename, undo and delete; the *Add to playlist*
picker lists lists alone (`SavedSearchDraftTest`).

Filters combine search text, folded artist/genre/album, minimum rate/depth, favourites and unplayed,
with seven stable orders (title, album, artist, duration, added, plays and last played, the latest
counted listen, the unheard last) and direction, read off the search index below. Suggestions are the
desktop's lists (`mobile.md`'s *Made for you*, `suggested_lists`): *On repeat*, *More like*, *deep cuts*,
*Discover*, *Back to*, *Old flames* and the rest read from the actual library and its listening history,
turning daily. Home's *Made for you* shelf shows up to twelve of the first three shelves
(`SuggestedLists.onHome`, `HomeFeed.mixes`), a card wearing its reason's icon (`SuggestionReason.icon`)
and the cover mosaic the boundary measured, and the Made for you page (`SuggestionsScreen`) lists every
shelf under its name after the *Your favourites* card. A card opens `Screen.Suggested`, which carries the
list's name, detail and search as plain values (`SuggestedSearch`, so a restored back stack needs no
catalog) and reads its songs with `saved_search_walk` and its covers with `measure_saved_search`
(`SuggestedViewModel`); its overflow menu offers *Keep as a playlist that fills itself*
(`LibraryFeatures.keepSearchAsPlaylist`, `keep_search_as_playlist`: keeping the same list twice says
*Already kept as ...* and makes no second playlist). The four filter `Mix`es (*Never heard*, *Most played*, *Recently added*, *High
resolution*) are available from the same browse tiles on Home and Search. `Listening` counts heard time rather than sought position; its half-track or
four-minute threshold feeds the local history and statistics. History filters cover all time and
the last week/month/year. Document playlists preserve repeated songs, use revision checks for
position edits, and have bounded in-session undo; they never invent Linux paths.

**A playlist pasted as a link is imported once or kept in step with it** (`playlist_links.rs`). The
shared link's page in Search offers, where `playlist_link_service` (the boundary's own
`PlaylistLink::read`, so no host list is kept in Kotlin) names the text's service, *Import once* and *Keep in step with <service>* beside *Save
all for later*, each naming the playlist first and calling `import_linked_playlist(link, name, songs,
kept_in_step)` (`LibraryFeatures.importLinkedPlaylist`); a song link's songs keep *Import as playlist*
over `import_matched_playlist`. Kept in step, the wants saved read the Saved for later list again and
nudge the automatic downloads (`DownloadQueue.wantsChanged`). A playlist whose `MusicPlaylist.link` is
set shows *Imported from <service>* or *Kept in step with <service>* under its header
(`LinkedPlaylistWords.line`) with a refresh button (a spinner while `refreshingPlaylists` holds it,
off while offline), and its menu *Keep in step with <service>* (`keep_playlist_in_step`) and *Forget
the link* (`forget_playlist_link`). `refresh_linked_playlist` runs on `LibraryFeatures`' worker, one
refresh per playlist at a time (`claimRefresh`), reads the playlists and the open playlist again only
when something moved and says it (`LinkedPlaylistWords.refreshed`: added, taken out, saved for later).
While the Activity is visible and online is on, `keepLinkedPlaylistsInStep` looks a minute after
start and then every ten minutes at `playlists_due_a_refresh` (six hours since the last read) and
refreshes each, resting without a timer whenever the app leaves the foreground or goes offline; a quiet refresh says nothing, a moved one is a finding (`tellFinding`), and a failure
is said once per distinct message (`LinkedPlaylistWordsTest`).
**A public profile is followed the same way** (`profile_links.rs`). Where `profile_link_service` names
the pasted text's service (a Deezer profile), Search shows a profile card in place of the empty
collection (the online-off card while online is off) with *Follow <service> profile* and *Move to
Resonate once*, a spinner while `followingProfiles` holds the link; both call `follow_profile(link,
kept_in_step)` on `LibraryFeatures`' worker (`followProfile`, one follow per link at a time,
`claimProfile`), then read the playlists and the open playlist again, read Saved for later again and
nudge the downloads where an in-step playlist misses songs, and say `FollowedProfileWords.followed`
(*Following <name> on Deezer · N playlists*, with the let-go, deleted and unreadable counts where not
nought) or `moved` (*Moved N playlists of <name> to Resonate*). The same ten-minute loop first follows
each of `profiles_due_a_refresh` kept in step, reading the playlists again only where
`FollowedProfileWords.changes` (the playlists before and after, by id and revision, and `gone`) is not
quiet, and saying `refreshed` as a finding. Library tools lists `profiles_followed` under *Profiles
followed*, each with *Stop following* (`unfollow_profile`, confirmed; its playlists stay)
(`FollowedProfileWordsTest`).

**A Spotify account is a page of Settings** (`SpotifyScreen`, `SpotifyWords`; `mobile.md`'s *A Spotify account on a phone*): a client ID, kept encrypted beside the other keys (`spotify-client-id`, `spotify-refresh-token`, `ProviderAccountStore.readSpotify`) and handed over with `configure_spotify` at start and on a change. *Sign in to Spotify* is off without one or offline; `LibraryFeatures.signInToSpotify` asks `authorize_spotify` on its worker, the screen opens the address in the browser (`spotifyAddress`, `Host.open`, with *Open the page* and *Cancel* while it waits on `finish_spotify_authorization`). Signed in, *Follow the account* and *Move to Resonate once* are `followProfile(spotify_account_link(), ...)`, the profile's path, its timers and its *Profiles followed* row included; a rotated token is written after every read that may have rotated one (`keepRenewedSpotifyToken`); *Sign out* clears the token and calls `sign_out_of_spotify`. Whether a backgrounded process hears the browser's answer has not been seen on a device (`SpotifyWordsTest`; `docs/BLOCKED.md`).

**Statistics beyond the totals are `listening_detail(days, limit, time_zone, utc_offset_seconds)`** (`catalog_extras.rs`):
the albums (by the catalog's `album_key`) and artists (by folded name) heard most in the window,
ranked by heard time then plays, at most `MOST_LISTENED_AT_MOST` (100), and the listening per day
(counted listens, a day cut at the local midnight of the caller's IANA zone, each day as long as
the clocks make it, the offset only where no database names the zone (`library.md`'s *A day is the
listener's*), the latest `DAYS_SHOWN_AT_MOST` days oldest
first, every day heard for all time (`days` 0), `ListenedOnDay.starts` the unix second that day began). Hidden songs and uncounted listens
are left out of every total and day, as in `statistics(days)` (`plays`, `listened_ms`); `songs_heard` counts the distinct songs and `first_heard`
is the earliest counted listen in the window. `library_breakdown()` is what the library holds
regardless of listening: the eight most common formats (codec), sample rates (`44.1 kHz`), genres
(folded) and decades (from `date`'s first four digits), each with songs and length, hidden songs
left out. `statistics(days)` ranks the top 25 songs. The page leads with *Time listening* as a headline (`FigureCell`) over the days' bars, then the other figures as unboxed cells two across (`Figures`); the year in review opens from a row under the periods (`wrapped-open`).

**A playlist file is read and written over the document catalog** (`playlist_files.rs`).
`import_playlist_file(bytes, file_name)` decodes the text through core's `text::decoded` (UTF-16
and code pages read), reads M3U, PLS or XSPF with the library's own `read_sheet`, and matches each
entry to a visible document by file name; a name held twice goes to the document sharing most
trailing folders with the entry and stays unmatched on a tie, and a URL or an unmatched path counts
as missing. The playlist takes the sheet's declared name, else the file's stem, numbered
(`Name (2)`) where the name is taken, in one transaction and one undo step; a file listing nothing
is `PlaylistFileEmpty`, one over 8 MiB `PlaylistFileTooLarge`, one matching nothing `NoLocalMatches`.
`export_playlist(id, format)` writes the visible rows with titles, artists and lengths through the
library's `written_sheet`, each path relative to its folder (the root's id left out, since it names
a bookmark, not a place). `playlist_file_extensions()` is what `ios/Resonate/Info.plist` declares
as `org.resonate.playlist` (held by a test).

Lyrics prefer saved embedded/sidecar text, fetch from LRCLIB and Better Lyrics (scored per song,
`online.md`) only when online, and retain a richer saved sheet over a poorer answer or failed
refresh; the pane reads the native `LyricFrame`'s `read_at`, `active` and `wipes`.
Analysis uses the shared whole-track pass for waveform, spectrum, lossless assessment, LUFS, DR,
true peak, clipping and bit use. Eight full results are cached in memory, invalidated on rescan;
summary studies are persisted. A `Watch` cancels decoding. The live visualizer subscribes to the
engine tap only while visible and samples on a worker; it never involves Kotlin in the callback.
The inspector probes the original document and displays both technical and tagged metadata; each
Details page reads its own (`InspectorState`), offering *Try again* where the file could not be read.
**The feel is said where it is known**: Details puts a *Feel* section after *Audio*
(`feelDetails`: *126 BPM*, *A minor · 8A, 70% sure*, *6 out of 10*) and the analysis pane a *Feel*
grid after *Levels* (`feelMetrics`, the key's Camelot form and certainty under its name), each row
only for a figure heard and the section only where one was (`SongFeel.isHeard`), never a blank row
(`aSongsFeelIsSaidAsItsTempoKeyAndEnergy`, `theAnalysisSaysTheFeelItMeasuredWithWhatEachFigureMeans`,
`aFeelNeverMeasuredOrNeverHeardSaysNothing`).
The analysis pane shows the pass running only for the song it was started on (`analysisTrack`), and
the lyrics view keeps the sheet it was given for its song, asking again only where the shared sheet
moved to another song before it saw one. **A lookup that throws is not asked again by itself**:
`lyricsUnread` holds the song's id, the pane says *Lyrics could not be read* with *Try again*, and a refresh
of a song that already has its sheet keeps that sheet. The lyric frame is not computed in the poll's
`access` lock: `followLyrics` (a child of the playback job, every 33 ms while a pane is open, the
Activity is forward, the transport plays and the sheet is synced, and otherwise waiting on state changes rather than waking to look) asks `keptLyricFrame` and only on a miss `lyricFrame`, at the position the
`Place` clock reads.

**Tags are written through the desktop's writer, on a copy of the document, then the document is replaced** (`tagging.rs`, `rewriting.rs`).
`FileTags` writes by path alone (staged copy, journal, read back: `library.md`'s *Writing the catalog
back into the files*), so `edit_tags(songs, change)` takes each song as a `SongFile` (its URI and
a path): iOS passes the path its security-scoped folder resolved, and Android passes one only for a
copy in `files/opened` (`TagFiles.songFile`), which the writer then edits in place like any file. A
SAF or MediaStore document has no path, so Android passes an empty one and the boundary does the
staging. **The document is replaced only by bytes that were read back whole.** `Stage` is a folder of
its own under `tag-staging` beside `documents.sqlite`, named `<pid>-<n>` and holding a `held` file
under `writer::Held` (a sweeper, run by the next stage made, asks `writer::writer_of` and removes
a folder whose writer is gone and which holds no `pending` record, so a killed run leaves nothing for ever), an `original/` and a
`working/` folder, each holding the song under its own name cut by `naming::named_within`. The steps, each
undone by the next if it fails: the document is copied through the `content` provider into `working/`
(`CopiedAside`), so every failure up to here has touched nothing; the tags are read and planned there
(`planned`), and an edit that changes no field ends as *unchanged* having read the document once and
written nothing; `Stage::set_aside` copies the working copy to `original/`, syncs the file and its folder
and takes its CRC-32; `FileTags` writes the
working copy, with its own staged copy and journal beside it, and reads it back (`TagsUnconfirmed`
as on a path), so a write the desktop's writer or its read-back refuses never reaches the document;
then `Stage::pend` writes the **pending record**, `pending` in the stage's folder (`1`, the original's
CRC-32 in hex and the URI, a line each; written as `pending.staged`, synced, renamed and the folder
synced, `Recorded` if any step fails, so the document is still untouched), and only then does
`put_back` open the working file and ask `DocumentRewriting::rewrite_document(uri)` for a descriptor opened `"wt"`, which truncates
the document at once, and copy the working file into it and flush. The document is
then read again through the provider and its CRC-32 compared with the working copy's: only a document
that holds the very bytes verified is accepted, and only then is the record removed (`Stage::settled`), the catalog row set to what the
working copy reads, the analysis dropped and an undo step kept, so **the row never claims tags the
file does not hold**. Any failure after the record (a descriptor refused, a write cut short, a provider keeping nothing, a CRC that differs)
first reads the document: one that still holds the original's CRC (a refused descriptor that truncated nothing: a revoked grant, a MediaStore
row the app does not own) is a failed song with its first error; otherwise the
original is written back the same way and its CRC checked, and a restored document is a failed song with
its first error, nothing changed. **An original that cannot be written back is never deleted**: a stage
whose record was not settled keeps its folder when dropped (only `working/` goes); `kept_aside` moves the
whole folder, record and all, to `tag-unrestored/` and syncs it, and where the move fails the folder stays in
`tag-staging`, which the sweeper never empties of a recorded folder; `TagsUnrestored { kept }` names the original either way.
**A pending record puts its original back before anything else is written**: `rewrite_documents_with`
(Android's start) and every edit of a document run `put_back_pending`, which claims each recorded folder in
`tag-staging` and `tag-unrestored` with `Held::taken_over` (a living stage's flock refuses it, so a rewrite in
flight is never touched, while a dead run's or a dropped stage's is taken at once), checks the original against
the record's CRC, and accepts a document already holding it or writes the original back and verifies it; only
then is the folder removed (`Pending::settled`). One it cannot put back stays, and an edit of that document is refused as
`TagsUnrestored` rather than copying the damaged document as its new working copy
(`a_rewrite_ended_mid_write_is_put_back_by_the_next_run`, which ends a child run of the test binary inside the
provider's truncation, `an_original_whose_move_aside_fails_stays_staged_and_the_next_run_puts_it_back`,
`the_next_edit_of_a_damaged_document_puts_its_original_back_before_writing`). A record in a form other than `1`
is left where it lies, and a file an older release kept loose in `tag-unrestored/` is never touched. A song costs up to three copies of
its file on the app's storage at once (`original/`, `working/` and the writer's own staged copy) and
one read of the document to verify, one song at a time; a full disk is `CopiedAside` before the
document is touched. **A MediaStore row the app does not own is written only after the listener
allows it**: `TagEditing` probes each Files URI with a read-write descriptor (never `"w"`, which
truncates) and, for the ones that throw, asks `Host.confirmWrite` once for the batch
(`MediaStore.createWriteRequest`, as `confirmDelete` asks `createDeleteRequest`); a request over a
Files URI is refused as not a media item, so the probe, the request and the `"wt"` descriptor all
use the same row's audio URI (`TagFiles.writeUri`); songs the listener
refuses are not sent to the boundary (`WriteConsent`, which re-compression shares) and are told as *Writing to N songs was not allowed*, and a
SAF tree's documents need no such step. The rewriting callback is not part of `Documents`, so iOS's implementation of that
interface is untouched: `rewrite_documents_with(rewriting)` is a separate exported method Android
calls once after the player opens (`DocumentRewrites`: `openFileDescriptor(uri, "wt")`, detached;
`document_not_found()` for a `FileNotFoundException`, else `document_refused()`), and iOS, which always
passes a path, never calls it, so the surface is the same on every target; without it a pathless
song is `TagsUnwritable`. The one `unsafe` descriptor transfer is `documents::owned`, for reading and
writing alike. A file changed by another program between the copy and the replacement is overwritten
by the edited copy; a scan that opens the document during the replacement can fail on that song for one
pass. `SongTags` is eleven text fields (`EDITABLE`: title, artist, album,
album artist, genre, date, track and disc number and total, composer), each `None` to leave, blank to
clear, else the value; a number must be a whole number above zero (`TagNumber`). Only the fields
differing from what the file holds are written (`planned`). Formats `FileTags::writes` refuses are
`TagsUnwritable` (`tags_writable(name)` asks first). Each call is one undo step of what every written
field held before, the last `UNDO_STEPS_KEPT` (16) kept for the session; `tags_to_undo` names its URIs
and `undo_tags(songs)` writes them back through the same route; a song the call left out or could not write goes back on the stack as a step of its own, so a later undo retries it (`an_undo_that_leaves_a_song_out_keeps_its_tags_for_the_next_undo`). `song_tags(id)` reads a song's fields
through the document provider. `TagsWritten` counts written, unchanged and failed songs with the
first failure's sentence
(`tags_written_to_a_document_reach_it_through_a_staged_copy_and_one_undo_puts_them_back`,
`a_write_back_cut_short_puts_the_original_bytes_back_and_the_row_keeps_its_tags`,
`a_document_that_does_not_hold_what_was_written_is_put_back_as_it_was`,
`an_original_that_cannot_be_put_back_is_kept_whole_and_the_next_run_puts_it_back`,
`a_descriptor_refused_after_the_provider_emptied_the_document_puts_the_original_back`,
`an_edit_of_a_document_whose_original_cannot_yet_be_put_back_is_refused`,
`a_document_refused_for_writing_is_left_untouched`,
`a_stage_a_dead_writer_left_is_swept_and_a_living_one_is_not`,
`a_stage_a_dead_writer_left_with_a_pending_rewrite_is_never_swept_but_claimed`).

**The sheet is iOS's** (`TagEditor.kt`, `Sheets.editingTags`, `TagEditing`): *Edit tags* in the song
sheet where `TagEditing.writable` says its kind is writable (`audioExtensions()` asked once of
`tags_writable` at start) and its folder is (`songDeletable`), *Edit album tags* in an album page's menu.
One song shows all eleven fields; several hide title and track number, show a field the songs share
with its value and one they differ in as *Mixed* (changed only once typed into, or cleared on every
song by the field's button), read at most 500 songs, and say how many cannot be written. *Save* sends
only the fields that moved (`TagDiff`, the Swift `TagDiff`'s arithmetic held by `TagEditingTest`), a
sheet with unsaved edits asks before it closes (its state vetoes the hide and raises *Discard your
changes?*, so *Keep editing* leaves it open), and the notice counts saved, unchanged and failed songs
(`TagSentences`). Library tools offers *Undo tag edit* while `tags_to_undo` names a step.

**A song is deleted by the front end, then forgotten; identical files fold into one** (`deleting.rs`).
The front end removes the file (Rust holds only a descriptor), then `forget_deleted_songs(ids)` drops,
of the songs whose documents are confirmed gone, the queue rows naming each (the playing one moving on), steps the revision of every playlist holding
it and deletes its row with every row referring to it (playlist rows, listens, lyrics, artwork,
studies; a picture nothing else shows goes too), answering `SongsForgotten` (rows forgotten, queue
rows left); its listens leave the totals, as a hidden song's already do, and the keys of the song and of its `songs_received` rows go into `songs_deleted` in the same transaction, so a follow never fetches it back (`sync.md`); `fold_identical_songs` marks nothing. **Only a confirmed absence settles a deletion**: both `forget_deleted_songs` and `fold_identical_songs` act on a song only where its document's open fails as `NotFound` (`confirmed_gone`, `is_vanished`), so a document that opens or is refused (a null descriptor, a `SecurityException`) keeps its row and its queue rows, and a fold of a copy whose file stands changes nothing
(`a_deleted_song_whose_file_is_refused_rather_than_absent_stays_in_the_catalog_and_the_queue`,
`a_copy_folded_while_its_file_stands_or_cannot_be_told_from_standing_stays_where_it_was`). **A document that opens again is not forgotten**: a sync pass may fetch a song between its file going and the forgetting, and its landing, made at the freed name, is the same URI and so upserts onto the very row being deleted; forgetting it would leave the file standing unindexed and the song marked deleted, to be fetched again beside that file as a `name (1)` (`a_song_landed_again_where_it_was_deleted_before_the_deletion_was_forgotten_stays_held`). The queue rows it deletes leave
holes in `queue.position`, so the saved place is read by position, not by index (`place_among_rows`, for
resume and the sync handoff alike): a position still standing is its row at its time, one that is gone
is the next remaining row from its start
(`deleting_a_song_before_the_one_heard_resumes_the_same_song_at_its_place`,
`deleting_the_song_heard_resumes_the_next_one_from_its_start`). `identical_songs()` answers
`IdenticalSongs` (the copy kept and the copies) for files holding exactly the same bytes: held
songs grouped by size (the stamp a scan kept, else measured through the document provider, since a
download, a landing or an opened file is indexed with none), then through the library's `identical_among` (a streamed digest of the whole file, then
confirmed byte for byte, so equal sizes or equal digests alone never match)
(`songs_whose_files_hold_the_same_bytes_are_found_and_one_alike_in_size_alone_is_not`). The copy
playing is kept, else the one the desktop would keep (`kept_first`: a name not ending ` (N)`, then
the name that sorts first; `the_copy_playing_is_the_one_kept`,
`the_copy_kept_is_the_one_playing_else_the_one_no_copy_numbered_as_on_the_desktop`); an unreadable file is
left out. **Rows that open one file are one song, never copies of each other**: before the bytes are
compared, the rows of a size are gathered by the file their descriptor opens (`one_row_a_file`: device and
inode, regular files alone; `Services::files` holds the `Documents` to ask) and one row of each file is
weighed, the one playing else the one `kept_first` keeps, so a file catalogued under two spellings of its
name is never offered as its own copy, whose deletion would take the only file and send a sync to fetch it
back (`one_file_named_by_two_rows_is_never_offered_as_a_copy_of_itself`,
`a_second_row_naming_a_file_leaves_its_true_copies_offered_and_the_row_kept_out`). **A copy is removed
only once confirmed again against the file kept**, since a preview may outlive the kept file or its
bytes: before each removal a phone asks `confirm_identical_copy(kept, copy)` with the two URIs it
holds, which opens both documents and answers true only where the kept one opens as a regular file
(`CopyVerdict::KeptUnreadable` else), the copy does too (`CopyUnreadable`), their inode numbers differ
(`NotProvenApart`; `FileIdentity::proven_apart_from` reads the inode alone, since a FUSE view such as
Android's `/storage` reports the lower file's inode under a device of its own, so two names of one file
may differ in device alone) and their lengths and bytes are the same, read through the very descriptors
whose identity was taken (`same_bytes`, else `Differs`). A copy refused keeps its file and its row
(`every_copy_stays_where_the_file_kept_changed_after_the_preview`,
`every_copy_stays_where_the_file_kept_is_gone_or_refused_after_the_preview`,
`two_names_of_one_file_are_never_confirmed_as_copies_and_the_file_stays`,
`files_sharing_an_inode_are_not_proven_apart_even_on_two_devices`,
`a_distinct_identical_copy_is_confirmed_deleted_and_folded_into_the_one_kept`). `fold_identical_songs(kept, copies)`, called after the copies' files are gone, hands each
copy's favourite, playlist rows, listens, lyrics and studies to the one kept (`handed_over`, the
missing-song merge) and drops its queue rows
(`folding_a_copy_hands_its_favourite_and_playlist_rows_to_the_one_kept`,
`a_deleted_song_leaves_the_catalog_the_queue_and_its_playlists`). Both phones call them. **Android deletes
through `SongDeletion`**: the song sheet's *Delete song* (shown where the song's folder is writable or it is
a copy in `files/opened`, `songDeletable`; confirmed) and Library tools' *Identical songs* (a tap
chooses the copy kept, *Delete copies*, confirmed) remove each file (`MusicDocuments.delete`: a SAF
`deleteDocument`, a MediaStore delete, or the opened copy), and only the songs whose files went are
forgotten or folded; *Delete copies* asks `confirm_identical_copy` before each removal
(`SongDeletion.foldCopies`) and tells a copy refused as *N copies were kept; they could no longer be
confirmed as copies of the song kept* (`DeletionSentences.stayed`); a file the app does not own in MediaStore (a `SecurityException`) is collected and
asked of the listener once with `MediaStore.createDeleteRequest` (`Host.confirmDelete`; the request and the delete name the row's audio URI, `TagFiles.writeUri`, since a Files URI is refused as not a media item and its delete removed nothing), and one that
stays is told as *N files could not be deleted* (`DeletionSentences`, `SongDeletionTest`). **A MediaStore delete that removed no row is settled only by a query that finds none**: `MediaStoreRemoval.settled` asks `RowPresence` (`MediaStoreRemoval.presence`: a row is `Standing`, none is `Absent`, a null cursor or a `SecurityException` is `Unknown`), and only `Absent` lets the deletion stand, so an unreadable answer is a file kept and reported, never forgotten (`MediaStoreRemovalTest`).

**Manage storage lists the songs largest first and re-compresses a FLAC in place** (`StorageScreen`,
`StorageViewModel`, `Recompressing.kt`; `mobile.md`'s *Re-compressing a song and the songs by size*).
It is Settings › Library › *Manage storage* (`Setting.STORAGE`, found by *storage*, *space*, *size*,
*largest*, *compress* and *FLAC*; `Screen.Storage`) and a row of Library tools. The list is
`largest_songs` a page of `SizedPages.PAGE` (100) at a time from the last row's `SizedSongAfter`,
asked again as the last row is drawn, each song once by id (`SizedPages.appended`); every
`catalogChanges` reads it again from the top for as many rows as are shown, at most once every
`REREAD_AT_MOST_EVERY_MS` (2 s), so a deletion, a re-compression or a scan reorders it
(`StoragePagesTest`). A row is the song with its size (`Formatter.formatShortFileSize`), codec and
artist; a tap opens the song sheet and its menu holds *Re-compress* (a FLAC, `Recompressible.isFlac`,
whose folder is writable, `songDeletable`), *Delete from this phone* and *Delete from every device*,
whether or not sync is on, both through the one `DeleteSongsDialog` and `SongDeletion`. With sync off
the catalog still queues the deletion in `songs_deleted_everywhere`, which waits for the next sync to
tell it, and the dialog says so (`DeletionSentences.explained`,
`sheet_delete_everywhere_when_sync_runs_explained`, `DeletionSentencesTest`). **The ceiling is one choice** (`RecompressTo`: *Lossless only*, *96 kHz, 24-bit*, *48 kHz,
24-bit*, *CD: 44.1 kHz, 16-bit*, the boundary's `RecompressCeiling` in order), kept as `recompress-to`
in `library-features` (`kept`, `studio`, `high`, `cd`; *Lossless only* until chosen). *Re-compress
every FLAC* counts the catalog's re-compressible songs, asks first, then walks `largest_songs` for
them, largest first, with a progress row and *Stop*. `Recompressing` (one per process, on
`LibraryFeatures`' scope, so leaving the page does not end a run; one run at a time) asks consent once
for the MediaStore rows the app may not write (`WriteConsent`, the probe and `createWriteRequest` tag
editing uses), then for each song, holding `LibraryRepository.afterScans` so no scan reads a document
mid-write: `recompress_song` on the IO dispatcher; a `KeptOriginal`'s `said` is the reason told;
**a stage is written over the document only once the original is set aside** (`StageWriting`, over
the `WrittenDocuments` seam, `ResolvedDocuments` on the phone): the document is copied whole into
`files/recompress-aside` (refused, nothing is touched), the stage is copied over it through a `"wt"`
stream (`TagFiles.writeUri` for a MediaStore row, the file itself for a copy in `files/opened`) and
synced, its modified time read back (SAF's `COLUMN_LAST_MODIFIED`, MediaStore's `DATE_MODIFIED` in
seconds made milliseconds, the file's own), and `song_recompressed` called with it; a write cut short,
or a `song_recompressed` that refuses (a length that is not the stage's), copies the original back
from aside, and a stage not taken is let go by `forget_recompress_stage`. Only an original
that could not be put back stays in `files/recompress-aside`, named in the notice, as does one a
process killed mid-write leaves; nothing sweeps that folder, since what is there may be the only copy.
*Stop* is heard between songs and after a song's stage is made, never mid-write (that part runs
`NonCancellable`). The notice (`RecompressSentences.told`) says what one song became or why it was
kept, and for several counts the files re-compressed with the bytes saved, those kept, those that
could not be written or were not allowed, and how far a stopped run came; any failure is the banner's
failure (`RecompressingTest`).

**Find higher quality versions** is an entry of a plain playlist's menu (not a saved search's, nor
where the playlist may not be edited) opening `HigherVersionsSheet` (*Higher quality versions of
{playlist}*), the desktop sheet's counterpart (`mobile.md`'s *Higher quality versions of a playlist*):
each song `higher_versions_of` lists with what was found (`HigherVersions.line`: the version's label,
already played, waiting on its download, or nothing found), those with a version not yet chosen
ticked at first (`HigherVersions.ticked`; one chosen, waiting or with nothing found cannot be ticked),
the services that could not be asked under the heading, and *Keep the ticked versions*. It calls
`LibraryFeatures.keepHigherVersions` (the served accounts bound first): `keep_higher_versions`, then
the versions to download are queued (`downloadVersions`: the wants read again, `wantsChanged`, and
`DownloadQueue.enqueue` into the remembered folder, or a notice asking for one where automatic downloads
are off), and one notice counts what was chosen, is downloading and was passed over
(`HigherVersions.told`, `HigherVersionsTest`). Nothing is deleted, so nothing asks consent. The sheet
reads the list again after each keep.

**A folder is organised by the desktop's layout, its files moved by the front end** (`organising.rs`).
`plan_organise(folder, layout, only)` reads the layout through `resonate_library::Layout` (refused as
`LayoutUnreadable`; `organise_layout_problem` says why before asking, `default_organise_layout` is
`DEFAULT_LAYOUT`, `upgraded_organise_layout` doubles the brackets of a layout kept before optional
parts, `library.md`) and renders every unhidden document whose URI lies under the folder's prefix
through `Layout::render` with `Named` filled from its row (album artist, artist and album where
given, title, the year off the date's first four digits, disc, the album's disc count, track,
genre, composer, label, codec and the file name's extension) under `Naming::Anything`. A song rendering nothing is `unplaced`, one
already at its place `unchanged`, one whose place another song stands at or claimed first `taken`;
the rest are `FiledSong`s (id, URI, the path's components). A non-empty `only` (document URIs)
plans those songs alone while every other song still holds its place, so a song arriving is never
filed onto one standing (`a_plan_asked_for_only_some_songs_files_just_those_and_still_keeps_the_others_places`).
`songs_arrived_under(folder, since_seconds)` names the visible documents under the folder whose row
was made (`documents.added`) at or after the moment, and none where nothing under it was held
before then, so a folder's first scan files nothing
(`the_songs_a_scan_brought_are_named_and_a_folders_first_reading_names_none`). The front end moves each file and
reports the new URIs in one `documents_moved`: it rewrites every moved row's URI in one
transaction (ids, and with them favourites, plays, playlists and lyrics, stay; `Rekeyed` answers
each old and new location), then sends `Command::Relocate` with those pairs to every zone and waits
for each, as the desktop's library sends it `Within::EveryZone`, and saves. The engine carries its
own rows along (`Engine::follow_the_moves`: the queue, the playing track, a row still opening and the
one opened ahead), so a playing zone plays on and a zone opening a row opens it where the file went,
and the save that follows names every moved row by its new URI
(`a_zone_opening_a_row_as_its_songs_move_plays_them_where_they_went_and_saves_them`). A zone a
party is followed in moves too, its seat's known stamps following the move so the party still reads
the row as the host's (`party.md`), while its kept queue stays the one from before the party
(`a_moved_song_in_a_queue_a_party_is_followed_through_moves_there_and_the_kept_queue_stays_as_saved`). A destination another row
still holds (the front end refuses a file that exists, so that row's file is gone) never fails the
batch: where it names the same song as the moved one its history is handed over and it is deleted
(`take_the_place_of_missing`'s merge), else it stays hidden under a `resonate-displaced:<id>` URI no
scan can reach, keeping its favourite and playlist rows for a song fetched back under another name.
A `content:` folder is planned beneath `<folder>%2F` (`within_of`), not `<folder>/`: SAF encodes the
slash between the components of a document id, so a song's place below the root is its id read
back through the same unescaping (`a_granted_tree_holds_its_songs_beneath_the_encoded_id_of_their_folder`).

**Android organises a writable tree from its row in Music folders** (`OrganiseScreen`, `FolderOrganising`,
`FolderFiling`; iOS's `OrganiseView.swift`, `ios.md`): the row's *Organise* button (shown where the
grant is writable, never for Downloads) opens a page with a layout field (`organise-pattern` in
`library-features`, `KeptLayout`, the older `organise-layout` read with its brackets as letters and
removed by the next keep, `KeptLayoutTest`, `default_organise_layout` until changed, `organise_layout_problem` under the field
and *Organise* off while it speaks), a preview 300 ms after the last keystroke (`plan_organise` on the IO
dispatcher given `MusicDocuments.rootDocument`, the root's document URI as the scan spells it: the
counts and the first fifty moves; a plan stands only for the layout it was made for, so *Organise*
never runs, or counts, the previous layout's) and *Organise*, confirmed. `FolderOrganising.file` holds
`LibraryRepository.afterScans`, the scans' own mutex, for the whole run, so it waits for a scan running or
queued before it and holds the scans asked after, and the new URIs are never indexed beside the old rows
(*Filing songs once the scan ends* where one runs; the missing-song pass is skipped while it runs);
`FolderFiling` moves over `DocumentTree` (`SafTree`: `DocumentsContract` children, `createDocument`,
`moveDocument`, `renameDocument`, `deleteDocument`), so the logic is held on the JVM against a
fake tree (`FolderFilingTest`). A document id is read as a path under the tree's root id, as the plan
reads it; a source that is not beneath the root or of another tree, one that is not there, a name that
is not a plain component and a destination that exists (case ignored) count as failed, and a folder
that cannot be listed fails the song instead of looking empty. Folders are found case-insensitively
before one is made, a different directory moves and then renames (renaming first where the destination
already holds the old name), a rename refused after the move puts the file back, a same-stem `.lrc`
(any case) moves along where its place is free, and the folders the moves left empty, and those made
for a failed move, are removed from the deepest up to the root, never above it and never one whose
listing is empty only because it failed. The new URI is built from the id the provider answers
(`buildDocumentUriUsingTree`), the scan's own spelling, so a rescan finds the same rows; one
`documents_moved` on the repository's ordered lane (`LibraryRepository.inOrder`) reports them, the
catalog, playlists and queue are read again and a notice counts what was *Filed* and what could not be
moved. A provider without `moveDocument` fails every move. The moves back are kept for the session
(`FolderOrganising.undo`): Library tools' *Put files back* files them the other way through the same
code, with the old places as the destinations.

**New songs are organised as they arrive where the listener says so**, as the desktop's
`organise-new-songs` does: *Organise new songs as they arrive* on the Organise page
(`organise-new-songs` in `library-features`, off by default, `FolderOrganising.newSongs`; turning it
on keeps the layout typed) files, by the layout kept, what lands in a writable tree
(`FolderOrganising.filesWhatArrivesIn`, never Downloads): a scan's songs (`scanFolder` asks
`songs_arrived_under` from the moment it began and calls `fileWhatArrivedNow` inside its own hold of
`afterScans`, before the missing-song pass), a download (`DownloadQueue`, its document's URI) and the
songs a sync landing made (`landEach`, not a copy found already standing), the last two through
`fileWhatArrived`, which waits on `afterScans`. Each is `plan_organise` with `only`, `FolderFiling`
and one `documents_moved`; `FolderOrganising.arriving` holds the missing-song pass back meanwhile,
the moves are not kept for *Put files back*, and the notice is a finding (`tellFinding`) unless a
move failed.

## Searching the documents

`search.rs` keeps every document row in memory, folded through `folded_letters` (the desktop's
fold, so *solvi* finds *Sölvi*): title, artist, album artist, album, genre, a year read off the
first four digits of `date`, codec, rate, bits, channels, length, favourite and each counted
listen's time; lyrics' kept `text` (never a Lyricsfile document) is folded with `[…]`/`<…>` stamps
stripped. The index sits behind `Services::searching` and is rebuilt on the next ask once
`Catalog::revision` moves; lyrics are a separate map read only for a `lyrics:` word and rebuilt when
the `lyrics` table's count, `asked` sum or text length moves (lyrics are outside the update hook).
`Spellings` is filled from the same rows on first need and kept with the index.

`Search::read` is the grammar, the desktop's whole: every clause holds, so words match in any order
(*floyd pink*), each piece of a bare word beginning a word of title, artist, album artist, album or
genre, never lyrics; `title:`, `artist:` (artist or album artist), `album:`, `genre:`, `lyrics:`
scope; quotes ask a run of whole words inside one name; `artist:=Kestrel` asks the whole name (not
*Airiel*); `-` denies one token; `or` alternates. `albumartist:` (`Field::AlbumArtist`) reads the
album artist a row's tags declare, else the song's artist where it has an album, as the desktop owns
an album. `composer:`, `label:` and `catalogue:` (and `catalog:`, `catno:`) narrow without ranking
or matching inside a word, matching the desktop: a word begins any word of the value, a quoted
phrase asks consecutive whole words, `:=` asks a whole name (splitting listed composers on
`LISTED_APART_BY`), a bare word reaches none of the three, `label:` and `catalogue:` are album facts
held on `AlbumGroup` (so a song with no album holds neither), a denial holds every song holding
none, and `did_you_mean` corrects `composer:` and `label:` but never `catalogue:`; distinct values
are interned once in `Index::listed` as `Listed` entries indexed by `Interned` (`Option<NonZeroU32>`)
(`an_album_artist_is_asked_apart_from_the_songs_artist`,
`composer_label_and_catalogue_answer_by_word_phrase_whole_name_and_denial`,
`did_you_mean_corrects_a_composer_and_a_label_but_never_a_catalogue_number`,
`the_desktops_sql_and_the_phones_memory_answer_composer_label_and_catalogue_alike`). Terms answered: `year:`, `length:`, `rate:`,
`depth:` (`bits`), `codec:`, `plays:` (with `@` windows over listens), `played:`, `is:` lossless,
lossy, mono, stereo, multichannel, hires, favourite. `added:` (a row's `added` second, `Row::added`; an undated row answers neither way), and `is:fake`/`suspect` (the
`studies` verdict, read apart from the index as `Studied`, stamped by the counts and id sums of its
fake, suspect and `disagrees` rows and held beside the cached order, so a study written without moving the catalog
revision is seen by the next search). `is:misnamed` is a `studies.agreement` of `disagrees`, written by
`recognise_track` and by the enrichment pass (below) from the recognition's matches weighed by the library's
own `agreement` against the song's name (a title equal to the file name is untagged, so `Unnamed`); a song not
yet recognised is not misnamed, so its denial holds. `is:hidden` holds nothing (a phone keeps no hidden songs), so its denial holds everything, as the desktop's
`NOT coalesce(…, 0)` does for a row unable to answer. A text reading nothing (`!!!`)
matches nothing. A lone undenied word of three letters or more also matches inside a word, below
every other fit.

Ranking weighs each lone word's best fit, the worst word deciding: whole name, then name prefix,
then whole word, word prefix, inside a word; the words together as a whole name in any order (*band
example* is Example Band) lift a row to that fit. Ties go to the column (title, artist, album, genre,
lyrics), then favourites, then play count, then folded title and id. Exports:
`search_library(text, limit)` answers a `LibrarySearch` (ranked tracks to `limit`, at most 500, the
full `track_count`, the albums and artists holding them with those named by the words first, the
*Reads* chips, completions from `Spellings::completing`, and `did_you_mean` only where nothing
matched), and `search_tracks(text, offset, limit)` the same ranking a page at a time (Search's *Show more* in the Songs scope reads the next 500 and lights them); `highlights(query, text, column)` is `Search::lit` in UTF-16 code units, as Swift and
Kotlin index. A completion chip takes at most the search row's width inside its gutters, with a
single line ellipsised at that width. The row scrolls to the remaining chips and each chip submits
its whole completion. `albums(order)`/`artists(order)` (`CollectionOrder`: alphabetical, artist, year newest
first, recently added, plays) group in Rust: an album by folded title plus folded album artist,
else artist (an empty album title is no album), and then, as the desktop's `grouping_keys` gather,
keys meeting in a release id, or in one title and one sleeve (`sleeve_of`: the document's folder
read off its URI, a disc folder `scan::disc_in_folder` names answering its parent, a song loose in a
granted root or SAF tree in none) are one album (`albums_of`, a union of the provisional keys, the
largest lending its key); every member key opens it, and one whose songs bill different owners is
*Various artists* with `AlbumHit.various_artists`, so a front end links no artist
(`an_album_split_by_its_credits_or_discs_is_gathered_by_the_folder_holding_it`). Its `key` is what
`album_tracks` and `album(key)` take back, in disc
and track order with unnumbered rows last, and the free `album_key(album, artist, album_artist)`
the same key for one song (`None` without an album), so a song's page needs no lookup;
`albums_by(name)` lists an artist's albums, newest first, and `most_played_by(name, limit)` its
songs by counted plays; `pictured_by(filter)` answers the
artwork songs of up to four pictured albums the filter's rows fall on, first rows first; an artist by folded name, holding every song whose
artist or album artist folds to it or credits it as a collaboration (`KnownArtists::credited`, as
the desktop splits one: `library.md`). `artist_tracks("")` is the songs naming no artist alone, the
*Unknown artist* group, never every song lacking an album artist. `filtered_tracks` reads the same
index: its text is the grammar, its album, artist and genre compare folded, and a page costs a sort
of the matches rather than an `OFFSET` walk.

## Online and downloads

Online starts enabled when no preference is stored; Settings persists an explicit offline choice across upgrades. A single paced `Online` client serves
MusicBrainz search/enrichment, covers, portraits, LRCLIB, AutoEq, recognition and scrobbling.

Enrichment is the desktop's pass on the document catalog (`enrichment.rs`), weighed by
`resonate-library`'s own strict rules (`top_release`, `top_group`, `closest_release`,
`the_strict_recording`, `best_recording`, `best_release`, `recording_asked`), never a copy of them.
`start_enrichment(EnrichmentOptions { refresh, at_most })` runs it on a `resonate-enrich` thread
over the shared client's yielding twin, so a listener's request never waits behind it; it answers
false while offline or while a pass runs. Albums go first (one release lookup and at most one cover
per album key, the group's cover where the release has none, asked only where the album shows no
picture or one under `A_SMALL_COVER_BELOW`, 1000 px, so the archive's 1200 px front replaces the 500 px ones fetched before; `look_again_for_covers` asks the album with no fetched cover whose song carries a small one, and, while the marker step 37 made stands, each album whose fetched cover is small, dropping the marker once that walk is through: `a_cover_fetched_small_before_the_step_is_asked_once_for_a_larger_one`), then songs (ISRC, recording id, then a strict search;
`learned` fills only empty identities and never moves the album key), then artists (profile and
portrait into `artists`); `resonate-enrich-pictures` fetches pictures beside the pass and
`resonate-enrich-lyrics` asks LRCLIB and Better Lyrics for songs with no sheet, a miss older than
`MISSED_AGAIN_AFTER` or a fetched sheet without a Lyricsfile older than `BETTERED_AFTER`, keeping
the richer through `KeptLyrics::richer_of`. A fetched row's origin stays `FETCHED_LYRICS`; the
sheet's shown origin is `resonate_online::lyric_source_of` its document. Every row backs off by the library's own `due_again`
clause and `WAITS`; refusals end the pass at `REFUSALS_THAT_END_A_PASS` in a row; it checks between
requests for `stop_enrichment`, offline and the network. `enrichment_status` counts what was due,
asked, matched, covers, portraits, lyrics and refusals and names how it stopped (`EnrichmentStop`).
The `enrichment` mark is removed when the pass finishes or the listener stops it; a pass ended by
the reference, the network, the app closing or `pause_enrichment` (Android and iOS, on going to the background,
`ios.md`) leaves it, and the next start carries its refresh, skipping rows asked since it began. **A download is looked up first**: every pass puts the album and
song asks of each `downloaded` document still due ahead of the rest, the newest download first, and
orders the artists, the lyric reader and the study worker the same way
(`a_downloaded_song_is_looked_up_before_the_songs_held_before_it`); `index_download` also seeks the
song it landed. The metadata pass keeps serving sought songs while its picture, lyric and study workers
finish, waking on a seek, cancellation or worker completion; a download landing in that interval gets its album and cover in
that pass instead of waiting for another start
(`a_download_landing_while_lyrics_finish_gets_its_cover_in_the_running_pass`).
`match_local_song` returns the visible document matched by the same `local_match` used for wants,
so an online result plays the local recording without depending on the search answer's stale held flag.
`seek_enrichment(track)` lifts the song's album, the song and
its artist to the front where still due, and the song to the front of the lyric reader's list, and
a lifted or downloaded ask fetches its cover or portrait on the pass's own thread rather than behind
the pictures already waiting (`a_song_sought_has_its_album_and_words_asked_before_the_rest`). `enrich_track` is the same album, song and artist asks
forced for one row over the listener's client; its lyric lookup failing fails nothing.
**`refresh_track` clears a song's fetched details and asks them again** (*Clear and fetch again*,
`refreshing.rs`), since `learned` fills only empty identities and so cannot correct a wrong match:
refused offline or metered before anything is cleared (`Asking::may_be_asked`), it reads the
document's own tags first (a song whose file will not open is refused and keeps its match), then
`Catalog::forget_what_was_fetched` in one transaction sets the song's `recording`, `release` and
`artist_mbid` to the MusicBrainz ids its file carries (`CarriedIds`, none where it carries none),
empties its `release_group` and its clocks (`asked`, `answered`, `asks`, `refusals`), and forgets
its album's match: the `album_art` row (release, group, clocks and the fetched cover, the picture
dropped where nothing else shows it and the album's `art_revision` stepped), the album's
`release_songs`, and on the album's other songs the `release` and `release_group` that match named,
each of those songs left with no `indexed_by` and its file read again at once
(`carried_ids_read_again`), so an id a file carries is never lost and one that cannot be read now is
read by the next scan. Then `enrich_one` asks as `enrich_track` does. Fetched lyrics, the artist's
profile and a song's own embedded or folder picture stay
(`what_was_fetched_is_forgotten_and_only_the_ids_the_file_carries_stay`,
`a_song_of_the_album_read_again_takes_back_the_ids_its_file_carries`,
`a_song_looked_up_again_takes_the_new_answer_and_keeps_the_ids_its_file_carries`,
`a_song_that_cannot_be_looked_up_again_keeps_what_was_fetched`). Android offers it as *Clear and
fetch again* beside Details' *Find artwork and details* and in the song sheet while online
(`LibraryFeatures.refresh` on the features' worker, sharing `enriching` with the lookup, so one runs
at a time). `artwork`
answers the song's own picture (embedded, folder, `set_artwork`) and falls back to its album key's
cover, or takes that cover where it betters a thumbnail; no per-song archive copy is written.
`art_changed_since(revision)` names the songs whose picture changed after a revision.
`artist_information` answers the kept profile and fetches and keeps one only where none is;
`artist_portrait(mbid)` reads the kept portrait; `ask_again_for_covers` clears `cover_asked` on
albums still without one, and `asked` on an album with no picture, no artwork and no release or
group ever answered, so a release added to MusicBrainz since is asked at once rather than after
the doubled wait its misses earned.

**The pass studies and recognises beside it** when it is given an AcoustID key
(`EnrichmentOptions::acoustid_key`, the key both phones keep encrypted and read at each start; a blank key
studies, measures bands, feels and recognises nothing, so a phone with no key never decodes its library in the background, and
saving a key starts a pass). `resonate-study` is one thread (the desktop's pool is half the cores; a phone
keeps one) over `tracks_to_hear`: visible documents with no `studies.agreement`, and those studied under this
`JUDGED_UNDER` keeping a print with no `recognised` (every visible one under
`refresh`), cut to `at_most`, downloads first and then in id order. Before them it measures the
bands of a study kept without them (`measure_the_unmeasured`, `eq.md`) and then the tempo, key and
energy of one kept unfelt (`feel_the_unfelt` over `Catalog::feel_to_measure`: every visible document
whose study was felt under no `FELT_UNDER` or another, cut to `at_most`), one `resonate_analysis::feel`
decode each, stopped as a study is; a file that will not decode is noted in `unstudied` as a failed
study is, and one out of reach is left owed. The feel kept is read at once by search, smart playlists,
the mixes and the details (`mobile.md`)
(`a_study_kept_before_the_feel_is_felt_alone_by_the_pass_and_searched_at_once`,
`a_pass_without_a_recognition_key_leaves_an_unfelt_study_unfelt`,
`a_feel_that_cannot_be_measured_is_skipped_until_refresh_and_a_stopped_one_keeps_nothing`). A song whose study keeps a print
(`kept_print`, its own or one landed from another device) is not decoded again; any other is studied by `resonate_analysis::study` (one decode, the
levels, verdict and print, stopped within a decode by `stop_enrichment` through `Hearing`, on the background crew unless `EnrichmentOptions::hurried` asks otherwise, `analysis.md`), kept with its print through
`keep_studied`. The print is then asked of `AcoustId` over the pass's yielding client through
`recognised_through`, the one reading `recognise_track` shares: matches weighed by `agreement`, kept as
`studies.agreement` beside the top match heard and `recognised` (`keep_recognition`), so a song is asked once until its file changes (`documents_forget_what_was_heard`) or a
refresh. A song whose study has no print is kept `Unheard`, not studied again, until a print lands from another device. A refusal or unreadable
answer stamps nothing (asked again by the next pass) and `RECOGNITIONS_REFUSED_BEFORE_GIVING_UP` in a row
ends the recognition only, the rest of the pass going on; an unreachable service or going offline ends it
too. **A study that fails is kept as failed, as the desktop's `unstudied`**: a file that will not decode is noted
in `unstudied` under `JUDGED_UNDER` (`note_unstudied`), and `tracks_to_hear` passes it over until its `size`
or `modified` moves (the trigger), `JUDGED_UNDER` moves, or `refresh` asks again; a study kept
(`keep_figures`) clears the mark. A stopped study and a file out of reach
(`Error::is_out_of_reach`) leave no mark and are tried again by the next pass, and a song forgotten or
handed over takes its mark with it (`referring_tables`). The study thread counts into
`due` and `asked` and the pass is `running` until it has finished
(`a_pass_given_a_key_studies_and_hears_every_song_so_is_misnamed_fills_unasked`,
`a_pass_with_no_key_studies_and_hears_nothing`, `a_refusal_leaves_the_song_unheard_for_the_next_pass_to_ask`,
`recognition_is_given_up_after_a_run_of_refusals_while_the_pass_goes_on`,
`a_song_heard_is_not_asked_again_unless_the_pass_refreshes`, `a_pass_told_to_stop_studies_nothing`,
`a_song_that_will_not_decode_is_not_decoded_again_until_its_file_changes`,
`a_song_that_will_not_decode_is_studied_again_when_the_pass_refreshes`,
`a_song_marked_under_an_earlier_judgement_is_studied_again`, `a_song_forgotten_takes_its_mark_with_it`,
`a_catalog_of_before_the_marks_gains_them_and_forgets_a_mark_with_the_file`).
The pass is gated as it is, so the study runs only where automatic lookup, online and (if chosen) an
unmetered network permit.

Android's Artwork and details section uses this same pass. Automatic lookup defaults on;
Only on Wi-Fi defaults off and uses the unmetered-network signal. Both choices persist in
preferences. Initialization, scans and new downloads or sync arrivals start an automatic pass
only when those choices and online permit it. Restricting an automatic pass to Wi-Fi stops it
when the network becomes metered. Explicit refresh confirms the library count, restarts with
refresh enabled and offers Stop; retrying missing covers clears the cover retry marks and
the wait of an album nothing matched. Kotlin reads progress and artwork revisions every two seconds while the Activity is
visible and a pass runs, updates the artwork generation the UI keys covers by and refreshes completed catalog
metadata. Leaving the Activity stops observation; native shutdown owns stopping the pass.
The controller awaits the engine before taking its operation mutex, and repeated foreground
notifications do nothing: the first Activity start can precede the service's engine creation,
so waiting there under the mutex would block every later artwork action.

A chosen tree that holds or sits inside one already granted is refused with *holds or sits inside a
folder already in your library* (`OpenedNames.treesOverlap`, as iOS's `FolderFailure.overlapping`): a file
under both would be indexed at two URIs, and deleting identical copies would delete the only file.
The SAF folder chooser starts at Music. Android refuses a tree grant for the storage root and
Downloads itself; Settings offers Use Downloads and the download chooser offers Downloads
directly. This uses MediaStore rather than sending the listener back to the restricted picker.
New deliveries insert a pending row into the Downloads collection with `Download/` as their
relative path, pass its detached descriptor through the existing validation/indexing flow, then
publish it. Duplicate names create separate files. Cleanup and interrupted-delivery recovery
delete only the journalled new row through MediaStore; SAF destinations retain document deletion
and the exact granted URI. Downloads is saved among the chosen sources and rescanned with them;
removing it keeps files and catalog entries. Sync uses Downloads only when explicitly chosen as
its destination, so enabling the source never changes the previous automatic destination.

Search covers songs, albums, artists, release editions and songs within a release; artist
discography pages by identity. Shared song, album, artist and playlist links use the library's
existing resolvers; remote playlist order and repeats are retained, within the service's own page
limits. Importing local matches creates a document playlist in one transaction and one undo step;
uncoded name/artist/length matches must be unique, so an ambiguous row stays missing. Recordings saved for later persist independently of files, deduplicate by recording id or folded identity,
and distinguish held from missing against the current catalog; downloads refresh that view. Recognition
is explicitly asked from Analysis: a supplied AcoustID key sends the stored whole-track print,
otherwise `ByEar` sends a Shazam signature. Candidates are shown, never written as a guess.
`recognise_heard(samples, rate, audd_token)` names a mono clip the front end recorded (`listening.rs`):
Shazam, then AudD where a token is given, answering `HeardAnswer` (`Named` with a `HeardSong` whose
`by` is the service's name and `key` its folded title and artist, `Missed`, `Silent`, `Unreached`
naming the service); both phones record one.

**Listen names the song playing around the phone** (`Listening`, `ListenPlan`, `ListenSheet`): the ear in
Search's header and Library tools' *Listen* open a sheet that records at once. `Host.allowMicrophone` asks
for `RECORD_AUDIO` (refused: the sheet says so and offers the app's settings), playback is paused, and
`Microphone` reads 12 s of mono float PCM at 44.1 kHz from `AudioRecord` on the IO dispatcher
(cancelled with the sheet) into `recognise_heard` with the AudD token. `ListenPlan.after` is iOS's
`ListenNext`: a miss or silence is recorded again up to three times (*Try 2 of 3*), a service out of reach
is said at once, and a found song is a card with *Find it* (the Search tab's library search, typed as title
and artist through `searchAsked`), *Open* where the service gave a link and *Again*. *Keep listening*
records another clip 20 s after a named song or the last miss and keeps a song whose `key` matches quietly;
it ends where a clip cannot be asked. The last eight songs heard stay as *Heard earlier* for the run. The
AudD token is kept encrypted beside the other keys (`audd-token`) and typed in Library tools'
*Recognition* section; blank, only Shazam is asked (`ListenPlanTest`).

AutoEq and pasted EqualizerAPO/GraphicEQ profiles use the shared parser and load as the curve's
bands, every filter kept (`EqualiserImport`), into the curve in use (the bound one on a bound output). ListenBrainz and Last.fm accounts are opt-in,
validate through their existing seams, and submit counted local listens, at most the batch each service takes (`Scrobbler::at_once`, 50
for Last.fm), through the library's `told_chunk` as the desktop does: a listen with no title or
artist is passed over, a batch refused as malformed is sent one by one with the bad listen passed
over, and each service's durable mark moves past every chunk told or passed over, never past one
still owed. Existing history is included only when
asked; Last.fm is signed in to on its own page (`authorize_lastfm` answers it, the screen opens it
in the browser and offers *Cancel* and *Open the page again* while `finish_lastfm_authorization`
waits), and the session it answers is saved into the accounts with the key and secret it was made
under, leaving every other unsaved field as typed; *Sign out* saves the account without its
session. *Headphone correction* (`HeadphoneCorrectionScreen`) opens on the curve in use (read before
its first frame, `currentOf`), searches AutoEq as typing settles or on the keyboard's search, once per
text (offline, a card says so and the field is off); emptying the field clears the results, applying
one is confirmed (`ConfirmDialog`), shows its own progress and says when AutoEq gave no profile.
*Import a profile* follows on the same page, online or not: a name, the pasted text and *Apply
profile*, which commits the parsed curve and says `importSentence` (the bands, the name, a GraphicEQ
fit, and what was held, approximated or passed over). Favourites
are told by `tell_loves(account)` (`loves.rs`), which both phones' 30 s scrobbling loop calls after
the listens (the Scrobbling page says so; there is no send button, and a favourite taken back is
unloved on each saved account). It is the desktop's `Library::tell_loves` over the document
catalog: `loves_told` (service, recording) is weighed against the favourites with a recording,
at most `LOVES_TOLD_AT_ONCE` loves or take-backs per service and call; a love refused with a 4xx
other than 401, 403, 408 or 429 (`resonate_library::refused_for_good`) is noted told, any other
failure stops that service until the next call; one service failing tells the other.
The Scrobbling page ends on *Listening history* (`mobile.md`'s *The listening history taken out,
brought in and aged*): *Keep listens for* is a `ChoiceRow` of `historySpansOffered()` named by
`historyKeptLabel` as the desktop names them, a shorter span confirmed first
(`StoredChoices.forgetsListens`, a `ConfirmDialog`), kept as `history-kept-days`
(`StoredChoices.historyKept`) and handed to `ageHistory` by `LibraryFeatures.keepHistory` and as the
player opens; *Export to a file* is `CreateDocument` (`listens.jsonl`, `application/octet-stream` so
no provider renames it) opened `wt` and detached for `exportHistory`; *Import a file* is
`OpenDocument` opened `r` for `importHistoryFile`; *Bring in from ListenBrainz* and *from Last.fm*
show for a saved token or session and call `importHistory` with the saved account. One history task
runs at a time (`historyBusy`), and `historyStatus` says what it did (`historyBroughtInSaid`).

**Find another version** is a row of the song sheet (`VersionsSheet`, `Sheets.versions`): it reads
`version_searches` and `version_chosen`, offers each search (and *Play your own copy again* while a
version is chosen, `forget_version_chosen`), runs `find_versions` on the IO dispatcher after binding
the served accounts (`LibraryFeatures.served.bind`, which hands them over on the IO dispatcher, as every caller of `serve_from` does, since it takes the served lock readers on other threads hold) and lists the versions under the boundary's
`said` and `trouble`; a held version pressed is `choose_version` (the served accounts bound) and then
`Playback.play` of the song, so the controller's load queues the version; a served one (a download
icon) answers a `VersionChosen` with `download`, which `downloadVersions` queues, and the notice says
it plays once it lands, nothing playing meanwhile (`mobile.md`'s *Another version of a song*).
**The song sheet's *Variants*** shows where `variants_of` answers any (read as the sheet opens) and
opens `VariantsSheet`: the original and each variant held as radio rows, the default selected; a row
pressed is `choose_variant` and its notice.

`share_link(id)` (`sharing.rs`) is the desktop's share over a document row: `Shared` is built from the
row's title, artist, album, year, recording id, ISRC and length (a stored code that does not parse is
left out), the reference is asked where the song streams only while online is reaching, and the
answer is `Shared::written`, `None` where neither a service nor a recording gives a link; both phones
call it.

Monochrome, hifi-api, Subsonic and the listener's TIDAL account use the existing provider matching
and delivery code. Credentials and recognition keys are encrypted with AES-GCM under Android
Keystore. TIDAL device sign-in displays the code and authorization page, and the renewed refresh
token is saved on the TIDAL account. The user chooses a write-granted music folder per download. A data-sync
foreground service retains the engine and offers cancellation; a download waits at most ten seconds for
that service to start and then fails with a notice, so one that never starts cannot hold the
download slot (`DownloadQueue.SERVICE_STARTS_WITHIN_MS`). Choosing Downloads writes its preference on the IO
dispatcher, never the main thread. Background tasks of `LibraryFeatures` share a
`CoroutineExceptionHandler` that logs and says the failure, and `Resonate.attempt` catches every
native failure, a `LinkageError` included, so a screen never waits for ever.

**The copy of MusicBrainz has a page of its own** (`MusicbrainzCopyScreen`, `Screen.MusicbrainzCopy`, the `Setting.MUSICBRAINZ_COPY`
row of the *Library* group, found by the search under *MusicBrainz*, *copy* and *offline lookups*; `mobile.md`'s *A copy of
MusicBrainz fetched from a desktop*). It says the state (`musicbrainzCopyState` over `MusicbrainzCopy.standing` and `dump`: off, none
online holds one, waiting for transfers, no room, looking, receiving, held), and for a copy held its export (the date read from the
dump name by `musicbrainzCopyDumpDate`, in the listener's locale), its size in GB and the packet its amendments follow to with when
they were applied (`musicbrainzCopyFacts`). While one is received a determinate `LinearProgressIndicator` of `received` over `of`
(`musicbrainzCopyProgress`, *N of M GB* and the percentage, its `stateDescription` the same line so TalkBack reads a progress bar with
its value) is redrawn from `musicbrainz_copy()`, read by `LibraryFeatures.refreshMusicbrainzCopy` on the page's own
`repeatOnLifecycle(STARTED)` loop every `MUSICBRAINZ_COPY_READ_EVERY_MS` (a second) only while receiving, through `holding`, so the page never holds the
main poll at its fast pace. *Fetch a copy from my other devices* is `SyncConfig.musicbrainz_copy`, kept as
`sync-musicbrainz-copy-chosen` (on by default, read by `StoredChoices.musicbrainzCopy`: `mobile.md`'s *Taken by default*,
`StoredChoicesTest`), with its effect said under it (`musicbrainzCopyEffect`: lookups answered on the phone, the size, Wi-Fi only
unless `SyncConfig.metered_allowed`). *Remove the copy* (confirmed, `removeMusicbrainzCopy`, which calls a receive under way off)
shows while one is held or received (`musicbrainzCopyRemovable`), and a removal saves the switch off
(`SyncPairing.afterMusicbrainzCopyRemoved`, `SyncPairingTest`), so the state reads *off* and turning the switch on again is what
asks for the copy. Device sync's *MusicBrainz* section is one navigation row to the page whose line is `musicbrainzCopyLine`
over the same `LibraryFeatures.musicbrainzCopy` that `pollSync` reads (sizes in GB by `gigabytes`), never a second switch
(`MusicbrainzCopyWordsTest`, `SettingsWordsTest`).

**A song is deleted from every device beside its plain *Delete*** (`mobile.md`'s *A song deleted
from every device*): while sync is on (`LibraryFeatures.syncsWithOtherDevices`) the song sheet offers
*Delete from every device* and the selection bar *Delete from every device* for deletable songs (the
Manage storage menu offers it whether or not sync is on, above); all open the same dialog (`Sheets.delete(tracks, everywhere = true)`, `sheet_delete_everywhere_explained`),
and `SongDeletion.delete(tracks, everywhere)` forgets the removed songs through
`forget_songs_deleted_everywhere`. `pollSync` first asks `take_deletions_from_other_devices()` and
removes the deletable ones with no consent asked (a MediaStore file waiting on the listener's consent
stays), then forgets them; a song not removed is asked again when the player next opens. *Let my other devices delete songs here* (`SyncScreen`, below the control
choice) is `SyncConfig.takes_deletions`, kept as `sync-deletions-from-others` (on by default, read by
`StoredChoices.deletionsFromOthers`).

**Device sync names a STUN server and a certificate for a private server** (`SyncScreen`): *STUN server* is a field beside *Sync server*, saved with the names (`namesUnsaved` weighs it) as `sync-stun`; *Server certificate* is a row with *Choose a certificate* (`OpenDocument`, read to at most `SYNC_CERTIFICATE_BYTES_AT_MOST` by `LibraryFeatures.keepSyncCertificate` and handed to `sync_keep_certificate`) and *Forget*, its file name kept as `sync-certificate`; both are hidden under *This network only* (`mobile.md`'s *Reaching a private server*).

**Download accounts are a list** (`ProviderAccountBook`, `ProviderAccountRecords`, `ProviderAccountStore`):
any number of Monochrome, hifi-api, Subsonic and Jellyfin accounts, each its own row with its own switch, and at
most one TIDAL account, because the boundary hands back one renewed refresh token
(`refreshed_tidal_token`) that cannot say which account it renews. An account is asked when it is on
and ready (`Readiness`, iOS's `DownloadAccount.readiness`: Monochrome and hifi-api always, Subsonic and Jellyfin
with a server, user and password, TIDAL with a client ID and refresh token; a Jellyfin account is
browsed and played in place and never asked for a want, the boundary leaving it out of `find_download`), and `find_download`
takes every such account, the boundary registering them in the desktop's one order (`providers.md`'s
*Writing one*: a listener's own servers before the hosted services) and racing them; there is no order
of the listener's, as on iOS and the desktop. The stored form is version 2, in the
`provider-accounts` preferences: `accounts-version`, `accounts-ids` (the ids in order) and per id
`account-<id>-provider`, `-server`, `-on` in plain text and `-user`, `-password`, `-client-id`,
`-client-secret`, `-refresh-token` each sealed with AES-GCM under Android Keystore as before. Every
write replaces all `account-` keys in one commit, so a removed account leaves nothing behind. The
first read of an earlier store migrates it in one commit: the single `provider`, `server` and sealed
fields become account 1, copied without being opened, and a store with no account at all starts as
one hosted Monochrome, as the single account's default always asked it; an empty list written later
stays empty (`ProviderAccountRecordsTest`, `ProviderAccountStoreTest`). Every change is
`ProviderAccountStore.change`, a read, an edit and a write under one lock, whether the listener's
(`LibraryFeatures.keepProviderAccount`, `turnProviderAccount`, `removeProviderAccount`) or a
renewed token's. Settings › Download sources lists the accounts with their switches and what each
needs (`accountSummary`) and offers *Add a source* per kind; an account opens in its own page
(`Screen.ProviderAccount`: an id, or none for a new one that is stored only on *Add*) with its
fields, TIDAL sign-in and *Remove* (confirmed). *Ask the hosted services* stays one switch for all. The page ends in *Stream and download*: a
switch for each role each reachable service offers (`Served.backends`, `service_backends`), kept as
`service-roles` by `KeptServiceRoles` (`tidal=stream,subsonic=none`, the services with a role off
alone; text that does not read leaves everything on). A renewed refresh token reaches an open account page as that field alone once the listener has typed into the draft; a draft still equal to the stored account follows it whole.

**A download is a job** (`downloads.rs`), several at once: `begin_download(song)` answers its
number, `find_download(job, accounts)` races every account it is given through `Providers::first` (registration
order, `TURNED_TO_APART`, the grace, `ANSWERS_WITHIN`) and opens the offer taken, falling to the
held-back offers in rank order where one is `Gone` or refused, so the `DownloadOffer` names the
extension, the answering `MusicProvider` and the `Opened::Reading` length before the front end
makes a document. `download_offer(job, descriptor)` copies into it; `index_download(job, uri,
name)` validates and indexes. `download_progress(job)` answers `DownloadProgress` (`DownloadPhase`
Finding, Downloading, Validating, Done, Failed, Cancelled; bytes received; the total where the
provider said one; the provider); `cancel_download(job)` is heard between provider answers, while an
offer opens (on its own thread, looked at every 50 ms) and between 64 KiB chunks, and a cancel
pressed before the find stays (nothing resets it). Shutdown cancels every job; at most 16 settled
jobs are kept. **A found offer waits for its destination at most `OFFER_HELD_FOR` (2 min)**: a
watchdog thread per offer drops the provider's reader (and its connection) and fails the job if
`download_offer` has not taken it, so a front end that cannot create a document leaks neither
(`download_offer` then answers `DownloadExpired`; `an_offer_nobody_takes_is_let_go_and_its_job_fails`).
Taking the offer, a cancel or a settled job ends the watchdog at once. A failure is a typed error whose message is the sentence the app shows, naming the
provider and cause (`NoProvider`, `NotFound`, `Unreachable`, `ProviderAway` (also a provider left
behind unanswered), `ProviderRefused` with the status, `AccountRefused` with the code,
`ProviderUntrusted`, `ProviderMisaddressed`, `ProviderUnreadable`, `WrongSong`,
`DownloadCancelled`); with nothing found, the first provider failure is told before `NotFound`. A
delivery `index_download` refuses as `WrongSong` is declined by every later find of that song for
`REFUSALS_REMEMBERED_FOR` (30 days, the desktop's), across restarts: `refused_offers` keeps it
by the song's wanted identity and the place it was taken from, and each refusal written sweeps the
rows past that age.

**Android runs the jobs as a queue** (`DownloadQueue`, its arithmetic `DownloadPlan`): `download(songs,
folder)` adds a job a song at a time (a song already waiting or running is not added again) and at most
`AT_ONCE` (2) run together (every change to the jobs is one `update`, and a pump claims the jobs it
starts as *Finding* in that same update, `DownloadPlan.claimed`, so two pumps never start one job), each its own `begin_download`, `find_download`, document, `download_offer`,
`index_download` and publish; the first to start asks for the foreground service and every job waits
for it (10 s). A cancel stops one job, Cancel on the card all: a waiting job is cancelled at once and a
running one is marked `cancelling` (`DownloadPlan.cancelled`), which its run checks after the service
starts and right after `begin_download`. The service clears `transferServiceRunning` before it asks
to stop with the latest start's id, so a job asking afterwards starts it again rather than trusting
a service on its way out. The card, notification and `downloading`
read the jobs: one says *Finding*, *Downloading* or *Downloaded name · KiB*, a batch *Downloading 2 of 3 ·
…* and then *Downloaded 3 of 3 songs*, naming the first failure. Each created document is journalled in
`unfinished-downloads` (a set; the old single `unfinished-download` is still recovered) until its job
is done, so a crash deletes each half-made one; `recover` reads `song_uris` first (and touches nothing if that fails) and deletes only a journalled
document the catalog does not hold, publishing one it does, since an indexed song is a finished one: the job drops its
"created" handle the moment `index_download` returns, so a failed publish cannot delete it, and the sync landing's
`unfinished-sync-landing` is settled the same way (`DownloadPlanTest`). *Remember this folder* in the chooser keeps a folder
(`download-folder`), after which a download goes straight there; **Saved for later** offers *Download N missing
songs* and *Download saved songs automatically* (on unless switched off, `download-wants-automatically`).
A saved song row measures the duration beside the options button before laying out the artist and
album, which share one ellipsized line.
Automatic asking runs only while the Activity is visible, online is on and the network unmetered,
a provider is set up and the remembered folder is readable and writable: it waits for
`next_wanted_due` (30 s at least, 30 min at most), asks `poll_wanted_due`, and enqueues what is not already
held, not asking one song again for 30 minutes (`DownloadPlanTest`, `DownloadQueueTest`).

**A download that breaks off resumes from the bytes it kept, on both phones** (`partials.rs`, `Downloads::under`).
A stream offer whose `Opening` is resumable (Subsonic, Monochrome and a keyed hifi-api, whose servers answer
`Range`; TIDAL's segments and a remux cannot, and stream straight into the document as before) is written
to `download-partials/` beside `documents.sqlite` as it arrives, and only copied into the destination
document once whole, then removed, so a cancel, a failure, a lost network or a killed app costs the
document and nothing else (and a destination that refuses the copy keeps the bytes for the retry). The
partial is `<file stem>.<crc32 of wanted_key>.resonate-part` (`naming::named_within`) with a
`.resonate-note` beside it (same length of suffix, so both cut alike) holding the wanted key, the offer's
`taken_from`, the whole's length and its validators, the tag and the date each in a field of its own
(the note's version `2`; a version `1` note, which kept one validator, is read by its shape: `"…"` or
`W/"…"` a tag, a value ending ` GMT` a date, none an empty field, and one whose kind cannot be told
reads as no note, so that partial begins again from byte 0:
`a_note_written_with_one_validator_is_read_by_its_kind`,
`a_partial_whose_note_names_a_validator_of_no_kind_that_can_be_told_is_begun_again`); a note that does
not read means no partial. **`find_download` claims the partial under `Held::resumed` for the whole job** (a second job for the
same want finds it held and streams straight, the sweep finds it living), and opens the offer with
`Opening::open_resuming(Held { bytes, total, validators })`: a partial is asked for only if it is of the same
offer (`taken_from`) and can be checked, by a strong tag (sent as `If-Range`) or a known length
(a `206` must continue from the byte held, framed as its body is, name that total and bear no validator
conflicting with the held ones). A `200` (a server ignoring `Range`, or a validator
that no longer matches), a mismatched `Content-Range`, a `206` bearing another tag or date, or a `412`/`416`
begins again from byte 0 and empties the partial
(`a_partial_answer_of_the_same_length_naming_another_strong_tag_starts_over_from_the_start`); `DownloadOffer.total` is always the whole's length and `DownloadProgress.received` starts at the
bytes kept. The offer found `Gone` and a download over the eight GiB limit delete the partial; a stream
ending short of the known length is a failed read, not a finished file. A partial untouched for
`STALE_AFTER` (7 days) with no living writer is swept when the player opens
(`a_download_cut_off_part_way_resumes_with_a_range_and_yields_the_same_bytes`,
`a_server_ignoring_range_restarts_cleanly_from_the_start`,
`an_offer_that_changed_discards_the_partial_and_starts_over`,
`a_partial_of_another_offer_is_never_ranged_into`). Android has no front-end change: its document is still
created, journalled and deleted as before, and a retry (a new job) finds the partial.

Only a fresh SAF document or pending Downloads row is opened for writing; its URI is journalled
before streaming, bytes are bounded at 8 GiB, and codec probe/duration validation (within
`LENGTHS_AGREE_WITHIN`) precedes
catalog insertion. Failed or interrupted deliveries delete only that newly created document,
including journal recovery on the next start. Validated deliveries fill the song's recording,
release, artist id, disc and position where the document names none, and missing catalog names,
without writing tags, so an untagged file is still recognised as a held want; the wanted row it
answered is stamped `offered_at`. A rescan preserves those names when the document supplies none.

**Text searches share the desktop's ranking before any limit**: `searched_songs` hands every
recording returned by `find_songs` to `resonate_library::ranked_songs`, including the title/artist
reading, grouping, original-versus-variant fit, distinct release counts and compatible ISRCs.
Only then are the best twelve mapped to `SearchSong` and their local holding checked. Taking
fifty in service order discarded originals further down and let remixes lead on both phones.
`an_online_search_ranks_every_answer_before_choosing_the_songs_shown_on_the_phone` puts the
original at position ninety among a hundred variants and checks its identity, code and place.

**Found songs carry their place and whether they are held.** `SearchSong` holds release, release
group, artist id, disc and position beside the recording; `search_song` places a found recording on
the release whose title holds the typed words the title and credit do not, else the first
`in_the_order_worth_offering`. Every online song listing marks `held` through the wanted rows'
`local_match`; a text or song-link search keeps one of the takes sharing a folded title and artist
within `A_LISTING_NAMED_ALIKE_MAY_DIFFER_BY`, the one naming most identity, in first place; release
and playlist listings keep their repeats. A find for a wanted song notes the try on its row as the
desktop does (`tried`, `misses`): an offer zeroes the misses, nothing heard from every provider
counts one, a refusal or cancel neither; `poll_wanted_due` answers the unheld wants due by the
desktop's `Want::due_at` (`RETRY_WAITS`, `POLL_AGAIN_AFTER`, given up at `TRIES_BEFORE_GIVING_UP`),
and `next_wanted_due` the earliest of those times among them (unix seconds), for a front end's timer.

**The sideloaded app says when a newer release is out** (`NewerReleases.kt`), as the desktop's
window does and through the same code: `newer_release()` at the boundary (`updates.rs`) asks the
repository `Repository::of_this_build` names through the shared client, paced by `KeptRelease`
over `latest-release` in the player's folder (`online.md`'s *The latest release*: at most one ask a
day, a failed ask keeping what was heard, only a version newer than this build answered). It asks
nothing while Online is off and, being on the lookup gate's client, nothing while metered unless
*Look up on a metered connection* is on; the kept answer is still told. A build naming no
repository answers `None` and `names_where_it_was_released()` is false, so Settings says it never
asks (`a_phone_offline_is_told_what_was_heard_and_asks_nothing`,
`a_release_no_newer_than_this_build_is_not_told`). *Check for updates* (Settings, App,
`check-for-updates`, on unless stored off: `StoredChoices.checkForUpdates`) runs `ReleaseWatch`,
begun with the player: while the app is in the foreground it calls the boundary at once and again
every `LOOKED_AT_AGAIN_EVERY_MS` (six hours, the desktop's window's), so the network is asked at most
once a day. A newer release is told once a run as a notice (*Resonate X is out · Settings has it*)
and shown under the Version row (`newer-release`): a press opens the release page, the cross
dismisses that version for good (`update-dismissed`), and a later version is told again
(`NewerReleases.shown`, `newerReleasesAreLookedForUnlessTurnedOff`). Turning the switch off hides
the row and asks nothing more. iOS reaches the same call and shows nothing yet.

### New releases

**The phone looks for what the held artists have newly released** (`NewReleases.kt`, over
`mobile.md`'s *New releases*). `NewReleasesLook`, begun with the rest of `LibraryFeatures` once the
engine opens, rests without a timer whenever the look is off, offline or in the background, and
while `NewReleases.mayLook` holds waits `FIRST_LOOK_MS` (two minutes) for its first look and then
`LOOKED_AT_EVERY_MS` (an hour) from the last (`NewReleases.waitUntil`), calling
`look_for_new_releases` until it answers a `stopped` (`NewReleases.goesOn`), each call holding the
engine only for itself. After a look it reads `new_releases_untold`, raises one notification a
release on the `new-releases` channel (*New from* the artist, the title, kind and day; tagged by
the release group, so wanting or dismissing it takes the notification down), or one in-app notice
counting them where notifications are not allowed, and marks them told. The switch is Library
tools' *Look for new releases* (`setting-new-releases`, the `new-releases` preference, on by
default, beside the metered lookup switch and off with online). Home draws what stands as *New
releases* below *Artists you play* (`NewReleasesShelf.kt`): each a not-held cover card (the sleeve
dimmed, `NOT_HELD_COVER_ALPHA`) with the artist, kind and day under the title (`NewReleases.detailLinesAt`: three lines at every text size, so the day is never the part cut off), a close mark
dismissing it, a download mark wanting it (the wants are read again and the download queue told,
with the *Saved N recordings for later* notice), and the card opening the artist's page
(`NewReleasesTest`).

## Services played in place

**The Server page browses and plays every service that plays in place** (Subsonic, Jellyfin or Emby, TIDAL,
the keyed Resonate server, hifi-api and Monochrome; `mobile.md`'s *Services played in place*; `Served.kt`,
`ui/server/`). `Served` (`LibraryFeatures.served`) derives the accounts from the download accounts,
the online switch, *Ask the hosted services* and each service's roles (`Served.from`, a `ServedFrom`): every account that is on and ready
(`ProviderAccountBook.asked`, the list `find_download` is given), less a Monochrome or hifi-api
account with no server while hosted services are declined (so a toggle changes the list handed
over), and none while online is off (`servedAccounts`). `Served.begin` hands each change to
`Served.serve`, which tells `configure_service_roles`, reads `service_backends` and calls
`serve_from` under one lock (so the slot the player's own `Sources` read on every open follows the accounts) and
publishes `served_services` as `Served.services`; every browse binds again first (`Resonate.asked`,
`serve_from` being idempotent for the same list), so a read never races the collector. **It is a page of Settings, not a root, as
on iOS and the desktop**: `Setting.SERVER` (*Online & services*) opens `Screen.Server` and is listed
only while `Served.serving` (at least one service; `SettingsScreen` filters the matches), and when the
last service goes `ResonateApp` cuts every stack at its first served page (`Navigator.leave`,
`Screen.isServed`: the Server page and the served artist and album pages). **The page is one service at a time**:
`FilterChip`s under the search field choose it, shown only where more than one is served;
`ServerViewModel` keeps the scheme picked and `chosenService` answers it while that scheme is still
served, else the first (`ServedChoiceTest`). The root shows `served_first_page` of the chosen one
(Subsonic's artists, TIDAL's favourite artists, albums and songs, nothing for the rest, which then
says to search) in sections as search results are (artists, albums, songs), and the field asks
`served_search(chosen, words)` on the keyboard's search, both read again when the choice moves. Its
pages are `Screen.ServedArtist` and `Screen.ServedAlbum`, each a `CollectionPage` over a `Loaded`
read (`servedRead`: loading, ready, or the failure reported on the notice with *Try again*, the
boundary's sentence, which also says a browse a service does not offer; changed accounts read
again); an artist page is its header (Play and Shuffle over the artist's songs) and a shelf of
album cards; an album page is the library album's, numbered by the service's track number, a row
playing the album from it. Monochrome and the keyed Resonate server are searched for songs alone.
Every row, card and page has *Play*, *Play next* and *Add to queue* in a menu, but where its
service may not stream (`playSongsOf`), whose songs are listed and not pressed; an album or artist
is expanded to its songs off the main thread (`served_song_uris`, in `ServerActions`) before the
controller or the queue is given them, since a network call must not hold the ordered worker. **A
served song plays through the controller as a library one does**: `Playback.playServed` sets media
items whose id is the song's uri, `RustMediaPlayer.handleSetMediaItems` reads each id as a
`QueueSong` (`BrowseIds.queueSongOf`: a served uri, `servedMediaId`, else a library id,
`BrowseIds.trackOf`) and calls `load_songs`, so a list another controller sets keeps its served
rows beside its library ones. **A served row has
id 0**, told by `Track.served` (id 0 and a uri of one of `SERVED_SCHEMES`: `subsonic:`, `jellyfin:`, `tidal:`,
`resonate:`, `hifi-api:`, `monochrome:`); everything keyed by song id keys it by `Track.pictureKey`
(its uri) or `Track.rowKey` (its queue row) instead, and `findTrack(0)` is nothing. A queue holding
served rows is saved and resumed by the boundary like any other. Its cover is `Served.bitmap`
(`served_cover`, four at a time, decoded at the bucket drawn into a 24 MiB `LruCache` keyed by uri
and bucket, a failure (Monochrome has no covers) remembered until the accounts move and leaving
the placeholder) drawn by `Artwork`, `WideArtwork` and Now Playing through `rememberCover`, and the
session's thumbnail is the same bitmap (`artworkBitmap`), so the media notification, the lock
screen, the mini-player and the widgets show it. A served row's song sheet offers only the player's
own entries and *Remove from queue*; the player's lyrics button, favourite heart and the title links
are off; *Save queue as playlist* leaves served rows out (`ServedTest`, `ServerWordsTest`). **A party's streamed row is id 0 with a `party:<row>.<extension>` uri**, told by `Track.streamed`; it is keyed
like a served row (`pictureKey`, `rowKey`) and its cover is `Served.bitmap` too, asked through
`streamed_cover` and keyed by the uri and `Track.artRevision` (the party), a failure not
remembered since the head may not have arrived. Its lyrics pane runs on `Track.lyricsKey` (the
boundary's `StreamedKey`), which `Place.track`, `rememberLyricsState` and `LyricLines` use in
place of the id (`ServedTest`). **A served
song is counted and starred** (`mobile.md`): its listens are in the statistics with no change here, and
a song row whose `ServedSong.favourite` is not null draws `ServedStar`, a star toggled at once and put
back with the notice if `favour_served_song` fails (`ServerActions.favour`); Now Playing's heart is on
for a served row only where `marksFavouritesOf` finds its service's `ServedService.favourites`, and
`Resonate.favourite` sends a served row to `favour_served_song` instead of the catalog, with no *Add to
playlist* offer (`ServedTest`).

## Device sync

`sync.rs` is the bridge to `resonate-sync`: `DocumentCatalog` implements its `Catalog` over the
document catalog, and `MobilePlayer` holds at most one running `Sync`, started and stopped as a
whole (`sync_start` leaves the previous one first; `shutdown` stops it before anything else). Its
ledger is `sync.sqlite` and its staging folder `sync-staging`, both beside `documents.sqlite`.
**A pairing code is kept before anything can offer it.** `sync_start` never mints: a blank key with
sync on is refused (`Error::NoPairingCode`) and a key that reads as no code is refused
(`SyncOp::ReadCode`), both before the running group is left, so a typo or a lost write leaves the group
that runs as it was (`a_code_that_reads_as_none_is_refused_before_the_group_running_is_left_and_the_kept_one_joins_it_again`,
`a_blank_key_is_refused_so_no_code_is_offered_that_was_not_kept_first`). A front end mints with
`sync_new_code` and writes the code first: Kotlin's `SyncSettingsKeeping.read` mints a blank key and
writes it (`ProviderAccountStore.writeSync`) before it hands the settings on, so every copy of
`syncConfig` carries it; a write that fails hands nothing on, says so once and is
`SyncSettingsTrouble.CODE_UNKEPT`, which the sync screen shows with *Try again*
(`LibraryFeatures.keepSyncCodeAgain`) and the next foreground reads again, minting afresh, since
the code that was not kept was never offered (`SyncSettingsKeepingTest`). Kotlin keeps the code encrypted beside the
provider accounts, with the other choices (enabled, server, device name, the three follow switches,
mobile data, `sync-nearby-only`) in plain preferences. **A typed code is read before it replaces
anything**: `joinSync` asks `SyncPairing.joining`, which reads it through `sync_code_spelled` (the
code's own spelling, `None` for no code) and saves the joined settings only for a code that reads,
so the key stored is never one that cannot start (`SyncPairingTest`); the join field says *That is
not a pairing code* and *Join* stays off until it reads. **A start that fails is told, not
shown as starting**: where `sync_start` left the running group and the new one then failed (a
ledger that will not open, a certificate named but gone), the boundary keeps the config that failed
and `SyncStatus` answers `SyncStanding::Failed` with its code; `sync_retry` starts it again with no
setting changed (`a_start_that_fails_is_told_as_failed_and_a_retry_takes_it_up_once_the_fault_clears`,
`a_restart_whose_certificate_is_gone_is_told_as_failed_and_a_retry_takes_it_up_once_it_is_kept`), and
`sync_stop` or the next start forgets it. The status row then reads *Couldn't start* with *Try again*
(`LibraryFeatures.retrySync`) in place of *Sync now*, and every reading of whether sync runs takes
`Failed` as off (`SyncStanding.runs`). **A read of them that throws leaves sync
unset** (`SyncSettingsKeeping`): a `KeyStoreException` or `AEADBadTagException` never becomes a blank
key that would mint a new group and be written over the kept one, as iOS refuses (`ios.md`); sync is
neither started nor written back, the failure is said once, and the settings are read again each
time the app comes to the foreground until they read (`LibraryFeatures.readSyncAgain`,
`SyncSettingsKeepingTest`). **A key lost for good is started over by the listener, never on its
own**: while the settings cannot be read the sync screen says so in place of its list and offers
*Start over with a new group* (`sync_start_over`), whose confirmation says plainly that every device
it synced with must be paired again. `LibraryFeatures.startSyncOver` asks
`SyncSettingsKeeping.startOver`, which forgets the sealed code (`ProviderAccountStore.forgetSyncKey`),
reads the plain choices again, which mints and writes a code through `syncNewCode`, as *Start a new group* does;
the result is applied (a join waiting for the settings is taken then). Sync is on unless switched off and runs
only while online is, unless `nearby_only` (*Only this network*: `Server::Nowhere`, no server
dialled, which runs with online off); `sync-nearby-only` defaults off, so the hosted server is dialled. A setting change restarts it with the code kept, so two starts in a row never mint two codes.
**A sync setting is kept, then shown, then applied, in the order asked** (`SyncSettingsKeeping`):
`LibraryFeatures.changeSync` hands the keeper an edit (the sync page's switches and names, a certificate kept or
forgotten, a join, a new group), which `ask` queues on the caller's thread and `keepAsked` lays, in that order, on
the settings last kept, writing each (`ProviderAccountStore.writeSync`) before `config`, the `syncConfig` the page
draws, shows it. Every start of the service goes through `applying`, one mutex, and takes the settings last kept
at that moment; an apply whose change a later apply already served (its generation passed) is skipped, so two quick
changes reach the preferences and the running sync in order and the last wins on both, never one restart undoing
the next. A retry and the background pace hold the same mutex (`serving`) without counting as an apply. A write
that fails moves nothing: it is said (`SyncSettingsUnsaved`, the settings staying as they were), the page and the
service stay on the settings last kept and the next change builds on those, never on the refused ones a
`SharedPreferences` commit leaves in memory. **The store is read once**: a later `read` (the engine opened again)
answers the settings held, and reading, minting a blank key's code and keeping a change share one lock, so a
startup read or the code it mints never writes over a newer change, and a change asked while the code is minted is
laid on top of it (`SyncSettingsKeepingTest`).

A song is found by recording id, else by folded artist, title words, album when named and a length
within 2 s, the desktop rule; the lookup reads an in-memory index rebuilt whenever the catalog
revision moves. That revision is an update hook over `documents`, `playlists`, `playlist_rows`,
`playlist_queries`, `received` and inserted or deleted `listens`. **The phones keep saved queries**
(`keeps_queries`): `DocumentCatalog::playlists` lists only the playlists with no `playlist_queries`
row and `queries` the rest, `write_query` refuses a reading code `Direction::coded`
cannot read (`Refused::Unwritable`) and writes a sort code a later build added as it came, read as
relevance (`an_order_a_later_build_added_is_read_as_relevance_and_kept_as_it_came`) and makes a new playlist where `at` names a
list, as `write_playlist` does where it names a saved search
(`a_saved_query_from_another_device_is_held_as_a_saved_search_apart_from_the_lists`). A synced playlist write replaces its rows, takes a free
name and steps `playlists.revision`, so an undo step from before it is refused as changed. Only this
device's counted listens are offered, the newest one only once 15 minutes old; another device's
listen is kept with `elsewhere = 1`, counts in history and statistics and is never scrobbled.
A holding's size is reported as 0, since a document row carries none; a song is served through the
`content` media provider's own descriptor.

A song from another device cannot be written through SAF from Rust: `land` moves the staged file into
app-private `sync-received`, notes it in `received` and answers that it landed (the file owned throughout, `mobile.md`'s *A received file is always owned*), and `holds` counts a
waiting song as held so it is not asked for twice; a song `land` finds already held (indexed or
waiting) is answered landed and its staged copy dropped, never queued a second time. **A song landed is held by what was asked for, never fetched again**: `sync_receive` notes each key of the recording the sender announced against the document it indexed (`note_received_as`), and `holds` and `open` look a recording up by name first, then through `songs_received` (`DocumentCatalog::candidates`; a synced playlist write, a favour, a credit, kept words and `held_as` resolve the same way, `resolved_in`, so such a song is written into its playlists and keeps its favourite, `a_song_landed_under_the_names_of_its_own_file_stays_in_its_playlist_and_favourites_and_settles_once`), so a file whose own tags name the song otherwise than the sender's catalog does (a corrected title, a missing album) is neither fetched on every follow nor refused as `Missing` when that sender asks for it back (`a_song_landed_under_the_names_of_its_own_file_is_held_by_what_was_asked_for`). **Every row a recording resolves to is weighed** (`Index::resolved` answers each MBID and name match, `received_as` each noted row), and a row holds the song unless its document reads `NotFound`: one refused or out of reach (an SD card or USB drive away, an offline File Provider, a transient `document_refused()`) is held, as `hide_missing_songs` keeps it visible, and a row hidden because its folder was withdrawn is held without being opened, so neither an unreadable copy hiding a readable one nor a folder away has its songs fetched again into another (`a_song_out_of_reach_for_now_is_held_and_only_one_not_found_is_fetched_again`, `every_copy_a_song_resolves_to_is_tried_so_an_unreadable_one_hides_no_readable_one`). **A song is known by its file, however it was asked for**: `land` probes the received file (`probe_scanned`'s packets digest, frames and rate) and, where a visible document whose file stands is that file (`answers::the_same_file`, probing a document of that length whose identity is not kept, as `take_study` does), notes the asked keys in `songs_received` against it and lands nothing; where a waiting song is that file, the keys go into `received_also` and the second copy is dropped, so a renamed request or a second sender's spelling neither fetches nor queues the song again, and `holds` counts those keys as waiting (`a_song_asked_for_under_another_spelling_is_known_by_its_file_and_not_landed_again`). **A landing is one transaction**: noting every key of the waiting song (its own and `received_also`'s) and deleting its `received` row commit together, and `sync_received` first drops a waiting song already held through `songs_received`, by its file, or by a visible row its recording resolves to (`Index::resolved`, read once a poll, the match `holds` trusts), so a kill between indexing and forgetting never lands it twice and a download or scan of another encode indexed while it waited is settled onto rather than copied beside (`a_song_indexed_before_its_waiting_row_was_forgotten_is_not_landed_twice`, `a_waiting_song_another_encode_of_which_was_indexed_meanwhile_settles_onto_that_row`). `sync_receive` itself does not check again: the phones create the destination document before calling it, so settling there would leave an empty document. **A file of the same bytes or the same audio already standing where the song would be, at the root or filed, is the song**, as the desktop's `filed::Landed::Standing`: the front end first asks `sync_standing_folders(id, layout)` (the layout the phone's *Organise* keeps, else the default) for the folders under the destination a copy may already be filed in, which `standing::folders_filed_in` renders from the waiting file's own tags (the song's names where a tag is missing, as indexing would name it) through that layout, every layout a paired device tells (`mobile.md`) and `DEFAULT_LAYOUT`, each spelled `Naming::Anything` and `Naming::Portable`, and, where the file names no album artist, a second time with the artist as album artist, as most organisers file such a song: the parent folders only, deduplicated, never the root, so four a layout at most and usually one or two (`Sölvi/Seabrook`). It then hands `sync_receive_standing(id, layout, standing)` the documents of the destination's root whose names begin with the song's stem and every file of each of those folders (`StandingDocument`, its URI, its name and the `folder` it stands in, empty for the root). The boundary works the folders out again and weighs (`standing::weighed`) a root document only where it is named as the landing name or a numbered copy of it (`name (n).ext`, `named_alike`, both names composed to NFC first, as `file_name_for` composes the landing name, so a name a folder hands back decomposed is still the song's; `a_standing_name_spelled_decomposed_is_the_composed_name_a_landing_gives`), and a filed document only where its folder is one of those (compared composed) and it is named alike or carries the landing's extension (an organised file is `02 Wavebreak.flac`), at most `FILED_COPIES_WEIGHED_AT_MOST` (64) of them, the named-alike first (`a_filed_folder_has_its_named_alike_weighed_first_and_never_more_than_the_bound`); a document from any other folder is never opened (`a_copy_in_a_folder_the_song_would_not_be_filed_under_is_not_looked_at`). It compares each byte for byte with the waiting file through the document provider, else probes it for the waiting file's packets digest, frames and rate (a sender whose copy carries other tags), and indexes the first alike as `sync_receive` would, at its own URI and name, answering `None` where none is, after which the front end creates a document in the root as before (`a_song_whose_bytes_stand_at_its_name_already_is_taken_as_that_file_and_not_copied_again`, `a_song_whose_audio_stands_at_its_name_in_other_bytes_is_taken_as_that_file`, `a_song_whose_audio_stands_filed_under_its_album_in_other_bytes_and_another_name_is_taken_as_that_file`), so a reinstall that lost the catalog but kept the files, organised or not, lands nothing beside them. A whole-tree walk is never made for a landing, since a SAF tree is listed a query a folder; a copy filed by a layout no device here or paired files by is not seen. A document made for a landing, a download or a sync is created under the mime type the platform maps its name's extension to (`MusicDocuments.mimeOfName`), since a provider given another type for the same extension appends its own (`song.flac.flac`). Kotlin polls `sync_received`, asks `sync_standing_folders` with `FolderOrganising.layout`, then `sync_receive_standing` with `MusicDocuments.standing` (a SAF tree's root children and each folder's files, reached name by name through `StandingCopies` over the `DocumentTree` seam, a folder composed to NFC on both sides and one with an unnameable piece never listed, `StandingCopiesTest`; in Downloads, the rows on the stem and those whose `RELATIVE_PATH` is `Download/<folder>/`), and only then creates a document in
the chosen writable music folder (the first writable one other than Downloads unless chosen; `SyncLanding.destination`, `SyncLandingTest`), **never another folder where that one is out of reach** (the songs wait, the notice saying so). **A destination opening lands the songs held back at once and says so**: the verdict that held them (`Away` or `Nowhere`) is kept, and when choosing a folder on the sync page (Downloads among them) or a folder list read again makes the destination reachable (`SyncLanding.opened`), `landingMayHaveOpened` clears the notice, wakes the poll (`pollSoon`) and says *Fetching N songs from your devices into <folder>* (`SyncLanding.beginning`, a plural); where the sync is quiet (`SyncLanding.followsAgain`: on, nothing moving, settled) it also asks `sync_force`, so songs refused earlier are followed again, and a sync running is left to carry on, never started twice. While songs land, `syncKeeping` counts those left and the sync page shows *Keeping N songs from your devices* under Transfers with the folder, and the *Kept N songs* that ends a landing the listener opened is said whatever *Tell me what the library finds by itself* says (`SyncLandingTest`). It journals its URI as
`unfinished-sync-landing`, and hands the fresh descriptor to `sync_receive`, which copies the bytes,
validates and indexes the document as a download is, and forgets the waiting song once it landed; a
failure leaves it waiting (`a_song_that_fails_to_land_waits_for_the_front_end_to_try_again_or_give_it_up`).
**A failed landing holds back that song alone**: it deletes only the new document and waits a
minute before that song is tried again, the rest landing meanwhile; a song refused
`LANDING_TRIES_AT_MOST` (3) times in a row is dropped with `sync_refuse_received`, which tells the
sync service (`Sync::refused`) so the song is not fetched again at once. **The landing poll's state is
one `LandingLedger`** (refusals, publications waiting and the last failure; `LandingLedgerTest`), from
which `LandingWork` (the waiting songs, the publications, the destination and whether songs move) derives
the notice, the transfer flag and the poll's pace, so the three never disagree. **A publication is
tracked apart from the landing**: a song `sync_receive` indexed has left the receive queue, so the
MediaStore update that clears its pending state (`MusicDocuments.published`; only Downloads has one)
failing is never a refusal, and the document is retried every `PUBLICATION_PAUSE_MS` (10 s) while the
app stays open, before any further song lands (the journal holds one URI). **A publication that never
succeeds is bounded**: after `PUBLICATION_TRIES_AT_MOST` (5) tries (the first at the landing) it stops
being due and frees the queue, so one refused document costs that song alone; the song stays indexed
and its document pending, its URI moves from the journal into the `unpublished-sync-landings` set
(`notPublished`), and the next start settles each as it settles the journal
(`settleUnpublishedLandings`: published where the catalog indexes it, deleted where not, kept in the
set where that fails too). A restart settles the journal as a leftover does. **The notice is derived**: the *held back* sentence while songs wait for a
destination out of reach, else the last failure while anything is pending (`LandingLedger.said`: a
`LandingFailed` or the boundary's own message, both already in the language spoken, else the generic
*could not be kept*), and nothing once the queue settles, a song dropped after its last refusal
clearing it; a later song starts with no failure. **A destination out of reach holds no transfer**:
songs waiting for an `Away` or `Nowhere` destination leave `transferring` to songs moving from
another device alone, so the data-sync foreground service ends, the carry-on job is not scheduled and
the background poll falls back to 30 s (`LandingWork.pollEveryMs`), which reads the folders again at
most every 30 s while songs are held back (`LandingWork.rereadsFolders`), so a card put back wakes the
landing through `landingMayHaveOpened`. A received song's
file name drops `/ \ ? : * " < > |` and control characters, so a FAT, exFAT or SMB folder takes it. A
download's file name does too (`downloads::file_stem_of`, the one stem both use).
`SyncedDevice.id` names a device (the hex `DeviceId`; names repeat after a reinstall), which
`sync_forget_device` takes; `HandedOff.id` likewise, and `sync_continue_from` and
`sync_fetch_missing` take the id (a name is still read where no id matches). The sync screen's
pairing code stays hidden until *Show pairing code* is pressed; its text is absent from the
accessibility tree while hidden. **A computer is paired by the system camera or any QR scanner**: the manifest's `MainActivity` filter takes `VIEW` of `resonate://pair` (`DEFAULT` and `BROWSABLE`, which a scanner needs), `opening` hands the link to `LibraryFeatures.offerPairing` (`sync_code_in_link`), and `PairingOffer` asks *Join these devices?*, naming the code, before `joinSync` (which also turns sync on; one made before the settings are read waits in `joinWaiting`) and opens the sync page, as iOS does. Resonate never touches the camera. `song_uris` lists every document's URI, hidden ones included.

`ACCESS_NETWORK_STATE` lets the default-network callback report `NET_CAPABILITY_NOT_METERED`; songs
move only on an unmetered network unless mobile data is allowed. The same callback
(`LibraryFeatures.watchNetwork`, registered at start and unregistered in `stop`) tells the boundary
the network through `ConnectionMeters.of` and `report_connection`; *Look up on a metered connection*
(`enrich-on-metered`, Library tools) and *Download on a metered connection* (`download-on-metered`, on,
Download sources, read by `StoredChoices.downloadOnMetered`, which reads an older
`stall-downloads-on-metered` the other way round) are handed to `configureEnrichOnMetered` and
`configureDownloadOnMetered` at
start and on a change, and `tick` reads `downloadsWaitOnTheMeter()` while a download runs so the
download card says *Waiting for a network that is not metered* (`DownloadPlan.meterLine`). While sync runs Kotlin holds a
`WifiManager.MulticastLock` (`CHANGE_WIFI_MULTICAST_STATE`, a `MulticastHearing` begun by `initialize`, held while the Activity is in the foreground or a background sync pass or transfer runs, released in the background at rest, when sync stops and when the
repository closes), so beacons and Bonjour from devices on the same network are heard (`sync.md`'s *Nearby*); the status text counts them when the server is away and a
playlist's menu offers fetching from a nearby device whatever the server's standing. Kotlin polls the status every two
seconds while the Activity is started (30 s otherwise while sync runs or work is pending, sleeping until woken when sync is off and no transfer or copy runs), refreshes the library and playlists when
`SyncStatus.arrivals` moves, and keeps the data-sync foreground service while songs move or can land. A landing that kept songs says *Kept N songs from your devices* only when that same switch is on.

**Sync goes on with the app closed** (`BackgroundSync.kt`). The engine lives only while something
retains `LibraryRepository` (playback, a download, a party), so once the last owner lets go sync
stops with it. `SyncJobService`, a `JobService`, is that owner in the background: it retains the
library (starting the process and engine where none runs, and marking the features not in the
foreground where no Activity is attached), runs `LibraryFeatures.syncUntilQuiet`, then releases it
and calls `jobFinished`. Two jobs start it. **The wake** (`PERIODIC_JOB`) runs every 15 minutes
within 5 (`WAKES_EVERY_MS`, `WAKES_WITHIN_MS`) on any network with the battery not low, persisted
across a reboot (`RECEIVE_BOOT_COMPLETED`); `syncWith` keeps it scheduled while *Sync in the
background* (`sync-in-background` in the `library-features` preferences, on by default, the sync
page's switch), sync and online (or *Only this network*) are on, and cancels both jobs otherwise. A
wake already scheduled with the same period is left alone, since scheduling again would restart its
clock. **The carry-on** (`CARRY_ON_JOB`, one-off, any network) is scheduled by
`MainActivity.onStop` through `carryOnInBackground` when sync is not quiet or songs wait to land in a destination that can be reached, so
leaving the app mid-transfer neither freezes nor ends it; one already pending is never replaced,
which would stop it running. A pass makes `pollSync` poll every two seconds (and at once, through
`pollSoon`) and publishes each poll's status after landing what arrived (`SyncPass`, stamped when
the status was read, so the pass reads no status from before it began). **A pass ends when sync is
quiet** (`BackgroundSync.quiet`: off, or nothing moving and either `settled` or nobody to meet,
neither dialling nor connected and no other device online or nearby) for `QUIET_FOR_MS` (6 s), and
it has listened at least `HEARD_FOR_AT_LEAST_MS` (20 s, long enough for beacons and Bonjour); it
gives up at `RUNS_AT_MOST_MS` (8 minutes, inside the system's 10), asking to be rescheduled only
while songs still move. A pass starts no data-sync foreground service, since the job already holds
the process, and never forces sync, since *force* forgives deletions (`sync.md`'s *The service*)
(`BackgroundSyncTest`). On the emulator a forced run (`adb shell cmd jobscheduler run -f
org.resonate.android 7101`) cold-starts the process, dials and finishes alone after 20 s.
Playlist menus offer fetching their missing songs from each online device and keeping their songs
here; the queue offers continuing what another device was playing, starting it through the Media3
controller when that device was playing.

**Another device is driven from its row** (*Drive*, `DrivenDevice.kt`: transport, volume, seek, and jump, move and remove by row; a watch whose read fails with `SyncOff` or `UnknownSyncDevice` ends in a sentence of its own, `DrivenWords.watched`, and any other failure keeps asking and reads again) **and this one is driven by another** as far as *What your other devices may do here* lets it (`sync-control`, `SyncControls`; a sound begun from elsewhere asks audio focus, `soundBegan`; `sync.md`'s *One device drives another's zones*).

Remaining desktop capabilities are open work in `docs/BLOCKED.md`.

## The welcome tour

**A fresh install is welcomed once; an install already in use never is.** `Welcoming` is built in
`ResonateApplication.onCreate`, before the engine opens a catalog, and reads `welcomed` in
`library-features` (`Welcomes.WELCOMED`). Where the key is absent it is settled at once by
`Welcomes.welcomed`: an install that left a trace from before the tour (`EarlierInstall.of`: the catalog
file `documents.sqlite`, any key in the `appearance`, `library-features` or `playback` preferences, or a
persisted folder grant) is written as welcomed, so an upgrade never sees the tour, and anything else is
written as not yet. Only finishing or skipping writes true (`Welcoming.welcomed`), so a listener who leaves
midway meets the tour again at the next launch (`WelcomingTest`, each older shape among its cases).
*Settings › Welcome tour* (`setting-welcome-tour`, in the App group) opens it again through
`Welcoming.again`; opened that way, Back on its first step closes it (`TourFlow.backward` answers
`Finish` while `returning`).

**The tour is drawn over the shell, not pushed on its back stack.** `rememberTouring` mirrors
`Welcoming.shown` into saved state, so after process death the tour comes back on the step it was on (both
pager states are saveable), and while it is shown the shell beneath is hidden from accessibility as it is
under Now Playing. `WelcomeHost` keeps a back stack of its own (`Screen.Welcome`, drawn by `WelcomeTour`)
through the shell's `Pages`, so a step that opens an existing page pushes it inside the tour and Back
returns to the step. Only `StatusNotice` stands under the tour, not the banners, since the Library step
shows the scan itself.

**Six steps** (`WelcomeStep`), the content held to `TOUR_WIDTH` and every step scrolling:

- **Hello**: the mark, its bars lifted in turn through `ResonateMark`'s `lift`, a one-line promise and
  three more, *Get started* and *Skip setup*.
- **Look**: three previews drawn from each scheme (System split by the system's own dark setting, never the
  app's), choosing through the Appearance page's store so the whole app changes at once, then the same
  accent `Swatches` and the pitch-black switch.
- **Library**: *Choose a folder* and *Use Downloads*, the host's own flows. A refused permission is
  explained with *Try again* and *Open app settings*, and coming back from the app's settings with it
  granted takes Downloads in at once. The scan's live count reads `scanRead`; the folders chosen are listed.
- **Accounts**: rows (`TourCard`, unboxed) opening Music services, Scrobbling, Spotify and Device sync, each telling its state
  live, an *Online* switch above them while offline. `AccountsHeld` counts only what the listener
  brought: `servicesBrought` passes over the default Monochrome account and `otherDevices` over this
  device in the sync list.
- **How it works**: five swipeable cards (`GuideCard`), each a Canvas illustration that moves only while
  it is the card shown, drawn left to right in a right-to-left language (`LeftToRight`).
- **Done**: the look, the music and the accounts summed up (`TourWords`), and *Start listening*.

Every step but the first and the last has Back, Next and *Skip setup* (`TourFlow.skips`); system back goes
back a card or a step. `rememberCalm` stops every loop and turns each move into a snap (`Calm.still`).
`TourWordsTest` holds the flow and the summary's words. **Instrumented tests start welcomed**:
`WelcomedRunner` writes `welcomed` before the application is created, so the tour never covers the
screens they drive.

## Checks

From the repository root, `android/gradlew -p android :app:assembleDebug :app:lintDebug` builds
both native ABIs and checks Kotlin and the manifest, and `:app:testDebugUnitTest` runs the plain
JVM tests (`android/app/src/test`: queue edit arithmetic, queue read pacing, the loves sentence, the settings search, the search words, the lyric lines, the accents, the organising of a tree against a fake one, the welcome tour's first-launch decision and its steps) and the screenshot tests of
`android/app/src/testDebug` (*Previews and screenshots*, below).
`python3 android/check-native.py --sdk "$ANDROID_HOME"` checks ELF/APK alignment and runs
clippy for both native targets in one run each, with and without `resonate-mobile`'s `lab` feature. With an emulator or device connected,
`android/gradlew -p android :app:connectedDebugAndroidTest` exercises native loading, document
identity, decode, playback, seeking, resumption, sound-setting restoration, sleep timers,
metadata/artwork/sidecar lyrics, analysis, filtering, duplicate playlist/queue rows, listening
thresholds, offline enrichment, wants and playlist import, a loopback provider download,
MediaStore Downloads publication and stable rescan identity, encrypted account storage,
favourites, playlist edit/undo, navigation, Activity recreation, Media3 background controls and
notification, task-dismissal pause, audio focus and noisy-output events, a controller's queue
edits, the service's destruction giving the repository back and a failing poll tick said once. CI uses API 34 (the minimum) and API 36 x86_64
emulators; the local Pixel_10_Pro AVD additionally exercises 16 KB pages. Real hardware
remains necessary for Bluetooth, USB DAC and device-fidelity claims. UI checks clear the
accessibility cache before each poll (`forgetTheCachedTree`): an API 36 screenshot can show current controls while the
cached tree still reports the preceding value. All write tests use copies.
An emulator image can report an output latency that climbs to about six seconds (Oboe's
`calculateLatencyMillis` against a deep sink), so the heard position trails the decode by that much,
the visualiser's tap (which reaches back the ring, half a second and 32 768 frames) draws silence,
and a song shorter than the latency is never heard to its end. `LibraryFeaturesTest` therefore
plays a 20 s song, counts a play past ten seconds, asserts only that the visualiser answers a full
frame, and waits 40 s; `PlaybackLifecycleTest` waits 30 s. Two `RustMediaPlayer`s in one process steal audio
focus from each other (each takes it when the engine starts sounding, the other hears a loss and
pauses), so a test that builds its own adapter stops the service first
(`PlaybackLifecycleTest.stopTheService`, which presses the notification's *Close* (`closePlayback`) and waits for an idle player
before it asks, on the main thread and until the service has gone: Media3 calls `startForegroundService` at every notification
of a sounding player, so a `stopService` from another thread or before the player is idle either leaves the start that
follows it alive or takes away a service not yet in the foreground, for which Android ends the process). `android/print-failures.py` prints every failing
instrumented test with its trace from `androidTest-results`; CI runs it after each emulator step so
a failure reads in the log without the uploaded report.

## Previews and screenshots

**A screen drawn on the JVM takes plain Kotlin state, never the boundary**, since a JVM test cannot
load the native library. Such a screen is two composables: the wired one collects the view model
and `LocalResonate` into a state class and implements an interface of presses over them, and the
plain one draws from those alone. `NowPlaying` builds `NowPlayingState` (the `Playing`, the next
song, the `Appearance`, the sleep timer's remainder, the zone shown, whether a favourite may be
marked) and `ModelPresses` (a `PlayerPresses`) for `NowPlayingScreen`, which takes the position as a
`State<Long>` (read only by the scrubber, so the 50 ms ticks recompose nothing else) and takes the
key handling as a modifier. It draws its lyrics, served download and sheet slots inside the
artwork's theme. The wired `LyricsPane` supplies `LyricsState`, the zone's `SingingAlong`, and
`ModelLyricsPresses` to the plain pane. The state carries the song's sheet, whether to follow it,
and the empty state's flags. Only the lines read the clock's `State<LyricFrame?>`.
`LyricsScreen` supplies `SongLyricsState` and `SongLyricsPresses` to `SongLyricsPage`,
which shares `LyricsContent` with the pane and also draws the timing and save controls.
`MiniPlayer` gives `MiniPlayerCapsule` a `MiniPlayerState`, the position as a `State<Long>`, and
`ModelMiniPlayerPresses` for transport and expansion. `LibraryScreen` builds
`LibraryState` and `ModelLibraryPresses` for `LibraryPage`, whose shelves are a slot; `SongsTab`
builds the default filter (`defaultTrackFilter` is a native call) and `ModelSongsPresses` for
`SongsShelf`, which takes the whole song count apart from its rows so a paged scene reads its whole
library (grouped as the region formats `%1$,d`); `AlbumsTab` builds `AlbumsState` and
`ModelAlbumsPresses` (`AlbumsPresses`) for `AlbumsShelf`, `ArtistsTab` builds `ArtistsState` and
`ModelArtistsPresses` (`ArtistsPresses`) for `ArtistsShelf`, and `PlaylistsTab` builds
`PlaylistsState` and `ModelPlaylistsPresses` (`PlaylistsPresses`) for `PlaylistsShelf`.
The player's sheets split the same way, each wired composable owning its `ModalBottomSheet` around
a plain content composable: `QueueContent` draws the `QueueView` through `QueuePresses` and takes
the mix button and a served song's download as slots, `ZonesContent` draws a `ZonesState` through
`ZonesPresses`, `SpeedContent` a `SpeedState` through `SpeedPresses`, `MarksContent` a
`MarksState` through `MarksPresses`, and `SignalPathContent` a `SignalPathState` alone. The dialogs
a sheet's rows open belong to its content.
`AlbumScreen`, `ArtistScreen` and `PlaylistScreen` each collect their view model into
`AlbumScreenState`, `ArtistScreenState` and `PlaylistScreenState` for their plain overloads.
`ModelAlbumPresses`, `ModelArtistPresses` and `ModelPlaylistPresses` wire their page actions and
share playback, queue, song options and the live selection bar through `ModelCollectionPresses`.
The wired screens host the dialogs and sheets for their page actions.
`FavouritesScreen`, `MixScreen` and `SuggestedScreen` share `SongCollectionPage`, which takes a
`SongCollectionState` and the Explore rows and counts when offered. `ModelSongCollectionPresses`
wires playback, Explore, selection and queue actions. The wired collection owns the Explore feed
and download chooser. `ExplorePlaylistScreen` supplies `ExplorePlaylistState` and
`ExplorePlaylistPresses` to `ExplorePlaylistPage` and owns the download card and chooser.
`DetailsScreen` draws `DetailsPage` from `DetailsState` (including `InspectorState`), and
`AnalysisScreen` draws `AnalysisPage` from `AnalysisState`. `VisualizerScreen` owns the lifecycle
of the tap and rotation, giving `VisualizerPage` its drawing state so only the plot reads each
frame. `WelcomeTour` gives `WelcomePage` the look, library and accounts in `WelcomeState`; the
page holds the two saveable pagers and its presses run permission checks and navigation.
`IdenticalSongsScreen` and `OrganiseScreen` draw `IdenticalSongsPage` and `OrganisePage` with
their result and preview state. The wired Organise screen checks a typed layout through the
boundary before the plain page sees the result. `WrappedDeck` owns the dialog, reminder tracking
and share action around `WrappedPage`.
`SettingsScreen` builds
`SettingsState` and `ModelSettingsPresses` (`SettingsPresses`) for `SettingsPage`, the settings
root, which holds the search typed into it; `AppearanceScreen`, `PlaybackScreen`,
`ProcessingScreen` and `OutputScreen` build `ModelAppearancePresses`, `ModelPlaybackPresses`,
`ModelProcessingPresses` and `ModelOutputPresses` for `AppearancePage` (an `Appearance`),
`PlaybackPage` and `ProcessingPage` (the `PlaybackPreferences`, none while they are read) and
`OutputPage` (an `OutputState`), and `OutputScreen` follows the device list while it is up.
The equaliser and its pages split alike: `EqualiserScreen` draws `EqualiserPage` (an
`EqualiserState` and `EqualiserPresses`), `HeadphoneCorrectionScreen` `HeadphoneCorrectionPage` (a
`CorrectionState`), `OutputCurvesScreen` `OutputCurvesPage` (an `OutputCurvesState`),
`ListeningTestScreen` `ListeningTestPage` (a `ListeningPageState`), `MeasurementScreen`
`MeasurementPage` (the view model's `MeasurementView`) and `RoomCorrectionScreen`
`RoomCorrectionPage` (a `RoomCorrectionPageState`), each plain page making no native call while it
composes.
The other pages Settings opens split alike, each with a presses interface: `FoldersScreen` draws
`FoldersPage` (a `FoldersState`), `LibraryToolsScreen` `LibraryToolsPage` (a `LibraryToolsState`),
`StatisticsScreen` `StatisticsPage` (a `StatisticsPageState`, which carries the zone, the locale and
the year in review, so a stage fixes all three), `SuggestionsScreen` `SuggestionsPage` (a
`SuggestionsState`), `WantedScreen` `WantedPage` (a `WantedState`, the download card a slot),
`StorageScreen` `StoragePage` (a `StoragePageState`), `MusicbrainzCopyScreen` `MusicbrainzCopyPage`
(a `MusicbrainzCopyPageState`), `ProvidersScreen` `ProvidersPage` (a `ProvidersState`),
`ProviderAccountScreen` `ProviderAccountPage` (a `ProviderAccountState`), `ServerScreen`
`ServerPage` (a `ServerPageState`, its rows pressed through `ServedPresses`, which `ServerActions`
implements), `ScrobblingScreen` `ScrobblingPage` (a `ScrobblingState`), `SpotifyScreen`
`SpotifyPage` (a `SpotifyState`) and `SyncScreen` `SyncPage` (a `SyncPageState`, which carries the
device-control wording, a native call, and takes a driven device's zones as a slot).
`SyncDeviceScreen` supplies a `SyncDeviceState` and `DrivenPresses` to `SyncDevicePage`,
whose zones share `DrivenDeviceContent` with the slot on `SyncPage`. The wired screens
own the lifecycle of the remote watch. `ServedArtistScreen` and `ServedAlbumScreen` give
`ServedArtistPage` and `ServedAlbumPage` their loaded state and `ServedPagePresses`.
`HomeScreen` builds `HomeState` and `ModelHomePresses` (`HomePresses`) for `HomePage`; the state
carries the greeting's hour, the glance's day and its time zone, so a stage fixes all three.
`SearchScreen` builds `SearchState` and `ModelSearchPresses` (`SearchPresses`) for `SearchPage`,
which draws the library answer through `LibraryResults` and takes slots for the selection bar, the
`DownloadCard` and the online page (`OnlineResults`). The wired online page collects
`OnlineResultsState`, including the services a link names, and supplies `OnlineResultsPresses`
and a download card to the plain overload. `Welcome` and `WelcomeWords` take their two
presses. `PartyScreen` builds `ModelPartyPresses` (`PartyPresses`) for `PartyPage`, which takes the
`ListeningParty` (none shows *Listen together*) and the host's invitation link as a slot.
`InvitationLinkContent` draws the link, QR code and buttons with copy and share supplied as
presses by `InvitationLink`. `Banners` builds `BannersState` (folder reading, sync activity,
whether the notice is drawn here and its message) and `BannersPresses` for `BannerStack`, and
`ResonateApp` lays the footer over its pages
through `AppShell`, which a stage draws as well. A plain screen still reads the UI holders
`LocalSheets` and `LocalNavigator`, which a stage provides, and two seams answer what would reach the catalog:
`LocalHeldCovers` (`HeldCovers`, a bitmap per song; none in the app, so `rememberCover` and
`rememberArtwork` read the catalog's art, and a served row draws no cover while covers are held) and
`LocalSchemeWork` (where a cover's seed and scheme
are worked out, `Dispatchers.Default` in the app, inline on a stage so the palette is settled before
the shot).

**The scenes are the state** (`lab.md`): the debug source set (`android/app/src/debug`, let past
the root `.gitignore`'s `debug`) holds `LabScene`, which reads `lab/<scene>.json` from the debug
assets (the build adds `src/test/resources` to them), `Staged`, which speaks the scene's language
and direction through a configuration context of its own and Compose's
`LocalProvidableLocaleList` (which dates and weekday letters are read from), holds its covers, works
schemes inline and draws under `ResonateTheme` with the mauve accent, light or dark,
`NowPlayingOnStage`, `MiniPlayerOnStage`, `HomeOnStage`, `SearchOnStage`, `LibraryOnStage`,
`AlbumsOnStage`, `ArtistsOnStage`, `PlaylistsOnStage`, `AlbumOnStage`, `ArtistOnStage`,
`PlaylistOnStage`, `SettingsOnStage`, `AppearanceOnStage`, `PlaybackOnStage`, `ProcessingOnStage`,
`OutputOnStage`, `EqualiserOnStage`, `HeadphoneCorrectionOnStage`, `OutputCurvesOnStage`,
`ListeningTestOnStage`, `ListeningRunOnStage`, `MeasurementOnStage`, `RoomCorrectionOnStage`,
`FoldersOnStage`, `LibraryToolsOnStage`, `StatisticsOnStage`, `SuggestionsOnStage`, `WantedOnStage`,
`StorageOnStage`, `MusicbrainzCopyOnStage`, `ProvidersOnStage`, `ProviderAccountOnStage`,
`ServerOnStage`, `ScrobblingOnStage`, `SpotifyOnStage`, `SyncOnStage`, `QueueOnStage`, `ZonesOnStage`, `SpeedOnStage`, `MarksOnStage`, `SignalPathOnStage`, `PartyOnStage`,
`PartyHostOnStage`, `BannersOnStage` (the shell on the Library's songs under its banners and
mini-player), `ScanAndSyncOnStage`, `FetchingOnStage`,
`FavouritesOnStage`, `MixOnStage`, `ExplorePlaylistOnStage`, `SyncDeviceOnStage`,
`ServedArtistOnStage`, `ServedAlbumOnStage`, `SongLyricsOnStage`, `OnlineResultsOnStage`,
`DetailsOnStage`, `AnalysisOnStage`, `VisualizerOnStage`,
`WelcomeOnStage`, `IdenticalSongsOnStage`, `OrganiseOnStage`, `WrappedOnStage` and
`Unpressed` (every press ignored). The analysis stage draws fixed levels, a generated
waveform envelope and spectrum, and a lossless verdict. The visualiser draws a fixed angle,
band heights and a triangle wave in place of its live tap. Welcome uses the staged appearance,
no granted folders or linked accounts, and reduced motion so it draws a settled step. The settings
stages draw the scene's
`PlaybackPreferences` and, since a JVM test has no `AudioManager` devices, made-up outputs of their
own and a fixed version, so a release changes no reference. The equaliser's stages draw what the
scene exported of the boundary (`LabScene.equaliser`, `measurementOffers`, `speakerLimits`,
`listeningTest`) and make up what only a phone or a listener holds: the kept outputs, the AutoEq
results (none while the scene is offline), a room response, a calibration file and a test's
standing. The other settings pages' stages draw what the scene exported
(`LabScene.statistics`, `suggestions`, `largest`, `wanted` and `syncControl`) and make up what only a
phone, a server or a listener holds: music folders, download accounts, a served catalog cut from the
scene's artists and albums, scrobbling and Spotify accounts, paired devices and a copy of
MusicBrainz. There the scene's online state also picks between two states of a page (folders or
none, a saved account or one being added, a copy held or arriving, a browsed server or a service
that shows nothing until searched). `SearchOnStage` draws a chosen library scope, and `OnlineSearchOnStage` gives it a
fixed `OnlineTop` for the inline section on the Top scope, using the same rows as the nested
`OnlineResults` page. `OnlineResultsOnStage` opens the nested songs result inside Search.
The Explore playlist uses the lab mix's songs as served offers with one already held.
The paired desktop shows the scene's queue and zones, and the served pages use the same
Subsonic catalog as the server stage. The song's lyrics page draws the same timed lines
as the lyrics pane, with the song title, timing and save controls. A sheet is staged as its content at full
size under a drag handle, never through a live `ModalBottomSheet`, so no animation decides a shot;
the zones stage lists the settings stages' USB output.
`DeviceActivityStages.kt` gives the party host a fixed example invitation and QR, a named guest
with hand-over under way, and a request made from one of the scene's songs. The augmented Home
stage draws a release without a fetched cover and with a fixed date, the reachable paired desktop
from the settings stage, and that desktop's handoff with four songs. The progress stages pass a
folder read alongside indeterminate sync, or three fetching songs at 60%, to `BannerStack`.
`ScenePreviews.kt` gives Android Studio light and dark previews. `LabSceneNames` lists all scenes,
`LyricsSceneNames` selects the two with lyrics for Now Playing
with the pane already open, `MiniPlayerSceneNames` selects the seven with a current queue track,
`CollectionPageSceneNames` selects the scenes with album, artist and playlist pages,
`SettingsSceneNames` the two the settings pages are drawn from, `SearchResultSceneNames` the two
for the Songs, Albums, Artists and inline online results previews, `PartySceneNames` the party's guest
and a scene with none, `BannerSceneNames` the two the banners are drawn over,
`WantedSceneNames` the settings scenes and `long-titles`, `SongPageSceneNames`
`playing-with-lyrics` and `hebrew-rtl`, `WrappedSceneNames` `long-titles` and
`hebrew-rtl`, and `DeviceActivitySceneNames` the scenes for the host, Home with releases and
devices, and progress.

**Roborazzi on Robolectric holds them** (`io.github.takahirom.roborazzi` 1.82, Robolectric 4.18,
SDK 36, `GraphicsMode.NATIVE`, a plain `Application`, `PHONE`: 360 by 760 dp at hdpi, so a shot is
540 by 1140 px for a full screen). Tests in `android/app/src/testDebug` read the debug sources
and draw in light and dark. `NowPlayingScenesTest` draws `empty`, `hebrew-rtl`, `long-titles` and
`playing-with-lyrics`; `LyricsScenesTest` shows the lyric pane in `hebrew-rtl` and
`playing-with-lyrics`; `MiniPlayerScenesTest` captures the capsule in every queued scene.
`HomeScenesTest`, `SearchScenesTest` and `LibraryScenesTest` draw `empty`, `hebrew-rtl`,
`long-titles` and `huge-library`; `AlbumsScenesTest` and `ArtistsScenesTest` draw `hebrew-rtl`,
`long-titles` and `huge-library`; `PlaylistsScenesTest` draws `hebrew-rtl` and `huge-library`.
`SearchScenesTest` shows the Top scope of the query the scene's export typed, and in `empty` the
page before a query is typed. Where a scene has songs, `HomeScenesTest` also scrolls to the artists
and to the listening glance for a reference of each, and `SearchScenesTest` to the artist results of
a scene with a query.
`SearchResultScenesTest` draws the Songs, Albums and Artists scopes in `long-titles` and
`hebrew-rtl`, and captures each scene's Top scope scrolled to its inline online results.
`OnlineResultsScenesTest` draws the nested songs result in those same scenes.
`ExplorePlaylistScenesTest`, `SyncDeviceScenesTest`, `ServedArtistScenesTest`,
`ServedAlbumScenesTest` and `SongLyricsScenesTest` draw `playing-with-lyrics` and `hebrew-rtl`.
`AlbumPageScenesTest`, `ArtistPageScenesTest` and `PlaylistPageScenesTest` each draw
`hebrew-rtl`, `long-titles` and `huge-library`. The artist test captures the header and album shelf,
then scrolls to the songs for a second reference. `SettingsScenesTest`, `AppearanceScenesTest`,
`PlaybackScenesTest`, `ProcessingScenesTest` and `OutputScenesTest` draw `hebrew-rtl` and
`offline`, each page at its top and again scrolled to its end (`-end` in the reference's name).
`EqualiserScenesTest`, `HeadphoneCorrectionScenesTest` and `RoomCorrectionScenesTest` do the same;
`OutputCurvesScenesTest`, `ListeningTestScenesTest`, `ListeningRunScenesTest` (a test under way)
and `MeasurementScenesTest` draw each page once. `FoldersScenesTest`, `WantedScenesTest`,
`MusicbrainzCopyScenesTest`, `ProviderAccountScenesTest`, `ServerScenesTest` and `SpotifyScenesTest`
draw each page once. `WantedScenesTest` also draws `long-titles` to hold the durations beside
ellipsized artist and album names.
`StorageScenesTest`, `StatisticsScenesTest` (its end being the library),
`ProvidersScenesTest` and `ScrobblingScenesTest` at the top and the end; `LibraryToolsScenesTest`
also at its library section (`library-tools-library`), `SyncScenesTest` also at what follows the
listener (`sync-follow`), and `SuggestionsScenesTest` scrolls to Explore only offline
(`suggestions-explore`), where the short list of a scene online fits one shot.
`FavouritesScenesTest`, `MixScenesTest`, `DetailsScenesTest`, `AnalysisScenesTest`,
`VisualizerScenesTest`, `WelcomeScenesTest`, `IdenticalSongsScenesTest` and
`OrganiseScenesTest` draw `playing-with-lyrics` and `hebrew-rtl`. Details also captures the
tags, Analysis its levels, Welcome the Look step, and Organise the proposed moves. Identical
Songs shows the empty result because these scenes carry no identical files. `WrappedScenesTest`
draws the first two slides from `long-titles` and `hebrew-rtl`.
The Hebrew Organise shots hold the layout template and mixed-script destinations, and
`OrganiseSentencesTest` holds the isolated source path inside its Hebrew sentence.
`QueueScenesTest` draws `empty`, `playing-with-lyrics`, `hebrew-rtl` and `long-titles`;
`ZonesScenesTest` the last three; `SpeedScenesTest` `playing-with-lyrics` and `hebrew-rtl`;
`MarksScenesTest` those two with `empty`, `offline` and `long-titles`; `SignalPathScenesTest` those
two with `empty`. `PartyScenesTest` draws `party-guest`, at its top and its end (`party-end`), and
`empty`, where no party is on. `BannersScenesTest` draws `errors`, whose failure stands on the
notice, and `offline`, where no banner stands since the app raises none for being offline.
`DeviceActivityScenesTest` draws `playing-with-lyrics` and `hebrew-rtl` in light and dark.
Its references show the party invitation, then the guest controls, hand-over and request actions.
Home is scrolled to its new releases and to its devices and handoff, holding the alignment of the
Latin device names with their Hebrew subtitles. The footer shows each of the
two staged progress states, with the indeterminate indicators captured at a fixed Compose frame.
The tests compare against the references in
`android/app/src/testDebug/screenshots/<screen>-<scene>-<light|dark>.png`
(beside the tests, one folder so a failure's `_compare.png` never collides). `android/gradle.properties` sets
`roborazzi.test.verify=true`, so `:app:testDebugUnitTest` compares every shot and fails on a
difference or a missing reference, writing nothing under `src`; a failure leaves the reference, the
diff and the new shot side by side in `android/app/build/outputs/roborazzi/*_compare.png`. The
comparison is Roborazzi's default: no pixel may move further than its distance of 0.007 and no
share of pixels may change, which has held across runs and a clean build on Linux. To record after a
deliberate change, run `android/gradlew -p android :app:testDebugUnitTest --tests
'org.resonate.android.lab.*' -Proborazzi.test.record=true -Proborazzi.test.verify=false`, look at
the shots and commit them with the change. Robolectric's test JVM is capped at 2 GB
(`testOptions.unitTests`).

## Lab scenes

- **A debug build opens a lab scene from an intent extra** (`lab.md`'s *The phones*):
  `adb shell am start -n org.resonate.android/.MainActivity --es lab <scene>` (`LabLaunch.EXTRA`).
  `Staging` (`Staging.kt`, `StageRequest`, `StagedPlayer`) is the seam in `main`, filled by
  `LabStage` (`android/app/src/debug/java/org/resonate/android/lab/`) through `labStaging` in
  `src/debug` and a no-op in `src/release`, so release carries none of the lab code or extra
  handling.
- **Switching scenes needs no reinstall.** `MainActivity` hands launch (`onCreate`, when
  `savedInstanceState` is null, before `startService` and `setContent`) and `onNewIntent` intents
  to `ResonateApplication.stageFrom`: an intent carrying the extra hides the welcome tour without
  marking `welcomed` (`Welcoming.hide`) and calls `LibraryRepository.stage`, which restarts a
  running player after `clearForStage` (evicting artwork and theme caches, resetting `HomeFeed.clear`
  and `LibraryFeatures.resetForStage`) and opens `MobilePlayer.staged` over a fresh
  `cacheDir/lab/<scene>` (`LabLaunch.freshFolder`). `LabStage.Present` wraps `ResonateApp` in the
  scene's `language` and layout direction while staged.
- **What cannot be staged opens the ordinary library and logs why** under `ResonateLab`: a blank or
  non-string extra (`LabLaunch.Unnamed`), a native library built without scenes
  (`LabLaunch.NoScenesBuilt`), an unknown scene name listing the offered ones (`LabLaunch.Unknown`)
  or a staging failure (`LabLaunchTest`, `LabStageTest`).
- **A staged library reaches nothing of the listener's**: `LibraryFeatures.initializeStaged` sets
  `online` from `LabScene.online` and reads `Together.readParty` while leaving the native online
  client off, accounts unread, and sync, scrobbling, enrichment, downloads, renderers, scans,
  `forgetMissing`, `carryOnInBackground`, `saveNow` and `WrappedReminder` off. The app's own look
  and playback preferences stay the device's.

## Together

`Together.kt`, `PartyService.kt`, `InvitationLinks.kt`, `ui/together/` and `ui/wrapped/` hold shared playlists,
parties and the deck. `party_shown` is polled off the main thread, since a press on the boundary may wait
on it. `PartyService` keeps a party in the foreground whatever playback does; dismissing the task leaves
it, since a guest would otherwise go on playing unseen. `resonate://shared`, `resonate://party` and App Links
for `https://resonate.tecnio.dev/s/` and `/p/` all reach `accept_invitation`; the links verify against
`[web] android_certificates` on the server, which names the release key, so a debug build shows them
unverified. The QR is `com.google.zxing:core` (pure Java), since pairing draws none. The typed name is
`shared-name`. A guest hearing the host's copy of a song, or another guest's, is told whose
under the song (`IN_STEP_STREAMED`, `IN_STEP_STREAMED_FROM_A_GUEST` with `ListeningParty.streamedBy`,
`TogetherWords.following`; `party.md`). **What stops a list being shared is a `SharingBlock`** (`TogetherWords.sharingBlock`: sync off, this network only, online off), and the sheet's button goes where its sentence points: *Open Devices* for the first two, *Open Settings* for online off, whose switch is on Settings' root (`TogetherWordsTest`). **The sheet knows a list is shared from the catalog, not the service**: with sync stopped `shared_playlists()` is empty, so `SharingSheet` takes `MusicPlaylist.shared` (`sharedHere`) and reads *This playlist is shared* beside the same block and button rather than offering to share it anew, and the playlist's overline says *Shared*; its menu offers no *Delete* either way (`TogetherWords.inShare`), since a list in a share is left from the sheet, never deleted from under it. **A Resonate invitation typed or pasted into Search is not searched for** (`invitationIn`, `isOnlineLink`, `SearchLogicTest`): `isLink` holds it, no online link view is rooted for it (`OnlineTrailTest`), and the results show a *Join* card that calls `Together.arrive`, as *Paste a link* does. The card is drawn through a graphics layer to a PNG for the system's sheet
(`shared-playlists.md`, `party.md`).

## Wrapped

`WrappedDeck` gives each slide the available space between the toolbar and the page controls.
The opening summary and other slides without rows or charts centre their content with a five-bar
mark. Rankings and charts start at the top of the same surface, and all slides scroll vertically
when their content needs more room. The toolbar holds the year picker, copy and share. The bottom
controls show the current page and progress alongside Previous and Next.

**December recalls the year once, as a snackbar opening the deck** (`WrappedReminded`, hosted by
`ResonateApp` beside the other offers). Past `REMINDED_AFTER_MS` (5 s) `WrappedReminder` asks
`year_to_remind_of` with the year kept under `WRAPPED_REMINDED` (`wrapped-reminded`, in
`library-features`); with a year it waits, a second at a time, for a quiet moment
(`WrappedReminders.quiet`: the activity resumed, no status notice and no snackbar standing) with no
deck in front (`WrappedReminders.step`; `WrappedDeck` reports the year it shows wherever it was opened).
Then it keeps the year and shows *Your 2026 in Resonate Wrapped is ready* with *Open Wrapped*, which
reads the year and opens the deck over whatever screen stands; where a deck already shows that year the
year is kept and nothing told. A year kept is never told again, whether taken, dismissed or let go
(`WrappedRemindersTest`; the decision is the boundary's, `mobile.md`). Seen on the emulator: the
snackbar over Home and over the output page, *Open Wrapped* opening the deck over each and closing back
to it (`run-android` has how to stage December's offer).

## Accessibility

- **Shared settings choices use compact radio rows** (`ChoiceDialog`). Each option has a 48 dp
  minimum touch target and grows to fit its label and description. The list scrolls when the
  options are taller than the available dialog space.
- **One set of helpers, in `ui/components/Accessibility.kt`.** `rememberCalm()` re-reads on resume and on
  touch-exploration changes (animator scale zero or a reader exploring means calm); `rememberTitleMaxLines()`
  gives titles two or three lines above font scale 1.3 (Now Playing's action row wraps to two columns
  there); `recommendedTimeoutMs` runs a notice's time through `AccessibilityManager`; `outlinedTrackColors()`
  and `bannerTrackOf` draw inactive tracks at 3:1.
- **A gesture always has a switch-access equivalent.** `Modifier.reorderActions` (`Reorder.kt`) gives the
  queue and playlist rows Remove, Move up and Move down; the drag handle is a button named *Reorder
  <title>*. The scrubber and volume take `stateText` from `CommitSlider` (*1:23 of 4:56*, *40 percent*) and
  the scrubber ten second skips; `PlayerKeys.kt` binds Space, media play-pause and the arrows on Now Playing.
- **Now Playing hides what is under it.** While open it has a pane title, the screens behind are hidden from
  accessibility, and the snackbar host is drawn above it. Pages carry a pane title and a heading.
- **Contrast follows the system.** `schemeOf` and `ArtworkTheme` take `UiModeManager.contrast` joined
  with the stored *High contrast* switch (the higher wins); Now Playing drops its cover wash at high contrast.
  Lyrics' quiet ink is `QUIET_ALPHA` 0.85 with the active line bold, held by the contrast test.
- **Held by** `ThemeContrastTest` (JVM: every accent in light, dark and pitch black, standard and high contrast;
  text pairs 4.5:1, non-text pairs 3:1, quiet lyric ink 3:1 on four grounds, body text 7:1 at high contrast; a cover's page ground 4.5:1) and
  `A11ySweepTest` (instrumented: the Compose accessibility checks over the root tabs and settings, a
  `fontScale = 2` pass for clipped text, which waits for the activity's configuration to report the scale before it reads a screen (`settings put` returns before the change is delivered, and a screen read mid-change is read at two scales), and a pass for unnamed clickables; the sweep needs an emulator). **Clipped is a line wider than its box or lines cut off with no ellipsis** (`isClipped`, `ClippedTextTest`): `didOverflowWidth` weighs the box against the paragraph's layout width, so it reads every label narrower than its container as overflowing.

Share lookup failures appear as a notice; coroutine cancellation still propagates.

Artwork lookup without a recognition key never repairs missing audio measurements. Band measurements
are decoded only by an opted-in recognition pass or an explicit analysis or equaliser fit, so opening
the app to fetch covers does not spend battery decoding a previously studied library. Metadata progress
counts an item when it starts, including a slow first album, rather than leaving the row at zero
until every request for that album has completed.

A metadata pass that fails cancels its picture, lyric and study workers before joining them,
keeping the original failure and its resumable mark. A network failure must not leave the pass
shown as running while an otherwise unrelated library decode continues. Cleanup only supplies
its own cancellation when the caller has not already stopped the pass; a listener's Stop removes
the mark, while shutdown preserves it. Overriding that choice made every explicit Stop resume.

### Explore in Suggestions

Suggestions places generated Explore playlist cards right under the first shelf, opening
`ExplorePlaylistScreen` with Play, Shuffle, *Download all* (over the songs that may be downloaded, absent where none may) and Refresh controls. Local mix
screens offer an Include suggestions toggle (`ExploreMixToggle`) that weaves streamed rows
inline (`ExploreWovenRow`) and plays blended queues via `playMixed`. `QueueSheet` and
`NowPlaying` show `ExploreDownloadButton` on remembered streamed suggestions that may be
downloaded, and `QueueSheet` offers `MixIntoQueueButton` while a service plays. The Online settings
switch persists the choice and defaults to on; *Suggestions picked by* beneath it
(`Setting.SUGGESTED_BY`, `LibraryFeatures.suggestBy`) chooses Resonate, TIDAL or YouTube Music, kept
as `suggestion-algorithm` (`StoredChoices.suggestedBy`, anything else read as Resonate) and told to
`configure_suggestion_algorithm`, and what is drawn of Explore reads again when it moves.
