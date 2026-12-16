use resonate_analysis::{
    BAND_PEAKS_BYTES, BANDS, BandPeaks, FELT_UNDER, JUDGED_UNDER, LossyGuess, Verdict,
};
use resonate_codec::{Sources, probe_scanned};
use resonate_core::{
    Answer, AnswerKind, AnswersMark, Figure, Recording, SharedBandPeaks, SharedFeel, SharedKey,
    SharedLyrics, SharedPrint, SharedRecognition, SharedStudy, SourceId, WholeFile,
};
use resonate_library::{KeptPrint, LyricText, weighed_again};
use resonate_lyrics::read_lyrics;
use resonate_sync::{HeldMark, HeldSince};
use rusqlite::{OptionalExtension, Row, params};

use super::{
    Answered, DocumentCatalog, Learnt, NANOS_A_SECOND, RECORDING_COLUMNS, lasts_alike,
    recording_at, unavailable,
};
use crate::{
    catalog::Catalog,
    catalog_extras::LandedStudy,
    documents::location,
    enrichment::{SHARED_LYRICS, is_synced},
    features::named_on_the_phone,
};

const NEARLY_THE_SAME_MILLISECOND: i64 = 1;
const ANSWER_ROW: &str = "answer_row";
const LEARNT_AT: &str = "COALESCE(s.measured_alone, s.studied)";

struct Alike {
    id: u64,
    uri: String,
    packets: Option<i64>,
    frames: Option<i64>,
}

impl DocumentCatalog {
    pub(super) fn documents_held_after(
        &self,
        mark: HeldMark,
        most: usize,
    ) -> Answered<Vec<HeldSince>> {
        let most = i64::try_from(most).unwrap_or(i64::MAX);
        let connection = self.catalog.0.lock();

        let mut arrived = connection
            .prepare_cached(&format!(
                "SELECT d.id, d.added, d.packets, d.frames, d.rate, {RECORDING_COLUMNS}
                   FROM documents d
                  WHERE d.missing = 0
                    AND (d.added > ?1 OR (d.added = ?1 AND (?2 IS NULL OR d.id > ?2)))
                  ORDER BY d.added, d.id LIMIT ?3"
            ))
            .and_then(|mut query| {
                query
                    .query_map(params![mark.at, mark.after, most], |row| {
                        let file =
                            match (row.get::<_, Option<i64>>(2)?, row.get::<_, Option<i64>>(3)?) {
                                (Some(packets), Some(frames)) => Some(WholeFile {
                                    packets: packets.cast_unsigned(),
                                    frames: frames.cast_unsigned(),
                                    rate: row.get(4)?,
                                }),
                                _ => None,
                            };
                        Ok(HeldSince {
                            at: row.get(1)?,
                            id: row.get(0)?,
                            recording: recording_at(row, 5)?,
                            received_under: Vec::new(),
                            file,
                        })
                    })?
                    .collect::<rusqlite::Result<Vec<_>>>()
            })
            .map_err(unavailable)?;
        let mut received = connection
            .prepare_cached("SELECT recording FROM songs_received WHERE track = ?1")
            .map_err(unavailable)?;

        for held in &mut arrived {
            held.received_under = received
                .query_map(params![held.id], |row| row.get(0))
                .and_then(Iterator::collect)
                .map_err(unavailable)?;
        }
        Ok(arrived)
    }

    pub(super) fn lyrics_to_share(&self, mark: AnswersMark, most: usize) -> Answered<Vec<Learnt>> {
        let most = i64::try_from(most).unwrap_or(i64::MAX);
        let rows = {
            let connection = self.catalog.0.lock();
            let mut query = connection
                .prepare_cached(&format!(
                    "SELECT l.asked, l.text, l.track, {RECORDING_COLUMNS}
                       FROM lyrics l JOIN documents d ON d.id = l.track
                      WHERE l.text IS NOT NULL AND d.missing = 0 AND l.asked * ?3 >= ?1
                        AND (l.asked * ?3 > ?1 OR ?4 IS NULL OR l.track > ?4)
                      ORDER BY l.asked, l.track LIMIT ?2"
                ))
                .map_err(unavailable)?;
            query
                .query_map(
                    params![
                        mark.at,
                        most,
                        NANOS_A_SECOND,
                        mark.rows_after(AnswerKind::Lyrics)
                    ],
                    |row| {
                        Ok((
                            row.get::<_, i64>(0)?,
                            row.get::<_, String>(1)?,
                            row.get::<_, i64>(2)?,
                            recording_at(row, 3)?,
                        ))
                    },
                )
                .and_then(|rows| rows.collect::<rusqlite::Result<Vec<_>>>())
                .map_err(unavailable)?
        };

        Ok(rows
            .into_iter()
            .map(|(asked, text, track, recording)| Learnt {
                recording,
                at: asked.saturating_mul(NANOS_A_SECOND),
                id: AnswerKind::Lyrics.id_of_row(track),
                answer: Answer::Lyrics(SharedLyrics {
                    synced: is_synced(&text),
                    text,
                }),
            })
            .collect())
    }

    pub(super) fn studies_to_share(&self, mark: AnswersMark, most: usize) -> Answered<Vec<Learnt>> {
        let most = i64::try_from(most).unwrap_or(i64::MAX);
        let connection = self.catalog.0.lock();
        let mut query = connection
            .prepare_cached(&format!(
                "SELECT {LEARNT_AT}, d.packets, d.frames, d.rate, s.verdict, s.cutoff_hz,
                        s.cutoff_drop, s.lossy_guess, s.upsampled_from, s.bits, s.declared_bits,
                        s.peak, s.rms, s.true_peak, s.loudness, s.loudness_range,
                        s.dynamic_range, s.clipped, s.mono_as_stereo, s.band_levels,
                        {RECORDING_COLUMNS}, s.track AS {ANSWER_ROW}
                   FROM studies s JOIN documents d ON d.id = s.track
                  WHERE {LEARNT_AT} >= ?1 AND s.studied_under = ?3 AND length(s.band_levels) = ?4
                    AND ({LEARNT_AT} > ?1 OR ?5 IS NULL OR s.track > ?5)
                    AND d.missing = 0 AND d.packets IS NOT NULL AND d.frames IS NOT NULL
                  ORDER BY {LEARNT_AT}, s.track LIMIT ?2"
            ))
            .map_err(unavailable)?;
        query
            .query_map(
                params![
                    mark.at,
                    most,
                    i64::from(JUDGED_UNDER),
                    BANDS as i64,
                    mark.rows_after(AnswerKind::Study)
                ],
                |row| {
                    let at: i64 = row.get(0)?;
                    let study = study_at(row)?;
                    Ok(Learnt {
                        recording: recording_at(row, 20)?,
                        at,
                        id: AnswerKind::Study.id_of_row(row.get(ANSWER_ROW)?),
                        answer: Answer::Study(study),
                    })
                },
            )
            .and_then(|rows| rows.collect::<rusqlite::Result<Vec<_>>>())
            .map_err(unavailable)
    }

    pub(super) fn band_peaks_to_share(
        &self,
        mark: AnswersMark,
        most: usize,
    ) -> Answered<Vec<Learnt>> {
        let most = i64::try_from(most).unwrap_or(i64::MAX);
        let connection = self.catalog.0.lock();
        let mut query = connection
            .prepare_cached(&format!(
                "SELECT {LEARNT_AT}, d.packets, d.frames, d.rate, s.band_peaks, {RECORDING_COLUMNS},
                        s.track AS {ANSWER_ROW}
                   FROM studies s JOIN documents d ON d.id = s.track
                  WHERE {LEARNT_AT} >= ?1 AND s.studied_under = ?3 AND length(s.band_peaks) = ?4
                    AND ({LEARNT_AT} > ?1 OR ?5 IS NULL OR s.track > ?5)
                    AND d.missing = 0 AND d.packets IS NOT NULL AND d.frames IS NOT NULL
                  ORDER BY {LEARNT_AT}, s.track LIMIT ?2"
            ))
            .map_err(unavailable)?;
        query
            .query_map(
                params![
                    mark.at,
                    most,
                    i64::from(JUDGED_UNDER),
                    BAND_PEAKS_BYTES as i64,
                    mark.rows_after(AnswerKind::BandPeaks)
                ],
                |row| {
                    let at: i64 = row.get(0)?;
                    let peaks = SharedBandPeaks {
                        file: WholeFile {
                            packets: row.get::<_, i64>(1)?.cast_unsigned(),
                            frames: row.get::<_, i64>(2)?.max(0).cast_unsigned(),
                            rate: row.get(3)?,
                        },
                        judged_under: JUDGED_UNDER,
                        peaks: row.get(4)?,
                    };
                    Ok(Learnt {
                        recording: recording_at(row, 5)?,
                        at,
                        id: AnswerKind::BandPeaks.id_of_row(row.get(ANSWER_ROW)?),
                        answer: Answer::BandPeaks(peaks),
                    })
                },
            )
            .and_then(|rows| rows.collect::<rusqlite::Result<Vec<_>>>())
            .map_err(unavailable)
    }

    pub(super) fn take_band_peaks(&self, shared: &SharedBandPeaks) -> Answered<bool> {
        if shared.judged_under != JUDGED_UNDER || BandPeaks::from_bytes(&shared.peaks).is_none() {
            return Ok(true);
        }

        let mut same_file = false;

        for copy in the_same_file(&self.catalog, &self.sources, shared.file)? {
            same_file = true;
            self.catalog
                .land_band_peaks(copy, &shared.peaks)
                .map_err(failed)?;
        }
        Ok(same_file)
    }

