//! Turn a TOML or JSON value into commands.
//!
//! [`load_config`] reads one document per source. [`Template::parse`] reads
//! the command shape from words that follow `--`, given the [`SourceName`]s.
//! [`expand()`] resolves placeholders against the documents and
//! returns one [`Cmd`] per command. A `Cmd` becomes the process to run, or the
//! line to print with [`render_shell`] and [`render_command`].
#![warn(missing_docs)]

/// The process built from an expanded template.
pub mod command;
/// Errors returned by loading, expansion, and rendering.
pub mod error;
/// Placeholder combination.
pub mod expand;
mod list;
/// Configuration loading.
pub mod load;
mod lookup;
/// The glob language inside a placeholder.
pub mod pattern;
/// Names that select a document.
pub mod source;
/// Finding placeholders in template words.
pub mod template;

use std::borrow::Cow;
use std::process::Command;

pub use command::Cmd;
pub use error::Error;
pub use expand::{Strategy, expand};
pub use load::load_config;
pub use source::SourceName;
pub use template::Template;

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
