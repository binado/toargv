use std::io;
use std::path::PathBuf;

use thiserror::Error;

/// A configuration, specification, rendering, or execution failure.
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

    /// The configuration has the wrong shape.
    #[error(transparent)]
    Schema(#[from] crate::spec::SchemaError),

    /// The configuration, with the extra arguments, cannot be expanded.
    #[error(transparent)]
    Semantic(#[from] crate::spec::SemanticError),

    /// The configuration format cannot be inferred and was not given.
    #[error("cannot infer the format of `{0}`: pass --format toml or --format json")]
    MissingFormat(PathBuf),

    /// Both the configuration and the caller name a program.
    #[error("--exec=PROGRAM cannot be used when the configuration sets `command`")]
    CommandConflict,

    /// A child process could not be started.
    #[error("failed to execute `{program}`: {source}")]
    Execute {
        /// Display form of the requested program.
        program: String,
        /// Underlying process-spawn error.
        #[source]
        source: io::Error,
    },

    /// Process execution was requested without a command.
    #[error("no command to run: set `command` in the configuration, or pass --exec=PROGRAM")]
    MissingCommand,

    /// An argument cannot be represented as safe shell syntax.
    #[error("argument cannot be represented in shell syntax: {0:?}")]
    Unquotable(String),
}
