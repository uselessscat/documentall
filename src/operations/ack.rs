//! The `ack` write operation: the only one that writes `_ack`. When a node needs
//! one, and what state it is in, is in [`super::ack_index`].

use std::path::Path;

use serde::Serialize;

use crate::adapters::fs_store::{lock_project, FileChange};
use crate::adapters::workspace::{load_project, project_revision, LoadedFile, LoadedProject};
use crate::domain::identity::{explicit_ack, set_ack};
use crate::domain::model::{Diagnostic, Node, ParsedFile, Severity};
use crate::operations::ack_index::AckIndex;
use crate::operations::change::{revision_conflict, PlannedChange};
use crate::operations::validate::validate_project;

/// Stable diagnostic codes of the operation.
pub const E_ACK_INVALID: &str = "E-ACK-INVALID";
pub const E_ACK_HASH_MISMATCH: &str = "E-ACK-HASH-MISMATCH";
pub const E_ACK_LIMIT: &str = "E-ACK-LIMIT";
pub const E_ACK_UNRESOLVED: &str = "E-ACK-UNRESOLVED";
pub const E_ACK_PROFILE: &str = "E-ACK-PROFILE";

/// One acknowledged node in the `ack` result.
#[derive(Clone, Debug, Serialize)]
pub struct AckedNode {
    pub id: String,
    pub nid: String,
    pub subtree_hash: String,
}

#[derive(Clone, Debug, Serialize)]
pub struct AckResult {
    pub acked: Vec<AckedNode>,
    pub changed_files: Vec<String>,
    pub diff: String,
    pub dry_run: bool,
    pub limit: u64,
}

fn ack_error(code: &str, message: impl Into<String>, node: Option<&str>) -> Diagnostic {
    let mut diagnostic = Diagnostic::error(code, message, "");
    if let Some(node) = node {
        diagnostic = diagnostic.on_node(node.to_string());
    }
    diagnostic
}

fn find_node_mut<'a>(node: &'a mut Node, id: &str) -> Option<&'a mut Node> {
    if node.id == id {
        return Some(node);
    }
    for child in node.children.iter_mut() {
        if let Some(found) = find_node_mut(child, id) {
            return Some(found);
        }
    }
    None
}

fn find_node_mut_in_file<'a>(file: &'a mut LoadedFile, id: &str) -> Option<&'a mut Node> {
    if let Some(found) = find_node_mut(&mut file.root, id) {
        return Some(found);
    }
    for root in file.extra_roots.iter_mut() {
        if let Some(found) = find_node_mut(root, id) {
            return Some(found);
        }
    }
    None
}

fn profile_declares(project: &LoadedProject, id: &str) -> bool {
    project.profile_files.iter().any(|file| {
        let mut nodes = Vec::new();
        for root in file.roots() {
            root.walk(&mut nodes);
        }
        nodes.iter().any(|node| node.id == id)
    })
}

/// Write `_ack` for the given `(id, subtree_hash)` pairs.
///
/// Every pair is verified against the node's current derived subtree hash
/// before anything is written, and a mention without a node that `as_text` does
/// not name is `E-ACK-UNRESOLVED`: a mismatch is `E-ACK-HASH-MISMATCH` and no file
/// is touched. The whole candidate project is validated before the atomic
/// write; an invalid candidate is never written. `write = false` previews the
/// canonical rewrite (diff plus changed files) without touching the project.
///
/// The operation only ever changes the reserved `_ack` field of the target
/// nodes; `_nid`, `_hash`, relationships and every other node stay untouched.
pub fn ack_nodes(
    root: &Path,
    targets: &[(String, String)],
    as_text: &[String],
    limit: u64,
    write: bool,
) -> Result<AckResult, Vec<Diagnostic>> {
    let lock = write.then(|| lock_project(root)).transpose().map_err(|busy| vec![busy])?;
    let (change, mut result) = prepare_ack(root, targets, as_text, limit, None)?;
    if let Some(lock) = &lock {
        change.persist(root, lock)?;
        result.dry_run = false;
    }
    Ok(result)
}

