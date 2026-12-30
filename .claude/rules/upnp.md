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

`resonate-upnp` plays to a UPnP AV / DLNA MediaRenderer on the local network (a streamer, an
amplifier, upmpdcli in front of an OpenHome player): it finds one, describes it, offers it a stream
and steers it. It also offers the catalog to the network as a MediaServer (*The catalog offered on
the network*), and browses another's (*Media servers on the network, browsed*). It reaches core and `resonate-audio` alone (the `layering` job's `only` line, and a
`check` that its normal edges hold no PipeWire, gpui, `ureq`, serde, rustls or `rusqlite`); the
engine is a dev-dependency, for the end-to-end test.

## A renderer is a sink, not a zone kind

- **`Beside` is a `resonate-audio::Backend` that wraps another and adds network sinks to it,** each
  kind a `Neighbours` (`owns`, `sinks`, `subscribe`, `open`, `turn_volume`, `turn_mute`):
  UPnP's `Network` and Cast's `Casting` (`cast.md`), composed as
  `Beside::over(inner, network).and(casting)`. Its surveyor answers the wrapped backend's sinks
  and then every neighbour's; its opener and volume send a request whose `target` a neighbour
  owns (`Network::owns`: ids from `RENDERER_IDS_FROM`, `0xF000_0000`, above any PipeWire global;
  Cast's sit below, from `0xE000_0000`) to that neighbour and the rest to the wrapped one.
  `resonate-audio` defines both boundaries. `sink_id_of` keeps WASAPI and Core Audio's hashed
  ids below both ranges so that local outputs reach their own backend even while discovery rests
  (`windows_outputs_reach_the_local_graph_beside_network_renderers`). Sink changes from all
  arrive on one channel (a `resonate-upnp-sinks` thread selecting over them, one a subscription,
  each ended and joined when its `Beside` is dropped or shut down, or at the next change after its
  receiver is dropped: `no_forwarder_outlives_the_backend_whose_sinks_it_told_of`,
  `a_forwarder_whose_receiver_is_dropped_ends_with_the_next_change`). A
  survey failing in the wrapped backend fails whole, renderers and all: answering the renderers
  alone made a lost graph look like a list whose first sink was a renderer, which the engine then
  chose.
- **Why a backend and not a zone driven by URL:** the engine's queue, gapless handover, DSP, ring,
  volume and position all live on the far side of `Backend`, so a renderer as one more sink keeps
  every one of them, and a zone of the window binds one as it binds any device (`Command::SetSink`,
  `--sink`, the settings pane's device list). Handing the renderer the source file's URL instead
  would bypass all of that and give it a timeline of its own. What it costs: the renderer holds its
  own clock and buffer, so whatever is rendered into the ring reaches the ear only after what the
  renderer already holds; a seek, a pause, the volume and a change of what is rendered
  (equaliser, ReplayGain, the listening test) are steered past that buffer (*Past the renderer's
  buffer*).
- **Why not the untouched file:** `Backend::open` is handed an `AudioSource` of the ring's PCM, never
  the file, and everything that names what plays (the queue, the boundary between rows, position,
  sleep, the heard frame) is the engine's reading of that ring. Handing a renderer the file's own
  address where `GetProtocolInfo` lists its format would bit-perfectly play the file, but beside the
  engine rather than through it: the engine would go on pulling a ring nobody hears, and gapless
  rows, the equaliser and the zone handover would silently stop applying. A bit-perfect PCM stream
  reaches a renderer whenever the plan is `BitPerfect`, and where the renderer takes FLAC that PCM is
  encoded on the way out to spare the network (*The stream*), which fits the seam.
- **A renderer's node name is `upnp:` and its UDN** (`RENDERER_NODES`, re-exported from `resonate-audio`; `Renderer::node_name`), so a
  `sink` key or `--sink` names it across runs and replugs as a PipeWire `node.name` does; its
  `SinkInfo` is `is_hardware`, never default, `Plugged::Unsaid`, with `HardwareVolume::Always` where
  it has RenderingControl or OpenHome's `Volume` and the volume read at discovery.

## Finding and describing

- **SSDP `M-SEARCH` for `urn:schemas-upnp-org:device:MediaRenderer:1`**, sent twice to
  `239.255.255.250:1900` with two hops and `MX` the wait in whole seconds (1 to 5); every `200`
  answer whose `ST` names a MediaRenderer gives its `LOCATION` (`ssdp::search`, deduplicated in a set by `Heard`, which keeps at most `LOCATIONS_PER_SENDER_AT_MOST` (4) a sender and `LOCATIONS_AT_MOST` (128) in all, so one host cannot fill the round), taken
  only where that names the IP the answer came from (`Located::is_at`), never a hostname or another
  machine, since the description it points at is fetched and its controls posted to. The
  address searched is `Searching::to`, so tests answer on loopback and nothing reaches the network.
  A search sent where nobody listens comes back as an ICMP port unreachable, which the next receive
  reports as `ConnectionRefused` on Linux and `ConnectionReset` (`WSAECONNRESET`) on Windows; both
  are passed over and the round keeps listening, so a server that left is missed, not a failure.
  **A round describes a bounded number of what it heard** (`room_to_describe`): at most
  `DESCRIBED_FROM_A_SEARCH_AT_MOST` (32) devices a round, each one's failure counted, and none once
  `RENDERERS_AT_MOST` (64) are held; the rest are passed over with a debug line. The renderers the
  listener gave by address are theirs and outside both bounds. Describing is serial, but outside the
  state lock: a round holds `Shared::exchanging` (one round at a time) and takes `Shared::round`
  only to settle its findings, so `rest`, `stop_multicasting`, `vouch` and `teach` never wait out a
  silent renderer. Each of those takes the lock through `Shared::changing`, which counts a change
  when it ends (`Shared::changed`), and a round whose count moved while it ran drops what it found
  rather than listing a renderer the network has since rested or vouched away. The describing is
  bounded as a whole (`Network::resting_describing_within`, `DESCRIBING_A_ROUND_TAKES_AT_MOST`, 10 s):
  every exchange of a description is given what is left of the round's deadline
  (`Renderer::reached_before`, `http::answering_by`), and a device not yet described once it has
  run out waits for the next round, while a held one is still seen
  (`a_round_over_five_silent_renderers_is_over_at_its_deadline_and_lists_none`,
  `resting_and_stopping_multicast_do_not_wait_out_a_round_over_silent_renderers`).
- **The description is read as the device wrote it**: `URLBase` where present, else the description's
  own address, joins every `controlURL` (absolute, rooted or relative to the description's folder:
  `Located::join`); an address or reference holding a control character (a CR or LF would inject headers into the hand-written request line) or a space is `UnreadableAddress` (`an_address_or_a_reference_holding_a_control_character_or_a_space_is_refused`); a `URLBase` or a `controlURL` naming another host than the description's
  (`Located::is_on_host_of`, the port free) is not taken, so no description points the SOAP posts
  (a stream's token and a song's title among them) at another machine or a loopback service; the renderer is the `device` (nested in a `deviceList` or not) whose `deviceType`
  names a MediaRenderer, else the first holding an AVTransport service. Its `friendlyName` and `UDN`
  are cleaned and cut before they are kept (`description::cleaned`: control characters dropped, then
  at most `NAME_BYTES_AT_MOST` and `UDN_BYTES_AT_MOST`, 256 bytes each, cut on a letter; a name
  left empty is the UDN) (`a_name_and_a_udn_are_cleaned_of_control_characters_and_cut_on_a_letter`). XML through `roxmltree`
  with no DTD and `NODES_AT_MOST` nodes; HTTP answers capped at `ANSWER_BYTES_AT_MOST` (1 MiB).
- **What it takes decides how it is fed** (`Carriage`, from `ConnectionManager`'s
  `GetProtocolInfo` `Sink`; a renderer holds a list of them, `Carriage::accepted_by`, in preference
  order): `audio/flac` (or `x-flac`) is `Wrapping::Flac`, S16 and S24 at 44.1 to 96 kHz where the
  protocol info states no rate, else at the rates it states (`rate=`) however high (*The stream*:
  FLAC above 96 kHz; **each `protocolInfo` entry is read whole**, its rates paired with its own
  `channels=` and never crossed with another entry's, so 96 kHz stereo beside 48 kHz six-channel
  plans neither 96 kHz six-channel nor 48 kHz stereo; `Seen` keeps an `Entry` apiece, and
  `merged` joins entries only where one of the two lists is equal, which loses no pair:
  `each_protocol_info_entry_is_read_whole_so_a_rate_is_never_crossed_with_another_entrys_channels`); `audio/wav`
  (or `x-wav`, `wave`, `vnd.wave`) is `Wrapping::Wave`, S16 and S24 at 44.1 to 192 kHz; `audio/L16`
  is `Wrapping::L16` at the rates it lists (44.1 and 48 kHz where none), S16. None of the three is
  `Error::TakesNoCarriage` and the device is not listed. A renderer with no ConnectionManager, or
  one that will not answer it, is offered WAVE. A rate is taken from the protocol info as
  channels are, never guessed: a renderer listing `audio/flac` alone is offered FLAC to 96 kHz and
  the engine resamples what is above to a rate it is offered, a lower-fidelity choice made only
  because the renderer did not say it decodes more, where one that also takes WAVE is sent
  the rate bit for bit as WAVE, and one stating `audio/flac;rate=192000` is sent 192 kHz FLAC.
  The listener can state the rate for a renderer that does not (*A renderer vouched for*). `Renderer::carriage_for(spec)` is the first carriage
  carrying a stream's rate, word and layout, so FLAC wins wherever it can carry what WAVE would,
  and `SinkInfo::formats` is the carriages' formats united.
- **A renderer taking WAVE and not FLAC is sent WAVE, and that is the design.** Its uncompressed
  PCM is about 9 Mbit/s at 24-bit 192 kHz, which a home network carries, and the stream stays the
  engine's: DSP, the equaliser, the gapless handover and the clock all hold. Handing such a
  renderer the untouched file in its own format would be a second path beside the sink seam with
  none of those, so it is not built.
- **A renderer vouched for is offered FLAC at every rate it does not state.** The `flac-above-96k-for`
  setting (`binary.md`) names renderers (`upnp:` and the UDN, as `sinks --renderers` lists them);
  `Network::vouch(Vouched::flac_at_any_rate(..))` hands the crate their UDNs (`Udn::from_node`), and
  `Renderer::reached` reads the protocol info with `FlacUnsaid::AnyRate` for those, so their
  `audio/flac` entry carries 44.1 to 192 kHz as one stating the rates would, and FLAC wins over WAVE
  there (`carriage_for`). It changes nothing else: stated rates stay as stated, channels are still
  only those stated, WAVE and L16 are untouched, and a renderer not named keeps the 96 kHz limit.
  `vouch` is read when a renderer is described, so the binary calls it before `look`; called later it
  describes again each renderer found whose vouching moved (under the round lock, the renderer
  replaced under its sink id) and announces `SinkChange::Reformatted` for it, which has the engine
  survey afresh, so a switch applies at once; a stream already open keeps the formats it opened with
  and a new one takes the new
  (`vouching_for_a_renderer_already_found_offers_it_high_rate_flac_at_once_and_vouching_it_away_takes_it_back`).
  **Why a listener's word and not an attempt during playback:** a
  renderer that cannot decode a rate usually accepts `SetAVTransportURI` and `Play` and then
  stops, errors or sits silent, with nothing a protocol answer distinguishes from a pause, and the
  sink's formats are fixed when it is listed, before any stream; a try-and-fall-back would put
  silence in front of the listener at the first 192 kHz song of every session and need the engine
  to reopen on another format. The test the listener asks for (*A renderer tried*) is the attempt
  made once, on silence, away from playback. The setting is the listener stating what the protocol info does not
  (the same word `rate=` is), visible in the file, and removing the name restores the limit; the
  settings pane's *High-rate FLAC to renderers* group writes it, a switch per renderer, applied at
  once through `resonate-ui`'s `Renderers::vouch` (`RENDERER_NODES` and
  `NodeName::names_a_upnp_renderer` live in `resonate-audio`, so the window tells a renderer's sink
  without reaching this crate). No
  hardware has confirmed which renderers decode the rate: the proof is a fake renderer's, not a
  streamer's.
- **A renderer tried is offered what it played.** `Network::learn(sink)` (the binary's
  `sinks --learn SINK`, the settings pane's *Learn what it plays*, a phone's *What renderers play*)
  tries each `Trial` in turn: `FlacAt192kHz`, `FlacAt176kHz`, `FlacAt384kHz` and `FlacAt352kHz`
  (stereo, in the first FLAC carriage the renderer takes; none, and the rate is `Untried`; 384 and
  352.8 kHz travel through STREAMINFO's rate as 352.8 kHz always did), `SixChannels` and
  `EightChannels` (48 kHz, `SURROUND_TRIED_FIRST_AT`, in the first carriage carrying 48 kHz stereo,
  S24 where it takes S24), then `SixChannelsAt96kHz` and `EightChannelsAt96kHz` (the same carriage,
  only where it states 96 kHz), each `tried_in` a carriage of that one format. A trial waits for the
  ones it goes beyond (`Trial::wants`: 384 kHz on 192, 352.8 on 176.4, 7.1 on 5.1, 5.1 at 96 kHz on
  5.1, 7.1 at 96 kHz on 7.1 and 5.1 at 96 kHz) and is `Untried` where one of them did not play
  (`Trial::is_wanting_in`). A trial is `Silence` through a `Feed` of its own: `SetAVTransportURI`
  under the title `a_format_tried` and `Play` (a SOAP fault on either is `Unplayed::Refused`), then
  `GetPositionInfo` and `GetTransportInfo` every `TRIAL_ASKED_EVERY` (250 ms) for at most
  `TRIAL_LASTS_AT_MOST` (10 s); `TrialPace` (`Network::learn_at`, `Network::resting_with`) lets
  tests tighten those timings while `TrialPace::default` keeps the production durations. It played (`Signals::played`) once the feed was fetched and pulled
  `PULLED_AT_LEAST` (2 s of frames), the transport is not known to have stopped (`PLAYING`, or
  never said), and `RelTime` moved `CLOCK_MOVED_AT_LEAST` (1 s) where the renderer reports it at all;
  `ERROR_OCCURRED` is `Unplayed::Errored` at once, and running out names what was missing
  (`NeverFetched`, `StoppedFetching`, `NotPlaying`, `ClockStill`). Each trial ends with the token
  withdrawn, a `Stop` and `SETTLED_BETWEEN_TRIALS` (500 ms). The trials run under the renderer's lane
  (`Holders::idle`): a renderer a stream holds is `Error::InUse` and is not tried, and a stream
  opened meanwhile takes the lane, ending the learning the same way. What played (`Learning::plays`,
  a `Plays`) is kept under the renderer's node name in the network's `Learnt` and joins the stated
  carriages (`carriage::taught`) as shapes of their own beside what the renderer said, never as a
  product with it: a `Carriage` is the shape it stated (`said`) and the shapes it played (`played`),
  each its rates times its layouts, and `formats` offers each shape as an entry of its own. The rates
  played are a stereo shape of the first FLAC carriage (`with_the_rates_played`), so 384 kHz is
  offered in stereo alone; each surround layout played (`Plays::surround`, the highest rate it played
  at) is a shape of the carriage it was tried in at the stated rates up to that one and that one
  (`with_the_surround_played`, the layouts `layouts_of` names less those stated), so 5.1 learnt at
  48 kHz is never offered at a stated 192 kHz, and 5.1 learnt at 96 kHz is offered at 44.1 to 96 kHz
  alone. A stated or vouched fact is never taken away. `Network::teach(Learnt)` hands the crate what
  the `formats-learnt-for` setting holds (`binary.md`); the binary calls it before `look`, and called
  later it describes again each renderer whose learnt formats moved and announces
  `SinkChange::Reformatted`, as `vouch` does (`taught_again`). Learning applies at once the same way.
- **Channels are offered where the protocol info states them, never guessed.** A `channels=N`
  parameter on any entry of a wrapping (1 to 8) adds that count's layouts (`layouts_of`: the named
  layout and, where the count has a different unnamed one, `Discrete(n)`); a wrapping naming none
  is stereo alone, so a renderer that says nothing about channels is folded down by the engine's
  matrix as before rather than sent six channels it may refuse (a refused stream fails the sink).
  A stereo-only soundbar behind `audio/wav` therefore never sees 5.1, and an AV receiver that
  lists `audio/flac;channels=6` is sent all six. The ring's channel order is the order of the
  layouts' positions, which is both FLAC's order for 1 to 8 channels and ascending
  `WAVE_FORMAT_EXTENSIBLE` mask bits, so no channel is moved on the way out.
- **A `Network` may rest.** `Network::resting` binds nothing, sends nothing and spawns no threads
  (`resonate-upnp-turns` starts lazily on the first volume or mute turn via `Shared::send_turn`);
  `Network::look` starts the stream server once and a
  `resonate-upnp-search` thread, `Network::rest` stops searching and forgets every renderer, each
  told `SinkChange::Removed`. `Network::start` is `resting` and `look` together. So the window can
  hold a network behind every zone's `Beside` from the start and the settings pane switch it.
  **Searching the
  network and reaching addresses are apart**: `Network::look_at_addresses` starts the same thread
  and server with no multicast (`Looking::multicast` false, read by each round through
  `Shared::multicasting`, so a round reaches the held addresses and sends no `M-SEARCH`),
  `look` on such a network turns the search on and runs a round, `stop_multicasting` turns it off
  again, dropping the renderers only the search heard (`retire_unlocated`; a renderer held by an
  address stays, its sink id too) or resting where no address is held, `is_looking` is the search
  alone and `is_reaching` either. `locate` reaches an address at once on a network doing either.
  (`a_network_reaching_addresses_alone_sends_no_search_and_lists_the_renderer_given`,
  `a_network_reaching_addresses_alone_that_is_asked_to_look_searches_the_network_too`,
  `a_network_that_stops_multicasting_keeps_the_renderers_given_by_address_and_drops_the_rest`,
  `a_network_with_no_address_that_stops_multicasting_rests`).
- **A renderer may be given by the address of its description** (`Network::locate(Located)`,
  `unlocate`, `located`): a network that drops multicast, or an iPhone without the multicast
  entitlement, hears no SSDP answer, so the listener types the `Located` the search would have
  yielded. A `Network` holds the set whatever it does: resting keeps it (`rest` forgets the
  renderers, never the addresses), and every round reaches each address its search did not
  already give, through the same `Renderer::reached` (the description fetch, `GetProtocolInfo`,
  the vouch) and the same `Known::admit`, so a renderer found both ways is one sink under one id
  and a known UDN at a new address is replaced as ever. `locate` on a looking network reaches the
  address at once and returns why it could not (`Error::Network`, `Error::NotARenderer`, ...): the
  address stays held and is tried again each round, so a renderer powered off at the time
  appears when it is on. A held address's renderer is never `SEARCHES_MISSED_BEFORE_GONE`'s to
  drop, since the search would not have found it anyway; a renderer is dropped when its address
  is, at once (`unlocate`) unless the search heard it too (`Held::heard`), and an address the
  renderer was described at before it moved (`Held::aliases`) counts as held only while the address
  it is held at now is also asked about in the round (`Known::standing_at`), so a multi-homed
  renderer given by one address and found at another is not described again every round, while
  one that moved from A to B and back to A, heard at A alone, is described at A again and followed
  (`a_renderer_that_moves_from_one_address_to_another_and_back_is_followed_each_way`). A search that cannot be sent (no multicast route, the iOS refusal) is a warning, not a
  failed round, where an address is held: the addresses are reached, nothing is counted missed,
  and with none held it is `Error::Search` as before. Cast's addresses are `Casting::locate` (`cast.md`).
- **Searched again every `Searching::every` (60 s)**; a renderer missing from
  `SEARCHES_MISSED_BEFORE_GONE` (2) searches in a row is `SinkChange::Removed`, a new UDN `Added`,
  a known UDN at a new address replaced under its id. `FirstSearch::Awaited` searches before
  `Network::start` answers, so a sink named at start is in the engine's first survey.

## HTTP, both ways, hand-written over `httparse`

A renderer speaks plain HTTP/1.1 on the local network, so no TLS and no `ureq`: the binary's
`refuse_headless` line keeps `ureq` out of a build without `online`, and renderers are wanted there
too. `http::exchange` sends `Connection: close` and `User-Agent: resonate`, also the agent
for range reads and SSDP searches. It reads a declared, chunked or close-delimited body, and gives up after
`ANSWERED_WITHIN` (3 s) **for the whole exchange**: one deadline set when it begins, each connect, write and read given only what is left (`exchange_before`), so an answer dripping a byte at a time cannot hold a round
(`an_answer_dripping_a_byte_at_a_time_is_given_up_on_at_the_deadline_not_per_read`). SOAP
(`soap::call`) posts an envelope to the control address with
`SOAPAction: "<service type>#<action>"`, every argument escaped; a `500` is
`Error::Fault { action, code }` from the body's `errorCode`.
A head is read until `HEAD_BYTES_AT_MOST` (16 KiB) are held with no end to it (`Error::NotHttp`), a body
until `ANSWER_BYTES_AT_MOST` (1 MiB, chunk framing counted) is passed (`Error::TooLong`, also for an answer with no length that never closes). The fake renderer's `Profile` can
fault, stall, send a body or head past those, an endless body and a name of thousands of letters, on the description or any named action, and each is held to what it must end as: an open
refused, a stream `Refused` or `Failed`, a sink left unlisted, a volume that never waits on the network
(`a_description_misbehaving_is_refused_as_what_it_did_and_lists_nothing`,
`a_renderer_misbehaving_on_the_address_fails_the_open_as_what_it_did_and_leaves_nothing_played`,
`a_renderer_misbehaving_on_play_fails_the_stream_within_the_answer_time`,
`a_stalled_volume_never_holds_the_caller_and_the_next_turn_goes_through_once_it_gives_up`,
`a_volume_answer_of_exactly_the_most_bytes_is_read_and_one_byte_more_is_not`,
`a_friendly_name_far_past_its_limit_is_shown_cut_on_a_letter_and_the_renderer_still_plays`).

## The stream

- **The renderer pulls a live FLAC, WAVE or L16 the player serves, paced at the ring's real time.**
  `Server`, `Feed` and `Carriage::new` are public because a Cast receiver pulls the very same
  stream (`cast.md`). One `Server` per `Network` (`resonate-upnp-serve`, a `TcpListener` on `Searching::serving_on`, all
  addresses by default) offers each stream under `/resonate/<token>.<flac|wav|pcm>`, the token a
  `RandomState` hash so another machine cannot guess one. The accept thread reads every head itself,
  on non-blocking sockets woken by readiness (`mio`'s `Poll`, `os-poll` and `net` alone: the listener,
  each waiting head and a `Waker` the `Server`'s drop rings so the thread ends with it; the wait is
  bounded only by the nearest head's deadline, so an idle server never wakes
  (`a_server_waiting_on_a_slow_head_wakes_for_nothing_until_it_moves_or_its_deadline_comes`); at most
  `HEADS_AT_MOST`, 32, waiting, at most `HEADS_A_PEER_HOLDS_AT_MOST` (8) of them from one address, the rest closed at once; a head
  not whole in `HEAD_ENDS_WITHIN`, 5 s over all, is dropped), answers a path that is no
  16-hex-digit token and an extension (or names no stream offered) with `404` and a method but
  `GET` and `HEAD` with `405` itself, and spawns a `resonate-upnp-feed` thread only for a head naming
  a stream, at most `FETCHES_AT_MOST` (16) at once (the rest `503`), so a host on the network
  holds no thread by connecting and saying nothing; **a `HEAD` is answered with the headers and
  counts as no fetch**, so it never supersedes the `GET` pouring
  (`a_head_asked_while_the_stream_pours_is_answered_and_leaves_the_stream_pouring`); the address handed to the renderer is the
  local address the system routes toward it (`address_toward`). `Network::open` refuses a spec the
  carriage does not carry (`FormatRefused`), offers the `Feed`, sends `SetAVTransportURI` with a
  DIDL-Lite item naming the title and `protocolInfo`, and answers a `SinkStream` with a
  `FormatChanged` already told (S24 is `Words::Packed`: three bytes on the wire).
- **The item says what the song is shown by** (`StreamRequest::shown`): `dc:creator` and
  `upnp:artist`, `upnp:album` and `upnp:albumArtURI`, each only where there is one, each text cut on
  a letter at `TOLD_BYTES_AT_MOST` (1 KiB) and rid of what XML cannot hold. The same `Server`
  serves the cover under a token of its own (`offer_cover`, `200` with its media type and length,
  `GET` and `HEAD`, the whole answer within `PICTURE_WRITTEN_WITHIN`, 10 s), withdrawn with the
  stream's, and reads it once, off the engine thread, through `Sources`'s `Covers` seam as a Cast
  receiver's is read (`audio.md` and `cast.md` have the order — catalog, file, folder, and vault
  covers decoded out of JXL — the formats, the size and the wait). As there, a song reached without
  a gap plays under the item of the song the stream began with, only a new `SetAVTransportURI`
  changing it
  (`a_renderer_is_told_the_artist_album_and_cover_and_the_cover_is_served_until_the_stream_closes`,
  `a_song_without_its_own_picture_is_shown_to_a_renderer_with_a_fetched_folder_or_vault_cover_from_the_seam`,
  `fetched_folder_and_vault_covers_reach_a_upnp_renderer_from_the_desktop_wiring`).
