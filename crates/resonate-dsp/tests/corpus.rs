use std::{
    collections::BTreeMap,
    env,
    f64::consts::PI,
    fs,
    io::Read,
    ops::Range,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::atomic::{AtomicUsize, Ordering},
    thread,
};

use parking_lot::Mutex;
use resonate_core::{
    ChannelCount, ChannelLayout, Encoder, SampleFormat, SampleRate, StreamSpec, eq::Frequency,
};
use resonate_dsp::{Processor, Restoration, Restore, RestoreConfig, Tuning};
use rustfft::{FftPlanner, num_complex::Complex};

const CORPUS: &str = "RESONATE_DSP_RESTORATION_CORPUS";
const MANIFEST: &str = "corpus.tsv";
const BLOCK: usize = 1_024;
const WORKERS_AT_MOST: usize = 12;
const ALIGNED_OVER: usize = 1 << 16;
const ALIGNED_FROM_SECONDS: f64 = 1.0;
const FURTHEST_LAG: usize = 4_096;
const LONG_WINDOW: usize = 2_048;
const WALL_BAND_BINS: usize = 5;
const REFERENCE_HZ: Range<f64> = 2_000.0..10_000.0;
const HIGHEST_NYQUISTS: f64 = 0.97;
const HEARD_WITHIN_DB_OF_THE_REFERENCE: f64 = 70.0;
const CUT_DEEPER_THAN_DB: f64 = 20.0;
const CELL: usize = 128;
const CELL_HOP: usize = 32;
const CELL_BAND_HZ: f64 = 1_000.0;
const HOLES_FROM_HZ: f64 = 4_000.0;
const HOLES_UNDER_THE_WALL_HZ: f64 = 1_500.0;
const NEIGHBOUR_CELLS: usize = 64;
const NEIGHBOURS_EVERY: usize = 4;
const HOLE_DEEPER_THAN_DB: f64 = 20.0;
const ORIGINAL_HELD_WITHIN_DB: f64 = 6.0;
const ENCODE_USUALLY_WITHIN_DB: f64 = 10.0;
const HEARD_WITHIN_DB_OF_THE_LOUDEST_BAND: f64 = 40.0;
const KEPT_WITHIN_DB: f64 = 6.0;
const FILLED_WITHIN_DB_OF_THE_BAND: f64 = 30.0;
const UNDER_A_SIXTEEN_BIT_STEPS_OWN_NOISE_DB: f64 = -90.0;
const LOUDLY_WITHIN_DB_OF_WHAT_WAS_KEPT: f64 = 10.0;
const FURTHEST_COUNTED_DB: f64 = 30.0;
const LOCKED_AFTER_SECONDS: f64 = 2.0;
const SETTLING_SECONDS: f64 = 0.5;
const WALL_WITHIN_HZ: f64 = 300.0;
const EXTENSION_FROM_HZ: f64 = 300.0;
const EXTENSION_TO_HZ: f64 = 2_000.0;
const EXTENSION_UNDER_NYQUISTS: f64 = 0.95;
const CUT_IN_MOST_OF_THE_CORPUS: f64 = 0.5;
const FOUND_WHERE_CUT_AT_LEAST: f64 = 0.75;
const EXTENSION_UNDER_THE_ORIGINAL_DB: f64 = 0.0;
const LOSSLESS_WALLS_AT_MOST: f64 = 0.25;
const LOSSLESS_CELLS_FILLED_AT_MOST: f64 = 0.003;
const FILLED_LOUDLY_WHERE_KEPT_AT_MOST: f64 = 0.1;
const LOSSLESS_FILLS_A_MINUTE_IN_MOST_AT_MOST: f64 = 800.0;
const SILENT: f64 = 1e-30;
const LAME_LOOKED_WITHIN: usize = 4_096;
const XING_NOTES: [&[u8; 4]; 2] = [b"Xing", b"Info"];
const XING_FLAGS_AT: usize = 7;
const XING_NOTE_BYTES: usize = 8;
const XING_FIELDS: [(u8, usize); 4] = [(0b0001, 4), (0b0010, 4), (0b0100, 100), (0b1000, 4)];
const LAME_ENCODERS: [&[u8]; 2] = [b"LAME", b"L3.99"];
const LAME_LOWPASS_AT: usize = 10;

#[derive(Clone)]
struct Entry {
    original: PathBuf,
    encoded: PathBuf,
    tuning: Tuning,
    encoding: String,
    rate: u32,
    declared: Option<Frequency>,
}

#[derive(Clone, Copy, Default)]
struct Holes {
    cut: usize,
    cut_and_filled: usize,
    filled: usize,
    filled_where_kept: usize,
    filled_loudly_where_kept: usize,
    cells: usize,
    bettered_db: f64,
}

impl Holes {
    fn add(&mut self, other: Self) {
        self.cut += other.cut;
        self.cut_and_filled += other.cut_and_filled;
        self.filled += other.filled;
        self.filled_where_kept += other.filled_where_kept;
        self.filled_loudly_where_kept += other.filled_loudly_where_kept;
        self.cells += other.cells;
        self.bettered_db += other.bettered_db;
    }
}

