use std::io::{self, Read, Seek, SeekFrom};

use resonate_codec::{before_trailing_tags, past_leading_tags};
use resonate_core::Frames;

use crate::key::{KEY_BYTES, VaultKey};

const MAGIC: [u8; 4] = *b"fLaC";
const ID3V2_MAGIC: [u8; 3] = *b"ID3";
const BLOCK_HEADER_BYTES: usize = 4;
const LAST_BLOCK: u8 = 0x80;
const BLOCK_KIND: u8 = 0x7f;
const STREAM_INFO_BYTES: usize = 34;
const SAMPLES_PACKED_AT: usize = 10;
const DIGEST_AT: usize = STREAM_INFO_BYTES - KEY_BYTES;
const BLOCKS_AT_MOST: usize = 1_024;
const HEAD_BYTES_AT_MOST: u64 = 64 << 20;

const STREAM_INFO: u8 = 0;
const PADDING: u8 = 1;
const APPLICATION: u8 = 2;
const SEEK_TABLE: u8 = 3;
const VORBIS_COMMENT: u8 = 4;
const CUE_SHEET: u8 = 5;
const PICTURE: u8 = 6;

#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq)]
pub enum BlockKind {
    Padding,
    Application,
    SeekTable,
    VorbisComment,
    CueSheet,
    Picture,
    Reserved(u8),
}

impl BlockKind {
    const fn of(tag: u8) -> Self {
        match tag {
            PADDING => Self::Padding,
            APPLICATION => Self::Application,
            SEEK_TABLE => Self::SeekTable,
            VORBIS_COMMENT => Self::VorbisComment,
            CUE_SHEET => Self::CueSheet,
            PICTURE => Self::Picture,
            other => Self::Reserved(other),
        }
    }

    pub const fn tag(self) -> u8 {
        match self {
            Self::Padding => PADDING,
            Self::Application => APPLICATION,
            Self::SeekTable => SEEK_TABLE,
            Self::VorbisComment => VORBIS_COMMENT,
            Self::CueSheet => CUE_SHEET,
            Self::Picture => PICTURE,
            Self::Reserved(tag) => tag,
        }
    }

