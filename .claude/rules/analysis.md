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

`resonate-analysis` takes one whole decode to envelope, spectrum, lossless-claim verdict, loudness and
print. It reaches core, codec and dsp only (no gpui, engine, library or `ureq`). `Player::analyse` uses
the player's own `Sources`, so vaulted rows analyse from their object. The library reaches `study`
(enrichment) and `print` (moved files).

## One pass, many builders

- **`analyse` and `study` are one walk differing in a type** (`Drawing`: `Drawn` or `Unseen`), so
  library-wide studies build nothing only a screen wants. DSD goes through its decimator, not DoP.
  `loudness` is the same walk weighing nothing (`Weighs::Nothing`), bit for bit a study's.
- **One decode feeds a crew, and the answers are the single thread's** (`crew.rs`). Each stage hears
  every slab in order on one thread at a time; the native-sample readings (`Leveling`, `Printing`) stay on
  the decoder's thread. Memory is bounded: `BYTES_QUEUED_AT_MOST` (8 MiB) makes the decoder wait for the
  slowest stage, and a bank's store is bounded apart (`PLANES_KEPT_AT_MOST`).
- **A grid's search and confirmation run across the crew too**, each run on a clone, cleared after; off a
  crew the same code runs inline.
- **A panicking stage ends the pass, never hangs it** (`Lane::drain`'s `Unwinding` guard, then
  `Error::CrewPanicked` or `WorkerPanicked`), and the walk stops decoding at once.
- **Two crews**: `analyse` (a listener waits) takes every core but one; `study` and `band_figures`
  choose by `Watching::is_background`. Pools start on first use and sleep after.
- **Background studies take one thread and rest three times each slab's work**, checking cancellation
  every 20 ms, so the costly stages use about a quarter of a core. Decode and final reductions are outside
  that budget: a duty limit, not a CPU guarantee. Direct studies default to foreground.
- **A lookup can be hurried once** (`EnrichOptions::pace`, `EnrichProgress::hurry` on a running pass):
  foreground crew, no rest, `hurried_workers` (a quarter of the cores). The next pass is paced again, Game
  Mode still holds, and service request pacing is untouched. The phones have `EnrichmentOptions::hurried`,
  unused so far. **Tests that run a pass to read its studies hurry it**, or they take many times longer.
- **Cost**: a study of FLAC 16/44.1 runs about 139 times real time on 8 cores (FLAC 24/96 about 66,
  lossy up to 200), peaking at 150 to 280 MB; the decode is only a few per cent of it.
  `cargo bench -p resonate-analysis --bench study` times a synthetic minute;
  `RESONATE_BENCH_SONGS=<folder>`, `RESONATE_BENCH_STUDIES=<folder>` (answers to `cmp`) and
  `RESONATE_BENCH_WORKERS=<n>` go with it.
- **Speed changes must not move a bit.** A float sum depends on order, so nothing sums across lanes that
  summed along a run. Parted work is primed from the samples before it and merged by an order-free `max`.
  Tests compare pieces to the whole. A band-limited MDCT (`Mdct::coefficients_within`) keeps the whole
  transform's operations; the FFT cannot be pruned without changing sums.
- **A stream that turns is conformed to the shape it opened in** (`conform::Walking`: remix and resample
  to the opening layout and rate), keeping one rate, channel count and clock. A refused ratio is
  `Error::Conformity`. The native-sample claims (`bits_in_use`, `stereo`) are then dropped.
