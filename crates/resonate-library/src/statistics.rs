use std::{
    collections::BTreeMap,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use resonate_core::{
    AlbumId, ArtistId, Calendar, TrackId,
    wrapped::{FormatShares, QuarterHeard, Ranked, Rhythm},
};
use rusqlite::{Connection, params};

use crate::{Error, Result, StoreOp, db::Inner, store, wrapped};

const SECONDS_PER_DAY: u64 = 86_400;
const DAYS_IN_A_WEEK: u64 = 7;
const DAYS_IN_A_MONTH: u64 = 30;
const DAYS_IN_A_YEAR: u64 = 365;

const A_WEEK: Duration = Duration::from_secs(DAYS_IN_A_WEEK * SECONDS_PER_DAY);
const A_MONTH: Duration = Duration::from_secs(DAYS_IN_A_MONTH * SECONDS_PER_DAY);
const A_YEAR: Duration = Duration::from_secs(DAYS_IN_A_YEAR * SECONDS_PER_DAY);

const NANOS_PER_SECOND: i64 = 1_000_000_000;
const SECONDS_PER_QUARTER_HOUR: i64 = 15 * 60;
const NANOS_PER_QUARTER_HOUR: i64 = SECONDS_PER_QUARTER_HOUR * NANOS_PER_SECOND;

const SINCE_THE_BEGINNING: i64 = i64::MIN;
const UNTIL_THE_END: i64 = i64::MAX;

const WHAT_WAS_HEARD: &str = "SELECT count(*)
              + (SELECT count(*) FROM unheld_listens u WHERE u.at >= ?1),
            coalesce(sum(l.heard), 0)
              + (SELECT coalesce(sum(p.heard), 0) FROM passes p WHERE p.at >= ?1)
              + (SELECT coalesce(sum(u.heard), 0) FROM unheld_listens u WHERE u.at >= ?1),
            count(DISTINCT l.track_id), count(DISTINCT t.album_id), count(DISTINCT t.artist_id)
       FROM listens l JOIN tracks t ON t.id = l.track_id
      WHERE l.at >= ?1";

const THE_TRACKS_MOST_LISTENED_TO: &str = "SELECT t.id, t.title, t.artist, t.album_id, 0, count(*),
            coalesce(sum(l.heard), 0) AS listened
       FROM listens l JOIN tracks t ON t.id = l.track_id
      WHERE l.at >= ?1
      GROUP BY t.id
      ORDER BY listened DESC, count(*) DESC, t.title COLLATE NOCASE
      LIMIT ?2";

const THE_ALBUMS_MOST_LISTENED_TO: &str = "SELECT a.id, a.title, owner.name, a.id, 0, count(*),
            coalesce(sum(l.heard), 0) AS listened
       FROM listens l
       JOIN tracks t ON t.id = l.track_id
       JOIN albums a ON a.id = t.album_id
       LEFT JOIN artists owner ON owner.id = a.artist_id
      WHERE l.at >= ?1
      GROUP BY a.id
      ORDER BY listened DESC, count(*) DESC, a.title COLLATE NOCASE
      LIMIT ?2";

const THE_ARTISTS_MOST_LISTENED_TO: &str = concat!(
    "SELECT r.id, r.name, NULL, NULL, ",
    store::portrayed!("r"),
    ", count(*),
            coalesce(sum(l.heard), 0) AS listened
       FROM listens l
       JOIN tracks t ON t.id = l.track_id
       JOIN artists r ON r.id = t.artist_id
      WHERE l.at >= ?1
      GROUP BY r.id
      ORDER BY listened DESC, count(*) DESC, r.name COLLATE NOCASE
      LIMIT ?2"
);

const WHAT_WAS_HEARD_EACH_QUARTER_HOUR: &str = "SELECT quarter, sum(plays), sum(listened) FROM (
         SELECT l.at / ?1 AS quarter, count(*) AS plays,
                coalesce(sum(l.heard), 0) AS listened
           FROM listens l
          WHERE l.at >= ?2
          GROUP BY quarter
         UNION ALL
         SELECT p.at / ?1 AS quarter, 0 AS plays,
                coalesce(sum(p.heard), 0) AS listened
           FROM passes p
          WHERE p.at >= ?2
          GROUP BY quarter
         UNION ALL
         SELECT u.at / ?1 AS quarter, count(*) AS plays,
                coalesce(sum(u.heard), 0) AS listened
           FROM unheld_listens u
          WHERE u.at >= ?2
          GROUP BY quarter
      )
      GROUP BY quarter
      ORDER BY quarter";

