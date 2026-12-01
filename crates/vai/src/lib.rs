//! I/O and command execution for the `vai` configuration-to-command CLI.
//!
//! [`load_cmd_config`] reads a TOML or JSON file into a [`CmdConfig`]. With what
//! the command line adds, an [`Invocation`] becomes a [`Cmd`], and a `Cmd` becomes
//! the process to run, or to print with [`render_command`].
#![warn(missing_docs)]

/// Command-line parsing and resolved output modes.
pub mod cli;
/// The process built from a specification.
pub mod command;
/// Errors returned by loading, rendering, and execution.
pub mod error;
/// Configuration loading.
pub mod load;
/// The command specification: its schema, validation, and expansion.
pub mod spec;

use std::borrow::Cow;
use std::path::Path;
use std::process::Command;

pub use command::{Cmd, Invocation};
pub use error::Error;
pub use load::{Format, load_config};
pub use spec::CmdConfig;

/// Loads a configuration, checking its syntax and then its schema.
///
/// What the values mean is checked when the configuration is expanded, with the
/// extra arguments, by converting an [`Invocation`] into a [`Cmd`].
///
/// See [`load_config`] for how `source` and `format` are interpreted.
pub fn load_cmd_config(source: &Path, format: Option<Format>) -> Result<CmdConfig, Error> {
    Ok(CmdConfig::from_value(&load_config(source, format)?)?)
}

/// Renders an argument vector as shell syntax that preserves argument
/// boundaries.
///
/// Returns [`Error::Unquotable`] if an argument contains a value, such as NUL,
/// that cannot be represented safely.
pub fn render_shell(arguments: &[String]) -> Result<String, Error> {
    arguments
        .iter()
        .map(|argument| {
            shlex::try_quote(argument)
                .map(Cow::into_owned)
                .map_err(|_| Error::Unquotable(argument.clone()))
        })
        .collect::<Result<Vec<_>, _>>()
        .map(|parts| parts.join(" "))
}

/// Renders the program and arguments of a command as shell syntax, which is
/// what the process would run.
///
/// Returns [`Error::Unquotable`] under the same conditions as [`render_shell`].
/// Arguments that are not valid UTF-8 are converted lossily.
pub fn render_command(command: &Command) -> Result<String, Error> {
    let argv: Vec<String> = std::iter::once(command.get_program())
        .chain(command.get_args())
        .map(|argument| argument.to_string_lossy().into_owned())
        .collect();
    render_shell(&argv)
}
