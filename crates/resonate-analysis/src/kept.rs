use std::{
    fs::{self, File},
    io::{self, Write as _},
    path::{Path, PathBuf},
    process,
    sync::atomic::{AtomicU64, Ordering},
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use resonate_codec::Codec;
use resonate_core::{
    Chromaprint, Energy, Feel, FrameSpan, MediaLocation, MusicalKey, SampleFormat, SampleRate,
    Tempo, Tonality,
    writer::{self, Held, Writer as Holding},
};

use crate::{
    Analysis, BandPeaks, Coding, Envelope, Examined, Levels, Loudness, Spectrogram, Spectrum,
    Steps, Stereo, Study, Tell,
    envelope::ENVELOPE_LANES,
    spectrogram::SPECTROGRAM_ROWS,
    verdict::{JUDGED_UNDER, Weighed, judged},
};

const MAGIC: &[u8; 4] = b"RSAN";

const WRITTEN_AS: u8 = 8;

const KEPT_AS: &str = "analysis";

const STAGED_AS: &str = "staged";

pub const KEPT_BYTES_AT_MOST: u64 = 256 * 1024 * 1024;

const FNV_OFFSET_BASIS: u64 = 0xcbf2_9ce4_8422_2325;

const FNV_PRIME: u64 = 0x0000_0100_0000_01b3;

const NO_FILE_STANDS: u64 = u64::MAX;

static STAGED: AtomicU64 = AtomicU64::new(0);

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Key(PathBuf);

pub struct KeptAnalyses {
    dir: PathBuf,
    at_most: u64,
}

impl KeptAnalyses {
    pub fn at(dir: PathBuf) -> Self {
        Self {
            dir,
            at_most: KEPT_BYTES_AT_MOST,
        }
    }

    pub fn holding_at_most(self, at_most: u64) -> Self {
        Self {
            dir: self.dir,
            at_most,
        }
    }

    pub fn key_of(&self, location: &MediaLocation, span: Option<FrameSpan>) -> Option<Key> {
        let file = location.as_path()?;
        let (length, modified) = match fs::metadata(file) {
            Ok(held) => (held.len(), nanos_since_the_epoch(held.modified().ok()?)),

            Err(error) if error.kind() == io::ErrorKind::NotFound => {
                (NO_FILE_STANDS, NO_FILE_STANDS)
            }

            Err(_) => return None,
        };
        let mut hash = FNV_OFFSET_BASIS;

        let mut take = |bytes: &[u8]| {
            for byte in bytes {
                hash ^= u64::from(*byte);
                hash = hash.wrapping_mul(FNV_PRIME);
            }
        };

        take(file.as_os_str().as_encoded_bytes());
        take(&span.map_or(0, |span| span.start().get()).to_le_bytes());
        take(
            &span
                .and_then(FrameSpan::frames)
                .map_or(u64::MAX, |frames| frames.get())
                .to_le_bytes(),
        );
        take(&length.to_le_bytes());
        take(&modified.to_le_bytes());
        Some(Key(self.dir.join(format!("{hash:016x}.{KEPT_AS}"))))
    }

    pub fn recalled(&self, key: &Key) -> Option<Analysis> {
        let path = &key.0;
        let bytes = fs::read(path).ok()?;
        let recalled = read(&bytes);

        match &recalled {
            Some(_) => {
                if let Ok(file) = File::options().append(true).open(path) {
                    let _ = file.set_modified(SystemTime::now());
                }
            }

            None if written_by_another_version(&bytes) => {
                tracing::debug!(path = %path.display(), "a kept analysis was written by another version");
            }

            None => {
                tracing::debug!(path = %path.display(), "a kept analysis could not be read back");

                let _ = fs::remove_file(path);
            }
        }
        recalled
    }

    pub fn keep(&self, key: &Key, analysis: &Analysis) {
        if let Err(error) = self.written(&key.0, &written(analysis)) {
            tracing::debug!(%error, path = %key.0.display(), "an analysis could not be kept");
            return;
        }

        self.trim();
    }

    fn written(&self, path: &Path, bytes: &[u8]) -> io::Result<()> {
        fs::create_dir_all(&self.dir)?;

        let staged = self.dir.join(format!(
            "{}-{}.{STAGED_AS}",
            process::id(),
            STAGED.fetch_add(1, Ordering::Relaxed)
        ));
        let landed = Held::made(&staged).and_then(|held| {
            let mut file = held.file();

            file.write_all(bytes)?;
            file.sync_all()?;
            fs::rename(&staged, path)
        });

        if landed.is_err() {
            let _ = fs::remove_file(&staged);
        }
        landed
    }

    fn trim(&self) {
        let Ok(entries) = fs::read_dir(&self.dir) else {
            return;
        };
        let mut kept: Vec<(SystemTime, u64, PathBuf)> = Vec::new();
        let mut staged_by_the_living = 0;

        for entry in entries.filter_map(Result::ok) {
            let path = entry.path();
            let Ok(held) = entry.metadata() else {
                continue;
            };
            if path.extension().is_some_and(|kind| kind == STAGED_AS) {
                match stamp_of_staged(&path) {
                    Some(stamp) if writer::writer_of(&path, stamp) == Holding::Gone => {
                        let _ = fs::remove_file(&path);
                    }

                    _ => staged_by_the_living += held.len(),
                }
            } else if path.extension().is_some_and(|kind| kind == KEPT_AS)
                && let Ok(modified) = held.modified()
            {
                kept.push((modified, held.len(), path));
            }
        }

        let mut total: u64 =
            kept.iter().map(|(_, size, _)| size).sum::<u64>() + staged_by_the_living;

        kept.sort_by_key(|(modified, ..)| *modified);

        for (_, size, path) in kept {
            if total <= self.at_most {
                break;
            }

            if fs::remove_file(&path).is_ok() {
                total = total.saturating_sub(size);
            }
        }
    }
}

fn written_by_another_version(bytes: &[u8]) -> bool {
    let mut reader = Reader(bytes);

    if reader.taken(MAGIC.len()) != Some(MAGIC.as_slice()) {
        return false;
    }
    match reader.u8() {
        Some(WRITTEN_AS) => reader.u32().is_some_and(|judged| judged != JUDGED_UNDER),
        Some(_) => true,
        None => false,
    }
}

fn stamp_of_staged(path: &Path) -> Option<u32> {
    path.file_stem()?.to_str()?.split_once('-')?.0.parse().ok()
}

fn nanos_since_the_epoch(at: SystemTime) -> u64 {
    at.duration_since(UNIX_EPOCH).map_or(0, |since| {
        u64::try_from(since.as_nanos()).unwrap_or(u64::MAX)
    })
}

struct Writer(Vec<u8>);

impl Writer {
    fn u8(&mut self, value: u8) {
        self.0.push(value);
    }

    fn u32(&mut self, value: u32) {
        self.0.extend_from_slice(&value.to_le_bytes());
    }

    fn u64(&mut self, value: u64) {
        self.0.extend_from_slice(&value.to_le_bytes());
    }

    fn f32(&mut self, value: f32) {
        self.0.extend_from_slice(&value.to_le_bytes());
    }

    fn maybe<T>(&mut self, value: Option<T>, then: impl FnOnce(&mut Self, T)) {
        match value {
            Some(value) => {
                self.u8(1);
                then(self, value);
            }

            None => self.u8(0),
        }
    }

    fn duration(&mut self, value: Duration) {
        self.u64(u64::try_from(value.as_nanos()).unwrap_or(u64::MAX));
    }

    fn bytes(&mut self, value: &[u8]) {
        self.u32(u32::try_from(value.len()).unwrap_or(u32::MAX));
        self.0.extend_from_slice(value);
    }

    fn levels(&mut self, values: &[f32]) {
        self.u32(u32::try_from(values.len()).unwrap_or(u32::MAX));

        for value in values {
            self.f32(*value);
        }
    }
}

struct Reader<'a>(&'a [u8]);

