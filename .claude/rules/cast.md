---
paths:
  - "crates/resonate-cast/**"
  - "crates/resonate/src/rendering.rs"
---

# Google Cast receivers

`resonate-cast` plays to a Google Cast receiver on the local network (a Chromecast, a Chromecast
Audio, a Nest or Home speaker, a speaker group, a TV with Cast built in): it finds one over mDNS,
speaks Cast v2 to it and has the Default Media Receiver load an address the player serves. It
reaches core, `resonate-audio` and `resonate-upnp` alone (the `layering` job's `only` line, and a
`check` that its normal edges hold no PipeWire, gpui, `ureq`, serde or `serde_json`) and is reached
by the binary and `resonate-mobile` alone (the job's loop over `cargo tree -i`); the engine and
codec are dev-dependencies, for the end-to-end tests.

## One more sink kind beside UPnP's

- **A receiver is a sink, never a zone kind, for the reasons a UPnP renderer is** (`upnp.md`'s *A
  renderer is a sink, not a zone kind*): the engine's queue, gapless handover, DSP, ring, volume
  and position stay on the far side of `Backend`, and a zone binds a receiver as it binds any
  device. `Casting` implements `resonate-upnp`'s `Neighbours`, the seam `Beside` composes, so the
  binary's backend is `Beside::over(pipewire, upnp).and(cast)` and both kinds share one sink
  stream, survey and opener.
- **Ids from `RECEIVER_IDS_FROM` (`0xE000_0000`) up to UPnP's `0xF000_0000`** (`Casting::owns`),
  above any PipeWire global and apart from the renderers'. The node name is `cast:` and the
  receiver's mDNS `id` (`CAST_NODES`, `Device::node_name`), so a `sink` key or `--sink` names one
  across runs; where the receiver was given by address and the browse has not heard it, the id is
  not known and the name is the address's (*A receiver may be given by its address or its name*). Its `SinkInfo` is `is_hardware`, never default, `Plugged::Unsaid`, with
  `HardwareVolume::Always` and the volume read at discovery (`RECEIVER_STATUS`'s `volume.level`).
- **The stream reuses UPnP's, unchanged**: `resonate-upnp`'s `Server` (one per `Casting`) offers a
  `Feed` under a token address, and the feed is the same paced live FLAC, encoded bit for bit from
  the ring, pulled no faster than the wall clock and forgiving a stalled reader's debt. That is why
  the crate reaches `resonate-upnp`: the paced feed and its FLAC encoder are the hard part and
  belong to no protocol. The address handed over is the one the system routes toward the receiver
  (`Server::address_toward`).
- **What a receiver takes is fixed, not asked**: Cast has no protocol-info call, and the Default
  Media Receiver's published support is FLAC up to 96 kHz and 24 bits. `Device::carriage` is
  `Wrapping::Flac` at 44.1, 48, 88.2 and 96 kHz, S16 and S24, stereo alone; the engine resamples
  above and folds surround down, as for a UPnP renderer that states nothing, unless the receiver
  was tried.
- **A receiver tried is offered what it played.** `Casting::learn(sink)` (and `Casting::learn_at`
  taking a `TrialPace` for tests; the binary's
  `sinks --learn SINK`, the settings pane's *Learn what it plays*, a phone's *What renderers play*)
  launches the Default Media Receiver once and tries each `Trial` as UPnP's does (`upnp.md`'s *A
  renderer tried*), each a FLAC `Silence` stream loaded under the title `a_format_tried` (S24; 48 kHz
  for the first channel trials, 96 kHz for the second; a trial waiting on those it goes beyond,
  `Trial::is_wanting_in`). A refused `LOAD` is `Unplayed::Refused`; then `GET_STATUS`
  every `TRIAL_ASKED_EVERY` for at most `TRIAL_LASTS_AT_MOST`: an entry `IDLE` with `idleReason`
  `ERROR` is `Unplayed::Errored` at once, and it played once the feed was pulled
  `PULLED_AT_LEAST`, its `playerState` is not known to be other than `PLAYING` and its
  `currentTime` moved `CLOCK_MOVED_AT_LEAST` (the same `Signals`). Each trial ends with a media
  `STOP` and the token withdrawn. The trials run under the receiver's lane (`Lanes::idle`), so one a
  stream holds is `Error::InUse`. What played is kept under the receiver's node name in the
  casting's `Learnt`, looked up under both names a receiver answers to (`cast:` and its id,
  `cast:at-` and its address), and `Device::carriage` grows by it: the learnt rates as a stereo
  shape and each surround layout up to the rate it played at, beside the stated stereo FLAC
  (`with_the_rates_played`, `with_the_surround_played`; `upnp.md`), so `allowed_rates` is the union
  of the shapes' rates. `Casting::teach(Learnt)` hands it the `formats-learnt-for` setting,
  re-describing and announcing `SinkChange::Reformatted` for each receiver whose formats moved.

