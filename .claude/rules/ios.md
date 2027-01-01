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

The iOS front end is SwiftUI, a SwiftPM package under `ios/` built, signed and installed from Linux with
xtool (`xtool.yml`: bundle `org.resonate.ios`, `Resonate/Info.plist`, `Resonate/Icon.png`,
`Resonate/Resonate.entitlements`). `Sources/Resonate` is the app, `Sources/ResonateLogic` the host-testable
logic, `Sources/ResonateWidgets` and `ResonateWidgetLinks` the widget.

- **It is an iPhone and iPad app that turns every way**, the iPhone Duo's fold included (*Orientation and
  iPad*). `UIDeviceFamily` is 1 and 2; the iPhone takes upright and both sides, the iPad all four, with no
  `UIRequiresFullScreen`, so Split View, Slide Over and Stage Manager work (`test_orientation.py`).
- **iOS 26 is the minimum**, so the app draws with Liquid Glass and has no older-platform branch.
- **Host requirements:** Swift 6.4, xtool 1.22.2 or later (older miss Xcode 27's SDK), `zip` for `--ipa`,
  `rsvg-convert` for the accent icons, the `darwin` Swift SDK `xtool setup` (or `xtool sdk install <xip>`)
  builds from Xcode's `.xip`, **Xcode 27.3 or later** (`ReservedRegion` is 27.1's, `ToolIntent` 27.3's),
  the `aarch64-apple-ios` Rust target, clang and `llvm-ar`.
- **Nothing here is in CI:** the SDK cannot be fetched without the listener's Apple ID.

## Words

- **Words live in `Resonate/{en,fr,he}.lproj`** (`language.md`): `Localizable.strings` keyed by dotted
  `area.thing` names, `Localizable.stringsdict` for counts (`NSStringPluralRuleType`, `one` and `other`,
  plus Hebrew's `two`; a sentence holding a count is one key), `InfoPlist.strings` for the name and
  permission prompts. Plain text, so no string-catalog compiler is needed on Linux.
- **Bundle wiring:** `xtool.yml`'s `resources` copies the folders to each bundle root, `Package.swift` sets
  `defaultLocalization: "en"`, `Info.plist` names `en` in `CFBundleDevelopmentRegion` and lists every
  language in `CFBundleLocalizations`.
- **A view names a key** as the `LocalizedStringKey` of a SwiftUI initialiser (`Text("queue.clear")`,
  `Button`, `Label`, `Section`, `.navigationTitle`, an alert title). Everywhere else, or with arguments or
  a choice of key, use `said(key, arguments...)` (`ResonateLogic/Said.swift`).
- **`said` on iOS** reads `Bundle.main` with `Locale.current`, so stringsdict plurals apply. **On the Linux
  host** `HostWording` reads `Resonate/en.lproj` from the source tree and picks `one`/`other` itself,
  because corelibs Foundation reads no strings table, so host tests assert the same English.
- **A word is said when shown, never kept in a `static let`**, so a change of language reaches it. A figure
  whose precision matters is formatted before it is passed (`%@`).
- **App Intents' titles, descriptions, parameters and phrases stay literal** for `intents.py`; their dialogs
  are said.
- `Library` tells the boundary `Locale.preferredLanguages` (`speak_languages`) just before the player opens.
  iOS ends an app whose language changes, so the next open tells it again.
- **`test_strings.py` (`words.py`) refuses** prose literals outside `PROPER` and `NOT_WORDS`, a missing or
  unused key, a key named anywhere it would show raw, a count without plural `one`/`other`, and an
  `InfoPlist.strings` prompt that differs from `Info.plist`.

## Home Screen widgets

- The small *Playback Shortcuts* widget opens Now Playing; the medium one also opens Search and shuffles the
  local library through the same catalog read and queue Siri uses. An empty library says so.
- **`WidgetLink` shares the routes** between app and extension. The root view handles the widget host before
  passing other URLs to the invitation, pairing and document flow.
- One static timeline entry. The widget reads the localized strings copied into its own bundle.
- `build-native.py` writes the widget's Info.plist from the app's version, build and device family, so a
  release sets them once.
- **Trap: the widget target roots Swift's `_main` with `-u`** so xtool 1.24 keeps the widget body, and
  Foundation's extension launcher is kept; launching through Swift's entry point can trap at startup.
  `check-build.py` verifies both symbols with LLVM's `nm`.
  [xtool's linker fix](https://github.com/xtool-org/xtool/pull/393)

## Releasing for sideloading

- `python3 ios/release.py vX.Y.Z` (`release.md`) builds the native library, app and metadata in release,
  packs `resonate-<version>-ios.ipa` and writes the AltStore source with `ios/altstore.py`.
- **It refuses** a tag differing from the manifest or `CFBundleShortVersionString`, a dirty tree, a tag not
  on the checked-out commit, a commit on no remote branch, a pushed tag and a published release.
- **The IPA keeps xtool's ad-hoc signature:** every entitlement is in the unrestricted
  `com.apple.security.` namespace (*Hardening*), so a free Apple ID's profile signs it (7-day expiry, three
  apps; SideStore and AltStore refresh it).
- **The source's `appPermissions` must name every entitlement and usage description in the IPA**, or
  AltStore refuses the app.

## The native library

`ios/build-native.py [--profile debug|release] [--lab]` builds `resonate-mobile` as a staticlib for
`aarch64-apple-ios` into `ios/.cargo-target`, then lays out `ios/Generated/`: `ResonateNativeFFI` (header
and module map linking `resonate_mobile`), `ResonateNative` (bindings from `resonate-bindgen`, always built
in release) and `lib/`. `--lab` adds the lab scenes (*Lab scenes*).

- **`CARGO_ENCODED_RUSTFLAGS` replaces the configured flags**, so no `target-cpu=native`.
  `IPHONEOS_DEPLOYMENT_TARGET` is 26.0; C dependencies are compiled by clang against `iPhoneOS.sdk`.
- **clang is the linker driver with `ld64.lld`** (`linked_by_lld_against`): a dependency that is also a
  `cdylib` (`mibz2`, under `resonate-musicbrainz`) is linked for iOS even beside a staticlib, and the
  host's `cc` refuses Apple's `-target`. So `lld` is a requirement.
- **The SDK's stubs are read through copies lld can parse** (`write_readable_stubs`, `readable_by_lld`, in
  `building.py`): Xcode 27.3's `.tbd` files name an `arm64e.x1` target lld does not know, so the few stubs
  that link are written again without it under `ios/.cargo-target` and searched first. The installed SDK is
  never changed.
- **Trap: run it with the system's lld first on `PATH`.** The Swift toolchain ships an `ld64.lld` built
  without iOS, so its `bin` folder leading `PATH` fails the link.
- **Accent icons:** it reads the `RESONATE` flavour's seven accents from `resonate-ui`'s `theme.rs` and
  `LIFTED_TOWARD_WHITE` from `launcher.rs`, writes `ResonateAccent.every` (`native`, `nativeLifted`) into
  `Generated/ResonateNative/Accents.swift`, and recolours `packaging/resonate.svg` into
  `Generated/icons/Icon<Accent>{,@2x,@3x}.png`; `Resonate/Icon.png` is the packaged colours.
- **Icons are drawn full-bleed with the baked-in ring removed** (`icons.full_bleed`): the system mask rounds
  the corners, a drawn ring showed as a second outline in the Clear and Tinted looks, and the near-black
  ground keeps the tinted greyscale legible. `xtool.yml` copies them and `Info.plist`'s `CFBundleIcons`
  names each as an alternate.
- **`ios/icons.py`** refuses, by name, a source missing an accent or gradient stop, and checks the twenty-one
  PNGs against `xtool.yml` and `Info.plist`.
- `Package.swift` takes `Generated` as a system-library and a Swift target and links AudioToolbox,
  CoreAudio, Security and SystemConfiguration.
- **Everything under `ios/Generated`, `ios/.cargo-target` and `ios/.build` is generated:** never edit or
  check it in.

## Lab scenes

- **A debug build opens a lab scene from a launch argument** (`lab.md`'s *The phones*): `-lab <scene>`,
  spelled as `SceneName` (`hebrew-rtl`). `ResonateApp` reads it once (`LabStage.launched`, `LabLaunch`).
  `Library.open` then uses `MobilePlayer.staged(scene:folder:)` over `tmp/lab/<scene>`, emptied each launch.
- **An argument, not an environment variable:** `xtool launch` passes arguments only, and only after `--`,
  since its parser refuses `-lab`.
- **Extra arguments** (`LabLook`, `LabPage`): `-page NAME` (`LabPage.names`: tabs, Library shelves, `album`,
  `artist`, `song-details`, the first `playlist` or `mix`, `player`, `lyrics`, `queue`, `welcome`, most
  settings pages), `-scheme light|dark`, `-text small|large|xxxl|ax1..ax5`, `-accent NAME`, `-search TEXT`,
  `-scroll POINTS`, and for the Library `-searching`, `-selecting`, `-filtered`; `-hearted` favours twelve
  songs. A language is the system's `-AppleLanguages "(he)"`. Unknown names are passed over.
- **`LabOpener` acts after the catalog is read**, through the window's traits, so the phone's settings are
  not written. A staged launch neither restores nor keeps navigation and never changes the icon.
- **A release never takes it:** the read is compiled only under `DEBUG`, and `build-native.py --lab` and
  `install.py --lab` refuse a release (`LabInRelease`).
- **What cannot be staged opens the ordinary library** and logs under `org.resonate.ios`'s `lab` category
  (`idevicesyslog | grep -i lab`): `unnamed`, `noScenesBuilt`, `unknown`, or a failed staging.
- **A staged library reaches nothing of the listener's** (`Library.staged`): no scan or watch, no restored
  renderers or catalog share, no background work (sync, scrobbling, downloads, enrichment, room
  correction), no accounts; `LabScene.online` only sets what is shown. The welcome tour is not owed. App
  settings stay the phone's.
- **Build and capture** (`run-ios` skill): `python3 ios/install.py --lab hebrew-rtl` builds, installs and
  launches; another scene needs only `xtool launch org.resonate.ios -- -lab offline`.
  `idevicescreenshot` captures once the developer disk image is mounted; `pymobiledevice3` also works.

## App Intents metadata

iOS finds intents through `Metadata.appintents`, which Xcode writes with an arm64 Mach-O that cannot run on
Linux, and xtool has no such step.

- **The `Resonate` target compiles with `-emit-const-values` and `-const-gather-protocols-file
  Resonate/AppIntentsProtocols.json`** (absolute path; both flags, the first alone gathers nothing). This
  leaves `.swiftconstvalues` per source in debug and `Resonate-primary.swiftconstvalues` in release.
- **`ios/app-intents.py [-c debug|release] [--ipa]`** writes `xtool/Resonate.app/Metadata.appintents` after
  `xtool dev build` (`--ipa` also packs `xtool/Resonate.ipa`). The generator is `ios/intents.py`.
- **`xtool dev run` and `xtool dev build --ipa` rebuild the bundle without it**, so install with
  `xtool install xtool/Resonate.app`.
- **`ios/install.py [-c debug|release] [--udid] [--lab SCENE]`** does the whole run (release by default):
  the xtool at `--xtool`, else a working one on PATH, else the latest GitHub AppImage (refused unless its
  sha256 matches the release; cached in `$XDG_CACHE_HOME/resonate`), then checks sign-in and the SDK.
- **The generator covers only what Resonate uses:** `AppIntent`s with literal titles and descriptions and
  `String` parameters (`parameterDescription`), `perform()` with or without a dialog, `AudioPlaybackIntent`
  (`com.apple.link.systemProtocol.AudioStarting`), `ToolIntent`
  (`com.apple.link.systemProtocol.ToolIntent`, written `{"empty": {}}`), and one `AppShortcutsProvider`
  (the protocol identifiers are the ones Xcode's `LinkMetadataDT` pairs) whose phrases interpolate only `.applicationName`. Anything else stops it, since iOS ignores metadata it
  cannot match to the binary; add a construct only against Apple's output for it.
- Without Xcode's `nlu.appintents` step, Siri matches phrases as written.
- **`ios/test_intents.py`** compares the generator with `ios/fixtures/Siri.swiftconstvalues.json` (compiler
  output, checkout path stripped) and `Siri.extract.json`. The first changing without the second means the
  generator moved; renew the fixtures from a debug build's `Siri-t` const values and `intents.metadata`. It
  proves shape and refusals, not agreement with Apple.

## Hardening

- The entitlements opt into Enhanced Security: `hardened-process`, `enhanced-security-version-string` 2,
  enforced `checked-allocations` (memory tagging on A19 and later) and `dyld-ro`. The unrestricted
  namespace needs no provisioning capability.
- **Pointer authentication is not adopted:** it needs an `arm64e` slice and the Rust library builds
  `aarch64-apple-ios` on stable.

## Privacy manifest and export

- `Resonate/PrivacyInfo.xcprivacy` declares no tracking and no collected data: nothing leaves the phone for
  Resonate's keeping (the sync server holds only sealed records), and other requests serve the listener.
- **Required-reason APIs:** `UserDefaults` (CA92.1) and file timestamps (C617.1 for the container, 3B52.1
  for granted folders). Nothing reads boot time or disk space. A new call into a required-reason category
  adds its reason.
- `ITSAppUsesNonExemptEncryption` is true (sync seals records and speaks QUIC).

## Shape of the app

The views follow Android's screens and wording (`android.md`). Four tabs: Home, Library, Settings, Search
(`Tab(role: .search)`, with its own stack `Root.search`), and a Server page in Settings while a service
that plays in place is served. Songs is a shelf of the Library; the queue is Now Playing's *Up next*.

### The Library, lanes and the poll

- **`Library`** (`@MainActor @Observable`) owns the one `MobilePlayer`. Transport, favourite and preference
  actions go through one ordered queue (`Work.inOrder`, an `AsyncStream`); long native calls run on
  `Work.aside`.
- **Nothing slow shares the transport lane**, so a pause (headphones leaving included) waits only behind the
  tick and other transport and queue edits. The lanes: `Work.inLibrary` (playlist edits,
  `documents_moved`), `Work.inSync` (`sync_start` joins the sync thread), `Work.enqueueInRendering` (a
  renderer may answer after 3 s timeouts), `Work.inSession` (route, rate, volume), `Work.inSaving`,
  `Work.inSecrets`, `Work.onScreen` (reads a page waits on, user-initiated), `Work.aside` (utility: queue
  read, scans, missing-song pass, room correction).
- **Room correction changes run one after another** (`RoomCorrectionState.queue`); a decode can be 64 MiB.
- **No `AVAudioSession` call runs on the main actor** (each can take tens of ms). Activation runs on the
  transport lane just before `play()` (`SessionActivation.held(for:)`), or queued onto it
  (`Work.enqueueInOrder`).
- The catalog is read in its own task, so the restored mini player and lock screen never wait on it.
- **Poll pace:** 250 ms foreground and playing (or loading, or 2 s after a command, `nudgePoll`); 100 ms in
  the last 1.5 s of a song; 1 s paused; in the background 2 s only while `Polling.needsWatching` (a zone
  sounds, a device is awaited, or `Features.pollHeld`). Otherwise `Polling.interval` is nil and the loop
  sleeps until woken.
- **Wakes:** engine events (`PlayerWake` via a `PlayerWatch`; a wake during a snapshot is owed,
  `wakeOwed`), every command, lane actions served out of the foreground, the scene coming forward,
  `transferring` and `syncConfig` changes. A song that changes by itself is seen while asleep; listening is
  counted in the boundary.
- **A background with a zone playing keeps one clock, the boundary's** (`tell_while_playing`,
  `Features.foreground` and from `applicationState` at launch; `mobile.md`). The poll sleeps
  `Polling.besideTheWatch` (10 s) as a safety net (`Polling.toldByTheWatch`). Two 2 s timers each woke the
  phone before.
- **The background reads only what the lock screen and commands need:** the snapshot, lock screen and
  `Features.tick`; the clock's observed fields are not written (`PlayClock.follow(_:drawn:)` keeps
  `PlayClock.live`), zones are not listed, and the queue is read only where zone or `queue_revision` moved.
  Coming forward draws from the live reading (`Library.drawnAgain`).
- **Saves** happen only when the snapshot moved (`SaveOwed`), every 5 s foreground and 30 s background,
  plus on leaving the foreground and before the poll rests, so a background pause is kept.
- **Queue reads:** only when zone or `queue_revision` moved (`QueueListed`), or `catalog_revision` moved and
  3 s passed (`catalogRereadAfter`), since enrichment, scans and favourites move the catalog constantly.
  Rows are compared off the main actor (`Library.sameRows`, ignoring `favourite`); an equal read assigns
  nothing. A queue edit wakes the poll instead of reading itself; a refused edit reads at once.
- **A refresh asked while one runs is owed** (`Library.refreshing`, `refreshOwed`).
- **`cameForward` acts only on return from `.background`.** `foreground` moves at `.active` and
  `.background`, never `.inactive`, so a Control Centre or banner blip restarts nothing. It starts from
  `applicationState`, so a background launch by an intent is not treated as foreground.
- `pollSync` sleeps until woken when sync is off and nothing is moving; background polls skip UI-only reads
  without a transfer. `submitScrobbles` sleeps until woken (`wakeScrobbling`) when it has nothing to do.
- `Features.tapHoldersChanged` sets `watchClosely` only while a visualizer or playing-loudness listener is
  active.

### Redraws and optimistic state

- **An `@Observable` setter compares before notifying** (`==`, deep on the main actor for large arrays), and
  `_modify` always notifies. So `Library.allTracks`, `tracks`, `queue` and `Features.playlistRows` are
  `@ObservationIgnored` storage behind computed properties using `access`/`withMutation`, written only when a
  `Work` lane comparison found a change (`CatalogChanges`, `SongsListed`, `sameRows`,
  `playlistRowsWritten`). Queue row removal or move, and hearting under the Favourites filter, edit the
  shown array in place inside `withMutation` (`Library.editShownQueue`), never through `get`/`set`, which
  copied the whole array.
- **State a poll reads is assigned only when it changed** (`syncStatus`, `syncHandoffs`, `transferring`).
- **No view reads `syncStatus` whole:** its `didSet` derives `syncSummary` (`SyncSummary`), `syncTransfers`,
  `syncActivity`, `syncActivityCounted` and `syncActive`, each assigned only where it moved, so byte counts
  wake only the progress card and transfers.
- **Per-tick values live in `PlayClock`** (`library.clock`): position, duration, elapsed and remaining
  seconds, sleep left (whole seconds rounded up, `sleepSecondsLeft`), output rate, underruns, clamped
  samples. `snapshot` is assigned only when something else changed, so `snapshot.positionMs` is the position
  at the last change, not the live one.
- **Rows observe flags, not lists:** a song row reads `Library.isPlaying` (`PlayingFlag`); hearts read
  `isFavourite(_:)` (a `FavouriteFlag` per song), so only the rows showing a song redraw. `transport`,
  `shuffled`, `repeatMode`, `sleepTimer`, `playingTrack`, `playingNext` are derived (`Library.derive`) and
  stored only when they move. **A list never reads `snapshot` in the body that builds its rows.** Views of
  the position read the clock, each in its own view (`SleepTimerRow` inside `SleepTimerButton`).
- **A view body does no whole-catalog work.** `Library` keeps `catalogIndex`, `favouriteIds`,
  `favouriteTracks` and `playingQueueRow`; queue sections iterate slices. A heart never rewrites `allTracks`
  or `tracks` (that redrew the whole list). The add-songs and Favourites filters fold once off the main
  thread (`SongKeys`), 150 ms after the last keystroke.
- **Blocking file and keychain work** (bookmarks, File Providers that hang, launch keychain reads,
  `Folders.delete`, journal recovery) runs on `Work.aside`.
- **A steer starts from the live clock** (`Library.withLiveClock`), never from `snapshot`'s stale fields, or
  the bar jumps back after a seek.
- **Optimistic actions settle in order** (`Steered`, `Settling`): play, pause, shuffle, repeat and queue
  edits show at once; a poll begun before the command was answered keeps the steered values and leaves the
  queue alone; steered values drop only on a poll begun after the answer. Every steer calls `nudgePoll`.
- **A skip shows its song at once** (`Steered.song`, `Library.neighbour`, `showSteered`), since the engine
  answers only once the row opened (`OPENING_ANSWERED_WITHIN`). Previous past `previousRestartsPastMs` (3 s)
  steers only the position.
- **A favourite flips everywhere at once** and back with a notice if the write fails; a catalog read begun
  before the write is overlaid with it (`favouriteWrites`).
- `Destination` carries song ids, never `Track` values; `LiveSong` looks the song up when the page draws
  (`.lyrics(nil)` is the playing song).

### Status, failures and erasing

- **One `StatusMessage`** (announced to VoiceOver), drawn with scan and sync progress as one pill
  (`bannerGlass`, thickened so titles never read through), below the navigation bar's row
  (`StatusBanner.clearOfTheBar`). A notice fades after 6 s; a failure stays (with an *xmark*), and no notice
  replaces it. Either flicks away, with a VoiceOver action.
- **Failures are told once:** the engine's `failure` once per text per song; a poll, queue or save failure
  once until that part recovers (the three fail independently); a failing hide pass once per text.
- **A catalog that would not open is asked again** (banner *Try again*, coming forward, every Siri intent;
  `Library.openAgain`). Actions sent while closed are dropped but answered with the open failure, so
  optimistic state settles back.
- `snapshot.waiting` shows as a failure while it lasts, and Now Playing shows `WaitingLine`, since the cover
  hides the banner.
- A scan shows a live count with Stop (`Folders.stopScanning`); removing a folder drops its queued scan.
- **A gone file is hidden, never deleted** (`hide_missing_songs`, given readable folder prefixes): at launch,
  coming forward after `.background`, after a complete scan, and on *Sync now*. It leaves lists and the
  queue but keeps playlist rows and favourite, so no removal reaches the sync ledger as the listener's edit;
  a playlist edit by shown index maps to the stored row (`shown_positions`). Indexing it again restores it.
  A song that is the same recording under another name takes the row's place, moving its playlists,
  favourite, listens and studies (`take_the_place_of_missing`), except that a landed or downloaded song never
  replaces one hidden by removing a folder. Hidden songs found while sync runs force a sync.
- **Erase all data** (last row of Settings, confirmed):
  - reads every song's URI first (`song_uris`, hidden included); if that fails, or the catalog will not open,
    nothing is erased;
  - stops everything that could write (poll, scan, sync, scrobbling, Listen, enrichment, downloads, awaited
    so half-written documents and journals go), reads URIs again, shuts the player down, restores the
    primary icon, deletes each file via `Folders.delete` (only those songs in granted folders);
  - `Erasure.everything` empties Application Support, Caches, Documents and tmp, the `library-features`,
    `playback`, `provider-accounts`, `appearance` and standard domains and every keychain class, then exits;
  - **with anything left** (`ErasureLeftovers`, or a song `Folders.delete` could not remove, then bookmarks
    are kept) the app does not exit and asks for a second erase, since the next launch would resume from what
    stayed.
  - It holds a background task and `ErasingOverlay` blocks every tap.

## Sync on the phone

- **The status banner and sync page lead with what is happening; setup is a step away** (`SyncView.swift`):
  the *Sync this iPhone* switch, `SyncStateRow` (*Sync now*, or *Sync only on this network* with online off
  and a server in use), *Devices*, *Continue listening* (`HandoffRows`), active and ten finished transfers,
  and *Options*.
- **Options pages:** *Songs* (`SyncSongsPage`: follow switches, mobile data, *MusicBrainz copy*, *Let my
  other devices delete songs here* (`SyncConfig.takes_deletions`, on), folder, landing notice) and
  *Connection* (`SyncConnectionPage`: Resonate's server, your own (PEM via `fileImporter`, capped at
  `certificateBytesAtMost`, `sync_keep_certificate`), or *This network only*
  (`SyncConfig.nearby_only`, off), a STUN address (`SyncConfig.stun`), device name). No page names the
  hosted server's domain.
