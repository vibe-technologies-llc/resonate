use std::time::Duration;

use resonate_core::Frames;
use resonate_engine::{Command, LoopEdit, LoopEnd, Nudged, TrackState};

use crate::{MobilePlayer, Result};

#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Record)]
pub struct LoopedPassage {
    pub start_ms: u64,
    pub end_ms: Option<u64>,
}

impl LoopedPassage {
    pub(crate) fn of(track: &TrackState) -> Option<Self> {
        let looped = track.looped?;
        let rate = track.source.rate;
        let millis = |at: Frames| at.to_duration(rate).as_millis() as u64;

        Some(Self {
            start_ms: millis(looped.a),
            end_ms: looped.b.map(millis),
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum LoopSide {
    Start,
    End,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum LoopNudge {
    Earlier,
    Later,
}

impl From<LoopSide> for LoopEnd {
    fn from(side: LoopSide) -> Self {
        match side {
            LoopSide::Start => Self::A,
            LoopSide::End => Self::B,
        }
    }
}

impl From<LoopNudge> for Nudged {
    fn from(nudge: LoopNudge) -> Self {
        match nudge {
            LoopNudge::Earlier => Self::Earlier,
            LoopNudge::Later => Self::Later,
        }
    }
}

#[uniffi::export]
impl MobilePlayer {
    pub fn set_loop_start(&self, at_ms: Option<u64>) -> Result<()> {
        self.loop_edited_at(at_ms, LoopEdit::StartAt)
    }

    pub fn set_loop_end(&self, at_ms: Option<u64>) -> Result<()> {
        self.loop_edited_at(at_ms, LoopEdit::EndAt)
    }

    pub fn nudge_loop(&self, side: LoopSide, nudge: LoopNudge) -> Result<()> {
        self.command(Command::Loop(LoopEdit::Nudge(side.into(), nudge.into())))
    }

    pub fn clear_loop(&self) -> Result<()> {
        self.command(Command::Loop(LoopEdit::Clear))
    }
}

impl MobilePlayer {
    fn loop_edited_at(&self, at_ms: Option<u64>, edit: fn(Frames) -> LoopEdit) -> Result<()> {
        let Some(track) = self.playing.player()?.state().current else {
            return Ok(());
        };
        let at = at_ms.map_or(track.position, |at_ms| {
            Frames::from_duration(Duration::from_millis(at_ms), track.source.rate)
        });

        self.command(Command::Loop(edit(at)))
    }
}

#[cfg(test)]
mod tests {
    use resonate_core::ZoneId;

    use super::*;
    use crate::{Snapshot, harness::Harness};

    fn looped_as(harness: &Harness, passage: Option<LoopedPassage>) -> Snapshot {
        harness.settled(|snapshot| snapshot.looped == passage)
    }

    fn passage(start_ms: u64, end_ms: Option<u64>) -> Option<LoopedPassage> {
        Some(LoopedPassage { start_ms, end_ms })
    }

    #[test]
    fn a_loop_set_on_the_zone_shown_is_published_by_its_ends_in_milliseconds() {
        let harness = Harness::new();

        harness.resumed("ab", 0, 0);

        let untouched = harness.player.snapshot().expect("a snapshot");

        harness.player.set_loop_start(Some(500)).expect("a start");

        let opened = looped_as(&harness, passage(500, None));

        harness.player.set_loop_end(Some(1_500)).expect("an end");

        let closed = looped_as(&harness, passage(500, Some(1_500)));
        let engine = harness
            .player
            .playing
            .player_of(ZoneId::FIRST)
            .expect("the first zone")
            .state()
            .current
            .and_then(|track| track.looped)
            .and_then(|looped| looped.closed());

        assert_eq!(untouched.looped, None);
        assert_eq!(opened.zone, ZoneId::FIRST.get());
        assert_eq!(closed.looped, passage(500, Some(1_500)));
        assert_eq!(engine, Some((Frames(22_050), Frames(66_150))));
    }

    #[test]
    fn a_loop_is_nudged_a_step_at_either_end_and_cleared() {
        let harness = Harness::new();

        harness.resumed("ab", 0, 0);
        harness.player.set_loop_start(Some(500)).expect("a start");
        harness.player.set_loop_end(Some(1_500)).expect("an end");
        looped_as(&harness, passage(500, Some(1_500)));

        harness
            .player
            .nudge_loop(LoopSide::Start, LoopNudge::Earlier)
            .expect("the start earlier");

        let earlier = looped_as(&harness, passage(480, Some(1_500)));

        harness
            .player
            .nudge_loop(LoopSide::End, LoopNudge::Later)
            .expect("the end later");

        let later = looped_as(&harness, passage(480, Some(1_520)));

        harness.player.clear_loop().expect("cleared");

        let cleared = looped_as(&harness, None);

        assert_eq!(earlier.looped, passage(480, Some(1_500)));
        assert_eq!(later.looped, passage(480, Some(1_520)));
        assert_eq!(cleared.looped, None);
    }

    #[test]
    fn an_end_too_near_the_start_is_refused_by_a_sentence_and_the_loop_stays() {
        let harness = Harness::new();

        harness.resumed("ab", 0, 0);
        harness.player.set_loop_start(Some(1_000)).expect("a start");
        looped_as(&harness, passage(1_000, None));

        harness.player.set_loop_end(Some(1_050)).expect("sent");

        let refused = harness.settled(|snapshot| snapshot.failure.is_some());

        assert_eq!(refused.looped, passage(1_000, None));
    }

    #[test]
    fn a_loop_set_with_no_moment_named_is_set_where_the_zone_is_heard() {
        let harness = Harness::new();

        harness.resumed("ab", 0, 750);
        harness.settled(|snapshot| snapshot.position_ms == 750);
        harness.player.set_loop_start(None).expect("a start");

        let here = looped_as(&harness, passage(750, None));

        harness.player.seek(1_600).expect("sought");
        harness.settled(|snapshot| snapshot.position_ms == 1_600);
        harness.player.set_loop_end(None).expect("an end");

        let closed = looped_as(&harness, passage(750, Some(1_600)));

        assert_eq!(here.looped, passage(750, None));
        assert_eq!(closed.looped, passage(750, Some(1_600)));
    }

    #[test]
    fn a_loop_asked_with_nothing_playing_sends_nothing() {
        let harness = Harness::new();

        let asked = harness.player.set_loop_start(Some(500));
        let snapshot = harness.player.snapshot().expect("a snapshot");

        assert!(asked.is_ok());
        assert_eq!(snapshot.looped, None);
        assert_eq!(snapshot.failure, None);
    }

    #[test]
    fn a_loop_ends_with_its_song() {
        let harness = Harness::new();

        harness.resumed("ab", 0, 0);
        harness.player.set_loop_start(Some(500)).expect("a start");
        harness.player.set_loop_end(Some(1_500)).expect("an end");
        looped_as(&harness, passage(500, Some(1_500)));

        harness.player.next().expect("the next song");

        let next =
            harness.settled(|snapshot| snapshot.queue_index == 1 && snapshot.current.is_some());

        assert_eq!(next.looped, None);
    }
}
