---
paths:
  - "crates/resonate-musicbrainz/**"
  - "crates/resonate/src/musicbrainz.rs"
  - "crates/resonate/src/online.rs"
  - "crates/resonate-mobile/src/enrichment.rs"
  - "crates/resonate-mobile/src/internet.rs"
  - "crates/resonate-mobile/src/sync/consulted.rs"
  - "fuzz/fuzz_targets/musicbrainz.rs"
  - "fuzz/fuzz_targets/replication.rs"
---

# MusicBrainz kept here, asked of a device, and the answers kept

`resonate-musicbrainz` sits between the library's `Reference` seam and `resonate-online`. It reaches core and
`resonate-library`, with `resonate-fetch` and `ureq` only under its `download` feature (on with the binary's
`online`). Only the binary and `resonate-mobile` reach it (the layering job holds both).

## The order a lookup is answered in

**Kept, mirror, a device, the network** (`Layered` implements `Reference`). A MusicBrainz method is turned into
an `Asked`, then tried against the kept answers, the mirror (`Mirrored`, swapped live), the `Peers` devices and
last `Online`.

- **A miss falls through every layer.** An empty answer from the mirror or a device is no verdict: the export
  is up to a month old and MusicBrainz's own search is fuzzier. A later layer's answer is kept.
- **A local failure is logged and passed over**, never a library error, so only network errors steer a pass.
- **Only MusicBrainz methods are layered.** Covers, portraits, lyrics, `streamed_at`, `*_linked`, `share_file`
  and `artist_at` are `Online`'s or `Ok(None)`.
- **The binary composes it in `online::reference`**. With `online` off the reference is the layers alone, and
  only where a mirror is held, else `None`, so `online = false` still sends nothing and `enrich` says
  `OnlineOff`. The phones wrap their `Online` with `Asking::layered_by`.
- **On the phones the type forces the layers.** `Services.online` is an `Internet` with no MusicBrainz method,
  so asking the internet past the copy does not compile. Lookups go to `MobilePlayer::lookups`. The peers are
  one `Consulting`, so a silent device is passed over by the next lookup too.
- **A phone's pass goes on without the network where it holds a copy.** A metered or unreachable network leaves
  the item unstamped and due, and the pass ends `Metered` or `Unreachable` keeping its mark. A network found
  unreachable is not asked again in that pass, so each miss does not wait out a timeout. Covers and lyrics wait.
  Without a copy, either ends the pass at once. `refresh_one` still needs the network, since it forgets the match
  first. *Online* off refuses every phone lookup, the copy's too.
