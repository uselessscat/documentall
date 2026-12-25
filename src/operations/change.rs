//! A prepared change: the exact bytes one edit will persist, computed and
//! validated without touching the project.
//!
//! `apply`, `ack`, `fmt` and the viewer share it: they all write with the same
//! guarantees, and what was previewed can be written later without running the
//! operations (and their random `_nid`s) again.

use std::path::Path;

use crate::adapters::fs_store::{apply_changes, FileChange, ProjectLock, E_REVISION_CONFLICT};
use crate::adapters::workspace::load_project;
use crate::domain::model::Diagnostic;
use crate::operations::edit::unified_diff;
use crate::operations::query::project_revision;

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
