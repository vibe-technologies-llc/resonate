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

A party is one room on the sync server, its key passed as a link, QR code or code. The host plays and each guest
hears the same song at the same moment **from their own copy or a service they have, and failing both from the
host's copy, or another guest's where the host holds none**, carried sealed under the party's key. A guest with
none of these sits that song out.

## What is where

- **`resonate-sync/src/party/`** is shared by all front ends, in plain numbers since this crate may not see the
  engine: `key` (salt `resonate-party/1`), `clock`, `said`, `follow` (pure), `service` (one connection),
  `seat` (the loop joining them over the `PartySeat` and `PartyFinder` traits) and `stream` (a song carried to a
  guest). `crates/resonate-server/tests/together.rs` runs it on a real server.
- **`resonate_engine::Seat`** is the ordered commands on a `Player`; it sees no party.
- **`crates/resonate/src/party.rs`** (with `party_room.rs`, the window's one party, behind `ui`) and
  **`resonate-mobile/src/together.rs`** each implement the two traits over their own catalog. A party refuses
  where online is off (`Error::OnlineOff`). `resonate_providers::found_exactly` is the strict search both use.

## The room's seats

- **A guest mints one random seat token for the life of its `Party`** and sends it with every `Room` frame, so
  the server binds its `DeviceId` to it and refuses a second guest naming the id. A new `Party` is a new id
  and token. One client address binds only so many seats (`server.md`), so a link holder cannot take them all.
- A build older than the seat sends none: its id is held only while its session is live, so another guest could
  take it in a reconnect gap. That is the price of older builds still joining.

## The clock

- Each seat pings the room each second and sets `ServerClock` from the **quickest answer of the last 60 s**
  (`RoomPong`'s nanos come from the server's monotonic clock).
- **A gap over 10 s, and every `RoomWelcome`, forgets the window** (`forget_what_was_measured`): that clock
  counts from the server process's start, so a restarted server's origin differs, and a kept answer would put a
  guest off by the old uptime.
- Min-RTT removes queueing, not path asymmetry: the error between two people is bounded by half their round
  trip, not known. Measured through Cloudflare from one machine: 76 ms round trip, 0.13 ms apart on average.
  The aim is friends in different places, not two speakers in a room. Copies that differ (master, leading
  silence) line up by time, not waveform.
- `RESONATE_PARTY_SERVER=wss://resonate.tecnio.dev/ cargo nextest run -p resonate-server
  together::the_clock_of_two_seats --no-capture` measures it.

## Measuring the offset

Each seat also asks a time server, so the error between two people is measured rather than bounded
(`party/time.rs` weighs, `party/utc.rs` asks, `device` feature).

- **`keep_utc` runs SNTP to `party-time-server`** (`PARTY_TIME_SERVER`, `time.cloudflare.com`; blank asks none,
  the phones ask the default): four asks two seconds apart, then every `TIME_ASKED_EVERY` (64 s), keeping the
  quickest of the last eight (`UtcClock`).
- **A request names nothing**: a version 4 client packet, empty but for a random transmit stamp the answer must
  echo, so a forged or stray answer is passed over.
- Each seat knows `D`, its reading of the party clock against UTC (`PartyTimed::of`). The host tells its `D` as
  `PartySaid::Timed` (tag 7) every `TIME_TOLD_EVERY` and to each arrival. An older guest ignores it.
- **A guest corrects only where the measurement beats the bound** (`PartyApart::weighed`): both time servers
  answered within `TIGHT_ROUND_TRIP` (30 ms), their half round trips sum below the party server's, and the
  difference is within what the two bounds allow (a larger one means a time server is wrong).
- `ServerClock::correct_by` moves `to_server` and `from_server`, never what the pings measured, so the next
  weighing starts raw and cannot chase itself.
- **The host is never corrected, and a new host forgets the old one's figure** (`forget_the_hosts_time`).
- **A figure carries its doubt** (`PartyApart::doubt`: half of each of the four round trips).
- The window shows the signed gap beside the round trip on the party card, `resonate party` says it when it
  moves 5 ms, the phones read `ListeningParty.apart`. Not yet measured between two real places.

## A song the guest holds no copy of

A guest with no copy hears the host's, carried seat to seat (`party/stream.rs`). **The host serves first and
brokers the rest**: the room is a star, so the host reaches every guest and can introduce two, and a guest
serves another only under a ticket the host minted for that pair. Another guest is named only for a window row
the host serves none of (a host playing a `party:` row streamed to it) or whose copy would not read.

### Asking

- **The finder's last resort**: `held_or_streamed` asks `PartyFinder::found`, then `PartyStreams::streamed` and
  `PartyFinder::streamed`, for the song taken up and the ones ahead. Both default to none, so a front end
  implementing neither sits the song out.
- A guest needing a song says `PartySaid::WouldStream` (tag 8), again after each `RoomWelcome` and to a new
  host; the host answers that guest `PartySaid::Serving` (tag 9: ticket, at most `CANDIDATES_TOLD_AT_MOST`
  addresses, whether the server relays).
- **The ticket is random, one per member, and forgotten when they leave or are turned out**, so only a member
  present is served.
- A guest waits `SERVING_LEARNT_WITHIN` once; a host that never answers (an older build) is not waited on again.
- **A party over waits on nobody** (`Streaming::end`, `stop`), but still hands back a song it holds.

### The connection

- **QUIC under the party's key** (`sync.md`'s *Peers*): its own dual-stack endpoint and `Reflector`, a
  certificate from the party key's `peer` seed (`PeerIdentity::of_seed`), checked both ways. Never a pairing's
  key, so nothing of the listener's devices, ledger or catalog is reachable.
