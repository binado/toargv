use std::process::ExitStatus;
use std::time::Instant;

use super::{Error, Event, Finished, Observer, Outcome, Prepared, Report, spawn_error};

/// Runs each job in order with inherited standard streams.
pub(super) fn run(jobs: Vec<Prepared>, keep_going: bool, observer: &dyn Observer) -> Report {
    let mut finished = Vec::with_capacity(jobs.len());
    for mut job in jobs {
        observer.event(Event::Started {
            id: job.id,
            line: &job.line,
            label: job.label.as_deref(),
            log: None,
        });
        let started = Instant::now();
        let result: Result<ExitStatus, Error> = job
            .command
            .status()
            .map_err(|source| spawn_error(&job.command, source));
        let elapsed = started.elapsed();
        observer.event(Event::Finished {
            id: job.id,
            result: &result,
            elapsed,
        });
        let done = Finished {
            line: job.line,
            log: None,
            result,
            elapsed,
        };
        let failed = done.failed();
        finished.push(done);
        if failed && !keep_going {
            break;
        }
    }
    let outcome = if finished.iter().any(Finished::failed) {
        Outcome::Failed
    } else {
        Outcome::Success
    };
    Report {
        outcome,
        finished,
        run_dir: None,
    }
}
