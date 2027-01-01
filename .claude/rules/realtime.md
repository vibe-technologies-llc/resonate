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
`StreamRequest::realtime`, which the engine sets; capture always). Its only job is ring to graph buffer.

- **Decode, resample and dither stay on the engine thread.** A top-quality sinc resampler cannot fit a
  256-frame callback budget. The one exception: a track that cannot seek decodes on a worker (`audio.md`).
- The engine thread has no slack either, so `[profile.dev]` optimises every crate on this path
  (`build.md`). Costs measured on an unoptimised build mean nothing.

## The contract

In the RT modules and everything they call:

- No allocation, and no `Drop` that allocates or frees.
- No lock, **`parking_lot`'s included** (it spins, then futex-waits). RT-visible state is atomics (a level
  is an `f32` stored via `f32::to_bits`).
- No `unwrap`, `expect`, `panic!`, `unreachable!`, `assert!`; `debug_assert!` only.
- No `[i]` or `[a..b]`: use `get`, `get_mut`, `chunks_exact`, `as_chunks_mut`.
- No division or `%` by a non-`NonZero`.
- Fallible operations return `RtFault` (`resonate-core::rt`): `Copy`, no heap pointer, no `Drop`. It is
  escalated off-thread through an SPSC queue whose atomic overflow counter surfaces as `RtFault::Dropped`.
  Only `Underrun` and `Dropped` exist (what the ring raises), so `collect_faults` matches exhaustively.

Fourteen RT modules are each headed `#![deny(clippy::unwrap_used, clippy::expect_used, clippy::panic,
clippy::unreachable, clippy::indexing_slicing)]`. Allocation, locks, `assert!` and unguarded division
rest on this discipline alone. Scope the lint list to the module, not the crate. Callback work goes in the
module (`process.rs` for PipeWire), never the closure `client.rs` registers, or the lints miss it. The
lints cannot reach libspa.

## The RT modules

- `resonate-mobile/src/output/oboe_render.rs` and `oboe_frames.rs`: preallocated ring bytes to Oboe frames
  in whichever shape the stream opened (`f32`, `i16` or `i32`, mono or stereo; `rendered` over a `Frame`,
  compiled on the host too). A short fill zeroes the rest and publishes completion or failure via atomics.
- `resonate-audio/src/handover.rs`: the reshape for backends that cannot move the engine's ring into an
  open stream (Oboe's `Rendering`, the AudioUnit `Rendering`, WASAPI's `Playing`, all through
  `Fed::source`; `resonate-mobile` re-exports it as `output::handover`). `Fed` is the callback's source and
  two preallocated one-way `rtrb` queues, one handed in and one spent. `Fed::source` pops a handed source
  first thing in each callback and pushes the old one back, so **the callback never drops a source** (it
  takes nothing while the way back is full). `Handing`, on the stream's side, frees the spent ones.
- `resonate-audio/src/aligned.rs`: `left_aligned` shifts each 24-bit word to the top of its 32-bit
  container in place, for devices that carry it there (WASAPI's 24-in-32, the HAL's 32-bit client format).