impl<'a> Reader<'a> {
    fn taken(&mut self, count: usize) -> Option<&'a [u8]> {
        let (taken, rest) = self.0.split_at_checked(count)?;

        self.0 = rest;
        Some(taken)
    }

    fn u8(&mut self) -> Option<u8> {
        self.taken(1)?.first().copied()
    }

    fn u32(&mut self) -> Option<u32> {
        Some(u32::from_le_bytes(self.taken(4)?.try_into().ok()?))
    }

    fn u64(&mut self) -> Option<u64> {
        Some(u64::from_le_bytes(self.taken(8)?.try_into().ok()?))
    }

    fn f32(&mut self) -> Option<f32> {
        Some(f32::from_le_bytes(self.taken(4)?.try_into().ok()?))
    }

    fn maybe<T>(&mut self, then: impl FnOnce(&mut Self) -> Option<T>) -> Option<Option<T>> {
        match self.u8()? {
            0 => Some(None),
            1 => then(self).map(Some),
            _ => None,
        }
    }

    fn duration(&mut self) -> Option<Duration> {
        self.u64().map(Duration::from_nanos)
    }

    fn bytes(&mut self) -> Option<&'a [u8]> {
        let count = usize::try_from(self.u32()?).ok()?;
        self.taken(count)
    }

    fn levels(&mut self) -> Option<Vec<f32>> {
        let count = usize::try_from(self.u32()?).ok()?;

        if count.checked_mul(4)? > self.0.len() {
            return None;
        }
        (0..count).map(|_| self.f32()).collect()
    }
}

