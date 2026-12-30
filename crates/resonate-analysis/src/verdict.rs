use std::time::Duration;

use resonate_codec::Codec;
use resonate_core::SampleRate;

use crate::{Coding, Levels, Spectrum, Steps, Tell, spectrum::BAND_HZ, words};

pub const JUDGED_UNDER: u32 = 10;

const WALL_DB: f32 = 30.0;
const WALL_FLOOR_SLACK_DB: f32 = 15.0;
const BELOW_WALL_FROM_HZ: f32 = 1_000.0;
const BELOW_WALL_TO_HZ: f32 = 200.0;
const ABOVE_WALL_FROM_HZ: f32 = 200.0;
const BANDS_ABOVE_A_WALL: usize = 3;
const LOWEST_WALL_HZ: f32 = 4_000.0;
const TOP_GUARD: f32 = 0.995;
const REFERENCE_FROM_HZ: f32 = 1_000.0;
const REFERENCE_TO_HZ: f32 = 4_000.0;
const CONTENT_WITHIN_DB: f32 = 65.0;
const HEARD_AT_LEAST: Duration = Duration::from_secs(5);

const LOSSY_CEILING_HZ: u32 = 19_500;
const SUSPECT_CEILING_HZ: u32 = 20_700;
const HIGHEST_PLAIN_RATE: u32 = 48_000;
const UPSAMPLE_SLACK_HZ: u32 = 300;
const UPSAMPLED_FROM: [u32; 4] = [44_100, 48_000, 88_200, 96_000];
const DC_OFFSET_FROM: f32 = 0.01;
const LOWEST_FULL_BAND_RATE: u32 = 44_100;
const ANTI_ALIAS_EDGE: f32 = 0.9;
const BITS_A_FLOAT_CARRIES: u8 = 24;
const AAC_LATTICE_AT_LEAST: f32 = 0.02;
const MP3_LATTICE_AT_LEAST: f32 = 0.02;
const MP2_LATTICE_AT_LEAST: f32 = 0.02;
const OPUS_LATTICE_AT_LEAST: f32 = 0.05;
const VORBIS_LATTICE_AT_LEAST: f32 = 0.012;
const LATTICE_OVER_ITS_CONTROL_AT_LEAST: f32 = 4.0;
const STEPPED_COEFFICIENTS_AT_LEAST: u64 = 20_000;
const STEPPED_GROUPS_AT_LEAST: u64 = 2_000;
const LATTICE_SIGNIFICANCE_AT_LEAST: f32 = 12.0;
const COUPLED_CELLS_AT_LEAST: u64 = 2_000;
const COUPLED_OVER_ITS_CONTROL_AT_LEAST: f64 = 0.05;
const COUPLED_SIGNIFICANCE_AT_LEAST: f64 = 12.0;

#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq)]
pub enum Verdict {
    Genuine,
    Suspect,
    Fake,
    Lossy,
    NotJudged,
}

impl Verdict {
    pub const ALL: [Self; 5] = [
        Self::Genuine,
        Self::Suspect,
        Self::Fake,
        Self::Lossy,
        Self::NotJudged,
    ];

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Genuine => "genuine",
            Self::Suspect => "suspect",
            Self::Fake => "fake",
            Self::Lossy => "lossy",
            Self::NotJudged => "not-judged",
        }
    }

    pub fn named(name: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|verdict| verdict.as_str() == name)
    }

    pub fn told(self) -> &'static str {
        match self {
            Self::Genuine => words::verdict::genuine(),
            Self::Suspect => words::verdict::suspect(),
            Self::Fake => words::verdict::fake(),
            Self::Lossy => words::verdict::lossy(),
            Self::NotJudged => words::verdict::not_judged(),
        }
    }
}

#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq)]
pub enum LossyGuess {
    UpTo64,
    Near96,
    Near128,
    Near160,
    Near192,
    Near256,
    Near320,
}

impl LossyGuess {
    pub const ALL: [Self; 7] = [
        Self::UpTo64,
        Self::Near96,
        Self::Near128,
        Self::Near160,
        Self::Near192,
        Self::Near256,
        Self::Near320,
    ];

    const CEILINGS_HZ: [(u32, Self); 6] = [
        (11_500, Self::UpTo64),
        (15_500, Self::Near96),
        (17_200, Self::Near128),
        (17_800, Self::Near160),
        (19_000, Self::Near192),
        (19_800, Self::Near256),
    ];

    pub fn of(wall_hz: u32) -> Self {
        Self::CEILINGS_HZ
            .into_iter()
            .find(|(ceiling, _)| wall_hz <= *ceiling)
            .map_or(Self::Near320, |(_, guess)| guess)
    }

