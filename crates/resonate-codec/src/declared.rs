use resonate_core::{Encoder, StreamSpec, eq::Frequency};
use symphonia::core::codecs::audio::AudioCodecParameters;

use crate::{Codec, TagSet, prescan::Prescan};

const VORBIS_NOMINAL_BITRATE_AT: usize = 20;

pub(crate) fn encoders_lowpass(
    params: &AudioCodecParameters,
    spec: StreamSpec,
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
        Codec::Flac
        | Codec::Alac
        | Codec::Dsd
        | Codec::Pcm
        | Codec::Opus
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
