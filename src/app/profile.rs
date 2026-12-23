//! Profile scope: `schema` inspection.

use std::path::Path;

use crate::adapters::workspace::{load_profile, load_project};
use crate::contract::profile_schema_json;
use crate::operations::query;

use super::{prepare_root, Outcome};

pub fn schema(base_root: &Path) -> Outcome {
    let root = match prepare_root(base_root) {
        Ok(root) => root,
        Err(outcome) => return outcome,
    };
    let profile = match load_profile(&root) {
        Ok(profile) => profile,
        Err(diagnostics) => return Outcome::load_failure(diagnostics, None),
    };
    let revision = load_project(&root, None)
        .ok()
        .map(|project| query::project_revision(&project));
    let data = profile_schema_json(&profile);
    Outcome::success(data, Vec::new(), revision)
}
