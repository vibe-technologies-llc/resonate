use std::io::{Read, Seek, SeekFrom};

use resonate_core::Frames;

use crate::{
    TagSet,
    cue::{CueFile, CueStart, CueTrack, CueTrackKind},
    prescan::{past_id3, read_exact},
};

const MAGIC: [u8; 4] = *b"fLaC";
const BLOCK_HEADER_BYTES: usize = 4;
const LAST_BLOCK: u8 = 0x80;
const BLOCK_KIND: u8 = 0x7F;
const CUESHEET: u8 = 5;
const VORBIS_COMMENT: u8 = 4;
const MAX_COMMENT_BYTES: u64 = 1 << 20;
const MOST_COMMENTS: usize = 4_096;
const CHAPTER_COMMENT: &str = "CHAPTER";

const MAX_BLOCKS: usize = 1_024;
const STACKED_ID3_AT_MOST: usize = 8;
const MAX_CUESHEET_BYTES: u64 = 1 << 20;

const CATALOG_BYTES: usize = 128;
const LEAD_IN_BYTES: usize = 8;
const IS_CD_DA_AT: usize = CATALOG_BYTES + LEAD_IN_BYTES;
const IS_CD_DA: u8 = 0x80;
const RESERVED_BYTES: usize = 259;
const TRACK_COUNT_AT: usize = IS_CD_DA_AT + RESERVED_BYTES;
const SHEET_HEADER_BYTES: usize = TRACK_COUNT_AT + 1;

const TRACK_BYTES: usize = 36;
const TRACK_NUMBER_AT: usize = 8;
const ISRC_AT: usize = TRACK_NUMBER_AT + 1;
const TRACK_FLAGS_AT: usize = 21;
const NOT_AUDIO: u8 = 0x80;
const TRACK_INDEX_COUNT_AT: usize = 35;

const INDEX_BYTES: usize = 12;
const INDEX_NUMBER_AT: usize = 8;
const LEAD_IN_INDEX: u8 = 0;
const FIRST_INDEX: u8 = 1;

const CD_DA_LEAD_OUT: u8 = 170;
const LEAD_OUT: u8 = 255;

const FRAME_SYNC: u8 = 0xFF;
const FRAME_SYNC_TAIL: u8 = 0xF8;
const FRAME_SYNC_TAIL_MASK: u8 = 0xFE;
const BLOCK_SIZE_SHIFT: u32 = 4;
const CODED_NUMBER_AT: usize = 4;
const LONGEST_CODED_NUMBER: u32 = 7;
const SHORTEST_BLOCK: u64 = 192;
const SMALL_BLOCK_UNIT: u64 = 576;
const LARGE_BLOCK_UNIT: u64 = 256;
pub(crate) const FRAME_HEADER_BYTES_AT_MOST: usize = 16;

#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Flac {
    pub(crate) cue: Option<CueFile>,
    pub(crate) chapters: Vec<(String, String)>,
    pub(crate) frames_at: Option<u64>,
}

pub(crate) fn samples_in_a_frame(header: &[u8]) -> Option<u64> {
    let [sync, tail, sizing, ..] = *header else {
        return None;
    };

    if sync != FRAME_SYNC || tail & FRAME_SYNC_TAIL_MASK != FRAME_SYNC_TAIL {
        return None;
    }

    let code = sizing >> BLOCK_SIZE_SHIFT;
    let spelled_at = || {
        let lead = *header.get(CODED_NUMBER_AT)?;
        let width = match lead.leading_ones() {
            0 => 1,
            1 => return None,
            width if width <= LONGEST_CODED_NUMBER => width,
            _ => return None,
        };
        CODED_NUMBER_AT.checked_add(usize::try_from(width).ok()?)
    };
    match code {
        0 => None,
        1 => Some(SHORTEST_BLOCK),
        2..=5 => Some(SMALL_BLOCK_UNIT << (code - 2)),

        6 => {
            let at = spelled_at()?;
            Some(u64::from(*header.get(at)?) + 1)
        }

        7 => {
            let at = spelled_at()?;
            let spelled = header.get(at..at.checked_add(2)?)?;
            Some(u64::from(u16::from_be_bytes(spelled.try_into().ok()?)) + 1)
        }

        _ => Some(LARGE_BLOCK_UNIT << (code - 8)),
    }
}

