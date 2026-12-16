use std::io::{self, Read, Seek, SeekFrom};

use symphonia::{
    core::{
        io::{MediaSource, MediaSourceStream, MediaSourceStreamOptions},
        meta::{MetadataLog, MetadataOptions, MetadataReader, MetadataRevision},
    },
    default::meta::{ApeReader, Id3v1Reader},
};

use crate::{
    around::{self, APE_FOOTER_BYTES, ID3V1_BYTES, TrailingKind, TrailingTag},
    source::MediaStream,
};

const TAIL_HELD: u64 = 512;

pub(crate) struct Windowed {
    stream: Box<dyn MediaStream>,
    until: u64,
    at: u64,
}

impl Windowed {
    const fn until(stream: Box<dyn MediaStream>, until: u64, at: u64) -> Self {
        Self { stream, until, at }
    }
}

impl Read for Windowed {
    fn read(&mut self, into: &mut [u8]) -> io::Result<usize> {
        let left = self.until.saturating_sub(self.at);
        let room = into.len().min(usize::try_from(left).unwrap_or(usize::MAX));

        if room == 0 {
            return Ok(0);
        }

        let read = self.stream.read(&mut into[..room])?;

        self.at += read as u64;
        Ok(read)
    }
}

impl Seek for Windowed {
    fn seek(&mut self, to: SeekFrom) -> io::Result<u64> {
        let target = match to {
            SeekFrom::Start(at) => Some(at),
            SeekFrom::End(by) => self.until.checked_add_signed(by),
            SeekFrom::Current(by) => self.at.checked_add_signed(by),
        }
        .ok_or_else(|| io::Error::from(io::ErrorKind::InvalidInput))?;

        self.at = self.stream.seek(SeekFrom::Start(target))?;
        Ok(self.at)
    }
}

impl MediaStream for Windowed {
    fn is_seekable(&self) -> bool {
        self.stream.is_seekable()
    }

    fn byte_len(&self) -> Option<u64> {
        Some(self.until)
    }
}

pub(crate) struct Bounded {
    pub(crate) bytes: Box<dyn MediaStream>,
    pub(crate) read_after: Option<MetadataLog>,
}

impl Bounded {
    pub(crate) const fn whole(bytes: Box<dyn MediaStream>) -> Self {
        Self {
            bytes,
            read_after: None,
        }
    }
}

pub(crate) fn a_flac_ended_before_its_tags(
    mut bytes: Box<dyn MediaStream>,
    frames_at: Option<u64>,
) -> Bounded {
    let Some(frames_at) = frames_at else {
        return Bounded::whole(bytes);
    };
    let Ok(origin) = bytes.stream_position() else {
        return Bounded::whole(bytes);
    };

    let tags = tags_after(bytes.as_mut(), frames_at);
    let read_after = tags
        .as_deref()
        .map(|tags| metadata_of(bytes.as_mut(), tags));

    if bytes.seek(SeekFrom::Start(origin)).is_err() {
        tracing::debug!("measuring the tags after a FLAC could not restore the stream position");
        return Bounded::whole(bytes);
    }

    let Some(until) = tags.and_then(|tags| tags.first().map(|tag| tag.at.start)) else {
        return Bounded::whole(bytes);
    };

    Bounded {
        bytes: Box::new(Windowed::until(bytes, until, origin)),
        read_after,
    }
}

fn tags_after(stream: &mut dyn MediaStream, frames_at: u64) -> Option<Vec<TrailingTag>> {
    let length = stream.seek(SeekFrom::End(0)).ok()?;
    let mut tail = Tail::of(stream, length).ok()?;

    around::trailing_tags(&mut tail, frames_at, length).filter(|tags| !tags.is_empty())
}

struct Tail<'a> {
    stream: &'a mut dyn MediaStream,
    held: Vec<u8>,
    from: u64,
    length: u64,
    at: u64,
}

impl<'a> Tail<'a> {
    fn of(stream: &'a mut dyn MediaStream, length: u64) -> io::Result<Self> {
        let from = length.saturating_sub(TAIL_HELD);
        let mut held = Vec::new();

        stream.seek(SeekFrom::Start(from))?;
        Read::take(&mut *stream, length - from).read_to_end(&mut held)?;
        Ok(Self {
            stream,
            held,
            from,
            length,
            at: from,
        })
    }

    fn held_from(&self, at: u64) -> Option<&[u8]> {
        let into = usize::try_from(at.checked_sub(self.from)?).ok()?;

        self.held.get(into..).filter(|held| !held.is_empty())
    }
}

