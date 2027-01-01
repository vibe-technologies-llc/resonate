---
paths:
  - "crates/resonate-server/**"
  - "packaging/server/**"
---

# The sync server

`resonate-server` keeps what devices of one space append, hands it to the others and introduces devices to each
other. It reaches `resonate-sync` and core alone and reads nothing it keeps: records are sealed on the devices
(`sync.md`). It takes `resonate-sync` without the `device` feature, so its shipped tree holds no discovery,
STUN, relay or peer certificate (the layering job); its tests take the feature as a dev-dependency.

## What it keeps

### Storage

- **SQLite, five tables** (`store.rs`, `MIGRATIONS`: `V1` is the 0.1.0 baseline, never edited; steps a release
  shipped are pinned in `store/released.rs`): `spaces` (token digest, sizes, head, snapshot through,
  incarnation), `records` (with the blob's `digest`, NULL for older rows), `snapshots`, `stagings`, `staged`.
  Every store call runs on `spawn_blocking` behind one lock.
- The steps: `RECORDS_ARE_KNOWN_BY_THEIR_DIGEST`, `A_SPACE_MAY_BE_SHARED_AND_CLOSED`,
  `A_CLOSING_WORD_IS_COUNTED_IN_ITS_SPACE`, `A_COMPACTION_MAY_BE_STAGED_IN_PARTS`,
  `EVERY_SPACE_CARRIES_AN_INCARNATION`.
- **A record a device sends again is kept once** (its digest): no bytes, no seq, answered `Appended`. Only a
  resend of a lost `Appended` can match, since every seal takes a fresh nonce.
- **An append costs lock time linear in its blobs**: caps are weighed first against what no lookup could remove,
  then each digest looked up once.

### Spaces and claiming

- **The first token claims a space; any other is refused** (`Refusal::Token`). The stored digest is compared as
  is (a digest of a random token leaks nothing by timing).
- **A space whose id is marked committed is made only by the token it commits to** (`SpaceId::may_be_made_by`),
  so a view link cannot claim a shared list first. An unmarked id is first come.
- **A space made again is another incarnation** (SQLite `random()`), told in the `Welcome` of a `Hello`, `Share`
  or `View` at `INCARNATION_VERSION`; devices compare it with the one they kept.

### Compaction

- **A compaction replaces what it covers and only moves forward**: `through` past the held snapshot and within
  the head, else `Stale`. The server cannot tell what a snapshot omits, so the compacting device carries every
  change it could not read.
- **A compaction that grows a space is weighed against `--total-bytes`** as an append is; one that shrinks is
  never refused.
- **A compaction past one frame is staged and swapped in whole.** `Stage` opens a staging (a later one puts the
  earlier aside), `Staged` adds parts, `CompactStaged` moves them into `snapshots` in `Compact`'s transaction
  with its checks. Until then catch-up reads the old log, so a session ending part way leaves it whole. The
  staging is dropped with the session, and one a crash left after `A_STAGING_UNTOUCHED_IS_KEPT_FOR` (an hour).
- Staged bytes count toward `--total-bytes`, and a staging alone must fit `--space-bytes`, else `SpaceFull`. A
  space may so briefly hold a log and a staging, each within the limit.
- `Stage` is written as a `Compact` through 0, which an older server refuses `Stale`.

### Sweeping

- **A space untouched for `--idle-days` (365) is swept** (hourly, or a thirtieth of the limit if shorter). The
  limit is a `NonZeroU64` of at least a day. **One never written to goes after a day**, so a script's abandoned
  claims do not pile up.
- **Touched means used**: claim, view, `Heads` and every persisting write.
- **A space a session holds is never swept** (each round first touches them; if that fails, sweep nothing), so a
  script holding an empty space costs a held connection, which the per-address limits bound.
- A round runs as the server opens, then after each wait (so a crash's staging goes at restart), and every pass
  reports its outcome or warns, naming the pass.

## Sessions

### Memory bounds

- **A session's read-ahead is a budget in bytes, not frames** (`READ_AHEAD_BYTES_AT_MOST`, 1 MiB), held until
  the frame is handled, so a client reading nothing holds one frame plus one being read.
- **All sessions share `--frame-bytes`** (`reading::FrameBytes`, 256 MiB): QUIC holds the announced length
  before allocating, a web socket draws bytes as they arrive (`Budgeted`). No room is `Error::NoRoom`, refused
  `Busy`, never waited for. So 2 048 connections sending `LARGEST_FRAME` cannot hold tens of GiB. **Every web
  socket message counts**, pings included, toward `--frames-per-minute`. tungstenite's read buffer (one read) is
  the only memory beyond the budget.
- **A QUIC connection carries one bidirectional stream and nothing else** (`server_transport`: no uni streams,
  no datagrams, one 1.25 MB window), so a client cannot fill unaccepted streams with bytes the budget never
  weighs.
- **The first frame is read to at most `FIRST_FRAME_AT_MOST`** and a room's to `ROOM_FRAME_AT_MOST`, drawing
  from the budget; a longer one ends the session before its bytes are held.

### Ends

- A `Refused` reaches its client: `welcome` waits `WHAT_WAS_SAID_LEAVES_WITHIN` for the client to close first,
  since dropping a `quinn::Connection` discards unsent data.
- A reader lives no longer than its session (`ReadingAhead` aborts on drop), so a failed store write gives back
  its frame bytes.
- **Finish, then read out what the client still sends** (`finished_with_nothing_unread`): a socket closed with
  bytes unread resets, and Windows and macOS then drop what the client had not read, so a guest turned out lost
  its `RoomEnded` and rejoined.
- **A `Hello` within 10 s or nothing**, one deadline from accept across upgrade, stream and first frame. A wrong
  version, token or full space is a `Refused` frame. `Hello`, `Share` and `View` are taken at
  `PROTOCOL_VERSION` or `INCARNATION_VERSION`; `Heads` and `Room` at `PROTOCOL_VERSION`.

### Catch-up, presence and notices

- **Catch-up is snapshot then records past the cursor**, snapshot frames naming the `through` already sent until
  the last, so a device cut off rereads it whole; records in frames of at most 256 or 4 MiB, a device's own as
  seqs without blobs.
- **Each frame is read through `Store::catch_up` under one lock**, which answers the snapshot wherever what was
  sent lies behind it, so a compaction between frames never skips records; `Compacted` is told only once caught
  up. Each `Append` anywhere tells every session to send past what it sent, so ordering needs no notice order.
- **Presence is the connections** (`hub.rs`): join tells `Arrived`, leave `Left`, a reconnect replaces the old
  session, `--devices` (16) at once.
- **Every queued notice is charged to the session's backlog.** `Punched`/`Relayed` past
  `RELAY_BACKLOG_BYTES_AT_MOST` are dropped; others past `NOTICE_BACKLOG_BYTES_AT_MOST` queue `FellBehind`,
  ending the session so the device catches up rather than the server holding what it will not read.
- **A punch goes only to a device online in the space**, with the observed address and sealed candidates. A web
  socket device has `0.0.0.0:0`, which the asked device skips.

## Shared spaces (`shared-playlists.md`)

A shared playlist is one more space whose token is a write capability.

- **`Share` is `Hello` for a shared space**: it also carries the viewer token's digest, and a space it makes
  spends `--shared-spaces-per-address-per-day` (50), not the personal 5, so a reset behind a NAT cannot fail
  halfway.
- **A space with a viewer refuses `Hello`** (`Store::is_shared`), so the two budgets stay apart.
- **A `Share` session does only what a shared list asks** (`SpaceKind::Shared`): read, append, compact, close,
  `Bye`. No presence, and `Relaying`, `Relay` and `Punch` end it. Otherwise a script naming a viewer token it
  never uses could spend the larger budget on personal sync.
- **`View` is one read and no seat**: welcome, snapshot, records, any `Closed`. It joins no hub, touches the
  space (so a followed list is not swept).
- **`Heads` asks after up to `HEADS_ASKED_AT_MOST` (256) spaces** on one connection; a space whose token does not
  fit is left out.
- **`Close` is first come, kept apart from the log, and weighed as an append is** (`SpaceFull` past the caps).
  Compaction cannot reach it (a removed member could otherwise compact away the word that moves everyone). A
  second `Close` is answered with the first, to its sender alone. Then `Append`, `Compact` and every staging
  step answer `Closed`.

## Listening parties (`rooms.rs`, `party.md`)

A room lives in memory only: nothing is stored and a restart ends every party.

### Seats

- The first frame `Room` makes or joins one. A host token makes the room and only it is host from then; a guest
  finds `NoSuchRoom` until it exists. A committed room id is made only by its host token (`Token`).
- **A guest naming the host's `DeviceId` is refused `Token`**, so the host's seat is never taken without the token.
- **A guest's place is bound to its own secret** (`seat`, optional on `Room`; the digest of the first seat kept
  for the room's life): another seat or none under that id is `Token`, the same seat replaces its stale session.
- **A guest without a seat (older build)** cannot be replaced while its session lives (`Busy`, which an old
  client retries, where `Token` would turn it away), but once it leaves its id is takeable. A server predating
  the field refuses the longer frame, read as `ServerTooOld`.
- `SEATS_BOUND_AT_MOST` places a room, `SEATS_BOUND_FROM_ONE_ADDRESS_AT_MOST` from one address (`guard.rs`'s
  notion of address), so one link holder cannot take them all. The host and returning guests are never refused
  by either, and no place is evicted.

### The star

- **The server enforces it, so nobody forges the host**: a host's `RoomSay` reaches all or one named member, a
  guest's reaches the host. `RoomKick` and `Close` are the host's.
- **A `Room` with the host token while a host is present moves the host**, and the old session stays a member
  (how a party handed on keeps its old host). A replaced session is told no `RoomLeft`, so a guest taking over is
  never heard leaving.
- **A turned-out guest stays out for the room's life** (`Rooms::kick`, `TURNED_OUT_AT_MOST`), answered
  `RoomEnded` on each try.
- **A host gone is waited for** (`host_back_within`, 30 s), each wait tied to its own `Absence`, so one the host
  returned from does nothing during a later drop.
- Each member's frames count against `--frames-per-minute`, `Limits::room_bytes_per_second` bounds what is said,
  `ROOM_BACKLOG_BYTES_AT_MOST` what is unread; `--rooms`, `--room-members` and `--rooms-per-address-per-day`
  bound the rest. `RoomPing` is answered with this server's monotonic clock.

### The room relay

- **A room relays QUIC between host and guest, and between two guests only once the one reached has sent toward
  the other** (`Rooms::relay`, as NAT lets an answer in only after a packet out), so a member reaches no guest
  that has not chosen to talk to it. A serving guest opens with an empty datagram.
- `Relaying` marks a reader and is answered `RoomRelaying` (unless `--relay-bytes-per-second` is 0). Datagrams
  are weighed in the sender's relay bucket, not the room's rate, bounded unread for the target. The server keeps
  nothing and holds no key.
- A party's punch is a sealed `RoomSay` like any word; the server adds no observed address.

## Limits

`--record-bytes` (`LARGEST_RECORD`, 256 KiB, `TooLarge`), `--space-bytes` (64 MiB, `SpaceFull`),
`--frames-per-minute` (240 a connection, `TooFast`), `--frame-bytes` (256 MiB, `Busy`). Errors are typed; a
session's failure is a debug line.

There is no account to tie a space to, so the limits keep a script from filling the store (`guard.rs`,
`Store::limited`):

- **Per address** (IPv6 `/64` as one, mapped IPv4 as itself): `--connections-per-address` (64),
  `--attempts-per-minute` (30), `--spaces-per-address-per-day` (5 new spaces). Over the first two the
  connection is dropped before a byte is read.
- **Per prefix too**: IPv6 `/56` and IPv4 `/24` get four times the address's allowance, `/48` eight times,
  counted against all or none, so one routed prefix cannot fill `--connections`, `--spaces` or `--rooms`.
- **Everyone**: `--connections` (2 048), `--spaces` (10 000, `Busy`), `--total-bytes` (16 GiB, `SpaceFull`).
- **QUIC proves the address first** (a retry for an unvalidated `Incoming`), so a spoofed source spends nothing.
- A web socket's address is the proxy's header where trusted, else the peer's. The table holds at most 100 000,
  evicts the least recently seen idle addresses, and lives in memory.

## The hifi-api gateway (`keys.rs`, `gateway.rs`)

`--config <TOML>` with `[hifi]` (`listen`, `upstream`, `keys` as SHA-256 hex digests) opens an HTTPS gateway on
TCP (same certificate) before a hifi-api the operator runs on loopback. No table is off; no or bad key is a
startup error. `resonate-server --hifi-key` mints a secret and prints its digest: the file holds no secret.

- **Everyone without a listed key is turned away alike** (401 before method or route), so a stranger learns no
  routes.
- **A listed key reaches three routes**: `GET /search/`, `GET`/`DELETE /playback/requests/<id>` (forwarded) and
  `GET /file/?id=<digits>`; else 404 or 405. `/track/` is not one (its manifest names TIDAL's CDN).
- **The secret stops at the gateway**: forwarded as HTTP/1.0 with target and `Host` only, answers bounded at
  1 MiB. A silent or unreadable upstream is 502. One request per connection.
- **A seat (64) is taken only after the key check**, else 503 with `Retry-After`. Before it, connections are
  strangers in their own pool (256, 16 per address), given `REQUEST_WITHIN` for handshake and head, and dropped
  past the pool. A loopback peer (the tunnel) is not counted per address.
- **The server downloads and the client is only sent the file**: `/file/` runs `HifiApi::track` (`resonate-tidal`,
  `providers.md`) and streams the FLAC. **One download at a time** (`DOWNLOADS_AT_ONCE`, else 503), the turn held
  until the last upstream read ends and released before the channel end drops. At most 1 GiB, 60 s per write. A
  failure after the head drops the connection, so a short body is never taken for a whole file.

## The relay (`hub.rs`, `relay.rs`)

A device that sent `Relaying` can be handed `Relayed` frames, passed only from another device of the same space,
nothing kept (sealed QUIC, `sync.md`). It is not a record and does not count toward `--frames-per-minute`;
instead:

- **`--relay-bytes-per-second` (2 MiB) per device** (`relay::Bucket`); the excess is dropped, not refused, and
  QUIC slows. Each datagram weighs at least `A_RELAYED_DATAGRAM_WEIGHS_AT_LEAST`, so empty ones spend too. 0
  relays nothing.
- **A target holds at most `RELAY_BACKLOG_BYTES_AT_MOST` (256 KiB) unread.** A `Relaying` from a replaced session
  does not count.

## What the gateway keeps (`cache.rs`, `searches.rs`, `ranges.rs`)

The key check comes first, so neither changes who is admitted.

- **Tracks on disk** (`--cache`, `--cache-bytes` 2 GiB; 0 or none keeps none). Looked up before and after taking
  the download turn. A miss is teed into `<id>.<pid>.part` under `writer::Held`, renamed only after a clean end
  (matching `Content-Length`, starting `fLaC`), so a short or foreign body is never kept. LRU by mtime; a
  restart sweeps stale stagings (`writer_of`).
- **The directory never exceeds its limit** (each chunk reserves before writing; one track at most half).
- **A client leaving does not stop a fill**, so its resume finds the file.
- **`Range`**: one range is `206` (from the cache by seek, from a download by reading past), past the end `416`;
  several or malformed ranges, or an unknown length, are answered whole (`resonate_fetch::Ranged` reads on).
- **Searches in memory** (`--search-minutes`, 10; 0 off), `200`s only, at most 8 MiB oldest out, never
  `/playback/requests/`.

## The web socket listener (`web.rs`, `serve_web`)

QUIC cannot cross a proxy carrying only HTTP, so `[web]` (`listen`, optional `forwarded_by`) also takes the same
frames over WebSocket (`Outgoing`/`Incoming` hide which). Same sessions, limits, store and hub. No table is off.

- **Plain TCP, no TLS**: behind Cloudflare Tunnel or a TLS-terminating proxy; bind to loopback. Devices use
  `wss://`.
- **`forwarded_by = "CF-Connecting-IP"`** makes the counted address the header's first, dropping a connection
  without one. **Trusted only from a loopback peer** (`header_trusted_from`), so no client chooses the address
  its limits count; a non-loopback `listen` with it is warned. Left out, the proxy's address is counted: set it.
- At most 256 upgrades in flight; the server pings every 30 s and drops a reader silent 90 s.
- Both ends disable Nagle, since a party's clock is read over it.

### Pages

- **A plain `GET` of `/s/` or `/p/` is a static page** (`pages.rs`) handing its URL fragment to `resonate://`;
  the fragment never reaches the server. The request is peeked, then read out before closing (an unread close
  resets, which Mac and iPhone read as no page). `assetlinks.json` answers only with
  `[web] android_certificates`.
- The script keeps only letters, digits and hyphens before `?`, `&` or `#`, so a link cannot name another code or
  server.
- **A shared list's page reads the list in the browser** (`shared_list.js`): it derives keys with WebCrypto,
  sends one `View` to the host it came from, opens records with its own ChaCha20-Poly1305, inflates and folds as
  `SharedList` does. The code never leaves the page. `PROTOCOL_VERSION`, `LARGEST_OPENED` and the row caps are
  written into the script by the server.
- **A page runs only scripts its CSP names by hash** (`script_hashes`, from scripts without the words, so no word
  changes a hash; never `'unsafe-inline'`, `connect-src 'self'`, `frame-ancestors 'none'`), so the read key stays
  out of reach of a future HTML sink. The page's words are `pages.ftl`'s, passed as an escaped JSON block
  (`in_json`).
- Tests run the served script under Node (`RESONATE_SERVER_PAGES_TESTS`) and a headless Firefox over Marionette
  that reads the console for policy violations (`RESONATE_SERVER_FIREFOX_TESTS`; skipped under a snap Firefox).
  The pages name `data:,` as icon so Firefox asks for no `/favicon.ico`.

## Deployment

- **The hosted server is one hostname behind one tunnel** (`resonate.tecnio.dev`, `RESONATE_HOST`).
  `cloudflared` sends `^/(search|playback|file)/` to the gateway's TLS listener (`originServerName` the host, so
  the chain is verified) and everything else to the web listener on loopback. No inbound port is open.
- `packaging/server/resonate-server.service`: `DynamicUser`, `StateDirectory`, `CAP_NET_BIND_SERVICE` for UDP
  443; `resonate-server.env` sets `LISTEN`, `RUST_LOG`, `SERVER_ARGS`. The log is coloured only on a terminal
  (`logs_in_colour`, honouring `NO_COLOR`). SIGINT/SIGTERM close the endpoint and wait idle. The directory also
  holds the Arch and Fedora recipes (`packaging.md`).

### Renewing the certificate

- **SIGHUP reads chain and key again; a pair that does not hold is refused and the working one stays**
  (`credentials.rs`: `Credentials::reload`, `ResolvesServerCert` behind a lock), so both TLS listeners use the
  new pair at the next handshake with no session dropped. A resumed session shows no chain.
- **The unit hands the pair over itself, never as systemd credentials**: `LoadCredential=` copies once at start
  and `RefreshOnReload=` (systemd 260) is newer than the distributions served.
- `hand-over-credentials.sh` runs as root (`+`) on `ExecStartPre=` and `ExecReload=`, copying
  `/etc/resonate-server/fullchain.pem` and `privkey.pem` into `/run/resonate-server-credentials`.
- **Root never writes inside a folder the server may change** (a planted link would turn the hand-over into a
  root write): the folder is root's under `/run`, `0750`, group of the dynamic user, files `0440`, staged and
  renamed, under `umask 077`. A failed copy fails the reload and sends no signal. `ExecStopPost=` runs it with
  `withdraw`, removing the key from `/run`.
- `RESONATE_SERVER_CREDENTIALS_FROM`, `_RUNTIME_DIRECTORY` and `_CREDENTIALS_TO` move the folders for tests.
- **After a renewal the operator runs `systemctl reload resonate-server`** (certbot's `--deploy-hook`). A restart
  fails on a bad pair, so it is no way to renew.
