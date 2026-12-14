use std::{num::NonZeroU8, ops::RangeInclusive};

use crate::{ChannelCount, SampleRate, eq::Frequency};

const HERTZ_A_LAME_LOWPASS_STEP: f64 = 100.0;

const FFMPEG_MUXER: &str = "Lavf";
const FFMPEG_CODECS: &str = "Lavc";
const LIBVORBIS_THROUGH_FFMPEG: &str = "libvorbis";
const LIBVORBIS_VENDOR: &str = "Xiph.Org libVorbis I ";
const LIBVORBIS_TABLES_SINCE: u32 = 20_040_629;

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

const LIBVORBIS_STEREO_RATES_HZ: RangeInclusive<u32> = 40_000..=50_000;
const LIBVORBIS_STEREO_BITS_A_CHANNEL: [f64; 12] = [
    22_500.0, 32_000.0, 40_000.0, 48_000.0, 56_000.0, 64_000.0, 80_000.0, 96_000.0, 112_000.0,
    128_000.0, 160_000.0, 250_001.0,
];
const LIBVORBIS_STEREO_LOWPASS_KHZ: [f64; 12] = [
    13.9, 15.1, 15.8, 16.5, 17.2, 18.9, 20.1, 48.0, 999.0, 999.0, 999.0, 999.0,
];
const HERTZ_A_KILOHERTZ: f64 = 1_000.0;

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
            Self::TwoLoop => ffmpeg_cutoff_hz(bits_a_channel, rate_hz).max(FFMPEG_NARROWEST_HZ),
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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Encoder {
    Lame {
        lowpass: NonZeroU8,
    },
    FfmpegAac {
        coder: FfmpegAacCoder,
        average_bitrate: u32,
    },
    Libvorbis {
        nominal_bitrate: u32,
    },
}

impl Encoder {
    pub fn of_a_lame_tag(lowpass: u8) -> Option<Self> {
        NonZeroU8::new(lowpass).map(|lowpass| Self::Lame { lowpass })
    }

    pub fn of_an_mp4(tool: &str, average_bitrate: u32) -> Option<Self> {
        let coder = FfmpegAacCoder::muxed_by(Lavf::named_by(tool)?)?;

        (average_bitrate > 0).then_some(Self::FfmpegAac {
            coder,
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
            Self::Libvorbis { nominal_bitrate } => {
                libvorbis_stereo_lowpass_hz(nominal_bitrate, rate, channels)?
            }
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

        assert_eq!(lavf("Lavf58.76.100"), Some(20_000.0));
        assert_eq!(lavf("Lavf62.12.100"), Some(20_000.0));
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
        assert_eq!(lavf("FAAC 2.1.0"), None);
        assert_eq!(lavf("iTunes 12.13"), None);
    }

    #[test]
    fn ffmpegs_aac_cuts_lower_the_fewer_bits_each_channel_has() {
        let at = |bitrate: u32, tool: &str| {
            hertz(Encoder::of_an_mp4(tool, bitrate), SampleRate::HZ_44100).map(f64::round)
        };

        assert_eq!(at(128_000, "Lavf61.7.100"), Some(16_000.0));
        assert_eq!(at(192_000, "Lavf61.7.100"), Some(18_000.0));
        assert_eq!(at(64_000, "Lavf61.7.100"), Some(9_500.0));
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
