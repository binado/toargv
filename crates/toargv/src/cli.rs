use std::ffi::OsString;
use std::path::PathBuf;

use clap::Parser;

use crate::load::Format;

/// Parsed `toargv` command-line arguments.
#[derive(Debug, Parser)]
#[command(
    name = "toargv",
    version,
    about = "Turn a TOML or JSON file into a command line",
    override_usage = "toargv [CONFIG] [--format <FORMAT>] \
        [--check | --run | --exec <PROGRAM> [-n]] [-- <EXTRA>...]"
)]
pub struct Cli {
    /// TOML or JSON file describing the command, or `-` for standard input
    #[arg(env = "KNF_CONFIG_PATH", hide_env_values = true)]
    pub config: PathBuf,

    /// Configuration format, overriding the file extension
    #[arg(long, value_enum)]
    pub format: Option<Format>,

    /// Validate the configuration and extra arguments, printing nothing
    #[arg(long, short = 'c', conflicts_with_all = ["dry_run", "exec", "run"])]
    pub check: bool,

    // clap waives dry_run's `requires` when exec conflicts with a present flag, so
    // the dry_run conflict must be explicit or `--run -n` would run the command.
    /// Run the configuration's `command`
    #[arg(long, conflicts_with_all = ["dry_run", "exec"])]
    pub run: bool,

    /// Program to run with the arguments, if the configuration has no `command`
    #[arg(long, short = 'e', value_name = "PROGRAM")]
    pub exec: Option<OsString>,

    /// Print the --exec command instead of running it
    #[arg(short = 'n', long, requires = "exec")]
    pub dry_run: bool,

    /// Arguments to pass through after the options
    #[arg(last = true, value_name = "EXTRA")]
    pub extra: Vec<String>,
}

/// What a parsed invocation asks for, with the flag combinations already resolved.
#[derive(Debug)]
pub enum Mode<'a> {
    /// Validate expansion without producing output.
    Check,
    /// Render the command as shell syntax without executing a process.
    Print {
        /// Program to print ahead of the arguments for a dry run.
        program: Option<&'a OsString>,
    },
    /// Execute the configuration's own command.
    Run,
    /// Execute a program with the arguments appended.
    Exec {
        /// Program receiving the arguments.
        program: &'a OsString,
    },
}

impl Cli {
    /// Resolves parsed flags into one mutually exclusive operating mode.
    pub fn mode(&self) -> Mode<'_> {
        if self.check {
            return Mode::Check;
        }
        if self.run {
            return Mode::Run;
        }

        match &self.exec {
            Some(program) if !self.dry_run => Mode::Exec { program },
            // clap rejects --dry-run without --exec.
            program => Mode::Print {
                program: program.as_ref(),
            },
        }
    }
}
