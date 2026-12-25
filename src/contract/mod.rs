//! Machine-readable contract: uniform JSON envelope and serialization helpers.

use serde_json::{json, Value};

use crate::domain::model::Diagnostic;
use crate::domain::profile::{Profile, DEFAULT_ACK_LIMIT};

pub const VERSION: &str = "0.1";

pub fn envelope(
    ok: bool,
    data: Value,
    diagnostics: &[Diagnostic],
    revision: Option<&str>,
) -> Value {
    json!({
        "ok": ok,
        "version": VERSION,
        "revision": revision,
        "data": data,
        "diagnostics": diagnostics,
    })
}

pub fn output_json(ok: bool, data: Value, diagnostics: &[Diagnostic], revision: Option<&str>) {
    let value = envelope(ok, data, diagnostics, revision);
    outln!(
        "{}",
        serde_json::to_string(&value).unwrap_or_else(|_| "{}".to_string())
    );
}

pub fn format_diagnostic(diagnostic: &Diagnostic) -> String {
    let location = match (diagnostic.file.as_str(), diagnostic.line, diagnostic.column) {
        ("", _, _) => String::new(),
        (file, Some(line), Some(column)) => format!("{file}:{line}:{column}"),
        (file, Some(line), None) => format!("{file}:{line}"),
        (file, _, _) => file.to_string(),
    };
    if location.is_empty() {
        format!("{}: {}", diagnostic.code, diagnostic.message)
    } else {
        format!("{location} {}: {}", diagnostic.code, diagnostic.message)
    }
}

pub fn print_diagnostics(diagnostics: &[Diagnostic]) {
    for diagnostic in diagnostics {
        outln!("{}", format_diagnostic(diagnostic));
    }
}

/// Deterministic JSON schema description of the profile (canonical types,
/// composition components, field origins, children, local types and coverage
/// rules).
pub fn profile_schema_json(profile: &Profile) -> Value {
    json!({
        "project": profile.project,
        "name": profile.project,
        "ack_limit": profile.ack_limit,
        "ack_limit_default": DEFAULT_ACK_LIMIT,
        "start": profile.start,
        "reserved_fields": ["_nid", "_hash", "_ack", "_flag", "_test"],
        "reserved_kinds": ["_type", "_field", "_coverage"],
        "reserved_namespaces": ["_std"],
        "types": &profile.types,
        "coverage": &profile.coverage,
    })
}

pub fn pretty_json(value: &Value) -> String {
    serde_json::to_string_pretty(value).unwrap_or_else(|_| "{}".to_string())
}

/// Any other failure to write, such as a full disk, is an I/O error.
pub(crate) fn write_stdout(text: std::fmt::Arguments) {
    use std::io::{ErrorKind, Write};
    if let Err(err) = std::io::stdout().write_fmt(text) {
        if err.kind() != ErrorKind::BrokenPipe {
            eprintln!("could not write to stdout: {err}");
            std::process::exit(2);
        }
    }
}
