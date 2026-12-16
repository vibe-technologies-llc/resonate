use resonate_codec::{DopMarker, Packing};
use resonate_core::Frames;

use super::{Engine, Track, output::Output};
use crate::{
    CommandKind, Error, LOOP_SEAM_BLENDED_OVER, Loop, LoopEdit, Result,
    lending::Block,
    looping::{Length, Refused},
};

pub(super) struct Seam {
    pub(super) at: u64,
    pub(super) ended_at: Frames,
}

pub(super) struct Blending {
    tail: Vec<f64>,
    channels: usize,
    done: usize,
}

const fn marker_behind(due: DopMarker, frames: u64) -> DopMarker {
    match (frames.is_multiple_of(2), due) {
        (true, due) => due,
        (false, DopMarker::First) => DopMarker::Second,
        (false, DopMarker::Second) => DopMarker::First,
    }
}

impl Track {
    pub(super) fn read_point(&self) -> Frames {
        self.decoding
            .position()
            .saturating_sub(self.undecoded_on_the_clock())
    }

    fn seam(&self) -> Option<Frames> {
        self.looped.and_then(|looped| looped.b)
    }

    pub(super) fn passes_the_seam(&self) -> bool {
        self.seam()
            .is_some_and(|b| self.read_point() >= b || (self.ended && self.undecoded() == 0))
    }

    pub(super) fn frames_before_the_seam(&self) -> usize {
        let undecoded = self.undecoded();
        let Some(b) = self.seam() else {
            return undecoded;
        };
        let left = b
            .saturating_sub(self.read_point())
            .rescaled(self.clock(), self.sounding.rate);

        undecoded.min(usize::try_from(left.get()).unwrap_or(usize::MAX))
    }

    fn tail_past_the_seam(&mut self, over: Frames) -> Option<Blending> {
        let channels = self.sounding.channel_count().get() as usize;
        let over = usize::try_from(over.get()).ok().filter(|over| *over > 0)?;

        let mut tail = vec![0.0; over.saturating_mul(channels)];
        let mut taken = 0;

        while taken < over {
            if self.undecoded() == 0 {
                if self.ended {
                    break;
                }

                self.decoded_at = 0;

                if !matches!(self.next_block(), Ok(Block::Decoded)) {
                    break;
                }

                if self.decoded.frames() == 0 {
                    continue;
                }
            }

            let here = self.undecoded().min(over - taken);
            let Some(room) = tail.get_mut(taken * channels..(taken + here) * channels) else {
                break;
            };

            self.decoded
                .data()
                .widen_into(self.decoded_at.saturating_mul(channels), room);
            taken += here;
            self.decoded_at += here;
        }
        Some(Blending {
            tail,
            channels,
            done: 0,
        })
    }

    pub(super) fn blend_the_seam(&mut self) {
        let Some(blending) = self.blending.as_mut() else {
            return;
        };
        let channels = self.sounding.channel_count().get() as usize;

        if channels != blending.channels {
            self.blending = None;
            return;
        }

        let over = blending.tail.len() / channels;
        let here = self
            .decoded
            .frames()
            .min(over.saturating_sub(blending.done));
        let mut mixed = vec![0.0; here * channels];

        let widened = self.decoded.data().widen_into(0, &mut mixed);
        let left = blending
            .tail
            .get(blending.done * channels..)
            .unwrap_or_default();

        for (offset, (new, old)) in mixed
            .get_mut(..widened)
            .unwrap_or_default()
            .chunks_exact_mut(channels)
            .zip(left.chunks_exact(channels))
            .enumerate()
        {
            let weight = (blending.done + offset + 1) as f64 / (over + 1) as f64;

            for (new, old) in new.iter_mut().zip(old) {
                *new = *old + (*new - *old) * weight;
            }
        }

        self.decoded.data_mut().write_f64(&mixed);
        blending.done += here;

        if blending.done >= over {
            self.blending = None;
        }
    }
}

