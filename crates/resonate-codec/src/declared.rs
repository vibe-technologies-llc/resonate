use resonate_core::{Encoder, Frames, SampleRate, StreamSpec, eq::Frequency};
use symphonia::core::codecs::audio::AudioCodecParameters;

use crate::{Codec, TagSet, prescan::Prescan};

const VORBIS_NOMINAL_BITRATE_AT: usize = 20;
const BITS_A_BYTE: u128 = 8;

pub(crate) fn encoders_lowpass(
    params: &AudioCodecParameters,
    spec: StreamSpec,
    duration: Option<Frames>,
    prescan: &Prescan,
    tags: &TagSet,
) -> Option<Frequency> {
    let encoder = match Codec::from_id(params.codec) {
        Codec::Mp3 => Encoder::of_a_lame_tag(prescan.lame_lowpass),
        Codec::Aac => Encoder::of_an_mp4(tags.encoder.as_deref()?, prescan.boxes.average_bitrate?),
        Codec::Vorbis => Encoder::of_vorbis(
            prescan
                .vorbis_vendor
                .as_deref()
                .into_iter()
                .chain(tags.encoder.as_deref()),
            vorbis_nominal_bitrate(params.extra_data.as_deref()?)?,
        ),
        Codec::Opus => Encoder::of_opus(
            prescan
                .opus_comment
                .as_ref()
                .map(|comment| comment.vendor.as_str())
                .into_iter()
                .chain(tags.encoder.as_deref()),
            opus_average_bitrate(prescan, duration, spec.rate)?,
        ),
        Codec::Flac
        | Codec::Alac
        | Codec::Dsd
        | Codec::Pcm
        | Codec::WavPack
        | Codec::WavPackHybrid
        | Codec::MonkeysAudio
        | Codec::Adpcm
        | Codec::Unknown => None,
    }?;
    encoder.lowpass(spec.rate, spec.channels.count())
}

fn vorbis_nominal_bitrate(identification: &[u8]) -> Option<u32> {
    let nominal = identification.get(VORBIS_NOMINAL_BITRATE_AT..VORBIS_NOMINAL_BITRATE_AT + 4)?;

    u32::try_from(i32::from_le_bytes(nominal.try_into().ok()?)).ok()
}

fn opus_average_bitrate(
    prescan: &Prescan,
    duration: Option<Frames>,
    rate: SampleRate,
) -> Option<u32> {
    let frames = duration?.0;

    if frames == 0 {
        return None;
    }

    let size = prescan.walked.as_ref()?.size;
    let audio_bytes = size.checked_sub(prescan.opus_comment.as_ref()?.audio_from)?;
    let bits = u128::from(audio_bytes) * BITS_A_BYTE * u128::from(rate.hz());

    u32::try_from(bits / u128::from(frames))
        .ok()
        .filter(|bitrate| *bitrate > 0)
}
