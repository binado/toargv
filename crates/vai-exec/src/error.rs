use std::io;
use std::path::PathBuf;

use thiserror::Error;

/// A command could not be run, its log could not be written, or it cannot be
/// shown as shell syntax.
#[derive(Debug, Error)]
#[non_exhaustive]
pub enum Error {
    /// A child process could not be started or waited for.
    #[error("failed to execute `{program}`: {source}")]
    Execute {
        /// Display form of the requested program.
        program: String,
        /// Underlying process-spawn error.
        #[source]
        source: io::Error,
    },

    /// A log file or directory for a parallel run could not be written.
    #[error("failed to write log `{path}`: {source}")]
    Log {
        /// Path that could not be written.
        path: PathBuf,
        /// Underlying filesystem error.
        #[source]
        source: io::Error,
    },

    /// An argument cannot be represented as safe shell syntax.
    #[error("argument cannot be represented in shell syntax: {0:?}")]
    Unquotable(String),
}
