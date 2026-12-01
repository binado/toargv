//! I/O and command execution for the `vai` configuration-to-command CLI.
//!
//! [`load_cmd`] reads a TOML or JSON file into a [`Cmd`]. The command expands
//! into an argument vector that the remaining helpers render or execute.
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
use std::ffi::OsString;
use std::path::Path;

pub use error::Error;
pub use execute::execute;
pub use load::{Format, load_config};
pub use spec::Cmd;

/// Loads a configuration and builds its command, checking syntax, schema, and
/// values in that order.
///
/// See [`load_config`] for how `source` and `format` are interpreted.
pub fn load_cmd(source: &Path, format: Option<Format>) -> Result<Cmd, Error> {
    Ok(Cmd::from_value(&load_config(source, format)?)?)
}

/// Returns the command placed ahead of a specification's arguments: `program`
/// if given, otherwise the specification's own command, which may be empty.
///
/// Returns [`Error::CommandConflict`] if both are set.
pub fn command_prefix(cmd: &Cmd, program: Option<&OsString>) -> Result<Vec<OsString>, Error> {
    match program {
        Some(_) if !cmd.command().is_empty() => Err(Error::CommandConflict),
        Some(program) => Ok(vec![program.clone()]),
        None => Ok(cmd.command().iter().map(OsString::from).collect()),
    }
}

/// Concatenates a command prefix with expanded arguments, matching the argv
/// `execute` spawns.
pub fn full_argv(prefix: &[OsString], expanded: &[String]) -> Vec<String> {
    prefix
        .iter()
        .map(|argument| argument.to_string_lossy().into_owned())
        .chain(expanded.iter().cloned())
        .collect()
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
