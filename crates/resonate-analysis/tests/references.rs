use std::{
    env,
    ffi::{OsStr, OsString},
    fs,
    path::{Path, PathBuf},
    process::{self, Command},
    sync::atomic::{AtomicU32, Ordering},
    thread,
    time::Duration,
};

use rayon::prelude::*;
use resonate_analysis::{
    Coding, Finding, Loudness, Study, Tell, Verdict, Watch, feel, loudness, print, study,
};
use resonate_codec::Sources;
use resonate_core::{MediaLocation, MusicalKey};

use crate::feel::{SONG_BPM, SONG_KEY, SONG_RATE, song};

const REQUIRED_BY: &str = "RESONATE_ANALYSIS_REFERENCES_TESTS";
const STEREO: u32 = 0b11;
const FIVE_ONE_WITH_REARS: u32 = 0x3F;
const FIVE_ONE_WITH_SIDES: u32 = 0x60F;

const FLOAT_SUBFORMAT: [u8; 16] = [
    0x03, 0x00, 0x00, 0x00, 0x00, 0x00, 0x10, 0x00, 0x80, 0x00, 0x00, 0xaa, 0x00, 0x38, 0x9b, 0x71,
];
const EXTENSIBLE: u16 = 0xFFFE;

const PROGRAMME_SECONDS: u32 = 30;
const PROGRAMME_STEP_SECONDS: u32 = 3;
const PROGRAMME_STEPS_DB: [f32; 7] = [-20.0, -30.0, -16.0, -26.0, -22.0, -34.0, -18.0];
const PROGRAMME_RATES: [u32; 5] = [44_100, 48_000, 88_200, 96_000, 192_000];

const INTEGRATED_AGREES_WITHIN: f32 = 0.1;
const RANGE_AGREES_WITHIN: f32 = 0.2;
const TRUE_PEAK_AGREES_WITHIN: f32 = 0.2;
const TONE_AGREES_WITHIN: f32 = 0.1;
const TONE_HZ: f32 = 997.0;

const SECONDS_READ_BOTH_WAYS: u32 = 6;

const PRINT_SECONDS: u32 = 20;
const PRINT_RATE: u32 = 11_025;
const PRINT_ALGORITHM: &str = "2";
const PRINT_RATES: [u32; 4] = [PRINT_RATE, 44_100, 48_000, 96_000];
const GOLDEN_PRINTS: &str = include_str!("fixtures/prints.tsv");
const NOTES_HZ: [f64; 8] = [220.0, 277.18, 329.63, 440.0, 392.0, 329.63, 246.94, 293.66];
const NOTE_FRAMES_DIVISOR: u32 = 4;
const PHASE_TURN: f64 = 4_294_967_296.0;

const MUSIC_RATE: u32 = 44_100;
const MUSIC_SECONDS: u32 = 18;
const AAC_BITRATES: [&str; 2] = ["256k", "320k"];
const FRAMES_CUT_FROM_THE_DECODE: u32 = 1_000;
const SOURCE_LATTICE_BELOW: f32 = 0.01;
const SOURCE_SIGNIFICANCE_BELOW: f32 = 4.0;
const MP3_ENCODES: [(&str, &[&str]); 2] = [
    ("320-open", &["-b", "320", "--lowpass", "-1"]),
    ("v0", &["-V0"]),
];
const VORBIS_QUALITIES: [&str; 2] = ["6", "10"];
const TWOLAME_BITRATES: [&str; 2] = ["192", "384"];
const FFMPEG_MP2_BITRATE: &str = "256k";
const OPUS_BITRATES: [&str; 3] = ["64k", "128k", "192k"];
const OPUS_RATE: u32 = 48_000;
const BELOW_ITS_CODED_RATE: u32 = 32_000;
const FAAC_BITRATES: [&str; 3] = ["64", "96", "160"];
const DECODE_FILTERS: [(&str, Option<u32>); 4] = [
    ("aresample=96000", Some(MUSIC_RATE)),
    ("aresample=88200", Some(MUSIC_RATE)),
    ("aresample=osf=s16:dither_method=triangular", None),
    ("aresample=osf=s16:dither_method=shibata", None),
];
const STUDIES_AT_ONCE: usize = 4;
const FDK_ENCODES: [(&str, &[&str]); 3] = [
    ("cbr-128", &["-b", "128000"]),
    ("cbr-256", &["-b", "256000"]),
    ("vbr-3", &["-m", "3"]),
];

static NEXT: AtomicU32 = AtomicU32::new(0);

struct Tree {
    root: PathBuf,
}

impl Tree {
    fn new() -> Self {
        let root = env::temp_dir().join(format!(
            "resonate-references-{}-{}",
            process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));

        fs::create_dir_all(&root).expect("a scratch tree");
        Self { root }
    }

    fn wave(&self, name: &str, rate: u32, mask: u32, interleaved: &[f32]) -> PathBuf {
        let path = self.root.join(name);

        fs::write(&path, float_wave(rate, mask, interleaved)).expect("a written fixture");
        path
    }
}

