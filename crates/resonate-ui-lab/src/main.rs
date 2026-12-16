mod error;
mod grammar;
#[cfg(target_os = "linux")]
mod picture;
#[cfg(target_os = "linux")]
mod references;
#[cfg(target_os = "linux")]
mod shoot;
mod state;
mod switches;
mod window;

use std::{process::ExitCode, time::Duration};

use clap::Parser as _;
use resonate_lab::SceneName;
use tracing_subscriber::EnvFilter;

use crate::{
    error::{Error, Result},
    grammar::{Command, Grammar, Opening},
    state::Opened,
    switches::{Switch, Switches},
    window::Shown,
};

const LOG_VARIABLE: &str = "RESONATE_LOG";
const DEFAULT_LOG: &str = "warn";

fn logging() -> Result<()> {
    let filter =
        EnvFilter::try_from_env(LOG_VARIABLE).unwrap_or_else(|_| EnvFilter::new(DEFAULT_LOG));

    tracing_subscriber::fmt()
        .with_env_filter(filter)
        .with_writer(std::io::stderr)
        .try_init()
        .map_err(|_| Error::LoggingAlreadyInstalled)
}

fn listed() {
    let scenes: Vec<&str> = SceneName::ALL.map(SceneName::as_str).to_vec();

    println!("scene: {}", scenes.join(" "));

    for switch in Switch::ALL {
        println!("{switch}: {}", switch.spellings().join(" "));
    }

    #[cfg(target_os = "linux")]
    println!("reference: {}", references::listed().join(" "));
}

fn opened(opening: Opening) -> Result<()> {
    if let Some(ready) = opening.ready {
        let scene = opening.scene.ok_or(Error::NothingToReopen)?;
        let switches = opening.switched.over(Switches::AS_BUILT)?;

        return window::run(
            Opened { scene, switches },
            Shown::Shot {
                ready,
                within: Duration::from_secs(opening.settle_within),
            },
        );
    }

    let kept = state::kept_at()?;
    let last = if opening.fresh {
        None
    } else {
        state::last(&kept)?
    };
    let scene = opening
        .scene
        .or(last.map(|last| last.scene))
        .ok_or(Error::NothingToReopen)?;
    let switches = opening
        .switched
        .over(last.map_or(Switches::AS_BUILT, |last| last.switches))?;

    let shown = Opened { scene, switches };

    state::keep(&kept, &shown)?;
    window::run(shown, Shown::Switchable { kept })
}

fn ran(grammar: Grammar) -> Result<()> {
    match grammar.command {
        Some(Command::List) => {
            listed();
            Ok(())
        }

        #[cfg(target_os = "linux")]
        Some(Command::Shoot(shooting)) => shoot::shoot(&shooting),
        #[cfg(target_os = "linux")]
        Some(Command::Check(checking)) => references::check(&checking),
        #[cfg(target_os = "linux")]
        Some(Command::Record(referencing)) => references::record(&referencing),
        None => opened(grammar.opening),
    }
}

fn main() -> ExitCode {
    let grammar = Grammar::parse();

    match logging().and_then(|()| ran(grammar)) {
        Ok(()) => ExitCode::SUCCESS,

        Err(error) => {
            eprintln!("ui-lab: {error}");

            let mut cause = std::error::Error::source(&error);

            while let Some(source) = cause {
                eprintln!("  because {source}");
                cause = source.source();
            }
            ExitCode::FAILURE
        }
    }
}
