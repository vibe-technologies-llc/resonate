use std::path::PathBuf;
#[cfg(target_os = "linux")]
use std::{num::NonZeroU32, str::FromStr};

use clap::{Args, Parser, Subcommand};
use resonate_lab::SceneName;

#[cfg(target_os = "linux")]
use crate::{
    error::Error,
    references::{self, Reference},
};
use crate::{
    error::Result,
    switches::{Switch, Switches},
};

pub const SETTLES_WITHIN_SECONDS: u64 = 30;
#[cfg(target_os = "linux")]
pub const SCREEN_SIZE: &str = "1280x820";

#[derive(Debug, Parser)]
#[command(
    name = "ui-lab",
    about = "Open Resonate's window on a lab scene, with live switches, or shoot one to a PNG",
    args_conflicts_with_subcommands = true
)]
pub struct Grammar {
    #[command(subcommand)]
    pub command: Option<Command>,
    #[command(flatten)]
    pub opening: Opening,
}

#[derive(Debug, Subcommand)]
pub enum Command {
    #[command(about = "Name every scene and what each switch takes")]
    List,
    #[cfg(target_os = "linux")]
    #[command(
        about = "Draw a scene in a hosted virtual KWin and write the screen to a PNG, away from the live session"
    )]
    Shoot(Box<Shooting>),
    #[cfg(target_os = "linux")]
    #[command(
        about = "Shoot every reference again and compare each with the picture recorded, marking what changed"
    )]
    Check(Checking),
    #[cfg(target_os = "linux")]
    #[command(about = "Shoot the references and keep each as the picture a check compares with")]
    Record(Referencing),
}

#[derive(Debug, Args)]
pub struct Opening {
    #[arg(help = "The scene to open; the one last shown when none is named")]
    pub scene: Option<SceneName>,
    #[command(flatten)]
    pub switched: Switched,
    #[arg(
        long,
        help = "Start from the switches as built rather than the ones last shown"
    )]
    pub fresh: bool,
    #[arg(long, hide = true, value_name = "FILE")]
    pub ready: Option<PathBuf>,
    #[arg(long, hide = true, value_name = "SECONDS", default_value_t = SETTLES_WITHIN_SECONDS)]
    pub settle_within: u64,
}

#[derive(Clone, Debug, Default, Args)]
pub struct Switched {
    #[arg(long, help = "The pane shown over the scene, as `tracks` or `lyrics`")]
    pub pane: Option<String>,
    #[arg(
        long,
        help = "The first `album`, `artist` or `playlist` opened over the pane, or `listing` for none"
    )]
    pub page: Option<String>,
    #[arg(
        long,
        help = "The `window`, or the full-screen `listening` view over it"
    )]
    pub view: Option<String>,
    #[arg(long, help = "The theme worn, as `resonate` or `nord`")]
    pub theme: Option<String>,
    #[arg(long, help = "The accent worn, or `own` for the palette's own")]
    pub accent: Option<String>,
    #[arg(long, help = "The text size, `small` to `largest`")]
    pub text_size: Option<String>,
    #[arg(
        long,
        help = "The language spoken, as `he`, or `scene` for the scene's own"
    )]
    pub language: Option<String>,
    #[arg(
        long,
        help = "The region figures and dates are written for, as `de-DE`"
    )]
    pub region: Option<String>,
}

impl Switched {
    pub fn named(&self) -> [(Switch, Option<&str>); Switch::ALL.len()] {
        Switch::ALL.map(|switch| {
            let named = match switch {
                Switch::Pane => &self.pane,
                Switch::Page => &self.page,
                Switch::View => &self.view,
                Switch::Theme => &self.theme,
                Switch::Accent => &self.accent,
                Switch::TextSize => &self.text_size,
                Switch::Language => &self.language,
                Switch::Region => &self.region,
            };

            (switch, named.as_deref())
        })
    }

    pub fn over(&self, mut switches: Switches) -> Result<Switches> {
        for (switch, named) in self.named() {
            if let Some(spelled) = named {
                switches.set(switch, spelled)?;
            }
        }
        Ok(switches)
    }