#[derive(Clone, Copy)]
struct Walls {
    cut: Option<f64>,
    found: Option<f64>,
    declared: Option<f64>,
    timeline: Timeline,
    extended_against_the_original_db: Option<f64>,
    added_where_kept_db: Option<f64>,
}

#[derive(Clone, Copy, Default)]
struct Timeline {
    first_found_at: Option<f64>,
    moves_toward: usize,
    moves_away: usize,
    seconds_under: f64,
    seconds_over: f64,
    seconds: f64,
}

fn timeline(walls: &[(f64, Option<f64>)], cut: Option<f64>) -> Timeline {
    let mut read = Timeline {
        first_found_at: walls
            .iter()
            .find(|(_, wall)| wall.is_some())
            .map(|(at, _)| *at),
        ..Timeline::default()
    };

    for pair in walls.windows(2) {
        let [(was_at, was), (at, now)] = [pair[0], pair[1]];

        let lasted = at - was_at;

        if at >= LOCKED_AFTER_SECONDS
            && let (Some(was), Some(now)) = (was, now)
            && was != now
        {
            match cut {
                Some(cut) if (now - cut).abs() < (was - cut).abs() => read.moves_toward += 1,
                _ => read.moves_away += 1,
            }
        }

        if at < SETTLING_SECONDS {
            continue;
        }

        read.seconds += lasted;

        let Some(cut) = cut else {
            continue;
        };

        match now {
            Some(now) if now < cut - WALL_WITHIN_HZ => read.seconds_under += lasted,
            Some(now) if now <= cut + WALL_WITHIN_HZ => {}
            _ => read.seconds_over += lasted,
        }
    }
    read
}

#[derive(Clone, Copy)]
struct Reading {
    walls: Walls,
    holes: Holes,
    seconds: f64,
    whole: bool,
}

fn entries(folder: &Path) -> Vec<Entry> {
    let manifest = fs::read_to_string(folder.join(MANIFEST)).expect("the corpus has a manifest");

    manifest
        .lines()
        .skip(1)
        .map(|line| {
            let fields: Vec<&str> = line.split('\t').collect();
            let [original, encoded, codec, encoder, setting, rate] = fields.as_slice() else {
                panic!("a row of the manifest names another number of fields: {line}");
            };
            let tuning = match *codec {
                "mp3" => Tuning::Mp3,
                "aac" => Tuning::Aac,
                "vorbis" => Tuning::Vorbis,
                _ => panic!("a row of the manifest names no codec restored here: {line}"),
            };
            let rate = rate
                .parse()
                .unwrap_or_else(|_| panic!("a row of the manifest names no rate: {line}"));
            let encoded = folder.join(encoded);

            let declared = declared_lowpass(&encoded, tuning, rate);

            Entry {
                original: folder.join(original),
                encoded,
                tuning,
                encoding: format!("{encoder} {setting}"),
                rate,
                declared,
            }
        })
        .collect()
}

fn lame_lowpass(path: &Path) -> Option<u8> {
    let mut head = Vec::with_capacity(LAME_LOOKED_WITHIN);

    fs::File::open(path)
        .ok()?
        .take(LAME_LOOKED_WITHIN as u64)
        .read_to_end(&mut head)
        .ok()?;

    let note = head
        .windows(4)
        .position(|named| XING_NOTES.iter().any(|note| named == note.as_slice()))?;
    let flags = *head.get(note + XING_FLAGS_AT)?;
    let fields: usize = XING_FIELDS
        .iter()
        .filter(|(flag, _)| flags & flag != 0)
        .map(|(_, bytes)| bytes)
        .sum();

    let lame = head.get(note + XING_NOTE_BYTES + fields..)?;

    LAME_ENCODERS
        .iter()
        .any(|encoder| lame.starts_with(encoder))
        .then(|| lame.get(LAME_LOWPASS_AT).copied())
        .flatten()
}

fn declared_by_ffprobe(path: &Path) -> (Vec<String>, Option<u32>) {
    let Ok(output) = Command::new("ffprobe")
        .args([
            "-v",
            "error",
            "-select_streams",
            "a:0",
            "-show_entries",
            "stream=bit_rate:stream_tags=encoder:format_tags=encoder",
            "-of",
            "default=noprint_wrappers=1",
        ])
        .arg(path)
        .stdin(Stdio::null())
        .output()
    else {
        return (Vec::new(), None);
    };
    let text = String::from_utf8_lossy(&output.stdout);
    let names = text
        .lines()
        .filter_map(|line| line.strip_prefix("TAG:encoder="))
        .map(str::to_owned)
        .collect();
    let bitrate = text
        .lines()
        .find_map(|line| line.strip_prefix("bit_rate="))
        .and_then(|bitrate| bitrate.parse().ok());
    (names, bitrate)
}

