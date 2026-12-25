use std::{
    env,
    f64::consts::PI,
    fs,
    num::NonZeroUsize,
    path::PathBuf,
    process,
    sync::{
        Arc,
        atomic::{AtomicU32, Ordering},
    },
    thread,
    time::Duration,
};

use rayon::prelude::*;
use resonate_analysis::{
    Applied, BAND_PEAKS_BYTES_BEFORE_TOGETHER, BandGains, BandLevels, BandPeaks, Coding, Cut,
    Error, Finding, LossyGuess, Ramp, Study, Verdict, WallReading, Watch, Watching, analyse,
    band_figures, loudest_through, peak_through, print, span_of_band, study,
};
use resonate_codec::Sources;
use resonate_core::{
    ChannelLayout, FrameSpan, Frames, MediaLocation, SampleFormat, SampleRate, StreamSpec,
    eq::{Band, BandGain, BandKind, Frequency, Preamp, Profile, Q},
};
use resonate_dsp::{Convolver, Equaliser, Impulse, Processor, TruePeakMeter};
use rustfft::{FftPlanner, num_complex::Complex};

const RATE: u32 = 44_100;
const SECONDS: u32 = 12;
const PERIOD: usize = 65_536;

const RIFF_LENGTH_AT: usize = 4;
const DATA_LENGTH_AT: usize = 40;
const UNKNOWN_LENGTH: [u8; 4] = u32::MAX.to_le_bytes();

static NEXT: AtomicU32 = AtomicU32::new(0);

pub(crate) struct Tree {
    root: PathBuf,
}

impl Tree {
    pub(crate) fn new() -> Self {
        let root = env::temp_dir().join(format!(
            "resonate-analysis-{}-{}",
            process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));

        fs::create_dir_all(&root).expect("a scratch tree");
        Self { root }
    }

    pub(crate) fn wave(&self, name: &str, rate: u32, bits: u16, samples: &[i32]) -> MediaLocation {
        let path = self.root.join(name);

        fs::write(&path, wave(rate, bits, samples)).expect("a written fixture");
        MediaLocation::local(path)
    }

    fn streamed_wave(&self, name: &str, rate: u32, samples: &[i32]) -> MediaLocation {
        let mut streamed = wave(rate, 16, samples);

        streamed[RIFF_LENGTH_AT..RIFF_LENGTH_AT + 4].copy_from_slice(&UNKNOWN_LENGTH);
        streamed[DATA_LENGTH_AT..DATA_LENGTH_AT + 4].copy_from_slice(&UNKNOWN_LENGTH);

        let path = self.root.join(name);

        fs::write(&path, streamed).expect("a written fixture");
        MediaLocation::local(path)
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

fn wave(rate: u32, bits: u16, samples: &[i32]) -> Vec<u8> {
    let channels = 2_u16;
    let width = usize::from(bits / 8);
    let block_align = channels * (bits / 8);
    let mut format = Vec::new();

    format.extend_from_slice(&1_u16.to_le_bytes());
    format.extend_from_slice(&channels.to_le_bytes());
    format.extend_from_slice(&rate.to_le_bytes());
    format.extend_from_slice(&(rate * u32::from(block_align)).to_le_bytes());
    format.extend_from_slice(&block_align.to_le_bytes());
    format.extend_from_slice(&bits.to_le_bytes());

    let data: Vec<u8> = samples
        .iter()
        .flat_map(|sample| sample.to_le_bytes().into_iter().take(width))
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

fn noise_up_to(rate: u32, ceiling_hz: f32) -> Vec<f32> {
    let bin_hz = rate as f32 / PERIOD as f32;
    let mut state = 0x2545_f491_u32;
    let mut spectrum = vec![Complex::<f32>::default(); PERIOD];

    for bin in 1..PERIOD / 2 {
        let hz = bin as f32 * bin_hz;

        if hz > ceiling_hz {
            break;
        }

        state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);

        let phase = (state >> 8) as f32 / (1 << 24) as f32 * std::f32::consts::TAU;
        let size = 1.0 / hz.sqrt();

        spectrum[bin] = Complex::from_polar(size, phase);
        spectrum[PERIOD - bin] = spectrum[bin].conj();
    }

    FftPlanner::new()
        .plan_fft_inverse(PERIOD)
        .process(&mut spectrum);

    let peak = spectrum
        .iter()
        .map(|sample| sample.re.abs())
        .fold(0.0, f32::max);
    spectrum
        .iter()
        .map(|sample| sample.re / peak * 0.5)
        .collect()
}

fn music(rate: u32, ceiling_hz: f32, scale: f32) -> Vec<i32> {
    let period = noise_up_to(rate, ceiling_hz);
    (0..(rate * SECONDS) as usize)
        .flat_map(|frame| {
            let left = period[frame % PERIOD];
            let right = period[(frame + PERIOD / 3) % PERIOD];
            [(left * scale) as i32, (right * scale) as i32]
        })
        .collect()
}

#[test]
fn band_limited_noise_reaching_the_top_is_genuine_and_everything_is_drawn() {
    let tree = Tree::new();
    let location = tree.wave("genuine.wav", RATE, 16, &music(RATE, 21_700.0, 32_767.0));
    let analysis =
        analyse(&Sources::local(), &location, None, &Watch::default()).expect("an analysis");
    let study = &analysis.study;

    assert_eq!(
        study.judgement.verdict,
        Verdict::Genuine,
        "{:?}",
        study.judgement
    );
    assert_eq!(study.examined.rate.hz(), RATE);
    assert_eq!(study.examined.channels, 2);
    assert_eq!(study.examined.declared_bits, Some(16));
    assert_eq!(
        study.examined.length,
        Duration::from_secs(u64::from(SECONDS))
    );
    assert_eq!(study.levels.bits_in_use, Some(16));
    assert!(
        (study.levels.peak - 0.5).abs() < 0.01,
        "{}",
        study.levels.peak
    );
    assert!(study.loudness.integrated.is_some());
    assert!(study.print.is_some());

    assert_eq!(analysis.envelope.lanes(), 2);
    assert_eq!(
        analysis.envelope.frames(),
        Frames(u64::from(RATE * SECONDS))
    );
    assert_eq!(analysis.envelope.condensed(1, 300).len(), 300);
    assert!(analysis.spectrogram.columns() > 100);
    assert_eq!(analysis.spectrogram.nyquist_hz(), RATE / 2);

    let painted = analysis
        .spectrogram
        .painted(&Ramp::through(&[[0, 0, 0], [255, 255, 255]]));

    assert_eq!(painted.width as usize, analysis.spectrogram.columns());
}

#[test]
fn a_stereo_file_in_opposite_phase_is_judged_by_what_its_channels_hold() {
    let tree = Tree::new();
    let period = noise_up_to(RATE, 21_700.0);
    let opposed: Vec<i32> = (0..(RATE * SECONDS) as usize)
        .flat_map(|frame| {
            let sample = (period[frame % PERIOD] * 32_767.0) as i32;
            [sample, -sample]
        })
        .collect();

    let location = tree.wave("opposed.wav", RATE, 16, &opposed);

    let study = study(&Sources::local(), &location, None, &Watch::default()).expect("a study");

    assert_eq!(
        study.judgement.verdict,
        Verdict::Genuine,
        "{:?}",
        study.judgement
    );
    assert!(study.spectrum.heard() > Duration::from_secs(10));
}

#[test]
fn a_study_alone_and_the_study_inside_an_analysis_are_one_answer() {
    let tree = Tree::new();
    let mut state = 3_u32;

    let samples: Vec<i32> = (0..RATE * 2 * 3)
        .map(|_| {
            state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            i32::from((state >> 16) as i16) / 4
        })
        .collect();
    let location = tree.wave("noise.wav", RATE, 16, &samples);

    let alone = study(&Sources::local(), &location, None, &Watch::default()).expect("a study");
    let inside =
        analyse(&Sources::local(), &location, None, &Watch::default()).expect("an analysis");

    struct Background;

    impl Watching for Background {
        fn stopped(&self) -> bool {
            false
        }

        fn is_background(&self) -> bool {
            true
        }
    }

    let background =
        study(&Sources::local(), &location, None, &Background).expect("a background study");

    assert_eq!(alone, inside.study);
    assert_eq!(alone, background);
    assert!(!alone.band_peaks.is_silent());
}

#[test]
fn a_print_of_the_head_alone_is_the_print_the_whole_study_took() {
    let tree = Tree::new();
    let location = tree.wave("printed.wav", RATE, 16, &music(RATE, 16_000.0, 20_000.0));
    let studied = study(&Sources::local(), &location, None, &Watch::default())
        .expect("a study")
        .print
        .expect("a studied print");
    let printed = print(&Sources::local(), &location, None, &Watch::default())
        .expect("a print")
        .expect("a printed head");

    assert_eq!(printed.encoded(), studied.encoded());
}

#[test]
fn a_stream_that_declares_no_length_is_printed_as_long_as_it_plays() {
    let tree = Tree::new();
    let rate = 11_025;
    let seconds = 150;
    let period = noise_up_to(rate, 4_000.0);

    let samples: Vec<i32> = (0..(rate * seconds) as usize)
        .flat_map(|frame| {
            let sample = (period[frame % PERIOD] * 20_000.0) as i32;
            [sample, sample]
        })
        .collect();
    let location = tree.streamed_wave("streamed.wav", rate, &samples);

    let printed = print(&Sources::local(), &location, None, &Watch::default())
        .expect("a print")
        .expect("a printed stream");

    assert_eq!(printed.length(), Duration::from_secs(u64::from(seconds)));
}

#[test]
fn a_lone_wall_where_a_128_kbps_mp3_cuts_is_suspect() {
    let tree = Tree::new();
    let location = tree.wave("walled.wav", RATE, 16, &music(RATE, 16_000.0, 32_767.0));
    let study = study(&Sources::local(), &location, None, &Watch::default()).expect("a study");

    assert_eq!(
        study.judgement.verdict,
        Verdict::Suspect,
        "{:?}",
        study.judgement
    );

    let cutoff = study.judgement.cutoff.expect("a wall");

    assert!((15_700..=16_300).contains(&cutoff.hz), "{}", cutoff.hz);
    assert_eq!(study.judgement.lossy_guess(), Some(LossyGuess::Near128));
}

#[test]
fn a_wall_splattered_above_by_clipping_is_still_found() {
    const SPLATTERED_EVERY_THIRD_WINDOW: usize = 3;
    const WINDOW: usize = 4_096;
    const SPLATTER: f32 = 900.0;

    let transcoded = music(RATE, 16_000.0, 20_000.0);
    let mut state = 0x9e37_79b9_u32;

    let splattered: Vec<i32> = transcoded
        .chunks(2)
        .enumerate()
        .flat_map(|(frame, pair)| {
            let burst = (frame / WINDOW).is_multiple_of(SPLATTERED_EVERY_THIRD_WINDOW);
            pair.iter()
                .map(|sample| {
                    state ^= state << 13;
                    state ^= state >> 17;
                    state ^= state << 5;

                    let noise = (state as f32 / u32::MAX as f32 - 0.5) * 2.0 * SPLATTER;
                    if burst {
                        (*sample as f32 + noise) as i32
                    } else {
                        *sample
                    }
                })
                .collect::<Vec<_>>()
        })
        .collect();
    let tree = Tree::new();

    let location = tree.wave("splattered.wav", RATE, 16, &splattered);
    let study = study(&Sources::local(), &location, None, &Watch::default()).expect("a study");

    assert_eq!(
        study.judgement.verdict,
        Verdict::Suspect,
        "{:?}",
        study.judgement
    );

    let cutoff = study.judgement.cutoff.expect("a wall");

    assert!((15_700..=16_300).contains(&cutoff.hz), "{}", cutoff.hz);
}

#[test]
fn sixteen_bit_audio_padded_into_twenty_four_bits_is_fake() {
    let tree = Tree::new();
    let padded: Vec<i32> = music(RATE, 21_700.0, 32_767.0)
        .into_iter()
        .map(|sample| sample << 8)
        .collect();

    let location = tree.wave("padded.wav", RATE, 24, &padded);
    let study = study(&Sources::local(), &location, None, &Watch::default()).expect("a study");

    assert_eq!(study.examined.declared_bits, Some(24));
    assert_eq!(study.judgement.verdict, Verdict::Fake);
    assert!(study.judgement.findings.contains(&Finding::Padded {
        effective: 16,
        declared: 24
    }));
}

#[test]
fn a_short_clip_padded_into_twenty_four_bits_is_not_judged_on_its_padding() {
    const CLIP_FRAMES: usize = 3 * RATE as usize;

    let tree = Tree::new();
    let padded: Vec<i32> = music(RATE, 21_700.0, 32_767.0)
        .into_iter()
        .take(2 * CLIP_FRAMES)
        .map(|sample| sample << 8)
        .collect();

    let location = tree.wave("clip.wav", RATE, 24, &padded);
    let study = study(&Sources::local(), &location, None, &Watch::default()).expect("a study");

    assert_eq!(
        study.judgement.verdict,
        Verdict::NotJudged,
        "{:?}",
        study.judgement
    );
    assert!(study.judgement.findings.contains(&Finding::TooLittleHeard));
    assert!(study.judgement.findings.contains(&Finding::Padded {
        effective: 16,
        declared: 24
    }));
}

#[test]
fn the_wall_of_a_32_khz_file_is_worded_as_its_own_rates_anti_alias_filter() {
    const DAT_RATE: u32 = 32_000;

    let tree = Tree::new();
    let location = tree.wave(
        "dat.wav",
        DAT_RATE,
        16,
        &music(DAT_RATE, 15_000.0, 32_767.0),
    );
    let study = study(&Sources::local(), &location, None, &Watch::default()).expect("a study");

    assert_eq!(
        study.judgement.verdict,
        Verdict::Genuine,
        "{:?}",
        study.judgement
    );

    let wall = study
        .judgement
        .findings
        .iter()
        .find(|finding| matches!(finding, Finding::Wall { .. }))
        .expect("a wall");

    assert!(
        matches!(
            wall,
            Finding::Wall {
                reading: WallReading::AntiAliasFilterOf(rate),
                ..
            } if rate.hz() == DAT_RATE
        ),
        "{wall:?}"
    );
    assert!(
        wall.told()
            .ends_with("where the anti-alias filter of 32 kHz audio stands"),
        "{}",
        wall.told()
    );
}

const AAC_HOP: usize = 1_024;
const AAC_STEP: f64 = 384.0;
const AAC_STEPS_REPEAT_EVERY: usize = 8;
const AAC_LINES_A_STEP: usize = 32;
const LAPLACIAN_SCALE: f64 = 1.2;
const WALLS_HZ: [u32; 4] = [18_000, 19_000, 19_500, 20_500];
const WALL_FOUND_WITHIN_HZ: u32 = 300;
const STUDIES_AT_ONCE: usize = 4;

struct Wandering(u64);

impl Wandering {
    fn next(&mut self) -> f64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 11) as f64 / (1_u64 << 53) as f64
    }

