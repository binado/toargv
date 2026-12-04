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
    /// `-j 1` runs them one at a time in your terminal. With more, or with --progress,
    /// each output line is prefixed with its label.
    #[arg(short = 'j', long, value_name = "N")]
    pub jobs: Option<NonZeroUsize>,

    /// Show a spinner per command instead of streaming output (--jobs only).
    ///
    /// Output is not shown: it goes to the logs given by --log-dir, else it is discarded.
    #[arg(long, short = 'p', requires = "jobs", conflicts_with = "check")]
    pub progress: bool,

    /// Also write each command's raw output under this directory (-j above 1 or --progress).
    ///
    /// Passing the flag without them is an error; the environment variable is ignored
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

/// How [`Mode::Run`] runs the commands.
#[derive(Debug)]
pub struct Run {
    /// What the runner does.
    pub options: Options,
    /// Show spinners instead of streaming the output.
    pub progress: bool,
}

impl Cli {
    /// Parses the process arguments, exiting with a usage error on a bad combination.
    pub fn parse_args() -> Self {
        let mut command = Self::command();
        let matches = command.clone().get_matches();
        let cli = Self::from_arg_matches(&matches).unwrap_or_else(|error| error.exit());
        let explicit_log_dir = matches.value_source("log_dir") == Some(ValueSource::CommandLine);
        if explicit_log_dir && !cli.runs_in_parallel() {
            command
                .error(
                    ErrorKind::ArgumentConflict,
                    "--log-dir needs -j above 1 or --progress; `-j 1` runs in your terminal",
                )
                .exit();
        }
        cli
    }

    fn runs_in_parallel(&self) -> bool {
        self.jobs
            .is_some_and(|workers| workers.get() > 1 || self.progress)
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
        let mode = if !self.runs_in_parallel() {
            vai_exec::Mode::Sequential
        } else {
            vai_exec::Mode::Parallel {
                workers,
                capture: if self.progress {
                    Capture::Log
                } else {
                    Capture::Lines
                },
                log_dir: self.log_dir.clone(),
                cancel: Cancel::new(),
            }
        };
        Run {
            options: Options {
                keep_going: self.keep_going,
                mode,
            },
            progress: self.progress,
        }
    }
}