    pub(super) fn feel_to_share(&self, mark: AnswersMark, most: usize) -> Answered<Vec<Learnt>> {
        let most = i64::try_from(most).unwrap_or(i64::MAX);
        let connection = self.catalog.0.lock();
        let mut query = connection
            .prepare_cached(&format!(
                "SELECT {LEARNT_AT}, d.packets, d.frames, d.rate, s.tempo, s.musical_key,
                        s.key_confidence, s.energy, {RECORDING_COLUMNS}, s.track AS {ANSWER_ROW}
                   FROM studies s JOIN documents d ON d.id = s.track
                  WHERE {LEARNT_AT} >= ?1 AND s.studied_under = ?3 AND s.felt_under = ?4
                    AND ({LEARNT_AT} > ?1 OR ?5 IS NULL OR s.track > ?5)
                    AND d.missing = 0 AND d.packets IS NOT NULL AND d.frames IS NOT NULL
                  ORDER BY {LEARNT_AT}, s.track LIMIT ?2"
            ))
            .map_err(unavailable)?;
        query
            .query_map(
                params![
                    mark.at,
                    most,
                    i64::from(JUDGED_UNDER),
                    i64::from(FELT_UNDER),
                    mark.rows_after(AnswerKind::Feel)
                ],
                |row| {
                    let at: i64 = row.get(0)?;
                    let figure = |at: usize| -> rusqlite::Result<Option<Figure>> {
                        Ok(row
                            .get::<_, Option<f64>>(at)?
                            .map(|value| Figure::of(value as f32)))
                    };
                    let key = match (row.get::<_, Option<i64>>(5)?, figure(6)?) {
                        (Some(code), Some(confidence)) => u8::try_from(code)
                            .ok()
                            .map(|code| SharedKey { code, confidence }),
                        _ => None,
                    };

                    let feel = SharedFeel {
                        file: WholeFile {
                            packets: row.get::<_, i64>(1)?.cast_unsigned(),
                            frames: row.get::<_, i64>(2)?.max(0).cast_unsigned(),
                            rate: row.get(3)?,
                        },
                        felt_under: FELT_UNDER,
                        tempo: figure(4)?,
                        key,
                        energy: figure(7)?,
                    };
                    Ok(Learnt {
                        recording: recording_at(row, 8)?,
                        at,
                        id: AnswerKind::Feel.id_of_row(row.get(ANSWER_ROW)?),
                        answer: Answer::Feel(feel),
                    })
                },
            )
            .and_then(|rows| rows.collect::<rusqlite::Result<Vec<_>>>())
            .map_err(unavailable)
    }

    pub(super) fn take_feel(&self, shared: &SharedFeel) -> Answered<bool> {
        if shared.felt_under != FELT_UNDER {
            return Ok(true);
        }

        let Some(feel) = shared.feel() else {
            return Ok(true);
        };

        let mut same_file = false;

        for copy in the_same_file(&self.catalog, &self.sources, shared.file)? {
            same_file = true;
            self.catalog.land_feel(copy, &feel).map_err(failed)?;
        }
        Ok(same_file)
    }

    pub(super) fn take_lyrics(
        &self,
        recording: &Recording,
        lyrics: &SharedLyrics,
    ) -> Answered<bool> {
        let Some(id) = self.held_strictly(recording)? else {
            return Ok(false);
        };
        let reads = SourceId::new(SHARED_LYRICS)
            .ok()
            .and_then(|source| read_lyrics(source, &lyrics.text).ok().flatten())
            .is_some();

        if !reads {
            return Ok(true);
        }

        let told = LyricText {
            text: lyrics.text.clone(),
            synced: lyrics.synced,
            lyricsfile: None,
        };
        let held = self.catalog.lyric_text(id).map_err(failed)?;
        let as_rich_already = held
            .and_then(|(text, document, _)| {
                text.map(|text| LyricText {
                    synced: is_synced(&text),
                    text,
                    lyricsfile: document,
                })
            })
            .is_some_and(|held| held.detail() >= told.detail());

        if as_rich_already {
            return Ok(true);
        }

        self.catalog
            .keep_lyrics(id, Some(&told.text), None, SHARED_LYRICS)
            .map_err(failed)?;
        self.sheets.forget(id);
        Ok(true)
    }

    pub(super) fn take_study(&self, study: &SharedStudy) -> Answered<bool> {
        let Some(verdict) = Verdict::named(&study.verdict) else {
            return Ok(true);
        };
        let lossy_guess = match study.lossy_guess.as_deref() {
            None => None,
            Some(named) => match LossyGuess::named(named) {
                Some(guess) => Some(guess),
                None => return Ok(true),
            },
        };

        if study.judged_under != JUDGED_UNDER || study.band_levels.len() != BANDS {
            return Ok(true);
        }

        let mut same_file = false;

        for copy in the_same_file(&self.catalog, &self.sources, study.file)? {
            same_file = true;
            self.catalog
                .land_study(
                    copy,
                    &LandedStudy {
                        verdict: verdict.as_str(),
                        peak: study.peak.value(),
                        rms: study.rms.value(),
                        true_peak: study.true_peak.value(),
                        loudness: study.loudness.map(Figure::value),
                        dynamic_range: study.dynamic_range,
                        clipped: study.clipped,
                        bits: study.bits_in_use,
                        band_levels: &study.band_levels,
                        cutoff_hz: study.cutoff_hz,
                        cutoff_drop: study.cutoff_drop.map(Figure::value),
                        lossy_guess: lossy_guess.map(LossyGuess::as_str),
                        upsampled_from: study.upsampled_from,
                        declared_bits: study.declared_bits,
                        loudness_range: study.loudness_range.map(Figure::value),
                        mono_as_stereo: study.mono_as_stereo,
                    },
                )
                .map_err(failed)?;
        }
        Ok(same_file)
    }

    pub(super) fn files_wanting_a_print(
        &self,
        skip: usize,
        most: usize,
    ) -> Answered<Vec<WholeFile>> {
        let skip = i64::try_from(skip).unwrap_or(i64::MAX);
        let most = i64::try_from(most).unwrap_or(i64::MAX);
        let connection = self.catalog.0.lock();
        let mut query = connection
            .prepare_cached(
                "SELECT d.packets, d.frames, d.rate
                   FROM documents d JOIN studies s ON s.track = d.id
                  WHERE d.missing = 0 AND s.studied_under = ?1
                    AND (s.print IS NULL OR s.recognised IS NULL)
                    AND d.packets IS NOT NULL AND d.frames IS NOT NULL
                  GROUP BY d.packets, d.frames, d.rate
                  ORDER BY max(s.studied) DESC, min(d.id) LIMIT ?2 OFFSET ?3",
            )
            .map_err(unavailable)?;
        query
            .query_map(params![i64::from(JUDGED_UNDER), most, skip], |row| {
                file_at(row, 0)
            })
            .and_then(|rows| rows.collect::<rusqlite::Result<Vec<_>>>())
            .map_err(unavailable)
    }

    pub(super) fn print_to_share(&self, file: WholeFile) -> Answered<Option<SharedPrint>> {
        let kept = self
            .catalog
            .0
            .lock()
            .query_row(
                "SELECT s.print, s.print_length, s.recognised IS NOT NULL, s.heard_as,
                        s.heard_score, s.heard_title, s.heard_artist
                   FROM documents d JOIN studies s ON s.track = d.id
                  WHERE d.missing = 0 AND d.packets = ?1 AND d.frames = ?2 AND d.rate = ?3
                    AND s.studied_under = ?4 AND s.print IS NOT NULL
                  ORDER BY s.recognised IS NOT NULL DESC, s.studied DESC LIMIT 1",
                params![
                    file.packets.cast_signed(),
                    file.frames.cast_signed(),
                    file.rate,
                    i64::from(JUDGED_UNDER)
                ],
                |row| {
                    Ok(KeptPrint {
                        encoded: row.get(0)?,
                        seconds: row.get(1)?,
                        recognised: row.get(2)?,
                        heard_as: row.get(3)?,
                        heard_score: row.get(4)?,
                        heard_title: row.get(5)?,
                        heard_artist: row.get(6)?,
                    })
                },
            )
            .optional()
            .map_err(unavailable)?;
        Ok(kept.and_then(KeptPrint::shared))
    }

    pub(super) fn take_shared_print(
        &self,
        file: WholeFile,
        shared: &SharedPrint,
    ) -> Answered<bool> {
        if !shared.travels() {
            return Ok(false);
        }

        let mut landed = false;

        for (id, unprinted, unrecognised) in self.studied_copies_of(file)? {
            if unprinted {
                landed |= self.catalog.land_print(id, &shared.print).map_err(failed)?;
            }

            if let (true, Some(recognition)) = (unrecognised, &shared.recognition) {
                landed |= self.take_recognition(id, recognition)?;
            }
        }
        Ok(landed)
    }

    fn studied_copies_of(&self, file: WholeFile) -> Answered<Vec<(u64, bool, bool)>> {
        let connection = self.catalog.0.lock();
        let mut query = connection
            .prepare_cached(
                "SELECT d.id, s.print IS NULL, s.recognised IS NULL
                   FROM documents d JOIN studies s ON s.track = d.id
                  WHERE d.missing = 0 AND d.packets = ?1 AND d.frames = ?2 AND d.rate = ?3
                    AND s.studied_under = ?4
                  ORDER BY d.id",
            )
            .map_err(unavailable)?;
        query
            .query_map(
                params![
                    file.packets.cast_signed(),
                    file.frames.cast_signed(),
                    file.rate,
                    i64::from(JUDGED_UNDER)
                ],
                |row| {
                    Ok((
                        row.get::<_, i64>(0)?.cast_unsigned(),
                        row.get::<_, bool>(1)?,
                        row.get::<_, bool>(2)?,
                    ))
                },
            )
            .and_then(|rows| rows.collect::<rusqlite::Result<Vec<_>>>())
            .map_err(unavailable)
    }