## Finding

- **mDNS browse of `_googlecast._tcp.local.`** (`CAST_SERVICE`) through `mdns-sd`, its own daemon
  thread and a `resonate-cast-browse` thread taking its events. A resolved record is a receiver
  where its TXT `id` is 1 to 64 letters, digits or dashes and its `ca` capabilities, where stated,
  hold audio out (bit `0x04`); it is named by `fn`, else `md`, else the id. **A record is unproved
  until its receiver answers**: an address is tried only while the receivers held and the
  addresses tried and not yet proved (`unproved`) are together fewer than `RECEIVERS_AT_MOST` (64),
  and an address tried is not tried again for `UNPROVED_FOR` (5 min) unless it answered, so a host
  announcing records without end, each unroutable and costing the serial browse its deadline,
  is tried 64 times at most, not once a record (`Known::named` is held to the same count; a
  record at the address and id of a receiver held only refreshes it and is not tried). Its
  addresses are read with their scope (`socket_of`: an IPv6 link-local address keeps its
  interface, so a receiver answering only there is reached through it) and refused at loopback,
  the unspecified or a multicast address, port 0, or link-local with no scope (`Admitting`); of
  what is left the IPv4 address is preferred (`preferred`) and the record's port kept (a group
  answers on a port of its own). A record removed (`ServiceRemoved`, or its TTL run out) removes
  the sink. A record seen again at the same address is not reached again.
  **The browse thread sleeps** on one `flume::Selector` over the stop channel and the daemon's
  events, with the time to the next `ADDRESSES_TRIED_AGAIN_EVERY` round as its only timeout, so
  with no receiver in sight it wakes once a minute at most and a stop or a gone daemon ends it at
  once (`a_browse_hearing_nothing_stays_asleep_and_stops_at_once_when_told`,
  `a_browse_whose_stop_is_dropped_ends_at_once`).
- **A record is reached before it is listed** (`Device::reached`): a TLS connection and a receiver
  `GET_STATUS`, which reads the volume and proves it speaks Cast; one that fails is left out. The
  certificate the receiver presented is kept on the `Device` (`Presented`) as what it answers as.
- **A held receiver keeps its address until the new one answers as it.** A record naming the id
  of a receiver held at another address is tried like any (and counted), and the sink moves there
  only where the new address presents the same certificate (`Device::answers_as`) or the held
  address no longer answers Cast at all (a receiver renumbered while its certificate rotated);
  otherwise the record is passed over and the sink stays where it was, so a forged record cannot
  carry a stream off a receiver that is still there. A receiver given by address never moves
  (`Elsewhere::moves_to`). A move is told `SinkChange::Reformatted` under the same `SinkId`.
- **`Finding::Listed` reaches a fixed list instead of browsing**, which is how the tests name a
  receiver on the loopback without multicast. `Finding::BonjourOnLoopback` browses as
  `Finding::Bonjour` does but admits a loopback record, which is how the mDNS test reaches its fake;
  nothing a record says selects it, and the binary and the phones browse with `Bonjour`. `Searching::within` (2 s) is how long
  `FirstSearch::Awaited` collects records before `Casting::start` answers.
