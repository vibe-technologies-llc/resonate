use std::{
    io::{self, Read},
    path::Path,
    sync::Arc,
    time::Instant,
};

use crate::{
    source::{FormatHint, Media},
    spool::{Ending, Refusal, Spool},
};

const ROOM_AN_ARRIVAL_NEEDS: u64 = 512 << 20;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Heard {
    Arriving,
    Whole,
    Stopped,
    Quiet,
}

pub struct Arriving {
    spool: Arc<Spool>,
}

impl Arriving {
    pub fn begin(hint: Option<FormatHint>, folder: Option<&Path>) -> Result<Self, Refusal> {
        Spool::fed(hint, folder, ROOM_AN_ARRIVAL_NEEDS).map(|spool| Self { spool })
    }

    pub fn take(&self, bytes: &[u8]) -> io::Result<()> {
        self.spool.take(bytes)
    }

    pub fn ended(&self) {
        self.spool.end(Ending::Whole);
    }

    pub fn stopped(&self, kind: io::ErrorKind) {
        self.spool.end(Ending::Stopped(kind));
    }

    pub fn arrived(&self) -> u64 {
        self.spool.written()
    }

    pub fn is_whole(&self) -> bool {
        self.spool.is_whole()
    }

    pub fn heard_by(&self, deadline: Instant) -> Heard {
        match self.spool.filled_by(1, deadline) {
            (_, Some(Ending::Whole)) => Heard::Whole,
            (_, Some(Ending::Cut | Ending::Stopped(_))) => Heard::Stopped,
            (0, None) => Heard::Quiet,
            (_, None) => Heard::Arriving,
        }
    }

    pub fn media(&self) -> Media {
        Media {
            stream: Box::new(self.spool.streamed()),
            hint: self.spool.hint(),
        }
    }

    pub fn followed(&self) -> Followed {
        Followed {
            spool: Arc::clone(&self.spool),
            at: 0,
        }
    }
}

impl Drop for Arriving {
    fn drop(&mut self) {
        self.stopped(io::ErrorKind::BrokenPipe);
    }
}

pub struct Followed {
    spool: Arc<Spool>,
    at: u64,
}

impl Followed {
    pub fn read_by(&mut self, into: &mut [u8], deadline: Instant) -> Option<io::Result<usize>> {
        let read = self.spool.read_at_by(into, self.at, deadline)?;

        if let Ok(read) = &read {
            self.at += *read as u64;
        }
        Some(read)
    }
}

impl Read for Followed {
    fn read(&mut self, into: &mut [u8]) -> io::Result<usize> {
        let read = self.spool.read_at(into, self.at)?;

        self.at += read as u64;
        Ok(read)
    }
}

#[cfg(test)]
mod tests {
    use std::{
        io::{Seek, SeekFrom},
        thread,
        time::Duration,
    };

    use super::*;

    const SOON: Duration = Duration::from_millis(20);
    const IN_TIME: Duration = Duration::from_secs(5);

    fn bytes() -> Vec<u8> {
        (0..=u8::MAX).cycle().take(5_000).collect()
    }

    fn begun() -> Arriving {
        Arriving::begin(None, None).expect("a writable temporary folder with room")
    }

    #[test]
    fn what_has_arrived_is_read_at_once_and_the_rest_is_waited_for() {
        let all = bytes();
        let arriving = begun();
        let mut reading = arriving.media().stream;

        arriving.take(&all[..1_000]).expect("the head is taken");

        let mut head = vec![0_u8; 1_000];

        reading.read_exact(&mut head).expect("the head reads");

        let rest = all[1_000..].to_vec();
        let feeding = thread::spawn(move || {
            thread::sleep(SOON);
            arriving.take(&rest).expect("the rest is taken");
            arriving.ended();
            arriving
        });
        let mut tail = Vec::new();

        reading.read_to_end(&mut tail).expect("the rest reads");

        let arriving = feeding.join().expect("the feeder ends");

        assert_eq!(head, all[..1_000]);
        assert_eq!(tail, all[1_000..]);
        assert!(arriving.is_whole());
    }