#[derive(Clone, Copy, Debug, Default, Hash, PartialEq, Eq)]
pub enum Window {
    Week,
    Month,
    Year,
    #[default]
    Everything,
}

impl Window {
    pub const ALL: [Self; 4] = [Self::Week, Self::Month, Self::Year, Self::Everything];

    pub const fn name(self) -> &'static str {
        match self {
            Self::Week => "week",
            Self::Month => "month",
            Self::Year => "year",
            Self::Everything => "everything",
        }
    }

    pub fn since(&self) -> Option<SystemTime> {
        let ago = match self {
            Self::Week => A_WEEK,
            Self::Month => A_MONTH,
            Self::Year => A_YEAR,
            Self::Everything => return None,
        };

        Some(SystemTime::now().checked_sub(ago).unwrap_or(UNIX_EPOCH))
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Statistics {
    pub plays: u64,
    pub listened: Duration,
    pub tracks: u64,
    pub albums: u64,
    pub artists: u64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Listened<Id> {
    pub id: Id,
    pub name: String,
    pub by: Option<String>,
    pub album: Option<AlbumId>,
    pub has_portrait: bool,
    pub plays: u64,
    pub listened: Duration,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct MostListened {
    pub tracks: Vec<Listened<TrackId>>,
    pub albums: Vec<Listened<AlbumId>>,
    pub artists: Vec<Listened<ArtistId>>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Day {
    pub at: SystemTime,
    pub plays: u64,
    pub listened: Duration,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Habits {
    pub rhythm: Rhythm,
    pub genres: Vec<Ranked>,
    pub formats: Option<FormatShares>,
}

struct Counted {
    period: i64,
    plays: i64,
    listened: i64,
}

pub(crate) fn statistics(inner: &Inner, window: Window) -> Result<Statistics> {
    let since = from_when(window);

    inner.read(|connection| {
        connection
            .query_row(WHAT_WAS_HEARD, params![since], |row| {
                Ok(Statistics {
                    plays: how_many(row.get(0)?),
                    listened: how_long(row.get(1)?),
                    tracks: how_many(row.get(2)?),
                    albums: how_many(row.get(3)?),
                    artists: how_many(row.get(4)?),
                })
            })
            .map_err(|source| Error::store(StoreOp::Query, source))
    })
}

pub(crate) fn most_listened(inner: &Inner, window: Window, most: usize) -> Result<MostListened> {
    let since = from_when(window);
    let most = most as i64;

    inner.read(|connection| {
        Ok(MostListened {
            tracks: listened(
                connection,
                THE_TRACKS_MOST_LISTENED_TO,
                since,
                most,
                TrackId::new,
            )?,
            albums: listened(
                connection,
                THE_ALBUMS_MOST_LISTENED_TO,
                since,
                most,
                AlbumId::new,
            )?,
            artists: listened(
                connection,
                THE_ARTISTS_MOST_LISTENED_TO,
                since,
                most,
                ArtistId::new,
            )?,
        })
    })
}

pub(crate) fn listening_by_day(inner: &Inner, window: Window) -> Result<Vec<Day>> {
    listening_by_day_in(inner, window, &Calendar::local(), SystemTime::now())
}

fn listening_by_day_in(
    inner: &Inner,
    window: Window,
    calendar: &Calendar,
    now: SystemTime,
) -> Result<Vec<Day>> {
    let since = from_when(window);
    let quarters = inner.read(|connection| quarters_heard(connection, since))?;

    Ok(days_from(&quarters, window, calendar, now))
}

fn days_from(
    quarters: &[Counted],
    window: Window,
    calendar: &Calendar,
    now: SystemTime,
) -> Vec<Day> {
    let counted = into_days(quarters, calendar);

    filled(
        &counted,
        first_day(window, &counted, calendar),
        calendar.day_of(now),
        calendar,
    )
}

pub(crate) fn habits(inner: &Inner, window: Window) -> Result<Habits> {
    habits_in(inner, window, &Calendar::local())
}

fn habits_in(inner: &Inner, window: Window, calendar: &Calendar) -> Result<Habits> {
    let since = from_when(window);

    inner.read(|connection| {
        let quarters = quarters_heard(connection, since)?;
        habits_from(connection, &quarters, since, calendar)
    })
}

pub(crate) fn days_and_habits(inner: &Inner, window: Window) -> Result<(Vec<Day>, Habits)> {
    days_and_habits_in(inner, window, &Calendar::local(), SystemTime::now())
}

fn days_and_habits_in(
    inner: &Inner,
    window: Window,
    calendar: &Calendar,
    now: SystemTime,
) -> Result<(Vec<Day>, Habits)> {
    let since = from_when(window);

    inner.read(|connection| {
        let quarters = quarters_heard(connection, since)?;
        let habits = habits_from(connection, &quarters, since, calendar)?;
        Ok((days_from(&quarters, window, calendar, now), habits))
    })
}

fn habits_from(
    connection: &Connection,
    quarters: &[Counted],
    since: i64,
    calendar: &Calendar,
) -> Result<Habits> {
    Ok(Habits {
        rhythm: Rhythm::across(
            quarters.iter().map(|quarter| QuarterHeard {
                at: store::from_nanos(quarter.period.saturating_mul(NANOS_PER_QUARTER_HOUR)),
                listened: how_long(quarter.listened),
            }),
            calendar,
        ),
        genres: wrapped::genres(connection, since, UNTIL_THE_END)?,
        formats: wrapped::formats(connection, since, UNTIL_THE_END)?,
    })
}

fn quarters_heard(connection: &Connection, since: i64) -> Result<Vec<Counted>> {
    let mut statement = connection
        .prepare(WHAT_WAS_HEARD_EACH_QUARTER_HOUR)
        .map_err(|source| Error::store(StoreOp::Prepare, source))?;

    statement
        .query_map(params![NANOS_PER_QUARTER_HOUR, since], |row| {
            Ok(Counted {
                period: row.get(0)?,
                plays: row.get(1)?,
                listened: row.get(2)?,
            })
        })
        .and_then(|rows| rows.collect::<rusqlite::Result<Vec<_>>>())
        .map_err(|source| Error::store(StoreOp::Query, source))
}

fn into_days(quarters: &[Counted], calendar: &Calendar) -> Vec<Counted> {
    let mut days: BTreeMap<i64, Counted> = BTreeMap::new();

    for quarter in quarters {
        let day = calendar.day_of(store::from_nanos(
            quarter.period.saturating_mul(NANOS_PER_QUARTER_HOUR),
        ));
        let held = days.entry(day).or_insert(Counted {
            period: day,
            plays: 0,
            listened: 0,
        });

        held.plays = held.plays.saturating_add(quarter.plays);
        held.listened = held.listened.saturating_add(quarter.listened);
    }
    days.into_values().collect()
}

struct Reading {
    id: i64,
    name: String,
    by: Option<String>,
    album: Option<i64>,
    has_portrait: bool,
    plays: i64,
    listened: i64,
}

fn listened<Id>(
    connection: &Connection,
    sql: &str,
    since: i64,
    most: i64,
    named: fn(u64) -> resonate_core::Result<Id>,
) -> Result<Vec<Listened<Id>>> {
    let mut statement = connection
        .prepare(sql)
        .map_err(|source| Error::store(StoreOp::Prepare, source))?;

    let held = statement
        .query_map(params![since, most], |row| {
            Ok(Reading {
                id: row.get(0)?,
                name: row.get(1)?,
                by: row.get(2)?,
                album: row.get(3)?,
                has_portrait: row.get(4)?,
                plays: row.get(5)?,
                listened: row.get(6)?,
            })
        })
        .and_then(|rows| rows.collect::<rusqlite::Result<Vec<_>>>())
        .map_err(|source| Error::store(StoreOp::Query, source))?;

    held.into_iter()
        .map(|read| {
            Ok(Listened {
                id: named(read.id as u64)?,
                name: read.name,
                by: read.by.filter(|name| !name.trim().is_empty()),
                album: read
                    .album
                    .map(|album| AlbumId::new(album as u64))
                    .transpose()?,
                has_portrait: read.has_portrait,
                plays: how_many(read.plays),
                listened: how_long(read.listened),
            })
        })
        .collect()
}

fn first_day(window: Window, counted: &[Counted], calendar: &Calendar) -> Option<i64> {
    match window.since() {
        Some(since) => Some(calendar.day_of(since)),
        None => counted.first().map(|heard| heard.period),
    }
}

fn filled(counted: &[Counted], from: Option<i64>, today: i64, calendar: &Calendar) -> Vec<Day> {
    let Some(from) = from else {
        return Vec::new();
    };
    let mut held = counted
        .iter()
        .filter(|heard| (from..=today).contains(&heard.period))
        .peekable();
    let mut days = Vec::new();

    for day in from..=today {
        let heard = held.next_if(|heard| heard.period == day);

        days.push(Day {
            at: calendar.midnight_of(day),
            plays: heard.map_or(0, |heard| how_many(heard.plays)),
            listened: heard.map_or(Duration::ZERO, |heard| how_long(heard.listened)),
        });
    }

    days
}

fn from_when(window: Window) -> i64 {
    window.since().map_or(SINCE_THE_BEGINNING, store::to_nanos)
}

fn how_many(counted: i64) -> u64 {
    u64::try_from(counted).unwrap_or_default()
}

fn how_long(nanos: i64) -> Duration {
    Duration::from_nanos(u64::try_from(nanos).unwrap_or_default())
}

#[cfg(test)]
mod tests {
    use resonate_core::{CivilDate, SampleFormat};

    use super::*;
    use crate::{Codec, Library};

    const A_MINUTE: Duration = Duration::from_secs(60);
    const TWO_DAYS: Duration = Duration::from_secs(2 * SECONDS_PER_DAY);
    const A_FORTNIGHT: Duration = Duration::from_secs(14 * SECONDS_PER_DAY);
    const LATE_IN_A_UTC_DAY: Duration = Duration::from_secs(23 * 60 * 60);
    const TWO_HOURS_EAST: i32 = 2 * 60 * 60;
    const LJUBLJANA: &str = "Europe/Ljubljana";
    const AN_HOUR: u64 = 60 * 60;
    const THE_FIRST_OF_JANUARY_2024: u64 = 19_723;

    fn counted_at(library: &Library, title: &str, listens: &[(Duration, Duration)]) {
        library
            .inner()
            .write(|transaction| {
                transaction
                    .execute(
                        "INSERT INTO roots (id, path) VALUES (1, '/music')
                         ON CONFLICT(id) DO NOTHING",
                        [],
                    )
                    .map_err(|source| Error::store(StoreOp::Insert, source))?;

                let track: i64 = transaction
                    .query_row(
                        "INSERT INTO tracks (root_id, path, title, sample_rate, channels,
                                             sample_format, codec, file_size, modified, added,
                                             seen, plays)
                         VALUES (1, ?1, ?2, 44100, 2, ?3, ?4, 0, 0, 0, 0, ?5)
                         RETURNING id",
                        params![
                            format!("/music/{title}.wav"),
                            title,
                            store::format_code(SampleFormat::S16),
                            store::codec_code(Codec::Pcm),
                            listens.len() as i64,
                        ],
                        |row| row.get(0),
                    )
                    .map_err(|source| Error::store(StoreOp::Insert, source))?;

                for (ago, heard) in listens {
                    transaction
                        .execute(
                            "INSERT INTO listens (track_id, at, heard) VALUES (?1, ?2, ?3)",
                            params![
                                track,
                                store::to_nanos(
                                    SystemTime::now().checked_sub(*ago).unwrap_or(UNIX_EPOCH)
                                ),
                                i64::try_from(heard.as_nanos()).unwrap_or(i64::MAX),
                            ],
                        )
                        .map_err(|source| Error::store(StoreOp::Insert, source))?;
                }

                Ok(())
            })
            .expect("the catalog takes a track and the listens counted against it");
    }

    #[test]
    fn a_window_reaches_back_as_far_as_it_is_named_for() {
        let now = SystemTime::now();

        for (window, ago) in [
            (Window::Week, A_WEEK),
            (Window::Month, A_MONTH),
            (Window::Year, A_YEAR),
        ] {
            let since = window.since().expect("a bounded window reaches back");
            let reached = now
                .duration_since(since)
                .expect("a bounded window begins before now");

            assert!(
                reached.abs_diff(ago) < A_MINUTE,
                "{} reached back {reached:?} rather than {ago:?}",
                window.name()
            );
        }

        assert_eq!(Window::Everything.since(), None);
    }

    #[test]
    fn what_was_heard_this_week_counts_only_this_week() {
        let library = Library::open_in_memory().expect("an in-memory catalog opens");

        counted_at(&library, "Lately", &[(TWO_DAYS, A_MINUTE)]);
        counted_at(&library, "Once", &[(A_FORTNIGHT, A_MINUTE)]);

        let week = library
            .statistics(Window::Week)
            .expect("the catalog answers for a week");

        assert_eq!(week.plays, 1);
        assert_eq!(week.tracks, 1);
        assert_eq!(week.listened, A_MINUTE);

        let everything = library
            .statistics(Window::Everything)
            .expect("the catalog answers for everything");

        assert_eq!(everything.plays, 2);
        assert_eq!(everything.tracks, 2);
        assert_eq!(everything.listened, A_MINUTE * 2);
    }

    #[test]
    fn time_spent_passing_through_tracks_is_listening_time_and_no_play() {
        let library = Library::open_in_memory().expect("an in-memory catalog opens");

        counted_at(&library, "Lantern", &[(Duration::ZERO, A_MINUTE)]);
        library
            .passed(Duration::from_secs(40))
            .expect("the catalog keeps a passing listen");
        library
            .passed(Duration::from_secs(20))
            .expect("the catalog keeps a passing listen");

        let week = library
            .statistics(Window::Week)
            .expect("the catalog answers for a week");

        assert_eq!(week.plays, 1, "a passing listen was counted as a play");
        assert_eq!(week.listened, A_MINUTE * 2);

        let today = library
            .listening_by_day(Window::Week)
            .expect("the catalog answers for a week")
            .last()
            .copied()
            .expect("the chart draws today");

        assert_eq!(today.plays, 1);
        assert_eq!(today.listened, A_MINUTE * 2);

        let most = library
            .most_listened(Window::Week, 10)
            .expect("the catalog answers for a week");

        assert_eq!(most.tracks.len(), 1);
        assert_eq!(most.tracks[0].listened, A_MINUTE);
    }

    #[test]
    fn the_days_a_chart_draws_have_no_gaps_in_them() {
        let library = Library::open_in_memory().expect("an in-memory catalog opens");

        counted_at(
            &library,
            "Lantern",
            &[(Duration::ZERO, A_MINUTE), (TWO_DAYS, A_MINUTE)],
        );

        let drawn = listening_by_day_in(
            library.inner(),
            Window::Week,
            &Calendar::utc(),
            SystemTime::now(),
        )
        .expect("the catalog answers for a week");

        assert_eq!(drawn.len(), 8, "a week is the day it began and seven since");
        assert!(
            drawn.windows(2).all(|pair| {
                pair[1]
                    .at
                    .duration_since(pair[0].at)
                    .is_ok_and(|apart| apart == Duration::from_secs(SECONDS_PER_DAY))
            }),
            "the days a chart draws are not one day apart"
        );
        assert_eq!(
            drawn.iter().map(|day| day.plays).sum::<u64>(),
            2,
            "the plays the chart draws are not the plays that were counted"
        );
        assert_eq!(
            drawn.last().map(|day| day.plays),
            Some(1),
            "today holds the play counted today"
        );
    }

    #[test]
    fn a_listen_late_in_a_utc_day_is_counted_on_the_day_the_listener_was_living() {
        let library = Library::open_in_memory().expect("an in-memory catalog opens");
        let now = SystemTime::now();
        let today_began_in_utc = UNIX_EPOCH
            + Duration::from_secs(
                now.duration_since(UNIX_EPOCH)
                    .expect("the clock reads after the epoch")
                    .as_secs()
                    / SECONDS_PER_DAY
                    * SECONDS_PER_DAY,
            );

        let late_yesterday = now
            .duration_since(
                today_began_in_utc - Duration::from_secs(SECONDS_PER_DAY) + LATE_IN_A_UTC_DAY,
            )
            .expect("late yesterday was before now");

        counted_at(&library, "Late", &[(late_yesterday, A_MINUTE)]);

        let east = Calendar::fixed(TWO_HOURS_EAST).expect("a fixed offset is a zone");
        let drawn_east = listening_by_day_in(library.inner(), Window::Week, &east, now)
            .expect("the catalog answers for a week");
        let drawn_in_utc =
            listening_by_day_in(library.inner(), Window::Week, &Calendar::utc(), now)
                .expect("the catalog answers for a week");

        let played_on = |drawn: &[Day], calendar: &Calendar| {
            drawn
                .iter()
                .find(|day| day.plays > 0)
                .map(|day| calendar.day_of(day.at))
        };
        let yesterday_in_utc = Calendar::utc().day_of(now) - 1;

        assert_eq!(
            played_on(&drawn_in_utc, &Calendar::utc()),
            Some(yesterday_in_utc)
        );
        assert_eq!(played_on(&drawn_east, &east), Some(yesterday_in_utc + 1));
        assert!(
            drawn_east
                .iter()
                .all(|day| east.midnight_of(east.day_of(day.at)) == day.at),
            "a day drawn east of Greenwich does not begin at its own midnight"
        );
    }

    #[test]
    fn a_winter_first_of_the_month_is_drawn_on_its_own_date_in_a_zone_keeping_summer_time() {
        let library = Library::open_in_memory().expect("an in-memory catalog opens");
        let now = SystemTime::now();
        let ljubljana = Calendar::named(LJUBLJANA).expect("the zone database names Ljubljana");
        let new_years_midnight =
            UNIX_EPOCH + Duration::from_secs(THE_FIRST_OF_JANUARY_2024 * SECONDS_PER_DAY - AN_HOUR);
        let half_past_midnight = new_years_midnight + Duration::from_secs(AN_HOUR / 2);

        counted_at(
            &library,
            "New Year",
            &[(
                now.duration_since(half_past_midnight)
                    .expect("the new year began before now"),
                A_MINUTE,
            )],
        );

        let drawn = listening_by_day_in(library.inner(), Window::Everything, &ljubljana, now)
            .expect("the catalog answers for every day");
        let played = drawn
            .iter()
            .find(|day| day.plays > 0)
            .expect("the new year's listen is drawn");

        assert_eq!(played.at, new_years_midnight);
        assert_eq!(
            ljubljana.date_at(played.at),
            CivilDate {
                year: 2024,
                month: 1,
                day: 1
            }
        );
    }

    #[test]
    fn a_ranked_row_says_who_made_it_and_what_pictures_it() {
        let library = Library::open_in_memory().expect("an in-memory catalog opens");

        counted_at(&library, "Lantern", &[(Duration::ZERO, A_MINUTE)]);
        library
            .inner()
            .write(|transaction| {
                for statement in [
                    "INSERT INTO artists (id, name, key) VALUES (7, 'The Orbiters', 'the orbiters')",
                    "INSERT INTO albums (id, title, artist_id) VALUES (9, 'Orbits', 7)",
                    "UPDATE tracks SET artist = 'The Orbiters', artist_id = 7, album_id = 9",
                ] {
                    transaction
                        .execute(statement, [])
                        .map_err(|source| Error::store(StoreOp::Insert, source))?;
                }

                Ok(())
            })
            .expect("the catalog takes an artist and an album");

        let most = library
            .most_listened(Window::Everything, 5)
            .expect("the catalog answers for everything");
        let album = AlbumId::new(9).expect("an album's id");

        assert_eq!(most.tracks[0].by.as_deref(), Some("The Orbiters"));
        assert_eq!(most.tracks[0].album, Some(album));
        assert_eq!(most.albums[0].by.as_deref(), Some("The Orbiters"));
        assert_eq!(most.albums[0].album, Some(album));
        assert_eq!(most.artists[0].by, None);
        assert!(!most.artists[0].has_portrait);
    }

    #[test]
    fn the_days_and_the_habits_read_together_are_the_ones_read_apart() {
        let library = Library::open_in_memory().expect("an in-memory catalog opens");

        counted_at(&library, "Lately", &[(TWO_DAYS, A_MINUTE)]);
        counted_at(&library, "Once", &[(A_FORTNIGHT, A_MINUTE * 3)]);

        let (calendar, now) = (Calendar::utc(), SystemTime::now());

        for window in [Window::Week, Window::Everything] {
            let (days, habits) = days_and_habits_in(library.inner(), window, &calendar, now)
                .expect("the catalog answers both at once");

            assert_eq!(
                days,
                listening_by_day_in(library.inner(), window, &calendar, now)
                    .expect("the catalog answers for the days")
            );
            assert_eq!(
                habits,
                habits_in(library.inner(), window, &calendar)
                    .expect("the catalog answers for the habits")
            );
        }
    }

    #[test]
    fn habits_keep_to_the_window_and_fold_each_listen_into_its_hour_and_weekday() {
        let library = Library::open_in_memory().expect("an in-memory catalog opens");

        counted_at(&library, "Lately", &[(TWO_DAYS, A_MINUTE)]);
        counted_at(&library, "Once", &[(A_FORTNIGHT, A_MINUTE * 3)]);

        let lately = SystemTime::now()
            .checked_sub(TWO_DAYS)
            .expect("two days ago is a time");
        let hour = Calendar::utc().minute_of_the_day(lately) as usize / 60;

        let week = habits_in(library.inner(), Window::Week, &Calendar::utc())
            .expect("the catalog answers for a week");
        let everything = habits_in(library.inner(), Window::Everything, &Calendar::utc())
            .expect("the catalog answers for everything");

        assert_eq!(week.rhythm.days_heard, 1);
        assert_eq!(week.rhythm.hours[hour], A_MINUTE);
        assert_eq!(
            week.rhythm.weekdays.iter().sum::<Duration>(),
            A_MINUTE,
            "a listen older than the window was folded in"
        );
        assert_eq!(everything.rhythm.days_heard, 2);
        assert_eq!(
            everything.rhythm.weekdays.iter().sum::<Duration>(),
            A_MINUTE * 4
        );
        assert_eq!(
            everything.formats.map(|shares| shares.lossless_permille),
            Some(1_000),
            "a PCM file heard is not lossless"
        );
    }

    #[test]
    fn habits_of_a_window_with_nothing_in_it_say_nothing() {
        let library = Library::open_in_memory().expect("an in-memory catalog opens");

        assert_eq!(
            habits_in(library.inner(), Window::Everything, &Calendar::utc())
                .expect("the catalog answers for everything"),
            Habits::default()
        );
    }

    #[test]
    fn a_chart_of_nothing_at_all_draws_nothing() {
        let calendar = Calendar::utc();

        assert!(filled(&[], None, 10, &calendar).is_empty());
        assert!(filled(&[], Some(11), 10, &calendar).is_empty());
    }
}
