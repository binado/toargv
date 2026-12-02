use std::process::Command;

use crate::Error;

/// A complete command: a program and the arguments that follow it.
///
/// Built from an expanded template. It has no program when the template is
/// empty, which is enough to print a blank line but not to run anything.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Cmd {
    program: Option<String>,
    args: Vec<String>,
}

impl Cmd {
    pub(crate) fn from_argv(argv: Vec<String>) -> Self {
        let mut argv = argv.into_iter();
        Self {
            program: argv.next(),
            args: argv.collect(),
        }
    }

    /// Returns the program, if the template has a first word.
    pub fn program(&self) -> Option<&str> {
        self.program.as_deref()
    }

    /// Returns the arguments after the program.
    pub fn args(&self) -> &[String] {
        &self.args
    }

    /// Returns the program, if any, followed by the arguments.
    pub fn argv(&self) -> Vec<String> {
        self.program
            .iter()
            .cloned()
            .chain(self.args.iter().cloned())
            .collect()
    }
}

impl TryFrom<Cmd> for Command {
    type Error = Error;

    fn try_from(cmd: Cmd) -> Result<Self, Error> {
        Command::try_from(&cmd)
    }
}

impl TryFrom<&Cmd> for Command {
    type Error = Error;

    /// Builds the process, without a shell: each argument stays one argument.
    ///
    /// Returns [`Error::MissingCommand`] if the command has no program.
    fn try_from(cmd: &Cmd) -> Result<Self, Error> {
        let program = cmd.program.as_ref().ok_or(Error::MissingCommand)?;
        let mut command = Command::new(program);
        command.args(&cmd.args);
        Ok(command)
    }
}
