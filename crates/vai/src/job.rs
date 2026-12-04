//! What an [`Expansion`] means to the command line: a job to run.

use std::process::Command;

use thiserror::Error;
use vai_template::Expansion;

use vai_exec::Job;

/// Process execution was requested for an expansion with no words.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Error)]
#[error("no command to run: the template is empty")]
pub struct MissingCommand;

/// Builds the job, without a shell: the first word is the program and each
/// other word stays one argument.
pub fn job(expansion: &Expansion) -> Result<Job, MissingCommand> {
    let (program, args) = expansion.words().split_first().ok_or(MissingCommand)?;
    let mut command = Command::new(program);
    command.args(args);
    Ok(Job {
        command,
        label: label(expansion),
    })
}

/// Builds the process of a job, for printing it.
pub fn command(expansion: &Expansion) -> Result<Command, MissingCommand> {
    job(expansion).map(|job| job.command)
}

/// What tells this command apart from the others: the captures of its varying
/// placeholders, each joined with `/`, and the placeholders joined with `,`
/// without repeats. `None` when nothing varies.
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
