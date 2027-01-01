---
paths:
  - "crates/resonate-engine/**/*.rs"
  - "crates/resonate-audio/**/*.rs"
  - "crates/resonate-codec/**/*.rs"
  - "crates/resonate-dsp/**/*.rs"
  - "crates/resonate-pipewire/**/*.rs"
  - "crates/resonate-wasapi/**/*.rs"
---

# The audio path

Invariants from file to sink. The callback contract is `realtime.md`.

**The engine thread is one `Engine` over many files**: `engine.rs` holds the state, `run`'s loop and the tick
budget, `engine/` one `impl Engine` a subject, beside `output.rs` (the stream and ring an `Output` holds),
`arms.rs` and `splicing.rs`. A method another file calls is `pub(super)`.

## Decode

### Format, depth, layout

- **Depth comes from the container, never the decoder buffer.** symphonia leaves ALAC `bits_per_sample`
  unset, so `declared_bits` asks each container. Matroska's `BitDepth` is read per track entry for the chosen
  track (`Segment::bit_depth_of`), so another track never lends its depth. Padding lies about the master.
- **A layout is named only where the container places every channel as that layout does.**
  `positioned_layout` turns symphonia's speaker mask into core's `Places` and asks `ChannelLayout::placed`.
  A set a named layout holds is that layout (a side pair stands for the rear pair of a layout with no sides,
  so 5.1 on its sides is 5.1). Any other set of three or more of the nine positions is
  `ChannelLayout::Placed`, laid out in WAVE order, so a downmix routes by position, never index. A mask
  naming a position outside the nine is `ChannelLayout::Discrete`, since a same-count guess would let a
  downmix drop a 6.0's fourth channel as LFE.
- **Every PCM symphonia names is `Codec::Pcm`; ADPCM is `Codec::Adpcm`** (lossy).
- **64-bit float decodes as 32-bit float** (`container::representable`). The declared depth stays 64
  (`float_wider_than_it_decodes`), and `Decoder::hear_in_full` hands each block's f64 samples beside it
  (`Decoder::heard_in_full`) for a reader that must compare every bit (the vault).
- **WavPack Hybrid is billed as the lossy codec it decodes as** (`wavpack::HYBRID_CODEC_ID`,
  `Codec::WavPackHybrid`). `wavpack.rs` rewrites packets because `symphonia-codec-wavpack` mishandles
  extended bits of 32-bit and float blocks; `.wvc` files are not read.

### Tags and pictures

- **Tags are read under the writer's naming, not only the container spec's.** `tags::Naming` decides from the
  key set (one `VORBIS_COMMENT_ONLY` name means Vorbis comments, else ffmpeg's Matroska `ALBUM` and `DATE`
  reach the `TagSet` through nothing). What a reader never exposes is taken off the source first (`riff.rs`:
  WAV `INFO`, `id3 `; `matroska.rs`: segment `Title`). A WAV's `id3 ` revision outranks `INFO`.
- **Every metadata revision is read** (`tags::Revisions`, oldest first, each absorbed alone so `Naming` weighs
  one writer's keys; symphonia's `skip_to_latest` would drop the rest). `Builder::listed` keeps every value of
  a name given twice for list fields (`LISTED_APART_BY`, `id3_list`); title, album, id and number: last wins.
- **Text blank once trimmed is no tag** (`tags::given` is the one door into a `TagSet` slot). An unparsable,
  zero or oversized number or gain keeps the earlier frame's value. A gain past `PLAUSIBLE_GAIN_DB` is no tag
  (it would reach the gain stage as infinity).
- **Gain heard is the declared ReplayGain moved to our reference, else Sound Check, else the encoder's.**
  `TagSet::replay_gain` stays as written (tag writing spells it back); `TagSet::heard_gain` is what the engine,
  `info`, the inspector and catalog `rg_*` read. A declared reference outside 60-120 dB is ignored
  (`LUFS`/`LKFS` read 107 dB lower) and gain is raised by 89 dB less `REPLAYGAIN_REFERENCE_LOUDNESS`. With
  neither, Sound Check (`iTunNORM`) then LAME header gains (`mpa::encoder_gain`, only where the `Xing`/`Info`
  tag names an encoder in `LAME_ENCODERS`). Tag peaks stand beside a fallback gain.
- **A picture is found once, copied once; the caller says who copies.** `probe_pictured` answers tags and
  picture in one open (`Picturing`: `Whether` copies nothing, `Copied` answers bytes, `Pictured::StoodIn` for
  a row the sources stand in for). The scan uses `probe_scanned` (`library.md`) and digests the first
  `PACKETS_DIGESTED` packets into a `PacketDigest` on the same open, which identifies a moved file once
  retagged. `TagSource::read` takes the `Picturing`, so no implementation opens twice.
- The engine's `catalog::whole` probes under `Copied` and files bytes where the picture is waited on, else into
  `Spares` (outside `ART_BYTES_HELD` until drawn). A picture over `MAX_COVER_BYTES` is declined (checked before
  `to_vec`), not a read failure. `choose` prefers front cover, then `Other` or untyped, never icon, leaflet,
  back cover, disc or portrait. **A picture's format is its magic bytes'**, the declared type only where they
  name none; `decode_cover` and the vault read `CoverArt::format_of_its_bytes`, so a mislabelled one draws.

### Gapless, priming and length

- **This build drops every priming itself** (`AudioDecoderOptions::gapless(false)`); only
  `MediaInfo::playable` trims. `container::priming` prefers `Track::delay`/`padding`/`num_frames`, else the box
  scan (`iTunSMPB`, else `elst`) or an iTunes MP3 `COMM` note (`Priming::behind_a_decoder_delay` moves
  `MP3_DECODER_DELAY` from padding to delay). A reader can name a delay without a length, so `Priming`'s count
  is an `Option` and the priming still goes.
- **`playable`** is the first frame heard and how many are heard, possibly open-ended; `duration` is that
  count (seek bar, `mpris:length`, `heard.rs`).
- **`Timeline` holds where the music starts, not the priming length** (`music_at`): zero where the reader
  named the delay (negative PTS), else `Track::start_ts` plus scanned priming (Ogg sets `start_ts` to
  `-delay`). A seek can land ahead of it (`short_of_the_music`); on a non-sample-accurate timeline (Matroska) a
  landing on the first packet drops `MediaInfo::priming` whole.
- **An edit list plays in the order it lists its edits.** `elst` entries continuing one another in media time
  (within a tick) join; zero-length entries and leading or trailing empty edits are dropped. One stretch left
  is the ordinary gapless window; more are `Splices` (`Edit::Music`, counted from the earliest frame any edit
  reads, which is the priming; `Edit::Silence` for an empty edit between music), `playable` their sum.
  - The decoder walks them (`Decoder::spliced_block`): it seeks where an edit does not continue where it
    stands, hands out empty edits as silence, and places `seek`, `confine` and a settled spool through
    `Splices::place_of`. The list is read once into an `Arc<[Edit]>`; walking it allocates nothing.
  - A source that cannot seek skips ahead to a cut and leaves out an edit reaching back, so the track runs
    shorter than `playable`. Splices past the samples `stts` holds play the first stretch alone.
  - **The list is kept in media ticks and rescaled to the decoder's rate on asking** (`Edited::priming_at`),
    so a track whose `mdhd` timescale is not its sample rate (HE-AAC's core rate) is honoured. Only an
    `iTunSMPB` declaration (output frames) is declined where the timescale disagrees.
  - The whole `elst` is read (up to `MAX_EDIT_LIST_BYTES`; a count the box cannot hold declines the list).
    A dwell (rate 0) is an empty edit; **any other non-unity rate declines the whole list**, since the player
    has no varispeed and a window at normal speed would be wrong.
- **Fragmented MP4 length is in the fragments, not `moov`**: `mvex/mehd`, else the top-level `sidx` boxes of
  the sound track added up (`Movie::fragmented_length`, walking past `MAX_CHILD_BOXES` once a `sidx` is seen,
  `MAX_INDEX_ROUNDS` times).
- **Matroska length is counted as well as read** (symphonia leaves `duration` unset). `Segment::duration`
  keeps the declaration while clusters stay within it; the count is a deliberate lower bound over at most
  `MAX_ELEMENTS_COUNTED` cluster children (past that the tally is lost), and too-long declarations are only
  detectable for the first `A_OPUS`/`A_FLAC`/`A_VORBIS` track. A Vorbis packet's length is named by the
  previous packet (`vorbis::Windows`). Matroska seeks are approximate (ms ticks).
- **MP3 naming no length is counted where bitrate moves.** symphonia reckons a stream with no Xing/Info count
  or VBRI from its first sixteen frames (off by half for VBR). `mpa::counted_frames` (whole sources only)
  walks every frame header (at most `MOST_FRAMES_WALKED`), leaving header-counted and constant-rate streams to
  the reader. A seek past the reader's shorter reckoning lands on its last frame and decodes on.
- **A walk is done once, by the scan, and playback is told its result** (`Walked`, on `MediaInfo::walked`:
  the MP3 count, or the Matroska cluster tally), written as text (`Walked::written`) that `Sources` hands back
  through `Hinting::walked` at every open but the scan's (`probe_scanned` opens afresh, so a revised walk is
  never fed its own old answer). A hint is believed only for the byte length it was read at (`Walked::size`)
  and, where stamped, while the file's live modification stamp matches (`Walked::believed_at`), so a file
  rewritten to the same length is walked again. A provider hinting nothing (the phones) walks.
- **MPEG audio and ADTS seek from marks** (`framed::Framed` wraps symphonia's `MpaReader`/`AdtsReader`). A
  seek walks frame headers (`Framing::walk`) from the latest of: a mark at least `Framing::LEAD` short of the
  target (MPEG needs the bit reservoir), the reader's position, the first music frame. Marks are kept every
  `MARKED_EVERY_FRAMES`; where the reader is elsewhere than the summed packet lengths say, every mark since
  the last exact position goes. ADTS is held to a drift bound (AAC keeps state across `reset`), MP3 to equality.

### Codecs

- **Opus is `opus-rs`, registered beside symphonia's decoders** (symphonia demuxes it, decodes none). **It is
  billed at 48 kHz whatever the container says** (`opus::rate_of`; ffmpeg writes the input rate as Matroska
  `SamplingFrequency`). **A stream keeps one decoder whatever its packets carry**: libopus drops to mono packets
  near 16-24 kbps, and `opus-rs` decodes a packet whose TOC channel bit differs as libopus does, so a second
  decoder would start each switch from stale state (a click).
- `R128_TRACK_GAIN`/`R128_ALBUM_GAIN` read as ReplayGain 5 dB louder. **Pre-skip is the container's** (Ogg
  counts it in granules, Matroska shifts by `CodecDelay`, MP4's edit list is read by the box scan).
- **Matroska's Opus end is the last block's `DiscardPadding`**, kept per `A_OPUS` track
  (`Segment::discarded_frames`), so the selected track is the one asked. Declared length is counted from each
  packet's TOC byte (`Segment::opus_music`), trusted only if nothing escaped the count.
- **Seeks start early.** Opus by `PRE_ROLL` (CELT predicts band energy from the previous frame), discarding
  those frames, never before the track's `start_ts` (an Ogg Opus first granule a few frames past zero refuses
  a seek before its first packet as `OutOfRange`, which broke Previous). A seek into a later link of a chained
  Ogg floors on that link's timeline. AAC by `AAC_PRE_ROLL` (the MDCT overlaps the previous packet; every jump
  of a spliced M4A is a seek). The roll is taken in timestamps (`Timeline::rolled_back`), so it may reach into
  priming but not before the track's start; a non-sample-accurate timeline rolls back in music frames. A seeked
  AAC decode agrees with play-through only to about -30 dB.
- **A seek into Ogg Vorbis decodes the packet it lands on and hears nothing of it**
  (`Decoder::past_the_warm_up`): a reset decoder has nothing to lap it with. The position is the next packet's
  stamp (symphonia lands half a long block early, never past the frame asked). Vorbis music starts at the
  track's delay after `start_ts` (`Carrying::VorbisInOgg`). symphonia refuses a timestamp past `start_ts` plus
  the last granule, which for Vorbis is inside the last half block, so such a seek lands at the latest it takes
  and decodes on (`seek_within`).
- **Vorbis setup headers are walked before symphonia reads them** (`vorbis::Vorbis`): an ordered codebook can
  index past its table and abort in release.
- **Own readers where symphonia has none**: Monkey's Audio (`ape.rs`; 32-bit stereo refused; the last frame
  ends before a trailing APEv2 or ID3v1 tag) and WAVE too long for RIFF (`wide.rs`: RF64/BW64 `ds64`,
  Wave64; the scan takes `.rf64`, `.w64`).
- **A FLAC is decoded through a window ending before the tags after its frames.** symphonia ends a FLAC frame
  at the next sync or end of stream, so a trailing ID3v1, APE, Lyrics3 or footed ID3v2 reads as its tail, the
  CRC fails and the frame is dropped. Where the source can seek, `windowed::a_flac_ended_before_its_tags`
  measures them (`around.rs`, the walkers the vault uses too, one read of `TAIL_HELD` bytes on an untagged
  file) and hands symphonia a `Windowed` stream ending where they begin, so decode, probe, seek and study hear
  the last frame. The ID3v1 and APE tags are read first into the `FormatOptions` metadata log, in the order
  they stand, so tags match a whole open. A source that cannot seek is left whole.

### Rate and channel turns, chained Ogg