impl Read for Tail<'_> {
    fn read(&mut self, into: &mut [u8]) -> io::Result<usize> {
        let read = match self.held_from(self.at) {
            Some(held) => {
                let taking = held.len().min(into.len());

                into[..taking].copy_from_slice(&held[..taking]);
                taking
            }

            None => {
                self.stream.seek(SeekFrom::Start(self.at))?;
                self.stream.read(into)?
            }
        };

        self.at += read as u64;
        Ok(read)
    }
}

impl Seek for Tail<'_> {
    fn seek(&mut self, to: SeekFrom) -> io::Result<u64> {
        self.at = match to {
            SeekFrom::Start(at) => Some(at),
            SeekFrom::End(by) => self.length.checked_add_signed(by),
            SeekFrom::Current(by) => self.at.checked_add_signed(by),
        }
        .ok_or_else(|| io::Error::from(io::ErrorKind::InvalidInput))?;
        Ok(self.at)
    }
}

fn metadata_of(stream: &mut dyn MediaStream, tags: &[TrailingTag]) -> MetadataLog {
    let mut log = MetadataLog::default();

    for revision in tags.iter().filter_map(|tag| revision_of(stream, tag)) {
        log.push(revision);
    }
    log
}

#[derive(Clone, Copy, Debug)]
enum ReadsAs {
    Id3v1,
    Ape,
}

fn revision_of(stream: &mut dyn MediaStream, tag: &TrailingTag) -> Option<MetadataRevision> {
    let (reads_as, at) = match tag.kind {
        TrailingKind::Id3v1 | TrailingKind::EnhancedId3v1 => {
            (ReadsAs::Id3v1, tag.at.end - ID3V1_BYTES)
        }

        TrailingKind::Ape => (ReadsAs::Ape, tag.at.end - APE_FOOTER_BYTES),
        TrailingKind::Lyrics3 | TrailingKind::FootedId3v2 => return None,
    };
    let mut lent =
        MediaSourceStream::new(Box::new(Lent(stream)), MediaSourceStreamOptions::default());

    lent.seek(SeekFrom::Start(at)).ok()?;

    let options = MetadataOptions::default();
    let mut reader: Box<dyn MetadataReader + '_> = match reads_as {
        ReadsAs::Id3v1 => Box::new(Id3v1Reader::try_new(lent, options).ok()?),
        ReadsAs::Ape => Box::new(ApeReader::try_new(lent, options).ok()?),
    };

    match reader.read_all() {
        Ok(read) => Some(read.revision),

        Err(error) => {
            tracing::debug!(%error, ?reads_as, "a tag after a FLAC's frames would not read");
            None
        }
    }
}

struct Lent<'a>(&'a mut dyn MediaStream);

impl Read for Lent<'_> {
    fn read(&mut self, into: &mut [u8]) -> io::Result<usize> {
        self.0.read(into)
    }
}

impl Seek for Lent<'_> {
    fn seek(&mut self, to: SeekFrom) -> io::Result<u64> {
        self.0.seek(to)
    }
}

impl MediaSource for Lent<'_> {
    fn is_seekable(&self) -> bool {
        self.0.is_seekable()
    }

    fn byte_len(&self) -> Option<u64> {
        self.0.byte_len()
    }
}

#[cfg(test)]
mod tests {
    use std::{
        io::Cursor,
        sync::{
            Arc,
            atomic::{AtomicU64, Ordering},
        },
    };

    use super::*;
    use crate::source::Reading;

    fn windowed(bytes: &[u8], until: u64) -> Windowed {
        Windowed::until(
            Box::new(Reading::new(Cursor::new(bytes.to_vec()))),
            until,
            0,
        )
    }

    #[test]
    fn a_window_reads_and_seeks_as_though_the_stream_ended_where_it_does() {
        let mut window = windowed(b"the sound then a tag", 9);
        let mut read = Vec::new();

        window.read_to_end(&mut read).expect("a read");

        let end = window.seek(SeekFrom::End(-5)).expect("a seek from the end");
        let mut tail = Vec::new();

        window.read_to_end(&mut tail).expect("a read");

        assert_eq!(read, b"the sound");
        assert_eq!(end, 4);
        assert_eq!(tail, b"sound");
        assert_eq!(window.byte_len(), Some(9));
        assert!(window.seek(SeekFrom::Current(-20)).is_err());
    }

    fn id3v1(title: &[u8]) -> Vec<u8> {
        let mut tag = b"TAG".to_vec();

        tag.extend_from_slice(title);
        tag.resize(ID3V1_BYTES as usize, 0);
        tag
    }

