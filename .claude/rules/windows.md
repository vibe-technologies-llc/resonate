---
paths:
  - "crates/resonate-wasapi/**/*.rs"
  - "crates/resonate-win32/**"
  - "crates/resonate/tests/console.rs"
  - "crates/resonate-core/src/os_bytes.rs"
  - "crates/resonate-core/src/file_facts.rs"
  - "crates/resonate-core/src/positioned.rs"
  - "crates/resonate-core/src/windows_uri.rs"
  - "crates/resonate-core/src/volume_mounts.rs"
  - "crates/resonate-library/src/reach.rs"
  - "crates/resonate-library/tests/support/**"
  - "crates/resonate/src/interrupts.rs"
  - "crates/resonate/src/plain_launcher.rs"
  - "crates/resonate/src/awake.rs"
  - "crates/resonate/build.rs"
  - "crates/resonate/resources.rs"
  - "crates/resonate/icon_resources.rs"
  - "crates/resonate/tests/icons.rs"
  - "crates/resonate/tests/installer.rs"
  - "crates/resonate-listen/src/endpoints.rs"
  - "crates/resonate-listen/src/wasapi_*.rs"
  - "crates/resonate-discord/src/pipe.rs"
  - "crates/resonate-mpris/src/pipe.rs"
  - "crates/resonate-mpris/src/registry.rs"
  - "crates/resonate-mpris/src/apartment.rs"
  - "crates/resonate-mpris/src/cost.rs"
  - "crates/resonate-mpris/src/costing.rs"
  - "crates/resonate-mpris/src/desk_toast.rs"
  - "crates/resonate-mpris/src/toast.rs"
  - "crates/resonate-mpris/src/smtc.rs"
  - "crates/resonate-mpris/src/transport.rs"
  - "crates/resonate-ui/src/system.rs"
  - "packaging/windows/**"
---

# Windows

The whole workspace but the phones' boundary and PipeWire builds for `x86_64-pc-windows-msvc` and
`aarch64-pc-windows-msvc`.

