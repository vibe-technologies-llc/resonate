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

Invariants from file to sink. Callback contract: `realtime.md`.

**The engine thread is one `Engine` over many files**: `engine.rs` holds the state, `run`'s loop and
the tick budget, and `engine/` one `impl Engine` a subject (`commands`, `transport`, `seeking`,
`moving`, `opening`, `filling`, `boundary`, `binding`, `reshaping`, `auditioning`, `in_step`,
`dozing`, `levels`, `resting`, `sinks`, `graph`, `publishing`), beside `output.rs` (the stream and
ring an `Output` holds), `arms.rs` and `splicing.rs`. A method another file calls is `pub(super)`.

## Decode

- **Depth: container, never decoder buffer.** symphonia leaves ALAC `bits_per_sample` unset;
  `declared_bits` asks each container (ALAC magic cookie, WAV `wValidBitsPerSample`, FLAC
  `STREAMINFO`, Matroska `BitDepth`, read per track entry and answered for the chosen track's number by
  `Segment::bit_depth_of`, so a video track before it or another audio track never lends its depth).
  Padding lies about the master.
- **Layout named only where the container places every channel as that layout does.**
  `positioned_layout` turns symphonia's speaker mask into core's `Places` and asks
  `ChannelLayout::placed`: a set a named layout holds is that layout (a side pair standing for the
  rear pair of a named layout with no sides, so a 5.1 on its sides is 5.1); any other set of three
  or more of the nine positions is `ChannelLayout::Placed`, its channels laid out in WAVE order as
  they arrive (3.0, 2.1, 3.1, 4.0 with a centre, 4.1, 6.0, hexagonal, 7.0 and the rest, so a
  downmix routes each by where it sits, never by index); a mask naming a position outside the nine
  (a front-centre pair, the tops) is `ChannelLayout::Discrete` (a same-count guess lets a downmix
  drop a 6.0's fourth channel as LFE).
- **Tags are read under the writer's naming, not only the container spec's.** `tags::Naming` decides
  from the key set (one `VORBIS_COMMENT_ONLY` name = Vorbis comments; ffmpeg's Matroska `ALBUM`,
  `DATE` otherwise reached the `TagSet` through nothing). What a reader never exposes is taken off
  the source first (`riff.rs`: WAV `INFO`, `id3 `; `matroska.rs`: segment `Title`); a WAV's `id3 `
  revision outranks `INFO`. Every metadata revision is read (`tags::Revisions`, oldest first, each
  absorbed alone so `Naming` weighs one writer's keys; symphonia `skip_to_latest` drops the rest).
  `Builder::listed` makes a name given twice in a revision every one of them for list fields
  (artist, album artist, genre, credits; `LISTED_APART_BY`, `id3_list`); title, album, id, number:
  last wins.
- **Text blank once trimmed is no tag** (`tags::given`, the one door into a `TagSet` slot, leaves it
  unchanged). ReplayGain values and numbers likewise (unparsable, zero or oversized keeps the earlier
  frame's value); a gain past `PLAUSIBLE_GAIN_DB` (+-64 dB) is no tag (it would reach the gain stage
  as infinity).
- **Gain heard = declared ReplayGain moved to our reference, else Sound Check, else encoder's.**
  `TagSet::replay_gain` stays as written (tag writing spells it back); `TagSet::heard_gain` is what
  engine, `info`, inspector and catalog `rg_*` read. Declared gain is raised by 89 dB less
  `REPLAYGAIN_REFERENCE_LOUDNESS` (`LUFS`/`LKFS` read 107 dB lower; outside 60-120 dB ignored).
  Neither declared: Sound Check (`iTunNORM`), then LAME header gains (`mpa::encoder_gain`, only where
  the tag after `Xing`/`Info` names an encoder in `LAME_ENCODERS`). Tag-declared peaks stand beside a
  fallback's gain.
- **Matroska length: the segment's, counted as well as read** (symphonia leaves `duration` unset).
  `Segment::duration` keeps the declaration while clusters stay within it; the count is a deliberate
  lower bound, read from at most `MAX_ELEMENTS_COUNTED` cluster children in total (past it the tally
  is lost like a walk cut short), and too-long declarations are detectable only for the first
  `A_OPUS`/`A_FLAC`/ `A_VORBIS` track. **Vorbis packet length is named by the previous packet**
  (`vorbis::Windows`). Matroska seeks are approximate (ms ticks).
- **Opus: `opus-rs`, registered beside symphonia's decoders** (symphonia 0.6 demuxes Opus, decodes
  none). **Billed at 48 kHz whatever the container says** (`opus::rate_of`; ffmpeg writes the input's
  rate as Matroska `SamplingFrequency`). **A stream keeps one decoder whatever its packets carry**: libopus
  drops a stereo stream to mono packets near 16-24 kbps, and `opus-rs` decodes a packet whose TOC
  channel bit differs from the decoder's as libopus does (a mono packet on both channels, keeping
  the stream's CELT band energies and SILK state; a stereo packet downmixed by a mono decoder), so a
  second decoder would start each switch from stale or empty state, a click and mispredicted bands
  (`a_stereo_opus_stream_switching_to_mono_packets_and_back_plays_each_switch_as_libopus_does`, a
  spliced stream against libopus's decode). `R128_TRACK_GAIN`/`R128_ALBUM_GAIN` read as ReplayGain 5 dB
  louder. **Pre-skip is the container's:** Ogg counts it inside granules, Matroska shifts by
  `CodecDelay`, MP4's edit list is read by the box scan. **Matroska's end is the last block's
  `DiscardPadding`**, kept per `A_OPUS` track (`Segment::discarded_frames(track, rate)`; another
  track's last block neither keeps nor replaces it, so the track the decoder selected is the one
  asked); declared length is counted from each packet's TOC byte (`Segment::opus_music`, for the
  counted track only), trusted only if nothing escaped the count. **Seeks start early** (`PRE_ROLL`, 19 200 frames: CELT
  predicts band energy from the previous frame) and discard those frames, never earlier than the track's own `start_ts` (an Ogg Opus file whose first granule is a few frames past zero, as ffmpeg writes one given a start offset, refuses a seek before its first packet as `OutOfRange`, which made Previous on such a song fail). A seek into a later link of a chained Ogg rolls back and floors the same way on that link's own timeline and track (`seek_along_the_chain`), so a stream rip's later link is not landed on CELT's burst. **AAC seeks start
  early too** (`AAC_PRE_ROLL`, four packets: the MDCT overlaps the previous packet, so a landing
  with no lead-in plays a fade-in), and every jump of a spliced M4A is a seek. The roll is taken in
  timestamps (`Timeline::rolled_back`), so it may reach into the priming but never before the
  track's start; a non-sample-accurate timeline rolls back in music frames. An AAC decoder keeps
  small state across `reset`, so a seeked decode agrees with playing through to within about
  -30 dB, not sample for sample.
- **WavPack Hybrid is billed as the lossy codec it decodes as** (`wavpack::HYBRID_CODEC_ID`,
  `Codec::WavPackHybrid`, not `is_lossless`); `wavpack.rs` rewrites packets because
  `symphonia-codec-wavpack` mishandles extended bits of 32-bit/float blocks; `.wvc` files are not
  read. **Vorbis setup headers are walked before symphonia reads them** (an ordered codebook can
  index past its table and abort in release; `vorbis::Vorbis`).
- **Own readers where symphonia has none:** Monkey's Audio (`ape.rs`; markers `MAC ` and `MACF`, else
  the probe opens the stored `RIFF` header as WAVE; 32-bit stereo refused; the last frame ends where
  the audio does, before a trailing APEv2 or ID3v1 tag and the terminating data, as the SDK counts it); WAVE too long for RIFF
  (`wide.rs`, RF64/BW64 `ds64` and Wave64; scan takes `.rf64`, `.w64`).
- **A FLAC is decoded through a window ending before the tags after its frames.** symphonia finds a
  FLAC frame's end by the next sync or the end of the stream, so an ID3v1, APE, Lyrics3 or footed
  ID3v2 tag after the last frame reads as that frame's tail, its CRC fails and the frame is
  dropped. Where the source can seek and the prescan found a FLAC (`Flac::frames_at`, where its
  last metadata block ends, past any stacked ID3v2 tags), `windowed::a_flac_ended_before_its_tags`
  measures the tags after the frames (`around.rs`, the walkers `past_leading_tags` and
  `before_trailing_tags` the vault measures with too, over one read of the last `TAIL_HELD` bytes,
  512, so an untagged FLAC costs a seek to the end and that read alone:
  `a_flac_with_nothing_after_its_frames_costs_one_read_of_its_tail`) and hands
  symphonia a `Windowed` stream ending where they begin, its length and `SeekFrom::End` the
  window's, so every decode, probe, seek and study hears the last frame. Since symphonia would then
  never see those tags, the ID3v1 and APE tags among them are read first with its own readers, in
  the order they stand, into the `FormatOptions` metadata log the probe starts from, so the tags read
  are those a whole open read. A source that cannot seek (a still-arriving spool) is left whole
  (`a_flac_with_tags_after_its_frames_decodes_every_frame_and_still_reads_them`,
  `a_seek_into_a_flac_with_tags_after_it_hears_its_last_frame`).
