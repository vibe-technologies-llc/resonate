use std::{
    env, fs,
    path::{Path, PathBuf},
};

use super::{
    folders::{self, Folder, Kind},
    units,
};

const TARGET_DIR_VARIABLES: [&str; 2] = ["CARGO_TARGET_DIR", "CARGO_BUILD_TARGET_DIR"];
const CARGO_HOME_VARIABLE: &str = "CARGO_HOME";
const CARGO_HOME_FOLDER: &str = ".cargo";
const CONFIG_FOLDER: &str = ".cargo";
const CONFIG_FILES: [&str; 2] = ["config.toml", "config"];
const ARRAY_OF_TABLES: &str = "[[";
const BUILD_SECTION: &str = "build";
const TARGET_DIR_KEY: &str = "target-dir";
const DOTTED_TARGET_DIR_KEY: &str = "build.target-dir";
const WORKSPACE_ROOT_TEMPLATE: &str = "{workspace-root}";
const CARGO_CACHE_HOME_TEMPLATE: &str = "{cargo-cache-home}";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Environment {
    pub target_dir: Option<PathBuf>,
    pub cargo_home: Option<PathBuf>,
    pub working_dir: PathBuf,
}

impl Environment {
    pub fn here() -> Self {
        let named = |variable: &str| {
            env::var_os(variable)
                .filter(|value| !value.is_empty())
                .map(PathBuf::from)
        };

        Self {
            target_dir: TARGET_DIR_VARIABLES.into_iter().find_map(&named),
            cargo_home: named(CARGO_HOME_VARIABLE)
                .or_else(|| env::home_dir().map(|home| home.join(CARGO_HOME_FOLDER))),
            working_dir: env::current_dir().unwrap_or_default(),
        }
    }
}

pub fn folders_of(
    checkouts: &[PathBuf],
    environment: &Environment,
    known: &[Folder],
) -> Vec<Folder> {
    let canonical_checkouts: Vec<PathBuf> = checkouts
        .iter()
        .filter_map(|checkout| fs::canonicalize(checkout).ok())
        .collect();

    let mut found: Vec<Folder> = Vec::new();

    for checkout in checkouts {
        let Some(target) = target_dir_of(checkout, environment) else {
            continue;
        };
        let Ok(path) = fs::canonicalize(target) else {
            continue;
        };

        let holds_a_checkout = canonical_checkouts
            .iter()
            .any(|checkout| checkout.starts_with(&path));
        let already_swept = known
            .iter()
            .chain(&found)
            .any(|folder| folders::same_folder(&folder.path, &path));

        if path.is_dir() && units::is_a_cargo_target(&path) && !holds_a_checkout && !already_swept {
            found.push(Folder {
                path,
                kind: Kind::OutsideTarget,
            });
        }
    }
    found
}

pub fn target_dir_of(checkout: &Path, environment: &Environment) -> Option<PathBuf> {
    if let Some(target) = &environment.target_dir {
        return Some(environment.working_dir.join(target));
    }

    let cargo_home = environment.cargo_home.as_deref();

    let configs = checkout
        .ancestors()
        .map(|folder| folder.join(CONFIG_FOLDER))
        .chain(cargo_home.map(Path::to_path_buf));

    for folder in configs {
        let Some(text) = CONFIG_FILES
            .iter()
            .find_map(|file| fs::read_to_string(folder.join(file)).ok())
        else {
            continue;
        };
        let Some(written) = target_dir_in(&text) else {
            continue;
        };

        let base = folder.parent().unwrap_or(&folder);
        let templated = written
            .replace(WORKSPACE_ROOT_TEMPLATE, &checkout.display().to_string())
            .replace(
                CARGO_CACHE_HOME_TEMPLATE,
                &cargo_home.map_or_else(String::new, |home| home.display().to_string()),
            );

        if templated.contains('{') {
            return None;
        }

        return Some(base.join(templated));
    }
    None
}

pub fn target_dir_in(config: &str) -> Option<String> {
    let mut section = String::new();

    for line in config.lines() {
        let line = line.trim();

        if let Some(header) = line.strip_prefix('[') {
            section = match header.strip_prefix('[') {
                Some(_) => ARRAY_OF_TABLES.to_owned(),
                None => header
                    .split(']')
                    .next()
                    .unwrap_or_default()
                    .trim()
                    .to_owned(),
            };
            continue;
        }

        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        let key = key.trim();

        let names_it = (section == BUILD_SECTION && key == TARGET_DIR_KEY)
            || (section.is_empty() && key == DOTTED_TARGET_DIR_KEY);

        if names_it {
            return quoted(value.trim());
        }
    }
    None
}

fn quoted(value: &str) -> Option<String> {
    let mut characters = value.chars();

    let quote = characters
        .next()
        .filter(|quote| matches!(quote, '"' | '\''))?;

    let mut text = String::new();

    while let Some(next) = characters.next() {
        match next {
            closing if closing == quote => return Some(text),
            '\\' if quote == '"' => match characters.next()? {
                'n' => text.push('\n'),
                't' => text.push('\t'),
                escaped => text.push(escaped),
            },
            plain => text.push(plain),
        }
    }
    None
}
