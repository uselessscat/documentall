//! Read scope: node inspection commands (`get`, `refs`, `impact`, `context`).

use std::path::Path;

use serde_json::Value;

use crate::adapters::workspace::{load_project, LoadedProject};
use crate::domain::model::Diagnostic;
use crate::operations::{query, validate};

use super::{not_found_diagnostic, prepare_as_of, prepare_root, ExitPolicy, Outcome};

pub(super) struct ReadContext {
    pub project: LoadedProject,
    pub revision: String,
    pub diagnostics: Vec<Diagnostic>,
}

pub(super) fn load_for_read(root: &Path, as_of: &str) -> Result<ReadContext, Outcome> {
    let project = load_project(root, Some(as_of))
        .map_err(|diagnostics| Outcome::load_failure(diagnostics, None))?;
    let revision = query::project_revision(&project);
    let diagnostics = validate::validate_project(&project, Some(as_of));
    if diagnostics.iter().any(ExitPolicy::is_blocking_read_error) {
        return Err(Outcome::domain_failure(diagnostics, Some(revision)));
    }
    Ok(ReadContext {
        project,
        revision,
        diagnostics,
    })
}

pub fn get(base_root: &Path, id: &str, raw_as_of: Option<&str>) -> Outcome {
    let root = match prepare_root(base_root) {
        Ok(root) => root,
        Err(outcome) => return outcome,
    };
    let as_of = match prepare_as_of(raw_as_of) {
        Ok(value) => value,
        Err(outcome) => return outcome,
    };
    let context = match load_for_read(&root, &as_of) {
        Ok(context) => context,
        Err(outcome) => return outcome,
    };
    match query::get_node_with_as_of(&context.project, id, Some(&as_of)) {
        Ok(data) => Outcome::success(data, context.diagnostics, Some(context.revision)),
        Err(diagnostics) => Outcome::domain_failure(diagnostics, Some(context.revision)),
    }
}

pub fn refs(base_root: &Path, id: &str, raw_as_of: Option<&str>) -> Outcome {
    let root = match prepare_root(base_root) {
        Ok(root) => root,
        Err(outcome) => return outcome,
    };
    let as_of = match prepare_as_of(raw_as_of) {
        Ok(value) => value,
        Err(outcome) => return outcome,
    };
    let context = match load_for_read(&root, &as_of) {
        Ok(context) => context,
        Err(outcome) => return outcome,
    };
    match query::refs_for_as_of(&context.project, id, Some(&as_of)) {
        Ok(data) => Outcome::success(data, context.diagnostics, Some(context.revision)),
        Err(diagnostics) => Outcome::domain_failure(diagnostics, Some(context.revision)),
    }
}

pub fn impact(base_root: &Path, id: &str, raw_as_of: Option<&str>) -> Outcome {
    let root = match prepare_root(base_root) {
        Ok(root) => root,
        Err(outcome) => return outcome,
    };
    let as_of = match prepare_as_of(raw_as_of) {
        Ok(value) => value,
        Err(outcome) => return outcome,
    };
    let context = match load_for_read(&root, &as_of) {
        Ok(context) => context,
        Err(outcome) => return outcome,
    };
    match query::impact_of(&context.project, id) {
        Ok(data) => Outcome::success(data, context.diagnostics, Some(context.revision)),
        Err(diagnostics) => Outcome::domain_failure(diagnostics, Some(context.revision)),
    }
}

pub fn context(
    base_root: &Path,
    id: &str,
    max_bytes: Option<usize>,
    raw_as_of: Option<&str>,
) -> Outcome {
    let root = match prepare_root(base_root) {
        Ok(root) => root,
        Err(outcome) => return outcome,
    };
    let as_of = match prepare_as_of(raw_as_of) {
        Ok(value) => value,
        Err(outcome) => return outcome,
    };
    let context = match load_for_read(&root, &as_of) {
        Ok(context) => context,
        Err(outcome) => return outcome,
    };
    if context.project.find_node(id).is_none() {
        return Outcome::domain_failure(vec![not_found_diagnostic(id)], Some(context.revision));
    }
    let result = query::context_for_as_of(&context.project, id, max_bytes, Some(&as_of));
    let data = serde_json::to_value(&result).unwrap_or(Value::Null);
    Outcome::success(data, context.diagnostics, Some(context.revision))
}