    fn take_recognition(&self, id: u64, recognition: &SharedRecognition) -> Answered<bool> {
        let track = self.catalog.track(id).map_err(failed)?;
        let named = named_on_the_phone(id, &track).map_err(failed)?;
        let (heard, weighed) = weighed_again(recognition, &named);
        self.catalog
            .keep_recognition(id, heard.as_ref(), weighed)
            .map_err(failed)
    }

    fn held_strictly(&self, recording: &Recording) -> Answered<Option<u64>> {
        let connection = self.catalog.0.lock();
        let Some(id) = self.resolved_in(&connection, recording)? else {
            return Ok(None);
        };

        let held = connection
            .query_row(
                &format!("SELECT {RECORDING_COLUMNS} FROM documents d WHERE d.id = ?1"),
                [id as i64],
                |row| recording_at(row, 0),
            )
            .optional()
            .map_err(unavailable)?;
        let Some(held) = held else {
            return Ok(None);
        };

        let one_recording = recording.mbid.is_some() && held.mbid == recording.mbid;
        let one_length = held.length.is_some()
            && recording.length.is_some()
            && lasts_alike(held.length, recording.length);
        Ok((one_recording || one_length).then_some(id))
    }
}

pub(super) fn the_same_file(
    catalog: &Catalog,
    sources: &Sources,
    file: WholeFile,
) -> Answered<Vec<u64>> {
    Ok(copies_of(catalog, file)?
        .into_iter()
        .filter(|copy| identity_of(catalog, sources, copy) == Some((file.packets, file.frames)))
        .map(|copy| copy.id)
        .collect())
}

fn copies_of(catalog: &Catalog, file: WholeFile) -> Answered<Vec<Alike>> {
    let milliseconds = i64::try_from(u128::from(file.frames) * 1000 / u128::from(file.rate.max(1)))
        .unwrap_or(i64::MAX);
    let connection = catalog.0.lock();
    let mut query = connection
        .prepare_cached(
            "SELECT d.id, d.uri, d.packets, d.frames
               FROM documents d
              WHERE d.missing = 0 AND d.rate = ?1 AND d.duration_ms BETWEEN ?2 AND ?3
              ORDER BY d.id",
        )
        .map_err(unavailable)?;
    query
        .query_map(
            params![
                file.rate,
                milliseconds.saturating_sub(NEARLY_THE_SAME_MILLISECOND),
                milliseconds.saturating_add(NEARLY_THE_SAME_MILLISECOND),
            ],
            |row| {
                Ok(Alike {
                    id: row.get::<_, i64>(0)?.cast_unsigned(),
                    uri: row.get(1)?,
                    packets: row.get(2)?,
                    frames: row.get(3)?,
                })
            },
        )
        .and_then(|rows| rows.collect::<rusqlite::Result<Vec<_>>>())
        .map_err(unavailable)
}

fn identity_of(catalog: &Catalog, sources: &Sources, copy: &Alike) -> Option<(u64, u64)> {
    if let (Some(packets), Some(frames)) = (copy.packets, copy.frames) {
        return Some((packets.cast_unsigned(), frames.cast_unsigned()));
    }

    let scanned = location(&copy.uri)
        .ok()
        .and_then(|at| probe_scanned(sources, &at).ok())?;

    if let Err(error) = catalog.keep_identity(copy.id, &scanned) {
        tracing::warn!(%error, "the identity of a document could not be kept");
    }

    let packets = scanned.packets?.0;
    let frames = scanned.info.duration?.get();
    Some((packets, frames))
}

fn failed(error: crate::Error) -> resonate_sync::Refused {
    tracing::warn!(%error, "the document catalog could not take an answer");
    resonate_sync::Refused::Unavailable
}

fn file_at(row: &Row<'_>, from: usize) -> rusqlite::Result<WholeFile> {
    Ok(WholeFile {
        packets: row.get::<_, i64>(from)?.cast_unsigned(),
        frames: row.get::<_, i64>(from + 1)?.max(0).cast_unsigned(),
        rate: row.get(from + 2)?,
    })
}

fn study_at(row: &Row<'_>) -> rusqlite::Result<SharedStudy> {
    let figure =
        |at: usize| -> rusqlite::Result<Figure> { Ok(Figure::of(row.get::<_, f64>(at)? as f32)) };
    let some_figure = |at: usize| -> rusqlite::Result<Option<Figure>> {
        Ok(row
            .get::<_, Option<f64>>(at)?
            .map(|value| Figure::of(value as f32)))
    };
    let small = |at: usize| -> rusqlite::Result<Option<u8>> {
        Ok(row
            .get::<_, Option<i64>>(at)?
            .map(|value| value.clamp(0, i64::from(u8::MAX)) as u8))
    };
    let hertz = |at: usize| -> rusqlite::Result<Option<u32>> {
        Ok(row
            .get::<_, Option<i64>>(at)?
            .map(|value| value.clamp(0, i64::from(u32::MAX)) as u32))
    };

    Ok(SharedStudy {
        file: file_at(row, 1)?,
        judged_under: JUDGED_UNDER,
        verdict: row.get(4)?,
        cutoff_hz: hertz(5)?,
        cutoff_drop: some_figure(6)?,
        lossy_guess: row.get(7)?,
        upsampled_from: hertz(8)?,
        bits_in_use: small(9)?,
        declared_bits: small(10)?,
        peak: figure(11)?,
        rms: figure(12)?,
        true_peak: figure(13)?,
        loudness: some_figure(14)?,
        loudness_range: some_figure(15)?,
        dynamic_range: small(16)?,
        clipped: row.get::<_, i64>(17)?.max(0).cast_unsigned(),
        mono_as_stereo: row.get::<_, Option<bool>>(18)?.unwrap_or(false),
        band_levels: row.get(19)?,
    })
}

#[cfg(test)]
mod tests {
    use std::{fs, num::NonZeroUsize, time::Duration};

    use resonate_analysis::Watch;
    use resonate_core::{Chromaprint, Mbid, MediaLocation, SharedHeard};
    use resonate_library::{Agreement, HeardAs, Library, ScanOptions};
    use resonate_sync::{Catalog, Change, Ledger, Me, Platform, SpaceId};

    use super::*;
    use crate::{
        harness::{FOLDER, Harness, RATE, silence},
        sync::tests::{documents_of, folder, named, player, song},
    };

    const RECORDING: &str = "b1a9c0e9-d987-4042-ae91-78d6a3267d69";
    const TIMED: &str = "[00:01.00]First line\n[00:02.00]Second line";
    const PLAIN: &str = "First line\nSecond line";
    const OTHER_PLAIN: &str = "Another reading\nOf the words";
    const WAV_HEADER_BYTES: usize = 44;

    fn lyrics_of(text: &str, synced: bool) -> SharedLyrics {
        SharedLyrics {
            text: text.to_owned(),
            synced,
        }
    }

    fn kept_text(documents: &DocumentCatalog, id: u64) -> Option<String> {
        documents
            .catalog
            .lyric_text(id)
            .expect("kept lyrics")
            .and_then(|(text, _, _)| text)
    }

    fn study_of(file: WholeFile, verdict: &str) -> SharedStudy {
        SharedStudy {
            file,
            judged_under: JUDGED_UNDER,
            verdict: verdict.to_owned(),
            cutoff_hz: Some(16_000),
            cutoff_drop: Some(Figure::of(42.5)),
            lossy_guess: Some(LossyGuess::Near128.as_str().to_owned()),
            upsampled_from: None,
            bits_in_use: Some(16),
            declared_bits: Some(24),
            peak: Figure::of(-3.5),
            rms: Figure::of(-18.25),
            true_peak: Figure::of(-2.5),
            loudness: Some(Figure::of(-14.0)),
            loudness_range: Some(Figure::of(6.5)),
            dynamic_range: Some(11),
            clipped: 7,
            mono_as_stereo: false,
            band_levels: vec![40; BANDS],
        }
    }

    fn whole_file_of(harness: &Harness, name: &str) -> WholeFile {
        let scanned = probe_scanned(
            &harness.player.sources,
            &location(&format!("{FOLDER}{name}")).expect("a document"),
        )
        .expect("a scanned file");
        WholeFile {
            packets: scanned.packets.expect("a digest").0,
            frames: scanned.info.duration.expect("a length").get(),
            rate: RATE,
        }
    }

    fn with_a_tone(harness: &Harness) -> u64 {
        let mut bytes = silence();

        for byte in &mut bytes[WAV_HEADER_BYTES..] {
            *byte = 0x11;
        }

        fs::write(harness.folder.join("e.wav"), bytes).expect("a tone");
        harness
            .player
            .index_document(format!("{FOLDER}e.wav"), "e.wav".to_owned())
            .expect("an indexed tone")
            .id
    }

    fn studied_as(harness: &Harness, id: u64) -> Option<String> {
        harness
            .player
            .catalog
            .0
            .lock()
            .query_row(
                "SELECT verdict FROM studies WHERE track = ?1",
                [id as i64],
                |row| row.get(0),
            )
            .optional()
            .expect("a read")
    }

