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

`resonate-vault`: managed archive beside the catalog. Import decodes a track, drops every tag and
picture, keeps the smallest bit-exact copy, validates by reading back, points the catalog row at it.
**The source library is never written** (`the_file_the_vault_read_is_left_exactly_as_it_was`);
`tracks.path` keeps naming the original (rescan sees an untouched source, `organise` keeps filing
it). Leaf beside `resonate-codec`, no SQL; `cargo tree -p resonate-vault` stays free of gpui,
engine, library, `ureq` (CI `refuse`).

## What it promises

- **Bit-exact or nothing.** Every object is read back through the player's decoder, PCM compared by
  MD5. Mismatch: file removed, `Refusal::NotValidated`; no frames: `Refusal::Empty`.
- **Never larger than its source.** A re-encode not beating the source is discarded. A sheet-cut row
  cannot keep the file (`Refusal::CutFromAnother`), so it is weighed against its *share* (file size
  x row frames / file frames); no smaller: `Refusal::NoSmaller`. `Kept::was` is that weight and what
  `was_bytes` counts. **Weighing precedes landing**: `landed_or_standing` weighs the staged object or
  the one under its key and answers `Landing::NoSmaller` without renaming, so concurrent imports of
  one key never delete what the other's row names
  (`imports_of_one_flac_key_racing_land_one_object_and_leave_nothing_staged`, its `_wave_` sibling and
  `dedup_hits_and_renewals_racing_a_sweep_never_lose_the_object_or_trip_the_sweep`: eight threads over
  a barrier, forty rounds, one landing, the rest deduped, nothing left staged). **A standing object is taken only where it holds
  what went in, never on its size or its head alone.** A FLAC or packed WAVE object is first refused
  by its head where that declares another sound (`holds_the_sound`: a FLAC's STREAMINFO,
  `standing::of_a_flac`: rate, channels, frames and the samples' MD5; a packed WAVE's RIFF header,
  `standing::of_a_packed_wave`: rate, channels, frames), then decoded whole at the depth what went in
  was heard at and compared with it through `Heard::held_by`, as validation and `Vault::verify` read
  an object (`holds_every_frame`), so frames damaged behind an intact head are no dedup hit. **The
  decode runs outside the landing lock**, which serialises every landing: `standing_holding` and
  `landed_or_standing` note the object's size and modification time (`Seen`) before deciding and
  read them again after (`landed_or_standing` under the lock), deciding afresh where they moved. A
  landing in between is only ever a verified copy under the same key, so a same-sized swap the stamp
  misses is never an unsound object. `landed_or_standing` decodes only where the outcome hinges on
  it (`Weighing::hinges_on_the_standing`): a renewal smaller than the standing object lands over it
  either way and a copy no smaller than the source either way is refused, so those read the head
  alone. A damaged object costs more than one decode (once where the hit is looked for, again at the
  landing); an intact one, the common case, costs one. A kept object is weighed by its size against
  the staged copy of the same bytes and then the MD5 of the whole standing file against the key its
  name carries (`holds_the_bytes`, the digest `Vault::verify` reads a kept object by, run under the
  landing lock). One that does not hold it is no dedup hit: the import encodes, validates and lands
  over it (warned) (`an_object_under_the_key_that_holds_something_else_is_not_taken_for_it`,
  `a_flac_object_damaged_behind_an_intact_head_gives_way_to_the_verified_copy_of_a_second_import`,
  which damages it under a WAVE source's import and again under a FLAC source's foretold key,
  `a_packed_wave_damaged_behind_an_intact_head_gives_way_to_the_verified_copy_of_a_second_import`,
  `a_kept_object_damaged_to_the_same_length_gives_way_to_the_verified_copy_of_a_second_import`; each
  leaves an intact object a dedup hit, unwritten).
- **A stream that turns rate or channel count is kept as it came.** FLAC's STREAMINFO and a WAVE's
  `fmt ` name one shape, so `flac::encode` and `wave::tally` read without following format changes
  and a turn is `codec::Error::FormatChanged`; `Vault::keep` answers it by taking the source again
  as `Form::Kept` (`keep_as` forced), whatever `Form::of` chose, so a chained Ogg FLAC or Vorbis lands
  with its tags shed. A cut row is then `Refusal::CutFromAnother`, as any kept form. `pcm_of`, which
  weighs source and stripped copy alike, follows turns and folds a mark of each new shape into the
  digest (`Digest::turned`; a stream that never turns hashes as before, so stored keys hold), so
  the copy must turn where the source does
  (`a_chained_ogg_vorbis_is_kept_with_every_link_it_decodes_to`,
  `a_lossless_stream_that_turns_is_kept_as_it_came_where_one_flac_cannot_hold_it`).
- **A kept object is weighed like an encoded one**: `kept_whole` decodes source and staged copy
  through the same `pcm_of`, refuses differing digests; a failing stripped copy is recopied whole.
  `bare` rewrites a FLAC's metadata only if its walk reached the last block, else copies as is.
- **One copy of one thing, and only of one thing.** Key = MD5 over the decoded PCM's MD5 and the
  sound it is heard as (`key::Sound`: rate, channel count, sample word, speaker mask), so one audio
  in two containers is one object while the same samples at another rate, count, word or placing
  (digital silence above all) are objects apart
  (`the_same_samples_at_another_rate_or_count_land_as_objects_of_their_own`); covers keyed by their
  bytes.
