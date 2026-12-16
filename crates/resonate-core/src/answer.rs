use crate::{Chromaprint, Energy, Feel, Link, Mbid, MusicalKey, Recording, Tempo, Tonality};

pub const LONGEST_SHARED_LYRICS: usize = 32 * 1024;
pub const LARGEST_SHARED_LYRICSFILE: usize = 1024 * 1024;
pub const LONGEST_SHARED_PRINT: usize = 64 * 1024;
pub const HEAVIEST_SHARED_RELEASE: usize = 64 * 1024;
pub const LINKS_SHARED_AT_MOST: usize = 32;
pub const CODES_SHARED_AT_MOST: usize = 8;
const WEIGHT_OF_AN_ITEM: usize = 16;

#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq)]
pub struct Figure(u32);

impl Figure {
    pub const fn of(value: f32) -> Self {
        Self(value.to_bits())
    }

    pub const fn from_bits(bits: u32) -> Self {
        Self(bits)
    }

    pub const fn bits(self) -> u32 {
        self.0
    }

    pub const fn value(self) -> f32 {
        f32::from_bits(self.0)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SharedLyrics {
    pub text: String,
    pub synced: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SharedLyricsfile {
    pub text: String,
    pub synced: bool,
    pub document: String,
}

impl SharedLyricsfile {
    pub fn travels(&self) -> bool {
        !self.text.trim().is_empty()
            && self.text.len() <= LONGEST_SHARED_LYRICS
            && !self.document.trim().is_empty()
            && self.document.len() <= LARGEST_SHARED_LYRICSFILE
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SharedHeard {
    pub recording: Mbid,
    pub score: u8,
    pub title: String,
    pub artist: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SharedRecognition {
    Unheard,
    Heard(SharedHeard),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SharedPrint {
    pub print: Chromaprint,
    pub recognition: Option<SharedRecognition>,
}

impl SharedPrint {
    pub fn travels(&self) -> bool {
        self.print.encoded().len() <= LONGEST_SHARED_PRINT
    }
}

#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq)]
pub struct WholeFile {
    pub packets: u64,
    pub frames: u64,
    pub rate: u32,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SharedStudy {
    pub file: WholeFile,
    pub judged_under: u32,
    pub verdict: String,
    pub cutoff_hz: Option<u32>,
    pub cutoff_drop: Option<Figure>,
    pub lossy_guess: Option<String>,
    pub upsampled_from: Option<u32>,
    pub bits_in_use: Option<u8>,
    pub declared_bits: Option<u8>,
    pub peak: Figure,
    pub rms: Figure,
    pub true_peak: Figure,
    pub loudness: Option<Figure>,
    pub loudness_range: Option<Figure>,
    pub dynamic_range: Option<u8>,
    pub clipped: u64,
    pub mono_as_stereo: bool,
    pub band_levels: Vec<u8>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SharedBandPeaks {
    pub file: WholeFile,
    pub judged_under: u32,
    pub peaks: Vec<u8>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SharedKey {
    pub code: u8,
    pub confidence: Figure,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SharedFeel {
    pub file: WholeFile,
    pub felt_under: u32,
    pub tempo: Option<Figure>,
    pub key: Option<SharedKey>,
    pub energy: Option<Figure>,
}

impl SharedFeel {
    pub fn of(file: WholeFile, felt_under: u32, feel: &Feel) -> Self {
        Self {
            file,
            felt_under,
            tempo: feel.tempo.map(|tempo| Figure::of(tempo.bpm())),
            key: feel.key.map(|heard| SharedKey {
                code: heard.key.code(),
                confidence: Figure::of(heard.confidence),
            }),
            energy: feel.energy.map(|energy| Figure::of(energy.fraction())),
        }
    }

    pub fn feel(&self) -> Option<Feel> {
        let tempo = match self.tempo {
            Some(bpm) => Some(Tempo::from_bpm(bpm.value())?),
            None => None,
        };
        let key = match self.key {
            Some(heard) => {
                let confidence = heard.confidence.value();

                if !(0.0..=1.0).contains(&confidence) {
                    return None;
                }
                Some(Tonality {
                    key: MusicalKey::from_code(heard.code)?,
                    confidence,
                })
            }

            None => None,
        };
        let energy = match self.energy {
            Some(fraction) => Some(Energy::from_fraction(fraction.value())?),
            None => None,
        };

        Some(Feel { tempo, key, energy })
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SharedCredit {
    pub name: String,
    pub joined_by: String,
    pub mbid: Option<Mbid>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SharedTrack {
    pub position: u32,
    pub number: String,
    pub title: String,
    pub artist: Option<String>,
    pub recording: Option<Mbid>,
    pub track: Option<Mbid>,
    pub length_ms: Option<u32>,
    pub isrcs: Vec<String>,
    pub links: Vec<Link>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SharedMedium {
    pub position: u32,
    pub format: Option<String>,
    pub title: Option<String>,
    pub tracks: Vec<SharedTrack>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SharedRelease {
    pub id: Mbid,
    pub group: Option<Mbid>,
    pub title: String,
    pub credit: Vec<SharedCredit>,
    pub date: Option<String>,
    pub country: Option<String>,
    pub label: Option<String>,
    pub catalog_number: Option<String>,
    pub barcode: Option<String>,
    pub kind: Option<String>,
    pub disambiguation: Option<String>,
    pub has_front_cover: bool,
    pub links: Vec<Link>,
    pub media: Vec<SharedMedium>,
}

impl SharedRelease {
    pub fn tracks(&self) -> impl Iterator<Item = &SharedTrack> {
        self.media.iter().flat_map(|medium| &medium.tracks)
    }

    pub fn weight(&self) -> usize {
        let text = |text: &str| text.len() + WEIGHT_OF_AN_ITEM;
        let some_text = |held: &Option<String>| held.as_deref().map_or(1, text);
        let id = |mbid: &Option<Mbid>| mbid.as_ref().map_or(1, |mbid| text(mbid.as_str()));
        let links = |links: &[Link]| links.iter().map(|link| text(&link.url)).sum::<usize>();

        let head = text(self.id.as_str())
            + id(&self.group)
            + text(&self.title)
            + self
                .credit
                .iter()
                .map(|credit| text(&credit.name) + text(&credit.joined_by) + id(&credit.mbid))
                .sum::<usize>()
            + [
                &self.date,
                &self.country,
                &self.label,
                &self.catalog_number,
                &self.barcode,
                &self.kind,
                &self.disambiguation,
            ]
            .into_iter()
            .map(some_text)
            .sum::<usize>()
            + links(&self.links);
        let media = self
            .media
            .iter()
            .map(|medium| {
                some_text(&medium.format)
                    + some_text(&medium.title)
                    + medium
                        .tracks
                        .iter()
                        .map(|track| {
                            text(&track.number)
                                + text(&track.title)
                                + some_text(&track.artist)
                                + id(&track.recording)
                                + id(&track.track)
                                + track.isrcs.iter().map(|code| text(code)).sum::<usize>()
                                + links(&track.links)
                        })
                        .sum::<usize>()
            })
            .sum::<usize>();
        head + media
    }

    fn travels(&self) -> bool {
        let lists_fit = self.links.len() <= LINKS_SHARED_AT_MOST
            && self.tracks().all(|track| {
                track.links.len() <= LINKS_SHARED_AT_MOST
                    && track.isrcs.len() <= CODES_SHARED_AT_MOST
            });
        self.tracks().next().is_some() && lists_fit && self.weight() <= HEAVIEST_SHARED_RELEASE
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Answer {
    Lyrics(SharedLyrics),
    Study(SharedStudy),
    Release(Box<SharedRelease>),
    BandPeaks(SharedBandPeaks),
    Feel(SharedFeel),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Answered {
    pub recording: Recording,
    pub at: i64,
    pub id: i64,
    pub answer: Answer,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AnswerKind {
    Lyrics,
    Study,
    BandPeaks,
    Release,
    Feel,
}

const ANSWER_KINDS: i64 = 5;

impl AnswerKind {
    const fn tag(self) -> i64 {
        match self {
            Self::Lyrics => 0,
            Self::Study => 1,
            Self::BandPeaks => 2,
            Self::Release => 3,
            Self::Feel => 4,
        }
    }

    pub const fn id_of_row(self, row: i64) -> i64 {
        row.saturating_mul(ANSWER_KINDS).saturating_add(self.tag())
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct AnswersMark {
    pub at: i64,
    pub after: Option<i64>,
}

impl AnswersMark {
    pub const fn past(answered: &Answered) -> Self {
        Self {
            at: answered.at,
            after: Some(answered.id),
        }
    }

    pub const fn from_the_instant_of(answered: &Answered) -> Self {
        Self {
            at: answered.at,
            after: None,
        }
    }

    pub fn lists(self, answered: &Answered) -> bool {
        (answered.at, Some(answered.id)) > (self.at, self.after)
    }

    pub const fn rows_after(self, kind: AnswerKind) -> Option<i64> {
        match self.after {
            Some(after) => Some(after.saturating_sub(kind.tag()).div_euclid(ANSWER_KINDS)),
            None => None,
        }
    }
}

impl Answer {
    pub const fn file(&self) -> Option<WholeFile> {
        match self {
            Self::Lyrics(_) | Self::Release(_) => None,
            Self::Study(study) => Some(study.file),
            Self::BandPeaks(peaks) => Some(peaks.file),
            Self::Feel(feel) => Some(feel.file),
        }
    }

    pub fn travels(&self) -> bool {
        match self {
            Self::Lyrics(lyrics) => {
                !lyrics.text.trim().is_empty() && lyrics.text.len() <= LONGEST_SHARED_LYRICS
            }

            Self::Study(_) | Self::BandPeaks(_) | Self::Feel(_) => true,
            Self::Release(release) => release.travels(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_figure_keeps_every_bit_of_its_value() {
        let quiet = Figure::of(-23.5);

        assert_eq!(quiet.value(), -23.5);
        assert_eq!(Figure::from_bits(quiet.bits()), quiet);
        assert_eq!(Figure::of(f32::NAN), Figure::of(f32::NAN));
    }

    #[test]
    fn a_kind_reads_past_a_mark_exactly_the_rows_whose_ids_the_mark_lists() {
        let kinds = [
            AnswerKind::Lyrics,
            AnswerKind::Study,
            AnswerKind::BandPeaks,
            AnswerKind::Release,
            AnswerKind::Feel,
        ];
        let answered = |id: i64| Answered {
            recording: Recording {
                mbid: None,
                title: "Luna".into(),
                artist: "Sölvi".into(),
                album: String::new(),
                length: None,
            },
            at: 7,
            id,
            answer: Answer::Lyrics(SharedLyrics {
                text: "A line".into(),
                synced: false,
            }),
        };

        for after in -9..40 {
            let mark = AnswersMark {
                at: 7,
                after: Some(after),
            };

            for kind in kinds {
                let bound = mark.rows_after(kind).expect("a bound");

                for row in -3..12 {
                    assert_eq!(
                        mark.lists(&answered(kind.id_of_row(row))),
                        row > bound,
                        "{kind:?} row {row} after {after}"
                    );
                }
            }
        }

        let whole_instant = AnswersMark { at: 7, after: None };
        let ids = kinds.map(|kind| kind.id_of_row(1));

        assert!(
            kinds
                .iter()
                .all(|kind| whole_instant.rows_after(*kind).is_none())
        );
        assert!(ids.iter().all(|id| whole_instant.lists(&answered(*id))));
        assert!(ids.windows(2).all(|pair| pair[0] < pair[1]));
        assert!(!AnswersMark::past(&answered(5)).lists(&answered(5)));
        assert!(AnswersMark::from_the_instant_of(&answered(5)).lists(&answered(5)));
    }

    #[test]
    fn a_mark_kept_while_four_kinds_shared_the_ids_still_lists_every_row_it_had_not_reached() {
        const KINDS_BEFORE_THE_FEEL: i64 = 4;

        let kinds_before = [
            AnswerKind::Lyrics,
            AnswerKind::Study,
            AnswerKind::BandPeaks,
            AnswerKind::Release,
        ];
        let id_before = |kind: AnswerKind, row: i64| row * KINDS_BEFORE_THE_FEEL + kind.tag();
        let answered = |id: i64| Answered {
            recording: Recording {
                mbid: None,
                title: "Luna".into(),
                artist: "Sölvi".into(),
                album: String::new(),
                length: None,
            },
            at: 7,
            id,
            answer: Answer::Lyrics(SharedLyrics {
                text: "A line".into(),
                synced: false,
            }),
        };

        for kept_kind in kinds_before {
            for kept_row in 1..12 {
                let mark = AnswersMark {
                    at: 7,
                    after: Some(id_before(kept_kind, kept_row)),
                };

                for kind in kinds_before {
                    for row in 1..14 {
                        if id_before(kind, row) <= id_before(kept_kind, kept_row) {
                            continue;
                        }

                        let bound = mark.rows_after(kind).expect("a bound");

                        assert!(
                            mark.lists(&answered(kind.id_of_row(row))) && row > bound,
                            "{kind:?} row {row} past {kept_kind:?} row {kept_row}"
                        );
                    }
                }
            }
        }
    }

    fn felt() -> Feel {
        Feel {
            tempo: Tempo::from_bpm(123.6),
            key: MusicalKey::parse("Am").map(|key| Tonality {
                key,
                confidence: 0.71,
            }),
            energy: Energy::from_fraction(0.62),
        }
    }

    #[test]
    fn a_shared_feel_reads_back_as_the_feel_it_was_made_from_and_a_figure_out_of_range_reads_as_none()
     {
        let file = WholeFile {
            packets: 7,
            frames: 44_100,
            rate: 44_100,
        };
        let shared = SharedFeel::of(file, 1, &felt());
        let unheard = SharedFeel::of(file, 1, &Feel::default());

        assert_eq!(shared.feel(), Some(felt()));
        assert_eq!(unheard.feel(), Some(Feel::default()));
        assert_eq!(Answer::Feel(shared).file(), Some(file));
        assert!(Answer::Feel(unheard).travels());
        assert_eq!(
            SharedFeel {
                tempo: Some(Figure::of(0.0)),
                ..shared
            }
            .feel(),
            None
        );
        assert_eq!(
            SharedFeel {
                key: Some(SharedKey {
                    code: MusicalKey::COUNT,
                    confidence: Figure::of(0.5),
                }),
                ..shared
            }
            .feel(),
            None
        );
        assert_eq!(
            SharedFeel {
                energy: Some(Figure::of(f32::NAN)),
                ..shared
            }
            .feel(),
            None
        );
    }

    #[test]
    fn lyrics_too_long_or_empty_stay_home() {
        let lyrics = |text: String| {
            Answer::Lyrics(SharedLyrics {
                text,
                synced: false,
            })
        };

        assert!(lyrics("A line".into()).travels());
        assert!(!lyrics("  ".into()).travels());
        assert!(!lyrics("a".repeat(LONGEST_SHARED_LYRICS + 1)).travels());
    }

    #[test]
    fn a_lyricsfile_travels_with_its_words_and_stays_home_empty_or_too_heavy() {
        let lyricsfile = |text: &str, document: String| SharedLyricsfile {
            text: text.into(),
            synced: true,
            document,
        };

        assert!(lyricsfile("A line", "version: '1.0'".into()).travels());
        assert!(!lyricsfile("  ", "version: '1.0'".into()).travels());
        assert!(!lyricsfile("A line", " ".into()).travels());
        assert!(
            !lyricsfile(
                &"a".repeat(LONGEST_SHARED_LYRICS + 1),
                "version: '1.0'".into()
            )
            .travels()
        );
        assert!(!lyricsfile("A line", "a".repeat(LARGEST_SHARED_LYRICSFILE + 1)).travels());
    }

    #[test]
    fn a_print_travels_unless_it_is_heavier_than_a_print_can_be() {
        let printed = |encoded: &str| SharedPrint {
            print: Chromaprint::new(encoded, std::time::Duration::from_secs(200)).expect("a print"),
            recognition: Some(SharedRecognition::Unheard),
        };

        assert!(printed("AQADtEmSJEmSJEmS").travels());
        assert!(!printed(&"A".repeat(LONGEST_SHARED_PRINT + 1)).travels());
    }

    fn track(title: &str) -> SharedTrack {
        SharedTrack {
            position: 1,
            number: "1".into(),
            title: title.into(),
            artist: None,
            recording: None,
            track: None,
            length_ms: Some(1_000),
            isrcs: Vec::new(),
            links: Vec::new(),
        }
    }

    fn release(tracks: Vec<SharedTrack>) -> Answer {
        Answer::Release(Box::new(SharedRelease {
            id: Mbid::new("b84ee12a-09ef-421b-82de-0441a926375b").expect("an mbid"),
            group: None,
            title: "Low Tide".into(),
            credit: Vec::new(),
            date: None,
            country: None,
            label: None,
            catalog_number: None,
            barcode: None,
            kind: None,
            disambiguation: None,
            has_front_cover: false,
            links: Vec::new(),
            media: vec![SharedMedium {
                position: 1,
                format: None,
                title: None,
                tracks,
            }],
        }))
    }

    #[test]
    fn a_release_with_no_tracks_or_heavier_than_the_server_keeps_stays_home() {
        let heavy = (0..HEAVIEST_SHARED_RELEASE / 1024)
            .map(|_| track(&"a".repeat(1024)))
            .collect();
        let coded = SharedTrack {
            isrcs: vec!["GBN9Y1100001".into(); CODES_SHARED_AT_MOST + 1],
            ..track("Slow Water")
        };

        assert!(release(vec![track("Slow Water")]).travels());
        assert!(!release(Vec::new()).travels());
        assert!(!release(heavy).travels());
        assert!(!release(vec![coded]).travels());
    }
}
