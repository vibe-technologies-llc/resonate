use std::{num::NonZeroU8, ops::RangeInclusive};

use crate::{ChannelCount, SampleRate, eq::Frequency};

const HERTZ_A_LAME_LOWPASS_STEP: f64 = 100.0;

const FFMPEG_MUXER: &str = "Lavf";
const FFMPEG_CODECS: &str = "Lavc";
const FAAC_TOOL: &str = "FAAC ";
const LIBVORBIS_THROUGH_FFMPEG: &str = "libvorbis";
const LIBVORBIS_VENDOR: &str = "Xiph.Org libVorbis I ";
const LIBVORBIS_TABLES_SINCE: u32 = 20_040_629;
const LIBOPUS_THROUGH_FFMPEG: &str = "libopus";
const LIBOPUS_VENDOR: &str = "libopus ";

const TWO_LOOP_RELEASES: RangeInclusive<Lavf> = Lavf::new(57, 25)..=Lavf::new(63, 1);
const NOISE_TO_MASK_LADDER: RangeInclusive<Lavf> = Lavf::new(63, 16)..=Lavf::new(63, 21);
const NOISE_TO_MASK_LADDER_FROM_BITS: f64 = 24_000.0;
const NOISE_TO_MASK_RATES: [f64; 6] = [24_000.0, 32_000.0, 48_000.0, 64_000.0, 96_000.0, 192_000.0];
const NOISE_TO_MASK_BANDWIDTHS: [f64; 6] =
    [14_000.0, 14_000.0, 15_000.0, 16_000.0, 19_500.0, 22_000.0];
const EXTENSIONS_COMPENSATED: f64 = 1.15;
const FFMPEG_WIDEST_HZ: f64 = 22_000.0;
const FFMPEG_NARROWEST_HZ: f64 = 3_000.0;
const NOISE_TO_MASK_NARROWEST_HZ: f64 = 8_000.0;

const FAAC_RATIO_RELEASES: RangeInclusive<FaacRelease> =
    FaacRelease::new(1, 29, 9)..=FaacRelease::new(1, 40, u32::MAX);
const FAAC_ONE_FIFTY_RELEASES: RangeInclusive<FaacRelease> =
    FaacRelease::new(1, 50, 0)..=FaacRelease::new(1, 50, u32::MAX);
const FAAC_TWO_ZERO_TO_ONE_RELEASES: RangeInclusive<FaacRelease> =
    FaacRelease::new(2, 0, 0)..=FaacRelease::new(2, 1, u32::MAX);
const FAAC_CEILING_RELEASES: RangeInclusive<FaacRelease> =
    FaacRelease::new(2, 2, 0)..=FaacRelease::new(2, 2, u32::MAX);
const FAAC_NARROWEST_HZ: f64 = 100.0;
const FAAC_RATIO_FACTOR: f64 = 0.42;
const FAAC_RATIO_REFERENCE_BITS: f64 = 50_000.0;
const FAAC_RATIO_CEILING_HZ: f64 = 18_000.0;
const FAAC_PIECEWISE_RATES: [f64; 5] = [0.0, 16_000.0, 32_000.0, 64_000.0, 128_000.0];
const FAAC_PIECEWISE_BANDWIDTHS: [f64; 5] = [4_000.0, 6_000.0, 11_000.0, 18_500.0, 20_000.0];
const FAAC_CEILING_RATES: [f64; 4] = [8_000.0, 12_000.0, 32_000.0, 48_000.0];
const FAAC_CEILING_BANDWIDTHS: [f64; 4] = [9_250.0, 14_250.0, 14_250.0, 18_750.0];

const LIBVORBIS_STEREO_RATES_HZ: RangeInclusive<u32> = 40_000..=50_000;
const LIBVORBIS_STEREO_BITS_A_CHANNEL: [f64; 12] = [
    22_500.0, 32_000.0, 40_000.0, 48_000.0, 56_000.0, 64_000.0, 80_000.0, 96_000.0, 112_000.0,
    128_000.0, 160_000.0, 250_001.0,
];
const LIBVORBIS_STEREO_LOWPASS_KHZ: [f64; 12] = [
    13.9, 15.1, 15.8, 16.5, 17.2, 18.9, 20.1, 48.0, 999.0, 999.0, 999.0, 999.0,
];
const HERTZ_A_KILOHERTZ: f64 = 1_000.0;