- **Nothing outside the root.** `Vault::inside` guards every read, write, delete
  (`Error::OutsideTheVault`); `within` requires plain names after the root (`<root>/../x` passes
  lexical `starts_with`).

## The three forms

`Form::of` reads codec, spec, declared depth before decoding; size comparison may overrule.

- **`Form::Flac`**: integer PCM, <= 24 bits, <= 8 channels, <= 96 kHz. Streamed via `flacenc` over
  `resonate_codec::Decoder`, STREAMINFO **and nothing else**. **Stops paying once it has lost**:
  `flac::encode` stops encoding and writing when output reaches the source's weight, still hashing
  into the key (`Encoded::outgrew`); an encode that outgrew, or whose key already has an object (not
  a renewal), is weighed against that object before read-back (`Deduped` or `NoSmaller`).
  **Key named before encoding where possible**: a native 16/24-bit FLAC's STREAMINFO MD5 is the
  PCM digest the encode would lay down (`bare::declared_digest`), keyed with the source's sound;
  with an object under it holding that sound `foretold_flac` decodes the source and the object
  instead of encoding (`Foretold::Misdeclared` if samples hash otherwise or the object does not hold
  every frame of that sound, which then encodes; never for a renewal or cut row). Other sources: `Taking::foretold` carries a catalog key where
  `TRACKS_TO_VAULT` finds exactly one noted object keyed by the sound (`Encoding::KEYED_BY_THE_SOUND`)
  with the row's sound (frames, rate, channels; `vault_objects_by_sound`); a sound two objects share
  foretells nothing.
  **Narrowed only where nothing goes**: the depth comes from what the source declares (a WAVE's valid
  bits, Matroska's `BitDepth`), not its container, so every read for a FLAC decodes at 32 bits and
  narrows through `pcm::Narrowing`, which watches each dropped bit. One live and the encode stops
  (`flac::Encode::Wider`) and the source is weighed again at 32 bits (`Bits::Widest`: a `Wave`, its
  `vault_bits` 32); a narrowing read marks its digest (`Digest::dropped_live_bits`), so a foretold key
  never matches a source holding more than it declared. A kept form is compared whole, at 32-bit
  integer or float (`unnarrowed`)
  (`a_wider_source_declaring_fewer_bits_is_narrowed_only_where_every_bit_dropped_is_zero`).
- **`Form::Wave`**: PCM FLAC cannot hold (32-bit float, > 24 bits, > 96 kHz). Canonical
  `fmt `+`data` WAVE, zstd at `ARCHIVED_AT` (19). Over `LARGEST_PCM` (RIFF ceiling): refused before
  decoding where the source declares its length (`wave::outgrows_a_wave`), else `wave::tally` stops
  at the ceiling, then `kept_whole`. **Two passes, no uncompressed copy ever written.** `wave::tally`
  decodes once, hashing the PCM into the key and counting frames and bytes (and holding evenly spread
  `SLICE_BYTES` samples, `Samples`), so a dedup hit is decided before anything is staged
  (`a_wave_already_in_the_vault_is_deduped_before_anything_is_staged`). A miss reopens the source
  (`reopened`, span included) and `wave::pack` streams the decoder through `Pcm`, a `Read` yielding
  the header (sizes exact from the tally) and the PCM, straight into `packed_in_frames`. A source
  that decodes to other bytes the second time is `Packed::Differed`, `Refusal::NotValidated`, nothing
  left behind (`a_wave_whose_source_changes_between_being_weighed_and_being_packed_is_refused_and_leaves_nothing`).
  `packed_in_frames` gives up (`Packed::NoSmaller`) when output reaches the source's weight. **Passes
  are foretold**: past `FORETOLD_FROM_BYTES` (32 MiB) `wave::hopeless` compresses the whole
  `SLICE_BYTES` (2 MiB) samples the tally kept (4 to 8, their windows' stride doubling and odd ones
  dropped as the stream grows, so they stay spread over all of it) and scales; over an eighth past
  the source's weight: `NoSmaller` before the pass. **The pass is a run of zstd frames**, one per
  `PACKED_FRAME_BYTES` (8 MiB) of WAVE, each pledged its length: any zstd reader sees one stream,
  `Unpacking` finds frame starts.
- **`Form::Kept`**: source bytes where re-encoding loses something or costs more: lossy codec, DSD,
  over 8 channels, a float wider than 32 bits (`Form::floats_wider_than_a_wave`: a 64-bit master,
  which decodes to 32-bit float, is read back through `Decoder::hear_in_full` so source and copy are
  compared at 64 bits:
  `a_sixty_four_bit_float_master_is_kept_as_it_came_with_every_bit_of_every_sample`,
  `a_sixty_four_bit_float_copy_differing_past_a_single_float_is_refused`), re-encode no smaller. Tag containers *around* the audio go without touching a
  frame; `bare::bare` decides by the container symphonia opened:
  - FLAC, MPEG, ADTS, WavPack, Monkey's Audio, DSF shed ID3, APE, Lyrics3 (FLAC rewritten to
    STREAMINFO alone; DSF ends where its metadata pointer pointed).
  - **Chunked containers** (WAVE, AIFF/AIFC, CAF, DSDIFF): `chunks::shed` omits tag chunks, copies
    the rest with pad byte (not CAF), rewrites the header size. Unreadable walk: copied whole; a data
    chunk declaring more than the file holds reads to the end. RF64, BW64, Wave64 kept whole (`ds64`).
  - **MP4, Matroska: tags blanked in place** so nothing indexing the audio moves: `udta`, `meta`
    (file, movie and track level) become same-length `free` boxes (`blanks::blanked_movie`);
    `Tags`, `Attachments`, `Chapters`, the `Info` `Title` and each `TrackEntry` `Name` same-length
    EBML `Void`s (`blanks::blanked_segment`). An element of unknown size (a live `Cluster`) is
    walked through its children to the next Segment-level ID. **A walk that cannot reach the end
    blanks nothing**: an `Unwalked` reason (a box or tag-bearing element running past its parent,
    a misformed header, an unknown size inside an unknown size, past `BOXES_WALKED_AT_MOST` (2^20)
    or `ELEMENTS_WALKED_AT_MOST` (2^24)) keeps the file whole rather than landing part of its tags as
    stripped; a last element cut short with nothing to blank in it ends the walk as complete.
  - Ogg Vorbis, Opus, Ogg FLAC: rewritten (below).
  - A tag claiming more than the file holds, or leaving no frames: kept whole.

  Tests: `a_kept_wave_sheds_the_tags_its_chunks_carry_and_keeps_every_sample`,
  `a_kept_mp3_sheds_its_tags_and_keeps_every_frame_it_decodes_to`,
  `a_kept_mp4_blanks_the_tags_its_movie_holds_and_keeps_every_sample_it_decodes_to`,
  `a_kept_matroska_blanks_its_tags_and_keeps_every_sample_it_decodes_to`, and the
  `a_kept_ogg_vorbis_`, `a_kept_ogg_opus_`, `a_kept_ogg_flac_` siblings.

