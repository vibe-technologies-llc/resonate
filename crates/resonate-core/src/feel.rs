use std::{fmt, ops::Range};

use crate::words;

const SEMITONES: u8 = 12;
const HOURS: u8 = 12;
const FIFTH: u8 = 7;
const RELATIVE_MAJOR_ABOVE_ITS_MINOR: u8 = 3;
const CAMELOT_HOUR_OF_C: u8 = 8;
const PERCENT: f32 = 100.0;
const STEPS_OVER_THE_FIRST: f32 = 9.0;
const HALF_A_STEP: f32 = 0.5;
const HALF_A_BEAT: f32 = 0.5;
const TEMPO_BESIDE_WITHIN: f32 = 0.04;
const HALF: f32 = 0.5;
const DOUBLE: f32 = 2.0;
const FLAT: [&str; 2] = ["b", "♭"];
const SHARP: [&str; 2] = ["#", "♯"];
const MINOR_SPELLINGS: [&str; 3] = ["m", "min", "minor"];
const MAJOR_SPELLINGS: [&str; 4] = ["", "M", "maj", "major"];

const NATURAL: &str = "";
const MINOR_MARK: &str = "m";
const SPELLED_MAJOR: [(char, &str); 12] = [
    ('C', NATURAL),
    ('D', FLAT[0]),
    ('D', NATURAL),
    ('E', FLAT[0]),
    ('E', NATURAL),
    ('F', NATURAL),
    ('F', SHARP[0]),
    ('G', NATURAL),
    ('A', FLAT[0]),
    ('A', NATURAL),
    ('B', FLAT[0]),
    ('B', NATURAL),
];
const SPELLED_MINOR: [(char, &str); 12] = [
    ('C', NATURAL),
    ('C', SHARP[0]),
    ('D', NATURAL),
    ('E', FLAT[0]),
    ('E', NATURAL),
    ('F', NATURAL),
    ('F', SHARP[0]),
    ('G', NATURAL),
    ('G', SHARP[0]),
    ('A', NATURAL),
    ('B', FLAT[0]),
    ('B', NATURAL),
];
const TONIC_OF_MAJOR: [&str; 12] = [
    "c", "d-flat", "d", "e-flat", "e", "f", "f-sharp", "g", "a-flat", "a", "b-flat", "b",
];
const TONIC_OF_MINOR: [&str; 12] = [
    "c", "c-sharp", "d", "e-flat", "e", "f", "f-sharp", "g", "g-sharp", "a", "b-flat", "b",
];

#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq)]
pub enum Mode {
    Major,
    Minor,
}

impl Mode {
    const fn selector(self) -> &'static str {
        match self {
            Self::Major => "major",
            Self::Minor => "minor",
        }
    }
}

#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq)]
pub struct MusicalKey {
    tonic: u8,
    mode: Mode,
}

impl MusicalKey {
    pub const COUNT: u8 = 2 * SEMITONES;

    pub const fn new(tonic: u8, mode: Mode) -> Option<Self> {
        if tonic >= SEMITONES {
            return None;
        }
        Some(Self { tonic, mode })
    }

    pub const fn tonic(self) -> u8 {
        self.tonic
    }

    pub const fn mode(self) -> Mode {
        self.mode
    }

    pub const fn code(self) -> u8 {
        match self.mode {
            Mode::Major => self.tonic,
            Mode::Minor => self.tonic + SEMITONES,
        }
    }

    pub const fn from_code(code: u8) -> Option<Self> {
        if code < SEMITONES {
            Self::new(code, Mode::Major)
        } else {
            Self::new(code.wrapping_sub(SEMITONES), Mode::Minor)
        }
    }

    pub const fn relative(self) -> Self {
        match self.mode {
            Mode::Major => Self {
                tonic: (self.tonic + SEMITONES - RELATIVE_MAJOR_ABOVE_ITS_MINOR) % SEMITONES,
                mode: Mode::Minor,
            },
            Mode::Minor => Self {
                tonic: (self.tonic + RELATIVE_MAJOR_ABOVE_ITS_MINOR) % SEMITONES,
                mode: Mode::Major,
            },
        }
    }

    pub const fn a_fifth_up(self) -> Self {
        Self {
            tonic: (self.tonic + FIFTH) % SEMITONES,
            mode: self.mode,
        }
    }

    pub const fn a_fifth_down(self) -> Self {
        Self {
            tonic: (self.tonic + SEMITONES - FIFTH) % SEMITONES,
            mode: self.mode,
        }
    }