    #[test]
    fn an_arrival_that_has_all_arrived_seeks_and_one_still_arriving_does_not() {
        let all = bytes();
        let arriving = begun();

        arriving.take(&all).expect("the bytes are taken");

        let mut streamed = arriving.media().stream;

        assert!(!streamed.is_seekable());
        assert!(streamed.seek(SeekFrom::Start(10)).is_err());

        arriving.ended();

        let mut whole = arriving
            .spool
            .whole()
            .expect("an arrival that ended whole")
            .stream;
        let mut tail = Vec::new();

        whole.seek(SeekFrom::End(-10)).expect("a seek from its end");
        whole.read_to_end(&mut tail).expect("the tail reads");

        assert!(whole.is_seekable());
        assert_eq!(tail, all[all.len() - 10..]);
    }

    #[test]
    fn an_arrival_stopped_part_way_reads_what_arrived_and_then_fails_as_it_was_stopped() {
        let all = bytes();
        let arriving = begun();
        let mut reading = arriving.media().stream;
        let mut followed = arriving.followed();

        arriving.take(&all[..100]).expect("the head is taken");
        arriving.stopped(io::ErrorKind::ConnectionReset);

        let mut head = vec![0_u8; 100];
        let mut kept = vec![0_u8; 100];

        reading.read_exact(&mut head).expect("what arrived reads");
        followed.read_exact(&mut kept).expect("what arrived reads");

        let after = reading.read(&mut head).map_err(|error| error.kind());
        let kept_after = followed.read(&mut kept).map_err(|error| error.kind());

        assert_eq!(after, Err(io::ErrorKind::ConnectionReset));
        assert_eq!(kept_after, Err(io::ErrorKind::ConnectionReset));
        assert!(!arriving.is_whole());
        assert!(arriving.take(&all).is_err());
    }

    #[test]
    fn a_feeder_let_go_of_before_its_end_stops_the_arrival() {
        let arriving = begun();
        let mut reading = arriving.media().stream;

        arriving.take(&[1, 2, 3]).expect("the head is taken");
        drop(arriving);

        let mut read = Vec::new();

        let ended = reading.read_to_end(&mut read).map_err(|error| error.kind());

        assert_eq!(read, [1, 2, 3]);
        assert_eq!(ended, Err(io::ErrorKind::BrokenPipe));
    }

    #[test]
    fn a_follower_waits_no_longer_than_its_deadline_and_reads_once_bytes_arrive() {
        let arriving = begun();
        let mut followed = arriving.followed();
        let mut into = [0_u8; 8];

        let quiet = followed.read_by(&mut into, Instant::now() + SOON);

        arriving.take(&[7, 8]).expect("bytes are taken");

        let read = followed
            .read_by(&mut into, Instant::now() + IN_TIME)
            .expect("the bytes arrived in time")
            .expect("the bytes read");

        arriving.ended();

        let ended = followed
            .read_by(&mut into, Instant::now() + IN_TIME)
            .expect("the end is told at once")
            .expect("the end reads as nothing");

        assert!(quiet.is_none());
        assert_eq!((read, &into[..2]), (2, &[7, 8][..]));
        assert_eq!(ended, 0);
    }

    #[test]
    fn an_arrival_says_whether_it_is_quiet_arriving_whole_or_stopped() {
        let quiet = begun();
        let arriving = begun();
        let whole = begun();
        let stopped = begun();

        arriving.take(&[1]).expect("a byte is taken");
        whole.take(&[1]).expect("a byte is taken");
        whole.ended();
        stopped.stopped(io::ErrorKind::NotFound);

        let soon = || Instant::now() + SOON;

        assert_eq!(quiet.heard_by(soon()), Heard::Quiet);
        assert_eq!(arriving.heard_by(soon()), Heard::Arriving);
        assert_eq!(whole.heard_by(soon()), Heard::Whole);
        assert_eq!(stopped.heard_by(soon()), Heard::Stopped);
    }
}
