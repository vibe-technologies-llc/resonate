use std::{
    sync::Arc,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use resonate_codec::{CoverArt, Covers, Hinting, ImageFormat};
use resonate_core::{FrameSpan, Gain, MediaLocation, TrackHints};
use resonate_library::{StudiedHints, StudiedSong, album_loudness_of};
use rusqlite::{Connection, OptionalExtension, params};

use crate::{Error, Result, StoreOp, catalog::Catalog, documents::document_uri};

const THE_CATALOG_AWAITED_AT_MOST: Duration = Duration::from_millis(100);

pub(crate) struct Hinted {
    catalog: Arc<Catalog>,
}

impl Hinted {
    pub(crate) const fn over(catalog: Arc<Catalog>) -> Self {
        Self { catalog }
    }
}

impl Hinting for Hinted {
    fn measured(&self, location: &MediaLocation, span: Option<FrameSpan>, peak: Gain) {
        let Some(uri) = whole_document(location, span) else {
            return;
        };
        let Some(connection) = self.catalog.0.try_lock_for(THE_CATALOG_AWAITED_AT_MOST) else {
            tracing::debug!(%location, "the catalog was busy, so the peak measured was not kept");
            return;
        };

        if let Err(error) = keep_the_peak(&connection, &uri, peak) {
            tracing::debug!(%error, %location, "the peak measured for a document could not be kept");
        }
    }

    fn hints(&self, location: &MediaLocation, span: Option<FrameSpan>) -> TrackHints {
        let Some(uri) = whole_document(location, span) else {
            return TrackHints::default();
        };
        let Some(connection) = self.catalog.0.try_lock_for(THE_CATALOG_AWAITED_AT_MOST) else {
            tracing::debug!(%location, "the catalog was busy, so a document opened unhinted");
            return TrackHints::default();
        };

        hints_of(&connection, &uri).unwrap_or_else(|error| {
            tracing::debug!(%error, %location, "the catalog could not say what it studied of a document");
            TrackHints::default()
        })
    }
}

impl Covers for Hinted {
    fn cover(&self, location: &MediaLocation, span: Option<FrameSpan>) -> Option<CoverArt> {
        let uri = whole_document(location, span)?;
        let id = {
            let Some(connection) = self.catalog.0.try_lock_for(THE_CATALOG_AWAITED_AT_MOST) else {
                tracing::debug!(%location, "the catalog was busy, so a document's cover was not read");
                return None;
            };
            let found = connection
                .prepare_cached("SELECT id FROM documents WHERE uri = ?1 AND missing = 0")
                .and_then(|mut statement| {
                    statement
                        .query_row([&uri], |row| row.get::<_, i64>(0))
                        .optional()
                });

            match found {
                Ok(Some(id)) => u64::try_from(id).ok()?,
                Ok(None) => return None,

                Err(error) => {
                    tracing::debug!(%error, %location, "the catalog could not find a document for its cover");
                    return None;
                }
            }
        };

        let bytes = match self.catalog.pictured(id) {
            Ok(Some(bytes)) => bytes,
            Ok(None) => return None,

            Err(error) => {
                tracing::debug!(%error, %location, "the catalog could not read a document's cover");
                return None;
            }
        };
        let format = ImageFormat::sniff(&bytes)?;

        Some(CoverArt { format, bytes })
    }
}

fn whole_document(location: &MediaLocation, span: Option<FrameSpan>) -> Option<String> {
    span.is_none()
        .then(|| document_uri(location).ok())
        .flatten()
}

struct Kept {
    document: i64,
    album_key: Option<String>,
    studied: Option<StudiedHints>,
    measured_peak: Option<f64>,
}

fn hints_of(connection: &Connection, uri: &str) -> Result<TrackHints> {
    let read_error = |source| Error::store(StoreOp::Read, source);
    let kept = connection
        .prepare_cached(
            "SELECT d.id, d.album_key, s.track IS NOT NULL, s.true_peak, s.cutoff_hz, s.loudness,
                    m.true_peak
               FROM documents d
               LEFT JOIN studies s ON s.track = d.id
               LEFT JOIN measured_peaks m ON m.track = d.id
              WHERE d.uri = ?1 AND d.missing = 0",
        )
        .and_then(|mut statement| {
            statement
                .query_row([uri], |row| {
                    let studied = row.get::<_, bool>(2)?.then(|| {
                        Ok::<_, rusqlite::Error>(StudiedHints {
                            true_peak: row.get::<_, f64>(3)? as f32,
                            cutoff_hz: row
                                .get::<_, Option<i64>>(4)?
                                .and_then(|hz| u32::try_from(hz).ok()),
                            loudness: row.get(5)?,
                            album_loudness: None,
                        })
                    });
                    Ok(Kept {
                        document: row.get(0)?,
                        album_key: row.get(1)?,
                        studied: studied.transpose()?,
                        measured_peak: row.get(6)?,
                    })
                })
                .optional()
        })
        .map_err(read_error)?;
    let Some(kept) = kept else {
        return Ok(TrackHints::default());
    };

    match kept.studied {
        Some(studied) => Ok(StudiedHints {
            album_loudness: match &kept.album_key {
                Some(album) => album_loudness(connection, album, kept.document)?,
                None => None,
            },
            ..studied
        }
        .hints()),
        None => Ok(TrackHints {
            true_peak: kept
                .measured_peak
                .and_then(|peak| Gain::new(peak as f32).ok()),
            ..TrackHints::default()
        }),
    }
}

fn album_loudness(connection: &Connection, album: &str, document: i64) -> Result<Option<f64>> {
    let mut statement = connection
        .prepare_cached(
            "SELECT d.duration_ms, s.track IS NOT NULL, s.loudness
               FROM documents d LEFT JOIN studies s ON s.track = d.id
              WHERE d.album_key = ?1 AND (d.missing = 0 OR d.id = ?2)",
        )
        .map_err(|source| Error::store(StoreOp::Read, source))?;

    let songs = statement
        .query_map(params![album, document], |row| {
            let lasting = row.get::<_, Option<i64>>(0)?;
            Ok(
                match (row.get::<_, bool>(1)?, row.get::<_, Option<f64>>(2)?) {
                    (false, _) => StudiedSong::Unstudied,
                    (true, None) => StudiedSong::Quiet,
                    (true, Some(loudness)) => StudiedSong::Sounding {
                        seconds: lasting
                            .filter(|lasting| *lasting > 0)
                            .map(|lasting| lasting as f64 / 1_000.0),
                        loudness,
                    },
                },
            )
        })
        .and_then(Iterator::collect::<rusqlite::Result<Vec<_>>>)
        .map_err(|source| Error::store(StoreOp::Read, source))?;

    Ok(album_loudness_of(songs))
}

fn keep_the_peak(connection: &Connection, uri: &str, peak: Gain) -> Result<usize> {
    let measured = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| since.as_secs() as i64);

    connection
        .prepare_cached(
            "INSERT INTO measured_peaks (track, true_peak, measured)
             SELECT id, ?2, ?3 FROM documents WHERE uri = ?1 AND missing = 0
             ON CONFLICT(track) DO UPDATE SET true_peak = excluded.true_peak, measured = excluded.measured",
        )
        .and_then(|mut statement| {
            statement.execute(params![uri, f64::from(peak.get()), measured])
        })
        .map_err(|source| Error::store(StoreOp::Write, source))
}

#[cfg(test)]
#[path = "hinted_tests.rs"]
mod tests;