- **Non-number samples are silence** (`normalised`), or one would ride the K-weighting history.
- **`Watching` stops a pass** (the window's `Watch`, or `EnrichProgress`); `Error::Stopped` is no answer,
  not a failure. Envelope and spectrogram columns are capped, pairs merging (`Doubling`).

### Peak through a chain

- **`peak_through` is a decode of its own** (room `Convolver` with its tail flushed, EQ, true-peak meter),
  stores nothing and is asked on a press for unstudied songs (`eq.md`). It is three threads of its own (not
  the crew's, which run slabs), each stateful stage hearing the samples in the decode's order and pieces,
  so the answer is the one thread's. The tail is flushed only if the walk reached its end. `print` hands
  Chromaprint (not `Send`) a thread the same way. Bench: `--bench through` with
  `RESONATE_BENCH_SONGS`, `RESONATE_BENCH_KEPT`.

### What a study keeps per band

- **`BandLevels`**: 29 third-octave bands (`BANDS`) from the mean spectrum, a byte each in half-dB steps
  below the loudest (`SILENT` for nothing). Edges are absolute hertz, so it holds at any rate. A
  wrong-length row reads as unmeasured. `band_figures` measures bands and peaks alone.
- **Band peaks** (`split::Splitting`): per channel, zero-phase eighth-order Butterworth low-passes whose
  differences are the bands, so the bands sum to the signal exactly and a tone between two is not counted
  twice. The stream is mirrored at its ends (zero or odd extension biases the low bands) and the backward
  pass settles in chunks.
- **A bank's memory does not grow with the rate**: the forward pass keeps each segment's start state, and
  planes beyond `PLANES_KEPT_AT_MOST` are passed again from it, bit for bit. Buffers belong to the bank,
  since allocating across crew threads grew the allocator's arenas more than the bank.
- A tree of 57 nodes keeps peaks per tile (a twentieth of a second, doubling past `TILES_AT_MOST`), divided
  by a `shortfall` so a figure is never under the continuous peak; the whole signal's is the tile's true
  peak. Each tile is widened over its neighbours (so a fit's delay is covered), then tiles are gathered into
  at most `MOMENTS_KEPT` (8) moments, so bands that did not sound together stay apart. Eight by measure:
  the bound improved under a tenth of a dB per doubling past it.
- **Coinciding** (`coinciding::Coinciding`) keeps the peak over the song of 80 weighed sums of four heights
  *at one instant* (the whole signal and three band groups' analytic envelopes, so a turned phase cannot
  raise one over its envelope). `SHARPENED_BY_AT_MOST` (1.12) covers how a unity-gain curve can sharpen a
  click.
- Kept as `track_studies.band_peaks` (`BAND_PEAKS_BYTES`), each figure rounded so that what is read is never
  under what was measured. The older shorter length (`BAND_PEAKS_BYTES_BEFORE_TOGETHER`) still reads while it
  is measured again; `from_bytes` (a synced answer) takes only the whole shape. `eq.md` has the bound.

### Loudness and print

- **Loudness** is BS.1770, range EBU Tech 3342, DR the TT meter's. Channels weigh by placement: LFE 0,
  sides `SURROUND_WEIGHT`, rears too only when there are no sides. `tests/references.rs` holds it to
  ffmpeg's `ebur128` and the EBU cases.
- **Prints are pinned**: `tests/fixtures/prints.tsv` holds committed strings that run without `fpcalc`
  (only the 11 025 Hz one is `fpcalc`'s own, since Rubato and ffmpeg resample differently), so a change to
  the filterbank or rate conversion fails them.
- **True peak uses the engine guard's own interpolator** (`TruePeakMeter::at`), so study and playback agree
  about an over. A study takes it from the band tiles, with no second meter; skipped reads are bounded so the
  maximum is exact. `TruePeakMeter::new` is the 8x read for the visualiser.
- **Bits in use** is the trailing zeros of all samples ORed, beside the declared depth, never instead.
- **Spectrum is a Hann transform of every channel but LFE**, bin = mean of channel powers. A mono mix would
  cancel opposite-phase stereo to silence, and LFE adds rumble. Silent windows are skipped.
- **Print is Chromaprint** (`preset_test2`, AcoustID's default) of the first `PRINTED_FOR` (120 s), with the
  whole track's length. A printer refusing a stream is `print: None`, never a failed analysis.
- **A clip is signed, never printed**: AcoustID filters by whole-recording duration and matches from the
  start, so Listen asks Shazam and AudD. `signature_of` writes Shazam's documented format at 16 kHz mono,
  `SIGNED_SECONDS_AT_MOST` (12 s) from the middle, resampling in stages past the resampler's ratio limit (a
  refused stage is `Error::Signing`, never an empty signal). `is_worth_asking` rejects a tone or a lone
  click, for Listen and `ByEar` alike.

## Tempo, key and energy

The study's decode also measures `Study::feel` (core's `Feel`), since library, tag writer, binary and
window read it and none may see the others. Pure Rust, no model file. `library.md`'s *What a study measured
is searched* reads it through `MusicalKey`'s codes and neighbours.

- **Tempo** (`pulse::Pulsing`): onset strength from quarter-octave band flux (bands held 60 dB under the
  loudest, so a tone's window leakage is no rhythm), autocorrelated at one to four beats so a tempo whose
  every beat lands beats its half. 60 to 200 BPM, weighted toward 120 to break octave ties, doubled while
  twice the tempo pulses nearly as strongly. Under 8 s heard or a pulse under `PULSE_AT_LEAST` answers none.
- **Key** (`tonality::key_of`): the study's own spectrum, 200 Hz to 5 kHz into pitch classes against
  **Temperley's** profiles (Krumhansl-Kessler read an A minor progression as E major). A modulating song
  reads the key it spends longest in.
- **Energy**: half loudness, a quarter onset density, a quarter onset strength; silence answers none.
- **`feel` measures them alone** for studies kept before they existed (the desktop's `felt_now`, a phone's
  `feel_the_unfelt`). **`FELT_UNDER` names the method**; a change that moves the figures raises it, and
  studies under another are measured again.

## What the window drew is kept

- **`KeptAnalyses`, one file per track** in `$XDG_CACHE_HOME/resonate/analyses`, named by a hash of path,
  span, size and mtime (path and span where only a vault object serves). The key is taken once before the
  decode, so a file changed mid-way keeps the old analysis under the old key.
- **Another version's entry is passed over, not deleted** (`WRITTEN_AS`, `JUDGED_UNDER`), so a dev build and
  a release do not erase each other's cache. Any other unreadable file is removed. Judgement is recomputed on
  read.
- The reader trusts no shape. Writes are staged under `writer::Held`; `trim` sweeps dead writers' files,
  counts living ones' and drops least-used past `KEPT_BYTES_AT_MOST` (256 MiB).
- Headless commands keep nothing; a cache failure means decoding.

## The verdict

`verdict.rs` is pure: `Weighed` (codec, rate, declared depth, float flag, spectrum, levels, every grid's
`Steps`) to `Judgement` (`Genuine`, `Suspect`, `Fake`, `Lossy`, `NotJudged`) plus typed `Finding`s.

- **`JUDGED_UNDER` (10) names the heuristic.** Once released, bump it whenever an answer or a stored measure
  could change; stored studies and kept analyses are weighed against it.
- **A wall is a steep drop to a floor that stays**: 100 Hz bands, the mean just below an edge `WALL_DB`
  (30) over the mean above to the top, and `WALL_DB` less `WALL_FLOOR_SLACK_DB` (15) over the loudest above,
  so a gentle slope is none.
- **It is looked for in the average and in the typical spectrum** (`TYPICAL_QUANTILE`, 0.25), and the lower
  taken: clipping splatter fills the average above a lossy lowpass while unclipped windows keep the wall.
- **A lone wall is a doubt; `Fake` takes a lossy signature.** Air-checks, 32 kHz masters and needle-drops
  wall where encoders do, so a wall alone answers `Suspect`. `Fake` needs quantiser steps, intensity-stereo
  coupling or padding.
- **The wall's position only words it**: at or under `LOSSY_CEILING_HZ` (19.5 kHz) `LossyEncode` with a
  guess from LAME's lowpass table; to `SUSPECT_CEILING_HZ` (20.7 kHz) `HighBitrateEncode`; above,
  `AntiAliasFilter`. Above 48 kHz a wall at a lower rate's Nyquist (`UPSAMPLE_SLACK_HZ`) adds `Upsampled`,
  worded as a likeness, `Suspect`. Under 44.1 kHz a wall at or above `ANTI_ALIAS_EDGE` (0.9) of Nyquist is
  that rate's anti-alias filter and `Genuine`.
- **No wall is not a pass**: content reaching past `SUSPECT_CEILING_HZ` within `CONTENT_WITHIN_DB` of the
  1 to 4 kHz level is `Genuine`, fading is `NotJudged` (old masters fade like transcodes).
- **Unjudgeable stays unjudged.** A lossy codec is `Lossy` (the wall still reported); DSD is `NotJudged`
  (the decimator walls). Under `HEARD_AT_LEAST` (5 s) of loud audio nothing else is judged, padding
  included, since a short clip's samples prove too little. Identical channels, clipped runs and DC are
  findings only.

### Quantiser steps

**A decode of a lossy codec lands on that codec's quantiser steps** (`steps.rs`, `granules.rs`,
`subbands.rs`, `celt.rs`, `weighing.rs`; `Finding::QuantiserSteps` answers `Fake`). Re-taking the encoder's
transform on its own grid gives coefficients whose log phase against the codec's geometric step clusters
(the *lattice*), where a recording's spread. Lossless codecs' first two channels only.

- **Coefficients are weighed by how far they stand above 16-bit rounding**, on a smooth `Ramp`: a hard
  floor biased quiet genuine tracks to 0.03 to 0.09. `Steps::coefficients` is the effective count.
- **Each frame takes the strongest of its block kinds** (`Grid::KINDS`), since encoders switch blocks: faac
  and fdk use short blocks in most frames of a loud master, and long-only lattices missed them. Choosing by
  magnitude keeps a recording's sum zero-mean.
- **One `Grid` per coding**: neither offset nor window is known, so every residue under every shape is
  searched at busy places, and the best `CANDIDATES` confirmed together with a **control** shifted off the
  grid.
  - `Aac` (to 96 kHz, L R M S): with scale-factor band norms summed apart from the lines, which catch
    perceptual noise substitution (faac's default).
  - `HalfRateAac` behind `Halved`: HE-AAC v1's core runs at half rate, which a full-rate MDCT misses. A
    halfband lowpass feeds it, over both decimation parities, only 32 to 48 kHz so an upsampled AAC-LC is
    still reported as resampled.
  - `Mp3` (the hybrid filterbank run forward, with alias butterflies) and `Vorbis` (read at
    `VORBIS_TURNS_A_FLOOR_STEP` = 2 turns a floor step, stepped every short hop).
  - `Mp2` is a linear grid, so the lattice is the share of parts on a scale factor's levels, with guards
    (`SPOKEN_LEVELS_AT_LEAST`) so one spike in silence does not count.
  - `Opus` reads band energies against CELT's prediction, weighed by how coherent each band stays under
    rounding; 48 kHz only.
- **Opus's pitch post-filter is searched and undone** on the best candidate: a comb before de-emphasis puts
  filtered frames far off their steps (libopus at complexity 5 and up). The undone reading replaces the
  plain one only where higher.
- **Opus is also read by intensity stereo** (`celt::Coupling`): above a bitrate-chosen band the two
  channels are exactly proportional on CELT's frames. Counted as the excess over the control, since near-mono
  highs couple everywhere: `COUPLED_CELLS_AT_LEAST`, `COUPLED_OVER_ITS_CONTROL_AT_LEAST`,
  `COUPLED_SIGNIFICANCE_AT_LEAST`, and a spread allowance per band width (`PROPORTIONAL_WITHIN_SPREADS`).
  Clipped samples' impulses are projected out of each band first, or loud masters are missed.
- **A decode taken to another rate is weighed brought back** (`BROUGHT_BACK_TO`), downsampled ones
  included (16 to 32 kHz to both CD rates), reporting `resampled_from`.
- **Accepted only** above each coding's lattice floor (`AAC_`, `MP3_`, `MP2_LATTICE_AT_LEAST` 0.02,
  `VORBIS_LATTICE_AT_LEAST` 0.012, `OPUS_LATTICE_AT_LEAST` 0.05), `LATTICE_OVER_ITS_CONTROL_AT_LEAST` (4)
  times the control (refuses periodic signals), over `STEPPED_COEFFICIENTS_AT_LEAST` (20 000; MP2 and Opus
  `STEPPED_GROUPS_AT_LEAST`, 2 000) and `LATTICE_SIGNIFICANCE_AT_LEAST` (12) over chance.
- **Measured** on library masters: lossy round trips are found almost entirely, dithered and resampled ones
  too, and no genuine source is called (genuine tracks read about 0.02 lattice at most with enough
  coefficients, significance under 5). Known misses: some loud masters through fdk at 320 kbps, faac at very
  high quality or very low rate, and libvorbis q10, cause not found. No Apple or FhG encode was measured.
  Band levels, spectral holes, side-channel and top-octave statistics were tried and separated nothing.
- Each grid stops taking samples once its verdict is in (the first 20 s or so, the coupling 30), and
  resampled runs search fewer places.
- A case in `tests/references.rs` makes all its decodes first and studies `STUDIES_AT_ONCE` at a time, which
  bounds its memory. It needs ffmpeg, `fpcalc` and the encoders (`RESONATE_ANALYSIS_REFERENCES_TESTS`).
- `tests/references.rs` holds the round trips; change a threshold and rerun them. The whole thing costs about
  3 s of one core per 44.1 kHz track whatever its length.
- `Steps` for every grid is kept in the study and the kept analysis (`WRITTEN_AS`, 8); `track_studies` keeps
  only the verdict.

## Studies in the catalog

- **`track_studies`, one row a track**: verdict, basis, levels, loudness, bands, feel, print and
  recognition. The trigger `track_studies_forget_a_changed_file` deletes it when size, mtime or span move, so
  every writer is covered. Tag writes do not touch audio, so `files_retagged` holds rows across them
  (`KeptAcross`, `library.md`).
- **A failed study is kept as failed** (`unstudied`, under the failing `JUDGED_UNDER`), a failed band
  measure included, so it is not decoded again until the file changes, `JUDGED_UNDER` moves or `refresh`.
  Stopped studies and out-of-reach files (`Error::is_out_of_reach`: unmounted drive) leave no mark.
- **Enrichment studies beside the pass** (`Studies`, one worker, `study` key off leaves it unstarted).
  `to_study` takes no study, an older `JUDGED_UNDER`, or an unrecognised print where something can
  recognise (`refresh` re-asks from the kept print, no second decode).
- **Missing bands or feel are measured alone, never restudied** (`ToStudy::unmeasured`, `unfelt`), and
  stamp `measured_alone` so sync tells a peer. A synced study is followed by peaks and feel as answers of
  their own (`sync.md`). NULL `felt_under` means never measured; a NULL figure means measured, not heard.
- Only *whether* a print is kept is listed (`ToStudy::print_held`), so prints are never all in memory.
  Studies read what the player reads (`Library::sources`, `VaultFiles` included).
- **Once per track, first arrival wins** (`Claims`, shared by pool and pass; the fingerprint route waits).
- **Recognition is weighed against the row's name** at `HEARD_AT_LEAST` (80) (`enrich::agreement`):
  `Unheard`, `Unnamed`, `Agrees` (same recording id, or title and credit by `same_name`/`same_credit`),
  else `Disagrees`. A refused lookup stamps nothing; `RECOGNITIONS_REFUSED_BEFORE_GIVING_UP` (5) in a row,
  across workers, ends print asking while studying goes on.
- **A recognition made elsewhere is weighed again here**: a synced study has no print, so `prints_wanted`
  asks a connected device, and the recognition is re-agreed against the local row (`sync.md`).
- **`Route::Fingerprint` reads the stored recognition first**; a strict match fills a name the file never
  gave, never overwrites one it did.
- **A heard name becomes the row's only when a listener says so** (`Library::take_what_was_heard`, *Take
  this name*, `studies --take`), since a score is no reason to rename a tagged file. It replaces the
  recording id and drops other claims (ISRC, release ids, numbers), since tags that misname a file misname
  its ids, then rematches the album, in one transaction, and rescans keep it.
- `is:fake`, `is:suspect`, `is:misnamed` are search `Shape`s.

## Recognition

- **Seam `Fingerprints`**: the library never prints for a service and a service never decodes.
- **`AcoustId` in `resonate-online`**, with the listener's key (`acoustid-key`, empty by default), paced at
  `ACOUSTID_INTERVAL` (three a second), POSTed gzipped since prints overflow query strings. Registered only
  once the key is set and `online` is on; `ByEar` sits behind it (`online.md`).

## The command line and the pane

- `resonate analyse` takes a cut or file as the queue reads it (`#frames=`, `.cue` with `--track`).
- **`Pane::Analysis` follows the playing row and analyses only while in front**; a new row stops the old
  watch. Drawing is condensed once and painted in the background, so a frame computes nothing.
- The *Feel* figures show where a study does (CLI, `studies`, pane, inspector).
- **What the pane learns goes to the catalog** (`settled`), but never over a kept study (it would drop a
  recognition). A refused or unreachable recognition is held for the row on screen only, so following it
  again asks again.
- **Game Mode** holds background decodes, lookups and picture fetches (`core::gaming`), sleeping on a
  condition variable and checking cancel once a second; foreground analysis continues, and a running stage or
  request completes first.
