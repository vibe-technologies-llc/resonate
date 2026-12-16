use std::time::Duration;

use resonate_core::{Frames, SampleRate};

pub const LOOP_NUDGED_BY: Duration = Duration::from_millis(20);

pub const SHORTEST_LOOP: Duration = Duration::from_millis(100);

pub const LOOP_SEAM_BLENDED_OVER: Duration = Duration::from_millis(5);

#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq)]
pub struct Loop {
    pub a: Frames,
    pub b: Option<Frames>,
}

#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq)]
pub enum LoopEnd {
    A,
    B,
}

#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq)]
pub enum Nudged {
    Earlier,
    Later,
}

#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq)]
pub enum LoopEdit {
    StartAt(Frames),
    EndAt(Frames),
    Nudge(LoopEnd, Nudged),
    Clear,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Refused {
    TooShort { a: Frames, b: Frames },
    NoLoop,
}

pub(crate) struct Length {
    pub(crate) rate: SampleRate,
    pub(crate) whole: Option<Frames>,
}

impl Length {
    fn shortest(&self) -> Frames {
        Frames::from_duration(SHORTEST_LOOP, self.rate)
    }

    fn held(&self, at: Frames) -> Frames {
        self.whole.map_or(at, |whole| at.min(whole))
    }
}

impl Loop {
    pub const fn closed(self) -> Option<(Frames, Frames)> {
        match self.b {
            Some(b) => Some((self.a, b)),
            None => None,
        }
    }

    pub fn holds(self, at: Frames) -> bool {
        self.closed().is_some_and(|(a, b)| at >= a && at < b)
    }

    pub(crate) fn edited(
        held: Option<Self>,
        edit: LoopEdit,
        length: &Length,
    ) -> Result<Option<Self>, Refused> {
        let shortest = length.shortest();

        match edit {
            LoopEdit::Clear => Ok(None),

            LoopEdit::StartAt(at) => {
                let a = length.held(at);
                let b = held
                    .and_then(|held| held.b)
                    .filter(|b| *b >= a.saturating_add(shortest));
                Ok(Some(Self { a, b }))
            }

            LoopEdit::EndAt(at) => {
                let a = held.map_or(Frames::ZERO, |held| held.a);
                let b = length.held(at);

                if b < a.saturating_add(shortest) {
                    return Err(Refused::TooShort { a, b });
                }
                Ok(Some(Self { a, b: Some(b) }))
            }

            LoopEdit::Nudge(end, nudged) => {
                let held = held.ok_or(Refused::NoLoop)?;
                let step = Frames::from_duration(LOOP_NUDGED_BY, length.rate);
                let moved = |at: Frames| match nudged {
                    Nudged::Earlier => at.saturating_sub(step),
                    Nudged::Later => length.held(at.saturating_add(step)),
                };

                Ok(Some(match (end, held.b) {
                    (LoopEnd::A, None) => Self {
                        a: moved(held.a),
                        b: None,
                    },
                    (LoopEnd::A, Some(b)) => Self {
                        a: moved(held.a).min(b.saturating_sub(shortest)),
                        b: Some(b),
                    },
                    (LoopEnd::B, None) => return Err(Refused::NoLoop),
                    (LoopEnd::B, Some(b)) => Self {
                        a: held.a,
                        b: Some(moved(b).max(held.a.saturating_add(shortest))),
                    },
                }))
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const RATE: SampleRate = SampleRate::HZ_44100;

    fn length() -> Length {
        Length {
            rate: RATE,
            whole: Some(Frames(441_000)),
        }
    }

    fn at_millis(millis: u64) -> Frames {
        Frames::from_duration(Duration::from_millis(millis), RATE)
    }

    #[test]
    fn an_end_set_with_no_start_loops_from_the_head_of_the_song() {
        let looped = Loop::edited(None, LoopEdit::EndAt(at_millis(2_000)), &length());

        assert_eq!(
            looped,
            Ok(Some(Loop {
                a: Frames::ZERO,
                b: Some(at_millis(2_000)),
            }))
        );
    }

    #[test]
    fn an_end_too_near_the_start_is_refused_and_a_start_past_the_end_opens_the_loop() {
        let held = Some(Loop {
            a: at_millis(1_000),
            b: Some(at_millis(3_000)),
        });

        let near = Loop::edited(held, LoopEdit::EndAt(at_millis(1_050)), &length());
        let past = Loop::edited(held, LoopEdit::StartAt(at_millis(2_950)), &length());

        assert_eq!(
            near,
            Err(Refused::TooShort {
                a: at_millis(1_000),
                b: at_millis(1_050),
            })
        );
        assert_eq!(
            past,
            Ok(Some(Loop {
                a: at_millis(2_950),
                b: None,
            }))
        );
    }

    #[test]
    fn a_nudge_moves_an_end_a_step_and_never_past_the_song_or_the_shortest_loop() {
        let held = Some(Loop {
            a: at_millis(1_000),
            b: Some(at_millis(1_120)),
        });
        let at_the_end = Some(Loop {
            a: Frames::ZERO,
            b: Some(Frames(441_000)),
        });

        let earlier = Loop::edited(
            held,
            LoopEdit::Nudge(LoopEnd::A, Nudged::Earlier),
            &length(),
        );
        let later = Loop::edited(held, LoopEdit::Nudge(LoopEnd::A, Nudged::Later), &length());
        let shorter = Loop::edited(
            held,
            LoopEdit::Nudge(LoopEnd::B, Nudged::Earlier),
            &length(),
        );
        let beyond = Loop::edited(
            at_the_end,
            LoopEdit::Nudge(LoopEnd::B, Nudged::Later),
            &length(),
        );

        assert_eq!(
            earlier.map(|edited| edited.map(|looped| looped.a)),
            Ok(Some(at_millis(980)))
        );
        assert_eq!(
            later.map(|edited| edited.map(|looped| looped.a)),
            Ok(Some(at_millis(1_020)))
        );
        assert_eq!(
            shorter.map(|edited| edited.and_then(|looped| looped.b)),
            Ok(Some(at_millis(1_100)))
        );
        assert_eq!(
            beyond.map(|edited| edited.and_then(|looped| looped.b)),
            Ok(Some(Frames(441_000)))
        );
    }

    #[test]
    fn nothing_to_nudge_is_refused_and_a_clear_leaves_no_loop() {
        let open = Some(Loop {
            a: at_millis(1_000),
            b: None,
        });

        assert_eq!(
            Loop::edited(None, LoopEdit::Nudge(LoopEnd::A, Nudged::Later), &length()),
            Err(Refused::NoLoop)
        );
        assert_eq!(
            Loop::edited(open, LoopEdit::Nudge(LoopEnd::B, Nudged::Later), &length()),
            Err(Refused::NoLoop)
        );
        assert_eq!(Loop::edited(open, LoopEdit::Clear, &length()), Ok(None));
    }
}
