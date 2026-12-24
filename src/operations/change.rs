//! A prepared change: the exact bytes one edit will persist, computed and
//! validated without touching the project.
//!
//! `apply`, `ack` and the viewer share it, so what was previewed can be
//! written later without running the operations (and their random `_nid`s)
//! again.

use std::path::Path;

use crate::adapters::fs_store::{apply_atomic_changes, has_content};
use crate::adapters::workspace::load_project;
use crate::domain::model::Diagnostic;
use crate::operations::edit::unified_diff;
use crate::operations::query::project_revision;

pub const E_REVISION_CONFLICT: &str = "E-REVISION-CONFLICT";

/// One file of the batch. `None` means the file does not exist on that side.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PlannedFile {
    pub path: String,
    pub before: Option<String>,
    pub after: Option<String>,
}

#[derive(Clone, Debug)]
pub struct PlannedChange {
    /// Revision of the project the change was computed from.
    pub base_revision: String,
    /// Files that really change, ordered by path.
    pub files: Vec<PlannedFile>,
}

pub(crate) fn revision_conflict(expected: &str, current: &str) -> Diagnostic {
    Diagnostic::error(
        E_REVISION_CONFLICT,
        format!("expect_revision '{expected}' does not match current revision '{current}'"),
        "",
    )
}

impl PlannedChange {
    pub fn new(base_revision: String, mut files: Vec<PlannedFile>) -> Self {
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
    pub fn check_revision(&self, root: &Path) -> Result<(), Vec<Diagnostic>> {
        match load_project(root, None) {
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

    /// Write the batch atomically. Every affected file is compared with the
    /// content the change was computed from right before writing, so an edit
    /// made meanwhile by another program is never overwritten.
    pub fn persist(&self, root: &Path) -> Result<(), Diagnostic> {
        for file in &self.files {
            if !has_content(root, &file.path, file.before.as_deref())? {
                return Err(Diagnostic::error(
                    E_REVISION_CONFLICT,
                    format!(
                        "{} changed on disk while the change was being prepared",
                        file.path
                    ),
                    file.path.as_str(),
                ));
            }
        }
        let mut writes: Vec<(String, &str)> = Vec::new();
        let mut deletes: Vec<String> = Vec::new();
        for file in &self.files {
            match &file.after {
                Some(text) => writes.push((file.path.clone(), text.as_str())),
                None => deletes.push(file.path.clone()),
            }
        }
        apply_atomic_changes(root, &writes, &deletes)
    }
}
