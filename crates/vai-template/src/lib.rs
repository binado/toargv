//! Expand placeholders over a TOML or JSON value and inline lists.
//!
//! [`load_config`] reads the optional document. [`Template::parse`] reads the
//! template from its words. [`Expander`] resolves placeholders and returns one
//! [`Expansion`] per combination of values.
#![warn(missing_docs)]

/// Errors returned by loading and expansion.
pub mod error;
/// Placeholder combination.
pub mod expand;
/// One expanded template.
pub mod expansion;
mod list;
/// Configuration loading.
#[cfg(feature = "load")]
pub mod load;
mod lookup;
/// The glob language inside a placeholder.
pub mod pattern;
/// Finding placeholders in template words.
pub mod template;

pub use error::Error;
pub use expand::{Expander, Strategy};
pub use expansion::Expansion;
#[cfg(feature = "load")]
pub use load::load_config;
pub use template::Template;

#[cfg(doctest)]
#[doc = include_str!("../README.md")]
mod readme {}
