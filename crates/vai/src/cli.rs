use std::num::NonZeroUsize;
use std::path::PathBuf;

use clap::{Parser, ValueEnum};
use vai::SourceName;
use vai::error::SourceNameError;

/// Parsed `vai` command-line arguments.
#[derive(Debug, Parser)]
#[command(
    name = "vai",
    version,
    styles = crate::style::help(),
    about = "Turn TOML or JSON files into commands",
    override_usage = "vai [-f [NAME=]PATH]... [--json | --check | --exec [-n] [--keep-going] [-j <N> [--log-dir <DIR>]]] [-s <STRATEGY>] [-- <TEMPLATE>...]"
)]
pub struct Cli {
    /// A TOML or JSON source, or `-` for standard input. Repeatable.
    ///
    /// `-f NAME=PATH` names it for `%{NAME:pattern}`; otherwise it is named
    /// `stdin` for `-` and `file` for a path. A .toml or .json extension names
    /// the format; otherwise it is read from the content.
    #[arg(
        short = 'f',
        long = "file",
        value_name = "[NAME=]PATH",
        value_parser = parse_file
    )]
    pub files: Vec<FileArg>,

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

/// One `--file`: the name placeholders use and where to read the document.
#[derive(Clone, Debug)]
pub struct FileArg {
    /// The source name.
    pub name: SourceName,
    /// The path, or `-` for standard input.
    pub path: PathBuf,
}

impl FileArg {
    /// Whether the document comes from standard input.
    pub fn is_stdin(&self) -> bool {
        self.path.as_os_str() == "-"
    }
}

/// Parses `NAME=PATH` when the text before the first `=` is a name, else the
/// whole argument as a path.
fn parse_file(argument: &str) -> Result<FileArg, String> {
    let (name, path) = match argument.split_once('=') {
        Some((name, path)) => match name.parse::<SourceName>() {
            Ok(name) => (Some(name), path),
            Err(error @ SourceNameError::Reserved) => return Err(error.to_string()),
            Err(_) => (None, argument),
        },
        None => (None, argument),
    };
    if path.is_empty() {
        return Err("expected a path after the name".to_owned());
    }
    let default = if path == "-" { "stdin" } else { "file" };
    let name = match name {
        Some(name) => name,
        None => default
            .parse()
            .map_err(|error: SourceNameError| error.to_string())?,
    };
    Ok(FileArg {
        name,
        path: PathBuf::from(path),
    })
}

/// How the command line asks to combine varying patterns.
#[derive(Clone, Copy, Debug, ValueEnum)]
pub enum Strategy {
    /// Pair patterns by object key or array index.
    Loop,
    /// Cross patterns, with the last one varying fastest.
    Matrix,
}

impl From<Strategy> for vai::Strategy {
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
    Exec(ExecOptions),
}

/// How [`Mode::Exec`] runs the commands.
#[derive(Clone, Debug, Default)]
pub struct ExecOptions {
    /// Run every command even after one fails.
    pub keep_going: bool,
    /// Run this many commands at once, with prefixed output.
    pub jobs: Option<NonZeroUsize>,
    /// Show spinners instead of streaming the output.
    pub progress: bool,
    /// Directory that holds the per-run log directories; no logs without it.
    pub log_dir: Option<PathBuf>,
}

impl Cli {
    /// Resolves parsed flags into one mutually exclusive operating mode.
    pub fn mode(&self) -> Mode {
        if self.check {
            Mode::Check
        } else if self.dry_run {
            Mode::DryRun
        } else if self.exec {
            Mode::Exec(ExecOptions {
                keep_going: self.keep_going,
                jobs: self.jobs,
                progress: self.progress,
                log_dir: self.log_dir.clone(),
            })
        } else if self.json {
            Mode::Json
        } else {
            Mode::Print
        }
    }
}