    fn laplacian(&mut self) -> f64 {
        let drawn = self.next() - 0.5;
        -LAPLACIAN_SCALE * drawn.signum() * (1.0 - 2.0 * drawn.abs()).max(f64::MIN_POSITIVE).ln()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Coded {
    Losslessly,
    OnAacSteps,
}

impl Coded {
    fn coefficient(self, wandering: &mut Wandering, line: usize) -> f64 {
        let quarter_steps = (line / AAC_LINES_A_STEP % AAC_STEPS_REPEAT_EVERY) as f64;
        let step = (quarter_steps / 4.0).exp2() * AAC_STEP;
        match self {
            Self::Losslessly => wandering.laplacian() * step,

            Self::OnAacSteps => {
                let level = wandering.laplacian().round();
                level.signum() * level.abs().powf(4.0 / 3.0) * step
            }
        }
    }
}

fn aac_lane(rate: u32, wall_hz: u32, coded: Coded, seed: u64) -> Vec<f64> {
    let span = 2 * AAC_HOP;
    let line_hz = f64::from(rate) / 2.0 / AAC_HOP as f64;
    let lines = ((f64::from(wall_hz) / line_hz) as usize).min(AAC_HOP);
    let frames = (rate * SECONDS) as usize / AAC_HOP;
    let shift = AAC_HOP as f64 / 2.0 + 0.5;
    let scale = (2.0 / AAC_HOP as f64).sqrt();
    let inverse = FftPlanner::<f64>::new().plan_fft_inverse(span);

    let window: Vec<f64> = (0..span)
        .map(|nth| (PI * (nth as f64 + 0.5) / span as f64).sin())
        .collect();
    let turned_in: Vec<Complex<f64>> = (0..AAC_HOP)
        .map(|line| Complex::from_polar(1.0, PI * shift * line as f64 / AAC_HOP as f64))
        .collect();
    let turned_out: Vec<Complex<f64>> = (0..span)
        .map(|nth| Complex::from_polar(1.0, PI * (nth as f64 + shift) / span as f64))
        .collect();

    let mut wandering = Wandering(seed);
    let mut lane = vec![0.0; (frames + 1) * AAC_HOP];
    let mut held = vec![Complex::<f64>::default(); span];

    for frame in 0..frames {
        held.fill(Complex::default());

        for (line, turn) in turned_in.iter().enumerate().take(lines) {
            held[line] = turn * coded.coefficient(&mut wandering, line);
        }

        inverse.process(&mut held);

        for (nth, sample) in lane[frame * AAC_HOP..frame * AAC_HOP + span]
            .iter_mut()
            .enumerate()
        {
            *sample += (turned_out[nth] * held[nth]).re * scale * window[nth];
        }
    }
    lane
}

fn aac_decoded(rate: u32, wall_hz: u32, coded: Coded) -> Vec<i32> {
    let left = aac_lane(rate, wall_hz, coded, 11);
    let right = aac_lane(rate, wall_hz, coded, 23);
    left.iter()
        .zip(&right)
        .flat_map(|(left, right)| [left.round() as i32, right.round() as i32])
        .collect()
}

fn studied_together(locations: &[MediaLocation]) -> Vec<Study> {
    locations
        .chunks(STUDIES_AT_ONCE)
        .flat_map(|together| {
            thread::scope(|scope| {
                let studying: Vec<_> = together
                    .iter()
                    .map(|location| {
                        scope.spawn(move || {
                            study(&Sources::local(), location, None, &Watch::default())
                                .expect("a study")
                        })
                    })
                    .collect();
                studying
                    .into_iter()
                    .map(|study| study.join().expect("a study that finished"))
                    .collect::<Vec<_>>()
            })
        })
        .collect()
}

fn on_aac_steps(study: &Study) -> bool {
    study.judgement.findings.iter().any(|finding| {
        matches!(
            finding,
            Finding::QuantiserSteps {
                coding: Coding::Aac,
                resampled_from: None,
                ..
            }
        )
    })
}

fn lone_walls_are_suspect_and_walls_on_a_codecs_steps_are_fake_at(rate: u32) {
    let tree = Tree::new();
    let pairs: Vec<(u32, Coded)> = WALLS_HZ
        .into_iter()
        .flat_map(|wall_hz| [(wall_hz, Coded::Losslessly), (wall_hz, Coded::OnAacSteps)])
        .collect();

    let locations: Vec<MediaLocation> = pairs
        .iter()
        .map(|(wall_hz, coded)| {
            tree.wave(
                &format!("{rate}-{wall_hz}-{coded:?}.wav"),
                rate,
                16,
                &aac_decoded(rate, *wall_hz, *coded),
            )
        })
        .collect();
    let studies = studied_together(&locations);

    for ((wall_hz, coded), study) in pairs.iter().zip(&studies) {
        let judgement = &study.judgement;
        let cutoff = judgement.cutoff.expect("a wall");

        assert!(
            cutoff.hz.abs_diff(*wall_hz) <= WALL_FOUND_WITHIN_HZ,
            "{rate} Hz, walled at {wall_hz} Hz {coded:?}: {judgement:?}"
        );
        match coded {
            Coded::Losslessly => {
                assert_eq!(
                    judgement.verdict,
                    Verdict::Suspect,
                    "{rate} Hz, walled at {wall_hz} Hz {coded:?}: {judgement:?}"
                );
                assert!(
                    !on_aac_steps(study),
                    "{rate} Hz, {wall_hz} Hz: {judgement:?}"
                );
            }

            Coded::OnAacSteps => {
                assert_eq!(
                    judgement.verdict,
                    Verdict::Fake,
                    "{rate} Hz, walled at {wall_hz} Hz {coded:?}: {judgement:?}"
                );
                assert!(
                    on_aac_steps(study),
                    "{rate} Hz, {wall_hz} Hz: {judgement:?}"
                );
            }
        }
    }
}

#[test]
fn lone_walls_at_cd_rate_are_suspect_and_the_same_walls_on_aacs_steps_are_fake() {
    lone_walls_are_suspect_and_walls_on_a_codecs_steps_are_fake_at(44_100);
}

#[test]
fn lone_walls_at_48_khz_are_suspect_and_the_same_walls_on_aacs_steps_are_fake() {
    lone_walls_are_suspect_and_walls_on_a_codecs_steps_are_fake_at(48_000);
}

#[test]
fn lone_walls_at_96_khz_are_suspect_and_the_same_walls_on_aacs_steps_are_fake() {
    lone_walls_are_suspect_and_walls_on_a_codecs_steps_are_fake_at(96_000);
}

#[test]
fn a_cut_is_analysed_alone_and_a_stopped_watch_ends_the_pass() {
    let tree = Tree::new();
    let location = tree.wave("whole.wav", RATE, 16, &music(RATE, 21_700.0, 32_767.0));
    let span = FrameSpan::between(Frames(u64::from(RATE)), Frames(u64::from(RATE) * 3));
    let watch = Watch::default();

    let cut = study(&Sources::local(), &location, Some(span), &watch).expect("a study");

    assert_eq!(cut.examined.length, Duration::from_secs(2));
    assert_eq!(watch.share(), Some(1.0));

    let stopped = Watch::default();

    stopped.stop();

    assert!(matches!(
        study(&Sources::local(), &location, None, &stopped),
        Err(Error::Stopped)
    ));
    assert!(stopped.stopped());
}

const BOOSTED_AT_HZ: f64 = 100.0;
const BOOST_DB: f64 = 6.0;
const SOUNDED_ELSEWHERE_HZ: f64 = 5_000.0;
const WITHIN_DB: f64 = 0.4;

fn boosting_the_bass() -> Arc<Profile> {
    let boost = Band::new(
        BandKind::Peaking,
        Frequency::from_hertz(BOOSTED_AT_HZ).expect("in range"),
        BandGain::from_decibels(BOOST_DB).expect("in range"),
        Q::from_units(1.0).expect("in range"),
    );
    Arc::new(Profile::new(Preamp::NONE, vec![boost]).expect("a profile in range"))
}

const FADE_SECONDS: f64 = 0.1;

fn faded(position: f64) -> f64 {
    let fade = (position / FADE_SECONDS).clamp(0.0, 1.0);
    0.5 - 0.5 * (std::f64::consts::PI * fade).cos()
}

fn tone(hertz: f64, amplitude: f64) -> Vec<i32> {
    let frames = (RATE * 3) as usize;
    (0..frames)
        .flat_map(|frame| {
            let seconds = frame as f64 / f64::from(RATE);
            let left = frames as f64 / f64::from(RATE) - seconds;

            let envelope = faded(seconds).min(faded(left));
            let phase = std::f64::consts::TAU * hertz * seconds;

            let sample = (phase.sin() * amplitude * envelope * 32_767.0) as i32;
            [sample, sample]
        })
        .collect()
}

fn peak_db_through(profile: &Arc<Profile>, location: &MediaLocation) -> f64 {
    peak_db_through_chain(&Applied::from(Arc::clone(profile)), location)
}

fn peak_db_through_chain(applied: &Applied, location: &MediaLocation) -> f64 {
    let peak = peak_through(
        &Sources::local(),
        location,
        None,
        applied,
        &Watch::default(),
    )
    .expect("a measured peak");
    20.0 * peak.log10()
}

#[test]
fn a_boost_where_the_music_has_no_energy_needs_less_preamp_than_the_curve_alone_says() {
    let tree = Tree::new();
    let profile = boosting_the_bass();
    let modelled = profile.fitted_preamp(SampleRate::HZ_44100).decibels();
    let elsewhere = tree.wave("elsewhere.wav", RATE, 16, &tone(SOUNDED_ELSEWHERE_HZ, 0.8));

    let peak = peak_db_through(&profile, &elsewhere);

    assert!(modelled < -BOOST_DB + WITHIN_DB, "{modelled}");
    assert!((peak - 20.0 * 0.8_f64.log10()).abs() < WITHIN_DB, "{peak}");
    assert!(peak < 0.0, "{peak}");
}

#[test]
fn a_boost_where_the_music_has_energy_costs_the_headroom_the_boost_takes() {
    let tree = Tree::new();
    let profile = boosting_the_bass();
    let on_the_boost = tree.wave("on-the-boost.wav", RATE, 16, &tone(BOOSTED_AT_HZ, 0.8));

    let peak = peak_db_through(&profile, &on_the_boost);

    let expected = 20.0 * 0.8_f64.log10() + BOOST_DB;

    assert!(
        (peak - expected).abs() < WITHIN_DB,
        "{peak} against {expected}"
    );
}

#[test]
fn music_peaking_at_full_scale_on_the_boost_is_fitted_as_the_curve_alone_is() {
    let tree = Tree::new();
    let profile = boosting_the_bass();
    let modelled = profile.fitted_preamp(SampleRate::HZ_44100).decibels();
    let loud = tree.wave("loud.wav", RATE, 16, &tone(BOOSTED_AT_HZ, 0.9999));

    let measured = Preamp::holding_under_full_scale(peak_db_through(&profile, &loud)).decibels();

    assert!(
        (measured - modelled).abs() < WITHIN_DB,
        "{measured} against {modelled}"
    );
}

const FRAMES_AT_A_TIME: usize = 4_096;

fn peak_through_the_chain_on_one_thread(
    samples: &[i32],
    profile: &Arc<Profile>,
    correction: Option<Arc<Impulse>>,
) -> f64 {
    let rate = SampleRate::HZ_44100;
    let spec = StreamSpec::new(rate, ChannelLayout::Stereo, SampleFormat::F32);
    let mut stage = Equaliser::new(profile.at_rate(rate), rate);

    stage
        .prepare(spec, FRAMES_AT_A_TIME)
        .expect("a prepared stage");

    let mut convolver = correction.map(|impulse| {
        let mut convolver = Convolver::new(impulse);

        convolver
            .prepare(spec, FRAMES_AT_A_TIME)
            .expect("a prepared convolver");
        convolver
    });
    let mut meter = TruePeakMeter::at(rate, NonZeroUsize::new(2).expect("two channels"));

    let mut equalise = |input: &[f64], meter: &mut TruePeakMeter| {
        let mut shaped = vec![0.0; input.len()];

        stage.process(input, &mut shaped);

        let narrowed: Vec<f32> = shaped.iter().map(|sample| *sample as f32).collect();

        meter.note(&narrowed);
    };

    for piece in samples.chunks(FRAMES_AT_A_TIME * 2) {
        let widened: Vec<f64> = piece
            .iter()
            .map(|sample| f64::from(*sample as f32 / 32_768.0))
            .collect();
        match convolver.as_mut() {
            Some(convolver) => {
                let mut corrected = vec![0.0; widened.len()];

                convolver.process(&widened, &mut corrected);
                equalise(&corrected, &mut meter);
            }

            None => equalise(&widened, &mut meter),
        }
    }

    if let Some(convolver) = convolver.as_mut() {
        loop {
            let mut corrected = vec![0.0; FRAMES_AT_A_TIME * 2];

            let flushed = convolver.flush(&mut corrected);

            if flushed == 0 {
                break;
            }

            corrected.truncate(flushed * 2);
            equalise(&corrected, &mut meter);
        }
    }
    meter.finish()
}

#[test]
fn a_peak_read_in_stages_on_threads_is_the_peak_read_through_the_chain_on_one() {
    let tree = Tree::new();
    let samples = kick_hat_bass_and_pads();

    let location = tree.wave("staged.wav", RATE, 16, &samples);
    let profile = boosting_the_bass();

    let bare = peak_through(
        &Sources::local(),
        &location,
        None,
        &Applied::from(Arc::clone(&profile)),
        &Watch::default(),
    )
    .expect("a peak");

    assert_eq!(
        bare.to_bits(),
        peak_through_the_chain_on_one_thread(&samples, &profile, None).to_bits()
    );

    for (correction, impulse) in corrections() {
        let applied = Applied::from(Arc::clone(&profile)).corrected_by(Some(impulse.clone()));
        let staged = peak_through(
            &Sources::local(),
            &location,
            None,
            &applied,
            &Watch::default(),
        )
        .expect("a peak");

        assert_eq!(
            staged.to_bits(),
            peak_through_the_chain_on_one_thread(&samples, &profile, Some(impulse)).to_bits(),
            "{correction}"
        );
    }
}

#[test]
fn the_fit_over_several_cuts_holds_the_loudest_and_counts_what_could_not_be_read() {
    let tree = Tree::new();
    let profile = boosting_the_bass();
    let quiet = tree.wave("quiet.wav", RATE, 16, &tone(SOUNDED_ELSEWHERE_HZ, 0.3));
    let loud = tree.wave("loud.wav", RATE, 16, &tone(BOOSTED_AT_HZ, 0.8));
    let missing = MediaLocation::local(tree.root.join("missing.wav"));

    let cuts: Vec<Cut> = [quiet, loud.clone(), missing]
        .into_iter()
        .map(|location| Cut {
            location,
            span: None,
        })
        .collect();

    let loudest = loudest_through(
        &Sources::local(),
        &cuts,
        &Applied::from(Arc::clone(&profile)),
        &Watch::default(),
    )
    .expect("a measured set");

    assert_eq!(loudest.measured, 2);
    assert_eq!(loudest.passed_over, 1);

    let alone = peak_db_through(&profile, &loud);

    assert!((loudest.peak_db().expect("a peak") - alone).abs() < 0.01);
    assert_eq!(
        loudest.fitted_preamp(),
        Some(Preamp::holding_under_full_scale(alone))
    );
}

#[test]
fn a_stopped_watch_ends_the_fit_and_nothing_measured_fits_nothing() {
    let tree = Tree::new();
    let profile = boosting_the_bass();
    let loud = tree.wave("loud.wav", RATE, 16, &tone(BOOSTED_AT_HZ, 0.8));
    let cuts = [Cut {
        location: loud,
        span: None,
    }];

    let stopped = Watch::default();

    stopped.stop();

    assert!(matches!(
        loudest_through(
            &Sources::local(),
            &cuts,
            &Applied::from(Arc::clone(&profile)),
            &stopped
        ),
        Err(Error::Stopped)
    ));

    let nothing = loudest_through(
        &Sources::local(),
        &[],
        &Applied::from(profile),
        &Watch::default(),
    )
    .expect("an empty set");

    assert_eq!(nothing.fitted_preamp(), None);
}

fn peak_db_bounded_from_the_kept_bands(profile: &Arc<Profile>, location: &MediaLocation) -> f64 {
    let figures =
        band_figures(&Sources::local(), location, None, &Watch::default()).expect("band figures");
    decibels_of_the_bound(&gains_under(profile), &figures.peaks)
}

const STEPS_A_DECIBEL_OF_A_LEVEL: f64 = 2.0;

fn peak_db_estimated_from_the_kept_levels(profile: &Arc<Profile>, location: &MediaLocation) -> f64 {
    let studied = study(&Sources::local(), location, None, &Watch::default()).expect("a study");
    let levels = BandLevels::of(&studied.spectrum);
    let at_the_rate = profile.at_rate(SampleRate::HZ_44100);

    let (shaped, heard) =
        levels
            .as_bytes()
            .iter()
            .enumerate()
            .fold((0.0, 0.0), |(shaped, heard), (band, step)| {
                if *step == u8::MAX {
                    return (shaped, heard);
                }

                let amplitude = 10_f64.powf(-f64::from(*step) / STEPS_A_DECIBEL_OF_A_LEVEL / 20.0);
                let (from, to) = span_of_band(band);

                let decibels = at_the_rate.peak_db_between(from, to, SampleRate::HZ_44100);
                let gain = if decibels.is_finite() {
                    10_f64.powf(decibels / 20.0)
                } else {
                    1.0
                };
                (shaped + amplitude * gain, heard + amplitude)
            });
    20.0 * (f64::from(studied.loudness.true_peak) * shaped / heard).log10()
}

#[test]
fn the_bands_measured_alone_are_the_bands_a_study_keeps() {
    let tree = Tree::new();
    let music = tree.wave("music.wav", RATE, 16, &tone(BOOSTED_AT_HZ, 0.8));

    let alone = band_figures(&Sources::local(), &music, None, &Watch::default())
        .expect("bands measured alone");
    let studied = study(&Sources::local(), &music, None, &Watch::default()).expect("a study");

    assert_eq!(alone, studied.band_figures());
    assert_eq!(alone.levels, BandLevels::of(&studied.spectrum));
    assert!(!alone.levels.is_silent());
    assert!(!alone.peaks.is_silent());
}

#[test]
fn a_stopped_watch_ends_the_measure_of_the_bands() {
    let tree = Tree::new();
    let music = tree.wave("music.wav", RATE, 16, &tone(BOOSTED_AT_HZ, 0.8));
    let stopped = Watch::default();

    stopped.stop();

    assert!(matches!(
        band_figures(&Sources::local(), &music, None, &stopped),
        Err(Error::Stopped)
    ));
}

#[test]
fn music_sounding_on_the_boost_is_bounded_by_its_bands_as_the_decode_measures_it() {
    let tree = Tree::new();
    let profile = boosting_the_bass();
    let on_the_boost = tree.wave("on-the-boost.wav", RATE, 16, &tone(BOOSTED_AT_HZ, 0.8));

    let bounded = peak_db_bounded_from_the_kept_bands(&profile, &on_the_boost);
    let decoded = peak_db_through(&profile, &on_the_boost);

    assert!(bounded >= decoded - 0.01, "{bounded} under {decoded}");
    assert!(bounded < decoded + 1.0, "{bounded} against {decoded}");
}

#[test]
fn music_sounding_away_from_the_boost_is_bounded_by_its_bands_as_the_decode_measures_it() {
    let tree = Tree::new();
    let profile = boosting_the_bass();
    let elsewhere = tree.wave("elsewhere.wav", RATE, 16, &tone(SOUNDED_ELSEWHERE_HZ, 0.8));

    let bounded = peak_db_bounded_from_the_kept_bands(&profile, &elsewhere);
    let decoded = peak_db_through(&profile, &elsewhere);

    assert!(bounded >= decoded - 0.01, "{bounded} under {decoded}");
    assert!(bounded < decoded + 0.5, "{bounded} against {decoded}");
    assert!(bounded < 0.0, "{bounded}");
}

fn bass_bursts_over_a_steady_tone() -> Vec<i32> {
    let bursts_at = [0.5, 1.5, 2.5];
    let burst_seconds = 0.04;
    (0..(RATE * 3) as usize)
        .flat_map(|frame| {
            let seconds = frame as f64 / f64::from(RATE);
            let steady = (std::f64::consts::TAU * SOUNDED_ELSEWHERE_HZ * seconds).sin() * 0.3;
            let burst: f64 = bursts_at
                .iter()
                .map(|at| {
                    let into = (seconds - at) / burst_seconds;

                    if !(0.0..1.0).contains(&into) {
                        return 0.0;
                    }

                    let swell = (std::f64::consts::PI * into).sin().powi(2);
                    swell * (std::f64::consts::TAU * 110.0 * seconds).sin() * 0.6
                })
                .sum();

            let sample = ((steady + burst) * 32_767.0) as i32;
            [sample, sample]
        })
        .collect()
}

#[test]
fn a_song_whose_peaks_gather_in_a_boosted_band_passes_the_estimate_and_not_the_bound() {
    let tree = Tree::new();
    let profile = boosting_the_bass();
    let gathered = tree.wave("gathered.wav", RATE, 16, &bass_bursts_over_a_steady_tone());

    let decoded = peak_db_through(&profile, &gathered);
    let estimated = peak_db_estimated_from_the_kept_levels(&profile, &gathered);
    let bounded = peak_db_bounded_from_the_kept_bands(&profile, &gathered);

    assert!(
        estimated < decoded - 1.0,
        "{estimated} against {decoded}: the estimate was meant to fall short"
    );
    assert!(bounded >= decoded - 0.01, "{bounded} under {decoded}");
    assert!(
        Preamp::holding_under_full_scale(bounded).decibels()
            <= Preamp::holding_under_full_scale(decoded).decibels()
    );
    assert!(
        Preamp::holding_under_full_scale(estimated).decibels()
            > Preamp::holding_under_full_scale(decoded).decibels()
    );
}

fn shaped(bands: &[(BandKind, f64, f64, f64)]) -> Arc<Profile> {
    let bands = bands
        .iter()
        .map(|(kind, hertz, decibels, q)| {
            Band::new(
                *kind,
                Frequency::from_hertz(*hertz).expect("in range"),
                BandGain::from_decibels(*decibels).expect("in range"),
                Q::from_units(*q).expect("in range"),
            )
        })
        .collect();
    Arc::new(Profile::new(Preamp::NONE, bands).expect("a profile in range"))
}

fn two_tones_beating() -> Vec<i32> {
    (0..(RATE * 3) as usize)
        .flat_map(|frame| {
            let seconds = frame as f64 / f64::from(RATE);
            let envelope = faded(seconds).min(faded(3.0 - seconds));
            let low = (std::f64::consts::TAU * 63.0 * seconds).sin() * 0.45;
            let high = (std::f64::consts::TAU * 2_500.0 * seconds).sin() * 0.4;

            let sample = ((low + high) * envelope * 32_767.0) as i32;
            [sample, sample]
        })
        .collect()
}

fn noise_between_fades() -> Vec<i32> {
    let mut samples = music(RATE, 18_000.0, 14_000.0);

    let frames = samples.len() / 2;

    for frame in 0..frames {
        let seconds = frame as f64 / f64::from(RATE);
        let envelope = faded(seconds).min(faded(SECONDS as f64 - seconds));

        for sample in &mut samples[frame * 2..frame * 2 + 2] {
            *sample = (f64::from(*sample) * envelope) as i32;
        }
    }
    samples
}

fn kick_hat_bass_and_pads() -> Vec<i32> {
    let mut state = 0x1234_5678_u32;
    let mut hiss = 0.0_f64;
    (0..(RATE * 4) as usize)
        .flat_map(|frame| {
            let seconds = frame as f64 / f64::from(RATE);
            let beat = seconds % 0.5;
            let kick = (std::f64::consts::TAU * (50.0 + 60.0 * (-beat * 30.0).exp()) * beat).sin()
                * (-beat * 12.0).exp()
                * 0.5;

            state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);

            let white = f64::from(state >> 8) / f64::from(1_u32 << 24) - 0.5;
            let off = (seconds + 0.25) % 0.5;

            let hat = (white - hiss) * (-off * 60.0).exp() * 0.4;

            hiss = white;

            let bass = (std::f64::consts::TAU * 82.0 * seconds).sin() * 0.15;
            let pad = [330.0, 415.0, 494.0, 1_250.0, 2_600.0]
                .iter()
                .map(|hertz| (std::f64::consts::TAU * hertz * seconds).sin() * 0.06)
                .sum::<f64>();
            let envelope = faded(seconds).min(faded(4.0 - seconds));

            let sample = ((kick + hat + bass + pad) * envelope * 32_767.0) as i32;
            [sample, sample]
        })
        .collect()
}

fn clicks() -> Vec<i32> {
    (0..(RATE * 2) as usize)
        .flat_map(|frame| {
            let sample = match frame % 11_025 {
                0 => 26_000,
                1 => -20_000,
                _ => 0,
            };
            [sample, sample]
        })
        .collect()
}

fn octaves(gains: [f64; 10]) -> Arc<Profile> {
    let centres = [
        31.25, 62.5, 125.0, 250.0, 500.0, 1_000.0, 2_000.0, 4_000.0, 8_000.0, 16_000.0,
    ];
    shaped(
        &centres
            .iter()
            .zip(gains)
            .map(|(hertz, gain)| (BandKind::Peaking, *hertz, gain, std::f64::consts::SQRT_2))
            .collect::<Vec<_>>(),
    )
}

fn bounded_under(applied: &Applied) -> BandGains {
    BandGains::of(applied, SampleRate::HZ_44100).expect("a bound under the chain")
}

fn gains_under(profile: &Arc<Profile>) -> BandGains {
    bounded_under(&Applied::from(Arc::clone(profile)))
}

fn decibels_of_the_bound(gains: &BandGains, peaks: &BandPeaks) -> f64 {
    20.0 * gains.bound(peaks).log10()
}

#[test]
fn the_bound_holds_over_what_the_decode_measures_whatever_the_curve_and_where_the_music_sounds() {
    let tree = Tree::new();
    let songs = [
        (
            "tone",
            tree.wave("tone.wav", RATE, 16, &tone(BOOSTED_AT_HZ, 0.8)),
        ),
        (
            "high tone",
            tree.wave("high.wav", RATE, 16, &tone(SOUNDED_ELSEWHERE_HZ, 0.8)),
        ),
        (
            "bursts",
            tree.wave("bursts.wav", RATE, 16, &bass_bursts_over_a_steady_tone()),
        ),
        (
            "beats",
            tree.wave("beats.wav", RATE, 16, &two_tones_beating()),
        ),
        (
            "noise",
            tree.wave("noise.wav", RATE, 16, &noise_between_fades()),
        ),
        (
            "a band",
            tree.wave("band.wav", RATE, 16, &kick_hat_bass_and_pads()),
        ),
        ("clicks", tree.wave("clicks.wav", RATE, 16, &clicks())),
    ];
    let curves = [
        ("a bass boost", boosting_the_bass()),
        (
            "a narrow boost",
            shaped(&[(BandKind::Peaking, 63.0, 8.0, 4.0)]),
        ),
        (
            "a low shelf",
            shaped(&[(BandKind::LowShelf, 200.0, 6.0, 0.7)]),
        ),
        (
            "a high shelf",
            shaped(&[(BandKind::HighShelf, 4_000.0, 5.0, 0.7)]),
        ),
        (
            "boosts and cuts",
            shaped(&[
                (BandKind::Peaking, 80.0, 5.0, 1.0),
                (BandKind::Peaking, 800.0, -4.0, 1.5),
                (BandKind::Peaking, 2_500.0, 6.0, 2.0),
                (BandKind::HighPass, 30.0, 0.0, 0.7),
            ]),
        ),
        (
            "a smile",
            octaves([6.0, 5.0, 3.0, 1.0, -1.0, -1.0, 1.0, 3.0, 5.0, 6.0]),
        ),
        (
            "a ragged curve",
            octaves([4.0, -3.0, 5.0, -2.0, 3.0, -4.0, 6.0, -1.0, 4.0, -3.0]),
        ),
        (
            "a tilt",
            octaves([-4.0, -3.0, -2.0, -1.0, 0.0, 1.0, 2.0, 3.0, 4.0, 5.0]),
        ),
        (
            "a ringing low boost",
            shaped(&[(BandKind::Peaking, 40.0, 10.0, 12.0)]),
        ),
        (
            "a narrow treble boost",
            shaped(&[(BandKind::Peaking, 9_000.0, 9.0, 6.0)]),
        ),
        (
            "a deep notch beside a boost",
            shaped(&[
                (BandKind::Notch, 1_000.0, 0.0, 2.0),
                (BandKind::Peaking, 1_400.0, 6.0, 3.0),
            ]),
        ),
        (
            "a turned phase",
            shaped(&[
                (BandKind::AllPass, 300.0, 0.0, 4.0),
                (BandKind::AllPass, 3_000.0, 0.0, 4.0),
                (BandKind::Peaking, 300.0, 4.0, 1.0),
            ]),
        ),
        (
            "a phase turned and nothing else",
            shaped(&[
                (BandKind::AllPass, 300.0, 0.0, 4.0),
                (BandKind::AllPass, 3_000.0, 0.0, 4.0),
            ]),
        ),
        (
            "a low pass",
            shaped(&[(BandKind::LowPass, 2_000.0, 0.0, 2.0)]),
        ),
    ];

    let bounds: Vec<BandGains> = curves
        .par_iter()
        .map(|(_, profile)| gains_under(profile))
        .collect();

    let peaks: Vec<BandPeaks> = songs
        .iter()
        .map(|(_, location)| {
            band_figures(&Sources::local(), location, None, &Watch::default())
                .expect("band figures")
                .peaks
        })
        .collect();

    let checks: Vec<_> = songs
        .iter()
        .zip(&peaks)
        .flat_map(|((song, location), song_peaks)| {
            curves
                .iter()
                .zip(&bounds)
                .map(move |((curve, profile), gains)| {
                    (*song, location, song_peaks, *curve, profile, gains)
                })
        })
        .collect();

    checks
        .par_iter()
        .for_each(|(song, location, song_peaks, curve, profile, gains)| {
            let decoded = peak_db_through(profile, location);
            let bounded = decibels_of_the_bound(gains, song_peaks);

            assert!(
                bounded >= decoded - 0.02,
                "{song} under {curve}: {bounded} under {decoded}"
            );
        });
}

fn corrections() -> Vec<(&'static str, Arc<Impulse>)> {
    let rate = SampleRate::HZ_44100;
    let impulse = |taps: Vec<f64>| Arc::new(Impulse::new(rate, vec![taps]).expect("an impulse"));
    let mut seed = 0x5eed_u64;

    let dispersive: Vec<f64> = (0..2_000)
        .map(|at| {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;

            let noise = (seed >> 11) as f64 / (1_u64 << 53) as f64 - 0.5;
            noise * (-(at as f64) / 300.0).exp() * 0.6
        })
        .collect();
    let mut echoing = vec![0.0; 2_206];

    echoing[0] = 0.7;
    echoing[2_205] = 0.5;

    let mut held_back = vec![0.0; 13_231];

    held_back[0] = 0.4;
    held_back[13_230] = 0.9;
    vec![
        ("a pair of taps boosting the bass", impulse(vec![1.0, 1.0])),
        ("a pair of taps cutting the treble", impulse(vec![0.5, 0.5])),
        ("a net cut of twenty decibels", impulse(vec![0.1])),
        (
            "a net cut with a ripple",
            impulse(vec![0.1, 0.05, -0.04, 0.03]),
        ),
        ("an echo", impulse(echoing)),
        ("a dispersive burst", impulse(dispersive)),
        ("a response held back past a moment", impulse(held_back)),
        (
            "a linear phase low pass",
            impulse(low_pass_taps(2_000.0, 255)),
        ),
        (
            "a linear phase lift of the bass a third of a second long",
            impulse(lifting_the_bass_in_linear_phase(LIFTED_OVER_TAPS)),
        ),
    ]
}

const LIFTED_OVER_TAPS: usize = 16_383;

fn lifting_the_bass_in_linear_phase(taps: usize) -> Vec<f64> {
    let centre = taps / 2;
    low_pass_taps(200.0, taps)
        .into_iter()
        .enumerate()
        .map(|(at, tap)| if at == centre { tap + 1.0 } else { tap })
        .collect()
}

fn bass_then_treble() -> Vec<i32> {
    (0..(RATE * 4) as usize)
        .flat_map(|frame| {
            let seconds = frame as f64 / f64::from(RATE);
            let low = if seconds < 1.5 {
                (std::f64::consts::TAU * BOOSTED_AT_HZ * seconds).sin()
                    * 0.45
                    * faded(seconds).min(faded(1.5 - seconds))
            } else {
                0.0
            };
            let high = if seconds >= 2.5 {
                (std::f64::consts::TAU * SOUNDED_ELSEWHERE_HZ * seconds).sin()
                    * 0.9
                    * faded(seconds - 2.5).min(faded(4.0 - seconds))
            } else {
                0.0
            };

            let sample = ((low + high) * 32_767.0) as i32;
            [sample, sample]
        })
        .collect()
}

fn low_pass_taps(cutoff_hz: f64, taps: usize) -> Vec<f64> {
    let centre = (taps / 2) as f64;
    let cutoff = cutoff_hz / f64::from(RATE);
    (0..taps)
        .map(|at| {
            let offset = at as f64 - centre;
            let sinc = if offset == 0.0 {
                2.0 * cutoff
            } else {
                (std::f64::consts::TAU * cutoff * offset).sin() / (std::f64::consts::PI * offset)
            };
            let window = 0.5 - 0.5 * (std::f64::consts::TAU * at as f64 / (taps - 1) as f64).cos();
            sinc * window
        })
        .collect()
}

#[test]
fn the_bound_still_holds_over_what_the_decode_measures_with_a_correction_in_the_chain() {
    let tree = Tree::new();
    let songs = [
        (
            "tone",
            tree.wave("tone.wav", RATE, 16, &tone(BOOSTED_AT_HZ, 0.8)),
        ),
        (
            "bursts",
            tree.wave("bursts.wav", RATE, 16, &bass_bursts_over_a_steady_tone()),
        ),
        (
            "noise",
            tree.wave("noise.wav", RATE, 16, &noise_between_fades()),
        ),
        (
            "a band",
            tree.wave("band.wav", RATE, 16, &kick_hat_bass_and_pads()),
        ),
        ("clicks", tree.wave("clicks.wav", RATE, 16, &clicks())),
        (
            "bass then treble",
            tree.wave("apart.wav", RATE, 16, &bass_then_treble()),
        ),
    ];
    let curves = [
        ("no curve", Arc::new(Profile::flat())),
        ("a bass boost", boosting_the_bass()),
        (
            "boosts and cuts",
            shaped(&[
                (BandKind::Peaking, 80.0, 5.0, 1.0),
                (BandKind::Peaking, 800.0, -4.0, 1.5),
                (BandKind::Peaking, 2_500.0, 6.0, 2.0),
            ]),
        ),
        (
            "a ringing low boost",
            shaped(&[(BandKind::Peaking, 40.0, 10.0, 12.0)]),
        ),
    ];

    let chain_inputs: Vec<(&str, &str, Applied)> = corrections()
        .into_iter()
        .flat_map(|(correction, impulse)| {
            curves.iter().map(move |(curve, profile)| {
                let applied =
                    Applied::from(Arc::clone(profile)).corrected_by(Some(impulse.clone()));
                (correction, *curve, applied)
            })
        })
        .collect();

    let chains: Vec<(&str, &str, Applied, BandGains)> = chain_inputs
        .into_par_iter()
        .map(|(correction, curve, applied)| {
            let gains = bounded_under(&applied);
            (correction, curve, applied, gains)
        })
        .collect();

    let peaks: Vec<BandPeaks> = songs
        .iter()
        .map(|(_, location)| {
            band_figures(&Sources::local(), location, None, &Watch::default())
                .expect("band figures")
                .peaks
        })
        .collect();

    let checks: Vec<_> = songs
        .iter()
        .zip(&peaks)
        .flat_map(|((song, location), song_peaks)| {
            chains
                .iter()
                .map(move |(correction, curve, applied, gains)| {
                    (
                        *song,
                        location,
                        song_peaks,
                        *correction,
                        *curve,
                        applied,
                        gains,
                    )
                })
        })
        .collect();

    checks.par_iter().for_each(
        |(song, location, song_peaks, correction, curve, applied, gains)| {
            let decoded = peak_db_through_chain(applied, location);
            let bounded = decibels_of_the_bound(gains, song_peaks);

            assert!(
                bounded >= decoded - 0.02,
                "{song} under {curve} and {correction}: {bounded} under {decoded}"
            );
        },
    );
}

const ADVERSARY_FRAMES: usize = 2 * RATE as usize;

const CHIRPS_A_SWEEP_APART: f64 = 4.0;

fn stereo_of(samples: impl Iterator<Item = f64>) -> Vec<i32> {
    samples
        .flat_map(|sample| {
            let word = (sample.clamp(-1.0, 1.0) * 32_767.0) as i32;
            [word, word]
        })
        .collect()
}

struct Churning(u32);

impl Churning {
    fn white(&mut self) -> f64 {
        self.0 = self.0.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        f64::from(self.0 >> 8) / f64::from(1_u32 << 23) - 1.0
    }
}

fn hats_alone() -> Vec<i32> {
    let mut churning = Churning(0x51ed);
    let mut before = 0.0;
    stereo_of((0..ADVERSARY_FRAMES).map(|frame| {
        let seconds = frame as f64 / f64::from(RATE);
        let white = churning.white();

        let hat = (white - before) * (-(seconds % 0.25) * 60.0).exp() * 0.45;

        before = white;
        hat
    }))
}

fn noise_clipped_as_a_loud_master_is() -> Vec<i32> {
    let mut churning = Churning(0xc11b);
    let mut low = 0.0;
    stereo_of((0..ADVERSARY_FRAMES).map(|_| {
        let white = churning.white();

        low += (white - low) * 0.03;
        (low * 6.0 + white * 0.5).clamp(-0.95, 0.95)
    }))
}

fn chirps(from_hz: f64, to_hz: f64, sweep: f64) -> Vec<i32> {
    stereo_of((0..ADVERSARY_FRAMES).map(|frame| {
        let seconds = (frame as f64 / f64::from(RATE)) % (CHIRPS_A_SWEEP_APART * sweep);

        if seconds >= sweep {
            return 0.0;
        }

        let rising = (to_hz / from_hz).ln() / sweep;
        let phase = std::f64::consts::TAU * from_hz * ((rising * seconds).exp() - 1.0) / rising;
        phase.sin() * 0.8 * (std::f64::consts::PI * seconds / sweep).sin().powi(2)
    }))
}

fn tones_squared_off() -> Vec<i32> {
    stereo_of((0..ADVERSARY_FRAMES).map(|frame| {
        let seconds = frame as f64 / f64::from(RATE);
        let sum: f64 = [55.0, 220.0, 880.0, 3_520.0, 14_080.0]
            .iter()
            .map(|hertz| (std::f64::consts::TAU * hertz * seconds).sin())
            .sum();
        (sum * 0.6).clamp(-0.9, 0.9)
    }))
}

fn turning_chain() -> Vec<(BandKind, f64, f64, f64)> {
    (0..8)
        .map(|step| (BandKind::AllPass, 80.0 * 2_f64.powi(step), 0.0, 1.0))
        .collect()
}

fn a_click_undone_by(applied: &Applied) -> Vec<i32> {
    let frames = RATE as usize / 2;
    let responses = applied
        .impulse_responses(frames, SampleRate::HZ_44100)
        .expect("the chain's response");
    let response = &responses[0];

    let loudest = response
        .iter()
        .fold(0.0_f64, |held, tap| held.max(tap.abs()));
    stereo_of(
        response
            .iter()
            .rev()
            .chain(std::iter::repeat_n(&0.0, frames))
            .map(|tap| tap / loudest * 0.9),
    )
}

fn two_narrow_all_passes() -> Vec<(BandKind, f64, f64, f64)> {
    vec![
        (BandKind::AllPass, 300.0, 0.0, 4.0),
        (BandKind::AllPass, 3_000.0, 0.0, 4.0),
    ]
}

#[test]
fn the_bound_holds_where_a_curve_could_bring_together_what_the_music_kept_apart() {
    let tree = Tree::new();
    let turning = shaped(&turning_chain());

    let songs = [
        ("hats", tree.wave("hats.wav", RATE, 16, &hats_alone())),
        (
            "clipped noise",
            tree.wave(
                "clipped.wav",
                RATE,
                16,
                &noise_clipped_as_a_loud_master_is(),
            ),
        ),
        (
            "a rising chirp",
            tree.wave("rising.wav", RATE, 16, &chirps(40.0, 18_000.0, 0.05)),
        ),
        (
            "a falling chirp",
            tree.wave("falling.wav", RATE, 16, &chirps(18_000.0, 40.0, 0.05)),
        ),
        (
            "a riser",
            tree.wave("riser.wav", RATE, 16, &chirps(40.0, 18_000.0, 0.15)),
        ),
        (
            "a kick's sweep",
            tree.wave("kick.wav", RATE, 16, &chirps(400.0, 40.0, 0.05)),
        ),
        (
            "tones squared off",
            tree.wave("squared.wav", RATE, 16, &tones_squared_off()),
        ),
        ("clicks", tree.wave("clicks.wav", RATE, 16, &clicks())),
        (
            "a click undone by the turning chain",
            tree.wave(
                "undone.wav",
                RATE,
                16,
                &a_click_undone_by(&Applied::from(Arc::clone(&turning))),
            ),
        ),
    ];
    let curves = [
        ("the turning chain", Arc::clone(&turning)),
        ("two narrow all-passes", shaped(&two_narrow_all_passes())),
        (
            "two narrow all-passes beside a bell",
            shaped(
                &[
                    two_narrow_all_passes(),
                    vec![(BandKind::Peaking, 300.0, 4.0, 1.0)],
                ]
                .concat(),
            ),
        ),
        ("no curve", shaped(&[])),
        (
            "a shelf at 1 kHz",
            shaped(&[(BandKind::HighShelf, 1_000.0, 6.0, 0.7)]),
        ),
        (
            "a shelf at 2 kHz",
            shaped(&[(BandKind::HighShelf, 2_000.0, 5.0, 0.7)]),
        ),
        (
            "a shelf at 4 kHz",
            shaped(&[(BandKind::HighShelf, 4_000.0, 5.0, 0.7)]),
        ),
        (
            "a shelf at 8 kHz",
            shaped(&[(BandKind::HighShelf, 8_000.0, 9.0, 1.0)]),
        ),
        (
            "a shelf at 150 Hz",
            shaped(&[(BandKind::LowShelf, 150.0, 9.0, 0.7)]),
        ),
        (
            "boosts either side",
            shaped(&[
                (BandKind::LowShelf, 100.0, 6.0, 0.7),
                (BandKind::HighShelf, 6_000.0, 6.0, 0.7),
            ]),
        ),
        (
            "a narrow lift at 5 kHz",
            shaped(&[(BandKind::Peaking, 5_000.0, 9.0, 5.0)]),
        ),
        (
            "a low pass",
            shaped(&[(BandKind::LowPass, 3_000.0, 0.0, 0.7)]),
        ),
        (
            "a high pass",
            shaped(&[(BandKind::HighPass, 1_000.0, 0.0, 0.7)]),
        ),
        (
            "a tilt",
            octaves([-4.0, -3.0, -2.0, -1.0, 0.0, 1.0, 2.0, 3.0, 4.0, 5.0]),
        ),
    ];

    let bounds: Vec<BandGains> = curves
        .par_iter()
        .map(|(_, profile)| gains_under(profile))
        .collect();

    let peaks: Vec<BandPeaks> = songs
        .iter()
        .map(|(_, location)| {
            band_figures(&Sources::local(), location, None, &Watch::default())
                .expect("band figures")
                .peaks
        })
        .collect();

    let checks: Vec<_> = songs
        .iter()
        .zip(&peaks)
        .flat_map(|((song, location), song_peaks)| {
            curves
                .iter()
                .zip(&bounds)
                .map(move |((curve, profile), gains)| {
                    (*song, location, song_peaks, *curve, profile, gains)
                })
        })
        .collect();

    checks
        .par_iter()
        .for_each(|(song, location, song_peaks, curve, profile, gains)| {
            let bounded = decibels_of_the_bound(gains, song_peaks);
            let decoded = peak_db_through(profile, location);

            assert!(
                bounded >= decoded - 0.02,
                "{song} under {curve}: {bounded} under {decoded}"
            );
        });
}

#[test]
fn a_song_built_to_undo_its_chain_is_bounded_over_what_the_chain_makes_of_it() {
    let tree = Tree::new();
    let dispersive = corrections()
        .into_iter()
        .find(|(name, _)| *name == "a dispersive burst")
        .map(|(_, impulse)| impulse)
        .expect("a dispersive burst");
    let chains = [
        ("the turning chain", Applied::from(shaped(&turning_chain()))),
        (
            "four all-passes of Q 2",
            Applied::from(shaped(&[
                (BandKind::AllPass, 100.0, 0.0, 2.0),
                (BandKind::AllPass, 400.0, 0.0, 2.0),
                (BandKind::AllPass, 1_600.0, 0.0, 2.0),
                (BandKind::AllPass, 6_400.0, 0.0, 2.0),
            ])),
        ),
        (
            "a dispersive burst",
            Applied::from(Arc::new(Profile::flat())).corrected_by(Some(Arc::clone(&dispersive))),
        ),
        (
            "a bass boost under a dispersive burst",
            Applied::from(boosting_the_bass()).corrected_by(Some(dispersive)),
        ),
    ];

    chains
        .par_iter()
        .enumerate()
        .for_each(|(index, (chain, applied))| {
            let location = tree.wave(
                &format!("undone-{index}.wav"),
                RATE,
                16,
                &a_click_undone_by(applied),
            );
            let peaks = band_figures(&Sources::local(), &location, None, &Watch::default())
                .expect("band figures")
                .peaks;

            let bounded = decibels_of_the_bound(&bounded_under(applied), &peaks);
            let decoded = peak_db_through_chain(applied, &location);

            assert!(
                bounded >= decoded - 0.02,
                "{chain}: {bounded} under {decoded}"
            );
        });
}

#[test]
fn what_came_together_tightens_the_bound_and_a_row_kept_before_it_still_bounds_the_decode() {
    let tree = Tree::new();
    let location = tree.wave("band.wav", RATE, 16, &kick_hat_bass_and_pads());
    let studied = study(&Sources::local(), &location, None, &Watch::default()).expect("a study");
    let bytes = studied.band_peaks.to_bytes();
    let older =
        BandPeaks::from_kept(&bytes[..BAND_PEAKS_BYTES_BEFORE_TOGETHER]).expect("an older row");
    let smile = octaves([6.0, 5.0, 3.0, 1.0, -1.0, -1.0, 1.0, 3.0, 5.0, 6.0]);
    let gains = gains_under(&smile);

    let held = 20.0 * gains.bound(&studied.band_peaks).log10();
    let before = 20.0 * gains.bound(&older).log10();
    let decoded = peak_db_through(&smile, &location);

    assert_eq!(
        BandPeaks::from_bytes(&bytes[..BAND_PEAKS_BYTES_BEFORE_TOGETHER]),
        None
    );
    assert!(held >= decoded - 0.02, "{held} under {decoded}");
    assert!(before >= held, "{before} under {held}");
    assert!(before - held > 0.3, "{before} against {held}");
}

fn boosting_the_bass_twice_over() -> Arc<Impulse> {
    Arc::new(Impulse::new(SampleRate::HZ_44100, vec![vec![1.0, 1.0]]).expect("an impulse"))
}

#[test]
fn a_room_correction_that_boosts_where_the_music_sits_makes_the_fit_deeper_than_the_profile_alone()
{
    let tree = Tree::new();
    let profile = boosting_the_bass();
    let on_the_boost = tree.wave("on-the-boost.wav", RATE, 16, &tone(BOOSTED_AT_HZ, 0.4));
    let alone = Applied::from(Arc::clone(&profile));
    let corrected = alone
        .clone()
        .corrected_by(Some(boosting_the_bass_twice_over()));

    let without = peak_db_through_chain(&alone, &on_the_boost);
    let with = peak_db_through_chain(&corrected, &on_the_boost);

    assert!(
        (with - without - 6.0).abs() < WITHIN_DB,
        "{with} against {without}"
    );
    assert!(
        Preamp::holding_under_full_scale(with) < Preamp::holding_under_full_scale(without),
        "{with} against {without}"
    );

    let modelled = alone.fitted_preamp(SampleRate::HZ_44100).expect("a model");
    let modelled_through = corrected
        .fitted_preamp(SampleRate::HZ_44100)
        .expect("a model");

    assert!(
        modelled_through.decibels() < modelled.decibels() - 5.0,
        "{modelled_through:?} against {modelled:?}"
    );

    let peaks = band_figures(&Sources::local(), &on_the_boost, None, &Watch::default())
        .expect("band figures")
        .peaks;
    let bound_alone = decibels_of_the_bound(&bounded_under(&alone), &peaks);
    let bound_through = decibels_of_the_bound(&bounded_under(&corrected), &peaks);

    assert!(
        bound_through > bound_alone + 5.0,
        "{bound_through} against {bound_alone}"
    );
}

#[test]
fn a_room_correction_that_cuts_where_the_music_sits_needs_less_preamp_than_the_profile_alone() {
    let tree = Tree::new();
    let profile = boosting_the_bass();
    let loud = tree.wave("loud.wav", RATE, 16, &tone(BOOSTED_AT_HZ, 0.9));
    let cutting =
        Arc::new(Impulse::new(SampleRate::HZ_44100, vec![vec![0.25, 0.25]]).expect("an impulse"));
    let alone = Applied::from(Arc::clone(&profile));

    let corrected = alone.clone().corrected_by(Some(cutting));

    let without = peak_db_through_chain(&alone, &loud);
    let with = peak_db_through_chain(&corrected, &loud);

    assert!(
        (without - with - 6.0).abs() < WITHIN_DB,
        "{with} against {without}"
    );
}

#[test]
fn a_response_holding_the_music_back_past_its_end_is_measured_in_the_tail_it_flushes() {
    let tree = Tree::new();
    let frames = 5_000;
    let at_the_end: Vec<i32> = (0..frames)
        .flat_map(|frame| {
            let burst = frame >= frames - 200;
            let seconds = frame as f64 / f64::from(RATE);
            let phase = std::f64::consts::TAU * 1_000.0 * seconds;

            let sample = if burst {
                (phase.sin() * 0.5 * 32_767.0) as i32
            } else {
                0
            };
            [sample, sample]
        })
        .collect();

    let song = tree.wave("at-the-end.wav", RATE, 16, &at_the_end);
    let mut held_back = vec![0.0; 3_001];

    held_back[3_000] = 2.0;

    let delayed =
        Arc::new(Impulse::new(SampleRate::HZ_44100, vec![held_back]).expect("an impulse"));
    let flat = Applied::from(Arc::new(Profile::flat()));

    let without = peak_db_through_chain(&flat, &song);
    let with = peak_db_through_chain(&flat.clone().corrected_by(Some(delayed)), &song);

    assert!(
        (with - without - 6.0).abs() < WITHIN_DB,
        "{with} against {without}"
    );
}

#[test]
fn broadband_music_under_a_curve_moving_every_octave_is_bounded_within_a_few_decibels_of_its_decode()
 {
    let tree = Tree::new();
    let band = tree.wave("band.wav", RATE, 16, &kick_hat_bass_and_pads());
    let peaks = band_figures(&Sources::local(), &band, None, &Watch::default())
        .expect("band figures")
        .peaks;

    for curve in [
        octaves([6.0, 5.0, 3.0, 1.0, -1.0, -1.0, 1.0, 3.0, 5.0, 6.0]),
        octaves([4.0, -3.0, 5.0, -2.0, 3.0, -4.0, 6.0, -1.0, 4.0, -3.0]),
        octaves([-4.0, -3.0, -2.0, -1.0, 0.0, 1.0, 2.0, 3.0, 4.0, 5.0]),
    ] {
        let decoded = peak_db_through(&curve, &band);
        let bounded = decibels_of_the_bound(&gains_under(&curve), &peaks);

        assert!(bounded >= decoded - 0.02, "{bounded} under {decoded}");
        assert!(bounded < decoded + 3.75, "{bounded} against {decoded}");
    }
}

#[test]
fn a_tone_beside_a_narrow_boost_is_bounded_near_its_decode() {
    let tree = Tree::new();
    let beside = tree.wave("beside.wav", RATE, 16, &tone(BOOSTED_AT_HZ, 0.8));
    let narrow = shaped(&[(BandKind::Peaking, 63.0, 8.0, 4.0)]);
    let peaks = band_figures(&Sources::local(), &beside, None, &Watch::default())
        .expect("band figures")
        .peaks;

    let decoded = peak_db_through(&narrow, &beside);
    let bounded = decibels_of_the_bound(&gains_under(&narrow), &peaks);

    assert!(bounded >= decoded - 0.02, "{bounded} under {decoded}");
    assert!(bounded < decoded + 0.5, "{bounded} against {decoded}");
    assert!(bounded < -0.5, "{bounded}");
}

#[test]
fn music_heard_apart_through_a_late_linear_phase_lift_is_bounded_moment_by_moment() {
    let tree = Tree::new();
    let apart = tree.wave("apart.wav", RATE, 16, &bass_then_treble());
    let peaks = band_figures(&Sources::local(), &apart, None, &Watch::default())
        .expect("band figures")
        .peaks;
    let lift = Arc::new(
        Impulse::new(
            SampleRate::HZ_44100,
            vec![lifting_the_bass_in_linear_phase(LIFTED_OVER_TAPS * 2 + 1)],
        )
        .expect("an impulse"),
    );

    for curve in [Arc::new(Profile::flat()), boosting_the_bass()] {
        let applied = Applied::from(curve).corrected_by(Some(Arc::clone(&lift)));
        let decoded = peak_db_through_chain(&applied, &apart);
        let bounded = decibels_of_the_bound(&bounded_under(&applied), &peaks);

        assert!(bounded >= decoded - 0.02, "{bounded} under {decoded}");
        assert!(bounded < decoded + 1.0, "{bounded} against {decoded}");
    }
}

const TAIL_FROM: usize = 11_025;
const TAIL_TAPS: usize = 88_200;

fn a_long_reverberant_tail(level: f64) -> Vec<f64> {
    let mut seed = 0x7a11_u64;
    let mut taps = vec![0.0; TAIL_FROM + TAIL_TAPS];

    taps[0] = 1.0;

    for tap in &mut taps[TAIL_FROM..] {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        *tap = ((seed >> 11) as f64 / (1_u64 << 53) as f64 - 0.5) * level;
    }
    taps
}

fn loudest_teeth_of(taps: &[f64], ranges: &[(f64, f64)]) -> Vec<f64> {
    let size = (taps.len() * 16).next_power_of_two();
    let mut spectrum = vec![Complex::new(0.0, 0.0); size];

    for (into, tap) in spectrum.iter_mut().zip(taps.iter().skip(TAIL_FROM)) {
        *into = Complex::new(*tap, 0.0);
    }

    FftPlanner::new()
        .plan_fft_forward(size)
        .process(&mut spectrum);

    let bin_hz = f64::from(RATE) / size as f64;
    ranges
        .iter()
        .map(|&(from_hz, to_hz)| {
            let first = (from_hz / bin_hz) as usize;
            let last = (to_hz / bin_hz) as usize;

            let loudest = (first..last)
                .max_by(|left, right| spectrum[*left].norm().total_cmp(&spectrum[*right].norm()))
                .expect("bins");
            loudest as f64 * bin_hz
        })
        .collect()
}

#[test]
fn a_tone_on_a_tooth_of_a_long_reverberant_tail_is_bounded_where_the_tail_meets_it() {
    let tree = Tree::new();
    let ranges = [(900.0, 1_100.0), (3_000.0, 3_300.0), (7_000.0, 7_600.0)];
    let unit_taps = a_long_reverberant_tail(1.0);

    let teeth = loudest_teeth_of(&unit_taps, &ranges);

    let cases: Vec<_> = [0.003, 0.006]
        .into_iter()
        .map(|level| {
            let taps = a_long_reverberant_tail(level);
            let reverberant =
                Arc::new(Impulse::new(SampleRate::HZ_44100, vec![taps]).expect("an impulse"));
            let applied = Applied::from(Arc::new(Profile::flat())).corrected_by(Some(reverberant));
            let gains = bounded_under(&applied);
            (level, applied, gains)
        })
        .collect();

    let sounded: Vec<_> = teeth
        .iter()
        .enumerate()
        .map(|(index, &hertz)| {
            let location = tree.wave(&format!("tooth-{index}.wav"), RATE, 16, &tone(hertz, 0.3));
            let peaks = band_figures(&Sources::local(), &location, None, &Watch::default())
                .expect("band figures")
                .peaks;
            (hertz, location, peaks)
        })
        .collect();

    let checks: Vec<_> = cases
        .iter()
        .flat_map(|(level, applied, gains)| {
            sounded.iter().map(move |(hertz, location, peaks)| {
                (*level, applied, gains, *hertz, location, peaks)
            })
        })
        .collect();

    checks
        .par_iter()
        .for_each(|(level, applied, gains, hertz, location, peaks)| {
            let decoded = peak_db_through_chain(applied, location);
            let bounded = decibels_of_the_bound(gains, peaks);

            assert!(
                bounded >= decoded - 0.02,
                "{hertz} Hz under a tail at {level}: {bounded} under {decoded}"
            );
            assert!(
                bounded < decoded + 2.0,
                "{hertz} Hz: {bounded} against {decoded}"
            );
        });
}

const PAST_NEAR_WINDOW: usize = RATE as usize / 5 + 1;
const ROOM_MODE_HZ: f64 = 83.0;
const LONG_ROOM_SECONDS: usize = 10;
const FULL_SCALE_PCM: i32 = i16::MAX as i32;
const STEREO_SILENCE_SAMPLES: usize = RATE as usize / 2;

fn ten_second_room_taps() -> Vec<f64> {
    let mut seed = 0x7a11_u32;

    (0..RATE as usize * LONG_ROOM_SECONDS)
        .map(|frame| {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);

            let white = f64::from(seed >> 8) / f64::from(1_u32 << 24) - 0.5;
            let seconds = frame as f64 / f64::from(RATE);
            let direct = if frame == 0 { 0.8 } else { 0.0 };
            direct + white * 0.05 * (-seconds * 1.5).exp()
        })
        .collect()
}

