use std::{fs, io, path::Path};

use resonate_core::ConfigKey;
use resonate_library::{Library, TrackQuery};
use toml_edit::DocumentMut;

use crate::config::{self, Config};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Install {
    Fresh,
    Older,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Decided {
    shown: bool,
    written: Option<bool>,
}

const fn decided(stored: Option<bool>, install: Install) -> Decided {
    match (stored, install) {
        (Some(welcomed), _) => Decided {
            shown: !welcomed,
            written: None,
        },
        (None, Install::Older) => Decided {
            shown: false,
            written: Some(true),
        },
        (None, Install::Fresh) => Decided {
            shown: true,
            written: Some(false),
        },
    }
}

fn settings_hold_anything(settings: &Path) -> bool {
    match fs::read_to_string(settings) {
        Ok(text) => match text.parse::<DocumentMut>() {
            Ok(document) => !document.as_table().is_empty(),
            Err(_) => true,
        },
        Err(error) if error.kind() == io::ErrorKind::NotFound => false,

        Err(error) => {
            tracing::warn!(%error, "the settings file could not be read to tell a fresh install");
            true
        }
    }
}

fn catalog_holds_anything(library: &Library) -> bool {
    let first = TrackQuery {
        limit: Some(1),
        ..TrackQuery::default()
    };

    match (library.roots(), library.tracks(&first)) {
        (Ok(roots), Ok(tracks)) => !roots.is_empty() || !tracks.is_empty(),

        (Err(error), _) | (_, Err(error)) => {
            tracing::warn!(%error, "the catalog could not be read to tell a fresh install");
            true
        }
    }
}

fn install_at(settings: &Path, library: &Library) -> Install {
    if settings_hold_anything(settings) || catalog_holds_anything(library) {
        Install::Older
    } else {
        Install::Fresh
    }
}

pub(crate) fn at_launch(config: &Config, settings: &Path, library: &Library) -> bool {
    let install = match config.welcomed {
        Some(_) => Install::Older,
        None => install_at(settings, library),
    };
    let decided = decided(config.welcomed, install);

    if let Some(welcomed) = decided.written
        && let Err(error) = config::store(settings, ConfigKey::Welcomed, welcomed)
    {
        tracing::warn!(%error, "whether the window has welcomed the listener could not be kept");
    }

    decided.shown
}

#[cfg(test)]
mod tests {
    use std::{env, path::PathBuf, process, sync::Arc};

    use super::*;

    struct Scratch(PathBuf);

    impl Scratch {
        fn new(name: &str) -> Self {
            let folder =
                env::temp_dir().join(format!("resonate-welcoming-{name}-{}", process::id()));

            let _ = fs::remove_dir_all(&folder);

            fs::create_dir_all(&folder).expect("a writable temporary directory");
            Self(folder)
        }

        fn settings(&self) -> PathBuf {
            self.0.join("config.toml")
        }

        fn launched(&self, library: &Library) -> bool {
            let config = config::load(Some(&self.settings())).unwrap_or_default();

            at_launch(&config, &self.settings(), library)
        }

        fn written(&self) -> String {
            fs::read_to_string(self.settings()).unwrap_or_default()
        }
    }

    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn empty_catalog() -> Arc<Library> {
        Arc::new(Library::open_in_memory().expect("a catalog in memory"))
    }

    #[test]
    fn a_fresh_install_is_welcomed_until_the_welcome_is_finished() {
        let scratch = Scratch::new("fresh");
        let library = empty_catalog();

        assert!(scratch.launched(&library));
        assert!(
            scratch.written().contains("welcomed = false"),
            "{}",
            scratch.written()
        );

        config::store(&scratch.settings(), ConfigKey::Theme, "resonate-light")
            .expect("a writable settings file");

        assert!(
            scratch.launched(&library),
            "a welcome left midway is shown again, though a palette was chosen in it"
        );

        config::store(&scratch.settings(), ConfigKey::Welcomed, true)
            .expect("a writable settings file");

        assert!(!scratch.launched(&library));
        assert!(scratch.written().contains("theme = \"resonate-light\""));
    }

    #[test]
    fn a_settings_file_written_before_the_welcome_is_upgraded_to_welcomed() {
        let scratch = Scratch::new("older-settings");
        let library = empty_catalog();

        fs::write(
            scratch.settings(),
            "# kept by hand\ntheme = \"resonate-light\"\nvolume = 0.7\n",
        )
        .expect("a writable settings file");

        assert!(!scratch.launched(&library));

        let written = scratch.written();

        assert!(written.contains("welcomed = true"), "{written}");
        assert!(written.contains("# kept by hand"), "{written}");
        assert!(written.contains("volume = 0.7"), "{written}");
        assert!(!scratch.launched(&library));
    }

    #[test]
    fn a_catalog_holding_folders_counts_as_welcomed_though_no_settings_were_written() {
        let scratch = Scratch::new("older-catalog");
        let library = empty_catalog();

        library
            .add_root(&scratch.0)
            .expect("the folder joins the catalog");

        assert!(!scratch.launched(&library));
        assert!(scratch.written().contains("welcomed = true"));
    }

    #[test]
    fn a_file_holding_nothing_but_words_for_a_reader_is_a_fresh_install() {
        let scratch = Scratch::new("commented");
        let library = empty_catalog();

        fs::write(scratch.settings(), "# nothing set yet\n").expect("a writable settings file");

        assert!(scratch.launched(&library));
    }

    #[test]
    fn the_marker_once_written_outranks_what_the_install_holds() {
        assert_eq!(
            decided(Some(true), Install::Fresh),
            Decided {
                shown: false,
                written: None
            }
        );
        assert_eq!(
            decided(Some(false), Install::Older),
            Decided {
                shown: true,
                written: None
            }
        );
    }
}
