use std::fmt;

use crate::words;

const FNV_OFFSET_BASIS: u64 = 0xcbf2_9ce4_8422_2325;

const FNV_PRIME: u64 = 0x0100_0000_01b3;

#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq)]
pub enum Theme {
    Resonate,
    Graphite,
    Charcoal,
    Amoled,
    Midnight,
    Plum,
    RosePine,
    RosePineMoon,
    CatppuccinMocha,
    CatppuccinMacchiato,
    CatppuccinFrappe,
    Nord,
    GruvboxDark,
    TokyoNight,
    Dracula,
    OneDark,
    SolarizedDark,
    HighContrast,
    Light,
    HighContrastLight,
}

impl Theme {
    pub const ALL: [Self; 20] = [
        Self::Resonate,
        Self::Graphite,
        Self::Charcoal,
        Self::Amoled,
        Self::Midnight,
        Self::Plum,
        Self::RosePine,
        Self::RosePineMoon,
        Self::CatppuccinMocha,
        Self::CatppuccinMacchiato,
        Self::CatppuccinFrappe,
        Self::Nord,
        Self::GruvboxDark,
        Self::TokyoNight,
        Self::Dracula,
        Self::OneDark,
        Self::SolarizedDark,
        Self::HighContrast,
        Self::Light,
        Self::HighContrastLight,
    ];

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Resonate => "resonate",
            Self::Graphite => "graphite",
            Self::Charcoal => "charcoal",
            Self::Amoled => "amoled",
            Self::Midnight => "midnight",
            Self::Plum => "plum",
            Self::RosePine => "rose-pine",
            Self::RosePineMoon => "rose-pine-moon",
            Self::CatppuccinMocha => "catppuccin-mocha",
            Self::CatppuccinMacchiato => "catppuccin-macchiato",
            Self::CatppuccinFrappe => "catppuccin-frappe",
            Self::Nord => "nord",
            Self::GruvboxDark => "gruvbox-dark",
            Self::TokyoNight => "tokyo-night",
            Self::Dracula => "dracula",
            Self::OneDark => "one-dark",
            Self::SolarizedDark => "solarized-dark",
            Self::HighContrast => "high-contrast",
            Self::Light => "resonate-light",
            Self::HighContrastLight => "high-contrast-light",
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Resonate => "Resonate",
            Self::Graphite => "Graphite",
            Self::Charcoal => "Charcoal",
            Self::Amoled => "AMOLED",
            Self::Midnight => "Midnight",
            Self::Plum => "Plum",
            Self::RosePine => "Rosé Pine",
            Self::RosePineMoon => "Rosé Pine Moon",
            Self::CatppuccinMocha => "Catppuccin Mocha",
            Self::CatppuccinMacchiato => "Catppuccin Macchiato",
            Self::CatppuccinFrappe => "Catppuccin Frappé",
            Self::Nord => "Nord",
            Self::GruvboxDark => "Gruvbox Dark",
            Self::TokyoNight => "Tokyo Night",
            Self::Dracula => "Dracula",
            Self::OneDark => "One Dark",
            Self::SolarizedDark => "Solarized Dark",
            Self::HighContrast => "High Contrast",
            Self::Light => "Resonate Light",
            Self::HighContrastLight => "High Contrast Light",
        }
    }

    pub const fn ground(self) -> Ground {
        match self {
            Self::Light | Self::HighContrastLight => Ground::Light,
            _ => Ground::Dark,
        }
    }

    pub const fn counterpart(self) -> Self {
        match self {
            Self::HighContrast => Self::HighContrastLight,
            Self::HighContrastLight => Self::HighContrast,
            Self::Light => Self::Resonate,
            _ => Self::Light,
        }
    }

    pub fn on(self, ground: Ground) -> Self {
        if self.ground() == ground {
            self
        } else {
            self.counterpart()
        }
    }

    pub fn parse(text: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|theme| theme.as_str() == text)
    }
}

#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq)]
pub enum Ground {
    Dark,
    Light,
}

