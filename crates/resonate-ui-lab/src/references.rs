use std::{
    env, fmt, fs, io,
    path::{Path, PathBuf},
    process::{self, Command, Stdio},
    str::FromStr,
};

use resonate_lab::SceneName;

use crate::{
    error::{Error, Result},
    grammar::{Checking, Referencing},
    picture::{Compared, Picture, Tolerance},
    shoot::Tool,
    switches::Switch,
};

pub const FOLDER: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/references");
pub const CHANNEL_TOLERANCE: u8 = 0;
pub const PIXELS_TOLERATED: u64 = 0;
pub const SHOTS_FOR_A_CHECK_AT_MOST: usize = 2;
pub const SHOTS_FOR_A_RECORD_AT_MOST: usize = 3;

const EXTENSION: &str = "png";
const MARKED_SUFFIX: &str = "difference";
const SCRATCH_PREFIX: &str = "resonate-ui-lab-references";
const SHOOT: &str = "shoot";
const OUT_FLAG: &str = "--out";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Reference {
    pub scene: SceneName,
    pub switched: &'static [(Switch, &'static str)],
}

const fn as_built(scene: SceneName) -> Reference {
    Reference {
        scene,
        switched: &[],
    }
}

pub const REFERENCES: [Reference; 11] = [
    as_built(SceneName::Empty),
    as_built(SceneName::HugeLibrary),
    as_built(SceneName::LongTitles),
    as_built(SceneName::HebrewRtl),
    as_built(SceneName::PlayingWithLyrics),
    as_built(SceneName::Offline),
    as_built(SceneName::Errors),
    as_built(SceneName::PartyGuest),
    Reference {
        scene: SceneName::PlayingWithLyrics,
        switched: &[(Switch::Pane, "lyrics")],
    },
    Reference {
        scene: SceneName::HebrewRtl,
        switched: &[(Switch::Pane, "albums")],
    },
    Reference {
        scene: SceneName::LongTitles,
        switched: &[
            (Switch::Theme, "resonate-light"),
            (Switch::TextSize, "large"),
        ],
    },
];

impl Reference {
    pub fn name(self) -> String {
        let mut name = self.scene.as_str().to_owned();

        for (switch, spelled) in self.switched {
            name.push_str(&format!(".{switch}-{spelled}"));
        }
        name
    }

    fn file_name(self) -> String {
        format!("{}.{EXTENSION}", self.name())
    }

    fn marked_name(self) -> String {
        format!("{}.{MARKED_SUFFIX}.{EXTENSION}", self.name())
    }

    fn shot_arguments(self, out: &Path) -> Vec<String> {
        let mut arguments = vec![
            SHOOT.to_owned(),
            self.scene.as_str().to_owned(),
            OUT_FLAG.to_owned(),
            out.display().to_string(),
        ];

        arguments.extend(
            self.switched
                .iter()
                .map(|(switch, spelled)| format!("--{switch}={spelled}")),
        );
        arguments
    }
}

impl fmt::Display for Reference {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.name())
    }
}

impl FromStr for Reference {
    type Err = Error;

    fn from_str(spelled: &str) -> Result<Self> {
        REFERENCES
            .into_iter()
            .find(|reference| reference.name() == spelled)
            .ok_or_else(|| Error::NoSuchReference {
                spelled: spelled.to_owned(),
            })
    }
}

impl Referencing {
    fn chosen(&self) -> Vec<Reference> {
        if self.named.is_empty() {
            REFERENCES.to_vec()
        } else {
            self.named.clone()
        }
    }
}

pub fn listed() -> Vec<String> {
    REFERENCES.map(Reference::name).to_vec()
}

fn scratch_folder() -> Result<PathBuf> {
    let scratch = env::temp_dir().join(format!("{SCRATCH_PREFIX}-{}", process::id()));

    fs::create_dir_all(&scratch).map_err(|source| Error::ScratchUnmade {
        path: scratch.clone(),
        source,
    })?;
    Ok(scratch)
}

fn left_behind(scratch: &Path) {
    if let Err(error) = fs::remove_dir_all(scratch) {
        tracing::warn!(%error, scratch = %scratch.display(), "the references' scratch folder is left behind");
    }
}

fn shot(reference: Reference, out: &Path) -> Result<Picture> {
    let myself = env::current_exe().map_err(|source| Error::ToolUnstarted {
        tool: Tool::Window,
        source,
    })?;

    let ended = Command::new(myself)
        .args(reference.shot_arguments(out))
        .stdout(Stdio::null())
        .status()
        .map_err(|source| Error::ToolUnstarted {
            tool: Tool::Window,
            source,
        })?;

    if !ended.success() {
        return Err(Error::ReferenceUnshot { reference });
    }
    Picture::read(out)
}

