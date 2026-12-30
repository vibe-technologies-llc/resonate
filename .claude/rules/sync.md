---
paths:
  - "crates/resonate-sync/**"
  - "crates/resonate/src/sync.rs"
  - "crates/resonate-driven/**"
  - "crates/resonate-library/src/synced.rs"
  - "crates/resonate-library/tests/synced.rs"
  - "crates/resonate-library/src/answers.rs"
  - "crates/resonate-library/src/db/marks.rs"
  - "crates/resonate-core/src/answer.rs"
  - "crates/resonate-ui/src/views/settings/sync.rs"
  - "crates/resonate-mobile/src/sync.rs"
  - "crates/resonate-mobile/src/sync/answers.rs"
  - "crates/resonate-mobile/src/sync/bookmarks.rs"
  - "crates/resonate-mobile/src/sync/driving.rs"
  - "android/app/src/main/java/org/resonate/android/ui/settings/DrivenDevice.kt"
  - "ios/Sources/Resonate/DrivenDeviceView.swift"
  - "fuzz/fuzz_targets/sync.rs"
---

# Device sync

`resonate-sync` keeps a listener's devices in step: playlists and saved-query playlists, track favourites, bookmarks, listening history,
what each device was playing and what a lookup or study learnt about a song (kept lyrics, a study, a release) travel through a server that cannot read them, or straight between
devices on one network when the server is away; songs travel from one device to another directly, or through the server's relay where no direct path opens.
It reaches `resonate-core` alone among workspace crates (the layering job refuses the library,
engine, gpui, `ureq`, serde); the binary, the mobile boundary (Android and iOS) and
`resonate-server` reach it.

- **What only a device runs sits behind the `device` feature**, a default that
  `[workspace.dependencies]` turns off and the binary, `resonate-driven` and `resonate-mobile`
  name again: the
  service (`service.rs`), peers (`peer.rs`), nearby discovery (`nearby.rs`), STUN, the relay, the
  party's and the shared lists' services (`party/service.rs`, `party/seat.rs`, `party/utc.rs`,
  `shared/service.rs`, `shared/appending.rs`), dialling the server over QUIC and WebSocket
  (`quic/device.rs`, `web/device.rs`, `routes.rs`) with the trusted roots and the peer
  certificate, `fresh.rs` and an export's `ExportReceiving` (`consulted/receiving.rs`), with
  `mdns-sd`, `if-addrs`, `rcgen`, `socket2`, `ahash`, `tokio-rustls`, `rustls-native-certs` and
  `webpki-root-certs`. Without it the crate is what `resonate-server` links: the wire, framing,
  sealing, key derivation, the ledger, the shared-list and party vocabulary and the server's side
  of a WebSocket (`accepted`). A test of device code is gated with it, and the crate's own
  dev-dependency leaves the default off, so `cargo xtask lint --full` lints the crate once more as the
  server links it (`SYNC`'s line in `plan.rs`, `build.md`) and the layering job refuses
  `mdns-sd`, `if-addrs` and `rcgen` in that tree and in the server's shipped one.

## The pairing key and what it derives

- **One random key is the account.** `SyncKey` = 20 bytes from `ring`'s `SystemRandom`; its
  code (`SyncKey::code`) is Crockford base32 (32 symbols) plus 3 check symbols (low five bits of the first
  three SHA-256 bytes), written in groups of five. Parsing drops dashes and spaces, ignores case and
  reads `I`/`L` as `1`, `O` as `0`; a wrong length, symbol or check is a typed `CodeRefused`.
  `Debug` prints `<withheld>`; `config.rs` withholds `sync-key`. **The code travels as a link
  too**: `SyncKey::link` is `PAIRING_LINK` (`resonate://pair/`) plus the code; `from_link` reads it
  or a bare code (`a_pairing_link_reads_back_as_its_key_and_a_bare_code_reads_too`). The
  desktop draws it as a QR code (`ui.md`); the iPhone and Android open it from the system camera through
  their `resonate` URL scheme (`ios.md`, `android.md`), so no app of ours asks for the camera.
- **HKDF-SHA256 (salt `resonate-sync/1`) derives everything, one `info` each**: `space` (16 bytes,
  the `SpaceId` the server files records under), `token` (32 bytes, the bearer the server keeps
  the SHA-256 of), `seal` (ChaCha20-Poly1305 key), `peer` (an Ed25519 seed). The server sees a
  space id, the token's digest, random `DeviceId`s, sealed blobs and addresses: no name, no code,
  no title. A new code is a new space; the old one ages out on the server.
- **A record is sealed after deflating**: `seal::sealed` deflates (flate2, pure Rust), seals under a
  random 96-bit nonce with the space id as associated data, and prefixes the nonce. `opened` takes
  a ceiling from its caller and refuses a blob that inflates past it (`Error::TooLarge`): `LARGEST_OPENED`
  (64 MiB) for the ledger's bundles, `LARGEST_BUNDLE_OPENED` for a shared playlist's record (at most
  `BUNDLE_OPS_AT_MOST` ops, each the longest an honest op is), `LARGEST_SEATS_OPENED` for a closed
  list's seats, `LARGEST_SAID_OPENED` for a party's words, `LARGEST_CANDIDATES_OPENED` for a punch's
  candidates and `LARGEST_DATAGRAM` for a beacon, so a peer or an editor cannot make a device inflate
  more than an honest sender could. A blob that does not open is logged and passed over, its seq still counted.

## The wire

- **A frame an earlier build sent is read as it was sent**: `fuzz/seeds/sync` holds frames earlier
  builds wrote, and `tests/seeds.rs` reads every one as its kind (`ToServer`, `FromServer`,
  `ToPeer`, `FromPeer`, a bundle) and writes it back byte for byte
  (`every_frame_an_earlier_build_wrote_is_read_as_its_kind_and_written_back_byte_for_byte`), every
  file in the folder having a kind (`every_seed_in_the_folder_is_held_by_a_kind`). A seed is frozen
  once its frame is sent, pinned by the FNV-1a of its bytes: a changed frame gets a new seed beside
  it, never an edited one. A round trip alone cannot see a writer and a reader changed together, so
  `frames_a_released_build_wrote` holds the values behind the seeds produced by the `v0.16.1` release's
  own encoder (every client and server frame of the main exchange, the peers' holdings, fetch, changes, tags and covers) and
  `every_frame_a_released_build_wrote_is_what_this_build_writes_and_reads_from_the_same_values`
  fails on a frame written otherwise than the seed or read as other values than it. `records` is the one seed no build since the first reads, its blob shorter
  than a seal (`records_whose_blob_is_shorter_than_a_seal_are_refused_as_no_build_since_the_first_sends_them`);
  `records-sealed` is the frame a server sends.
- **Hand-encoded, no serde** (`wire.rs`): `Writer`/`Reader` with LEB128 lengths and zigzag signed
  numbers; every length is weighed against what is left before anything is allocated, a count
  against the least each item takes (`Reader::count_of`), so a frame read before the token is checked
  cannot make the server hold many times its size, and a list read off a count reserves at most `RESERVED_AT_MOST` (1 024) items ahead (`wire::reserved`), growing only with what decodes, so a count in a deflated record cannot ask gigabytes of a reader before anything is read; a sealed blob shorter than nonce and tag
  (`SEALED_AT_LEAST`, 28) is `Malformed::Short`; **an `Append`'s blobs and a `Compact`'s or a
  `Snapshot`'s parts are at most `BLOBS_A_FRAME_AT_MOST` (4 096) a frame** (`Malformed::Overlong`
  past it), so one frame of tiny blobs cannot ask the server for a million digests and lookups under
  its store's lock (`an_append_of_more_blobs_than_a_frame_carries_is_refused_however_small_each_is`);
  text is at most `LONGEST_TEXT` (`Writer::text` cuts a longer one on a letter, so what a device writes it can read back); a frame ends exactly
  where it says (`Malformed::Trailing`). Frames are a
  4-byte big-endian length and at most `LARGEST_FRAME` (32 MiB) on one bidirectional QUIC stream.
  `fuzz/fuzz_targets/sync.rs` decodes every frame and bundle and requires a decoded one to read back
  as itself.
- **A device left unnamed is called `<host> (<platform>)`** (`Me::called`: a chosen name wins, else the host and `Platform::label`, else the platform's own word). The desktop's host is the kernel's hostname (a Mac's without its `.local`), Android's the user's device name (`Settings.Global.device_name`, else `Build.MODEL`) through `sync_device_called`; iOS withholds the device's name, so an iPhone stays `iPhone`.
- **A device names its platform in one byte**: Linux 0, Android 1, iOS 2, Windows 3, macOS 4, other 255; a tag a later
  build adds reads as `Other` (`every_platform_reads_back_and_a_later_one_reads_as_other`), and the
  ledger keeps the same codes.
- **A bundle's changes are each length-prefixed**, so a change of a later build's tag is skipped,
  not refused (`a_bundle_of_every_change_reads_back_and_an_unknown_change_is_skipped`). **A record
  from the server is read change by change** (`read_bundle`): a later build's tag or answer kind is
  `Unread::Later`, a known change that does not read is `Unread::Refused`, and the changes beside
  either are applied, so one malformed change never costs its siblings; the ledger keeps both kinds
  of unread change and carries them into its snapshot (*The ledger*). `decoded_bundle` stays strict,
  for a neighbour's `Changes`, the seeds and the fuzz target. A record that does not open under the
  key, or whose bundle's own framing breaks, is still passed over and the cursor moves past it:
  every build seals and frames a record alike, so such a record is damaged, not later. **A saved
  query is `Change::Query` (wire tag 6)**: key, stamp, then a body (name, optional text, sort code,
  reading code, optional row cap) or none for a tombstone; a build without it skips it as it skips any
  later tag. The two codes are the library's `SortOrder::code` and `Direction::code` (`coded` reads
  them back; `store::sort_code` and `direction_code` are the same numbers), which the desktop and the
  phones both store and so are never renumbered; a new order is a code appended (`SortOrder::InTune`
  is 11), and a sort code a reader does not know is a later build's order, written and read as
  relevance and passed on as it came (`library.md`'s *A saved query's direction is its own column*),
  so the wire needs no change for one. One cost of that tolerance: a build without tag 6 and
  from before `CHANGES_UNREAD_ARE_CARRIED_FORWARD` that compacts the server's log writes a snapshot
  lacking the queries. **A device hearing a `Compacted` it did not ask
  for owes every query again** (`Ledger::owe_queries`) and pushes at once, so the records after the
  snapshot carry them to a device joining from the server alone
  (`saved_queries_compacted_away_by_a_build_without_them_are_told_to_the_server_again`). Its own is
  the `Compacted` whose `through` is the one it asked (`Link::compacting`, `compacted_by_another`):
  another device's arriving while its own waits is another's, and its own still waits. **Two
  namesakes made apart folding into one is a change of its own**: `Change::PlaylistFolded` (wire
  tag 8: the folded key, the key it went into, the folded playlist's entries) and
  `Change::QueryFolded` (tag 9: the two keys); a build without them skips them and still reads the
  folded key's tombstone and the merged survivor beside them. **The layout a device files by is
  `Change::Layout`** (wire tag 11: the device, the layout's text as the organise key spells it, the
  stamp); a build without it skips it as any later tag
  (`a_bundle_of_every_change_reads_back_and_an_unknown_change_is_skipped` holds the skip), and, like
  a query, a snapshot an older build compacts lacks it, so `owe_queries` owes the layouts too.
  **A song deleted from every device is `Change::Deletion`** (wire tag 12: the recording, whether it
  is deleted or answered by the song being added again, the stamp); a build without it skips it as
  any later tag and keeps every song, and a snapshot such a build compacts lacks it, so
  `owe_queries` owes the deletions too. **A bookmark is `Change::Bookmark`** (wire tag 13: its
  `BookmarkKey`, the stamp, then a `BookmarkBody` (the recording, the length of the copy it was kept
  in and the place from that copy's start, both in milliseconds as every duration on the wire, and
  an optional name) or none for a tombstone); a build without it skips it as any later tag, and a
  snapshot such a build compacts lacks it, so `owe_queries` owes the bookmarks too
  (`a_bookmark_reads_back_among_its_siblings_under_a_tag_past_every_earlier_builds`,
  `bookmarks_compacted_away_by_a_build_without_them_are_told_to_the_server_again`); the fuzz seeds
  `fuzz/seeds/sync/bundle-bookmarked` and `changes-bookmarked` carry one with a body and one tombstoned
  (`the_bookmark_seeds_are_read_as_the_bookmarks_they_carry_one_of_them_tombstoned`).
- **A server address of `ws://` or `wss://` runs the same frames over a WebSocket** (`web.rs`, its dialling in `web/device.rs`: TCP,
  TLS through `tokio-rustls` for `wss`, one binary message a frame, at most `LARGEST_FRAME`),
  for a server behind a proxy that carries no UDP (`server.md`). **A plain `ws://` goes only to this
  machine**: its host must resolve to loopback alone (`on_this_machine`, an IPv4 address mapped into
  IPv6 read as itself) or `connect` refuses it `Error::PlainOffThisMachine` before a byte is sent,
  since `Hello` carries the space's token, which may `Append`, `Compact` or `Close`; a server
  elsewhere, an invitation link's `http://` page included, is reached over `wss://` or not at all
  (`a_plain_web_socket_is_refused_to_any_host_but_this_machine`). Any other address is QUIC. The
  link holds a `Carrier` (a QUIC connection, or a numbered web link) in place of a connection; the
  device pings every 25 s and a link silent for 90 s drops. **What the server sends waits in a
  channel of `FRAMES_FROM_THE_SERVER_QUEUED_AT_MOST` (4) frames** (`reading_from_the_server`):
  `read_frames` waits for room before it reads on, so a server sending `Records` faster than the
  ledger applies them is held back by the stream's flow control, never queued in a phone's memory
  (`a_device_reads_no_further_from_the_server_than_the_frames_it_has_room_for`). A web link has no observed UDP address,
  so the server's `Welcome` and `Punched` carry `0.0.0.0:0`, which a device skips as a candidate.
- **To the server**: `Hello` (version, space, token, device, cursor; said at `INCARNATION_VERSION`,
  2, below), `Append` (sealed blobs),
  `Compact` (through, snapshot parts), `Stage` (written as a `Compact` through 0 with no parts),
  `Staged` (tag 15, parts), `CompactStaged` (tag 16, through, the last parts), `Punch` (to a device, sealed candidates), `Relaying`,
  `Relay` (to a device, one datagram of at most `LARGEST_DATAGRAM`, 2048 bytes), `Bye`. **From
  it**: `Welcome` (devices online, the address it saw, head, and the space's `Incarnation` after the
  head only for a `Hello` said at `INCARNATION_VERSION`), `Snapshot`, `Records` (a device's
  own records come back as a seq with no blob, so its cursor moves without the bytes), `Appended`,
  `Arrived`/`Left`, `Punched`, `Compacted`, `Staging` (tag 18), `Refused`, `Relayed` (from a device, one datagram). ALPN `resonate-sync/1` to the server,
  `resonate-peer/1` between devices.
- **Between devices**, one request per stream: `Holdings` (answered `Held`… `HeldEnd`), `Fetch`
  (`Sending` then the bytes, or `Missing`; tags 16 and 22 carry the file's revision, *Peers*), `Meet` (device, whether records travel; answered `Met`
  with the other's device), `Changes` (whether whole, a bundle; answered `Taken`), `Tags` (a
  recording; answered `Tagged`, a `SongTags`) and `Covers` (`ToPeer` tag 5: release ids, at most
  `COVERS_ASKED_AT_MOST`, 512, the reader refusing more; answered a `Covered` frame, a release id and
  the picture's bytes of at most `LARGEST_SHARED_COVER`, 16 MiB, for each one held, then
  `CoversEnd`; a build without the request drops the stream, which reads as no covers) and
  `Lyricsfiles` (`ToPeer` tag 6: recordings, at most `LYRICSFILES_ASKED_AT_MOST`, 512, the reader
  refusing more; answered a `Documented` frame, the recording and a `SharedLyricsfile` (its words of
  at most `LONGEST_SHARED_LYRICS`, whether timed, and the document of at most
  `LARGEST_SHARED_LYRICSFILE`, 1 MiB) for each one the sender keeps a Lyricsfile for, then
  `LyricsfilesEnd`; an older build drops the stream, which reads as none) and
`Prints` (`ToPeer` tag 7: `WholeFile`s, at most `PRINTS_ASKED_AT_MOST`, 512, the reader refusing
more; answered a `Printed` frame, tag 11, the `WholeFile` and a `SharedPrint` for each one the sender
keeps a print for, then `PrintsEnd`, tag 12: the Chromaprint's encoded text of at most
`LONGEST_SHARED_PRINT`, 64 KiB, which must read as a `Chromaprint` or the frame is
`Malformed::NotAPrint`, its length in seconds, and a recognition if the sender made one: a kind
byte, `Unheard` or `Heard` with the recording, score, title and billed artist; an older build
drops the stream, which reads as none). `fuzz/seeds/sync/prints` and `printed` seed the fuzz target
and `the_seeds_of_a_print_asked_and_given_decode` holds them to the wire. **What a song's file no longer carries travels beside
  it, not in it**: a `Recording` is never extended (every earlier build reads each frame to its end
  and refuses a trailing byte), so the album artist, date, track and disc numbers and totals and
  the compilation flag go in a request of their own, asked after a fetch lands (`peer::tags_from`)
  and handed to `Catalog::land`. A build that does not know the request (`ToPeer` tag 4) drops the
  stream, which reads as `Missing` and so as no tags, and a build asking an older sender fetches as
  it always did (`the_tags_of_a_song_travel_in_frames_an_earlier_build_refuses_whole_and_the_fetch_is_unchanged`,
  `a_song_fetched_from_a_device_arrives_with_the_tags_that_device_declares_for_it`). A `Beacon` is
  a device, its QUIC port, whether it answers another and the addresses it may be dialled at; a
  `SentBeacon` is the wall second it was sent at, then a `Beacon`.
- **A listing gathered whole has a ceiling**, so a paired device cannot grow another's memory without
  end: past one, the listing is `Error::ListingPastCeiling`. `Holdings` takes at most 2 000 000 songs
  and 1 GiB of frames (`peer::HOLDINGS_CEILING`), well over a real library of long names
  (`a_library_of_two_million_long_named_songs_is_under_both_ceilings`). A page of `Kept` answers
  takes at most `KEPT_ASKED_AT_MOST` (512) answers, which is what it was asked for, and
  `KEPT_PAGE_BYTES_AT_MOST` (256 MiB) of keys and answers; the answering device cuts a page at the
  same bytes, marking no further than what it sent, and the asker asks on from a page that ends near
  them (`a_listing_of_songs_past_either_ceiling_is_refused_and_one_at_them_is_taken`,
  `a_page_of_kept_answers_past_either_ceiling_is_refused`,
  `a_page_is_cut_at_its_bytes_and_marked_no_further_than_what_it_holds`). Covers, lyricsfiles and
  prints are landed one frame at a time and gather nothing.

## The ledger

`ledger.rs` keeps `sync.sqlite` (the data folder on Linux, app-private storage on Android),
`V1` (the 0.1.0 baseline, never edited) and the `MIGRATIONS` steps after it (`ANSWERS_TRAVEL`: the
`answers` table and `state.answers_mark`; `SONGS_REFUSED_ARE_REMEMBERED`: the `refusals` table, a
recording key and when the catalog refused the song, *The service* below;
`NAMESAKES_MADE_APART_BECOME_ONE`: `minted_here`, `gone_id` and `gone_created` on `playlists` and
`queries`, a row this ledger stamped last taken as made here, and the `playlist_folds` and
`query_folds` tables, below; `SHARED_PLAYLISTS_STAND_APART`, `shared-playlists.md`; `LAYOUTS_TRAVEL`:
the `layouts` table, a device's organise layout, below; `SONGS_DELETED_EVERYWHERE`: the `deletions`
table and `state.joined`, below; `LISTENS_AGE_BY_WHEN_THEY_WERE_PLAYED`: an index on a told
listen's `at`, so a look's aging never scans the table; `UNHELD_ANSWERS_WAIT_FOR_THEIR_SONGS`:
`answers.named` and `state.held_mark`, below; `STAMPS_PAST_THE_BOUND_ARE_RESTAMPED`: data only, in
the stamps bullet below; `HELD_SONGS_OF_ONE_SECOND_ARE_TOLD_APART`: `state.held_after`, below;
`ANSWERS_OF_ONE_INSTANT_ARE_TOLD_APART`: `state.answers_after`, below;
`CHANGES_UNREAD_ARE_CARRIED_FORWARD`: the `unread` table, a change this build could not read, kept
to carry into a snapshot, below; `A_SPACE_IS_KNOWN_BY_ITS_INCARNATION`: `state.incarnation`, the
server space's incarnation last told, NULL until a server tells one, below;
`RECORDINGS_ARE_KEYED_BY_THE_WORDS_OF_THEIR_NAMES`: data only, every stored `named:` key refolded,
*A song's names key it by their words* below; `BOOKMARKS_TRAVEL`: the `bookmarks` table, a place kept
in a song under its own key, *A bookmark travels* below); `user_version` counts the steps laid, a change appends a
step, and a stamp past the list is `Error::LedgerVersion`
(`a_ledger_laid_out_at_the_first_release_is_carried_forward_with_what_it_held`); the steps a release
shipped are pinned by their text's hash in `ledger/released.rs`'s `STEPS_RELEASED` (`release.md`). All merging lives here, once for both
platforms; the catalog seam stays thin.

- **Stamps are last-writer-wins on a hybrid clock**: `Stamp { nanos, device }` ordered by both;
  `Clock::now` is never below the last stamp seen, so a device whose clock runs behind still writes
  after what it has read. **A stamp is believed at most `STAMP_AHEAD_OF_THE_WALL_AT_MOST_NANOS` (a
  day) past the wall clock**, the one bound the ledger and the shared lists share: `Ledger::arrived`
  passes over a change stamped past it (logged, before the clock sees it, so one stamp near `i64::MAX`
  cannot freeze the clock and have every later change of a key compare equal and be dropped).
  **A clock past it was this device's own wall running ahead, and is set back with what it stamped**:
  where the clock (saved, as the ledger opens, or in memory, as `look` and `arrived` begin) is past the
  bound, `kept_or_set_back` restamps every stamped table's rows past it to the wall, keeping their
  `stamped_by` and owing them, lowers the wall times this device wrote to the wall (`deletions.heard`,
  `refusals.refused`, `state.joined`) and stores the clock at the wall, in one transaction, so a
  favourite or playlist stamped while the wall ran days ahead (which every peer refused) is told
  again at an honest stamp, and a peer's later edit outranks it rather than being passed over. A
  clock within the bound is kept, so a peer's stamp within the accepted skew still lands and orders
  what follows
  (`a_change_stamped_far_past_the_wall_clock_is_refused_and_a_later_honest_edit_still_lands`,
  `a_clock_saved_far_past_the_wall_clock_is_set_back_when_the_ledger_opens`,
  `rows_stamped_while_the_clock_ran_days_ahead_are_restamped_and_owed_with_the_clock_when_the_ledger_opens`,
  `a_clock_set_back_while_the_ledger_is_open_restamps_the_rows_it_ran_ahead_with`,
  `a_favourite_stamped_days_ahead_travels_once_the_clock_is_set_right_and_a_later_edit_elsewhere_wins`,
  `a_favourite_stamped_within_a_day_ahead_lands_keeps_its_stamp_and_a_later_edit_here_still_wins`).
  The tables have no index on `nanos`, so the sweep runs only when the clock says it must. **A row an
  older build stored past it is restamped once**, by the step `STAMPS_PAST_THE_BOUND_ARE_RESTAMPED`: every stamped
  table (`devices`, `playlists`, `queries`, `favourites`, `handoffs`, `shares`, `layouts`,
  `answers`, `deletions`) takes the wall clock in SQL, keeps its `stamped_by` and is owed so a peer
  hears it, and `state.clock` is lifted to that wall so the next stamp outranks the rows. Each device restamps on its own, so
  two holding one row end with stamps apart and the same value; the next honest edit is stamped
  after both and wins on both, though an edit made on a device that restamped before another
  device's restamp is overtaken by that later stamp, the value then converging on the restamped
  one (`a_stamp_past_the_bound_is_restamped_to_the_wall_clock_in_every_table_keeping_its_device`,
  `two_devices_holding_a_playlist_stamped_near_the_end_of_time_restamp_apart_and_converge_on_the_next_honest_edit`).
  The migration test reads SQLite's clock before and after opening the ledger because on Windows
  SQLite and Rust read the wall clock at different resolutions.
- **A look diffs the catalog against what was last synced, so no catalog mutator knows about
  sync.** Playlists: a local playlist is `(id, created)` (undo re-inserts under one id and SQLite
  reuses discarded ids); a digest of name and entries (`merge::projection_digest`) moved means an
  edit, stamped and owed; a mapped playlist gone locally is a tombstone. Favourites: `here` notes
  what the catalog showed at the last look or apply, so a change there is the listener's. Listens:
  past a mark, this device's own alone. The resume state: a digest of rows, place and position to
  the ten seconds. **A playlist or query put back after its look keeps its key**: the tombstone a
  look writes keeps the local `(id, created)` it was mapped to (`gone_id`, `gone_created`), and a
  local one under that pair (undo re-inserts it), or for a playlist tombstoned before the column a
  playlist this device tombstoned of the same name holding the same held songs (`revivable`), takes
  the row back with a fresh stamp rather than minting, so its `keep_songs` stays and an edit of the
  old key elsewhere lands on it, not beside it
  (`a_playlist_deleted_and_put_back_after_its_look_keeps_its_key_and_its_songs_kept_here`).
- **An arrival's catalog write is noted before it is made.** `sync.sqlite` and the catalog are two
  databases, so a playlist (or a query the catalog keeps) arriving with no local counterpart is
  first stored mapped to nothing, at the note's stamp, then written. Cut off between the two (a
  crash, a failing `held_as`), the note arriving again is passed over as known, and the look takes
  up the playlist the write left: an unmapped local named as the catalog's free alias of the row's
  name (`merge::named_as_a_free_alias_of`: the name, or it and ` (N)`) whose every song pairs with
  the row's, mapped with that alias and stamped nothing (`orphaned_by_a_write`; for a query, the
  same body under such a name, `orphaned_by_a_query_write`, by the look and by `settle_queries`).
  A row the write never reached is written by the look (`unfinished_write_finished`)
  (`an_aliased_arrival_cut_off_between_the_catalog_and_the_ledger_is_taken_up_and_not_minted_again`).
