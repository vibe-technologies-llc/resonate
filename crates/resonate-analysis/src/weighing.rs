use resonate_core::{ChannelLayout, SampleRate};
use resonate_dsp::{FilterPhase, Processor, Quality, Resampler, ResamplerConfig};

use crate::{
    celt::{Coupling, Opus},
    crew::Noting,
    granules::Mp3,
    steps::{Aac, Halved, Stepping, Steps, Vorbis},
    subbands::Mp2,
};

const BROUGHT_BACK_TO: [(u32, &[SampleRate]); 10] = [
    (16_000, &[SampleRate::HZ_44100, SampleRate::HZ_48000]),
    (22_050, &[SampleRate::HZ_44100, SampleRate::HZ_48000]),
    (24_000, &[SampleRate::HZ_48000, SampleRate::HZ_44100]),
    (32_000, &[SampleRate::HZ_44100, SampleRate::HZ_48000]),
    (44_100, &[SampleRate::HZ_48000]),
    (48_000, &[SampleRate::HZ_44100]),
    (88_200, &[SampleRate::HZ_44100, SampleRate::HZ_48000]),
    (96_000, &[SampleRate::HZ_48000, SampleRate::HZ_44100]),
    (176_400, &[SampleRate::HZ_44100, SampleRate::HZ_48000]),
    (192_000, &[SampleRate::HZ_48000, SampleRate::HZ_44100]),
];
const FRAMES_AT_A_TIME: usize = 4_096;
const LANES_WEIGHED_AT_MOST: usize = 2;
const SEARCHES_RESAMPLED: usize = 2;
const SEARCHES_HALF_RATE: usize = 2;

struct Coded {
    aac: Stepping<Aac>,
    half_aac: Halved,
    mp3: Stepping<Mp3>,
    mp2: Stepping<Mp2>,
    vorbis: Stepping<Vorbis>,
    opus: Stepping<Opus>,
    coupling: Stepping<Coupling>,
}

impl Coded {
    fn new(rate: u32, channels: usize) -> Self {
        Self {
            aac: Stepping::new(rate, channels),
            half_aac: Halved::searching(rate, channels, SEARCHES_HALF_RATE),
            mp3: Stepping::new(rate, channels),
            mp2: Stepping::new(rate, channels),
            vorbis: Stepping::new(rate, channels),
            opus: Stepping::new(rate, channels),
            coupling: Stepping::new(rate, channels),
        }
    }

    fn unweighed() -> Self {
        Self {
            aac: Stepping::unweighed(),
            half_aac: Halved::unweighed(),
            mp3: Stepping::unweighed(),
            mp2: Stepping::unweighed(),
            vorbis: Stepping::unweighed(),
            opus: Stepping::unweighed(),
            coupling: Stepping::unweighed(),
        }
    }

    fn is_done(&self) -> bool {
        self.aac.is_done()
            && self.half_aac.is_done()
            && self.mp3.is_done()
            && self.mp2.is_done()
            && self.vorbis.is_done()
            && self.opus.is_done()
            && self.coupling.is_done()
    }

    fn note(&mut self, interleaved: &[f32]) {
        self.aac.note(interleaved);
        self.half_aac.note(interleaved);
        self.mp3.note(interleaved);
        self.mp2.note(interleaved);
        self.vorbis.note(interleaved);
        self.opus.note(interleaved);
        self.coupling.note(interleaved);
    }

    fn stages(&mut self) -> [&mut dyn Noting; 7] {
        [
            &mut self.aac,
            &mut self.half_aac,
            &mut self.mp3,
            &mut self.mp2,
            &mut self.vorbis,
            &mut self.opus,
            &mut self.coupling,
        ]
    }

    fn finished(self, into: &mut Vec<Steps>) {
        into.extend(self.aac.finished());
        into.extend(self.half_aac.finished());
        into.extend(self.mp3.finished());
        into.extend(self.mp2.finished());
        into.extend(self.vorbis.finished());
        into.extend(self.opus.finished());
        into.extend(self.coupling.finished());
    }
}

