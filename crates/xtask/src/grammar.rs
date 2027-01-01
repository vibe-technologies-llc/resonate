#[cfg(test)]
mod tests;

use crate::{
    error::Error,
    plan::Depth,
    run::Output,
    sweep::{self, Kind, Sweeping},
};

pub const DEFAULT_SINCE: &str = "origin/master";

pub const USAGE: &str = "\
cargo xtask <task> [flags]

tasks:
  fmt [--check]             rust-formatter over the workspace, fuzz/ and dsp-lab/
  lint                      clippy over the workspace with its default features, -D warnings; with --full every
                            line CI runs, the DSP lab's and the UI lab's on Linux
  test [-- <nextest args>]  cargo nextest run over the workspace under nextest's quick profile, under
                            dbus-run-session where there is one; with --full every test and both labs
  unified [-- <nextest args>]
                            headless packages' tests with every direct dependency feature the workspace unifies in
  audit                     cargo audit over Cargo.lock against the advisory database, the ignores in .cargo/audit.toml
  check                     fmt --check, audit, lint and test: the gate before a push (--full for CI's whole set)
  android                   the debug APK, its lint and unit tests, then the native check (ANDROID_HOME)
  ios [--build]             the iOS host tests and the Swift logic; with --build the native library and a clean build
  sweep                     the build folders of every checkout: what no build touched in 7 days goes, then the
                            oldest past each folder's budget, the newest output of each target and profile and
                            the last IPA and APK kept; a folder a running build holds is passed over
  help                      this

flags:
  --full                    every clippy line, every test and both labs, as CI runs them
  --changed                 lint and test only the packages changed since origin/master and those
                            depending on them; resonate-words-build is always tested
  --since <rev>             what --changed compares against (implies --changed)
  --target <triple>         lint for another target; off Linux the phones' boundary, its binding
                            tool and PipeWire are left out
  --locked                  pass --locked to cargo
  --one-target-dir          lint the fuzzing seams last in the main target directory, reusing its dependencies:
                            for a checkout that is thrown away, since it leaves the workspace to be linted again
  --keep-going              run every step though one fails
  -v, --verbose             stream each step's output instead of keeping it under target/xtask/

sweep flags:
  --dry-run                 list what would go and remove nothing
  --budget-only             remove only the oldest past a budget, whatever their age
  --older-than <days>       the window a build must have touched a file within to keep it (7)
  --budget <folder>=<size>  another budget for one kind of folder, a size as 30G or 512M: target (48G), fuzzing (8G),
                            fuzz-target (16G), dsp-lab-target (4G), outside-target (96G), android-target (20G),
                            ios-target (16G), gradle (4G), cxx (1G), swift-build (8G), xtool (2G), ipa (512M)
  --refuse-under-floor      fail after sweeping when the disk still has less free than the floor, naming the folders
  --floor <size>            the free-space floor (20G); implies --refuse-under-floor
  --leave <folder>          pass over one kind of folder, as a script Gradle runs leaves gradle and cxx
";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Task {
    Format,
    Lint,
    Test,
    Unified,
    Audit,
    Check,
    Android,
    Ios,
    Sweep,
    Help,
}

impl Task {
    const ALL: [Self; 10] = [
        Self::Format,
        Self::Lint,
        Self::Test,
        Self::Unified,
        Self::Audit,
        Self::Check,
        Self::Android,
        Self::Ios,
        Self::Sweep,
        Self::Help,
    ];

