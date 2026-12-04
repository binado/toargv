//! Run commands on a pool of workers, and observe what happens.
//!
//! [`run`] takes the commands and tells an [`Observer`] about each one through
//! [`Event`]s. It decides nothing about presentation: whoever
//! calls it shows the events however it likes. Commands are spawned directly,
//! never through a shell; [`render_shell`] and [`render_command`] show one as
//! shell syntax.
#![warn(missing_docs)]
#![forbid(unsafe_code)]

mod cancel;
mod error;
mod logs;
mod parallel;
mod pool;
mod render;

use std::num::NonZeroUsize;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitStatus};
use std::time::Duration;

pub use cancel::Cancel;
pub use error::Error;
pub use render::{render_command, render_shell};

/// Which of the child's streams a line came from.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Stream {
    /// Standard output.
    Stdout,
    /// Standard error.
    Stderr,
}

/// Something that happened during a run. `id` is the index of the command.
#[derive(Debug)]
#[non_exhaustive]
pub enum Event<'a> {
    /// The job is about to start.
    Started {
        /// Index of the job.
        id: usize,
        /// The command rendered as shell syntax.
        line: &'a str,
        /// The file that will hold the job's output, with a log directory.
        log: Option<&'a Path>,
    },
    /// The job wrote a line, as raw bytes. A line longer than 64 KiB arrives
    /// in pieces, one event each, and the last piece of the output may lack
    /// its newline. Only [`Capture::Lines`] emits it.
    Output {
        /// Index of the job.
        id: usize,
        /// The stream the line came from.
        stream: Stream,
        /// The line.
        line: &'a [u8],
    },
    /// The job ended, could not be started, or its log could not be written.
    Finished {
        /// Index of the job.
        id: usize,
        /// The exit status, or why there is none.
        result: &'a Result<ExitStatus, Error>,
        /// How long the job took.
        elapsed: Duration,
    },
}

/// Receives the [`Event`]s of a run.
///
/// A run calls it from several threads at once, so events of
/// different jobs interleave; those of one job arrive in order, except that
/// [`Event::Output`] lines of the two streams are unordered.
pub trait Observer: Sync {
    /// Handles one event.
    fn event(&self, event: Event<'_>);
}

impl<F> Observer for F
where
    F: Fn(Event<'_>) + Sync,
{
    fn event(&self, event: Event<'_>) {
        self(event);
    }
}

/// What a run does with each command's output.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Capture {
    /// Reads it line by line into [`Event::Output`], and into the log if any.
    Lines,
    /// Writes it straight to the log, or discards it without one. There are
    /// no [`Event::Output`] events.
    Log,
}

/// How [`run`] runs the jobs: up to `workers` at once, with standard input
/// closed.
///
/// On unix every job leads its own process group. With `log_dir`, each job's
/// raw output is written to `<log_dir>/<UTC time>/<n>.log`, `n` counting from 1
/// and zero-padded to the width of the job count; its first line is `$ ` and
/// the rendered command.
#[derive(Clone, Debug)]
pub struct Options {
    /// How many jobs may run at once. With one, they run in order.
    pub workers: NonZeroUsize,
    /// Run every job even after one fails. Otherwise the first failure stops
    /// new jobs from starting, and the running ones are left to finish.
    pub keep_going: bool,
    /// What happens to the output.
    pub capture: Capture,
    /// The directory that holds the per-run log directories.
    pub log_dir: Option<PathBuf>,
    /// Lets another thread end the run.
    pub cancel: Cancel,
}

/// How a run ended.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Outcome {
    /// Every job that ran exited successfully.
    Success,
    /// A job failed: see [`Report::finished`].
    Failed,
    /// The run was ended through its [`Cancel`].
    Interrupted,
}

/// A job that ended.
#[derive(Debug)]
pub struct Finished {
    /// The command rendered as shell syntax.
    pub line: String,
    /// The file that holds its output, if it was logged.
    pub log: Option<PathBuf>,
    /// The exit status, or why there is none.
    pub result: Result<ExitStatus, Error>,
    /// How long it took.
    pub elapsed: Duration,
}

impl Finished {
    /// Whether the job could not start or did not exit successfully.
    pub fn failed(&self) -> bool {
        !matches!(&self.result, Ok(status) if status.success())
    }
}

/// What a run did.
#[derive(Debug)]
pub struct Report {
    /// How the run ended.
    pub outcome: Outcome,
    /// The jobs that ended, in the order they ended. Jobs that never started
    /// are absent.
    pub finished: Vec<Finished>,
    /// The directory that holds this run's logs.
    pub run_dir: Option<PathBuf>,
}

/// Runs `commands` as `options` say, telling `observer` what happens. Each
/// is spawned directly, never through a shell.
///
/// Every command is rendered before the first one starts, so a command that
/// cannot be shown as shell syntax runs nothing. A NUL byte is the exception:
/// [`Command`] hides it from rendering and fails only at spawn, so callers
/// that may pass one should check the arguments with [`render_shell`] before
/// building the command. A command that cannot be started, or whose log
/// cannot be written, is a failed [`Finished`], not an error here.
///
/// # Errors
///
/// Returns [`Error::Unquotable`] for an argument that cannot be rendered, and
/// [`Error::Log`] when the run's log directory cannot be created.
pub fn run(
    commands: Vec<Command>,
    options: &Options,
    observer: &dyn Observer,
) -> Result<Report, Error> {
    let prepared = commands
        .into_iter()
        .enumerate()
        .map(|(id, command)| {
            let line = render_command(&command)?;
            Ok(Prepared {
                id,
                command,
                line,
                log: None,
            })
        })
        .collect::<Result<Vec<_>, Error>>()?;
    parallel::run(prepared, options, observer)
}

/// A command with its rendering.
struct Prepared {
    id: usize,
    command: Command,
    line: String,
    log: Option<PathBuf>,
}

fn spawn_error(command: &Command, source: std::io::Error) -> Error {
    Error::Execute {
        program: command.get_program().to_string_lossy().into_owned(),
        source,
    }
}

#[cfg(doctest)]
#[doc = include_str!("../README.md")]
mod readme {}