**Speaker positions are kept.** `Form::placing` weighs `MediaInfo::speakers` after `Form::of`: FLAC
fixes an assignment per channel count and STREAMINFO has no mask, so a source that would read back
differently (2.1 whose LFE FLAC calls a centre) goes to `Wave` (`WAVE_FORMAT_EXTENSIBLE` with the
source mask); a mask past the eighteen WAVE names is `Kept`. Validation compares positions with
digest and frame count (`Heard::held_by`).

**Three bounds are flacenc's, not FLAC's** (96 kHz, 24 bits, Rice parameter stopping at 14): 16-bit
rips re-encoded, 24-bit generally kept and stripped, no rule naming depths.

## The FLAC writer and reader others use

The vault's encoder is the one FLAC writer of the tree, and the library's re-compression
(`library.md`'s *Re-compressing a FLAC*) writes through it rather than a second copy:
`FlacWriter::over(file, path, spec, bits, carried, ceiling)` takes the metadata blocks to carry
(`HeadBlock`s, written after STREAMINFO in order) and writes the stream from where the file stands,
so a caller may write a tag ahead of it first; `push` takes interleaved samples at `bits`
(`frames_pushed` counts them), `outgrew` says the stream reached `ceiling` (writing stops, the
digest still runs) and `finish` answers a `FlacWritten` (digest, frames, the stream's bytes,
`outgrew`), rewriting the header where the stream began with the MD5 and total only where it did
not outgrow. `finish_carrying(carried)` does the same with other blocks in place of those given to
`over`, refusing a header of another length (`HeadResized`), since the frames already follow it
(`a_stream_written_past_a_prefix_keeps_it_and_takes_a_block_of_the_same_length_at_the_end`). The
vault's own `encode` is that writer with no block carried, its output byte for byte what it was
(`the_encoders_an_object_is_stamped_for_are_the_ones_this_build_runs`). `FlacHead::read` reads a
FLAC's STREAMINFO (`StreamInfo`) and every other block (`BlockKind`) without allocating what a
header declares (bounded at `HEAD_BYTES_AT_MOST` and `BLOCKS_AT_MOST`), with the tags before the
stream (`ahead`) and after its frames (`after`) as bytes, measured by the codec's walkers (`past_leading_tags`, `before_trailing_tags`, which `bare.rs` sheds with too), refusing
as a `HeadFault` (`NotAFlac`, `TagBeforeTheStream` for an ID3v2 opening that leads to no stream,
`TagAfterTheStream` for tags at the end that claim more than the file, `NoStreamInfo`,
`CutShort`, `TooLarge`, `Unread`); `FlacHead::carried` is every block but the seek table. `SampleDigest` hashes samples as FLAC's MD5 does (each sample little-endian in its
whole bytes), `narrowed_to_depth` takes decoded 32-bit samples to a depth only where no dropped bit
lives, and `heard_at_depth(sources, location, bits, halt)` decodes a location whole and answers its
`HeardSamples` (digest, frames, whether any sample is wider than the depth). `Halt::is_asked` is the
halt read outside the vault. Nothing here opens a vault: the library's own files are still never
written by the vault, only by the library's re-compression, which the listener asks for.

## Keys and layout

```
<root>/audio/ab/abcdef…7f.flac
<root>/covers/3c/3cd1…9a.jxl    (pixel-lossless, or a JPEG transcode; or .jpg, .png, … where kept as it came)
<root>/staging/<pid>-<n>.<ext>
```