fn written(analysis: &Analysis) -> Vec<u8> {
    let mut writer = Writer(Vec::new());

    writer.0.extend_from_slice(MAGIC);
    writer.u8(WRITTEN_AS);
    writer.u32(JUDGED_UNDER);

    let study = &analysis.study;
    let examined = &study.examined;

    writer.bytes(examined.codec.as_str().as_bytes());
    writer.u32(examined.rate.hz());
    writer.u8(examined.channels);
    writer.u8(format_code(examined.format));
    writer.maybe(examined.declared_bits, Writer::u8);
    writer.duration(examined.length);

    let levels = &study.levels;

    writer.f32(levels.peak);
    writer.f32(levels.rms);
    writer.f32(levels.dc);
    writer.u64(levels.clipped);
    writer.u64(levels.clipped_runs);
    writer.maybe(levels.bits_in_use, Writer::u8);
    writer.maybe(levels.stereo, |writer, stereo| {
        writer.u8(u8::from(stereo.identical));
        writer.maybe(stereo.correlation, Writer::f32);
    });

    let loudness = &study.loudness;

    writer.maybe(loudness.integrated, Writer::f32);
    writer.maybe(loudness.range, Writer::f32);
    writer.maybe(loudness.momentary_max, Writer::f32);
    writer.maybe(loudness.short_term_max, Writer::f32);
    writer.maybe(loudness.dynamic_range, Writer::u8);
    writer.f32(loudness.true_peak);

    let spectrum = &study.spectrum;

    writer.f32(spectrum.bin_hz());
    writer.levels(spectrum.levels());
    writer.levels(spectrum.typical());
    writer.duration(spectrum.heard());
    writer.u8(u8::try_from(study.steps.len()).unwrap_or(u8::MAX));

    for steps in study.steps.iter().take(usize::from(u8::MAX)) {
        writer.bytes(steps.coding.as_str().as_bytes());
        writer.bytes(steps.tell.as_str().as_bytes());
        writer.u32(steps.rate);
        writer.f32(steps.lattice);
        writer.f32(steps.control);
        writer.u64(steps.coefficients);
    }

    writer.maybe(study.print.as_ref(), |writer, print| {
        writer.bytes(print.encoded().as_bytes());
        writer.duration(print.length());
    });
    writer.bytes(&study.band_peaks.to_bytes());

    let feel = &study.feel;

    writer.maybe(feel.tempo, |writer, tempo| writer.f32(tempo.bpm()));
    writer.maybe(feel.key, |writer, heard| {
        writer.u8(heard.key.code());
        writer.f32(heard.confidence);
    });
    writer.maybe(feel.energy, |writer, energy| writer.f32(energy.fraction()));

    let envelope = &analysis.envelope;

    writer.u8(u8::try_from(envelope.lanes).unwrap_or(u8::MAX));
    writer.u64(envelope.frames_per_column);
    writer.u64(envelope.frames);
    writer.u32(u32::try_from(envelope.columns.len()).unwrap_or(u32::MAX));

    for column in &envelope.columns {
        for reach in column {
            writer.f32(reach.low);
            writer.f32(reach.high);
            writer.f32(reach.rms);
        }
    }

    let spectrogram = &analysis.spectrogram;

    writer.u32(u32::try_from(spectrogram.columns).unwrap_or(u32::MAX));
    writer.u32(spectrogram.nyquist_hz);
    writer.u64(spectrogram.frames_per_column);
    writer.u64(spectrogram.frames);
    writer.bytes(&spectrogram.levels);

    writer.0
}

