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

`resonate-sync` keeps a listener's devices in step. Playlists and saved queries, track favourites,
bookmarks, listening history, what each device was playing, and what a lookup or study learnt (kept
lyrics, a study, a release) travel through a server that cannot read them, or straight between devices on one
network when the server is away. Songs travel device to device, or through the server's relay where no direct
path opens. It reaches `resonate-core` alone among workspace crates (the layering job refuses the library,
engine, gpui, `ureq`, serde). The binary, the mobile boundary and `resonate-server` reach it.

- **What only a device runs sits behind the `device` feature.** It is a default that
  `[workspace.dependencies]` turns off and the binary, `resonate-driven` and `resonate-mobile` name again:
  the service, peers, nearby discovery, STUN, the relay, the party's and shared lists' services, dialling the
  server, and `mdns-sd`, `if-addrs`, `rcgen` and their like. Without it the crate is what `resonate-server`
  links (wire, framing, sealing, key derivation, ledger, shared-list and party vocabulary, the server side of
  a WebSocket).
- **A test of device code is gated with the feature.** `cargo xtask lint --full` lints the crate once more as
  the server links it (`SYNC`'s line in `plan.rs`), and the layering job refuses `mdns-sd`, `if-addrs` and
  `rcgen` in that tree and in the server's shipped one.

## The pairing key and what it derives

- **One random key is the account.** `SyncKey` is 20 bytes from `ring`'s `SystemRandom`. Its code is
  Crockford base32 plus 3 check symbols, in groups of five. Parsing drops dashes and spaces, ignores case and
  reads `I`/`L` as `1`, `O` as `0`; a bad code is a typed `CodeRefused`.
- **The key never shows.** `Debug` prints `<withheld>`, and `config.rs` withholds `sync-key`.
- **The code travels as a link too**: `PAIRING_LINK` (`resonate://pair/`) plus the code. The desktop draws it
  as a QR code; the phones open it from the system camera through the `resonate` URL scheme, so no app of ours
  asks for the camera.
- **HKDF-SHA256 (salt `resonate-sync/1`) derives everything, one `info` each**: `space` (16 bytes, the
  `SpaceId` the server files records under), `token` (32 bytes, the bearer; the server keeps its SHA-256),
  `seal` (ChaCha20-Poly1305), `peer` (an Ed25519 seed). The server sees a space id, the token digest, random
  `DeviceId`s, sealed blobs and addresses: no name, no code, no title. A new code is a new space.
- **A record is sealed after deflating**, under a random 96-bit nonce with the space id as associated data.
- **`opened` takes an inflation ceiling from its caller**, past which is `Error::TooLarge`, so a peer or an
  editor cannot make a device inflate more than an honest sender could: `LARGEST_OPENED` (64 MiB) for ledger
  bundles, `LARGEST_BUNDLE_OPENED`, `LARGEST_SEATS_OPENED`, `LARGEST_SAID_OPENED`,
  `LARGEST_CANDIDATES_OPENED` and `LARGEST_DATAGRAM` for the shared-list, party, punch and beacon cases. A
  blob that does not open is logged and passed over, its seq still counted.

## The wire

### Compatibility

- **A frame an earlier build sent is read as it was sent.** `fuzz/seeds/sync` holds frames earlier builds
  wrote; `tests/seeds.rs` reads each as its kind and writes it back byte for byte. A seed is frozen once its
  frame is sent (pinned by its FNV-1a): a changed frame gets a new seed, never an edited one.
- **A round trip cannot see a writer and reader changed together**, so `frames_a_released_build_wrote` holds
  the values behind the seeds the `v0.16.1` encoder produced, and the seed test fails on a frame written or
  read differently. The one seed no later build reads is `records` (blob shorter than a seal);
  `records-sealed` is what a server sends.
- **A later build's addition is skipped, not refused.** Bundle changes are length-prefixed. `read_bundle`
  (records from the server) reads change by change: an unknown tag or answer kind is `Unread::Later`, a known
  change that does not read is `Unread::Refused`, and the siblings are applied. The ledger keeps both and
  carries them into its snapshot. `decoded_bundle` stays strict (a neighbour's `Changes`, seeds, fuzz).
- **A record that does not open, or whose bundle framing breaks, is passed over** and the cursor moves past:
  every build seals and frames alike, so such a record is damaged, not later.
- **A `Recording` is never extended.** Every earlier build reads each frame to its end and refuses a trailing
  byte, so anything new travels in a request or change of its own.

### Change tags

- `Change::Query` (6), `Answer` (7), `PlaylistFolded` (8), `QueryFolded` (9), `Layout` (11), `Deletion` (12),
  `Bookmark` (13). A build without a tag skips it.
- **A snapshot compacted by a build without a tag lacks those changes.** A device hearing a `Compacted` it did
  not ask for owes queries, layouts, deletions and bookmarks again (`Ledger::owe_queries`) and pushes at
  once. Its own `Compacted` is the one whose `through` it asked.
- **Sort and direction codes are the library's `SortOrder::code` and `Direction::code`.** The desktop and the
  phones both store them, so they are never renumbered; a new order is a code appended. A sort code a reader
  does not know is written and read as relevance and passed on as it came.
- A Bookmark carries a recording, the length of the copy it was kept in, the place in it (milliseconds, as
  every duration on the wire) and an optional name, or nothing for a tombstone.

### Framing and limits

- **Hand-encoded, no serde** (`wire.rs`): LEB128 lengths, zigzag signed numbers, frames of a 4-byte
  big-endian length and at most `LARGEST_FRAME` (32 MiB) on one bidirectional QUIC stream. A frame ends
  exactly where it says (`Malformed::Trailing`).
- **Nothing is allocated before it is weighed.** Every length is checked against what is left, a count against
  the least each item takes, and a list reserves at most `RESERVED_AT_MOST` (1 024) items ahead, so a frame
  read before the token is checked, or a count in a deflated record, cannot ask gigabytes.
- **An `Append`, `Compact` or `Snapshot` carries at most `BLOBS_A_FRAME_AT_MOST` (4 096) blobs**, so one frame
  of tiny blobs cannot cost the server a million digests under its store's lock.
- A sealed blob shorter than nonce and tag (`SEALED_AT_LEAST`, 28) is `Malformed::Short`.
- Text is at most `LONGEST_TEXT`; `Writer::text` cuts on a letter, so what a device writes it can read back.
- `fuzz/fuzz_targets/sync.rs` decodes every frame and bundle and requires a decoded one to read back as itself.

### Devices and carriers

- **An unnamed device is called `<host> (<platform>)`** (`Me::called`). The desktop's host is the kernel's
  hostname, Android's the user's device name else `Build.MODEL`; iOS withholds its name, so an iPhone stays
  `iPhone`.
- **The platform is one byte** (Linux 0, Android 1, iOS 2, Windows 3, macOS 4, other 255); an unknown tag
  reads as `Other`, and the ledger keeps the same codes.
- **A `ws://` or `wss://` server address runs the same frames over a WebSocket** (`web.rs`), for a server
  behind a proxy that carries no UDP. Any other address is QUIC.
- **Plain `ws://` goes only to this machine** (`on_this_machine`: every resolved address is loopback), else
  `Error::PlainOffThisMachine` before a byte is sent, since `Hello` carries the space's token, which may
  `Append`, `Compact` or `Close`.
- A web link pings every 25 s and drops after 90 s of silence. It has no observed UDP address, so
  `Welcome` and `Punched` carry `0.0.0.0:0`, which a device skips as a candidate.
- **The server's frames wait in a channel of `FRAMES_FROM_THE_SERVER_QUEUED_AT_MOST` (4)**, so a server
  outrunning the ledger is held back by flow control, never queued in a phone's memory.

### The messages

- **To the server**: `Hello` (version, space, token, device, cursor), `Append`, `Compact`, `Stage` (a
  `Compact` through 0 with no parts), `Staged` (15), `CompactStaged` (16), `Punch`, `Relaying`, `Relay` (one
  datagram of at most `LARGEST_DATAGRAM`, 2048), `Bye`.
- **From it**: `Welcome` (devices online, the address seen, head, and the space's `Incarnation` only for a
  `Hello` said at `INCARNATION_VERSION`, 2), `Snapshot`, `Records` (a device's own come back as a seq with no
  blob, so its cursor moves without the bytes), `Appended`, `Arrived`/`Left`, `Punched`, `Compacted`,
  `Staging` (18), `Refused`, `Relayed`.
- ALPN `resonate-sync/1` to the server, `resonate-peer/1` between devices.
- **Between devices, one request per stream**: `Holdings`, `Fetch` (tags 16 and 22 carry the file's revision,
  *Peers*), `Meet`, `Changes`, `Tags`, and the capped asks `Covers`, `Lyricsfiles` and `Prints` (at most 512
  each, `COVERS_ASKED_AT_MOST` and its like; the reader refuses more).
- **An older build drops the stream of a request it does not know**, which reads as "none" (for `Tags`,
  `Missing`), so a new request is safe to add.
- **What a song's file no longer carries travels beside it** (`Tags`: album artist, date, numbers, totals,
  compilation flag), asked after a fetch lands (`peer::tags_from`) and handed to `Catalog::land`.
- Caps per answer: a cover `LARGEST_SHARED_COVER` (16 MiB), lyrics `LONGEST_SHARED_LYRICS`, a Lyricsfile
  `LARGEST_SHARED_LYRICSFILE` (1 MiB), a print `LONGEST_SHARED_PRINT` (64 KiB, and it must read as a
  `Chromaprint` or the frame is `Malformed::NotAPrint`).
- A `Beacon` is a device, its QUIC port, whether it answers another, and dialable addresses; a `SentBeacon` is
  the send second then a `Beacon`.
- **A listing gathered whole has a ceiling** (`Error::ListingPastCeiling`), so a paired device cannot grow
  another's memory without end: `Holdings` 2 000 000 songs and 1 GiB (`peer::HOLDINGS_CEILING`), a `Kept`
  page `KEPT_ASKED_AT_MOST` answers and `KEPT_PAGE_BYTES_AT_MOST` (256 MiB). The answering device cuts a page
  at those bytes and marks no further than it sent. Covers, lyricsfiles and prints land one frame at a time.

## The ledger

`ledger.rs` keeps `sync.sqlite` (the data folder on Linux, app-private storage on Android). All merging lives
here, once for every platform; the catalog seam stays thin.

- **Migrations**: `V1` is the 0.1.0 baseline, never edited; `MIGRATIONS` appends after it and `user_version`
  counts the steps laid. A stamp past the list is `Error::LedgerVersion`. Steps a release shipped are pinned by
  text hash in `ledger/released.rs`'s `STEPS_RELEASED` (`release.md`). The steps:
  `ANSWERS_TRAVEL`, `SONGS_REFUSED_ARE_REMEMBERED`, `NAMESAKES_MADE_APART_BECOME_ONE`,
  `SHARED_PLAYLISTS_STAND_APART`, `LAYOUTS_TRAVEL`, `SONGS_DELETED_EVERYWHERE`,
  `LISTENS_AGE_BY_WHEN_THEY_WERE_PLAYED`, `UNHELD_ANSWERS_WAIT_FOR_THEIR_SONGS`,
  `STAMPS_PAST_THE_BOUND_ARE_RESTAMPED`, `HELD_SONGS_OF_ONE_SECOND_ARE_TOLD_APART`,
  `ANSWERS_OF_ONE_INSTANT_ARE_TOLD_APART`, `CHANGES_UNREAD_ARE_CARRIED_FORWARD`,
  `A_SPACE_IS_KNOWN_BY_ITS_INCARNATION`, `RECORDINGS_ARE_KEYED_BY_THE_WORDS_OF_THEIR_NAMES`,
  `BOOKMARKS_TRAVEL`.

### Stamps and the clock

- **Stamps are last-writer-wins on a hybrid clock**: `Stamp { nanos, device }` ordered by both. `Clock::now`
  is never below the last stamp seen, so a device whose clock runs behind still writes after what it read.
- **A stamp is believed at most `STAMP_AHEAD_OF_THE_WALL_AT_MOST_NANOS` (a day) past the wall clock**, the one
  bound the ledger and shared lists share. `Ledger::arrived` passes over a change past it before the clock
  sees it, so one stamp near `i64::MAX` cannot freeze the clock and have every later change of a key dropped.
- **A clock past the bound was this device's wall running ahead** and is set back with what it stamped
  (`kept_or_set_back`, on open and as `look` and `arrived` begin): rows past it are restamped to the wall
  keeping `stamped_by` and owed again, local wall times are lowered, all in one transaction. Within the bound
  the clock is kept, so a peer's stamp inside the accepted skew still lands and orders what follows.
- **Rows an older build stored past the bound are restamped once** (`STAMPS_PAST_THE_BOUND_ARE_RESTAMPED`) on
  every stamped table, with the clock lifted to the wall. Devices restamp apart; the next honest edit is later
  than both and wins on both.
- The stamped tables have no index on `nanos`, so the sweep runs only when the clock says it must.
- A test reads SQLite's clock around the migration because on Windows SQLite and Rust read the wall clock at
  different resolutions.

### Looking, applying and held songs

- **A look diffs the catalog against what was last synced, so no catalog mutator knows about sync.**
  Playlists are keyed locally by `(id, created)` (undo re-inserts under one id and SQLite reuses ids); a moved
  `merge::projection_digest` is an edit, stamped and owed; a mapped one gone is a tombstone. Favourites compare
  against what the catalog showed at the last look (`here`). Listens are this device's own past a mark. The
  resume state is digested to ten seconds.
- **A playlist or query put back after its look keeps its key**: the tombstone keeps `(id, created)`
  (`gone_id`, `gone_created`), so undo takes the row back with a fresh stamp rather than minting, and an edit
  of the old key elsewhere lands on it.
- **An arrival's catalog write is noted before it is made** (two databases). Cut off between, the note is
  passed over as known and the look adopts the orphan: an unmapped local named as the free alias of the row
  whose songs all pair (`orphaned_by_a_write`, `orphaned_by_a_query_write`).
- **An arrival first looks at what the ledger already holds** (`Looking::AtWhatIsHeld`), before the clock
  sees an arriving stamp, so an edit made while the link was behind is stamped by its own time instead of being
  overwritten. Minting and adopting stay the first full look, after catch-up.
- **Songs a device lacks stay in the playlist it edits.** `merge::spliced` puts unheld entries back after the
  nearest held one the edit kept, and `settle` writes one in when it arrives.
- **Held is what the catalog resolved, never a second comparison of names.** A catalog resolves a recording
  more loosely than `names_the_same_song_as` and lists it under its own names, so `Catalog::held_as` answers
  what it lists, and matching, adoption and later looks go by that. Otherwise a playlist naming a song held
  under other names is rewritten by every settle.
- **`settle` never writes over an edit the look has not read**: a playlist whose local digest moved (or is
  gone) waits for the next look.

### Saved queries

- **A saved query travels as its text**, evaluated by each device against its own catalog. Same key, stamp,
  alias and tombstone rules as playlists, in `queries`; no entries to splice.
- **Two queries of one folded name meeting for the first time become one, the synced body standing.** A list
  and a query of one name stay two.
- **A body the catalog cannot read is kept and passed on** (`Refused::Unwritable`) and tried again on a newer
  note and at every `settle` (`settle_queries`). A query made here meanwhile folds into that note once it can
  be written, since the listener never saw the note.
- **A catalog that keeps no queries** (`Catalog::keeps_queries`) stores and forwards every note. Once it keeps
  them, `settle_queries` writes the held ones, adopting a local namesake with the synced body standing.

### Namesakes

- **Two playlists of one folded name meeting for the first time become one** (the missing local entries
  appended). An arriving name another playlist holds lands as a free alias (`Mix (2)`), never sent back as a
  rename.
- **Two made apart also become one, though both devices had looked.** A key is minted at a stamp
  (`PlaylistKey::minted_at`: `RSK1`, nanoseconds, random bytes; `minted_nanos` reads it). A note under a key
  never held, naming a live local one made here (`minted_here`) whose key was minted later, proves they were
  made apart; only the later maker can prove it, so it folds its own into the earlier
  (`fold_a_namesake_made_apart`): a `playlist_folds` row is owed, the earlier takes the local playlist and the
  songs (`merge::absorbed`), the folded key is tombstoned. One made knowing a namesake was minted after it and
  stays an alias.
- **Every device follows every fold it holds, the same way** (`merge::Folds`: the survivor of a class of
  joined keys is its one member no fold folds, else the lowest). Each arrived fold's entries are absorbed
  once, so devices converge however records cross.
- Folds lead `owed` and the snapshot, are re-owed with everything and forgotten with the space. Queries fold
  alike (`query_folds`), the survivor's body standing; an unwritable body folds nothing until it can.

### Keys and names

- **A song's names key it by their words.** `Recording::named_key` is `named:` plus the `title_words` of
  artist, title and album, so `Rum N' Raisin` and `Rum N Raisin` key one song. `surely_names` and both
  catalogs' holdings match weigh artist and album as words too. No key travels: each device keys the carried
  `Recording` itself.
- **A key stored under the earlier fold is refolded once, in every database that keeps one**
  (`RecordingKey::refolded`, registered as the SQL function `refolded_key` before the step runs, so the step is
  plain SQL). Where rows then share a key the newest stamp stays (for a refusal the latest), and a favourite
  keeps `here` if any had it. The library's and phones' steps of the same name refold their own tables.
- **A device on an earlier build keeps its fold**: the two spellings stay two songs there until it updates.
  Nothing is refused or lost.

### Favourites and listens

- **A tombstone never takes a favourite the ledger had not met**: a device's first word on a favourite is its own.
- **A favourite is one song however each device names it.** Rows are keyed `mbid:` or `named:`, but a look
  matches by `names_the_same_song_as` and by `held_as`, and **the newest word across every row naming a song
  wins** (`WeighedFavourites`), so an old `mbid:` tombstone never unfavours a song a newer `named:` row
  favours.
- **A synced unfavourite clears every confirmed copy** (`favour_recording(false)`, `confirmed_copies`: by
  MBID, by what was received for it, or by title, artist, album and length, hidden ones too), so the next look
  finds no second favourite to send back. A favourite is set on the one row the recording resolves to.
- **Remote listens are credited where the song is held** (`Catalog::credit`), else kept and credited when it
  arrives, and never forwarded to a scrobbling service.
- **A credit is idempotent by the listen's origin** (`origin_device`, `origin_id`, a unique index), so a crash
  between catalog and ledger repeats a no-op.
- **Told listens age out past `LISTENS_KEPT_FOR`** and an older one arriving again is passed over, never
  credited twice.
- **Uncredited listens are retried only when `Catalog::revision` moved** (`listens_tried_at`), one ask per
  recording. A refused credit leaves the mark unset, so the next look retries though the catalog never moved.
- `credit` resolves the song through a read before opening a write, so an absent song takes no write lock.
- A song deleted and found again keeps its listens' ids and origins (`unheld_listens`), so none is re-owed
  (`library.md`).

### Answers: what lookups and studies learnt

- **What a lookup or study learnt travels as an answer**, so a paired device need not ask or decode again.
  `Change::Answer` is a recording, a stamp and a `resonate_core::Answer` of a kind: `SharedLyrics` (0, text up
  to `LONGEST_SHARED_LYRICS` and whether timed), `SharedStudy` (1: the `WholeFile` measured, `JUDGED_UNDER`,
  verdict, levels, loudness, clipping, band levels; floats as `Figure` bits so a record reads back as itself),
  `SharedRelease` (2: what `land_release` lands), `SharedBandPeaks` (3: the study's band peaks, for `eq.md`'s
  preamp fit) and `SharedFeel` (4: tempo, key and energy under `FELT_UNDER`).
- **A study is never extended**, so band peaks and feel are answers beside it and an older build skips them
  and still takes the study. A kind a later build adds skips the change, kept unread to carry forward.
- **Peaks and feel land only on a copy of the same file holding a study at this `JUDGED_UNDER`**, never over
  what it already holds under this version. A feel measured and not heard travels too, since it spares a
  decode. `SharedFeel::of` and `SharedFeel::feel` are core's, so both catalogs read it alike.
- **A kind added moves `AnswerKind::id_of_row`.** A mark kept under fewer kinds may list rows of its instant
  again, never skips one; what is read again is not owed, its encoding unchanged.
- **A release is kept small for the server**: it travels only with a track, at most `LINKS_SHARED_AT_MOST`
  links and `CODES_SHARED_AT_MOST` codes each, and a `SharedRelease::weight` of at most
  `HEAVIEST_SHARED_RELEASE` (64 KiB).
- **Covers, Lyricsfiles, prints and recognitions travel device to device, never through the server** (*Peers*).
- **The `answers` row is keyed by recording key, kind and file** (a study per encode; lyrics and release have
  no file), holding the encoding, `here`, stamp and `owed`. A look stamps and owes only an answer whose
  encoding differs from the row's, so one landed from elsewhere is never sent back.
- **The catalog lists answers after an `AnswersMark` in `(at, id)` order**, `id` being
  `AnswerKind::id_of_row`, so several kinds never share one (`AnswersMark::lists`, `rows_after`). A whole page
  moves the mark past its last answer, a shorter one to the start of that instant, so an answer kept later in
  the same second is read next time. The mark (`state.answers_mark`, `answers_after`) is kept with each page.
- **A catalog lists everything it keeps, travelling or not**: the look drops what `Answer::travels` refuses, so
  a thinned page never reads as the last.
- **An arrival is offered to the catalog whatever its stamp** (unless already held here): the catalog keeps the
  richer, so plainer words told later never undo timed ones, which spread with a newer stamp.
- **An answer for a song not held is kept** (`here = 0`, under its named key too) and offered again only when
  the song arrives. When the revision moved since the last settle *began*, `settle` asks
  `Catalog::songs_held_after` with a `HeldMark` (paged and advanced like `AnswersMark`, kept across restarts
  in `state.held_mark`/`held_after`) and offers only rows naming a listed song: by its key, named key, that
  key with no album, received keys, or `WholeFile` for a study or peaks.
- **A catalog that cannot say what it came to hold** (`SongsHeldAfter::Untracked`, the desktop's) is offered
  every unheld row in pages of `UNHELD_OFFERED_AT_ONCE` (500).
- A catalog with `takes_answers` false neither looks nor takes, and passes every note on in its snapshot.

### Layouts

- **Each device tells the layout it files songs by, so a phone landing a song looks where a paired device would
  have filed a copy.** `Catalog::organise_layout` is the desktop's `organise-layout` (`FiledAs`, reread on a
  settled read of the file) or the phone's last landing or *Organise* plan's layout, told as `Layout::told`
  and read by `Layout::read_told`, so an old device keeps optional-part brackets as letters.
- A look stamps and owes it only when it differs; arrivals are last writer wins per device; `Sync::layouts` is
  every other device's, newest first, and a forgotten device's row is deleted. The desktop reads none.

### Deletions

- **A song deleted from every device is a tombstone, last writer wins per recording key.** The catalog's own
  delete queues each removed file's recording; a look reads the queue (`Catalog::deleted_everywhere`), stamps
  a `deletions` row and empties it (`deletions_told`). Rows live as long as the space and every snapshot
  carries them.
- **A deletion is stamped when it was made, not when sync next runs** (`DeletedEverywhere::at`,
  `Clock::made_at`, lifted just past the newest word heard by then and never past the wall), so one made while
  sync was off still reaches only devices paired then and outranks what this device knew.
- **A deletion takes copies only where the catalog `takes_deletions`** (*Let my other devices delete songs
  here*, on by default), its stamp is past `state.joined` and no newer row answers it. A device paired later
  keeps what it held.
- **`take_deletion(recording, before)` removes only copies that arrived before the earlier of the stamp and
  `heard`** (this device's wall when the row came in, since another clock may run a day ahead), so a song
  added again later is never deleted by an older tombstone. A file the trash refuses keeps its row and is not
  retried. A catalog refusing as `Unavailable` leaves the row for the next settle.
- **A deletion takes only a copy the tombstone surely names** (`Recording::surely_names`, the one rule both
  catalogs ask): MBIDs, where both have one, must match; else title, artist and album words must agree (empty
  album only with empty), known lengths within 2 s, and the tombstone must tell the song apart by an album or a
  length, so one with no MBID, album or length deletes nothing. Favourites, listens, playlists, `holds` and the
  follow keep the permissive match: none removes a file.
- **A standing deletion is never lacked**: `wanted`, the `everything` follow and a follow's `fetch_one` (beside
  `deleted_here`) do not bring the song back, nor does *Sync now*.
- **A removal someone else makes keeps the deletion standing until it is made** (the phones'
  `Catalog::deletion_waits`), weighed at every settle. Whatever no longer stands withdraws the waiting copies
  (`withdraw_deletion`): a newer answer, the switch off, a song added by hand or asked back.
- **A song added again answers its deletion.** A look asks `added_by_hand_since` of every standing row; a copy
  added by hand restamps the row as answered and owes it. A copy a sync landed, or added before the deletion
  was heard, does not. A fetch the listener asks for answers too (`Ledger::asked_back`). An answering row
  forgives the catalog's mark (`forgive_deletion`).
- **Only this ledger's own catalog writes the queue.** No peer request, zone command, party or shared-list
  record deletes a song, and a `Change` is sealed under a key a party guest never holds.

### A bookmark travels

- **Keyed by a random `BookmarkKey`, never by place**: two places a moment apart are two bookmarks, and only
  the name changes under a key, since nothing moves a bookmark.
- A look reads `Catalog::bookmarks` (each a `LocalBookmark` with a `LocalBookmarkId` and a `BookmarkBody`):
  a new one is minted a key, a renamed one restamped (last writer wins). A mapped one no longer listed is a
  tombstone only where `Catalog::song_stands`; where the song left this device it is kept, owing nothing.
- **It shows only on a copy as long as the one it was kept in**, within `BOOKMARK_LENGTHS_AGREE_WITHIN`
  (one second: priming and padding move lengths by tens of milliseconds, another master or edit by more). An
  arrival it cannot place waits, shown nowhere, and `settle` offers it again when the revision moves
  (`Catalog::take_bookmark`). Before writing, an unkeyed local bookmark at the same millisecond of the same
  song (left by a cut-off write) is taken back rather than duplicated.
- A catalog that keeps none stores and forwards them; every snapshot carries them, tombstones and unshown
  ones included.

### Snapshots and compaction

- **A snapshot is the merged state plus every change this build could not read** (`Ledger::snapshot_bundles`,
  bundles of at most `BUNDLE_BYTES`). The server cannot tell what a snapshot leaves out, so only the
  compacting device can keep a newer device's changes for a device joining from the snapshot alone. Refused
  ones travel one per bundle, since a build refusing a change refuses its whole bundle.
- The first `settle` after opening reads the `unread` table again, so an upgraded device takes what it once
  skipped. A neighbour's `Changes` carries only what was read.
- A device compacts past `COMPACT_PAST_RECORDS` (512) or `COMPACT_PAST_BYTES` (4 MiB) since the last
  snapshot. Any device's `Compacted` resets every count to the records read past its `through`.
- **Frames** (`Pieces`) are at most `SNAPSHOT_FRAME_SHARE` (half a frame) and `BLOBS_A_FRAME_AT_MOST` parts. A
  one-frame snapshot is one `Compact`, which every server takes. A larger one is staged (`InParts`): `Stage`,
  then `Staged` frames and a `CompactStaged`, swapped in by the server as one.
- **`Stage` is written as a `Compact` through 0 with no parts**, which a server before staging refuses `Stale`
  without ending the session. The link remembers it and the state is kept `Oversized`, not resealed until the
  records since double or a compaction resets them.
- **A full space backs compaction off and keeps the session**: no compaction is asked while an `Append` waits,
  and vice versa (`answer_awaited`), so a `SpaceFull` is the compaction's and the link stays `Connected`. A
  `SpaceFull` answering an `Append` ends the session as `Standing::Refused`.
- Several `Snapshot` frames: every one but the last names the `through` already sent, so a device cut off
  part way reads the whole snapshot again.
- A shared playlist's compaction is staged the same way. An append carries at most `BLOBS_PER_APPEND` bundles.

### The server and the space

- **Owed is cleared by the server's `Appended`, or by a look where there is no server** (`Server::Nowhere`;
  neighbours met later get the whole snapshot). The first start with a server again owes everything
  (`Ledger::through_a_server`).