`VaultKey`: 16 bytes as 32 lowercase hex letters, fanned two deep. `Flac`/`Wave`:
`Sound::keyed`, MD5 of a tag, the decoded interleaved PCM's MD5 (FLAC's STREAMINFO digest, which
`metaflac` still agrees with), rate, channel count, sample word and WAVE mask. The mask is placed as
the form will read back (`Sound::placed`): named speakers as named, unnamed ones in the order the form
assigns (FLAC's for `Flac`, WAVE's for `Wave`), so a key is the same from the source and from the
object; `Kept`, covers: MD5 of stored bytes. Writes go to `staging`, `sync_all`, rename; `landed` syncs the object's folder, a failing sync after the rename being a warning (the object is there, so the keep is reported landed rather than failed and left unreferenced) (`an_object_whose_folder_could_not_be_synced_after_the_rename_is_reported_landed`). **A staging
file is held by its writer, which is how it is swept**: `Vault::staged` creates it `Held`
(`rust-style.md`); `Vault::open` removes those `writer::writer_of` reads as gone
(`Sweeping::WhatCrashed`); `Vault::sweep_the_staging` (`--prune`) also takes files not named by a
pid, never a living writer's. A staging file is a `Staged`; drop removes it, so a failure between
`File::create` and rename leaves nothing.

**The catalog names an object by its place inside the vault, never the vault's place.**
`Vault::open` canonicalises an existing root and makes the three folders, never the root
(`Vault::make` does where asked: `binary.md`). **A folder is a vault only where it says so**:
`Vault::make` writes `.resonate-vault`; `open` refuses a folder holding neither it nor an `audio/`
(an older vault, marked as it opens) as `Error::NotThere`, so an unmounted fstab mount point is never
filled on the root filesystem; the settings pane makes the folder a vault (off the window's thread)
before storing the key. `Vault::within` gives the relative path `vault_path`, `vault_objects.path`,
`cover_path` hold; `Vault::at` reverses it.

**Validation runs on the staging file before the rename** (a dedup hit is never at risk from a failed
import) **and reads the form that lands**: a WAVE object is weighed from its staged `.wav.zst`
through `VaultFiles` (the playing path). `Vault::verify` reads WAVE objects likewise, streaming.

## An object is weighed again when the encoder moves

`Encoding::OF_THIS_BUILD` names this build's encoders; each `vault_objects` row carries the one it
was weighed under. **Bump by hand whenever what an import writes changes** (new `flacenc`, other zstd
level, a `Form::of` bound, new kept-form stripping): nothing else says an object came from a worse
encoder. `the_encoders_an_object_is_stamped_for_are_the_ones_this_build_runs` pins the FLAC and zstd
output of fixed noise to the stamp: a `flacenc` upgrade or a changed `TUKEY_ALPHA` or `ARCHIVED_AT`
fails it until the stamp is bumped and the pins retaken.

`--import` re-walks a vaulted row whose stamp is behind, except a row whose source is gone and a row
`Form::of` keeps as is, unless the bump changed how that kind is kept (`sheds_tags_kept`: MP3, AAC,
DSD, Vorbis, Opus). Preview marks it *weighed again*. A renewal is a `Taking` with `renewing`: an
object already under the key is a rival, not a dedup hit; the new one replaces it (`Kept::replaced`,
`Landing::Replaced`) only if smaller; a loser keeps the standing object, stamps it current. **A
renewal settling on another key is weighed against the object it would replace**: `Taking::replacing`
carries that object's key, size and path (`TRACKS_TO_VAULT`), and a result no smaller is
`Refusal::NoSmaller`, so the vault never grows by a renewal
(`a_renewal_under_another_key_is_weighed_against_the_object_it_would_replace`), **unless the object
it would replace does not hold the source whole**: before refusing, `holds_the_source_whole` reads
the source and that object at `unnarrowed` depth and compares them, so an object an earlier build
narrowed past live bits (or one gone or unreadable) gives way to the larger lossless renewal
(`an_object_an_older_build_narrowed_past_live_bits_is_renewed_whole_while_its_source_stands`). Only
while the source stands: a source that cannot be read keeps the object it has. `keep` never discards
a replaced object; the old object of a renewal on another key, like one landed then refused, waits
for `--prune`. A plain dedup hit is stamped `Encoding::UNRECORDED` where the catalog has no row for
its object: weighed again next import.

**Objects from before `Encoding::KEYED_BY_THE_SOUND` (8) are named by their PCM alone, and are
carried forward, not broken.** The stamp moving makes every such row weighed again; its renewal lands
under the sound's key even at the same weight (`Replacing::keyed_by_the_pcm_alone`, read off the
standing object's stamp) (`a_renewal_off_a_key_of_the_samples_alone_lands_under_the_sound_at_the_same_weight`).
A row that cannot be renewed (its file gone) keeps its object: `Vault::verify` and `reframe` take a
name that is the sound's key or the PCM's alone (`Heard::answers_to`).

**A refusal is stamped against the encoder too.** Each `Keeping::Refused` writes `vault_refused
(track_id, under)` with `OF_THIS_BUILD`; `TRACKS_TO_VAULT` skips rows stamped at or past this
build's encoder. Trigger drops the stamp when size, mtime or span moves; `note_vaulted` when the row
lands. Unreadable sources (`Unreadable`, `SourceGone`) are stamped nothing
(`a_refused_row_is_not_weighed_again_until_its_file_or_the_encoder_moves`).

## Covers

`image` decode at the picture's own layout (grey or colour, with or without alpha, 8 or 16 bits per
sample), lossless JXL by `zune-jpegxl` at highest effort in that layout, an alpha every pixel of which
is opaque dropped. **Validation reads the staged file, not the bytes in memory**, through `jxl-oxide`
at the depth its header declares, and compares it sample for sample with the source's own decode
(`Drawn::held_by`), so a quantised or misread JXL never lands
(`a_sixteen_bit_picture_reads_back_at_sixteen_bits_and_is_not_held_by_its_eight_bit_shadow`).
**What a JXL of its first frame's pixels would lose is kept as it came** (`Drawing::AsItCame`): an
ICC profile, a second frame (APNG, animated WebP or GIF), a float layout, a side under two pixels
(`a_picture_carrying_a_colour_profile_or_more_than_one_frame_is_kept_as_it_came`,
`an_animated_cover_is_kept_as_it_came_with_every_frame`).