pub(crate) fn read(bytes: &[u8]) -> Option<Analysis> {
    let mut reader = Reader(bytes);

    if reader.taken(MAGIC.len())? != MAGIC
        || reader.u8()? != WRITTEN_AS
        || reader.u32()? != JUDGED_UNDER
    {
        return None;
    }

    let named = std::str::from_utf8(reader.bytes()?).ok()?;
    let codec = Codec::ALL
        .into_iter()
        .find(|codec| codec.as_str() == named)?;
    let examined = Examined {
        codec,
        rate: SampleRate::new(reader.u32()?).ok()?,
        channels: reader.u8()?,
        format: format_of(reader.u8()?)?,
        declared_bits: reader.maybe(Reader::u8)?,
        length: reader.duration()?,
    };

    let levels = Levels {
        peak: reader.f32()?,
        rms: reader.f32()?,
        dc: reader.f32()?,
        clipped: reader.u64()?,
        clipped_runs: reader.u64()?,
        bits_in_use: reader.maybe(Reader::u8)?,
        stereo: reader.maybe(|reader| {
            Some(Stereo {
                identical: reader.u8()? != 0,
                correlation: reader.maybe(Reader::f32)?,
            })
        })?,
    };

    let loudness = Loudness {
        integrated: reader.maybe(Reader::f32)?,
        range: reader.maybe(Reader::f32)?,
        momentary_max: reader.maybe(Reader::f32)?,
        short_term_max: reader.maybe(Reader::f32)?,
        dynamic_range: reader.maybe(Reader::u8)?,
        true_peak: reader.f32()?,
    };

    let bin_hz = reader.f32()?;
    let spectrum_levels = reader.levels()?;
    let typical = reader.levels()?;

    let spectrum = Spectrum::new(bin_hz, spectrum_levels, reader.duration()?).with_typical(typical);
    let weighed = reader.u8()?;
    let steps = (0..weighed)
        .map(|_| {
            let named = std::str::from_utf8(reader.bytes()?).ok()?;
            let coding = Coding::ALL
                .into_iter()
                .find(|coding| coding.as_str() == named)?;
            let told = std::str::from_utf8(reader.bytes()?).ok()?;
            Some(Steps {
                coding,
                tell: Tell::ALL.into_iter().find(|tell| tell.as_str() == told)?,
                rate: reader.u32()?,
                lattice: reader.f32()?,
                control: reader.f32()?,
                coefficients: reader.u64()?,
            })
        })
        .collect::<Option<Vec<_>>>()?;
    let reaches_hz = spectrum.nyquist_hz();

    if !reaches_hz.is_finite() || reaches_hz > examined.rate.hz() as f32 {
        return None;
    }

    let print = reader.maybe(|reader| {
        let encoded = std::str::from_utf8(reader.bytes()?).ok()?.to_owned();
        Chromaprint::new(&encoded, reader.duration()?).ok()
    })?;
    let band_peaks = BandPeaks::from_bytes(reader.bytes()?)?;
    let feel = Feel {
        tempo: reader.maybe(|reader| Tempo::from_bpm(reader.f32()?))?,
        key: reader.maybe(|reader| {
            Some(Tonality {
                key: MusicalKey::from_code(reader.u8()?)?,
                confidence: reader.f32()?,
            })
        })?,
        energy: reader.maybe(|reader| Energy::from_fraction(reader.f32()?))?,
    };

    let lanes = usize::from(reader.u8()?);
    let frames_per_column = reader.u64()?;
    let frames = reader.u64()?;

    if !(1..=ENVELOPE_LANES).contains(&lanes) || (frames_per_column == 0 && frames > 0) {
        return None;
    }

    let count = usize::try_from(reader.u32()?).ok()?;

    if count.checked_mul(ENVELOPE_LANES * 12)? > reader.0.len() {
        return None;
    }

    let mut columns = Vec::with_capacity(count);

    for _ in 0..count {
        let mut column = [crate::Reach::default(); ENVELOPE_LANES];

        for reach in &mut column {
            *reach = crate::Reach {
                low: reader.f32()?,
                high: reader.f32()?,
                rms: reader.f32()?,
            };
        }

        columns.push(column);
    }

    let envelope = Envelope {
        lanes,
        frames_per_column,
        frames,
        columns,
    };

    let spectrogram_columns = usize::try_from(reader.u32()?).ok()?;
    let nyquist_hz = reader.u32()?;
    let spectrogram_frames_per_column = reader.u64()?;
    let spectrogram_frames = reader.u64()?;
    let spectrogram_levels = reader.bytes()?.to_vec();

    if spectrogram_levels.len() != spectrogram_columns.checked_mul(SPECTROGRAM_ROWS)? {
        return None;
    }

    let spectrogram = Spectrogram {
        columns: spectrogram_columns,
        levels: spectrogram_levels,
        nyquist_hz,
        frames_per_column: spectrogram_frames_per_column,
        frames: spectrogram_frames,
    };

    if !reader.0.is_empty() {
        return None;
    }

    let judgement = judged(Weighed {
        codec,
        rate: examined.rate.hz(),
        declared_bits: examined.declared_bits,
        float: examined.format.is_float(),
        spectrum: &spectrum,
        levels: &levels,
        steps: &steps,
    });

    Some(Analysis {
        study: Study {
            examined,
            levels,
            loudness,
            spectrum,
            steps,
            judgement,
            print,
            band_peaks,
            feel,
        },
        envelope,
        spectrogram,
    })
}

