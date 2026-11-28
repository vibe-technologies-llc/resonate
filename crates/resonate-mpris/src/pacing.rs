use std::time::Duration;

use parking_lot::{Condvar, Mutex};

pub(crate) const POLL: Duration = Duration::from_millis(200);

const RESTING_POLL: Duration = Duration::from_secs(1);

const QUIET_POLLS_BEFORE_RESTING: u32 = 5;

#[derive(Default)]
pub(crate) struct Nudge {
    nudged: Mutex<bool>,
    woken: Condvar,
}

impl Nudge {
    pub(crate) fn nudge(&self) {
        *self.nudged.lock() = true;
        self.woken.notify_all();
    }

    pub(crate) fn waited(&self, within: Duration) -> Waited {
        let mut nudged = self.nudged.lock();

        if !*nudged {
            let _ = self.woken.wait_for(&mut nudged, within);
        }
        if std::mem::take(&mut *nudged) {
            Waited::Nudged
        } else {
            Waited::Out
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Waited {
    Out,
    Nudged,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Seen {
    Sounding,
    Moved,
    Still,
}

#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Pace {
    still: u32,
}

impl Pace {
    pub(crate) fn after(&mut self, seen: Seen, waited: Waited) -> Duration {
        self.still = match (seen, waited) {
            (Seen::Still, Waited::Out) => self.still.saturating_add(1),
            _ => 0,
        };

        if self.still < QUIET_POLLS_BEFORE_RESTING {
            POLL
        } else {
            RESTING_POLL
        }
    }
}

#[cfg(test)]
mod tests {
    use std::{sync::Arc, thread, time::Instant};

    use super::*;

    #[test]
    fn a_player_that_sounds_or_moves_is_polled_at_the_poll_and_a_still_one_rests() {
        let mut pace = Pace::default();

        for _ in 0..QUIET_POLLS_BEFORE_RESTING - 1 {
            assert_eq!(pace.after(Seen::Still, Waited::Out), POLL);
        }

        assert_eq!(pace.after(Seen::Still, Waited::Out), RESTING_POLL);
        assert_eq!(pace.after(Seen::Moved, Waited::Out), POLL);

        for _ in 0..QUIET_POLLS_BEFORE_RESTING {
            pace.after(Seen::Still, Waited::Out);
        }

        assert_eq!(pace.after(Seen::Still, Waited::Nudged), POLL);
        assert_eq!(pace.after(Seen::Sounding, Waited::Out), POLL);
    }

    #[test]
    fn a_nudge_ends_a_wait_at_once_and_one_given_before_the_wait_is_kept_for_it() {
        let nudge = Arc::new(Nudge::default());

        nudge.nudge();

        assert_eq!(nudge.waited(Duration::from_secs(10)), Waited::Nudged);
        assert_eq!(nudge.waited(Duration::from_millis(1)), Waited::Out);

        let nudging = Arc::clone(&nudge);
        let began = Instant::now();
        let nudger = thread::spawn(move || {
            thread::sleep(Duration::from_millis(20));
            nudging.nudge();
        });

        assert_eq!(nudge.waited(Duration::from_secs(10)), Waited::Nudged);
        assert!(began.elapsed() < Duration::from_secs(5));

        nudger.join().expect("the nudging thread");
    }
}
