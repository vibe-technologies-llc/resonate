use std::{mem, thread};

use crossbeam_channel::{Receiver, Sender, TryRecvError};
use resonate_codec::{DecodeStatus, Decoder, Delivery, DopMarker, PacketSpan};
use resonate_core::{AudioBuffer, Frames, StreamSpec};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Block {
    Decoded,
    Ended,
    Reformatted(StreamSpec),
    Awaited,
}

impl From<DecodeStatus> for Block {
    fn from(status: DecodeStatus) -> Self {
        match status {
            DecodeStatus::Decoded => Self::Decoded,
            DecodeStatus::EndOfStream => Self::Ended,
            DecodeStatus::Reformatted(spec) => Self::Reformatted(spec),
        }
    }
}

#[derive(Debug)]
pub(crate) enum Lost {
    Decode(resonate_codec::Error),
    WorkerStopped,
}

pub(crate) struct Returned {
    decoder: Box<Decoder>,
    block: AudioBuffer,
    status: resonate_codec::Result<DecodeStatus>,
}

struct Lent {
    decoder: Box<Decoder>,
    block: AudioBuffer,
}

struct Worker {
    lending: Sender<Lent>,
    returns: Receiver<Returned>,
}

impl Worker {
    fn start() -> Option<Self> {
        let (lending, lent) = crossbeam_channel::bounded::<Lent>(1);
        let (returning, returns) = crossbeam_channel::bounded(1);

        let started = thread::Builder::new()
            .name("resonate-decode".into())
            .spawn(move || {
                for Lent {
                    mut decoder,
                    mut block,
                } in lent
                {
                    let status = decoder.next_block(&mut block);
                    let returned = Returned {
                        decoder,
                        block,
                        status,
                    };

                    if returning.send(returned).is_err() {
                        return;
                    }
                }
            });
        match started {
            Ok(_) => Some(Self { lending, returns }),

            Err(error) => {
                tracing::warn!(%error, "no thread could be started to decode a source that can stall; it decodes in line");
                None
            }
        }
    }
}

enum Holding {
    Home(Box<Decoder>),
    Lent,
    Back(Returned),
    Gone,
}

pub(crate) struct Decoding {
    holding: Holding,
    worker: Option<Worker>,
    position: Frames,
    last_packet: Option<PacketSpan>,
    owed: Option<Delivery>,
}

impl Decoding {
    pub(crate) fn new(decoder: Decoder) -> Self {
        Self {
            position: decoder.position(),
            last_packet: decoder.last_packet(),
            holding: Holding::Home(Box::new(decoder)),
            worker: None,
            owed: None,
        }
    }

    pub(crate) fn home(&mut self) -> Option<&mut Decoder> {
        match &mut self.holding {
            Holding::Home(decoder) => Some(decoder),
            Holding::Lent | Holding::Back(_) | Holding::Gone => None,
        }
    }

    pub(crate) fn position(&self) -> Frames {
        match &self.holding {
            Holding::Home(decoder) => decoder.position(),
            Holding::Lent | Holding::Back(_) | Holding::Gone => self.position,
        }
    }

    pub(crate) fn last_packet(&self) -> Option<PacketSpan> {
        match &self.holding {
            Holding::Home(decoder) => decoder.last_packet(),
            Holding::Lent | Holding::Back(_) | Holding::Gone => self.last_packet,
        }
    }

    pub(crate) fn marker_due(&self) -> Option<DopMarker> {
        match &self.holding {
            Holding::Home(decoder) => decoder.marker_due(),
            Holding::Lent | Holding::Back(_) | Holding::Gone => None,
        }
    }

    pub(crate) fn mark_next_with(&mut self, marker: DopMarker) {
        if let Holding::Home(decoder) = &mut self.holding {
            decoder.mark_next_with(marker);
        }
    }

    pub(crate) fn deliver(&mut self, delivery: Delivery) {
        match &mut self.holding {
            Holding::Home(decoder) => decoder.deliver(delivery),
            Holding::Lent | Holding::Back(_) | Holding::Gone => self.owed = Some(delivery),
        }
    }

    pub(crate) fn awaited(&self) -> Option<&Receiver<Returned>> {
        match self.holding {
            Holding::Lent => self.worker.as_ref().map(|worker| &worker.returns),
            Holding::Home(_) | Holding::Back(_) | Holding::Gone => None,
        }
    }