- **An arrival first looks at what the ledger already holds.** `arrived` begins with a look limited
  to rows with a stored counterpart (`Looking::AtWhatIsHeld`: a mapped playlist or query edited or
  gone, a favourite changed), before the clock has seen any arriving stamp, so an edit made while
  the link was behind is stamped by its own time and competes with the older note instead of being
  overwritten by it. Nothing is minted or adopted by it: that stays the first full look, after
  catch-up (`a_playlist_edited_before_its_first_look_outranks_an_older_note_that_arrives`).
- **Songs a device lacks stay in the playlist it edits.** The ledger keeps every entry and whether
  it is held here; `merge::spliced` puts unheld entries back after the nearest earlier held one the
  edit kept (or where it stood, or at the head). A song arriving later is written in place by
  `settle`.
- **Held is what the catalog resolved, never a second comparison of names.** A catalog resolves a
  recording more loosely than `names_the_same_song_as` (a received song by what was asked for, an
  empty album, MBIDs never compared) and lists the song under its own file's names, so
  `Catalog::held_as` answers the recording it lists for the song it resolves one to. `paired`
  matches an entry to a listed song by name first, then through `held_as`: `held_in` (after a write
  or a settle) marks an entry held by it, a look's `as_synced` reads a listed song back as the entry
  it was written for before splicing, and adoption pairs the same way. So a playlist naming a song
  the catalog holds otherwise is written once, not rewritten by every settle, and an edit keeps the
  song once under the name it travels by
  (`a_song_a_playlist_names_and_the_catalog_holds_under_other_names_is_written_once_and_settled_no_more`,
  `an_edit_to_a_playlist_holding_a_song_under_other_names_keeps_it_once_under_the_name_it_travels_by`).
  **`settle` never writes over an edit the look has not read**: a playlist whose local copy no longer
  has the digest last seen (or is gone) is left to the next look, which splices the edit, and the
  settle after it writes the song in
  (`a_listeners_edit_made_before_a_song_lands_is_kept_by_the_settle_that_follows`).
- **A saved query travels as its text, evaluated by each device against its own catalog.** Its own
  `queries` table beside `playlists`, same key type, stamp, alias and tombstone rules, looked at
  the same way: a digest of the body (`merge::query_digest`) moved means an edit, stamped and owed; a
  mapped query gone locally is a tombstone. A query has no entries, so there is no `here` and nothing
  to splice or fetch. Two queries of one folded name meeting for the first time become one with the
  **synced body standing** (the local text is replaced, not stamped: the account's definition was
  there first). A list and a query of one name stay two, the catalog's free alias keeping them
  apart. Two queries of one name made apart fold as two playlists do (below), the survivor's body
  standing (`saved_queries_of_one_name_made_apart_after_both_devices_looked_become_one`). A body the receiving catalog cannot read (a reading code a later build added, or on a build before 0.20.0 a sort code past 10) is
  kept in the ledger and passed on, written nowhere (`Refused::Unwritable`), and tried again when a
  newer note arrives and at every `settle`; a sort code a later build added is written, read as
  relevance and stored as it came, so the written body's digest is the note's and nothing is sent
  back. **A query made here beside a held note this device could
  not write folds into that note** once it can be written: `settle_queries` writes an unwritten,
  unfolded row with no unmapped namesake over a mapped query of its folded name made here
  (`made_beside_an_unwritten`) and folds that one into it (`QueryFolded`), since the listener here
  never saw the note when making theirs
  (`a_saved_query_once_unwritable_here_folds_the_namesake_made_meanwhile_into_it`). **A catalog that keeps no queries**
  (`Catalog::keeps_queries`, false by default; the desktop and both phones keep them) never looks at
  queries and stores and forwards every note untouched, so a snapshot through it still carries them.
  **A note held but written nowhere is written by `settle`** (`settle_queries`: every query row with
  no local id and no tombstone, once the catalog keeps queries), adopting an unmapped local query of
  the same folded name with the synced body standing, as the first look would, so a phone that
  passed queries on before it kept them holds them after the upgrade without waiting for an edit
  (`a_device_that_begins_keeping_queries_takes_up_those_it_passed_on_and_adopts_its_own_namesake`).
- **Two playlists of one folded name meeting for the first time become one** (adopted, the local
  entries the other lacks appended). An arriving name another playlist holds lands as the catalog's
  free alias (`Mix (2)`); the alias is never sent back as a rename.
- **Two playlists of one folded name made apart become one, though both devices had looked.** A key
  is minted at a stamp (`PlaylistKey::minted_at`: `RSK1`, the stamp's nanoseconds big-endian, four
  random bytes; `minted_nanos` reads it back, a key of before reads as none). A note arriving under
  a key this ledger has never held, of the folded name of a live, mapped row made here
  (`minted_here`) whose key was minted after the note's (`minted_after`), proves both were made
  apart: this device had not seen the note when it minted, and the other could not have seen this
  row, since any stamp after seeing it is above its mint. Only the later maker can prove it, so it
  folds its own into the earlier (`fold_a_namesake_made_apart`): a `playlist_folds` row (the folded
  key, the kept one, the folded entries) is owed, the earlier takes over its local playlist with its
  songs appended (`merge::absorbed`, as adoption appends) and is restamped, and the folded key is
  tombstoned just past its own stamp (`fold_tombstoned`). A playlist made knowing a namesake was
  minted after it and is never folded: it stays the alias it is today
  (`a_playlist_made_beside_a_namesake_already_known_stays_apart_as_an_alias`). **Every device
  follows the folds it holds**, the folder's and those that arrived, the same way
  (`merge::Folds`: a class of keys joined by folds survives as its one member no fold folds, the
  lowest where several or none are): `fold_playlists`, after every arrival, folds each live
  non-survivor into its survivor once that is held (one local kept, the survivor's unless only the
  folded one holds the plain name; the other's songs appended; the folded key tombstoned; a
  survivor gone takes the folded one with it), and absorbs each arrived fold's entries once into the
  survivor; a note under a folded key held gone or not at all is absorbed into the survivor, never
  written (`folded_note_arrived`); an arriving survivor takes over a live folded namesake's local
  (`namesake_folded_into`). Absorbing once a device, from the fold's own entries, keeps a song a
  later device's newer survivor note lacked: the next device to learn the fold appends it again and
  restamps, so devices converge however the records cross
  (`playlists_of_one_name_made_apart_after_both_devices_looked_become_one_whichever_arrives_first`,
  `three_devices_each_making_one_name_apart_converge_on_one_playlist_whatever_the_order`). Folds
  lead `owed` and the snapshot, are owed again with everything, and are forgotten with the space.
  Queries fold alike through `query_folds` (`fold_queries`, `query_namesake_made_apart`), the
  survivor's body standing; a body the catalog cannot write folds nothing until it can.
- **A song's names key it by their words.** `Recording::named_key` is `named:` and the
  `title_words` of the artist, the title and the album, so `Rum N' Raisin` and `Rum N Raisin`, or
  `AB/CD` and `AB CD`, key one song
  (`a_recording_is_keyed_alike_whatever_punctuation_and_spacing_its_names_carry`), and
  `surely_names` and both catalogs' holdings match (the library's `named_alike`, the phones'
  `Index`) weigh the artist and album as words too. **No key travels**: every change carries the
  `Recording` itself and each device keys it as it arrives, so the fold needs no wire change.
  **A key stored under the earlier fold** (artist and album as `folded_letters`, punctuation and
  spacing kept) **is refolded once, in every database that keeps one**: `RecordingKey::refolded`
  reads a stored key's three parts and folds each to its words, which is the key the names make now
  since the words of folded letters are the words of the letters
  (`a_key_kept_under_the_earlier_fold_is_refolded_to_the_key_its_names_make_now`); a key of another
  shape (`mbid:`, a `named:` key not of three parts) is kept as it was
  (`a_key_that_names_no_song_by_its_names_is_left_as_it_was_kept`). Each database registers it as
  the SQL function `refolded_key` before its steps run, so the step is plain SQL over the stored
  text and needs no recording decoded. The ledger's step
  `RECORDINGS_ARE_KEYED_BY_THE_WORDS_OF_THEIR_NAMES` refolds `favourites`, `answers` (and their
  `named`), `deletions` (and their `named`) and `refusals`; where rows of one table now share a key
  (and kind and file, for an answer) the newest stamp stays, the latest `refused` for a refusal,
  and a favourite keeps `here` if any of them had it, so the newest word on the song stands as
  `WeighedFavourites` already weighed it and a look does not take the catalog's favourite for a new
  one (`keys_kept_under_the_earlier_fold_are_refolded_and_one_song_keeps_its_newest_word`). A word
  a peer then tells under the other spelling meets the refolded row and is weighed against it
  (`a_word_a_peer_tells_under_another_spelling_meets_the_row_kept_under_the_earlier_fold`). The
  library's and the phones' steps of the same name refold their `songs_received`, `songs_deleted`
  and their own key tables (`library.md`, `mobile.md`). **A device on an earlier build keeps the
  earlier fold**: it reads the same recordings and keys them its way, so the two spellings stay two
  songs there as they always were (a favourite or a deletion told under one spelling does not reach
  a copy held under the other, and such a deletion never takes it), while a device on this build
  takes them as one; nothing is refused or lost either way, and the older device joins the new fold
  when it updates and its step runs.
- **A tombstone never takes a favourite the ledger had not met**: the first word of a favourite on
  a device is its own.
- **A favourite is one song however each device names it.** Rows are keyed by `Recording::key()`
  (`mbid:` or `named:`), but a look matches the catalog's favourites to held rows by
  `names_the_same_song_as` (the exact key first, then the named key) and, for a held row here that no
  favourite names, by what `held_as` says the catalog lists it as: a copy with an MBID on one
  device and without on another is one favourite, a favourite on a song held under other names stays
  under the row it arrived as, and a held row is tombstoned only where no favourite here names its
  song (`a_favourite_on_a_copy_known_by_its_mbid_and_one_known_by_its_tags_stays_favoured`,
  `a_favourite_on_a_song_held_under_other_names_stays_one_favourite_under_the_name_it_travels_by`).
  **A song's favourite is the newest word across every row naming it** (`WeighedFavourites`): an
  arriving note older than another row of the same song saying the opposite is kept but not applied,
  and `settle` and `wanted` take only favoured rows no newer alike row unfavours, so an old `mbid:`
  tombstone never unfavours a song a newer `named:` row favours
  (`an_older_tombstone_under_one_key_never_unfavours_a_song_a_newer_favourite_under_another_keeps`).
  **A synced unfavourite clears every confirmed copy**: the catalog's `favour_recording(false)`
  clears each row the recording names by its MBID, by what was received for it or by
  a matching title, artist, album and length (`confirmed_copies`), hidden ones too, so the next look finds no favourite
  on a second copy to send back; a favourite is set on the one row the recording resolves to
  (`an_unfavourite_clears_the_favourite_on_every_copy_of_the_recording_and_a_look_keeps_it`).
