use std::{sync::Arc, time::SystemTime};

use resonate_core::ArtistId;
use rusqlite::{params, types::Value};

use super::{
    Library,
    rows::{limit, rows},
};
use crate::{
    ArtistRelease, Error, Mbid, NewFrom, NewRelease, NewReleasesHandle, NewReleasesOptions,
    Reference, Result, StoreOp,
    enrich::VARIOUS_ARTISTS,
    new_releases::{self, DueArtist, NEW_RELEASES_ASKED_AGAIN_AFTER},
    store,
};

const ARTISTS_DUE: &str = "
SELECT a.id, a.mbid, n.asked
  FROM artists a
  LEFT JOIN new_releases_asked n ON n.artist_id = a.id
 WHERE a.mbid IS NOT NULL
   AND a.mbid <> ?1
   AND (?2 = 0 OR a.favourite IS NOT NULL)
   AND (n.asked IS NULL OR n.asked <= ?3)
   AND (EXISTS (SELECT 1 FROM tracks t WHERE t.artist_id = a.id)
        OR EXISTS (SELECT 1 FROM albums al
                    WHERE al.artist_id = a.id AND al.found_elsewhere IS NULL))
 ORDER BY n.asked IS NOT NULL, n.asked, a.id";

const NEW_RELEASE_FOUND: &str = "
INSERT INTO new_releases (release_group, artist_id, title, kind, first_released, found)
SELECT ?1, ?2, ?3, ?4, ?5, ?6
 WHERE NOT EXISTS (SELECT 1 FROM albums
                    WHERE release_group = ?1 AND found_elsewhere IS NULL)
ON CONFLICT (release_group) DO NOTHING";

const NEW_RELEASES_ASKED: &str = "
INSERT INTO new_releases_asked (artist_id, asked) VALUES (?1, ?2)
ON CONFLICT (artist_id) DO UPDATE SET asked = excluded.asked";

const NEW_RELEASES_STANDING: &str = "
SELECT n.release_group, n.artist_id, a.name, n.title, n.kind, n.first_released, n.found
  FROM new_releases n
  JOIN artists a ON a.id = n.artist_id
 WHERE n.dismissed IS NULL
   AND n.offered IS NULL
   AND NOT EXISTS (SELECT 1 FROM albums al
                    WHERE al.release_group = n.release_group AND al.found_elsewhere IS NULL)";

const IN_THE_ORDER_RELEASED: &str = "
 ORDER BY n.first_released DESC, n.found DESC, n.release_group
 LIMIT ?";

impl Library {
    pub fn look_for_new_releases(
        &self,
        reference: Arc<dyn Reference>,
        options: NewReleasesOptions,
    ) -> Result<NewReleasesHandle> {
        new_releases::start(self.shared(), reference, options)
    }

    pub(crate) fn artists_due_for_new_releases(
        &self,
        from: NewFrom,
        now: SystemTime,
    ) -> Result<Vec<DueArtist>> {
        let asked_before = now
            .checked_sub(NEW_RELEASES_ASKED_AGAIN_AFTER)
            .unwrap_or(SystemTime::UNIX_EPOCH);
        let binds = vec![
            Value::Text(VARIOUS_ARTISTS.to_owned()),
            Value::Integer(i64::from(from == NewFrom::Favourites)),
            Value::Integer(store::to_nanos(asked_before)),
        ];

        self.inner.read(|connection| {
            rows(connection, ARTISTS_DUE, binds, |row| {
                let id: i64 = row.get(0)?;
                let mbid: String = row.get(1)?;
                let asked: Option<i64> = row.get(2)?;
                Ok(ArtistId::new(id as u64)
                    .map_err(Error::from)
                    .and_then(|id| {
                        Ok(DueArtist {
                            id,
                            mbid: Mbid::new(&mbid)?,
                            asked: asked.map(store::from_nanos),
                        })
                    }))
            })
        })
    }