const fn format_code(format: SampleFormat) -> u8 {
    match format {
        SampleFormat::S16 => 16,
        SampleFormat::S24 => 24,
        SampleFormat::S32 => 32,
        SampleFormat::F32 => 0xf3,
    }
}

fn format_of(code: u8) -> Option<SampleFormat> {
    SampleFormat::ALL
        .into_iter()
        .find(|format| format_code(*format) == code)
}

#[cfg(test)]
mod tests {
    use std::{env, sync::atomic::AtomicU32};

    use super::*;

    static NEXT: AtomicU32 = AtomicU32::new(0);

    struct Folder(PathBuf);

    impl Folder {
        fn new() -> Self {
            let root = env::temp_dir().join(format!(
                "resonate-kept-{}-{}",
                process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));

            fs::create_dir_all(&root).expect("a scratch folder");
            Self(root)
        }
    }

    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn analysed() -> Analysis {
        let spectrum = Spectrum::new(10.0, vec![-20.0, -40.5, -160.0], Duration::from_secs(9))
            .with_typical(vec![-30.0, -50.0]);
        let levels = Levels {
            peak: 0.9,
            rms: 0.2,
            dc: 0.001,
            clipped: 3,
            clipped_runs: 1,
            bits_in_use: Some(16),
            stereo: Some(Stereo {
                identical: false,
                correlation: Some(0.8),
            }),
        };
        let examined = Examined {
            codec: Codec::Flac,
            rate: SampleRate::HZ_44100,
            channels: 2,
            format: SampleFormat::S16,
            declared_bits: Some(16),
            length: Duration::from_millis(12_345),
        };
        let steps = vec![
            Steps {
                coding: Coding::Aac,
                tell: Tell::QuantiserSteps,
                rate: 44_100,
                lattice: 0.42,
                control: 0.01,
                coefficients: 1_500_000,
            },
            Steps {
                coding: Coding::Opus,
                tell: Tell::IntensityStereo,
                rate: 48_000,
                lattice: 0.002,
                control: 0.001,
                coefficients: 900_000,
            },
        ];
        Analysis {
            study: Study {
                judgement: judged(Weighed {
                    codec: examined.codec,
                    rate: examined.rate.hz(),
                    declared_bits: examined.declared_bits,
                    float: false,
                    spectrum: &spectrum,
                    levels: &levels,
                    steps: &steps,
                }),
                examined,
                levels,
                loudness: Loudness {
                    integrated: Some(-14.2),
                    range: None,
                    momentary_max: Some(-9.0),
                    short_term_max: None,
                    dynamic_range: Some(8),
                    true_peak: 0.95,
                },
                spectrum,
                steps,
                print: Chromaprint::new("AQAA", Duration::from_secs(12)).ok(),
                band_peaks: BandPeaks::at_once((0..29).map(|band| f64::from(band + 1) / 40.0)),
                feel: Feel {
                    tempo: Tempo::from_bpm(127.5),
                    key: MusicalKey::parse("F#m").map(|key| Tonality {
                        key,
                        confidence: 0.81,
                    }),
                    energy: Energy::from_fraction(0.66),
                },
            },
            envelope: Envelope {
                lanes: 2,
                frames_per_column: 64,
                frames: 128,
                columns: vec![
                    [crate::Reach {
                        low: -0.5,
                        high: 0.5,
                        rms: 0.3,
                    }; ENVELOPE_LANES],
                ],
            },
            spectrogram: Spectrogram {
                columns: 1,
                levels: vec![7; SPECTROGRAM_ROWS],
                nyquist_hz: 22_050,
                frames_per_column: 128,
                frames: 128,
            },
        }
    }