    pub(crate) fn take_what_came_back(&mut self) {
        if !matches!(self.holding, Holding::Lent) {
            return;
        }

        let Some(worker) = self.worker.as_ref() else {
            self.holding = Holding::Gone;
            return;
        };
        match worker.returns.try_recv() {
            Ok(returned) => self.holding = Holding::Back(returned),
            Err(TryRecvError::Empty) => {}
            Err(TryRecvError::Disconnected) => self.holding = Holding::Gone,
        }
    }

    pub(crate) fn next_block(
        &mut self,
        out: &mut AudioBuffer,
        may_stall: bool,
    ) -> Result<Block, Lost> {
        self.take_what_came_back();
        match mem::replace(&mut self.holding, Holding::Gone) {
            Holding::Home(decoder) if may_stall => self.lend(decoder, out),
            Holding::Home(decoder) => self.decoded_in_line(decoder, out),

            Holding::Lent => {
                self.holding = Holding::Lent;
                Ok(Block::Awaited)
            }

            Holding::Back(returned) => self.landed(returned, out),
            Holding::Gone => Err(Lost::WorkerStopped),
        }
    }

    fn lend(&mut self, decoder: Box<Decoder>, out: &mut AudioBuffer) -> Result<Block, Lost> {
        if self.worker.is_none() {
            self.worker = Worker::start();
        }

        let Some(worker) = self.worker.as_ref() else {
            return self.decoded_in_line(decoder, out);
        };

        self.position = decoder.position();
        self.last_packet = decoder.last_packet();

        let block = mem::replace(out, AudioBuffer::empty(out.spec()));
        match worker.lending.send(Lent { decoder, block }) {
            Ok(()) => {
                self.holding = Holding::Lent;
                Ok(Block::Awaited)
            }

            Err(refused) => {
                let Lent { decoder, block } = refused.into_inner();

                *out = block;
                self.worker = None;
                self.decoded_in_line(decoder, out)
            }
        }
    }

    fn decoded_in_line(
        &mut self,
        mut decoder: Box<Decoder>,
        out: &mut AudioBuffer,
    ) -> Result<Block, Lost> {
        let status = decoder.next_block(out);

        self.holding = Holding::Home(decoder);
        status.map(Block::from).map_err(Lost::Decode)
    }

    fn landed(&mut self, returned: Returned, out: &mut AudioBuffer) -> Result<Block, Lost> {
        let Returned {
            mut decoder,
            mut block,
            status,
        } = returned;

        if let Some(delivery) = self.owed.take() {
            decoder.deliver(delivery);
            block.retype(delivery.format);
        }

        *out = block;
        self.holding = Holding::Home(decoder);
        status.map(Block::from).map_err(Lost::Decode)
    }
}

#[cfg(test)]
mod tests {
    use std::io::Cursor;

    use resonate_core::{MediaLocation, SampleFormat};

    use super::*;

    const FRAMES: usize = 4_096;
    const RATE: u32 = 44_100;

    fn wave() -> Vec<u8> {
        let data = vec![0_u8; FRAMES * 4];
        let mut fmt = Vec::new();

        fmt.extend_from_slice(&1_u16.to_le_bytes());
        fmt.extend_from_slice(&2_u16.to_le_bytes());
        fmt.extend_from_slice(&RATE.to_le_bytes());
        fmt.extend_from_slice(&(RATE * 4).to_le_bytes());
        fmt.extend_from_slice(&4_u16.to_le_bytes());
        fmt.extend_from_slice(&16_u16.to_le_bytes());

        let mut body = b"WAVE".to_vec();

        for (id, payload) in [(b"fmt ", fmt.as_slice()), (b"data", data.as_slice())] {
            body.extend_from_slice(id);
            body.extend_from_slice(&(payload.len() as u32).to_le_bytes());
            body.extend_from_slice(payload);
        }

        let mut file = b"RIFF".to_vec();

        file.extend_from_slice(&(body.len() as u32).to_le_bytes());
        file.extend_from_slice(&body);
        file
    }

    fn decoding() -> (Decoding, AudioBuffer) {
        let location = MediaLocation::local("lending.wav");
        let (decoder, info) =
            Decoder::open_reader(Cursor::new(wave()), &location).expect("a decoder");
        (Decoding::new(decoder), AudioBuffer::empty(info.spec))
    }

    fn landed(decoding: &mut Decoding) {
        let awaited = decoding.awaited().expect("a lent decoder").clone();
        let mut select = crossbeam_channel::Select::new();

        select.recv(&awaited);
        select.ready();
        decoding.take_what_came_back();
    }