- **Devices rows** key on `SyncedDevice.id` (a reinstalled phone keeps its name); transfer rows on device,
  artist and title (`SyncTransfers.keyed`). An away device swipes to *Remove* (`sync_forget_device`).
- **The pairing code is hidden until tapped** (`PairingSheet`), covered again when the sheet opens or the
  scene leaves `.active` (App Switcher), not selectable, and copied `localOnly` with a two-minute expiry.
- **A new group withholds the old code:** `syncCodeStarting` makes `PairingCode.shown` answer none until the
  restart with the new code is answered, so the running code cannot be handed out.
- **A computer is paired by the system camera** (the `resonate` URL scheme, `resonate://pair/<code>`), so the
  app asks for no camera permission. The root view confirms before `joinSync`, which also turns sync on; a
  join before the keychain read lands waits (`joinWaiting`).
- **The code is in the keychain before sync can offer it:** `AccountStore.readSync(minting:)` mints a blank
  key with `syncNewCode` and writes it before answering; `sync_start` refuses a blank key. A refused write
  throws `SyncCodeUnkept` (page says so, *Try again*), and is retried on next `.active`. `joinSync` keeps
  only the spelling `sync_code_spelled` reads.
- **A setting is kept before sync restarts** (`saveSync` writes and assigns `syncConfig` at once, restarts on
  `Work.inSync`). A failed start reads *Couldn't start* with *Try again* (`Features.retrySync`,
  `SyncStanding.runs`). Sync runs while switched on and online, or with *This network only* regardless
  (`Features.syncRuns`).
- **Activity:** `Features.syncActivity` is fetching while a transfer waits, moves or lands, else syncing from
  *Sync now* until it settles, is refused with nobody nearby, or 45 s pass; the poll then runs every second
  and its nap is cut by foreground changes, a start answering and *Sync now* (`syncNap`, `wakeSyncPoll`).
  Arrivals refresh and landing run in their own tasks (`adoptArrivals`, `landing`, awaited by erase).
- **`transferring`** (the background hold) counts only songs that can land (`landable`: writable folder, no
  back-off). Landing backs off per song (`LandingBackoff`).
- **Landing:** `sync_standing_folders` with the *Organise* layout, then `sync_receive_standing` with the
  standing files (`Folders.standing`, `StandingCopies`), so an existing copy is taken rather than a
  `name (n)`. The folder is `LandingDestination.of` (chosen writable, else first writable); an unreadable one
  holds songs back with a notice.
- **An online device opens `DrivenDeviceView`** (`Destination.syncDevice`), drawn like the player, driving its
  zones. It reads every 500 ms (`sync_watch`) only out of the background (`Following`); positions go to
  `DrivenPlaces`, read only by `DrivenSeek`. The party page keeps round trip and clock gap apart likewise
  (`PartyRoundTrip`). Covers come from local songs of the same title and artist (`HeldSongs`). This iPhone is
  driven as far as `SyncControlPage` (`sync-control`) allows (`sync.md`).
- **`NearbyDevices`** (`Nearby.swift`): sync's multicast beacons need
  `com.apple.developer.networking.multicast`, which free signing cannot carry, so it advertises
  `syncNearbyRecord` as `_resonate-sync._udp` with `NWListener` (random instance name) and feeds
  `NWBrowser` results to `syncNearbyHeard`. A nil record withdraws both; background without transfers stops
  them; `Info.plist` lists `NSBonjourServices`. **A refused Local Network permission** surfaces as
  `kDNSServiceErr_PolicyDenied` on the browser, not a failure: `Features.localNetworkRefused` and the page
  offers *Open Settings*.
- **Coming back from background rebuilds sync** (iOS reclaims sockets, leaving QUIC deaf) unless a transfer
  held the app awake (`transferHoldLapsed` counts as lost): `NearbyDevices.restart`, `applySync`, then hide
  missing songs and force a sync if any.

## Folders and documents

- **`Folders`** is the `Documents` callback. A chosen folder is a security-scoped bookmark (`folders.plist`);
  the app's Documents (`UIFileSharingEnabled`, `LSSupportsOpeningDocumentsInPlace`) is root `local`.
- **A folder URI's path is split on `/`, each piece percent-decoded, and refused whole if a piece is `.`,
  `..` or holds `/` or NUL** (`FolderURI.components(of:)`): `a%2F..%2F..%2Fx` once escaped the folder.
- **URI names are composed to NFC first** (`FolderURI.make`, and in scans, listings and destinations), since
  APFS opens either form and two spellings became two rows; a composed path naming nothing is looked up by
  canonical equivalence (`FolderURI.reached`).
