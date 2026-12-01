use std::collections::HashMap;

use serde::de::{DeserializeOwned, Error as _};
use serde::{Deserialize, Deserializer};
use serde_json::{Map, Value};
use thiserror::Error as ThisError;

use crate::spec::{check_keys, table};
use crate::{Error, path};

#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq)]
#[serde(rename_all = "lowercase")]
pub(crate) enum ListStyle {
    #[default]
    Repeat,
    Spread,
    Join(#[serde(deserialize_with = "nonempty")] String),
}

#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq)]
#[serde(rename_all = "lowercase")]
pub(crate) enum BoolStyle {
    #[default]
    Flag,
    Negate,
    Value,
}

#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq)]
#[serde(rename_all = "lowercase")]
pub(crate) enum Assign {
    #[default]
    Space,
    Equals,
}

/// A validated option flag.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq)]
#[serde(try_from = "String")]
pub(crate) struct Flag(String);

#[derive(Debug, ThisError)]
#[error(
    "{0:?} is not a valid flag: it must start with `-`, cannot be `-` or `--`, \
     and cannot contain `=`, whitespace, or NUL"
)]
pub(crate) struct InvalidFlag(String);

impl TryFrom<String> for Flag {
    type Error = InvalidFlag;

    fn try_from(flag: String) -> Result<Self, InvalidFlag> {
        let valid = flag.starts_with('-')
            && flag != "-"
            && flag != "--"
            && !flag.contains(|c: char| c == '=' || c == '\0' || c.is_whitespace());
        if valid {
            Ok(Self(flag))
        } else {
            Err(InvalidFlag(flag))
        }
    }
}

impl Flag {
    /// Derives `-k` from a one-character key and `--key` from a longer one.
    pub(crate) fn from_key(key: &str) -> Result<Self, InvalidFlag> {
        let dashes = if key.chars().count() == 1 { "-" } else { "--" };
        Self::try_from(format!("{dashes}{key}"))
    }

    pub(crate) fn as_str(&self) -> &str {
        &self.0
    }

    /// Returns `--no-x` for `--x`, or `None` for a single-dash flag.
    pub(crate) fn negated(&self) -> Option<String> {
        self.0.strip_prefix("--").map(|name| format!("--no-{name}"))
    }
}

/// The style of one option, with file-wide defaults already applied.
#[derive(Debug)]
pub(crate) struct OptStyle {
    pub(crate) list: ListStyle,
    pub(crate) bool: BoolStyle,
    pub(crate) assign: Assign,
    pub(crate) flag: Option<Flag>,
}

#[derive(Debug, Default)]
struct Overrides {
    list: Option<ListStyle>,
    bool: Option<BoolStyle>,
    assign: Option<Assign>,
    flag: Option<Flag>,
}

/// The parsed `style` table.
#[derive(Debug, Default)]
pub(crate) struct Style {
    list: ListStyle,
    bool: BoolStyle,
    assign: Assign,
    pub(crate) separator: bool,
    overrides: HashMap<String, Overrides>,
}

impl Style {
    pub(crate) fn parse(value: Option<&Value>) -> Result<Self, Error> {
        const KEYS: &[&str] = &["list", "bool", "assign", "separator", "opts"];

        let Some(style) = table(value, "style")? else {
            return Ok(Self::default());
        };
        check_keys(style, "style", KEYS)?;

        let mut overrides = HashMap::new();
        if let Some(opts) = table(style.get("opts"), "style.opts")? {
            for (key, value) in opts {
                let path = path::child("style.opts", key);
                if let Some(option) = table(Some(value), &path)? {
                    overrides.insert(key.clone(), Overrides::parse(option, &path)?);
                }
            }
        }

        Ok(Self {
            list: field(style, "style", "list")?.unwrap_or_default(),
            bool: field(style, "style", "bool")?.unwrap_or_default(),
            assign: field(style, "style", "assign")?.unwrap_or_default(),
            separator: field(style, "style", "separator")?.unwrap_or_default(),
            overrides,
        })
    }

    pub(crate) fn resolve(&self, key: &str) -> OptStyle {
        let default = Overrides::default();
        let option = self.overrides.get(key).unwrap_or(&default);
        OptStyle {
            list: option.list.clone().unwrap_or_else(|| self.list.clone()),
            bool: option.bool.unwrap_or(self.bool),
            assign: option.assign.unwrap_or(self.assign),
            flag: option.flag.clone(),
        }
    }
}

impl Overrides {
    fn parse(option: &Map<String, Value>, path: &str) -> Result<Self, Error> {
        check_keys(option, path, &["list", "bool", "assign", "flag"])?;
        Ok(Self {
            list: field(option, path, "list")?,
            bool: field(option, path, "bool")?,
            assign: field(option, path, "assign")?,
            flag: field(option, path, "flag")?,
        })
    }
}

/// Deserializes one field, so that a failure carries the field's own path.
/// Missing and null fields are unset.
fn field<T: DeserializeOwned>(
    table: &Map<String, Value>,
    path: &str,
    key: &str,
) -> Result<Option<T>, Error> {
    table.get(key).map_or(Ok(None), |value| {
        Option::<T>::deserialize(value)
            .map_err(|error| Error::invalid(path::child(path, key), error.to_string()))
    })
}

fn nonempty<'de, D: Deserializer<'de>>(deserializer: D) -> Result<String, D::Error> {
    let separator = String::deserialize(deserializer)?;
    if separator.is_empty() {
        return Err(D::Error::custom("the join separator cannot be empty"));
    }
    Ok(separator)
}