    pub fn spelled(&self) -> Vec<String> {
        self.named()
            .into_iter()
            .filter_map(|(switch, named)| named.map(|spelled| format!("--{switch}={spelled}")))
            .collect()
    }
}

#[cfg(target_os = "linux")]
#[derive(Debug, Args)]
pub struct Shooting {
    #[arg(help = "The scene to shoot")]
    pub scene: SceneName,
    #[arg(long, value_name = "FILE", help = "The PNG written")]
    pub out: PathBuf,
    #[command(flatten)]
    pub switched: Switched,
    #[arg(
        long,
        value_name = "WIDTHxHEIGHT",
        default_value = SCREEN_SIZE,
        help = "The size of the hosted screen, which the window fills"
    )]
    pub size: ScreenSize,
    #[arg(
        long,
        value_name = "SECONDS",
        default_value_t = SETTLES_WITHIN_SECONDS,
        help = "How long the scene is given to settle before the shot fails"
    )]
    pub settle_within: u64,
    #[arg(long, hide = true, value_name = "DIR")]
    pub hosted_in: Option<PathBuf>,
}

#[cfg(target_os = "linux")]
#[derive(Debug, Args)]
pub struct Referencing {
    #[arg(
        value_name = "REFERENCE",
        help = "The references to shoot, by name (ui-lab list names them); every one when none is named"
    )]
    pub named: Vec<Reference>,
    #[arg(
        long,
        value_name = "DIR",
        default_value = references::FOLDER,
        help = "The folder the references are kept in"
    )]
    pub references: PathBuf,
}

#[cfg(target_os = "linux")]
#[derive(Debug, Args)]
pub struct Checking {
    #[command(flatten)]
    pub referencing: Referencing,
    #[arg(
        long,
        value_name = "LEVELS",
        default_value_t = references::CHANNEL_TOLERANCE,
        help = "How far a pixel's red, green or blue may stray from the reference before it counts as changed"
    )]
    pub channel_tolerance: u8,
    #[arg(
        long,
        value_name = "PIXELS",
        default_value_t = references::PIXELS_TOLERATED,
        help = "How many changed pixels a shot may hold and still pass"
    )]
    pub pixels_tolerated: u64,
}

#[cfg(target_os = "linux")]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ScreenSize {
    pub width: NonZeroU32,
    pub height: NonZeroU32,
}

#[cfg(target_os = "linux")]
impl FromStr for ScreenSize {
    type Err = Error;

    fn from_str(spelled: &str) -> Result<Self> {
        let unreadable = || Error::UnreadableSize {
            spelled: spelled.to_owned(),
        };
        let (width, height) = spelled.split_once('x').ok_or_else(unreadable)?;

        Ok(Self {
            width: width.trim().parse().map_err(|_| unreadable())?,
            height: height.trim().parse().map_err(|_| unreadable())?,
        })
    }
}

#[cfg(test)]
mod tests {
    use clap::CommandFactory as _;
    use resonate_core::{Accent, TextSize, Theme};
    use resonate_ui::{LabPage, LabView, Pane};
    use resonate_words::{Language, RegionTag};

    use super::*;
    use crate::error::Error;

    fn read(words: &[&str]) -> Grammar {
        Grammar::try_parse_from(std::iter::once("ui-lab").chain(words.iter().copied()))
            .unwrap_or_else(|error| panic!("{words:?} reads: {error}"))
    }

    #[test]
    fn the_grammar_holds_together() {
        Grammar::command().debug_assert();
    }

    #[test]
    fn a_bare_run_names_no_scene_and_switches_nothing() {
        let grammar = read(&[]);

        assert!(grammar.command.is_none());
        assert_eq!(grammar.opening.scene, None);
        assert!(!grammar.opening.fresh);
        assert_eq!(
            grammar
                .opening
                .switched
                .over(Switches::AS_BUILT)
                .expect("nothing to misspell"),
            Switches::AS_BUILT
        );
    }

