use std::{
    num::NonZeroUsize,
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicUsize, Ordering},
    },
    thread,
};

use resonate_codec::{Codec, Sources};
use resonate_core::{
    FrameSpan, Frames, MediaLocation, SampleFormat, SampleRate, StreamSpec,
    eq::{Preamp, Profile},
};
use resonate_dsp::{Convolver, Equaliser, Processor, TruePeakMeter};

use crate::{
    Applied, BandGains, BandPeaks, Error, Result, Watching,
    analysis::{native_format, opened},
    conform::Walking,
    relay::{joined, relay},
};

pub const CUTS_AT_MOST: usize = 32;

const FRAMES_AT_A_TIME: usize = 4_096;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Cut {
    pub location: MediaLocation,
    pub span: Option<FrameSpan>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Loudest {
    pub peak: f64,
    pub measured: usize,
    pub passed_over: usize,
}

impl Loudest {
    pub fn peak_db(self) -> Option<f64> {
        (self.measured > 0 && self.peak > 0.0).then(|| 20.0 * self.peak.log10())
    }

    pub fn fitted_preamp(self) -> Option<Preamp> {
        self.peak_db().map(Preamp::holding_under_full_scale)
    }

    pub fn weigh(&mut self, gains: &BandGains, peaks: &BandPeaks) {
        self.peak = self.peak.max(gains.bound_beside(peaks, self.peak));
        self.measured += 1;
    }

    pub fn joined(self, other: Self) -> Self {
        Self {
            peak: self.peak.max(other.peak),
            measured: self.measured + other.measured,
            passed_over: self.passed_over + other.passed_over,
        }
    }
}

struct Shaping {
    convolver: Option<Convolver>,
    stage: Equaliser,
    widened: Vec<f64>,
    corrected: Vec<f64>,
    shaped: Vec<f64>,
    narrowed: Vec<f32>,
}

impl Shaping {
    fn prepared(applied: &Applied, spec: StreamSpec) -> Result<Self> {
        let rate = spec.rate;
        let mut stage = Equaliser::new(without_the_preamp(applied.profile(), rate), rate);

        stage
            .prepare(spec, FRAMES_AT_A_TIME)
            .map_err(|source| Error::Equalising {
                source: Box::new(source),
            })?;

        let convolver = applied
            .correction()
            .map(|impulse| {
                let mut convolver = Convolver::new(Arc::clone(impulse));
                convolver
                    .prepare(spec, FRAMES_AT_A_TIME)
                    .map(|_| convolver)
                    .map_err(|source| Error::Correcting {
                        source: Box::new(source),
                    })
            })
            .transpose()?;
        Ok(Self {
            convolver,
            stage,
            widened: Vec::new(),
            corrected: Vec::new(),
            shaped: Vec::new(),
            narrowed: Vec::new(),
        })
    }

    fn shape(&mut self, heard: &[f32], onward: &mut impl FnMut(&[f32])) {
        self.widened.clear();
        self.widened
            .extend(heard.iter().map(|sample| f64::from(*sample)));

        let Some(convolver) = self.convolver.as_mut() else {
            let widened = std::mem::take(&mut self.widened);

            self.equalise(&widened, onward);
            self.widened = widened;
            return;
        };

        self.corrected.clear();
        self.corrected.resize(self.widened.len(), 0.0);
        convolver.process(&self.widened, &mut self.corrected);

        let corrected = std::mem::take(&mut self.corrected);

        self.equalise(&corrected, onward);
        self.corrected = corrected;
    }

    fn drain(&mut self, channels: usize, onward: &mut impl FnMut(&[f32])) {
        loop {
            let Some(convolver) = self.convolver.as_mut() else {
                return;
            };

            self.corrected.clear();
            self.corrected.resize(FRAMES_AT_A_TIME * channels, 0.0);

            let flushed = convolver.flush(&mut self.corrected);

            if flushed == 0 {
                return;
            }

            self.corrected.truncate(flushed * channels);

            let corrected = std::mem::take(&mut self.corrected);

            self.equalise(&corrected, onward);
            self.corrected = corrected;
        }
    }

    fn equalise(&mut self, input: &[f64], onward: &mut impl FnMut(&[f32])) {
        self.shaped.clear();
        self.shaped.resize(input.len(), 0.0);
        self.stage.process(input, &mut self.shaped);

        self.narrowed.clear();
        self.narrowed
            .extend(self.shaped.iter().map(|sample| *sample as f32));
        onward(&self.narrowed);
    }
}

pub fn peak_through(
    sources: &Sources,
    location: &MediaLocation,
    span: Option<FrameSpan>,
    applied: &Applied,
    watch: &dyn Watching,
) -> Result<f64> {
    let (mut decoder, info) = opened(sources, location, span)?;
    let codec = Codec::from_id(info.codec);

    let format = native_format(&info, codec);

    decoder.set_output_format(format);
    decoder.follow_format_changes();

    let rate = info.spec.rate;
    let layout = info.spec.channels;
    let channels = usize::from(layout.count().get());

    let shaping = Shaping::prepared(applied, StreamSpec::new(rate, layout, SampleFormat::F32))?;
    let meter = TruePeakMeter::at(
        rate,
        NonZeroUsize::new(channels).unwrap_or(NonZeroUsize::MIN),
    );
    let mut walking = Walking::new(StreamSpec::new(rate, layout, format));

    let walked_to_the_end = AtomicBool::new(false);
    thread::scope(|scope| {
        let (mut to_chain, from_decode) = relay();
        let (mut to_meter, from_chain) = relay();
        let mut shaping = shaping;
        let mut meter = meter;
        let at_the_end = &walked_to_the_end;

        let chain = scope.spawn(move || {
            from_decode.each(|piece| shaping.shape(piece, &mut |shaped| to_meter.feed(shaped)));

            if at_the_end.load(Ordering::Acquire) {
                shaping.drain(channels, &mut |shaped| to_meter.feed(shaped));
            }
        });
        let metering = scope.spawn(move || {
            from_chain.each(|piece| meter.note(piece));
            meter.finish()
        });

        let walked = loop {
            if watch.stopped() {
                break Err(Error::Stopped);
            }
            match walking.step(&mut decoder) {
                Ok(Some(heard)) => to_chain.feed(heard.samples),
                Ok(None) => break Ok(()),
                Err(error) => break Err(error),
            }
        };

        walked_to_the_end.store(walked.is_ok(), Ordering::Release);
        drop(to_chain);

        joined(chain);

        let peak = joined(metering);
        walked.map(|()| peak)
    })
}

pub fn loudest_through(
    sources: &Sources,
    cuts: &[Cut],
    applied: &Applied,
    watch: &dyn Watching,
) -> Result<Loudest> {
    let next = AtomicUsize::new(0);
    let workers = thread::available_parallelism()
        .map_or(1, |available| (available.get() / 2).max(1))
        .min(cuts.len().max(1));

    gathered(workers, watch, |watch| {
        measure_the_cuts(sources, cuts, applied, watch, &next)
    })
}

struct Abandoning<'watch> {
    watch: &'watch dyn Watching,
    abandoned: AtomicBool,
}