- **A space swept and made anew is told by its `Incarnation`** (`Ledger::welcomed`). Another incarnation than
  `state.incarnation`, or a head below the cursor, resets the cursor and owes everything
  (`Welcomed::MadeAnew`, `space_made_anew`), and the link fails `Error::SpaceMadeAnew` and is remade.
- **Both sides of the wire keep working across builds**: an older reader refuses a trailing byte, so the server
  writes the incarnation only in the `Welcome` answering a `Hello` at `INCARNATION_VERSION`. A server before
  incarnations refuses that version (`Refusal::Version`); the device says `Hello` at `PROTOCOL_VERSION` and
  remembers it for the run (`server_before_incarnations`).
- A `Welcome` without one keeps the old and judges by head alone. A shared list's `Share` and `View` do the
  same (`shared-playlists.md`).
- **Entering another space forgets the last** (`enter_space`), so everything local is owed again; *regenerate*
  is just a new pairing code.

### Forgetting a device

- **A device is forgotten by a tombstone, last writer wins** (`Change::Forgotten`, tag 5). `forget_device`
  drops its handoff; `devices()` and `handoffs()` leave it out. Snapshots carry the tombstones.
- **A forgotten device that still syncs speaks up**: hearing its own tombstone it restamps its note, which
  outranks it, so only a truly gone device stays off the list. Front ends offer it only for an offline one.

