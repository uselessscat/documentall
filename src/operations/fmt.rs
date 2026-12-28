//! Canonical formatting planning for corpus and profile files.

use std::collections::BTreeSet;

use serde::Serialize;

use crate::adapters::fs_store::FileChange;
use crate::adapters::workspace::{LoadedFile, LoadedProject};
use crate::domain::format::serialize_file;
use crate::domain::identity::{explicit_hash, is_valid_hash, materialize_hash, node_hash};
use crate::domain::model::{Diagnostic, Node, ParsedFile};

#[derive(Clone, Debug, Serialize)]
pub struct FmtResult {
    pub dry_run: bool,
    pub changed_files: Vec<String>,
    pub diff: String,
}

pub(crate) fn in_scope(path: &str, scopes: Option<&[String]>) -> bool {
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

/// Compute again the `_hash` of the documents in scope that were edited by hand.
/// The bytes of their files stay as they are, so they are written like any
/// other one that is not canonical.
/// Returns their IDs: what is wrong in them is not because of their type.
pub fn rehash(project: &mut LoadedProject, scopes: Option<&[String]>) -> BTreeSet<String> {
    rehash_where(project, |path, _| in_scope(path, scopes))
}

/// The same, for the documents that `wanted` chooses by their file and content.
pub(crate) fn rehash_where(project: &mut LoadedProject, wanted: impl Fn(&str, &Node) -> bool) -> BTreeSet<String> {
    let mut edited = BTreeSet::new();
    for file in &mut project.files {
        let path = file.path.clone();
        let mut pending: Vec<&mut Node> = file.roots_mut().collect();
        while let Some(node) = pending.pop() {
            if wanted(&path, node) && explicit_hash(node).is_some_and(|hash| is_valid_hash(hash) && hash != node_hash(node)) {
                materialize_hash(node);
                edited.insert(node.id.clone());
            }
            pending.extend(&mut node.children);
        }
    }
    if let Some(forest) = &mut project.forest {
        let mut pending: Vec<_> = forest.iter_mut().collect();
        while let Some(node) = pending.pop() {
            if edited.contains(&node.id) {
                materialize_hash(node);
            }
            pending.extend(&mut node.children);
        }
    }
    edited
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
