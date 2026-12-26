use std::fmt;

use resonate_core::{Accent, Appearance, Following, TextSize, Theme};
use resonate_ui::{LabPage, LabView, Pane};
use resonate_words::{Language, RegionTag};

use crate::error::{Error, Result};

const THE_PALETTES_OWN: &str = "own";
const THE_SCENES_OWN: &str = "scene";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Switch {
    Pane,
    Page,
    View,
    Theme,
    Accent,
    TextSize,
    Language,
    Region,
}

impl Switch {
    pub const ALL: [Self; 8] = [
        Self::Pane,
        Self::Page,
        Self::View,
        Self::Theme,
        Self::Accent,
        Self::TextSize,
        Self::Language,
        Self::Region,
    ];

    pub const fn key(self) -> &'static str {
        match self {
            Self::Pane => "pane",
            Self::Page => "page",
            Self::View => "view",
            Self::Theme => "theme",
            Self::Accent => "accent",
            Self::TextSize => "text-size",
            Self::Language => "language",
            Self::Region => "region",
        }
    }

    pub fn by_key(key: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|switch| switch.key() == key)
    }

    pub fn spellings(self) -> Vec<String> {
        match self {
            Self::Pane => Pane::ALL.map(|pane| pane.as_str().to_owned()).to_vec(),
            Self::Page => LabPage::ALL.map(|page| page.as_str().to_owned()).to_vec(),
            Self::View => LabView::ALL.map(|view| view.as_str().to_owned()).to_vec(),
            Self::Theme => Theme::ALL.map(|theme| theme.as_str().to_owned()).to_vec(),
            Self::Accent => accents().map(accent_spelled).to_vec(),
            Self::TextSize => TextSize::ALL.map(|size| size.as_str().to_owned()).to_vec(),
            Self::Language => languages().map(language_spelled).to_vec(),
            Self::Region => RegionTag::OFFERED.map(|tag| tag.to_string()).to_vec(),
        }
    }
}

impl fmt::Display for Switch {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.key())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    Back,
    On,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Switches {
    pub pane: Pane,
    pub page: LabPage,
    pub view: LabView,
    pub theme: Theme,
    pub accent: Option<Accent>,
    pub text_size: TextSize,
    pub language: Option<Language>,
    pub region: RegionTag,
}

impl Switches {
    pub const AS_BUILT: Self = Self {
        pane: Pane::Tracks,
        page: LabPage::Listing,
        view: LabView::Window,
        theme: Appearance::DEFAULT.theme,
        accent: Appearance::DEFAULT.accent,
        text_size: Appearance::DEFAULT.text_size,
        language: None,
        region: RegionTag::OFFERED[0],
    };

    pub const fn appearance(&self) -> Appearance {
        Appearance {
            theme: self.theme,
            accent: self.accent,
            text_size: self.text_size,
            follows: Following {
                scheme: false,
                text: false,
            },
        }
    }

    pub fn spelled(&self, switch: Switch) -> String {
        match switch {
            Switch::Pane => self.pane.as_str().to_owned(),
            Switch::Page => self.page.as_str().to_owned(),
            Switch::View => self.view.as_str().to_owned(),
            Switch::Theme => self.theme.as_str().to_owned(),
            Switch::Accent => accent_spelled(self.accent),
            Switch::TextSize => self.text_size.as_str().to_owned(),
            Switch::Language => language_spelled(self.language),
            Switch::Region => self.region.to_string(),
        }
    }

    pub fn set(&mut self, switch: Switch, spelled: &str) -> Result<()> {
        let unspelled = || Error::Unspelled {
            switch,
            spelled: spelled.to_owned(),
        };

        match switch {
            Switch::Pane => self.pane = Pane::parse(spelled).ok_or_else(unspelled)?,
            Switch::Page => self.page = LabPage::parse(spelled).ok_or_else(unspelled)?,
            Switch::View => self.view = LabView::parse(spelled).ok_or_else(unspelled)?,
            Switch::Theme => self.theme = Theme::parse(spelled).ok_or_else(unspelled)?,

            Switch::Accent => {
                self.accent = accents()
                    .into_iter()
                    .find(|accent| accent_spelled(*accent) == spelled)
                    .ok_or_else(unspelled)?;
            }

            Switch::TextSize => {
                self.text_size = TextSize::parse(spelled).ok_or_else(unspelled)?;
            }

            Switch::Language => {
                self.language = languages()
                    .into_iter()
                    .find(|language| language_spelled(*language).eq_ignore_ascii_case(spelled))
                    .ok_or_else(unspelled)?;
            }

            Switch::Region => self.region = RegionTag::parse(spelled).ok_or_else(unspelled)?,
        }
        Ok(())
    }