**A cover is kept as it came where that is no larger than its JXL** (lossless pixels of a lossy JPEG
can weigh several times the JPEG): `keep_cover` encodes the JXL first and, where the bytes it was
handed are no heavier, lands them under the same key with their own extension
(`PICTURE_EXTENSIONS`), read back byte for byte. `held_cover` finds a key under any extension (an
older build's JXL stays the dedup hit), `covers` lists them all, `picture` hands such a file back
undrawn (`a_cover_smaller_as_it_came_than_as_lossless_pixels_is_kept_as_it_came`).

**A JPEG is transcoded, not re-encoded, where that is smaller and provably the same bytes.**
`transcoded::of` reads the JPEG's quantised DCT coefficients with `jxl-encoder`'s `jpeg-reencoding`
(pure Rust, AGPL like this project) and writes a JXL container carrying the `jbrd` reconstruction box;
`keep_cover` takes it over the pixel-lossless JXL and over the JPEG itself only when it is smaller than
both (`transcoded_cover`). **Byte-exactness is proved on the staged file before the rename**:
`jxl-oxide` (`reconstruct_jpeg`, from `jxl-jbr`) rebuilds the JPEG from the bytes read back off
disc and they must equal the cover's own, else the staged file is discarded and the cover is kept
the next way (a warning, not an error). It lands as `covers/xx/<key>.jxl`, **the key still the MD5 of
the original JPEG's bytes**, so `verify_cover` checks a transcoded cover by hashing the JPEG it
reconstructs against its own file name. No schema step: the catalog names a cover by key and path, and
the object keeps the `.jxl` name; an older build opening one decodes its pixels (as a PNG). A cover
kept as a JPEG before the transcode is swapped by `vault --compact` (below).
- **Default, not a setting**: measured on photographic baseline JPEGs the JXL is 12 to 23 % smaller
  from 300 px (4:4:4 -17 to -23 %, 4:2:0 -12 to -16 %, grey -15 to -21 %), ~+10 % on a 128 px cover
  (kept as the JPEG by the size test), and a transcode and its read-back cost 10 to 300 ms
  (`a_transcode_reconstructs_the_jpeg_it_came_from_byte_for_byte_and_is_smaller_from_300_pixels`
  prints the table). Smaller, proved, and never larger than the source: nothing to opt into.
- **What this `jxl-encoder` (0.3.4) does not do stays a JPEG**: a progressive JPEG (SOF2) is refused
  by its parser (`a_progressive_jpeg_is_not_transcoded`); a JPEG with a `COM` segment transcodes but
  rebuilds one byte long, so the proof refuses it
  (`a_comment_segment_is_written_back_one_byte_long_so_the_jpeg_is_not_reconstructed`,
  `a_jpeg_the_transcoder_cannot_hand_back_byte_for_byte_stays_a_jpeg`); EXIF and bytes after the end
  of image round-trip. The pins break, and want deleting, when the crate learns either.
- **Neither crate may panic on a cover, because release builds `panic = "abort"`.** `encodable` holds
  the parsed `JpegData` to what `jxl-encoder` indexes (one or three components, each naming a quant
  table that exists, one to four quant tables and scans, two to eight Huffman tables, marker
  bytes from `0xC0`, non-empty APP segments): 20 000 corrupted JPEGs hit three panic sites
  before it and none after (`a_damaged_jpeg_is_never_a_panic_...`, the `transcode` fuzz target of
  `build.md`). **The reader is shielded too**: `jxl-jbr` indexes a damaged `jbrd` unchecked, so
  `transcoded::sealed` appends a `rsck` box (an unknown box every decoder skips) holding the MD5 of
  everything before it, and `reconstructed` refuses a JXL that declares reconstruction data but
  lacks a matching seal (`Error::PictureRead { op: Reconstruct }`) before the reconstruction runs
  (`a_transcoded_cover_with_one_bit_flipped_or_cut_short_no_longer_reads_back`).

**`vault --compact` weighs the covers an older build kept as JPEGs again.** `Vault::compact_cover`
takes a `.jpg` cover whose bytes still hash to its name (else `Compacting::NotHeld`), runs the same
`transcoded::of`, size test and read-back proof as `keep_cover` on a staged file (`Vault::staged`,
held under `writer::Held` like any staging file) and lands the JXL beside the JPEG under the same
key: `Compacting::Beside { jxl, was, now }`, or `NoSmaller` / `Unproven` with the JPEG untouched.
**Two copies under one key is the only state a stop can leave, and both read**: `Library`'s
`compact_the_vault_covers` (under the `Walk` guard, like `--prune`) then, per cover, points every
album with that `cover_key` at the JXL in one transaction (`settle_the_cover`) and only after it
commits takes the JPEG away (`Vault::forget`), so the catalog never names a file that is gone. A
stop before the transaction leaves albums on the JPEG with the JXL beside it; a stop after it leaves
albums on the JXL with the JPEG beside it; `--prune` keeps both (it goes by key), `verify_cover`
passes both, and the next pass finds the JXL standing (`Beside` again, proved against the JPEG,
never re-encoded; one that does not reconstruct is replaced) and finishes. **`picture` of a path
whose file is gone answers from the file standing under its key**, so a window holding the JPEG's
path across the swap still draws. Without `--apply` the transcode and its proof run in memory and
nothing is written (`Compacted { covers, was, now, kept, left }`: swapped, bytes before and after,
left JPEGs, failures). Tests: `the_jpeg_covers_an_older_build_kept_are_swapped_for_smaller_forms_that_hand_back_the_same_jpegs`,
`a_swap_stopped_after_the_smaller_form_landed_leaves_both_forms_reading_and_the_next_pass_finishes`,
`a_smaller_form_that_does_not_give_the_jpeg_back_is_replaced_and_never_left_standing_in_its_place`
(vault) and the three `OlderCovers` tests in `resonate-library/tests/vault.rs`. The window has
no vault maintenance group, so the pass is the command line's alone.

**The vault decodes a pixel-lossless JXL back to PNG, and a transcoded one to its JPEG, so
`resonate-ui` is unchanged.** `Vault::picture` answers the first as `CoverArt { format: Png, bytes }`
and the second as `CoverArt { format: Jpeg, bytes }` equal to what went in
(`a_jpeg_cover_is_kept_as_a_jxl_smaller_than_it_that_hands_back_the_very_jpeg`), the type every
caller takes (window, `mpris::art::Pictures`, the tag writer's picture, the phones);
`dependencies.md` forbids an image crate in `resonate-ui`. The one place a cover leaves the vault is
`picture`, so no reader sees the JXL form.

**A cover already under its key is a dedup hit only where it still holds the cover handed in**
(`standing_cover`, over every extension under the key, the first that holds it taken): one kept as
it came is the very bytes; a transcoded JXL reconstructs the very JPEG; a pixel-lossless JXL renders
the cover's own pixels (`cover::drawn_as`, which takes the same samples in another layout, an older
build's opaque alpha, as held, and fewer bits as not). Anything else, a readable head over damaged
data included, is warned and kept again, landing over a form of the same extension
(`a_stored_cover_damaged_behind_a_readable_head_is_kept_again_and_an_intact_one_is_left_alone`).
The whole file is read and, for a pixel-lossless JXL, both pictures decoded, which only an album the
vault lacks a cover for pays. A cover decodes through `resonate_codec::decode_cover`
(sides within `LARGEST_COVER_SIDE`, at most `COVERS_DECODED_AT_ONCE` at a time, the window's
drawing included), so a burst of imports holds a bounded number of decoded pictures. **Drawn once a
run**: `Drawings` holds the PNG under the cover's key, evicting past `DRAWN_BYTES_AT_MOST` (48 MiB);
`Vault::forget` takes a drawing with the file; a `Forgetting` count drops a drawing made while its
cover was being pruned.

## What the catalog holds

`tracks.vault_key`, `tracks.vault_path`, `albums.cover_key`, `albums.cover_path`, `cover_source`
gaining `Vault`, the `vault_objects` and `kept_tags` tables; their schema is in `V1` (`library.md`).

- **A vaulted row is still named by its own file; the vault stands in only when bytes are wanted.**
  `tracks.path` + `span_start` are its identity everywhere (location, playlist `Cut`, plays, share,
  resumption). `Library::stand_in` is a `resonate_codec::StandIn` registered via
  `Sources::standing_in`; `Decoder::open`, `open_span`, `probe`, `probe_span` ask it first; where the
  catalog names a `vault_path` for that `(path, span_start, span_frames)` they decode the object
  *whole* under a catalog-filled `TagSet`, including `rg_*` (`TagSet::heard_gain`) and
  `tracks.lyrics` and `tracks.explicit`. An object that will not open falls back to the row's file. `info`, scan, import
  have no stand-in: they read the file.
- **What the catalog cannot fill, the import keeps.** `vaulted::FILLED_FROM_THE_CATALOG` names the
  twenty `TagField`s the stand-in reads off `tracks`, `albums` and `artists` (`tracks.lyrics` among
  them, so a song's words are never kept twice); every other field
  `Kept::declared` holds (credits, comment, totals, label, catalogue number, barcode, grouping,
  copyright, BPM, compilation, sort names) goes to `kept_tags (track_id, field, value)` via
  `note_vaulted` and a delivery's row, spelled by `TagField::read`, set back by `TagField::set`
  (`every_field_set_into_a_tag_set_reads_back_as_it_was_spelled`,
  `a_vaulted_row_stands_in_under_the_credits_totals_and_notes_its_file_declared`). A release drops
  them with the vault columns; a row vaulted before the table keeps nothing until weighed again.
- **An object stands in at its source's depth, not its container's.** `Kept::bits` is the depth the
  source declared, written to `tracks.vault_bits`, carried on `StoodIn::bits` and laid over the
  object's own by `StoodIn::told_over`, so a study does not read a 32-bit WAVE's padding as a fake
  (`a_twenty_four_bit_master_kept_in_a_wider_wave_stands_in_as_twenty_four_bits`).
- **A vault inside a scanned root is not part of the library it holds.** The walk steps past the open
  vault's root (links included); `store::apply` leaves a rootless row alone wherever a scan reaches
  one.
- **`vault_path` is denormalised beside the key on purpose**: stand-in reads it by the row's unique
  key, one indexed read.
- **A vaulted row outlives its file; a changed file forgets its object.** Prune and root tidy keep a
  vaulted row whose file is gone (only copy); one the walk missed while its file is there was
  superseded and goes. Forgetting its folder (`remove_root`) keeps every vaulted row, left rootless
  like a delivery's, so a later `--prune` never takes an object the vault held as the only copy;
  `forget_delivered` or a deletion lets it go. The upsert clears `vault_key`/`vault_path` where size, mtime or span moved.
- **`Library::prune_the_vault` (`--prune`)**, under the `Walk` guard, removes audio objects no row
  names plus their `vault_objects` rows, every picture under `covers/` no album's `cover_key` holds,
  then staging. **An object's row goes only with its file**: one `Vault::forget` refuses keeps its
  row (`Pruned::left`). It walks `audio/` too (`Vault::objects`), taking any object neither
  `vault_objects` nor a `tracks.vault_key` names, only once its mtime is `LANDING_GRACE` (10
  minutes) old (a poll lands deliveries outside the `Walk` guard).
- **`Library::import` takes the `Walk` guard** (second caller: `Error::AlreadyWalking`), runs on
  `ImportOptions::workers` threads drawing rows over `costliest_first`; workers write their own
  catalog rows; the plan is re-sorted to request order. `landed_or_standing` decides and renames
  under one lock. First error stops every worker; a panicking one is `Error::Stopped`.
- **A cancel is heard inside a row.** `Taking::halt` is a `Halt` over the import's cancel flag
  (`Halt::NEVER` for a delivery); `wave::tally` and `flac::encode` look each decoded block,
  `packed_in_frames` each read, `pcm_of` each decoded block (read-back, the dedup decode of `foretold_flac`, `kept_whole`'s weighing) and the `copied` loop each read, answering `Error::Halted` with the staged file discarded; a read-back's failure is `NotValidated` but its `Halted` is never swallowed into one (`held_unless_halted`) (`a_cancel_is_heard_while_a_source_is_decoded_for_its_digest_and_while_it_is_copied_as_it_came`). `keep_one`
  answers a halted keep as no outcome: not counted, stamped or passed over, weighed whole next import
  (`a_keep_halted_mid_encode_lands_nothing_and_leaves_nothing_in_staging`).
- **An import yields cores to what plays.** `ImportProgress::hold_to` lets the first *n* workers draw
  rows, the rest waiting `HELD_BACK_LOOKS_AGAIN_AFTER` between looks; `None` lets every one work. The
  window holds an import to half the cores while the transport plays (`LibraryModel::heard_playing`)
  (`workers_past_what_the_import_is_held_to_wait_and_every_one_works_once_let_go`).
- **A row leaves the vault only where its own file is still there.** `Library::release_from_vault`
  (`vault --release`) clears `vault_key`/`vault_path` on every vaulted row whose `tracks.path`
  exists, counting the rest in `Released::stranded`. Objects wait for `--prune`, the one deleting
  gesture. Both are previews until `--apply` (`vault_release_foretold`, `vault_prune_foretold`;
  `Vault::staging_a_sweep_would_take` counts staging unswept). Covers stay.
- **`Library::weigh_the_vault` is the one check and mend, for the terminal and the window.** It reads
  every object and cover back (`Vault::verify`, `verify_cover`), notes each object validated or
  not, and returns a `VaultWeighing` (counts, the paths that did not read back, `VaultUnreached`
  for what `Vault::failed_itself` says is the vault's own failing, the WAVE objects packed before
  the frames); with `mending` it also repacks those in frames (`VaultReframed`) and, where
  something did not read back, points the tracks back at their files and lets the albums go of the
  covers (`VaultMended`). `vault --verify` prints it; it takes no `Walk` guard itself, only the
  release it ends in does. It is a pass of its own (`PassKind::Weigh`, a `VaultWeighingHandle` on a
  thread): `VaultWeighingProgress` holds the count to weigh (objects and covers, set once read) and
  how many are weighed, and a `cancel` that is heard before each object, each cover and each repack;
  a stopped weighing returns what it had with `VaultWeighing::cancelled` and never mends (the
  terminal ends `Error::Cancelled` on Ctrl-C through `until_told`).
- **The window's Vault group tends the vault in four rows** (`views/settings/tending.rs`, `Tend`):
  *Check the vault* (*Check*, then *Mend*), *Prune*, *Release* and *Compact covers*, each *Count* then
  the act, the same preview-then-apply split as the terminal's `--apply`. A count runs the
  `_foretold` function on the background executor; *Check* and *Mend* hold the weighing's handle
  instead, polling it every 150 ms to show *Checked N of M* under the row with a *Stop* beside it
  (`stop-checking-the-vault`, `Tending::weighing`), a stopped one telling what it read and that it
  stopped. A count stays in the
  group as a line under its row (`Tending::counted`); the act is greyed until a count found
  something to do (`Told::acts`), takes two presses (`Armed::TendTheVault`, one armed at a time
  like every destructive press) and ends as a toast, taking every count down since the catalog has
  moved and reloading the library. One row runs at a time and all are greyed while a scan, import
  or other pass is busy; a pass refused by the `Walk` guard (`Error::AlreadyWalking`) is a toast
  saying so. Release is over every root, as the terminal's with no `--root`; the terminal keeps
  the roots and `--at-most` of an import.
- **`retag` passes a vaulted row over** (`Unwritten::Vaulted`); **`organise` does not** (vault keyed
  by content).
- **An album holds a cover where it holds either column**: `album_columns` and `asking_albums` read
  `cover_print IS NOT NULL OR cover_path IS NOT NULL`, the print standing for the bytes kept in
  `album_covers` (`library.md`). `gather`'s fill takes the loser's whole cover only where the
  survivor holds neither.
- **A cover moves into the vault once per album**: `enriched::vault_the_cover` writes `cover_path`
  only where `album_covers` still holds the bytes the import encoded, and lets go of that row in
  the same transaction.
  `land_archive_cover` and the scan's `store::land_covers` carry `AND cover_path IS NULL`. Import asks
  `cover_the_vault_lacks`; a cover `image` cannot read or whose format code names nothing
  (`UntypedCoverArt`, `UnknownImageFormat`) is a warning and a `covers_passed` count, not the end of
  the import.
- **A failing vault ends the import; a failing source is passed over.** `Vault::failed_itself`
  separates them: `Error::Io` on a path under the root, a full, over-quota or read-only disc
  anywhere, and `OutsideTheVault` are the vault's (`keep_one` answers `Error::Vault`, stopping every
  worker); anything else is `Passing::Unreadable`. A read of the source names the source, never the
  staging file: `Error::Source { location, .. }`. A source kept whole whose decode fails out of reach
  (`codec::Error::is_out_of_reach`: a dropped share, a timed-out read) answers `Error::Codec`,
  unstamped; only a decode failing on the bytes themselves is `Refusal::NotValidated`
  (`a_source_that_drops_partway_is_neither_refused_nor_blamed_on_the_vault`).

## Reading an object back

`VaultFiles` is a `MediaProvider` under `SourceId::local()`, *replacing* `LocalFiles`: a path under
the vault root ending `.zst` is an `Unpacking` (inner extension as `FormatHint`), decoded as read,
never decompressed into memory; anything else is a plain open. **A seek backward, or more than
`FAR_AHEAD` (4 MiB) forward, restarts at the frame holding the target** (`unpacking::frames_of`
indexes frame headers once); no content size: restart from the start. **Every restart reads the file
the reader opened, not its path** (one `File` in an `Arc`, read by position via `Opened`), so a
renewal landed mid-play leaves the reader on the object it began with
(`a_seek_back_reads_the_object_it_opened_after_another_is_landed_under_its_name`). An object an
earlier build packed as one frame naming no length is repacked by `Vault::reframe`
(`vault --verify --apply`) through `wave::packed_in_frames`, read back to its key, landed over itself
(`a_wave_packed_before_the_frames_is_repacked_in_frames_and_reads_back_the_same`). `Vault::offer` hands an object to be sent to another device: a `.zst` object as the WAVE it
unpacks to (size from the RIFF header, extension `wav`), anything else as its file (`sync.md`). The binary
registers it wherever it opens a track to play or read (`held_over`). Bus, playlists, resumption,
queue never see an object's path.

## What a provider delivers

`Library::poll` hands `Delivery::File` to `Vault::keep` as a local location and `Delivery::Stream` to
`Vault::keep_delivered`: copies the reader into `staging/` through a `take` one byte past
`LARGEST_DELIVERY` (past: `Refusal::TooLarge`, never decoded), keeps it like any local file, always
discards the staging file; extension filtered to ASCII letters and digits. The poll writes the
`vault_objects` row, a rootless `tracks` row named by the object's path and paired with the wanted
release track (carrying `Kept::declared`), and records `wants.offered` as the *vault* object's URI
(`providers.md`). A poll cancelled mid-keep still notes a landed object. Two landed objects are
deliberately not noted and wait for `--prune`: one whose `Kept::frames` disagree with the release
row's length (`LENGTHS_AGREE_WITHIN`), one landing after that row was paired with a listener's file.
**`Kept::frames` is what the source decoded to in every form**: for `Form::Kept`, the frames
`kept_whole` weighed, not the container's declared length.

## An Ogg stream's comments are rewritten, and every page after renumbered

Vorbis/Opus tags sit in header packets of their own (comment after identification; Vorbis also setup
after it): stripping rewrites structure. `ogg::bare` names the codec by the first page's magic, walks
that serial's pages in sequence until the header packets are whole, and copies the file as is on
header pages of another serial, a skipped sequence number, headers past `HEADER_BYTES_AT_MOST` (64
MiB), or a last header packet ending anywhere but at its page's end. The comment packet is rewritten
to its vendor string alone (count zero, plus Vorbis's framing bit).

**Ogg FLAC is the same walk over metadata blocks.** First packet: `\x7fFLAC`, mapping version, count
of following header packets (zero = *unknown*: headers whole at the block marked last), STREAMINFO.
Kept: one VORBIS_COMMENT, vendor alone, marked last; a stream whose first header is not its comment
is copied as is. The first page then says one header follows and is restamped, unless it counted
none.

New header packets go on fresh pages under the next sequence numbers (granule zero on a page a packet
ends on, `NO_PACKET_ENDS` on one none does), each stamped with the Ogg CRC-32
(`a_page_is_stamped_with_the_checksum_libogg_gives_it`). `Renumbering` is the difference in header
pages and `Renumbered` rewrites sequence and checksum of every later page of that serial, passing
other serials' pages and anything unparseable verbatim. `kept_whole` makes this safe: a copy not
holding the same audio is recopied whole.
