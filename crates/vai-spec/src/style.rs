use serde::de::Error as _;
use serde::{Deserialize, Deserializer};
use thiserror::Error as ThisError;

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

/// File-wide defaults for option expansion.
#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq)]
#[serde(deny_unknown_fields)]
pub(crate) struct Style {
    pub(crate) list: Option<ListStyle>,
    pub(crate) bool: Option<BoolStyle>,
    pub(crate) assign: Option<Assign>,
    pub(crate) separator: Option<bool>,
}

fn nonempty<'de, D: Deserializer<'de>>(deserializer: D) -> Result<String, D::Error> {
    let separator = String::deserialize(deserializer)?;
    if separator.is_empty() {
        return Err(D::Error::custom("the join separator cannot be empty"));
    }
    Ok(separator)
}
