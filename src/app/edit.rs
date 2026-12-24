//! Edit scope: `apply` orchestration for surgical operations.

use std::path::Path;

use crate::adapters::fs_store::{self, FsErrorKind};
use crate::adapters::workspace::load_project;
use crate::operations::{edit, query};

use super::proposals::Prepared;
use super::{prepare_as_of, prepare_root, Outcome};

/// Apply a batch of semantic operations.
///
/// `strict` promotes candidate warnings (including pending `_ack`
/// acknowledgements) to errors: the command fails without writing. Without
/// `strict`, pending acknowledgements are reported in `stale_acks`/`ack_needed`
/// and the write proceeds.
pub fn apply(
    base_root: &Path,
    write: bool,
    ops_path: Option<&str>,
    expect_revision: Option<&str>,
    raw_as_of: Option<&str>,
    strict: bool,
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

    apply_text(&root, &ops_text, write, expect_revision, &as_of, strict)
}

/// Apply already read operations JSON over a resolved root.
pub(super) fn apply_text(
    root: &Path,
    ops_text: &str,
    write: bool,
    expect_revision: Option<&str>,
    as_of: &str,
    strict: bool,
) -> Outcome {
    match prepare_text(root, ops_text, expect_revision, as_of, strict) {
        Ok(prepared) if write => prepared.write(root),
        Ok(prepared) => prepared.outcome,
        Err(outcome) => outcome,
    }
}

/// Validate operations JSON and compute what it would write, without writing.
pub(super) fn prepare_text(
    root: &Path,
    ops_text: &str,
    expect_revision: Option<&str>,
    as_of: &str,
    strict: bool,
) -> Result<Prepared, Outcome> {
    let (change, result) = edit::prepare_ops(root, ops_text, Some(as_of), expect_revision, strict)
        .map_err(|diagnostics| {
            let revision = load_project(root, Some(as_of))
                .ok()
                .map(|project| query::project_revision(&project));
            Outcome::load_failure(diagnostics, revision)
        })?;
    let data = serde_json::to_value(&result).unwrap_or(serde_json::Value::Null);
    let revision = Some(change.base_revision.clone());
    Ok(Prepared {
        change,
        outcome: Outcome::success(data, result.diagnostics, revision),
    })
}
