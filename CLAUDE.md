# CLAUDE.md

Rules live in `.claude/rules/` and load where their `paths:` match:

| File | Scope | Covers |
|---|---|---|
| `rust-style.md` | always | formatting, imports, the no-comment rule, collections, sync primitives, text read from files, a lint that fires only on some machines, names built around a file's, a file another run may sweep, the check that rules name code that exists |
| `errors.md` | always | the `thiserror` architecture and its structural enforcement |
| `language.md` | always | the word catalogs (`resonate-words`, the `.ftl` areas and the build step), what is not translated, choosing the language and the region, adding one, the prose check |
| `build.md` | `.github`, `.cargo`, `fuzz`, `dsp-lab`, the UI lab's manifest, the root manifest, benches, `crates/xtask`, the phones' build scripts, `.claude/settings.json` | the check runner (`cargo xtask`), the build folders' sweep, CI, `release.yml` (tag-driven RPM, DEB, Arch and signed APK assets and their secrets), the profiles and `target-cpu`, the fuzz targets, the DSP lab (every stage and whole chains measured, the resampler against SoXR and rubato, the baseline), the UI lab's place in the workspace and its CI lines |
| `android.md` | Android Gradle project, the mobile boundary and binding tool | Compose, native build, documents, service lifecycle, emulator checks, and the boundary behaviour both phones share |
| `mobile.md` | resonate-mobile, resonate-bindgen, both `build-native.py` | the unsafe exception, one surface on every target, granted-document schemes, the output per target, the phones' zones |
| `ios.md` | `ios/**`, the RemoteIO output, resonate-apple's unit | the xtool toolchain, the native library and bindings, the App Intents metadata, hardening, the shape of the SwiftUI app, Siri |
| `dependencies.md` | `**/Cargo.toml`, resonate-linux | version pinning, crate layering, the `unsafe` exceptions and `resonate-linux`'s lease and heap threshold, feature flags that are not optional |
| `binary.md` | the binary, its grammar (`resonate-cli`), the settings pane | the CLI grammar, file arguments and URIs, the MIME list, signals, the terminal, the settings decisions, the settings file |
| `realtime.md` | engine, pipewire, the Oboe and AudioUnit callbacks, the Core Audio fill, dsp, `listen::recording`, `core::rt` | the audio-callback contract |
| `audio.md` | engine, codec, dsp, pipewire | decode, the prescan guards, transport, queue, zones, sleep, resumption, what is published, DSP, sink |
| `mpris.md` | resonate-mpris, the binary's `mpris.rs`, `starting.rs` | the bus, the track list, covers, the name and each zone's, notifications, the idle inhibit, `Running` and its wires (the bus, a Windows pipe, a Mac's socket) |
| `library.md` | library, mpris, the playlist panes, the binary's `playlists.rs` | schema, scan, enrichment, tag writing, deleting, organise, search, playlists, undo, sheets, statistics, suggestions, share |
| `lyrics.md` | resonate-lyrics, the lyrics model and pane, core's `lrc.rs`, `sylt.rs`, `lrclib.rs`, `sung.rs`, the phones' `lyrics.rs`, the binary's `tagging.rs`, `saving_lyrics.rs` | the vocabulary, the clock lines are lit by, the provider seam, writing a fetched sheet beside the track, the LRC reader |
| `eq.md` | resonate-eq, `core::eq`, the DSP stage and convolver, `impulse.rs`, `sofa.rs`, `autoeq.rs`, the equaliser panes, the phones' `equaliser.rs`, `measurement.rs`, `room.rs` and graph | the vocabulary, the biquads, the per-sink binding, the formats, a measurement of your own fitted to a target, AutoEq, the phones' curve, measurement fit and room correction |
| `ui.md` | resonate-ui | chrome, input, drawing, the palettes, what a screen reader hears, panes |
| `motion.md` | resonate-ui | the motion vocabulary, what arrives and flips, the song handover, the scrollbar fade |
| `lab.md` | resonate-lab, resonate-ui-lab and its skill, the window's `staged.rs`, `driven.rs`, `on_stage.rs` and `settling.rs`, the phones' `lab.rs` and `scenes.rs`, the library's `scan.rs`, Android's lab fixtures | the UI lab's scenes: the eight named states, songs synthesised with their tags, art and lyrics, the backend with no graph, a scene staged in the window and on the phones, a catalog read from no disk, the JSON Android's JVM tests read, `ui-lab` (a scene in the window with live switches, the last one reopened, `shoot` in a hosted KWin, the reference shots `check` compares and `record` takes) |
| `vault.md` | resonate-vault, `Library::import`, `vaulted.rs`, `supply.rs`, the Vault group | the forms, the keys, validation, what the catalog holds |
| `online.md` | resonate-online, the binary's `online.rs` | the paced client, the identity, what each service is asked and how its answer is read |
| `providers.md` | resonate-providers, resonate-fetch, providers/*, resonate-torbox, resonate-signin, the binary's `providers.rs`, `served.rs`, `supply.rs`, `arriving.rs`, `filed.rs`, `keeps.rs`, `signing_in.rs` | the seam, the registry, the last resort, a pressed song heard from its own download, the inbox, Jellyfin and Emby (played in place), Subsonic (fetched and played in place, with covers, live in the window), TIDAL, hifi-api, Monochrome, stream and download backends as roles chosen per service (`Role`, `Roles`, the `backends` key, YouTube Music streamed through yt-dlp beside *Keep*), a Spotify account browsed and played away through Soloist (`resonate-spotify`), a YouTube Music account and its sign-in window (`resonate-signin`, `signing_in.rs`), a keep's queue, a media server on the network (`resonate-dlna`), what a delivery is and where it lands, the TorBox download client |
| `analysis.md` | resonate-analysis, `studies.rs`, `fingerprint.rs`, the analysis pane, `acoustid.rs`, `analyse.rs` | the one decode pass, the fake-lossless heuristic, the print, the studies and recognition |
| `musicbrainz.md` | resonate-musicbrainz, the binary's `musicbrainz.rs` and `online.rs`, the phones' `enrichment.rs` and `sync/consulted.rs` | the order a lookup is answered in (kept, mirror, a device, the network), the vocabulary on the wire, kept answers, the compressed and indexed mirror of the export and its search scores, fetching the export, devices consulting each other |
| `mcp.md` | resonate-mcp, the binary's `mcp.rs` | the transport, refusals against failures, the tools, the resources and their seam |
| `sync.md` | resonate-sync, resonate-driven, the binary's `sync.rs`, `synced.rs`, the sync panes | the pairing key and what it derives, the wire, the ledger, the seam, peers and transfers, devices meeting on one network, one device driving another's zones |
| `server.md` | resonate-server, `packaging/server/**` | what the server keeps, sessions, presence, punching, limits, deployment |
| `upnp.md` | resonate-upnp, the binary's `rendering.rs`, `zoning.rs`, `offering.rs`, the output settings pane, the phones' `rendering.rs`, `offering.rs` and `output/mod.rs` | the catalog offered on the network as a MediaServer (the `Catalog` seam, Browse, the files served, SSDP), by the desktop and by a phone, network renderers: a renderer as a sink beside PipeWire's, Oboe's and RemoteIO's, the `Neighbours` seam, a resting network and its switch, SSDP, the description, SOAP, the paced live stream, seek, pause and volume past its buffer, the renderer's clock, multicast on the phones, media servers on the network browsed (the search, paged Browse, the DIDL-Lite reader, a song fetched by range) |
| `cast.md` | resonate-cast, the binary's `rendering.rs` | Google Cast receivers: one more sink kind beside UPnP's, the mDNS browse, TLS and the hand-written `CastMessage` and JSON, the Default Media Receiver's launch and load, the receiver's clock, the volume |
| `discord.md` | resonate-discord, `core::presence`, the binary's `discord.rs`, the Desktop groups | the gate, the seam, the frame, what an activity says and how often |
| `shared-playlists.md` | `shared/**`, the binary's `together.rs`, the sharing sheet, the phones' `shared.rs` | playlists shared with other people: keys and links, the op log, the catalog seam, your own devices, removing someone |
| `party.md` | `party/**`, the binary's `party.rs`, `seat.rs`, the party pane, the phones' `together.rs` | listening parties: the room, the clock and what it was measured at, following a host, the ring nudge, a guest's own queue |
| `release.md` | `.github/workflows/release.yml`, `packaging/**`, the root manifest, `docs/ROADMAP.md` | versions and their spelling per ecosystem, branches, tags, the release assets, the signing secrets |
| `packaging.md` | `packaging/**` | the Arch, Fedora, DEB and Flatpak payloads, the x86-64-v3 release baseline and the pre-release spellings |
| `windows.md` | resonate-wasapi, resonate-win32, the Windows capture of resonate-listen, core's `os_bytes`, `file_facts`, `positioned`, `windows_uri`, `volume_mounts`, the library's `reach.rs`, the binary's `interrupts.rs`, `packaging/windows/**` | the WASAPI backend (shared and exclusive as two sinks), the Win32 exception, loopback and microphone capture, the filesystem and path seams under the shared crates, interrupts and keys, the window's named pipe, what is not on Windows yet |
| `macos.md` | resonate-apple, resonate-coreaudio, the macOS capture of resonate-listen, the mpris crate's `socket.rs` and `nowplaying.rs`, the binary's `awake.rs`, `trashing.rs`, the window's keys, menu and chrome, `packaging/macos/**` | how a Mac is checked with none here, the Apple exception, where each part is written, Now Playing and media keys, what is not on macOS yet, the disk image |

## Project

Resonate: a music player for audio enthusiasts, Linux first, with Windows and macOS ports; high-fidelity, high-performance
playback is the guiding constraint.

- A **native PipeWire client** (not PulseAudio/ALSA compatibility) that reads the sink's advertised
  rates and **resamples itself at high quality**, so lossless sources stay bit-accurate where the
  hardware allows.
- A **GPUI** front end, native on Wayland.
- A **Windows** build of the same window and engine, playing through WASAPI (`windows.md`).
- A **macOS** build of the same window and engine for Apple Silicon (no Intel Mac), playing through Core Audio,
  cross-checked and built in CI and run on one Mac (`macos.md`).
- An **Android 14+ Jetpack Compose** front end (Material 3), with the same Rust playback engine,
  opened and run from the `android/` project in Android Studio.
- An **iOS 26+ SwiftUI** front end on the same engine and boundary, built, signed and installed from
  Linux with xtool from the `ios/` package.

`docs/ROADMAP.md` is the roadmap, **open work only** (defects, gaps, what is not built): it points
to `BUGS.md`, `FEATURES.md`, `PERFORMANCE.md` and `TESTING.md` beside it, each of `## Category`
headings of `- [S · 0.2.0] Item` bullets, most to least important, and to `BLOCKED.md`, which alone
holds the entries that wait on something outside this tree, by kind and category. The bracket prefix
is the complexity (`S`, `M`, `L`), the release the entry is targeted at (patch releases take fixes,
minor and major releases take features; blocked and `Later:` entries carry none) and, in
`BLOCKED.md`, `· blocked: <blocker>`. `Next` (work chosen for the coming release) is first, in
`ROADMAP.md`; categories no listener waits on are headed `Later:` below the rest. Drop an item as it
lands, add what the work uncovers; what a landed item became goes into `.claude/rules/`.

`AGENTS.md` is this guidance for agents that do not load `.claude/rules/`. It points here rather
than restating the design, so it changes only, in the same commit, when a rules file or check is
added or a standing rule of how work is done moves.

## Commits

- **Commit messages are Conventional Commits**: `type(scope): imperative line` in lower case, the
  type one of `feat`, `fix`, `perf`, `refactor`, `test`, `docs`, `build`, `ci`, `chore` and
  `revert`, the scope optional and naming the area (`fix(ios): keep the queue over a relaunch`,
  `feat: hand a listening party to someone else`, `chore: release 0.10.0`), saying what changed
  for the listener or the code, with a body where the why is not obvious.

## Architecture

Forty-nine crates. `resonate-core` is the only universal dependency, beside `resonate-words`, the
leaf every crate that says words reaches; `resonate-codec`, `resonate-dsp` and `resonate-pipewire`
never depend on each other; `resonate-engine` joins them.

```
resonate            bin: CLI, tracing, wiring
  ├── resonate-ui         GPUI views, Wayland          [`ui` feature]
  ├── resonate-cli        the CLI grammar and its words, and the desktop entry's and metainfo's
  ├── resonate-mcp        catalog and player over MCP  [`mcp`]
  ├── resonate-mpris      session bus: MPRIS, notifications, idle inhibit, playlists
  ├── resonate-discord    what is playing, told to Discord  [`discord`]
  ├── resonate-sync       devices kept in step: sealed records, QUIC peers, LAN beacons and Bonjour, one device driving another's zones  [`sync`]
  ├── resonate-driven     a device's zones as the sync crate's `Controlled`, over the engine, for the binary and the phones  [`sync`]
  ├── resonate-engine     transport, ring, pipeline policy  (also on analysis)
  │     ├── resonate-codec    decode to PCM  (symphonia)
  │     ├── resonate-dsp      resample, gain, dither
  │     ├── resonate-audio    backend contracts, sink vocabulary and streams
  │     ├── resonate-pipewire Linux sink enumeration, negotiation, stream
  │     ├── resonate-wasapi   Windows endpoints, shared and exclusive streams
  │     └── resonate-coreaudio macOS devices, shared and hog-mode streams; the AudioUnit fill iOS shares
  ├── resonate-upnp       UPnP AV renderers on the network as sinks beside PipeWire's; media servers found and browsed
  ├── resonate-cast       Google Cast receivers as sinks beside them, over UPnP's paced stream
  ├── resonate-online     MusicBrainz, covers, portraits, lyrics, AutoEq  [`online`]
  ├── resonate-musicbrainz  MusicBrainz kept here: the export compressed and indexed, kept answers, layered before `Online`  [`online`]
  ├── resonate-library    scan, tags, persistence  (also on codec, dsp, vault, analysis, providers)
  ├── resonate-lyrics     lyric vocabulary and the provider seam
  ├── resonate-vault      the managed archive: FLAC, WAVE+zstd, JXL covers
  ├── resonate-analysis   one whole decode: waveform, spectrum, verdict, loudness, Chromaprint
  ├── resonate-listen     capture the desktop or a microphone, and the recogniser seam
  ├── resonate-eq         profile formats, profile store, AutoEq catalogue and its seam
  ├── resonate-lab        the UI lab's scenes: made-up songs synthesised, a queue, lyrics, a party, the backend with no graph  [dev, `lab`]
  ├── resonate-providers  the provider seam: an identity in, media out  (filled by providers/*)
  ├── resonate-fetch      what network providers share: agents, trust, Retry-After, resuming
  ├── providers/dlna      resonate-dlna, a DLNA or UPnP media server on the network played in place  [`online`]
  ├── providers/inbox     resonate-inbox, a folder of the listener's
  ├── providers/monochrome resonate-monochrome  [`online`]
  ├── providers/jellyfin  resonate-jellyfin, Jellyfin and Emby played in place  [`online`]
  ├── providers/subsonic  resonate-subsonic  [`online`]
  ├── providers/spotify   resonate-spotify, a Spotify account browsed through the Web API and played away from the engine by Soloist  [`online`]
  ├── providers/tidal     resonate-tidal, the listener's subscription  [`online`]
  ├── providers/ytmusic   resonate-ytmusic, songs kept and played in place from YouTube Music through yt-dlp, and its recommendations signed out (all the phones reach of it)  [`online`]
  ├── resonate-win32      the Win32 and COM calls no safe crate wraps, safe API  (Windows; also under wasapi, codec, mpris, discord)
  ├── resonate-linux      the Linux calls neither rustix nor nix wraps (a file's write lease, glibc's heap threshold), safe API  (Linux and Android; under codec and, on glibc, the binary)
  ├── resonate-apple      the Core Audio, AudioToolbox, MediaPlayer, Network and `clonefile` calls no safe crate wraps, safe API  (macOS and iOS; under coreaudio, listen, mpris, codec, mobile)
  ├── resonate-core       domain vocabulary
  └── resonate-words      the word catalogs, the language spoken  (`resonate-words-build` writes each crate's functions from its `.ftl`)

resonate-mobile      cdylib/staticlib: the phones' boundary (Kotlin and Swift) and document catalog, over playback, network renderers (UPnP and Google Cast), analysis, lyrics, library seams, online, providers and sync
resonate-bindgen     bin: host tool generating Kotlin and Swift from native metadata
resonate-signin      bin: the YouTube Music sign-in window on wry (the only browser engine), writing a cookie jar; its library (no `window` feature) is the binary's
resonate-server      bin: keeps sealed sync records and introduces devices, over resonate-sync's wire
resonate-torbox      lib: a client of TorBox's download API, over resonate-fetch; nothing depends on it yet
resonate-ui-lab      bin `ui-lab`: the window over a lab scene with live switches, `shoot` to a PNG in a hosted KWin, and `check` against the reference shots  [dev, `window`]
xtask                bin: the checks, run as CI runs them (`cargo xtask`); reaches no workspace crate
```

`cargo tree` is the authority on edges and the `layering` job in `.github/workflows/ci.yml` holds
the refusals. Worth knowing: only the binary (and the detached `fuzz/`, for `resonate-mcp`) reaches
`resonate-mcp` and `resonate-discord`; `resonate-online` is composed by the binary and `resonate-mobile`; `resonate-musicbrainz` reaches core and the library (and `resonate-fetch` under its `download` feature) and is reached by the binary and `resonate-mobile` alone; a provider crate reaches the seam, core and
(over the network) `resonate-fetch` alone (`resonate-spotify` too, which also runs and drives Soloist as a child process over a loopback WebSocket, reaching no other workspace crate, and is reached by the binary alone), but `resonate-dlna`, which reaches `resonate-upnp` instead (the
client a media server on the network is browsed through, written there once) and is reached by the binary alone; `resonate-upnp` reaches core and `resonate-audio` alone (its HTTP
hand-written over `httparse`, so a build without `online` still plays to a renderer); `resonate-cast` reaches those and `resonate-upnp` alone (its JSON hand-written, so no `serde_json` without `online`) and is reached by the binary and `resonate-mobile` alone; `resonate-listen` reaches core, `resonate-audio` and `resonate-pipewire`
alone on Linux (its own PipeWire client per recording) and core, `resonate-audio` and the `wasapi` crate on Windows
(capture and loopback on threads of its own, never `resonate-wasapi`) and core, `resonate-audio`, `resonate-apple` and `resonate-dsp` on macOS
(a microphone through the HAL input unit, never `resonate-coreaudio`); `resonate-analysis` reaches `resonate-dsp`;
`resonate-sync` reaches core alone and is reached by the binary, `resonate-driven`, `resonate-mobile` and the server, the server without its `device` feature (discovery, peers, STUN, the relay, dialling);
`resonate-driven` joins it to the engine and is reached by the binary and `resonate-mobile` alone;
`resonate-lab` reaches core, `resonate-audio`, `resonate-codec` and `resonate-words` alone and is reached by `resonate-ui` and `resonate-mobile` alone, as a dev-dependency or under their `lab` feature, never in what ships (`lab.md`); `resonate-ui-lab` reaches `resonate-ui` (with its `lab`) and `resonate-lab` only under its own `window` feature, so a `--workspace` build never unifies `lab` into the binary, and nothing reaches it (`build.md`);
`resonate-signin` reaches core and `resonate-words` alone and is reached by the binary alone, never with its `window`
feature, so `wry`, `tao` and WebKitGTK stay out of the binary's tree;
`resonate-win32` reaches no workspace crate and is reached by `resonate-wasapi`, `resonate-codec`,
`resonate-mpris`, `resonate-discord` and the binary alone; `resonate-apple` reaches none either and is reached by `resonate-coreaudio`, `resonate-listen`,
`resonate-mpris` and `resonate-codec` on macOS and by `resonate-coreaudio` and `resonate-mobile` on iOS; `resonate-linux`
reaches none either and is reached by `resonate-codec`, on Linux and Android, and by the binary on glibc alone; those three and
`resonate-mobile` are the only crates where `unsafe_code` is allowed.

Invariants the layering protects (the rules files have the rest):

- **A playable item is a `MediaLocation`, never a path.** Core carries a `SourceId` and a `Locator`;
  `resonate-codec::Sources` turns a location into bytes through `MediaProvider::open` (`LocalFiles`,
  `VaultFiles` where a vault is open). `probe*` and `Decoder::open` take the registry and the
  location; every `codec::Error` about a file names it (`Error::location`). `Player::with_sources`
  puts one registry behind engine and tag catalog. `MediaLocation::{from_uri, to_uri}` are in core.
- **`resonate-library` is the local source's catalog, not every source's**: nothing is keyed by
  source; another source brings its own catalog, its queue rows read through `Player::media`.
- **An artist is one artist however spelled**: `folded_letters` (core) folds `artists.key`,
  `tracks_fts` and a typed search word.
- **A zone is a `Player`; `Zones` owns them and every command reaches one through `Zones::send`**
  (`audio.md`): the window shows one at a time, each is its own MPRIS player (`mpris.md`), each
  queue is kept under its `ZoneId`; the phones' boundary holds one too, its calls addressing the
  zone shown (`mobile.md`).
- **The engine reaches the graph through `resonate-audio::Backend`, never `PipeWire`** (`engine::desktop_backend` is the one place PipeWire, WASAPI or Core Audio is named): `Player::with_backend` takes
  any other, so `crates/resonate-engine/tests/transport.rs` drives a transport with no daemon.
- **`resonate-mpris` sees the engine only through `Player` and the front end only through `Host`**,
  so one service serves `resonate play` and the window (`mpris.md`).
- **The CLI grammar is written once, read three times**: `resonate-cli` is the clap derive and its
  words, and the binary's `build.rs` writes man pages (one set a language) and completions from it. **What is offered is what decodes**:
  `MIME_TYPES`, the desktop entry and the metainfo agree, held by tests; `AUDIO_EXTENSIONS` (core)
  is what a scan admits.
- **The network is behind `Reference`; the library owns the seam**: `Online` implements it, so
  `cargo tree -p resonate --no-default-features` builds with no HTTP client. Same for `Scrobbler`,
  `Fingerprints`, `Corrections`, `LyricProvider`. `resonate-musicbrainz::Layered` wraps it, so a
  lookup is answered by what was kept, the local copy of the export, a synced device, then the
  network (`musicbrainz.md`).
- **A request uses the User-Agent `resonate`.** An AcoustID key, Spotify client ID, AudD or
  ListenBrainz token is sent only where typed into a setting, each empty by default.
  `online = false` stops every request (`online.md`).
- **A metered connection is one `resonate_core::Metering`, read through `Gate`s**: a detector
  (`resonate-mpris` on NetworkManager, Windows's connection cost and a Mac's path monitor, the phones' own callbacks) reports `Meter::{Unknown,
  Unmetered, Metered}`; a gate is shut only by `Metered`, so unknown never blocks. Both switches
  read on as allowed while metered: lookups are skipped by default (`enrich-on-metered`, off) and
  downloads go on unless turned off (`download-on-metered`, on, read from a file's older
  `stall-downloads-on-metered` the other way round); a song played in place is neither
  (`online.md`, `providers.md`).
- **A guess is never written**: enrichment takes strict matches only; the grouping key never follows
  one.
- **Every stored format starts at one `V1`, the baseline of 0.1.0**, which is released: a schema change
  appends a step to `MIGRATIONS`, and `V1` and existing steps are never edited, so stored data is
  migrated, not broken.
- **What identifies a recording is core vocabulary** (`Mbid`, `Isrc`, `Link`, `Relation`, `Service`)
  since a provider crate may not see the library; *provider* means only a plugin that obtains media.
- **A run of rows is one `resonate-core::Span`**, never empty; `Span::landing` is the one arithmetic
  of where a dropped span lands. `resonate-ui`'s `edit::Span` is a different type (text edits).
- **Active desktop Game Mode holds background enrichment and studies** through `core::gaming`; Linux follows Feral GameMode on the session bus by signal, Windows follows effective power mode V2. Cancellation releases the wait, and playback stays independent.
- **Core carries what two mutually blind crates share**: `Resumption`, `Reordered`, `Appearance`,
  `CivilDate`, `Calendar`, `eq`'s arithmetic, `presence`, `naming`, `titles`, `words_of_a_name`,
  `Answer` (what a lookup or study learnt, shared between devices), `ConfigKey` (a settings file's
  keys, which the window's `Setting` names), `lrc` (LRC's bracket grammar and its escape, which the
  codec's SYLT writer and the lyrics reader agree on), `Encoder` (the lowpass an encoder declares,
  which the codec reads and the DSP corpus test measures against).
- **The sync server never reads what it keeps**: every record is sealed under keys the pairing
  code derives, songs travel device to device, and a device names itself only inside the sealed
  records (`sync.md`). A shared playlist or a party has a key of its own, passed as a link; there
  are no accounts, and a typed name travels only sealed (`shared-playlists.md`, `party.md`).
- **A word a listener reads comes out of a catalog**: a crate's `words/<tag>/*.ftl` through the
  functions `resonate-words-build` writes, never a literal where it is drawn (`language.md`).
- **Everything else is a crate behind its own seam**: tag writing through `TagSink`, the vault,
  lyrics, providers, studies, the equaliser's I/O, Discord.

## Commands

- `android/gradlew -p android :app:assembleDebug :app:lintDebug :app:testDebugUnitTest`: Android APK, Kotlin/manifest
  checks; `python3 android/check-native.py --sdk "$ANDROID_HOME"` checks native alignment and
  Android Rust clippy; `android/gradlew -p android :app:assembleRelease`, then
  `python3 android/check-release.py --sdk "$ANDROID_HOME"`: the release APK's native libraries at 16 KB
  alignment and the classes JNA reads by name kept by R8; `android/gradlew -p android :app:connectedDebugAndroidTest`: native playback and
  resumption on an attached emulator/device. `:app:installDebug` installs the runnable app.

- `python3 -m unittest discover -s ios`: the icon drawing, what declares the icons, the words (`test_strings.py`) and the reading of
  the build's output, on the host; `python3 ios/check-build.py`: a clean `xtool dev build` that fails
  on any warning; `python3 ios/test-logic.py`: the Swift logic's tests on the host (`ios.md`).

- `python3 ios/build-native.py`, then `cd ios && xtool dev build && python3 app-intents.py --ipa`:
  the iOS staticlib, Swift bindings, app, its App Intents metadata (Siri, written on Linux in place of
  Xcode's step) and package; `xtool install xtool/Resonate.app` installs on an attached iPhone
  (`run-ios` skill), never `xtool dev run`, which drops the metadata. `python3 ios/install.py` does
  it all in one run, with the xtool on PATH, else the latest AppImage fetched. Not in CI: the Darwin SDK comes
  from the listener's Xcode download. `python3 ios/release.py vX.Y.Z` begins a release carrying
  the sideloadable IPA and its AltStore source (`release.md`).

- `RUSTFLAGS= cargo xwin check --target x86_64-pc-windows-msvc --workspace --exclude resonate-mobile --exclude resonate-bindgen --exclude resonate-pipewire --all-targets`:
  the Windows build, cross-checked from Linux (`windows.md`); CI lints it natively in the `windows` job
  with `cargo clippy ... -- -D warnings` and the headless and per-feature lines of the Linux job, and tests it in `windows-tests`.
  The same with `--target aarch64-pc-windows-msvc` is Windows on ARM64 (`rustup target add` first;
  `windows.md` has the `clang` wrapper `ring` needs under xwin); CI's `windows-arm64` job lints it.

- `RUSTFLAGS= SDKROOT=<MacOSX.sdk> CC_aarch64_apple_darwin=clang AR_aarch64_apple_darwin=llvm-ar CFLAGS_aarch64_apple_darwin="--target=arm64-apple-macos13.0 -isysroot <MacOSX.sdk>" cargo xtask lint --full --target aarch64-apple-darwin`:
  the macOS build (every clippy line), type-checked from Linux against the SDK `xtool setup` built
  (`~/.swiftpm/swift-sdks/darwin.artifactbundle/Developer/Platforms/MacOSX.platform/Developer/SDKs/MacOSX.sdk`),
  after `rustup target add aarch64-apple-darwin`; gpui's shader source is written on a Mac alone, so an
  empty `stitched_shaders.metal` goes into `gpui_platform_apple`'s `OUT_DIR` once (`macos.md`). CI lints (the headless and per-feature lines too) and
  tests it natively in the `macos`, `macos-tests` and `macos-window` jobs. `packaging/macos/build.sh` builds the disk image on a Mac.

- **`cargo xtask check` is the gate before a push**: `rust-formatter --check` of the workspace,
  `fuzz/` and `dsp-lab/`, `cargo audit` over the lock (`cargo xtask audit`, the ignores in `.cargo/audit.toml`), the default-feature clippy line (`cargo xtask lint`) and `cargo nextest run --workspace --profile quick` under
  `dbus-run-session` where there is one (`cargo xtask test`), the quick profile leaving out the
  heaviest and the outside world's tests. `--full` runs every clippy line below, every test and both labs, as CI does (`build.md`). `--changed` narrows lint and test to
  the packages changed since `origin/master` (`--since <rev>` for another) and those depending on
  them, `resonate-words-build` always tested; a change to a root manifest, the lock or `.cargo/` is
  every package. Each step prints one line and keeps its output under `target/xtask/`, a failure
  showing its last lines (`--verbose` streams instead); `cargo xtask fmt`, `unified`, `audit`, `android`, `ios
  [--build]`, `sweep` and `help` are the rest (`build.md`).
- `cargo xtask unified`: derives every direct external dependency feature the full workspace resolve
  unifies in over the headless resolve and runs the affected headless packages' tests with those
  features turned on, without building `resonate-ui` (`build.md`'s *One resolve or the other*).
- `cargo xtask sweep`: the build folders of every checkout (`target`, `target/fuzzing`, `fuzz/target`, `dsp-lab/target`, a target directory cargo is told to use elsewhere, the phones'
  `.cargo-target`, Gradle's `build` and `.cxx`, `ios/.build`, `ios/xtool`, the IPAs), what no build
  touched in 7 days removed, then the oldest past each folder's budget, the newest output of each
  target and profile and the last IPA and APK kept, a folder a running build holds passed over;
  `--dry-run` lists what would go. `--budget-only` is what the `SessionStart` hook runs, and the
  phones' build scripts run it before building, refusing under 20 GiB free (`build.md`).
- `cargo ui-lab [SCENE] [--pane P] [--page listing|album|artist|playlist] [--view window|listening] [--theme T] [--accent A] [--text-size S] [--language L] [--region R]`:
  the window over a lab scene with a switchboard beside it; bare, it reopens the scene and switches
  last shown, `--fresh` starts from the switches as built, `list` names the scenes and every
  switch's values. `cargo ui-lab shoot SCENE --out FILE` (same switches, `--size`, `--settle-within`) draws
  the scene in a hosted `kwin_wayland --virtual` and writes the screen to a PNG, away from the live
  session (the `ui-lab` skill, `lab.md`). `cargo ui-lab check [NAME…]` shoots every reference again
  and compares it pixel by pixel with `crates/resonate-ui-lab/references/<name>.png`, failing with
  the shot and a marked copy of what changed; `cargo ui-lab record [NAME…]` takes the new ones
  (local only, `RESONATE_UI_LAB_REFERENCE_TESTS` runs it from the suite). `cargo clippy -p resonate-ui-lab --features window
  --all-targets -- -D warnings` and `cargo nextest run -p resonate-ui-lab --features window` check
  it; no `--workspace` line builds it (`build.md`).
- **Tests run through `cargo nextest run`, never `cargo test`** (`build.md`): every test is a
  process of its own, run across every binary at once; `cargo-nextest` is a requirement like the
  toolchain (Arch's `cargo-nextest`, or `cargo install cargo-nextest --locked`).
- `cargo nextest run --workspace --exclude resonate-ui --no-default-features`: the workspace
  without GPUI, the usual inner loop (the only way to keep gpui out). The binary is the workspace's
  one default member (`default-members`), with `ui` among its default features, so a bare
  `cargo run` opens the window and a bare `cargo build`, `check` or `clippy` builds the player
  alone, never the sign-in window's WebKitGTK, the phones' boundary, the binding tool or the server;
  `--workspace` or `-p` names the rest (`build.md`). `cargo build` the same way builds without testing.
- `cargo nextest run --workspace`: everything. `cargo nextest run -p <crate> <name> --no-capture`:
  one test; a crate's integration tests are one binary, `suite`, a module a file (`bus::`,
  `keeps::`), so `-p resonate-mpris bus::` runs one file of them.
- `cargo xtask lint --full` runs every clippy line, each `--all-targets -- -D warnings`: the workspace,
  the workspace again with `--cfg fuzzing` in `target/fuzzing` (the crates' `fuzzing` modules, as the
  fuzz build compiles them; Linux only), the workspace with `--exclude resonate-ui --no-default-features`, and `-p resonate
  --no-default-features` with `--features online,mcp,discord,sync` and with each of `ui`, `online`,
  `mcp`, `discord`, `sync` alone, so code dead without a feature is warned; off Linux (`--target`,
  or a Windows or Mac host) the phones' boundary, its binding tool and PipeWire are left out.
- `dbus-run-session -- cargo nextest run -p resonate-mpris bus::`: the bus tests on a session bus
  of their own; without one they skip. CI runs the whole headless line under `dbus-run-session`.
- `rust-formatter` formats, `rust-formatter --check` checks; never `cargo fmt`. CI cannot run it.
- `RESONATE_BENCH_CEILINGS=1 cargo bench -p resonate-dsp --bench stages [<words>]`: every DSP stage
  against `benches/ceilings.tsv`; a stage added to the bench is added to the file.
  `cargo bench -p resonate-library --bench spelling` times search on a synthetic 500 000-track
  catalog; `--bench paging` times the first page of several orders, seeded and not, on a SQLite
  catalog of as many with studies and listens, then pages it to the end by key
  (`RESONATE_BENCH_OFFSET=1` times `LIMIT … OFFSET` beside it, `RESONATE_BENCH_FIRST_PAGES_ONLY=1`
  stops after the first pages). `cargo bench -p resonate-analysis --bench bound` times *Fit the preamp*'s bound and
  fold (`RESONATE_BENCH_BOUNDS=<file>` keeps the bounds to compare bit for bit;
  `RESONATE_BENCH_SONGS=<folder>` weighs the bound over each song's decode instead, `eq.md`).
  `cargo bench -p resonate-analysis --bench study` times a whole pass (`analysis.md`).
  `cargo bench -p resonate-analysis --bench through` times `peak_through`, `print`, `excerpt` and
  `loudest_through` over `RESONATE_BENCH_SONGS=<folder>`, each the best of fifteen (`analysis.md`).
  `cargo build --profile profiling`: release with symbols.
- Tests needing the outside world skip without it, and each suite's `RESONATE_*_TESTS=required` makes a
  skip a failure (`build.md`; CI sets the ones marked CI): `resonate-pipewire` (`stream`,
  `RESONATE_PIPEWIRE_STREAM_TESTS`; `reconnect`, `formats` and `teardown` host their own daemon with
  `pipewire` and `pw-cli`, `RESONATE_PIPEWIRE_HOSTED_TESTS`, CI), `resonate-listen` (`capture`,
  `RESONATE_LISTEN_CAPTURE_TESTS`; `reconnect` and `microphone`, `RESONATE_LISTEN_HOSTED_TESTS`, CI),
  `resonate-coreaudio`'s `stream` (macOS, an output device; `RESONATE_COREAUDIO_TESTS`);
  `resonate-mpris`'s `bus::` (session bus; notification and headset presses run under
  `dbus-run-session`; `RESONATE_MPRIS_BUS_TESTS`, CI); `resonate-sync`'s `nearby::` (a LAN interface,
  IPv6 loopback, multicast delivery; `RESONATE_SYNC_NEARBY_TESTS`); `resonate-cast`'s mDNS test
  (multicast; `RESONATE_CAST_MULTICAST_TESTS`); `resonate-codec`'s `encoded::` (ffmpeg, `metaflac`,
  `wavpack`, `mac`, `lame`; `RESONATE_CODEC_ENCODED_TESTS`, CI); `resonate-dsp`'s `restoration::`
  (ffmpeg; `RESONATE_DSP_RESTORATION_TESTS`, CI) and `corpus::` (ffmpeg and a folder
  `dsp-lab/restoration_corpus.py` writes, named by `RESONATE_DSP_RESTORATION_CORPUS`, the opt-in gate); `resonate-library`'s `cues::`, `keeps::`,
  `lossless::` and `retag::` (ffmpeg; `RESONATE_LIBRARY_FFMPEG_TESTS`, CI); `resonate-vault`
  (ffmpeg, `flac`; `RESONATE_VAULT_TESTS`, CI); `resonate-engine`'s ffmpeg tests
  (`RESONATE_ENGINE_FFMPEG_TESTS`, CI); `resonate`'s YouTube Music streams of AAC in fragmented MP4 and
  Opus in WebM (ffmpeg with libopus; `RESONATE_YTMUSIC_FFMPEG_TESTS`, CI); `resonate-analysis`'s `references::` and `turns::` (ffmpeg with
  libvorbis, `fpcalc`, `lame`, and `faac`, `fdkaac`, `twolame` and ffmpeg's libopus where present, each
  skipped without; `RESONATE_ANALYSIS_REFERENCES_TESTS`, CI); `resonate-online`'s `live`
  (`RESONATE_ONLINE_TESTS`, the opt-in gate itself); `resonate`'s `terminal::` (`setsid`, a
  pseudo-terminal; `RESONATE_TERMINAL_TESTS`, CI) and, on Windows, `resonate`'s `console::` (ConPTY, an
  audio endpoint `sinks` lists; `RESONATE_CONSOLE_TESTS`); `resonate`'s `dragging::`
  (`RESONATE_DRAG_TESTS`, the opt-in gate, past which a missing hosted KWin, GTK 4 in python3 or
  `spectacle` fails); `resonate-ui-lab`'s `references::` (`ui-lab check` in a hosted KWin,
  `RESONATE_UI_LAB_REFERENCE_TESTS`, an opt-in gate likewise); `resonate-mpris`'s `trash::` (`xdg-desktop-portal`, `RESONATE_MPRIS_PORTAL_TESTS`, CI; `bwrap` with
  `xdg-dbus-proxy` for the sandboxed case, `RESONATE_MPRIS_SANDBOX_TESTS`); `resonate-server`'s `shared::`
  page tests (`node`, `RESONATE_SERVER_PAGES_TESTS`, CI; a headless `firefox` driven over Marionette for the
  pages' policy, `RESONATE_SERVER_FIREFOX_TESTS`) and `packaging::`'s maintainer scripts (a host
  running systemd, `RESONATE_SERVER_SYSTEMD_TESTS`).
  `resonate-subsonic`, `-jellyfin`, `-torbox`, `-tidal`, `-monochrome` and `-ytmusic` serve fake servers on
  loopback (`-ytmusic` a fake `yt-dlp` too, on Unix).
- `cargo run -p resonate-server -- --help`: the sync server. `cargo nextest run -p resonate-server` runs
  it in-process with two clients over loopback (playlists, favourites, a peer fetch, a stranger's
  key); `cargo nextest run -p resonate-sync` holds the ledger, wire and sealing.
- `cd packaging/server && makepkg -f`: the sync server's package, cloned from the repository's
  remote (CI points `source` at its own checkout).
- `cd fuzz && cargo +nightly fuzz build`, then `cargo +nightly fuzz run <target> corpus/<target>
  seeds/<target> -- -max_len=262144 -max_total_time=180 -timeout=15`, with `-dict=dictionaries/<target>.dict`
  where the target has one (`build.md`).
- `cd dsp-lab && cargo run --release -- measure --against baseline.tsv`: every DSP stage and
  eleven chains the engine plans, measured for quality, with the resampler against libsoxr and
  rubato. It prints each suite's tables and fails on a reading worse than the committed baseline.
  `list` names the suites, `measure SUITE --plots DIR` draws, `--record` writes a baseline,
  `time` times, and `candidates FILE` weighs resampler kernels (`build.md`, the `measure-dsp` and
  `compare-resamplers` skills). Not in CI: it needs libsoxr unless `--no-default-features`, and an
  idle machine for its timings.

CI (`ci.yml`) runs the clippy lines through `cargo xtask lint --full --locked --verbose` and the nextest lines (the headless suite runs in one job under `dbus-run-session`, including the bus tests), the DSP ceilings bench, the Windows and macOS builds, the fuzz build, the server package and the Android checks of this list; the other benches, the profiling build, `cargo xwin` (CI builds Windows natively), the iOS checks, `cargo xtask sweep`, `cargo xtask unified` and the DSP lab run locally, and `release.yml` runs on tags only. The debug profile optimises the realtime and DSP crates and dependencies alone, splits its debug info out of the link, and `target-cpu=native` is set
(`build.md`).

`cargo run -- <subcommand> --help` is the grammar (`binary.md`); the binary doubles as the audio
stack's test harness:

- **Output:** `sinks` (`--renderers` searches the network too), `explain`, `info`, `analyse` (`--recognise` asks AcoustID), `listen`, `eq`, `abx` (a blind test of the equaliser).
- **Playing:** `play <files>` (transport keys on stdin), `queue`, `players`, `sleep`, `share`, `mcp`;
  `queue` and `sleep` take `--zone <N|NAME>` for a zone of the window.
- **Catalog:** `musicbrainz` (the local copy of MusicBrainz: `--build [--from FOLDER]`, `--remove`, `--search`), `served` (a service played in place browsed: Subsonic, Jellyfin or Emby, TIDAL, hifi-api, the Resonate server, Monochrome, YouTube Music; `subsonic` is its Subsonic case), `scan`, `roots`, `forget`, `enrich`, `tag`, `organise`, `dedupe`, `recompress` (a FLAC written again smaller, or under a lower ceiling with `--to`), `storage` (the largest files), `vault`, `studies`, `stats`,
  `favourites`, `suggest`, `playlists`, `playlist`, `import`, `offer` (the catalog offered on the local network as a UPnP media server until interrupted, with no window).
- **Wants:** `wants`, `missing`, `new` (what the held artists have newly released: `--look`, `--want`, `--dismiss`), `poll`, `tidal` (device sign-in), `jellyfin` (Quick Connect sign-in, `--forget`), `lastfm` (scrobbling sign-in), `spotify` (sign in to an app of the listener's, follow or move the account; `--fetch-soloist`, `--pair`, `--play URI` and `--status` for Soloist, the receiver that plays it), `ytmusic` (`keep URL`, `check`, `sign-in` in the `resonate-signin` window, `sign-out`).
- **History:** `history` (`--export FILE` as ListenBrainz's JSON lines, `--import listenbrainz|lastfm [--user NAME]`).
- **Together:** `shared` (playlists shared with other people: `--share`, `--join`, `--leave`, `--remove-person`, `--reset`, `--name`), `party` (`start FILES`, `join LINK`), `wrapped` (a year of listening).
- **Updates:** `update` (asks now whether a newer release is out; the window asks once a day while `check-for-updates` is on).
- **Devices:** `sync` (pairing code and devices; `--join`, `--leave`, `--fetch --from`, `--handoff`,
  `--control <device>` to see and drive another device's zones).
- `cargo run -- <files>` opens the window with those queued; a bare `cargo run` opens it on the
  last queue unless `resume` is off.

Settings load from `config.toml` or `--config`; a flag outranks the file, which outranks the
defaults; the settings pane writes back through the same file. The agent shell does not inherit the
desktop session, so a bare `cargo run` cannot open a window: the `run-ui` skill has the recipe.