    fn recalled_at(
        kept: &KeptAnalyses,
        location: &MediaLocation,
        span: Option<FrameSpan>,
    ) -> Option<Analysis> {
        kept.recalled(&kept.key_of(location, span)?)
    }

    fn keep_at(kept: &KeptAnalyses, location: &MediaLocation, span: Option<FrameSpan>) {
        kept.keep(&kept.key_of(location, span).expect("a key"), &analysed());
    }

    #[test]
    fn an_analysis_reads_back_as_it_was_written_and_a_truncated_one_does_not() {
        let analysis = analysed();
        let bytes = written(&analysis);

        assert_eq!(read(&bytes), Some(analysis));
        assert_eq!(read(&bytes[..bytes.len() - 1]), None);
        assert_eq!(read(b"RSAN\x01"), None);
    }

    #[test]
    fn a_spectrum_reaching_past_its_rate_or_to_no_number_is_not_read_back() {
        let analysis = analysed();
        let bin_hz_at = written(&analysis)
            .windows(4)
            .position(|window| window == analysis.study.spectrum.bin_hz().to_le_bytes())
            .expect("the bin width is written");

        for bin_hz in [f32::MAX, f32::INFINITY, f32::NAN] {
            let mut bytes = written(&analysis);

            bytes[bin_hz_at..bin_hz_at + 4].copy_from_slice(&bin_hz.to_le_bytes());

            assert_eq!(read(&bytes), None);
        }
    }

    #[test]
    fn an_analysis_taken_under_another_heuristic_is_not_read_back() {
        let mut bytes = written(&analysed());
        let stamped_at = MAGIC.len() + 1;

        bytes[stamped_at..stamped_at + 4].copy_from_slice(&(JUDGED_UNDER - 1).to_le_bytes());

        assert_eq!(read(&bytes), None);
    }

    #[test]
    fn a_kept_envelope_whose_shape_could_not_have_been_drawn_is_not_read_back() {
        let mut too_many_lanes = analysed();

        too_many_lanes.envelope.lanes = ENVELOPE_LANES + 1;

        let mut no_lanes = analysed();

        no_lanes.envelope.lanes = 0;

        let mut columns_of_nothing = analysed();

        columns_of_nothing.envelope.frames_per_column = 0;

        assert_eq!(read(&written(&too_many_lanes)), None);
        assert_eq!(read(&written(&no_lanes)), None);
        assert_eq!(read(&written(&columns_of_nothing)), None);
        assert!(columns_of_nothing.envelope.condensed(0, 16).is_empty());
        assert!(
            too_many_lanes
                .envelope
                .condensed(ENVELOPE_LANES, 16)
                .is_empty()
        );
    }

    #[test]
    fn an_analysis_is_kept_against_the_file_as_it_stands_and_forgotten_once_it_changes() {
        let folder = Folder::new();
        let file = folder.0.join("track.wav");

        fs::write(&file, b"audio").expect("a file");

        let location = MediaLocation::local(&file);
        let kept = KeptAnalyses::at(folder.0.join("kept"));

        assert_eq!(recalled_at(&kept, &location, None), None);

        keep_at(&kept, &location, None);

        assert_eq!(recalled_at(&kept, &location, None), Some(analysed()));

        let span = FrameSpan::starting(resonate_core::Frames(10));

        assert_eq!(recalled_at(&kept, &location, Some(span)), None);

        fs::write(&file, b"other audio").expect("a changed file");

        assert_eq!(recalled_at(&kept, &location, None), None);
    }

    #[test]
    fn a_file_changed_while_it_was_decoded_is_not_kept_under_the_key_it_has_now() {
        let folder = Folder::new();
        let file = folder.0.join("track.wav");

        fs::write(&file, b"audio").expect("a file");

        let location = MediaLocation::local(&file);
        let kept = KeptAnalyses::at(folder.0.join("kept"));

        let before_the_decode = kept.key_of(&location, None).expect("a key");

        fs::write(&file, b"other audio").expect("a file changed mid-decode");

        kept.keep(&before_the_decode, &analysed());

        assert_eq!(recalled_at(&kept, &location, None), None);
        assert_eq!(kept.recalled(&before_the_decode), Some(analysed()));
    }

