//! Profile scope: `schema` inspection.

use std::path::Path;

use crate::adapters::workspace::load_project;
use crate::contract::profile_schema_json;
use crate::operations::query;

use super::{prepare_root, Outcome};

pub fn schema(base_root: &Path) -> Outcome {
    let root = match prepare_root(base_root) {
        Ok(root) => root,
        Err(outcome) => return outcome,
    };
    let project = match load_project(&root, None) {
        Ok(project) => project,
        Err(diagnostics) => return Outcome::load_failure(diagnostics, None),
    };
    let data = profile_schema_json(&project.profile_in_use());
    Outcome::success(data, Vec::new(), Some(query::project_revision(&project)))
}