fn stale(folder: &Path) -> Result<Vec<PathBuf>> {
    let entries = match fs::read_dir(folder) {
        Ok(entries) => entries,
        Err(source) if source.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(source) => {
            return Err(Error::ReferencesUnlisted {
                folder: folder.to_owned(),
                source,
            });
        }
    };
    let listed = REFERENCES.map(Reference::file_name);
    let mut stale = Vec::new();

    for entry in entries {
        let path = entry
            .map_err(|source| Error::ReferencesUnlisted {
                folder: folder.to_owned(),
                source,
            })?
            .path();
        let is_listed = path
            .file_name()
            .and_then(|name| name.to_str())
            .is_some_and(|name| listed.iter().any(|file| file == name));

        if !is_listed {
            stale.push(path);
        }
    }
    stale.sort();
    Ok(stale)
}

fn passes(compared: &Compared) -> bool {
    matches!(compared, Compared::Same | Compared::Within { .. })
}

fn compared_over_shots(
    reference: Reference,
    recorded: &Picture,
    shot_at: &Path,
    tolerance: Tolerance,
) -> Result<(Compared, usize)> {
    let mut shots = 0;

    loop {
        shots += 1;

        let compared = recorded.compared(&shot(reference, shot_at)?, tolerance);

        if passes(&compared) || shots == SHOTS_FOR_A_CHECK_AT_MOST {
            return Ok((compared, shots));
        }
    }
}

fn settled_shot(reference: Reference, shot_at: &Path) -> Result<Picture> {
    let mut last = shot(reference, shot_at)?;

    for _ in 1..SHOTS_FOR_A_RECORD_AT_MOST {
        let again = shot(reference, shot_at)?;

        if again == last {
            return Ok(again);
        }
        last = again;
    }
    Err(Error::ReferenceUnsettled {
        reference,
        shots: SHOTS_FOR_A_RECORD_AT_MOST,
    })
}

fn told(shots: usize) -> String {
    if shots > 1 {
        format!(" (shot {shots} of {SHOTS_FOR_A_CHECK_AT_MOST})")
    } else {
        String::new()
    }
}

pub fn check(checking: &Checking) -> Result<()> {
    let folder = &checking.referencing.references;
    let tolerance = Tolerance {
        channel: checking.channel_tolerance,
        pixels: checking.pixels_tolerated,
    };
    let scratch = scratch_folder()?;
    let mut changed = 0;

    for reference in checking.referencing.chosen() {
        let recorded = folder.join(reference.file_name());
        let shot_at = scratch.join(reference.file_name());

        if !recorded.exists() {
            shot(reference, &shot_at)?;
            println!(
                "unrecorded {reference}: no reference at {}; the shot is {}",
                recorded.display(),
                shot_at.display()
            );
            changed += 1;
            continue;
        }

        let (compared, shots) =
            compared_over_shots(reference, &Picture::read(&recorded)?, &shot_at, tolerance)?;
        let passed = passes(&compared);

        match compared {
            Compared::Same => println!("same       {reference}{}", told(shots)),
            Compared::Within { pixels } => println!(
                "within     {reference}: {pixels} pixels changed, as many as tolerated{}",
                told(shots)
            ),
            Compared::Resized {
                reference: was,
                shot,
            } => {
                println!(
                    "resized    {reference}: recorded at {}x{}, shot at {}x{}; the shot is {}",
                    was.0,
                    was.1,
                    shot.0,
                    shot.1,
                    shot_at.display()
                );
                changed += 1;
            }
            Compared::Differs {
                pixels,
                bounds,
                marked,
            } => {
                let marked_at = scratch.join(reference.marked_name());

                marked.write(&marked_at)?;
                println!(
                    "changed    {reference}: {pixels} pixels between ({}, {}) and ({}, {}) in each of {shots} shots; the last is {}, its changes are marked in {}",
                    bounds.left,
                    bounds.top,
                    bounds.right,
                    bounds.bottom,
                    shot_at.display(),
                    marked_at.display()
                );
                changed += 1;
            }
        }
        if passed && let Err(error) = fs::remove_file(&shot_at) {
            tracing::warn!(%error, shot = %shot_at.display(), "a matching shot is left behind");
        }
    }

    if checking.referencing.named.is_empty() {
        for path in stale(folder)? {
            println!(
                "stale      {}: no reference is listed under its name",
                path.display()
            );
            changed += 1;
        }
    }

    if changed > 0 {
        return Err(Error::ScreensChanged { changed, scratch });
    }
    left_behind(&scratch);
    Ok(())
}