impl Drop for Tree {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

fn chunk(into: &mut Vec<u8>, id: &[u8; 4], payload: &[u8]) {
    into.extend_from_slice(id);
    into.extend_from_slice(&(payload.len() as u32).to_le_bytes());
    into.extend_from_slice(payload);
}

fn float_wave(rate: u32, mask: u32, interleaved: &[f32]) -> Vec<u8> {
    let channels = mask.count_ones() as u16;
    let block_align = channels * 4;

    let mut format = Vec::new();

    format.extend_from_slice(&EXTENSIBLE.to_le_bytes());
    format.extend_from_slice(&channels.to_le_bytes());
    format.extend_from_slice(&rate.to_le_bytes());
    format.extend_from_slice(&(rate * u32::from(block_align)).to_le_bytes());
    format.extend_from_slice(&block_align.to_le_bytes());
    format.extend_from_slice(&32_u16.to_le_bytes());
    format.extend_from_slice(&22_u16.to_le_bytes());
    format.extend_from_slice(&32_u16.to_le_bytes());
    format.extend_from_slice(&mask.to_le_bytes());
    format.extend_from_slice(&FLOAT_SUBFORMAT);

    let data: Vec<u8> = interleaved
        .iter()
        .flat_map(|sample| sample.to_le_bytes())
        .collect();

    let mut body = Vec::new();

    body.extend_from_slice(b"WAVE");
    chunk(&mut body, b"fmt ", &format);
    chunk(&mut body, b"data", &data);

    let mut whole = Vec::new();

    whole.extend_from_slice(b"RIFF");
    whole.extend_from_slice(&(body.len() as u32).to_le_bytes());
    whole.extend_from_slice(&body);
    whole
}

struct Noise(u32);

impl Noise {
    fn next(&mut self) -> f32 {
        self.0 = self.0.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        (self.0 >> 8) as f32 / (1 << 23) as f32 - 1.0
    }
}

fn decibels(db: f32) -> f32 {
    10_f32.powf(db / 20.0)
}

fn programme(rate: u32, channels: usize) -> Vec<f32> {
    let mut noises: Vec<Noise> = (0..channels)
        .map(|channel| Noise(0x2545_f491 ^ (channel as u32).wrapping_mul(0x9e37_79b9)))
        .collect();
    let mut smoothed = vec![0.0_f32; channels];
    let step_frames = (rate * PROGRAMME_STEP_SECONDS) as usize;

    (0..(rate * PROGRAMME_SECONDS) as usize)
        .flat_map(|frame| {
            let gain = decibels(PROGRAMME_STEPS_DB[frame / step_frames % PROGRAMME_STEPS_DB.len()]);
            let time = frame as f32 / rate as f32;
            let mut samples = Vec::with_capacity(channels);

            for channel in 0..channels {
                smoothed[channel] = smoothed[channel] * 0.9 + noises[channel].next() * 0.1;

                let tone = (time * std::f32::consts::TAU * (220.0 * (channel + 1) as f32)).sin();

                samples.push(gain * (smoothed[channel] * 4.0 + tone * 0.5));
            }
            samples
        })
        .collect()
}

fn tone(rate: u32, seconds: &[(u32, f32)]) -> Vec<f32> {
    let mut frame = 0_usize;
    seconds
        .iter()
        .flat_map(|(length, db)| {
            let gain = decibels(*db);
            let from = frame;

            frame += (rate * length) as usize;
            (from..frame).flat_map(move |at| {
                let sample =
                    gain * (at as f32 * std::f32::consts::TAU * TONE_HZ / rate as f32).sin();
                [sample, sample]
            })
        })
        .collect()
}

fn studied(path: &Path) -> Study {
    let location = MediaLocation::local(path);
    study(&Sources::local(), &location, None, &Watch::default()).expect("a study")
}

fn loudness_of(path: &Path) -> Loudness {
    let location = MediaLocation::local(path);
    loudness(&Sources::local(), &location, None, &Watch::default()).expect("a loudness")
}

fn integrated(loudness: &Loudness) -> f32 {
    loudness.integrated.expect("an integrated loudness")
}

struct Reference {
    integrated: f32,
    range: f32,
    true_peak: f32,
}

fn ebur128_of(path: &Path) -> Option<Reference> {
    let output = Command::new("ffmpeg")
        .args(["-nostats", "-hide_banner", "-i"])
        .arg(path)
        .args(["-af", "ebur128=peak=true", "-f", "null", "-"])
        .output()
        .ok()?;

    if !output.status.success() {
        return None;
    }

    let report = String::from_utf8_lossy(&output.stderr);
    let summary = &report[report.rfind("Summary:")?..];
    let number_after = |label: &str| -> Option<f32> {
        let line = summary
            .lines()
            .find(|line| line.trim_start().starts_with(label))?;
        line.split_whitespace().nth(1)?.parse().ok()
    };

    Some(Reference {
        integrated: number_after("I:")?,
        range: number_after("LRA:")?,
        true_peak: number_after("Peak:")?,
    })
}

fn agrees(what: &str, ours: f32, reference: f32, within: f32) {
    assert!(
        (ours - reference).abs() <= within,
        "{what}: ours {ours}, the reference {reference}"
    );
}

#[test]
fn a_stereo_sine_reads_its_own_level_in_loudness_units_at_every_rate() {
    let tree = Tree::new();
    let cases: Vec<(u32, f32)> = PROGRAMME_RATES
        .into_iter()
        .flat_map(|rate| {
            [-23.0_f32, -33.0]
                .into_iter()
                .map(move |level| (rate, level))
        })
        .collect();

    cases.par_iter().for_each(|&(rate, level)| {
        let path = tree.wave(
            &format!("tone-{rate}-{level}.wav"),
            rate,
            STEREO,
            &tone(rate, &[(20, level)]),
        );

        agrees(
            &format!("{level} dBFS at {rate} Hz"),
            integrated(&loudness_of(&path)),
            level,
            TONE_AGREES_WITHIN,
        );
    });
}

#[test]
fn quiet_stretches_beside_a_loud_one_are_gated_out_as_the_tech_3341_cases_say() {
    let tree = Tree::new();
    let cases: [&[(u32, f32)]; 3] = [
        &[(10, -36.0), (60, -23.0), (10, -36.0)],
        &[
            (10, -72.0),
            (10, -36.0),
            (60, -23.0),
            (10, -36.0),
            (10, -72.0),
        ],
        &[(20, -26.0), (20, -20.0), (20, -26.0)],
    ];

    type RateLevels<'a> = (u32, usize, &'a [(u32, f32)]);