- **Checked** from Linux with `cargo xwin check` (`CLAUDE.md`'s commands) and in CI's `windows` (native clippy,
  headless and per-feature lines) and `windows-arm64` (lint, on the x64 runner) jobs.
- **No x86-only path**: the DSP's vector code is portable Rust. `ring` assembles ARM64 Windows code with
  `clang` whatever `CC` says, so that build needs clang on `PATH`; under `cargo xwin` on Linux put a wrapper
  ahead of it that rewrites `/imsvc <dir>` to `-isystem <dir>`.
- **Windows 11 under QEMU/KVM has run the 0.5.0 x64 release** (installer, associations, non-ASCII paths, pipe
  handover, shared and exclusive playback, media keys, settings and resumption; a virtual endpoint, not a DAC).
  `docs/BLOCKED.md`'s *Windows parity* lists what only hardware can settle.
- `unsafe_code = "forbid"` holds everywhere but `resonate-win32`: a Win32 or COM call goes through a safe wrapper
  crate (`dependencies.md`), or that crate's safe API where none exists.

## The Win32 exception

`resonate-win32` is one of the four crates allowing `unsafe_code` (approved by the listener,
`dependencies.md`). It is empty on other targets, reaches no workspace crate and hands out a safe API over the
`windows` crate.

- **Each module's raw calls are a trait, so its sequencing runs on every host against a fake** (as
  `resonate-apple`'s `Toolbox`). The impl on `system::Windows` in a `cfg(windows)` `mod real` at the foot of a
  module is the only place its `unsafe` blocks and `windows` imports are; the generic type over the trait holds
  every decision (refusal `Op`, what is freed on which path, order, buffer sizing, flags); the public type is a
  newtype. A handle is `Copy` in the trait and closed by the sequencing's `Drop`.
- A fake is written in its module's test and logs calls; constants it cannot check are held against `windows`'s
  in a Windows-only test in `mod real`. `GameModeWatch` has one process-wide flag, so its tests lock.
- **Every `unsafe` block is one call**, preconditions made true by types (`Wide` names, NUL refused as
  `NulInName`; handles owned by a closing type; a thread-bound handle `!Send`, as `ProAudioClass`).
- **It wraps** MMCSS, the performance counter, endpoint volume with a change callback, the process's
  AppUserModelID, window icons, pipe disconnect and cancel, a pipe client, leaving a console, alternate streams
  and security copying, file identity, and (under `console`, for tests) ConPTY and console events.
- **`WindowIcons`** destroys a replaced icon pair only once every window answered, and never waits on a hung one.
- **COM is the caller's**: `EndpointVolume::of` needs an apartment (WASAPI threads use `init_mta`), else
  `CO_E_NOTINITIALIZED`.
- Errors are `Error::{Windows, WindowsOnFile} { op, source: HResult }`, `Io`, `NulInName`,
  `CounterStandsStill`; `ClientPipe` is a stream and answers `io::Error`.

## The seam is what Linux already had

- **`engine::desktop_backend` is the one place a platform's backend is named**, so the binary names no PipeWire
  and its Windows tree holds none of PipeWire, Wayland, `rustix` or `signal-hook` (the layering job).
- **`resonate-wasapi` is `resonate-audio`'s `Backend` over the `wasapi` crate** and reaches core, audio and
  `resonate-win32` alone. Its portable halves are traits the `wasapi` crate fills on Windows and fakes fill in
  tests, and they run on every host. What desktop backends past PipeWire share is `resonate-audio`'s
  (`sink_id_of`, `changes_between`, `watch`, `Pace`, scalar and gain mapping).

### Two sinks an endpoint

- **`wasapi:<endpoint id>` is shared mode** (event driven, autoconvert, mix format only), the default when the
  endpoint is. **`wasapi-exclusive:<endpoint id>`** takes the device at the format the engine plans, offering
  every rate, word and layout `IsFormatSupported` accepts of a fixed grid, each combination its own entry so a
  rate is never claimed for an unprobed layout. So bit-perfect is a choice of device, and following the default
  never takes a device from other programs. Node names are hashed below the network renderer id ranges
  (`sink_id_of`), which the window routes by.
- **Exclusive formats are probed only when an endpoint is first listed or relisted** (128 calls, and every nudge
  of the Windows mixer surveys).
- **A held endpoint keeps the formats it took while free** (`Probe::InUse` while a client, our own stream
  included, holds it): listing it empty made the engine read its own stream as the device gone, rebind and fail
  the row. A barred endpoint (`Probe::Barred`) is offered shared alone.
- **S24 is left-aligned**: the ring's sign-extended low 24 bits are shifted left eight for the 24-in-32
  container (`wire_of`).

### The stream

- **A stream is a thread of its own** (`resonate-wasapi-stream`): every COM object is made on it; opens answer
  within five seconds and orders arrive on a channel. A failure stops the client and is `StateChanged` to
  `Failed`, so the engine waits for the device.
- **The loop is generic over a `Hardware` trait** (`serving::launch`), run against a fake everywhere. A quiet
  event is probed (`get_current_padding`), so an unplugged endpoint that stops signalling fails the stream
  rather than freezing its position.
- **Open failures are typed by HRESULT**: an unplugged or unknown endpoint is `SinkGone`, so the engine waits
  rather than failing the row; one held or barred is `StreamRefused`; an unsupported format `FormatRefused`.
- **A misaligned exclusive buffer is asked again once**, on a fresh client at the aligned size, as Microsoft's
  recipe does.
- **`Close` returns only once the thread let go of its client**, since the engine opens the next output in the
  same pass and an exclusive endpoint holds one client (`AUDCLNT_E_DEVICE_IN_USE` otherwise). A stream dropped
  unclosed stops.
- **A stream is reshaped where its client stays the same**: a rebind keeping device, format and buffer keeps the
  stream (`Order::Reshaped`); another target or spec needs a new client (`refusal_of`). The replaced ring is let
  go by the loop (`let_go_of_the_spent`, a `try_lock`), never inside `fill_buffer`.
- The thread is in MMCSS's `Pro Audio` class while `realtime` (`thread-priority` where refused).

### Surveys, devices and volume

- **Every survey runs on one worker and answers within the time asked**, since `Activate` or
  `IsFormatSupported` can stall; past the timeout the last list is given. **`Wasapi::start` surveys nothing**,
  so `Player::new` answers before the first. `shutdown` waits for the watcher at most half a second.
- **Devices are told by the system and checked by a poll** (`Pace::ENDPOINTS`): notifications only nudge, the
  difference is computed once (`changes_between`), and one `VolumeWatch` per listed endpoint nudges too.
- **The endpoint's volume and mute are the device's**, both sinks turning one level. `HardwareVolume::Yes` only
  where the hardware says so, so `device-volume` hands the slider to the device only where that stays
  bit-perfect (exclusive mode applies no software volume). The slider maps to the endpoint scalar
  (`scalar_of`, `gain_of`), so both stand alike.
- **A stamp is `IAudioClock` position against the performance counter**; without an audio clock, or a counter
  over 100 ms off, it falls back to the buffer padding.

## The filesystem under the shared crates

### Paths and URIs

- **A path is bytes through `resonate_core::os_bytes`**: WTF-8 on Windows, so stored locators are the same text
  everywhere; unreadable bytes become U+FFFD.
- **A `file://` URI is `file:///C:/...` or `file://host/share/...`** (`windows_uri`, tested on every host).
  `from_uri` writes the path **verbatim** (`\\?\C:\...`), as `canonicalize` does and the scan stores, so a song
  kept as a URI finds its row; a `.` or `..` segment is refused and a lower-case drive letter is capitalised.
  `path_text::{verbatim, plain, shown}` are the spellings; the Windows Runtime is handed the plain one. An
  exported sheet names a file beneath its folder relatively with `\`.
- **A share's host is admitted, never assumed**: `from_uri` reads `file://host/...` as no location before any
  stat, since first touch of a UNC path hands the account's NTLM response to whoever named the host.
  `from_uri_among(ShareHosts)`: `rooting` the library's folders (queue, deliveries, playlist import),
  `anyone` where the listener typed it, `none` otherwise (bus, MCP, phones). On Unix a URI starts at the root.
- **Positioned I/O is one trait** (`positioned::FileExt`); Windows moves the cursor, so no caller reads by
  position and cursor at once.
- **`file_facts` answers every `MetadataExt` question**: `FileStamp` (length and mtime on Windows), same entry
  (`same-file`), `volume_of`, `changed_at` (mtime on Windows), `sync_directory` (a no-op: a directory cannot be
  opened to be synced).

### Writing and holding

- **A small file written whole goes through `file_facts::write_atomically`** (stage, `sync_all`, rename, folder
  sync; removes only a stage it opened). A folder sync failing after the rename is `Placement::Unsynced`, never
  a failed write.
- **A file or directory is synced through `sync_file`** (Windows flushes need a write handle).
- **A held file is held by its open handle on Windows, not a lock** (`writer::holding`): `LockFileEx` is
  mandatory and refused the writer's own reopenings by path (`ERROR_LOCK_VIOLATION`). `writer_of` opens sharing
  nothing but deletion; a sharing violation is a living writer. With no `/proc` the pid reads as living, so age
  alone retires a dead writer's file. A look racing a writer's reopen can make that open fail for a moment,
  never lose a write. The tag writer reads and writes a staged copy through `Staged::handle`.
- **The tag writer carries to its copy the alternate streams, the DACL and the read-only attribute** (the last
  last, since it would refuse stream writes). Where any is refused it lays a whole copy over the track through
  its own handle. `std::fs::copy` carries streams but no security descriptor.

### Volumes, reach and deleting

- **A volume is named by its GUID where a folder mounts it** (`volume_mounts`, over a lookup of an ancestor's
  reparse target), else by the drive prefix. Junctions to ordinary folders name none. No serial number is read.
- **Every root is `Naming::Portable`** on Windows: NTFS-refused characters become `-`.
- **The organiser keeps a destination within `MAX_PATH`** (`Reach::legacy`, less room for derived names;
  `Refusal::OutOfReach`). It cuts rather than writes `\\?\` paths because Explorer, the recycle bin and taggers
  open the library by plain path and fail past 260.
- **Deleting goes to the recycle bin** (`trashing::RecycleBin`). With no trasher the file is kept, never removed.
- **`trash` enters a single-threaded apartment on the calling thread and panics in the multithreaded one**, so
  every deletion runs on a fresh `resonate-recycle` thread, whose panic reads as a refusal.

### Settings, data and spool

- **Settings are `%APPDATA%\resonate\config.toml`; data and cache `%LOCALAPPDATA%\resonate`** unless `XDG_*` is
  set; `~` is `%USERPROFILE%`. No owner-only mode (the profile is private by inheritance).
- **A settings writer locks `config.toml.writing`, not the folder** (`std` cannot open a directory or lock it).
- **The spool** is the temporary folder unless set, its file delete-on-close; free space is read on its volume.

## The terminal and interrupts

- **Interrupts are `ctrlc`'s one handler** (`interrupts.rs`): first asks to quit or cancels, second leaves with
  130. It also clears the inherited ignore-Ctrl-C attribute (`hear_console_interrupts`), without which an
  SSH-launched process ignored `CTRL_C_EVENT`.
- **A key at a time is `crossterm`'s raw mode**, whose events become the bytes the Unix readers parse; raw
  Ctrl-C is turned back into the interrupt. `Readout` and log colours only where ANSI is supported.
- **The window leaves a console of its own** (the binary is a console program): a bare `resonate` calls
  `leave_a_console_of_its_own` before logging, freeing a console no other process shares.
- **The window draws its own caption** (`chrome::the_window_controls_are_ours`). gpui reports server
  decorations, so the window opens with `appears_transparent` and the header is `WindowControlArea::Drag`;
  each control is occluded and marked `Min`, `Max` or `Close` so the system presses it (gpui's `zoom` only
  maximises; the system's toggle offers Snap Layouts). **The header is never cached** (`ui.md`): a cached replay
  omits hitboxes and left the caption inert on Windows 11.

## The integration suites

CI runs every crate's tests on Windows; Unix-only ones are gated per test with `#[cfg(unix)]`, never per suite.

- A test tree is canonicalised, as the scan stores paths, and a test closes its catalog before removing its
  folder (Windows refuses to remove an open SQLite file).
- **Symlinks may need a privilege**: `tests/support::link_to_directory` and `link_to_file` answer `false` without
  it; the hosted runner is an administrator, so they run in CI.
- The read-only attribute stands for permission bits (`forbid_writing`), and an exclusive open (`share_mode(0)`)
  for an out-of-reach file.
- **Unix only on purpose**: names that are not text, directory modes, a second filesystem, signal and
  pseudo-terminal tests (their Windows counterpart is `console.rs`).
- A file's identity is volume serial and index (`resonate_win32::file_identity`), and a loopback pair stands for
  a socket pair.
- **`console.rs` drives `play` on a pseudo console** (the binary's dev-dependency, `console` feature): Ctrl-C
  typed, `CTRL_C_EVENT`, `CTRL_BREAK_EVENT` and closing the console, each requiring a clean exit with line input
  restored. Mode and events come from a process on that console, so the test runs itself inside it as an errand
  (`RESONATE_CONSOLE_ERRAND`). Skipped without a `wasapi:` sink or a pseudo console.

## The settings text

The window names its sound system through `system::sound_system!`, so a Windows build never says PipeWire.
*Graph rate* and *Bluetooth* are PipeWire's and `Group::is_offered` leaves them out.

## Discord

- **IPC is `\\.\pipe\discord-ipc-0` to `-9`** (`pipe.rs`, `resonate_win32::ClientPipe`), the same `Session` as
  the Unix socket's.
- **Opened at identification level** (`SECURITY_SQOS_PRESENT | SECURITY_IDENTIFICATION`), so a squatting server
  may learn who the listener is but never act as them.
- **Every read and write is bounded on the caller's thread** with overlapped I/O, cancelled and reaped past its
  time, so nothing still points into the buffer; `flush` does nothing (`FlushFileBuffers` waits unbounded). No
  reader thread.
- **Any user may create a pipe of that name**; the Unix socket's owner check has no counterpart yet.

## The window's pipe

`Running` has a second wire (`mpris.md`: `Peer`, `BusPeer`, `PipePeer`). With no session bus the zone is served
on a named pipe, so `queue`, `sleep`, `players`, a second launch, `eq` reloads and `mcp` reach a running window.

- **A player is named as on the bus** and claimed as a file in `%TEMP%\resonate-players\<name>` by
  `Held::taken_over`, held for the player's life: the folder is discovery, `writer_of` says who lives, and dead
  entries are swept.
- **The pipe is `\\.\pipe\resonate-<USERNAME>-<name>`**, `FILE_FLAG_FIRST_PIPE_INSTANCE`, remote clients
  rejected, DACL for system and owner only. A squatted name fails this player's creation and the next name is
  taken; the registry entry is written only once the pipe is held, so a client never connects to a squatter.
- **One connection is a thread each side**, at most `CONNECTIONS_AT_MOST`. A client waits `ANSWERS_WITHIN` per
  reply; a timeout breaks the link (a late reply could be read for another call), answers
  `Error::Unconfirmed` and cancels its read. Stopping disconnects every client.

## Awake while playing

`awake.rs` (the binary's `resonate-awake` thread, on Windows and macOS) holds `keepawake` while any zone plays or
buffers (display and idle; a Mac idle only). `SetThreadExecutionState` belongs to its thread, so hold and drop
happen there. A refused hold is retried but warned once.

## Capture

`resonate-listen`'s Windows `Listener` mirrors Linux's over the `wasapi` crate, reaching core, `resonate-audio`
and `wasapi` alone (never `resonate-wasapi` or `resonate-pipewire`; `resonate-wasapi` is a dev-dependency so
`endpoints.rs` holds the node names agree). Shared parts are portable (`session.rs`, `recording.rs`,
`endpoints.rs`).

- **A microphone is `wasapi-capture:<endpoint id>`**; another name is `NoSuchMicrophone`, not a guess.
- **The desktop is loopback of the default render endpoint** (no sink is named), shared mode only, so an
  endpoint held exclusively yields nothing.
- Both capture 48 kHz stereo `F32` with autoconvert; a `SILENT` buffer is zeroed.
- **A capture is a thread of its own**, with the loop portable (`wasapi_serve.rs`). It checks the stop flag
  before starting, so a timed-out open never flashes the microphone indicator.
- A failure marks it `lost`, and `Sitting::until_full` reopens behind a held `Recorder`, the gap silence of the
  time lost (`audio.md`).
- **A loopback follows the default render endpoint**: no call fails when the default moves, so it registers for
  the notification (and asks once more after) and treats a move as a loss.
- A discontinuity, or a quiet loopback turn with no packet, pads silence of the unaccounted time, so the clip
  keeps wall-clock length and a silent desktop is `NothingHeard`.
- **The measuring sweep plays through its own shared render stream** on the default or named `wasapi:` node
  (`render_endpoint_of`), never the engine.

## Toasts and the metered connection

`resonate-mpris` uses the Windows Runtime through safe `windows` projections (features listed in
`dependencies.md`). The apartment is entered with `init_mta` (`apartment.rs`), which keeps the process's one
MTA alive.

- **A toast is Linux's song-change notification word for word** (`mpris.md`), so the `notify` setting and the
  in-front rule are the same code. `desk_toast.rs` is the Windows `Desk`; `toast.rs` writes portable XML with
  escaping, the cover as `appLogoOverride`, silent audio and Previous, Play/Pause, Next buttons routed to
  `notify::pressed`. Tag `track` replaces itself; teardown hides it. A press after the player is gone cannot be
  answered.
- **Toasts need the identity** `APP_USER_MODEL_ID` (`identity.rs`): the notifier is made under it, the binary
  names the process, and the installer's Start-menu shortcut carries it. Whether the zip's toasts show without a
  shortcut is unproven.
- The pipe service runs its own toast thread (`toast_what_plays`) where no bus does.
- **Metered is `NetworkInformation`** (`costing.rs`, `watch_the_meter`): `Unrestricted` is `Unmetered`, `Fixed`
  and `Variable` are `Metered`, anything else or no profile `Unknown`, so offline never blocks.

## The media transport

Media keys and the system's player UI are the System Media Transport Controls (`smtc.rs`; `transport.rs` is
portable and tested everywhere).

- **The session comes from a `Windows.Media.Playback.MediaPlayer`, never a window**: an unpackaged process has no
  `GetForCurrentView`, and `GetForWindow` is `unsafe` interop (and `play` has no window). `souvlaki` was left
  for needing a window handle, an older `windows` crate and a second abstraction over `Host`. Its command
  manager is off so the buttons are ours.
- **The first zone owns it** (`Host::answers_media_keys`, false by default so tests touch nothing).
- **One thread (`resonate-transport`) polls the same `snapshot` the bus publishes** (`POLL`) and tells only what
  moved (`Moved::between`).
- **A request is the MPRIS method of that name** (`Pressed::of`), so a press does nothing where the bus would
  refuse.
- The volume overlay turns the endpoint, which the output pane follows.

## Not on Windows yet

- The MPRIS service answers "no bus". A running window is still reached on its pipe, with awake, media keys,
  toasts and metered above. What MPRIS's track list and playlists give on Linux, Windows gives through the
  terminal (`queue --show`, `queue --activate`, `players`, `mcp`).
- The icon follows the accent on windows alone; the executable and shortcut keep packaged colours.
- Game Mode is `GameModeWatch` (effective power mode V2, the active mode, not the Game Bar preference), fed to
  `core::gaming` every 100 ms; a failed registration leaves enrichment running.

## Release

`packaging/windows/build.ps1 -Architecture x86_64|aarch64` builds one zip and one installer each, named
`resonate-<version>-x86_64_v3-windows[-setup]` and `-aarch64-windows[-setup]`.

- **`x86_64` targets `x86-64-v3`; `aarch64` is `target-cpu=generic`**, written out because PowerShell removes an
  empty variable and the checkout's `native` would apply.
- **Both link the CRT statically** (`+crt-static`, also in `.cargo/config.toml`), or a clean Windows dies with
  `STATUS_DLL_NOT_FOUND`. A cross build under `RUSTFLAGS=` must pass it itself.
- `release.yml`'s `windows-zip` is a matrix on `windows-latest`; **ARM64 is cross-built on the x64 runner** (the
  hosted ARM64 runner depends on the plan and releases are immutable), with a `clang --version` step. A cross
  build is never run in CI.

### The executable's icon and version

- `build.rs` embeds the icon and version resource (`resources.rs`, `icon_resources.rs`) via
  `rustc-link-arg-bins`; `win-resource-builder` writes the version resource (`dependencies.md`).
- **The modules are `#[cfg(windows)]` on the host**, since the build dependency resolves against the host: a
  Linux cross build carries no icon and no Linux package gains a dependency.
- The `.ico` is committed, drawn from `packaging/resonate.svg` by `python3 -I packaging/windows/icon.py`.
  `tests/icons.rs` checks it on every host.

### The main thread's stack

Windows gives the main thread 1 MiB against 8 elsewhere, and the debug clap grammar needs more, so `build.rs`
reserves `WINDOWS_MAIN_STACK_BYTES` for MSVC (`/STACK:`).

### The installer

`packaging/windows/resonate.iss` is an **Inno Setup** script (one text file, `AppUserModelID` on shortcuts,
winget support, no maintenance fee or .NET tool, unlike WiX).

- **Per user** (`PrivilegesRequired=lowest`): `%LOCALAPPDATA%\Programs\Resonate`, `HKCU` only, never elevates.
- **The Start menu shortcut carries `AppUserModelID`**, equal to `resonate_mpris::APP_USER_MODEL_ID`.
- **File associations** (ProgID `Resonate.Audio`, `OpenWithProgids`, `Applications`, `Capabilities`) cover
  exactly `AUDIO_EXTENSIONS`, which a test holds against the script and `MIME_TYPES`; no default is claimed.
- **`resonate://` is a registered URL protocol**; the zip and Scoop register nothing.
- Uninstall removes what setup wrote; settings, catalog, vault and profiles stay. The publisher is `Resonate`;
  nothing names a maintainer or repository.
- ARM64 and default-app selection still need hardware checks.

### Signing

`packaging/windows/sign.ps1` signs with `signtool` from a PFX in `RESONATE_WINDOWS_PFX_BASE64` and
`_PASSWORD` (the `release-signing` environment's `WINDOWS_CERTIFICATE_*`), and leaves files unsigned where
either is empty. Programs are signed before the zip and installer take them, the installer after, in a job that
built nothing (`release.md`). No certificate exists yet.
