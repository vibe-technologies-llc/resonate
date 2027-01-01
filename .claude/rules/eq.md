---
paths:
  - "crates/resonate-eq/**/*.rs"
  - "crates/resonate-eq/targets/*.csv"
  - "crates/resonate-analysis/src/headroom.rs"
  - "crates/resonate-analysis/src/applied.rs"
  - "crates/resonate-analysis/src/bands.rs"
  - "crates/resonate-analysis/src/tones.rs"
  - "crates/resonate-core/src/eq.rs"
  - "crates/resonate-dsp/src/eq.rs"
  - "crates/resonate-dsp/src/convolve.rs"
  - "crates/resonate-dsp/src/crossfeed.rs"
  - "crates/resonate-engine/src/impulse.rs"
  - "crates/resonate-codec/src/sofa.rs"
  - "crates/resonate-codec/src/netcdf.rs"
  - "crates/resonate-online/src/autoeq.rs"
  - "crates/resonate-dsp/src/sweep.rs"
  - "crates/resonate-listen/src/listener.rs"
  - "crates/resonate-listen/src/session.rs"
  - "crates/resonate/src/measuring.rs"
  - "crates/resonate-core/src/abx.rs"
  - "crates/resonate-ui/src/views/settings/abx.rs"
  - "crates/resonate/src/abx.rs"
  - "crates/resonate-mobile/src/abx.rs"
  - "crates/resonate-engine/src/audition.rs"
  - "crates/resonate-engine/src/engine/arms.rs"
  - "ios/Sources/Resonate/ListeningTest.swift"
  - "ios/Sources/ResonateLogic/ListeningTestWords.swift"
  - "android/app/src/main/java/org/resonate/android/ui/equaliser/*.kt"
  - "crates/resonate-ui/src/equaliser.rs"
  - "crates/resonate-ui/src/views/settings/equaliser.rs"
  - "crates/resonate-ui/src/views/settings/curve.rs"
  - "crates/resonate/src/equaliser.rs"
  - "crates/resonate-mobile/src/equaliser.rs"
  - "crates/resonate-mobile/src/measurement.rs"
  - "crates/resonate-mobile/src/room.rs"
  - "ios/Sources/Resonate/RoomCorrection.swift"
  - "ios/Sources/Resonate/MeasuredCorrection.swift"
  - "ios/Sources/ResonateLogic/Measurement.swift"
  - "android/app/src/main/java/org/resonate/android/RoomCorrectionState.kt"
  - "ios/Sources/Resonate/EqualiserGraph.swift"
  - "ios/Sources/Resonate/EqualiserView.swift"
  - "ios/Sources/ResonateLogic/EqualiserEditing.swift"
---

# The equaliser

Parametric, arbitrary bands, bound per device, AutoEq behind it. Chain: `audio.md`; stage contract:
`realtime.md`.

## The vocabulary

