---
paths:
  - "crates/resonate-cast/**"
  - "crates/resonate/src/rendering.rs"
---

# Google Cast receivers

`resonate-cast` plays to a Cast receiver on the local network: mDNS, Cast v2, and the Default Media
Receiver loading an address the player serves. It reaches core, `resonate-audio` and `resonate-upnp`
only (no `serde_json` or HTTP client), and only the binary and `resonate-mobile` reach it.

## One more sink kind beside UPnP's

- **A receiver is a sink, never a zone kind**, as a UPnP renderer is (`upnp.md`'s *A renderer is a sink,
  not a zone kind*). `Casting` implements UPnP's `Neighbours`, so the backend is
  `Beside::over(pipewire, upnp).and(cast)`, sharing one sink stream, survey and opener.
- **Ids from `RECEIVER_IDS_FROM` (`0xE000_0000`) up to UPnP's**, above any PipeWire global. The node name is
  `cast:<mDNS id>` (`CAST_NODES`), which a `sink` key keeps across runs. Never the default sink; hardware
  volume, read at discovery.
- **The stream is UPnP's `Server` and paced live FLAC, unchanged.** The paced feed and its encoder are the
  hard part and belong to no protocol.
- **What a receiver takes is fixed, not asked**, as Cast has no protocol-info call: FLAC at 44.1, 48, 88.2
  and 96 kHz, S16 and S24, stereo, the Default Media Receiver's published support. The engine resamples and
  folds down beyond it, unless the receiver was tried.
- **A receiver tried is offered what it played** (`Casting::learn`, `teach`; `sinks --learn`, the pane, the
  phones): the receiver is launched once and each `Trial` runs as UPnP's does (`upnp.md`'s *A renderer
  tried*), the media status deciding (`IDLE` with `ERROR` fails at once), a `STOP` after each. Trials run
  under the receiver's lane, so one a stream holds is `InUse`. What played is looked up under both names a
  receiver answers to.

## Finding

- **mDNS browse of `_googlecast._tcp.local.`** (`CAST_SERVICE`, through `mdns-sd`); only records with an `id`
  of 1 to 64 letters, digits or dashes and, where `ca` is stated, audio out. Named by `fn`, else `md`, else id.
- **A record is unproved until its receiver answers.** Held plus unproved stay under `RECEIVERS_AT_MOST` (64),
  and an address tried is not tried again for `UNPROVED_FOR` (5 min), so a host announcing endless unroutable
  records cannot stall the serial browse.
- **Addresses keep their scope** (an IPv6 link-local receiver is reached through its interface). Loopback,
  unspecified, multicast, port 0 and unscoped link-local are refused. IPv4 is preferred and the record's port
  kept, since a speaker group answers on a port of its own.
- **A record is listed only once reached** (TLS and `GET_STATUS`). A removed or expired record removes the
  sink.
- **A held receiver moves to a new address only if it presents the same certificate, or the old one no longer
  answers**, so a forged record cannot carry a stream off a live receiver. A receiver given by address never
  moves. A move is `SinkChange::Reformatted` under the same `SinkId`.
- **The browse thread sleeps** on stop and daemon events, waking at most once a minute.
- `Finding::Listed` and `BonjourOnLoopback` exist for tests; the apps use `Bonjour`.
- `resting` spawns no threads; `look` starts them; `rest` forgets every receiver.

### A receiver may be given by its address or its name

- `Casting::locate` takes an IP, `ip:port`, or a host name (port `CAST_PORT`, 8009). A last label of digits is
  refused, so a mistyped IP is not looked up.
