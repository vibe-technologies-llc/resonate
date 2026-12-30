---
paths:
  - "crates/resonate-analysis/**/*.rs"
  - "crates/resonate-library/src/studies.rs"
  - "crates/resonate-library/src/fingerprint.rs"
  - "crates/resonate-ui/src/analysis.rs"
  - "crates/resonate-ui/src/analysis_plot.rs"
  - "crates/resonate-ui/src/views/analysis.rs"
  - "crates/resonate-online/src/acoustid.rs"
  - "crates/resonate/src/analyse.rs"
  - "crates/resonate/src/studies.rs"
---

# Analysis, studies and recognition

`resonate-analysis`: one whole decode → envelope, spectrum, lossless-claim verdict, loudness, print.
Leaf beside the vault (core, codec, dsp, `rustfft`, `rusty-chromaprint`, `rayon`); free of gpui, engine,
library, `ureq`. `Player::analyse` uses the player's own `Sources` (vaulted rows analyse from their
object). Library reaches `study` (enrichment) and `print` (moved files).

## One pass, many builders

- **`analyse` and `study` are one walk, differing in a type.** `walked` opens the decoder at the
  width the vault's `pcm_of` picks. The `Drawing` trait is `Unseen` (`study`) or `Drawn` (envelope,
  spectrogram; `analyse`), so library-wide studies build nothing only a screen wants. DSD → F32 via
  its decimator, not DoP. **`loudness` is the same walk weighing nothing** (`Weighs::Nothing`: no
  `Stepping` and no `Resampled` joins the crew, so none of the grids runs) and answers the study's
  `Loudness` alone, bit for bit the one a whole `study` reads
  (`the_loudness_read_alone_is_the_one_a_whole_study_reads`); `tests/references.rs` reads its
  loudness cases through it, which takes about three quarters of what they cost.
- **One decode feeds a crew, and the answers are the ones one thread would give** (`crew.rs`). The
  walk decodes, reads `Leveling` and `Printing` itself (the native samples never cross a thread)
  and hands the rest to `Crew::fanned` as `Noting` stages: `Metering`, the spectrum with whatever
  the `Drawing` keeps, each native `Stepping`, each `Resampled`, one `Bank` and one `Hearing` a
  channel and the one `Metered`. A stage hears every slab in order on one thread at a time, each
  drain a task of one slab (a thread waiting inside a search may steal a drain, so a longer one
  would hold that search's answer back). A slab keeps its pieces, so a stage hears the partition the
  decoder made; those whose answer no partition moves (`hears_any_pieces_alike`, the two with a
  `a_stream_noted_in_pieces_has_the_figures_it_has_noted_whole` or
  `a_stream_noted_in_pieces_has_the_peaks_it_has_noted_whole` test and the meter) take it whole. Memory is held by
  `BYTES_QUEUED_AT_MOST` (8 MiB of samples no stage has finished with); past it the decoder waits for
  the slowest stage. A bank's own store is bounded apart, by `PLANES_KEPT_AT_MOST` (*each band's own
  peak*, below). **A grid's search and confirmation run across the crew too**
  (`Readers::read_each`), each run on a clone of the grid, cleared and dropped after, since a run is
  a pure function of the samples and every grid's own state is a memo by position or a chain
  `forget` ends; a grid whose residues share polyphase vectors keeps a class of them on one thread
  (`RESIDUES_SHARING_POSITIONS_EVERY`). Off a crew's thread (a unit test, a pool that did not start)
  the same code runs in line (`every_grid_reads_the_same_alone_as_on_a_crew`,
  `a_stream_heard_on_a_crew_has_the_peaks_it_has_heard_alone`,
  `a_study_alone_and_the_study_inside_an_analysis_are_one_answer`).
  **A stage that panics ends the pass, never hangs it**: `Lane::drain`'s `Unwinding` guard, on unwind,
  marks the fan cancelled and panicked, drops the lane's queued slabs (freeing their bytes) and clears
  `draining`, so the other lanes discard what is queued and `fanned` answers `Error::CrewPanicked`
  (`a_stage_that_panics_ends_the_pass_with_an_error_and_does_not_hang_the_walk`). **The walk stops
  too**: the `feed` a walk is handed answers a `ControlFlow<()>`, `Break` once the fan has panicked, and
  `walked` and `band_figures` stop decoding on it, so a panic costs the slab being gathered and no more
  of the file (`a_walk_is_told_to_stop_within_a_slab_of_a_stage_panicking`, on both crews); a stop
  from the watch is not a `Break`, the walk reads it itself and answers `Error::Stopped`; `loudest_through`'s
  workers share an `Abandoning` watch, so one worker's panic stops the rest and the pass answers
  `Error::WorkerPanicked`, never the `Stopped` the others then return
  (`a_worker_that_panics_ends_the_pass_with_an_error_and_stops_the_others`).
  **Two crews, so a library pass keeps its share of the machine.** `analyse` (a listener is waiting)
  takes `AsTheMachineAllows`, every core but one, a slab a second so a bank has chunks to settle
  apart; `study` and `band_figures` choose from `Watching::is_background`: enrichment
  watches say true and take `Background`, one shared thread on every platform,
  a slab a quarter of a second. After each stage slab it rests for three times the elapsed
  processing time, checking cancellation every 20 ms: the expensive stages target a quarter of
  one logical core, rather than half the machine. Decode and final reductions are outside this
  budget, so this is a duty limit, not a process CPU guarantee. The inline fallback uses the same
  pacing. Ordinary watches default to foreground, so a direct study or band measurement stays
  responsive and independent of the desktop Game Mode gate. **A lookup can be hurried once**: `EnrichOptions::pace` (`Pace::Background`, `Pace::Hurried`) and
  `EnrichProgress::hurry` (callable on a running pass) make `is_background` false for that pass alone,
  so its studies take `AsTheMachineAllows` with no rest, and a pass begun hurried starts
  `hurried_workers` (a quarter of the cores, at least one) study workers; the next pass is paced again.
  Game Mode still holds it, and the reference's own request pacing is untouched
  (`a_hurried_lookup_studies_in_the_foreground_on_more_workers_and_an_unhurried_one_does_not`).
  The phones' pass is hurried the same way by `EnrichmentOptions::hurried` (its one study thread
  kept; `a_pass_studies_in_the_background_unless_it_was_asked_to_hurry`), which no phone asks yet.
  **A test that runs a pass to read what it studied hurries it** (`resonate-library`'s `enrich` and
  `enriched` helpers, the phones' `hearing` tests): the rest is three times each slab's work, so a
  paced pass over four short songs took 15 to 47 s where a hurried one takes a few. Each pool starts
  on first use and sleeps after.
  **Measured before the background duty limit**, 5 minutes of stereo on a Ryzen 7 7700 (8 cores, 16 threads), a release-like build
  (`--profile profiling`), bit for bit the answers of the single thread it replaced on FLAC 16/44.1,
  FLAC 24/96, FLAC holding a decoded MP3, LAME 256, Opus 128 and ffmpeg's AAC 256 (`Debug` of the
  `Study`, the `Analysis` and the `BandFigures`; FLAC 16/44.1 pinned to one core as well): a study of FLAC 16/44.1 from 14.1 s to 2.1 s, 21 to 139 times real time; lossy files, which
  no grid weighs, 8 s to 1.5 s, 37 to 200 times; FLAC 24/96 22.6 s to 4.5 s, 13 to 66 times. On one
  core FLAC 16/44.1 goes from 14.7 s to 8.0 s, the batching alone. Sixteen songs by eight workers,
  as a library pass runs them, from 33 s to 17 s on eight cores' worth of threads. The decode alone is 2 to
  7% of a pass's CPU; most of what is left is the bank's biquads (below), left unfused so the figures
  stay what they were. A process running one pass peaks at about 150 to 280 MB (45 to 130 MB on one
  thread); a minute of 16/44.1 stereo at about 170 to 190 MB (75 to 86 MB on one thread), and 6 s of
  24/192 5.1 with 9 s of 24/96 stereo, studied, analysed and measured in one process, at 325 MB, the
  bank holding no more than `PLANES_KEPT_AT_MOST` planes a channel (below).
  `cargo bench -p resonate-analysis --bench study` times a synthetic minute,
  `RESONATE_BENCH_SONGS=<folder>` each song by itself (`decode alone`, `study`, `analyse`, `band
  figures`), `RESONATE_BENCH_STUDIES=<folder>` keeps each answer's `Debug` to compare with `cmp`,
  and `RESONATE_BENCH_WORKERS=<n>` studies the folder as `n` library workers do.
- **What keeps it fast without moving a bit.** A float sum is order-dependent, so nothing sums
  across lanes that summed along a run: `Phases::sum_into` computes weights in vectors and adds the
  weighed coefficients one by one in their old order, skipping a weight of zero, which adds nothing
  (the sums start at +0 and cannot reach -0); `Polyphase::vector` and `Mp3::transformed` keep each
  output's own terms in order and run the outputs side by side (`-0.0` is where `Iterator::sum`
  starts); `Reading` turns a bank's rows into columns a run at most a tile long, so a node's peak is
  a vertical `max`, and a `max` of no NaN does not care for order; `Tiles` are per stage and merged,
  a tile's place depending only on its frame and the final width. A chunk's backward pass starts
  from silence, so chunks settle apart: every chunk's margin is settled first (`margin_before`), then
  each chunk's body, the chunks of a call across the crew (`each`), all beside the next forward pass
  (`together`). **A chunk settles a segment at a time, last first** (`settle_body`): while one
  segment is settled backward, the segment before it is brought in (its kept planes, or its forward
  pass again) and the one after it is read (`all_three`), each read by a `Reading` primed from the
  three settled frames before it (`History`, `Reading::after`) into the chunk's `Ranged`, and a
  chunk's first segment once the chunk before it has given its last three frames; the `Ranged` are
  merged into the stage's `Tiles` by `max` by absolute frame, so a tile that has doubled meanwhile
  still takes the tiles of the old width whole. A segment's reads depend on the three frames before
  it and nothing else, and a `max` of no NaN does not care for order, so the answers are the single
  thread's (`a_reading_parted_into_primed_pieces_is_the_reading_made_whole`,
  `tiles_that_doubled_while_a_reading_was_parted_are_the_tiles_that_doubled_whole`,
  `a_stream_noted_on_a_wide_pool_has_the_peaks_it_has_noted_alone`). The reading runs beside the
  settling, so `band_figures` takes about 0.26 s of 60 s of stereo at 44.1 kHz on the whole machine
  (CPU 1.6 to 1.8 s) and about 1 s on one core. A bank's forward pass and `Metered` stay
  serial, and a study of a lossless file waits for its grids, so the settling paces only a pass
  whose stages are mostly the bank and the meter (`band_figures`, a lossy file). `Mp2::a_step_holds` weighs
  the peak first, which every step must hold anyway, and `round_ties_even` for the distance to a
  step, which only a tie could tell from `round` and a tie is too far to pass. `Hearing` adds its
  table by column (`loudest_sum`), where `f32::max` frame by frame was most of its cost.
  `Mdct::coefficients_within` turns and writes only the bins a band's lines come from (bin `n` gives
  lines `2n` and `hop - 1 - 2n`, so AAC's 4..16 kHz at 44.1 kHz is 327 of 512), the folding, the FFT
  and every line it writes the same operations as the whole transform's
  (`the_lines_of_a_band_are_the_lines_the_whole_transform_gives`); `Aac` and `Vorbis` ask for their
  band alone. The FFT is most of a transform and cannot be pruned to a band without changing its sums,
  so this took 2.4% of the instructions of seven songs (676.7 G to 660.8 G) and 1 to 3% of their cycles.
