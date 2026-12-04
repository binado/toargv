//! What an [`Expansion`] means to the command line: a command to run.

use std::process::Command;

use thiserror::Error;
use vai_template::Expansion;

use vai_exec::render_shell;

use crate::error::Error as CliError;

/// Execution or a dry run was requested for an expansion with no words.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Error)]
#[error("no command to run: the template is empty")]
pub struct MissingCommand;

/// Builds the command, without a shell: the first word is the program and
/// each other word stays one argument. `-j` runs it and `-n` prints it.
///
/// Every word is rendered first, so a value that cannot be shown as shell
/// syntax is an error here. [`Command`] would hide a NUL byte from rendering
/// and fail only when spawned.
pub fn command(expansion: &Expansion) -> Result<Command, CliError> {
    let (program, args) = expansion.words().split_first().ok_or(MissingCommand)?;
    render_shell(expansion.words())?;
    let mut command = Command::new(program);
    command.args(args);
    Ok(command)
}
