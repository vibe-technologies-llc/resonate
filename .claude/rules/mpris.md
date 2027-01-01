---
paths:
  - "crates/resonate-mpris/**/*.rs"
  - "crates/resonate/src/mpris.rs"
  - "crates/resonate/src/starting.rs"
---

# The session bus

`resonate-mpris` is MPRIS, notifications, idle inhibit, playlists (`library.md` has the seam) and the
client a second `resonate` reaches a first through. Per platform:

- **Linux**: the session bus; no bus means a warning and carry on.
- **Windows**: no bus. The window is reached on a named pipe (*The client's second wire*), song changes
  are toasts, the first zone is on the system media transport, metering from the OS (`windows.md`).
- **macOS**: the bus is tried and not found. Players are served on a Unix socket, notices go through
  UserNotifications, no idle inhibit (the binary's `awake.rs` holds the machine), no portal trash, Now
  Playing for the first zone, metering from the Network framework (`macos.md`).

## What it sees

- **zbus 6 has no blocking API, so `blocking.rs` is ours**, never `zbus::block_on`: a connection built
  inside it runs only while a thread is inside, and handing it between threads lost signals. Integration
  tests include the file by `#[path]`. An error name `fdo::Error` defines arrives as
  `zbus::Error::FDO`, not `MethodError`.
- **The engine only through `Player`, the front end only through `Host`**, so one service serves
  `resonate play` and the window. No gpui or library dependency.
- **A location whose source is not in `Host::sources` is refused**; supported types are the binary's
  `MIME_TYPES`.
- **What MPRIS has no word for is on `org.resonate.Player1`**: sleep, play order, bulk add, relocate,
  tune, reload, hand over.
  - It is `SetSleep`, `Sleep`, `PlayingNext`, `PlayOrder`, `AddTracks`, `Relocate`, `Tune`, `Reload`,
    `HandOver`, on the same object path.
  - `Relocate` is sent `MOVES_A_CALL` (4096) pairs at a time, under the bus's message limit.
  - `Tune` applies a launch's settings flags for this run only; `Reload` tells a player a subcommand
    wrote a settings group. An unknown name or value is `InvalidArgs`.
  - `HandOver` answers once the handover has begun, never awaiting it on the bus thread.
  - Refusals leave what was applied before them in place.

## The track list

- **The list is the queue unshuffled, not the play order** (`Queued::in_list_order`), so shuffle moves
  nothing on the bus and play positions never reach a client; ids are found by id. The play order is
  `PlayOrder`, read on demand.
- **Moves are announced edit by edit** (`tracklist::change`), ordered so every `AfterTrack` names an announced
  row, falling back to `TrackListReplaced` for a shuffle-sized reorder, no shared row, duplicate ids, a kept
  id whose row differs, more than `EDITS_ANNOUNCED_AT_MOST` (64) edits, or a row added and removed within one
  poll (`Queued::rows_revision`, which unlike `revision` a reorder leaves).
- **The poll (`POLL`, 200 ms) rests while nothing sounds or moves** (`pacing.rs`, `RESTING_POLL` 1 s after five
  still polls); any command the bus settles nudges it, so a press is published at once. Only the bus thread
  paces; the transport loops keep `POLL`.
- **Reading tags is budgeted** (`READ_BUDGET` 500 ms a `GetTracksMetadata`, which answers positionally, an
  unknown id getting its id alone; `ANNOUNCE_BUDGET` 100 ms). A row with unread tags answers its
  file stem and is `Owed`, re-read every poll while owed, since a read can land before it is noted. A
  failed read or cover is announced and dropped, not owed forever.
- **A method does what the spec says, including nothing.** Out-of-range `SetPosition`, or `Seek` where
  `CanSeek` is false, is ignored; `Seek` past the end is `Next`. `Rate` is the zone's speed (0 pauses,
  outside 0.5 to 2.0 is refused) and reads 1 while a party or DoP holds it. `Next`/`Previous` follow the
  same arithmetic as `CanGoNext`/`CanGoPrevious`.
- **`Seeked` follows the engine's seek count** (`PlayerState::seeks`), not jumps in position; repeat-one
  restarting also counts.

## What the metadata carries

- **Fields take the spec's shapes, not the tags' text** (dates ISO 8601, artists as lists).
- **Every string from a tag, file, playlist or recognition is passed through `fitted`**: no NUL or other
  XML-refused characters, cut on a letter. zvariant writes a NUL unchecked and the daemon then drops the
  connection, taking MPRIS, keys, notices and inhibit; a megabyte tag would ride every property change.
- **`TagSet` keeps what was read**: stripping where tags enter would lose data on writing back (ID3v2.4
  parts values with NUL).
- **Covers** are laid as files for `mpris:artUrl` under `$XDG_RUNTIME_DIR` (else temp): a folder whose
  `create` refuses an existing one (so a predictable name in a shared folder cannot be taken first), mode
  0700, files 0600 written under a staging name then renamed, named by SHA-256 and reused only if the content
  matches. Over `COVER_BYTES_AT_MOST` (8 MiB) is no cover. Writes are outside the lock every metadata read
  takes. `COVERS_KEPT` (8) playing covers stay; queued rows' are laid only on request, at most
  `QUEUED_COVERS_KEPT`, and past that no cover is named rather than one later removed. Dead processes' folders
  are swept (`/proc` on Linux, a `.held` file elsewhere, since no `/proc` would read every player as dead).
- **Play counts come through `Host::heard`** by location and span, so a cue row counts apart; `None` is no
  row, `Some` zero is unplayed. Retaken on a row change, else every `HEARD_READ_EVERY`.

## The name

- **Claimed with `AllowReplacement`, so losing it happens.** `NameLost` is subscribed before claiming;
  the fallback is `instance<pid>` names (up to `INSTANCES`, else `Error::NameTaken`). Shutdown stops and nudges
  the poll before joining it, then `ReleaseName`s and closes, so that `NameLost` reads as teardown.
- **Every zone is a player under a name its number keeps**: zone 1 the plain name, zone N
  `.zone<N>`. Why not the pid: it changes each run and says nothing about the zone, while numbers are
  kept. Only the first zone registers with BlueZ.
- `Identity` names the zone once there are several; `Zone` always does; `Device` is the sink it plays
  to. Commands go through `Zones::send`.
- `DesktopEntry` answers `FLATPAK_ID` where set (`packaging.md`).

## The desktop's calls

- **Own connection and thread; the poll only leaves errands** (`notify.rs` words, per-platform `Desk`).
  On the poll thread one unanswered call held every property change for 25 s.
- **Inhibit is a level**, written to a flag the thread weighs after every errand.
- **A closed connection is noticed and reopened**, for both the errand connection (waits at most
  `WATCHED_EVERY`) and the player's own (object server, `NameLost` and name again, an instance name where taken),
  at once then at most every `REOPENED_AT_MOST_EVERY` (10 s). The poll's state is kept, so nothing is
  announced for the gap.
- **Each call has `DEADLINE` (2 s)**; on Windows and macOS a pipe or socket service still toasts
  (`toast_what_plays`).
- **A timed-out `Inhibit` may still be granted**: the request path is predicted from a `handle_token` and kept,
  and a failing `Close` is retried for `SETTLED_WITHIN` (60 s). A failed `Inhibit` still counts as taken.
- A missing service is a debug record, never a refusal to start.

### Notifications

- **Keyed on what they say**, so a late cover replaces the first under the same id; teardown closes it,
  waiting `FAREWELL`. Body escaped only where the server says `body-markup`. A tag empty once fitted is
  absent.
- **Idle inhibit is not a setting; a notification is** (`notify`), since muting by desktop entry would be
  blunt for a wanted player.
- Buttons are offered only with `actions`, and a press is matched to the notification's own id.
- **Held back while the window is in front.** A window counts as in front until it says otherwise, or
  `resonate <files>` would notify what it is about to draw.
- A track passed over is still noted as told, so switching back on does not replay it.
- What Listen named, and new releases (one notice a look), use the same path through a `Teller`, without
  buttons.

### Trash under Flatpak

- `trash.rs` passes a descriptor to the portal's `TrashFile` on a connection of its own, asked by the binary.
- **A symlink is never handed over**: the portal would trash its target and leave the link dangling. It
  refuses `O_NOFOLLOW` descriptors too, so `opened_as_itself` compares device and inode with `lstat`.
- A portal answers `Refused` where it cannot make the trash folders; the test forces that with a plain file in
  the way, since CI runs as root and modes do not stop it.
- `tests/trash.rs` hosts the real portal (`RESONATE_MPRIS_PORTAL_TESTS`), and a `bwrap` plus
  `xdg-dbus-proxy` sandbox proves the sandboxed case (`RESONATE_MPRIS_SANDBOX_TESTS`, not set in CI as
  containers may refuse namespaces). That is not real Flatpak.

## Headsets

- **A Bluetooth headset's buttons come through BlueZ**, which only hands AVRCP presses to a registered
  player (AirPods also choose play or pause from its status). `bluez.rs` registers a second interface on
  the system bus, only where `org.bluez` has an owner, so `bluetoothd` is never activated.
- BlueZ refuses calls while a `Can*` flag is false, so they are passed at registration and kept current. New
  adapters are registered as `InterfacesAdded` arrives.
- **Only a host that says so registers** (`Host::answers_headsets`), so no test touches the machine's
  BlueZ. Flatpak needs `--system-talk-name=org.bluez`.

## The media transport

- **Windows SMTC and macOS Now Playing read the same state and call the same `PlayerInterface` methods
  as MPRIS**, so the spec rules hold for media keys. `controls_of` is portable and tested everywhere.
- **Only the first zone** (`Host::answers_media_keys`): it is what the plain bus name, BlueZ and
  `resonate play` mean, and following the window's choice would need a second seam. It runs on its own
  `resonate-transport` thread.
- Now Playing has no shuffle or repeat.

## Is the connection metered

- **`watch_the_meter` reports into `core::Metering` and the crate only reports** (`binary.md` decides
  what stops). The first read happens before it returns, so an immediate lookup is already gated; on Linux it
  subscribes before that read.
- **Linux**: NetworkManager's `Metered` (yes and guess-yes are metered), only where it has an owner so it
  is never D-Bus-activated, re-asked each minute if absent. No system bus means `Unknown`.
- **Windows**: connection cost (`costing.rs`). **macOS**: the path monitor (`pathing.rs`); expensive or
  constrained is metered.
- A real hotspot's values have not been seen (`docs/BLOCKED.md`).
- **Game Mode (Linux, `watch_game_mode`)** wakes only on signals (the daemon's `PropertiesChanged` and its
  name's owner) and never polls or activates the daemon; `QueryStatus` 1 or 2 means active. A lost bus or
  failed read clears the gate and reconnects after ten seconds. Its tests share a bus name, so
  `.config/nextest.toml` serialises them.

## The client

- **`Running` answers in domain values**; callers never see D-Bus.
- **`queue` sends runs to `AddTracks`** (`ROWS_A_CALL` 128 per call, back to front against one anchor, so
  each fits the 2 s timeout), with an `AddTrack` fallback for builds answering `UnknownMethod`. `Next` anchors
  on the playing row, `Queued` on the last waiting. A partial failure is `QueuedPartway`; an unopenable row
  does not sink the rest.
- **A player is chosen by name** (`--player` takes a whole bus name or `instance<pid>`), the plain name first,
  so `found` lands on the first zone; one that stops answering while listed is left out.
- `queue --playlist` hands a playlist over as rows.
- **The window is single.** A second launch hands files to the running window and raises it. An
  invitation is passed as the text given (never through `MediaLocation`, whose `to_uri` would escape
  `?`, `=`, `#`). Engine flags go over `Tune`; `--config`, `--library` or `--vault` open their own window.
- **`starting::one_window_at_a_time` takes a lock**, since the name is claimed only after the engine
  starts; a second launch waits at most `WAITS_AT_MOST` (15 s), and an untakeable lock starts the window
  anyway. On Unix without `XDG_RUNTIME_DIR` the lock sits in a `resonate-<uid>` folder kept 0700, refused
  unless the user's own (else another user could plant it), opened `O_NOFOLLOW`.

## The client's second wire

- **`Running` is one API over two wires** (`peer.rs`'s `Peer` trait): D-Bus (`BusPeer`) and `wire.rs`
  over any stream (`PipePeer`), so hosts without a pipe test it over a `UnixStream`.
- **The pipe carries the same calls as the bus**, not a second vocabulary (a test holds every `Call` has a
  request). `wire.rs` is hand-written with no serde, a `u32` length capped at `FRAME_AT_MOST` (64 MiB) refused
  before reading, counts checked against what is left before reserving. Refusals are typed `Fault`s.
- **`Answering` runs the same interface structs as the bus**, so both behave alike.
- **A sent call that times out is `Unconfirmed`, never a failure**: the player may still run it. A queued
  call never written fails plainly. A timeout severs the stream (`Severable`) so no later call reads an old
  reply and the link's thread ends.
- **`listening.rs`** accepts at most `CONNECTIONS_AT_MOST` (32) clients and gives up after
  `ACCEPT_FAILURES_AT_MOST` in a row. A client thread holds the player only between frame and reply (a `Weak`),
  so a long-lived `resonate mcp` does not keep a stopped zone alive, and every stream is severed when serving
  stops (`DisconnectNamedPipe` on Windows; `PIPE_NOWAIT` would not do, reading an empty pipe as the end).
- **macOS socket**: in `~/Library/Caches` (macOS sweeps `$TMPDIR`), a folder kept 0700 to this user and
  refused otherwise, sockets 0600. **The claim file is the authority and the socket only where it listens**, so
  a stale socket (a `terminate:` drops nothing) is unlinked once the claim is held. Names are short, as
  `sun_path` is 103 bytes.
- `registry.rs` is portable discovery; `pipe.rs` is Windows only.
- **Desktop appearance preferences** (contrast, reduced motion, colour scheme over the portal; GNOME's
  animations and text scale, else KDE's font size) are read at start, each within 300 ms or `Unsaid`, and
  watched (`preferences.rs`). They seed High Contrast and Reduce motion only where the listener stored neither
  (`ui.md`).
