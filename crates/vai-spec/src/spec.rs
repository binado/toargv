use serde_json::{Map, Value};

use crate::expand::{Opt, scalar};
use crate::style::{Flag, Style};
use crate::{Error, path};

/// A validated command specification.
///
/// Every option is resolved to its arguments when the specification is built,
/// so only [`Spec::arguments`]'s extra arguments can still cause an error.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Spec {
    pub(crate) command: Vec<String>,
    pub(crate) options: Vec<Opt>,
    pub(crate) args: Vec<String>,
    pub(crate) separator: bool,
}

impl Spec {
    /// Validates a document and resolves its options, in document order.
    pub fn from_value(value: &Value) -> Result<Self, Error> {
        let root = value.as_object().ok_or(Error::NotATable)?;
        check_keys(root, "", &["command", "opts", "args", "style"])?;

        let style = Style::parse(root.get("style"))?;
        Ok(Self {
            command: parse_command(root.get("command"))?,
            options: parse_options(root.get("opts"), &style)?,
            args: parse_args(root.get("args"))?,
            separator: style.separator,
        })
    }

    /// Returns the program and its leading arguments, or an empty slice if the
    /// document sets no command.
    pub fn command(&self) -> &[String] {
        &self.command
    }
}

fn parse_command(value: Option<&Value>) -> Result<Vec<String>, Error> {
    let Some(values) = array(value, "command")? else {
        return Ok(Vec::new());
    };
    let command = values
        .iter()
        .enumerate()
        .map(|(index, value)| {
            value
                .as_str()
                .map(str::to_owned)
                .ok_or_else(|| Error::invalid(path::index("command", index), "expected a string"))
        })
        .collect::<Result<Vec<_>, _>>()?;
    match command.first() {
        None => Err(Error::invalid("command", "the command cannot be empty")),
        Some(program) if program.is_empty() => Err(Error::invalid(
            path::index("command", 0),
            "the program cannot be empty",
        )),
        Some(_) => Ok(command),
    }
}

fn parse_options(value: Option<&Value>, style: &Style) -> Result<Vec<Opt>, Error> {
    let Some(opts) = table(value, "opts")? else {
        return Ok(Vec::new());
    };
    let mut options = Vec::new();
    for (key, value) in opts {
        let path = path::child("opts", key);
        if key == "args" || key == "command" {
            return Err(Error::MisplacedKey {
                path,
                key: key.clone(),
            });
        }
        if key.is_empty() || key.starts_with('-') {
            return Err(Error::InvalidOption {
                path,
                message: "option keys cannot be empty or start with `-`".to_owned(),
            });
        }

        let style = style.resolve(key);
        let flag = match &style.flag {
            Some(flag) => flag.clone(),
            None => Flag::from_key(key).map_err(|error| Error::InvalidOption {
                path: path.clone(),
                message: error.to_string(),
            })?,
        };
        options.extend(Opt::resolve(path, &flag, value, &style)?);
    }
    Ok(options)
}

fn parse_args(value: Option<&Value>) -> Result<Vec<String>, Error> {
    array(value, "args")?
        .unwrap_or_default()
        .iter()
        .enumerate()
        .map(|(index, value)| {
            let path = path::index("args", index);
            if value.is_boolean() {
                return Err(Error::invalid(path, "expected a string or number"));
            }
            scalar(value).map_err(|message| Error::invalid(path, message))
        })
        .collect()
}

pub(crate) fn check_keys(
    table: &Map<String, Value>,
    path: &str,
    expected: &'static [&'static str],
) -> Result<(), Error> {
    match table.keys().find(|key| !expected.contains(&key.as_str())) {
        Some(key) => Err(Error::UnknownKey {
            path: path::child(path, key),
            expected,
        }),
        None => Ok(()),
    }
}

/// Reads a table. Missing and null values are unset.
pub(crate) fn table<'a>(
    value: Option<&'a Value>,
    path: &str,
) -> Result<Option<&'a Map<String, Value>>, Error> {
    match value {
        None | Some(Value::Null) => Ok(None),
        Some(Value::Object(table)) => Ok(Some(table)),
        Some(_) => Err(Error::invalid(path, "expected a table")),
    }
}

fn array<'a>(value: Option<&'a Value>, path: &str) -> Result<Option<&'a [Value]>, Error> {
    match value {
        None | Some(Value::Null) => Ok(None),
        Some(Value::Array(values)) => Ok(Some(values)),
        Some(_) => Err(Error::invalid(path, "expected an array")),
    }
}