- **A stream may turn to another rate or channel count partway; a caller says whether it follows.** Three
  turns are caught: Ogg `ResetRequired` at a chained link (`Coded::relink` swaps the new decoder in before its
  first packet so a read-ahead packet drains through the old one), an MPEG frame header naming another rate or
  mono/stereo (`mpa::shape_of`, checked before decoding, since symphonia refuses such a frame as undecodable
  and it played as silence), and any decoder buffer of another shape (`sounding_of`). The decoder hands out a
  zero-frame `DecodeStatus::Reformatted` before the first frame of the new shape and `Decoder::sounding` names
  what it decodes. Without `Decoder::follow_format_changes` a turn is `Error::FormatChanged`, so the vault's
  one-shape encoders refuse. The engine, delivery length check, fuzz target, true-peak measuring
  (`measure::loudest` keeps the largest over each shape's `TruePeakMeter::at`), analysis (`analysis.md`) and
  the vault's `pcm_of` (`vault.md`) follow.
- **Positions stay on the clock of the rate the track opened at** (`MediaInfo::spec.rate`): `position`, `seek`,
  `duration` and `playable` count opening-rate frames; a block at another rate advances it rescaled
  (`on_the_clock`, carrying the remainder); `Frames::rescaled` is the one conversion. `TrackState::source`
  stays the opening spec, so MPRIS, phones, Discord and `heard.rs` convert by its rate.
- **A chained Ogg is walked at open and seeks across its links.** `ogg::chain` reads the last page (8 KiB of
  tail, else 64 KiB) and walks pages only where its serial differs from the first's; each run of
  beginning-of-stream pages starts a link whose Vorbis or Opus identification names its rate (`Prescan::chain`).
- **An Ogg stream's length is its last granule less where its granules start and less Opus's pre-skip**, chained
  or alone. The start is the first audio page's granule less what its packets finish
  (`granules_before_the_audio`), read for an unchained seekable file by `ogg::started_at` without walking it
  (`Prescan::ogg_start`). A stream with all audio on one page cannot tell a start offset from padding and reads
  as the reader decodes it. The chain's length replaces the first link's as `duration` and `playable` end.
- **Links after the first trim their own priming and padding**: padding as symphonia's packet trims name it
  (`Trims`), priming as the track's delay (`Coded::priming_within`), and music starts that delay after the
  reader's stamp on the first packet (`Coded::place_the_link`), not after `track.start_ts`.
- **A seek lands by link** (`seek_along_the_chain`): behind the reader it reopens at the head
  (`container::reopened`), walks packets to the link, converts the asked position into the link's own frames
  once, and seeks and skips inside it (`Landing::InALink`, `Decoder::skip_decoded`), so a link at another rate
  lands exactly.

### Robustness

- **Hand-rolled parsers never allocate what a header declares**: read `declared.min(MAX_…_BYTES)` (a `take`
  growing only as bytes arrive), then seek absolutely past the claimed element.
- **What can crash symphonia is guarded where the prescan sees it**: `container::open` refuses more channels
  than a WAVE layout holds (`Error::TooManyChannels`) or `riff::a_mask_the_decoder_cannot_widen`
  (`Error::ChannelMaskNotRepresentable`); `caf.rs` checks CAF's declared values first
  (`Error::PacketTooLarge` and siblings).
- **An undecodable packet plays as the silence it would have lasted** (`PacketSpan` names the length, else
  `Coded::last_lasted`), at most `SILENCE_HANDED_OUT_AT_ONCE` frames a block.
- **Holes are counted and an all-holes stream refused**: `SILENT_PACKETS_BEFORE_REFUSING` failures with no
  packet ever decoded is `Error::PacketUndecodable`. `Decoder::refuse_holes` makes the first hole that error,
  so the vault refuses a damaged source (`NotValidated`).

### Seekability, spools and streams

- **A non-seekable source is spooled; only one too long to spool is read from its head.** `container::open`
  reads into memory up to `SPOOLED_AT_MOST` for `SPOOLED_WITHIN`; ending inside both, it opens seekable. Reads
  go through a `Carrier` (a `resonate-head` thread), so a stalled read is waited on only for the remaining
  budget and its bytes follow the head later.
- A still-arriving stream goes onto disc: `spool::Spool` is an unnamed unlinked file under `TMPDIR` else
  `/var/tmp` (`/tmp` is tmpfs on Arch, Fedora and Flatpak), copied by a `resonate-spool` thread up to
  `SPOOLED_ON_DISC_AT_MOST` or the volume's room less `LEFT_FREE_ON_DISC`, whichever is less. A known length
  that does not fit is refused before a byte is written (`spool::Refusal::NoRoom`; it plays from its head, but
  a DSD or Monkey's Audio file is `Error::NoRoomToSpool`). symphonia gets the `Spooling` side
  (`is_seekable() == false`).
- **Once all has arrived it can seek:** `Decoder::settle_the_spool` reopens it as seekable `Unspooled` at the
  old frame; the engine asks every pass (`Engine::settle_what_was_spooled`) and republishes the digest so MPRIS
  `CanSeek` follows. One cut short never claims to be whole. DSF, DSDIFF and Monkey's Audio are read by
  seeking, so too long for memory they are spooled whole on disc with the open waiting
  (`spooled_whole_on_disc`), else `Error::ReadBySeeking`.
- **A live stream is never spooled.** `MediaStream::is_live` (no end, arrives no faster than heard):
  `open_spooling_within` keeps `LIVE_HEAD_HELD` for the prescan and reads the rest as it plays, since a spool
  reading ahead outran the broadcast and ended the song. `MediaInfo::is_live` carries it: it plays at 1×
  whatever the chosen speed (`Decoded::live`), a pause is a stop, and a play reopens it at what is being sent
  then (media keys and bus included).
- **A spool may be fed from outside the open, and then it is the stream.** `Arriving` is a spool with no copy
  thread: its owner `take`s bytes, ends it `ended` or `stopped` (an `io::ErrorKind` every reader meets once
  caught up, never an EOF; dropping it unended stops it as a broken pipe), and hands out readers from the first
  byte (`media` for a decoder, `followed` for whoever keeps the bytes). `MediaStream::spool` names it, so no
  read deadline wraps it and `open_spooling_within` reads its head where it lies
  (`ARRIVING_HEAD_AT_LEAST`): all arrived opens seekable; else it streams and settles later. It needs
  `ROOM_AN_ARRIVAL_NEEDS` on its volume (length unknown) and refuses bytes past its ceiling. The library feeds
  one from a downloading delivery (`providers.md`).
- **An arriving song's row follows where it is kept and the decoder never notices**: `Command::Relocate`
  renames the row while the open decoder reads on, so a song landing mid-play is heard byte for byte with one
  open and no gap; one whose arrival stops fails as `Cause::Unreadable` and the queue plays on.
- **Until it can seek, a track keeps its stream.** A rebuild discards ring and carry and seeks the decoder
  back, which is impossible here. `Engine::seek` refuses with `codec::Error::NotSeekable`
  (`Cause::CannotSeek`) except to the start; a stream-rebuilding setting goes through
  `rebind_where_it_stands`, owed until `settle_what_was_spooled` pays it. Graph-forced rebuilds (device gone,
  renegotiation, stalled discard) happen at once.

### Cue sheets

- **A cue track is a window on a file; the window lives in the decoder.** `Decoder::open_span` seeks to the
  span's start, stops at its end and rewrites `MediaInfo::duration` to the span length, so upstream sees a
  short file. `self.position` stays absolute; only `position()`/`seek()` convert. `probe_span` is `probe`
  through the same cut.
- A sheet's 1/75 s unit is a `sector`, never a frame (`CueStamp::at` is the one conversion). `confine` writes
  the row's own `TagSet` over the file's where a cut names the span's start (`CueFile::cut_at`; the scan uses
  it too).
- `cue::cut_for` finds the cut: the file's embedded `MediaInfo::cue`, else the sheet beside a local file
  (`<stem>.cue`, then `<name>.cue`) whose `FILE` line names it as scan matching does (`library.md`) or whose
  only cut it is, else one within `DEEPEST_FOLDER_A_SHEET_NAMES` folders above (`cue::above`).
- **Track start is a type:** `CueTrack::start` is a `CueStart`, `Written(CueStamp)` for text sheets or
  `Sampled(Frames)` for a FLAC `CUESHEET` block (never rounded to a sector). `MediaInfo::cue` is a Vorbis
  `CUESHEET` comment, else the binary block (`flac.rs`), else chapters (`container::chaptered`).
- **Matroska chapters are read by the prescan and hidden from symphonia**, which refuses an `EditionEntry`
  without `EditionUID` (ffmpeg omits it).
- The lead-out is `CueTrackKind::Data`: `audio_tracks` skips it, `span_of` reads its offset as the last audio
  track's end.
- **Sheet edge cases, settled once.** A track belongs to the file its `INDEX 01` is in (EAC appends gaps). A
  pregap inside one file heads the track it leads into (`CueTrack::heard_from`; `PREGAP` is not read). A track
  whose `INDEX 01` is unreadable, or starts at or before the one ahead in its file, is dropped. A `FILE` line
  may name a folder below its sheet (`cue::folder_named`).
- A sheet is read as far as it parses and never fails (only the source and `LARGEST_CUE_SHEET` raise an
  error). Text goes through `resonate_core::text` (`rust-style.md`); a renamed sheet is written back in its
  code page.

## DSD

- **The carrier rate is what the workspace sees, DoP or decimated.** `SampleRate` caps at `MAX_HZ`, so
  `DsdRate` holds the native rate and `carrier()` is `hz / 16`: DSD64 is 176.4 kHz `S24` stereo either way.
  DSD512's carrier is out of range: `RateNotRepresentable` at open.
- **`Packing` is the guard.** It is on `MediaInfo` and `OutputPlan`; `untouched`, the sole constructor of
  `DopMarked`, writes `resample`, `equalisation`, `gain`, `dither_to` and `shaping` as literals, so there is
  no path from a packed source to a staged plan.
- **DoP is opt-in, off by default** (`EngineConfig::dop`): DoP into a DAC that does not decode it is
  full-scale white noise. Gate on `SinkInfo::supports` exactly, never `best_spec_for` (its widest-format
  fallback truncates DoP to S16 noise; a layout fold rewrites markers). `Decoder::set_output_format` means
  samples in that format and clears packing; DoP only via `deliver`.
- **An all-zero DSD byte is negative full scale, not silence.** DSF final-block padding is truncated to the
  declared sample count; the decimator history is primed with `DSD_SILENCE`; a seek gap is filled from
  `Packing::silence`.
- **The ring is told what wire silence is** (`Silence`: `Unmarked`, or `Marked` with a four-byte word and its
  alternate; sole constructor `Packing::silence`; `Copy` and allocation-free for the RT thread). **A gap is a
  gap however opened**: a dry ring would lose a DoP DAC's lock, so `fill` pads the rest of the quantum after an
  underrun, except at a track's end (`Discard::finished`). The marker alternates by the decoder's absolute
  frame (`Silence` by its own count) and is read off audio by sign (`dop::packed`), so both gap edges are exact
  (`Silence::follows`, `RingConsumer::realigned`).
- **A gapless handover between DoP rows carries the marker on.** The entering decoder starts at frame 0,
  which after an odd leaving row would repeat the marker (a DAC may read lost lock), so `hand_on_to` tells it
  `Decoder::mark_next_with` the leaving `Decoder::marker_due`. The DoP ring's turn steps nothing, and
  `Engine::may_hand_on` refuses DoP only where the decoder is away and cannot name its marker.
- **Starve cost is counted in frames, apart from faults**: the ring adds unfed frames to one `AtomicU64`
  (never for a track's short last chunk), `RingMonitor::went_without` swaps it out before the fault is raised,
  and `Event::Underrun` carries the frames missed since the last one told (`RtFault::Dropped` only counts).
- **Decimation is at the modulator's level unless PCM's is asked.** DSD full scale is 50% modulation, so it
  decimates about 6 dB quieter. `EngineConfig::dsd_like_pcm` (off) makes `plan_for` add `DSD_MODULATION_DB`
  wherever it decimates, capped at a known peak and ridden by the true-peak guard where none is known. A DoP
  plan is never raised. `retune` sets the gain through the same `replay_gain_as_planned`, so volume and
  ReplayGain changes keep the raise.
- **Decimation is a conversion; DoP returns once nothing blocks it.** `plan_for` reads the source's `Packing`,
  not its spec: `DopMarked` delivered as samples is `OutputMode::Converted`. `retune` asks `packs_again` and
  rebinds into the marked plan where `dop_survives`; a retune DoP still survives leaves the stream open and
  only updates the ring's heard level for mute.
- **DST-compressed DSDIFF unpacks into the stream an uncompressed one would be** (`dsd::unpacked`,
  `dst::Unpacked`; `FRTE` gives the frame count, absent it is `DsdChunkMissing`, and an inflated count is
  bounded to what fits by `frames_that_fit`). The frame index is found as reached (`dst::Walk`). A frame that
  will not unpack, or is longer than `PACKED_FRAME_AT_MOST_RAW_FRAMES` raw frames, plays as one frame of
  `DSD_SILENCE` (DSD counts no holes). `dst.rs` is ISO/IEC 14496-3 subpart 10 as FFmpeg reads it.
- **A DSD file's tags are read whole** (ID3 to its declared length up to `MAX_METADATA_BYTES`, since a flat cut
  made symphonia refuse a large cover; DSDIFF `DIIN` fills only what ID3 left empty; the last `ID3 ` chunk is
  the one read). The tag writer writes both containers' ID3 and leaves `DIIN` but for a removed field
  (`library.md`).
- **Channels are placed where the file says, never by count** (`dsd::placed`, DSF channel type, DSDIFF `CHNL`;
  a disagreement gives an unnamed layout by count). **DSF bit-reverses, DFF does not** (DSF `fmt ` `1` is
  LSB-first, `8` MSB-first; the wrong order is distorted music, not an obvious failure).
- **The decimator is the codec's own** (layering forbids `resonate-dsp`): Kaiser-windowed sinc, decimate by
  16, 512 taps at DSD64 **growing with rate** (`fir_bytes_for`) so the transition stays as narrow in hertz.
  Cutoff 45 kHz absolute (shaped noise rises steeply above 30 kHz), at least 90 dB at output Nyquist, then a
  DC blocker. It overshoots a step into all-ones, so full scale saturates at 8 388 607 (a 24-bit wire reads
  8 388 608 as negative full scale).

## Sources

- **`LocalFiles` is the local provider**, replaced under `SourceId::local()` by the vault's `VaultFiles` where
  a vault is open (`vault.md`). Other `MediaLocation`s are refused by name unless a provider is registered. A
  provider returns `Read + Seek + Send + Sync` and says whether it seeks; forward-only is spooled.
- **A non-filesystem provider is waited on for `Sources::OPENED_WITHIN` only.** The local source opens in line
  (a scan opens hundreds of thousands), any other on a `resonate-open` thread, else `Error::OpenTookTooLong`.
  The abandoned call is not stopped, so a provider puts its own deadline on the network.
- **Reads likewise:** a `Deadlined` stream sends reads and seeks to a `resonate-read` thread, waited for
  `Sources::READ_WITHIN`, else `io::ErrorKind::TimedOut` and the track fails instead of hanging. A read costs
  one copy and no allocation once warm (the buffer travels with the request, up to `LARGEST_READ_ASKED`, since
  the thread may outlive the call). The local source is never behind it.
- **A network stream of known length is seekable** (`resonate_fetch::Seeking` asks by `Range`;
  `providers.md`), probed off its head and seeked in place, never spooled.
- **A stream is asked for with what its song is shown by** (`StreamRequest::shown`, a `SongShown`: artist,
  album, `Cover`), beside `media_name`; only sinks with screens read it (`cast.md`, `upnp.md`). The `Cover` is
  read when a backend asks and never by the engine. A track keeps the one it made, so a seek's fresh stream
  reads no file again; a moved file gets a new one.
- The picture resolves through `Sources`'s `Covers` seam (`Sources::covered_by`, beside `StandIn` and
  `Hinting`): the catalog's cover first (`Library::covers`, vault JXL through `Vault::picture`; `Hinted` over
  `Catalog::pictured` on phones, matching the order the UIs show it), then the file's embedded picture, then
  `Sources::fallback_cover` (the desktop's folder picture, `FolderCovers`). It is asked once per song, off the
  engine thread, and a failing or slow seam never stops or delays playback.
- **Every track opens off the engine thread.** `Engine::start` hands the row to an `Opening` (a
  `resonate-track-open` thread running `Unwrapped::open`) while commands are answered (play and pause change
  whether it plays, seek moves its start, stop, load and skip drop it), publishing `Loading`.
  - **A seek asked in time waits for the rate:** `Command::SeekToMoment` carries a `Duration`
    (`OpensAt::Moment`), turned into frames by the rate the stream opens at, so a caller that cannot know it (a
    service song) never guesses; on an open track it is `Command::Seek`.
  - The command that began an opening is answered by its landing (`OPENING_ANSWERED_WITHIN`, or being dropped,
    answers `Ok`). A failed landing nothing waited on is passed over while playing (`Engine::fail`), else
    `Event::Failed`; an unanswered thread exit is `Error::OpenerStopped`.
  - It is published as what it will land as: `Buffering` while the transport means to play, else `Paused`.
- **A track that cannot seek decodes off the engine thread** (its bytes arrive with no deadline).
  `Track::next_block` lends the decoder (`lending::Decoding`) to a `resonate-decode` worker; the engine answers
  `Block::Awaited`, `fill` returns `Filled::WhenTheSourceAnswers`, the answer is taken next pass. A delivery set
  while away is applied on return; an unanswered worker exit is `Error::DecoderStopped`.

## Transport

### Gapless

- **Rows of one format play on gaplessly; a boundary that moves the format drains.** Samples are untouched, so
  there is no setting. While playing and within `OPENED_AHEAD_BY` of a row's end, `open_ahead` opens the row a
  natural advance lands on (`Queue::follows_naturally_after`: the next waiting or in-order row, the same row
  under repeat-track, the first on a wrap only without shuffle) as an `Ahead`.
- **`Engine::hand_on` keeps the stream only if the landed row's plan does** (`keeps_its_stream_for`: same
  stream, packing and ring depth, the depth weighed with the *entering* chain's block,
  `OutputPlan::frames_a_block_becomes`, so a rate jump that would never fit the ring drains and reopens).
  Kept, the entering `Track` replaces the leaving one with no flush: a plan `same_shape_as` the open one only
  sets its gain (`retune_for_the_entering`); any other goes through `swap_chain`, which hands the old held
  frames on and carries the resampler or convolver across where it can.
