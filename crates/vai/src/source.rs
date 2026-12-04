//! Names that select a document from inside a placeholder.

use std::fmt;
use std::str::FromStr;

use crate::error::SourceNameError;

/// The name a placeholder uses to select a document, as in `%{name:pattern}`.
///
/// A name starts with an ASCII letter or `_`, continues with ASCII letters,
/// digits, `_` or `-`, and is not `lit`, which selects an inline list.
#[derive(Clone, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub struct SourceName(String);

/// The prefix of an inline list, which no source may use.
pub(crate) const LIST_PREFIX: &str = "lit";

impl SourceName {
    /// The name as written.
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// Whether `text` has the shape of a source name, reserved or not.
pub(crate) fn is_identifier(text: &str) -> bool {
    let mut chars = text.chars();
    chars
        .next()
        .is_some_and(|c| c.is_ascii_alphabetic() || c == '_')
        && chars.all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-'))
}

impl FromStr for SourceName {
    type Err = SourceNameError;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        if !is_identifier(text) {
            Err(SourceNameError::Invalid(text.to_owned()))
        } else if text == LIST_PREFIX {
            Err(SourceNameError::Reserved)
        } else {
            Ok(Self(text.to_owned()))
        }
    }
}

impl fmt::Display for SourceName {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}