- **Scans** walk at most 32 levels, pass size and mtime (`FileStamp`) to `scan_document`, admit
  `audio_extensions()`, read one folder cover (8 MiB, `FolderCovers`, `keep_folder_cover`) and a same-stem
  `.lrc` (1 MiB).
- **Fresh destinations open `O_CREAT | O_EXCL`** and stay out of scans until `Folders.written` (`delete` too).
- **An opened file plays in place** if inside a granted folder, else from an identical copy in `local`, else
  is copied there. Files arriving together (250 ms batch) queue in order, the first playing at once.
- **Access is measured** (`FolderAccess.of`), cached, and re-measured by `refreshed()` (folder and sync
  pages, missing-song passes, since an unplugged drive still reads readable from the cache).
- **A bookmark resolves once** (`resolvedRoots`); close the scope on the folder URL it was opened on
  (`ScopedDocument`), never on a file URL, which leaked a scope per song.
- **`openDocument` answers not found only for confirmed absence** (`OpenFailure.opening`,
  `DocumentPresence.of`): an unresolvable bookmark, offline File Provider or unreadable folder keeps the song
  and its queue rows.
- **Removing a folder hides its songs** (`hide_songs_under`) and remembers path to root id
  (`forgotten-folders.plist`), so granting it again restores favourites, playlists and listens. A folder
  already granted (`alreadyAdded`) or overlapping one (`overlapping`) is refused, since a shared song would
  get two ids.
- **A scan runs on a GCD queue** `Task` cancellation cannot reach, so it checks `ScanStop`. An unlistable root
  fails the scan; unlistable subfolders are counted and named, and the missing-song pass runs only after a
  scan that read everything.
- **Folders are read again on their own** (`Library.rescanUnasked`): all at a foreground launch and on coming
  forward, Documents 2 s after its listing changes (`DocumentsWatch`, a vnode source). Unasked scans join the
  listener's chain (`QueuedScan`), one at a time, coalesced (`RescanScope`), compare with the catalog shown
  (`KnownDocuments`) and stay silent when nothing is new. A listener's scan turns an unasked one into theirs,
  so covers and sheets are kept afresh.
- **Learnt-by-itself notices are told only with *Notices* on** (`unasked-notices`, off;
  `Library.noticeUnasked`). A listener's scan, stopped scans and failures are always told.
- **What can be rebuilt stays out of backups** (`Backup.leaveOutDerived`): `sync-received`, `sync-staging`,
  `download-partials`, and songs landed from a device into Documents (`Backup.leaveOutLanded`). So does
  `apple-music`, the boundary's folder holding the session, which is a secret rather than derived. The
  catalog is backed up.

## NowPlaying and the audio session

- **`NowPlaying`** owns the session (`.playback`, long-form), reports the route to Rust, pauses on
  interruption and lost route, and drives remote commands and now-playing info.
- **The session is held while any zone sounds** (`Snapshot.heard_elsewhere`), activated only by play or by
  the poll where sound began without one (`SessionAsked`), so opening the app never stops other audio.
  It deactivates with `.notifyOthersOnDeactivation` when stopped or sleep-timer-paused with no other zone
  sounding (`SessionRelease`, `releaseSessionIfDone`, `any_zone_sounds`). Decide from the engine's snapshot,
  never a steered one, or a stop is never released.
- **Interruption or old route gone:** pause every sounding zone (`pause_sounding_zones`) and keep them as a
  resume owed (`InterruptionPolicy`, `owedResume`).
- **Pay the owed resume at the first chance:** interruption end (with or without `.shouldResume`), every
  `.active`, and media-services reset, because iOS often sends no end or no flag. It activates first (a
  refusal keeps it owed, `resumeRefused`), reports the route with a rebind (`output_route_changed(...,
  rebind: true)`), then `play_zones`. A listener's pause or stop or a lost route cancels it.
- **While the shown zone is silent and another sounds**, the info speaks for that one (`NowPlayingSpoken`,
  `ZonesHeard.speaksFor`), with play, pause and toggle only.
- **A refused activation sends no play** (`SessionRefused`), so RemoteIO never starts under a refused session
  (which parked the song, then failed it). It is a plain notice (`playback.session-held`) and owes the
  resume (`InterruptionPolicy.refusedToSound`, `listenerSounded`).
- **Ask the session for the song's rate** (`setPreferredSampleRate`) on song change and activation while *Match the
  song's sample rate* (`follow-song-rate`, on) is set; `0` while off. A rate-only change posts no route
  notification, so read again at 0.25, 1 and 3 s. Once per song (`ratedTrack`).
- **IO buffer** (`SessionBuffer.duration(at:)`): ~46 ms foreground, a whole slice backgrounded, refit on every
  route read (`NowPlaying.fitBuffer`) and restored after Listen. **A session silently ignores a duration past
  4,096 frames at its own rate** (seen on an iPhone 17), so fit to the session rate.
- **Lock screen art** is decoded at the asked size (`LockScreenArtwork`, `ArtworkCache.unkept` above
  `.card`); its handler is synchronous and never waits, and rewrites the info once a bigger size is decoded.
- **Rate shown is the speed heard** (`speed_heard`, 0 paused); `changePlaybackRateCommand` offers
  `speed_steps()` (`Pacing.asked`, `set_speed`). Info is rewritten only when song, transport, art, favourite,
  queue place or count, shuffle, repeat, speed or a >1.5 s position drift changes.
- **A live song is told live** (`MPNowPlayingInfoPropertyIsLiveStream`, no duration and no elapsed time) and
  `changePlaybackPositionCommand` is off for it, as for any song `Snapshot.mayBeSought` refuses.
- **Commands are set before info is written** (and on queue count changes): a paired Watch takes command state
  with each info write. No song loaded: `.noSuchContent`.

### Controls and layout traps

- **A glass control's frame and `contentShape` go inside its `Button` label**, or only the glyph takes the tap.
- **A destructive swipe is `.tint(.red)`**, since the accent tint repaints `role: .destructive`.
- **Reduce Motion is honoured by every animation:** implicit ones via `.motion(_:calm:value:)`
  (`Appearance.swift`), explicit `withAnimation(reduceMotion ? nil : …)`, symbol effects off, transitions
  `.identity`, banners fade. Now Playing's mode swap is instant with a fade.
- **Icon-only controls are at least 44 pt** (`touchTarget()`, inside the label). The active shuffle or repeat
  also carries a dot. A slider speaks its value with unit (`CommittingSlider.spoken`).
- **Now Playing's secondary labels use `nowPlayingInk`** (95 %, solid under Increase Contrast or Reduce
  Transparency), through `secondaryInk()` and `liftedField`. Text on the accent takes `Color.wornInk`
  (`AppearanceState.ink(on:)`).
- **Swift 6 trap: a non-`@Sendable` closure written inside a `@MainActor` type is main-isolated** and traps
  when a framework calls it off-main. Build it `nonisolated` or mark it `@Sendable`
  (`NowPlaying.artwork`, `Features.watchNetwork`, `BackgroundHold.expiry`, the dynamic `UIColor`s of
  `AccentColours`). `MainActor.assumeIsolated` only where delivery is on main.

## Secrets and `Features`

- **Secrets** (provider credentials, scrobbling, AcoustID and AudD keys, sync key) live in the keychain,
  `AfterFirstUnlockThisDeviceOnly`. **`Keychain.read` answers blank only for a missing item and throws
  otherwise**, so a locked keychain never mints a new pairing code over the real one; `Features` keeps what
  it could not read unset and rereads on next `.active`. `write` updates in place, adds only if absent.
  Writes run on `Work.inSecrets`. Plain choices are in `UserDefaults` suites named like Android's
  `SharedPreferences`, same keys.
- **`Features` mirrors Android's `LibraryFeatures`:** request generations refuse stale results, a 30 s
  scrobbling loop (also `tell_loves`), 2 s/30 s sync polling, the landing journal
  (`unfinished-sync-landing`, deleted on next start unless indexed; left if `song_uris` cannot be read). It
  owns lazy `Enrichment` and `DownloadQueue`. Busy flags clear in `work`'s `finally`, only for the current
  generation. The Inspector's artist lookup is its own state. Scrobbling accounts reach the keychain before
  scrobbling starts.
- **Listening history** (`android.md`): `historySpansOffered()`, `history-kept-days`,
  `Features.keepHistory`; export writes `listens.jsonl` via an `open(2)` descriptor to `fileExporter`.
- **Feel** (`FeelSection`, `FeelWords.rows`) shows only the figures heard.
- **Analysis runs while its page is open** (`cancelAnalysis` on leaving); progress is followed every
  `analysisFollowedEvery` (1 s) by its own task (`followAnalysis`), never the main poll. A silent level reads
  *Silent*, the spectrum has a 120 dB floor.

## Playback settings, speed, loops and zones

- **Playback is a page of Settings' Sound group** (`PlaybackView`, `PlaybackPreferencesStore`, `playback`
  suite), Android's six choices. Previous's guess follows `previousRestarts`.
- **Player volume is the boundary's per-zone trim, never an app preference** (`Library.volume`,
  `ZoneVolume.afterShowing`). A drag sends one `set_volume` at a time with the latest owed (`volumeOwed`) and
  wakes no poll.
- **Speed** is More > `SpeedMenu` and, when not 1x, `SpeedReading` under the transport: `speed_steps()` plus
  *Pitch follows the speed* (`Library.setSpeed`, `setPitchFollowsSpeed`). `speed_held`/`SpeedHold` says why a
  choice is not applied (`Pace.heldBecause`).
- **Loop and bookmarks** sheet (`MarksSheet`, `MarksPresentation`, `Navigation.marks`; `mobile.md`):
  `loopFromHere`/`loopToHere` name no moment, so ends land where heard; `LoopNudges`; bookmarks
  (`bookmark_here`, off for in-place songs, a blank name clears it). `LoopMarks` draws the band on the
  scrubber.
- **Zones** sheet (`ZonesSheet.swift`, `ZonesPresentation`; `mobile.md`'s *Zones*): show, hand over, rename,
  remove (not the first), add. iOS has one route, so zones share output unless one plays on a renderer.
- **Renderers:** *Find renderers* (`Library.lookForRenderers`, `renderers`, off), manual renderer and Cast
  receiver addresses (`renderer-addresses`, `receiver-addresses`, re-added on open, `restoreRenderers`),
  `RendererPicker`, and *What renderers play* (`RendererFormatsSheet`, `upnp.md`).
- **A free-signed iPhone finds no renderer or receiver:** SSDP and mDNS need the multicast entitlement, which
  is not in `Resonate.entitlements` (a free signing refuses the profile). Addresses are its only way
  (`cast.md`, `BLOCKED.md`).
- `Library.zones` is read when `zone` or `zones_revision` moves, and every eighth tick with several
  (`ZonesListed`).

## The mini player and Now Playing

- **Mini player** in `tabViewBottomAccessory(isEnabled:)` (26.1+), enabled by `Library.loaded`: previous,
  play, next; swipe sideways to skip, up past 40 pt opens Now Playing. No progress bar or heart (the system
  fixes its height).
- **It fits itself inline** (`InlineFit`, three fits) so resizing redraws only at thresholds; title and
  artist from 150 pt, no next. **Placement and fit changes apply without animation** (`transaction(value:)`),
  or they fight the system's accessory animation. Previous and next stay in the view at zero width and
  opacity inline (`RidesWithThePlayButton`), so they move with the play button. The artist line is
  `Color.primary` at 60 %, never `.secondary` (vibrant, invisible during the zoom).
- **Now Playing builds no AirPlay picker or volume view:** building them in the zoom's first frame hitched.
  `KeptControls` keeps one of each (built by `PlayerWarmup` from 2 s after launch, spaced, only while no
  finger scrolls) and `KeptControlHost` borrows them. The picker takes the worn accent while routed
  elsewhere. The output page shows the session route, rate and latency from `Library.routeReading`.
- **Now Playing** is a full-screen cover zoomed from the mini player's art (`matchedTransitionSource`,
  `.zoom`).
  - **Bleeding cover** on an upright phone with 440 pt for controls (`PlayerCover.bleeds`, `controlsNeed`):
    full-width square from the top dissolving into the field (`CoverMask`). Short phones, accessibility text,
    sideways and iPad keep the framed cover.
  - *Play* is a solid circle (`CentreOfTheTransport`); the format facts are one line (`SpecLine.inOrder`
    isolates each for mixed direction).
  - **The cover's band closes it** where the zoom's own dismissal does not begin (the sides):
    `LargeArtwork`'s `simultaneousGesture` (`CoverSwipe`, `closesPast`, `flungPast`).
  - **Slider drags are `simultaneousGesture`** reading their heading after 8 pt (`SliderDrag`), so a downward
    swipe on them still dismisses.
  - **The scrubber lays out at its grabbed height** (16 pt, 9 at rest) with the 44 pt touch area overlaid.
  - **Seek sliders commit once on release**, clear a cancelled drag (`@GestureState`), and hold the value
    until the clock is within 1.5 s or 4 s pass. The hold ends with the song.
  - **The fill is a Core Animation layer, never SwiftUI animation** (`ScrubberFill`, `ScrubberFillView`
    tracking `PlayClock.positionMs`, `ScrubberCourse`, `ScrubberPace`): SwiftUI interpolated it on the main
    thread every frame and `withAnimation` retimed the cover's spring. It flows linearly ahead two readings
    (`ProgressFlow.step`, `readingsAhead`) so a late poll finds it still moving; a seek, skip, drag, pause or
    Reduce Motion sets it at once. Only whole-second views (`ScrubberElapsed`, `ScrubberRemaining`,
    `ScrubberAccessibility`) update from `PlayClock`.
  - **A live song has no scrubber**: `PlayerScrubber` draws `OnAirLine` (`LiveMark` and the output line) in
    its place, and `SeekScrubber` takes no drag or seek key while the song may not be sought
    (`Library.mayBeSought`, `OnAir.swift`). It offers no download, loop or bookmark. The boundary reads a
    paused channel as stopped with its song still loaded, so the poll takes `Snapshot.asDrawn`, which draws
    it paused; play rejoins what is on air.
  - **Transport** needs 252 pt; where it does not fit, `TransportRow` puts Shuffle and Repeat beneath. Both
    rows stay left to right. Repeat cycles off, all, one.
  - **Modes** (`PlayerModeButtons`: Lyrics, Zones, AirPlay, Up next) are four quiet peers, the open one a
    solid circle, capped to the narrowest column at a fold; their symbols stop growing at the first
    accessibility size.
  - **Volume** (`VolumeRow`) is a drawn capsule over an `MPVolumeView` at 1 % opacity (`VolumeDriver`, which
    also suppresses the system HUD), because its own slider lays out late. `SystemVolumeLevel` KVOs
    `outputVolume` on `Work.inSession`; seed from the slider only when the session gives no level above 0
    (`lastShown`), since a new `MPVolumeView` holds a stale value.