- **The entering row's gain steps on its own first frame.** What the chain holds ahead of its gain stage (up to
  about 390 ms at Very high) is the leaving row's, so the gain is set after it
  (`Chain::set_gain_after_what_it_holds`); a carried front's new back is built at the leaving row's gain and set
  the same way (`swap_chain_turning`).
- **What a chain holds is its latency less what a stage has yet to fill, plus what it holds past it, rounded**
  (`Chain::frames_it_holds`, `frames_short_of_its_latency`, `frames_past_its_latency`, each at the rate the
  chain ends on). `Restore` hands on a hop at a time, so it holds every frame not yet handed on (`frames_held`).
  A true-peak guard built behind a carried front swallows its first `delay` frames.
- `GainStage` queues up to `STEPS_WAITING_AT_MOST` steps, each on its own frame; `gain_amplitude` answers the
  last step and `frames_before_the_gain_settles` how far off it lands, so the announced step and the boundary
  are one frame. A gain asked while a step waits joins it; a seek takes every step at once.
- The ring is told the frame (`RingProducer::turn_at`: rendered and heard amplitude together), so the consumer
  steps both there; a `hear_at` asked later outranks the step through the ring's turn count.
- **A volume, mute or ReplayGain change asked while a boundary waits reaches each side at its own gain**:
  `retune_for` plans each leaving `Track` too and calls `RingProducer::hear_across(leaving, entering)`.
- **A handover is a `Boundary`, and until the graph has read past it the leaving row is what is heard**: the
  queue has not advanced, `current`, the digest and the sleep timer read `heard_track`, and `position` counts
  the leaving row's end less what lies between the graph and the boundary (`reach_the_boundary` before every
  fill; `until_the_boundary` wakes the loop).
- **Boundaries wait one behind another** (`Engine::boundaries`, oldest first, at most
  `TURNS_WAITING_AT_MOST`), so a run of short cue cuts plays with no gap. The further row is
  `follows_naturally_after(boundaries)`, reckoned without moving the queue (a wrap under shuffle reckons
  nothing). A row ending before the stream has opened waits for the next rather than draining
  (`waits_while_the_ring_holds`).
- Reached, `pass_the_boundary` raises `TrackFinished` and `TrackStarted`, advances the queue as a natural skip
  (a seek counted where the row repeats), resets heard floor, renegotiations and failures, and pauses where the
  sleep timer ends here, so MPRIS, played counts and scrobbles follow the frame heard.
- **A queue edited so a waiting boundary would enter another row takes that row away at once**
  (`take_away_what_no_longer_follows`, after every command, weighs `Track::plays`): it splices away what was
  written past the boundary, drops the later ones, holds `PastTheBoundary::TakenAway` and opens the row now
  following; at the boundary it starts that row afresh, so no frame of a removed, moved or cleared row is
  heard. Where the graph is already past it or a splice is under way, nothing is taken away and the queue
  starts the row afresh as ever.
