use std::num::NonZeroUsize;
use std::path::PathBuf;

use clap::{Parser, ValueEnum};

use vai_exec::{Cancel, Capture, Options};

/// Parsed `vai` command-line arguments.
#[derive(Debug, Parser)]
#[command(
    name = "vai",
    version,
    styles = crate::style::help(),
    about = "Turn a TOML or JSON file, and inline lists, into commands",
    override_usage = "vai [CONFIG] [--json | --check | --exec [-n] [--keep-going] [-j <N> [--log-dir <DIR>]]] [-s <STRATEGY>] [-- <TEMPLATE>...]"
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
    #[arg(long, short = 'c', conflicts_with_all = ["dry_run", "exec"])]
    pub check: bool,

    /// Run each expanded command.
    #[arg(long)]
    pub exec: bool,

    /// Print the expanded commands as a JSON array of argument arrays.
    #[arg(long, conflicts_with_all = ["check", "exec", "dry_run", "keep_going", "jobs", "progress"])]
    pub json: bool,

    /// Print the --exec commands instead of running them.
    #[arg(short = 'n', long, requires = "exec")]
    pub dry_run: bool,

    /// Run every command even after one fails, then exit with the first failure's status.
    #[arg(long, requires = "exec", conflicts_with = "check")]
    pub keep_going: bool,

    /// Run up to N commands at once, prefixing each output line with its label.
    #[arg(
        short = 'j',
        long,
        value_name = "N",
        requires = "exec",
        conflicts_with = "check"
    )]
    pub jobs: Option<NonZeroUsize>,

    /// Show a spinner per command instead of streaming output (--jobs only).
    ///
    /// Output is not shown: it goes to the logs given by --log-dir, else it is discarded.
    #[arg(long, short = 'p', requires = "jobs", conflicts_with = "check")]
    pub progress: bool,

    /// Also write each command's raw output under this directory (--jobs only).
    ///
    /// Only used with --jobs; otherwise ignored, so the environment variable
    /// never makes an unrelated invocation fail.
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
    /// Render what [`Mode::Exec`] would execute as shell syntax.
    DryRun,
    /// Execute each command.
    Exec(Exec),
}

/// How [`Mode::Exec`] runs the commands.
#[derive(Debug)]
pub struct Exec {
    /// What the runner does.
    pub options: Options,
    /// Show spinners instead of streaming the output.
    pub progress: bool,
}

impl Cli {
    /// Resolves parsed flags into one mutually exclusive operating mode.
    pub fn mode(&self) -> Mode {
        if self.check {
            Mode::Check
        } else if self.dry_run {
            Mode::DryRun
        } else if self.exec {
            Mode::Exec(self.exec_options())
        } else if self.json {
            Mode::Json
        } else {
            Mode::Print
        }
    }

    fn exec_options(&self) -> Exec {
        let mode = match self.jobs {
            None => vai_exec::Mode::Sequential,
            Some(workers) => vai_exec::Mode::Parallel {
                workers,
                capture: if self.progress {
                    Capture::Log
                } else {
                    Capture::Lines
                },
                log_dir: self.log_dir.clone(),
                cancel: Cancel::new(),
            },
        };
        Exec {
            options: Options {
                keep_going: self.keep_going,
                mode,
            },
            progress: self.progress,
        }
    }
}
