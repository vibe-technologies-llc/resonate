use std::{
    io::{self, Read, Seek, SeekFrom},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::{Duration, Instant},
};

use parking_lot::{Condvar, Mutex};

use crate::party::stream::{
    BLOCK_BYTES, BLOCKS_ASKED_AT_ONCE, LARGEST_SONG_STREAMED, PartyCut, PartyRefusal, PartyServed,
    Song,
};

const OPENED_WAITED_FOR: Duration = Duration::from_secs(2);

const A_RANGE_WAITS_AT_MOST: Duration = Duration::from_secs(2);

const KNOWN_TYPES: [(&str, &str); 19] = [
    ("audio/flac", "flac"),
    ("audio/x-flac", "flac"),
    ("audio/mpeg", "mp3"),
    ("audio/mp3", "mp3"),
    ("audio/mp4", "m4a"),
    ("audio/x-m4a", "m4a"),
    ("audio/aac", "aac"),
    ("audio/ogg", "ogg"),
    ("audio/opus", "opus"),
    ("audio/wav", "wav"),
    ("audio/x-wav", "wav"),
    ("audio/wave", "wav"),
    ("audio/vnd.wave", "wav"),
    ("audio/aiff", "aiff"),
    ("audio/x-aiff", "aiff"),
    ("audio/x-wavpack", "wv"),
    ("audio/wavpack", "wv"),
    ("audio/x-ape", "ape"),
    ("audio/x-dsf", "dsf"),
];

pub fn extension_of_media_type(media_type: &str) -> Option<String> {
    let essence = media_type
        .split(';')
        .next()
        .unwrap_or_default()
        .trim()
        .to_ascii_lowercase();

    KNOWN_TYPES
        .iter()
        .find(|(named, _)| *named == essence)
        .map(|(_, extension)| (*extension).to_owned())
}

pub trait PartyRead: Read + Seek + Send {}

impl<T: Read + Seek + Send + ?Sized> PartyRead for T {}

pub struct PartyOpened {
    pub reader: Box<dyn PartyRead>,
    pub size: Option<u64>,
    pub seekable: bool,
    pub extension: Option<String>,
}

type Opening = Box<dyn FnOnce() -> io::Result<PartyOpened> + Send>;

#[derive(Default)]
struct Known {
    song: Option<Arc<Song>>,
    extension: Option<String>,
    refused: Option<PartyRefusal>,
}

struct Fetching {
    opening: Mutex<Option<Opening>>,
    known: Mutex<Known>,
    learnt: Condvar,
    stopped: AtomicBool,
    extension: Option<String>,
    cut: Option<PartyCut>,
}

fn broken_off(error: &io::Error) -> PartyRefusal {
    tracing::debug!(%error, "a song a party's host fetches from its service broke off");
    PartyRefusal::BrokenOff
}

impl Fetching {
    fn stopped(&self) -> bool {
        self.stopped.load(Ordering::Acquire)
    }

    fn refuse(&self, refusal: PartyRefusal) {
        let song = {
            let mut known = self.known.lock();

            known.refused = Some(refusal);
            known.song.clone()
        };

        self.learnt.notify_all();

        if let Some(song) = song {
            song.give_up();
        }
    }

    fn refusal(&self) -> Option<PartyRefusal> {
        self.known.lock().refused
    }

    fn published(&self, song: Song) -> Arc<Song> {
        let song = Arc::new(song);

        self.known.lock().song = Some(Arc::clone(&song));
        self.learnt.notify_all();
        song
    }

    fn fetch(&self, opening: Opening) {
        let opened = match opening() {
            Ok(opened) => opened,

            Err(error) => {
                tracing::debug!(%error, "a party's host could not open a song again to serve it");
                self.refuse(PartyRefusal::ServiceRefused);
                return;
            }
        };
        let PartyOpened {
            reader,
            size,
            seekable,
            extension,
        } = opened;

        if extension.is_some() {
            self.known.lock().extension = extension;
        }

        let fetched = match size {
            Some(size) if size > LARGEST_SONG_STREAMED => Err(PartyRefusal::TooLarge),
            Some(size) => self.fetched_by_blocks(reader, size, seekable),
            None => self.fetched_whole(reader),
        };

        if let Err(refusal) = fetched {
            self.refuse(refusal);
        }
    }