pub(crate) fn read<S: Read + Seek + ?Sized>(source: &mut S) -> Flac {
    let Ok(origin) = source.stream_position() else {
        return Flac::default();
    };
    let found = scan(source).unwrap_or_default();

    if source.seek(SeekFrom::Start(origin)).is_err() {
        tracing::debug!("a FLAC metadata block scan could not restore the stream position");
    }
    found
}

fn past_every_id3<S: Read + Seek + ?Sized>(source: &mut S) -> Option<u64> {
    let mut at = source.stream_position().ok()?;

    for _ in 0..STACKED_ID3_AT_MOST {
        source.seek(SeekFrom::Start(at)).ok()?;

        let past = past_id3(source)?;

        if past == at {
            break;
        }

        at = past;
    }
    Some(at)
}

fn scan<S: Read + Seek + ?Sized>(source: &mut S) -> Option<Flac> {
    let start = past_every_id3(source)?;

    source.seek(SeekFrom::Start(start)).ok()?;

    if read_exact::<4, S>(source)? != MAGIC {
        return None;
    }

    let mut found = Flac::default();

    for _ in 0..MAX_BLOCKS {
        let Some(header) = read_exact::<BLOCK_HEADER_BYTES, S>(source) else {
            break;
        };
        let declared = declared_bytes(&header);
        let Ok(body) = source.stream_position() else {
            break;
        };

        if kind(&header) == CUESHEET && found.cue.is_none() && declared <= MAX_CUESHEET_BYTES {
            found.cue = read_cuesheet(source, declared);
        }

        if kind(&header) == VORBIS_COMMENT && declared <= MAX_COMMENT_BYTES {
            found.chapters = chapter_comments(source, declared).unwrap_or_default();
        }

        let Some(next) = body.checked_add(declared) else {
            break;
        };

        if source.seek(SeekFrom::Start(next)).is_err() {
            break;
        }

        if is_last(&header) {
            found.frames_at = Some(next);
            break;
        }
    }

    Some(found)
}

fn chapter_comments<S: Read + ?Sized>(
    source: &mut S,
    declared: u64,
) -> Option<Vec<(String, String)>> {
    let mut block = Vec::new();

    source.take(declared).read_to_end(&mut block).ok()?;

    let mut at = 0;

    next_field(&block, &mut at)?;

    let count = next_count(&block, &mut at)?;

    let mut chapters = Vec::new();

    for _ in 0..count.min(MOST_COMMENTS) {
        let comment = next_field(&block, &mut at)?;
        let Some((key, value)) = str::from_utf8(comment)
            .ok()
            .and_then(|held| held.split_once('='))
        else {
            continue;
        };
        let lead = key.get(..CHAPTER_COMMENT.len());

        if lead.is_some_and(|lead| lead.eq_ignore_ascii_case(CHAPTER_COMMENT)) {
            chapters.push((key.to_ascii_uppercase(), value.to_owned()));
        }
    }
    Some(chapters)
}

fn next_count(block: &[u8], at: &mut usize) -> Option<usize> {
    let count = u32::from_le_bytes(block.get(*at..*at + 4)?.try_into().ok()?);

    *at += 4;
    usize::try_from(count).ok()
}

fn next_field<'b>(block: &'b [u8], at: &mut usize) -> Option<&'b [u8]> {
    let length = next_count(block, at)?;
    let field = block.get(*at..at.checked_add(length)?)?;

    *at += length;
    Some(field)
}

const fn kind(header: &[u8; BLOCK_HEADER_BYTES]) -> u8 {
    header[0] & BLOCK_KIND
}

const fn is_last(header: &[u8; BLOCK_HEADER_BYTES]) -> bool {
    header[0] & LAST_BLOCK != 0
}

fn declared_bytes(header: &[u8; BLOCK_HEADER_BYTES]) -> u64 {
    u64::from(u32::from_be_bytes([0, header[1], header[2], header[3]]))
}