    fn every_studied(harness: &Harness) -> Vec<Option<String>> {
        harness
            .songs
            .iter()
            .map(|song| studied_as(harness, song.id))
            .collect()
    }

    fn documents_over(harness: &Harness) -> DocumentCatalog {
        documents_of(&harness.player, &harness.folder)
    }

    fn change(harness: &Harness, sql: &str, id: u64) {
        harness
            .player
            .catalog
            .0
            .lock()
            .execute(sql, [id as i64])
            .expect("a change");
    }

    fn study_row(harness: &Harness, id: u64, verdict: &str, under: Option<u32>) {
        harness
            .player
            .catalog
            .0
            .lock()
            .execute(
                "INSERT INTO studies (track, verdict, peak, rms, true_peak, clipped, band_levels, studied, studied_under)
                 VALUES (?1, ?2, -1.0, -10.0, -1.0, 0, zeroblob(?3), 1, ?4)",
                params![id as i64, verdict, BANDS as i64, under],
            )
            .expect("a study");
    }

    #[test]
    fn kept_lyrics_are_listed_for_sending_with_their_timing_and_the_song_they_belong_to() {
        let folder = folder("lyrics-listed");
        let player = player(&folder);

        let documents = documents_of(&player, &folder);
        let timed = song(&player, "content://a/timed", "Luna", Some(RECORDING));
        let plain = song(&player, "content://a/plain", "Wavebreak", None);
        let missed = song(&player, "content://a/missed", "Mooring", None);
        let long = song(&player, "content://a/long", "Pebble", None);
        let oversized = "la ".repeat(11_000);

        for (track, text) in [
            (&timed, Some(TIMED)),
            (&plain, Some(PLAIN)),
            (&missed, None),
            (&long, Some(oversized.as_str())),
        ] {
            player
                .catalog
                .keep_lyrics(track.id, text, None, "lrclib")
                .expect("kept lyrics");
        }

        let listed = documents
            .lyrics_to_share(AnswersMark::default(), 10)
            .expect("listed");
        let after_now = documents
            .lyrics_to_share(
                AnswersMark {
                    at: i64::MAX,
                    after: None,
                },
                10,
            )
            .expect("listed after the future");

        let mut told: Vec<_> = listed
            .iter()
            .filter(|learnt| learnt.answer.travels())
            .map(|learnt| match &learnt.answer {
                Answer::Lyrics(lyrics) => (
                    learnt.recording.title.clone(),
                    lyrics.synced,
                    learnt.recording.mbid.is_some(),
                ),

                Answer::Study(_) | Answer::Release(_) | Answer::BandPeaks(_) | Answer::Feel(_) => {
                    panic!("not words among the words")
                }
            })
            .collect();

        told.sort();

        assert_eq!(
            told,
            vec![
                ("Luna".to_owned(), true, true),
                ("Wavebreak".to_owned(), false, false),
            ]
        );
        assert_eq!(listed.len(), 3);
        assert!(after_now.is_empty());
        assert!(documents.takes_answers());

        let _ = fs::remove_dir_all(folder);
    }

    #[test]
    fn a_song_is_listed_as_held_from_when_it_was_added_with_every_name_it_was_received_under() {
        let folder = folder("held-after");
        let player = player(&folder);

        let documents = documents_of(&player, &folder);
        let old = song(&player, "content://a/old", "Luna", Some(RECORDING));
        let new = song(&player, "content://a/new", "Wavebreak", None);

        {
            let connection = player.catalog.0.lock();

            connection
                .execute(
                    "UPDATE documents SET added = CASE id WHEN ?1 THEN 100 ELSE 200 END",
                    params![old.id as i64],
                )
                .expect("dated");
            connection
                .execute(
                    "INSERT INTO songs_received (recording, track) VALUES ('named:asked', ?1)",
                    params![new.id as i64],
                )
                .expect("received");
        }

        let listed = documents
            .documents_held_after(
                HeldMark {
                    at: 150,
                    after: None,
                },
                10,
            )
            .expect("listed");
        let every = documents
            .documents_held_after(HeldMark { at: 0, after: None }, 10)
            .expect("listed");

        assert_eq!(listed.len(), 1);
        assert_eq!(listed[0].at, 200);
        assert_eq!(listed[0].recording.title, "Wavebreak");
        assert_eq!(listed[0].received_under, ["named:asked"]);
        assert_eq!(every.len(), 2);

        let _ = fs::remove_dir_all(folder);
    }

    #[test]
    fn songs_added_in_one_second_are_listed_past_a_page_by_their_document() {
        let folder = folder("held-in-one-second");
        let player = player(&folder);

        let documents = documents_of(&player, &folder);
        let tied = ["Luna", "Wavebreak", "Mooring"].map(|title| {
            song(&player, &format!("content://a/{title}"), title, None)
                .id
                .cast_signed()
        });

        player
            .catalog
            .0
            .lock()
            .execute("UPDATE documents SET added = 300", [])
            .expect("dated");

        let first = documents
            .documents_held_after(
                HeldMark {
                    at: 300,
                    after: None,
                },
                2,
            )
            .expect("listed");
        let rest = documents
            .documents_held_after(HeldMark::past(&first[1]), 2)
            .expect("listed");
        let later = documents
            .documents_held_after(HeldMark::past(&rest[0]), 2)
            .expect("listed");

        assert_eq!(
            first.iter().map(|held| held.id).collect::<Vec<_>>(),
            tied[..2]
        );
        assert_eq!(
            rest.iter().map(|held| held.id).collect::<Vec<_>>(),
            tied[2..]
        );
        assert!(later.is_empty());

        let _ = fs::remove_dir_all(folder);
    }

    #[test]
    fn words_land_only_on_a_song_held_strictly_and_never_over_as_rich_words() {
        let folder = folder("lyrics-landed");
        let player = player(&folder);

        let documents = documents_of(&player, &folder);
        let held = song(&player, "content://a/luna", "Luna", Some(RECORDING));
        let by_name = named("Luna", "Sölvi", 305);
        let by_recording = Recording {
            mbid: Mbid::new(RECORDING).ok(),
            length: None,
            ..named("Another title", "Someone", 10)
        };
        let without_length = Recording {
            length: None,
            ..named("Luna", "Sölvi", 305)
        };
        let too_long_apart = named("Luna", "Sölvi", 320);
        let not_held = named("Wavebreak", "Sölvi", 305);

        let strangers = [&without_length, &too_long_apart, &not_held]
            .map(|recording| documents.take_lyrics(recording, &lyrics_of(TIMED, true)));
        let nothing_yet = kept_text(&documents, held.id);
        let landed = documents.take_lyrics(&by_name, &lyrics_of(PLAIN, false));
        let plain_kept = kept_text(&documents, held.id);
        let as_rich = documents.take_lyrics(&by_recording, &lyrics_of(OTHER_PLAIN, false));
        let unchanged = kept_text(&documents, held.id);
        let richer = documents.take_lyrics(&by_name, &lyrics_of(TIMED, true));
        let timed_kept = kept_text(&documents, held.id);
        let plainer_later = documents.take_lyrics(&by_name, &lyrics_of(OTHER_PLAIN, false));
        let still_timed = kept_text(&documents, held.id);

        assert_eq!(strangers, [Ok(false), Ok(false), Ok(false)]);
        assert_eq!(nothing_yet, None);
        assert_eq!(landed, Ok(true));
        assert_eq!(plain_kept.as_deref(), Some(PLAIN));
        assert_eq!(as_rich, Ok(true));
        assert_eq!(unchanged.as_deref(), Some(PLAIN));
        assert_eq!(richer, Ok(true));
        assert_eq!(timed_kept.as_deref(), Some(TIMED));
        assert_eq!(plainer_later, Ok(true));
        assert_eq!(still_timed.as_deref(), Some(TIMED));

        let _ = fs::remove_dir_all(folder);
    }

    #[test]
    fn words_landed_are_listed_again_as_they_arrived() {
        let folder = folder("lyrics-echo");
        let player = player(&folder);

        let documents = documents_of(&player, &folder);

        song(&player, "content://a/luna", "Luna", Some(RECORDING));

        documents
            .take_lyrics(&named("Luna", "Sölvi", 305), &lyrics_of(TIMED, true))
            .expect("landed");

        let listed = documents
            .lyrics_to_share(AnswersMark::default(), 10)
            .expect("listed");

        assert_eq!(listed.len(), 1);
        assert_eq!(listed[0].answer, Answer::Lyrics(lyrics_of(TIMED, true)));

        let _ = fs::remove_dir_all(folder);
    }

    #[test]
    fn a_study_lands_on_every_copy_that_is_the_same_file_and_on_no_other_encode() {
        let harness = Harness::new();
        let documents = documents_over(&harness);
        let tone = with_a_tone(&harness);
        let file = whole_file_of(&harness, "a.wav");

        let landed = documents.take_study(&study_of(file, "fake"));

        assert_eq!(landed, Ok(true));
        assert_eq!(
            every_studied(&harness),
            vec![Some("fake".to_owned()); harness.songs.len()]
        );
        assert_eq!(studied_as(&harness, tone), None);
    }

    fn peaks_held(harness: &Harness, id: u64) -> Option<Vec<u8>> {
        harness
            .player
            .catalog
            .0
            .lock()
            .query_row(
                "SELECT band_peaks FROM studies WHERE track = ?1",
                [id as i64],
                |row| row.get(0),
            )
            .optional()
            .expect("a read")
            .flatten()
    }

