use std::{sync::Arc, time::Duration};

use crossbeam_channel::{Receiver, Sender, unbounded};
use parking_lot::Mutex;
use resonate_audio::{
    AudioSource, Backend, Error as SinkError, NodeName, Opener, SinkChange, SinkFormats, SinkId,
    SinkInfo, SinkResult, SinkStream, StreamClock, StreamRequest, Surveyor, Words,
};
use resonate_core::{ChannelLayout, Frames, Gain, SampleFormat, SampleRate};

const SPEAKERS_NODE: &str = "resonate.lab.speakers";
const SPEAKERS_DESCRIPTION: &str = "Lab speakers";
const SPEAKERS_RATES: [SampleRate; 4] = [
    SampleRate::HZ_44100,
    SampleRate::HZ_48000,
    SampleRate::HZ_88200,
    SampleRate::HZ_96000,
];

pub fn speakers(id: SinkId) -> SinkInfo {
    SinkInfo {
        id,
        name: NodeName::new(SPEAKERS_NODE),
        aliases: Vec::new(),
        description: SPEAKERS_DESCRIPTION.to_owned(),
        is_default: true,
        is_hardware: true,
        port: None,
        profile: None,
        formats: [SampleFormat::S16, SampleFormat::S24]
            .into_iter()
            .map(|format| SinkFormats {
                format,
                words: Words::offered_for(format),
                rates: SPEAKERS_RATES.to_vec(),
                channels: vec![ChannelLayout::Stereo],
            })
            .collect(),
        allowed_rates: SPEAKERS_RATES.to_vec(),
        current_rate: Some(SampleRate::HZ_44100),
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Opening {
    Refused,
    Held,
}

pub struct Unplugged {
    changes: Receiver<SinkChange>,
    _announcing: Sender<SinkChange>,
    sinks: Vec<SinkInfo>,
    opening: Opening,
}

impl Unplugged {
    fn over(sinks: Vec<SinkInfo>, opening: Opening) -> Self {
        let (announcing, changes) = unbounded();

        Self {
            changes,
            _announcing: announcing,
            sinks,
            opening,
        }
    }

    pub fn listing(sinks: Vec<SinkInfo>) -> Self {
        Self::over(sinks, Opening::Refused)
    }

    pub fn sounding(sinks: Vec<SinkInfo>) -> Self {
        Self::over(sinks, Opening::Held)
    }
}

struct Listed {
    sinks: Vec<SinkInfo>,
    opening: Opening,
}

impl Surveyor for Listed {
    fn enumerate_sinks(&self, _timeout: Duration) -> SinkResult<Vec<SinkInfo>> {
        Ok(self.sinks.clone())
    }
}

impl Opener for Listed {
    fn open(&self, _: &StreamRequest, source: Box<dyn AudioSource>) -> SinkResult<SinkStream> {
        if self.opening == Opening::Refused || self.sinks.is_empty() {
            return Err(SinkError::NoSink);
        }

        let (events, incoming) = unbounded();
        let held = Mutex::new((events, source));

        Ok(SinkStream::new(
            incoming,
            Arc::new(StreamClock::behind_by(Frames(0))),
            Box::new(move |_| {
                let _kept = &held;
                Ok(())
            }),
        ))
    }
}

impl Backend for Unplugged {
    fn subscribe_sinks(&self) -> Receiver<SinkChange> {
        self.changes.clone()
    }

    fn surveyor(&self) -> Arc<dyn Surveyor> {
        Arc::new(Listed {
            sinks: self.sinks.clone(),
            opening: self.opening,
        })
    }

    fn opener(&self) -> Arc<dyn Opener> {
        Arc::new(Listed {
            sinks: self.sinks.clone(),
            opening: self.opening,
        })
    }

    fn set_device_volume(&self, _: SinkId, _: Gain) -> SinkResult<()> {
        Ok(())
    }

    fn set_device_mute(&self, _: SinkId, _: bool) -> SinkResult<()> {
        Ok(())
    }

    fn shutdown(self: Box<Self>) -> SinkResult<()> {
        Ok(())
    }
}