    fn ape(title: &[u8]) -> Vec<u8> {
        let mut items = (title.len() as u32).to_le_bytes().to_vec();

        items.extend_from_slice(&0_u32.to_le_bytes());
        items.extend_from_slice(b"Title\0");
        items.extend_from_slice(title);

        let mut footer = b"APETAGEX".to_vec();

        footer.extend_from_slice(&2_000_u32.to_le_bytes());
        footer.extend_from_slice(&(items.len() as u32 + APE_FOOTER_BYTES as u32).to_le_bytes());
        footer.extend_from_slice(&1_u32.to_le_bytes());
        footer.extend_from_slice(&0_u32.to_le_bytes());
        footer.extend_from_slice(&[0; 8]);
        [items, footer].concat()
    }

    fn titles_in(mut log: MetadataLog) -> Vec<String> {
        let mut metadata = log.metadata();
        let mut revisions = Vec::new();

        while let Some(revision) = metadata.pop() {
            revisions.push(revision);
        }

        revisions.extend(metadata.current().cloned());
        revisions
            .iter()
            .flat_map(|revision| revision.media.tags.iter())
            .filter(|tag| tag.raw.key.eq_ignore_ascii_case("title"))
            .map(|tag| tag.raw.value.to_string())
            .collect()
    }

    #[test]
    fn a_flac_is_ended_before_its_tags_and_they_are_read_in_the_order_they_stand() {
        let head = b"fLaC\x80\x00\x00\x00".to_vec();
        let frames = b"\xFF\xF8 the frames".to_vec();

        let file = [
            head.clone(),
            frames.clone(),
            ape(b"Tides"),
            id3v1(b"Lantern"),
        ]
        .concat();
        let ended = (head.len() + frames.len()) as u64;

        let mut bounded = a_flac_ended_before_its_tags(
            Box::new(Reading::new(Cursor::new(file))),
            Some(head.len() as u64),
        );
        let mut read = Vec::new();

        bounded.bytes.read_to_end(&mut read).expect("a read");

        assert_eq!(bounded.bytes.byte_len(), Some(ended));
        assert_eq!(read, [head, frames].concat());
        assert_eq!(
            titles_in(bounded.read_after.expect("the tags after the frames")),
            vec!["Tides".to_owned(), "Lantern".to_owned()]
        );
    }

    struct Counted {
        inner: Cursor<Vec<u8>>,
        read: Arc<AtomicU64>,
    }

    impl Read for Counted {
        fn read(&mut self, into: &mut [u8]) -> io::Result<usize> {
            let read = self.inner.read(into)?;

            self.read.fetch_add(read as u64, Ordering::Relaxed);
            Ok(read)
        }
    }

    impl Seek for Counted {
        fn seek(&mut self, to: SeekFrom) -> io::Result<u64> {
            self.inner.seek(to)
        }
    }

    impl MediaStream for Counted {
        fn is_seekable(&self) -> bool {
            true
        }

        fn byte_len(&self) -> Option<u64> {
            Some(self.inner.get_ref().len() as u64)
        }
    }

    #[test]
    fn a_flac_with_nothing_after_its_frames_costs_one_read_of_its_tail() {
        let mut file = b"fLaC\x80\x00\x00\x00".to_vec();

        file.resize(64 << 10, 0x5A);

        let read = Arc::new(AtomicU64::new(0));
        let counted = Counted {
            inner: Cursor::new(file),
            read: Arc::clone(&read),
        };

        let bounded = a_flac_ended_before_its_tags(Box::new(counted), Some(8));

        assert!(bounded.read_after.is_none());
        assert_eq!(read.load(Ordering::Relaxed), TAIL_HELD);
    }

    #[test]
    fn a_stream_with_nothing_after_its_frames_or_no_flac_is_left_whole() {
        let plain = b"fLaC\x80\x00\x00\x00\xFF\xF8 the frames".to_vec();
        let length = plain.len() as u64;

        let flac =
            a_flac_ended_before_its_tags(Box::new(Reading::new(Cursor::new(plain))), Some(8));
        let other = a_flac_ended_before_its_tags(
            Box::new(Reading::new(Cursor::new(id3v1(b"Lantern")))),
            None,
        );

        assert_eq!(flac.bytes.byte_len(), Some(length));
        assert!(flac.read_after.is_none());
        assert_eq!(other.bytes.byte_len(), Some(ID3V1_BYTES));
        assert!(other.read_after.is_none());
    }
}
