---
paths:
  - "crates/resonate-vault/**/*.rs"
  - "crates/resonate-library/src/import.rs"
  - "crates/resonate-library/src/vaulted.rs"
  - "crates/resonate-library/src/supply.rs"
  - "crates/resonate/src/vault.rs"
  - "crates/resonate-ui/src/views/settings/library.rs"
  - "crates/resonate-ui/src/views/settings/tending.rs"
---

# The vault

`resonate-vault` is a managed archive beside the catalog. Import decodes a track, drops every tag and
picture, keeps the smallest bit-exact copy, validates it by reading back and points the catalog row at it.
**The source library is never written**; `tracks.path` keeps naming the original, so rescan and `organise`
are unaffected. It is a leaf beside `resonate-codec` with no SQL; CI's `refuse` keeps gpui, engine, library
and `ureq` out of its tree.

## What it promises

- **Bit-exact or nothing.** Every object is read back through the player's decoder and compared by PCM MD5
  (`Refusal::NotValidated`; no frames is `Refusal::Empty`).
- **Never larger than its source.** A re-encode that does not beat the source is discarded. A sheet-cut row
  cannot keep the file (`CutFromAnother`), so it is weighed against its share of it (`NoSmaller`).
  **Weighing precedes landing**, so concurrent imports of one key never delete what the other's row names.
- **A standing object is taken only where it holds what went in, never by size or head alone.** FLAC and
  packed WAVE are refused by their head first, then decoded whole and compared; a kept object is matched by
  size and then the MD5 in its name. One that fails is landed over, with a warning. The decode runs outside the
  landing lock (which serialises landings), noting the object's size and mtime before and after.
- **A stream that turns rate or channel count is kept as it came** (`codec::Error::FormatChanged`), since a
  FLAC or WAVE header names one shape. `pcm_of` follows turns in the digest, so a copy must turn where the
  source does.
- **A kept object is weighed like an encoded one** (source and staged copy decoded and compared); a failing
  stripped copy is recopied whole.
- **One copy of one thing, and only of one thing.** The key covers the PCM and the sound it is heard as
  (rate, channels, sample word, speaker mask), so one audio in two containers is one object while the same
  samples (digital silence above all) at another shape are objects apart. Covers are keyed by their bytes.
- **Nothing outside the root.** `Vault::inside` guards every read, write and delete
  (`Error::OutsideTheVault`).

## The three forms

`Form::of` reads codec, spec and declared depth before decoding; a size comparison may overrule.

- **`Form::Flac`**: integer PCM up to 24 bits, 8 channels, 96 kHz, via `flacenc`, STREAMINFO and nothing
  else. Encoding stops once the output reaches the source's weight, still hashing the key.
  - **Key named before encoding where possible**: a native FLAC's STREAMINFO MD5, or a unique catalog object
    with the row's sound (`Encoding::KEYED_BY_THE_SOUND`), so a dedup hit costs decodes and no encode.
  - **Narrowed only where nothing goes**: every read decodes at 32 bits and narrows through
    `pcm::Narrowing`; a live dropped bit sends the source to `Wave` at full depth and marks the digest, so a
    foretold key never matches a source holding more than it declared.
- **`Form::Wave`**: what FLAC cannot hold (32-bit float, above 24 bits or 96 kHz), a canonical WAVE packed
  with zstd (`ARCHIVED_AT`). Over `LARGEST_PCM` it is kept instead.
  - **Two passes and no uncompressed copy on disk**: one decode hashes and counts (so a dedup hit is decided
    before staging), a second streams into zstd. Other bytes the second time is `NotValidated`.
  - The pass is a run of zstd frames (`PACKED_FRAME_BYTES`), so any zstd reader sees one stream and a seek
    finds frame starts. It gives up when the output reaches the source's weight, and large files are sampled
    first to skip hopeless ones.