    pub const fn neighbours(self) -> [Self; 3] {
        [self.relative(), self.a_fifth_up(), self.a_fifth_down()]
    }

    pub const fn camelot(self) -> Camelot {
        let major = match self.mode {
            Mode::Major => self.tonic,
            Mode::Minor => self.relative().tonic,
        };
        let around_the_circle = (major * FIFTH) % SEMITONES;

        Camelot {
            hour: (around_the_circle + CAMELOT_HOUR_OF_C - 1) % HOURS + 1,
            mode: self.mode,
        }
    }

    pub const fn open_key(self) -> OpenKey {
        let camelot = self.camelot();

        OpenKey {
            hour: (camelot.hour + HOURS - CAMELOT_HOUR_OF_C) % HOURS + 1,
            mode: self.mode,
        }
    }

    pub fn spelled(self) -> String {
        let ((letter, accidental), mode) = match self.mode {
            Mode::Major => (SPELLED_MAJOR[usize::from(self.tonic)], NATURAL),
            Mode::Minor => (SPELLED_MINOR[usize::from(self.tonic)], MINOR_MARK),
        };
        format!("{letter}{accidental}{mode}")
    }

    pub fn said(self) -> String {
        let tonic = match self.mode {
            Mode::Major => TONIC_OF_MAJOR[usize::from(self.tonic)],
            Mode::Minor => TONIC_OF_MINOR[usize::from(self.tonic)],
        };

        words::feel::MusicalKey {
            mode: self.mode.selector(),
            tonic,
        }
        .said()
    }

    pub fn parse(text: &str) -> Option<Self> {
        let text = text.trim();

        Self::on_a_wheel(text).or_else(|| Self::named(text))
    }

    fn on_a_wheel(text: &str) -> Option<Self> {
        let letter = text.chars().last()?;
        let hour: u8 = text[..text.len() - letter.len_utf8()].parse().ok()?;

        if !(1..=HOURS).contains(&hour) {
            return None;
        }

        let (mode, hour_of_c) = match letter.to_ascii_lowercase() {
            'a' => (Mode::Minor, CAMELOT_HOUR_OF_C),
            'b' => (Mode::Major, CAMELOT_HOUR_OF_C),
            'm' => (Mode::Minor, 1),
            'd' => (Mode::Major, 1),
            _ => return None,
        };
        let around_the_circle = (hour + HOURS - hour_of_c) % HOURS;
        let major = (around_the_circle * FIFTH) % SEMITONES;
        let as_major = Self {
            tonic: major,
            mode: Mode::Major,
        };

        Some(match mode {
            Mode::Major => as_major,
            Mode::Minor => as_major.relative(),
        })
    }

    fn named(text: &str) -> Option<Self> {
        let mut letters = text.chars();

        let natural = match letters.next()?.to_ascii_uppercase() {
            'C' => 0,
            'D' => 2,
            'E' => 4,
            'F' => 5,
            'G' => 7,
            'A' => 9,
            'B' => 11,
            _ => return None,
        };
        let rest = letters.as_str();
        let (shift, rest) = Self::accidental(rest);
        let suffix = rest.trim();
        let mode = if MINOR_SPELLINGS
            .iter()
            .any(|spelling| suffix.eq_ignore_ascii_case(spelling) && suffix != "M")
        {
            Mode::Minor
        } else if MAJOR_SPELLINGS.iter().any(|spelling| {
            suffix == *spelling || (spelling.len() > 1 && suffix.eq_ignore_ascii_case(spelling))
        }) {
            Mode::Major
        } else {
            return None;
        };

        Self::new(
            (natural + SEMITONES).wrapping_add_signed(shift) % SEMITONES,
            mode,
        )
    }

    fn accidental(rest: &str) -> (i8, &str) {
        if let Some(after) = FLAT.iter().find_map(|flat| rest.strip_prefix(flat)) {
            return (-1, after);
        }

        if let Some(after) = SHARP.iter().find_map(|sharp| rest.strip_prefix(sharp)) {
            return (1, after);
        }
        (0, rest)
    }
}

#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq)]
pub struct Camelot {
    pub hour: u8,
    pub mode: Mode,
}

impl fmt::Display for Camelot {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let letter = match self.mode {
            Mode::Minor => 'A',
            Mode::Major => 'B',
        };
        write!(f, "{}{letter}", self.hour)
    }
}

#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq)]
pub struct OpenKey {
    pub hour: u8,
    pub mode: Mode,
}

