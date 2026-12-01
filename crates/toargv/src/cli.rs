use std::ffi::OsString;
use std::path::PathBuf;

use clap::Parser;
use clap::builder::{OsStringValueParser, TypedValueParser};

use crate::load::Format;

/// Parsed `toargv` command-line arguments.
#[derive(Debug, Parser)]
#[command(
    name = "toargv",
    version,
    about = "Turn a TOML or JSON file into a command line",
    override_usage = "toargv <CONFIG> [--format <FORMAT>] \
        [--check | --exec[=<PROGRAM>] [-n]] [-- <EXTRA>...]"
)]
pub struct Cli {
    /// TOML or JSON file describing the command, or `-` for standard input
    pub config: PathBuf,

    /// Configuration format, overriding the file extension
    #[arg(long, value_enum)]
    pub format: Option<Format>,

    /// Validate the configuration and extra arguments, printing nothing
    #[arg(long, short = 'c', conflicts_with_all = ["dry_run", "exec"])]
    pub check: bool,

    /// Run the configuration's `command`, or PROGRAM if it sets none
    // The value must be attached, or a bare --exec would consume CONFIG.
    #[arg(
        long,
        value_name = "PROGRAM",
        num_args = 0..=1,
        require_equals = true,
        value_parser = OsStringValueParser::new().try_map(nonempty_program)
    )]
    pub exec: Option<Option<OsString>>,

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
    /// Render the command, or only its arguments, as shell syntax.
    Print,
    /// Render what [`Mode::Exec`] would execute as shell syntax.
    DryRun {
        /// Program to print in place of the configuration's command.
        program: Option<&'a OsString>,
    },
    /// Execute the command.
    Exec {
        /// Program to execute in place of the configuration's command.
        program: Option<&'a OsString>,
    },
}

impl Cli {
    /// Resolves parsed flags into one mutually exclusive operating mode.
    pub fn mode(&self) -> Mode<'_> {
        if self.check {
            return Mode::Check;
        }
        let Some(program) = &self.exec else {
            return Mode::Print;
        };
        let program = program.as_ref();
        if self.dry_run {
            Mode::DryRun { program }
        } else {
            Mode::Exec { program }
        }
    }
}

fn nonempty_program(program: OsString) -> Result<OsString, &'static str> {
    if program.is_empty() {
        Err("the program cannot be empty")
    } else {
        Ok(program)
    }
}
