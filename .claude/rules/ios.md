---
paths:
  - "ios/**"
  - "crates/resonate-mobile/src/output/remote_io.rs"
  - "crates/resonate-mobile/src/output/remote_io_state.rs"
  - "crates/resonate-mobile/src/output/remote_io_stream.rs"
  - "crates/resonate-apple/src/unit.rs"
  - "crates/resonate-apple/src/toolbox.rs"
  - "crates/resonate-apple/src/render.rs"
  - "crates/resonate-apple/src/buffers.rs"
  - "crates/resonate-coreaudio/src/fill.rs"
  - "crates/resonate-coreaudio/src/drain.rs"
---

# iOS

The iOS front end is SwiftUI, a SwiftPM package under `ios/` built, signed and installed from Linux
with xtool (`xtool.yml`: bundle `org.resonate.ios`, `Resonate/Info.plist`, `Resonate/Icon.png`,
`Resonate/Resonate.entitlements`). **It is an iPhone and iPad app that turns every way**, the iPhone Duo's
fold included (*Orientation and iPad*): `Info.plist` declares `UIDeviceFamily` 1 and 2, the iPhone's
orientations upright and both sides (not upside down, as no iPhone since the X turns that way) and
`UISupportedInterfaceOrientations~ipad` all four, with no `UIRequiresFullScreen`, so an iPad
offers Split View, Slide Over and Stage Manager (`ios/test_orientation.py` holds the three). iOS 26 is the minimum, so the app draws with Liquid Glass and
needs no older-platform branch. The host needs Swift 6.4, xtool (1.22.2 or later, installed on PATH or the AppImage; older builds miss Xcode 27's SDK),
`zip` for `--ipa`, `rsvg-convert` (librsvg) for the accent icons, the `darwin` Swift SDK
`xtool setup` (or `xtool sdk install <xip>`) builds from Xcode's `.xip`, **Xcode 27.3 or later**
(`ReservedRegion` and the Duo's inner screen drawn edge to edge are 27.1's and `ToolIntent` is 27.3's; an older SDK fails the build), the `aarch64-apple-ios` Rust target, clang and `llvm-ar`.
None of this is in CI: the SDK cannot be fetched without the listener's Apple ID.

## Words

The app and widget read their words from `Resonate/en.lproj`, `Resonate/fr.lproj` and `Resonate/he.lproj` (`language.md`): `Localizable.strings`
keyed by dotted names (`area.thing`), `Localizable.stringsdict` for a count (`NSStringPluralRuleType`,
`one` and `other`, and Hebrew's `two` for the dual; a Hebrew `one` or `two` may spell the figure in words and drop `%lld`;
a sentence holding a count is one key, its count a variable of the format),
`InfoPlist.strings` for the name and the permission prompts. They are plain text, so no
string-catalog compiler is needed on Linux; `xtool.yml`'s `resources` copies every folder to each
bundle root, `Package.swift` sets `defaultLocalization: "en"` and `Info.plist` names `en` as
`CFBundleDevelopmentRegion` and lists every language in `CFBundleLocalizations`. A view names a key as the first argument
of a SwiftUI initialiser taking a `LocalizedStringKey` (`Text("queue.clear")`, `Button`, `Label`,
`Section`, `.navigationTitle`, an alert's title); everywhere else, and wherever there are
arguments or a choice between keys, the words are `said(key, arguments...)` (`ResonateLogic`'s
`Said.swift`). On iOS it reads `Bundle.main` and formats with `Locale.current`, so a stringsdict
plural applies; on the Linux host it reads `Resonate/en.lproj` from the source tree
(`HostWording`, which chooses `one` or `other` itself, since corelibs Foundation's bundle reads no
strings table and has no `String(localized:bundle:)`), so the host tests assert the same English
with nothing to fill in. A word is said when shown, never kept in a `static let`
(`Wording` keeps each key's looked-up format for the process, which a change of language ends); a figure whose
precision matters is formatted before it is passed (`%@`), so no locale moves its decimal point.
App Intents' titles, descriptions, parameters and phrases stay literal for `intents.py`
(`words.py` passes over their declarations); their dialogs are said. `Library` tells the boundary
`Locale.preferredLanguages` (`speak_languages`) on the transport's lane just before the player
opens; iOS ends an app whose language changes, so the next open tells it again.
`test_strings.py` (`words.py`) refuses a prose literal outside `PROPER` (proper names) and
`NOT_WORDS` (the backdrop shader's source), a key named where it is said that the strings do not
hold, a key named anywhere else (it would show raw), a key nothing names, a count that is not a
plural of `one` and `other`, and a prompt `InfoPlist.strings` says otherwise than `Info.plist`.

## Home Screen widgets

The small Playback Shortcuts widget opens Now Playing. The medium widget also opens Search
and shuffles the local library through the same catalog read and playback queue as Siri. A
shuffle opens Now Playing when it finds songs and shows the empty-library message otherwise.
`WidgetLink` shares the routes between the app and the extension. The root view handles the
widget host before handing other URLs to the existing invitation, pairing and document flow.

The widget uses one static timeline entry and opens the app on tap. It reads the localized strings
copied into its own bundle. `build-native.py` writes its Info.plist from the app's version, build
and device family, so a release sets those once. xtool keeps Foundation's extension launcher
and the widget target roots Swift's `_main` with `-u` so xtool 1.24 retains the widget body.
Launching through Swift's entry point directly can trap during extension startup. The clean
build check uses LLVM's nm on Linux to verify both symbols. [xtool's linker fix](https://github.com/xtool-org/xtool/pull/393)

## Releasing for sideloading

`python3 ios/release.py vX.Y.Z` (`release.md`) builds the native library, the app and its App
Intents metadata in release, packs `resonate-<version>-ios.ipa` and writes the AltStore source with
`ios/altstore.py` (a module with no command line; `ios/test_altstore.py` holds it on the host). It
refuses a tag that is not the manifest's version or `Info.plist`'s `CFBundleShortVersionString`, a
tree with changes, a tag not on the commit checked out, a commit on no branch of the remote, a tag
already pushed and a release already published. The IPA keeps xtool's ad-hoc signature: the
entitlements are all in the unrestricted `com.apple.security.` namespace (*Hardening*), so a free
Apple ID's profile signs it, with the 7-day expiry and three-app limit of free signing, which
SideStore and AltStore refresh on their own. The source's `appPermissions` must name every
entitlement and usage description the IPA carries, since AltStore refuses an app whose permissions
the source did not declare.

## The native library

`ios/build-native.py [--profile debug|release] [--lab]` builds `resonate-mobile` as a staticlib for
`aarch64-apple-ios` into `ios/.cargo-target` (with the lab's scenes under `--lab`, *Lab scenes*) (`CARGO_ENCODED_RUSTFLAGS` replaces the
configured flags, so no `target-cpu=native`; `IPHONEOS_DEPLOYMENT_TARGET` 26.0; C dependencies
compiled by clang against the SDK's `iPhoneOS.sdk`), with clang as the target's linker driving
`ld64.lld` against the same SDK (`linked_by_lld_against`): a dependency whose library is also a
`cdylib` (`mibz2`, under `resonate-musicbrainz`) is linked for iOS even beside a staticlib, and the
host's `cc` refuses Apple's `-target`, so `lld` is a requirement like clang. It generates the Swift bindings with `resonate-bindgen` built in release in the same
target directory (whatever `--profile` the library takes), and lays out `ios/Generated/`: `ResonateNativeFFI` (the
header and a module map that links `resonate_mobile`), `ResonateNative` (the bindings) and `lib/`.
It also reads the Resonate palette's seven accents out of `resonate-ui`'s `theme.rs` (the `RESONATE`
flavour) and `launcher.rs`'s `LIFTED_TOWARD_WHITE`, writes them as `ResonateAccent.every`, with the flavour's own as `native` and its lifted stop as `nativeLifted`
(`Generated/ResonateNative/Accents.swift`), and draws `packaging/resonate.svg` recoloured as the
desktop's launcher does (light stop the accent lifted toward white, deep stop the accent) with the ground full-bleed and the baked-in ring left out (`icons.full_bleed`: the system's own mask rounds the corners, and a drawn ring showed as a second outline in the Clear and Tinted looks; the mark stays bright on a near-black ground so the greyscale the system tints keeps its contrast), and `Resonate/Icon.png`, the primary, from the same drawing in the packaged colours, into
`Generated/icons/Icon<Accent>{,@2x,@3x}.png` (1024, 120, 180 px) with `rsvg-convert`; `xtool.yml`'s
`resources` copies them to the bundle root and `Info.plist`'s `CFBundleIcons` names each as an
alternate icon beside the primary `Icon`. The drawing is `ios/icons.py`, which `build-native.py`
imports: it refuses a source (a missing accent or `LIFTED_TOWARD_WHITE`, a gradient stop that
`resonate.svg` holds other than once) by name instead of drawing an uncoloured icon, and after
drawing checks the twenty-one PNGs against `xtool.yml`'s resources and `Info.plist`'s primary and
alternate icons (`python3 -m unittest discover -s ios` holds both on the host). `Package.swift` takes those as a system-library target and a Swift target and links the archive
from `Generated/lib` with AudioToolbox, CoreAudio, Security and SystemConfiguration. Everything under
`ios/Generated`, `ios/.cargo-target` and `ios/.build` is generated, never checked in or edited.

## Lab scenes

- **A debug build opens one of the lab's scenes from a launch argument** (`lab.md`'s *The
  phones*): `-lab <scene>`, the scene spelled as `SceneName` spells it (`hebrew-rtl`). `ResonateApp`'s
  init reads it once (`LabStage.launched`) into `ResonateLogic`'s `LabLaunch`: the first `-lab` after
  the executable, the name after it, matched against `lab_scenes()`, which is asked only when the
  argument is there (`LabLaunchTests`). `Library.open` then opens the player through
  `MobilePlayer.staged(scene:folder:)` in place of `MobilePlayer(folder:documents:)`, over
  `tmp/lab/<scene>` in the app's own temporary directory, emptied each launch
  (`LabLaunch.freshFolder`), so two launches of a scene start alike. **An argument, not an
  environment variable**: `xtool launch` passes arguments and no environment, and only after `--`,
  since its own parser refuses `-lab` as an unknown option.
- **Arguments beside the scene open a page and dress it** (`LabLook`, `LabPage`, held by
  `LabLookTests`): `-page NAME` (`LabPage.names`: a tab, a Library shelf, `album`, `artist` and
  `song-details` of the song playing, the first `playlist` or `mix`, `player`, `lyrics`, `queue`,
  `welcome` and most settings pages), `-scheme light|dark`, `-text small|large|xxxl|ax1|ax2|ax3|ax5`, `-accent NAME`,
  `-search TEXT` and `-scroll POINTS`, which moves the tallest scroll view in front, no further than its content ends, and for the Library `-searching` (its field opened, focused where no text is given), `-selecting` (the first songs chosen) and `-filtered` (unheard songs only); `-hearted` favours twelve songs of the staged library. `LabOpener`,
  behind `RootView`, acts on them once the catalog is read, through the window's own traits, so no
  setting of the phone's is written; a staged launch neither restores nor keeps the navigation and
  never changes the app's icon (`LabStage.staging`). A language is the system's own
  `-AppleLanguages "(he)"`. A name nobody knows is passed over, and nothing here is read without a
  scene.
- **A release never takes it.** The read is compiled only under `DEBUG` (a release's `LabStage.launched` is
  `ordinary` and its `LabStage.look` `plain` whatever it is passed), and `build-native.py --lab` and `install.py --lab` refuse a
  release (`LabInRelease`, `ios/test_building.py`), so the scenes never ship; the boundary is the same
  either way.
- **What it cannot stage opens the ordinary library and logs why** under `org.resonate.ios`'s `lab`
  category (`idevicesyslog | grep -i lab`): `-lab` with no name after it (`unnamed`), a native library
  built without the scenes (`noScenesBuilt`, the host's own, which the tests read), a name no scene has
  (`unknown`, the scenes there are listed) or a scene the boundary failed to stage. Nothing is said
  to the listener, since only whoever built the lab passes the argument.
- **A staged library reaches nothing of the listener's** (`Library.staged`): no folder is scanned
  or watched (`scan`, `rescanUnasked` and `forgetMissing` pass, and the documents watch is not
  started), the renderers and the catalog's share on the network are not restored, and
  `Features.initialize` shows the scene's online state (`LabScene.online`) and nothing more: the staged
  player's online client stays off, no account is read and none of the background work (sync,
  scrobbling, downloads, enrichment, the room correction) begins. The welcome tour is not owed on a
  lab launch (`Welcoming(staging:)`). The app's own settings (the look, the stored playback
  preferences) stay the phone's, so a picture of a scene carries them.
- **Building and capturing** (the `run-ios` skill): `python3 ios/install.py --lab hebrew-rtl` builds a
  debug app over a `--lab` library, installs it and launches the scene; another scene needs no
  reinstall, only `xtool launch org.resonate.ios -- -lab offline`. `idevicescreenshot`
  (libimobiledevice) writes the screen to a PNG, once the developer disk image is mounted.
- **Scenes have been opened and captured on an iPhone** through `pymobiledevice3` (the `run-ios`
  skill); whether `xtool launch` ends a copy already running has not been seen.

## App Intents metadata

iOS finds an app's intents and App Shortcuts through `Metadata.appintents` in the bundle, which Xcode
writes with `appintentsmetadataprocessor`, an arm64 Mach-O that cannot run on the Linux host; xtool
has no such step. So the `Resonate` target is compiled with `-emit-const-values` and
`-const-gather-protocols-file Resonate/AppIntentsProtocols.json` (an absolute path, since the
compiler resolves it from its own working directory; both flags, since the first alone gathers
nothing), which leaves a `.swiftconstvalues` per source under
`.build/out/Intermediates.noindex/Resonate.build/<Config>-iphoneos/Resonate-t.build/` in debug and
one for the whole module in release (`Resonate-primary.swiftconstvalues`, read in place of the
per-source files, since a whole-module build writes no other), and
`ios/app-intents.py [-c debug|release] [--ipa]` writes `xtool/Resonate.app/Metadata.appintents`
(`extract.actionsdata`, `version.json` naming tools version 27C47, Xcode 27.3's build, as its processor's `--xcode-version` would) from them after
`xtool dev build`, and with `--ipa` packs `xtool/Resonate.ipa`. `xtool dev run` and
`xtool dev build --ipa` rebuild the bundle without it, so the app is installed with
`xtool install xtool/Resonate.app`. `ios/install.py [-c debug|release] [--udid] [--lab SCENE]` is that whole run
in one (with `--lab`, a debug build with the lab's scenes, launched on the scene: *Lab scenes*): it takes the xtool `--xtool` names, else the one on PATH where its `--version` answers as xtool (a package built from git; one that
does not start is passed over, saying so), else fetches the latest AppImage from the GitHub release (refused unless it matches the
release's sha256 digest; kept in `$XDG_CACHE_HOME/resonate` and fetched again only when the digest
moves; asked as `resonate`), checks xtool's sign-in and the `darwin` SDK, then builds the
native library, the app and the metadata in the configuration asked (release by default) and
installs. The generator writes what Apple's processor writes for the
same input, field for field, for what Resonate uses alone: `AppIntent`s with literal titles and
descriptions and `String` parameters (a literal `description` written as the parameter's
`parameterDescription`, the key Xcode's `LinkMetadataDT` encodes an action parameter's
description under; `requestValueDialog` leaves no trace), a `perform()` returning
a result with or without a dialog, `AudioPlaybackIntent` as the system protocol
`com.apple.link.systemProtocol.AudioStarting` and `ToolIntent` as
`com.apple.link.systemProtocol.ToolIntent` (the identifiers `LinkMetadataDT` pairs with them; Xcode
27.3's processor counts an app's tools by that identifier in each action's `systemProtocolMetadata`,
and `ToolIntent` has no protocol metadata of its own, so it is written `{"empty": {}}` as
`AudioStarting` is), and one `AppShortcutsProvider` whose phrases interpolate only `.applicationName`. Anything else
(an entity, an enum, a query, a parameter summary, a phrase with a parameter) stops it, since iOS
ignores metadata it cannot match to the binary; a new construct is added only against Apple's
output for it. Without Xcode's second step (`nlu.appintents`) Siri matches the phrases as written,
not paraphrases.

The generator is `ios/intents.py` (a module with no command line, as `building.py` and `icons.py`
are); `app-intents.py` only finds the const values, calls it and packs. `ios/test_intents.py` holds
it on the host against `ios/fixtures/Siri.swiftconstvalues.json`, the compiler's output for
`Siri.swift` with the checkout's path taken out, and `Siri.extract.json`, what the generator makes
of it: the first changing without the second is a generator that moved, the reverse a fixture to
renew (copy a debug build's `Siri-t` const values, strip the absolute path from every `file`, and
write the second with `intents.metadata`). It proves the generator's shape and its refusals, not
Apple's agreement: no output of Apple's processor for an `AudioPlaybackIntent` or a `ToolIntent`
is held.

## Hardening

The entitlements opt into Enhanced Security: `hardened-process`, `enhanced-security-version-string`
2 (guard objects), `checked-allocations` (Memory Integrity Enforcement: hardware memory tagging on
A19 and later, no effect before) enforced rather than soft, and `dyld-ro`. They sit in the
unrestricted `com.apple.security.` namespace, so no provisioning-profile capability is needed.
Pointer authentication is not adopted: it needs an `arm64e` slice, and the Rust library builds for
`aarch64-apple-ios` on stable.

## Privacy manifest and export

`Resonate/PrivacyInfo.xcprivacy` is copied to the bundle root by `xtool.yml`'s `resources`. It
declares no tracking, no tracking domains and no collected data: nothing leaves the phone for
Resonate's own keeping (the sync server holds only sealed records, `sync.md`), and every other
request (lookups, recognition, scrobbling, providers) serves the listener's ask or the listener's
own account. Its required-reason APIs are what the app and the Rust library call:
`UserDefaults` (CA92.1, the app's own suites) and file timestamps (`contentModificationDate` in a
scan, `stat`/`fstat` in the library: C617.1 for the app's container, 3B52.1 for the folders the
listener granted). Nothing reads boot time or disk space; a new call into one of Apple's
required-reason categories adds its reason here. `ITSAppUsesNonExemptEncryption` is true, since
sync seals its records and talks QUIC (TLS) of its own.

## Shape of the app

- **`Library`** (`@MainActor @Observable`) owns the one `MobilePlayer`. Transport, favourite and
  preference actions enter one ordered queue (`Work.inOrder`, an `AsyncStream` consumed in order);
  long native calls (analysis, search, downloads, sync) run on `Work.aside`, never the main actor.
  **Nothing slow shares the transport's lane**: a pause (the headphones leaving included) waits
  behind only the tick and other transport and queue edits. Playlist edits and `documents_moved`
  run on their own ordered lane (`Work.inLibrary`), `sync_start`, `sync_network` and
  `sync_continue_from` on another (`Work.inSync`, since `sync_start` joins the sync thread), what may
  wait on a network renderer's answer on a third (`Work.enqueueInRendering`, `Library.reachRenderers`:
  the saved renderer and receiver addresses added again once the player is open, *Find renderers*, an
  address added or removed; adding an address to a network already reaching fetches the renderer's
  description under 3 s timeouts, which on the transport's lane held the first snapshot of a launch
  away from the renderer and every tap queued behind an address typed in the zones sheet), and
  the queue read, which costs a record per row, is `Work.aside`, as is applying the room
  correction (decoding up to 64 MiB; choosing, applying, forgetting and restoring one response run
  one after another in a chain of their own, `RoomCorrectionState.queue`). **No `AVAudioSession` call runs on the main actor**: each is
  a call into the audio server that can take tens of milliseconds. Activation runs on the transport's
  lane inside the action that plays, just before its `play()` (`SessionActivation.held(for:)`), or is
  queued straight onto it (`Work.enqueueInOrder`) for the poll's ask and an owed resume, as are the category (at launch, after a media-services reset and for Listen, whose begin awaits it)
  and the activation Listen's end gives up,
  and the preferred rate, the route, rate and latency readings and the volume are read on their own
  serial lane (`Work.inSession`); the main actor only applies the answer.
  The catalog is read in a task of its own beside the poll, so the restored mini player and the lock
  screen's info and commands never wait on a large library.
  The poll reads the snapshot every 250 ms while the scene is in the foreground and
  playing (or loading, or for 2 s after a command: `nudgePoll` wakes it at once),
  100 ms in the last 1.5 s of a playing song in the foreground (so an automatic change is seen, and its rate asked, at once), 1 s paused in the foreground and, in the background, 2 s only while something needs watching (`Polling.needsWatching`: a zone sounds, the engine is waiting for a device, or `Features.pollHeld`: a transfer is moving; a command another device sends raises no engine event, so the boundary tells `moved()` once it is carried out (`mobile.md`) and that wake, not a held poll, is what activates the session for a sound begun from elsewhere). **A background with nothing to watch rests**: `Polling.interval` answers nil and the loop sleeps `Polling.untilWoken` until a wake cuts the nap. What wakes it: the engine's own events (`PlayerWake`, a `PlayerWatch` registered when the player opens, `wakePoll`; a wake that lands while a snapshot is in flight is owed, `wakeOwed`, so the next sleep is skipped), every command (`nudgePoll`: the lock screen's, Control Centre's and Siri's, an interruption's end resuming, a handoff), every action the lane serves while the scene is out of the foreground (`serveActions`, so a steer or edit answered after the busy 2 s is read, not left steered), the scene coming forward, `transferring` changing and `syncConfig` changing. A song that changes by itself is seen at once with the app asleep, and listening is counted in the boundary (`mobile.md`), not by the poll. **A background where a zone plays keeps one clock, the boundary's**: the boundary's watch already wakes every 2 s while a zone plays to count listening, so `Features.foreground` tells it `tellWhilePlaying` (`tell_while_playing`, on leaving the foreground and off on coming back, and from `applicationState` at launch), and the watch then wakes the poll at that pace and once as the zone stops (`mobile.md`); the poll's own sleep there is `Polling.besideTheWatch` (10 s), a safety net only (`Polling.toldByTheWatch`: a zone shown or heard elsewhere is `.playing`, nothing holds the poll and no device is awaited; a zone only loading, a transfer or a wait for a device keeps the 2 s of its own). Two timers 2 s apart each woke the phone before; the lock screen, the session's release after a sleep timer or the queue's end and the save are read at the same 2 s, or sooner. **The background reads what the lock screen and the commands need, not what only the screen draws**: each background tick still publishes the snapshot (`snapshot`, the song, the transport, a failure or wait), the lock screen (`nowPlaying.update`) and `Features.tick`, but writes the clock's observed fields not at all (`PlayClock.follow(_:drawn:)` keeps the reading in `PlayClock.live`, unobserved, which `previous()`, `withLiveClock` and `NowPlaying.rewrite` read), reads no zones (`listZones`) and reads the queue only where its `zone` or `queue_revision` moved (a counted listen moves `catalog_revision`, which would otherwise read a whole queue after each song; `QueueListed.isDue(..., drawn:)`), since the lock screen's row count and a skip's neighbour read the queue. Coming forward draws the clock from its live reading and owes the zones a read (`Library.drawnAgain`) before nudging the poll, whose first tick reads the rest. An analysis followed (`Polling.analysisFollowedEvery`) and the sync poll are tasks of their own and neither needs this poll.
  The poll saves only when the snapshot moved since the last save (`SaveOwed`) — every 5 s in the
  foreground and every 30 s in the background — on a lane of its own (`Work.inSaving`), so a queue rewrite
  never sits between a tap and the transport (the save on leaving the foreground stays on the
  transport's lane without nudging or waking the poll, after the edits queued before it; and once more before the poll rests, if the snapshot moved since the last save, so a pause made in the background is kept though no timer is left to save it); the snapshot is published (the clock, the lock screen,
  `Features.tick`) before the queue is read, and the queue is read in a task of its own
  (`listQueue`, one in flight), so a whole-library queue read never holds up the song a tap
  started. The queue is read
  only when the snapshot's `zone` or `queue_revision` moved since the queue last shown (`QueueListed`), or
  its `catalog_revision` moved and 3 s have passed since the last read (`catalogRereadAfter`), since
  every enrichment step, scan upsert, favourite and landing moves the catalog and a whole-library
  queue read four times a second kept the CPU busy and the main thread comparing thousands of rows;
  the rows read are compared with those shown off the main actor (`Library.sameRows`, which ignores
  a row's `favourite`, since hearts read the catalog's flags), and an equal read assigns nothing. A
  queue edit wakes the poll when it is answered rather than reading the queue itself, so one edit
  costs one read; a refused edit reads the queue at once, so its optimistic change is put back. `queue()` copies the rows under the player lock and reads their documents
  afterwards, a few hundred to a catalog hold (`mobile.md`).
  Reads a page waits on (the queue, the catalog, the songs list, the albums and artists, an album's,
  artist's, playlist's and mix's own songs, the playlists, the offered mixes, the statistics, the
  Inspector, the lyrics sheet, a tag editor's fields, a collection action's songs, a playlist
  mosaic's covers and the add-songs and Favourites filters) run on
  `Work.onScreen` (user-initiated); `Work.aside` (utility) is for passes nobody watches, and carries
  the scans, the missing-song pass and whole-song copies a page's read would otherwise wait among. A refresh
  asked while one runs is owed and run once after it (`Library.refreshing`, `refreshOwed`), so a
  run of downloads, landings or enrichment settles reads the catalog twice, not once per ask; the
  catalog's pages are joined and its favourite writes laid over off the main actor, as are
  comparisons against the filtered songs list (`SongsListed`) and the albums' and artists' letter
  runs (`CollectionsListed`).
  State a poll reads (`syncStatus`, `syncHandoffs`, `transferring`, enrichment's status) is assigned
  only when it changed, so an unchanged answer redraws nothing. **No view reads `syncStatus` whole**: its
  `didSet` derives parts, each assigned only where it moved: `syncSummary` (`SyncSummary`: standing,
  code, devices, owed, settled; Home's devices, the pairing sheet's code, a playlist's options, a
  driven device's page, the sync page's state row and devices), `syncTransfers`
  (`SyncTransfersShown`, read by `SyncTransfersSection` alone), `syncActivity` (the banner's
  `SyncProgressCard`, whose fraction moves with the bytes), `syncActivityCounted` (the same without
  the fraction, `SyncActivity.counted`: the Settings row and the state row's headline) and
  `syncActive` (whether the banner holds the card), so a transfer's byte count moving wakes the
  progress card and the transfers alone, and the sync page sorts its devices only when they move.
  **An `@Observable` setter compares before it notifies**: the macro's `set` skips an assignment
  `==` to the value held, which is a deep comparison on the main actor for an array of thousands
  of rows, while a subscript or mutating write (`_modify`) always notifies. So the arrays compared
  off the main actor before they are written (`Library.allTracks`, `tracks` and
  `queue`, `Features.playlistRows`) are `@ObservationIgnored` storage behind a computed property
  that calls `access(keyPath:)` and `withMutation(keyPath:)`, and `Library.artworkTrack` reads
  `keptAllTracks` through `catalogIndex` instead of keeping a second `[UInt64: Track]` dictionary, and are written only where their
  comparison on a `Work` lane found a change (`CatalogChanges`, `SongsListed`, `sameRows`, the
  playlist read, which also counts writes made meanwhile, `playlistRowsWritten`, so an optimistic
  edit is never left standing over a read that differs from it); the wants, a playlist read's
  playlists, a search's answer (`SearchModel.same`, `@concurrent`) and the albums and artists
  (`CollectionsListed`) are compared on the lane they are read on and returned as nothing when
  unchanged. A catalog read hands `CatalogShown` the favourites shown before it (`CatalogBefore`),
  so the favourite flags it touches are those whose answer moved or whose song entered the catalog
  (`flagsMoved`), never every flag made. A queue row removed or moved, and a heart taken under the
  Favourites filter, change the shown array where it stands inside `withMutation`
  (`Library.editShownQueue`), never through the property's `get` and `set`, which copied the whole
  array, every `Track` retained, on the main actor at each swipe. The three library searches ask again only when a catalog
  read changed what is shown. `Features.foreground` starts from `applicationState` (a launch into
  the background by an intent or a background task is not taken for the foreground, which polled
  at 250 ms, synced every 2 s and followed downloads at 250 ms until the scene first became active);
  `Features.tapHoldersChanged` tells the boundary `watchClosely` (`mobile.md`) only while a
  visualizer or foreground playing loudness listener is active (leaving the engine at its loose 10 Hz
  tick otherwise), and `foreground` is set only as the scene becomes active and
  as it enters `.background`, never at `.inactive`, and acts only on a change (nudging the poll on
  entering foreground and waking it without a 2 s busy burst on entering `.background`): an `.inactive` blip
  (Control Centre, a banner, the App Switcher) nudges no poll, restarts no enrichment watch, wants
  loop or linked-playlist loop (whose ten-minute cadence would start over), toggles no visualizer
  tap and queues no save, as `cameForward` acts on coming back from `.background` alone. `pollSync`
  sleeps until woken when sync is off and no transfer, ask or MusicBrainz copy runs, and skips UI-only
  reads (`syncHandoffs`, `sharedPlaylists`, `musicbrainzCopy`) in the background without an active
  transfer; `submitScrobbles` sleeps until woken (`wakeScrobbling`) when scrobbling is unconfigured,
  offline, or paused and caught up in the background. `NowPlaying.configureSession` requests a
  power-friendly `AVAudioSession` IO buffer duration for playback, `SessionBuffer.duration(at:)`: ~46 ms
  in the foreground and a whole slice while the app is away, so the audio server and the app wake
  about half as often and a tap in the app is heard as soon as before. **A session ignores a duration
  past 4,096 frames at the rate it runs at**: it takes the preference, refuses nothing and keeps the
  duration it had (seen on an iPhone 17 on iOS 27.3: 4,096 / 44,100 s asked at 48 kHz changed nothing,
  4,096 / 48,000 s was granted), so the duration is fitted to the session's own rate
  (`noRateIsAskedForMoreThanASliceHoldsSinceTheSessionIgnoresIt`), and again with every route read
  (`NowPlaying.fitBuffer`, in `reportRoute`), which `sightMoved` asks as `Features.foreground` moves and which
  reports the latency it came to; it is restored after Listen returns from `.playAndRecord`.
- **What moves every tick lives in `PlayClock`** (`library.clock`): position, duration, elapsed and
  remaining whole seconds (`elapsedSeconds`, `remainingSeconds`), sleep time
  left, output rate, underruns and clamped samples. The sleep time left is published as whole
  seconds, rounded up (`sleepSecondsLeft`, `Polling.wholeSecondsLeft`), assigned only when the
  second changes; the reading itself, milliseconds included, is kept unobserved (`PlayClock.live`, a `ClockReading`) for a steer (`withLiveClock`), previous's restart and the lock screen's rewrite, and is the only part a background tick writes, so the sleep
  countdowns (`SleepCountdown`, `SleepTimerState`, `SleepTimerRow`), which read only the seconds,
  are redrawn once a second, not at every poll. `snapshot` is assigned only when something else changed, and
  `currentId`/`currentQueueId` only when the song does, and a song row observes only its own
  `PlayingFlag` through `Library.isPlaying` (like `FavouriteFlag`), so a song change redraws only
  the leaving and arriving rows rather than every visible row; `transport`, `shuffled`, `repeatMode`, `sleepTimer`, `playingTrack` and `playingNext` are derived from each
  snapshot assigned (`Library.derive`) and stored only when they move, so a view that needs the
  playing song or the transport is not rebuilt by a pause, a shuffle or a sleep timer, nor Now Playing's
  transport row, sleep countdown and More menu by a song change (each read `snapshot` and was rebuilt, glass and all, in the handover's first frame), and a list
  never reads `snapshot` in the body that builds its rows (a row marks itself through `Library.isPlaying`): the
  Songs list doing so re-diffed the whole library on every play and pause, in the frame Now
  Playing's cover began its spring; only the views that show the position (Now Playing
  slider and times, sleep countdowns, the output page) read the clock, each in a view of its own (Settings' sleep row is `SleepTimerRow` inside `SleepTimerButton`, which alone reads whether a song is loaded, so the list and its search filter are rebuilt by neither a tick nor a song change).
  `snapshot.positionMs` is therefore the position when the snapshot last changed, not the live one.
  **A steer starts from the live clock, never from `snapshot`'s stale fields**
  (`Library.withLiveClock`): the optimistic state a pause, play, shuffle or repeat shows is written
  into the clock too, and built from the snapshot it set the position, length, sleep time, output
  rate, underruns and clamped samples back to those of the last time something else changed, so the bar and times
  jumped to an old place (far from the live one after a seek) until the next poll.
- **A skip shows the song it lands on at once.** Next and previous steer the song (`Steered.song`,
  `Library.neighbour`): the queue row after or before the playing one, the first row when next
  passes the end under a repeat (a skip under repeat-one repeats the queue), at position 0 with its
  own length; previous past the first 3 s of a longer song (`previousRestartsPastMs`, the engine's
  `PreviousRestarts::OPENING`) steers only the position back to 0, and a skip with no row to land
  on is sent unsteered. The engine answers a skip only once the next row has opened
  (`OPENING_ANSWERED_WITHIN`, 250 ms), and the poll reading the new song waited behind that answer
  on the transport's lane, so the cover and words stalled before handing over. A steer is shown
  through `showSteered`, which moves the clock, the playing row and the lock screen with the
  snapshot.
- **A glass control's size and hit shape live inside its `Button`'s label** (`PlayerModes`' Lyrics and Up next: `frame` and `contentShape(.circle)` on the label): with the frame outside the button only the glyph took the tap while the interactive glass answered a touch anywhere in the circle, so a press animated and did nothing.
- **A destructive swipe action is `.tint(.red)`**: the app's accent tint reaches a swipe button and paints a `role: .destructive` one in the accent (the queue's *Remove from queue*), so each says its red.
- **Optimistic actions settle in order.** Play, pause, shuffle and repeat show at once (`Steered`)
  and queue edits change `queue` at once; a poll that began before such a command was answered
  keeps the steered values and leaves `queue` alone (`Settling` counts asked against answered); the steered values outlive their command's answer and are dropped only by a poll that began after it, so an answer landing during that poll's queue read never publishes the older snapshot raw. Every steer wakes the poll (`nudgePoll`).
  A favourite flips everywhere at once (catalog, browser, queue, snapshot, open playlist, top
  tracks, Inspector) and flips back with a notice if the write fails; hearts read
  `isFavourite(_:)`, the catalog's live answer by id, so a stale `Track` value never shows a stale
  heart; each song's answer is an observed flag of its own (`FavouriteFlag`, made when a row first
  asks, seeded from the catalog or, for a song it does not yet hold, the row; a catalog read sets
  the flags of the songs it holds), so a heart redraws the rows showing that song and nothing else,
  and a catalog song's queue rows are not rewritten (only a song outside the catalog is). A catalog read that began before a favourite write was answered is published with that
  write laid over it (`favouriteWrites`, dropped once a read begun after the answer exists), so a
  heart tapped during a long refresh does not snap back. `Destination` carries song ids, never `Track` values, and `LiveSong` looks the song up
  when the page draws (`.lyrics(nil)` still means the playing song).
- **A view body does no whole-catalog work.** `Library` keeps what views derive from `allTracks`:
  `catalogIndex` (id to place), `favouriteIds` and `favouriteTracks` (in catalog order), so a heart
  changes one row in place and inserts or removes one favourite (`markFavourite`, `keepFavourite`;
  a heart never rewrites `allTracks` or `tracks`, whose rows' own `favourite` may lag until the next
  read, since writing one element of either redrew the whole Songs list and Library tab)
  and the Library tab and Favourites read `favouriteTracks` instead of filtering; `playingQueueRow`
  is found when the queue or the playing row changes; the queue's sections iterate slices, never
  copies; `Features.foldedName(of:)` holds each playlist name folded; the add-songs sheet folds
  every song once off the main thread (showing a spinner, not the empty-library message, until it has) (`SongKeys`, keyed by `catalogEpoch`) and filters there 150 ms
  after the last keystroke, as Favourites does with its own songs (keyed by `favouriteEpoch`, so a heart refolds nothing while no text is typed); the tag editor asks `tags_writable` once per song when it opens, and a song menu's *Edit tags* asks it once per file kind (`Features.writableKinds`), since the answer is the kind's.
  Adding, removing and measuring a music folder (security-scoped bookmarks, a File Provider that may
  hang), the keychain reads at launch (`Features.readSecrets`), a landing's `Folders.fresh` and `delete`,
  the journals' recovery at launch and the joining of an enrichment pass or a download on erasing run on `Work.aside`, never the main actor.
- **Status** is one `StatusMessage` (notice or failure, announced to VoiceOver), drawn with the scan and sync progress as one kind of pill (`bannerGlass`: glass thickened with a neutral ground, `BannerGlyph.ground`, so a title under it never reads through, no wider than its words, centred; a `BannerGlyph` or spinner leading, which alone carries the colour, and a text button trailing). It floats under the navigation bar's row (`StatusBanner.clearOfTheBar`), so it never lies over a toolbar button. Only a failure has an *xmark*; either kind is flicked up to dismiss, with a VoiceOver action beside the gesture. A notice fades after
  6 s; a failure stays until dismissed, and no notice replaces it. The engine's `failure` (the boundary's cause sentence, `mobile.md`'s *A failure is told by its cause*) is shown once per distinct text per
  song, and a poll failure once until that part of polling recovers, so a dismissal holds.
  **A catalog that would not open is asked again, never given up on**: the failure's banner offers
  *Try again* (`StatusMessage.offer`, `.openCatalog`, a button beside Dismiss), and coming forward
  after `.background` and every Siri intent ask too (`Library.openAgain`, which does nothing while
  the player is open, an open is under way or erasing runs); each opens a fresh `MobilePlayer`
  (`Library.open`) with `openingFailure` cleared first, so `player()` callers wait for that attempt,
  and a success runs the whole start (preferences, Now Playing, `Features.initialize`, the catalog,
  the poll). Actions sent while it is closed are dropped, as before, since the banner says why, but each is answered with the open's failure, so its steer, queue edit or favourite settles back and the poll is not left waiting on an answer that never comes (a failure already shown is not shown again, so the banner keeps *Try again*). The
  snapshot's `waiting` (`mobile.md`) is shown as a failure when it begins and taken down when it
  ends, if still shown; meanwhile `Library.waitingForADevice` puts it in Now Playing in place of the quality
  line (`WaitingLine`), since the cover hides the banner. The
  snapshot, the queue read and the save are three parts of a tick, each failing and recovering on
  its own: a queue or save that fails never discards the snapshot already taken (which holds the
  engine's failure), a queue that cannot be read is not asked again until its revision moves, and
  a failing save is told once however many good ticks lie between its tries. A scan shows its own
  live line ("Reading music folder… N songs", the count posted at most every 200 ms) with Stop (`stopScanning`, `Folders.stopScanning`);
  its error is reported, never replaced by the tally, and removing a folder drops its queued scan.
  Sync reports once as well: songs landing from other devices are counted and told in one notice
  when the transfers stop (an unasked notice, below), a landing failure is told once per distinct text, and a failing sync
  poll once until it recovers.
  A pass that fails (`hide_songs_under`, `hide_missing_songs`) is reported, once per distinct text for the pass that repeats at every foregrounding. A song whose file has gone is hidden, never deleted (`hide_missing_songs`, given the readable
  folders' prefixes; `documents.missing`) at launch, whenever the scene comes forward again after
  `.background` (an `.inactive` blip of Control Centre, a permission prompt or a call banner opens
  nothing: each pass opens every document and measures every folder), after a
  completed scan and on *Sync now*: song lists, search, albums, artists, statistics, top songs, a
  playlist's rows and the wants' *In your library* skip it, and its rows leave the queue
  (`left_the_queue`; the playing row too, which moves on), while its playlist rows and favourite
  stay so no removal reaches the sync ledger as the listener's edit. A playlist edit by shown index
  is mapped to the stored row (`shown_positions`). Indexing the file again or finding it readable
  restores it; a document indexed under another name that names the same song
  (`Recording::names_the_same_song_as`: a song fetched back from a device or a download) takes the
  place of a row hidden as gone (a song landed from a device or downloaded never takes the place of one hidden because its folder was removed, though a scan does, `android.md`) (`take_the_place_of_missing`): its playlist rows, favourite, listens, lyrics,
  artwork and studies move over, the playlists' revisions step, and the hidden row is deleted.
  Coming forward with songs newly hidden while sync runs forces a sync, so they are fetched back.
- **Sync shows what it is doing.** `SyncStatus` carries `settled` (the service's `Shown.settled`)
  and `transfers` (title, artist, the sending device's name, bytes and `SyncTransferState`).
  `Features.syncActivity` is *fetching* while a transfer waits or moves or a received song is being
  written into the folder (`syncLanding`), with a fraction where every size is known, else
  *syncing* from *Sync now* (`syncAskedAt`) until the status settles (a notice says with how many
  devices), the server is refused or unreachable with nobody nearby (the standing as a notice), or
  45 s pass; the poll runs every second meanwhile. **The poll's pause is a nap that can be cut**
  (`syncNap`, `wakeSyncPoll`): the scene's foreground changing, a start answering and *Sync now*
  wake it, since a 30 s pause begun in the background otherwise left the page on *Syncing…* that
  long after coming forward though sync had already met everyone. Songs arriving refresh the library and the
  playlists in a task of their own (`adoptArrivals`), and received songs are copied in another
  (`landing`, awaited on erasing), so neither a long refresh nor a large song holds the poll, the
  progress, `syncHandoffs` or `answerSyncAsked`. `SyncProgress` is a glass card in the status
  banner that opens the sync page. `transferring` (the background hold, and what keeps the 2 s poll from resting) counts only
  received songs that can land now (`landable`: a writable folder and no back-off), so a song with
  nowhere to go never holds the app awake or keeps `cameForward` from rebuilding sync.
- **Erase all data** (the last row of Settings, confirmed) first reads every song's URI
  (`song_uris`, hidden ones included): where that fails nothing is erased and the failure is shown.
  A catalog that would not open is such a failure: erasing waits for an open under way and refuses where it fails, since the songs in granted folders could not be found. It then stops what could write afterwards (the poll, the scan, sync, scrobbling, Listen,
  enrichment, and downloads, which are cancelled and waited for so each deletes its half-written
  document and journal entry), reads the URIs again, shuts the player down, returns the alternate
  icon to the primary, deletes each of those files through `Folders.delete` (the songs in granted
  folders as well as the app's own; nothing else in those folders), then `Erasure.everything`
  empties Application Support, Caches, Documents and tmp, removes the `library-features`,
  `playback`, `provider-accounts` and `appearance` suites and the standard domain, and deletes
  every keychain class, then the app exits. `Erasure.everything` counts what stays (a file or folder it could not remove, a keychain class refusing with a status other than success or not found) and returns it as `ErasureLeftovers` beside the songs `Folders.delete` could not remove: with anything left the app does not exit, and the overlay names each kind and asks to close Resonate and erase again, since the next launch would resume from the catalog or sync key that stayed. With the pairing code gone, other devices hear nothing. The sync poll and the arrivals task are awaited, not only cancelled, so a landing in progress is in the second read; the run holds a background task, and `ErasingOverlay` on the root view blocks every tap and closes the open sheets. When `Folders.delete` could not remove some song (a read-only grant, an offline cloud folder, an unplugged drive: `FileRemoval` counts only a file missing under a root still there as gone) the bookmarks (`Folders.kept`) are not erased, the app does not exit, and the overlay says how many songs stayed and to close Resonate.
- **The sync page leads with what is happening; setup sits a step away** (`SyncView.swift`). The
  page is the *Sync this iPhone* switch, then a status section (`SyncStateRow`: spinner, *Up to
  date* check, warning or the network mark, a headline and `syncStanding`; *Sync now* turning into
  *Syncing…*; with online off and a server in use, *Sync only on this network* in its place), then
  *Devices* (this iPhone first, then the others online first, each with its platform and *On this
  network*, *Online* or *Away*; *Add a device…* opens `PairingSheet`), *Continue listening*
  (`HandoffRows`, keyed and asked by `HandedOff.id`), the active then ten latest finished
  transfers, and *Options*, each a `Destination`: *Songs* (`SyncSongsPage`: the three follow switches, mobile data, a link to *MusicBrainz copy* (`MusicbrainzCopyView`, below, its row the `MusicbrainzCopyReading.line`), *Let my other devices delete songs here*
  (`SyncConfig.takes_deletions`, on by default, kept as `sync-deletions-from-others`; `mobile.md`'s *A
  song deleted from every device*), the folder picker and the landing notice) and *Connection* (`SyncConnectionPage`: *Sync through*
  Resonate's server, your own server with its address, or *This network only*, which is
  `SyncConfig.nearby_only` and defaults off (`sync-nearby-only`); *Public address*, a STUN server as `SyncConfig.stun` (`sync-stun`) on the hosted and own routes; on the own route *Server certificate*, a PEM chosen with `fileImporter` and read to at most `certificateBytesAtMost` through `Features.keepSyncCertificate` into `sync_keep_certificate`, its file name kept as `SyncConfig.certificate` (`sync-certificate`), with *Forget the certificate*; and the device name). `PairingSheet` shows the code with Copy (on the pasteboard `localOnly` and expiring after two minutes, so Universal Clipboard never hands it on) and Share,
  joins another device's code (confirmed where a code is held), and *Make a new code…* (confirmed)
  is `Features.newSyncGroup`. **A new group withholds the old code**: confirming *Make a new code…* or a
  join sets `Features.syncCodeStarting` to the new code, and `PairingCode.shown` answers none while
  it is set, so neither Copy nor Share can hand out the code still running while the restart is
  under way; `applySync` clears it once the start with that code is answered (or `saveSync`'s write
  is refused), and the code shown then is covered again (`PairingCodeTests`). The code is blurred and `privacySensitive` under *Tap to show* until
  tapped, covered again whenever the sheet opens or the scene leaves `.active` (so the App Switcher
  snapshot never shows it), and not selectable: Copy is the only way onto the pasteboard, which is `localOnly`. **A computer is paired by the system
  camera**: `Info.plist` registers the `resonate` URL scheme, so the Camera app or the Control
  Centre scanner opens the desktop's QR code (`resonate://pair/<code>`) in Resonate; `Library.open`
  hands it to `Features.offerPairing` (`sync_code_in_link`), and the root view asks *Join these
  devices?*, naming the code the link holds, before `joinSync` (which also turns sync on) and opens the sync page; a join confirmed before the keychain read has landed waits (`joinWaiting`) and runs when it does. Resonate itself
  never touches the camera, so it asks for no camera permission. No page names the hosted server's domain. A device that is away and
  not this iPhone swipes (or long-presses) to *Remove*; the section's menu removes every such one
  (`forgetSyncDevices`, `sync_forget_device` by id); rows are keyed by `SyncedDevice.id`, since a
  reinstalled phone keeps its name, and a transfer's row by the sending device, artist and title
  (`SyncTransfers.keyed`, a repeat numbered), so one landing never re-binds the rows below it to other songs.
  The Inspector's artist portrait is decoded once off the main thread, at the 768 px page bucket, when it arrives. Landing a received song backs off per song
  (`landingRefused`), never pausing the rest (`android.md`). Each landing first asks
  `sync_standing_folders` with the layout *Organise* keeps (`OrganiseLayout.kept`), then hands
  `sync_receive_standing` the files of the folder's root whose names begin with the song's stem and
  every file of each folder it named (`Folders.standing`, through `StandingCopies` in `ResonateLogic`,
  which reaches a folder by `FolderURI.reached` and lists none with an unnameable piece,
  `StandingCopiesTests`), so a file of the same bytes or the same audio standing at the name or filed
  under its artist and album is taken rather than a `name (n)` made beside it (the folders and the
  bound are `android.md`'s *Device sync*); the folder is `LandingDestination.of` (`ResonateLogic`, the chosen
  writable folder, else the first writable one), and one that is not readable holds the songs back
  with a notice rather than sending them to another folder (`LandingDestinationTests`).
- **An online device on the sync page opens `DrivenDeviceView`** (`Destination.syncDevice(id)`, through `DrivenDevicePage`), which drives its zones: transport, volume, seek, and jump, move and remove by row. It is drawn as the player is, unboxed: the song's cover and titles (`DrivenTitles`), a thumbless seek bar over its times, `DrivenTransport` with the player's round play button, a volume bar between *Quieter* and *Louder*, then *Up next* and *History* (`DrivenQueue`), one zone at a time with a chip each where there are several (`DrivenZones`). A mirrored row carries no picture, so its cover is that of the song of the same title and artist held here (`HeldSongs`, matched off the main thread). Its read every 500 ms (`sync_watch`), only while the scene is out of the background (`Following`: a locked phone left on the page neither reads nor keeps the other device mirroring to it, and coming back watches again), answers the position played on to the moment asked, so it never equals the last: `DrivenRead` sets the positions apart into `DrivenPlaces` (an observable read only by `DrivenSeek`) and the rest is assigned only where it moved, so a playing device redraws its slider and times, not every zone and queue row. The party page keeps its round trip and its clock's gap from the host's apart the same way (`TogetherState.partyRoundTripMs` and `partyApart`, read by `PartyRoundTrip` alone; `party` holds neither). **This iPhone is driven by another** as far as *Options*' `SyncControlPage` lets it (`sync-control`, `SyncControls`), and a sound begun from elsewhere activates the session (`SessionAsked`, `NowPlaying.update`) (`sync.md`'s *One device drives another's zones*).
- **A sync setting is kept before sync restarts.** `saveSync` writes the keychain and defaults and
  assigns `syncConfig` on the main actor at once, then restarts on `Work.inSync`, so a second switch
  flipped straight after builds on the first. **The code is in the keychain before sync can offer
  it**: `readSecrets` reads the settings through `AccountStore.readSync(minting:)`, which mints a
  blank key with `syncNewCode` and writes it before answering, so `syncConfig` never holds a blank
  key and `sync_start` never mints (it refuses a blank key, `android.md`'s *Device sync*); a write
  the keychain refuses throws `SyncCodeUnkept`, leaves `syncConfig` unset (`syncCodeUnkept`, the
  sync page's *A pairing code could not be saved* with *Try again*) and is read again when the
  scene next becomes active, minting afresh, since the lost code was never offered
  (`aMintedKeyTheKeychainRefusesIsNeverHandedOnAndTheNextReadKeepsAnother`). `joinSync` keeps a
  code only in the spelling `sync_code_spelled` reads. **A start that fails says so**: a
  `SyncStanding.failed` status reads *Couldn't start*, the status section offers *Try again*
  (`Features.retrySync`, `sync_retry`) in place of *Sync now*, and `SyncStanding.runs` takes it as
  off wherever a view asks whether sync runs. `syncNetwork` runs on `Work.inSync`
  after the start with the network as it is then, and `syncForce` on `Work.aside`, so nothing on
  the main actor waits on `sync_start`'s lock. Sync runs while switched on and online, or with
  *This network only* whatever online says (`Features.syncRuns`).
- **`Features`** mirrors Android's `LibraryFeatures`: request generations refuse stale results, the
  same 30 s scrobbling loop (which also asks `tell_loves`, so a favourite is loved on each saved
  account and taken back there when removed; the Scrobbling page says so instead of a send button), 2 s / 30 s sync polling, the sync-landing journal
  (`unfinished-sync-landing`, its document deleted on the next start unless the catalog already indexes it, as a download's journal is, and left alone if `song_uris` cannot be read). It owns `Enrichment` and `DownloadQueue`
  (below), each `@MainActor @Observable` and created lazily. Every busy flag
  is cleared in `work`'s `finally`, which runs on every path, a failed `library.player()` included;
  it clears only while its own generation is current. The Inspector's artist lookup
  (`inspectorArtist`, an `ArtistLookup`) is its own state, apart from the online artist page's,
  and survives the Inspector reappearing for the same song. Scrobbling accounts reach the
  keychain before scrobbling starts, so a refused start keeps what was typed.
  The Scrobbling page's *Listening history* section is Android's (`android.md`): a `Picker` of
  `historySpansOffered()` named by `ListeningHistory.label`, a shorter span confirmed first
  (`ListeningHistory.forgetsListens`), the choice kept as `history-kept-days` (`ListeningHistory.keep`) and
  aged by `Features.keepHistory` and at `initialize`; export writes `listens.jsonl` into the
  temporary folder through an `open(2)` descriptor and hands it to `fileExporter` as a `HistoryFile`;
  import opens the `fileImporter`'s URL inside its security scope for `importHistoryFile`.
- **The feel is said where it is known**: `FeelSection` follows the Inspector's audio and the
  analysis pane's levels, its rows from `FeelWords.rows` (*126 BPM*, *A minor · 8A, 70% sure*,
  *6 out of 10*), one for each figure heard, and the section is left out where none was, never a
  blank row (`FeelTests`).
- **Analysis runs while its page is open**: `.task(id: track.id)` starts it unless a report for
  that song is already held, leaving the page cancels it (`cancelAnalysis`), and progress is
  indeterminate until the engine reports a fraction. The fraction is read by a task of its own
  (`followAnalysis`), every `analysisFollowedEvery` (1 s) while `analysisBusy`, ended with the
  analysis or its cancel, never by the main poll, which an analysis of a paused song held at its
  250 ms pace, every snapshot redrawn four times a second for a bar that moves by the second. A silent level reads "Silent", never
  `-inf`; the spectrum arrives in dB and is drawn from a 120 dB floor, as Android does.
- **`NearbyDevices`** (`Nearby.swift`) is how an iPhone meets devices on its network without a
  server: sync's own beacons are multicast and broadcast, which need the
  `com.apple.developer.networking.multicast` entitlement a free signing cannot carry, so it
  advertises the record `syncNearbyRecord` hands out as `_resonate-sync._udp` with an `NWListener`
  (a random instance name, never the device's) and passes every record its `NWBrowser` finds to
  `syncNearbyHeard`. All of its state lives on its own queue; the sync poll drives it while the app
  is in the foreground or transferring (`wentToBackground` stops the listener and browser via
  `NearbyDevices.stop` when no transfer runs), and a `nil`
  record (sync off, or transfers not allowed) withdraws both. It is told the record as soon as sync
  starts and whenever the network turns unmetered (`announceNearby`), not only by the poll.
  `Info.plist` lists the type under `NSBonjourServices` (`sync.md`'s *Nearby*). **A refused Local
  Network permission is said**: the browser waits (or fails) with `NWError.dns` of
  `kDNSServiceErr_PolicyDenied` rather than failing outright, so its state handler reads that and
  hands the change to `Features.localNetworkRefused` (cleared when the browser turns ready or sync
  withdraws the record, kept across `restart`), and the sync page's status section then says nearby
  devices need Local Network access, with *Open Settings* (`openSettingsURLString`).
- **Coming back from the background rebuilds sync.** iOS may reclaim a suspended app's sockets, which
  left the QUIC endpoint deaf until a setting restarted sync. So when the scene returns to active
  after `.background` (`Features.wentToBackground`/`cameForward`) and no transfer held the app
  awake (a transfers hold whose expiration handler ran counts as lost, `transferHoldLapsed`),
  `NearbyDevices.restart` drops the listener and browser and `applySync` starts sync afresh
  (`sync_start` leaves the old one first); then missing songs are hidden, whether or not the start
  failed, and, where some were and sync started, sync is forced.
- **`Folders`** is the `Documents` callback. A chosen folder is a security-scoped bookmark kept in
  Application Support (`folders.plist`); the app's own Documents folder (`UIFileSharingEnabled`,
  `LSSupportsOpeningDocumentsInPlace`) is root `local`. **A folder URI's relative path is split on `/` and each piece percent-decoded, and the whole is refused if any piece is `.`, `..` or holds a `/` or NUL** (`FolderURI.components(of:)`; `a%2F..%2F..%2Fx` once climbed out of the granted folder, and the boundary's `documents::location` refuses the same URIs, `mobile.md`). **Every name a URI is made of is composed to NFC first** (`FolderURI.make`), as are the names a scan, a standing listing and a fresh destination hand the boundary, since APFS and HFS+ open a name in either form while a listing, a tag or a landing name may hand back the other, and two spellings of one file were two catalog rows (`aNameSpelledDecomposedMakesTheUriOfItsComposedSpelling`); a path whose composed spelling names nothing is looked up piece by piece in its folder's listing by canonical equivalence (`FolderURI.reached`), so a folder that tells the two forms apart still opens a file named decomposed (`aComposedPathReachesAFileNamedDecomposedWhereTheFolderTellsTheTwoApart`). A scan walks at most 32 levels, takes each file's size and modification time from the listing's resource values (`FileStamp`) and hands them to `scan_document`, so an unchanged file is not probed again (`android.md`'s *Documents and catalog*), admits
  `audio_extensions()`, reads a folder's cover/folder/front JPEG or PNG within 8 MiB once for the
  whole folder (`FolderCovers` gathers the songs sharing it and keeps it in one `keep_folder_cover`
  call, stored once) and a same-stem `.lrc` within 1 MiB. Fresh destinations are opened `O_CREAT | O_EXCL` and held out of every scan until their writer says the file is whole (`Folders.written`; `delete` says it too), so a scan never indexes a half-written download, landing or copy. A file opened
  in Resonate from elsewhere is played where it already is when its resolved path lies in a granted
  folder (`Folders.granted`, the most specific root), else played from an identical copy already in
  `local` (`localCopy`: same name or `name (n)`, equal contents), else copied into `local` and
  played; files arriving together (`onOpenURL` fires once each; 250 ms settles a batch) are indexed
  in turn and queued in order, the first playing as soon as it is indexed and the rest appended to the queue as each is indexed, none waiting for the copies after it (the catalog refreshes
  after, never before). A folder's access is measured, not
  assumed: `FolderAccess.of` reads `isReadableFile`/`isWritableFile` and the URL's
  `isReadable`/`isWritable` while the security scope is open, so a read-only grant is never offered
  as a destination for downloads or synced songs. A bookmark is resolved once per folder and the URL kept (`resolvedRoots`; each use opens and closes its own scope, closing it on the folder's URL it was opened on, `ScopedDocument`, never on the file's URL built from it, which leaked one scope per song read), so a missing-song pass or a scan pays no `URL(resolvingBookmarkData:)` per song. **`Folders.openDocument` answers not found only for a confirmed absence** (`OpenFailure.opening`): a bookmark that will not resolve is refused, and an `ENOENT` is not found only where `DocumentPresence.of` lists the folder that should hold the song and finds it gone, climbing toward the root while a folder will not list, so a kept root that moved or unmounted, an offline File Provider subfolder and an unreadable one leave the song and its queue rows (`DocumentPresenceTests`, `mobile.md`); measuring a folder (`refreshed()`, a scan) resolves it again, which is how a moved or stale folder is noticed. Access is cached per folder: `folders()` resolves
  only a bookmark it has not measured, `refreshed()` re-measures every one on `Work.aside` (the
  folder and sync pages call it, and so does every hiding of missing songs, since a drive unplugged
  while the app was away still reads as readable from the cache), and a scan re-measures its own root. A folder removed hides its songs at once
  (`hide_songs_under` its prefix, the queue rows with them), though its files are still there, and
  its path is remembered (`forgotten-folders.plist`, path to root id) so granting it again gets the
  same root id: a rescan indexes the same URIs and restores the hidden rows with their favourites,
  playlist rows and listens, instead of minting a second copy of every song. A folder whose resolved,
  symlink-free path is already granted, or is the app's Documents, is refused
  (`FolderFailure.alreadyAdded`), and so is one that holds or sits inside a granted folder or Documents (`FolderFailure.overlapping`), since a song in the overlap would be indexed under two root ids and split its plays and favourite. A scan runs on a GCD queue where `Task` cancellation cannot reach,
  so it walks under a `ScanStop` flag; removing a folder stops its walk. A root it cannot list fails the scan (`FolderFailure.unreadable`); a subfolder it cannot list is counted and named in the tally, and the missing-song pass after a scan runs only when the scan failed nowhere and read everything, so an offline File Provider folder never hides its songs as missing. The scan's notice
  gives its reasons: the first unreadable song and why, and the covers and lyrics sheets that
  could not be kept, with the first of those.
- **The folders are read again on their own** (`Library.rescanUnasked`): every granted folder and
  Documents once the catalog has been read at a launch in the foreground and whenever the scene comes
  forward after `.background`, and Documents alone 2 s after its listing last changed while the scene
  is active (`DocumentsWatch`, a vnode `.write` source on the folder, which a song dropped in over
  Files or Finder moves; Resonate's own writes there move it too and cost a walk of stamps). The
  scans join the listener's chain (`QueuedScan`, `asked: false`), so organise and the scans before
  them keep their order; one runs at a time, a folder already queued is not queued again, and asks
  arriving meanwhile coalesce into one more pass (`owedRescan`, `RescanScope`). Such a scan compares
  each answer with the catalog shown (`KnownDocuments`, built on `Work.aside`): an unchanged song
  keeps no cover or lyrics sheet again and counts for nothing, so a pass that finds nothing new shows
  no line, reads no catalog and tells nothing; the live line appears with the first new or changed
  song and an unasked notice counts them (*Found N new or changed songs*). **What the library learns
  by itself is told only where asked**: `Library.noticeUnasked` drops the notice unless
  `unasked-notices` (suite `library-features`, off by default; Settings › App › Notices,
  `NoticesView`) is on. It carries an unasked scan's count, the songs hidden as gone and
  the songs kept from other devices; a listener's own scan, a stopped scan and every failure are told
  whatever it says. It never runs the missing-song pass,
  which coming forward already runs; a failing root is told once per distinct text. A listener's scan
  asked for a folder an unasked one holds turns that one into the listener's (queued), or queues
  behind it (running), so a rescan always keeps covers and sheets afresh.
- **`NowPlaying`** owns the audio session (`.playback`, long-form), off the main actor as above
  (a route report asked while another is reading is the one applied, carrying any rebind owed), reports the route to Rust,
  pauses on an interruption and when the old route disappears, and drives the remote commands and
  now-playing info. **The session is held while any zone sounds**, not only the zone shown, as
  Android's is (`android.md`): the snapshot names the first other zone that plays or loads
  (`Snapshot.heard_elsewhere`, `mobile.md`). An interruption beginning and the old route disappearing
  pause every zone that sounds (`pause_sounding_zones`, through `Library.pauseSoundingZones`, whether
  it plays or loads); `InterruptionPolicy` keeps the zones an interruption paused as a resume owed
  (`InterruptionPolicy.paused`, `owedResume`), since the listener's choice is to carry on with what
  was playing. **The owed resume is paid at the first chance, whatever the system says**: an
  interruption's end resumes them with or without `.shouldResume`, and so does coming forward
  (`NowPlaying.cameForward`, at every `.active`) and a media-services reset (`servicesReset`),
  because iOS often sends no end at all (another app recording a voice message, then the listener
  switching back) or an end without the flag, and the song stayed paused under a banner. A resume
  activates the session first; refused, it stays owed and nothing is sent (`resumeRefused`), so the
  next end, coming forward or reset tries again. Activated, it reports the route with a rebind
  (`output_route_changed(..., rebind: true)`, as a reset does) before `play_zones`
  (`Library.playZones`), so a zone parked waiting for a device opens a fresh RemoteIO unit, and the
  snapshot's `waiting` ends as its stream opens (`mobile.md`). One resume is under way at a time; an
  interruption beginning meanwhile calls it off and keeps it owed, and a resume that comes back
  called off plays nothing (`InterruptionPolicy.resumed`). A listener's pause or stop, a lock-screen
  pause and a lost route take back any resume owed (`listenerPaused`, `lostTheDevice`). While the zone shown is silent and another sounds, the now-playing info speaks
  for that one (`NowPlayingSpoken`, `Snapshot.spokenElsewhere`, `ZonesHeard.speaksFor`): its song,
  place and length, playing, one row of one, with play, pause and toggle alone enabled
  (`CommandAvailability.steers`); its pause and toggle pause every zone that sounds and its play
  does nothing (`ZonesHeard.answering`), so showing an empty or stopped zone keeps the lock-screen
  controls while a zone on a renderer plays. `Polling.steady` sets that zone's position aside as it
  does the shown zone's, so a steered or rewritten snapshot, read from `Library.snapshot`, carries
  the zone the last poll heard (`heardLast`) in place of its own. **The lock screen's cover is
  decoded at the size it asks**: the info carries the 384 px `.card` picture first, inside a
  `LockScreenArtwork` (a `Mutex` of the pictures held per `ArtworkBucket`) whose
  `MPMediaItemArtwork` handler, synchronous on a MediaPlayer queue, answers the bucket fitting the
  asked size times the screen's scale from what is held, else the nearest held (the next larger,
  else the largest), never waiting: a bucket not yet held is asked once, decoded in a task (one
  above `.card` through `ArtworkCache.unkept`, so a 1024 px lock-screen picture never takes room
  from row thumbnails in the shared cache), and the info is written again with a fresh
  `MPMediaItemArtwork` over the same holder, so the system asks again and gets it. The bounds given
  are the picture's shape at 1024 px. The category is set at start but the session is activated only on play
  (`activate()`, and from the poll where sound began in any zone without one, `SessionAsked`), so opening Resonate never stops another app's audio; it is deactivated with
  `.notifyOthersOnDeactivation` when the transport turns stopped (Stop, the queue's end) or a sleep
  timer paused it while no other zone sounds, or the last zone heard elsewhere fell silent with the
  zone shown stopped, never for showing another zone (`SessionRelease`; `releaseSessionIfDone`, on the transport's lane and only if no zone
  plays by then (`any_zone_sounds`, every zone's published transport and nothing else, so the ask drains no event a poll's snapshot would have told and builds no snapshot), decided from the snapshot the engine answered, never a steered one: a steered stop ran ahead of the stop itself, found the transport still playing and was never owed again; the lock screen meanwhile shows the steered snapshot the app shows), so the app audio it interrupted may resume. **The session is asked for
  the playing song's rate** (`preferRate`): on every song change and activation (a `play` or `jump` names the song it loads, `activation(loading:)`, not the one on the lock screen), while "Match the
  song's sample rate" is on (the output page; `follow-song-rate` in the `playback` suite, on by
  default), `setPreferredSampleRate(track.rate)`, `0` (no preference) while off, then the route is
  reported again, so a rate the route took moves `route_changed` and reformats the RemoteIO unit at it (reopening it only if the system refuses the reformat, `mobile.md`); a route
  that keeps its own rate (the speaker, Bluetooth) changes nothing. A rate-only change posts no
  route notification, so the rate is read again 0.25, 1 and 3 s after asking and reported where it
  moved from the one last reported; the ask is once per song (`ratedTrack`), so a favourite flip or
  an artwork arrival rewrites the now-playing info without touching the session. A refused
  activation sends no play: every play path (`Library.play`, `playServed`, `jump`, `resume`,
  `toggle`, a handoff's) activates on the transport's lane just before `play()`
  (`NowPlaying.activation`, a `SessionActivation` whose `held(for:)` throws `SessionRefused` with the
  shown zone), so RemoteIO is never started under a session iOS refused (which parked the song
  waiting for a device and failed it at the second refusal). `Library.report` tells a
  `SessionRefused` as a plain notice, never the raw error (`playback.session-held`), and owes that
  zone's resume (`InterruptionPolicy.refusedToSound`); the next activation that holds, a listener's
  play included (`listenerSounded`), resumes what is owed. **The info runs at the speed heard**:
  `MPNowPlayingInfoPropertyPlaybackRate` is the snapshot's `speed_heard` while playing and 0 otherwise
  (`NowPlayingShown.playbackRate`, through `NowPlayingSpoken.speedHeard`, the zone heard elsewhere's
  own while the info speaks for it), so the lock screen's bar moves at 1.5× as the engine plays, and
  `changePlaybackRateCommand` offers `speed_steps()` as its `supportedPlaybackRates`, sending the rate
  asked, held within them (`Pacing.asked`), to `set_speed` (`PacingTests`). Now-playing info is written
  only when the song, transport, artwork, favourite, queue place or count, shuffle, repeat or speed heard change,
  or the position drifts more than 1.5 s from what the written rate predicts (a seek); between
  writes the system extrapolates elapsed time from the rate. Every command answers
  `.noSuchContent` with nothing loaded; next is enabled only before the last row or while the
  queue repeats; shuffle, repeat (`.one` is the engine's 1, `.all` its 2) and stop are offered.
  **The commands are set before the info is written**, and a queue read that changes the row count
  writes the info again (`NowPlaying.queueChanged`): a paired Apple Watch's Now Playing takes the
  commands' state with each write of the info, so a next enabled after the write (the queue read
  lands after the snapshot that changed the song, counting 0 rows until then) stayed off on the
  watch until something else rewrote the info, while the phone's lock screen, reading the commands
  live, showed it.
- **Playback is a page of Settings' Sound group, the desktop's Playback category** (`PlaybackView`,
  `SettingsPlace.playback`, `Destination.playback`): the same six choices and keys as Android's
  (`android.md`'s *Playback*), kept in the `playback` suite by `PlaybackPreferencesStore`. Previous's
  guess before the engine answers (`Steering.previousRestarts(..., restarting:)`) reads
  `previousRestarts`, so with it off previous is steered to the song before at any place.
- **The Processing page's *Player volume* is the engine's own trim of the zone shown, kept by the boundary beside the zone (`mobile.md`'s *Zones*), never by a preference of the app's; the slider reads `Library.volume`, which starts from the shown zone's `PlayerZone.volume` when the player opens, is read again from it whenever another zone is shown (showing, a handover, a removal, or the zone shown moved from elsewhere: `ZoneVolume.afterShowing`, beside every assignment of `zones`), and otherwise moves with the finger, not the polled snapshot. A drag sends one `set_volume` at a time and the latest level after it (`volumeOwed`), wakes no poll, so a drag never floods the transport's lane.
- **Reduce Motion is honoured by every animation, not by the three motion-heavy views alone.** An
  implicit animation goes through `.motion(_:calm:value:)` (`Appearance.swift`: none, or the calm
  fade given, under Reduce Motion), an explicit one is `withAnimation(reduceMotion ? nil : …)`, a
  symbol effect is inactive and a content transition `.identity`, and a banner arrives by fading
  rather than moving. Now Playing's mode change under Reduce Motion swaps the layout at once, with no
  spring and no settle wait, and the pane fades in or out over `Arrival.animation`.
- **An icon-only control is at least 44 pt** (`touchTarget()`: a minimum frame and a rectangle
  content shape, put inside a control's label so the hit area grows with it: the favourite heart, a header's menu and the recent searches' *Clear*; a folder row's three actions are large bordered buttons that stack where they do not fit; the mini player's skips and play button and the transport row's skips, shuffle and
  repeat (the active mode also carries a dot, so colour is never the only sign), a filter token, the online song menu, *See all*). A slider speaks its value in its unit
  (`CommittingSlider.spoken`: decibels, milliseconds), not a percentage. Now Playing's secondary labels (artist, album, times, the quality line, the sleep countdown, the volume glyphs and the Up next list's headings and detail lines, the last through `secondaryInk()`, which reads the `liftedField` environment the player's `UpNextList` sets) take `nowPlayingInk`, primary at 95 % and solid under Increase Contrast or Reduce Transparency, since the field behind them is lifted by the shader. A long status message opens in full on a tap and always at accessibility text sizes. What is lettered on the
  accent (Play, the active mode toggle, the swatch tick, a chosen handle) takes `Color.wornInk`,
  white or near-black, whichever contrasts more with the accent as it is drawn in the current
  appearance (`AppearanceState.ink(on:)`).
- **A closure a framework may call off the main thread is never formed on the main actor.** Swift 6
  makes a non-`@Sendable` closure written inside a `@MainActor` type main-isolated and asserts the
  queue when it runs: `MPMediaItemArtwork`'s image handler, called on a MediaPlayer queue, trapped in
  `_dispatch_assert_queue_fail`. Such a closure is built in a `nonisolated` function or marked
  `@Sendable` (`NowPlaying.artwork`, `Features.watchNetwork`, `BackgroundHold.expiry`, and the dynamic
  `UIColor`s of `AccentColours`, resolved by SwiftUI's render thread: formed inside the main-actor
  `AppearanceState` they trapped in the queue list);
  `MainActor.assumeIsolated` only where the framework delivers on the main thread (remote commands,
  notifications on `.main`, an expiration handler that finds itself on the main thread).
- Secrets (provider credentials, scrobbling, AcoustID key, sync key) live in the keychain,
  `AfterFirstUnlockThisDeviceOnly`. `Keychain.read` answers blank only for an item that is not
  there and throws on any other status (a launch before first unlock included), so a failed read
  never becomes a blank sync key that mints a new pairing code over the real one: `Features`
  keeps what it could not read unset, says so once, and reads again when the scene next becomes
  active. `write` updates an item in place and adds it only where none exists, so a refused write
  keeps the old secret. Every write runs on `Work.inSecrets`, a serial lane, never the main actor: a sync setting and a provider account are shown at once and put back if the write is refused, while a scrobbling account, the AcoustID key and the AudD token show only once written. Plain choices in `UserDefaults` suites named as Android's
  `SharedPreferences` files, with the same keys.

- **The playback speed is a submenu of Now Playing's More menu** (`SpeedMenu`, labelled with the
  reading of the speed chosen, *1.5×*, written by `Pacing.reading` with the locale's decimal mark) and,
  while the speed chosen is not 1×, a reading under the transport beside the sleep countdown
  (`SpeedReading`) that opens the same choices (`SpeedChoices`): the nine `speed_steps()` as an inline
  picker and *Pitch follows the speed*, a toggle, each sent to the zone shown through
  `Library.setSpeed` and `setPitchFollowsSpeed`. `Library.pace` is the snapshot's `Pace` (chosen,
  pitch, heard, held); where `Snapshot.speed_held` names a `SpeedHold` the choices open with the
  sentence saying why (`Pace.heldBecause`: a listening party, a listening test, an output that plays
  the song at its own speed) and the reading speaks it, a choice made then kept for after
  (`mobile.md`'s *Zones*).
- **The loop and the song's bookmarks are a sheet from Now Playing's More menu** (*Loop and
  bookmarks*, `MarksSheet`, raised inside the player by `MarksPresentation` on `Navigation.marks`;
  `mobile.md`'s *An A-B loop and the places kept in a song*) and, while a loop is held, a reading under
  the transport beside the speed's (`LoopReading`, its span, *0:12–0:30*, `Looping.span`) that opens
  it. Its loop section (`LoopSection`) reads the loop (`Looping.reading`), sends *Loop from here* and
  *Loop to here* as `Library.loopFromHere` and `loopToHere` (no moment named, so the ends land where
  the zone is heard, not where a poll a second old drew it), and while one is held offers each end a
  little earlier or later (`LoopNudges`, B's only once set) and *Clear the loop*. *Bookmark this
  moment* is `bookmark_here()` (off for a song played in place, which says it keeps none); each
  bookmark is its time, or *1:23 · Chorus* once named (`Looping.named`), a press seeking to it
  (`Library.jumpTo`), a context menu and a swipe offering *Name* (an alert whose blank name clears it
  back to the time alone, `Looping.nameKept`) and *Forget*; the list is read again after each change.
  **The scrubber draws the loop**: `LoopMarks` lays an accent band from A to B (`Looping.band`, shares
  of the length) over the fill, half seen through, with an edge at each end set (`LoopingTests`).
- **Zones are a sheet from Now Playing's More menu** (`ZonesSheet.swift`, `ZonesPresentation`, raised
  from the root and inside the cover as the sleep timer is; `mobile.md`'s *Zones*): each zone a row
  that shows it, saying what it plays (`ZonePlan.line`), with a context menu of *Hand the song over
  here*, *Rename* and *Remove* (also its swipe; not the first, confirmed), and *Add a zone*. iOS
  holds one route, so a zone is added at the system's device with no route and the footer says the
  zones share that output unless one plays on a renderer (`BLOCKED.md`). Its *Network renderers*
  section is a *Find renderers* toggle (`Library.lookForRenderers`, kept as `renderers` in the
  `library-features` defaults, off by default and applied on the renderers' lane once the player is
  open, after the saved addresses: `Library.restoreRenderers` shows the saved lists at once and
  corrects them by the boundary's answer, and a failed search
  there never fails the opening), counting those found, read every two seconds while it is on,
  the sheet open and the scene out of the background (`readRenderers`), and an *Add a renderer by address* and *Add a receiver by address* button (`RendererAddressSheet`, an
  `AddressKind` apart: a text field, the list added with a swipe to remove; a Google Cast receiver
  takes an address or a host name and its list is kept as `receiver-addresses` beside
  `renderer-addresses`, `cast.md`'s *On the phones*; an iPhone signed for free browses no receiver
  either, so the address is its only way to one; `Library.addRendererAddress` and
  `forgetRendererAddress` keep the list as `renderer-addresses` in the same defaults and add it again
  when the player opens, a free signing's way to a renderer, and reading continues while any is held); each zone's menu has *Play on a renderer* (`RendererPicker`, a
  list of the renderers found with a check on the one the zone plays to) and, on one, *Play on this
  iPhone* (`playZone`), and the row names the renderer before what it plays (`ZonePlan.line`'s
  `on:`). `NSLocalNetworkUsageDescription` names the renderers beside sync. **An iPhone signed for
  free finds none**: the SSDP search is multicast from the library's own socket, which needs the
  `com.apple.developer.networking.multicast` entitlement Apple grants a paid team on request, so it
  is not in `Resonate.entitlements` (a free signing would refuse the profile) and the search is
  expected to be refused (`BLOCKED.md`; not yet seen on a device). `Library.zones` is read when `zone` or `zones_revision`
  moves and every eighth tick while there are several (`ZonesListed`), and after each change the
  sheet makes (`changeZones`); the lock screen reads the snapshot, so it follows the zone shown,
  or the zone heard while the one shown is silent (`ZonesTests`, `ZonesHeardTests`). *What renderers play* (`RendererFormatsSheet`) lists every renderer found and every
  one tried (`Library.renderersLearnt`, read as it opens, `readRenderersLearnt`), with *Try*
  (`learnWhatRendererPlays`, one at a time on `Work.aside`, since a run lasts up to a minute and a half,
  `tryingRenderer` and `rendererHeard` holding the run and the trials heard) and *Forget*
  (`forgetWhatRendererPlays`, on the renderers' lane) (`upnp.md`'s *On the phones*).

- **What can be rebuilt stays out of backups** (`Backup.leaveOutDerived`, at launch and again once the
  player is open): `sync-received`, `sync-staging` (songs other devices send, fetched again) and `download-partials` (bytes a download kept) are
  `isExcludedFromBackup`; the catalog
  itself (favourites, playlists, listens) travels with the device's backup. A song landed from
  another device into the app's own Documents (root `local`) is left out as it is created
  (`Backup.leaveOutLanded`, beside `Folders.fresh` in `landReceived`), since a restore fetches it
  again; one landed in a granted folder is the listener's file in another app's or iCloud's space
  and is left as it is, and so is a song a download or the listener put in Documents. Songs landed
  before this was done carry no mark: nothing tells them from the listener's own.

The views follow Android's screens and wording (`android.md`), with four tabs, Home, Library, Settings
and Search, and a Server page in Settings while a service that plays in place is served (below), as on Android (`Tab(role: .search)`, which iOS sets apart at the trailing edge and turns into the search
field; `Root.search` has its own stack). **Songs is a shelf of the Library tab and the queue is
Now Playing's Up next, neither a tab**: Favourites' *Browse songs* opens the Library on its Songs
shelf (`Navigation.showLibrary`, which closes Now Playing, clears any filter and empties the
Library's stack). The mini
player sits in the tab bar's bottom accessory (`tabViewBottomAccessory(isEnabled:)` from 26.1, enabled by `Library.loaded`, stored and flipped only when something is or stops being loaded so a song change never rebuilds the root view,
so no empty capsule shows with nothing loaded), with previous/play/next (play alone inline), a horizontal swipe to
skip and an upward one that opens Now Playing the moment it passes 40 pt, not on lifting the finger (the drag's start
point marks the swipe that opened, so a cancelled drag leaves nothing to reset); it shows no progress (a bar along the accessory's bottom ran through the title and artist,
since the system fixes the accessory's height, and a ring around the play button was dropped) and no
heart (the song's heart is Now Playing's). **Now Playing builds no AirPlay picker or volume view**: every opening built an
`AVRoutePickerView` in the zoom's first frame and, 600 ms in, an `MPVolumeView` (the first of each in a launch also loading its framework),
so the process keeps one of each (`KeptControls`, built by `PlayerWarmup` from 2 s after launch, one control at a time, 400 ms apart and
each only while no finger is scrolling, since both in one turn held the main thread 61 to 77 ms and one is 17 to 21) and Now Playing borrows them:
`RoutePicker` and `VolumeDriver` are a `KeptControlHost` that adopts the kept control while it is in a window and, leaving,
hands it to another host still in one. **The picker is tinted the worn accent while it routes elsewhere** (`RoutePicker.whileRouted`
into `activeTintColor`, read in the body that draws it so a change of accent reaches the kept control), where the system's own is blue. Inline (the
tab bar minimised on scroll) it measures itself and keeps what fits, the width read as one of three fits (`InlineFit`) so the accessory's animated resizing redraws the player only as a threshold is crossed, never every frame: a 28 pt cover and the play
button always, the title with the artist beneath it from 150 pt, as Apple Music's minimised player draws them, and no next (the capsule beside the search
button is about 220 pt, and the artist line fills what next held), tighter spacing and a
12 pt inset each side, so the square cover clears the capsule's rounded end; the title stays the
accessibility label. **What the placement or the fit changes appears at once** (`transaction(value:)` with no animation on both): the system animates the accessory itself as the Search tab's field widens and the bar collapses, and the contents (artist line, previous, cover size) animating inside it as well made that animation judder. **Previous and next stay in the view inline, drawn at no width and no opacity** (`RidesWithThePlayButton`, in an `HStack` of their own with the play button, so they add no spacing there): inserted as the bar came back from inline, they stood at their final places at once while the system still moved the play button across the widening capsule, and held back from that they were missing for the whole regrowth and popped in after it. Kept, they move with the play button through the regrowth and fade in over `Arrival.animation` from its first frame (at once under Reduce Motion), untappable and hidden from VoiceOver while inline. The artist line, expanded or inline, is `Color.primary` at 60 % opacity, never the
hierarchical `.secondary`: that is drawn vibrant against the accessory's glass, which is not drawn
while Now Playing zooms back into it, so the artist showed only once the zoom ended. The output page holds `AVRoutePickerView`, since iOS owns the route, and draws the session's route,
hardware rate and latency from `Library.routeReading`, which `NowPlaying.reportRoute` reads again on
every route change (a pair of headphones at the same rate included), not from the session in its body.

- **Words a song's lyrics sing are offered as a chip of `SearchHints`** (*Sung in N songs*, `search.sung-in`, a lit `ShelfChip`) leading the row that also holds the search's readings (`SearchReadings`, monospaced capsules on the neutral ground, never glass, since they scroll with the rows), from `LibrarySearch.sung` (`mobile.md`'s *Lyrics*); pressed, it puts its `lyrics:"…"` query in the field.
- **With shuffle on, a song pressed in the Search tab's results plays `Library.allTracks` shuffled from that song**, not the results alone (the results from that song, shuffle on, where it has left the catalog); with it off the results are the queue.
- **Now Playing** is a full-screen cover zoomed out of the mini player's artwork
  (`matchedTransitionSource`, `.zoom`), dismissed by dragging down. **The cover is the page**: on an upright phone with room
  for the controls beneath it (`PlayerCover.bleeds`, `controlsNeed` 440 pt, held by `SleeveTests`), the cover is
  a square the screen's full width from its very top, slightly veiled under the status bar and dissolving at its
  foot into the field (`CoverMask`), with no corner and no shadow, and the title stands on the dissolve. A shorter
  phone, an accessibility text size, a phone on its side and an iPad keep the framed cover (24 pt corner,
  `CoverShadow`, shrunk while paused), smaller at accessibility sizes so the title and scrubber are on the first
  screen. The title is heavy, *Play* is one solid circle in the primary ink with the glyph cut in the system
  background (`CentreOfTheTransport`), and the source, rate, depth and mode are one line under the
  scrubber with no box, each fact isolated where the line mixes directions (`SpecLine.inOrder`). **The cover's band closes it
  wherever the system's own dismissal does not begin**: the zoom's interactive dismissal was not
  begun by a swipe down on the cover's left and right sides, so `LargeArtwork` is a hit shape the
  screen's whole width (its gutter undone) carrying a `simultaneousGesture` that closes the cover
  on letting go of a swipe mostly down, at least `CoverSwipe.closesPast` (80 pt) and flung on to
  `flungPast` (`CoverSwipe.closes`, `MotionTests`). Where the system's dismissal begins it takes the
  touches and the gesture never ends, so the interactive zoom stays where it worked. **A drag on the scrubber or the volume row is the cover's
  when it goes down**: each slider's `DragGesture` is a `simultaneousGesture` (as the lyrics pane's is) and reads its heading
  once it has moved 8 pt (`SliderDrag`, `MotionTests`), letting go of a drag mostly down and committing nothing; as an
  exclusive `.gesture` with no minimum distance, a swipe down that began on either 44 pt band never dismissed the cover.
  **The scrubber lays out at its grabbed height** (16 pt, 9 pt at rest) and its 44 pt touch area is an overlay
  hanging past it above and below: laid out at 44 pt with the bar centred, it stood about
  18 pt of empty band between the titles and the bar.
  Its slider (like the volume row's) commits one seek on
  release, clears a drag the system cancelled through a `@GestureState` flag, and holds the scrubbed value, bar and times, until the clock comes within 1.5 s of it or four seconds pass (a pause and play straight after a seek keep the engine's lane busy and its snapshots late, and a shorter hold let the bar and times fall back to the old position and then jump to the new), the bar's flowed value set to it as the seek is sent and not moved by a reading that has not reached it.
  **The scrubber's bar flows between readings**: each new position read while playing animates
  the bar linearly from where it is shown to where the song will be two readings later (`ProgressFlow.step`,
  `readingsAhead`, in `ResonateLogic` and held by `MotionTests`: the reading plus twice the time since the last,
  that time held within 0.05 to 0.6 s, over twice that time), so it moves at the song's pace and a reading
  landing late (the ordered lane busy behind a skip or a save, the main thread held) finds it still moving;
  aimed one reading ahead, it halted at its target until the late reading came and then caught up; a reading that steps back or moves 1.5 s or more (a seek, a skip), the first after opening,
  the first reading of another song, a drag or held seek, a paused transport and Reduce Motion set
  it at once, and a transport change settles it on the reading in `Flip.animation` (140 ms). **A
  hold on a seek ends with the song** (`onChange` of the playing song's key): a seek sent just before
  a skip held its target for up to four seconds, so the new song showed the old song's place.
  The times stay on the reading. **The fill is a Core Animation layer, never a SwiftUI animation**
  (`ScrubberFill`, `ScrubberFill.swift`): `ScrubberFillView` watches `PlayClock.positionMs` itself
  through `withObservationTracking` while in a window, turns each reading into a `ScrubberCourse`
  (its target and a `ScrubberPace`: snap, linear flow, or the flip's settle), and adds a
  `CABasicAnimation` on the fill's `transform.scale.x` from its presentation value, so the render
  server moves it, `PlayerScrubber`'s body never evaluates on a poll tick, and only the whole-second
  time views (`ScrubberElapsed`, `ScrubberRemaining`) and `ScrubberAccessibility` update once a second.
  Only a new course animates; a fraction moved by a drag, a held seek or a new duration is set at once.
  Animated by SwiftUI, the bar was interpolated on the main thread at every display frame while a song played
  (a whole update and commit at 120 Hz for a bar moving a few pixels a second), and any pause of the main thread
  (a poll landing, a song change) stalled it; a `withAnimation` around it, four times a second, also re-gathered
  the cover's slot under the bar's linear curve and retimed the cover's spring as it resized.
  Repeat cycles off, all, one. The five transport buttons need at least 252 pt at the usual text
  size. Where they do not fit, `TransportRow` puts Shuffle and Repeat together beneath Previous,
  Play and Next. Both rows stay left to right. *Lyrics*, *Zones*, AirPlay and *Up next* are four quiet peers with no glass,
  the open one a solid circle. They grow from at least 44 pt
  only as far as the narrowest column at a fold can hold them with their three gaps
  (`PlayerModeButtons`, held by `LayoutsTests`). Their symbols and the narrow transport's skips and
  play button stop growing at the first accessibility size so all four stay within reach.
  Volume is the system's, drawn as the scrubber is (`VolumeRow`: a
  capsule between the speaker icons in one `HStack`, so nothing can sit off their line): an
  `MPVolumeView` lays its slider out late and again on the first touch, which left it off centre
  until touched. `SystemVolumeLevel` reads `AVAudioSession.outputVolume` (KVO registered and the first read made on `Work.inSession`, the level assigned back on the main actor, a registration that finishes after `stopWatching` invalidated at once; it reads 0 until the session is active, so the driver's slider seeds the level once it has laid out, but only where the session gave no level above 0: a freshly made `MPVolumeView`'s slider holds a stale value for a while, and seeding from it over the session's answer slid the bar from 50 to 40 each time the cover layout came back; a row opens on the last level shown, `lastShown`, not 0)
  and sets the level through the slider of an `MPVolumeView` kept at 1 % opacity behind the capsule
  (`VolumeDriver`, its route button hidden), whose presence also keeps the system's volume HUD away;
  that slider's thumb is an empty image and its tracks clear (`SystemVolumeLevel.hideDrawing`, once it
  is found), since even at 1 % its knob showed as a faint bubble riding the bar. A level heard from
  the session (the volume buttons, Control Centre) moves the fill in 0.25 s (`steppedOutside`);
  a drag, the first reading and the driver's seed set it at once.
  The volume observer starts when the cover has finished opening (`FieldRest.opening`, below)
  or when the listener adjusts the volume.
  The driver (the kept `MPVolumeView`) is mounted 600 ms later, or at the first touch, so it never lands
  inside the zoom: mounted 600 ms after the row appeared, it fell inside the 0.7 s opening and its
  `layoutIfNeeded` and subview search took the main thread there; and `SystemVolumeLevel` reads the session's
  volume only in `watch()`: a `@State` initial value is built on every parent body, and
  `outputVolume` is a call into the audio server.
  The mode row toggles two modes inside the cover: Lyrics (the compact `LyricsPane`) and Up next,
  each shrinking the artwork into a 56 pt header row. **Both are one layout** (`NowPlayingView.layout`):
  only the titles, the pane, the sleep countdown and the volume row come and go, while the scrubber,
  transport and mode row keep their identity and move, so no control crossfades with a
  copy of itself. **The cover is one view moved by a transform**:
  each layout holds an empty slot (`LargeArtwork`, `CompactTitles`) reporting its bounds through
  `CoverSlot` (an anchor preference keyed by `CoverPlace`, so the slot followed is the one the mode
  names; while one layout fades out beside the other both report, and whichever came last in the
  tree won, which left the cover in the header until the fade ended and then jumped it back
  unanimated), and `MovingCover`, in the background behind both, draws the artwork once (its shadow is
  `CoverShadow`, a shadow-only `Canvas` rasterised once at scale 1 behind it and asynchronously
  (`rendersAsynchronously`, so its blur is not drawn on the main thread in the zoom's first frame), never `.shadow` on the
  artwork, which is blurred again on every frame the field behind it moves)
  at the large slot's edge and reaches the slot in force by `scaleEffect` and `offset`, so the spring
  re-lays out and re-measures nothing (two `ArtworkView`s under `matchedGeometryEffect` resized and
  re-measured a live image every frame). The pane or
  list fades in over `Arrival.animation` (150 ms, settling) as the cover starts to shrink (`NowPlayingView.settled`), not once the
  spring has landed, and fades out in 0.12 s as the cover starts to grow back; both are cheap to
  build in the spring's first frame (the lyrics are layers, the queue a window). Lyrics and Up next
  each have their own view identity, so switching between them crossfades the panes over 150 ms
  while the cover stays in its compact slot.
  **A mode change asks 120 Hz for its 0.8 s** (`FrameRateBoost`, a `CADisplayLink` that lets go once
  the time is up), and the field rests on the frame it shows while the cover moves
  (`BackdropView(resting:)`, `.dormant`, so the renderer's capped step carries on without a jump)
  until the spring is removed (`completionCriteria: .removed`; logically complete ends while the
  bounce still moves, and the field woke under it):
  left to the system, the spring ran at its default rate, and the field redrawing under the moving
  glass took the frames it needed. **The opening zoom is held the same way, until the zoom has ended**:
  the cover asks 120 Hz and the field rests on its opening frame (the placeholder, *The backdrop*)
  for at least 0.7 s (`NowPlayingView.openedWithin`) and then until the presentation has finished,
  which `PresentationProbe` hears (a `UIViewControllerRepresentable` whose controller's
  `viewDidAppear` the cover's transition ends with, `FieldRest.presentedFully`), at most
  `openedAtMost` (1.4 s) should it never call; the field flowing at 120 fps under the zooming glass,
  titles and cover held the whole transition below the display's rate, and a fixed 0.7 s woke it
  under a zoom that ran longer. During the opening the field uses its remembered palette or the
  accent. It starts sampling the cover, taking up a late Metal pipeline and subscribing to loudness
  once the opening ends. The AirPlay slot shows a static glyph until the same point, when the kept
  picker attaches to the window. The probe's `viewWillDisappear` rests the field again as the cover begins
  to close (`dismissalBegan`, `FieldRest.closing`, 120 Hz for `closesWithin`), and a dismissal
  given up calls `viewDidAppear` again, which wakes it. The 120 Hz is asked as
  `Navigation.nowPlaying` turns true (its `didSet`), so the zoom's first frames have it, not only once the view's
  task starts. **The cover is decoded at its own size before the opening**: `NowPlayingOpening.prepare`, at each
  song change and each time the scene becomes active, decodes the playing song's cover at the bucket the large cover last
  measured (`coverMeasured`), or before any opening has measured one at the bucket the key window's
  narrower side less the player's gutters fits (`estimatedBucket`), and keeps it as `ShownArtwork`.
  It decodes the cover alongside the backdrop preparation, so waiting for the small palette sample
  and Metal placeholder does not hold up the larger cover. The opening can draw the sharp cover
  from its first frame, since swapping up from the mini player's small picture can decode and upload
  the larger one partway through the zoom. **The rest is
  read where it is used**: `NowPlayingField` reads `FieldRest` (opening, reshaping, closing,
  tucking), and the volume and mode rows read only its opening flag. The field and controls can
  wake without re-evaluating Now Playing's body and bar,
  as two `@State` flags of `NowPlayingView` did, in the zoom's last frames and the spring's.
  **Every other Now Playing motion asks 120 Hz for its length too**: a song's handover with its slot's settle
  (`MovingCover.handedOverWithin`), the pause's spring on the cover (`restedWithin`), a grab of the scrubber or
  the volume row and a volume step heard from outside, none under Reduce Motion or with the scene away;
  SwiftUI's animations otherwise ran at the system's default rate beside the field's 120.
  **The bar at the top is the cover's own, never a navigation bar** (`PlayerBar` in a `safeAreaBar`:
  *Close* on a glass circle, *Share* and *More* on one glass capsule, 44 pt, clear of an iPad window's
  controls through `containerCornerOffset`, with the status banner beneath). The cover held a
  `NavigationStack` only for three toolbar buttons, and each opening built the navigation controller and
  bridged the items, the whole More menu with them, in the zoom's first frame: about 54 ms of the 114 ms
  the main thread was held, measured on a device, and more at each mode change and close.
  **The bar holds no closure and no song**: `CloseNowPlaying`, `SharePlayingSong` and
  `PlayerMoreMenu(songPages:asks:width:)` (its sheet, alert and
  dialog asked through `PlayerAsks`, an observable `NowPlayingView` keeps) compare equal across bodies, so a mode
  change, a field waking or a song change rebuilds no bar button and no `UIMenu`; closures made in each body made SwiftUI
  build the More menu again in the first frame of every spring, and a menu handed the song was built again in the
  first frame of every handover. The menu takes only whether the playing song has pages of its own (loaded and not
  served), and its actions, like the share button's, read `Library.playingTrack` when chosen. Sleep,
  equaliser, visualizer and output sit in the More menu; no tab's toolbar carries the sleep timer
  (Settings has its row). At accessibility text sizes the layout scrolls (*Orientation and iPad*).
- **A song change hands the cover and the words over, as the desktop does** (`motion.md`'s *The
  song change*): one pace for both, `Handover.animation` (280 ms, smoothstep), and nothing slides.
  `ArtworkView(handsOver: true)` (Now Playing's `MovingCover` and the mini player) keeps the leaving
  song's picture opaque beneath (`leaving`) while the arriving one fades in over it, a new face
  keyed and lifted above the last (`face`), so the crossfade never dips toward the placeholder.
  **Every picture is cropped to the view's own frame**: the pictures are overlays on the
  placeholder's rectangle, clipped with it (`ArtworkClip`), never children of a `ZStack`, since the
  decoder keeps a cover's own shape and a `scaledToFill` picture in a stack widened the stack past
  its square, so a cover not square drew wide, and the leaving one held it wide until the handover
  ended and then snapped back; the
  leaving picture stays until the arriving one is decoded, and is dropped when the latest handover
  completes. A song with no picture fades to the placeholder. Only a picture of another song hands
  over (`pictured`): a larger bucket of the same song swaps in place. The titles (`PlayerTitles`,
  `CompactTitles`, the mini player's) crossfade in place as a content transition
  (`contentTransition(.opacity)` under the handover's implicit animation), never as two copies keyed
  by song in a `ZStack`: the stack took the taller of the two, so a title of two lines moved the
  layout once as the crossfade began and again as the leaving words went, and the cover jumped
  with its slot each time. The one move a new title's height makes is animated with the cover,
  whose offset and scale take the handover's animation when the song changes (`MovingCover`).
  The titles take the height they need (a two-line title, an album line only where the song has
  one), so the large cover moves with a song whose titles are taller or shorter, in the handover.
  **A slot that moves with no animation of its own is followed in 0.25 s**
  (`MovingCover.settlesOnItsSlot`, a `transaction(value: slot)` that fills in only an empty
  animation): rows a mode change removes also hold their space until they fade, and the cover
  reached the slot laid out with them, then jumped as they went.
  **The motion vocabulary is the desktop's** (`ResonateLogic/Motion.swift`, `MotionTests`): `MotionSpan`
  (`arrivesOver` 150 ms, `flipsOver` 140 ms, `handsOver` 280 ms) and `MotionCurve` (`settling`, a
  cubic ease-out, and `smooth`, smoothstep, each a cubic Bezier proved equal to its closed form),
  which `Handover`, `Arrival` and `Flip` (`Appearance.swift`) turn into animations, so no Now
  Playing view names a duration or curve of its own beyond the cover's springs and the bar's
  linear flow. `MotionRendering.of(kind, reduceMotion:, sceneActive:)` is the one rule for what
  Reduce Motion and an inactive scene turn a motion into: the song handover, a flip and the bar's
  flow are instant under Reduce Motion, an arrival (the pane or the first picture) keeps its fade
  (opacity is not movement), and nothing animates while the scene is away. `SongChange` decides
  whether a key change hands over: the key is the song's (`Track.pictureKey`, its id, or the uri
  of a served row), so a pause, a favourite, an art revision or a redraw of the same song never
  re-animates, and a skip hands over the same way whichever way it goes: **the handover is not
  directed**, as the desktop's is not (nothing slides). The play and pause symbol replaces under
  `Flip.animation` (`contentTransition(.symbolEffect(.replace))` plays only inside an animation, so
  it did not play without one), the shuffle and repeat marks, ink and dot flip in it, the repeat glyph
  replaces, and the heart replaces only on a tap (an animation around `setFavourite`, never keyed on
  the value, which a song change flips) and bounces only when newly favoured.
  **The titles hold the tallest height seen at their width** (`HeldHeight`, a `PlayerTitles`
  minimum height measured under the available width, reset when the width moves, as a turn of the
  phone does): a two-line title or an album line shifted the scrubber and transport by half the
  difference on every song change while only the cover glided; the block now grows once for the
  tallest song and then stays. The words and the heart are measured and held as one row and sit at
  the block's foot, against the scrubber, so the held room falls between the cover and the words;
  held at the top, a song shorter than the tallest left a gap above the bar and the heart floated
  in the middle of the block.
  **The quality line is the signal path once one is open** (`QualityLine`, `Library.signalPath`,
  `mobile.md`'s *The signal path*): the source and the mode (`SignalWords.compact`, *FLAC · 44.1 kHz
  · 16-bit · Bit-perfect*) beside the route's symbol (`SignalWords.symbol`), spoken with the route
  (`SignalWords.described`), a button opening `SignalPathSheet` (*Source*, *Processing* in the
  chain's order with what a resample, remix or dither went from and to, a remix through a fold
  naming the fold between, *stereo to mono to stereo*, `signal.from-through-to`, and a balance stage
  naming each active adjustment through `SignalWords.balanceDetail`, *Output*: the route's name,
  the negotiated format and the mode with a sentence of what it means), which reads the library so
  it moves while open. The words are `ResonateLogic`'s `SignalWords` over the `signal.*` strings
  (`SignalWordsTests`). The route is described to the boundary by `NowPlaying.report` with every
  route reading (`RouteReading.described`: the first output, device 0, its `RouteKind` from the port
  type, `RouteReading.kind`), so a pair of headphones, a USB DAC, AirPlay or Bluetooth taken up
  names itself on the next snapshot.
  **Before a path is open the quality line holds the last output rate** (`QualityLine.lastOutput`) while the engine reads
  none: between songs there is no stream until the next row binds, and the line lost its *Output*
  part, drew unshrunk and shrank back once the rate returned. The backdrop keeps its own 1.2 s palette crossfade. Under Reduce
  Motion the song swaps at once.
- **The queue** (Now Playing's Up next, `UpNextList`) opens on what plays next, never on the song playing, which the
  titles above the list already show, so it is not said twice; History is above, reached by scrolling up and drawn faded, then *Playing next* (the rows the
  engine's `Queued::next` holds, `Snapshot.next_first`/`next_count`) and *Continue playing* (*Up
  next* where nothing was asked to play next), as the desktop's four parts (`QueueParts`), each headed by a row of its own
  (`QueueHeading`), never a `Section` header, which a plain list pins under a square blur that
  banded the player's list as it scrolled; it scrolls back to the first heading past History (`aheadRowId`) whenever the song
  changes. **The player's list is a window around the playing row** (`QueueParts`' `heardAtMost` 50
  and `aheadAtMost` 200 at first), each end a row that counts the rest and shows 200 more when
  tapped (`QueueSections.widenedBy`): a whole library queued from Songs is thousands of rows, and a
  `List` holding them all set every one up and scrolled past the whole history to the playing row on
  the main thread, so the pane came in a beat after the cover landed (and, built earlier, swallowed
  taps); widened on asking, a song change re-sections what was asked for, never a whole library; rows are told
  they do not play (`BareTrackRow`'s `current`) rather than each reading `currentQueueId`, and the list
  scrolls to that heading only while it is on screen. In the player the list takes the full width
  (the player's gutter undone), since its rows carry their own insets; empty, it says so.
  Rows reorder with `onMove` (SwiftUI's convention, which `move_in_queue` takes as is) and swipe to
  remove by queue id. **Playing next and Continue playing are one drag domain** (`joinedRows`: one
  `ForEach` of the asked rows, a non-movable *Continue playing* heading and the rest;
  `RowMoves.joined` maps the shown offsets back to queue places), because `move_rows` decides from
  the row before the landing whether a moved row is asked or in order, so a row dropped among the
  asked rows is asked and one dropped after the heading's first song is in order; a row dropped
  directly at either side of the heading lands after the last asked row and so is asked. A row
  outside the asked ones also offers *Move to Playing next* in its context menu (`NextPlacement`,
  not offered for the row already first after them); the player's More menu holds a *Queue* section while the queue holds a row (read from `Library.queueShape`, so an edit that keeps the queue's shape rebuilds no menu):
  *Save queue as playlist* and *Clear queue* (confirmed; it keeps the playing row), a submenu as *Sound and output* (output, zones, equaliser, visualizer) is.
  **A song's context menu is grouped by what an entry does** (`TrackMenu`, the queue's and a playlist's rows sharing its parts): the queue, then keeping it (`SongKeeping`: favourite, playlist, share),
  then `SongPages`: its album and artist, *About this song* (details, lyrics, analysis, tags, *Clear and fetch again*) and its versions as submenus, and last what selects or removes it (`SongRemoval`, a submenu where it may go from every device). Play next and Add to queue are a
  song row's leading swipe and context-menu actions, and for a whole collection its toolbar's
  `CollectionMenu` (`CollectionQueueActions`: Play next, Add to queue, Add to playlist; inside the
  playlist's own options menu on a playlist).
- **A collection page is led by its cover** (`Sleeve.swift`, its arithmetic in `ResonateLogic`'s
  `Sleeve.swift`, held by `SleeveTests`). `CollectionHeader`, `ServedHeader`, a mix, a playlist and
  Favourites all draw one `SleeveHeader`: the cover across the whole width from the top of the screen,
  dissolving at its foot (`SleeveFade`, `Dissolving`) into the still ground drawn from it
  (`BackdropView(moving: false)`), then the title (`headline(for:)`, heavy and tight, a size down past 24
  letters and another past 48, `HeadlineScale`), who it is by (a link to the artist on an album), the year,
  count and length in one quiet line, and the shared format in the `spec()` style. *Favourites* searches in a field of its own under the header (`PageSearchField`), absent with none, since the
  system's would lie across the cover. A song with no
  cover gives its page a neutral ground and the collection's initial, set large (`ArtworkStandIn`). The words
  start only where the cover has gone. Where the width is regular or the height compact the cover stands beside
  the words (`SleeveShape.beside`, laid out by `SleeveArrangement`), and accessibility text sizes take a
  shorter cover. Pulled down, the cover grows from its foot. `SleevePage` runs the page under the bars, hides
  the scroll edge effect until the headline reaches the bar, so it never slides sharp under the bar's buttons, and draws
  the title in the bar once the headline is wholly under it (`SleeveTitlePlace`, held by `SleeveTests`).
- **One primary action a page** (`PlaybackButtons`): *Play* is the accent capsule (`PrimaryAction`, its symbol
  and words separate views, since a `Label`'s icon in a list row takes the list's tint), *Shuffle* a neutral
  circle beside it (`RoundAction`), stacked where the words need the width.
- **Text on a cover-drawn ground is legible whatever the cover**: a still page's tone is
  `BackdropTone.page` (pale and low in colour in light, deep in dark), quiet words are `Color.quiet`
  (primary at `QuietInk.strength`, more under Increase Contrast) and never the hierarchical `.secondary`,
  and `quietWordsAreLegibleOnEveryCoverDrawnPage` holds them at 4.5:1 at both ends of the tone. The playing
  row's title, bars and heart are the primary ink there (`coverGround` in the environment) and the accent on
  a neutral page.
- **Rows are dense and unboxed**: a song row is a 46 pt cover (`Measure.songCover`), two lines and the length
  at the trailing edge with 5 pt above and below (`songRowInsets`), no separator. A heart is drawn only on a
  favourite; it is set from the row's swipe, its menu and Now Playing. A section heading on a page led by its
  cover is a row (`SectionTitle` under `sectionTitleRow`), never a pinned `Section` header, which would stop
  under the bars; the whole heading is the link where there is more to see (`SeeAllHeader`,
  `SeeAllPageHeader`), and VoiceOver hears it as a heading.
- A playlist's mosaic picks are kept per playlist and revision (`PlaylistCovers`). An album lists its tracks by disc,
  a *Disc N* heading only where there is more than one, each row numbered with its length at the
  trailing edge and the track's artist beneath only where it is not the album's (`TrackRow`'s `credited`). **The songs of its
  release the album lacks stand greyed at their places** (`mobile.md`'s *The songs an album lacks*):
  `AlbumView` reads `album_songs_not_held` with its songs, and once per opened key asks
  `learn_album_songs`, reading them again where songs landed. `AlbumDisc.of(tracks, notHeld:)`
  (`ResonateLogic`, `AlbumDiscTests`) lays each in by disc and position as an `AlbumRow.notHeld`, a disc
  holding no song yet standing in its order; `NotHeldSongRow` is the number, the title in `.secondary`
  and the length, with `DownloadBadge`: a press downloads it as an online row does, its swipe and menu
  save it for later, and VoiceOver says *Not in your library*. Play, Shuffle, the summary and the shared
  quality read the songs held alone. Offline, or for an album no strict lookup matched, the page is as
  it was. **An artist's page greys in what the discography lacks the same way** (`mobile.md`'s *The releases and songs an artist lacks*): `ArtistView` reads `artist_releases_not_held` and `artist_songs_not_held` with its albums and songs and, once per opened name, asks `learn_artist_discography`, then `learn_artist_songs` and then `learn_artist_covers` each until it answers 0, reading them again after each batch. *Not in your library · N releases* follows the albums, each the release's sleeve (`UnheldSleeve`: `unheld_release_cover` decoded off the main thread at the tile's size and kept in `UnheldSleeves`, 16 MiB, when `ReleaseNotHeld.covered`, at half strength) or a placeholder tile until one arrives or where none was found, with its title in `.secondary`, whose press opens `UnheldReleaseSheet` (it reads the release's songs, offers *Download all N songs* and a `NotHeldSongRow` for each), and *Not in your library · N songs* follows the songs, `NotInYourLibrary.songsShownFirst` of them and *Show all* (`NotInYourLibraryTests`). Play, Shuffle, the summary and the menu read the songs held alone.
- **A failed read is never drawn as empty.** The album and artist pages, the online artist, album
  and release pages and the tag editor show the read's failure with *Try again* (`ReadFailure`)
  instead of "No songs…" or a blank editor (whose Save would overwrite the file's tags), and so does the lyrics pane (`Features.lyricsUnread`: *Lyrics could not be read* with *Try again* and *Add lyrics…*); a
  collection's context-menu action or a mix's Play reports a thrown read rather than saying
  "Nothing in X yet"; *Save all for later* stops at the first chunk that fails and says how many
  were saved.
- **Every album, artist and playlist row acts on the whole collection** (`collectionActions`, a
  `CollectionSource`): a context menu with Play, Shuffle, Play next, Add to queue, Add to playlist
  and an album's Go to artist, and the song row's leading Play next / Add to queue swipe, its songs
  read on `Work.aside` when the action is chosen (`album_tracks`, `artist_tracks`, every page
  of the playlist through `Library.everyPage`, as its page reads them). Lists, search results, shelves and the artist page's albums all carry it.
- **One row per kind**: a collection is a `CollectionRow` (lit title, optional chevron) and a song a
  `TrackRow` (lit by `query` in search results, `showsAlbum` on an artist page) wherever listed, so a
  search result swipes, marks the playing song and is felt as a list row is; only its `PlayableTrack` (the title's weight and colour, the playing mark) reads `Library.isPlaying` (that song's own `PlayingFlag`), so a song change redraws only the leaving and arriving rows and not their lit subtitles or any other row; every artwork edge is a
  `@ScaledMetric`.
- **A song's row has one static shape**: a `TrackRow` is a `BareTrackRow` under `StandardTrackMenus`, and whether
  songs are being selected is read inside the row's `ZStack`, its swipe actions and its menu, never by an `if` around
  the row. A `List` counts the rows a `ForEach` makes, and a row whose body is a branch makes it build every row
  the window holds (300) to count them: coming back to Songs held the main thread 97 to 99 ms and holds it
  73 to 74. A row with a menu and swipes of its own (the queue's, a playlist's) takes `BareTrackRow`, whose only
  swipe is the leading one.
- **Find another version** is in `SongPages` beside *Share link* (`Navigation.findVersions`,
  presented by the root as `VersionsSheet` and held until Now Playing closes, as the tag editor is):
  `Features.versionSearches` reads the searches and whether a version is chosen,
  `Features.findVersions` asks `find_versions` through `serverAnswer` (the served accounts bound),
  and a version chosen is `chooseVersion` (`choose_version` through `serverAnswer`, then `Library.play`
  of the song, which the boundary swaps for its version; a served version, drawn with a download
  symbol, answers a `download` that `downloadVersions` queues, and nothing plays until it lands);
  *Play your own copy again* is `forgetVersionChosen` (`mobile.md`'s *Another version of a song*).
  **`SongPages` offers *Variants*** where `Features.withVariants` holds the song (`songs_with_variants`,
  read again after every catalog read and every choice, `rereadVariants`), opening `VariantsSheet`
  through `Navigation.chooseVariant` (held until Now Playing closes, as above): the original and each
  variant, the default checked, a row pressed being `chooseVariant` (`choose_variant`).
- **One song menu everywhere a song is listed** (`SongPages`: *Song details*, *Share link*, *Find another version*, *Edit
  tags* where writable, *Lyrics*, *Analyse*, *Go to album*, *Go to artist*): `TrackMenu` carries it
  under its queue, favourite and playlist sections, a queue row (`QueueRow`) under its favourite and
  playlist entries with *Remove from queue* last (no Play next or Add to queue, which would only copy
  the row), a playlist row (`PlaylistRow`) under its own queue, favourite and *Add to another
  playlist* entries with *Move up*, *Move down* and *Remove from playlist* last. Now Playing's
  titles (song, artist, album) are menus of `SongDestinations` alone, *Go to album* and *Go to
  artist* (a song with neither is plain text), since its *More* menu carries the song's details,
  share and analysis, and the Inspector its tag editing. The Inspector's actions
  add *Edit tags*, *Go to album* and *Go to artist*. **The tag editor opens after Now Playing
  closes** (`Navigation.editTags`): asked inside the cover, it is held (`taggingAfterPlayer`), the
  cover dismissed, and the root's sheet presented from the cover's `onDismiss`
  (`Navigation.playerClosed`), since the root cannot present over the full-screen cover.
  **No row holds a sheet or a haptic**: *Add to playlist* from a song, queue, playlist or collection
  row sets `Navigation.addingToPlaylist`, presented by one `PlaylistPickerHost` on the root and one
  on Now Playing (whichever is in front, as `DeleteSongsConfirmation` is), and Play next, Add to
  queue and a heart are felt through `Navigation.feelQueued` and `feelHeart`, played by the host's
  `FeltFeedback`; a sheet and two `sensoryFeedback`s per row were set up for every row a fast scroll made.
  A mix card's Play (`feelQueued`), a served song's star (`feelHeart`) and an online row's download landing
  (`feelLanded`, from an `onChange` that fires only as the song becomes held) are felt the same way.
- **Download progress wakes only what shows it** (`DownloadQueue`): the poll reads every job in
  flight and writes `jobs` once a tick, only where it moved (1 s apart while the scene is away), the
  downloads page and its summaries read `jobs`, the toolbar button reads `activeCount`, and a song's
  row reads its own `DownloadStandingFlag` (the standing and the finished song, made as a row first
  asks, as `FavouriteFlag` is), which a change sets only for the songs whose job or held-ness moved
  (`DownloadStandingRead.songsMoved`, the latest job found by `latestJob`), so a download moving does
  not rebuild every online and *Not in your library* row. The background task's progress is told at
  most once a second unless a song settles. An online row matches the library again when the
  catalog's size moves, not at every catalog read. A job row's buttons (*Cancel*, *Play*, *Go to
  album*, *Try again*, `DownloadJobRow`) are `.bordered`, never `.glass`: glass is for controls over
  the content, and three or four glass surfaces a row in a scrolling list of hundreds (*Download all
  missing*) were each composited again on every scrolled frame.
- **A finished download refreshes the library once for a run of them** (`DownloadQueue.landed`
  sets `landedSince` and starts one `settleLandings` task, which loops until no song landed during
  its refresh), so *Download all missing* of N songs reads the catalog and rebuilds the search index
  a few times, not N, as `landReceived` does once a batch.
- **A destination already on top of a stack is not pushed again** (`Navigation.open` switches the tab and returns), so *Go to album* from Now Playing on that album or *More › Equaliser* twice never leaves a copy for Back to land on.
- **The tab and every stack outlive the process** (`NavigationKeeper`, behind the `TabView`): the
  selected tab and each tab's path are `KeptNavigation` (`Root` and `Destination` are `Codable`, `ResonateLogic`'s, *Settings*),
  JSON in the scene's `@SceneStorage("navigation")`, written on every change once restored. They are
  restored on the root's first appearance, so the page shows from the first frame, and then checked
  once the player is open and the whole catalog read (`Library.wholeCatalog`): a song page whose id
  the catalog no longer holds, an album `album(key)` no longer finds, an artist with no songs or a
  playlist gone (`Library.gone`, on `Work.aside`) cuts its stack at that page, since every page above
  it was reached through it. A failed read cuts nothing: a catalog read that fails resumes `wholeCatalog`'s waiters with nothing cut. Now Playing and the sheets are not kept.
- **Home is the first tab and the one a launch opens** (`Root.home`, `HomeView` in `HomeViews.swift`), a
  listening feed that repeats nothing the Library tab holds: a title greeting by the hour
  (`HomeGreeting.of`, `ResonateLogic`, held by `HomeTests`, read again on appearing and coming
  forward), then:
  - **The lead** (`HomeLead`): the song loaded, playing or where it was left, as a collection page's sleeve,
    its cover dissolving into the page's ground, with *Playing now* or *Where you left off*, the title (three
    lines at most, opening Now Playing), the artist and one button, *Resume* or *Pause*. With nothing loaded it
    is the album heard last with *Play* and *Shuffle*. With neither, the page has no cover and is titled by the
    greeting; under a lead the greeting is the bar's title once the cover has scrolled past (`HomeGround`).
  - ***Jump back in*** (`HomeJumpBackIn`): the albums heard last as a `Shelf` of 124 pt covers over the title
    and artist (`CoverWords`), absent with none. The albums are worked out in
    `ResonateLogic` (`JumpBackIn.albums`, `JumpBackInTests`) from one page of `filtered_tracks` of
    the songs heard, newest first (`JumpBackIn.heardLately`, a hundred rows), each album standing
    once at its song heard last and keyed by `album_key`, never from the whole catalog. A cover opens
    its album and carries the album's `collectionActions`.
  - ***Made for you*** (`HomeMixes`): up to twelve lists of the *Made for you*, *Rediscover* and *From
    your listening* shelves (`Suggestions.home`), as cards on a shelf, their covers from
    `OfferedMixes.covers`, which the Suggestions page shares. The two *Yours* mixes stay on the
    Suggestions page, since *Recently played* and *Your favourites* would repeat the tiles above. A
    card's cover and its words each open the mix, the words being the one button VoiceOver hears, and
    its play button stays apart. On Home and in Suggestions the mix shares Recently added's
    44 pt glass `CardPlayButton` over the cover, leaving the full width for the name and reason.
    It sits at the trailing foot, or at the top on a mosaic without covers to clear the name drawn
    at its foot. *See all* is `Destination.suggestions`.
  - ***Recently added*** (`HomeRecentlyAdded`): `albums(order: .added)`, twelve, as a carousel of 200 pt
    covers, scaled and held to 260 pt, that comes to rest on a cover (`HomeCarousel`:
    `scrollTargetBehavior(.viewAligned)`), the title and the artist and year beneath each and a glass
    play button at the cover's foot (`PlayCollectionButton`, which reads the album's songs when
    pressed). No caption is laid over a cover: that takes a scrim, and no surface here is a gradient.
  - ***Artists you play*** (`HomePlayedArtists`): the artists `listening_detail` of all time ranks, so
    only those with a counted play, each a circle of its most played song's cover (`most_played_by`)
    over its name and its plays.
  - ***Browse*** (`LibraryPlaces`, the Search tab's too): Favourites, Recently added, Most played, Never heard,
    High resolution and Saved for later as tiles two across (`PlaceTiles.swift`: `TileGrid`, `PlaceTile` on
    `tileGround`), each a symbol over a name with the cover of a song from the place dissolving into the tile
    from its trailing edge, mirrored in a right-to-left language. The covers are read with the feed
    (`HomeFeed.placeCovers`), a different song for each place where there is one (`PlaceCovers`, held by
    `PlaceCoversTests`), and *Favourites* takes its first song's; a place with no cover shows its own symbol large and faint.
  - ***Your playlists*** (`PlaylistShelf`, twelve in `Library.playlistOrder`, or one *New playlist* row
    where there are none), ***Your listening*** (below), and at the foot *Listen together*: *Listening party* and *Remote control* (pairing and sync) as two
    `TogetherTile`s, then the reachable paired devices opening their remote controls directly, and available handoffs.

  **A *See all* naming a
  kind opens the Library tab on that shelf in the order the shelf showed** (`Navigation.showLibrary`:
  Albums by *Recently added*, Artists by *Most played*, Playlists), a tab switch rather than a push.
  An empty catalog shows `EmptyLibrary`, the mark and *Choose music folder*, then playlists where
  there are any, devices and parties. Home's pages push onto its own stack.
- **Home's feed is one read, kept for the process** (`HomeFeed`, `Features.home`; `HomeFeedReading` in
  the page's background, so the page's body reads no trigger). `read` asks `catalog_revision()` and
  returns where the revision and the day are those last read (`HomeMoment`, `HomeMomentTests`); else
  three reads run together on `Work.onScreen` (the heard page with the recent albums; the offered
  mixes; the statistics, the listening detail and the artists' covers) and each part is assigned only
  where it differs. One read runs at a time, and an ask meanwhile is owed once and waits for it, so a pull to refresh
  ends when its read does. **A counted play moves
  the revision but not `catalogEpoch`** (a `Track` carries no plays), so the catalog's epoch alone
  never refreshed what was heard: the feed is asked on appearing and whenever `collectionGeneration`
  or `catalogEpoch` moves (`CatalogReading`), on coming forward after `.background` and when Now
  Playing closes while Home is the page showing, and by pull to refresh, which reads whatever the
  moment says. A part that failed leaves the moment unset, so the next ask reads again.
- **Home's *Your listening* is a glance at the last seven days**, drawn as one card on the tiles' ground (`tileGround`; `HomeListeningGlance`, `ListeningGlanceViews.swift`; its words and sums in `ResonateLogic`'s `ListeningGlance`, held by `HomeTests`), under a *See all* header, and the whole card opens `Destination.statistics` (a `NavigationLink` in a horizontal `ScrollView` with scrolling disabled, so the list draws it no chevron). Brief durations (`ListenedTime.brief`, shared with Statistics) use compact `15h 10m`, `15h` (on whole hours or from 100 hours) and `10m` with no space before the unit. The card reads from one figure down: the time listened with *Last 7 days* beside it on one line, its pace a day (over the days since the first play, seven at most) and how it moved against the seven days before (`ListeningTrend`: steady within 5 %, the percentage, *more than double* past 100 %, nothing with no week before), then seven capsules (`ListeningWeek`, drawn in SwiftUI with no axis and no average rule) for the days ending today, each filled from the foot of a faint track, today's in the accent and bold in the weekday letters, the others the accent faded (more strongly drawn under Increase Contrast), an empty day its track alone; then up to three facts in one row (all four, stacked, at accessibility text sizes), each its figure over its caption with no symbol beside it: the run of days ending today or yesterday (from two), the weekday heard most (from seven days heard), the time and plays in all and the songs heard of the library's. With nothing heard these seven days the card leads with the all-time figure and says when a song was last heard, with no chart. With no counted play at all it says *No plays yet* and how a play counts, over seven empty tracks and no facts. It draws one column on a phone and at accessibility text sizes and the words beside the chart where the width is regular (`ListeningGlanceArrangement`), and the chart's own letters stop growing at the first accessibility size. To VoiceOver the card is one element speaking every figure as sentences (`ListeningGlance.spoken`), since the bars need no second reading there; the Statistics page steps through them. The glance is `HomeFeed.glance`, read with the feed (above) from an all-time `statistics` and `listening_detail` of its own, never through the Statistics page's `loadStatistics`, so a period picked there never reads as all time on Home and Home's read never resets it; until the first read lands the card is redacted and says it is reading. A day ending with the app open in the foreground is seen at the feed's next read, whose moment holds the day. The all-time first song and album are the Statistics page's, which leads with them.
- **The Playlists shelf is one grid of covers led by *Favourites*** (`LibraryPlaylists`): its tile is
  `ShelfTile` lit, the heart in `Color.wornInk` on the solid accent, so it reads as a cover beside the
  playlists' mosaics, with its count in a view of its own (`FavouritesEntry`, so a heart never rebuilds
  the shelf). With no playlist yet a *New playlist* tile stands beside it and opens the name alert, in
  place of an empty-page message under two cards. *Party* is one row at the foot (`PartyRow`, on
  `tileGround`, in neutral ink). At accessibility text sizes each is a row (`PlaylistsEntry`). A search
  shows the playlists it matches alone.
- **The Library's top is one composed header, two lines and no navigation bar** (`LibraryHeader.swift`,
  drawn by `LibraryView`; `LibraryShelf`, `ResonateLogic`, held by `LibraryShelvesTests`, and
  `Navigation.libraryShelf` the shelf chosen).
  - **The first line is the selector and the title at once** (`LibraryMasthead`, `ShelfWords`, in a
    `safeAreaBar`): the four shelves named in heavy type, the chosen one in the primary ink and the rest
    quiet, spread across the width, a size smaller where a language needs it and scrolling sideways where even
    that does not fit or at accessibility text sizes. No *Library* title repeats the tab bar and no capsule
    says a second time what the words say. It is a tab bar to VoiceOver with the chosen name selected. It never
    moves or changes height, so changing shelf moves nothing, and it stands on the page's own ground,
    since quiet names over passing covers could not be read; the scroll edge effect is off under it. On a
    plain page that ground is the page's colour drawn behind the names (`MastheadGround`); over a themed
    background nothing is drawn, for any fill or material there reads as a grey slab with a hard edge
    against the field: the rows are masked away instead, fading over the 12 points under the names
    (`RowsFadeBelowMasthead`), and the band is clipped where it would ride up behind them
    (`OpenBelowMasthead`), so the field runs unbroken to the top of the screen.
  - **The second is the band** (`LibraryBand`): what the shelf plays or makes at the leading edge
    (`LibraryLead`: *Play* on the accent and *Shuffle* on Songs, *New playlist* on Playlists, nothing on the
    others), what it holds (`LibraryFacts`: the count, and the length under it on Songs,
    `Library.tracksLengthMs` summed where the list is read, never in a body), and one glass capsule of three
    in the same places on every shelf (`LibraryTools`): search, arrange, more. Arrange is the shelf's own: the
    filter and sort menu on Songs, tinted while a part is set (`FilterMenu` with `includingOrder`), the order on
    the others (`CollectionOrderMenu`, `PlaylistOrderMenu`). *More* (`LibraryMoreMenu`) holds what is
    used seldom: *Select songs*, grid or list, undoing a playlist edit and followed profiles, then on every
    shelf adding a folder, rescanning or stopping, the party and Library tools (`LibraryMenuItems`, Home's
    menu too). An empty catalog keeps *More* alone. Accessibility text sizes put the count on a line of its own.
  - **The band rides away with the rows and comes back on a scroll up** (*Search*, below); floating over the
    rows it leaves out the count (`LibrarySearchReveal.floating`), which has no ground of its own there.
  - **Search takes the band's place**: the field across the whole width with *Cancel*, focused at once, the
    shelf's name in its prompt, so the names above stay the scope and nothing else moves.
  - **Selecting takes both lines** (`SelectionMasthead`): the first counts the songs chosen beside *Done*, the
    second offers *Select all*, on an iPad's split view too, which otherwise draws no names.
  - **A page pushed on this stack is titled inline** (`RootStack`): the root hides its bar, and a page left to
    inherit its title's mode from it could draw the large title over its first rows.
  - The parts of a filter stand as tokens under the band, each clearing itself, with *Clear* (`FilterChips`).

  Each shelf is its own scroll view, swapped on a choice, so the tab bar still minimises and a song row keeps
  its swipes, neither of which a sideways pager leaves standing. On an empty catalog Songs, Albums and Artists
  draw `EmptyLibrary` while the names and Playlists stay, since playlists arrive from other devices before any
  folder is granted.
  - **Songs** (`LibrarySongs`, `SongsBrowsed`): the windowed rows (*Browsing*, below).
  - **Albums** (`LibraryAlbums`): a grid or rows (`AlbumsLayout`, kept as `albums-as-rows` in
    `library-features`, `Features.showAlbums`). The grid (`AlbumGrid`, `AlbumCell`) is adaptive columns at
    least 150 pt wide, two on a phone, each a square cover over the title and the artist and year
    (`AlbumHit.byline`, *Various artists* for a gathered album); the rows (`AlbumRows`) keep the
    letters and the section index. Accessibility text sizes draw the rows and no choice.
  - **Artists** (`LibraryArtists`, `ArtistRows`): circle rows under their letters with the system's section
    index. **A letter is a row leading its section** (`ShelfLetter`), never a pinned header, which slid over
    the portraits; no room between sections and no disclosure chevron (`listSectionSpacing(0)`,
    `navigationLinkIndicatorVisibility`), since the chevrons ran under the section index.
  - **Playlists** (`LibraryPlaylists`): a grid of `PlaylistCard`s as wide as Albums' (the
    mosaic, the name, and *Shared*, *Followed* or *Saved search* before the count), rows
    (`PlaylistShelfRow`) at accessibility text sizes. **Creating and importing a playlist live on this shelf
    alone** (*Create playlist*, *Import playlist file*, *Paste a link*); the alerts and the importer are the
    shelf's, asked through `LibraryAsks`.

  **Albums and artists are ordered apart** (`Library.albumOrder`, `artistOrder`, either reloading
  both lists in one read), so Home's *See all* lands on the order its shelf showed. A list not yet
  read shows a spinner and a failed read `ReadFailure` (`ShelfStanding`, `Library.collectionsRead`,
  `collectionsUnread`), never *No albums yet*. **Every sort menu is a
  `Button` per order** (`OrderOption`, a `Label` with the order's symbol and a checkmark in its place
  on the chosen one, `isSelected` to VoiceOver), never a `Picker`, which doubled *Sort by* and drew
  no icons; *Descending* is a `Toggle` in a `Section` of its own (`DescendingOption`), and choosing
  the order held does not flip it as Android's does, a checked row that silently reverses being
  nothing VoiceOver can tell. **Playlists
  sorts too** (`PlaylistOrderMenu` over `Library.playlistOrder`, a `PlaylistOrder` read in Swift
  since a `MusicPlaylist` carries no plays or added time): *Name* as the catalog gives it, *Recently
  added* by id, newest first, and *Most songs*. **Favourites sorts
  too** (`SongOrderMenu`, the Songs shelf's orders and *Descending*, in its toolbar): newest added first is
  `favouriteTracks` as kept, and any other `Library.favouritesOrder` (a `SongOrdering`, kept for the
  session) is read in Rust (`filtered_tracks` of the favourites alone, `SongOrdering.favourites`) on
  `Work.onScreen`, keyed by `favouriteEpoch` and the order, never sorted in Swift; its search
  matches in the order shown. **A shelf of cards builds the cards on screen** (`Shelf`,
  `Layouts.swift`: a `LazyHStack` in a horizontal `ScrollView`, an `HStack` at accessibility text
  sizes, where titles wrap and a lazy row's height would move as taller cards arrive): the playlist
  shelf, the search's album and artist shelves and Home's *Made for you* and *Artists you play* use
  it, since an `HStack` built all twelve cards (four
  `ArtworkView`s a mosaic and a catalog read a playlist) in the frame its row scrolled in. A mix
  card on a shelf reserves its detail's two lines (`SuggestedMixCard(shelved:)`, `reservedLines`)
  so every card of the row is one height, and the Suggestions page's shelves stand in a
  `LazyVStack`. **A shelf of the Library is opened by name** (`LibraryOpening`,
  `Navigation.showLibrary`: the tab, the shelf and, for Albums and Artists, an order the shelf
  offers; opening Songs clears any filter): Home's *See all*, Favourites' *Browse songs*, Library
  tools' *Playlists* and a shared playlist's link use it, and it empties the Library's stack, a
  shelf being a root. No `Destination` names a shelf. **A scene kept before the shelves keeps its
  place** (`KeptNavigation`'s decoder, `KeptPage`, `CarriedOver`, held by `DestinationsTests`): the
  Songs, Albums, Artists and Playlists pages an older stack holds are read as the shelf chosen (the
  kept `shelf` first, else one on top of the tab selected, which then opens the Library at the
  shelf with no page over it, else the last such page of the Library's stack) and taken out of
  every stack, the pages above them staying. **A cover pushes its page as every album and artist entry does**,
  a `NavigationLink(value:)` (the search's remembering of the text rides on a simultaneous tap,
  `picked`), never a button appending to `Navigation.paths`: the album page pushed that way from
  the Library tab came in with no slide, and *See all* to a page is a `NavigationLink(value:)` for
  the same reason (`SeeAllPageHeader`).
- **Several songs are selected on the Songs shelf** (`RowSelection`, `ResonateLogic`,
  `SelectionTests`; `SelectedSongs`, the shell's, in the environment of the shelves alone, so a
  pushed page and the search's results hold none). *Select* leads a song's long-press menu
  (`TrackMenu`) and stands in the band's *More*, and VoiceOver has it as a named action
  (`SelectableByName`). Android begins on a long press; here a long press is the song's menu on
  every list, and a second long-press gesture on a row holding a button and swipes was not one to
  ship unseen. While selecting, a tap toggles the row, a check circle stands where the heart was,
  a button toggling it too, and the row carries no swipe or menu (`TrackRow`); the header counts the rows chosen, beside
  *Done* and *Select all*, and a glass capsule at the foot (`SongSelectionBar`, in a
  `safeAreaBar`) holds *Play*, *Add to playlist*, the favourite (removing where every chosen song
  is one) and *More*: *Play next*, *Add to queue* and, where a folder is writable, *Delete N songs*
  and, while sync is on, *Delete from every device* (`SongsToDelete`, `DeleteSongsConfirmation`,
  which tells the files that stayed). Each action takes the chosen songs in the list's order and
  ends the selection, as a change of shelf, filter or search does; a catalog read drops the rows
  that left. **Many hearts are a write a chunk** (`Library.setFavourites`): the flags and
  `favouriteTracks` are marked once and every song's write is registered at once under one serial
  (`favouriteWrites`), so a catalog read landing mid-way lays the unsent hearts over itself too; the
  songs go to the boundary fifty at a time on the transport's lane, the next fifty enqueued when
  the last were answered, so a pause never waits behind thousands of writes. A song whose heart the
  listener changed meanwhile carries a newer serial and is left out of the chunks still to send; a
  refused chunk puts back its songs and those not yet sent. The bar reads whether every chosen song
  is a favourite only up to 500 chosen, offering the heart beyond.
- **Collections** are titled by their entity and drawn over a still backdrop, and grouped in Rust,
  never matched in Swift. `Destination.album` carries the album key: a Library or search hit passes
  `AlbumHit.key`, a song passes `Track.albumPage` (`album_key` of its album, artist and album artist,
  the index's own arithmetic, `nil` without an album, which hides *Go to album*). `AlbumView` reads
  `album(key)` and `album_tracks(key)`, `ArtistView` `albums_by(name)` (newest first, year captions),
  `artist_tracks(name)` (folded, so *Solvi* and *Sölvi* are one page) and `most_played_by(name, 5)`,
  shown as *Top songs* (each row naming its album) until *See all* lists every song, each on `Work.onScreen` in a
  `.task` keyed by `Library.collectionGeneration`, which steps only when a reload of the albums and
  artists reads something other than what is shown (`CollectionsListed`, compared on `Work.onScreen`), and `catalogEpoch`, which steps whenever a catalog read lands that differs from the one shown (the
  comparison, the index and the favourites are worked out on `Work.aside`, `CatalogChanges`,
  so an unchanged refresh after a download, landing or enrichment pass redraws nothing), keeping the last answer
  meanwhile. The task is a child of its own (`CatalogReading`, in the page's background), so the
  page's body does not read the epoch and is not rebuilt by a catalog read, and each answer is assigned
  only where it differs from the one shown (as Home's shelves, *Made for you* and a mix are). The key or name is state: when an album or artist reads empty, the page looks up where
  a song it showed went (`album_key` of that song's fresh row; the artist page asks `artist_tracks`
  for the song's artist and album artist) and follows it, or pops where the album is gone, so
  *Edit album tags* leaves the page on the album, not on "No songs from this album". A playlist's rows are keyed by song and occurrence, move and remove at once, and
  every edit reads the playlist's latest revision inside the library's ordered lane; a refused edit, a scan, and the hiding or restoring of missing songs or a folder's songs reload the open page, and a reload lands only if it is the latest asked (`Features.playlistRequest`); its rows survive a
  page pushed over it and are dropped when it is left; the page pops itself when the playlist
  disappears. A playlist's count is the rows its page shows (hidden songs are not counted), so a
  playlist of hidden songs reads as empty and offers *Add songs to start this playlist*. **A saved search**
  (`MusicPlaylist.search`, `android.md`'s *A playlist is a list or a saved search*) is the same page
  subtitled *Saved search*, its text and its order, direction and cap (`SavedSearch.reading`) under
  the header and its songs plain `TrackRow`s (`SavedSearchRows`): no *Add songs*, Edit, swipe or move,
  and no *Your devices* section in its options, which offer *Edit search* (`revise_search`, as
  `Features.reviseSearch`); the playlist picker lists lists alone. The Search tab's scope bar offers
  *Save as playlist* while it holds a library search, and both open `SavedSearchSheet`: a name, the
  search text, an order picker of `SearchOrder.offered` (a search holding a `keptOrder`, an order a later build added, selects none
and says *Kept: an order this version does not offer* under it until one is chosen, `SavedSearchDraft.choose`), a *Descending* toggle and a *Limit* (blank for
  every row, else a whole number above zero), the draft's rules being `ResonateLogic`'s
  `SavedSearchDraft` (`SavedSearchDraftTests`). The playlist
  picker stays open until the edit has answered: it says "Added to X" and closes on success, and
  on a failure (a duplicate name in *Create and add*) shows it under the field; Now Playing's picker
  is made for the song playing when *Add to playlist* was chosen, not the one playing when a row is
  tapped.

## Playlist files and listening

- **A playlist file is read, never kept**: M3U, M3U8, PLS and XSPF
  (`playlist_file_extensions()`, declared in `Info.plist` as `org.resonate.playlist`) opened in
  Resonate or chosen from the Playlists shelf's *New playlist* menu's *Import playlist file* go to
  `import_playlist_file` (`android.md`'s *playlist file*), read at most one byte past the boundary's
  8 MiB so a huge pick is refused rather than loaded, a notice counts the songs found
  in the library, and `Features.playlistToShow` has the root view open the new playlist. A playlist's
  options menu exports M3U8, PLS or XSPF through `export_playlist` into a `fileExporter`
  (`PlaylistFile`).
- **A pasted playlist link is imported once or kept in step with it** (`mobile.md`'s *A playlist
  kept in step with its link*). Where the Search tab's link (`OnlineFound.text`, handed down through
  `OnlineLinkSections` to `OnlineSongsSection`) names a playlist service
  (`playlist_link_service`, the boundary's own `PlaylistLink::read`, so no host list is kept in
  Swift), the collection's import is a menu of *Import once* and *Keep in step
  with <service>*, each opening the name alert (`OnlineSongActions.importedLink`); any other link
  keeps *Import local matches as playlist* (`importPlaylist`). `Features.importLinkedPlaylist` runs
  on `Work.inLibrary`, says `LinkedPlaylistWords.imported` and, in step with songs not held, reads
  the wants again so the wants loop downloads them. A playlist whose `MusicPlaylist.link` is set is
  subtitled `LinkedPlaylistWords.header` (*Kept in step with Spotify*, *Imported from Spotify*), and
  its options menu holds a section of *Refresh from <service>* (`refreshLinkedPlaylist` on
  `Work.aside`, off while online is off), a *Keep in step* toggle (`keepPlaylistInStep`, which
  refreshes at once when turned on and online) and *Forget the link*. **Playlists kept in step are
  refreshed on their own** (`Features.followLinkedPlaylists`): while the scene is active and online
  is on (`LinkedPlaylistPace.follows`; started when the player opens, stopped and restarted by
  `foreground` and `setOnline`, awaited on erasing, a generation refusing a loop that was replaced) it
  looks a minute in and every ten minutes after (`firstLook`, `lookEvery`), refreshing each of
  `playlists_due_a_refresh`. A refresh that moved rows reloads the playlists and the open page
  (`adoptRefresh`, `adoptPlaylists`); a timed one is told through `noticeUnasked` only where rows
  moved, and a failed one says nothing (`LinkedPlaylistWords.refreshed`, `LinkedPlaylistsTests`).
  **A whole profile is followed or moved once** (`mobile.md`'s *A Deezer profile is followed whole*): text the
  boundary reads as a profile (`profile_link_service`) is asked nothing online (`askOnline` passes
  it over) and the Search tab's *Online* shows `OnlineProfileSection` in place of the empty answer:
  *Follow <service> profile* and *Move to Resonate once*, both `Features.followProfile` on
  `Work.aside` (one at a time, `followingProfile`, a spinner meanwhile), then the playlists and the
  open page reloaded, `followedProfiles` read again, the wants read again where followed, and
  `FollowedProfileWords.followed` said (playlists, then let go, deleted and unreadable counts where
  not zero). The timed refresh first asks `profiles_due_a_refresh` and follows each again
  (`refreshDueProfiles`), reloading only where the playlists read differ from those shown and
  telling `noticeUnasked` only then or where playlists were added or deleted
  (`FollowedProfileWords.refreshed`). The Playlists shelf's toolbar holds *Followed profiles* while any
  is followed (`profiles_followed`, read with the playlists): each link a button that asks *Stop
  following* (confirmed, `unfollow_profile`; its playlists stay) (`FollowedProfileWordsTests`).
- **A Spotify account is a page of Settings** (`SpotifyView.swift`, `SpotifyWords`; `mobile.md`'s *A Spotify account on a phone*): a client ID and a refresh token in the keychain (`AccountStore.readSpotify`), handed over with `configure_spotify` as the secrets are read and on a change. *Sign in to Spotify* asks `authorize_spotify` through `Features.signInToSpotify`, and the page shows the address in an `ASWebAuthenticationSession` (`webAuthenticationSession`, its callback scheme never called back, since the answer comes to the boundary's loopback redirect, and a session keeps the app running where Safari would suspend it), which ends as `spotifyAddress` clears; a sheet dismissed by hand cancels (`cancelSpotifySignIn`). Signed in, *Follow the account* and *Move to Resonate once* are `followProfile(spotify_account_link(), ...)`, its timers and *Followed profiles* included; a rotated token is written after a follow (`keepRenewedSpotifyToken`); *Sign out of Spotify* clears the token and calls `sign_out_of_spotify`. Not seen on a device, whether the session's browser reaches the app's listener included (`SpotifyWordsTests`; `docs/BLOCKED.md`).
- **The queue is saved as a playlist** from the player's More menu (`createPlaylist` with every
  queue row, repeats kept).
- **Statistics is a page of its own** (`StatisticsView.swift`), opened from Home's *Your listening* as
  well as from Library tools. Under the period picker (the tiles and the chart take the period the loaded data was read for, `Features.statisticsDays`, so a pick that is loading or failed never divides one period's total by another's span): the time listened as the page's headline over its bar chart, then the other figures
  (`StatisticsLedger` over `Ledger`: equal cells with no card and no hairline, two across on a phone, three at regular width and one at accessibility text sizes, a short last line keeping its empty cells; a cell is its name over its figure over a detail, with no icon and no card of its own: time listened and plays where no chart leads the page, the daily average over the period or, for all time,
  since the first counted play, songs heard of the library, the busiest day, the library's size, albums
  and artists); the chart (`ListeningChart`, never fewer than seven places across, so a lone month is a bar and not a slab, drawn in SwiftUI: days for a week or month,
  weeks for a year, and for all time days while the plays span under 45 days, weeks under 300 and months past that, `ListeningBar.span`, so a young history is never one bar; the day cut at the midnight of the phone's zone, `TimeZone.current.identifier` with its offset as the fallback; all time reads every day
  heard, not the last year's, and a year's or all time's end labels and busiest day carry the year) that a tap or a drag
  selects a bar of (the bars grouped on `Work.aside` with the statistics, `Features.listeningBars`, and
  the selection the chart's own, so a drag redraws the chart, not the page, and groups nothing) to read its time and plays (to VoiceOver the chart is one adjustable element: swiping up or down steps the same selection from bar to bar and speaks that period's time and plays); most listened songs, albums and artists, five each
  and *Show more* for twenty-five (albums open `Destination.album(key)`, artists
  `Destination.artist(name)`, each a `CollectionRow` with the collection's menu and swipe, measured as
  a song row (`CollectionRowMeasure.song`: the 48 pt cover and 12 pt gap of `PlayableTrack`) so their
  words start where the most listened songs' do, its cover
  found with the statistics on `Work.aside`, `ListenedCovers`: an album's `album(key)` artwork song,
  an artist's most played song); and the library in shares (`library_breakdown`: formats, sample
  rates, genres, decades, as bars of the library's songs, independent of the period). With no
  counted play the listening parts give way to *No plays yet* and the library shares remain.
- **Recently played** is a phone-only Suggestions mix (*Yours*) and a *Last played* sort (`TrackOrder.played`).

## Sharing

- **A song is shared as a link, never a file** (`Features.share`, `Sharing.swift`): *Share link*
  (`ShareSongButton`) in a song's menu (`TrackMenu`), in Now Playing's song menu (`SongDestinations`),
  in its *More* menu and as its own toolbar button beside *More* asks `share_link(id)` on
  `Work.aside`, then `Features.sharing` presents the system activity sheet (`ActivitySheet`, medium and
  large) with the URL alone, through `SharingSheet`: from Now Playing while it is open, else from the
  root view, since the root cannot present over the full-screen cover. The latest ask wins (`shareRequest`); a song with no
  link says so in a notice. The link is the library's (`library.md`'s *A share is the link alone*),
  built from the row's recording id and ISRC; online asks the reference where the song streams only
  while it is on, else the MusicBrainz recording link is the answer.

## Tags

- **A song's or an album's tags are edited in a sheet** (`TagEditor.swift`, `Navigation.tagging`):
  *Edit tags* in a song's menu where `tags_writable` says its kind can be written and its folder (`MusicFolder.writable`) is, *Edit album tags*
  in an album page's menu. One song shows all eleven fields; several hide title and track number,
  show a field the songs share with its value and one they differ in as *Mixed* (changed only once
  typed into), and read at most 500 songs. *Save* sends only the fields that moved. `Features.editTags`
  resolves every URI to its path inside `Folders.withPaths`, which holds each folder's security
  scope open for the whole write, and runs `edit_tags` on `Work.aside`; a notice counts what was
  saved, a failure is reported with how many were left. Library tools offers *Undo tag edit* while
  `tags_to_undo` names a step (`Features.undoTags`, through the same paths).

- **A song is deleted from its menu; identical files are folded from Library tools**
  (`Deleting.swift`). `SongPages` offers *Delete song* where the song's folder is writable
  (`Features.songDeletable`, which `tagsWritable` builds on); it sets `Navigation.deleting`, and the
  confirmation is presented by `DeleteSongsConfirmation` on the root view, or on Now Playing while
  the cover is up (the root cannot present over it). `Library.deleteSongs` removes each file with
  `Folders.deleteSong`, which, unlike `delete`, never counts a file of a folder it no longer knows as gone,
  so a song whose file stays keeps its row; for both, a removal that fails is gone only where it says no
  such file (`fileNoSuchFile` or `ENOENT`, beneath too) and the folder's root is still there
  (`FileRemoval`, `FileRemovalTests`), so an unplugged drive, a revoked grant or an offline cloud file
  is never forgotten nor told to other devices; only the songs whose files went are forgotten
  (`forget_deleted_songs`), and the rest are told as `DeletionFailure.filesKept`. While sync is on
  (`Features.syncsWithOtherDevices`) it also offers *Delete from every device*, the same confirmation
  over `SongsToDelete.everywhere`, forgetting through `forget_songs_deleted_everywhere`; the sync poll
  first asks `take_deletions_from_other_devices()` and `Library.takeDeletionsFromOtherDevices` removes
  each deletable file and forgets those that went; a song not removed is asked again when the player
  next opens. Library tools'
  *Identical songs* (`IdenticalSongsView`, `Destination.identicalSongs`) asks `identical_songs` on
  `Work.aside` and lists each set, every file with its folder and name (marked read-only where its
  folder is); a tap chooses the copy kept, and *Delete copies* (confirmed) deletes the others set by
  set, each copy only where `Folders.provenApart` reads both files' inode numbers and finds them
  different (a lookup that fails refuses) and `confirm_identical_copy` then confirms it (`android.md`),
  a copy refused told as *N copies were kept* (`DeletionFailure.copiesUnconfirmed`), and folds those that went into the kept one (`Library.deleteIdenticalCopies`, then the
  page asks again). Both refresh the catalog, the open playlist and the playlists, and read the
  queue again where rows left it.
- **Find higher quality versions** is in a plain playlist's options where it may be edited
  (`PlaylistOptions`, `HigherVersionsSheet.swift`), the Android sheet's counterpart (`mobile.md`'s
  *Higher quality versions of a playlist*): titled *Higher quality versions of {playlist}*, each song
  with `HigherVersionRows.line`, those with a version not yet chosen ticked at first, and *Keep the
  ticked versions* in the toolbar. `Features.keepHigherVersions` asks `keep_higher_versions` through
  `serverAnswer`, queues the downloads (`downloadVersions`: the wants read again, `wantsChanged`,
  `DownloadQueue.enqueue`) and tells one notice (`HigherVersionRows.told`, `HigherVersionRowsTests`).
  Nothing is deleted.
- **A writable folder is organised from its row in Music folders** (`OrganiseView.swift`): a layout
  field (`organise-pattern` in `library-features`, `KeptLayout`, the older `organise-layout` read
  with its brackets as letters and removed by the next keep, `KeptLayoutTests`; the desktop's
  `DEFAULT_LAYOUT` until changed)
  checked by `organise_layout_problem`, a preview 300 ms after the last keystroke (`plan_organise`
  on `Work.aside`: counts and the first fifty moves; a plan stands only for the layout it was made for, so
  *Organise* waits for the preview of what is typed and never runs, or counts, the previous
  layout's), and *Organise*, confirmed, which waits for any scan running or queued before it and holds the scans asked after it (`Library.afterScans`, the scans' own chain), so the new URIs are never indexed beside the old rows. `Folders.file` moves
  inside the root's security scope: a destination that exists, or a source outside the root, is
  counted failed; a same-stem `.lrc` moves along where its place is free; folders the moves left
  empty (a `.DS_Store` aside) are removed up to the root. The new URIs are `uri(root:relative:)`'s,
  the scan's own spelling, so a rescan finds the same rows; `documents_moved` runs on `Work.inOrder`.
  The moves back are kept for the session: Library tools' *Put files back* files them again the
  other way. **New songs are organised as they arrive where the listener says so** (*Organise new
  songs as they arrive*, `organise-new-songs` in `library-features`, off by default,
  `OrganiseLayout.newSongs`): `Features.fileWhatArrived` chains on `Library.afterScans` and files,
  by the layout kept, what lands in a writable folder: a scan's songs (the walk asks
  `songs_arrived_under` from the moment it began, so a folder's first scan files nothing), a
  download (`DownloadQueue`) and the songs a sync landing made, through `plan_organise` with `only`,
  `Folders.file` and `documents_moved`, its notice an unasked one (`noticeUnasked`) unless a move
  failed (`android.md`'s *A folder is organised*).
- **The MusicBrainz copy is a page of Settings' Library group** (`MusicbrainzCopyView`,
  `SettingsPlace.musicbrainzCopy`, `Destination.musicbrainzCopy`, found under *MusicBrainz*, *copy*,
  *offline lookups*; `mobile.md`'s *A copy of MusicBrainz fetched from a desktop*), and the Songs
  page links to it. Its sentences are `MusicbrainzCopyReading` over the `musicbrainz_copy()` the
  sync poll reads (`MusicbrainzCopyReadingTests`): a *State* section with a headline (a copy is
  held, receiving one, or why none is: off, looking, no device holds one, waiting for Wi-Fi, no
  room) and, while one is held, the export's date read from the dump's name in universal time
  (`musicbrainzDumpDate`, the name itself where it reads as no date), its size in GB and the packet
  its changes follow to with how long ago they were applied; a *Progress* section while receiving,
  a determinate `ProgressView(value:total:)` of `received` over `of` with *N of M GB* and the
  percentage, its VoiceOver value the percentage and the sizes (no bar where the size is not known
  yet); *Fetch a copy from my other devices*, the `SyncConfig.musicbrainz_copy` switch moved here
  from the Songs page, with what it does said under it; and *Remove the copy*, shown while one is
  held or being received, confirmed, through `Features.removeMusicbrainzCopy` (which saves the
  switch off, `SyncConfig.afterMusicbrainzCopyRemoved`, `MusicbrainzCopyRemovalTests`). **The page
  reads on its own pace**: `.task(id:)` on whether a copy is being received runs
  `Features.followMusicbrainzCopy`, which reads `musicbrainz_copy()` aside once and then every second
  while the standing is receiving, so the sync poll is never held at its foreground pace for a bar;
  the row in Settings and on the Songs page moves at the poll's.
- **Manage storage is a page of Settings' Library group** (`Storage.swift`, `StorageView`,
  `SettingsPlace.storage`, `Destination.storage`; `mobile.md`'s *Re-compressing a song and the songs
  by size*): every song largest first, a page of `largest_songs` at a time on `Work.onScreen`, the
  next asked as the row at the foot appears (`StoragePages`: the songs read, the `SizedSongAfter` the
  next page begins after, and whether a short page ended them), each row its cover, title and
  `StorageRows.line` (artist and format on one line), its size trailing in `figure()`. A row's trailing swipe and menu
  hold *Delete song* and *Delete from every device*, the latter whether or not sync is on, both
  through `Navigation.deleting` and `DeleteSongsConfirmation`, as a song's menu does: with sync off
  the catalog still queues the deletion in `songs_deleted_everywhere` for the next sync to tell, and
  the confirmation says so (`SongsToDelete.message(syncing:)`, `deleting.everywhere.later.message`); rows that leave the
  catalog leave the list at the next catalog read (`StoragePages.retain`). Its leading swipe and
  menu hold *Re-compress* for a FLAC (`StorageRows.recompressible`, the `Track`'s codec) whose folder
  is writable (`songDeletable`). **The ceiling is a picker at the top** (`RecompressTo`: lossless as
  it is, at most 96 kHz 24-bit, at most 48 kHz 24-bit, CD), kept as `recompress-to` in
  `library-features`; one that lowers the resolution asks before a song is re-compressed, since what
  it held above is lost. *Re-compress every FLAC* (confirmed) walks every page for the FLACs whose
  folders are writable and re-compresses them largest first, with progress, what was saved and
  *Stop after this song*, then one notice (`RecompressTally.told`: re-compressed and saved, kept,
  could not be, the first reason where any failed). The run is `Recompressing`, held by `Library`,
  so it goes on when the page is left (Settings' row shows its progress), under a background task
  whose expiry stops it after the song under way. **Each song waits for the scans and holds them**
  (`Library.betweenScans`, a job on the scans' own chain that answers its value, so a scan asked
  meanwhile runs between two songs, never during one): `recompress_song` on `Work.aside`; a
  `KeptOriginal` is told by its `said`; a stage is copied beside the document and put in its place
  under an `NSFileCoordinator` writing for replacing (`Folders.replace`, `replaceItemAt` inside the
  folder's security scope, so the original stands until the copy is whole and a failure removes
  the copy), the modification time read back for `song_recompressed` on `Work.inLibrary`, and a
  write or a re-index refused calls `forget_recompress_stage` and is told as the song's failure
  (`RecompressFailure.unwritten`). A song re-compressed moves to its new size in the list
  (`StoragePages.resized`, or waits for its page where it now sorts past those read), and the
  catalog is read again once the run ends (`StorageTests`).

## Appearance

- **The look is a sleeve and its liner notes.** The cover is the page and dissolves into a ground drawn from
  it; type carries the hierarchy (heavy tight headlines, bold section headings, quiet second lines) and
  containers are few. Colour comes from artwork and from the accent on
  what acts or means something; chrome is neutral. Format, rate, depth and output are said in one
  style, `spec()` (the system face with tabular figures, never monospaced), and lengths and counts in `figure()`. A surface is the page's ground or glass,
  never a gradient or a colour pair of its own (the shortcut cards, `ShelfTile`, a mix's art with no
  cover, the Statistics figures); a symbol that only decorates stands bare, never on a tinted tile,
  and none is a sparkle or a wand. A favourite's heart and a served star are the accent
  (`Color.worn`, which holds its contrast bar where pink and yellow did not), filled when set, so
  the fill and not the hue says so. A swipe action keeps the system's hues (play next indigo, add
  to queue orange, favourite pink, add to playlist blue, a removal red), the same on a local row
  and a served one. The empty library's mark is the app's own five bars (`ResonateMark`,
  `Mark.swift`: the drawing of `packaging/resonate.svg`, filled in the accent), not a stock symbol.
  **Figures are tabular everywhere**: `RootView` is `.monospacedDigit()`, so clocks, lengths and
  counts line up down a list and a ticking figure never shifts its neighbours. An empty state says
  what is missing and the gesture that fills it in plain words, with no slogan.
- **The accent is the desktop's, chosen on Settings › Appearance › Accent colour** (`Appearance.swift`):
  *Resonate* (the default: `ResonateAccent.native`, the accent the desktop's `RESONATE` flavour is built around, mauve, and the packaged icon, its swatch filled as the icon's bars are) or one of `ResonateAccent.every`,
  kept as `accent` in the `appearance` suite. `AppearanceState.shared` (`@Observable`) is read by
  `.tint` at the root and the Now Playing cover and by `Color.worn` (the tint and its ink are stored, made again only when the accent moves, so every read hands out the same colour and a view comparing it sees no change), which every view drawing the
  accent itself uses instead of `Color.accentColor` (that reads the asset catalog, never a tint set
  in code). An accent is drawn as its hex in dark mode and 28 % deeper in light, since the desktop's
  hexes are lit for dark grounds. Choosing one sets the alternate icon of its name
  (`setAlternateIconName`, `nil` for Resonate); the requests are chained, each asking for the accent
  held when its turn comes (the system refuses a second while one is pending), and the icon is
  reconciled with the kept accent at launch; a refusal is said under the swatches.

## Suggestions and generated art

- **A mix's art is drawn, never stored, as the desktop's** (`ui.md`'s mosaic): `MosaicArtwork`
  (`Mosaic.swift`) draws one cover whole and two to four as a 2×2. **Where no cover is, the ground
  is neutral**, as an uncovered album's is (`ArtworkView`'s `.quaternary`): art with no picture at
  all is that ground with the mark (an SF Symbol, 20 % of the side) in `.tertiary` and, from 100 pt,
  the name lettered (semibold, 10 %, at most three lines) in `.secondary`; continuous
  corners. Drawn to the page's edges with no name (an empty *Favourites*), the mark stands alone in the centre, clear of the bar. **A mosaic of two or three covers repeats them corner to corner** (the last tile the first
  cover, the third the second), never leaving a quarter of it empty, which read as a cover that failed to load. No gradient and no accent pair is
  drawn: the boundary still names a pair (`MixAccents`, `named_accents`), which the views do not
  read. A playlist is drawn the same way from its first four albums.
- **Suggestions is the desktop's lists, in shelves of cards** (`SuggestionsView`, adaptive columns at
  least 160 pt under a heading a shelf, `OfferedMixes.shelves`): `suggested_lists(time_zone,
  utc_offset_seconds)` (`mobile.md`'s *Made for you*, read with `TimeZone.current`) answers *On repeat*,
  *More like*, *deep cuts*, *Discover*, *Old flames*, *Never heard* and the rest in the desktop's shelf
  order, turning at the phone's midnight, and each is a `SuggestedMix` of a `SavedSearch` with the
  title, the `Reason::says` line and the SF Symbol of its reason
  (`Suggestions.symbol`, `ResonateLogic`, held by `SuggestionsTests`). Two phone-only mixes of a
  `TrackFilter` stand first under *Yours*, *Your favourites* and *Recently played*
  (`TrackFilter.played`, so it holds the songs heard and never runs on into unheard ones). Covers are
  the boundary's (`SuggestedList.covers`, `picturedBy` for a filter), read with the lists in one
  `Work.aside` keyed by `collectionGeneration` and `catalogEpoch`. Pressing the art pushes
  `Destination.mix(id)`, `MixView`, a page drawn as an album's (header with the mosaic, Play and Shuffle,
  the songs as rows over the first song's backdrop) that reads the mix itself (`saved_search_page` or
  `filtered_tracks`) and never sets the Songs shelf's filter; the id is the list's, so a restored page
  reads the lists again (`OfferedMixes.named`), needing no statistics, and a mix no longer offered
  (the turn has moved on) reads "This mix is no longer offered". The round play button and the context
  menu (Play, Shuffle, Show songs) play every song it holds, read page by page (`Library.everyPage`), so
  *Never heard* shuffles the whole of it. A `MixView` of a list (a `SavedSearch` source, not a *Yours* filter)
adds *Keep as a playlist that fills itself* to its `CollectionMenu` (`keeping`, `Features.keepSearchAsPlaylist`
over `keep_search_as_playlist`), a disabled *Kept as a playlist* once a playlist fills itself from the same search.
A card on a shelf is a cover cell as an album's is (the mosaic at the shelves' 10 pt corner, no shadow under it), and no symbol is a sparkle or a wand: Suggestions is a stack (`square.stack`), *Never heard* `play.slash`.

## New releases

**The phone looks for what the held artists have newly released** (`NewReleasesState` in
`NewReleases.swift`, `Features.newReleases`, over `mobile.md`'s *New releases*). It begins with the
player and follows as the linked playlists do: while the look is chosen, online is on and the app is
in front (`NewReleasesPace.mayLook`, `ResonateLogic`) a task waits `NewReleasesPace.firstLook` (two
minutes), calls `look_for_new_releases` on `Work.aside` until it answers a `stopped`
(`NewReleasesPace.goesOn`), and looks again `NewReleasesPace.lookEvery` (an hour) later; going to the
background, offline or switching it off cancels it, and coming forward begins it again. After a look
it reads `new_releases_untold` and tells them in one notice (`NewReleasesWords.told`: *New from* the
artist and the title for one, a count for several), the app raising no system notification
elsewhere, and marks them told. The switch is *Look for new releases* in `EnrichmentSection` (the
`new-releases` key of the `library-features` suite, on by default). Home draws what stands as *New
releases* after *Artists you play* (`HomeNewReleases`, `NewReleaseViews.swift`): each card the
release's sleeve (`UnheldSleeve`, which takes a release group and whether a sleeve is held, as an
artist page's releases not held use it) over the title and the artist, kind and day
(`NewReleasesWords.line`), opening the artist's page, with *Save for later* (`want_new_release`, the
wants read again and the download queue told) and *Dismiss* as buttons and in its context menu
(`NewReleasesTests`).

## Search

- **The library is searched in Rust, never filtered in Swift.** `SearchModel` (`SearchModel.swift`;
  `Library.librarySearch` for the Library tab, `Library.tabSearch` for
  the Search tab, so each tab's text is its own) asks `search_library`
  on `Work.onScreen` 150 ms after the last keystroke (`SearchModel.settle`). Only
  one native search runs at a time per model. The next one waits for the active call and checks
  its generation before starting, so obsolete queries cannot pile up scans of the catalog.
  The last answer stays until the next lands. Blank text asks nothing, and edits that leave the
  trimmed text unchanged keep the same request. Rows light matched text through `highlights`, its UTF-16
  ranges turned into `String` indices by `NSRange` and widened to whole characters (`lit`). A
  catalog read that changed what is shown, or a favourite, asks again without the settle; an answer
  equal to the one shown (compared off the main actor) assigns nothing. **A refresh never reorders
  the songs shown** (`SearchModel.steadied`): the ranking puts favourites ahead among equal matches,
  so a heart tapped on a result moved it up under the finger; an answer to the same text holding the
  same songs keeps the order shown with the rows read, and only one whose songs differ is shown in
  its own order.
- **A long search is paged** (`SearchModel.moreSongs`): the Songs results end on *Showing N of M*
  and *Show more* while the answer holds fewer songs than matched (`hasMoreSongs`), which reads the
  next 500 through `search_tracks` from the count shown and appends each song once by id, as
  Android's button does. One page is read at a time, a page for words since changed (or for a
  refresh since asked) is dropped, the next search waits for it, and a refresh of the same words
  reads again as many songs as were shown, so a heart on the 700th keeps it listed and in place
  (`LongSearchTests`).
- **A shared playlist's or a party's link in either search field is offered, never searched for**
  (`SearchModel.invitation`, the boundary's `invitation_kind`, which the desktop's and the phones'
  joining reads): `InvitationFound` says what it joins with *Join*, which calls `Together.arrive` and
  so asks what an opened link asks (a party, or a list on another server). Neither the library nor
  `OnlineAsked.chain` is asked for it, and it is never kept among the recent searches, since its code
  is the list's or the party's key (`SearchedInvitationTests`).
- **The Library tab searches the shelf shown**: one field over `Library.librarySearch`
  (`LibrarySearchField`, a glass capsule with *Cancel*, opened from the band's magnifier into the band's
  place; only the results' list, `LibraryFound`, starts below it, `contentMargins`, since the
  field stays while it holds text), the shelf's name its scope, so there is no scope bar and text typed survives a change of shelf. Songs, Albums and Artists draw `SearchResults` at their own scope (`LibraryFound`),
  since `search_library` answers all three at once, and Playlists folds the names (below) and keeps no search; the *Top*
  view of all three is the Search tab's. Nothing found is said for the shelf's own kind; the grammar's `reads` as chips;
  no completions are offered (the answer's `completions` go unread: a row of glass capsules heading
  the results looked cluttered and was removed). **The results reach their `List` as rows, never
  under `.equatable()`**: its wrapper makes one view of what it wraps, so every result stood in
  one cell and a swipe on one song slid them all; `SearchResults` and `LibraryFindings` stay
  `Equatable`, which SwiftUI compares on its own. A glass card under
  the focused field offers only, on an empty field, the latest of the last ten searches (`UserDefaults` suite `library-features`,
  key `recent-searches`, shared with the Search tab: a search kept merges into what is stored, and
  each tab re-reads it on appearing), kept when a search is submitted or one of its results opened.
  **Search history can be turned off**: Settings › App › Search history holds *Keep search history*
  (`SearchHistoryView`, `keep-search-history` in the same suite, on unless set), and while it is
  off `SearchModel` keeps nothing and offers nothing; turning it off forgets what both searches
  kept.
  **At the top of a shelf the band, field or controls, stands in a room of its own above the rows, and scrolls away
  with them; further down it is hidden until the shelf scrolls up**, anywhere in the list
  (`SearchReveal`, `ResonateLogic`, held by `LibraryShelvesTests`: shown once the list has moved
  `turnsAfter` (24 pt) up, gone once it has moved as far down, a turn counting afresh; the pull's
  bounce back to the top and a bounce past the foot count nothing). Every shelf's scroll view
  keeps a top margin the field's height (`revealsLibrarySearch`, `contentMargins`) and reports its
  place (`onScrollGeometryChange`) to `LibrarySearchReveal`, read by `RaisedWithTheScroll` alone, the
  modifier that moves and fades the field, so a scrolled frame never builds the glass field again. Not shown by
  a scroll up, the field is raised as far as the list has scrolled into that margin
  (`SearchReveal.raised`, at most the field's height) and fades as it goes, so it rides the margin
  exactly and the margin never stands empty; floating over the rows, it covered *Play* and
  *Shuffle* at the top of Songs, where nothing lay above them to scroll to, and came back with
  every pull. Shown by a scroll up, it slides down from under the row and fades in a spring (a
  fade under Reduce Motion) over the rows, never moving the bar or the content, so nothing a
  scroll does lays the page out again. It stays while focused, while it holds text and while
  VoiceOver runs. The whole search capsule takes a tap, including its icon and padding, so a tap
  in the glass focuses the field above the shelf's actions. The results and the browsed music are
  two `List`s (`SongsList`), so a search beginning or ending swaps one list for the other instead
  of deleting or inserting every browsed row in one. A lit string is kept per text, query and
  column (`lit`, up to 4096), so a
  redraw asks `highlights` across the boundary only for text it has not lit. Searching spans the catalog: filters shape browsing
  only, and setting one clears the search. Songs
  are filtered and ordered from one menu of the band (`FilterMenu`, its symbol
  tinted while a part is set: toggles for favourites, unplayed and high-resolution, nested
  submenus for genre, artist, album and bit depth, and *Reset* when active; distinct names are read
  off the main thread in `FilterNamesReader` into `FilterNames`, keyed by `catalogEpoch`, so the
  menu body never subscribes to `allTracks`; Library tools uses the same `FilterMenu`), and each part of the
  filter set shows under the header as a small capsule token that clears it. Playlists are reached from the Library tab and Home, Suggestions from Home's *Made for you*,
  online search from the Search tab.
- **The Search tab merges library and online results into one list** (`SearchTab.swift`): there is
  no scope chooser or save-search bar above the results, so the list sits directly under the
  navigation bar. A query shows the *Library* section (full Top with up to five songs, six albums
  and six artists, each with *See all*) followed by the *Online* section (songs, albums and artists,
  each with *See all* through `OnlineSeeAll`). **The two halves are drawn alike**, so the page reads
  as one: a source heading (`SearchHeading`, *Library* or *Online*, title 2 bold, 36 pt above the
  second), then per kind a `SearchSubheader` (headline in the primary ink, *See all* in the tint),
  songs as rows with a 48 pt cover, title, artist and album and the length or heart trailing, albums
  as a `Shelf` of 140 pt covers (`AlbumShelf`, `OnlineAlbumShelf`) and artists as a `Shelf` of
  96 pt circles (`ArtistShelf`, `OnlineArtistShelf`). `SearchCardCaption` reserves two lines for
  the name and one for the detail, so long names can wrap without moving the next card's byline.
  At accessibility sizes the words take as many lines as needed.
  A kind with nothing found draws no heading,
  and the first heading drawn sits close under its source. The headings are rows within each
  group's `Section` (tight `listRowInsets`, `defaultMinListRowHeight` 1, hidden separators) rather
  than plain-list `Section` headers, which a plain list pins and draws under a blur.
  **An online result wears its sleeve**: `OnlineCover` asks the boundary's `online_cover(release,
  group)` (Cover Art Archive's 250 px front of the release, else of its group; `online.md`) through
  `OnlineCovers`, which keeps the bytes (8 MiB) and the pictures decoded at the size drawn (16 MiB),
  remembers for the process a release that has none, asks each release once however many rows show
  it, and asks nothing while online is off; until it lands, and where none exists, the tile is the
  placeholder an uncovered library cover wears. An online song row, an album card or row, a
  release row and an online album page's header wear it; an online artist, which MusicBrainz gives
  no picture, wears its initials on that neutral ground (`ArtistMonogram`). Search text from typing and Listen's *Find it* follows the same path.
  A shared link asks online only and omits the Library section. With online features off no request
  leaves and `OnlineOffRow` opens Settings.
  Downloads live on a toolbar button's page (`DownloadsButton`), also on the online Songs and
  release pages, never above their results; its filled icon and spoken active count follow the
  queue independently of the search page. The page keeps provider setup, retry, cancellation and
  clearing finished jobs. With no text `LibraryPlaces` puts Home's *Browse* tiles above recent
  searches (a title and *Clear* over plain rows), stacked at accessibility text sizes. The tiles
  open *Favourites*, *Recently added*, *Most played*, *Never heard*, *High resolution* and
  *Saved for later* on the Search stack. The four browse mixes use `TrackFilter` like Android
  and have fixed ids so a restored page can resolve them without reading the suggested lists.
  Listen is reached through Library tools. The field's prompt is *Songs, albums, artists*. There
  is no `.searchSuggestions` overlay. Library tools' *Search* opens this tab through
  `Navigation.openSearch`.
- **Search's rows sit close.** Home and Search share `SectionTitle`, with *See all* beside the
  heading or below it where both would not fit. The whole heading is the button or link and reaches past its
  line, so its hit area is at least 44 pt without making the heading
  stand that tall.
- **A result answers while the keyboard is up.** The Search tab attaches its system search field to a stable
  view outside the changing result list. Downloads stays in the toolbar with nothing added or
  removed as the query changes, so the first character cannot replace items in the field's
  toolbar. **The Library tab's field is a sibling of the shelf in a `ZStack`, never its overlay**
  (`LibraryView`): `LibraryShelfContent`'s body is a `Group`, which hands a modifier to each child,
  so an overlay on it belonged to the list shown and was built anew when the first character typed
  or the last deleted swapped the shelf for its results, and the field came back unfocused with the
  keyboard down. The Songs shelf likewise holds one band over both lists (`LibraryBand`),
  and while a search is asked the band is the field, so *Select songs* is not offered. The Songs results' count is a
  `SectionTitle` row with its separators hidden, and *Showing N of M* with *Show more*
  a row beneath them, never a `Section` header and footer: the plain list drew that header centred
  under an indented line of its own. The Search tab dismisses the keyboard interactively on a drag and the Library tab
  dismisses it immediately. Choosing a result (a song played, an album or artist opened) drops the field's focus first
  (`Keyboard.stow`, `SearchResults.chosen`), resigning the first responder rather than binding `searchFocused`, whose focus binding fought the system field as it moved above the keyboard. A library search shows no spinner: the last answer
  stays until the next lands, a few hundred milliseconds after the last keystroke. A toolbar
  spinner added and removed with each keystroke rebuilt the bar under the focused field, and one
  held hidden for the whole search drew an empty slot in the glass pill iOS 26 groups trailing
  items into (beside Listen's ear) and a pill of its own on the Library tab.
- **Browsing** reads Rust too: songs through `filtered_tracks` pages of `Library.page`, the first
  page published at once where nothing is shown yet and the rest after, every later page read from the index the first came from (`Paging.pinned` over `filtered_page`, its revision as the pin, so enrichment writing meanwhile neither rebuilds the index per page nor walks again; only a page whose pin was let go starts over, at most three walks, each song kept once by id, `PagingTests`); albums and artists through
  `albums(order)`/`artists(order)`, cached on `Library` and reloaded with the catalog. The ordered
  match of a filter is kept for the pages that follow it (`Ordered`: one filter, one index, 30 s),
  so paging 100 000 songs filters and sorts once; the index is built outside the catalog's lock
  and by one caller at a time (`Searching::index`). Albums' rows and Artists with 40
  rows or more ordered by name get a section per letter run and the system's section index. The
  Songs shelf is always a flat list with no letter headings or alphabet index, **drawn as a window**
  (`RowWindow`: 300 rows, 300 more each time its end row, `MoreRows`, scrolls in, back to the first
  300 when the filter changes; the add-songs sheet the same, back to 300 with each search's answer, and a playlist's and a saved search's page), since one
  `ForEach` of the whole library had its ids gathered and diffed on the main thread at every
  publish, several milliseconds past ten thousand songs; a press still plays the whole list, ordered by Added descending by
  default (`SongBrowsing.defaultFilter`). Resetting filters or clearing an order chip returns to
  newest added first; that default draws no filter token. The sort chip and Filter and sort set the same order. `EmptyLibrary`
  shows only once the catalog was read empty and no scan runs; filters matching nothing offer Reset.
  The Playlists shelf's search folds playlist names
  (`searchFolded`, which is core's `folded_letters` through `folded_text`, so *Lodz* finds *Łódź* as library search does), as the Favourites and Add-songs searches fold
  a song's title, artist and album.
- **Online** search asks as the listener types: 450 ms settle, any text that is not blank (no floor
  of letters, as the boundary and the desktop have none, so *U2* or a two-character CJK name is asked), one request
  generation (`Features.searchRequest`) and an in-memory answer per spelling, the last 64 per mode
  (`OnlineAnswers`). MusicBrainz is paced at about a request a second, so one spelling is a chain
  (`OnlineAsked.chain`): songs, then albums, then artists, one after another on `Work.aside`, each
  landing in `Features.onlineFound` as it arrives, a cached answer without asking; new text cancels
  the chain and its generation refuses whatever was still in flight. The Top view shows the best
  five songs (download, save, *In your library*), six albums and six artists, each with *See all*,
  and a progress row naming the section still awaited; the previous spelling's sections stay until
  the new one's first lands. `OnlineSongRow` is a library song row's shape (48 pt cover, the title
  in body, artist and album beneath, the length trailing), and `OnlineSongCaption` adds a third
  line only while the song has a standing to say (the percentage, *In your library*, a failure). Text starting
  `http://`, `https://` or `spotify:` is one request,
  opened as a link. Nothing is asked while online features are off; turning them on asks again.
  The query and the last answer live on `Features`, so they outlive the page. An artist, an
  album and a release are pages of their own (`OnlineArtistPage` with *More releases*,
  `OnlineAlbumPage`, `OnlineReleasePage`), each holding its own state; song rows are keyed by
  position, since a shared playlist repeats songs.

## The backdrop

`BackdropView(track:moving:)` (`Backdrop.swift`) is the flowing field behind Now Playing, the
lyrics, the visualizer and the album, artist and playlist pages. The collection pages pass
`moving: false`: one still frame, rendered once into a `CGImage` (`StillBackdrop`,
`FieldPicture.rendered`, kept for the last eight palette, tone and size asked) and drawn as an
`Image`, so a still page holds no Metal layer or display link. A still page with no palette yet
draws nothing, so the app background behind it shows until the cover is sampled and its field fades
in; it never opens on another colour first.

- **The palette** (`Palette`, `Palette.sampled` in `Colour.swift`, `Backdrop.palette` in `Artwork.swift`, off the main actor) is five
  linear-sRGB colours with weights: a 32 by 32 sample of the cover in Oklab, k-means seeded from the
  median lightness and 98th-percentile farthest points in Oklab (catching real accents down to a few
  percent of the cover while skipping isolated outlier specks), six rounds. Dark pixels are kept so
  predominantly dark covers stay dark rather than lighting the whole screen with a small vivid logo;
  only low-chroma near-white glare (`L >= 0.85`, chroma under `0.045`) is dropped where at least a
  quarter of the cover is non-white and at least a sixteenth is vivid, while saturated yellows and
  cyans at high lightness stay recognised as coloured. A cover less than a sixteenth vivid (black,
  grey, white) is clustered whole and keeps its own greys. Lightness is compressed smoothly above a
  knee rather than hard-clamped so bright covers keep tonal depth between blobs: coloured clusters
  sit in `Palette.darkest` (`0.26`) to `Palette.lightest` (`0.54`) with chroma held to `0.055`–`0.17`,
  and hueless clusters sit in `Palette.darkestGrey` (`0.14`) to `Palette.lightestGrey` (`0.42`) so
  black covers stay near-black and white covers stay a dark neutral in dark mode, then pulled into
  gamut. `BackdropTone.dark` (`0.08`, range `0.54`, chroma `0.95`, vignette `0.36`) and
  `BackdropTone.light` (`0.58`, range `0.34`, chroma `0.62`, vignette `0.10`) hold every cover to
  comfortable contrast against white in dark mode and black in light mode; only a song without a
  cover takes the palette built around the accent colour. A moving view whose cover is not yet
  sampled opens on that accent palette and crossfades to the cover's, never on black; the playing
  song's palette is sampled as soon as the song changes (`BackdropView.prepare`, through
  `NowPlayingOpening.prepare` from `Library.derive`, and again each time the scene becomes active),
  so Now Playing opens on its own field, and a moving view shows the palette remembered for its song
  (`PaletteMemory`) as soon as the song reaches it, before sampling the cover again. A superseded
  sample is dropped at once (cancellation is checked as soon as the cover arrives), so it never
  assigns the accent palette after a newer song's. Palettes are remembered per song and art revision,
  so a page opens on its field at once.
- **The shader** is Metal Shading Language in a Swift string (`BackdropShader.source`), compiled once
  per process with `makeLibrary(source:)` on a user-initiated task started in `ResonateApp.init` (`BackdropPipeline.prepare`), so the first page opens on the field rather than the gradient it falls back to while compiling (`BackdropPipeline`): the offline
  `metal` compiler in the SDK is an arm64 Mach-O that cannot run on the Linux host, so the package
  carries no `.metal` file and no `.metallib`, and SwiftUI's `ShaderLibrary` is unusable. One
  fullscreen triangle; the uniforms (`FieldUniforms`, 416 bytes, mirrored by the shader's `Field`,
  checked before the pipeline is built) are passed with `setFragmentBytes`; each palette colour goes
  in already in Oklab (`FieldUniforms.packed`), with per-frame blob centres, inverse squared radii,
  influence scales, ground blends and warp vectors computed on the CPU rather than per pixel. Five Gaussian blobs
  drift on Lissajous paths, the domain warped by two octaves of value noise; colours mix in Oklab
  with their chroma partly kept, so complementary blobs do not meet in grey; then a lightness
  curve, a vignette and triangular dither on the sRGB-encoded output (`bgra8Unorm`). Every period divides 360 s, the
  length after which the clock wraps without a seam. `BackdropMetalView` is a `CAMetalLayer` driven
  by a `CAMetalDisplayLink`, which hands each frame a drawable already acquired (two frames queued
  ahead) and its presentation time: an `MTKView` takes its drawable on the main thread and blocks
  there whenever the GPU is behind, which stalled every animation on the screen. **The field draws
  off the main thread**: the link runs on `FieldThread`, a thread of the backdrop's own with a run
  loop (`org.resonate.backdrop`, user-interactive), owned by `FieldDrawer`, which is the link's
  delegate and the only code touching it (the view's start, pause, still redraw and stop are blocks
  `FieldThread.perform` runs there); `BackdropRenderer` is `Sendable`, its inputs (tone, playing,
  still, palette) and its clock, energy and kept placeholder behind one `Mutex`, and the loudness is
  read from `HeardLevel`, an atomic `Features.heardLevel` writes. On the main run loop the field
  missed its frame whenever the main thread did (a poll published, a queue read landed, a lyric
  line moved), which read as the background stuttering now and then; the first live frame is told
  back to the main actor once per entry into a window, to retire the placeholder.
  A view that enters a window (a tab switched to, a page popped back to) would show black, or the stale frame it last presented, until the link's first tick, so each time it enters a window with a size, while the application is active, it lays over the layer a picture of the field 96 pixels across (`BackdropRenderer.placeholder`) and removes it 0.15 s after its first live frame; the field is slow and blurred, so the two agree. **The placeholder never waits on the GPU on the main thread**: a view returning to a window wears the one rendered off the main thread as it left (`keepPlaceholder`, kept until the palette or tone moves), and a fresh view, as Now Playing's is on every opening (the cover builds its backdrop anew, so a renderer's own memory was always empty and each opening rendered and waited in the zoom's first frame, dropping frames every time), wears the field's opening frame from `OpeningPlaceholders`, a process-wide memory of the last six keyed by palette, tone, stillness and size (`OpeningLook`; a fresh renderer's frame depends on nothing else), which `BackdropView.prepare` fills off the main thread on every song change at the size Now Playing last opened at, or before it has opened in this launch at the key window's (`unopened`), so the first opening has its frame too; it renders nothing while the application is in the background, where a command buffer fails, and the scene becoming active prepares the playing song again. A miss renders off the main thread and is laid in only if no live frame came first. `nextDrawable` is never asked for: a layer with a `CAMetalDisplayLink` raises an exception there, which no `catch` reaches. The link is paused when dormant, paused again after a still frame, and invalidated when the view
  leaves its window, and dropped and made again whenever the application comes forward and becomes active
  (`UIApplication.didBecomeActiveNotification` alone, `FieldDrawer.restart`, once: observing `willEnterForegroundNotification` too restarted the link twice back to back on every return; `AmbientField.cameForward` does the same at becoming active for its link and clears a draw that never completed, keeping the display link stopped whenever `motion == .frozen`), so a field never waits on a link the system stopped while the app was away.
  **A dormant field draws the frame it owes**: a look (palette, tone, stillness) whose frame has not completed
  (`BackdropRenderer.owesFrame`, the look stamped by the frame's completion handler) is drawn once and the link paused again,
  when it changes while dormant out of the background (`redrawIfResting`, gated on `foreground`, the scene not in the
  background, since GPU work there fails) and when the link is made again on coming forward. A song that changed in
  another app handed its palette to the renderer at rest, but the field stayed dormant through the switch back
  (the scene inactive) and showed the old song's last frame until the scene was active; a fresh renderer owes
  nothing, its opening frame being the placeholder's. The view draws at scale 1; the compositor
  scales the blurred field up.
- **A song change crossfades** the old field into the new over 1.2 s, eased in and out, in the shader;
  a change mid-fade starts from the blend then on screen.
  **Only a change the listener sees fades**: a palette that arrives while the scene is not active
  (`BackdropView`'s `fades`, `FieldBlend.show(fading: false)`) is shown at rest at once, and the
  cover's handover is skipped the same way (`ArtworkView.present`, `Handover`'s `.handover(value:)`
  modifier, all keyed on `scenePhase == .active`); the field also fades only while the playing song's
  change was seen (`Library.songChangeSeen`, whether the application was active when `derive` took the new song),
  so a palette landing late after coming back is shown at rest rather than faded from the old song's. The fade is timed by the wall clock, which runs
  while the display link is stopped, so a song that changed in another app finished its fade unseen
  and the cover then animated alone on coming back; now the field and the cover both arrive already
  changed.
- **Now Playing's intensity** (`AppearanceState.nowPlayingIntensity`, `nowPlayingIntensity` in the
  `appearance` defaults, 0.5, Settings › Appearance › Background › Now Playing) darkens or enriches
  the cover's field: `BackdropTone.nowPlaying(dark:intensity:)` leaves the tone as it was at 0.5 and
  moves the top lightness, chroma and vignette toward darker (down to half the dark tone's lightness,
  three quarters of the light tone's, 0.6 of its chroma) or livelier (lightness up 12 %, chroma up
  50 %, a lighter vignette). It applies to the moving `BackdropView`s (Now Playing, lyrics,
  visualizer), never to the still collection pages or the app background (*Strength*).
- **Energy** is the RMS of the visualizer tap (`Features.heardLevel`, worked out off the main thread
  with the read, `HeardSignal`), with a 120 ms attack and a 600 ms
  release, raising drift speed and blob size by at most a quarter. Paused, energy falls to zero and
  the drift slows to 18 %. The tap has three reference counts, `hearLoudness` (a backdrop), `hearBands`
  (a now-playing indicator) and `visualize` (the visualizer page), so none switches off another's; the observed
  `Features.samples` is assigned only while a visualizer page holds it, the scene is in the foreground and a song is playing (`visualizersWatching`; otherwise it is emptied and the page says to play a song), so thirty reads a second
  invalidate nothing behind Now Playing. The tap's loop runs off the main actor (`Features.tap`, a
  detached task): it writes the loudness to `HeardLevel` where it reads it, skips computing bands whenever
  no indicator is watching (`TapWatch.bands`), and hops to the main actor
  only to hand a watching visualizer its samples (`TapWatch`, atomics the main actor sets with the
  holders), so the backdrop's twenty reads a second wake nothing on the main thread. A backdrop holds it only
  while visible, active, moving and playing, so a paused page leaves the tap off; a tap that fails
  is asked again after 2 s, not at once.
- **Reduce Motion** draws one still frame (time frozen, no energy, no fade) and redraws only when
  the palette changes.
- **The now-playing indicator moves with the song** (`NowPlayingIndicator`, over the playing row's
  cover or in place of its number): four bottom-aligned capsules, low to high frequency, read from
  the same tap. While an indicator is watching (`hearBands`), the tap's loop splits each read into four bands (`HeardBands`, `ResonateLogic`: a
  Hann window and a radix-2 FFT with cached tables for 256-sample reads, falling back to Goertzel for non-power-of-two lengths, over bins 1–2, 3–6, 7–20 and 21–90,
  scaled with the read's length) and keeps them beside the loudness (`HeardLevel.bands`). While the
  scene is active, the song playing and Reduce Motion off, the indicator holds `hearBands` and
  reads them every 50 ms into `PlayingBars`, which levels each band against a reference of its own
  (its loudest, falling 0.15 dB a read, never under -60 dB, over a 24 dB span) so the bars move as
  much at any volume and in any mix, and eases toward each read (70 % of the way up, 35 % down).
  **The bars are Core Animation layers, never a SwiftUI animation** (`PlayingBarsLayers`,
  `PlayingBarsLayers.swift`, as the scrubber's fill is): `PlayingBarsView` holds four bottom-anchored
  layers and a `CADisplayLink` fixed at 20 Hz whose tick reads the bands and adds a linear
  `CABasicAnimation` on each bar's `bounds.size.height` from its presentation value, so the render
  server moves the bars between reads; the link exists, and `hearBands` is held, only while the
  view is in a window and not hidden beneath Now Playing (`liftedField || !navigation.nowPlaying`), so a row scrolled away or a list under the cover stops both. Animated by
  SwiftUI, four heights were laid out on the main thread at every display frame for as long as a
  song played, in every list showing the playing row and in Up next over the field. The ink is a
  value the row passes (`Color.worn` or white), resolved in `updateUIView`; the geometry is
  `PlayingBarsShape` (`ResonateLogic`). Paused, or under Reduce Motion, the bars settle on a
  still pattern (`PlayingBars.still`, over 0.3 s, at once under Reduce Motion); silence lets them
  fall to rest. Held by `PlayingBarsTests`.
- **Frame rate** follows what is moving (`BackdropView.rate`): 120 fps while playing, 60 paused,
  half that in Low Power Mode or a serious or critical thermal state (`ProcessInfo.sparesFrames`);
  30 (15 sparing frames) while a sheet is raised inside Now Playing's cover (`beneathASheet`: the
  sleep timer, zones, a playlist picker, sharing), which `NowPlayingField` reads, so the field
  half-hidden and dimmed behind it gives the sheet's presentation its frames;
  an inactive or backgrounded scene, or a view out of its window, draws nothing. The glass over the
  field is composited again at every frame the field draws, which a 120 Hz frame holds only with the
  rest of Now Playing cheap: the Metal layer is opaque (the shader writes alpha 1, so the compositor
  blends nothing beneath it), the lyrics are layers set per frame rather than views rebuilt
  (*Lyrics*), the scrubber's flow is a layer animation the render server runs (*Now Playing*'s
  `ScrubberFill`), and the field rests while the cover moves. Before those, 120 fps dropped frames and
  30 fps read as plainly low beside everything else.
- **The app background is one field for the whole app** (`AppBackdrop`, the
  `containerBackground(for: .navigation)` of every page; a clear one is drawn as the system's own, so
  a single view behind the `TabView` never shows). Every page's `AmbientLayerView` shows the same
  `CGImage`, rendered by the one `AmbientField` at scale 1 for the largest page in a window (as every
  `FieldPicture` is, into a linear texture over a shared `MTLBuffer` lent by `FieldBuffers`, three idle
  per size and four sizes, whose bytes the `CGImage` wears as they are and hands back when it is released,
  so a tick allocates no texture and copies nothing back from the GPU), so a
  pushed page, a tab switched to and a page popped back to show exactly the frame the page before
  showed, from their first frame: one picture is drawn per tick however many pages hold it, a page
  joining a window takes the latest picture at once (rendering one synchronously only where none
  exists at all; a page laid out at another size, as the keyboard or the search field's morph does,
  shows the held picture, which fills its bounds, and owes a draw at the new size on the display
  link only when it would stretch the held picture past 1.25 times (`FieldSize.stretches`; a page's bounds change by points every frame while the keyboard or the search field animates, and a draw each time was a constant stutter), since a synchronous draw waits on the GPU on the main thread), and no page holds a Metal layer or display link of its own. It ticks on one
  `CADisplayLink` at 10 fps (5 in Low Power Mode or a serious thermal state): the field drifts at
  18 % speed, under two pixels a frame, so a faster tick only made every glass surface over it
  composite again. It never reads the transport, so playing or pausing redraws no page's
  background. The palette is built around the accent colour (re-sampled when the accent changes,
  crossfaded at 30 fps for its 1.2 s), `BackdropTone.ambient` (dark floor 0.05 with a range of 0.10
  to 0.32, light floor 0.96 down to 0.80, chroma and range scaled by the strength, so system labels
  keep their contrast); a change of tone (light and dark, or the strength slider) is drawn at once off the main thread (only a page's first picture is drawn synchronously), so dragging the strength stalls no frame, and the link's rate is set only when it moves. The field's clock
  advances only while it flows: Now Playing's cover, an inactive scene and the background freeze it
  where it stands (`AmbientMotion.frozen`), so it neither jumps to another frame when Now Playing
  opens nor when it closes; *Moving background* off, or Reduce Motion, draws the still moment.
  **A frame the field owes is drawn however it rests**: nothing is drawn in the background (iOS
  turns the appearance over to snapshot the App Switcher there, and a command buffer fails), a
  draw skipped or failed is owed, a draw that lands is followed by the one owed meanwhile
  (`drawOwedAtRest`, frozen or not), and becoming active draws the field again (`cameForward`, the
  flow unmoved, so it is the same frame where nothing changed). A tone recorded while its draw
  failed, or one changed while another draw was in flight, used to leave the other appearance's
  picture, near white, until something else drew.
  `ThemedPage` on each stack's root and every `DestinationView` hides the scroll content background
  and sets that background. It stays frozen too (no display link, no render) while a page that draws its own backdrop is the top of the tab's stack (`Navigation.coversAmbient`: an album, artist, playlist, lyrics or visualizer page, as well as Now Playing and the whole Search tab, so nothing changes, redraws or re-evaluates in the first frames of the search field's widening); `AppBackdrop` reads it itself, so Now Playing opening or closing re-evaluates the backgrounds alone, not every page's `ThemedPage` and its container background in the zoom's first frame; it reads the strength and *Moving background* itself too, so `ThemedPage` reads only whether the background is on and dragging the strength re-evaluates the backgrounds alone. The strength and the intensity are written to the defaults 400 ms after they last move, not at every value a slider passes. `AppearanceState` keeps four settings in the `appearance` defaults,
  edited in Settings › Appearance › Background (`BackgroundView`, `Destination.background`, a page of
  its own beside `AppearanceView`): `themedBackground` (off, so a page is plain until the listener asks for the field), `movingBackground` (on; off draws the
  still frame), `backgroundStrength` (0.4), and `nowPlayingIntensity` (0.5, a section of its own on that page). A plain list's rows draw their own opaque fill, so each
  one is `themedRows()` (a clear `listRowBackground` while the background is on), keeping
  separators; a new plain list does the same. A settings page or tool (`ThemedList`, `ThemedForm`) has no cards (*Settings*). The one filled row, the
  Playlists shelf's *Party*, is `Color.themedCard`
  (white at 66 % in light, near-black at 62 % in dark), never a material: the field is already
  blurred, so a blur over it showed nothing. Sheets keep the plain `List` and `Form`. Pages with their own backdrop cover it.
- **Failure falls back to the gradient**: no Metal device, a failed compile or pipeline, or a
  uniform size the shader does not expect is logged in full at `.error` under subsystem
  `org.resonate.ios`, category `backdrop` (a successful compile logs its time at `.notice`), and the
  view draws two radial gradients from the palette's first two colours.

## Lyrics

`LyricsPane(track:compact:)` (`LyricsPane.swift`) is the desktop pane ported (`ui.md`'s lyrics
entries, `mobile.md`'s *Lyrics*): the same `TURN`, `Glide`/`Leg`, falloffs, cascade, arrival,
breath dots, word sweep and *END OF LYRICS* mark, with the same constants, arithmetic drawn from
`lyric_frame`. `LyricStage` (made once as the pane appears, never as a `@State` initial value, which is built on every parent body) holds the motion outside observation (only `beat` is observed, bumped
where a resting pane must wake) and turns a moment into a `LyricScene` of plain values (a row's
standing, inset, inks and wipe; the sheet's offset), about 0.1 ms a frame.

**The pane is drawn by Core Animation, never by SwiftUI views per frame** (`LyricLayers.swift`).
`LyricLayers` is a `UIViewRepresentable` over `LyricLayerView`, whose own `CADisplayLink` asks the
stage for each frame's scene and sets layer properties inside one action-free transaction, each
only where it moved: each line's text is typeset once (`LyricTypeset`, TextKit 1 at the column's
width, bold at the pane's size and leading) and drawn once into an alpha-only 8-bit glyph mask
over an ink layer, so a turn changes the ink layer's colour, the row's opacity and translation and
the sheet layer's position, and the word sweep is two `CAShapeLayer`s (sung, and the blending
letter) covering `enumerateEnclosingRects` of the wipe's UTF-16 range, rebuilt only when the range
moves; the breath dots and the end mark are layers of their own. **No text is set or drawn on the
main thread**: a sheet is typeset on its own serial queue (`LyricGlyphs`, user-initiated) into
`LyricShapes` for its sheet, width, measures, direction and caption size, the last four kept
(`LyricShapesKept`), so opening Lyrics again (Now Playing's mode inserts the pane afresh each time,
in the spring's first frame) typesets nothing, and a sheet not yet shaped shows nothing until it
lands, inside the arrival's fade; a row's glyphs are drawn on the same queue as it nears the pane,
those nearest the pane's middle asked first. A row is masked only while it turns or is swept: a
plain row whose ink held for two frames, or when the link comes to rest, is drawn again in that ink
(`LyricTypeset.tinted`, a fresh typesetting of the same text, never the shared one) and worn as the
ink layer's contents with no mask, since every mask is a pass offscreen at every frame the field
behind moves; only a swept row (its sung and blending letter over the ink) keeps group opacity.
The `LyricTypeset`'s TextKit objects are used under its own lock, since glyphs are drawn off the
main thread while the sweep reads its rectangles on it. Nothing is laid out, diffed or drawn again
in a frame: as SwiftUI views (a `TimelineView` rebuilding every row) the pane cost about 5 ms of a
120 Hz frame's 8 on the main thread, though two or three rows' bodies changed. `LyricLayout` places
the shapes for the pane's height (a row's breath room, padding, its side's column and the end
mark; a height change only moves the rows, and a width change shapes again), and hands every row's
frame to the stage as its measurement (`measured`, `measuredSheet`), so `landing()` and the scroll
bounds read the layer layout. A row more than a pane (at least 320 pt) beyond the pane's edges is
hidden, and twice that far its glyphs are released, so a long sheet holds a few dozen masks at
most. The edges dissolve through a `CAGradientLayer` mask (folding it into each row's opacity would
fade a row of several lines as one); the arrival fades the pane layer.

**The link's cadence follows the stage** (`LyricCadence`): while anything turns, a word-synced sheet
plays (its sweep) or a hand holds or flings the sheet, it asks 120 Hz (80 at least); a line-synced
sheet playing with nothing turning ticks at 20 Hz (`lineSyncedTick`) until a landed frame differs
from what the turns aim at (`unfollowed`, which `isMoving` includes), so a line change starts within
a tick; with nothing moving it pauses, and a `beat` bump (a frame landing, a drag beginning,
*Follow*) wakes it through `updateUIView`. The lyrics ask 120 Hz only while they move; the field
behind them keeps its own rate (*Frame rate* under *The backdrop*), which it holds only while the
pane over it stays cheap to composite. Each frame is drawn for the moment it is shown: the tick
reads the link's `targetTimestamp` (at most 50 ms ahead), never the moment the callback happens to
run, which wanders with the main thread's load, and a frame is never drawn for an earlier moment
than the one before it.

**Touch stays in SwiftUI**: a `DragGesture` (at least 10 pt, simultaneous with the cover's own
dismissal) and a `SpatialTapGesture` on the representable feed the stage; a tap is resolved to a
line by the layer layout through `LyricHits`. A `UIPanGestureRecognizer` on the layer view (tried)
never received the drag inside the full-screen cover. The sheet's offset is the stage's, not a
`ScrollView`'s: a vertical drag moves it (rubber-banded past the ends, released into a `Leg`
launched at the finger's pace), opens the falloff out, offers *Follow* (a glass button present only
while offered), and following returns `HANDS_OFF` after the last touch. VoiceOver reads one
`LyricLineElement` per line (its text, its time, selected while lit, activating it seeks; each frame
rewrites only the elements whose `LyricLineDescription` moved, a frame rounded to whole points), framed
where the line is drawn, and three-finger scrolling turns a page.

**A hand on the lyrics moves the controls away, as Apple Music does** (`ControlsTuck`,
`PlayerViews.swift`): in Now Playing's one-column layout with Lyrics shown (not in two columns, at
the fold, or where the layout scrolls), a drag of the sheet slides the scrubber, the transport row
and the mode row down by the band they stand in and fades them (`ControlsTucked`, in the cover's
reshaping spring, a fade under Reduce Motion, untappable and hidden from VoiceOver while away), and
they come back when following resumes (`HANDS_OFF` after the last touch), on *Follow*, on a line
tapped and on a change of mode. The stage reports it as `LyricScene.handsOn` (`placed` and not
following, so an unsynced sheet moves them too, where `offersFollow` is synced only), told through
`LyricLayers`' `handsOn` once it changes. While VoiceOver runs they never go. The controls keep
their identity in the layout's one `VStack`; only offset and opacity move. **The pane never
resizes for it**: in that layout the pane reaches under the controls by a constant band
(`ReachingUnderTheControls`: from the pane's allotted foot to the column's, measured in the
column's coordinate space outside the negative padding, so the measurement does not move with
it), and the lyrics aim above that band (`LyricFoot.aimed`: the layout's edges, the stage's
centring and its scroll bounds all read the pane less the foot), so following lands where it did
and nothing is laid out again when the controls go. Only the fade mask moves: it ends above the
controls while they are shown and reaches the pane's foot while they are away (`LyricFoot.fade`,
`LyricFootTests`), changed by Core Animation over the spring's length, so the main thread draws
nothing per frame. `LyricTouchArea` keeps gestures and accessibility frames above the covered
band while controls show, including in gaps between controls. A tap also checks the presented
fade's end so a line still masked during the move cannot seek. The move asks 120 Hz for its length
and rests the field (`FieldRest.tucking`), as a mode change does. Laying the pane out at a new
height every frame threw its layout away and redirected the glide each frame, so neither an
animated height nor a resize is used. **What stands where there are no lines is centred above the
controls** (`ClearOfTheControls`: the band taken off its foot, and the controls brought back, since no
sheet is left to say its hands are off): centred in the whole pane, *No lyrics* sat low against the scrubber.

**The pane carries a *Sing along* pill for the song playing** (`SingAlongControl`, `SingAlongControl.swift`,
an overlay at the pane's top trailing corner in both the compact pane of Now Playing and the Lyrics
page, drawn only for a song that is the one playing and not served, so no layout of the transport area
or the tuck moves for it). It is a glass capsule button (tinted worn when on, a checkmark added under
*Differentiate Without Color*, `isToggle` with *On* or *Off* as its value) that reads the shown zone's
`sing_along` from the snapshot (`Snapshot.singingAlong`, `SingingAlong`, in `ResonateLogic`) and presses
`setSingAlong` through `Library.request`, so it shows what the engine published and keeps no state of
its own. A refusal (`SingAlongRefusal`, worded by `SingAlongRefusal.words` from the `lyrics.sing-along.*`
strings) is said beneath it and is the button's hint, and the pill stays pressable, so a choice made
on a mono song can still be turned off (`SingingAlongTests`). The boundary keeps the choice per zone
(`mobile.md`'s *Lyrics*).

**A song is given lyrics by hand** (`LyricWriter`, `ToolViews.swift`): the Lyrics page's *No
lyrics* state offers *Add lyrics…* and its toolbar menu (*Refresh* while online, then *Add
lyrics…*) opens the same sheet: a monospaced editor with a
`PasteButton` (no pasteboard prompt), plain text or LRC, kept through `Features.keepLyricText`
(`keep_lyric_text`), which reads the sheet back and says what happened: kept, unreadable, or left
alone where the song's lyrics are as detailed (the boundary keeps a sheet only over a less detailed
one). Typing makes the sheet refuse a swipe down, so what was typed is not dropped.

`LyricClock` steers wall time toward the snapshot's position projected from when it was heard (a
track change, pause or drift past 250 ms takes the position as is): the position is extrapolated
per display frame from the 250 ms poll's reading, never held between polls, and never read from
`Features.tick`. The pane's body never reads `PlayClock`: `LyricSetting` carries the clock and the
playing song (`LyricHeard`), and `LyricLayerView` watches `positionMs` itself
(`withObservationTracking`, registered only while in a window, awake and paused, and re-armed when `pace` pauses its link) and draws at once when the clock moves (a ticking link's next frame reads the clock anyway, and skipping registration while ticking or off-screen avoids four main-actor wakeups a second; a pane left open behind a locked
screen drew a frame at every background poll), so a poll redraws a frame, not the
pane's SwiftUI body; nor does it read the whole environment, the accent being resolved in
values holding only the scheme and contrast. **The frame drawn is the frame of the tick drawing it**: `kept_lyric_frame` answers
from the sheet Rust already holds (a lock and the arithmetic, no SQLite) on the main actor inside the
tick, so the word sweep moves every display frame; only a sheet not yet held is asked on its own
serial queue (`LyricFrameSource`), never `Work.inOrder`, one in flight and the latest owed, landing on
the main actor through a closure built `nonisolated`, since that ask may read the catalog. An
asynchronous frame was one or two display frames old and landed on alternate frames at 120 Hz.
Lines seek only while the pane's song is the one playing; Reduce Motion snaps glide, rise and
cascade but keeps the brightening. `compact` is the pane embedded in Now Playing: smaller words,
tighter gutters, no chrome. Ink follows the system's legibility settings (`LyricLegibility`): under
Increase Contrast or Reduce Transparency the unlit ink is the lit ink, unsung words sit at 70 % and
no line stands below 85 %; otherwise a sheet with nothing lit (unsynced, or the song not playing)
stands at `ADRIFT` 0.8 over the 0.5 muted ink, since 0.45 over it read at 22 %. `LyricsView` adds
the backdrop, the toolbar's menu (refresh, add lyrics) and the `LyricAttribution` badge.

## Artwork and details

- **The lookup starts itself and runs only with the app in front** (`Enrichment.swift`): `Enrichment.begin` asks
  `start_enrichment` once the player opens (`Features.initialize`), after a scan
  (`Features.scanned`), after songs land from another device or a download, when online features
  turn on and when the network becomes unmetered. It is refused while "Fetch artwork and details
  automatically" is off (`enrich-automatically`, on by default) or, with "Only on Wi-Fi"
  (`enrich-unmetered`, off by default), while the path `NWPathMonitor` reports is expensive or
  constrained, for a song landing from a download or another device as for any other start; a
  metered network then stops the pass. Both keys live in the `library-features`
  suite. *Look up on a metered connection* (`enrich-on-metered`, off) sits beside it and
  `Features.setEnrichOnMetered` hands it to `configure_enrich_on_metered`; the boundary's gate, not
  this one, decides what a lookup may ask. Each start also seeks the playing song, and `Features.tick` hands every song change to
  `Enrichment.playing`, which calls `seek_enrichment` while a pass runs. A song a download landed
  (`Enrichment.landed`) is looked up before the rest by the boundary itself, in a running pass
  and in every later one (`android.md`'s *A download is looked up first*).
- **A pass never runs in the background**, where its network and decoding beside playing music got the app killed: `.background` (`Enrichment.wentToBackground`, under a plain `BackgroundHold` while the threads join) asks `pause_enrichment`, which leaves the mark, and coming forward (`cameForward`) starts it again, carrying on a refresh; a start asked while away, a background launch's included (`away` reads `applicationState` at first), is owed to coming forward the same way, unless *Only on Wi-Fi* then holds it. Every start, stop and pause takes its turn on one lane (`inTurn`), so a start in flight is paused after it lands and a pass joining is never overlapped by the next. `.inactive` (Control Centre, a call banner) pauses nothing. An artist page's `learnTheDiscography` (its releases, songs and sleeves) is keyed on the scene being in the background too, so leaving cancels its loop after the batch in flight and coming back asks on from where it stands; a single ask a listener made (the Inspector's `enrich_track`, an album page's or a release sheet's one read) is left to finish.
- **The status is polled every 2 s while a pass runs and the scene is active**: going inactive
  cancels the poll (the pass goes on in Rust until `.background`), coming back reads the status once and resumes it.
  The line reads "Finding artwork and details · N of M", "Artwork and details up to date" or the
  `EnrichmentStop` in words; a finished pass refreshes the library once, and one that ended while the scene was away is settled the same way when it comes forward (`Enrichment.read`, `unsettled`). Switching *Fetch automatically* off, or *Only on Wi-Fi* on while the path is metered, stops a running pass. Settings' *Artwork and
  details* group (shown while online) holds both toggles, "Look again for missing covers"
  (`ask_again_for_covers`, then a start), the line and Stop. Library tools' "Refresh artwork and
  details" confirms with the song count, stops any pass and starts one with `refresh`, and offers
  Stop while it runs. The Inspector's button is the one-song `enrich_track`, and *Clear and fetch
  again* beside it and in a song's context menu (`SongPages`, while online) is `refresh_track`
  (`Features.refresh`, on `Work.aside`, sharing `enriching` with the lookup; `android.md`'s
  *Online and downloads*); no lookup posts a banner per song.
- **Pictures refresh by the changed-art revision**: every status poll, scan, landing and
  single-song lookup asks `art_changed_since` from the last revision (the first answer only sets
  the baseline, judged by whether a revision was held when the ask was made, so two overlapping
  first asks both only set it); the named songs alone have their `ArtStamp` bumped, which
  `ArtworkView` and the backdrop key their `.task` on. Each song's stamp is an observed object of
  its own (`Features.artGeneration(of:)` reads only that song's), so a cover found for one song
  redraws that song's views, not every artwork on screen. Portraits are stamped per artist the same
  way (`Features.portraitGeneration(of:)`), and since the status reports only how many portraits
  are held, a rise in `portraits` bumps the stamps of the artists whose portrait was asked and found
  missing (`portraitsLacking`) and no other, so a portrait found redraws that artist's circles, not
  every one on screen. A circle shows the song's cover already held and goes on to ask for the portrait
  unless the artist is known to have none (`Features.lacksPortrait`), so a cached cover never stands in for a portrait held. Past 4096 changes in a session, or 20 000 stamps, the stamps are dropped and
  `artEpoch` (`portraitEpoch` for portraits) stepped, which every generation includes.
- **The cache decodes to the size drawn** (`ArtworkCache.swift`): `ArtworkView` measures itself
  (`onGeometryChange`), multiplies by the display scale and rounds up to a bucket of 96, 192, 384,
  512, 600, 768 or 1024 px (600 holds a two-column grid's cover and Home's 200 pt card at 3x, which 768 decoded at 1.6 times the pixels); an entry is keyed by picture (or portrait) and bucket, so the twelve songs of an album decode one
  image: a song is first mapped to its picture id (`artwork_picture`, one cheap query, remembered per song,
  revision and generation in `PicturesOfSongs`, at most 20 000) and the bytes are read by picture id
  (`picture`) only when that picture is not decoded at the bucket. Nothing is tracked per subject:
  a changed picture is a new id and a changed song a new key, and `NSCache` evicts what is left.
  The picture lookup runs at most 4 at once (its own `DecodeSlots`), so a fast scroll never piles
  blocking catalog reads onto the aside queue, and `CGImageSourceCreateThumbnailAtIndex` decodes on
  `Work.onScreen` (user-initiated, apart from `Work.aside`'s utility work) with the bucket as its
  largest edge, at most 4 at once (`DecodeSlots`, an actor); a cover a service serves is fetched first
  under slots of its own (`ArtworkCache.fetched`, 6 at once) and only then takes a decode slot, since
  a fetch made inside one held every local cover behind a slow server; requests for one key join one task, a view
  that disappears leaves its wait, and the last to leave cancels a decode still waiting for a
  slot. Pictures are decoded display-ready (`preparingForDisplay`), so nothing converts them on the
  main thread at first draw, and cost their bitmap bytes against 160 MiB (`DecodedPictures`; a 96 px
  row about 36 KiB, a 512 px shelf 1 MiB); a song without a picture is remembered as missing until
  its art changes. **A held picture shows in the frame the view appears**: `ArtworkView` asks
  `cachedArtwork`/`cachedPortrait` (a synchronous read of the same cache) as soon as it knows its
  bucket and before any await; only a picture that had to be decoded fades in (0.2 s), so rows
  scrolled back into view never pop. **A view's bucket only grows, and grows once it settles**: a
  smaller measure keeps the picture shown, a larger one already held swaps at once, and one that
  must be decoded waits 300 ms of steady size, so a cover zooming between Now Playing's layouts
  does not decode at every bucket it passes. `ShownArtwork` (the last picture per song, for a view's first
  frame before it is measured) keeps 64 MiB. **Every ask names its bucket**: the
  palette sample (32 by 32) reads the 192 px tile and the lock-screen artwork the 384 px card first,
  never the 1024 px full size into the cache, which cost about 4 MiB cached and evicted row
  thumbnails: a lock-screen bucket above the card is decoded by `unkept` (the same picture lookup
  and decode slots, nothing kept) and held only by `NowPlaying`'s `LockScreenArtwork` until the song
  changes. A circular `ArtworkView`
  (`ArtworkView(track:corner:circle:)`, artist rows and headers) shows `artist_portrait` for the song's `artistMbid`
  first and falls back to the album's picture. It clips with the concrete shape
  (`ArtworkClip`: `.circle` or `.rect(cornerRadius:style:)`), never an `AnyShape`, which hides the
  rounded rectangle from SwiftUI and turns the clip into a mask drawn offscreen (the online placeholder tile wears the same clip).

## Downloads

- **`DownloadQueue` runs jobs by the boundary's job number** (`DownloadQueue.swift`): `enqueue`
  begins one job per song not already queued (`begin_download`), two run at once and the rest
  wait. A job asks `find_download` with every account that is on and ready
  (`Features.downloadAccounts`, `ProviderAccounts.asked`), keeps a renewed TIDAL token on the TIDAL
  account (also from a find that failed, so the next job does not start from a token already spent), creates the destination with `Folders.fresh` on `Work.aside`, journals its URI, copies
  (`download_offer`), indexes (`index_download`), drops the journal entry, seeks the new song in the
  lookup and refreshes the library, the wants and the changed art. With no ready account nothing is
  begun and the downloads row offers "Set up a download source" until one is ready; a job's row
  names the provider that delivered.
- **Every provider is configured at once, as on the desktop** (`ProviderView`, Settings' *Download sources*): one section per
  `MusicProvider.every`, each with its switch, its own credentials and Save, and a status
  (`DownloadAccount.readiness`): Monochrome and hifi-api are always ready (a blank server is the
  hosted service); Subsonic and Jellyfin need a server, user and password (the desktop's three; a Jellyfin account is browsed and played in place and never asked for a want); TIDAL a client
  ID and refresh token. Every provider is on until switched off. Last on the page, *Stream and
  download* (`ServiceRolesSection`) draws a toggle for each role each reachable service offers
  (`service_backends`), kept in `ServiceRoleChoices` as the ones turned off (`service-roles-off`,
  `tidal:stream`), so a service met later has both on; a service with both off stays listed there. **The boundary races them**, so
  `every` is the desktop's registration order (Subsonic, Jellyfin, TIDAL, hifi-api, Monochrome) and accounts
  are passed in it: the desktop has no order of the listener's, so neither does the phone.
  *Sign in with TIDAL* shows the code and its link while `finish_tidal_authorization` waits on
  `Work.aside`, with *Cancel sign-in* beside it: `cancelTidalAuthorization` calls
  `cancel_tidal_authorization` (`mobile.md`'s *TIDAL sign-in*), frees the button at once and steps
  `tidalRequest`, so whatever the cancelled attempt answers later is dropped.
- **Accounts are one keychain item**: `download-accounts`, a JSON list of every provider's account
  (provider name, server, user, password, client ID, secret, refresh token); the switched-off
  providers are `download-providers-off` in `library-features`.
- **The network is reported, and downloads may wait on it**: `Features.watchNetwork`'s
  `NWPathMonitor` hands every path to `ConnectionMeters.of(satisfied:expensive:constrained:)` (an
  unsatisfied path is `Unknown`, an expensive or constrained one `Metered`, else `Unmetered`) and
  `Features.networkChanged` calls `report_connection` with the latest. *Download on a metered connection*
  (`download-on-metered`, on, Download sources, read and kept through `MeteredDownloads`, which reads
  an older `stall-downloads-on-metered` the other way round) is `configure_download_on_metered`;
  the 250 ms poll reads `downloads_wait_on_the_meter()` into `DownloadQueue.waitsOnTheMeter`, and the
  Downloads screen and its summary say *Waiting for a network that is not metered*.
- **Progress is polled every 250 ms while a job runs** (`download_progress`): a percentage where the
  provider gave a length, else the bytes received. A job is assigned only when the poll changed it (`update`), so a job finding, validating or stalled redraws nothing. Cancel calls `cancel_download` for that job
  alone; a failed or cancelled job deletes only the document it created and shows the boundary's
  sentence (`explained`) on its row, never in the banner, with "Try again"; a finished one offers
  Play and Go to album.
- **A download that breaks off resumes, whatever ended it** (`mobile.md`/`android.md`'s partial downloads): a
  cancel, a failure, the continued-processing task's expiry or a kill leaves the document to be
  deleted and its journal entry to go as before, but the bytes already received are kept by Rust in
  `download-partials/` (left out of backups, `Backup.leaveOutDerived`), so "Try again", the wants loop
  or the next launch's retry is a new job that finds them, asks the server for the rest with `Range`
  and shows the progress from where it was. The Swift side keeps no partial of its own and is not
  told: `begin_download`, `find_download`, `Folders.fresh`, `download_offer` are called as ever. The
  document `Folders.fresh` makes is created only after the find, so a retry of a resumed song
  creates its document and the copy of the kept bytes into it is quick; a provider that cannot
  range (TIDAL's DASH) starts again as before.
- **Saved for later queues into the same jobs**: "Download all missing" enqueues every want not
  held, each row leads with a placeholder tile, keeps title and artist · album to a line each and
  ends in a Download icon (Remove is its swipe), a held row reads "In your library", and pulling to
  refresh reads the matches again.
- **An online song row downloads on a tap** (`OnlineSongRow`): the whole row is the button, which
  stows the keyboard and enqueues the one song, and it carries no glyph at its trailing edge: a
  search result's arrow, ring, check or retry beside every row read as a column of controls, so
  its standing is said by the caption alone, which reads `DownloadStanding.of` (the latest job of
  the song by `SearchSong.id`, or the library holding it): nothing to start, "Finding a match" or
  the percentage while it finds or downloads, "In your library" once held, and the reason in red
  after a failure or "Cancelled" after a cancel, where a tap starts it again. A download under way
  is cancelled from the row's context menu or VoiceOver's action (*Cancel download*, while
  `DownloadStanding.cancellable`), never by a tap on the row.
  A held result plays its local song on a tap and draws its artwork. The completed job supplies
  that song immediately; `match_local_song` resolves earlier downloads through the catalog's
  identity and name matching on `Work.onScreen`, refreshed when the song or catalog changes.
  *Save for later* is the row's swipe and context menu entry beside *Download*
  (`DownloadStandingTests`).
- **Wants are asked on their own while the scene is active** (`DownloadQueue.askForWants`): the loop
  reads `next_wanted_due`, sleeps until then held to 30 s at least and 30 min at most (the
  desktop's `RETRIES_ASKED_AT_LEAST` and `ASKED_EVERY`), then enqueues `poll_wanted_due`'s songs into
  the remembered folder, only while online, on a network that is neither expensive nor constrained
  (Cellular and Low Data Mode wait), outside Low Power Mode, with a ready account, a service left on
  for downloads (`everyDownloadTurnedOff`) and a remembered writable folder (`mayAskForWants`): it never raises the folder sheet or the provider notice. A song it asked is not asked again on its
  own for 30 min, so a provider that stays away cannot pile failed rows up. It ends, rather
  than waking every 30 s, when any of those conditions fails, nothing is due, the scene goes
  inactive or the switch is off, and restarts on any change of wants, accounts, providers, folder
  list, online, network cost or Low Power Mode. Each loop knows its generation, so a task that
  finishes after a restart never clears the loop that replaced it. "Download saved songs automatically" on Saved for later
  (`download-wants-automatically` in `library-features`, on by default) is the switch.
- **The journal is a list**: `unfinished-download` holds the URIs of every job's document still
  being written, removed one by one as each lands or is deleted (`Folders.delete` answers whether
  the file is gone, and an entry whose file could not be deleted stays); on the next start each is
  deleted unless the catalog already indexes it (a kill between `index_download` and the journal's
  removal left a song, not a fragment), and where the catalog cannot be read nothing is deleted.
  A single string left by an older build is read as a list of one. A song is held from the moment
  it is asked (`beginning`, before `begin_download` answers), so a double tap or *Download all
  missing* beside the wants loop makes one job.
- **The destination is remembered**: `download-folder` in `library-features`; the folder sheet
  appears only when none is kept or it is no longer readable and writable, with "Remember this
  folder" on by default; Downloads offers "Ask for a folder each time".
- **A running job continues in the background as a continued-processing task** (`BackgroundHold`,
  also the sync transfers' hold): `hold(true)` begins a plain background task and, while the app
  is active, submits a `BGContinuedProcessingTaskRequest` (`org.resonate.ios.downloads.<uuid>` or
  `.transfers.<uuid>`, strategy `.fail`; both wildcards are in `BGTaskSchedulerPermittedIdentifiers`
  and registered on the main queue in `ResonateApp.init`). Once the system starts it, the plain
  task ends and the system's progress shows the batch: each job a thousand steps, settled whole,
  running by its fraction, "N of M songs" (transfers: bytes received of the known sizes, "N songs
  left"). `hold(false)` completes it; a refused request leaves the plain task alone. Either
  expiration handler, built `nonisolated`, cancels every running job and pauses the waiting ones
  until the scene is active again, so each cancelled job still deletes its document and its journal
  entry, or the next start does, and the continued task completes unsuccessfully.

## Services played in place

- **The Server page (`Destination.server`, a row under Settings' *Online & services*) browses and plays every service that plays in place** (`mobile.md`'s *Services
  played in place*; `ServerViews.swift`, `ResonateLogic/Served.swift`). `Features.servedAccounts`
  is `ProviderAccounts.served(online:hosted:)`: the download accounts on and ready, none while
  online is off, and a hosted Monochrome or hifi-api (`DownloadAccount.isHosted`) left out while
  hosted services are declined, so declining changes the list the boundary is handed. A change of
  providers, online, hosted services or a service's roles calls `serve_from` (`servedChanged`, a
  `ServedBinding` of the accounts and the roles compared with the last one given), reads
  `service_backends`, steps `servedGeneration`, which every cover and page keys on, and offers `served_services` to
  `Features.served`, a `ServedChoice`: the services in the boundary's order and the chosen scheme,
  kept while that scheme is still served, else the first. Every read binds the accounts again first
  (`Features.serverAnswer`, on `Work.aside`; `serve_from` is idempotent for one list), so a browse
  never races the change. **It is no tab**: the row shows only while `Features.serving`
  (any service served), and the page is taken off the Settings stack when the last service goes
  (`leaveServer`). Its pages are
  `Destination.served(ServedPlace)` (an artist or an album, kept in the scene's navigation). The
  root shows a segmented chooser only while more than one service is served, then the chosen
  service's `served_first_page` (Subsonic's artists, TIDAL's favourites, else nothing and an
  invitation to search) in the sections a search answers in (`ServedFoundRows`: artists, albums,
  songs), and searches that service on submit (`.searchable`, `served_search(scheme, words)`). Monochrome and the keyed `resonate`
  server answer only a search, and a browse a service does not offer, or a Monochrome cover, fails
  with the boundary's sentence or the placeholder. An artist page is a header
  (`ServedHeader`: cover, name, summary, Play and Shuffle, as `CollectionHeader`) and a shelf of
  albums; an album page lists its songs numbered by the service's track number, a row playing the
  album from it. Every row has Play, Shuffle, Play next and Add to queue in its context menu and
  Play next and Add to queue as its leading swipe (`ServedActions`), but where its service may not
  stream (`ServedChoice.plays`): there a song is shown and is no button, and a page's Play, Shuffle
  and More menu are not drawn; an album or artist is expanded
  to its songs (`served_song_uris`) before it is played or queued (`Library.playServed(expanding:)`),
  and a song plays the list it was pressed in (`Library.playServed(_:at:)`, `load_served` then the
  transport as `play(_:at:)` does). A queue holding served rows is saved and resumed by the
  boundary like any other. **A served row has id 0**, told by `Track.isServed` (id 0 and a uri
  whose scheme is one of `PlayedInPlace.schemes`: `subsonic`, `jellyfin`, `tidal`, `resonate`, `hifi-api`,
  `monochrome`, each `<scheme>:track/<id>`, `album/<id>`, `artist/<id>`); anything keyed by song id
  keys it by `Track.pictureKey` (its uri) instead: the
  artwork views (`ArtworkLoad.served`, `pictured`), the backdrop's palette memory and the lock
  screen (`NowPlaying.artworkFor`). Its cover is `ArtworkSubject.served(uri)`, named by uri, generation
  and bucket, asked through `Features.servedCover` (`served_cover`) and held in the same
  `ArtworkCache`, so `ArtworkView` draws it in the queue, the mini player and Now Playing and
  `NowPlaying` hands the same picture to `MPNowPlayingInfoCenter`; `ServedCoverView` draws a cover
  the browse names by its own cover name, the held picture in the frame it appears (its body reads
  `cachedServedCover` where its own state holds none) and nothing from a load that was cancelled. A served row has no heart, no lyrics, no details, analysis,
  share, tags, playlist or album and artist links (`SongPages`, `SongDestinations`,
  `LyricsPane`, the queue row's menu and *Save queue as playlist* leave it out),
  and removing one from the queue offers no Undo (`ServedTests`). **A party's streamed row is id 0 with a `party:<row>.<extension>` uri**, told by
`Track.isStreamed` (`Track.isUncatalogued` is served or streamed): its picture is keyed by the uri and
`Track.artRevision` (the party) and asked through `Features.servedCover`, which calls
`streamed_cover` for it and remembers nothing where the head has not arrived, and its lyrics pane
runs on `Track.lyricsKey` (the boundary's `StreamedKey`), which `LyricHeard`, `LyricsPane` and
`LyricsView` use in place of the id (`ServedTrackTests`, `LyricHeardTests`). **Its listens are counted by the
  boundary and its star is the service's own mark** (`mobile.md`): a song row whose
  `ServedSong.favourite` is not nil, and `FavouriteButton` for a served row whose service
  `keepsFavourites(of:)`, draw `ServedStar`, toggled at once and put back with the notice if
  `Features.favourServed` (`favour_served_song`) fails; the heart of a library row is untouched.

## Listen

- **Listen names the song playing around the iPhone** (`Listening.swift`, `ListenViews.swift`), the
  desktop's Listen sheet (`ui.md`) on the microphone: a sheet (`Navigation.listening`, medium and
  large) opened from Library tools'
  *Listen*, recording at once; closing it
  or the scene going to the background stops a recording and drops the ask about it.
  `Listening.stage` walks `ListenStage` (recording, asking, then found, unknown, silent, unreached,
  offline, denied, failed); `ListenNext.after` is the desktop's `then`: a miss or a silent clip is
  recorded again up to `triesOnAMiss` (3), a service out of reach is said at once. *Keep listening*
  records another clip `followedEverySeconds` (20) after a named song or the last miss, keeping a
  song whose `HeardSong.key` (folded title and artist, made in Rust) matches quietly. A new run
  awaits the previous task first, so a cancelled recording's cleanup never lands inside the next
  one; the recognise call is raced against cancellation (`OnlyOnce`), so closing the sheet while
  *asking* frees the next run at once and the late answer is dropped, and the stage turns to
  recording on the tap itself, so extra taps start nothing. *Keep listening* ends where a clip
  cannot be asked (a service out of reach, a failure, offline), saying why, instead of recording
  every 20 s. Resonate pauses when it listens, since the microphone would only hear it. A found song is a card (cover decoded on `Work.aside` through `ArtworkDecoder.thumbnail` at the card's bucket, never at the picture's full size, title, artist, album · year, the
  naming service) with *Find it* (the Search tab, Your library, artist and title typed), *Open*
  where the service gave a link and *Listen again*; the last eight stay as *Heard earlier* for the
  run, and a new song is felt (`sensoryFeedback(.success)`).
- **`Microphone.record`** asks `AVAudioApplication` for the microphone (`NSMicrophoneUsageDescription`),
  switches the session to `.playAndRecord`, `.measurement` with A2DP kept, through
  `NowPlaying.beginListening` (an activation refused puts `.playback` back at once; a session
  interruption or an engine configuration change ends the clip with `MicrophoneFailure.interrupted`,
  never a short clip spending a try) (route changes are not reported to Rust meanwhile, so the rate the
  category moves costs no reopen of the output, only the one report on `endListening`),
  taps `AVAudioEngine`'s input as a mono mix into a `ClipSink` (the engine built, started and
  stopped on `Work.inSession`, `OpenMicrophone`, since each is a call into the audio server) (a `Mutex`, its tap block built
  `nonisolated`) until 12 s are held or 3 s past that, and hands the samples and the input's rate to
  `recognise_heard`. `NowPlaying.endListening` puts back `.playback` and, with nothing playing,
  deactivates the session so another app's audio may resume.
- **The AudD token** is the keychain's `audd-token` (read on `Work.inSecrets` when Listen is first
  made, and awaited before a clip is asked), typed in the sheet's *Recognition* section;
  blank, only Shazam is asked (`online.md`).

## The welcome tour

**A new listener is welcomed once, over the tabs** (`WelcomeTour.swift`): a full-screen cover of six
steps, *Welcome* (the five bars of `ResonateMark` with rings rippling out of them, and what the player
promises), *Look*, *Library*, *Accounts*, *How it works* and the summary, with the progress as a row of
capsules (one element for VoiceOver, *Step 3 of 6, Bring your music*), *Skip setup* at the top of every
step but the last and *Back* and *Next* at the bottom (*Get started* on the first, centred since nothing stands beside it, *Start listening*
on the last), in a `GlassEffectContainer`, stacked under accessibility sizes. Each step is a scroll
view of unboxed groups, so large text scrolls rather than clips, and its title is a header VoiceOver is
moved to as the step arrives. A step slides in from the side it lies on (mirrored in Hebrew, the edges
being leading and trailing) while the one left recedes and fades: a removal transition is read from the
view as last drawn, so one keyed to the direction would leave the wrong way after a turn back; Reduce
Motion makes both a cross-fade and stills every drawing. Behind it is the app's own `AppBackdrop`, or
the plain ground when the background is off, so the background chosen is seen at once.

- **Nothing is set up twice.** *Look* is `AccentSwatch` over `AppearanceState.wear` and three tiles
  (flowing, still, plain) writing the two switches the Background page writes; *Library* is the
  document picker into `Library.chose`, the one way a folder is granted (the root's picker goes through
  it too), with the folders chosen and the scan's count live from `Library`; *Accounts* is the Online
  switch (`OnlineSwitch`) and a row for each of `WelcomeAccount` (Download sources, Scrobbling,
  Spotify, Device sync), whose line is the status the Settings row shows (`SettingsPlace.status`) and
  whose page opens in a sheet as Settings opens it (`AccountSheet`, `DestinationView` in a stack of its
  own). A row counts as signed in by `WelcomeAccount.setUp`: a provider other than a hosted one, a
  ListenBrainz token or Last.fm session, a Spotify sign-in, another device paired. *How it works* is a
  page view of `GuideCard`s (Home and the library, playing and zones, the sound, lyrics and analysis,
  together), each a drawing of shapes and symbols animated by a `TimelineView` only while its page
  shows. The summary is `WelcomeSummary`. The order of steps and cards is `WelcomePlace` (`WelcomeTests`).
- **When it shows is `ResonateLogic`'s `Welcome.owed`**, asked once in `ResonateApp`'s init before
  anything else runs but the lab's launch argument, which owes no tour (*Lab scenes*), and kept as `welcome` (`owed` or `seen`) in the `library-features` suite
  (`WelcomeStore`). With no marker the install is weighed by `InstallTraces`: a stored setting in any of
  `Erasure.suites`, one of `keptByAnEarlierLaunch` in the support folder (the catalog, which every
  earlier build opened at its first launch, and the folder bookmarks) or an account in the keychain
  (`AccountStore.holdsAnAccount`, every secret but the sync code, which each launch mints) means an
  install that predates the tour, marked `seen` and never shown it; nothing at all is a fresh install,
  marked `owed` at once so what it then chooses does not make it look old. A keychain that cannot be
  read (before the first unlock) decides nothing that launch. `owed` stays until *Skip setup* or *Start
  listening* writes `seen`, so leaving midway shows the tour again next launch with whatever was set
  still set, and a value a newer build wrote reads as `seen`. `Welcoming` presents it as the root
  appears, without the cover's slide, and a link opened (a widget, a shared playlist, a party) closes
  it unrecorded, since the listener came for that. *Erase all data* empties the suite, so the next
  launch weighs the install again. Settings › App › *Welcome tour* opens it again (`SettingsPlace`'s
  `welcome`).
- **Its first step has been seen on an iPhone** (`-page welcome`); the build and the host tests hold the other five.

## Settings

- **The Settings tab is a stack of pages, one row each** (`SettingsView`, `SettingsViews.swift`),
  Android's groups and words (`android.md`). A large leading title stands in the bar and the search field
  always shows beneath it. **The page leads with what is being heard through** (`SoundingThrough`): the
  output's name in heavy type over its rate and channels in the `spec()` style, opening *Audio output*, whose
  row the *Sound* group leaves out (a search finds it as a row like any other). Then *Sound* (Equaliser, Sound
  processing, Playback, Sleep timer), *Library* (Music folders, Artwork and details, MusicBrainz copy, Manage storage), *Online &
  services* (Online features and Explore, switches, *Suggestions picked by* beneath the second; Download sources; Server while serving; Scrobbling;
  Spotify), *Devices* (Device sync), *Appearance* (Accent colour, the accent worn drawn at its trailing edge, and Background) and *App* (Search
  history, Notices, *Welcome tour*, the version, *Erase all data* last). Every row is a `ToolRow` (the symbol
  bare, in the primary ink, in a scaled column, the title and the status in up to two lines) opening a `Destination`, but for the switches,
  the sleep timer's sheet, the welcome tour, the version and Erase; each row reads its status in a view of its own
  (`SettingsStatusRow`, `SleepTimerRow`, `SearchHistoryStatus`), so a tick or a sync poll rebuilds
  that row alone. Settings stays a stack on every width (*Orientation and iPad*).
- **Every settings page and tool is unboxed** (`ThemedForm`, `ThemedList`, `UnboxedPage`): rows stand on the
  page's own ground with no card and no separator, a group is its heading (`headerProminence(.increased)`),
  its rows close together and its note beneath, and the accent is left to what acts, a switch, a choice or a
  button. A `Label`'s symbol is the primary ink (`listItemTint`). **A text field carries its own ground**
  (`WrittenField`, set for the whole page), since with no card around it a prompt alone reads as a line of
  disabled text. A themed background shows through, with nothing between it and the rows.
- **What the rows are is `ResonateLogic`'s `SettingsCatalog.swift`** (`SettingsPlace`,
  `SettingsGroup`, `SettingsSearch`; `SettingsCatalogTests`): each place's group, title, summary,
  symbol, the words of what its page holds (`inner`), its parent page and what opens it. With no
  text the root lists the places with no parent; text lists every place whose title, summary or one
  inner phrase holds every word as the start of one of its words (folded for case and accents, a
  hyphen joining or splitting), in its group, a title match before a summary or inner one, and a row
  an inner phrase matched shows that phrase as its status, a sub-page's under its page's title
  (*Equaliser · ABX*, `SettingsMatch.detail`), as Android words it. So sub-pages are found and open directly:
  *AutoEq* opens Headphone correction, *room* Room correction, *ABX* the listening test,
  *microphone* the measurement. The Server and *Curves for other outputs* are hidden while they
  would show nothing, and *Suggestions picked by* while Explore is off.
- **The *Audio output* page offers the catalog on the network** (`OutputView`'s *The catalog on the
  network* section; `upnp.md`'s *On the phones*): a toggle (`Library.shareCatalog`, kept as
  `share-catalog-on-network` in the `library-features` defaults beside `renderers`, off by default and
  applied on the renderers' lane once the player is open, `restoreCatalogShared`, reading back
  `catalogSharedOnNetwork`), and *Name on the network* a field beside it (prompted *Resonate*,
  committed on submit through `Library.nameCatalog`, the name the boundary answers kept as
  `offer-name` in the same defaults and told before the switch by `restoreCatalogShared`; the
  settings search finds the page by it too). **It is offered though a free signing cannot be found**: the media
  server's SSDP group and announcements are multicast from the library's own socket, which needs the
  `com.apple.developer.networking.multicast` entitlement a free signing cannot carry, so such an
  iPhone serves whoever is given its address and is found by no control point. The switch stays, as
  *Find renderers* does, and its footer says so; a team signing with the entitlement is found as
  Android is. `NSLocalNetworkUsageDescription` names the catalog offered beside sync and the renderers.
- **Every settings page is a `Destination`** (`ResonateLogic/Destinations.swift`, beside `Root` and
  `KeptNavigation`), the sync page's *Options* (`syncSongs`, `syncConnection`, `syncControl`) and a
  device driven from it or from Home (`syncDevice(id)`, `DrivenDevicePage` finding it in the sync
  status) included, so the scene keeps and restores them and `ThemedPage` reaches them. **A kept
  stack from an earlier build still opens**: the cases it could hold (`sound`, `processing`,
  `output`, `providers` and the rest) keep their names, so the synthesized coding reads it unchanged,
  and a new page is a new case (`DestinationsTests`). The download pages stay view links wearing
  `ThemedPage` (`DownloadsButton`, `DownloadProgress`, `DownloadProviderPrompt`): their parents are
  online pages pushed by view links or a release sheet's own stack with no destinations, where a
  value link would push past a page the path does not hold or go nowhere.
- **A page is a `ThemedForm` or `ThemedList` of `ToolRow`s**, the Server page included (`ServerView`,
  cards). Search history (`SearchHistoryView`), Notices (`NoticesView`) and Artwork and details
  (`EnrichmentView`, which offers the Online switch while it is off) are pages of their own; *Rescan
  library* is a row of Music folders (`RescanRow`: the scan's count and *Stop* while it reads).

## The equaliser

- **The page is one column from the switch to the corrections** (`EqualiserView`,
  `EqualiserView.swift`), the phones' shared design (`android.md`): *Equaliser* (the switch, its
  status the curve's summary) and *Only for <output>* where the route is known (*Kept for this output
  alone* or *Shared by every output*), the graph, the band
  chips and *Add band*, the selected band's card, *Preamp*, *Presets* and *Corrections*. *Reset
  curve* is in the toolbar's menu, confirmed: no bands, a 0 dB preamp, no name, the switch left as
  it is. There are no modes. **A drag wakes the graph and the band card alone**: the draft, the
  chosen band and every action live in `EqualiserEditor` (an observable the page keeps), which
  derives `bandCount`, `selected`, `preampDb`, `hasBands` and `presetName` from the draft and the
  committed curve, each assigned only where it moved, and the sections take the editor, never a
  closure made in the page's body: `EqualiserGraphRow` and `ChosenBandCard` read the draft,
  `BandChipsRow` the count and selection, `PreampSection` the preamp, `PresetsSection` the preset's
  name, so a handle or slider sample twenty times a second rebuilds neither the chips, the preamp
  nor the presets.
- **Every edit switches the equaliser on and clears the curve's name** (`edited`): a handle, a slider,
  a typed value, a filter type, *Add band*, *Remove*, the preamp and *Fit*; a preset replaces the
  curve, names it and switches it on, as a correction loaded does; only the switch turns it off.
- **A curve with no bands shows the ten octave handles** (`EqualiserShown.curve` over
  `ten_band_curve`), so its bands are made by the first band edit committed; a preamp edit leaves it
  without bands.
- **The graph** (`EqualiserGraph.swift`): log frequency 20 Hz to 20 kHz across, decibels up,
  gridlines every 5 dB with 0 dB marked and the edges labelled, 100, 1k and 10k labelled among
  fainter decade lines. Its height follows its width (`GraphFrame`, a `Layout` asking
  `EqualiserGraphShape.height`: 16:10, held between 180 and 340 pt), inset by half a handle so the
  edge handles draw whole. The span is ±15 dB widened in 5 dB steps to hold the response and the
  handles, at most ±30 (a pass filter's floor is clipped), and frozen while a handle is held, as on
  the desktop. The response is `response_curve` at 256 points and the stream's rate, asked by
  `EqualiserResponse` on `Work.aside`: the latest curve asked wins and asks are at least 30 ms apart
  while one is pending, and a curve asked that equals the one drawn clears what is pending. It is
  followed by a view of its own (`ResponseTracing`), so the page's body reads no clock, and drawn by
  `EqualiserTrace`, an equatable view, washed to the zero line.
- **Each handle is a view with a drag of its own** (`EqualiserHandleView`): a numbered circle drawn
  28 pt in a hit area of at least 44 pt (`EqualiserHandles.laid`; where two overlap the selected one
  is on top, else the later, `EqualiserHandles.hit`), so a swipe that starts off a handle scrolls the
  form and one that starts on it edits it. The press selects the band and is felt
  (`sensoryFeedback`); past 4 pt (`EqualiserDrag.travelled`) the drag moves the band from where it
  was grabbed, sideways for frequency and up and down for gain over the preamp (`EqualiserDrag.moved`:
  tidied to 0.1, 1 or 10 Hz by decade and to 0.1 dB, held to `equaliser_limits()`, a drag past the
  drawn span reaching the limit); a press that hardly moved only selects. There is no tap to add and
  no pinch: Q is the card's Width. The held handle is drawn from the graph's own draft at the
  display's rate and the page is told at most every 50 ms (`TellingPace`, the latest owed), so its
  sections are not rebuilt per touch event. A drag the system cancels (a call, an alert) never
  reaches `onEnded`; a `@GestureState` falling with the band still held drops the draft. VoiceOver
  reads each handle as adjustable, labelled with its number, kind and frequency and valued with its
  gain and Q: swiping steps the gain 0.5 dB (Q a sixth of an octave for a gainless kind,
  `BandNudge.level`), activating selects, and Android's actions are offered by name: *Raise the
  gain* and *Lower the gain* (0.5 dB, for a kind with gain) and *Raise the frequency* and *Lower the
  frequency* (a third of an octave, `BandNudge.frequency`).
- **What a gesture moves is a draft** (`EqualiserDraft`; `EqualiserEditingTests` hold it with the
  handles, the drag, the selection, the placement, the axes and the pace): held while a handle or a
  slider moves, released with the commit, given up when the committed curve arrives (or any curve
  arrives with nothing held) or a second after the release where none did, so a refused commit
  cannot linger; a cancelled drag drops it. The engine and the store hear the release, once.
- **The band chips** (`BandChips`) are 44 pt capsules `1 … n` scrolling sideways, the chosen one in
  the accent and scrolled to (gated on Reduce Motion), faded over their last 48 pt while more lie
  past the edge (`fadedTowardTheEnd`, read from the scroll geometry), so a chip cut by the edge reads
  as more to come rather than running under the button, as Android's do; neither the graph's row nor
  the chips' draws a list separator, so no line runs between the graph, the chips and the card;
  then *Add band*, a glass capsule: a peaking
  band (Q 1, 0 dB) at the middle of the widest gap in octaves between the bands and the edges, among
  equal gaps the one nearest 1 kHz, then the lower (707 Hz with the ten octave handles), 1 kHz on an
  empty curve (`BandPlacement`, Android's rule), selected; off at
  `bands_at_most`. The band shown is the one chosen while it exists, else the first
  (`BandSelection`); *Remove* selects the band that took its place, or the last.
- **The selected band's card** (`BandCard`, rows docked under the chips and identified by the band,
  so a half-typed value never carries to another) is *Band N · <type>* (a menu of the eight kinds)
  with *Remove*, then Gain (off for a kind without gain, reading *Not used by <type>*,
  `EqualiserFilter.gainUnused`), Frequency and Width as `MeasuredSlider`s: a
  system slider over a `BandAxis`, linear in decibels over ±12 dB or the band's own gain rounded out
  to 6 dB, logarithmic in hertz and in Q, the axis frozen while dragged. The value is shown in its
  unit and a tap on it asks for an exact one in an alert, Android's words: titled *Band N gain*
  (*frequency*, *width*; `BandAxis.entering`), the range from the limits as its message (*From -24.0
  dB to +24.0 dB*, `BandAxis.range`), a field and *Set* (`BandAxis.read`: the unit optional, `k` or
  `kHz`, a decimal comma, a comma grouping thousands in hertz, U+2212 for minus; held to the limits
  rather than the slider's span; text with no number refused). A slider tells the page
  at most every 50 ms while dragged and commits on release, and a move with no drag (a hardware key)
  commits once it has rested 400 ms; VoiceOver's adjust steps 0.5 dB, a semitone or a sixth of an
  octave of Q and speaks the value in its unit.
- **Preamp** is a section of one `MeasuredSlider`, *Level* (±12 dB shown, `preamp_at_most_db`
  typed, its alert *Preamp level*), with *Fit* in its row and the note *Fit brings the queue's
  loudest peak to full scale.* *Fit* asks `fitted_preamp` (through the room correction applied) on `Work.aside` at the stream's rate,
  committed, then `fitted_preamp_to_the_queue`, committed only where the curve shown is still the
  one fitted; off with no bands.
- **Presets** are a chip row of the boundary's `equaliser_presets` scrolling sideways (`eq.md`'s *The
  phones*; only the SF Symbol is iOS's, `EqualiserPreset.mark`), the chosen one in the accent and
  scrolled to, its line beneath (*Your own sound, shaped on the graph above.* for a curve no preset
  names).
- **Corrections are rows opening pages** (`CorrectionsSection`), each with a status line: *Headphone
  correction* (`HeadphoneCorrectionView`), *Measure with a microphone*
  (`MicrophoneMeasurementView`), *Room correction* (`RoomCorrectionView`), *Listening test*
  (`ListeningTestView`) and, while another output keeps a curve, *Curves for other outputs*
  (`OtherOutputsView`), each a `Destination`. The status lines are Android's: *Search AutoEq or
  paste a profile*, *Fit a measurement or a sweep toward a target*, *No response chosen* or *On ·
  <name>* (*Off · <name>* with correction off, `RoomCorrectionRow.status`) and *A blind ABX test of
  the curve or a setting*, also the summaries a search shows. A page owns the file importers it
  needs, each on a button of its own (two on one view lose one).
- **Headphone correction** searches AutoEq as the listener types (350 ms settle,
  `Features.correctionRequest` refusing a stale answer), lists at most twenty headphones and counts
  the rest (`HeadphoneMatches`), marks the one in use, and loads a tapped one as bands, confirming
  first where the curve has bands; *Import a profile* takes EqualizerAPO or GraphicEQ text from the
  clipboard or a file (`fileImporter`, read on `Work.aside`, at most 64 KiB and one byte, so the
  boundary's `TooLarge` speaks for a larger one). The notice after a load counts the bands and says
  what was fitted, passed over or held to the limits.
- **Stored as text**: `PlaybackPreferencesStore` keeps the curve as `equaliser_text` output under
  `equaliser-curve` (`eq.md`'s *The phones*).
- **A curve may be kept for one output** (`OutputRoute`: the session route's first output, by port
  `uid`, named by `portName`). *Only for <output>* on the equaliser page binds the curve playing to
  that output (`Library.bindEqualiser`): `equaliser-curve-for` and `equaliser-curve-name-for` map a
  port to its text and name, `equaliser-route-names` to its name, all in the `playback` suite. While
  the output in use is bound, every edit (the graph, the card, AutoEq, an import) is written to its curve,
  else to the shared `equaliser-curve`. `NowPlaying.reportRoute` hands each route to
  `Library.outputRouteChanged`, which has `worn_output_setup` lay the route's chosen setup over the
  stored preferences (bound or shared curve) and sends them where they differ from what plays
  (`followRoute`), handing the setup's room to `RoomCorrectionState.wear`; unbinding, or forgetting the output in use on *Curves for other
  outputs* (swiped or from its menu), falls back to the shared curve at once. The switch stays one for every output, as on the
  desktop. The engine still gets one curve as its `Equalisation` fallback.
- **Setups of the output in use are chosen on *Output*** (`OutputSetupsSection`, `mobile.md`'s
  *Setups of an output*): *Standard* and each named setup, checked where chosen, a name field, *Save
  as a new setup*, and *Rename* and *Remove* (confirmed) for the chosen one. While a named setup is
  chosen, `Library.updatePreferences` keeps the change in it and writes the store
  `standard_beside_a_setup`, and room correction turned on or off is kept in it
  (`Library.roomKeptInSetup`). *Channels* sits under *Match the song's sample rate* (`OutputView`, a picker of *The file's own
  channels*, *Fold to stereo* and *Fold to mono*, its footer saying what the choice does), stored as
  `channel-fold` in the `playback` suite and changed through `Library.updatePreferences`, so a setup
  chosen keeps its own (`mobile.md`'s *Playback behaviour*). Below it sit *Balance* (a
  `CommittingSlider` kept `.leftToRight` with a centre detent in `BalanceControls.snapped`, a
  *Centre* button, VoiceOver's `BalanceControls.words`, live `Library.previewBalance` during a drag
  and `Library.commitBalance` on release), *Swap left and right* and *Invert polarity*, stored as
  `balance`, `swap-channels` and `invert-polarity` (`PlaybackPreferencesStore`, `StoresTests`).
  `BalanceHold` keeps a balance still being dragged into the setup it was dragged under before an
  output route or setup change applies the next one (`Library.keepHeldBalance`, `BalanceTests`).
- **A measurement of the listener's own is fitted on its page** (`MicrophoneMeasurementView`,
  `MeasuredCorrection.swift`), in Android's sections: *Target* holds a *Fit toward* picker of the
  boundary's built-in targets (`measurementOffers()`, read once, the recommended one chosen first)
  and *Choose a target file…*; *A measurement file* holds *Fit a measurement…*; *The microphone*
  holds *Measure* (*Stop* while the sweep plays); *Microphone calibration* reads the file's name with
  *Forget the calibration*, or *None, so the microphone is taken flat* with *Choose a calibration…*;
  each importer its own `fileImporter` on its own button. Leaving the page stops a measurement. The file is read on `Work.aside` at most `bytesAtMost` and one byte, fitted by
  `fitMeasurement` on `Work.aside`, and its curve adopted as an imported profile is (`Features.adopt`:
  the equaliser on, the curve in use, bound or shared) with a notice of `Measurement.told`: bands,
  target, the error before and after, lines passed over, values held to the limits. The decisions
  (`MeasurementAim`, `MeasurementView`, `Measurement.profileName`, `Measurement.told`) are
  `ResonateLogic`'s (`MeasurementTests`); `MeasuredCorrectionState` only reads files and calls the
  boundary, and refuses a second fit while one runs. **The room is measured from the same page**
  (*Measure*, `MeasuredCorrectionState.measure`, `Sweeping.swift`; `eq.md`'s *A
  measurement of your own*): it asks `Microphone.allowed()` (refused: the page says so and offers
  *Allow the microphone*, opening Settings, `MeasurementView.denied`), pauses a playing engine as Listen does and runs
  `Microphone.sweep`, which sets the session to `.playAndRecord` and `.measurement` through
  `NowPlaying.beginListening`, reads the input's rate (`OpenSweep.inputRate`), asks
  `measurement_sweep(rate)` for that rate (the tap cannot be at another rate than the hardware's, so
  the iPhone's own rate is used, whatever the boundary would choose for an output) and opens one
  `AVAudioEngine` that taps the input into a `ClipSink` and plays the sweep from an
  `AVAudioPlayerNode` into its main mixer, so playing and recording start together and the sweep
  never passes Resonate's RemoteIO engine; the recording is `recorded_frames` long, waited for with
  three seconds of grace (`Microphone.filled`, shared with Listen), then the engine is closed and the
  session given back. *Stop* cancels the task, which ends the wait with `CancellationError`. The
  samples go to `fit_recorded_sweep` on `Work.aside` with the aim and the optional calibration
  file (`MeasurementCalibration`, held in `MeasurementView` until forgotten), the curve
  is adopted as a fitted measurement is, named `Measured`. The state (`sounded`, `heard`,
  `turnedAway`, `finished`) is `ResonateLogic`'s (`MeasurementTests`); the engine and session are
  built and checked by `ios/check-build.py` but not run on this host (`BLOCKED.md`).
- **Room correction is a page** (`RoomCorrectionView`, `RoomCorrection.swift`, its sections *The
  response* and *The speakers*): choosing an
  audio or SOFA file reads it in `roomCorrectionChunkBytes()` chunks on `Work.aside` and stages it
  through `beginRoomCorrection`, `stageRoomCorrection` and `finishRoomCorrection` (a failure calls
  `abandonRoomCorrection`), never held whole, then switches it on; the switch, the response's channels, rate and length
  and *Forget the response* follow (`eq.md`'s *Room correction*). *Choose a pair…* takes the left
  speaker's file (`RoomCorrectionState.left`), then *Choose the right speaker's response…* the
  right's (or *Cancel*), each its own `fileImporter` on its own button, and keeps both, read whole
  up to 64 MiB, through `keep_binaural_room_correction`; the name is `ResonateLogic`'s `RoomPair.name` (`RoomPairTests`).
  One response serves every output. Once a response is chosen *The speakers* holds a `Stepper` each for the speaker angle,
  elevation and the head turned (`RoomCorrectionState.speak(at:)`, `raise(to:)`, `turn(to:)`, bounds
  from `speakerLimits()`, kept in `playback` as `speaker-angle`, `speaker-elevation` and `head-yaw`,
  sent at start before the response is read;
  `eq.md`), built by `ios/check-build.py` on this host and never run here: the boundary's tests hold what it sends.
- **The listening test is a page and tests a setting as well as the equaliser** (`ListeningTestView`, `ListeningTest.swift`,
  `ListeningTestState`, `eq.md`'s *The phones*; its sections Android's *What is tested*, *Against*
  and *Trials*): a segmented picker of `ListeningTesting`
  (*Equaliser*, *Restoration*, *Resampler*, *Dither*, `ResonateLogic`'s) chooses what is tested, and
  choosing a setting asks `settingTestByDefault(kind:preferences:)` for the `TestedSetting` to begin
  from (A as the preferences have it, B their opposite), shown as *A is …* with menu pickers for B
  (`AgainstPickers`; A is left out of B's restoration and dither choices). `begin` calls
  `beginSettingTest` on `Work.aside` where a setting is chosen, the begin buttons reading
  *Measuring…* (restoration) or *Starting…* while it runs, and a refusal is the boundary's sentence on
  the notice (`library.report`). The words, labels and levels sentence (`TestLevels`) are
  `ListeningTestWords`' (`ListeningTestWordsTests`); the footer is the running test's
  `howItWorks`. The test ends when its page is left.

## Siri

- **Siri reaches the library through App Intents** (`Siri.swift`). Six are `AudioPlaybackIntent`s,
  so they run in the background and may start audio from a locked phone, none opening the app: *Play*
  (`ResumePlaybackIntent`: resumes the restored queue, or shuffles the library where nothing is
  loaded), *Play from Your Library* (`PlayFromLibraryIntent`, a `String` Siri asks for: a playlist
  whose folded name is the answer, else `search_library`'s artist or album of that folded name,
  else its songs from the best), *Add to Queue* (`AddToQueueIntent`) and *Play Next*
  (`PlayNextIntent`), which find the music the same way (`Wanted.matching`) and queue it at the end
  or after the song playing (`Library.addToQueue`, `playNext`), playing it instead where nothing is
  loaded (`MusicAsked.queue`), *Shuffle Your Library* and *Play Favourites*. Two only answer:
  *What's Playing* (`NowPlayingIntent`: the snapshot's song, artist and album, playing or paused,
  `SiriAnswer.nowPlaying`) and *Search Your Library* (`SearchLibraryIntent`: the playlists whose
  folded name holds the words, exact names first, then `search_library`'s artists, albums and songs,
  a few of each, `SiriAnswer.found`, playing nothing). Each answers with a dialog that names what
  plays, what was found or why nothing was; the wording is `ResonateLogic`'s `SiriFound` and
  `SiriAnswer`, held on the host (`SiriAnswersTests`). `ResonateShortcuts` gives each its phrases
  (*Play Resonate*, *Play a playlist in Resonate*, *Add to the queue in Resonate*, *Play next in
  Resonate*, *Shuffle Resonate*, *Play my favourites in Resonate*, *What's playing in Resonate*,
  *Search Resonate*); a phrase holds no parameter, so the music is asked for, never spoken in the
  phrase. Siri's own *pause*, *skip* and *go back* reach the remote commands, so there is no intent
  for them.
- **Every intent is a tool Siri's model may call** (iOS 27.3's `ToolIntent`, Apple Intelligence's
  Siri): an `@available(iOS 27.3, *) extension … : ToolIntent {}` each, so the app still builds and
  runs on iOS 26, where the conformance is absent and the metadata's extra system protocol is not
  read. The conformance is written by hand rather than with `@AppIntent(.tool)`, whose macro is
  itself 27.3-only. Siri calls a tool when the app is named, in the foreground or found by search,
  and chooses and fills it from the intent's title and description and each parameter's title and
  `description`, so those are written for a model that has never seen the app: what the intent does
  to the queue, what a value means and in what words (`music`: a playlist, artist, album or song of
  the person's own library, chosen in that order; `query`: words to look for). They stay English
  literals, as every title, description and phrase does (`intents.py` reads only literals).
  27.3's other additions are not taken: an `@AppEntity(.generable)` entity (a transient entity
  whose values the model writes itself) is an entity `intents.py` refuses until Apple's output for
  one is held, and a Siri skill (`Skills.skillsbundle`, a `SKILL.md` per skill with `name`,
  `description` and `allowed-tools`) is compiled by Xcode's `appintentsskillsprocessor` into a
  binary store nothing here writes (`docs/BLOCKED.md`).
- **An intent opens the player itself.** A background launch connects no scene, so no `onAppear`
  runs: `ResonateApp.init` makes the `Library` and registers it with `AppDependencyManager`, each
  intent takes it as a `@Dependency` and calls `start()` (which runs once) and `openAgain()` (where
  an earlier open failed) before
  `player()`, and plays through the same `Library.play`/`shuffle`/`resume` as a tap, so activation
  and the lock screen follow. Tracks are read whole, page by page, on `Work.aside`
  (`Library.everyPage`), the snapshot on `Work.inOrder`.

## The logic module and its host tests

`ios/Sources/ResonateLogic` is the app's logic that needs neither SwiftUI nor UIKit nor an Apple
framework, a SwiftPM target of its own (`Resonate` depends on it; what it holds is `public` and a
file using it says `import ResonateLogic`), so it builds and runs on the Linux host:
`python3 ios/test-logic.py [swift test arguments]` builds the host `resonate-mobile` library into
`ios/.cargo-target/debug` and runs `swift test` with `RESONATE_HOST_TESTS` set, which makes
`Package.swift` leave the `Resonate` target and its product out (`swift test` would otherwise build
the SwiftUI sources) and link `ResonateNative` against that library instead of the iOS archive.
`ios/Generated` must exist (`build-native.py`). The tests are Swift Testing, in
`ios/Tests/ResonateLogicTests`. A decision worth proving moves out of a view or a platform class
into this module; what it must keep out is anything that calls `AVAudioSession`, `BGTaskScheduler`,
`SecItem*` or a view. The seams are the module's own: `SecretItems` (the four `SecItem*` calls, implemented by the app's
`SecurityItems`) under `Keychain`, whose rules are the logic (an item not found reads blank, any
other status is a failure, a blank write deletes, an update that finds nothing adds); `Secrets`
under `AccountStore`; a suite name given to `PlaybackPreferencesStore`, `AccountStore` and
`DownloadJournal` (a `UserDefaults` is not `Sendable`, so the structs keep the name); the places,
suites and a count of keychain deletions handed to `Erasure.everything`. `NowPlaying`'s decisions (`InterruptionPolicy`, `SessionRelease`, `CommandAvailability`,
`NowPlayingShown.rewrites`, `NowPlayingSpoken`, `ZonesHeard`, `Pacing`, `Looping`), `BackgroundHold`'s hold, expire and launch machine (`HoldMachine`, which
returns the `HoldEffect`s the class performs) and the sync landing's journal (`LandingJournal`) are
the module's, the classes only performing what they say. A test lists the suite
names the sources use and refuses one `Erasure.suites` lacks. A name the module exports can meet a C function of the same name in a file
importing both (`clock(_:)` and Darwin's `clock()`), so a function used as a value is written
`ResonateLogic.clock`.

A file of the module that names `CGFloat`, `CGSize`, `CGPoint` or `CGRect` imports CoreGraphics
beside Foundation, behind `#if canImport(CoreGraphics)` since on Linux the types live in Foundation.
Without it `swift-frontend` segfaults in a release `xtool dev build` while the app's SIL linker
reads an inlinable body such as `EqualiserScale.x(_:)` (a modularization error whose own
diagnostic crashes); the host tests do not show it.

## Checks

`python3 ios/build-native.py` then `cd ios && xtool dev build && python3 app-intents.py --ipa` must
produce `ios/xtool/Resonate.ipa` with no Swift warning (the package builds in Swift 6 mode, so a data
race is an error). `python3 ios/check-build.py [-c debug|release] [--xtool PATH]` is that check: it
removes `ios/.build`, so every file is compiled and warns, runs `xtool dev build` (the one on PATH,
else `install.py`'s kept AppImage, `building.xtool_at_hand`, as `release.py` does), strips the compiler's styling and fails on any `warning:` line
(`ios/building.py`, held by `ios/test_building.py`). With a device attached, `xtool install xtool/Resonate.app` installs it (the
`run-ios` skill).

## A sheet holding edits is not swiped away

The tag editor, *Add songs* and the saved-search sheet apply what they hold only on
their confirm button, so `keepingEditsUnlessDiscarded(edited, asking:discard:)` (`ToolViews.swift`)
disables the swipe-down while they hold an edit (changed tag fields, chosen songs, a `SavedSearchDraft`
unlike the one the sheet opened with) and their Close or Cancel
button asks *Discard your changes?* instead of dropping them; with nothing edited it dismisses at once.

**A sheet or alert the root view raises is raised again inside Now Playing**, since the root cannot
present over the full-screen cover: the sleep timer sheet (`SleepTimerPresentation`) and the *Join
these devices?* alert (`PairingOffer`) are modifiers on the root with `insidePlayer: false`
and on `NowPlayingView` with `insidePlayer: true`, as `SharingSheet`, `ZonesPresentation` and
`DeleteSongsConfirmation` are, each presenting where `navigation.nowPlaying == insidePlayer`, so the countdown chip, *More >
Sleep timer* and a `resonate://pair/` link arriving over the cover each show. `joinSync` still runs only
on *Join*. Each reads `nowPlaying` in its own binding, never in the root's body: the root passing
`!navigation.nowPlaying` evaluated the whole `TabView` and its modifiers again in the first frame of
every opening and closing zoom.

## Removing a queue row can be undone

`Library.removeFromQueue` remembers the row's song and place (`RemovedQueueRow`, the last removal
alone, so a swipe over several offers the final one) and, once the boundary accepts the removal,
shows the *Removed from queue* notice with an *Undo* button (`StatusMessage.Offer.restoreQueueRow`).
Undo calls `insert_in_queue(ids, at)`, which puts the song back at `Placement::At(at)` (past the end
it is appended) as a row of its own, so the playing row and its place are untouched
(`a_removed_song_goes_back_to_the_row_it_left_and_past_the_end_it_is_appended`).

*Forget* on a per-output curve is undone the same way: `forgetEqualiser(for:)` keeps the curve it
unbound (`ForgottenEqualiser`) and the *Forgot the curve for …* notice offers *Undo*
(`.restoreEqualiser`), which binds it again and follows the route if it is the one in use.

**A *Mixed* tag field is cleared by its own button**, not by blanking it (blank means unchanged):
`TagDiff.changed(…, emptied:)` counts a mixed field in the editor's `emptied` set as changed and
`change` writes it empty; typing into the field takes it out of the set
(`aMixedFieldLeftBlankIsUnchangedAndAnEmptiedOneIsWrittenEmpty`).

## Orientation and iPad

**Which layout applies is decided in `ResonateLogic/Layouts.swift`, from plain values, and the
views only ask** (`LayoutsTests`; `Layouts.swift` in the app target reads the environment into a
`ScreenShape`: the horizontal and vertical size classes, the width and height of the space and
whether `dynamicTypeSize` is an accessibility size). Nothing reads `UIDevice` or the orientation:
the classes and the room decide, so Split View, Slide Over, Stage Manager and a Pro Max on its side
are handled by the same rules as an iPad turned.

- **Now Playing** (`PlayerArrangement.of`, `NowPlayingView.arranged`) is two columns where the height is
  compact (an iPhone on its side) and the text is not large, or where both classes are regular and the
  space is wider than tall (an iPad on its side); an iPad upright, in Slide Over or in a narrow window
  keeps the one column. It scrolls at accessibility sizes, and an iPhone's columns scroll too (the
  controls column in the cover mode, the header and controls column in Lyrics and Up next). An iPhone
  on its side at an accessibility size is the one column, scrolling; an iPad on its side at one keeps
  both columns, scrolling. In the columns the cover (`LargeArtwork`) is the left column and the
  titles, scrubber, transport, sleep countdown, volume and mode row the right; in Lyrics and Up next
  the header (`CompactTitles`, its slot the compact cover's), scrubber, transport and modes are the
  left and the pane takes the right, full height, since a one-column pane on a phone's side was
  under a hundred points tall. The cover is still the one `MovingCover` following whichever slot the
  mode names, so a mode change moves it between the columns' slots exactly as it moves it in one.
- **The Library tab** (`LibraryArrangement.of`, `LibraryTab`) is a `NavigationSplitView` where the
  width class is regular and the text is not large, otherwise the stack it always was: the sidebar is
  the shelves (`LibrarySidebar`: `LibraryShelf.allCases`), its selection the same
  `Navigation.libraryShelf` the phone's shelf names set (`choose` empties the tab's path, so a shelf is
  a root, not a page pushed on the last one), and the detail is the tab's own `NavigationStack` over
  the same `Navigation.paths[.library]`, rooted at `LibraryView` drawn with no shelf names (its band stays) and titled by
  its shelf (`.id(shelf)`), so every destination, value link and `Navigation.open` works as in the
  stack. The shelf and the path are both kept across launches (`KeptNavigation.shelf`). Home's lead
  stands its cover beside the words there. Home, Settings and Search stay stacks: Settings is a
  list of pages the stack already shows well on a wide screen, and Search is the search role's own
  page.
- **A sheet is sized by its weight** (`sheetSized(_:)`, `SheetSizing.of`): a short one (a picker, the
  sleep timer, zones, the pairing code, the folder choice) is `presentationSizing(.form)`, a long one
  (tags, saved search, organise, lyrics, add songs) `.page`, and every one a `.page` at
  accessibility sizes, so large text has room. The sizing means nothing on a phone, where the
  detents stay; the new sheet takes `sheetSized` at its content, beside any `presentationDetents`.
- **The iPhone Duo is the same rules, plus its fold.** Closed it is an iPhone (compact width, 466 by
  678 points upright); open, flat or half open, both classes are regular (669 by 951 upright, 951 by
  669 on its side), so the Library is the split and Now Playing is two columns on its side and one
  upright, as on an iPad. The inner screen ignores the declared orientations, which is why nothing
  reads them. **The fold is read, never the hinge**: `Fold.within` takes the first `.division`
  `ReservedRegion` of `ShapedScreen`'s proxy (iOS 27.1; active only half open, and its frame already
  holds the margins kept clear of it) into `ScreenShape.fold`, running `down` where it is taller than
  wide; `PlayerSeam.of` turns it into the seam Now Playing lays out against, ignored where a side would
  be under `narrowestSide` (240 points). Held as a book (`.beside`) the two columns stand on either
  side of the fold at its own widths with the fold clear between them, and Up next bleeds only past
  its trailing edge, not into the fold. Laid on a table (`.stacked`) the cover, or in Lyrics and Up
  next the pane, fills the half above the fold and the titles, scrubber, transport and modes the half
  below, the controls scrolling at accessibility sizes. Each column and half is the same view the
  ordinary columns use (`leadingColumn`, `trailingColumn`, `controls`, `focusedPane`), so a mode moves
  the cover between slots as it always does. Lists, the split view, sheets, menus and bars are the
  system's and keep clear of the fold and cameras themselves.
- **Not seen on a device**: the rules are held in tests and the app builds without a warning, but no
  iPhone on its side, iPad or iPhone Duo has shown the layouts (`BLOCKED.md`).

## Together

`Together.swift` and `TogetherViews.swift` hold shared playlists and parties and `WrappedViews.swift` the
deck; what can be tested without a device (link routing, the sentences, the gates) is in `ResonateLogic`.
A shared list's sheet reads it every second (`sharedWatch`) only while the scene is out of the background,
and the party page its room only while it is active, so a sheet left open behind a locked screen reads nothing. `OpenedLink` sends `resonate://shared/`, `resonate://party/` and their page forms to `accept_invitation`
before anything could queue them as a song. Free signing rules out associated domains, so an https link
reaches the app through its web page's button. The QR is CoreImage's generator, since pairing draws none,
and the typed name is `shared-name` beside the device name; a guest hearing the host's copy of a song, or
another guest's, is told whose under the song (`inStepStreamed`, `inStepStreamedFromAGuest` with
`ListeningParty.streamedBy`, `PartyWords.following`; `party.md`); its code is drawn on `Work.aside`. Wrapped's
card is rendered at 3× only when it is shared (`WrappedCardShare`, `Transferable`), its preview at scale 1
after the deck has settled, never in the deck's presentation. December recalls the year once (`WrappedReminding`, begun by
`RootView`'s task): past five seconds it asks `year_to_remind_of` with the year kept as `wrapped-reminded`
in `library-features`, waits a second at a time for the app in the foreground, no status standing,
nothing in front (`Navigation`'s `presenting`) and no deck showing (each `WrappedDeck` reports its year),
then keeps the year and tells the status banner *Your 2026 in Resonate Wrapped is ready* with the offer
`openWrapped`, whose *Open Wrapped* reads the year and opens the deck over the tabs; where a deck already
shows that year the year is kept and nothing told. The key, the quiet moment and the step are
`WrappedReminder` in `ResonateLogic` (`WrappedReminderTests`). A link opened at launch waits for the first
`sync_start`, since a shared list needs sync running. While sync is off `shared_playlists` answers nothing,
so a followed list shows edit controls and an edit answers `PlaylistFollowed` (`shared-playlists.md`,
`party.md`).

## Accessibility

- **Accents reach their bar.** `AccentMath.worn(_:dark:increased:)` deepens (light) or lifts (dark) an accent
  until it reads 4.5:1 against the ground, 7:1 under Increase Contrast; `AccentMath.contrast` is the one ratio.
  `AccentMath.Statement` (`Color.failure`, `.warning`, `.confirmation`) is the only red, orange and green drawn
  as text; `.tertiary` is never used for text that carries meaning. `ColourTests` holds every accent in light,
  dark and Increase Contrast.
- **Helpers in `Appearance.swift`.** `titleLines()` lifts a row title's one-line limit at accessibility Dynamic
  Type sizes, `buttonShape()` draws a shape under Show Button Shapes, `announced(_:)` posts a VoiceOver
  announcement, `HeadedSection` is a header-trait group title. Fixed frames that hold text are `@ScaledMetric`.
- **Colour is never alone.** Under Differentiate Without Colour the mode toggles show `ModeMark`'s dot and the
  sync online dot gets a ring. Seek and volume tracks fill with `NowPlayingInk` and stroke `trackOutline` under
  Increase Contrast; their hit height is 44 pt.
- **Lyric elements are built on demand** by `accessibilityElements`, for any assistive technology (VoiceOver,
  Switch Control, Voice Control, Full Keyboard Access), and refreshed on status-change notifications.
- **Held by** `ios/test_accessibility.py` (`ios/accessibility.py` scans `Sources/Resonate` for an unlabelled
  symbol, a gesture with no action or trait, an animation with no Reduce Motion gate, a bare `ProgressView` and a
  fixed `.system(size:)` against `ios/accessibility-baseline.json`, keyed by file, rule and stripped line text;
  `python3 ios/accessibility.py` rewrites it, and a fixed line must leave it) and the host `ColourTests`. A stale
  `ios/Generated` fails the build before any edit: regenerate with `python3 ios/build-native.py`.
  The app turns every way (WCAG 1.3.4), with the accessibility-size layouts held in each
  (*Orientation and iPad*).

Learning a release refreshes both its local and missing rows together; cancelled album reads cannot publish after navigation. Album rows suppress stale missing songs at a locally held disc and position and repeated missing row identities, so independently refreshed reads cannot display a song twice.

Artwork enrichment without a recognition key performs no audio decoding. Its native pass sleeps
until a priority request or worker completion wakes it. A network turn stalled behind searches
or a long service cooldown ends within the client's pacing bound; cancellation frees a paced wait
without switching off online features. The progress count includes the item currently being looked
up, so a slow first album is shown as started.

### Explore in Suggestions

Suggestions places `ExplorePlaylistsSection` right below the first shelf. **An Explore playlist
reads as a mix's page, and its card as a mix's card**: both draw `ExploreArtwork`, a
`MosaicArtwork` (generic over its tile, `ArtworkView` for a song held and `ServedCoverView` here) of
`ExplorePlaylist.covers`, the first four songs of distinct sleeves (a cover, else an album and its
artist, else the song; `ResonateLogic`'s `Explore.swift`, held by `ExploreTests`), under the kind's
symbol (`ExplorePlaylistKind.symbol`, never a sparkle). The card is a cover cell at a 10 pt corner
with the name and detail below. `ExplorePlaylistView` is a `ServedHeader` (over `SleeveHeader`, generic over its
artwork as `CollectionHeader` is; a served album or artist is its `place` form) of the mosaic, the
name, the detail and `ExplorePlaylist.summary` (the count and the playlist's `duration_ms`), Play
and Shuffle alone beside it, then a `ServedSongRow` a song, numbered by place, with its cover
(`pictured`), its length at the trailing edge, the artist and the service as its second
line (`ExploreSong.line`) and, where its service may download (`ExploreSong.downloads`),
`ExploreDownloadAction` in its trailing slot (`downloads.holds` its held state); the row's swipe and menu are a served song's. The toolbar holds `DownloadsButton` and
a More menu of Play next, Add to queue, *Download all* (the songs that may be downloaded and are not yet held, disabled once all
are, absent where none may be) and Refresh. Wherever Explore loads, `ExploreLoading` is the spinner leading its words on one
line (the section and the page). `MixView` lists the mix's own songs alone: it offers no
toggle weaving suggestions in, as Android's mix does (`android.md`). Now Playing and `QueueRow` show
`ExploreDownloadButton` for remembered streamed suggestions that may be downloaded, and the queue
header offers mixing suggestions into the active queue while a service plays
(`ServedChoice.anyPlays`). The Online settings switch persists the choice and defaults to on.
Beneath it *Suggestions picked by* (`SuggestionAlgorithmView`, `Destination.suggestionAlgorithm`)
chooses Resonate, TIDAL or YouTube Music (`SuggestedBy`, kept as `suggestion-algorithm`, any other
spelling read as Resonate) and tells `configure_suggestion_algorithm`; the section and an open
playlist read again when it moves.