- The guest dials the host's candidates within `DIRECT_DIAL_WITHIN` (3 s), then the relayed address within
  `RELAY_DIAL_WITHIN`. A guest's endpoint accepts only while the host has vouched a member to it.
- **Punching**: each seat learns its public address by STUN out of the party endpoint's port (the front end
  hands `Party::learn_the_public_address_from` the sync STUN server), never making the loop wait. A guest with a
  public address says `PartySaid::Punch` (tag 10); the host dials toward it to open its mapping and answers with
  its own. With no public address nothing changes. The phones hand none yet.
- **A punch is acted on only where it opens under the party key and was said for this pair, lately, once**
  (`Punches::heard`, `PUNCH_SEALED_WITHIN`, `PUNCHES_HEARD_AT_MOST`), with an answer rate limit
  (`PUNCHES_ANSWERED_AT_MOST_EVERY`). An unspecified, multicast, broadcast, 240.0.0.0/4 or port-0 address is
  never dialled (`dialled_toward`), so neither the server nor a member can make a seat send far or into the
  relay. `Party::offer_the_public_address_alone` is the tests' stand-in for NAT.
- **The relay is the room's own connection**: every seat sends `Relaying` after its welcome; a server that
  relays answers `RoomRelaying`, else nothing is sent. Datagrams are sealed end to end. The relay admits only
  the host and guests served or serving (`Relay::admit`). `Party::stream_through_the_relay_alone` is the tests'.

### What crosses

- **The file as stored, by range**: `RangeAsked` (ticket, row, offset, length) on its own stream, answered
  `Sending` (size, extension, offset, length, cut, bytes) or `Refused` (`PartyRefusal`: `NotInTheRoom`,
  `NotQueued`, `Busy`, `Unreadable`, and for a service song `Arriving`, `ServiceRefused`, `BrokenOff`,
  `TooLarge`). A range is at most `LARGEST_RANGE_SERVED` and may come back short; a zero-byte first ask reads
  size, extension and cut. The guest decodes it as any file played in place, at full quality.
- **Older builds read what they read before**: a whole song's answer keeps tag 0, a cut's is tag 2
  (`ANSWER_SENDING_A_CUT`), which an older guest refuses (never playing the whole file in its place).
- **The host serves only what it plays now** (its song, the next `SONGS_FOUND_AHEAD` and the one before,
  `Serving::follow`, `PartySeat::served`), so a guest can pull nothing of the catalog past the party's queue.
  It serves files this device keeps (`kept_on_this_device`), a cut as its whole file plus `PartyCut`, and a
  service song as `PartyFetched`, never a `party:` row.

### Another guest's copy

- **A guest tells the host what it could serve**: `PartySaid::Holding` (tag 11: at most
  `ROWS_HELD_TOLD_AT_MOST` rows, candidates, relaying), never the same twice to one host.