- **Anything that rebuilds the row first takes the boundary back** (`take_the_boundary_back`: rebind, an
  accepted seek, `Previous`, a lost graph, a failure not the entering row's). The leaving `Track` returns at its
  heard position, the entering one is dropped and the output is `rendered_for_another`, so no seek reuses it.
- **A refused seek leaves the boundary alone**: `judge_the_seek` weighs it against `seeking_track` (the leaving
  row) and answers `SeekOutOfRange` or `NotSeekable` before anything is taken back; `SeekBy` takes it back only
  to move to the next row.
- **A failure of the entering row waits for the graph to reach its boundary**
  (`drop_what_lies_past_the_boundary` splices off only what was written past it,
  `PastTheBoundary::Failing`, then `fail_what_waited_for_the_boundary`), so the leaving tail is heard whole. A
  row failing before its frames passed the chain's latency leaves the leaving row's tail in the chain: once the
  ring has room for `max_flush_frames` the pump flushes it (`hand_on_the_leaving_tail`) and then splices. Where
  it cannot be spliced, every boundary is passed first.
- **Refused handovers drain:** the ring drains, the graph is asked to drain and the engine waits
  `StreamEvent::Drained` (`SinkStream::latency` on the wall clock as fallback), then the next row opens (`start`
  takes the `Ahead`), so bit-perfect wins wherever rate, word or channels move. Also refused: a sleep timer
  ending here, a sleep fade, an owed rebind, a draining or discarding ring and an eighth boundary. A splice,
  reshape, ramp or unlanded opening waits while the ring holds more than `HANDED_ON_WHILE_THE_RING_HOLDS`, or
  before any stream opened.
- **A splice asked while a boundary waits is owed** (`Engine::splice_the_back`): the new back is built at the
  entering gain alone, so run over the leaving tail it would render it wrong; by the time the boundary is
  passed the gain step has been taken on that frame.
- A stream takes every instruction through one `StreamCommand`, keeping drain, `set_active` and `close` on one
  ordered channel to the loop thread.

### A turn inside a track

**A rate or channel turn partway through a track is a boundary inside the row.** On `Block::Reformatted` the
engine sets `Track::sounding` (what chain and plan are built for; `Track::clock` stays the opening rate) and
weighs the new plan against the open one.

- Same stream, packing and depth: the chain is swapped in place (a new source never carries the front), held
  frames handed on first. Where they could never fit the ring (a convolver's flush is its response and a
  partition, up to ten seconds; `Output::could_ever_take_what_the_chain_holds`) the turn drains instead of
  waiting for ever.
- Otherwise the chain is flushed, the ring drains (`Output::ends_at_a_change`), and `settle` rebinds where the
  decoder stands, no seek, `Entering::Whole` (`Track::at_a_change`), handing the drained stream to reshape.
  Converting into the old stream was rejected: it would lose bit-perfection for the rest of the track.
- A turn before anything was heard rebinds at once; a seek into a section of another shape turns the same way.

### Fades, stops and pauses

- **Bluetooth headphones can be kept from cutting the start; off unless asked** (they power the radio down
  when nothing is sent). `BluetoothWake` touches only a sink `SinkInfo::is_bluetooth` names: a pause fades the
  ring out instead of standing the stream down (real silence, marked word for DoP, until `awake_for` passes);
  a stream starting on a slept link opens on silence (`RingProducer::lead_in`; slept means `Engine::sounded`
  older than `LINK_NAPS_AFTER`, so a track change pays no lead).
- **Nothing the listener does cuts the waveform; it fades over `FADED_OVER`.** `Fader` is shared by the ring's
  ends: the producer asks for silence or sound, the consumer walks `level` a frame at a time, then feeds silence
  without consuming (`is_quiet`). The DoP ring is never scaled (a multiplied marker is noise) and goes quiet at
  once on marked silence.
- **Pause** stands the stream down once the consumer is quiet (`finish_fading`), or once the graph stopped
  pulling (`Output::has_gone_quiet`: no pull for `PULLED_WITHIN` since the fade began or the last pull, the
  retiring output's pulls noted too), at the latest `QUIET_WITHIN_AT_MOST`. A late callback still hears the
  fade: a shorter deadline closed the stream first, a click.
- **Stop, track change and every rebind** retire the output (`Engine::retiring`): fade out, close once quiet.
  `promote` opens no new stream until then: a player holds one stream of its own at a time, so a pinned rate or
  exclusive sink never carries two at differing rates.
- **Seek in place** fades old out, new in. A stream opened mid-track is `Entering::FadedIn`; at a track's start
  it opens whole so a bit-perfect first frame is untouched. Only a pulled stream fades (`Output::is_sounding`).
- **Shutdown publishes the last position, then retires any sounding output** with Stop's fade and limit.
  `Player::stop_engine` closes the command channel and joins even while another reader holds the player.

### Volume and mute

- **A volume or ReplayGain change is heard at once, on what the ring holds.** The consumer trims each frame by
  level-to-be-heard over level-rendered-at: `RingProducer::hear_at` stores the level to be heard;
  `render_at(amplitude, ahead)` announces the exact frame from which the chain renders at a new one. The gain
  stage steps; the ring is the only ramp (over `FADED_OVER`). The DoP ring is never trimmed.
- **A frame is never raised past `RAISED_AT_MOST` times the level it was rendered at**: a raise lifts the word's
  rounding and dither with the music (a volume scrolled up from zero turned near-silent frames into
  full-scale noise). Past it the rest is heard as newly rendered frames arrive, and the climb never passes its
  target.
- **A mute is the ring's, not the chain's.** `SetVolume(Volume::MUTE)` sets `Engine::muted` and leaves
  `EngineConfig::volume`, so the chain renders at the volume that returns. The PCM ring ramps to zero, DoP
  feeds marked silence, unmuting is heard at once, bit-exact. `PlayerState::volume` and the device's turn read
  `Engine::heard_volume`; a device's own reading clears the mute.

### Splicing a retune

- **An equaliser, balance, channel-swap or polarity change is heard within a few pulls: what the ring holds is
  rendered again from the frames that made it and spliced in.** Not on the pull side: the ring holds sink words
  after dither, so the callback would run the whole back.
  - The chain's *back* (crossfeed, equaliser, gain, balance, guard or `Overs`, dither; `then_the_back` marks
    where it starts) is fed by its front, and every frame entering it is kept in a `Recall` (f64 at the sink
    rate, `ROLLED_IN_BEFORE_A_SPLICE` and a block deep, at most `LARGEST_RING` bytes).
  - On `Retuning::Back` over the same front (`OutputPlan::fronts_alike`), `Output::splice_the_back` takes a
    point (`RingProducer::splice_point`: the graph's read position plus `SPLICED_AHEAD_AT_LEAST` or two of its
    pulls), builds a fresh back (`build_the_back`), runs it from `ROLLED_IN_BEFORE_A_SPLICE` before the point so
    its filters settle, **then takes the point again** (`splice_after_rendering`), since building a long room
    response and rendering a deep recall can take longer than the lead.
  - It blends `SPLICE_BLENDED_OVER` from the words already written (`widen_what_was_written`), writes
    `WRITTEN_BEFORE_A_SPLICE_IS_PUBLISHED` behind everything held, publishes `splice(at, to)`, then writes the
    rest, so writing never eats the lead.
  - **The consumer passes over `to - at` frames from wherever it reads, never only what is left before `to`**,
    so a consumer reaching it late still gets the frame an unspliced ring would have given. A ring holding
    fewer passes over all it holds, which is what a cut (`drop_what_lies_past`) needs.
  - The front rejoins the new back (`Chain::rejoined`): no resampler or convolver is rebuilt and the decoder
    never seeks.
  - **The ring keeps room for it**: rtrb is `1 + RINGS_OF_ROOM_A_SPLICE_MAY_TAKE` rings deep, `free_frames`
    still fills to one; `held_frames` (stale excluded) is what positions, priming and the run loop read, the tap
    reads `written_ahead_of_the_graph`, the recall counts heard frames (`heard_as`).
  - **One splice at a time**: a change asked meanwhile is owed (`Output::splice_owed`, ticking at
    `SHORTEST_TICK`). Where none can be made (DoP, a draining tail, a ring short of the blend, a discard in
    flight) the chain is retuned or reshaped and heard a ring later. Overs are counted again.
- **A listening test of restoration, resampler or dither runs two chains side by side and switches by the same
  splice** (`eq.md`'s *The listening test*): the other arm is fed every block, keeps a `Recall`, and a switch
  lays its frames from the splice point. No stage is rebuilt, no seek, the callback untouched.

### Seeking

- **A seek does not reopen the stream.** rtrb cannot drop unread frames, so the ring carries a discard epoch:
  the engine bumps it and stops writing, the graph thread drains on its next callback and acknowledges, the
  engine refills; no acknowledgement within `DISCARD_TIMEOUT` is a stall and rebuilds the stream. A seek while
  paused reopens (a graph not calling `process` never acknowledges; a pause after an in-place seek is
  `Unanswered::NothingPulling`, not a stall). A sink switch reopens.
- **A stream holding seconds past the ring is rebound instead, and paused unfaded** (`SinkStream::downstream`
  is `Downstream::Seconds`, a network renderer, `upnp.md`): a discard would be heard only after what the device
  holds. A change of what is rendered (equaliser, ReplayGain, levelling, a test arm) is spliced into the ring
  then owes a rebind at the heard position, waiting 300 ms for a further change (`downstream_restart_due`). A
  volume change is the device's and owes none.

### A-B loop

- **The loop is held on the playing row in media frames and wraps inside the fill without touching ring or
  chain.** `Command::Loop(LoopEdit)` sets A, sets B (from the head where no A), nudges an end by
  `LOOP_NUDGED_BY` or clears. `Loop::edited` is the whole arithmetic: within the song, never shorter than
  `SHORTEST_LOOP` (`LoopTooShort`), a start past B drops B, a nudge with nothing is `NoLoop`, a closed loop on a
  row that cannot seek is `NotSeekable`. A and B are source frames, so it holds at any speed.
- The fill writes no frame past B (`frames_before_the_seam`); at B `wrap_the_loop` seeks the same decoder back
  to A, keeps ring, chain, plan and stream, and notes a `Seam`. The published position counts back from it while
  unheard, as from a boundary; `reach_the_seams` steps `PlayerState::seeks` once heard, so a pass is a seek to
  `Listening`. A splice moves later seams by the stale run (`follow_the_seams_past_a_splice`); an in-place seek
  drops them.
- **The seam is crossfaded over `LOOP_SEAM_BLENDED_OVER`** because the jump is a step (`tail_past_the_seam`
  into A's first, `blend_the_seam`); every other frame is bit for bit the file's. DoP is never blended: the
  marker parity is carried over and the cut lands on a DSD byte.
- **A loop ends with its row** (held on the `Track`). An accepted seek at or past B clears it, a refused one
  leaves it. A B at the song's end wraps on the decoder's end; a closed loop opens no row ahead; a B set behind
  the read point jumps at once. `TrackState::looped` publishes it.

### Reshaping a stream instead of reopening

- **A rebind on the same device reshapes the held stream where the backend can.** `rebind` retires
  `Retire::HandingOnItsStream`: the old ring fades out, and once quiet the stream (active, not deaf; drained
  included) moves to `Engine::kept`. The new output is built as any rebind builds it, and `promote` hands the
  kept stream to the `resonate-stream-open` worker with the new consumer; `SinkStream::reshape` answering
  `Reshaped::Refused` (source handed back) closes it and opens as before. The gap is the fade and priming, not
  a connect and negotiation.
  - A kept stream nothing takes is closed (`let_go_of_a_stream_nothing_will_take`); stop, track change and
    every other retire close it.
  - A reshaped stream keeps its words and stream volume where the format stands; where it moved, a
    `FormatChanged` is owed within `RESHAPED_FORMAT_SETTLED_WITHIN`, else `rebind_on_a_new_stream`.
  - **Events the kept stream raised are read once reshaped** (`heard_while_kept`, `Came::Reshaped`): a
    `VolumeChanged` always, a `FormatChanged` only where the reshape asked for the spec it already had (the
    callback writes silence against a settlement nothing will repeat); where the spec moved, an old one would
    turn the stream back.
  - `SinkStream::reshaped_by` gives a stream its `Reshaper`; one given none refuses
    `Unreshapable::Unsupported`. The phones and WASAPI have one (`windows.md`).
- **PipeWire reshapes by handing its callback a new feed and offering new formats.** The loop
  (`ActiveStream::reshape`) pushes a new `Feed` (a `Cycle` and the source) over a queue; the callback swaps it in
  and pushes the old one back, so rings are freed on the loop (`Handing::let_go_of_the_spent`, called every pass,
  WASAPI and Core Audio loops too). Where the spec moves, the loop counts a new `Asking`, stores the verdict
  against it (silence until settled), repoints `param_changed`'s asked spec and calls `update_params`.
  - **Each `Cycle` is built for one `Asking`**, so an old ring never reaches a format asked since, whichever of
    the graph's verdict and the callback's swap lands first.
  - **A drained stream is revived, not reopened**: `set_active(true)` clears the drain state from libpipewire
    0.3.50. One asked to drain and not yet drained refuses `Unreshapable::StillDraining`.
  - **`NO_CONVERT` is not weighed**: libpipewire's `stream.c` never reads it from 0.3.50 on, so converted and
    not reshape.
  - Refused: another target, `realtime` or latency (connect-time), a pinned rate that moves or a pin switched
    (`node.rate` needs `pw_stream_update_properties`, unwrapped by pipewire-rs; `BLOCKED.md`), a feed not yet
    taken, formats the graph will not take.
- **The phones reshape by handing their callback a new source** (`mobile.md`'s *Output*,
  `output/handover.rs`). RemoteIO runs one shape (route rate, stereo `F32`), so a reshape is the new source, a
  fresh `Drain::new()` (an old request would stop the unit while it primes) and, if the route's rate moved,
  `Hardware::reformat` told as `FormatChanged`; any other shape refuses `AnotherFormat`. Oboe keeps its stream
  only while the request matches the shape, device and `Way` it opened in (`Opened::refuses`), since its shape is
  fixed at open (`BLOCKED.md`). Both refuse `StillHandingOver` while the last source is untaken, `NoStream` with
  the output thread ended; the engine's `set_active(true)` restarts a drained one.
- **Leaving or returning to unity gain and switching the equaliser reshape the chain in place** where no splice
  is possible. `OutputPlan::same_shape_as` retunes; `becomes_on_the_same_stream` (same stream, packing, remix,
  resample, impulse pointer, and under a resampler or convolver the same restoration and sing-along) builds the
  chain on the engine thread and swaps it under ring and consumer.
- **Resampler and convolver are carried across, not rebuilt** (a fresh resampler steps a steady level; flushing
  a convolver puts its whole decay, up to `LONGEST_IMPULSE`, ahead of the music): `carries_the_front_into`,
  `Chain::take_the_front` (stages through the last `is_carried_across_a_reshape`), the rest flushed into the
  ring, `build_chain_after`. A restoration switch under one of them rebinds; volume and ReplayGain never do.
  Dropping the equaliser eases it out first (`finish_reshaping`; `eq.md`).
- **A setting asking for the stream already open does not reopen it** (`Engine::keeps_its_stream`, for
  `SetBitPerfect`, `SetDop`, `SetBuffer`). **A setting the open plan does not read leaves it alone**
  (`keeps_its_plan`, `renders_alike`); where the chain reads a setting when built (`ReadBy::reaches_into`:
  quality and phase under a resampler, dither kind) it reopens. Choosing the bound device reopens nothing.
  `node.rate` is set as the stream opens, so switching graph rate reopens.

### Following the graph

- **A backend whose offered formats moved asks the engine to follow** (`Command::FollowTheFormats`, the phones
  alone). The first survey answered after it settles it (`follow_the_formats_it_was_told_of`, reopening only
  where the plan leaves the stream). A desktop `SinkChange::Reformatted` only resurveys, so another client
  moving the graph never rebinds this stream.
- **A renegotiation converges because the next plan asks for exactly what the graph answered**: `downgrade`
  hands the settled spec to `plan_for`, written into `OutputPlan::stream` whole (writing source channels back
  made the two trade turns forever). `MAX_RENEGOTIATIONS` fails the row with `Error::Renegotiation`.

### The run loop

- **It waits on every channel that can change its mind; the ring sets the timeout**: half what the ring holds,
  floored at `SHORTEST_TICK`, capped at `PUBLISH_TICK` while `Watched::Closely` (a window's 60 fps), at
  `LOOSE_TICK` while `Watched::Loosely` (a phone in the background; the desktop sets it when hidden,
  `watched_as_seen`). The flag is one process-wide atomic.
- **A front end gone away deepens the ring**: `EngineConfig::unwatched_buffer` (zero on desktop,
  `UNWATCHED_BUFFER` on phones) sizes ring, tap and recall past `buffer`, at most `LARGEST_DEEPENED_RING`, and
  `fill_as_seen` fills to the buffer's depth while `Sight::InSight`, to the deepest while `Sight::Away`.
  `Sight` is apart from `Watched` because an iPhone is watched loosely in the foreground too. Away, the engine
  naps up to `DEEP_TICK`, unless something awaits a turn (`awaits_a_turn`), and looks at a discard each
  `PUBLISH_TICK`.
- **The reader primes at half the buffer's depth, never half the ring's** (`primes_as_a_ring_of`), or it would
  stay silent for good after a discard.
- The published position is then up to a second old, so a front end reads `Player::state_run_on`, never past
  the end nor more than `RUNS_ON_AT_MOST`. `IDLE_TICK` with no stream, `AT_REST_TICK` at rest.
- A disconnected receiver reports ready for ever, so `changes` is dropped and `Output::deaf` set on first sight,
  and an ended survey worker is taken out (`Surveying::awaited`). `run` is two loops because a `Select` borrows
  receivers and the stream's lives in the `Output` that `&mut self` methods replace (`unsafe_code = "forbid"`).
- **A fill is a slice, not a loop to full**: `Engine::fill` works at most `FILLED_IN_ONE_GO` and answers
  `Filled::ForNow`, so pause or stop is not held behind a deep ring's priming.

### Sinks, streams and binding

- **Sinks are surveyed mid-stream on their own thread** (`Surveying`, `resonate-sinks`), one in flight; a
  change meanwhile asks again on landing. A panicking surveyor ends the worker, and a row waiting is bound in
  line. With no thread, enumerate in line only while no stream is open, under `SINK_TIMEOUT`.
- **`Player::new` answers before the first survey**: the engine publishes the settings and opened state
  (`PlayerState::opened_under`) first, so no reader sees full volume for a player opened otherwise; then surveys
  before taking a command. A one-off reader waits with `Player::sinks_once_surveyed`.
- **A bind reads the published sink list; only an announcement refreshes it** (`select_sink` runs on every
  track change; enumerating there would add `SINK_TIMEOUT` against a dead daemon). A list with no announced
  change since the survey answered is current (empty means `NoSink`). A stale list with devices is bound from,
  and the answer moves the stream (`follow_the_sink_it_would_choose`). A list known wrong is not bound from:
  `wait_for_the_survey` keeps the row in `unbound`, publishes `Loading`, and the command answers `Ok`. **A
  setting kept while a row waits for a device answers `Ok`** whatever the survey's timing.
- **Every stream opens off the engine thread** (`Backend::opener`, `Streaming` on `resonate-stream-open`, one
  `Asked` at a time, transport `Loading`).
  - Each `Output` is numbered, so a stream landing for a retired one is closed; **none is asked while one is in
    flight** (a stray's `Close` must reach the loop first). A rebind leaves `graph_lost` standing until its
    stream lands, so an open refused `Disconnected` is read as the graph's.
  - **An open the daemon never answers is the graph's, not the row's** (`OpenUnanswered`, never `LoopStopped`,
    which failed every queued row). The ask and loop settle one `Awaiting` by compare-and-swap, so a stream
    built late is closed on the loop.
  - **An ask carries its deadline, taken before it is sent** (`Awaiting::within`), so the loop builds nothing
    past it (with only the asker noticing, a busy loop thread still built the capture). Captures and `start`
    follow the same rule (`PipeWire::capture_within`, `start_within`), leaving no thread or node behind.
- **The engine picks the device and follows the default itself.** Playback streams carry `node.dont-move`, so
  WirePlumber never relinks them; every list refresh ends in `follow_the_sink_it_would_choose` (named, else
  default, else first). A desktop's per-app picker cannot move it; the settings pane does.

### Failures and lost devices

- **A command never leaves the transport playing nothing.** A rebind that fails for the row's own reason goes
  through `fail` and the command answers `Ok` (`carried_on_past_a_stranded_row`); a device error (`NoSink` to a
  `Load`) is answered. A rebind that retired a playing output and bound none hands its error to `fail` itself
  (`carry_on_past_a_lost_output`), so neither leaves `Playing` over no output.
- **A graph letting go of the ring is waited for once; the second time fails the track.**
  `RingProducer::is_abandoned` means the daemon restarted: `watch_graph` closes the output, keeps the row in
  `unbound`, publishes `Loading`, and rebinds at that frame on the survey's answer. It waits
  `GRAPH_BACK_WITHIN` once (a spent wait stamps `graph_last_lost`), pause or stop ends the wait, another row does
  not: a bind failing with `Disconnected`, `LoopStopped` or `Daemon` meanwhile is the graph's
  (`parked_for_a_device`). Lost again inside the window raises `LoopStopped`.
- **A device going is waited out, not billed to the row**: `fail` first offers `NoSink`, `SinkGone`,
  `StreamFailed` and `StreamRefused` to `parked_for_a_device`, which closes the output, keeps the row in
  `unbound` at the heard position, publishes `Loading` (or `Paused`) and raises `Event::Waiting`. Every list
  answer ends in `bind_the_row_waiting_for_a_device`. A second failure within `GRAPH_BACK_WITHIN` is the row's.
- With no output, `Engine::position` answers `unbound`, so `land_the_stream` reads the heard position into it
  before dropping a stream that would not open. A failing `backend.open` takes the whole `Output` with it.
- `Engine::started` raises `TrackStarted` and resets `renegotiations` whether or not a device was found, so a
  parked row is announced once.
- **A track change does not start the transport; a command does.** `Next`, `Previous` and removing the playing
  row keep a pause; `Load { autoplay }`, `Play`, `JumpTo` and an `Insert` asked to be heard set `playing`; a
  mid-play failure advances into playback. `Load` of no rows leaves `playing` clear; `Play` with no current row
  is `QueueEmpty`.
- **A toggle weighs what is heard**: after `NoSink` leaves `playing` set over a track with no stream and nothing
  waiting (`is_stranded`), `TogglePlayPause` plays; a row waiting for a device is paused instead.
- **A track change nothing will be heard through binds nothing**: paused, `Engine::started` records the frame
  in `unbound` (a skip run costs one open a row); `Engine::play` spends it only where the bind made an output.
  `unbound` also holds lost-graph, missing-device and unanswered-survey rows; `PlayerState::output` stays `None`
  until bound.
- **PCM ring bytes are `u8`, not `f32`** (`f32` would convert every stream, breaking bit-accuracy for 32-bit).
  `ring_capacity` clamps the buffer between `MIN_RING_FRAMES` (or `BLOCKS_A_RING_HOLDS` of the widest block,
  since the converting fill writes only with room for one and `primed` waits for half) and `LARGEST_RING`. The
  widest block comes from the plan (`frames_a_block_becomes`). **A chain whose block outgrows its ring fails the
  row** (`Error::BlockOutgrowsTheRing`) rather than waiting for ever. Every stream asks `LatencyRequest::Auto`:
  a deep ring written into a quantum would drag the whole graph to PipeWire's largest.

## The queue

### Positions, edits and ids

- **Positions index the play order, not the load order**: `queue_position`, `JumpTo`, `Insert` and `Remove`'s
  `Span` are rows a queue pane draws. `PlayerState::loaded_position` is the heard row's load-order place
  (`None` while a queued row is heard) and `QueueRows::loaded_at` gives every drawn row's place on that count.
- **`Clear` removes every row but the playing one in one step**: two positional removals could land after the
  song ended and take the row that just began, since advancing does not move the queue's revision. The phones'
  Clear is this command.
- **`RemoveAll(Vec<Span>)` removes several runs under one revision check**, the only way a non-adjacent gesture
  lands whole; a run outside the queue removes nothing.
- **An edit by position names its queue.** `send_if_the_queue_is_still`/`request_if_the_queue_is_still` carry
  the `Queued::revision` the gesture saw; a moved queue answers `QueueChanged`. The window sends `Remove`,
  `RemoveAll`, `Move` and `JumpTo` this way; another device's edits carry its mirror's revision (`sync.md`, *An
  edit by row names the queue it was aimed at*). `Insert`, the bus and MCP name rows by id and are unguarded.
- **Ids.** An unscanned file takes `unclaimed_id` (down from `u64::MAX`); a catalog file is queued under the
  catalog's id wherever a catalog exists (`Host::held_as`). **A row's id names that row alone**: an
  already-claimed one is replaced with a minted one in `load`, `restore` and `insert` (`one_id_each`,
  `Replaced::id_for`).
- **A replaced queue lends none of its ids to the queue replacing it**: an id is kept only where the replaced
  row holding it is the same row (location and span), else minted past the replaced ids. So a follower keyed on
  the playing `TrackId` (lyrics, `StreamDigest`, MPRIS paths) sees a new id for every other song. Ids held are
  the queue's `Unclaimed`, kept edit by edit. `stamp_of` hashes location and span, not ids.

### What an edit costs

- **A row is a `Held`**: its `Arc<QueueItem>`, its *place* (a count given on arrival, never renumbered) and its
  `RowStamp`. `order` and `next` are persistent `imbl::Vector<Held>`s, so a removal shifts nobody's index.
  **Publishing shares the queue** (`Queue::published`, O(log n)); `in_list_order` and `in_load_order` are read
  on the reader's thread.
- **Stamps are sums**: `QueueStamp` is the wrapping sum of each row's SipHash, so arrivals and departures add or
  subtract a term and nothing rehashes. The rows a playlist loaded stamp as `stamp_of` of it; a reorder leaves
  the stamps. A stamp is only compared, never stored.
- **`Queue::relocate` keeps the stamp**, and `Engine::follow_the_moves` carries the playing track, boundaries,
  opening and opened-ahead rows with it (`heard_as` included), reopening an unlanded open. Every watching `Seat`
  is told the moves and stamp changes first (`MovesTold`, `stamps_moved_by`; `party.md`).
- **A drag splices** (`move_rows`, `lift`, `waits_beside`, O(log n)): a row landing next to queued rows joins
  them. Under shuffle a drag inside the play order leaves `unshuffled` untouched. `reorder` stays linear.
- **The list order a shuffle leaves is `Standing`, not a vector**: rows by a `u64` label growing along the list
  beside place to label, both persistent. Inserts take labels between neighbours (`Anchor`), and `respace`
  spreads them where fewer than `ROOM_BETWEEN_LABELS` lie between. With shuffle off it is empty; turning
  shuffle on builds it from `order`.

### Queued rows and shuffle

- **What was queued is apart from what plays.** `order` is the loaded album or playlist (only shuffle, a queue
  wrap and unshuffling touch it); `next` is rows asked to be heard, in asking order; drawn is
  `order[..after] ++ next ++ order[after..]`. `next` is exhausted before `order` resumes; a heard or skipped
  `next` row leaves. `PlayerState::queue_stamp` is the stamp of `order` alone, so `Library::playing_playlist`
  still badges it. `Load` replaces `order` and keeps `next`.
- **`Insert` lands as a `Placement`**: `Next` (front of `next`), `Queued` (end), `At(row)` (joins `next` where the
  row before it is heard or queued, else `order`). `play: true` goes through `insert_to_hear`, which jumps to
  the run's first row, keeps the rest right behind, and starts it as `JumpTo` does. Not kept across runs.
- **Shuffle orders by kin, looked up off the engine thread.** `SmartShuffle` (`shuffling.rs`,
  `EngineConfig::smart_shuffle`, every zone) is a `ShuffleStyle` (`Random`, `Smart` the default, `Albums`) and
  three switches for `Smart`: spread artists, spread albums, heard lately last. `shuffling::arranged` is the one
  arithmetic: `Smart` spaces each artist's rows evenly over the unit interval from a random offset with jitter;
  `Albums` keeps albums whole, the playing row's album leading. A row of unknown kin is its own group.
  - **Kin comes from the front end through `Kinship`** (`EngineConfig::kinship`, a `KinSource`; the binary reads
    the catalog, "heard lately" is within seven days; the phones give none). The engine asks a `resonate-kin`
    thread, one ask at a time, and re-arranges once, only if the shuffle is still the last edit
    (`respread_unless_moved_since`), so a drag meanwhile is never undone.

### Resuming and keeping

- **`Command::Resume` carries a `Resumption`** (rows as loaded, play order, row, frame, shuffled, repeat) and is
  the sole caller of `Engine::start(at)` off zero. It opens the row and stops (`unbound`); a frame past the end
  opens at the start. Queue ids are not kept (`restore` claims a catalog id unless a replaced row held it).
  `plays_in` (core) accepts an order naming each row once, else load order; `restore` writes the shuffle flag
  rather than reshuffling. `repeat: None` (a phone's paused load, party rows, a handoff) leaves the zone's own.
- Volume is kept beside the device (`library.md`), not with the queue. Only a bare `resonate` resumes, every
  zone the window held with its own queue; `resume` off discards them.
- `Keeping` answers `Keep::Queue` (stamp moved), `Keep::Order` (revision, shuffle or repeat) or `Keep::Place`
  (row, position moved `KEPT_EVERY`, or transport resting elsewhere); only `Queue` allocates a `Resumption`.
  `resonate play` samples every 500 ms and keeps once more as it leaves.
- **`resonate play` keeps nothing while a window runs** (`Running::a_window_in` before each keep): both keep
  zone 1 in the same tables. Once the window is gone it rewrites the whole queue, not just its place.

### Zones

- **A zone is a `Player`; `Zones` (`zones.rs`) holds them and is the one way a command reaches one.** Each has
  its own queue, transport, sleep timer, device, volume, speed, PipeWire client and stream. `start` takes the
  first player (never removed, `FirstZoneStays`); `add`/`open` run one at a time under `Zones::opening`, through
  the `Opens` seam, and a late zone wears the settings in force.
- **`Zones::send` routes by `CommandKind::within`**: `TheZone` (queue, transport, volume, sink, mute, sleep) or
  `EveryZone` (output settings, equaliser, room correction, `Relocate`), so one settings file serves all.
- **A device another zone holds bit-perfect is refused** (`Zones::holding`, `holds_its_device`,
  `Error::DeviceHeld`). PipeWire offers no exclusive stream, so on Linux this is the one hold; a zone turning
  bit-perfect after another chose the device is not undone, the graph converts the other.
- The phones hold a `Zones` too (`mobile.md`'s *Zones*), each over its own route, queue kept by `ZoneId`.

### Handing a song between zones

- **`Zones::hand_over(from, to)` opens the other's stream first and fades out only once it sounds.** Refused:
  to itself, nothing queued, or, while the outgoing means to sound, an incoming device some zone holds
  bit-perfect (the overlap would ask a pinned rate to carry two streams). A paused zone may hand over onto the
  device it holds.
- It sends the incoming zone the outgoing `resumption_of` (`SetRepeat`, `Resume`, `Play`), which opens at the
  heard frame `FadedIn`. A `resonate-handover` thread waits for `Playing` with an output (within
  `HANDED_OVER_WITHIN`), then `Stop`s the outgoing zone and removes its rows under the revision read
  (an edit made meanwhile keeps them). On failure the incoming zone is put back as it was (`Before`), under the
  revision the handed `Resume` installed, and the outgoing plays on (`HandoverUnheard`). Volume, sleep and
  device stay each zone's own.
- **The incoming zone lands on the frame the outgoing one is heard at** (`lockstep.rs`). `KeepInStepWith` gives it
  the outgoing `HeardClock`; every engine publishes a `HeardAt` each pass (queue stamp, opening-clock frame,
  `Moment`, rate, read off its ring's stamp through `frame_of_the_ring`). The incoming ring binds
  `Entering::InStep`, silent; `keep_in_step` aims at the soonest unfilled moment (`RELEASED_AHEAD_BY` and
  `PULLS_RELEASED_AHEAD_BY` pulls ahead), then `drop_ahead`s the difference and `release_at`s it. A different
  row or rate, no stream within `IN_STEP_WITHIN` or a graph stamping nothing sounds at once (`step_in_now`).
  The handover waits for `Stepping::Joined` and until `FADED_OVER` past it before stopping the outgoing zone.
  Both align on device timestamps (`realtime.md`), so a late callback is taken out. A dropped `Handover` handle
  detaches the thread. MPRIS follows from published state (`mpris.md`).

### Transport rules

- **Removing the playing row moves on as a skip** (`Queue::hand_on`, without the repeat-track hold; else
  `QueueFinished`).
- **A play is what was heard, sampled not hooked** (`Listening`): it sums position advanced while playing (not
  where `PlayerState::seeks` differs, nor a step over `A_SEEK`) and counts once per visit at half the track or
  `COUNTS_AS_HEARD`, whichever is shorter. A seek keeps the visit open except back from within `A_SEEK` of the
  end (a repeat wrap), which begins another. A visit reaching `PASSES_AT_LEAST` uncounted is `Passes`
  (listening time, not a play). It runs off the engine thread because the write is SQLite; `Library::listened`
  spends the `Listen` by id, so a failed write keeps nothing.
- **The sleep timer is the engine's** (headless wants one): `SleepUntil(Option<Until>)` is `After`,
  `EndOfTrack`, `EndOfQueue`. It **pauses**. `Queue::wraps_next` reads what `advance` reads; every
  `QueueFinished` disarms an end-of-queue timer. It fades over `SLEEP_FADES_OVER`; cancelling mid-fade restores
  the level.
  - **The fade begins only on an audible ring** (`RingProducer::is_audible`): fading a consumer silenced by a
    seek's discard takes no frames, the position freezes short of the end and the timer never fires.
  - **A DoP stream is not faded** (`Output::can_fade`: it goes quiet without draining); it pauses at the edge.
  - **An end-of timer waits for the last frame the row sends, not its last frame of music**: `sleep_is_due_in`
    adds the flush tail (`frames_the_flush_adds_past_the_music`) and then reads `frames_left_to_sound`, since a
    fade sized to the music went quiet with a long response unread and the row never ended. A gapless boundary
    and a shape-change flush keep the music's measure.
  - It outlives track changes, seeks, pause and new loads, pauses an opening, and caps at `LONGEST_SLEEP`.
- **A hand skip under repeat-track repeats the queue unless told otherwise** (`skipped_by_hand`,
  `EngineConfig::skip_under_repeat`, so media keys and `play`'s `n` obey it). A jump is no skip.
- **Previous restarts the song once past its opening** (`PreviousRestarts::OPENING`, weighed on the heard
  position) under `RestartsTheTrack`, as a seek; else it retreats.
- **A relative seek past the end is `Next`**; an absolute one is refused.
- **Published position never steps back within a stretch of listening** (`heard_position`, released by a
  landed seek, a track start or a stop): latency is known only once the stream reports it, and `Listening`
  read a step back as a new visit.
- **Giving up is counted per run of failures, not per open**: the transport stops once more rows failed than the
  queue holds; reset by a row played out, a stop or a person choosing, not by a stream opening (a daemon taking
  then dropping every stream would loop for ever).
- **A row that will not open is passed over** (`land_the_opening` to `fail`, or `Event::Failed` and `Stopped`
  where not playing; `past_what_will_not_open` does the same for every play command).

## What the engine publishes

- `OutputStatus::holds_seconds_downstream` tells a party a sink it cannot step (`party.md`). `Command::Nudge`
  is the one correction of a running stream (a fade, `hold_in_step`, `keep_in_step`); `Seat` is the ordered
  commands a follower gives a `Player`.
- **An event is owed, not dropped, when nobody drains the channel** (`events_owed`, in order, past
  `EVENTS_OWED_AT_MOST` the oldest goes), so track changes cannot push out the `QueueFinished` headless `play`
  waits on. `Underrun` alone is let go, told at most every `UNDERRUNS_TOLD_EVERY`.
- **One `Published` bundle, each part behind its own lock** so a 60 Hz poll clones a pointer. The queue and
  digest are written before the `PlayerState` advertising them. **A growing profile republishes the digest
  sparingly** (`digest_is_due`), so a long book does not re-sort its series every second.
- `PlayerState::seeks` steps only where a seek lands (MPRIS `Seeked`). `sleeping` carries what is left.
  `OutputSettings` is the whole configured output, a new `Arc` only when one moves; `sink: None` follows the
  default.
- **`Player::stirs` watchers are told once something drawn moved** (weakly held `Stirred`, called from the
  engine thread, so it only wakes its owner). A change of only position, latency or sleep left does not
  (`replaced_by`).
- **A command is answered once the state answering for it is published** (`answer` after `publish`).
  `Player::send` (refusal is `Event::CommandFailed`), `request` (refusal in `Outcome`), `settle` (a `Landing`).
  MPRIS settles every engine-moving call, since zbus emits `PropertiesChanged` as a setter returns.
- **An event goes out once the state saying it is published** (`events_unpublished`, sent after `publish`,
  before `answer`), so a reader woken by `TrackStarted` reads the row it names. The loop does so once more as it
  stops.
- **The published output is the stream the graph holds, never one still opening** (`what_the_graph_holds`: the
  retiring output, then the kept one, then the one handed to the worker; none where closed). `SpeedState::heard`
  and `SingAlongState::heard` follow the same stream (`Carried`), while `chosen` and `refused` say at once what
  was asked. With no stream they read the plan the next one will carry. `Event::OutputChanged` is told as the
  stream lands, or at once for a chain rebuilt on an open stream.
- **The stages a plan runs are published with it** (`OutputStatus::stages`, a `Copy` `Stages` in the chain's
  order, made by `Stages::of`; dither and rounding only into an integer word). A remix through a fold carries
  the layout (`folded_through`), so the inspector and `explain` say *stereo to mono to stereo*; balance, swap and
  polarity show through `Stages::balance`. `Output::plans` is the one way a plan is put in force, so the stages
  never fall behind it. The phones' signal path reads it (`mobile.md`).
- **The inspector never rereads the playing file**: the engine samples `Decoder::last_packet` through a
  `ProfileBuilder` into a `StreamDigest` (at most `MAX_WINDOWS` points), and the box layout comes from the
  open's own prescan (whole sources only). `Player::analyse` decodes the row on the window's background
  executor only while the analysis pane is in front (`analysis.md`).
- **What is heard is tapped where written and read back by where the graph has got to.** `Tapping` takes
  exactly the frames the ring took (after equaliser, gain, dither, before the trim) as f32 left and right,
  **stored at unity** and multiplied by the level heard now, so mute draws silence at once. The `Tap` is a
  lock-free ring allocated only once somebody listens; its anchor goes through a seqlock each publish
  (`Tap::around`). **The window listens from the moment it opens** (`Player::listen_in`), since a tap switched on
  as the pane opened held nothing for the ring's depth.
- **A queued row nothing plays is read once, off the audio path.** `Player::media` answers from a bounded
  catalog filled by `READERS` `resonate-tags-<n>` threads, so a source that never answers holds only its reader;
  a miss requests the read (`media_revision` moves when it lands), letting the UI and MPRIS draw unscanned files.
  `Player::art` is bounded apart (`ROWS_HELD`, `ART_BYTES_HELD`). Seeing and claiming a row is one operation
  under one lock (`Claim`), so the poll and bus threads cannot both enqueue it; the guard never leaves `Shelf`.
  Asks are bounded (`ROWS_ASKED`, `PICTURES_ASKED`, `LOOKS_ASKED`), a backlogged one releasing its claim.

## DSP

### The chain

- **Order: remix, time-stretch, lossy restoration, sing-along, resample, convolver, crossfeed, equaliser, gain,
  balance, true-peak guard, dither** (crossfeed, two-by-two convolver and equaliser: `eq.md`).
  - The equaliser sits after the resampler (a biquad's shape warps with its design rate) and before gain (volume
    is the last word and attenuates a boost). The convolver is before it; both are linear. An equaliser makes
    the plan `Converted`; DoP refuses it.
  - The time-stretch comes first after the remix (fewest channels, source rate), so restoration and resampler
    see audio at its own pitch. Sing-along follows restoration (which repairs the codec's own signal before
    channels mix) and precedes the resampler, convolver and crossfeed, which would put one channel into the
    other or correct each ear apart.
- **The chain is f64 from decoded word to sink word** (`Processor::process`/`flush` take `f64`; the engine widens
  into `Output::widened` and narrows once in `Output::stage`, since an f32 carrier lost a 32-bit integer's low
  byte). `build_chain` still names the carrier `F32` (stages read only rate and channels).
- **A `Chain` carries a channel width per stage** (`Remix` changes it mid-chain).
- **One flush drains a chain; less room is refused**: `Chain::flush` answers `Error::OutputTooSmall` under
  `max_flush_frames`. One flush is the whole tail (a resampler pads half its filter, keeping a track exactly its
  length, ending at the input's last instant, `outputs_of`). A stage's `reset` leaves it as `prepare` did, its
  tail owed again whole.
- **A float sample is made finite once, where it enters the chain** (`SampleData::widen_into`:
  `finite_or_silent`), so a block resampler or a 10 s convolver never spreads one bad sample. The equaliser's
  `usable` and dither's `in_range` stay for what the stages make.

### Balance, swap, polarity

- **One `Balancer` stage after gain, before guard and dither**: after crossfeed, equaliser and gain so full-left
  balance silences the right without crossfeed leaking and inverting never cancels crossfed bass; before
  `TruePeak` and `Dither` so the guard sees the attenuated side and dither quantises the final samples.
- `Balance` (core, `-100..=100`, centre default) attenuates only the opposite side (`1 - |b|`), never boosts.
  `ChannelSwap` swaps every left/right pair by `ChannelPosition`; `Polarity` negates after any swap; centres and
  LFE pass through.
- **`BalanceConfig::resolved_for` drops components touching no channel of the layout**, so a no-op setting never
  converts a plan or drops DoP; all neutral plans no stage.
- The commands are `Within::EveryZone`, retuned via `retune_heard_past_the_buffer(Retuning::Back)`; where
  unspliceable, `Balancer::set_balance` crossfades each channel's mix over 20 ms in place.

### Sing-along

- **Takes out what both channels hold alike, above a crossover, keeping bass, sides and image** (`SingAlong`).
  A short-time spectrum (sine window both ways, four hops a frame, about 85 ms frames) with per-bin powers and
  cross-spectrum eased over `HEARD_OVER_SECONDS` over the `NEIGHBOURS_WEIGHED` bins; `Heard::taken` blends two
  readings by coherence raised to `COHERENCE_STEEPNESS`.
  - **One coherent source** is taken whole where the two powers lie within `TAKEN_WHOLE_WITHIN_DB`, fading out
    by `KEPT_FROM_DB` so a panned instrument keeps its place.
  - **A centre beside uncorrelated parts** is the least-squares estimate of `C` (`Heard::shared_centre`), taken
    from each channel in the phase the bin is coherent, held under the quieter channel's power. Turning only as
    far as coherent keeps two unrelated channels from reading as a centre.
- **A centre may be a little off balance or late in one channel** (real mixes; an estimate trusting only the
  in-step part missed a voice 1 dB off or 0.2 ms late).
- **Coherence alone also finds the sides**: `Heard::centre_present` fades the cut where the channel sum vanishes
  or the quieter channel is under a fifth of the power, so a side instrument entering at the singer's pitch
  stays. The phase `CENTRE_DELAY_SECONDS` of delay explains grows with frequency; past it the cut eases off.
- **A centred drum hit is spared**: `Band::attack` looks `ATTACK_REACH_HZ` either side and needs a broad rise,
  keeping up to 95% of a hit. On MUSDB18 mixes 129 of 144 came closer to the backing alone; a voice mixed into
  the sides passes almost untouched.
- Taking the side signal `L - R` instead cancels exactly but inverts every one-channel instrument into the other
  (hollow, +6 dB on wide mixes). Under `CROSSOVER_HZ` nothing is taken.
- Its latency is all held and handed on aligned a hop at a time (64 ms at 48 kHz), so `frames_held` is what was
  taken and not handed on, and `frames_out_at_most` is a hop past the block. `prepare` refuses other than two
  channels.
- **Engine**: `SetSingAlong` is `Within::TheZone`, rebinding as crossfeed does. `plan_for` pushes it only for a
  pair into a pair, never on DoP (`untouched`), and it makes the plan `Converted`. **The `bit-perfect` key is not
  a hold** (on by default, it only avoids needless conversion); a stream that must reach the device untouched
  holds it off. `sing_along_refused_for` says why, published as `SingAlongState { chosen, heard, refused }`. It
  moves no clock, so unlike speed an audition or party does not hold it. A zone's choice is kept like its speed
  (`library.md`'s *Transport state*, `binary.md`'s `sing-along` key).

### Speed

- **A zone plays at 0.5x to 2x, pitch kept or moved as a tape's.** `Speed` (core, hundredths, window `STEPS`),
  `SpeedPitch` (`Kept` default, `Tape`), `PlaybackSpeed` the pair. `SetSpeed`/`SetSpeedPitch` are
  `Within::TheZone` and rebind as crossfeed does.
- **The model is a fed rate** (`Paced::of`: the source's frames stand for `Speed::applied_to(source)` Hz). `Tape`
  resamples from the fed rate; `Kept` pushes `Stretch`, which takes frames at the fed rate and hands on at the
  source's, so pitch holds and the resampler plans as at 1x. At 1x there is no stage; any other speed makes the
  plan `Converted`.
- **The stretch is a phase vocoder with identity phase locking, chosen over WSOLA**: WSOLA is cleaner for one
  voice, but in polyphonic music no lag fits every voice, so chords warble and drums double. Locking bins to
  their peak's phase advance (`PEAK_REACH_BINS`) removes phasiness; smeared onsets are met by a phase reset
  (`is_a_transient`). Window `WINDOW_SECONDS` (`window_frames_at`), `HOPS_A_WINDOW`, periodic Hann. **One
  rotation turns every channel** (`read_the_reference`), keeping the image and opposite-phase pairs. Buffers are
  allocated in `prepare`; outside 0.25x to 4x it refuses (`StretchOutOfRange`); flush hands on exactly the
  input length over the speed.
- **The position is media time**: every frame past the decoder is output frames and `media_frames_of` turns them
  back, so seek bar, MPRIS, lyrics and kept place read song time. `HeardAt::speed` carries it; a zone handed a
  song at another speed steps in at once.
- **Wall time stays wall time**: the sleep `After` counts the clock; `Listening`, `COUNTS_AS_HEARD` and `A_SEEK`
  are song time.
- **A speed is held at 1x where it cannot be heard as chosen, and the hold published**
  (`EngineConfig::speed_held`/`speed_in_force`): during an audition (like compares with like), while a `Seat`
  exists (`HoldTheSpeed`; a party's clock is the host's 1x song time), on DoP, or past `SampleRate`'s range.
  `SpeedState` is `chosen`, `heard`, `held` (the UI greys the control). `bit-perfect` is not a hold.

### Resampler

- **Levels: Low latency, Balanced, High (default), Very high.** `Quality::params` is the whole difference
  (`SincParams` is re-exported for the settings hover). `QualityArg` reads a file's `fast` as `low-latency`, and
  each phone's store its old spelling.
- **Phase is its own setting** (`FilterPhase` `Linear`/`Intermediate`/`Minimum`, SoX `-L -I -M`). `phase.rs`
  folds the linear kernel through the real cepstrum, designed once a run (`DESIGNED`).
  - **A level is one magnitude response whatever its phase** (`shaped_params` adds `clear_taps` off the wrap).
  - **The cepstrum's log magnitude is floored under the stopband over a 32-fold padded FFT** (the nulls' log
    aliases otherwise): a hundredth under for polyphase (`POLYPHASE_LOG_FLOOR_UNDER_THE_STOPBAND`, since images
    sum), a tenth under for block kernels (`BLOCK_LOG_FLOOR_UNDER_THE_STOPBAND`, 7-40x flatter).
  - **Intermediate is half minimum plus half the linear kernel's own phase, sign flips and all**
    (`phase_with_every_sign_flip`): halving against a plain delay left quarter-turn cusps at stopband nulls
    (High -152 dB against -187). Its window (lead 1.1, trail 1.75 half-widths) is its whole response.
  - **Shaped kernels are asymmetric**: `Reach { behind, ahead }`, history primed with `behind` zeros and flushed
    with `ahead`, so length holds whatever the phase.
- **Polyphase read position is exactly rational** (sample index plus phase numerator, from
  `SampleRate::ratio_to`; an f64 accumulator smeared the phases). `Tabulated` builds all phases once, each
  normalised to unity DC. Tables and spectral plans keep the last `KEPT_DESIGNS_AT_MOST` (LRU), so zones at
  different rates design once. `TABULATED_WEIGHT_BYTES_AT_MOST` fits every common pair within 32:1; other rates
  use `Kernel` (four-point Lagrange).
  - **Whether a table fits is weighed on the row the widest vector pads to** (`WIDEST_LANES_PER_VECTOR`), not
    this build's, so a rate pair takes the same route on baseline, `x86-64-v3` and native.
- **The sum is explicit vectors** (`wide::f64x8`, history one f64 plane a channel, zero-padded): LLVM's
  vectoriser was unreliable. `emit_by_phase` sums four frames a phase at once (`dot_four`, `dot_three`), so each
  weight is loaded once for four. Grouping for cache, more chains for one frame and FMA bought nothing
  (`docs/RESAMPLING.md`).
- **Low latency alone sums a polyphase kernel** (47 taps a side, 1.07 ms, the fewest that start the stopband at
  Nyquist). `resonate-analysis` uses it, so a decode weighed at another rate reads as it always did. **Balanced,
  High and Very high convert a block at a time in the frequency domain** (`converts_in_blocks`, from
  `SPECTRAL_FROM_HALF_TAPS`).
- **Blocks** (`spectral.rs`): whole ratio cycles (`Blocks`), one forward FFT, multiply the kept bins, one inverse
  FFT at the output length; no phase table, read position exact. **A channel pair shares one complex FFT**
  (`L + iR`). Overlap-save releases a frame once its input arrived (`Spectral::due`), so `max_output_frames`
  holds per call. The overlap is rounded up to whole cycles once where that frees a cycle
  (`Blocks::fitting`; the block then primes just short of whole cycles and turns the response by the fraction of
  a sample, `delay_seconds`), else a side at a time with the real response. `latency_frames` is the hop plus
  kernel lead; the flush drives silence until `outputs_of(frames)` have left.
- **A block kernel stops at its reach and its window is designed** (`Design::Even`/`Turned`). A time-limited
  kernel has nothing to wrap round a block; what is left is the band-edge ripple, whose wrapped tail is why
  constraining far taps is the wrong objective. **The windows are even Legendre series** (`BALANCED_WINDOW`,
  `HIGH_WINDOW`, `VERY_HIGH_WINDOW`) from `dsp-lab/design_window.py`: the deepest ripple for the reach whose
  level falls in a straight dB line from -120 dB to the end (not decoration: a free envelope games the ringing
  figure). A series needs enough terms for its reach. A Kaiser only trades rejection for ringing. `half_taps` is
  the reach, `kaiser_beta` the transition width alone where `window` is set; `cutoff` ends it on Nyquist. The
  three rings shorter than their SoX recipes. Check windows on every rate pair's ringing and pre-echo
  (`--candidates`, `build.md`).
- **A block's size is searched against `rustfft`'s cost** (`Blocks::fitting`, `transform_weight`: even 7-smooth
  units up to `LONGEST_TRANSFORM`, penalties for factors of 5 and 2). The hop allowed is `hop_taps` under 2:1
  and `steep_hop_taps` from `STEEP_FROM_RATIO`, capped at `SPECTRAL_HOP_SECONDS_AT_MOST`: longer costs less and
  only waits, which a ring never hears (`docs/RESAMPLING.md`).
- **An own FFT was measured and is not worth it**. Its one lesson: planes at one page offset put every stream of
  a radix-4 pass in one L1 set at a power-of-two length.
- **No halving stage before or after the block, on purpose**: a half-band costs more than the block absorbing a
  doubled input rate and cannot reach 2:1. Any stage ahead of the block must hand it the lead and tail of its
  own response, or edges are off.
- **What a resampler holds is its `latency_frames`, set by the ratio more than the level**: 44.1 to 48 kHz holds
  about 1 ms at Low latency, 17 at Balanced, 35 at High, 104 at Very high; steep ratios hold far more (Very high
  up to about 390 ms at 44.1 kHz doubled, intermediate phase). A chain holds that much of the leaving row at a
  turn.
- **A ratio with a prime past 7 cannot be cut into blocks** (44.1 onto 47.993 kHz): the spectral stage runs to
  `R1` (twice the input rate unless the output is at most half) and the polyphase engine interpolates with
  `interpolator_for(params)`. Its step may pass its whole reach (Balanced from about 29:1 down), so `compact`
  drops no more than is filled.
- **Every rate pair is driven with audio** by a property test over pair, level, phase, channels, block sizes,
  length and reset (`PAIRS_TRIED` from `PAIRS_SEED`; `PROPTEST_CASES`, `PROPTEST_RNG_SEED` widen it). The oracle
  (`analytic_tap`, its own Legendre and Bessel) shares no code with the block path.

### Lossy restoration

- **A spectral stage for MP3, AAC and Vorbis alone; off unless asked** (`Restoration` `Off`/`Repair`/`Extend`,
  `restore-lossy`; the settings group is badged `EXPERIMENTAL`). `Restore` runs after remix, before the
  resampler, at the source rate where the encoder cut. `Decoded` carries the source's `Tuning` (`tuning_of`
  names the lossy codecs, not `is_lossless`, which calls `Unknown` lossy), the lowpass wall (from `TrackHints`,
  else found as it plays) and the encoder's declared lowpass. Lossless sources never get it; one that does is
  `Converted`.
- **Repair** lifts the droop under the wall and fills holes with noise; **Extend** also rebuilds above the wall
  to 97% of Nyquist, never louder than 3 dB under its source. It reshapes on 1 024 frames (at 48 kHz) a quarter
  hop apart.
- **Holes are found a hop at a time**: each hop's slice is read against the median of the last
  `HOLE_MEMORY_SLICES`; a run of `HOLE_RUN_HZ` or more, deep enough bin by bin and summed, within
  `HOLES_WITHIN_DB_OF_THE_LOUDEST` while the slice as a whole holds, is hollow.
  - **A run must stand alone** (`stands_alone`): a coder zeroes whole scale-factor bands and leaves neighbours,
    whereas a gate, tail or noise burst takes them too.
  - Where the declared lowpass is at least `BITS_TO_SPARE_FROM_A_DECLARED_HZ`, a run within a few dB of the
    loudest is the music's (an encoder with bits to spare does not zero a loud band).
  - **A hollow slice is filled only once its band is heard again** (`Hole::Candidate` with the level marked
    against, until within `HOLE_RETURNS_WITHIN_DB` of it, `confirm_holes`), never against a later median (which
    sinks after a band ends). So a note ending, decay or silence is not filled. The fill is noise crafted per
    slice, crossfaded into filled neighbours. A hole longer than the window fills only the slices still held.
  - **A hole shorter than two slices** (down to an AAC short block) is found by a second reader over half a slice
    at `STRIDES_A_HOP`, with narrower runs and stricter bounds, filled only once the window after it hears the
    band back (`SHORT_HOLE_RETURNS_WITHIN_DB`).
- **An unstudied track is extended from its first quarter second**: the long-term spectrum is a running mean up
  to `LONG_TERM_SECONDS`, the wall looked for every `LOOK_FOR_A_WALL_EVERY_SECONDS`, provisional until
  `WALL_LOCKS_AFTER_SECONDS`.
  - **Both spectra read only whole windows** (`whole_windows_heard`): the first reach into zeroed history, whose
    splatter would move the wall and make the settled level depend on where the chain began (a listening test's
    level match rests on it, `SETTLED_LEVELS_AGREE_WITHIN_DB`, `eq.md`).
  - Everything the wall drives is scaled by a presence walked over `RESTORATION_FADES_OVER_SECONDS`, and a wall
    moving past `WALL_MOVES_PAST_HZ` fades out, moves, fades in. A studied wall starts present.
  - **The wall is followed past its lock** (`follow_the_wall`, `recent` over `RECENT_SECONDS`): it moves only when
    `WALL_FOLLOWED_AFTER_LOOKS` looks agree.
  - **What was learnt belongs to its row**: at a gapless turn `hand_on_to` calls
    `Chain::forget_the_source_heard`, and the first window (still holding the leaving row) is skipped
    (`hops_before_a_window_is_whole`).
- **A cliff must be 27 dB** (`A_CLIFF_ANYWHERE`; ffmpeg's AAC leaves a floor that hid it at 30), and AAC's lowest
  plausible wall is 11 kHz as MP3's (FAAC cuts at 11.8).
- **A wall well under the declared lowpass is the master's own and left alone.** A master mastered with its own
  lowpass shows the same cliff as an encoder's, so the encoder is asked. `MediaInfo::declared_lowpass`
  (`encoders_lowpass` via core's `Encoder`, since the DSP corpus test may not reach the codec; nothing stores it)
  reads only a named encoder, never guesses: LAME's tag byte (ffmpeg's `libmp3lame` writes 0); ffmpeg's AAC from
  `Lavf` and the `esds` average bitrate (`TWO_LOOP_RELEASES`, `NOISE_TO_MASK_LADDER`, other versions unnamed);
  FAAC by version and bitrate (`FaacLadder`); libvorbis by vendor string and nominal bitrate (stereo 40-50 kHz);
  libopus by `OpusTags` vendor and Ogg page bitrate (`LibopusLadder`, mono and stereo). Apple's AAC and anything
  else name none.
  - A wall further under than the encoder ever cuts (600 Hz MP3, 200 AAC, 300 Vorbis) is `masters_top`: it
    bounds the hole readers (`top_of_the_music`), the follower never moves to it and a studied one is not taken.
  - **Except MPEG-1 Layer III's last band, which carries no scale factor** and LAME drops frame by frame, so a
    wall within `AN_UNSCALED_BANDS_WALL_WITHIN_HZ` of its start is the encoder's under any declared lowpass.
  - **A faint wall is taken where the encoder declared one**: a 20 dB drop, from 200 Hz under the declared
    lowpass to 1 000 over, where no plain cliff shows (`A_CLIFF_WHERE_THE_ENCODER_DECLARED_ONE`). The plain
    cliff is looked for first, since the easier one reads a plain wall high.
  - Still left: libvorbis and LAME VBR that cut far under their declared lowpass are read as masters', and a
    master within 600 Hz of LAME's lowpass is still found.
- **Tests.** `restoration` runs ffmpeg's encodes of synthetic music (skips without ffmpeg).
  **Real music holds the thresholds**: `corpus::real_music_is_restored_where_its_encoder_cut_and_nowhere_else`
  reads `RESONATE_DSP_RESTORATION_CORPUS` (written by `dsp-lab`'s `restoration_corpus.py`, `build.md`; unset it
  skips; no corpus audio is committed). It holds every setting closer to its originals in log-spectral distance,
  walls found in most encodes whose cut is under most of the music and near the cut, and few fills in kept bands
  or in lossless originals (`LOSSLESS_FILLS_A_MINUTE_IN_MOST_AT_MOST`, `FILLED_LOUDLY_WHERE_KEPT_AT_MOST`).
  Nothing under a sixteen-bit step's noise counts (`UNDER_A_SIXTEEN_BIT_STEPS_OWN_NOISE_DB`), a band is gone
  only where the encode holds just its floor (`wall_cut`), and an unreadable manifest row fails the test. Changing
  one hole threshold alone trades fills for false fills in proportion, so move them only with the corpus.

### Dither, rounding and output mode

- **Dither is flat or shaped, in f64, the plan's curve picking** (`Dither::prepare` resolves `NoiseShaping::at`
  once; `None` keeps no history). Output clamps to `[-1, 1 - step]`, fed-back error taken before the clamp and a
  non-finite one feeds back as nothing. A new curve must say which path it takes. Lipshitz is an E-weighted
  44.1 kHz fit (flat except at 44.1 and 48); `Threshold` (the default) designs an order-12 filter for the rate
  from Terhardt's threshold in quiet. `OutputPlan::shaping` holds the survivor; `explain` prints it.
- **Digital silence held a moment is handed on as digital silence** (`SILENT_FOR_BEFORE_MUTING_SECONDS`, under
  `SILENCE_FLOOR`), so a DAC's silence detection sees it. A fade is never silence.
- **Every float reaching an integer word rounds to nearest, ties to even, saturated (NaN to zero)**, through one
  set of core conversions (`quantise::f32`, `SampleData::write_f64`/`write_f32`). A narrowing nothing dithers is
  `OutputPlan::rounds`, so it reaches `write_f64` rather than a flooring shift or truncating cast (a dead band
  round zero). Rounding adds a constant making IEEE round half-to-even (the `x86-64` baseline has no `roundps`).
- **`OutputMode` says what the plan does to the signal; a shorter word is not a resample** (the playback-bar
  chip): `BitPerfect`, `Repacked` (lossless, wider container), `Dithered`, else `Converted` (including a narrowing
  with dither off). Stream `no_convert` is `mode != Converted`.

### Channel layout

- **Layout is negotiated like rate and format; one matrix is the whole downmix.** `plan_output` asks
  `SinkInfo::best_spec_for` for all three together, so the plan never names an unadvertised triple. Fit is
  rate, channels, format. `Remix` runs first, so resampler and dither cost the sink's channels.
- Matrix from `ChannelPosition`: present channels copy at unity, missing fold into neighbours at `MINUS_3_DB`,
  LFE is dropped, an unfed target is silent. Routing is by position, never index, except `Discrete` either side
  (`in_turn`). Each row sums to at most one gain, so no downmix clips.
- **The listener may fold first** (`ChannelFold` `Source`/`Stereo`/`Mono`, a setup's to keep, `eq.md`). A fold
  narrows only a wider source; the plan asks with the folded layout and remixes through it (`Remix::through`,
  the product, so no clip); a sink offering only wider layouts gets the fold placed in its fronts or centre. A
  fold holds DoP off. `SetChannelFold` is `EveryZone`; `explain` names the fold.
- **No decoded stream carries downmix coefficients a reader could take**, so none are read (AAC's PCE
  `matrix_mixdown_idx` and `pseudo_surround` would, and symphonia refuses a PCE; `BLOCKED.md`).

### Gain, ReplayGain and peaks

- **Clip prevention attenuates where the peak is known; only an unseen over is ridden down.** `AppliedGain`
  (core) pairs gain and selected peak and owns the arithmetic; `heeding` takes the larger of declared and
  measured true peak. The per-sample clamp survives only for a boost with no peak and no guard
  (`guarded_after` hands overs to the guard). A boost capped at unity changes no sample (`adjusts`), so it plays
  bit-perfect.
- **Pre-amp and untagged gain are part of what ReplayGain asks for** (`Levelling`, quantised millibels;
  `resolve_replay_gain`). No declared gain takes `untagged` with no peak, the one case the limiter is for.
- **A studied track declaring no gain is levelled by what was measured** (`MeasuredGain`: -18 LUFS less
  integrated loudness; album is the duration-weighted energy mean, only where every track is studied, a fully
  gated track weighing nothing), used only where tags carry neither (the vault strips delivered rows' tags).
- **`ReplayGainMode::Auto` is album gain while an album plays in order, else track, settled a row at a time.**
  `AlbumPlace` comes from tags alone (MusicBrainz release id, else folded title and album artist, disc, number);
  `is_followed_by` is the next number on a disc or disc 1's start after the last. **A row its predecessor runs
  into takes its kind**, and the kind is held on the `Track`, so no queue edit moves it. An untagged kind takes
  the other. `resolve_replay_gain` alone reads `Auto` as `Track` (`info`, `explain`). Published as
  `StreamDigest::replay_gain_from`.
  - A neighbour's header is read, never its audio (`resonate-album-place`, `PLACES_ASKED_AT_ONCE`), waited at
    most `PLACE_AWAITED_AT_MOST`.
- **The plan alone judges a gain stage; a converting plan always carries one** (so volume is a retune, not a
  shape change). `dop_survives` still reads `gain_config`. `fill`/`flush` pick byte copy or conversion from
  `is_transparent`.

### The catalog's hints and true peaks

- **What the catalog studied reaches the player through `Hinting`**, not gated on the vault: `TrackHints`
  (true peak, wall, measured gain) from `Library::hinting`, asked once at open.
- **A track nobody studied is measured where its peak would matter** (`true-peak` on, sample-packed non-DoP,
  gain with no peak asking a boost or a float source, and a seekable file its provider keeps on this device,
  `kept_on_this_device`: never a service song twice, never a live stream; a party's streamed song is studied by
  its seat, `party.md`). `measure::Measuring` decodes it whole on `resonate-peak`. `Track::peak` is a `Peak`
  (`Unasked`, `Measuring`, `Unmeasurable`) so a bad row is not re-decoded.
- **A measured peak is kept** (`Sources::measured` tells `Hinting::measured` off the engine thread): the library's
  `measured_peaks` (`library.md`) or the phones' catalog (`mobile.md`), forgotten when the file moves; a study's
  peak outranks it.

### Overs and the true-peak guard

- **Where nothing guards, samples past full scale are counted**: with `true-peak` off a running chain ends in
  `Overs`; `GainStage` counts its clamp. `OutputStatus::overs` totals them, surviving retunes
  (`overs_of_retired_chains`).
- **The guard is a lookahead gain, not a clipper, and touches nothing under the ceiling** (`TruePeak`, after gain
  before dither, on converting plans with `true-peak` on).
  - It reads oversampled by rate (`Sampling::at`: 4x under 96 kHz, 2x under 176.4, none above; about 192 kHz of
    grid, worst error near Nyquist is BS.1770's 0.7 dB); a phase passing -0.1 dBTP asks for the gain bringing it
    under, averaged over the lookahead.
  - **The quietest gain asked is held `frames_held_beside_a_read` either side before averaging**: a read is of
    ungained frames, so a gain rising beside it lets the interpolated peak past the ceiling.
  - A stream never passing is multiplied by exactly one, bit for bit, delayed `lookahead + REACH`.
    `Engine::swap_chain` flushes the running chain's tail first.
  - The interpolator is 96 taps (every phase must pass a near-Nyquist tone inside 0.1 dB; `TruePeakMeter` keeps
    8x). A bound (`quiet_below`, `loudest_that_could_beat`) and a partial `f32` read (`could_reach`) skip the
    full `f64` read without changing a bit. A guard at rest only steps its rings.
  - FMA (`fused.rs`) is on for x86 `fma` and `aarch64`; `GainStage` copies at unity.

## The sink

### Finding and naming sinks

- **A sink's formats are re-read when the node says they moved** (the node's `PARAMS` info, `EnumFormat`'s
  `SERIAL` flag flipping, `SinkRecord::formats_moved`; `SinkChange::Reformatted` resurveys). `current_rate` is the
  node's `Format` rate while running, else `clock.force-rate`, else `clock.rate`.
- **A global leaving the registry takes its proxy.** **A stream is disconnected, then its listener goes, then the
  stream**: `pw_stream_destroy` frees the hook list the listener's `spa_hook_remove` writes into, and libpipewire before
  0.3.72 removes a hook without waiting for the data thread, so `process` could read freed data. So a stream is an
  `Opened` whose `Drop` disconnects then takes the listener (never a tuple), and every close path only drops it.
  Bound nodes, devices and metadata are `Listened`, listener dropped before proxy, for the same reason.
- **Hardware-ness is about the `Device` above the node** (`device.id`; `Discovered::is_hardware` answers for the
  pair at snapshot time, whatever order they arrive). **The physical port is the Device's**: `Route` names the
  switched port, `EnumRoute` every port (the only place an unplugged one appears), and the node's
  `card.profile.device` names its seat (`DevicePorts::serving`), read only where the change mask says `PROPS`.
  `Plugged` and `HardwareVolume` (`route.hw-volume`) have an `Unsaid`, never drawn as `No`.
- **A metadata key cleared reads as unset** (a key with no value clears it; a key of nothing clears every key of
  that object). **Only the core subject's keys are read** (`CORE_ID`): per-node keys cleared when a node leaves
  would otherwise wipe the default sink.
- **The chosen sink is named, not numbered** (`EngineConfig::sink` is a `NodeName`, matched by `select_sink` per
  open; ids are per object). An unanswered name warns and falls back to the default until it turns up.
- **A sink may answer to more than one name**: `SinkInfo::is_named` (name or `aliases`) is the one test every
  stored-name match goes through; only a Cast receiver given by address has aliases (`cast.md`). A map keyed by
  node name follows it (`Equalisation::for_sink`, name outranking alias, on `Engine::bound_sink`;
  `follow_the_names_of_the_sink` retunes when names move; `eq.md`'s *The binding*).
- **Silence about a capability is not a refusal**: a node with no channels or formats is believed only for what it
  said. `SinkInfo::supports` stays strict (exact format at exact rate), though a format naming no channels takes
  any layout. Advertised formats and the graph's `allowed_rates` are separate fields.

### The PipeWire client

- **The client outlives its daemon.** A connection's objects are one `Graph` made by `Reaching`; main loop and
  context live for the process. A core error (broken pipe, reset, abort, missing) sends `Request::Lost` through
  the loop's channel (never torn down inside its callback), which drops streams and graph, drops pending `Sync`s,
  announces sinks removed and reconnects each second, the first connect being one more try.
- **A daemon silent without closing is lost too** (`HEARTBEAT_EVERY`, `DAEMON_ANSWERS_WITHIN`).
  **Nothing in the request callback sends on the request channel** (pipewire-rs runs it under the channel's lock, so
  it never returns). With no graph, syncs, opens and captures answer `Disconnected` at once.
- **A recording survives the restart**: `resonate-listen`'s `Sitting::until_full` asks `Held::is_lost` every
  `LOOKS_EVERY` and reopens. **A gap is silence of the time lost, not a splice** (`Recording::silence_for`), keeping
  wall-clock timing; a failed reopen adds none, so a mic gone all along is `NothingHeard`. A failed stop keeps the
  clip.
- **A client holds any number of streams, each steered by its own handle** (`StreamKey`, minted before the loop is
  asked, so an outliving handle cannot steer a stream opened after reconnect). A dropped `SinkStream` or
  `CaptureStream` closes its own. Several players each start a client.

### Volume

- **A device turning its own volume can take the slider, leaving the stream bit-perfect at any volume.**
  `device-volume` (off by default). `Attenuator::of` weighs it against `turns_its_own_volume` (`route.hw-volume`
  `Yes`, never `Unsaid`); a port saying `Always` (a network renderer, whose stream volume is heard late) takes it
  regardless. `Attenuator::leaves` is what the stream still applies (`Volume::MAX` where the device takes it;
  ReplayGain stays the stream's).
- `PipeWire::set_device_volume` sets `Route` on the `Device` (what pipewire-pulse writes; node `Props` would be
  software volume), **keeping balance and mute**. The slider starts where the device is (`Volume::heard_at`) and
  follows a desktop change (`SinkChange::Turned`, `follow_the_devices_volume`).
- **The engine's own sends echo back** (`Turns`, `turns.rs`: the last `TURNS_REMEMBERED` gains and all sent within
  `ECHOES_ARRIVE_WITHIN`); a reading within `A_DEVICES_HALF_STEP_DB` of any is an echo, since a device rounds to
  its steps (silence matches only silence). Read as turned elsewhere, an echo snapped the slider and cleared mute.
  Desktop mute is kept apart (`device_muted`).

### Position, latency and what is heard

- **`PlayerState`'s position is the frame heard, for every reader.** `Engine::position` takes off the ring, the
  chain's held (`frames_it_holds`) and `SinkStream::latency`, which every backend notes on its `StreamClock`
  (PipeWire `pw_time.delay`, WASAPI, Core Audio, Oboe, RemoteIO, a renderer's clock). Nothing corrects again
  (`lyrics.md`). A renderer counting `RelTime` in whole seconds is narrowed against the frames served (`upnp.md`,
  *The renderer's clock is read*).
- **Stream latency is counted in stream frames, converted where the graph tick rate is known**: `pw_time.delay`
  is in graph ticks, so the callback publishes `downstream(spec.rate)` as one `AtomicU64` (two atomics would tear).
- **Bit-perfect is what the graph runs at, read every cycle**: another client can hold it at a second rate
  (`GraphTime::graph_rate`; `OutputStatus::hears` demotes `mode` to `Converted`). **So is the stream's own volume**:
  the session manager restores per-stream volume and a mixer turns or mutes it as `Props`
  (`StreamLevels`, `StreamEvent::VolumeChanged`, `scaled_by_the_stream`), demoting without reopening. The engine's
  volume never goes there; `OutputPlan::mode` is unchanged.
- **The callback fills the quantum the graph asked for** (`pw_buffer.requested`, clamped to the pool), not the whole
  pool buffer (which drained the ring many quanta at a time and faked underruns).

### Formats and layouts

- **Twenty-four bits is one depth, two words.** `SampleFormat::S24` is the sign-extended low 24 bits of an `i32`,
  four bytes everywhere; a device may want three. `format::WireWord` is the difference: `build_stream` offers both,
  packed first (a conversion avoided is the point), and the graph's choice returns as `FormatChanged`. **Packing is
  in the graph's buffer, forward, allocation-free** (`process::pack`). A quantum whose padded words would not fit is
  filled into `Cycle::widened` (`QUANTUM_LIMIT_FRAMES`) in chunks until full or dry; the ring fills at the padded
  stride and DoP markers survive.
- **The settled layout is read from positions, never count** (`format::placed`: WAVE order via
  `Places::in_order`, the named layout only where its `spa_position` echoes it exactly, else `Discrete`; no positions
  keeps the asked layout if the count agrees). So a 5.0 stream reads back as itself and is not rebuilt.
- **A sink's advertised layouts are read the same way** (`format::advertised_layout`, `ChannelLayout::placed`, the
  one matcher; set, not order, so ALSA's 5.1 is 5.1; a side pair stands for a rear pair the device lacks). No or
  broken `position` array falls back to `from_count`.

### macOS

- **A device is two sinks, as a WASAPI endpoint is** (`resonate-coreaudio` over `resonate-apple`; `macos.md`).
  `coreaudio:<UID>` plays through the HAL mixer at the nominal rate (Float32) and is the default where the device
  is. `coreaudio-hog:<UID>` ("(exclusive)") takes hog mode, moves nominal rate then physical format to the song's
  (read back within 1.5 s, else `FormatRefused`), and puts mixing, format, rate and hog back in that order once the
  unit is disposed (`Prior::put_back` tries each; `Restoring` logs refusals).
  - **A hogged device's mixing is turned off** (`set_mixing`, the `mix?` property), so integer words carry through
    without Float32; a device that will not stop mixing still plays S16 and S24 but refuses S32
    (`needs_the_mixer_off`).
  - Formats offered per word at every rate a physical format carries (`formats::hog_formats`,
    `physical_for` picks the least depth then fewest channels; `hogged_layouts` also offers stereo past two
    channels on the first pair). S24/S32 go in a packed 32-bit word, S24 left-aligned (`Words::Padded`).
  - A latency asked is the device's buffer size (per process, so the mixer and others are untouched). An aggregate
    has no hogged sink; a device another program holds keeps its formats (`Remembered`).
- **A stream is a control thread beside the HAL's realtime thread** (`serving::launch`): unit, hog and restore
  are made and dropped there; an open answers within five seconds; refused start or stop is
  `StreamEvent::Refused`; `Drain` is told once the source has been empty for the latency; `Close` returns only once
  the hog is released. It reads the device every 500 ms, so a rate another program moved reads as
  `converted_by_the_graph`; a dead device is parked like any sink gone. A reshape keeps the unit where target, spec
  and latency stand (`refusal_of`).
- **Devices are told by listeners and checked by a poll** (`resonate-coreaudio-watch` nudges
  `resonate_audio::watch`). Volume and mute are the device's own scalar; `HardwareVolume::Yes` only for a settable
  scalar on a real device. `ways`, `formats`, `remembered`, `survey`, `clock`, `fill`, `drain`, `serving` are
  portable and tested on every host; `device`, `opening`, `backend` are macOS only. Nothing has been heard on a Mac.

## Fixtures

- **Graph tests skip with no daemon** (`capture.rs`, `stream.rs` read `Disconnected` at first discovery as a skip;
  other failures fail). Reconnect tests host their own daemon.
- **A hosted daemon has no session manager**, so a test needing frames gives the stream node a `PortConfig`
  (`passthrough`) over a `adapter.auto-port-config` sink and links ports with `pw-link`
  (`libpipewire-module-link-factory` loaded). `pw-cli` exits zero on a refused `set-param`, so assert what flowed.
  The microphone test's `audiotestsrc` node is `live = false` in one `node.group` with the dummy driver (driving
  itself it disarms its timer after a late buffer), and `nofail` since Fedora packages no `audiotestsrc`. Turn
  another client's stream by node id (`the_playback_node`), not name.
- **A hosted daemon is stopped (`SIGSTOP`) before a client lets go of a stream that answered a cycle late**
  (libpipewire 1.6's mixer crashes).
- **A test graph pulls at most eight times real time** (`pause_after_pulling`), or a late engine tick pads silence
  into byte-exact output. **A byte-exact DoP test pulls no faster than real time and only what the ring holds**
  (`play_fed_until`, `holds_a_whole`): a Mac runner stalls the engine past the ring. Real-time pulls catch up at most
  `PULLS_CAUGHT_UP_ON_AT_MOST`; a no-underrun test replays (`fewest_underruns`,
  `PLAYED_AGAIN_WHILE_THE_RING_RUNS_DRY`).
- **Fade tests pull whole blocks and wait for the graph to stand down** (coarse runner sleeps pulled small blocks
  slower than real time, cutting the sleep fade short); the sleep fade dozes
  `A_DOZE_A_STALLED_ENGINE_STILL_FADES` over `LONGER_THAN_A_DOZE_PULLED_FAST_SECONDS` of level. A test needing
  a stretch heard uses `play_paced_within`. A nudge measured across an underrun is retried (`nudged_once`,
  `NUDGES_TRIED_WHILE_THE_RING_RUNS_DRY`).
- **A test waits for the engine, not for audio time**: pulled frames are not the engine's wall clock. Wait on a
  condition (level heard, `Event::OutputChanged` with `THE_ENGINE_IS_WAITED_FOR`, a row's announcement).
- **A test comparing published position with played audio reads a state published after its pull**
  (`published_after_asking`): a parked engine thread has woken 60 to 200 ms late.
- **A seam on a ramp is a fall the dither cannot make**: only a fall over `DITHER_STEPS_THE_RAMP_BACK_BY_AT_MOST`
  frames counts.
- **A listening test's switches are anchored on frames in the music**, not pulls or pauses (`pull_until_reopened`,
  `pull_to`), each asked only once the ring holds `HELD_BEFORE_AN_ARM_IS_SWITCHED` (`AudioSource::frames_ready`),
  since a near-dry ring has no splice point.
- **A shuffle-spread test seeds its `Shuffler`** (the spread is a bound on most draws); through `Player` assert what
  every draw holds (`every_artist_kept_apart`, `JITTER_OF_A_STRIDE`).
- A test asserting which row plays pauses first (`stand_still`), since a loaded machine's decode failure skips.
- **A test's player is handed over once its first survey landed** (`once_surveyed`), or it catches the wrong
  survey. A test changing the graph waits for the engine to see it before pulling on.
- **Real-file fixtures are built by ffmpeg at test time; the suite skips without it.** `encoded.rs` also builds a
  rip through `flac`/`metaflac`, MP3s through `libmp3lame` and a CAF of its own (ffmpeg refuses AAC in CAF); its
  strict decode check disables metadata copying (FFmpeg 9.1 warns on a dropped `DURATION`).
  `RESONATE_REAL_FIXTURES` names a folder every file of which must probe and decode; unset skips.
- **A bus test reaches its service by unique name** (`Mpris::unique_name`; every harness claims the well-known one)
  and **waits for a sounding track** (`Harness::sounding`), since an opening row reads as `Playing` with no track.

## Platform boundary

- Sink identities, formats, timing, stream control and backend traits live in `resonate-audio` (reaches core, not a
  device API). `resonate-upnp::Beside` wraps the PipeWire backend and adds UPnP renderers and Cast receivers as
  sinks behind the same traits (`upnp.md`, `cast.md`). The engine depends on PipeWire on Linux, `resonate-wasapi`
  on Windows and `resonate-coreaudio` on macOS alone; `engine::desktop_backend` is the one place any is named.
  Android builds with `Player::with_sources_and_backend`.
- `Sources::spooling_under` supplies a writable spool folder and only that is tried; the Linux default stays
  `TMPDIR`, `/var/tmp`, then the system temporary folder, so a sandboxed document can spill without treating a URI
  as a path.
- Linux listen capture tests each make their own null sink and pick its monitor (`Listener::with_monitor`).
- `TagSet::explicit` reads the content and iTunes advisories (1 or 4 explicit, 2 censored, 0 unmarked), ID3 user
  text and Vorbis keys included. A true `EXPLICIT` flag also marks a file; a false one leaves it unmarked.
