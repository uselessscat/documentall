//! Edit scope: `apply` orchestration for surgical operations.

use std::path::Path;

use crate::adapters::fs_store::{self, FsErrorKind};
use crate::adapters::workspace::load_project;
use crate::operations::{edit, query};

use super::{prepare_as_of, prepare_root, Outcome};

pub fn apply(
    base_root: &Path,
    write: bool,
    ops_path: Option<&str>,
    expect_revision: Option<&str>,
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

    let source = ops_path.unwrap_or("-").to_string();
    let ops_text = match fs_store::read_ops_text(&root, &source) {
        Ok(text) => text,
        Err(err) => {
            return match err.kind {
                FsErrorKind::Usage => Outcome::usage(err.message),
                FsErrorKind::Io => Outcome::io(err.message),
            }
        }
    };

    let base_revision = load_project(&root, Some(&as_of))
        .ok()
        .map(|project| query::project_revision(&project));
    let result =
        match edit::apply_ops_with_expect(&root, &ops_text, write, Some(&as_of), expect_revision) {
            Ok(result) => result,
            Err(diagnostics) => return Outcome::load_failure(diagnostics, base_revision),
        };

    let data = serde_json::to_value(&result).unwrap_or(serde_json::Value::Null);
    Outcome::success(data, result.diagnostics, base_revision)
}
