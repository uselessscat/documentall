//! Read scope: node inspection commands (`get`, `search`, `refs`, `impact`, `context`).

use std::path::Path;

use serde_json::{json, Value};

use crate::adapters::workspace::{load_project, LoadedProject};
use crate::domain::model::Diagnostic;
use crate::operations::{query, search as finder, validate};

use super::{not_found_diagnostic, prepare_root, ExitPolicy, Outcome};

pub(super) struct ReadContext {
    pub project: LoadedProject,
    pub revision: String,
    pub diagnostics: Vec<Diagnostic>,
}

pub(super) fn load_for_read(root: &Path) -> Result<ReadContext, Outcome> {
    let project = load_project(root)
        .map_err(|diagnostics| Outcome::load_failure(diagnostics, None))?;
    let revision = query::project_revision(&project);
    let diagnostics = validate::validate_project(&project);
    if diagnostics.iter().any(ExitPolicy::is_blocking_read_error) {
        return Err(Outcome::domain_failure(diagnostics, Some(revision)));
    }
    Ok(ReadContext {
        project,
        revision,
        diagnostics,
    })
}

pub fn get(base_root: &Path, id: &str) -> Outcome {
    let root = match prepare_root(base_root) {
        Ok(root) => root,
        Err(outcome) => return outcome,
    };
    let context = match load_for_read(&root) {
        Ok(context) => context,
        Err(outcome) => return outcome,
    };
    match query::get_node(&context.project, id) {
        Ok(data) => Outcome::success(data, context.diagnostics, Some(context.revision)),
        Err(diagnostics) => Outcome::domain_failure(diagnostics, Some(context.revision)),
    }
}

pub fn search(base_root: &Path, request: &finder::Request) -> Outcome {
    let nothing = |values: &[String]| values.iter().all(|value| value.trim().is_empty());
    let filters = [&request.ids, &request.kinds, &request.folders];
    if request.query.trim().is_empty() && filters.into_iter().all(|values| nothing(values)) {
        return Outcome::usage("search requires a query, --id, --kind or --folder");
    }
    let root = match prepare_root(base_root) {
        Ok(root) => root,
        Err(outcome) => return outcome,
    };
    let context = match load_for_read(&root) {
        Ok(context) => context,
        Err(outcome) => return outcome,
    };
    match finder::search(&context.project, request) {
        Ok(found) => {
            let data = serde_json::to_value(&found).unwrap_or(Value::Null);
            Outcome::success(data, context.diagnostics, Some(context.revision))
        }
        Err(diagnostics) => Outcome::domain_failure(diagnostics, Some(context.revision)),
    }
}

pub fn refs(base_root: &Path, id: &str) -> Outcome {
    let root = match prepare_root(base_root) {
        Ok(root) => root,
        Err(outcome) => return outcome,
    };
    let context = match load_for_read(&root) {
        Ok(context) => context,
        Err(outcome) => return outcome,
    };
    match query::refs_for(&context.project, id) {
        Ok(data) => Outcome::success(data, context.diagnostics, Some(context.revision)),
        Err(diagnostics) => Outcome::domain_failure(diagnostics, Some(context.revision)),
    }
}

pub fn impact(base_root: &Path, id: &str) -> Outcome {
    let root = match prepare_root(base_root) {
        Ok(root) => root,
        Err(outcome) => return outcome,
    };
    let context = match load_for_read(&root) {
        Ok(context) => context,
        Err(outcome) => return outcome,
    };
    match query::impact_of(&context.project, id) {
        Ok(dependents) => Outcome::success(json!({ "dependents": dependents }), context.diagnostics, Some(context.revision)),
        Err(diagnostics) => Outcome::domain_failure(diagnostics, Some(context.revision)),
    }
}

pub fn context(
    base_root: &Path,
    id: &str,
    max_bytes: Option<usize>,
) -> Outcome {
    let root = match prepare_root(base_root) {
        Ok(root) => root,
        Err(outcome) => return outcome,
    };
    let context = match load_for_read(&root) {
        Ok(context) => context,
        Err(outcome) => return outcome,
    };
    if context.project.find_node(id).is_none() {
        return Outcome::domain_failure(vec![not_found_diagnostic(id)], Some(context.revision));
    }
    let result = query::context_for(&context.project, &context.diagnostics, id, max_bytes);
    let data = serde_json::to_value(&result).unwrap_or(Value::Null);
    Outcome::success(data, context.diagnostics, Some(context.revision))
}
