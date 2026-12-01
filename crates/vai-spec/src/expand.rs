use serde_json::Value;

use crate::style::{Assign, BoolStyle, Flag, ListStyle, OptStyle};
use crate::{Error, Spec, path};

/// An option resolved to its arguments. Options that emit nothing have no `Opt`.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct Opt {
    path: String,
    arguments: Vec<String>,
    spread: bool,
}

impl Spec {
    /// Expands everything after the command: options, `extra`, the optional
    /// separator, and positional arguments.
    ///
    /// Fails if the last emitted option is a spread list that would absorb the
    /// argument after it.
    pub fn arguments(&self, extra: &[String]) -> Result<Vec<String>, Error> {
        let separator = self.separator && !self.args.is_empty();
        self.check_spread(extra, separator)?;

        Ok(self
            .options
            .iter()
            .flat_map(|option| &option.arguments)
            .chain(extra)
            .cloned()
            .chain(separator.then(|| "--".to_owned()))
            .chain(self.args.iter().cloned())
            .collect())
    }

    fn check_spread(&self, extra: &[String], separator: bool) -> Result<(), Error> {
        let Some(option) = self.options.last().filter(|option| option.spread) else {
            return Ok(());
        };
        let absorbed = match extra.first() {
            Some(next) => Some(next).filter(|next| !next.starts_with('-')),
            None if separator => None,
            None => self.args.first(),
        };
        match absorbed {
            Some(next) => Err(Error::UnboundedSpread {
                path: option.path.clone(),
                next: next.clone(),
            }),
            None => Ok(()),
        }
    }
}

impl Opt {
    pub(crate) fn resolve(
        path: String,
        flag: &Flag,
        value: &Value,
        style: &OptStyle,
    ) -> Result<Option<Self>, Error> {
        let assign = |value: String| match style.assign {
            Assign::Space => vec![flag.as_str().to_owned(), value],
            Assign::Equals => vec![format!("{}={value}", flag.as_str())],
        };

        let mut spread = false;
        let arguments = match value {
            Value::Null => return Ok(None),
            Value::Bool(value) => match style.bool {
                BoolStyle::Flag if *value => vec![flag.as_str().to_owned()],
                BoolStyle::Flag => return Ok(None),
                BoolStyle::Negate => {
                    let negated = flag.negated().ok_or_else(|| Error::InvalidOption {
                        path: path.clone(),
                        message: format!(
                            "`negate` needs a flag starting with `--`, not `{}`",
                            flag.as_str()
                        ),
                    })?;
                    vec![if *value {
                        flag.as_str().to_owned()
                    } else {
                        negated
                    }]
                }
                BoolStyle::Value => assign(value.to_string()),
            },
            Value::Array(values) if values.is_empty() => return Ok(None),
            Value::Array(values) => {
                let values = elements(&path, values)?;
                match &style.list {
                    ListStyle::Repeat => values.into_iter().flat_map(assign).collect(),
                    ListStyle::Spread => {
                        spread = true;
                        std::iter::once(flag.as_str().to_owned())
                            .chain(values)
                            .collect()
                    }
                    ListStyle::Join(separator) => assign(join(&path, &values, separator)?),
                }
            }
            Value::String(_) | Value::Number(_) | Value::Object(_) => {
                assign(scalar(value).map_err(|message| Error::invalid(path.clone(), message))?)
            }
        };
        Ok(Some(Self {
            path,
            arguments,
            spread,
        }))
    }
}

fn elements(path: &str, values: &[Value]) -> Result<Vec<String>, Error> {
    values
        .iter()
        .enumerate()
        .map(|(index, value)| {
            scalar(value).map_err(|message| Error::invalid(path::index(path, index), message))
        })
        .collect()
}

fn join(path: &str, values: &[String], separator: &str) -> Result<String, Error> {
    match values.iter().position(|value| value.contains(separator)) {
        Some(index) => Err(Error::JoinCollision {
            path: path::index(path, index),
            separator: separator.to_owned(),
        }),
        None => Ok(values.join(separator)),
    }
}

pub(crate) fn scalar(value: &Value) -> Result<String, &'static str> {
    match value {
        Value::String(value) => Ok(value.clone()),
        Value::Number(value) => Ok(value.to_string()),
        Value::Bool(value) => Ok(value.to_string()),
        Value::Null => Err("null is not an argument value"),
        Value::Array(_) => Err("nested arrays are not supported"),
        Value::Object(_) => Err("tables are not supported"),
    }
}