    let runs: Vec<RateLevels<'_>> = [44_100, 48_000]
        .into_iter()
        .flat_map(|rate| {
            cases
                .iter()
                .enumerate()
                .map(move |(number, case)| (rate, number, *case))
        })
        .collect();

    runs.par_iter().for_each(|&(rate, number, case)| {
        let path = tree.wave(
            &format!("gated-{rate}-{number}.wav"),
            rate,
            STEREO,
            &tone(rate, case),
        );

        agrees(
            &format!("case {number} at {rate} Hz"),
            integrated(&loudness_of(&path)),
            -23.0,
            TONE_AGREES_WITHIN,
        );
    });
}

#[test]
fn a_range_is_the_distance_between_the_levels_a_stretch_steps_between() {
    let tree = Tree::new();
    let cases: [(&[(u32, f32)], f32); 2] = [
        (&[(20, -20.0), (20, -30.0)], 10.0),
        (&[(20, -20.0), (20, -15.0)], 5.0),
    ];

    for (case, range) in cases {
        let path = tree.wave("range.wav", 48_000, STEREO, &tone(48_000, case));

        agrees(
            "the range",
            loudness_of(&path).range.expect("a range"),
            range,
            1.0,
        );
    }
}

fn agrees_with_ebur128(tree: &Tree, name: &str, rate: u32, mask: u32) {
    let channels = mask.count_ones() as usize;
    let path = tree.wave(name, rate, mask, &programme(rate, channels));
    let Some(reference) = ebur128_of(&path) else {
        passed_over!("no ffmpeg to measure {name} against");
        return;
    };
    let loudness = loudness_of(&path);

    agrees(
        &format!("{name} integrated"),
        integrated(&loudness),
        reference.integrated,
        INTEGRATED_AGREES_WITHIN,
    );
    agrees(
        &format!("{name} range"),
        loudness.range.expect("a range"),
        reference.range,
        RANGE_AGREES_WITHIN,
    );
    agrees(
        &format!("{name} true peak"),
        20.0 * loudness.true_peak.log10(),
        reference.true_peak,
        TRUE_PEAK_AGREES_WITHIN,
    );
}

#[test]
fn stereo_programme_reads_as_ffmpegs_ebur128_does_at_every_rate() {
    let tree = Tree::new();

    PROGRAMME_RATES.par_iter().for_each(|&rate| {
        agrees_with_ebur128(&tree, &format!("stereo-{rate}.wav"), rate, STEREO);
    });
}

#[test]
fn five_one_programme_reads_as_ffmpegs_ebur128_does_with_rears_or_sides() {
    let tree = Tree::new();

    agrees_with_ebur128(&tree, "five-one-rears.wav", 48_000, FIVE_ONE_WITH_REARS);
    agrees_with_ebur128(&tree, "five-one-sides.wav", 48_000, FIVE_ONE_WITH_SIDES);
}

#[test]
fn the_loudness_read_alone_is_the_one_a_whole_study_reads() {
    let tree = Tree::new();
    let rate = 48_000;
    let channels = FIVE_ONE_WITH_REARS.count_ones() as usize;

    let programme = programme(rate, channels);
    let heard = &programme[..(rate * SECONDS_READ_BOTH_WAYS) as usize * channels];
    let path = tree.wave("five-one.wav", rate, FIVE_ONE_WITH_REARS, heard);

    let alone = loudness_of(&path);

    assert!(
        alone.integrated.is_some() && alone.range.is_some(),
        "{alone:?}"
    );
    assert_eq!(alone, studied(&path).loudness);
}

fn fpcalc_print_of(path: &Path) -> Option<String> {
    let output = Command::new("fpcalc")
        .args(["-algorithm", PRINT_ALGORITHM, "-length"])
        .arg(PRINT_SECONDS.to_string())
        .arg(path)
        .output()
        .ok()?;

    if !output.status.success() {
        return None;
    }

    String::from_utf8_lossy(&output.stdout)
        .lines()
        .find_map(|line| line.strip_prefix("FINGERPRINT="))
        .map(str::to_owned)
}