fn damped_room_mode() -> Vec<f64> {
    let mut taps: Vec<_> = (0..3 * RATE as usize)
        .map(|frame| {
            let seconds = frame as f64 / f64::from(RATE);
            let phase = std::f64::consts::TAU * ROOM_MODE_HZ * seconds;
            0.00012 * phase.sin() * (-seconds * 3.0).exp()
        })
        .collect();

    taps[0] = 0.8;
    taps
}

fn reverse_sign_song(response: &[f64], from: usize) -> Vec<i32> {
    response
        .iter()
        .enumerate()
        .rev()
        .flat_map(|(lag, tap)| {
            let sample = if lag < from || *tap == 0.0 {
                0
            } else {
                (tap.signum() as i32) * FULL_SCALE_PCM
            };
            [sample, sample]
        })
        .chain(std::iter::repeat_n(0, STEREO_SILENCE_SAMPLES))
        .collect()
}

fn damped_diffuse_tail() -> Vec<f64> {
    let mut taps = a_long_reverberant_tail(0.0012);

    for (lag, tap) in taps[TAIL_FROM..].iter_mut().enumerate() {
        *tap *= (-1.5 * lag as f64 / f64::from(RATE)).exp();
    }
    taps
}

fn corrected_room(profile: Arc<Profile>, taps: Vec<f64>) -> Applied {
    let correction = Impulse::new(SampleRate::HZ_44100, vec![taps]).expect("an impulse");
    Applied::from(profile).corrected_by(Some(Arc::new(correction)))
}

