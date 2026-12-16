#[cfg(any(test, feature = "lab"))]
use std::sync::{
    Arc,
    atomic::{AtomicUsize, Ordering},
};
use std::{future::Future, thread};

use crossbeam_channel::{Receiver, SendError, Sender, unbounded};
use futures_channel::oneshot;
use gpui::Global;

const DRAWING_THREADS: usize = 2;

const DRAWING_THREAD: &str = "resonate-drawing";

type Job = Box<dyn FnOnce() + Send>;

#[derive(Clone)]
pub(crate) struct Drawer {
    jobs: Sender<Job>,
    #[cfg(any(test, feature = "lab"))]
    in_flight: Arc<AtomicUsize>,
}

#[cfg(any(test, feature = "lab"))]
struct Running(Arc<AtomicUsize>);

#[cfg(any(test, feature = "lab"))]
impl Drop for Running {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::Release);
    }
}

impl Global for Drawer {}

impl Drawer {
    pub(crate) fn new() -> Self {
        let (jobs, waiting) = unbounded::<Job>();

        for _ in 0..DRAWING_THREADS {
            let taken = waiting.clone();
            let spawned = thread::Builder::new()
                .name(DRAWING_THREAD.to_owned())
                .spawn(move || draw_until_dropped(&taken));

            if let Err(error) = spawned {
                tracing::warn!(%error, "a drawing thread could not be started");
            }
        }

        Self {
            jobs,
            #[cfg(any(test, feature = "lab"))]
            in_flight: Arc::new(AtomicUsize::new(0)),
        }
    }

    #[cfg(any(test, feature = "lab"))]
    pub(crate) fn is_idle(&self) -> bool {
        self.in_flight.load(Ordering::Acquire) == 0
    }

    pub(crate) fn draw<T, W>(&self, work: W) -> impl Future<Output = Option<T>> + use<T, W>
    where
        T: Send + 'static,
        W: FnOnce() -> T + Send + 'static,
    {
        let (drawn, landed) = oneshot::channel();
        #[cfg(any(test, feature = "lab"))]
        let running = {
            self.in_flight.fetch_add(1, Ordering::AcqRel);
            Running(Arc::clone(&self.in_flight))
        };

        let job: Job = Box::new(move || {
            #[cfg(any(test, feature = "lab"))]
            let _running = running;
            let _ = drawn.send(work());
        });

        if let Err(SendError(job)) = self.jobs.send(job) {
            job();
        }

        async move { landed.await.ok() }
    }
}

fn draw_until_dropped(jobs: &Receiver<Job>) {
    for job in jobs {
        job();
    }
}
