//! I/O and command execution for the `vai` configuration-to-command CLI.
//!
//! [`load_cmd`] reads a TOML or JSON file into a [`Cmd`]. [`to_command`] turns
//! it into the process to [`execute()`], or to print with [`render_command`].
#![warn(missing_docs)]

/// Command-line parsing and resolved output modes.
pub mod cli;
/// Errors returned by loading, rendering, and execution.
pub mod error;
/// Direct process execution without a shell.
pub mod execute;
/// Configuration loading.
pub mod load;
/// Command specifications re-exported from [`vai_spec`].
pub mod spec {
    pub use vai_spec::*;
}

use std::borrow::Cow;
use std::path::Path;
use std::process::Command;

pub use error::Error;
pub use execute::{execute, to_command};
pub use load::{Format, load_config};
pub use spec::Cmd;

/// Loads a configuration and builds its command, checking syntax, schema, and
/// values in that order.
///
/// See [`load_config`] for how `source` and `format` are interpreted.
pub fn load_cmd(source: &Path, format: Option<Format>) -> Result<Cmd, Error> {
    Ok(Cmd::from_value(&load_config(source, format)?)?)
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
/// what [`execute()`] would run.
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