impl fmt::Display for OpenKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let letter = match self.mode {
            Mode::Minor => 'm',
            Mode::Major => 'd',
        };
        write!(f, "{}{letter}", self.hour)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, PartialOrd)]
pub struct Tempo(f32);

impl Tempo {
    pub const SLOWEST_BPM: f32 = 1.0;
    pub const FASTEST_BPM: f32 = 1_000.0;

    pub fn from_bpm(bpm: f32) -> Option<Self> {
        (Self::SLOWEST_BPM..=Self::FASTEST_BPM)
            .contains(&bpm)
            .then_some(Self(bpm))
    }

    pub const fn bpm(self) -> f32 {
        self.0
    }

    pub fn whole_beats(self) -> u32 {
        self.0.round() as u32
    }

    pub fn said(self) -> String {
        words::feel::beats_a_minute(self.whole_beats())
    }

    pub fn read_as(whole_beats: u32) -> Range<f32> {
        let beats = whole_beats as f32;

        beats - HALF_A_BEAT..beats + HALF_A_BEAT
    }

    pub fn beside(whole_beats: u32) -> [Range<f32>; 3] {
        let beats = whole_beats as f32;

        [beats * HALF, beats, beats * DOUBLE].map(|centre| {
            centre * (1.0 - TEMPO_BESIDE_WITHIN)..centre * (1.0 + TEMPO_BESIDE_WITHIN)
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, PartialOrd)]
pub struct Energy(f32);

impl Energy {
    pub fn from_fraction(fraction: f32) -> Option<Self> {
        (0.0..=1.0).contains(&fraction).then_some(Self(fraction))
    }

    pub const fn fraction(self) -> f32 {
        self.0
    }

    pub const LOWEST_ON_A_SCALE_OF_TEN: u8 = 1;
    pub const HIGHEST_ON_A_SCALE_OF_TEN: u8 = 10;

    pub fn on_a_scale_of_ten(self) -> u8 {
        Self::LOWEST_ON_A_SCALE_OF_TEN + (self.0 * STEPS_OVER_THE_FIRST).round() as u8
    }

    pub fn read_as(level: u8) -> Range<f32> {
        let steps = f32::from(level) - f32::from(Self::LOWEST_ON_A_SCALE_OF_TEN);

        (steps - HALF_A_STEP) / STEPS_OVER_THE_FIRST..(steps + HALF_A_STEP) / STEPS_OVER_THE_FIRST
    }

    pub fn said(self) -> String {
        words::feel::energy_out_of_ten(self.on_a_scale_of_ten())
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Tonality {
    pub key: MusicalKey,
    pub confidence: f32,
}

impl Tonality {
    pub fn sure_percent(self) -> u8 {
        (self.confidence.clamp(0.0, 1.0) * PERCENT).round() as u8
    }

    pub fn confidence_said(self) -> String {
        words::feel::sure(self.sure_percent())
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Feel {
    pub tempo: Option<Tempo>,
    pub key: Option<Tonality>,
    pub energy: Option<Energy>,
}

impl Feel {
    pub const fn is_unheard(&self) -> bool {
        self.tempo.is_none() && self.key.is_none() && self.energy.is_none()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn every_key() -> impl Iterator<Item = MusicalKey> {
        (0..MusicalKey::COUNT).filter_map(MusicalKey::from_code)
    }

    #[test]
    fn every_key_keeps_its_code_and_reads_back_from_its_spelling_and_its_wheels() {
        for key in every_key() {
            assert_eq!(MusicalKey::from_code(key.code()), Some(key));
            assert_eq!(MusicalKey::parse(&key.spelled()), Some(key), "{key:?}");
            assert_eq!(
                MusicalKey::parse(&key.camelot().to_string()),
                Some(key),
                "{key:?}"
            );
            assert_eq!(
                MusicalKey::parse(&key.open_key().to_string()),
                Some(key),
                "{key:?}"
            );
        }

        assert_eq!(MusicalKey::from_code(MusicalKey::COUNT), None);
    }

    #[test]
    fn the_wheels_put_c_major_and_a_minor_where_dj_software_does() {
        let c_major = MusicalKey::parse("C").expect("C major");
        let a_minor = MusicalKey::parse("Am").expect("A minor");
        let f_sharp_major = MusicalKey::parse("F#").expect("F sharp major");

        assert_eq!(c_major.camelot().to_string(), "8B");
        assert_eq!(a_minor.camelot().to_string(), "8A");
        assert_eq!(c_major.open_key().to_string(), "1d");
        assert_eq!(a_minor.open_key().to_string(), "1m");
        assert_eq!(f_sharp_major.camelot().to_string(), "2B");
        assert_eq!(c_major.relative(), a_minor);
        assert_eq!(a_minor.relative(), c_major);
    }

    #[test]
    fn a_keys_neighbours_stand_beside_it_on_the_wheel() {
        for key in every_key() {
            let hour = key.camelot().hour;

            for neighbour in key.neighbours() {
                let other = neighbour.camelot();
                let apart = (hour + HOURS - other.hour) % HOURS;

                assert!(
                    (other.mode != key.mode() && apart == 0)
                        || (other.mode == key.mode() && (apart == 1 || apart == HOURS - 1)),
                    "{key:?} beside {neighbour:?}"
                );
            }
        }
    }

    #[test]
    fn a_key_is_read_however_a_tagger_spelled_it() {
        let read = |text: &str| MusicalKey::parse(text).map(MusicalKey::spelled);

        assert_eq!(read("A minor").as_deref(), Some("Am"));
        assert_eq!(read("a").as_deref(), Some("A"));
        assert_eq!(read("Abm").as_deref(), Some("G#m"));
        assert_eq!(read("A♭ major").as_deref(), Some("Ab"));
        assert_eq!(read("Bb").as_deref(), Some("Bb"));
        assert_eq!(read("C#min").as_deref(), Some("C#m"));
        assert_eq!(read("12A").as_deref(), Some("C#m"));
        assert_eq!(read(" 5d ").as_deref(), Some("E"));
        assert_eq!(read("o").as_deref(), None);
        assert_eq!(read("13A").as_deref(), None);
        assert_eq!(read("H").as_deref(), None);
        assert_eq!(read("Am7").as_deref(), None);
    }

    #[test]
    fn a_key_is_said_in_the_language_spoken() {
        let key = MusicalKey::parse("Ebm").expect("E flat minor");

        assert_eq!(key.said(), "E♭ minor");
        assert_eq!(MusicalKey::parse("Db").expect("D flat").said(), "D♭ major");
    }

    #[test]
    fn a_tempo_and_an_energy_hold_only_what_they_can_mean() {
        assert_eq!(Tempo::from_bpm(f32::NAN), None);
        assert_eq!(Tempo::from_bpm(0.0), None);
        assert_eq!(Tempo::from_bpm(127.6).map(Tempo::whole_beats), Some(128));
        assert_eq!(Energy::from_fraction(1.5), None);
        assert_eq!(Energy::from_fraction(f32::NAN), None);
        assert_eq!(
            Energy::from_fraction(0.0).map(Energy::on_a_scale_of_ten),
            Some(1)
        );
        assert_eq!(
            Energy::from_fraction(1.0).map(Energy::on_a_scale_of_ten),
            Some(10)
        );
        assert!(Feel::default().is_unheard());
    }

    #[test]
    fn a_whole_figure_reads_every_measure_that_rounds_to_it() {
        for level in Energy::LOWEST_ON_A_SCALE_OF_TEN..=Energy::HIGHEST_ON_A_SCALE_OF_TEN {
            let read = Energy::read_as(level);

            for fraction in [read.start, (read.start + read.end) / 2.0] {
                if let Some(energy) = Energy::from_fraction(fraction) {
                    assert_eq!(energy.on_a_scale_of_ten(), level, "{fraction}");
                }
            }

            if let Some(energy) = Energy::from_fraction(read.end) {
                assert_eq!(energy.on_a_scale_of_ten(), level + 1, "{}", read.end);
            }
        }

        for beats in [60, 127, 128, 199] {
            let read = Tempo::read_as(beats);
            let within = Tempo::from_bpm(read.start).map(Tempo::whole_beats);
            let past = Tempo::from_bpm(read.end).map(Tempo::whole_beats);

            assert_eq!(within, Some(beats));
            assert_eq!(past, Some(beats + 1));
        }
    }

    #[test]
    fn a_tempo_beside_another_is_a_few_per_cent_off_it_its_half_or_its_double() {
        let beside = Tempo::beside(124);
        let holds = |bpm: f32| beside.iter().any(|near| near.contains(&bpm));

        assert!(holds(124.0));
        assert!(holds(120.0));
        assert!(holds(128.5));
        assert!(holds(62.0));
        assert!(holds(248.0));
        assert!(holds(240.0));
        assert!(!holds(118.0));
        assert!(!holds(131.0));
        assert!(!holds(93.0));
        assert!(!holds(186.0));
    }
}
