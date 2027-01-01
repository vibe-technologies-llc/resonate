---
paths:
  - "crates/resonate-apple/**"
  - "crates/resonate-coreaudio/**"
  - "crates/resonate-listen/src/coreaudio_*.rs"
  - "crates/resonate-listen/src/microphone.rs"
  - "crates/resonate-mpris/src/socket.rs"
  - "crates/resonate-mpris/src/listening.rs"
  - "crates/resonate-mpris/src/nowplaying.rs"
  - "crates/resonate-mpris/src/transport.rs"
  - "crates/resonate/src/awake.rs"
  - "crates/resonate/src/trashing.rs"
  - "crates/resonate/src/plain_launcher.rs"
  - "crates/resonate/tests/bundle.rs"
  - "crates/resonate-ui/src/app_menu.rs"
  - "crates/resonate-ui/src/keys.rs"
  - "crates/resonate-ui/src/system.rs"
  - "crates/resonate-ui/src/views/chrome.rs"
  - "packaging/macos/**"
---

# macOS

The whole workspace but the phones' boundary and PipeWire builds for `aarch64-apple-darwin`.
**An Intel Mac is not supported**: nothing builds or ships `x86_64-apple-darwin`, and zstd's build script
assembles x86-64 assembly by the host's architecture, so such a binary built on Apple Silicon would not link
(`dependencies.md`). **One Mac has run it** (a MacBook Pro M4, macOS 26, from the disk image);
`docs/BLOCKED.md`'s *macOS parity* lists what is not built and what only a Mac can settle.

It is checked two ways:

