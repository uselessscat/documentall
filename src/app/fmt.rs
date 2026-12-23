//! Format scope: canonical `fmt --check|--write`.

use std::path::Path;

use crate::adapters::workspace::{self, load_project};
use crate::domain::model::{Diagnostic, Severity};
use crate::operations::{fmt as fmt_ops, query, validate};

use super::{prepare_root, ExitPolicy, Outcome};

fn noncanonical_diagnostic(path: &str) -> Diagnostic {
    Diagnostic::error(
        "E-FMT-NONCANONICAL",
        "File is not in canonical format (run `documentall fmt --write`)",
        path,
    )
}

pub fn fmt(base_root: &Path, check: bool, write: bool, paths: &[String], strict: bool) -> Outcome {
    let root = match prepare_root(base_root) {
        Ok(root) => root,
        Err(outcome) => return outcome,
    };
    let scopes = if paths.is_empty() {
        None
    } else {
        match workspace::resolve_check_scopes(&root, paths) {
            Ok(scopes) => Some(scopes),
            Err(message) => return Outcome::usage(message),
        }
    };
    let project = match load_project(&root, None) {
        Ok(project) => project,
        Err(diagnostics) => return Outcome::load_failure(diagnostics, None),
    };
    let revision = query::project_revision(&project);
    let validation = validate::validate_project(&project, None);
    let validation = ExitPolicy::apply_strict(validation, strict);
    if validation
        .iter()
        .any(|diagnostic| diagnostic.severity == Severity::Error)
    {
        return Outcome::domain_failure(validation, Some(revision));
    }
    let changes = match fmt_ops::plan_format(&project, scopes.as_deref()) {
        Ok(changes) => changes,
        Err(diagnostics) => return Outcome::load_failure(diagnostics, Some(revision)),
    };
    let changed_files: Vec<String> = changes.iter().map(|change| change.path.clone()).collect();
    let diff = fmt_ops::format_diff(&changes);

    if check {
        let mut diagnostics = validation;
        for change in &changes {
            diagnostics.push(noncanonical_diagnostic(&change.path));
        }
        let ok = changes.is_empty();
        let data = fmt_ops::FmtResult {
            mode: "check".to_string(),
            changed_files,
            diff,
            written: false,
        };
        let data = serde_json::to_value(&data).unwrap_or(serde_json::Value::Null);
        return Outcome::completed(ok, data, diagnostics, Some(revision));
    }

    let written = !changes.is_empty();
    if write && written {
        if let Err(diagnostic) = fmt_ops::write_formatted(&root, &changes) {
            return Outcome::load_failure(vec![diagnostic], Some(revision));
        }
    }
    let data = fmt_ops::FmtResult {
        mode: "write".to_string(),
        changed_files,
        diff,
        written,
    };
    let data = serde_json::to_value(&data).unwrap_or(serde_json::Value::Null);
    Outcome::completed(true, data, validation, Some(revision))
}
