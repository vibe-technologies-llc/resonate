use std::path::{Path, PathBuf};

use resonate_core::{MediaLocation, Switch};
use resonate_library::{
    Layout, Library, Move, OrganiseOptions, OrganiseSummary, PassKind, Refusal, Refused,
};
use resonate_mpris::Running;

use crate::{
    config::Config,
    error::Result,
    passes::{finished, none_failed, until_told},
    table::Table,
    words,
    words::columns,
};

#[derive(Clone, Copy)]
pub(crate) struct Organising {
    pub(crate) apply: bool,
    pub(crate) walk_back: bool,
}

pub(crate) fn organise(
    library: &Library,
    config: &Config,
    named: Option<&str>,
    roots: &[PathBuf],
    how: Organising,
) -> Result<()> {
    let layout = match named {
        Some(template) => Layout::read(template)?,
        None => config.organise_as(),
    };
    let summary = until_told(library.organise(OrganiseOptions {
        layout,
        roots: filed_from(roots),
        only: Vec::new(),
        apply: how.apply,
        walk_back: how.walk_back,
    })?)?;

    if how.walk_back && nothing_was_kept_to_put_back(&summary) {
        said!("{}", words::main::nothing_to_put_back());
        return Ok(());
    }

    said_on!("{}", organised(&summary, &library.roots()?, how.apply));

    if how.apply {
        tell_the_players_where_files_went(&summary);
    }

    finished(PassKind::Organise, summary.cancelled)?;
    none_failed(PassKind::Organise, failed_to_apply(&summary, how))
}

pub(crate) fn organise_what_arrived(
    library: &Library,
    config: &Config,
    arrived: Vec<PathBuf>,
) -> Result<()> {
    if arrived.is_empty() || !config.is_on(Switch::OrganiseNewSongs) {
        return Ok(());
    }

    let summary = until_told(library.organise(OrganiseOptions {
        layout: config.organise_as(),
        roots: Vec::new(),
        only: arrived,
        apply: true,
        walk_back: false,
    })?)?;

    said_on!("{}", organised(&summary, &library.roots()?, true));
    tell_the_players_where_files_went(&summary);
    finished(PassKind::Organise, summary.cancelled)?;
    none_failed(PassKind::Organise, summary.stats.failed)
}

fn nothing_was_kept_to_put_back(summary: &OrganiseSummary) -> bool {
    summary.plan.moves.is_empty() && summary.plan.refused.is_empty() && !summary.cancelled
}

fn failed_to_apply(summary: &OrganiseSummary, how: Organising) -> u64 {
    match (how.apply, how.walk_back) {
        (false, _) => 0,
        (true, false) => summary.stats.failed,
        (true, true) => summary.plan.refused.len() as u64,
    }
}

fn tell_the_players_where_files_went(summary: &OrganiseSummary) {
    let moved: Vec<(MediaLocation, MediaLocation)> = summary
        .plan
        .moves
        .iter()
        .flat_map(|planned| planned.files())
        .map(|(from, to)| (MediaLocation::local(from), MediaLocation::local(to)))
        .collect();

    if moved.is_empty() {
        return;
    }

    let running = match Running::listed() {
        Ok(running) => running,

        Err(error) => {
            tracing::debug!(%error, "no session bus to tell a running player where files went");
            return;
        }
    };

    for player in running {
        if let Err(error) = player.relocate(&moved) {
            tracing::warn!(
                %error,
                name = %player.name(),
                "a running player was not told where its queued files went"
            );
        }
    }
}

pub(crate) fn filed_from(roots: &[PathBuf]) -> Vec<PathBuf> {
    roots
        .iter()
        .map(|root| root.canonicalize().unwrap_or_else(|_| root.clone()))
        .collect()
}

fn organised(summary: &OrganiseSummary, roots: &[PathBuf], apply: bool) -> String {
    let plan = &summary.plan;

    if plan.moves.is_empty() && plan.refused.is_empty() {
        return format!("{}\n", words::main::nothing_to_organise());
    }

    let mut told = String::new();

    if !plan.moves.is_empty() {
        let mut table = Table::new(vec![columns::from(), columns::to()]);

        for (from, to) in plan.moves.iter().flat_map(Move::files) {
            table.push(vec![under_its_root(from, roots), under_its_root(to, roots)]);
        }

        told.push_str(&table.render());
    }

    for refused in &plan.refused {
        told.push_str(&left_standing(refused, roots));
        told.push('\n');
    }

    let stats = &summary.stats;
    let (moved, folders) = if apply {
        (
            words::main::moved(stats.moved),
            words::main::folders_pruned(stats.pruned),
        )
    } else {
        (
            words::main::would_move(plan.files_moving()),
            words::main::folders_to_empty(plan.folders.len()),
        )
    };

    told.push_str(
        &words::main::Organised {
            collided: stats.collided,
            failed: stats.failed,
            folders,
            moved,
            unchanged: stats.unchanged,
            unidentified: stats.unidentified,
        }
        .said(),
    );
    told.push('\n');

    if !apply {
        told.push_str(words::main::nothing_moved());
        told.push('\n');
    }

    if summary.cancelled {
        told.push_str(words::main::cancelled());
        told.push('\n');
    }
    told
}