- **A stream that turns is brought back to the shape it opened in.** `study`, `analyse`, `print` and
  `excerpt` follow format changes (`Decoder::follow_format_changes`) through `conform::Walking`: on
  each `Reformatted` the previous segment's resampler is flushed, and the new shape gets a `Remix`
  to the opening layout and a `Resampler` (`Quality::LowLatency`, linear phase) to the opening rate
  from `resonate-dsp`, so every builder, the frame count and `Examined` keep one rate and one
  channel count and the length is on the opening clock, as `Decoder::position` is. A shape equal to
  the opening one passes through untouched. A ratio the resampler refuses is `Error::Conformity`.
  The native-sample readings do not survive a conversion: once a stream has turned, `Leveling`
  reports no `bits_in_use` and no `stereo` (padding and identical channels are claims about one
  shape's own samples), while peak, RMS, DC, clipping, loudness, spectrum and print read the
  conformed signal. The study's true peak is the opening shape's meter over that signal; playback's
  guard and the engine's `measure::Measuring` meter each shape as it sounds
  (`a_stream_that_turns_is_as_loud_as_the_same_tone_that_never_does`,
  `a_study_of_a_stream_that_turns_covers_every_link_in_the_shape_it_opened_in`).
- **`peak_through` is a decode of its own, not part of a study.** It walks like `print` and `excerpt`
  (`Walking`, `follow_format_changes`) but runs the room correction's `Convolver` (where one is applied, its tail flushed through the
  stage once the song ends) and the equaliser stage, then a true-peak meter, instead of the
  builders, stores nothing and is asked on a press for the songs no study has measured
  (`eq.md`, *Fit the preamp to the music*). **It is a pipeline of three threads, and the answer is
  the one thread's**: the caller decodes, a thread of the scope widens, convolves, equalises and
  narrows, a third meters, each handing the next slabs of about 64 Ki samples that keep their
  pieces (`relay`, four in flight, buffers sent back for reuse), so every stateful stage hears the
  samples in order and in the pieces the decode made
  (`a_peak_read_in_stages_on_threads_is_the_peak_read_through_the_chain_on_one`, a convolver of each
  kind among them). The tail is flushed only when the walk reached its end, so a stop does not
  wait for it. The threads are the pass's own, not the crew's, since the crew's tasks are slabs of
  a fan and these are three long-running stages; `loudest_through` runs half the cores' worth of
  cuts, so its threads at most fill the cores and a stage that waits holds none. 60 s of
  stereo FLAC 16/44.1 `peak_through` 116 to 153 ms went to 50 to 75 ms (the decode alone is about
  60 ms), 96 kHz 24-bit 303 to 141 ms, and `loudest_through` over sixteen cuts 479 to 305 ms, best
  of 15 on a machine at a load of 20, six peaks and every print the same to the bit
  (`RESONATE_BENCH_SONGS=<folder> cargo bench -p resonate-analysis --bench through`,
  `RESONATE_BENCH_KEPT=<file>` keeps the answers to compare). **`print` takes Chromaprint to a
  thread of its own the same way** (the printer is not `Send`, so it is made there and the walk
  waits for how many frames it wants): 69 to 52 ms, 96 kHz 142 to 120 ms, the print as it was.
  `excerpt` stays on one thread: its decode is the 14 to 20 ms of it and the mono mix is two
  multiply-adds a frame, so a hand-off could hide only that mix.
- **A study keeps where the music sounds, per band.** `BandLevels::of(&spectrum)` sums the study's
  per-bin mean power into 29 third-octave bands (`BANDS`; edges at 25 Hz times `2^(n/3)`, band 0
  taking everything under 31.5 Hz and the last everything above its edge, a bin read at its own
  frequency and DC left out) and keeps each as a byte, half-dB steps below the loudest band
  (`SILENT` where the band held nothing above `FLOOR_DB`, so a silent song is all `SILENT`). It is
  derived from the spectrum, so a kept analysis, a study and `band_figures(sources, location, span,
  watch)` (one decode with the transform and the bank, for a study kept without them) agree
  (`the_bands_measured_alone_are_the_bands_a_study_keeps`); `track_studies.band_levels` holds the 29
  bytes and a row of any other length reads as unmeasured, so a later layout re-measures instead
  of misreading. The edges are absolute hertz, so a measure is good at any stream rate.