fn declared_lowpass(path: &Path, tuning: Tuning, rate: u32) -> Option<Frequency> {
    let encoder = match tuning {
        Tuning::Mp3 => Encoder::of_a_lame_tag(lame_lowpass(path)?),

        Tuning::Aac => {
            let (names, bitrate) = declared_by_ffprobe(path);
            names
                .iter()
                .find_map(|name| Encoder::of_an_mp4(name, bitrate?))
        }

        Tuning::Vorbis => {
            let (names, bitrate) = declared_by_ffprobe(path);
            Encoder::of_vorbis(names.iter().map(String::as_str), bitrate?)
        }
    }?;
    encoder.lowpass(SampleRate::new(rate).ok()?, ChannelCount::STEREO)
}

fn decoded(path: &Path, rate: u32) -> Vec<f64> {
    let output = Command::new("ffmpeg")
        .args(["-v", "error", "-nostdin", "-i"])
        .arg(path)
        .args([
            "-ac",
            "2",
            "-ar",
            &rate.to_string(),
            "-f",
            "f64le",
            "pipe:1",
        ])
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .expect("ffmpeg runs");

    assert!(output.status.success(), "ffmpeg decodes {}", path.display());
    output
        .stdout
        .as_chunks::<8>()
        .0
        .iter()
        .map(|sample| f64::from_le_bytes(*sample))
        .collect()
}

fn mono(samples: &[f64], from: usize, frames: usize) -> Vec<Complex<f64>> {
    (0..frames)
        .map(|n| {
            let at = (from + n) * 2;
            let sum = samples.get(at).copied().unwrap_or_default()
                + samples.get(at + 1).copied().unwrap_or_default();
            Complex::new(sum / 2.0, 0.0)
        })
        .collect()
}

fn lag_of(original: &[f64], encoded: &[f64], rate: u32) -> isize {
    let from = (ALIGNED_FROM_SECONDS * f64::from(rate)) as usize;
    let length = ALIGNED_OVER * 2;
    let mut planner = FftPlanner::<f64>::new();

    let forward = planner.plan_fft_forward(length);
    let inverse = planner.plan_fft_inverse(length);
    let mut taken = mono(original, from, ALIGNED_OVER);
    let mut heard = mono(encoded, from, ALIGNED_OVER);

    taken.resize(length, Complex::new(0.0, 0.0));
    heard.resize(length, Complex::new(0.0, 0.0));
    forward.process(&mut taken);
    forward.process(&mut heard);

    let mut correlated: Vec<Complex<f64>> = heard
        .iter()
        .zip(&taken)
        .map(|(heard, taken)| heard * taken.conj())
        .collect();

    inverse.process(&mut correlated);

    let at = |lag: isize| correlated[lag.rem_euclid(length as isize) as usize].re;
    let furthest = FURTHEST_LAG as isize;
    (-furthest..=furthest)
        .max_by(|one, other| at(*one).total_cmp(&at(*other)))
        .unwrap_or_default()
}

fn aligned(original: &[f64], encoded: &[f64], lag: isize) -> (Vec<f64>, Vec<f64>) {
    let (original, encoded) = if lag >= 0 {
        (
            original,
            encoded.get(lag as usize * 2..).unwrap_or_default(),
        )
    } else {
        (
            original.get(lag.unsigned_abs() * 2..).unwrap_or_default(),
            encoded,
        )
    };

    let length = original.len().min(encoded.len());
    (
        original.get(..length).unwrap_or_default().to_vec(),
        encoded.get(..length).unwrap_or_default().to_vec(),
    )
}

struct Restored {
    samples: Vec<f64>,
    walls: Vec<(f64, Option<f64>)>,
}

fn restored(tuning: Tuning, declared: Option<Frequency>, rate: u32, input: &[f64]) -> Restored {
    let mut stage = Restore::new(RestoreConfig {
        restoration: Restoration::Extend,
        tuning,
        wall: None,
        declared,
    });
    let sample_rate = SampleRate::new(rate).expect("the corpus names a rate");

    let most = stage
        .prepare(
            StreamSpec::new(sample_rate, ChannelLayout::Stereo, SampleFormat::F32),
            BLOCK,
        )
        .expect("the stage prepares");
    let mut scratch = vec![0.0; most * 2];
    let mut samples = Vec::with_capacity(input.len());
    let mut walls = Vec::new();
    let mut taken = 0;

    for block in input.chunks(BLOCK * 2) {
        let count = stage.process(block, &mut scratch);

        samples.extend_from_slice(&scratch[..count.frames_out * 2]);
        taken += count.frames_in;
        walls.push((
            taken as f64 / f64::from(rate),
            stage
                .wall()
                .map(|wall| f64::from(wall.centihertz()) / 100.0),
        ));
    }

    let mut tail = vec![0.0; stage.max_flush_frames() * 2];

    let drained = stage.flush(&mut tail);

    samples.extend_from_slice(&tail[..drained * 2]);
    Restored { samples, walls }
}

fn decibels(power: f64) -> f64 {
    10.0 * power.max(SILENT).log10()
}

