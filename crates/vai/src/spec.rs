//! Command specifications.
//!
//! A [`CmdConfig`] is built from a [`serde_json::Value`] document describing a
//! command, its options, and its positional arguments, and checks only the
//! document's schema. [`CmdConfig::expand`] then checks what its values mean and
//! expands it into arguments.
//!
//! ```
//! use serde_json::json;
//! use vai::spec::CmdConfig;
//!
//! let config = CmdConfig::from_value(&json!({
//!     "command": ["external-cli", "build"],
//!     "opts": {"output": {"value": "result.txt", "assign": "equals"}, "verbose": true},
//!     "args": ["in.txt"],
//! }))?;
//! let expansion = config.expand(&[])?;
//!
//! assert_eq!(expansion.command, ["external-cli", "build"]);
//! assert_eq!(
//!     expansion.arguments,
//!     ["--output=result.txt", "--verbose", "in.txt"]
//! );
//! # Ok::<(), Box<dyn std::error::Error>>(())
//! ```

mod config;
/// Errors returned by specification parsing and expansion.
pub mod error;
mod expand;
mod expansion;
mod path;
mod style;

pub use config::CmdConfig;
pub use error::{SchemaError, SemanticError};
pub use expansion::Expansion;
