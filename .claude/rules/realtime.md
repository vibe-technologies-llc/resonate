---
paths:
  - "crates/resonate-engine/**/*.rs"
  - "crates/resonate-mobile/src/output/oboe_render.rs"
  - "crates/resonate-mobile/src/output/oboe_frames.rs"
  - "crates/resonate-audio/src/handover.rs"
  - "crates/resonate-audio/src/aligned.rs"
  - "crates/resonate-wasapi/src/fill.rs"
  - "crates/resonate-wasapi/src/render.rs"
  - "crates/resonate-apple/src/render.rs"
  - "crates/resonate-apple/src/buffers.rs"
  - "crates/resonate-apple/src/clock.rs"
  - "crates/resonate-coreaudio/src/fill.rs"
  - "crates/resonate-pipewire/**/*.rs"
  - "crates/resonate-dsp/**/*.rs"
  - "crates/resonate-listen/src/recording.rs"
  - "crates/resonate-core/src/rt.rs"
---

# Realtime discipline

PipeWire's `process` callback runs on the data thread (`StreamFlags::RT_PROCESS`; playback via
`StreamRequest::realtime`, which the engine sets; capture always). Its only job: ring → graph
buffer. Decode, resample and dither stay on the engine thread, since a top-quality sinc resampler
cannot fit a 256-frame callback budget. Exception: a track that cannot seek decodes on a worker
(`audio.md`). The engine thread has no slack either, hence `[profile.dev]` optimising every crate on this
path (`build.md`); costs measured on an unoptimised build mean nothing.

In the RT modules and everything they call:

- No allocation; no `Drop` that allocates or frees.
- No lock, **`parking_lot`'s included** (it spins, then futex-waits). RT-visible state is atomics
  (a level is an `f32` stored via `f32::to_bits`).
- No `unwrap`, `expect`, `panic!`, `unreachable!`, `assert!`; `debug_assert!` only.
- No `[i]` / `[a..b]`: use `get`, `get_mut`, `chunks_exact`, `as_chunks_mut`.
- No division or `%` by a non-`NonZero`.
- Fallible ops return `RtFault` (`resonate-core::rt`): `Copy`, no heap pointer, no `Drop`; escalated
  off-thread via an SPSC queue whose atomic overflow counter surfaces as `RtFault::Dropped`. Only
  `Underrun` and `Dropped` exist (what the ring raises), so `collect_faults` matches exhaustively.

Fourteen RT modules, each headed `#![deny(clippy::unwrap_used, clippy::expect_used, clippy::panic,
clippy::unreachable, clippy::indexing_slicing)]` (allocation, locks, `assert!`, unguarded division
rest on this discipline alone):

- `resonate-mobile/src/output/oboe_render.rs` and `oboe_frames.rs`: preallocated ring bytes to
  Oboe frames of whichever shape the stream opened in (`f32`, `i16` or `i32`, mono or stereo:
  `rendered` over a `Frame`, compiled on the host too); short fills zero the rest and publish
  completion/failure through atomics.
- `resonate-audio/src/handover.rs`: the reshape of the backends that cannot move the engine's ring
  into an open stream. `Fed` is the callback's source and two preallocated one-way `rtrb` queues
  (one handed in, two spent), as `process::Fed` is PipeWire's: `Fed::source` pops a handed source
  first thing in each callback, swaps it in and pushes the old one onto the way back, so the callback
  never drops a source (it takes nothing while the way back is full). `Handing`, on the stream's
  side, lets the spent go and reports room. Oboe's `Rendering`, the AudioUnit callbacks' `Rendering` (RemoteIO and the HAL unit) and WASAPI's
  `Playing` all read `Fed::source` (`resonate-mobile` reexports it as `output::handover`).
