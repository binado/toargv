use thiserror::Error;

/// An invalid command specification or argument-expansion failure.
///
/// Paths name the offending configuration value, such as `opts.versions[1]`.
#[derive(Clone, Debug, Eq, Error, PartialEq)]
pub enum Error {
    /// The document is not a table.
    #[error("the configuration must be a table")]
    NotATable,

    /// A table with a fixed schema contains an unknown key.
    #[error("unknown key `{path}`; expected one of: {}", expected.join(", "))]
    UnknownKey {
        /// Path of the unknown key.
        path: String,
        /// Keys the containing table accepts.
        expected: &'static [&'static str],
    },

    /// A top-level key was placed inside `opts`.
    #[error(
        "`{path}` is not an option: move above `[opts]`, \
         or use another key with `flag = \"--{key}\"` in its style"
    )]
    MisplacedKey {
        /// Path of the misplaced key.
        path: String,
        /// The top-level key.
        key: String,
    },

    /// A value has the wrong type or form.
    #[error("invalid value at `{path}`: {message}")]
    InvalidValue {
        /// Path of the invalid value.
        path: String,
        /// Why the value is invalid.
        message: String,
    },

    /// An option key cannot be written as a flag.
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

    /// A trailing spread option would absorb the arguments after it.
    #[error(
        "`{path}` is a spread list and would absorb the argument after it: {next:?}; \
         set `style.separator`, or move another option after it"
    )]
    UnboundedSpread {
        /// Path of the spread option.
        path: String,
        /// The first argument that would be absorbed.
        next: String,
    },
}

impl Error {
    pub(crate) fn invalid(path: impl Into<String>, message: impl Into<String>) -> Self {
        Self::InvalidValue {
            path: path.into(),
            message: message.into(),
        }
    }
}
