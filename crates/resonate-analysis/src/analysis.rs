use std::{
    sync::{
        atomic::{AtomicU64, Ordering},
        mpsc,
    },
    thread,
    time::Duration,
};

use resonate_codec::{Codec, Decoder, MediaInfo, Sources};
use resonate_core::{
    Chromaprint, Feel, FrameSpan, Frames, MediaLocation, SampleData, SampleFormat, SampleRate,
    StreamSpec,
};

use crate::{
    AnalysisOp, BandFigures, BandLevels, BandPeaks, Envelope, Error, Judgement, Levels, Loudness,
    Result, Spectrogram, Spectrum, Steps, Watching,
    bands::Transformed,
    conform::Walking,
    crew::{Crew, Noting},
    envelope::Enveloping,
    levels::Leveling,
    loudness::Metering,
    print::Printing,
    pulse::{Pulse, Pulsing},
    relay::{joined, relay},
    spectrogram::Spectrographing,
    spectrum::{Transforming, heard_channels},
    split::Splitting,
    tonality::key_of,
    verdict::{Weighed, judged},
    weighing::Weighing,
};

pub const FELT_UNDER: u32 = 1;

const SIXTEEN_BIT_CEILING: u8 = 16;

const TWENTY_FOUR_BIT_CEILING: u8 = 24;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Examined {
    pub codec: Codec,
    pub rate: SampleRate,
    pub channels: u8,
    pub format: SampleFormat,
    pub declared_bits: Option<u8>,
    pub length: Duration,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Study {
    pub examined: Examined,
    pub levels: Levels,
    pub loudness: Loudness,
    pub spectrum: Spectrum,
    pub steps: Vec<Steps>,
    pub judgement: Judgement,
    pub print: Option<Chromaprint>,
    pub band_peaks: BandPeaks,
    pub feel: Feel,
}

impl Study {
    pub fn band_figures(&self) -> BandFigures {
        BandFigures {
            levels: BandLevels::of(&self.spectrum),
            peaks: self.band_peaks,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Analysis {
    pub study: Study,
    pub envelope: Envelope,
    pub spectrogram: Spectrogram,
}

pub fn study(
    sources: &Sources,
    location: &MediaLocation,
    span: Option<FrameSpan>,
    watch: &dyn Watching,
) -> Result<Study> {
    walked(
        Crew::for_watch(watch),
        Weighs::TheLosslessClaim,
        sources,
        location,
        span,
        watch,
        |_, _| Unseen,
    )
    .map(|(study, Unseen)| study)
}

pub fn loudness(
    sources: &Sources,
    location: &MediaLocation,
    span: Option<FrameSpan>,
    watch: &dyn Watching,
) -> Result<Loudness> {
    walked(
        Crew::for_watch(watch),
        Weighs::Nothing,
        sources,
        location,
        span,
        watch,
        |_, _| Unseen,
    )
    .map(|(study, Unseen)| study.loudness)
}

pub fn feel(
    sources: &Sources,
    location: &MediaLocation,
    span: Option<FrameSpan>,
    watch: &dyn Watching,
) -> Result<Feel> {
    let (mut decoder, info) = opened(sources, location, span)?;
    let codec = Codec::from_id(info.codec);

    let format = native_format(&info, codec);

    decoder.set_output_format(format);
    decoder.follow_format_changes();

    let rate = info.spec.rate;
    let channels = usize::from(info.spec.channels.count().get());
    let placements = info.speakers.placements(info.spec.channels.count().get());

    let mut transforming = Transforming::new(rate.hz(), &placements);
    let mut pulsing = Pulsing::new(rate.hz(), &placements);
    let mut walking = Walking::new(StreamSpec::new(rate, info.spec.channels, format));
    let mut transformed = Transformed(&mut transforming);

    let stages: Vec<&mut dyn Noting> = vec![&mut transformed, &mut pulsing];

    Crew::for_watch(watch).fanned(
        rate.hz() as usize * channels,
        stages,
        &|| watch.stopped(),
        |feed| -> Result<()> {
            loop {
                if watch.stopped() {
                    return Err(Error::Stopped);
                }

                let Some(heard) = walking.step(&mut decoder)? else {
                    return Ok(());
                };

                if feed(heard.samples).is_break() {
                    return Ok(());
                }
            }
        },
    )??;

    Ok(felt(Some(pulsing.finished()), &transforming.finished()))
}

pub fn analyse(
    sources: &Sources,
    location: &MediaLocation,
    span: Option<FrameSpan>,
    watch: &dyn Watching,
) -> Result<Analysis> {
    let (study, drawn) = walked(
        Crew::AsTheMachineAllows,
        Weighs::TheLosslessClaim,
        sources,
        location,
        span,
        watch,
        |examined, points| Drawn {
            envelope: Enveloping::new(usize::from(examined.channels)),
            spectrogram: Spectrographing::new(points, examined.rate.hz()),
        },
    )?;

    Ok(Analysis {
        study,
        envelope: drawn.envelope.finished(),
        spectrogram: drawn.spectrogram.finished(),
    })
}

pub fn print(
    sources: &Sources,
    location: &MediaLocation,
    span: Option<FrameSpan>,
    watch: &dyn Watching,
) -> Result<Option<Chromaprint>> {
    let (mut decoder, info) = opened(sources, location, span)?;
    let codec = Codec::from_id(info.codec);

    let format = native_format(&info, codec);

    decoder.set_output_format(format);
    decoder.follow_format_changes();

    let rate = info.spec.rate;
    let channels = usize::from(info.spec.channels.count().get());
    let mut walking = Walking::new(StreamSpec::new(rate, info.spec.channels, format));
    let declared = info.duration;
    let frames_walked = AtomicU64::new(0);
    let walked_frames = &frames_walked;

    thread::scope(|scope| {
        let (mut to_printing, from_decode) = relay();
        let (wanting, wanted) = mpsc::channel();

        let printed = scope.spawn(move || {
            let mut printing = Printing::new(rate.hz(), channels);

            let _ = wanting.send(printing.frames_wanted());

            from_decode.each(|piece| printing.note(piece));

            let frames = Frames(walked_frames.load(Ordering::Acquire));
            printing.finished(declared.unwrap_or(frames).to_duration(rate))
        });
        let frames_wanted = wanted.recv().unwrap_or(0);

        let mut frames = 0_u64;

        let walked = loop {
            if frames >= frames_wanted && declared.is_some() {
                break Ok(());
            }

            if watch.stopped() {
                break Err(Error::Stopped);
            }
            match walking.step(&mut decoder) {
                Ok(Some(heard)) => {
                    if frames < frames_wanted {
                        to_printing.feed(heard.samples);
                    }

                    frames += (heard.samples.len() / channels) as u64;
                }

                Ok(None) => break Ok(()),
                Err(error) => break Err(error),
            }
        };

        walked_frames.store(frames, Ordering::Release);
        drop(to_printing);

        let printed = joined(printed);
        walked.map(|()| printed)
    })
}

#[derive(Clone, Debug, PartialEq)]
pub struct Excerpt {
    pub rate: SampleRate,
    pub mono: Vec<f32>,
}

pub fn excerpt(
    sources: &Sources,
    location: &MediaLocation,
    span: Option<FrameSpan>,
    from: Duration,
    lasting: Duration,
    watch: &dyn Watching,
) -> Result<Option<Excerpt>> {
    let (mut decoder, info) = opened(sources, location, span)?;
    let codec = Codec::from_id(info.codec);

    let format = native_format(&info, codec);

    decoder.set_output_format(format);
    decoder.follow_format_changes();

    let rate = info.spec.rate;
    let channels = usize::from(info.spec.channels.count().get());
    let placed = heard_channels(&info.speakers.placements(info.spec.channels.count().get()));
    let start = Frames::from_duration(from, rate);

    if info.is_seekable
        && start != Frames::ZERO
        && info.duration.is_none_or(|duration| start < duration)
        && let Err(error) = decoder.seek(start)
    {
        tracing::debug!(%error, %location, "an excerpt is taken from the start instead");
    }

    let wanted = usize::try_from(Frames::from_duration(lasting, rate).get()).unwrap_or(usize::MAX);
    let mut walking = Walking::new(StreamSpec::new(rate, info.spec.channels, format));
    let mut mixed = Vec::new();
    let mut mono = Vec::with_capacity(wanted.min(1 << 22));

    while mono.len() < wanted {
        if watch.stopped() {
            return Err(Error::Stopped);
        }

        let Some(heard) = walking.step(&mut decoder)? else {
            break;
        };

        mix_down(heard.samples, channels, &placed, &mut mixed);

        let room = wanted - mono.len();

        mono.extend_from_slice(&mixed[..mixed.len().min(room)]);
    }

    Ok((!mono.is_empty()).then_some(Excerpt { rate, mono }))
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Weighs {
    TheLosslessClaim,
    Nothing,
}

trait Drawing: Send {
    fn note_block(&mut self, interleaved: &[f32]);

    fn note_transform(&mut self, powers: &[f32]);
}

struct Unseen;

impl Drawing for Unseen {
    fn note_block(&mut self, _interleaved: &[f32]) {}

    fn note_transform(&mut self, _powers: &[f32]) {}
}

struct Drawn {
    envelope: Enveloping,
    spectrogram: Spectrographing,
}

impl Drawing for Drawn {
    fn note_block(&mut self, interleaved: &[f32]) {
        self.envelope.note(interleaved);
    }

    fn note_transform(&mut self, powers: &[f32]) {
        self.spectrogram.note(powers);
    }
}

struct Seeing<'a, D> {
    transforming: &'a mut Transforming,
    drawn: &'a mut D,
}

impl<D: Drawing> Noting for Seeing<'_, D> {
    fn note(&mut self, interleaved: &[f32]) {
        self.drawn.note_block(interleaved);
        self.transforming
            .note(interleaved, |powers| self.drawn.note_transform(powers));
    }
}

pub(crate) fn opened(
    sources: &Sources,
    location: &MediaLocation,
    span: Option<FrameSpan>,
) -> Result<(Decoder, MediaInfo)> {
    match span {
        Some(span) => Decoder::open_span(sources, location, span),
        None => Decoder::open(sources, location),
    }
    .map_err(|source| Error::codec(AnalysisOp::Open, source))
}

pub(crate) fn native_format(info: &MediaInfo, codec: Codec) -> SampleFormat {
    if codec == Codec::Dsd || info.spec.format.is_float() {
        return SampleFormat::F32;
    }

    let bits = info
        .bits_per_coded_sample
        .unwrap_or_else(|| info.spec.format.valid_bits());
    if bits <= SIXTEEN_BIT_CEILING {
        SampleFormat::S16
    } else if bits <= TWENTY_FOUR_BIT_CEILING {
        SampleFormat::S24
    } else {
        SampleFormat::S32
    }
}

fn walked<D: Drawing>(
    crew: Crew,
    weighs: Weighs,
    sources: &Sources,
    location: &MediaLocation,
    span: Option<FrameSpan>,
    watch: &dyn Watching,
    drawing: impl FnOnce(&Examined, usize) -> D,
) -> Result<(Study, D)> {
    let (mut decoder, info) = opened(sources, location, span)?;
    let codec = Codec::from_id(info.codec);

    let format = native_format(&info, codec);

    decoder.set_output_format(format);
    decoder.follow_format_changes();

    let rate = info.spec.rate;
    let channels = usize::from(info.spec.channels.count().get());
    let mut examined = Examined {
        codec,
        rate,
        channels: info.spec.channels.count().get(),
        format,
        declared_bits: info.bits_per_coded_sample,
        length: Duration::ZERO,
    };

    let placements = info.speakers.placements(info.spec.channels.count().get());
    let mut transforming = Transforming::new(rate.hz(), &placements);
    let mut splitting = Splitting::new(rate, channels);
    let mut drawn = drawing(&examined, transforming.points());
    let mut leveling = Leveling::new(channels, format);
    let mut metering = Metering::new(&placements, rate);
    let mut printing = Printing::new(rate.hz(), channels);
    let mut pulsing =
        (weighs == Weighs::TheLosslessClaim).then(|| Pulsing::new(rate.hz(), &placements));
    let mut weighing =
        if weighs == Weighs::TheLosslessClaim && codec.is_lossless() && codec != Codec::Dsd {
            Weighing::new(rate.hz(), channels)
        } else {
            Weighing::unweighed()
        };

    let mut walking = Walking::new(StreamSpec::new(rate, info.spec.channels, format));
    let mut frames = 0_u64;
    let mut seeing = Seeing {
        transforming: &mut transforming,
        drawn: &mut drawn,
    };

    let stages: Vec<&mut dyn Noting> = [&mut metering as &mut dyn Noting, &mut seeing]
        .into_iter()
        .chain(weighing.stages())
        .chain(splitting.stages())
        .chain(pulsing.iter_mut().map(|pulsing| pulsing as &mut dyn Noting))
        .collect();

    crew.fanned(
        rate.hz() as usize * channels,
        stages,
        &|| watch.stopped(),
        |feed| -> Result<()> {
            loop {
                if watch.stopped() {
                    return Err(Error::Stopped);
                }

                let Some(heard) = walking.step(&mut decoder)? else {
                    return Ok(());
                };

                leveling.note(heard.native, heard.samples);
                printing.note(heard.samples);

                if feed(heard.samples).is_break() {
                    return Ok(());
                }

                frames += (heard.samples.len() / channels) as u64;
                watch.reached(Frames(frames), info.duration);
            }
        },
    )??;

    examined.length = Frames(frames).to_duration(rate);

    let spectrum = transforming.finished();
    let levels = leveling.finished();
    let steps = weighing.finished();
    let split = splitting.finished();
    let feel = felt(pulsing.map(Pulsing::finished), &spectrum);

    let judgement = judged(Weighed {
        codec,
        rate: rate.hz(),
        declared_bits: info.bits_per_coded_sample,
        float: format.is_float(),
        spectrum: &spectrum,
        levels: &levels,
        steps: &steps,
    });

    Ok((
        Study {
            examined,
            levels,
            loudness: metering.finished(split.true_peak),
            spectrum,
            steps,
            judgement,
            print: printing.finished(examined.length),
            band_peaks: split.peaks,
            feel,
        },
        drawn,
    ))
}

fn felt(pulse: Option<Pulse>, spectrum: &Spectrum) -> Feel {
    let Some(pulse) = pulse else {
        return Feel::default();
    };

    Feel {
        tempo: pulse.tempo(),
        key: key_of(spectrum),
        energy: pulse.energy(),
    }
}

pub(crate) fn normalise(native: &SampleData, into: &mut Vec<f32>) {
    into.clear();

    let scale = native.format().full_scale();
    match native {
        SampleData::S16(samples) => {
            into.extend(samples.iter().map(|sample| f32::from(*sample) / scale));
        }

        SampleData::S24(samples) | SampleData::S32(samples) => {
            into.extend(samples.iter().map(|sample| *sample as f32 / scale));
        }

        SampleData::F32(samples) => {
            into.extend(samples.iter().map(|sample| finite_or_silent(*sample)))
        }
    }
}

const fn finite_or_silent(sample: f32) -> f32 {
    if sample.is_finite() { sample } else { 0.0 }
}

fn mix_down(interleaved: &[f32], channels: usize, heard: &[usize], into: &mut Vec<f32>) {
    into.clear();

    let share = 1.0 / heard.len().max(1) as f32;

    into.extend(
        interleaved
            .chunks_exact(channels.max(1))
            .map(|frame| heard.iter().map(|channel| frame[*channel]).sum::<f32>() * share),
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_sample_that_is_not_a_number_is_weighed_as_silence() {
        let mut into = Vec::new();

        normalise(
            &SampleData::F32(vec![0.5, f32::NAN, f32::INFINITY, f32::NEG_INFINITY, -0.25]),
            &mut into,
        );

        assert_eq!(into, vec![0.5, 0.0, 0.0, 0.0, -0.25]);
    }
}
