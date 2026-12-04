//! The process built from an expanded template.

use std::process::Command;

use crate::error::MissingCommand;

/// A complete command: a program and the arguments that follow it.
///
/// Built from an expanded template. It has no program when the template is
/// empty, which is enough to print a blank line but not to run anything.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Cmd {
    argv: Vec<String>,
    label: Option<String>,
}

impl Cmd {
    pub(crate) fn from_argv(argv: Vec<String>, label: Option<String>) -> Self {
        Self { argv, label }
    }

    /// Returns what distinguishes this command from the others: the captures
    /// of its varying placeholders, joined with `,` without repeats.
    ///
    /// It is `None` when no placeholder varies.
    pub fn label(&self) -> Option<&str> {
        self.label.as_deref()
    }

    /// Returns the program, if the template has a first word.
    pub fn program(&self) -> Option<&str> {
        self.argv.first().map(String::as_str)
    }

    /// Returns the arguments after the program.
    pub fn args(&self) -> &[String] {
        self.argv.get(1..).unwrap_or_default()
    }

    /// Returns the program, if any, followed by the arguments.
    pub fn argv(&self) -> Vec<String> {
        self.argv.clone()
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
        let program = cmd.program().ok_or(MissingCommand)?;
        let mut command = Command::new(program);
        command.args(cmd.args());
        Ok(command)
    }
}
