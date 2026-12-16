use std::cmp::Ordering;

use resonate_core::MusicalKey;

use crate::{Compare, Condition, Search, Term};

const HALF: f64 = 0.5;
const DOUBLE: f64 = 2.0;

#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq, PartialOrd, Ord)]
pub enum KeyStep {
    Same,
    Beside,
    Apart,
    Unheard,
}

impl KeyStep {
    pub fn between(seed: MusicalKey, held: Option<MusicalKey>) -> Self {
        match held {
            None => Self::Unheard,
            Some(held) if held == seed => Self::Same,
            Some(held) if seed.neighbours().contains(&held) => Self::Beside,
            Some(_) => Self::Apart,
        }
    }

    pub const fn rank(self) -> u8 {
        match self {
            Self::Same => 0,
            Self::Beside => 1,
            Self::Apart => 2,
            Self::Unheard => 3,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct HeardFigures {
    pub key: Option<MusicalKey>,
    pub tempo: Option<f64>,
}

#[derive(Clone, Copy, Debug, Default, Hash, PartialEq, Eq)]
pub struct Tuning {
    pub key: Option<MusicalKey>,
    pub bpm: Option<u16>,
}

impl Tuning {
    pub fn of(search: &Search) -> Self {
        let mut tuning = Self::default();

        let terms = search
            .clauses
            .iter()
            .flat_map(|clause| &clause.any)
            .filter(|asked| !asked.denied)
            .flat_map(|asked| &asked.all)
            .filter_map(|condition| match condition {
                Condition::Term(term) => Some(*term),
                Condition::Word(_) => None,
            });

        for term in terms {
            match term {
                Term::Key { key, .. } | Term::KeyBeside { key, .. } => {
                    tuning.key.get_or_insert(key);
                }

                Term::TempoBeside { bpm }
                | Term::Tempo {
                    compare: Compare::Exactly,
                    bpm,
                } => {
                    tuning.bpm.get_or_insert(bpm);
                }

                _ => {}
            }
        }
        tuning
    }

    pub fn of_text(text: Option<&str>) -> Self {
        text.map(|text| Self::of(&Search::read(text)))
            .unwrap_or_default()
    }

    pub fn nearer(self, one: HeardFigures, other: HeardFigures) -> Ordering {
        let by_key = self.key.map_or(Ordering::Equal, |seed| {
            KeyStep::between(seed, one.key).cmp(&KeyStep::between(seed, other.key))
        });

        by_key.then_with(|| {
            self.bpm.map_or(Ordering::Equal, |bpm| {
                let apart = |heard: HeardFigures| heard.tempo.map(|tempo| tempo_apart(bpm, tempo));

                match (apart(one), apart(other)) {
                    (Some(one), Some(other)) => one.total_cmp(&other),
                    (Some(_), None) => Ordering::Less,
                    (None, Some(_)) => Ordering::Greater,
                    (None, None) => Ordering::Equal,
                }
            })
        })
    }
}

pub(crate) fn tempo_centres(bpm: u16) -> [f64; 3] {
    let beats = f64::from(bpm);

    [beats * HALF, beats, beats * DOUBLE]
}

fn tempo_apart(bpm: u16, tempo: f64) -> f64 {
    let whole_beats = tempo.round();

    tempo_centres(bpm)
        .into_iter()
        .map(|centre| (whole_beats - centre).abs() / centre)
        .fold(f64::INFINITY, f64::min)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(spelled: &str) -> MusicalKey {
        MusicalKey::parse(spelled).expect("a key the reader knows")
    }

    #[test]
    fn a_seed_is_the_first_key_and_tempo_the_query_asks_for_and_never_one_it_denies() {
        let tuned = |text: &str| Tuning::of_text(Some(text));

        assert_eq!(
            tuned("key:~8A bpm:~124"),
            Tuning {
                key: Some(key("Am")),
                bpm: Some(124),
            }
        );
        assert_eq!(
            tuned("artist:ada key:C bpm:90 key:Am"),
            Tuning {
                key: Some(key("C")),
                bpm: Some(90),
            }
        );
        assert_eq!(tuned("-key:~8A bpm:>120"), Tuning::default());
        assert_eq!(tuned("artist:ada"), Tuning::default());
        assert_eq!(Tuning::of_text(None), Tuning::default());
    }

    #[test]
    fn the_same_key_leads_its_neighbours_round_the_wheel_and_then_every_other_key() {
        let seed = key("8A");

        assert_eq!(KeyStep::between(seed, Some(key("Am"))), KeyStep::Same);

        for beside in ["8B", "7A", "9A"] {
            assert_eq!(
                KeyStep::between(seed, Some(key(beside))),
                KeyStep::Beside,
                "{beside}"
            );
        }

        assert_eq!(KeyStep::between(seed, Some(key("10A"))), KeyStep::Apart);
        assert_eq!(KeyStep::between(seed, None), KeyStep::Unheard);
        assert!(KeyStep::Same < KeyStep::Beside);
        assert!(KeyStep::Beside < KeyStep::Apart);
        assert!(KeyStep::Apart < KeyStep::Unheard);
    }

    #[test]
    fn a_tempo_is_as_near_at_its_half_or_double_and_measured_in_whole_beats() {
        assert_eq!(tempo_apart(124, 124.3), 0.0);
        assert_eq!(tempo_apart(124, 62.0), 0.0);
        assert_eq!(tempo_apart(124, 248.4), 0.0);
        assert!(tempo_apart(124, 126.0) < tempo_apart(124, 130.0));
        assert_eq!(tempo_apart(124, 63.0), tempo_apart(124, 126.0));
        assert!(tempo_apart(124, 63.0) < tempo_apart(124, 127.0));
    }

    #[test]
    fn a_row_nearer_the_key_leads_whatever_its_tempo_and_an_unheard_tempo_comes_last() {
        let tuning = Tuning {
            key: Some(key("8A")),
            bpm: Some(124),
        };
        let heard = |spelled: &str, tempo: Option<f64>| HeardFigures {
            key: Some(key(spelled)),
            tempo,
        };

        assert_eq!(
            tuning.nearer(heard("Am", Some(140.0)), heard("Em", Some(124.0))),
            Ordering::Less
        );
        assert_eq!(
            tuning.nearer(heard("Em", Some(126.0)), heard("Dm", Some(121.0))),
            Ordering::Less
        );
        assert_eq!(
            tuning.nearer(heard("Am", None), heard("Am", Some(200.0))),
            Ordering::Greater
        );
        assert_eq!(
            tuning.nearer(heard("Am", Some(124.2)), heard("Am", Some(123.8))),
            Ordering::Equal
        );
        assert_eq!(
            Tuning::default().nearer(heard("Am", Some(124.0)), heard("F#", None)),
            Ordering::Equal
        );
    }
}
