use thiserror::Error;

use crate::job::MissingCommand;

/// Anything that stops `vai` from finishing its work.
#[derive(Debug, Error)]
pub enum Error {
    /// Loading, parsing, lookup or expansion failed.
    #[error(transparent)]
    Template(#[from] vai_template::Error),

    /// A command could not be run, or shown as shell syntax.
    #[error(transparent)]
    Exec(#[from] vai_exec::Error),

    /// An expansion has no program.
    #[error(transparent)]
    MissingCommand(#[from] MissingCommand),
}
