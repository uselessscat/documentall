//! Edit scope: `apply` orchestration for surgical operations.

use std::path::Path;

use crate::adapters::fs_store::{self, FsErrorKind};
use crate::operations::change::current_revision;
use crate::operations::edit::{self, Scope};

use super::proposals::{run, Prepared};
use super::{prepare_root, Outcome};

/// Apply a batch of semantic operations to the documents or to their types.
///
/// `strict` promotes candidate warnings (including pending `_ack`
/// acknowledgements) to errors: the command fails without writing. Without
/// `strict`, pending acknowledgements are reported in `stale_acks`/`ack_needed`
/// and the write proceeds.
pub fn apply(
    base_root: &Path,
    scope: Scope,
    write: bool,
    ops_path: Option<&str>,
    expect_revision: Option<&str>,
    strict: bool,
) -> Outcome {
    apply_with_summary(base_root, scope, write, ops_path, expect_revision, strict, false)
}

pub fn apply_with_summary(
    base_root: &Path,
    scope: Scope,
    write: bool,
    ops_path: Option<&str>,
    expect_revision: Option<&str>,
    strict: bool,
    summary: bool,
) -> Outcome {
    let root = match prepare_root(base_root) {
        Ok(root) => root,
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

    run(&root, write, || prepare(&root, scope, &ops_text, expect_revision, strict, summary))
        .map_or_else(|outcome| outcome, |prepared| prepared.outcome)
}

/// Validate operations JSON and compute what it would write, without writing.
pub(super) fn prepare_text(
    root: &Path,
    scope: Scope,
    ops_text: &str,
    expect_revision: Option<&str>,
    strict: bool,
) -> Result<Prepared, Outcome> {
    prepare(root, scope, ops_text, expect_revision, strict, false)
}

fn prepare(
    root: &Path,
    scope: Scope,
    ops_text: &str,
    expect_revision: Option<&str>,
    strict: bool,
    summary: bool,
) -> Result<Prepared, Outcome> {
    let (change, result) = edit::prepare_batch(root, scope, ops_text, expect_revision, strict, summary)
        .map_err(|diagnostics| Outcome::load_failure(diagnostics, current_revision(root)))?;
    let data = if summary { result.summary } else { serde_json::to_value(&result).unwrap_or(serde_json::Value::Null) };
    let revision = Some(change.base_revision.clone());
    Ok(Prepared {
        change,
        outcome: Outcome::success(data, result.diagnostics, revision).omitted(result.omitted),
    })
}