fn long_term(samples: &[f64]) -> Vec<f64> {
    let frames = samples.len() / 2;
    let mut planner = FftPlanner::<f64>::new();

    let fft = planner.plan_fft_forward(LONG_WINDOW);
    let hann = hann(LONG_WINDOW);
    let mut summed = vec![0.0; LONG_WINDOW / 2 + 1];
    let mut windows = 0;
    let mut at = 0;

    while at + LONG_WINDOW <= frames {
        for channel in 0..2 {
            let mut spectrum: Vec<Complex<f64>> = (0..LONG_WINDOW)
                .map(|n| Complex::new(samples[(at + n) * 2 + channel] * hann[n], 0.0))
                .collect();

            fft.process(&mut spectrum);

            for (sum, bin) in summed.iter_mut().zip(&spectrum) {
                *sum += bin.norm_sqr();
            }

            windows += 1;
        }

        at += LONG_WINDOW / 2;
    }
    summed
        .iter()
        .map(|sum| sum / windows.max(1) as f64)
        .collect()
}

fn hann(size: usize) -> Vec<f64> {
    (0..size)
        .map(|n| 0.5 - 0.5 * (2.0 * PI * n as f64 / size as f64).cos())
        .collect()
}

fn banded(spectrum: &[f64], rate: f64) -> Vec<f64> {
    let top = (HIGHEST_NYQUISTS * rate / 2.0 / (rate / LONG_WINDOW as f64)) as usize;

    spectrum
        .get(..top)
        .unwrap_or_default()
        .as_chunks::<WALL_BAND_BINS>()
        .0
        .iter()
        .map(|band| decibels(band.iter().sum::<f64>() / WALL_BAND_BINS as f64))
        .collect()
}

fn level_between(spectrum: &[f64], rate: f64, hz: Range<f64>) -> f64 {
    let bin_hz = rate / LONG_WINDOW as f64;
    let bins = (hz.start / bin_hz) as usize..(hz.end / bin_hz) as usize;
    let count = bins.len().max(1) as f64;

    decibels(spectrum.get(bins).unwrap_or_default().iter().sum::<f64>() / count)
}

fn wall_cut(original: &[f64], encoded: &[f64], rate: f64) -> Option<f64> {
    let band_hz = WALL_BAND_BINS as f64 * rate / LONG_WINDOW as f64;
    let taken = banded(original, rate);
    let heard = banded(encoded, rate);
    let band_of = |hz: f64| (hz / band_hz) as usize;

    let reference = taken
        .get(band_of(REFERENCE_HZ.start)..band_of(REFERENCE_HZ.end))
        .unwrap_or_default()
        .iter()
        .copied()
        .fold(f64::NEG_INFINITY, f64::max);
    let faintest_heard = reference - HEARD_WITHIN_DB_OF_THE_REFERENCE;

    let audible = |band: usize| taken[band] >= faintest_heard;
    let cut = |band: usize| heard[band] - taken[band] <= -CUT_DEEPER_THAN_DB;
    let gone = |band: usize| cut(band) || heard[band] < faintest_heard;

    let highest_audible = (0..taken.len()).rev().find(|band| audible(*band))?;
    let lowest_cut = (band_of(REFERENCE_HZ.start)..=highest_audible)
        .rev()
        .take_while(|band| !audible(*band) || gone(*band))
        .filter(|band| audible(*band) && cut(*band))
        .last()?;
    Some(lowest_cut as f64 * band_hz)
}

fn cells(samples: &[f64], channel: usize, rate: f64, bands: &[Range<f64>]) -> Vec<Vec<f64>> {
    let frames = samples.len() / 2;
    let mut planner = FftPlanner::<f64>::new();

    let fft = planner.plan_fft_forward(CELL);
    let hann = hann(CELL);
    let bin_hz = rate / CELL as f64;
    let ranges: Vec<Range<usize>> = bands
        .iter()
        .map(|band| (band.start / bin_hz).round() as usize..(band.end / bin_hz).round() as usize)
        .collect();
    let mut found = Vec::new();
    let mut at = 0;

    while at + CELL <= frames {
        let mut spectrum: Vec<Complex<f64>> = (0..CELL)
            .map(|n| Complex::new(samples[(at + n) * 2 + channel] * hann[n], 0.0))
            .collect();

        fft.process(&mut spectrum);
        found.push(
            ranges
                .iter()
                .map(|range| {
                    decibels(
                        spectrum
                            .get(range.clone())
                            .unwrap_or_default()
                            .iter()
                            .map(Complex::norm_sqr)
                            .sum(),
                    )
                    .max(UNDER_A_SIXTEEN_BIT_STEPS_OWN_NOISE_DB)
                })
                .collect(),
        );
        at += CELL_HOP;
    }
    found
}

fn medians(cells: &[Vec<f64>], band: usize) -> Vec<f64> {
    (0..cells.len())
        .map(|cell| {
            let around =
                cell.saturating_sub(NEIGHBOUR_CELLS)..(cell + NEIGHBOUR_CELLS + 1).min(cells.len());
            let mut levels: Vec<f64> = cells[around]
                .iter()
                .step_by(NEIGHBOURS_EVERY)
                .map(|bands| bands[band])
                .collect();

            let middle = levels.len() / 2;

            levels.select_nth_unstable_by(middle, f64::total_cmp);
            levels[middle]
        })
        .collect()
}