#[test]
fn a_print_of_a_clip_at_chromaprints_own_rate_is_the_one_fpcalc_makes() {
    let tree = Tree::new();
    let mut noise = Noise(0x1234_5678);
    let mut smoothed = 0.0_f32;

    let mono: Vec<f32> = (0..PRINT_RATE * PRINT_SECONDS)
        .map(|frame| {
            smoothed = smoothed * 0.8 + noise.next() * 0.2;

            let time = frame as f32 / PRINT_RATE as f32;
            0.25 * smoothed + 0.3 * (time * std::f32::consts::TAU * (300.0 + 40.0 * time)).sin()
        })
        .collect();
    let interleaved: Vec<f32> = mono.iter().flat_map(|sample| [*sample, *sample]).collect();
    let path = tree.wave("print.wav", PRINT_RATE, STEREO, &interleaved);

    let Some(reference) = fpcalc_print_of(&path) else {
        passed_over!("no fpcalc to print against");
        return;
    };
    let printed = print(
        &Sources::local(),
        &MediaLocation::local(&path),
        None,
        &Watch::default(),
    )
    .expect("a print")
    .expect("a printed clip");

    assert_eq!(
        printed.length(),
        Duration::from_secs(u64::from(PRINT_SECONDS))
    );
    assert_eq!(printed.encoded(), reference.trim_end_matches('='));
}

fn seeded_notes(rate: u32, seconds: u32) -> Vec<f32> {
    let mut noise = Noise(0x600d_f00d);
    let mut smoothed = 0.0_f32;
    let mut phases = [0_u32; 2];
    let note_frames = (rate / NOTE_FRAMES_DIVISOR) as usize;

    (0..(rate * seconds) as usize)
        .map(|frame| {
            let hz = NOTES_HZ[(frame / note_frames) % NOTES_HZ.len()];
            let steps = [
                (hz * PHASE_TURN / f64::from(rate)) as u32,
                (hz * 1.5 * PHASE_TURN / f64::from(rate)) as u32,
            ];

            for (phase, step) in phases.iter_mut().zip(steps) {
                *phase = phase.wrapping_add(step);
            }

            smoothed = smoothed * 0.8 + noise.next() * 0.2;

            let saws = phases.map(|phase| (phase as i32) as f32 / 2_147_483_648.0);
            0.2 * saws[0] + 0.1 * saws[1] + 0.1 * smoothed
        })
        .collect()
}

fn seeded_print_file(tree: &Tree, rate: u32) -> PathBuf {
    let mono = seeded_notes(rate, PRINT_SECONDS);
    let interleaved: Vec<f32> = mono.iter().flat_map(|sample| [*sample, *sample]).collect();

    tree.wave(&format!("seeded-{rate}.wav"), rate, STEREO, &interleaved)
}

fn golden_print_at(rate: u32) -> &'static str {
    GOLDEN_PRINTS
        .lines()
        .find_map(|line| {
            let (at, print) = line.split_once('\t')?;
            (at.parse() == Ok(rate)).then_some(print)
        })
        .expect("a golden print at the rate")
}

#[test]
fn a_seeded_signal_prints_as_the_committed_print_at_every_rate_without_fpcalc() {
    let tree = Tree::new();

    PRINT_RATES.par_iter().for_each(|&rate| {
        let path = seeded_print_file(&tree, rate);
        let printed = print(
            &Sources::local(),
            &MediaLocation::local(&path),
            None,
            &Watch::default(),
        )
        .expect("a print")
        .expect("a printed clip");

        assert_eq!(
            printed.length(),
            Duration::from_secs(u64::from(PRINT_SECONDS))
        );
        assert_eq!(printed.encoded(), golden_print_at(rate), "{rate} Hz");
    });
}

#[test]
fn the_committed_print_at_chromaprints_own_rate_is_the_one_fpcalc_makes_of_the_same_signal() {
    let tree = Tree::new();
    let path = seeded_print_file(&tree, PRINT_RATE);

    let Some(reference) = fpcalc_print_of(&path) else {
        passed_over!("no fpcalc to print against");
        return;
    };

    assert_eq!(reference.trim_end_matches('='), golden_print_at(PRINT_RATE));
}

fn wideband_music(rate: u32, seconds: u32) -> Vec<f32> {
    let mut noises = [Noise(0x0bad_cafe), Noise(0x5eed_1e55)];
    let mut swell = Noise(0x0dd_ba11);
    let mut gain = 0.2_f32;
    let beat = rate as usize / 4;
    (0..(rate * seconds) as usize)
        .flat_map(|frame| {
            if frame % beat == 0 {
                gain = 0.05 + 0.15 * (swell.next() + 1.0);
            }

            let time = frame as f32 / rate as f32;
            let decay = (-((frame % beat) as f32) / beat as f32 * 3.0).exp();
            let melody =
                (time * std::f32::consts::TAU * (330.0 + 110.0 * (time * 0.7).sin())).sin();
            let shared = noises[0].next();
            let apart = noises[1].next();

            let left = gain * decay * (0.6 * shared + 0.4 * apart) + 0.2 * melody;
            let right = gain * decay * (0.6 * shared - 0.4 * apart) + 0.15 * melody;
            [left, right]
        })
        .collect()
}

fn ffmpeg(arguments: &[&OsStr]) -> Option<()> {
    let status = Command::new("ffmpeg")
        .args(["-v", "error", "-y"])
        .args(arguments)
        .status()
        .ok()?;
    status.success().then_some(())
}

fn lame(arguments: &[&OsStr]) -> Option<()> {
    let status = Command::new("lame")
        .arg("--quiet")
        .args(arguments)
        .status()
        .ok()?;
    status.success().then_some(())
}

