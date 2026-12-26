use std::{
    env,
    ffi::OsString,
    fs, io,
    path::{Path, PathBuf},
};

use resonate_lab::SceneName;

use crate::{
    error::{Error, Result},
    switches::{Switch, Switches},
};

const STATE_VARIABLE: &str = "XDG_STATE_HOME";
const HOME_VARIABLE: &str = "HOME";
const STATE_UNDER_HOME: &str = ".local/state";
const LAB_FOLDER: &str = "resonate-ui-lab";
const LAST_SHOWN: &str = "last-shown";
const SCENE_KEY: &str = "scene";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Opened {
    pub scene: SceneName,
    pub switches: Switches,
}

impl Opened {
    pub fn written(&self) -> String {
        let mut text = format!("{SCENE_KEY} = {}\n", self.scene);

        for switch in Switch::ALL {
            text.push_str(&format!("{switch} = {}\n", self.switches.spelled(switch)));
        }
        text
    }

    pub fn read(text: &str) -> Option<Self> {
        let mut scene = None;
        let mut switches = Switches::AS_BUILT;

        for (key, value) in text.lines().filter_map(|line| line.split_once('=')) {
            let (key, value) = (key.trim(), value.trim());

            if key == SCENE_KEY {
                scene = value.parse().ok();
            } else if let Some(switch) = Switch::by_key(key)
                && let Err(error) = switches.set(switch, value)
            {
                tracing::warn!(%error, "a switch the last scene kept is passed over");
            }
        }
        scene.map(|scene| Self { scene, switches })
    }
}

pub fn kept_at() -> Result<PathBuf> {
    kept_under(env::var_os(STATE_VARIABLE), env::var_os(HOME_VARIABLE))
}

fn kept_under(state: Option<OsString>, home: Option<OsString>) -> Result<PathBuf> {
    absolute(state)
        .or_else(|| absolute(home).map(|home| home.join(STATE_UNDER_HOME)))
        .map(|state| state.join(LAB_FOLDER).join(LAST_SHOWN))
        .ok_or(Error::NoStateFolder)
}

fn absolute(folder: Option<OsString>) -> Option<PathBuf> {
    folder
        .map(PathBuf::from)
        .filter(|folder| folder.is_absolute())
}

pub fn last(at: &Path) -> Result<Option<Opened>> {
    match fs::read_to_string(at) {
        Ok(text) => Ok(Opened::read(&text)),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(source) => Err(Error::StateUnread {
            path: at.to_owned(),
            source,
        }),
    }
}

pub fn keep(at: &Path, opened: &Opened) -> Result<()> {
    let unkept = |source| Error::StateUnkept {
        path: at.to_owned(),
        source,
    };

    if let Some(folder) = at.parent() {
        fs::create_dir_all(folder).map_err(unkept)?;
    }
    fs::write(at, opened.written()).map_err(unkept)
}

#[cfg(test)]
mod tests {
    use resonate_core::{Accent, TextSize, Theme};
    use resonate_ui::{LabPage, LabView, Pane};
    use resonate_words::{Language, RegionTag};

    use super::*;

    fn scratch() -> PathBuf {
        env::temp_dir().join(format!("resonate-ui-lab-test-{}", std::process::id()))
    }

    fn switched() -> Opened {
        Opened {
            scene: SceneName::HebrewRtl,
            switches: Switches {
                pane: Pane::Lyrics,
                page: LabPage::Album,
                view: LabView::Listening,
                theme: Theme::Nord,
                accent: Some(Accent::Teal),
                text_size: TextSize::Larger,
                language: Some(Language::French),
                region: RegionTag::parse("de-CH").expect("a region"),
            },
        }
    }

    #[test]
    fn the_last_shown_is_kept_under_the_state_folder_else_under_home() {
        let under_state = kept_under(Some("/state".into()), Some("/home/me".into()));
        let under_home = kept_under(None, Some("/home/me".into()));
        let relative_state = kept_under(Some("state".into()), Some("/home/me".into()));

        assert_eq!(
            under_state.expect("a folder"),
            Path::new("/state/resonate-ui-lab/last-shown")
        );
        assert_eq!(
            under_home.expect("a folder"),
            Path::new("/home/me/.local/state/resonate-ui-lab/last-shown")
        );
        assert_eq!(
            relative_state.expect("a folder"),
            Path::new("/home/me/.local/state/resonate-ui-lab/last-shown")
        );
        assert!(matches!(kept_under(None, None), Err(Error::NoStateFolder)));
    }

    #[test]
    fn what_was_shown_is_read_back_as_it_was_written() {
        let opened = switched();

        assert_eq!(Opened::read(&opened.written()), Some(opened));
    }

    #[test]
    fn the_switches_as_built_are_written_by_their_spellings() {
        let opened = Opened {
            scene: SceneName::Empty,
            switches: Switches::AS_BUILT,
        };

        assert_eq!(
            opened.written(),
            "scene = empty\npane = tracks\npage = listing\nview = window\ntheme = resonate\naccent = own\ntext-size = medium\nlanguage = scene\nregion = en-US\n"
        );
    }

    #[test]
    fn a_switch_missing_or_misspelled_is_read_as_built_and_the_rest_are_kept() {
        let read =
            Opened::read("scene = offline\ntheme = no-such-theme\naccent = red\nmood = calm\n");

        assert_eq!(
            read,
            Some(Opened {
                scene: SceneName::Offline,
                switches: Switches {
                    accent: Some(Accent::Red),
                    ..Switches::AS_BUILT
                },
            })
        );
    }

    #[test]
    fn a_file_naming_no_scene_reopens_nothing() {
        assert_eq!(Opened::read("theme = nord\n"), None);
        assert_eq!(Opened::read("scene = no-such-scene\n"), None);
        assert_eq!(Opened::read(""), None);
    }

    #[test]
    fn the_last_shown_is_kept_on_disk_and_reopened_and_nothing_kept_reopens_nothing() {
        let at = scratch().join(LAB_FOLDER).join(LAST_SHOWN);
        let opened = switched();

        assert_eq!(last(&at).expect("an absent file is no failure"), None);

        keep(&at, &opened).expect("the last shown is kept");

        let reopened = last(&at).expect("the kept file is read");

        fs::remove_dir_all(scratch()).expect("the scratch folder is taken away");

        assert_eq!(reopened, Some(opened));
    }

    #[test]
    fn a_folder_where_the_file_should_be_is_a_failure_naming_it() {
        let at = scratch();

        fs::create_dir_all(&at).expect("a folder in the way");

        let read = last(&at);

        fs::remove_dir_all(&at).expect("the scratch folder is taken away");

        assert!(matches!(read, Err(Error::StateUnread { path, .. }) if path == at));
    }
}