fn holes(original: &[f64], encoded: &[f64], restored: &[f64], rate: f64, below_hz: f64) -> Holes {
    let bands: Vec<Range<f64>> = (0..)
        .map(|band| {
            let from = HOLES_FROM_HZ + band as f64 * CELL_BAND_HZ;
            from..from + CELL_BAND_HZ
        })
        .take_while(|band| band.end <= below_hz)
        .collect();
    let added: Vec<f64> = restored
        .iter()
        .zip(encoded)
        .map(|(restored, encoded)| restored - encoded)
        .collect();
    let mut holes = Holes::default();

    if bands.is_empty() {
        return holes;
    }

    for channel in 0..2 {
        let taken = cells(original, channel, rate, &bands);
        let heard = cells(encoded, channel, rate, &bands);
        let filled = cells(&added, channel, rate, &bands);
        let repaired = cells(restored, channel, rate, &bands);

        for band in 0..bands.len() {
            let taken_usually = medians(&taken, band);
            let heard_usually = medians(&heard, band);

            for cell in 0..taken.len() {
                let loudest = taken[cell]
                    .iter()
                    .copied()
                    .fold(f64::NEG_INFINITY, f64::max);
                let original_level = taken[cell][band];
                let encoded_level = heard[cell][band];

                let is_cut = encoded_level <= heard_usually[cell] - HOLE_DEEPER_THAN_DB
                    && original_level >= taken_usually[cell] - ORIGINAL_HELD_WITHIN_DB
                    && heard_usually[cell] >= taken_usually[cell] - ENCODE_USUALLY_WITHIN_DB
                    && original_level >= loudest - HEARD_WITHIN_DB_OF_THE_LOUDEST_BAND;
                let kept = encoded_level >= original_level - KEPT_WITHIN_DB;
                let is_filled = filled[cell][band] > UNDER_A_SIXTEEN_BIT_STEPS_OWN_NOISE_DB
                    && filled[cell][band] >= heard_usually[cell] - FILLED_WITHIN_DB_OF_THE_BAND;

                let before = (encoded_level - original_level)
                    .abs()
                    .min(FURTHEST_COUNTED_DB);
                let after = (repaired[cell][band] - original_level)
                    .abs()
                    .min(FURTHEST_COUNTED_DB);

                holes.bettered_db += before - after;
                holes.cut += usize::from(is_cut);
                holes.cut_and_filled += usize::from(is_cut && is_filled);
                holes.filled += usize::from(is_filled);
                holes.filled_where_kept += usize::from(is_filled && kept);
                holes.cells += 1;
                holes.filled_loudly_where_kept += usize::from(
                    is_filled
                        && kept
                        && filled[cell][band] >= encoded_level - LOUDLY_WITHIN_DB_OF_WHAT_WAS_KEPT,
                );
            }
        }
    }
    holes
}

fn read(entry: &Entry, original: &[f64]) -> Reading {
    let rate = f64::from(entry.rate);
    let encoded = decoded(&entry.encoded, entry.rate);
    let lag = lag_of(original, &encoded, entry.rate);

    let (original, encoded) = aligned(original, &encoded, lag);
    let restored = restored(entry.tuning, entry.declared, entry.rate, &encoded);
    let taken = long_term(&original);
    let heard = long_term(&encoded);
    let extended = long_term(&restored.samples);
    let found = restored.walls.last().and_then(|(_, wall)| *wall);

    let cut = wall_cut(&taken, &heard, rate);
    let top = HIGHEST_NYQUISTS * rate / 2.0;
    let extended_against_the_original_db = found.and_then(|found| {
        let from = found + EXTENSION_FROM_HZ;
        let to = (found + EXTENSION_TO_HZ).min(EXTENSION_UNDER_NYQUISTS * rate / 2.0);
        (to - from >= EXTENSION_FROM_HZ).then(|| {
            level_between(&extended, rate, from..to) - level_between(&taken, rate, from..to)
        })
    });
    let added_where_kept_db = match (found, cut) {
        (Some(found), Some(cut)) if cut - found > EXTENSION_FROM_HZ => Some(
            level_between(&extended, rate, found..cut) - level_between(&heard, rate, found..cut),
        ),
        (Some(found), None) if top - found > EXTENSION_FROM_HZ => Some(
            level_between(&extended, rate, found..top) - level_between(&heard, rate, found..top),
        ),
        _ => None,
    };

    let below_hz = found.unwrap_or(top).min(cut.unwrap_or(top)) - HOLES_UNDER_THE_WALL_HZ;

    Reading {
        walls: Walls {
            cut,
            found,
            declared: entry.declared.map(Frequency::hertz),
            timeline: timeline(&restored.walls, cut),
            extended_against_the_original_db,
            added_where_kept_db,
        },
        holes: holes(&original, &encoded, &restored.samples, rate, below_hz),
        seconds: original.len() as f64 / 2.0 / rate,
        whole: restored.samples.len() == encoded.len()
            && restored.samples.iter().all(|sample| sample.is_finite()),
    }
}