fn encoder(program: &str, flags: &[&str], from: &Path, to: &Path) -> Option<()> {
    let status = Command::new(program)
        .args(flags)
        .arg("-o")
        .arg(to)
        .arg(from)
        .stdout(process::Stdio::null())
        .stderr(process::Stdio::null())
        .status()
        .ok()?;
    status.success().then_some(())
}

fn as_flac(from: &Path, to: &Path, filter: Option<String>) -> Option<()> {
    let mut arguments = vec![OsStr::new("-i"), from.as_os_str()];
    let filter = filter.map(OsString::from);

    if let Some(filter) = &filter {
        arguments.extend([OsStr::new("-af"), filter.as_os_str()]);
    }

    arguments.extend(["-sample_fmt", "s16", "-c:a", "flac"].map(OsStr::new));
    arguments.push(to.as_os_str());
    ffmpeg(&arguments)
}

fn as_wave(from: &Path, to: &Path) -> Option<()> {
    ffmpeg(&[
        "-i".as_ref(),
        from.as_os_str(),
        "-sample_fmt".as_ref(),
        "s16".as_ref(),
        to.as_os_str(),
    ])
}

fn quantiser_steps_of(study: &Study) -> Option<(Coding, Option<u32>)> {
    study
        .judgement
        .findings
        .iter()
        .find_map(|finding| match finding {
            Finding::QuantiserSteps {
                coding,
                resampled_from,
                ..
            } => Some((*coding, *resampled_from)),
            _ => None,
        })
}

fn assert_a_genuine_source(study: &Study) {
    assert_eq!(quantiser_steps_of(study), None, "{study:?}");
    assert_ne!(study.judgement.verdict, Verdict::Fake, "{study:?}");
    assert!(!study.steps.is_empty(), "a lossless source is weighed");

    for steps in &study.steps {
        let by_chance = match (steps.tell, steps.coding) {
            (Tell::IntensityStereo, _) => {
                let (on, off) = (steps.lattice, steps.control);

                let spread = ((on * (1.0 - on) + off * (1.0 - off))
                    / steps.coefficients.max(1) as f32)
                    .sqrt();
                on - off <= SOURCE_SIGNIFICANCE_BELOW * spread
            }

            (Tell::QuantiserSteps, Coding::Opus) => {
                steps.lattice * (steps.coefficients as f32).sqrt() < SOURCE_SIGNIFICANCE_BELOW
            }

            (Tell::QuantiserSteps, Coding::Aac | Coding::Mp3 | Coding::Mp2 | Coding::Vorbis) => {
                steps.lattice < SOURCE_LATTICE_BELOW
            }
        };

        assert!(by_chance, "{steps:?}");
    }
}

fn assert_decoded_from(study: &Study, coding: Coding, resampled_from: Option<u32>, what: &str) {
    assert_eq!(
        quantiser_steps_of(study),
        Some((coding, resampled_from)),
        "{what}: {:?}",
        study.steps
    );
    assert_eq!(study.judgement.verdict, Verdict::Fake, "{what}");
}

enum Expected {
    Genuine,
    DecodedFrom {
        coding: Coding,
        resampled_from: Option<u32>,
        what: String,
    },
}

#[derive(Default)]
struct Expectations(Vec<(PathBuf, Expected)>);

impl Expectations {
    fn genuine(&mut self, path: PathBuf) {
        self.0.push((path, Expected::Genuine));
    }

    fn decoded_from(
        &mut self,
        path: PathBuf,
        coding: Coding,
        resampled_from: Option<u32>,
        what: impl Into<String>,
    ) {
        self.0.push((
            path,
            Expected::DecodedFrom {
                coding,
                resampled_from,
                what: what.into(),
            },
        ));
    }

    fn hold(self) {
        let paths: Vec<&Path> = self.0.iter().map(|(path, _)| path.as_path()).collect();
        let studies = studied_at_once(&paths);

        for ((_, expected), study) in self.0.iter().zip(&studies) {
            match expected {
                Expected::Genuine => assert_a_genuine_source(study),
                Expected::DecodedFrom {
                    coding,
                    resampled_from,
                    what,
                } => assert_decoded_from(study, *coding, *resampled_from, what),
            }
        }
    }
}

fn studied_at_once(paths: &[&Path]) -> Vec<Study> {
    paths
        .chunks(STUDIES_AT_ONCE)
        .flat_map(|together| {
            thread::scope(|scope| {
                let studying: Vec<_> = together
                    .iter()
                    .map(|path| scope.spawn(move || studied(path)))
                    .collect();
                studying
                    .into_iter()
                    .map(|study| study.join().expect("a study that finished"))
                    .collect::<Vec<_>>()
            })
        })
        .collect()
}

struct Sourced {
    tree: Tree,
    source: PathBuf,
    wave: PathBuf,
}

fn music_source(rate: u32) -> Option<Sourced> {
    let tree = Tree::new();
    let made = tree.wave(
        "music.wav",
        rate,
        STEREO,
        &wideband_music(rate, MUSIC_SECONDS),
    );
    let source = tree.root.join("source.flac");
    let wave = tree.root.join("source.wav");

    as_flac(&made, &source, None)?;
    as_wave(&source, &wave)?;
    Some(Sourced { tree, source, wave })
}

