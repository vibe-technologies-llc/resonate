use std::{
    sync::atomic::{AtomicBool, Ordering},
    time::Duration,
};

use parking_lot::{Condvar, Mutex};

const CANCELLATION_IS_LOOKED_FOR_EVERY: Duration = Duration::from_secs(1);

static ACTIVE: AtomicBool = AtomicBool::new(false);
static WAITERS: Mutex<()> = Mutex::new(());
static CHANGED: Condvar = Condvar::new();

pub fn report(active: bool) {
    if ACTIVE.swap(active, Ordering::AcqRel) != active {
        let _waiters = WAITERS.lock();

        CHANGED.notify_all();
    }
}

pub fn is_active() -> bool {
    ACTIVE.load(Ordering::Acquire)
}

pub fn wait(stopped: &(dyn Fn() -> bool + Sync)) {
    while is_active() && !stopped() {
        let mut waiters = WAITERS.lock();

        if is_active() {
            CHANGED.wait_for(&mut waiters, CANCELLATION_IS_LOOKED_FOR_EVERY);
        }
    }
}

#[cfg(test)]
mod tests {
    use std::{
        sync::{
            Arc,
            atomic::{AtomicBool, AtomicUsize, Ordering},
            mpsc,
        },
        thread,
        time::Instant,
    };

    use super::*;

    #[test]
    fn gaming_holds_background_work_until_resumed_and_cancellation_releases_it() {
        report(true);

        let (sent, received) = mpsc::channel();
        let worker = thread::spawn(move || {
            wait(&|| false);
            sent.send(()).expect("the receiver stays open");
        });

        assert!(received.recv_timeout(Duration::from_millis(150)).is_err());

        report(false);
        received
            .recv_timeout(Duration::from_secs(2))
            .expect("work resumes");
        worker.join().expect("the worker returns");
        report(true);
        wait(&|| true);
        report(false);
    }

    #[test]
    fn a_wait_sleeps_until_the_game_ends_and_a_report_releases_it_at_once() {
        report(true);

        let looked = Arc::new(AtomicUsize::new(0));
        let counted = Arc::clone(&looked);
        let (sent, received) = mpsc::channel();

        let worker = thread::spawn(move || {
            wait(&|| {
                counted.fetch_add(1, Ordering::Relaxed);
                false
            });
            sent.send(Instant::now()).expect("the receiver stays open");
        });

        thread::sleep(Duration::from_millis(400));

        assert!(looked.load(Ordering::Relaxed) <= 2);

        let ended = Instant::now();

        report(false);

        let resumed = received
            .recv_timeout(Duration::from_secs(2))
            .expect("work resumes");

        worker.join().expect("the worker returns");

        assert!(resumed.duration_since(ended) < Duration::from_millis(200));
    }

    #[test]
    fn a_cancellation_releases_a_wait_within_the_slice_it_is_looked_for_in() {
        report(true);

        let cancelled = Arc::new(AtomicBool::new(false));
        let flag = Arc::clone(&cancelled);
        let (sent, received) = mpsc::channel();

        let worker = thread::spawn(move || {
            wait(&|| flag.load(Ordering::Relaxed));
            sent.send(Instant::now()).expect("the receiver stays open");
        });

        thread::sleep(Duration::from_millis(100));

        let cancelled_at = Instant::now();

        cancelled.store(true, Ordering::Relaxed);

        let released = received
            .recv_timeout(Duration::from_secs(3))
            .expect("the wait ends");

        worker.join().expect("the worker returns");

        assert!(released.duration_since(cancelled_at) <= CANCELLATION_IS_LOOKED_FOR_EVERY * 2);

        report(false);
    }
}
