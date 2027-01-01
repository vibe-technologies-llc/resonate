mod changed;
mod error;
mod grammar;
mod plan;
mod run;
mod sweep;
mod unified;

use std::{collections::BTreeSet, env, path::Path, process::ExitCode};

use crate::{
    changed::Touch,
    error::Error,
    grammar::{Asked, Scope, Task},
    plan::{Host, Selection, Step},
};

const ANDROID_SDK: &str = "ANDROID_HOME";

fn main() -> ExitCode {
    match done() {
        Ok(()) => ExitCode::SUCCESS,

        Err(error) => {
            eprintln!("xtask: {error}");
            ExitCode::FAILURE
        }
    }
}

fn done() -> Result<(), Error> {
    let asked = grammar::parsed(env::args().skip(1))?;

    if asked.task == Task::Help {
        print!("{}", grammar::USAGE);
        return Ok(());
    }

    let root = run::workspace_root()?;

    if asked.task == Task::Sweep {
        return sweep::run(&root, &asked.sweeping);
    }

    let steps = steps_for(&asked, &root)?;

    run::all(&root, &steps, asked.output, asked.keep_going)
}

fn steps_for(asked: &Asked, root: &Path) -> Result<Vec<Step>, Error> {
    let host = Host::here();

    Ok(match asked.task {
        Task::Help | Task::Sweep => Vec::new(),
        Task::Format => plan::format(asked.check),

        Task::Lint => {
            let steps = plan::lint(
                &selection(asked, root)?,
                asked.target.as_deref(),
                asked.locked,
                asked.depth,
            );

            if asked.one_target_dir {
                plan::in_one_target_dir(steps)
            } else {
                steps
            }
        }

        Task::Test => plan::test(
            &selection(asked, root)?,
            asked.locked,
            &asked.passed_on,
            host,
            asked.depth,
        ),

        Task::Unified => {
            let unified = unified::resolved(root, asked.locked, host)?;

            tell_unified(&unified);
            plan::unified(
                &unified.packages,
                &unified.features,
                asked.locked,
                &asked.passed_on,
                host,
            )
        }

        Task::Audit => audited()?,

        Task::Check => {
            let selection = selection(asked, root)?;

            let mut steps = plan::format(true);

            steps.extend(audited()?);
            steps.extend(plan::lint(&selection, None, asked.locked, asked.depth));
            steps.extend(plan::test(&selection, asked.locked, &[], host, asked.depth));
            steps
        }

        Task::Android => plan::android(&android_sdk()?),
        Task::Ios => plan::ios(asked.build),
    })
}

fn audited() -> Result<Vec<Step>, Error> {
    run::cargo_audit_installed()?;
    Ok(plan::audit())
}

fn selection(asked: &Asked, root: &Path) -> Result<Selection, Error> {
    let Scope::Changed { since } = &asked.scope else {
        return Ok(Selection::Workspace);
    };

    let files = changed::files(root, since)?;
    let members = changed::members(root)?;

    let selection = match changed::owners(&files, &members) {
        Touch::Everything => Selection::Workspace,
        Touch::These(touched) if touched.is_empty() => Selection::These(touched),
        Touch::These(touched) => Selection::These(changed::dependents(root, &touched)?),
    };

    tell(&selection, since, files.len());
    Ok(selection)
}

fn tell(selection: &Selection, since: &str, files: usize) {
    match selection {
        Selection::Workspace => {
            println!(
                "{files} files changed since {since}, one of them workspace-wide: every package"
            )
        }

        Selection::These(packages) => println!(
            "{files} files changed since {since}: {} packages changed or depending on one{}",
            packages.len(),
            listed(packages)
        ),
    }
}

fn tell_unified(unified: &unified::Unified) {
    let features = unified.feature_count();
    let dependencies = unified.features.len();
    let transitive = unified.transitive_only.len();

    if features == 0 {
        println!(
            "no direct dependency gains features under the workspace resolve ({transitive} transitive-only skipped)"
        );
    } else {
        println!(
            "{features} unified features across {dependencies} direct dependencies ({transitive} transitive-only skipped); testing {} packages",
            unified.packages.len()
        );
    }
}

fn listed(packages: &BTreeSet<String>) -> String {
    if packages.is_empty() {
        String::new()
    } else {
        format!(
            ": {}",
            packages
                .iter()
                .map(String::as_str)
                .collect::<Vec<_>>()
                .join(", ")
        )
    }
}

fn android_sdk() -> Result<String, Error> {
    env::var(ANDROID_SDK)
        .ok()
        .filter(|sdk| !sdk.is_empty())
        .ok_or(Error::NoAndroidSdk)
}
