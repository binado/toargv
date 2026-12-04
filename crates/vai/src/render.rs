//! Rendering commands as shell syntax.

use std::borrow::Cow;
use std::process::Command;

use thiserror::Error;

/// An argument cannot be represented as safe shell syntax.
#[derive(Clone, Debug, Eq, PartialEq, Error)]
#[error("argument cannot be represented in shell syntax: {0:?}")]
pub struct Unquotable(pub String);

/// Renders an argument vector as shell syntax that preserves argument
/// boundaries.
///
/// Returns [`Unquotable`] if an argument contains a value, such as NUL, that
/// cannot be represented safely.
pub fn render_shell(arguments: &[String]) -> Result<String, Unquotable> {
    arguments
        .iter()
        .map(|argument| {
            shlex::try_quote(argument)
                .map(Cow::into_owned)
                .map_err(|_| Unquotable(argument.clone()))
        })
        .collect::<Result<Vec<_>, _>>()
        .map(|parts| parts.join(" "))
}

/// Renders the program and arguments of a command as shell syntax, which is
/// what the process would run.
///
/// Returns [`Unquotable`] under the same conditions as [`render_shell`].
/// Arguments that are not valid UTF-8 are converted lossily.
pub fn render_command(command: &Command) -> Result<String, Unquotable> {
    let argv: Vec<String> = std::iter::once(command.get_program())
        .chain(command.get_args())
        .map(|argument| argument.to_string_lossy().into_owned())
        .collect();
    render_shell(&argv)
}
