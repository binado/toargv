//! `-j`: run the expansions and show what happens.

use std::process::ExitStatus;

use vai_template::Expansion;

use crate::error::Error;
use crate::job;
use crate::style;
use crate::ui::{self, Progress, Stream};
use vai_exec::{Finished, Mode, Observer, Outcome};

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

/// Runs each expansion as a command, up to the requested number at once.
///
/// Output is streamed with each line prefixed by its command's label, or with
/// `--progress` replaced by a spinner per command.
pub fn execute(expansions: &[Expansion], run: crate::cli::Run) -> Result<Exit, Error> {
    let jobs = expansions
        .iter()
        .map(job::job)
        .collect::<Result<Vec<_>, _>>()?;
    let crate::cli::Run { options, progress } = run;

    let Mode::Parallel {
        log_dir, cancel, ..
    } = &options.mode
    else {
        unreachable!("the CLI always runs commands through the worker pool");
    };
    install_signal_handler(cancel);
    if progress && log_dir.is_none() {
        style::warning(
            "no log directory set, command output is discarded; use --log-dir to keep it",
        );
    }

    let observer: Box<dyn Observer> = if progress {
        Box::new(Progress::new())
    } else {
        Box::new(Stream::new())
    };
    let report = vai_exec::run(jobs, &options, observer.as_ref())?;
    // Release the spinners before anything else is written to stderr.
    drop(observer);

    let interrupted = report.outcome == Outcome::Interrupted;
    if !interrupted {
        ui::report_failures(&report.finished, progress);
        let failed = report.finished.iter().any(Finished::failed);
        if progress && report.run_dir.is_none() && failed {
            ui::discarded_hint();
        }
    }
    if let Some(dir) = &report.run_dir {
        eprintln!("logs: {}/", dir.display());
    }

    if interrupted {
        return Ok(Exit::Interrupted);
    }
    // Only the first failure is returned; the others were listed above.
    match report.finished.into_iter().find(Finished::failed) {
        None => Ok(Exit::Success),
        Some(first) => match first.result {
            Ok(status) => Ok(Exit::Failed(status)),
            Err(error) => Err(error.into()),
        },
    }
}

/// The first SIGINT, SIGTERM or SIGHUP stops new commands and terminates the
/// running ones; the next one kills them and exits.
fn install_signal_handler(cancel: &vai_exec::Cancel) {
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