- **`Form::Kept`**: source bytes where re-encoding would lose or cost more: lossy, DSD, over 8 channels, a
  float wider than 32 bits (compared at 64 bits through `Decoder::hear_in_full`), or a re-encode no smaller.
  **Tag containers around the audio go without touching a frame** (`bare::bare`, by the container symphonia
  opened):
  - FLAC, MPEG, ADTS, WavPack, Monkey's Audio, DSF shed ID3, APE and Lyrics3.
  - Chunked containers drop tag chunks and rewrite the size; RF64, BW64 and Wave64 are kept whole.
  - **MP4 and Matroska tags are blanked in place** (same-length `free` boxes, and EBML `Void`s including each
    `TrackEntry` name), so nothing
    indexing the audio moves. **A walk that cannot reach the end blanks nothing**, rather than landing part
    of the tags as stripped.
  - Ogg is rewritten (below). A tag claiming more than the file holds, or leaving no frames, is kept whole.

**Speaker positions are kept** (`Form::placing`): a source FLAC's per-count assignment would change goes to
`Wave` with its mask; a mask past what WAVE names is `Kept`. Validation compares positions too.

**Three bounds are flacenc's, not FLAC's** (96 kHz, 24 bits, Rice parameter stopping at 14), so 16-bit rips
re-encode and 24-bit are generally kept and stripped.

## The FLAC writer and reader others use

The vault's encoder is the tree's one FLAC writer, shared with the library's re-compression (`library.md`'s
*Re-compressing a FLAC*). Its own `encode` carries no block, and its output is pinned
(`the_encoders_an_object_is_stamped_for_are_the_ones_this_build_runs`).

- `FlacWriter::over` writes from where the file stands (so a tag may precede), carries given `HeadBlock`s,
  stops at `ceiling` (`outgrew`) and rewrites its header only when not outgrown. `finish_carrying` swaps in
  blocks of the same length (`HeadResized`), since frames already follow.
- `FlacHead::read` reads the blocks and the tags before and after the stream, bounded by `HEAD_BYTES_AT_MOST`
  and `BLOCKS_AT_MOST`, refusing as a `HeadFault`.
- `SampleDigest` hashes as FLAC's MD5 does; `heard_at_depth` decodes a location whole.

Nothing here opens a vault.

## Keys and layout

```
<root>/audio/ab/abcdef…7f.flac
<root>/covers/3c/3cd1…9a.jxl    (pixel-lossless or a JPEG transcode; or .jpg, .png, … where kept as it came)
<root>/staging/<pid>-<n>.<ext>
```

- `VaultKey` is 16 bytes as hex, fanned two deep. FLAC and WAVE: `Sound::keyed` over the PCM MD5 (the digest
  `metaflac` agrees with) and the sound, the mask placed as the form reads it back, so source and object give
  one key. Kept forms and covers: MD5 of the stored bytes.
- Writes go to `staging`, sync, rename, and sync the folder (a failed folder sync after the rename is a
  warning). **A staging file is held by its writer** (`rust-style.md`): open sweeps dead ones, `--prune` also
  takes files not named by a pid. Neither sweep takes a living writer's.
- **The catalog names an object by its place inside the vault**, never the vault's place (`Vault::within`,
  `Vault::at`).
- **A folder is a vault only where it says so** (`.resonate-vault`, or an `audio/` from an older build).
  Anything else is `NotThere`, so an unmounted mount point is never filled on the root filesystem.
  `Vault::make` creates a root only where asked, and the settings pane makes the folder a vault before storing
  the key.
- **Validation runs on the staging file before the rename** and reads the form that lands (a WAVE from its
  `.wav.zst` through `VaultFiles`), so a failed import never touches a dedup hit.

## An object is weighed again when the encoder moves

- `Encoding::OF_THIS_BUILD` names this build's encoders and every `vault_objects` row keeps its own.
  **Bump it by hand whenever what an import writes changes** (new `flacenc`, zstd level, a `Form::of` bound,
  new stripping). The pinned-output test catches an encoder or constant change.
