use serde::{Deserialize, Serialize};

use crate::ParseError;

/// A command as a program and its arguments, run directly, never through a
/// shell. It always has a program.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(try_from = "Vec<String>", into = "Vec<String>")]
pub struct Argv(Vec<String>);

impl Argv {
    /// Checks that `words` has a program.
    ///
    /// # Errors
    ///
    /// [`ParseError::EmptyArgv`] when `words` is empty.
    pub fn new(words: Vec<String>) -> Result<Self, ParseError> {
        if words.is_empty() {
            return Err(ParseError::EmptyArgv);
        }
        Ok(Self(words))
    }

    /// The program.
    pub fn program(&self) -> &str {
        &self.0[0]
    }

    /// The arguments after the program.
    pub fn args(&self) -> &[String] {
        &self.0[1..]
    }

    /// The program followed by its arguments.
    pub fn words(&self) -> &[String] {
        &self.0
    }
}

impl TryFrom<Vec<String>> for Argv {
    type Error = ParseError;

    fn try_from(words: Vec<String>) -> Result<Self, ParseError> {
        Self::new(words)
    }
}

impl From<Argv> for Vec<String> {
    fn from(argv: Argv) -> Self {
        argv.0
    }
}
