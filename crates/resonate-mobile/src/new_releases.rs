use std::{
    sync::Arc,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use resonate_core::{CivilDate, Mbid};
use resonate_library::{
    ArtistRelease, COVERS_ASKED_AGAIN_AFTER, CoverArt, Discography, LookupOp,
    NEW_RELEASES_ASKED_AGAIN_AFTER, NEW_RELEASES_LISTED_AT_MOST, Reference, Refusing, Release,
    Reply, VARIOUS_ARTISTS, is_new, new_since, released_on,
};
use resonate_online::Online;
use rusqlite::{OptionalExtension, params};

use crate::{
    Error, MobilePlayer, Result, StoreOp, artist_discography::learned_group, catalog::Catalog,
    enrichment::EnrichmentStop,
};

const ARTISTS_ASKED_AT_ONCE: usize = 8;
const COVERS_ASKED_AT_ONCE: u32 = 8;
const LISTED_WHOLE: i64 = -1;

const ARTISTS_DUE: &str = "SELECT d.artist_mbid, n.asked
    FROM documents d
    LEFT JOIN new_releases_asked n ON n.artist = d.artist_mbid
    WHERE d.missing = 0 AND d.artist_mbid IS NOT NULL AND d.artist_mbid <> ?1
        AND (n.asked IS NULL OR n.asked <= ?2)
    GROUP BY d.artist_mbid
    ORDER BY n.asked IS NOT NULL, n.asked, d.artist_mbid";

const ARTIST_NAMED: &str = "SELECT coalesce(
        (SELECT name FROM artists WHERE mbid = ?1 AND name <> ''),
        (SELECT artist FROM documents WHERE missing = 0 AND artist_mbid = ?1
            GROUP BY artist ORDER BY count(*) DESC, artist LIMIT 1),
        '')";

const NEW_RELEASE_FOUND: &str = "INSERT INTO new_releases
        (release_group, artist, artist_name, title, kind, first_released, found)
    SELECT ?1, ?2, ?3, ?4, ?5, ?6, ?7
    WHERE NOT EXISTS (SELECT 1 FROM documents WHERE missing = 0 AND release_group = ?1)
        AND NOT EXISTS (SELECT 1 FROM album_art a JOIN documents d ON d.album_key = a.album_key
            WHERE a.release_group = ?1 AND d.missing = 0)
    ON CONFLICT (release_group) DO NOTHING";

const NEW_RELEASES_ASKED: &str = "INSERT INTO new_releases_asked (artist, asked) VALUES (?1, ?2)
    ON CONFLICT (artist) DO UPDATE SET asked = excluded.asked";

const NEW_RELEASES_STANDING: &str = "SELECT n.release_group, n.artist_name, n.title, n.kind,
        n.first_released,
        EXISTS (SELECT 1 FROM unheld_covers c
            WHERE c.release_group = n.release_group AND c.cover IS NOT NULL)
    FROM new_releases n
    WHERE n.dismissed IS NULL AND n.offered IS NULL
        AND (?2 = 0 OR n.told IS NULL)
        AND n.release_group NOT IN (SELECT release_group FROM documents
            WHERE missing = 0 AND release_group IS NOT NULL)
        AND n.release_group NOT IN (SELECT a.release_group FROM album_art a
            JOIN documents d ON d.album_key = a.album_key
            WHERE d.missing = 0 AND a.release_group IS NOT NULL)
    ORDER BY n.first_released DESC, n.found DESC, n.release_group
    LIMIT ?1";

const COVERS_DUE: &str = "SELECT n.release_group FROM new_releases n
    WHERE n.dismissed IS NULL AND n.offered IS NULL
        AND NOT EXISTS (SELECT 1 FROM unheld_covers c WHERE c.release_group = n.release_group
            AND (c.cover IS NOT NULL OR c.asked > unixepoch() - ?1))
    ORDER BY n.first_released DESC, n.found DESC, n.release_group
    LIMIT ?2";

const ARTIST_OF_THE_RELEASE: &str = "SELECT artist_name FROM new_releases
    WHERE release_group = ?1 AND dismissed IS NULL AND offered IS NULL";