- `--import` re-walks rows whose stamp is behind, except where the source is gone, or the form is kept as is
  and the bump changed nothing for its kind (`sheds_tags_kept`). A dedup hit on an object no row records is
  stamped `Encoding::UNRECORDED`, so it is weighed again.
- **A renewal only replaces with something smaller**, whether under the same key or another
  (`Taking::replacing`), so the vault never grows by a renewal, **unless the standing object does not hold
  the source whole** (narrowed past live bits by an older build, or unreadable), which gives way to the
  larger lossless copy while the source stands. A replaced object waits for `--prune`.
- **Objects from before `KEYED_BY_THE_SOUND` are named by PCM alone and are carried forward, not broken**: a
  renewal lands them under the sound's key; an unrenewable one keeps its name, which `Vault::verify` and
  `reframe` still accept.
- **A refusal is stamped too** (`vault_refused`), dropped when size, mtime or span moves; an unreadable
  source is stamped nothing.

## Covers

- A picture is drawn to lossless JXL at its own layout and depth (an opaque alpha dropped), **validated from
  the staged file** at the declared depth sample for sample.
- **What a first-frame JXL would lose is kept as it came**: ICC profile, animation, float, a side under two
  pixels. **So is a cover no larger than its JXL**.
- **A JPEG is transcoded** (`transcoded::of`, `jxl-encoder`'s `jpeg-reencoding`) where that beats both the
  pixel JXL and the JPEG, **and only once `jxl-oxide` rebuilds the very bytes from the staged file**. The key
  stays the JPEG's MD5, so `verify_cover` hashes the rebuild. It is the default, not a setting: 12 to 23%
  smaller from 300 px.
- **What this `jxl-encoder` cannot round-trip stays a JPEG**: progressive JPEG, and a `COM` segment (rebuilt
  a byte long). The tests pinning these fail once the crate learns either.
- **Neither JXL crate may panic on a cover, since release builds `panic = "abort"`.** `encodable` holds the
  parsed JPEG to what `jxl-encoder` indexes; `transcoded::sealed` appends an MD5 box and an unsealed or
  damaged file is refused before `jxl-jbr` reconstructs (the `transcode` fuzz target, `build.md`).
- **`Vault::picture` answers PNG for a pixel JXL and the JPEG for a transcode**, so no reader sees JXL and
  `resonate-ui` holds no image crate (`dependencies.md`).
- **A cover under its key is a dedup hit only where it still holds the cover handed in** (`standing_cover`),
  else kept again. Decodes are bounded (`decode_cover`, `COVERS_DECODED_AT_ONCE`) and `Drawings` caches PNGs
  up to `DRAWN_BYTES_AT_MOST`.
- **`vault --compact` swaps older builds' JPEG covers for transcodes** (`compact_the_vault_covers`, under the
  `Walk` guard; a preview without `--apply`). Two copies under one key is the only state a stop can leave, and
  both read: albums are pointed at the JXL in one transaction and only then is the JPEG removed. `picture` of
  a missing path answers from the file under its key. The window has no such action.

## What the catalog holds

`tracks.vault_key`/`vault_path`, `albums.cover_key`/`cover_path` with `cover_source` `Vault`, and the
`vault_objects` and `kept_tags` tables; all in `V1` (`library.md`).

### Standing in

- **A vaulted row is still named by its own file; the vault stands in only when bytes are wanted.** Identity
  (location, cuts, plays, resumption) stays `path` plus `span_start`. `Library::stand_in` is a
  `resonate_codec::StandIn` that `Decoder::open`, `open_span`, `probe` and `probe_span` ask first, decoding
  the object whole under a catalog-filled `TagSet` (ReplayGain, lyrics, advisory). An object that will not
  open falls back to the file. `info`, scan and import read the file.
- **What the catalog cannot fill, the import keeps**: fields outside `vaulted::FILLED_FROM_THE_CATALOG` go to
  `kept_tags` and are set back on stand-in.
- **An object stands in at its source's depth, not its container's** (`tracks.vault_bits`), so a study does
  not read a WAVE's padding as a fake.
