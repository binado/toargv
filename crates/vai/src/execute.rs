use std::ffi::OsString;
use std::process::{Command, ExitStatus};

use crate::{Cmd, Error};

/// Builds the process that `--exec` runs and `--dry-run` prints.
///
/// The program is `program` if given, otherwise the first element of the
/// specification's `command`; the rest of `command` follows, then the expanded
/// arguments and `extra`.
///
/// Returns [`Error::CommandConflict`] if both name a program,
/// [`Error::MissingCommand`] if neither does, and [`Error::AbsorbedExtra`] if
/// `extra` would be absorbed by a spread option.
pub fn to_command(
    cmd: &Cmd,
    program: Option<&OsString>,
    extra: &[String],
) -> Result<Command, Error> {
    let (program, leading) = match (program, cmd.command()) {
        (Some(_), [_, ..]) => return Err(Error::CommandConflict),
        (Some(program), []) => (program.clone(), &[][..]),
        (None, [program, leading @ ..]) => (OsString::from(program), leading),
        (None, []) => return Err(Error::MissingCommand),
    };
    let mut command = Command::new(program);
    command.args(leading).args(cmd.arguments(extra)?);
    Ok(command)
}

/// Runs a command directly and returns its status.
///
/// No shell is involved. The returned status is the child process's status.
pub fn execute(mut command: Command) -> Result<ExitStatus, Error> {
    command.status().map_err(|source| Error::Execute {
        program: command.get_program().to_string_lossy().into_owned(),
        source,
    })
}
