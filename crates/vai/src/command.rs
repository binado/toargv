use std::ffi::{OsStr, OsString};
use std::process::Command;

use crate::Error;
use crate::spec::CmdConfig;

/// A specification together with what the command line adds to it.
#[derive(Clone, Copy, Debug)]
pub struct Invocation<'a> {
    /// The specification read from the configuration file.
    pub config: &'a CmdConfig,
    /// The program from `--exec=PROGRAM`, which the file must then not set.
    pub program: Option<&'a OsStr>,
    /// The extra arguments, passed through unchanged.
    pub extra: &'a [String],
}

/// A complete command: an optional program and the arguments that follow it.
///
/// Built from an [`Invocation`], so everything that can be checked has been. It
/// has no program if neither the file nor the command line names one, which is
/// enough to print the arguments but not to run anything.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Cmd {
    program: Option<OsString>,
    args: Vec<String>,
}

impl Cmd {
    /// Returns the program, if one was named.
    pub fn program(&self) -> Option<&OsStr> {
        self.program.as_deref()
    }

    /// Returns the arguments after the program.
    pub fn args(&self) -> &[String] {
        &self.args
    }

    /// Returns the program, if any, followed by the arguments. A program that
    /// is not valid UTF-8 is converted lossily.
    pub fn argv(&self) -> Vec<String> {
        self.program
            .iter()
            .map(|program| program.to_string_lossy().into_owned())
            .chain(self.args.iter().cloned())
            .collect()
    }
}

impl TryFrom<Invocation<'_>> for Cmd {
    type Error = Error;

    /// Expands the specification around the extra arguments and resolves the
    /// program.
    ///
    /// Returns [`Error::Semantic`] if the specification cannot be expanded, and
    /// [`Error::CommandConflict`] if both the file and the command line name a
    /// program.
    fn try_from(invocation: Invocation<'_>) -> Result<Self, Error> {
        let expansion = invocation.config.expand(invocation.extra)?;
        let (program, mut args) = match (invocation.program, expansion.command.split_first()) {
            (Some(_), Some(_)) => return Err(Error::CommandConflict),
            (Some(program), None) => (Some(program.to_owned()), Vec::new()),
            (None, Some((program, leading))) => (Some(program.into()), leading.to_vec()),
            (None, None) => (None, Vec::new()),
        };
        args.extend(expansion.arguments);
        Ok(Self { program, args })
    }
}

impl TryFrom<Cmd> for Command {
    type Error = Error;

    /// Builds the process, without a shell: each argument stays one argument.
    ///
    /// Returns [`Error::MissingCommand`] if the command has no program.
    fn try_from(cmd: Cmd) -> Result<Self, Error> {
        let program = cmd.program.ok_or(Error::MissingCommand)?;
        let mut command = Command::new(program);
        command.args(cmd.args);
        Ok(command)
    }
}