- `vault_path` is denormalised beside the key so stand-in is one indexed read.

### Keeping rows and objects

- **A vault inside a scanned root is not part of the library** (the walk steps past it).
- **A vaulted row outlives its file; a changed file forgets its object.** Prune, tidy and `remove_root` keep a
  vaulted row whose file is gone, since it may be the only copy. The upsert clears the key where size, mtime
  or span moved. Only `forget_delivered` or a deletion lets it go.
- **`prune_the_vault` (`--prune`)**, under `Walk`, removes objects and covers nothing names, then staging.
  An object's row goes only with its file, and a stray file only once older than `LANDING_GRACE`, since a
  poll lands outside the guard.
- **A row leaves the vault only where its own file is still there** (`release_from_vault`, `--release`).
  `--prune` is the one deleting gesture. Both preview until `--apply`. Release drops its `kept_tags` with the
  vault columns.
- `retag` passes vaulted rows over; **`organise` does not** (the vault is keyed by content).
- **An album holds a cover where either column does** (`cover_print` or `cover_path`). A cover moves into the
  vault once, only where the row still holds the bytes encoded, and `land_archive_cover` and `land_covers`
  skip rows with a `cover_path`. A cover `image` cannot read counts as passed, not fatal.

## Import, checks and passes

- **`Library::import` takes the `Walk` guard**, works costliest first on worker threads, and stops on the
  first vault error.
- **A cancel is heard inside a row** (`Halt` through every decode and copy loop); the staged file goes and
  the row is weighed whole next time.
- **An import yields cores to what plays** (`hold_to`: half while the transport plays).
- **A failing vault ends the import; a failing source is passed over** (`Vault::failed_itself`). A source
  that drops mid-read is neither refused nor stamped; only a decode failing on the bytes is `NotValidated`.
- **`weigh_the_vault` is the one check and mend**, for terminal and window: it reads every object and cover
  back, and with `mending` repacks old WAVEs in frames and points tracks and albums away from what does not
  read. A cancelled weighing never mends.
- **The window's Vault group** (`views/settings/tending.rs`) offers check/mend, prune, release and compact,
  each count first then act on two presses, greyed while another pass runs.

## Reading an object back

- `VaultFiles` is a `MediaProvider` under `SourceId::local()` replacing `LocalFiles`: a `.zst` under the root
  is an `Unpacking` decoded as read, never into memory. A seek back or more than `FAR_AHEAD` forward restarts
  at the target's frame.
- **Every restart reads the opened file, not its path**, so a renewal mid-play leaves the reader on its
  object.
- `Vault::reframe` (`vault --verify --apply`) repacks a pre-frames object. `Vault::offer` sends a `.zst`
  object as the WAVE it unpacks to (`sync.md`).
- The binary registers it wherever it opens a track to play or read; bus, playlists and queue never see an
  object's path.

## What a provider delivers

- `Library::poll` hands a file to `Vault::keep` and a stream to `keep_delivered`, which stages through a
  `take` just past `LARGEST_DELIVERY` (`TooLarge`).
- The poll writes a rootless `tracks` row paired with the wanted release track and records `wants.offered` as
  the vault object's URI (`providers.md`). Landed objects that disagree with the release row's length, or land
  after a listener's file was paired, are left for `--prune`. A poll cancelled mid-keep still records an
  object that landed.
- **`Kept::frames` is what the source decoded to** in every form.

## An Ogg stream's comments are rewritten, and every page after renumbered

Vorbis and Opus tags are header packets of their own, so stripping rewrites structure. `ogg::bare` walks the
header packets and **copies the file as is where the layout is unexpected** (another serial on header pages,
a skipped sequence, over `HEADER_BYTES_AT_MOST`, a header not ending its page). The comment keeps only its
vendor string. Ogg FLAC is the same walk over metadata blocks. New header pages are stamped, and every later
page of that serial is renumbered and re-summed (`Renumbered`), other pages passed verbatim. `kept_whole`
makes it safe: a copy not holding the same audio is recopied whole.
