---
paths:
  - "crates/resonate-upnp/**"
  - "crates/resonate/src/rendering.rs"
  - "crates/resonate/src/offering.rs"
  - "crates/resonate/src/zoning.rs"
  - "crates/resonate-ui/src/views/settings/output.rs"
  - "crates/resonate-mobile/src/rendering.rs"
  - "crates/resonate-mobile/src/offering.rs"
  - "crates/resonate-mobile/src/output/mod.rs"
---

# Network renderers (UPnP AV)

`resonate-upnp` plays to a UPnP AV / DLNA MediaRenderer on the local network, offers the catalog as a
MediaServer, and browses other media servers. It reaches core and `resonate-audio` alone (the `layering`
job), so a build without `online` still has it; the engine is a dev-dependency for the end-to-end test.

## A renderer is a sink, not a zone kind

- **`Beside` is a `Backend` wrapping another and adding network sinks**, each kind a `Neighbours`:
  UPnP's `Network`, Cast's `Casting` (`cast.md`). A request goes to whichever owns its target.
  Renderer ids start at `RENDERER_IDS_FROM` (`0xF000_0000`; Cast's sit below, from `0xE000_0000`), above any
  PipeWire global, and `sink_id_of` keeps WASAPI's and Core Audio's hashed ids below both, so local outputs
  reach their own backend even while discovery rests.
- **Sink changes arrive on one channel**, through a forwarder thread per subscription, ended and joined when
  its `Beside` is dropped or shut down.
- **A survey failing in the wrapped backend fails whole.** Answering renderers alone made a lost graph
  look like a list whose first sink was a renderer, which the engine then chose.
- **Why a backend, not a zone driven by URL:** the queue, gapless, DSP, ring, volume and position all
  live behind `Backend`, so a renderer keeps them and a zone binds it like any device (`--sink`, the device
  list). The cost is the renderer's own buffer and clock (*Past the renderer's buffer*).
- **Why not the untouched file:** `Backend::open` is handed the ring's PCM, and everything naming what plays
  (queue, row boundaries, position, sleep) is the engine's reading of that ring. Handing the renderer the
  file's address would play it beside the engine, which would pull a ring nobody hears, and gapless, the
  equaliser and zone handover would silently stop. A `BitPerfect` plan still reaches it bit for bit.
- A renderer's node name is `upnp:` plus its UDN (`RENDERER_NODES`, `NodeName::names_a_upnp_renderer`, both
  in `resonate-audio` so the window can tell one without this crate), stable across runs for a `sink` key.
  It is never the default sink, and has hardware volume where it offers one, read at discovery.

## Finding and describing

- **SSDP `M-SEARCH` for `MediaRenderer:1`**, sent twice to `239.255.255.250:1900`, TTL two, `MX` one to five
  seconds. An answer is taken only where its `LOCATION` is the IP it came from, never a hostname or another
  machine, since it is fetched and its controls posted to.
- **One host cannot fill a round**: `LOCATIONS_PER_SENDER_AT_MOST` (4), `LOCATIONS_AT_MOST` (128).
- An ICMP port unreachable surfaces on the next receive as `ConnectionRefused` (Linux) or `ConnectionReset`
  (Windows). Both are passed over and the round keeps listening.
- **A round is bounded**: `DESCRIBED_FROM_A_SEARCH_AT_MOST` (32) devices, none once `RENDERERS_AT_MOST` (64)
  are held, all within `DESCRIBING_A_ROUND_TAKES_AT_MOST` (10 s). Each exchange gets what is left of the
  round's deadline; a device not reached waits for the next round while a held one is still seen. Renderers
  given by address are outside the count bounds.
- **Locking:** a round holds `Shared::exchanging` (one at a time) and takes `Shared::round` only to settle, so
  describing never happens under the state lock and `rest`, `stop_multicasting`, `vouch` and `teach` never
  wait on a silent device. Those take the lock through `Shared::changing`, which counts a change; a round
  whose count moved while it ran drops what it found.
