//! The process built from an expanded template.

use std::process::Command;

use crate::error::MissingCommand;

/// A complete command: a program and the arguments that follow it.
///
/// Built from an expanded template. It has no program when the template is
/// empty, which is enough to print a blank line but not to run anything.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Cmd(Kind);

#[derive(Clone, Debug, Eq, PartialEq)]
enum Kind {
    Empty,
    Program { program: String, args: Vec<String> },
}

impl Cmd {
    pub(crate) fn from_argv(argv: Vec<String>) -> Self {
        let mut argv = argv.into_iter();
        match argv.next() {
            None => Self(Kind::Empty),
            Some(program) => Self(Kind::Program {
                program,
                args: argv.collect(),
            }),
        }
    }

    /// Returns the program, if the template has a first word.
    pub fn program(&self) -> Option<&str> {
        match &self.0 {
            Kind::Empty => None,
            Kind::Program { program, .. } => Some(program),
        }
    }

    /// Returns the arguments after the program.
    pub fn args(&self) -> &[String] {
        match &self.0 {
            Kind::Empty => &[],
            Kind::Program { args, .. } => args,
        }
    }

    /// Returns the program, if any, followed by the arguments.
    pub fn argv(&self) -> Vec<String> {
        match &self.0 {
            Kind::Empty => Vec::new(),
            Kind::Program { program, args } => {
                std::iter::once(program).chain(args).cloned().collect()
            }
        }
    }
}

impl TryFrom<Cmd> for Command {
    type Error = MissingCommand;

    fn try_from(cmd: Cmd) -> Result<Self, MissingCommand> {
        Command::try_from(&cmd)
    }
}

impl TryFrom<&Cmd> for Command {
    type Error = MissingCommand;

    /// Builds the process, without a shell: each argument stays one argument.
    ///
    /// Returns [`MissingCommand`] if the command has no program.
    fn try_from(cmd: &Cmd) -> Result<Self, MissingCommand> {
        match &cmd.0 {
            Kind::Empty => Err(MissingCommand),
            Kind::Program { program, args } => {
                let mut command = Command::new(program);
                command.args(args);
                Ok(command)
            }
        }
    }
}