    fn fetched_by_blocks(
        &self,
        mut reader: Box<dyn PartyRead>,
        size: u64,
        seekable: bool,
    ) -> Result<(), PartyRefusal> {
        let song = self.published(Song::arriving(size, None, None));
        let mut at = 0;

        while !self.stopped() {
            let wanted = {
                let held = song.held.lock();

                if held.given_up {
                    return Ok(());
                }
                song.wanted(&held)
            };
            let Some((offset, length)) = wanted else {
                return Ok(());
            };

            let (offset, length) = if seekable {
                (offset, u64::from(length))
            } else if at < size {
                (at, (BLOCK_BYTES * BLOCKS_ASKED_AT_ONCE).min(size - at))
            } else {
                return Err(PartyRefusal::BrokenOff);
            };

            if offset != at {
                reader
                    .seek(SeekFrom::Start(offset))
                    .map_err(|error| broken_off(&error))?;
                at = offset;
            }

            let mut bytes = vec![0; usize::try_from(length).unwrap_or(0)];

            reader
                .read_exact(&mut bytes)
                .map_err(|error| broken_off(&error))?;
            song.hold(offset, &bytes);
            at += length;
        }
        Ok(())
    }

    fn fetched_whole(&self, mut reader: Box<dyn PartyRead>) -> Result<(), PartyRefusal> {
        let block_bytes = usize::try_from(BLOCK_BYTES).unwrap_or(usize::MAX);
        let mut blocks: Vec<Vec<u8>> = Vec::new();
        let mut block = Vec::with_capacity(block_bytes);
        let mut size: u64 = 0;
        let mut chunk = vec![0; block_bytes];

        loop {
            if self.stopped() {
                return Ok(());
            }

            let read = match reader.read(&mut chunk[..block_bytes - block.len()]) {
                Ok(0) => break,
                Ok(read) => read,
                Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
                Err(error) => return Err(broken_off(&error)),
            };

            size += u64::try_from(read).unwrap_or(u64::MAX);

            if size > LARGEST_SONG_STREAMED {
                return Err(PartyRefusal::TooLarge);
            }

            block.extend_from_slice(&chunk[..read]);

            if block.len() == block_bytes {
                blocks.push(std::mem::replace(
                    &mut block,
                    Vec::with_capacity(block_bytes),
                ));
            }
        }

        if !block.is_empty() {
            blocks.push(block);
        }

        let song = Song::arriving(size, None, None);

        for (index, block) in blocks.into_iter().enumerate() {
            song.hold(
                u64::try_from(index).unwrap_or(u64::MAX) * BLOCK_BYTES,
                &block,
            );
        }

        self.published(song);
        Ok(())
    }
}

pub struct PartyFetched {
    fetching: Arc<Fetching>,
}

impl PartyFetched {
    pub fn of(
        extension: Option<String>,
        cut: Option<PartyCut>,
        opening: impl FnOnce() -> io::Result<PartyOpened> + Send + 'static,
    ) -> Self {
        Self {
            fetching: Arc::new(Fetching {
                opening: Mutex::new(Some(Box::new(opening))),
                known: Mutex::new(Known::default()),
                learnt: Condvar::new(),
                stopped: AtomicBool::new(false),
                extension,
                cut,
            }),
        }
    }

    fn begun(&self) {
        let Some(opening) = self.fetching.opening.lock().take() else {
            return;
        };
        let fetching = Arc::clone(&self.fetching);

        let spawned = thread::Builder::new()
            .name("resonate-party-fetch".to_owned())
            .spawn(move || fetching.fetch(opening));

        if let Err(error) = spawned {
            tracing::debug!(%error, "the thread that fetches a party's song could not start");
            self.fetching.refuse(PartyRefusal::Unreadable);
        }
    }

    fn song_within(&self, within: Duration) -> Result<Arc<Song>, PartyRefusal> {
        self.begun();

        let deadline = Instant::now() + within;
        let mut known = self.fetching.known.lock();

        loop {
            if let Some(refused) = known.refused {
                return Err(refused);
            }

            if let Some(song) = &known.song {
                return Ok(Arc::clone(song));
            }

            if self
                .fetching
                .learnt
                .wait_until(&mut known, deadline)
                .timed_out()
            {
                return Err(PartyRefusal::Arriving);
            }
        }
    }
}

impl PartyServed for PartyFetched {
    fn size(&self) -> io::Result<u64> {
        self.song_within(OPENED_WAITED_FOR)
            .map(|song| song.size)
            .map_err(PartyRefusal::said)
    }

    fn extension(&self) -> Option<String> {
        self.fetching
            .known
            .lock()
            .extension
            .clone()
            .or_else(|| self.fetching.extension.clone())
    }

