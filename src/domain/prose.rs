//! Registry of prose formats: how the text of a `prose` field is to be read.
//!
//! The engine stores and hashes prose literally whatever its format; a format
//! is only a name that a profile may declare and that each output (the viewer
//! and its HTML export today) maps to its own rendering strategy. Every check
//! goes through this registry, so a new format never needs a new branch.

/// Format of a `prose` field that declares none.
pub const DEFAULT_FORMAT: &str = "markdown";

const BUILTIN: &[&str] = &[DEFAULT_FORMAT, "text", "code"];

/// Registered format names, in the order shown to users.
pub fn formats() -> impl Iterator<Item = &'static str> {
    BUILTIN.iter().copied()
}

pub fn is_registered(name: &str) -> bool {
    formats().any(|format| format == name)
}
