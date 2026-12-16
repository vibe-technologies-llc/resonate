#![deny(
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::panic,
    clippy::unreachable,
    clippy::unwrap_used
)]

use std::{
    mem,
    num::{NonZeroU16, NonZeroU32, NonZeroUsize},
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
};

use libspa::utils::Fraction;
use pipewire::stream::Stream;
use resonate_audio::DeviceTime;
use resonate_core::{Frames, Ratio, SampleRate, StreamSpec};
use rustix::time::{ClockId, clock_gettime};

use crate::{
    AudioSink, AudioSource, GraphTime, Stamp, StreamClock,
    format::{WireWord, packs_narrower},
};

const PADDED_WORD: usize = 4;
const PACKED_WORD: usize = 3;
const FEEDS_HANDED_AT_ONCE: usize = 1;
const FEEDS_SPENT_AT_ONCE: usize = 2;
const NANOS_A_SECOND: u64 = 1_000_000_000;
const QUANTUM_LIMIT_FRAMES: usize = 8_192;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Taken {
    AsAsked(WireWord),
    Otherwise { frame: NonZeroU16 },
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Asking(u32);

impl Asking {
    const fn next(self) -> Self {
        Self(self.0.wrapping_add(1))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Asked {
    pub(crate) spec: StreamSpec,
    pub(crate) asking: Asking,
}

impl Asked {
    pub(crate) fn first(spec: StreamSpec) -> Self {
        Self {
            spec,
            asking: Asking::default(),
        }
    }

    pub(crate) fn asking_for(self, spec: StreamSpec) -> Self {
        if spec == self.spec {
            return self;
        }
        Self {
            spec,
            asking: self.asking.next(),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Took {
    pub(crate) asking: Asking,
    pub(crate) frame: NonZeroU16,
    pub(crate) taken: Taken,
}

impl Took {
    fn heard_by(self, asking: Asking) -> Taken {
        match self.taken {
            Taken::AsAsked(_) if self.asking != asking => Taken::Otherwise { frame: self.frame },
            taken => taken,
        }
    }
}

#[derive(Debug)]
pub(crate) struct Taking(AtomicU64);

const PADDED_AS_ASKED: u64 = 0;
const PACKED_AS_ASKED: u64 = 1;
const TAKEN_OTHERWISE: u64 = 2;
const VERDICT_BITS: u64 = 0xFFFF;
const FRAME_HELD_ABOVE: u32 = 16;
const ASKING_HELD_ABOVE: u32 = 32;

impl Taking {
    pub(crate) fn new(took: Took) -> Self {
        Self(AtomicU64::new(Self::held(took)))
    }

    pub(crate) fn store(&self, took: Took) {
        self.0.store(Self::held(took), Ordering::Release);
    }

    fn held(took: Took) -> u64 {
        let verdict = match took.taken {
            Taken::AsAsked(WireWord::Padded) => PADDED_AS_ASKED,
            Taken::AsAsked(WireWord::Packed) => PACKED_AS_ASKED,
            Taken::Otherwise { .. } => TAKEN_OTHERWISE,
        };
        verdict
            | u64::from(took.frame.get()) << FRAME_HELD_ABOVE
            | u64::from(took.asking.0) << ASKING_HELD_ABOVE
    }

    fn load(&self) -> Took {
        let held = self.0.load(Ordering::Acquire);
        let frame = u16::try_from((held >> FRAME_HELD_ABOVE) & u64::from(u16::MAX))
            .ok()
            .and_then(NonZeroU16::new)
            .unwrap_or(NonZeroU16::MIN);
        let asking = Asking(u32::try_from(held >> ASKING_HELD_ABOVE).unwrap_or(0));

        let taken = match held & VERDICT_BITS {
            PACKED_AS_ASKED => Taken::AsAsked(WireWord::Packed),
            TAKEN_OTHERWISE => Taken::Otherwise { frame },
            _ => Taken::AsAsked(WireWord::Padded),
        };
        Took {
            asking,
            frame,
            taken,
        }
    }
}

pub(crate) struct Hearing;

impl Hearing {
    pub(crate) fn run(stream: &Stream, sink: &mut dyn AudioSink) {
        let Some(mut buffer) = stream.dequeue_buffer() else {
            return;
        };
        let datas = buffer.datas_mut();
        let Some(data) = datas.first_mut() else {
            return;
        };
        let chunk = data.chunk();
        let offset = chunk.offset() as usize;
        let size = chunk.size() as usize;
        let Some(slice) = data.data() else {
            return;
        };

        let end = offset.saturating_add(size).min(slice.len());

        if let Some(heard) = slice.get(offset.min(end)..end) {
            sink.take(heard);
        }
    }
}

pub(crate) struct Feed {
    cycle: Cycle,
    source: Box<dyn AudioSource>,
}

impl Feed {
    pub(crate) fn new(cycle: Cycle, source: Box<dyn AudioSource>) -> Self {
        Self { cycle, source }
    }

    pub(crate) fn into_source(self) -> Box<dyn AudioSource> {
        self.source
    }
}

pub(crate) struct Fed {
    feed: Feed,
    handed: rtrb::Consumer<Feed>,
    spent: rtrb::Producer<Feed>,
}

impl Fed {
    pub(crate) fn run(&mut self, stream: &Stream) {
        self.take_what_was_handed();

        let Feed { cycle, source } = &mut self.feed;

        cycle.run(stream, source.as_mut());
    }

    fn take_what_was_handed(&mut self) {
        if self.spent.is_full() {
            return;
        }

        let Ok(handed) = self.handed.pop() else {
            return;
        };
        let spent = mem::replace(&mut self.feed, handed);
        let kept_off_this_thread = self.spent.push(spent);

        debug_assert!(kept_off_this_thread.is_ok());
    }
}

pub(crate) struct Handing {
    handing: rtrb::Producer<Feed>,
    spent: rtrb::Consumer<Feed>,
}

impl Handing {
    pub(crate) fn has_room(&self) -> bool {
        !self.handing.is_full()
    }

    pub(crate) fn hand(&mut self, feed: Feed) -> Result<(), Feed> {
        self.handing
            .push(feed)
            .map_err(|rtrb::PushError::Full(feed)| feed)
    }

    pub(crate) fn let_go_of_the_spent(&mut self) {
        while let Ok(spent) = self.spent.pop() {
            drop(spent);
        }
    }
}

pub(crate) fn fed_from(feed: Feed) -> (Fed, Handing) {
    let (handing, handed) = rtrb::RingBuffer::new(FEEDS_HANDED_AT_ONCE);
    let (spending, spent) = rtrb::RingBuffer::new(FEEDS_SPENT_AT_ONCE);
    (
        Fed {
            feed,
            handed,
            spent: spending,
        },
        Handing { handing, spent },
    )
}

pub(crate) struct Cycle {
    rate: SampleRate,
    asking: Asking,
    padded_frame: NonZeroUsize,
    packed_frame: NonZeroUsize,
    taking: Arc<Taking>,
    clock: Arc<StreamClock>,
    last_filled: AtomicU64,
    widened: Vec<u8>,
}

impl Cycle {
    pub(crate) fn new(asked: Asked, taking: Arc<Taking>, clock: Arc<StreamClock>) -> Self {
        let spec = asked.spec;
        let bytes_per_frame = spec.bytes_per_frame().get() as usize;
        let packed_stride = packed_stride(spec);

        let widened = if packs_narrower(spec.format) {
            vec![0; QUANTUM_LIMIT_FRAMES.saturating_mul(bytes_per_frame)]
        } else {
            Vec::new()
        };

        Self {
            rate: spec.rate,
            asking: asked.asking,
            padded_frame: NonZeroUsize::new(bytes_per_frame).unwrap_or(NonZeroUsize::MIN),
            packed_frame: NonZeroUsize::new(packed_stride).unwrap_or(NonZeroUsize::MIN),
            taking,
            clock,
            last_filled: AtomicU64::new(0),
            widened,
        }
    }

    pub(crate) fn run(&mut self, stream: &Stream, source: &mut dyn AudioSource) {
        let device = self.note_latency(stream);
        let stamp = self.clock.stamp_by(device);

        let Some(mut buffer) = stream.dequeue_buffer() else {
            return;
        };
        let asked = buffer.requested();
        let datas = buffer.datas_mut();
        let Some(data) = datas.first_mut() else {
            return;
        };
        let taken = self.taken();
        let frame = self.frame_of(taken);

        let filled = match data.data() {
            Some(slice) => self.write(taken, asked, slice, source, stamp),
            None => 0,
        };

        self.note_filled(filled, frame);

        let chunk = data.chunk_mut();

        *chunk.offset_mut() = 0;
        *chunk.stride_mut() = frame.get() as i32;
        *chunk.size_mut() = filled as u32;
    }

    fn taken(&self) -> Taken {
        self.taking.load().heard_by(self.asking)
    }

    fn write(
        &mut self,
        taken: Taken,
        asked: u64,
        slice: &mut [u8],
        source: &mut dyn AudioSource,
        stamp: Stamp,
    ) -> usize {
        if taken == Taken::AsAsked(WireWord::Packed) {
            return self.write_packed(asked, slice, source, stamp);
        }

        let frame = self.ring_frame_of(taken);
        let Some(quantum) = slice.get_mut(..asked_for(asked, frame, slice.len())) else {
            return 0;
        };
        match taken {
            Taken::AsAsked(_) => source.fill_stamped(quantum, stamp),

            Taken::Otherwise { .. } => {
                quantum.fill(0);
                quantum.len()
            }
        }
    }

    fn write_packed(
        &mut self,
        asked: u64,
        slice: &mut [u8],
        source: &mut dyn AudioSource,
        stamp: Stamp,
    ) -> usize {
        let padded = self.padded_frame;
        let wanted = asked_for(asked, self.packed_frame, slice.len()) / self.packed_frame;
        let fit_in_place = slice.len() / padded;
        let widened_at_most = self.widened.len() / padded;

        if wanted > fit_in_place && widened_at_most > 0 {
            return fill_packed_by_chunks(&mut self.widened, padded, wanted, slice, source, stamp);
        }

        let frames = wanted.min(fit_in_place);
        let Some(quantum) = slice.get_mut(..frames.saturating_mul(padded.get())) else {
            return 0;
        };
        let written = source.fill_stamped(quantum, stamp);
        pack(quantum, written)
    }

    fn ring_frame_of(&self, taken: Taken) -> NonZeroUsize {
        match taken {
            Taken::AsAsked(_) => self.padded_frame,
            Taken::Otherwise { frame } => NonZeroUsize::from(frame),
        }
    }

    fn frame_of(&self, taken: Taken) -> NonZeroUsize {
        match taken {
            Taken::AsAsked(WireWord::Padded) => self.padded_frame,
            Taken::AsAsked(WireWord::Packed) => self.packed_frame,
            Taken::Otherwise { frame } => NonZeroUsize::from(frame),
        }
    }

    fn note_filled(&self, filled: usize, frame: NonZeroUsize) {
        self.last_filled
            .store((filled / frame) as u64, Ordering::Relaxed);
    }

    fn queued_frames(&self, buffers: u32) -> u64 {
        u64::from(buffers).saturating_mul(self.last_filled.load(Ordering::Relaxed))
    }

    fn note_latency(&self, stream: &Stream) -> Option<DeviceTime> {
        let time = stream.time().ok()?;
        let tick = ticking(time.rate())?;

        let ahead = GraphTime {
            delay: time.delay(),
            buffered: time.buffered(),
            queued: self.queued_frames(time.queued_buffers()),
            tick,
        };

        self.clock.note(ahead, self.rate);
        cycle_began(time.now(), monotonic_now(), ahead.downstream(self.rate))
    }
}

fn monotonic_now() -> u64 {
    let now = clock_gettime(ClockId::Monotonic);
    u64::try_from(now.tv_sec)
        .unwrap_or(0)
        .saturating_mul(NANOS_A_SECOND)
        .saturating_add(u64::try_from(now.tv_nsec).unwrap_or(0))
}

fn cycle_began(cycle: i64, now: u64, ahead: Frames) -> Option<DeviceTime> {
    let read_at = u64::try_from(cycle).ok().filter(|cycle| *cycle > 0)?;
    Some(DeviceTime {
        clock_now: now,
        read_at,
        ahead,
    })
}

fn asked_for(frames: u64, frame: NonZeroUsize, room: usize) -> usize {
    let quantum = (frames as usize).saturating_mul(frame.get());
    let whole_room = room - room % frame;

    if quantum == 0 {
        return whole_room;
    }
    quantum.min(whole_room)
}

fn packed_stride(spec: StreamSpec) -> usize {
    let samples = usize::from(spec.channel_count().get());
    samples.saturating_mul(PACKED_WORD)
}

fn pack(slice: &mut [u8], written: usize) -> usize {
    let words = written / PADDED_WORD;
    let mut filled = 0_usize;

    for word in 0..words {
        let held = word.saturating_mul(PADDED_WORD);
        let onto = word.saturating_mul(PACKED_WORD);
        let Some(low) = slice.get(held..held.saturating_add(PACKED_WORD)) else {
            break;
        };
        let Ok(carried) = <[u8; PACKED_WORD]>::try_from(low) else {
            break;
        };
        let Some(place) = slice.get_mut(onto..onto.saturating_add(PACKED_WORD)) else {
            break;
        };

        place.copy_from_slice(&carried);
        filled = filled.saturating_add(PACKED_WORD);
    }

    filled
}

fn fill_packed_by_chunks(
    widened: &mut [u8],
    padded: NonZeroUsize,
    wanted: usize,
    slice: &mut [u8],
    source: &mut dyn AudioSource,
    stamp: Stamp,
) -> usize {
    let chunk_frames = widened.len() / padded;
    let mut placed = 0_usize;
    let mut filled = 0_usize;

    while placed < wanted {
        let frames = wanted.saturating_sub(placed).min(chunk_frames);
        let Some(quantum) = widened.get_mut(..frames.saturating_mul(padded.get())) else {
            break;
        };
        let written = source.fill_stamped(quantum, stamped_after(stamp, placed));
        let Some(onto) = slice.get_mut(filled..) else {
            break;
        };

        filled = filled.saturating_add(packed_into(quantum, written, onto));

        if written < quantum.len() {
            break;
        }

        placed = placed.saturating_add(frames);
    }

    filled
}

fn stamped_after(stamp: Stamp, frames: usize) -> Stamp {
    Stamp {
        ahead: Frames(stamp.ahead.get().saturating_add(frames as u64)),
        ..stamp
    }
}

fn packed_into(widened: &[u8], written: usize, slice: &mut [u8]) -> usize {
    let held = widened.get(..written).unwrap_or_default();
    let mut filled = 0_usize;

    for ([low @ .., _], place) in held
        .as_chunks::<PADDED_WORD>()
        .0
        .iter()
        .zip(slice.as_chunks_mut::<PACKED_WORD>().0)
    {
        *place = *low;
        filled = filled.saturating_add(PACKED_WORD);
    }
    filled
}

fn ticking(rate: Fraction) -> Option<Ratio> {
    Some(Ratio {
        numer: NonZeroU32::new(rate.num)?,
        denom: NonZeroU32::new(rate.denom)?,
    })
}

#[cfg(test)]
#[allow(clippy::expect_used, clippy::indexing_slicing)]
mod tests {
    use std::{thread, time::Duration};

    use resonate_core::{ChannelLayout, SampleFormat};

    use super::*;
    use crate::{Moment, format::Negotiated};

    const DOP_MARKERS: [u8; 2] = [0x05, 0xFA];

    fn words(count: usize) -> Vec<u8> {
        (0..count)
            .flat_map(|word| {
                let value = word as u32;
                [
                    value as u8,
                    (value >> 8) as u8,
                    (value >> 16) as u8,
                    if value & 0x0080_0000 == 0 { 0x00 } else { 0xFF },
                ]
            })
            .collect()
    }

    fn stereo(format: SampleFormat) -> StreamSpec {
        StreamSpec::new(SampleRate::HZ_44100, ChannelLayout::Stereo, format)
    }

    fn presumed(spec: StreamSpec) -> Arc<Taking> {
        let as_asked = Negotiated {
            spec,
            word: WireWord::Padded,
        };
        Arc::new(Taking::new(as_asked.took(Asked::first(spec))))
    }

    fn cycling(format: SampleFormat) -> Cycle {
        let spec = stereo(format);
        Cycle::new(
            Asked::first(spec),
            presumed(spec),
            Arc::new(StreamClock::default()),
        )
    }

    struct Counting {
        handed: Vec<u8>,
        asked: usize,
        stamped: Option<Stamp>,
    }

    impl Counting {
        fn of(handed: Vec<u8>) -> Self {
            Self {
                handed,
                asked: 0,
                stamped: None,
            }
        }
    }

    impl AudioSource for Counting {
        fn fill(&mut self, dst: &mut [u8]) -> usize {
            self.asked += dst.len();

            let written = dst.len().min(self.handed.len());

            dst[..written].copy_from_slice(&self.handed[..written]);
            self.handed.drain(..written);
            written
        }

        fn fill_stamped(&mut self, dst: &mut [u8], stamp: Stamp) -> usize {
            self.stamped = Some(stamp);
            self.fill(dst)
        }
    }

    fn now() -> Stamp {
        Stamp {
            at: Moment::now(),
            ahead: Frames::ZERO,
        }
    }

    fn whole(bytes: usize) -> NonZeroUsize {
        NonZeroUsize::new(bytes).expect("a frame holds a byte")
    }

    #[test]
    fn each_queued_buffer_is_reckoned_to_hold_what_the_last_cycle_filled() {
        let cycle = cycling(SampleFormat::S24);

        assert_eq!(
            cycle.queued_frames(2),
            0,
            "nothing filled was reckoned queued"
        );

        cycle.note_filled(1_024 * 8, cycle.frame_of(Taken::AsAsked(WireWord::Padded)));

        assert_eq!(cycle.queued_frames(2), 2_048);

        cycle.note_filled(1_024 * 6, cycle.frame_of(Taken::AsAsked(WireWord::Packed)));

        assert_eq!(
            cycle.queued_frames(1),
            1_024,
            "a packed buffer was counted in padded frames"
        );
    }

    #[test]
    fn a_cycle_takes_the_frames_the_graph_asked_for_rather_than_the_pool_it_was_handed() {
        let frame = whole(4);
        let room = 8_192;

        assert_eq!(
            asked_for(256, frame, room),
            1_024,
            "the cycle read past the quantum the graph asked for"
        );
        assert_eq!(
            asked_for(0, frame, room),
            room,
            "a graph that named no quantum left the buffer unfilled"
        );
        assert_eq!(
            asked_for(4_096, frame, room),
            room,
            "a quantum larger than the buffer was written past its end"
        );
        assert_eq!(
            asked_for(0, whole(20), 8_190),
            8_180,
            "a pool that is not whole frames was handed out to its last byte"
        );
    }

    #[test]
    fn what_was_taken_reads_back_as_it_was_stored() {
        let stereo = stereo(SampleFormat::S16);
        let first = Asked::first(stereo);
        let wide = NonZeroU16::new(64 * 4).expect("a wide frame");
        let far_asking = Asked {
            spec: stereo,
            asking: Asking(u32::MAX),
        };
        let taking = presumed(stereo);

        assert_eq!(
            taking.load(),
            Took {
                asking: first.asking,
                frame: NonZeroU16::new(4).expect("a stereo frame"),
                taken: Taken::AsAsked(WireWord::Padded),
            }
        );

        for took in [
            Took {
                asking: first.asking.next(),
                frame: NonZeroU16::new(6).expect("a packed stereo frame"),
                taken: Taken::AsAsked(WireWord::Packed),
            },
            Took {
                asking: far_asking.asking,
                frame: NonZeroU16::MIN,
                taken: Taken::Otherwise {
                    frame: NonZeroU16::MIN,
                },
            },
            Took {
                asking: first.asking,
                frame: wide,
                taken: Taken::Otherwise { frame: wide },
            },
            Took {
                asking: far_asking.asking,
                frame: NonZeroU16::MAX,
                taken: Taken::AsAsked(WireWord::Padded),
            },
        ] {
            taking.store(took);

            assert_eq!(taking.load(), took);
        }
    }

    #[test]
    fn a_feed_still_in_place_after_a_reshape_never_writes_its_ring_into_the_format_asked_since() {
        let was = Asked::first(stereo(SampleFormat::S16));
        let asked = was.asking_for(StreamSpec::new(
            SampleRate::HZ_48000,
            ChannelLayout::Surround50,
            SampleFormat::S24,
        ));
        let settled = Negotiated {
            spec: asked.spec,
            word: WireWord::Padded,
        };
        let taking = presumed(was.spec);

        let mut still_in_place =
            Cycle::new(was, Arc::clone(&taking), Arc::new(StreamClock::default()));
        let handed = Cycle::new(asked, Arc::clone(&taking), Arc::new(StreamClock::default()));
        let mut source = Counting::of(vec![0x5A; 4_096]);
        let mut buffer = vec![0xFF; 4_096];

        taking.store(settled.took(asked));

        let taken = still_in_place.taken();
        let filled = still_in_place.write(taken, 64, &mut buffer, &mut source, now());

        assert_ne!(asked.asking, was.asking);
        assert_eq!(handed.taken(), Taken::AsAsked(WireWord::Padded));
        assert_eq!(
            taken,
            Taken::Otherwise {
                frame: NonZeroU16::new(5 * 4).expect("a five-channel frame")
            },
            "a cycle laid out for the format asked before was told the graph took it"
        );
        assert_eq!(source.asked, 0, "the old ring was read into the new format");
        assert_eq!(filled, 64 * 20, "the quantum was not the graph's frames");
        assert!(buffer[..filled].iter().all(|byte| *byte == 0));
        assert_eq!(still_in_place.frame_of(taken).get(), 20);
    }

    #[test]
    fn a_reshape_to_the_format_already_asked_keeps_its_asking() {
        let was = Asked::first(stereo(SampleFormat::S24));

        assert_eq!(was.asking_for(was.spec), was);
        assert_ne!(was.asking_for(stereo(SampleFormat::F32)).asking, was.asking);
    }

    #[test]
    fn a_packed_quantum_asks_the_ring_for_every_padded_frame_the_graph_wants() {
        let mut cycle = cycling(SampleFormat::S24);
        let frames = 256;
        let mut source = Counting::of(vec![0x5A; 4 * 2 * 1_024]);
        let mut buffer = vec![0; 4 * 2 * 1_024];

        let filled = cycle.write(
            Taken::AsAsked(WireWord::Packed),
            frames as u64,
            &mut buffer,
            &mut source,
            now(),
        );

        assert_eq!(
            source.asked,
            frames * 2 * PADDED_WORD,
            "the ring was asked for fewer frames than the graph wanted"
        );
        assert_eq!(
            filled,
            frames * 2 * PACKED_WORD,
            "the graph was handed fewer packed frames than it asked for"
        );
    }

    #[test]
    fn a_packed_quantum_longer_than_the_scratch_is_filled_whole_in_chunks() {
        let mut cycle = cycling(SampleFormat::S24);
        let frames = QUANTUM_LIMIT_FRAMES + QUANTUM_LIMIT_FRAMES / 2;
        let mut source = Counting::of(words(frames * 2));
        let mut buffer = vec![0xFF; frames * 2 * PACKED_WORD];

        let filled = cycle.write(
            Taken::AsAsked(WireWord::Packed),
            frames as u64,
            &mut buffer,
            &mut source,
            now(),
        );

        assert_eq!(
            filled,
            frames * 2 * PACKED_WORD,
            "a quantum over the scratch was filled short"
        );
        assert_eq!(source.asked, frames * 2 * PADDED_WORD);
        assert_eq!(
            source.stamped.map(|stamp| stamp.ahead),
            Some(Frames(QUANTUM_LIMIT_FRAMES as u64)),
            "the second chunk was not stamped past the first"
        );

        let last_word = frames * 2 - 1;

        assert_eq!(
            &buffer[filled - PACKED_WORD..filled],
            &[
                last_word as u8,
                (last_word >> 8) as u8,
                (last_word >> 16) as u8
            ],
            "the last word handed over is not the last one the ring filled"
        );
    }

    #[test]
    fn a_packed_quantum_the_ring_cannot_fill_stops_at_the_chunk_it_ran_dry_in() {
        let mut cycle = cycling(SampleFormat::S24);
        let frames = QUANTUM_LIMIT_FRAMES + QUANTUM_LIMIT_FRAMES / 2;
        let held = QUANTUM_LIMIT_FRAMES + 10;
        let mut source = Counting::of(words(held * 2));
        let mut buffer = vec![0xFF; frames * 2 * PACKED_WORD];

        let filled = cycle.write(
            Taken::AsAsked(WireWord::Packed),
            frames as u64,
            &mut buffer,
            &mut source,
            now(),
        );

        assert_eq!(filled, held * 2 * PACKED_WORD);
    }

    #[test]
    fn a_packed_quantum_filling_the_whole_buffer_is_handed_over_whole() {
        let mut cycle = cycling(SampleFormat::S24);
        let frames = 1_024;
        let mut source = Counting::of(words(frames * 2 * 2));
        let mut buffer = vec![0xFF; frames * 2 * PACKED_WORD];

        let filled = cycle.write(
            Taken::AsAsked(WireWord::Packed),
            frames as u64,
            &mut buffer,
            &mut source,
            now(),
        );

        assert_eq!(
            filled,
            frames * 2 * PACKED_WORD,
            "a quantum as long as the graph's buffer was filled short of it"
        );
        assert_eq!(source.asked, frames * 2 * PADDED_WORD);
        assert_eq!(&buffer[..9], &[0, 0, 0, 1, 0, 0, 2, 0, 0]);
        assert_eq!(
            &buffer[filled - PACKED_WORD..filled],
            &[0xFF, 0x07, 0x00],
            "the last word handed over is not the last one the ring filled"
        );
    }

    #[test]
    fn a_ring_laid_out_for_another_layout_is_never_written_into_the_graphs_buffer() {
        let mut cycle = cycling(SampleFormat::S16);
        let five_wide = NonZeroU16::new(5 * 2).expect("a five-channel frame");
        let mut source = Counting::of(vec![0x5A; 4_096]);
        let mut buffer = vec![0xFF; 4_096];

        let filled = cycle.write(
            Taken::Otherwise { frame: five_wide },
            64,
            &mut buffer,
            &mut source,
            now(),
        );

        assert_eq!(
            filled,
            64 * 10,
            "the quantum was not counted in the graph's frames"
        );
        assert!(
            buffer[..filled].iter().all(|byte| *byte == 0),
            "the graph was handed something other than silence"
        );
        assert_eq!(
            source.asked, 0,
            "the ring was read while it could not be heard"
        );
        assert_eq!(source.handed.len(), 4_096);
        assert_eq!(
            cycle.frame_of(Taken::Otherwise { frame: five_wide }).get(),
            10,
            "the chunk's stride is not the graph's frame"
        );
    }

    #[test]
    fn the_ring_is_told_how_far_its_quantum_lies_ahead_of_the_device() {
        let clock = Arc::new(StreamClock::default());
        let spec = stereo(SampleFormat::S16);

        let mut cycle = Cycle::new(Asked::first(spec), presumed(spec), Arc::clone(&clock));
        let mut source = Counting::of(vec![0; 256]);
        let mut buffer = vec![0; 256];
        let ahead = GraphTime {
            delay: 441,
            buffered: 64,
            queued: 0,
            tick: Ratio {
                numer: NonZeroU32::MIN,
                denom: NonZeroU32::new(44_100).expect("a graph rate"),
            },
        };

        clock.note(ahead, SampleRate::HZ_44100);

        let before = Moment::now();

        cycle.write(
            Taken::AsAsked(WireWord::Padded),
            16,
            &mut buffer,
            &mut source,
            clock.stamp(),
        );

        let stamped = source.stamped.expect("the ring was handed a stamp");

        assert_eq!(stamped.ahead, Frames(505));
        assert!(stamped.at >= before);
    }

    #[test]
    fn a_fill_is_stamped_at_the_moment_its_cycle_began_however_late_the_callback_runs() {
        const LATE_BY: Duration = Duration::from_millis(3);
        const READS_APART_BY: Duration = Duration::from_micros(50);

        let clock = StreamClock::behind_by(Frames(505));

        Moment::start_the_clock();
        thread::sleep(LATE_BY);

        let began = monotonic_now() - LATE_BY.as_nanos() as u64;
        let called = Moment::now();

        let stamp = clock.stamp_by(cycle_began(began as i64, monotonic_now(), clock.latency()));

        let late_by = called.nanos().saturating_sub(stamp.at.nanos());

        assert_eq!(stamp.ahead, Frames(505));
        assert!(
            late_by + READS_APART_BY.as_nanos() as u64 >= LATE_BY.as_nanos() as u64,
            "the stamp was taken {late_by} ns before the callback ran, not when the cycle began"
        );
        assert!(late_by < 2 * LATE_BY.as_nanos() as u64);
    }

    #[test]
    fn a_graph_naming_no_cycle_start_leaves_the_stamp_to_the_clock() {
        assert_eq!(cycle_began(0, 1_000, Frames(64)), None);
        assert_eq!(cycle_began(-5, 1_000, Frames(64)), None);
    }

    #[test]
    fn a_ring_laid_out_as_the_graph_took_it_is_handed_over_as_ever() {
        let mut cycle = cycling(SampleFormat::S16);
        let mut source = Counting::of((0..=255).collect());
        let mut buffer = vec![0; 4_096];

        let filled = cycle.write(
            Taken::AsAsked(WireWord::Padded),
            16,
            &mut buffer,
            &mut source,
            now(),
        );

        assert_eq!(filled, 64);
        assert_eq!(source.asked, 64);
        assert_eq!(buffer[..filled], (0..64).collect::<Vec<u8>>());
    }

    #[test]
    fn a_packed_word_keeps_the_three_bytes_the_sample_lives_in_and_drops_the_padding() {
        let mut buffer = words(4);

        let filled = pack(&mut buffer, 16);

        assert_eq!(filled, 12);
        assert_eq!(
            &buffer[..filled],
            &[0, 0, 0, 1, 0, 0, 2, 0, 0, 3, 0, 0],
            "the low three bytes of each word did not survive the pack"
        );
    }

    #[test]
    fn packing_is_three_quarters_of_what_the_ring_handed_over() {
        for frames in 0..64_usize {
            let samples = frames.saturating_mul(2);
            let mut buffer = words(samples);
            let written = samples.saturating_mul(PADDED_WORD);

            assert_eq!(pack(&mut buffer, written), samples * PACKED_WORD);
        }
    }

    #[test]
    fn a_read_that_stopped_part_way_through_a_word_packs_only_the_whole_ones() {
        let mut buffer = words(4);

        let filled = pack(&mut buffer, 14);

        assert_eq!(
            filled, 9,
            "a word the ring did not finish was put on the wire"
        );
        assert_eq!(&buffer[..filled], &[0, 0, 0, 1, 0, 0, 2, 0, 0]);
    }

    #[test]
    fn a_dop_marker_rides_the_top_byte_of_the_word_the_pack_keeps() {
        let mut buffer = Vec::new();

        for marker in DOP_MARKERS {
            buffer.extend_from_slice(&[0x34, 0x12, marker, 0x00]);
        }

        let written = buffer.len();
        let filled = pack(&mut buffer, written);

        assert_eq!(filled, 6);
        assert_eq!(&buffer[..filled], &[0x34, 0x12, 0x05, 0x34, 0x12, 0xFA]);
    }

    #[test]
    fn nothing_written_packs_to_nothing() {
        let mut buffer = words(4);

        assert_eq!(pack(&mut buffer, 0), 0);
        assert_eq!(pack(&mut buffer, 3), 0);
    }

    #[test]
    fn the_packed_stride_is_the_frame_a_device_taking_three_byte_words_expects() {
        assert_eq!(packed_stride(stereo(SampleFormat::S24)), 6);
        assert_eq!(stereo(SampleFormat::S24).bytes_per_frame().get(), 8);
        assert_eq!(
            packed_stride(StreamSpec::new(
                SampleRate::HZ_44100,
                ChannelLayout::Surround51,
                SampleFormat::S24,
            )),
            18
        );
    }
}
