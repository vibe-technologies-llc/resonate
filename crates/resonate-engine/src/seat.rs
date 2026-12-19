use std::{mem, sync::Arc, time::Duration};

use crossbeam_channel::Receiver;
use parking_lot::{Mutex, MutexGuard};
use resonate_audio::Moment;
use resonate_core::{Frames, MediaLocation, QueueStamp, Resumable, Resumption, Span, Speed};

use crate::{
    Command, Error, HeardAt, HeardClock, Placement, PlaybackState, Player, PlayerState, QueueItem,
    Queued, RepeatMode, Result, Unclaimed, queue::landed_at, resumption_of, state::Relocated,
};

pub const TOO_NEAR_THE_END_TO_CHANGE_WHAT_FOLLOWS: Duration = Duration::from_secs(2);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sounding {
    Playing,
    Paused,
    Stopped,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TakenUp {
    InStep,
    Queued,
    Untouched,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SeatHeard {
    pub sounding: Sounding,
    pub row: Option<QueueStamp>,
    pub position: Option<Duration>,
    pub at: Moment,
    pub holds_seconds_downstream: bool,
}

#[derive(Clone)]
struct Before {
    repeat: RepeatMode,
    resumption: Resumption,
}

impl Before {
    fn follow(&mut self, moved: &[(MediaLocation, MediaLocation)]) {
        for row in &mut self.resumption.rows {
            if let Some(to) = landed_at(&row.location, moved) {
                row.location = to;
            }
        }
    }
}

pub struct Seat {
    player: Arc<Player>,
    clock: HeardClock,
    before: Mutex<Option<Before>>,
    moves: Receiver<Relocated>,
    moved: Mutex<Vec<(QueueStamp, QueueStamp)>>,
}

impl Drop for Seat {
    fn drop(&mut self) {
        if let Err(error) = self.player.send(Command::HoldTheSpeed(false)) {
            tracing::debug!(%error, "a player left by its party was gone before its speed was let go");
        }
    }
}

fn row_stamp(row: &Resumable) -> QueueStamp {
    QueueStamp::of([(&row.location, row.span)])
}

fn seconds_of(frames: Frames, rate: u32) -> Duration {
    Duration::from_secs_f64(frames.get() as f64 / f64::from(rate.max(1)))
}

impl Seat {
    pub fn on(player: Arc<Player>) -> Self {
        if let Err(error) = player.send(Command::HoldTheSpeed(true)) {
            tracing::warn!(%error, "a party's player could not be held at its own speed");
        }
        Self {
            moves: player.moves_watched(),
            player,
            clock: HeardClock::default(),
            before: Mutex::new(None),
            moved: Mutex::new(Vec::new()),
        }
    }

    pub const fn player(&self) -> &Arc<Player> {
        &self.player
    }

    pub fn stamp_of(row: &Resumable) -> QueueStamp {
        row_stamp(row)
    }

    pub fn heard(&self) -> SeatHeard {
        let state = self.player.state();
        let sounding = match state.playback {
            PlaybackState::Playing | PlaybackState::Buffering => Sounding::Playing,
            PlaybackState::Paused => Sounding::Paused,
            PlaybackState::Idle | PlaybackState::Stopped => Sounding::Stopped,
        };
        let holds_seconds_downstream = state
            .output
            .as_ref()
            .is_some_and(|output| output.holds_seconds_downstream);

        if sounding == Sounding::Playing
            && let Some(heard) = self.player.heard_at()
        {
            return SeatHeard {
                sounding,
                row: Some(heard.row),
                position: Some(seconds_of(heard.frame, heard.rate.hz())),
                at: heard.at,
                holds_seconds_downstream,
            };
        }

        let queued = self.player.queued();
        let row = state
            .queue_position
            .and_then(|row| queued.rows.get(row))
            .map(|item| QueueStamp::of([(&item.location, item.span)]));
        let position = state
            .current
            .as_ref()
            .map(|track| seconds_of(track.position, track.source.rate.hz()));

        SeatHeard {
            sounding,
            row,
            position,
            at: Moment::now(),
            holds_seconds_downstream,
        }
    }

    fn remember_what_was_here(&self) {
        let mut before = self.before.lock();

        if before.is_none() {
            let state = self.player.state();

            *before = Some(Before {
                repeat: state.repeat,
                resumption: resumption_of(&state, &self.player.queued()),
            });
        }
    }

    fn resumed_at(rows: &[Resumable], at: Frames) -> Resumption {
        Resumption {
            rows: rows.to_vec(),
            order: (0..rows.len()).collect(),
            row: 0,
            at,
            shuffle: false,
            repeat: None,
            next: None,
        }
    }

    pub fn take_up(
        &self,
        rows: &[Resumable],
        position: Duration,
        at: Moment,
        sounding: bool,
    ) -> Result<TakenUp> {
        let Some(first) = rows.first() else {
            return Ok(TakenUp::Untouched);
        };

        self.remember_what_was_here();
        self.player.send(Command::SetRepeat(RepeatMode::Off))?;

        let resumed = self
            .player
            .request(Command::Resume(Self::resumed_at(rows, Frames::ZERO)))?;

        let started = resumed
            .wait()
            .and_then(|()| self.started_part_way(rows, first, position, at, sounding));
        match started {
            Ok(true) => Ok(TakenUp::InStep),
            Ok(false) => Ok(TakenUp::Queued),

            Err(error) => {
                tracing::debug!(%error, "the rows taken up stand in the queue without starting");
                Ok(TakenUp::Queued)
            }
        }
    }

    fn started_part_way(
        &self,
        rows: &[Resumable],
        first: &Resumable,
        position: Duration,
        at: Moment,
        sounding: bool,
    ) -> Result<bool> {
        let Some(rate) = self
            .player
            .state()
            .current
            .as_ref()
            .map(|track| track.source.rate)
        else {
            return Ok(false);
        };

        let now = Moment::now();
        let elapsed = if sounding {
            Duration::from_secs_f64(now.frames_since(at, rate).max(0.0) / f64::from(rate.hz()))
        } else {
            Duration::ZERO
        };
        let here = position.saturating_add(elapsed);

        self.player
            .request(Command::Resume(Self::resumed_at(
                rows,
                Frames::from_duration(here, rate),
            )))?
            .wait()?;

        if sounding {
            self.clock.tell(Some(HeardAt {
                row: row_stamp(first),
                frame: Frames::from_duration(here, rate),
                at: now,
                rate,
                speed: Speed::NORMAL,
            }));
            self.player
                .send(Command::KeepInStepWith(self.clock.clone()))?;
            self.player.request(Command::Play)?.wait()?;
        }

        Ok(true)
    }

    pub fn keep_ahead(&self, ahead: &[Resumable]) -> Result<bool> {
        let Some((queued, state)) = self.settled_view() else {
            return Ok(false);
        };

        self.keep_ahead_seen(&queued, &state, ahead)
    }

    pub fn settled_view(&self) -> Option<(Queued, PlayerState)> {
        let before = self.player.state();
        let queued = self.player.queued();
        let state = self.player.state();

        (before.queue_position == state.queue_position).then_some((queued, state))
    }

    pub fn keep_ahead_seen(
        &self,
        queued: &Queued,
        state: &PlayerState,
        ahead: &[Resumable],
    ) -> Result<bool> {
        let Some(playing) = state.queue_position else {
            return Ok(false);
        };

        if let Some(track) = state.current.as_ref()
            && let Some(length) = track.duration
        {
            let rate = track.source.rate.hz();
            let left = seconds_of(
                Frames(length.get().saturating_sub(track.position.get())),
                rate,
            );

            if left < TOO_NEAR_THE_END_TO_CHANGE_WHAT_FOLLOWS {
                return Ok(false);
            }
        }

        let standing: Vec<QueueStamp> = queued
            .rows
            .iter()
            .skip(playing + 1)
            .map(|item| QueueStamp::of([(&item.location, item.span)]))
            .collect();
        let alike = standing
            .iter()
            .zip(ahead)
            .take_while(|(standing, wanted)| **standing == row_stamp(wanted))
            .count();
        let first_unlike = playing + 1 + alike;

        let mut revision = queued.revision;
        let mut rows = queued.rows.clone();

        if standing.len() > alike {
            let removal = Command::Remove(Span::between(first_unlike, queued.rows.len() - 1));

            if !self.edited_if_still(revision, removal)? {
                return Ok(false);
            }

            let Some((after, now)) = self.settled_view() else {
                return Ok(false);
            };

            if now.queue_position != Some(playing) || after.rows.len() != first_unlike {
                return Ok(false);
            }

            revision = after.revision;
            rows = after.rows;
        }

        let rest = ahead.get(alike..).unwrap_or_default();

        if rest.is_empty() {
            return Ok(true);
        }

        let mut minting = Unclaimed::beside(rows.iter().map(AsRef::as_ref));

        let items = rest
            .iter()
            .map(|row| QueueItem {
                id: minting.mint(),
                location: row.location.clone(),
                span: row.span,
            })
            .collect();
        let insertion = Command::Insert {
            items,
            at: Placement::At(first_unlike),
            play: false,
        };

        self.edited_if_still(revision, insertion)
    }

    fn edited_if_still(&self, revision: u64, command: Command) -> Result<bool> {
        let answered = self
            .player
            .request_if_the_queue_is_still(revision, command)?
            .wait();
        match answered {
            Ok(()) => Ok(true),
            Err(Error::QueueChanged { .. }) => Ok(false),
            Err(error) => Err(error),
        }
    }

    pub fn nudge(&self, position: Duration, at: Moment) -> Result<()> {
        let Some(heard) = self.player.heard_at() else {
            return Ok(());
        };

        self.clock.tell(Some(HeardAt {
            row: heard.row,
            frame: Frames::from_duration(position, heard.rate),
            at,
            rate: heard.rate,
            speed: Speed::NORMAL,
        }));

        self.player.send(Command::Nudge(self.clock.clone()))
    }

    pub fn seek(&self, to: Duration) -> Result<()> {
        let Some(rate) = self
            .player
            .state()
            .current
            .as_ref()
            .map(|track| track.source.rate)
        else {
            return Ok(());
        };

        self.player
            .send(Command::Seek(Frames::from_duration(to, rate)))
    }

    pub fn pause(&self) -> Result<()> {
        self.player.send(Command::Pause)
    }

    pub fn play(&self) -> Result<()> {
        self.player.send(Command::Play)
    }

    fn gathered_moves(&self) -> MutexGuard<'_, Vec<(QueueStamp, QueueStamp)>> {
        let mut moved = self.moved.lock();

        for relocated in self.moves.try_iter() {
            moved.extend_from_slice(&relocated.rows);

            if let Some(before) = self.before.lock().as_mut() {
                before.follow(&relocated.moved);
            }
        }
        moved
    }

    pub fn moves_seen(&self) -> Vec<(QueueStamp, QueueStamp)> {
        self.gathered_moves().clone()
    }

    pub fn take_the_moves(&self) -> Vec<(QueueStamp, QueueStamp)> {
        mem::take(&mut *self.gathered_moves())
    }

    pub fn put_back(&self) -> Result<()> {
        drop(self.gathered_moves());

        let Some(before) = self.before.lock().take() else {
            return Ok(());
        };

        self.player.send(Command::Stop)?;
        self.player.send(Command::SetRepeat(before.repeat))?;
        self.player.send(Command::Resume(before.resumption))
    }

    pub fn is_taking_part(&self) -> bool {
        self.before.lock().is_some()
    }

    pub fn nanos_of(position: Duration) -> u64 {
        u64::try_from(position.as_nanos()).unwrap_or(u64::MAX)
    }
}
