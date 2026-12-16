use std::time::SystemTime;

use resonate_core::Switch;
use resonate_library::{
    Library, NewFrom, NewRelease, NewReleasesOptions, NewReleasesSummary, PassKind, Stopped,
};

use crate::{
    Error, Result,
    cli::NewArgs,
    config::Config,
    error::{Given, Named},
    missing::folded_name,
    online::{self, Asking},
    passes::{finished, until_told},
    playlist::ago,
    scanning::asked_for,
    table::Table,
    words,
    words::columns,
};

pub fn run(library: &Library, config: &Config, args: &NewArgs) -> Result<()> {
    if let Some(title) = args.want.as_deref() {
        return want(library, config, title, args.artist.as_deref());
    }

    if let Some(title) = args.dismiss.as_deref() {
        return dismiss(library, title, args.artist.as_deref());
    }

    if args.look {
        look(library, config, from_of(config, args.favourites))?;
    }
    listed(library)
}

pub fn from_of(config: &Config, favourites: bool) -> NewFrom {
    match favourites || config.is_on(Switch::NewReleasesFavouritesOnly) {
        true => NewFrom::Favourites,
        false => NewFrom::EveryArtist,
    }
}

fn look(library: &Library, config: &Config, from: NewFrom) -> Result<()> {
    let reference = online::musicbrainz_itself_asked_for(config, Asking::InTheBackground)?;
    let summary = until_told(library.look_for_new_releases(
        reference,
        NewReleasesOptions {
            from,
            asked_at: SystemTime::now(),
        },
    )?)?;

    said!("{}", looked(&summary));

    if let Some(stopped) = summary.stopped_by {
        said!("{}", stopped_by(stopped));
    }
    finished(PassKind::NewReleases, summary.cancelled)
}

fn looked(summary: &NewReleasesSummary) -> String {
    match summary.stats.due {
        0 => words::new_releases::nobody_due().to_owned(),
        _ => words::new_releases::Looked {
            asked: summary.stats.asked,
            found: summary.stats.found,
        }
        .said(),
    }
}

fn stopped_by(stopped: Stopped) -> String {
    match stopped {
        Stopped::Unreached(op) => words::main::stopped_unreached(asked_for(op)),
        Stopped::RefusedInARow(op) => words::main::stopped_refused_in_a_row(asked_for(op)),
        Stopped::Offline => words::main::stopped_offline().to_owned(),
        Stopped::Metered => words::main::stopped_metered().to_owned(),
    }
}

fn listed(library: &Library) -> Result<()> {
    let found = library.new_releases(None)?;

    if found.is_empty() {
        said!("{}", words::new_releases::nothing_new());
        return Ok(());
    }

    let mut table = Table::new(vec![
        columns::artist(),
        columns::release(),
        columns::kind(),
        columns::first_released(),
        columns::found(),
    ]);

    for release in &found {
        table.push(vec![
            release.artist_name.clone(),
            release.title.clone(),
            release.kind.clone().unwrap_or_else(|| "-".to_owned()),
            release.first_released.clone(),
            ago(Some(release.found)),
        ]);
    }

    said_on!("{}", table.render());
    library.tell_of_new_releases(
        &found
            .iter()
            .map(|release| release.group.clone())
            .collect::<Vec<_>>(),
    )?;
    Ok(())
}

fn named(library: &Library, title: &str, artist: Option<&str>) -> Result<Vec<NewRelease>> {
    let found: Vec<NewRelease> = library
        .new_releases(None)?
        .into_iter()
        .filter(|release| folded_name(&release.title) == folded_name(title))
        .filter(|release| {
            artist.is_none_or(|artist| folded_name(&release.artist_name) == folded_name(artist))
        })
        .collect();

    if found.is_empty() {
        return Err(Error::NothingNamed {
            kind: Named::NewRelease,
            given: Given::new(title),
        });
    }
    Ok(found)
}

fn want(library: &Library, config: &Config, title: &str, artist: Option<&str>) -> Result<()> {
    let found = named(library, title, artist)?;
    let reference = online::reference_asked_for(config, Asking::ForTheListener)?;

    for release in &found {
        let wanted = library.want_album(reference.as_ref(), &release.group, None)?;

        said!(
            "{}",
            words::new_releases::Wanted {
                artist: release.artist_name.as_str(),
                songs: wanted.len(),
                title: release.title.as_str(),
            }
            .said()
        );
    }

    said!("{}", words::new_releases::fetched_by_the_next_poll());
    Ok(())
}

fn dismiss(library: &Library, title: &str, artist: Option<&str>) -> Result<()> {
    let found = named(library, title, artist)?;

    for release in &found {
        library.dismiss_new_release(&release.group)?;
        said!(
            "{}",
            words::wanting::DismissedBy {
                artist: &release.artist_name,
                title: &release.title
            }
            .said()
        );
    }
    Ok(())
}

#[cfg(feature = "ui")]
const NAMED_IN_A_NOTICE_AT_MOST: usize = 5;

#[cfg(feature = "ui")]
pub fn told_in_the_window(teller: Option<resonate_mpris::Teller>) -> resonate_ui::TellsOfNew {
    std::sync::Arc::new(move |found: &[NewRelease]| {
        if let Some(teller) = &teller {
            teller.tell(told_of(found));
        }
    })
}

#[cfg(feature = "ui")]
fn told_of(found: &[NewRelease]) -> resonate_mpris::Told {
    let summary = match found {
        [only] => words::new_releases::new_from(only.artist_name.as_str()),
        _ => words::new_releases::new_releases_found(found.len()),
    };
    let named = found.iter().take(NAMED_IN_A_NOTICE_AT_MOST).map(|release| {
        words::new_releases::TitleBy {
            artist: release.artist_name.as_str(),
            title: release.title.as_str(),
        }
        .said()
    });
    let more = found.len().saturating_sub(NAMED_IN_A_NOTICE_AT_MOST);

    resonate_mpris::Told {
        summary,
        body: named
            .chain((more > 0).then(|| words::new_releases::and_more(more)))
            .collect::<Vec<_>>()
            .join("\n"),
        picture: None,
    }
}