struct Lossless {
    original: PathBuf,
    tuning: Tuning,
    found: Option<f64>,
    holes: Holes,
    seconds: f64,
}

fn lossless(named: &Path, tuning: Tuning, rate: u32, original: &[f64]) -> Lossless {
    let rate_hz = f64::from(rate);
    let restored = restored(tuning, None, rate, original);
    let found = restored.walls.last().and_then(|(_, wall)| *wall);
    let top = HIGHEST_NYQUISTS * rate_hz / 2.0;

    let below_hz = found.unwrap_or(top) - HOLES_UNDER_THE_WALL_HZ;

    Lossless {
        original: named.to_owned(),
        tuning,
        found,
        holes: holes(original, original, &restored.samples, rate_hz, below_hz),
        seconds: original.len() as f64 / 2.0 / rate_hz,
    }
}

fn read_all(entries: &[Entry]) -> (Vec<(Entry, Reading)>, Vec<Lossless>) {
    let mut by_original: BTreeMap<(PathBuf, u32), Vec<Entry>> = BTreeMap::new();

    for entry in entries {
        by_original
            .entry((entry.original.clone(), entry.rate))
            .or_default()
            .push(entry.clone());
    }

    let groups: Vec<Vec<Entry>> = by_original.into_values().collect();
    let next = AtomicUsize::new(0);
    let readings = Mutex::new(Vec::new());
    let originals = Mutex::new(Vec::new());
    let workers =
        thread::available_parallelism().map_or(1, |count| count.get().min(WORKERS_AT_MOST));

    thread::scope(|scope| {
        for _ in 0..workers {
            scope.spawn(|| {
                while let Some(group) = groups.get(next.fetch_add(1, Ordering::Relaxed)) {
                    let Some(first) = group.first() else {
                        continue;
                    };
                    let original = decoded(&first.original, first.rate);
                    let mut tunings: Vec<Tuning> = Vec::new();

                    for entry in group {
                        if !tunings.contains(&entry.tuning) {
                            tunings.push(entry.tuning);
                        }
                    }

                    for tuning in tunings {
                        let reading = lossless(&first.original, tuning, first.rate, &original);

                        originals.lock().push(reading);
                    }

                    for entry in group {
                        let reading = read(entry, &original);

                        readings.lock().push((entry.clone(), reading));
                    }
                }
            });
        }
    });
    (readings.into_inner(), originals.into_inner())
}

#[derive(Default)]
struct Summary {
    encodes: usize,
    cut: usize,
    found_where_cut: usize,
    found_where_kept: usize,
    wall_errors: Vec<f64>,
    declared: Vec<f64>,
    against_the_declared: Vec<f64>,
    first_found_at: Vec<f64>,
    moves_toward: usize,
    moves_away: usize,
    seconds_under: f64,
    seconds_over: f64,
    seconds_cut: f64,
    extended_against_the_original: Vec<f64>,
    added_where_kept: Vec<f64>,
    holes: Holes,
    seconds: f64,
}

fn median(values: &mut [f64]) -> Option<f64> {
    if values.is_empty() {
        return None;
    }

    values.sort_by(f64::total_cmp);
    Some(values[values.len() / 2])
}

fn summarised(readings: &[(Entry, Reading)]) -> BTreeMap<String, Summary> {
    let mut summaries: BTreeMap<String, Summary> = BTreeMap::new();

    for (entry, reading) in readings {
        let summary = summaries.entry(entry.encoding.clone()).or_default();
        let walls = reading.walls;

        summary.encodes += 1;
        summary.cut += usize::from(walls.cut.is_some());
        summary.found_where_cut += usize::from(walls.cut.is_some() && walls.found.is_some());
        summary.found_where_kept += usize::from(walls.cut.is_none() && walls.found.is_some());

        if let (Some(cut), Some(found)) = (walls.cut, walls.found) {
            summary.wall_errors.push(found - cut);
        }

        summary.declared.extend(walls.declared);

        if let (Some(declared), Some(found)) = (walls.declared, walls.found) {
            summary.against_the_declared.push(found - declared);
        }

        summary.first_found_at.extend(walls.timeline.first_found_at);
        summary.moves_toward += walls.timeline.moves_toward;
        summary.moves_away += walls.timeline.moves_away;
        summary.seconds_under += walls.timeline.seconds_under;
        summary.seconds_over += walls.timeline.seconds_over;

        if walls.cut.is_some() {
            summary.seconds_cut += walls.timeline.seconds;
        }

        summary
            .extended_against_the_original
            .extend(walls.extended_against_the_original_db);
        summary.added_where_kept.extend(walls.added_where_kept_db);
        summary.holes.add(reading.holes);
        summary.seconds += reading.seconds;
    }
    summaries
}