struct Resampled {
    resampler: Resampler,
    channels: usize,
    lanes: usize,
    widened: Vec<f64>,
    out: Vec<f64>,
    narrowed: Vec<f32>,
    coded: Coded,
}

impl Resampled {
    fn new(rate: u32, channels: usize, to: SampleRate) -> Option<Self> {
        let lanes = channels.min(LANES_WEIGHED_AT_MOST);
        let layout = if lanes == 1 {
            ChannelLayout::Mono
        } else {
            ChannelLayout::Stereo
        };
        let resampler = Resampler::new(ResamplerConfig {
            input_rate: SampleRate::new(rate).ok()?,
            output_rate: to,
            channels: layout,
            quality: Quality::LowLatency,
            phase: FilterPhase::Linear,
            max_frames_in: FRAMES_AT_A_TIME,
        })
        .ok()?;
        Some(Self {
            resampler,
            channels,
            lanes,
            widened: Vec::new(),
            out: Vec::new(),
            narrowed: Vec::new(),
            coded: Coded {
                aac: Stepping::searching(to.hz(), lanes, SEARCHES_RESAMPLED),
                half_aac: Halved::unweighed(),
                mp3: Stepping::searching(to.hz(), lanes, SEARCHES_RESAMPLED),
                mp2: Stepping::searching(to.hz(), lanes, SEARCHES_RESAMPLED),
                vorbis: Stepping::unweighed(),
                opus: Stepping::searching(to.hz(), lanes, SEARCHES_RESAMPLED),
                coupling: Stepping::searching(to.hz(), lanes, SEARCHES_RESAMPLED),
            },
        })
    }

    fn note(&mut self, interleaved: &[f32]) {
        if self.coded.is_done() {
            return;
        }

        for chunk in interleaved.chunks(FRAMES_AT_A_TIME * self.channels) {
            self.widened.clear();
            self.widened.extend(
                chunk
                    .chunks_exact(self.channels)
                    .flat_map(|frame| &frame[..self.lanes])
                    .map(|sample| f64::from(*sample)),
            );

            let room = self.resampler.max_output_frames(FRAMES_AT_A_TIME);

            self.out.clear();
            self.out.resize(room * self.lanes, 0.0);

            let made = self
                .resampler
                .process(&self.widened, &mut self.out)
                .frames_out;

            self.narrowed.clear();
            self.narrowed.extend(
                self.out[..made * self.lanes]
                    .iter()
                    .map(|sample| *sample as f32),
            );
            self.coded.note(&self.narrowed);
        }
    }
}

impl Noting for Resampled {
    fn note(&mut self, interleaved: &[f32]) {
        Self::note(self, interleaved);
    }
}

pub(crate) struct Weighing {
    native: Coded,
    resampled: Vec<Resampled>,
}

fn brought_back(rate: u32, channels: usize) -> Vec<Resampled> {
    BROUGHT_BACK_TO
        .into_iter()
        .filter(|(from, _)| *from == rate)
        .flat_map(|(_, targets)| targets.iter().copied())
        .filter_map(|to| Resampled::new(rate, channels, to))
        .collect()
}

impl Weighing {
    pub(crate) fn new(rate: u32, channels: usize) -> Self {
        Self {
            native: Coded::new(rate, channels),
            resampled: brought_back(rate, channels),
        }
    }

    pub(crate) fn unweighed() -> Self {
        Self {
            native: Coded::unweighed(),
            resampled: Vec::new(),
        }
    }

    pub(crate) fn stages(&mut self) -> impl Iterator<Item = &mut dyn Noting> {
        self.native.stages().into_iter().chain(
            self.resampled
                .iter_mut()
                .map(|resampled| resampled as &mut dyn Noting),
        )
    }

    pub(crate) fn finished(self) -> Vec<Steps> {
        let mut steps = Vec::new();

        self.native.finished(&mut steps);

        for resampled in self.resampled {
            resampled.coded.finished(&mut steps);
        }
        steps
    }
}
