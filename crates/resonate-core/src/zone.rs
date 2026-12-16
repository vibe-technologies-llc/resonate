use std::{fmt, num::NonZeroU32};

use crate::{PlaybackSpeed, Volume, words};

#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq, PartialOrd, Ord)]
pub struct ZoneId(NonZeroU32);

impl ZoneId {
    pub const FIRST: Self = Self(NonZeroU32::MIN);

    pub const fn new(raw: u32) -> Option<Self> {
        match NonZeroU32::new(raw) {
            Some(raw) => Some(Self(raw)),
            None => None,
        }
    }

    pub const fn get(self) -> u32 {
        self.0.get()
    }

    pub const fn is_first(self) -> bool {
        self.0.get() == 1
    }

    pub const fn after(self) -> Option<Self> {
        match self.0.checked_add(1) {
            Some(next) => Some(Self(next)),
            None => None,
        }
    }
}

impl fmt::Display for ZoneId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.get())
    }
}

pub const LONGEST_ZONE_NAME: usize = 64;

#[derive(Clone, Debug, Hash, PartialEq, Eq)]
pub struct ZoneName(Box<str>);

impl ZoneName {
    pub fn given(name: &str) -> Option<Self> {
        let kept: String = name
            .trim()
            .chars()
            .filter(|letter| !letter.is_control())
            .take(LONGEST_ZONE_NAME)
            .collect();
        let kept = kept.trim();

        (!kept.is_empty()).then(|| Self(kept.into()))
    }

    pub fn first_given_to(zone: ZoneId) -> Self {
        Self(words::zone::first_given(zone.to_string()).into())
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for ZoneName {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct KeptZone {
    pub id: ZoneId,
    pub name: ZoneName,
    pub device: Option<Box<str>>,
    pub volume: Option<Volume>,
    pub speed: Option<PlaybackSpeed>,
    pub sing_along: Option<bool>,
}

#[derive(Clone, Copy, Debug, Default, Hash, PartialEq, Eq)]
pub enum RemoteTrust {
    #[default]
    Everything,
    Transport,
    Nothing,
}

pub fn remote_trust_title() -> &'static str {
    words::zone::remote_trust_title()
}

pub fn remote_trust_asked() -> &'static str {
    words::zone::remote_trust_asked()
}

pub fn remote_trust_told() -> &'static str {
    words::zone::remote_trust_told()
}

impl RemoteTrust {
    pub const ALL: [Self; 3] = [Self::Everything, Self::Transport, Self::Nothing];

    pub fn label(self) -> &'static str {
        match self {
            Self::Everything => words::zone::everything(),
            Self::Transport => words::zone::playback_only(),
            Self::Nothing => words::zone::nothing(),
        }
    }

    pub fn meaning(self) -> &'static str {
        match self {
            Self::Everything => words::zone::everything_means(),
            Self::Transport => words::zone::playback_only_means(),
            Self::Nothing => words::zone::nothing_means(),
        }
    }

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Everything => "everything",
            Self::Transport => "transport",
            Self::Nothing => "nothing",
        }
    }

    pub fn parse(text: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|trust| trust.as_str() == text)
    }

    pub const fn shows(self) -> bool {
        !matches!(self, Self::Nothing)
    }

    pub const fn edits_the_queue(self) -> bool {
        matches!(self, Self::Everything)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_zone_is_numbered_from_one_and_named_by_its_number_until_renamed() {
        let second = ZoneId::FIRST.after().expect("a second zone");

        assert!(ZoneId::FIRST.is_first());
        assert!(!second.is_first());
        assert_eq!(second.get(), 2);
        assert_eq!(ZoneId::new(0), None);
        assert_eq!(ZoneName::first_given_to(second).as_str(), "Zone 2");
    }

    #[test]
    fn a_name_given_is_trimmed_held_to_one_line_and_cut_and_a_blank_one_is_none() {
        let long = "a".repeat(LONGEST_ZONE_NAME + 10);

        assert_eq!(ZoneName::given("   "), None);
        assert_eq!(
            ZoneName::given("  Living\u{7}room ").map(|name| name.as_str().to_owned()),
            Some("Livingroom".to_owned())
        );
        assert_eq!(
            ZoneName::given(&long).map(|name| name.as_str().chars().count()),
            Some(LONGEST_ZONE_NAME)
        );
    }

    #[test]
    fn a_name_of_nothing_but_control_characters_is_none() {
        for name in ["\u{7}", " \u{7}\u{1b} ", "\u{7} \u{7}", "\t\n"] {
            assert_eq!(ZoneName::given(name), None, "{name:?}");
        }

        assert_eq!(
            ZoneName::given("\u{7} Den").map(|name| name.as_str().to_owned()),
            Some("Den".to_owned())
        );
    }
}