fn bound_and_decode(applied: &Applied, gains: &BandGains, location: &MediaLocation) -> (f64, f64) {
    let figures =
        band_figures(&Sources::local(), location, None, &Watch::default()).expect("band figures");
    let bounded = 20.0 * gains.bound(&figures.peaks).log10();
    (bounded, peak_db_through_chain(applied, location))
}

fn assert_decode_margin(location: &MediaLocation, bounded: f64, decoded: f64, margin: f64) {
    const MARGIN_TOLERANCE_DB: f64 = 0.1;

    assert!(
        (decoded - bounded - margin).abs() < MARGIN_TOLERANCE_DB,
        "{location}: decoded {decoded:.2} dBTP, bound {bounded:.2} dBTP, expected decode minus bound {margin:+.2} dB"
    );
}

#[test]
fn reverse_sign_songs_exceed_the_bound_through_long_room_responses() {
    let tree = Tree::new();
    let rooms = [
        (
            "ten-second-room-with-smile",
            octaves([6.0, 5.0, 3.0, 1.0, -1.0, -1.0, 1.0, 3.0, 5.0, 6.0]),
            ten_second_room_taps(),
            [13.74, 11.11],
        ),
        (
            "damped-diffuse-tail",
            Arc::new(Profile::flat()),
            damped_diffuse_tail(),
            [9.84, 8.87],
        ),
        (
            "damped-room-mode",
            Arc::new(Profile::flat()),
            damped_room_mode(),
            [0.26, 0.26],
        ),
    ];

    for (room, profile, taps, margins) in rooms {
        let frames = taps.len();
        let applied = corrected_room(profile, taps);
        let gains = bounded_under(&applied);

        let responses = applied
            .impulse_responses(frames, SampleRate::HZ_44100)
            .expect("a response");
        let response = &responses[0];

        for ((song, from), margin) in [("whole", 0), ("tail", PAST_NEAR_WINDOW)]
            .into_iter()
            .zip(margins)
        {
            let location = tree.wave(
                &format!("{room}-{song}.wav"),
                RATE,
                16,
                &reverse_sign_song(response, from),
            );
            let (bounded, decoded) = bound_and_decode(&applied, &gains, &location);
            let aligned: f64 = response[from..].iter().map(|tap| tap.abs()).sum();
            let aligned_db = 20.0 * (aligned * f64::from(FULL_SCALE_PCM) / 32_768.0).log10();

            assert!(
                decoded >= aligned_db - 0.02,
                "{location}: {decoded} under aligned peak {aligned_db}"
            );

            assert_decode_margin(&location, bounded, decoded, margin);
        }
    }
}