- `resonate-audio/src/aligned.rs`: `left_aligned` shifts each 24-bit word of a buffer against the
  top of its 32-bit container in place, for the devices that carry it there (WASAPI's 24-in-32, the
  HAL's 32-bit client format).
- `resonate-wasapi/src/fill.rs` and `render.rs`: the WASAPI render cycle (`windows.md`).
  `fill_buffer` takes the quantum the device has room for out of the source into a scratch buffer
  allocated when the stream opened, zeroes a short fill, shifts a 24-bit word against the top of its
  32-bit container (`left_aligned`) and reports how many frames were music; `Cycle::turn` then hands the scratch
  to the `Buffer`'s `write`, which for a WASAPI client is `AudioRenderClient::write_to_device`, `GetBuffer`, a copy and `ReleaseBuffer`, so the
  cycle allocates nothing. `fill.rs`, `clock.rs` (the audio clock's arithmetic) and `render.rs`' `Cycle`, generic over the
  `Buffer` it writes to, are portable and tested on every host against a fake buffer; `render.rs`' `Playing` and its client are
  `cfg(windows)`. The cycle runs on the stream's own thread, woken by the endpoint's event, and
  publishes the frames between the write head and the device position through `StreamClock::note` once it has written,
  so the latency counts the frames that cycle wrote (`the_latency_a_cycle_notes_counts_the_frames_it_wrote_by_the_devices_clock`);
  the fill is stamped with the frames ahead before the write; unlike the three callbacks above it is a loop on a thread the crate owns,
  not a function the system calls, so a panic would end that stream's thread only (`panic = "abort"`
  makes it the process in a release build all the same).
- `resonate-apple/src/render.rs`, `buffers.rs` and `clock.rs`, and `resonate-coreaudio/src/fill.rs`:
  the AudioUnit callbacks, RemoteIO's on iOS and the HAL unit's on macOS. `render` (which catches a
  panic through `guarded` and aborts) reads `mach_absolute_time` (`clock::host_ticks`), hands the
  system's own interleaved buffer (`rendered`, reading the buffer list, answering a list that declares no buffer without touching its stale first one) and the host time in
  nanoseconds (`HostClock::nanos`, an integer multiply and a `NonZero` divide by the timebase read
  as the unit opened) to a `Render`, which is `Rendering::fill`: it fills the buffer from the
  source, zeroes a short fill, lays a 24-bit word against the top of its 32 bits where the stream
  carries one (`left_aligned`) and publishes emptiness through an atomic; `hear` is the input
  unit's callback, pulling the device's frames into a scratch buffer allocated as the unit opened
  (`heard`, never past it) and handing them to a `Hear`. They allocate nothing and touch no lock.
  The buffer handling, the clock's arithmetic and the fill are on the host as well, so their tests
  run there.
- `resonate-engine/src/ring.rs`: what the graph pulls from; fader and trim scale in place, fade
  state from atomics (one `Fading` of open, silencing or quiet, which the callback moves to quiet
  only by a compare-and-swap from silencing, so a play landing mid-pull is never left marked quiet:
  `a_play_landing_while_a_pull_fades_out_leaves_the_ring_sounding`), each rendered level's start from a preallocated SPSC queue (a gapless turn
  between rows steps to a heard level held in a fixed array of `TURNS_HELD` atomics, one slot a
  turn by its `Turned` count, so up to `TURNS_WAITING_AT_MOST` turns wait at once each at its own
  level; every slot and the current level are movable by `hear_across` while turns wait, and a
  later `hear_at` outranks every step through an atomic turn count). A splice (an
  equaliser change or a listening test's switch of arms, `audio.md`) arrives as two atomics behind a `Release`d count; the consumer pops
  to its point, commits the stale frames unread and stores the count back, all within the ring's
  own preallocated bytes.
- `resonate-pipewire/src/process.rs`: the callback: playback `Cycle`, capture `Hearing` (reads each
  quantum's chunk by its own offset and size, hands bytes to an `AudioSink`). A reshape's new
  `Feed` arrives through a preallocated `rtrb` queue and the old one leaves through another, so
  `Fed::run` swaps sources without dropping one (it takes nothing while the way back is full).
- `resonate-listen/src/recording.rs`: the recording's `AudioSink`: preallocated `AtomicU32` run of
  f32 bits + atomic count, `Relaxed` stores, one `Release` publish, `Acquire` reads. On macOS the
  HAL input unit's callback (`resonate_apple::Hear`) admits the device's own frames through the
  same `Recorder::admit` into a recording at the device's rate and at most two channels (it counts a slice
  it could not take through `Hear::dropped`, one atomic add); bringing them to
  the clip's shape (`coreaudio_conform`, a resampler) is the capture thread's, never the callback's.

**Every callback stamps what it fills, from the device's own timestamp.**
`AudioSource::fill_stamped(dst, Stamp)` (`resonate-audio`; `fill` is the default for a source that reads none; `frames_ready` is the test graph's, never a callback's) hands the source a `Moment` and the stream
frames between it and the fill's first being heard (`Moment`: nanoseconds on one process-wide monotonic clock, `Moment::start_the_clock` called by
`ring` so the clock's first read is never on the RT thread). **A callback runs some way into its cycle, so
the moment it ran is not when its cycle began**: each backend hands `StreamClock::stamp_by` a
`DeviceTime` (its own clock read now, the moment on that clock its reading names, the frames between
that moment and the fill's first being heard), which `DeviceTime::stamp` lands on `Moment`'s clock
by the distance between the two readings, so no clock is converted into another; a backend with no
reading falls back to `StreamClock::stamp` (now, plus the latency the clock last read). PipeWire's
`Cycle::run` reads `pw_time.now` (the driver's cycle start, `CLOCK_MONOTONIC`) against
`clock_gettime(Monotonic)` and the stream frames `note_latency` just published; Oboe's callback reads
`getTimestamp(CLOCK_MONOTONIC)` (a frame the device presented and when) and `getFramesWritten`,
landing the fill's first frame as far past that moment as it lies past that frame
(`oboe_frames::heard_by_the_device`), and `rendered` stamps each chunk with the frames of the chunks
before it added; RemoteIO's `render` reads the buffer's `mHostTime` against `mach_absolute_time`
and `Rendering::fill` stamps it with the route's latency less the buffer's frames; WASAPI's
`Cycle::turn` reads `IAudioClock::GetPosition` (a device position and the performance counter at
it) against the counter read now and the frames written less those the position has played
(`windows.md`). An Oboe stream
whose API gives no timestamp (OpenSL ES), a RemoteIO stamp without a valid host time or a WASAPI
stream with no audio clock falls back. The ring consumer
(`filled_from`) writes a `RingStamp` (the moment the stamp was `taken`, the ring frame it took first, the moment that frame is heard,
the moment the next fill's first frame is, the frames pulled, whether music flowed from the fill's
start) into a seqlock of atomics (`StampSlot`, one writer, the reader retrying a torn read) under
its discard epoch; `RingProducer::stamp` answers only the current epoch's. A ring held in step
(`Entering::InStep`) hushes whole fills without consuming, drops the frames the engine asks
(`drop_ahead`, counted asked against done, cancelled by a discard) as they arrive, and sounds from
the frame its release moment lands on, rounding a moment's nanoseconds by at most
`A_MOMENT_ROUNDED_BY_FRAMES`; an unstamped fill releases it at once. No lock, no allocation:
counters and the slot are preallocated atomics.

Scope the lint list to the module, not the crate; callback work goes in `process.rs`, not the
closure `client.rs` registers (else the lints miss it). They cannot reach libspa. The callback sets
`chunk.size` to exactly what the source filled, so bytes past a short read never reach the graph.

**A ring laid out for one format never reaches buffers of another.** `param_changed` stores what the
graph settled on against what was asked (`Negotiated::took`) in one `AtomicU64`
(`process::Taking`: the verdict, the graph's frame and the `Asking` it answers, so none can tear
from the others): `Taken::AsAsked(word)` under the cycle's own `Asking` hands the ring over as
ever, and under another is the graph's frame of silence, as below; `Taken::Otherwise { frame }` (the engine's rebuild is owed, up to a poll tick away) writes
zeros for the quantum at the graph's own frame and stride, never reading the ring. Silence, not a
map: every `SampleFormat` is signed or float, so zero is silence in all of them; a remix here would
need the matrix and a scratch buffer on the RT thread, for audio the rebuild discards anyway
(`a_ring_laid_out_for_another_layout_is_never_written_into_the_graphs_buffer`).

`panic = "abort"` is no substitute: pipewire-rs trampolines are `extern "C"`, so a panic aborts in
every profile; only this discipline turns a crash into a glitch. No `catch_unwind`: a malformed
file returns `Err`, never panics.

## The hold

`RingProducer::hold_in_step` only stores atomics (`release`, then `holding`); the callback reads them as it
already does for a handover's entry, so a party's correction adds no lock or allocation (`party.md`).

## DSP stages

`Processor::process` returns `ProcessCount`, never `Result` (the error path is where allocation
lives). Whatever can fail has failed in `prepare`, which allocates every buffer the stage needs.

`Frames` is always at the decoded source rate; only `resonate-dsp` may reinterpret it at the sink
rate. `ProcessCount::frames_out` is the one crossing point and the only workspace value at the sink
rate; the engine never lets it escape into transport state.

**Two test files of `resonate-dsp`'s suite hold every stage to what this says and what it claims.**
`tests/allocation.rs` runs under `allocation-counter`, a dev-dependency that installs its own
`#[global_allocator]` for the whole `suite` binary (the workspace forbids the `unsafe` a counting
allocator of ours would need) and counts only on the thread inside `measure`, so the other files pay
nothing but the thread-local read. Each stage of `every_stage` (every rate from 8 to 192 kHz, mono,
stereo and 5.1, each resampler quality, each restoration and tuning) is prepared, warmed up, then
`process`, `reset`, `set_gain`, `set_gain_after`, `set_equalisation`, `ease_equalisation`,
`set_balance`, `forget_the_source_heard` and `flush` run over odd block sizes inside `measure` and must allocate
nothing (`allocates_nothing_in`). `tests/contract.rs` holds the latency claim (`holds_for`): after
every block `frames_in - frames_out` is `frames_held`, and the chain's formula (the rounded
`latency_frames`, plus `frames_past_its_latency`, less `frames_short_of_its_latency`) equals what the
stage holds plus the frames its output lags its input by, the lag being found by cross-correlating
each channel with the input, over a long run, one cut short by a reset, and tracks shorter than a hop.
A time-stretch's output is not its input delayed, so `Stage::follows` keeps it out of the
cross-correlation and `the_time_stretch_holds_what_it_claims` holds the count and that a click is
heard where its place over the speed puts it, within a hop. The sing-along's output is not its
input delayed either (the centre is gone), so it too is out of the cross-correlation, and
`the_sing_along_holds_what_it_claims` holds its count; it holds as `Restore` does, its output
aligned with its input, and `what_it_hands_on_lines_up_with_what_it_took` holds the alignment.
A convolver's latency is all lag (its output is its input delayed, nothing held); `Restore`'s is all
held (its output is aligned with its input, handed on a hop late), which is why the lab's claimed and
measured latency rows differ for it. Both files share `tests/stages/mod.rs`.
