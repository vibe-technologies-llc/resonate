mod choice;
mod folders;
mod outside;
mod sizes;
mod units;

#[cfg(test)]
mod tests;

use std::{
    fs::{self, File, OpenOptions, TryLockError},
    io,
    path::Path,
    thread,
    time::{Duration, SystemTime},
};

use self::{
    choice::{Chosen, Rule, Why},
    folders::Folder,
    units::Unit,
};
pub use self::{
    folders::Kind,
    sizes::{bytes_named, shown},
};
use crate::error::Error;

pub const UNTOUCHED_FOR_DAYS: u64 = 7;
pub const FREE_SPACE_FLOOR: u64 = 20 << 30;
const SECONDS_A_DAY: u64 = 24 * 60 * 60;
const UNITS_LISTED_A_FOLDER: usize = 12;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Sweeping {
    pub dry_run: bool,
    pub budget_only: bool,
    pub untouched_for_days: u64,
    pub budgets: Vec<(Kind, u64)>,
    pub floor: u64,
    pub refuse_under_floor: bool,
    pub left_alone: Vec<Kind>,
}

impl Default for Sweeping {
    fn default() -> Self {
        Self {
            dry_run: false,
            budget_only: false,
            untouched_for_days: UNTOUCHED_FOR_DAYS,
            budgets: Vec::new(),
            floor: FREE_SPACE_FLOOR,
            refuse_under_floor: false,
            left_alone: Vec::new(),
        }
    }
}

impl Sweeping {
    fn budget_of(&self, kind: Kind) -> u64 {
        self.budgets
            .iter()
            .rev()
            .find_map(|(named, budget)| (*named == kind).then_some(*budget))
            .unwrap_or(kind.budget())
    }