- **The host points a guest to another** where its first ask of a row is `NotQueued` or the copy would not read:
  the guest says `WhoServes` (tag 12); the host, for a window row only, held by a present member other than
  the asker (`holder_of`), mints a ticket for that pair (`brokered_ticket`), says `Vouched` (tag 14) to the
  serving guest and `ServedBy` (tag 13) to the asker, in that order, else `ServedBy` with none. Pointing is
  paced as chat is.
- **A guest serves only whom it was vouched for, and only the party's window** (`Streaming::vouch`). A ticket
  goes as its member leaves.
- **A ticket outlives the host that vouched it** (`Streaming::hosted_by_another` forgets only the old host's
  own serving).
- The asker keeps the song under the guest that serves it, one connection a seat; `NotInTheRoom` on a first ask
  is retried within `ARRIVING_WAITED_FOR`. **The serving guest leaving drops every song from it at once**, so a
  waiting read fails. The host's own copy is taken whenever it has one.
- **A punch between guests is passed on by the host** (`forward_a_punch`), only for a pair it brokered. The
  relay carries two guests only once the one reached has sent toward the other (`Relay::open_toward`), so a
  member reaches no guest not serving it.
- Older builds refuse tags 11 to 14 as unknown and nobody is pointed to them.
  `Party::as_a_build_before_guests_served` is the tests' way to act as one.

### Cuts and songs from a service

- **A cut crosses as the file it lies in, with the span** (`PartyCut::of`), so the guest's engine opens it as any
  cut (`open_span`) and its study measures the span. Rows of one file share one copy.
- **A song the host plays in place from a service is fetched once more, once, for every guest**
  (`party/fetched.rs`). The engine's decoder holds the only handle on the host's stream (the songs ahead are not
  open at all) and a tap would put a second reader on the engine's reading path. So the host opens it again
  through the playing `Sources`, **only on a guest's first ask**, on one `resonate-party-fetch` thread, into
  memory. A seekable stream is fetched from where the latest ask stands.
- Unfetched bytes are waited for at most `A_RANGE_WAITS_AT_MOST` (2 s), then `Busy`, so no guest's reader is
  held past `A_READ_WAITS_AT_MOST`.