    pub const fn kbps(self) -> u16 {
        match self {
            Self::UpTo64 => 64,
            Self::Near96 => 96,
            Self::Near128 => 128,
            Self::Near160 => 160,
            Self::Near192 => 192,
            Self::Near256 => 256,
            Self::Near320 => 320,
        }
    }

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::UpTo64 => "64",
            Self::Near96 => "96",
            Self::Near128 => "128",
            Self::Near160 => "160",
            Self::Near192 => "192",
            Self::Near256 => "256",
            Self::Near320 => "320",
        }
    }

    pub fn named(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|guess| guess.as_str() == name)
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Cutoff {
    pub hz: u32,
    pub drop_db: f32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum WallReading {
    LossyEncode(LossyGuess),
    HighBitrateEncode,
    AntiAliasFilter,
    AntiAliasFilterOf(SampleRate),
}

impl WallReading {
    fn of(cutoff: Cutoff, rate: u32) -> Self {
        match anti_aliased_from(rate) {
            Some(edge) if cutoff.hz >= edge => {
                SampleRate::new(rate).map_or(Self::AntiAliasFilter, Self::AntiAliasFilterOf)
            }

            _ if cutoff.hz <= LOSSY_CEILING_HZ => Self::LossyEncode(LossyGuess::of(cutoff.hz)),
            _ if cutoff.hz <= SUSPECT_CEILING_HZ => Self::HighBitrateEncode,
            _ => Self::AntiAliasFilter,
        }
    }

    fn told(self, cutoff: Cutoff) -> String {
        let decibels = format!("{:.0}", cutoff.drop_db);
        let kilohertz = format!("{:.1}", kilohertz(cutoff.hz));
        match self {
            Self::LossyEncode(guess) => words::verdict::WallOfALossyEncode {
                decibels,
                kbps: guess.kbps(),
                kilohertz,
            }
            .said(),
            Self::HighBitrateEncode => words::verdict::WallOfAHighBitrateEncode {
                decibels,
                kilohertz,
            }
            .said(),
            Self::AntiAliasFilter => words::verdict::WallOfAnAntiAliasFilter {
                decibels,
                kilohertz,
            }
            .said(),
            Self::AntiAliasFilterOf(rate) => words::verdict::WallOfTheRatesAntiAliasFilter {
                decibels,
                kilohertz,
                rate: rate.kilohertz(),
            }
            .said(),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Finding {
    Wall {
        cutoff: Cutoff,
        reading: WallReading,
    },
    Rolloff {
        extent_hz: u32,
    },
    Upsampled {
        from_hz: u32,
    },
    Padded {
        effective: u8,
        declared: u8,
    },
    TooLittleHeard,
    FromDsd,
    MonoAsStereo,
    Clipped {
        samples: u64,
        runs: u64,
    },
    DcOffset {
        level: f32,
    },
    QuantiserSteps {
        coding: Coding,
        resampled_from: Option<u32>,
        lattice: f32,
    },
    IntensityStereo {
        coding: Coding,
        resampled_from: Option<u32>,
        share: f32,
    },
}

const HZ_A_KILOHERTZ: f32 = 1_000.0;

fn kilohertz(hz: u32) -> f32 {
    hz as f32 / HZ_A_KILOHERTZ
}

impl Finding {
    pub fn told(&self) -> String {
        match self {
            Self::Wall { cutoff, reading } => reading.told(*cutoff),

            Self::Rolloff { extent_hz } => {
                words::verdict::rolloff(format!("{:.1}", kilohertz(*extent_hz)))
            }

            Self::Upsampled { from_hz } => words::verdict::Upsampled {
                kilohertz: format!("{:.1}", kilohertz(*from_hz)),
                nyquist: (kilohertz(*from_hz) / 2.0).to_string(),
            }
            .said(),
            Self::Padded {
                effective,
                declared,
            } => words::verdict::Padded {
                declared: *declared,
                effective: *effective,
            }
            .said(),
            Self::TooLittleHeard => words::verdict::too_little_heard().to_owned(),
            Self::FromDsd => words::verdict::from_dsd().to_owned(),
            Self::MonoAsStereo => words::verdict::mono_as_stereo().to_owned(),
            Self::Clipped { samples, runs } => words::verdict::Clipped {
                runs: *runs,
                samples: *samples,
            }
            .said(),
            Self::DcOffset { level } => words::verdict::dc_offset(format!(
                "{:.1}",
                20.0 * level.max(f32::MIN_POSITIVE).log10()
            )),
            Self::QuantiserSteps {
                coding,
                resampled_from: None,
                lattice,
            } => words::verdict::QuantiserSteps {
                aligned: format!("{:.0}", lattice * 100.0),
                coding: coding.as_str(),
            }
            .said(),
            Self::QuantiserSteps {
                coding,
                resampled_from: Some(hz),
                lattice,
            } => words::verdict::QuantiserStepsResampled {
                aligned: format!("{:.0}", lattice * 100.0),
                coding: coding.as_str(),
                kilohertz: format!("{:.1}", kilohertz(*hz)),
            }
            .said(),
            Self::IntensityStereo {
                coding,
                resampled_from: None,
                share,
            } => words::verdict::IntensityStereo {
                coding: coding.as_str(),
                share: format!("{:.0}", share * 100.0),
            }
            .said(),
            Self::IntensityStereo {
                coding,
                resampled_from: Some(hz),
                share,
            } => words::verdict::IntensityStereoResampled {
                coding: coding.as_str(),
                kilohertz: format!("{:.1}", kilohertz(*hz)),
                share: format!("{:.0}", share * 100.0),
            }
            .said(),
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Judgement {
    pub verdict: Verdict,
    pub cutoff: Option<Cutoff>,
    pub extent_hz: Option<u32>,
    pub findings: Vec<Finding>,
}

impl Judgement {
    pub fn lossy_guess(&self) -> Option<LossyGuess> {
        self.findings.iter().find_map(|finding| match finding {
            Finding::Wall {
                reading: WallReading::LossyEncode(guess),
                ..
            } => Some(*guess),
            _ => None,
        })
    }

    pub fn upsampled_from(&self) -> Option<u32> {
        self.findings.iter().find_map(|finding| match finding {
            Finding::Upsampled { from_hz } => Some(*from_hz),
            _ => None,
        })
    }

    pub fn padded(&self) -> Option<(u8, u8)> {
        self.findings.iter().find_map(|finding| match finding {
            Finding::Padded {
                effective,
                declared,
            } => Some((*effective, *declared)),
            _ => None,
        })
    }
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct Weighed<'a> {
    pub(crate) codec: Codec,
    pub(crate) rate: u32,
    pub(crate) declared_bits: Option<u8>,
    pub(crate) float: bool,
    pub(crate) spectrum: &'a Spectrum,
    pub(crate) levels: &'a Levels,
    pub(crate) steps: &'a [Steps],
}

pub(crate) fn judged(weighed: Weighed<'_>) -> Judgement {
    let spectrum = weighed.spectrum;
    let bands = banded(spectrum);

    let cutoff = lower_of(
        wall_in(&bands),
        wall_in(typical_bands(spectrum, bands.len())),
    );
    let extent_hz = extent_of(spectrum, &bands);
    let mut findings = Vec::new();

    let wall = cutoff.map(|cutoff| (cutoff, WallReading::of(cutoff, weighed.rate)));

    match wall {
        Some((cutoff, reading)) => findings.push(Finding::Wall { cutoff, reading }),
        None => findings.extend(extent_hz.map(|extent_hz| Finding::Rolloff { extent_hz })),
    }

    let walled_where_a_lossy_encode_cuts = matches!(wall, Some((_, WallReading::LossyEncode(_))));

    let upsampled = cutoff.and_then(|cutoff| upsampled_from(cutoff.hz, weighed.rate));

    findings.extend(upsampled.map(|from_hz| Finding::Upsampled { from_hz }));

    let stepped: Vec<Finding> = weighed
        .steps
        .iter()
        .filter(|steps| taken(steps))
        .map(|steps| {
            let coding = steps.coding;
            let resampled_from = (steps.rate != weighed.rate).then_some(steps.rate);
            match steps.tell {
                Tell::QuantiserSteps => Finding::QuantiserSteps {
                    coding,
                    resampled_from,
                    lattice: steps.lattice,
                },
                Tell::IntensityStereo => Finding::IntensityStereo {
                    coding,
                    resampled_from,
                    share: steps.lattice,
                },
            }
        })
        .collect();
    let on_steps = !stepped.is_empty();

    findings.extend(stepped);

    let padded = padding(weighed);

    findings.extend(padded);
    findings.extend(incidentals(weighed.levels));

    let heard_enough = spectrum.heard() >= HEARD_AT_LEAST;

    if !heard_enough {
        findings.push(Finding::TooLittleHeard);
    }

    let from_dsd = weighed.codec == Codec::Dsd;

    if from_dsd {
        findings.push(Finding::FromDsd);
    }

    let verdict = if from_dsd || weighed.codec == Codec::Unknown {
        Verdict::NotJudged
    } else if !weighed.codec.is_lossless() {
        Verdict::Lossy
    } else if on_steps {
        Verdict::Fake
    } else if !heard_enough {
        Verdict::NotJudged
    } else if padded.is_some() {
        Verdict::Fake
    } else if walled_where_a_lossy_encode_cuts || upsampled.is_some() {
        Verdict::Suspect
    } else {
        spectral_verdict(weighed.rate, cutoff, extent_hz)
    };

    Judgement {
        verdict,
        cutoff,
        extent_hz,
        findings,
    }
}

fn taken(steps: &Steps) -> bool {
    match steps.tell {
        Tell::QuantiserSteps => on_quantiser_steps(steps),
        Tell::IntensityStereo => coupled(steps),
    }
}

fn coupled(steps: &Steps) -> bool {
    let (on, off) = (f64::from(steps.lattice), f64::from(steps.control));

    let spread = ((on * (1.0 - on) + off * (1.0 - off)) / steps.coefficients.max(1) as f64).sqrt();
    let over = on - off;
    steps.coefficients >= COUPLED_CELLS_AT_LEAST
        && over >= COUPLED_OVER_ITS_CONTROL_AT_LEAST
        && spread > 0.0
        && over / spread >= COUPLED_SIGNIFICANCE_AT_LEAST
}

fn on_quantiser_steps(steps: &Steps) -> bool {
    let (lattice_at_least, counted_at_least) = match steps.coding {
        Coding::Aac => (AAC_LATTICE_AT_LEAST, STEPPED_COEFFICIENTS_AT_LEAST),
        Coding::Mp3 => (MP3_LATTICE_AT_LEAST, STEPPED_COEFFICIENTS_AT_LEAST),
        Coding::Mp2 => (MP2_LATTICE_AT_LEAST, STEPPED_GROUPS_AT_LEAST),
        Coding::Vorbis => (VORBIS_LATTICE_AT_LEAST, STEPPED_COEFFICIENTS_AT_LEAST),
        Coding::Opus => (OPUS_LATTICE_AT_LEAST, STEPPED_GROUPS_AT_LEAST),
    };
    steps.coefficients >= counted_at_least
        && steps.lattice * (steps.coefficients as f32).sqrt() >= LATTICE_SIGNIFICANCE_AT_LEAST
        && steps.lattice >= lattice_at_least
        && steps.lattice >= steps.control * LATTICE_OVER_ITS_CONTROL_AT_LEAST
}

fn anti_aliased_from(rate: u32) -> Option<u32> {
    (rate < LOWEST_FULL_BAND_RATE).then_some((rate as f32 / 2.0 * ANTI_ALIAS_EDGE) as u32)
}

fn spectral_verdict(rate: u32, cutoff: Option<Cutoff>, extent_hz: Option<u32>) -> Verdict {
    if let Some(edge) = anti_aliased_from(rate) {
        return match (cutoff, extent_hz) {
            (Some(cutoff), _) if cutoff.hz >= edge => Verdict::Genuine,
            (Some(_), _) => Verdict::Suspect,
            (None, Some(extent)) if extent >= edge => Verdict::Genuine,
            (None, _) => Verdict::NotJudged,
        };
    }

    let genuine_from = sources_of(rate)
        .map(|from| from / 2 + UPSAMPLE_SLACK_HZ)
        .max()
        .unwrap_or(SUSPECT_CEILING_HZ)
        .max(SUSPECT_CEILING_HZ);
    match (cutoff, extent_hz) {
        (Some(cutoff), _) if cutoff.hz <= SUSPECT_CEILING_HZ => Verdict::Suspect,
        (Some(cutoff), _) if cutoff.hz > genuine_from => Verdict::Genuine,
        (None, Some(extent)) if extent > genuine_from => Verdict::Genuine,
        _ => Verdict::NotJudged,
    }
}

fn banded(spectrum: &Spectrum) -> Vec<f32> {
    let top = spectrum.nyquist_hz() * TOP_GUARD;
    let count = (top / BAND_HZ).floor() as usize;
    (0..count)
        .map(|band| {
            let from = band as f32 * BAND_HZ;
            spectrum
                .band_db(from, from + BAND_HZ)
                .unwrap_or(crate::spectrum::FLOOR_DB)
        })
        .collect()
}

fn typical_bands(spectrum: &Spectrum, count: usize) -> &[f32] {
    let typical = spectrum.typical();
    &typical[..count.min(typical.len())]
}

fn lower_of(averaged: Option<Cutoff>, typical: Option<Cutoff>) -> Option<Cutoff> {
    match (averaged, typical) {
        (Some(averaged), Some(typical)) if typical.hz < averaged.hz => Some(typical),
        (None, typical) => typical,
        (averaged, _) => averaged,
    }
}

fn mean(levels: &[f32]) -> Option<f32> {
    (!levels.is_empty()).then(|| levels.iter().sum::<f32>() / levels.len() as f32)
}

fn drop_at(bands: &[f32], edge: usize) -> Option<f32> {
    let below_from = edge.checked_sub((BELOW_WALL_FROM_HZ / BAND_HZ) as usize)?;
    let below_to = edge.checked_sub((BELOW_WALL_TO_HZ / BAND_HZ) as usize)?;
    let above_from = edge + (ABOVE_WALL_FROM_HZ / BAND_HZ) as usize;
    let above = bands.get(above_from..)?;

    if above.len() < BANDS_ABOVE_A_WALL {
        return None;
    }

    let below = mean(&bands[below_from..below_to])?;
    let above_mean = mean(above)?;
    let above_most = above.iter().copied().fold(f32::NEG_INFINITY, f32::max);

    let drop = below - above_mean;
    (drop >= WALL_DB && below - above_most >= WALL_DB - WALL_FLOOR_SLACK_DB).then_some(drop)
}

fn wall_in(bands: &[f32]) -> Option<Cutoff> {
    let lowest = (LOWEST_WALL_HZ / BAND_HZ) as usize;
    let mut steepest: Option<(usize, f32)> = None;

    for edge in (lowest..bands.len()).rev() {
        match (drop_at(bands, edge), steepest) {
            (Some(drop), Some((_, held))) if drop > held => steepest = Some((edge, drop)),
            (Some(drop), None) => steepest = Some((edge, drop)),
            (Some(_), Some(_)) => {}
            (None, Some(_)) => break,
            (None, None) => {}
        }
    }

    steepest.map(|(edge, drop_db)| Cutoff {
        hz: (edge as f32 * BAND_HZ) as u32,
        drop_db,
    })
}

fn extent_of(spectrum: &Spectrum, bands: &[f32]) -> Option<u32> {
    let reference = spectrum.band_db(REFERENCE_FROM_HZ, REFERENCE_TO_HZ)?;
    let threshold = reference - CONTENT_WITHIN_DB;
    bands
        .iter()
        .rposition(|level| *level >= threshold)
        .map(|band| ((band + 1) as f32 * BAND_HZ) as u32)
}

fn sources_of(rate: u32) -> impl Iterator<Item = u32> {
    UPSAMPLED_FROM
        .into_iter()
        .filter(move |from| rate > HIGHEST_PLAIN_RATE && *from <= rate / 2)
}

fn upsampled_from(wall_hz: u32, rate: u32) -> Option<u32> {
    sources_of(rate).find(|from| wall_hz <= from / 2 + UPSAMPLE_SLACK_HZ)
}

fn padding(weighed: Weighed<'_>) -> Option<Finding> {
    let effective = weighed.levels.bits_in_use?;
    let declared = if weighed.float {
        BITS_A_FLOAT_CARRIES
    } else {
        weighed.declared_bits?
    };
    (weighed.codec.is_lossless() && weighed.codec != Codec::Dsd && effective < declared).then_some(
        Finding::Padded {
            effective,
            declared,
        },
    )
}

fn incidentals(levels: &Levels) -> impl Iterator<Item = Finding> {
    let mono = levels
        .stereo
        .is_some_and(|stereo| stereo.identical)
        .then_some(Finding::MonoAsStereo);
    let clipped = (levels.clipped_runs > 0).then_some(Finding::Clipped {
        samples: levels.clipped,
        runs: levels.clipped_runs,
    });
    let dc = (levels.dc >= DC_OFFSET_FROM).then_some(Finding::DcOffset { level: levels.dc });
    mono.into_iter().chain(clipped).chain(dc)
}

#[cfg(test)]
mod tests {
    use super::*;

    const QUIET: Levels = Levels {
        peak: 0.5,
        rms: 0.1,
        dc: 0.0,
        clipped: 0,
        clipped_runs: 0,
        bits_in_use: None,
        stereo: None,
    };

    fn spectrum_of(rate: u32, level_at: impl Fn(f32) -> f32) -> Spectrum {
        let points = crate::spectrum::points_for(rate);
        let bin_hz = rate as f32 / points as f32;

        let levels = (0..=points / 2)
            .map(|bin| level_at(bin as f32 * bin_hz))
            .collect();
        Spectrum::new(bin_hz, levels, Duration::from_secs(180))
    }

    fn music_up_to(wall_hz: f32) -> impl Fn(f32) -> f32 {
        move |hz| {
            if hz <= wall_hz {
                -30.0 - 20.0 * (hz.max(100.0) / 1_000.0).log10()
            } else {
                -135.0
            }
        }
    }

    fn judged_as(codec: Codec, rate: u32, spectrum: &Spectrum, levels: &Levels) -> Judgement {
        judged(Weighed {
            codec,
            rate,
            declared_bits: Some(16),
            float: false,
            spectrum,
            levels,
            steps: &[],
        })
    }

    #[test]
    fn a_lossless_file_at_a_low_rate_is_judged_against_its_own_anti_alias_edge() {
        for rate in [22_050, 24_000, 32_000] {
            let nyquist = rate as f32 / 2.0;
            let rolled_off = spectrum_of(rate, music_up_to(nyquist * 0.94));
            let judgement = judged_as(Codec::Flac, rate, &rolled_off, &QUIET);

            assert_eq!(judgement.verdict, Verdict::Genuine, "{rate}");
            assert_eq!(judgement.lossy_guess(), None, "{rate}");

            let cut_low = spectrum_of(rate, music_up_to(nyquist * 0.6));

            assert_ne!(
                judged_as(Codec::Flac, rate, &cut_low, &QUIET).verdict,
                Verdict::Genuine,
                "{rate}"
            );
        }
    }

    #[test]
    fn a_float_file_on_the_twenty_four_bit_grid_is_not_padded_and_one_on_sixteen_is() {
        let spectrum = spectrum_of(44_100, music_up_to(21_500.0));
        let weighed = |bits| {
            judged(Weighed {
                codec: Codec::Flac,
                rate: 44_100,
                declared_bits: Some(32),
                float: true,
                spectrum: &spectrum,
                levels: &Levels {
                    bits_in_use: Some(bits),
                    ..QUIET
                },
                steps: &[],
            })
        };

        assert_eq!(weighed(24).padded(), None);
        assert_ne!(weighed(24).verdict, Verdict::Fake);
        assert_eq!(weighed(16).padded(), Some((16, 24)));
        assert_eq!(weighed(16).verdict, Verdict::Fake);
    }

    #[test]
    fn a_lone_wall_at_sixteen_kilohertz_in_a_flac_is_suspect_where_a_128_kbps_encode_cuts() {
        let spectrum = spectrum_of(44_100, music_up_to(16_000.0));
        let judgement = judged_as(Codec::Flac, 44_100, &spectrum, &QUIET);

        assert_eq!(judgement.verdict, Verdict::Suspect);

        let cutoff = judgement.cutoff.expect("a wall");

        assert!((15_800..=16_200).contains(&cutoff.hz), "{}", cutoff.hz);
        assert!(cutoff.drop_db >= WALL_DB);
        assert_eq!(judgement.lossy_guess(), Some(LossyGuess::Near128));
    }

    #[test]
    fn a_wall_at_twenty_kilohertz_is_only_suspect_and_one_at_the_top_is_genuine() {
        let suspect = spectrum_of(44_100, music_up_to(20_300.0));

        assert_eq!(
            judged_as(Codec::Flac, 44_100, &suspect, &QUIET).verdict,
            Verdict::Suspect
        );

        let genuine = spectrum_of(44_100, music_up_to(21_600.0));
        let judgement = judged_as(Codec::Flac, 44_100, &genuine, &QUIET);

        assert_eq!(judgement.verdict, Verdict::Genuine);
        assert_eq!(judgement.lossy_guess(), None);
    }

    #[test]
    fn music_reaching_the_top_with_no_wall_is_genuine() {
        let spectrum = spectrum_of(44_100, |hz| {
            -30.0 - 20.0 * (hz.max(100.0) / 1_000.0).log10()
        });
        let judgement = judged_as(Codec::Flac, 44_100, &spectrum, &QUIET);

        assert_eq!(judgement.cutoff, None);
        assert_eq!(judgement.verdict, Verdict::Genuine);
    }

    #[test]
    fn a_gentle_rolloff_that_dies_early_cannot_be_judged() {
        let spectrum = spectrum_of(44_100, |hz| -20.0 - hz / 150.0);
        let judgement = judged_as(Codec::Flac, 44_100, &spectrum, &QUIET);

        assert_eq!(judgement.cutoff, None);
        assert_eq!(judgement.verdict, Verdict::NotJudged);
        assert!(matches!(
            judgement.findings.first(),
            Some(Finding::Rolloff { .. })
        ));
    }

    #[test]
    fn a_hi_res_stream_walled_where_cd_audio_ends_is_suspected_of_being_upsampled() {
        let spectrum = spectrum_of(96_000, music_up_to(21_800.0));
        let judgement = judged_as(Codec::Flac, 96_000, &spectrum, &QUIET);

        assert_eq!(judgement.verdict, Verdict::Suspect);
        assert_eq!(judgement.upsampled_from(), Some(44_100));

        let from_48 = spectrum_of(192_000, music_up_to(23_900.0));

        assert_eq!(
            judged_as(Codec::Flac, 192_000, &from_48, &QUIET).upsampled_from(),
            Some(48_000)
        );

        let genuine = spectrum_of(96_000, music_up_to(40_000.0));
        let judgement = judged_as(Codec::Flac, 96_000, &genuine, &QUIET);

        assert_eq!(judgement.verdict, Verdict::Genuine);
        assert_eq!(judgement.upsampled_from(), None);
    }

    #[test]
    fn a_lossy_codec_is_lossy_whatever_its_spectrum_says() {
        let spectrum = spectrum_of(44_100, music_up_to(16_000.0));
        let judgement = judged_as(Codec::Mp3, 44_100, &spectrum, &QUIET);

        assert_eq!(judgement.verdict, Verdict::Lossy);
        assert_eq!(judgement.lossy_guess(), Some(LossyGuess::Near128));
    }

    #[test]
    fn sixteen_bits_in_a_twenty_four_bit_stream_are_padding() {
        let spectrum = spectrum_of(96_000, music_up_to(40_000.0));
        let levels = Levels {
            bits_in_use: Some(16),
            ..QUIET
        };

        let judgement = judged(Weighed {
            codec: Codec::Flac,
            rate: 96_000,
            declared_bits: Some(24),
            float: false,
            spectrum: &spectrum,
            levels: &levels,
            steps: &[],
        });

        assert_eq!(judgement.verdict, Verdict::Fake);
        assert_eq!(judgement.padded(), Some((16, 24)));
    }

    #[test]
    fn padding_in_a_clip_too_short_to_judge_is_noted_and_not_judged() {
        let points = crate::spectrum::points_for(96_000);
        let bin_hz = 96_000.0 / points as f32;

        let levels = (0..=points / 2)
            .map(|bin| music_up_to(40_000.0)(bin as f32 * bin_hz))
            .collect();
        let spectrum = Spectrum::new(bin_hz, levels, Duration::from_secs(2));
        let padded = Levels {
            bits_in_use: Some(16),
            ..QUIET
        };

        let judgement = judged(Weighed {
            codec: Codec::Flac,
            rate: 96_000,
            declared_bits: Some(24),
            float: false,
            spectrum: &spectrum,
            levels: &padded,
            steps: &[],
        });

        assert_eq!(judgement.verdict, Verdict::NotJudged);
        assert_eq!(judgement.padded(), Some((16, 24)));
        assert!(judgement.findings.contains(&Finding::TooLittleHeard));
    }

    #[test]
    fn a_wall_is_worded_by_what_stands_there_at_the_files_own_rate() {
        let reading_at = |rate: u32, wall_hz: f32| {
            let spectrum = spectrum_of(rate, music_up_to(wall_hz));
            judged_as(Codec::Flac, rate, &spectrum, &QUIET)
                .findings
                .into_iter()
                .find_map(|finding| match finding {
                    Finding::Wall { reading, .. } => Some(reading),
                    _ => None,
                })
                .expect("a wall")
        };

        assert_eq!(
            reading_at(32_000, 15_000.0),
            WallReading::AntiAliasFilterOf(SampleRate::new(32_000).expect("a rate"))
        );
        assert_eq!(
            reading_at(22_050, 10_500.0),
            WallReading::AntiAliasFilterOf(SampleRate::new(22_050).expect("a rate"))
        );
        assert!(matches!(
            reading_at(32_000, 9_000.0),
            WallReading::LossyEncode(_)
        ));
        assert!(matches!(
            reading_at(44_100, 18_000.0),
            WallReading::LossyEncode(_)
        ));
        assert_eq!(reading_at(44_100, 20_300.0), WallReading::HighBitrateEncode);
        assert_eq!(reading_at(44_100, 21_600.0), WallReading::AntiAliasFilter);
    }

    #[test]
    fn a_few_seconds_are_not_enough_to_judge_a_spectrum() {
        let points = crate::spectrum::points_for(44_100);
        let bin_hz = 44_100.0 / points as f32;

        let levels = (0..=points / 2)
            .map(|bin| music_up_to(16_000.0)(bin as f32 * bin_hz))
            .collect();
        let spectrum = Spectrum::new(bin_hz, levels, Duration::from_secs(2));
        let judgement = judged_as(Codec::Flac, 44_100, &spectrum, &QUIET);

        assert_eq!(judgement.verdict, Verdict::NotJudged);
        assert!(judgement.findings.contains(&Finding::TooLittleHeard));
    }

    #[test]
    fn a_flac_on_aacs_quantiser_steps_is_fake_only_where_the_steps_stand_alone_and_counted() {
        let spectrum = spectrum_of(44_100, music_up_to(21_600.0));
        let weighed = |steps| {
            judged(Weighed {
                codec: Codec::Flac,
                rate: 44_100,
                declared_bits: Some(16),
                float: false,
                spectrum: &spectrum,
                levels: &QUIET,
                steps: &[steps],
            })
        };
        let stepped = Steps {
            coding: Coding::Aac,
            tell: Tell::QuantiserSteps,
            rate: 44_100,
            lattice: 0.15,
            control: 0.004,
            coefficients: 900_000,
        };

        let judgement = weighed(stepped);

        assert_eq!(judgement.verdict, Verdict::Fake);
        assert!(judgement.findings.contains(&Finding::QuantiserSteps {
            coding: Coding::Aac,
            resampled_from: None,
            lattice: 0.15
        }));

        let everywhere = weighed(Steps {
            control: 0.1,
            ..stepped
        });

        assert_eq!(everywhere.verdict, Verdict::Genuine);

        let few = weighed(Steps {
            coefficients: 10_000,
            ..stepped
        });

        assert_eq!(few.verdict, Verdict::Genuine);

        let weak = weighed(Steps {
            lattice: 0.03,
            coefficients: 30_000,
            ..stepped
        });

        assert_eq!(weak.verdict, Verdict::Genuine);

        let strong_among_few = weighed(Steps {
            lattice: 0.1,
            coefficients: 30_000,
            ..stepped
        });

        assert_eq!(strong_among_few.verdict, Verdict::Fake);

        let loose = weighed(Steps {
            lattice: 0.003,
            control: 0.0005,
            ..stepped
        });

        assert_eq!(loose.verdict, Verdict::Genuine);
        assert_eq!(
            judged_as(Codec::Aac, 44_100, &spectrum, &QUIET).verdict,
            Verdict::Lossy
        );
    }

    #[test]
    fn channels_coupled_on_opus_frames_are_fake_only_well_over_their_control_and_counted() {
        let spectrum = spectrum_of(48_000, music_up_to(19_900.0));
        let weighed = |steps| {
            judged(Weighed {
                codec: Codec::Flac,
                rate: 48_000,
                declared_bits: Some(16),
                float: false,
                spectrum: &spectrum,
                levels: &QUIET,
                steps: &[steps],
            })
        };
        let coupled = Steps {
            coding: Coding::Opus,
            tell: Tell::IntensityStereo,
            rate: 48_000,
            lattice: 0.3,
            control: 0.1,
            coefficients: 5_000,
        };

        let judgement = weighed(coupled);

        assert_eq!(judgement.verdict, Verdict::Fake);
        assert!(judgement.findings.contains(&Finding::IntensityStereo {
            coding: Coding::Opus,
            resampled_from: None,
            share: 0.3
        }));
        assert!(
            !judgement
                .findings
                .iter()
                .any(|finding| matches!(finding, Finding::QuantiserSteps { .. }))
        );

        let everywhere = weighed(Steps {
            lattice: 0.9,
            control: 0.88,
            ..coupled
        });

        assert_ne!(everywhere.verdict, Verdict::Fake);

        let few = weighed(Steps {
            coefficients: 1_000,
            ..coupled
        });

        assert_ne!(few.verdict, Verdict::Fake);

        let by_chance = weighed(Steps {
            lattice: 0.12,
            control: 0.1,
            ..coupled
        });

        assert_ne!(by_chance.verdict, Verdict::Fake);
    }

    #[test]
    fn a_dsd_stream_is_never_judged_by_its_decimated_spectrum() {
        let spectrum = spectrum_of(176_400, music_up_to(45_000.0));
        let judgement = judged_as(Codec::Dsd, 176_400, &spectrum, &QUIET);

        assert_eq!(judgement.verdict, Verdict::NotJudged);
        assert!(judgement.findings.contains(&Finding::FromDsd));
    }

    #[test]
    fn the_bitrate_is_guessed_from_where_the_wall_stands() {
        assert_eq!(LossyGuess::of(11_000), LossyGuess::UpTo64);
        assert_eq!(LossyGuess::of(16_000), LossyGuess::Near128);
        assert_eq!(LossyGuess::of(18_800), LossyGuess::Near192);
        assert_eq!(LossyGuess::of(19_600), LossyGuess::Near256);
        assert_eq!(LossyGuess::of(20_400), LossyGuess::Near320);

        for guess in LossyGuess::ALL {
            assert_eq!(LossyGuess::named(guess.as_str()), Some(guess));
        }

        for verdict in Verdict::ALL {
            assert_eq!(Verdict::named(verdict.as_str()), Some(verdict));
        }
    }

    #[test]
    fn every_finding_and_verdict_says_something() {
        let cutoff = Cutoff {
            hz: 16_100,
            drop_db: 60.0,
        };
        let findings = [
            Finding::Wall {
                cutoff,
                reading: WallReading::LossyEncode(LossyGuess::Near128),
            },
            Finding::Wall {
                cutoff,
                reading: WallReading::HighBitrateEncode,
            },
            Finding::Wall {
                cutoff,
                reading: WallReading::AntiAliasFilter,
            },
            Finding::Wall {
                cutoff: Cutoff {
                    hz: 15_000,
                    drop_db: 60.0,
                },
                reading: WallReading::AntiAliasFilterOf(SampleRate::new(32_000).expect("a rate")),
            },
            Finding::Rolloff { extent_hz: 15_000 },
            Finding::Upsampled { from_hz: 44_100 },
            Finding::Padded {
                effective: 16,
                declared: 24,
            },
            Finding::TooLittleHeard,
            Finding::FromDsd,
            Finding::MonoAsStereo,
            Finding::Clipped {
                samples: 12,
                runs: 3,
            },
            Finding::DcOffset { level: 0.1 },
            Finding::QuantiserSteps {
                coding: Coding::Mp3,
                resampled_from: None,
                lattice: 0.3,
            },
            Finding::QuantiserSteps {
                coding: Coding::Aac,
                resampled_from: Some(44_100),
                lattice: 0.3,
            },
        ];

        assert!(findings.iter().all(|finding| !finding.told().is_empty()));
        assert_eq!(
            Finding::Upsampled { from_hz: 44_100 }.told(),
            "Nothing stands above 22.05 kHz, where 44.1 kHz audio ends, as if it had been upsampled from it"
        );
        assert!(findings[0].told().contains("16.1 kHz"));
        assert!(findings[0].told().contains("128 kbps"));
        assert_eq!(
            findings[3].told(),
            "The spectrum ends at 15.0 kHz, 60 dB deep, where the anti-alias filter of 32 kHz audio stands"
        );
        assert!(findings[5].told().contains("44.1 kHz"));
        assert!(
            Verdict::ALL
                .iter()
                .all(|verdict| !verdict.told().is_empty())
        );
    }

    #[test]
    fn identical_channels_clipping_and_an_offset_are_noted() {
        let spectrum = spectrum_of(44_100, music_up_to(21_600.0));
        let levels = Levels {
            clipped: 12,
            clipped_runs: 3,
            dc: 0.05,
            stereo: Some(crate::Stereo {
                identical: true,
                correlation: Some(1.0),
            }),
            ..QUIET
        };

        let judgement = judged_as(Codec::Flac, 44_100, &spectrum, &levels);

        assert_eq!(judgement.verdict, Verdict::Genuine);
        assert!(judgement.findings.contains(&Finding::MonoAsStereo));
        assert!(judgement.findings.contains(&Finding::Clipped {
            samples: 12,
            runs: 3
        }));
        assert!(
            judgement
                .findings
                .contains(&Finding::DcOffset { level: 0.05 })
        );
    }
}
