//! Merge scope: `resolve`, which only writes with `--write`.

use std::path::Path;

use crate::adapters::fs_store::apply_changes;
use crate::adapters::workspace;
use crate::domain::model::Severity;
use crate::operations::change::current_revision;
use crate::operations::resolve::plan_resolve;
use crate::operations::{query, validate};

use super::proposals::turn;
use super::{prepare_root, Outcome};

/// Settle the conflicts of a merge that are only of `_hash` and `_ack`. Other
/// errors of the merged project do not stop it, because the marks have to go
/// first; they are reported, and `check` is the gate.
pub fn resolve(base_root: &Path, write: bool, paths: &[String]) -> Outcome {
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
    let mut plan = match plan_resolve(&root, scopes.as_deref()) {
        Ok(plan) => plan,
        Err(diagnostics) => return Outcome::load_failure(diagnostics, None),
    };
    let mut revision = Some(query::project_revision(&plan.project));
    if lock.is_some() {
        // There is no revision to compare with, since the project did not load:
        // each file has to be as it was read.
        if let Err(diagnostic) = apply_changes(&root, &plan.files) {
            return Outcome::load_failure(vec![diagnostic], None);
        }
        plan.result.dry_run = false;
        revision = current_revision(&root);
    }
    let data = serde_json::to_value(&plan.result).unwrap_or(serde_json::Value::Null);
    Outcome::completed(true, data, validate::validate_project(&plan.project), revision)
        .showing(|diagnostic| diagnostic.severity == Severity::Error)
}