fn aac_of(source: &Path, bitrate: &str, encoded: &Path) {
    ffmpeg(&[
        "-i".as_ref(),
        source.as_os_str(),
        "-c:a".as_ref(),
        "aac".as_ref(),
        "-b:a".as_ref(),
        bitrate.as_ref(),
        encoded.as_os_str(),
    ])
    .expect("an AAC encode");
}

fn cut_decode() -> Option<String> {
    Some(format!("atrim=start_sample={FRAMES_CUT_FROM_THE_DECODE}"))
}

#[test]
fn ffmpegs_aac_at_256_and_320_kbps_decoded_back_to_flac_lands_on_its_quantiser_steps() {
    let Some(Sourced { tree, source, .. }) = music_source(MUSIC_RATE) else {
        passed_over!("no ffmpeg to encode AAC with");
        return;
    };
    let mut expected = Expectations::default();

    for bitrate in AAC_BITRATES {
        let encoded = tree.root.join(format!("{bitrate}.m4a"));

        aac_of(&source, bitrate, &encoded);

        let whole = tree.root.join(format!("{bitrate}.flac"));
        let cut = tree.root.join(format!("{bitrate}-cut.flac"));

        as_flac(&encoded, &whole, None).expect("a decode");
        as_flac(&encoded, &cut, cut_decode()).expect("a cut decode");

        for decoded in [whole, cut] {
            expected.decoded_from(decoded, Coding::Aac, None, bitrate);
        }
    }

    expected.hold();
}

#[test]
fn faacs_and_fdk_aacs_decoded_back_to_flac_land_on_aacs_steps_whatever_blocks_they_choose() {
    let Some(Sourced { tree, wave, .. }) = music_source(MUSIC_RATE) else {
        passed_over!("no ffmpeg to write FLAC with");
        return;
    };
    let mut expected = Expectations::default();

    for bitrate in FAAC_BITRATES {
        let encoded = tree.root.join(format!("faac-{bitrate}.m4a"));

        if encoder("faac", &["-b", bitrate], &wave, &encoded).is_none() {
            eprintln!("skipped: no faac to encode AAC with");
            break;
        }

        let decoded = tree.root.join(format!("faac-{bitrate}.flac"));

        as_flac(&encoded, &decoded, None).expect("a decode");

        expected.decoded_from(decoded, Coding::Aac, None, format!("faac {bitrate}"));
    }

    for (name, flags) in FDK_ENCODES {
        let encoded = tree.root.join(format!("fdk-{name}.m4a"));

        if encoder("fdkaac", flags, &wave, &encoded).is_none() {
            eprintln!("skipped: no fdkaac to encode AAC with");
            break;
        }

        let decoded = tree.root.join(format!("fdk-{name}.flac"));

        as_flac(&encoded, &decoded, None).expect("a decode");

        expected.decoded_from(decoded, Coding::Aac, None, format!("fdkaac {name}"));
    }

    eprintln!("weighed {} AAC encodes", expected.0.len());
    expected.hold();
}

#[test]
fn a_lossy_decode_dithered_or_taken_to_a_hi_res_rate_still_lands_on_the_steps() {
    let Some(Sourced { tree, source, wave }) = music_source(MUSIC_RATE) else {
        passed_over!("no ffmpeg to encode AAC with");
        return;
    };
    let aac = tree.root.join("256k.m4a");

    aac_of(&source, "256k", &aac);

    let mp3 = tree.root.join("open.mp3");
    let has_lame = lame(&[
        "-b".as_ref(),
        "320".as_ref(),
        "--lowpass".as_ref(),
        "-1".as_ref(),
        wave.as_os_str(),
        mp3.as_os_str(),
    ])
    .is_some();
    let mut expected = Expectations::default();

    for (nth, (filter, resampled_from)) in DECODE_FILTERS.into_iter().enumerate() {
        let decoded = tree.root.join(format!("aac-{nth}.flac"));

        as_flac(&aac, &decoded, Some(filter.to_owned())).expect("a decode");
        expected.decoded_from(decoded, Coding::Aac, resampled_from, filter);

        if has_lame {
            let decoded = tree.root.join(format!("mp3-{nth}.flac"));

            as_flac(&mp3, &decoded, Some(filter.to_owned())).expect("a decode");
            expected.decoded_from(decoded, Coding::Mp3, resampled_from, filter);
        }
    }

    expected.hold();
}

#[test]
fn an_aac_decode_resampled_to_the_other_cd_rate_lands_on_aacs_steps_once_brought_back() {
    let mut trees = Vec::new();
    let mut expected = Expectations::default();

    for (rate, other) in [(MUSIC_RATE, 48_000), (48_000, MUSIC_RATE)] {
        let Some(Sourced { tree, source, .. }) = music_source(rate) else {
            passed_over!("no ffmpeg to encode AAC with");
            return;
        };
        let resampled_source = tree.root.join("resampled-source.flac");

        as_flac(
            &source,
            &resampled_source,
            Some(format!("aresample={other}")),
        )
        .expect("a resampled source");

        let encoded = tree.root.join("256k.m4a");

        aac_of(&source, "256k", &encoded);

        let resampled = tree.root.join("resampled.flac");

        as_flac(&encoded, &resampled, Some(format!("aresample={other}"))).expect("a decode");

        expected.genuine(resampled_source);
        expected.decoded_from(resampled, Coding::Aac, Some(rate), "resampled AAC");
        trees.push(tree);
    }

    expected.hold();
}