#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct NewReleaseFound {
    pub group: String,
    pub artist: String,
    pub title: String,
    pub kind: String,
    pub released: String,
    pub covered: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, uniffi::Record)]
pub struct NewReleasesLooked {
    pub asked: u32,
    pub found: u32,
    pub stopped: Option<EnrichmentStop>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Standing {
    Shelved,
    Untold,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Mark {
    Told,
    Dismissed,
    Offered,
}

impl Mark {
    const fn column(self) -> &'static str {
        match self {
            Self::Told => "told",
            Self::Dismissed => "dismissed",
            Self::Offered => "offered",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct DueArtist {
    mbid: Mbid,
    asked: Option<SystemTime>,
}

#[uniffi::export]
impl MobilePlayer {
    pub fn look_for_new_releases(&self) -> Result<NewReleasesLooked> {
        if self.require_online().is_err() {
            return Ok(NewReleasesLooked {
                stopped: Some(EnrichmentStop::Offline),
                ..NewReleasesLooked::default()
            });
        }

        let musicbrainz = Online::with_client(Arc::new(self.services.online.client().yielding()));

        looked(
            &self.catalog,
            SystemTime::now(),
            |artist| musicbrainz.release_groups_of(artist, 0),
            |group| musicbrainz.group_cover(group),
        )
    }

    pub fn new_releases(&self) -> Result<Vec<NewReleaseFound>> {
        self.catalog
            .new_releases_standing(Standing::Shelved, NEW_RELEASES_LISTED_AT_MOST as i64)
    }

    pub fn new_releases_untold(&self) -> Result<Vec<NewReleaseFound>> {
        self.catalog
            .new_releases_standing(Standing::Untold, LISTED_WHOLE)
    }

    pub fn tell_of_new_releases(&self, groups: Vec<String>) -> Result<u32> {
        self.catalog.mark_new_releases(Mark::Told, &groups)
    }

    pub fn dismiss_new_release(&self, group: String) -> Result<bool> {
        Ok(self.catalog.mark_new_releases(Mark::Dismissed, &[group])? > 0)
    }

    pub fn want_new_release(&self, group: String) -> Result<u64> {
        wanted(
            &self.catalog,
            &group,
            || self.require_online(),
            |id| self.services.online.releases_of_group(id),
        )
    }
}

fn wanted(
    catalog: &Catalog,
    group: &str,
    reaching: impl FnOnce() -> Result<()>,
    read: impl FnMut(&Mbid) -> resonate_library::Result<Vec<Release>>,
) -> Result<u64> {
    let Some(artist) = catalog.artist_of_the_release(group)? else {
        return Ok(0);
    };

    if !Catalog::group_is_read(&catalog.0.lock(), group)? {
        reaching()?;
        learned_group(catalog, group, read)?;
    }

    let songs = catalog.release_songs_not_held(&artist, group)?;
    let saved = catalog.save_wanted(&songs)?;

    catalog.mark_new_releases(Mark::Offered, &[group.to_owned()])?;
    Ok(saved)
}

fn looked(
    catalog: &Catalog,
    now: SystemTime,
    mut asked: impl FnMut(&Mbid) -> resonate_library::Result<Discography>,
    covered: impl FnMut(&Mbid) -> resonate_library::Result<Option<CoverArt>>,
) -> Result<NewReleasesLooked> {
    let due = catalog.artists_due_for_new_releases(now)?;
    let refusing = Refusing::default();
    let mut looked = NewReleasesLooked::default();
    let mut refused = 0;

    for artist in due.iter().take(ARTISTS_ASKED_AT_ONCE) {
        let released = match refusing.heard(asked(&artist.mbid), || {}) {
            Ok(Reply::Answered(discography)) => discography.releases,

            Ok(Reply::Refused) => {
                refused += 1;
                Vec::new()
            }

            Err(source) => {
                return Ok(NewReleasesLooked {
                    stopped: Some(ended_by(source)?),
                    ..looked
                });
            }
        };

        looked.found += catalog.land_new_releases(artist, &released, now)?;
        looked.asked += 1;
    }

    looked.stopped = if looked.asked > 0 && refused == looked.asked {
        tracing::warn!(
            refused,
            "MusicBrainz refused every artist asked, and the look for new releases ends here"
        );
        Some(EnrichmentStop::Refused)
    } else if due.len() > ARTISTS_ASKED_AT_ONCE {
        None
    } else {
        Some(EnrichmentStop::Finished)
    };

    ask_for_covers(catalog, covered)?;
    Ok(looked)
}

fn ended_by(source: resonate_library::Error) -> Result<EnrichmentStop> {
    match source {
        resonate_library::Error::Offline { .. } => Ok(EnrichmentStop::Offline),

        resonate_library::Error::Metered { .. } => {
            tracing::info!("the connection is metered, and the look for new releases ends here");
            Ok(EnrichmentStop::Metered)
        }

        resonate_library::Error::Unreachable { op, source } => {
            tracing::warn!(
                error = %source,
                ?op,
                "MusicBrainz could not be reached, and the look for new releases ends here"
            );
            Ok(EnrichmentStop::Unreachable)
        }

        resonate_library::Error::RefusedInARow { op, refusals } => {
            tracing::warn!(
                ?op,
                refusals,
                "MusicBrainz refused every ask for a while, and the look for new releases ends here"
            );
            Ok(EnrichmentStop::Refused)
        }

        other => Err(Error::reference(LookupOp::ReleaseGroupsOfArtist, other)),
    }
}

fn ask_for_covers(
    catalog: &Catalog,
    mut covered: impl FnMut(&Mbid) -> resonate_library::Result<Option<CoverArt>>,
) -> Result<()> {
    for group in catalog.covers_due_for_new_releases()? {
        match covered(&group) {
            Ok(art) => catalog.keep_unheld_cover(&group, art.as_ref())?,

            Err(error) => {
                tracing::debug!(%error, "the cover of a new release was not asked");
                break;
            }
        }
    }
    Ok(())
}

fn seconds(at: SystemTime) -> i64 {
    at.duration_since(UNIX_EPOCH).map_or(0, |since| {
        i64::try_from(since.as_secs()).unwrap_or(i64::MAX)
    })
}

fn at_seconds(seconds: i64) -> SystemTime {
    UNIX_EPOCH + Duration::from_secs(u64::try_from(seconds).unwrap_or_default())
}

fn worded_day(first_released: &str) -> String {
    released_on(first_released).map_or_else(
        || first_released.get(..4).unwrap_or_default().to_owned(),
        CivilDate::day_month_and_year,
    )
}

impl Catalog {
    fn artists_due_for_new_releases(&self, now: SystemTime) -> Result<Vec<DueArtist>> {
        let asked_before = now
            .checked_sub(NEW_RELEASES_ASKED_AGAIN_AFTER)
            .unwrap_or(UNIX_EPOCH);
        let connection = self.0.lock();

        let mut due = connection.prepare_cached(ARTISTS_DUE).map_err(read_error)?;

        let rows = due
            .query_map(params![VARIOUS_ARTISTS, seconds(asked_before)], |row| {
                Ok((row.get::<_, String>(0)?, row.get::<_, Option<i64>>(1)?))
            })
            .map_err(read_error)?;

        let mut artists = Vec::new();

        for row in rows {
            let (mbid, asked) = row.map_err(read_error)?;

            if let Ok(mbid) = Mbid::new(&mbid) {
                artists.push(DueArtist {
                    mbid,
                    asked: asked.map(at_seconds),
                });
            }
        }

        Ok(artists)
    }

    fn land_new_releases(
        &self,
        artist: &DueArtist,
        released: &[ArtistRelease],
        now: SystemTime,
    ) -> Result<u32> {
        let since = new_since(artist.asked, now);
        let found = seconds(now);
        let id = artist.mbid.as_str();
        let mut connection = self.0.lock();

        let transaction = connection.transaction().map_err(write_error)?;
        let name: String = transaction
            .query_row(ARTIST_NAMED, [id], |row| row.get(0))
            .map_err(read_error)?;
        let mut landed = 0;

        for release in released.iter().filter(|release| is_new(release, since)) {
            landed += transaction
                .execute(
                    NEW_RELEASE_FOUND,
                    params![
                        release.mbid.as_str(),
                        id,
                        name,
                        release.title,
                        release.kind.as_deref().unwrap_or_default(),
                        release.first_released.as_deref().unwrap_or_default(),
                        found,
                    ],
                )
                .map_err(write_error)?;
        }

        transaction
            .execute(NEW_RELEASES_ASKED, params![id, found])
            .map_err(write_error)?;
        transaction.commit().map_err(write_error)?;

        Ok(u32::try_from(landed).unwrap_or(u32::MAX))
    }

    fn new_releases_standing(
        &self,
        standing: Standing,
        at_most: i64,
    ) -> Result<Vec<NewReleaseFound>> {
        let connection = self.0.lock();

        let mut read = connection
            .prepare_cached(NEW_RELEASES_STANDING)
            .map_err(read_error)?;

        read.query_map(params![at_most, standing == Standing::Untold], |row| {
            let first_released: String = row.get(4)?;
            Ok(NewReleaseFound {
                group: row.get(0)?,
                artist: row.get(1)?,
                title: row.get(2)?,
                kind: row.get(3)?,
                released: worded_day(&first_released),
                covered: row.get(5)?,
            })
        })
        .map_err(read_error)?
        .collect::<rusqlite::Result<Vec<_>>>()
        .map_err(read_error)
    }

    fn mark_new_releases(&self, mark: Mark, groups: &[String]) -> Result<u32> {
        let mark = mark.column();
        let sql = format!(
            "UPDATE new_releases SET {mark} = unixepoch() WHERE release_group = ?1 AND {mark} IS NULL"
        );
        let mut connection = self.0.lock();

        let transaction = connection.transaction().map_err(write_error)?;
        let mut marked = 0;

        for group in groups {
            marked += transaction.execute(&sql, [group]).map_err(write_error)?;
        }

        transaction.commit().map_err(write_error)?;

        Ok(u32::try_from(marked).unwrap_or(u32::MAX))
    }

    fn artist_of_the_release(&self, group: &str) -> Result<Option<String>> {
        self.0
            .lock()
            .query_row(ARTIST_OF_THE_RELEASE, [group], |row| row.get(0))
            .optional()
            .map_err(read_error)
    }

    fn covers_due_for_new_releases(&self) -> Result<Vec<Mbid>> {
        let connection = self.0.lock();

        let mut due = connection.prepare_cached(COVERS_DUE).map_err(read_error)?;

        let groups = due
            .query_map(
                params![
                    i64::try_from(COVERS_ASKED_AGAIN_AFTER.as_secs()).unwrap_or(i64::MAX),
                    COVERS_ASKED_AT_ONCE
                ],
                |row| row.get::<_, String>(0),
            )
            .map_err(read_error)?
            .collect::<rusqlite::Result<Vec<_>>>()
            .map_err(read_error)?;

        Ok(groups
            .iter()
            .filter_map(|group| Mbid::new(group).ok())
            .collect())
    }
}

fn read_error(source: rusqlite::Error) -> Error {
    Error::store(StoreOp::Read, source)
}

fn write_error(source: rusqlite::Error) -> Error {
    Error::store(StoreOp::Write, source)
}

#[cfg(test)]
mod tests {
    use std::{cell::Cell, env, fs, path::Path, process};

    use resonate_library::{Credit, ImageFormat, Medium, ReleaseTrack};
    use rusqlite::{Connection, functions::FunctionFlags};

    use super::*;
    use crate::{
        Track,
        catalog::{HELD_ARTISTS_ARE_ASKED_WHAT_THEY_RELEASED, MIGRATIONS, refolding_on},
    };

    const ARTIST: &str = "44444444-4444-4444-8444-444444444444";
    const OTHER_ARTIST: &str = "45444444-4444-4444-8444-444444444444";
    const NEW_GROUP: &str = "55555555-5555-4555-8555-555555555555";
    const NEWER_GROUP: &str = "56555555-5555-4555-8555-555555555555";
    const OLD_GROUP: &str = "66666666-6666-4666-8666-666666666666";
    const LIVE_GROUP: &str = "77777777-7777-4777-8777-777777777777";
    const HELD_GROUP: &str = "78777777-7777-4777-8777-777777777777";
    const PRESSING: &str = "88888888-8888-4888-8888-888888888888";
    const NAME: &str = "The band";
    const DECEMBER_THE_FOURTH: u64 = 1_796_342_400;
    const AN_HOUR: Duration = Duration::from_secs(60 * 60);
    const A_DAY: Duration = Duration::from_secs(24 * 60 * 60);
    const PNG_SIGNATURE: &[u8] = &[0x89, b'P', b'N', b'G', b'\r', b'\n', 0x1a, b'\n', 0, 0];

    fn opened() -> Catalog {
        Catalog::open(Path::new(":memory:")).expect("a catalog")
    }

    fn now() -> SystemTime {
        UNIX_EPOCH + Duration::from_secs(DECEMBER_THE_FOURTH)
    }

    fn held_by(catalog: &Catalog, artist: &str, title: &str, group: Option<&str>) -> Track {
        let song = catalog
            .upsert(Track {
                uri: format!("content://test/{artist}/{title}.flac"),
                name: format!("{title}.flac"),
                title: title.into(),
                artist: NAME.into(),
                album: "Held album".into(),
                duration_ms: 90_000,
                ..Track::default()
            })
            .expect("a song");

        catalog
            .0
            .lock()
            .execute(
                "UPDATE documents SET artist_mbid = ?1, release_group = ?2 WHERE id = ?3",
                params![artist, group, song.id as i64],
            )
            .expect("an artist id");

        song
    }

    fn released(group: &str, title: &str, kind: &str, date: &str) -> ArtistRelease {
        ArtistRelease {
            mbid: Mbid::new(group).expect("an mbid"),
            title: title.into(),
            kind: Some(kind.into()),
            secondary: Vec::new(),
            first_released: Some(date.into()),
        }
    }

    fn discography(releases: Vec<ArtistRelease>) -> Discography {
        Discography {
            releases,
            unread: 0,
            read_to: 0,
        }
    }

    fn the_discography() -> Vec<ArtistRelease> {
        let mut live = released(LIVE_GROUP, "Live at home", "Album", "2026-11-28");

        live.secondary = vec!["Live".into()];

        vec![
            released(NEW_GROUP, "Tidal", "Album", "2026-11-20"),
            released(NEWER_GROUP, "Undertow", "EP", "2026-12"),
            released(OLD_GROUP, "Shore", "Album", "2020-01-01"),
            live,
        ]
    }

    fn no_cover(_: &Mbid) -> resonate_library::Result<Option<CoverArt>> {
        Ok(None)
    }

    fn looked_with(
        catalog: &Catalog,
        at: SystemTime,
        releases: Vec<ArtistRelease>,
    ) -> NewReleasesLooked {
        looked(catalog, at, |_| Ok(discography(releases.clone())), no_cover).expect("a look")
    }

    fn groups(found: &[NewReleaseFound]) -> Vec<&str> {
        found.iter().map(|release| release.group.as_str()).collect()
    }

    fn pressing(titles: &[&str]) -> Release {
        Release {
            id: Mbid::new(PRESSING).expect("an mbid"),
            group: None,
            title: "Tidal".into(),
            credit: vec![Credit {
                name: NAME.into(),
                joined_by: String::new(),
                mbid: None,
            }],
            date: None,
            country: None,
            label: None,
            catalog_number: None,
            barcode: None,
            kind: None,
            disambiguation: None,
            has_front_cover: false,
            links: Vec::new(),
            media: vec![Medium {
                position: 1,
                format: None,
                title: None,
                tracks: titles
                    .iter()
                    .enumerate()
                    .map(|(at, title)| ReleaseTrack {
                        position: at as u32 + 1,
                        number: (at + 1).to_string(),
                        title: (*title).into(),
                        artist: None,
                        recording: None,
                        track: None,
                        length: Some(Duration::from_secs(100)),
                        isrcs: Vec::new(),
                        links: Vec::new(),
                    })
                    .collect(),
            }],
        }
    }

    fn wanted_titles(catalog: &Catalog) -> Vec<String> {
        catalog
            .0
            .lock()
            .prepare("SELECT title FROM wanted ORDER BY id")
            .expect("a query")
            .query_map([], |row| row.get(0))
            .expect("the rows")
            .collect::<rusqlite::Result<_>>()
            .expect("the titles")
    }

    #[test]
    fn a_held_artists_new_release_is_found_listed_newest_first_and_told_once() {
        let catalog = opened();

        held_by(&catalog, ARTIST, "One", Some(HELD_GROUP));

        let mut discography = the_discography();

        discography.push(released(HELD_GROUP, "Held", "Album", "2026-11-25"));

        let looked = looked_with(&catalog, now(), discography);
        let found = catalog
            .new_releases_standing(Standing::Shelved, LISTED_WHOLE)
            .expect("the shelf");
        let untold = catalog
            .new_releases_standing(Standing::Untold, LISTED_WHOLE)
            .expect("the untold");

        assert_eq!(looked.asked, 1);
        assert_eq!(looked.found, 2);
        assert_eq!(looked.stopped, Some(EnrichmentStop::Finished));
        assert_eq!(groups(&found), vec![NEWER_GROUP, NEW_GROUP]);
        assert_eq!(found[0].artist, NAME);
        assert_eq!(found[0].kind, "EP");
        assert_eq!(found[0].released, "2026");
        assert!(found[1].released.contains("2026"));
        assert_ne!(found[1].released, "2026-11-20");
        assert!(!found[1].covered);
        assert_eq!(groups(&untold), groups(&found));

        let told = catalog
            .mark_new_releases(Mark::Told, &[NEW_GROUP.into(), NEWER_GROUP.into()])
            .expect("told");
        let told_again = catalog
            .mark_new_releases(Mark::Told, &[NEW_GROUP.into()])
            .expect("told again");
        let untold = catalog
            .new_releases_standing(Standing::Untold, LISTED_WHOLE)
            .expect("the untold");
        let still_shelved = catalog
            .new_releases_standing(Standing::Shelved, LISTED_WHOLE)
            .expect("the shelf");

        assert_eq!(told, 2);
        assert_eq!(told_again, 0);
        assert!(untold.is_empty());
        assert_eq!(groups(&still_shelved), vec![NEWER_GROUP, NEW_GROUP]);
    }

    #[test]
    fn an_artist_is_asked_again_only_a_day_later_and_then_from_a_month_before_it_was_last_asked() {
        let catalog = opened();

        held_by(&catalog, ARTIST, "One", None);
        looked_with(&catalog, now(), Vec::new());

        let an_hour_on = looked_with(&catalog, now() + AN_HOUR, the_discography());
        let a_day_on = looked_with(
            &catalog,
            now() + A_DAY,
            vec![
                released(NEW_GROUP, "Late entry", "Album", "2026-11-05"),
                released(OLD_GROUP, "Too late", "Album", "2026-11-03"),
            ],
        );
        let found = catalog
            .new_releases_standing(Standing::Shelved, LISTED_WHOLE)
            .expect("the shelf");

        assert_eq!(an_hour_on.asked, 0);
        assert_eq!(an_hour_on.stopped, Some(EnrichmentStop::Finished));
        assert_eq!(a_day_on.asked, 1);
        assert_eq!(groups(&found), vec![NEW_GROUP]);
    }

    #[test]
    fn an_artist_of_no_song_held_or_various_artists_is_never_asked() {
        let catalog = opened();

        let gone = held_by(&catalog, ARTIST, "Gone", None);

        held_by(&catalog, VARIOUS_ARTISTS, "Compiled", None);
        catalog
            .0
            .lock()
            .execute(
                "UPDATE documents SET missing = 1 WHERE id = ?1",
                [gone.id as i64],
            )
            .expect("a song gone");

        let asked = Cell::new(0);
        let looked = looked(
            &catalog,
            now(),
            |_| {
                asked.set(asked.get() + 1);
                Ok(discography(the_discography()))
            },
            no_cover,
        )
        .expect("a look");

        assert_eq!(asked.get(), 0);
        assert_eq!(looked.asked, 0);
        assert_eq!(looked.stopped, Some(EnrichmentStop::Finished));
    }

    #[test]
    fn a_look_offline_or_metered_ends_at_once_and_leaves_the_artist_due() {
        let catalog = opened();

        held_by(&catalog, ARTIST, "One", None);

        let offline = looked(
            &catalog,
            now(),
            |_| {
                Err(resonate_library::Error::Offline {
                    op: LookupOp::ReleaseGroupsOfArtist,
                })
            },
            no_cover,
        )
        .expect("a look");
        let metered = looked(
            &catalog,
            now(),
            |_| {
                Err(resonate_library::Error::Metered {
                    op: LookupOp::ReleaseGroupsOfArtist,
                })
            },
            no_cover,
        )
        .expect("a look");
        let reached = looked_with(&catalog, now(), the_discography());

        assert_eq!(offline.stopped, Some(EnrichmentStop::Offline));
        assert_eq!(offline.asked, 0);
        assert_eq!(metered.stopped, Some(EnrichmentStop::Metered));
        assert_eq!(metered.asked, 0);
        assert_eq!(reached.asked, 1);
        assert_eq!(reached.found, 2);
    }

    #[test]
    fn a_refusal_counts_the_artist_as_asked_and_a_look_refused_whole_ends() {
        let catalog = opened();

        held_by(&catalog, ARTIST, "One", None);
        held_by(&catalog, OTHER_ARTIST, "Two", None);

        let refused = looked(
            &catalog,
            now(),
            |_| {
                Err(resonate_library::Error::Refused {
                    op: LookupOp::ReleaseGroupsOfArtist,
                    status: 503,
                })
            },
            no_cover,
        )
        .expect("a look");
        let again = looked_with(&catalog, now() + AN_HOUR, the_discography());

        assert_eq!(refused.asked, 2);
        assert_eq!(refused.found, 0);
        assert_eq!(refused.stopped, Some(EnrichmentStop::Refused));
        assert_eq!(again.asked, 0);
    }

    #[test]
    fn more_artists_than_one_look_asks_leave_the_look_to_go_on() {
        let catalog = opened();

        for index in 0..=ARTISTS_ASKED_AT_ONCE {
            held_by(
                &catalog,
                &format!("44444444-4444-4444-8444-4444444444{index:02}"),
                "One",
                None,
            );
        }

        let first = looked_with(&catalog, now(), Vec::new());
        let second = looked_with(&catalog, now(), Vec::new());

        assert_eq!(first.asked as usize, ARTISTS_ASKED_AT_ONCE);
        assert_eq!(first.stopped, None);
        assert_eq!(second.asked, 1);
        assert_eq!(second.stopped, Some(EnrichmentStop::Finished));
    }

    #[test]
    fn a_new_release_is_asked_for_its_sleeve_once() {
        let catalog = opened();

        held_by(&catalog, ARTIST, "One", None);

        let asked = Cell::new(0);
        let sleeve = |_: &Mbid| {
            asked.set(asked.get() + 1);
            Ok(Some(CoverArt {
                format: ImageFormat::Png,
                bytes: PNG_SIGNATURE.to_vec(),
            }))
        };

        looked(
            &catalog,
            now(),
            |_| Ok(discography(the_discography())),
            sleeve,
        )
        .expect("a look");
        looked(
            &catalog,
            now() + A_DAY,
            |_| Ok(discography(the_discography())),
            sleeve,
        )
        .expect("a second look");

        let found = catalog
            .new_releases_standing(Standing::Shelved, LISTED_WHOLE)
            .expect("the shelf");

        assert_eq!(asked.get(), 2);
        assert!(found.iter().all(|release| release.covered));
        assert!(
            catalog
                .unheld_release_cover(NEW_GROUP)
                .expect("the sleeve")
                .is_some()
        );
    }

    #[test]
    fn wanting_a_new_release_wants_the_songs_not_held_and_dismissing_one_takes_it_off_for_good() {
        let catalog = opened();

        held_by(&catalog, ARTIST, "Held song", None);
        looked_with(&catalog, now(), the_discography());

        let read = Cell::new(0);
        let saved = wanted(
            &catalog,
            NEW_GROUP,
            || Ok(()),
            |_| {
                read.set(read.get() + 1);
                Ok(vec![pressing(&["Held song", "First wave", "Second wave"])])
            },
        )
        .expect("wanted");
        let dismissed = catalog
            .mark_new_releases(Mark::Dismissed, &[NEWER_GROUP.into()])
            .expect("dismissed");

        looked_with(&catalog, now() + A_DAY + A_DAY, the_discography());

        let shelf = catalog
            .new_releases_standing(Standing::Shelved, LISTED_WHOLE)
            .expect("the shelf");
        let wanted_again =
            wanted(&catalog, NEW_GROUP, || Ok(()), |_| Ok(Vec::new())).expect("wanted again");

        assert_eq!(read.get(), 1);
        assert_eq!(saved, 2);
        assert_eq!(wanted_titles(&catalog), vec!["First wave", "Second wave"]);
        assert_eq!(dismissed, 1);
        assert!(shelf.is_empty());
        assert_eq!(wanted_again, 0);
    }

    #[test]
    fn a_release_unread_is_not_wanted_while_offline() {
        let catalog = opened();

        held_by(&catalog, ARTIST, "Held song", None);
        looked_with(&catalog, now(), the_discography());

        let refused = wanted(
            &catalog,
            NEW_GROUP,
            || Err(Error::OnlineOff),
            |_| Ok(vec![pressing(&["First wave"])]),
        );
        let shelf = catalog
            .new_releases_standing(Standing::Shelved, LISTED_WHOLE)
            .expect("the shelf");

        assert!(matches!(refused, Err(Error::OnlineOff)));
        assert_eq!(groups(&shelf), vec![NEWER_GROUP, NEW_GROUP]);
    }

    #[test]
    fn a_release_found_and_then_held_leaves_the_shelf() {
        let catalog = opened();

        held_by(&catalog, ARTIST, "One", None);
        looked_with(&catalog, now(), the_discography());
        held_by(&catalog, ARTIST, "Tidal", Some(NEW_GROUP));

        let shelf = catalog
            .new_releases_standing(Standing::Shelved, LISTED_WHOLE)
            .expect("the shelf");

        assert_eq!(groups(&shelf), vec![NEWER_GROUP]);
    }

    #[test]
    fn a_catalog_from_before_new_releases_were_looked_for_keeps_its_songs_and_asks_each_artist_afresh()
     {
        let path = env::temp_dir().join(format!(
            "resonate-mobile-new-releases-{}-{}.sqlite",
            process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .expect("a clock")
                .as_nanos()
        ));
        let before = MIGRATIONS
            .iter()
            .position(|step| *step == HELD_ARTISTS_ARE_ASKED_WHAT_THEY_RELEASED)
            .expect("a step of the chain");
        let connection = Connection::open(&path).expect("a database");

        connection
            .create_scalar_function(
                "folded",
                1,
                FunctionFlags::SQLITE_UTF8 | FunctionFlags::SQLITE_DETERMINISTIC,
                |context| Ok(resonate_core::folded_letters(&context.get::<String>(0)?)),
            )
            .expect("the fold");
        refolding_on(&connection).expect("the refold");

        for step in &MIGRATIONS[..before] {
            connection.execute_batch(step).expect("an earlier step");
        }

        connection
            .execute(
                "INSERT INTO documents
                     (uri, name, title, artist, album, duration_ms, rate, codec, artist_mbid)
                 VALUES ('content://test/one.flac', 'one.flac', 'One', ?1, 'Held album',
                     90000, 44100, 'FLAC', ?2)",
                params![NAME, ARTIST],
            )
            .expect("a song of before");
        connection
            .pragma_update(
                None,
                "user_version",
                u32::try_from(before).expect("a count"),
            )
            .expect("its stamp");
        drop(connection);

        let opened = Catalog::open(&path).expect("migrated");
        let songs: i64 = opened
            .0
            .lock()
            .query_row("SELECT count(*) FROM documents", [], |row| row.get(0))
            .expect("the songs");
        let looked = looked_with(&opened, now(), the_discography());
        let shelf = opened
            .new_releases_standing(Standing::Shelved, LISTED_WHOLE)
            .expect("the shelf");

        assert_eq!(songs, 1);
        assert_eq!(looked.asked, 1);
        assert_eq!(groups(&shelf), vec![NEWER_GROUP, NEW_GROUP]);

        drop(opened);

        let _ = fs::remove_file(path);
    }
}
