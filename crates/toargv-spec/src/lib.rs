//! Command specifications for [`toargv`](https://crates.io/crates/toargv).
//!
//! A [`Spec`] is built from a [`serde_json::Value`] document describing a
//! command, its options, and its positional arguments. It expands into an
//! ordered argument vector.
//!
//! ```
//! use serde_json::json;
//! use toargv_spec::Spec;
//!
//! let spec = Spec::from_value(&json!({
//!     "command": ["external-cli", "build"],
//!     "opts": {"output": "result.txt", "verbose": true},
//!     "args": ["in.txt"],
//! }))?;
//!
//! assert_eq!(spec.command(), ["external-cli", "build"]);
//! assert_eq!(
//!     spec.arguments(&[])?,
//!     ["--output", "result.txt", "--verbose", "in.txt"]
//! );
//! # Ok::<(), toargv_spec::Error>(())
//! ```
#![warn(missing_docs)]

/// Errors returned by specification parsing and expansion.
pub mod error;
mod expand;
mod path;
/// The validated command specification.
pub mod spec;
mod style;

pub use error::Error;
pub use spec::Spec;