pub fn record(referencing: &Referencing) -> Result<()> {
    let folder = &referencing.references;
    let scratch = scratch_folder()?;

    fs::create_dir_all(folder).map_err(|source| Error::ScratchUnmade {
        path: folder.clone(),
        source,
    })?;

    for reference in referencing.chosen() {
        let recorded = folder.join(reference.file_name());

        settled_shot(reference, &scratch.join(reference.file_name()))?.write(&recorded)?;
        println!("recorded   {}", recorded.display());
    }

    if referencing.named.is_empty() {
        for path in stale(folder)? {
            fs::remove_file(&path).map_err(|source| Error::StaleUnremoved {
                path: path.clone(),
                source,
            })?;
            println!("removed    {}", path.display());
        }
    }
    left_behind(&scratch);
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use super::*;
    use crate::{
        grammar::{SCREEN_SIZE, ScreenSize},
        switches::Switches,
    };

    #[test]
    fn every_reference_is_named_apart_from_the_others() {
        let names: BTreeSet<String> = listed().into_iter().collect();

        assert_eq!(names.len(), REFERENCES.len());
    }

    #[test]
    fn every_scene_is_kept_as_built() {
        for scene in SceneName::ALL {
            assert!(REFERENCES.contains(&as_built(scene)), "{scene}");
        }
    }

    #[test]
    fn every_switch_a_reference_turns_is_spelled_as_the_switch_takes_it() {
        for reference in REFERENCES {
            let mut switches = Switches::AS_BUILT;

            for (switch, spelled) in reference.switched {
                switches
                    .set(*switch, spelled)
                    .unwrap_or_else(|error| panic!("{reference}: {error}"));
            }

            assert_ne!(
                reference.switched.is_empty(),
                switches != Switches::AS_BUILT,
                "{reference} turns a switch to the value it was built with"
            );
        }
    }

    #[test]
    fn a_reference_is_named_by_its_scene_and_each_switch_it_turns() {
        assert_eq!(as_built(SceneName::HebrewRtl).name(), "hebrew-rtl");
        assert_eq!(
            Reference {
                scene: SceneName::LongTitles,
                switched: &[
                    (Switch::Theme, "resonate-light"),
                    (Switch::TextSize, "large")
                ],
            }
            .name(),
            "long-titles.theme-resonate-light.text-size-large"
        );
    }

    #[test]
    fn a_reference_is_read_back_by_its_name_and_no_other() {
        for reference in REFERENCES {
            assert_eq!(reference.name().parse::<Reference>().ok(), Some(reference));
        }

        assert!(matches!(
            "hebrew-rtl.pane-party".parse::<Reference>(),
            Err(Error::NoSuchReference { spelled }) if spelled == "hebrew-rtl.pane-party"
        ));
    }

    #[test]
    fn a_reference_is_shot_by_its_scene_with_its_switches_turned() {
        let reference = Reference {
            scene: SceneName::PlayingWithLyrics,
            switched: &[(Switch::Pane, "lyrics")],
        };

        assert_eq!(
            reference.shot_arguments(Path::new("/scratch/shot.png")),
            [
                "shoot",
                "playing-with-lyrics",
                "--out",
                "/scratch/shot.png",
                "--pane=lyrics"
            ]
        );
    }

    #[test]
    fn every_reference_listed_is_recorded_and_nothing_else_is() {
        let folder = Path::new(FOLDER);

        for reference in REFERENCES {
            assert!(
                folder.join(reference.file_name()).is_file(),
                "{reference} is not recorded; cargo ui-lab record {reference}"
            );
        }

        assert_eq!(
            stale(folder).expect("the references are listed"),
            Vec::<PathBuf>::new()
        );
    }

    #[test]
    fn every_reference_recorded_is_a_picture_of_the_screen_a_shot_fills() {
        let screen: ScreenSize = SCREEN_SIZE.parse().expect("the size a shot takes");

        for reference in REFERENCES {
            let picture = Picture::read(&Path::new(FOLDER).join(reference.file_name()))
                .unwrap_or_else(|error| panic!("{reference}: {error}"));

            assert_eq!(
                (picture.size().0, picture.size().1),
                (screen.width.get(), screen.height.get()),
                "{reference}"
            );
        }
    }
}