- **Remote listens are credited where the song is held** (`Catalog::credit`), else kept and
  credited when it arrives; they are never sent on to a scrobbling service (the library's
  `listens.elsewhere`, Android's likewise). The ledger ages told listens past `LISTENS_KEPT_FOR` on every look, through the index on `at`
  (`listens_age_by_the_index_on_when_they_were_played_and_a_ledger_of_before_gains_it`), and a
  listen older than that arriving again (an old snapshot) is passed over, never credited twice.
  **A credit is idempotent by the listen's origin**: `RemoteListen` carries the sending device and the
  listen's id, and each catalog keeps them with the row it writes under a unique index
  (`origin_device`, `origin_id`), so `Catalog::credit` of a listen already credited changes nothing and
  answers true; the ledger's `credited` mark may therefore lag the catalog (a crash between the two) and
  `settle` only repeats a no-op (`a_listen_credited_before_the_ledger_could_say_so_is_credited_once`).
  **A waiting listen is asked after again only once the catalog could hold its song**: `settle`
  passes over the uncredited listens while `Catalog::revision` stands where it stood before the last
  whole pass (`listens_tried_at`, in memory as answers' and deletions' marks are; a song landed,
  scanned or imported writes a track row, which moves the desktop's revision, and a document or a
  received song moves a phone's), and a pass asks once for each recording the catalog answered
  absent. A credit refused, in a pass or as a listen arrives, leaves the mark unset, so the next
  look asks again though the catalog never moved
  (`listens_waiting_on_songs_absent_here_are_asked_after_again_only_once_the_catalog_moves`,
  `a_listen_a_failing_catalog_refused_is_credited_by_a_later_settle_though_the_catalog_never_moved`).
  The library's `credit` resolves the song through a read before it opens a write, so an absent
  song takes no write lock
  (`a_listen_of_a_song_not_here_is_answered_by_a_read_while_another_connection_holds_the_write`);
  the phone's resolves before it inserts alike.
  **A song deleted and found again keeps its listens as they were**: the library's `unheld_listens`
  holds each listen's id, `elsewhere` and origin, and `credit_the_unheld` writes it back under them,
  so `listens_after` owes none of them again (`library.md`).
- **What a lookup or study learnt travels as an answer, so a paired device need not ask or decode
  again.** `Change::Answer` (wire tag 7) is a recording, a stamp and a `resonate_core::Answer`: a
  kind byte, then `SharedLyrics` (text up to `LONGEST_SHARED_LYRICS`, 32 KiB, and whether timed;
  kind 0) or `SharedStudy` (kind 1: the `WholeFile` it measured, i.e. the scan's first-packets
  digest, frame count and rate, then `JUDGED_UNDER`, verdict and its basis, levels, loudness, range,
  DR, clipping and the 29 band levels; floats as `Figure` bits so a record reads back as itself) or
  `SharedRelease` (kind 2, boxed in `Answer`: what `land_release` lands, i.e. the release's ids,
  title, credit, date, country, label, numbers, kind, front-cover flag and links, its media and every
  track with its recording and track ids, length in milliseconds, codes and links; a link travels as
  its MusicBrainz type and URL, the service read off the URL again) or `SharedBandPeaks` (kind 3:
  the same `WholeFile` and `JUDGED_UNDER`, then the study's band peaks as the catalog keeps them,
  554 bytes of up to eight moments of the band tree and what came together, at most 1 024 read, the figures `eq.md`'s
  preamp fit bounds from; a length the reader's build does not keep is settled and written nowhere). **Peaks are an answer beside the study, not a field of it**:
  a `SharedStudy` is never extended (an earlier build reads it to its end and refuses a trailing
  byte), so a build without kind 3 skips the peaks and takes the study as ever
  (`the_peaks_of_a_study_read_back_and_a_build_knowing_only_lyrics_studies_and_releases_skips_them`),
  and the ledger keeps them as a row of their own, kind 3 and the file
  (`the_peaks_of_a_study_travel_as_an_answer_of_their_own_beside_it_and_are_not_sent_back`,
  `the_peaks_of_two_encodes_of_a_song_are_two_answers`). The catalog lists the peaks right after
  the study they belong to and lands them only on a copy of the same file already holding a study
  at this `JUDGED_UNDER`, never over peaks it holds; peaks measured alone later are listed again
  to every device paired before (*A part measured alone is told again*, below). **The tempo, key and energy travel
  the same way**, as `SharedFeel` (kind 4: the same `WholeFile`, the `FELT_UNDER` they were measured
  under, then an optional tempo `Figure` in beats a minute, an optional key, its code from 0 to 23
  as `MusicalKey::code` numbers it and its confidence, and an optional energy, the fraction a study
  keeps), so a build without kind 4 takes the study and skips its feel, carrying it unread
  (`the_feel_of_a_study_reads_back_beside_it_and_a_build_knowing_no_feel_takes_the_study_alone`),
  and the ledger keeps it as a row of its own, kind 4 and the file
  (`the_feel_of_a_study_travels_as_an_answer_of_its_own_beside_it_and_is_not_sent_back`). A feel
  measured and not heard travels too, every figure none, since it still spares a decode.
  `SharedFeel::of` and `SharedFeel::feel` are core's, so both catalogs read it alike: a feel under
  another `FELT_UNDER`, a key no wheel holds or a figure out of range is settled and written nowhere
  (`a_shared_feel_reads_back_as_the_feel_it_was_made_from_and_a_figure_out_of_range_reads_as_none`).
  It lands as the peaks do, on a copy of the same file holding a study at this `JUDGED_UNDER` and
  never over a feel measured under this `FELT_UNDER`, so a study landed with its feel is not felt
  again alone (`library.md`, `analysis.md`), and one from a build that sends none is felt alone as
  before. A feel measured alone later is listed again as peaks are. The fifth
  kind made `AnswerKind::id_of_row` count five kinds where it counted four; a mark kept under four
  may list again rows of its instant it had listed, but never skips one it had not reached
  (`a_mark_kept_while_four_kinds_shared_the_ids_still_lists_every_row_it_had_not_reached`), and
  what is read again is not owed, its encoding unchanged. A kind a later build adds skips
  the change, as an unknown tag does, and the change is kept unread to carry forward
  (`an_answer_of_a_kind_a_later_build_adds_is_skipped_and_the_rest_read`), so a build reading only
  lyrics and studies skips a release whole
  (`a_release_reads_back_and_a_build_knowing_only_lyrics_and_studies_skips_it`). **A release is kept
  small for the server**: it travels only with a track, at most `LINKS_SHARED_AT_MOST` (32) links on
  the release and on each track, `CODES_SHARED_AT_MOST` (8) codes a track and a
  `SharedRelease::weight` (its text plus 16 bytes an item) of at most `HEAVIEST_SHARED_RELEASE`
  (64 KiB); the reader refuses longer lists
  (`a_release_heavier_than_the_server_keeps_stays_home`). Covers and Lyricsfiles travel device to device, never
  through the server (*Peers*), and so do a study's print and recognition, which no record carries. **The ledger's `answers` row is keyed by the recording key,
  the kind and the file** (a study per encode; lyrics kind 0 and a release kind 2 with no file, so
  the words and the release of one song are two rows,
  `a_release_travels_beside_the_words_of_its_song_and_is_not_sent_back`), holds the encoded answer, `here`, stamp and `owed`. A look reads
  `Catalog::answers_after` with an `AnswersMark` (`ANSWERS_LOOKED_AT_ONCE`, 500, up to
  `ANSWER_PAGES_A_LOOK` pages) and stamps and owes only an answer whose encoding differs from the
  row's, so an answer landed from elsewhere and listed again here is never sent back. An `Answered`
  is an instant `at` and an `id` the catalog keeps for it, `AnswerKind::id_of_row` of the row and
  the kind, so lyrics, a study, its peaks and a release, each from a table of its own, never share
  one, and the catalog lists the answers after the mark in `(at, id)` order (`AnswersMark::lists`),
  each table bounding its rows of the mark's instant by `AnswersMark::rows_after`. The mark's `at`
  is `state.answers_mark` and its `after` is `state.answers_after`, none meaning that instant from
  its first answer. A whole page moves the mark past its last answer (`AnswersMark::past`), so a
  page boundary inside one instant skips none of it (the phones time their lyrics to the second);
  a shorter page moves it to the start of its last answer's instant
  (`AnswersMark::from_the_instant_of`), so an answer kept later in that instant is read next time.
  The mark is kept with each page, so a start goes on where the last run stopped
  (`answers_kept_in_one_instant_past_a_whole_page_are_each_told_across_a_reopen`), and a mark kept
  before `ANSWERS_OF_ONE_INSTANT_ARE_TOLD_APART` has no `after` and reads its instant whole, as it
  was read then
  (`a_mark_kept_before_answers_of_one_instant_were_told_apart_lists_that_instant_from_its_first_answer`).
  **A catalog lists what it keeps, travelling or not**: the look leaves out what `Answer::travels`
  refuses, so a page a catalog thinned never reads as its last. **An arrival is offered to the catalog whatever its stamp** (unless the row already holds it
  here): the catalog keeps the richer, so plainer words told later never undo timed ones, and the
  timed ones, re-listed by the catalog that took them, spread with a newer stamp; the row itself is
  last writer wins (`plainer_words_told_later_never_undo_timed_ones_and_the_timed_ones_spread`). An
  answer for a song not held is kept (`here = 0`, under its `named` key too) and offered again only
  once its song arrives: whenever the catalog's revision moved since the revision read as the
  last settle *began* (so a song committed while it read is looked at by the next settle,
  `a_song_arriving_just_after_the_last_page_was_read_takes_its_answer_on_the_next_settle`), `settle`
  asks `Catalog::songs_held_after` with a `HeldMark` (`HELD_LOOKED_AT_ONCE`, 500, a page). A
  `HeldSince` is a second `at` and an `id` the catalog keeps for the song (the phones' document id),
  and the catalog lists the songs after the mark in `(at, id)` order (`HeldMark::lists`): the mark's
  `at` is `state.held_mark` and its `after` is `state.held_after`, none meaning that second from its
  first song. A whole page moves the mark past its last song (`HeldMark::past`), so a page boundary
  inside one second skips none of it; a shorter page moves it to the start of its last song's second
  (`HeldMark::from_the_second_of`), so that second is read again next time. The mark is kept in the
  ledger after every page, so a start goes on where the last run stopped and offers nothing again
  (`songs_held_in_one_instant_past_a_whole_page_each_take_their_answer_across_a_restart`), and a
  mark kept before `HELD_SONGS_OF_ONE_SECOND_ARE_TOLD_APART` has no `after` and reads its second
  whole, as it was read then
  (`a_mark_kept_before_songs_of_one_second_were_told_apart_lists_that_second_from_its_first_song`).
  It offers only the unheld rows naming each song listed: by its key, its named key, that key with no
  album, the keys it was received under, or its `WholeFile` for a study or peaks
  (`an_answer_for_a_song_not_held_yet_lands_once_the_song_arrives`,
  `an_answer_for_a_song_not_held_is_offered_again_only_once_its_song_arrives`,
  `an_answer_for_a_song_not_held_is_not_offered_again_by_a_ledger_opened_anew`,
  `a_song_received_under_the_name_an_answer_was_told_by_takes_the_answer`). The phones list a
  document from its `added` second and its id, with its `songs_received` keys and its file
  (`songs_added_in_one_second_are_listed_past_a_page_by_their_document`); a catalog that
  answers `SongsHeldAfter::Untracked` (the default, and the desktop's, whose library keeps no such
  list) is offered every unheld row in pages of `UNHELD_OFFERED_AT_ONCE` (500) instead
  (`a_catalog_that_cannot_say_what_it_came_to_hold_is_offered_every_unheld_answer_in_pages`).
  `UNHELD_ANSWERS_WAIT_FOR_THEIR_SONGS` named the rows a ledger held before it
  (`a_ledger_of_before_unheld_answers_waited_names_them_and_finds_one_by_a_song_held_without_its_mbid`).
  A catalog that `takes_answers` false (the default) neither looks nor takes, and passes
  every note on in its snapshot (`a_catalog_that_takes_no_answers_passes_them_on_untouched`).
- **Each device tells the layout it files songs by, so a phone landing a song looks where a paired
  device would have filed a copy.** `Catalog::organise_layout` (none by default, which tells
  nothing and keeps what was told) is the desktop's `organise-layout`, default included (`FiledAs`,
  set from the settings when the service starts and on every settled read of the file by the
  watcher, which never rearranges the service for it; a new layout moves `revision`, so a look
  follows at once), told as `Layout::told` and read by `Layout::read_told` (`library.md`), so a
  device of before optional parts keeps its brackets as letters, and on a phone the layout its last landing or *Organise* plan was handed
  (`mobile.md`). A look stamps and owes a `layouts` row for this device only where the text
  differs from the row's, so an unchanged layout is never told again; an arrival is last writer
  wins per device and a device's own note is passed over, as a handoff's. `Ledger::layouts` leaves
  a forgotten device out and forgetting one deletes its row; `Sync::layouts` is every other
  device's, newest first, which `resonate-mobile`'s landing renders folders from
  (`an_organise_layout_travels_as_its_devices_newest_word_and_is_not_sent_back`,
  `a_device_names_no_layout_until_its_catalog_tells_one_and_forgetting_the_device_forgets_its_layout`,
  `the_layout_organise_files_by_is_told_by_a_look_and_a_new_one_moves_the_revision`,
  `a_ledger_of_before_layouts_travelled_keeps_its_handoffs_and_knows_no_layout`). The desktop
  tells its layout and reads no other device's.
- **A song deleted from every device is a tombstone, last writer wins per recording key.**
  The listener's *Delete from every device* is the catalog's own delete, which also queues the
  recording of each file it removed; a look reads the queue (`Catalog::deleted_everywhere`), stamps
  a `deletions` row (`key` the recording's key, `named` its named key, the encoded recording,
  `deleted`, the stamp, `heard` the wall time this device learnt of it, `owed`, `settled`) for each and
  empties it (`deletions_told`). **A deletion is stamped when it was made, not when sync next runs**:
  the queue keeps the wall time of the delete (`DeletedEverywhere::at`, nanoseconds, the `deleted`
  column both catalogs write as they queue), and `Clock::made_at` stamps the row at that time, never
  past the wall at the look and lifted just past the newest word on the recording this ledger had
  heard by then (a row whose `heard` is not after it), so a deletion queued while sync was off (the
  Manage storage pages offer *Delete from every device* whether or not sync is on) reaches only the
  devices whose `state.joined` is before it and still outranks what this device knew as the listener
  deleted; a word heard since is ordered against it by its stamp alone, as any other device's word.
  The row's `heard` is that time too, so a copy added again by hand between the delete and the look
  answers it. Nothing new travels: the wire's stamp is the one it always was, so an older peer weighs
  it as it weighs any stamp, and a queue an older build left is read with the time it always kept
  (`a_deletion_made_while_sync_was_off_reaches_only_the_devices_paired_when_it_was_made`,
  `a_song_added_again_by_hand_after_a_deletion_made_while_sync_was_off_answers_it`,
  `a_deletion_made_while_sync_was_off_outranks_an_answer_heard_before_it_though_stamped_ahead`).
  Rows live as long as the space, like a device's tombstone, and every
  snapshot carries them. **What a song's deletion stands at is the newest row naming it**
  (`deleted_everywhere`, over every row `names_the_same_song_as` the recording, as a favourite's newest
  word): a standing deletion is never lacked, so neither `wanted`, the `everything` follow nor a
  follow's fetch (`fetch_one`, beside `deleted_here`) brings it back from a device that kept it, and
  *Sync now* (which clears only the catalog's own marks) does not either. **An arrival is settled
  once** (`settle_deletions`, after every arrival and in `settle`): a deletion takes the copies here
  only where the catalog `takes_deletions` (*Let my other devices delete songs here*, on by default,
  below), its stamp is past `state.joined` (the wall time this ledger entered the space: a device
  paired later keeps what it held, since the listener's *every device* was the devices paired then)
  and no newer row answers it; `Catalog::take_deletion(recording, before)` then removes only the
  copies that arrived in the catalog before the earlier of the stamp and `heard`, through the
  catalog's own delete, so a song added again later is never deleted by an older tombstone, a file
  the trash refuses keeps its row, and the deletion is not tried again. **A removal someone else
  makes keeps the deletion standing until it is made**: a catalog whose copies wait for a front end
  to remove them (the phones', `mobile.md`) says so through `Catalog::deletion_waits`, and the row
  stays unsettled, weighed again at every settle (so it outlives a restart) until no copy waits, then
  settles once. Whatever no longer stands withdraws the copies still waiting
  (`Catalog::withdraw_deletion`): a deletion answered since, *Let my other devices delete songs here*
  switched off, an answer settling, a song added again by hand (the look, before its answer is
  written) or asked back (`asked_back`). The desktop's catalog removes at once and keeps both
  defaults
  (`a_deletion_waiting_for_the_platform_stands_over_a_reopen_and_settles_once_the_file_is_gone`,
  `a_removal_waiting_for_the_platform_is_withdrawn_by_a_newer_answer_from_anywhere`). **The stamp orders the
  deletion against other words; it never dates a copy here**: a stamp is another device's clock and
  may run up to the accepted day ahead of this one, so a copy is weighed against `heard` (this
  device's wall as the row arrived) where that is earlier, and a copy added between the stamp and
  `heard` (one this device could not have known was deleted) stays
  (`a_song_added_by_hand_after_a_deletion_stamped_ahead_arrived_stays_and_answers_it_everywhere`). **A deletion takes only a copy the tombstone surely names**
  (`Recording::surely_names`, in core, the one rule both catalogs ask of each copy the permissive
  holdings match found): where the tombstone and the copy both carry a recording MBID they must be
  the same, so a namesake under another MBID always stays; otherwise the words of the title, artist
  and album must all agree (an empty album agreeing only with an empty one), lengths known on both
  sides within 2 s, and the tombstone must tell the song apart by a non-empty album or a length the
  copy confirms, so one naming no MBID, no album and no length deletes nothing. The wire carries
  the recording's MBID, title, artist, album and length and nothing more, so these are all a
  deletion can be weighed by. Favourites, listens, playlists, `holds`, the follow and
  `added_by_hand_since` keep the permissive match: none of them removes a file
  (`a_deletion_surely_names_only_the_recording_its_id_or_its_album_and_length_tell`,
  `a_deletion_another_device_told_takes_its_recording_and_leaves_another_album_take_or_recording_id`,
  `a_deletion_naming_no_album_length_or_recording_id_takes_nothing`,
  `a_deletion_another_device_told_waits_only_for_its_recording_and_never_a_namesake`). A catalog refusing as `Unavailable` leaves the row for the next
  settle. Switched off, or with nothing held, the row alone is the mark. An answering row (`deleted`
  false) forgives the catalog's own mark (`forgive_deletion`), so the song may be followed again.
  **A song added again answers its deletion**: a look, whenever the catalog's revision moved, asks
  `added_by_hand_since(recording, heard)` of every standing row, and a copy the listener
  added here since (not one a sync landed, so a follow racing the tombstone keeps its copy here
  without undoing the deletion elsewhere, and not one added before this ledger heard the deletion)
  restamps the row as answered and owes it; an asked fetch that lands (`Command::Fetch`) answers it
  too (`Ledger::asked_back`). Only this ledger's own catalog writes the queue: no peer request, zone
  command (`RemoteCommand`'s `Remove` takes a row out of a queue) or party or shared-playlist record
  deletes a song, and a `Change` is sealed under the pairing key a party guest never holds
  (`a_song_deleted_from_every_device_leaves_the_other_and_is_not_followed_back`,
  `a_song_deleted_only_here_tells_no_other_device`,
  `a_device_refusing_deletions_from_others_keeps_the_song_and_no_device_follows_it_back`,
  `a_song_added_again_after_its_deletion_is_never_deleted_again_and_comes_back`,
  `a_device_paired_after_a_deletion_keeps_the_songs_it_held_and_tells_none_back`,
  `a_deletion_the_trash_refuses_keeps_the_song_and_is_not_tried_again`,
  `a_song_asked_for_after_its_deletion_answers_the_deletion_for_every_device`,
  `a_song_deleted_from_every_device_is_not_followed_back_from_one_that_kept_it_even_after_sync_now`,
  `a_ledger_of_before_deletions_travelled_keeps_its_layouts_and_knows_no_deletion`).
- **A bookmark travels.** It is keyed by a `BookmarkKey` of its own (sixteen random bytes,
  `BookmarkKey::minted`), never by its place: two places kept a moment apart are two bookmarks, and
  only the name changes under a key, since nothing moves a bookmark. A look reads
  `Catalog::bookmarks`, each a `LocalBookmark`: the catalog's `LocalBookmarkId` (its row's `id` and
  `made`, since a row id may be used again), the song it is kept in, and a `BookmarkBody` (the song
  as the catalog names it, the length of that copy, the place from its start, the name). A bookmark
  no key holds is minted one, stamped and owed; a mapped one whose name moved is restamped and owed,
  last writer wins; a mapped one the catalog no longer lists is a tombstone only where its song still
  stands (`Catalog::song_stands`), for there the listener forgot it, and otherwise is let go of its
  place and kept, owing nothing, for its song left this device and took the bookmark with it. **It
  shows only on a copy as long as the one it was kept in**: an arrival is last writer wins per key (a
  tombstone forgets the local bookmark, a newer name renames it), and one this ledger holds no place
  for is noted first, then offered to `Catalog::take_bookmark`, which keeps it on a copy naming the
  recording whose length agrees with the body's within `BOOKMARK_LENGTHS_AGREE_WITHIN` (core's
  `bookmark_lengths_agree`), or answers none. Then it waits in the ledger, shown nowhere, and
  `settle` offers it again whenever the catalog's revision has moved since it last tried
  (`bookmarks_tried_at`, in memory as the other marks are), so it appears once a copy as long
  arrives. Before writing one, the ledger takes back a local bookmark no key holds at the same
  millisecond of a copy of the same song (one a write left behind before the ledger could note it)
  rather than keep the place twice or mint it anew. **The tolerance is one second**: an encoder's
  priming and padding move a copy's length by tens of milliseconds, so every encode of one master
  agrees well within it, while another master, a radio edit, a copy with a longer lead-in or a
  hidden track differs by more, and there a place counted from the start could land anywhere; a
  second is also about as near as a listener places a bookmark by ear. Every snapshot carries the
  bookmarks, tombstones and those shown nowhere included, and a catalog that keeps none (the default
  `bookmarks` and `take_bookmark`) stores and forwards them untouched
  (`a_bookmark_set_renamed_and_forgotten_on_one_device_follows_on_another_holding_a_copy_as_long`,
  `a_bookmark_waits_unseen_beside_a_copy_of_another_length_and_shows_once_one_as_long_arrives`,
  `a_bookmark_whose_song_leaves_a_device_is_kept_for_it_and_not_forgotten_on_the_others`,
  `a_device_joining_from_a_snapshot_takes_the_bookmarks_and_one_forgotten_stays_forgotten`,
  `two_names_given_one_bookmark_apart_settle_on_the_later_on_both_devices`,
  `a_ledger_of_before_bookmarks_travelled_keeps_its_deletions_and_owes_the_bookmarks_it_comes_to_hold`).
- **A snapshot is the merged state and every change this build could not read**
  (`Ledger::snapshot_bundles`), cut into bundles of at most `BUNDLE_BYTES`. The `unread` table keeps
  each `Unread` a record brought, by the SHA-256 of its encoding and whether it was refused, and the
  snapshot writes them back byte for byte after the merged state: the later ones share bundles,
  since every build skips them, and each refused one is a bundle of its own, since a build that
  refuses a change refuses its whole bundle. The server cannot tell what a snapshot leaves out, so
  only the compacting device can keep a kind a newer device wrote, or a change its build refuses,
  from a device joining from the snapshot alone
  (`an_answer_an_older_reader_cannot_read_reaches_a_device_joining_from_its_compaction`,
  `a_change_that_does_not_read_travels_alone_and_its_siblings_survive_the_compaction`,
  `a_change_no_device_here_reads_and_the_siblings_of_one_that_does_not_read_outlive_a_compaction`).
  The first `settle` after a ledger opens reads every kept change again, applies those the build
  now reads and forgets them, so an upgraded device takes what it once skipped
  (`a_change_kept_unread_is_taken_once_the_build_reads_it_and_kept_no_longer`,
  `a_ledger_laid_before_unread_changes_were_kept_carries_what_it_held_and_keeps_them`). A neighbour
  is told only what was read: a `Changes` carries `Change`s, and a released build refuses a whole
  `Changes` holding one it refuses. A device compacts
  the server's log past `COMPACT_PAST_RECORDS` (512) or `COMPACT_PAST_BYTES` (4 MiB) since the last
  snapshot, and a `Compacted` from any device resets every device's count to the records it has
  read past that `through`: the cursor less `through`, since the server's seqs run without a gap,
  with the bytes since kept in the same share
  (`a_compaction_through_less_than_was_read_still_counts_the_records_read_past_it`). Its sealed parts are cut
  into frames (`Pieces`) of at most half a frame (`SNAPSHOT_FRAME_SHARE`) and `BLOBS_A_FRAME_AT_MOST`
  parts each. **A snapshot of one frame is one `Compact`**, as every server takes it
  (`a_snapshot_within_a_frame_is_one_compaction_as_an_older_server_takes_it`). **A larger one is
  staged** (`InParts`): the device asks `Stage` and waits; on the server's `Staging` it sends a
  `Staged` for every frame but the last and a `CompactStaged` naming `through` with the last, which
  the server swaps in as one compaction (`server.md`), answered `Compacted` as a `Compact` is
  (`a_snapshot_of_several_frames_is_staged_once_the_server_takes_it_and_named_through_its_last`).
  **`Stage` is written as a `Compact` through 0 with no parts**, which a server before staging
  refuses `Stale` (no `through` of 0 is past a snapshot), so an older server is never sent a tag it
  cannot read and never ends the session over one
  (`asking_to_stage_a_compaction_is_written_as_the_compaction_through_nothing_an_older_server_refuses_as_stale`).
  **A `Stale` answering `Stage` is a server that takes no parts**: the link remembers it, and the
  service keeps the count the state was found at (`Oversized`), building no snapshot again until the
  records since the last one double, or fall below that count because a compaction reset them
  (`a_server_refusing_to_stage_as_stale_takes_no_parts_and_the_state_waits_until_the_records_double`,
  `a_state_too_large_to_compact_is_sealed_again_only_once_the_records_since_double_or_a_compaction_resets_them`);
  on such a link sealing stops at the first part past one frame. The count is held in memory and the
  refusal on the link, so a start or a new link seals once more. A `Stale` answering a
  `CompactStaged` or a `Compact` is a compaction another device's overtook, as before. **A full
  space backs a compaction off and keeps the session**: no compaction is asked while an `Append`
  waits on its `Appended`, and no `Append` is sent while a compaction waits on its answer
  (`answer_awaited`), so a `SpaceFull` heard while one is asked is that compaction's, of one frame or
  staged; the service keeps the records since as `Oversized`, as for a server that takes no parts,
  and stays `Connected`, so the window and the phones show nothing of it
  (`a_compaction_refused_for_a_full_space_backs_off_and_keeps_the_session`). A `SpaceFull` answering
  an `Append` still ends the session as `Standing::Refused`. **A snapshot
  of several frames reaches a device as several `Snapshot` frames**: every one but the last names the
  `through` the device was already sent, so applying it moves no cursor, and only the last names the
  snapshot's own, so a device cut off part way reads the whole snapshot again and a device of any
  build reads it as it reads one frame (`a_state_past_a_frames_share_is_compacted_in_parts_and_a_third_device_catches_up_from_it`).
  A shared playlist's compaction is staged through the same `InParts` and `Pieces`
  (`shared-playlists.md`). An append carries at most `BLOBS_PER_APPEND` (32) bundles.
- **Owed is cleared by the server's `Appended`, or by a look where there is no server.** With no
  server (`Server::Nowhere`), what a look told its neighbours is marked sent, since a device met
  later is told the whole snapshot; `state.serverless` remembers it, and the first start with a
  server again owes everything (`Ledger::through_a_server`), so the server is given the whole state.
  **A space swept and made anew is told by its incarnation**: the server stamps every space it
  makes with a random `Incarnation` (`server.md`), and `Ledger::welcomed` weighs each `Welcome`
  against `state.incarnation`. Another incarnation than the one kept, or a head below this device's
  cursor, resets the cursor and owes everything (`Welcomed::MadeAnew`, the same reset as
  `space_made_anew`), keeping the incarnation told, and the link fails `Error::SpaceMadeAnew` and is
  made again, so the device reads the new space from its start and sends its own changes again
  even where another device has already written past its old cursor
  (`a_device_back_in_a_space_made_anew_and_written_past_its_cursor_reads_it_whole_and_sends_its_own_again`,
  `a_space_of_another_incarnation_is_made_anew_though_its_head_is_past_the_cursor`). An incarnation
  told where none is kept (a ledger of before, a first link) is learnt and trusted; a `Welcome`
  telling none (a server before incarnations) leaves the kept one and is judged by its head alone
  (`a_server_that_tells_no_incarnation_is_judged_by_its_head_alone_and_the_one_kept_stays`);
  entering another space forgets it. **Both sides of the wire keep working across builds**: an
  older build's reader refuses a trailing byte, so the server writes the incarnation only into the
  `Welcome` answering a `Hello` at `INCARNATION_VERSION`, and a `Hello` at `PROTOCOL_VERSION` is
  answered as the first build reads it
  (`a_hello_of_the_first_version_is_welcomed_as_its_build_reads_and_only_the_incarnations_version_is_told_one`,
  `a_welcome_without_its_incarnation_is_written_as_the_first_build_wrote_it_and_one_with_it_only_extends_it`).
  A server before incarnations refuses that version as `Refusal::Version`; the device says its
  `Hello` again at `PROTOCOL_VERSION` on a new connection and remembers the server for the rest of
  the run (`server_before_incarnations`), so only its first link pays the refusal
  (`a_server_before_incarnations_refusing_their_version_is_said_the_first_one_from_then_on`). The
  seeds `welcome`, `welcome-incarnated`, `hello-incarnated` and `viewing-incarnated` freeze both
  shapes. A shared playlist's `Share`, and a view link's `View`, are said at `INCARNATION_VERSION`
  too, falling back the same way, and the list keeps the incarnation beside its cursor
  (`shared-playlists.md`).
- **Entering another space forgets the last one** (`enter_space`), so everything local is owed again;
  *regenerate* is just a new pairing code: each front end mints or clears the key and starts again.
- **A device is forgotten by a tombstone, last writer wins like any note.** `Ledger::forget_device`
  (`Sync::forget`, refused for this device and for one already gone) sets `devices.gone`,
  restamps the row, owes it and drops the device's handoff; it travels as `Change::Forgotten` (wire
  tag 5, which a build without it skips), and a snapshot carries every tombstone, so neither an old
  note nor another device's snapshot brings the device back. `devices()` and `handoffs()` leave the
  forgotten out. **A forgotten device that still syncs speaks up**: hearing its own tombstone it
  restamps and owes its own note, which outranks the tombstone, so only a device that is truly gone
  stays off the list
  (`a_forgotten_device_leaves_every_list_and_its_old_note_does_not_bring_it_back`,
  `a_device_forgotten_while_it_still_syncs_speaks_up_and_is_listed_again`). The front ends offer it
  only for a device that is not online.

## The seam

**Playlists shared with other people stand apart from this ledger** (`shared-playlists.md`): a flagged
list is not offered to it, a mapped one that becomes shared is `released` rather than tombstoned, and
`Change::Share` (wire tag 10) tells the listener's own devices the list's code under the pairing key.

`Catalog` is what a platform implements: playlists read and written (no undo step), saved queries
read and written (`queries`, `write_query`; removal is `remove_playlist`, one id space), favourites,
listens after a mark, a remote listen credited, the resume state, whether and how a song is held
(`held_as`: the recording the catalog lists for the song it resolves one to; default none, so the
ledger pairs by name alone), opening one to send and landing one received, deletions told and taken (`deleted_everywhere`,
`deletions_told`, `takes_deletions`, `take_deletion`, `added_by_hand_since`; by default none told
and none taken, so such a catalog only records a deletion, *The ledger*), bookmarks listed, kept,
renamed and forgotten (`bookmarks`, `take_bookmark`, `rename_bookmark`, `forget_bookmark`,
`song_stands`; by default none, *A bookmark travels*: the desktop's are the library's
`Library::synced_bookmarks`, `take_synced_bookmark`, `rename_synced_bookmark`,
`forget_synced_bookmark` and `track_stands`, `library.md`'s *Bookmarks*, held end to end by the
binary's `a_bookmark_kept_on_one_desktop_is_kept_named_and_forgotten_on_another_holding_the_song`;
the phones' are `resonate-mobile`'s `sync/bookmarks.rs`, `mobile.md`), and a `revision` that
moves with any of these.
Failures are a `Refused` the implementation logs (errors.md: no boxed error). **Answers**
(`takes_answers`, `answers_after`, `take_answer`) are the library's `answers.rs`
(`Library::answers_to_share`, `take_shared_answer`): kept lyrics with text, studies at this
build's `JUDGED_UNDER` with whole band levels of a whole-file row with a packets digest, their
peaks, their feel where it was measured under this `FELT_UNDER`, and releases, in `(at, id)` order, each read off an index in that order
(`lyrics_kept_by_taken`, partial on a kept text, `track_studies_by_learnt` on `(studied_under,
coalesce(measured_alone, studied))` and `albums_by_answered`, partial on a release that may travel), the row a tie is broken
by being the one each index ends on (`lyrics_kept`'s rowid, `track_studies.track_id`, `albums.id`),
so a look that follows every revision reads only what was kept since its mark
(`a_sync_look_reads_the_answers_kept_since_its_mark_off_an_index_in_their_order`,
`answers_kept_in_one_instant_are_listed_past_a_page_by_their_row_and_kind`);
**a part measured alone is told again**: a study, its peaks and its feel are all listed at
`coalesce(measured_alone, studied)` (`LEARNT_AT`, the same on a phone), `measured_alone` being
stamped now where the bands or the feel are kept alone (`write_band_figures` and `write_feel`, a
phone's `keep_bands` and `keep_feel`) and left NULL by a whole study, which writes the row afresh, so
a device whose mark is past the study is told what was measured alone once, and `studied` still says
when the whole study ran (`Studied::at`, the order `prints_wanted` asks in, the tests that hold a band
or feel measured alone to leave the study as it was). Landing a feel or peaks from another device
stamps nothing, and what is listed again unchanged is not owed, since the ledger's look passes over
an answer whose encoding it already holds (`keep_answer_learnt_here`), so nothing goes back.
**One stamp for the three answers, not one each**: a feel measured alone reads the study and its
peaks again too, which costs a read and no send, while a stamp per answer would want an index each and
would still have to list the study again when its band levels are what was measured alone (a study
kept before band levels, or a phone's whose file changed, is listed only once they are whole), and
bumping `studied` instead would make it lie about when the study ran
(`a_feel_or_peaks_measured_alone_after_the_study_was_told_are_listed_once_past_the_mark`,
`a_feel_measured_alone_and_landed_on_a_device_told_the_study_before_reads_back_as_it_arrived`, the
phones' `a_feel_felt_alone_after_its_study_was_told_is_told_once_and_not_sent_back` and
`peaks_measured_alone_after_their_study_was_told_are_told_once`); a study kept before the stamp was
carried forward at its `studied` (`a_study_kept_before_what_is_measured_alone_was_stamped_is_read_in_the_order_it_was_studied`); **covers** (`covers_wanted`, `cover`, `take_cover`; default none) are the library's
`Library::covers_wanted` (the release ids of albums holding no picture, newest album first),
`cover_to_share` (the picture of an album of that release id, a closest pressing's only where the
picture is not the file's own) and `take_shared_cover` (sniffed as an image, else refused, and landed
through `land_archive_cover` on every album of that id holding no picture, so a file's picture
later replaces it as it would the archive's;
`a_cover_one_catalog_holds_for_a_release_lands_on_another_holding_it_without_one`);
**Lyricsfiles** (`lyricsfiles_wanted`, `lyricsfile`, `take_lyricsfile`; default none) are the
library's `Library::lyricsfiles_wanted(skip, most)` (the recordings of rows keeping words with no
Lyricsfile, hidden copies left out, the most lately kept first, `skip` rows past the first),
`lyricsfile_to_share` (the kept Lyricsfile or TTML of the copy holding the recording strictly, with
its words) and `take_shared_lyricsfile` (a document and words that do not `travel` are refused; it lands
only where the recording is held strictly, as a `lyrics_kept` row through `sung::keep` with the
document, and never over a Lyricsfile already kept, so lines or plain words are bettered and a
Lyricsfile is not undone; the document is kept as told, an unreadable one falling back to its lines
where it is read;
`a_lyricsfile_one_catalog_keeps_lands_on_another_holding_the_song_with_plainer_words_and_never_over_richer`);
**a print and its recognition are asked of a device, not told**
(`prints_wanted(skip, most)`, `print(file)`, `take_print(file, print)`; default none) are the library's
`Library::prints_wanted` (the `WholeFile`s of whole-file rows with a study at this `JUDGED_UNDER` whose
`print` or `recognised` is NULL, one entry for the copies of a file, the most lately studied first,
`skip` files past the first), `print_to_share` (a copy of that file with a study at this
`JUDGED_UNDER` and a print, one that was recognised first: the print, and the recognition as
`Unheard` where `recognised` is set with no `heard_as`, as `Heard` with its recording, score, title and
billed artist otherwise, and none where `recognised` is NULL, so a print alone is told as a print) and `take_shared_print` (**it lands only on a copy that is the same file with a study at this
`JUDGED_UNDER`**: the print on each such copy whose `print` is NULL, never over one, and the recognition
on each whose `recognised` is NULL; **the agreement is weighed again against the receiving row's own name**:
`enrich::agreement` over the heard match, whose credit is the billed artist as one `Credit`
(`HeardAs::as_a_match`) and the row as `track_as_heard` reads it, so a shared recognition that agreed
with the sender's name can `Disagrees` with a copy named otherwise, and a shared `Unheard` writes
`Unheard`, then `write_recognition` stamps `recognised` now; a print with no recognition leaves the
recognition owed, so `to_study` asks AcoustID for it where something can recognise; a copy with no study
at this `JUDGED_UNDER`, or the file of another encode, takes nothing, and the study itself still lands
only through `Change::Answer`)
(`a_print_and_its_recognition_land_on_a_copy_that_is_the_same_file_and_are_weighed_against_its_own_name`,
`a_recognition_that_heard_nothing_travels_as_nothing_and_a_print_alone_leaves_the_recognition_owed`);
**words land only where the recording is held strictly** (resolved as above, then the held
row's MBID is the recording's, or both lengths are known and within 2 s), as a `lyrics_kept` row
through `sung::keep` with no Lyricsfile, and never where the row keeps words as rich already; **a
study lands only on a copy that is the same file**: every whole-file row whose `tracks.packets`,
`duration` and `sample_rate` are the study's `WholeFile`, holding no study at this `JUDGED_UNDER`
(never over one: it would drop a recognition), so the pass's `to_study` steps past it; a verdict or
lossy guess this build cannot name, another `JUDGED_UNDER` or another band layout is settled and
written nowhere (its peaks land after it, on a copy already studied and holding none: `library.md`, `eq.md`)
(`a_study_and_kept_words_land_on_a_catalog_holding_the_same_file_and_read_back_as_they_went`,
`a_study_of_another_encode_or_words_for_another_take_are_never_written`). **A release travels once
an album, its ledger row keyed by the album's first paired track** (lowest disc and position), and only where the
album's own landing was a release matched exactly: `albums.mbid` and `release_title` set,
`pressing_fit` NULL (a closest pressing is a guess for this album, never another's answer), its
credit kept in `release_credits` (an album landed before that table is made due again by the
library's eighth step, so the next lookup lands its credit and it is shared) and a release row paired with a track; `at` is `albums.answered`. **It lands only
through the rules `land_release` lands with**: the album is that of the copy holding the recording
strictly (as words do), else every album holding a track whose recording id one of the release's
tracks names, else every album holding strictly any of the release's tracks named as the release
names it (its title, its artist or the keyed recording's, the keyed recording's album, its length),
so a catalog naming the keyed track otherwise, or lacking it, still finds the album
(`a_release_shared_by_a_track_held_under_another_name_lands_through_any_other_track_it_holds`); an
album found only that way that the release does not land on is not settled, and is offered again as
the catalog moves; an album the listener refused the release for, one whose files or own answer name
another release (`albums.mbid`; the same id, never answered, lands as `Pressing::AsHeld`) or
another release group is passed over; otherwise the release is weighed as a strict search answer
(`enrich::takes_strictly`: the credit agrees with the owner or the performers, the track count is
the declared one) and lands as an exact pressing, then `rematch_release_tracks` pairs the rows
(titles and numbers of the files are never rewritten; ids and codes only fill) and each credited
artist the catalog holds by its folded name, unidentified, takes the credit's MBID. The album is
then answered and its tracks paired, so the pass asks neither again
(`a_release_landed_on_one_catalog_lands_on_another_holding_the_album_and_is_not_asked_again`,
`a_release_the_album_held_there_does_not_strictly_match_is_never_written`). **The phones take and
send kept lyrics, studies, their peaks and their feel under the same rules, never a release, and ask and answer a print and
its recognition as the desktop does** (`resonate-mobile`'s `sync/answers.rs`, `mobile.md`'s *Answers
from other devices*): the shared halves are `resonate-library`'s `KeptPrint::shared` (the kept
columns read as a `SharedPrint`) and `weighed_again` (a shared recognition as a `HeardAs` and the
agreement it bears with a row's own name), which `print_to_share` and `take_shared_print` use too. The binary's
`Catalogued` sits over `Library` (`resonate-library`'s `synced.rs`: `synced_playlists` reads lists
only and `synced_queries` the saved queries, a query written over a list or the reverse made anew
rather than overwritten; a recording resolves by MBID, else folded artist, title words and album with lengths within
2 s; a remote playlist write moves `modified` past any undo step's `left_at` and drops those steps,
`undo::overtaken`). **A song from another device lands where a provider's delivery does: in the open
vault, else the music folder.** With a vault open (`SongFiled::Vaulted`, `synced::vaulted`, even
where a music folder is set): `Vault::keep_delivered`, then `Library::note_received` writes the
`vault_objects` row (`taken_from` = `devices:<recording key>`) and a rootless `tracks` row named by
the recording (title, artist, MBID, `track_total`) with what the file declared (genre, lyrics,
ReplayGain, numbers), as a provider's delivery lands (`providers.md`). **Its album is grouped as a
scan would group the declared tags** (`store::album_received_in`, over the `grouping_keys` the scan
uses): an `ALBUMARTIST` the file declares (unless a compilation) owns the album and keys it, else
the recording's artist; year, barcode, catalogue number, label and `TRACKTOTAL` fill the album as
a scan fills one, a differing owner disowns it
(`songs_from_another_device_group_by_the_album_artist_and_year_their_files_declare`). **A vaulted
sender says what its vault dropped**: `Library::song_tags` reads the row as the stand-in does
(`vaulted::declared_by`: the catalog's album artist, date and numbers, the `kept_tags` totals and
compilation flag), `Catalog::tags` hands it over the wire, and the receiver's `HeldTags::fill`
lays it under what the delivered file declares itself (a declared tag wins), so a third device
groups the song as the first did
(`songs_passed_on_by_a_vaulted_device_keep_the_album_artist_year_and_totals_the_vault_dropped`).
An unvaulted sender says nothing, its file carrying the tags. **Audio the vault holds already is
the song, whatever it is called**: where `keep_delivered` answers an object a row already names
(the rootless row at its path, or a rooted row an import vaulted under the same `vault_key`,
`synced::vaulted_already`), nothing is inserted, the asked keys go into `songs_received` against
that row's path and the landing is `Vaulted`, so a sender that retagged it, a catalog that renamed
or hid the row, or a second sender naming it otherwise is never refused and fetched again
(`a_song_whose_audio_the_vault_already_holds_under_another_recording_is_held_under_both`,
`a_song_whose_audio_a_vault_import_keeps_is_held_though_its_file_is_gone_and_never_vaulted_beside_it`);
every vault landing notes `songs_received` as a filing does. With no vault, a song is
filed in the music folder under `organise-layout` like a delivery (`filed::landed_beside`) and that
file alone read into the catalog (`scan::read_the_landed`, `library.md`), so a batch of songs costs
a probe each and never a walk of the root a song. Before reading a newly placed file, the receiver writes the recording's title,
artist, album and MBID and the supplied album artist, date and numbers into its tags, with
existing file tags winning. A mobile download may have its identity only in the phone's catalog;
copying its audio alone otherwise leaves a filename in place of the title and no artist to enrich.
The read, like an incremental scan, reprobes received rows missing an artist or a received MBID and fills absent
identity from `songs_received` before storing the probe. Receipts retain the sender's original title, artist and album beside the matching keys, so recovery preserves capitalization;
declared file tags still win. The appended `RECEIVED_SONGS_KEEP_THEIR_SPELLING` migration adds
nullable columns, with older receipts falling back to their folded matching words until received again.
This recovery changes the catalog only and keeps working on later scans of the untagged bytes.
**A song filed is held by what was asked for, never landed twice**: the catalog's
`songs_received` keeps each recording key a song was filed for (`key` and `named_key`) against its
path, and `synced::resolved` asks it after the MBID and before the tag match, so a sender whose
catalog names the song otherwise than its file does is not fetched again on every follow
(`Library::held_as` answers the file's names for it, so the ledger holds it in its playlists and
favourites, `a_song_from_another_device_named_otherwise_is_written_into_its_playlist_and_favoured_as_its_file_names_it`,
the binary's `a_song_from_another_device_named_otherwise_stays_in_its_playlist_and_favourites_and_settles_once`); a file
of the same bytes already standing at the name (or a numbered one) is the song
(`filed::Landed::Standing`), not a ` (2)` beside it; **a file placed anew that is the audio of a
whole-file row held already is that song**: `filed::landed_beside` probes it as the scan does
(`probe_scanned`'s packets digest, frames and rate, a `WholeFile`), and where `same_file_held`
finds a row of that file whose file stands, the placed copy is taken away again and the asked keys
noted against the row's path, so a sender that renamed a song after sending it is never given a
second copy (`a_song_its_sender_renamed_after_sending_it_is_known_by_its_audio_and_never_filed_again`);
the read after filing waits out another pass
(`landed_read_once_free`: `SCANS_TRIED_AT_MOST` tries `SCAN_TRIED_AGAIN_AFTER` apart, the root
walked instead only where the read alone cannot stand in for a walk) rather than leave
the song uncatalogued to be fetched again, and a song it never caught is held while its file stands
at the noted path
(`a_song_from_another_device_is_held_by_what_was_asked_and_never_filed_twice`,
`a_song_filed_but_not_yet_catalogued_is_held_while_its_file_stands`). **A `songs_received` row goes
with its file**: placing a song anew at a path first drops every row noted there, the library's
tenth migration step drops a path's rows when its last `tracks` row goes
(`songs_received_go_with_their_file`), and `organise::files_moved` drops them at a destination before
rekeying, so a recording never reads as held by another file that later lands where its file was
(`a_received_song_whose_file_is_forgotten_names_no_other_file_landing_where_it_was`). The phones do the same in their own catalog (`songs_received`, `android.md`), and every resolution there (`DocumentCatalog::resolved_in`: playlists written, favours, credits, kept words, `held_as`) asks it as `holds` does. Copies such a
fetch left are folded by `resonate dedupe` (`library.md`). With neither it is refused (`SongFiled::Nowhere`), and one that does not probe (or the
vault refuses) is deleted and answered `false` (`SongFiled::Refused`), so a damaged file is never
filed to be fetched again. **A vaulted song is offered onward**: `Library::held_songs` lists the
rootless vaulted rows beside the rooted unvaulted ones, and `Library::open_song` opens either;
`Vault::offer` gives the object's bytes (`Offered`, `Read + Seek`) with their size and extension, a
`.wav.zst` object as the WAVE it decodes to (`Unpacking`, extension `wav`), so the receiver's vault
keys the same PCM
(`a_vaulted_song_is_passed_on_to_a_third_device_as_the_bytes_it_decodes_to`). A vaulted object that
will not open is left out of the holdings.

## The service

- **One thread, one current-thread tokio runtime, two UDP sockets** (`service.rs`): the quinn
  endpoint, client to the server and server to peers at once, and the beacon socket (`Nearby`).
  Where Bonjour is on, `mdns-sd` runs a daemon thread of its own beside them.
  `Syncing` is the one state for the whole run; the server is a `Link` in it that comes and goes,
  so looks, peers and beacons carry on while the server is away. Connecting runs as a task handing
  back a `Link`. The server connection keeps alive every 25 s, so presence and the NAT mapping hold
  for a few dozen bytes; nothing is polled: the server pushes what other devices append.
- **Unreachable is quiet**: backoff from 5 s doubling to 30 minutes with jitter (`Backoff`), logged
  at debug; a refusal waits the longest. **A link resets it only once it moved on** (`moved_on`):
  caught up with the server, or its cursor past where its `Hello` read from, so a drop after a long
  outage retries in 5 s while a link that connects and fails the same way again keeps doubling.
  **A record this device's catalog refuses is not a connection failure** (`Parting`, an
  `Error::Catalog` while handling a frame is `Parting::CatalogRefused`): it is logged as a warning,
  the standing is `Connecting` rather than `Unreachable`, and the link is dropped and made again after
  the backoff. A record's seq is `passed` only after it applies, so the cursor stops before the
  refused one, the next link reads it again, and the records after it follow once the catalog takes
  it; a caught-up link counts as moved on for this only where its cursor moved
  (`a_record_the_catalog_refuses_backs_the_link_off_and_applies_with_the_records_after_it_once_written`,
  `a_link_whose_catalog_refused_before_the_cursor_moved_waits_longer_each_time_and_progress_waits_the_first_again`).
  `Shown` (standing, devices, transfers, owed) is a snapshot the window and the phones read without
  asking the thread; `owed` is read again after every `Appended`.
- **A record the server would refuse is never sent to it.** A handoff is cut to fit before it is
  owed (*The desktop continues a handoff*); any other bundle sealed past `LARGEST_RECORD`
  (256 KiB, the server's default `--record-bytes`) is marked sent with a warning and reaches devices
  on the network in the snapshot; a `TooLarge` refusal from a server with a lower limit marks the
  largest bundle of that append sent and pushes again, so one large playlist never holds up the rest.
- **An append whose `Appended` was lost is sent again as the same bytes.** The server may commit an
  append and lose the connection before its `Appended` arrives; the bundles stay owed and the next
  link pushes them again. `Syncing::unanswered` keeps the sealed blob of each bundle of the append in
  flight by the SHA-256 of its plain encoding, across a lost link, and `push` reuses a blob whose
  bundle encodes the same (a fresh nonce would make it another record), so a server that knows its
  records by digest (`server.md`) keeps it once. `Appended` or a `TooLarge` clears them. An older
  server stores the second copy, as it always did, and receivers apply it as a no-op.
- **A look runs `LOOK_AFTER` (300 ms) after the catalog's revision moves, watched every
  `WATCH_EVERY` (500 ms) unless `Catalog::notifies_moves` is true (in which case `CatalogNotifier`
  wakes the loop on writes and `next_due` arms `Unsent::next_expiry` and `LOOK_ANYWAY_EVERY`), and
  every five minutes regardless**, and at once whenever one falls due (a
  neighbour's whole snapshot, a link caught up, *force*): the loop sleeps until the next look or
  follow falls due (`next_due`) and checks after every event; it settles held entries first, then tells neighbours and pushes what is
  owed, one `Append` in flight. Idle non-neighbour peer connections with no active watch, follow,
  transfer or stream frames for `IDLE_PEER_FOR` (120 s) are closed (`sweep_idle_peers`). Catch-up comes before the first look, so a device joining adopts
  before it mints: caught up with the server (this link, or an earlier one while none stands) or
  with a whole snapshot from a neighbour. A device that has met nobody does not look; there is
  nobody to tell. `Shown.settled` asks the same, and nothing in flight to the server.
- **The server never holds the loop.** Its connection is bounded: resolving, connecting, opening the
  stream and the `Welcome` each get `SERVER_ANSWERS_WITHIN` (15 s, else `ServerSilent`), and every
  frame to it goes through a writer task fed by a channel (`Link::say`), so a server that stops
  reading stalls nothing: neighbours, beacons and looks carry on, and a failed write comes back as
  `Event::Dropped` and unlinks.
- **Every address the server's name resolves to is a route, and a silent one is not waited out.**
  The name is resolved once, on a thread of its own (`looked_up`, every name in the crate but STUN's,
  whose own thread is below; `crates/resonate-sync/clippy.toml` refuses tokio's `lookup_host`, whose
  blocking thread the runtime waits for as it is dropped, so a Stop held a phone's next engine shut
  for the ten seconds a dead resolver takes: `a_name_that_never_resolves_holds_no_runtime_open`),
  and each address kept once (`each_once`): IPv4 first for QUIC
  (`dialled_server`), the resolver's order for a web socket (`connect`). `first_answering` starts the
  first route, the next beside it after `NEXT_ROUTE_AFTER` (1 s) or at once when one fails, and the
  first to finish its handshake wins (QUIC's; TCP, TLS and the upgrade over a web socket) while the
  others are dropped, all within the one `SERVER_ANSWERS_WITHIN`. TLS checks the host as written in
  the setting, never the route's address
  (`quic_goes_on_to_the_next_route_when_the_first_never_answers_and_still_checks_the_name`,
  `a_secure_web_socket_reaches_a_second_route_and_still_checks_the_name_it_was_given`,
  `a_plain_web_socket_goes_on_to_the_next_route_when_the_first_never_answers`). Shared playlists
  and parties dial the server the same way.
- **An Android phone keeps syncing with the app closed**: a job wakes the engine every 15 minutes
  and once more when the app is left mid-transfer, until the service is quiet (`android.md`'s
  *Sync goes on with the app closed*). It never forces, so a background wake forgives no deletion.
- **Force** (`Sync::force`, *Sync now* on the desktop pane and the iPhone's sync page, `sync_force`
  on the boundary) resets the backoff, drops and redials the server, clears the throttles on
  dialling and on following a device, dials every device heard, tells each neighbour the whole
  snapshot again and looks at once.
- **A song deleted by hand is not held.** `Catalog::holds` is false for a row whose file is gone
  (the desktop stats the path; the phones open the document, and only a `NotFound` is gone: a
  document refused or out of reach, or a row hidden because its folder was withdrawn, is held,
  `android.md`), so the next follow or force fetches it again. **The desktop weighs every row the recording resolves to, hidden ones too**
  (`Library::holds_recording`, `synced::every_row_holding`: the MBID, `songs_received`, the tag
  match, without the listings' `hidden = 0`), and a row is held where its file stands, its vault
  object stands (or the vault is not open to look), or it sits on a remembered volume that is away
  (`volumes::absent`), so a hidden favourite, a vaulted song whose original was deleted and a song
  on an unplugged drive are never fetched into the music folder again
  (`a_hidden_song_is_still_held_so_another_device_never_sends_it_again`,
  `a_song_on_a_volume_that_is_away_is_still_held`, the binary's
  `a_hidden_song_is_held_so_no_follow_fetches_it_again_and_one_deleted_by_hand_is_not`). `Ledger::wanted` therefore asks `holds` of every entry of a followed playlist and every
  favoured song, never trusting `here`, which only says the catalog listed the song at the last look
  (`a_song_deleted_by_hand_is_wanted_again_while_its_playlist_and_favourite_stay`).
- **A song deleted from the app stays off that device.** The app's own delete (the desktop's
  `Library::delete_tracks`, the phones' `forget_deleted_songs`, which both phones call) records a
  per-device mark in the catalog, `songs_deleted` (recording key and when, never synced; only
  *Delete from every device* tells other devices, as a ledger tombstone, *The ledger* above): the keys (`Recording::key` and `named_key`) of the row deleted
  and every key `songs_received` noted against its file, the spellings a sender's ledger names it by
  (`synced::keys_deleted_with`, `deleting.rs`'s `deletion_noted`), **written before the first file goes** on the desktop (`deleted::note_before_removing`, its own transaction ahead of the trashing; `a_song_is_marked_deleted_before_its_file_goes_so_a_follow_meanwhile_does_not_fetch_it_back`), since a row whose file is gone reads as not held and a follow inside a large deletion would otherwise fetch the songs back, and in the delete's own transaction before the row and its `songs_received` go on the phones. **A file the trash kept is not marked**: once every file has been tried `deleted::settle` takes back the keys only kept files noted (a key a removed file or another removal under way shares stays, as does one marked before the run), so a refused deletion is never held against the song (`a_song_the_trash_refused_is_not_marked_deleted_and_one_trashed_beside_it_is`). **While the removal is under way the mark cannot be forgiven**: a follow's `lacked` sees the song deleted and still held (its rows go after its file) and asks `forgive_deletion`, which, as *Sync now*'s `forgive_deletions`, passes over every key `removal_marks` holds (`library.md`'s *Deleting*), so the song is not fetched back once its file has gone (`a_follow_while_the_file_moves_keeps_its_mark_so_the_song_is_not_fetched_back`). **A fetch weighs the mark again once claimed** (`fetch_one`: `deleted_here` beside `held_already`, for a follow, never for an asked `Command::Fetch`), so a follow that listed a song before it was marked does not land it (`a_song_deleted_from_the_app_after_a_follow_listed_it_is_not_fetched_back`). **Folding a numbered or identical copy
  into its twin marks nothing** (`deleted::Why::Folded`, `fold_into`: the song is still held), nor
  does a phone folding two rows that open one file (`fold_rows_naming_one_file`, whose file stays
  where it is; `android.md`'s *Documents and catalog*), nor
  does a phone's row whose document opens again by the time it is forgotten, which is a landing a
  pass made at the freed name before the delete reached the catalog (`android.md`), and
  neither does a file found gone, which is the lost file the entry above fetches again. A
  recording the sender names with a spelling no key of the deleted row or `songs_received` covers
  can still be fetched again, as it was before the mark. The seam is `Catalog::deleted_here`,
  `forgive_deletion` and `forgive_deletions` (defaults: never marked, nothing to forgive); the one rule is
  `ledger::lacked`, which `Ledger::wanted` and the `everything` follow both use: a marked song is
  never lacked, and a marked song that is held (restored from the trash and scanned, landed again by an
  asked fetch) has its mark forgiven, so a later loss is fetched again. **Force clears every mark**
  (`forced` calls `forgive_deletions` beside `forget_refusals`), so *Sync now* is the way to ask a
  deleted song back, and an explicit fetch (`Command::Fetch`) ignores the mark
  (`a_song_deleted_from_the_app_stays_off_the_device_and_one_lost_behind_its_back_is_wanted`,
  `a_song_deleted_from_the_app_and_held_again_is_forgiven_and_wanted_when_lost_once_more`,
  `a_song_deleted_from_the_app_is_not_followed_and_sync_now_clears_the_mark`).
- **`Shown.transfers` keeps at most `TRANSFERS_SHOWN_AT_MOST` (200)**, the oldest landed or
  failed dropped first. A row is one song from one device however either side keys it
  (`Transfer::names`, `names_the_same_song_as`). **A follow lists every song it will fetch as `Waiting` at once**
  (`Shown::queued`, a finished or failed row of the same song becoming `Waiting` again, as an asked
  fetch's rows do), not as
  each one is reached, so `Shown::waiting` is how many are queued and `Shown::downloading` how many
  move; the apps say both (`SyncStatus::downloading`, `waiting`). A connection that closes turns the
  rest to `Failed`, as before. **An asked fetch leaves `Waiting` once its device goes unreached**:
  a dial or punch that fails turns its rows `Failed` at once (`unreached`), and one waiting with no
  answer for `UNREACHED_AFTER` (`SERVER_ANSWERS_WITHIN`, `DIAL_WITHIN` and `RELAY_DIAL_WITHIN`, a
  punch's whole round, counted again from each punch or dial, `Unsent::tried`) is dropped and its
  rows turned `Failed` as well
  (`an_asked_fetch_lapses_once_its_device_goes_unreached_and_its_rows_stop_waiting`); a follow's
  fetches and the follow itself wait for the device to come back.
- **An asked fetch answers each song it was asked for, and its wait is bounded.** `Sync::ask_to_fetch`
  is `fetch` with a reply: the work carries `FetchAnswers` and the service tells one `FetchOutcome`
  per song, whatever the transfer list shows (`Arrived`, `AlreadyHeld` once `held_already` is true,
  `Claimed` when another transfer holds the song, which `Running::passed_over` still replays later
  without a reply, `Unreachable` when the device is never reached (`unreached_work`), the connection
  closes or transfers are off, `Failed`). `AskedToFetch::outcomes` returns every asked song in order and
  gives up on a silent batch: `UNREACHED_AFTER` plus `A_SONG_TAKES_AT_MOST` (20 minutes) for the
  first outcome, `A_SONG_TAKES_AT_MOST` for each next one, the songs left `Unanswered`, as are
  those whose work was dropped with the service. A follow's fetches carry no reply. The CLI's
  `sync --fetch` asks in batches of `FETCHED_AT_A_TIME` and says the count that arrived, then one line
  a kind of outcome that did not (`unarrived_lines`), never reading the transfer list
  (`an_asked_fetch_answers_each_song_as_it_arrived_or_was_held_already`,
  `an_asked_song_another_fetch_holds_is_answered_as_claimed_and_the_rest_as_they_arrive`,
  `an_asked_fetch_from_a_device_that_went_away_is_answered_as_unreachable`,
  `a_fetch_batch_stops_waiting_once_an_outcome_is_overdue_and_answers_the_rest_as_unanswered`).
- **Server**: `Settings::server` is a `Server`: `Hosted` (`HOSTED_SERVER`, `wss://resonate.tecnio.dev/`, a web socket through Cloudflare Tunnel,
  **the default on every front end**; the one host `resonate_core::RESONATE_HOST` names serves the hifi gateway too, `server.md`),
  `At` another (`sync-server`; blank is the hosted one; `ws://`/`wss://` for a web
  socket), or `Nowhere`, the listener's
  *This network only* (`sync-nearby-only` on; off by default): nothing is dialled, the standing is `Standing::Nearby` from the start, and
  devices meet only as *Nearby* says. `sync-server-certificate` adds a PEM to the system and built-in
  roots (a private CA, the tests' self-signed server); `check_trusted_certificate` is the same reading that refuses a file holding no certificate, which the phones run before they keep one (`mobile.md`'s *Reaching a private server*).

## The desktop continues a handoff

- **A handoff names the song and the place in it** (`Handoff::{rows, at, position}`: the queue, the
  row playing and the time into it). The desktop (`continuing`) resolves the rows from `at` on and,
  where the row playing is held here, turns `position` into frames at that file's rate
  (`Frames::from_duration`); a row not held here, or no rate for it, continues from the start of
  the first song that is. The window (`Syncing::continue_from` answers `Continuing { cuts, at }`)
  and `resonate sync --handoff` (`Handed`, `Opening::place`) load the songs, autoplaying, and then
  send `Command::Seek(at)`, which the engine keeps as the place to open at; a seek that fails
  is logged and the song plays from its start. The phones do the same through `Command::Resume`
  (`resonate-mobile`'s `continue_from`, its rows from `handed_resumption`), resolving each row as the
  visible catalog does, by name or by the recording key a received file was noted under
  (`held_strictly`), so a received file with other tags resumes under its original identity
  (`a_received_file_with_other_tags_resumes_a_handoff_under_its_original_identity_at_the_handed_position`).
- **A handoff is chosen by its device's id, never its name.** The window's offers (`HandedOff`) carry the id and `Syncing::continue_from` takes it (`handoff_of`), so two devices sharing a name each continue their own queue. A device named on the command line (`chosen`: `--handoff`, `--forget`, `--fetch`'s `--from`, `--control`) is found by its id, else by its name, and a name that two devices carry is refused as `Error::AmbiguousDevice`, which lists their ids. `--from` is accepted only beside `--fetch`.
- **A handoff's `at` is the first row the catalog can name at or after the playhead**, and `position` rides only when that row is the one playing (`Catalogued::resumption`); with every later row unnamed `at` is past the end and the receiver plays nothing (`a_song_heard_that_the_catalog_cannot_name_hands_off_the_next_one_named_from_its_start`).
- **A handoff is cut from the play order, in a window holding the row heard.** Both devices
  hand off the rows as they play (the desktop's load order mapped through `Resumption::in_play_order`,
  the phones' queue as saved), at most `HANDED_OFF_AT_MOST` (500) of them, chosen by
  `Resumed::window_around` so the playhead is inside however far down the queue it is
  (`a_shuffled_queue_is_handed_off_in_the_order_it_plays_at_the_song_heard`,
  `a_queue_longer_than_a_handoff_hands_off_the_songs_around_the_playhead`).
- **A handoff fits one record, keeping the song heard and the place in it.** The look that stamps
  a handoff measures it as a bundle of its own (`fits_one_record`): under `BUNDLE_BYTES` plain it
  fits, else `sealed_length` (deflated as `sealed` deflates, plus nonce and tag, no key needed)
  is weighed against `LARGEST_RECORD`. One past it is cut by `Resumed::fitted`, which always
  keeps the row at `at` and its `position` and searches for the most rows around it that fit,
  one more following than preceding where the queue allows and the rows one side lacks taken from
  the other, so a queue of long titles and credits is still appended rather than dropped as sent
  (`a_handoff_too_large_keeps_the_most_rows_that_fit_around_the_playhead_the_extra_one_following`,
  `a_queue_too_large_for_one_record_is_cut_around_the_playhead_and_continued_elsewhere_at_its_place`,
  `a_queue_too_large_for_one_record_continues_on_a_phone_across_the_server_at_the_song_and_place_heard`).
  The digest that decides whether a look stamps again is taken before the cut, so an unchanged
  queue is never weighed twice.
- **A cleared queue withdraws its handoff.** Where the catalog answers no resumption (the
  desktop's saved queue empty or forgotten, the phone's shown zone empty) and this device's own
  handoff still names rows (`hands_off_a_queue`), the look stamps an empty handoff
  (`Resumed::default`) and owes it. Its stamp outranks the old note on every ledger, so the old
  note arriving afterwards is passed over as any older note is, and `Sync::handoffs` leaves an
  empty handoff out, as every earlier build already did: the withdrawal is no new shape on the
  wire or in the `handoffs` table. A device that never handed a queue off tells nothing, and one
  filled again is handed off again
  (`a_handed_queue_keeps_its_place_and_order_until_cleared_and_an_older_note_never_brings_it_back`,
  `a_device_that_never_handed_a_queue_off_tells_no_withdrawal`,
  `a_queue_cleared_and_filled_again_with_the_same_songs_is_handed_off_again`,
  `a_queue_cleared_on_the_desktop_withdraws_its_handoff_and_an_older_note_never_brings_it_back`).

## One device drives another's zones

A handoff moves the song once; driving leaves it where it plays. `remote.rs` holds the vocabulary
and both halves ride the peer path only (`peer.rs`, one request per stream, directly, punched or
through the relay as QUIC), so the server never carries a command or a mirror and reads neither.

- **Two requests on the peer wire.** `ToPeer::Control` (tag 8: the `ZoneId`, then a
  `RemoteCommand`: a kind byte, `Play` 0, `Pause` 1, `Toggle` 2, `Next` 3, `Previous` 4, `Seek` 5
  with milliseconds, `Volume` 6 with a `Permille`, `Move` 7 with two rows, `Remove` 8 and `Jump` 9
  with one; rows count from 0 in the order the queue plays, as `PlayerState::queue_position` and the
  engine's commands count them), answered one `FromPeer::Controlled`
  (tag 13, a `Controlling` byte: `Done`, `Untrusted`, `Uncontrollable`, `NoSuchZone`, `NoSuchRow`,
  `Failed`; a byte a later build adds reads as `Unanswered`), and `ToPeer::Watch` (tag 9), answered
  by `FromPeer::Zones` frames (tag 14: at most `ZONES_MIRRORED_AT_MOST`, 16, `RemoteZone`s, each
  the zone, its name, playback, the row playing, the position and length, volume, the queue's
  length and a window of at most `ROWS_MIRRORED_AT_MOST`, 500, rows from `first_row` chosen by
  `Resumed::window_around`, each a title, artist and length; the writer cuts and the reader refuses
  more) until the asker stops reading, or one `Controlled` refusal. A command kind a later build
  adds fails the decode, so the stream drops, and a build without either request drops the stream
  too: both read as `Unanswered` (`a_command_or_answer_of_a_kind_a_later_build_adds_is_refused_or_read_as_unanswered`).
- **An edit by row names the queue it was aimed at** (`audio.md`'s *An edit by position names its
  queue*, across devices). `ToPeer::Watch` asked with `Revisions::Carried` is tag 12 and answered by
  `FromPeer::Zones` as tag 19, each zone followed by a flag and its `Queued::revision`
  (`RemoteZone::queue_revision`); with `Revisions::Unsaid` it is the old tag 9 answered by the old
  tag 14, byte for byte. A `Move`, `Remove` or `Jump` (`RemoteCommand::names_a_row`) leaves
  `Sync::control` with the revision of the mirror the service holds of that zone, as
  `ToPeer::Control` tag 13 (tag 8's fields, then the revision); any other command, or a zone mirrored
  without one, is the old tag 8. The driven side hands tag 13 to
  `Controlled::control_if_the_queue_is_still`: `Driven` asks the engine
  `request_if_the_queue_is_still` and waits `AN_EDIT_BY_ROW_ANSWERED_WITHIN` (2 s; a command still
  pending behind an opening has passed the check and counts as taken), and a queue edited there since
  is `Uncontrolled::QueueMoved`, told on the wire as `NoSuchRow` (*That song is no longer in its
  queue*) so no phone needs a new answer
  (`an_edit_by_row_aimed_at_a_queue_since_edited_here_is_refused_and_moves_nothing`,
  `an_edit_by_row_names_the_queue_it_was_aimed_at_and_is_refused_once_that_queue_moved`).
  **Older builds keep working both ways**: an older driven device fails to decode tag 12 and drops
  the stream, so a watch that hears nothing asks again with tag 9 on the same connection, its
  mirror carries no revision and every command goes as tag 8, unguarded as before
  (`a_device_too_old_to_carry_queue_revisions_is_watched_as_it_always_was`); an older controller
  asks tag 9 and sends tag 8, which `control` applies as it always did. **The revision is the one the
  front end drew**: `Sync::ask_to_control` takes it (`drawn`, `RemoteZone::queue_revision` of the mirror
  the row came from) and `Sync::control` is the same with the service's latest mirror, for a caller that
  drew nothing; the window's rows pass `RemoteZoneShown::queue_revision` through `Syncing::press`, the
  phones `RemoteZoneState::queue_revision` through `sync_control`, and `resonate sync --control` the
  mirror it printed, so a mirror landing between a draw and a press cannot let a stale *Remove* through
  (`an_edit_by_row_names_the_queue_it_was_aimed_at_and_is_refused_once_that_queue_moved`).
- **The mirror is pushed, not polled.** The watched device looks at its zones every
  `MIRROR_LOOKED_AT_EVERY` (250 ms) and sends a frame only where they moved otherwise than by
  playing on (`told_alike`: a position more than a second off where it would have played to, or
  anything else changed) or `MIRROR_TOLD_AGAIN_AFTER` (5 s) passed, a paused or idle device included,
  which looks at its zones every second rather than every 250 ms
  (`a_paused_device_is_told_again_so_its_mirror_never_expires_while_the_link_stands`). The watcher stamps each frame
  `heard_at` and plays the position on itself (`Mirror::position_of`, held at the song's length),
  so a second's readout needs no frame; a watch hearing nothing for `MIRROR_GOES_STALE_AFTER`
  (thrice `MIRROR_TOLD_AGAIN_AFTER`, 15 s) ends (`a_playing_zone_is_told_again_only_where_it_moved_other_than_by_playing_on`).
  **A mirror goes quiet apart from its lease**: the lease (`Sync::watch`, below) is the viewer still
  wanting to look, freshness is when the mirror was last heard. A mirror unheard for
  `MIRROR_EXPIRES_AFTER` (twice `MIRROR_TOLD_AGAIN_AFTER`, 10 s, so one frame lost is forgiven) is
  `Watched::Expired { mirror, expired_at }`: `Sync::watched` reads the held one `as_of` now, and a
  watch that ends while still leased (the device left, its stream ended or went stale) turns its
  mirror expired at once (`gone_quiet`, `Running::mirror_gone_quiet`). The last mirror is kept to be
  shown, its positions read at `expired_at`, so the place stops where it stood; the next renewal asks
  again and a fresh frame makes it `Mirrored` again
  (`a_mirror_unheard_for_twice_its_telling_interval_expires_and_a_fresh_one_is_live_again`,
  `a_watch_ended_early_expires_its_mirror_where_it_stood_and_its_place_stops_there`,
  `a_mirror_expires_once_its_device_goes_quiet_and_a_fresh_one_is_live_again`). Every front end
  takes no command from an expired mirror. **The
  watcher reads through a `FrameReader`**, which keeps the bytes of a frame it has begun across its
  `MIRROR_POLLED_EVERY` (1 s) checks, so a frame split across the deadline is whole when it ends
  (`a_mirror_frame_split_across_the_polling_deadline_reaches_the_mirror_intact`); a plain
  `read_frame` under `timeout` loses the bytes it consumed and reads the rest as a length.
- **The seam is `Controlled`** (`zones`, `control`, `control_if_the_queue_is_still`;
  `Uncontrolled::{NoSuchZone, NoSuchRow, QueueMoved, Failed}`), handed to a running `Sync` by `control_with(controlled, trust)`; `trust` changes it
  live and `uncontrolled` takes it away. A device given none answers `Uncontrollable`, so a
  `resonate sync` run answers so while it is the one holding `sync.lock`.
- **Which commands a paired device is trusted with is one `RemoteTrust` (core) per device**:
  `Everything` (the default), `Transport` (all but `Move` and `Remove`,
  `RemoteCommand::trusted_by`) or `Nothing` (no command and no mirror: a watch is answered
  `Untrusted` and ends). Every connection is already mutual TLS against the space's key, so trust
  is about this listener's other devices, not strangers; the controlled device decides, so a build
  on the other side cannot widen it.
- **The driving side** asks through the service like a fetch (`Work::Control`, `Work::Watch` through
  `Syncing::want`: the standing connection, else a punch or a dial, the same transfers gate).
  `Sync::control(device, zone, command)` waits at most `DIAL_WITHIN` plus
  `CONTROL_ANSWERED_WITHIN` (10 s) and answers `Controlling`. **A command is sent only while its
  answer can still be heard**: `Sync::ask_to_control` stamps it (`Awaited`, the asker keeping
  `Awaiting`, whose `answer` waits to the same instant), and work waiting for its device (`Unsent`)
  drops a command once `DIAL_WITHIN` has passed since it was asked or its asker stopped waiting
  (the `AskedToControl` dropped), checked as it is asked, every `WATCH_EVERY` (`expire_unsent`)
  and again as the connection comes (`send_unsent`), so a device back later is never told it
  (`a_command_lapses_once_its_asker_stops_waiting_or_it_could_no_longer_be_answered_in_time`,
  `a_device_back_after_its_asker_stopped_waiting_is_never_told_that_command`); a waiting watch
  is dropped the same way once no front end renews it (`Running::still_watched`). `Sync::watch(device)` starts or keeps
  one watch (`Running::watching`), renewed by each call and ended `WATCH_LAPSES_AFTER` (30 s)
  after the last; `Sync::watched(device)` is a `Watched` (`Waiting`, `Mirrored(Mirror)`,
  `Expired`, `Refused(Controlling)`) and `unwatch` drops it
  (`a_device_drives_the_zones_another_plays_and_sees_them_change_as_far_as_it_is_trusted`).
- **The reading is one crate over the engine and the wire.** `resonate-sync` may not see the engine,
  so `resonate-driven` (core, engine, `resonate-sync`; reached by the binary behind `sync` and by
  `resonate-mobile` alone) holds `Driven`, which implements `Controlled` over a `Zones` (every zone,
  by `ZoneId`, each command through `Zones::send`) or, for headless `resonate play`, one `Player` as
  zone 1. Where a row's name comes from is the `RowNames` seam: `ByTheirTags` is the engine's tag
  catalog (`Player::media`, never a probe on the sync thread), else `unnamed`, the file's stem or the
  location's URI. `Syncing::drive` hands the desktop's to every service the settings start. A row past
  the queue is `NoSuchRow` before anything is sent, a seek with nothing playing is `NoSuchRow`, and the
  engine's refusal is `Failed`. The setting is `sync-control` (`everything`, `transport`, `nothing`;
  part of the `Arrangement`, so a change restarts the service with it). **Held over a real engine**:
  `crates/resonate-driven/tests/engine.rs` plays silent WAVE files through a `Player` over a fake
  `Backend` whose stream is pulled, and presses every command against what the mirror then says
  (`a_real_engine_is_mirrored_and_takes_every_command_a_device_may_send`), a jump under shuffle
  (`rows_are_counted_in_the_order_they_play_under_shuffle_and_a_jump_lands_on_the_row_named`), two
  zones and the seam (`each_zone_is_driven_alone_named_as_the_seam_names_its_rows_and_gone_with_its_zones`)
  and, over the peer wire between two `Sync`s told of each other on loopback, trust
  (`a_device_drives_a_real_engine_across_the_wire_as_far_as_it_is_trusted`).
- **`resonate sync --control <DEVICE>`** prints what that device plays (each zone, or the one
  `--zone <N|NAME>` names: state, song and place, volume, the mirrored rows with the playing one
  marked); with one of `--press play|pause|toggle|next|previous`, `--seek TIME` (the `lasting`
  reader, seconds when bare), `--set-volume PERCENT`, `--jump ROW`, `--remove ROW` or
  `--move ROW --to ROW` (rows from 1) it drives the zone and prints it as the next mirror says.
  A refusal is `Error::NotControlled` with the `Controlling`, no mirror within 15 s
  `NothingMirrored`, an unknown zone `NoSuchRemoteZone`; like every `resonate sync` it needs the
  catalog's `sync.lock`, so it runs where no window syncs.
- **The window drives from the Device sync pane** (`views/settings/sync.rs`): an online device's row
  carries *Drive*, which sets `Remotely::driving` and draws, under the device list, each zone it
  mirrors: name and volume, song and place with previous, play or pause, next, quieter and louder
  (`VOLUME_STEP`, a tenth); a seek rail (`driven_rail`: a press seeks there, its keys and a reader's
  actions step by `DRIVEN_SEEK_STEP`, 5 s, a reader's SetValue lands it, the rail's bounds kept per
  zone in `Remotely::driving_rails`); and the mirrored rows (`driven_row`, `rows_shown`: from
  `DRIVEN_ROWS_BEFORE_THE_ONE_PLAYING` above the row playing, `DRIVEN_ROWS_AT_FIRST`, 12, until *N
  more* adds `DRIVEN_ROWS_MORE`), a press on one jumping to it, with up, down and remove marks, up and
  down offered only where the queue has a neighbour. An expired mirror (`RemoteShown::Expired`) is
  drawn under a note that nothing has been heard, its zones with greyed transport marks
  (`kit::icon_button_when`, `Press::Greyed`), no seek rail and rows that take no press, and the
  sidebar's cards of songs playing elsewhere keep it with their controls greyed for a while before
  letting it go (`QUIET_READS_HELD`, `ui.md`)
  (`a_driven_device_gone_quiet_greys_its_controls_until_a_fresh_mirror_restores_them`).
  `resonate_ui::Syncing` has `watch` (renews the
  watch and answers a `RemoteShown`: `Waiting`, `Zones(Vec<RemoteZoneShown>)`, `Expired`, `Refused`), `unwatch`
  and `press` (a `RemoteKey`, run on the background executor since it waits for the answer; a refusal
  is a toast), with defaults so a seam with no sync answers `Refused`; `driving_redraws` (a `Pulse`) redraws the
  pane region alone (`Parts::the_pane_moved`, `ui.md`) every `DRIVEN_REDRAWN_EVERY` (500 ms) while the driven page is drawn: leaving the page or the
  pane ends the redraws and the device stays driven, the beat resuming when the page is drawn again
  (`a_driven_device_is_sought_jumped_moved_and_emptied_from_its_rows`,
  `driving_a_device_redraws_the_window_only_while_its_page_is_drawn`). *Stop driving* stays on the
  driven device's row whatever its standing, an offline one carrying it beside *Remove*, and on the
  panel itself when the device is no longer listed; it unwatches, and forgetting the driven device
  does the same at once (`stop_driving`,
  `a_driven_device_gone_offline_still_offers_to_stop_and_forgetting_it_leaves_the_panel`,
  `forgetting_the_driven_device_leaves_its_panel_at_once`,
  `a_driven_device_missing_from_the_list_is_stopped_from_its_panel`).
- **The phones drive through the boundary** (`resonate-mobile`'s `sync/driving.rs`):
  `sync_watch(device)` (a `RemoteDevice`: `RemoteStanding` and `RemoteZoneState`s, the position
  played on to the moment asked, or to the moment it expired where the standing is `Expired`:
  `an_expired_mirror_reaches_the_phones_as_expired_with_its_place_held_where_it_went_quiet`), `sync_unwatch` and `sync_control(device, zone, RemoteControl)`
  answering a `RemoteAnswer`; `sync_control` takes the running sync's lock only to ask
  (`Sync::ask_to_control`, an `AskedToControl` whose `answer` waits outside it), so a status poll
  never waits behind a command. Android's Device sync page gives an online device a *Drive* button
  opening `DrivenDevice` under its row (read every `DRIVEN_READ_EVERY_MS`, unwatched as it leaves): a
  `CommitSlider` to seek and the rows `DrivenWords.rowsShown` picks as the window's do, a press on one
  jumping, with move up, move down and remove in its *More* menu, *Show more of this queue* adding `DRIVEN_ROWS_MORE`
  (`DrivenWordsTest`). iOS's sync page makes such a device's row a link to `DrivenDeviceView`, read
  every 500 ms while shown: `CommittingSlider`s to seek and for the volume and every mirrored row, a tap jumping, a swipe
  removing and the context menu moving up, down and removing (`DrivenRows`, `ResonateLogic`,
  `DrivingTests`), a row past the top of a `UInt32` saturating there as `counted` saturates it at
  the boundary, never trapping. On both, an `Expired` standing shows the zones under a note that
  nothing has been heard, every command disabled (Android's `DrivenWords.controllable`, iOS's
  `RemoteDevice.controllable`, which `press` also asks), until a fresh mirror enables them again.
- **A phone is driven too.** `sync_start` hands its `Sync` `MobilePlayer::driven`: a
  `resonate_driven::Driven` over the boundary's `Zones`, each row named by `NamedByTheCatalog`
  (`sync/driving.rs`: the document's title, artist and length, kept per URI until the catalog's
  revision moves, at most `ROWS_KEPT_AT_MOST`; a served row through `Served::track_of`; anything else
  `unnamed`), so the sync thread never probes and a whole-library queue costs SQLite once a change
  (`a_phones_zones_are_mirrored_by_the_catalogs_names_and_driven_by_row`,
  `a_row_retitled_in_the_catalog_is_mirrored_by_its_new_name`,
  `a_phone_is_driven_across_the_wire_as_far_as_its_setting_trusts`). Every zone answers, not only
  the one shown. **Sound a phone did not ask for takes what a press would have**: Android's
  `RustMediaPlayer` asks audio focus when a snapshot turns to sounding in any zone
  (`soundBegan`) and pauses the zones that sound where it is refused, and iOS's `NowPlaying` activates the session where
  the engine answered sounding with no `activate` asked of it since it last rested (`SessionAsked`).
  As for any peer, a phone on a metered network with mobile data off refuses the connection (and
  a connection already standing stops mirroring and answers no command, *Android and iOS send and
  fetch songs only on an unmetered network*) and an iPhone suspended in the background answers nothing, so what drives it reads as `Unanswered`.
- **`sync-deletions-from-others` is *Let my other devices delete songs here*, on by default on every
  front end.** The desktop reads it into `Catalogued::takes_deletions` (part of the `Arrangement`,
  so a change restarts the service) and draws it in the *Driven by your other devices* group; the
  phones carry it as `SyncConfig.takes_deletions` (`mobile.md`'s *A song deleted from every device*);
  switched off, a deletion from another device is only recorded (`Catalog::takes_deletions`, *The
  ledger*).
- **`sync-control` is a choice on every front end, worded alike.** `RemoteTrust::label` and `meaning`
  and `remote_trust_title`, `_asked` and `_told` (core, out of its `zone` catalog; the phones' boundary words its own, `mobile.md`) are the words; the desktop's Device sync
  category has the group of that title (`sync_control_group`, a `kit::segmented`,
  `Setting::SyncControl`, `Synchronised::control`), and the phones read the same sentences out of
  `resonate-mobile`'s `driving` area (said in the phone's language) through
  `sync_control_offered()` into a radio group on Android's sync page and iOS's `SyncControlPage`
  under *Options*, kept as `sync-control` (`everything`, `transport`, `nothing`, the file's spellings,
  `SyncControls`) in the plain sync preferences and handed over as `SyncConfig.control`, so a change
  restarts sync as any setting does. Absent or unreadable it is `Everything`, the default everywhere
  (`what_a_device_may_do_here_is_worded_once_and_everything_unless_told`,
  `what_other_devices_may_do_is_chosen_in_the_pane_and_worn_at_once`).

## The desktop follows its settings

- **The settings file is the one way to reconfigure.** `sync::start` returns a `Syncing` over a
  `Service` (the running `Running`, swapped under a lock) and a watcher thread
  (`resonate-sync-settings`) that looks at the file's modified time every `SETTINGS_LOOKED_AT_EVERY`
  (2 s) and, when it moved and then held still for one more look (`Settling`), reads it again with
  `config::load`: a file written in place is empty between its truncation and its write, and read
  then it names no pairing key, so the service would be rearranged around a file nobody wrote
  (`a_settings_file_is_read_only_once_its_stamp_has_held_still_for_a_look`). An `Arrangement` (whether it syncs,
  the code as `SyncKey::code` spells it, the server, certificate, device name and `sync-songs`) is
  compared with the one running; only a difference stops the running service and starts another.
  **A restart ends the run it replaces rather than waiting for it to be let go**: `Seat::emptied`
  takes it out and ends it as a leave does (`Sync::stop`, then `sync.lock` let go) before the next
  one starts, so a clone a device consult or a window call still holds can neither keep the old run
  going nor hold the new one off `sync.lock`
  (`a_restart_ends_the_run_it_replaces_though_a_clone_is_still_held_elsewhere`); the lock held by
  another process is not waited on. **A leave is final**: the running one sits in a `Seat`, and `Seat::left` marks it left
  under the same lock `Seat::seated` takes, so a watcher midway through a start when the process
  leaves lets its fresh run go instead of installing it after the leave
  (`a_run_started_after_sync_was_left_is_let_go_and_one_seated_before_is_taken_by_the_leave`), and
  done when it returns: `Seat::ended` ends the run it takes, `Sync::stop` (through `&self`, so a clone
  a device consult or a window call still holds cannot keep the run going; the endpoint flushes its
  close frame for at most `CLOSE_FLUSH_WITHIN` instead of waiting out QUIC's full draining period) and then `sync.lock` let
  go (`a_leave_ends_the_run_it_takes_though_a_clone_is_still_held_elsewhere`,
  `a_run_stopped_while_held_elsewhere_is_over_when_the_stop_returns`). A device
  that is off holds one arrangement whatever else is set, and a key minted at start is written into
  the config the start was given (`key_of`) as well as the file, so the arrangement read back is the
  same and the write that records it is not a change
  (`a_key_minted_at_start_is_the_arrangement_the_file_then_reads_as`). A file that will
  not read leaves what runs as it is.
- **A start that did not begin is tried again, the settings unchanged.** Arranging answers what
  became of the start (`Start`: `Running`, `Off`, `Busy` where another process holds `sync.lock`,
  `Failed` where the start returned an error, logged) beside the arrangement, so settings read are
  never taken for settings running. `Busy` and `Failed` leave the config they were given awaiting
  (`Arranged::awaiting`, `only_a_start_refused_or_failed_is_tried_again`), and the watcher starts
  again with it after `START_TRIED_AGAIN_FIRST_AFTER` (2 s), doubling each time up to
  `START_TRIED_AGAIN_AT_MOST_AFTER` (30 s), on the same looks as the file's (`Following`,
  `Retrying`, `a_start_is_tried_again_twice_as_late_each_time_up_to_a_ceiling_and_never_before_it_is_due`).
  So a window closed hands syncing to a `resonate play` still running within half a minute
  (`a_second_process_begins_syncing_once_the_first_lets_the_lock_go_with_the_settings_unchanged`)
  and a start an unready data folder or ledger refused recovers on its own
  (`a_start_that_failed_for_a_moment_recovers_on_its_own_with_the_settings_it_was_given`). A file
  read meanwhile whose arrangement differs starts afresh (the backoff with it); one whose
  arrangement is the same becomes the config the next try starts with, so a layout told since is
  not taken back. Switched off, it is `Off` and nothing is awaited; a leave stops the watcher and
  with it the tries. The watcher runs where there is a settings file or a start awaited. So the pane, `resonate sync --join` and `--leave` from another
  process, and a hand edit take effect within seconds, and *New code* (the pane clears `sync-key`)
  mints and joins a new space at once.
- **The window's seam never goes absent.** `Service` implements `resonate_ui::Syncing` over
  whatever runs, answering `SyncStanding::Waiting` and nothing else while none does (just switched
  on, or another Resonate holds `sync.lock`). It also serves headless `resonate play` with a catalog,
  which starts the same watcher.

## Peers

- **`sync-stun` names a STUN server** (`host` or `host:port`, 3478; blank asks none, the default,
  since a request names this build and nothing else). The peer endpoint's socket is wrapped
  (`stun::Reflector`, an `AsyncUdpSocket` over the runtime's) so a binding request goes out of the
  very port peers are dialled on and its answer is taken off the stream before QUIC sees it (a
  datagram whose top two bits are 00 and carries the cookie is STUN; QUIC's fixed bit makes its
  first byte at least `0x40`). The address it names joins the candidates of every punch, so a
  device reached through a server it cannot see UDP from (a web link) still offers its public
  address; on a QUIC link it is added beside what the server saw. A web link's local candidates are
  the interfaces' IPv4 addresses (`addresses_here`) at the peer port.
- **The command loop never waits on STUN.** `Syncing::punch` asks the loop's `Discovery` for the
  public address: an answer learnt within `PUBLIC_ADDRESS_KEPT_FOR` (30 s, a silence or a failure
  kept as long as an address) is offered at once, so every punch in the window shares one lookup;
  otherwise the punch waits in `Discovery`'s set of devices, one task (`learn`) resolves the name
  and sends the binding request, and its answer comes back as `Event::Discovered`, which sends every
  waiting punch with it, or with no public address where none was learnt. The name is resolved on a
  thread of its own (`resolved`), never the runtime's blocking pool, since dropping the runtime at
  Stop would wait on a `getaddrinfo` that never returns; it is given up after
  `STUN_NAME_RESOLVED_WITHIN` (2 s, `Error::StunNameStalled`), and while that thread still hangs no
  second one is started. The binding request is bounded by `Reflector::ask`'s three tries 700 ms
  apart. So a stalled name or a silent server holds up no command, status nor Stop
  (`a_stun_name_that_never_resolves_holds_up_no_command_nor_stop_and_the_punch_goes_ahead`,
  `a_stun_server_that_never_answers_holds_up_no_command_nor_stop`,
  `punches_within_the_window_share_one_lookup_and_one_past_it_asks_again`).
- **The server introduces, the devices connect.** `Punch` carries the asker's LAN candidates sealed;
  the server hands the asked device the asker's observed address and those candidates; the asked
  device dials them and punches back with its own; both dial every candidate at once and the first
  connection wins. **A `Punched` frame is acted on only where its sealed candidates open under the
  space's key and were sealed for this pair, lately, once** (`punched_candidates`): the sealed
  `Candidates` name the asker, the asked device and the wall second they were sealed at beside the
  addresses, and a list whose asker is not the device the frame names, whose asked device is not
  this one, sealed more than `PUNCH_SEALED_WITHIN` (2 minutes) either side of this device's clock,
  or heard already (`fresh::HeardOnce`, the SHA-256 of each sealed blob kept for the window, at most
  `PUNCHES_HEARD_AT_MOST`) dials nothing (`a_punch_replayed_under_another_pair_late_or_twice_dials_nothing`).
  The address the server observed joins the candidates only then, so the server can name an address
  only beside a punch a device of the space asked of this one within the window, once. The list
  opens on a zero byte, which a build before it reads as an empty list followed by bytes it refuses,
  and a build with it refuses the earlier bare list: punches between the two fail on both sides,
  dialling nothing, and such devices still meet on one network
  (`candidates_name_their_pair_and_time_and_neither_build_reads_the_others_list`).
  A device the ledger lists (`Ledger::knows_device`) is answered through `punched_back`; one not yet
  listed, as a new one is before its note arrives, is answered through a table of its own capped at
  `STRANGERS_ANSWERED_AT_MOST` (16); both tables are pruned past `PUNCH_ANSWERED_AT_MOST_EVERY`, so a
  server can neither make a device dial an address nor grow them (`may_answer`). A loopback candidate is offered only where the server itself is on loopback. A
  punch is answered only where no live connection to that device stands and none was answered
  within `PUNCH_ANSWERED_AT_MOST_EVERY` (10 s), so two devices never punch each other in a loop. A
  punched connection is watched for closing as a met one is, so a dead one leaves `peers`.
- **Every device of a space presents one certificate, and a handshake is verified against the
  space's key, never the certificate.** `PeerIdentity` builds a self-signed Ed25519 certificate
  from the `peer` seed (rcgen, `ring`); `SpaceVerifier` accepts any presented certificate but checks
  the TLS 1.3 signature with the space's public key, both ways (mutual TLS). A device without the
  code cannot complete a handshake.
- **Peers are dialled over IPv4 and IPv6 alike.** The peer endpoint's socket is dual stack
  (`service::peer_socket`: `[::]` with `IPV6_V6ONLY` off, falling back to IPv4 alone where the host
  has no IPv6), so one port serves both and quinn maps an IPv4 address to its IPv6 form. A punch
  offers, beside the IPv4 candidates, up to `GLOBAL_ADDRESSES_OFFERED_AT_MOST` (4) IPv6 addresses
  the interfaces hold (`nearby::global_addresses_here`: up, not loopback, not point to point, not
  link local, not multicast; a unique local address counts, like a private IPv4), at the peer port,
  and only where the endpoint took IPv6. `routed_candidates` probes the route to the server in the
  server's own family, and a server seen over IPv6 offers the address it saw. Nearby beacons run over IPv6 too (`Nearby`). The STUN reflector converts an IPv4 server to its mapped form before it
  sends from a dual stack socket (`a_dual_stack_endpoint_is_dialled_over_ipv6_and_over_ipv4_alike`).
- **A device a direct dial cannot reach is reached through the server's relay, as QUIC.** The peer
  protocol is untouched: `Reflector` (the endpoint's socket wrapper) owns a `Relay` that gives each
  device a synthetic IPv4 address in `240.82.0.0/16` (reserved, never routed; only a device the
  ledger lists or the server reports online is admitted (`Relay::admit`, set by `publish_devices`),
  at most `ADDRESSES_AT_MOST` (256) are held, the least recently used evicted, and a held address
  is never given to a second device) and, in `try_send`,
  turns a datagram to such an address into `ToServer::Relay` instead of a UDP send; a
  `FromServer::Relayed` is queued by `read_frames` and handed to quinn by `poll_recv` as received
  from that address. So the handshake, mutual TLS against the space's key, fetch, resume and the
  rest run over the server's link exactly as over UDP, **end to end: the server relays ciphertext it
  holds no key to and cannot impersonate a device** (`SpaceVerifier`). `Event::Punched(device, None)`
  (every direct candidate failed) dials the relay address within `RELAY_DIAL_WITHIN` (20 s) only
  where a song is waiting on the device and a server link stands (`Event::Relayed` then lands as a
  punch does); each side dials for its own fetches, as it does directly. Datagrams leave through a
  bounded queue (`RELAYED_DATAGRAMS_QUEUED_AT_MOST`, 256) beside the link's writer, which serves the
  ordinary queue first (`biased`), and a full queue drops: QUIC reads that as loss and slows. A
  device sends `Relaying` after every `Welcome`; the server relays only to a device that did, so an
  older build is never sent a frame it cannot read. `Settings::relay_only` clears every direct
  candidate (the tests' way to take the relay; false in the front ends)
  (`a_song_reaches_a_device_the_other_can_only_reach_through_the_servers_relay`,
  `two_endpoints_reach_each_other_over_relayed_datagrams_alone_and_pass_a_song_between_them`).
- **A listening party's seats reuse this machinery under the party's key** (`party.md`'s *A song
  the guest holds no copy of*): an endpoint of their own over a `Reflector`, a certificate from the
  party key's `peer` seed (`PeerIdentity::of_seed`), the room's connection carrying the relayed
  datagrams and, where a STUN server is named, a punch said sealed through the room under the same
  freshness as a `Punched` frame (`PUNCH_SEALED_WITHIN`, `PUNCHES_HEARD_AT_MOST`), never a pairing's
  key, ledger or catalog.
- **Songs move only when asked or as chosen**: `fetch` (a playlist's missing songs from one device,
  from the CLI, the playlist menu or a phone), or `sync-songs` (`favourites`, `playlists` the
  listener marked *Keep its songs here*, `everything`) when a device arrives, at most every 30
  minutes per device, **and again `FOLLOW_AGAIN_AFTER` (250 ms) after records arrive** from the
  server or a neighbour, since a device meeting another asks before that one's favourites and
  playlists have reached it (`a_favourite_learned_after_meeting_is_fetched_without_a_restart`); only
  records carrying another device's blobs count, never the server's seq-only echo of this device's
  own append. A look follows again too, at most every 60 s. Following again asks only connected devices, works out
  what is wanted here before listing the other's holdings (nothing wanted, nothing asked), and under
  `everything` runs at most every 10 s, since that lists the whole of the other's holdings. **A
  device is followed by one run at a time** (`Syncing::following`): a follow asked while one runs is
  owed (`follow_owed`) and run once when it ends (`Event::Followed`), and a device waiting to be
  reached holds one follow at most
  (`a_device_is_followed_by_one_run_at_a_time_however_many_records_arrive_meanwhile`). **What is
  wanted is one recording a song** (`merge::one_recording_a_song`, over `Ledger::wanted` and an
  `everything` sender's holdings): a song kept by its MBID in a playlist and favoured by its tags
  on a device that lacks the MBID is fetched once
  (`a_song_known_by_its_mbid_in_a_playlist_and_by_its_tags_as_a_favourite_is_wanted_once`). A song is
  fetched by one transfer at a time (`Running::fetching`, a `Claims` of both `key` and `named_key`, so
  two spellings of a song claim each other), whichever device and follow asked, and
  **asks `Catalog::holds` again once claimed**: follows overlap, each listing what was wanted when
  it began, so a song an earlier follow landed meanwhile is passed over (`held_already`), never
  fetched twice (on a phone a second landing took `Name (1)` beside the first), and that run's
  `Waiting` row is taken off the list (`Running::unlisted_waiting`), the claiming one reporting the
  song (`a_song_another_device_landed_meanwhile_leaves_no_row_for_the_device_that_sent_nothing`).
  **A song passed over because another transfer held it is asked again if that one lets go of it
  unheld**: the run notes the device and song (`Running::passed_over`, and whether it was asked), and
  a transfer that releases its claim without the song held sends them back as `Event::Unclaimed`,
  each fetched again from the device it was asked of (a follow that skips the song for its deletion
  mark lets go of it unheld too, so an asked fetch passed over meanwhile is replayed and lands it)
  (`a_song_passed_over_while_another_device_fetched_it_is_fetched_once_that_one_fails`). Only whole-file songs are offered (a rooted file, or a vaulted object as `Vault::offer` gives it). A transfer is staged under
  `sync-staging` and resumes from what it holds; the catalog lands it once whole.
- **One broken song never holds the others up.** Every wait of a fetch (the stream, the header, each
  chunk) gives up after `A_FETCH_GOES_QUIET_AFTER` (30 s), so a sender stuck on an evicted file fails
  that song and the run goes on to the next, and a follow's holdings read (`holdings_of`) gives up
  after `A_LISTING_GOES_QUIET_AFTER` (30 s) between frames, so a device that stops listing ends the
  follow as incomplete, freeing its slot for the next one
  (`a_device_that_stops_listing_its_songs_is_given_up_on_and_asked_again_on_the_same_connection`). **A song is believed only up to
  `LARGEST_SONG_FETCHED` (4 GiB, the most a vault's delivery holds)**: a `Sending` announcing more is
  `Error::SongTooLarge` and the stream is stopped before a note or a byte is staged, so a paired
  device cannot fill the disc under `sync-staging`
  (`a_song_announced_past_the_largest_one_fetched_is_refused_before_anything_is_staged`).
  **A partial is resumed only from the revision of the file it began as**:
  a `.from` note beside it names the sending device, the size it announced and the file's
  `Revision` (`device size revision`, `song_note`); a note naming another device, no revision (an
  earlier build's `device size`) or a size the partial is past starts the song over
  (`bound_partial`). A `Revision` is the SHA-256 of the size, the first and last 64 KiB and sixteen
  4 KiB windows spread between (the whole file up to 192 KiB), read by the sender from the
  catalog's reader for every fetch (`Revision::of`). It is drawn from the bytes alone because the
  seam hands a reader and a size, never a modification time (a phone's document has none it can be
  trusted for), and not from the whole file because that would read a 4 GiB song once before its
  first byte moves, past `A_FETCH_GOES_QUIET_AFTER` on a slow card. A rewritten tag, a re-encode or
  another song touches the head or tail, so a same-size replacement is told apart; a same-size edit
  touching none of the sampled bytes is not. **The fetch carries the revision the partial was bound
  to** (`ToPeer::Fetch` tag 16, `Bound::Carried`) and **the sender answers from where it resumes**
  (`FromPeer::Sending` tag 22, `Revised`: its revision now and the offset the bytes start at): the
  offset asked where the revision matches, zero otherwise, so a replaced song comes whole from zero
  in one request (`a_song_replaced_at_the_same_size_while_cut_off_is_fetched_again_from_zero`). The
  receiver takes a resumption only where offset, size and revision are its note's, and truncates
  at zero (`resumed_from`); once whole, the staged file must read as the announced revision or it
  is `Error::SongUnlikeItsRevision` and removed (`holds_revision`), so a file changed while sent never
  lands spliced (`an_unchanged_song_cut_off_midway_is_resumed_to_its_original_bytes`,
  `a_song_unlike_the_revision_its_sender_announced_is_refused_and_nothing_stays_staged`). **An
  older build drops tag 16 unread**, a stream closed with no frame, so the song is asked again
  with the old tag 1 from zero (`Bound::Unsaid`, answered by the old `Sending` tag 2), staged with
  no note and so never resumed
  (`a_device_too_old_to_name_a_revision_sends_the_song_from_zero_whatever_is_staged`); an older
  asker sends tag 1 and is answered as it always was. A partial's bytes are synced before an
  interrupted fetch returns, so the next one measures all that was written. A
  `.part` or `.from` untouched for `A_PARTIAL_IS_SWEPT_AFTER` (7 days) is swept when the service
  starts (`service::swept`), so a partial of a song never asked again does not stay. **A song
  the catalog refused waits before a follow asks for it again, across restarts**: a landing answered `false` or
  refused, and a phone's refused landing (`Sync::refused`), go into the ledger's `refusals`
  (`Ledger::refused`, its `key` and `named_key` with the time), and follows pass the song over for
  `A_FAILED_SONG_WAITS` (30 min, `Ledger::not_refused_within`, which drops older rows), however often
  the service starts again (iOS starts it at every return to the foreground)
  (`a_song_refused_at_landing_is_not_fetched_again_after_a_restart`); an asked fetch (`Work::Fetch`
  with `asked`) tries it at once (`Ledger::asked_again`) and *Sync now* forgets them all
  (`forget_refusals`). **A fetch cut off by the network is no verdict
  on the song**: it is never among the songs `not_failed_lately` passes over, and a run whose connection closes stops there
  (the songs it had not reached are not failed one by one) and sends `Event::CutShort`, which lets
  the next meeting with that device follow at once rather than after `FOLLOW_A_DEVICE_EVERY`.
- **Covers are asked of every device a connection stands to, at most every
  `COVERS_ASKED_OF_A_DEVICE_EVERY` (30 min) a device** (`ask_for_covers`, on meeting a neighbour and
  on a punched or relayed connection; *Sync now* forgets the times): the catalog's
  `covers_wanted(COVERS_ASKED_AT_MOST)` goes as one `Covers` request (`peer::covers_from`), and each
  `Covered` answer is handed to `take_cover` as it arrives. The sender reads each with `cover` and
  sends only what is held and within `LARGEST_SHARED_COVER`. So a cover crosses end to end (directly
  or through the relay as QUIC), never kept on the server
  (`a_cover_one_device_holds_reaches_another_lacking_it_and_one_neither_holds_stays_missing`). The
  phones' catalogs neither ask nor answer (the seam's defaults).
- **Lyricsfiles are asked of every device a connection stands to, at most every
  `LYRICSFILES_ASKED_OF_A_DEVICE_EVERY` (30 min) a device**, beside covers (`ask_for_lyricsfiles`,
  *Sync now* forgets the times): `lyricsfiles_wanted(skip, LYRICSFILES_ASKED_AT_MOST)` goes as one
  `Lyricsfiles` request (`peer::lyricsfiles_from`), each `Documented` answer handed to
  `take_lyricsfile` as it arrives. Far more rows keep words than lack a picture, so the ask walks the
  list: `Running::lyricsfiles_skipped` keeps, a device at a time, how many rows the last asks passed
  and a short answer turns it to none, so each meeting asks the next five hundred and the list comes
  round (a row that landed meanwhile only shifts it; a restart begins again). The sender reads each
  recording with `lyricsfile` and sends only what is kept and `SharedLyricsfile::travels`. It crosses
  end to end, never kept on the server
  (`a_lyricsfile_one_device_holds_reaches_another_lacking_it_and_one_neither_holds_stays_missing`).
  The phones' catalogs neither ask nor answer.
- **Prints are asked of every device a connection stands to, at most every
  `PRINTS_ASKED_OF_A_DEVICE_EVERY` (30 min) a device**, beside covers and Lyricsfiles
  (`ask_for_prints`, *Sync now* forgets the times): `prints_wanted(skip, PRINTS_ASKED_AT_MOST)` goes as
  one `Prints` request (`peer::prints_from`), each `Printed` answer handed to `take_print` as it
  arrives. The ask walks the list as Lyricsfiles do (`Running::prints_skipped`, a short answer turning
  it to none), since a file whose study carries no print (a printer refused it) or whose recognition
  nobody made stays wanted. The sender reads each file with `print` and sends only what it keeps within
  `SharedPrint::travels`. It crosses end to end, never kept on the server
  (`a_print_and_its_recognition_one_device_holds_reach_another_lacking_them_and_one_neither_holds_stays_missing`).
  The phones' catalogs ask and answer on the same pacing, the service being the same.
- **A lookup is asked of a device, and the answers each kept travel device to device**
  (`consulted.rs`, `musicbrainz.md`). The seam is `Consultable` (`consult`, `kept_after`,
  `kept_mark`, `take_kept`), handed to a running `Sync` by `consult_with` for the life of the service. The payloads are opaque bytes, since this crate may not see the library's
  vocabulary.
  - **Asking a lookup.** `ToPeer::Consult` (at most `LARGEST_CONSULTATION`) is answered
    `FromPeer::Consulted` (at most `LARGEST_CONSULTED`) or `Unconsulted` (16), the latter
    also from a device with no seam or with transfers not allowed. `Sync::ask_to_consult` goes
    through `Work::Consult` and `want()`, as a command does, bounded by `CONSULT_ANSWERED_WITHIN`
    (5 s) on the stream. **An answer carries when it was learnt**: `Consultable::consult` answers a
    `ConsultedAnswer` (the bytes and their `at`), asked with `Dates::Carried` (`ToPeer` tag 15) and
    answered `Consulted` tag 21 (the `at`, then the bytes), read as `Consulting::Answered { at:
    Some(..) }`. With `Dates::Unsaid` it is the old tag 10 answered by the old tag 15, byte for
    byte. **Older builds keep working both ways**: an older device fails to decode tag 15 and
    drops the stream, so `consult` asks again with tag 10 on the same connection (`consulted_as`)
    and reads `at: None`; an older asker sends tag 10 and is answered as it always was
    (`a_device_too_old_to_date_its_answers_is_consulted_as_it_always_was`). A build without either
    request drops the stream, which reads as `Unanswered`.
  - **Pulling kept answers.** `ToPeer::Kept` (tag 11: the asker, the mark, at most
    `KEPT_ASKED_AT_MOST`, 512, the reader refusing more) is answered by `KeptAnswer` frames (tag 17:
    seq, when, key, packed answer) and a `KeptEnd` (tag 18) naming the mark reached.
    `ask_for_kept` pulls them on meeting and on a punched or relayed connection, beside covers. It
    runs at most every `KEPT_ASKED_OF_A_DEVICE_EVERY` (30 minutes) a device, for up to
    `KEPT_PAGES_A_MEETING` pages, and again for every standing peer when a seam is handed over.
    *Sync now* forgets the times.
  - **Marks and echoes.** The mark is the asked device's own `seq`, kept by the asker per device,
    and the sender leaves out what it took from the asker. Nothing goes through the server
    (`a_lookup_is_answered_by_a_device_that_can_and_the_answers_a_device_kept_reach_another`,
    `a_lookup_and_the_answers_a_device_kept_read_back_and_too_many_asked_are_refused`).

- **A copy of MusicBrainz between devices** (`musicbrainz.md`'s *A copy handed to another
  device*): `ToPeer::Export` (tag 14: an `ExportPart` byte, `Copy` 0 or `Amendments` 1, a byte a
  later build adds refused, then the offset held) is answered `FromPeer::Exporting` (tag 20: the
  dump, the packet the part follows to, its whole size) and the bytes from the offset, streamed as a
  song is, or `Missing` where the `Consultable` offers none (`Consultable::export`, default none).
  `Sync::ask_for_export(device, ExportWanted, ExportReceiving)` goes through `Work::Export` and
  `want()`, as a fetch does, and answers an `AskedForExport` whose `answer` or `answer_within` is
  `ExportFetched::{Whole, AlreadyHeld, Declined, CalledOff, NotHeld, Failed}`. `ExportWanted::held`
  names the dump and sequence the asker holds: an offer of exactly that is `AlreadyHeld`, the stream
  stopped before a byte moves. An `ExportReceiving::judged_by` weighs any other offer's header (the
  dump and sequence, and the bytes still to come past a part resumed) and may decline it as
  `ExportDeclined::{NotNewer, NoRoom}`, answered `Declined` with the part kept as it was; a default
  `ExportReceiving` takes every offer. `ExportReceiving::call_off` ends the receive at once, even
  mid-read (`until_called_off`), removes its part and note and answers `CalledOff`; one called off
  before it began moves nothing
  (`an_export_the_asker_declines_moves_no_byte_and_one_called_off_leaves_no_part`). A part is staged where the asker says and resumed from a note beside it (`device size
  sequence dump`, `export_note`), a note naming another device, size or export starting it over;
  `ExportReceiving::so_far` is the bytes received and of how many. A transfer stops at its next chunk
  once transfers are not allowed, the part kept, and whichever way a transfer ends its partial's
  bytes are synced first (`exported_into`, then `sync_all`, as a song's is), so the next attempt
  measures all that was written; the test reads the offset the sender seeks to, so a copy fetched
  again from zero fails though the finished file is the same. A build without the request drops the stream, read
  as `NotHeld`
  (`a_copy_of_musicbrainz_one_device_holds_reaches_another_whole_resumed_or_not_at_all`). One still
  waiting for a connection after `UNREACHED_AFTER` lapses as an asked fetch does and is answered
  `Failed`, so a device gone meanwhile never keeps its asker from the next
  (`an_export_asked_of_a_device_that_goes_unreached_lapses_and_its_asker_is_answered`,
  `a_copy_of_musicbrainz_asked_and_offered_reads_back_and_an_unknown_part_is_refused`).

- **A device arriving is told** through `Sync::when_a_device_arrives`: `publish_devices` calls it, from
  the sync thread, where a device was not online before, or was online but not nearby and now is
  (`one_arrived`, `a_device_arrives_as_it_comes_online_or_nearby_and_never_as_it_stays_or_leaves`).
  The callback must not block nor wait on that thread. The phones wake the keeper of MusicBrainz's
  copy with it (`mobile.md`), and the desktop opens its copy before sync starts, so a device met at
  once is not answered `Missing`.
- **Android and iOS send and fetch songs only on an unmetered network** unless mobile data is allowed
  (`allow_transfers`); incoming peers are refused meanwhile, a run under way stops before its next
  song as a cut-short run does, and a `Fetch` asked meanwhile is answered `Missing`
  (`Answering::transfers_allowed`, the flag the service holds); covers, Lyricsfiles and prints are
  neither asked nor answered meanwhile. A standing connection stays open, since its records go on,
  but a drive stream on it stops with the flag: a mirror loop (`send_mirror`) checks it each look
  and ends its stream, and a `Watch` or `Control` asked meanwhile is dropped unanswered, so the
  watcher reads an ended stream and a command as `Controlling::Unanswered`. Allowing transfers
  again lets a new watch and commands through on the same connection
  (`a_standing_watch_and_command_stop_while_transfers_are_not_allowed_and_work_again_after`).

## Nearby

The server is the way across networks; on one network devices find each other themselves
(`nearby.rs`), so a listener with no server reachable, or none at all, still syncs at home. Two ways
announce a device, both carrying the same sealed beacon, and either finds the others:

- **A beacon is sealed like a record.** A datagram is `RSN2` then `seal::sealed` of a `SentBeacon`
  under the space's key (`datagram_of`), sealed afresh for every address it is sent to; a Bonjour
  record is `RSN3` then the sealed `SentBeacon` too (`record_of`), spelled in the pairing code's
  base32 (`key::in_symbols`, no check letters, 1.6 letters a byte, so the fullest record still fits one TXT string,
  which hex's two did not; `a_bonjour_record_is_the_sealed_beacon_in_base32_symbols_and_not_hex`), and resealed where the beacon moved or `RECORD_RESEALED_EVERY` (60 s)
  passed (`Advertised::still_says`), so an honest record is always fresh. Only a device of the code
  opens either, and a fresh nonce each time leaves an onlooker nothing to follow. **A record is
  heard only lately sealed, and its resolved addresses only once** (`beacon_recorded`,
  `record_resolved`): one sealed more than `BEACON_SENT_WITHIN` either side of this device's clock
  is passed over, and since Bonjour resolves an honest record again and again (and iOS hands each one
  every 5 s), the same record resolved again (`Syncing::records_resolved`, a `HeardOnce` kept for
  the window) dials only the addresses the sealed beacon names, never the ones the answer came
  from, so a record seen on the network and advertised again under addresses of a replayer's choosing
  makes a device dial them at most once, within two minutes of its sealing
  (`a_record_sealed_long_ago_or_ahead_is_not_heard_and_one_resolved_again_names_no_new_address`).
  A build before `RSN3` opens none of these records and a build with it none of the older `RSN1`
  ones, so between the two a desktop and an Android phone meet by datagram and an iPhone through
  the server.
  **A datagram is heard once, and only lately sent** (`heard_in`): one sent more than
  `BEACON_SENT_WITHIN` (2 minutes) either side of this device's clock, or whose bytes were heard
  already (`fresh::HeardOnce`, at most `BEACONS_HEARD_AT_MOST` kept for the window), is passed over
  before anything is noted, answered or dialled, so a beacon replayed with a forged source makes no
  device send to it (`a_beacon_replayed_or_sent_long_ago_is_not_heard_and_its_source_never_answered`).
  A build before `RSN2` hears none of these datagrams and a build with it none of the older
  `RSN1` ones, and it advertises the `RSN1` record a build with `RSN3` refuses, so the two meet
  through the server alone. A beacon names the QUIC port and the addresses `beacon_addresses_here` reads off the interfaces that
  are up, not loopback, not point to point: at most `ADDRESSES_BEACONED_AT_MOST` (6) IPv4 and
  `IPV6_ADDRESSES_BEACONED_AT_MOST` (2) of the global or unique local IPv6 ones, **ranked before the
  cap** (`ranked_addresses`, over `LocalAddress`es): the interfaces holding the default route first
  (found by connecting a UDP socket towards a public address, which sends nothing and reveals the
  source address the kernel would use), then those not named like a bridge, tunnel or virtual
  machine's (`is_virtual_interface`: `docker`, `br-`, `virbr`, `veth`, `tun`, `tap`, `wg`, `zt`,
  `vmnet`, `vboxnet` and the like), then numeric order, so a LAN address is kept beside any number of
  virtual ones (`a_lan_address_survives_the_cap_beside_six_virtual_interfaces`). A punch's
  candidates read the same ranking (`addresses_here`, `global_addresses_here`), which together still
  fit one Bonjour text string even when distinct
  (`the_fullest_record_of_distinct_addresses_still_fits_one_bonjour_text_string`). A link local
  address is never named: it means nothing without the interface, which the datagram it came in
  (or the Bonjour answer) carries.
- **Broadcast** (`Broadcast`): sent at start and every `BEACON_EVERY` (15 s, jittered) to
  `NEARBY_GROUP` (239.255.41.73, one hop), the broadcast address and, over IPv6, `NEARBY_GROUP_V6`
  (`ff02::7273:a306`, link local scope), port `NEARBY_PORT` (41734). **IPv6 has a socket of its
  own** (`bound_v6`: `IPV6_V6ONLY`, the IPv4 socket's port where free; none where the host has no
  IPv6, and IPv4 carries on alone), **joined to the group on every interface holding an IPv6 address
  and followed as they change**: at each beacon tick `Memberships::follow` compares the interfaces
  up now with the memberships held (`membership_changes`), joins the new ones and leaves the gone
  ones (a failed leave is ignored, a failed join tried again at the next tick), so Wi-Fi coming up
  after launch is heard without restarting sync (`an_interface_appearing_is_joined_and_one_gone_is_left`).
  The IPv4 group is joined once, on the interface the kernel chooses. A group is told once per such
  interface with its index as the scope (`told_over_ipv6`), all read from a single `NetworkHere::read` snapshot per beacon tick, so a network handing out IPv6 alone is found. A beacon heard over IPv6 is dialled where it came from with its
  scope kept, which is how a link local peer is reached, and an IPv6 candidate is dropped where the
  peer endpoint took IPv4 alone. Where the port is taken the socket binds anywhere: it still sends,
  and hears answers; an answer goes out of the socket of the family it was heard on
  (`two_devices_told_of_each_other_over_ipv6_alone_meet_and_sync`). **An unmet
  device answers by unicast**, so one that cannot hear multicast (a taken port, an Android without
  its lock) is still found.
- **Bonjour** (`Bonjour`, `mdns-sd`): the device advertises `_resonate-sync._udp` under a random
  instance name for the run, the sealed beacon in base32 as TXT key `b` (`RECORD_KEY`, spelled by `key::in_symbols` as above; the fullest
  record fits one TXT string, `the_fullest_record_fits_one_bonjour_text_string_and_reads_back`), and
  browses the same type, taking every address an answer resolves (IPv4 and IPv6, a link local one
  with its interface index as scope). The record is resealed only where the beacon it carries moved
  (`Running::record`), checked at every beacon tick; withdrawn while transfers are not allowed.
- **An iPhone announces through Apple's Bonjour, not ours.** Multicast and broadcast from an app's
  own sockets need Apple's `com.apple.developer.networking.multicast` entitlement; Bonjour through
  Network.framework does not (`NSBonjourServices` in `Info.plist` and the Local Network permission).
  iOS runs with `Nearby::told_by_the_platform()` (no broadcast, no `mdns-sd`); Swift's
  `NearbyDevices` advertises `Sync::nearby_record` with an `NWListener` and hands every record its
  `NWBrowser` finds to `Sync::nearby_heard`, again every 5 s while it stands.
- **The lower `DeviceId` dials at once, the higher after `DIAL_BACK_AFTER` (500 ms) if they have
  not met by then**, so a device only one side can hear (Bonjour seen one way, an iPhone's record
  handed to one device) is still met (`a_device_meets_another_that_only_it_has_heard_of_whichever_dials_first`).
  Every address heard is dialled at once (where a datagram came from, where Bonjour resolved it,
  what the beacon names). A failed dial is tried again by itself after `FIRST_REDIAL` (1 s),
  doubling to `LAST_REDIAL` (30 s), while the device was heard within `HEARD_FOR` (60 s); a
  neighbour whose connection goes is dialled again at once. A want for a device heard within
  `HEARD_FOR` dials it too. Nothing is sent, heard or dialled while transfers are not allowed.
- **A dial is mutual TLS like any peer, then `Meet`**: the certificate is the space's, so it says
  nothing of which device is there. Both sides then serve the connection (fetch either way), call it
  nearby (`SyncDevice::nearby`, also `online`), and each sends its whole `Ledger::snapshot` as one
  `Changes { whole }`; the other applies it through `arrived`, as a server snapshot. A punched
  connection does not meet and carries no records. **Two devices that dial each other at once keep
  one connection**: both keep the one the lower `DeviceId` dialled (`the_connection_kept`) and close
  the other, a redundant meeting telling no snapshot; a connection through the relay that arrives
  while a direct one stands is closed, the direct one kept. **The orientation settles a race
  only**: a standing connection met `DIALS_CROSS_WITHIN` (5 s) or longer ago is replaced by the
  new one whoever dialled (`the_new_connection_kept`), since a device meeting again that late is a
  new run of it. An iPhone rebuilds sync at every return to the foreground, often after the system
  took the old run's sockets so no close was ever sent; held to the orientation, a desktop with the
  lower id turned every new dial away as *met already* and did not dial itself (it still counted
  the neighbour met) until the dead connection went silent for `PEER_SILENT_FOR` (60 s), and the
  phone then met it all at once
  (`a_device_meeting_again_long_after_its_last_connection_is_kept_whoever_dialled`).
- **After every look, what is owed goes to each neighbour**, less what it was told on this
  connection (`told`: SHA-256 of each encoded change, entered as the tell is sent so a look while it
  is in flight sends nothing twice). `owed` is cleared only by the server's `Appended`, so the
  server still gets all of it once back. Nothing is relayed: what came from the server or from one
  neighbour is not passed to another, since each device on the network meets each other one.
- **A tell counts as told only once answered `Taken`**, which every released build already sends
  after `arrived`, so the wire is unchanged. Each tell's outcome comes back to the loop as an event
  (`Event::Told`, `Event::Untold`, naming the connection), as discovery's does, and is never awaited
  there. A tell that failed on a connection still standing (a write or stream failure, no answer)
  makes `retell_later` replay the whole `Ledger::snapshot` as `Changes { whole }` on that same
  connection, `told` set afresh to it, after `FIRST_RETELL` (1 s) doubling to `LAST_RETELL` (5 min)
  while tells keep failing; one replay waits at a time and a `Taken` sets the wait back to the
  first. The whole is what a replay tells because with no server the look marked the change sent
  already, so the ledger no longer lists it as owed. A tell on a connection that has gone is left
  to the next meeting's whole snapshot, and one refused as `Oversized` is not tried again. A test
  makes a tell fail through `faults.rs` (the `faults` feature the crate's own dev-dependency turns
  on, present only beside `device`): `watch_tells_to` records every tell to a device, the connection it went over and its
  changes, and `fail_next` resets the stream of the next ones before a byte is written
  (`a_change_whose_tell_failed_reaches_a_device_still_connected_without_meeting_it_again`,
  `a_change_the_other_device_took_is_not_told_it_again_while_still_owed`).
- **Android holds a `WifiManager.MulticastLock` while sync runs** (`CHANGE_WIFI_MULTICAST_STATE`),
  for the beacons and `mdns-sd` alike.
- `Settings::nearby`: `Nearby::on_the_network()` on Linux and Android (broadcast and Bonjour),
  `told_by_the_platform()` on iOS; `None` meets nobody here (the server's tests).
  `crates/resonate-sync/tests/nearby.rs` pairs two devices over loopback beacons with no server
  (records both ways, a song fetched, a rename back), and two told `Server::Nowhere` (standing
  `Nearby`, owing nothing once told), over records handed across as Swift hands them,
  and over real Bonjour; a beacon or record of another code meets nobody. The loopback pair
  (`two_devices_of_one_key_on_one_network_sync_without_a_server`) and the IPv6 pair run on every
  runner with the loopback they name, so the transport is always covered. A case that needs more
  says so: with no IPv4 interface but loopback (a record names no loopback address), with no IPv6
  loopback, or, for Bonjour, with no multicast datagram reaching a socket joined on a LAN
  interface (`multicast_is_delivered` sends to the mDNS group and receives it first, since an
  address alone does not mean the network forwards multicast), it prints `skipped: <the missing
  capability>` through `passed_over` and returns. `RESONATE_SYNC_NEARBY_TESTS=required` makes each
  such skip a failure, so a runner meant to have a LAN tells a missing one from a completed
  discovery check.
