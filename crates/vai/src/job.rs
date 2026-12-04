//! What an [`Expansion`] means to the command line: a job to run.

use std::process::Command;

use thiserror::Error;
use vai_template::Expansion;

use vai_exec::{Job, render_shell};

use crate::error::Error as CliError;

/// Execution or a dry run was requested for an expansion with no words.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Error)]
#[error("no command to run: the template is empty")]
pub struct MissingCommand;

/// Builds the job, without a shell: the first word is the program and each
/// other word stays one argument.
///
/// Every word is rendered first, so a value that cannot be shown as shell
/// syntax is an error here. [`Command`] would hide a NUL byte from rendering
/// and fail only when spawned.
pub fn job(expansion: &Expansion) -> Result<Job, CliError> {
    let (program, args) = expansion.words().split_first().ok_or(MissingCommand)?;
    render_shell(expansion.words())?;
    let mut command = Command::new(program);
    command.args(args);
    Ok(Job {
        command,
        label: label(expansion),
    })
}

/// Builds the process of a job, for printing it.
pub fn command(expansion: &Expansion) -> Result<Command, CliError> {
    job(expansion).map(|job| job.command)
}

/// What tells this command apart from the others: each varying placeholder's
/// captures joined with `/`, or a list's value, and the placeholders joined
/// with `,` without repeats. `None` when nothing varies.
pub fn label(expansion: &Expansion) -> Option<String> {
    let mut parts: Vec<String> = Vec::new();
    for axis in expansion.varying() {
        let part = axis.join("/");
        if !parts.contains(&part) {
            parts.push(part);
        }
    }
    let label = parts.join(",");
    (!label.is_empty()).then_some(label)
}
