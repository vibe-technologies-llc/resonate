use std::{
    fs::{self, File},
    io::{self, Write},
    path::{Path, PathBuf},
};

use resonate_core::writer::Held;

const SETTINGS_FOLDER: &str = "settings";
const USERS_FOLDER: &str = "Users";
const PREFS_FILE: &str = "prefs";
const STAGED_EXTENSION: &str = ".staged";
const PLAY_BITRATE_KEY: &str = "audio.play_bitrate_enumeration";
const PLAY_BITRATE_NON_METERED_KEY: &str = "audio.play_bitrate_non_metered_enumeration";
const NORMALISE_KEY: &str = "audio.normalize_v2";
const WRITTEN_KEYS: [&str; 3] = [
    PLAY_BITRATE_KEY,
    PLAY_BITRATE_NON_METERED_KEY,
    NORMALISE_KEY,
];

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Quality {
    #[default]
    Spotifys,
    Normal,
    High,
    VeryHigh,
    Lossless,
}

impl Quality {
    #[must_use]
    pub const fn level(self) -> Option<u8> {
        match self {
            Self::Spotifys => None,
            Self::Normal => Some(2),
            Self::High => Some(3),
            Self::VeryHigh => Some(4),
            Self::Lossless => Some(5),
        }
    }
}

pub fn prefs_written(data: &Path, quality: Quality, normalise: bool) -> io::Result<()> {
    let settings = data.join(SETTINGS_FOLDER);
    let own = settings.join(PREFS_FILE);

    fs::create_dir_all(&settings)?;
    rewritten(&own, quality, normalise)?;

    let users = settings.join(USERS_FOLDER);
    let Ok(listing) = fs::read_dir(&users) else {
        return Ok(());
    };

    for user in listing {
        let prefs = user?.path().join(PREFS_FILE);

        if prefs.is_file() {
            rewritten(&prefs, quality, normalise)?;
        }
    }

    Ok(())
}

fn is_written_by_us(line: &str) -> bool {
    line.split_once('=')
        .is_some_and(|(key, _)| WRITTEN_KEYS.contains(&key.trim()))
}

fn text_for(before: &str, quality: Quality, normalise: bool) -> String {
    let mut text: String = before
        .lines()
        .filter(|line| !is_written_by_us(line))
        .flat_map(|line| [line, "\n"])
        .collect();

    if let Some(level) = quality.level() {
        text.push_str(&format!("{PLAY_BITRATE_KEY}={level}\n"));
        text.push_str(&format!("{PLAY_BITRATE_NON_METERED_KEY}={level}\n"));
    }

    text.push_str(&format!("{NORMALISE_KEY}={normalise}\n"));
    text
}

fn rewritten(prefs: &Path, quality: Quality, normalise: bool) -> io::Result<()> {
    let before = match fs::read(prefs) {
        Ok(bytes) => String::from_utf8_lossy(&bytes).into_owned(),
        Err(error) if error.kind() == io::ErrorKind::NotFound => String::new(),
        Err(error) => return Err(error),
    };
    let text = text_for(&before, quality, normalise);

    if text == before {
        return Ok(());
    }

    let mut staged: PathBuf = prefs.into();

    staged.as_mut_os_string().push(STAGED_EXTENSION);

    let outcome = staged_with(&staged, &text).and_then(|()| fs::rename(&staged, prefs));

    if outcome.is_err() {
        let _ = fs::remove_file(&staged);
    }
    outcome
}

fn staged_with(staged: &Path, text: &str) -> io::Result<()> {
    let held = Held::taken_over(staged)?;
    let mut file: &File = held.file();

    file.write_all(text.as_bytes())?;
    file.sync_all()
}