- **From Linux, types alone** (`CLAUDE.md`'s command, with the SDK `xtool setup` built). `gpui_platform_apple`
  writes its Metal shader source only on a macOS host, so put an empty `stitched_shaders.metal` in
  `target/aarch64-apple-darwin/debug/build/gpui_platform_apple-*/out/` (again after `cargo clean` or a gpui
  bump). Nothing links.
- **On the hosted Apple Silicon runner** (CI's `macos`, `macos-tests`, `macos-window`). Core Audio tests skip
  with no output device (`RESONATE_COREAUDIO_TESTS=required` makes that a failure).

**What the runner refuses that Linux allows**:

- **A Mac's temporary folder is under a symlink** and the library names roots by real path, so name `TMPDIR` by
  its real path: `TMPDIR=$(cd "$TMPDIR" && pwd -P) cargo nextest run`.
- **A process is refused threads past about two thousand**, and each window test takes a dozen, so run a process
  per test (`cargo nextest run`).
- **APFS refuses a non-UTF-8 name and folds case**, so non-text-name tests are gated off.
- **A socket closed with bytes unread resets and the reader loses data**, so the server reads requests out first
  (`server.md`) and a Cast test's fake keeps what it was fetching through a `STOP`.
- **A datagram to port 0 is sent**, so a test wanting a failing search aims at the broadcast address from a
  socket not allowed to broadcast.
- **A watch starts late and hears a little of the past** (FSEvents), so tests let startup events settle
  (`heard_a_write_first`).
- **The runner's sleeps overshoot and stall threads**, so CI runs the engine's tests one at a time (the `ci`
  profile's `engine-alone` group).
- `stat` is BSD's: ask `stat -c %a`, then `stat -f %Lp`.

`unsafe_code = "forbid"` holds everywhere but `resonate-apple` (and the three crates `dependencies.md` names):
an Apple framework is reached through a safe wrapper crate or that crate's safe API.

## The Apple exception

`resonate-apple` is one of the four crates allowing `unsafe_code` (approved by the listener,
`dependencies.md`). It is empty off Apple targets and reaches no workspace crate; `resonate-coreaudio`,
`resonate-listen`, `resonate-mpris` and `resonate-codec` reach it on macOS and `resonate-coreaudio` and
`resonate-mobile` on iOS (the layering job).

- **One unit for both systems**: `Unit::{playing, hearing}` is the AudioUnit sequence iOS and macOS share,
  tested on every host against a fake toolbox. Render and input callbacks are `extern "C-unwind"` shells that
  abort on a panic (`realtime.md`).
- **The HAL is macOS's alone** (`Device`, `Stream`, `PhysicalFormat`, `Hog`, `Volume`, `Mute`, `Listening`).
- **A hog is let go of, never kept by a failure** (`Hog` is `Held<Device>` over the `Holds` seam): a take whose
  verifying read fails toggles it back, and a drop releases only where this process still holds it.
- `NowPlaying` is the system's Now Playing; `PathMonitor` is the Network framework's path monitor, its C calls
  declared by hand, cancelled and released on drop with its handler kept beside it (`mpris.md`).
- Errors are `Error::Refused { op, source: OsStatus }`, an `OsStatus` printing its four-character code.

## Where the rest is written

A Mac's parts are described where their subject is, not here:

| Subject | Rule |
|---|---|
| The Core Audio backend: two sinks a device, hog mode, the stream, the clock, hot-plug, volume | `audio.md`'s *The sink*, `realtime.md` |
| Microphone capture | `audio.md`, `dependencies.md` |
| The window's socket, the registry folder, the bus tried first | `mpris.md`'s *The client's second wire* |
| Folders, Finder's Trash, keep-awake, the host's name, `open` | `binary.md`, `library.md` |
| The language | `language.md` |
| Command and Control, the menu bar, the header beside the traffic lights, fonts, leaving, files from Finder | `ui.md` |
| The platform tag on the sync wire | `sync.md` |
| The disk image, the bundle, the icon, signing | `packaging.md`, `release.md` |
| CI's `macos` job and the layering lines | `build.md` |

## Now Playing and media keys

**A Mac's media keys never reach the window as keys** (gpui reads no system-defined events), so Now Playing is
the only way in and `ui.md` binds no media key there. `resonate-mpris`'s `nowplaying.rs` is `smtc.rs`'s twin
(the `resonate-transport` thread, `controls_of`, `Moved::between`); seeking is offered only where the timeline
says so.

- **A press is queued, never settled where it lands**: MediaPlayer calls handlers on the main (gpui's) thread,
  which only `try_send`s into a channel of `PRESSES_WAITING` (answering `Failed` when full) and the transport
  thread acts. Every request is a `PlayerInterface` method (`mpris.md`).
- **A handler never lets a panic into Objective-C or libdispatch** (`buffers::guarded`, and likewise the path
  monitor's and artwork's handlers, the latter aborting).
- **A `NowPlaying` removes only the targets it added**, and its drop clears the song only where it told them
  last (`told::LastTold`), so a newer one keeps showing. The handler table is main-thread local, so
  `NowPlaying` stays `Send` and `Sync`.
- **Every MediaPlayer call is posted to the main queue and none waited for**, since teardown joins the transport
  thread from the main thread.
- **Only a main loop answers**: `answers_media_keys` is the first zone's only where the host can raise a window
  or is heard on the main loop (`NOW_PLAYING_NEEDS_A_MAIN_LOOP`). `resonate play` runs the loop itself
  (`while_media_keys_are_heard`).

## Notifications

**A song change is told as Linux's and Windows's are, word for word** (`desk_notice.rs`, over
`resonate_apple::Notices`).

- `Notices::open` refuses `NoBundle` without a bundle identifier (a `cargo run` binary; the framework raises an
  exception), so only `Resonate.app`'s executable raises any.
- One category with `notify::actions`' buttons and one process-wide delegate that also shows a notice while the
  app is in front. A notice's identifier is `<asker>.<kind>`, so presses reach their own zone and a second
  telling replaces the first.
- A cover is copied to the temporary folder first, since the system moves an attachment. Nothing here has run on
  a Mac.

## Recording what the Mac plays

- **`Listening::Desktop` is a process tap heard through a private aggregate device**
  (`resonate_apple::DesktopTap`, held for the sitting): a global stereo tap excluding nothing (so, as Linux's
  monitor, Resonate is heard too), over an aggregate the HAL input unit reads as any input.
- **The tap's calls are looked up with `dlsym`, never linked**: they came with macOS 14.2 and the bundle runs
  from 13. Without them it is `NoProcessTap`/`DesktopUnheard`, and the window offers *Desktop* only where
  `desktop_is_heard`.
- The system asks once (*System Audio Recording*); a refusal reads as silence, `NothingHeard`.
- **The capture asks the unit for the channels the clip keeps** (`HEARD_IN_CHANNELS`, at most two), so a
  32-channel interface sizes no buffer of its own shape.
- A `Capture` joins its thread on drop, so its last `carry` is in before a reopen pads silence.
- **A slice the callback could not take is counted, not silent** (`Hear::dropped`, `dropped_frames`); a sitting
  that heard only drops is `OnlyDropsHeard`. Nothing here has run on a Mac.

## Not on macOS yet

Game Mode;
the launcher's icon following the accent (`plain_launcher.rs`
does nothing; Windows wears it on its windows, `ui.md`).

## Release

`packaging/macos/build.sh` builds `Resonate.app` for `aarch64-apple-darwin` at
`MACOSX_DEPLOYMENT_TARGET=13.0` and wraps it as `resonate-<version>-aarch64-macos.dmg` (`packaging.md`,
`release.md`); `release.yml`'s `macos-dmg` runs it and `publish` fills the Homebrew cask. The
bundle is signed ad hoc always, since an Apple Silicon binary must carry a signature to run, and
with a Developer ID and the notary only where the `release-signing` environment holds the secrets,
on a runner that built nothing (`macos-bundle` builds the application, `macos-dmg` signs and images
it, `release.md`); none exists, so a
first run meets Gatekeeper and `README.txt` says how to open it. **Nothing here has run**: the
scripts' first run is the release that carries them.