#[test]
fn lames_mp3_with_no_lowpass_decoded_back_to_flac_lands_on_its_granules() {
    let Some(Sourced { tree, wave, .. }) = music_source(MUSIC_RATE) else {
        passed_over!("no ffmpeg to encode MP3 with");
        return;
    };
    let probe = tree.root.join("probe.mp3");

    if lame(&[
        "-b".as_ref(),
        "128".as_ref(),
        wave.as_os_str(),
        probe.as_os_str(),
    ])
    .is_none()
    {
        passed_over!("no lame to encode MP3 with");
        return;
    }

    let mut expected = Expectations::default();

    for (name, flags) in MP3_ENCODES {
        let encoded = tree.root.join(format!("{name}.mp3"));
        let mut arguments: Vec<&OsStr> = flags.iter().map(OsStr::new).collect();

        arguments.extend([wave.as_os_str(), encoded.as_os_str()]);
        lame(&arguments).expect("an MP3 encode");

        let whole = tree.root.join(format!("{name}.flac"));
        let cut = tree.root.join(format!("{name}-cut.flac"));
        let resampled = tree.root.join(format!("{name}-resampled.flac"));

        as_flac(&encoded, &whole, None).expect("a decode");
        as_flac(&encoded, &cut, cut_decode()).expect("a cut decode");
        as_flac(&encoded, &resampled, Some("aresample=48000".to_owned())).expect("a decode");

        for decoded in [whole, cut] {
            expected.decoded_from(decoded, Coding::Mp3, None, name);
        }

        expected.decoded_from(resampled, Coding::Mp3, Some(MUSIC_RATE), name);
    }

    expected.hold();
}

#[test]
fn mp2_from_twolame_and_ffmpeg_decoded_back_to_flac_lands_on_its_subband_levels() {
    let Some(Sourced { tree, wave, .. }) = music_source(MUSIC_RATE) else {
        passed_over!("no ffmpeg to encode MP2 with");
        return;
    };

    let mut encodes = Vec::new();
    let ffmpegs = tree.root.join("ffmpeg.mp2");

    ffmpeg(&[
        "-i".as_ref(),
        wave.as_os_str(),
        "-c:a".as_ref(),
        "mp2".as_ref(),
        "-b:a".as_ref(),
        FFMPEG_MP2_BITRATE.as_ref(),
        ffmpegs.as_os_str(),
    ])
    .expect("an MP2 encode");
    encodes.push(("ffmpeg", ffmpegs));

    for bitrate in TWOLAME_BITRATES {
        let encoded = tree.root.join(format!("twolame-{bitrate}.mp2"));
        let status = Command::new("twolame")
            .args(["--quiet", "-b", bitrate])
            .arg(&wave)
            .arg(&encoded)
            .status();

        if !status.is_ok_and(|status| status.success()) {
            eprintln!("skipped: no twolame to encode MP2 with");
            break;
        }

        encodes.push(("twolame", encoded));
    }

    let mut expected = Expectations::default();

    for (name, encoded) in encodes {
        let whole = encoded.with_extension("flac");
        let cut = tree.root.join(format!("{name}-cut.flac"));

        as_flac(&encoded, &whole, None).expect("a decode");
        as_flac(&encoded, &cut, cut_decode()).expect("a cut decode");

        for decoded in [whole, cut] {
            expected.decoded_from(decoded, Coding::Mp2, None, name);
        }
    }

    expected.hold();
}

#[test]
fn libvorbis_with_no_lowpass_decoded_back_to_flac_lands_on_its_floor() {
    let Some(Sourced { tree, wave, .. }) = music_source(MUSIC_RATE) else {
        passed_over!("no ffmpeg to encode Vorbis with");
        return;
    };
    let mut expected = Expectations::default();

    for quality in VORBIS_QUALITIES {
        let encoded = tree.root.join(format!("q{quality}.ogg"));

        if ffmpeg(&[
            "-i".as_ref(),
            wave.as_os_str(),
            "-c:a".as_ref(),
            "libvorbis".as_ref(),
            "-q:a".as_ref(),
            quality.as_ref(),
            encoded.as_os_str(),
        ])
        .is_none()
        {
            passed_over!("no libvorbis in ffmpeg");
            return;
        }

        let whole = tree.root.join(format!("q{quality}.flac"));
        let cut = tree.root.join(format!("q{quality}-cut.flac"));

        as_flac(&encoded, &whole, None).expect("a decode");
        as_flac(&encoded, &cut, cut_decode()).expect("a cut decode");

        for decoded in [whole, cut] {
            expected.decoded_from(decoded, Coding::Vorbis, None, quality);
        }
    }

    expected.hold();
}

