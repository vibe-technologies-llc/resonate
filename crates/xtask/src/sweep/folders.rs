use std::{
    fs,
    path::{Path, PathBuf},
};

use crate::{
    changed,
    error::{Error, Query},
    run,
};

const GIBIBYTE: u64 = 1 << 30;
const MEBIBYTE: u64 = 1 << 20;
const GRADLE_SCRIPTS: [&str; 2] = ["build.gradle.kts", "build.gradle"];
const PACKAGE_OF_A_PHONE: &str = "ipa";
const FETCHED_BY_SWIFT_PM: [&str; 3] = ["checkouts", "repositories", "artifacts"];

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Kind {
    Target,
    Fuzzing,
    FuzzTarget,
    DspLabTarget,
    OutsideTarget,
    AndroidTarget,
    IosTarget,
    Gradle,
    Cxx,
    SwiftBuild,
    Xtool,
    Ipas,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shape {
    Cargo,
    Plain {
        depth: usize,
        aside: &'static [&'static str],
        only: Option<&'static str>,
        package: Option<&'static str>,
    },
}

impl Kind {
    pub const ALL: [Self; 12] = [
        Self::Target,
        Self::Fuzzing,
        Self::FuzzTarget,
        Self::DspLabTarget,
        Self::OutsideTarget,
        Self::AndroidTarget,
        Self::IosTarget,
        Self::Gradle,
        Self::Cxx,
        Self::SwiftBuild,
        Self::Xtool,
        Self::Ipas,
    ];

