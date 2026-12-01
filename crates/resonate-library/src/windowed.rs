use std::io::{self, Read, Seek, SeekFrom};

use resonate_codec::MediaStream;

pub(crate) struct Windowed {
    stream: Box<dyn MediaStream>,
    until: u64,
    at: u64,
}

impl Windowed {
    pub(crate) fn until(mut stream: Box<dyn MediaStream>, until: u64) -> io::Result<Self> {
        let at = stream.seek(SeekFrom::Start(0))?;

        Ok(Self { stream, until, at })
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

#[cfg(test)]
mod tests {
    use std::io::Cursor;

    use resonate_codec::Reading;

    use super::*;

    fn windowed(bytes: &[u8], until: u64) -> Windowed {
        Windowed::until(Box::new(Reading::new(Cursor::new(bytes.to_vec()))), until)
            .expect("a window")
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
        assert!(window.seek(SeekFrom::Current(-20)).is_err());
    }
}
