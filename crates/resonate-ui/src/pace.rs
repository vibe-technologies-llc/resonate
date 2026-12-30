use std::{
    future::{Future, poll_fn},
    mem,
    pin::pin,
    sync::Arc,
    task::Poll as Ready,
    time::Duration,
};

use futures_channel::oneshot;
use parking_lot::Mutex;
use resonate_engine::Watched;

use crate::app::Grain;

pub(crate) const POLL_INTERVAL: Duration = Duration::from_millis(16);

const RESTING_POLL_INTERVAL: Duration = Duration::from_millis(64);

const ASLEEP_POLL_INTERVAL: Duration = Duration::from_millis(250);

const UNSEEN_POLL_INTERVAL: Duration = Duration::from_millis(500);

const STEPPED_POLL_AT_MOST: Duration = Duration::from_millis(100);

const QUIET_POLLS_BEFORE_RESTING: u32 = 30;

const QUIET_POLLS_BEFORE_SLEEPING: u32 = 90;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Poll {
    Moving,
    Playing,
    Quiet,
}

#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Pace {
    quiet: u32,
}

impl Pace {
    pub(crate) fn after(&mut self, poll: Poll, watched: Watched, grain: Grain) -> Duration {
        self.quiet = match poll {
            Poll::Quiet => self.quiet.saturating_add(1),
            Poll::Moving | Poll::Playing => 0,
        };

        if watched == Watched::Loosely {
            return UNSEEN_POLL_INTERVAL;
        }
        match poll {
            Poll::Moving => POLL_INTERVAL,
            Poll::Playing => match grain {
                Grain::EveryPoll => POLL_INTERVAL,
                Grain::Stepped(step) => step.clamp(POLL_INTERVAL, STEPPED_POLL_AT_MOST),
            },
            Poll::Quiet if self.quiet < QUIET_POLLS_BEFORE_RESTING => POLL_INTERVAL,
            Poll::Quiet if self.quiet < QUIET_POLLS_BEFORE_SLEEPING => RESTING_POLL_INTERVAL,
            Poll::Quiet => ASLEEP_POLL_INTERVAL,
        }
    }

    pub(crate) const fn pressed(&mut self) {
        self.quiet = 0;
    }
}

#[derive(Clone, Default)]
pub(crate) struct Presses(Arc<Mutex<Awaited>>);

#[derive(Default)]
enum Awaited {
    #[default]
    Nobody,
    By(oneshot::Sender<()>),
    Owed,
}

impl Presses {
    pub(crate) fn heard(&self) -> oneshot::Receiver<()> {
        let (press, heard) = oneshot::channel();

        let mut awaited = self.0.lock();

        if matches!(*awaited, Awaited::Owed) {
            *awaited = Awaited::Nobody;

            let _ = press.send(());
        } else {
            *awaited = Awaited::By(press);
        }
        heard
    }

    pub(crate) fn press(&self) {
        let mut awaited = self.0.lock();

        *awaited = match mem::take(&mut *awaited) {
            Awaited::By(press) => match press.send(()) {
                Ok(()) => Awaited::Nobody,
                Err(()) => Awaited::Owed,
            },
            Awaited::Nobody | Awaited::Owed => Awaited::Owed,
        };
    }
}

pub(crate) async fn waited(
    timer: impl Future<Output = ()>,
    pressed: oneshot::Receiver<()>,
) -> Woken {
    let mut timer = pin!(timer);
    let mut pressed = pin!(pressed);
    let mut listening = true;

    poll_fn(|cx| {
        if listening {
            match pressed.as_mut().poll(cx) {
                Ready::Ready(Ok(())) => return Ready::Ready(Woken::ByAPress),
                Ready::Ready(Err(_)) => listening = false,
                Ready::Pending => {}
            }
        }
        timer.as_mut().poll(cx).map(|()| Woken::ByTheTimer)
    })
    .await
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Woken {
    ByTheTimer,
    ByAPress,
}

#[cfg(test)]
mod tests {
    use std::{future::pending, task::Context};

    use futures_channel::oneshot;

    use super::*;

    fn after_quiet(pace: &mut Pace, polls: u32) -> Duration {
        (0..polls).fold(Duration::ZERO, |_, _| {
            pace.after(Poll::Quiet, Watched::Closely, Grain::EveryPoll)
        })
    }

    #[test]
    fn a_window_nobody_sees_is_polled_twice_a_second_whatever_moves() {
        let mut pace = Pace::default();

        for poll in [Poll::Moving, Poll::Playing, Poll::Quiet] {
            assert_eq!(
                pace.after(poll, Watched::Loosely, Grain::EveryPoll),
                UNSEEN_POLL_INTERVAL
            );
        }
    }

    #[test]
    fn a_playing_clock_is_polled_at_its_step_between_a_frame_and_a_tenth_of_a_second() {
        let mut pace = Pace::default();
        let at = |pace: &mut Pace, grain| pace.after(Poll::Playing, Watched::Closely, grain);

        assert_eq!(at(&mut pace, Grain::EveryPoll), POLL_INTERVAL);
        assert_eq!(
            at(&mut pace, Grain::Stepped(Duration::from_millis(40))),
            Duration::from_millis(40)
        );
        assert_eq!(
            at(&mut pace, Grain::Stepped(Duration::from_secs(1))),
            STEPPED_POLL_AT_MOST
        );
        assert_eq!(
            at(&mut pace, Grain::Stepped(Duration::from_millis(2))),
            POLL_INTERVAL
        );
        assert_eq!(
            pace.after(
                Poll::Moving,
                Watched::Closely,
                Grain::Stepped(Duration::from_secs(1))
            ),
            POLL_INTERVAL
        );
    }

    #[test]
    fn a_quiet_poll_rests_and_then_sleeps_and_a_press_wakes_it() {
        let mut pace = Pace::default();

        assert_eq!(
            after_quiet(&mut pace, QUIET_POLLS_BEFORE_RESTING - 1),
            POLL_INTERVAL
        );
        assert_eq!(after_quiet(&mut pace, 1), RESTING_POLL_INTERVAL);
        assert_eq!(
            after_quiet(
                &mut pace,
                QUIET_POLLS_BEFORE_SLEEPING - QUIET_POLLS_BEFORE_RESTING
            ),
            ASLEEP_POLL_INTERVAL
        );

        pace.pressed();

        assert_eq!(after_quiet(&mut pace, 1), POLL_INTERVAL);
    }

    #[test]
    fn a_press_ends_the_wait_and_one_nobody_waits_for_ends_the_next_and_no_other() {
        let presses = Presses::default();
        let heard = presses.heard();

        let looked_at = |heard| {
            pin!(waited(pending(), heard)).poll(&mut Context::from_waker(std::task::Waker::noop()))
        };

        presses.press();

        assert_eq!(looked_at(heard), Ready::Ready(Woken::ByAPress));

        presses.press();
        presses.press();

        assert_eq!(looked_at(presses.heard()), Ready::Ready(Woken::ByAPress));
        assert_eq!(looked_at(presses.heard()), Ready::Pending);
    }

    #[test]
    fn a_wait_whose_press_was_let_go_still_ends_on_its_timer() {
        let (press, heard) = oneshot::channel::<()>();

        drop(press);

        let mut woken = pin!(waited(std::future::ready(()), heard));

        assert_eq!(
            woken
                .as_mut()
                .poll(&mut Context::from_waker(std::task::Waker::noop())),
            Ready::Ready(Woken::ByTheTimer)
        );
    }
}