    pub const fn word(self) -> &'static str {
        match self {
            Self::Format => "fmt",
            Self::Lint => "lint",
            Self::Test => "test",
            Self::Unified => "unified",
            Self::Audit => "audit",
            Self::Check => "check",
            Self::Android => "android",
            Self::Ios => "ios",
            Self::Sweep => "sweep",
            Self::Help => "help",
        }
    }

    fn named(word: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|task| task.word() == word)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Scope {
    Whole,
    Changed { since: String },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Asked {
    pub task: Task,
    pub check: bool,
    pub build: bool,
    pub scope: Scope,
    pub target: Option<String>,
    pub locked: bool,
    pub one_target_dir: bool,
    pub keep_going: bool,
    pub depth: Depth,
    pub output: Output,
    pub passed_on: Vec<String>,
    pub sweeping: Sweeping,
}

#[derive(Default)]
struct Flags {
    check: bool,
    build: bool,
    changed: bool,
    since: Option<String>,
    target: Option<String>,
    locked: bool,
    one_target_dir: bool,
    keep_going: bool,
    full: bool,
    verbose: bool,
    help: bool,
    passed_on: Vec<String>,
    dry_run: bool,
    budget_only: bool,
    older_than: Option<String>,
    budgets: Vec<String>,
    floor: Option<String>,
    refuse_under_floor: bool,
    left_alone: Vec<String>,
}

pub fn parsed(words: impl IntoIterator<Item = String>) -> Result<Asked, Error> {
    let mut words = words.into_iter();
    let mut flags = Flags::default();
    let mut task = None;

    while let Some(word) = words.next() {
        match word.as_str() {
            "--" => {
                flags.passed_on.extend(words.by_ref());
                break;
            }

            "--check" => flags.check = true,
            "--build" => flags.build = true,
            "--changed" => flags.changed = true,
            "--since" => flags.since = Some(value_of(&mut words, "--since")?),
            "--target" => flags.target = Some(value_of(&mut words, "--target")?),
            "--locked" => flags.locked = true,
            "--one-target-dir" => flags.one_target_dir = true,
            "--keep-going" => flags.keep_going = true,
            "--full" => flags.full = true,
            "-v" | "--verbose" => flags.verbose = true,
            "-h" | "--help" => flags.help = true,
            "--dry-run" => flags.dry_run = true,
            "--budget-only" => flags.budget_only = true,
            "--older-than" => flags.older_than = Some(value_of(&mut words, "--older-than")?),
            "--budget" => flags.budgets.push(value_of(&mut words, "--budget")?),
            "--floor" => flags.floor = Some(value_of(&mut words, "--floor")?),
            "--refuse-under-floor" => flags.refuse_under_floor = true,
            "--leave" => flags.left_alone.push(value_of(&mut words, "--leave")?),
            flag if flag.starts_with('-') => return Err(Error::UnknownFlag { flag: word }),
            named => match (task, Task::named(named)) {
                (None, Some(named)) => task = Some(named),
                _ => return Err(Error::UnknownTask { word }),
            },
        }
    }

    let task = match (flags.help, task) {
        (true, _) => Task::Help,
        (false, Some(task)) => task,
        (false, None) => return Err(Error::NoTask),
    };

    refuse_what_does_not_apply(task, &flags)?;

    let sweeping = sweeping(&flags)?;

    Ok(asked(task, flags, sweeping))
}

fn value_of(words: &mut impl Iterator<Item = String>, flag: &'static str) -> Result<String, Error> {
    words.next().ok_or(Error::MissingValue { flag })
}

fn refuse_what_does_not_apply(task: Task, flags: &Flags) -> Result<(), Error> {
    if task == Task::Help {
        return Ok(());
    }

    let changed = [Task::Lint, Task::Test, Task::Check];
    let locked = [Task::Lint, Task::Test, Task::Unified, Task::Check];
    let nextest = [Task::Test, Task::Unified];
    let sweep = [Task::Sweep];

    let given: [(&'static str, bool, &[Task]); 15] = [
        ("--check", flags.check, &[Task::Format]),
        ("--build", flags.build, &[Task::Ios]),
        ("--target", flags.target.is_some(), &[Task::Lint]),
        (
            "--changed",
            flags.changed || flags.since.is_some(),
            &changed,
        ),
        ("--locked", flags.locked, &locked),
        ("--one-target-dir", flags.one_target_dir, &[Task::Lint]),
        ("--full", flags.full, &changed),
        ("--", !flags.passed_on.is_empty(), &nextest),
        ("--dry-run", flags.dry_run, &sweep),
        ("--budget-only", flags.budget_only, &sweep),
        ("--older-than", flags.older_than.is_some(), &sweep),
        ("--budget", !flags.budgets.is_empty(), &sweep),
        ("--floor", flags.floor.is_some(), &sweep),
        ("--refuse-under-floor", flags.refuse_under_floor, &sweep),
        ("--leave", !flags.left_alone.is_empty(), &sweep),
    ];

    match given
        .into_iter()
        .find(|(_, set, tasks)| *set && !tasks.contains(&task))
    {
        Some((flag, ..)) => Err(Error::NotForTask {
            flag,
            task: task.word(),
        }),
        None => Ok(()),
    }
}

fn sweeping(flags: &Flags) -> Result<Sweeping, Error> {
    let mut sweeping = Sweeping {
        dry_run: flags.dry_run,
        budget_only: flags.budget_only,
        refuse_under_floor: flags.refuse_under_floor || flags.floor.is_some(),
        ..Sweeping::default()
    };

    if let Some(days) = &flags.older_than {
        sweeping.untouched_for_days = days.parse().map_err(|_| Error::InvalidDays {
            value: days.clone(),
        })?;
    }

    if let Some(floor) = &flags.floor {
        sweeping.floor = size_for("--floor", floor)?;
    }

    for budget in &flags.budgets {
        let Some((word, size)) = budget.split_once('=') else {
            return Err(Error::InvalidSize {
                flag: "--budget",
                value: budget.clone(),
            });
        };
        let kind = folder_named(word)?;

        sweeping.budgets.push((kind, size_for("--budget", size)?));
    }

    for word in &flags.left_alone {
        sweeping.left_alone.push(folder_named(word)?);
    }
    Ok(sweeping)
}

fn folder_named(word: &str) -> Result<Kind, Error> {
    Kind::named(word).ok_or_else(|| Error::UnknownFolder {
        word: word.to_owned(),
    })
}

fn size_for(flag: &'static str, value: &str) -> Result<u64, Error> {
    sweep::bytes_named(value).ok_or_else(|| Error::InvalidSize {
        flag,
        value: value.to_owned(),
    })
}

fn asked(task: Task, flags: Flags, sweeping: Sweeping) -> Asked {
    let scope = match (flags.changed, flags.since) {
        (_, Some(since)) => Scope::Changed { since },
        (true, None) => Scope::Changed {
            since: DEFAULT_SINCE.to_owned(),
        },
        (false, None) => Scope::Whole,
    };

    Asked {
        task,
        check: flags.check,
        build: flags.build,
        scope,
        target: flags.target,
        locked: flags.locked,
        one_target_dir: flags.one_target_dir,
        keep_going: flags.keep_going,
        depth: if flags.full {
            Depth::Full
        } else {
            Depth::Quick
        },
        output: if flags.verbose {
            Output::Streamed
        } else {
            Output::Kept
        },
        passed_on: flags.passed_on,
        sweeping,
    }
}
