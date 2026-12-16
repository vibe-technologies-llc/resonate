use std::{
    num::NonZeroU32,
    sync::Arc,
    thread,
    time::{Duration, Instant},
};

use parking_lot::Mutex;
use resonate_apple::{
    Component, Device, Direction, Format, Hog, PhysicalFormat, Shape, Stream, Unit, Word,
};
use resonate_audio::{
    AudioSource, Error, LatencyRequest, NodeName, Opener, Operation, SinkId, SinkResult,
    SinkStream, StreamRequest,
};
use resonate_core::{SampleFormat, StreamSpec};

use crate::{
    clock::Latencies,
    device::{backend_error, device_of_uid, enumerate, output_stream_of, physical_of},
    fill::Rendering,
    formats::{ClientWord, physical_for},
    remembered::Remembered,
    restoring::{Prior, Restorable, Unrestored},
    serving::{Hardware, Looks, Standing, launch},
    ways::{Way, device_of},
};

const OPEN_WITHIN: Duration = Duration::from_secs(5);
const A_DEVICE_SETTLES_WITHIN: Duration = Duration::from_millis(1_500);
const A_DEVICE_IS_ASKED_AGAIN_AFTER: Duration = Duration::from_millis(10);
const RATES_AGREE_WITHIN_HZ: f64 = 0.5;
const DONE: i32 = 0;

pub(crate) type Known = Arc<Mutex<Vec<(SinkId, NodeName)>>>;

pub(crate) struct Opens {
    pub(crate) known: Known,
    pub(crate) remembered: Arc<Mutex<Remembered>>,
}

enum Target {
    Default,
    Node(NodeName),
}

impl Opens {
    fn target_of(&self, chosen: Option<SinkId>) -> SinkResult<Target> {
        let Some(id) = chosen else {
            return Ok(Target::Default);
        };
        let named = |known: &Known| {
            known
                .lock()
                .iter()
                .find(|(held, _)| *held == id)
                .map(|(_, node)| node.clone())
        };

        if let Some(node) = named(&self.known) {
            return Ok(Target::Node(node));
        }

        let sinks = enumerate(&self.remembered)?;

        *self.known.lock() = sinks
            .iter()
            .map(|sink| (sink.id, sink.name.clone()))
            .collect();
        named(&self.known)
            .map(Target::Node)
            .ok_or(Error::SinkGone { node: id })
    }
}

impl Opener for Opens {
    fn open(
        &self,
        request: &StreamRequest,
        source: Box<dyn AudioSource>,
    ) -> SinkResult<SinkStream> {
        let target = self.target_of(request.target)?;
        let spec = request.spec;
        let latency = request.latency;
        launch(
            request,
            source,
            OPEN_WITHIN,
            Looks::DEVICES,
            move |rendering| Playing::on(&target, spec, latency, rendering),
        )
    }
}

fn unopened(error: resonate_apple::Error) -> Error {
    backend_error(Operation::Open, error)
}

fn unformatted(error: resonate_apple::Error) -> Error {
    backend_error(Operation::Format, error)
}

fn settled(mut is_there: impl FnMut() -> bool) -> bool {
    let asked = Instant::now();
    loop {
        if is_there() {
            return true;
        }

        if asked.elapsed() >= A_DEVICE_SETTLES_WITHIN {
            return false;
        }

        thread::sleep(A_DEVICE_IS_ASKED_AGAIN_AFTER);
    }
}

fn runs_at(device: Device, hz: f64) -> bool {
    device
        .nominal_rate()
        .is_ok_and(|rate| (rate - hz).abs() < RATES_AGREE_WITHIN_HZ)
}

#[derive(Clone, Copy)]
struct Output {
    device: Device,
    stream: Stream,
}

impl Restorable for Output {
    type Format = PhysicalFormat;
    type Error = resonate_apple::Error;

    fn set_mixing(&self, mixes: bool) -> Result<(), Self::Error> {
        self.device.set_mixing(mixes)
    }