    pub fn step(&mut self, switch: Switch, step: Step) {
        match switch {
            Switch::Pane => {
                self.pane = stepped(&Pane::ALL, self.pane, step);
                self.page = LabPage::Listing;
                self.view = LabView::Window;
            }

            Switch::Page => {
                self.page = stepped(&LabPage::ALL, self.page, step);
                self.view = LabView::Window;
            }

            Switch::View => self.view = stepped(&LabView::ALL, self.view, step),
            Switch::Theme => self.theme = stepped(&Theme::ALL, self.theme, step),
            Switch::Accent => self.accent = stepped(&accents(), self.accent, step),
            Switch::TextSize => self.text_size = stepped(&TextSize::ALL, self.text_size, step),
            Switch::Language => self.language = stepped(&languages(), self.language, step),
            Switch::Region => self.region = stepped(&RegionTag::OFFERED, self.region, step),
        }
    }

    pub fn spoken(&self, in_the_scene: Language) -> Language {
        self.language.unwrap_or(in_the_scene)
    }
}

fn stepped<T: Copy + PartialEq>(all: &[T], now: T, step: Step) -> T {
    let count = all.len();
    let at = all.iter().position(|held| *held == now);

    let next = match (at, step) {
        (Some(at), Step::On) => (at + 1) % count,
        (Some(at), Step::Back) => (at + count - 1) % count,
        (None, _) => 0,
    };

    all[next]
}

fn accents() -> [Option<Accent>; 1 + Accent::ALL.len()] {
    let mut all = [None; 1 + Accent::ALL.len()];

    for (slot, accent) in all.iter_mut().skip(1).zip(Accent::ALL) {
        *slot = Some(accent);
    }
    all
}

fn accent_spelled(accent: Option<Accent>) -> String {
    accent.map_or(THE_PALETTES_OWN, Accent::as_str).to_owned()
}

fn languages() -> [Option<Language>; 1 + Language::COUNT] {
    let mut all = [None; 1 + Language::COUNT];

    for (slot, language) in all.iter_mut().skip(1).zip(Language::ALL) {
        *slot = Some(language);
    }
    all
}

fn language_spelled(language: Option<Language>) -> String {
    language.map_or(THE_SCENES_OWN, Language::tag).to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_step_on_from_the_last_value_comes_round_to_the_first_and_back_again() {
        let mut switches = Switches {
            theme: Theme::HighContrastLight,
            ..Switches::AS_BUILT
        };

        switches.step(Switch::Theme, Step::On);

        assert_eq!(switches.theme, Theme::ALL[0]);

        switches.step(Switch::Theme, Step::Back);

        assert_eq!(switches.theme, Theme::HighContrastLight);
    }

    #[test]
    fn the_palettes_own_accent_and_the_scenes_own_language_are_steps_of_their_own() {
        let mut switches = Switches::AS_BUILT;

        switches.step(Switch::Accent, Step::On);
        switches.step(Switch::Language, Step::On);

        assert_eq!(switches.accent, Some(Accent::ALL[0]));
        assert_eq!(switches.language, Some(Language::ALL[0]));

        switches.step(Switch::Accent, Step::Back);
        switches.step(Switch::Language, Step::Back);

        assert_eq!(switches.accent, None);
        assert_eq!(switches.language, None);
        assert_eq!(switches.spelled(Switch::Accent), "own");
        assert_eq!(switches.spelled(Switch::Language), "scene");
    }

    #[test]
    fn a_step_to_another_pane_leaves_the_page_opened_in_the_last() {
        let mut switches = Switches {
            page: LabPage::Artist,
            ..Switches::AS_BUILT
        };

        switches.step(Switch::Pane, Step::On);

        assert_eq!(switches.page, LabPage::Listing);
    }

    #[test]
    fn a_region_offered_nowhere_steps_on_to_the_first_one_offered() {
        let mut switches = Switches {
            region: RegionTag::parse("ja-JP").expect("a region"),
            ..Switches::AS_BUILT
        };

        switches.step(Switch::Region, Step::On);

        assert_eq!(switches.region, RegionTag::OFFERED[0]);
    }

    #[test]
    fn every_value_a_switch_lists_is_one_it_takes_and_spells_back() {
        for switch in Switch::ALL {
            for spelled in switch.spellings() {
                let mut switches = Switches::AS_BUILT;

                switches
                    .set(switch, &spelled)
                    .unwrap_or_else(|error| panic!("{switch} takes {spelled}: {error}"));

                assert_eq!(switches.spelled(switch), spelled);
            }
        }
    }

    #[test]
    fn the_lab_never_follows_the_desktop_so_a_shot_is_the_same_on_every_machine() {
        let follows = Switches::AS_BUILT.appearance().follows;

        assert!(!follows.scheme && !follows.text);
    }

    #[test]
    fn a_language_is_the_scenes_own_until_one_is_chosen() {
        let chosen = Switches {
            language: Some(Language::French),
            ..Switches::AS_BUILT
        };

        assert_eq!(
            Switches::AS_BUILT.spoken(Language::Hebrew),
            Language::Hebrew
        );
        assert_eq!(chosen.spoken(Language::Hebrew), Language::French);
    }
}