fn read_cuesheet<S: Read + ?Sized>(source: &mut S, declared: u64) -> Option<CueFile> {
    let mut block = Vec::new();

    if source.take(declared).read_to_end(&mut block).is_err() {
        return None;
    }

    let lead_out = match block.get(IS_CD_DA_AT)? & IS_CD_DA != 0 {
        true => CD_DA_LEAD_OUT,
        false => LEAD_OUT,
    };
    let count = usize::from(*block.get(TRACK_COUNT_AT)?);
    let catalog = written_text(block.get(..CATALOG_BYTES)?);

    let mut tracks = Vec::with_capacity(count.min(block.len() / TRACK_BYTES));
    let mut at = SHEET_HEADER_BYTES;

    for _ in 0..count {
        let record = block.get(at..at.checked_add(TRACK_BYTES)?)?;
        let indexes = usize::from(record[TRACK_INDEX_COUNT_AT]);
        let past = at
            .checked_add(TRACK_BYTES)?
            .checked_add(indexes.checked_mul(INDEX_BYTES)?)?;
        let points = block.get(at + TRACK_BYTES..past)?;

        let mut track = cue_track(record, points, lead_out);

        track.tags.barcode.clone_from(&catalog);
        tracks.push(track);
        at = past;
    }

    let mut cut = CueFile {
        named: String::new(),
        tracks,
    };

    cut.heard_from_the_head();
    Some(cut)
}

fn cue_track(record: &[u8], points: &[u8], lead_out: u8) -> CueTrack {
    let number = record[TRACK_NUMBER_AT];
    let offset = eight_bytes(record);
    let kind = match record[TRACK_FLAGS_AT] & NOT_AUDIO != 0 || number == lead_out {
        true => CueTrackKind::Data,
        false => CueTrackKind::Audio,
    };

    let start = offset.saturating_add(index_at(points, FIRST_INDEX).unwrap_or(0));
    let lead_in = index_at(points, LEAD_IN_INDEX)
        .map(|at| offset.saturating_add(at))
        .filter(|lead_in| *lead_in < start);

    CueTrack {
        number: u32::from(number),
        kind,
        start: CueStart::Sampled(Frames(start)),
        lead_in: lead_in.map(|at| CueStart::Sampled(Frames(at))),
        tags: TagSet {
            isrc: written_text(&record[ISRC_AT..TRACK_FLAGS_AT]),
            ..TagSet::default()
        },
    }
}

fn written_text(field: &[u8]) -> Option<String> {
    let held = field.split(|byte| *byte == 0).next().unwrap_or_default();
    let text = std::str::from_utf8(held).ok()?.trim();
    (!text.is_empty() && text.bytes().all(|byte| byte.is_ascii_graphic())).then(|| text.to_owned())
}

fn index_at(points: &[u8], number: u8) -> Option<u64> {
    points
        .as_chunks::<INDEX_BYTES>()
        .0
        .iter()
        .find(|point| point[INDEX_NUMBER_AT] == number)
        .map(|point| eight_bytes(point))
}

fn eight_bytes(from: &[u8]) -> u64 {
    let mut held = [0_u8; 8];

    held.copy_from_slice(&from[..8]);
    u64::from_be_bytes(held)
}

#[cfg(test)]
mod tests {
    use std::io::Cursor;

    use resonate_core::{FrameSpan, SampleRate};

    use super::*;

    const STREAMINFO: u8 = 0;
    const PADDING: u8 = 1;

    fn frame_header(sizing: u8, coded_number: &[u8], spelled: &[u8]) -> Vec<u8> {
        let mut header = vec![
            FRAME_SYNC,
            FRAME_SYNC_TAIL,
            sizing << BLOCK_SIZE_SHIFT | 0x9,
            0x18,
        ];

        header.extend_from_slice(coded_number);
        header.extend_from_slice(spelled);
        header.push(0xAB);
        header
    }

