---
paths:
  - "crates/resonate-sync/src/shared/**"
  - "crates/resonate/src/together.rs"
  - "crates/resonate-ui/src/views/sharing.rs"
  - "crates/resonate-mobile/src/sync/shared.rs"
  - "crates/resonate-library/src/synced.rs"
---

# Shared playlists

A playlist shared with other people is its own sealed space on the sync server. It never touches the pairing
key, there are no accounts, and the server reads nothing it keeps.

## Keys and what a link gives

- **An edit key derives a view key, never the reverse** (`shared/key.rs`). The view key derives the sealer and a
  read token; the edit key adds a write token. A code is the pairing code's spelling behind `E-` or `V-`.
- **A view link cannot write because the server refuses it** (`View` has no way to ask), so ops are not signed.
  Editors trust each other (one can compact or write nonsense); removal is the answer.
- **A list's space commits to its write token, so a view link cannot claim it first** (`EditKey`, `ViewKey`,
  `Committed`). The server tells owner from viewer only by the space id, and a list may be shared offline with
  links out while its space waits. The edit key (salt `resonate-shared/2`) derives the write token and a view
  secret, and the space is `SpaceId::committed_to` the token's digest, which the server checks before making it.
  Both codes are 55 symbols; the older 35-symbol length is the version.
- **Signing was rejected** for this: a view link would need a public key and every record a signature checked
  on every device, while the commitment needs nothing of the record format, merge or an older server.
- **A link handed out before commitments keeps working, claimed first come** (`FirstToClaim`, salt
  `resonate-shared/1`). No step moves such a list, since that would strand unjoined view links; the open gap is
  only one shared offline before this build, which the owner sees as `TurnedAway(Token)`. An older build reads a
  55-symbol code as a bad length.
- **A link is `resonate://shared/<code>`** (`?server=` off the hosted server), or `https://<host>/s/#<code>`,
  which chat apps linkify. The fragment never reaches the server; the page opens the list in the browser
  (`server.md`). A list on another server names it and its page is there (`named_in_a_link`), so a self-hosted
  list is never sent to the hosted page.
- **A link from outside naming another server than this device's asks before joining**, since joining makes the
  device reach that server every five minutes (`Arrival::FromOutside`, `naming_a_server_other_than` ignoring
  case and a trailing slash; `Followed::ListOffered`, `views/list_offer.rs`: focus on *Cancel*, no key
  confirms). A build with no window refuses it. Pasted or typed links join at once; the phones ask likewise
  (`mobile.md`).
- **A link from the session bus asks whatever server it names** (`Arrival::FromTheBus`), since any program that
  can talk to MPRIS, a sandboxed one included, could otherwise join the listener to a stranger's list. A second
  launch handing over a link travels this way too.

## The merge

- **An op log, not a whole list last writer wins** (`shared/op.rs`), since two people editing at once is
  ordinary. A row has a random `EntryId`, a fractional `Place` (`shared/place.rs`, last writer wins) and a
  removal that is final; re-adding is a new row. The name is last writer wins. A `Member` carries a typed name
  and an x25519 public key. Every op is idempotent and commutative, except below.
- **The first key heard for a `MemberId` stands** (`Person::public`). A later `Member` may rename, never rekey,
  else someone about to be removed could put their key under everyone's id and open every seat of the reset.
  An all-zero key (written for someone heard only leaving) is no key.
- **A stamp is believed at most a day past the wall clock** (`heard_ops`), and every list keeps its own
  `Clock`, or one op near `i64::MAX` would freeze every list's clock. A list kept before the bound is
  restamped as it loads (`restamped_past_the_bound`, ranked in old order), and an editable one owes what it
  restamped so others converge.
- Two adding at one spot both keep their song. A snapshot is the state as ops, so compaction needs no second
  format; a later build's op is passed over.

### Bounds

- **At most `ROWS_AT_MOST` (10 000) rows shown**, the first by place and entry id, cut the same on every device.
- **At most `ENTRIES_KEPT_AT_MOST` entries kept** (tombstones counted) and `PEOPLE_KEPT_AT_MOST` people: always
  the smallest ids ever named, whatever order ops came in, so every device folds alike and a hostile writer costs
  a follower no more. Removals free no slot.
- A record holds at most `BUNDLE_OPS_AT_MOST` ops and inflates to at most `LARGEST_BUNDLE_OPENED`
  (`decoded_ops`). The kept list and owed ops are read under `decoded_kept_ops`.

### Places

- **No minted place is longer than `LONGEST_WORKING_PLACE` (64)**, far under the `LONGEST_PLACE` (4 096) a
  reader takes: a place grows a byte per about eight songs put at one spot, and an op past the limit is refused
  everywhere, its writer included. A place read off the wire ends in a non-zero byte (`Malformed::NotAPlace`).
- **`settled` is the one way places are minted.** Where neighbours leave no room, it respreads the rows beside
  until the places either side are at most `LONGEST_RESPREAD_PLACE` (16) apart. 16 was measured: about one row
  moves per song added at a spot; from 24 up thousands move. Wire and older builds are unchanged.
