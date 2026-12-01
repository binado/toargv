use indexmap::IndexMap;
use serde::Deserialize;
use serde_json::{Map, Value};
use serde_path_to_error::Segment;

use crate::expand::ToArgv;
use crate::opt::{Opt, Positional};
use crate::style::Style;
use crate::{Error, path};

/// A command specification that can be expanded into an argument vector.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Cmd {
    command: Option<Vec<String>>,
    opts: Option<IndexMap<String, Opt>>,
    args: Option<Vec<Positional>>,
    style: Option<Style>,
}

impl Cmd {
    /// Loads a document, checking its shape and field types.
    pub fn from_value(value: &Value) -> Result<Self, Error> {
        let root = value.as_object().ok_or(Error::NotATable)?;
        check_keys(root, "", &["command", "opts", "args", "style"])?;
        match root.get("style") {
            Some(Value::Object(style)) => {
                check_keys(style, "style", &["list", "bool", "assign", "separator"])?;
            }
            Some(Value::Null) | None => {}
            Some(_) => return Err(Error::invalid("style", "expected a table")),
        }
        if let Some(opts) = root.get("opts").and_then(Value::as_object) {
            for (key, value) in opts {
                if let Some(styled) = value.as_object() {
                    check_keys(
                        styled,
                        &path::child("opts", key),
                        &["value", "list", "bool", "assign", "flag"],
                    )?;
                }
            }
        }

        serde_path_to_error::deserialize(value).map_err(|error| {
            let mut location = String::new();
            for segment in error.path() {
                location = match segment {
                    Segment::Map { key } => path::child(&location, key),
                    Segment::Seq { index } => path::index(&location, *index),
                    Segment::Enum { .. } | Segment::Unknown => location,
                };
            }
            Error::invalid(location, error.into_inner().to_string())
        })
    }

    /// Returns the configured program and its leading arguments, or an empty
    /// slice if the document sets no command.
    pub fn command(&self) -> &[String] {
        self.command.as_deref().unwrap_or_default()
    }

    /// Expands the options, extra arguments, optional separator, and positional
    /// arguments. Also validates the configured command prefix.
    pub fn arguments(&self, extra: &[String]) -> Result<Vec<String>, Error> {
        let mut argv = Vec::new();
        self.append_to(extra, &mut argv)?;
        Ok(argv)
    }

    /// Expands the full argument vector, including the configured command prefix.
    pub fn to_argv(&self, extra: &[String]) -> Result<Vec<String>, Error> {
        let mut argv = self.command().to_vec();
        self.append_to(extra, &mut argv)?;
        Ok(argv)
    }
}

impl ToArgv<&[String]> for Cmd {
    type Output = ();

    fn append_to(&self, extra: &[String], argv: &mut Vec<String>) -> Result<(), Error> {
        match self.command.as_deref() {
            Some([]) => return Err(Error::invalid("command", "the command cannot be empty")),
            Some([program, ..]) if program.is_empty() => {
                return Err(Error::invalid("command[0]", "the program cannot be empty"));
            }
            _ => {}
        }

        let default = Style::default();
        let style = self.style.as_ref().unwrap_or(&default);
        let args = self.args.as_deref().unwrap_or_default();
        let separator = style.separator.unwrap_or_default() && !args.is_empty();
        let mut trailing_spread = None;
        for (key, opt) in self.opts.iter().flatten() {
            if let Some(spread) = opt.append_to((key, style), argv)? {
                trailing_spread = spread.then_some(key);
            }
        }

        if let Some(key) = trailing_spread {
            let absorbed = match extra.first() {
                Some(next) => Some(next).filter(|next| !next.starts_with('-')).cloned(),
                None if separator => None,
                None => args.first().map(ToString::to_string),
            };
            if let Some(next) = absorbed {
                return Err(Error::UnboundedSpread {
                    path: path::child("opts", key),
                    next,
                });
            }
        }

        argv.extend_from_slice(extra);
        if separator {
            argv.push("--".to_owned());
        }
        argv.extend(args.iter().map(ToString::to_string));
        Ok(())
    }
}

fn check_keys(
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
