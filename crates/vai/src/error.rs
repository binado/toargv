use std::io;
use std::path::PathBuf;

use thiserror::Error;

use crate::input::InputError;

/// Anything that stops `vai` from finishing its work.
#[derive(Debug, Error)]
pub enum Error {
    /// Standard input could not be read.
    #[error("failed to read standard input: {0}")]
    ReadStdin(#[source] io::Error),

    /// The input file could not be read.
    #[error("failed to read `{}`: {source}", path.display())]
    ReadFile {
        path: PathBuf,
        #[source]
        source: io::Error,
    },

    /// A line of the command list is not a command.
    #[error(transparent)]
    Input(#[from] InputError),

    /// A command could not be run, or shown as shell syntax.
    #[error(transparent)]
    Exec(#[from] vai_exec::Error),

    /// The subcommand belongs to the daemon, which does not exist yet.
    #[error("`vai {0}` is not implemented yet")]
    NotImplemented(&'static str),
}
