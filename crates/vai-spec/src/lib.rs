//! Command specifications for [`vai`](https://crates.io/crates/vai).
//!
//! A [`Cmd`] is built from a [`serde_json::Value`] document describing a
//! command, its options, and its positional arguments. It expands into an
//! ordered argument vector.
//!
//! Building one checks the document's schema, then what its values mean; see
//! [`Error`]. Expansion can then fail only on the extra arguments; see
//! [`AbsorbedExtra`].
//!
//! ```
//! use serde_json::json;
//! use vai_spec::Cmd;
//!
//! let cmd = Cmd::from_value(&json!({
//!     "command": ["external-cli", "build"],
//!     "opts": {"output": {"value": "result.txt", "assign": "equals"}, "verbose": true},
//!     "args": ["in.txt"],
//! }))?;
//!
//! assert_eq!(cmd.command(), ["external-cli", "build"]);
//! assert_eq!(
//!     cmd.to_argv(&[])?,
//!     ["external-cli", "build", "--output=result.txt", "--verbose", "in.txt"]
//! );
//! # Ok::<(), Box<dyn std::error::Error>>(())
//! ```
#![warn(missing_docs)]

mod cmd;
mod document;
/// Errors returned by specification parsing and expansion.
pub mod error;
mod expand;
mod path;
mod style;

pub use cmd::Cmd;
pub use error::{AbsorbedExtra, Error, SchemaError, SemanticError};