    #[test]
    fn another_versions_entry_is_passed_over_and_left_and_this_versions_corrupt_one_is_removed() {
        let folder = Folder::new();
        let file = folder.0.join("track.wav");

        fs::write(&file, b"audio").expect("a file");

        let location = MediaLocation::local(&file);
        let kept = KeptAnalyses::at(folder.0.join("kept"));

        keep_at(&kept, &location, None);

        let key = kept.key_of(&location, None).expect("a key");
        let written = fs::read(&key.0).expect("the entry");
        let judged_at = MAGIC.len() + 1;

        let mut another_heuristic = written.clone();

        another_heuristic[judged_at..judged_at + 4]
            .copy_from_slice(&(JUDGED_UNDER + 1).to_le_bytes());

        let mut another_layout = written.clone();

        another_layout[MAGIC.len()] = WRITTEN_AS + 1;

        for another in [another_heuristic, another_layout] {
            fs::write(&key.0, &another).expect("another version's entry");

            assert_eq!(kept.recalled(&key), None);
            assert_eq!(fs::read(&key.0).expect("it is left"), another);
        }

        fs::write(&key.0, &written[..written.len() - 1]).expect("a corrupt entry");

        assert_eq!(kept.recalled(&key), None);
        assert!(!key.0.exists(), "a corrupt entry of this version was left");

        fs::write(&key.0, b"RS").expect("a cut header");

        assert_eq!(kept.recalled(&key), None);
        assert!(!key.0.exists(), "a cut header was left");
    }

    #[test]
    fn an_analysis_of_a_file_that_is_gone_is_kept_under_the_path_alone() {
        let folder = Folder::new();
        let location = MediaLocation::local(folder.0.join("vaulted.wav"));
        let kept = KeptAnalyses::at(folder.0.join("kept"));

        assert_eq!(recalled_at(&kept, &location, None), None);

        keep_at(&kept, &location, None);

        assert_eq!(recalled_at(&kept, &location, None), Some(analysed()));
        assert_eq!(
            recalled_at(
                &kept,
                &MediaLocation::local(folder.0.join("another.wav")),
                None
            ),
            None
        );

        fs::write(folder.0.join("vaulted.wav"), b"audio").expect("a file arrives at the path");

        assert_eq!(
            recalled_at(&kept, &location, None),
            None,
            "a file at the path read the analysis of the one that was gone"
        );
    }

    #[test]
    fn what_is_kept_is_trimmed_to_its_bound_the_least_lately_used_first() {
        let folder = Folder::new();
        let kept = KeptAnalyses::at(folder.0.join("kept")).holding_at_most(1);
        let file = folder.0.join("track.wav");

        fs::write(&file, b"audio").expect("a file");

        let location = MediaLocation::local(&file);

        keep_at(&kept, &location, None);

        assert_eq!(recalled_at(&kept, &location, None), None);
    }

    #[test]
    fn what_a_dead_writer_staged_is_swept_and_a_living_ones_is_counted_and_left() {
        const NEVER_A_PROCESS: u32 = 999_999_999;

        let folder = Folder::new();
        let dir = folder.0.join("kept");

        fs::create_dir_all(&dir).expect("a folder");

        let dead = dir.join(format!("{NEVER_A_PROCESS}-0.{STAGED_AS}"));
        let living = dir.join(format!("{}-999.{STAGED_AS}", process::id()));

        fs::write(&dead, b"half").expect("a file");

        let aged = SystemTime::now() - writer::UNHELD_AND_UNTOUCHED_FOR * 2;

        File::options()
            .write(true)
            .open(&dead)
            .and_then(|file| file.set_modified(aged))
            .expect("an aged file");
        fs::write(&living, [0; 64]).expect("a file");

        let kept = KeptAnalyses::at(dir).holding_at_most(64);
        let file = folder.0.join("track.wav");

        fs::write(&file, b"audio").expect("a file");

        let location = MediaLocation::local(&file);

        keep_at(&kept, &location, None);

        assert!(!dead.exists(), "what a dead writer staged was left");
        assert!(living.exists(), "what a living writer staged was taken");
        assert_eq!(
            recalled_at(&kept, &location, None),
            None,
            "what a living writer staged was not counted against the bound"
        );
    }
}