    pub const fn word(self) -> &'static str {
        match self {
            Self::Target => "target",
            Self::Fuzzing => "fuzzing",
            Self::FuzzTarget => "fuzz-target",
            Self::DspLabTarget => "dsp-lab-target",
            Self::OutsideTarget => "outside-target",
            Self::AndroidTarget => "android-target",
            Self::IosTarget => "ios-target",
            Self::Gradle => "gradle",
            Self::Cxx => "cxx",
            Self::SwiftBuild => "swift-build",
            Self::Xtool => "xtool",
            Self::Ipas => "ipa",
        }
    }

    pub fn named(word: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|kind| kind.word() == word)
    }

    pub const fn budget(self) -> u64 {
        match self {
            Self::Target => 48 * GIBIBYTE,
            Self::Fuzzing => 8 * GIBIBYTE,
            Self::FuzzTarget => 16 * GIBIBYTE,
            Self::DspLabTarget => 4 * GIBIBYTE,
            Self::OutsideTarget => 96 * GIBIBYTE,
            Self::AndroidTarget => 20 * GIBIBYTE,
            Self::IosTarget => 16 * GIBIBYTE,
            Self::Gradle => 4 * GIBIBYTE,
            Self::Cxx => GIBIBYTE,
            Self::SwiftBuild => 8 * GIBIBYTE,
            Self::Xtool => 2 * GIBIBYTE,
            Self::Ipas => 512 * MEBIBYTE,
        }
    }

    pub const fn shape(self) -> Shape {
        match self {
            Self::Target
            | Self::Fuzzing
            | Self::FuzzTarget
            | Self::DspLabTarget
            | Self::OutsideTarget
            | Self::AndroidTarget
            | Self::IosTarget => Shape::Cargo,
            Self::Gradle => Shape::Plain {
                depth: 2,
                aside: &[],
                only: None,
                package: Some("apk"),
            },
            Self::Cxx => Shape::Plain {
                depth: 2,
                aside: &[],
                only: None,
                package: None,
            },
            Self::SwiftBuild => Shape::Plain {
                depth: 2,
                aside: &FETCHED_BY_SWIFT_PM,
                only: None,
                package: None,
            },
            Self::Xtool => Shape::Plain {
                depth: 1,
                aside: &[],
                only: None,
                package: Some(PACKAGE_OF_A_PHONE),
            },
            Self::Ipas => Shape::Plain {
                depth: 1,
                aside: &[],
                only: Some(PACKAGE_OF_A_PHONE),
                package: Some(PACKAGE_OF_A_PHONE),
            },
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Folder {
    pub path: PathBuf,
    pub kind: Kind,
}

impl Folder {
    pub fn named_within(&self, checkout: &Path) -> String {
        let relative = self
            .path
            .strip_prefix(checkout)
            .map_or_else(|_| self.path.clone(), Path::to_path_buf);

        match self.kind {
            Kind::Ipas => relative.join("*.ipa").display().to_string(),
            _ => relative.display().to_string(),
        }
    }
}

pub fn checkouts(root: &Path) -> Result<Vec<PathBuf>, Error> {
    let listed = run::asked(
        changed::git(root).args(["worktree", "list", "--porcelain"]),
        "git",
        Query::Worktrees,
    )?;

    let mut checkouts = vec![root.to_path_buf()];

    checkouts.extend(
        worktrees_listed(&listed)
            .into_iter()
            .filter(|checkout| checkout.is_dir() && !same_folder(checkout, root)),
    );
    Ok(checkouts)
}

pub fn worktrees_listed(porcelain: &str) -> Vec<PathBuf> {
    porcelain
        .split("\n\n")
        .filter(|entry| !entry.lines().any(|line| line == "bare"))
        .filter_map(|entry| {
            entry
                .lines()
                .find_map(|line| line.strip_prefix("worktree "))
                .map(PathBuf::from)
        })
        .collect()
}

pub fn same_folder(one: &Path, other: &Path) -> bool {
    match (fs::canonicalize(one), fs::canonicalize(other)) {
        (Ok(one), Ok(other)) => one == other,
        _ => one == other,
    }
}

pub fn folders_of(checkout: &Path) -> Vec<Folder> {
    let android = checkout.join("android");
    let ios = checkout.join("ios");

    let mut folders = vec![
        Folder {
            path: checkout.join("target"),
            kind: Kind::Target,
        },
        Folder {
            path: checkout.join("target").join("fuzzing"),
            kind: Kind::Fuzzing,
        },
        Folder {
            path: checkout.join("fuzz").join("target"),
            kind: Kind::FuzzTarget,
        },
        Folder {
            path: checkout.join("dsp-lab").join("target"),
            kind: Kind::DspLabTarget,
        },
        Folder {
            path: android.join(".cargo-target"),
            kind: Kind::AndroidTarget,
        },
        Folder {
            path: ios.join(".cargo-target"),
            kind: Kind::IosTarget,
        },
    ];

    for project in gradle_projects(&android) {
        folders.push(Folder {
            path: project.join("build"),
            kind: Kind::Gradle,
        });
        folders.push(Folder {
            path: project.join(".cxx"),
            kind: Kind::Cxx,
        });
    }

    folders.extend([
        Folder {
            path: ios.join(".build"),
            kind: Kind::SwiftBuild,
        },
        Folder {
            path: ios.join("xtool"),
            kind: Kind::Xtool,
        },
        Folder {
            path: ios,
            kind: Kind::Ipas,
        },
    ]);

    folders
        .into_iter()
        .filter(|folder| folder.path.is_dir())
        .filter(|folder| folder.kind != Kind::Ipas || holds_a_package(&folder.path))
        .collect()
}

fn holds_a_package(folder: &Path) -> bool {
    fs::read_dir(folder).is_ok_and(|entries| {
        entries.filter_map(Result::ok).any(|entry| {
            entry
                .path()
                .extension()
                .is_some_and(|extension| extension.eq_ignore_ascii_case(PACKAGE_OF_A_PHONE))
        })
    })
}

fn gradle_projects(android: &Path) -> Vec<PathBuf> {
    let Ok(entries) = fs::read_dir(android) else {
        return Vec::new();
    };

    let mut projects = vec![android.to_path_buf()];
    let mut modules: Vec<PathBuf> = entries
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|module| {
            GRADLE_SCRIPTS
                .iter()
                .any(|script| module.join(script).is_file())
        })
        .collect();

    modules.sort();
    projects.extend(modules);
    projects
}