- **The look for new releases passes over the layers** (`musicbrainz_itself`, a bare `Online` on the background
  client), since a kept or exported answer is what was already known. The phones do the same (`library.md`'s and
  `mobile.md`'s *New releases*).

## The vocabulary on the wire

- **`Asked` and `Answer` are hand-encoded, version byte first** (`asked.rs` over `wire.rs`), one encoding for the
  kept store, peer payloads and mirror documents. `Asked::key` folds searched text, so `ÉCHOES ` and `echoes`
  share a key.
- **A list reserves at most `ITEMS_RESERVED_AT_MOST` items ahead**, so a device's claimed count cannot reserve
  gigabytes.
- **An answer must answer what it names** (`Asked::is_answered_by`): an id lookup carries that id, an ISRC's
  recordings list the code, a search is of its kind. So a device cannot poison a key.

## Kept answers

- **`Kept` keeps every non-miss answer** in `kept.sqlite` (the data folder's `musicbrainz/`; the phones' sync
  folder), zstd-packed under its key with `at`, a `seq` and `came_from`.
- **A `seq` never goes back.** It comes from the counter row `numbered`, not `max(seq)`, so a sweep of the newest
  answer cannot reissue a number under a mark a device has passed. A mark past `A_MARK_NO_DEVICE_REACHES`
  moves nothing.
- **A lookup by id is answered by its own answer alone.** A thinner copy inside an ISRC answer or a list (fewer
  includes) would land a single as the album or drop labels and links, so no inner entity is indexed.
- **An answer is fresh for `KEPT_FRESH_FOR` (30 days).** Older ones are deleted at open and never taken from a
  device. A miss is never kept.
- **A stamp is never later than now**, told or stored, else a device with a fast clock would pin an answer past
  its month.
- **The schema is `V1` plus `MIGRATIONS`** counted by `user_version`. Shipped steps are pinned by a text hash in
  `kept/released.rs` (`release.md`), since a count would not see an edited step. A later build's store is
  `Error::KeptVersion`.

## The mirror

The mirror is built from the full export (`mbdump.tar.bz2` and `mbdump-derived.tar.bz2`), streamed by
`mirror::import` through a block-parallel bzip2 and `tar`. It is a cache rebuilt from the dump, not stored data:
a file of another `FORMAT` is `MirrorFormat` and serves nothing until the next build. No migration is owed.

### Reading the export safely

- **Columns follow `CreateTables.sql` at schema sequence `SCHEMA_THE_COLUMNS_FOLLOW`.** Another or no sequence
  is refused (`DumpSchema`, `DumpPart`), so a moved column is never read into the wrong field. The two archives
  must share a `REPLICATION_SEQUENCE` (`ArchivesApart`).
- **A table read must be one regular file seen once** (`EntryNotAFile`, `EntryTwice`), so a link is no empty
  table.
- **A cut table is refused, never half kept**: a short row is `Columns`, a last row with no line end `CutRow`, a
  row past `ROW_LONGEST_BYTES` `RowTooLong`, a missing table `MissingTable`. Unread entries are drained
  checking the cancel.
- **COPY text** (`\N`, octal and hex escapes) is bound straight into the insert; `INTEGER` columns as numbers
  where they read as one.

### Building

- **Every read of the staging is in order, never random.** A random read per track was fine in the page cache
  and fell from 3 700 to 500 releases a second without it, which is a day of build. So staging indexes cover
  their readers' columns, kinds are walked `ORDER BY id`, and tracks are merged with their recordings into
  `placed_tracks` (`placed_with_their_recordings`).
- **Documents are built on every core but one and kept in id order** (`built_by_a_builder`), so ordinals, blocks
  and dictionaries equal a serial build's. Ids are walked as held (`last_of_a_chunk`), so a sparse id costs
  nothing. An id over `u32` is `IdOutOfRange`, and a list past memory `IdsPastMemory`, never an abort.
- **One document per entity** (`ReleaseDoc`, `Recording`, `GroupDoc`, `ArtistDoc`), mirroring the online
  client's mapping so a local answer reads as the network's.
- **A sort runs on the cores** (`PRAGMA threads`).
- **Each build is digest-pinned** on a generated export, so a change to a document is deliberate.

### The copy

- **Documents are packed into zstd blocks** (`BLOCK_BYTES`, a dictionary per kind digested once), addressed by
  the first document's ordinal. `BLOCKS_PACKED_AT` is level 3: measured 2.5% larger than 9 and three times
  faster, and any level unpacks alike. The full copy is about 10.6 GB, inside `ROOM_A_COPY_TAKES`
  (`mobile.md`).
- **Indexes lead to an ordinal**: MBID, ISRC, barcode, and contentless `detail=none` FTS5 tables of folded
  words. Release, recording and group words carry a bare-title token (`bare_title_token`), artists one per name.
- **A word row's rowid is the document's weight above its ordinal** (`placed_by_weight`), heaviest lowest, since
  FTS5 answers in rowid order. The weight is the releases, pressings or groups credited. `ordinal_of` masks it
  off, and an old unweighted copy reads as itself, so no `FORMAT` step. Measured: ordering by a joined weight
  took 6-60 ms and grew with every matching row, the rowid 0.01-0.03 ms. An ordinal past `ORDINAL_BITS` is
  `OrdinalPastWeighing`.
- **A lookup by id is one probe and one block**, with the last `BLOCKS_KEPT_UNPACKED` blocks kept and
  `MIRROR_CACHE_KIB` of pages. An artist's release ids are listed once and paged.

### Search (`mirror/search.rs`)

- **Candidates are taken unranked** (`CANDIDATES_WEIGHED`, `SONGS_FOUND_AT_MOST` for songs), heaviest first.
  bm25 is zero for a contentless `detail=none` table, so ranking only cost a row-size read. The amendment tables
  keep content and are asked by rank.
- **Narrowed first**: with the bare-title token (`narrowed_first`), and without only where that finds nothing.
  Only titles alike once bare score 96 or more, so the strict rules take what they took before.
- **Score** is title agreement times `credit_agreement` out of 100: folded-equal is whole, bare-equal 0.96, else
  at most 0.9 of the shared words; a credit agrees by MBID, else name. **Only whole agreement scores 100**, so
  the library's 95 and 100 rules take no more than from MusicBrainz.
- A `Phrase` also holds to duration (`LENGTH_MAY_DIFFER_BY`), release, barcode, catalogue number and year.
  `Words` requires only the title's words.

### Held, staged and swapped

- **A build is never in place.** `held_for_building` takes `musicbrainz.building`; a second is
  `AlreadyBuilding`. The lock file stays, since removing it would let two builds hold two files.
- **Nothing a build makes outlives it.** `swept_beside_the_mirror` removes staging, placement, `.building` and
  offered-snapshot leftovers with their `-journal`/`-wal`/`-shm`; every build sweeps first, as do the window at
  start and `--remove`.
- **A failed or refused build leaves the held copy byte for byte**, still answering.
- **Put in place in an order no failure tears** (`settled`): sync the new files and folder, rename the copy, then
  the tables, remove old amendments last, syncing after each step. A file renamed over another, or removed,
  loses its journals first so a hot journal is never replayed into the new one. Amendments of another export are
  passed over; tables of another are `TablesOfAnotherExport`.
- **A build reports every step** (`Building`, drawn as `MirrorStep`s), is held by `gaming::wait` and can be
  cancelled.

## Fetching the export

- **HTTPS only** (`download::agent`): the checksums come over the same agent as the archives, and a packet's
  query carries the token. Redirects are followed only within the origin asked (`followed`, `Ranged`;
  `providers.md`). MetaBrainz serves its files itself. Only test loopback servers are plain.
- **Downloads resume** (`.part` through `Ranged::opened_from`, under `Held`), wait while the download gate is shut,
  and are checked against `SHA256SUMS` before being renamed and marked `.verified`.
- **A stale or damaged part is retried once from the start**, never left to fail the job for good: a checksum
  failure on a resumed part, a part the answer proves stale, or a `416` on a whole part that fails. A fresh
  whole that fails is refused (`Error::Checksum`).
- **Downloads go once a build lands** (or the copy is turned off), and are kept on a failed or stopped build so
  7.5 GB is not fetched twice. A `--from` folder is left alone.
- **The binary keeps it fresh.** With `musicbrainz-mirror` and `online` on, `keep_fresh` builds where there is no
  copy or one over 30 days (`LOOKED_AT_AGAIN_AFTER`) old that `LATEST` no longer names.
- **A build reads the settings as they stand** (`musicbrainz::current`), not the window's clone, and turning
  Online or the mirror off cancels it (`stop_building`), which is not reported as a failure.
- **The listener's Stop stops that build alone** (`Mirroring::cancel`, `stop_this_build`): the switch stays on, the
  export is written to `stopped`, and it is not retried by itself; a newer export is (`worth_building`). *Build
  it now*, the switch turned on, or a landed build forget it.
- **`resonate musicbrainz`** shows what is held; `--build [--from]`, `--remove`, `--replicate`, `--search`.

## Following the changes

MusicBrainz publishes a replication packet hourly; a copy built with its tables follows them
(`mirror/replicated.rs`, `tables.rs`, `amended.rs`). Packets need the listener's MetaBrainz token, sent in the
query. A 404 is a packet not yet published; 400, 401 or 403 is `TokenRefused`.

- **Packets are untrusted and bounded**: `LARGEST_PACKET` (`PacketTooLarge`), `LARGEST_PACKET_UNPACKED`
  (`PacketInflated`, a bomb), each line `ROW_LONGEST_BYTES`, and JSON no deeper than `JSON_DEEPEST` so brackets
  cannot overflow the stack. The parser is hand-written (no serde in this crate) and fuzzed
  (`fuzz/fuzz_targets/replication.rs`). Only projected tables are kept; `REPLICATION_SEQUENCE` must be the one
  asked (`PacketSequence`) and `SCHEMA_SEQUENCE` the copy's (`PacketSchema`, which waits for the next export).
- **The tables are the build's staging, kept** where `musicbrainz-replication-token` is set
  (`Keeping::TheMirrorAndItsTables`, about 30 GB). Without them nothing can follow (`NoTables`).
- **A change is applied by id, else by every value** (`IS`, so nulls match), and every document it touches is
  rewritten whole by the same builders (`touched_by`, `rewritten`).
- **The copy is never edited; amendments stand beside it** (`AMENDED_FILE`, with their own indexes and gone
  marks). A lookup asks them first and they supersede base documents. A new build removes them.
- **The amendments file is kept only where its `amended_from` row matches the tables' dump and sequence**, else
  relaid, so a half-created file hides nothing. A moved sequence no single row holds is `SequenceUnkept`.
- **A batch of up to `PACKETS_A_BATCH` packets is one `BEGIN IMMEDIATE` transaction** over both files, so a
  failure or cancel applies nothing.
- **`Replicating` reports the standing** (step, packet, applied), and `newest_packet` reads the newest published; a
  missing answer leaves it unknown.
- **One follower thread runs hourly** (`follow_the_changes`, `FOLLOWED_EVERY`) while the mirror, Online and the
  token are on, never during a build or a shut gate. The hold belongs to one follower (`begun_following`), so a
  switch toggled within the minute leaves the successor following.
- **One update runs at a time**, hourly or *Update now* (`UPDATING`). *Stop updating* cancels that run alone; a
  switch off cancels run and follower. *Update now* refuses while building, offline or with no valid token.
  Failures are told by cause.

## A copy handed to another device

- **A device with a copy offers it whole and its amendments as a `VACUUM INTO` snapshot** (`mirror/offered.rs`,
  `Mirror::offered`, `Consultation::offered`). The snapshot is held under `writer::Held` and removed on drop.
- **SQLite writes it through a `nolock` URI**: on macOS a `flock` and SQLite's `fcntl` locks are one lock, so the
  hold made its own snapshot busy.
- **The receiver validates before renaming** (`received_copy`, `received_amendments`) and replaces its copy only
  with a later export (`exported_after`). Phones receive (`mobile.md`); the desktop only offers.
- **`offer-musicbrainz-copy` off withholds only the whole copy**, answered `Missing` like a device holding none.
  Lookups are still answered from it.

## Between devices

- **A consulted device answers from its mirror (a miss is an answer), else its kept answers**, else
  `Unconsulted`.
- **An answer carries its age** and is kept as told, with `came_from`, never as this device's own, so two
  devices cannot keep a stale answer alive by telling each other. An older build sends no `at`: kept as of now.
- **`Consulting` asks online devices, nearby first**; one answering `Unconsulted` or nothing is passed over for
  `CONSULTED_AGAIN_AFTER`.
- **Kept answers travel device to device** as `sync.md`'s *Peers* says, never through the server.