    fn peaks_of(file: WholeFile, loudest: f64) -> SharedBandPeaks {
        SharedBandPeaks {
            file,
            judged_under: JUDGED_UNDER,
            peaks: BandPeaks::at_once((0..BANDS).map(|band| loudest / (band + 1) as f64))
                .to_bytes()
                .to_vec(),
        }
    }

    #[test]
    fn the_peaks_of_a_study_land_on_every_studied_copy_of_the_same_file_and_never_over_peaks_held()
    {
        let harness = Harness::new();
        let documents = documents_over(&harness);
        let file = whole_file_of(&harness, "a.wav");
        let [a, b] = [0, 1].map(|nth| harness.songs[nth].id);

        study_row(&harness, a, "genuine", Some(JUDGED_UNDER));
        study_row(&harness, b, "genuine", Some(JUDGED_UNDER));

        let first = peaks_of(file, 0.5);
        let second = peaks_of(file, 0.9);

        let landed = documents.take_band_peaks(&first);
        let again = documents.take_band_peaks(&second);

        assert_eq!((landed, again), (Ok(true), Ok(true)));
        assert_eq!(peaks_held(&harness, a), Some(first.peaks.clone()));
        assert_eq!(peaks_held(&harness, b), Some(first.peaks));
        assert_eq!(peaks_held(&harness, harness.songs[2].id), None);
    }

    #[test]
    fn peaks_of_another_encode_judgement_or_layout_are_written_nowhere() {
        let harness = Harness::new();
        let documents = documents_over(&harness);
        let file = whole_file_of(&harness, "a.wav");
        let a = harness.songs[0].id;

        study_row(&harness, a, "genuine", Some(JUDGED_UNDER));

        let other_digest = WholeFile {
            packets: file.packets ^ 1,
            ..file
        };
        let other_judgement = SharedBandPeaks {
            judged_under: JUDGED_UNDER + 1,
            ..peaks_of(file, 0.5)
        };
        let other_layout = SharedBandPeaks {
            peaks: vec![1; BAND_PEAKS_BYTES + 1],
            ..peaks_of(file, 0.5)
        };

        assert_eq!(
            documents.take_band_peaks(&peaks_of(other_digest, 0.5)),
            Ok(false)
        );
        assert_eq!(documents.take_band_peaks(&other_judgement), Ok(true));
        assert_eq!(documents.take_band_peaks(&other_layout), Ok(true));
        assert_eq!(peaks_held(&harness, a), None);
    }

    #[test]
    fn the_peaks_a_phone_kept_are_listed_beside_its_study_with_the_file_it_measured() {
        let harness = Harness::new();
        let documents = documents_over(&harness);
        let tone = with_a_tone(&harness);
        let at = location(&format!("{FOLDER}e.wav")).expect("a document");

        let study = resonate_analysis::study(&harness.player.sources, &at, None, &Watch::default())
            .expect("a study");
        let scanned = probe_scanned(&harness.player.sources, &at).expect("a scan");

        harness
            .player
            .catalog
            .keep_studied(tone, &study)
            .expect("kept");
        harness
            .player
            .catalog
            .keep_identity(tone, &scanned)
            .expect("identified");

        let listed = documents
            .band_peaks_to_share(AnswersMark::default(), 10)
            .expect("listed");

        assert_eq!(listed.len(), 1);

        let Answer::BandPeaks(told) = &listed[0].answer else {
            panic!("band peaks");
        };

        assert_eq!(told.file, whole_file_of(&harness, "e.wav"));
        assert_eq!(told.judged_under, JUDGED_UNDER);
        assert_eq!(told.peaks, study.band_peaks.to_bytes().to_vec());
    }

    type FeltRow = (
        Option<i64>,
        Option<f64>,
        Option<i64>,
        Option<f64>,
        Option<f64>,
    );

    fn felt_held(harness: &Harness, id: u64) -> Option<FeltRow> {
        harness
            .player
            .catalog
            .0
            .lock()
            .query_row(
                "SELECT felt_under, tempo, musical_key, key_confidence, energy
                   FROM studies WHERE track = ?1",
                [id as i64],
                |row| {
                    Ok((
                        row.get(0)?,
                        row.get(1)?,
                        row.get(2)?,
                        row.get(3)?,
                        row.get(4)?,
                    ))
                },
            )
            .optional()
            .expect("a read")
    }

    fn felt_as(bpm: f32, code: u8, energy: f32) -> FeltRow {
        (
            Some(i64::from(FELT_UNDER)),
            Some(f64::from(bpm)),
            Some(i64::from(code)),
            Some(f64::from(0.5_f32)),
            Some(f64::from(energy)),
        )
    }

    fn feel_of(file: WholeFile, bpm: f32, code: u8, energy: f32) -> SharedFeel {
        SharedFeel {
            file,
            felt_under: FELT_UNDER,
            tempo: Some(Figure::of(bpm)),
            key: Some(SharedKey {
                code,
                confidence: Figure::of(0.5),
            }),
            energy: Some(Figure::of(energy)),
        }
    }

    #[test]
    fn the_feel_of_a_study_lands_on_every_studied_copy_of_the_same_file_and_never_over_a_feel_held()
    {
        let harness = Harness::new();
        let documents = documents_over(&harness);
        let file = whole_file_of(&harness, "a.wav");
        let [a, b, c] = [0, 1, 2].map(|nth| harness.songs[nth].id);

        study_row(&harness, a, "genuine", Some(JUDGED_UNDER));
        study_row(&harness, b, "genuine", Some(JUDGED_UNDER));

        let landed = documents.take_feel(&feel_of(file, 126.0, 21, 0.75));
        let again = documents.take_feel(&feel_of(file, 90.0, 3, 0.25));

        assert_eq!((landed, again), (Ok(true), Ok(true)));
        assert_eq!(felt_held(&harness, a), Some(felt_as(126.0, 21, 0.75)));
        assert_eq!(felt_held(&harness, b), Some(felt_as(126.0, 21, 0.75)));
        assert_eq!(felt_held(&harness, c), None);

        change(
            &harness,
            "UPDATE documents SET size = 99, modified = 99 WHERE id = ?1",
            a,
        );

        assert_eq!(felt_held(&harness, a), Some((None, None, None, None, None)));
    }

    #[test]
    fn a_feel_of_another_encode_another_method_or_a_figure_out_of_range_is_written_nowhere() {
        let harness = Harness::new();
        let documents = documents_over(&harness);
        let file = whole_file_of(&harness, "a.wav");
        let a = harness.songs[0].id;

        study_row(&harness, a, "genuine", Some(JUDGED_UNDER));

        let other_digest = WholeFile {
            packets: file.packets ^ 1,
            ..file
        };
        let other_method = SharedFeel {
            felt_under: FELT_UNDER + 1,
            ..feel_of(file, 126.0, 21, 0.75)
        };
        let no_such_key = feel_of(file, 126.0, 24, 0.75);

        assert_eq!(
            documents.take_feel(&feel_of(other_digest, 126.0, 21, 0.75)),
            Ok(false)
        );
        assert_eq!(documents.take_feel(&other_method), Ok(true));
        assert_eq!(documents.take_feel(&no_such_key), Ok(true));
        assert_eq!(felt_held(&harness, a), Some((None, None, None, None, None)));
    }

    #[test]
    fn the_feel_a_phone_measured_is_listed_beside_its_study_with_the_file_it_measured() {
        let harness = Harness::new();
        let documents = documents_over(&harness);
        let tone = with_a_tone(&harness);
        let at = location(&format!("{FOLDER}e.wav")).expect("a document");

        let study = resonate_analysis::study(&harness.player.sources, &at, None, &Watch::default())
            .expect("a study");
        let scanned = probe_scanned(&harness.player.sources, &at).expect("a scan");

        harness
            .player
            .catalog
            .keep_studied(tone, &study)
            .expect("kept");
        harness
            .player
            .catalog
            .keep_identity(tone, &scanned)
            .expect("identified");

        let listed = documents
            .feel_to_share(AnswersMark::default(), 10)
            .expect("listed");
        let kinds: Vec<_> = documents
            .answers_after(AnswersMark::default(), 10)
            .expect("listed")
            .into_iter()
            .map(|learnt| std::mem::discriminant(&learnt.answer))
            .collect();

        assert_eq!(listed.len(), 1);

        let Answer::Feel(told) = &listed[0].answer else {
            panic!("a feel");
        };

        assert_eq!(told.file, whole_file_of(&harness, "e.wav"));
        assert_eq!(told.feel(), Some(study.feel));
        assert_eq!(
            kinds.last(),
            Some(&std::mem::discriminant(&listed[0].answer))
        );
    }

    #[test]
    fn a_study_kept_unfelt_is_felt_alone_and_then_listed_beside_it_with_the_file_it_measured() {
        let harness = Harness::new();
        let documents = documents_over(&harness);
        let tone = with_a_tone(&harness);
        let at = location(&format!("{FOLDER}e.wav")).expect("a document");

        let study = resonate_analysis::study(&harness.player.sources, &at, None, &Watch::default())
            .expect("a study");
        let scanned = probe_scanned(&harness.player.sources, &at).expect("a scan");

        harness
            .player
            .catalog
            .keep_studied(tone, &study)
            .expect("kept");
        harness
            .player
            .catalog
            .keep_identity(tone, &scanned)
            .expect("identified");
        change(
            &harness,
            "UPDATE studies SET felt_under = NULL, tempo = NULL, musical_key = NULL,
                    key_confidence = NULL, energy = NULL WHERE track = ?1",
            tone,
        );

        let unfelt = documents
            .feel_to_share(AnswersMark::default(), 10)
            .expect("listed");

        crate::enrichment::feel_the_unfelt(
            &harness.player.catalog,
            &harness.player.sources,
            &Watch::default(),
            None,
            false,
        );

        let listed = documents
            .feel_to_share(AnswersMark::default(), 10)
            .expect("listed");

        assert!(unfelt.is_empty());
        assert_eq!(listed.len(), 1);

        let Answer::Feel(told) = &listed[0].answer else {
            panic!("a feel");
        };

        assert_eq!(told.file, whole_file_of(&harness, "e.wav"));
        assert_eq!(told.feel(), Some(study.feel));
    }

