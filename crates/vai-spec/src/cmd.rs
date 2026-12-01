use serde_json::Value;

use crate::document::{Array, Document, Scalar, Table};
use crate::expand::{Group, expand};
use crate::{AbsorbedExtra, Error, SemanticError, path};

/// A command specification that can be expanded into an argument vector.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Cmd {
    /// Empty if the document sets no command.
    command: Vec<String>,
    /// Options that emit nothing have no group.
    opts: Vec<Group>,
    /// The separator, if one is written, and the positional arguments.
    after_extra: Vec<String>,
}

impl Cmd {
    /// Builds a command from a document, checking its schema and then its
    /// values. Every option is expanded here.
    pub fn from_value(value: &Value) -> Result<Self, Error> {
        let document = Document::from_value(value)?;
        Ok(Self::try_from(document)?)
    }

    /// Returns the configured program and its leading arguments, or an empty
    /// slice if the document sets no command.
    pub fn command(&self) -> &[String] {
        &self.command
    }

    /// Returns the options, extra arguments, optional separator, and positional
    /// arguments.
    ///
    /// Fails if the last option is a spread list and the first extra argument
    /// does not start with `-`.
    pub fn arguments(&self, extra: &[String]) -> Result<Vec<String>, AbsorbedExtra> {
        if let Some(Group::Spread { key, .. }) = self.opts.last()
            && let Some(next) = extra.first()
            && !next.starts_with('-')
        {
            return Err(AbsorbedExtra {
                path: path::child("opts", key),
                next: next.clone(),
            });
        }

        Ok(self
            .opts
            .iter()
            .flat_map(Group::tokens)
            .chain(extra)
            .chain(&self.after_extra)
            .cloned()
            .collect())
    }

    /// Returns the full argument vector: [`command`](Self::command) followed by
    /// [`arguments`](Self::arguments).
    pub fn to_argv(&self, extra: &[String]) -> Result<Vec<String>, AbsorbedExtra> {
        let mut argv = self.command.clone();
        argv.extend(self.arguments(extra)?);
        Ok(argv)
    }
}

impl TryFrom<Document> for Cmd {
    type Error = SemanticError;

    fn try_from(document: Document) -> Result<Self, SemanticError> {
        let command = command(document.command)?;

        let Table(style) = document.style.unwrap_or_default();
        if let Some(list) = &style.list {
            list.validate("style.list")?;
        }

        let Table(opts) = document.opts.unwrap_or_default();
        let opts = opts
            .into_iter()
            .filter_map(|(key, opt)| expand(key, &opt, &style).transpose())
            .collect::<Result<Vec<_>, _>>()?;

        let args = positionals(document.args)?;
        let separator = style.separator.unwrap_or_default();
        if !separator
            && let Some(Group::Spread { key, .. }) = opts.last()
            && let Some(next) = args.first()
        {
            return Err(SemanticError::UnboundedSpread {
                path: path::child("opts", key),
                next: next.clone(),
            });
        }
        let separator = (separator && !args.is_empty()).then(|| "--".to_owned());

        Ok(Self {
            command,
            opts,
            after_extra: separator.into_iter().chain(args).collect(),
        })
    }
}

fn command(command: Option<Array<String>>) -> Result<Vec<String>, SemanticError> {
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
        Some(_) => Ok(command),
    }
}

fn positionals(args: Option<Array<Scalar>>) -> Result<Vec<String>, SemanticError> {
    args.map(|Array(args)| args)
        .unwrap_or_default()
        .into_iter()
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