- **A `Feed` is the ring's consumer behind an HTTP answer** (`resonate-upnp-feed`, one thread a
  fetch): a head with no length, then quanta of a hundredth of a second pulled through
  `fill_stamped` no faster than the wall clock and carried by the fetch's `Wire`. WAVE is a
  `RIFF`/`data` header with sizes near `u32::MAX` (the 44-byte header up to two channels, the
  68-byte `WAVE_FORMAT_EXTENSIBLE` one with the layout's speaker mask above), the 24-bit ring word
  cut to three bytes and L16 turned big-endian (`wave::carried`). Pacing is the graph's job
  everywhere else and the ring pads an underrun with silence, so pulling at network speed would
  drain the ring and write that silence into the music. Where the renderer stops reading (its buffer
  full, a slower clock) writes block and the debt past one quantum is forgiven, so the renderer's
  clock governs and the pull never bursts to catch up. A second fetch of the same stream takes the
  source over and the first ends (renderers sniff an address before playing it), **only once its
  response head and the wire's own head are written and its peer is still there**, so a probe that
  closes at once leaves the first playing
  (`a_second_connection_that_closes_before_it_is_served_leaves_the_first_playing`). A peek answering
  zero bytes is a closed peer or one that only ended its sending, which TCP does not tell apart; the
  response head already sent draws a reset from a closed one, awaited for `RESET_AWAITED` (250 ms),
  and a peer that draws none is served, late by that much
  (`a_renderer_that_ends_its_sending_after_asking_still_takes_the_stream_over`). A peer still
  sending takes over with no wait. The fetch that
  takes it over resets `served` and `ended_at`, since its stream begins from frame zero
  (`a_second_fetch_of_the_stream_counts_its_own_frames_from_zero`). Inactive, nothing
  is pulled.
- **FLAC is encoded live from the ring, bit for bit** (`flac::Live`, over `flacenc`, which exposes
  what a stream with no end needs: the STREAMINFO is written first with an unknown total
  (`total_samples` 0, no MD5), then one fixed-size frame per block as the ring fills it, 4096 frames
  up to 48 kHz and 8192 above, default compression and no threads, so a block costs a fraction of
  its own duration). Every fetch begins a stream of its own (`fLaC`, frame numbers from zero), so a
  renderer that sniffs and refetches gets a valid stream either time. The encoder holds a partial
  block until the next quantum completes it, so `served`, which the renderer's clock is read
  against, counts only frames written; a drain flushes the short last block (the one frame whose
  size differs, which FLAC allows) before the end is marked, so `Drained` still waits on the
  renderer's clock for every frame. An encoder failure ends that fetch (`Error::Encoding { op }`
  with the foreign error in `tracing`). Pause costs nothing extra: nothing is pulled, so the held
  block waits with the ring.
