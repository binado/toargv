//! Command specifications for [`vai`](https://crates.io/crates/vai).
//!
//! A [`Cmd`] is built from a [`serde_json::Value`] document describing a
//! command, its options, and its positional arguments. It expands into an
//! ordered argument vector.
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
//! # Ok::<(), vai_spec::Error>(())
//! ```
#![warn(missing_docs)]

/// The command specification.
pub mod cmd;
/// Errors returned by specification parsing and expansion.
pub mod error;
mod expand;
mod opt;
mod path;
mod style;

pub use cmd::Cmd;
pub use error::Error;