    fn set_physical_format(&self, format: &PhysicalFormat) -> Result<(), Self::Error> {
        self.stream.set_physical_format(format)
    }

    fn runs_at(&self, hz: f64) -> bool {
        runs_at(self.device, hz)
    }

    fn set_nominal_rate(&self, hz: f64) -> Result<(), Self::Error> {
        self.device.set_nominal_rate(hz)
    }
}

struct Restoring(Prior<Output>);

impl Drop for Restoring {
    fn drop(&mut self) {
        for Unrestored { setting, error } in self.0.put_back() {
            tracing::warn!(?setting, %error, "the device was not put back as it was");
        }
    }
}

struct Hogged {
    _restoring: Restoring,
    _hog: Hog,
}

impl Hogged {
    fn taken(device: Device, spec: StreamSpec) -> SinkResult<Self> {
        let hog = Hog::taken(device).map_err(unopened)?;
        let stream = output_stream_of(device).ok_or(Error::FormatRefused)?;
        let mut restoring = Restoring(Prior {
            output: Output { device, stream },
            rate: device.nominal_rate().ok(),
            format: stream.physical_format().ok(),
            mixed: None,
        });
        let offered = stream.physical_formats().map_err(unformatted)?;
        let carried: Vec<_> = offered
            .iter()
            .filter_map(|offered| Some((physical_of(offered)?, offered.format)))
            .collect();
        let physicals: Vec<_> = carried.iter().map(|(physical, _)| *physical).collect();
        let chosen = physical_for(spec, &physicals).ok_or(Error::FormatRefused)?;

        let (_, format) = carried
            .iter()
            .find(|(physical, _)| *physical == chosen)
            .ok_or(Error::FormatRefused)?;
        let hz = f64::from(spec.rate.hz());

        let format = format.at(hz);

        match device.mixes() {
            Some(true) => match device.set_mixing(false) {
                Ok(()) => restoring.0.mixed = Some(true),

                Err(error) if needs_the_mixer_off(spec.format) => {
                    return Err(unformatted(error));
                }

                Err(error) => {
                    tracing::debug!(%error, "the device keeps mixing, so its words pass through float");
                }
            },
            Some(false) => {}
            None if needs_the_mixer_off(spec.format) => return Err(Error::FormatRefused),
            None => {}
        }

        if !runs_at(device, hz) {
            device.set_nominal_rate(hz).map_err(unformatted)?;
        }

        if !settled(|| runs_at(device, hz)) {
            return Err(Error::FormatRefused);
        }

        stream.set_physical_format(&format).map_err(unformatted)?;

        let took = settled(|| {
            stream.physical_format().is_ok_and(|now| {
                now.depth() == format.depth() && (now.rate() - hz).abs() < RATES_AGREE_WITHIN_HZ
            })
        });

        if !took {
            return Err(Error::FormatRefused);
        }
        Ok(Self {
            _restoring: restoring,
            _hog: hog,
        })
    }
}

const fn needs_the_mixer_off(format: SampleFormat) -> bool {
    matches!(format, SampleFormat::S32)
}

fn frames_of(latency: LatencyRequest, hz: f64) -> Option<u32> {
    let LatencyRequest::Duration(wanted) = latency else {
        return None;
    };
    let frames = (wanted.as_secs_f64() * hz).round();
    (frames.is_finite() && frames >= 1.0).then(|| frames.min(f64::from(u32::MAX)) as u32)
}

fn ask_for_the_buffer(device: Device, latency: LatencyRequest, hz: f64) {
    let Some(frames) = frames_of(latency, hz) else {
        return;
    };
    let asked = device
        .buffer_frames_allowed()
        .and_then(|allowed| device.set_buffer_frames(allowed.held_to(frames)));

    if let Err(error) = asked {
        tracing::debug!(%error, frames, "the device keeps the buffer size it had");
    }
}

