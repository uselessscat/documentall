//! Canonical formatting planning and execution for corpus and profile files.

use std::path::Path;

use serde::Serialize;

use crate::adapters::fs_store::write_all_atomic;
use crate::adapters::workspace::{LoadedFile, LoadedProject};
use crate::domain::format::serialize_file;
use crate::domain::model::{Diagnostic, ParsedFile};
use crate::operations::edit::unified_diff;

#[derive(Clone, Debug, Serialize)]
pub struct FormatChange {
    #[serde(skip)]
    pub original: String,
    #[serde(skip)]
    pub canonical: String,
    pub path: String,
}

#[derive(Clone, Debug, Serialize)]
pub struct FmtResult {
    pub mode: String,
    pub changed_files: Vec<String>,
    pub diff: String,
    pub written: bool,
}

fn in_scope(path: &str, scopes: Option<&[String]>) -> bool {
    match scopes {
        None => true,
        Some(list) => list.iter().any(|scope| {
            scope.is_empty() || path == scope || path.starts_with(&format!("{scope}/"))
        }),
    }
}

fn serialization_diagnostic(message: String, path: &str) -> Diagnostic {
    Diagnostic::error("E-FMT", message, path)
}

/// Compute canonical serialization for every target file and keep the files
/// whose bytes differ from their canonical form.
pub fn plan_format(
    project: &LoadedProject,
    scopes: Option<&[String]>,
) -> Result<Vec<FormatChange>, Vec<Diagnostic>> {
    let mut changes = Vec::new();
    let mut diagnostics = Vec::new();

    let mut plan = |file: &LoadedFile, diagnostics: &mut Vec<Diagnostic>| {
        if !in_scope(&file.path, scopes) {
            return;
        }
        let parsed = ParsedFile {
            imports: file.imports.clone(),
            root: file.root.clone(),
            extra_roots: file.extra_roots.clone(),
        };
        match serialize_file(&parsed) {
            Ok(canonical) => {
                if canonical.as_bytes() != file.bytes.as_bytes() {
                    let original = file.bytes.clone();
                    changes.push(FormatChange {
                        path: file.path.clone(),
                        original,
                        canonical,
                    });
                }
            }
            Err(message) => diagnostics.push(serialization_diagnostic(message, &file.path)),
        }
    };

    for file in &project.files {
        plan(file, &mut diagnostics);
    }
    for file in &project.profile_files {
        plan(file, &mut diagnostics);
    }

    if diagnostics.is_empty() {
        changes.sort_by(|a, b| a.path.cmp(&b.path));
        Ok(changes)
    } else {
        Err(diagnostics)
    }
}

pub fn format_diff(changes: &[FormatChange]) -> String {
    let mut diff = String::new();
    for change in changes {
        diff.push_str(&unified_diff(
            &change.path,
            &change.original,
            &change.canonical,
        ));
    }
    diff
}

pub fn write_formatted(root: &Path, changes: &[FormatChange]) -> Result<(), Diagnostic> {
    let writes: Vec<(String, &str)> = changes
        .iter()
        .map(|change| (change.path.clone(), change.canonical.as_str()))
        .collect();
    write_all_atomic(root, &writes)
}