    fn a_ledger() -> Ledger {
        let mut ledger = Ledger::in_memory().expect("a ledger");

        ledger.enter_space(SpaceId([9; 16])).expect("a space");
        ledger
    }

    fn told_after_a_look(ledger: &mut Ledger, documents: &DocumentCatalog) -> Vec<Change> {
        ledger
            .look(
                documents,
                &Me {
                    name: "Phone".into(),
                    platform: Platform::Android,
                },
            )
            .expect("a look");

        let owed: Vec<Change> = ledger
            .owed()
            .expect("owed")
            .into_iter()
            .flatten()
            .filter(|change| matches!(change, Change::Answer(_)))
            .collect();

        ledger.sent(&owed).expect("sent");
        owed
    }

    fn kinds_of(changes: &[Change]) -> Vec<&'static str> {
        changes
            .iter()
            .filter_map(|change| match change {
                Change::Answer(note) => Some(match note.answer {
                    Answer::Lyrics(_) => "lyrics",
                    Answer::Study(_) => "study",
                    Answer::BandPeaks(_) => "peaks",
                    Answer::Feel(_) => "feel",
                    Answer::Release(_) => "release",
                }),
                _ => None,
            })
            .collect()
    }

    fn studied_tone(harness: &Harness) -> (u64, MediaLocation) {
        let tone = with_a_tone(harness);
        let at = location(&format!("{FOLDER}e.wav")).expect("a document");

        let study = resonate_analysis::study(&harness.player.sources, &at, None, &Watch::default())
            .expect("a study");
        let scanned = probe_scanned(&harness.player.sources, &at).expect("a scan");

        harness
            .player
            .catalog
            .keep_studied(tone, &study)
            .expect("kept");
        harness
            .player
            .catalog
            .keep_identity(tone, &scanned)
            .expect("identified");
        (tone, at)
    }

    #[test]
    fn a_feel_felt_alone_after_its_study_was_told_is_told_once_and_not_sent_back() {
        let harness = Harness::new();
        let documents = documents_over(&harness);
        let elsewhere = Harness::new();
        let receiving = documents_over(&elsewhere);
        let mut ledger = a_ledger();
        let mut receiving_ledger = a_ledger();

        let (tone, _) = studied_tone(&harness);
        let landing = with_a_tone(&elsewhere);

        change(
            &harness,
            "UPDATE studies SET felt_under = NULL, tempo = NULL, musical_key = NULL,
                    key_confidence = NULL, energy = NULL WHERE track = ?1",
            tone,
        );

        let first = told_after_a_look(&mut ledger, &documents);

        receiving_ledger
            .arrived(&receiving, &first)
            .expect("the study arrived");

        let first_echo = told_after_a_look(&mut receiving_ledger, &receiving);

        crate::enrichment::feel_the_unfelt(
            &harness.player.catalog,
            &harness.player.sources,
            &Watch::default(),
            None,
            false,
        );

        let felt_alone = told_after_a_look(&mut ledger, &documents);
        let again = told_after_a_look(&mut ledger, &documents);

        receiving_ledger
            .arrived(&receiving, &felt_alone)
            .expect("the feel arrived");

        let felt_echo = told_after_a_look(&mut receiving_ledger, &receiving);

        assert_eq!(kinds_of(&first), ["study", "peaks"]);
        assert_eq!(kinds_of(&first_echo), Vec::<&str>::new());
        assert_eq!(kinds_of(&felt_alone), ["feel"]);
        assert_eq!(kinds_of(&again), Vec::<&str>::new());
        assert_eq!(kinds_of(&felt_echo), Vec::<&str>::new());
        assert_eq!(
            felt_held(&elsewhere, landing).and_then(|(felt_under, ..)| felt_under),
            Some(i64::from(FELT_UNDER))
        );
    }

    #[test]
    fn peaks_measured_alone_after_their_study_was_told_are_told_once() {
        let harness = Harness::new();
        let documents = documents_over(&harness);
        let mut ledger = a_ledger();

        let (tone, at) = studied_tone(&harness);

        change(
            &harness,
            "UPDATE studies SET band_peaks = NULL WHERE track = ?1",
            tone,
        );

        let first = told_after_a_look(&mut ledger, &documents);
        let figures =
            resonate_analysis::band_figures(&harness.player.sources, &at, None, &Watch::default())
                .expect("the bands measured alone");

        harness
            .player
            .catalog
            .keep_bands(tone, &figures)
            .expect("the bands kept");

        let measured_alone = told_after_a_look(&mut ledger, &documents);
        let again = told_after_a_look(&mut ledger, &documents);

        assert_eq!(kinds_of(&first), ["study", "feel"]);
        assert_eq!(kinds_of(&measured_alone), ["peaks"]);
        assert_eq!(kinds_of(&again), Vec::<&str>::new());
    }

    #[test]
    fn a_study_of_another_encode_another_length_or_another_rate_is_never_written() {
        let harness = Harness::new();
        let documents = documents_over(&harness);
        let tone = with_a_tone(&harness);
        let file = whole_file_of(&harness, "a.wav");
        let other_digest = WholeFile {
            packets: file.packets ^ 1,
            ..file
        };
        let other_length = WholeFile {
            frames: file.frames + u64::from(RATE),
            ..file
        };
        let other_rate = WholeFile {
            rate: 48_000,
            ..file
        };
        let tone_file = whole_file_of(&harness, "e.wav");

        let refused = [other_digest, other_length, other_rate]
            .map(|file| documents.take_study(&study_of(file, "fake")));
        let tone_alone = documents.take_study(&study_of(tone_file, "genuine"));

        assert_eq!(refused, [Ok(false), Ok(false), Ok(false)]);
        assert_eq!(tone_alone, Ok(true));
        assert_eq!(studied_as(&harness, tone).as_deref(), Some("genuine"));
        assert_eq!(every_studied(&harness), vec![None; harness.songs.len()]);
    }

    #[test]
    fn a_study_never_lands_over_one_at_this_judgement_but_replaces_one_of_another() {
        let harness = Harness::new();
        let documents = documents_over(&harness);
        let file = whole_file_of(&harness, "a.wav");
        let [a, b, c, d] = [0, 1, 2, 3].map(|nth| harness.songs[nth].id);

        study_row(&harness, a, "genuine", Some(JUDGED_UNDER));
        study_row(&harness, b, "genuine", Some(JUDGED_UNDER + 7));
        study_row(&harness, c, "genuine", None);

        let landed = documents.take_study(&study_of(file, "fake"));

        assert_eq!(landed, Ok(true));
        assert_eq!(
            [a, b, c, d].map(|id| studied_as(&harness, id)),
            [
                Some("genuine".to_owned()),
                Some("fake".to_owned()),
                Some("genuine".to_owned()),
                Some("fake".to_owned()),
            ]
        );
    }

    #[test]
    fn a_study_this_build_cannot_read_is_settled_and_written_nowhere() {
        let harness = Harness::new();
        let documents = documents_over(&harness);
        let file = whole_file_of(&harness, "a.wav");
        let unknown_verdict = study_of(file, "a verdict from later");
        let other_judgement = SharedStudy {
            judged_under: JUDGED_UNDER + 1,
            ..study_of(file, "fake")
        };
        let other_bands = SharedStudy {
            band_levels: vec![1; BANDS + 1],
            ..study_of(file, "fake")
        };
        let unknown_guess = SharedStudy {
            lossy_guess: Some("a guess from later".to_owned()),
            ..study_of(file, "fake")
        };

        let settled = [unknown_verdict, other_judgement, other_bands, unknown_guess]
            .map(|study| documents.take_study(&study));

        assert_eq!(settled, [Ok(true), Ok(true), Ok(true), Ok(true)]);
        assert_eq!(every_studied(&harness), vec![None; harness.songs.len()]);
    }

    #[test]
    fn answers_kept_in_one_second_are_listed_past_a_page_by_their_document_and_kind() {
        let harness = Harness::new();
        let documents = documents_over(&harness);
        let study = study_of(whole_file_of(&harness, "a.wav"), "fake");

        for song in &harness.songs {
            harness
                .player
                .catalog
                .keep_lyrics(song.id, Some(TIMED), None, "lrclib")
                .expect("kept lyrics");
        }

        documents.take_study(&study).expect("landed");
        harness
            .player
            .catalog
            .0
            .lock()
            .execute_batch(&format!(
                "UPDATE lyrics SET asked = 300;
                 UPDATE studies SET studied = 300 * {NANOS_A_SECOND};"
            ))
            .expect("every answer kept in one second");

        let every = documents
            .answers_after(AnswersMark::default(), 100)
            .expect("listed");
        let mut paged = Vec::new();
        let mut mark = AnswersMark::default();

        loop {
            let page = documents.answers_after(mark, 2).expect("a page");
            let Some(last) = page.last() else {
                break;
            };

            mark = AnswersMark::past(last);
            paged.extend(page);
        }

        let studies = every
            .iter()
            .filter(|learnt| matches!(learnt.answer, Answer::Study(_)))
            .count();

        assert!(every.len() > harness.songs.len());
        assert!(studies > 0);
        assert!(every.iter().all(|learnt| learnt.at == every[0].at));
        assert_eq!(paged, every);
    }

    #[test]
    fn landed_studies_are_listed_for_sending_exactly_as_they_arrived_beside_kept_words() {
        let harness = Harness::new();
        let documents = documents_over(&harness);
        let file = whole_file_of(&harness, "a.wav");
        let study = study_of(file, "fake");
        let [a, b, c] = [0, 1, 2].map(|nth| harness.songs[nth].id);

        harness
            .player
            .catalog
            .keep_lyrics(a, Some(TIMED), None, "lrclib")
            .expect("kept lyrics");
        documents.take_study(&study).expect("landed");
        change(
            &harness,
            "UPDATE documents SET packets = NULL, frames = NULL WHERE id = ?1",
            c,
        );
        change(
            &harness,
            "UPDATE studies SET band_levels = NULL WHERE track = ?1",
            b,
        );

        let listed = documents
            .answers_after(AnswersMark::default(), 100)
            .expect("listed");

        let studies: Vec<_> = listed
            .iter()
            .filter_map(|learnt| match &learnt.answer {
                Answer::Study(study) => Some(study.clone()),

                Answer::Lyrics(_) | Answer::Release(_) | Answer::BandPeaks(_) | Answer::Feel(_) => {
                    None
                }
            })
            .collect();
        let words = listed
            .iter()
            .filter(|learnt| matches!(learnt.answer, Answer::Lyrics(_)))
            .count();

        assert_eq!(studies, vec![study.clone(), study]);
        assert_eq!(words, 1);
        assert!(listed.windows(2).all(|pair| pair[0].at <= pair[1].at));
        assert_eq!(
            documents
                .answers_after(AnswersMark::default(), 2)
                .expect("a page")
                .len(),
            2
        );
    }

    #[test]
    fn a_study_the_phone_kept_itself_is_listed_with_the_file_it_measured() {
        let harness = Harness::new();
        let documents = documents_over(&harness);
        let tone = with_a_tone(&harness);
        let at = location(&format!("{FOLDER}e.wav")).expect("a document");

        let study = resonate_analysis::study(&harness.player.sources, &at, None, &Watch::default())
            .expect("a study");
        let scanned = probe_scanned(&harness.player.sources, &at).expect("a scan");

        harness
            .player
            .catalog
            .keep_studied(tone, &study)
            .expect("kept");

        let before_it_was_known = documents
            .studies_to_share(AnswersMark::default(), 10)
            .expect("listed");

        harness
            .player
            .catalog
            .keep_identity(tone, &scanned)
            .expect("identified");

        let listed = documents
            .studies_to_share(AnswersMark::default(), 10)
            .expect("listed");

        assert!(before_it_was_known.is_empty());
        assert_eq!(listed.len(), 1);

        let Answer::Study(told) = &listed[0].answer else {
            panic!("a study");
        };

        assert_eq!(told.file, whole_file_of(&harness, "e.wav"));
        assert_eq!(told.verdict, study.judgement.verdict.as_str());
        assert_eq!(told.judged_under, JUDGED_UNDER);
        assert_eq!(told.band_levels.len(), BANDS);
        assert_eq!(listed[0].recording.title, "e");
    }

    #[test]
    fn a_study_of_a_file_that_changed_is_not_sent() {
        let harness = Harness::new();
        let documents = documents_over(&harness);
        let a = harness.songs[0].id;
        let at = location(&format!("{FOLDER}a.wav")).expect("a document");

        let study = resonate_analysis::study(&harness.player.sources, &at, None, &Watch::default())
            .expect("a study");
        let scanned = probe_scanned(&harness.player.sources, &at).expect("a scan");

        harness
            .player
            .catalog
            .keep_identity(a, &scanned)
            .expect("identified");
        harness
            .player
            .catalog
            .keep_studied(a, &study)
            .expect("kept");

        let listed = documents
            .studies_to_share(AnswersMark::default(), 10)
            .expect("listed");

        change(
            &harness,
            "UPDATE documents SET size = 99, modified = 99 WHERE id = ?1",
            a,
        );

        let after_the_file_changed = documents
            .studies_to_share(AnswersMark::default(), 10)
            .expect("listed");

        assert_eq!(listed.len(), 1);
        assert_eq!(listed[0].recording.title, "a");
        assert!(after_the_file_changed.is_empty());
    }

    #[test]
    fn opening_the_analysis_pane_on_a_song_studied_before_keeps_its_study_print_and_recognition() {
        let harness = Harness::new();
        let documents = documents_over(&harness);
        let id = harness.songs[0].id;

        studied_on_the_phone(&harness, id, Some(a_print()));
        harness
            .player
            .catalog
            .keep_recognition(id, Some(&heard_as_slow_water()), Agreement::Agrees)
            .expect("recognised");

        let before = study_figures(&harness, id);
        let shared_before = documents
            .studies_to_share(AnswersMark::default(), 10)
            .expect("listed");

        harness.player.analyse_track(id).expect("an analysis");

        let after = study_figures(&harness, id);
        let heard = heard_on_the_phone(&harness, id);
        let shared_after = documents
            .studies_to_share(AnswersMark::default(), 10)
            .expect("listed");

        assert_eq!(before.0, Some(i64::from(JUDGED_UNDER)));
        assert_eq!(after, before);
        assert_eq!(heard.print.as_deref(), Some(a_print().encoded()));
        assert_eq!(heard.heard_as.as_deref(), Some(SLOW_WATER));
        assert_eq!(heard.agreement.as_deref(), Some("agrees"));
        assert!(heard.recognised);
        assert_eq!(shared_before.len(), 1);
        assert_eq!(shared_after.len(), 1);
        assert_eq!(shared_after[0].recording.title, "a");
    }

    #[test]
    fn opening_the_analysis_pane_on_a_song_never_studied_writes_a_study_that_is_shared() {
        let harness = Harness::new();
        let documents = documents_over(&harness);
        let id = harness.songs[0].id;
        let at = location(&format!("{FOLDER}a.wav")).expect("a document");

        let scanned = probe_scanned(&harness.player.sources, &at).expect("a scan");

        harness
            .player
            .catalog
            .keep_identity(id, &scanned)
            .expect("identified");

        let studies_before = studies_held(&harness, id);

        harness.player.analyse_track(id).expect("an analysis");

        let studies_after = studies_held(&harness, id);
        let figures = study_figures(&harness, id);
        let listed = documents
            .studies_to_share(AnswersMark::default(), 10)
            .expect("listed");

        assert_eq!(studies_before, 0);
        assert_eq!(studies_after, 1);
        assert_eq!(figures.0, Some(i64::from(JUDGED_UNDER)));
        assert_eq!(listed.len(), 1);
        assert_eq!(listed[0].recording.title, "a");
    }

    fn studies_held(harness: &Harness, id: u64) -> i64 {
        harness
            .player
            .catalog
            .0
            .lock()
            .query_row(
                "SELECT count(*) FROM studies WHERE track = ?1",
                [id as i64],
                |row| row.get(0),
            )
            .expect("a count")
    }

    type StudyFigures = (
        Option<i64>,
        String,
        Option<i64>,
        Option<f64>,
        Option<String>,
        Option<i64>,
        Option<Vec<u8>>,
    );

    fn study_figures(harness: &Harness, id: u64) -> StudyFigures {
        harness
            .player
            .catalog
            .0
            .lock()
            .query_row(
                "SELECT studied_under, verdict, cutoff_hz, cutoff_drop, lossy_guess, upsampled_from, band_levels
                   FROM studies WHERE track = ?1",
                [id as i64],
                |row| {
                    Ok((
                        row.get(0)?,
                        row.get(1)?,
                        row.get(2)?,
                        row.get(3)?,
                        row.get(4)?,
                        row.get(5)?,
                        row.get(6)?,
                    ))
                },
            )
            .expect("a study")
    }

    const SLOW_WATER: &str = "b84ee12a-09ef-421b-82de-0441a926375b";

    fn a_print() -> Chromaprint {
        Chromaprint::new("AQADtEmSJEmSJEmS", Duration::from_secs(181)).expect("a print")
    }

    fn heard_as_slow_water() -> HeardAs {
        HeardAs {
            recording: Mbid::new(SLOW_WATER).expect("an mbid"),
            score: 96,
            title: "Slow Water".to_owned(),
            artist: Some("Example Band".to_owned()),
        }
    }

    fn named_as(harness: &Harness, id: u64, title: &str, artist: &str) {
        harness
            .player
            .catalog
            .0
            .lock()
            .execute(
                "UPDATE documents SET title = ?2, artist = ?3 WHERE id = ?1",
                params![id as i64, title, artist],
            )
            .expect("a named song");
    }

    fn studied_on_the_phone(harness: &Harness, id: u64, print: Option<Chromaprint>) {
        let name = harness
            .player
            .catalog
            .track(id)
            .expect("a song")
            .uri
            .clone();
        let at = location(&name).expect("a document");
        let mut study =
            resonate_analysis::study(&harness.player.sources, &at, None, &Watch::default())
                .expect("a study");

        study.print = print;

        let scanned = probe_scanned(&harness.player.sources, &at).expect("a scan");

        harness
            .player
            .catalog
            .keep_studied(id, &study)
            .expect("kept");
        harness
            .player
            .catalog
            .keep_identity(id, &scanned)
            .expect("identified");
    }

    struct Heard {
        print: Option<String>,
        heard_as: Option<String>,
        agreement: Option<String>,
        recognised: bool,
    }

    fn heard_on_the_phone(harness: &Harness, id: u64) -> Heard {
        harness
            .player
            .catalog
            .0
            .lock()
            .query_row(
                "SELECT print, heard_as, agreement, recognised IS NOT NULL
                   FROM studies WHERE track = ?1",
                [id as i64],
                |row| {
                    Ok(Heard {
                        print: row.get(0)?,
                        heard_as: row.get(1)?,
                        agreement: row.get(2)?,
                        recognised: row.get(3)?,
                    })
                },
            )
            .expect("a study")
    }

    fn desktop_over(harness: &Harness) -> Library {
        let library = Library::open_in_memory().expect("a library");

        library
            .scan(ScanOptions {
                roots: vec![harness.folder.clone()],
                incremental: true,
                follow_symlinks: false,
                extract_cover_art: false,
                workers: NonZeroUsize::MIN,
            })
            .expect("a scan")
            .join()
            .expect("a scan done");
        library
    }

    fn studied_on_the_desktop(library: &Library, harness: &Harness, name: &str) -> MediaLocation {
        let at = MediaLocation::local(harness.folder.join(name));
        let track = library
            .track_held(&at, None)
            .expect("a read")
            .expect("a held track");
        let study = resonate_analysis::study(&library.sources(), &at, None, &Watch::default())
            .expect("a study");

        library.note_study(track, &study).expect("a kept study");
        at
    }

    #[test]
    fn a_print_and_its_recognition_from_another_device_land_on_every_copy_and_are_weighed_against_the_phones_own_names()
     {
        let harness = Harness::new();
        let documents = documents_over(&harness);
        let desktop = desktop_over(&harness);
        let [agreeing, disagreeing, unstudied] = [0, 1, 2].map(|nth| harness.songs[nth].id);
        let tone = with_a_tone(&harness);

        let at = studied_on_the_desktop(&desktop, &harness, "a.wav");
        let track = desktop
            .track_held(&at, None)
            .expect("a read")
            .expect("a held track");
        let mut study = resonate_analysis::study(&desktop.sources(), &at, None, &Watch::default())
            .expect("a study");

        study.print = Some(a_print());
        desktop.note_study(track, &study).expect("a printed study");
        desktop
            .note_recognition(track, Some(&heard_as_slow_water()), Agreement::Agrees)
            .expect("a recognition");
        named_as(&harness, agreeing, "Slow Water", "Example Band");
        named_as(&harness, disagreeing, "Another Light", "Third Band");
        studied_on_the_phone(&harness, agreeing, None);
        studied_on_the_phone(&harness, disagreeing, None);
        studied_on_the_phone(&harness, tone, None);

        let wanted = Catalog::prints_wanted(&documents, 0, 10).expect("wanted");
        let file = whole_file_of(&harness, "a.wav");
        let shared = desktop.print_to_share(file).expect("a read");
        let given = shared.as_ref().expect("a print to give");

        let taken = Catalog::take_print(&documents, file, given).expect("taken");
        let again = Catalog::take_print(&documents, file, given).expect("taken again");

        let [agreed, disagreed, never_studied, other_file] =
            [agreeing, disagreeing, unstudied, tone].map(|id| {
                harness
                    .player
                    .catalog
                    .0
                    .lock()
                    .query_row(
                        "SELECT count(*) FROM studies WHERE track = ?1",
                        [id as i64],
                        |row| row.get::<_, i64>(0),
                    )
                    .expect("a count")
            });

        assert_eq!(wanted.len(), 2);
        assert!(wanted.contains(&file));
        assert!(taken);
        assert!(!again);
        assert_eq!((agreed, disagreed, never_studied, other_file), (1, 1, 0, 1));

        let agreed = heard_on_the_phone(&harness, agreeing);
        let disagreed = heard_on_the_phone(&harness, disagreeing);
        let untouched = heard_on_the_phone(&harness, tone);

        assert_eq!(agreed.print.as_deref(), Some(a_print().encoded()));
        assert_eq!(agreed.heard_as.as_deref(), Some(SLOW_WATER));
        assert_eq!(agreed.agreement.as_deref(), Some("agrees"));
        assert!(agreed.recognised);
        assert_eq!(disagreed.print.as_deref(), Some(a_print().encoded()));
        assert_eq!(disagreed.agreement.as_deref(), Some("disagrees"));
        assert_eq!(untouched.print, None);
        assert!(!untouched.recognised);
        assert_eq!(
            Catalog::prints_wanted(&documents, 0, 10).expect("wanted"),
            vec![whole_file_of(&harness, "e.wav")]
        );
    }

    #[test]
    fn a_print_and_recognition_the_phone_made_answer_another_device_lacking_them() {
        let harness = Harness::new();
        let documents = documents_over(&harness);
        let desktop = desktop_over(&harness);
        let [printed, recognised] = [0, 1].map(|nth| harness.songs[nth].id);

        named_as(&harness, printed, "Slow Water", "Example Band");
        studied_on_the_phone(&harness, printed, Some(a_print()));

        let file = whole_file_of(&harness, "a.wav");
        let at = studied_on_the_desktop(&desktop, &harness, "a.wav");

        let printed_only = Catalog::print(&documents, file).expect("a read");

        studied_on_the_phone(&harness, recognised, Some(a_print()));
        harness
            .player
            .catalog
            .keep_recognition(recognised, Some(&heard_as_slow_water()), Agreement::Agrees)
            .expect("a recognition");

        let wanted = desktop.prints_wanted(0, 10).expect("wanted");
        let told = Catalog::print(&documents, wanted[0]).expect("a read");
        let elsewhere = Catalog::print(
            &documents,
            WholeFile {
                packets: file.packets ^ 1,
                ..file
            },
        )
        .expect("a read");
        let given = told.clone().expect("a print to give");

        let taken = desktop.take_shared_print(wanted[0], &given).expect("taken");

        let (_, landed) = desktop
            .study_of(&at, None)
            .expect("a read")
            .expect("a study");

        assert_eq!(wanted, vec![file]);
        assert_eq!(
            printed_only.map(|print| (print.print, print.recognition)),
            Some((a_print(), None))
        );
        assert_eq!(given.print, a_print());
        assert_eq!(
            given.recognition,
            Some(SharedRecognition::Heard(SharedHeard {
                recording: Mbid::new(SLOW_WATER).expect("an mbid"),
                score: 96,
                title: "Slow Water".to_owned(),
                artist: Some("Example Band".to_owned()),
            }))
        );
        assert_eq!(elsewhere, None);
        assert!(taken);
        assert_eq!(landed.print, Some(a_print()));
        assert_eq!(landed.heard_as, Some(heard_as_slow_water()));
        assert!(landed.recognised.is_some());
        assert!(desktop.prints_wanted(0, 10).expect("wanted").is_empty());
    }

    #[test]
    fn a_print_alone_leaves_the_recognition_owed_and_one_that_heard_nothing_lands_as_unheard() {
        let harness = Harness::new();
        let documents = documents_over(&harness);
        let id = harness.songs[0].id;

        named_as(&harness, id, "Slow Water", "Example Band");
        studied_on_the_phone(&harness, id, None);

        let file = whole_file_of(&harness, "a.wav");

        let printed = Catalog::take_print(
            &documents,
            file,
            &SharedPrint {
                print: a_print(),
                recognition: None,
            },
        )
        .expect("taken");
        let owed = heard_on_the_phone(&harness, id);
        let still_wanted = Catalog::prints_wanted(&documents, 0, 10).expect("wanted");
        let heard_nothing = Catalog::take_print(
            &documents,
            file,
            &SharedPrint {
                print: a_print(),
                recognition: Some(SharedRecognition::Unheard),
            },
        )
        .expect("taken");
        let settled = heard_on_the_phone(&harness, id);

        assert!(printed);
        assert_eq!(owed.print.as_deref(), Some(a_print().encoded()));
        assert!(!owed.recognised);
        assert_eq!(still_wanted, vec![file]);
        assert!(heard_nothing);
        assert_eq!(settled.heard_as, None);
        assert_eq!(settled.agreement.as_deref(), Some("unheard"));
        assert!(settled.recognised);
        assert!(
            Catalog::prints_wanted(&documents, 0, 10)
                .expect("wanted")
                .is_empty()
        );
        assert_eq!(
            Catalog::print(&documents, file)
                .expect("a read")
                .and_then(|print| print.recognition),
            Some(SharedRecognition::Unheard)
        );
    }

    #[test]
    fn a_print_kept_beside_a_study_is_forgotten_when_its_file_changes() {
        let harness = Harness::new();
        let documents = documents_over(&harness);
        let id = harness.songs[0].id;

        studied_on_the_phone(&harness, id, Some(a_print()));
        harness
            .player
            .catalog
            .keep_recognition(id, Some(&heard_as_slow_water()), Agreement::Agrees)
            .expect("a recognition");

        let file = whole_file_of(&harness, "a.wav");

        let before = Catalog::print(&documents, file).expect("a read");

        change(
            &harness,
            "UPDATE documents SET size = 99, modified = 99 WHERE id = ?1",
            id,
        );

        let after = heard_on_the_phone(&harness, id);

        assert!(before.is_some());
        assert_eq!(after.print, None);
        assert_eq!(after.heard_as, None);
        assert!(!after.recognised);
        assert_eq!(Catalog::print(&documents, file).expect("a read"), None);
    }
}
