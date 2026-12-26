//! Format scope: canonical `fmt --check|--write`.

use std::collections::BTreeSet;
use std::path::Path;

use crate::adapters::workspace::{self, load_project};
use crate::domain::model::{Diagnostic, Severity};
use crate::operations::change::{current_revision, PlannedChange};
use crate::operations::findings::count;
use crate::operations::{fmt as fmt_ops, query, validate};

use super::proposals::turn;
use super::{prepare_root, ExitPolicy, Outcome};

fn noncanonical_diagnostic(path: &str) -> Diagnostic {
    Diagnostic::error(
        "E-FMT-NONCANONICAL",
        "File is not in canonical format (run `dall fmt --write`)",
        path,
    )
}

/// `rehash` accepts the documents edited by hand: their `_hash` is computed
/// again, and only then are they valid.
pub fn fmt(
    base_root: &Path,
    check: bool,
    write: bool,
    rehash: bool,
    paths: &[String],
    strict: bool,
) -> Outcome {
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
    let mut project = match load_project(&root) {
        Ok(project) => project,
        Err(diagnostics) => return Outcome::load_failure(diagnostics, None),
    };
    let revision = query::project_revision(&project);
    let edited = if rehash { fmt_ops::rehash(&mut project, scopes.as_deref()) } else { BTreeSet::new() };
    let validation = validate::settle(validate::find_problems(&project), &edited);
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
        let omitted = count(&validation);
        let diagnostics = changed_files.iter().map(|path| noncanonical_diagnostic(path)).collect();
        let ok = changed_files.is_empty();
        let data = fmt_ops::FmtResult {
            mode: "check".to_string(),
            changed_files,
            diff,
            written: false,
        };
        let data = serde_json::to_value(&data).unwrap_or(serde_json::Value::Null);
        return Outcome::completed(ok, data, diagnostics, Some(revision)).omitted(omitted);
    }

    // What is written has to be as valid as what was read.
    let validation = match fmt_ops::formatted(&project, &change.files) {
        Ok(formatted) => ExitPolicy::apply_strict(validate::settle(validate::find_problems(&formatted), &edited), strict),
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
    // It only changes how files are written, so what is pending is not its news.
    Outcome::completed(true, data, Vec::new(), revision).omitted(count(&validation))
}
