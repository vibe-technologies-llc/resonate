use std::{
    fmt,
    sync::atomic::{AtomicUsize, Ordering},
};

use unic_langid::{CharacterDirection, LanguageIdentifier};

static SPOKEN: AtomicUsize = AtomicUsize::new(Language::English.index());

#[derive(Clone, Copy, Debug, Default, Hash, PartialEq, Eq, PartialOrd, Ord)]
pub enum Language {
    #[default]
    English,
    French,
    Hebrew,
}

impl Language {
    pub const ALL: [Self; 3] = [Self::English, Self::French, Self::Hebrew];
    pub const COUNT: usize = Self::ALL.len();

    pub const fn tag(self) -> &'static str {
        match self {
            Self::English => "en",
            Self::French => "fr",
            Self::Hebrew => "he",
        }
    }

    pub const fn endonym(self) -> &'static str {
        match self {
            Self::English => "English",
            Self::French => "Français",
            Self::Hebrew => "עברית",
        }
    }

    pub const fn by_tag(tag: &str) -> Self {
        match tag.as_bytes() {
            b"en" => Self::English,
            b"fr" => Self::French,
            b"he" => Self::Hebrew,
            _ => panic!("no language carries this tag"),
        }
    }

    pub fn parse(tag: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|language| language.tag().eq_ignore_ascii_case(tag))
    }

    pub fn is_right_to_left(self) -> bool {
        is_right_to_left(&self.identifier())
    }

    pub(crate) fn identifier(self) -> LanguageIdentifier {
        self.tag().parse().unwrap_or_default()
    }

    pub(crate) const fn index(self) -> usize {
        self as usize
    }
}

pub(crate) fn is_right_to_left(identifier: &LanguageIdentifier) -> bool {
    identifier.character_direction() == CharacterDirection::RTL
}

impl fmt::Display for Language {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.tag())
    }
}

#[derive(Clone, Copy, Debug, Default, Hash, PartialEq, Eq)]
pub enum LanguageChoice {
    #[default]
    System,
    Chosen(Language),
}

impl LanguageChoice {
    const SYSTEM: &str = "system";

    pub const ALL: [Self; 1 + Language::COUNT] = [
        Self::System,
        Self::Chosen(Language::English),
        Self::Chosen(Language::French),
        Self::Chosen(Language::Hebrew),
    ];

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::System => Self::SYSTEM,
            Self::Chosen(language) => language.tag(),
        }
    }

    pub fn parse(spelled: &str) -> Option<Self> {
        match spelled {
            Self::SYSTEM => Some(Self::System),
            tag => Language::parse(tag).map(Self::Chosen),
        }
    }

    pub fn language(self, the_listener_reads: &[String]) -> Language {
        match self {
            Self::System => negotiated(the_listener_reads),
            Self::Chosen(language) => language,
        }
    }
}

impl fmt::Display for LanguageChoice {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.as_str())
    }
}

pub fn negotiated(requested: &[impl AsRef<str>]) -> Language {
    requested
        .iter()
        .filter_map(|tag| primary_of(tag.as_ref()))
        .find_map(|primary| Language::parse(&primary))
        .unwrap_or_default()
}

const WITHDRAWN_TAGS: [(&str, &str); 1] = [("iw", "he")];

fn primary_of(tag: &str) -> Option<String> {
    let primary = tag.split(['-', '_', '.', '@']).next()?.to_ascii_lowercase();
    let current = WITHDRAWN_TAGS
        .iter()
        .find(|(withdrawn, _)| *withdrawn == primary)
        .map_or(primary, |(_, current)| (*current).to_owned());

    (!current.is_empty()).then_some(current)
}

pub fn speak(language: Language) {
    SPOKEN.store(language.index(), Ordering::Release);
}

pub fn spoken() -> Language {
    Language::ALL
        .get(SPOKEN.load(Ordering::Acquire))
        .copied()
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_choice_is_read_back_from_its_spelling() {
        for choice in LanguageChoice::ALL {
            assert_eq!(LanguageChoice::parse(choice.as_str()), Some(choice));
        }

        assert_eq!(LanguageChoice::parse("klingon"), None);
        assert_eq!(LanguageChoice::default(), LanguageChoice::System);
    }

    #[test]
    fn a_listener_is_answered_in_the_first_language_they_read_that_is_spoken_here() {
        assert_eq!(negotiated(&["en-GB", "ja-JP"]), Language::English);
        assert_eq!(
            negotiated(&["ja_JP.UTF-8", "en_US.UTF-8"]),
            Language::English
        );
        assert_eq!(negotiated(&["de-AT"]), Language::English);
        assert_eq!(
            negotiated(&["ja-JP", "fr_CA.UTF-8", "en"]),
            Language::French
        );
        assert_eq!(negotiated(&[] as &[&str]), Language::English);
    }

    #[test]
    fn a_hebrew_reader_is_answered_in_hebrew_under_either_of_its_codes() {
        assert_eq!(negotiated(&["he_IL.UTF-8"]), Language::Hebrew);
        assert_eq!(negotiated(&["iw_IL.UTF-8"]), Language::Hebrew);
        assert_eq!(negotiated(&["ja-JP", "he-IL", "fr"]), Language::Hebrew);
        assert_eq!(LanguageChoice::parse("iw"), None);
    }

    #[test]
    fn only_hebrew_is_written_right_to_left() {
        let right_to_left = Language::ALL
            .into_iter()
            .filter(|language| language.is_right_to_left())
            .collect::<Vec<_>>();

        assert_eq!(right_to_left, [Language::Hebrew]);
    }

    #[test]
    fn a_chosen_language_outranks_the_systems() {
        let reads = ["fr-CA".to_owned()];

        assert_eq!(
            LanguageChoice::Chosen(Language::English).language(&reads),
            Language::English
        );
        assert_eq!(LanguageChoice::System.language(&reads), Language::French);
    }

    #[test]
    fn every_language_is_found_by_its_tag() {
        for language in Language::ALL {
            assert_eq!(Language::by_tag(language.tag()), language);
            assert_eq!(Language::parse(language.tag()), Some(language));
            assert_eq!(Language::ALL[language.index()], language);
        }
    }
}