- **A receiver may be given by its address or its name** (`Casting::locate(impl Into<Given>)`,
  `unlocate`, `located`; the binary's `cast-at`). `Given` is `Address(SocketAddr)` or `Named { host:
  Host, port }`: `Given::parse` takes an IP, `ip:port`, `[v6]`, `[v6]:port`, a host name or
  `host:port` (port 8009 when none), a host being 1 to 253 bytes of letters, digits, `-` and `_` in
  labels of at most 63, lowercased, whose last label is not all digits (so `192.168.1.300` is
  refused rather than looked up) and anything else `None`. **A name is resolved when it is reached,
  never when it is held** (`Given::resolve`, `Host::resolve`): `to_socket_addrs` on the
  `resonate-cast-browse` thread, the IPv4 answer preferred, and, only under `Finding::Bonjour`
  and for a name ending in `.local`, a short-lived `ServiceDaemon::resolve_hostname` (3 s) where
  the system resolver lacks mDNS; a name nothing resolves is `Error::Resolve { host, source }`,
  logged at debug and tried again with the next round. `locate` on a casting already reaching
  spawns a `resonate-cast-resolve` thread for a name (an address is reached on the caller's
  thread, as before), so no window, audio or UI thread blocks on a resolver. The address a name
  last resolved to is kept (`Located::resolved`) and is what counts as held; a name that moves
  drops the receiver at its old address unless another given or the browse holds it, and
  reaches the new one. The mDNS `id` is not on the wire (`GET_STATUS` does not carry it), so a
  receiver reached by address is first named by where it is, `CastId::at` (`at-192-168-1-20-8009`,
  so the sink `cast:at-192-168-1-20-8009`) and `Found::at` titles it with the IP.
  `Casting::look_at_addresses` starts the stream server and a `resonate-cast-browse` thread with
  no daemon, which reaches every held given at once and again every `ADDRESSES_TRIED_AGAIN_EVERY`
  (60 s), so a receiver powered off then appears when it is on and a name is looked up again; a
  held given is never dropped for being quiet. `look` on such a casting starts the browse beside
  it, `stop_browsing` stops the browse and drops the receivers only it heard (or rests where
  nothing is held), `is_looking` is the browse and `is_reaching` either.
- **One receiver, one sink, named by its mDNS id once heard.** An address is skipped where a
  receiver is already held at it. A record the browse resolves (or a `Finding::Listed` one) at the
  address of a receiver reached by address, whatever name the record gives, **renames that sink
  to `cast:<id>` under the same `SinkId`** (`Shared::relabel`, `Device::renamed`, told as
  `SinkChange::Reformatted`; the title becomes the record's `fn`), so a `sink` key naming the
  mDNS id finds it while the address is held, and the `SinkInfo` keeps the address's name in
  `aliases` for as long as the address is held (`Casting::sinks`, `Device::address_node_name`),
  so a stored `cast:at-...` still finds it (`SinkInfo::is_named`, `audio.md`). Which sinks were
  reached by address is `Known::addressed`, and the browse's record names (`Known::named`, a
  fullname to a `CastId`; a `Listed` receiver is named by its id) say which are heard. A record
  removed from the browse **keeps** an addressed receiver's name and its alias while the address
  is held (nothing is told; a name that went to a window's binding must not be lost to a browse
  that fell quiet) and removes any other; forgetting the address removes a receiver only the address
  held (`forget_at`: addressed and not heard) and leaves one the browse hears, its alias gone.
  A browse that stops keeps the name it gave. A receiver the browse listed first and an address
  names later is one sink under the id. Locks and turns key by address (`Lanes`, the volume
  links), not by id, so a rename does not split a receiver's lane. The browse's record is not
  asked again to prove the rename: the address was reached already. **A name stored elsewhere by
  node name follows the alias** (`audio.md`, `eq.md`): the engine resolves an equaliser binding
  through every name the sink answers to, and the window carries a binding, an own curve and a
  measurer stored under `cast:at-...` to `cast:<id>` once the sink is listed so. The rename lasts as long
  as the address is held, past the browse hearing the record or stopping, so a binding stored under
  `cast:<id>` keeps finding the receiver; a record heard again under the same id is the same name
  and sink, told nothing.
  (`a_receiver_given_by_address_is_reached_without_a_browse_and_named_by_where_it_is`,
  `a_receiver_given_by_host_name_is_resolved_reached_and_named_by_where_it_is`,
  `a_host_name_given_to_a_reaching_casting_is_resolved_off_the_callers_thread_and_forgetting_it_removes_the_receiver`,
  `a_receiver_given_by_address_and_then_heard_by_the_browse_is_named_by_its_mdns_id_under_the_same_sink`,
  `an_address_given_to_a_receiver_already_listed_makes_no_second_sink`,
  `a_casting_that_stops_browsing_keeps_the_receivers_given_by_address_and_drops_the_rest`,
  and in `casting.rs` `a_receiver_the_browse_stops_hearing_keeps_the_name_it_was_given_while_its_address_is_held`,
  `a_receiver_the_browse_stopped_hearing_is_heard_again_under_the_same_name_and_sink`,
  `a_receiver_the_browse_stopped_hearing_goes_with_its_address`,
  `a_receiver_only_the_browse_held_goes_when_the_browse_stops_hearing_it`).
  No Cast receiver has been addressed so (`BLOCKED.md`'s Cast entry).
- **`Casting` rests like `Network`**: `resting` spawns no threads (`resonate-cast-turns` starts
  lazily on the first volume or mute turn via `Shared::send_turn`);
  `look` starts the stream server once, the daemon and the browse thread; `rest` stops browsing,
  shuts the daemon down and forgets every receiver, each told `SinkChange::Removed`.

## The wire, hand-written

- **TLS to the receiver's port (8009 for a device) over rustls on `ring`, with TLS 1.2 kept for
  older receivers.** A receiver presents a self-signed certificate of its own, so the chain is not
  checked (`TheReceiversOwn`), only the handshake's signature against the certificate offered.
  The TLS hides the stream's address and the commands from a passive listener; it proves nothing
  about who answers, since Cast's own device authentication (`deviceauth`, a challenge signed by
  Google's chain) is optional for a sender and not spoken. The certificate is kept only to tell
  the same receiver at a new address (*A held receiver keeps its address*).
- **The handshake has one deadline**: `HANDSHAKEN_WITHIN` (5 s) bounds the TCP connect (itself at
  most `CONNECTED_WITHIN`, 3 s) and the whole TLS handshake, each read and write given only the time
  left (`Deadlined`), so a peer trickling a byte every few seconds cannot hold the browse thread,
  the volume thread or an open past it.
- **A `CastMessage` is protobuf, written and read by hand** (`frame.rs`): a four-byte big-endian
  length, then `protocol_version` `CASTV2_1_0`, `source_id`, `destination_id`, `namespace`,
  `payload_type` and `payload_utf8` (or `payload_binary`); unknown fields are stepped over, a
  message over `MESSAGE_BYTES_AT_MOST` (64 KiB) ends the link, and one this side would send over
  it is refused before it is written (`Error::TooLongToSend`), since a receiver drops such a frame. No protobuf crate: seven fields do
  not earn a code generator.
- **The payloads are JSON, written and read by hand** (`json.rs`, depth at most 32), because the
  binary without `online` must not link `serde_json` (`refuse_headless`), and receivers are wanted
  there as UPnP renderers are.
- **A `Link` is one TLS connection and two threads that sleep until there is something to do.**
  The rustls `ClientConnection` is shared behind a mutex and the socket is cloned, so the
  `resonate-cast-link` thread (`Reader`) blocks in `read` on the socket with no wake of its own
  (its read timeout is `SILENT_AT_MOST`, the receiver silent that long ends the link), feeds what it
  read to the connection under the lock and takes the messages out, and the
  `resonate-cast-link-writer` thread (`Writer`) blocks on the outgoing channel, the reader's
  exit and the next `PINGED_EVERY` ping, so an idle link wakes once in five seconds and a message
  told is written at once. Each ends the other through the socket (`shutdown`) or the channel
  (the reader dropping its end wakes the writer, the writer shutting the socket unblocks the
  reader), so closing a link or a receiver hanging up ends both threads at once
  (`a_link_dropped_closes_its_connection_at_once_though_nothing_was_said`,
  `a_link_whose_receiver_hangs_up_is_dead_at_once_and_an_ask_is_closed`). The lock is held for a
  record's processing and a write, never across the blocking read. It `CONNECT`s to
  `receiver-0` as `sender-0` with `userAgent` `resonate` and nothing else identifying
  the listener, `PING`s every 5 s, answers the receiver's `PING` with `PONG`, and counts the
  receiver gone after `SILENT_AT_MOST` (16 s) with nothing heard or a `CLOSE` from `receiver-0`.
  An ask carries a fresh `requestId` and waits for the answer bearing it (`ANSWERED_WITHIN`, 5 s;
  `LAUNCH` and `LOAD` 20 s); an answer of a refusing type (`LAUNCH_ERROR`, `LOAD_FAILED`,
  `LOAD_CANCELLED`, `INVALID_REQUEST`, `INVALID_PLAYER_STATE`) is `Error::Refused`. Anything said
  unasked goes to the link's `told` queue, bounded and dropping when full.

## A stream

- **`Neighbours::open` connects, nothing more**: the spec must be one the carriage carries
  (`FormatRefused` otherwise, before any connection), a `Link` is opened (so an unreachable
  receiver fails the open), the feed is offered and the stream answers with `FormatChanged`
  already told and `Downstream::Seconds`, so a seek, pause or change of what is rendered is
  handled as for a UPnP renderer (`upnp.md`'s *Past the renderer's buffer*). Its commands go to
  its own `resonate-cast-stream` thread.
- **The first `SetActive(true)` launches and loads**: a receiver `GET_STATUS` takes the Default
  Media Receiver (`CC1AD845`) where it already runs, else `LAUNCH` starts it; the stream connects
  to its `transportId` and sends a media `LOAD` with the address as `contentId`, `audio/flac`,
  `streamType` `LIVE`, `MusicTrackMediaMetadata` (type 3) and `autoplay`. The load waits for its play, so the feed is already pulled when the receiver fetches.
  Loading at open instead would have the receiver fetch a feed nobody pulls and wait on it.
  Later `SetActive(true)` is `PLAY`, `SetActive(false)` `PAUSE` (heard at once; the receiver
  resumes its own buffer and the ring continues it), both naming the `mediaSessionId` the load
  answered.
- **What the screen shows is the request's**: `title` its media name, `artist` and `albumName` its
  `StreamRequest::shown` (the file's tags; a key the file says nothing for is left out), and
  `images: [{url}]` where it carries a cover. Each text is cut on a letter to `TEXT_BYTES_AT_MOST`
  (1 KiB) as written, escapes counted (`Json::text_within`), so tags of megabytes still load.
- **The cover is served by the stream's own `Server` under a token of its own**
  (`Server::offer_cover`, `OfferedCover`), withdrawn with the stream's (`Offer::withdrawn`), so no
  path of the listener's disk is ever named. It is read on a `resonate-cover` thread begun as the
  stream opens, never on the callback or the engine thread, and `play` waits for it at most
  `COVER_WAITED_FOR` (1 s) once the receiver is launched: a song found to carry no picture names no
  image, and one still being read is named all the same, its fetch answered once the read ends
  (`404` where it finds nothing;
  `a_cover_slow_to_be_read_is_offered_before_it_is_rather_than_waited_for`,
  `a_slow_cover_seam_never_delays_a_song_playing_on_a_receiver`). The picture comes through
  `Sources`'s `Covers` seam (`audio.md`) in the order the app itself shows a song's cover: what the
  catalog holds (`Library::covers` on the desktop — fetched art, an album's kept picture or a vault
  cover decoded out of JXL through `Vault::picture` — and `Catalog::pictured` on the phones), then
  the file's own embedded picture (`probe_cover_art`), then a picture beside the file in the
  album's folder (`FolderCovers`), with no network request; it is JPEG, PNG, GIF, WebP or BMP, the
  formats a receiver draws (`CoverKind` can say no other, so a JXL is never sent), and at most
  `COVER_BYTES_AT_MOST` (8 MiB), a larger one being left out
  (`a_song_without_its_own_picture_is_loaded_with_a_fetched_folder_or_vault_cover_from_the_seam`).
- **One stream carries several songs, and the screen keeps the one it began with.** Rows of one
  format play on gaplessly into the same FLAC stream, and the media protocol has no message by
  which a sender changes a loaded item's metadata: only a new `LOAD` does, which drops the
  receiver's buffer and is heard as a gap. So the title, artist, album and cover change only where
  a new stream is opened (a skip, a seek, a format change, an equaliser change's restart), and a
  song reached without a gap plays under its predecessor's.
- **One stream steers a receiver at a time** (`Lanes`, one lane per receiver id, as UPnP's
  `Holders`): a new stream takes the lane at open, and a stream no longer holding it sends nothing
  and reports no failure. A lane is an atomic holding the owning stream's number, weighed before
  a call and never held through one, so a stream taking over never waits on a slow `LAUNCH` or
  `LOAD`; `play` weighs it again between the launch and the load and stops without loading when
  it has lost it (`a_stream_taking_a_receiver_over_does_not_wait_for_a_call_the_old_one_is_making`). A new `LOAD` replaces what the receiver plays, dropping its buffer, so no
  `STOP` is needed before it; a stream closing while it holds the lane sends media `STOP` for its
  own session. The receiver application is never stopped, so the next stream needs no launch.
  The token and the lane are an `Offer`, as UPnP's: dropped without its `Watch` having run (the
  thread failing to start) it still closes the feed, withdraws the token and lets go of the lane
  (`a_stream_whose_thread_cannot_start_withdraws_its_offer_and_frees_its_receiver`).
- **The receiver's clock is read**: every `STATUS_ASKED_EVERY` (2 s, so as not to
  poll needlessly) while streaming, a media `GET_STATUS`'s `currentTime` (fractional seconds, through `Duration::try_from_secs_f64`, so an oversized figure is no reading) against the frames served is the delay
  published through `Feed::heard_through` as `PositionRead::Exact` (a point, even on a whole
  second, never the whole-second span a UPnP renderer's `RelTime` may be, `upnp.md`;
  `a_position_a_receiver_says_on_a_whole_second_is_read_as_exact`); `STATUS_FAILURES_AT_MOST` (6)
  unanswered in a row is the receiver gone: after about 12 s where each ask is answered at once
  with nothing readable, and about 32 s where the link lives and `GET_STATUS` is never answered,
  each ask waiting out `ANSWERED_WITHIN` (5 s) and the next following at once. A receiver that
  says nothing at all is gone sooner, its link ending after `SILENT_AT_MOST`. The same
  `MEDIA_STATUS` arriving unasked is read the same way.
- **A drain is told once**: after `Drain` the feed marks the end, and `Drained` is sent when the
  receiver reports the session `IDLE` with `idleReason` `FINISHED`, or `currentTime` within
  `HEARD_WITHIN` (250 ms) of the end, or the session gone once the feed has ended. The session
  `IDLE` for any other reason, a `CLOSE` from its transport, a dead link or a refused `LOAD` is
  the stream failed (`StreamEvent::Refused` for a refused launch, load or play), so the engine
  waits for the device as for any sink gone.
- **The volume is always the receiver's**: `SET_VOLUME` with `volume.level` (the `Volume` as is)
  or `volume.muted` on the `resonate-cast-turns` thread, which keeps a `Link` per receiver and
  sends only the last of the turns queued for each, so a dragged slider costs one round trip per
  wake, not one per step. A link unused for `TURNING_LINKS_KEPT_FOR` (30 s) is closed, its thread
  ending with it, and the next turn opens one again
  (`a_link_that_turned_a_receiver_is_closed_once_idle_and_opened_again_for_the_next_turn`,
  `Casting::resting_keeping_turning_links_for`).

## In the binary

`rendering::Rendering` holds both kinds (`Kinds`): the `renderers` key, `sinks --renderers` and a
sink named `upnp:` or `cast:` (`names_a_renderer`) look for both, the two first searches run side
by side, and the settings pane's one switch looks or rests for both. Each kind that started is
kept: `Kinds` holds an `Option` for each, so a Cast that cannot start leaves UPnP listed and the
other way round, and no rendering at all only where neither did
(`upnp_renderers_are_still_listed_when_cast_cannot_start`,
`cast_receivers_are_kept_when_upnp_cannot_start_and_nothing_started_is_no_rendering`). `sinks` lists receivers with
*the network* as what drives them.

## On the phones

`resonate-mobile` holds one `Casting` beside its one `Network` (`rendering::Kinds`, resting from the
start, `Searching::on_the_network`), and `output::beside` composes them exactly as the binary does,
`Beside::over(oboe or remote_io, upnp).and(cast)`, so a receiver is one more sink to every zone
with the queue, handover, DSP, clock and volume it has on the desktop, and is shown the song as
the desktop shows it. A receiver is listed in the
zones sheet beside the renderers: `renderers()` answers a `NetworkRenderer` per renderer and per
receiver, its `kind` (`RendererKind::Upnp` or `Cast`) telling them apart, and a receiver's `node`
is its current `cast:` name (`Casting::sinks`), its `host` the address it is reached at.
`select_zone_renderer` takes either kind, and a node that is an alias of a listed receiver (a zone
kept on `cast:at-...` once the browse has named it) is kept under its current name.

- **`look_for_renderers(on)` is one switch for both searches**: SSDP and the mDNS browse, each
  started or stopped (`stop_multicasting`, `stop_browsing`) and each failing apart
  (`RendererSearch`, `ReceiverSearch`; the second is attempted whichever the first answered).
  Android holds the `MulticastLock` it holds for SSDP across the browse, mDNS being multicast too.
- **A receiver by address or name** (`add_receiver_address`, `remove_receiver_address`,
  `receiver_addresses`) is `Casting::locate` with `Given::parse` (`ReceiverAddress` where the text
  is neither an address nor a name), starting `look_at_addresses` when nothing reaches yet, so no
  mDNS is needed; a receiver that could not be reached stays held, and the call answers
  `ReceiverUnreached` once a casting is reaching (the first address is reached on the thread
  `look_at_addresses` starts, as a renderer's is). Each phone keeps the list (`receiver-addresses`) beside `renderer-addresses`
  and adds it again at start, and the zones sheet has an *Add a receiver by address* row beside
  *Add a renderer by address* (`mobile.md`'s *Zones*).
- **What a receiver plays is tried from the same sheet** (`upnp.md`'s *What a renderer plays is
  tried and kept on the phones too*): `learn_what_renderer_plays` asks the casting where the node is
  a receiver's, and the map kept teaches both kinds.
- **An iPhone signed for free browses nothing**: the mDNS browse is multicast from the library's own
  socket, which needs `com.apple.developer.networking.multicast`, so only the address route works
  there, as for a renderer (`ios.md`, `BLOCKED.md`). The browse's failure is logged and the
  addresses are still reached.

## Proof

`crates/resonate-cast/tests/receiver.rs` runs a fake receiver on loopback: TLS under an `rcgen`
certificate, framing and JSON written in the test apart from the crate's, a `PING` sent at each
connection, the receiver and media namespaces answered as the Default Media Receiver does, and the
loaded address fetched and recorded, its playing time counted on the wall clock and reported
`IDLE`/`FINISHED` once the fetch has ended. It holds a listed receiver reached and offered as a
stereo FLAC sink up to 96 kHz with its volume (`a_receiver_listed_is_reached_and_offered_as_a_sink`),
the asks in order, the `LOAD`'s fields, the fetched FLAC decoding to the samples poured, a drain
told, a pause, the volume and the mute turned, the receiver's ping answered and a stop on close
(`a_stream_to_a_receiver_launches_it_loads_flac_by_address_and_is_paused_drained_and_stopped_its_pings_answered`), a
song loaded with its artist, album and cover, the cover fetched while the stream holds and gone once
it closes (`a_song_is_loaded_with_its_artist_album_and_cover_which_is_served_until_the_stream_closes`),
one with no tags and no picture, or too large a picture, loaded with its title alone
(`an_untagged_song_is_loaded_with_its_title_alone`), a tagged file played through a `Player` loaded
with what it carries
(`a_song_played_through_the_engine_is_loaded_with_the_tags_and_the_cover_its_file_carries`), a
title, artist and album of a mebibyte loaded cut (`a_title_of_a_mebibyte_is_loaded_cut_on_a_letter`), a
refused load told as refused, a rate the receiver cannot take refused before it is reached, a song
played through a real `Player` arriving bit for bit, a pause and a volume change reaching it within
400 ms and the song resuming bit for bit, and a seek loading a fresh address within 400 ms that
carries the song from where it landed without launching again. Learning holds a receiver that
plays everything learnt to play all eight trials, launched once and stopped after each, told
`Reformatted` and then sent 192 kHz and six-channel FLAC that decode bit for bit
(`learning_what_a_receiver_plays_offers_exactly_what_played_and_it_is_then_sent_high_rate_flac_and_six_channels_bit_for_bit`),
one that goes `IDLE`/`ERROR` on a shape it cannot decode learnt to play none of it
(`a_receiver_that_fails_what_it_cannot_decode_is_learnt_to_play_none_of_it`), one refusing the
load learnt the same (`a_receiver_that_refuses_the_load_is_learnt_to_play_none_of_it`), and one a
stream holds untried while teaching offers and takes back at once
(`a_receiver_a_stream_holds_is_not_tried_and_teaching_what_was_learnt_offers_it_at_once`). A receiver given by a host name is resolved and reached (`localhost` and the fake's port),
listed under its address's name, added and forgotten with its name, and a name nothing resolves lists
nothing and is kept; a receiver given by address and then heard by the browse is renamed under its
own sink id with the address's name as an alias, told `Reformatted`, and stays listed under its id when
the address is forgotten. A record naming a held receiver's id at an address answering as another
leaves the sink where it was
(`a_record_naming_a_held_receiver_at_an_address_answering_as_another_leaves_the_sink_where_it_was`),
one answering with the receiver's own certificate moves it, told `Reformatted`
(`a_held_receiver_moves_to_a_new_address_answering_as_it_and_is_told_reformatted`), as does one
whose held address no longer answers
(`a_held_receiver_that_no_longer_answers_moves_to_the_address_its_record_names_now`). A record advertised through a
second `mdns-sd` daemon is browsed, reached and listed, and removed once withdrawn
(`a_receiver_advertised_over_mdns_is_found_and_gone_once_withdrawn`, skipped where that daemon
cannot resolve its own record, which is a host with no multicast). The unit tests hold the protobuf
bytes, an outgoing message too long refused, the JSON reader's escapes, surrogates and depth limit,
a text cut within its written bound, the mDNS record's reading (loopback, port 0 and an unscoped
link-local address refused, a scoped one kept), an attempt counted within the cap
(`an_attempt_counts_within_the_cap_until_it_is_proved_and_is_not_made_again_meanwhile`), the rule
a held receiver moves by, a handshake trickled or silent given up within its deadline
(`a_peer_trickling_its_handshake_a_byte_at_a_time_is_given_up_within_the_deadline`,
`a_peer_that_says_nothing_is_given_up_within_the_deadline`) and the media status entries. The phones' side is proved on the host in
`crates/resonate-mobile/src/rendering.rs` (`a_receiver_given_by_address_is_held_with_no_search_and_forgotten`,
`a_receiver_address_that_is_neither_an_address_nor_a_name_is_refused_and_a_name_is_held`,
`one_switch_looks_for_renderers_and_receivers_and_turning_it_off_keeps_the_addresses`), the stream
itself by this crate's fake. No real receiver has been played to, from a desktop or a phone
(`docs/BLOCKED.md`).