impl fmt::Display for Theme {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq)]
pub enum Accent {
    Mauve,
    Blue,
    Teal,
    Green,
    Amber,
    Peach,
    Red,
}

impl Accent {
    pub const ALL: [Self; 7] = [
        Self::Mauve,
        Self::Blue,
        Self::Teal,
        Self::Green,
        Self::Amber,
        Self::Peach,
        Self::Red,
    ];

    pub fn named_pair(name: &str) -> (Self, Self) {
        let hashed = name.bytes().fold(FNV_OFFSET_BASIS, |hashed, byte| {
            (hashed ^ u64::from(byte)).wrapping_mul(FNV_PRIME)
        });
        let accents = Self::ALL.len() as u64;

        let first = (hashed % accents) as usize;
        let apart = 1 + ((hashed / accents) % (accents - 1)) as usize;

        (
            Self::ALL[first],
            Self::ALL[(first + apart) % Self::ALL.len()],
        )
    }

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Mauve => "mauve",
            Self::Blue => "blue",
            Self::Teal => "teal",
            Self::Green => "green",
            Self::Amber => "amber",
            Self::Peach => "peach",
            Self::Red => "red",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Mauve => words::appearance::mauve(),
            Self::Blue => words::appearance::blue(),
            Self::Teal => words::appearance::teal(),
            Self::Green => words::appearance::green(),
            Self::Amber => words::appearance::amber(),
            Self::Peach => words::appearance::peach(),
            Self::Red => words::appearance::red(),
        }
    }

    pub fn parse(text: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|accent| accent.as_str() == text)
    }
}

impl fmt::Display for Accent {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq)]
pub enum TextSize {
    Small,
    Medium,
    Large,
    Larger,
    Largest,
}

impl TextSize {
    pub const ALL: [Self; 5] = [
        Self::Small,
        Self::Medium,
        Self::Large,
        Self::Larger,
        Self::Largest,
    ];

    pub const MIDDLING: f32 = 13.5;

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Small => "small",
            Self::Medium => "medium",
            Self::Large => "large",
            Self::Larger => "larger",
            Self::Largest => "largest",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Small => words::appearance::small(),
            Self::Medium => words::appearance::medium(),
            Self::Large => words::appearance::large(),
            Self::Larger => words::appearance::larger(),
            Self::Largest => words::appearance::largest(),
        }
    }

    pub const fn root(self) -> f32 {
        match self {
            Self::Small => 12.0,
            Self::Medium => Self::MIDDLING,
            Self::Large => 15.5,
            Self::Larger => 19.0,
            Self::Largest => 27.0,
        }
    }

    pub fn scale(self) -> f32 {
        self.root() / Self::MIDDLING
    }

    pub fn nearest(scale: f32) -> Self {
        Self::ALL
            .into_iter()
            .min_by(|first, second| {
                (first.scale() - scale)
                    .abs()
                    .total_cmp(&(second.scale() - scale).abs())
            })
            .unwrap_or(Self::Medium)
    }

    pub fn parse(text: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|size| size.as_str() == text)
    }
}

impl fmt::Display for TextSize {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

#[derive(Clone, Copy, Debug, Default, Hash, PartialEq, Eq)]
pub enum ArtistsDrawn {
    #[default]
    Grid,
    List,
}

impl ArtistsDrawn {
    pub const ALL: [Self; 2] = [Self::Grid, Self::List];

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Grid => "grid",
            Self::List => "list",
        }
    }

    pub fn parse(text: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|drawn| drawn.as_str() == text)
    }
}

#[derive(Clone, Copy, Debug, Default, Hash, PartialEq, Eq)]
pub enum ScrollbarMode {
    Shown,
    #[default]
    AutoHidden,
    Hidden,
}

impl ScrollbarMode {
    pub const ALL: [Self; 3] = [Self::Shown, Self::AutoHidden, Self::Hidden];

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Shown => "shown",
            Self::AutoHidden => "auto-hide",
            Self::Hidden => "hidden",
        }
    }

    pub const fn of_a_switch(drawn: bool) -> Self {
        if drawn { Self::Shown } else { Self::Hidden }
    }

    pub fn parse(text: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|mode| mode.as_str() == text)
    }
}

