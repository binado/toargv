//! Command specifications for [`vai`](https://crates.io/crates/vai).
//!
//! A [`Spec`] is built from a [`serde_json::Value`] document describing a
//! command, its options, and its positional arguments. It expands into an
//! ordered argument vector.
//!
//! ```
//! use serde_json::json;
//! use vai_spec::Spec;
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
//! # Ok::<(), vai_spec::Error>(())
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
