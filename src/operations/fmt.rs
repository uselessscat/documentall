//! Canonical formatting planning and execution for corpus and profile files.

use std::path::Path;

use serde::Serialize;

use crate::adapters::fs_store::write_all_atomic;
use crate::adapters::workspace::LoadedProject;
use crate::domain::format::serialize_document;
use crate::domain::model::Diagnostic;
use crate::domain::syntax::parse_bytes;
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

    for file in &project.files {
        if !in_scope(&file.path, scopes) {
            continue;
        }
        match serialize_document(&file.root) {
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
    }

    for file in &project.profile_files {
        if !in_scope(&file.path, scopes) {
            continue;
        }
        let root = match parse_bytes(&file.path, file.bytes.as_bytes()) {
            Ok(root) => root,
            Err(mut errors) => {
                diagnostics.append(&mut errors);
                continue;
            }
        };
        match serialize_document(&root) {
            Ok(canonical) => {
                if canonical.as_bytes() != file.bytes.as_bytes() {
                    changes.push(FormatChange {
                        path: file.path.clone(),
                        original: file.bytes.clone(),
                        canonical,
                    });
                }
            }
            Err(message) => diagnostics.push(serialization_diagnostic(message, &file.path)),
        }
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