- **FLAC above 96 kHz is the frame writer's, not the encoder's.** flacenc refuses a STREAMINFO
  over 96 kHz in `Stream::new`, though its frame encoder writes any rate. `flac::Live` builds the
  stream at `min(rate, 96 kHz)`, then names the real rate: the 20-bit STREAMINFO field in the
  head, and in each frame the header's rate code (`0010` for 176.4 kHz, `0011` for 192 kHz,
  `0000`, taken from STREAMINFO, for any other) with the header's CRC-8 and the frame's CRC-16
  written again over the changed bytes (`name_the_rate_in_the_frame`; the header is
  `FRAME_NUMBER_AT` bytes, the frame number's UTF-8 bytes and the block size's 0 to 2). Blocks stay
  8192 frames above 48 kHz.
- **A stream's commands go to its own `resonate-upnp-stream` thread** (`Watch`), never the
  engine's: `SetActive(true)` is `Play`, `SetActive(false)` `Pause` (only once played: a stopped
  renderer faults a pause), `Close` (or the `SinkStream` dropped) `Stop`, the token withdrawn and the
  feed closed. A refused `Play` is `StreamEvent::Refused` with the UPnP code, anything else failing
  `StateChanged` to `Failed`, so the engine waits for the device as for any sink gone.
- **The renderer's clock is read, not assumed:** every `POSITION_ASKED_EVERY` (2 s) while it
  streams (blocking without timeout while paused or failed), `GetPositionInfo`'s `RelTime` (read through `Duration::try_from_secs_f64` and `checked_add`, so a figure no duration holds is no reading, never a panic) against the frames served gives the frames still ahead of
  the ear, published through `StreamClock::note` as a `GraphTime` ticking at the stream's rate,
  which is what the engine's position, the heard frame and the drain fallback read. **A reading in
  whole seconds is a span, not a point** (`Feed::heard_through`, told which by `PositionRead`:
  `CutToTheSecond` or `Exact`): most renderers truncate `RelTime`
  to the second, so `0:01:02` says the ear is somewhere in the second after it, and the frames
  ahead lie between the frames served less the second's end and less its start. The served frames
  are paced by the renderer's own clock (its buffer full, writes block), so how far it plays behind
  them holds still while it streams, and each reading's span is intersected with those before; the
  middle of what is left is published, so lyrics light within a fraction of a second rather than up
  to one late. A `RelTime` with a fraction (`.500`) is a point, as every Cast `currentTime` is,
  even one on a whole second; a `RelTime` with none or a zero one is cut to the second.
  A span that misses the one kept starts over from that reading (a seek, a renderer that rebuffered),
  and a new fetch forgets it
  (`a_renderer_counting_whole_seconds_is_heard_to_well_within_one_once_it_has_said_a_few`,
  `a_reading_finer_than_a_second_is_taken_as_said_and_a_moved_stream_starts_over`,
  `an_exact_reading_on_a_whole_second_is_not_taken_for_a_cut_one`).
  `POSITION_FAILURES_AT_MOST` (6) unanswered in a row is the renderer gone.
- **A drain ends the answer:** after `Drain`, the first short fill marks the frames served as the
  end and closes the connection, and `Drained` is told once `RelTime` is within
  `HEARD_TO_THE_SECOND` of it (renderers count whole seconds); a renderer that never says leaves the
  engine its wall-clock fallback.
- No reshape (`Unreshapable::Unsupported`): a new format is a new address and a new
  `SetAVTransportURI`.

## Past the renderer's buffer

- **A renderer's stream says it holds seconds** (`SinkStream::holding(Downstream::Seconds)`, a
  `resonate-audio` vocabulary every other backend leaves at `Moments`), and the engine reads it two
  three ways (`audio.md`): a seek while playing rebinds on a fresh stream instead of discarding the
  ring in place, a pause stands the stream down at once with no fade written into the ring, and a
  change of what is rendered restarts the stream. A discard in place would only change what the
  renderer is fed next, after the seconds it holds; a fade before a pause would sit in its buffer
  and be heard as a dip once it resumed; a splice of the equaliser into the ring would play out
  behind the buffer.
- **An equaliser, ReplayGain or listening-test change restarts the stream, once, after the change
  has been quiet for `DOWNSTREAM_RESTARTED_AFTER_QUIET_FOR` (300 ms).** The sink cannot see
  settings, so the engine does (`Engine::retune_heard_past_the_buffer`): on `SetEqualisation`,
  `SetReplayGain` and `SetLevelling`, and on a listening-test arm switch, where the output holds
  seconds and the plan it would now render differs from the one it renders (`OutputPlan::renders_alike`;
  a volume change does not, the volume being the renderer's), the usual change in the ring is made
  (so a non-seekable track or a refused rebind still plays the change eventually) and a restart
  is owed. Each further change pushes the due time out, so a slider drag restarts once after it
  settles, not at every step; the due restart is `rebind_where_it_stands` at the heard position,
  which is a fresh stream: `Stop`, a new address, `Play`, and the renderer's buffer of the old
  sound dropped. A rebind or a track change in between builds the output from the settings as
  they stand and cancels the owed restart; one waits while a boundary between rows is pending. The
  cost is a gap while the renderer reloads, the length of its own start-up, which is why it waits
  for the drag to end and why the volume is never restarted.
- **A fresh stream stops the renderer first.** Each stream takes the renderer's `Lane` (one per
  UDN, `Holders`): a `Mutex` holding which stream steers it. `stream::open` takes it, sends `Stop`
  where another stream held it (the renderer drops its buffer) and `SetAVTransportURI` with the new
  address under the lock; a `Watch` sends `Play`, `Pause` and `GetPositionInfo` only while its
  stream still holds the lane (`Hold::steer`), and its closing `Stop` only where it lets go of a
  lane it held (`Hold::let_go`). So a retiring stream's late pause or stop never reaches the stream
  that replaced it, whichever closes first. **The token and the lane are an `Offer`, let go of on
  every way out**: dropped (a renderer refusing `SetAVTransportURI`, the stream's thread failing to
  start, the `Watch` ending) it closes the feed, withdraws the token and lets go of the lane it
  still holds, so a stream that never ran leaves nothing served and the renderer idle for the next
  (`a_stream_whose_thread_cannot_start_withdraws_its_offer_and_frees_its_renderer`).
- **A pause is the renderer's own `Pause`**, heard at once; the feed stops pulling, so on `Play` the
  renderer resumes the very buffer it held and the ring continues it frame for frame.
- **The volume is always the renderer's** (`HardwareVolume::Always`, which `Attenuator::of` hands
  the volume whatever `device-volume` says), through OpenHome's `Volume` service where the device
  offers it, else RenderingControl: `SetVolume`/`SetMute` go out on the
  `resonate-upnp-turns` thread the moment the slider moves, never waiting on the network, and the
  stream stays at unity (`BitPerfect` where the plan is).

## OpenHome