## The seam

- **Playlists shared with other people stand apart from this ledger** (`shared-playlists.md`): a flagged list
  is not offered to it, a mapped one that becomes shared is `released` rather than tombstoned, and
  `Change::Share` (tag 10) tells the listener's own devices the list's code under the pairing key.
- **`Catalog` is what a platform implements**: playlists and saved queries read and written (no undo step;
  removal is `remove_playlist`, one id space), favourites, listens after a mark and remote credits, the resume
  state, whether and how a song is held (`held_as`), sending and landing a song, deletions, bookmarks, answers,
  covers, Lyricsfiles, prints, and a `revision` that moves with any of these. Failures are a logged `Refused`.
  Defaults are "none", so a ledger only records and forwards what a catalog cannot keep.
- The desktop's is the binary's `Catalogued` over the library (`synced.rs`, `answers.rs`, `library.md`'s
  *Bookmarks*); the phones' is `resonate-mobile`'s `sync/` (`mobile.md`). A recording resolves by MBID, else
  folded artist and title words and album with lengths within 2 s. A remote playlist write moves `modified`
  past any undo step's `left_at` and drops those steps (`undo::overtaken`).

### What the library lists and takes

- **Answers** are `Library::answers_to_share` and `take_shared_answer`, read in `(at, id)` order off an index
  each (a look follows every revision, so it reads only what was kept since its mark).