    #[test]
    fn a_frame_says_how_many_samples_it_holds_by_its_block_size_code() {
        assert_eq!(samples_in_a_frame(&frame_header(1, &[0], &[])), Some(192));
        assert_eq!(samples_in_a_frame(&frame_header(3, &[7], &[])), Some(1_152));
        assert_eq!(
            samples_in_a_frame(&frame_header(12, &[7], &[])),
            Some(4_096)
        );
        assert_eq!(
            samples_in_a_frame(&frame_header(15, &[7], &[])),
            Some(32_768)
        );
    }

    #[test]
    fn a_block_size_spelled_after_the_frame_number_is_read_past_it_however_wide_it_is() {
        let one_byte_number = [0x05];
        let three_byte_number = [0xE1, 0x80, 0x80];

        assert_eq!(
            samples_in_a_frame(&frame_header(6, &one_byte_number, &[99])),
            Some(100)
        );
        assert_eq!(
            samples_in_a_frame(&frame_header(7, &three_byte_number, &[0x0A, 0xBF])),
            Some(2_752)
        );
    }

    #[test]
    fn a_header_that_is_not_a_frame_or_is_cut_short_says_nothing() {
        let continuation_lead = [0x80];

        assert_eq!(samples_in_a_frame(&[0xFF, 0xF0, 0x19, 0x18, 0]), None);
        assert_eq!(samples_in_a_frame(&frame_header(0, &[0], &[])), None);
        assert_eq!(
            samples_in_a_frame(&frame_header(7, &[0], &[0x0A])[..6]),
            None
        );
        assert_eq!(
            samples_in_a_frame(&frame_header(6, &continuation_lead, &[99])),
            None
        );
        assert_eq!(samples_in_a_frame(&[FRAME_SYNC, FRAME_SYNC_TAIL]), None);
    }

    fn block(into: &mut Vec<u8>, kind: u8, payload: &[u8], last: bool) {
        let head = kind | if last { LAST_BLOCK } else { 0 };

        into.push(head);
        into.extend_from_slice(&(payload.len() as u32).to_be_bytes()[1..]);
        into.extend_from_slice(payload);
    }

    fn flac(blocks: &[(u8, Vec<u8>)]) -> Vec<u8> {
        let mut file = MAGIC.to_vec();

        for (at, (kind, payload)) in blocks.iter().enumerate() {
            block(&mut file, *kind, payload, at + 1 == blocks.len());
        }
        file
    }

    struct Point {
        offset: u64,
        number: u8,
    }

    struct Track {
        offset: u64,
        number: u8,
        isrc: &'static str,
        audio: bool,
        points: Vec<Point>,
    }

    impl Track {
        fn audio(number: u8, offset: u64) -> Self {
            Self {
                offset,
                number,
                isrc: "",
                audio: true,
                points: vec![Point {
                    offset: 0,
                    number: FIRST_INDEX,
                }],
            }
        }

        fn lead_out(offset: u64) -> Self {
            Self {
                offset,
                number: CD_DA_LEAD_OUT,
                isrc: "",
                audio: true,
                points: Vec::new(),
            }
        }

        fn written(&self, into: &mut Vec<u8>) {
            into.extend_from_slice(&self.offset.to_be_bytes());
            into.push(self.number);

            let mut isrc = [0; 12];

            isrc[..self.isrc.len()].copy_from_slice(self.isrc.as_bytes());
            into.extend_from_slice(&isrc);
            into.push(if self.audio { 0 } else { NOT_AUDIO });
            into.extend_from_slice(&[0; 13]);
            into.push(self.points.len() as u8);

            for point in &self.points {
                into.extend_from_slice(&point.offset.to_be_bytes());
                into.push(point.number);
                into.extend_from_slice(&[0; 3]);
            }
        }
    }

    fn cuesheet(tracks: &[Track], declared: Option<u8>) -> Vec<u8> {
        let mut payload = vec![0_u8; SHEET_HEADER_BYTES];

        payload[IS_CD_DA_AT] = IS_CD_DA;
        payload[TRACK_COUNT_AT] = declared.unwrap_or(tracks.len() as u8);

        for track in tracks {
            track.written(&mut payload);
        }
        payload
    }