struct Playing {
    unit: Unit,
    _hogged: Option<Hogged>,
    device: Device,
}

const fn word_of(client: ClientWord) -> Word {
    match client {
        ClientWord::Float32 => Word::Float32,
        ClientWord::Signed16 => Word::Signed16,
        ClientWord::Signed32 => Word::Signed32,
    }
}

impl Playing {
    fn on(
        target: &Target,
        spec: StreamSpec,
        latency: LatencyRequest,
        rendering: Box<Rendering>,
    ) -> SinkResult<Self> {
        let (device, way) = match target {
            Target::Default => {
                let device = Device::default_output().map_err(unopened)?;
                (device.ok_or(Error::NoSink)?, Way::Shared)
            }

            Target::Node(node) => {
                let (way, uid) = device_of(node).ok_or(Error::NoSink)?;
                (device_of_uid(uid).ok_or(Error::NoSink)?, way)
            }
        };
        let client = ClientWord::of(spec.format);
        let channels =
            NonZeroU32::new(u32::from(spec.channel_count().get())).ok_or(Error::FormatRefused)?;
        let hz = f64::from(spec.rate.hz());

        let hogged = match way {
            Way::Shared => None,
            Way::Hog => Some(Hogged::taken(device, spec)?),
        };

        ask_for_the_buffer(device, latency, hz);

        let shape = Shape {
            component: Component::HalOutput,
            device: Some(device.id()),
            format: Format::new(hz, channels, word_of(client)),
        };
        let unit = Unit::playing(shape, rendering).map_err(unopened)?;
        let playing = Self {
            unit,
            _hogged: hogged,
            device,
        };

        let converted = way == Way::Hog
            && !playing
                .unit
                .device_rate()
                .is_ok_and(|rate| (rate - hz).abs() < RATES_AGREE_WITHIN_HZ);

        if converted {
            return Err(Error::FormatRefused);
        }
        Ok(playing)
    }

    fn latencies(&self) -> Latencies {
        let output = Direction::Output;
        Latencies {
            device: self.device.latency(output).unwrap_or(0),
            safety_offset: self.device.safety_offset(output).unwrap_or(0),
            stream: output_stream_of(self.device)
                .and_then(|stream| stream.latency().ok())
                .unwrap_or(0),
            buffer: self.device.buffer_frames().unwrap_or(0),
        }
    }
}

impl Hardware for Playing {
    fn start(&self) -> i32 {
        self.unit
            .start()
            .map_or_else(|status| status.get(), |()| DONE)
    }

    fn stop(&self) -> i32 {
        self.unit
            .stop()
            .map_or_else(|status| status.get(), |()| DONE)
    }

    fn standing(&self) -> Standing {
        if !self.device.is_alive() {
            return Standing::Gone;
        }
        match self.device.nominal_rate() {
            Ok(rate) if rate.is_finite() && rate >= 1.0 => Standing::Here {
                device_hz: rate.round() as u32,
                latencies: self.latencies(),
            },
            _ => Standing::Gone,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_latency_asked_for_is_the_frames_it_lasts_at_the_rate_and_auto_asks_nothing() {
        assert_eq!(
            frames_of(
                LatencyRequest::Duration(Duration::from_millis(10)),
                48_000.0
            ),
            Some(480)
        );
        assert_eq!(
            frames_of(LatencyRequest::Duration(Duration::from_millis(5)), 44_100.0),
            Some(221)
        );
        assert_eq!(
            frames_of(LatencyRequest::Duration(Duration::ZERO), 48_000.0),
            None
        );
        assert_eq!(frames_of(LatencyRequest::Auto, 48_000.0), None);
    }

    #[test]
    fn only_thirty_two_bits_need_the_mixer_off_to_reach_the_device_whole() {
        assert!(needs_the_mixer_off(SampleFormat::S32));

        for format in [SampleFormat::S16, SampleFormat::S24, SampleFormat::F32] {
            assert!(!needs_the_mixer_off(format));
        }
    }
}
