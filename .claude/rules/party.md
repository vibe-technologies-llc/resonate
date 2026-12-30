---
paths:
  - "crates/resonate-sync/src/party/**"
  - "crates/resonate/src/party.rs"
  - "crates/resonate/src/party_room.rs"
  - "crates/resonate/src/party_streamed.rs"
  - "crates/resonate-engine/src/seat.rs"
  - "crates/resonate-ui/src/views/party.rs"
  - "crates/resonate-mobile/src/together.rs"
  - "crates/resonate-mobile/src/party_streamed.rs"
---

# Listening parties

A party is one room on the sync server, its key passed as a link, QR code or code. The host plays,
and each guest hears the same song at the same moment **from their own copy or a service they already
have, and failing both from the host's copy, or another guest's where the host holds none**, carried
to it sealed under the party's key (*A song the guest holds no copy of*, below). A guest with none of
these sits that song out.

## What is where

- **`resonate-sync/src/party/`** holds what all three front ends share, in plain numbers since this
  crate may not see the engine: `key` (salt `resonate-party/1`, so the same bytes are a different room
  than anything else), `clock`, `said`, `follow` (pure), `service` (one connection), `seat` (the loop
  that joins them over the `PartySeat` and `PartyFinder` traits, tested with a fake seat on a real
  server in `crates/resonate-server/tests/together.rs`), `stream` (the host's copy of a song carried
  to a guest, below).