- **The arithmetic is `resonate-core::eq`**, so stage, `explain`, `resonate eq` and the pane curve cannot
  disagree. `resonate-eq` is I/O only (EqualizerAPO and GraphicEQ readers, profile store, AutoEq catalogue, the
  `Corrections` seam, the fit of a listener's measurement).
- **`Band` fields are quantised integer newtypes** (`Frequency` centihertz, `BandGain`/`Preamp` milli-dB, `Q`
  milli-units): `OutputSettings` derives `Eq` and is compared every 16 ms.
- **Channels are speaker slots in EqualizerAPO's order** (`L R C SUB RL RR SL SR`), not stream indices
  (`ChannelSet`, `slot_of`), so `C` on quad reaches nothing; `design_for` gives `Biquad::IDENTITY` off-set. The
  APO reader follows `Channel:` lines, the writer emits one where sets differ; an unnameable channel or a
  partial-channel `Preamp:` is passed over.
- **Curves are per channel; channel-less means the loudest.** `magnitude_db`/`response`/`peak_db` take the loudest
  per point (L and R boosts at one centre read 6 dB, not 12), so *Fit the preamp* holds the loudest under full
  scale. `channels_apart` are drawn apart by `responses`.
- **`Band::new` normalises**: gainless kinds carry no gain, else equal notches compare unequal and republish.
- **A band at or past Nyquist is passed over** (`applies_at`; a centre past it would mirror down), and `explain`
  counts them.

## The stage

- **DF1 with f64 state; both load-bearing.** DF1 words keep their meaning across a coefficient change, so a retune
  under a running stream clicks nowhere (TDF2 residues click); coefficients swap between blocks. f64 because a
  20 Hz shelf at 192 kHz has poles within 3e-4 of the unit circle and f32 leaves a floor near -60 dBFS.
- **`usable` guards the recursive path**: IIR tails decay into denormals (`unsafe_code = "forbid"` rules out FTZ),
  a NaN never leaves an IIR. It runs on the input and each section's output.
- **Section-major over a widened block, `SECTIONS_STAGGERED` sections in flight** (frame-major cost a frame the
  whole cascade's latency); bit-identical to frame-major. Multiply-adds fuse only where the build targets FMA
  (`fused::multiply_add`; `mul_add` is a libm call on baseline x86-64).
- **Channel groups** (const generics 1, 2, 4, 6, 8; others split) keep history as `Lanes` reached through each
  section's own `get_mut`, so the SLP vectoriser puts no permute on the feedback path.
- **Transparency is structural, one predicate for stage and plan**: `Profile::is_transparent` is no bands and unity
  preamp (ten bands at 0 dB is not). A numerical rule would rebuild the chain twice per drag across 0 dB.
- **A retune moving more than one band replaces the set and restarts history** (`bands_apart` against
  `BANDS_A_RETUNE_MOVES_AT_MOST`): a drag, typed cell or added band carries history; selecting another profile
  does not, or old filters ring on.
- **`MAX_BANDS` of state is allocated in `prepare`**; lanes a shrink vacates are silenced (else a thump on
  regrowth).
- **`Equaliser::prepare` refuses a spec off its build rate** (`InputRateMismatch`).

## Where it runs

- **After remix and resampler, before gain; dither last.** A biquad warps with its design rate, so it is designed
  at the sink rate; before gain so volume attenuates a boost.
- **In force it makes the plan `Converted`**, and **a DoP stream refuses it** (`untouched` writes
  `equalisation: None`; `dop_survives` gates on `eq_config`).
- **A change on a playing stream is spliced into what the ring holds** (`audio.md`): heard a few pulls later,
  whatever the buffer. The stage's own easing and retune are the fallback.
- **First band added or last removed reshape the chain, not reopen the stream.** The stage crossfades itself over
  `EASED_OVER`: entering it starts dry; leaving it blends to dry with the wanted plan held in
  `Output::settles_into`, and asked back it returns from where the blend stands. Settled never blends (bit for
  bit); paused swaps at once.
- **A default build is flat and off**; enabled over an empty profile is bit-perfect too (`eq_config`).
- **Plan and chain judge transparency separately, held to one answer** by a test: a disagreement once put raw f32
  bytes at the sink's integer stride. `Engine::fill`/`flush` branch on the plan.
- **The preamp is a scalar before the bands**, and nothing else guards a boost (clip prevention attenuates, never
  limits; `audio.md`). *Fit* sets it from `peak_db`, weighing every band centre beside a sweep from 20 Hz to the
  stream's Nyquist (`weighed_hertz`), not the drawn 20 kHz, since hi-res content and noise lie above. Under 20 Hz
  is left out on purpose (AutoEq declares preamps from 20 Hz up).
  `Preamp::holding_under_full_scale(peak_db)` is the one rule from peak to preamp.
  **It glides** over `EASED_OVER` (`Preamping`).

## Fit the preamp to the music

### What is fitted

- **The fit covers everything a sample meets after the preamp: room correction, then bands.**
  `resonate_analysis::Applied` (`Profile` plus the `Impulse`) is the one input, so model, decode and bound read
  one chain. It multiplies the correction's complex response into every channel response (the loudest pair
  counts, since the fit does not know which stream channel a speaker slot meets).
- **The volume stage is left out**: `Volume` only attenuates (its gain is its cube) and sits after the equaliser;
  a ReplayGain boost is per track, capped by peak and guarded (`audio.md`).
- **The model fits a sine; the music is measured.** `Profile::fitted_preamp` assumes full scale at the loudest
  point, which costs headroom a song with a quiet low end never uses. `peak_through` decodes the cut as a study
  does, runs the real `Convolver` and `Equaliser` at the file's rate with the preamp off, flushes the convolver's
  tail, and returns the true peak (`TruePeakMeter`). One decode answers, as the preamp is a scalar before them.
  Three threads pass slabs in order (`analysis.md`).

### The kept figures and the bound

- **A study keeps what a fit needs, so the desktop fits to the whole catalog**: `track_studies.band_levels` (29
  third-octave bands from 25 Hz, half-dB steps below the loudest, 255 silent) and `band_peaks` (`BandPeaks`: up
  to `MOMENTS_KEPT` moments, each the peaks of the 57 nodes of the band tree, `analysis.md`), measured in the
  study's one decode. The fit reads only the peaks.
- **The bound** (`BandGains::of(&applied, rate)?`, then `bound(peaks)`; fallible because redrawing the correction
  at the fit rate can refuse it, `Error::Correcting`): output is `c*x + sum of (G - c)*x_S` for any level `c` and
  partition of the bands into tree nodes `S` (the bank's bands sum exactly), each term bounded by the node's
  peak times its *reach* `max share_S(f)*|G_near(f) - c|`, and the cheapest partition is searched (`cheapest`),
  so broadband music pays one peak for a span the curve moves alike.
  - `share_S` is the bank's real leakage, normalised through the superadditive `phi` so any partition covers every
    frequency at least once; a node pays a skirt only by the share it holds.
  - Levels are 0, 1 and eight geometric steps between the curve's quietest (at least 0.25) and loudest gain.
    The bound is the loudest moment's.
- **The partition is also solved exactly as a linear programme** (`tones.rs`, revised simplex over 346 spans):
  it lets a quiet band carry a boost it borders. Any dual it stops at is scaled feasible, so it is an answer; it
  stops within `SETTLED_WITHIN`. The least of partition and solution is taken.
  - **`D` is an envelope, not a sample** (`ENVELOPE_BINS_A_TAP` bins a tap, value plus slope plus curvature
    bound), so an echo's comb teeth between points are paid in full.
  - **A node that held nothing is left out of the programme**: offered as a free coverer, the empty neighbours
    passed under the truth. A span no node reaches leaves the partition to stand.
  - **The whole-signal node is priced at its own transient gain** (L1 of `G_near - c` over its reach;
    `Anchor::transients`, Young's inequality): at its steady price an allpass pair alone bounded noise under
    its decode. Every other node keeps its steady price **where what came together holds**; where it is refused,
    each node is priced at its own transient gain (`Soon::transients_over`, over the band's own so a flat gain
    stays 1). Doing that to every chain lost 0.5 dB on average and up to 12 dB under dispersive corrections.
- **What came together** (80 whole-song figures in `BandPeaks`, `analysis.md`): summing each node's peak assumes
  they fall at one instant, which was most of the slack. Each figure is a column of the programme, bought at a
  weight, covering with monotone rectified sums, so a figure need only dominate the curve's weights. A `LEVEL`
  column lets `c*x` be bought inside a figure. Rows without figures solve as before. On 23 library songs under
  six curves the mean over decode went from 3.55 to 2.67 dB.
- **A chain that spreads groups in time or turns a group's phase is refused the figures**
  (`BandGains::stays_together`): more than `COMPACT_WHILE_APART_AT_MOST` of a group's amplitude further than
  `HELD_TOGETHER_WITHIN_SECONDS` from its lobe, or a group transient factor at level 0 over
  `TURNED_WITHIN_A_GROUP_AT_MOST` (`GROUP_EDGES`; a narrow all-pass passes the first check yet a swept chirp
  rings past it). Ordinary curves pass both; dispersive bursts, all-pass chains and noise tails fail. Judge at
  level 0 only: level by level lost a ragged curve its figures.
- **Time.** A moment holds each node's peak over its stretch widened a tenth of a second each way, so the chain's
  response may be split around a delay: a fifth-of-a-second window around its loudest tap (`Soon::within`) is
  `G_near`, measured against the level delayed to the main lobe, and both meet the moment holding `t - d`. So a
  linear-phase correction is paid moment by moment. `Applied::impulse_responses` orders responses as `heard_at`
  does.
- **The rest (`G - G_near`) is bounded apart between points by an envelope** (`ringing_of`: the response run on
  until its last quarter holds under a millionth of its L1, at most `SETTLING_SECONDS_AT_MOST`, transformed on
  `RING_BINS_A_TAP` bins a tap, each cell the lesser of two rigorous interpolation bounds, never under the
  sample). A long reverberant tail's teeth fall between the 2 048 points, which undercounted a tone by 0.69 dB.
- **A transient can exceed the late price**: reversed-sign or matched-noise songs through long room responses
  passed the bound by up to 14 dB. A whole-signal transient price for long corrections was measured and dropped:
  it raised the ten-second room bounds by 23 dB on average. The frequency envelope stays.
- **What is rigorous and what is not.** The sum over a partition, moments covering every stretch, codes rounding
  up, both envelopes and the whole near node's L1 are. Not: figures are read at one instant, `|G - c|*peak`
  bounds a narrow node exactly only for steady tones, band peaks read at samples and cubic midpoints, and the
  bank is zero-phase only within its margin. Songs built as the inverse of a refused chain pass under the bound
  with steady prices by up to 5 dB and are held by transient gains; a full-scale binary song can still pass by a
  few dB.
- **What stays loose**: broadband music under a curve moving many bands bounds 1 to 3.5 dB over its decode, since
  every node's term is summed apart; a tone beside a narrow boost is within half a dB.
- **Do not retry** (measured and dropped): per-node levels in the partition tree, more levels or moments, fixed
  probe curves, least-ellipsoid cover, per-sample figures, quarter-period holds, paying outside-hold energy by L1,
  per-group L1 division, envelope transient factors, `realfft`'s real inverse (rounds otherwise, so a bound
  could fall). Timing of the peaks buys at most about 0.7 dB and would cost a stored-format migration; the
  reading's shortfall above 10 kHz costs about 0.2 dB, not worth a costlier interpolator.
- **Soundness tests**: the bound holds over the decode across songs, curves and corrections (including long
  reverberant tails, all-pass chains and songs built to undo their chain).
- **Cost**: `BandGains::of` is about 40 ms (about 220 ms under a ten-second response, 100 ms a refused chain),
  summed over `available_parallelism` threads past `TURNS_WORTH_A_THREAD` taps times points. A bound is about
  2 ms a song and a fold about 15 to 20 us: `Loudest::weigh` calls `bound_beside(peaks, loudest_yet)`, which
  skips a moment the partition or the last `HINTS_KEPT` duals (`Hints`) already hold under it. Optimisations
  (tiled and vectorised spreading, transient factors, `hypot` skipped where it cannot win) are **bit-for-bit**
  with the scalar code, held by tests and `RESONATE_BENCH_BOUNDS=<file>`. Measure on real files with
  `RESONATE_BENCH_SONGS=<folder> cargo bench -p resonate-analysis --bench bound`.

### The set, and running a fit

- **The set is the catalog's kept bands plus the queue's unmeasured songs, bounded.** `Library::loudest_kept`
  folds every kept measure; `Library::unmeasured(cuts)` is the cuts no kept measure of the right length stands
  for; `engine::cuts_to_fit` picks queue cuts from the playing row, wrapping, each once, at most `CUTS_AT_MOST`;
  `loudest_through` decodes the rest on half the cores (`Loudest`; a cut that will not decode is counted).
  `fitted_preamp` is `None` where nothing was measured or all silent. None of it runs on the audio thread.
- `Impulse::with_headroom` holds a response's steady gain to unity, but a dispersive one can still lengthen a
  peak, which is why the fit runs and bounds it. The library never sees a correction (it takes `BandGains`).
- **A study kept before the bands were measured is measured alone, never studied again.** `to_study` lists a
  current study with `band_levels` or `band_peaks` missing or of another length as `unmeasured` (the library's
  thirteenth step clears 58-byte one-moment peaks, and the phones' seventeenth,
  `PEAKS_KEPT_AS_ONE_MOMENT_ARE_MEASURED_AGAIN`, does the same); `band_figures` updates those two columns,
  leaving print, recognition, verdict and `studied` stamp and stamping `measured_alone`, so a told device hears
  of it (`sync.md`'s *A part measured alone is told again*). An older `JUDGED_UNDER` study is studied whole.
- **Peaks kept before what came together need no schema step**: the 472-byte form is folded as it is
  (`BandPeaks::from_kept`), so an upgrade never fits to fewer songs, while `to_study` and `bands_to_measure`
  still ask for the whole length.
- **The press keeps the model as the first answer.** *Fit* sets the model fit at once, then
  `fit_the_preamp_to_the_queue` rereads the room file, builds `Applied` and measures in the background under a
  `Fitting` watch (a second press or a closed window replaces it), landing only if the shown bands are the ones
  measured; with nothing measured and a correction applied it lands `Applied::fitted_preamp`. An empty queue
  still reads the catalog.
- **The phones** do the same from their catalog (`MobilePlayer::fitted_preamp_to_the_queue`:
  `Catalog::loudest_kept` for documents with `BAND_PEAKS_BYTES` or the older shape, plus a decode of
  `unmeasured` queue songs), held to the phone's `PREAMP_AT_MOST_DB`, `None` for nothing measured.
  `documents_forget_where_the_peaks_gathered` clears a changed file's peaks.
  `enrichment::measure_the_unmeasured` measures old studies first in an opted-in recognition pass (a recognition
  key is required, so fetching artwork alone spends no battery) through `keep_bands`, which never overwrites
  whole figures.

## The listening test

A level-matched ABX of the equaliser against its bypass, or of restoration, resampler or dither against another
setting, on the Equaliser category's *Listening test* page (*A blind test* group, `views/settings/abx.rs`). The
arithmetic is `resonate-core::abx`.

- **A is the chain as set, B its bypass, each lowered and neither raised.** `Arms::matched` measures the mean
  power over a log sweep 20 Hz to 16 kHz and lowers the louder arm through its preamp, so no match clips; the
  residual is measured again and must be within `LEVELS_MATCHED_WITHIN_DB`, else `LevelsNotMatched`. Room
  correction stays on in both.
- **X is drawn up front from a seed** (`Session::new`, splitmix64; 1 to `TRIALS_AT_MOST` trials, 8/16/32
  offered). The p-value is the exact one-sided binomial tail; significant under `SIGNIFICANT_AT`.
- **An equaliser arm is heard by the equaliser's own command** (`SetEqualisation` of
  `Equalisation::auditioning`), so it splices and blends with no gap, click or callback change. Ending or editing
  the curve sends the real one again. The test needs a curve bound to the device in use.
- **The pane names no X**: trial, score, chance by guessing, verdicts, how levels were matched, which arm plays.
- **A setting's test chooses what is tested first** (`Testing`): A is the engine's `OutputSettings` shown as a
  reading, B the listener's choice among other values (`Chosen`, defaulting to the opposite: extend or off, low
  latency or very high, none or triangular). It begins on the background executor (`begin_the_audition`):
  restoration measures the song through both arms with a stop flag set when the handle drops, then `Audition` of A
  is asked and its answer awaited (`AUDITION_BEGUN_WITHIN`), so a refusal begins nothing; a refusal is a toast.
- **An `Audition` reaches one zone**, so the test and `Measuring` keep the zone they began on and every arm,
  end and *Stop* go to it (`RootView::send_to`), whichever zone is shown.
- **`resonate abx FILE [--trials N]`** (`crates/resonate/src/abx.rs`) runs the same session on stdin keys: one
  song repeated on the real output, the profile bound to the sink (`AbxNothingBound`, `AbxNoOutput` after
  `OUTPUT_WITHIN`, `AbxSeveralSongs`), `a`/`b`/`x` hear, `1`/`2` answer, `?` help, `q` quit. **A verdict is said
  only for a finished test** (one left early says the tally alone, since a verdict on an answered prefix is
  optional stopping). `--of restoration|resampler|dither` tests a setting (`contest_of`, with
  `--against-restoration`, `--against-quality`, `--against-filter-phase`, `--against-dither`,
  `--against-noise-shaping`; one of another test is `AbxAgainstElsewhere`).

### The audition

- **Restoration, resampler and dither run two chains side by side and switch by the equaliser's splice.**
  `Command::Audition(Some(Audition { contest, heard, lowered }))`: a `Contest` names what differs and writes an
  arm's settings into an `EngineConfig`. Beginning keeps the settings (`Contested`), rebinds with the heard
  arm's (one gap, at the start), and `bind` hands the `Output` the other arm's chain with a `Recall`.
  - Every block the heard chain consumes feeds both (a transparent heard plan takes the converting path), each
    arm counted on the ring's heard frames, so the two align frame for frame.
  - A switch (`hear_the_other_arm`) lays the other arm's kept frames from a splice point, blended, publishes the
    splice and swaps chain, plan, trim and recall: nothing rebuilt, nothing added to the callback. Owed while a
    splice or boundary waits; where impossible (DoP, draining tail, short ring) it rebinds. **A switch to an arm
    rendered further ahead than the ring has room for waits for room** (`switch_waits_for_room`: the graph drains
    half the excess with the pump still) rather than rebinding.
- **Refused**: two arms rendering alike (`ArmsAlike`), nothing playing or DoP (`NothingToAudition`). Published
  settings stay the ones set and `mode` the one begun on, so nothing names X. A volume or curve change reaches
  both arms; a setting command for a contested setting ends the audition first. No equaliser splice is made
  during one. `Audition(None)` restores, gapless where the set arm is heard unlowered.
- **Restoration's arms are level-matched by measuring them; the resampler's and dither's are flat**
  (`is_flat_in_level`). `levels_of` decodes the whole song through both arms (`MEASURED_IN_BLOCKS_OF`) with
  BS.1770's `LoudnessMeter`, leaving out `SETTLING_LEFT_UNMEASURED` (restoration is still learning). The arms may
  be built later than the song's start and the figure still holds, because the stage settles at one wall and
  level wherever it began (`audio.md`'s whole windows). The louder arm is lowered by a `Trim` on its input
  (`level_the_arms`), before every stage, so the ring's level arithmetic and dither's grid are untouched.
- **The phones** (`resonate-mobile/src/abx.rs`): `begin_listening_test(curve, trials)` (from the shown curve,
  48 kHz with no output open; `ListeningTestNothingToTest`, `ListeningTestTrials`, `ListeningTestLevels`),
  `hear_in_listening_test`, `answer`, `standing` (`TestStanding`), `end_listening_test` (sends the preferences'
  `Equalisation` back). `begin_setting_test(setting, trials)` blocks (restoration is measured first, so call off
  the main thread); `TestedSetting` becomes the `Contest`, levels are a `TestLevels`
  (`Matched`/`Alike`/`MeasuredAlike`/`Lowered`), and `setting_test_by_default` makes what a phone begins from so no
  front end keeps the rule (dither as played, `TestedDither::Shaped`). Both phones draw it on the *Listening test*
  page with the desktop's wording, words in `ListeningTestView.kt` and `ListeningTestWords.swift`, and end it
  when the page is left.

## Room correction

- **A measured impulse response is convolved before the equaliser.** `Impulse` holds per-channel taps at the
  measured rate (mono serves all; fewer channels wrap); `Impulse::at` redraws at the stream rate (`VeryHigh`,
  cached, time-aligned). A non-finite tap is refused. `engine::read_impulse` decodes any codec-readable file up to
  `LONGEST_IMPULSE` **with headroom** (`with_headroom` scales by the reciprocal of the greatest magnitude where
  above unity; a quieter response is never raised).
- `Convolver` is uniformly partitioned overlap-save over `realfft`, one partition behind, spectra shared across
  channels wrapping onto one response. `loudest_gain` transforms on a 2-3-5-smooth length of at least four points
  a tap and refines around the four loudest peaks (`refined_gain`), since a resonance between grid points sits
  about 0.2 dB above any bin. **A response is bounded** (`RESPONSE_BYTES_AT_MOST`, `ResponseTooLarge`, before any
  allocation). A track's end flushes the whole tail.
- `EngineConfig::convolution`, `SetConvolution`, key `convolution`: the plan is `Converted` and a change rebinds,
  no retune. One response for all devices. The desktop reads one on a background thread
  (`SettingsShown::reading_the_room`: a second pick replaces it, *Stop correcting* drops it).
- **The preamp fit covers it** (the decode runs the `Convolver`, the bound multiplies its response).
- **The phones keep one response file** (`resonate-mobile/src/room.rs`). `keep_room_correction(bytes,
  extension)` refuses extensions outside `AUDIO_EXTENSIONS`/`HRIR_EXTENSIONS` or over `IMPULSE_BYTES_AT_MOST`,
  stages as `room-correction-candidate.*`, reads it back and only then replaces `room-correction.*`, so a bad file
  leaves the kept one. **A single file crosses in chunks, never whole** (`begin_room_correction`,
  `stage_room_correction`, `finish_room_correction`, `abandon_room_correction`; chunk size from
  `room_correction_chunk_bytes`), the candidate held under `writer::Held`, dropped past its limit
  (`SOFA_STREAMED_BYTES_AT_MOST` for `.sofa`) or if unreadable. A chunk with nothing begun is `ImpulseNotStaged`.
  So a large set is read by ranges and never held as bytes. `apply_room_correction(on)`,
  `kept_room_correction`, `forget_room_correction`. Both apps keep `room-correction` (on) and
  `room-correction-name` with the playback preferences and apply it at start, a missing file turning it off with a
  notice.

## Crossfeed and binaural responses

The stereo image, apart from the transducer: both are stereo-only, off by default and make the plan `Converted`.

- **Crossfeed is a Bauer-style stage** (`Crossfeeder`): each ear gets the other channel delayed `DELAY_SECONDS`
  and one-pole lowpassed. `Crossfeed` (`off`/`light`/`moderate`/`strong`, key `crossfeed`) uses bs2b's figures
  (650 Hz/9.5 dB, 700/6, 700/4.5). **Level-compensated by construction**: cross and direct gains are divided by
  `1 + b`, so no output passes the largest input; low mono keeps its level, mono treble falls by `1 + b`.
- **The lowpass word is guarded** (`lowpassed`), since the chain is kept across gapless rows and a poisoned word
  would silence the cross feed until a seek. Non-stereo is refused; `crossfeed_config` plans it only on a stereo
  stream after the remix.
- **It runs first in the back**, before the equaliser, so a headphone correction has the last word on the
  transducer. `SetCrossfeed` rebinds (heard a ring later); DoP refuses it. The phones offer it as
  `PlaybackPreferences::crossfeed` (`CrossfeedLevel`), kept under `crossfeed`.
- **A two-by-two response is the same convolver over four taps.** `Impulse::crossed` takes exactly
  `CROSSED_RESPONSES` channels LL, LR, RL, RR (*XY* is input X heard at output Y); any four-channel *Room
  correction* file is one. `Impulse::binaural(left, right)` joins two stereo files (refusing non-pairs, typed
  errors). `read_binaural_pair` joins unscaled and applies `with_headroom` to the whole (each alone would change
  the balance); `binaural_wave` writes it as the one four-channel float WAVE the settings name.
  - The desktop's *Choose a pair…* keeps `binaural-response.wav` through `write_atomically` from a `Held` stage,
    sweeping stages whose writer is gone; the phones keep `keep_binaural_room_correction` as `room-correction.*`.
  - Four channels convolve as crossed only on a stereo stream. Headroom is the larger of each ear's summed
    magnitudes (`crossed_gains`). The preamp model reads a correction channel by channel so it understates a crossed
    sum; the decode is exact.

### SOFA sets

- **A SOFA set of head-related responses is read as the same two-by-two response** (`resonate-codec/src/sofa.rs`,
  `read_hrir`; `HRIR_EXTENSIONS` is `sofa`, apart from `AUDIO_EXTENSIONS` so a scan never admits one). `read_impulse`
  and `read_binaural_pair` ask it first and fall through to the decoders where the sniffed magic is neither HDF5 nor
  netCDF-3 classic (never the extension), so choosers, the `convolution` key and phone pickers need no path of their
  own. Faults are `codec::Error::Sofa { location, source: SofaFault }`.
- **Containers**: HDF5 through `hdf5-reader` (pure Rust, read only, no rayon or lz4, chunk cache 16 MiB, chunk at
  most 64 MiB, float32/64, deflate and shuffle), or netCDF-3 CDF-1/2/5 through our own `netcdf.rs` (`Classic`; no C
  library). Another `CDF` version is `ClassicVersion`. One `Variable` enum serves both.
- **Never trust a declared shape**: every count is checked against bytes left before allocating, every shape
  (`Data.IR` is `[M, 2, N]` or `[M, 2, E, N]`) before a read, with limits on `M` and `E` and the response cut at
  `LONGEST_IMPULSE`.
- **A seekable set is read by ranges, not whole** (`Container::streamed`; ranges over `STREAMED_READ_AT_MOST` or past
  the file refused), held up to `SOFA_STREAMED_BYTES_AT_MOST`; a non-seekable stream is one buffer of at most
  `SOFA_BYTES_AT_MOST`. Only the chosen measurements are read.
- **Where the speakers stand is one `Speakers`** (`resonate_core::eq`): `SpeakerAngle` (5 to 90, `STANDARD` 30),
  `SpeakerElevation` (-30 to 60, `LEVEL`) and `HeadYaw` (-90 to 90, `AHEAD`, positive left); keys `speaker-angle`,
  `speaker-elevation`, `head-yaw` (a value outside range costs that key alone). Left speaker at `angle` left, right
  mirrored; **a head turned `yaw` left sees each speaker `yaw` the other way**, so a free-field set is looked up at
  azimuth less yaw. The *Room correction* page's *Where the speakers stand* group has a stepper and presets for each;
  a change rereads the held response, and every read (shape look, fit, pair) asks at the worn trio.
- **Free-field lookup** (`SimpleFreeFieldHRIR`, `neighbours_of`): the nearest measurement by angle (radius ignored)
  must be within 45 degrees (else `NoMeasurementNear`, never answered with a far one); within `EXACT_WITHIN_DEGREES`
  it is taken whole. Otherwise interpolate inside a Delaunay triangle of nearby measurements on the tangent plane
  (`surrounding`, `TRIANGLE_*`), else along the ring of the nearest elevation (`along_the_ring`, gap at most
  `RING_GAP_AT_MOST_DEGREES`), else up to three nearest by inverse square (`NEIGHBOURS_WITHIN_DEGREES`).
- **A free-field blend is of magnitude and delay apart** (`magnitude_and_delay`): onsets (first tap at a tenth of
  peak) are averaged, magnitudes averaged, a minimum-phase response rebuilt (floored at `SPECTRUM_FLOOR`) and laid
  at the blended onset. A time-domain sum cancels at high frequencies (log-spectral error 5.5 dB against 0.18 on a
  coarse set).
- **A speaker set** (`MultiSpeakerBRIR`, four-dimensional) is **summed with onsets aligned** (`aligned_sum`), since a
  room's reflections are not minimum phase. The listener view nearest the head's heading is read, the speaker carried
  into that view's frame (`Room::seen`, honouring measured pitch and roll; a view along the vertical falls back to
  yaw), and emitters looked up like measurements.
- **Geometry**: emitter direction is its position less `ListenerPosition`, taken with its radius; a position is
  read in its own unit (`metres_in`, else `LengthUnitUnknown`); `Type` is `spherical` or `cartesian` (front, left,
  up), anything else `PositionTypeUnknown`, missing `MemberMissing` (not for the view).
- Left speaker gives LL and LR (receivers 0 and 1), right RL and RR, the `crossed` order. `Data.Delay` is laid as
  leading silence. `Data.SamplingRate` outside 8 to 768 kHz is `RateNotUsable`; the response is redrawn and
  headroomed like any other.
- `fuzz/fuzz_targets/sofa.rs` feeds `read_hrir_bytes`; fixtures come from `hdf5-writer` and `netcdf::written`.
- **Phones** offer `.sofa` beside audio (Android `RESPONSE_DOCUMENTS`, iOS `responseTypes`), keep it as
  `room-correction.sofa`, and hold the speaker trio (`set_speaker_angle`, `set_speaker_elevation`, `set_head_yaw`,
  out of range a `Domain` error; `speaker_limits` hands them the bounds). A move rereads the set (a set that will not
  read there leaves the pair and correction standing). Both *Room correction* pages offer the three under *The
  speakers* once a response is kept, persisted as `speaker-angle`, `speaker-elevation` and `head-yaw`.

## The binding

- **Measured for one pair of headphones, so bound to a device**: `Equalisation` is `enabled`, a `BTreeMap` from
  `NodeName` to profile and a fallback (a map, since a list makes equality order-dependent in a value compared 60
  times a second). Values are `Arc`s.
- **The engine resolves, not the pane**, since `select_sink` falls back to the default: `plan_for` takes the sink
  (`Output::bound` records it) and `Equalisation::for_sink` finds a binding under any name it answers to
  (`audio.md`'s *A sink may answer to more than one name*). `eq_config` is the one place a name becomes a profile.
- **`config.toml`**: `equaliser` (on/off), `equaliser-profile` (fallback), `[equaliser-for]` (`node.name` to
  binding). The fallback is a key, so a sink called `default` is bindable. A dotted node name is one quoted key.
- **A binding is a kept profile or the device's own curve, as a type** (`Binding::Profile` | `Own`), written as the
  name or `true`; `false` is refused in the fallback and passed over in the table. An unshaped own curve is flat,
  which `is_transparent` keeps out of the chain.
- **A binding that cannot be read plays flat, never the fallback's curve**, with a warning, in both resolvers
  (`resolved_in` and `EqualiserModel::equalisation`); terminal and pane say it plays flat.

## Setups of one output

A listener with headphones and speakers on one DAC keeps named setups for the output and switches between them.
Each holds its equaliser binding, room correction (response and speaker trio), crossfeed, `ChannelFold`, balance,
swap, polarity, resampler quality, phase, dither, noise shaping, restoration and volume levelling. The switch,
bit-perfect, buffer, DSD and device volume stay the output's or the program's.

- **`resonate_core::Setups<S>`** is the named setups and the chosen one (`None` is the standard settings): a
  `SetupName` is trimmed, non-blank, at most `LONGEST_SETUP_NAME`, unique ignoring case; at most `SETUPS_AT_MOST`.
  The engine's `Setup<E>` is `Processing`, a binding and a `Room`; `OutputSetups<E>` is keyed by `NodeName`, with
  `owner_of` trying the name then an alias.
- **A switch sends only the commands for what moved** (`Processing::commands_from`), so each follows its own rule;
  the room is a `SetConvolution` read at its speakers and the curve the whole `SetEqualisation`. A balance held on
  its rail while the output or setup moves is first kept in the setup it was dragged under
  (`keep_the_balance_under`).
- **`config.toml` `[output-setups."<node.name>"]`** holds `chosen` and a `setups` table, each taking the standard
  keys (`SETUP_KEYS`). A missing key reads as standard; a bad value warns and stays standard; a foreign key or a
  `chosen` naming none is dropped. **A file without the table plays as it did.** The pane writes a device's whole
  table (`Setting::OutputSetupsFor`), an emptied output losing it.
- **Bindings in force are the file's with each chosen setup's over them** (`bindings_in_force`, binary and window);
  the fallback is never a setup's. At start `engine_config` wears the chosen setup of the named device (a flag
  outranks); a device reached by following the default is worn by the window.
- **The window follows a zone's output** (`views/root/wearing.rs`, `wear_the_setup_of`), sending `commands_from`
  against the zone's settings where output or chosen setup differ from what was worn (`SetupsHeld::worn_by`).
  **A setting changed while a named setup is chosen is kept in it** (`store_for`/`forget` through
  `SetupsHeld::stored`/`forgotten`), the standard left alone. A new setup is what the output plays now; a binding to
  the own curve is copied to a kept profile (`kept_apart`), so each setup's curve is its own.
- The terminal's `eq` binds the standard settings; `play` wears only the setup of a device it names.
- **Phones keep theirs in the catalog, per output route** (`mobile.md`'s *Setups of an output*): curve, ReplayGain
  mode, quality, phase, restoration, crossfeed, fold, balance, swap, polarity and room-correction on; no dither or
  levelling, and one room response per phone.

## The formats

- **Profiles are files, not rows**: `$XDG_DATA_HOME/resonate/equaliser/<name>.txt`, EqualizerAPO text, hand-editable,
  so `play` and `eq` work with no catalog.
- **A save edits the standing text rather than writing the model** (`apo::edited`): each line has a role, bands are
  aligned by longest common run, every other line (comments, `Include:`, `Device:`, `If:`) stays, and a `Surplus`
  filter past `MAX_BANDS` goes with any save that changes the profile (else removing a band brings the 33rd into
  play). The edit is read back; on mismatch it tries once stating the preamp, else writes fresh. An untouched model
  leaves the file. Line ending, UTF-8 mark and encoding are the file's (`text::restored`, else UTF-8).
- **An import keeps the source bytes** (`keep_read`, `keep_own_read`); an export is a save over the kept file.
  Writes stage `.<name>.<pid>-<n>.new` under `writer::Held`, rename, sync the folder; a save sweeps gone writers'
  stages.
- **`ProfileName::new` is at most `NAME_AT_MOST` bytes and legal on every filesystem** (refuses `: * ? " < > |`,
  trailing dot, Windows device names, slashes, controls, `.`, `..`); `ProfileName::after` spells an AutoEq label into
  one. **A profile already on disk keeps loading under the old rule** (`ProfileName::standing` refuses only what
  leaves the folder). Names apart only in case are one file on macOS and Windows, so `Store::holds` answers either.
  `names`/`owners` keep the first `PROFILES_AT_MOST`.
- **An own curve is a profile file no name can reach** (`Store::own`/`keep_own`: `own/every-other-device.txt` and
  `own/device-<node.name>.txt`, name escaped byte by byte; too long is `DeviceNotNameable`). The `device-` prefix
  keeps a device called `every-other-device` off the fallback's file.
- **One switch for all devices**: `eq --off --for` and `--on --for` are refused; `--unbind` lets a device go.
  `--suggest` reads the sink `--sink` or the default names, so `--for` is refused beside it.
- **The CLI shapes an own curve like the pane** (`eq --own` binds and switches on, beside `--import`/`--fetch`/`--export`;
  `--forget-own` takes the binding only if it was the own curve, else `NoOwnCurve`). An own curve outlives its
  binding on purpose; `--list` shows own curves, a broken file being an `unreadable` row.
- **A profile is read as far as it parses, never failing on a line**: `Preamp:` lines sum; `BW`/`S` convert to Q
  (`Oct` or `Hz`, unnamed octaves); comma decimals and `#` comments read. Only `LARGEST_PROFILE` (bytes, before
  decoding; `LARGEST_TEXT` only backstops a text caller) and `LINES_AT_MOST` refuse; surplus filters are counted. An
  unreadable value takes its default (`unread_values`); **`If:`/`ElseIf:`/`Else:`/`EndIf:`/`Include:` are followed by
  nothing** and lines between are left out and counted, since the branch is unknown.
- **A file correcting several devices is read as the first it names** (`Device: all` or none reaches all).
- **What a read gave up is said** (`passed_over`, `approximated`, `clamped`), CLI and window alike.
- **Nothing is kept, read or played lifting past `BOOST_AT_MOST_DB`; a file already past it loads held, never
  refused** (`lifts_within_the_bound`). `take_back_the_lift` lowers the preamp; where even the deepest preamp is
  not enough, `held_to_the_lift` switches off the last bands (kept, written switched off).
  - **Import refuses rather than cuts** (`Store::read_in` on the file as written, `apo::read`,
    `PeakTooHigh`; the phones `ProfileTooLoud`). `read_profile` holds at `FITTED_AT`, so kept, own and AutoEq files
    load held and are written held at the next keep.
  - The desktop editor refuses a band edit past the bound (a preamp lowered under a drag would chase the pointer);
    a preamp raised stops at it. `Profile::at_rate` holds at the playing rate, so the bound holds at play whatever
    built the profile.
- **An AutoEq GraphicEQ line is a conversion, and the importer says so**: fitted onto the 31 third-octave centres at
  `Q::THIRD_OCTAVE` over `FITTING_PASSES`, clamped to `BandGain`'s range, bands under `WORTH_A_BAND_MILLI_DECIBELS`
  dropped and refitted; points interpolate in log frequency, ends held.
- **A fit does not travel: a profile keeps its curve, refitted at the playing rate** (the bilinear warp is part of
  what a 48 kHz fit compensates). `Target` (sorted points, thinned past `TARGET_POINTS_AT_MOST`), `fitted_to` fits at
  `FITTED_AT`, `at_rate` refits; a `Curve` remembers its rate, so `at_rate` is idempotent (the listening test's
  levelled arm keeps its matched preamp). Fits are cached for `FITS_KEPT_FOR` rates outside `PartialEq`. A
  hand-moved preamp is carried as its distance from the fitted one. A `Target` profile is written as `Preamp:` plus
  the `GraphicEQ:` line; editing bands lets go of the curve.

## A measurement of your own

A second correction source beside AutoEq: the listener's own frequency-response measurement fitted to a target.
`resonate-eq` only, no network; desktop, CLI and both phones.

- **A response is read as far as it parses** (`measurement::read_response`, through `text::decoded`): sorted points,
  first of a repeated frequency, implausible ones dropped; at least `POINTS_AT_LEAST`, at most
  `LARGEST_MEASUREMENT`; lines that are no point are `passed_over`. Layouts: REW export (`Layout::Rew`), headed CSV
  such as AutoEq's `frequency,raw` (`Headed`), plain pairs (`Plain`); comma decimals read.
- **Targets are data**: `BuiltIn::{Flat, HarmanOverEar2018, HarmanInEar2019}`, the Harman curves AutoEq's published
  CSVs in `crates/resonate-eq/targets/` with `LICENSE-AutoEq` (named in `COPYRIGHT`). Any other target is a file.
- **The fit** (`fitting::fit`): both are smoothed to a sixth of an octave on 256 points and level-set over 500 Hz to
  2 kHz (both must reach both, `ResponseMissesTheMidBand`); weights fall above 6 kHz (a treble dip is mostly the
  rig). A greedy pass picks peaks and at most one low and one high shelf from a dictionary, gain held to
  `boost_at_most_db`/`cut_at_most_db`, stopping under `WORTH_A_BAND_DB`; then each gain is settled on the exact
  biquad and `REFINING_PASSES` re-settle all. Preamp is `fitted_preamp(FITTED_AT)`. Nothing worth a band is
  `NothingToCorrect`, never a flat profile.
- **The result is an ordinary parametric profile** (no `Target`, so not refitted per rate), kept by
  `Store::keep`/`keep_own`; `Store::fit_file` answers `Measured`.
- **From `eq --fit-measurement FILE [--target NAME|FILE]`** (default `harman-over-ear-2018`; `--profile`, `--for`,
  `--own` as `--import`), and from the *Your own measurement* page (*Fit toward*, *Fit a measurement…*), on the
  background executor, online or not.
- **Phones fit through one function** (`resonate-mobile/src/measurement.rs`: `fit_measurement`), giving an
  `EqualiserImport` (held to phone bounds, `clamped`) with the errors before and after; the desktop's fit of the same
  bytes. `measurement_offers` hands them targets and `bytes_at_most`. Refusals are `Error::Measurement { file,
  source }` naming the file, or `UnknownTarget`. CPU work, so call off the main thread.

### Measuring live

- **`resonate eq --measure`** (`measuring.rs`) plays a sweep, records and fits as a file does. `resonate_dsp::Sweep`
  is an exponential sine sweep 20 Hz to 20 kHz over `SWEEP_FOR` at 48 kHz, -20 dBFS (`SweepBand`, `SweepLength`).
- `Listener::play_and_record` opens capture first, then a playback stream of its own **straight to the device, never
  through the engine**, so equaliser, convolver and crossfeed do not colour it; a lost capture reopens, and it records
  `HEARD_AFTER_THE_SWEEP` past the sweep. `stop` ends it at once (`Error::Stopped`).
- **Deconvolution is regularised spectral division** (`Sweep::heard_as`). **A recording that heard no sweep is
  refused, not fitted**: the peak must stand `PEAK_OVER_NOISE_AT_LEAST_DB` over the floor (`SweepLostInNoise`), the
  floor being the **90th percentile outside the gate** (`noise_floor_of`), since a median falls among near-nothing and
  white noise alone stood 35 dB over it. Latency only moves `delay_frames`; the impulse is gated -5 ms to 400 ms
  (cutting distortion, which precedes it), the tail Hann-tapered. `Heard::response` reads 48 points an octave.
- **The microphone is taken flat unless `--calibration FILE`** is taken off point by point (the help says otherwise
  the fit corrects it too).
- **A kept name is refused unless `--replace`** (`ProfileKeptAlready`) for `--import`, `--fetch`,
  `--fit-measurement` and `--measure` (before the sweep plays); `--fetch-every` passes a held device over; `--own` is
  not asked. **`--measure --for X` plays through `X`**; a different sink is `MeasuredThroughAnother` before any sound.
  `--keep-measurement` writes headed CSV atomically (`kept_whole`); `--microphone` names the mic (none: the desktop's
  monitor, which measures no room). `measuring::Rig` is the seam a fake output and capture test through.
- **The window's *Measure* is the same path behind `resonate_ui::Measures`** (the binary's `Sweeping`), answering
  `Unmeasured`: silence, stopped, lost in noise (`missed_the_room`) and other failures are told apart. The *Measure
  your room* group holds the microphone choice (`ListenModel`, shared with the Listen sheet), *Measure*/*Stop*,
  a calibration file and a *Keep as* name; `measure_the_room` runs on the background executor, one at a time.
- **Shared below both front ends**: `Sweep::for_measuring`, `heard_for`, `Response::from_levels`,
  `Response::calibrated_by`.
- **Phones measure through a sweep beside the engine** (`measurement.rs`, `mobile.md`): `measurement_rate_for`,
  `measurement_sweep`, `fit_recorded_sweep` (deconvolve, optional calibration, fit). Android plays it through a
  short-lived `AudioTrack`, iOS through an `AVAudioPlayerNode`, each with the player paused (`android.md`,
  `ios.md`). Silence, no sweep heard, too short or under 40 kHz is `Error::Sweep`.

## AutoEq

- **Index `results/INDEX.md`; matching in `resonate-eq`.** No search endpoint: `Corrections` answers the catalogue and
  one device's profile; `search`/`suggest` are pure.
- **A row names one device or is skipped**: the folder's last segment must equal the label (integrity check on
  untrusted text), split on `") by "`. **`DeviceId::new` refuses** an empty or over-long path (`PATH_AT_MOST`), a
  leading slash, backslash, control character or `.`/`..` segment, since the id reaches a URL and a filename.
- **`suggest` answers nothing rather than a guess**: Bluetooth names are model alone with words appended, so it
  matches outright, or on the model minus maker where the rest is telling; refuses a description naming a socket;
  prefers the longest name; nothing on a tie between two devices (`tests/whole_index.rs`;
  `RESONATE_AUTOEQ_INDEX` runs the whole index).
- **Measurers are ranked** (`MEASURERS_BEST_FIRST`: oratory1990, crinacle, …), breaking only a tie of match and name
  length. **A listener's measurer outranks it** (`search_preferring`/`suggest_preferring`, `eq --measurer`,
  `equaliser-measurer`, `[equaliser-measurer-for]`; flag over device over global). The *Headphone correction* page's
  *Preferred measurers* group chooses both live.
- **The whole index is one request; several devices are fetched in one ask** (`Corrected::profiles`, paced, a
  `Fetched` each). `eq --fetch-every TEXT` keeps every measurer's correction of every matching device as
  `<label> (<measurer>[ on <rig>])` for ABX comparison, at most `FOUND_AT_MOST`. A loopback test holds the User-Agent
  `resonate`.
- **AutoEq stays the one online source, by decision.** squig.link is a tool's convention, not a published API (no
  terms, no rig or compensation, so fitting it toward Harman would be a guess). A listener uses `--fit-measurement`.
  Another source lands as a `Corrections` impl once it documents its API and rig.
- **Cached in catalog and process**: `corrections_index`, `corrections_kept` are `V1` tables (`library.md`); index 30
  days, device 90, misses kept; `Remembered` is `Fresh` or `Stale`, stale read where asking fails; a stamp ahead of
  now is stale.
- A URL is escaped once, in `query.rs` (`escape_path`).

## The pane

- **The category's page is switch, bindings and curve; every tool is a page of its own** (`ui.md`): *Equaliser*,
  *Bound to each device* (a segmented row per device), *Bands*, then rows to *Headphone correction*, *Your own
  measurement*, *Measure with a microphone*, *Room correction* and *Listening test*.
- The curve is as wide as the column, height by `CURVE_ASPECT` clamped between the theme's bounds.
- **The curve is shaped where drawn; typed numbers are the exact way in**: press empty to add a peaking band, drag a
  handle, wheel to turn Q, secondary press removes. `curve.rs` is the pure pointer arithmetic; `narrowed` takes a
  step for a trickle. `handle` lifts by the preamp, `placed` subtracts it.
- **The drawn range is frozen while a band is held** (`HeldBand`), else the scale moves under a still pointer.
- **The pane is the device in use's** (`PlayerModel::sink_in_use`). A press with nothing bound gives it an own curve
  and switches on. *Bound to each device* lists fallback, plugged devices, then `unplugged` bindings so stale ones can
  be removed.
- **Sound follows the pointer; a drag never reshapes the chain**: the whole `Equalisation` is sent at most every
  `DRAG_TOLD_EVERY`. The file write is debounced by `PROFILE_SETTLES` and never lost (`saved_on_leaving`).
- **What the engine is told is held in memory, not read back** (else an edit arrives late): `EqualiserModel::held`;
  a pending save is written on moving away; a replaced bound file raises `untold`. **Bindings changed from outside are
  followed** (`Followed::Bindings`, `EqualiserModel::rebound`, the unsaved edit written first).
- **The range follows the curve** (`widest_drawn`, rounded to `LEVEL_MARKED_EVERY_DB`, at least
  `DRAWN_BETWEEN_MILLIBELS`). The response is computed on profile change (revision plus rate, `curve_rate`), with the
  preamp; the peak beside it is before it.
- **One `Field` and an `Editing { row, cell }` cursor edit every cell**: Enter commits, Escape or an outside press
  cancels, Tab takes the value or cancels a refused one. A cell opens with the shortest exact text
  (`written_exactly`), so Enter on an untouched cell changes nothing; `Field::open_with` keeps undo within the cell.
  `equaliser::read_typed` takes units in any case, `1,000` as thousands, else a comma decimal.
- **The pane owns names, the engine resolution**: every edit writes `Setting::EqualiserFor` and sends the resolved
  `Equalisation`. `Curve` is `Kept(name)` or `Own(owner)`; a forgotten profile unbinds every device naming it.
- **A binding under an alias is carried to the sink's name** by the window (`carry_bindings_to_renamed_sinks`,
  `Bindings::carried_to`, `Measurers::carried_to`, an own curve's file moving with it). A run with no window only
  reads the alias.
- **Keyboard**: a band moves through its number (`BAND_CONTEXT`, `answering_on_a_band`, `equaliser::nudged`).
- **A shown own curve can be kept as a profile** (`Store::keep` under the device's description, `unused_name`) **or
  discarded** (two presses, `Armed::DiscardTheCurve`; it unbinds first).
- **Each kind of fetch runs in its own background task**, so one cannot drop another.

## The phones

- **One parametric curve** (`resonate-mobile/src/equaliser.rs`): `PlaybackPreferences::equaliser` is an
  `EqualiserCurve`; `EqualiserCurve::profile` is the one way to a `Profile`, sent as the `Equalisation` fallback,
  the phones binding curves to outputs themselves (`ios.md`, `android.md`). A name change alone sends nothing
  (`sounds_unlike`).
- **Bounds are refused typed before any command**: `MAX_BANDS`, `LOWEST_HZ` to `HIGHEST_HZ`, gain and preamp
  within `GAIN_AT_MOST_DB`/`PREAMP_AT_MOST_DB`, Q 0.1 to 40, NaN failing; `equaliser_limits` hands them to Swift and
  Kotlin. **The sum is held too**: `commands` refuses a changed curve lifting past `BOOST_AT_MOST_DB`
  (`ProfileTooLoud`).
- **The drawn curve is the stage's arithmetic** (`response_curve`, core's `sweep`, stream rate or 48 kHz).
- **The phones hold the room correction they apply** (`Room::applied`), and `MobilePlayer::applied(curve)` is the
  one input of both fits. `fitted_preamp` is `Applied::fitted_preamp` held to `PREAMP_AT_MOST_DB`, then
  `fitted_preamp_to_the_queue`; neither phone keeps peak arithmetic.
- **An import becomes editable bands and says what it gave up** (`parse_eq_profile`, `auto_eq_profile`,
  `EqualiserImport`): `OFF` filters dropped, channel masks kept (`ChannelSet`, 0 refused as `BandChannels`), values
  held to bounds (`clamped`), a GraphicEQ line a 48 kHz fit (`converted`; editing lets the target go).
- **Kept as EqualizerAPO text** (`equaliser_text`), under `equaliser-curve` and `equaliser-curve-name`.
- **One preset table** (`equaliser_presets`: Flat, Bass boost, Bass only, Bass cut, Vocals, Warm, Bright, Treble
  cut, Rock, Electronic): ten-octave-band curves, boosts lowering the preamp for headroom except Bass only. Phones
  keep only icons. A curve is shown as a preset by name, or Flat with no gain; editing clears the name.
- **Both phones draw one page** (`android.md`, `ios.md`): switch, *Only for <output>*, graph, band chips, the chosen
  band's card, *Preamp*, *Presets*, *Corrections* rows (headphone, microphone, room, listening test, other
  outputs' curves) and *Reset curve*. A drag starting on a handle edits, else scrolls; handles are at least 48 dp
  (44 pt) and have accessibility actions; tap adds nothing; an edit is a draft committed on release; editing switches
  on, only the switch switches off. A measurement or test ends when its page is left. Settings are grouped *Sound*,
  *Library*, *Online & services*, *Devices*, *Appearance*, *App*.
- **Ten octave bands are a layout, not the model** (`ten_band_curve` at `EQUALISER_CENTRES`, Q √2; `ten_band_gains`
  only for exactly that layout). With no `equaliser-curve` the store reads the flat, transparent default.