const OPUS_MAJOR: u32 = 1;
const OPUS_ONE_THREE_MINORS: RangeInclusive<u32> = 3..=6;
const OPUS_NARROWBAND_HZ: f64 = 4_000.0;
const OPUS_BAND_CUTOFFS_HZ: [f64; 4] = [6_000.0, 8_000.0, 12_000.0, 20_000.0];
const OPUS_ONE_ZERO_MONO_THRESHOLDS: [u32; 4] = [14_000, 18_000, 24_000, 33_000];
const OPUS_ONE_ZERO_STEREO_THRESHOLDS: [u32; 4] = [14_000, 18_000, 24_000, 48_000];
const OPUS_ONE_ONE_MONO_THRESHOLDS: [u32; 4] = [12_000, 15_000, 18_000, 22_000];
const OPUS_ONE_ONE_STEREO_THRESHOLDS: [u32; 4] = [12_000, 18_000, 21_000, 30_000];
const OPUS_ONE_TWO_THRESHOLDS: [u32; 4] = [10_000, 11_000, 13_500, 14_000];
const OPUS_ONE_THREE_THRESHOLDS: [u32; 4] = [9_000, 9_000, 11_000, 12_000];

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
struct Lavf {
    major: u32,
    minor: u32,
}

impl Lavf {
    const fn new(major: u32, minor: u32) -> Self {
        Self { major, minor }
    }

