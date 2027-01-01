use super::{DEFAULT_SINCE, Scope, Task, USAGE, parsed};
use crate::{
    error::Error,
    plan::Depth,
    run::Output,
    sweep::{self, FREE_SPACE_FLOOR, Kind, UNTOUCHED_FOR_DAYS},
};

fn words(line: &str) -> Vec<String> {
    line.split_whitespace().map(str::to_owned).collect()
}

#[test]
fn a_task_alone_runs_over_the_whole_workspace_and_keeps_its_output() {
    let asked = parsed(words("lint")).unwrap();

    assert_eq!(asked.task, Task::Lint);
    assert_eq!(asked.scope, Scope::Whole);
    assert_eq!(asked.output, Output::Kept);
    assert_eq!(asked.depth, Depth::Quick);
    assert!(!asked.locked && !asked.keep_going);
}

#[test]
fn full_asks_for_every_line_ci_runs_and_only_where_there_are_lines_to_run() {
    let check = parsed(words("check --full")).unwrap();
    let lint = parsed(words("lint --full --target aarch64-apple-darwin")).unwrap();
    let format = parsed(words("fmt --full"));

    assert_eq!(check.depth, Depth::Full);
    assert_eq!(lint.depth, Depth::Full);
    assert!(matches!(
        format,
        Err(Error::NotForTask {
            flag: "--full",
            task: "fmt"
        })
    ));
}

#[test]
fn one_target_directory_is_asked_for_by_lint_alone() {
    let apart = parsed(words("lint --full")).unwrap();
    let together = parsed(words("lint --full --one-target-dir")).unwrap();
    let check = parsed(words("check --one-target-dir"));

    assert!(!apart.one_target_dir);
    assert!(together.one_target_dir);
    assert!(matches!(
        check,
        Err(Error::NotForTask {
            flag: "--one-target-dir",
            task: "check"
        })
    ));
}

#[test]
fn changed_compares_against_origin_master_unless_since_names_another() {
    let changed = parsed(words("check --changed")).unwrap();
    let since = parsed(words("test --since HEAD~3")).unwrap();

    assert_eq!(
        changed.scope,
        Scope::Changed {
            since: DEFAULT_SINCE.to_owned()
        }
    );
    assert_eq!(
        since.scope,
        Scope::Changed {
            since: "HEAD~3".to_owned()
        }
    );
}

#[test]
fn what_follows_two_dashes_is_handed_to_nextest_whole() {
    let asked = parsed(words("test --locked -- sync:: --no-capture")).unwrap();

    assert!(asked.locked);
    assert_eq!(asked.passed_on, words("sync:: --no-capture"));
}

#[test]
fn a_flag_is_refused_where_its_task_has_no_use_for_it() {
    let format_target = parsed(words("fmt --target aarch64-apple-darwin"));
    let lint_check = parsed(words("lint --check"));
    let check_passed_on = parsed(words("check -- sync::"));

    assert!(matches!(
        format_target,
        Err(Error::NotForTask {
            flag: "--target",
            task: "fmt"
        })
    ));
    assert!(matches!(
        lint_check,
        Err(Error::NotForTask {
            flag: "--check",
            task: "lint"
        })
    ));
    assert!(matches!(
        check_passed_on,
        Err(Error::NotForTask {
            flag: "--",
            task: "check"
        })
    ));
}

#[test]
fn an_unknown_word_a_second_task_and_a_missing_value_are_each_refused() {
    let unknown = parsed(words("lnit"));
    let second = parsed(words("lint test"));
    let flag = parsed(words("lint --fast"));
    let missing = parsed(words("lint --target"));
    let nothing = parsed(words(""));

    assert!(matches!(unknown, Err(Error::UnknownTask { word }) if word == "lnit"));
    assert!(matches!(second, Err(Error::UnknownTask { word }) if word == "test"));
    assert!(matches!(flag, Err(Error::UnknownFlag { flag }) if flag == "--fast"));
    assert!(matches!(
        missing,
        Err(Error::MissingValue { flag: "--target" })
    ));
    assert!(matches!(nothing, Err(Error::NoTask)));
}

#[test]
fn help_is_answered_whatever_else_is_asked() {
    let word = parsed(words("help")).unwrap();
    let flag = parsed(words("lint --check --help")).unwrap();
    let verbose = parsed(words("ios --build -v")).unwrap();

    assert_eq!(word.task, Task::Help);
    assert_eq!(flag.task, Task::Help);
    assert_eq!(verbose.output, Output::Streamed);
    assert!(verbose.build);
}

