use std::{
    borrow::Cow,
    sync::{Arc, atomic::Ordering},
};

use resonate_audio::SinkInfo;
use resonate_core::Frames;

use super::{
    Engine, digest_is_due,
    output::{Carried, Output},
};
use crate::{
    Event, OutputSettings, OutputStatus, Packing, PlaybackState, PlayerState, SingAlongState,
    Sleeping, SpeedState, Tapped, TrackState, TransportState, pipeline::sing_along_refused_for,
};

impl Engine {
    pub(super) fn heard_position(&mut self) -> Frames {
        let position = self
            .heard_at_least
            .map_or(self.position(), |floor| self.position().max(floor));

        self.heard_at_least = self.track.is_some().then_some(position);
        position
    }

    pub(super) fn position(&self) -> Frames {
        if let (Some(boundary), Some(output)) = (self.boundaries.front(), self.output.as_ref()) {
            let leaving = &boundary.leaving;
            let behind = boundary
                .at
                .saturating_sub(output.producer.read())
                .saturating_add(output.latency().get());

            let on_the_clock = output.plan.media_frames_of(behind, leaving.clock());

            return leaving.decoding.position().saturating_sub(on_the_clock);
        }

        let Some(track) = self.track.as_ref() else {
            return Frames::ZERO;
        };
        let decoded = track
            .decoding
            .position()
            .saturating_sub(track.undecoded_on_the_clock());

        let Some(output) = self.output.as_ref() else {
            return self.unbound.unwrap_or(decoded);
        };

        if output.producer.is_discarding() {
            return decoded;
        }

        if let Some((seam, behind)) = output.seam_unheard() {
            let on_the_clock = output.plan.media_frames_of(behind, track.clock());

            return seam.ended_at.saturating_sub(on_the_clock);
        }

        let downstream = (output.buffered() as u64)
            .saturating_add(output.latency().get())
            .saturating_add(output.chain.frames_it_holds() as u64);
        let on_the_clock = output.plan.media_frames_of(downstream, track.clock());

        decoded.saturating_sub(on_the_clock)
    }

    fn sing_along_state(&self, carried: Option<Carried>) -> SingAlongState {
        let (heard, refused) = match (self.track.as_ref(), self.output.as_ref()) {
            (Some(track), Some(output)) => (
                carried.map_or(output.plan.sing_along, |carried| carried.sing_along),
                sing_along_refused_for(track.decoded().spec, &output.plan),
            ),
            _ => (false, None),
        };

        SingAlongState {
            chosen: self.config.sing_along,
            heard,
            refused,
        }
    }

    fn speed_state(&self, carried: Option<Carried>) -> SpeedState {
        let chosen = self.config.speed;
        let heard = match (carried, self.output.as_ref()) {
            (Some(carried), _) => carried.speed,
            (None, Some(output)) => output.plan.speed_heard(),
            (None, None) => self.config.speed_in_force().speed,
        };
        let refused_by_the_stream = self.output.as_ref().is_some_and(|output| {
            matches!(output.plan.packing, Packing::DopMarked(_))
                || (!chosen.is_normal() && output.plan.speed.is_none() && !self.rebind_owed)
        });

        SpeedState {
            chosen,
            heard,
            held: self.config.speed_held || refused_by_the_stream,
        }
    }