- **`resonate_engine::Seat`** is the ordered commands on a `Player`. It sees no party.
- **`crates/resonate/src/party.rs`** (with `party_room.rs`, the window's one party, behind `ui`) and
  **`crates/resonate-mobile/src/together.rs`** each implement `PartySeat` and `PartyFinder` over their
  own catalog, since those crates may not see each other. On the phones a party, like the desktop's,
  refuses where online is off (`Error::OnlineOff`, `party_settings`).
  `resonate_providers::found_exactly` is the strict search both use.

## The room's seats

A guest mints one random seat token for the life of its `Party` and sends it with every `Room`
frame, so the server binds the guest's `DeviceId` to it on the first join and refuses a second guest
who names the same id (`server.md`). A reconnect sends the same token; a new `Party` is a new id and a
new token, so a guest who leaves and comes back through the link is a new member. One client address binds only so many seats of a room (`server.md`), past which a new place is `Busy`, so a holder of the link cannot take them all. A build older than the seat sends none: the server holds its id against any second join while its session is live, but the id is free once the session has gone, so another guest knowing the id (every guest is told every id) could take it in the gap of a reconnect, and the old build's own reconnect gets its place back the same way; that gap is the price of older builds still joining, and closes as those builds leave use.

## The clock

Each seat pings the room once a second and sets `ServerClock` from the **quickest answer of the last
60 s** (`RoomPong`'s nanos come from the server's monotonic clock, since `now()` is wall seconds). A gap
over 10 s, a suspended machine, forgets the window, and **so does every `RoomWelcome`**
(`ServerClock::forget_what_was_measured`): that clock counts from the server process's start, so a
server restarted between two sessions reads from another origin, and a quick answer of the old
process kept in the window would put a guest off by its whole uptime
(`a_party_whose_server_restarted_reads_the_new_servers_clock_alone`). Min-RTT removes queueing but not a path's asymmetry,
so the error between two people is bounded by half their round trip, not known.

**Measured**, `RESONATE_PARTY_SERVER=wss://resonate.tecnio.dev/ cargo nextest run -p resonate-server
together::the_clock_of_two_seats --no-capture`: from one machine through the Cloudflare tunnel, a 76 ms
round trip and two clocks 0.13 ms apart on average, 0.5 ms at most, over 45 s. Two real players on one
local PipeWire graph and a loopback server stood 0.02 ms apart, steady, for a whole song (`apart_ms` in
`resonate_sync=trace`). People in different places differ by up to half their round trip, some tens of
milliseconds, which the room's own clock cannot see; a time server measures it (below). The aim is
friends in different places, not two speakers in one room. A song whose copies differ (another master,
leading silence) lines up by time, not waveform.

## Measuring the offset

**Each seat asks a time server too, so two people's error is measured rather than bounded**
(`party/time.rs` weighs, `party/utc.rs` asks, a device's alone under `resonate-sync`'s `device`). The room's clock leaves each seat wrong by the asymmetry of its own path to the
party's server, unknowable from that path; a nearby time server reached over a quick path is off by far
less. So each seat runs `keep_utc` beside its session: SNTP over UDP to `party-time-server` (the
binary's key, `PARTY_TIME_SERVER` in core, `time.cloudflare.com`, anycast so it is near everyone; blank
asks none; the phones ask that one), four asks two seconds apart, then one every `TIME_ASKED_EVERY`
(64 s), and keeps the quickest of the last eight answers (`UtcClock`). **A request names nothing**: a
version 4 client packet, empty but for a random 8-byte transmit stamp, which the answer must echo in its
origin field (mode 4, stratum 1 to 15, not unsynchronised), so a forged or stray answer is passed over.
Each seat then knows `D`, how far its reading of the party's clock stands from UTC
(`PartyTimed::of`: the raw `server_ahead_by` less what the time server says, with both round trips).

- **The host tells its `D`** as `PartySaid::Timed` (wire tag 7: signed nanos, then the two round trips)
  every `TIME_TOLD_EVERY` (10 s) on the ping tick and to each member as it arrives
  (`tell_the_time`). A build without it refuses tag 7 as any unknown tag, so an older guest weighs
  nothing and follows as before.
- **A guest weighs its own `D` against the host's** on every ping and on every `Timed`
  (`weigh_the_time`, `PartyApart::weighed`): the difference is how far its reading of the party's
  clock stands from the host's, shown as `PartyShown.apart`. **It is put right only where the
  measurement beats the bound**: both time servers answered within `TIGHT_ROUND_TRIP` (30 ms), the
  time servers' half round trips together are less than the party server's, and the difference is
  within what those two bounds together allow (a larger one means a time server is wrong, not the
  path). Then `ServerClock::correct_by` moves both `to_server` and `from_server` by it; what the
  pings measured (`server_ahead_by`) is never moved, so the next weighing starts from the raw
  reading and cannot chase its own correction.
- **The host is never corrected, and a new host forgets the old one's figure**: taking over, or a
  guest hearing from a new host, clears the figure, the correction and `apart`
  (`forget_the_hosts_time`). No time server (blank, or `online` off on the desktop, where
  `Config::party_time_server` answers none) leaves `apart` empty and the party as it was.
- **A figure carries its doubt**: `PartyApart::doubt` is half of each of the four round trips it
  was read over (both seats' to the party server and to their time servers), the bound past which
  a difference cannot be the paths' asymmetry, the same sum `plausible` weighs.
- `crates/resonate-server/tests/together.rs` serves SNTP on loopback: two seats asking one server
  read apart by no more than the doubt, a guest whose server runs 50 ms late is shown -50 ms within
  the doubt once that doubt is under half the gap and not moved, since loopback's path leaves
  nothing to beat; neither bound is a figure fixed for an idle machine, so a loaded one passes as an
  idle one does
  (`two_seats_asking_one_time_server_are_shown_apart_by_nothing_worth_hearing`,
  `a_guest_whose_time_server_runs_late_is_shown_the_gap_and_not_moved_past_what_its_path_allows`,
  `a_party_with_no_time_server_weighs_nothing`). Not yet measured between two real places.

The window says the gap beside the round trip on the party card, a tenth of a millisecond, signed,
and whether it was put right (`apart_said`); `resonate party` says it when it moves 5 ms or its
correction changes; the phones read `ListeningParty.apart` (`PartyClockApart`): Android's footnote
under the round trip, iOS's `PartyRoundTrip` (kept apart from `party` as the round trip is).

## A song the guest holds no copy of

**A guest that holds neither the song nor a service with it hears the host's copy, carried seat to
seat, and where the host holds none, the copy of another guest who does** (`party/stream.rs`). **The
host serves first and brokers the rest**: the room is a star (`server.md`), so the host is the one
seat every guest already reaches and the one that can introduce two guests, and a guest serves another
only under a ticket the host minted for that pair (*Another guest's copy*, below). The host is asked
first and serves whatever it holds; another guest is named only for a row of the party's window the
host serves none of, as a host plays a row it holds no file of (a `party:` row streamed to it before
it took the party over, `Party::hand_over`), or whose own copy would not read.

- **The finder's last resort.** `held_or_streamed` asks `PartyFinder::found`, then
  `PartyStreams::streamed(row)` and `PartyFinder::streamed` with what it answers, for the song taken
  up and the songs found ahead alike, so the next songs are fetched before they are reached as the
  finder already looks ahead. `PartyFinder::streamed` and `PartySeat::served` answer none by default,
  so a front end that implements neither sits the song out as before.
- **Asking to be served.** The first time it needs a song, a guest says `PartySaid::WouldStream`
  (tag 8) to the host, and again after every `RoomWelcome` and to a host it newly hears from; the host
  answers that guest alone `PartySaid::Serving` (tag 9: a ticket, at most `CANDIDATES_TOLD_AT_MOST`
  (8) addresses and whether the server relays to it), only for a member present. The ticket is random,
  one per member, the same however often it is asked, and forgotten when the member leaves or is turned
  out (`Streaming::forget_member`), so **only a member in the room now is served**
  (`a_guest_turned_out_of_the_room_is_streamed_nothing_more`). A guest waits
  `SERVING_LEARNT_WITHIN` (5 s) for it once; a host that never answers (a build without streaming
  refuses tags 8 and 9 as any unknown tag) is not waited on again until a `Serving` arrives, so a
  guest of an older host sits the song out as before, a few seconds later at most. **A party over
  waits on nobody**: a session ending for good (turned out, the room ended, no such party) marks the
  streams over (`Streaming::end`) before it shows the end, and leaving does too (`Streaming::stop`),
  so an ask already waiting for a `Serving` lets go at once and a later one answers none without
  asking, rather than a finder thread outliving the party by those 5 s
  (`an_ask_waiting_on_the_host_lets_go_as_the_party_ends_or_is_left_and_none_waits_after`). A party
  that ended still hands back a song it already holds
  (`a_party_over_still_hands_back_a_song_it_already_holds`); leaving lets every song go.
- **The connection is QUIC, the peers' machinery under the party's key** (`sync.md`'s *Peers*):
  the party's own endpoint on a dual-stack socket (`peer_socket`) wrapped in a `Reflector`, a
  certificate from a seed the party key derives (`peer`, under the party's salt;
  `PeerIdentity::of_seed`), checked both ways against the party's public key, never a pairing's, so
  only someone holding the link completes a handshake and nothing of the listener's own devices,
  ledger or catalog is reachable through it
  (`a_partys_peers_prove_themselves_by_a_key_of_their_own_and_never_by_a_pairings`). The guest dials
  the host's candidates (its interface addresses and, with the server on loopback, loopback, at the
  endpoint's port) within `DIRECT_DIAL_WITHIN` (3 s), and what a punch answers (below), then the
  host's relayed address within `RELAY_DIAL_WITHIN` (10 s). A guest's endpoint accepts only while
  the host has vouched a member to it (*Another guest's copy*); the host's accepts while it hosts.
- **Two seats behind address translation are punched together, as personal sync's devices are**
  (`sync.md`'s *Peers*): the room introduces, each seat learns its public address by STUN, both send
  toward each other at once, and the guest's connection is the one used. A front end hands the party
  the STUN server its sync names (`Party::learn_the_public_address_from`, the desktop's `sync-stun`, the phones' sync STUN setting
  as `party_seated` seats the party;
  blank asks none), and the seat asks it out of the party endpoint's own port through its
  `Reflector`, keeping the answer, or the silence, for `PUBLIC_ADDRESS_KEPT_FOR` (30 s) so every
  punch in that window shares one lookup; the name is resolved as personal sync resolves it
  (`resolved`). **The party loop never waits on STUN**: a guest learns its address on the task
  dialling, a host on a task of its own, each handing the loop `Asked::Punch` to say. As a guest
  begins its direct dial it says `PartySaid::Punch` (tag 10, a `PartyPunch`: who says it, to whom,
  the wall second it was sealed at and at most `CANDIDATES_TOLD_AT_MOST` addresses, the public one
  first) to the host, **only where it learnt a public address**, so with none nothing changes. The
  host acts on it only from a member present, and the host sends QUIC toward each address it names
  for `PUNCH_DIALLED_WITHIN` (5 s), a dial whose only purpose is to open its own mapping (the guest
  refuses it), and answers that guest a `Punch` of its own candidates and public address, where it
  has any to name. The guest dials every address the answer adds beside the ones it is dialling, and
  an answer that adds one keeps the direct dial open `PUNCH_ANSWER_DIALLED_WITHIN` (5 s) from its
  arrival; a guest that punched waits out `DIRECT_DIAL_WITHIN` for an answer even with no candidate
  to dial. **A punch is acted on only where it opens under the party's key and was said for this
  pair, lately, once** (`Punches::heard`): a `PartyPunch` whose sender is not the member the room
  names, whose addressee is not this seat, sealed more than `PUNCH_SEALED_WITHIN` (2 minutes) either
  side of this seat's clock, or heard already (`fresh::HeardOnce` over the sealed blob, at most
  `PUNCHES_HEARD_AT_MOST`) dials nothing, and a host answers one member at most once every
  `PUNCHES_ANSWERED_AT_MOST_EVERY` (2 s), at most 64 at once (`Punches::may_answer`); an address
  unspecified, multicast, broadcast or in 240.0.0.0/4 (where the relay's synthetic addresses lie)
  or at port 0 is never dialled (`dialled_toward`), so neither the server nor a member can make a
  seat send far or into the relay
  (`a_punch_replayed_under_another_pair_late_twice_or_another_partys_dials_nothing`,
  `a_guests_candidates_reach_the_host_sealed_and_only_the_ones_worth_dialling_are_dialled`,
  `a_host_punched_by_a_guest_sends_toward_its_candidates_and_answers_it`,
  `a_guest_dials_where_the_hosts_answer_names_and_waits_no_longer_without_one`).
  **Builds before it behave as they did**: tags 8 and 9 keep their bytes
  (`asking_to_be_served_and_the_answer_keep_their_bytes_and_a_punch_takes_a_tag_of_its_own`); a host
  before it refuses tag 10 as any unknown tag and answers nothing, so its guest dials its candidates
  for `DIRECT_DIAL_WITHIN` and takes the relay as before, and a guest before it never punches, so its
  host never dials it. `Party::offer_the_public_address_alone` clears a seat's interface addresses
  from what it tells (the tests' way to stand behind address translation; never called by a front
  end) (`a_guest_and_a_host_each_behind_address_translation_meet_directly_once_both_have_punched`,
  with no relay to fall back on;
  `with_no_public_address_learnt_a_guest_behind_address_translation_reaches_no_host_directly`;
  `a_guest_whose_punch_the_host_never_answers_hears_the_song_through_the_relay_as_before`). The
  phones do not yet hand their party a STUN server.
- **The relay is the room's own connection** (`server.md`): every seat sends `Relaying` after its
  welcome and a server that relays in rooms answers `RoomRelaying`, after which the seat's `Relay`
  carries QUIC datagrams as `Relay` frames beside the room's and hands `Relayed` ones back to QUIC,
  end to end sealed by the handshake. A server without it ignores `Relaying` and never answers, so no
  datagram is sent to it. A guest's relay admits the host and the guests it serves or is served by,
  the host's the members (`Relay::admit`). `Party::stream_through_the_relay_alone` skips the direct dial (the tests' way).
- **What crosses is the file as stored, by range**: a `RangeAsked` (ticket, row, offset, length) on
  a stream of its own, answered `Sending` (size, extension, offset, length, a cut's `PartyCut`, then
  the bytes) or `Refused` with a `PartyRefusal`: `NotInTheRoom` (no ticket of a member present),
  `NotQueued` (not a row the host serves now), `Busy` (ask again shortly: past
  `RANGES_SERVED_AT_ONCE`, 4, of one guest at once, or bytes not yet fetched from a service),
  `Unreadable` (a file here that would not read), and for a song played in place `Arriving`,
  `ServiceRefused`, `BrokenOff` and `TooLarge` (below). A range is at most `LARGEST_RANGE_SERVED`
  (1 MiB) and comes back shorter where the host holds no more yet (`PartyServed::held_at`), the
  guest asking on from where it stopped; a first ask of no bytes reads the size, the extension and
  the cut. So the guest decodes the host's file as any file played in place, at full quality.
  **Older builds read what they read before**
  (`a_whole_song_is_answered_in_the_bytes_older_builds_read_and_a_cut_under_a_tag_of_its_own`): a
  whole song's answer keeps tag 0 and its bytes; a cut's is tag 2 (`ANSWER_SENDING_A_CUT`: the
  same head, then the file's stamp, the span's first frame and its length where it has one,
  `a_cut_whose_span_would_run_past_the_last_frame_is_refused`), which an older guest refuses as a
  malformed answer, closing its connection and sitting the cut out, never playing the whole file in
  its place; tags 4 to 7 read there as `Unknown`, which sits the song out as every refusal did. An
  older host serves no cut and nothing played in place, so its guests are answered as before. The
  `together` fuzz target reads both shapes back (`read_a_partys_range`).
- **What the host serves is what it plays now**: the hosting loop names, every look, its song, the
  next `SONGS_FOUND_AHEAD` and the song before it (a guest a moment behind), each under the row the
  party knows it by (`Serving::follow`), and asks `PartySeat::served` for each newly named. The
  desktop (`ZoneSeat::served`) and a phone (`PhoneSeat::served`) serve every row queued but a song
  streamed to them (a `party:` row, which only another seat holds): a file this device keeps
  (`MediaProvider::kept_on_this_device`: a local or vault file, a phone's granted document) read
  through the playing `Sources` as playback reads it (`ServedHere`), a cue sheet's cut as the whole
  file it lies in with its `PartyCut`, and a song played in place from a service as a
  `PartyFetched` (below)
  (`a_host_serves_a_cut_of_a_file_kept_here_and_a_song_played_in_place_and_nothing_streamed_to_it`,
  `a_phone_host_serves_a_document_a_cut_of_one_and_a_song_played_in_place_only_while_queued`). A
  guest can therefore pull nothing of the catalog past the party's queue.
- **Another guest's copy, where the host holds none.** Who holds what is told, who asks is pointed,
  and the serving guest is vouched for, all through the host:
  - **A guest tells the host what it could serve.** The guest loop runs `Serving::follow` as the
    host's does, over the rows of the host's window it took up (`held_here`: the host's song, the
    next `SONGS_FOUND_AHEAD` and the one before, by the stamps of its own queue), so `PartySeat::served`
    answers for it as for a host, on the desktop and the phones alike: its own files and songs played
    in place, never a `party:` row. Each time those rows change, after every `RoomWelcome`, once the
    server relays to it and to a host it newly hears from, it says `PartySaid::Holding` (tag 11, a
    `PartyHolding`: those host rows, at most `ROWS_HELD_TOLD_AT_MOST` (8), its candidates and whether
    the server relays to it) to the host, never the same twice to one host. The host keeps the latest
    of each member present (`held_by_a_guest`) and forgets it as the member leaves.
  - **The host points a guest to another.** A guest whose host answers its first ask of a row
    `NotQueued`, or with the refusal of a copy that would not read (`Unreadable`, `ServiceRefused`,
    `BrokenOff`, `TooLarge`: `of_a_copy_that_would_not_read`), says `PartySaid::WhoServes` (tag 12)
    and waits `SERVING_LEARNT_WITHIN` for `PartySaid::ServedBy` (tag 13). The host names a guest only
    for a row of its window (`Serving::follow` hands `Party::serve` the window beside the rows it
    serves) that it serves none of or whose read it refused so (`Served::would_not_read`, kept while
    the row is served, so a file missing here is still heard from a guest who holds it:
    `a_song_the_hosts_own_copy_of_will_not_read_is_heard_from_a_guest_who_holds_it`), held by a member
    present other than the asker (`holder_of`); then it mints one random ticket for that pair, the
    same however often asked (`brokered_ticket`), says `PartySaid::Vouched` (tag 14: the asker and the
    ticket) to the serving guest and `ServedBy` with a `PartySource` (that guest, the ticket, the
    candidates and relaying it told) to the asker, in that order. Anything else is `ServedBy` with
    none, and so is a pointing past the asker's pace (`ChatPacing`, as a chat line: 8 in 10 s), so
    silence means only a host that does not broker. A guest takes a source only from the host, only a
    member present that is neither itself nor the host.
  - **A guest serves only whom it was vouched for, and only the party's window.** `Streaming::vouch`
    keeps the ticket under the member it names; the guest's endpoint accepts a connection only while it
    holds one, and answers a range as a host does (`Served`): `NotInTheRoom` without a ticket it was
    vouched, `NotQueued` for a row it does not serve now, `RANGES_SERVED_AT_ONCE` of one member at once.
    A ticket goes as its member leaves or is turned out, so a member gone is served nothing, and no
    member pulls a guest's catalog past the rows the host plays
    (`a_guest_serves_only_a_member_the_host_vouched_for_and_only_the_rows_of_the_partys_window`,
    `a_guest_is_pointed_to_no_other_guest_for_a_row_outside_the_partys_window`). **A ticket outlives
    the host that vouched it**: a seat hearing a new host forgets only the old host's own serving
    (`Streaming::hosted_by_another`), never what was brokered, so a guest serving another goes on serving it,
    and both keep the song between them, until either leaves or the row leaves the party's window,
    which the serving guest's rows follow from the new host's `Now`. A host may be vouched for too,
    which only a guest that took the party over asks (*Handing the party on*).
  - **The asker keeps the song under the guest that serves it.** Its blocks come from that guest
    whatever the host does, one connection a seat (`connected`); a first ask the guest answers
    `NotInTheRoom` is asked again within `ARRIVING_WAITED_FOR` (the vouching may still be on its way),
    and once the song is held any refusal but `Busy` or `Arriving`, or a
    connection lost gives the song up, since the host would point to that guest again. **The serving
    guest leaving gives up and drops every song from it at once** (`Streaming::forget_member`), so a
    read waiting on it fails rather than waiting out `A_READ_WAITS_AT_MOST` and a later look asks the
    host again (`a_guest_serving_a_song_that_leaves_mid_song_fails_the_reads_still_waiting_and_it_is_sat_out`).
    The host's own copy is taken whenever it holds one
    (`a_song_only_another_guest_holds_is_heard_from_that_guest_and_one_the_host_holds_from_the_host`).
  - **Two guests meet as a guest meets the host**: the asker dials the candidates the host passed on,
    punches, then takes the relay. **A punch between guests is passed on by the host** (`forward_a_punch`):
    a guest's `Punch` to another reaches the host, which sends the same sealed bytes on to the guest
    named only for a pair it brokered, both present, the sender the one the room names, at most once
    every `PUNCHES_ANSWERED_AT_MOST_EVERY` a sender. The guest reached takes a punch the host passes on
    only from a member it serves or is served by (`paired_with`), under the same freshness and pairing
    checks (`Punches::heard` reads the sealed blob, unchanged). A seat dialling the sender takes its
    punch as the answer to its own, and a seat serving the sender answers as a host does, by dialling
    its addresses back (a punch answered says nothing, so two guests serving each other never answer
    each other in turn)
    (`two_guests_each_behind_address_translation_meet_directly_once_the_host_passes_their_punches_on`).
    **The relay carries two guests only once the one reached has sent toward the other** (`server.md`):
    a guest vouched for a member sends one empty datagram toward it through the relay
    (`Relay::open_toward`), again each time its relay is attached, so the asker's handshake passes and a
    member reaches no guest by relay that is not serving it
    (`a_song_only_another_guest_holds_is_heard_through_the_servers_relay_alone`).
  - **Builds before it behave as they did**: tags 11 to 14 are refused by an older build as any unknown
    tag. An older guest never tells what it holds, so nobody is pointed to it; an older host never
    answers `WhoServes`, so its guest waits `SERVING_LEARNT_WITHIN` once and then, until its next
    `RoomWelcome` or another host, asks no more and sits the song out as before; a server before it
    drops a datagram between guests, so two guests meet only directly. `Party::as_a_build_before_guests_served`
    makes a seat neither tell, point, vouch nor ask (the tests' way; never called by a front end)
    (`a_host_from_before_guests_served_points_nobody_to_another_guest_so_the_song_is_sat_out`,
    `a_guest_from_before_guests_served_tells_nothing_it_holds_so_another_sits_the_song_out`). A phone
    guest serves through the same `PhoneSeat::served`
    (`a_phone_guest_serves_another_guest_a_song_the_host_holds_no_copy_of`).
- **A cut crosses as the file it lies in, with the span to play** (`PartyCut::of`: the host's stamp
  of the whole file and the `FrameSpan`), the bytes as stored and no cutting on the host. The guest's
  `PartyStreamed::span` carries it to `PartyFinder::streamed`, whose `Resumable` both front ends queue
  with that span, so the engine opens the streamed file as it opens any cut (`Decoder::open_span`)
  and plays the cut alone, and its study measures the span. **The rows of one file share one
  copy**: a cut whose answer names a file a held song already is (same stamp, size and extension,
  not let go) is handed those bytes under its own row and span, the file is asked for by the latest
  row kept, and let go once no row of it is kept
  (`the_rows_of_one_file_share_its_bytes_and_it_is_let_go_once_none_is_kept`,
  `a_cut_is_streamed_as_its_whole_file_with_the_span_to_play_and_two_cuts_of_one_file_share_it`,
  `a_cut_streamed_is_queued_as_its_span_and_heard_as_the_cut_alone`,
  `a_phone_guest_hears_a_cut_the_host_phone_plays_as_the_cut_alone`). **A file past
  `LARGEST_SONG_STREAMED` is held in part** (below), so the cut of a whole-album image is heard
  (`a_cut_of_an_image_past_the_largest_song_streamed_is_held_in_part_around_where_it_is_read`).
- **A song the host plays in place from a service is fetched once more, once, for every guest**
  (`party/fetched.rs`, `PartyFetched`). **The host's own copy cannot be read through**: the engine's
  decoder holds the only handle on that stream (a `Deadlined` reader over the provider, or the
  codec's spool, an unlinked file private to the decoder), the songs ahead that a guest fetches
  before the host reaches them are not open at all, and a tap would put a second reader beside the
  decoder on the engine's reading path (`realtime.md`). So the host opens the song a second time
  through the playing `Sources` (the same `PlayedInPlace` provider, behind the same deadlines),
  **only on a guest's first ask**, so a party nobody streams from asks the service nothing more, on
  one `resonate-party-fetch` thread, and keeps what arrives in memory in the guest's own 256 KiB
  blocks, serving every guest and every range from it: the service is asked for each song once
  whatever the number of guests and ranges. A seekable stream of known length (Subsonic, Jellyfin,
  Monochrome, a DLNA server, TIDAL's one-file FLAC) is fetched from where the latest ask stands to
  its end and then from its start, as the guest's fetcher does, so a guest taking up mid-song waits
  for its own range; a stream read onward is fetched from its start. Bytes not yet fetched are
  waited for at most `A_RANGE_WAITS_AT_MOST` (2 s) on the host, then answered with what has arrived
  or `Busy`, so no guest's reader is held past `A_READ_WAITS_AT_MOST`. The copy goes when its row
  leaves the host's window and the last `PartyFetched` is dropped. **Every failure is a refusal of
  its own, never a wait**: the service refusing the second open (`ServiceRefused`), the delivery
  breaking off (`BrokenOff`, every read waiting woken at once), a length past
  `LARGEST_SONG_STREAMED` (`TooLarge`, before a byte is fetched where the length is told, else as
  the bytes pass it), and **a length told only once all has come** (TIDAL's DASH segments, read
  onward): its header is `Arriving` until the copy is whole (the host waits `OPENED_WAITED_FOR`,
  2 s, for the open before saying so), and the guest asks again every `FETCH_TRIED_AGAIN_AFTER` for
  `ARRIVING_WAITED_FOR` (12 s), then sits it out until the row is looked for again
  (`a_song_played_in_place_is_opened_once_on_the_first_ask_and_read_from_where_asked`,
  `a_song_whose_length_is_told_only_once_whole_is_arriving_until_it_has_all_come`,
  `a_service_that_will_not_open_a_second_reader_is_refused_as_such`,
  `a_delivery_that_breaks_off_mid_way_is_refused_and_waits_for_nothing`,
  `a_song_past_the_largest_streamed_is_refused_before_a_byte_is_fetched`,
  `a_song_the_host_plays_in_place_from_a_service_is_fetched_once_and_heard_by_the_guest`,
  `a_service_song_the_host_cannot_read_is_refused_and_one_broken_off_fails_its_read_in_time`). The
  extension the guest hints its decoder with is the stream's own, a media type named through
  `extension_of_media_type`. **Handing a service's song on is the listener's to choose**: the party
  is theirs and its guests people they invited by link, so the host passes on what it plays as a
  friend in the room would hear it, at the cost of one more fetch from the service per song and its
  upload to each guest.
- **The guest keeps each song in memory, in blocks of 256 KiB**, fetched one range at a time by one
  task for the party: the song a reader waits on first, then the song read latest, then the rest in
  the party's order; within a song from where its reader stands to the end, then from the start. A
  read of a block not there yet waits for it at most `A_READ_WAITS_AT_MOST` (4 s, under
  `Sources::READ_WITHIN`), so **a seek far ahead waits for its own range, never the whole song**
  (`a_seek_far_ahead_is_answered_before_the_song_has_all_arrived_and_a_song_not_queued_is_refused`).
  At most `SONGS_STREAMED_AT_MOST` (5) songs are held, each within `LARGEST_SONG_STREAMED` (256 MiB),
  and what leaves the party's window (the host's song, the next three, the guest's own) is let go every
  look (`PartyStreams::keep_only`). **A file larger than that is held in part, never refused**
  (`PartyStreamed::held_in_part`): at most `BLOCKS_HELD_AT_MOST` of its blocks at once, the first and
  last `BLOCKS_KEPT_AT_EITHER_END` (4) kept since every decoder that opens it reads its head, and the
  rest fetched from where the reader stands onward only, as far as the bound leaves after
  `BLOCKS_KEPT_BEHIND_THE_READER` (16) behind it, never round to the start. A block arriving past the
  bound lets go of the farthest behind the reader first, then the farthest ahead
  (`let_go_of_the_farthest`), and a read at either end, where every open reads, leaves the fetching
  where it stood (`moves_the_reader`), so a cut is fetched from where its decoder seeks to and not
  from the head of the image
  (`a_file_past_the_largest_is_held_in_part_ahead_of_the_reader_and_at_either_end`,
  `a_reader_at_either_end_of_a_file_held_in_part_leaves_the_fetching_where_it_was`). Such a file is
  never whole, so it is neither studied nor `arrived_whole_within`. Nothing is written to disk
  (`a_guest_holding_no_copy_hears_the_song_streamed_from_the_host_and_the_next_fetched_ahead`,
  `a_guest_the_host_cannot_reach_directly_hears_the_song_through_the_servers_relay`).
- **On the desktop a streamed song is a song played in place** (`party_streamed.rs`):
  `Finder::streamed` hands the `PartyStreamed` to `party_streamed::queued`, which keeps it for the
  party the window or the terminal is at (`StreamedHere`, held for the party's life, made with
  `StreamedHere::begun` and the only process-wide `Streamed`) and queues `party:<row>.<extension>`.
  `PartyStreamedFiles`, a `MediaProvider` in every `Sources` that plays (`playing_from`), opens that
  row from it, so it is read on the engine's reading thread behind `Sources`' deadlines, never the
  audio callback. Its tags and cover are probed off its head as a served song's are, and the lyrics
  it carries reach the lyrics pane the same way, with the title and artist the lyric services are
  asked by (`a_streamed_song_shows_its_tags_cover_and_carried_lyrics_as_a_song_played_in_place`). The
  library never holds it. `PartyFollowed::streamed` says whose copy the song heard is, a
  `PartyCopy` read from the seat the song is fetched from (`Copied`, its `copy_of`) against the host
  the room names now: `OfTheHost` where that seat hosts, else `OfAGuest` with the name the room gives
  the seat, none where it gives none or a blank one; so after a takeover a song still arriving from the
  old host is the old host's copy by name, a member like any other now, and one arriving from the guest
  that took the party over is the host's. Where the room names no host yet, a song asked of a guest is
  a guest's and any other the host's (`PartyCopy::served_by`,
  `a_guest_hearing_another_guests_copy_is_told_whose_it_is`,
  `a_copy_is_the_hosts_or_a_guests_named_only_where_the_room_names_it`,
  `a_copy_is_named_by_whose_it_is_once_the_party_has_changed_hands`,
  `a_guest_fetching_from_the_first_host_after_a_takeover_is_told_the_copy_is_the_first_hosts_by_name`,
  `a_guest_served_by_the_guest_taking_the_party_over_keeps_the_song_half_arrived`), and the terminal says so
  (`in-step-streamed`, `in-step-streamed-from` naming the guest, `in-step-streamed-from-a-guest`
  where it is nameless:
  `a_song_heard_in_step_is_said_to_be_the_copy_of_whoever_streams_it`). The window does not say
  whose copy it hears.
- **A streamed song is studied once it is whole, from memory.** A guest never opens a song played in place
  a second time to study it (`audio.md`), since a second fetch costs the network; a streamed song
  once every block has arrived costs none, and a cut is studied over its span alone. So each row handed to `queued` gets one `resonate-party-study`
  thread, which (for a song not held in part, which is kept unmeasurable) waits for `PartyStreamed::arrived_whole_within` (never reading a block before it
  lands, so it never makes the fetcher favour it over the song playing), waits out Game Mode
  (`gaming::wait`), then runs `resonate_analysis::study` as a background watch over the bytes held,
  through a `Sources` of that song alone (`OneStreamed`). A song let go before it arrives whole, or a
  party left, is not studied. The `Study` (the true peak, the integrated loudness, the cutoff and the
  feel) is kept in memory under the party's row for the party's life, never in the catalog, and
  `PartyHinted` (the `Hinting` of every playing `Sources`, over the library's) answers a `party:`
  row's hints from it through the library's `StudiedHints`, so the song's next open (the next song
  reached, a replay, a seek that reopens) is levelled and guarded as a studied song is, and the
  study is not run again however often the row is queued
  (`a_song_streamed_whole_is_studied_once_and_opens_hinted_with_its_peak_and_loudness`,
  `nothing_measured_or_streamed_outlives_the_party`). The song playing when its study lands keeps
  the gain it opened with; since the next songs are fetched ahead, they are usually whole, and
  studied, before they are reached. `PartyStreamed::held_whole` is a song already whole in memory,
  which a front end's tests hand its seat in place of a party.
- **On the phones a streamed song is the same song played in place** (`resonate-mobile`'s
  `party_streamed.rs`, the desktop's shape over the phones' seams): `Together` holds one
  `PartyStreaming` for the phone's one party, and every playing `Sources` is made through it
  (`PartyStreaming::playing_from`, at launch over the catalog's `Hinted`), so it opens a `party:` row
  from the `PartyStreamed` the finder was handed and hints it from what was studied, behind the same
  `PartyHinted`. A `Room` holds its `StreamedHere` behind its `Going`, so the seat puts its queue back
  before the songs are let go. The finder's `PartyFinder::streamed` keeps the host's `PartySong` beside
  the song, so the queue, the snapshot and the lock screen name a streamed row by the host's title,
  artist, album and length (`PartyStreaming::track_of`), where a phone's other rows are named by its
  catalog or a service; a `party:` row is never saved with the zone's queue (a guest that takes the
  party over keeps such rows queued) nor counted as a listen, since no catalog row holds it
  (`a_queue_holding_a_streamed_row_shows_it_by_the_hosts_names_and_saves_without_it`). **A streamed row
shows the cover and lyrics its file carries**, read off the streamed bytes as the desktop's probe reads
them (`party_streamed/shown.rs`): `streamed_cover(uri)` probes the row through the playing `Sources`
(never the audio callback; a head not yet arrived waits at most `A_READ_WAITS_AT_MOST`, then answers
`Error::Decode`, which neither app remembers as a missing cover, so it is asked again the next time
the cover is drawn) and `lyrics`, `nudge_lyrics`, `lyric_frame` and `kept_lyric_frame` answer a
streamed row's key (`StreamedKey`: the top bit, the party, and the row's index within the party,
since a row is a full 64-bit stamp that cannot sit beside them) from the sheet its embedded
lyrics read as, else the lyric services asked by the host's title, artist, album and length, kept in
memory beside the probe under the party's row and gone with the party. A party counts as
`PartyStreaming`'s `parties`, and `track_of` reports the party and the row's index as the row's
`art_revision` (`PartyStreaming::revision_of`), so a front end keys a picture by it and a lyric sheet
by the top bit set on it and a row number a later party reuses never shows the earlier
song's (`a_streamed_rows_picture_is_revised_with_each_party_so_a_row_number_never_shows_another_partys_cover`,
`a_streamed_row_shows_the_cover_and_the_lyrics_its_hosts_file_carries`,
`a_real_rows_full_width_hash_finds_its_lyrics_a_nudge_and_a_frame`,
`a_streamed_row_carrying_nothing_or_unreadable_shows_none_and_is_asked_again`). The study is the
  desktop's thread and pass, with no Game Mode to wait out. `ListeningParty.following` is
  `PartyFollowing::InStepStreamed` while the song heard is the host's copy and
  `InStepStreamedFromAGuest` while it is another member's (a guest's, or the old host's after a
  takeover), whose name `ListeningParty.streamed_by`
  carries where the room gives one, which Android's and iOS's party pages say (*In step with the
  host, hearing the host's copy*, *hearing Ada's copy*, *hearing another guest's copy*:
  `a_song_heard_from_another_guests_copy_is_said_to_be_theirs_by_name_where_the_room_names_them`,
  `TogetherWordsTest`, `PartyWordsTests`). Two phones in one process,
  through a real server on loopback, prove it end to end: the guest queues both songs streamed, the
  next whole before it is reached, studied and hinted, and nothing opens once it leaves
  (`a_phone_guest_holding_no_copy_hears_the_host_phones_copy_and_the_next_fetched_ahead`,
  `a_song_streamed_whole_is_studied_once_and_opens_hinted_with_its_peak_and_loudness`,
  `nothing_measured_or_streamed_outlives_the_party`).

## Following

`Follow::step` takes what the host says and what this seat hears and answers one `Doing`.

- **A song arrives by `Find`, once per row.** The finder runs on a thread of its own, since a service
  search takes seconds. The catalog is asked by recording, again with a blank album so a compilation's
  copy counts, then by ISRC where tags give one; then `found_exactly` over `PlaysInPlace::search`: folded
  title and artist equal, both lengths known and within 3 s, since `Song` has no ISRC. The current song
  and the next three are found so songs hand on gaplessly; a next song not held ends the run, and the
  queue behind the song playing is kept current as the host edits it (below).
- **The queue behind the song is kept current, not found again on reaching it** (`party/ahead.rs`,
  `PartySeat::keep_ahead`, `Seat::keep_ahead`). While the guest is on the host's row, `Ahead::step` weighs
  the first `SONGS_FOUND_AHEAD` (3) rows of the host's `next` against the host rows standing behind
  the playing row in the guest's own queue; where they differ and that wanted run has not been asked
  for, one finder thread looks for those songs (one search in flight, a run the host has edited since
  is not taken, a run asked for once is not asked again until the host's moves) and `keep_ahead`
  replaces what lies behind the playing row with the held run. The engine's `Seat` keeps the longest
  common prefix by `QueueStamp` where it stands (the next row's gapless preparation is untouched),
  removes the rest and inserts the remainder, **each edit guarded by the queue revision of the view it
  read** (`Seat::settled_view`, then `request_if_the_queue_is_still`; a `QueueChanged`, or a view whose
  playing position moved while it was read, answers `false` and is looked at again, never a removal by place
  on a queue that has moved), and **leaves a song within
  `TOO_NEAR_THE_END_TO_CHANGE_WHAT_FOLLOWS` (2 s) of its end alone** (the row could change under the
  edit), answering `false` so the run is asked for again once the next song plays. The seat's
  own stamps are put in `rows` right after the call, in the look that made it, so `added_here`
  never reads them as songs added here. A song added or moved in the host's queue a few rows ahead is
  thereby in the guest's queue by the time the song before it ends; the full `Find`/`take_up` remains
  for the row the guest is not on. A look that took a song up reads the seat again before
  deciding, so one `take_up` is not followed by a second for the same row
  (`a_guests_queue_is_kept_current_as_the_host_edits_past_the_songs_found_ahead`,
  `a_seat_keeps_the_queue_behind_the_song_heard_changing_only_what_differs_and_not_near_its_end`).
- **`Seat::take_up` is ordered as a zone handover is** (`zones.rs`): `SetRepeat(Off)`, `Resume` at the
  start to read the row's rate, `Resume` at the place, tell the clock, `KeepInStepWith`, `Play`. `Load`
  would keep the guest's `next` rows; a wrong row or rate steps in at once (`engine/in_step.rs`) and no clock
  releases after 3 s. A row that will not resume part way sits out
  (`SittingOut::CannotStartMidSong`) and is taken up again every `TAKEN_UP_AGAIN_AFTER` (3 s), at
  most `TAKEN_UP_AT_MOST` (5) times a row, then sits out until the next song: a streamed song's
  block at the host's place may not have arrived within `A_READ_WAITS_AT_MOST` of the first take,
  and lands a moment later
  (`a_song_that_would_not_start_mid_way_is_taken_up_again_a_few_times_then_sat_out`).
- **`take_up` answers what it did to the queue, not only whether the song started**: `TakenUp::InStep`
  (the rows stand at the place), `TakenUp::Queued` (the first `Resume` put the rows in the queue, but the
  first would not open or has no rate to start part way, or a later command was refused), and
  `TakenUp::Untouched` (no rows; an `Err` means nothing reached the engine). The front ends pass it on
  as `SeatTakenUp`, and `guested` puts the run's stamps in `rows` on `InStep` and `Queued` alike, sitting
  out on either of the last two, so the host's songs left standing in the queue are never read by
  `added_here` as songs added here and sent back to the host as requests
  (`a_seat_taking_up_rows_whose_first_will_not_start_says_they_stand_in_the_queue`,
  `a_song_that_cannot_start_mid_way_leaves_the_hosts_songs_it_queued_where_they_stand`).
- **A party plays at 1× on every seat.** `Seat::on` holds its zone's speed (`Command::HoldTheSpeed`)
  and its `Drop` lets go, so host and guest alike keep the speed they chose for after the party but
  play the song's own time while it lasts: the clock is song time against wall time, and one seat
  at 1.5× would be nudged for ever. A seat's `HeardAt` says `Speed::NORMAL` (`audio.md`'s *A speed
  is held at 1×*).
- **The row is a `QueueStamp`**, the one a `HeardAt` already names; the seat maps its own stamps to the
  host's rows, which it only compares. A guest a moment past or behind the host at a song's end is
  handing on and is left alone for `HANDED_ON_WITHIN`, 2 s, rather than reloaded.
- **A pause here is sitting out**, seen on `PAUSES_SEEN_BEFORE_SITTING_OUT` looks (a Play still landing
  reads as paused for a moment), so bus, media keys and audio focus all do the same; play rejoins where
  the host is. Next and previous on a guest move it off the host's row, which the next look puts back.
- **Drift is corrected only when it lasts**: over `OUT_OF_STEP_PAST` (40 ms) on `SAMPLES_BEFORE_A_NUDGE`
  looks running (1 s), at most every `NUDGES_APART` (5 s). Over `FAR_ENOUGH_TO_SEEK` (2 s), a host that
  jumped, it seeks instead, since the ring holds less than that and the wait would run out.
- **`Command::Nudge` is a ring correction, not a rebind**: a rebind is an audible gap, and on a renderer
  seconds of buffering each time. Fade out, `RingProducer::hold_in_step`, then `keep_in_step` as at a
  handover (`drop_ahead` and `release_at`), fade in. It reads a stamp taken under the hold, since the one
  before it is a whole pull old. Refused while a boundary waits, a splice is pending, without a fade
  (DoP), or on a `holds_seconds_downstream` sink (`a_zone_behind_a_clock_told_from_afar_skips_to_it_with_a_fade_and_carries_on`,
  `a_zone_ahead_of_a_clock_told_from_afar_waits_for_it_and_carries_on`).
- **A renderer is lined up once a song** (`PartyNow::coarse` where the host's sink holds seconds, or the
  guest's): its clock cannot be stepped.

## A guest's own queue

**The saved queue stays the one from before the party, so even a crash resumes it**: `Together::following`
stops `keep_the_queue` for the zone, and on the phones `save_zone` skips it. Handoff reads what is kept,
so it hands on the same queue. `Seat::put_back` restores queue, shuffle and repeat on leaving (an empty queue comes back empty, through the same `Resume`), the room ending or
being turned out. A song added to the queue during a party (from any front end, the CLI or the bus) is
taken back out and asks the host (`PartySeat::added_here`, `PartySaid::Ask`).

**A song whose file moves during a party stays the party's** (organise reaches a following zone as it
reaches every zone, `Command::Relocate`). A row is known by the stamp of its location, so the seat's
stamps follow the move: `Engine::follow_the_moves` tells each `Seat` watching its player
(`MovesTold`) the locations moved and each queued row's old and new stamp before the queue or the
heard row is published, and the seat loop takes them (`PartySeat::moved`, the engine's
`Seat::take_the_moves`) right after reading `heard` each look, rewriting `rows` and the heard row
alike (`followed_the_moves`), so a row moved is still the host's row and never sought again.
`added_here` reads the queue first and then the moves not yet taken (`Seat::moves_seen`,
`known_where_they_moved`), so a move landing between a look's take and its read is not taken for a
song added here. The queue from before the party follows the same moves, so `put_back` restores it
where its files went
(`a_row_whose_file_moves_is_known_where_it_went_and_never_asked_of_the_host`,
`a_guest_whose_song_moves_keeps_it_where_it_went_and_asks_the_host_nothing`,
`a_seat_tells_the_rows_moved_under_it_and_puts_back_its_own_queue_where_the_files_went`).
**The host's own moved song keeps the name the room knows**: the hosting loop takes the same moves
each look before it reads what is up next (`named_as_first_told`), mapping each moved row's new stamp
to the one the party first heard (a row already mapped, as a handover's rows are to the old host's,
keeps its first name), for the life of the party, so `Now` and `next` name the row as before and no
guest takes the song up again
(`a_host_whose_song_moves_goes_on_naming_it_as_the_party_knows_it_and_no_guest_takes_it_up_again`,
`a_guest_that_took_the_party_over_names_a_moved_row_by_the_old_hosts_row`).

## The room

First frame `Room` (`server.md`): a guest's frame reaches only the host and a host's everyone, so nobody
forges the host, who proves itself with a random token that is not in the link. **The room's id commits
to that token** (`PartyKey::hosted_by`, `PartyKey::Committed`): the link is a 20-byte secret (salt
`resonate-party/2`, the guests' token and the sealer) and 12 bytes of the host token's commitment, the
room being `SpaceId::of_commitment` of them, so the server makes the room for that host token alone. A
room left past its grace is no longer open to whichever guest knocks first with a token of its own: the
host coming back with the token it kept makes it again, and anyone else is refused `Token`
(`a_new_party_names_a_room_only_its_host_may_make`,
`a_room_committed_to_its_host_is_made_by_that_host_alone_even_once_it_has_ended`). The code is 55 symbols;
a 35-symbol code from an older host (`PartyKey::FirstToClaim`, salt `resonate-party/1`) reads the room it
always did and is made first come, as before
(`a_party_code_handed_out_before_rooms_committed_reads_the_room_it_always_did`). An older guest build
cannot read a party code made now. **The party's words are
sealed under its key**, and a typed name, empty by default, travels only in them: `Hello` to the host, who
tells everyone through `People`, **only where a name changed and at most every `PEOPLE_TOLD_AT_MOST_EVERY`
(3 s)** (`PeopleTold`, flushed on the next ping), and **a name is cut to `LONGEST_NAME` (64 bytes) where it
is read**, so a guest repeating `Hello` cannot starve the room of the host's `Now` frames. A guest's words
open under `LARGEST_SAID_OPENED`. `Now` (the song and next rows, playing, position and the server moment it
was true at) is told on any change, on a jump past `HOST_MOVED_PAST`, and every 2 s; a late guest is told
it as it arrives. A reconnecting seat tries from 1 s to 15 s and the room waits 30 s for its host, counted from its latest drop, so a host that drops, comes back and drops again has the whole 30 s once more (`server.md`). **A request, a host's turn-out and a dismissal made while a seat reconnects are not lost**: a guest's `Ask` and a host's `Kick` wait in a queue of `SAID_WHILE_AWAY_AT_MOST` (16, the oldest dropped) and are sent right after the next `RoomWelcome` (also one whose send failed), and a dismissal is applied to the shown requests at once, naming the request (`PartyWantingASong`: its sender, row and song, as a `RequestId` of 32 bytes, which is what the phones' `PartyRequest.id` carries into `party_play_next` and `party_pass_over` and the window's `PartyRequestSeen` into `Together::play_request_next` and `dismiss_request`, the row's buttons holding the id drawn: `a_request_pressed_is_named_by_its_id_and_not_by_the_row_it_was_drawn_at`, `a_request_pressed_is_the_one_drawn_whatever_has_come_and_gone_before_it_is_settled`), never an index, so a *Play next* whose search took seconds removes the request it found and no other; **a press claims its request first** (`Party::claim_a_request`, a `RequestClaim` held while the search runs, so a second press on the same request does nothing, answering as the first is, and a failed search frees it), and `take_a_request` removes it from the shown requests at once as well as through the service (`a_request_pressed_twice_while_its_search_runs_is_claimed_once_and_free_again_once_dropped`) (`a_guests_request_made_while_it_reconnects_reaches_the_host_once_it_is_back`, `a_request_dismissed_is_the_one_named_whatever_else_has_come_and_gone`). An old server answers the opening frame by closing, so **`ServerTooOld` is read only after `CLOSES_BEFORE_WELCOME_FOR_TOO_OLD` (3) clean closes in a row before any welcome**; one close, as a tunnel or a draining server may send, is a connection lost and tried again (`one_clean_close_before_the_welcome_is_a_connection_lost_and_not_a_server_too_old`, `a_server_that_closes_every_connection_before_the_welcome_reads_as_too_old`). The tests' `Doorman` reads the opening frame before it closes, as an old server does: on Windows a socket closed with bytes unread is reset, which throws away the close frame already sent. **A room not there yet is not the end of the party**: a guest reads `NoSuchRoom` as `NoSuchParty` only after `NO_ROOM_ANSWERS_BEFORE_NO_SUCH_PARTY` (3) in a row since its last welcome, about 3 s with the retries; before that it is a connection lost and tried again, since a guest can reach the server before the host has made the room, following a link the moment it is shown or coming back after the server restarted ahead of its host (`a_guest_arriving_before_its_host_has_made_the_room_is_let_in_once_the_host_has`, `nobody_is_at_a_party_nobody_began`). **A guest turned out reads the party as over however its notice was lost**: the host closes its stream to the guest as it turns it out, the guest's stream asks again (`WouldStream`), and that ask can meet the socket the server closed behind `RoomEnded` before the queued frame is taken, so a session ending as a connection lost first looks through what was already read (`ended_in_what_was_read`, within `WHAT_WAS_READ_IS_LOOKED_THROUGH_WITHIN`, 1 s) and ends `Ended` where `RoomEnded` is among it; and a `RoomEnded` answering `Room` in place of a welcome, the server's answer to a guest it turned out (`server.md`), is `Ended` too, so a guest away when it was turned out learns it as it comes back (`a_guest_turned_out_while_it_was_cut_off_reads_the_party_as_over_once_it_is_back`, `a_guest_turned_out_of_the_room_is_streamed_nothing_more`).

## Handing the party on

**A host who must go hands the party to someone present, and the room outlives them**
(`Party::hand_over`, no server change). The host sends that member alone `PartySaid::HandOver` (tag 6)
carrying the host token; the member, hearing it from the host, keeps the token, turns `hosting` on and
ends its session as `Ended::TakingOver`, which reconnects at once (`Connecting`, no wait) presenting the
token, so the server makes it the room's host and the old host's session is a member's. **Nobody hears
the taker leave**: it keeps its guest session open (`LeftBehind`) until the server answers the new
`Room`, so the server replaces that session rather than ending it and tells no member it left
(`server.md`); it is closed once the new `Room` is answered, or dropped where that cannot be sent. Since a member
hears only the host's frames (`server.md`), **a guest takes whoever it hears from as the host**
(`said_to_me` moves `host_id` and tells `People` again), so every other guest follows the new host
with nothing told; a guest reconnecting learns it from `RoomWelcome`. The old host shows
`PartyShown.handing` as `PartyHanding::To` until it hears `People`, `Now` or `Chatted` from anyone,
which only the new host sends: then its reach is `PartyReach::HandedOver`, terminal like `Ended`, and
leaving no longer ends the room. A member that never takes it (a build without tag 6 drops the word)
turns the handing to `PartyHanding::NotTaken` after `HANDED_OVER_WITHIN` (10 s), the party staying the
host's. **The seat turns from following to hosting without moving the queue**: `guested` answers
`Guested::TookOver` with the rows it followed (seat stamp to the old host's row), `hosted` names each
song by the old host's row (`as_the_party_knows`), so no guest takes the song up again, and the songs
the old host had next are found here and kept ahead (`inherit`, `hosted_after`) before the first `Now`;
the new host's own queue is not put back. **Every song half-arrived as the host changes keeps
arriving from the seat sending it**, to the taker and to every other guest alike, from the old host or from another guest, directly or through the
room's relay (another seat's copy is another file, so the song is never asked of anyone else). **A
song keeps whose copy it is** (`copy_of`: the guest's, or the host's it was asked of), and the fetcher
asks that seat alone: a guest's under its ticket, the host's under the serving of the host now or of
a host it was handed from (`handed_from`, every such seat a song still arrives from, each read as a
guest's: a refusal or a connection lost lets the song go). The taker keeps the old host's serving as it
takes over (`Streaming::host_now`), and every other guest as it hears the new host
(`Streaming::hosted_by_another`) where a song from the old host is still arriving
(`arriving_from_the_host`), opening its relay toward the old host and admitting it there (`paired`),
since the server now carries the two as guests (`server.md`). **A party changing hands again keeps
what the first host is still sending**: a later change of host adds the host before it to
`handed_from` beside the earlier ones rather than in their place (`handed_on_from`), and a seat leaves
the list once nothing from it is still arriving, each of its songs whole or let go
(`let_go_of_a_host_handed_from_once_nothing_arrives`), or as it leaves the room. The old host keeps each ticket it minted while
its member is in the room (the one it hands to across a lost session too, `forget_the_member`), and
goes on serving its window from its own endpoint while its party lives after `PartyReach::HandedOver`
(the window keeps it until left; `resonate party` leaves at once, and never hands a party on). **The
old host stays in the room, silent, while anyone still asks it for a song**: hearing the new host, an
old host asked a range within `SERVED_ON_UNTIL_UNASKED_FOR` (10 s, `Streaming::asked_within`, a range
still being answered counting as asked) turns `PartyReach::HandedOver` at once, gives up the host
token, opens its relay toward every member it holds a ticket for (`Streaming::handed_on`) and runs
`served_silently` in place of the session's loop, which says nothing (no `People`, `Now` or
`Chatted`, not the `Now` its seat goes on telling, no chat, no ping) and only carries the relay's
datagrams, so the members it serves still reach it through the relay. No seat takes it for the host
again: a member hears only the host's frames (`server.md`), and the new host, which alone hears it,
would otherwise read a `Now` of it as its own handing taken. Since it too hears only the host's
frames, whoever it hears from is the host now (`heard_in_silence`), so the party handed on once more
keeps it serving. It leaves once no range has been asked of it for `SERVED_ON_UNTIL_UNASKED_FOR`, as
the host now leaves, as the room ends or turns it out, or as its connection is lost, and never comes
back. It is asking that keeps it, not a ticket held, since a
guest that streamed once holds one for the party's life: an old host nobody asked lately leaves as it
hears the new host. On its `RoomLeft` a member fetching from it closes a connection through the relay
and lets go every song not yet whole from it, as when a serving guest leaves, while a direct one is
kept (`reached_directly_after_handing_on`); a refusal or a connection lost after that lets the song
go. From another guest: nobody hears the taker leave, so the guests it serves keep their song from it
and it keeps their tickets, now as the host, and a guest serving it keeps its ticket too (*Another
guest's copy*). Should the taker's guest session end first all the same (a connection lost as it
takes over), the guest serving it forgets it, so the new host, welcomed as host, vouches for itself to
each guest whose song it still fetches (`vouch_for_here`: `PartySaid::Vouched` naming the host, under
the ticket the old host minted), and its fetcher asks a guest's `NotInTheRoom` again for
`ARRIVING_WAITED_FOR` after taking over or vouching (`vouching_here`); a guest before it refuses a
vouching that names the host, so the song is let go then, as before. The new host lets go each look of what leaves its own window
(`PartyStreams::keep_only` over `Serving::window`), and a guest serving it stops serving the row as it
leaves that window. The room's `turned_out` is the room's, not its host's (`server.md`), so a guest
turned out stays out under the new host, and the old host, silent, is a member the new host may turn
out like any other
(`a_guest_taking_the_party_over_keeps_fetching_the_song_half_arrived_from_the_first_host`,
`a_song_half_arrived_through_the_relay_keeps_arriving_from_the_first_host_silent_in_the_room`,
`a_song_half_arrived_from_another_guest_keeps_arriving_after_taking_the_party_over`,
`a_guest_other_than_the_taker_keeps_fetching_the_song_half_arrived_from_the_first_host`,
`a_guest_other_than_the_taker_keeps_the_song_half_arrived_through_the_relay_from_the_first_host`,
`a_guest_served_by_the_guest_taking_the_party_over_keeps_the_song_half_arrived`,
`a_guest_served_through_the_relay_by_the_guest_taking_the_party_over_keeps_the_song_half_arrived`,
`the_first_host_leaves_the_room_once_the_new_hosts_window_lets_go_of_the_song_it_served`,
`the_first_host_leaves_the_room_as_it_hears_the_new_host_once_no_member_asks_it_for_anything`,
`the_first_host_silent_in_the_room_is_taken_as_the_host_by_nobody`,
`a_song_from_the_first_host_keeps_arriving_across_two_quick_handings`,
`a_song_from_the_first_host_keeps_arriving_through_the_relay_across_two_quick_handings`). The new host keeps the chat; its own line ids carry on from
its random start. The window asks twice (*Make host*, then *Press again to hand over*,
`PartyPane::handing_armed`), Android likewise (`rememberSecondPress`), iOS confirms in a dialog; each
says the handing under who is here. An older guest build that is not the one handed to ignores the new
host until it reconnects
(`the_host_hands_the_party_to_a_guest_who_hosts_it_on_for_everyone_once_the_first_has_gone`,
`a_party_handed_to_someone_who_never_takes_it_stays_the_hosts`,
`a_guest_taking_the_party_over_plays_on_under_the_rows_everyone_already_follows`,
`the_host_hands_the_party_to_someone_only_on_a_second_press`).

## Chat and reactions

People at a party say a line or react to the song, and everyone hears it **through the host**, since the
room is a star (`server.md`): a guest's `PartySaid::Chat` (wire tag 4: a kind byte, `CHAT_WORDS` with a
line or `CHAT_REACTION` with a `PartyReaction` code: love, fire, laughter, applause, dancing, surprise)
reaches the host alone, who mints the line (`PartyLine`: an id, the sender's `DeviceId`, the name the host
holds for it, the chat) and tells it to everyone in `PartySaid::Chatted` (tag 5, at most
`LINES_TOLD_AT_MOST`, 64, lines). Nothing is kept on the server, and the words are sealed under the
party's key as every other word is.

- **The host tells lines at most every `CHAT_TOLD_AT_MOST_EVERY` (1 s)**, as a batch (`ChatTold`,
  flushed on the next ping), so chat cannot crowd the host's `Now` frames out of the server's 240 frames a
  minute; a line owed stays owed until told, at most `CHAT_OWED_AT_MOST` of them.
- **A person says at most `LINES_A_PERSON_SAYS_AT_MOST` (8) lines in `LINES_COUNTED_OVER` (10 s)**
  (`ChatPacing`, per member, the host's own lines uncounted): the rest are dropped by the host, never told.
- **A line is cut where it is read and where it is written**: words to `LONGEST_LINE` (280 bytes) on a
  letter, control characters read as spaces (`cut_to_a_line`), a name to `LONGEST_NAME`; blank words are
  not said (`PartyChat::words`).
- **A line's id is the host's counter, seeded at random**, so lines stay apart across hosts, and a seat
  keeps a line once by id (`kept_line`) and the last `CHAT_KEPT_AT_MOST` (200) of them in `PartyShown::chat`.
  A guest arriving is told the last 64 lines (`tell_the_chat_so_far`), so a late guest reads what came
  before.
- **A reaction a later build adds** is refused alone (`Malformed::Reaction`, the frame passed over) and
  passed over among lines (`a_reaction_of_a_later_build_is_refused_alone_and_passed_over_among_lines`).
  A build without chat refuses tags 4 and 5 as any unknown tag, so an older guest misses the chat and
  nothing else.

The window draws a *Chat* card under who is here (`views/party.rs`: the last `CHAT_LINES_SHOWN`, 40, lines
with each sender's avatar, a row of reactions and a `party_chat` field whose enter says it), `resonate
party` prints each line heard and says each line typed on stdin (not in the background), and the phones
read `ListeningParty.chat` (`PartyChatLine`, `PartySaying`) and say through `party_say` and `party_react`
(Android's `Chat` on the party screen, iOS's `PartyChatSection`)
(`what_anyone_says_reaches_everyone_through_the_host_and_a_late_guest_hears_what_came_before`,
`a_guest_saying_more_than_its_share_is_heard_only_as_far_as_its_share`).

## The guest's queue and the terminal's start

**A song a guest adds during a party is removed from the queue by the identity it was queued under** (`remove_by_identity`, a `TrackId`, never the row it stood at when the queue was read) **and only once it can be told to the host**: one `song_of` cannot name stays queued (`a_song_added_in_a_party_that_cannot_be_told_stays_in_the_queue`, `a_song_is_removed_by_the_identity_it_was_queued_under_and_never_by_a_row_that_moved`). `party start` reads its settings (`settings_wanted`) before it builds a player, so a device with no server plays nothing (`a_party_started_with_no_server_asks_for_none_of_the_player_and_plays_nothing`).

**The list of songs asked for is shared fairly**: the host keeps at most `WANTS_KEPT_AT_MOST` (32)
waiting and at most `WANTS_KEPT_FROM_ONE_GUEST_AT_MOST` (16) from one guest, so one guest cannot fill
the list alone and an album asked for at once still comes whole. Asks are not paced as chat is: an
album arrives as a burst, and the share already bounds what waits. What is over is
dropped without a word (`one_guest_holds_only_its_share_of_the_songs_asked_for`,
`a_guest_asking_for_more_than_its_share_of_songs_crowds_nobody_else_out`).

## The lock

**The room's lock is never held across a search, a thread join or a command**: a front end reads the
party from its drawing thread (`Together::party`, `following`, `party_shown`), and a search takes seconds.
Playing a request next clones what it needs out of the lock, takes the request only once the insert went (`taken_once`, so one that could not be queued stays waiting), and leaving takes the room out and drops it
outside it, since dropping joins the seat's thread. Beginning or joining leaves any party first, so the
old seat puts its queue back before the new one remembers it, and **one change at a time**: `replaced`
holds `CHANGING` from the new party's making to its seating (leaving takes it too), so two begins or
joins never leave two rooms alive together
(`beginning_and_joining_at_once_leave_one_room_and_never_two_at_a_time`,
`a_room_that_cannot_be_made_leaves_the_one_there_is`). **Taking away the zone a party is
seated on leaves the party first** (the window's `leave_a_party_seated_on`, the phones'
`party_left_on`), as removing any zone is the listener's own choice; a party left on it would go on
driving a player no zone lists, and the next zone added, given the same id, would read as following
it (`a_zone_taken_away_from_under_a_party_leaves_it_and_one_beside_it_does_not`,
`a_zone_taken_away_from_under_a_party_leaves_it_and_a_zone_added_after_follows_nothing`).

## Surfaces

The window's **Listening Party** pane (`views/party.rs`; opened from the *Listen together* card at the foot of Home, under which it stands, with a way back there, and with no row of its own in the sidebar): with no party a welcome, what happens in three steps and *Start a listening party*; at one, a card of the song, with the cover where the zone shown is hearing it, the standing and the round trip, the host's invitation (the QR code, the link and *Copy link*), who is here, the chat and what is asked for, in two columns where the pane has room, and *End the party* or *Leave* in the heading. And `resonate party
start FILES` and `resonate party join LINK`, which run until interrupted or the room ends. Pasting a link
into the search field joins at once, being asked for; a `resonate://party/` argument or `OpenUri` asks first (below, `binary.md`). The phones read
one `ListeningParty` through `party_shown`, polled while shown. **A party link that arrives from outside the
app asks first on the phones** (*Join this listening party?*, as pairing asks *Join these devices?*): iOS's
`Library.open` hands it to `TogetherState.arrive`, which holds a party link as `partyOffered` for the
`PartyOffer` alert and joins at once any other invitation; Android's `MainActivity` does the same through
`Together.arriving` (`InvitationLinks.isAParty` tells a party link by scheme, host and page without the
native library) and `PartyOffer`. A link the listener pastes or types joins at once, being asked for.
**A shared-playlist link naming a server other than the device's asks too** (`shared-playlists.md`): iOS's `arrive` and Android's `arrive` ask the boundary's `invitation_naming_another_server` and hold such a link as `listOffered` for a `ListOffer` alert naming the server. **The window asks the same way** (`views/party_offer.rs`, a `Sheet::Offering` of `views/sheets.rs`): `together::accepted` with `Arrival::FromOutside` (an argument) or `Arrival::FromTheBus` (`OpenUri`) hands a party link to `party_room::offer`, which tells the window `Followed::PartyOffered(link)` down the channel the bus already uses (links that came before the window held in `Offering::Waiting` and told in order once it opens), and `RootView::offer_a_party` sets `party_offered`. The sheet reads *Join this listening party?* and says what the link takes over as the phones' words do, naming the zone shown (*the zone Kitchen*) where there are several and *this computer* alone; focus lands on *Cancel*, no key confirms, escape declines and the window is raised. *Join* sends `Together::join_party(link, zone)` for the zone shown and opens the Listening Party pane, a refusal a toast (`a_party_link_from_outside_asks_first_and_focus_lands_on_the_control_that_declines`). `Arrival::Pasted` (the search field) still goes through `Together::accept`, the first zone, at once.