    pub const fn names_places_in_the_frames(self) -> bool {
        matches!(self, Self::SeekTable)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HeadBlock {
    pub kind: BlockKind,
    pub body: Vec<u8>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StreamInfo {
    pub rate: u32,
    pub channels: u8,
    pub bits: u8,
    pub frames: Option<Frames>,
    pub digest: Option<VaultKey>,
}

#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq)]
pub enum HeadFault {
    NotAFlac,
    TagBeforeTheStream,
    TagAfterTheStream,
    NoStreamInfo,
    CutShort,
    TooLarge,
    Unread(io::ErrorKind),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FlacHead {
    pub info: StreamInfo,
    pub blocks: Vec<HeadBlock>,
    pub ahead: Vec<u8>,
    pub after: Vec<u8>,
}

impl FlacHead {
    pub fn read<S: Read + Seek + ?Sized>(stream: &mut S) -> Result<Self, HeadFault> {
        let length = stream.seek(SeekFrom::End(0)).map_err(unread)?;
        let stream_at = past_leading_tags(stream, length).ok_or(HeadFault::TagBeforeTheStream)?;

        if stream_at > HEAD_BYTES_AT_MOST {
            return Err(HeadFault::TooLarge);
        }

        stream.seek(SeekFrom::Start(0)).map_err(unread)?;

        let ahead = held_whole(stream, stream_at)?;
        let mut magic = [0_u8; MAGIC.len()];

        stream.read_exact(&mut magic).map_err(unread)?;

        if magic != MAGIC {
            return Err(match ahead.is_empty() && !magic.starts_with(&ID3V2_MAGIC) {
                true => HeadFault::NotAFlac,
                false => HeadFault::TagBeforeTheStream,
            });
        }

        let mut info = None;
        let mut blocks = Vec::new();
        let mut held = ahead.len() as u64;

        loop {
            let mut header = [0_u8; BLOCK_HEADER_BYTES];

            stream.read_exact(&mut header).map_err(unread)?;

            let tag = header[0] & BLOCK_KIND;
            let length = u64::from(u32::from_be_bytes([0, header[1], header[2], header[3]]));

            held += length;

            if held > HEAD_BYTES_AT_MOST {
                return Err(HeadFault::TooLarge);
            }

            let mut body = Vec::new();

            Read::take(&mut *stream, length)
                .read_to_end(&mut body)
                .map_err(unread)?;

            if body.len() as u64 != length {
                return Err(HeadFault::CutShort);
            }

            match (tag, &info) {
                (STREAM_INFO, None) => info = Some(stream_info(&body)?),
                (_, None) => return Err(HeadFault::NoStreamInfo),
                (STREAM_INFO, Some(_)) => return Err(HeadFault::NotAFlac),
                (tag, Some(_)) => blocks.push(HeadBlock {
                    kind: BlockKind::of(tag),
                    body,
                }),
            }

            if blocks.len() > BLOCKS_AT_MOST {
                return Err(HeadFault::TooLarge);
            }

            if header[0] & LAST_BLOCK != 0 {
                break;
            }
        }

        let info = info.ok_or(HeadFault::NoStreamInfo)?;
        let frames_at = stream.stream_position().map_err(unread)?;
        let tags_at =
            before_trailing_tags(stream, frames_at, length).ok_or(HeadFault::TagAfterTheStream)?;

        if held + (length - tags_at) > HEAD_BYTES_AT_MOST {
            return Err(HeadFault::TooLarge);
        }

        stream.seek(SeekFrom::Start(tags_at)).map_err(unread)?;

        let after = held_whole(stream, length - tags_at)?;

        Ok(Self {
            info,
            blocks,
            ahead,
            after,
        })
    }

    pub fn carried(&self) -> Vec<HeadBlock> {
        self.blocks
            .iter()
            .filter(|block| !block.kind.names_places_in_the_frames())
            .cloned()
            .collect()
    }
}

fn unread(error: io::Error) -> HeadFault {
    match error.kind() {
        io::ErrorKind::UnexpectedEof => HeadFault::CutShort,
        kind => HeadFault::Unread(kind),
    }
}

fn stream_info(body: &[u8]) -> Result<StreamInfo, HeadFault> {
    let packed: [u8; 8] = body
        .get(SAMPLES_PACKED_AT..SAMPLES_PACKED_AT + 8)
        .and_then(|packed| packed.try_into().ok())
        .ok_or(HeadFault::NoStreamInfo)?;
    let digest: [u8; KEY_BYTES] = body
        .get(DIGEST_AT..STREAM_INFO_BYTES)
        .and_then(|digest| digest.try_into().ok())
        .ok_or(HeadFault::NoStreamInfo)?;
    let packed = u64::from_be_bytes(packed);
    let frames = packed & ((1 << 36) - 1);

    Ok(StreamInfo {
        rate: (packed >> 44) as u32,
        channels: ((packed >> 41) & 0b111) as u8 + 1,
        bits: ((packed >> 36) & 0b1_1111) as u8 + 1,
        frames: (frames != 0).then_some(Frames(frames)),
        digest: (digest != [0; KEY_BYTES]).then(|| VaultKey::of(digest)),
    })
}

fn held_whole<S: Read + Seek + ?Sized>(stream: &mut S, length: u64) -> Result<Vec<u8>, HeadFault> {
    let mut held = Vec::new();

    Read::take(&mut *stream, length)
        .read_to_end(&mut held)
        .map_err(unread)?;

    if held.len() as u64 != length {
        return Err(HeadFault::CutShort);
    }
    Ok(held)
}

#[cfg(test)]
mod tests {
    use std::io::Cursor;

    use super::*;

    const ID3V2_SIZE_AT: usize = 6;
    const ID3V2_FOOTER: u8 = 0x10;
    const SYNCHSAFE_HIGH_BIT: u8 = 0x80;
    const ID3V1_BYTES: u64 = 128;
    const ID3V1_MAGIC: [u8; 3] = *b"TAG";
    const APE_FOOTER_BYTES: u64 = 32;
    const APE_MAGIC: [u8; 8] = *b"APETAGEX";
    const APE_SIZE_AT: usize = 12;
    const APE_HAS_A_HEADER: u32 = 1 << 31;

    fn block(tag: u8, last: bool, body: &[u8]) -> Vec<u8> {
        let length = (body.len() as u32).to_be_bytes();
        let mut bytes = vec![tag | if last { LAST_BLOCK } else { 0 }];

        bytes.extend_from_slice(&length[1..]);
        bytes.extend_from_slice(body);
        bytes
    }

    fn stream_info_of(rate: u32, channels: u8, bits: u8, frames: u64) -> Vec<u8> {
        let mut body = vec![0_u8; STREAM_INFO_BYTES];
        let packed = (u64::from(rate) << 44)
            | (u64::from(channels - 1) << 41)
            | (u64::from(bits - 1) << 36)
            | frames;

        body[SAMPLES_PACKED_AT..SAMPLES_PACKED_AT + 8].copy_from_slice(&packed.to_be_bytes());
        body[DIGEST_AT] = 7;
        body
    }

    fn ape_tag(header: bool) -> Vec<u8> {
        let items = b"\x05\0\0\0\0\0\0\0Title\0Tides";
        let size = (items.len() as u64 + APE_FOOTER_BYTES) as u32;
        let flags = if header { APE_HAS_A_HEADER } else { 0 };
        let edge = |flags: u32| {
            let mut edge = APE_MAGIC.to_vec();

            edge.extend_from_slice(&2_000_u32.to_le_bytes());
            edge.extend_from_slice(&size.to_le_bytes());
            edge.extend_from_slice(&1_u32.to_le_bytes());
            edge.extend_from_slice(&flags.to_le_bytes());
            edge.extend_from_slice(&[0; 8]);
            edge
        };

        let mut tag = Vec::new();

        if header {
            tag.extend(edge(flags | 1 << 29));
        }

        tag.extend_from_slice(items);
        tag.extend(edge(flags));
        tag
    }

    fn id3v1_tag() -> Vec<u8> {
        let mut tag = ID3V1_MAGIC.to_vec();

        tag.resize(ID3V1_BYTES as usize, b' ');
        tag
    }

    fn id3v2_tag(footer: bool) -> Vec<u8> {
        let frames = b"TIT2\0\0\0\x06\0\0\x03Tides";
        let mut tag = ID3V2_MAGIC.to_vec();

        tag.extend_from_slice(&[4, 0, if footer { ID3V2_FOOTER } else { 0 }]);
        tag.extend_from_slice(&[0, 0, 0, frames.len() as u8]);
        tag.extend_from_slice(frames);

        if footer {
            tag.extend_from_slice(b"3DI\x04\0\x10");
            tag.extend_from_slice(&[0, 0, 0, frames.len() as u8]);
        }
        tag
    }

    fn stream(after_the_audio: &[u8]) -> Vec<u8> {
        let mut file = MAGIC.to_vec();

        file.extend(block(
            STREAM_INFO,
            false,
            &stream_info_of(96_000, 2, 24, 1_234),
        ));
        file.extend(block(SEEK_TABLE, false, &[0; 18]));
        file.extend(block(VORBIS_COMMENT, false, b"comments"));
        file.extend(block(PADDING, true, &[0; 4]));
        file.extend_from_slice(&[0xff, 0xf8, 0, 0]);
        file.extend_from_slice(after_the_audio);
        file
    }

    #[test]
    fn a_head_names_its_stream_and_every_block_after_it() {
        let head = FlacHead::read(&mut Cursor::new(stream(&[]))).expect("a head");

        assert_eq!(head.info.rate, 96_000);
        assert_eq!(head.info.channels, 2);
        assert_eq!(head.info.bits, 24);
        assert_eq!(head.info.frames, Some(Frames(1_234)));
        assert!(head.info.digest.is_some());
        assert_eq!(
            head.blocks
                .iter()
                .map(|block| block.kind)
                .collect::<Vec<_>>(),
            vec![
                BlockKind::SeekTable,
                BlockKind::VorbisComment,
                BlockKind::Padding
            ]
        );
        assert_eq!(
            head.carried()
                .iter()
                .map(|block| block.kind)
                .collect::<Vec<_>>(),
            vec![BlockKind::VorbisComment, BlockKind::Padding]
        );
        assert!(head.ahead.is_empty());
        assert!(head.after.is_empty());
    }

    #[test]
    fn the_tags_after_the_audio_are_held_whole_however_they_are_stacked() {
        let ape = ape_tag(false);
        let headed = ape_tag(true);
        let id3v1 = id3v1_tag();

        let both = [headed.clone(), id3v1.clone()].concat();

        for tags in [ape, headed, id3v1, both] {
            let head = FlacHead::read(&mut Cursor::new(stream(&tags))).expect("a head");

            assert_eq!(head.after, tags);
            assert!(head.ahead.is_empty());
        }
    }

    #[test]
    fn a_tag_before_the_stream_is_held_whole_with_its_footer() {
        for footer in [false, true] {
            let tag = id3v2_tag(footer);
            let file = [tag.clone(), stream(&id3v1_tag())].concat();

            let head = FlacHead::read(&mut Cursor::new(file)).expect("a head");

            assert_eq!(head.ahead, tag);
            assert_eq!(head.after, id3v1_tag());
            assert_eq!(head.info.rate, 96_000);
            assert_eq!(head.blocks.len(), 3);
        }
    }

    #[test]
    fn a_file_that_opens_on_a_tag_or_ends_short_is_no_head_to_carry() {
        let tagged = [id3v2_tag(false), b"RIFF....".to_vec()].concat();
        let mut unsynchsafe = id3v2_tag(false);

        unsynchsafe[ID3V2_SIZE_AT] = SYNCHSAFE_HIGH_BIT;

        let mut cut = MAGIC.to_vec();

        cut.extend(block(STREAM_INFO, true, &stream_info_of(44_100, 2, 16, 9)));
        cut.truncate(cut.len() - 3);

        let mut overlong = ape_tag(false);

        let size_at = overlong.len() - APE_FOOTER_BYTES as usize + APE_SIZE_AT;

        overlong[size_at..size_at + 4].copy_from_slice(&u32::MAX.to_le_bytes());

        assert_eq!(
            FlacHead::read(&mut Cursor::new(tagged)),
            Err(HeadFault::TagBeforeTheStream)
        );
        assert_eq!(
            FlacHead::read(&mut Cursor::new([unsynchsafe, stream(&[])].concat())),
            Err(HeadFault::TagBeforeTheStream)
        );
        assert_eq!(
            FlacHead::read(&mut Cursor::new(stream(&overlong))),
            Err(HeadFault::TagAfterTheStream)
        );
        assert_eq!(
            FlacHead::read(&mut Cursor::new(cut)),
            Err(HeadFault::CutShort)
        );
        assert_eq!(
            FlacHead::read(&mut Cursor::new(b"RIFF....".to_vec())),
            Err(HeadFault::NotAFlac)
        );
        assert_eq!(
            FlacHead::read(&mut Cursor::new(b"fLa".to_vec())),
            Err(HeadFault::CutShort)
        );
    }
}