    pub(super) fn publish(&mut self) {
        let playback = match self.transport {
            TransportState::Idle => PlaybackState::Idle,
            TransportState::Loading if self.playing => PlaybackState::Buffering,
            TransportState::Loading => PlaybackState::Paused,
            TransportState::Playing | TransportState::Draining => PlaybackState::Playing,
            TransportState::Paused => PlaybackState::Paused,
            TransportState::Stopped => PlaybackState::Stopped,
        };
        let position = self.heard_position();
        let current = self.heard_track().map(|track| TrackState {
            id: track.id,
            source: track.info.spec,
            position,
            duration: track.info.duration,
            looped: track.looped,
        });

        let carried = self.what_the_graph_holds();

        self.published.heard.tell(self.heard_at());
        *self.published.stepping.write() = self.stepping;
        self.publish_queue();
        self.publish_digest();
        self.publish_settings();
        self.publish_tap();

        let now = PlayerState {
            playback,
            current,
            volume: self.heard_volume(),
            speed: self.speed_state(carried),
            sing_along: self.sing_along_state(carried),
            repeat: self.queue.repeat(),
            skip_under_repeat: self.config.skip_under_repeat,
            previous_restarts: self.config.previous_restarts,
            shuffle: self.queue.shuffle(),
            smart_shuffle: self.queue.smart_shuffle(),
            queue_position: self.queue.cursor(),
            loaded_position: self.queue.position(),
            queue_len: self.queue.len(),
            queue_stamp: self.queue.playing_from(),
            seeks: self.seeks,
            sleeping: self.sleep.map(Sleeping::published),
            output: carried.map(|carried| carried.status),
        };
        let replaced = self.published.state.write().replaced_by(now);

        self.stirred |= !replaced.only_the_clock_moved;

        if replaced.playback != playback {
            self.emit(Event::PlaybackChanged(playback));
        }
    }

    pub(super) fn tell_the_output_changed(&mut self, status: OutputStatus) {
        let streamed = self
            .output
            .as_ref()
            .is_some_and(|output| output.stream.is_some());

        if streamed {
            self.emit(Event::OutputChanged(status));
        }
    }

    fn what_the_graph_holds(&self) -> Option<Carried> {
        let output = self.output.as_ref()?;

        if output.stream.is_some() {
            return Some(output.carried());
        }
        self.retiring
            .as_ref()
            .map(|retiring| retiring.output.carried())
            .or_else(|| self.kept.as_ref().map(|kept| kept.handed.carried))
            .or_else(|| output.handed.map(|handed| handed.carried))
    }

    fn publish_tap(&self) {
        let tapped = self.output.as_ref().map_or(Tapped::Nothing, Output::tapped);

        if !self.published.tap.read().is(&tapped) {
            *self.published.tap.write() = tapped;
        }

        if !self.published.listening.load(Ordering::Relaxed) {
            return;
        }

        let moving = matches!(
            self.transport,
            TransportState::Playing | TransportState::Draining
        );

        if let Some(output) = self.output.as_ref() {
            output.hear_the_tap(moving);
        }
    }

    pub(super) fn publish_sinks(&mut self, found: Vec<SinkInfo>) {
        *self.published.sinks.write() = found.into();
        self.stirred = true;
    }

    fn publish_settings(&mut self) {
        let set = match self.auditioning {
            Some(_) => Cow::Owned(self.settings_as_set()),
            None => Cow::Borrowed(&self.config),
        };
        let unchanged = self.published.settings.read().already_says(&set);

        if unchanged {
            return;
        }

        *self.published.settings.write() = Arc::new(OutputSettings::of(&set));
        self.stirred = true;
    }

    fn publish_queue(&mut self) {
        let revision = self.queue.revision();

        if self.announced == Some(revision) {
            return;
        }

        self.announced = Some(revision);
        *self.published.queue.write() = self.queue.published();
        self.stirred = true;
    }

    fn publish_digest(&mut self) {
        let mode = self.config.replay_gain;
        let heard = match self.boundaries.front_mut() {
            Some(boundary) => Some(&mut boundary.leaving),
            None => self.track.as_mut(),
        };
        let Some(track) = heard else {
            if self.published.digest.read().is_some() {
                *self.published.digest.write() = None;
                self.stirred = true;
            }

            return;
        };

        let points = track.profile.points();

        if !digest_is_due(track.published, points) {
            return;
        }

        track.published = Some(points);
        *self.published.digest.write() = Some(Arc::new(track.digest(mode)));
        self.stirred = true;
    }
}
