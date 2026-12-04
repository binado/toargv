use std::num::NonZeroUsize;
use std::path::{Path, PathBuf};

use clap::Parser;

use vai_exec::{Cancel, Capture, Options};

/// Parsed `vai` command-line arguments.
#[derive(Debug, Parser)]
#[command(
    name = "vai",
    version,
    styles = crate::style::help(),
    about = "Run commands read as JSON Lines, one argv array per line",
    override_usage = "vai [INPUT] [-j <N>] [--keep-going] [--progress] [--log-dir <DIR>]"
)]
pub struct Cli {
    /// JSON Lines file of commands, one array of strings per line. Absent or `-`
    /// reads standard input.
    ///
    /// The first string of each array is the program and the rest are its
    /// arguments; it is run directly, never through a shell. Blank lines are skipped.
    #[arg(value_name = "INPUT")]
    pub input: Option<PathBuf>,

    /// Run up to N commands at once.
    ///
    /// The default, 1, runs them one at a time, in order; the output has the same
    /// form for every N.
    #[arg(short = 'j', long, value_name = "N", default_value = "1")]
    pub jobs: NonZeroUsize,

    /// Run every command even after one fails, then exit with the first failure's status.
    #[arg(long)]
    pub keep_going: bool,

    /// Show a spinner per command instead of its output.
    ///
    /// Output is not shown: it goes to the logs given by --log-dir, else it is discarded.
    #[arg(long, short = 'p')]
    pub progress: bool,

    /// Also write each command's raw output under this directory.
    #[arg(long, value_name = "DIR", env = "VAI_LOG_DIR")]
    pub log_dir: Option<PathBuf>,
}

/// Where the commands are read from.
#[derive(Debug)]
pub enum Input<'a> {
    /// Standard input.
    Stdin,
    /// A file.
    File(&'a Path),
}

/// How the commands are run, with the flag combinations already resolved.
#[derive(Debug)]
pub struct Run {
    workers: NonZeroUsize,
    keep_going: bool,
    progress: bool,
    log_dir: Option<PathBuf>,
    cancel: Cancel,
}

impl Run {
    /// The runner's options, sharing this run's [`Cancel`].
    pub fn options(&self) -> Options {
        Options {
            workers: self.workers,
            keep_going: self.keep_going,
            capture: if self.progress {
                Capture::Log
            } else {
                Capture::Lines
            },
            log_dir: self.log_dir.clone(),
            cancel: self.cancel.clone(),
        }
    }

    /// Show spinners instead of the commands' output.
    pub fn progress(&self) -> bool {
        self.progress
    }

    /// Whether each command's output is also written to a log file.
    pub fn logs(&self) -> bool {
        self.log_dir.is_some()
    }

    /// Ends the run from another thread.
    pub fn cancel(&self) -> &Cancel {
        &self.cancel
    }
}

impl Cli {
    /// Where to read the commands: a path of `-`, like no path, is standard input.
    pub fn input(&self) -> Input<'_> {
        match self.input.as_deref() {
            None => Input::Stdin,
            Some(path) if path == Path::new("-") => Input::Stdin,
            Some(path) => Input::File(path),
        }
    }

    /// Resolves the parsed flags into how the commands run.
    pub fn mode(&self) -> Run {
        Run {
            workers: self.jobs,
            keep_going: self.keep_going,
            progress: self.progress,
            log_dir: self.log_dir.clone(),
            cancel: Cancel::new(),
        }
    }
}