impl fmt::Display for ScrollbarMode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

macro_rules! spoken {
    ($name:ident { $($variant:ident => $spelt:literal),+ $(,)? }) => {
        impl $name {
            pub const ALL: [Self; [$(Self::$variant),+].len()] = [$(Self::$variant),+];

            pub const fn as_str(self) -> &'static str {
                match self {
                    $(Self::$variant => $spelt),+
                }
            }

            pub fn parse(text: &str) -> Option<Self> {
                Self::ALL.into_iter().find(|held| held.as_str() == text)
            }
        }

        impl fmt::Display for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str(self.as_str())
            }
        }
    };
}

#[derive(Clone, Copy, Debug, Default, Hash, PartialEq, Eq)]
pub enum SpectrumTilt {
    Flat,
    #[default]
    Pink,
    Steep,
}

spoken!(SpectrumTilt { Flat => "flat", Pink => "pink", Steep => "steep" });

impl SpectrumTilt {
    pub const fn db_per_octave(self) -> f32 {
        match self {
            Self::Flat => 0.0,
            Self::Pink => 3.0,
            Self::Steep => 4.5,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, Hash, PartialEq, Eq)]
pub enum SpectrumFloor {
    Shallow,
    #[default]
    Middling,
    Deep,
}

spoken!(SpectrumFloor { Shallow => "60", Middling => "78", Deep => "96" });

impl SpectrumFloor {
    pub const fn db(self) -> f32 {
        match self {
            Self::Shallow => -60.0,
            Self::Middling => -78.0,
            Self::Deep => -96.0,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, Hash, PartialEq, Eq)]
pub enum SpectrumBands {
    Thirds,
    #[default]
    Sixths,
    Twelfths,
}

spoken!(SpectrumBands { Thirds => "thirds", Sixths => "sixths", Twelfths => "twelfths" });

impl SpectrumBands {
    pub const fn per_octave(self) -> f64 {
        match self {
            Self::Thirds => 3.0,
            Self::Sixths => 6.0,
            Self::Twelfths => 12.0,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, Hash, PartialEq, Eq)]
pub enum SpectrumFalls {
    Slowly,
    #[default]
    Middling,
    Quickly,
}

spoken!(SpectrumFalls { Slowly => "slowly", Middling => "middling", Quickly => "quickly" });

impl SpectrumFalls {
    pub const fn db_per_second(self) -> f32 {
        match self {
            Self::Slowly => 20.0,
            Self::Middling => 40.0,
            Self::Quickly => 80.0,
        }
    }

    pub const fn peak_db_per_second(self) -> f32 {
        self.db_per_second() / 2.0
    }
}

#[derive(Clone, Copy, Debug, Default, Hash, PartialEq, Eq)]
pub struct Spectral {
    pub tilt: SpectrumTilt,
    pub floor: SpectrumFloor,
    pub bands: SpectrumBands,
    pub falls: SpectrumFalls,
}

#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq)]
pub struct Following {
    pub scheme: bool,
    pub text: bool,
}

impl Following {
    pub const BOTH: Self = Self {
        scheme: true,
        text: true,
    };
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct DesktopLook {
    pub ground: Option<Ground>,
    pub text_scale: Option<f32>,
}

#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq)]
pub struct Appearance {
    pub theme: Theme,
    pub accent: Option<Accent>,
    pub text_size: TextSize,
    pub follows: Following,
}

impl Appearance {
    pub const DEFAULT: Self = Self {
        theme: Theme::Resonate,
        accent: None,
        text_size: TextSize::Medium,
        follows: Following::BOTH,
    };

