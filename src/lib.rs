//! documentall — structured, verifiable documentation for systems and agents.
//!
//! Layering:
//! - [`domain`]: pure semantic model, identity, syntax parser and profile.
//! - [`operations`]: validation, queries and surgical edits over the domain.
//! - [`adapters`]: filesystem/workspace/clock infrastructure.
//! - [`contract`]: uniform machine-readable JSON envelope and serialization.
//! - [`app`]: use-case orchestration and exit/diagnostic policy.
//! - [`cli`]: argument parsing, human rendering and exit-code translation.

#![forbid(unsafe_code)]

/// `print!` that a reader may stop reading, as `head` does: that is not a
/// failure of the command, so it keeps its exit code.
macro_rules! out {
    ($($arg:tt)*) => { $crate::contract::write_stdout(format_args!($($arg)*)) };
}

/// `println!` with the rules of [`out!`].
macro_rules! outln {
    () => { out!("\n") };
    ($($arg:tt)*) => { out!("{}\n", format_args!($($arg)*)) };
}

pub mod adapters;
pub mod app;
pub mod cli;
pub mod contract;
pub mod domain;
pub mod operations;

pub use domain::{format, identity, model, syntax};
pub use operations::{edit, query, validate};

/// Compatibility facade for `profile`: pure domain profile types/parsing plus
/// the adapter loader and the contract schema serialization.
pub mod profile {
    pub use crate::adapters::workspace::load_profile;
    pub use crate::contract::profile_schema_json;
    pub use crate::domain::profile::*;
}

/// Simple CLI-oriented JSON wrapper compatible with `serde_json`.
pub use model::{Diagnostic, Severity, Span};