/// Verify the targets and compute the rewrite without writing: the exact files
/// it will persist and its public result, as a dry run.
pub fn prepare_ack(
    root: &Path,
    targets: &[(String, String)],
    as_text: &[String],
    limit: u64,
    expected_revision: Option<&str>,
) -> Result<(PlannedChange, AckResult), Vec<Diagnostic>> {
    let project = load_project(root)?;
    let revision = project_revision(&project);
    if let Some(expected) = expected_revision.filter(|expected| *expected != revision) {
        return Err(vec![revision_conflict(expected, &revision)]);
    }

    if targets.len() as u64 > limit {
        return Err(vec![ack_error(
            E_ACK_LIMIT,
            format!(
                "{} acknowledgements requested but the effective limit is {limit} (documentall.toml ack_limit or --limit)",
                targets.len()
            ),
            None,
        )]);
    }

    let base_diagnostics = validate_project(&project);
    if base_diagnostics
        .iter()
        .any(|diagnostic| diagnostic.severity == Severity::Error)
    {
        return Err(base_diagnostics);
    }

    let index = AckIndex::build(&project);
    let mut acked: Vec<AckedNode> = Vec::with_capacity(targets.len());
    for (id, at) in targets {
        let Some(entry) = index.entry(id) else {
            if profile_declares(&project, id) {
                return Err(vec![ack_error(
                    E_ACK_PROFILE,
                    format!("Profile node '{id}' never carries an acknowledgement"),
                    Some(id),
                )]);
            }
            return Err(vec![ack_error(
                "E-NOT-FOUND",
                format!("Node '{id}' does not exist"),
                Some(id),
            )]);
        };
        if at != &entry.subtree_hash {
            return Err(vec![ack_error(
                E_ACK_HASH_MISMATCH,
                format!(
                    "Node '{id}' has subtree hash '{}' but '{at}' was acknowledged; read it again (`dall context {id}`)",
                    entry.subtree_hash
                ),
                Some(id),
            )]);
        }
        let mut unnamed = index.unresolved_under(id);
        unnamed.retain(|mention| !as_text.iter().any(|named| named.trim_start_matches('@') == *mention));
        if !unnamed.is_empty() {
            let list = |prefix: &str| {
                unnamed.iter().map(|id| format!("{prefix}@{id}")).collect::<Vec<_>>()
            };
            return Err(vec![ack_error(
                E_ACK_UNRESOLVED,
                format!(
                    "Acknowledging '{id}' would accept {}, which no node has: correct it, or if it is only text repeat with {}",
                    list("").join(", "),
                    list("--as-text ").join(" ")
                ),
                Some(id),
            )]);
        }
        acked.push(AckedNode {
            id: entry.id.clone(),
            nid: entry.nid.clone(),
            subtree_hash: entry.subtree_hash.clone(),
        });
    }

    // Materialize `_ack` on a copy of each file, then serialize canonically.
    let mut files: Vec<FileChange> = Vec::new();
    for original in &project.files {
        let mut file = original.clone();
        let mut touched = false;
        for (id, at) in targets {
            if let Some(node) = find_node_mut_in_file(&mut file, id) {
                if explicit_ack(node) != Some(at.as_str()) {
                    set_ack(node, at);
                    touched = true;
                }
            }
        }
        if touched {
            let parsed = ParsedFile {
                imports: file.imports,
                root: file.root,
                extra_roots: file.extra_roots,
            };
            let text = project.document_text(&file.path, parsed).map_err(|message| {
                vec![ack_error(
                    "E-FMT",
                    format!("Could not serialize {}: {message}", file.path),
                    None,
                )]
            })?;
            files.push(FileChange {
                path: file.path,
                before: Some(file.bytes),
                after: Some(text),
            });
        }
    }

    let change = PlannedChange::new(revision, files);
    let diagnostics = validate_project(&project.with_changes(&change.files)?);
    if diagnostics
        .iter()
        .any(|diagnostic| diagnostic.severity == Severity::Error)
    {
        return Err(diagnostics);
    }

    let result = AckResult {
        acked,
        changed_files: change.changed_files(),
        diff: change.diff(),
        dry_run: true,
        limit,
    };
    Ok((change, result))
}