    fn window(&self) -> Duration {
        Duration::from_secs(self.untouched_for_days.saturating_mul(SECONDS_A_DAY))
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Outcome {
    folder: Folder,
    budget: u64,
    bytes: u64,
    units: Vec<Unit>,
    chosen: Option<Chosen>,
}

impl Outcome {
    fn going(&self) -> u64 {
        self.chosen
            .as_ref()
            .map_or(0, |chosen| chosen.bytes(&self.units))
    }

    fn left(&self) -> u64 {
        self.bytes.saturating_sub(self.going())
    }
}

pub fn run(root: &Path, sweeping: &Sweeping) -> Result<(), Error> {
    let checkouts = folders::checkouts(root)?;

    let mut folders: Vec<Folder> = checkouts
        .iter()
        .flat_map(|checkout| folders::folders_of(checkout))
        .collect();

    let outside = outside::folders_of(&checkouts, &outside::Environment::here(), &folders);

    folders.extend(outside);
    folders.retain(|folder| !sweeping.left_alone.contains(&folder.kind));

    let now = SystemTime::now();

    let outcomes = thread::scope(|scope| {
        let sweeps: Vec<_> = folders
            .iter()
            .map(|folder| scope.spawn(move || swept(folder, sweeping, now)))
            .collect();

        sweeps
            .into_iter()
            .map(|sweep| {
                sweep
                    .join()
                    .unwrap_or_else(|panic| std::panic::resume_unwind(panic))
            })
            .collect::<Result<Vec<_>, Error>>()
    })?;

    for outcome in &outcomes {
        if let Some(told) = told(outcome, root, sweeping) {
            print!("{told}");
        }
    }

    if sweeping.refuse_under_floor {
        under_the_floor(root, &outcomes, sweeping)?;
    }
    Ok(())
}

fn swept(folder: &Folder, sweeping: &Sweeping, now: SystemTime) -> Result<Outcome, Error> {
    let budget = sweeping.budget_of(folder.kind);
    let bytes = units::bytes_of(folder)?;

    let mut outcome = Outcome {
        folder: folder.clone(),
        budget,
        bytes,
        units: Vec::new(),
        chosen: Some(Chosen::default()),
    };

    let nothing_past_the_budget = sweeping.budget_only && bytes <= budget;

    if nothing_past_the_budget && !sweeping.dry_run {
        return Ok(outcome);
    }

    let Some(claim) = claimed(folder)? else {
        outcome.chosen = None;
        return Ok(outcome);
    };
    let claim = (!sweeping.dry_run).then_some(claim);

    if nothing_past_the_budget {
        return Ok(outcome);
    }

    if claim.is_some() {
        outcome.bytes = units::bytes_of(folder)?;
    }

    let rule = Rule {
        now,
        untouched_for: (!sweeping.budget_only).then_some(sweeping.window()),
        budget,
    };

    outcome.units = units::units_of(folder)?;

    let chosen = choice::chosen(&outcome.units, outcome.bytes, &rule);

    if !sweeping.dry_run {
        for (index, _) in &chosen.going {
            for path in &outcome.units[*index].paths {
                removed(path)?;
            }
        }
    }

    drop(claim);

    outcome.chosen = Some(chosen);
    Ok(outcome)
}

fn claimed(folder: &Folder) -> Result<Option<Vec<File>>, Error> {
    if folder.kind.shape() != folders::Shape::Cargo {
        return Ok(Some(Vec::new()));
    }

    let mut held = Vec::new();

    for profile in units::profiles_of(&folder.path) {
        for lock in units::locks_within(&profile) {
            let lock_error = |source| Error::Lock {
                path: lock.clone(),
                source,
            };

            let file = match OpenOptions::new().read(true).write(true).open(&lock) {
                Ok(file) => file,
                Err(source) if source.kind() == io::ErrorKind::NotFound => continue,
                Err(source) => return Err(lock_error(source)),
            };

            match file.try_lock() {
                Ok(()) => held.push(file),
                Err(TryLockError::WouldBlock) => return Ok(None),

                Err(TryLockError::Error(source)) if source.kind() == io::ErrorKind::Unsupported => {
                }

                Err(TryLockError::Error(source)) => return Err(lock_error(source)),
            }
        }
    }
    Ok(Some(held))
}

fn removed(path: &Path) -> Result<(), Error> {
    let remove_error = |source| Error::Remove {
        path: path.to_path_buf(),
        source,
    };

    let gone = match fs::symlink_metadata(path) {
        Ok(metadata) if metadata.is_dir() => fs::remove_dir_all(path),
        Ok(_) => fs::remove_file(path),
        Err(source) => Err(source),
    };

    match gone {
        Ok(()) => Ok(()),
        Err(source) if source.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(source) => Err(remove_error(source)),
    }
}

fn told(outcome: &Outcome, root: &Path, sweeping: &Sweeping) -> Option<String> {
    let named = outcome.folder.named_within(root);
    let size = shown(outcome.bytes);
    let budget = shown(outcome.budget);
    let over = outcome.left() > outcome.budget;

    let Some(chosen) = &outcome.chosen else {
        return (sweeping.dry_run || over).then(|| {
            format!("{named}: {size} of a {budget} budget, passed over: a running build holds it\n")
        });
    };

    if chosen.going.is_empty() {
        return match (over, sweeping.dry_run) {
            (true, _) => Some(format!(
                "{named}: {size}, over its {budget} budget with only the newest of each output left\n"
            )),
            (false, true) => Some(format!(
                "{named}: {size} of a {budget} budget, nothing to remove\n"
            )),
            (false, false) => None,
        };
    }

    let verb = if sweeping.dry_run {
        "would remove"
    } else {
        "removed"
    };
    let mut told = format!(
        "{named}: {size} of a {budget} budget, {verb} {} ({}), {} left\n",
        shown(outcome.going()),
        reasons(chosen, sweeping.untouched_for_days),
        shown(outcome.left()),
    );

    if sweeping.dry_run {
        told.push_str(&listed(outcome, chosen, root));
    }
    Some(told)
}

fn reasons(chosen: &Chosen, days: u64) -> String {
    [
        (
            chosen.counted(Why::Untouched),
            format!("untouched for {days} days"),
        ),
        (
            chosen.counted(Why::PastTheBudget),
            "the oldest past the budget".to_owned(),
        ),
    ]
    .into_iter()
    .filter(|(count, _)| *count > 0)
    .map(|(count, why)| format!("{count} {why}"))
    .collect::<Vec<_>>()
    .join(", ")
}

fn listed(outcome: &Outcome, chosen: &Chosen, root: &Path) -> String {
    let units = &outcome.units;
    let mut going: Vec<usize> = chosen.going.iter().map(|(index, _)| *index).collect();

    going.sort_by_key(|index| std::cmp::Reverse(units[*index].bytes));

    let mut listed = String::new();

    for index in going.iter().take(UNITS_LISTED_A_FOLDER) {
        let unit = &units[*index];
        let path = unit.paths[0].strip_prefix(root).unwrap_or(&unit.paths[0]);

        listed.push_str(&format!("    {} {}\n", path.display(), shown(unit.bytes)));
    }

    let rest = &going[going.len().min(UNITS_LISTED_A_FOLDER)..];

    if !rest.is_empty() {
        listed.push_str(&format!(
            "    and {} more, {}\n",
            rest.len(),
            shown(rest.iter().map(|index| units[*index].bytes).sum())
        ));
    }
    listed
}

fn under_the_floor(root: &Path, outcomes: &[Outcome], sweeping: &Sweeping) -> Result<(), Error> {
    let free = fs4::available_space(root).map_err(|source| Error::FreeSpace {
        path: root.to_path_buf(),
        source,
    })?;

    if free >= sweeping.floor {
        return Ok(());
    }

    let mut largest: Vec<&Outcome> = outcomes.iter().collect();

    largest.sort_by_key(|outcome| std::cmp::Reverse(outcome.left()));

    println!(
        "{} free, under the {} floor; the build folders, largest first (`cargo xtask sweep --dry-run` lists what no build touched in {} days):",
        shown(free),
        shown(sweeping.floor),
        sweeping.untouched_for_days
    );

    for outcome in largest {
        let held = if outcome.chosen.is_none() {
            ", held by a running build"
        } else {
            ""
        };

        println!(
            "    {}: {}{held}",
            outcome.folder.named_within(root),
            shown(outcome.left())
        );
    }

    Err(Error::UnderTheFloor {
        free,
        floor: sweeping.floor,
    })
}
