use std::{
    io::{Read, Seek, SeekFrom},
    ops::Range,
};

const ID3V2_MAGIC: &[u8; 3] = b"ID3";
const ID3V2_HEADER_BYTES: u64 = 10;
const ID3V2_FOOTER_BYTES: u64 = 10;
const ID3V2_HAS_A_FOOTER: u8 = 0x10;
const ID3V2_FOOTER_MAGIC: &[u8; 3] = b"3DI";
const ID3V1_MAGIC: &[u8; 3] = b"TAG";
pub(crate) const ID3V1_BYTES: u64 = 128;
const ENHANCED_ID3V1_MAGIC: &[u8; 4] = b"TAG+";
const ENHANCED_ID3V1_BYTES: u64 = 227;
const APE_MAGIC: &[u8; 8] = b"APETAGEX";
pub(crate) const APE_FOOTER_BYTES: u64 = 32;
const APE_SIZE_AT: usize = 12;
const APE_FLAGS_AT: usize = 20;
const APE_HAS_A_HEADER: u32 = 1 << 31;
const LYRICS3_MAGIC: &[u8; 9] = b"LYRICS200";
const LYRICS3_SIZE_DIGITS: usize = 6;
const LYRICS3_TRAILER_BYTES: u64 = 15;
const STACKED_TAGS_AT_MOST: usize = 8;
const SYNCSAFE_BITS: u32 = 7;
const SYNCSAFE_CEILING: u8 = 0x80;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum TrailingKind {
    Id3v1,
    EnhancedId3v1,
    Ape,
    Lyrics3,
    FootedId3v2,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct TrailingTag {
    pub(crate) kind: TrailingKind,
    pub(crate) at: Range<u64>,
}

pub fn past_leading_tags<S: Read + Seek + ?Sized>(stream: &mut S, length: u64) -> Option<u64> {
    let mut at = 0_u64;

    for _ in 0..STACKED_TAGS_AT_MOST {
        let Some(header) = read_at::<10, S>(stream, at) else {
            break;
        };
        let Some(size) = id3v2_size(&header, ID3V2_MAGIC) else {
            break;
        };
        let footer = if header[5] & ID3V2_HAS_A_FOOTER != 0 {
            ID3V2_FOOTER_BYTES
        } else {
            0
        };

        let past = at
            .checked_add(ID3V2_HEADER_BYTES)?
            .checked_add(size)?
            .checked_add(footer)?;

        if past > length {
            return None;
        }

        at = past;
    }
    Some(at)
}

pub fn before_trailing_tags<S: Read + Seek + ?Sized>(
    stream: &mut S,
    from: u64,
    length: u64,
) -> Option<u64> {
    let tags = trailing_tags(stream, from, length)?;

    Some(tags.first().map_or(length, |tag| tag.at.start))
}

pub(crate) fn trailing_tags<S: Read + Seek + ?Sized>(
    stream: &mut S,
    from: u64,
    length: u64,
) -> Option<Vec<TrailingTag>> {
    let mut end = length;
    let mut found = Vec::new();

    for _ in 0..STACKED_TAGS_AT_MOST {
        let Some((kind, shed)) = trailing_tag(stream, end) else {
            break;
        };
        let start = end.checked_sub(shed).filter(|start| *start >= from)?;

        found.push(TrailingTag {
            kind,
            at: start..end,
        });
        end = start;
    }

    found.reverse();
    Some(found)
}

fn trailing_tag<S: Read + Seek + ?Sized>(stream: &mut S, end: u64) -> Option<(TrailingKind, u64)> {
    if let Some(at) = end.checked_sub(ENHANCED_ID3V1_BYTES + ID3V1_BYTES)
        && read_at::<4, S>(stream, at).is_some_and(|magic| magic == *ENHANCED_ID3V1_MAGIC)
        && ends_in_id3v1(stream, end)
    {
        return Some((
            TrailingKind::EnhancedId3v1,
            ENHANCED_ID3V1_BYTES + ID3V1_BYTES,
        ));
    }

    if ends_in_id3v1(stream, end) {
        return Some((TrailingKind::Id3v1, ID3V1_BYTES));
    }

    if let Some(at) = end.checked_sub(APE_FOOTER_BYTES)
        && let Some(footer) = read_at::<32, S>(stream, at)
        && footer.starts_with(APE_MAGIC)
    {
        let size = u32::from_le_bytes(footer[APE_SIZE_AT..APE_SIZE_AT + 4].try_into().ok()?);
        let flags = u32::from_le_bytes(footer[APE_FLAGS_AT..APE_FLAGS_AT + 4].try_into().ok()?);
        let header = if flags & APE_HAS_A_HEADER != 0 {
            APE_FOOTER_BYTES
        } else {
            0
        };

        return u64::from(size)
            .checked_add(header)
            .filter(|shed| *shed >= APE_FOOTER_BYTES)
            .map(|shed| (TrailingKind::Ape, shed));
    }

    if let Some(at) = end.checked_sub(LYRICS3_TRAILER_BYTES)
        && let Some(trailer) = read_at::<15, S>(stream, at)
        && trailer.ends_with(LYRICS3_MAGIC)
    {
        let digits = std::str::from_utf8(&trailer[..LYRICS3_SIZE_DIGITS]).ok()?;

        return digits
            .parse::<u64>()
            .ok()?
            .checked_add(LYRICS3_TRAILER_BYTES)
            .map(|shed| (TrailingKind::Lyrics3, shed));
    }

    if let Some(at) = end.checked_sub(ID3V2_FOOTER_BYTES)
        && let Some(footer) = read_at::<10, S>(stream, at)
        && let Some(size) = id3v2_size(&footer, ID3V2_FOOTER_MAGIC)
    {
        return size
            .checked_add(ID3V2_HEADER_BYTES + ID3V2_FOOTER_BYTES)
            .map(|shed| (TrailingKind::FootedId3v2, shed));
    }
    None
}

fn ends_in_id3v1<S: Read + Seek + ?Sized>(stream: &mut S, end: u64) -> bool {
    end.checked_sub(ID3V1_BYTES)
        .and_then(|at| read_at::<3, S>(stream, at))
        .is_some_and(|magic| magic == *ID3V1_MAGIC)
}

fn id3v2_size(header: &[u8; 10], magic: &[u8; 3]) -> Option<u64> {
    let [a, b, c, major, minor, _, sizes @ ..] = *header;

    if [a, b, c] != *magic || major == 0xFF || minor == 0xFF {
        return None;
    }
    sizes.iter().try_fold(0_u64, |size, byte| {
        (*byte < SYNCSAFE_CEILING).then(|| (size << SYNCSAFE_BITS) | u64::from(*byte))
    })
}

fn read_at<const N: usize, S: Read + Seek + ?Sized>(stream: &mut S, at: u64) -> Option<[u8; N]> {
    stream.seek(SeekFrom::Start(at)).ok()?;

    let mut bytes = [0_u8; N];

    stream.read_exact(&mut bytes).ok()?;
    Some(bytes)
}