#[test]
fn audit_is_a_task_that_takes_no_cargo_flag() {
    let asked = parsed(words("audit")).unwrap();
    let locked = parsed(words("audit --locked"));

    assert_eq!(asked.task, Task::Audit);
    assert!(matches!(
        locked,
        Err(Error::NotForTask {
            flag: "--locked",
            task: "audit"
        })
    ));
}

#[test]
fn unified_takes_locked_and_nextest_args_and_refuses_changed() {
    let asked = parsed(words("unified --locked -- --profile ci")).unwrap();
    let changed = parsed(words("unified --changed"));

    assert_eq!(asked.task, Task::Unified);
    assert!(asked.locked);
    assert_eq!(asked.passed_on, words("--profile ci"));
    assert!(matches!(
        changed,
        Err(Error::NotForTask {
            flag: "--changed",
            task: "unified"
        })
    ));
}

#[test]
fn sweep_reads_its_window_its_budgets_and_its_floor() {
    let plain = parsed(words("sweep")).unwrap();
    let asked = parsed(words(
        "sweep --dry-run --older-than 3 --budget target=30G --budget ipa=100M --floor 25G --leave gradle --leave cxx",
    ))
    .unwrap();
    let hook = parsed(words("sweep --budget-only")).unwrap();

    assert_eq!(plain.task, Task::Sweep);
    assert_eq!(plain.sweeping.untouched_for_days, UNTOUCHED_FOR_DAYS);
    assert_eq!(plain.sweeping.floor, FREE_SPACE_FLOOR);
    assert!(!plain.sweeping.refuse_under_floor && !plain.sweeping.dry_run);
    assert!(asked.sweeping.dry_run && asked.sweeping.refuse_under_floor);
    assert_eq!(asked.sweeping.untouched_for_days, 3);
    assert_eq!(
        asked.sweeping.budgets,
        vec![(Kind::Target, 30 << 30), (Kind::Ipas, 100 << 20)]
    );
    assert_eq!(asked.sweeping.floor, 25 << 30);
    assert_eq!(asked.sweeping.left_alone, vec![Kind::Gradle, Kind::Cxx]);
    assert!(hook.sweeping.budget_only && !hook.sweeping.refuse_under_floor);
}

#[test]
fn a_sweep_flag_is_refused_beside_another_task_and_a_bad_value_is_named() {
    let lint_dry = parsed(words("lint --dry-run"));
    let sweep_locked = parsed(words("sweep --locked"));
    let days = parsed(words("sweep --older-than week"));
    let size = parsed(words("sweep --floor plenty"));
    let folder = parsed(words("sweep --budget targets=4G"));
    let unsplit = parsed(words("sweep --budget 4G"));
    let left = parsed(words("sweep --leave gradles"));

    assert!(matches!(
        lint_dry,
        Err(Error::NotForTask {
            flag: "--dry-run",
            task: "lint"
        })
    ));
    assert!(matches!(
        sweep_locked,
        Err(Error::NotForTask {
            flag: "--locked",
            task: "sweep"
        })
    ));
    assert!(matches!(days, Err(Error::InvalidDays { value }) if value == "week"));
    assert!(matches!(
        size,
        Err(Error::InvalidSize { flag: "--floor", value }) if value == "plenty"
    ));
    assert!(matches!(folder, Err(Error::UnknownFolder { word }) if word == "targets"));
    assert!(matches!(left, Err(Error::UnknownFolder { word }) if word == "gradles"));
    assert!(matches!(
        unsplit,
        Err(Error::InvalidSize { flag: "--budget", value }) if value == "4G"
    ));
}

#[test]
fn the_usage_names_every_folder_with_the_budget_it_has() {
    for kind in Kind::ALL {
        let named = format!("{} (", kind.word());
        let at = USAGE
            .find(&named)
            .unwrap_or_else(|| panic!("the usage names {}", kind.word()));

        let budget = &USAGE[at + named.len()..];
        let budget = &budget[..budget.find(')').expect("a budget is closed")];

        assert_eq!(
            sweep::bytes_named(budget),
            Some(kind.budget()),
            "{}",
            kind.word()
        );
    }

    assert!(USAGE.contains(&format!("({UNTOUCHED_FOR_DAYS})")));
    assert!(USAGE.contains(&format!("touched in {UNTOUCHED_FOR_DAYS} days")));
    assert!(USAGE.contains(&format!("floor ({}G)", FREE_SPACE_FLOOR >> 30)));
}
