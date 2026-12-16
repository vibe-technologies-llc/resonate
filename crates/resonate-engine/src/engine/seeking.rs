use std::time::{Duration, Instant};

use resonate_core::Frames;

use super::{DISCARD_TIMEOUT, Engine, OpensAt, Track, Unanswered};
use crate::{CommandKind, Error, Result};

#[derive(Clone, Copy, PartialEq, Eq)]
enum Judgement {
    Goes,
    StaysWhereItIs,
}

impl Engine {
    pub(super) fn seek(&mut self, to: Frames) -> Result<()> {
        self.leave_a_loop_sought_past(to);

        if self.opening.is_none() && self.judge_the_seek(to)? == Judgement::StaysWhereItIs {
            return Ok(());
        }

        self.take_the_boundary_back();

        if let Some(opening) = self.opening.as_mut() {
            opening.at = OpensAt::Frame(to);
            return Ok(());
        }

        let Some(track) = self.track.as_ref() else {
            return Ok(());
        };

        if !track.info.is_seekable {
            self.seeks = self.seeks.stepped();
            return self.start(Frames::ZERO);
        }

        let landed = if self.reuses_stream() {
            self.seek_in_place(to)
        } else {
            self.rebind(Some(to), None)
        };

        if landed.is_ok() {
            self.seeks = self.seeks.stepped();
            self.heard_at_least = None;
            self.lift_the_sleep_fade();
        }
        landed
    }

    pub(super) fn seek_to_moment(&mut self, at: Duration) -> Result<()> {
        if self.opening.is_some() {
            self.take_the_boundary_back();

            if let Some(opening) = self.opening.as_mut() {
                opening.at = OpensAt::Moment(at);
            }

            return Ok(());
        }

        let Some(clock) = self.seeking_track().map(Track::clock) else {
            return Err(Error::InvalidTransition {
                state: self.transport,
                attempted: CommandKind::Seek,
            });
        };
        self.seek(Frames::from_duration(at, clock))
    }

    fn judge_the_seek(&self, to: Frames) -> Result<Judgement> {
        let Some(track) = self.seeking_track() else {
            return Err(Error::InvalidTransition {
                state: self.transport,
                attempted: CommandKind::Seek,
            });
        };

        if let Some(duration) = track.info.duration
            && to > duration
        {
            return Err(Error::SeekOutOfRange {
                track: track.id,
                requested: to,
                duration,
            });
        }

        if track.info.is_seekable {
            return Ok(Judgement::Goes);
        }

        if self.position() == to {
            return Ok(Judgement::StaysWhereItIs);
        }

        if to == Frames::ZERO {
            return Ok(Judgement::Goes);
        }
        Err(Error::Decode {
            track: track.id,
            source: resonate_codec::Error::NotSeekable {
                location: track.location.clone(),
            },
        })
    }

    pub(super) fn seeking_track(&self) -> Option<&Track> {
        self.boundaries
            .front()
            .map(|boundary| &boundary.leaving)
            .or(self.track.as_ref())
    }

    pub(super) fn rebind_where_it_stands(&mut self) -> Result<()> {
        let streaming_what_cannot_seek = self.output.is_some()
            && self
                .track
                .as_ref()
                .is_some_and(|track| !track.info.is_seekable);

        if streaming_what_cannot_seek {
            tracing::debug!(
                "a track that cannot seek keeps its stream until it can or the next begins"
            );
            self.rebind_owed = true;
            return Ok(());
        }

        let at = self.position();
        let rebound = self.rebind(Some(at), None);
        self.kept_while_waiting_for_a_device(rebound)
    }

    fn kept_while_waiting_for_a_device(&self, rebound: Result<()>) -> Result<()> {
        match rebound {
            Err(Error::Sink(resonate_audio::Error::NoSink))
                if self.output.is_none()
                    && (self.waiting_for_a_device || self.graph_lost.is_some()) =>
            {
                tracing::debug!("a setting is kept for the device the row waits for");
                Ok(())
            }

            rebound => rebound,
        }
    }

    fn reuses_stream(&self) -> bool {
        let (Some(track), Some(output)) = (self.track.as_ref(), self.output.as_ref()) else {
            return false;
        };
        self.playing
            && track.info.is_seekable
            && output.holds_a_live_stream()
            && !output.holds_seconds_downstream()
            && !output.rendered_for_another
    }

    fn seek_in_place(&mut self, to: Frames) -> Result<()> {
        if let Some(track) = self.track.as_mut() {
            track.seek(to)?;
            track.rewind_carry();
            track.restart_profile();
        }

        if let Some(output) = self.output.as_mut() {
            output.seams.clear();
            output.chain.reset();
            output.recall.forget();
            output.start_the_arms_over();
            output.recall_spoiled = false;
            output.producer.discard_buffered();
            output.discarding_since = Some(Instant::now());

            if let Some(tapping) = output.tapping.as_ref() {
                tapping.forget();
            }
        }
        Ok(())
    }

    pub(super) fn watch_discard(&mut self) {
        let Some(unanswered) = self.unanswered_discard() else {
            return;
        };

        match unanswered {
            Unanswered::NothingPulling => tracing::debug!(
                "the transport stopped before the graph took the seek; rebuilding the ring around it"
            ),
            Unanswered::GraphStalled => tracing::warn!(
                "the graph did not drain the ring after a seek; rebuilding the stream around it"
            ),
        }

        let at = self.position();

        if let Err(error) = self.rebind_on_a_new_stream(Some(at), None) {
            self.fail(error);
        }
    }

    fn unanswered_discard(&mut self) -> Option<Unanswered> {
        let playing = self.playing;
        let output = self.output.as_mut()?;
        let since = output.discarding_since?;

        if !output.producer.is_discarding() {
            output.discarding_since = None;
            return None;
        }

        if !playing {
            return Some(Unanswered::NothingPulling);
        }
        (since.elapsed() >= DISCARD_TIMEOUT).then_some(Unanswered::GraphStalled)
    }
}