A renderer whose description lists `urn:av-openhome-org:service:Volume:1` is turned through it
(`Renderer::openhome`, preferred over RenderingControl where both are listed, because it is the
volume the OpenHome player itself keeps, where RenderingControl is a bridge onto it): `Characteristics` gives
`VolumeMax` once at discovery (100 where it does not answer), `Volume`'s `Value` over it is the
volume read at discovery, and `SetVolume`/`SetMute` carry `Value` in steps (`volume * VolumeMax`,
rounded) and `true`/`false`, on the same `resonate-upnp-turns` thread. Nothing else of OpenHome is
spoken, on purpose:

- **`Playlist` (`Insert`, `SeekId`, `Play`) gives no gain over AVTransport for this design.** The
  engine owns the queue and the gapless handover, and the renderer is handed one endless live
  address per stream, so a playlist of one that never changes is all `Playlist` could hold. Using it
  would mean emptying the listener's own OpenHome playlist (`DeleteAll`) or leaving our entry in it,
  switching the Product's source to Playlist (`Product.SetSourceIndex`) out from under whatever
  else plays, reading the position from the separate `Time` service, and keeping a second
  transport in step with the first. An OpenHome player that offers AVTransport (upmpdcli, Linn's
  bridge) already maps `SetAVTransportURI` and `Play` onto it, and a device that offers
  OpenHome alone is not found by the MediaRenderer search this crate sends, so `Playlist` would
  not widen the renderers reached. Seeking, pausing and the fresh address after `Stop` (*Past the renderer's buffer*)
  are the same moves either way.
- **`Product` is not asked** (no standby or source handling): a renderer asleep or on another
  source refuses `Play` and that is `StreamEvent::Refused`, as for any renderer.

## In the binary

`rendering::Rendering` holds the one `Network` a run uses, beside the one `Casting` (`cast.md`),
both looking or resting together. It searches only where the `renderers`
key is on (off by default: nothing is multicast unasked), `sinks --renderers` asks, or the sink
wanted names a renderer; the last two wait for the first search. The window always holds one
(`Rendering::for_the_window`, resting where none of those asks), so the settings pane's device
list can switch it: `Rendering::switch` hands `resonate-ui` a `Renderers` (`looking`, `look`), the
switch row under the devices calls it and stores `Setting::Switched(Switch::Renderers, _)`, and renderers appear in
or leave the list through the sink changes `Beside` forwards. The `renderers-at` key (`binary.md`) holds the addresses of renderers the search cannot hear:
`Kinds::started` hands each to `Network::locate` while the network rests, and a run holding any
reaches them at start without a search (`Rendering::of`'s `Asked::Addresses`, the window's
`for_the_window`): only the key `renderers`, a `sink` naming a renderer or `sinks --renderers`
multicast, and Cast's browse is mDNS and is never started for an address. `sinks --renderer-at URL`
adds one for a run and waits for it. The window's switch off is `stop_multicasting` (with Cast
resting), so a renderer given by address stays listed. `Rendering::player` is how `play`,
the window and every zone (`zoning::Opener`) build a `Player`: PipeWire inside `Beside` where a
network is held, `Player::with_sources` where not. `sinks` lists the renderers with *the network*
as what drives them.

## The catalog offered on the network

A UPnP AV MediaServer:1 with ContentDirectory:1 and ConnectionManager:1, so a control point on the
local network (a streamer's app, BubbleUPnP, Kodi, VLC) browses the catalog and plays each song's
file as it is: the renderer decodes it, nothing is transcoded, and the engine plays no part. A song
cut from a cue sheet is the one exception (*A cut served as WAVE*).

- **The catalog is a seam, `Catalog`** (`catalog.rs`), since the crate may not see
  `resonate-library`: `shelved` (a `Shelf`'s children in a `Page`, and their `total`), `shelf` (one
  artist, album or playlist), `song`, `bytes_of` (an `Opened`: a `Read + Seek` of known length,
  the file or a cut's decode, and its `AudioKind`), `cover`, `searched` (one `Kind`'s rows a typed `Query` holds `Within` a scope, in a
  `Page`, or `Searched::Unanswered`) and `revision`, each answering `None` for a row it does not hold and its own
  `Failure` (logged, a SOAP `501`) where it cannot read. The binary's `offering::Shelves` fills it
  over `Library`, and serves a song's file only if it is a regular file (`regular_file`: opened
  with no link followed and no waiting, the kind read from the open handle), so a FIFO or a link in
  a track's place is answered as no such song at once
  (`only_a_regular_file_is_served_a_fifo_or_a_link_in_a_tracks_place_is_not`). A cut is decoded
  through `Library::sources` with `RegularFiles` standing for the local files, which opens by
  `regular_file` and refuses anything else as `NotARegularFile`, so its file and the sheet read
  beside it are held to the same: a FIFO or link in the file's place is 404 at once, and a FIFO
  sheet is passed over
  (`a_fifo_or_a_link_in_place_of_a_cuts_file_answers_404_at_once_and_a_fifo_sheet_is_passed_over`). The crate owns the tree: the root (`0`) holds `Shelf::TOP`, Artists (an artist,
  then the albums by or holding them, then the songs), Albums, Songs and Playlists; a top shelf's
  title is the crate's catalog word (`offered.ftl`) and its count the catalog's `total`.
- **An object id is the server's own spelling, read back strictly** (`Object::read`): `0`,
  `artists`, `albums`, `songs`, `playlists`, `artist-N`, `album-N`, `playlist-N`, `song-N`, N
  a decimal row id with no sign or leading zero. Nothing else names an object, so no path or file
  name from a request reaches the catalog, and a well-spelled id names only a row the catalog
  answers for; anything else is UPnP error 701, a song's children 710
  (`an_object_or_a_path_the_server_never_minted_is_refused`). Ids are the rows' own, so a control
  point that keeps one (Kodi's sources) finds it again next run.
- **Browse answers DIDL-Lite** (`didl.rs`): `BrowseMetadata` and `BrowseDirectChildren` with
  `StartingIndex` and `RequestedCount` (0 or more than `BROWSED_AT_MOST`, 500, is that many), Filter
  and SortCriteria read and passed over (everything is written; the catalog's order stands). A
  container carries `childCount`, its class (storage folder, music artist, music album, playlist),
  the album artist and an `albumArtURI` where the album holds a cover; a song is a `musicTrack` with
  creator, artist, album, genre, track number, cover and one `res`: `http-get:*:<mime>:` the DLNA
  flags (`features_of` the song's `Content`: `DLNA.ORG_CI=0` for a file served `Untouched`, `1` for
  one `Converted`, a cut's WAVE), size, duration, rate, channels and, for a lossless codec, bits. `Song`'s
  `size` is an `Option`: a size the catalog does not know leaves the attribute out (DIDL-Lite's
  `size` is optional), never a `0` a control point would read as an empty file. Every
  text is escaped and a control character a tag may hold is dropped, so the document always reads.
  `GetSortCapabilities` answers empty, `GetSystemUpdateID` and every `UpdateID` the catalog's
  `revision`; ConnectionManager answers `GetProtocolInfo` (a `Source` entry
  per `AudioKind`, no `Sink`), `GetCurrentConnectionIDs` (`0`) and `GetCurrentConnectionInfo` for
  `0` alone (706 otherwise). Any other action is 401, so nothing writes: no `DestroyObject`,
  `CreateObject` or `ImportResource`. A request is read with `roxmltree`, no DTD,
  `NODES_ASKED_AT_MOST` (1 000) nodes, its action the first element of the Body in the namespace of
  the service posted to.
- **What is served is the file, by its row** (`offered.rs`): `/resonate/song-N.<ext>` and
  `/cover/album-N` are read through the same `Object` spelling (`route_of`), the bytes through
  `bytes_of`, with `Content-Type` the `AudioKind`'s (`AudioKind::of_extension` covers every
  `AUDIO_EXTENSIONS` entry), `Accept-Ranges`, one `Range` span (`wanted`: `a-b`, `a-`, `-n`; a list
  or an unreadable one is the whole, past the end 416) as a `206` with `Content-Range`, and
  `contentFeatures.dlna.org` (the same flags, from `Opened`'s `Content`) and
  `transferMode.dlna.org: Streaming`, which some renderers will not
  play without. **An answer is written within a whole deadline, never one a call** (`Before`: one
  deadline, each write given only what is left): every answer, and a song's head, within
  `WRITTEN_WITHIN` (5 s), so a reader taking a byte every few seconds cannot hold an answer's slot;
  a song's body is the renderer's to pace, so each piece of `COPIED_IN` (64 KiB) is given
  `A_LISTENER_WAITS_AT_MOST` (120 s) whole, since a paused renderer stops reading, and a reader
  slower than a piece in that time is cut
  (`a_reader_trickling_an_answer_is_cut_at_the_whole_deadline_and_its_slot_is_freed`,
  `a_reader_trickling_a_song_slower_than_a_piece_within_the_wait_is_cut`). The stream server's live
  stream is no answer: a `Feed` is paced by its renderer (*The stream*). The description (`/description.xml`) and both services' descriptions are
  `presented.rs`'s. The device's `friendlyName` is the name the listener typed (`Offering::name`, a
  `ServerName`, the `offer-name` key of *binary.md*) and else the catalog word `server-name`,
  *Resonate*: a computer that offers its catalog is told apart from another only by what its
  listener typed, so the host's name and the listener's are never read. `ServerName::new` folds
  whitespace to one space, drops control characters, cuts at `NAME_CHARS_AT_MOST` (63 letters, UPnP
  asking for fewer than 64) and answers `None` for what is then empty, so a blank name is the
  default; the text is escaped as every XML text is. The name is the description's alone: the
  announcements carry the UDN and a control point reads the name when it fetches the description,
  so a name changed under a running server is told by announcing the server again
  (`Offered::rename`). The root container's `dc:title` is the same name, the catalog word where
  none was typed (`Shared::shown_as`, handed to `Asking` as its `name`), since a control point
  lists a server's root by it too. Every answer's `Server` is `SERVED_AS`: `resonate/<version>
  UPnP/1.0 DLNADOC/1.50`.
- **Search reads `SearchCriteria` by hand and asks the catalog a typed query** (`criteria.rs`).
  `GetSearchCapabilities` answers `SEARCH_CAPABILITIES`: `dc:title`, `dc:creator`, `upnp:artist`,
  `upnp:album`, `upnp:genre`, `upnp:class`. `criteria::read` is the spec's grammar (`*`, `and`
  binding tighter than `or`, brackets, `=`, `!=`, `contains`, `doesNotContain`, `derivedfrom` on
  `upnp:class` alone, `exists true|false`, a quoted value with `\"` and `\\` its only escapes, the
  words read in any case) and never panics: at most `CRITERIA_BYTES_AT_MOST` (4 KiB), `DEPTH_AT_MOST`
  (16) brackets deep and `RELATIONS_AT_MOST` (64) relations, so a query asked of the catalog is
  bounded too. An unreadable criterion, an ordering (`<`, `>=`), a property beyond those six
  (`@id`, `res@size`, `upnp:artist@role`) and a query the catalog answers `Unanswered` are all UPnP
  error 708, never a wrong answer. Each criterion is `reduced` per object kind it may find: a
  class test is settled by the kind's DIDL class (`derivedfrom` a class or a dotted prefix of it, in
  any case), a property the kind does not carry (an album's genre, an artist's `upnp:artist`) is
  missing, so `=` and `contains` fail on it and `!=` and `doesNotContain` hold, and what is left is a
  `Query` (`All`, `Any`, `Text` of a `Field`, a `Test` and the text, `Present`) or settled
  `Always`/`Never`; a kind settled `Never` is not asked. **Every container answers a search for what
  it holds** (`searched_under`), so every container carries `searchable="1"`: the root holds the
  four top shelves (their titles weighed in the crate, folded: `text_holds`), then artists, albums,
  playlists and songs, all `Within::Catalog`; Artists holds the artists, then the albums by or
  holding any of them, then the songs any of them plays, `Within::Artists`; Albums holds the
  albums, then the songs on any album (never a song on none), `Within::Albums`; Songs and
  Playlists hold their own kind alone, `Within::Catalog`; an artist holds their albums, then their
  songs, `Within::Artist`; an album and a playlist hold their songs, `Within::Album` and
  `Within::Playlist`. The `Page` runs through the kinds in that order with `TotalMatches` their
  sum, each kind in the catalog's own order. A song is 710, an id no row holds 701 (an artist, album or playlist is asked of `shelf` before it is
  searched). A row found is written with the parent `BrowseMetadata` gives it, whatever container
  was searched: a song Songs, an album Albums, an artist Artists, a playlist Playlists. `Within`
  is the seam's only word for a scope: the crate asks only the kinds a scope holds (`Within::Album`
  and `Within::Playlist` songs alone, `Within::Artist` and `Within::Albums` albums and songs,
  `Within::Artists` artists, albums and songs), and a catalog answers any other pairing with
  nothing found.
