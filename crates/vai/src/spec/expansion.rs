use super::config::{Array, CmdConfig, Scalar, Table};
use super::expand::{Group, expand};
use super::style::Style;
use super::{SemanticError, path};

/// The arguments a [`CmdConfig`] expands to.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct Expansion {
    /// The program and its leading arguments, from `command`. Empty if the
    /// document sets no command.
    pub command: Vec<String>,
    /// The options, the extra arguments, the optional separator, and the
    /// positional arguments, in that order.
    pub arguments: Vec<String>,
}

impl CmdConfig {
    /// Checks what the values mean, then expands the options and positional
    /// arguments around `extra`.
    ///
    /// Checks the command, the file style, each option in file order (including
    /// those that emit nothing), and the positional arguments, in that order.
    /// Then, if the last option that emits anything is a spread list:
    ///
    /// - nonempty `args` need `style.separator`, whatever `extra` contains, and
    /// - the first extra argument, if any, must start with `-`.
    pub fn expand(&self, extra: &[String]) -> Result<Expansion, SemanticError> {
        let command = command(self.command.as_ref())?;

        let default = Style::default();
        let style = self.style.as_ref().map_or(&default, |Table(style)| style);
        if let Some(list) = &style.list {
            list.validate("style.list")?;
        }

        let mut groups = Vec::new();
        for (key, opt) in self.opts.iter().flatten() {
            groups.extend(expand(key, opt, style)?);
        }

        let args = positionals(self.args.as_ref())?;
        let separator = style.separator.unwrap_or_default();
        if let Some(Group::Spread { key, .. }) = groups.last() {
            let path = || path::child("opts", key);
            if let Some(next) = args.first().filter(|_| !separator) {
                return Err(SemanticError::UnboundedSpread {
                    path: path(),
                    next: next.clone(),
                });
            }
            if let Some(next) = extra.first().filter(|next| !next.starts_with('-')) {
                return Err(SemanticError::AbsorbedExtra {
                    path: path(),
                    next: next.clone(),
                });
            }
        }

        let mut arguments: Vec<String> = groups.iter().flat_map(Group::tokens).cloned().collect();
        arguments.extend_from_slice(extra);
        if separator && !args.is_empty() {
            arguments.push("--".to_owned());
        }
        arguments.extend(args);
        Ok(Expansion { command, arguments })
    }
}

fn command(command: Option<&Array<String>>) -> Result<Vec<String>, SemanticError> {
    let Some(Array(command)) = command else {
        return Ok(Vec::new());
    };
    match command.first() {
        None => Err(SemanticError::invalid(
            "command",
            "the command cannot be empty",
        )),
        Some(program) if program.is_empty() => Err(SemanticError::invalid(
            "command[0]",
            "the program cannot be empty",
        )),
        Some(_) => Ok(command.clone()),
    }
}

fn positionals(args: Option<&Array<Scalar>>) -> Result<Vec<String>, SemanticError> {
    let args = args.map_or(&[][..], |Array(args)| args);
    args.iter()
        .enumerate()
        .map(|(index, arg)| match arg {
            Scalar::String(_) | Scalar::Number(_) => Ok(arg.to_string()),
            Scalar::Bool(_) => Err(SemanticError::invalid(
                path::index("args", index),
                "expected a string or number",
            )),
        })
        .collect()
}