- **Now Playing's top bar is the cover's own** (`PlayerBar` in a `safeAreaBar`: *Close*, *Share*, *More*;
  `containerCornerOffset` clears iPad window controls), never a navigation bar: building one with its menu
  in the zoom's first frame held the main thread about 54 ms. **It holds no closure and no song**
  (`CloseNowPlaying`, `SharePlayingSong`, `PlayerMoreMenu`, `PlayerAsks`) and reads `playingTrack` when
  chosen, so no button or `UIMenu` is rebuilt by a mode or song change. Sleep, equaliser, visualizer and
  output are in *More*.

### Now Playing motion and performance

- **Lyrics and Up next share one layout** (`NowPlayingView.layout`): only titles, pane, countdown and volume
  come and go, so no control crossfades with itself.
- **The cover is one view moved by transform:** each layout reports an empty slot (`LargeArtwork`,
  `CompactTitles`) through `CoverSlot` keyed by `CoverPlace`; `MovingCover` draws once and scales and
  offsets to it. Two views under `matchedGeometryEffect` remeasured a live image each frame.
- **Never `.shadow` on the artwork:** `CoverShadow` is a once-rasterised shadow-only `Canvas`
  (`rendersAsynchronously`), since `.shadow` re-blurs every frame the field behind moves.
- **Panes** fade in over `Arrival.animation` as the cover starts to shrink (`settled`), out in 0.12 s.
- **A mode change, the opening zoom, a handover, the pause spring and a grab ask 120 Hz**
  (`FrameRateBoost`), none under Reduce Motion or with the scene away; the field rests meanwhile
  (`BackdropView(resting:)`) until the spring is removed (`completionCriteria: .removed`).
- **Opening** is held at least `openedWithin` (0.7 s) and until the presentation finished
  (`PresentationProbe`, `viewDidAppear`, at most `openedAtMost`). `viewWillDisappear` rests it again on close
  (`FieldRest.closing`). The field samples the cover, takes the Metal pipeline and subscribes to loudness
  only afterwards. 120 Hz is asked in `Navigation.nowPlaying`'s `didSet`.
- **The cover is decoded at its own size before opening** (`NowPlayingOpening.prepare`, `coverMeasured` or
  `estimatedBucket`), so no swap from the small picture mid-zoom.
- `NowPlayingField` reads `FieldRest`; volume and mode rows only its opening flag, so waking the field does
  not rebuild the body.
- **Heavy per-view work waits:** the volume observer starts after opening or on touch; the `MPVolumeView` is
  mounted 600 ms later or on touch.