- **Eventing is GENA on `/event/<service>`** (`events.rs`): `SUBSCRIBE` with `NT: upnp:event` and a
  `CALLBACK` subscribes, with a `SID` and neither renews, `UNSUBSCRIBE` with a `SID` ends
  (`subscribing`); a `SID` beside `NT` or `CALLBACK` is 400, a `SID` the service does not hold or a
  subscription missing either is 412. A callback is taken only where it is an `http` address whose
  host is the subscriber's own IP address and a neighbour's (`Located::is_at`), the first of at most
  four in the header: a name, another neighbour or anything off the network is 412, so the server
  sends nothing a request could aim elsewhere. `TIMEOUT: Second-N` is held between `KEPT_AT_LEAST`
  (60 s) and `KEPT_AT_MOST` (1 800 s, also for `infinite` or none) and answered as granted; at most
  `SUBSCRIBERS_AT_MOST` (32) are held, at most `SUBSCRIBERS_A_NEIGHBOUR_HOLDS_AT_MOST` (8) of them
  from one address (a mapped IPv4 one as itself), the rest 503
  (`one_neighbour_holds_no_more_than_its_share_of_the_subscriptions`). One `resonate-upnp-events` thread per server
  (`tell_each_change`, holding the server weakly, so it ends with it) reads the catalog's
  `revision` every `REVISION_READ_EVERY` (1 s) and tells each subscriber once its answer is written:
  the initial event (`SEQ` 0) of every evented variable (`property_set`: ContentDirectory's
  `SystemUpdateID`, ConnectionManager's protocol info and connection ids, which never change), then
  ContentDirectory's `SystemUpdateID` each time the revision moved, at most every
  `TOLD_AT_MOST_EVERY` (2 s, the spec's moderated rate) a subscriber, `SEQ` counting on and wrapping
  to 1. A `NOTIFY` not answered 2xx within `TOLD_WITHIN` (2 s) drops the subscriber. **Each
  telling goes out on a thread of its own** (`told_apart`, `resonate-upnp-tell`, holding the server
  weakly), so a hung subscriber holds its own telling for `TOLD_WITHIN` and never the events thread
  or another subscriber's (`a_hung_subscriber_does_not_hold_back_another_subscribers_telling`); a
  subscription being told is not due again until its telling is settled, and container names noted
  meanwhile wait for the next one rather than being cleared with those told
  (`a_subscriber_being_told_is_not_told_again_and_keeps_what_changed_meanwhile`).
  `SystemUpdateID` moves because the binary's `revision` is `Library::catalog_revision`, which
  every catalog write moves, and a change of the music filters (`filter_music`) with them
  (`the_system_update_id_moves_once_the_music_filters_change`).
- **`ContainerUpdateIDs` is evented for the containers a control point holds** (`watched.rs`),
  with no change to the seam: the revision names no container, so the crate tells a change by what
  a container lists. A container a `BrowseDirectChildren` answered (the root, a shelf, an artist,
  an album, a playlist; never a song) is watched, at most `WATCHED_AT_MOST` (64) of them, the least
  lately browsed leaving first, each from the revision read before its children were (`watch`).
  While a ContentDirectory subscriber is held, a container newly watched is printed at that
  revision (`print_new`: a hash of its own `Held` and the first `BROWSED_AT_MOST` children with
  their total, the root's the four top totals), the print kept only where the revision has not
  moved meanwhile. Once a subscriber is due a change (`awaits_a_change`, asked at the same instant as
  `due`, since a subscriber falling due between two readings of the clock was told of a revision whose
  containers had not been compared:
  `a_subscriber_not_awaiting_a_change_at_an_instant_is_not_due_at_it`), every container watched
  since an earlier revision is printed again and named, `id,revision`, where the print differs, was
  never kept, cannot be taken (more children than one page, so a whole catalog's Songs is named at
  every change) or the container is gone (then it is no longer watched): a change can be named
  needlessly, never missed (`changed`). The names wait per subscriber (`note`, at most
  `CONTAINERS_PENDING_AT_MOST`) and go out beside `SystemUpdateID` under the same moderation,
  `ContainerUpdateIDs` being written empty in the initial event and left out of one that names
  none; a subscriber holding names is due even where the revision has not moved again
  (`a_container_watched_is_named_only_once_what_it_holds_has_changed`,
  `a_subscriber_is_told_which_containers_it_browsed_changed_at_most_every_two_seconds`). Every
  `UpdateID` a Browse or Search answers stays the catalog's `revision`.
- **One doorway for both servers** (`door.rs`): the stream server's accept loop (non-blocking heads
  under `mio`, `HEADS_AT_MOST` waiting, `HEAD_ENDS_WITHIN`, an answer thread only for a head that
  names something, at most `ANSWERS_AT_MOST` at once, the rest `503`) is generic over a `Door`, and
  the media server is one more (`resonate-upnp-offer`, answers on `resonate-upnp-offered`). **One
  peer holds no more than its share of the answers** (`Limits::answers_a_peer_holds_at_most`, counted
  by the peer's address, a mapped IPv4 one as itself): the media server's is
  `ANSWERS_A_NEIGHBOUR_HOLDS_AT_MOST`, half of its 16, since a song's answer may wait
  `A_LISTENER_WAITS_AT_MOST` a piece and a control point that asked for 16 songs and read none would
  otherwise leave every other one `503`; the stream server's is all of `FETCHES_AT_MOST`, since only a
  renderer handed a token reaches a fetch
  (`one_peer_holds_no_more_than_its_share_of_the_answers_and_the_rest_stay_for_others`). **Nor does
  one peer wait on more than its share of the heads** (`Limits::heads_a_peer_holds_at_most`, counted
  the same way, the connections past it closed at once): a quarter of the 32,
  `HEADS_A_NEIGHBOUR_HOLDS_AT_MOST` on the media server and `HEADS_A_PEER_HOLDS_AT_MOST` on the
  stream server, so one host holding idle connections open and renewing them as they expire leaves
  the rest of the heads to every other control point and to a renderer's own fetch
  (`one_peer_waits_on_no_more_than_its_share_of_the_heads_and_the_rest_stay_for_others`,
  `thirty_two_idle_connections_from_one_address_leave_another_address_answered`,
  `a_peer_holding_its_share_of_the_heads_leaves_another_address_read`). The share is an address's,
  since nothing on a LAN names a host better, so a host taking several addresses takes several
  shares. The stream server admits any address, since a renderer may sit on one
  `neighbours::is_a_neighbour` does not name (a global IPv6 one). The tests holding a second
  address connect from `127.0.0.2` (`ANOTHER_LOOPBACK`) and skip where the machine does not hold it
  (a Mac, by default). **The media server answers only a `Host` naming the address the request
  arrived at** (`addressed`, the connection's local address handed to `Door::judged`): an IP
  literal, IPv4 or bracketed IPv6 (a zone passed over, a mapped IPv4 one as itself), with that port
  or none. A name (`evil.example`, `localhost`) or another address is `421 Misdirected Request`, so
  a page in a browser that rebinds a name to the listener's address reads nothing; a `Host` missing
  from HTTP/1.1, given twice or unreadable is 400, and HTTP/1.0 with none is answered. A control
  point names the address the `LOCATION` gave it, which is always a literal
  (`only_a_host_naming_the_address_a_request_arrived_at_is_answered`,
  `a_request_naming_another_host_is_refused_and_one_naming_the_servers_address_is_answered`). The
  stream server reads no `Host`: what it serves is named by a token no page can guess. The media
  server's door admits only a neighbour (`neighbours::is_a_neighbour`: a private, link-local or loopback IPv4
  address, a unique-local, link-local or loopback IPv6 one, or a mapped IPv4 one of those), reads
  a SOAP body only under a `Content-Length` of at most `BODY_BYTES_AT_MOST` (64 KiB, else 413; none
  is 411) within `BODY_READ_WITHIN`, and answers `GET` and `HEAD` but on a control or event
  address, `POST` only on a control address, `SUBSCRIBE` and `UNSUBSCRIBE` only on an event address,
  anything else 405. **The accept loop ends only with its server** (`Accepted`, `accepted_after`): an
  error naming one connection (`ConnectionAborted`, `ConnectionReset` and the like) is skipped, and
  any other (`EMFILE`, `ENFILE`, `ENOBUFS`) is logged and accepting tried again after
  `ACCEPT_RETRIED_AFTER` (100 ms) with the poll's timeout, never a sleep, so heads already waiting
  are still read (`a_connection_that_ended_before_it_was_accepted_is_skipped_and_anything_else_is_retried`).
- **SSDP** (`announce.rs`, a `resonate-upnp-announce` thread): a socket on
  `Offering::heard_on` (`0.0.0.0:1900`, `SO_REUSEADDR` through `socket2` so another UPnP stack on
  the machine keeps its own) joined to `239.255.255.250` on each up IPv4 neighbour interface
  (`if-addrs`). A neighbour's `M-SEARCH` with `MAN: "ssdp:discover"` (`searched_for`) is answered
  unicast for `ssdp:all` (all five), `upnp:rootdevice`, the UDN, `MediaServer:1` and either
  service type (`answers_to`), its `LOCATION` the address routed toward the searcher
  (`host_toward`), at most `ANSWERS_A_SECOND_AT_MOST` (100) datagrams a second, of which one
  sender's address is given at most `ANSWERS_A_SENDER_HAS_A_SECOND_AT_MOST` (25, five whole
  `ssdp:all` searches), so one sender's flood leaves the rest of the second's answers to another's
  search (`one_senders_flood_leaves_the_rest_of_the_answers_for_another`,
  `one_senders_search_flood_leaves_another_senders_search_answered`). `ssdp:alive` goes out
  twice for each of the five on start and every `Offering::every` (600 s) inside `CACHE-CONTROL:
  max-age=1800`, from each interface with that interface's address as `LOCATION`; `ssdp:byebye`
  goes out as the `MediaServer` drops, which wakes the `mio::Poll` announcer via `Waker` and joins the thread. `Feed::pour` waits on a `Condvar` while paused instead of sleeping on a short poll, and `tell_each_change` blocks without a timeout when `Subscribers::is_empty`. **A
  receive error on one datagram does not end the loop** (`Heard`, `heard_after`: Windows's
  `WSAEMSGSIZE` for a datagram past the buffer is one): the first of a run is logged and the loop
  tries again after `HEARING_RETRIED_AFTER`, only a socket that is `NotConnected` or `InvalidInput`
  ending it (`a_datagram_that_failed_is_gone_past_and_only_a_dead_socket_ends_the_hearing`). **A
  readiness is read until `WouldBlock`, and nothing else ends it** (`read_until_drained`): `mio` on
  Windows arms the socket again only when a read answers `WouldBlock`, so a read stopping at any
  other error leaves the announcer deaf for good. Windows reports an ICMP port unreachable to an
  unconnected UDP socket as `WSAECONNRESET` on its next receive, which an `ssdp:alive` to a port
  nobody holds or an answer to a searcher already gone leaves behind; it is passed over and the
  search queued behind it read
  (`a_reset_left_by_an_answer_that_bounced_is_read_past_to_the_search_behind_it_until_drained`). A
  test points `heard_on` and `told` at loopback sockets, so nothing reaches the network.
- **The UDN is the device's, kept across runs**: `Udn::minted` makes a version-4 UUID and the
  binary keeps it in the private data folder as `media-server-udn` (`kept_udn`), minting another
  where it is missing or does not read (`Udn::read`).
- **In the binary** (`offering.rs`): `Shelves` lists artists by name with their album count, albums
  by title (an artist's by year), an album's songs in album order, Songs by title and a playlist's
  entries in its order, every row shown, cuts of a cue sheet among them; a hidden row is left out of
  every shelf and count. Songs, a 500 000-row shelf, pages by key: `Library::tracks_counted` (kept
  per catalog revision) is its total, and the row after each page served is remembered
  (`CURSORS_AT_MOST`, 256, a revision) so the next page in order is `Library::tracks_from` that
  row, an index seek, and a jump is `Library::tracks` by offset. An album's songs are counted and
  read the same way. **A playlist is counted and paged in SQL, never loaded**: the Playlists shelf
  reads a page of names (`Library::playlist_names_within`) and their counts in one statement
  (`Library::playlists_servable_counted`), each count kept per catalog revision
  (`Shelves::served_counts`, every count of the revision, since a playlist's id is the catalog's
  own), so a playlist's `childCount`, its `shelf` and the total its pages carry read one kept
  figure, and a page of its songs is `Library::playlist_servable` at that offset
  (`five_hundred_playlists_of_a_thousand_rows_are_browsed_without_reading_an_entry`: every track
  row made unreadable, the Playlists shelf of 500 lists of 1 000 rows and the root still answer).
  A whole file is served only where its row is a local file whose
  extension names an `AudioKind`, and a file gone is 404; a cut only where its row is a local file
  with a known length (*A cut served as WAVE*). **What is counted is what is served**: every query
  a shelf or search reads (`songs_in_order`, `on_the_album`, `played_by`) asks
  `TrackQuery::servable`, so the library pages and counts those rows alone, and a playlist's
  rows are the library's `SHOWN_AND_SERVABLE` ones, what `is_served` (shown, and `served_as`
  describes) admits, a saved query's held to it after its own limit as its list was; `kind_of` reads the
  extension after the file name's last dot as the library's suffix test does, and every
  `AUDIO_EXTENSIONS` entry names an `AudioKind`, so a row the library admits is never dropped
  after it is counted, and `TotalMatches`, `childCount` and the rows a page returns agree
  (`a_catalog_holding_rows_it_cannot_serve_pages_what_it_serves_and_counts_the_same`,
  `every_extension_the_library_counts_names_a_kind_the_server_serves`). A search is the library's own (`searched_as`): a query becomes a typed `Search` in
  conjunctive form (at most `CLAUSES_AT_MOST`, 32, clauses of `ALTERNATIVES_AT_MOST`, 16, else
  unanswered) written as its text, so it is folded as the search box folds it and an artist is one
  artist however spelled: `=` is a whole name (`artist:="…"`, the artist by id), `contains` each
  word beginning a word of the column, `!=` and `doesNotContain` their denials; a text with no
  letter or digit, or `Present`, is unanswered. Songs read `tracks` by it, albums `albums` by
  its `album:` and `artist:` words, artists `artists` by `artist:`, both refusing a denial (a
  denied word over the grouped rows is not the container's own), and playlists answer `contains`
  on their name alone (`playlists_named`). A scope narrows the same queries the shelves browse
  (`songs_found`): under an artist the albums are `by_the_artist`'s (by or holding them, by year)
  and the songs `played_by` them (their own or credited, album then track), under an album
  `on_the_album`'s songs, under Artists every artist by name, the albums by or holding any artist
  and the songs by any (the library's `by_an_artist`), under Albums every album and the songs
  `on_an_album`, albums and songs by title
  (`a_search_under_artists_or_albums_finds_what_is_nested_below_and_nothing_loose`), each with the
  search's text beside the narrowing; under a playlist the
  songs are its entries narrowed by the text (`Library::playlist_servable` and
  `playlist_servable_counted` with it, so a saved query's playlist narrows its own query) in the
  playlist's order, hidden rows left out, paged in SQL (`played_from_matching`), and with no text
  `played_from` pages them under the kept count. **A word a `contains` or `doesNotContain` begins
  holds two letters at least** (`LETTERS_BEGUN_AT_LEAST`, `begins_with_enough_letters`, a
  playlist's name words too), else the query is unanswered, 708 as any query the catalog will not
  read: a one-letter prefix matches most of a catalog and ranks all of it
  (`a_search_word_of_one_letter_is_unanswered_and_one_of_two_is_read`). A whole name (`=`) of one
  letter is still read, being no prefix. **The shelves take no more than their share of the
  catalog's readers**: every `Catalog` call but `revision` takes a `Turn` of the `Shelves`'
  `ReaderShare` (`library.md`), half the pool, awaited at most `A_TURN_IS_AWAITED_AT_MOST` (5 s)
  and failed past it (`NoTurnToRead`, a SOAP `501` as any failure), so sixteen answers at once,
  each a root search's four ranked reads, leave the window readers of its own
  (`sixteen_root_searches_at_once_leave_a_window_read_answered_within_its_deadline`, which holds the
  ninetieth percentile to 25 ms and never the slowest: it reads under 0.3 ms with the share and 77 ms
  or more without it, while one preempted read alone passes 250 ms on a hosted Mac). `Offered` holds the running `MediaServer` for the window (*binary.md*'s `share-catalog-on-network` and `offer-name`), and `resonate offer` runs one with no window until interrupted (`offer::offer`).
- **A cut served as WAVE.** A song cut from a cue sheet is a span of a file and no byte range of
  it, so it is decoded and sent as WAVE, and the crate stays blind to decoding: the seam's `Pcm`
  (`decoded.rs`, `seek` to a frame of the cut and `next_block`, each with its own `Failure`) is what
  a catalog decodes through, and `AsWave::over(pcm, spec, frames)` is the `Read + Seek` it answers
  in `Opened`, so `poured` serves it as it serves a file, ranges and all. Its length is fixed when
  it opens, `wave_bytes(spec, frames)`: the header (`wave::header_holding` with the data's length,
  44 bytes, or 68 as `WAVE_FORMAT_EXTENSIBLE` above two channels as the renderer side writes it;
  `F32` is IEEE float) and every frame in the spec's word, S24 packed in three bytes, nothing
  resampled or dithered. A byte maps to a frame exactly, so a read wanting a frame other than the
  next asks `seek` and passes over the part of the frame before the byte; a decode that ends early
  is carried on as silence and one that runs past is cut, so the length named always holds
  (`a_range_into_the_middle_of_a_frame_seeks_to_that_frame_and_reads_on_in_order`,
  `a_decode_ending_early_is_carried_on_as_silence_to_the_length_named`). The binary's
  `Decoding` is `Decoder::open_span` over `Library::sources` (with `RegularFiles`) with its own output format, reopened
  for a source that cannot seek. **The size announced is the body's**: `waved` (the row's spec and
  duration) is the one source of both, `song_of` describing a cut as `AudioKind::Wave` (`audio/wav`,
  the path `song-N.wav`, `Content::Converted`) with `size` from `wave_bytes` over it and the body
  opened as `AsWave::over` that same spec; where the decoder's output would write another header
  (`waves_alike`, a file rewritten since its scan at another rate, word or channel count) the cut
  is not served, 404, rather than sent under a header contradicting the length named, and nothing
  is converted to fit. A cut with no known duration is not offered
  (`a_cut_is_served_as_a_wave_of_its_decode_and_a_range_answers_its_frames`,
  `a_cut_that_decodes_otherwise_than_its_row_says_is_not_served`). A search under Artists or
  Albums finds a sheet's cuts on their album and by their performer as it finds files
  (`a_search_under_artists_or_albums_finds_a_sheets_cuts_on_their_album_and_by_their_band`). The phones hold no
  cue sheets, so their catalog serves files alone.
- **Fuzzed** with the rest of the crate (`read_what_a_network_says`): an `M-SEARCH`, a request head
  through `routed`, a GENA head (a callback taken only at the sender, a timeout inside its bounds), a
  path, an object id read back as itself, a UDN, a `Range` span inside its length, a
  `SearchCriteria` reduced for every kind within `RELATIONS_AT_MOST`, and a SOAP request to either
  service answered against an empty catalog, the envelope and its DIDL each reading as XML.

## Media servers on the network, browsed

The client side of ContentDirectory: a NAS running MiniDLNA, Plex's or Jellyfin's DLNA server, or
another Resonate offering its catalog is found, browsed and fetched from here, since this crate
already speaks every part of it (SSDP, the description, SOAP, DIDL-Lite, plain HTTP on the local
network). Nothing here knows the provider seam: `resonate-dlna` (`providers.md`'s *A media server on
the network played in place*) turns it into a service played in place, so this crate's edges stay
core and `resonate-audio`.

- **Found as renderers are** (`MediaServers`, `servers.rs`): `ssdp::search` takes what it seeks
  (`Sought::Renderers`, `Sought::Servers`), so an `M-SEARCH` for `MediaServer:1` (`SERVER_TYPE`)
  takes only answers whose `ST` names a MediaServer, under the same `Heard` bounds, each an
  `ssdp::Answered` (the `LOCATION`, the sender, the UDN its `USN` names).
- **A server may name another of its own addresses, never this machine and never past the
  network** (`Sought::admits`): a renderer's `LOCATION` must be the sender's IP (`Located::is_at`),
  a server's is the sender's or any literal IP that could be another address of the sender
  (`Located::could_be_another_address_beside`: not unspecified, multicast or broadcast, loopback
  only where the sender is, and a neighbour, `neighbours::is_a_neighbour`, as the event callback
  asks of a subscriber), as a NAS on two networks or a server in Docker (its container's private
  address named, the host's answering) gives. A public, shared-address-space or documentation
  address is dropped from the answer, so one spoofed answer cannot make a search send requests to
  a port and path of its choosing off the network (`Addresses::admit` asks the same of every
  address a listing names, before any request to describe itself).
  `ServerFound::reached` describes such a server first at the sender, with the `LOCATION`'s port
  and path (`Located::at_ip`), and takes that where its UDN is the one the `USN` named; else at the
  `LOCATION`, taken only where the answer named a UDN (`Error::LocationUnvouched`) and the
  description names the same (`Error::DescribedAsAnother`), so nothing is posted to an address that
  does not describe itself as the device that answered
  (`a_location_that_cannot_be_reached_is_asked_for_on_the_address_that_answered_the_search`,
  `a_server_whose_location_names_another_neighbour_address_is_described_there_once_its_udn_agrees`,
  `a_location_naming_an_address_that_is_not_a_neighbour_is_dropped_and_a_private_one_is_kept`).
- `MediaServers::found` is one round, run only when asked (no thread, nothing
  multicast unasked): each location not yet held is described (`description::read_server`: the
  device whose `deviceType` names a MediaServer and holds ContentDirectory, else the first holding
  ContentDirectory, its control address on the description's host or `Error::NotAServer`), at most
  32 a round and 64 held; a server missing two rounds in a row is gone, a known UDN at a new address
  replaced, and the list answered in name order. The round's describing is bounded by
  `MediaServers::describing_within` (`DESCRIBED_ROUND_WITHIN`, 10 s), each description given what
  is left (`a_round_over_five_silent_media_servers_is_over_at_its_deadline`). `MediaServers::server(udn)` is a held server, else
  one more round, else `Error::NoSuchServer`: a server queued in an earlier run is found again by its
  UDN wherever it now answers (`a_server_that_leaves_is_gone_after_two_searches_miss_it_and_then_is_said_not_to_answer`).
- **Browse is paged** (`ServerFound::page_of_children`, `children`): `BrowseDirectChildren` with
  `StartingIndex` and `RequestedCount` (`BROWSED_A_PAGE`, 200, or less by `paged_by`), each answer's
  `NumberReturned` moving the index on and `TotalMatches` saying when it is whole; a server that
  answers fewer than asked is asked again from where it stopped, one that says no total is asked
  until it returns nothing, and a listing stops at `ENTRIES_A_LISTING_AT_MOST` (5 000) or
  `PAGES_AT_MOST` (25) asks. `metadata` is `BrowseMetadata`; `songs_named` is `Search` from the root
  for audio items whose title, artist or album contains the words, quoted as the criteria grammar
  asks (`criteria_for`), and a server without `Search` faults it. Each call is given
  `BROWSE_ANSWERED_WITHIN` (10 s) whole, since a NAS asked for 200 entries is slower than a renderer
  asked its position (`soap::call_within`)
  (`a_media_server_answering_the_search_is_listed_by_its_name_and_browsed_page_by_page`).
- **DIDL-Lite is read, never trusted** (`listing.rs`): the `Result` text through `roxmltree` with no
  DTD and `NODES_AT_MOST`, a root that is no `DIDL-Lite` `Error::NotAListing`, elements matched by
  their local name so a server's prefixes do not matter. A `container` needs an id and a title; an
  `item` an id, a title, a class under `object.item.audioItem` (a picture or a film is passed over)
  and one `http-get` `res`. An `ObjectId` is the server's own spelling, kept as given and refused only
  when empty, longer than 1 KiB or holding a control character. Text is cut at
  `TEXT_CHARS_AT_MOST` (512) letters with control characters made spaces; `upnp:artist` is the
  performer's (no role or `Performer`) before any other, then `dc:creator`. A `res` or `albumArtURI`
  is joined against the description's address and **taken only on one of the server's own
  addresses**, so a listing cannot point a fetch at another machine or a loopback service: the host
  the description was read from and the one that answered the search, else another address the
  listing names that could be the server's (as above) and whose description, asked for at the
  description's port and path, names the same UDN (`Addresses::admit`, each such host asked once a
  server and at most `OTHER_ADDRESSES_TRIED_AT_MOST` (4) of them, each answer kept, shared by every
  clone of the `ServerFound`); the reader itself is pure (`listing::read_from` takes the
  `Origin`, whose `also_serving` asks)
  (`a_song_on_another_address_describing_the_same_server_is_played_and_one_describing_another_is_not`).
  A `res` carries its type, size, `duration` (`H:MM:SS`, a fraction in digits or `F0/F1`,
  `length_of`), rate, channels and bits; `Item::played_from` is the first not marked
  `DLNA.ORG_CI=1`, so the original is played before a server's transcode
  (`the_original_is_played_before_a_converted_copy_and_an_address_on_another_host_is_passed_over`).
- **A song is fetched as stored, by range** (`Fetched`, `fetched.rs`, hand-written over `httparse`
  like every exchange here): `GET` with `Range: bytes=N-` and `Accept-Encoding: identity`, a `206`
  whose `Content-Range` starts where asked (its whole the length), or a `200` with its
  `Content-Length`, passed over to `N` where it is no more than 64 MiB in; a range answered
  elsewhere is `Error::RangeMisanswered`. **A chunked body is read through its chunks** (`Chunk`,
  a size line at most 1 KiB, a malformed one `InvalidData`, one closed before its last chunk
  `UnexpectedEof`), and since it declares no length a server answering chunked and ignoring the range
  knows no `length` (a seek from the end is `Unsupported`) and every seek reads through from the
  start, the same 64 MiB bound
  (`a_chunked_song_is_read_whole_and_a_seek_reads_through_to_where_it_lands`). A seek drops the answer and
  the next read asks from there; reads wait `SILENT_AT_MOST` (15 s) each, a connect
  `CONNECTED_WITHIN` (3 s). **An answer ending under `length` is asked again from the place**
  (a server capping each `206`), at most `ASKED_AGAIN_AT_MOST` asks with no byte between them, then
  `UnexpectedEof` (`a_server_capping_every_partial_answer_is_asked_again_from_where_it_ended`).
  `ServerFound::fetched` and `picture` (a cover, `ANSWER_BYTES_AT_MOST`)
  refuse an address off the server's host
  (`a_song_found_on_a_server_is_fetched_as_served_and_seeks_by_range`).
- **Fuzzed** (`read_a_listing`, the `dlna` target): any text as DIDL-Lite and as a SOAP answer to Browse
  whose `Result` is read again, holding every entry to an id and a title, every song to a
  `res` it plays from, and every address to the server's host or the one other host its `Origin`
  admits; with the duration and
  `Content-Range` readers. Its seeds are listings written by hand in MiniDLNA's, Plex's, Jellyfin's
  and this crate's own shapes, and
  `every_servers_listing_a_fuzz_seed_holds_reads_as_songs_played_from_that_server` holds them to
  reading. `read_what_a_network_says` reads an SSDP answer for either kind and a server's
  description too.
- `tests/browsed.rs` browses this crate's own `MediaServer` over loopback: found by its typed name,
  the root's four shelves, a page of three songs from the third with `TotalMatches` eight, every
  song read three a page, a song's bytes whole and from a seek, a search, and a server dropped
  gone after two rounds. `tests/elsewhere.rs` serves a hand-written one on `127.0.0.1` and `::1`
  (two addresses every host's loopback holds) to hold a `LOCATION` on the other address, a song on
  the other address, a host describing another device, and a chunked song.

## On the phones

The phones reach renderers through the same seam: `resonate-mobile` holds one `Network` per
`MobilePlayer` beside one `Casting` (`rendering::Kinds`, resting from the start,
`Searching::on_the_network`), and `output::player` builds every zone's engine over `Beside`
wrapping Oboe or RemoteIO and adding both (`Beside::over(phone, upnp).and(cast)`, `cast.md`'s *On
the phones*), so a renderer is one more sink to each zone as on the desktop, with the same queue,
DSP, handover, clock and volume.
Renderer sink ids come from the one `Network`, so `Zones::send` sees two zones asking one renderer
as one sink and refuses it to a second while the first holds it bit-perfect (`audio.md`).

- **The boundary** (`mobile.md`'s *Zones*): `look_for_renderers(on)` is `look(FirstSearch::Behind)`
  or `stop_multicasting` (`RenderersUnreachable` where no `Network` could be made, `RendererSearch` where the
  stream server could not start; it looks for Cast receivers too), `looking_for_renderers`,
  `renderers()` (a `NetworkRenderer` per renderer known: `node`, the `upnp:` node name; `name`;
  `host`; `kind`, and one per Cast receiver beside them), and
  `select_zone_renderer(zone, node)`, which refuses a node not listed (`UnknownRenderer`), sends
  `SetSink` with the node (or none) and keeps it beside the zone. `PlayerZone` carries `renderer`
  and `renderer_name` (the name the network gives now, else the one kept). Nothing searches unasked:
  a phone's *Find renderers* switch is off by default, and `MobilePlayer::new` searches only where a
  zone was kept on a renderer, which the engine follows once the search finds it.
- **Multicast on the phones.** Android sends an app's SSDP but its Wi-Fi may filter multicast
  arriving unless a `MulticastLock` is held; the answers to a search are unicast, and Kotlin holds
  one while the boundary searches all the same, as sync does (`android.md`). iOS
  refuses multicast from an app's own socket without `com.apple.developer.networking.multicast`,
  which a free signing cannot carry, so an iPhone signed so finds no renderer (`ios.md`,
  `BLOCKED.md`): an iPhone with no search answer takes a renderer by address all the same, and
  `add_renderer_address` starts the network reaching addresses with no search sent
  (`look_at_addresses`), so neither a free signing nor a network that drops multicast needs the
  *Find renderers* switch for it; removing the last address with the switch off rests the network
  (`a_renderer_added_by_address_is_listed_without_a_search_and_forgotten_with_it`,
  `turning_the_search_off_keeps_the_renderer_given_by_address`). Each phone's zones sheet has an
  *Add a renderer by address* row (a text field and the list added, each removable), the list kept
  by Kotlin and Swift (`renderer-addresses`) and added again at start. The renderer's answers and the stream the renderer fetches are unicast.

- **What a renderer plays is tried and kept on the phones too.** `learn_what_renderer_plays(node)`
  (blocking, up to a minute and a half, for the caller's worker) finds the node among the UPnP
  renderers and then the Cast receivers (`Kinds::learn`), tries it, keeps the `Plays` in the document
  catalog's `renderers_learnt` (step 35, `RENDERERS_KEEP_WHAT_THEY_PLAYED`: `node` primary, the
  `name`, the trials' spellings and `learnt` in Unix seconds; a spelling a later build kept is passed
  over), teaches both kinds the whole map again (`Rendering::taught_from`, also called once as
  `MobilePlayer::new` makes the network) and answers a `TrialHeard` per trial (whether it played and
  the sentence, the `renderers` area's words). A renderer playing is `RendererInUse`, a node not
  listed `UnknownRenderer`, any other failure `RendererUnlearnt` or `ReceiverUnlearnt`.
  `renderers_learnt()` lists what is kept (`RendererLearnt`: node, name and *Plays …*) and
  `forget_what_renderer_plays(node)` drops one and teaches again. Each phone's zones sheet opens
  *What renderers play*: every renderer found and every one kept, with *Try* on those found
  (one at a time, the trials said as they come back), *Forget* on those kept and what each was
  heard to play (`NetworkRenderers.learn` on Android, `Library.learnWhatRendererPlays` on iOS, both
  off the transport's lane)
  (`what_a_renderer_was_tried_with_is_kept_listed_and_forgotten`,
  `a_catalog_of_before_renderers_were_tried_keeps_its_songs_and_gains_the_table`).

- **A phone offers its own catalog as the same MediaServer** (`offering.rs`), turned on by the
  listener alone. `Shelves` fills `Catalog` over the phone's document catalog, never `Library`: it
  reads the search index (`Searching::index`, rebuilt once a catalog revision and shared, behind an
  `Arc`, with the boundary's own reads), so the tree is the phone's own grouping: Artists by name
  (an artist, then the albums holding them, newest first as the phone's artist page orders them),
  Albums by title, an album's songs in album order, Songs by title, Playlists by name and a
  playlist's songs in its order (a saved search's as its search finds them, `Searching::saved`).
  Only a song whose URI is a granted
  document (`location`) and whose name, else URI, names an `AudioKind` is offered
  (`served_as`, also the catalog connection's `served(uri, name)` SQL function), in every shelf
  and count; an album or artist holding none is left off, and so is an artist with no name.
  **A playlist is counted and paged in SQL, never loaded**: the Playlists shelf reads a page of
  names (`Shelves::playlists_paged`), every playlist's count is one `GROUP BY` over the rows whose
  document is served (`Shelves::counts_in_sql`, kept in the `View`, so per catalog revision), a
  saved search's counted from its search once and kept beside them, and a page of a playlist's
  songs is the served rows at that offset in position order (`Shelves::playlist_songs`), so a
  playlist naming a song twice pages every row it counts and `TotalMatches`, `childCount` and the
  rows a page returns agree
  (`a_catalog_holding_rows_it_cannot_serve_pages_what_it_serves_and_counts_the_same`,
  `a_playlist_that_names_a_song_twice_pages_every_row_it_counts`,
  `five_hundred_playlists_of_a_thousand_rows_are_browsed_without_loading_an_entry`: the `View`'s
  loaded lists stay empty). Artists, albums and Songs page the `View`'s sorted rows by slice, the
  index being built once a catalog revision for the boundary's own reads too, so no browse reads
  the whole table; a search narrowed by text under a playlist reads its rows through
  `Shelves::listed` (at most 32 kept a view).
  **A song's bytes come through the same `Sources` the engine reads**, so a granted document is
  opened by the descriptor the front end hands over (`mobile.md`'s *Granted documents*), never a
  path; one that will not open is 404. Its `res@size` is the size the scan recorded
  (`documents.size`), left out where none was. A song and a playlist are named by their rows' ids; an album
  or an artist has no row, so its id is a 64-bit FNV-1a of its grouping key (the album key, the
  folded artist name; `named`), the same across runs while the key stands, and a second group
  hashing to a taken id is left off with a warning. A cover is the album's artwork track's picture
  (`pictured`), its type sniffed. **A search is answered in memory** over the index's folded fields
  (`Wanted`): `=` a whole folded name, `contains` each word beginning a word of the field, `!=` and
  `doesNotContain` their denials (an album's and an artist's read against their own title and
  artist, so a denial is answered there too), `exists` whether the field holds anything; a song's
  artist is its artist or its album artist; a text with no letter or digit is unanswered, and so is
  a word a `contains` or `doesNotContain` begins of fewer than `LETTERS_BEGUN_AT_LEAST` (2) letters
  (`begins_with_enough_letters`), a whole name (`=`) of one letter still being read
  (`a_search_word_of_one_letter_is_unanswered_and_one_of_two_is_read`). **Every `Catalog` call but
  `revision` takes a `Turn` of the `Shelves`' own `ReaderShare`** (the phone's catalog is one
  connection, so it holds `READERS_SHARED_AT_MOST` (4) turns, not the library's half pool), awaited
  at most `A_TURN_IS_AWAITED_AT_MOST` (5 s) and failed past it (`Error::NoTurnToRead`), so a burst
  of searches queues at the share and leaves the boundary's reads their own
  (`sixteen_root_searches_at_once_leave_a_window_read_answered_within_its_deadline`). A search
  under a container narrows it to what that container's shelf holds before the text is weighed
  (`songs_within`): under an artist the albums their shelf lists and their songs (`songs_by`, the
  rows of their artist group on those albums in that order, then the rest of theirs by title),
  under an album or a playlist its songs in its own order, under Artists every artist, the albums
  any artist's shelf lists and the songs of any artist offered, under Albums every album and the
  songs on one, each by title (`View`'s `songs_by_an_artist`, `songs_on_an_album` and
  `albums_by_an_artist`, made once a view); an id no group or row holds finds nothing.
  `share_catalog_on_network(on)` starts or stops it (`CatalogNotOffered` where the server cannot
  start; asking for what already holds does nothing) and `catalog_shared_on_network` answers
  whether it runs; `name_catalog_on_network(name)` is the phones' `offer-name`: it keeps the name
  as `ServerName` folds it (answering it, empty for the catalog word), and a running server is
  stopped and started again under it on the caller's thread, the farewell before the new
  announcement, while a resting one holds it for the next start (`Offered::rename`,
  `a_name_typed_on_the_phone_names_the_catalog_and_its_root_on_the_network_at_once`); `Offered` keeps the UDN in the player's folder as `media-server-udn`
  (`kept_udn`, as the binary's), the port is the system's choice each start, and `shutdown` stops
  it. Each phone's *Audio output* page has *Offer the catalog on the network* (off by default, kept
  as `share-catalog-on-network` and applied as the player opens) and *Name on the network* (empty by
  default, the catalog word, kept as `offer-name` and told before the switch as the player opens). **Android holds a
  `MulticastLock` of its own** (`resonate-catalog`, beside the renderers' and sync's) while it
  offers, since an `M-SEARCH` arrives multicast (`android.md`). **An iPhone signed for free is
  offered but not found**: joining the SSDP group and announcing are multicast from the app's own
  socket, which needs the entitlement a free signing lacks, so the server runs and answers a control
  point given its address, and nothing finds it; the switch stays, its note saying so, as *Find
  renderers* stays (`ios.md`)
  (`the_phones_catalog_is_browsed_as_artists_albums_songs_and_playlists_paged_and_whole_files_only`,
  `a_song_is_described_by_its_row_and_served_through_the_documents_seam_and_a_cover_by_its_album`,
  `a_search_from_the_network_is_answered_over_the_folded_catalog_and_an_unreadable_one_is_not`,
  `the_switch_offers_the_phones_catalog_under_one_kept_name_and_takes_it_off_the_network`, the last
  over loopback sockets the test harness holds, so nothing reaches the network).

`crates/resonate-mobile/src/rendering.rs` proves it over a fake on loopback (an SSDP answer, a
description with AVTransport alone, SOAP recording actions): the search lists the renderer, a zone
bound to it is sent `SetAVTransportURI` and `Play`, keeps it in the catalog, stays on it through a
route reset, and leaves it (`Stop`) when bound to none, and resting forgets it
(`a_renderer_found_on_the_network_is_listed_and_a_zone_bound_to_it_plays_there_and_is_kept`); a
zone kept on a renderer reopens wanting it and names it as kept until it is found
(`a_zone_kept_on_a_renderer_reopens_wanting_it_and_names_it_as_kept_until_it_is_found`).

## Proof

`crates/resonate-upnp/tests/renderer.rs` runs a fake renderer on loopback: an SSDP answer, a
chunked description, SOAP endpoints recording every call, and a fetcher that reads the offered
address once played and answers `RelTime` from what it read. It holds discovery and the sink
offered (`a_renderer_answering_the_search_is_described_and_listed_as_a_sink`), the call order and
escaping, a drain told, the volume turned and the served bytes exactly as written
(`a_stream_on_a_renderer_is_offered_by_address_played_paused_drained_and_stopped_and_fetched_as_written`),
a WAVE played through a real `Player` reaching the renderer bit for bit
(`a_song_played_through_the_engine_to_a_renderer_reaches_it_bit_for_bit`), a pause and a volume
change reaching it within `SOONER_THAN` (400 ms) and the song resuming bit for bit after the pause
(`a_pause_and_a_volume_change_reach_a_renderer_at_once_and_the_song_resumes_bit_for_bit`), an
equaliser dragged through six steps restarting the stream exactly once (one `Stop`, two addresses)
within `RESTARTED_WITHIN` of the last step with the fresh address carrying the song at the new
level and a volume change after it leaving it alone
(`an_equaliser_change_dragged_on_a_renderer_restarts_its_stream_once_from_where_it_is_heard`), the
same for a ReplayGain mode and a trim
(`a_replay_gain_change_on_a_renderer_restarts_its_stream_and_the_fresh_address_carries_it`), and a
seek sending `Stop`, `SetAVTransportURI` with a fresh address and `Play` within it, the new fetch
carrying the song from where it landed and nothing before
(`a_seek_on_a_renderer_stops_it_and_offers_a_fresh_address_starting_where_it_landed`). The fake
stops reading a fetch on `Stop` and fetches each new address afresh, as a renderer does.

The fake takes a `Profile`: the `Sink` string `GetProtocolInfo` answers and whether the description
adds OpenHome's `Product`, `Playlist` and `Volume` (answered under `/oh/`, recorded apart from
AVTransport's calls). With FLAC offered, a song played through a real `Player` arrives as `fLaC`
smaller than its PCM, offered as `audio/flac`, and decodes through the codec crate (and through the
`flac` tool where installed) to bytes containing the song
(`a_song_played_to_a_renderer_taking_flac_is_sent_flac_that_decodes_to_the_samples_played`); a 5.1
S24 stream to a renderer stating `channels=6` comes back from FLAC sample for sample and arrives
as a `WAVE_FORMAT_EXTENSIBLE` stream with mask `0x3F` and packed words
(`a_renderer_that_states_channels_is_sent_all_six_of_a_surround_stream_in_flac_and_in_wave`); a
renderer stating nothing is offered stereo alone; S24 stereo at 44.1, 88.2 and 96 kHz returns from
FLAC bit for bit and 192 kHz is offered as WAVE
(`flac_carries_twenty_four_bits_up_to_ninety_six_kilohertz_bit_for_bit_and_wave_the_rates_above`,
`a_rate_flac_cannot_carry_is_sent_as_wave_to_a_renderer_taking_both`); a renderer stating
`audio/flac;rate=` 176.4, 192 and 352.8 kHz is sent FLAC that returns bit for bit through the codec
crate, whose STREAMINFO names the rate, and through the `flac` tool (CRCs included) where installed,
a short last block of 100 frames and one of 16-bit size included
(`flac_above_ninety_six_kilohertz_is_sent_where_the_renderer_states_the_rate_and_comes_back_bit_for_bit`); a renderer taking FLAC alone and stating no rate is offered up to 96 kHz, a renderer named to
`Network::vouch` is sent 192 kHz FLAC that returns bit for bit, a vouch for another UDN changes
nothing, and a vouched renderer taking FLAC and WAVE is sent FLAC where it would be sent WAVE
(`a_renderer_taking_flac_alone_is_offered_it_above_ninety_six_kilohertz_only_when_the_listener_vouches`,
`a_vouched_renderer_taking_flac_and_wave_is_sent_flac_at_a_rate_it_would_otherwise_be_sent_as_wave`); a renderer that plays everything is
learnt to play all eight trials, told `Reformatted`, then offered 384 and 352.8 kHz FLAC and 5.1 and
7.1 at 96 kHz and sent 192 kHz FLAC and six channels that come back bit for bit
(`learning_what_a_renderer_plays_offers_exactly_what_played_and_it_is_then_sent_high_rate_flac_and_six_channels_bit_for_bit`),
one that stops with `ERROR_OCCURRED` on what it cannot decode is learnt to play none of it and is
offered nothing more (`a_renderer_that_stops_on_what_it_cannot_decode_is_learnt_to_play_none_of_it`),
one decoding at most 192 kHz and six channels is offered 5.1 up to 96 kHz, not at 192 kHz, no 7.1 and
no 384 kHz, and its 7.1 at 96 kHz is not tried
(`a_renderer_is_offered_surround_up_to_the_rate_it_played_it_at_and_high_rates_in_stereo_alone`),
and one a stream holds is not tried while teaching a learnt map offers it at once and teaching it
away takes it back (`a_renderer_a_stream_holds_is_not_tried_and_teaching_what_was_learnt_offers_it_at_once`);
an OpenHome renderer reads
its volume in steps of `VolumeMax` and is turned and muted through `Volume` alone, with no
RenderingControl call and no `Playlist` call
(`a_renderer_offering_openhome_volume_is_turned_through_it_and_its_playlist_is_left_alone`).

A renderer given by address is proved against the same fake with a search that hears nothing (a
socket nobody answers on): listed once the resting network looks and no search answered
(`a_renderer_given_by_the_address_of_its_description_is_listed_though_the_search_hears_nothing`),
kept and described once through searches that miss it
(`a_renderer_given_by_address_stays_through_every_search_that_misses_it_and_is_described_once`),
added to a looking network and removed with its address, each told
(`an_address_given_to_a_looking_network_lists_the_renderer_at_once_and_forgetting_it_removes_it`),
one sink where the search and the address both reach it and kept when the address goes
(`a_renderer_both_found_by_the_search_and_given_by_address_is_listed_once_and_kept_when_the_address_goes`),
an address nobody answers at refused yet held
(`an_address_that_is_not_answering_is_refused_to_a_looking_network_and_still_held_for_the_next_search`),
a search that cannot be sent no failure where an address is held
(`a_network_that_cannot_send_its_search_still_reaches_the_renderers_given_by_address`), and rest
forgetting the renderers and keeping the addresses
(`resting_forgets_the_renderers_and_keeps_the_addresses_to_reach_again`); the boundary's twin is
`a_renderer_added_by_address_is_listed_without_a_search_and_forgotten_with_it`.
