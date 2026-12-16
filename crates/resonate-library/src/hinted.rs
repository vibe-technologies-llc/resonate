use std::{sync::Arc, time::SystemTime};

use resonate_codec::{Hinting, Walked};
use resonate_core::{
    Decibels, FrameSpan, Gain, MeasuredGain, MediaLocation, TrackHints, eq::Frequency,
};
use rusqlite::{Connection, OptionalExtension, params};

use crate::{Error, StoreOp, db::Inner, store, studies};

const REPLAY_GAIN_REFERENCE_LUFS: f64 = -18.0;

pub(crate) struct Hinted {
    inner: Arc<Inner>,
}

impl Hinted {
    pub(crate) const fn over(inner: Arc<Inner>) -> Self {
        Self { inner }
    }
}

impl Hinting for Hinted {
    fn walked(&self, location: &MediaLocation) -> Option<Walked> {
        let path = store::path_text(location.as_path()?);
        let kept = self.inner.read(|connection| {
            connection
                .query_row(
                    "SELECT walked, file_size, modified FROM tracks
                      WHERE path = ?1 AND walked IS NOT NULL
                      LIMIT 1",
                    [path.as_ref()],
                    |row| {
                        Ok((
                            row.get::<_, String>(0)?,
                            row.get::<_, i64>(1)?,
                            row.get::<_, i64>(2)?,
                        ))
                    },
                )
                .optional()
                .map_err(|source| Error::store(StoreOp::Query, source))
        });
        match kept {
            Ok(Some((written, size, modified))) => {
                Walked::read(&written, u64::try_from(size).ok()?)
                    .map(|walked| walked.stamped(store::from_nanos(modified)))
            }

            Ok(None) => None,

            Err(error) => {
                tracing::debug!(%error, %location, "the catalog could not say what it walked of a row");
                None
            }
        }
    }

    fn measured(&self, location: &MediaLocation, span: Option<FrameSpan>, peak: Gain) {
        let Some(path) = location.as_path() else {
            return;
        };
        let path = store::path_text(path);
        let (span_start, _) = store::span_columns(span);

        let kept = self.inner.write(|transaction| {
            keep_the_peak(transaction, &path, span_start, peak)
                .map_err(|source| Error::store(StoreOp::Insert, source))
        });

        if let Err(error) = kept {
            tracing::debug!(%error, %location, "the peak measured for a row could not be kept");
        }
    }

    fn hints(&self, location: &MediaLocation, span: Option<FrameSpan>) -> TrackHints {
        let studied = self.inner.read(|connection| {
            let Some((track, studied)) = studies::study_of(connection, location, span)? else {
                return Ok(None);
            };
            let album = studies::album_loudness(connection, track)?;
            Ok(Some((studied, album)))
        });
        match studied {
            Ok(None) => TrackHints {
                true_peak: self.measured_peak(location, span),
                ..TrackHints::default()
            },
            Ok(Some((studied, album))) => StudiedHints {
                true_peak: studied.true_peak,
                cutoff_hz: studied.cutoff.map(|cutoff| cutoff.hz),
                loudness: studied.loudness.map(f64::from),
                album_loudness: album,
            }
            .hints(),

            Err(error) => {
                tracing::debug!(%error, %location, "the catalog could not say what it studied of a row");
                TrackHints::default()
            }
        }
    }
}

impl Hinted {
    fn measured_peak(&self, location: &MediaLocation, span: Option<FrameSpan>) -> Option<Gain> {
        let path = store::path_text(location.as_path()?);
        let (span_start, _) = store::span_columns(span);

        let peak = self.inner.read(|connection| {
            connection
                .query_row(
                    "SELECT m.true_peak FROM measured_peaks m JOIN tracks t ON t.id = m.track_id
                      WHERE t.path = ?1 AND t.span_start = ?2",
                    params![path.as_ref(), span_start],
                    |row| row.get::<_, f64>(0),
                )
                .optional()
                .map_err(|source| Error::store(StoreOp::Query, source))
        });
        match peak {
            Ok(peak) => peak.and_then(|peak| Gain::new(peak as f32).ok()),

            Err(error) => {
                tracing::debug!(%error, %location, "the catalog could not say what peak it kept for a row");
                None
            }
        }
    }
}

fn keep_the_peak(
    connection: &Connection,
    path: &str,
    span_start: i64,
    peak: Gain,
) -> rusqlite::Result<usize> {
    connection.execute(
        "INSERT INTO measured_peaks (track_id, true_peak, measured)
         SELECT id, ?3, ?4 FROM tracks WHERE path = ?1 AND span_start = ?2
         ON CONFLICT(track_id) DO UPDATE SET true_peak = excluded.true_peak, measured = excluded.measured",
        params![
            path,
            span_start,
            f64::from(peak.get()),
            store::to_nanos(SystemTime::now())
        ],
    )
}

pub struct StudiedHints {
    pub true_peak: f32,
    pub cutoff_hz: Option<u32>,
    pub loudness: Option<f64>,
    pub album_loudness: Option<f64>,
}

impl StudiedHints {
    pub fn hints(self) -> TrackHints {
        TrackHints {
            true_peak: Gain::new(self.true_peak).ok(),
            lowpass: self
                .cutoff_hz
                .and_then(|hz| Frequency::from_hertz(f64::from(hz)).ok()),
            measured: MeasuredGain {
                track: self.loudness.and_then(gain_to_the_reference),
                album: self.album_loudness.and_then(gain_to_the_reference),
            },
        }
    }
}

pub enum StudiedSong {
    Unstudied,
    Quiet,
    Sounding { seconds: Option<f64>, loudness: f64 },
}

pub fn album_loudness_of(songs: impl IntoIterator<Item = StudiedSong>) -> Option<f64> {
    let mut energy = 0.0;
    let mut seconds = 0.0;

    for song in songs {
        let (lasting, loudness) = match song {
            StudiedSong::Unstudied => return None,
            StudiedSong::Quiet => continue,
            StudiedSong::Sounding { seconds, loudness } => (seconds?, loudness),
        };

        energy += lasting * 10_f64.powf(loudness / 10.0);
        seconds += lasting;
    }

    (seconds > 0.0).then(|| 10.0 * (energy / seconds).log10())
}

fn gain_to_the_reference(loudness: f64) -> Option<Decibels> {
    Decibels::new((REPLAY_GAIN_REFERENCE_LUFS - loudness) as f32).ok()
}