- **A song change hands cover and words over** (`motion.md`'s *The song change*): 280 ms smoothstep
  (`Handover.animation`), nothing slides, not directed.
  - `ArtworkView(handsOver: true)` keeps the leaving picture opaque beneath while the new one fades in.
    Only another song's picture hands over (`pictured`).
  - **Every picture is cropped to the view's frame** (overlays, `ArtworkClip`), never `ZStack` children, or
    a non-square cover widens the stack.
  - **Titles crossfade in place** (`contentTransition(.opacity)`), never as two keyed copies (the stack took
    the taller and the layout jumped). `HeldHeight` holds the tallest title height per width; words and heart
    sit at the block's foot.
  - A slot moving without animation is followed in 0.25 s (`settlesOnItsSlot`).
  - `SongChange` keys on `Track.pictureKey`, so pause, favourite or art revision never re-animates.
- **Motion vocabulary is the desktop's** (`ResonateLogic/Motion.swift`): `MotionSpan` (150, 140, 280 ms),
  `MotionCurve`, turned into `Handover`, `Arrival`, `Flip` (`Appearance.swift`); no view names its own
  duration. `MotionRendering.of` is the one rule: under Reduce Motion handover, flip and bar flow are
  instant, arrivals still fade; nothing animates with the scene away.
- The play/pause symbol replaces inside `Flip.animation`; the heart bounces only on a tap that favours.

### Signal path and the queue

- **The quality line is the signal path once open** (`QualityLine`, `Library.signalPath`, `SignalWords`):
  format, mode and route, a button to `SignalPathSheet` (*Source*, *Processing* in chain order, *Output*).
  Before a path opens it holds the last output rate (`lastOutput`), or it shrinks and grows between songs.
  The route is described with every reading (`NowPlaying.report`, `RouteReading.described`, `kind` from the
  port type).
- **Up next** (`UpNextList`) opens on what plays next: History above (faded), *Playing next* (`next_first`,
  `next_count`), then *Continue playing* (or *Up next*), headed by rows (`QueueHeading`), never `Section`
  headers, which banded under a square blur.
- **The player's list is a window** (`QueueSections` shows 50 heard and 200 ahead, widened by 200 as `widenedBy`): a whole library in a `List` set up every row and swallowed taps. Rows are told they do not
  play (`BareTrackRow`'s `current`).
- `onMove` and `move_in_queue` share a convention. **Playing next and Continue playing are one drag domain**
  (`joinedRows`, `RowMoves.joined`), since `move_rows` decides asked or in-order from the row before the
  landing. A row outside offers *Move to Playing next* (`NextPlacement`).
- The *More* menu's *Queue* section (*Save queue as playlist*, *Clear queue*) is read from `queueShape`.

## Pages, lists and collections

### Menus, rows and lists

- **One song menu everywhere** (`SongPages`: details, share, another version, tags, lyrics, analysis, album,
  artist), grouped by effect in `TrackMenu` (queue, `SongKeeping`, `SongPages`, `SongRemoval`). Queue and
  playlist rows reuse its parts with their own endings (a queue row offers no Play next or Add to queue).
- **Play next and Add to queue** are a song row's leading swipe and menu, and a collection's
  `CollectionMenu`. Every album, artist and playlist row acts on the whole collection (`collectionActions`,
  `CollectionSource`).
- **One row per kind:** `CollectionRow`, and `TrackRow` for songs everywhere. Only its `PlayableTrack` reads
  `Library.isPlaying`. Artwork edges are `@ScaledMetric`.
- **A song row has one static shape** (`TrackRow` is `BareTrackRow` under `StandardTrackMenus`; selection is
  read inside it). A `List` counts the rows a `ForEach` makes, and a branching body built all 300 to count
  them (about 25 ms). A row with its own menu and swipes uses `BareTrackRow`.
- **No row holds a sheet or a haptic:** `Navigation.addingToPlaylist` is presented by one
  `PlaylistPickerHost` on the root and one on Now Playing; Play next, queue and heart are felt via
  `Navigation.feelQueued`/`feelHeart` (`FeltFeedback`). Per-row sheets cost every scroll.
- Now Playing's titles are menus of `SongDestinations` only; tags are in the Inspector.
- **The tag editor opens after Now Playing closes** (`Navigation.editTags`, `taggingAfterPlayer`,
  `playerClosed`), since the root cannot present over the full-screen cover. Versions and variants wait the
  same way.
- **Find another version** (`VersionsSheet`, `Navigation.findVersions`, `find_versions`, `chooseVersion`,
  `forgetVersionChosen`; `mobile.md`'s *Another version of a song*): a served version downloads first.
  *Variants* (`songs_with_variants`, `VariantsSheet`, `chooseVariant`) shows only where the song has them.
- **Download progress wakes only what shows it** (`DownloadQueue`): the downloads page reads `jobs`, the
  toolbar `activeCount`, a row its own `DownloadStandingFlag`. Job row buttons are `.bordered`, never
  `.glass` (glass in a scrolling list was recomposited every frame).
- **A run of finished downloads refreshes the library once** (`DownloadQueue.landed`, `settleLandings`).
- **A destination already on top is not pushed again** (`Navigation.open`).
- **Navigation outlives the process** (`NavigationKeeper`, `KeptNavigation` in
  `@SceneStorage("navigation")`): restored at first appearance, then checked once the whole catalog is read
  (`wholeCatalog`), cutting a stack at a gone song, album, artist or playlist. A failed read cuts nothing.
  Now Playing and sheets are not kept.

### Collection header

- **A collection page is led by its cover** (`Sleeve.swift`, arithmetic in `ResonateLogic/Sleeve.swift`):
  `CollectionHeader`, `ServedHeader`, mixes, playlists and Favourites draw one `SleeveHeader`: full-width
  cover dissolving (`SleeveFade`) into a still ground (`BackdropView(moving: false)`), then a headline
  (`headline(for:)`), artist (a link on an album), year/count/length, shared format. No cover gives a neutral
  ground with the initial (`ArtworkStandIn`). Regular width or compact height stands the cover beside the
  words (`SleeveShape.beside`). Pulled down it grows. `SleevePage` hides the scroll edge effect until the
  headline reaches the bar (`SleeveTitlePlace`). Favourites searches in its own `PageSearchField`.
- **One primary action a page** (`PlaybackButtons`): accent *Play* (`PrimaryAction`, symbol and words
  separate views, since a `Label` icon in a list takes the list tint), neutral *Shuffle* (`RoundAction`).
- **Text on a cover-drawn ground stays legible:** `BackdropTone.page`, quiet words `Color.quiet` (never
  `.secondary`), held at 4.5:1 by `quietWordsAreLegibleOnEveryCoverDrawnPage`. The playing row uses primary
  ink there (`coverGround`).
- **Rows are dense and unboxed:** 46 pt cover (`Measure.songCover`), `songRowInsets`, no separator; a heart
  only on favourites. Section headings on cover-led pages are rows (`SectionTitle`, `sectionTitleRow`),
  never pinned headers; the whole heading links (`SeeAllHeader`, `SeeAllPageHeader`).

### Albums, artists and playlists

- **Albums list by disc** (*Disc N* only with more than one), artist credited only where it differs.
- Learning a release refreshes local and missing rows together; a cancelled album read never publishes after
  navigation; missing rows at a held disc and position, or repeated identities, are suppressed.
- **Songs the album lacks stand greyed at their places** (`mobile.md`'s *The songs an album lacks*):
  `album_songs_not_held`, `learn_album_songs` once per key, `AlbumDisc.of`, `NotHeldSongRow` with
  `DownloadBadge`. Play, Shuffle and summaries read held songs only.
- **The artist page greys in the missing discography** (`artist_releases_not_held`,
  `artist_songs_not_held`; `learn_artist_discography`, `learn_artist_songs`, `learn_artist_covers`, each
  until 0): release tiles (`UnheldSleeve`, `UnheldSleeves` 16 MiB, `UnheldReleaseSheet` with *Download all*)
  and songs (`NotInYourLibrary.songsShownFirst`, *Show all*).
- **A failed read is never drawn as empty** (`ReadFailure` with *Try again*), or the tag editor's Save would
  overwrite tags with blanks; the lyrics pane uses `Features.lyricsUnread`; context actions report; *Save all
  for later* stops at the first failure.
- **Collections are grouped in Rust, never matched in Swift.** `Destination.album` carries the album key
  (`AlbumHit.key`, `Track.albumPage` = `album_key`, nil hides *Go to album*). Pages read on `Work.onScreen`
  in `CatalogReading` tasks keyed by `collectionGeneration` and `catalogEpoch` (so the body is not rebuilt by
  catalog reads) and assign only what differs. An album or artist that empties follows where its song went,
  or pops.
- **Playlist rows** are keyed by song and occurrence; every edit reads the latest revision on the library
  lane; a reload lands only if latest (`Features.playlistRequest`); the page pops when the playlist goes.
  Hidden songs are not counted.
- **A saved search** (`MusicPlaylist.search`, `android.md`'s *A playlist is a list or a saved search*) is the
  same page without add, edit, move or device sections, offering *Edit search* (`revise_search`).
  *Save as playlist* and *Edit search* open `SavedSearchSheet` (`SearchOrder.offered`, `SavedSearchDraft`;
  a `keptOrder` from a later build selects none and says so).
- The playlist picker stays open until the edit answers; Now Playing's is made for the song playing when
  opened.

### Home

- **Home is the first tab, a listening feed repeating nothing the Library holds** (`HomeView`, greeting
  `HomeGreeting.of`), in order:
  - the lead (`HomeLead`): the loaded song as a sleeve with *Resume* or *Pause*, else the last album with
    *Play* and *Shuffle*, else just the greeting (`HomeGround`);
  - *Jump back in* (`HomeJumpBackIn`, `JumpBackIn`: one page of `filtered_tracks` heard newest first, each
    album once);
  - *Made for you* (`HomeMixes`, up to twelve from *Made for you*, *Rediscover*, *From your listening*;
    *Yours* mixes stay on Suggestions; `CardPlayButton`);
  - *Recently added* (`HomeRecentlyAdded`, a snapping `HomeCarousel` with glass play; no caption over a
    cover);
  - *Artists you play* (`HomePlayedArtists`, ranked by `listening_detail`);
  - *Browse* (`LibraryPlaces`, also the empty Search page; `PlaceTiles.swift`; covers `PlaceCovers`,
    `HomeFeed.placeCovers`);
  - *Your playlists* (`PlaylistShelf`), *Your listening*, and *Listen together* (party, remote control,
    paired devices, handoffs).
  - An empty catalog shows `EmptyLibrary` (*Choose music folder*).
- **A *See all* naming a kind opens that Library shelf in the shelf's order** (`Navigation.showLibrary`), a
  tab switch.
- **Home's feed is one process-lived read** (`HomeFeed`, `Features.home`, read via `HomeFeedReading` so the
  page body reads no trigger): unchanged `catalog_revision` and day (`HomeMoment`) returns early; else three
  reads run on `Work.onScreen`, each part assigned only where it differs, one read at a time, an ask meanwhile
  owed. A failed part leaves the moment unset. **A counted play moves the revision but not `catalogEpoch`**,
  so it is also asked on appearing, on coming forward, when Now Playing closes over Home and by pull.
- **Your listening is a seven-day glance card** (`HomeListeningGlance`, `ListeningGlanceViews.swift`,
  sums in `ListeningGlance`), opening Statistics (a `NavigationLink` in a disabled horizontal `ScrollView`,
  to hide the chevron). Total, pace and trend (`ListeningTrend`), a seven-capsule chart, up to three facts.
  A quiet week leads with all time and no chart; no plays says *No plays yet*. It is read from its own
  all-time `statistics` and `listening_detail`, never the Statistics page's `loadStatistics`, so a period
  picked there never leaks in. VoiceOver hears one element (`ListeningGlance.spoken`).

### The Library

- **The header is two lines and no navigation bar** (`LibraryHeader.swift`, `LibraryView`, `LibraryShelf`,
  `Navigation.libraryShelf`):
  - `LibraryMasthead`/`ShelfWords`: the four shelf names in heavy type are selector and title, in a
    `safeAreaBar`, never moving; VoiceOver hears a tab bar. Over a themed background nothing is drawn behind
    it (any material reads as a grey slab); rows are masked away (`RowsFadeBelowMasthead`,
    `OpenBelowMasthead`), on a plain page `MastheadGround`.
  - `LibraryBand`: the shelf's action (`LibraryLead`), what it holds (`LibraryFacts`, lengths summed where
    the list is read), and a glass capsule of search, arrange and more (`LibraryTools`, `FilterMenu`,
    `CollectionOrderMenu`, `PlaylistOrderMenu`, `LibraryMoreMenu`, `LibraryMenuItems`). It rides away with
    rows and returns on scroll up (*Search*, `LibrarySearchReveal`).
  - Search takes the band's place; selecting takes both lines (`SelectionMasthead`); filter tokens stand
    below (`FilterChips`).
  - A pushed page is titled inline (`RootStack`), or it may draw a large title over its first rows.
- **Each shelf is its own scroll view**, so the tab bar still minimises and rows keep swipes (a sideways
  pager would lose both). An empty catalog keeps names and Playlists (they arrive by sync).
  - *Songs* (`LibrarySongs`, `SongsBrowsed`) windowed rows (*Browsing*).
  - *Albums* (`LibraryAlbums`): `AlbumGrid` (150 pt columns) or `AlbumRows` (`AlbumsLayout`,
    `albums-as-rows`); accessibility sizes draw rows only.
  - *Artists* (`LibraryArtists`): circle rows with section index; a letter is a row (`ShelfLetter`), never a
    pinned header over portraits.
  - *Playlists* (`LibraryPlaylists`): `PlaylistCard` grid led by *Favourites* (`FavouritesEntry`, own view so
    a heart never rebuilds the shelf) and a *New playlist* tile when none; *Party* row at the foot. Creating
    and importing playlists live here alone (`LibraryAsks`). Accessibility sizes draw rows.
- **Albums and artists are ordered apart** (`albumOrder`, `artistOrder`). An unread list spins, a failed read
  says so (`ShelfStanding`, `collectionsUnread`).
- **A sort menu is a `Button` per order** (`OrderOption`, checkmark and `isSelected`), never a `Picker`;
  *Descending* is a toggle (`DescendingOption`) and choosing the held order does not flip it. Playlists sort
  in Swift (`PlaylistOrder`: name, recently added, most songs); Favourites sorts in Rust
  (`SongOrdering.favourites`, `SongOrderMenu`), never in Swift.
- **A shelf of cards builds only the cards on screen** (`Shelf` in `Layouts.swift`, `LazyHStack`; `HStack`
  at accessibility sizes); mix cards reserve two lines so a row is one height.
- **A shelf is opened by name** (`LibraryOpening`), emptying the stack; no `Destination` names a shelf.
  **Old kept stacks are migrated** (`KeptNavigation` decoder, `CarriedOver`): old Songs, Albums, Artists and
  Playlists pages become the shelf chosen.
- **A cover pushes with `NavigationLink(value:)`**, never a button appending to `Navigation.paths` (no slide).
- **Selecting songs** (`RowSelection`, `SelectedSongs`, Songs shelf only): *Select* in the long-press menu,
  the band's *More* and a VoiceOver action (`SelectableByName`); a long press stays the menu, unlike
  Android. Taps toggle, rows lose swipe and menu; `SongSelectionBar` acts (play, add, favourite, queue,
  delete) and ends selection, as do shelf, filter or search changes. **Many hearts are written in chunks of
  fifty** (`Library.setFavourites`, `favouriteWrites`), so a pause never waits; a newer heart skips a song,
  a refused chunk rolls back.

## Playlist files and listening

- **A playlist file is read, never kept** (M3U, M3U8, PLS, XSPF; `playlist_file_extensions()`,
  `org.resonate.playlist`): `import_playlist_file` reads at most one byte past 8 MiB, notices the songs found,
  and `Features.playlistToShow` opens it. Export from playlist options (`export_playlist`, `PlaylistFile`).
- **A pasted playlist link is imported once or kept in step** (`mobile.md`'s *A playlist kept in step with its
  link*). The boundary says which service a link names (`playlist_link_service`), so Swift keeps no host
  list. A kept playlist's options offer refresh, *Keep in step* and *Forget the link*
  (`refreshLinkedPlaylist`, `keepPlaylistInStep`). **It refreshes itself** while active and online
  (`followLinkedPlaylists`, `LinkedPlaylistPace`: a minute in, every ten minutes); only a refresh that moved
  rows is told, unasked; failures say nothing.
- **A Deezer or other profile link** (`profile_link_service`) is asked nothing online: *Follow profile* or
  *Move once* (`Features.followProfile`), then *Followed profiles* on the shelf (`unfollow_profile` keeps the
  playlists). Timed refreshes follow due profiles (`profiles_due_a_refresh`) (`mobile.md`'s *A Deezer profile
  is followed whole*).
- **Spotify** is a Settings page (`SpotifyView.swift`, `SpotifyWords`; `mobile.md`'s *A Spotify account on a
  phone*): client ID and refresh token in the keychain, `configure_spotify`. Sign-in opens in
  `ASWebAuthenticationSession`, which keeps the app running while the boundary's loopback redirect answers
  (Safari would suspend it). Rotated tokens are kept (`keepRenewedSpotifyToken`). Not seen on a device
  (`docs/BLOCKED.md`).
- **The queue saves as a playlist** from Now Playing's More menu, repeats kept.
- **Statistics** is a page (`StatisticsView.swift`, from Home and Library tools). The tiles and chart take the
  period the loaded data was read for (`Features.statisticsDays`), so a loading pick never divides by another
  span. The chart (`ListeningChart`, `ListeningBar.span`: days, weeks or months; at least seven places) cuts
  days at the phone's midnight; drag selects a bar (grouped on `Work.aside`), and VoiceOver steps it as an
  adjustable element. Most listened songs, albums, artists; library shares (`library_breakdown`); *No plays
  yet* leaves the shares.
- **Recently played** is a phone-only Suggestions mix and a *Last played* sort (`TrackOrder.played`).

## Sharing

- **A song is shared as a link, never a file** (`Features.share`, `Sharing.swift`; `share_link`,
  `library.md`'s *A share is the link alone*): from song menus and Now Playing, presented by the player while
  it is open, else the root. Latest ask wins; no link says so.

## Tags

- **Tags are edited in a sheet** (`TagEditor.swift`): where `tags_writable` and the folder is writable, and
  *Edit album tags*. Several songs show shared values and *Mixed*, send only changed fields, at most 500.
  `edit_tags` runs inside `Folders.withPaths` (security scope held for the write). *Undo tag edit* in Library
  tools (`tags_to_undo`).
- **Deleting** (`Deleting.swift`): *Delete song* where writable (`songDeletable`), confirmed on whichever view
  is in front (`DeleteSongsConfirmation`). **A file is forgotten only if it is gone:** `Folders.deleteSong`
  never counts a file of an unknown folder as gone, and `FileRemoval` counts a failure as gone only for
  no-such-file under a root still there, so an unplugged drive or offline cloud file is never forgotten nor
  told to other devices (`forget_deleted_songs`, else `DeletionFailure.filesKept`).
- **Delete from every device** (sync on): `forget_songs_deleted_everywhere`; the sync poll asks
  `take_deletions_from_other_devices()` and deletes what it can, retrying the rest on next open.
- **Identical songs** (`IdenticalSongsView`, `identical_songs`): a copy is deleted only where
  `Folders.provenApart` reads both inodes and finds them different (a failed lookup refuses) and
  `confirm_identical_copy` agrees (`android.md`); then folded into the kept one.
- **Higher quality versions** (`HigherVersionsSheet.swift`, plain playlists; `mobile.md`'s *Higher quality
  versions of a playlist*): `keep_higher_versions`, downloads queued, nothing deleted.
- **Organise** a writable folder from its row (`OrganiseView.swift`; `android.md`'s *A folder is organised*).
  Layout kept as `organise-pattern` (`KeptLayout`; old `organise-layout` read with brackets as letters),
  checked by `organise_layout_problem`, previewed (`plan_organise`); **a plan stands only for the layout it
  was made for.** It waits for scans and holds later ones (`Library.afterScans`), so new URIs never index
  beside old rows. `Folders.file` never overwrites, stays inside the root, moves a same-stem `.lrc` and
  removes emptied folders; `documents_moved` on `Work.inOrder`. *Put files back* for the session. *Organise
  new songs as they arrive* (`organise-new-songs`, off; `songs_arrived_under`, so a folder's first scan files
  nothing).
- **MusicBrainz copy** page (`MusicbrainzCopyView`; `mobile.md`'s *A copy of MusicBrainz fetched from a
  desktop*), words in `MusicbrainzCopyReading`, switch `SyncConfig.musicbrainz_copy`, *Remove the copy*
  (`removeMusicbrainzCopy`). It polls itself every second only while receiving
  (`followMusicbrainzCopy`), never speeding the sync poll.
- **Manage storage** page (`Storage.swift`; `mobile.md`'s *Re-compressing a song and the songs by size*):
  `largest_songs` paged (`StoragePages`), *Delete* and *Delete from every device* (offered with sync off
  too: the catalog queues the deletion, and the message says so), *Re-compress* FLAC with a ceiling
  (`recompress-to`), asking before lowering resolution. The run (`Recompressing`, held by `Library`) survives
  leaving the page under a background task. **Each song runs between scans** (`Library.betweenScans`);
  replacement goes under `NSFileCoordinator` with `replaceItemAt`, so the original stands until the copy is
  whole; a refused write or reindex calls `forget_recompress_stage`.

## Appearance

- **The look is a sleeve and its liner notes:** the cover is the page, type carries hierarchy, containers are
  few. Accent and artwork carry colour; chrome is neutral. Format text uses `spec()` (tabular, never
  monospaced), figures `figure()`, and `RootView` is `.monospacedDigit()`. A surface is the page ground or
  glass, never a gradient; no decorative tinted tiles, no sparkle or wand symbols. Favourites fill the accent
  (`Color.worn`). Swipe actions keep fixed hues (next indigo, queue orange, favourite pink, playlist blue,
  remove red). The empty mark is the app's five bars (`ResonateMark`, `Mark.swift`). Empty states say what
  is missing and the gesture that fills it.
- **Accent** (`Appearance.swift`, Settings › Appearance › Accent colour): *Resonate*
  (`ResonateAccent.native`) or `ResonateAccent.every`, kept as `accent` in the `appearance` suite.
  **Draw it with `Color.worn`, never `Color.accentColor`** (that reads the asset catalog, not a tint set in
  code). Light mode draws the hex 28 % deeper. It sets the alternate icon; requests are chained (the system
  refuses a second while one is pending) and reconciled at launch.

## Suggestions and generated art

- **A mix's art is drawn, never stored** (`MosaicArtwork`, `Mosaic.swift`): one cover whole, two to four 2×2,
  two and three repeat corner to corner (an empty quarter read as a failed load). No cover gives the neutral
  ground with the mark and name, no gradient (`MixAccents` is unread).
- **Suggestions** (`SuggestionsView`, `OfferedMixes.shelves`): `suggested_lists(time_zone,
  utc_offset_seconds)` (`mobile.md`'s *Made for you*), each a `SuggestedMix` with title, reason and symbol
  (`Suggestions.symbol`), plus phone-only *Your favourites* and *Recently played* under *Yours*.
- `Destination.mix(id)` opens `MixView`, drawn as an album page, reading the mix itself, never setting the
  Songs filter; a restored id reads the lists again, and a retired one says so. Play and Shuffle take every
  song (`Library.everyPage`). A list mix offers *Keep as a playlist that fills itself*
  (`keep_search_as_playlist`).

### Explore in Suggestions

- `ExplorePlaylistsSection` sits right below the first shelf. An Explore list reads as a mix page and card
  (`ExploreArtwork` over `ExplorePlaylist.covers`, distinct sleeves, `ExplorePlaylistKind.symbol`, no
  sparkle; `ResonateLogic/Explore.swift`).
- `ExplorePlaylistView`: `ServedHeader`, Play and Shuffle, `ServedSongRow`s with `ExploreDownloadAction`
  where the service may download; menu has Play next, Add to queue, *Download all*, Refresh.
  `ExploreLoading` is the spinner and words. A mix's page weaves no suggestions in.
- `ExploreDownloadButton` shows on streamed suggestions in Now Playing and `QueueRow`; the queue header mixes
  suggestions in while a service plays (`ServedChoice.anyPlays`).
- The Online switch persists Explore (on). *Suggestions picked by* (`SuggestionAlgorithmView`,
  `Destination.suggestionAlgorithm`, `SuggestedBy`, `suggestion-algorithm`, unknown reads Resonate) tells
  `configure_suggestion_algorithm`.

## New releases

- **The phone looks for the held artists' new releases** (`NewReleasesState`, `NewReleases.swift`;
  `mobile.md`'s *New releases*) while the look is on, online is on and the app is in front
  (`NewReleasesPace`: two minutes after opening, then hourly, repeating `look_for_new_releases` until
  `stopped`). `new_releases_untold` is told in one notice and marked; no system notification.
- Switch in `EnrichmentSection` (`new-releases`, on). Home draws *New releases* after *Artists you play*
  (`HomeNewReleases`, `NewReleaseViews.swift`), with *Save for later* (`want_new_release`) and *Dismiss*.

## Search

- **The library is searched in Rust, never filtered in Swift.** `SearchModel` (one per tab:
  `librarySearch`, `tabSearch`) asks `search_library` 150 ms after the last keystroke, one native search at a
  time per model, checking its generation, so obsolete queries never pile up.
- Highlights (`highlights`, UTF-16 ranges via `NSRange`, `lit`) are cached per text, query and column.
- **A refresh never reorders shown songs** (`SearchModel.steadied`): a heart moved the row under the finger.
- **Long results page** by 500 (`moreSongs`, `search_tracks`); a refresh rereads as many as shown.
- **A shared playlist's or party link is offered, never searched** (`SearchModel.invitation`,
  `invitation_kind`, `InvitationFound`, `Together.arrive`) and never kept in recent searches, since its code
  is the key.
- **The Library tab searches the shelf shown** (`LibrarySearchField`, results in `LibraryFound`; Playlists
  folds names). **Results reach their `List` as rows, never under `.equatable()`**, which made one cell of
  them so a swipe slid them all.
- The field's history card shows the latest ten searches (`recent-searches`, shared); *Keep search history*
  (`keep-search-history`, on) off forgets them.
- **The band or field scrolls away and returns on a scroll up** (`SearchReveal`, `turnsAfter` 24 pt,
  `revealsLibrarySearch` margin, `LibrarySearchReveal` read only by `RaisedWithTheScroll`, so scrolling never
  rebuilds the glass field). Floating over rows at the top it would cover *Play*. It stays while focused,
  holding text or under VoiceOver. Results and browse are two `List`s (`SongsList`).
- **Filters shape browsing only, search spans the catalog** (`FilterMenu`, `FilterChips`; names read off main,
  `FilterNamesReader`).
- **The Search tab is one list** (`SearchTab.swift`): *Library* (Top, *See all*) then *Online*
  (`OnlineSeeAll`), drawn alike: `SearchHeading`, `SearchSubheader`, songs as rows, albums and artists as
  shelves (`AlbumShelf`, `ArtistShelf`, online variants), captions with reserved lines
  (`SearchCardCaption`). Headings are rows in each `Section`, never pinned headers. An empty kind draws no
  heading.
- **Online covers** come from `online_cover` (`OnlineCovers`, `OnlineCover`, cached, nothing while offline).
  Artists wear initials (`ArtistMonogram`).
- A shared link asks online only; offline shows `OnlineOffRow` into Settings.
- Downloads live on a toolbar page (`DownloadsButton`). With no text: `LibraryPlaces`, then recent searches.
- **Online search asks as you type:** 450 ms, any non-blank text (*U2* is asked), one generation
  (`searchRequest`), last 64 answers by spelling (`OnlineAnswers`), forgotten when an account, a role or the
  order changes. Text starting `http://`, `https://` or `spotify:` is a link. Query and answer live on
  `Features`.
- **A search walks the listener's ranked order** (`mobile.md`; `BeyondWalk` over `begin_search_beyond`,
  `step_search_beyond`, `end_search_beyond`), each step drawn as it lands and new text ending the walk.
  `BeyondContent` says who is asked, who answered and who could not be reached (with *Try again*); rows that
  came with a refusal are kept. Nobody in the order links to *Search beyond your library*.
- **MusicBrainz's rows are as they were** (`OnlineTopSections`; artist, album and release have their own pages,
  `OnlineArtistPage`, `OnlineAlbumPage`, `OnlineReleasePage`; song rows keyed by position since playlists
  repeat songs). **A service's are songs to play in place** (`OfferedTopSections`): play, play next, queue,
  download where the service may, and albums and artists opening `Destination.served`. *Go to album* and *Go to
  artist* show only where the same answer holds that album or artist, since a song names no address of them.
- **Words sung** are a chip in `SearchHints` (*Sung in N songs*, `search.sung-in`, `LibrarySearch.sung`) that
  puts `lyrics:"…"` in the field; `SearchReadings` are plain capsules, never glass.
- **With shuffle on, a pressed search song shuffles `allTracks` from it**, not the results.

### Search field traps

- The Search tab attaches its system field to a stable view outside the changing list, and nothing is added to
  its toolbar as the query changes, or the first keystroke replaces items under the focused field.
- **The Library tab's field is a sibling of the shelf in a `ZStack`, never an overlay** (`LibraryShelfContent`
  is a `Group`, so an overlay was rebuilt at the first keystroke and lost focus).
- No spinner in a library search (a toolbar spinner rebuilt the bar or drew an empty glass slot).
- Choosing a result resigns the first responder (`Keyboard.stow`), not the focus binding. The Search tab
  dismisses the keyboard interactively, Library immediately.

### Browsing

- Songs are read with `filtered_tracks` pages pinned to the first page's revision (`Paging.pinned`,
  `filtered_page`), so enrichment does not rebuild the index per page; albums and artists via
  `albums(order)`/`artists(order)`, cached. Ordered matches are kept 30 s (`Ordered`).
- **Lists are drawn as a window** (`RowWindow`, 300 rows, `MoreRows`): one `ForEach` of the library had its
  ids diffed on the main thread. The default order is added, newest first (`SongBrowsing.defaultFilter`, no
  token). `EmptyLibrary` shows only once the catalog was read empty with no scan.
- Playlist search folds names (`searchFolded`, core's `folded_letters`).

## The backdrop

`BackdropView(track:moving:)` (`Backdrop.swift`) is the flowing field behind Now Playing, lyrics, visualizer
and collection pages. Collection pages pass `moving: false`: one frame rendered to a `CGImage`
(`StillBackdrop`, `FieldPicture.rendered`, last eight kept), no Metal layer or link. With no palette yet it
draws nothing, never another colour first.

### Palette

- **`Palette.sampled`** (`Colour.swift`; `Backdrop.palette`, off main): five linear-sRGB colours from a 32×32
  Oklab sample by k-means seeded from median lightness and far percentile points. Dark pixels are kept;
  near-white glare is dropped only when the cover is also vivid. A nearly hueless cover keeps its greys.
- Lightness is compressed above a knee: coloured clusters sit in `darkest`..`lightest`, hueless in
  `darkestGrey`..`lightestGrey`. `BackdropTone.dark` and `.light` keep comfortable contrast; only a coverless
  song uses the accent palette.
- A view whose cover is not sampled opens on the accent palette and crossfades, never black. Sampled as the
  song changes (`BackdropView.prepare`, `NowPlayingOpening.prepare`, also on becoming active), remembered
  per song and art revision (`PaletteMemory`); a superseded sample is dropped.

### Shader and rendering

- **The shader is Metal in a Swift string** (`BackdropShader.source`, `makeLibrary(source:)`,
  `BackdropPipeline.prepare` at launch): the SDK's offline `metal` compiler is arm64 Mach-O and cannot run on
  Linux, so no `.metal`/`.metallib` and no SwiftUI `ShaderLibrary`.
- `FieldUniforms` (416 bytes, mirrored by `Field`, checked before the pipeline is built) go through
  `setFragmentBytes`, colours already in Oklab. Every period divides 360 s so the clock wraps seamlessly.
- **The field draws off the main thread** (`FieldThread`, `FieldDrawer`, `CAMetalDisplayLink`), because an
  `MTKView` blocks main on a busy GPU and a main-thread link missed frames. `BackdropRenderer` is
  `Sendable` behind one `Mutex`; loudness is the atomic `HeardLevel`.
- **Never call `nextDrawable`**: with a `CAMetalDisplayLink` it raises an uncatchable exception.
- **The placeholder never waits on the GPU on main:** a 96 px picture of the field laid on entering a window
  and removed after the first live frame (`keepPlaceholder`; `OpeningPlaceholders`, last six, filled by
  `prepare` at the Now Playing size, so each opening has its frame). Nothing renders in the background,
  where command buffers fail.
- The link pauses dormant, is remade on `didBecomeActiveNotification` only (observing both notifications
  restarted twice). **A dormant field draws the frame it owes** (`owesFrame`, `redrawIfResting`), or a song
  changed in another app showed the old one.
- **Crossfade** 1.2 s in the shader. **Only a change the listener sees fades** (`fades`,
  `FieldBlend.show(fading: false)`, `Library.songChangeSeen`, `ArtworkView.present`, keyed on
  `scenePhase == .active`); the wall-clock fade would otherwise finish unseen.
- **Intensity** (`nowPlayingIntensity`, 0.5): `BackdropTone.nowPlaying(dark:intensity:)`, moving views only.
- **Energy** is the visualizer tap's RMS (`Features.heardLevel`, 120 ms attack, 600 ms release). The tap has
  three counts (`hearLoudness`, `hearBands`, `visualize`); it runs detached and hops to main only for a
  watching visualizer (`visualizersWatching`), so thirty reads a second invalidate nothing. A failed tap
  retries after 2 s.
- **Reduce Motion** draws one still frame.
- **Frame rate** (`BackdropView.rate`): 120 playing, 60 paused, half on Low Power Mode or thermal pressure
  (`sparesFrames`); 30 (15) beneath a sheet over Now Playing (`beneathASheet`); nothing when inactive or out
  of a window. It holds 120 only because the layer is opaque, lyrics and scrubber are layers, and it rests
  while the cover moves.
- **The playing indicator** (`NowPlayingIndicator`): four bars from four tap bands (`HeardBands`,
  `PlayingBars` level per band), **Core Animation layers with a 20 Hz `CADisplayLink`**
  (`PlayingBarsLayers`), existing only while in a window and not beneath Now Playing. Still pattern when
  paused or under Reduce Motion.

### The app background

- **One `AmbientField` renders one `CGImage` that every page shows** (`AppBackdrop`,
  `containerBackground(for: .navigation)`, `AmbientLayerView`), so pushes and pops show the same frame. It
  ticks at 10 fps (5 spared) on one `CADisplayLink`, reuses buffers (`FieldBuffers`), never reads transport,
  and draws synchronously only for the first picture (a resize redraws only past 1.25× stretch,
  `FieldSize.stretches`).
- It is built around the accent (`BackdropTone.ambient`), crossfaded on accent change.
- It freezes under Now Playing, when inactive or background, and under pages with their own backdrop or the
  Search tab (`Navigation.coversAmbient`, `AmbientMotion.frozen`). **A frame the field owes is drawn however it
  rests** (`drawOwedAtRest`, `cameForward`): nothing draws in the background, and a skipped draw once left a
  near-white picture from the other appearance.
- **Settings › Appearance › Background** (`BackgroundView`): `themedBackground` (off), `movingBackground` (on),
  `backgroundStrength` (0.4), `nowPlayingIntensity`, written 400 ms after they stop moving.
- **A new plain list must call `themedRows()`** (clear row background while on) and stack roots and
  destinations use `ThemedPage`. Settings pages use `ThemedList`/`ThemedForm`. The one filled row is
  `Color.themedCard`, never a material (blur over a blurred field shows nothing).
- **Without Metal** (or a failed compile, pipeline or uniform size) it logs at `.error`
  (`org.resonate.ios`, `backdrop`) and draws two radial gradients.

## Lyrics

`LyricsPane(track:compact:)` (`LyricsPane.swift`) is the desktop pane ported (`ui.md`'s lyrics entries,
`mobile.md`'s *Lyrics*): same `TURN`, glides, falloffs, cascade, arrival, breath dots, word sweep and *END OF
LYRICS* mark, arithmetic from `lyric_frame`. `LyricStage` (made once on appear, never as a `@State` initial
value) holds the motion outside observation and turns a moment into a `LyricScene`; only `beat` is observed.

### Drawing

- **Core Animation, never SwiftUI views per frame** (`LyricLayers.swift`, `LyricLayers`, `LyricLayerView` with
  its own `CADisplayLink`): as SwiftUI views (a `TimelineView` rebuilding every row) it cost about 5 ms of an 8 ms frame.
- **No text is set or drawn on the main thread.** Sheets are typeset and glyphs drawn on a serial queue
  (`LyricGlyphs`, `LyricShapes`, last four kept in `LyricShapesKept`), each line once into an alpha glyph
  mask over an ink layer. Reopening typesets nothing.
- A row is masked only while turning or being swept; otherwise it is drawn tinted (`LyricTypeset.tinted`),
  since each mask is an offscreen pass per frame. TextKit objects are used under `LyricTypeset`'s lock.
- The word sweep is two `CAShapeLayer`s over `enumerateEnclosingRects`. Rows far off the pane are hidden,
  farther their glyphs released. Edges fade by a gradient mask, not per-row opacity.
- `LyricLayout` places shapes and hands frames to the stage (`measured`, `measuredSheet`).
- **Cadence** (`LyricCadence`): 120 Hz (min 80) while turning, word-sweeping or hand-held; 20 Hz
  (`lineSyncedTick`) for a line-synced sheet with nothing turning; paused otherwise, woken by `beat`. Frames
  are drawn for the tick's `targetTimestamp` (at most 50 ms ahead), never backward.

### Touch, VoiceOver and the controls tuck

- **Touch stays in SwiftUI** (`DragGesture`, `SpatialTapGesture`, `LyricHits`): a `UIPanGestureRecognizer` on
  the layer view never got the drag inside the full-screen cover. The stage owns the offset (rubber band,
  fling, falloff, *Follow*, `HANDS_OFF`).
- VoiceOver reads one `LyricLineElement` per line, activating seeks, three-finger scroll pages.
- **A hand on the lyrics moves the controls away** (`ControlsTuck`, `ControlsTucked`, one-column Lyrics only;
  never under VoiceOver) until following resumes, *Follow*, a line tap or a mode change.
  `LyricScene.handsOn` drives it.
  - **The pane never resizes for it**: it reaches under the controls by a constant band
    (`ReachingUnderTheControls`) and lyrics aim above (`LyricFoot.aimed`); only the fade mask moves
    (`LyricFoot.fade`). Resizing per frame lost the layout and redirected the glide. `LyricTouchArea` keeps
    gestures above the covered band. Empty states centre above the controls (`ClearOfTheControls`).
- **Sing along** is a glass pill at the pane's top trailing corner (`SingAlongControl`), for the playing,
  unserved song only: reads `Snapshot.singingAlong`, presses `setSingAlong`, says `SingAlongRefusal` and stays
  pressable so a choice can be turned off (`mobile.md`'s *Lyrics*).
- **Hand-written lyrics** (`LyricWriter`, `ToolViews.swift`): *Add lyrics…*, plain or LRC, `keep_lyric_text`
  (which keeps only over a less detailed sheet). A typed sheet refuses swipe-down.

### Clock

- `LyricClock` steers wall time toward the position extrapolated from the 250 ms poll (a change of track,
  pause or >250 ms drift snaps). Never read `Features.tick`.
- The pane's body never reads `PlayClock`: `LyricLayerView` watches `positionMs` itself
  (`withObservationTracking`, only while in a window, awake and paused).
- **`kept_lyric_frame` is answered synchronously on the tick** from the sheet Rust holds (no SQLite), so the
  sweep moves every frame; an unheld sheet is asked on its own serial queue (`LyricFrameSource`), never
  `Work.inOrder`, through a `nonisolated` closure.
- Lines seek only while the pane's song plays. Reduce Motion snaps glide, rise and cascade but keeps the
  brightening. `compact` is the Now Playing form.
- **Legibility** (`LyricLegibility`): Increase Contrast or Reduce Transparency raise unlit and unsung ink; an
  unsynced sheet stands at `ADRIFT` 0.8 over muted ink (0.45 read at 22 %).

## Artwork and details

### Lookup

- **The lookup starts itself and runs only in front** (`Enrichment.swift`, `Enrichment.begin` →
  `start_enrichment`): on open, after scans and landings, when online turns on or the network becomes
  unmetered. Refused while *Fetch automatically* is off (`enrich-automatically`, on), or *Only on Wi-Fi*
  (`enrich-unmetered`, off) on an expensive or constrained path. *Look up on a metered connection*
  (`enrich-on-metered`, off) goes to `configure_enrich_on_metered`, and the boundary's gate decides what a
  lookup may ask. The playing song is sought (`seek_enrichment`).
- **A pass never runs in the background** (its network and decoding beside playback got the app killed):
  `.background` pauses it (`pause_enrichment`, under `BackgroundHold`), coming forward resumes; starts asked
  while away are owed. Start, stop and pause take turns on one lane (`inTurn`). `.inactive` pauses nothing.
  Background cancels an artist page's discography loop.
- Status is polled every 2 s while running and active; a pass ending away is settled on return. Settings'
  *Artwork and details* (online): both toggles, *Look again for missing covers*
  (`ask_again_for_covers`), Stop. Library tools has *Refresh artwork and details* (confirmed). One song:
  `enrich_track`, or *Clear and fetch again* (`refresh_track`). No per-song banner.
- Artwork enrichment with no recognition key decodes no audio; a stalled network turn ends within the pacing
  bound; the progress count includes the item in flight.

### Art loading

- **Pictures refresh by changed-art revision** (`art_changed_since`): only named songs' `ArtStamp`s bump
  (`Features.artGeneration(of:)`), portraits likewise (`portraitGeneration`, `portraitsLacking`,
  `lacksPortrait`). Past 4096 changes or 20,000 stamps they drop and `artEpoch` steps.
- **The cache decodes to the size drawn** (`ArtworkCache.swift`): buckets 96 to 1024 px (600 fits a two-column
  grid at 3x), keyed by picture id and bucket so an album's songs decode once
  (`artwork_picture`, then `picture`). At most 4 lookups and 4 decodes (`DecodeSlots`); service fetches have
  their own 6 slots (`ArtworkCache.fetched`), so a slow server never holds local covers. Decoded
  display-ready, 160 MiB (`DecodedPictures`). **A held picture shows in the frame the view appears**
  (`cachedArtwork`); a bucket only grows and waits 300 ms of steady size.
- **Every ask names its bucket.** The palette uses 192 px and the lock screen 384 px, never 1024 into the
  cache (it evicted rows); bigger lock-screen sizes use `unkept`.
- Circular art shows the artist portrait, falling back to the album's picture. **Clip with `ArtworkClip`,
  never `AnyShape`**, which hides the rounded rect and forces an offscreen mask.

## Downloads

- **`DownloadQueue` runs jobs by the boundary's job number** (`DownloadQueue.swift`): two at once;
  `begin_download`, `find_download` across ready accounts (`Features.downloadAccounts`), keeping a renewed
  TIDAL token even after a failed find, then `Folders.fresh`, journal, `download_offer`, `index_download`.
  With no ready account the row offers *Set up a download source*.
- **Every provider is configured at once** (`ProviderView`, one section per `MusicProvider.every`, each on
  until switched off). Monochrome and hifi-api are always ready (blank server is hosted); Subsonic and
  Jellyfin need server, user, password; TIDAL a client id and refresh token; Apple Music has a page of its
  own. *Stream and download* (`ServiceRolesSection`, `service_backends`, turned-off roles in
  `service-roles-off`) lists the services set up.
- **Two ranked lists** (`ServiceOrders`, `ServiceOrderViews.swift`), kept as `provider-order` and
  `search-order` in `library-features` and given to the boundary before any account: *Order of sources*
  (`ProviderOrderView`, every service with its `ServiceUse`, one not set up opening its sign-in) and *Search
  beyond your library* (`SearchOrderView`, add, remove, move). A row drags, and moves up or down from its menu and its
  VoiceOver actions (`RankMoves`). Nothing kept means the order as built; the arithmetic is the boundary's.
  `ServedBinding` carries the order beside accounts and roles, so a change binds the services again.
- **Apple Music sign-in** (`AppleMusicView`, `AppleMusicSigning`; `mobile.md`): Apple ID and password, then a
  code naming how it was sent, *Text me a code*, and a wrong code leaving the step standing. Each ask
  is numbered, so a cancelled or replaced attempt's answer is dropped; leaving the page cancels. The password
  field empties as it is sent and the Apple ID as the step moves; neither is kept or logged. **The session
  lives in the boundary's folder, never in the keychain item**: `appleMusicSignedIn` is read from
  `apple_music_signed_in` and `ProviderAccounts.toKeep` leaves it out, so a phone restored without the folder
  reads signed out.
- **TIDAL sign-in** shows code and link while `finish_tidal_authorization` waits;
  `cancel_tidal_authorization` frees it and `tidalRequest` drops late answers (`mobile.md`'s *TIDAL
  sign-in*).
- **Accounts are one keychain item** `download-accounts` (JSON); off providers are `download-providers-off`.
- **Network:** `NWPathMonitor` → `ConnectionMeters.of` (unsatisfied is `Unknown`) → `report_connection`.
  *Download on a metered connection* (`download-on-metered`, on, `MeteredDownloads`, reads older
  `stall-downloads-on-metered` inverted) is `configure_download_on_metered`;
  `downloads_wait_on_the_meter()` shows *Waiting*.
- Progress is polled every 250 ms (`download_progress`); jobs are assigned only when changed. Cancel deletes
  only the document it made; errors show on the row, never the banner.
- **Resumption lives in Rust** (`download-partials/`, out of backups, `mobile.md`/`android.md`): any break
  deletes the document and journal entry; a retry finds the kept bytes and asks with `Range`. Swift keeps no
  partial. A provider that cannot range (TIDAL DASH) restarts.
- **Wants run on their own while active** (`askForWants`, `next_wanted_due`, 30 s to 30 min, then
  `poll_wanted_due`): online, unmetered and unconstrained, not Low Power Mode, ready account, a service on for
  downloads, remembered writable folder (`mayAskForWants`), never raising a sheet; a song is not re-asked for
  30 min; the loop ends when conditions fail and restarts on changes. Switch
  `download-wants-automatically` (on). *Download all missing* enqueues every want.
- **Online rows download on a tap** (`OnlineSongRow`), with no trailing glyph (a column of controls); the
  caption shows `DownloadStanding`; cancel is in the context menu and VoiceOver, never a tap. A held result
  plays the local song (`match_local_song`). *Save for later* is swipe and menu.
- **Journal:** `unfinished-download` lists URIs being written; on start each is deleted unless indexed, and
  nothing is deleted if the catalog cannot be read. An old single string reads as a list. A song is held from
  the moment asked (`beginning`), so a double tap makes one job.
- **Destination:** `download-folder`; the sheet appears only when none is usable.
- **Background:** `BackgroundHold` (also sync's) begins a plain task and submits a
  `BGContinuedProcessingTaskRequest` (`org.resonate.ios.downloads|transfers.<uuid>`, in
  `BGTaskSchedulerPermittedIdentifiers`, registered on main in `ResonateApp.init`, `.fail`). Expiry handlers
  are `nonisolated`, cancel running jobs and pause waiting ones until active again.

## Services played in place

- **The Server page (`Destination.server`, under *Online & services*) browses every service that plays in
  place** (`mobile.md`'s *Services played in place*; `ServerViews.swift`, `ResonateLogic/Served.swift`). It is
  no tab; the row shows only while `Features.serving`, and it leaves the stack when the last service goes
  (`leaveServer`).
- **`Features.servedAccounts` is `ProviderAccounts.served(online:hosted:)`**: ready accounts, none while
  offline, hosted services left out while declined. Changes call `serve_from` (`servedChanged`) and step
  `servedGeneration`. **Every read rebinds first** (`serverAnswer`, idempotent), so a browse never races a
  change.
- The root chooses a service (`ServedChoice`) when more than one serves, shows `served_first_page` and searches
  on submit (`served_search`). `Destination.served(ServedPlace)` is artist or album (`ServedHeader`). Rows
  play, queue and expand (`served_song_uris`, `load_served`, `playServed`); a service that may not stream shows
  songs that are no buttons.
- **A served row has id 0** (`Track.isServed`, uri `<scheme>:track/<id>` with `PlayedInPlace.schemes`), so
  anything keyed by id uses `Track.pictureKey` (the uri): art (`ArtworkSubject.served`, `served_cover`,
  `ServedCoverView`), palette memory, lock screen. It has no heart, lyrics, details, analysis, share, tags,
  playlist or album links, and removing it offers no Undo. Its listens are counted by the boundary; its star
  is the service's (`ServedStar`, `keepsFavourites`, `favour_served_song`).
- **Radio** (`RadioView`, `Destination.radio`, from the Server page and Settings, only while a service has
  one): `served_radio`'s live channels, stations and shows as shelves, and `StationView` for a station
  (`ServedPlace` of kind station): cover, tagline, *Play*, its songs. Loading, empty and not reached are
  apart (`ReadFrom`). A station plays through `play_station`, so the boundary keeps it going.
- ***Start a station*** (`StartStationButton`, `start_station_from`) is in the menu of a served song, artist
  and queue row and in Now Playing's *More*, where `starts_a_station` says the service can.
- **A party's streamed row is id 0 with a `party:<row>.<extension>` uri** (`Track.isStreamed`,
  `isUncatalogued`): art via `streamed_cover`, lyrics keyed by `Track.lyricsKey` (`StreamedKey`).

## Listen

- **Listen names the song playing around the phone** (`Listening.swift`, `ListenViews.swift`, `ui.md`'s sheet;
  `Navigation.listening`, Library tools), recording at once; closing or backgrounding drops it. `ListenStage`,
  `ListenNext.after` retries a miss or silence up to `triesOnAMiss` (3); *Keep listening* every
  `followedEverySeconds` (20), ending where a clip cannot be asked. A new run awaits the old; recognise is
  raced against cancel (`OnlyOnce`). It pauses playback (the mic would hear it). A found card offers *Find
  it*, *Open*, *Listen again*; last eight as *Heard earlier*.
- **`Microphone.record`** asks permission, moves the session to `.playAndRecord`/`.measurement` with A2DP
  (`beginListening`; a refused activation restores `.playback`; interruption ends it as
  `MicrophoneFailure.interrupted`), taps `AVAudioEngine` into `ClipSink` (tap block `nonisolated`, engine on
  `Work.inSession`), 12 s plus grace, then `recognise_heard`. Route changes are not reported meanwhile.
  `endListening` restores and, with nothing playing, deactivates.
- **AudD token** is keychain `audd-token`, typed in the sheet; blank asks only Shazam (`online.md`).

## The welcome tour

- **A new listener is welcomed once** (`WelcomeTour.swift`), a full-screen cover of seven steps (*Welcome*,
  *Look*, *Library*, *Accounts*, *Your main service*, *How it works*, summary) with *Skip setup*, *Back*/*Next*, each scrolling for
  large text, header focused for VoiceOver, slides mirrored in RTL and cross-fading under Reduce Motion. Order
  is `WelcomePlace`.
- **Nothing is set up twice:** steps write the same settings (`AccentSwatch`, `Library.chose` as the one folder
  grant, `OnlineSwitch`, account pages in a sheet `AccountSheet`, `WelcomeAccount.setUp`).
- **The main service** (`WelcomeMainService`, `MainService.offered`) leads the search order through
  `search_order_led_by`. One chosen before its sign-in is kept as `main-service-awaited` and leads once it is
  linked (`ServiceOrders.lead`); an order set by hand forgets it, and *None of these* puts the order back.
- **`Welcome.owed`** is asked once in `ResonateApp.init` (a lab launch owes none), kept as `welcome` in
  `library-features` (`WelcomeStore`). With no marker `InstallTraces` decides: a stored setting, catalog,
  bookmarks or keychain account means an existing install (`seen`), else `owed` at once. An unreadable
  keychain decides nothing. `owed` stays until *Skip* or *Start*; an unknown value reads `seen`. A link opened
  closes it unrecorded. Erase empties the suite. Reopen from Settings › App.

## Settings

- **Settings is a stack of pages, one row each** (`SettingsView`, `SettingsViews.swift`), Android's groups
  (`android.md`). The page leads with the output (`SoundingThrough`) opening *Audio output*; then *Sound*,
  *Library*, *Online & services*, *Devices*, *Appearance*, *App* (version, *Erase all data* last).
- Rows are `ToolRow`s opening a `Destination`, each reading its status in its own view (`SettingsStatusRow`),
  so a tick or poll rebuilds one row.
- **Every settings page and tool is unboxed** (`ThemedForm`, `ThemedList`, `UnboxedPage`): no cards or
  separators, headings (`headerProminence(.increased)`), a field carries its own ground (`WrittenField`).
- **Rows are data** (`ResonateLogic/SettingsCatalog.swift`: `SettingsPlace`, `SettingsGroup`,
  `SettingsSearch`, `inner` words): search matches word starts, folded, in titles, summaries and inner
  phrases (*AutoEq*, *room*, *ABX*, *microphone* open directly); rows that would show nothing are hidden.
- **Every settings page is a `Destination`** (`Destinations.swift` beside `Root` and `KeptNavigation`), sync
  options and driven devices included, so scenes keep them. **Old kept stacks still open**: cases keep their
  names and new pages are new cases (`DestinationsTests`). Download pages stay view links with `ThemedPage`
  (their parents push by view links, where a value link would go nowhere).
- **The catalog is offered on the network** from *Audio output* (`Library.shareCatalog`,
  `share-catalog-on-network`, off; `nameCatalog`, `offer-name`; `upnp.md`'s *On the phones*). It stays offered
  on free signing although discovery needs the multicast entitlement, so only someone given the address finds
  it; the footer says so. `NSLocalNetworkUsageDescription` names sync, renderers and the catalog.

## The equaliser

- **One column from switch to corrections** (`EqualiserView.swift`, Android's design, `eq.md`'s *The phones*):
  switch and *Only for <output>*, graph, band chips and *Add band*, selected band card, *Preamp*, *Presets*,
  *Corrections*; *Reset curve* (confirmed) in the menu. No modes.
- **A drag wakes only the graph and band card** (`EqualiserEditor` derives `bandCount`, `selected`,
  `preampDb`, `hasBands`, `presetName`; sections take the editor, never a closure from the page body).
- **Every edit switches the equaliser on and clears the name** (`edited`); presets and corrections name and
  switch on; only the switch turns off. An empty curve shows ten octave handles (`ten_band_curve`), so bands
  are made by the first band edit (not by preamp).
- **Graph** (`EqualiserGraph.swift`, `EqualiserShown`): 20 Hz to 20 kHz log, ±15 dB widened in 5 dB steps to ±30
  and frozen while held; response from `response_curve` via `EqualiserResponse` (latest wins, 30 ms apart).
- **Handles** (`EqualiserHandleView`): 28 pt drawn, 44 pt hit; press selects with haptic; past 4 pt
  (`EqualiserDrag`) moves frequency and gain, held to `equaliser_limits()`. No tap-to-add or pinch. Told at
  most every 50 ms (`TellingPace`). **A system-cancelled drag never reaches `onEnded`**, so a `@GestureState`
  drops the draft. VoiceOver adjusts (`BandNudge`) and offers Android's named actions.
- **A gesture moves a draft** (`EqualiserDraft`), released with the commit, given up when the committed curve
  arrives or a second after release; only the release reaches the engine and store.
- Chips (`BandChips`, `fadedTowardTheEnd`); *Add band* puts a peaking band in the widest octave gap
  (`BandPlacement`, 1 kHz on empty), off at `bands_at_most`; selection is `BandSelection`.
- **Band card** (`BandCard`, identified by band so a half-typed value never carries over): type menu, *Remove*,
  Gain (off where unused), Frequency, Width as `MeasuredSlider`s over `BandAxis`; tapping a value asks an
  exact one (accepts `k`, decimal comma, U+2212).
- **Preamp** slider *Level* with *Fit*: `fitted_preamp` then `fitted_preamp_to_the_queue`, committed only if
  the curve is unchanged.
- Presets are `equaliser_presets` chips (`EqualiserPreset.mark`).
- **Corrections are rows opening pages** (`CorrectionsSection`): *Headphone correction*
  (`HeadphoneCorrectionView`), *Measure with a microphone* (`MicrophoneMeasurementView`), *Room correction*
  (`RoomCorrectionView`), *Listening test* (`ListeningTestView`), *Curves for other outputs*
  (`OtherOutputsView`), each a `Destination`. **Each importer sits on its own button; two on one view lose
  one.**
- *Headphone correction* searches AutoEq (350 ms, `correctionRequest`), 20 hits (`HeadphoneMatches`), confirms
  over existing bands; *Import a profile* (EqualizerAPO or GraphicEQ, 64 KiB).
- **Curve stored as text** (`equaliser_text`, `equaliser-curve`).
- **A curve may be kept for one output** (`OutputRoute`, port `uid`; `bindEqualiser`,
  `equaliser-curve-for`, `equaliser-curve-name-for`, `equaliser-route-names`). While bound, edits write to it.
  Route changes (`outputRouteChanged`, `worn_output_setup`, `followRoute`) apply the chosen setup;
  unbinding falls back to the shared curve. The switch is one for all outputs.
- **Setups of the output** (`OutputSetupsSection`, `mobile.md`'s *Setups of an output*): *Standard* and named;
  while one is chosen, changes are kept in it (`standard_beside_a_setup`, `roomKeptInSetup`). Also
  *Channels* (`channel-fold`, `mobile.md`'s *Playback behaviour*), *Balance* (`previewBalance`/`commitBalance`,
  `BalanceHold` keeps a dragged value under its own setup), *Swap left and right*, *Invert polarity*.
- **Microphone measurement** page (`MeasuredCorrection.swift`, `eq.md`'s *A measurement of your own*): target
  (`measurementOffers`), measurement file (`fitMeasurement`), *Measure*, calibration file; adopted like an
  import (`Features.adopt`). Logic in `ResonateLogic` (`MeasurementAim`, `MeasurementView`, `Measurement`).
  The sweep (`Sweeping.swift`, `Microphone.sweep`) taps and plays through one `AVAudioEngine` at the input's
  rate (`measurement_sweep`, `fit_recorded_sweep`), so it never passes RemoteIO. Built, not run on this host
  (`BLOCKED.md`).
- **Room correction** (`RoomCorrection.swift`, `eq.md`'s *Room correction*): an audio or SOFA file is streamed
  in `roomCorrectionChunkBytes()` chunks (`beginRoomCorrection`, `stageRoomCorrection`,
  `finishRoomCorrection`, `abandonRoomCorrection`); a left/right pair (`RoomPair.name`,
  `keep_binaural_room_correction`, 64 MiB). One response for every output. Speaker angle, elevation and head
  yaw (`speakerLimits`, `speaker-angle`, `speaker-elevation`, `head-yaw`) sent before the response is read.
  Never run on a device.
- **Listening test** (`ListeningTest.swift`, `eq.md`'s *The phones*): ABX of *Equaliser*, *Restoration*,
  *Resampler*, *Dither* (`ListeningTesting`, `settingTestByDefault`, `beginSettingTest`), ended when its page
  is left.

## Siri

- **Siri reaches the library through App Intents** (`Siri.swift`). Six are `AudioPlaybackIntent`s (background,
  locked phone): *Play* (resume or shuffle), *Play from Your Library* (playlist, else artist/album, else
  songs), *Add to Queue*, *Play Next* (`Wanted.matching`, `MusicAsked.queue`), *Shuffle*, *Play Favourites*.
  *What's Playing* and *Search Your Library* only answer. Wording is `SiriFound`/`SiriAnswer`.
- `ResonateShortcuts` phrases hold no parameter (music is asked for). Pause and skip reach remote commands.
- **Every intent is also a `ToolIntent`** via `@available(iOS 27.3, *)` extensions by hand (the macro is
  27.3-only). Titles, descriptions and parameter `description`s are written for a model that never saw the
  app and stay English literals. Entities and skills are not taken (`intents.py` refuses them;
  `docs/BLOCKED.md`).
- **An intent opens the player itself:** a background launch has no scene, so `ResonateApp.init` registers the
  `Library` with `AppDependencyManager`; each intent calls `start()` and `openAgain()` before `player()` and
  plays through the same `Library` calls.

## The logic module and its host tests

- **`ios/Sources/ResonateLogic` holds logic needing no SwiftUI, UIKit or Apple framework**, so it builds and
  runs on Linux: `python3 ios/test-logic.py` builds the host `resonate-mobile` and runs `swift test` with
  `RESONATE_HOST_TESTS` (which drops the app target from `Package.swift`). `ios/Generated` must exist.
  Tests are Swift Testing in `ios/Tests/ResonateLogicTests`.
- **Move a decision worth proving here**, never anything calling `AVAudioSession`, `BGTaskScheduler`,
  `SecItem*` or a view. Seams: `SecretItems` under `Keychain`, `Secrets` under `AccountStore`, suite names
  passed to `PlaybackPreferencesStore`, `AccountStore`, `DownloadJournal`, and `HoldMachine`/`HoldEffect`,
  `LandingJournal`. A test refuses a suite name that `Erasure.suites` lacks.
- An exported name can meet a C one (`clock`), so write `ResonateLogic.clock` for a function value.
- **A file naming `CGFloat`, `CGSize`, `CGPoint` or `CGRect` must import CoreGraphics**
  (`#if canImport`) beside Foundation, or a release `xtool dev build` segfaults in `swift-frontend`; host
  tests do not show it.

## Checks

- `python3 ios/build-native.py`, then `cd ios && xtool dev build && python3 app-intents.py --ipa` must produce
  `ios/xtool/Resonate.ipa` with no Swift warning (Swift 6 mode, so a data race is an error).
- `python3 ios/check-build.py [-c debug|release] [--xtool PATH]` removes `ios/.build`, builds and fails on any
  `warning:` line (`ios/building.py`).
- With a device, `xtool install xtool/Resonate.app` (`run-ios` skill).

## A sheet holding edits is not swiped away

- The tag editor, *Add songs* and the saved-search sheet apply only on confirm, so
  `keepingEditsUnlessDiscarded(_:asking:discard:)` (`ToolViews.swift`) disables swipe-down while edited and
  Close asks *Discard your changes?*.
- **A sheet or alert the root raises is raised again inside Now Playing**, since the root cannot present over
  the full-screen cover: modifiers on the root with `insidePlayer: false` and on `NowPlayingView` with `true`
  (`SleepTimerPresentation`, `PairingOffer`, `SharingSheet`, `ZonesPresentation`,
  `DeleteSongsConfirmation`). Each reads `navigation.nowPlaying` in its own binding, never the root body,
  which re-evaluated the whole `TabView` in every zoom.

## Removing a queue row can be undone

- `Library.removeFromQueue` remembers the last removal (`RemovedQueueRow`) and offers *Undo*
  (`StatusMessage.Offer.restoreQueueRow`): `insert_in_queue(ids, at)`, past the end appended, leaving the
  playing row untouched.
- *Forget* a per-output curve is undoable likewise (`ForgottenEqualiser`, `.restoreEqualiser`).
- **A *Mixed* tag field is cleared by its own button**, since blank means unchanged (`TagDiff.changed(…,
  emptied:)`).

## Orientation and iPad

- **Layout is decided in `ResonateLogic/Layouts.swift` from plain values** (`ScreenShape`: size classes, space,
  accessibility text; app-side `Layouts.swift` reads it). **Nothing reads `UIDevice` or orientation**, so
  Split View, Slide Over, Stage Manager and a sideways Pro Max follow the same rules.
- **Now Playing** (`PlayerArrangement.of`) is two columns when height is compact and text not large, or both
  classes regular and wider than tall; it scrolls at accessibility sizes. Columns: cover left, controls right;
  in Lyrics and Up next header, scrubber and transport left, pane right. The one `MovingCover` follows the
  slot.
- **Library** (`LibraryArrangement.of`) is a `NavigationSplitView` at regular width without large text:
  sidebar of shelves (`LibrarySidebar`, `choose` empties the path), detail the same stack and paths, no shelf
  names. Home, Settings, Search stay stacks.
- **Every new sheet takes `sheetSized(_:)`** (`SheetSizing`): short `.form`, long `.page`, all `.page` at
  accessibility sizes.
- **iPhone Duo:** closed it is an iPhone, open both classes are regular; the inner screen ignores declared
  orientations. **The fold is read, never the hinge**: `Fold.within` takes the first `.division`
  `ReservedRegion` (iOS 27.1, active half open) into `ScreenShape.fold`; `PlayerSeam.of` makes a seam unless a
  side would be under `narrowestSide` (240). Book: columns either side of the fold. Table: cover or pane
  above, controls below. Lists, sheets and bars keep clear themselves.
- **Not seen on a device** (`BLOCKED.md`).

## Together

- `Together.swift`, `TogetherViews.swift` (shared playlists, parties), `WrappedViews.swift`; testable parts in
  `ResonateLogic` (`shared-playlists.md`, `party.md`).
- A shared list sheet reads each second only out of the background (`sharedWatch`), the party page only while
  active.
- `OpenedLink` routes `resonate://shared/`, `resonate://party/` and page forms to `accept_invitation` before
  anything queues them as songs. No associated domains on free signing, so https links reach the app by the web
  page's button. A link at launch waits for the first `sync_start`.
- QR is CoreImage's (no camera); the name is `shared-name`. A guest's streamed copy says whose it is
  (`inStepStreamed`, `inStepStreamedFromAGuest`).
- Wrapped's card renders at 3× only when shared (`WrappedCardShare`). December recalls the year once
  (`WrappedReminding`, `year_to_remind_of`, `wrapped-reminded`, `WrappedReminder`) as a banner with *Open
  Wrapped*, only when the app is in front and nothing is presented.
- While sync is off `shared_playlists` answers nothing, so a followed list shows edit controls and an edit
  answers `PlaylistFollowed`.

## Accessibility

- **Accents reach their bar:** `AccentMath.worn(_:dark:increased:)` reaches 4.5:1 (7:1 Increase Contrast).
  `AccentMath.Statement` is the only red, orange and green drawn as text; never `.tertiary` for meaning.
- **Helpers in `Appearance.swift`:** `titleLines()` (lifts the one-line limit at accessibility sizes),
  `buttonShape()`, `announced(_:)`, `HeadedSection`. Fixed frames holding text are `@ScaledMetric`.
- **Colour is never alone:** `ModeMark` dot and online ring under Differentiate Without Colour; tracks fill
  with `NowPlayingInk` and stroke `trackOutline` under Increase Contrast, 44 pt hit.
- **Lyric elements are built on demand** for any assistive technology.
- **Held by `ios/test_accessibility.py`** (`ios/accessibility.py` scans `Sources/Resonate` for unlabelled
  symbols, gestures without action, ungated animation, bare `ProgressView`, fixed `.system(size:)` against
  `accessibility-baseline.json`; `python3 ios/accessibility.py` rewrites it) and `ColourTests`. A stale
  `ios/Generated` fails the build before any edit: rerun `build-native.py`. The app turns every way
  (WCAG 1.3.4).