fn left_standing(refused: &Refused, roots: &[PathBuf]) -> String {
    let standing = under_its_root(&refused.from, roots);
    let why = stands_because(&refused.refusal);

    match &refused.refusal {
        Refusal::Collided { with }
        | Refusal::SharesASheet { sheet: with }
        | Refusal::NamedFromAbove { sheet: with } => words::main::RefusedWith {
            standing,
            why,
            with: under_its_root(with, roots),
        }
        .said(),
        Refusal::Unmoved { kind } => words::main::RefusedKind {
            kind: kind.to_string(),
            standing,
            why,
        }
        .said(),
        _ => words::main::Refused { standing, why }.said(),
    }
}

fn stands_because(refusal: &Refusal) -> &'static str {
    match refusal {
        Refusal::Unidentified => words::main::unidentified(),
        Refusal::Loose => words::main::loose(),
        Refusal::Collided { .. } => words::main::collided(),
        Refusal::SharesASheet { .. } => words::main::shares_a_sheet(),
        Refusal::NamedFromAbove { .. } => words::main::named_from_above(),
        Refusal::OutOfReach => words::main::out_of_reach(),
        Refusal::SourceGone => words::main::source_gone(),
        Refusal::Unmoved { .. } => words::main::unmoved(),
    }
}

pub(crate) fn under_its_root(path: &Path, roots: &[PathBuf]) -> String {
    roots
        .iter()
        .find_map(|root| path.strip_prefix(root).ok())
        .unwrap_or(path)
        .display()
        .to_string()
}

#[cfg(test)]
mod tests {
    use std::{fs, slice};

    use super::*;
    use crate::{
        error::Error,
        fixtures::{ALBUM, ARTIST, TITLE, scanned, scratch, tagged_wave},
    };

    const LAYOUT: &str = "{album}/{title}";

    fn organised_once(name: &str) -> (PathBuf, Library, PathBuf) {
        let root = scratch(name).canonicalize().expect("a canonical folder");

        fs::write(
            root.join("a.wav"),
            tagged_wave(&[(TITLE, "Intro"), (ARTIST, "Ada"), (ALBUM, "First")]),
        )
        .expect("a song");

        let library = scanned(&root);
        let config = Config::default();

        organise(
            &library,
            &config,
            Some(LAYOUT),
            slice::from_ref(&root),
            Organising {
                apply: true,
                walk_back: false,
            },
        )
        .expect("an applied run");

        let moved = root.join("First/Intro.wav");

        assert!(moved.exists(), "the run did not file the song");
        (root, library, moved)
    }

    fn walked_back(library: &Library, root: &Path, apply: bool) -> OrganiseSummary {
        until_told(
            library
                .organise(OrganiseOptions {
                    layout: Layout::read(LAYOUT).expect("a layout"),
                    roots: vec![root.to_path_buf()],
                    only: Vec::new(),
                    apply,
                    walk_back: true,
                })
                .expect("a walk back"),
        )
        .expect("a summary")
    }

    #[test]
    fn a_move_the_walk_back_refuses_is_printed_and_the_command_exits_non_zero() {
        let (root, library, moved) = organised_once("organise-undo-refused");

        fs::remove_file(&moved).expect("the filed song removed");

        let summary = walked_back(&library, &root, true);
        let printed = organised(&summary, slice::from_ref(&root), true);

        fs::remove_dir_all(&root).expect("the scratch folder removed");

        assert!(summary.plan.moves.is_empty());
        assert_eq!(summary.plan.refused.len(), 1);
        assert!(!nothing_was_kept_to_put_back(&summary));
        assert!(printed.contains("Intro.wav"), "{printed}");
        assert_eq!(
            failed_to_apply(
                &summary,
                Organising {
                    apply: true,
                    walk_back: true
                }
            ),
            1
        );
    }

    #[test]
    fn an_undo_with_a_move_refused_answers_an_error() {
        let (root, library, moved) = organised_once("organise-undo-exit");

        fs::remove_file(&moved).expect("the filed song removed");

        let walked = organise(
            &library,
            &Config::default(),
            Some(LAYOUT),
            slice::from_ref(&root),
            Organising {
                apply: true,
                walk_back: true,
            },
        );

        fs::remove_dir_all(&root).expect("the scratch folder removed");

        assert!(matches!(
            walked,
            Err(Error::FilesFailed {
                pass: PassKind::Organise,
                failed: 1
            })
        ));
    }

    #[test]
    fn a_cancelled_walk_back_with_nothing_put_back_is_not_nothing_to_put_back() {
        let mut summary = OrganiseSummary::default();

        assert!(nothing_was_kept_to_put_back(&summary));

        summary.cancelled = true;

        assert!(!nothing_was_kept_to_put_back(&summary));
        assert!(matches!(
            finished(PassKind::Organise, summary.cancelled),
            Err(Error::Cancelled {
                pass: PassKind::Organise
            })
        ));
    }
}