- `resonate-wasapi/src/fill.rs`, `clock.rs` and `render.rs` (`windows.md`): `fill_buffer` takes the quantum
  the device has room for into a scratch buffer allocated when the stream opened, zeroes a short fill,
  aligns a 24-bit word and reports how many frames were music; `Cycle::turn` writes the scratch to the
  `Buffer` (`AudioRenderClient::write_to_device`: `GetBuffer`, a copy, `ReleaseBuffer`), so the
  cycle allocates nothing. `fill.rs`, `clock.rs`
  (the audio clock's arithmetic) and `Cycle` (generic over `Buffer`) are portable and tested on every host;
  `Playing` and its client are `cfg(windows)`. The cycle runs on a thread the crate owns, woken by the
  endpoint's event, and publishes the frames between write head and device position through
  `StreamClock::note` after writing, so latency counts the cycle's frames. A panic would end that thread
  only in a debug build; `panic = "abort"` ends the process in release.
- `resonate-apple/src/render.rs`, `buffers.rs` and `clock.rs`, and `resonate-coreaudio/src/fill.rs`: the
  AudioUnit callbacks (RemoteIO on iOS, the HAL unit on macOS). They allocate nothing and touch no lock.
  - `render` catches a panic through `guarded` and aborts. It reads `mach_absolute_time`
    (`clock::host_ticks`), hands the system's interleaved buffer to a `Render` (`Rendering::fill`) with the
    host time in nanoseconds (`HostClock::nanos`, an integer multiply and a `NonZero` divide by the
    timebase read as the unit opened). A buffer list declaring no buffer is answered without touching its
    stale first one.
  - `Rendering::fill` fills from the source, zeroes a short fill, left-aligns a 24-bit word where the
    stream carries one and publishes emptiness through an atomic.
  - `hear` is the input unit's callback: it pulls the device's frames into a scratch buffer allocated as the
    unit opened (`heard`, never past it) and hands them to a `Hear`.
  - Buffer handling, clock arithmetic and fill are built on the host too, so their tests run there.
- `resonate-engine/src/ring.rs`: what the graph pulls from. Fader and trim scale in place.
  - Fade state is atomic: one `Fading` of open, silencing or quiet. The callback moves to quiet only by a
    compare-and-swap from silencing, so a play landing mid-pull is never left marked quiet.
  - Each rendered level's start comes from a preallocated SPSC queue. A gapless turn between rows steps to
    a heard level held in a fixed array of `TURNS_HELD` atomics, one slot a turn by its `Turned` count, so
    up to `TURNS_WAITING_AT_MOST` turns wait at once, each at its own level. Every slot and the current
    level move by `hear_across` while turns wait; a later `hear_at` outranks every step through an atomic
    turn count.
  - A splice (an equaliser change or a listening test's switch of arms, `audio.md`) arrives as two atomics
    behind a `Release`d count. The consumer pops to its point, commits the stale frames unread and stores
    the count back, all within the ring's preallocated bytes.
- `resonate-pipewire/src/process.rs`: playback `Cycle` and capture `Hearing` (reads each quantum's chunk by
  its own offset and size, hands bytes to an `AudioSink`). A reshape's new `Feed` arrives through a
  preallocated `rtrb` queue and the old one leaves through another, so `Fed::run` swaps without dropping (it
  takes nothing while the way back is full). The callback sets `chunk.size` to exactly what the source
  filled, so bytes past a short read never reach the graph.
- `resonate-listen/src/recording.rs`: the recording's `AudioSink`: a preallocated `AtomicU32` run of f32
  bits and an atomic count, `Relaxed` stores, one `Release` publish, `Acquire` reads. On macOS the HAL
  input callback (`resonate_apple::Hear`) admits the device's frames through `Recorder::admit` at the
  device's rate and at most two channels, counting a slice it could not take through `Hear::dropped` (one
  atomic add). **Resampling to the clip's shape (`coreaudio_conform`) is the capture thread's, never the
  callback's.**

## Stamping every fill

**Every callback stamps what it fills from the device's own timestamp.**

- `AudioSource::fill_stamped(dst, Stamp)` (`resonate-audio`; `fill` is the default for a source that reads
  none; `frames_ready` is the test graph's, never a callback's) gives the source a `Moment` and the stream
  frames between it and the fill's first being heard. `Moment` is nanoseconds on one process-wide monotonic
  clock; `Moment::start_the_clock` is called by `ring` so the first read is never on the RT thread.
- **A callback runs some way into its cycle, so the moment it ran is not when its cycle began.** Each
  backend hands `StreamClock::stamp_by` a `DeviceTime` (its own clock read now, the moment its reading
  names, the frames from that moment to the fill's first being heard). `DeviceTime::stamp` lands it on
  `Moment`'s clock by the distance between the two readings, so no clock is converted into another.
  A backend with no reading falls back to `StreamClock::stamp` (now plus the last latency read).
- What each reads: PipeWire's `Cycle::run` reads `pw_time.now` (the driver's cycle start, `CLOCK_MONOTONIC`) against
  `clock_gettime(Monotonic)` and the frames `note_latency` just published. Oboe reads
  `getTimestamp(CLOCK_MONOTONIC)` and `getFramesWritten` (`oboe_frames::heard_by_the_device`; `rendered`
  adds the earlier chunks' frames). RemoteIO reads the buffer's `mHostTime` and stamps with the route's
  latency less the buffer's frames. WASAPI reads `IAudioClock::GetPosition` against the counter now
  (`windows.md`). An Oboe stream whose API gives no timestamp (OpenSL ES), a RemoteIO stamp with no valid
  host time and a WASAPI stream with no audio clock fall back.
- The ring consumer (`filled_from`) writes a `RingStamp` (when taken, the ring frame taken first, when it is
  heard, when the next fill's first is heard, frames pulled, whether music flowed from the start) into a
  seqlock of atomics (`StampSlot`: one writer, the reader retries a torn read) under its discard epoch.
  `RingProducer::stamp` answers only the current epoch's.
- A ring held in step (`Entering::InStep`) hushes whole fills without consuming, drops the frames the engine
  asks (`drop_ahead`, asked against done, cancelled by a discard) as they arrive, and sounds from the frame
  its release moment lands on, rounding by at most `A_MOMENT_ROUNDED_BY_FRAMES`. An unstamped fill releases
  it at once. No lock or allocation: counters and the slot are preallocated atomics.

## A ring never reaches buffers of another format

`param_changed` stores what the graph settled on against what was asked (`Negotiated::took`) in one
`AtomicU64` (`process::Taking`: the verdict, the graph's frame and the `Asking` it answers, so none tears
from the others).

- `Taken::AsAsked` under the cycle's own `Asking` hands the ring over as ever; under another it is silence.
- `Taken::Otherwise { frame }` (a rebuild is owed, up to a poll tick away) writes zeros for the quantum at
  the graph's own frame and stride and never reads the ring.
- Silence, not a remix: every `SampleFormat` is signed or float, so zero is silence in all. A remix would
  need a matrix and scratch buffer on the RT thread for audio the rebuild discards anyway.

## Panics

`panic = "abort"` is no substitute: pipewire-rs trampolines are `extern "C"`, so a panic aborts in every
profile. Only this discipline turns a crash into a glitch. No `catch_unwind`: a malformed file returns
`Err` and never panics.

## The hold

`RingProducer::hold_in_step` only stores atomics (`release`, then `holding`); the callback reads them as it
does for a handover's entry, so a party's correction adds no lock or allocation (`party.md`).

## DSP stages

- `Processor::process` returns `ProcessCount`, never `Result`: the error path is where allocation lives.
  Whatever can fail has failed in `prepare`, which allocates every buffer the stage needs.
- `Frames` is always at the decoded source rate; only `resonate-dsp` may reinterpret it at the sink rate.
  `ProcessCount::frames_out` is the one crossing point and the only workspace value at the sink rate. The
  engine never lets it escape into transport state.
- **`resonate-dsp`'s `tests/allocation.rs` and `tests/contract.rs` hold every stage to this**, sharing
  `tests/stages/mod.rs`.
  - `allocation.rs` runs under `allocation-counter` (a dev-dependency installing its own
    `#[global_allocator]`, since the workspace forbids the `unsafe` a counting allocator of our own would
    need). It counts only on the thread inside `measure`. Every stage of `every_stage` is prepared, warmed,
    then driven through every setter, `process`, `reset` and `flush` over odd block sizes, and must allocate
    nothing.
  - `contract.rs` holds the latency claim: after every block `frames_in - frames_out` is `frames_held`, and
    the formula (rounded `latency_frames`, plus `frames_past_its_latency`, less
    `frames_short_of_its_latency`) equals what is held plus the frames the output lags the input by, found by
    cross-correlation.
  - The time-stretch and sing-along outputs are not their inputs delayed, so they sit outside the
    cross-correlation and have tests of their own.
  - A convolver's latency is all lag (nothing held). `Restore`'s and sing-along's is all held (output aligned
    with input, handed on a hop late), which is why the lab's claimed and measured latency rows differ.