- **A name is resolved when reached, never when held**, never on a window, audio or UI thread (a
  `resonate-cast-resolve` thread or the browse's), retried every `ADDRESSES_TRIED_AGAIN_EVERY` (60 s). `.local`
  falls back to mDNS under `Bonjour`. A held address is never dropped for being quiet, and a name that moves
  takes the receiver with it.
- **One receiver, one sink.** `GET_STATUS` carries no id, so one reached by address is named
  `cast:at-<address>`. When the browse hears it, the sink is renamed to `cast:<id>` under the same `SinkId`,
  keeping the old name in `aliases` while the address is held; the name survives the browse falling quiet,
  so a binding stored under it keeps working.
- **Stored bindings follow the alias** (`audio.md`, `eq.md`): the engine resolves an equaliser binding through
  every name, and the window carries bindings, curves and measurer to the new one.
- `stop_browsing` drops only what the browse alone heard; forgetting an address drops only what the address
  alone held. Lanes and volume links key by address, not id, so a rename splits nothing.
- No real Cast receiver has been addressed this way (`BLOCKED.md`).

## The wire, hand-written

- **TLS (rustls on `ring`, TLS 1.2 kept for old receivers).** The self-signed chain is not checked, only the
  handshake signature. It hides the address and commands from a passive listener and proves nothing about
  identity; Cast's `deviceauth` is not spoken. The certificate is only for recognising a moved receiver.
- **One deadline covers connect and handshake** (`HANDSHAKEN_WITHIN`, 5 s, connect at most 3 s), so a
  trickling peer cannot hold the browse thread, the volume thread or an open.
- **`CastMessage` protobuf and the JSON are hand-written** (`frame.rs`, `json.rs`, depth at most 32): seven
  fields do not earn a code generator, and the headless binary must not link `serde_json`. A message over
  `MESSAGE_BYTES_AT_MOST` (64 KiB) ends the link, and one to send over it is refused before writing, since a
  receiver drops it.
- **A `Link` is one connection and two sleeping threads.** The TLS lock is never held across the blocking
  read. Either side ends the other through the socket or channel, so a hang-up ends both at once.
- `userAgent` is `resonate` and nothing identifies the listener. It `PING`s every 5 s and answers `PONG`.
  Silence for `SILENT_AT_MOST` (16 s) or a `CLOSE` from the receiver means gone. An ask waits
  `ANSWERED_WITHIN` (5 s), `LAUNCH` and `LOAD` 20 s; unasked messages queue bounded and are dropped when full.

## A stream

- **`open` only connects** (an unsupported spec is refused first, an unreachable receiver fails it). The first
  `SetActive(true)` takes the running Default Media Receiver or `LAUNCH`es `CC1AD845`, then `LOAD`s a `LIVE`
  FLAC address, since a receiver that loaded at open would wait on a feed nobody pulls.
- Seek, pause and changes of render work as UPnP's (`upnp.md`'s *Past the renderer's buffer*).
- **Titles, artist and album are cut to `TEXT_BYTES_AT_MOST`** as written, escapes counted, so huge tags still
  load.
- **The cover is served under a token of its own**, so no disk path is named. It is read off the engine thread;
  `play` waits at most `COVER_WAITED_FOR` (1 s), and one still being read is named and served when ready. It
  comes through the `Covers` seam (catalog, vault decoded out of JXL, embedded, folder picture; no network),
  only as JPEG, PNG, GIF, WebP or BMP, at most `COVER_BYTES_AT_MOST` (8 MiB).
- **One stream keeps the metadata it began with.** Only a new `LOAD` changes it, which drops the buffer and
  gaps, so a song reached gaplessly shows its predecessor's title.
- **One stream steers a receiver at a time** (`Lanes`, an atomic weighed before a call and never held through
  one), so a takeover never waits on a slow `LAUNCH` or `LOAD`, and `play` weighs it again between them. A new
  `LOAD` replaces what plays; a closing holder sends media `STOP`; the app is never stopped, so the next
  stream needs no launch. An offer dropped before its thread starts still withdraws the token and frees the
  lane.
- **The clock is `currentTime`**, asked every `STATUS_ASKED_EVERY` (2 s) and read as exact, not a whole-second
  span. `STATUS_FAILURES_AT_MOST` (6) unanswered in a row means gone, so 12 to 32 s; a silent link dies sooner.
- **Drained** when the session is `IDLE`/`FINISHED`, within `HEARD_WITHIN` of the end, or gone after the feed
  ended. Any other `IDLE`, a `CLOSE`, a dead link or a refusal is a failed stream.
- **Volume and mute are the receiver's** (`SET_VOLUME`), on one thread that sends only the latest per receiver
  (a dragged slider is one round trip) and closes links idle `TURNING_LINKS_KEPT_FOR` (30 s).

## In the binary

`rendering::Rendering` holds both kinds (`Kinds`). The `renderers` key, `sinks --renderers` or a sink named
`upnp:` or `cast:` looks for both, side by side, and the pane's one switch does too. Each kind that started is
kept, so one failing leaves the other listed.

## On the phones

The same composition over Oboe or RemoteIO (`mobile.md`'s *Zones*). `renderers()` lists both kinds
(`RendererKind`), and a zone kept on an alias is moved to the current name.

- `look_for_renderers` starts both searches, each failing apart. Android's `MulticastLock` covers mDNS.
- **By address or name** (`add_receiver_address`) needs no mDNS and starts `look_at_addresses`; an unreachable
  one stays held (`ReceiverUnreached`). Both phones keep the list (`receiver-addresses`) and add it at start.
- Trying what a receiver plays shares UPnP's sheet (`upnp.md`'s *On the phones*).
- **An iPhone signed for free browses nothing** (needs the multicast entitlement), so only the address route
  works; the browse's failure is logged and addresses are still reached (`ios.md`).

## Proof

`crates/resonate-cast/tests/receiver.rs` is a fake receiver on loopback with its own TLS, framing and JSON,
covering loading, bit-exact FLAC through a real `Player`, control, learning and addresses. The mDNS test
advertises through a second daemon and skips without multicast (`RESONATE_CAST_MULTICAST_TESTS`). No real
receiver has been played to (`BLOCKED.md`).