    #[test]
    fn a_scene_is_named_with_every_switch_beside_it() {
        let grammar = read(&[
            "hebrew-rtl",
            "--pane",
            "lyrics",
            "--page",
            "artist",
            "--theme",
            "nord",
            "--accent",
            "teal",
            "--text-size",
            "largest",
            "--view",
            "listening",
            "--language",
            "fr",
            "--region",
            "de-CH",
        ]);

        assert_eq!(grammar.opening.scene, Some(SceneName::HebrewRtl));
        assert_eq!(
            grammar
                .opening
                .switched
                .over(Switches::AS_BUILT)
                .expect("every switch is spelled"),
            Switches {
                pane: Pane::Lyrics,
                page: LabPage::Artist,
                view: LabView::Listening,
                theme: Theme::Nord,
                accent: Some(Accent::Teal),
                text_size: TextSize::Largest,
                language: Some(Language::French),
                region: RegionTag::parse("de-CH").expect("a region"),
            }
        );
    }

    #[test]
    fn a_switch_named_overrides_the_last_shown_and_the_others_are_kept() {
        let last = Switches {
            theme: Theme::Dracula,
            language: Some(Language::Hebrew),
            ..Switches::AS_BUILT
        };

        let switched = read(&["--language", "scene", "--accent", "own"])
            .opening
            .switched
            .over(last)
            .expect("both are spelled");

        assert_eq!(
            switched,
            Switches {
                language: None,
                accent: None,
                ..last
            }
        );
    }

    #[test]
    fn a_misspelled_switch_is_refused_naming_the_switch_and_the_spelling() {
        let refused = read(&["--theme", "nrod"])
            .opening
            .switched
            .over(Switches::AS_BUILT);

        assert!(matches!(
            refused,
            Err(Error::Unspelled { switch: Switch::Theme, spelled }) if spelled == "nrod"
        ));
    }

    #[test]
    fn a_scene_no_lab_holds_is_refused_by_the_grammar() {
        assert!(Grammar::try_parse_from(["ui-lab", "no-such-scene"]).is_err());
    }

    #[test]
    fn the_switches_named_are_spelled_again_for_a_run_of_their_own() {
        let switched = read(&["--theme", "nord", "--region", "en-GB"])
            .opening
            .switched;

        assert_eq!(switched.spelled(), ["--theme=nord", "--region=en-GB"]);
    }

    #[test]
    fn list_is_a_command_and_not_a_scene() {
        assert!(matches!(read(&["list"]).command, Some(Command::List)));
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn a_shot_names_its_scene_its_file_and_its_switches() {
        let grammar = read(&[
            "shoot",
            "playing-with-lyrics",
            "--out",
            "lyrics.png",
            "--pane",
            "lyrics",
            "--size",
            "1600x900",
        ]);
        let Some(Command::Shoot(shooting)) = grammar.command else {
            panic!("a shot is read");
        };

        assert_eq!(shooting.scene, SceneName::PlayingWithLyrics);
        assert_eq!(shooting.out, PathBuf::from("lyrics.png"));
        assert_eq!(shooting.switched.pane.as_deref(), Some("lyrics"));
        assert_eq!(
            (shooting.size.width.get(), shooting.size.height.get()),
            (1600, 900)
        );
        assert_eq!(shooting.settle_within, SETTLES_WITHIN_SECONDS);
        assert_eq!(shooting.hosted_in, None);
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn a_shot_without_a_file_is_refused() {
        assert!(Grammar::try_parse_from(["ui-lab", "shoot", "empty"]).is_err());
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn a_screen_size_is_width_by_height_and_nothing_else() {
        assert_eq!(
            "1280x820"
                .parse::<ScreenSize>()
                .ok()
                .map(|size| (size.width.get(), size.height.get())),
            Some((1280, 820))
        );
        assert!("1280".parse::<ScreenSize>().is_err());
        assert!("0x820".parse::<ScreenSize>().is_err());
        assert!("wide x tall".parse::<ScreenSize>().is_err());
    }
}
