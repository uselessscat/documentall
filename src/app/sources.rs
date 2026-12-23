//! External sources scope: `sources` status report.

use std::collections::BTreeSet;
use std::path::Path;

use crate::adapters::workspace::load_project;
use crate::domain::model::{Diagnostic, Severity};
use crate::domain::profile::STD_SOURCE_TYPE;
use crate::operations::{query, validate};

use super::{prepare_as_of, prepare_root, ExitPolicy, Outcome};

pub fn sources(base_root: &Path, raw_as_of: Option<&str>, strict: bool) -> Outcome {
    let root = match prepare_root(base_root) {
        Ok(root) => root,
        Err(outcome) => return outcome,
    };
    let as_of = match prepare_as_of(raw_as_of) {
        Ok(value) => value,
        Err(outcome) => return outcome,
    };
    let project = match load_project(&root, Some(&as_of)) {
        Ok(project) => project,
        Err(diagnostics) => return Outcome::load_failure(diagnostics, None),
    };
    let revision = query::project_revision(&project);
    let source_ids: BTreeSet<String> = project
        .all_nodes()
        .into_iter()
        .filter(|node| node.kind == STD_SOURCE_TYPE)
        .map(|node| node.id.clone())
        .collect();
    let diagnostics: Vec<Diagnostic> = validate::validate_project(&project, Some(&as_of))
        .into_iter()
        .filter(|diagnostic| {
            diagnostic.code.starts_with("E-SOURCE")
                || diagnostic.code.starts_with("W-SOURCE")
                || diagnostic
                    .node
                    .as_deref()
                    .map(|node| source_ids.contains(node))
                    .unwrap_or(false)
                || diagnostic.severity == Severity::Error
        })
        .collect();
    let diagnostics = ExitPolicy::apply_strict(diagnostics, strict);
    let ok = !ExitPolicy::has_errors(&diagnostics);
    let data = query::sources_report(&project, Some(&as_of));
    Outcome::completed(ok, data, diagnostics, Some(revision))
}