- **A row moved only to make room is stamped just after the placement it replaces** (`Stamp::just_after`), so a
  drag another person made meanwhile wins however late it is heard.
- A list an older build kept with overlong places is healed as it loads
  (`shortened_past_the_longest_place`) and owed again whole.

### Appends and compaction

- **What a device owes goes up in as many `Append`s as it takes** (`append_frames`, at most
  `BLOBS_A_FRAME_AT_MOST` blobs and `APPEND_BYTES_AT_MOST` a frame), each waiting for its `Appended`, so
  nothing refused partway is re-owed.
- **Compaction is staged as the device ledger's is** (`sync.md`), since the server's default space exceeds a
  frame. A `Stale` to `Stage` (older server) or `SpaceFull` backs it off (`Oversized`) and still ends the round
  with `Bye` and `Reached`, so the list still syncs. A `SpaceFull` to an `Append` turns the list away.

## The seam

- **A shared list is an ordinary catalog playlist** (`SharedCatalog`), so every pane, the CLI, the bus and the
  phones read it unchanged. `playlist_shares` flags it by `(id, created)`, written in one transaction with the
  row, and `synced_playlists` leaves flagged rows out of the personal ledger.
- **A look diffs the catalog against what was last written** (`diff.rs`): rows pair by name, then `held_as`, in
  order, so duplicates survive; a row a rescan left unnamed removes nothing; unheld rows keep their place
  (`SharedShown::unheld`); a moved row is the longest rising run's complement, so one drag is one op.
- **A look notes the revision it began at, never the one it ended at.**
- **What others wrote is laid over the catalog only once it is read again** (`materialised`,
  `edited_since_the_look`), and **`shared_write` names the `LocalShared` it was read as**, compared inside its
  transaction (`Refused::Overtaken`, retried `WRITES_OVERTAKEN_AT_MOST` times). An edit made while the exchange
  waited on the network is never written over.
- What a visit heard is written however the visit ends (`written_if`, `written_though_broken_off`).
- **A followed copy refuses every edit** (`Error::PlaylistReadOnly`) but may be removed, which is leaving. The
  phones read `MusicPlaylist.followed` from the catalog, so it shows with sync off.
- **Removing a list here is leaving it**, never removing songs for others (a `Left` op). A friend's edit drops
  the list's undo steps.

## Your own devices

- **Sharing a list never tells your other devices to delete it**: a mapped list leaving the personal view would
  be a tombstone, so the look asks `Catalog::hides_as_shared` and sets the ledger's `released`.
- `Change::Share` (tag 10) carries the code, member and secret under the pairing key, so a listener's devices are
  one `Member` (`store::Me` per list). An older build skips it and keeps its copy.
- `Catalog::shares_here` answering `None` (service not running) says nothing; only an empty list says all were
  left.
- A share takes every catch-up path the ledger's other tables take (owed again with everything, after a space
  made anew, forgotten with the space, owed again after an older build's compaction).

## Removing someone

- **Removal is a reset** (`moved.rs`, `Running::reset`): new keys, the new code sealed to each remaining
  member's x25519 key, the old space `Close`d with those seats, then move. `Close` is first come and kept apart
  from the log, so two resets race to one answer and the removed person cannot compact it away. Who finds no
  seat, view links included, keeps their copy as their own list (`shared_unflag`).
- **Seats are sealed only after the space is caught up** (`caught_up`), so someone who joined since the last read
  keeps theirs; the remover's seat is sealed to their own personal key whatever the list holds
  (`seats_after`).
- **A reset knows its own close by its bytes** (the seats use one-time keys). Any other word means an earlier
  reset won: `followed` takes it, applying `Left` for whom it removed, moves there and resets again, at most
  `RESETS_OVERTAKEN_AT_MOST` times (`Error::ResetOvertaken`). It never stops in an older reset's space.

## The service

- **A space made anew is told by its incarnation, as the ledger's is** (`sync.md`): the store's
  `lists.incarnation` (`A_LIST_KNOWS_ITS_SPACE_BY_ITS_INCARNATION`), `Share` and `View` said at
  `INCARNATION_VERSION`. Another incarnation or a head below the cursor owes an editor's whole list again
  (`owe_everything`), and only rewinds a view link (`read_from_the_start`, since a list owing ops is visited at
  every poll).
- A server before incarnations is remembered and visited at `PROTOCOL_VERSION`. The browser page keeps no
  cursor and is told none.
- **No session is held open** (`shared/service.rs`): one thread asks `Heads` every five minutes (every five
  seconds while a list is shown, `Shared::watch`) and opens a session only for a space that moved or owes, so a
  person in many lists stays inside `--attempts-per-minute`.
- Offline, sharing and editing work and what is owed goes later. Under *This network only* nothing can be shared.
- An old server is `ServerTooOld` only after `CLOSES_BEFORE_ANSWER_FOR_TOO_OLD` (3) clean closes in a row before
  any answer; one close is `Unreached`.
- `shared.lock` keeps one process per catalog (`SharedBusy`), since two would mint two entries for one edit.
  `Shared::leaving` lists the lists whose `Left` is still owed. `resonate shared` is the terminal's way in
  (`binary.md`).
