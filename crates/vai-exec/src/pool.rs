//! A bounded pool of worker threads that drains a queue of jobs.
//!
//! It knows nothing about commands, output or signals: callers decide what a
//! job is and when to stop.

use std::num::NonZeroUsize;
use std::sync::{Mutex, MutexGuard};
use std::thread;

/// Runs `work` on every job from `jobs`, on at most `workers` threads, and
/// returns the results in completion order.
///
/// A worker takes the next job only while `stopped` is false, so jobs left in
/// the queue once it turns true never run.
pub fn run_pool<J, R>(
    workers: NonZeroUsize,
    jobs: impl ExactSizeIterator<Item = J> + Send,
    stopped: impl Fn() -> bool + Sync,
    work: impl Fn(J) -> R + Sync,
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
                while !stopped() {
                    let Some(job) = lock(&queue).next() else {
                        break;
                    };
                    let result = work(job);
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
