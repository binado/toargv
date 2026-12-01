use thiserror::Error as ThisError;

/// A document that does not describe a command, by the stage that rejected it.
///
/// The schema of the whole document is checked first, so a [`SemanticError`]
/// means the schema is valid.
///
/// Paths name the offending configuration value, such as `opts.versions[1]`.
#[derive(Clone, Debug, Eq, PartialEq, ThisError)]
pub enum Error {
    /// The document has the wrong shape.
    #[error(transparent)]
    Schema(#[from] SchemaError),

    /// A value of the right shape cannot be used.
    #[error(transparent)]
    Semantic(#[from] SemanticError),
}

/// A value has the wrong type, a required key is missing, or a table with a
/// fixed schema has an unknown key.
#[derive(Clone, Debug, Eq, PartialEq, ThisError)]
#[error("{}", describe_schema(.path, .message))]
pub struct SchemaError {
    /// Path of the rejected value or unknown key, or of the table missing a
    /// key. Empty for the document itself.
    pub path: String,
    /// Why the value does not fit the schema.
    pub message: String,
}

fn describe_schema(path: &str, message: &str) -> String {
    if path.is_empty() {
        format!("invalid configuration: {message}")
    } else {
        format!("invalid configuration at `{path}`: {message}")
    }
}

/// A well-formed document that cannot be turned into a command.
#[derive(Clone, Debug, Eq, PartialEq, ThisError)]
pub enum SemanticError {
    /// A top-level key was placed inside `opts`.
    #[error(
        "`{path}` is not an option: move above `[opts]`, \
         or use another key with `flag = \"--{key}\"` in the option's table"
    )]
    MisplacedKey {
        /// Path of the misplaced key.
        path: String,
        /// The top-level key.
        key: String,
    },

    /// A value cannot be used.
    #[error("invalid value at `{path}`: {message}")]
    InvalidValue {
        /// Path of the invalid value.
        path: String,
        /// Why the value is invalid.
        message: String,
    },

    /// An option cannot be written as a flag.
    #[error("invalid option `{path}`: {message}")]
    InvalidOption {
        /// Path of the option.
        path: String,
        /// Why the option cannot be written.
        message: String,
    },

    /// An element of a joined list contains the separator.
    #[error("`{path}` contains the join separator {separator:?}")]
    JoinCollision {
        /// Path of the list element.
        path: String,
        /// The configured separator.
        separator: String,
    },

    /// A final spread option would absorb the positional arguments.
    #[error(
        "`{path}` is a spread list and would absorb the argument after it: {next:?}; \
         set `style.separator`, or move an option after the spread"
    )]
    UnboundedSpread {
        /// Path of the spread option.
        path: String,
        /// The first argument that would be absorbed.
        next: String,
    },
}

impl SemanticError {
    pub(crate) fn invalid(path: impl Into<String>, message: impl Into<String>) -> Self {
        Self::InvalidValue {
            path: path.into(),
            message: message.into(),
        }
    }
}

/// A final spread option would absorb the first extra argument.
#[derive(Clone, Debug, Eq, PartialEq, ThisError)]
#[error(
    "`{path}` is a spread list and would absorb the extra argument after it: {next:?}; \
     move an option after the spread, or start the extra arguments with a flag"
)]
pub struct AbsorbedExtra {
    /// Path of the spread option.
    pub path: String,
    /// The extra argument that would be absorbed.
    pub next: String,
}
