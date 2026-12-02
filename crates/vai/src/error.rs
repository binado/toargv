use std::io;
use std::path::PathBuf;

use thiserror::Error;

/// A configuration, template, expansion, rendering, or execution failure.
#[derive(Debug, Error)]
pub enum Error {
    /// A configuration file could not be read.
    #[error("failed to read `{path}`: {source}")]
    Read {
        /// Path that could not be read.
        path: PathBuf,
        /// Underlying filesystem error.
        #[source]
        source: io::Error,
    },

    /// The configuration path has an unsupported extension.
    #[error("configuration file `{0}` must have a .toml or .json extension, or pass --format")]
    UnsupportedConfigFormat(PathBuf),

    /// A TOML or JSON configuration could not be parsed.
    #[error("failed to parse {format} configuration `{path}`: {message}")]
    ParseConfig {
        /// Path to the invalid configuration.
        path: PathBuf,
        /// Human-readable configuration format.
        format: &'static str,
        /// Parser error message.
        message: String,
    },

    /// A template word could not be parsed.
    #[error(transparent)]
    Template(#[from] TemplateError),

    /// A placeholder path does not resolve to a usable value.
    #[error(transparent)]
    Lookup(#[from] LookupError),

    /// Placeholders could not be combined into commands.
    #[error(transparent)]
    Expand(#[from] ExpandError),

    /// The configuration format cannot be inferred and was not given.
    #[error("cannot infer the format of `{0}`: pass --format toml or --format json")]
    MissingFormat(PathBuf),

    /// A child process could not be started.
    #[error("failed to execute `{program}`: {source}")]
    Execute {
        /// Display form of the requested program.
        program: String,
        /// Underlying process-spawn error.
        #[source]
        source: io::Error,
    },

    /// Process execution was requested and the template names no program.
    #[error("no command to run: the template is empty")]
    MissingCommand,

    /// An argument cannot be represented as safe shell syntax.
    #[error("argument cannot be represented in shell syntax: {0:?}")]
    Unquotable(String),
}

/// A template word is not a valid pattern of literals and placeholders.
#[derive(Clone, Debug, Eq, PartialEq, Error)]
#[error("invalid template argument {argument} at byte {offset}: {message}")]
pub struct TemplateError {
    /// Index of the template word, starting at zero.
    pub argument: usize,
    /// Byte offset of the invalid span in that word.
    pub offset: usize,
    /// Why the word could not be parsed.
    pub message: String,
}

impl TemplateError {
    pub(crate) fn new(argument: usize, offset: usize, message: impl Into<String>) -> Self {
        Self {
            argument,
            offset,
            message: message.into(),
        }
    }
}

/// A placeholder path does not select a string, number, or boolean.
#[derive(Clone, Debug, Eq, PartialEq, Error)]
#[error("{}", lookup_message(path, message))]
pub struct LookupError {
    /// Configuration path of the rejected value. Empty at the document root.
    pub path: String,
    /// Why the value cannot be used.
    pub message: String,
}

impl LookupError {
    pub(crate) fn new(path: impl Into<String>, message: impl Into<String>) -> Self {
        Self {
            path: path.into(),
            message: message.into(),
        }
    }
}

fn lookup_message(path: &str, message: &str) -> String {
    if path.is_empty() {
        format!("invalid value: {message}")
    } else {
        format!("invalid value at `{path}`: {message}")
    }
}

/// Varying placeholders could not be combined.
#[derive(Clone, Debug, Eq, PartialEq, Error)]
pub enum ExpandError {
    /// Two or more varying placeholders were given no strategy.
    #[error("{}", strategy_required(paths))]
    StrategyRequired {
        /// Placeholder paths, in template order.
        paths: Vec<String>,
    },

    /// `loop` was asked to pair an object axis with an array axis.
    #[error("`loop` cannot pair an object (`{object}`) with an array (`{array}`)")]
    LoopKind {
        /// Placeholder path of the object axis.
        object: String,
        /// Placeholder path of the array axis.
        array: String,
    },

    /// `loop` object axes do not have the same keys.
    #[error("`loop` cannot pair `{first}` and `{other}`: different key sets")]
    LoopKeys {
        /// Placeholder path of the first axis.
        first: String,
        /// Placeholder path of the axis whose keys differ.
        other: String,
    },

    /// The cartesian product of the axes does not fit in `usize`.
    #[error("`matrix` of {} is too large to expand", path_list(paths))]
    MatrixTooLarge {
        /// Placeholder paths, in template order.
        paths: Vec<String>,
    },

    /// `loop` array axes do not have the same length.
    #[error("`loop` cannot pair `{first}` and `{other}`: lengths {first_len} and {other_len}")]
    LoopLength {
        /// Placeholder path of the first axis.
        first: String,
        /// Placeholder path of the axis whose length differs.
        other: String,
        /// Length of the first axis.
        first_len: usize,
        /// Length of the other axis.
        other_len: usize,
    },
}

fn strategy_required(paths: &[String]) -> String {
    format!(
        "two or more varying placeholders require `-s loop` or `-s matrix`: {}",
        path_list(paths)
    )
}

fn path_list(paths: &[String]) -> String {
    paths
        .iter()
        .map(|path| format!("`{path}`"))
        .collect::<Vec<_>>()
        .join(", ")
}