#[test]
fn opus_decoded_back_to_flac_lands_on_the_steps_of_its_predicted_band_energies() {
    let Some(Sourced { tree, wave, .. }) = music_source(MUSIC_RATE) else {
        passed_over!("no ffmpeg to encode Opus with");
        return;
    };
    let mut expected = Expectations::default();

    for bitrate in OPUS_BITRATES {
        let encoded = tree.root.join(format!("{bitrate}.opus"));

        if ffmpeg(&[
            "-i".as_ref(),
            wave.as_os_str(),
            "-c:a".as_ref(),
            "libopus".as_ref(),
            "-b:a".as_ref(),
            bitrate.as_ref(),
            encoded.as_os_str(),
        ])
        .is_none()
        {
            eprintln!("skipped: no libopus in ffmpeg");
            return;
        }

        let whole = tree.root.join(format!("opus-{bitrate}.flac"));
        let cut = tree.root.join(format!("opus-{bitrate}-cut.flac"));
        let resampled = tree.root.join(format!("opus-{bitrate}-resampled.flac"));

        as_flac(&encoded, &whole, None).expect("a decode");
        as_flac(&encoded, &cut, cut_decode()).expect("a cut decode");
        as_flac(
            &encoded,
            &resampled,
            Some(format!("aresample={MUSIC_RATE}")),
        )
        .expect("a resampled decode");

        for decoded in [whole, cut] {
            expected.decoded_from(decoded, Coding::Opus, None, bitrate);
        }

        expected.decoded_from(resampled, Coding::Opus, Some(OPUS_RATE), bitrate);
    }

    expected.hold();
}

#[test]
fn a_lossy_decode_downsampled_below_its_coded_rate_lands_on_the_steps_once_brought_back() {
    let Some(Sourced { tree, source, wave }) = music_source(MUSIC_RATE) else {
        passed_over!("no ffmpeg to encode AAC with");
        return;
    };
    let downsampled_source = tree.root.join("downsampled-source.flac");

    as_flac(
        &source,
        &downsampled_source,
        Some(format!("aresample={BELOW_ITS_CODED_RATE}")),
    )
    .expect("a downsampled source");

    let mut expected = Expectations::default();

    expected.genuine(downsampled_source);

    let aac = tree.root.join("256k.m4a");

    aac_of(&source, "256k", &aac);

    let mut encodes = vec![(Coding::Aac, aac)];
    let mp3 = tree.root.join("192.mp3");

    if lame(&[
        "-b".as_ref(),
        "192".as_ref(),
        wave.as_os_str(),
        mp3.as_os_str(),
    ])
    .is_some()
    {
        encodes.push((Coding::Mp3, mp3));
    }

    for (coding, encoded) in encodes {
        let downsampled = encoded.with_extension("flac");

        as_flac(
            &encoded,
            &downsampled,
            Some(format!("aresample={BELOW_ITS_CODED_RATE}")),
        )
        .expect("a downsampled decode");

        expected.decoded_from(downsampled, coding, Some(MUSIC_RATE), coding.as_str());
    }

    expected.hold();
}

#[test]
fn loud_noise_and_dense_music_at_every_cd_rate_land_on_no_codecs_steps() {
    let mut trees = Vec::new();
    let mut expected = Expectations::default();

    for rate in [MUSIC_RATE, 48_000] {
        let tree = Tree::new();
        let mut noise = Noise(0x5eed_cafe);

        let loud: Vec<f32> = (0..(rate * MUSIC_SECONDS * 2) as usize)
            .map(|_| 0.7 * noise.next())
            .collect();
        let made = [
            tree.wave("noise.wav", rate, STEREO, &loud),
            tree.wave(
                "music.wav",
                rate,
                STEREO,
                &wideband_music(rate, MUSIC_SECONDS),
            ),
        ];

        for made in made {
            let flac = made.with_extension("flac");

            if as_flac(&made, &flac, None).is_none() {
                passed_over!("no ffmpeg to write FLAC with");
                return;
            }

            expected.genuine(flac);
        }

        trees.push(tree);
    }

    expected.hold();
}

#[test]
fn a_song_encoded_or_resampled_by_ffmpeg_keeps_its_tempo_and_its_key() {
    let tree = Tree::new();
    let stereo: Vec<f32> = song(SONG_RATE)
        .into_iter()
        .flat_map(|sample| [sample, sample])
        .collect();

    let wave = tree.wave("song.wav", SONG_RATE, STEREO, &stereo);
    let encoded = tree.root.join("song.m4a");
    let resampled = tree.root.join("song-96k.flac");

    if ffmpeg(&[
        "-i".as_ref(),
        wave.as_os_str(),
        "-c:a".as_ref(),
        "aac".as_ref(),
        "-b:a".as_ref(),
        "192k".as_ref(),
        encoded.as_os_str(),
    ])
    .is_none()
    {
        passed_over!("no ffmpeg to encode AAC with");
        return;
    }

    ffmpeg(&[
        "-i".as_ref(),
        wave.as_os_str(),
        "-af".as_ref(),
        "aresample=96000".as_ref(),
        "-c:a".as_ref(),
        "flac".as_ref(),
        resampled.as_os_str(),
    ])
    .expect("a resampled FLAC");

    for path in [encoded, resampled] {
        let feel = feel(
            &Sources::local(),
            &MediaLocation::local(&path),
            None,
            &Watch::default(),
        )
        .expect("a feel");
        let tempo = feel.tempo.expect("a tempo");

        assert!(
            (f64::from(tempo.bpm()) - SONG_BPM).abs() <= 1.0,
            "{}: {tempo:?}",
            path.display()
        );
        assert_eq!(
            feel.key.map(|heard| heard.key),
            MusicalKey::parse(SONG_KEY),
            "{}",
            path.display()
        );
    }
}
