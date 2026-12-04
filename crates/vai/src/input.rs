//! The command list: JSON Lines, one array of strings per line.

use std::process::Command;

use thiserror::Error;

use vai_exec::render_shell;

/// A line of the input that is not a command.
#[derive(Debug, Error)]
#[error("line {line}: {problem}")]
pub struct InputError {
    line: usize,
    problem: Problem,
}

#[derive(Debug, Error)]
enum Problem {
    #[error("not a JSON array of strings: {message}")]
    Json { message: String },

    #[error("no program: the array is empty")]
    Empty,

    #[error(transparent)]
    Unquotable(vai_exec::Error),
}

/// Parses every line before returning any command, so a bad line anywhere
/// means nothing runs.
///
/// Each line that is not blank is one JSON array of strings: the program, then
/// its arguments, each of which stays one argument. Every argument is also
/// rendered as shell syntax, since [`Command`] would hide a NUL byte from the
/// rendering the runner shows and fail only when spawned.
pub fn parse(input: &[u8]) -> Result<Vec<Command>, InputError> {
    input
        .split(|&byte| byte == b'\n')
        .enumerate()
        .filter(|(_, text)| !text.iter().all(u8::is_ascii_whitespace))
        .map(|(index, text)| {
            command(text).map_err(|problem| InputError {
                line: index + 1,
                problem,
            })
        })
        .collect()
}

fn command(text: &[u8]) -> Result<Command, Problem> {
    let argv: Vec<String> = serde_json::from_slice(text).map_err(|error| {
        // serde_json counts lines within this one line; keep only the column.
        let full = error.to_string();
        let position = format!(" at line {} column {}", error.line(), error.column());
        let reason = full.strip_suffix(&position).unwrap_or(&full);
        let message = match error.column() {
            0 => reason.to_owned(),
            column => format!("{reason} at column {column}"),
        };
        Problem::Json { message }
    })?;
    render_shell(&argv).map_err(Problem::Unquotable)?;
    let (program, args) = argv.split_first().ok_or(Problem::Empty)?;
    let mut command = Command::new(program);
    command.args(args);
    Ok(command)
}
