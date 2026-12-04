use std::fs::File;
use std::io::{BufRead, BufReader, Read, Write};
use std::num::NonZeroUsize;
use std::path::Path;
use std::process::{ExitStatus, Stdio};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;
use std::time::Instant;

use super::cancel::{Cancel, Registry};
use super::logs::{create_log, create_run_dir};
use super::pool::{lock, run_pool};
use super::{
    Capture, Error, Event, Finished, Observer, Outcome, Prepared, Report, Stream, spawn_error,
};

/// How a parallel run is carried out.
pub(super) struct Settings<'a> {
    pub workers: NonZeroUsize,
    pub capture: Capture,
    pub log_dir: Option<&'a Path>,
    pub keep_going: bool,
    pub cancel: &'a Cancel,
}

/// Runs up to `workers` jobs at once.
///
/// Standard input is closed for every command. Without `keep_going`, the first
/// failure stops new commands from starting and running ones are left to
/// finish. "First" is completion order. A [`Cancel`] terminates the running
/// commands' process groups and yields [`Outcome::Interrupted`].
pub(super) fn run(
    mut jobs: Vec<Prepared>,
    settings: &Settings<'_>,
    observer: &dyn Observer,
) -> Result<Report, Error> {
    let run_dir = settings.log_dir.map(create_run_dir).transpose()?;
    let width = jobs.len().to_string().len();
    if let Some(dir) = &run_dir {
        for job in &mut jobs {
            job.log = Some(dir.join(format!("{:0width$}.log", job.id + 1)));
        }
    }

    let registry = settings.cancel.registry();
    // Belongs to this run alone, so a failure here cannot stop a later run
    // that reuses the same `Cancel`.
    let failed = AtomicBool::new(false);
    let stopped = || failed.load(Ordering::SeqCst) || registry.is_interrupted();
    let stop_if = |failure: bool| {
        if failure && !settings.keep_going {
            failed.store(true, Ordering::SeqCst);
        }
    };
    let finished = run_pool(settings.workers, jobs.into_iter(), stopped, |job| {
        let done = job.run(settings.capture, observer, registry, &|status| {
            stop_if(!status.success());
        });
        stop_if(done.failed());
        done
    });

    // After `Cancel::terminate`, waits out the grace period for every group,
    // grandchildren included. Otherwise this returns at once.
    registry.settle();
    let outcome = if registry.is_interrupted() {
        Outcome::Interrupted
    } else if finished.iter().any(Finished::failed) {
        Outcome::Failed
    } else {
        Outcome::Success
    };
    Ok(Report {
        outcome,
        finished,
        run_dir,
    })
}

/// The most bytes buffered for one line. A longer line is written in pieces:
/// the log gets them back to back, observers get one event each.
const MAX_LINE: u64 = 64 * 1024;

/// Where a command's lines go: the observer, and its log file.
struct Sink<'a> {
    id: usize,
    observer: &'a dyn Observer,
    log: Option<Mutex<File>>,
}

impl Sink<'_> {
    /// Passes on one raw line, which may lack its newline at end of input.
    ///
    /// Write errors are ignored: the reader must keep draining the pipe or the
    /// child would block on it.
    fn write(&self, stream: Stream, line: &[u8]) {
        if let Some(log) = &self.log {
            let _ = lock(log).write_all(line);
        }
        self.observer.event(Event::Output {
            id: self.id,
            stream,
            line,
        });
    }

    fn pump(&self, stream: Stream, source: impl Read) {
        let mut reader = BufReader::new(source);
        let mut line = Vec::new();
        loop {
            line.clear();
            match (&mut reader).take(MAX_LINE).read_until(b'\n', &mut line) {
                Ok(0) | Err(_) => break,
                Ok(_) => self.write(stream, &line),
            }
        }
    }
}

impl Prepared {
    /// Runs the command. With [`Capture::Lines`], `on_exit` hears its status as
    /// soon as it exits, possibly before its output is drained.
    fn run(
        mut self,
        capture: Capture,
        observer: &dyn Observer,
        registry: &Registry,
        on_exit: &dyn Fn(&ExitStatus),
    ) -> Finished {
        observer.event(Event::Started {
            id: self.id,
            line: &self.line,
            label: self.label.as_deref(),
            log: self.log.as_deref(),
        });
        let started = Instant::now();
        let result = match capture {
            Capture::Lines => self.lines(observer, registry, on_exit),
            Capture::Log => self.log_output(registry),
        };
        let elapsed = started.elapsed();
        observer.event(Event::Finished {
            id: self.id,
            result: &result,
            elapsed,
        });
        Finished {
            line: self.line,
            log: self.log,
            result,
            elapsed,
        }
    }

    fn create_log(&self) -> Result<Option<File>, Error> {
        self.log
            .as_deref()
            .map(|path| create_log(path, &self.line))
            .transpose()
    }

    /// Sends both streams to the log, or discards them without one.
    fn log_output(&mut self, registry: &Registry) -> Result<ExitStatus, Error> {
        let (stdout, stderr) = match self.create_log()? {
            Some(file) => {
                let stderr = file.try_clone().map_err(|source| Error::Log {
                    path: self.log.clone().unwrap_or_default(),
                    source,
                })?;
                (Stdio::from(file), Stdio::from(stderr))
            }
            None => (Stdio::null(), Stdio::null()),
        };
        self.command
            .stdin(Stdio::null())
            .stdout(stdout)
            .stderr(stderr);
        registry
            .spawn(&mut self.command)
            .and_then(|mut child| {
                let status = child.wait();
                registry.reaped();
                status
            })
            .map_err(|source| spawn_error(&self.command, source))
    }

    /// Reads both outputs until they close, which a background process that
    /// inherited them can delay past the child's exit; `on_exit` hears the
    /// status as soon as the child exits.
    fn lines(
        &mut self,
        observer: &dyn Observer,
        registry: &Registry,
        on_exit: &dyn Fn(&ExitStatus),
    ) -> Result<ExitStatus, Error> {
        let sink = Sink {
            id: self.id,
            observer,
            log: self.create_log()?.map(Mutex::new),
        };

        self.command
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        let mut child = registry
            .spawn(&mut self.command)
            .map_err(|source| spawn_error(&self.command, source))?;
        let stdout = child.stdout.take().expect("stdout is piped");
        let stderr = child.stderr.take().expect("stderr is piped");

        // The readers end at end of file, so waiting cannot block on a full pipe.
        let status = thread::scope(|scope| {
            scope.spawn(|| sink.pump(Stream::Stdout, stdout));
            scope.spawn(|| sink.pump(Stream::Stderr, stderr));
            let status = child.wait();
            registry.reaped();
            if let Ok(status) = &status {
                on_exit(status);
            }
            status
        });
        status.map_err(|source| spawn_error(&self.command, source))
    }
}
