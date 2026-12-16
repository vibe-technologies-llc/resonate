use resonate_core::{Frames, SampleRate};

const CATALOG_BYTES: usize = 128;
const LEAD_IN_AT: usize = CATALOG_BYTES;
const FLAGS_AT: usize = LEAD_IN_AT + OFFSET_BYTES;
const FLAGS_AND_RESERVED_BYTES: usize = 259;
const TRACK_COUNT_AT: usize = FLAGS_AT + FLAGS_AND_RESERVED_BYTES;
const TRACKS_AT: usize = TRACK_COUNT_AT + 1;
const OFFSET_BYTES: usize = 8;
const TRACK_NUMBER_AT: usize = OFFSET_BYTES;
const INDEX_COUNT_AT: usize = 35;
const TRACK_BYTES: usize = INDEX_COUNT_AT + 1;
const INDEX_BYTES: usize = 12;
const COMPACT_DISC: u8 = 0x80;
const DISC_RATE: SampleRate = SampleRate::HZ_44100;
const DISC_FRAME: u64 = 588;
const DISC_LEAD_OUT: u8 = 170;
const LEAD_OUT: u8 = 255;

pub(crate) struct CueSheet {
    body: Vec<u8>,
    tracks: Vec<TrackAt>,
}

struct TrackAt {
    offset: usize,
    indices: Vec<usize>,
}

impl CueSheet {
    pub(crate) fn read(body: &[u8]) -> Option<Self> {
        let count = usize::from(*body.get(TRACK_COUNT_AT)?);
        let mut tracks = Vec::with_capacity(count);
        let mut at = TRACKS_AT;

        if count == 0 {
            return None;
        }

        for _ in 0..count {
            let indices = usize::from(*body.get(at + INDEX_COUNT_AT)?);
            let first_index = at + TRACK_BYTES;

            tracks.push(TrackAt {
                offset: at,
                indices: (0..indices)
                    .map(|index| first_index + index * INDEX_BYTES)
                    .collect(),
            });
            at = first_index + indices * INDEX_BYTES;
        }

        if at != body.len() {
            return None;
        }
        Some(Self {
            body: body.to_vec(),
            tracks,
        })
    }

    pub(crate) fn rescaled(&self, from: SampleRate, to: SampleRate, frames: Frames) -> Vec<u8> {
        let mut body = self.body.clone();

        let on_a_disc = body[FLAGS_AT] & COMPACT_DISC != 0;
        let stays_on_a_disc = on_a_disc && to == DISC_RATE && frames.0.is_multiple_of(DISC_FRAME);
        let grain = match stays_on_a_disc {
            true => DISC_FRAME,
            false => 1,
        };
        let placed = |offset: u64| nearest(offset, from, to, grain).min(frames.0);
        let lead_out = self.tracks.len() - 1;

        for (number, track) in self.tracks.iter().enumerate() {
            let offset = offset_at(&body, track.offset);
            let moved = match number == lead_out {
                true => frames.0,
                false => placed(offset),
            };

            for &index in &track.indices {
                let at = placed(offset.saturating_add(offset_at(&body, index)));

                set_offset(&mut body, index, at.saturating_sub(moved));
            }

            set_offset(&mut body, track.offset, moved);
        }

        let lead_in = match on_a_disc && !stays_on_a_disc {
            true => 0,
            false => nearest(offset_at(&body, LEAD_IN_AT), from, to, grain),
        };

        set_offset(&mut body, LEAD_IN_AT, lead_in);

        if on_a_disc && !stays_on_a_disc {
            let number_at = self.tracks[lead_out].offset + TRACK_NUMBER_AT;

            body[FLAGS_AT] &= !COMPACT_DISC;

            if body[number_at] == DISC_LEAD_OUT {
                body[number_at] = LEAD_OUT;
            }
        }
        body
    }
}

