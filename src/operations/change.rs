//! A prepared change: the exact bytes one edit will persist, computed and
//! validated without touching the project.
//!
//! `apply`, `ack`, `fmt` and the viewer share it: they all write with the same
//! guarantees, and what was previewed can be written later without running the
//! operations (and their random `_nid`s) again.

use std::path::Path;

use similar::TextDiff;

use crate::adapters::fs_store::{apply_changes, FileChange, ProjectLock, E_REVISION_CONFLICT};
use crate::adapters::workspace::load_project;
use crate::domain::model::{Diagnostic, DiagnosticData};
use crate::adapters::workspace::project_revision;

#[derive(Clone, Debug)]
pub struct PlannedChange {
    /// Revision of the project the change was computed from.
    pub base_revision: String,
    /// Files that really change, ordered by path.
    pub files: Vec<FileChange>,
}

pub(crate) fn revision_conflict(expected: &str, current: &str) -> Diagnostic {
    Diagnostic::error(
        E_REVISION_CONFLICT,
        format!("expect_revision '{expected}' does not match current revision '{current}'"),
        "",
    )
    .with_details(DiagnosticData::Conflict { expected: expected.into(), actual: Some(current.into()) })
}

/// Revision of the project as it is on disk now, if it loads.
pub fn current_revision(root: &Path) -> Option<String> {
    load_project(root)
        .ok()
        .map(|project| project_revision(&project))
}

impl PlannedChange {
    pub fn new(base_revision: String, mut files: Vec<FileChange>) -> Self {
        files.retain(|file| file.before != file.after);
        files.sort_by(|a, b| a.path.cmp(&b.path));
        Self {
            base_revision,
            files,
        }
    }

    pub fn changed_files(&self) -> Vec<String> {
        self.files.iter().map(|file| file.path.clone()).collect()
    }

    pub fn diff(&self) -> String {
        let side = |text: &Option<String>| text.clone().unwrap_or_default();
        self.files
            .iter()
            .map(|file| unified_diff(&file.path, &side(&file.before), &side(&file.after)))
            .collect()
    }

    /// Bytes held by the change.
    pub fn size(&self) -> usize {
        let len = |text: &Option<String>| text.as_ref().map_or(0, String::len);
        self.files
            .iter()
            .map(|file| file.path.len() + len(&file.before) + len(&file.after))
            .sum()
    }

    /// Fail unless the whole project is still at the base revision. A project
    /// that no longer loads was edited too, so it is the same conflict.
    fn check_revision(&self, root: &Path) -> Result<(), Vec<Diagnostic>> {
        match load_project(root) {
            Ok(project) => {
                let current = project_revision(&project);
                if current == self.base_revision {
                    Ok(())
                } else {
                    Err(vec![revision_conflict(&self.base_revision, &current)])
                }
            }
            Err(mut diagnostics) => {
                let conflict = Diagnostic::error(
                    E_REVISION_CONFLICT,
                    format!(
                        "the project no longer loads, so it is not at revision '{}'",
                        self.base_revision
                    ),
                    "",
                );
                diagnostics.insert(0, conflict);
                Err(diagnostics)
            }
        }
    }

    /// Write the batch atomically and return the revision that results. The
    /// whole project must still be at the base revision, because the change was
    /// validated with all of it. With the lock no other `dall` writes meanwhile.
    ///
    /// Editors do not wait for `dall`, so every affected file is compared once
    /// more with the content the change was computed from while it is replaced.
    pub fn persist(
        &self,
        root: &Path,
        _lock: &ProjectLock,
    ) -> Result<Option<String>, Vec<Diagnostic>> {
        self.check_revision(root)?;
        apply_changes(root, &self.files).map_err(|diagnostic| vec![diagnostic])?;
        Ok(current_revision(root))
    }
}

/// `similar` omits the `,1` count for single-line ranges, while documentall's
/// unified diff contract always renders explicit ranges (`-start,count`).
fn normalize_hunk_headers(diff: &str) -> String {
    let mut out = String::with_capacity(diff.len() + 16);
    for line in diff.split_inclusive('\n') {
        let (body, newline) = match line.strip_suffix('\n') {
            Some(body) => (body, "\n"),
            None => (line, ""),
        };
        let parts: Vec<&str> = body.split_whitespace().collect();
        if body.starts_with("@@ ") && parts.len() == 4 && parts[3] == "@@" {
            let with_count = |range: &str| {
                if range.contains(',') {
                    range.to_string()
                } else {
                    format!("{range},1")
                }
            };
            out.push_str(&format!(
                "{} {} {} {}{newline}",
                parts[0],
                with_count(parts[1]),
                with_count(parts[2]),
                parts[3]
            ));
        } else {
            out.push_str(line);
        }
    }
    out
}

pub(crate) fn unified_diff(path: &str, old: &str, new: &str) -> String {
    let diff = TextDiff::from_lines(old, new);
    let old_header = format!("a/{path}");
    let new_header = format!("b/{path}");
    let mut unified = diff.unified_diff();
    unified.context_radius(3).header(&old_header, &new_header);
    normalize_hunk_headers(&unified.to_string())
}

#[cfg(test)]
mod tests {
    use super::unified_diff;

    #[test]
    fn unified_diff_keeps_explicit_ranges_and_context() {
        let diff = unified_diff("requirements/FR-1.dall", "a\nb\nc\n", "a\nB\nc\n");
        assert_eq!(
            diff,
            "--- a/requirements/FR-1.dall\n+++ b/requirements/FR-1.dall\n@@ -1,3 +1,3 @@\n a\n-b\n+B\n c\n"
        );
    }

    #[test]
    fn unified_diff_handles_empty_side_and_single_line_ranges() {
        let diff = unified_diff("new.dall", "", "x\n");
        assert_eq!(
            diff,
            "--- a/new.dall\n+++ b/new.dall\n@@ -0,0 +1,1 @@\n+x\n"
        );
        assert_eq!(unified_diff("same.dall", "same\n", "same\n"), "");
    }

    #[test]
    fn unified_diff_marks_missing_newline_at_eof() {
        let diff = unified_diff("eof.dall", "a\nold", "a\nnew");
        assert_eq!(
            diff,
            "--- a/eof.dall\n+++ b/eof.dall\n@@ -1,2 +1,2 @@\n a\n-old\n\\ No newline at end of file\n+new\n\\ No newline at end of file\n"
        );
    }

    #[test]
    fn unified_diff_merges_close_hunks_and_splits_far_ones() {
        let old = (1..=12).map(|i| format!("line {i}\n")).collect::<String>();
        let mut close_new = old.replace("line 3\n", "line 3 changed\n");
        close_new = close_new.replace("line 7\n", "line 7 changed\n");
        let close = unified_diff("close.dall", &old, &close_new);
        assert_eq!(close.matches("@@ -").count(), 1, "{close}");

        let mut far_new = old.replace("line 1\n", "line 1 changed\n");
        far_new = far_new.replace("line 10\n", "line 10 changed\n");
        let far = unified_diff("far.dall", &old, &far_new);
        assert_eq!(far.matches("@@ -").count(), 2, "{far}");
    }
}
