use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    thread,
    time::{Duration, SystemTime},
};

use resonate_core::{ArtistId, CivilDate, gaming};

use crate::{
    ArtistRelease, Error, Library, Mbid, PassHandle, PassKind, Reference, Refusing, Reply, Result,
    Stopped, pass::Cancelling, worth_keeping,
};

pub const NEW_RELEASES_ASKED_AGAIN_AFTER: Duration = Duration::from_secs(24 * 60 * 60);

pub const A_LATE_ENTRY_STAYS_NEW_FOR: Duration = Duration::from_secs(30 * 24 * 60 * 60);

pub const NEW_RELEASES_LISTED_AT_MOST: usize = 200;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum NewFrom {
    #[default]
    EveryArtist,
    Favourites,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NewReleasesOptions {
    pub from: NewFrom,
    pub asked_at: SystemTime,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NewRelease {
    pub group: Mbid,
    pub artist: ArtistId,
    pub artist_name: String,
    pub title: String,
    pub kind: Option<String>,
    pub first_released: String,
    pub found: SystemTime,
}

impl NewRelease {
    pub fn released_on(&self) -> Option<CivilDate> {
        released_on(&self.first_released)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct DueArtist {
    pub(crate) id: ArtistId,
    pub(crate) mbid: Mbid,
    pub(crate) asked: Option<SystemTime>,
}

#[derive(Debug, Default)]
pub struct NewReleasesProgress {
    due: AtomicU64,
    asked: AtomicU64,
    found: AtomicU64,
    cancelled: AtomicBool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct NewReleasesStats {
    pub due: u64,
    pub asked: u64,
    pub found: u64,
}

impl NewReleasesProgress {
    pub fn snapshot(&self) -> NewReleasesStats {
        NewReleasesStats {
            due: self.due.load(Ordering::Relaxed),
            asked: self.asked.load(Ordering::Relaxed),
            found: self.found.load(Ordering::Relaxed),
        }
    }

    pub fn cancel(&self) {
        self.cancelled.store(true, Ordering::Relaxed);
    }

    pub fn is_cancelled(&self) -> bool {
        self.cancelled.load(Ordering::Relaxed)
    }
}

impl Cancelling for NewReleasesProgress {
    fn cancel(&self) {
        NewReleasesProgress::cancel(self);
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct NewReleasesSummary {
    pub stats: NewReleasesStats,
    pub cancelled: bool,
    pub stopped_by: Option<Stopped>,
}

pub type NewReleasesHandle = PassHandle<NewReleasesProgress, NewReleasesSummary>;

pub(crate) fn start(
    library: Library,
    reference: Arc<dyn Reference>,
    options: NewReleasesOptions,
) -> Result<NewReleasesHandle> {
    let progress = Arc::new(NewReleasesProgress::default());
    let owned = Arc::clone(&progress);

    let thread = thread::Builder::new()
        .name("resonate-new-releases".to_owned())
        .spawn(move || run(&library, reference.as_ref(), options, &progress))
        .map_err(|source| Error::ThreadSpawn { source })?;

    Ok(PassHandle::of(PassKind::NewReleases, owned, thread))
}

fn run(
    library: &Library,
    reference: &dyn Reference,
    options: NewReleasesOptions,
    progress: &NewReleasesProgress,
) -> Result<NewReleasesSummary> {
    let due = library.artists_due_for_new_releases(options.from, options.asked_at)?;

    progress.due.store(
        u64::try_from(due.len()).unwrap_or(u64::MAX),
        Ordering::Relaxed,
    );

    let stopped_by = match ask_each(library, reference, &due, options.asked_at, progress) {
        Ok(()) => None,
        Err(Error::Unreachable { op, source }) => {
            tracing::warn!(
                error = %source,
                ?op,
                "MusicBrainz could not be reached, and the look for new releases ends here"
            );
            Some(Stopped::Unreached(op))
        }
        Err(Error::Offline { op }) => {
            tracing::info!(
                ?op,
                "the network was switched off, and the look for new releases ends here"
            );
            Some(Stopped::Offline)
        }
        Err(Error::Metered { op }) => {
            tracing::info!(
                ?op,
                "the connection is metered, and the look for new releases ends here"
            );
            Some(Stopped::Metered)
        }
        Err(Error::RefusedInARow { op, refusals }) => {
            tracing::warn!(
                ?op,
                refusals,
                "MusicBrainz refused every ask for a while, and the look for new releases ends here"
            );
            Some(Stopped::RefusedInARow(op))
        }
        Err(other) => return Err(other),
    };

    Ok(NewReleasesSummary {
        stats: progress.snapshot(),
        cancelled: progress.is_cancelled(),
        stopped_by,
    })
}

fn ask_each(
    library: &Library,
    reference: &dyn Reference,
    due: &[DueArtist],
    asked_at: SystemTime,
    progress: &NewReleasesProgress,
) -> Result<()> {
    let refusing = Refusing::default();

    for artist in due {
        gaming::wait(&|| progress.is_cancelled());
        if progress.is_cancelled() {
            return Ok(());
        }

        let released = match refusing.heard(reference.release_groups_of(&artist.mbid, 0), || {})? {
            Reply::Answered(discography) => discography.releases,
            Reply::Refused => Vec::new(),
        };
        let found = library.land_new_releases(artist, &released, asked_at)?;

        progress.asked.fetch_add(1, Ordering::Relaxed);
        progress
            .found
            .fetch_add(u64::try_from(found).unwrap_or(u64::MAX), Ordering::Relaxed);
    }
    Ok(())
}

pub(crate) fn new_since(asked_before: Option<SystemTime>, asked_at: SystemTime) -> CivilDate {
    let last = asked_before.unwrap_or(asked_at);

    CivilDate::at(
        last.checked_sub(A_LATE_ENTRY_STAYS_NEW_FOR)
            .unwrap_or(SystemTime::UNIX_EPOCH),
    )
}

pub(crate) fn is_new(release: &ArtistRelease, since: CivilDate) -> bool {
    worth_keeping(release)
        && release
            .first_released
            .as_deref()
            .and_then(earliest_day)
            .is_some_and(|day| day >= since)
}

fn earliest_day(date: &str) -> Option<CivilDate> {
    let mut parts = date.trim().split('-');

    let year = figure(parts.next()?, 4)?;
    let month = parts.next().map_or(Some(1), |month| figure(month, 2))?;
    let day = parts.next().map_or(Some(1), |day| figure(day, 2))?;

    let whole = parts.next().is_none() && (1..=12).contains(&month) && (1..=31).contains(&day);
    whole.then_some(CivilDate { year, month, day })
}

fn released_on(date: &str) -> Option<CivilDate> {
    (date.trim().len() == "yyyy-mm-dd".len())
        .then(|| earliest_day(date))
        .flatten()
}

fn figure(text: &str, digits: usize) -> Option<i64> {
    (text.len() == digits && text.bytes().all(|byte| byte.is_ascii_digit()))
        .then(|| text.parse().ok())
        .flatten()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn release(kind: &str, secondary: &[&str], first_released: Option<&str>) -> ArtistRelease {
        ArtistRelease {
            mbid: Mbid::new("c1d2e3f4-a5b6-4c7d-8e9f-0a1b2c3d4e5f").expect("an id"),
            title: "Tidal".to_owned(),
            kind: Some(kind.to_owned()),
            secondary: secondary.iter().map(|&kind| kind.to_owned()).collect(),
            first_released: first_released.map(str::to_owned),
        }
    }

    const fn day(year: i64, month: i64, day: i64) -> CivilDate {
        CivilDate { year, month, day }
    }

    #[test]
    fn a_partial_date_is_weighed_by_the_first_day_it_could_name() {
        let since = day(2026, 11, 4);

        assert!(is_new(&release("Album", &[], Some("2026-11-04")), since));
        assert!(is_new(&release("Album", &[], Some("2026-12")), since));
        assert!(is_new(&release("EP", &[], Some("2027")), since));
        assert!(!is_new(&release("Album", &[], Some("2026-11-03")), since));
        assert!(!is_new(&release("Album", &[], Some("2026-11")), since));
        assert!(!is_new(&release("Album", &[], Some("2026")), since));
    }

    #[test]
    fn a_release_with_no_date_or_one_kept_out_of_a_discography_is_never_new() {
        let since = day(2026, 11, 4);

        assert!(!is_new(&release("Album", &[], None), since));
        assert!(!is_new(&release("Album", &[], Some("soon")), since));
        assert!(!is_new(&release("Album", &[], Some("2026-13-01")), since));
        assert!(!is_new(
            &release("Album", &["Live"], Some("2026-12-01")),
            since
        ));
        assert!(!is_new(&release("Other", &[], Some("2026-12-01")), since));
        assert!(is_new(
            &release("Album", &["Soundtrack"], Some("2026-12-01")),
            since
        ));
    }

    #[test]
    fn a_release_counts_as_new_from_a_month_before_the_last_asking_or_before_now() {
        let now = SystemTime::UNIX_EPOCH + Duration::from_secs(1_796_342_400);
        let a_week_ago = now - Duration::from_secs(7 * 24 * 60 * 60);

        assert_eq!(new_since(None, now), day(2026, 11, 4));
        assert_eq!(new_since(Some(a_week_ago), now), day(2026, 10, 28));
    }

    #[test]
    fn only_a_whole_date_is_a_day_to_draw() {
        assert_eq!(released_on("2026-11-20"), Some(day(2026, 11, 20)));
        assert_eq!(released_on("2026-11"), None);
        assert_eq!(released_on("2026"), None);
    }
}
