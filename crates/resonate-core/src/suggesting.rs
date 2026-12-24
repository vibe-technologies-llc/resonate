#[derive(Clone, Copy, Debug, Default, Hash, PartialEq, Eq, PartialOrd, Ord)]
pub enum SuggestionAlgorithm {
    #[default]
    Resonate,
    Tidal,
    YoutubeMusic,
}

impl SuggestionAlgorithm {
    pub const ALL: [Self; 3] = [Self::Resonate, Self::Tidal, Self::YoutubeMusic];

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Resonate => "resonate",
            Self::Tidal => "tidal",
            Self::YoutubeMusic => "youtube-music",
        }
    }

    pub fn parse(text: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|algorithm| algorithm.as_str() == text)
    }

    pub const fn title(self) -> &'static str {
        match self {
            Self::Resonate => "Resonate",
            Self::Tidal => "TIDAL",
            Self::YoutubeMusic => "YouTube Music",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_algorithm_reads_back_from_its_spelling_and_resonates_own_is_the_default() {
        for algorithm in SuggestionAlgorithm::ALL {
            assert_eq!(
                SuggestionAlgorithm::parse(algorithm.as_str()),
                Some(algorithm)
            );
        }

        assert_eq!(SuggestionAlgorithm::parse("Tidal"), None);
        assert_eq!(
            SuggestionAlgorithm::default(),
            SuggestionAlgorithm::Resonate
        );
    }
}