    fn low_tide() -> Vec<Track> {
        vec![
            Track::audio(1, 0),
            Track::audio(2, 15_773_100),
            Track::audio(3, 56_007_000),
            Track::lead_out(100_000_000),
        ]
    }

    fn found(file: Vec<u8>) -> Flac {
        read(&mut Cursor::new(file))
    }

    #[test]
    fn a_sheet_a_ripper_embedded_names_every_track_at_the_sample_it_starts_on() {
        let file = flac(&[
            (STREAMINFO, vec![0; 34]),
            (CUESHEET, cuesheet(&low_tide(), None)),
            (PADDING, vec![0; 64]),
        ]);

        let cut = found(file).cue.expect("an embedded sheet");

        assert_eq!(cut.tracks.len(), 4);
        assert_eq!(cut.audio_tracks().count(), 3);
        assert_eq!(
            cut.tracks
                .iter()
                .map(|track| track.start)
                .collect::<Vec<_>>(),
            vec![
                CueStart::Sampled(Frames::ZERO),
                CueStart::Sampled(Frames(15_773_100)),
                CueStart::Sampled(Frames(56_007_000)),
                CueStart::Sampled(Frames(100_000_000)),
            ]
        );
        assert_eq!(cut.tracks[3].kind, CueTrackKind::Data);
        assert_eq!(cut.tracks[0].tags, TagSet::default());
    }

    #[test]
    fn a_track_whose_music_starts_after_its_pregap_begins_at_the_first_index() {
        let mut tracks = low_tide();

        tracks[1].points.insert(
            0,
            Point {
                offset: 0,
                number: 0,
            },
        );
        tracks[1].points[1].offset = 88_200;

        let cut = found(flac(&[(CUESHEET, cuesheet(&tracks, None))]))
            .cue
            .expect("an embedded sheet");

        assert_eq!(
            cut.tracks[1].start,
            CueStart::Sampled(Frames(15_773_100 + 88_200))
        );
        assert_eq!(
            cut.tracks[1].lead_in,
            Some(CueStart::Sampled(Frames(15_773_100)))
        );
        assert_eq!(
            cut.span_of(0, SampleRate::HZ_44100, None)
                .and_then(FrameSpan::end),
            Some(Frames(15_773_100)),
            "the pregap was left as the tail of the track before"
        );
        assert_eq!(
            cut.span_of(1, SampleRate::HZ_44100, None)
                .map(FrameSpan::start),
            Some(Frames(15_773_100))
        );
    }

    #[test]
    fn audio_ahead_of_the_first_tracks_first_index_is_the_first_tracks() {
        let mut tracks = low_tide();

        tracks[0].points.insert(
            0,
            Point {
                offset: 0,
                number: 0,
            },
        );
        tracks[0].points[1].offset = 9_000_000;

        let cut = found(flac(&[(CUESHEET, cuesheet(&tracks, None))]))
            .cue
            .expect("an embedded sheet");

        assert_eq!(cut.tracks[0].start, CueStart::Sampled(Frames::ZERO));
    }

    #[test]
    fn a_block_names_each_tracks_isrc_and_the_discs_catalogue_number() {
        let mut tracks = low_tide();

        tracks[1].isrc = "GBN9Y7100002";

        let mut sheet = cuesheet(&tracks, None);

        sheet[..13].copy_from_slice(b"0724356757828");

        let cut = found(flac(&[(CUESHEET, sheet)]))
            .cue
            .expect("an embedded sheet");

        assert_eq!(cut.tracks[0].tags.isrc, None);
        assert_eq!(cut.tracks[1].tags.isrc.as_deref(), Some("GBN9Y7100002"));
        assert_eq!(cut.tracks[2].tags.barcode.as_deref(), Some("0724356757828"));
    }

    #[test]
    fn a_sheet_holding_nothing_but_the_lead_out_names_no_audio_at_all() {
        let cut = found(flac(&[(
            CUESHEET,
            cuesheet(&[Track::lead_out(44_100)], None),
        )]))
        .cue
        .expect("an embedded sheet");

        assert_eq!(cut.tracks.len(), 1);
        assert_eq!(cut.audio_tracks().count(), 0);
    }

