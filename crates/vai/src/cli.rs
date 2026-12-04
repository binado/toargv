use std::num::NonZeroUsize;
use std::path::PathBuf;

use clap::error::ErrorKind;
use clap::parser::ValueSource;
use clap::{CommandFactory, FromArgMatches, Parser, ValueEnum};

use vai_exec::{Cancel, Capture, Options};

/// Parsed `vai` command-line arguments.
#[derive(Debug, Parser)]
#[command(
    name = "vai",
    version,
    styles = crate::style::help(),
    about = "Turn a TOML or JSON file, and inline lists, into commands",
    override_usage = "vai [CONFIG] [--json | --check | -n | -j <N> [--keep-going] [--progress] [--log-dir <DIR>]] [-s <STRATEGY>] [-- <TEMPLATE>...]"
)]
pub struct Cli {
    /// TOML or JSON parameter file for `%{file:...}`, or `-` for standard input.
    ///
    /// A .toml or .json extension names the format; otherwise it is read from the content.
    pub config: Option<PathBuf>,

    /// How to combine two or more varying patterns.
    #[arg(short = 's', long, value_enum, value_name = "STRATEGY")]
    pub strategy: Option<Strategy>,

    /// Validate the template against the file, printing nothing.
    #[arg(long, short = 'c', conflicts_with_all = ["dry_run", "jobs"])]
    pub check: bool,

    /// Print the expanded commands as a JSON array of argument arrays.
    #[arg(long, conflicts_with_all = ["check", "dry_run", "keep_going", "jobs", "progress"])]
    pub json: bool,

    /// Print the commands that running would spawn, one per line, without running them.
    #[arg(short = 'n', long, conflicts_with = "check")]
    pub dry_run: bool,

    /// Run every command even after one fails, then exit with the first failure's status.
    #[arg(long, requires = "jobs", conflicts_with = "check")]
    pub keep_going: bool,

    /// Run the commands, up to N at once.
    ///
    /// `-j 1` runs them one at a time; the output has the same form for every N.
    #[arg(short = 'j', long, value_name = "N")]
    pub jobs: Option<NonZeroUsize>,

    /// Show a spinner per command instead of its output (--jobs only).
    ///
    /// Output is not shown: it goes to the logs given by --log-dir, else it is discarded.
    #[arg(long, short = 'p', requires = "jobs", conflicts_with = "check")]
    pub progress: bool,

    /// Also write each command's raw output under this directory (-j only).
    ///
    /// Passing the flag without -j is an error; the environment variable is ignored
    /// there, so it never makes an unrelated invocation fail.
    #[arg(long, value_name = "DIR", env = "VAI_LOG_DIR")]
    pub log_dir: Option<PathBuf>,

    /// Command template. The first `--` ends vai's options.
    #[arg(last = true, value_name = "TEMPLATE")]
    pub template: Vec<String>,
}

/// How the command line asks to combine varying patterns.
#[derive(Clone, Copy, Debug, ValueEnum)]
pub enum Strategy {
    /// Pair patterns by object key or array index.
    Loop,
    /// Cross patterns, with the last one varying fastest.
    Matrix,
}

impl From<Strategy> for vai_template::Strategy {
    fn from(strategy: Strategy) -> Self {
        match strategy {
            Strategy::Loop => Self::Loop,
            Strategy::Matrix => Self::Matrix,
        }
    }
}

/// What a parsed invocation asks for, with the flag combinations already resolved.
#[derive(Debug)]
pub enum Mode {
    /// Validate expansion without producing output.
    Check,
    /// Render each command as shell syntax.
    Print,
    /// Render the expanded argument vectors as JSON.
    Json,
    /// Render what [`Mode::Run`] would execute as shell syntax.
    DryRun,
    /// Execute each command.
    Run(Run),
}

/// How [`Mode::Run`] runs the commands: always through the worker pool.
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
            keep_going: self.keep_going,
            mode: vai_exec::Mode::Parallel {
                workers: self.workers,
                capture: if self.progress {
                    Capture::Log
                } else {
                    Capture::Lines
                },
                log_dir: self.log_dir.clone(),
                cancel: self.cancel.clone(),
            },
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
    /// Parses the process arguments, exiting with a usage error on a bad combination.
    pub fn parse_args() -> Self {
        let mut command = Self::command();
        let matches = command.clone().get_matches();
        let cli = Self::from_arg_matches(&matches).unwrap_or_else(|error| error.exit());
        let explicit_log_dir = matches.value_source("log_dir") == Some(ValueSource::CommandLine);
        if explicit_log_dir && cli.jobs.is_none() {
            command
                .error(ErrorKind::ArgumentConflict, "--log-dir needs -j")
                .exit();
        }
        cli
    }

    /// Resolves parsed flags into one mutually exclusive operating mode.
    pub fn mode(&self) -> Mode {
        if self.check {
            Mode::Check
        } else if self.dry_run {
            Mode::DryRun
        } else if let Some(workers) = self.jobs {
            Mode::Run(self.run_options(workers))
        } else if self.json {
            Mode::Json
        } else {
            Mode::Print
        }
    }

    fn run_options(&self, workers: NonZeroUsize) -> Run {
        Run {
            workers,
            keep_going: self.keep_going,
            progress: self.progress,
            log_dir: self.log_dir.clone(),
            cancel: Cancel::new(),
        }
    }
}