- Every failure is its own refusal, never a wait. A length told only once all has come (TIDAL's DASH) answers
  `Arriving`; the guest asks again for `ARRIVING_WAITED_FOR`, then sits it out until looked for again.
- **Handing a service's song on is the listener's to choose**: the party is theirs and its guests people they
  invited, and the cost is one more fetch per song and an upload per guest.

### What the guest keeps

- **In memory only, in 256 KiB blocks**, fetched one range at a time by one task, the song a reader waits on
  first. A read waits at most `A_READ_WAITS_AT_MOST` (4 s, under `Sources::READ_WITHIN`), so a seek far ahead
  waits for its range, not the song.
- At most `SONGS_STREAMED_AT_MOST` (5) songs of at most `LARGEST_SONG_STREAMED` (256 MiB), and what leaves the
  window is let go each look (`PartyStreams::keep_only`). Nothing is written to disk.
- **A larger file is held in part, never refused** (`held_in_part`): its head and tail blocks kept since every
  decoder reads them, the rest from the reader onward (`BLOCKS_HELD_AT_MOST`,
  `BLOCKS_KEPT_BEHIND_THE_READER`, `let_go_of_the_farthest`); a read at either end does not move the fetching
  (`moves_the_reader`). Such a file is never whole, so never studied.

### On the desktop

- **A streamed song is a song played in place** (`party_streamed.rs`): queued as `party:<row>.<extension>` and
  opened by `PartyStreamedFiles`, a `MediaProvider` in every playing `Sources`, so it is read on the engine's
  reading thread, never the audio callback. Tags, cover and embedded lyrics are probed as a served song's are;
  the library never holds it. `StreamedHere` holds the one `Streamed` for the party's life.
- **`PartyFollowed::streamed` says whose copy is heard** (`PartyCopy`, from the seat fetched from against the
  room's host now): the host's, or a named or nameless guest's, so after a takeover the old host's copy is
  theirs by name. The terminal says so; the window does not.
- **A streamed song is studied once whole, from memory** (a guest never opens a played-in-place song twice,
  since that costs the network): a `resonate-party-study` thread waits with `arrived_whole_within` (never
  reading a block early, which would make the fetcher favour it), waits out Game Mode, runs
  `resonate_analysis::study` over the bytes. The `Study` is kept in memory only and `PartyHinted` answers the
  row's hints from it. The song playing when its study lands keeps its gain.
- `PartyStreamed::held_whole` is a whole song for tests.

### On the phones

- The same shape (`resonate-mobile`'s `party_streamed.rs`): `Together` holds one `PartyStreaming`, which every
  playing `Sources` is made through. The seat puts its queue back before the songs are let go.
- The host's `PartySong` is kept beside the song, so the queue, snapshot and lock screen name a streamed row by
  the host's words. A `party:` row is never saved with the zone's queue nor counted as a listen.
- **A streamed row shows the cover and lyrics its file carries** (`party_streamed/shown.rs`, `StreamedKey`). A
  head not yet arrived answers `Error::Decode`, not remembered as a missing cover, so it is asked again. Art
  revisions carry the party (`revision_of`), so a reused row number never shows an earlier party's cover.
- `ListeningParty.following` says `InStepStreamed` or `InStepStreamedFromAGuest`, with `streamed_by` for the
  name.

## Following

`Follow::step` takes what the host says and this seat hears and answers one `Doing`.

- **A song arrives by `Find`, once per row**, on a finder thread: by recording, again with a blank album so a
  compilation counts, then ISRC, then `found_exactly` (folded title and artist equal, both lengths known and
  within 3 s, since `Song` has no ISRC). The current and next three are found, so songs hand on gaplessly.
- **The queue behind the song is kept current, not found again on reaching it** (`party/ahead.rs`,
  `Seat::keep_ahead`): one search in flight for the host's next `SONGS_FOUND_AHEAD` rows, then what lies behind
  the playing row is replaced, keeping the longest common prefix by `QueueStamp` so gapless preparation
  survives. Each edit is guarded by the queue revision of the view it read
  (`request_if_the_queue_is_still`), and a song within `TOO_NEAR_THE_END_TO_CHANGE_WHAT_FOLLOWS` of its end is
  left alone. New stamps go into `rows` in the same look, so `added_here` never reads them as the guest's.
- **`Seat::take_up` is ordered as a zone handover is** (`zones.rs`): `SetRepeat(Off)`, `Resume` at the start
  for the row's rate, `Resume` at the place, tell the clock, `KeepInStepWith`, `Play`. `Load` would keep the
  guest's next rows.
- A row that will not resume part way sits out (`CannotStartMidSong`) and is retried every
  `TAKEN_UP_AGAIN_AFTER`, at most `TAKEN_UP_AT_MOST` times.
- **`take_up` answers what it did to the queue** (`InStep`, `Queued`, `Untouched`), and `InStep` and `Queued`
  alike stamp `rows`, so the host's songs standing in the queue are never read as songs added here.
- **A party plays at 1× on every seat** (`Command::HoldTheSpeed`, released on drop): the clock is song time
  against wall time.
- **The row is a `QueueStamp`**, which the seat maps to the host's rows. A guest just past a song's end is
  handing on and left alone for `HANDED_ON_WITHIN`.
- **A pause here is sitting out**, after `PAUSES_SEEN_BEFORE_SITTING_OUT` looks; play rejoins where the host is.
- **Drift is corrected only when it lasts**: past `OUT_OF_STEP_PAST` (40 ms) for `SAMPLES_BEFORE_A_NUDGE`
  looks, at most every `NUDGES_APART`. Past `FAR_ENOUGH_TO_SEEK` (2 s, more than the ring holds) it seeks.
- **`Command::Nudge` is a ring correction, not a rebind** (an audible gap): fade out, `hold_in_step`,
  `keep_in_step`, fade in, reading a stamp taken under the hold. Refused while a boundary waits, a splice is
  pending, without a fade (DoP) or on a `holds_seconds_downstream` sink.
- **A renderer is lined up once a song** (`PartyNow::coarse`), since its clock cannot be stepped.

## A guest's own queue

- **The saved queue stays the one from before the party, so even a crash resumes it** (`Together::following`
  stops `keep_the_queue`; the phones' `save_zone` skips it), and handoff reads what is kept.
- `Seat::put_back` restores queue, shuffle and repeat on leaving, the room ending or being turned out. A song a
  guest adds during a party is taken out and asks the host (`added_here`, `PartySaid::Ask`).
- **A song whose file moves stays the party's**: rows are known by location stamp, so the seats follow moves
  (`Engine::follow_the_moves`, `Seat::take_the_moves`, `followed_the_moves`), including the queue from before.
  The host keeps naming a moved row as first told (`named_as_first_told`), so no guest takes it up again.

## The room

### Who may speak

- First frame `Room` (`server.md`): a guest's frame reaches only the host and a host's everyone, so nobody
  forges the host, who proves itself with a token not in the link.
- **The room's id commits to that token** (`PartyKey::hosted_by`, `Committed`: 20-byte secret, salt
  `resonate-party/2`, plus 12 bytes of commitment), so the server makes the room for that host alone and a room
  past its grace is not open to whoever knocks first. A 35-symbol code of an older host (`FirstToClaim`, salt
  `resonate-party/1`) is made first come, as before.

### What is told

- The party's words are sealed under its key, and a typed name (empty by default) travels only in them:
  `Hello` to the host, who tells everyone through `People` only on change and at most every
  `PEOPLE_TOLD_AT_MOST_EVERY`. **A name is cut to `LONGEST_NAME` where read**, so a repeating guest cannot
  starve the host's `Now` frames. A guest's words open under `LARGEST_SAID_OPENED`.
- `Now` (song, next rows, playing, position, server moment) is told on change, on a jump past
  `HOST_MOVED_PAST`, every 2 s and to a late guest.

### Reconnects and endings

- A seat retries from 1 s to 15 s, and the room waits 30 s for its host from the latest drop.
- **A request, turn-out or dismissal made while reconnecting is not lost** (`SAID_WHILE_AWAY_AT_MOST`, sent
  after the next welcome).
- **A request is named by its id, never its index** (`RequestId`), so *Play next*, whose search takes seconds,
  removes the request it found; a press claims it first (`claim_a_request`), so a second press does nothing.
- **`ServerTooOld` only after `CLOSES_BEFORE_WELCOME_FOR_TOO_OLD` (3) clean closes before any welcome**; one is
  a lost connection. A test doorman reads the opening frame before closing, since Windows resets a socket closed
  with bytes unread and throws away the close frame.
- **`NoSuchRoom` is `NoSuchParty` only after `NO_ROOM_ANSWERS_BEFORE_NO_SUCH_PARTY` in a row**, since a guest can
  arrive before the host made the room.
- **A turned-out guest reads the party as over however its notice was lost**: a session ending as a lost
  connection looks through what was read for `RoomEnded` (`ended_in_what_was_read`), and `RoomEnded` answering
  `Room` is `Ended`.

## Handing the party on

A host who must go hands the party to someone present, and the room outlives them (`Party::hand_over`, no server
change).

### The handover

- The host sends that member alone `PartySaid::HandOver` (tag 6) carrying the host token. The member keeps it,
  turns `hosting` on and reconnects at once (`Ended::TakingOver`), keeping its guest session open (`LeftBehind`)
  until the new `Room` is answered, so nobody hears it leave.
- **A guest takes whoever it hears from as the host** (`said_to_me` moves `host_id`), so others follow with
  nothing told; a reconnecting guest learns it from `RoomWelcome`.
- The old host shows `PartyHanding::To` until it hears the new host, then `PartyReach::HandedOver` (terminal;
  leaving no longer ends the room). A member that never takes it (an older build) turns it `NotTaken` after
  `HANDED_OVER_WITHIN`.
- **Following turns to hosting without moving the queue** (`Guested::TookOver`, `as_the_party_knows`,
  `inherit`): songs are named by the old host's rows, so no guest takes one up again.
- The front ends ask twice (`handing_armed`, `rememberSecondPress`, iOS a dialog).

### Songs half-arrived

- **Every half-arrived song keeps arriving from the seat sending it**, to the taker and other guests, directly or
  through the relay: another seat's copy is another file, so the song is asked of nobody else. A song keeps
  whose copy it is (`copy_of`), asked under the serving of the host now or of one it was handed from
  (`handed_from`). Further handings add to `handed_from` (`handed_on_from`), and a seat leaves it once nothing
  from it still arrives.
- **The old host stays in the room, silent, while anyone still asks it for a song** (asked within
  `SERVED_ON_UNTIL_UNASKED_FOR`, 10 s): it gives up the host token, opens its relay to ticket holders and runs
  `served_silently`, saying nothing and only carrying relay datagrams. Members hear only the host's frames, so
  nobody takes it for host. It leaves once unasked, as the host leaves, as the room ends or turns it out, or on
  a lost connection, and never returns. Asking keeps it, not a held ticket (a guest holds one all party).
- On its `RoomLeft` a member drops songs not yet whole from it over the relay, keeping direct connections.
- Should the taker's guest session end first anyway, the new host vouches for itself under the old ticket
  (`vouch_for_here`) and retries `NotInTheRoom` for `ARRIVING_WAITED_FOR`.
- The room's `turned_out` belongs to the room, so a turned-out guest stays out under the new host. The new host
  keeps the chat.

## Chat and reactions

A guest's `PartySaid::Chat` (tag 4: words or a `PartyReaction`) reaches the host alone, which mints a
`PartyLine` and tells everyone in `Chatted` (tag 5, at most `LINES_TOLD_AT_MOST`). Nothing is kept on the server
and it is sealed like every word.

- **The host tells lines at most every `CHAT_TOLD_AT_MOST_EVERY`**, batched, so chat cannot crowd `Now` frames
  out of the server's rate.
- **A person says at most `LINES_A_PERSON_SAYS_AT_MOST` in `LINES_COUNTED_OVER`** (`ChatPacing`; the host
  uncounted); the rest are dropped.
- **A line is cut where read and written** (`LONGEST_LINE` 280 bytes, control characters as spaces, names to
  `LONGEST_NAME`).
- A line's id is the host's counter seeded at random, so lines stay apart across hosts and are kept once; a
  seat keeps `CHAT_KEPT_AT_MOST`, and an arriving guest is told the last 64 (`tell_the_chat_so_far`).
- A later reaction is refused alone (`Malformed::Reaction`). An older build misses only the chat.
- The window draws a *Chat* card (`views/party.rs`), `resonate party` prints lines and says stdin lines, the
  phones use `party_say` and `party_react`.

## The guest's queue and the terminal's start

- **A guest's added song is removed by its `TrackId`, never by row** (`remove_by_identity`), **and only once it
  can be told to the host**; one `song_of` cannot name stays queued.
- `party start` reads its settings (`settings_wanted`) before building a player, so a device with no server
  plays nothing.
- **Requests are shared fairly**: `WANTS_KEPT_AT_MOST` waiting and `WANTS_KEPT_FROM_ONE_GUEST_AT_MOST` from one
  guest, dropped silently past that. Asks are not paced as chat, since an album arrives as a burst.

## The lock

- **The room's lock is never held across a search, a thread join or a command**: a front end reads the party
  from its drawing thread. A request is taken only once its insert went (`taken_once`), and leaving takes the
  room out and drops it outside the lock, since dropping joins the seat thread.
- Beginning or joining leaves any party first, so the old seat puts its queue back before the new one remembers
  it, and **one change at a time** (`replaced` holds `CHANGING`).
- **Removing the zone a party is seated on leaves the party first** (`leave_a_party_seated_on`,
  `party_left_on`), or the next zone given that id would read as following it.

## Surfaces

- The window's **Listening Party** pane (`views/party.rs`) is reached from the *Listen together* card at the foot
  of Home, with no sidebar row. `resonate party start FILES` and `join LINK` run until interrupted or the room
  ends. The phones poll one `ListeningParty` (`party_shown`).
- Pasting a link into the search field joins at once (`Together::accept`, the first zone), being asked for.
- **A party link from outside the app asks first, everywhere**: on the phones (`TogetherState.arrive`,
  `partyOffered`, `PartyOffer`; Android's `Together.arriving` with `InvitationLinks.isAParty`), and on the
  window for an argument or `OpenUri` (`Arrival::{FromOutside, FromTheBus}`, `Followed::PartyOffered`,
  `views/party_offer.rs`). Focus lands on *Cancel* and no key confirms. Join sends the zone shown.
- **A shared-playlist link naming another server asks too** (`shared-playlists.md`,
  `invitation_naming_another_server`, `ListOffer`).
