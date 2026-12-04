use thiserror::Error;

use crate::job::MissingCommand;
use crate::runner;

/// Anything that stops `vai` from finishing its work.
#[derive(Debug, Error)]
pub enum Error {
    /// Loading, parsing, lookup or expansion failed.
    #[error(transparent)]
    Template(#[from] vai::Error),

    /// A command could not be run, or shown as shell syntax.
    #[error(transparent)]
    Exec(#[from] runner::Error),

    /// An expansion has no program.
    #[error(transparent)]
    MissingCommand(#[from] MissingCommand),
}
