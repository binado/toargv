//! A bounded pool of worker threads that drains a queue of jobs.
//!
//! It knows nothing about commands, output or signals: callers decide what a
//! job is and when to stop.

use std::num::NonZeroUsize;
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::thread;

const RUNNING: u8 = 0;
const STOPPING: u8 = 1;
const INTERRUPTED: u8 = 2;

/// Shared state that tells workers to stop taking jobs.
///
/// It has two levels, and a level never goes back down. [`Stop::request`]
/// means "start nothing new"; [`Stop::interrupt`] also means "end what is
/// running", which the pool leaves to the caller.
#[derive(Clone, Debug, Default)]
pub struct Stop(Arc<AtomicU8>);

impl Stop {
    pub fn new() -> Self {
        Self::default()
    }

    /// Asks workers to take no further jobs.
    pub fn request(&self) {
        self.0.fetch_max(STOPPING, Ordering::SeqCst);
    }

    /// Asks workers to take no further jobs and running work to end. Returns
    /// whether this run had already been interrupted.
    pub fn interrupt(&self) -> bool {
        self.0.fetch_max(INTERRUPTED, Ordering::SeqCst) == INTERRUPTED
    }

    /// Whether no further jobs should start.
    pub fn is_set(&self) -> bool {
        self.0.load(Ordering::SeqCst) != RUNNING
    }

    /// Whether running work should end.
    pub fn is_interrupted(&self) -> bool {
        self.0.load(Ordering::SeqCst) == INTERRUPTED
    }
}

/// Runs `work` on every job from `jobs`, on at most `workers` threads, and
/// returns the results in completion order.
///
/// A worker takes the next job only while `stop` is not set, so jobs left in
/// the queue when it is set never run. `work` receives `stop` so it can set it
/// as soon as it knows the run should end.
pub fn run_pool<J, R>(
    workers: NonZeroUsize,
    jobs: impl ExactSizeIterator<Item = J> + Send,
    stop: &Stop,
    work: impl Fn(J, &Stop) -> R + Sync,
) -> Vec<R>
where
    R: Send,
{
    let total = jobs.len();
    let queue = Mutex::new(jobs);
    let results = Mutex::new(Vec::with_capacity(total));
    thread::scope(|scope| {
        for _ in 0..workers.get().min(total) {
            scope.spawn(|| {
                while !stop.is_set() {
                    let Some(job) = lock(&queue).next() else {
                        break;
                    };
                    let result = work(job, stop);
                    lock(&results).push(result);
                }
            });
        }
    });
    results.into_inner().unwrap_or_else(|e| e.into_inner())
}

/// Locks a mutex, ignoring poisoning: the data stays usable after a panic.
pub fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|e| e.into_inner())
}