    pub(crate) fn land_new_releases(
        &self,
        artist: &DueArtist,
        released: &[ArtistRelease],
        asked_at: SystemTime,
    ) -> Result<usize> {
        let since = new_releases::new_since(artist.asked, asked_at);
        let found = store::to_nanos(asked_at);
        let id = artist.id.get() as i64;

        self.inner.write(|transaction| {
            let mut landed = 0;

            for release in released
                .iter()
                .filter(|release| new_releases::is_new(release, since))
            {
                landed += transaction
                    .execute(
                        NEW_RELEASE_FOUND,
                        params![
                            release.mbid.as_str(),
                            id,
                            release.title,
                            release.kind,
                            release.first_released,
                            found
                        ],
                    )
                    .map_err(|source| Error::store(StoreOp::Insert, source))?;
            }

            transaction
                .execute(NEW_RELEASES_ASKED, params![id, found])
                .map_err(|source| Error::store(StoreOp::Insert, source))?;
            Ok(landed)
        })
    }

    pub fn new_releases(&self, at_most: Option<usize>) -> Result<Vec<NewRelease>> {
        self.new_releases_where("", at_most)
    }

    pub fn new_releases_untold(&self) -> Result<Vec<NewRelease>> {
        self.new_releases_where(" AND n.told IS NULL", None)
    }

    fn new_releases_where(
        &self,
        narrowed: &str,
        at_most: Option<usize>,
    ) -> Result<Vec<NewRelease>> {
        let sql = format!("{NEW_RELEASES_STANDING}{narrowed}{IN_THE_ORDER_RELEASED}");

        self.inner.read(|connection| {
            rows(
                connection,
                &sql,
                vec![Value::Integer(limit(at_most))],
                |row| {
                    let group: String = row.get(0)?;
                    let artist: i64 = row.get(1)?;
                    let (artist_name, title, kind, first_released, found): (
                        String,
                        String,
                        Option<String>,
                        String,
                        i64,
                    ) = (
                        row.get(2)?,
                        row.get(3)?,
                        row.get(4)?,
                        row.get(5)?,
                        row.get(6)?,
                    );
                    Ok(Mbid::new(&group).map_err(Error::from).and_then(|group| {
                        Ok(NewRelease {
                            group,
                            artist: ArtistId::new(artist as u64)?,
                            artist_name,
                            title,
                            kind,
                            first_released,
                            found: store::from_nanos(found),
                        })
                    }))
                },
            )
        })
    }

    pub fn tell_of_new_releases(&self, told: &[Mbid]) -> Result<usize> {
        let at = store::to_nanos(SystemTime::now());

        self.inner.write(|transaction| {
            told.iter().try_fold(0, |marked, group| {
                transaction
                    .execute(
                        "UPDATE new_releases SET told = ?2
                          WHERE release_group = ?1 AND told IS NULL",
                        params![group.as_str(), at],
                    )
                    .map(|changed| marked + changed)
                    .map_err(|source| Error::store(StoreOp::Update, source))
            })
        })
    }

    pub fn dismiss_new_release(&self, group: &Mbid) -> Result<bool> {
        let at = store::to_nanos(SystemTime::now());

        self.inner.write(|transaction| {
            transaction
                .execute(
                    "UPDATE new_releases SET dismissed = ?2
                      WHERE release_group = ?1 AND dismissed IS NULL",
                    params![group.as_str(), at],
                )
                .map(|changed| changed > 0)
                .map_err(|source| Error::store(StoreOp::Update, source))
        })
    }

    pub(crate) fn new_release_offered(&self, group: &Mbid) -> Result<()> {
        let at = store::to_nanos(SystemTime::now());

        self.inner.write(|transaction| {
            transaction
                .execute(
                    "UPDATE new_releases SET offered = ?2
                      WHERE release_group = ?1 AND offered IS NULL",
                    params![group.as_str(), at],
                )
                .map(|_| ())
                .map_err(|source| Error::store(StoreOp::Update, source))
        })
    }
}