- **The description is read but not trusted.** `URLBase` (else the description's address) joins every
  `controlURL`. One naming another host is not taken (`Located::is_on_host_of`, port free), so SOAP posts,
  carrying the stream token and song titles, never go elsewhere. A control character or space in an address
  is `UnreadableAddress` (header injection into the hand-written request). `friendlyName` and `UDN` are
  stripped of control characters and cut at 256 bytes on a letter. XML through `roxmltree`, no DTD,
  `NODES_AT_MOST`; answers capped at `ANSWER_BYTES_AT_MOST` (1 MiB).

### What it takes decides how it is fed

- `ConnectionManager`'s `GetProtocolInfo` `Sink` gives `Carriage`s, in preference order: `audio/flac` S16 and
  S24 at 44.1 to 96 kHz where no `rate=` is stated, else at the stated rates however high; `audio/wav` (and
  its spellings) S16 and S24 to 192 kHz; `audio/L16` S16 at its listed rates, else 44.1 and 48 kHz. None of
  the three is `Error::TakesNoCarriage` and the device is not listed. No ConnectionManager, or one that will
  not answer: WAVE.
- **Each `protocolInfo` entry is read whole**, its rates paired with its own `channels=` and never crossed
  with another entry's, so 96 kHz stereo beside 48 kHz six-channel never plans 96 kHz six-channel.
- **Rates and channels are offered only where stated, never guessed**, since a refused stream fails the
  sink. A wrapping naming no channels is stereo alone and the engine's matrix folds down. The ring's channel
  order is already FLAC's and WAVE's mask order.
- FLAC wins wherever it carries what WAVE would (`Renderer::carriage_for`). **A WAVE-only renderer is sent
  uncompressed WAVE by design**: sending it the file itself would be a second path with none of the engine.

### A renderer vouched for

- The `flac-above-96k-for` setting names renderers; `vouch` offers FLAC at 44.1 to 192 kHz to those whose
  entry states no rate. Stated rates, channels, WAVE and L16 are untouched.
- Call `vouch` before `look`; later it re-describes the renderers that moved and announces
  `SinkChange::Reformatted`. A stream already open keeps its formats.
- **Why a listener's word and not a try during playback:** a renderer that cannot decode a rate usually
  accepts `Play` and sits silent, which no protocol answer tells from a pause, and a sink's formats are fixed
  before any stream. Try-and-fall-back would put silence before the listener.
- No hardware has confirmed which renderers decode the rate; the proof is a fake renderer.

### A renderer tried is offered what it played

- `Network::learn` (`sinks --learn`, the pane, the phones) sends silence in each `Trial`: 192, 176.4, 384 and
  352.8 kHz stereo FLAC, then 5.1 and 7.1 at 48 and, where stated, 96 kHz. A trial is `Untried` where one it
  builds on did not play (`Trial::wants`).
- **Played means** the feed was fetched and pulled `PULLED_AT_LEAST` (2 s), the transport is not known to
  have stopped, and `RelTime` moved `CLOCK_MOVED_AT_LEAST` (1 s) where reported at all, within
  `TRIAL_LASTS_AT_MOST` (10 s). `ERROR_OCCURRED` or a SOAP fault fails at once. A renderer is given
  `SETTLED_BETWEEN_TRIALS` (500 ms) after each `Stop`. `TrialPace` lets tests tighten these.
- **What played joins the stated shapes as shapes of its own, never as a product with them** (a `Carriage`
  keeps `said` and `played`): high rates in stereo only, surround only up to the rate it played at. Nothing
  stated or vouched is taken away.
- Kept in `formats-learnt-for` and taught back with `teach`, which applies at once as `vouch` does. Trials
  run under the renderer's lane: one a stream holds is `InUse`, and a stream opened meanwhile ends the
  learning the same way.

### A `Network` may rest, and addresses

- `Network::resting` binds and spawns nothing; `look` starts, `rest` forgets every renderer. So the
  window holds one from the start and switches it.
- **Searching and reaching addresses are apart**: `look_at_addresses` sends no multicast;
  `stop_multicasting` drops only what the search alone heard.
- **A renderer may be given by its description's address** (`locate`), for networks dropping multicast
  and an iPhone without the entitlement. It is held through rest and missed searches, and admitted as a
  found one is, so both ways give one sink. `locate` reports why it failed but keeps the address for the
  next round. An unsendable search is only a warning where an address is held. A multi-homed renderer is
  not re-described each round, and one that moved and moved back is followed (`Held::aliases`).
- Searched every `Searching::every` (60 s); missing `SEARCHES_MISSED_BEFORE_GONE` (2) rounds removes it.
  `FirstSearch::Awaited` puts a sink named at start in the first survey.

## HTTP, both ways, hand-written over `httparse`

- Plain HTTP/1.1, no TLS and no `ureq`, which a build without `online` must not carry. `Connection: close`,
  `User-Agent: resonate`.
- **One deadline covers a whole exchange** (`ANSWERED_WITHIN`, 3 s), each connect, write and read given only
  what is left, so a dripping answer cannot hold a round. Heads stop at `HEAD_BYTES_AT_MOST` (16 KiB), bodies
  at 1 MiB, an endless close-delimited one included.
- SOAP escapes every argument; a `500` is `Error::Fault` with the UPnP code.

## The stream

- **The renderer pulls a live FLAC, WAVE or L16 served from the ring.** `Server`, `Feed`, `Carriage` are
  public for Cast. One `Server` per `Network`, each stream under an unguessable token.
- **The accept loop reads heads itself under `mio`** and spawns a thread only for a head naming a stream:
  `HEADS_AT_MOST` (32) waiting, 8 per address, `HEAD_ENDS_WITHIN` (5 s), `FETCHES_AT_MOST` (16, then 503). So
  a host cannot hold threads by connecting. **A `HEAD` is no fetch** and never supersedes a `GET`.
- The DIDL item carries title, artist, album and cover, texts cut at `TOLD_BYTES_AT_MOST` and rid of what XML
  cannot hold. The cover is served under its own token, read once off the engine thread through the `Covers`
  seam (`audio.md`), answered within `PICTURE_WRITTEN_WITHIN`. A gapless next song keeps the first item.
- **A `Feed` pulls no faster than the wall clock**: pulling at network speed would drain the ring and write
  underrun silence into the music. Where the renderer blocks, the debt past one quantum is forgiven, so its
  clock governs.
- **A second fetch takes over only once its head is written and its peer is still there** (renderers sniff an
  address first). A zero-byte peek is either a closed peer or a half-close; the head already sent draws a
  reset from a closed one, awaited `RESET_AWAITED` (250 ms). The takeover resets the served count and starts
  from frame zero. Inactive, nothing is pulled.
- WAVE sizes are near `u32::MAX`; above two channels the header is `WAVE_FORMAT_EXTENSIBLE`; S24 is three
  bytes on the wire (`Words::Packed`); L16 is big-endian.
- **FLAC is encoded live** (`flac::Live` over `flacenc`, unknown total, no MD5, fixed blocks of 4096 up to
  48 kHz, 8192 above). Each fetch is a stream of its own. `served` counts written frames only, which the
  renderer's clock is read against; drain flushes the short block.
- **FLAC above 96 kHz is patched after encoding**: flacenc refuses that STREAMINFO, so the stream is built at
  96 kHz and the real rate written into STREAMINFO and each frame header, redoing CRC-8 and CRC-16
  (`name_the_rate_in_the_frame`).
- **Commands run on the stream's own `resonate-upnp-stream` thread**, never the engine's. `Pause` only once
  played (a stopped renderer faults it). A refused `Play` is `Refused`; other failures `Failed`.
- **The renderer's clock is read, not assumed**: `GetPositionInfo` every `POSITION_ASKED_EVERY` (2 s),
  published as the stream's `GraphTime`, which position, the heard frame and drain read. An unrepresentable
  figure is no reading, never a panic. `POSITION_FAILURES_AT_MOST` (6) in a row is the renderer gone.
- **A whole-second `RelTime` is a span, not a point**, since most renderers truncate. Spans are intersected
  across readings and the middle published, so lyrics are within a fraction of a second, not up to one late.
  A fractional time (and every Cast `currentTime`) is exact. A span missing the kept one starts over (seek,
  rebuffer), and a new fetch forgets it.
- A drain closes the answer; `Drained` is told once `RelTime` is within a second of it, else the engine's
  wall clock.
- No reshape: a new format is a new address.

## Past the renderer's buffer

- A renderer's stream declares `Downstream::Seconds`, so (`audio.md`) a seek while playing rebinds on a
  fresh stream, a pause stands down with no fade, and a change of what is rendered restarts the stream.
  A discard, fade or splice in the ring would only be heard after the buffer.
- **An equaliser, ReplayGain, levelling or listening-test change restarts once, after
  `DOWNSTREAM_RESTARTED_AFTER_QUIET_FOR` (300 ms)** (`Engine::retune_heard_past_the_buffer`), and only where
  the plan would render differently. The usual ring change is made too, so a non-seekable track still gets it
  eventually. A slider drag restarts once. A rebind or track change in between cancels the owed restart; a
  pending row boundary delays it. Volume never restarts.
- **Each stream takes the renderer's `Lane`** (one per UDN): open sends `Stop` if another held it, and only
  the holder plays, pauses, asks or stops, so a retiring stream cannot touch its successor. The token and lane
  are an `Offer` let go on every path, a failed open included.
- A pause is the renderer's `Pause`; the ring resumes frame for frame.
- **Volume is always the renderer's** (`HardwareVolume::Always`), sent on `resonate-upnp-turns` so the slider
  never waits on the network; the stream stays at unity.

## OpenHome

- Where OpenHome's `Volume` service is listed it is used over RenderingControl: it is the player's own
  volume, in steps of `VolumeMax` (100 where unanswered).
- **`Playlist` is deliberately unused**: the engine owns the queue and the renderer gets one endless address,
  so it gains nothing, and using it would empty or litter the listener's playlist and switch its source. A
  player offering AVTransport maps onto it anyway, and an OpenHome-only device is not found by the search.
  `Product` is not asked; a sleeping renderer just refuses `Play`.

## In the binary

- `rendering::Rendering` holds one `Network` and one `Casting`, and `Rendering::player` builds every `Player`,
  zones included. **Nothing is multicast unasked**: search
  needs the `renderers` key, `sinks --renderers`, or a named renderer sink. Addresses alone
  (`renderers-at`, `sinks --renderer-at`) multicast nothing, and Cast's mDNS never starts for them.
- The window always holds one, resting, so the pane switches it; switching off keeps addressed ones.
  `sinks --renderer-at` adds an address for one run.
- A run that searches because of a named renderer waits for the first search, so the sink is there to open.

## The catalog offered on the network

MediaServer:1 with ContentDirectory:1 and ConnectionManager:1. A control point plays each song's **file as
it is**: nothing is transcoded and the engine plays no part, except cuts (*A cut served as WAVE*).

- **`Catalog` is the seam**, since the crate may not see the library. `None` is a missing row, a
  `Failure` (logged) a SOAP `501`. The crate owns the tree: Artists, Albums, Songs, Playlists under `0`.
- ContentDirectory requests are read with `roxmltree`, no DTD, `NODES_ASKED_AT_MOST` (1 000). A control body
  needs a `Content-Length` of at most `BODY_BYTES_AT_MOST` (64 KiB) and arrives within `BODY_READ_WITHIN`.
- **Only a regular file is served**, opened with no link followed and no blocking, its kind read from the
  handle, so a FIFO or symlink in a track's place is 404. A cut's file and sheet are held to the same
  (`RegularFiles`).
- **An object id is the server's own spelling, read back strictly** (`Object::read`): fixed words or
  `kind-N`. No request path or name reaches the catalog. Rows' own ids, so a kept id still resolves.
- **Browse** answers DIDL-Lite in catalog order (Filter and SortCriteria ignored), bounded by
  `BROWSED_AT_MOST` (500). An unknown `size` is left out, never `0` (a control point reads that as an empty
  file). `DLNA.ORG_CI` is `0` for an untouched file, `1` for a cut's WAVE. Text is escaped and control
  characters dropped. **Nothing writes**: every other action is 401.
- **What is served is the file by its row**, one `Range` span, with `contentFeatures.dlna.org` and
  `transferMode.dlna.org`, which some renderers require.
- **Answers are written within a whole deadline** (`WRITTEN_WITHIN`, 5 s), never one per write, so a
  trickling reader cannot hold a slot. A song's body is paced by the renderer, each 64 KiB piece given
  `A_LISTENER_WAITS_AT_MOST` (120 s) since a paused one stops reading.
- The friendly name is the typed `offer-name` (`ServerName`, folded and cut) else *Resonate*; **the host
  and listener names are never read**. The root's title is the same. A rename is re-announced.

### Search

- `SearchCriteria` is parsed by hand into a typed `Query`, never panicking, bounded at 4 KiB, 16 brackets
  deep and 64 relations. What cannot be read, an ordering operator, another property, or a query the catalog
  calls `Unanswered` is error 708, never a wrong answer.
- A class or missing property is settled per kind before asking. Every container is searchable within
  what it holds (`Within`); results come kind by kind, with the parent `BrowseMetadata` gives.

### Eventing

- UPnP's error codes are part of the wire: an unknown object is 701, a song's children or a search under it
  710, an unknown connection id 706, a bad subscription 412, a `SID` beside `NT` or `CALLBACK` 400.
- GENA on `/event/<service>`. **A callback is taken only at the subscriber's own IP on the local
  network** (never a name), so the server sends nothing a request could aim elsewhere. Timeout held between
  60 and 1 800 s; `SUBSCRIBERS_AT_MOST` (32), 8 per address.
- The events thread reads `revision` every second and tells `SystemUpdateID` at most every 2 s a subscriber.
  A `NOTIFY` not answered 2xx within `TOLD_WITHIN` (2 s) drops it. **Each telling has its own thread** so a
  hung subscriber holds back no other; one being told keeps what changed meanwhile.
- The revision is `Library::catalog_revision`, and music-filter changes move it too.
- **`ContainerUpdateIDs` covers containers a control point browsed** (`watched.rs`, `WATCHED_AT_MOST` 64),
  detected by hashing what each lists: it may name needlessly, never miss (one larger than a page is named at
  every change). Whether a subscriber is due is asked at one instant for both the due and the awaiting check,
  else it is told a revision whose containers were not compared.

### The doorway and SSDP

- `door.rs` serves both servers. **One address holds no more than its share**: a quarter of the waiting heads
  on either server, and half the media server's 16 answers, since a control point that asks for 16 songs and
  reads none would otherwise leave everyone else `503`.
- A request is bounded before it is read further: a SOAP body past the limit is 413, one with no length 411,
  a method on the wrong address 405.
- The media server admits only neighbours (`neighbours::is_a_neighbour`) and **only a `Host` that is the
  literal address the request arrived at** (421 otherwise, 400 if missing from HTTP/1.1), which stops DNS
  rebinding from a browser. The stream server admits any address (a renderer may use a global IPv6) and relies
  on its token.
- The accept loop ends only with its server: a per-connection error is skipped, a resource error (`EMFILE`)
  retried off the poll timeout, never a sleep, so waiting heads are still read.
- SSDP announcing shares port 1900 (`SO_REUSEADDR`), so another UPnP stack keeps its own. It answers only
  neighbours' searches, `ANSWERS_A_SECOND_AT_MOST` (100), a quarter per sender; sends `alive` every 600 s
  (`max-age` 1800) and `byebye` on drop.
- **A readiness is read until `WouldBlock` and nothing else ends it**: `mio` on Windows re-arms only then,
  and an ICMP bounce there shows up as `WSAECONNRESET`, which would leave the announcer deaf. One bad datagram
  never ends the loop.
- The UDN is kept across runs in the private data folder (`media-server-udn`).

### In the binary

- `offering.rs`'s `Shelves` fills `Catalog` over `Library`. Big shelves page by key with remembered
  cursors; **a playlist is counted and paged in SQL, never loaded**.
- **What is counted is what is served**: every shelf and search query asks `TrackQuery::servable`, so
  `TotalMatches`, `childCount` and rows agree.
- A search becomes the library's own `Search`, so folding matches the search box. **A `contains` word
  needs `LETTERS_BEGUN_AT_LEAST` letters**, as a one-letter prefix ranks the whole catalog.
- **The server takes at most half the library's reader pool** (`ReaderShare`), each call waiting at most
  `A_TURN_IS_AWAITED_AT_MOST` (5 s), so a burst of searches leaves the window readers.
- `share-catalog-on-network` runs it in the window, `resonate offer` headless.

### A cut served as WAVE

- A cue cut is no byte range, so it is decoded behind the `Pcm` seam and served by `AsWave`, ranges
  included. **The length is fixed at open**: short decodes are padded with silence, long ones cut.
- **Announced size and body come from one spec** (`waved`). A file that now decodes differently from its
  row is 404, never converted to fit. A cut of unknown duration is not offered. Phones have no cue
  sheets.

The crate's fuzz target `read_what_a_network_says` covers searches, request and GENA heads, paths, ids,
ranges, criteria and SOAP.

## Media servers on the network, browsed

The ContentDirectory client. Nothing here knows the provider seam: `resonate-dlna` (`providers.md`'s
*A media server on the network played in place*) builds on it.

- **A server may name another of its own addresses**, unlike a renderer (a NAS on two networks, Docker):
  only a neighbour address, never unspecified, multicast or broadcast, loopback only from loopback. A public
  address is dropped, so one spoofed answer cannot aim requests off the network.
- **It is described at the sender's address first**, and taken where the UDN matches the `USN`; at the
  `LOCATION` only if the answer named a UDN and the description agrees. So nothing is posted to an
  address that is not the device that answered.
- `MediaServers` runs a round **only when asked** (no thread, nothing multicast unasked), 32 described a
  round and 64 held, within 10 s; missing two rounds removes one; `server(udn)` re-finds a queued server
  wherever it now answers.
- **Browse is paged**, following `NumberReturned` and `TotalMatches` (a short or absent figure is allowed
  for), stopping at 5 000 entries or `PAGES_AT_MOST` (25). Each call has 10 s, since a NAS is slow.
- **DIDL-Lite is read, never trusted** (`listing.rs`): no DTD, bounded text, audio items only. **A `res`
  or art address is taken only on the server's own addresses**; another one is admitted only after its
  description names the same UDN (`Addresses::admit`, bounded). The original is preferred over a
  `DLNA.ORG_CI=1` transcode.
- **A song is fetched as stored by range** (`Fetched`, `Accept-Encoding: identity`): a `206` must start
  where asked; a `200` skips to the offset up to 64 MiB; chunked bodies declare no length, so seeking reads
  through; an answer ending early (a server capping each `206`) is asked again from there, a bounded number of
  times with no progress. A read is silent at most `SILENT_AT_MOST` (15 s). An address off the server's hosts
  is refused.
- Fuzzed by the `dlna` target (`read_a_listing`), seeds in MiniDLNA's, Plex's and Jellyfin's shapes.
  `tests/browsed.rs` and `tests/elsewhere.rs` browse over loopback.

## On the phones

`resonate-mobile` holds one `Network` beside a `Casting` per player, and every zone's engine is `Beside`
over Oboe or RemoteIO, so a renderer behaves as on the desktop. One `Network` means `Zones::send` sees one
sink and refuses a second zone a bit-perfect hold (`audio.md`).

- The boundary (`mobile.md`'s *Zones*): `look_for_renderers`, `renderers`, `select_zone_renderer` (which
  refuses an unlisted node); the chosen node and name are kept with the zone. **Nothing searches unasked**,
  except a zone kept on a renderer, which the engine follows once the search finds it.
- **Multicast:** Android holds a `MulticastLock` while searching. A free-signed iPhone cannot multicast
  (`ios.md`), so *Add a renderer by address* reaches renderers with no search (`look_at_addresses`, no
  *Find renderers* switch needed). Kotlin and Swift keep the list (`renderer-addresses`) and add it at start.
- **What a renderer plays is tried and kept on the phones too**: `learn_what_renderer_plays` (blocking,
  a worker's), kept in `renderers_learnt` (step 35, `RENDERERS_KEEP_WHAT_THEY_PLAYED`) and taught to
  both kinds again at start; `renderers_learnt` and `forget_what_renderer_plays` manage it.

### The phone's MediaServer

The same `MediaServer`, on only when the listener asks.

- `offering.rs`'s `Shelves` reads the phone's document catalog and its search index (built once a revision
  and shared with the boundary), never `Library`, so the tree is the phone's own grouping.
- Only granted documents naming an `AudioKind` are offered or counted, in every shelf and count; an album or
  artist holding none is left off. Playlists are counted and paged in SQL, never loaded, and one naming a
  song twice pages every row it counts.
- **Bytes come through the engine's `Sources`**, so a document is opened by the front end's descriptor,
  never a path. Albums and artists have no rows, so their ids are a hash of the grouping key; a
  collision leaves the second out.
- Search is answered in memory with the desktop's rules, including the two-letter minimum, under its own
  `ReaderShare`.
- `share_catalog_on_network` and `name_catalog_on_network` (the desktop's `share-catalog-on-network` and
  `offer-name`, both kept under those names); a running server restarts under a new name. The port is the
  system's choice each start. Android holds its own `MulticastLock`, since an `M-SEARCH` arrives multicast. **A free-signed iPhone serves but is not found.**

## Proof

- `crates/resonate-upnp/tests/renderer.rs` drives a fake renderer on loopback with a `Profile` (protocol
  info, OpenHome, faults, stalls, oversized answers) through a real `Player`: bit-exact FLAC and WAVE, seek,
  pause, restart, learning, vouching and addresses. FLAC is also decoded by the `flac` tool where installed,
  which checks the patched CRCs. `resonate-mobile`'s `rendering.rs` proves the boundary the same way.
- Tests never reach the network (`Searching::to`, loopback `heard_on` and `told`). Those needing a second
  address use `127.0.0.2` (`ANOTHER_LOOPBACK`) and skip where the machine lacks it, as a Mac does.