fn shown(value: Option<f64>, digits: usize) -> String {
    value.map_or_else(|| "-".to_owned(), |value| format!("{value:.digits$}"))
}

fn share(part: usize, whole: usize) -> String {
    if whole == 0 {
        return "-".to_owned();
    }
    format!("{:.1}", 100.0 * part as f64 / whole as f64)
}

fn table(summaries: &mut BTreeMap<String, Summary>) {
    eprintln!(
        "encoding\tencodes\tcut\tfound where cut\tfound where kept\twall error Hz\tworst Hz\tdeclared Hz\twall against the declared Hz\tfirst found s\tmoves toward\tmoves away\tunder the cut %\tover the cut %\textension against the original dB\tadded where kept dB\tholes a minute\tholes filled %\tfills a minute\tfills where kept %\tloud where kept %\tnearer the original dB a minute"
    );

    for (encoding, summary) in summaries.iter_mut() {
        let worst = summary
            .wall_errors
            .iter()
            .copied()
            .max_by(|one, other| one.abs().total_cmp(&other.abs()));
        let minutes = summary.seconds / 60.0;
        let holes = summary.holes;

        eprintln!(
            "{encoding}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{:.1}\t{:.1}\t{}\t{}\t{:.0}\t{}\t{:.0}\t{}\t{}\t{:.0}",
            summary.encodes,
            summary.cut,
            summary.found_where_cut,
            summary.found_where_kept,
            shown(median(&mut summary.wall_errors), 0),
            shown(worst, 0),
            shown(median(&mut summary.declared), 0),
            shown(median(&mut summary.against_the_declared), 0),
            shown(median(&mut summary.first_found_at), 2),
            summary.moves_toward,
            summary.moves_away,
            100.0 * summary.seconds_under / summary.seconds_cut.max(f64::EPSILON),
            100.0 * summary.seconds_over / summary.seconds_cut.max(f64::EPSILON),
            shown(median(&mut summary.extended_against_the_original), 1),
            shown(median(&mut summary.added_where_kept), 1),
            holes.cut as f64 / minutes,
            share(holes.cut_and_filled, holes.cut),
            holes.filled as f64 / minutes,
            share(holes.filled_where_kept, holes.filled),
            share(holes.filled_loudly_where_kept, holes.filled),
            holes.bettered_db / minutes,
        );
    }
}

#[derive(Default)]
struct ByOriginal {
    encodes: Holes,
    seconds: f64,
    lossless: Holes,
    lossless_seconds: f64,
}

fn original_table(readings: &[(Entry, Reading)], originals: &[Lossless]) {
    let mut by_original: BTreeMap<&Path, ByOriginal> = BTreeMap::new();

    for (entry, reading) in readings {
        let row = by_original.entry(&entry.original).or_default();

        row.encodes.add(reading.holes);
        row.seconds += reading.seconds;
    }

    for reading in originals {
        let row = by_original.entry(&reading.original).or_default();

        row.lossless.add(reading.holes);
        row.lossless_seconds += reading.seconds;
    }

    eprintln!(
        "original\tholes a minute\tholes filled %\tfills a minute\tloud where kept %\tnearer the original dB a minute\tfills a minute read lossless"
    );

    for (original, row) in by_original {
        let minutes = row.seconds / 60.0;
        let holes = row.encodes;

        eprintln!(
            "{}\t{:.0}\t{}\t{:.0}\t{}\t{:.0}\t{:.0}",
            original.file_name().unwrap_or_default().display(),
            holes.cut as f64 / minutes,
            share(holes.cut_and_filled, holes.cut),
            holes.filled as f64 / minutes,
            share(holes.filled_loudly_where_kept, holes.filled),
            holes.bettered_db / minutes,
            row.lossless.filled as f64 * 60.0 / row.lossless_seconds,
        );
    }
}

struct LosslessShares {
    tuning: Tuning,
    walls: f64,
    filled: f64,
    fills_a_minute_in_most: f64,
}

fn lossless_table(originals: &[Lossless]) -> Vec<LosslessShares> {
    eprintln!(
        "lossless original read as\toriginals\twalls found\tfills a minute\tfills a minute in most\tmost filled original\tcells filled %\tnearer the original dB a minute"
    );

    [Tuning::Mp3, Tuning::Aac, Tuning::Vorbis]
        .into_iter()
        .filter_map(|tuning| {
            let read: Vec<&Lossless> = originals
                .iter()
                .filter(|reading| reading.tuning == tuning)
                .collect();
            let minutes = read.iter().map(|reading| reading.seconds).sum::<f64>() / 60.0;
            let walls = read
                .iter()
                .filter(|reading| reading.found.is_some())
                .count();
            let mut holes = Holes::default();

            for reading in &read {
                holes.add(reading.holes);
            }

            if read.is_empty() {
                return None;
            }

            let walls_share = walls as f64 / read.len() as f64;
            let filled_share = holes.filled as f64 / holes.cells.max(1) as f64;
            let mut fills_a_minute: Vec<f64> = read
                .iter()
                .map(|reading| reading.holes.filled as f64 * 60.0 / reading.seconds)
                .collect();

            let most_filled = fills_a_minute.iter().copied().fold(0.0, f64::max);
            let in_most = median(&mut fills_a_minute).unwrap_or_default();

            eprintln!(
                "{tuning:?}\t{}\t{walls}\t{:.0}\t{in_most:.0}\t{most_filled:.0}\t{:.2}\t{:.0}",
                read.len(),
                holes.filled as f64 / minutes,
                100.0 * filled_share,
                holes.bettered_db / minutes,
            );
            Some(LosslessShares {
                tuning,
                walls: walls_share,
                filled: filled_share,
                fills_a_minute_in_most: in_most,
            })
        })
        .collect()
}