    pub fn seen_by(self, look: DesktopLook) -> Self {
        let theme = match look.ground {
            Some(ground) if self.follows.scheme => self.theme.on(ground),
            _ => self.theme,
        };
        let text_size = match look.text_scale {
            Some(scale) if self.follows.text => TextSize::nearest(scale),
            _ => self.text_size,
        };

        Self {
            theme,
            text_size,
            ..self
        }
    }
}

impl Default for Appearance {
    fn default() -> Self {
        Self::DEFAULT
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_theme_reads_back_from_the_name_it_is_written_under() {
        for theme in Theme::ALL {
            assert_eq!(Theme::parse(theme.as_str()), Some(theme));
        }
    }

    #[test]
    fn a_name_is_grounded_in_two_different_accents_and_the_same_two_every_time() {
        for name in ["Progressive Rock", "The Orbiters", "", "Trip Hop", "Jazz"] {
            let (from, to) = Accent::named_pair(name);

            assert_ne!(from, to, "{name} was grounded in one accent");
            assert_eq!(
                Accent::named_pair(name),
                (from, to),
                "{name} moved between reads"
            );
        }
    }

    #[test]
    fn every_accent_reads_back_from_the_name_it_is_written_under() {
        for accent in Accent::ALL {
            assert_eq!(Accent::parse(accent.as_str()), Some(accent));
        }
    }

    #[test]
    fn every_text_size_reads_back_from_the_name_it_is_written_under() {
        for size in TextSize::ALL {
            assert_eq!(TextSize::parse(size.as_str()), Some(size));
        }
    }

    #[test]
    fn every_scrollbar_mode_reads_back_from_the_name_it_is_written_under() {
        for mode in ScrollbarMode::ALL {
            assert_eq!(ScrollbarMode::parse(mode.as_str()), Some(mode));
        }

        assert_eq!(ScrollbarMode::parse("sometimes"), None);
    }

    #[test]
    fn every_spectrum_reading_is_read_back_from_the_word_it_is_written_as() {
        for tilt in SpectrumTilt::ALL {
            assert_eq!(SpectrumTilt::parse(tilt.as_str()), Some(tilt));
        }

        for floor in SpectrumFloor::ALL {
            assert_eq!(SpectrumFloor::parse(floor.as_str()), Some(floor));
        }

        for bands in SpectrumBands::ALL {
            assert_eq!(SpectrumBands::parse(bands.as_str()), Some(bands));
        }

        for falls in SpectrumFalls::ALL {
            assert_eq!(SpectrumFalls::parse(falls.as_str()), Some(falls));
        }

        assert_eq!(SpectrumFloor::parse("-78"), None);
        assert_eq!(Spectral::default().tilt.db_per_octave(), 3.0);
        assert_eq!(Spectral::default().floor.db(), -78.0);
    }

    #[test]
    fn a_palette_of_its_own_is_what_an_appearance_naming_no_accent_asks_for() {
        assert_eq!(Appearance::DEFAULT.accent, None);
    }

    #[test]
    fn a_name_no_theme_accent_or_size_claims_reads_as_nothing() {
        assert_eq!(Theme::parse("solarized"), None);
        assert_eq!(Accent::parse("chartreuse"), None);
        assert_eq!(TextSize::parse("enormous"), None);
    }

    #[test]
    fn no_two_themes_accents_or_sizes_share_a_name() {
        for theme in Theme::ALL {
            let sharing = Theme::ALL
                .into_iter()
                .filter(|other| other.as_str() == theme.as_str())
                .count();

            assert_eq!(sharing, 1, "{theme} is written under a name another claims");
        }

        for accent in Accent::ALL {
            let sharing = Accent::ALL
                .into_iter()
                .filter(|other| other.as_str() == accent.as_str())
                .count();

            assert_eq!(
                sharing, 1,
                "{accent} is written under a name another claims"
            );
        }

        for size in TextSize::ALL {
            let sharing = TextSize::ALL
                .into_iter()
                .filter(|other| other.as_str() == size.as_str())
                .count();

            assert_eq!(sharing, 1, "{size} is written under a name another claims");
        }
    }

    #[test]
    fn the_middling_size_is_the_one_every_other_is_measured_against() {
        assert_eq!(TextSize::Medium.root(), TextSize::MIDDLING);
        assert_eq!(TextSize::Medium.scale(), 1.0);
        assert!(TextSize::Small.scale() < 1.0);
        assert!(TextSize::Large.scale() > 1.0);
    }

    #[test]
    fn each_size_is_drawn_larger_than_the_one_before_it() {
        for pair in TextSize::ALL.windows(2) {
            assert!(
                pair[0].root() < pair[1].root(),
                "{} is not larger than {}",
                pair[1],
                pair[0]
            );
        }
    }

    #[test]
    fn the_larger_size_is_at_least_a_third_again_the_middling_one() {
        assert!(TextSize::Larger.scale() >= 4.0 / 3.0);
    }

    #[test]
    fn the_largest_size_is_twice_the_middling_one() {
        assert_eq!(TextSize::Largest.scale(), 2.0);
    }

    #[test]
    fn every_theme_has_a_counterpart_on_the_other_ground_that_leads_back_to_a_theme_of_this_one() {
        for theme in Theme::ALL {
            let counterpart = theme.counterpart();

            assert_ne!(counterpart.ground(), theme.ground(), "{theme}");
            assert_eq!(
                counterpart.counterpart().ground(),
                theme.ground(),
                "{theme}"
            );
        }

        assert_eq!(Theme::HighContrast.counterpart(), Theme::HighContrastLight);
        assert_eq!(Theme::HighContrastLight.counterpart(), Theme::HighContrast);
        assert_eq!(Theme::Nord.counterpart(), Theme::Light);
        assert_eq!(Theme::Light.counterpart(), Theme::Resonate);
    }

    #[test]
    fn a_theme_on_its_own_ground_is_worn_as_it_is_and_on_the_other_as_its_counterpart() {
        assert_eq!(Theme::Nord.on(Ground::Dark), Theme::Nord);
        assert_eq!(Theme::Nord.on(Ground::Light), Theme::Light);
        assert_eq!(Theme::Light.on(Ground::Light), Theme::Light);
        assert_eq!(Theme::Light.on(Ground::Dark), Theme::Resonate);
        assert_eq!(
            Theme::HighContrast.on(Ground::Light),
            Theme::HighContrastLight
        );
    }

    #[test]
    fn the_desktop_is_heard_only_where_the_appearance_follows_it() {
        let light_and_large = DesktopLook {
            ground: Some(Ground::Light),
            text_scale: Some(1.5),
        };
        let following = Appearance::DEFAULT.seen_by(light_and_large);
        let alone = Appearance {
            follows: Following {
                scheme: false,
                text: false,
            },
            ..Appearance::DEFAULT
        }
        .seen_by(light_and_large);

        assert_eq!(following.theme, Theme::Light);
        assert_eq!(following.text_size, TextSize::Larger);
        assert_eq!(alone.theme, Theme::Resonate);
        assert_eq!(alone.text_size, TextSize::Medium);
    }

    #[test]
    fn a_desktop_that_says_nothing_leaves_the_chosen_look() {
        let chosen = Appearance {
            theme: Theme::Nord,
            text_size: TextSize::Large,
            ..Appearance::DEFAULT
        };

        assert_eq!(chosen.seen_by(DesktopLook::default()), chosen);
    }

    #[test]
    fn a_text_scale_is_worn_as_the_nearest_size_and_never_past_the_ends() {
        assert_eq!(TextSize::nearest(1.0), TextSize::Medium);
        assert_eq!(TextSize::nearest(0.5), TextSize::Small);
        assert_eq!(TextSize::nearest(1.25), TextSize::Large);
        assert_eq!(TextSize::nearest(1.5), TextSize::Larger);
        assert_eq!(TextSize::nearest(3.0), TextSize::Largest);

        for size in TextSize::ALL {
            assert_eq!(TextSize::nearest(size.scale()), size);
        }
    }

    #[test]
    fn high_contrast_is_a_theme_read_back_from_its_name() {
        assert_eq!(Theme::parse("high-contrast"), Some(Theme::HighContrast));
        assert_eq!(Theme::HighContrast.label(), "High Contrast");
    }
}