- **A study keeps each band's own peak beside its level, over moments.** `split::Splitting` runs in
  the study's decode (and in `band_figures`): per channel, 28 zero-phase low-pass filters, one at
  each band edge (four Butterworth biquads, an eighth-order Butterworth, run forward and then
  backward over the same samples, `1 / (1 + (f/fc)^16)` as the response, real and never
  negative), whose differences are the 29 bands, the first being the lowest low-pass and the last
  the signal less the highest. The bands therefore sum to the signal exactly, whatever the
  filters, and a tone is shared between its neighbours without any of it counted twice. The
  forward pass carries its state through the whole stream; the backward pass needs the future, so
  the stream is settled half a second at a time, each pass starting a fifth of a second past what
  it settles (the lowest edge's slowest pole has fallen to under a thousandth by then), and the
  first and last fifths are the stream mirrored (a zero extension would put a step in the lowest
  bands; an odd mirror a bias in them); a stream noted in pieces gives the peaks it gives whole
  (`a_stream_noted_in_pieces_has_the_peaks_it_has_noted_whole`). **What a bank holds does not grow
  with the rate.** The forward pass writes 224 bytes a frame (28 edges), and the settling needs a
  chunk and its margin of them, which is a time, so holding them all held 42 MB a channel at
  44.1 kHz and 180 MB at 192 kHz. Instead each chunk is cut into segments of about
  `FRAMES_A_SEGMENT` (2 048) frames (`Grid`, every segment of a chunk within a frame of the others),
  and the forward pass keeps, for each, the state it starts from (`Segment::before`) beside the
  samples heard since the oldest unsettled chunk. A segment's planes are kept only in one of the
  bank's own buffers, at most `PLANES_KEPT_AT_MOST` (65 536) frames of them (14.7 MB), made once a
  segment long and used again once read (`Keeping`); any other segment is passed forward again from
  its state when the settling reaches it (`passed_again`), the same steps over the same samples from
  the same state, so the planes and every figure are the ones kept planes give, bit for bit
  (`a_bank_keeping_no_planes_settles_the_bits_one_keeping_every_plane_does`). A bank holds about
  16 MB at 44.1 kHz and 22 MB at 192 kHz in slabs of a second, 10 and 16 MB in a quarter
  (`a_bank_holds_under_its_bound_at_any_rate`, `BYTES_A_BANK_HOLDS_AT_MOST` being 24 MiB), and the
  settling has up to four segments of each chunk in flight beside it. At 44.1 and 48 kHz in the
  background crew's quarter-second slabs every segment is kept and nothing is passed twice; in the
  whole machine's second about half the frames are passed again at 44.1 kHz and all of them at
  192 kHz, across the crew, which still left 5.1 at 192 kHz faster than holding every plane (its
  `band_figures` 0.43 to 0.36 s, CPU 3.5 to 2.6 s). The buffers are the bank's because buffers made
  and freed a segment at a time across the crew's threads left the allocator's arenas holding more
  than the bank did (a minute of 44.1 kHz stereo peaked about 40 MB higher). **The band tree**
  (`peaks::TREE`): 57 nodes, the whole signal first, then each node's bands halved down to each
  band alone, every node a contiguous run of bands, so its signal is the difference of two edge
  filters. **Tiles**: every twentieth of a second (doubling, pairs merged, past 16 384 tiles) keeps
  each node's peak, read at every sample and at the half-sample between (a cubic midpoint) of
  every channel, the loudest kept, then divided by the least a tone at the reach of the node's top
  band could show to those probes (`shortfall`), so the figure is the continuous peak or over it;
  the whole signal's peak is instead the true peak of the tile (`TruePeakMeter::at`, the decode's
  own meter, taken a tile at a time). **Moments** (`peaks::grouped`): each tile is widened to the
  loudest of each node over its two neighbours each way (a tenth of a second, so the fit's
  `G_near` may span a fifth of a second around a delay, `eq.md`), the tiles are paired down to at most 1 024, then gathered loudest
  first: a tile joins the moment it raises least (the largest rise of a node over the moment's,
  relative to the moment's, times the tile's whole peak over the song's), or starts one while
  fewer than `MOMENTS_KEPT` (8) stand; the tolerance a tile may raise a moment by is bisected to
  the least that leaves at most eight. A moment is the loudest of each node over its tiles, so
  every tile is held by one, and moments kept apart are moments that did not sound together
  (`a_burst_is_kept_apart_from_a_tone_heard_long_after_it`,
  `moments_far_apart_in_time_and_in_kind_are_kept_apart_and_quiet_ones_join_the_rest`). Eight
  were chosen by measure: on four twenty-second excerpts of released songs under eight curves the
  bound sat 3.55 dB over the decode on average with one moment, 3.35 with four, 3.28 with eight,
  3.23 with sixteen and 3.15 with thirty-two, under a tenth of a decibel for each doubling past
  eight. **Kept**: each moment is its loudest node as a `u16`
  (1/16 dB steps from -200 dBFS, rounded up) and each node a byte of quarter-decibel steps below it
  (rounded down, so the figure read is never under the one measured; 254 holds anything deeper
  than 63.5 dB below, 255 a node that held nothing); the moments loudest first, silent moments
  after: 472 bytes, then what came together (below): 554 bytes (`BAND_PEAKS_BYTES`),
  `track_studies.band_peaks`. A row of any other length reads as unmeasured, except the 472 bytes of
  a build before that figure (`BAND_PEAKS_BYTES_BEFORE_TOGETHER`), which `BandPeaks::from_kept` reads
  and a fit still weighs while the pass measures it again; `from_bytes`, which a landed answer goes
  through, takes only the whole shape. `Study::band_peaks` and the kept analysis (`WRITTEN_AS` 8) carry it, so a
  study from a recalled analysis keeps its peaks. `BandPeaks::at_once` makes the peaks of bands
  heard as one moment (each node the sum of its bands), for a caller that has only band peaks. The
  bank, the tree and the moments, with what came together (below), the meter, the spectrum and the
  decode, cost about 14 ms of one core a second of 44.1 kHz stereo audio (`band_figures` pinned to one
  core). `eq.md` has the bound it makes of them.
- **A study keeps what came together** (`coinciding::Coinciding`, in `Splitting`): the peak over the
  whole song of 80 weighed sums of four heights *at one instant*, the whole signal's magnitude and
  the envelope of each of three groups of bands (`GROUP_EDGES`: under about 126 Hz, up to about
  3.2 kHz, above it), every weight 0, a half or 1 (`weighing`), each channel on its own and the
  loudest kept. A group's answer is the bank's own (`group_passes`, the band-edge filters in closed
  form); its signal is analytic, from one transform of the channel's window and one smaller inverse a
  group (a window of about 1.5 s at 44.1 kHz, settling all but a fifth of a second each way, the stream mirrored past its ends as the bank's
  is), so a turned phase cannot raise a group over its envelope. The whole signal is read at the
  sample and between samples by a 32-tap filter (`read_at`; quarter samples to 48 kHz, half samples
  to 96 kHz, as the guard's meter folds), since a near-Nyquist hat swings between its samples, and any
  of the true peak left over is added to each sum by its weight. A group's envelope is held
  (`HELD_FOR_SECONDS`, 1 ms, 0.25 ms, 50 us, its points' own spacing rounded to whole passes) and the
  widest multiplied by `SHARPENED_BY_AT_MOST` (1.12): a curve of steady gain at most 1 can sharpen a
  wideband click by that much (the adversary below read 1.13 where its envelope read 1.03). The 81
  sums are a table of nine plus nine, so they are nine additions nine times a frame. Kept as a `u16`
  and a byte of eighth-decibel steps below it each, rounded up: 82 bytes. Its cost is inside the
  bank's 14 ms a second
  (`a_figure_never_reads_under_the_sample_it_was_weighed_at`,
  `tones_heard_at_once_add_where_their_groups_are_weighed_together`,
  `a_stream_noted_in_pieces_has_the_figures_it_has_noted_whole`).
- **Non-number samples are silence**: `normalised` maps float NaN/infinity to 0 before any builder
  (one would ride the K-weighting history to track end). Bit reading keeps native samples.
- **`Watching` stops a pass.** `Watch` is the window's; `EnrichProgress` implements it, so cancelling
  a lookup stops every study at its next block. `Error::Stopped` is no answer, not a failure.
- **`Doubling` bounds growth**: at the cap every column pair merges (`ENVELOPE_COLUMNS`,
  `SPECTROGRAM_COLUMNS`).
- **Spectrum: Hann transform of every channel but LFE**, bin = mean of channel powers. Not a mono mix
  (cancels opposite-phase stereo to silence → `NotJudged`; adds LFE rumble). Average skips windows
  under `SILENT_BELOW_DB`; `Spectrum::heard` = amount counted. Spectrogram axis linear;
  `Spectrogram::painted` writes a `Raster` through the caller's `Ramp` (theme stays in the window).
- **Bits in use = trailing zeros of all samples ORed**, beside declared depth, never instead; float
  depth = `BITS_A_FLOAT_CARRIES`.
- **Loudness BS.1770, range EBU Tech 3342, DR the TT meter's.** K-weighting derived per stream rate;
  channel weight by placement (`resonate_codec::Speakers::placements`, WAVE order if source names
  none): LFE 0, side `SURROUND_WEIGHT`, rear `SURROUND_WEIGHT` only with no side channel, rest 1.0.
  Matches `ffmpeg -af ebur128` to the tenth, 5.1 included (`tests/references.rs`, through `loudness`: stereo at 44.1, 48, 88.2, 96 and 192 kHz and 5.1 with rears or sides against ffmpeg, EBU Tech 3341's tone and gating cases, Tech 3342's range steps, a print at Chromaprint's own 11 025 Hz equal to `fpcalc`'s, and one seeded signal printed at 11 025, 44.1, 48 and 96 kHz against the strings committed in `tests/fixtures/prints.tsv`, which run without `fpcalc`: the 11 025 Hz one is `fpcalc`'s own, the others are this crate's, about one per cent of their bits from `fpcalc`'s since Rubato resamples where ffmpeg does, so a change to the filterbank or the rate conversion fails them in CI, which installs `chromaprint`). True peak = `TruePeakMeter::at(rate, ..)` (the engine
  guard's own interpolator, folding 4×, 2× or not at all by rate as the guard does, so study and
  playback agree about an over; `TruePeakMeter::new` is the 8× read the visualiser's meter has no rate for), stored `track_studies.true_peak`, handed
  to the player by `Library::hinting` (`audio.md`). **A study runs one such meter, not two**: `Metering`
  reads loudness and dynamic range alone, and the true peak is the largest of `Metered`'s tiles
  (`Split::true_peak`), since a tile's maximum is the exact maximum of every read the meter could not
  rule out and so the largest tile is the song's, bit for bit
  (`the_peak_of_the_tiles_is_the_one_a_true_peak_meter_reads_over_the_whole_song`); `LoudnessMeter`,
  the audition's, has no tiles and runs a meter of its own. Dropping the second meter took about
  0.1 s of one core from 46 to 60 s of stereo at 44.1 kHz (84 to 123 ms, the meter alone on two songs).
  **A read is skipped by a bound as well as by the running maximum**: where a sample above the
  maximum over the gain (`quiet_below`) has armed the window, a channel is read only when
  `Oversampler::bound_of_a_read` (the window's magnitudes weighed by each tap's largest weight over
  the phases, in f32, with `BOUND_MARGIN` of room) reaches the maximum; a channel under it cannot
  hold a read above the maximum, so the maximum is the one every read would give
  (`a_tile_taken_alone_peaks_where_reading_every_sample_of_it_does`). Two channels that both need
  reading are read as a pair, a bound that is not finite reads everything as before, and only the
  four- and eight-fold readers bound (`BOUNDED_FROM_PHASES`). `TruePeakMeter::take` also starts a
  tile's maximum at the loudest sample a read of it is centred on (a phase-0 read is the sample
  itself), so a restart no longer begins from nothing. Per-tile peaks stay exact, so a tile reads
  more than one maximum over the song does (the song-wide maximum skips what a tile's cannot): 60 s
  of stereo at 44.1 kHz, cycles of the meter taken a tile at a time, best of 12 on a loaded
  machine: six real songs 1 053, 1 107, 1 094, 1 067, 1 107 and 1 073 M before and 1 046, 902, 883,
  927, 897 and 978 M after (a loud master gains a little, a quiet one a fifth), a synthetic heavy-tailed
  quiet master 1 275 to 750 M net of its generation; a whole-song read of the same songs 8 to 20%
  faster. The answers are the same bit for bit on all of them.
- **Print = Chromaprint, first `PRINTED_FOR` only**: `rusty-chromaprint`
  `Configuration::preset_test2` (the AcoustID default), URL-safe base64, unpadded.
  `resonate_core::Chromaprint` carries it with whole-track length; lookups ask with the track's
  known length, else the print's. A printer refusing a stream: debug record, `print: None`, never a
  failed analysis.
- **A clip is signed, never printed**: AcoustID filters by a whole recording's `duration`, matches
  from its start. Listen asks Shazam and AudD; AcoustID only a file printed whole. `signature_of`
  writes Shazam's signature from the documented format: mono, 16 kHz via `Resampler` at `LowLatency`
  (in stages, halving the rate while it is over `LARGEST_STAGE_RATIO` times 16 kHz, since the
  resampler refuses a ratio past 32: a 705.6 or 768 kHz file is signed
  (`a_clip_at_a_rate_beyond_the_resamplers_reach_is_signed_in_stages`); a stage the resampler refuses is
  `Error::Signing`, never an empty signal),
  at most `SIGNED_SECONDS_AT_MOST` from the middle, as a `data:audio/vnd.shazam.sig;base64,` URI.
  `Signature::is_worth_asking` holds it to `FEWEST_PEAKS_A_SECOND`: `Shazam::signed` asks nothing
  about a steady tone or lone click, for Listen and `ByEar` alike.

## Tempo, key and energy

**The study's one decode also measures a tempo, a key and an energy, kept as `Study::feel`.** The
figures are core's (`Feel`: `Tempo`, a `Tonality` of a `MusicalKey` and a confidence, `Energy`),
since the library, the codec's tag writer, the binary and the window all read them and none may
see the others. Pure Rust, no model file; read by the search grammar, smart playlists and
suggestions (`library.md`'s *What a study measured is searched*) through its codes and neighbours
(`MusicalKey::code`, 0 to 23, majors first; `camelot`, `open_key`, `neighbours`, `parse`) and the
figures a whole number shown stands for (`Tempo::read_as`, `Tempo::beside`, `Energy::read_as`).

- **Tempo: `pulse::Pulsing`, one more stage of the crew, whole slabs in order.** A mono mix of the
  heard channels (the LFE left out) is cut into Hann frames of `points_for` (1 024 points to 48 kHz,
  doubling per doubling of the rate, so a frame is about 21 ms at any rate) hopping by half. Each
  frame's magnitudes are summed into quarter-octave bands from 30 Hz to 16 kHz (`flux_bands`), each
  band held at least 60 dB under the frame's loudest (`HEARD_BELOW_THE_LOUDEST`, so a pure tone's
  window leakage is no rhythm), log-compressed (`ln(1 + 1000·m)`) and its rise over the last frame,
  less `RISE_HEARD_FROM`, summed: the onset strength. The novelty is that strength less its mean over
  half a second, rectified and smoothed. Its autocorrelation, centred, is read as a *pulse* at each
  candidate tempo: the mean of the correlation at one to four beats (`MULTIPLES_WEIGHED`), so a
  tempo whose every beat lands wins over its half, whose odd beats find nothing. The candidates run
  60 to 200 BPM, coarse at 0.05 BPM weighed by a log-normal liking centred on 120 BPM an octave
  wide (`likeliness`), so the octave a listener taps wins a near tie; then refined unweighed to
  0.005 BPM within 3%, and doubled while twice the tempo pulses at least 90% as strongly. Fewer than
  8 s heard, a novelty that never rises, or a pulse under 0.1 answer no tempo (silence, a held tone,
  steady noise). Clicks at 60 to 199 BPM read within ±1 at 44.1 to 192 kHz with no half or double
  (`a_click_track_is_heard_at_its_own_tempo_and_never_half_or_double_it`), and a stage fed in pieces
  hears what it hears whole.
- **Key: the study's own `Spectrum`, no further transform** (`tonality::key_of`). Each bin from 200 Hz
  to 5 kHz adds its amplitude to its nearest pitch class, weighed by `cos²` of how far off the
  semitone it lies; the twelve classes are correlated (Pearson) against Temperley's major and minor
  profiles rotated to each tonic, and the best of the 24 is the key, its correlation (at least 0)
  the confidence. Temperley's profiles, not Krumhansl–Kessler's: on a mean spectrum the dominant's
  harmonics lift the fifth and its leading tone, and Krumhansl–Kessler's flatter profile reads an A
  minor progression over a kick and a hat as E major, where Temperley's reads it A minor.
  A mean spectrum holds no time, so a song that modulates reads as the key it spends longest in.
- **Energy: one figure from the same mono mix** (`Pulse::energy`): half its loudness (RMS from
  −35 dBFS, 0, to −9 dBFS, 1), a quarter its onset density (peaks of the novelty more than a
  standard deviation over its mean, at least 0.1 s apart, eight a second reading 1) and a quarter its mean onset strength, each
  clamped to 0 to 1; silence answers none. Shown as `Energy::on_a_scale_of_ten`, kept as the fraction.
- **`feel` measures them alone** (the spectrum's transform and the pulse, no bank, meter or verdict)
  for a study kept before they were (the desktop's `felt_now`, a phone's `feel_the_unfelt`,
  `mobile.md`), and reads the same figures the whole study reads
  (`the_feel_measured_alone_is_the_feel_a_whole_study_keeps`). `FELT_UNDER` names the method beside
  `JUDGED_UNDER`, starting at 1; a change that moves the figures raises it, and every study kept
  under another is measured alone again.
- **Cost: lost in the noise of a whole study.** `cargo bench -p resonate-analysis --bench study` on
  its synthetic minute of 44.1 kHz stereo read 0.97 s wall and 6.1 s CPU for a study (1.01 s and
  6.1 s to analyse) before, and 0.99 s and 5.9 s (1.05 s and 5.7 s) after on a run as quiet, runs on a
  busy machine spreading 5.7 to 7.6 s CPU with nothing changed; the pulse stage fed that minute by
  itself takes 19 ms and its tempo and energy 1 ms, and the key reads a spectrum already made.
- **Tested on synthetic and encoded songs**: a 30 s A minor progression at 126 BPM, a kick and a
  hat on every beat, is heard at 126 ± 1 BPM in A minor (`a_song_studied_is_heard_at_its_tempo_in_its_key_and_with_an_energy`),
  and so is its AAC encoding and a 96 kHz FLAC of it resampled by ffmpeg
  (`a_song_encoded_or_resampled_by_ffmpeg_keeps_its_tempo_and_its_key`, under
  `RESONATE_ANALYSIS_REFERENCES_TESTS`).

## What the window drew is kept

**Per-file, forgotten when the file changes.** `KeptAnalyses`: one file each in
`$XDG_CACHE_HOME/resonate/analyses` (given to the window's `Player` by `Player::keeping_analyses`),
named by FNV-1a of path, span, size, mtime; where only a vault object serves the row, path and span
(`NO_FILE_STANDS`). The key (`KeptAnalyses::key_of`) is taken once, before the decode: `Player::analyse`
asks with it and keeps what it decoded under it, so a file changed mid-decode keeps the old bytes'
analysis under the old key, which nothing asks for again
(`a_file_changed_while_it_was_decoded_is_not_kept_under_the_key_it_has_now`). Another
`JUDGED_UNDER` stamp reads as nothing; judgement is unwritten (`read` runs `judged` over the kept
spectrum, levels and `Steps`). Reader trusts no shape: envelope with no lanes, over `ENVELOPE_LANES`, or
columns of no frames → nothing. An entry another version wrote (magic right, another `WRITTEN_AS` or
`JUDGED_UNDER`, `written_by_another_version`) is passed over and left, so a dev build and the release do
not erase each other's cache; any other unreadable file is deleted
(`another_versions_entry_is_passed_over_and_left_and_this_versions_corrupt_one_is_removed`); writes staged (`<pid>-<n>.staged`,
under `writer::Held`) + renamed; `trim` sweeps what a dead writer staged, counts what a living one is
writing, and drops least lately used past `KEPT_BYTES_AT_MOST`
(`what_a_dead_writer_staged_is_swept_and_a_living_ones_is_counted_and_left`). Cache failure = debug
record + decode. Headless commands keep nothing.

## The verdict

`verdict.rs` is pure: `Weighed` (codec, rate, declared depth, float flag, spectrum, levels, every
grid's `Steps`) →
`Judgement`: `Verdict` (`Genuine`, `Suspect`, `Fake`, `Lossy`, `NotJudged`) + typed `Finding`s.
`JUDGED_UNDER` names the heuristic and starts at 1 with 0.1.0 (as the kept analysis's `WRITTEN_AS`
and the library's baseline do); once released, bump it by hand when its answer or a stored measure
could change (stored studies and kept analyses are weighed against it).

- **Wall = steep drop to a floor that stays.** 100 Hz bands up to `TOP_GUARD`. An edge is a wall
  where the mean of the bands 1 kHz..200 Hz below is `WALL_DB` over the mean from 200 Hz above to
  the top, *and* `WALL_DB` less `WALL_FLOOR_SLACK_DB` over the loudest of those (a gentle slope isn't
  one). Cutoff = steepest edge of the highest run of walled edges.
- **Looked for in the average and in what a quarter of windows stay under**: in loud masters decoded
  from lossy, clipping splatter fills the average above the lowpass while the wall stays in every
  unclipped window. `Spectrum::typical` = each band's `TYPICAL_QUANTILE` off a per-band histogram;
  `judged` runs `wall_in` on both, `lower_of` takes the lower
  (`a_wall_splattered_above_by_clipping_is_still_found`).
- **A lone wall is a doubt; `Fake` takes a lossy signature.** An FM air-check, a 32 kHz DAT master
  carried at 44.1 kHz or a lathe-filtered needle-drop walls its spectrum where an encoder would, so
  a wall alone answers `Suspect`, its verdict worded as a doubt, wherever it stands. `Fake` is
  answered only by what a codec or a padding leaves: quantiser steps or intensity-stereo coupling
  (below) and padding (`lone_walls_at_cd_rate_are_suspect_and_the_same_walls_on_aacs_steps_are_fake`
  and its 48 and 96 kHz twins pair a wall at 18, 19, 19.5 and 20.5 kHz with the same wall on AAC's
  steps, synthesised in the test).
- **Position = how the wall is worded** (`WallReading`, from the cutoff and the file's own rate):
  at/under `LOSSY_CEILING_HZ` `LossyEncode` with a `LossyGuess` (LAME's lowpass table); up to
  `SUSPECT_CEILING_HZ` `HighBitrateEncode` (≈ a low anti-alias filter); above, `AntiAliasFilter`.
  Both encode readings answer `Suspect`. Above 48 kHz, weigh against rates it could be upsampled
  from (at most half its own): a wall at or under one's Nyquist plus `UPSAMPLE_SLACK_HZ` adds
  `Upsampled`, worded as a likeness, and answers `Suspect`. Under 44.1 kHz the ceilings are
  unreachable: a wall at/above `ANTI_ALIAS_EDGE` of Nyquist is `AntiAliasFilterOf` the rate, worded
  by it (*the anti-alias filter of 32 kHz audio*), `Genuine` and no guess; lower is read as an
  encode; no wall: content reaching the edge `Genuine`, else `NotJudged`
  (`a_lossless_file_at_a_low_rate_is_judged_against_its_own_anti_alias_edge`,
  `a_wall_is_worded_by_what_stands_there_at_the_files_own_rate`,
  `the_wall_of_a_32_khz_file_is_worded_as_its_own_rates_anti_alias_filter`). The window ranks an
  encode reading and `Upsampled` a caution, a codec's steps and padding a fault.
- **No wall is not a pass.** Content past `SUSPECT_CEILING_HZ` (hi-res: past where the highest
  possible source rate would end) within `CONTENT_WITHIN_DB` of the 1-4 kHz level: `Genuine`; fading
  below that: `NotJudged` (old/band-limited masters fade like transcodes).
- **Unjudgeable stays unjudged.** Lossy codec: `Lossy` whatever the spectrum, wall still reported.
  DSD: `NotJudged` (decimator draws its own wall). A codec's steps answer `Fake` behind their own
  counts. Under `HEARD_AT_LEAST` (5 s) of loud audio nothing else is judged, padding included: it
  is still reported, since a short clip's few samples prove too little
  (`a_short_clip_padded_into_twenty_four_bits_is_not_judged_on_its_padding`). Past it, padding
  answers `Fake` without the spectrum. Identical channels, clipped runs, DC offset: findings only.
- **A decode of a lossy codec lands on that codec's quantiser steps** (`steps.rs`, `granules.rs`,
  `weighing.rs`; `Finding::QuantiserSteps { coding, resampled_from, lattice }` → `Fake`). AAC and
  MP3 store each transform coefficient as `sign · q^(4/3) · 2^(k/4)` (AAC's scale factor, MP3's
  global gain, scale factors and subblock gain are all quarter-octave steps), and Vorbis as a small
  integer residue times a floor read from `FLOOR1_inverse_dB_table`, a geometric table of
  `VORBIS_FLOOR_OCTAVES_A_STEP` (0.0908) octaves a step. Re-taking the encoder's own transform on
  its own grid gives back the coefficients the decoder summed, 16-bit rounding aside, so the
  phase of `log2|c|` against that step sits at one place for the smallest levels whatever the
  band's gain, where a recording's coefficients spread over the circle; the mean of the phases
  (the *lattice*) measures it. `Phases` looks the phase up from a float's mantissa (top
  `MANTISSA_BITS`) and exponent. Vorbis is read at `VORBIS_TURNS_A_FLOOR_STEP` (2) turns a floor
  step, the second harmonic, since `log2(r)/0.0908` is near a whole turn for residues 1, 2 and 4
  and near a half for 3, 5 and 6 (q10 read 0.0131 on the fundamental, 0.035 on the harmonic).
  MP2 and Opus are not on log steps and are read otherwise (below). First two channels, lossless
  codecs only.
- **A coefficient counts by how far it stands above the 16-bit rounding.** Each carries a weight
  that rises as a smoothstep in `log2|c|` over a `Ramp` (`unit` the grid's 16-bit step in its own
  coefficients, `from` and `to` in octaves above it: AAC and Vorbis 3 to 7, MP3 2 to 6 with a unit
  of 0.535), so rounding noise and the dither on it (a triangular one at 16 times the usual scale
  still leaves the lattice) weigh nothing and a loud coefficient, whose rounding is a small share
  of its size, weighs one. The lattice is `|Σ w·phase| / Σ w`, and `Steps::coefficients` is the
  *effective* count `(Σ w)² / Σ w²`. A smooth ramp has no edge in the lattice's period, which a
  hard floor does: a floor of 8 steps biased quiet genuine tracks to 0.03-0.09 at every offset.
  Digital silence (`SILENT_COEFFICIENT_UP_TO`, 1/4 096 of a 16-bit step) carries no weight. The
  weights lifted the lattice where it had been diluted by rounding noise (faac at 64 kbps from 3
  to 12 of 36 found on the ramp alone, before the kinds) and left every genuine source at 0.01 at
  most.
- **A frame may be any block the encoder chose, so each is taken as the strongest of its kinds.**
  `Grid::KINDS` blocks are tried at every frame and the one with the largest `|Σ|² / Σ w²`
  supplies the frame's sum. A choice made on magnitude alone leaves the sum of a recording
  zero-mean (the phase is untouched), so the null only grows about 1.4 times in noise, while the
  lattice stops being diluted by frames of another shape: faac and fdk AAC take eight short blocks
  in three of four frames of a loud master (one measured stretch of 300 frames: 14 long, 30 start,
  30 stop, 226 eight short), which is why the long-block lattice of faac at 160 kbps read 0.001 on
  10 of 36 sources and the same sources read 0.24 to 0.78 with every kind. `Aac` has four kinds
  (long, start, stop, eight short blocks of 128 lines with a 256 window at 448 + 128k, the short
  window's slope the long window's family, KBD alpha 6 in the short KBD family) under both window
  families; `Mp3` has four (normal, start, stop from the standard's windows, and three 12-sample
  windows of 6 lines in each subband, with no alias butterflies and a gain of 3 so the lattice
  stays in phase with the long blocks, since the decoder's unscaled inverse transform gains
  `n / 4` for `n` 36 and 12); Vorbis has one. A control that lands on the short-block grid would
  read the lattice again (a half frame, 512, is four short hops), so `Aac`'s control is 576 off.
  Verified on synthetic streams through long, start, stop and eight short blocks in AAC and every
  block type in MP3 (`coefficients_on_the_steps_are_found_through_long_start_stop_and_eight_short_blocks`,
  `lines_on_the_steps_are_found_whatever_block_types_the_granules_run_through`).
- **One search and confirmation, one `Grid` per coding.** `Stepping<G: Grid>` holds the stage
  machine; a grid names its hop, the residues searched, the span a frame reads, its lines, its
  window shapes, its block kinds, the control's shift, the frames a search and a confirmation take
  and whether mid and side are weighed. Neither the frame offset nor the window is known (a decoder
  trims its priming, a cut starts anywhere), so the search tries every residue under every shape
  over `FRAMES_A_SEARCH` frames at `SEARCHES` (4) busy places `SEARCHED_EVERY_SECONDS` apart (a place
  with under `BUSY_SHARE` of its coefficients counted is skipped, at most
  `TRIED_FOR_EACH_SEARCH_AT_MOST` places a search tried), ranks by `|Σ|²/Σw²`, then confirms the
  best `CANDIDATES` over `CONFIRMED_FRAMES` together with a *control* `CONTROL_SHIFT` off the same
  grid.
  - `Aac`: 1 024-line MDCT, sine and Kaiser-Bessel (α 4) windows, every 1 024 residues, 4..16 kHz
    in L, R, mid and side (a band may be coded either way), 4 frames a search, 400 confirmed,
    control 576 off, rates up to 96 kHz. **Scale-factor band norms are read beside the lines** at
    44.1 and 48 kHz (`LONG_SCALE_FACTOR_BANDS`, 49 bands; `SHORT_SCALE_FACTOR_BANDS`, 14 a window),
    at 22.05 and 24 kHz (`HALF_LONG_SCALE_FACTOR_BANDS`, 47 bands; `HALF_SHORT_SCALE_FACTOR_BANDS`,
    15) and at 16 kHz (`SIXTEEN_LONG_SCALE_FACTOR_BANDS`, 43; `SIXTEEN_SHORT_SCALE_FACTOR_BANDS`,
    15): perceptual noise substitution fills a band with
    noise scaled to a norm of exactly its scale factor, `2^(k/4)` on the lines' own lattice, so the
    noise lines are free but the band's norm is on the steps (one faac `-q 100` master: its lines read
    0.034 over 412 000 effective, the norms of its bands 0.34 over 26 000, the genuine source 0.007).
    Each whole band inside the grid's span gives `‖band‖` in L, R, mid and side as one observation
    weighed `SCALE_FACTOR_BAND_WEIGHT` (4). A coded band's norm is `S·√Σq^(8/3)`, on the lattice at
    another phase than a q-1 line (two lines of 1 sit a whole step over one), so the norms are summed
    apart from the lines: a `Tally` carries the lines' resultant and the norms' (`Tally::banded`),
    and its lattice is `(|Σ lines| + |Σ norms|) / Σ w` (the effective count over both). Summed into
    one resultant, ffmpeg's AAC at 128 and 256 kbps lost a master whose norms and lines point apart
    (0.46 read 0.037); norms of dense bands alone (nine of ten lines heard) found 33 faac `-q 100`
    masters, all of them 36.
  - **Dual-rate HE-AAC v1 (`HalfRateAac`, behind `Halved`)**: HE-AAC v1 (including faac 2.2's
    default `auto` profile up to 32 kbps/ch at 44.1 and 48 kHz and 12 kbps/ch at 32 kHz, or `-q` up
    to 75) codes an AAC-LC core at half the output rate and synthesises the upper half with SBR in
    a 64-band QMF bank, so a full-rate 1 024-line MDCT misses the 2 048-sample core hop completely
    (faac 2.2 at 64 kbps read 0.0027 on `Aac`). At 32 to 48 kHz
    (`LOWEST_DUAL_RATE_AAC..=HIGHEST_DUAL_RATE_AAC`), `Halved` runs a streaming linear-phase
    halfband lowpass (`halfband_taps`, `HALFBAND_PAIRS` 20, `HALFBAND_BETA` 9.5, 79 taps, flat to
    `HALFBAND_FLAT_TO` 0.85 of a quarter of the sample rate with 90 dB stopband against SBR
    aliasing) once per stream and feeds `Stepping<HalfRateAac>` at full rate: hop and residues
    `2 * AAC_HOP` (2 048, so both even and odd decimation parities after QMF delay or arbitrary
    cuts are searched; a 2:1 decimation on one parity alone drops an odd-trimmed decode from 0.200
    to 0.002), span `4 * AAC_HOP` (every second sample handed to `Aac::within` at `rate / 2`),
    `HALF_AAC_FROM_HZ` (2 kHz) to `HALF_AAC_TO_HZ` (10 kHz) capped at `HALFBAND_FLAT_TO` of the
    core Nyquist, both window shapes, `AacBlock::Long` and `AacBlock::Eight` during
    `SEARCHES_HALF_RATE` (2) searches and all four block kinds over 200 confirmed core frames
    (~9.3 s at 44.1 kHz), control `2 * Aac::CONTROL_SHIFT` (1 152) off, reporting the stream's
    native rate (`resampled_from` is `None`). Rates above 48 kHz are left out so an 88.2 or 96 kHz
    stream upsampled from 44.1 or 48 kHz AAC-LC is still reported as resampled by `BROUGHT_BACK_TO`
    rather than native (`dual_rate_aac_core_is_found_at_even_and_odd_offsets_through_high_band_noise_and_free_ones_are_not`,
    `dual_rate_aac_weighs_only_sbr_rates_and_free_signals_stay_below_the_floor`).
  - `Mp3` (`granules.rs`): the hybrid filterbank of ISO 11172-3 run forward: the polyphase
    analysis with the standard's window (`SYNTHESIS_WINDOW`, Table B.3's integers over 65 536,
    divided by 32; the 64-row matrixing folded to 32 terms), the 18-line MDCT of 36 subband samples
    under the block window with odd subbands' odd samples inverted, then the encoder's
    alias-reduction butterflies on the long kinds (without them the lattice drops to a third).
    576 residues, 6..20 kHz in L, R, mid and side (MP3's mid and side are `/√2`, two quarter-octave
    steps from ours), 4 granules a search, 400 confirmed, control half a granule off, rates up to
    48 kHz. Only the subbands the band reaches (and one either side for the butterflies) are
    computed; polyphase vectors are kept by position (`AHashMap`, cleared after each search and
    run, at most `VECTORS_KEPT_AT_MOST`) since neighbouring residues, granules and kinds share 35
    of 36.
  - `Vorbis`: 2 048-sample blocks under Vorbis's power-sine window, L and R only (square-polar
    coupling is lossless on residues, so each channel is floor times integer). A short block run
    shifts the long-block grid by a multiple of 128 (a long-short hop is 576, short-short 128), so
    the grid is stepped every 128 samples over 128 residues: one frame in eight lands on a long
    block, which dilutes the lattice but keeps the grid across transients. 4..16 kHz, 32 frames a
    search, 1 600 confirmed, control 64 samples off, rates up to 48 kHz.
  - `Mp2` (`subbands.rs`): Layer II keeps each subband's 36 samples a frame as three *parts* of 12,
    each part's samples `sf · 2m / n` for a scale factor `sf = 2^(1 - i/3)` (`i` 0..62) and a
    class of `n` levels (3, 5, 7, 9, 15, 31 ... 65 535, `m` within ±(n-1)/2), a linear grid per
    part with a step from a table. The polyphase analysis `Mp3` runs (`granules::Polyphase`, its
    vectors kept by position for both) gives back the decoder's subband samples in its own units,
    so a part is *on the steps* where some class and one of the scale factors within an octave
    above its peak (`SCALE_FACTORS_ABOVE_THE_PEAK`) puts every sample within
    `OFF_THE_STEP_AT_MOST` (0.1) of a level, the peak at a level the class has and at least
    `SPOKEN_LEVELS_AT_LEAST` (3) samples off level zero: one spike among near-silent samples sits
    on any coarse grid (a synthetic free stream read 0.035 without that), and a part whose peak is
    under `PEAK_COUNTED_FROM` (32 sixteen-bit steps) is not counted. The lattice is the share of
    counted parts on the steps (`Tally::counted`) and `coefficients` the parts counted; there is
    no phase. 384 residues (32 polyphase offsets times 12), 0..20 kHz (subband 0 to the last coded
    one), L and R, 12 parts a search, 1 200 confirmed, control half a subband sample (16) off,
    rates up to 48 kHz (`subband_samples_on_a_scale_factors_levels_are_found_at_any_offset_and_free_ones_are_not`).
  - `Opus` (`celt.rs`): CELT codes each band's energy (log2 of the band's norm less
    `ENERGY_MEANS`, RFC 6716's table) as `α·max(E_before, -9) + Σ (1 - β)·q_lower + q + f`: a
    prediction from the same band of the frame before (α 0.5, β 0.2 between frames of 20 ms; α 0,
    β 0.15 in an intra frame), the integer coarse steps `q` of the bands below, its own `q`, and a
    fine offset `f` of `(k + 0.5) / 2^B - 0.5` for `B` fine bits (plus one finalising bit), and the
    decoder scales each unit-norm band shape to that energy exactly. So the decode is
    pre-emphasised again (`1 - 0.85 z^-1`), taken through CELT's 1 920-sample MDCT (960 lines, 120
    overlap under its power-sine window, 420 zeros each side) or its eight 120-line short blocks,
    each band's energy measured (`SCALE_OCTAVES` 1.25 between our orthonormal transform and
    CELT's), the frame before taken the same way, and the residual rebuilt band by band with each
    `q` the rounding of what is left: `f` is then a multiple of 2^-(B+1), whole turns at
    `TURNS_AN_ENERGY_STEP` (32) turns an energy step for any `B` up to 4. The phase of `32·f` is the
    lattice, each band weighed by how coherent its phase stays under the 16-bit rounding of its
    lines (`Energies::of`): the rounding moves the band's log2 norm by about `1 / (ln 2 · √lines
    · 2^over)` octaves for a norm `over` octaves above the rounding's, `σ` turns at
    `TURNS_AN_ENERGY_STEP` times `ROUNDING_NOISE_TURNS` (0.25), and the weight is the mean cosine
    of that Gaussian phase, `exp(-2π²σ²)`, so a wide band reads from a few octaves over the
    rounding where a one-line band wants more (the smoothstep 6 to 10 octaves over it read none of
    a quiet master). Eight kinds (the frame before long or short, this one long
    or short, inter or intra), searched on the long inter kind alone (`Grid::searched`), 960
    residues, 21 bands up to 20 kHz, L and R, 16 frames a search, 400 confirmed, control 540 off;
    48 kHz only, the rate every Opus decoder gives
    (`band_energies_on_the_coarse_and_fine_steps_of_their_prediction_are_found_and_free_ones_are_not`).
  - **The best Opus candidate is confirmed again with the pitch post-filter undone**
    (`Grid::UNDOES`, `Grid::undone`, `Pass::Undoing`; `celt::Undoing`, `pitch.rs`). A decoder runs
    a comb `y(n) = x(n) + G·Σ taps·y(n - T ± k)` over each frame's output (RFC 6716 4.3.7.1; `T`
    15..1 022, `G` = 3/32 times 1..8, three tapsets) before the de-emphasis, so a filtered frame's
    band energies are off their steps by far more than a fine step (with libopus at complexity 5
    and over, a loud master read 0.10 where complexity 4, which has no pre-filter, read 0.90). The
    re-emphasised decode is the comb's output, so `x = y - G·Σ taps·y(n - T ± k)` (FIR on what is
    held) gives back what the MDCT coded. In the output frame the previous frame's filter holds
    the first 120 samples, the two cross over the next 120 under the square of the overlap window
    (`own_share`) and the frame's own holds the rest and the next frame's first 120, so a frame's
    energies want its filter and the one before: each confirmed frame is a link in a chain
    (`Undoing::next`, broken by any other position or `forget`), the filter chosen for one frame
    the one undone over the next one's start and its energies the next one's prediction. The period
    is found as the encoder found it, from the decode: `Pitch` is libopus's pitch analysis
    (`pitch_downsample`'s halving, fourth-order whitening and added zero, `pitch_search`'s coarse
    and fine correlation and `remove_doubling`'s submultiples, continuity on the previous period
    and gain) over the 1 024 samples before the frame's own region and the 960 of it; it gave the
    period the stream carried in 61% of filtered frames and within 2 in 90% (read from libopus's
    `OPUS_GET_PITCH` on one master). Candidates are no filter and each period within
    `PERIODS_EITHER_SIDE` (2) of it under every tapset and each gain up to one step over the
    encoder's own (`0.7·` the analysis's gain, quantised as libopus quantises it), and no filter
    at all where that gain is under `ENCODER_FILTERS_FROM` (0.2, libopus's lowest threshold for
    turning its pre-filter on; without it loud white noise read a significance of 4.1); the frame takes
    the one whose energies sit strongest on the steps (`|Σ|²/Σw²`), over two histories where the
    previous frame was filtered: the chain's, and a fresh one with no filter before, so a wrong
    choice does not stay wrong (the chain alone found 0.03 on a master the oracle's periods read
    0.69 on; the fresh history put it at 0.40). The comb is linear, so each lag `T - 4..T + 4` is
    one MDCT of the shifted, crossfaded signal, a candidate's spectrum is the tapset's sum of
    them, and each gain's band powers are `‖h‖² - 2G⟨h, c⟩ + G²‖c‖²`. The choice among about a
    hundred candidates lifts chance on a genuine source (significance 3.2 at most before, 4.1 with
    the undoing, under the verdict's 12; any gain at all read 6.5),
    and the undone reading replaces the plain one only where its lattice is higher. The search stays
    plain, so `Opus` takes 16 frames a search (8 left a 64 kbps master and one decoded to 44.1 kHz
    on another offset, though undone at its own it read 0.29 over 14 000 bands).
- **An Opus decode is also read by its intensity stereo** (`celt::Coupling`, `Tell::IntensityStereo`,
  `Finding::IntensityStereo`). Above a band chosen by bitrate (band 15, 5.6 kHz, at 64 kbps in
  libopus; band 19 at 128) CELT codes one shape per band for both channels and scales it to each
  channel's energy, so on CELT's own frames the two channels of each such band are exactly
  proportional, to within the 16-bit rounding, where a recording's channels are not, and off those
  frames the bands of neighbouring frames (each with its own ratio) blur together. `Coupling` is a
  grid like the others (pre-emphasis, the long 1 920-sample MDCT, 960 residues, 16 frames a search,
  `COUPLED_FRAMES_CONFIRMED` (1 000) confirmed, control 540 off; 48 kHz, two channels,
  `Grid::PAIRED_ONLY`) whose observation is a *cell*, one band of one frame from band 8 (1.6 kHz)
  up: it is counted where the rounding would decorrelate the band by at most
  `COUPLED_ROUNDING_AT_MOST` (0.05; `ROUNDING_POWER` 1/12 a line, shaped by the pre-emphasis, over
  each channel's power) and is *coupled* where `1 - ⟨L,R⟩² / (‖L‖²‖R‖²)` is within
  `1 + PROPORTIONAL_WITHIN_SPREADS·√(2/(d - 1))` (3 spreads) of that rounding, `d` the band's lines:
  on CELT's frames the decorrelation is the rounding's alone, a chi-square of `d - 1` degrees whose
  mean is that rounding (it read 0.99 to 1.04 of it at the median in bands 18 to 20 of a decode),
  so a wide band is held close and a narrow one is given room. A flat 4 roundings let a source
  whose ratios hold steady from frame to frame read nearly as coupled off the grid as on it.
  **A clipped decode keeps its frames**: the samples at full scale inside the window
  (`FULL_SCALE_FROM`) are unknown, but their error reaches each band only along the transform of
  an impulse at each (pre-emphasised and windowed, a table built once, `impulses`), so each band of
  both channels is taken out of the span of those impulses (a factor of their Gram matrix, columns
  within `SPANNED_WITHIN` of the span skipped) and what is left is still proportional, the rounding
  scaled to the lines left (`a_clipped_samples_lines_are_the_transform_of_its_impulse`,
  `channels_coupled_on_each_frame_are_found_through_a_decode_that_clips`); a band with more such
  samples than `CLIPPED_SHARE_OF_A_BAND_AT_MOST` (a half) of its lines is not counted. It costs
  only where a sample clips: a 64 kbps decode with 6% of its samples at full scale took 9.0 s of a
  pinned core to study where it took 4.3 s.
  `Steps::lattice` is the share coupled, `control` the share off the grid, `coefficients` the cells.
  A recording whose highs are near mono is coupled as much off the grid as on it, so the verdict
  takes the excess: `COUPLED_CELLS_AT_LEAST` (2 000), the share at least
  `COUPLED_OVER_ITS_CONTROL_AT_LEAST` (0.05) over its control and that excess
  `COUPLED_SIGNIFICANCE_AT_LEAST` (12) times `√((p(1-p) + c(1-c)) / n)`, the spread of two
  independent shares (the two are read on the same frames, so the true spread is smaller)
  (`channels_proportional_band_by_band_on_each_frame_are_found_and_proportional_everywhere_are_not`,
  `channels_coupled_on_opus_frames_are_fake_only_well_over_their_control_and_counted`). The pitch
  post-filter is not undone for it: the same comb runs on both channels, and a master encoded at
  complexity 4, with no pre-filter, read the same. Measured on 523 library tracks (every one of
  80 s or more; 40 s from 0:40; 516 lossless, 7 that are Opus files in the library), libopus at 64
  kbps decoded to 16-bit FLAC, the band energies found 492. The coupling as it was (a frame with any
  sample at full scale counted nothing, 4 roundings, 400 frames) found 443, 519 with the energies;
  the 4 missed were two loud masters whose decode clips (6% and 1.5% of samples at full scale,
  1 328 and 1 702 cells left once the clipped samples were taken out), one whose source is near
  mono above 2 kHz (0.42 against 0.33, 9.1; it clips 0.1%, and taken out it read 16.5) and one whose
  source holds its ratios steady in the top bands (0.26 against 0.18, 8.4). The clipped samples
  taken out found 519 by the coupling alone (none lost); the spreads lifted the steady one to 11.8;
  1 000 frames found all 523 by the coupling alone (with 4 roundings 523 too, the weakest at 15.2;
  with the spreads the weakest at 21.3, the next 28.4). The 516 lossless sources, the same 40 s not
  encoded, read a coupling significance of 1.81 at most (1.43 as it was) and none was called on it
  or by the energies; the 7 Opus files read 25.9 to 48.0 where they carry intensity stereo (one
  carries none and is called by its energies). The
  other figures looked at on the decode, on the way: a sine-window STFT of the same bands, with no
  grid, reads intensity bands 0.002 to 0.03 apart, under most recordings' 0.1 to 0.9 but over a
  near-mono source's 0.001, so without the grid's control it would call genuine near-mono masters;
  PVQ's pulses show in the shapes of a few bands (lines of equal magnitude or zero) but only where
  the band has few pulses and no spreading, and were not weighed.
- **A decode taken to another rate is weighed brought back.** `Weighing` runs the three grids at
  the stream's rate and feeds the first two channels through a `Resampler` (`Quality::LowLatency`,
  linear phase) to each rate in `BROUGHT_BACK_TO`, running `Aac` and `Mp3` there at
  `SEARCHES_RESAMPLED` (2) places: 44.1 kHz to 48, 48 to 44.1, and 88.2, 96, 176.4 and 192 kHz to
  both CD rates (a lossy CD-rate stream played out at a hi-res rate keeps its grid however the
  upsampler's wall was hidden). A linear-phase round trip puts the grid back on whole samples and
  its passband leaves 4..20 kHz as it was: ffmpeg's AAC at 256 kbps read 0.364 decoded and 0.364
  brought back from 48 kHz. Each grid stops taking samples once done, so only the first 20 s or so
  are resampled. A `Steps` carries its `coding` and the `rate` its grid stood at; a rate other than
  the stream's is `resampled_from`. A decode downsampled below the rate it was coded at keeps its
  grid below the new Nyquist, so 16, 22.05, 24 and 32 kHz are brought back to both CD rates too:
  the lines the downsampling cut are silence there and weigh nothing, and the rest are as decoded
  (ffmpeg's AAC at 256 kbps, LAME at 192 kbps and twolame at 256 kbps taken to 32 kHz were found
  in 36 of 36 each, lattice up to 0.45 and 0.50, where none had been; the sources taken to 32 kHz
  in none). `Mp2` and `Opus` run brought back as `Aac` and `Mp3` do.
- **Taken at a lattice per coding, over its control, over enough coefficients.** The verdict takes
  a grid at `AAC_LATTICE_AT_LEAST` (0.02), `MP3_LATTICE_AT_LEAST` (0.02),
  `MP2_LATTICE_AT_LEAST` (0.02), `VORBIS_LATTICE_AT_LEAST` (0.012) or `OPUS_LATTICE_AT_LEAST`
  (0.05), `LATTICE_OVER_ITS_CONTROL_AT_LEAST` (4) times its control,
  `STEPPED_COEFFICIENTS_AT_LEAST` (20 000 effective; `STEPPED_GROUPS_AT_LEAST`, 2 000, for MP2's
  parts and Opus's band energies, each a group read whole) and `LATTICE_SIGNIFICANCE_AT_LEAST` (12) over
  `1 / √coefficients`: a periodic or synthetic signal that happens to cluster does so at every
  offset, which the control refuses, and a lattice among few coefficients is chance, which the
  significance refuses (a genuine track read 0.019 on 21 000 effective coefficients, a significance
  of 2.8; a real MP3 rip reads 0.023 on 300 000, 12.6). Every grid's `Steps` is kept in the study
  and the kept analysis (`WRITTEN_AS` 8, the feel after the peaks; 7: each `Steps`' `Tell` named after its coding; 6: the peaks without what came together; 5: the peaks over moments after the print; 4: one moment; 3: a count, then coding name,
  rate, lattice, control and coefficients each, the last now the effective count); `track_studies`
  stores only the verdict (no basis column), so the change moved `JUDGED_UNDER` to 4 and every
  study is weighed again; MP2, Opus and the low rates brought back moved it to 5, the post-filter undone and the band norms to 6, the intensity-stereo coupling to 7, its clipped samples taken out, its spreads and its 1 000 frames to 8, a lone wall answered `Suspect` and padding judged only where enough was heard to 9 (`a_lone_wall_kept_as_fake_under_the_last_heuristic_is_studied_again_and_reads_as_suspect`), and dual-rate HE-AAC and the half-rate scale-factor band norms to 10. Cost: about 3 s of one core a 44.1 kHz FLAC (a study less `band_figures`, pinned to one core), fixed
  whatever its length, since every grid is done within its first 20 s and the coupling within its first 30 (`coefficients_on_the_quantiser_steps_are_found_at_any_frame_offset_and_free_ones_are_not`,
  `lines_on_the_quantiser_steps_are_found_through_the_hybrid_filterbank_at_any_offset`,
  `residues_on_vorbis_floor_are_found_on_any_short_block_grid_and_free_ones_are_not`, and in
  `tests/references.rs` the ffmpeg AAC, faac and fdkaac, dithered and hi-res, resampled AAC, LAME,
  libvorbis, twolame and ffmpeg MP2, libopus and downsampled AAC and LAME round trips beside
  `loud_noise_and_dense_music_at_every_cd_rate_land_on_no_codecs_steps`, which weighs the music
  every round trip starts from once for all of them; a case makes all its decodes first, then
  `Expectations::hold` studies them `STUDIES_AT_ONCE` (four) at a time, each on a thread of its own
  over the one crew, and asserts each in order: a study holds about 130 MB at its height, so four
  keep a case near 560 MB beside one's 215).
- **What the steps were measured on.** 36 CD-rate library sources (28 at 44.1 kHz, 8 at 48), 40 s
  each, encoded and decoded back to 16-bit FLAC; the table is the sources found before, then now.
  ffmpeg's AAC at 256 kbps 36 and 36 (lattice 0.16 to 0.62), at 128 kbps 35 and 35; faac `-b 64` 3
  and 34, `-b 96` 21 and 36, `-b 128` 27 and 36, `-b 160` 26 and 36 (0.24 to 0.78), `-q 100` 15 and
  29, `-q 200` 26 and 34, `-q 300` 25 and 36; fdk AAC `-b 128000` 34 and 36, `-b 160000` 36 and 36,
  `-b 256000` 35 and 35, `-b 320000` 29 and 31, VBR mode 1 25 and 36, mode 3 21 and 36, mode 5 36
  and 36; LAME at 320 kbps with `--lowpass -1` 36 and 36 (0.08 to 0.26), `-V0` 36 and 36, `-V2
  --lowpass -1` 36 and 36, 192 kbps 36 and 36, 128 kbps 36 and 36 (0.48 to 0.85); libvorbis q3 34
  and 36, q6 34 and 36, q10 28 and 32, ffmpeg's Vorbis encoder 34 and 36. Taken to another rate (15
  sources, fdk AAC 160 kbps, faac 160 kbps, LAME 192 kbps): to 96 kHz 0 and 15 of 15 for each
  (lattice 0.18 to 0.54 for fdk, 0.15 to 0.70 for faac, 0.42 to 0.59 for LAME), fdk to 88.2 kHz 0
  and 15; triangular dither 15 and 15 and noise-shaped dither (shibata) 15 and 15 for fdk and LAME,
  11 and 15 for faac; a triangular dither at 16 times its scale 12 and 14 for fdk and 13 and 13 for
  LAME; fdk taken to 32 kHz 0 and 0. Every control read 0.015 at most. The sources read at most
  0.0078 (AAC), 0.0101 (MP3) and 0.0030 (Vorbis) with the weights and every kind (0.0025, 0.0035 and
  0.0017 before). The misses that remain are fdk at 320 kbps (5 of 36), faac at `-q 100` (7), `-q
  200` (2) and `-b 64` (2), libvorbis q10 (4) and a few of the others (one or two of 36), loud
  masters whose lattice reads 0.012 at most; the cause is not found (at 320 kbps the quantised
  values run large and a log lattice thins as `q` grows, `q^(4/3)` stepping by under a percent past
  `q` 100, which does not explain faac at low quality); none is a false call. The whole library, 462
  tracks studied whole (461 FLAC and a WAVE), reads at most 0.0194 on a genuine track with 20 000
  effective coefficients or more (a significance of 2.8, at most 4.95 anywhere) and no verdict
  moved: 9 tracks are called (7 before), the two new ones (an MP3 rip at 0.023 and one at 0.080 from
  48 kHz) already `Fake` by their wall. The statistics tried before (band levels, 100 Hz holes, the
  side channel, the top octave's swing, coefficients at the 16-bit floor on AAC's grid) separated
  nothing. No Apple or FhG encode weighed (none on this machine). The faac misses were its
  perceptual noise substitution, on by default (`--pns 0` found the three tried): read as band
  norms beside the lines (`Aac`, above), a second corpus of 36 (40 s from 0:40 of each, 28 at 44.1
  kHz and 8 at 48, chosen evenly through the library) went from 29 to 36 at `-q 100` and 33 to 36
  at `-q 200`, `-b 64` and `-b 160` 36 and 36, ffmpeg's AAC at 128 and 256 kbps 36 and 36; the
  sources read a significance of 3.3 at most either way (lattice 0.022 at most, on 18 000
  effective, under the count the verdict asks). **MP2**
  (`subbands.rs`, above): twolame at 128, 192, 256 and 384 kbps and ffmpeg's MP2 encoder at 256
  kbps 36 of 36 each (0.84 to 1.0), twolame at 256 kbps dithered (triangular), taken to 96 kHz and
  taken to 32 kHz 36 of 36 each; the sources read 0.0013 at most. **Opus** lowpasses at 20 kHz at
  any bitrate, so its wall alone said `Suspect`; its band energies on their predicted steps
  (`celt.rs`, above) find libopus at 64 kbps in 31 of 36, at 128 and 192 kbps in 30 (lattice up to
  0.92), at 128 kbps decoded to 44.1 kHz and brought back in 28. With the post-filter undone and 16
  frames a search, the second corpus went from 32 to 35 at 64 kbps, 34 to 35 at 128 and 192 kbps
  and 33 to 36 decoded to 44.1 kHz (the median significance of a found master from about 50 to
  80; counted before `ENCODER_FILTERS_FROM` was added, not counted again since); the quiet choral master (2 000 bands over the rounding where a loud one has 16 000, a
  significance of 3.2) read 14.3 to 19.5 once the bands were weighed by their coherence under the
  rounding (above) instead of a smoothstep over it. Measured on 426 library tracks (40 s from
  0:40, libopus at 64 kbps): 21 read under 12 before, 9 of them (quiet masters, 2 000 to 8 000
  bands over the rounding; 3.0 to 9.9 before) read 13 to 78 after on the 29 tracks re-run (those
  21 and 8 that were found), none found before was lost, and the 29 sources read a significance of
  3.9 at most; the other 12 stayed under
  (at most 11.3, one master 11.3 over 16 800 bands). Of the weights of 0.5, 1, 2 and 4 turns
  tried (smaller finds more, though one master read 2.2 at 0.5 and 23 at 1), 0.5 found the
  most of those; 0.25 and 0.125 then found one more master of the 467 library tracks cut, encoded
  and decoded the same way (a library grown from 426: 451 found at 0.5, 452 at 0.25 and at 0.125,
  15 still missed, none found at 0.5 lost), and none of the 467 sources (the same 40 s, not
  encoded) was called Opus at 0.25, so 0.25 stands. The sources read a significance of 4.1 at most
  before (3.2 plain). The
  sources read 0.032 at most on 8 800 bands (a significance of 3). An earlier direct search of
  the energies against a lattice of their own found nothing, as the prediction carries every
  frame's energy off any fixed grid. The whole library (462 tracks, their first 45 s) calls the
  same 9 tracks as before, all on AAC's or MP3's steps; MP2 reads a significance of 0.64 at most
  and Opus 3.8 at most (on a track already called from AAC). **HE-AAC v1 (`HalfRateAac`)**:
  measured against faac 2.2 on synthetic wideband and pink-spectrum harmonic material across 32, 44.1
  and 48 kHz (24, 32, 48 and 64 kbps stereo, 32 kbps mono, `-q 50`, `-q 75`, triangular and Shibata
  dither, even and odd trim offsets 0, 1, 2, 3, 1 000 and 1 001): every HE-AAC encode was found
  (lattice 0.118 at `-q 50` to 0.396 on near-mono 64 kbps, 0.332 on wideband 64 kbps at both even
  and odd trims vs control 0.0012, significance 70.5 to 187.1), while AAC-LC encodes (`faac` 1.50
  and 2.2 at 64 LC, 96 and 160 kbps) stayed at 0.0031 to 0.0043 on `HalfRateAac` and 11 generated
  lossless controls across 32, 44.1 and 48 kHz read 0.0017 to 0.0061 (significance 1.1 to 3.3).

## Studies in the catalog

- **`track_studies`: one row per track, trigger-forgotten on a changed file.** Holds verdict +
  basis, levels, loudness, `band_levels` and `band_peaks` (above), the feel (*Tempo, key and energy*), print, recognition (`recognised`, `heard_as`, score, title, artist,
  `Agreement`). `track_studies_forget_a_changed_file` deletes the row when an update moves size,
  mtime or span (a trigger, not an upsert clause: covers every writer). Tag runs are the one writer
  known not to touch audio: `files_retagged` holds a written file's `track_studies` and `unstudied`
  rows across its follow (`KeptAcross`, `library.md`) and puts them back.
- **A failed study is kept as failed**, a band measurement of a study kept without its bands included (`measured_now`), so a file that no longer decodes is not decoded again by every pass (`bands_that_cannot_be_measured_are_kept_as_failed_and_not_decoded_again_on_every_pass`). `unstudied` holds the id under the failing `JUDGED_UNDER`;
  `to_study` and `Library::will_not_study` skip it until `unstudied_forget_a_changed_file` fires,
  `JUDGED_UNDER` moves, or `refresh` re-asks. Stopped studies and out-of-reach files
  (`Error::is_out_of_reach`: unmounted drive, downed share) leave no mark.
- **Enrichment studies every track beside the pass.** `Studies`: `workers_for` = one worker
  (zero for no work) thread named `resonate-study-<n>`, one
  shared counter, started before the pass, joined after the pictures, every one of them decoding and
  sharing `Crew::Background` for the rest of a study. `to_study` = no study, older
  `JUDGED_UNDER`, or unrecognised print (only where something can recognise; `refresh` re-asks from
  the kept print, no second decode), or a current study with no `band_levels` or no `band_peaks`,
  which is measured alone (`ToStudy::unmeasured`) and never studied again for it, or one whose
  tempo, key and energy were measured under no `FELT_UNDER` or another, which `felt_now` measures
  alone through `feel` (`ToStudy::unfelt`, `a_study_keeps_its_feel_over_a_reopen_and_one_kept_without_it_is_felt_alone`;
  either measured alone stamps `measured_alone`, so it is told to a device told the study before;
  a study landed by sync is followed by its peaks and its feel as answers of their own, `sync.md`,
  so it takes neither decode; one from a build that sends neither takes both decodes once:
  `a_study_landed_with_its_feel_is_not_felt_again_and_one_landed_without_it_is_felt_alone`).
  `felt_under`, `tempo`, `musical_key`, `key_confidence` and `energy` hold them, a NULL `felt_under`
  meaning never measured and a NULL figure measured and not heard (no steady pulse, no key, silence). The list says only *whether* a print is kept
  (`ToStudy::print_held`); the worker reads it on taking the row (`Library::print_held`), so prints
  are never all in memory. `EnrichOptions::studies` (`study` key) leaves the pool unstarted; the
  fingerprint route still studies the one track it recognises.
- **Studies read what the player reads**: `Library::sources` carries `VaultFiles` where a vault is
  held.
- **Once per track, first arrival wins** (`Claims`, shared by pool and pass): workers skip claimed
  tracks; the fingerprint route waits, then reads what landed.
- **Recognition is weighed against the row's name.** `enrich::agreement` takes matches at the
  library's `HEARD_AT_LEAST` (80): none `Unheard`; file named no title `Unnamed`; match on the row's
  recording id (own `tracks.mbid` or paired release row's) or title+credit via `same_name` and
  `same_credit` `Agrees`; else `Disagrees`. A refused lookup stamps nothing (re-asked), but
  `RECOGNITIONS_REFUSED_BEFORE_GIVING_UP` in a row (`EnrichProgress`, across workers, reset by any
  answer) ends print asking; studying continues.
- **A recognition made on another device is weighed again here.** A study landed by sync carries no
  print, so `prints_wanted` asks a connected device for it by the `WholeFile`; the print lands on a
  copy at this `JUDGED_UNDER` that holds none, and a recognition with it is re-weighed by
  `enrich::agreement` against the receiving row's own title and credit (`sync.md`), then stamped as
  recognised so `to_study` no longer asks AcoustID for it. A print with no recognition leaves one owed.
- **`Route::Fingerprint` reads the stored recognition first**, studying via the same claim if none
  is kept; a strict-score match = `Certainty::Nearly`: audio fills a name the file never gave, never
  overwrites one it did.
- **A heard name becomes the row's only when a listener says so** (a score is no reason to rename a
  tagged file). `Library::take_what_was_heard` (`enriched::land_what_was_heard`), one transaction:
  `heard_title` → title, `heard_artist` → artist (repoints `artist_id` via
  `store::artist_named_in`), `heard_as` → `tracks.mbid`, *replacing* the file's recording id (tags
  that misname a file misname its tag ids). Other claims go too (ISRC, release-track id, release
  title, numbers, `artist_mbid` where a heard artist is billed) plus any `release_tracks` pairing.
  Then rematch the album: seat the track on the release's row for that recording, or leave it
  unpaired and list the row it left missing. Stamps `answered`, clears `asked`, marks the study
  `Agrees` (rescan keeps it all, `library.md`). Analysis pane: *Take this name* where audio disagrees
  with the file or the file names nothing (`AnalysisModel::take_the_name`);
  `resonate studies --take <FILE>` is the same gesture.
- **`is:fake`, `is:suspect`, `is:misnamed` are `Shape`s**: an `EXISTS` over `track_studies`.

## Recognition

- **Seam `Fingerprints`; a `Sounded` carries the print.** Library never prints for the service,
  service never decodes. `Fingerprinters::recognise` offers each printer the print in turn until one
  matches; answers a `Recognition` (matches, whether a printer refused).
- **`AcoustId` = `resonate-online`'s printer, listener's registered key.** `Host::AcoustId` paced at
  `ACOUSTID_INTERVAL` (three a second). POST of a form to `/lookup`, gzipped (prints overflow query
  strings; `Posted::packed_form` falls back to plain). Each result's recordings → `RecordingMatch`es
  scored by the result's score; repeats keep the best, untitled dropped. `acoustid-key` is empty by
  default; `online::fingerprinters` registers `AcoustId` only once it is set and `online` is on
  (`ByEar` sits behind it, `online.md`).

## The command line and the pane

- **`resonate analyse` takes a cut or a file, read as the queue reads it**: URI via `from_uri_within`
  (`#frames=` names the same cut), `.cue` via `read_cue_media` + `--track`. Own errors:
  `SheetWithoutATrack`, `NoSuchSheetTrack`, `TrackOutsideASheet`.
- **`Pane::Analysis` follows the playing row, analyses only while in front.**
  `AnalysisModel::follow` runs from the render; a new row stops the old `Watch` and starts
  `Player::analyse` on the background executor; `ANALYSES_KEPT` rows held per run. Condensed once on
  landing (`WAVEFORM_COLUMNS`, `SPECTRUM_COLUMNS`); spectrogram painted once per row and ramp in the
  background (a frame computes nothing).
- **The feel is shown where a study is.** `resonate analyse` prints a *FEEL* section (tempo, the key
  said with its Camelot and Open Key codes and its confidence, energy out of ten), `resonate
  studies` a BPM, KEY and ENERGY column from the catalog, the pane a *Feel* card from its own
  analysis, and the inspector a *Feel* card for the playing row from the catalog
  (`LibraryModel::feel_of`, read in the background and held per track until the catalog reloads).
- **What the pane learns goes to the catalog.** `settled` writes the study where the catalog holds
  the row and none is kept, never over one (it would drop a landed recognition), recognising via
  `Library::recognise`. A row no scan has seen is recognised through the registry directly, no
  agreement. The recognition card leads where the audio isn't the song the file names. A refused or
  unreachable recognition is held for the row on screen only: following the row again asks again
  (`RECOGNITIONS_KEPT` keeps what was heard, never a refusal, for the run).

Background slabs and the decode feed wait on `core::gaming` while desktop Game Mode is active. The wait sleeps on a condition variable `gaming::report` notifies when the state changes, so the end of a game resumes it at once; it looks at cancellation once a second, since a cancel is a flag the caller polls and notifies nothing; foreground analysis continues. Enrichment waits between lookups and picture fetches too, retaining its queue and progress until the game ends. An already running stage or request completes before waiting.