impl Watching for Abandoning<'_> {
    fn stopped(&self) -> bool {
        self.abandoned.load(Ordering::Relaxed) || self.watch.stopped()
    }

    fn is_background(&self) -> bool {
        self.watch.is_background()
    }

    fn reached(&self, done: Frames, of: Option<Frames>) {
        self.watch.reached(done, of);
    }
}

struct Abandons<'watch, 'run>(&'run Abandoning<'watch>);

impl Drop for Abandons<'_, '_> {
    fn drop(&mut self) {
        if thread::panicking() {
            self.0.abandoned.store(true, Ordering::Relaxed);
        }
    }
}

fn gathered(
    workers: usize,
    watch: &dyn Watching,
    work: impl Fn(&dyn Watching) -> Result<Loudest> + Sync,
) -> Result<Loudest> {
    let abandoning = Abandoning {
        watch,
        abandoned: AtomicBool::new(false),
    };

    let measured: Vec<Result<Loudest>> = thread::scope(|scope| {
        let handles: Vec<_> = (0..workers)
            .map(|_| {
                scope.spawn(|| {
                    let _abandons = Abandons(&abandoning);

                    work(&abandoning)
                })
            })
            .collect();
        handles
            .into_iter()
            .map(|handle| handle.join().unwrap_or(Err(Error::WorkerPanicked)))
            .collect()
    });

    if measured
        .iter()
        .any(|each| matches!(each, Err(Error::WorkerPanicked)))
    {
        return Err(Error::WorkerPanicked);
    }
    measured
        .into_iter()
        .try_fold(Loudest::default(), |all, each| Ok(all.joined(each?)))
}

fn measure_the_cuts(
    sources: &Sources,
    cuts: &[Cut],
    applied: &Applied,
    watch: &dyn Watching,
    next: &AtomicUsize,
) -> Result<Loudest> {
    let mut loudest = Loudest::default();

    while let Some(cut) = cuts.get(next.fetch_add(1, Ordering::Relaxed)) {
        match peak_through(sources, &cut.location, cut.span, applied, watch) {
            Ok(peak) => {
                loudest.peak = loudest.peak.max(peak);
                loudest.measured += 1;
            }

            Err(Error::Stopped) => return Err(Error::Stopped),

            Err(error) => {
                tracing::debug!(%error, location = %cut.location, "a cut is left out of the preamp's fit");
                loudest.passed_over += 1;
            }
        }
    }
    Ok(loudest)
}

fn without_the_preamp(profile: &Arc<Profile>, rate: SampleRate) -> Arc<Profile> {
    let mut bare = Arc::unwrap_or_clone(profile.at_rate(rate));

    bare.set_preamp(Preamp::NONE);
    Arc::new(bare)
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use super::*;

    struct Never;

    impl Watching for Never {
        fn stopped(&self) -> bool {
            false
        }
    }

    #[test]
    fn a_worker_that_panics_ends_the_pass_with_an_error_and_stops_the_others() {
        let arrived = AtomicUsize::new(0);
        let waited_for = Duration::from_secs(30);

        let began = Instant::now();
        let measured = gathered(3, &Never, |watch| {
            if arrived.fetch_add(1, Ordering::Relaxed) == 0 {
                panic!("a worker fell over");
            }

            while !watch.stopped() && began.elapsed() < waited_for {
                thread::yield_now();
            }
            Err(Error::Stopped)
        });

        assert!(matches!(measured, Err(Error::WorkerPanicked)));
        assert!(began.elapsed() < waited_for);
    }
}
