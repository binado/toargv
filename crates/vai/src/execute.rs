//! `--exec`: run the expansions and show what happens.

use std::process::ExitStatus;

use vai::Expansion;

use crate::failure::Error;
use crate::job;
use crate::runner::{self, Finished, Mode, Observer, Outcome};
use crate::style;
use crate::ui::{self, Echo, Progress, Stream};

/// The shell convention for termination by SIGINT.
pub const INTERRUPTED: i32 = 130;

/// How the run ended, as far as the exit status is concerned.
#[derive(Debug)]
pub enum Exit {
    /// Every command that ran exited successfully.
    Success,
    /// A command exited unsuccessfully; this is the first such status.
    Failed(ExitStatus),
    /// The run was interrupted by Ctrl-C, SIGTERM or SIGHUP.
    Interrupted,
}

/// Runs each expansion as a command.
///
/// Sequentially, each command is echoed to standard error and inherits the
/// terminal. With `--jobs`, output is streamed with each line prefixed by its
/// command's label, or with `--progress` replaced by a spinner per command.
pub fn execute(expansions: &[Expansion], exec: crate::cli::Exec) -> Result<Exit, Error> {
    let jobs = expansions
        .iter()
        .map(job::job)
        .collect::<Result<Vec<_>, _>>()?;
    let crate::cli::Exec { options, progress } = exec;

    let parallel = match &options.mode {
        Mode::Sequential => None,
        Mode::Parallel { log_dir, .. } => Some(log_dir.is_some()),
    };
    if let Some(logged) = parallel {
        install_signal_handler(&options.cancel);
        if progress && !logged {
            style::warning(
                "no log directory set, command output is discarded; use --log-dir to keep it",
            );
        }
    }

    let observer: Box<dyn Observer> = match (&options.mode, progress) {
        (Mode::Sequential, _) => Box::new(Echo),
        (Mode::Parallel { .. }, true) => Box::new(Progress::new()),
        (Mode::Parallel { .. }, false) => Box::new(Stream::new()),
    };
    let report = runner::run(jobs, &options, observer.as_ref())?;
    // Release the spinners before anything else is written to stderr.
    drop(observer);

    let interrupted = report.outcome == Outcome::Interrupted;
    if parallel.is_some() && !interrupted {
        ui::report_failures(&report.finished, progress);
        let failed = report.finished.iter().any(Finished::failed);
        if progress && report.run_dir.is_none() && failed {
            ui::discarded_hint();
        }
    }
    if let Some(dir) = &report.run_dir {
        eprintln!("logs: {}/", dir.display());
    }

    match report.outcome {
        Outcome::Success => Ok(Exit::Success),
        Outcome::Interrupted => Ok(Exit::Interrupted),
        Outcome::Failed => {
            let mut failures = report.finished.into_iter().filter(Finished::failed);
            let first = failures.next().expect("a failed run has a failed command");
            // Only the first failure is returned. A parallel run listed the others above;
            // a sequential one shows a later spawn error here.
            if parallel.is_none() {
                for later in failures {
                    if let Err(error) = later.result {
                        style::error(error);
                    }
                }
            }
            match first.result {
                Ok(status) => Ok(Exit::Failed(status)),
                Err(error) => Err(error.into()),
            }
        }
    }
}

/// The first SIGINT, SIGTERM or SIGHUP stops new commands and terminates the
/// running ones; the next one kills them and exits.
fn install_signal_handler(cancel: &runner::Cancel) {
    use std::sync::atomic::{AtomicUsize, Ordering};

    let cancel = cancel.clone();
    let signals = AtomicUsize::new(0);
    // Without the handler, a signal keeps its default effect of ending vai at once.
    let _ = ctrlc::set_handler(move || {
        if signals.fetch_add(1, Ordering::SeqCst) == 0 {
            cancel.terminate();
        } else {
            cancel.kill();
            std::process::exit(INTERRUPTED);
        }
    });
}