    fn read_at(&self, offset: u64, into: &mut [u8]) -> io::Result<usize> {
        let song = self
            .song_within(OPENED_WAITED_FOR)
            .map_err(PartyRefusal::said)?;

        if offset >= song.size || into.is_empty() {
            return Ok(0);
        }

        let deadline = Instant::now() + A_RANGE_WAITS_AT_MOST;
        let mut held = song.held.lock();

        let (block, within) = loop {
            if let Some(found) = Song::block_of(&held, offset) {
                break found;
            }

            if held.given_up {
                drop(held);
                return Err(self
                    .fetching
                    .refusal()
                    .unwrap_or(PartyRefusal::BrokenOff)
                    .said());
            }

            held.cursor = offset;

            if song.arrived.wait_until(&mut held, deadline).timed_out() {
                return Err(io::Error::from(io::ErrorKind::WouldBlock));
            }
        };

        drop(held);

        let available = &block[within.min(block.len())..];
        let taken = available.len().min(into.len());

        into[..taken].copy_from_slice(&available[..taken]);
        Ok(taken)
    }

    fn cut(&self) -> Option<PartyCut> {
        self.fetching.cut
    }

    fn held_at(&self, offset: u64) -> bool {
        let song = self.fetching.known.lock().song.clone();

        song.is_some_and(|song| Song::block_of(&song.held.lock(), offset).is_some())
    }
}

impl Drop for PartyFetched {
    fn drop(&mut self) {
        self.fetching.stopped.store(true, Ordering::Release);

        let song = self.fetching.known.lock().song.clone();

        if let Some(song) = song {
            song.give_up();
        }
    }
}

#[cfg(test)]
mod tests {
    use std::{
        io::Cursor,
        sync::{atomic::AtomicUsize, mpsc},
    };

    use super::*;

    fn bytes_of(size: usize) -> Vec<u8> {
        (0..size).map(|at| (at % 253) as u8).collect()
    }

    fn opened(bytes: Vec<u8>, size: Option<u64>, seekable: bool) -> PartyOpened {
        PartyOpened {
            reader: Box::new(Cursor::new(bytes)),
            size,
            seekable,
            extension: Some("flac".to_owned()),
        }
    }

    fn read_whole(fetched: &PartyFetched) -> Vec<u8> {
        let size = usize::try_from(fetched.size().unwrap()).unwrap();
        let mut read = vec![0; size];
        let mut at = 0;

        while at < size {
            match fetched.read_at(u64::try_from(at).unwrap(), &mut read[at..]) {
                Ok(taken) => at += taken,
                Err(error) if error.kind() == io::ErrorKind::WouldBlock => {}
                Err(error) => panic!("{error}"),
            }
        }
        read
    }

    struct Gated {
        inner: Cursor<Vec<u8>>,
        gate: mpsc::Receiver<()>,
        opened: bool,
    }