- **Every PCM symphonia names = `Codec::Pcm`; ADPCM = `Codec::Adpcm`** (lossy). **64-bit float
  decodes as 32-bit float** (`container::representable`); declared depth stays 64, written or not
  (`float_wider_than_it_decodes`, since a plain WAVE's IEEE `fmt ` names none), and
  `Decoder::hear_in_full` hands each block's samples beside it at their own precision as f64
  (`Decoder::heard_in_full`), for a reader that must compare every bit (the vault).
- **This build drops every priming itself** (`AudioDecoderOptions::gapless(false)`); only
  `MediaInfo::playable` trims. `container::priming` prefers `Track::delay`/`padding`/`num_frames`,
  else the box scan (`iTunSMPB`, else the `elst` entries) or an iTunes MP3 `COMM` note
  (`Priming::behind_a_decoder_delay` adds `MP3_DECODER_DELAY` to delay, subtracts it from padding).
  **`playable` = the first decoded frame heard and how many are heard, possibly open-ended;**
  `duration` = playable count (seek bar, `mpris:length`, `heard.rs`). `Priming` holds the count as
  `Option`: a reader can name a delay without a length and the priming must still go.
- **A stream may turn to another rate or channel count partway; a caller says whether it follows.**
  Three turns are caught: symphonia's Ogg reader answering `ResetRequired` at a chained link
  (`Coded::relink` takes the new link's audio track and makes its decoder afresh, swapped in before
  its first packet so a packet read ahead still drains through the old one), an MPEG audio frame
  header naming another rate or mono/stereo (`mpa::shape_of`, checked before decoding: symphonia's
  MPA decoder refuses a frame of another shape as undecodable, which played as silence), and any
  decoder handing back a buffer of another rate or count (`sounding_of`). The decoder hands out a
  zero-frame `DecodeStatus::Reformatted(spec)` before the first frame of the new shape (`announced`
  against the pending packet's `sounding`, `change_ahead`), and `Decoder::sounding` names what it
  now decodes. Without `Decoder::follow_format_changes` a turn is `Error::FormatChanged { from, to }`
  instead, so a reader built for one shape (the vault's FLAC and WAVE encoders) refuses rather than
  reads on in the wrong shape. The engine, a delivery's length check, the fuzz target, true-peak
  measuring (`measure::loudest` reads each shape through a `TruePeakMeter::at` of its own and keeps
  the largest), analysis (`analysis.md`) and the vault's `pcm_of` (`vault.md`) follow. **Positions stay on the clock of the rate the track opened at** (`MediaInfo::spec.rate`):
  `Decoder::position`, `seek`, `duration` and `playable` count opening-rate frames, a block at
  another rate advances the clock by its length rescaled (`on_the_clock`, carrying the remainder),
  and `Frames::rescaled` is the one conversion. `TrackState::source` stays the opening spec, so
  every reader of a position (MPRIS, the phones, Discord, `heard.rs`) converts by its rate.
- **A chained Ogg is walked at open and seeks across its links.** `ogg::chain` reads the last page in
  the file (8 KiB of tail, else 64 KiB) and walks the pages only where its serial is not the
  first's: each run of beginning-of-stream pages starts a link, whose Vorbis or Opus identification
  names its rate (`Prescan::chain`). **An Ogg stream's length is its last granule less where its
  granules start and less Opus's pre-skip**, in a chain or alone, so a stream stamped from above
  zero is no longer than it plays, an unchained Opus plays no padding past its end, and each later
  link begins where the one before ends. The start is the first audio page's granule less what its
  packets finish (`granules_before_the_audio`: every Opus packet by its TOC byte, every Vorbis
  packet after the first by its mode's block and the one before, read no further than the stream's
  own pages); an unchained seekable file reads it through `ogg::started_at` without walking the file
  (`Prescan::ogg_start`, `an_unchained_ogg_starting_after_zero_declares_and_plays_only_its_music`). A
  stream whose audio is all on one page (`LAST_OF_STREAM` on the first audio page) cannot tell a
  start offset from untrimmed padding, and reads as the reader decodes it. The chain's length on the
  opening clock replaces the first link's as
  `duration` and as the end of `playable`, so the decoder no longer stops at the first link. **Links
  after the first trim their own priming and padding**: the padding as symphonia's packet trims name
  it (`Trims`), the priming as the track's delay (`Coded::priming_within`), since the reader names an
  Opus link's pre-skip as that delay and puts no leading trim on a packet
  (`every_link_of_a_chained_ogg_plays_as_it_does_decoded_alone`). A later link's music starts that
  delay after the reader's stamp on its first packet (`Coded::place_the_link`), not after
  `track.start_ts`, which symphonia leaves before zero for a stream of one page whatever its packets
  are stamped. The first link keeps its window's start and trims its tail. A seek lands by link
  (`seek_along_the_chain`): into a link behind the reader it reopens the reader at the head
  (`container::reopened`, re-probing the stream symphonia hands back; the reader is held by a `Spent`
  placeholder meanwhile), walks packets without decoding to the link, converts the asked position
  into the link's own frames once, and seeks and skips inside it on the link's own `Timeline` and
  decoded frames (`Landing::InALink`, `Decoder::skip_decoded`), so a seek into a link of another
  sample rate lands on the exact link frame rather than rounding across clocks twice
  (`a_seek_to_the_head_of_a_later_link_of_a_chained_ogg_hears_every_frame_from_there`,
  `a_seek_into_a_later_link_of_another_rate_lands_on_the_exact_link_frame`).
- **A seek into Ogg Vorbis decodes the packet it lands on and hears nothing of it**
  (`Decoder::past_the_warm_up`), in a chain or not: a reset decoder has nothing to lap the first
  packet with, and hands back half of that packet's block where the reader's stamps count a quarter
  of it and of the block before, so it is neither the music nor its length. The position is the
  next packet's stamp; symphonia lands half a long block early, so that is never past the frame asked
  for. Ogg Vorbis music starts at the track's delay after its `start_ts`
  (`Carrying::VorbisInOgg`), zero but for a stream stamped from above it
  (`a_seek_into_a_vorbis_hears_what_decoding_from_the_start_hears_there`). **symphonia refuses a
  timestamp past `start_ts` plus the last granule**, which for Vorbis, starting before zero, is
  inside the last half block of the music, so such a seek lands at the latest it takes and decodes on
  (`seek_within`, `past_the_readers_own_end`).
- **An edit list plays in the order it lists its edits.** `elst` entries continuing one another in
  media time (within a tick) join; zero-length entries and leading or trailing empty edits are
  dropped. One stretch left is the gapless window as ever (`MediaInfo::splices` `None`). More are
  `Splices` (`Edit::Music` in music frames, counted from the earliest frame any edit reads, which is
  the priming; `Edit::Silence` for an empty edit between music), `playable` lasting their sum. The
  decoder walks them itself (`Decoder::spliced_block`): where an edit does not continue where the
  reader stands it seeks there (a cut skips ahead, a reorder seeks back), an empty edit is handed
  out as silence, and `seek`, `confine` (a cue span over a spliced file) and a settled spool place a
  heard frame through `Splices::place_of`. The list is read once at open into one `Arc<[Edit]>`;
  walking it allocates nothing. A source that cannot seek skips ahead to a cut and leaves out an edit
  reaching back (it cannot go back; the rest of the list plays on, so the track runs shorter than
  its `playable`). Splices reaching past the samples `stts` holds play the first stretch alone.
  **The list is kept in the media's ticks and rescaled to the decoder's rate on asking**
  (`Edited::priming_at`), so a track whose `mdhd` timescale is not its sample rate (HE-AAC's core
  rate) is still honoured; only an `iTunSMPB` declaration, which counts output frames, is declined
  where the timescale disagrees. **The whole `elst` is read** (the box up to `MAX_EDIT_LIST_BYTES`,
  1 MiB; a count the box cannot hold declines the list rather than reading a prefix). **An edit's
  media rate is honoured: a dwell (rate 0) holds one frame, which for audio is no sound, so it is
  an empty edit** (silence for its segment, and dropped where leading or trailing); **any other
  non-unity rate declines the whole list**, since the player has no varispeed and a window claimed
  at normal speed would be wrong.
  **Fragmented MP4 length is in the fragments, not `moov`** (`mvex/mehd`, else the top-level `sidx`
  boxes added up, one a DASH segment, those naming the sound track's id or else the first one's:
  `Movie::fragmented_length`; the walk goes on past `MAX_CHILD_BOXES` top-level boxes once a `sidx`
  is seen, `MAX_INDEX_ROUNDS` times).
- **MP3 naming no length is counted where bitrate moves.** symphonia reckons a stream with no
  Xing/Info count and no VBRI from its first sixteen frames (off by half for VBR);
  `mpa::counted_frames` (`Prescan::buffered`, whole sources only) walks every frame header (at most
  `MOST_FRAMES_WALKED`, past which the reader's reckoning stands), leaving streams whose header
  names frames, and constant rate, to the reader. A seek past the reader's shorter reckoning lands
  on its last frame and decodes on. **A walk is done once, by the scan, and playback is told its
  result** (`Walked`, on `MediaInfo::walked`): the frame count above and the Matroska cluster tally
  (counted length, discard padding, Opus and framed sample counts, the counted track) are what
  `Prescan::buffered` found, written as one text (`Walked::written`) that `Sources` hands back through
  `Hinting::walked` at every open but the scan's (`probe_scanned` opens afresh, so a revised walk is
  never fed its own old answer). A hint is believed only for a source of the byte length it was read
  at (`Walked::size`; the library gives its row's `file_size`) and, where the hint carries one
  (`Walked::stamped`, the library giving its row's `modified`), only while the file's live modification
  stamp is that one (`Walked::believed_at`, read by `Sources::walked`): a file another program rewrote
  since the scan, even to the same length, is walked again. A source whose provider hints nothing (the phones) walks as before
  (`a_walk_read_before_spares_the_frame_walk_of_a_file_of_the_same_size`,
  `a_walk_read_of_a_file_of_another_size_is_not_believed`,
  `a_file_replaced_by_one_of_the_same_length_is_walked_again`,
  `a_count_already_known_stands_in_for_the_walk_of_the_clusters`).
- **MPEG audio and ADTS seek from marks, not from the first frame** (`framed::Framed` wraps
  symphonia's `MpaReader` and `AdtsReader`). A seek walks frame headers itself (`Framing::walk`) from
  the latest of: a mark at least `Framing::LEAD` short of the target (MPEG: room for the bit
  reservoir), the reader's position, the first music frame. Marks are kept every
  `MARKED_EVERY_FRAMES` (32) from walked and heard frames; where a seek finds the reader elsewhere
  than the summed packet lengths say, every heard mark since the last exact position goes. ADTS is
  held to a drift bound (symphonia's AAC keeps state across `reset`), MP3 to equality.
- **`Timeline` holds where the music starts, not the priming length:** one `music_at: Timestamp`,
  zero where the reader named the delay (negative PTS), else `Track::start_ts` plus scanned priming
  (Ogg sets `start_ts` to `-delay`). A seek can land ahead of it (`short_of_the_music`); on a
  non-sample-accurate timeline (Matroska) a landing on the first packet drops `MediaInfo::priming`
  whole.
- **A picture is found once, copied once; the caller says who copies.** `probe_pictured` is the one
  open answering tags and picture together (`Picturing`: `Whether` copies nothing, `Copied` answers
  bytes; a row the sources stand in for answers `Pictured::StoodIn`). Library scan uses
  `probe_scanned` (`library.md`) and digests the first `PACKETS_DIGESTED` (48) packets into a
  `PacketDigest` on the same open (identifies a moved file once retagged). `TagSource::read` takes
  the `Picturing`, so no implementation reads tags and picture through separate opens. The engine's
  `catalog::whole` probes under `Copied` and files bytes where the picture is waited on, else into
  `Spares` (outside `ART_BYTES_HELD` until drawn). `MAX_COVER_BYTES` (24 MiB) is checked against
  `data.len()` before `to_vec` (oversized visuals are declined, not read failures); `choose` prefers
  front cover, then `Other`/untyped, never icon, leaflet, back cover, disc, portrait. A picture's
  format is its magic bytes', its declared media type only where they name none (`decode_visual`,
  the attachments too), and `decode_cover` and the vault read `CoverArt::format_of_its_bytes`, so a
  mislabelled picture still draws.
- **Engine catalog follows the file.** Each entry keeps file size+mtime (`Stamp`), weighed at most
  every `LOOKED_AT_THE_FILE_EVERY` by the reader thread (queued by the lookup, `Held::to_look`, after
  the lock is released); a changed file is forgotten and the revision bumped; a failed read
  (`Look::Failed`) is reclaimed after `READ_AGAIN_AFTER`. Nothing stats under the lock or on the
  caller's thread: a stalled mount stalls the reader alone.
- **Hand-rolled parsers never allocate what a header declares:** `riff.rs`, `matroska.rs` read
  `declared.min(MAX_…_BYTES)` (`id3 ` chunk via a `take` growing only as bytes arrive), then seek
  absolutely past the claimed element. What can crash symphonia is guarded where the prescan sees
  it: `container::open` refuses more channels than a WAVE layout holds (`Error::TooManyChannels`) or
  a mask `riff::a_mask_the_decoder_cannot_widen` (`Error::ChannelMaskNotRepresentable`); `caf.rs`
  checks the CAF reader's declared values first (`Error::PacketTooLarge` and its siblings).
- **Non-seekable sources are spooled; only one too long to spool is read from its head.**
  `container::open` reads it into memory up to `SPOOLED_AT_MOST` (256 MiB) for at most
  `SPOOLED_WITHIN` (750 ms); ending inside both, it opens seekable. The reads go through a
  `Carrier` (a `resonate-head` thread), so a read that stalls is waited on only for what is left of
  the budget: at the deadline the stream is handed on with that read still in flight, and the bytes
  it returns later are the first the spool or the replay reads, then the stream is read directly
  again (`a_read_stalled_past_the_spool_deadline_is_handed_on_and_its_bytes_follow_the_head`). A
  stream still arriving goes on onto disc: `spool::Spool` = unnamed unlinked file under `TMPDIR` else `/var/tmp` (`/tmp` is tmpfs
  on Arch, Fedora, Flatpak), copied by a `resonate-spool` thread up to `SPOOLED_ON_DISC_AT_MOST`
  (8 GiB) or the room on the volume the spool was placed on less `LEFT_FREE_ON_DISC` (256 MiB),
  whichever is less (`fstatvfs` of the file on Unix, `fs4` on the folder it was made in on Windows,
  measured through `beginning_measured`'s seam:
  `a_spool_is_admitted_by_the_room_on_the_volume_of_the_folder_it_is_placed_in`): a
  source whose length is known and does not fit is refused before a byte is written
  (`spool::Refusal::NoRoom`; the stream plays from its head, a DSD or Monkey's Audio file that
  must be whole is `Error::NoRoomToSpool`) (`a_source_longer_than_the_disc_has_room_for_is_refused_before_anything_is_written`); symphonia gets the `Spooling` side (`is_seekable() == false`). **Once all has arrived it
  can seek:** `Decoder::settle_the_spool` reopens the file as seekable `Unspooled` at the old
  decoder's frame; the engine asks every pass (`Engine::settle_what_was_spooled`) and republishes the
  digest so MPRIS `CanSeek` follows. One cut short never claims to be whole. DSF, DSDIFF and
  Monkey's Audio are read by seeking, so one too long for memory is spooled whole on disc with the
  open waiting (`spooled_whole_on_disc`); only where that cannot be done is it
  `Error::ReadBySeeking`.
- **A live stream is never spooled.** `MediaStream::is_live` (`Streamed::live`, through
  `PlayedInPlace`) says what is read has no end and arrives no faster than it is heard:
  `open_spooling_within` keeps `LIVE_HEAD_HELD` (64 KiB) for the prescan and reads the rest as it
  plays, since a spool that read ahead outran the broadcast, was taken for a stalled read and ended
  the song once what it held was heard
  (`a_live_source_is_read_only_as_it_is_heard_and_never_spooled_ahead`). `MediaInfo::is_live`
  carries it to the engine and the digest. There it is played at its own speed whatever speed is
  chosen (`Decoded::live`, told as a speed held), a pause is a stop, and a play opens it again at
  what is being sent then, from a media key or the bus as from the window
  (`a_pause_on_the_air_stops_and_a_play_opens_the_broadcast_again`).
- **A spool may be fed from outside the open, and then it is the stream.** `Arriving` (codec) is a
  spool with no copy thread: its owner `take`s bytes as they come, ends it `ended` (whole) or
  `stopped` (an `io::ErrorKind` every reader meets once it has read what arrived, never an end of
  stream; letting go of it unended stops it as a broken pipe), and hands out any number of readers
  from the first byte: `media` for a decoder, `followed` for whoever keeps the bytes
  (`read_by` waits no longer than a deadline). `MediaStream::spool` names the spool behind such a
  stream, so `Sources::open` hands it on with no read deadline over it (a wait for bytes that have
  not arrived is not a stalled read) and `open_spooling_within` reads its head where it lies
  (`ARRIVING_HEAD_AT_LEAST`, 64 KiB, or what came within the wait) in place of copying it into a
  spool of its own: all arrived, it opens seekable at once; still arriving, the decoder streams it
  and `settle_the_spool` makes it seekable once whole, as for any spool
  (`a_song_still_arriving_is_heard_from_what_has_arrived_and_seeks_once_it_has_all_arrived`,
  `a_song_that_had_all_arrived_before_it_was_opened_seeks_at_once`,
  `a_song_whose_arrival_stops_part_way_plays_what_arrived_and_then_fails`). It is admitted by the
  room on its volume like any spool (`ROOM_AN_ARRIVAL_NEEDS`, 512 MiB, its length being unknown)
  and refuses bytes past its ceiling. The library feeds one from a delivery being downloaded
  (`providers.md`). **Its row follows where the song is kept and the decoder never notices**:
  `Command::Relocate` renames the row while the open decoder reads on from the spool it has, so a
  song landing mid-play is heard byte for byte with one open and no gap, and one whose arrival
  stops fails as `Cause::Unreadable` with the queue playing on
  (`a_song_still_arriving_plays_on_byte_for_byte_as_it_lands_and_its_row_follows_where_it_is_kept`,
  `a_song_whose_arrival_stops_as_it_plays_fails_as_unreadable_and_the_queue_plays_on`).
- **Until it can seek, a track keeps its stream.** A rebuild discards ring and carry and seeks the
  decoder back, impossible for such a track. `Engine::seek` refuses with `codec::Error::NotSeekable`
  (`Cause::CannotSeek`) except a seek to its start; a stream-rebuilding setting goes through
  `rebind_where_it_stands`, owed until `settle_what_was_spooled` pays it. Graph-forced rebuilds
  (device gone, renegotiation, stalled discard) still happen at once.
- **A cue track is a window on a file; the window lives in the decoder.** `Decoder::open_span` seeks
  to the span's first frame, stops at its last, rewrites `MediaInfo::duration` to the span length, so
  upstream sees a short file; `self.position` stays absolute, only `position()`/`seek()` convert.
  `probe_span` = `probe` through the same cut. A sheet's 1/75 s unit is a `sector`, never a frame
  (`CueStamp::at` is the one conversion). `confine` writes the row's own `TagSet` over the file's
  where a cut names the span's start frame (`CueFile::cut_at`; scan rows use the same call).
  `cue::cut_for` finds the cut: the file's embedded `MediaInfo::cue`, else the sheet beside a local
  file (`<stem>.cue`, then `<name>.cue`) whose `FILE` line names it as scan matching does
  (`library.md`) or whose only cut it is, else a sheet in one of the `DEEPEST_FOLDER_A_SHEET_NAMES`
  folders above (`cue::above`).
- **Track start is a type:** `CueTrack::start` is a `CueStart`, `Written(CueStamp)` for text sheets,
  `Sampled(Frames)` for a FLAC `CUESHEET` block (never rounded to a sector). `MediaInfo::cue` =
  Vorbis `CUESHEET` comment, else the binary block `flac.rs` walks, else chapters
  (`container::chaptered`; two or more distinct starts). **Matroska chapters are read by the
  prescan, hidden from symphonia**, whose reader refuses an `EditionEntry` without `EditionUID`
  (omitted by ffmpeg). The lead-out is `CueTrackKind::Data`: `audio_tracks` skips it, `span_of` reads
  its offset as the last audio track's end.
- **Sheet edge cases, settled once.** A track belongs to the file its `INDEX 01` is in, whichever
  `FILE` line its `TRACK` followed (EAC gaps-appended). A pregap inside one file heads the track it
  leads into (`CueTrack::heard_from`; `PREGAP` is not read). A track whose `INDEX 01` does not read,
  or that starts before or with the one ahead of it in its file (a shared `INDEX 01` would be a
  span of no frames), is dropped
  (`a_track_sharing_the_first_index_of_the_one_ahead_of_it_is_left_out`). A `FILE` line may name a folder
  below its sheet (`cue::folder_named`). A sheet is read as far as it parses and never fails (only the
  source and `LARGEST_CUE_SHEET` raise a `codec::Error`); text goes through `resonate_core::text`
  (`rust-style.md`) and a renamed sheet is written back in the code page it was read in.

## DSD

- **Carrier rate is what the workspace sees, DoP or decimated.** `SampleRate` caps at 768 kHz
  (`MAX_HZ`), so `DsdRate` holds the native rate and `carrier()` = `hz / 16`; DSD64 = 176.4 kHz
  `S24` stereo either way and nothing downstream needs a special case. DSD512's carrier is out of
  range: `RateNotRepresentable` at open.
- **`Packing` is the guard.** On `MediaInfo` and `OutputPlan`; `untouched`, sole constructor of
  `DopMarked`, writes `resample`, `equalisation`, `gain`, `dither_to`, `shaping` as literals: no path
  from packed source to staged plan
  (`no_setting_the_pane_offers_can_produce_a_marked_plan_with_a_stage_in_it`).
- **DoP is opt-in, off by default** (`EngineConfig::dop`): DoP into a DAC that does not decode it is
  full-scale white noise. Gate: `SinkInfo::supports` exactly, never `best_spec_for` (its
  widest-format fallback truncates DoP to S16 noise; layout fold rewrites markers).
  `Decoder::set_output_format` = samples in this format, clears packing; DoP only via `deliver`.
- **All-zero DSD byte is negative full scale, not silence.** DSF final-block padding is truncated
  against the declared sample count; the decimator FIR history is primed with `DSD_SILENCE` (`0x69`);
  a seek gap is filled from `Packing::silence`, not PCM zeros.
- **The ring is told what wire silence is.** `ring` takes a `Silence` (`Unmarked`, or `Marked`:
  four-byte word + alternate) so the DoP marker keeps alternating through a gap; sole constructor
  `Packing::silence`. `Silence` is `Copy` and allocation-free (`RingConsumer::fill` is the RT
  thread). **A gap is a gap however opened:** a ring dry mid-track would lose a DoP DAC's lock, so
  `fill` pads the rest of the quantum after an underrun, except at a track's end
  (`Discard::finished`). The marker alternates by the decoder's absolute frame (shifted by one where
  a handover asked, below), `Silence` by its own count, and is read off audio by sign
  (`dop::packed`); both gap edges are exact (`Silence::follows`, `RingConsumer::realigned`).
- **A gapless handover between DoP rows carries the marker on.** The entering row's decoder starts
  at its frame 0, which would repeat the marker after a leaving row of an odd frame count (a DAC
  may read that as lost lock), so `hand_on_to` reads the leaving decoder's `Decoder::marker_due`
  and tells the entering one `Decoder::mark_next_with` it (`dsd::Stream::marked_ahead_by`, 0 or 1,
  added to the frame the marker is read from, kept across seeks). The DoP ring's turn steps nothing
  (it never scales); `Engine::may_hand_on` refuses DoP only where the decoder is away and cannot
  name its marker
  (`dop_rows_play_on_through_one_stream_with_no_drain_no_gap_and_the_marker_unbroken_across_them`).
- **Starve cost is counted in frames, apart from faults:** the ring adds frames asked for and not
  handed to one `AtomicU64` (never for a track's ending short chunk), `RingMonitor::went_without`
  swaps it out, added before the fault is raised. `Event::Underrun` carries frames missed since the
  last one told; exact where the fault queue is not (no room: bare count in `RtFault::Dropped`).
- **Decimation is at the modulator's level unless PCM's is asked for.** DSD full scale = 50 %
  modulation, so a master decimates ~6 dB quieter than the same PCM music. `EngineConfig::dsd_like_pcm`
  (off): `plan_for` adds `DSD_MODULATION_DB` to gain wherever it decimates, capped at a known peak,
  ridden by the true-peak guard where none known. A DoP plan is never raised. `retune` sets the chain's gain through
  the same `replay_gain_as_planned`, so a volume or ReplayGain change keeps the raise.
- **Decimation is a conversion; DoP returns once nothing blocks it.** `plan_for` reads the source's
  `Packing`, not its spec: `DopMarked` delivered as samples = `OutputMode::Converted`, no
  `NO_CONVERT`. `retune` asks `packs_again` and rebinds into the marked plan where `dop_survives`.
  A retune that DoP still survives (`Engine::retune_for` seeing `Packing::DopMarked` and
  `dop_survives`) leaves the open stream alone, updating only the ring's heard level for mute
  (`a_dop_stream_whose_device_turns_the_volume_keeps_its_stream_across_volume_and_mute_changes`,
  `a_mute_asked_of_a_dop_stream_while_a_boundary_waits_silences_the_entering_row_too`,
  `moving_balance_off_neutral_and_back_leaves_dop_and_returns_to_it`).
- **DST-compressed DSDIFF unpacks into the stream an uncompressed one would be** (`dsd::unpacked`,
  `dst::Unpacked`; `FRTE` = frame count, absent: `DsdChunkMissing`; a count the `DST ` chunk cannot hold, one `DSTF` header
  of 12 bytes a frame after the `FRTE` chunk, is bounded to what fits by `frames_that_fit`, so the
  duration and seek range are never past the stored frames). **Frame index found as
  reached:** `dst::Walk` resumes over `DSTF` headers only as far as a read or seek asks. `dst.rs` =
  ISO/IEC 14496-3 subpart 10 as FFmpeg reads it; tests carry their own encoder.
  **A DST frame that will not unpack, or is longer than `PACKED_FRAME_AT_MOST_RAW_FRAMES` (8) raw
  frames (`longest_packed_frame`, never read into memory), plays as one frame of `DSD_SILENCE`**;
  the DSD path counts no holes.
- **An undecodable packet plays as the silence it would have lasted** (`DecodeError` gives `fill` the
  packet's length via `PacketSpan`; one declaring none lasts as long as the last that decoded,
  `Coded::last_lasted`), handed out at most `SILENCE_HANDED_OUT_AT_ONCE` (8 192) frames a block.
  **Holes are counted; all-holes streams refused:** `SILENT_PACKETS_BEFORE_REFUSING` (64) failures
  with no packet ever decoded = `Error::PacketUndecodable`. `Decoder::refuse_holes` makes the first
  hole that error: the vault calls it on what it keeps, so a damaged source is refused
  `NotValidated`.
- **A DSD file's tags are read whole** (ID3 to its declared length up to `MAX_METADATA_BYTES`: a flat
  cut made symphonia refuse a tag with a large cover; DSDIFF `DIIN` fills only what ID3 left empty;
  a DSDIFF's last `ID3 ` chunk is the one read). The tag writer writes both containers' ID3 tag and
  leaves `DIIN` but for a field taken away (`library.md`).
  **Channels are placed where the file says, never by count** (DSF `fmt ` channel type, DSDIFF
  `CHNL` ids; `dsd::placed`; disagreement gives an unnamed layout by count). **DSF bit-reverses, DFF
  does not** (DSF `fmt ` `1` = LSB-first, `8` = MSB-first; wrong order is distorted music, not an
  obvious failure, so a test decodes both orders to the same tone).
- **The decimator is the codec's own** (layering forbids `resonate-dsp`): Kaiser-windowed sinc,
  decimate by 16, 512 taps at DSD64, **kernel growing with rate** (1 024 at DSD128, 2 048 at DSD256,
  `fir_bytes_for`) so the transition band is as narrow in hertz and the audio band as flat. Cutoff
  45 kHz absolute (a box average is the wrong shape: shaped noise rises steeply above 30 kHz),
  >=90 dB at output Nyquist; a DC blocker follows. The filter overshoots a step into all-ones, so
  full scale saturates at 8 388 607 (a 24-bit wire would read 8 388 608 as negative full scale).

## Sources

- **`LocalFiles` is the local provider**, replaced under `SourceId::local()` by the vault's
  `VaultFiles` where a vault is open (`vault.md`); other `MediaLocation`s are refused by name unless
  a provider is registered (seam proved in `crates/resonate-engine/tests/transport.rs`). A provider
  returns a `Read + Seek + Send + Sync` stream and says whether it is seekable; forward-only is
  spooled.
- **A non-filesystem provider is waited on for `Sources::OPENED_WITHIN` only.** `SourceId::local()`
  opens in line (a scan opens hundreds of thousands of files), any other provider on a
  `resonate-open` thread: no answer in time = `Error::OpenTookTooLong`. The abandoned call is not
  stopped, so a provider puts its own deadline on the network. **Reads likewise:** a `Deadlined`
  stream sends every read and seek to a `resonate-read` thread, waited on for
  `Sources::READ_WITHIN`; no answer = `io::ErrorKind::TimedOut`, stream stalled, engine fails the
  track instead of hanging. **A read costs one copy and no allocation once warm**: the stream
  sends its spare buffer with the ask, the thread resizes it (zeroing only growth, up to
  `LARGEST_READ_ASKED`, 1 MiB), reads into it and returns it, and the caller copies the bytes out
  once (the thread may outlive the call, so it never holds the caller's slice)
  (`the_bytes_a_deadlined_stream_serves_are_the_bytes_the_source_held_whatever_the_buffer_asked_with`).
  The local source, vault objects included, is never behind it. **A network stream of known length
  is seekable** (the Subsonic source's `resonate_fetch::Seeking` asks by `Range`; `providers.md`),
  so it is probed off its head and seeked in place, never spooled.
- **A stream is asked for with what its song is shown by** (`StreamRequest::shown`, a
  `SongShown`: artist, album and a `Cover`), beside the title in `media_name`, which only a sink
  with a screen reads (`cast.md`, `upnp.md`). The `Cover` is read when a backend asks for its
  picture and never by the engine, so a PipeWire or WASAPI stream reads nothing; a track keeps the
  one it made, so a seek's fresh stream reads no file again, and a file moved while queued gets a
  new one (`a_seek_opening_a_fresh_stream_reuses_the_cover_already_read`,
  `a_stream_is_asked_for_with_what_its_song_is_shown_by_and_a_cover_read_only_when_asked`).
  The picture is resolved through `Sources`'s `Covers` seam (`Sources::covered_by`, beside
  `StandIn` and `Hinting`, keeping the engine blind to any catalog): `Sources::cover` first (the
  catalog's own cover — `Library::covers` on the desktop, which reads `album_covers` and decodes a
  vault JXL cover through `Vault::picture`, and `Hinted` on the phones, which reads
  `Catalog::pictured` — matching the order the window and the phones show a song's cover in), then
  the file's own embedded picture (`probe_cover_art`), then `Sources::fallback_cover` (on the
  desktop, a picture beside the local file in the album's folder through `FolderCovers`). A player
  given no `Covers` reads `probe_cover_art` alone; the seam is asked once per song and off the
  engine thread, and a failing or slow seam never stops or delays playback
  (`a_files_own_picture_beats_a_fallback_and_a_catalog_cover_outranks_it`,
  `a_song_without_a_picture_asks_the_cover_seam_once_and_off_the_engine_thread`,
  `a_failing_or_slow_cover_seam_never_stops_or_delays_a_song_playing`).
- **Every track opens off the engine thread.** `Engine::start` hands the row to an `Opening` (a
  `resonate-track-open` thread running `Unwrapped::open`) while the engine answers commands
  (play/pause change whether it plays once landed, seek moves where it starts, stop/load/skip drop
  it), publishing `Loading`. **A seek asked in time waits for the rate:** `Command::SeekToMoment`
  carries a `Duration`, kept on the opening as `OpensAt::Moment` and turned into frames by the rate
  the stream opens at, so a caller who cannot know that rate (a song played in place from a service)
  never converts by a guess; on a track already open it is `Command::Seek` at that track's rate
  (`a_moment_asked_while_a_track_opens_lands_by_the_rate_it_opens_at`). **The command that began
  an opening is answered by its landing** (`OPENING_ANSWERED_WITHIN`, or the opening being dropped,
  answers `Ok`). A failed landing nothing
  waited on is passed over while playing (`Engine::fail`), else `Event::Failed`; thread stopping
  unanswered = `Error::OpenerStopped`. **An opening is published as what it will land as:**
  `Buffering` while the transport means to play, `Paused` where not.
- **A track that cannot seek decodes off the engine thread** (a still-arriving spool or replayed pipe
  waits for bytes with no deadline). `Track::next_block` lends the decoder (`lending::Decoding`) to a
  `resonate-decode` worker; the engine answers `Block::Awaited`, `fill` returns
  `Filled::WhenTheSourceAnswers`, the answer is taken next pass. A delivery set while the decoder is
  away is owed and applied as it comes home. Worker stopping unanswered = `Error::DecoderStopped`.

## Transport

- **Rows of one format play on gaplessly; a boundary that moves the format drains.** Samples are
  untouched, so there is no setting. While the transport plays and the decoder stands within
  `OPENED_AHEAD_BY` (10 s) of a row's end, `open_ahead` opens the row a natural advance lands on
  (`Queue::follows_naturally_after`: the next waiting or in-order row, the same row under repeat-track,
  the first on a wrap only without shuffle) on a `resonate-track-open` thread as an `Ahead`. When
  the decoder ends (`Filled::AtTheEnd`, `Track::ended`), `Engine::hand_on` weighs the landed row's
  plan on the bound sink against the open one (`keeps_its_stream_for`: same stream, packing and ring
  depth, the depth weighed with the *entering* chain's block, `OutputPlan::frames_a_block_becomes`,
  so a turn from 96 kHz onto 8 kHz at a 100 ms buffer, whose resampler writes twelve times the
  block, drains and reopens on a ring sized for it rather than keeping one it can never write
  into): kept, the entering `Track` replaces the leaving one with no flush and no drain. A plan
  `same_shape_as` the open one keeps the chain and only sets its gain
  (`retune_for_the_entering`); any other goes through `swap_chain`, which hands the old chain's held
  frames on and carries the resampler or convolver across where it can. **The entering row's gain
  steps on its own first frame, not on the leaving row's last one in.** What the chain still holds
  ahead of its gain stage (a resampler's or convolver's latency, up to about 390 ms at Very high:
  *What a resampler holds*, below) is the leaving row's, so the gain is set after it (`Chain::set_gain_after_what_it_holds`: what the
  chain holds, the boundary's own offset, less what stages behind the gain hold), and a carried
  front's new back is built at the leaving row's gain and set the same way (`swap_chain_turning`).
  **What a chain holds is its latency less what a stage has yet to fill and plus what a stage
  holds past it, rounded** (`Chain::frames_it_holds`, `Processor::frames_short_of_its_latency`,
  `Processor::frames_past_its_latency`, each counted at the rate the chain ends on, so a stage
  ahead of the resampler is scaled as its latency is): a true-peak guard built
  behind a carried front swallows its first `delay` frames rather than holding the leaving row's,
  so the boundary and the step land where the front's held frames end, not a guard delay later
  (`a_carried_resampler_steps_the_entering_gain_where_the_leaving_row_ends_though_its_guard_is_new`,
  `a_fresh_guard_behind_a_carried_front_holds_none_of_its_delay_so_the_gain_steps_where_the_front_ends`).
  `Restore` hands on a hop at a time, so it holds every frame taken and not yet handed on
  (`frames_held`, the frames taken less those emitted): none after a reset, then from its latency
  (`size - hop`) up to a hop more within each hop, which the boundary, the published position and
  `HeardAt` take off (`a_chain_restoring_holds_every_frame_taken_and_not_yet_handed_on_and_none_after_a_reset`,
  `what_a_restorer_ahead_of_the_resampler_holds_is_counted_at_the_rate_the_chain_ends_on`).
  `GainStage` keeps up to `STEPS_WAITING_AT_MOST` steps, each on its own frame, so short rows
  behind one another each step where they begin; `gain_amplitude` answers the last step's
  amplitude and `frames_before_the_gain_settles` how far off it lands, which
  `frames_rendered_ahead_of_the_ring` counts, so the announced step and the boundary are one
  frame. A gain asked while a step waits joins that step and leaves the frames before it as they
  were rendered, their trim heard through the ring; a reset (a seek) takes every step at once
  (`the_leaving_tail_a_resampler_still_holds_at_a_gapless_turn_is_heard_at_its_own_gain`,
  `the_leaving_tail_a_carried_resampler_holds_at_a_gapless_turn_is_heard_at_its_own_gain`,
  `a_volume_asked_while_a_boundary_waits_behind_a_resampler_reaches_each_row_at_its_own_gain`,
  `a_volume_asked_while_a_step_waits_joins_the_step_and_leaves_the_frames_before_it`).
  The ring is told the frame
  (`RingProducer::turn_at`: the rendered and heard amplitude together, announced like `render_at`,
  so the consumer steps both on that frame and leaves the frames either side untouched; a
  `hear_at` asked after the announcement outranks the step, through the ring's turn count; the
  heard amplitude after the turn is an atomic of its own beside the one heard now). A volume, mute
  or ReplayGain change asked while the boundary waits is heard on each side at its own row's gain:
  `retune_for` plans the leaving row too (`plan_for` over the `Boundary`'s `Track`) and calls
  `RingProducer::hear_across(leaving, entering)`, which moves the level heard until the boundary
  frame and the one stepped to there without disturbing the announcement
  (`a_volume_asked_while_a_boundary_waits_reaches_the_leaving_tail_and_the_entering_row_at_each_rows_gain`,
  `a_mute_asked_while_a_boundary_waits_silences_the_leaving_tail_and_the_entering_row`). The
  handover is a `Boundary` (`at`, a frame of this output's ring, the ring's `Turned` and the
  leaving `Track`), and until the graph has read past `at` (`reach_the_boundary`, before every
  fill, the loop waking by `until_the_boundary`) the leaving row is what is heard: the queue has not
  advanced, `PlayerState::current`, the digest and the sleep timer read `heard_track`, and
  `position` counts the leaving row's end less what lies between the graph and `at`. **Boundaries
  wait one behind another** (`Engine::boundaries`, oldest first, at most `TURNS_WAITING_AT_MOST`,
  seven): a row shorter than the ring ends while the last boundary still waits and is handed on
  behind it, so a run of short cue cuts or interludes plays without a gap. The row a further
  boundary opens is `Queue::follows_naturally_after(boundaries)`, reckoned without moving the queue
  (`Reckoning`; a wrap under shuffle reckons nothing), and the sleep timer's end is weighed at the
  decoding row (`wraps_next_after`, `ends_with_the_row_after`). Each turn's heard level is a slot of
  its own in the ring (below), so a volume asked meanwhile reaches every waiting row at its own
  gain (`retune_for` plans each leaving `Track`). The front boundary is the heard one;
  `reach_the_boundary` passes every one the graph has read past, each announcing the row the next
  boundary leaves (or the decoding one), and taking the boundary back restores the front one's row
  and drops the rest. A row ending before the stream has opened waits for the row after it rather
  than draining (`waits_while_the_ring_holds`: nothing pulls yet)
  (`a_run_of_rows_each_shorter_than_the_ring_plays_on_without_a_gap_each_announced_as_the_graph_reaches_it`).
  Reached, `pass_the_boundary`
  raises `TrackFinished` and `TrackStarted`, advances the queue as a natural skip (a seek counted
  where the row repeats), resets the heard floor, renegotiations and failures, and pauses where the
  sleep timer ends here, so MPRIS, the played count and the scrobble follow the frame heard. **A
  queue edited so that a waiting boundary would enter another row takes that row away at once**:
  after every command `take_away_what_no_longer_follows` weighs each boundary's entering `Track`
  against `Queue::follows_naturally_after` (`Track::plays`: id, location and span), and at the first
  that differs splices away what was written past its `at` as a failing row does (below), drops the
  boundaries after it, holds `PastTheBoundary::TakenAway` while nothing more is pumped and opens
  the row now following ahead; once the graph reaches the boundary, `pass_the_boundary` starts that
  row afresh (`start`, taking the opened row), so no frame of the row removed, moved away or
  cleared is heard (`removing_the_row_a_boundary_waits_to_enter_leaves_none_of_it_heard`,
  `moving_the_row_a_boundary_waits_to_enter_leaves_none_of_it_heard`,
  `clearing_the_rows_a_boundary_waits_to_enter_leaves_none_of_them_heard`). Where the graph has
  already read past `at`, or a splice is under way, nothing is taken away and the queue landing
  elsewhere starts that row afresh as ever. **Anything that
  rebuilds the row first takes the boundary back** (`take_the_boundary_back`, from `rebind_with`,
  a seek that passed `judge_the_seek`, `Previous`, a lost graph, a failure not the entering row's): the leaving `Track` comes
  back at its heard position, the entering one is dropped and the output is marked
  `rendered_for_another`, so no seek reuses it in place. **A refused seek leaves the boundary alone**: `judge_the_seek` weighs the seek against `seeking_track` (the leaving row while a boundary waits) and answers `SeekOutOfRange` or `NotSeekable`, or a seek to where a stream that cannot seek already is as nothing to do, all before any boundary is taken back; `SeekBy` takes it back only to move on to the next row (`a_seek_past_the_end_refused_while_a_boundary_waits_leaves_the_handover_gapless`). **A failure of the entering row waits for
  the graph to reach its boundary**: `drop_what_lies_past_the_boundary` splices away only what was
  written past the last boundary's `at` (`splice(at, written)`), the failure is held in
  `past_the_boundary` (`PastTheBoundary::Failing`) while nothing more is pumped, and once `reach_the_boundary` has
  passed every boundary on time (`TrackFinished`, `TrackStarted` as the graph hears them) it fails
  as ever (`fail_what_waited_for_the_boundary`), so the leaving row's tail is heard whole rather
  than faded out by `start` retiring the output
  (`a_row_failing_just_after_a_gapless_handover_lets_the_leaving_tail_play_out_whole`). **A row
  failing before its frames have passed the chain's latency** has written nothing past the
  boundary (`at` is `written` plus what the carried chain holds), so the leaving row's last frames
  still wait in the chain: the failure is held, and once the ring has room for
  `max_flush_frames` the pump flushes the chain into it (`hand_on_the_leaving_tail`), then splices
  away what lies past `at` as above; if that splice cannot be asked it fails as a plain refusal
  (`Waiting::NoLonger`)
  (`a_row_failing_before_its_frames_pass_the_chains_latency_lets_the_leaving_tail_play_out_whole`).
  Where that cannot be spliced (another output's boundary, the graph already past it, a splice or
  discard in flight, a chain whose flush would not fit the ring) it passes every boundary first. **Refused, today's drain:** the ring drains, the engine asks the graph to drain
  and waits for `StreamEvent::Drained` (`SinkStream::latency` on the wall clock is the fallback),
  and the next row opens (`start` takes the `Ahead` that landed for it), so bit-perfect wins
  wherever the rate, word or channels move. Refused also: a sleep timer ending at
  the row being decoded or queue, a sleep fade, a rebind owed, a draining or discarding ring, and
  an eighth boundary behind seven the graph has not reached; a splice, reshape or ramp in flight,
  or an opening not landed, waits while the ring holds more than `HANDED_ON_WHILE_THE_RING_HOLDS`
  (40 ms), or while no stream has opened yet. **A splice asked while a boundary waits is owed**
  (`Engine::splice_the_back`), and that is what keeps an equaliser change from dropping a gain step
  still waiting: `Output::splice_the_back` builds the new back at the entering row's gain alone, so
  run over the leaving tail it would render it at the entering gain, but a boundary is passed only
  once the graph has read past it, by then the gain stage has taken the step on that very frame
  (`an_equaliser_asked_while_the_entering_gain_waits_behind_a_resampler_leaves_each_row_at_its_own_gain`,
  `rows_of_one_format_play_on_through_one_stream_with_no_drain_and_not_a_frame_between_them`,
  `dop_rows_play_on_through_one_stream_with_no_drain_no_gap_and_the_marker_unbroken_across_them`,
  `a_row_heard_on_without_a_gap_is_announced_as_the_graph_reaches_it_not_as_it_is_written`,
  `a_row_at_another_rate_still_drains_the_stream_and_opens_one_of_its_own`). A stream takes every
  instruction through one `StreamCommand`, keeping the drain handshake, `set_active` and `close` on
  one ordered channel to the loop thread.
- **A turn of rate or channels partway through a track is a boundary inside the row.** On
  `Block::Reformatted` the engine sets `Track::sounding` (what the chain and plan are built for;
  `Track::clock` stays the opening rate for positions) and weighs the plan `plan_output` would open
  for the new shape against the open one (`keeps_its_stream_for`, as `keeps_its_stream`). The same
  stream, packing and ring depth: the chain is swapped in place (`swap_chain`; a new source never
  carries the front), the old chain's held frames handed on first, so nothing is lost and no gap
  opens (a mono MP3 turning stereo on a stereo stream). The swap waits for the ring to free room for
  those held frames, so where they could never fit it (a convolver's flush is its response and a
  partition, up to ten seconds, against a ring sized from the buffer alone;
  `Output::could_ever_take_what_the_chain_holds`) the turn drains as the stream-moving one below
  does rather than wait for ever
  (`a_stream_turning_from_mono_to_stereo_under_a_response_longer_than_the_ring_drains_and_plays_on`).
  Otherwise bit-perfect wins as it does
  between tracks: the old chain is flushed, the ring drains and the graph is asked to drain
  (`Output::ends_at_a_change`), then `settle` rebinds where the decoder stands, with no seek,
  building the new output `Entering::Whole` (`Track::at_a_change`) and handing it the drained
  stream to reshape, so a reopen is only the fallback (below;
  `a_stream_turning_to_another_rate_has_the_stream_it_drained_reshaped_rather_than_reopened`). Converting the new shape into
  the old stream was not chosen: the new section would lose bit-perfection for the rest of the
  track. A turn before anything was heard rebinds at once. A seek landing in a section of
  another shape turns the same way on its first block
  (`a_stream_turning_to_another_rate_reopens_the_output_at_the_turn_and_plays_on_in_the_same_row`,
  `a_stream_turning_from_mono_to_stereo_on_a_stream_that_carries_both_keeps_it_and_loses_no_frame`,
  `a_seek_back_across_a_turn_reopens_the_output_for_the_format_it_lands_in`).
- **Bluetooth headphones can be kept from cutting the start; off unless asked** (they power the radio
  down when nothing is sent). `BluetoothWake` touches only a sink `SinkInfo::is_bluetooth` names: a
  pause fades the ring out instead of standing the stream down (real silence, marked word for DoP,
  until `awake_for` passes); a stream starting on a slept link opens on silence
  (`RingProducer::lead_in`; slept = `Engine::sounded` against `LINK_NAPS_AFTER`, so a track change
  pays no lead).
- **Nothing the listener does cuts the waveform where it stands; it fades over `FADED_OVER`.**
  Deactivating a stream or dropping the ring's contents would click. `Fader` is shared by the ring's
  two ends: the producer asks for silence or sound, the consumer walks its `level` there a frame at a
  time, then feeds silence without consuming (`is_quiet`). The DoP ring is never scaled (a
  multiplied marker is noise) and goes quiet at once on its marked silence. **Pause** stands the
  stream down once the consumer is quiet (`finish_fading`), or once the graph has stopped pulling
  (`Output::has_gone_quiet`: no pull for `PULLED_WITHIN` since the fade began or the last pull,
  the retiring output's pulls noted each pass like the bound one's), and at the latest
  `QUIET_WITHIN_AT_MOST` after the fade began, for a ring pulled without walking its fade (held for
  a lockstep). A late callback still hears the fade: timed from the fade's start, a pull more than
  40 ms off closed the stream before the fade was pulled, a click where a fade was meant
  (`a_zone_hands_its_song_over_to_another_that_fades_in_where_it_was_heard_while_it_fades_out_and_stops`
  on a Mac runner). **Stop, track change, every rebind** retire the output (`Engine::retiring`): fade
  out, close once quiet; `promote` opens no new stream until then (a player holds one stream of its
  own at a time, so a pinned graph rate or an exclusive sink is never asked to carry two of its
  streams at differing rates; the client itself holds any number, below). **Seek in place** fades old audio out, new in. A stream opened mid-track opens
  `Entering::FadedIn`; at a track's start it opens whole, so a bit-perfect first frame is untouched.
  Only a stream the graph is pulling fades (`Output::is_sounding`).
- **Engine shutdown publishes the last position, then retires any sounding output.** It waits
  for the same fade as Stop, with the same limit for a graph that stops pulling, before closing
  the stream and shutting down the backend. `Player::stop_engine` closes the command channel
  and joins the engine even while another reader still holds the player
  (`shutting_down_a_playing_engine_fades_before_the_stream_closes`).
- **A volume or ReplayGain change is heard at once, on what the ring holds.** The consumer trims each
  frame by level-to-be-heard over level-rendered-at. `RingProducer::hear_at` stores the amplitude to be
  heard; `render_at(amplitude, ahead)` announces the frame from which the chain renders at a new
  amplitude, `ahead` = rendered but not yet in the ring, so the boundary lands on the exact frame.
  The heard level walks to the wanted one over `FADED_OVER`; a frame rendered at the heard level is
  untouched. The gain stage steps; the ring is the only ramp. The DoP ring is never trimmed.
  **A frame is never raised past `RAISED_AT_MOST` (4, 12 dB) times the level it was rendered at:**
  the heard level walked is held under it, since a raise lifts the word's rounding and dither with
  the music (a volume scrolled up from zero raised frames rendered a millionth of full scale into
  full-scale noise). Past it the rest is heard as frames rendered at the new level arrive, the heard
  level walking on from where it was held, so the climb from silence never passes its target
  (`a_level_raised_fast_from_near_silence_climbs_to_its_target_and_never_past_it`,
  `a_volume_scrolled_up_fast_from_zero_is_never_heard_louder_than_where_it_lands`).
- **An equaliser, balance, channel-swap or polarity change is heard within a few pulls, not a ring later: what the ring holds is
  rendered again from the frames that made it and spliced in.** Not on the pull side: the ring
  carries sink words after dither, so the callback would run biquads, guard, dither and the
  narrowing. The chain's *back* (crossfeed, equaliser, gain, balance, guard or `Overs`, dither; `then_the_back` marks
  where `backed` starts, `Chain::back` names it) is fed by its front (remix, restoration, resampler,
  convolver), and every frame entering the back is kept in a `Recall` (`resonate-dsp`, f64 at the
  sink rate, two rings, `ROLLED_IN_BEFORE_A_SPLICE` and a block deep, at most `LARGEST_RING` bytes;
  `process_recalled`/`flush_recalled`, and the transparent path widens what it writes). On
  `SetEqualisation`, `SetBalance`, `SetChannelSwap` or `SetPolarity` (`Retuning::Back`) over the same front (`OutputPlan::fronts_alike`),
  `Output::splice_the_back` takes a point (`RingProducer::splice_point`: the graph's read position
  plus `SPLICED_AHEAD_AT_LEAST` or two of its last pulls, whichever is more), builds a fresh back
  from the wanted plan (`OutputPlan::build_the_back`, sized by the old `Back`), runs it over the
  recall from `ROLLED_IN_BEFORE_A_SPLICE` (100 ms) before the point so its filters settle
  (`rendered_again`, into a buffer of its own), and only then **takes the point again**, no sooner
  than the first (`splice_from_here`; `splice_after_rendering` is the one place the two points are
  taken, the render a closure it calls between them, which is the seam a test holds to pull the
  graph meanwhile), since building a long room response and rendering a deep
  recall can take longer than the lead and the graph would pass a point taken before them on the
  old curve (`a_point_taken_again_once_the_back_has_rendered_lies_ahead_of_what_the_graph_pulled_meanwhile`).
  It blends the first `SPLICE_BLENDED_OVER` (20 ms) linearly from the words already written (the
  producer mirrors what it pushed, `widen_what_was_written`), writes them and the rest of
  `WRITTEN_BEFORE_A_SPLICE_IS_PUBLISHED` (50 ms) behind everything the ring holds
  (`write_spliced`, `write_blended`), publishes `splice(at, to)`, then writes the rest, so writing
  a second of frames never eats the lead and the graph, reaching the point, always finds what
  follows it (`a_splice_published_before_its_frames_are_written_plays_them_from_its_point`): the consumer plays to `at`, passes over
  the stale frames to `to` and plays on from the new ones. **The consumer passes over `to - at`
  frames from wherever it reads, never only what is left before `to`:** what is laid from `to` is
  the same music rendered again from `at`, so a consumer that reaches the splice late has already
  heard the first of it, and the frame it pulls next is the one a ring with no splice would have
  given it, whether it read before, at, inside or past the stale run (`heard_as` of what it reads
  stays the count of frames pulled;
  `a_splice_seen_wherever_the_graph_has_got_to_leaves_it_on_the_frame_it_would_have_played`).
  Where the ring holds fewer it passes over all it holds and no more, which is what a cut
  (`drop_what_lies_past`, below) needs: nothing is laid behind a cut, `past_the_boundary` holds the
  pump and the row that follows opens on a ring of its own, so no frame of new music is passed over
  (`a_cut_the_graph_reached_late_passes_over_only_what_it_cut_so_what_follows_starts_whole`). The front is rejoined to the new back
  (`Chain::rejoined`): no resampler or convolver is rebuilt and the decoder never seeks. **The ring
  keeps room for it:** rtrb is `1 + RINGS_OF_ROOM_A_SPLICE_MAY_TAKE` rings deep, `free_frames`
  still fills to one; `held_frames` (to be heard, stale excluded) is what positions, priming and the
  run loop read, the tap reads `written_ahead_of_the_graph`, and the recall counts heard frames
  (`heard_as` takes off what splices passed over). **One splice at a time:** a change asked while
  one waits for the graph is owed (`Output::splice_owed`, the loop ticking at `SHORTEST_TICK`) and
  made from the config once the graph has passed it. Where none can be made (DoP, a draining tail,
  a ring holding less than the blend past the point, a discard in flight) the chain is retuned or
  reshaped as below and heard a ring later. Overs in the re-rendered stretch are counted again
  (`an_equaliser_change_is_heard_within_a_few_pulls_rather_than_a_buffer_later_and_keeps_the_music_in_time`,
  `equaliser_changes_asked_for_faster_than_the_graph_reaches_them_end_on_the_last`,
  `a_splice_the_graph_reached_late_keeps_time_rather_than_playing_frames_again`).
- **A listening test of restoration, the resampler or dither runs two chains side by side and
  switches between them by the same splice** (`eq.md`'s *The listening test*): the other arm is fed
  every block the heard chain takes, keeps what it renders in a `Recall` counted on the ring's heard
  frames, and a switch lays its frames from the splice point, blended, and swaps the chains; no
  stage is rebuilt, the decoder never seeks, and the callback is untouched.
- **A mute is the ring's, not the chain's.** `Command::SetVolume(Volume::MUTE)` over a volume above
  it sets `Engine::muted` and leaves `EngineConfig::volume`, so the chain keeps rendering at the
  volume that comes back. The PCM ring ramps to zeros; the DoP ring feeds marked silence; the stream
  keeps its plan. Unmuting is heard at once, bit-exact. `PlayerState::volume` and the device's turn
  read `Engine::heard_volume`; a device's own reading clears the mute.
- **A seek does not reopen the stream.** rtrb cannot drop what the consumer has not read, so the ring
  carries a discard epoch: the engine bumps it and stops writing, the graph thread drains every slot
  on its next callback and acknowledges, the engine refills; no acknowledgement within
  `DISCARD_TIMEOUT` = stalled, stream rebuilt. A seek while paused reopens instead (a graph not
  calling `process` can never acknowledge); a pause landing after an in-place seek is the same case
  caught late (`Unanswered::NothingPulling`, not a stall). A sink switch still reopens; a
  renegotiation reshapes where the backend can (below). **A stream holding seconds past the ring
  is rebound instead, and paused unfaded:** where `SinkStream::downstream` is `Downstream::Seconds`
  (a network renderer, `upnp.md`) a discard would reach the ear only after what the device holds,
  so `reuses_stream` refuses and the seek rebinds on a fresh stream; a pause stands such a stream
  down at once with no fade in the ring, so the device's own pause cuts and its buffer resumes
  as it was (`Output::holds_seconds_downstream`). **A change of what is rendered
  restarts such a stream too:** an equaliser, ReplayGain or levelling command, or a listening-test
  arm switch, still splices or retunes the ring as above, then owes a rebind at the heard position
  that waits 300 ms for a further change (`downstream_restart_due`, `retune_heard_past_the_buffer`,
  `restart_what_a_renderer_holds`), since the splice reaches the ear only after the seconds the
  device holds; a volume change is the device's and owes none (`upnp.md`).
- **An A-B loop is the zone's, held on the playing row in media frames, and wraps inside the fill
  without touching the ring or the chain.** `Command::Loop(LoopEdit)` (`Within::TheZone`) sets A
  (`StartAt`), B (`EndAt`, from the song's head where no A is held), nudges either end by
  `LOOP_NUDGED_BY` (20 ms) or clears it; `Loop::edited` is the whole arithmetic, held to the song's
  length and never shorter than `SHORTEST_LOOP` (100 ms; `Error::LoopTooShort`, `Cause::LoopTooShort`),
  a start set past B dropping B, a nudge with nothing to nudge refused (`Error::NoLoop`,
  `Cause::NoLoop`), a closed loop on a row that cannot seek refused as `NotSeekable`. A and B are frames
  of the source's clock, so the loop holds at any speed: the time-stretch and the tape's resampler
  see one unbroken stream. **The seam is the gapless handover's arithmetic applied to one row**:
  the fill writes no frame past B (`frames_before_the_seam`, the ring's `write_from_at_most`), and once
  the read point reaches B (`passes_the_seam`) `wrap_the_loop` seeks the same decoder back to A
  (sample-accurate, the codec's `discard_to`), keeps the ring, chain, plan and stream, and notes a
  `Seam` at the ring frame the next sample lands on and the media frame it left at; the published
  position counts back from that frame while it is unheard, as from a `Boundary`, and
  `reach_the_seams` steps `PlayerState::seeks` once it is heard, so a pass is a seek to `Listening`
  (no new play, no visit ended), and `heard_at_least` is let go. Every splice that lays frames
  again moves the seams after its point by the stale run, an equaliser's and a listening test's
  switch alike, a seam inside what is laid again landing on its new copy
  (`follow_the_seams_past_a_splice`,
  `switching_a_listening_tests_arms_before_a_loops_seam_notes_the_turn_no_sooner_than_it_is_heard`);
  an in-place seek drops them. **The seam is crossfaded over
  `LOOP_SEAM_BLENDED_OVER` (5 ms) because the jump is a step in the waveform**: B's next samples
  (`tail_past_the_seam`, decoded before the seek) fade linearly into A's first (`blend_the_seam`), so
  no click; every frame outside those 5 ms is bit for bit the file's, and the passage loses or
  doubles none (`a_loop_plays_its_passage_again_and_again_with_not_a_frame_lost_or_doubled_at_the_seam`,
  `a_loop_holds_its_passage_at_half_the_speed_with_not_a_frame_lost_or_doubled_at_the_seam`). DoP is
  never blended (a mixed marker byte is noise): the marker parity is carried over the seam
  (`marker_due`, `mark_next_with`) and the cut lands on a DSD byte. **A loop ends with its row**: it is
  held on the row's `Track`, so the next row opens with none; a seek at or past B that is taken
  clears it, and a refused one leaves it (`leave_a_loop_sought_past`,
  `a_seek_past_the_end_is_refused_without_ending_the_loop_it_was_past`); a B at the song's end
  wraps on the decoder's end; a closed loop opens no row ahead (`open_ahead`), and a B set behind
  the read point jumps at once (to
  where the listener is if that is before B, else to A); `TrackState::looped` publishes it
  (`a_loop_is_nudged_cleared_and_left_behind_when_the_song_changes`).
- **A rebind on the same device reshapes the stream it holds instead of reopening it, where the
  backend can.** `rebind` retires the output `Retire::HandingOnItsStream`: the old ring fades out
  as ever, but once quiet its stream (active, not deaf; drained or asked to drain included, which
  the backend revives or refuses) is moved into
  `Engine::kept` rather than closed. The new output is built at the heard position as any rebind
  builds it (decoder seeked, chain and resampler made afresh, ring at the new depth, `FadedIn`),
  and `promote` hands the kept stream to the `resonate-stream-open` worker with the new ring's
  consumer (`Asked::kept`); `Asked::answered_by` asks `SinkStream::reshape` and, where it answers
  `Reshaped::Refused` (the source handed back), closes it and opens as before, so the reopen is the
  fallback and `land_the_stream` learns which (`Came`). A kept stream nothing takes (no output,
  another device, an output that has its stream) is closed by `let_go_of_a_stream_nothing_will_take`;
  stop, a track change and every other retire close it. The gap is the fade and the new ring's
  priming, not a stream's connect and negotiation. A reshaped stream keeps its published words and
  stream volume where the format stands; where it moved, a `FormatChanged` is owed within
  `RESHAPED_FORMAT_SETTLED_WITHIN` (1 s), else the row is rebound `rebind_on_a_new_stream`, as a
  stalled discard is. **What the kept stream told nobody is told once it is reshaped:** the worker
  reads every event a kept stream raised (`heard_while_kept`; a failure or refusal closes it and
  reopens), and the landing (`Came::Reshaped`) hands the rest to the output, which reads them before
  its own in the next `poll_stream`: a `VolumeChanged` always, a `FormatChanged` only where the
  reshape asked for the spec the stream already had, since there the callback still writes silence
  against a settlement nothing will repeat and the engine must follow it (`downgrade`); where the
  spec moved, the graph settles again and an old one would turn the stream back
  (`a_format_the_graph_settled_while_its_stream_was_kept_is_followed_once_the_stream_is_reshaped_alike`).
  The backend contract: `SinkStream::reshaped_by` gives a stream its
  `Reshaper`; a stream given none refuses `Unreshapable::Unsupported`, as the test fake's default does;
  the phones' streams are given one, below, and a WASAPI stream one that takes a new source on the
  same client (`windows.md`) (`a_buffer_moved_mid_track_reshapes_the_stream_and_plays_on_from_where_it_was_heard`,
  `a_graph_answering_another_format_has_the_stream_it_holds_reshaped_rather_than_reopened`,
  `a_reshaped_stream_whose_format_the_graph_never_settles_is_reopened`,
  `a_device_chosen_mid_track_opens_a_stream_on_it_rather_than_reshaping_the_one_held`).
- **PipeWire reshapes a live stream by handing its callback a new feed and offering new formats.**
  The listener's user data is a `process::Fed`: the `Feed` (a `Cycle` for the spec and the source)
  plus two one-way `rtrb` queues. The loop (`ActiveStream::reshape`) pushes the new `Feed`; the
  callback swaps it in at the head of a cycle and pushes the old one back, so the old ring is freed
  on the loop (each reshape and heartbeat, `Handing::let_go_of_the_spent`), never on the RT thread; WASAPI's and Core Audio's serving loops call it each pass as well, not only inside the reshape, so a replaced ring is freed at once rather than at the next reshape;
  it takes nothing while the spent queue is full. Where the spec moves, the loop counts a new
  `Asking` (`Asked::asking_for`), stores what the graph took against it (`Taken::Otherwise` until
  the graph settles, so silence), points the `param_changed` closure's asked spec
  (`Rc<Cell<Asked>>`) at it, and calls `update_params` with the new `EnumFormat`s; the settled
  `Format` then hands the ring over as ever. Each `Cycle` is built for one `Asking`, and a cycle
  still in place reads a `Taken::AsAsked` under another as `Otherwise` (`Took::heard_by`), so
  whichever lands first, the graph's verdict or the data thread's swap, an old ring never reaches a
  format asked since: a reshape back to the spec the graph still holds stores `AsAsked` before the
  callback takes its feed, and a callback in flight may load a `param_changed` verdict before its
  next swap
  (`a_feed_still_in_place_after_a_reshape_never_writes_its_ring_into_the_format_asked_since`). **A drained
  stream is revived, not reopened:** the loop marks `ActiveStream::drain_asked` on `Drain` and the
  `drained` callback sets `drained`; a reshape after it calls `set_active(true)`, which clears the
  stream's drain state in every libpipewire from 0.3.50 (on an active node nothing else moves). One
  asked to drain and not yet drained refuses `Unreshapable::StillDraining`, since before 1.x that
  call stops only a finished drain. **`NO_CONVERT` is not weighed:** libpipewire's `stream.c` has
  never read the flag from 0.3.50 on (the adapter wraps every audio stream), so a plan turning
  between converted and not reshapes. Refused, with the source handed back: another target,
  `realtime` or latency (both connect-time), a pinned rate that moves or a pin switched (`node.rate`
  is a node property only `pw_stream_update_properties` moves, unwrapped by pipewire-rs;
  `BLOCKED.md`), a feed not yet taken, formats the graph would not take
  (`a_live_stream_takes_a_new_source_and_a_new_rate_without_reopening`,
  `a_live_stream_takes_a_turn_between_converted_and_not_and_a_new_source_once_drained`).
- **The phones reshape by handing their callback a new source** (`mobile.md`'s *Output*;
  `output/handover.rs`, realtime). Neither OS lets the engine's ring be moved into an open stream, so
  `Fed` takes the new source through a preallocated queue and gives the old one back, as PipeWire's
  `Fed` does. **RemoteIO** runs one shape (the route's rate, stereo, `F32`), so a reshape is the new
  source, a drain called off (`Drain::new()`: a request standing from before would stop the unit under
  the new source while it primes) and, where the route has taken another rate since the unit opened,
  `Hardware::reformat` (stop, uninitialize, set the format, initialize: the same unit, the same render
  callback), told as `FormatChanged` so the engine's owed format clears; a request in any other shape
  refuses `AnotherFormat`, a refused reformat `FormatUnwritten`. **Oboe** keeps its stream while the
  request is the shape it opened in, on the device it opened on and by the `Way` an open would choose
  now (`Opened::refuses`: `AnotherFormat`, `AnotherTarget`, `AnotherPath`); a chosen device, a route
  that began offering the song a bit-perfect or exclusive way, or any other rate, word or channel
  count reopens, since an Oboe stream's shape is fixed at open and its callback is typed by it
  (`BLOCKED.md`). Both refuse `StillHandingOver` while the last source is untaken, `NoStream`
  where the output thread has ended, and a drained stream is restarted by the `set_active(true)` the
  engine sends after any reshape.
- **Leaving/returning to unity gain and switching the equaliser reshape the chain in place**
  where no splice can be made (above).
  `retune` builds the wanted plan against the open stream. `OutputPlan::same_shape_as`: retune the
  chain. Else `OutputPlan::becomes_on_the_same_stream` (same `stream`, `packing`, `remix`,
  `resample`, convolution by `Arc<Impulse>` pointer, and under a resampler or convolver the same
  `restoration` and sing-along): `build_chain` on the engine thread, swapped in under ring, stream and consumer, so
  nothing reaches the realtime thread. The new chain renders at its own gain from its first frame
  and announces it; dropping the equaliser first eases it out (`finish_reshaping`; `eq.md`).
  **Resampler and convolver are carried across, not rebuilt** (a fresh resampler steps a steady
  level; flushing a convolver put its whole decay, up to `LONGEST_IMPULSE`, ahead of the music):
  where `OutputPlan::carries_the_front_into` holds, `Chain::take_the_front` lifts the stages up to
  the last one `Processor::is_carried_across_a_reshape` names, the rest is flushed into the ring,
  `build_chain_after` builds the stages behind. A restoration switched under a resampler or
  convolver still rebinds; a volume or ReplayGain change never does.
- **A setting asking for the stream already open does not reopen it** (`Engine::keeps_its_stream`:
  what `plan_output` would open now against the open plan's stream, packing and `ring_capacity`;
  `SetBitPerfect`, `SetDop`, `SetBuffer`). **A setting the open plan does not read leaves it
  alone** (`Engine::keeps_its_plan`): quality, filter phase, dither, restoration, noise shaping and
  convolution are weighed by `OutputPlan::renders_alike` (shaping only under a dither), and where
  the chain reads the setting itself when it is built (`ReadBy::reaches_into`: quality and phase under a
  resampler, the dither's kind under a dither) the plan alone cannot say, so it reopens. Choosing
  the device the stream is already on (`stays_on_the_bound_device`, by `chosen_sink`, named or
  followed default alike) reopens nothing. Graph rate is not weighed (`node.rate` pins the graph and
  is set as the stream opens: switching it still reopens, as PipeWire refuses the reshape). A
  setting that does move the stream or the ring's depth rebinds, and the rebind reshapes (above).
- **A backend whose offered formats moved asks the engine to follow them** (`Command::FollowTheFormats`,
  the phones' alone: Android's route offers or the song-rate setting, iOS's session rate). It marks
  the sink list stale and owes a weighing (`formats_owed`); the first survey answered *after* it
  (one already in flight when it came does not count, `stale_sinks` still standing) settles it in
  `follow_the_formats_it_was_told_of`, which reopens as `SetBitPerfect` does where the plan the new
  list asks for leaves the open stream (`reopen_where_the_stream_moves`) and does nothing with no
  output. A desktop `SinkChange::Reformatted` alone still only resurveys, so another client moving
  the graph never rebinds this stream
  (`formats_a_device_newly_offers_are_followed_where_the_plan_moves_and_left_alone_where_not`).
- **A renegotiation converges because the next plan asks for exactly what the graph answered.**
  `StreamEvent::FormatChanged` carries the settled spec; `downgrade` hands it to `plan_for` as
  target, written into `OutputPlan::stream` whole (writing the source's channels back made the two
  trade turns forever). `MAX_RENEGOTIATIONS` (3) is the belt: a fourth different spec fails the
  track with `Error::Renegotiation`; reset when a track lands
  (`a_graph_answering_another_format_has_the_stream_rebuilt_around_it`,
  `a_graph_that_will_not_settle_on_a_format_fails_the_row_once_the_rebuilds_are_spent`).
- **The run loop waits on every channel that can change its mind; the ring sets the timeout.**
  Wakers: command, sink announcement, survey answer, opening landing, worker's decoded block,
  stream-open answer, stream events. Timeout: half what the ring holds, floored at `SHORTEST_TICK`,
  capped at `PUBLISH_TICK` while the process is `Watched::Closely` (the default, a window's 60 fps)
  and at `LOOSE_TICK` (200 ms) while `Watched::Loosely`, which a phone sets as it leaves the
  foreground (`watch_closely`, `mobile.md`), since nobody reads the published position more often
  then than its poll; a 500 ms ring then wakes the thread about five times a second rather than
  sixty, and each wake fills it whole (`fill_owed`), while a boundary, fade, splice, sleep or
  deferred answer still shortens the wait as before
  (`a_player_watched_loosely_naps_up_to_the_loose_tick_on_a_deep_ring`,
  `a_player_watched_loosely_keeps_a_deep_ring_fed_at_real_time_without_running_dry`). The flag is
  one process-wide atomic, as the spoken language is; the desktop window sets it as it is hidden
  and shown (`watched_as_seen`, from `observe_window_visibility`), so a minimised window's engines nap
  as a phone's do and its player models poll at `UNSEEN_POLL_INTERVAL` (`ui.md`). **A front end gone
  away deepens the ring**: `EngineConfig::unwatched_buffer` (zero by default, so the desktop has one
  depth; the phones ask `UNWATCHED_BUFFER`, 2.5 s) sizes the ring, the tap and the recall past
  `buffer`, at most `LARGEST_DEEPENED_RING` (2 MiB), and each pump sets how far it is filled
  (`Output::fill_as_seen`, `RingProducer::fill_to`): to `Output::capacity`, the buffer's own depth,
  while `Sight::InSight`, to `Output::deepest` while `Sight::Away`. `Sight` is apart from `Watched`
  because an iPhone is watched loosely in the foreground too, where a change heard only past the ring
  (a speed, a gain) would land seconds late. Away, the engine naps up to `DEEP_TICK` (1 s) and
  decodes a second at a time, unless something awaits a turn (`awaits_a_turn`: a fade, a splice, a
  lost graph, a party's step), and a discard still in flight is looked at each `PUBLISH_TICK`, so a skip is
  heard as soon as out of a shallow ring
  (`a_deepened_ring_stays_fed_as_watching_stops_and_starts_and_is_filled_a_second_apart`,
  `a_skip_out_of_a_deepened_ring_is_heard_as_soon_as_out_of_a_shallow_one`). **The
  reader primes at half the buffer's own depth, never half the ring's** (`RingConsumer::primes_as_a_ring_of`):
  in sight the ring is filled no further than that depth, so a reader waiting for half of the deepest would
  stay silent for good after any discard or underrun
  (`a_ring_filled_short_of_its_capacity_sounds_again_after_a_discard`,
  `a_seek_in_sight_is_heard_though_the_ring_could_be_deepened`). The published position is
  then up to a second old, so a front end reads `Player::state_run_on`, which runs a playing row's
  place on by the heard clock, never past its end nor more than `RUNS_ON_AT_MOST`
  (`a_playing_songs_place_runs_on_from_when_it_was_heard_and_never_past_its_end`). `IDLE_TICK` with no
  stream or nothing wanting more; a transport at rest parks `AT_REST_TICK`. A disconnected receiver reports ready forever: `changes` dropped and
  `Output::deaf` set the first time one does, and a survey worker that ended is no longer
  awaited (`Surveying::awaited`, which `Heard::is_what` compares, so the set is rebuilt without
  it: `a_survey_worker_that_ends_is_taken_out_of_the_set_the_engine_parks_on`). `run` is two loops because a `Select` borrows its
  receivers and the stream's receiver lives in the `Output` every `&mut self` method replaces
  (`Heard` breaks the inner loop exactly when the set changed; `unsafe_code = "forbid"` ruled out a
  self-referential field).
- **Sinks are enumerated mid-stream on their own thread** (`Surveying`, a `resonate-sinks` thread
  holding the backend's `Surveyor`), so the engine never waits on the graph. One survey in flight; a
  change announced meanwhile leaves the flag set and the landing answer asks again. A worker that ends
  (a panicking surveyor) clears the asked flag and stops being a worker (`Surveying::is_running`), so a
  row waiting on a survey is bound in line instead of staying `Loading`. No thread:
  enumerate in line only while no stream is open, under `SINK_TIMEOUT`. **`Player::new` answers
  before the first survey:** the engine thread publishes the settings and the state its config opens
  it in (`PlayerState::opened_under`: the volume, speed and sing-along chosen), answers, then surveys
  in line before it takes a command, so a reader before the first pass, which may park
  `AT_REST_TICK`, never reads full volume or normal speed for a player opened otherwise
  (`a_new_player_answers_with_the_state_it_was_opened_under_before_its_first_pass`). A window so opens without waiting on the graph, while the first
  `Load` still binds from a surveyed list (commands wait in the channel). A reader taking the list
  once waits on `Published::first_survey` through `Player::sinks_once_surveyed` (the binary's
  `confirm_sink`; the window runs it on a thread of its own, `confirm_sink_once_the_window_is_open`, so it opens without the wait); the window polls the list and needs no wait.
- **A bind reads the published sink list; only an announcement refreshes it.** `select_sink` runs on
  every track change, non-in-place seek, settings change and renegotiation; enumerating there would
  put a `SINK_TIMEOUT` before each against a daemon that stopped answering. A list with no announced
  change since the survey last answered is current, empty included (an empty one is `NoSink` at
  once). A stale list still holding devices is bound from as published; the survey's answer moves the
  stream via `follow_the_sink_it_would_choose`. A list known wrong (stale or survey out, and empty or
  with a row waiting for a device or the graph) is not bound from: `wait_for_the_survey` keeps the row
  at its frame in `unbound`, publishes `Loading`, and the command answers `Ok`; the answer binds via
  `bind_the_row_waiting_for_a_device` or `bind_the_row_the_graph_let_go`, each of which reads an `Ok`
  that left no output as the row waiting again, never as bound. **A setting kept while the row waits
  for a device answers `Ok` whatever the survey's timing**: `rebind_where_it_stands` (every
  setting's rebind runs through it) reads a `NoSink` from a row with no output that waits for a
  device or the graph as the row still waiting, never as the setting's failure; the setting is
  applied where the next device binds the row
  (`a_setting_changed_while_the_row_waits_for_a_device_keeps_where_it_was_heard`, both orders of
  the survey and the command).
- **Every stream opens off the engine thread.** `Backend::opener` hands out an `Opener` (PipeWire:
  the cloneable `Survey`, whose `open` waits up to `STREAM_OPENED_WITHIN`); `Streaming` is a
  `resonate-stream-open` worker taking one `Asked` at a time while the transport stays `Loading`.
  Each `Output` is numbered (`Output::made`): a stream landing for an output since retired or rebound
  is closed (`close_unwanted`); so is one that lands after `Streaming::stop`, which closes every
  answer until the worker has ended and then joins it. **One open in flight, none asked while one is** (a stray's `Close`
  must reach the loop before the next `Open`). `wait_for_the_graph` does not let go while an open is
  in flight or a row is opening, so an open refused `Disconnected` is read as the graph's, and a
  rebind leaves `graph_lost` standing until its stream lands (`waits_on_a_stream`: an output still
  priming asks its open later, so letting go there billed the open's refusal to the row). **An open the
  daemon never answers is the graph's, not the row's:** `Survey::open` past `STREAM_OPENED_WITHIN`
  answers `OpenUnanswered` (`Disconnected` once the client knows the daemon gone), which
  `parked_for_a_device` reads as the graph lost; read as `LoopStopped` it failed every queued row
  five seconds apiece. The ask and the loop settle one `Awaiting` by compare-and-swap, so a stream
  built after its asker gave up is closed on the loop rather than left playing as an orphan.
  **An ask carries its deadline, taken before it is sent** (`Awaiting::within`): the loop gives up
  on an ask whose deadline has passed before it builds anything for it, and keeps a stream only before
  that deadline (`given_up_for_want_of_time`). The asker waits until that same instant and reads a reply
  the loop dropped after giving up as `OpenUnanswered`, never `LoopStopped`. Where the asker alone
  noticed the deadline, a zero wait under load lost the race: crossbeam's `recv_timeout` yields before
  it times out, and on a busy core the woken loop thread built and kept the capture first, all
  twenty times (`an_ask_whose_time_has_run_out_is_given_up_before_anything_is_built_for_it`). A
  capture is asked the same way (`PipeWire::capture_within`, `capture` waiting
  `STREAM_OPENED_WITHIN`): one given up on is never built, or dropped once built
  (`a_capture_answered_after_its_asker_gave_up_is_dropped_and_never_stands_in_the_graph`). A start
  whose loop has not said it is ready within its wait (`PipeWire::start_within`, `start` waiting
  `LOOP_STARTED_WITHIN`) sends that loop `Shutdown` and a loop whose readiness nobody hears never
  runs, so its thread and connection end rather than living on
  (`a_start_given_up_on_leaves_no_thread_and_no_client_behind`).
- **The engine decides which device the stream is on and follows the default itself.** Playback
  streams carry `node.dont-move`, so WirePlumber never relinks them (its `follow-default-target`
  moved the stream while `OutputStatus::sink` named the old device). Every sink-list refresh ends in
  `follow_the_sink_it_would_choose`: where `chosen_sink` (named device, else default, else first)
  answers a device other than the output's, the row is bound again at its position. A desktop's
  per-application device picker cannot move the stream; the settings pane chooses.
- **A command never leaves the transport playing nothing.** Rebind or start retires the old output
  before binding, so a failure for the row's own reason (`Convert`, `Decode`) would leave no stream
  while the transport plays: `carried_on_past_a_stranded_row` sends such an error through `fail`
  (reported, skipping on, engine `is_stranded`) and the command answers `Ok`. A device's error
  (`NoSink` to a `Load`) is answered as before. **A rebind that retired a playing output and
  binds none hands its error to `fail` itself** (`carry_on_past_a_lost_output`, from
  `rebind_with`) and answers `Ok`, so a settings change or a tick's rebind
  (`restart_what_a_renderer_holds`) finding the list emptied waits for a device with
  `Event::Waiting`, and any other error fails the row; neither leaves `Playing` over no output
  (`a_setting_that_rebinds_onto_no_device_waits_for_one_rather_than_playing_nothing`,
  `a_renderer_restarted_onto_no_device_waits_for_one_rather_than_playing_nothing`).
- **A graph letting go of the ring is waited for once; the second time fails the track.**
  `RingProducer::is_abandoned` = consumer dropped (daemon restart). `watch_graph` closes the output,
  keeps the row with the heard position in `unbound`, publishes `Loading`; the sink survey runs and
  the landing answer binds the row again at that frame. Waits `GRAPH_BACK_WITHIN` (10 s) before
  failing the row, once: a wait run out is spent (`give_up_on_the_graph` stamps
  `graph_last_lost`), so `parked_for_a_device` reads the failure as the graph lost again and
  fails the row rather than opening another wait, and rows after it failing on the same absent
  graph fail at once until the queue ends
  (`a_graph_that_stays_away_past_its_wait_fails_the_row_once_rather_than_waiting_again`,
  `a_graph_back_within_its_wait_plays_the_row_on_with_nothing_failed`); pause or stop ends the
  wait, another row does not: a bind failing with `Disconnected`, `LoopStopped` or a `Daemon`
  error while `graph_lost` stands is the graph's, not the row's (`parked_for_a_device`). The graph letting go again within that window raises
  `Error::LoopStopped` (`graph_last_lost`). A failing `backend.open` takes the whole `Output` with it
  (the consumer went into the call).
- **A device going is waited out, not billed to the row.** `Engine::fail` first hands its error to
  `parked_for_a_device`: `NoSink`, `SinkGone`, `StreamFailed` and `StreamRefused` (a backend's `StreamEvent::Refused`: the operation and the system's status, as RemoteIO's refused start) with a track open close the output,
  keep the row in `unbound` at the heard position, publish `Loading` (`Paused` where paused), mark
  the sink list stale, raise `Event::Waiting` not `Event::Failed`. Every sink-list answer then ends in
  `bind_the_row_waiting_for_a_device`, binding where the row was heard (on the fallback where the
  desktop has one, else the next device to appear). A stream failing again within `GRAPH_BACK_WITHIN`
  of the last loss is the row's after all (`device_last_lost`). With no output, `Engine::position`
  answers `unbound` where set, not the decoder's place, so `land_the_stream` reads the heard
  position into `unbound` before it drops an output whose stream would not open. `Engine::started`
  raises `Event::TrackStarted` and resets `renegotiations` whether or not the first bind found a
  device: a row parked for one is announced once, when it first plays nowhere else.
- **A fill is a slice, not a loop to a full ring:** `Engine::fill` decodes and writes for at most
  `FILLED_IN_ONE_GO` (20 ms), answering `Filled::ForNow` where it stopped with room left, so Pause or
  Stop is not held behind a deep ring's priming.
- **The PCM ring carries `u8`, not `f32`** (`f32` would convert every stream, breaking bit-accuracy
  for 32-bit sources). `ring_capacity` clamps the buffer setting between `MIN_RING_FRAMES` (or
  `BLOCKS_A_RING_HOLDS` of the widest block one pass writes, where more: the converting `fill` writes
  only while the ring has room for a block and `primed` waits for half the ring) and `LARGEST_RING`
  bytes, so a mistyped `buffer-ms` sizes a ring, not aborts. The widest block is known from the
  plan before any chain is built (`OutputPlan::frames_a_block_becomes`, folding
  `Restore::frames_out_at_most` and `Resampler::frames_out_at_most`, the bounds the stages
  themselves answer, held to the built chain by
  `the_block_a_plan_is_weighed_by_is_the_block_its_chain_hands_on`). **A chain whose block
  outgrows its ring fails the row loudly** (`Error::BlockOutgrowsTheRing` from `fill`) rather than
  waiting for room the ring can never free. **Ring depth is the engine's, never the
  graph's:** every stream asks `LatencyRequest::Auto`, since a 100 ms-to-1 s ring written into a
  quantum would drag the whole graph to PipeWire's largest quantum.
- **A track change does not start the transport; a command does.** `Engine::start` opens the row the
  queue is on at whatever the transport was doing: `Next`, `Previous` and removing the playing row
  leave a pause in place. `Load { autoplay }`, `Play`, `Command::JumpTo` and an `Insert` asked to be
  heard set `playing`; a track failing mid-play still advances into playback. **Nothing to hear sets
  nothing:** `Load` with no rows leaves `playing` clear; `Play` over a queue with no current row
  answers `QueueEmpty`. **A toggle weighs what is heard, not what was wanted:** a load or `Next`
  answered `NoSink` leaves `playing` set over a track with no stream and nothing waiting for a
  device (`Engine::is_stranded`), so `TogglePlayPause` plays there, binding the row; a row waiting
  for a device is not stranded, the toggle pauses it.
- **A track change nothing will be heard through binds nothing.** Landing paused, `Engine::started`
  records the frame in `Engine::unbound` and stops: a skip run costs one open a row, not a sink
  selection, ring, DSP chain and `Backend::open`. Paused, every `rebind` records the frame instead;
  `Engine::play` spends it only where the bind made an output. `unbound` also holds the row of a lost
  graph, missing device or unanswered sink survey. `PlayerState::output` stays `None` until bound.

## The queue

- **Positions index the play order, not the load order:** `PlayerState::queue_position`,
  `Command::JumpTo`, `Command::Insert`, `Command::Remove`'s `Span` = rows a queue pane draws (right
  under shuffle). `Queue::position` = the heard row's load-order place (`None` while a queued row
  is heard), published as `PlayerState::loaded_position`; `QueueRows::loaded_at` gives every drawn
  row's place on the same count, so the two agree (the UI's `playing_entry` matches them).
- **`Command::Clear` removes every row but the playing one in one step** (every row where nothing
  is current): a clear made by position in two removals could land after the song had ended and
  take the row that had just begun, since advancing playback does not move the queue's revision.
  The phones' Clear is this command.
- **`Command::RemoveAll(Vec<Span>)` removes several runs in one step under one revision check**, the
  only way a gesture over rows that are not adjacent lands whole (a second `Remove` under the same
  revision would be refused `QueueChanged`); `Queue::remove_all` answers the first run outside the
  queue and removes nothing.
- **An edit by position names its queue.** `Player::send_if_the_queue_is_still` /
  `request_if_the_queue_is_still` carry the `Queued::revision` the gesture saw; `dispatch` answers
  `Error::QueueChanged` (`Cause::QueueMoved`) if it moved, so another client's edit between draw and
  click moves or removes nothing. `PlayerModel::send_by_position` sends the queue's `Remove`, `RemoveAll`,
  `Move`, `JumpTo`; another device's `Move`, `Remove` and `Jump` carry the revision its mirror showed
  (`sync.md`, *An edit by row names the queue it was aimed at*), unguarded only from an older build;
  `Insert`, the bus and MCP (rows named by id) are unguarded.
- **Ids.** A file no scan has seen takes its `TrackId` from `unclaimed_id` (down from `u64::MAX`).
  **A catalog file is queued under the catalog's id wherever a catalog exists** (`Host::held_as`;
  `AddTrack`, `OpenUri`, `mpris::claimed_by` and a resumed row ask before minting). **A row's id names
  that row alone:** an already-claimed id is replaced with a minted one in all `Queue::load`,
  `Queue::restore` and `Queue::insert` input (`one_id_each`, `Replaced::id_for`); the queue mints,
  not callers (a duplicate id made `Tracks` publish one object path twice). **A replaced queue lends
  none of its ids to the queue replacing it**: callers mint a fresh queue from `u64::MAX` down
  (`Unclaimed::beside(&[])`), so a load or restore weighs what arrives against the rows it replaces
  (`Replaced`): an incoming id is kept where the replaced row holding it is the same row (location
  and span, so a catalog id or a queue loaded again as it stood keeps its ids), else minted afresh,
  and every mint walks past the replaced rows' ids; the ids nothing took are released once it lands.
  A follower keyed on the playing row's `TrackId` (the lyrics pane and card, a `StreamDigest`
  matched to its row, MPRIS's object paths) therefore sees a new id whenever another song comes in,
  even one as long as the last
  (`a_queue_loaded_over_another_gives_none_of_its_rows_an_id_a_replaced_row_held`,
  `a_queue_resumed_over_another_as_long_names_its_song_by_an_id_the_old_one_never_held`). The ids
  held are the queue's own `Unclaimed` (`Queue::ids`), kept edit by edit (a removed or heard-next
  row releases its id; load and restore build it afresh), so an insert weighs only what arrives. `stamp_of` hashes location and span, not ids, so a renamed row
  still stamps as its playlist.
- **A queue edit costs what it moves.** A row is a `Held`: its `Arc<QueueItem>`, its *place*
  (the load-order count it arrived at: a load or restore numbers its rows from 0, every arrival takes
  the next, nothing renumbers) and its `RowStamp`. `order` and `next` are persistent
  `imbl::Vector<Held>`s, never indices into a row list, so a removal takes its rows out where the
  drawn positions say (a removed or heard-next row shifts nobody's index; a heard play-next row is
  `pop_front`); `unshuffled` is a `Standing`, below. **The publish shares
  the queue**: `Queue::published` splits `order` at `after` and appends `next` and the rest into a
  `QueueRows` (O(log n), every node shared with the queue and earlier publishes:
  `a_row_published_twice_is_the_same_row_and_not_a_copy`), and hands the list order over as the
  `unshuffled` standing and the `next` vector themselves (`Listing`), which `Queued::in_list_order` reads on the
  reader's thread. `QueueRows::in_load_order` ranks the places for `Keeping` there too. **The stamps
  are sums**: core's `QueueStamp` is the wrapping sum of a `RowStamp` (SipHash of the row and its
  place) a row, so a row arriving adds its term and one leaving takes its own away, and `Queued::stamp`
  and `playing_from` (`order`'s rows alone) never rehash the queue
  (`stamps_kept_edit_by_edit_agree_with_the_rows_stamped_afresh`). A place moves with nothing, so the
  rows a playlist loaded stamp as `stamp_of` of that playlist (place `i` for row `i`) while rows
  queued next come and go; a reorder leaves both stamps (only `Queue::split`, a move or reorder,
  sums `playing_from` again). A stamp is only ever compared, never stored. `Queue::relocate` copies
  only a row a reader still holds (`Arc::make_mut`) and keeps its stamp. `Engine::follow_the_moves`
  carries the engine's own rows with it (the playing track, each boundary's leaving one, the row
  opening and the one opened ahead), `heard_as` included, so a zone handed the song after a move
  meets it in step; an opening not yet landed opens again where the file went
  (`a_playing_row_whose_file_was_moved_is_heard_as_the_row_it_became`,
  `a_row_opening_while_its_file_is_moved_lands_where_the_file_went`). Before relocating anything it
  tells every watching `Seat` (`MovesTold`) the moves and each queued row's old and new stamp
  (`Queue::stamps_moved_by`), so a party's seat follows the rows it knows by stamp (`party.md`).
  **A drag splices**:
  `Queue::move_rows` cuts the span out of `order` and `next` where its drawn positions fall
  (`Queue::lift`, `Vector::slice`, O(log n)), reads which side of the rows played next it lands on
  from the row before its landing (`waits_beside`: a row heard or played next before it makes it
  play next, a span holding the heard row keeps every row's own side), splices the runs back at the
  landing and derives `after` from where the heard row stands; a row that changes side adds or takes
  away its stamp from `playing_from`, and with shuffle off there is no list order to keep.
  Under shuffle a drag inside the play order leaves `unshuffled` untouched.
  `a_drag_spliced_in_the_vectors_leaves_every_queue_the_rebuild_would` holds it to the rebuild
  (`flagged`, `split`, which `reorder` still is) for every span and landing over every seat and
  shuffle state. What stays linear: `reorder` rebuilds the three
  vectors from every row. **The list order a shuffle leaves is `Standing`, not a vector**: an
  `OrdMap` of rows by *label* (a `u64` growing along the list) beside an `OrdMap` of place to label,
  both persistent, so the publish still shares them (`Listing`) and `Queued::in_list_order` reads the
  rows before and after the last heard one off a label range. A row's position is never asked for: an
  insert anchors on the row before it (`Anchor`) and takes labels evenly between that row's and the
  next one's, a removal drops a place's label, a drag between the play order and the rows played next
  (`unshuffle_moved`) touches only the rows it moved. Where fewer than `ROOM_BETWEEN_LABELS` labels
  lie between neighbours, `respace` spreads the nearest rows (a window doubling until it has room)
  over the labels around them; a new `Standing` spaces its rows across the whole range. With
  shuffle off `Queue::unshuffled` is empty (the play order is the list order) and turning shuffle
  on builds it from `order`. Held to a list model by `rows_inserted_at_one_spot_without_end_stand_where_a_list_would_put_them`.
- **What was queued is apart from what plays.** `order` = loaded album or playlist (only list
  shuffle, a `RepeatMode::Queue` wrap and unshuffling touch); `next` = rows somebody asked to hear,
  in asking order; drawn = `order[..after] ++ next ++ order[after..]`. `next` is exhausted before
  `order` goes on; a heard or skipped-past `next` row leaves the queue. `PlayerState::queue_stamp` =
  `Queue::playing_from` (stamp of `order` alone, so `Library::playing_playlist` still badges the
  playlist while a queued row plays); `Queued::stamp` = every row, what `Keeping` weighs. Load
  replaces `order`, keeps `next`. `Command::Insert` lands as a `Placement`: `Next` (front of `next`),
  `Queued` (end of `next`), `At(row)` (joins `next` where the row before it is the one heard or a
  queued one, else `order`; nothing heard: all land in `order`). `play: true` goes through
  `Queue::insert_to_hear`, which jumps to the run's first row and, where the run landed in `next`,
  keeps the rest of it right behind (rows already queued play after the run), then starts it as
  `Engine::hear` (`Command::JumpTo`) does, so they cannot disagree about starting a row. `Queue::unshuffled` keeps the list order while shuffled; with shuffle off a drag,
  sort or play-next edits `order` alone; not kept across runs.
- **Shuffle orders by kin, looked up off the engine thread.** `SmartShuffle` (`shuffling.rs`,
  `EngineConfig::smart_shuffle`, `Command::SetSmartShuffle`, every zone, published as
  `PlayerState::smart_shuffle`) is a `ShuffleStyle` (`Random`, `Smart` the default, `Albums`) and,
  for `Smart`, three switches: spread artists, spread albums, songs heard lately last.
  `shuffling::arranged` is the one arithmetic over every reshuffle (turning shuffle on, a load or
  style change under it, a wrap): `Smart` groups rows by artist (albums within it), gives each
  group's rows evenly spaced places across the unit interval from a random offset with a small
  jitter, and sorts by place, so one artist's songs fall about a group's share of the queue apart
  (fresh rows before rows `heard_lately` when asked); `Albums` keeps each album whole in its loaded
  order and shuffles the albums, the playing row's album leading with the rows before it counted
  heard. A row of unknown kin is a group of its own, so with no kin at all every style but
  `Albums` is a plain shuffle. **Kin is the front end's, through the `Kinship` seam**
  (`EngineConfig::kinship`, a `KinSource`; the binary's `kinship::Catalogued` reads
  `Library::tracks_with_ids` for the rows' catalog ids, matching location too, heard lately = played
  within seven days; the phones give none). The queue keeps kin by place (`Queue::kin`, emptied with
  a new `kin_epoch` by a load or restore) and owes an ask where a reshuffle met rows it lacks; the
  engine sends the ask to a `resonate-kin` thread (`KinAsk::sent_to`), one at a time, its answer a
  waker of the run loop, and on landing re-arranges once (`respread_unless_moved_since`) only where
  the shuffle that owed it is the last edit (`Queue::revision` unchanged), so a drag or removal
  meanwhile is never undone; an answer from before a load is dropped
  (`kin_landing_after_a_shuffle_spreads_the_artists_and_keeps_the_playing_row`,
  `a_smart_shuffle_spreads_the_artists_its_kinship_names_once_their_kin_lands`).
- **Coming back is a command.** `Command::Resume` carries a `Resumption` (rows as playing, where
  each was loaded, row, frame, shuffled or not, the repeat); sole caller of `Engine::start(at)` with other than
  `Frames::ZERO`. A frame past the row's end opens it at its start. It opens the row and stops
  (`unbound`): one open, one decoder seek, bind on first `Play`; not a seek (`Seeks` not stepped).
  Queue ids are not kept: `Queue::restore` claims a row's catalog id (`Resumable::held`) unless a
  replaced row held it for another song, and mints the rest. `Resumption::rows` = load order,
  `Resumption::order` = play order over it (`resonate-core::plays_in`: an order naming each row
  once stands, else load order); `restore` writes the shuffle flag, not `set_shuffle` (would
  reshuffle). `Resumption::repeat` is an `Option<RepeatMode>`: a kept queue names the repeat it
  played under and `restore` takes it up, while a queue put in place for another reason (a phone's
  paused load, a party's rows, a handoff) names none and leaves the zone's own in force
  (`a_resumption_naming_no_repeat_leaves_the_one_in_force`). Volume is not the queue's: a zone's is
  kept beside its device (`library.md`). Only bare `resonate` resumes, every
  zone the window held coming back with its own queue (the binary's `zoning::restore`); `resume` off
  discards what was kept, zones included. `Keeping` samples the
  `PlayerState` and published queue like a play and answers `Keep::Queue` (`Queued::stamp` moved),
  `Keep::Order` (`Queued::revision`, shuffle or repeat moved: `a_repeat_turned_on_is_kept_at_once_and_only_once`) or `Keep::Place` (row changed, position moved
  `KEPT_EVERY`, or transport rests elsewhere than the place kept); only the first allocates a
  `Resumption`. `resonate play` samples every 500 ms and keeps once more as it leaves
  (`Keeping::kept_on_leaving`: the same answers, but a place counts as moved at any distance).
  **`resonate play` keeps nothing while a window runs**: both keep zone 1 in the same tables, and
  each rewrites the whole queue only when its own stamp moves, so the terminal's `Keep::Place` would
  land on the window's rows. `KeptBesideTheWindow` asks `Running::a_window_in` (over one `Session`
  held for the run) before each keep `Keeping` answers, so a window opened mid-run is seen at the
  next keep; while one runs the answer is dropped. Once the window is gone, the next keep (and the
  one on leaving, even with nothing moved) starts `Keeping` afresh, so the terminal's whole queue is
  written, never only its place over the window's rows
  (`a_play_beside_a_running_window_keeps_nothing_of_its_queue`,
  `a_window_gone_before_play_leaves_has_the_whole_queue_kept_again_not_just_its_place`). With no
  window `play` keeps as before.
- **A zone is a `Player` of its own; `Zones` (`zones.rs`) holds them and is the one way a command
  reaches one.** Each zone has its own queue, place, transport, sleep timer, device, volume and speed, and
  its own PipeWire client and stream (the sink section). `Zones::start` takes the first player (never
  removed: `Error::FirstZoneStays`); `add` takes the next free number (`add` and `open` run one at a time under `Zones::opening`, so two adds at once never take one number: `zones_added_at_once_from_several_threads_each_take_a_number_of_their_own`) (`Opening::anew`: *Zone N*, the
  default device, full volume, normal speed: `Opening::speed`), `open` a kept one, both through the `Opens` seam the binary fills
  (`open` builds the player from the first zone's `OutputSettings::applied_to` the start config, so
  a zone opened late wears the settings in force; `opened`/`closed` start and end its bus service).
  `Zones::send` routes by `CommandKind::within`: `Within::TheZone` (queue, transport, volume, sink,
  device mute, sleep) to the zone, `Within::EveryZone` (every output setting, the equaliser, room
  correction, `Relocate`) to all of them, so the settings file stays one set for every zone and the
  equaliser binding follows each zone's own device (`Equalisation` is bound per sink).
  **A device another zone holds bit-perfect is refused**: `Zones::holding` reads each other zone's
  published output, and one whose settings prefer bit-perfect and whose mode is `BitPerfect` or
  `Repacked` holds its sink (`holds_its_device`); `SetSink` naming that sink, or following the
  default while the default is it, is `Error::DeviceHeld { by }`. PipeWire offers this client no
  exclusive stream, so on Linux bit-perfect is the one hold. Two zones on a mixed (converted) device
  both play to it; a zone that turns bit-perfect after another chose the device is not undone, the
  graph converts the other
  (`two_zones_play_apart_each_steered_alone_while_a_setting_reaches_both`,
  `a_device_another_zone_holds_bit_perfect_is_refused_and_a_mixed_one_is_shared`).
- **The phones hold a `Zones` too** (`mobile.md`'s *Zones*): the boundary's calls address the zone
  shown, each zone opens over an Oboe or RemoteIO route of its own, and each queue is kept under its
  `ZoneId` in the document catalog.
- **A zone hands what it plays over to another by opening the other's stream first and fading out
  only once it sounds; one device is never asked to carry both.** `Zones::hand_over(from, to)`
  (`zones.rs`) refuses a zone to itself (`HandedToItself`), a zone with nothing queued
  (`NothingToHandOver`) and, while the outgoing zone means to sound (`Playing` or `Buffering`), an
  incoming zone whose chosen device (`OutputSettings::sink`, named or the default) some zone holds
  bit-perfect, the outgoing one included (`DeviceHeld`, `Zones::holder_of`): the overlap would ask
  a pinned rate to carry two streams. A paused or stopped outgoing zone may hand over onto the very
  device it holds, since nothing overlaps. It takes the outgoing `PlayerState` and published queue
  as `resumption_of` (`kept.rs`, what `Keeping` keeps: rows in load order, play order, shuffle, repeat, rows
  played next, row and heard position) and sends, through `Zones::send`, `SetRepeat` and
  `Command::Resume` to the incoming zone, then `Play` asked as a request where the outgoing one
  meant to sound; the incoming engine binds its own device and opens mid-track `Entering::FadedIn`
  at the outgoing zone's heard frame (a row at its start opens whole). A `resonate-handover`
  thread then waits for that `Play`'s outcome and for the incoming zone to publish `Playing` with
  an output (within `HANDED_OVER_WITHIN`, 10 s), and only then sends the outgoing zone `Stop`,
  which retires its output with the ordinary fade, and takes its queue away with one `Remove` of
  every row under the revision it was read at (`Zones::send_if_the_queue_is_still`: an edit made
  meanwhile keeps its queue). Unheard or refused (the `SetRepeat` or `Resume` not taken, the `Play`
  refused, the thread not spawned, nothing published within the wait), the incoming zone is stopped and put back as it
  stood before the handover (`Before`: its own repeat and `resumption_of` its queue and place, read
  before any send), the restoring `Resume` sent under the revision the handed `Resume` installed so
  an edit made to the handed queue meanwhile is left in place; the outgoing one plays on
  (`HandoverUnheard`, or the refusal itself;
  `a_handover_the_other_zone_never_sounds_puts_its_own_queue_back_and_leaves_the_first_playing`). Volume, sleep timer and device stay each
  zone's own. **The incoming zone lands on the frame the outgoing one is heard at.** Where the
  outgoing zone means to sound, `Zones::hand_over` sends `Command::KeepInStepWith` the outgoing
  player's `HeardClock` (`Player::heard_clock`; `lockstep.rs`) between the `Resume` and the `Play`
  (ignored where an output is already bound). Every engine publishes a `HeardAt` each pass
  (`Engine::heard_at`: the row's `QueueStamp`, the frame heard on the opening clock, the `Moment`
  it is heard at, the rate), read off its ring's stamp (realtime.md) through
  `Engine::frame_of_the_ring` (the decoder's position less what the chain holds and what lies between
  the ring frame and the write head, or the leaving row's end while a boundary waits), only while
  playing and the stamp names a flowing frame; `HeardAt::frame_at` extrapolates it to any moment.
  The incoming engine binds its ring `Entering::InStep`: held silent, consuming nothing, while
  stamps arrive. `keep_in_step` waits for its stream and a stamp, then aims at the soonest moment
  no callback has filled yet (`RELEASED_AHEAD_BY`, 30 ms, and `PULLS_RELEASED_AHEAD_BY` pulls past
  the next fill's first heard frame), weighs the outgoing frame heard then against its own ring's
  next frame, and asks the ring to drop the difference and sound from that moment
  (`RingProducer::drop_ahead`, `release_at`); where it is ahead, it sounds that much later and
  drops nothing; where the ring holds too little to drop, it drops what it can and weighs again
  once refilled. A row other than the outgoing one's, another opening rate, no stream within
  `IN_STEP_WITHIN` (3 s) or a ring released by a graph that stamps nothing sounds at once
  (`step_in_now`). `Player::stepping` publishes `Stepping` (`Alone`, `Waiting`, `Joined(moment)`);
  the handover thread waits for it (`wait_until_in_step`), then until `FADED_OVER` past the
  joining moment, before stopping the outgoing zone, so the incoming one has faded in, aligned,
  before the other fades out
  (`a_zone_handed_the_song_lands_its_first_frame_on_the_frame_the_other_is_heard_at`: a fake
  graph whose callbacks run up to 3.3 ms late by amounts varying per zone and per cycle while the
  `DeviceTime` each hands `StreamClock::stamp_by` names its cycle's true start, the two zones within
  two frames; stamped with the moment each callback ran instead, they are some twenty frames apart).
  Both zones are aligned on their devices' own timestamps (`realtime.md`), so a callback's lateness
  is taken out and they meet as closely as those timestamps are true. The
  `Handover` handle names the row and frame handed over and `wait` joins
  the thread; a dropped handle detaches it, which logs a failure itself. MPRIS follows from each
  zone's published state (`mpris.md`)
  (`a_zone_hands_its_song_over_to_another_that_fades_in_where_it_was_heard_while_it_fades_out_and_stops`,
  `a_paused_zone_hands_over_paused_where_it_stood_and_a_handover_is_refused_where_it_cannot_land`).
- **Removing the playing row moves on as a skip** (`Queue::hand_on` = `advance` minus the
  repeat-track hold; else `Engine::remove` stops with `QueueFinished`).
- **A play is what was heard, sampled not hooked.** `Listening` takes a `PlayerState` beside the
  queue, sums frames the position advanced while playing (not for a sample whose
  `PlayerState::seeks` differs, nor a step over `A_SEEK` not counted as a seek), answers once per
  visit when half the track or `COUNTS_AS_HEARD` (whichever is shorter) has gone. A seek keeps the
  visit open except one back from within `A_SEEK` of a known end (repeat wrap), which begins another;
  a position going backwards with no seek counted restarts the count. A sampler because the write is
  SQLite: `RootView::count_a_play` and `resonate play`'s loop (`HEARD_SAMPLE`) run it off the engine
  thread. `Listening::heard`: `Counts(Played)` at the threshold, `Settles(Played)` once when a
  counted visit ends; a never-counted visit answers `Passes` as it ends if it reached
  `PASSES_AT_LEAST` (`Library::passed`, apart from plays: listening time counts it, a skip is no
  play). The pair joins by id, not location (`Library::track_played` answers the `Listen` it wrote,
  `Library::listened` spends it), so a failed write keeps nothing.
- **The sleep timer is the engine's (headless wants one).** `Command::SleepUntil(Option<Until>)`:
  `After`, `EndOfTrack`, `EndOfQueue`; `None` cancels. **Pauses** (a sleeper wakes where they were).
  End-of variants need only the edges in `skip`; the wrap would be missed, so `Queue::wraps_next`
  reads the two fields `advance` decides it from, and the fade treats a wrap as the end of the queue
  like the last row of a non-repeating one. Every `QueueFinished` (`Engine::finish_the_queue`: end of
  `skip`, `remove`, `fail`) disarms an end-of-queue timer, so the next load is not paused unasked. **Fades out over the last `SLEEP_FADES_OVER`**;
  cancel or push-back mid-fade restores the level, a seek or in-place restart lifts it. **The fade begins only on a ring that is audible** (`RingProducer::is_audible`: the consumer's `Fader::whole`, stored after every pull once its level is whole, cleared when a discard is applied, and no discard pending), since a fade-out meeting a consumer at `SILENT` after a seek's discard hushes without taking frames, so the position freezes short of the end and the timer never fires; a seek back inside the window lifts the fade and it begins again only once the new ring has been heard (`a_seek_back_inside_the_sleep_fade_never_hushes_a_ring_the_graph_has_not_heard`). **A DoP
  stream is not faded toward sleep** (`Output::can_fade`): its ring cannot ramp and goes quiet at
  once without draining, so the position froze short of the end the timer waited for; it plays to
  the edge and pauses there. **An end-of timer waits for the last frame the row sends, not its
  last frame of music**: `sleep_is_due_in` adds what the chain's flush will hand on past the music
  (`Output::frames_the_flush_adds_past_the_music`, `max_flush_frames` less `frames_it_holds`: a
  convolver's whole response, a resampler's few frames of rounding) while the row still fills, and
  once the flush is out (`Output::has_handed_on_the_chains_tail`) reads what is left of it directly,
  ring, unwritten stage and graph (`Output::frames_left_to_sound`), since `position` there still
  takes off a latency the flushed chain no longer holds and never sees the stage a long response
  waits in. A fade sized to the music alone went quiet with the response unread, so
  the ring was pulled without being consumed and the row never ended
  (`an_end_of_track_timer_under_a_long_impulse_or_none_pauses_on_the_next_row`,
  `an_end_of_queue_timer_set_while_a_long_response_rings_past_the_music_ends_the_queue`). Overestimating
  is safe (the ring runs dry first and the row ends); a gapless boundary and a flush
  at a change of shape keep the music's measure, since neither ends the row's sound. Outlives
  track change, seek, pause, new load. Due while a row opens, it pauses the opening. Delay capped at
  `LONGEST_SLEEP` so a huge value cannot overflow an `Instant`.
- **A skip under repeat-track repeats the queue, unless told otherwise.** `Command::Next` and
  `Command::Previous` going back a track are a person's skip (a track's end reaches `skip` as
  `natural`), so `skipped_by_hand` turns `RepeatMode::Track` into `RepeatMode::Queue`.
  `EngineConfig::skip_under_repeat` lives in the engine so media key, MPRIS `Next` and `resonate
  play`'s `n` obey it. A jump to a chosen row is no skip.
- **Previous restarts the song once past its opening, unless told otherwise.**
  `PreviousRestarts::starts_the_track_over` weighs the heard position (decoder less ring, chain and
  sink contents) against `PreviousRestarts::OPENING`. Past it under `RestartsTheTrack`,
  `Command::Previous` seeks to the start (a seek, steps `Seeks`); within it, on a track no longer
  than it, with no track open, or under `AlwaysGoesBack`, it retreats (`start`).
- **A relative seek past the end moves on, as the bus's `Seek`:** `Command::SeekBy` landing at or
  past a known length = `Command::Next`. Absolute `Command::Seek` past the end is still refused.
- **Published position never steps back within a stretch of listening.** Sink latency is known only
  once a stream reports it, so a rebind or seek would publish a position a latency behind, which
  `Listening` read as a new visit. `heard_position` holds at or above the last; released by a landed
  seek, a track started, a stop.
- **Giving up is counted per run of failures, not per track opened.** `Engine::fail` stops the
  transport once more rows have failed than the queue holds; reset by a track played out, a stop, or
  a person skipping or choosing a row, not by a stream opening (a daemon taking every stream then
  dropping it would loop a repeating queue for ever).
- **A row that will not open is passed over, not stood on.** A deleted file, unmounted disc or
  playlist row `--tidy` would drop answers `Error::Decode` from `Unwrapped::open`; `land_the_opening`
  hands it to `Engine::fail` (report, skip) where the transport was meant to play, else emits
  `Event::Failed` and sits `Stopped` on the row. `past_what_will_not_open` does the same for every
  command meaning play something. `Error::track` names the row in `Event::Failed`.

## What the engine publishes

`OutputStatus::holds_seconds_downstream` tells a party a sink it cannot step (`party.md`). `Command::Nudge`
is the one correction of a running stream, a fade, `RingProducer::hold_in_step` and the handover's
`keep_in_step`; `resonate_engine::Seat` is the ordered commands a follower gives a `Player`.

- **An event is owed, not dropped, when nobody drains the channel.** `EVENT_SLOTS` fill while a front
  end is busy; the rest wait in `events_owed`, in order, so track changes cannot push out the
  `QueueFinished` headless `play` waits on. Past `EVENTS_OWED_AT_MOST` the oldest goes with a
  warning. `Underrun` is the one event let go, told at most every `UNDERRUNS_TOLD_EVERY` with missing
  frames summed.
- **One `Published` bundle, not a growing argument list:** `PlayerState`, `OutputSettings`,
  `StreamDigest`, queue, sink list, the visualiser's `Tapped`, each behind its own lock so a 60 Hz
  poll clones a pointer. The queue is a `Queued` (rows in play order as a `QueueRows` sharing the
  queue's own vectors, each row's load-order place, revision) under one lock; queue and digest are written before the `PlayerState` advertising them. **A growing profile republishes the digest sparingly**: `publish_digest` writes a new `Arc<StreamDigest>` at once for a new track, rebind or gain, and while only the profile grows after a sixteenth more windows (one to thirty, `digest_is_due`), so a ten-hour book sorts its series hundreds of times, not every second (`a_long_decode_publishes_its_digest_fewer_times_than_it_gains_a_point_and_each_only_adds_to_the_last`).
  `PlayerState::seeks` = token `Engine::seek` steps where the seek landed and nowhere else
  (`resonate-mpris` emits `Seeked` from it). `PlayerState::sleeping` carries what is left, so a front
  end keeps no clock. `OutputSettings` is the engine's whole configured output (a new `Arc` only when
  one moves), so the settings pane marks the chosen option from what is in force;
  `EngineConfig::sink` `None` = follow the default (`Setting::Sink` carries `Option<NodeName>`).
- **Who watches is told once something they would draw moved.** `Player::stirs` takes an
  `Arc<Stirred>` held weakly in `Published`'s `Stirs`, called from the engine's thread after `answer`
  (`Engine::tell_who_watches`), so it does no more than wake its owner. A command's answer, an event, the
  settings, queue, sinks and digest stir it; a `PlayerState` in which only the position, the latency or
  the sleep left moved does not (`PlayerState::replaced_by`), so a window paces its own clock
  (`a_watcher_is_told_once_what_it_asked_for_stands_and_never_of_a_clock_alone`).
- **A command is answered once the state answering for it is published** (`Engine::answer` after
  `publish`, so `Outcome::wait` means the published state already says so). `Reply`: `Player::send`
  (unwaited; refusal announced as `Event::CommandFailed`), `Player::request` (refusal in its
  `Outcome`), `Player::settle` (a `Landing`; refusal still announced). `resonate-mpris` settles every
  engine-moving call via `Shared::settle`: zbus emits `PropertiesChanged` by calling the getter the
  moment a setter returns `Ok`, so a setter returning first announced the value just changed away
  from.
- **An event goes out once the state saying it is published.** `Engine::emit` holds it in
  `events_unpublished` and `tell_what_was_published` sends what the iteration held right after
  `publish`, before `answer`, in order (a full channel still owes the rest in `events_owed`), so a
  reader woken by `TrackStarted` that reads `Player::state` reads the row it names: the window, the
  phones' `PlayerMoved` and the terminal's `billing` each read the state on an event
  (`a_row_heard_on_without_a_gap_is_announced_as_the_graph_reaches_it_not_as_it_is_written`). The
  run loop publishes and tells once more as it stops, so what the commands taken beside the last
  one raised is not stranded
  (`an_event_raised_by_the_last_command_before_the_player_stops_is_still_told`).
- **The output published is the stream the graph holds, never one still opening.**
  `PlayerState::output` is the bound output's `OutputStatus` once `land_the_stream` has given it its
  stream. While a rebind's new output primes its ring or its stream opens on the
  `resonate-stream-open` worker, it stays the status of the stream the graph still has
  (`what_the_graph_holds`: the output `retiring` as it fades, then the one `kept` for a reshape,
  then the one handed to the worker, whose `Carried` the `Handed` keeps), and is none where that stream
  was closed (a track change, a lost device). So the playback bar, MPRIS, the phones' signal path,
  `Zones::holding` and an audition read the format being played, never the one about to be: a
  status published at the bind named a layout the graph had not been asked for until the ring
  primed. A command that moves the stream (`SetChannelFold`, a speed, sing-along, a device) is
  answered once its settings are published, and the status follows as the stream lands.
  **`SpeedState::heard` and `SingAlongState::heard` follow the same stream**: `Carried` is what a
  stream carries (its status, `speed_heard` and whether it sings along), read from the one the graph
  holds, so MPRIS's `Rate`, the phones' `speed_heard` (what a position is carried forward at) and the
  lyrics pane's switch name the speed and the cancelled voice the listener hears, while `chosen` and
  `refused` (and the speed's `held`) say at once what was asked and what the plan makes of it. Where
  the graph holds no stream (nothing bound yet, or the gap after a closed one) nothing is heard and
  they read the plan the next stream will carry, the speed in force with no output at all
  (`a_speed_takes_a_bit_perfect_stream_off_its_path_and_the_normal_speed_puts_it_back`,
  `sing_along_converts_a_stereo_song_and_tells_why_a_mono_one_is_left_as_it_is`, each failing if a
  change reads as heard before the graph was asked for its stream).
  `Event::OutputChanged` is told as the stream lands, and at once for a chain rebuilt on an open
  stream (`tell_the_output_changed`); one rebuilt while the stream opens is told by the landing
  (`a_fold_to_stereo_moves_a_surround_sink_onto_its_stereo_stream_and_back`,
  `an_output_is_told_changed_once_the_graph_has_opened_its_stream`). A test reading the mode or the
  layout after such a command pulls until the status moves.
- **The stages a plan runs are published with it.** `OutputStatus::stages` is a `Stages` (a
  `Copy` set of `Stage`, told in the chain's order by `Stages::in_order`, `Stage::IN_ORDER`), made by
  `Stages::of` from the plan in force: remix, speed, restoration, sing-along, resample, convolution,
  crossfeed, equaliser, a replay gain that adjusts, a volume below full (a gain stage at unity is
  neither), the true-peak guard, dither and rounding (only into an integer word: the plan's
  `rounds` marks any narrowing, but a float stream takes the samples as they are). A remix through a
  fold carries the layout it folded through (`Stages::folded_through`, the plan's `Remixing::folded`;
  `None` for a direct remix), so a reader says *stereo to mono to stereo* as `explain` does, the two
  ends being the source's layout and the negotiated one
  (`a_remix_through_a_fold_names_the_layout_it_folded_through_and_a_direct_one_names_none`,
  `a_mono_fold_of_a_stereo_song_publishes_its_remix_through_mono_and_the_source_choice_none`). `Output::plans` is the one way a plan is put in
  force (`take_chain`, the same-shape retune, a boundary's retune; a listening test's arm swap
  recounts it), so the stages never fall behind the plan, and a change that adds or drops one is
  told by `OutputChanged` wherever the chain is rebuilt. The phones' signal path reads it
  (`mobile.md`); the desktop's inspector names a remix on its Processing stage from the stages and
  the source and stream layouts, a fold through its middle layout (`remix_said`,
  `a_remix_is_said_from_the_source_layout_to_the_stream_and_a_fold_names_the_layout_between`), and
  any active balance, swap or polarity inversion from `Stages::balance` (`balance_said`,
  `balance_swap_and_polarity_each_name_what_is_in_force_on_the_processing_stage`)
  (`a_resample_beside_the_equaliser_names_every_stage_in_the_order_the_chain_runs_them`,
  `a_volume_below_full_and_a_replay_gain_are_each_a_stage_and_a_unity_gain_is_neither`,
  `a_narrowing_is_rounded_only_into_an_integer_word`).
- **The inspector never rereads the playing file.** The engine samples `Decoder::last_packet`
  through a `ProfileBuilder` and publishes a `StreamDigest`; `resonate-ui` renders it without
  `resonate-codec`. The box layout is read by the open's own prescan (`Prescan::buffered`, whole
  sources only; `Decoder::layout`, `StreamReport::layout`), so a track opens its source once and one
  that is not a whole seekable source has no layout. A profile holds at most `MAX_WINDOWS` points
  whatever a packet claims to span. `Player::analyse` decodes the playing row whole on the window's
  background executor, only while the analysis pane is in front (`analysis.md`).
- **What is heard is tapped where written, read back by where the graph has got to.** `Tapping` sits
  on `Output` beside the ring and gets exactly the frames `RingProducer` took (after equaliser, gain,
  dither; before the ring's trim) as f32 left and right at the sink's rate, **stored at unity**:
  divided by the amplitude the chain rendered them at and read back multiplied by the level the ring
  hears now, so a mute draws silence and a turned volume shows at once. A `Tap` is a lock-free
  power-of-two ring of `AtomicU32` whose slots are allocated by the first frame recorded while
  somebody listens (`resonate play` and the bus never listen, so allocate none); the engine never
  waits on the window. The anchor (frames tapped less ring contents less `SinkStream::latency`) is
  fixed by `Engine::publish` every pass through a seqlock; `Tap::around` runs on from it by the clock
  and returns the frames centred on the one heard. **The window listens from the moment it opens**
  (`Player::listen_in`), not only while the visualiser is in front: a tap switched on as the pane
  opened held nothing for the ring's depth.
- **A queued row nothing plays is read once, off the audio path.** `Player::media` answers from a
  bounded catalog filled by `READERS` (four) `resonate-tags-<n>` threads running `probe`, so a source
  that never answers holds back only the reader it holds; a miss requests the read and answers
  nothing (`Player::media_revision` moves when one lands). It lets `resonate-ui` draw an unscanned
  file without `resonate-codec` and feeds `resonate-mpris` `GetTracksMetadata`. `Player::art` = the
  picture from the same entry, bounded apart (`ROWS_HELD`, `ART_BYTES_HELD`). A `Row` is a location
  and the span the queue row names; both live in one `Entry` under the location, so a cover is asked
  once however many rows a sheet cuts. Seeing a row unasked and claiming it is one operation under
  one lock (`Claim`), so the 60 Hz poll and bus thread cannot both enqueue a location; the guard
  never leaves `Shelf` (a `match` scrutinee holds its temporary for the whole match, so a `Catalog`
  locking the shelf itself would deadlock). What may be asked at once is bounded (`ROWS_ASKED`,
  `PICTURES_ASKED`, `LOOKS_ASKED`): a non-fitting ask answers `Sent::Backlogged` and the claim is
  released to `Unasked`, so the next poll asks for what is still on screen.

## DSP

- **Chain: remix, time-stretch, lossy restoration, sing-along, resample, convolver, crossfeed, equaliser, gain, balance, true-peak guard, dither**
  (crossfeed and the two-by-two convolver: `eq.md`; equaliser: `eq.md`). The equaliser is after the resampler (a biquad's shape warps with its design
  rate) and before gain (volume is the last word, should attenuate a boost); the convolver is before
  it (both linear). An equaliser in force makes the plan `Converted`; a DoP-packed stream refuses it.
  The time-stretch is first after the remix so it works on the fewest channels at the source's own
  rate, and before restoration and the resampler, which then see audio at its own pitch. The
  sing-along follows restoration, which repairs the codec's own signal before anything mixes its
  channels, and comes before the resampler (fewer frames at the source's rate) and before the
  convolver and crossfeed, which would put one channel into the other or correct each ear apart, so
  it cancels the centre of the pair the song was mixed as.
  **Balance, channel swap and polarity inversion run as one `Balancer` stage (`resonate-dsp`,
  `BalanceConfig`) in the back after gain and before the true-peak guard and dither.** Placing it
  after crossfeed, equaliser and gain guarantees that full-left balance silences the right channel
  without crossfeed leaking across, that inverting one side never cancels crossfed bass, that swap
  and polarity act on the output's own left and right after any volume/ReplayGain clamping, and
  that the front (resampler, convolver) stays intact when moving a slider. Placing it before
  `TruePeak` and `Dither` lets the guard see the attenuated side rather than ducking for a silenced
  channel and lets dither quantise the final balanced samples. `Balance` (`resonate-core`, hundredths
  `-100..=100`, default `Balance::CENTER`) attenuates only the opposite side linearly (`1 - |b|`),
  never boosts so it can never clip, gives exact unity at zero and exact silence at either end.
  `ChannelSwap` (`Normal`, `Swapped`) swaps every left/right pair present by `ChannelPosition`
  (`FrontLeft`/`FrontRight`, `SideLeft`/`SideRight`, `RearLeft`/`RearRight`), and `Polarity`
  (`Normal`, `InvertLeft`, `InvertRight`, `InvertBoth`) negates the chosen output side(s) after any
  swap; `FrontCenter`, `RearCenter` and `Lfe` pass through untouched. `BalanceConfig::resolved_for`
  drops components that touch no channel of the negotiated layout (`ChannelLayout::Mono`,
  `ChannelLayout::Discrete`, or a one-sided `Placed` layout), returning `None` when nothing acts so
  a no-op setting never converts the plan or drops DoP; all neutral plans no stage, keeping
  bit-perfect and DoP byte for byte unchanged
  (`neutral_balance_swap_and_polarity_leave_a_plan_untouched_and_each_alone_converts_it_and_holds_dop_off`,
  `balance_swap_and_polarity_do_nothing_on_mono_or_discrete_and_leave_their_plans_untouched`).
  `Command::SetBalance`, `Command::SetChannelSwap` and `Command::SetPolarity` are `Within::EveryZone`
  and retune through `retune_heard_past_the_buffer(Retuning::Back)`: `splice_the_back` blends the
  transition over `SPLICE_BLENDED_OVER` (20 ms) without clicking or reopening the stream, and on
  the unspliceable same-shape path `Balancer::set_balance` crossfades each channel's two-source mix
  (its own channel and its opposite) from its current gains to its new ones over 20 ms in place
  with zero allocations, including swaps and mid-ramp reversals, while keeping the steady path a
  single-source multiply (`changing_balance_swap_or_polarity_while_playing_reaches_the_output_without_reopening`,
  `retuning_balance_in_place_ramps_smoothly_without_stepping`,
  `swapping_in_place_and_reversing_mid_ramp_crossfades_without_stepping`).
- **A zone sings along: what both channels hold alike is taken out of each, above a crossover, so
  the bass, the sides and the stereo image are kept.** `SingAlong` (`resonate-dsp`) works on a
  short-time spectrum (a sine window both ways, four hops a frame, 4 096 frames at 48 kHz and the
  next power of two over that length at any rate). Per bin it keeps each channel's power and the
  cross-spectrum, eased over `HEARD_OVER_SECONDS` (0.1 s) and summed over the `NEIGHBOURS_WEIGHED`
  bins around it, and `Heard::taken` reads the bin two ways, blended by its coherence (`|Φ_LR|²`
  over the two powers) raised to `COHERENCE_STEEPNESS`. **As one coherent source** (a voice
  ruling its bin): it is taken whole from both channels where the two powers lie within
  `TAKEN_WHOLE_WITHIN_DB` (3 dB) of each other, fading to nothing at `KEPT_FROM_DB` (6 dB), so an
  instrument panned further keeps its place (`share_taken_off_the_centre`). **As a centre beside
  parts in each channel alone, uncorrelated with it**:
  `Heard::shared_centre` is the least-squares estimate of `C` from both channels
  (`C·(P_R·L + P_L·R) / (C·(P_L + P_R) + P_L·P_R)`), the centre's power being the cross-spectrum's
  in-step part, turned towards its whole magnitude and phase as far as the bin is coherent, held
  under the quieter channel's power, and the estimate taken out of each channel turned by that
  phase; where the cross-spectrum outgrows the quieter power by more than 3 dB the bin holds a source
  panned away and the same fade keeps it. **A centre is a centre a little off balance or a little
  late in one channel**: real mixes rarely hold the voice dead level and in step at every
  frequency, and an estimate reading only the in-step real part with a steep guard against
  imbalance missed a voice 1 dB off balance (6 dB taken) or 0.2 ms late in one channel; the second
  hurts a high voice most, since a fixed delay turns its higher harmonics further out of phase
  (`a_high_voice_off_balance_or_late_in_one_channel_is_cancelled_as_well_as_a_low_one`,
  `a_centred_tone_off_balance_or_a_little_late_in_one_channel_is_cancelled`). Turning only as far
  as the bin is coherent keeps two unrelated channels from reading as a centre at a chance phase.
  **Coherence alone also finds the sides.** Equal and opposite channels are perfectly coherent
  and used to disappear. `Heard::centre_present` weighs the current hop over the same seven bins.
  It fades the cut out as the sum of the channels vanishes or the quieter channel falls below
  a fifth of their combined power. A quieter instrument entering on one side at the singer's
  last pitch then keeps its place while the 0.1 s estimate still holds the voice
  (`opposite_polarities_keep_the_side_of_the_mix`,
  `a_quieter_instrument_on_one_side_follows_a_voice_on_the_same_note`). The phase a delay of
  `CENTRE_DELAY_SECONDS` (0.25 ms) can account for grows with frequency up to half a turn.
  The cut eases off past that angle and where phase and coherence together suggest diffuse sound
  (`a_wide_low_note_is_not_taken_for_a_slightly_delayed_voice`).
  **A drum hit can sit dead centre too.** `Band::attack` looks out to `ATTACK_REACH_HZ` (220 Hz)
  either side. Each bin votes by its power now over the sum of that and its recent power, so
  a single loud note gets one vote. The band's total magnitude must rise too, since the faint
  bins between steady notes beat against one another. A broad rise keeps up to 95 % of a hit,
  less at peaks standing above their neighbours so a sustained voice over it stays down
  (`a_centred_drum_hit_survives_under_a_sustained_voice`). Cumulative sums built once a hop
  give every bin its band with two reads and no further delay.
  On 129 of the 144 seven-second MUSDB18 sample mixes, the output came closer to the backing
  alone by squared sample error. Applying each mix's weights to its stems shows the cost. On
  the 142 with vocals within 20 dB of the backing or louder, median drum error fell from
  −7.6 to −9.2 dB relative to the drums, with the voice down 9.1 dB against 10.4 before.
  A voice mixed into the sides can pass almost untouched. In the worst of the 144, the vocal
  channels had a correlation of −0.92 and the voice fell by just 0.03 dB.
  Taking the side signal instead (`L − R` into the left, inverted into the right) cancels the centre as
  exactly but puts every instrument of one channel into the other inverted, so the mix sounds
  hollow and out of phase and a wide mix rises by up to 6 dB. Under `CROSSOVER_HZ` (150 Hz, a
  raised-cosine ramp in log frequency across 1.35 times either side of it) nothing is taken.
  A centred tone cancels exactly (about 159 dB in the lab), a centred bass passes untouched, a
  hard-panned source keeps its level with the other channel left silent, a source 6 dB off the
  centre keeps its level within 0.5 dB, and a centred noise beside a hard-panned one is cancelled
  by about 14 dB with the panned one kept in place
  (`a_centred_voice_above_the_crossover_is_cancelled_by_more_than_forty_decibels`,
  `a_hard_panned_tone_keeps_its_level_and_its_place_and_leaves_the_other_channel_silent`,
  `a_centred_bass_tone_under_the_crossover_keeps_its_level_within_half_a_decibel`,
  `a_source_panned_six_decibels_off_the_centre_keeps_its_level_within_half_a_decibel`,
  `a_centred_voice_is_cancelled_and_a_hard_panned_one_beside_it_is_kept_in_its_place`,
  `a_wide_pair_of_unrelated_sources_is_left_much_as_it_was`,
  `a_source_within_three_decibels_of_the_centre_is_taken_whole_and_one_past_six_is_kept`). It holds its latency as `Restore`
  does, all held and handed on aligned a hop at a time (frame less hop, 64 ms at 48 kHz), so
  `frames_held` is what was taken and not handed on and `SingAlong::frames_out_at_most` is a hop
  past the block, which `frames_a_block_becomes` counts
  (`what_it_hands_on_lines_up_with_what_it_took`). `prepare` refuses any layout but two channels
  (`ChannelMismatch`). `EngineConfig::sing_along` is what the zone asked; `Command::SetSingAlong` is
  `Within::TheZone` and rebinds through `rebind_where_the_plan_moves(ReadBy::PlanAlone)` as crossfeed
  does. `plan_for` pushes it only where the source and the stream are both a pair, so it never
  remixes and never lands on a DoP stream (`untouched` plans none), and `OutputPlan::sing_along` makes
  the plan `Converted` and is weighed by `is_transparent`, `same_shape_as`, `renders_alike` and, beside
  restoration, `becomes_on_the_same_stream`. **The `bit-perfect` key is not a hold**: it is on for
  every zone by default and only says not to convert what needs no converting, so a sing-along asked
  takes a stereo song off the bit-perfect path, as an equaliser does; a stream that must reach the
  device untouched holds it off. `sing_along_refused_for` says why it is not heard
  (`SingAlongRefused::{MonoSource, SurroundSource, OutputNotStereo, ReachesTheDeviceUntouched}`), and
  `PlayerState::sing_along` publishes `SingAlongState { chosen, heard, refused }`, read by the lyrics
  pane (`ui.md`). Unlike speed it is not held in an audition or a party: it moves no clock
  (`sing_along_takes_a_stereo_plan_off_the_bit_perfect_path_and_refuses_mono_and_surround`,
  `a_stream_that_must_reach_the_device_untouched_holds_the_sing_along_off`,
  `a_planned_sing_along_cancels_a_centred_voice_and_keeps_a_centred_bass_through_the_whole_chain`,
  `sing_along_converts_a_stereo_song_and_tells_why_a_mono_one_is_left_as_it_is`). A zone's choice is
  kept as its speed is (`library.md`'s *Transport state*, `binary.md`'s `sing-along` key).
- **A zone plays at a speed, 0.5× to 2×, its pitch kept or moved as a tape's.** `Speed` (core) is
  hundredths held to `SLOWEST`..=`FASTEST` with the window's `STEPS` and `faster`/`slower` walking
  them; `SpeedPitch` is `Kept` (the default) or `Tape`; `PlaybackSpeed` is the pair, `EngineConfig::speed`.
  `Command::SetSpeed` and `Command::SetSpeedPitch` are `Within::TheZone`, like volume, and rebind
  through `rebind_where_the_plan_moves(ReadBy::PlanAlone)` as crossfeed does (a rebind on the same
  device reshapes rather than reopens). **The model is a fed rate**: `plan_for` reads
  `Paced::of(config.speed_in_force(), source.rate)`, the source's frames standing for `fed` =
  `Speed::applied_to(source)` Hz (rounded to the hertz), so 44.1 kHz at 1.5× is fed at 66 150 Hz.
  `Tape` resamples from the fed rate (`Paced::resampled_from`), so the resampler alone moves time
  and pitch together, its ratio the only change. `Kept` pushes `Stretch` (`resonate-dsp`), which
  takes frames at the fed rate and hands them on at the source's own (`Stretch::new(paced.from)`):
  as many frames out as in over the speed, each cycle a sample the same, so the pitch holds and the
  resampler after it plans from the source rate as at 1×. At 1× `Paced::of` is `None` and the plan,
  chain and mode are what they were; any other speed makes the plan `Converted` (the samples change)
  and `is_transparent`, `renders_alike` and `becomes_on_the_same_stream` weigh it.
  `frames_a_block_becomes` counts the stretch's `frames_out_at_most` and the tape's ratio.
  (`a_speed_stretches_before_any_resampler_or_moves_the_rate_it_resamples_from_and_the_normal_speed_does_neither`,
  `a_zone_at_twice_or_half_the_speed_plays_a_song_in_half_or_twice_its_time_in_either_pitch`).
- **The stretch is a phase vocoder with identity phase locking, chosen over WSOLA for music.** WSOLA
  splices waveform segments at the best correlation and is the cheaper, cleaner choice for one voice,
  but on polyphonic music no lag fits every voice at once, so chords warble and drums double where a
  splice lands; a phase vocoder treats each bin on its own, and locking every bin to the phase advance
  of the spectral peak it belongs to (`find_the_peaks`, within `PEAK_REACH_BINS`) keeps the partials
  of one note coherent, which removes the plain vocoder's phasiness. Its weakness, smeared onsets, is
  met by a phase reset: a frame where more than `A_TRANSIENT_RAISES_A_SHARE_OF_THE_BINS` of the bins
  rise past `A_RISE_IS_PAST` and the whole by `A_TRANSIENT_RAISES_THE_WHOLE_BY` takes its phases as
  analysed (`is_a_transient`), so a drum hit lands where it was. The window is `WINDOW_SECONDS` long
  (2048 at 44.1 and 48 kHz, the next power of two over that length at any rate: `window_frames_at`), `HOPS_A_WINDOW` synthesis
  hops a window under a periodic Hann at both ends; the analysis hop is the synthesis hop times the
  speed. **One rotation turns every channel** (`read_the_reference`: the first channel plus each
  other turned to its sign), so the stereo image and a pair in opposite phase survive
  (`a_pair_in_opposite_phase_keeps_its_image`). Pure Rust over `realfft`, every buffer allocated in
  `prepare` (`the_time_stretch_allocates_nothing`), the work a block bounded by the frames it fits;
  outside 0.25× to 4× `prepare` refuses with `StretchOutOfRange`. Its latency is a quarter window
  plus half a window over the speed; `frames_short_of_its_latency` and `frames_past_its_latency`
  count what it took over the speed against what it handed on, and `flush` hands on exactly the
  input's length over the speed (`a_track_lasts_its_length_divided_by_the_speed`,
  `a_tone_keeps_its_pitch_and_its_level_at_half_and_twice_the_speed`,
  `a_note_beginning_in_the_track_is_heard_where_the_speed_puts_it`).
- **The position is media time.** Every frame downstream of the decoder (ring, chain, graph) is
  output frames, and `OutputPlan::media_frames_of` turns them back into the song's own frames (times
  the speed, then the usual rate ratio) wherever the engine takes them off the decoded count
  (`Engine::position`, `frame_of_the_ring`), so the seek bar, MPRIS's `Position`, the lyrics' lit line
  and a kept place all read where in the song it is (`a_lyric_line_lights_when_its_words_are_heard_at_twice_the_speed_in_either_pitch`).
  `HeardAt::speed` carries `speed_heard` so `frame_at` advances at rate times speed; a zone handed a
  song at another speed than the zone giving it steps in at once rather than nudging, and
  `keep_in_step` reads how far behind it is at its own speed. **Wall time stays wall time**: the sleep
  timer's `After` counts the clock, not the song; `Listening` counts the media frames the position
  advanced, so a song heard whole at 2× is credited its whole length and `COUNTS_AS_HEARD` and
  `A_SEEK` are song time.
- **A speed is held at 1× where it cannot be heard as chosen, and the hold is published.**
  `EngineConfig::speed_held` makes `speed_in_force` normal: set while an audition runs (a blind
  test compares like with like) and while a `Seat` exists (`Command::HoldTheSpeed`, sent by
  `Seat::on` and its `Drop`, kept as the engine's `held_by_a_party`; `hold_the_speed` joins the
  two), since a party's clock is the host's song time at 1×. A DoP stream reaches the device
  untouched (`untouched` plans no speed). A fed rate past what a `SampleRate` holds plans none.
  `PlayerState::speed` is a `SpeedState`: `chosen` (kept and restored), `heard` (what the stream the graph holds plays), `held`
  (a speed would not be heard now: held by the config or a DoP stream, or a chosen one the plan
  refused), which the window draws as an unavailable control and the palette offers no step under
  (`a_speed_takes_a_bit_perfect_stream_off_its_path_and_the_normal_speed_puts_it_back`,
  `a_held_speed_or_a_stream_that_must_reach_the_device_untouched_plays_at_its_own_speed`).
  The `bit-perfect` key is not a hold: it prefers the file's rate, every zone has it on by default,
  and a speed the listener chose is a conversion they asked for, as an equaliser is.
- **Resampler levels: Low latency, Balanced, High (the default), Very high; the last three a block at a time, below.** `Quality::params` is the
  whole difference of the filter (printed on hover in the settings pane, hence `SincParams` re-exported by
  `resonate-engine`); `QualityArg` still reads a settings file's `fast` as `low-latency`, and each phone's store its own old spelling. **Phase is its own setting** (`FilterPhase` `Linear`/`Intermediate`/`Minimum`,
  SoX `-L -I -M`): `phase.rs` folds the quality's linear kernel through the real cepstrum to minimum
  phase, designed once a run (`DESIGNED`, the design made outside its lock; a racing asker keeps the one held).
  **A level is one magnitude response whatever its phase**: `Quality::shaped_params` is `params` plus
  `clear_taps` an eighth of the reach kept clear of the wrap (`SHAPED_CLEARS_A_SHARE_OF_THE_REACH`).
  **The cepstrum's log magnitude is floored under the stopband** (`SincParams::rejects_db`) **over a
  32-fold padded FFT**: the logarithm of the stopband's nulls aliases the cepstrum and strays in the
  passband, so a higher floor flattens. A polyphase kernel floors it a hundredth under
  (`POLYPHASE_LOG_FLOOR_UNDER_THE_STOPBAND`), since a flat floor sums over every polyphase image (a
  tenth cost a polyphase kernel 15 dB); a block kernel a tenth under
  (`BLOCK_LOG_FLOOR_UNDER_THE_STOPBAND`), since it keeps no image: 7 to 40 times the flatness for no rejection.
  `a_shaped_filter_keeps_the_passband_the_linear_one_promises` holds the passband;
  `a_shaped_polyphase_filter_keeps_the_stopband_its_images_all_sum_from` and
  `a_shaped_filter_leaks_hardly_more_into_the_stopband_than_the_linear_one` the polyphase stopband, and
  `every_phase_passes_direct_current_keeps_the_passband_and_rejects_aliases` every level end to end;
  `docs/RESAMPLING.md` measures it against SoXR.
  **An intermediate phase is half the minimum phase and half the linear kernel's own phase, sign flips
  and all** (`phase_with_every_sign_flip`: the delay's ramp plus half a turn at every sign change of the
  zero-phase amplitude, as SoX counts its pi wraps): halved against a plain delay, every stopband null was left a
  quarter-turn cusp that leaked once the kernel was trimmed (High −152 dB where linear had −187).
  `an_intermediate_filter_rejects_what_the_linear_one_does` holds each level within a decibel of its
  linear kernel. Its window (lead 1.1, trail 1.75 half-widths; shorter cost Very high 3 dB) is the whole
  of its response, so it waits longer than linear at Very high's ratios under 2:1. **Reach is two numbers** (shaped kernels are asymmetric):
  `Reach { behind, ahead }`, history primed with `behind` zeros and flushed with `ahead` zeros; a
  track keeps its length whatever the phase.
- **Kernel polyphase, read position exactly rational:** `whole` sample index + `phase` numerator over
  phase count, integer-stepped (count = `SampleRate::ratio_to(output).numer`, 160 for 44.1 to 48 kHz;
  an f64 accumulator smeared those 160 into over a thousand). `Tabulated` builds all phases once in
  `Resampler::new`, each divided by its own sum (every phase passes DC at unity), and a table and a
  spectral plan are each kept for the last `KEPT_DESIGNS_AT_MOST` (4) designs, least recently used out, so zones at different rate pairs design once, not on every track change (`alternating_two_rate_pairs_tabulates_each_once`, `alternating_two_rate_pairs_plans_each_once`);
  `TABULATED_WEIGHT_BYTES_AT_MOST` is sized so every pair of common rates within 32:1 tabulates at
  every level, a rate no device offers uses `Kernel` (four-point Lagrange stencil). **Whether a table
  fits is weighed on the row the widest vector pads to** (`WIDEST_LANES_PER_VECTOR`, AVX-512's eight),
  never this build's, so a rate pair takes the same route on the baseline, `x86-64-v3` and a native
  build: weighed on its own row, the baseline tabulated Balanced at 44.1 onto 47.993 kHz while
  AVX-512 interpolated it. History is one f64
  plane per channel, zero-padded past `ACCUMULATORS` (no scalar tail). **The sum is written in explicit
  vectors** (`wide`'s `f64x8`, `ACCUMULATORS` lanes, one AVX-512 register or two AVX ones): left to
  LLVM's SLP vectoriser, every lane stayed a scalar of its own, and whether it packed them changed with
  the optimisation level. **Frames are summed phase by phase** (`emit_by_phase`): `emit` first counts
  the frames a call can make by arithmetic (`frames_fitting_from`, `after_frames`: a read's instant in
  phase units against the last that fits; stepping through them was a tenth of the sum's time), then for
  each phase walks the frames a ratio cycle apart, which share a table row, four at once
  (`FRAMES_AT_ONCE`, `dot_four`; three, two or one for the rest of a group, `dot_three`: a rest of three
  summed as two and one left the one a single chain waiting on its own latency, a fifth of the time for a
  seventh of the frames of a 1 024-frame call), so each weight is loaded once for four frames and a
  channel, and eight sums are in flight. The row is read at its fixed offset (`weights_of`) and the history wherever the frame starts
  (`first_of`), so every frame of a phase shares one slice of the row; aligning the history instead put
  the row's offset per frame. What was measured (`docs/RESAMPLING.md`): grouping by phase for the
  table's cache alone, more chains for one frame and a fused multiply-add each bought nothing; sharing
  the weight loads across frames did, and consecutive frames summed four at once with a row each (no
  rest at all) read a quarter slower. A linear-phase kernel's mirrored rows would halve the table,
  not the work, and fold onto themselves only at phase 0. `Kernel`'s rows (`emit_tapering`) are
  tapered frame by frame and summed one at a time.
- **Low latency is the one level summing a polyphase kernel** (47 taps a side, 1.07 ms, the fewest that
  start the stopband at Nyquist at its cutoff and β; a designed window measured no better, since a Kaiser
  is near-optimal when only depth at its reach is asked). `resonate-analysis`'s resamplers take it, so a
  decode weighed or signed at another rate reads as it always did. **Balanced, High and Very high convert a
  block at a time in the frequency domain** (`SincParams::converts_in_blocks`, from `SPECTRAL_FROM_HALF_TAPS`, 48).
  **`spectral.rs`** cuts a conversion into blocks a whole number of ratio cycles long (`Blocks`: `units` of
  `unit_in` input and `unit_out` output samples, `unit_in : unit_out` the reduced ratio, so
  147 : 160 at 44.1 to 48 kHz), takes one forward FFT at the input's length, multiplies the kept
  bins by the response, fills the rest with zeros or drops them, and takes one inverse FFT at the
  output's length. There is no stage two and no phase table: every output lands on an inverse-FFT
  sample, so the read position is exact by construction. **A pair of channels shares one complex
  FFT** (`L + iR`, `Lane`): a real kernel filters the two parts apart, so stereo costs one
  transform where SoXR takes two, and odd channel counts leave the last part silent. Overlap-save
  keeps the kernel's trail and lead out of what is released, and an output frame leaves once the input
  it is due at has arrived (`Spectral::due`, floor of `heard * unit_out / unit_in`), so
  `max_output_frames` still holds per call. **The overlap is rounded up to whole cycles once where that
  frees a cycle, a side at a time where it does not** (`Blocks::fitting`): High's 440 taps fit three of
  the 147-sample cycles of 44.1 to 48 kHz where a side at a time kept four. There the block primes
  `primed_in` frames, just short of whole cycles, releases from `released_from` (the first output frame
  at or after the primed instant) and turns the response by the fraction of an output sample between the
  two (`delay_seconds`, a `Response::Turned` for a linear kernel too), so frame 0 is still instant 0.
  Where no cycle is freed the priming stays whole cycles and a linear kernel its real response: a turned
  one cost Balanced 5 % at 48 to 44.1 kHz for a sixth of a millisecond
  (`a_kernel_gives_up_only_the_cycles_its_whole_length_needs`, `a_kernel_that_frees_no_cycle_is_not_delayed`,
  `a_block_whose_kernel_frees_a_cycle_waits_for_its_hop_and_the_kernels_lead_alone`). `latency_frames`
  is `latency_outputs`, the hop and the kernel's lead in output frames, a fraction where the kernel is
  delayed; `outputs_held` is what a flush still owes. A track keeps its length: the flush drives silence
  until `outputs_of(frames)` have left.
- **A block kernel stops at its reach and its window is designed.** `Design::Even` samples
  `WindowedSinc` (`EVEN_POINTS_OVER_THE_BAND`, 8) and keeps the real part, halving the evaluations by symmetry;
  `Design::Turned` does it for a shaped phase. A time-limited kernel has nothing to wrap round a block, so
  what rejection is left is the jump at the band edge, a stopband ripple deep, whose tail wraps some way under
  it: 900 taps of Kaiser reject what 1 092 of a flat top in frequency did (the flat top's tail wrapped, and an
  equal-ripple tail at the band edge adds coherently: constraining a kernel's far taps is the wrong objective).
  **The windows are even Legendre series, `BALANCED_WINDOW`, `HIGH_WINDOW` and `VERY_HIGH_WINDOW`**, printed to the bit by
  `dsp-lab/design_window.py`: the deepest ripple a kernel of this reach and transition can meet while its
  level falls in a straight line in decibels from −120 dB at a chosen tap to the far end. The straight line
  is not decoration: an envelope free to sit just under −120 dB games the ringing figure. A Kaiser only
  trades rejection for ringing at 8.4 dB to 0.4 ms a unit of β; removing its pedestal, whatever the order, buys nothing.
  `half_taps` is the reach, `kaiser_beta / (pi * half_taps)` the transition's width in cycles a sample, and
  each preset's `cutoff` ends it on Nyquist (`the_preset_cutoffs_end_their_transitions_on_nyquist`), so
  `kaiser_beta` means width alone where `window` is not empty; `rejects_db` is its depth, for the log floor and the interpolator.
  Very high's 380 Hz (at a 44.1 kHz band) puts its −0.1 dB point a hair past VHQ steep's, High's 1 880 Hz past VHQ's and
  Balanced's 1 890 Hz past HQ's, each ringing for less than the recipe it answers
  (`each_level_rings_for_less_than_the_sox_recipe_it_answers`). **A series needs terms enough for its reach**:
  High's 13 could use no more than 170 taps, and 22 at 220 ripple 29 dB deeper with the −120 dB tap moved in
  from 108 to 100 (Balanced 16 at 140 for 10 at 110); Very high's 25 are enough, 44 giving the same ripple.
  The designer holds the envelope's far end 6 dB under its start, since a ripple shallower than −150 dB let
  the line run level or rise, which rings longer going up; a window is chosen on every pair's ringing and
  pre-echo, never 44.1 to 48 kHz's alone (`--candidates`, `build.md`).
- **A block's size is searched, not fixed, against what `rustfft` costs** (`Blocks::fitting`, `transform_weight`): every
  even 7-smooth count of units up to `LONGEST_TRANSFORM` whose hop fits within `hop_at_most_seconds`, the least weight a sample
  wins. A transform is `N log N` plus what was measured: two stages of drag for `5³` in its length
  (`SLOW_FIVES_DRAG_STAGES`), one and a half for one factor of two, one past 8 192 points. Nearly all of a
  block's time is its two transforms. The hop allowed is `SincParams::hop_taps` under 2:1 and `steep_hop_taps` from it
  (`STEEP_FROM_RATIO`), capped at `SPECTRAL_HOP_SECONDS_AT_MOST` (0.4): a longer hop costs less and waits longer,
  which a player's ring never hears, and each level's pair was chosen from a sweep of cost against latency
  (`docs/RESAMPLING.md`): Very high's steep hop is long because 2:1 was its last row behind SoXR, and the cost
  stops falling at about that length. The cycle a once-rounded overlap frees under 2:1 went to latency at High
  (twelve cycles, a hop of nine, 35 ms for 46.67 at the same cost) and to work at Very high (forty, a hop of 23
  for 22, 5 % cheaper for half a millisecond). A shaped phase takes its level's hops, so its latency is what
  the search finds under them.
- **An own FFT was measured and is not worth it**: a split-complex Stockham over `pulp` reached 0.73 to 1.06 times `rustfft`'s time natively and 0.87 to 1.15 on `x86-64-v3` (`docs/RESAMPLING.md`). Its one lesson: planes laid at one page offset put every stream of a radix-4 pass in one L1 set at a power-of-two length.
- **There is no halving stage before or after the block, on purpose**: a half-band FIR taking 4:1 and beyond down an octave first (or a doubling after, going up) was built and measured, and the block absorbs a doubled input rate for less than the half-band costs. At Very high 192 to 48 kHz the shorter forward transform saved about 240 µs a second and the 20 tap pairs its rejection needs (60 dB under the level's stopband, what keeps the worst landing under 20 kHz) cost about 350, 24 % dearer, 11 % with every load aligned; High was level at best, Balanced 5 to 9 % cheaper at best (`docs/RESAMPLING.md`). A half-band cannot reach 2:1 at all. Its one lesson: a stage ahead of the block must hand it the lead and tail of its own response (output before the first input frame and after the last), or the edges are a hundredth off.
- **What a resampler holds is its `latency_frames`, set by the ratio more than the level.**
  Measured at the linear phase, in milliseconds of output: 44.1 to 48 kHz either way holds about 1
  at Low latency, 17 at Balanced, 35 at High and 104 at Very high (4 986 frames at 48 kHz). A steep
  ratio (2:1 and past, `STEEP_FROM_RATIO`) takes the steep hop and holds far more where 44.1 or
  48 kHz is one side (44.1 to 88.2, 96 or 176.4 kHz, 192 or 96 to 48 kHz): 30 to 38 at Balanced, 35
  to 69 at High and 348 to 384 at Very high; between two high rates (88.2 to 176.4, 96 to 192 kHz)
  it is about half that. The worst case is Very high at 44.1 kHz doubled or quadrupled under the
  intermediate phase, 393 ms; the minimum phase holds a little less (74 ms at 44.1 to 48 kHz, 360
  doubled). A chain behind such a resampler holds that much of the leaving row at a turn.
- **A ratio with a prime past 7 in it cannot be cut into blocks** (44.1 kHz onto 47.993 kHz would need
  a block of a second; every rate a device offers is 7-smooth, `every_rate_pair_is_tabulated_or_converted_in_blocks_at_every_quality`).
  There the same spectral stage runs to `R1`, twice the input rate unless the output is at most half of
  it, and the polyphase engine interpolates on with `interpolator_for(params)`: cutoff at `R1`'s
  Nyquist, passing half of it and stopping from one and a half, `INTERPOLATOR_UNDER_THE_STOPBAND_DB`
  (60) under the level's `rejects_db` and always linear phase. The stage is primed with what the
  interpolator's `behind` reads and the output keeps its alignment and length. **The interpolator's
  step may pass its whole reach**: Balanced's is 14 taps a side, so from about 29:1 down one output's
  read lands past what the history holds, and `compact` drops no more than is filled.
- **Every rate pair is driven with audio.** The grid
  (`every_rate_pair_is_tabulated_or_converted_in_blocks_at_every_quality`) refuses any `Err` but
  `RatioOutOfRange` past 32:1, and
  `every_rate_pair_turns_audio_into_finite_frames_a_track_long_whatever_the_blocks_and_a_reset` is a
  property test over the pair (device rates, any rate, and steep pairs a hair either side of 32:1),
  level, phase, channels, a turn of block sizes from 1 to 4 096, the track's length and a reset after
  part of a track or its flush: every sample finite, exactly `outputs_of`'s frames, the same within
  1e-9 as one block and bit for bit after the reset. It runs `PAIRS_TRIED` (256) cases from
  `PAIRS_SEED`, so a run is repeatable and finds the compaction above with it undone;
  `PROPTEST_CASES` and `PROPTEST_RNG_SEED` widen it into a longer or another sweep.
- **The oracle shares no code with the block path.** `analytic_tap` writes the kernel with its own Legendre
  recurrence and Bessel series, `dc_of_a_block_kernel` gives it the block's one DC gain, and
  `every_frame_is_the_exact_windowed_sinc_normalised_at_its_instant` holds every frame of a direct
  convolution over it against the block route: within 2e-7 at Balanced, 2e-10 at High and 3e-11 at Very high,
  each the level's own ripple, since the direct sum keeps the faint images the block path drops; Low latency within 1e-12.
  `docs/RESAMPLING.md` measures all of it against SoXR.
- **A float sample is made finite once, where it enters the chain.** `SampleData::widen_into` turns a
  NaN or an infinity of an `F32` buffer into 0.0 (`finite_or_silent`); a float source of 64 bits
  reaches it as `F32` too, since the decoder copies it out as one. Every source sample reaching the
  chain passes it (`Engine::convert`, the recall, the listening test's level match), so the block
  resampler, which packs a stereo pair into one complex lane and transforms a whole window at once,
  and the convolver, whose response reaches back 10 s, never spread one bad sample over a block of
  both channels
  (`a_nan_or_an_infinity_widens_to_silence_and_its_neighbours_keep_their_values`,
  `one_non_finite_float_sample_leaves_every_resampled_frame_heard_in_both_channels`,
  `one_non_finite_float_sample_leaves_every_convolved_frame_heard_in_both_channels`). The
  equaliser's `usable` and the dither's `in_range` stay: they keep a denormal tail, an unstable
  section's blow-up and an over out of what the stages make themselves.
- **Dither: flat or shaped path, f64; the plan's curve picks.** `Dither::prepare` resolves
  `NoiseShaping::at` the output rate once; `None` requantises with no error history and allocates
  none. Worked in target-grid steps in f64 (f32 rounded the noise near full scale). Output clamps to
  `[-1, 1 - step]`; fed-back error is taken before the clamp, and one not finite or past what the
  dither can make feeds back as nothing. A new `NoiseShaping` curve must say which path it takes.
  Lipshitz = E-weighted 44.1 kHz fit, resolved to flat except at 44.1 and 48 kHz; `Threshold` designs
  an order-12 error-feedback filter for the rate it runs at from Terhardt's (1979) threshold in quiet
  (minimum phase by construction) and is the `EngineConfig` default. `plan_for` stores the surviving
  curve in `OutputPlan::shaping`; `resonate explain` prints it.
- **Digital silence held a moment is handed on as digital silence:** dithered, a gap reached a 16-bit
  device as shaped hiss a DAC's silence detection never sees. Once every channel has read zero (or
  under `SILENCE_FLOOR`, where an equaliser tail rings) for `SILENT_FOR_BEFORE_MUTING_SECONDS`, the
  stage writes zeros and clears its error history. A fade is never silence.
- **`OutputMode` says what the plan does to the signal; a shorter word is not a resample.** Decided
  in `plan_for`, drawn as the chip on the playback bar and inspector: `BitPerfect` (stream = source's
  triple), `Repacked` (target holds every source value losslessly, container wider), `Dithered` (rate
  and channel map the source's, word shorter, dither covering it), `Converted` for all else (incl.
  narrowing with dither off). Stream request `no_convert` = `mode != Converted`. `dithers` resolves
  before the mode, so a narrowing with dither off (a truncation) carries no name saying it was
  covered.
- **Channel layout is negotiated like rate and format; one matrix is the whole downmix.**
  `plan_output` asks `SinkInfo::best_spec_for` for rate, format and layout together: the plan never
  names a triple the sink did not advertise
  (`every_spec_the_chooser_names_is_one_the_sink_advertised`). Fit is lexicographic: rate, channels,
  format. `Remix` runs first, so resampler and dither cost the sink's channels. Matrix from
  `ChannelPosition`: a channel the target has is copied at unity; lacking: folded into nearest
  neighbours at -3 dB (`MINUS_3_DB`); LFE dropped, not folded; an unfed target channel is silent.
  Routing is by position, never index (a `Placed` layout as much as a named one), except where
  positions are unknown (`ChannelLayout::Discrete` either side): channel *i* to output *i* mod the output count at the one gain
  `1 / ceil(inputs / outputs)` (`in_turn`). Each row sums to at most one gain: no downmix clips a
  full-scale source.
  **The listener may fold before the device is asked** (`channels`: `ChannelFold`'s `Source`,
  `Stereo` or `Mono`, `EngineConfig::channel_fold`, a setup's to keep per output, `eq.md`). `Source`, the
  default, is the behaviour above. A fold narrows only a source wider than it (`ChannelFold::folds`):
  `plan_output` asks `best_spec_for` with the folded layout in place of the source's, so the plan
  still names only what the sink advertised, and `plan_for` remixes through it
  (a `Remixing` naming the layout `folded` through, `Remix::through`, the product of the two matrices, so it never
  clips either). A sink taking the folded layout gets the plain matrix; one offering only wider
  layouts gets the fold placed by position (a pair in its fronts; mono in its centre, or at -3 dB
  into a pair where it has none), every other channel silent (`a_stereo_fold_on_a_sink_offering_only_surround_plays_the_pair_into_its_fronts`,
  `a_folding_plan_names_only_a_spec_the_sink_advertised`). A fold that narrows holds DoP off
  (`dop_survives`). `Command::SetChannelFold` is `Within::EveryZone` and rebinds through
  `rebind_where_the_plan_moves(ReadBy::PlanAlone)`, which reopens where the stream's layout moves
  (`a_fold_to_stereo_moves_a_surround_sink_onto_its_stereo_stream_and_back`); `explain` names the
  layout folded through (`5.1 -> stereo -> 5.1`).
  **No decoded stream carries downmix coefficients a reader could take**, so the matrix never
  reads one: FLAC, ALAC, WAVE, AIFF, CAF, DSF and DSDIFF, WavPack, Monkey's Audio and Matroska name
  a layout and nothing more; Vorbis and Opus family 0 and 1 (Vorbis order, a mapping table, no
  coefficients) likewise, Opus's only gain being the header's output gain; MP3 is stereo (no MPEG-2
  multichannel extension); AC-3, E-AC-3 and DTS (`cmixlev`, `surmixlev`) are not decoded; MP4's
  `dmix` box is written by no encoder for a codec decoded here. AAC's PCE `matrix_mixdown_idx` and
  `pseudo_surround` are the one real source, and symphonia's AAC decoder refuses a PCE and more
  than two channels, so none arrives; a reader waits on symphonia (`BLOCKED.md`).
- **The chain is f64 from decoded word to sink word.** `Processor::process`/`flush` take `f64`
  slices; the engine widens exactly into `Output::widened` and narrows once, into the sink's word, in
  `Output::stage` (an f32 carrier's 24-bit mantissa lost a 32-bit integer source's low byte).
  `build_chain` still names the carrier `SampleFormat::F32` (stages read only rate and channels).
- **Lossy restoration: spectral stage for MP3, AAC, Vorbis alone; off unless asked** (`Restoration`
  `Off`/`Repair`/`Extend`, `restore-lossy`; `LossySources` settings group has the `EXPERIMENTAL`
  badge). `Restore` is pushed after remix, before the resampler, at the source rate where the encoder
  cut. `Decoded` carries the source's `Tuning` (engine `tuning_of` names the lossy codecs, not
  `is_lossless`, which calls `Unknown` lossy too), the lowpass wall, off `TrackHints`, else found
  as the music plays, and the encoder's declared lowpass (`declared_lowpass`, below). Lossless sources never get it; one that does makes the plan `Converted`.
  **Repair** lifts the droop under the wall, fills holes with noise; **Extend** also rebuilds the
  wall to 97 % of Nyquist, never louder than 3 dB under its source. The reshaping runs on a
  1 024-frame window (at 48 kHz) a quarter hop apart. **Holes are found a hop at a time, not a
  window:** each newest hop is a *slice* read through its own Hann FFT against the median of the
  last `HOLE_MEMORY_SLICES` slices per bin; a run of `HOLE_RUN_HZ` or wider, `deeper_than_db` under
  that median bin by bin and `A_RUN_DEEPER_THAN_ITS_BINS_DB` more summed, within
  `HOLES_WITHIN_DB_OF_THE_LOUDEST` of the loudest bin, while the slice as a whole holds and the run
  stands alone, is hollow. **A run stands alone where the bins beside it held**
  (`stands_alone`, both readers): a coder zeroes whole scale-factor bands and leaves their
  neighbours, where a gate, a strike's tail or a burst of noise takes them down with it, so the
  `NEIGHBOUR_BINS` under the run or those over it must be within `a_neighbour_holds_within_db`
  (10 dB for MP3, 6 for AAC and Vorbis) of their steady level
  (`a_band_that_dips_with_what_lies_beside_it_is_the_musics_own_and_left_alone`). **Where the
  encoder declares a lowpass of `BITS_TO_SPARE_FROM_A_DECLARED_HZ` (18 kHz) or more**, a run whose
  steady level is within `under_the_loudest_db` of the loudest bin (12 dB; 16 for Vorbis) is the
  music's too: an encoder short of bits does zero a loud band, one with bits to spare does not
  (`a_band_among_the_loudest_is_a_hole_only_where_the_encoder_was_short_of_bits`). **A hollow slice is filled only once its band is heard again:** it stays a
  `Hole::Candidate`, its marked bins kept with the steady level they were marked against
  (`hollow_levels`), until the newest slice holds those bins back within `HOLE_RETURNS_WITHIN_DB`
  (10 dB) of that level (`confirm_holes`); it is then `Fresh`, laid into this window and into the
  earlier windows' share of the overlap-add buffer (`fill_a_slice`'s `window`), and `Confirmed`.
  The level is the one marked, never the median read later, since a median sinking after a band
  ends would read the absence as its return. A candidate that reaches the oldest slice the window
  holds unheard goes out unfilled, so a note ending, a decay or silence is not filled
  (`a_band_that_ends_and_never_comes_back_is_not_filled`), and a hole longer than the window
  (four slices) is filled only in the slices still held when its band returns
  (`a_band_zeroed_for_longer_than_the_window_is_filled_where_it_comes_back`): filling those alone
  brought LAME's encodes nearer their originals than leaving the whole hole. The fill is noise at
  the marked level less `filled_below_db`, synthesised per hollow
  slice and laid only over that slice (the window's own output is untouched), reaching half a
  slice into a neighbour that is not filled and crossfading into one that is, so a hole as short as
  two slices (an MP3 granule) is filled where it falls, not smeared across the window. A dropout an
  encoder smeared shallower than the tuning's depth (ffmpeg's AAC around a granule-long gap) is
  left alone. **A hole shorter than two slices (down to an AAC short block, half a slice) is found
  by a second reader over a window of half a slice at `STRIDES_A_HOP` (eight) strides a hop**, so
  a hole at any offset falls within a few frames of a window's edge: against the median of the
  last `SHORT_MEMORY_STRIDES` windows (refreshed every `SHORT_STEADY_REFRESHED_EVERY_STRIDES`
  strides), `hollow_runs` (the one reader of both) wants a run of `SHORT_HOLE_RUN_HZ`, within
  `SHORT_HOLES_WITHIN_DB_OF_THE_LOUDEST` of the loudest bin (a short Hann window's sidelobes
  make the slice reader's sixty a source of false runs beside a tonal band) and while the window
  as a whole holds to `SHORT_HOLES_ONLY_WHILE_THE_WINDOW_HOLDS_DB`. **A candidate is filled only
  once the band is heard again:** the window starting where the candidate's ends, read a hop
  later, must have the marked bins back within `SHORT_HOLE_RETURNS_WITHIN_DB` of the steady level
  (`Hole::Candidate` becomes `Fresh`, else `Clear`), which rules out a note ending, a decay or
  silence, none of which returns. The fill is a sine-windowed noise cell of the window's length laid into the output as
  the slice fill is; a freshly confirmed cell is also laid into the three earlier windows' share
  of the overlap-add buffer, so it is not a hop short, and a cell in a slice the slice reader has
  marked (a candidate or a fill) is skipped. Neither reader fills steady material, white noise or a strike
  (`steady_material_is_left_exactly_as_it_came`,
  `silence_and_a_strike_one_short_block_long_are_not_taken_for_holes`).
  **An unstudied track is extended from its first quarter second:** the long-term
  spectrum is a running mean until it has heard `LONG_TERM_SECONDS`, the wall is looked for every
  `LOOK_FOR_A_WALL_EVERY_SECONDS` from `LOOK_FOR_A_WALL_AFTER_SECONDS` and held provisionally,
  locking at `WALL_LOCKS_AFTER_SECONDS`. **Both running spectra read a window only once it is
  whole** (`whole_windows_heard`, the hops after `HOPS_BEFORE_A_WINDOW_IS_WHOLE`): a chain's first
  windows reach back into its zeroed history, and the step from those zeros into the music is in
  no song, wherever the chain began; read, its splatter over the wall would move the wall found at
  lock by a band or more, which the hysteresis below then keeps, so the level the stage settles at
  would follow the frame its chain was built at. Steady tones settle at one wall and one level from any start
  (`the_level_an_extension_settles_at_is_the_same_wherever_its_chain_begins`, five starts on and
  off the hop grid within `SETTLED_LEVELS_AGREE_WITHIN_DB`, 0.002 dB, a tenth of what a listening
  test's arms are heard matched within), which a listening test's level match rests on (`eq.md`).
  Everything the wall drives (droop lift and patch) is scaled
  by a *presence* walked over `RESTORATION_FADES_OVER_SECONDS`, so the extension fades in rather
  than stepping; a wall moving past `WALL_MOVES_PAST_HZ` fades out, moves, fades back in. A studied
  wall starts present. **The wall is followed past its lock:** a second running spectrum
  (`recent`, `RECENT_SECONDS`) is read for a wall every `LOOK_FOR_A_WALL_EVERY_SECONDS`, and one
  past `WALL_MOVES_PAST_HZ` of the held wall that the last `WALL_FOLLOWED_AFTER_LOOKS` looks
  agree on (`follow_the_wall`; one look disagreeing, or none found, starts the count again) takes
  the same fade-out, move and fade-in. **What was learnt belongs to the row it was learnt from:**
  rows of one codec unstudied plan alike (`wall: None`), so a gapless turn keeps the chain, and
  `hand_on_to` has every stage forget the source it heard (`Chain::forget_the_source_heard`;
  `Restore` drops both running spectra, the wall, its lock, the look count and the presence, and
  starts again from the studied wall where the row has one) as the entering row's first frame
  enters, so a 128 kbit/s row after a 320 kbit/s one is read for its own wall from its first
  quarter second rather than extended from the last row's until the follow agrees
  (`a_row_heard_on_without_a_gap_under_restoration_finds_its_own_wall_rather_than_the_last_rows`,
  `a_wall_learnt_from_one_source_is_forgotten_for_the_next_and_a_studied_one_kept`). The windows
  it overlaps and adds are left alone, so the turn stays gapless; but where the turn falls inside a
  hop, the first window read after it still holds the leaving row's last frames, so it waits one hop
  more before its running spectra read a window (`hops_before_a_window_is_whole`): noted at a
  running mean's full weight, that one window's band above the entering row's wall kept the wall
  from being found for seconds
  (`the_next_source_is_read_for_its_wall_without_the_window_that_still_held_the_last`). The short memory finds a wall that rose within a fraction
  of a second and one that fell after seconds (thirty decibels at a half-second time constant), and
  a dip that comes back within the count, or fades the high frequencies by less than a cliff, is
  never followed (`a_wall_that_moves_up_late_in_a_song_is_followed_without_a_step`,
  `a_wall_that_moves_down_late_in_a_song_is_followed_without_a_step`,
  `a_steady_wall_with_the_high_frequencies_gone_for_a_moment_is_not_moved`). The patch is taken
  from the music itself, so an input band that ends takes the extension built from it with it; only
  the stage's own move is faded. `resonate-dsp`'s `restoration` test runs ffmpeg's MP3, AAC and
  Vorbis encodes through it at several bitrates each, built from synthetic music (notes,
  strikes), and a transient-rich AAC encode at 32 kbit/s whose short-block holes it must fill;
  it skips without ffmpeg.
  **Real music holds the thresholds:** `corpus::real_music_is_restored_where_its_encoder_cut_and_nowhere_else`
  reads the folder `RESONATE_DSP_RESTORATION_CORPUS` names (written by `dsp-lab`'s
  `restoration_corpus.py`, `build.md`; unset, it skips, and no corpus audio is committed). Each
  encode is decoded by ffmpeg at its own rate (LAME takes 96 kbit/s to 32 kHz), aligned to its
  original by cross-correlation and run through `Extend`. The encoder's cut is where the encode
  falls 20 dB under the original up to the original's last audible band; a hole is a 128-frame,
  1 kHz cell 20 dB under the encode's own median over about 0.2 s where the original held to its
  own. It prints a table per encoder and setting and holds what the corpus showed: every row
  kept whole, every setting brought nearer its originals in log-spectral distance, a wall found in
  three quarters of the encodes where the setting cut under most of the corpus's music, within
  300 Hz of the cut in the median and its extension under the original, no more than a tenth of
  a setting's fills within 10 dB of a band it kept, and a lossless original read as lossy rarely
  given a wall or a fill (the median original no more than 800 cells a minute); both tables are
  printed before anything is asserted. Measured on 26 excerpts across genres, each at 19
  settings (LAME CBR 96 to 320 and V0, V2, V5; ffmpeg's AAC 64 to 256 kbit/s; FAAC at 64, 128 and
  its default; libvorbis q0, q3, q6, q9): where the encoder cut below the music's top, the wall
  is found in 86 to 96 % of the encodes, within 130 Hz in the median, and the extension sits 7
  to 17 dB under what the original held there. **Two thresholds moved for it.** The cliff a wall
  needs (`A_CLIFF_ANYWHERE`) is 27 dB: ffmpeg's AAC at 64 and 96 kbit/s codes the kilohertz under its cut
  only in part and leaves a floor some 50 dB under the original past it, so at 30 dB its wall
  took a median 4.8 s to be found, and three of 26 never were
  (`a_wall_less_than_thirty_decibels_over_the_encoder_floor_is_found_within_a_second`); a
  lossless original then shows a wall of its own in 3 of 26 rather than 2. AAC's lowest
  plausible wall is 11 kHz, as MP3's: FAAC at 64 kbit/s cuts at 11.8 kHz, so it was found in 2 of
  22 encodes (`a_wall_an_aac_encoder_set_under_thirteen_kilohertz_is_found`). **The rest were
  confirmed.** The follower (eight looks, half a second of memory, 300 Hz) moved 41 times in 494
  encodes whose lowpass never moves, 31 of them toward the cut; four or twelve looks, a second of
  memory or 500 Hz left the time a wall is held off the cut as it was, adding moves away or
  removing moves toward. The short-hole reader's thresholds, each moved alone (a run of 600 or
  1 500 Hz, 30 or 50 dB of the loudest, the window holding to 6 or 18 dB, a return within 6 or
  14 dB, a hole 6 dB deeper or 4 shallower), traded the holes it fills against what it fills in a
  lossless original in proportion or lost both: alone it fills 28 to 37 % of the AAC encoders'
  holes and a tenth of LAME's (granule-long, the slice reader's), and 20 to 190 cells a minute
  of a lossless original. **The slice reader's return was measured on 25 excerpts** (the twelve
  above and thirteen more): it took the fills of a lossless original from 6 606, 6 290 and 10 523
  a minute (read as MP3, AAC, Vorbis) to 3 181, 2 374 and 4 894, the median original's from 906,
  279 and 1 491 to 384, 36 and 687, and fills within 10 dB of a band the encoder kept from 1.5 to
  27 % of a setting's fills to 1.4 to 19 %; the holes filled rose for ffmpeg's AAC (31 to 42 %
  before, 33 to 44 % after) and fell 1 to 3 points for FAAC, 2 to 6 for libvorbis and 6 to 12 for
  LAME (its holes outlast the window most). The table's *fills where kept* hardly moves and is not the
  measure of a false fill: a fill reaches half a slice past its hole and a hole narrower than the
  1 kHz cell is not counted as one, so a fill around a true hole reads as kept; a lossless
  original's fills and the loud ones over a kept band are what the test holds
  (`LOSSLESS_FILLS_A_MINUTE_IN_MOST_AT_MOST`, `FILLED_LOUDLY_WHERE_KEPT_AT_MOST`, both failed
  before the return). **Gated noise is told by its neighbours:** it
  dips 20 to 28 dB in a band and comes back as a codec's hole does, and neither how deep nor how
  often it dips tells the two apart, but its neighbours dip too. Over 22 excerpts (17 Creative
  Commons tracks of 14 genres, five of one artist's) the bins under a hole lay a median 1 dB under
  their steady level in the encodes and 10 to 15 dB under in what the lossless originals had
  filled. With `stands_alone` and the loud bands' limit every setting comes back nearer its originals
  (ffmpeg's AAC at 256 kbit/s and libvorbis q9 did not), fills within 10 dB of a band the encoder kept
  went from 5.6 to 30.6 % of a setting's fills to 4.6 to 9.7 %, and a lossless original's fills from
  2 340 to 5 956 a minute to 465 to 1 485, for 11 % of the decibels gained; 21 excerpts taken from
  elsewhere in the tracks and never tuned on read the same (5.6 to 28.7 % to 3.5 to 8.5 %, fills
  down 75 to 93 %, 12 % of the gain). Demanding it of a song only once most of its runs failed it
  gained nothing over demanding it always. **A
  wall well under the encoder's declared lowpass is the master's own and left alone.** Four
  excerpts are mastered with a lowpass of their own (at 17.1, 17.6 and 20.1 kHz, each a wall in
  the lossless original too, and one at 16.7 kHz into a noise floor 30 dB down that an encoder's
  partial coding deepens past `A_CLIFF_ANYWHERE`); an encoder whose own lowpass lies above shows the same
  cliff, and in the stage's running spectrum the two are one cliff to a flat floor, so nothing
  the stage hears tells them apart. The encoder says where it cut: the codec reads it as
  `MediaInfo::declared_lowpass` (`declared.rs`'s `encoders_lowpass`, through core's `Encoder`,
  since the DSP corpus test may not reach the codec), `Decoded` carries it and `RestoreConfig`'s
  `declared` hands it to the stage beside the studied wall; nothing stores it. It is read only
  where the encoder is named, never guessed: **LAME** writes its lowpass in its tag (the byte after
  the revision, in hundreds of hertz, `mpa.rs`'s `lame_tag`; ffmpeg's `libmp3lame` writes 0, which
  names none). **ffmpeg's AAC** is named by the muxer's `Lavf` in the MP4's tool tag and its
  average bitrate in the `esds` descriptor (`boxes.rs`' `average_bitrate`): releases 57.25 to
  63.1 (ffmpeg 3.0 to 9.0, `TWO_LOOP_RELEASES`) cut at AAC_CUTOFF_FROM_BITRATE of the bits a
  channel taken 15 % wider (`EXTENSIONS_COMPENSATED`), as the coder itself does, and
  63.16 to 63.21 (9.1 on, up to master's current minor, `NOISE_TO_MASK_LADDER`) at the NMR coder's
  bandwidth ladder (14 to 22 kHz from 24 to 192 kbit/s a channel, the formula 15 % wider under it,
  never under 8 kHz); the development snapshots between, and anything later, use other ladders and
  are left unnamed. **FAAC** is named by `FAAC` and its version in the MP4's tool tag and its
  `esds` average bitrate (`FaacLadder`): 1.29.9 to 1.40 (`Ratio`: 0.42 of rate times bits a channel
  over 50 kbit/s, capped at 18 kHz), 1.50 to 2.1 (`Piecewise`: 4 to 20 kHz across 0 to 128 kbit/s a
  channel) and 2.2 (`Ceiling`: 9.25 to 18.75 kHz across 8 to 48 kbit/s a channel), clamped to 100 Hz
  and Nyquist; VBR runs at or above each ladder's ABR cut and FAAC snaps upward to scalefactor band
  edges, so the ABR formula never overstates the encoder's wall, while releases before 1.29.9 or
  past 2.2 name none. **libvorbis** is named by its vendor string (`Xiph.Org libVorbis I ` dated
  from 1.1's 20040629, when setup_44.h's rate mapping and psych_44.h's
  lowpass table took the values used since) or ffmpeg's ENCODER tag naming it
  (`ogg.rs`' `vorbis_vendor`); the nominal bitrate a channel is interpolated along those rates to
  the lowpass, stereo at 40 to 50 kHz only, the one template measured, a q6 or higher reading
  past 20 kHz to Nyquist. **libopus** is named by its `OpusTags` vendor string (`libopus 1.x`,
  `ogg.rs`' `opus_comment`, whose `audio_from` skips continued header pages so cover art never
  inflates the rate) or ffmpeg's ENCODER tag naming `libopus`, with the average bitrate of the Ogg
  audio pages (`opus_average_bitrate`), for mono and stereo only (`LibopusLadder`): 1.0 (`OneZero`),
  1.1 (`OneOne`), 1.2 (`OneTwo`) and 1.3 to 1.6 (`OneThree`, and ffmpeg's `libopus`), stepping
  between Opus's fixed 48 kHz bands (NB 4 kHz, MB 6, WB 8, SWB 12, FB 20 kHz); releases outside
  1.0 to 1.6, multichannel streams and ffmpeg's own `opus` encoder name none. Apple's AAC or
  anything else names none. **A wall found
  further under the declared lowpass than its encoder ever cuts is the master's**
  (`is_the_masters_own_lowpass`, `wall_under_the_declared_lowpass_hz`: 600 Hz for MP3, 200 for
  AAC, 300 for Vorbis): it is kept as `masters_top`, which bounds the
  hole readers as a wall would (`top_of_the_music`), so nothing over the master's top is read as
  a hole or rebuilt, and it still locks the look so the follower reads on; the follower never
  moves to one, and a studied wall that is one is not taken. The margins were measured
  over some 1 500 encodes against the originals: an AAC encoder snaps its cut up to a band edge, so
  neither of ffmpeg's coders nor FAAC cuts under the declared lowpass at all; libvorbis's walls sit up to
  146 Hz under it and LAME's up to about 520, but for those at the unscaled band below
  (`a_master_close_under_a_declared_lowpass_is_told_apart_by_how_low_its_encoder_cuts`). **MPEG-1 Layer III's
  last band carries no scale factor** and LAME drops it frame by frame, so a wall within
  `AN_UNSCALED_BANDS_WALL_WITHIN_HZ` of where it begins (`MPEG_ONE_UNSCALED_BAND_FROM_LINE`:
  line 418 of 576 at 44.1 kHz, about 16 kHz) is the encoder's under any declared lowpass
  (`a_wall_well_under_the_encoders_declared_lowpass_is_the_masters_and_left_alone`,
  `a_wall_at_the_encoders_declared_lowpass_is_still_found`,
  `an_mp3_wall_where_the_unscaled_band_begins_is_the_encoders_under_any_lowpass`,
  `a_studied_wall_well_under_the_declared_lowpass_is_not_taken`). On the 26 excerpts and 475
  encodes (LAME 4.0, ffmpeg 9.1, FAAC 2.1.0) the walls and extensions where
  the encoder kept the top went: LAME V0 from 1 found where cut and 3 where kept, its extension
  12.8 dB over the original, to none; libvorbis q6 from 3 and 6 to none, q9 from 3 and 2 to none
  (its sum over the corpus from 965 dB a minute further from the originals to 152 nearer);
  ffmpeg's AAC at 256 kbit/s from an extension 25.7 dB over to 12.0, one wall where kept rather
  than two. The cut settings kept their walls within 65 Hz in the median; LAME's 192 kbit/s
  finds 19 of 24 rather than 22, 320 kbit/s 19 of 23 rather than 21, V2 20 of 23 rather than 22
  and V5 22 of 24 rather than 23, and each lost wall at 192 kbit/s is a master's (at 17.2 to
  17.4 kHz under a declared 18.6, its extension up to 24 dB over the original), so the table's
  *nearer* and *loud where kept* for those settings, measured under the lower of the wall found
  and the cut, now take in bands the stage used to cut away. Still left: libvorbis and LAME's
  VBR cut far under their declared lowpass on some songs (V5 at 13.8 kHz under 17, q6 at 18.9 and
  19.1 kHz under 22), walls now taken for a master's and left unrestored, since neither how far
  the band over the wall rises from moment to moment, how the edge spreads from one loud slice to the next nor
  the share of loud slices that hold the cliff keeps the two apart; and a master within 600 Hz of
  LAME's lowpass (one at 20.06 kHz under 320 kbit/s' 20.5) is still found, being where LAME's own
  walls lie. Two other cues for gated noise were measured and left out: skipping a band that dipped two
  or three times before within the slice memory took a tenth of LAME's true fills and left the
  synthesised gates' as they were, and a run 6 dB deeper lost true and false fills in proportion.
  **A faint wall is taken where the encoder declared
  one:** where the music has all but faded at the cut no plain cliff shows, so where none is found
  anywhere a drop of 20 dB, under music up to 60 dB below the reference, is enough from 200 Hz
  under the declared lowpass to 1 000 over it, AAC's snapping up included
  (`A_CLIFF_WHERE_THE_ENCODER_DECLARED_ONE`). The plain cliff is looked for first, since the
  easier one alone reads a plain wall a band or two high and blurs the margin a master's is told by.
  Over 21 excerpts it was not tuned on LAME at 192 kbit/s went from 15 walls found to 20 of 21 and
  most other settings gained one to three, none where the encoder kept the top; 15 dB found one
  there (`a_faint_wall_is_taken_where_the_encoder_declared_it_and_nowhere_else`).
  **The corpus test counts nothing under a sixteen-bit step's own noise**
  (`UNDER_A_SIXTEEN_BIT_STEPS_OWN_NOISE_DB`): a second of digital silence once read as a fill in
  every cell of it, nothing added being within 30 dB of nothing heard, which was more than half of
  what *loud where kept* showed. It prints a row an original too, which is what names the excerpt
  a setting fails for.
  **The corpus test reads a band as gone where the encode holds only its own floor** (`wall_cut`):
  under an original whose top falls off, the highest band heard lies within 20 dB of that floor,
  and an encode cut well below it was read as kept
  (`a_cut_under_a_top_that_falls_into_the_encodes_floor_is_read_as_cut`). A manifest row it cannot
  read fails the test rather than being passed over.
- **A `Chain` carries a channel width per stage** (`Remix` changes frame width mid-chain). **One
  flush drains a chain; a flush with less room is refused:** `Chain::max_flush_frames` sums what
  every stage can still hand on and `Chain::flush` answers `Error::OutputTooSmall` for a shorter
  destination. One flush is the whole tail on purpose (a resampler pads half its filter, keeping a
  track exactly its length, in as many pieces as its history has room for, so a block shorter than
  the filter loses nothing; the track ends at the input's last instant, `outputs_of`). A stage's
  `reset` leaves it as `prepare` did, its tail owed again whole (the convolver once flushed nothing
  after one); the lab's `stress` suite holds both for every stage.
- **Clip prevention attenuates where the peak is known; only an unseen over is ridden down.** A
  ReplayGain boost is capped where the declared peak would reach full scale. `AppliedGain`
  (`resonate-core`) pairs gain with the selected peak and owns the arithmetic (DSP stage, `resonate
  info`, inspector cannot disagree). `AppliedGain::heeding` folds a measured true peak beside the
  declared one, keeping the larger (`true-peak` off leaves the declared peak). The per-sample clamp
  survives only where a boost has no peak and no guard follows; with `true-peak` on, `gain_of` sets
  `GainConfig::guarded_after` and overs reach the guard whole. A boost capped at exactly unity
  changes no sample: `AppliedGain::adjusts` false, the track plays bit-perfect.
- **What the catalog studied reaches the player through `Hinting`, beside `StandIn`, not gated on the
  vault.** `resonate-core::TrackHints` (true peak, lowpass wall, measured gain) is core vocabulary;
  `Library::hinting` answers from `track_studies` by the row's path and span; `Unwrapped::open` asks
  once and folds it into the gain in `levelled`. **A track nobody studied is measured where its peak
  would matter** (`true-peak` on, non-DoP sample-packed source, gain in force has no peak and asks
  for a boost or source is float, and the row is a file that seeks and that its provider keeps on this device (`MediaProvider::kept_on_this_device`, asked through `Sources::kept_on_this_device`: local files, the vault and the phones' granted documents, `a_document_kept_on_this_device_is_measured_though_it_names_no_path`): a song played in place from
  a service is never opened a second time for it, a live stream never at all, so the guard alone holds
  its peak, `a_track_played_in_place_from_a_service_is_opened_once_and_its_peak_left_to_the_guard`;
  a song streamed at a listening party is studied by its seat once whole instead, `party.md`): `measure::Measuring` decodes the row whole on a `resonate-peak`
  thread through a `TruePeakMeter`. `Track::peak` is a `Peak` (`Unasked`, `Measuring`,
  `Unmeasurable`) so a row that will not decode to its end is not decoded again per settings change.
  **A peak measured is kept**: the `resonate-peak` thread hands it to `Sources::measured`, which tells
  the `Hinting` (`Hinting::measured`, a no-op by default) before the engine heeds it, so the catalog
  writes off the engine thread and the next open of the row is hinted with it rather than decoded
  again (`a_peak_measured_once_is_kept_and_the_next_play_opens_turned_down_without_measuring_again`):
  the desktop library keeps it in `measured_peaks` (`library.md`), the phones in their document
  catalog's (`mobile.md`), each forgotten when the file moves; a study's own peak outranks it.
- **Samples past full scale are counted where nothing guards them.** With `true-peak` off a plan that
  runs the chain ends it with `Overs` (`resonate-dsp`), a pass-through stage after gain counting
  samples above unity beside the dither that would clamp them; `GainStage` counts its own per-sample
  clamp. `Processor::overs` is the running count, `Chain::overs` their sum, banked per chain in
  `Output::overs_of_retired_chains` so a retune keeps it, and `OutputStatus::overs` is the
  total for the open stream (the inspector's *clamped samples*; a first sample warns once per
  stream). It is plain integer arithmetic on the engine thread: no atomics, no allocation
  (`a_boost_that_reaches_the_clamp_with_true_peak_off_is_counted_and_a_cut_is_not`).
- **True-peak guard: a lookahead gain, not a clipper; touches nothing under the ceiling.** `TruePeak`
  (`resonate-dsp`) is pushed after gain, before dither, wherever `true-peak` is on and the plan
  converts, never on bit-perfect or repacked streams. It reads each frame oversampled by rate (`Sampling::at`: 4x under 96 kHz, 2x under 176.4 kHz,
  none above, where a read is the centre tap alone; about 192 kHz of grid in every case, so the guard's
  worst error on a tone near Nyquist is BS.1770's 0.7 dB, not the meter's tenth); where a phase
  passes -0.1 dBTP it asks for the gain bringing it under, averaged over the lookahead. The quietest
  gain asked is held `frames_held_beside_a_read` (half the lookahead, at most `REACH`) either side
  before the average, which then spans the rest of the lookahead, so the frames nearest a read,
  which carry most of what it reads, are gained no louder than that read asked, at no added
  latency. A read is of ungained frames, so a gain rising on the frames beside it lets the
  interpolated peak out past the ceiling: unheld, a quarter-rate sine 45 degrees off its samples at
  0 dBFS leaves at -0.0995 dBTP and loud noise at -0.05 on the guard's own grid
  (`a_quarter_rate_over_with_its_samples_at_full_scale_leaves_at_the_ceiling`,
  `a_loud_busy_stream_is_held_under_the_ceiling_on_the_guards_own_grid`). What is left is the
  gain's own turning, a few 1e-5 dB on a tone and under 1e-3 dB on noise. A stream
  never passing the ceiling is multiplied by exactly one and comes out bit for bit, only later:
  audio waits `lookahead + 48` (`REACH`) frames, handed on in its flush; `Engine::swap_chain` first
  flushes the running chain's held tail into the ring. The interpolator is 96 taps (every fractional
  phase must pass a tone near Nyquist at its own level inside the 0.1 dB between ceiling and full
  scale; the study's `TruePeakMeter` keeps the 8x grid, as it knows no rate), skipped where nothing can be over
  (`quiet_below` and `bound_of_a_read` via `loudest_that_could_beat`). A loud master's bound passes the
  ceiling on most frames, so a read the bound allows is first weighed by `could_reach`: the middle 32
  taps read exactly in `f32`, plus the bound of the taps past them and what the rounding could hide.
  Only what still could pass is read whole in `f64`, so what leaves the guard is the same to the bit
  the whole read gives at under half its cost. A guard with nothing to ride (`is_at_rest`) only steps
  its rings (`a_guard_that_rested_a_while_rides_the_next_over_as_a_new_one_does`). Hardware FMA (`fused.rs`) is enabled on `aarch64` as well as x86 `fma`, and `GainStage::scaled` copies directly at unity gain without limiting. `Catalog` spawns its `resonate-tags-*` pool lazily on first read, and `publish_tap` skips anchoring while `listening` is false.
- **Pre-amp and an untagged track's gain are part of what ReplayGain asks for; clip prevention weighs
  them.** `Levelling` = a `Trim` each (quantised millibels, so `OutputSettings` keeps `Eq`);
  `resolve_replay_gain` folds them into `AppliedGain`: tagged gain raised by pre-amp keeps its tagged
  peak; no gain declared takes `untagged` with no peak (the one case the per-sample limiter is for).
  **A studied track declaring no gain is levelled by what was measured** (`TrackHints::measured`, a
  `MeasuredGain`: -18 LUFS less integrated loudness; album: duration-weighted energy mean, only where
  every album track is studied, a studied track whose every block was gated out (a pregap, a hidden
  track's spacer, its `loudness` NULL beside a study row) weighing nothing, as BS.1770's gate would
  (`a_silent_track_studied_leaves_its_album_the_gain_the_others_ask_for`)), used by `engine::tagged_or_measured` only where tags carry neither
  gain (the vault strips a delivered row's tags).
- **`ReplayGainMode::Auto` is album gain while an album plays in order, track gain otherwise,
  settled a row at a time.** A row's `AlbumPlace` is read from its tags alone: the MusicBrainz
  release id where two rows both carry one, else the folded album title and album artist, with the
  disc (1 where unnamed), the track number and the total; no album or no number is no place.
  `is_followed_by` is the next number on one disc, or the next disc opened at 1 after the last
  track or numbered on (`the_next_number_on_one_album_follows_and_nothing_else_does`), so a song
  missing from the run ends it there. `kind_of_the_row` answers `GainKind::Album` where the row
  before in play order runs into this one or this one into the row after, and `Track` otherwise,
  shuffled or not. **A row its predecessor runs into takes the predecessor's kind**, so two album
  songs in a row never sit at different kinds whatever the queue became between them, and a row
  handed on to itself keeps its own. The kind is held on the `Track` and no queue edit moves it
  (`a_song_keeps_its_album_gain_when_the_rest_of_the_album_is_taken_away_under_it`). An untagged
  kind takes the other, as the two fixed modes do; `resolve_replay_gain` alone reads `Auto` as
  `Track`, which is what `info` and `explain` say of one file. What was taken is published as
  `StreamDigest::replay_gain_from`.
  - **A neighbour's header is read, never its audio**, on `resonate-album-place` threads (at most
    `PLACES_ASKED_AT_ONCE`), only in this mode; a served song is opened for it too, and a local path
    that is no regular file is not opened. An opening and a hand-on wait at most
    `PLACE_AWAITED_AT_MOST` for the answer, past which the row runs into nothing
    (`a_neighbour_slow_to_say_what_it_is_holds_a_row_back_a_moment_and_no_longer`). The mode chosen
    under a playing song is heard once, when its neighbours have answered.
- **The plan alone judges a gain stage; a converting plan always carries one.** `gain_config`
  answers `None` at full volume under unity gain, but `plan_for` asks for a stage anyway wherever the
  plan resamples, remixes, equalises, convolves or restores (a stage already there makes every
  volume/ReplayGain change a retune, not a shape change). `dop_survives` still reads `gain_config`.
  `Engine::fill` and `Engine::flush` pick byte copy or conversion from `OutputPlan::is_transparent`.
- **Every float reaching an integer word is rounded to nearest, ties to even, saturated (NaN to
  zero); one set of core conversions is the whole of how** (`quantise::f32`; `SampleData::write_f64`
  is what `Output::stage` narrows through to the ring, `write_f32` its narrow twin). A narrowing
  nothing dithers is `OutputPlan::rounds`: non-transparent plan, empty chain, so samples reach
  `write_f64` rather than symphonia's flooring shift or a truncating cast (dead band a step wide
  around zero). Rounding adds a constant making IEEE round the sum to a whole, half to even, instead
  of `round_ties_even` (the `x86-64` baseline has no `roundps`; the addition vectorises on SSE2).

## The sink

- **A sink's formats are re-read when the node says they moved.** A port switch or EDID re-read can
  change a node's formats while the node stays; its `info` event is watched for `PARAMS`, the
  `EnumFormat` entry's `SERIAL` flag flipping per change (`SinkRecord::formats_moved`);
  `SinkChange::Reformatted` has the engine survey afresh. **A running device says its own rate:**
  `SinkInfo::current_rate` = the sink node's `Format` param rate (present only while running; same
  `SERIAL` watch), else `clock.force-rate`, else `clock.rate`.
- **A global leaving the registry takes its proxy with it, whatever it was told first** (a card
  unplugged before its routes were enumerated keeps no proxy/listener until reconnect). **A stream is
  disconnected, then its listener goes, then the stream:** `pw_stream_destroy` frees the hook list
  the listener's `spa_hook_remove` writes into, and a libpipewire before 0.3.72 removes the hook
  without waiting for the data thread, so a `process` running then reads the callback's freed data;
  a stream's `disconnect` waits for the data thread in every version. So an open stream is an
  `Opened` whose `Drop` disconnects it and then takes the listener, never a tuple, and `Close`,
  `StopCapture`, `Shutdown`, the loop's tail, `lose_the_graph` and an open or capture given up on
  only drop it. The listener hears the stream turn `Unconnected` before it goes, which is how the
  order is held (`a_graph_gone_silent_disconnects_its_stream_before_letting_the_listener_go`,
  `a_stream_closed_while_linked_hears_itself_disconnected_and_leaves_the_graph`), and a source is
  never let go while the data thread fills from it
  (`a_client_shut_down_while_the_data_thread_fills_lets_the_source_go_only_once_it_is_out`,
  `a_graph_lost_while_the_data_thread_fills_lets_the_source_go_only_once_it_is_out`).
  A node, a device and a metadata bound from the registry are each a `Listened` whose `Drop` takes
  the listener before the proxy, never a tuple, since a proxy destroyed first frees the hook list
  the listener's removal writes into (`a_proxy_leaving_the_graph_lets_its_listener_go_before_itself`).
- **The client outlives its daemon.** A connection's everything (core, registry, listeners, bound
  proxies) is one `Graph`, made by `Reaching`; the loop keeps main loop and context for the process's
  life. A core `error` event with broken pipe, reset, abort or missing connection = daemon gone: it
  sends `Request::Lost` through the loop's own channel (a connection cannot be torn down in its own
  callback); `Lost` drops streams and graph, answers every pending `Sync` by dropping it, empties
  `Discovered`, announces each known sink removed; a thread sends `Request::Reconnect` a second later
  until a core connects, **the first connect being one more try**. **A daemon silent without closing
  is lost too:** `Request::Heartbeat` every `HEARTBEAT_EVERY`; a beat unanswered after
  `DAEMON_ANSWERS_WITHIN` goes through `lose_the_graph`. **Nothing inside the request callback sends
  on the request channel** (pipewire-rs runs it under the channel's lock; a send from there never
  returns). With no graph, a `Sync`, open or capture answers `Error::Disconnected` at once. **A
  recording survives the restart:** `resonate-listen`'s `Sitting::until_full` asks each capture
  whether it is `Held::is_lost` (PipeWire: a disconnected events channel, or a `StateChanged` to
  `Failed` on an open one, an unplugged microphone) and asks the same client for the same capture
  every `LOOKS_EVERY`. **A gap is silence of the time lost, not
  a splice:** the reopened stream's `Recorder` is held back until `Recording::silence_for` has
  advanced the clip by the time since the loss in whole frames (the slots are zero until written),
  so the clip keeps wall-clock timing and the deadline is not extended; a reopen that fails adds no
  silence, so a microphone gone for the whole clip is still `NothingHeard`. **A stop that fails keeps
  the clip heard** (`finished`: warned; the error stands only when nothing was heard).
- **A client holds any number of streams of either kind, each steered only by its own handle.**
  `Survey::open` and `PipeWire::capture` mint a `StreamKey` (`StreamKeys`, shared by every clone of
  the `Survey`) before asking the loop; the loop keeps playback streams and captures in
  `BTreeMap`s by key, and every request that steers one (`SetActive`, `Drain`, `Close`,
  `Reshape`, `StopCapture`) names its key, so an open never replaces another stream and a handle
  outliving a lost graph cannot steer the stream opened after the reconnect. A `SinkStream`
  dropped without `close` closes its own stream (its control holds a `Steering` whose `Drop` sends
  `Close` for its key; a second `Close` for a key gone is nothing), as a dropped `CaptureStream`
  stops its own. Several `Player`s in one process each start a client of their own
  (`Player::with_sources`) and run apart, each on its own sink and stream
  (`one_client_plays_two_streams_at_once_each_steered_and_closed_on_its_own`,
  `two_players_in_one_process_play_at_once_each_on_its_own_sink_and_steered_alone`).
- **A metadata key cleared reads as unset.** `Discovered::heard` reads `settings` and `default`
  metadata keyed by speaker (`HeldIn`): a key with no value clears what it held; a key of nothing
  clears every key that object carries and no other's (as `pw-metadata -d`). **Only the core
  subject's keys are read** (subject 0, `CORE_ID`): `default` metadata also carries per-node keys
  (WirePlumber's `target.object`), cleared when the node leaves; reading that as every key cleared
  wiped the default sink. A metadata object leaving the registry is the same clear.
- **The chosen sink is named, not numbered:** `EngineConfig::sink` and `Command::SetSink` carry a
  `NodeName`, matched by `select_sink` on every stream open (PipeWire ids are per object; a replugged
  device gets a new one). `OutputStatus::sink` stays a `SinkId`. An unanswered name warns and falls
  back to the default until the device turns up. **A sink may answer to more than one name**:
  `SinkInfo::aliases` are further names it answers to and `SinkInfo::is_named` the one test (name or
  alias) every match of a stored name against a surveyed sink goes through (`chosen_sink`,
  `stays_on_the_bound_device`, a zone's holder, the window's device list, the binary's `--sink`
  checks); only a Cast receiver given by address has one (`cast.md`). **A map keyed by node name
  follows the alias too**: `Equalisation::for_sink(&SinkInfo)` takes the first of the sink's
  `names()` (name, then aliases) the map binds, the name outranking an alias, and the engine plans
  with the sink as the published list names it now (`Engine::bound_sink`; `Engine::follow_the_names_of_the_sink`
  retunes the equaliser when a survey moved the bound sink's names), never the name it was bound
  under. The window's own maps are carried to the sink's name (`eq.md`'s *The binding*).
- **Hardware-ness is a question about the `Device` above the node.** A `Node` global carries
  `device.id`, not `device.api`; `Discovered::is_hardware` answers for the pair at snapshot time, so
  the globals may arrive in either order. **The physical port is the `Device`'s to answer; the seat
  is the join:** a card's `Route` params name its ports; a sink node's `card.profile.device` names the
  seat on the card (`DevicePorts::serving`), read off the node's `info` only where the change mask
  says `PROPS` (a volume change raises `info` with no props, which must not read as no seat).
  `Route` = the port the card is switched to, outranks the rest; `EnumRoute` = every port offered,
  the only place an unplugged port appears. `Plugged`: `Yes`, `No`, `Unsaid` (no jack detection).
  `HardwareVolume` from `route.hw-volume`: `Yes`, `No`, `Unsaid`, never drawn as `No`.
- **A device turning its own volume can take the slider; the stream then stays bit-perfect at any
  volume.** `device-volume` (off by default) = `EngineConfig::device_volume`. `Attenuator::of` weighs
  it against `SinkInfo::turns_its_own_volume` (route says `route.hw-volume` is `Yes`, never
  `Unsaid`), and a port saying `HardwareVolume::Always` takes it whatever `device-volume` says
  (`SinkInfo::always_turns_its_own_volume`: a network renderer, whose stream volume is heard a
  buffer late); `Attenuator::leaves` = the volume the stream still applies (`Volume::MAX` where the
  device takes it; a ReplayGain adjustment stays the stream's). `PipeWire::set_device_volume` sets
  `Route` on the `Device` (what pipewire-pulse writes for a desktop slider; node `Props` would be the
  adapter's software volume), **keeping balance and mute**. **The slider starts where the device is**
  (`Volume::heard_at`) and follows a device turned from the desktop: a `Route` is not re-sent when
  volume moves, so the device's `info` saying `PARAMS` changed enumerates again (`SinkChange::Turned`,
  `follow_the_devices_volume`). The engine's own sends echo back the same way: `Turns` (`turns.rs`)
  remembers the last `TURNS_REMEMBERED` (8) gains and every one sent within `ECHOES_ARRIVE_WITHIN`
  (2 s, at most `TURNS_HELD_AT_MOST`), so a fast drag's early echoes still arrive known; a reading
  within `A_DEVICES_HALF_STEP_DB` (0.75 dB, half a coarse hardware step) of any is an echo, since a
  device rounds what it is sent to its own steps (silence matches silence alone). Read as turned
  elsewhere, an echo snapped the slider and cleared the mute. Desktop mute is kept apart from level (`OutputStatus::device_muted`).
- **`PlayerState`'s position is the frame heard, for every reader.** `Engine::position` takes off
  what the ring holds, what the chain holds (`Chain::frames_it_holds`, so a true-peak guard built
  mid-song and not yet filled counts nothing it has not taken:
  `a_chain_reshaped_mid_song_behind_a_new_true_peak_guard_is_heard_at_the_frame_it_was`) and
  `SinkStream::latency`, which every backend
  notes on its `StreamClock` (PipeWire's `pw_time.delay`, a Bluetooth sink's latency within it, WASAPI's
  clock, Core Audio's device, safety offset, stream and buffer latencies, Oboe's measured latency,
  RemoteIO's output latency and I/O buffer, a renderer's clock against the frames served). The
  seek bar, MPRIS, `Listening` and the lyric panes on every platform read it as it is; none
  corrects for the output again (`lyrics.md`). A renderer counting `RelTime` in whole seconds is
  read to well within one: its feed narrows how far it plays behind the frames served across its
  readings and publishes the middle (`upnp.md`, *The renderer's clock is read*).
- **Stream latency is counted in the stream's frames, converted where the graph tick rate is
  known.** `pw_time.delay` is in `pw_time.rate` (graph clock), not the stream's. The `process`
  callback holds the only consistent delay/rate snapshot: it builds a `GraphTime` and publishes
  `downstream(spec.rate)` as one `AtomicU64` of stream frames (two atomics would tear; converting
  later takes a lock the RT thread may not). `GraphTime::buffered` and `GraphTime::queued` are
  already at stream rate (`pw_time.queued` stays zero because pipewire-rs sets no `pw_buffer.size`).
- **Bit-perfect is what the graph runs at, read every cycle, not what the stream opened at:** another
  client can hold the graph at a second rate after the stream opened. `StreamClock` carries
  `GraphTime::graph_rate` from the callback to `OutputStatus::graph_rate`; `OutputStatus::hears`
  demotes the published `mode` to `Converted` wherever `converted_by_the_graph`. **So is the
  stream's own volume:** the session manager restores a saved per-stream volume and a desktop mixer
  turns or mutes the stream, both as `Props` on the stream's node, and the engine's own volume never
  goes there (it is the chain's, the ring's or the device's). `param_changed` reads every `Props`
  into `StreamLevels` (`props.rs`; a pod naming one key keeps the others it named before) and sends
  `StreamEvent::VolumeChanged(StreamVolume)` when the verdict moves; `scaled_by_the_stream` demotes
  the mode the same way, without reopening. The plan is untouched: `no_convert` and every reshape
  still read `OutputPlan::mode`.
- **The callback fills the quantum the graph asked for, not the buffer handed over:**
  `pw_buffer.requested` = quantum in frames (`Cycle::asked_for`), clamped to the pool's room, falling
  back to all of it where the graph names nothing. Filling the whole pool buffer drained the ring
  many quanta at a time and declared an underrun against that much want.
- **Silence about a capability is not a refusal.** A node answering `EnumFormat` with no channels
  property, or no formats, is believed about what it said and left alone about the rest: candidates
  fall back to the source's own layout, or `allowed_rates` crossed with the source's format.
  `SinkInfo::supports` stays strict (exact format at exact rate) but a format entry naming no
  channels takes any layout (`SinkFormats::takes`). A sink's advertised formats and the graph's
  `allowed_rates` are separate fields: a device advertising 192 kHz is irrelevant if the daemon will
  not switch the graph to it.
- **Twenty-four bits: one depth, two words; the wire word is the graph boundary's alone.**
  `SampleFormat::S24` = sign-extended low 24 bits of an `i32`, four bytes everywhere in the
  workspace; a device may want three. `format::WireWord` (`resonate-pipewire`) is the difference:
  `sample_format` reads `S24LE` and `S24_32LE` as one depth, `spa_format` takes the word as a second
  argument. `build_stream` offers both, packed first (a conversion avoided is the bit-perfect
  point); the graph's choice returns via `param_changed` as `StreamEvent::FormatChanged` and is kept
  on `OutputStatus::words`. **Packing is in the graph's own buffer, forward, allocation-free:**
  `process::pack` reads the low three bytes of the word at `4i`, writes them at `3i`, never reaching
  an unread word. The quantum is counted in packed frames against the buffer; one whose padded
  words would not fit there (a quantum near the buffer's size, as at the quantum limit) is filled
  into `Cycle::widened`, allocated as the stream opens for `QUANTUM_LIMIT_FRAMES`, and packed across
  (`packed_into`), so the graph is never handed three quarters of what it asked
  (`a_packed_quantum_filling_the_whole_buffer_is_handed_over_whole`); a quantum longer than the
  scratch is filled a scratch at a time (`fill_packed_by_chunks`, each chunk stamped
  past the frames already placed) until the buffer is full or the ring runs dry, never cut at the
  scratch (`a_packed_quantum_longer_than_the_scratch_is_filled_whole_in_chunks`); the ring still fills at the padded stride and `Silence::write` still lays DoP
  markers as four-byte words (the marker is byte 2, so a DoP carrier survives).
- **The settled layout is read from the format's positions, never its count** (`format::placed`):
  the `position` array, read in WAVE order through `Places::in_order`, is the layout
  `ChannelLayout::placed` names where its `spa_position` echoes it exactly, else `Discrete`; a
  format naming no positions keeps the layout asked for where the count agrees, else `from_count`.
  So a 5.0 or 6.1 stream reads back as itself and is not rebuilt
  (`every_layout_asked_for_reads_back_as_itself_once_the_graph_settles_on_it`,
  `a_graph_settling_on_the_five_point_oh_it_was_asked_for_leaves_the_stream_alone`); one that truly
  differs plays silence until the rebuild (`realtime.md`). A hosted daemon proves the settled format
  only for the layout and word asked for (`frames_flow_through_a_stream_in_every_word_and_channel_map_once_it_is_linked`);
  it has no session manager to settle on another. Its `HOSTED` table is a `LazyLock` since it holds a
  7.0 sink whose layout is `ChannelLayout::placed` over seven places (no named layout holds that
  set, so it is `Placed`), asked for, advertised and flowed through like the named ones.
- **A sink's advertised layouts are read the same way** (`format::advertised_layout`, over
  `ChannelLayout::placed`, the one matcher): `parse_enum_format` collects the `channels` offer and the `position`
  array whatever their order, and gives each offered count whose array is that long and names a
  channel the layout holding the same set of places (`Places::of`, a placed layout where no name
  holds it), else `Discrete` (a position outside the nine, a place named twice); no
  array, an all-zero one or one of another length falls back to `from_count`. The set, not the
  order, decides, since the stream names its own positions and the graph routes by name: ALSA's
  5.1 (`FL FR RL RR FC LFE`) is 5.1. A side pair stands for a rear pair the device lacks, as
  PipeWire's own 5.1 places its surrounds on `SL`, `SR`. So a 5.0 or 6.1 device lists as itself (a
  matching source is not remixed by index) and a 6.0 one is not listed as 5.1
  (`every_named_layout_a_sink_places_is_advertised_as_itself`,
  `a_five_point_one_sink_is_itself_in_alsa_order_or_with_its_rears_on_the_sides`,
  `an_advertisement_through_the_real_parser_keeps_its_positions`). The settled format stays matched
  in order by `named_by`: it echoes the positions the stream asked for.

- **On macOS a device is two sinks, as a WASAPI endpoint is** (`resonate-coreaudio`, over
  `resonate-apple`'s safe API; `macos.md`). `coreaudio:<device UID>` plays through the HAL's mixer
  at the device's nominal rate (Float32, the one rate offered, `current_rate` that rate) and is the
  default sink where the device is the system's default output; `coreaudio-hog:<device UID>`
  ("<name> (exclusive)", from the crate's catalog) takes the device in hog mode, moves its nominal
  rate and then its physical format to the song's (each read back within 1.5 s, else
  `FormatRefused`) and puts the mixing, the format, the rate and the hog back, in that order, once
  the unit is disposed (`restoring::Prior::put_back` tries each and answers the ones the device
  refused, which `Restoring`'s drop logs; the hog is released even when its verifying read failed). **A hogged device's mixing is turned off** (`Device::set_mixing`, the
  hand-declared `mix?` property), so its virtual format is the integer physical format and the HAL
  unit's converter carries the client's integer words through without a Float32 stage; a device
  that will not stop mixing still plays S16 and S24 (24 bits survive Float32) and refuses S32
  (`needs_the_mixer_off`). It is offered per word at every rate some physical format carries that
  word (`formats::hog_formats`: a 16-bit format carries S16; a 24-bit one S16 and S24; a 32-bit
  integer one those and S32; a float one S16, S24 and F32), each layout its own entry, a range of
  rates crossed with the rates music comes in; `physical_for` picks the format of the least depth
  holding the word, then of the fewest channels. **Each physical format offers its own layout**
  (`ChannelLayout::from_count` of its channels: 5.1 at six, 7.1 at eight, `Discrete` where no
  standard layout has that count) and, past two channels, stereo too, played on the first pair
  (`hogged_layouts`); the channels reach the device in the order the unit receives them, so a
  device whose own order is not the file's plays its channels where it numbers them. S24 and S32
  reach the unit in a packed 32-bit word (`ClientWord::Signed32`), S24 left-aligned (`left_aligned`,
  published `Words::Padded`) and S32 and S16 as they are. **A latency asked for is the device's
  buffer size** (`ask_for_the_buffer`: the request's duration in frames at the stream's rate, held
  to `Device::buffer_frames_allowed`, on both sinks; Core Audio keeps a buffer size per process, so
  the system's mixer and other programs are untouched; `Auto` asks nothing). An aggregate device has no hogged sink; a device another
  program holds keeps the formats it took while free (`Remembered`). `SinkId` is `sink_id_of` the
  node name. **A stream is a control thread beside the HAL's own realtime thread**
  (`serving::launch`, `resonate-coreaudio-stream`): the unit, the hog and what is restored are made
  and dropped on it, an open is answered within five seconds (`OpenUnanswered`), `SetActive(true)`
  on a stream already streaming is nothing, a refused start or stop is `StreamEvent::Refused` with
  the `OSStatus`, `Drain` is told once the source has been empty for the latency and leaves the unit
  running, and `Close` returns only once the unit is disposed and the hog released. It reads the
  device every 500 ms (10 ms while draining): the device's latency, safety offset, stream latency
  and buffer are the clock's delay and the nominal rate its tick, so a rate another program moved
  reads as `converted_by_the_graph` and the watcher's `Reformatted` has the engine reopen, and a
  device no longer alive is `StateChanged` to `Failed`, parked for a device as any sink gone. A
  reshape keeps the unit where the target, spec and latency stand (`refusal_of`) and hands the
  callback the new source (`handover::Fed`); `request.realtime` asks nothing, the HAL's thread
  being realtime already. **Devices are told by listeners and checked by a poll**: the watcher
  thread (`resonate-coreaudio-watch`) listens for the device list, the default output and a
  restarted audio service, and on each device for its rate, liveness, hog, volume and mute; each
  only nudges `resonate_audio::watch`, which surveys and tells `changes_between`. The device's
  volume and mute are the device's own scalar and mute (`set_device_volume`, by UID, both sinks of a
  device turning the one level; element 0, else the preferred stereo pair); `HardwareVolume::Yes`
  only where the scalar is settable on a device that is neither virtual nor an aggregate. The
  portable halves (`ways`, `formats`, `remembered`, `survey`, `clock`, `fill`, `drain`, `serving`)
  build and are tested on every host; `device`, `opening` and `backend` are
  `cfg(target_os = "macos")`. Nothing here has been heard on a Mac.

## Fixtures

- **Capture and playback tests on the desktop graph skip with no daemon:** `PipeWire::start` starts a
  client before a daemon exists, so `resonate-listen`'s `tests/capture.rs` and `resonate-pipewire`'s
  `tests/stream.rs` read `Error::Disconnected` from the first sink discovery as a skip. Other
  discovery failures fail; reconnect tests host their own daemon. With no session manager nothing links itself and
  WirePlumber is not hosted because it would reach the real cards, so a test that needs frames to
  flow plays the session manager: it gives the stream node a `PortConfig` (`passthrough`, in the
  sink's own format and positions, over a sink hosted with `adapter.auto-port-config` in
  `passthrough`, so nothing converts; `dsp` for the microphone's capture and tone) and links the ports with `pw-link`,
  which needs `libpipewire-module-link-factory` loaded. `pw-cli` exits zero on a refused
  `set-param`, so a test asserts what flowed, never the exit status alone. A microphone test hears
  a hosted `audiotestsrc` node (`a_recording_from_a_microphone_hears_the_tone_that_reaches_it`),
  `live = false` and in one `node.group` with the dummy driver so that it follows: driving the graph
  itself, it disarms its timer for good the first time a buffer comes back late ("out of buffers"). The node is
  `nofail`, since Fedora packages no `audiotestsrc`: there that test alone skips. A hosted test playing the other client turns a
  stream by its node's id (`the_playback_node`, read off `pw-cli ls Node`): the application name
  is the client's as well as the node's, and `pw-cli` resolves a name to the client, which refuses
  `set-param` yet exits zero.
- **A hosted daemon is stopped before a client lets go of a stream that answered a cycle late**:
  libpipewire 1.6's daemon crashes in its mixer when a linked node whose `process` was held past
  the quantum leaves, so `tests/teardown.rs` sends the daemon `SIGSTOP` before the shutdown it
  tests, and a capture given up on is asked with no wait at all (`Duration::ZERO`, tried again
  while the loop answers first) rather than behind a held loop.
- **A test graph pulls at most eight times real time** (`Graph::pause_after_pulling`, in `play_until`):
  a ring dry mid-track pads the quantum with silence into what the graph played, so a graph drinking
  a 200 ms ring faster than the engine's 4 ms tick refills it turned a late tick on a loaded machine
  into dropped or padded frames in the byte-exact tests. **A test asserting a DoP stream byte for
  byte pulls no faster than real time and only what the ring already holds** (`play_fed_until`,
  `Graph::holds_a_whole`): the 100 ms ring outlasts the engine's `PUBLISH_TICK` (16 ms), but a
  hosted Mac stalls the engine's thread past the whole ring, and the underrun pad (marked silence,
  kept for a DAC's lock) landed between the rows
  (`dop_rows_play_on_through_one_stream_with_no_drain_no_gap_and_the_marker_unbroken_across_them`).
  A real-time pull that overslept catches up `PULLS_CAUGHT_UP_ON_AT_MOST` (50 ms) and no more, since
  a longer burst after a stall of the whole process empties the ring before the engine has woken.
  A test that no underrun is heard at all plays again where one was, up to
  `PLAYED_AGAIN_WHILE_THE_RING_RUNS_DRY` (`fewest_underruns`): a starved runner lets some attempt
  through, a nap longer than the ring fails every one.
- **A test of the sleep fade pulls whole blocks and waits for the graph to stand down.** The fade
  is reckoned in frames from the wall-clock time left, so it ends on the timer only where the graph
  pulls at least real time; 64-frame pulls a millisecond apart fell below it under a Windows
  runner's coarse sleep, the timer's pause cut in on a level barely faded, and the transport read
  `Paused` before the pause's own fade was pulled
  (`a_sleep_timer_fades_the_music_out_before_it_pauses` pulls `BLOCK_FRAMES` and waits for
  `!graph.active`). It dozes for `A_DOZE_A_STALLED_ENGINE_STILL_FADES` (2 s, over a steady level
  `LONGER_THAN_A_DOZE_PULLED_FAST_SECONDS` long, so eight times real time never plays it out),
  since a fade that begins with under about 20 ms left is the pause's own, too steep for the test
  (a step of 37 at 16 000 is `FADED_OVER`'s 441 frames), and a Mac runner has kept the engine from
  beginning the fade for the whole of 150 ms and then of 400 ms. **A test that needs a stretch of
  stream heard waits for it at real time beside `PATIENCE`** (`play_paced_within`): a Mac runner
  has pulled the test graph at real time, not eight times it, so
  `a_long_decode_publishes_its_digest_fewer_times_than_it_gains_a_point_and_each_only_adds_to_the_last`
  is given `PROFILED_SECONDS` more. A pause's, a stop's and a
  handover's fade out are pulled in whole blocks for the same reason, so the fade is pulled whole
  within one or two pulls. The
  handover's blocks come at real time, as the wait for the other zone would see eight times real
  time run the ring dry. **A nudge measured across an underrun is nudged again** (`nudged_once`,
  up to `NUDGES_TRIED_WHILE_THE_RING_RUNS_DRY`, read off `OutputStatus::underruns`): a Mac runner
  starving the engine thread pads the ring with silence after the step, leaving the zone that much
  behind the clock, which is the runner's and not the nudge's.
- **A test that asserts what the engine does after a command waits for the engine, not for audio
  time.** The graph's pulled frames are a clock the engine's wall time does not follow, so a
  window of pulled frames closes before a starved engine thread has acted. Waiting is on a
  condition: the level heard (`a_seek_back_under_an_end_of_track_timer_lifts_the_fade_it_had_begun`
  pulls until the fade is lifted), or an `Event::OutputChanged` for a splice made once the graph
  has passed the last (`play_waiting_on_the_engine` pulls a block, then waits
  `THE_ENGINE_IS_WAITED_FOR` on the event channel, so the graph does not pass a splice point
  before the engine has published it:
  `equaliser_changes_asked_for_faster_than_the_graph_reaches_them_end_on_the_last`), or a row's
  announcement (`a_run_of_rows_each_shorter_than_the_ring_plays_on_without_a_gap_each_announced_as_the_graph_reaches_it`
  stops pulling at each boundary it has passed until that row is announced).
- **A test comparing the published position with what the graph played reads a state published
  after its pull** (`published_after_asking`: a setting the engine already holds, asked for and
  answered, which the engine answers only after the turn that took it has published). The position
  is as fresh as the engine's last turn, and a parked engine thread on a loaded machine has woken
  60 to 200 ms past its 16 ms budget, so a line read lit off a state from before that sleep lit
  3000 to 6000 device frames late though the position was right when published
  (`a_lyric_line_lights_when_its_words_are_heard_at_twice_the_speed_in_either_pitch` and its
  normal-speed sibling pull, ask, then look). A window or a phone carries a position forward from
  its stamp between publishes, so the delay is the test's alone.
- **A seam found on a ramp is a fall the dither cannot make.** `seams_crossed` reads a downward
  crossing of the loop's middle as a seam only where it falls by more than
  `DITHER_STEPS_THE_RAMP_BACK_BY_AT_MOST` (8 frames of the ramp in one frame): at half the speed a
  frame of the 24-bit ramp rises 8 steps, and the noise-shaped dither moves a sample by up to about
  40, so about one frame in twenty steps back, and where one did so astride the middle as the
  passage rose through it the pass read split in two
  (`a_loop_holds_its_passage_at_half_the_speed_with_not_a_frame_lost_or_doubled_at_the_seam`,
  about one run in a hundred, always at the ramp's own crossing, never a frame lost). The seam's
  blend falls about 45 frames of the ramp a frame.
- **A listening test's switches are anchored on frames fixed in the music, not on a count of
  pulls or a pause.** The audition's own rebind fades the old stream out and opens another after a
  gap the engine's scheduling sets, so the restoration, resampler and dither tests
  (`restoration_on_and_off_are_heard_level_matched_and_switched_without_a_gap`,
  `switched_back_and_forth`) anchor where that stream opened (`pull_until_reopened`, read off
  `opened_after`), pull to exact frames (`pull_to`, never past by a block), and ask for each switch
  only once the graph's source holds `HELD_BEFORE_AN_ARM_IS_SWITCHED`
  (`wait_for_the_ring_to_hold`, reading `AudioSource::frames_ready`, which the ring answers with
  what it holds to be heard, stale frames excluded, and every other source leaves `None`), since a
  starved engine's near-dry ring has no splice point and the switch rebinds instead. The
  restoration test begins its audition a quarter second in, off the `BLOCK_FRAMES` and hop grids,
  since an extended arm settles at one level wherever its chain began.
- **A queue test asserting how a smart shuffle spreads seeds its `Shuffler`**
  (`Shuffler::seeded`): the spread is a bound on most draws, not every one (about one clock seed
  in seventy put three or more alike neighbours into thirty rows of three artists), so
  `kin_landing_after_a_shuffle_spreads_the_artists_and_keeps_the_playing_row` draws one fixed
  arrangement, and `shuffling.rs` holds the spread over many seeds. A test through `Player`, which
  cannot seed it, asserts what every draw holds instead: one artist's rows sit about a stride apart
  with a jitter of a fifth of one (`JITTER_OF_A_STRIDE`), so between any row of an artist and its
  next but one each other artist of a like count plays, and the playing row, moved to the front, is
  given an artist of its own so moving it takes away no row the bound counts
  (`every_artist_kept_apart`, in
  `a_smart_shuffle_spreads_the_artists_its_kinship_names_once_their_kin_lands`; a plain shuffle
  keeps that about once in a thousand, a spread never, where counting alike neighbours failed one
  clock seed in fifty).
- **A test asserting which row plays pauses the transport first** (`stand_still`): a decode failing
  on a loaded machine reaches `Engine::fail`, which skips.
- **A test's player is handed over once its first survey has landed** (`once_surveyed`, in
  `player`, `settled_over` and `player_with_tail`): `Player::new` answers before that survey, so a
  test that gated the survey (`survey_gate`) or counted `enumerations` straight after building one
  caught the first survey instead of the one it meant, and a starved engine thread blocked there
  never took the `Load` (`a_load_while_the_survey_is_out_is_answered_at_once_and_bound_once_it_comes_back`,
  `CommandPending` after `PATIENCE`). **A test that changes the graph waits for the engine to see the
  change before pulling on** (`a_row_that_found_no_device_to_start_on_is_announced_once_it_plays`
  waits for `Player::sinks` to empty): the fake graph opens a stream on a device it no longer lists,
  so a starved engine played the next row through on the device it had not yet seen go.
- **Real-file fixtures are built by ffmpeg at test time; the suite skips without it.**
  `crates/resonate-codec/tests/encoded.rs` also builds a rip through `flac`/`metaflac`, MP3s through
  ffmpeg's `libmp3lame`, and writes one CAF itself (ffmpeg's muxer refuses AAC).
  Its strict decode check disables copying stream metadata to the null output. FFmpeg 9.1 warns
  when the output encoder discards a stream's `DURATION` tag, even when the input decodes cleanly.
  `RESONATE_REAL_FIXTURES` points the suite at a folder of real files: every file must probe, name a
  known container and codec, report a duration and decode its first block. Unset: skip.
- **A bus test reaches its own service by the connection's unique name** (`Mpris::unique_name`),
  never the well-known name: every harness in the process claims `org.mpris.MediaPlayer2.resonate`
  with replacement. **It waits for a sounding track, not the status** (`Harness::sounding`): a row
  still opening is published `Buffering`, read `Playing` on the bus with no current track, and a
  `SetPosition`, `Next` or track id read then is rightly ignored.

## Platform boundary

Sink identities, formats, timing, stream control and backend traits live in `resonate-audio`;
it reaches core, not a device API. A network renderer is one more sink behind the same traits:
`resonate-upnp::Beside` wraps the PipeWire backend and adds the UPnP renderers and Google Cast
receivers it finds, so the engine plays to one with its queue, gapless handover, DSP and position
unchanged, while the device pulls a paced live stream and its own clock, read back through
`GetPositionInfo` or a media `GET_STATUS`, sets the latency (`upnp.md`, `cast.md`). PipeWire implements the traits in its own crate and reexports
the moved vocabulary for existing callers. The engine has a PipeWire dependency on Linux
alone, a WASAPI one (`resonate-wasapi`, `windows.md`) on Windows alone and a Core Audio one
(`resonate-coreaudio`, `macos.md`) on macOS alone; `engine::desktop_backend`
is the one place any is named, handed to the binary so `sinks`, `explain`, `eq --suggest` and
the renderers' `Beside` survey and wrap whichever the platform has. Android constructs its backend with
`Player::with_sources_and_backend`.

A source registry may supply a writable spool folder with `Sources::spooling_under`. Only that
folder is tried when supplied; the Linux default remains `TMPDIR`, else `/var/tmp` then the
system temporary folder. This lets a sandboxed document stream spill without changing process
environment variables or treating a document URI as a path.

Linux listen capture tests each create a separate null sink and explicitly select its monitor through `Listener::with_monitor`, keeping concurrent test signals apart.

`TagSet::explicit` reads the standard content advisory and iTunes advisory tags (1 or 4 explicit, 2 censored, 0 unmarked), including ID3 user-text descriptions and Vorbis-style raw keys. An `EXPLICIT` true flag also marks a file; a false flag leaves it unmarked, since music with nothing to censor is not a censored take.