#[test]
fn real_music_is_restored_where_its_encoder_cut_and_nowhere_else() {
    let Some(folder) = env::var_os(CORPUS) else {
        eprintln!("skipped: {CORPUS} names no corpus folder");
        return;
    };
    let entries = entries(Path::new(&folder));

    assert!(
        !entries.is_empty(),
        "the corpus manifest names no lossy encode"
    );

    let (readings, originals) = read_all(&entries);

    for (entry, reading) in &readings {
        assert!(
            reading.whole,
            "{} came back another length or with a sample that is not a number",
            entry.encoded.display()
        );
    }

    let mut summaries = summarised(&readings);

    table(&mut summaries);
    original_table(&readings, &originals);

    let lossless_shares = lossless_table(&originals);

    for (encoding, summary) in &mut summaries {
        let holes = summary.holes;

        assert!(
            holes.bettered_db > 0.0,
            "{encoding} was taken further from its originals by {:.0} dB",
            -holes.bettered_db
        );
        assert!(
            holes.filled_loudly_where_kept as f64
                <= FILLED_LOUDLY_WHERE_KEPT_AT_MOST * holes.filled as f64,
            "{} of {encoding}'s {} filled cells were filled within {LOUDLY_WITHIN_DB_OF_WHAT_WAS_KEPT} dB of a band it kept",
            holes.filled_loudly_where_kept,
            holes.filled
        );

        if (summary.cut as f64) < CUT_IN_MOST_OF_THE_CORPUS * summary.encodes as f64 {
            continue;
        }

        assert!(
            summary.found_where_cut as f64 >= FOUND_WHERE_CUT_AT_LEAST * summary.cut as f64,
            "{encoding} cut {} encodes and a wall was found in {}",
            summary.cut,
            summary.found_where_cut
        );

        let error = median(&mut summary.wall_errors).unwrap_or_default();

        assert!(
            error.abs() <= WALL_WITHIN_HZ,
            "{encoding}'s walls were found {error:.0} Hz from where it cut"
        );

        let extension = median(&mut summary.extended_against_the_original).unwrap_or_default();

        assert!(
            extension <= EXTENSION_UNDER_THE_ORIGINAL_DB,
            "{encoding} was extended {extension:.1} dB over its originals"
        );
    }

    for LosslessShares {
        tuning,
        walls,
        filled,
        fills_a_minute_in_most,
    } in lossless_shares
    {
        assert!(
            walls <= LOSSLESS_WALLS_AT_MOST,
            "a wall was found in {:.0} % of the lossless originals read as {tuning:?}",
            100.0 * walls
        );
        assert!(
            filled <= LOSSLESS_CELLS_FILLED_AT_MOST,
            "{:.2} % of the lossless originals read as {tuning:?} were filled",
            100.0 * filled
        );
        assert!(
            fills_a_minute_in_most <= LOSSLESS_FILLS_A_MINUTE_IN_MOST_AT_MOST,
            "half the lossless originals read as {tuning:?} were filled {fills_a_minute_in_most:.0} cells a minute or more"
        );
    }
}

fn falling_to_a_floor(floor_db: f64, level_db: impl Fn(f64) -> f64) -> Vec<f64> {
    (0..=LONG_WINDOW / 2)
        .map(|bin| {
            let hz = bin as f64 * 44_100.0 / LONG_WINDOW as f64;

            10_f64.powf(level_db(hz).max(floor_db) / 10.0)
        })
        .collect()
}

#[test]
fn a_cut_under_a_top_that_falls_into_the_encodes_floor_is_read_as_cut() {
    let falling = |hz: f64| -(hz - 18_000.0).max(0.0) / 40.0;

    let original = falling_to_a_floor(-150.0, falling);
    let cut = falling_to_a_floor(-78.0, |hz| if hz < 19_000.0 { falling(hz) } else { -150.0 });
    let kept = falling_to_a_floor(-78.0, falling);

    let found = wall_cut(&original, &cut, 44_100.0).expect("the encode was cut");

    assert!(
        (found - 19_000.0).abs() <= WALL_BAND_BINS as f64 * 44_100.0 / LONG_WINDOW as f64,
        "read at {found:.0} Hz"
    );
    assert_eq!(wall_cut(&original, &kept, 44_100.0), None);
}