    #[test]
    fn a_decoder_that_may_stall_is_lent_awaited_and_taken_home_with_its_block() {
        let (mut decoding, mut out) = decoding();

        let lent = decoding.next_block(&mut out, true).expect("lent");
        let held_back = decoding.home().is_none();

        landed(&mut decoding);

        let awaited_after = decoding.awaited().is_none();
        let back = decoding.next_block(&mut out, true).expect("taken back");

        assert_eq!(lent, Block::Awaited);
        assert!(held_back);
        assert!(awaited_after);
        assert_eq!(back, Block::Decoded);
        assert!(out.frames() > 0);
        assert!(decoding.home().is_some());
        assert_eq!(decoding.position(), Frames(out.frames() as u64));
    }

    #[test]
    fn a_decoder_that_may_not_stall_decodes_in_line_and_never_starts_a_worker() {
        let (mut decoding, mut out) = decoding();

        let block = decoding.next_block(&mut out, false).expect("decoded");

        assert_eq!(block, Block::Decoded);
        assert!(out.frames() > 0);
        assert!(decoding.worker.is_none());
        assert!(decoding.home().is_some());
    }

    #[test]
    fn a_block_asked_for_while_the_decoder_is_lent_is_awaited_and_not_lent_twice() {
        let (mut decoding, mut out) = decoding();
        let (lending, lent) = crossbeam_channel::bounded::<Lent>(1);
        let (returning, returns) = crossbeam_channel::bounded::<Returned>(1);

        decoding.worker = Some(Worker { lending, returns });

        let first = decoding.next_block(&mut out, true).expect("lent");
        let second = decoding.next_block(&mut out, true).expect("awaited");
        let Lent {
            mut decoder,
            mut block,
        } = lent.try_recv().expect("one lending");
        let nothing_more = lent.try_recv().is_err();

        let status = decoder.next_block(&mut block);

        returning
            .send(Returned {
                decoder,
                block,
                status,
            })
            .expect("the worker returns it");

        let back = decoding.next_block(&mut out, true).expect("taken back");

        assert_eq!(first, Block::Awaited);
        assert_eq!(second, Block::Awaited);
        assert!(nothing_more);
        assert_eq!(back, Block::Decoded);
        assert!(out.frames() > 0);
        assert!(decoding.home().is_some());
    }

    #[test]
    fn a_decoder_whose_worker_is_gone_while_it_was_lent_is_lost_for_good() {
        let (mut decoding, mut out) = decoding();

        decoding.next_block(&mut out, true).expect("lent");
        decoding.worker = None;

        let lost = decoding.next_block(&mut out, true);
        let again = decoding.next_block(&mut out, false);

        assert!(matches!(lost, Err(Lost::WorkerStopped)));
        assert!(matches!(again, Err(Lost::WorkerStopped)));
        assert!(decoding.home().is_none());
        assert!(decoding.awaited().is_none());
    }

    #[test]
    fn a_worker_that_refuses_the_lending_leaves_the_decoder_decoding_in_line() {
        let (mut decoding, mut out) = decoding();
        let (lending, refused) = crossbeam_channel::bounded::<Lent>(1);
        let (_returning, returns) = crossbeam_channel::bounded::<Returned>(1);

        drop(refused);
        decoding.worker = Some(Worker { lending, returns });

        let block = decoding
            .next_block(&mut out, true)
            .expect("decoded in line");

        assert_eq!(block, Block::Decoded);
        assert!(out.frames() > 0);
        assert!(decoding.worker.is_none());
        assert!(decoding.home().is_some());
    }

    #[test]
    fn a_format_asked_for_while_the_decoder_is_lent_is_applied_when_it_lands() {
        let (mut decoding, mut out) = decoding();

        decoding.next_block(&mut out, true).expect("lent");
        decoding.deliver(Delivery::samples(SampleFormat::S32));
        landed(&mut decoding);

        let back = decoding.next_block(&mut out, true).expect("taken back");

        assert_eq!(back, Block::Decoded);
        assert_eq!(out.spec().format, SampleFormat::S32);
        assert!(decoding.owed.is_none());
    }

    #[test]
    fn the_track_runs_out_as_ended_through_the_worker_too() {
        let (mut decoding, mut out) = decoding();
        let mut blocks = 0;

        let ended = loop {
            match decoding.next_block(&mut out, true).expect("a block") {
                Block::Awaited => {
                    landed(&mut decoding);
                }

                Block::Decoded => blocks += 1,
                other => break other,
            }
        };

        assert_eq!(ended, Block::Ended);
        assert!(blocks > 0);
    }
}