fn nearest(offset: u64, from: SampleRate, to: SampleRate, grain: u64) -> u64 {
    let scaled = u128::from(offset) * u128::from(to.hz());
    let step = u128::from(from.hz()) * u128::from(grain);

    let grains = (scaled * 2 + step) / (step * 2);

    u64::try_from(grains * u128::from(grain)).unwrap_or(u64::MAX)
}

fn offset_at(body: &[u8], at: usize) -> u64 {
    let mut bytes = [0_u8; OFFSET_BYTES];

    bytes.copy_from_slice(&body[at..at + OFFSET_BYTES]);
    u64::from_be_bytes(bytes)
}

fn set_offset(body: &mut [u8], at: usize, offset: u64) {
    body[at..at + OFFSET_BYTES].copy_from_slice(&offset.to_be_bytes());
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Sheet {
        lead_in: u64,
        on_a_disc: bool,
        tracks: Vec<(u8, u64, Vec<u64>)>,
    }

    impl Sheet {
        fn body(&self) -> Vec<u8> {
            let mut body = vec![0_u8; CATALOG_BYTES];

            body.extend_from_slice(&self.lead_in.to_be_bytes());
            body.push(if self.on_a_disc { COMPACT_DISC } else { 0 });
            body.extend_from_slice(&[0; FLAGS_AND_RESERVED_BYTES - 1]);
            body.push(self.tracks.len() as u8);

            for (number, offset, indices) in &self.tracks {
                body.extend_from_slice(&offset.to_be_bytes());
                body.push(*number);
                body.extend_from_slice(b"GBAYE0000001");
                body.extend_from_slice(&[0; 14]);
                body.push(indices.len() as u8);

                for (index, offset) in indices.iter().enumerate() {
                    body.extend_from_slice(&offset.to_be_bytes());
                    body.push(index as u8);
                    body.extend_from_slice(&[0; 3]);
                }
            }
            body
        }
    }

    fn read_back(body: &[u8]) -> Sheet {
        let sheet = CueSheet::read(body).expect("a cue sheet");

        Sheet {
            lead_in: offset_at(body, LEAD_IN_AT),
            on_a_disc: body[FLAGS_AT] & COMPACT_DISC != 0,
            tracks: sheet
                .tracks
                .iter()
                .map(|track| {
                    (
                        body[track.offset + TRACK_NUMBER_AT],
                        offset_at(body, track.offset),
                        track
                            .indices
                            .iter()
                            .map(|index| offset_at(body, *index))
                            .collect(),
                    )
                })
                .collect(),
        }
    }

    fn rescaled(sheet: &Sheet, from: SampleRate, to: SampleRate, frames: u64) -> Sheet {
        let body = sheet.body();
        let written =
            CueSheet::read(&body)
                .expect("a cue sheet")
                .rescaled(from, to, Frames(frames));

        assert_eq!(written.len(), body.len());
        assert_eq!(written[..CATALOG_BYTES], body[..CATALOG_BYTES]);
        read_back(&written)
    }

    #[test]
    fn a_sheet_halved_in_rate_puts_every_track_and_index_at_half_and_its_lead_out_at_the_end() {
        let sheet = Sheet {
            lead_in: 0,
            on_a_disc: false,
            tracks: vec![
                (1, 0, vec![0, 9_600]),
                (2, 960_000, vec![0, 19_201]),
                (255, 1_920_000, vec![]),
            ],
        };

        let moved = rescaled(&sheet, SampleRate::HZ_96000, SampleRate::HZ_48000, 960_000);

        assert!(!moved.on_a_disc);
        assert_eq!(
            moved.tracks,
            vec![
                (1, 0, vec![0, 4_800]),
                (2, 480_000, vec![0, 9_601]),
                (255, 960_000, vec![]),
            ]
        );
    }

    #[test]
    fn a_sheet_brought_to_44_khz_rounds_each_place_to_the_nearest_sample() {
        let sheet = Sheet {
            lead_in: 0,
            on_a_disc: false,
            tracks: vec![
                (1, 1_001, vec![0]),
                (2, 144_007, vec![0, 333]),
                (255, 480_000, vec![]),
            ],
        };

        let moved = rescaled(&sheet, SampleRate::HZ_48000, SampleRate::HZ_44100, 441_000);

        assert_eq!(
            moved.tracks,
            vec![
                (1, 920, vec![0]),
                (2, 132_306, vec![0, 306]),
                (255, 441_000, vec![]),
            ]
        );
    }

    #[test]
    fn a_disc_sheet_landing_on_44_khz_keeps_its_flag_with_every_place_on_a_disc_frame() {
        let sheet = Sheet {
            lead_in: 176_400,
            on_a_disc: true,
            tracks: vec![
                (1, 0, vec![0, 3_528]),
                (2, 1_177, vec![0, 1_175]),
                (170, 2_352_000, vec![]),
            ],
        };

        let moved = rescaled(
            &sheet,
            SampleRate::HZ_88200,
            SampleRate::HZ_44100,
            1_176_000,
        );

        assert!(moved.on_a_disc);
        assert_eq!(moved.lead_in, 88_200);
        assert_eq!(
            moved.tracks,
            vec![
                (1, 0, vec![0, 1_764]),
                (2, 588, vec![0, 588]),
                (170, 1_176_000, vec![]),
            ]
        );
    }

    #[test]
    fn a_disc_sheet_that_cannot_stay_on_disc_frames_is_written_as_no_disc_at_exact_places() {
        let sheet = Sheet {
            lead_in: 176_400,
            on_a_disc: true,
            tracks: vec![(1, 0, vec![0, 3_529]), (170, 2_352_000, vec![])],
        };

        let off_the_disc_rate = rescaled(
            &sheet,
            SampleRate::HZ_176400,
            SampleRate::HZ_88200,
            1_176_000,
        );
        let off_its_frames = rescaled(
            &sheet,
            SampleRate::HZ_88200,
            SampleRate::HZ_44100,
            1_176_001,
        );

        assert!(!off_the_disc_rate.on_a_disc);
        assert_eq!(off_the_disc_rate.lead_in, 0);
        assert_eq!(
            off_the_disc_rate.tracks,
            vec![(1, 0, vec![0, 1_765]), (255, 1_176_000, vec![])]
        );
        assert!(!off_its_frames.on_a_disc);
        assert_eq!(
            off_its_frames.tracks,
            vec![(1, 0, vec![0, 1_765]), (255, 1_176_001, vec![])]
        );
    }

    #[test]
    fn a_place_past_the_new_end_is_held_at_the_lead_out() {
        let sheet = Sheet {
            lead_in: 0,
            on_a_disc: false,
            tracks: vec![
                (1, 0, vec![0]),
                (2, 95_999, vec![0, 1]),
                (255, 96_000, vec![]),
            ],
        };

        let moved = rescaled(&sheet, SampleRate::HZ_96000, SampleRate::HZ_48000, 47_990);

        assert_eq!(
            moved.tracks,
            vec![
                (1, 0, vec![0]),
                (2, 47_990, vec![0, 0]),
                (255, 47_990, vec![])
            ]
        );
    }

    #[test]
    fn a_body_that_does_not_add_up_to_its_tracks_is_no_sheet() {
        let whole = Sheet {
            lead_in: 0,
            on_a_disc: false,
            tracks: vec![(1, 0, vec![0]), (255, 100, vec![])],
        }
        .body();
        let none = Sheet {
            lead_in: 0,
            on_a_disc: false,
            tracks: vec![],
        }
        .body();
        let longer = [whole.clone(), vec![0]].concat();

        assert!(CueSheet::read(&whole).is_some());
        assert!(CueSheet::read(&whole[..whole.len() - 1]).is_none());
        assert!(CueSheet::read(&longer).is_none());
        assert!(CueSheet::read(&none).is_none());
        assert!(CueSheet::read(&whole[..TRACK_COUNT_AT]).is_none());
    }
}