#[test]
fn a_matched_noise_burst_exceeds_the_bound_through_a_quiet_diffuse_tail() {
    let tree = Tree::new();
    let profile = Arc::new(Profile::flat());
    let taps = damped_diffuse_tail();
    let tail = &taps[PAST_NEAR_WINDOW..];
    let loudest = tail.iter().fold(0.0_f64, |peak, tap| peak.max(tap.abs()));
    let scale = 0.5 / loudest;

    let samples: Vec<_> = tail
        .iter()
        .rev()
        .flat_map(|tap| {
            let sample = (tap * scale * f64::from(FULL_SCALE_PCM)).round() as i32;
            [sample, sample]
        })
        .chain(std::iter::repeat_n(0, STEREO_SILENCE_SAMPLES))
        .collect();
    let aligned = scale * tail.iter().map(|tap| tap * tap).sum::<f64>();
    let aligned_db = 20.0 * aligned.log10();
    let location = tree.wave("matched-diffuse-tail.wav", RATE, 16, &samples);
    let dry = peak_db_through(&profile, &location);
    let applied = corrected_room(profile, taps);

    let (bounded, decoded) = bound_and_decode(&applied, &bounded_under(&applied), &location);

    assert!(dry < 0.0, "{dry} dBTP before correction");
    assert!(
        (decoded - aligned_db).abs() < 0.02,
        "{decoded} against aligned peak {aligned_db}"
    );
    assert!(
        bounded < 0.0 && decoded > 0.0,
        "{bounded} dBTP bounded, {decoded} dBTP decoded"
    );

    assert_decode_margin(&location, bounded, decoded, 3.81);
}

#[test]
fn a_sustained_tone_at_the_room_mode_stays_under_the_bound() {
    let tree = Tree::new();
    let location = tree.wave("room-mode-tone.wav", RATE, 16, &tone(ROOM_MODE_HZ, 1.0));
    let applied = corrected_room(Arc::new(Profile::flat()), damped_room_mode());

    let (bounded, decoded) = bound_and_decode(&applied, &bounded_under(&applied), &location);

    assert_decode_margin(&location, bounded, decoded, -2.56);
}