    impl Read for Gated {
        fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
            if !self.opened {
                let _ = self.gate.recv();

                self.opened = true;
            }
            self.inner.read(buf)
        }
    }

    impl Seek for Gated {
        fn seek(&mut self, to: SeekFrom) -> io::Result<u64> {
            self.inner.seek(to)
        }
    }

    struct Breaking {
        left: usize,
    }

    impl Read for Breaking {
        fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
            if self.left == 0 {
                return Err(io::Error::from(io::ErrorKind::ConnectionReset));
            }

            let taken = buf.len().min(self.left);

            buf[..taken].fill(7);
            self.left -= taken;
            Ok(taken)
        }
    }

    impl Seek for Breaking {
        fn seek(&mut self, _to: SeekFrom) -> io::Result<u64> {
            Err(io::Error::from(io::ErrorKind::Unsupported))
        }
    }

    #[test]
    fn a_song_played_in_place_is_opened_once_on_the_first_ask_and_read_from_where_asked() {
        let bytes = bytes_of(3 * 1024 * 1024 + 17);
        let opens = Arc::new(AtomicUsize::new(0));
        let counted = Arc::clone(&opens);
        let held = bytes.clone();

        let fetched = PartyFetched::of(None, None, move || {
            counted.fetch_add(1, Ordering::AcqRel);
            Ok(opened(held, Some(3 * 1024 * 1024 + 17), true))
        });

        thread::sleep(Duration::from_millis(50));

        let opened_before_asked = opens.load(Ordering::Acquire);
        let mut tail = [0; 17];
        let tail_at = 3 * 1024 * 1024;

        let size = fetched.size().unwrap();
        let mut taken = 0;

        while taken == 0 {
            match fetched.read_at(u64::try_from(tail_at).unwrap(), &mut tail) {
                Ok(read) => taken = read,
                Err(error) if error.kind() == io::ErrorKind::WouldBlock => {}
                Err(error) => panic!("{error}"),
            }
        }

        let whole = read_whole(&fetched);

        assert_eq!(opened_before_asked, 0);
        assert_eq!(size, u64::try_from(bytes.len()).unwrap());
        assert_eq!(&tail[..taken], &bytes[tail_at..tail_at + taken]);
        assert_eq!(whole, bytes);
        assert_eq!(fetched.extension().as_deref(), Some("flac"));
        assert_eq!(opens.load(Ordering::Acquire), 1);
    }

    #[test]
    fn a_song_whose_length_is_told_only_once_whole_is_arriving_until_it_has_all_come() {
        let bytes = bytes_of(700_000);
        let (open_the_gate, gate) = mpsc::channel();
        let held = bytes.clone();

        let fetched = PartyFetched::of(Some("m4a".to_owned()), None, move || {
            Ok(PartyOpened {
                reader: Box::new(Gated {
                    inner: Cursor::new(held),
                    gate,
                    opened: false,
                }),
                size: None,
                seekable: false,
                extension: None,
            })
        });

        let arriving = fetched.size().map_err(|error| PartyRefusal::of(&error));

        open_the_gate.send(()).unwrap();

        let deadline = Instant::now() + Duration::from_secs(20);
        let mut size = fetched.size();

        while size.is_err() && Instant::now() < deadline {
            size = fetched.size();
        }

        assert_eq!(arriving, Err(PartyRefusal::Arriving));
        assert_eq!(size.unwrap(), 700_000);
        assert_eq!(read_whole(&fetched), bytes);
        assert_eq!(fetched.extension().as_deref(), Some("m4a"));
    }

    #[test]
    fn a_service_that_will_not_open_a_second_reader_is_refused_as_such() {
        let fetched = PartyFetched::of(None, None, || {
            Err(io::Error::from(io::ErrorKind::PermissionDenied))
        });

        assert_eq!(
            fetched.size().map_err(|error| PartyRefusal::of(&error)),
            Err(PartyRefusal::ServiceRefused)
        );
    }

    #[test]
    fn a_delivery_that_breaks_off_mid_way_is_refused_and_waits_for_nothing() {
        let size = 2 * 1024 * 1024;
        let fetched = PartyFetched::of(None, None, move || {
            Ok(PartyOpened {
                reader: Box::new(Breaking { left: size / 2 }),
                size: Some(u64::try_from(size).unwrap()),
                seekable: false,
                extension: None,
            })
        });

        let began = Instant::now();
        let mut refused = None;

        while refused.is_none() && began.elapsed() < Duration::from_secs(20) {
            let mut block = [0; 16];

            refused = match fetched.read_at(u64::try_from(size - 16).unwrap(), &mut block) {
                Ok(_) => panic!("a range never delivered was read"),
                Err(error) if error.kind() == io::ErrorKind::WouldBlock => None,
                Err(error) => Some(PartyRefusal::of(&error)),
            };
        }

        assert_eq!(refused, Some(PartyRefusal::BrokenOff));
        assert_eq!(
            fetched.size().map_err(|error| PartyRefusal::of(&error)),
            Err(PartyRefusal::BrokenOff)
        );
    }

    #[test]
    fn a_song_past_the_largest_streamed_is_refused_before_a_byte_is_fetched() {
        let fetched = PartyFetched::of(None, None, || {
            Ok(PartyOpened {
                reader: Box::new(Breaking { left: 0 }),
                size: Some(LARGEST_SONG_STREAMED + 1),
                seekable: true,
                extension: None,
            })
        });

        assert_eq!(
            fetched.size().map_err(|error| PartyRefusal::of(&error)),
            Err(PartyRefusal::TooLarge)
        );
    }

    #[test]
    fn a_media_type_names_the_extension_the_guest_hints_its_decoder_with() {
        assert_eq!(
            extension_of_media_type("audio/flac").as_deref(),
            Some("flac")
        );
        assert_eq!(
            extension_of_media_type(" Audio/MPEG; charset=binary").as_deref(),
            Some("mp3")
        );
        assert_eq!(extension_of_media_type("application/json"), None);
    }
}