    #[test]
    fn a_block_cut_short_of_what_it_declares_names_nothing() {
        let payload = cuesheet(&low_tide(), None);
        let mut file = MAGIC.to_vec();

        file.push(CUESHEET | LAST_BLOCK);
        file.extend_from_slice(&(payload.len() as u32).to_be_bytes()[1..]);
        file.extend_from_slice(&payload[..payload.len() - TRACK_BYTES]);

        assert_eq!(found(file).cue, None);
    }

    #[test]
    fn a_block_naming_more_tracks_than_it_holds_names_none_of_them() {
        let file = flac(&[(CUESHEET, cuesheet(&low_tide(), Some(200)))]);

        assert_eq!(found(file).cue, None);
    }

    #[test]
    fn a_length_that_would_run_past_the_end_of_the_count_is_not_followed() {
        let mut file = MAGIC.to_vec();

        file.push(CUESHEET);
        file.extend_from_slice(&[0xFF, 0xFF, 0xFF]);
        file.extend_from_slice(&cuesheet(&low_tide(), None));

        assert_eq!(found(file).cue, None);

        let mut short = MAGIC.to_vec();

        short.push(PADDING);
        short.extend_from_slice(&[0xFF, 0xFF, 0xFF]);
        short.push(CUESHEET | LAST_BLOCK);

        assert_eq!(found(short).cue, None);
    }

    #[test]
    fn a_file_that_is_not_a_flac_costs_the_magic_and_nothing_more() {
        let mut source = Cursor::new(b"RIFF\0\0\0\0WAVE".to_vec());

        assert_eq!(read(&mut source), Flac::default());
        assert_eq!(source.position(), 0);
        assert_eq!(found(Vec::new()), Flac::default());
    }

    #[test]
    fn a_sheet_behind_a_leading_id3_tag_is_still_found() {
        let mut file = b"ID3\x04\x00\x00\x00\x00\x01\x00".to_vec();

        file.extend_from_slice(&[0; 128]);
        file.extend(flac(&[(CUESHEET, cuesheet(&low_tide(), None))]));

        let cut = found(file).cue.expect("an embedded sheet");

        assert_eq!(cut.audio_tracks().count(), 3);
    }

    #[test]
    fn a_sheet_behind_stacked_id3_tags_is_found_and_the_frames_placed_after_the_last_block() {
        let tag = b"ID3\x04\x00\x00\x00\x00\x00\x20".to_vec();
        let mut file = [tag.clone(), vec![0; 32], tag, vec![0; 32]].concat();

        let ahead = file.len() as u64;
        let stream = flac(&[(CUESHEET, cuesheet(&low_tide(), None))]);

        file.extend_from_slice(&stream);
        file.extend_from_slice(&[0xFF, 0xF8, 0, 0]);

        let scanned = found(file);

        assert_eq!(scanned.cue.map(|cut| cut.audio_tracks().count()), Some(3));
        assert_eq!(scanned.frames_at, Some(ahead + stream.len() as u64));
    }

    #[test]
    fn a_flac_carrying_no_cuesheet_block_names_no_sheet() {
        let file = flac(&[(STREAMINFO, vec![0; 34]), (PADDING, vec![0; 1_024])]);

        assert_eq!(found(file).cue, None);
    }

    #[test]
    fn the_scan_leaves_the_stream_where_it_found_it() {
        let mut source = Cursor::new(flac(&[(CUESHEET, cuesheet(&low_tide(), None))]));

        assert!(read(&mut source).cue.is_some());
        assert_eq!(source.position(), 0);
    }

    #[test]
    fn a_block_claiming_more_bytes_than_a_sheet_can_hold_is_refused_rather_than_read() {
        let mut file = MAGIC.to_vec();

        file.push(CUESHEET | LAST_BLOCK);

        let declared = MAX_CUESHEET_BYTES + 1;

        file.extend_from_slice(&(declared as u32).to_be_bytes()[1..]);
        file.extend_from_slice(&cuesheet(&low_tide(), None));

        assert_eq!(found(file).cue, None);
    }
}
