use std::fmt;

#[derive(Clone, Copy, Debug, Default, Hash, PartialEq, Eq)]
pub enum SpotifyQuality {
    #[default]
    Spotifys,
    Normal,
    High,
    VeryHigh,
    Lossless,
}

impl SpotifyQuality {
    pub const ALL: [Self; 5] = [
        Self::Spotifys,
        Self::Normal,
        Self::High,
        Self::VeryHigh,
        Self::Lossless,
    ];

    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Spotifys => "spotifys",
            Self::Normal => "normal",
            Self::High => "high",
            Self::VeryHigh => "very-high",
            Self::Lossless => "lossless",
        }
    }

    #[must_use]
    pub fn parse(text: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|quality| quality.as_str() == text)
    }
}

impl fmt::Display for SpotifyQuality {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_quality_reads_back_from_its_spelling_and_an_unknown_one_reads_as_none() {
        for quality in SpotifyQuality::ALL {
            assert_eq!(SpotifyQuality::parse(quality.as_str()), Some(quality));
        }

        assert_eq!(SpotifyQuality::parse("studio"), None);
        assert_eq!(SpotifyQuality::default(), SpotifyQuality::Spotifys);
    }
}
