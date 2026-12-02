use std::io::{self, Write};
use std::process::{Command, ExitStatus};

use console::Style;

use crate::cli::ExecOptions;
use crate::{Cmd, Error, render_command};

/// How a run of commands ended.
#[derive(Debug)]
pub enum Outcome {
    /// Every command that ran exited successfully.
    Success,
    /// A command exited unsuccessfully; this is the first such status.
    Failed(ExitStatus),
}

/// Runs each command in order with inherited standard streams.
///
/// Every command is built and rendered before the first one starts, so an
/// empty template or an unquotable argument runs nothing. Each rendered line is
/// written to standard error just before its command starts.
pub fn run_sequential(commands: &[Cmd], options: &ExecOptions) -> Result<Outcome, Error> {
    let prepared = prepare(commands)?;
    let echo = Style::new().bold().for_stderr();
    let mut first_failure = None;

    for (mut command, line) in prepared {
        // Ignore a closed stderr: the echo is informational.
        let _ = writeln!(io::stderr().lock(), "{}", echo.apply_to(&line));
        let status = command
            .status()
            .map_err(|source| spawn_error(&command, source))?;
        if !status.success() {
            if !options.keep_going {
                return Ok(Outcome::Failed(status));
            }
            first_failure.get_or_insert(status);
        }
    }

    Ok(first_failure.map_or(Outcome::Success, Outcome::Failed))
}

fn prepare(commands: &[Cmd]) -> Result<Vec<(Command, String)>, Error> {
    commands
        .iter()
        .map(|cmd| {
            let command = Command::try_from(cmd)?;
            let line = render_command(&command)?;
            Ok((command, line))
        })
        .collect()
}

fn spawn_error(command: &Command, source: io::Error) -> Error {
    Error::Execute {
        program: command.get_program().to_string_lossy().into_owned(),
        source,
    }
}