#### A part measured alone is told again

- A study, its peaks and its feel are all listed at `coalesce(measured_alone, studied)` (`LEARNT_AT`, the same
  on a phone). `measured_alone` is stamped where bands or feel are measured alone (`write_band_figures`,
  `write_feel`, `keep_bands`, `keep_feel`) and NULL on a whole study, so `studied` still says when the whole
  study ran.
- One stamp for all three, not one each: a feel measured alone reads the study and peaks again, which costs a
  read and no send (the ledger skips an unchanged encoding). Bumping `studied` instead would make it lie.
- Landing a feel or peaks from another device stamps nothing, so nothing goes back.

#### What lands where

- **Words land only where the recording is held strictly** (same MBID, or lengths known on both sides within
  2 s), as a `lyrics_kept` row, never over words as rich.
- **A study lands only on a copy that is the same file** (`packets`, duration and rate equal to its
  `WholeFile`), holding no study at this `JUDGED_UNDER`, never over one (it would drop a recognition). A verdict
  or lossy guess this build cannot name, another `JUDGED_UNDER` or band layout is settled and written nowhere.
- **A Lyricsfile lands only where the recording is held strictly**, never over a Lyricsfile already kept.
- **A print is asked of a device, not told** (`prints_wanted`, `print_to_share`, `take_shared_print`). It lands
  only on the same file with a current study, on copies with no print or no recognition. **The recognition's
  agreement is weighed again against the receiving row's own name**, so a match that agreed with the sender's
  name can be `Disagrees` here. A print with no recognition leaves the recognition owed.
