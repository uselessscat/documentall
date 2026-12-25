//! Format scope: canonical `fmt --check|--write`.

use std::path::Path;

use crate::adapters::workspace::{self, load_project};
use crate::domain::model::{Diagnostic, Severity};
use crate::operations::change::{current_revision, PlannedChange};
use crate::operations::{fmt as fmt_ops, query, validate};

use super::proposals::turn;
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
    let lock = match write.then(|| turn(&root)).transpose() {
        Ok(lock) => lock,
        Err(outcome) => return outcome,
    };
    let project = match load_project(&root) {
        Ok(project) => project,
        Err(diagnostics) => return Outcome::load_failure(diagnostics, None),
    };
    let revision = query::project_revision(&project);
    let validation = validate::validate_project(&project);
    let validation = ExitPolicy::apply_strict(validation, strict);
    if validation
        .iter()
        .any(|diagnostic| diagnostic.severity == Severity::Error)
    {
        return Outcome::domain_failure(validation, Some(revision));
    }
    let change = match fmt_ops::plan_format(&project, scopes.as_deref()) {
        Ok(files) => PlannedChange::new(revision.clone(), files),
        Err(diagnostics) => return Outcome::load_failure(diagnostics, Some(revision)),
    };
    let changed_files = change.changed_files();
    let diff = change.diff();

    if check {
        let mut diagnostics = validation;
        for path in &changed_files {
            diagnostics.push(noncanonical_diagnostic(path));
        }
        let ok = changed_files.is_empty();
        let data = fmt_ops::FmtResult {
            mode: "check".to_string(),
            changed_files,
            diff,
            written: false,
        };
        let data = serde_json::to_value(&data).unwrap_or(serde_json::Value::Null);
        return Outcome::completed(ok, data, diagnostics, Some(revision));
    }

    // What is written has to be as valid as what was read.
    let validation = match fmt_ops::formatted(&project, &change.files) {
        Ok(formatted) => ExitPolicy::apply_strict(validate::validate_project(&formatted), strict),
        Err(diagnostics) => return Outcome::load_failure(diagnostics, Some(revision)),
    };
    if validation.iter().any(|diagnostic| diagnostic.severity == Severity::Error) {
        return Outcome::domain_failure(validation, Some(revision));
    }

    let written = !changed_files.is_empty();
    let mut revision = Some(revision);
    if let Some(lock) = lock.filter(|_| written) {
        revision = match change.persist(&root, &lock) {
            Ok(revision) => revision,
            Err(diagnostics) => return Outcome::load_failure(diagnostics, current_revision(&root)),
        };
    }
    let data = fmt_ops::FmtResult {
        mode: "write".to_string(),
        changed_files,
        diff,
        written,
    };
    let data = serde_json::to_value(&data).unwrap_or(serde_json::Value::Null);
    Outcome::completed(true, data, validation, revision)
}
