use thiserror::Error;

use crate::job::MissingCommand;
use crate::render::Unquotable;

/// Anything that stops `vai` from finishing its work.
#[derive(Debug, Error)]
pub enum Error {
    /// Loading, parsing, lookup or expansion failed, or a command did not run.
    #[error(transparent)]
    Vai(#[from] vai::Error),

    /// An expansion has no program.
    #[error(transparent)]
    MissingCommand(#[from] MissingCommand),

    /// An argument cannot be printed as shell syntax.
    #[error(transparent)]
    Unquotable(#[from] Unquotable),
}