    fn named_by(tool: &str) -> Option<Self> {
        let mut parts = tool.strip_prefix(FFMPEG_MUXER)?.split('.');

        let major = parts.next()?.parse().ok()?;
        let minor = parts.next()?.parse().ok()?;

        Some(Self::new(major, minor))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FfmpegAacCoder {
    TwoLoop,
    NoiseToMask,
}

impl FfmpegAacCoder {
    fn muxed_by(lavf: Lavf) -> Option<Self> {
        if TWO_LOOP_RELEASES.contains(&lavf) {
            return Some(Self::TwoLoop);
        }
        NOISE_TO_MASK_LADDER
            .contains(&lavf)
            .then_some(Self::NoiseToMask)
    }

    fn bandwidth_hz(self, bits_a_channel: f64, rate_hz: f64) -> f64 {
        match self {
            Self::TwoLoop => ffmpeg_cutoff_hz(bits_a_channel * EXTENSIONS_COMPENSATED, rate_hz)
                .max(FFMPEG_NARROWEST_HZ),

            Self::NoiseToMask => {
                let laddered = if bits_a_channel >= NOISE_TO_MASK_LADDER_FROM_BITS {
                    noise_to_mask_ladder_hz(bits_a_channel)
                        .min(FFMPEG_WIDEST_HZ)
                        .min(rate_hz / 2.0)
                } else {
                    ffmpeg_cutoff_hz(bits_a_channel * EXTENSIONS_COMPENSATED, rate_hz)
                        .max(FFMPEG_NARROWEST_HZ)
                };
                laddered.max(NOISE_TO_MASK_NARROWEST_HZ).min(rate_hz / 2.0)
            }
        }
    }
}

fn ffmpeg_cutoff_hz(bits_a_channel: f64, rate_hz: f64) -> f64 {
    (bits_a_channel / 5.0)
        .max(bits_a_channel * 15.0 / 32.0 - 5_500.0)
        .min(3_000.0 + bits_a_channel / 4.0)
        .min(12_000.0 + bits_a_channel / 16.0)
        .min(FFMPEG_WIDEST_HZ)
        .min(rate_hz / 2.0)
}

fn noise_to_mask_ladder_hz(bits_a_channel: f64) -> f64 {
    let last_step = NOISE_TO_MASK_RATES.len() - 2;
    let step = (0..last_step)
        .take_while(|step| {
            NOISE_TO_MASK_RATES
                .get(step + 1)
                .is_some_and(|rate| bits_a_channel > *rate)
        })
        .count();

    interpolated(
        &NOISE_TO_MASK_RATES,
        &NOISE_TO_MASK_BANDWIDTHS,
        step,
        bits_a_channel,
    )
}

fn interpolated(along: &[f64], values: &[f64], step: usize, at: f64) -> f64 {
    let (Some(from), Some(to), Some(low), Some(high)) = (
        along.get(step),
        along.get(step + 1),
        values.get(step),
        values.get(step + 1),
    ) else {
        return values.last().copied().unwrap_or_default();
    };
    low + (high - low) * (at - from) / (to - from)
}

fn clamped_ladder_hz(along: &[f64], values: &[f64], at: f64) -> f64 {
    if at <= along.first().copied().unwrap_or_default() {
        return values.first().copied().unwrap_or_default();
    }

    if at >= along.last().copied().unwrap_or_default() {
        return values.last().copied().unwrap_or_default();
    }

    let step = along
        .windows(2)
        .position(|pair| matches!(pair, [from, to] if (*from..=*to).contains(&at)))
        .unwrap_or_default();
    interpolated(along, values, step, at)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
struct FaacRelease {
    major: u32,
    minor: u32,
    patch: u32,
}

impl FaacRelease {
    const fn new(major: u32, minor: u32, patch: u32) -> Self {
        Self {
            major,
            minor,
            patch,
        }
    }

    fn named_by(tool: &str) -> Option<Self> {
        let mut parts = tool
            .strip_prefix(FAAC_TOOL)?
            .split_whitespace()
            .next()?
            .split('.');

        let major = parts.next()?.parse().ok()?;
        let minor = parts.next()?.parse().ok()?;
        let patch = match parts.next() {
            Some(part) => part.parse().ok()?,
            None => 0,
        };

        parts
            .all(|part| part.parse::<u32>().is_ok())
            .then_some(Self::new(major, minor, patch))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FaacLadder {
    Ratio,
    Piecewise,
    Ceiling,
}

impl FaacLadder {
    fn named_by(tool: &str) -> Option<Self> {
        let release = FaacRelease::named_by(tool)?;

        if FAAC_RATIO_RELEASES.contains(&release) {
            return Some(Self::Ratio);
        }

        if FAAC_ONE_FIFTY_RELEASES.contains(&release)
            || FAAC_TWO_ZERO_TO_ONE_RELEASES.contains(&release)
        {
            return Some(Self::Piecewise);
        }
        FAAC_CEILING_RELEASES
            .contains(&release)
            .then_some(Self::Ceiling)
    }

    fn bandwidth_hz(self, bits_a_channel: f64, rate_hz: f64) -> f64 {
        let raw = match self {
            Self::Ratio => (bits_a_channel * rate_hz * FAAC_RATIO_FACTOR
                / FAAC_RATIO_REFERENCE_BITS)
                .min(FAAC_RATIO_CEILING_HZ),
            Self::Piecewise => clamped_ladder_hz(
                &FAAC_PIECEWISE_RATES,
                &FAAC_PIECEWISE_BANDWIDTHS,
                bits_a_channel,
            ),
            Self::Ceiling => clamped_ladder_hz(
                &FAAC_CEILING_RATES,
                &FAAC_CEILING_BANDWIDTHS,
                bits_a_channel,
            ),
        };
        raw.max(FAAC_NARROWEST_HZ).min(rate_hz / 2.0)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LibopusLadder {
    OneZero,
    OneOne,
    OneTwo,
    OneThree,
}

impl LibopusLadder {
    fn named_by(name: &str) -> Option<Self> {
        if let Some(versioned) = name.strip_prefix(LIBOPUS_VENDOR) {
            let numbers = versioned.split_whitespace().next()?.split('-').next()?;
            let mut parts = numbers.split('.');

            let major: u32 = parts.next()?.parse().ok()?;
            let minor: u32 = parts.next()?.parse().ok()?;

            if !parts.all(|part| part.parse::<u32>().is_ok()) || major != OPUS_MAJOR {
                return None;
            }

            return match minor {
                0 => Some(Self::OneZero),
                1 => Some(Self::OneOne),
                2 => Some(Self::OneTwo),
                minor if OPUS_ONE_THREE_MINORS.contains(&minor) => Some(Self::OneThree),
                _ => None,
            };
        }
        (name.starts_with(FFMPEG_CODECS)
            && name
                .rsplit(' ')
                .next()
                .is_some_and(|encoder| encoder == LIBOPUS_THROUGH_FFMPEG))
        .then_some(Self::OneThree)
    }

    fn bandwidth_hz(self, average_bitrate: u32, channels: ChannelCount) -> Option<f64> {
        let thresholds = match (self, channels) {
            (Self::OneZero, ChannelCount::MONO) => OPUS_ONE_ZERO_MONO_THRESHOLDS,
            (Self::OneZero, ChannelCount::STEREO) => OPUS_ONE_ZERO_STEREO_THRESHOLDS,
            (Self::OneOne, ChannelCount::MONO) => OPUS_ONE_ONE_MONO_THRESHOLDS,
            (Self::OneOne, ChannelCount::STEREO) => OPUS_ONE_ONE_STEREO_THRESHOLDS,
            (Self::OneTwo, ChannelCount::MONO | ChannelCount::STEREO) => OPUS_ONE_TWO_THRESHOLDS,

            (Self::OneThree, ChannelCount::MONO | ChannelCount::STEREO) => {
                OPUS_ONE_THREE_THRESHOLDS
            }

            _ => return None,
        };
        let cutoff = thresholds
            .into_iter()
            .zip(OPUS_BAND_CUTOFFS_HZ)
            .rev()
            .find_map(|(threshold, hertz)| (average_bitrate >= threshold).then_some(hertz))
            .unwrap_or(OPUS_NARROWBAND_HZ);
        Some(cutoff)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Encoder {
    Lame {
        lowpass: NonZeroU8,
    },
    FfmpegAac {
        coder: FfmpegAacCoder,
        average_bitrate: u32,
    },
    Faac {
        ladder: FaacLadder,
        average_bitrate: u32,
    },
    Libvorbis {
        nominal_bitrate: u32,
    },
    Libopus {
        ladder: LibopusLadder,
        average_bitrate: u32,
    },
}

impl Encoder {
    pub fn of_a_lame_tag(lowpass: u8) -> Option<Self> {
        NonZeroU8::new(lowpass).map(|lowpass| Self::Lame { lowpass })
    }

    pub fn of_an_mp4(tool: &str, average_bitrate: u32) -> Option<Self> {
        if average_bitrate == 0 {
            return None;
        }

        if let Some(coder) = Lavf::named_by(tool).and_then(FfmpegAacCoder::muxed_by) {
            return Some(Self::FfmpegAac {
                coder,
                average_bitrate,
            });
        }
        FaacLadder::named_by(tool).map(|ladder| Self::Faac {
            ladder,
            average_bitrate,
        })
    }

    pub fn of_vorbis<'a>(
        names: impl IntoIterator<Item = &'a str>,
        nominal_bitrate: u32,
    ) -> Option<Self> {
        names
            .into_iter()
            .any(names_libvorbis)
            .then_some(Self::Libvorbis { nominal_bitrate })
            .filter(|_| nominal_bitrate > 0)
    }

    pub fn of_opus<'a>(
        names: impl IntoIterator<Item = &'a str>,
        average_bitrate: u32,
    ) -> Option<Self> {
        if average_bitrate == 0 {
            return None;
        }

        let ladder = names.into_iter().find_map(LibopusLadder::named_by)?;
        Some(Self::Libopus {
            ladder,
            average_bitrate,
        })
    }

    pub fn lowpass(self, rate: SampleRate, channels: ChannelCount) -> Option<Frequency> {
        let rate_hz = f64::from(rate.hz());
        let hertz = match self {
            Self::Lame { lowpass } => f64::from(lowpass.get()) * HERTZ_A_LAME_LOWPASS_STEP,
            Self::FfmpegAac {
                coder,
                average_bitrate,
            } => coder.bandwidth_hz(
                f64::from(average_bitrate) / f64::from(channels.get()),
                rate_hz,
            ),
            Self::Faac {
                ladder,
                average_bitrate,
            } => ladder.bandwidth_hz(
                f64::from(average_bitrate) / f64::from(channels.get()),
                rate_hz,
            ),

            Self::Libvorbis { nominal_bitrate } => {
                libvorbis_stereo_lowpass_hz(nominal_bitrate, rate, channels)?
            }

            Self::Libopus {
                ladder,
                average_bitrate,
            } => ladder.bandwidth_hz(average_bitrate, channels)?,
        };
        Frequency::from_hertz(hertz.min(rate_hz / 2.0)).ok()
    }
}

fn names_libvorbis(name: &str) -> bool {
    if let Some(dated) = name.strip_prefix(LIBVORBIS_VENDOR) {
        return dated
            .get(..8)
            .and_then(|date| date.parse::<u32>().ok())
            .is_some_and(|date| date >= LIBVORBIS_TABLES_SINCE);
    }
    name.starts_with(FFMPEG_CODECS)
        && name
            .rsplit(' ')
            .next()
            .is_some_and(|encoder| encoder == LIBVORBIS_THROUGH_FFMPEG)
}

fn libvorbis_stereo_lowpass_hz(
    nominal_bitrate: u32,
    rate: SampleRate,
    channels: ChannelCount,
) -> Option<f64> {
    if channels != ChannelCount::STEREO || !LIBVORBIS_STEREO_RATES_HZ.contains(&rate.hz()) {
        return None;
    }

    let bits_a_channel = f64::from(nominal_bitrate) / f64::from(channels.get());
    let step = LIBVORBIS_STEREO_BITS_A_CHANNEL
        .windows(2)
        .position(|pair| matches!(pair, [from, to] if (*from..*to).contains(&bits_a_channel)))?;

    Some(
        interpolated(
            &LIBVORBIS_STEREO_BITS_A_CHANNEL,
            &LIBVORBIS_STEREO_LOWPASS_KHZ,
            step,
            bits_a_channel,
        ) * HERTZ_A_KILOHERTZ,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hertz(encoder: Option<Encoder>, rate: SampleRate) -> Option<f64> {
        encoder?
            .lowpass(rate, ChannelCount::STEREO)
            .map(Frequency::hertz)
    }

    #[test]
    fn a_lame_tag_names_its_lowpass_in_hundreds_of_hertz_and_a_zero_names_none() {
        assert_eq!(
            hertz(Encoder::of_a_lame_tag(170), SampleRate::HZ_44100),
            Some(17_000.0)
        );
        assert_eq!(
            hertz(Encoder::of_a_lame_tag(221), SampleRate::HZ_44100),
            Some(22_050.0),
            "a lowpass past Nyquist was not read as the whole band"
        );
        assert_eq!(Encoder::of_a_lame_tag(0), None);
    }

    #[test]
    fn ffmpegs_aac_is_named_by_the_releases_whose_cutoffs_are_known() {
        let lavf = |tool: &str| hertz(Encoder::of_an_mp4(tool, 256_000), SampleRate::HZ_44100);

        assert_eq!(lavf("Lavf58.76.100"), Some(21_200.0));
        assert_eq!(lavf("Lavf62.12.100"), Some(21_200.0));
        assert_eq!(lavf("Lavf63.16.100").map(f64::round), Some(20_333.0));
        assert_eq!(
            lavf("Lavf63.8.100"),
            None,
            "a snapshot of a changing ladder was named"
        );
        assert_eq!(
            lavf("Lavf64.0.100"),
            None,
            "a release not yet read was named"
        );
        assert_eq!(lavf("Lavf56.40.101"), None);
        assert_eq!(lavf("iTunes 12.13"), None);
    }

    #[test]
    fn faac_is_named_by_its_three_released_ladders_and_no_other() {
        let faac = |tool: &str, bitrate: u32, rate: SampleRate| {
            hertz(Encoder::of_an_mp4(tool, bitrate), rate).map(f64::round)
        };

        assert_eq!(faac("FAAC 1.28", 128_000, SampleRate::HZ_44100), None);
        assert_eq!(faac("FAAC 1.29.8", 128_000, SampleRate::HZ_44100), None);
        assert_eq!(faac("FAAC 1.45.0", 128_000, SampleRate::HZ_44100), None);
        assert_eq!(faac("FAAC 2.3.0", 128_000, SampleRate::HZ_44100), None);
        assert_eq!(faac("FAAC 2.1.0", 0, SampleRate::HZ_44100), None);

        assert_eq!(
            faac("FAAC 1.29.9", 64_000, SampleRate::HZ_44100),
            Some(11_854.0)
        );
        assert_eq!(
            faac("FAAC 1.29.9.2", 64_000, SampleRate::HZ_44100),
            Some(11_854.0)
        );
        assert_eq!(
            faac("FAAC 1.30", 64_000, SampleRate::HZ_44100),
            Some(11_854.0)
        );
        assert_eq!(
            faac("FAAC 1.31.1", 128_000, SampleRate::HZ_44100),
            Some(18_000.0)
        );
        assert_eq!(
            faac("FAAC 1.40.0", 64_000, SampleRate::HZ_48000),
            Some(12_902.0)
        );

        assert_eq!(
            faac("FAAC 1.50.0", 32_000, SampleRate::HZ_44100),
            Some(6_000.0)
        );
        assert_eq!(
            faac("FAAC 2.0.0", 64_000, SampleRate::HZ_44100),
            Some(11_000.0)
        );
        assert_eq!(
            faac("FAAC 2.1.0", 96_000, SampleRate::HZ_44100),
            Some(14_750.0)
        );
        assert_eq!(
            faac("FAAC 2.1.0", 128_000, SampleRate::HZ_44100),
            Some(18_500.0)
        );
        assert_eq!(
            faac("FAAC 2.1.0", 192_000, SampleRate::HZ_44100),
            Some(19_250.0)
        );
        assert_eq!(
            faac("FAAC 2.1.0", 256_000, SampleRate::HZ_44100),
            Some(20_000.0)
        );
        assert_eq!(
            faac("FAAC 2.1.0", 320_000, SampleRate::HZ_44100),
            Some(20_000.0)
        );

        assert_eq!(
            faac("FAAC 2.2.0", 16_000, SampleRate::HZ_44100),
            Some(9_250.0)
        );
        assert_eq!(
            faac("FAAC 2.2.0", 20_000, SampleRate::HZ_44100),
            Some(11_750.0)
        );
        assert_eq!(
            faac("FAAC 2.2.0", 48_000, SampleRate::HZ_44100),
            Some(14_250.0)
        );
        assert_eq!(
            faac("FAAC 2.2.0", 80_000, SampleRate::HZ_44100),
            Some(16_500.0)
        );
        assert_eq!(
            faac("FAAC 2.2.0", 96_000, SampleRate::HZ_44100),
            Some(18_750.0)
        );
        assert_eq!(
            faac("FAAC 2.2.0", 256_000, SampleRate::HZ_44100),
            Some(18_750.0)
        );
        assert_eq!(
            faac("FAAC 2.2.0", 64_000, SampleRate::HZ_22050),
            Some(11_025.0)
        );
    }

    #[test]
    fn libopus_steps_between_its_fixed_bands_by_version_and_channel_count() {
        let opus = |names: &[&str], bitrate: u32, channels: ChannelCount| {
            Encoder::of_opus(names.iter().copied(), bitrate)?
                .lowpass(SampleRate::HZ_48000, channels)
                .map(Frequency::hertz)
        };

        assert_eq!(
            opus(&["libopus 1.5.2"], 8_000, ChannelCount::STEREO),
            Some(4_000.0)
        );
        assert_eq!(
            opus(&["libopus 1.5.2"], 9_000, ChannelCount::STEREO),
            Some(8_000.0)
        );
        assert_eq!(
            opus(&["libopus 1.5.2"], 11_000, ChannelCount::STEREO),
            Some(12_000.0)
        );
        assert_eq!(
            opus(&["libopus 1.5.2"], 12_000, ChannelCount::STEREO),
            Some(20_000.0)
        );
        assert_eq!(
            opus(&["libopus 1.5.2-fixed"], 64_000, ChannelCount::MONO),
            Some(20_000.0)
        );
        assert_eq!(
            opus(
                &["Lavf63.16.100", "Lavc63.24.100 libopus"],
                64_000,
                ChannelCount::STEREO
            ),
            Some(20_000.0)
        );

        assert_eq!(
            opus(&["libopus 1.2.1"], 9_500, ChannelCount::STEREO),
            Some(4_000.0)
        );
        assert_eq!(
            opus(&["libopus 1.2.1"], 10_000, ChannelCount::STEREO),
            Some(6_000.0)
        );
        assert_eq!(
            opus(&["libopus 1.2.1"], 11_000, ChannelCount::STEREO),
            Some(8_000.0)
        );
        assert_eq!(
            opus(&["libopus 1.2.1"], 13_500, ChannelCount::STEREO),
            Some(12_000.0)
        );
        assert_eq!(
            opus(&["libopus 1.2.1"], 14_000, ChannelCount::STEREO),
            Some(20_000.0)
        );

        assert_eq!(
            opus(&["libopus 1.1.5"], 25_000, ChannelCount::MONO),
            Some(20_000.0)
        );
        assert_eq!(
            opus(&["libopus 1.1.5"], 25_000, ChannelCount::STEREO),
            Some(12_000.0)
        );
        assert_eq!(
            opus(&["libopus 1.1.5"], 30_000, ChannelCount::STEREO),
            Some(20_000.0)
        );

        assert_eq!(
            opus(&["libopus 1.0.3"], 35_000, ChannelCount::MONO),
            Some(20_000.0)
        );
        assert_eq!(
            opus(&["libopus 1.0.3"], 35_000, ChannelCount::STEREO),
            Some(12_000.0)
        );
        assert_eq!(
            opus(&["libopus 1.0.3"], 48_000, ChannelCount::STEREO),
            Some(20_000.0)
        );

        let surround = ChannelCount::new(6).expect("six channels");

        assert_eq!(opus(&["libopus 1.5.2"], 256_000, surround), None);
        assert_eq!(Encoder::of_opus(["libopus 0.9.14"], 64_000), None);
        assert_eq!(Encoder::of_opus(["libopus 1.7.0"], 64_000), None);
        assert_eq!(Encoder::of_opus(["libopus 2.0.0"], 64_000), None);
        assert_eq!(Encoder::of_opus(["Lavc63.24.100 opus"], 64_000), None);
        assert_eq!(Encoder::of_opus(["Lavf63.16.100"], 64_000), None);
        assert_eq!(Encoder::of_opus(["libopus 1.5.2"], 0), None);
    }

    #[test]
    fn ffmpegs_aac_cuts_lower_the_fewer_bits_each_channel_has() {
        let at = |bitrate: u32, tool: &str| {
            hertz(Encoder::of_an_mp4(tool, bitrate), SampleRate::HZ_44100).map(f64::round)
        };

        assert_eq!(at(128_000, "Lavf61.7.100"), Some(16_600.0));
        assert_eq!(at(192_000, "Lavf61.7.100"), Some(18_900.0));
        assert_eq!(at(64_000, "Lavf61.7.100"), Some(11_750.0));
        assert_eq!(at(128_000, "Lavf63.16.100"), Some(16_000.0));
        assert_eq!(at(192_000, "Lavf63.16.100"), Some(19_500.0));
        assert_eq!(at(320_000, "Lavf63.16.100"), Some(21_167.0));
        assert_eq!(at(32_000, "Lavf63.16.100"), Some(8_000.0));
    }

    #[test]
    fn libvorbis_is_read_from_its_nominal_bitrate_and_past_q5_keeps_the_whole_band() {
        let named = |nominal: u32| {
            hertz(
                Encoder::of_vorbis(["Lavf63.16.100", "Lavc63.24.100 libvorbis"], nominal),
                SampleRate::HZ_44100,
            )
            .map(f64::round)
        };

        assert_eq!(named(64_000), Some(15_100.0));
        assert_eq!(named(112_000), Some(17_200.0));
        assert_eq!(named(128_000), Some(18_900.0));
        assert_eq!(named(144_000), Some(19_500.0));
        assert_eq!(named(176_000), Some(22_050.0));
        assert_eq!(named(192_000), Some(22_050.0));
        assert_eq!(named(320_000), Some(22_050.0));
    }

    #[test]
    fn only_libvorbis_is_read_and_only_its_stereo_tables() {
        let nominal = 112_000;

        assert!(
            Encoder::of_vorbis(
                ["Xiph.Org libVorbis I 20200704 (Reducing Environment)"],
                nominal
            )
            .is_some()
        );
        assert_eq!(
            Encoder::of_vorbis(["Xiph.Org libVorbis I 20020717"], nominal),
            None,
            "a libvorbis older than its present tables was named"
        );
        assert_eq!(
            Encoder::of_vorbis(
                ["AO; aoTuV b6.03 [20110424] (based on Xiph.Org's libVorbis)"],
                nominal
            ),
            None
        );
        assert_eq!(Encoder::of_vorbis(["Lavc63.24.100 vorbis"], nominal), None);
        assert_eq!(Encoder::of_vorbis(["Lavf63.16.100"], nominal), None);

        let libvorbis = Encoder::of_vorbis(["Lavc63.24.100 libvorbis"], nominal);

        assert_eq!(
            hertz(libvorbis, SampleRate::HZ_48000).map(f64::round),
            Some(17_200.0)
        );
        assert_eq!(hertz(libvorbis, SampleRate::HZ_22050), None);
        assert_eq!(
            libvorbis.and_then(|encoder| encoder.lowpass(SampleRate::HZ_44100, ChannelCount::MONO)),
            None
        );
    }
}
