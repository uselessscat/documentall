//! Canonical formatting planning for corpus and profile files.

use serde::Serialize;

use crate::adapters::fs_store::FileChange;
use crate::adapters::workspace::{LoadedFile, LoadedProject};
use crate::domain::format::serialize_file;
use crate::domain::model::{Diagnostic, ParsedFile};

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
) -> Result<Vec<FileChange>, Vec<Diagnostic>> {
    let mut changes = Vec::new();
    let mut diagnostics = Vec::new();

    let mut plan = |file: &LoadedFile, is_document: bool, diagnostics: &mut Vec<Diagnostic>| {
        if !in_scope(&file.path, scopes) {
            return;
        }
        let parsed = ParsedFile {
            imports: file.imports.clone(),
            root: file.root.clone(),
            extra_roots: file.extra_roots.clone(),
        };
        // The types of a definition file are still as they were written.
        let text = if is_document { project.document_text(&file.path, parsed) } else { serialize_file(&parsed) };
        match text {
            Ok(canonical) => {
                if canonical.as_bytes() != file.bytes.as_bytes() {
                    changes.push(FileChange {
                        path: file.path.clone(),
                        before: Some(file.bytes.clone()),
                        after: Some(canonical),
                    });
                }
            }
            Err(message) => diagnostics.push(serialization_diagnostic(message, &file.path)),
        }
    };

    for file in &project.files {
        plan(file, true, &mut diagnostics);
    }
    for file in &project.profile_files {
        plan(file, false, &mut diagnostics);
    }

    if diagnostics.is_empty() {
        changes.sort_by(|a, b| a.path.cmp(&b.path));
        Ok(changes)
    } else {
        Err(diagnostics)
    }
}

/// The project once formatted. The format only changes how files are written, so
/// anything that then says something else is a failure of the format.
pub fn formatted(project: &LoadedProject, changes: &[FileChange]) -> Result<LoadedProject, Vec<Diagnostic>> {
    let formatted = project.with_changes(changes)?;
    if formatted.profile != project.profile {
        return Err(vec![serialization_diagnostic("Formatting would change the types; nothing was written".to_string(), "")]);
    }
    Ok(formatted)
}
