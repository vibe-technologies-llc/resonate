---
paths:
  - "crates/resonate-discord/**"
  - "crates/resonate/src/discord.rs"
  - "crates/resonate-core/src/presence.rs"
  - "crates/resonate-ui/src/views/settings/desktop.rs"
---

# Discord presence

`resonate-discord` shows a running Discord what plays (local IPC socket, *Listening* activity). Binary
only (`discord` feature); its tree stays free of gpui, the library and `ureq`.

## Off means nothing runs

- **No application id ships**: `discord` off, `discord-app` empty. `Presence::active` (on and an
  application named) is the one gate.
- **Inactive: no thread, socket or probe. Active but idle: no socket.**

## The seam

- `core::presence` is the vocabulary config, window and crate share. `resonate_ui::Present` keeps the
  pane off the publisher; `Releases` finds covers without the crate seeing the library.

## What is sent

- **Frames** (little-endian opcode, length, JSON, capped) are buffered until whole. Reads and writes are
  time-bounded, so a Discord that never reads ends the session, not the thread. `ERROR` or close 4000 is
  an unknown application: warned once, waited out until the id changes.
- **A shut socket reads as gone**: macOS answers `EINVAL` to a socket option there (`socket.rs`).
- **A refused activity keeps the session** and is re-offered with a doubling wait; closing would reconnect
  only to be refused again. With no Discord found the search backs off the same way, restarted when a session
  is reached or lost.
- **Socket search**: runtime and tmp folders, plain and under Flatpak and Snap layouts, `discord-ipc-0`
  to `-9`; a socket that refuses is passed over for a sibling.
- **Only the listener's own socket** (`/tmp` is shared, and another user could bind it and learn what
  plays): `Session::open` refuses a target not owned by this uid, and on Linux checks the peer's uid
  after connecting and before writing, since the path can be swapped.
- **`Activity::of` is the whole policy** (pure). `Shown` picks how much is said (`Application` says nothing
  of the track); covers are Cover Art Archive URLs, falling back to the release group or the icon. No
  timestamps when paused or `discord-progress` is off; pausing clears the activity unless `discord-paused`.
- **`Showing` owns the connection and takes the clock and `Find`**, so backoff and reconnects are tested
  against a fake with no sleeping.
- **Paced**: sends only on change (a seek counts past `DRIFT_ALLOWED`), never within `SENDS_APART`
  (Discord allows five per twenty seconds).
- **The release is resolved once per track**, and a miss retried later, since enrichment may land it
  mid-song.

## What it does not do

- **No local picture is uploaded**: Discord draws only app assets or public URLs, and an image host
  would send the library where the listener did not choose.