impl Output {
    fn heard_in_the_ring(&self) -> u64 {
        self.producer.read().saturating_sub(self.latency().get())
    }

    pub(super) fn seam_unheard(&self) -> Option<(&Seam, u64)> {
        let heard = self.heard_in_the_ring();

        self.seams
            .iter()
            .find(|seam| seam.at > heard)
            .map(|seam| (seam, seam.at - heard))
    }

    pub(super) fn seam_past(&self, ring_frame: u64) -> Option<&Seam> {
        self.seams.iter().find(|seam| seam.at > ring_frame)
    }

    pub(super) fn follow_the_seams_past_a_splice(&mut self, at: u64, to: u64) {
        let stale = to.saturating_sub(at);

        for seam in self.seams.iter_mut().filter(|seam| seam.at > at) {
            seam.at = seam.at.saturating_add(stale);
        }
    }
}

impl Engine {
    pub(super) fn wrap_the_loop(track: &mut Track, output: &mut Output) -> Result<()> {
        let Some((a, _)) = track.looped.and_then(Loop::closed) else {
            return Ok(());
        };
        let ended_at = track.read_point();

        if ended_at <= a {
            track.looped = None;
            return Ok(());
        }

        let at = output
            .producer
            .written()
            .saturating_add(output.chain.frames_it_holds() as u64);
        let marker = track.decoding.marker_due().map(|due| {
            marker_behind(
                due,
                track
                    .decoding
                    .position()
                    .get()
                    .saturating_sub(ended_at.get()),
            )
        });
        let tail = match output.plan.packing {
            Packing::Samples => track.tail_past_the_seam(Frames::from_duration(
                LOOP_SEAM_BLENDED_OVER,
                track.sounding.rate,
            )),
            Packing::DopMarked(_) => None,
        };

        track.seek(a)?;
        track.rewind_carry();
        track.restart_profile();

        if let Some(marker) = marker {
            track.decoding.mark_next_with(marker);
        }

        track.blending = tail;
        output.seams.push_back(Seam { at, ended_at });
        Ok(())
    }

    pub(super) fn reach_the_seams(&mut self) {
        let Some(output) = self.output.as_mut() else {
            return;
        };
        let heard = output.heard_in_the_ring();
        let mut reached = false;

        while output.seams.front().is_some_and(|seam| seam.at <= heard) {
            output.seams.pop_front();
            reached = true;
        }

        if reached {
            self.seeks = self.seeks.stepped();
            self.heard_at_least = None;
        }
    }

    pub(super) fn edit_the_loop(&mut self, edit: LoopEdit) -> Result<()> {
        if !self.boundaries.is_empty() {
            let heard = self.position();

            self.seek(heard)?;
        }

        let Some(track) = self.track.as_mut() else {
            return Err(Error::InvalidTransition {
                state: self.transport,
                attempted: CommandKind::Loop,
            });
        };
        let length = Length {
            rate: track.clock(),
            whole: track.info.duration,
        };

        let looped =
            Loop::edited(track.looped, edit, &length).map_err(|refused| match refused {
                Refused::TooShort { a, b } => Error::LoopTooShort {
                    track: track.id,
                    a,
                    b,
                },
                Refused::NoLoop => Error::NoLoop { track: track.id },
            })?;
        let closed = looped.and_then(Loop::closed);

        if closed.is_some() && !track.info.is_seekable {
            return Err(Error::Decode {
                track: track.id,
                source: resonate_codec::Error::NotSeekable {
                    location: track.location.clone(),
                },
            });
        }

        track.looped = looped;

        let Some((a, b)) = closed else {
            return Ok(());
        };

        if track.read_point() < b {
            return Ok(());
        }

        let heard = self.position();
        self.seek(if heard < b { heard } else { a })
    }

    pub(super) fn leave_a_loop_sought_past(&mut self, to: Frames) {
        if let Some(track) = self.track.as_mut()
            && track
                .looped
                .and_then(Loop::closed)
                .is_some_and(|(_, b)| to >= b)
        {
            track.looped = None;
        }
    }
}