- **Covers** are `covers_wanted`, `cover_to_share` and `take_shared_cover` (sniffed as an image, landed through
  `land_archive_cover`, so a file's own picture later replaces it).
- **A release travels once an album**, keyed by its first paired track, and only where the album's landing was
  matched exactly (`albums.mbid` and `release_title` set, `pressing_fit` NULL: a closest pressing is a guess
  for this album, not an answer for another's).
- **It lands only through `land_release`'s rules**: on the album holding the recording strictly, else one
  holding any of its release's tracks; an album the listener refused the release for, or whose files or answer
  name another release or release group, is passed over; else it is weighed as a strict search answer
  (`enrich::takes_strictly`) and `rematch_release_tracks` pairs the rows. File titles and numbers are never
  rewritten.
- The phones take and send lyrics, studies, peaks, feel and prints by the same rules, never a release
  (`mobile.md`'s *Answers from other devices*).

### Songs from another device

- **A song lands where a provider's delivery does: the open vault, else the music folder.** With a vault open
  it is kept as a delivery is (`vault_objects.taken_from` = `devices:<recording key>`, a rootless row) and
  grouped as a scan would group its declared tags (`store::album_received_in`). With neither it is refused
  (`SongFiled::Nowhere`); one that does not probe is deleted (`Refused`), never filed to be fetched again.
- **A vaulted sender says what its vault dropped** (`Library::song_tags`); the receiver's `HeldTags::fill` lays
  it under what the file declares, so a third device groups the song as the first did. An unvaulted sender says
  nothing, its file carrying the tags.
- **Audio the vault holds already is the song, whatever it is called**: nothing is inserted, the asked keys are
  noted against that row's path, so a retagged or renamed copy is never refused and fetched again.
- With no vault a song is filed under `organise-layout` like a delivery and that file alone read
  (`filed::landed_beside`, `scan::read_the_landed`), so a batch never walks a root a song. The receiver first
  writes the asked title, artist, album, MBID and the supplied album artist, date and numbers into its tags,
  existing file tags winning, since a phone download may keep its identity only in its catalog.
- Received rows missing an artist or MBID are refilled from `songs_received` on the read and on later scans.
  Receipts keep the sender's original spelling beside the matching keys
  (`RECEIVED_SONGS_KEEP_THEIR_SPELLING`); older ones fall back to folded words.
- **A song filed is held by what was asked for, never landed twice**: `songs_received` keeps each asked key
  against its path, consulted after the MBID and before the tag match, so a sender naming a song otherwise is
  not fetched on every follow. The same bytes standing at the name are the song (`Landed::Standing`), and a
  file of the same audio as a held row (`same_file_held`) is taken away again.
- The read after filing waits out another pass (`SCANS_TRIED_AT_MOST` tries `SCAN_TRIED_AGAIN_AFTER` apart)
  rather than leave the song uncatalogued to be fetched again.
- **A `songs_received` row goes with its file** (placing at a path drops rows noted there; so do the last
  `tracks` row going, and `organise::files_moved` at a destination), so a recording never reads as held by
  another file that lands there.
- Copies such a fetch left are folded by `resonate dedupe`. The phones keep their own `songs_received`
  (`android.md`).
- **A vaulted song is offered onward**: a `.wav.zst` object is sent as the WAVE it decodes to, so the
  receiver's vault keys the same PCM; one that will not open is left out of holdings.

## The service

### Loop and links

- **One thread, one current-thread tokio runtime, two UDP sockets** (`service.rs`): the quinn endpoint
  (client to the server and server to peers) and the beacon socket (`Nearby`); `mdns-sd` adds a thread where
  Bonjour is on. `Syncing` is the one state for the run and the server is a `Link` in it that comes and goes,
  so looks, peers and beacons carry on while the server is away.
- Nothing is polled: the server pushes what other devices append, and the connection keeps alive every 25 s.
- **Unreachable is quiet**: backoff from 5 s doubling to 30 minutes with jitter, logged at debug; a refusal
  waits the longest. **A link resets the backoff only once it moved on** (`moved_on`), so one that connects and
  fails the same way keeps doubling.
- **A record this catalog refuses is not a connection failure** (`Parting::CatalogRefused`): warned, shown as
  `Connecting`, the link remade after backoff, and the cursor stays before the refused record, since a seq is
  passed only after it applies.
- **`Shown` is a snapshot the window and phones read without asking the thread.**
- **A record the server would refuse is never sent.** A handoff is cut to fit; another bundle past
  `LARGEST_RECORD` (256 KiB, the server's default `--record-bytes`) is marked sent with a warning and reaches
  neighbours in the snapshot; `TooLarge` from a smaller-limit server marks the largest bundle of the append
  sent and pushes again, so one large playlist never holds up the rest.
- **An append whose `Appended` was lost is sent again as the same bytes** (`Syncing::unanswered` keeps each
  sealed blob by the digest of its plain encoding), so a server that knows records by digest keeps it once.

### Looks

- A look runs `LOOK_AFTER` (300 ms) after the catalog revision moves (watched every `WATCH_EVERY`, 500 ms,
  unless `Catalog::notifies_moves`, where `CatalogNotifier` wakes the loop), every five minutes regardless
  (`LOOK_ANYWAY_EVERY`), and whenever one falls due (`next_due`). It settles held entries first, then tells
  neighbours and pushes what is owed, one `Append` in flight.
- **Catch-up comes before the first look**, so a joining device adopts before it mints: caught up with the
  server or with a neighbour's whole snapshot. A device that has met nobody does not look.
- Idle non-neighbour peer connections are closed after `IDLE_PEER_FOR` (120 s).

### Dialling the server

- **The server never holds the loop.** Resolving, connecting, opening the stream and the `Welcome` each get
  `SERVER_ANSWERS_WITHIN` (15 s), and every frame goes through a writer task (`Link::say`), so a server that
  stops reading stalls nothing.
- **Names are resolved once on a thread of their own** (`looked_up`). `crates/resonate-sync/clippy.toml`
  refuses tokio's `lookup_host`, whose blocking thread the runtime waits for on drop, which held a phone's next
  engine shut for the ten seconds a dead resolver takes.
- **Every resolved address is a route.** IPv4 first for QUIC, the resolver's order for a web socket;
  `first_answering` starts the next beside a silent one after `NEXT_ROUTE_AFTER` (1 s). TLS checks the host as
  written in the setting, never the address. Shared playlists and parties dial the same way.
- **`Settings::server`** is `Hosted` (`HOSTED_SERVER`, `wss://resonate.tecnio.dev/`, through Cloudflare
  Tunnel; the default on every front end, and the host also serving the hifi gateway, `server.md`), `At`
  another (`sync-server`; blank is the hosted one) or `Nowhere` (`sync-nearby-only`, off by default): nothing
  is dialled and devices meet only as *Nearby* says.
- `sync-server-certificate` adds a PEM to the system and built-in roots (a private CA, the tests);
  `check_trusted_certificate` refuses a file with no certificate before the phones keep one.
- **Android keeps syncing with the app closed** by a job every 15 minutes (`android.md`). It never forces, so
  a background wake forgives no deletion.
- **Force** (`Sync::force`, *Sync now*) resets the backoff, redials the server, clears dial and follow
  throttles, dials every device heard, tells neighbours the whole snapshot again, looks at once and clears
  deleted-from-app marks (below).

### What is held, and what stays off

- **A song deleted by hand is not held.** `Catalog::holds` is false for a row whose file is gone (a phone's
  only on `NotFound`; a refused or unreachable or hidden document is held), so a follow or force fetches it.
- **The desktop weighs every row the recording resolves to, hidden ones too** (`Library::holds_recording`):
  held where its file or vault object stands, or it sits on an absent remembered volume, so a hidden favourite,
  a vaulted song whose original was deleted and a song on an unplugged drive are never fetched again.
- **`Ledger::wanted` therefore asks `holds` of every followed and favoured entry**, never trusting `here`.
- **A song deleted from the app stays off that device.** The app's own delete records a per-device,
  never-synced mark (`songs_deleted`) of the row's keys and every key `songs_received` noted against its file
  (`synced::keys_deleted_with`). *Delete from every device* is the separate ledger tombstone.
- **The mark is written before the first file goes** (a follow meanwhile would fetch it back), and **a file the
  trash kept is not marked** (`deleted::settle` takes back its keys). The phones write it in the delete's own
  transaction.
- **A mark cannot be forgiven while the removal runs** (`removal_marks`), and `fetch_one` weighs it again once
  claimed, so a follow that listed the song before it was marked does not land it.
- Folding a numbered or identical copy into its twin marks nothing (`Why::Folded`, `fold_into`,
  `fold_rows_naming_one_file`), nor does a phone row whose document opens again, nor a file found gone.
- **The one rule is `ledger::lacked`**, used by `wanted` and the `everything` follow: a marked song is never
  lacked; a marked song that is held again has its mark forgiven. *Sync now* clears every mark
  (`forget_refusals`, `forgive_deletions`) and an asked `Command::Fetch` ignores it. The seam is
  `Catalog::deleted_here`, `forgive_deletion`, `forgive_deletions`.

### Transfers and asked fetches

- `Shown.transfers` keeps at most `TRANSFERS_SHOWN_AT_MOST` (200) rows, one per song per device
  (`Transfer::names`). A follow lists every song it will fetch as `Waiting` at once; `Shown::waiting` and
  `Shown::downloading` count queued and moving.
- **An asked fetch leaves `Waiting` once its device goes unreached** (a failed dial or punch, or no answer for
  `UNREACHED_AFTER`); a follow's fetches wait for the device to come back.
- **An asked fetch answers each song, and its wait is bounded.** `Sync::ask_to_fetch` returns one
  `FetchOutcome` per song (`Arrived`, `AlreadyHeld`, `Claimed` by another transfer, `Unreachable`, `Failed`,
  `Unanswered`), giving up on a silent batch after `UNREACHED_AFTER` plus `A_SONG_TAKES_AT_MOST` (20 min),
  then that long per further song. The CLI's `sync --fetch` asks in batches of `FETCHED_AT_A_TIME`.

## The desktop continues a handoff

- **A handoff names the queue, the row playing and the time into it** (`Handoff::{rows, at, position}`). The
  desktop (`continuing`, `resonate sync --handoff`) resolves the rows from `at`, loads them autoplaying and
  sends `Command::Seek`; a failed seek plays from the start. The phones use `Command::Resume`
  (`continue_from`), resolving each row by name or by the key a received file was noted under.
- **`at` is the first row the catalog can name at or after the playhead**, and `position` rides only when that
  row is the one playing.
- **A handoff is chosen by its device's id, never its name.** A name two devices carry is
  `Error::AmbiguousDevice` on the command line; `--from` is accepted only beside `--fetch`.
- **It is cut from the play order, at most `HANDED_OFF_AT_MOST` (500) rows around the playhead**
  (`Resumed::window_around`).
- **It fits one record** (`fits_one_record`; cut by `Resumed::fitted`, which always keeps the row at `at` and
  the position). The digest deciding whether to stamp again is taken before the cut.
- **A cleared queue withdraws its handoff** by stamping an empty one (`Resumed::default`, `hands_off_a_queue`),
  which outranks the old note and which `Sync::handoffs` leaves out, as every earlier build did. A device that
  never handed off tells nothing.

## One device drives another's zones

A handoff moves the song once; driving leaves it where it plays. `remote.rs` holds the vocabulary, and both
halves ride the peer path only (direct, punched or relayed QUIC), so the server never carries or reads a
command or mirror.

### The requests

- `ToPeer::Control` (tag 8: a `ZoneId` and a `RemoteCommand`: play, pause, toggle, next, previous, seek,
  volume, move, remove, jump; rows count from 0 in play order) is answered `FromPeer::Controlled` (tag 13:
  `Done`, `Untrusted`, `Uncontrollable`, `NoSuchZone`, `NoSuchRow`, `Failed`; a later byte reads as
  `Unanswered`).
- `ToPeer::Watch` (tag 9) is answered by `FromPeer::Zones` frames (tag 14: at most `ZONES_MIRRORED_AT_MOST`
  `RemoteZone`s, each with a window of at most `ROWS_MIRRORED_AT_MOST` rows chosen by
  `Resumed::window_around`) until the asker stops reading, or one refusal.
- A build that does not know a request or command kind drops the stream, which reads as `Unanswered`.

### An edit by row names the queue it was aimed at

- A `Move`, `Remove` or `Jump` leaves `Sync::control` with the revision of the mirror it was drawn from, as tag
  13 (`ToPeer::Control`); watching asks `Revisions::Carried` (tag 12, answered by tag 19, each zone with its
  `queue_revision`).
- The driven side calls `control_if_the_queue_is_still` (`request_if_the_queue_is_still`, waiting
  `AN_EDIT_BY_ROW_ANSWERED_WITHIN`); a queue edited there since is `QueueMoved`, told on the wire as
  `NoSuchRow` so no phone needs a new answer.
- **Older builds keep working both ways**: a watch that hears nothing retries with tag 9 and sends tag 8,
  unguarded as before.
- **The revision is the one the front end drew** (`Sync::ask_to_control`'s `drawn`; `RemoteZone::queue_revision`
  threaded through the window, the phones' `sync_control` and `resonate sync --control`), so a mirror landing
  between a draw and a press cannot let a stale *Remove* through.

### The mirror

- **Pushed, not polled.** The watched device looks every `MIRROR_LOOKED_AT_EVERY` (250 ms, 1 s paused) and
  sends only where the zones moved otherwise than by playing on (`told_alike`) or after
  `MIRROR_TOLD_AGAIN_AFTER` (5 s). The watcher plays the position on itself (`Mirror::position_of`).
- A watch hearing nothing for `MIRROR_GOES_STALE_AFTER` ends.
- **Lease and freshness are separate.** The lease (`Sync::watch`, ending `WATCH_LAPSES_AFTER` after the last
  call) is the viewer still looking. A mirror unheard for `MIRROR_EXPIRES_AFTER` (twice the telling interval)
  or whose watch ended while leased is `Watched::Expired`: still shown, its place stopped where it stood, and
  **every front end takes no command from it**.
- The watcher reads through a `FrameReader`, which keeps a begun frame across its poll deadline; a plain
  `read_frame` under `timeout` loses consumed bytes and reads the rest as a length.

### Seam, trust and the service

- **The seam is `Controlled`** (`zones`, `control`, `control_if_the_queue_is_still`), given to a running
  `Sync` by `control_with(controlled, trust)`. A device given none answers `Uncontrollable` (so does a
  `resonate sync` run holding `sync.lock`).
- **Trust is one `RemoteTrust` per device** (`Everything` default, `Transport`: all but move and remove,
  `Nothing`: no command and no mirror). The controlled device decides, so the other build cannot widen it. The
  connection is already mutual TLS against the space's key, so trust is about the listener's other devices.
- `Sync::control` waits at most `DIAL_WITHIN` plus `CONTROL_ANSWERED_WITHIN`.
- **A command is sent only while its answer can still be heard**: work waiting for its device (`Unsent`) drops
  it once `DIAL_WITHIN` has passed or the asker stopped waiting, so a device back later is never told it. A
  waiting watch lapses the same way.
- **`resonate-driven` (core, engine, `resonate-sync`) holds `Driven`**, the `Controlled` over a `Zones` (or one
  `Player` for headless `play`), since `resonate-sync` may not see the engine. Row names come from `RowNames`
  (`ByTheirTags` over `Player::media`, never a probe on the sync thread). A row past the queue is `NoSuchRow`
  before anything is sent. `crates/resonate-driven/tests/engine.rs` holds it over a real engine and two
  `Sync`s on loopback.

### Front ends

- **The setting is `sync-control`** (`everything`, `transport`, `nothing`), part of the `Arrangement`.
  `RemoteTrust::label`, `meaning` and `remote_trust_title` are the words, worded alike on every front end (the
  phones say them through their `driving` area). Absent or unreadable means `Everything`.
- **CLI**: `resonate sync --control <DEVICE>` prints what it plays and drives it with `--press`, `--seek`,
  `--set-volume`, `--jump`, `--remove`, `--move ROW --to ROW` (rows from 1). It needs `sync.lock`, so it runs
  where no window syncs.
- **Window**: the Device sync pane (`views/settings/sync.rs`) has *Drive* on an online device, drawing zones,
  a seek rail and the mirrored rows. An expired mirror is drawn with greyed marks, no rail and dead rows
  (`QUIET_READS_HELD` keeps the sidebar card a while, `ui.md`). Redraws run only while the page is drawn.
  *Stop driving* stays on the row whatever its standing.
- **Phones** drive through `sync/driving.rs` (`sync_watch`, `sync_control`, `sync_unwatch`); `sync_control`
  takes the sync lock only to ask (`AskedToControl::answer` waits outside it), so a status poll never waits
  behind a command.

#### A phone is driven too

- `sync_start` gives its `Sync` `MobilePlayer::driven`: `Driven` over the boundary's `Zones`, rows named by
  `NamedByTheCatalog` (kept per URI until the catalog revision moves), so a whole-library queue costs SQLite
  once a change. Every zone answers, not only the shown one.
- **Sound a phone did not ask for takes what a press would have**: Android asks audio focus and pauses zones
  where refused; iOS activates the session (`SessionAsked`).
- A phone on a metered network with mobile data off refuses the connection; a suspended iPhone answers nothing.

### Deletions from other devices

- **`sync-deletions-from-others`** (*Let my other devices delete songs here*, on by default everywhere) is
  `Catalogued::takes_deletions`, part of the `Arrangement`, or `SyncConfig.takes_deletions`. Off, another
  device's deletion is only recorded.

## The desktop follows its settings

- **The settings file is the one way to reconfigure.** `sync::start` returns a `Syncing` over a `Service` and
  a watcher (`resonate-sync-settings`) that reads the file every `SETTINGS_LOOKED_AT_EVERY` (2 s), **only once
  its stamp has held still for one more look** (`Settling`), since a file written in place is empty between
  truncation and write and would name no key. A file that will not read leaves what runs as it is.
- An `Arrangement` (on, code, server, certificate, name, songs, ...) is compared; only a difference restarts.
- **A restart ends the run it replaces rather than waiting for its clones to drop** (`Seat::emptied`, then
  `sync.lock` released), and **a leave is final** (`Seat::left`), so a watcher midway through a start lets its
  fresh run go.
- A key minted at start is written into the start's config as well as the file, so reading it back is no change.
- **A start that did not begin is tried again** (`Start::{Busy, Failed}`, `Arranged::awaiting`): after 2 s,
  doubling to 30 s. So a closed window hands syncing to a still-running `resonate play` within half a minute,
  and an unready data folder recovers on its own.
- So the pane, `resonate sync --join` or `--leave` from another process and a hand edit take effect within
  seconds; *New code* (clears `sync-key`) joins a new space at once.
- **The window's seam never goes absent**: `Service` answers `SyncStanding::Waiting` while nothing runs. It
  also serves headless `resonate play` with a catalog.

## Peers

### Reaching a device

- **`sync-stun` names a STUN server** (`host` or `host:port`, 3478; blank, the default, asks none, since a
  request names this build and nothing else). `stun::Reflector` wraps the peer socket, so the binding goes out
  of the port peers are dialled on and the answer is taken off before QUIC sees it (STUN's top bits 00 and
  cookie; QUIC's first byte is at least `0x40`). Its address joins every punch's candidates, so a device behind
  a web link still offers its public address.
- **The command loop never waits on STUN.** Punches wait in `Discovery` for one lookup, cached
  `PUBLIC_ADDRESS_KEPT_FOR` (30 s, failures too). The name is resolved on its own thread, never the blocking
  pool (a Stop would wait on a hung `getaddrinfo`), given up after `STUN_NAME_RESOLVED_WITHIN`, with no second
  thread while one hangs.
- **The server introduces, the devices connect.** `Punch` carries the asker's sealed LAN candidates; the asked
  device gets them and the observed address, dials them and punches back; both dial every candidate at once and
  the first wins.
- **A `Punched` frame acts only where its sealed candidates open under the space key, name this pair, were
  sealed within `PUNCH_SEALED_WITHIN` of this clock and were not heard before** (`punched_candidates`), so the
  server cannot make a device dial an address of its own choosing or replay one. The observed address joins
  only then. The list opens on a zero byte, which earlier builds refuse, so the two do not punch each other
  (they still meet on a LAN).
- An unlisted device (a new one before its note) is answered from a table capped at
  `STRANGERS_ANSWERED_AT_MOST`; a punch is answered only with no live connection and none answered within
  `PUNCH_ANSWERED_AT_MOST_EVERY`, so two devices never loop. A loopback candidate is offered only where the
  server is on loopback.
- **Every device of a space presents one certificate, and a handshake is verified against the space's key,
  never the certificate** (`PeerIdentity` from the `peer` seed, `SpaceVerifier`, mutual TLS): a device without
  the code cannot finish a handshake.
- **IPv4 and IPv6 alike**: the peer socket is dual stack (`service::peer_socket`), falling back to IPv4. A
  punch offers up to `GLOBAL_ADDRESSES_OFFERED_AT_MOST` IPv6 addresses the interfaces hold.

### The relay

- **A device a direct dial cannot reach is reached through the server's relay, as QUIC**, so fetch, resume and
  the rest run unchanged and the server relays ciphertext it holds no key to.
- `Relay` in the `Reflector` gives each device a synthetic address in `240.82.0.0/16` (never routed); only a
  device the ledger lists or the server reports online is admitted (`Relay::admit`), at most
  `ADDRESSES_AT_MOST`, and a held address is never given to a second.
- The relay address is dialled (`RELAY_DIAL_WITHIN`) only after every direct candidate failed, a song is
  waiting and a server link stands. Datagrams use a bounded queue that drops when full (QUIC reads loss and
  slows). A device sends `Relaying` after each `Welcome`, and the server relays only to one that did.
- `Settings::relay_only` is the tests' way to force it.
- **A listening party reuses this under the party's key** (`party.md`'s *A song the guest holds no copy of*):
  its own endpoint, certificate from the party key's `peer` seed (`PeerIdentity::of_seed`), never a pairing's
  key, ledger or catalog.

### Fetching songs

- **Songs move only when asked or as chosen**: `fetch` (CLI, playlist menu, phone), or `sync-songs`
  (`favourites`, `playlists` marked *Keep its songs here*, `everything`) when a device arrives, at most every
  30 min per device.
- **Followed again `FOLLOW_AGAIN_AFTER` after records arrive**, since a device meeting another asks before its
  favourites have come. Only another device's blobs count, never the echo of this device's own append. A follow
  asks what is wanted before listing holdings; `everything` runs at most every 10 s.
- **One follow per device at a time** (`following`, `follow_owed`). **One transfer per song at a time**
  (`Claims` over `key` and `named_key`, so two spellings claim each other), and it **asks `Catalog::holds`
  again once claimed** (on a phone a second landing made `Name (1)`). One passed over because another held it
  is asked again if that one lets go unheld (`Event::Unclaimed`). `merge::one_recording_a_song` keeps one
  recording a song.
- Only whole-file songs are offered. A transfer is staged under `sync-staging` and the catalog lands it once
  whole.
- **One broken song never holds the others up**: every wait gives up after `A_FETCH_GOES_QUIET_AFTER`
  (holdings after `A_LISTING_GOES_QUIET_AFTER`).
- **A `Sending` past `LARGEST_SONG_FETCHED` (4 GiB) is `Error::SongTooLarge`** before a byte is staged, so a
  paired device cannot fill the disc.
- **A partial resumes only from the revision of the file it began as.** The `.from` note is
  `device size revision`; another device, no revision or a shorter size starts over. A `Revision` is SHA-256
  of size, the first and last 64 KiB and sampled windows (the whole file up to 192 KiB): from bytes alone
  (a phone's document has no trustworthy mtime) and not the whole file (a 4 GiB read would outlast the quiet
  timeout). A same-size edit touching none of the samples is not told apart.
- The fetch carries the revision (tag 16) and the sender answers from where it resumes, or zero where the
  file changed (tag 22). Once whole the staged file must read as the announced revision, else
  `Error::SongUnlikeItsRevision`, so a file changed while sent never lands spliced.
- An older build drops tag 16, so the song is asked again with tag 1 from zero, staged with no note and never
  resumed.
- A partial is synced before an interrupted fetch returns; `.part` and `.from` untouched for
  `A_PARTIAL_IS_SWEPT_AFTER` are swept at start.
- **A song the catalog refused waits `A_FAILED_SONG_WAITS` before a follow asks again, across restarts** (the
  ledger's `refusals`, as iOS restarts at every foreground). An asked fetch tries at once; *Sync now* forgets
  all. **A fetch cut off by the network is no verdict on the song**: the run stops, sends `Event::CutShort`
  and the next meeting follows at once.

### Covers, Lyricsfiles, prints

- **Each is asked of every standing connection, at most every 30 min a device**, and crosses end to end,
  never kept on the server (`ask_for_covers`, `ask_for_lyricsfiles`, `ask_for_prints`; *Sync now* resets).
- **Lyricsfiles and prints walk the list** (`lyricsfiles_skipped`, `prints_skipped`, reset by a short answer),
  since far more rows lack them than lack a picture.
- The phones neither ask nor answer covers or Lyricsfiles, but do prints.

### Lookups and MusicBrainz

- **A lookup is asked of a device, and kept answers travel device to device** (`consulted.rs`,
  `musicbrainz.md`), through `Consultable`. Payloads are opaque bytes, since this crate may not see the
  library's vocabulary.
- `ToPeer::Consult` (at most `LARGEST_CONSULTATION`) is answered `Consulted` (at most `LARGEST_CONSULTED`) or
  `Unconsulted` (also from a device with no seam or transfers off), bounded by `CONSULT_ANSWERED_WITHIN`.
  **An answer carries when it was learnt** (tags 15 and 21); an older build drops tag 15, so the asker asks
  again with tag 10 and reads no date.
- `ToPeer::Kept` pulls kept answers on meeting and on a punched or relayed connection, paced per device, in
  pages (`KEPT_PAGES_A_MEETING`). The mark is the asked device's own `seq`, and the sender leaves out what it
  took from the asker. Nothing goes through the server.
- **A copy of MusicBrainz between devices** goes by `ToPeer::Export` (copy or amendments, offset held) answered `Exporting` and
  bytes, or `Missing` (`musicbrainz.md`'s *A copy handed to another device*). The asker may decline it
  (`ExportDeclined::{NotNewer, NoRoom}`), call it off (removing part and note) or resume it from a note
  (`device size sequence dump`). Partials are synced however a transfer ends. One unreached lapses as `Failed`,
  so a gone device never holds its asker.

### Arrivals and metered networks

- **`Sync::when_a_device_arrives`** is called from the sync thread where a device was not online, or newly
  nearby. The callback must not block or wait on that thread. The phones wake the MusicBrainz keeper with it,
  and the desktop opens its copy before sync starts.
- **The phones send and fetch songs only on an unmetered network** unless mobile data is allowed
  (`allow_transfers`): incoming peers are refused, a run stops before its next song, and covers, Lyricsfiles
  and prints are neither asked nor answered. A standing connection stays open for records, but mirror streams
  stop and commands read as `Unanswered`.

## Nearby

The server is the way across networks; on one network devices find each other (`nearby.rs`), so a listener with
no server still syncs at home. Broadcast and Bonjour carry the same sealed beacon.

### Sealing and replay

- **A beacon is sealed like a record**: a datagram is `RSN2` then the sealed `SentBeacon`, sealed afresh per
  address; a Bonjour record is `RSN3` then the sealed one, in base32 (`key::in_symbols`, no check letters, so
  the fullest record fits one TXT string, which hex did not), resealed when the beacon moves or after
  `RECORD_RESEALED_EVERY`. Only a device of the code opens either.
- **Heard only lately sealed, a datagram only once** (`heard_in`: `BEACON_SENT_WITHIN`,
  `BEACONS_HEARD_AT_MOST`), checked before anything is noted or dialled, so a replay with a forged source makes
  no device send to it.
- **A Bonjour record resolved again dials only the addresses the sealed beacon names** (`beacon_recorded`,
  `record_resolved`, `records_resolved`), so replayed advertisements make it dial chosen addresses at most once.
- Builds before `RSN2`/`RSN3` open none of the new shapes; such pairs meet through the server.

### Addresses and announcing

- A beacon names the QUIC port and at most `ADDRESSES_BEACONED_AT_MOST` IPv4 and
  `IPV6_ADDRESSES_BEACONED_AT_MOST` IPv6 addresses of up, real interfaces, **ranked before the cap**
  (`ranked_addresses`): the default route's first, then those not named like a bridge, tunnel or VM
  (`is_virtual_interface`), so a LAN address survives any number of virtual ones. A link-local address is never
  named. Punch candidates use the same ranking.
- **Broadcast** goes every `BEACON_EVERY` to `NEARBY_GROUP` (239.255.41.73), broadcast and over IPv6
  `NEARBY_GROUP_V6`, port `NEARBY_PORT` (41734). IPv6 has its own socket, joined on every interface with an
  IPv6 address and followed as they change (`Memberships::follow`), so Wi-Fi coming up later is heard. A
  link-local peer is dialled with its scope. Where the port is taken the socket binds anywhere and still sends.
  **An unmet device answers by unicast**, so one that cannot hear multicast is still found.
- **Bonjour** (`mdns-sd`) advertises `_resonate-sync._udp` under a random name with TXT key `b`, and browses
  the same type. It is withdrawn while transfers are off.
- **An iPhone announces through Apple's Bonjour**: multicast from an app's own sockets needs an entitlement.
  iOS runs `Nearby::told_by_the_platform()`; Swift's `NearbyDevices` advertises `Sync::nearby_record` and feeds
  what it finds to `Sync::nearby_heard` every 5 s. Linux and Android run `Nearby::on_the_network()`; Android
  holds a `MulticastLock` while sync runs.

### Meeting and telling

- **The lower `DeviceId` dials at once, the higher after `DIAL_BACK_AFTER`**, so a device only one side can
  hear is still met. Every heard address is dialled; failures retry from `FIRST_REDIAL` doubling to
  `LAST_REDIAL` while heard within `HEARD_FOR`. Nothing happens while transfers are off.
- **A dial is mutual TLS, then `Meet`**: the certificate names the space, not the device. Both sides send their
  whole `Ledger::snapshot` as `Changes { whole }`. A punched connection does not meet or carry records.
- **Two that dial at once keep one connection, the lower id's** (`the_connection_kept`); a relayed one beside a
  direct one is closed. **This settles a race only**: a connection met `DIALS_CROSS_WITHIN` or longer ago is
  replaced whoever dialled, since an iPhone rebuilds sync at each foreground without closing, and holding to
  orientation refused it until the dead one went silent (`PEER_SILENT_FOR`).
- **After every look, what is owed goes to each neighbour**, less what it was already told on the connection.
  `owed` is cleared only by the server's `Appended`. Nothing is relayed between neighbours.
- **A tell counts only once answered `Taken`.** A failed tell on a standing connection replays the whole
  snapshot after `FIRST_RETELL` doubling to `LAST_RETELL`, since with no server the look already marked it sent.
  One refused `Oversized` is not retried.
- **Tests**: `faults.rs` (the dev-only `faults` feature) records and fails tells. `tests/nearby.rs` pairs
  devices over loopback, IPv6 and real Bonjour; a case lacking a LAN interface, IPv6 loopback or delivered
  multicast prints `skipped:`, which `RESONATE_SYNC_NEARBY_TESTS=required` makes a failure.
