//! Semantic, model-based edit operations with canonical serialization,
//! in-memory validation before writing and atomic multi-file writes.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use serde::Serialize;

use crate::adapters::fs_store::{lock_project, safe_relative, FileChange};
use crate::adapters::workspace::{document_text, load_project, unreachable_document, LoadedProject};
use crate::domain::format::{is_id_token, serialize_file};
use crate::domain::identity::{
    explicit_nid, generate_nid, is_valid_flag, materialize_hash, node_hash, normalize_newlines, set_ack, set_flag,
    FLAG_VALUES, HASH_PREFIX, RESERVED_FLAG, RESERVED_NID, RESERVED_TEST, SUBTREE_PREFIX,
};
use crate::domain::mentions::rename_mentions;
use crate::domain::model::{Diagnostic, Field, Node, ParsedFile, Severity, Span, Value};
use crate::domain::profile::{rename_start, FieldDef, FieldType, Profile, Registry};
use crate::domain::source::DocumentFormat;
use crate::operations::ack_index::{AckIndex, AckPreview, AckStatus, W_ACK_MISSING, W_REF_STALE};
use crate::operations::change::{revision_conflict, PlannedChange};
use crate::operations::definitions::{Among, Definitions};
use crate::operations::filter::Filter;
use crate::operations::findings::{count, introduced, Counts};
use crate::operations::migration::{to_migrate, ToMigrate};
use crate::operations::ops::{Batch, MovePosition, Op, RawValue, Request};
use crate::operations::query::{impact_of, project_revision, Dependent};
use crate::operations::validate::{find_problems, is_against_type, is_unmet_check, settle, sort_diagnostics};
use crate::operations::work_file::{new_field, take_root, WorkFile};

/// A node is not the one that the caller read.
pub const E_HASH_CONFLICT: &str = "E-HASH-CONFLICT";

#[derive(Clone, Debug, Serialize)]
pub struct ApplyResult {
    pub dry_run: bool,
    pub changed_files: Vec<String>,
    pub diff: String,
    /// Findings that the batch brings, except the acknowledgements below. They
    /// go in the envelope, not in its data.
    #[serde(skip)]
    pub diagnostics: Vec<Diagnostic>,
    /// How many findings there were already, by code.
    #[serde(skip)]
    pub omitted: Counts,
    /// What refers to the changed nodes or mentions them.
    pub impact: Vec<Dependent>,
    /// Everything that depends on them, at any distance.
    pub impact_total: usize,
    /// Nodes whose `_ack` the batch leaves behind their current subtree hash.
    /// Accepting a change is always an explicit `ack` operation.
    pub stale_acks: Vec<AckPreview>,
    /// Nodes that require an `_ack` since this batch and do not declare one.
    pub ack_needed: Vec<AckPreview>,
    /// Acknowledgements still in force, because only names changed.
    pub kept_acks: usize,
    /// What the documents do not say as their types now ask, and somebody has
    /// to decide.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub to_migrate: Vec<ToMigrate>,
    /// How far each operation with `where` reaches.
    #[serde(rename = "where", skip_serializing_if = "Vec::is_empty")]
    pub selected: Vec<Selected>,
}

/// An operation on all the documents that a filter asks for.
#[derive(Clone, Debug, Serialize)]
pub struct Selected {
    /// Its place in the batch, from 1.
    pub operation: usize,
    pub op: String,
    pub matched: usize,
    pub changed: usize,
}

fn apply_code(
    code: &str,
    message: impl Into<String>,
    file: &str,
    id: Option<&str>,
    field: Option<&str>,
) -> Diagnostic {
    let mut diagnostic = Diagnostic::error(code, message, file);
    if let Some(id) = id {
        diagnostic = diagnostic.on_node(id.to_string());
    }
    if let Some(field) = field {
        diagnostic = diagnostic.on_field(field.to_string());
    }
    diagnostic
}

fn apply_error(
    message: impl Into<String>,
    file: &str,
    id: Option<&str>,
    field: Option<&str>,
) -> Diagnostic {
    apply_code("E-APPLY", message, file, id, field)
}

fn reject_reserved_id(id: &str, path: &str) -> Result<(), Diagnostic> {
    if id.starts_with('_') {
        return Err(apply_code(
            "E-RESERVED-NAME",
            format!("Reserved ID '{id}': user IDs cannot start with '_'"),
            path,
            Some(id),
            None,
        ));
    }
    Ok(())
}

fn reject_reserved_field(field: &str, path: &str, id: &str) -> Result<(), Diagnostic> {
    if field == RESERVED_NID {
        return Err(apply_code(
            "E-NID-IMMUTABLE",
            "Reserved field '_nid' is immutable and cannot be changed by operations",
            path,
            Some(id),
            Some(field),
        ));
    }
    // Evidence is content: it is added and removed like any repeatable field.
    if field.starts_with('_') && field != RESERVED_TEST {
        return Err(apply_code(
            "E-RESERVED-FIELD",
            format!("Reserved field '{field}' cannot be modified by operations"),
            path,
            Some(id),
            Some(field),
        ));
    }
    Ok(())
}

fn find_node_in_file<'a>(file: &'a WorkFile, id: &str) -> Option<&'a Node> {
    file.roots().find_map(|root| find_node_in(root, id))
}

fn find_node_mut_in_file<'a>(file: &'a mut WorkFile, id: &str) -> Option<&'a mut Node> {
    if let Some(found) = find_node_mut_in(&mut file.root, id) {
        return Some(found);
    }
    for root in file.extra_roots.iter_mut() {
        if let Some(found) = find_node_mut_in(root, id) {
            return Some(found);
        }
    }
    None
}

fn find_node<'a>(files: &'a [WorkFile], id: &str) -> Option<&'a Node> {
    files.iter().find_map(|file| find_node_in_file(file, id))
}

fn find_node_in<'a>(node: &'a Node, id: &str) -> Option<&'a Node> {
    if node.id == id {
        return Some(node);
    }
    for child in &node.children {
        if let Some(found) = find_node_in(child, id) {
            return Some(found);
        }
    }
    None
}

fn find_node_mut_in<'a>(node: &'a mut Node, id: &str) -> Option<&'a mut Node> {
    if node.id == id {
        return Some(node);
    }
    for child in node.children.iter_mut() {
        if let Some(found) = find_node_mut_in(child, id) {
            return Some(found);
        }
    }
    None
}

fn find_node_mut<'a>(files: &'a mut [WorkFile], id: &str) -> Option<&'a mut Node> {
    for file in files.iter_mut() {
        if let Some(found) = find_node_mut_in_file(file, id) {
            return Some(found);
        }
    }
    None
}

fn find_file_index(files: &[WorkFile], id: &str) -> Option<usize> {
    files
        .iter()
        .position(|file| find_node_in_file(file, id).is_some())
}

fn parent_id_in(node: &Node, id: &str) -> Option<String> {
    for child in &node.children {
        if child.id == id {
            return Some(node.id.clone());
        }
        if let Some(found) = parent_id_in(child, id) {
            return Some(found);
        }
    }
    None
}

fn remove_child_by_id(node: &mut Node, id: &str) -> Option<Node> {
    if let Some(position) = node.children.iter().position(|child| child.id == id) {
        return Some(node.children.remove(position));
    }
    for child in node.children.iter_mut() {
        if let Some(found) = remove_child_by_id(child, id) {
            return Some(found);
        }
    }
    None
}

fn set_file_recursive(node: &mut Node, file: &str) {
    node.file = file.to_string();
    for child in &mut node.children {
        set_file_recursive(child, file);
    }
}

fn materialize_by_id(files: &mut [WorkFile], id: &str) {
    if let Some(node) = find_node_mut(files, id) {
        materialize_hash(node);
    }
}

fn resolve_value(raw: RawValue, path: &str, id: &str, field: &str) -> Result<Value, Diagnostic> {
    raw.parse()
        .map_err(|message| apply_error(message, path, Some(id), Some(field)))
}

fn field_def<'a>(profile: &'a Profile, kind: &str, field: &str) -> Option<&'a FieldDef> {
    profile
        .types
        .get(kind)
        .and_then(|type_def| type_def.fields.get(field))
}

fn apply_set(
    profile: &Profile,
    work: &mut Vec<WorkFile>,
    id: &str,
    field: &str,
    raw: RawValue,
) -> Result<(), Diagnostic> {
    let file_idx = find_file_index(work, id).ok_or_else(|| {
        apply_error(
            format!("Node '{id}' does not exist"),
            "",
            Some(id),
            Some(field),
        )
    })?;
    let path = work[file_idx].path.clone();
    reject_reserved_field(field, &path, id)?;
    let kind = find_node(work, id)
        .map(|node| node.kind.clone())
        .ok_or_else(|| {
            apply_error(
                format!("Node '{id}' does not exist"),
                &path,
                Some(id),
                Some(field),
            )
        })?;
    let Some(def) = field_def(profile, &kind, field) else {
        return Err(apply_error(
            format!(
                "Field '{}' does not exist in type '{}' of '{}'",
                field, kind, id
            ),
            &path,
            Some(id),
            Some(field),
        ));
    };
    if def.many {
        return Err(apply_error(
            format!(
                "Field '{}' in '{}' is repeatable (many) and does not support set; use add/remove",
                field, id
            ),
            &path,
            Some(id),
            Some(field),
        ));
    }
    let value = resolve_value(raw, &path, id, field)?;
    let node = find_node_mut(work, id).expect("node exists");
    let matching: Vec<usize> = node
        .fields
        .iter()
        .enumerate()
        .filter(|(_, candidate)| candidate.key == field)
        .map(|(idx, _)| idx)
        .collect();
    match matching.as_slice() {
        [] => node.fields.push(Field {
            key: field.to_string(),
            value,
            span: Span::default(),
            key_span: Span::default(),
            value_span: Span::default(),
        }),
        [index] => node.fields[*index].value = value,
        _ => {
            return Err(apply_error(
                format!(
                    "Field '{}' in '{}' is present {} times; set requires at most one",
                    field,
                    id,
                    matching.len()
                ),
                &path,
                Some(id),
                Some(field),
            ))
        }
    }
    materialize_hash(node);
    work[file_idx].touched = true;
    Ok(())
}

fn apply_add(
    profile: &Profile,
    work: &mut Vec<WorkFile>,
    id: &str,
    field: &str,
    raw: RawValue,
) -> Result<(), Diagnostic> {
    let file_idx = find_file_index(work, id).ok_or_else(|| {
        apply_error(
            format!("Node '{id}' does not exist"),
            "",
            Some(id),
            Some(field),
        )
    })?;
    let path = work[file_idx].path.clone();
    reject_reserved_field(field, &path, id)?;
    let kind = find_node(work, id)
        .map(|node| node.kind.clone())
        .ok_or_else(|| {
            apply_error(
                format!("Node '{id}' does not exist"),
                &path,
                Some(id),
                Some(field),
            )
        })?;
    let many = match field_def(profile, &kind, field) {
        Some(def) => def.many,
        None if field == RESERVED_TEST => true,
        None => {
            return Err(apply_error(
                format!(
                    "Field '{}' does not exist in type '{}' of '{}'",
                    field, kind, id
                ),
                &path,
                Some(id),
                Some(field),
            ));
        }
    };
    let value = resolve_value(raw, &path, id, field)?;
    let node = find_node_mut(work, id).expect("node exists");
    let existing = node
        .fields
        .iter()
        .filter(|candidate| candidate.key == field)
        .count();
    if !many && existing > 0 {
        return Err(apply_error(
            format!(
                "Field '{}' in '{}' is not repeatable and already has a value; use set",
                field, id
            ),
            &path,
            Some(id),
            Some(field),
        ));
    }
    node.fields.push(Field {
        key: field.to_string(),
        value,
        span: Span::default(),
        key_span: Span::default(),
        value_span: Span::default(),
    });
    materialize_hash(node);
    work[file_idx].touched = true;
    Ok(())
}

fn apply_remove(
    profile: &Profile,
    work: &mut Vec<WorkFile>,
    id: &str,
    field: &str,
    raw: Option<RawValue>,
) -> Result<(), Diagnostic> {
    let file_idx = find_file_index(work, id).ok_or_else(|| {
        apply_error(
            format!("Node '{id}' does not exist"),
            "",
            Some(id),
            Some(field),
        )
    })?;
    let path = work[file_idx].path.clone();
    reject_reserved_field(field, &path, id)?;
    let kind = find_node(work, id)
        .map(|node| node.kind.clone())
        .ok_or_else(|| {
            apply_error(
                format!("Node '{id}' does not exist"),
                &path,
                Some(id),
                Some(field),
            )
        })?;
    // What its type no longer has can still be taken out.
    let has_it = find_node(work, id).is_some_and(|node| node.fields.iter().any(|found| found.key == field));
    if !has_it && field != RESERVED_TEST && field_def(profile, &kind, field).is_none() {
        return Err(apply_error(
            format!(
                "Field '{}' does not exist in type '{}' of '{}'",
                field, kind, id
            ),
            &path,
            Some(id),
            Some(field),
        ));
    }
    let expected = match raw {
        Some(raw) => Some(resolve_value(raw, &path, id, field)?),
        None => None,
    };
    let node = find_node_mut(work, id).expect("node exists");
    let matching: Vec<usize> = node
        .fields
        .iter()
        .enumerate()
        .filter(|(_, candidate)| {
            candidate.key == field
                && expected
                    .as_ref()
                    .map(|wanted| &candidate.value == wanted)
                    .unwrap_or(true)
        })
        .map(|(idx, _)| idx)
        .collect();
    match (&expected, matching.as_slice()) {
        (Some(_), [index]) => {
            node.fields.remove(*index);
        }
        (Some(_), []) => {
            return Err(apply_error(
                format!(
                    "remove on '{}' field '{}' found no matching value",
                    id, field
                ),
                &path,
                Some(id),
                Some(field),
            ))
        }
        (Some(_), _) => {
            return Err(apply_error(
                format!(
                    "remove on '{}' field '{}' matched {} values; expected exactly one",
                    id,
                    field,
                    matching.len()
                ),
                &path,
                Some(id),
                Some(field),
            ))
        }
        (None, []) => {
            return Err(apply_error(
                format!("Field '{}' is not present in '{}'", field, id),
                &path,
                Some(id),
                Some(field),
            ))
        }
        (None, _) => {
            node.fields.retain(|candidate| candidate.key != field);
        }
    }
    materialize_hash(node);
    work[file_idx].touched = true;
    Ok(())
}

fn normalize_new_document_path(
    root: &Path,
    work: &[WorkFile],
    raw: &str,
    format: DocumentFormat,
) -> Result<String, Diagnostic> {
    // The path is a name: the project decides the format, and a dot in the name
    // is not an extension, except in one that tries to choose the format.
    let suffix = format.suffix();
    let lowercase = raw.to_ascii_lowercase();
    let named = if raw.ends_with(suffix) || raw.is_empty() || raw.ends_with('/') {
        raw.to_string()
    } else if [".dall", ".yml", ".yaml"].iter().any(|other| lowercase.ends_with(other)) {
        return Err(apply_error(
            format!(
                "Invalid document file path '{raw}': the project writes new documents as '{suffix}'; leave the extension out"
            ),
            raw,
            None,
            None,
        ));
    } else {
        format!("{raw}{suffix}")
    };
    let Some(relative) = safe_relative(&named) else {
        return Err(apply_error(
            format!(
                "Invalid document file path '{raw}': expected a relative path inside the project root"
            ),
            raw,
            None,
            None,
        ));
    };
    if let Some(reason) = unreachable_document(root, &relative) {
        return Err(apply_error(
            format!("Invalid document file path '{raw}': {reason}"),
            raw,
            None,
            None,
        ));
    }
    let path = relative
        .iter()
        .map(|part| part.to_string_lossy())
        .collect::<Vec<_>>()
        .join("/");
    if work.iter().any(|file| file.path == path) || root.join(&path).symlink_metadata().is_ok() {
        return Err(apply_error(
            format!("Document file '{path}' already exists"),
            &path,
            None,
            None,
        ));
    }
    Ok(path)
}

fn apply_create(
    root: &Path,
    project: &LoadedProject,
    profile: &Profile,
    work: &mut Vec<WorkFile>,
    parent: Option<&str>,
    kind: &str,
    id: &str,
    fields: &BTreeMap<String, Vec<RawValue>>,
    after: Option<&str>,
    file: Option<&str>,
) -> Result<(), Diagnostic> {
    let registry = &project.registry;
    if parent.is_some() && file.is_some() {
        return Err(apply_error(
            "create cannot combine 'parent' with 'file'",
            file.unwrap_or(""),
            parent,
            None,
        ));
    }
    if parent.is_none() && file.is_none() {
        return Err(apply_error(
            "create requires 'parent' (child node) or 'file' (new document file)",
            "",
            Some(id),
            None,
        ));
    }
    let child_parent = match (parent, file) {
        (Some(parent), None) => Some(parent),
        _ => None,
    };
    let target_path = if let Some(parent) = child_parent {
        let file_idx = find_file_index(work, parent).ok_or_else(|| {
            apply_error(
                format!("Parent node '{parent}' does not exist"),
                "",
                Some(parent),
                None,
            )
        })?;
        work[file_idx].path.clone()
    } else {
        normalize_new_document_path(root, work, file.expect("file present"), project.config.format)?
    };

    if crate::domain::syntax::PROFILE_KINDS.contains(&kind) {
        return Err(apply_code(
            "E-RESERVED-NAME",
            format!("Reserved profile kind '{kind}' cannot be used to create a document node"),
            &target_path,
            Some(child_parent.unwrap_or(id)),
            None,
        ));
    }
    if !profile.types.contains_key(kind) {
        return Err(apply_error(
            format!("Unknown canonical type '{kind}'"),
            &target_path,
            Some(child_parent.unwrap_or(id)),
            None,
        ));
    }
    if let Some(type_def) = profile.types.get(kind) {
        if let Some(owner) = type_def.owner.as_deref() {
            let inside_owner = child_parent
                .map(|parent| is_inside_kind(work, parent, owner))
                .unwrap_or(false);
            if !inside_owner {
                return Err(apply_code(
                    "E-LOCAL-TYPE-OUTSIDE",
                    format!(
                        "Local type '{kind}' is private to '{owner}' and can only be created inside an instance of '{owner}'"
                    ),
                    &target_path,
                    Some(id),
                    None,
                ));
            }
        }
    }
    reject_reserved_id(id, &target_path)?;
    if !is_id_token(id) {
        return Err(apply_error(
            format!("Invalid node ID '{id}'"),
            &target_path,
            Some(id),
            None,
        ));
    }
    if find_node(work, id).is_some() {
        return Err(apply_error(
            format!("Node ID '{id}' already exists"),
            &target_path,
            Some(id),
            None,
        ));
    }
    if file.is_some() && after.is_some() {
        return Err(apply_error(
            "create with 'file' cannot use 'after' (the new file has no siblings)",
            &target_path,
            Some(id),
            None,
        ));
    }
    if let (Some(parent), Some(after)) = (child_parent, after) {
        let parent_node = find_node(work, parent).expect("parent exists");
        if !parent_node.children.iter().any(|child| child.id == after) {
            return Err(apply_error(
                format!(
                    "Sibling '{}' does not exist under parent '{}'",
                    after, parent
                ),
                &target_path,
                Some(parent),
                None,
            ));
        }
    }
    let mut node_fields = Vec::new();
    for (key, values) in fields {
        reject_reserved_field(key, &target_path, id)?;
        for raw in values {
            node_fields.push(new_field(key, resolve_value(raw.clone(), &target_path, id, key)?));
        }
    }
    let nid = generate_nid()
        .map_err(|message| apply_error(message, &target_path, Some(id), Some(RESERVED_NID)))?;
    node_fields.push(Field {
        key: RESERVED_NID.to_string(),
        value: Value::Bare { value: nid },
        span: Span::default(),
        key_span: Span::default(),
        value_span: Span::default(),
    });
    let mut new_node = Node {
        kind: kind.to_string(),
        id: id.to_string(),
        components: Vec::new(),
        span: Span::default(),
        header_span: Span::default(),
        fields: node_fields,
        children: Vec::new(),
        file: target_path.clone(),
    };
    // A created node never receives an `_ack`: acknowledging is an explicit
    // act. The node is reported in `ack_needed`
    // when it requires one (children, or an incoming reference created in the
    // same batch); a new leaf stays acknowledgement-free.
    materialize_hash(&mut new_node);

    if let Some(parent) = child_parent {
        let file_idx = find_file_index(work, parent).expect("parent file exists");
        let parent_node = find_node_mut(work, parent).expect("parent exists");
        if let Some(after) = after {
            let position = parent_node
                .children
                .iter()
                .position(|child| child.id == after)
                .ok_or_else(|| {
                    apply_error(
                        format!(
                            "Sibling '{}' does not exist under parent '{}'",
                            after, parent
                        ),
                        &target_path,
                        Some(parent),
                        None,
                    )
                })?;
            parent_node.children.insert(position + 1, new_node);
        } else {
            parent_node.children.push(new_node);
        }
        work[file_idx].touched = true;
        work[file_idx].ensure_import(registry, kind)?;
    } else {
        add_file(registry, work, target_path, new_node)?;
    }
    Ok(())
}

/// Add a document with `node` as its only root and the imports that it needs.
fn add_file(registry: &Registry, work: &mut Vec<WorkFile>, path: String, mut node: Node) -> Result<(), Diagnostic> {
    set_file_recursive(&mut node, &path);
    let mut kinds = Vec::new();
    node.walk(&mut kinds);
    let kinds: Vec<String> = kinds.into_iter().map(|node| node.kind.clone()).collect();
    let position = work.iter().position(|file| file.path > path).unwrap_or(work.len());
    let mut file = WorkFile::new(path, node);
    for kind in &kinds {
        file.ensure_import(registry, kind)?;
    }
    work.insert(position, file);
    Ok(())
}

/// Take a node out of its document. A document without nodes is deleted.
fn take_node(work: &mut Vec<WorkFile>, removed: &mut Vec<(String, String)>, file_idx: usize, id: &str) -> Option<Node> {
    let file = &mut work[file_idx];
    if file.roots().any(|root| root.id == id) {
        return take_root(work, removed, file_idx, id);
    }
    file.touched = true;
    file.roots_mut().find_map(|root| remove_child_by_id(root, id))
}

/// Whether `id` or some ancestor of it has kind `kind`.
fn is_inside_kind(files: &[WorkFile], id: &str, kind: &str) -> bool {
    fn walk(node: &Node, id: &str, kind: &str, inside: bool) -> Option<bool> {
        let inside = inside || node.kind == kind;
        if node.id == id {
            return Some(inside);
        }
        node.children.iter().find_map(|child| walk(child, id, kind, inside))
    }
    files.iter().flat_map(WorkFile::roots).find_map(|root| walk(root, id, kind, false)).unwrap_or(false)
}

fn parent_id(files: &[WorkFile], id: &str) -> Option<String> {
    files.iter().flat_map(WorkFile::roots).find_map(|root| parent_id_in(root, id))
}

/// Where a node goes: under another one, or to a document of its own.
struct Destination<'a> {
    parent: Option<&'a str>,
    file: Option<&'a str>,
    after: Option<&'a str>,
    position: Option<MovePosition>,
}

fn apply_move(
    root: &Path,
    project: &LoadedProject,
    work: &mut Vec<WorkFile>,
    removed: &mut Vec<(String, String)>,
    id: &str,
    to: Destination,
) -> Result<(), Diagnostic> {
    let registry = &project.registry;
    let old_file_idx = find_file_index(work, id)
        .ok_or_else(|| apply_error(format!("Node '{id}' does not exist"), "", Some(id), None))?;
    let old_path = work[old_file_idx].path.clone();
    let reject = |message: String| Err(apply_error(message, &old_path, Some(id), None));
    let old_parent = parent_id(work, id);
    let parent = match (to.parent, to.file) {
        (Some(_), Some(_)) => return reject("move cannot combine 'parent' with 'file'".to_string()),
        (None, None) => {
            return reject("move requires 'parent' (child node) or 'file' (document of its own)".to_string())
        }
        (None, Some(_)) if to.after.is_some() || to.position.is_some() => {
            return reject("move with 'file' cannot use 'after' or 'position' (the new file has no siblings)".to_string())
        }
        (None, Some(file)) => {
            let path = normalize_new_document_path(root, work, file, project.config.format)?;
            if let Some(moved) = take_node(work, removed, old_file_idx, id) {
                add_file(registry, work, path, moved)?;
            }
            if let Some(old_parent) = old_parent {
                materialize_by_id(work, &old_parent);
            }
            return Ok(());
        }
        (Some(parent), None) => parent,
    };
    if to.after.is_some() && to.position.is_some() {
        return reject("move cannot combine 'after' with 'position'".to_string());
    }
    let Some(new_parent) = find_node(work, parent) else {
        return Err(apply_error(format!("Parent node '{parent}' does not exist"), "", Some(parent), None));
    };
    if find_node(work, id).is_some_and(|moving| find_node_in(moving, parent).is_some()) {
        return reject(format!("Cannot move '{id}' into itself or its descendant '{parent}'"));
    }
    if to.after == Some(id) {
        return reject("move cannot position a node after itself".to_string());
    }
    if let Some(after) = to.after.filter(|after| !new_parent.children.iter().any(|child| child.id == *after)) {
        return Err(apply_error(
            format!("Sibling '{after}' does not exist under parent '{parent}'"),
            &new_parent.file,
            Some(parent),
            None,
        ));
    }
    let Some(mut moved) = take_node(work, removed, old_file_idx, id) else {
        return reject(format!("Node '{id}' does not exist"));
    };
    // Its old file may be gone, so the destination is looked for only now.
    let dest_file_idx = find_file_index(work, parent).expect("parent exists");
    let dest_path = work[dest_file_idx].path.clone();
    set_file_recursive(&mut moved, &dest_path);
    let mut nodes = Vec::new();
    moved.walk(&mut nodes);
    for node in nodes {
        work[dest_file_idx].ensure_import(registry, &node.kind)?;
    }
    let siblings = &mut find_node_mut(work, parent).expect("parent exists").children;
    let place = match (to.after, to.position) {
        (Some(after), _) => siblings.iter().position(|child| child.id == after).map_or(siblings.len(), |index| index + 1),
        (None, Some(MovePosition::Start)) => 0,
        _ => siblings.len(),
    };
    siblings.insert(place, moved);
    work[dest_file_idx].touched = true;
    for changed in [Some(id), Some(parent), old_parent.as_deref()].into_iter().flatten() {
        materialize_by_id(work, changed);
    }
    Ok(())
}

fn rename_in_tree(
    profile: &Profile,
    node: &mut Node,
    old: &str,
    new: &str,
    renamed: &mut bool,
) -> bool {
    let mut changed = false;
    if node.id == old {
        node.id = new.to_string();
        *renamed = true;
        changed = true;
    }
    for field in &mut node.fields {
        match &mut field.value {
            Value::Ref { id, .. } if id == old => {
                *id = new.to_string();
                changed = true;
            }
            Value::String { value } | Value::Prose { value }
                if profile.has_mentions(&node.kind, &field.key) =>
            {
                if let Some(text) = rename_mentions(value, old, new) {
                    *value = text;
                    changed = true;
                }
            }
            _ => {}
        }
    }
    for child in &mut node.children {
        if rename_in_tree(profile, child, old, new, renamed) {
            changed = true;
        }
    }
    if changed {
        materialize_hash(node);
    }
    changed
}

fn apply_rename(
    profile: &Profile,
    work: &mut Vec<WorkFile>,
    id: &str,
    new_id: &str,
) -> Result<(), Diagnostic> {
    let file_idx = find_file_index(work, id)
        .ok_or_else(|| apply_error(format!("Node '{id}' does not exist"), "", Some(id), None))?;
    let path = work[file_idx].path.clone();
    reject_reserved_id(new_id, &path)?;
    if !is_id_token(new_id) {
        return Err(apply_error(
            format!("Invalid new node ID '{new_id}'"),
            &path,
            Some(id),
            None,
        ));
    }
    if new_id == id {
        return Ok(());
    }
    if find_node(work, new_id).is_some() {
        return Err(apply_error(
            format!("Node ID '{new_id}' already exists"),
            &path,
            Some(id),
            None,
        ));
    }
    let mut renamed = false;
    for file in work.iter_mut() {
        let mut file_changed = false;
        for root in file.roots_mut() {
            if rename_in_tree(profile, root, id, new_id, &mut renamed) {
                file_changed = true;
            }
        }
        if file_changed {
            file.touched = true;
        }
    }
    if !renamed {
        return Err(apply_error(
            format!("Node '{id}' does not exist"),
            &path,
            Some(id),
            None,
        ));
    }
    Ok(())
}

/// `fields` are the new names of its fields; one without a new name goes away.
fn apply_retype(
    project: &LoadedProject,
    work: &mut [WorkFile],
    id: &str,
    kind: &str,
    fields: &BTreeMap<String, Option<String>>,
) -> Result<(), Diagnostic> {
    let Some(file_idx) = find_file_index(work, id) else {
        return Err(apply_error(format!("Node '{id}' does not exist"), "", Some(id), None));
    };
    if !project.profile.types.contains_key(kind) {
        let message = format!("Unknown type '{kind}'; `dall schema list` has their names");
        return Err(apply_error(message, &work[file_idx].path, Some(id), None));
    }
    let path = work[file_idx].path.clone();
    let node = find_node_mut(work, id).expect("node exists");
    for (old, new) in fields {
        let reject = |message: String| Err(apply_error(message, &path, Some(id), Some(old)));
        reject_reserved_field(old, &path, id)?;
        let has_it = node.fields.iter().any(|field| field.key == *old);
        if !has_it && field_def(&project.profile, &node.kind, old).is_none() {
            return reject(format!("Field '{old}' does not exist in type '{}' of '{id}'", node.kind));
        }
        if let Some(new) = new.as_ref().filter(|new| field_def(&project.profile, kind, new).is_none()) {
            return reject(format!("Field '{new}' does not exist in type '{kind}'"));
        }
    }
    node.fields.retain(|field| fields.get(&field.key) != Some(&None));
    for field in &mut node.fields {
        if let Some(Some(new)) = fields.get(&field.key) {
            field.key = new.clone();
        }
    }
    for new in fields.values().flatten() {
        let times = node.fields.iter().filter(|field| field.key == *new).count();
        if times > 1 && field_def(&project.profile, kind, new).is_some_and(|def| !def.many) {
            let message = format!("Field '{new}' of '{id}' would have {times} values, and it is not repeatable");
            return Err(apply_error(message, &path, Some(id), Some(new)));
        }
    }
    node.kind = kind.to_string();
    materialize_hash(node);
    work[file_idx].touched = true;
    work[file_idx].ensure_import(&project.registry, kind)
}

/// `value` with `new` in the place of `old`, or nothing if it does not have it.
/// What is not a text only changes whole.
fn replaced(def: Option<&FieldDef>, value: &Value, old: &str, new: &str, all: bool) -> Result<Option<Value>, String> {
    let is_text = !def.is_some_and(|def| {
        matches!(
            def.field_type,
            FieldType::Enum | FieldType::Bool | FieldType::Date | FieldType::Number | FieldType::Scalar
        )
    });
    let in_text = |text: &str| match text.matches(old).count() {
        0 => Ok(None),
        times if times > 1 && !all => {
            Err(format!("it has '{old}' {times} times: give more of the text, or \"all\": true to change them all"))
        }
        _ => Ok(Some(text.replace(old, new))),
    };
    let new_value = match value {
        Value::Ref { id, role } => (id == old).then(|| RawValue::Ref { id: new.to_string(), role: role.clone() }),
        Value::Bare { value } => (value == old).then(|| RawValue::Bare { value: new.to_string() }),
        Value::String { value } if !is_text => (value == old).then(|| RawValue::String { value: new.to_string() }),
        Value::String { value } => in_text(value)?.map(|value| RawValue::String { value }),
        Value::Prose { value } => in_text(&normalize_newlines(value))?.map(|value| RawValue::Prose { value }),
    };
    new_value.map(RawValue::parse).transpose()
}

fn apply_replace(
    profile: &Profile,
    work: &mut [WorkFile],
    id: &str,
    field: &str,
    (old, new): (&str, &str),
    all: bool,
) -> Result<(), Diagnostic> {
    let Some(file_idx) = find_file_index(work, id) else {
        return Err(apply_error(format!("Node '{id}' does not exist"), "", Some(id), Some(field)));
    };
    let path = work[file_idx].path.clone();
    let reject = |message: String| apply_error(message, &path, Some(id), Some(field));
    reject_reserved_field(field, &path, id)?;
    if old.is_empty() {
        return Err(reject("replace requires some text in 'old'".to_string()));
    }
    let node = find_node_mut(work, id).expect("node exists");
    let def = field_def(profile, &node.kind, field);
    let mut has_field = false;
    let mut changed = false;
    for found in node.fields.iter_mut().filter(|found| found.key == field) {
        has_field = true;
        let value = replaced(def, &found.value, old, new, all)
            .map_err(|message| reject(format!("Field '{field}' of '{id}': {message}")))?;
        if let Some(value) = value {
            found.value = value;
            changed = true;
        }
    }
    if !changed {
        return Err(reject(if has_field {
            format!("Field '{field}' of '{id}' does not have '{old}'")
        } else {
            format!("'{id}' does not have the field '{field}'")
        }));
    }
    materialize_hash(node);
    work[file_idx].touched = true;
    Ok(())
}

fn apply_flag(
    project: &LoadedProject,
    work: &mut [WorkFile],
    id: &str,
    flag: Option<&str>,
) -> Result<(), Diagnostic> {
    let Some(file_idx) = find_file_index(work, id) else {
        if project
            .profile_files
            .iter()
            .any(|file| file.roots().any(|root| find_node_in(root, id).is_some()))
        {
            return Err(apply_code(
                "E-FLAG-PROFILE",
                format!("Profile node '{id}' never carries a review flag"),
                "",
                Some(id),
                Some(RESERVED_FLAG),
            ));
        }
        return Err(apply_error(
            format!("Node '{id}' does not exist"),
            "",
            Some(id),
            None,
        ));
    };
    if let Some(value) = flag {
        if !is_valid_flag(value) {
            return Err(apply_code(
                "E-FLAG-INVALID",
                format!(
                    "Invalid flag '{value}' for '{id}': expected one of {} or null",
                    FLAG_VALUES.join(", ")
                ),
                &work[file_idx].path,
                Some(id),
                Some(RESERVED_FLAG),
            ));
        }
    }
    let node = find_node_mut(work, id).expect("node exists");
    set_flag(node, flag);
    work[file_idx].touched = true;
    Ok(())
}

fn apply_delete(
    project: &LoadedProject,
    work: &mut Vec<WorkFile>,
    removed: &mut Vec<(String, String)>,
    id: &str,
) -> Result<(), Diagnostic> {
    let Some(file_idx) = find_file_index(work, id) else {
        if project
            .profile_files
            .iter()
            .any(|file| file.roots().any(|root| find_node_in(root, id).is_some()))
        {
            return Err(apply_code(
                "E-DELETE-PROFILE",
                format!("Profile node '{id}' cannot be deleted"),
                "",
                Some(id),
                None,
            ));
        }
        return Err(apply_error(
            format!("Node '{id}' does not exist"),
            "",
            Some(id),
            None,
        ));
    };
    take_node(work, removed, file_idx, id);
    Ok(())
}

/// What the operations of a batch change.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Scope {
    Documents,
    /// The definitions of the types, whose documents follow them.
    Types,
}

/// The project while the operations of a batch change it.
struct Draft {
    files: Vec<WorkFile>,
    definitions: Definitions,
    /// Path and content of the files that will no longer exist.
    removed: Vec<(String, String)>,
    /// IDs of the nodes that the batch deletes.
    deleted: BTreeSet<String>,
    config: String,
}

impl Draft {
    fn of(project: &LoadedProject) -> Self {
        Self {
            files: project.files.iter().map(WorkFile::of).collect(),
            definitions: Definitions::of(project),
            removed: Vec::new(),
            deleted: BTreeSet::new(),
            config: project.config_bytes.clone(),
        }
    }

    /// Read the types that the batch leaves, and let the documents that follow
    /// them name theirs.
    fn finish(&mut self, scope: Scope) -> Result<(), Vec<Diagnostic>> {
        if scope == Scope::Documents {
            return Ok(());
        }
        self.definitions.read()?;
        for file in self.files.iter_mut().filter(|file| file.touched) {
            let mut nodes = Vec::new();
            file.roots().for_each(|root| root.walk(&mut nodes));
            let kinds: BTreeSet<String> = nodes.into_iter().map(|node| node.kind.clone()).collect();
            for kind in kinds {
                file.ensure_import(self.definitions.registry(), &kind).map_err(|diagnostic| vec![diagnostic])?;
            }
        }
        Ok(())
    }

    /// The files as they will be written.
    fn changes(&self, project: &LoadedProject) -> Result<Vec<FileChange>, Vec<Diagnostic>> {
        let mut files = vec![FileChange {
            path: project.config_path.clone(),
            before: Some(project.config_bytes.clone()),
            after: Some(self.config.clone()),
        }];
        let documents = self.files.iter().map(|file| (file, true));
        for (file, is_document) in documents.chain(self.definitions.files().iter().map(|file| (file, false))) {
            if !file.touched {
                continue;
            }
            let parsed = ParsedFile {
                imports: file.imports.clone(),
                root: file.root.clone(),
                extra_roots: file.extra_roots.clone(),
            };
            let text = if is_document { document_text(self.definitions.registry(), &file.path, parsed) } else { serialize_file(&parsed) }
                .map_err(|message| vec![apply_error(message, &file.path, None, None)])?;
            files.push(FileChange {
                path: file.path.clone(),
                // Files created by this batch start without content.
                before: (!file.original.is_empty()).then(|| file.original.clone()),
                after: Some(text),
            });
        }
        files.extend(self.removed.iter().map(|(path, original)| FileChange {
            path: path.clone(),
            before: Some(original.clone()),
            after: None,
        }));
        Ok(files)
    }

    /// Write an acknowledgement that is still in force.
    fn keep_ack(&mut self, nid: &str, subtree_hash: &str) {
        fn find<'a>(node: &'a mut Node, nid: &str) -> Option<&'a mut Node> {
            if explicit_nid(node) == Some(nid) {
                return Some(node);
            }
            node.children.iter_mut().find_map(|child| find(child, nid))
        }
        for file in &mut self.files {
            let found = file.roots_mut().find_map(|root| find(root, nid));
            if let Some(node) = found {
                set_ack(node, subtree_hash);
                file.touched = true;
                return;
            }
        }
    }
}

/// Acknowledgements of the project if only the operations that `counts` accepts
/// had been applied, or `None` if they make no sense without the others.
fn as_if_only(
    root: &Path,
    project: &LoadedProject,
    scope: Scope,
    ops: &[Op],
    counts: impl Fn(&Op) -> bool,
) -> Option<AckIndex> {
    let mut draft = Draft::of(project);
    for op in ops.iter().filter(|op| counts(op)) {
        // What the batch creates is not there.
        let is_new = matches!(op, Op::Rename { id, .. } | Op::Move { id, .. } if find_node(&draft.files, id).is_none());
        if scope == Scope::Documents && is_new {
            continue;
        }
        apply_one(root, project, scope, &mut draft, op).ok()?;
    }
    draft.finish(scope).ok()?;
    let files = draft.changes(project).ok()?;
    Some(AckIndex::build(&project.with_changes(&files).ok()?))
}

/// Whether an operation only changes names in the documents. The place of a
/// type is part of its name, and a new one has no documents.
fn is_rename(scope: Scope, op: &Op) -> bool {
    match op {
        Op::Rename { .. } => true,
        Op::Move { .. } | Op::Create { .. } | Op::Replace { .. } => scope == Scope::Types,
        _ => false,
    }
}

/// Nodes, by `_nid`, in whose text a mention without a node may get one because
/// something is now called like that: somebody has to say whether it is meant.
fn newly_named(project: &LoadedProject, before: &AckIndex, ops: &[Op]) -> BTreeSet<String> {
    let names: BTreeSet<&str> = ops
        .iter()
        .filter_map(|op| match op {
            Op::Rename { new_id, .. } if before.entry(new_id).is_none() => Some(new_id.as_str()),
            _ => None,
        })
        .collect();
    let mut out = BTreeSet::new();
    for node in project.all_nodes() {
        let named = node.fields.iter().flat_map(|field| project.mentions(node, field)).any(|id| names.contains(id));
        if let Some(nid) = explicit_nid(node).filter(|_| named) {
            out.insert(nid.to_string());
            out.extend(before.above(nid).into_iter().map(str::to_string));
        }
    }
    out
}

/// Nodes that were acknowledged and are exactly as they were, except for the
/// new names: their `_nid` and the hash that the acknowledgement has now.
fn still_acknowledged(
    root: &Path,
    project: &LoadedProject,
    scope: Scope,
    ops: &[Op],
    before: &AckIndex,
    after: &AckIndex,
) -> Vec<(String, String)> {
    let was_read = |nid: &str| {
        before.entry_by_nid(nid).is_some_and(|entry| entry.status == AckStatus::Ok && entry.ack.is_some())
    };
    let stale: Vec<_> = after
        .entries()
        .iter()
        .filter(|entry| entry.status == AckStatus::Stale && was_read(&entry.nid))
        .collect();
    if stale.is_empty() || !ops.iter().any(|op| is_rename(scope, op)) {
        return Vec::new();
    }
    let only_renamed = if ops.iter().all(|op| is_rename(scope, op)) {
        after.clone()
    } else {
        match as_if_only(root, project, scope, ops, |op| is_rename(scope, op)) {
            Some(index) => index,
            None => return Vec::new(),
        }
    };
    let named = if scope == Scope::Documents { newly_named(project, before, ops) } else { BTreeSet::new() };
    stale
        .into_iter()
        .filter(|entry| !named.contains(&entry.nid))
        .filter(|entry| only_renamed.entry_by_nid(&entry.nid).is_some_and(|same| same.subtree_hash == entry.subtree_hash))
        .map(|entry| (entry.nid.clone(), entry.subtree_hash.clone()))
        .collect()
}

fn apply_one(
    root: &Path,
    project: &LoadedProject,
    scope: Scope,
    draft: &mut Draft,
    op: &Op,
) -> Result<(), Vec<Diagnostic>> {
    match scope {
        Scope::Documents => apply_to_documents(root, project, draft, op).map_err(|diagnostic| vec![diagnostic]),
        Scope::Types => apply_to_types(root, draft, op),
    }
}

/// The same operations, with the addresses of a schema.
fn apply_to_types(root: &Path, draft: &mut Draft, op: &Op) -> Result<(), Vec<Diagnostic>> {
    let Draft { files: documents, definitions, removed, .. } = draft;
    let reject = |message: &str, id: &str| Err(vec![apply_error(message, "", Some(id), None)]);
    let read = |raw: &RawValue, id: &str, field: &str| {
        resolve_value(raw.clone(), "", id, field).map_err(|diagnostic| vec![diagnostic])
    };
    let new_path = |files: &[WorkFile], file: &str| {
        normalize_new_document_path(root, files, file, DocumentFormat::Dall).map_err(|diagnostic| vec![diagnostic])
    };
    if let Some((id, _)) = op.expectation() {
        return reject("Types have no hash: to change what was read, and nothing else, use 'expect_revision'", id);
    }
    match op {
        Op::Set { id, field, value, .. } => definitions.set(id, field, read(value, id, field)?),
        Op::Add { id, field, value, .. } => definitions.add(id, field, read(value, id, field)?),
        Op::Remove { id, field, value, .. } => {
            let value = value.as_ref().map(|value| read(value, id, field)).transpose()?;
            definitions.remove(id, field, value)
        }
        Op::Create { parent, kind, id, fields, after, file } => {
            if parent.is_some() == file.is_some() {
                return reject("create requires 'parent' or, for a type, 'file' (a new file), and not both", id);
            }
            let path = file.as_deref().map(|file| new_path(definitions.files(), file)).transpose()?;
            let fields = fields
                .iter()
                .flat_map(|(key, values)| values.iter().map(move |raw| (key, raw)))
                .map(|(key, raw)| Ok((key.clone(), read(raw, id, key)?)))
                .collect::<Result<Vec<_>, Vec<Diagnostic>>>()?;
            let place = after.as_deref().map_or(Among::End, Among::After);
            definitions.create(kind, id, parent.as_deref(), path, place, fields)
        }
        Op::Move { id, parent, file, after, position, .. } => {
            let path = file.as_deref().map(|file| new_path(definitions.files(), file)).transpose()?;
            let place = match (after.as_deref(), position) {
                (Some(_), Some(_)) => return reject("move cannot combine 'after' with 'position'", id),
                (Some(after), None) => Among::After(after),
                (None, Some(MovePosition::Start)) => Among::Start,
                (None, _) => Among::End,
            };
            definitions.relocate(documents, removed, id, parent.as_deref(), path.as_deref(), place)
        }
        Op::Rename { id, new_id, .. } => definitions.rename(documents, removed, id, new_id),
        Op::Delete { id, .. } => definitions.delete(documents, removed, id),
        Op::Replace { id, field, old, new, .. } => definitions.replace(documents, id, field, old, new),
        Op::Retype { id, .. } => reject("'retype' changes the type of a document: use it in `dall apply`", id),
        Op::Flag { id, .. } => reject("Types never carry a review flag", id),
    }
}

fn apply_to_documents(root: &Path, project: &LoadedProject, draft: &mut Draft, op: &Op) -> Result<(), Diagnostic> {
    let Draft { files: work, removed, deleted, .. } = draft;
    let profile = &project.profile;
    match op {
        Op::Set { id, field, value, .. } => apply_set(profile, work, id, field, RawValue::clone(value)),
        Op::Add { id, field, value, .. } => apply_add(profile, work, id, field, RawValue::clone(value)),
        Op::Remove { id, field, value, .. } => apply_remove(
            profile,
            work,
            id,
            field,
            value.as_ref().map(RawValue::clone),
        ),
        Op::Create {
            parent,
            kind,
            id,
            fields,
            after,
            file,
        } => {
            if deleted.contains(id) {
                let message = format!(
                    "'{id}' is deleted in this batch, and a new document would not have its `_nid` nor its `_ack`: \
                     `retype` gives it another type, and `move` another place"
                );
                return Err(apply_error(message, "", Some(id), None));
            }
            apply_create(
                root,
                project,
                profile,
                work,
                parent.as_deref(),
                kind,
                id,
                fields,
                after.as_deref(),
                file.as_deref(),
            )
        }
        Op::Move {
            id,
            parent,
            file,
            after,
            position,
            ..
        } => {
            let to = Destination {
                parent: parent.as_deref(),
                file: file.as_deref(),
                after: after.as_deref(),
                position: *position,
            };
            apply_move(root, project, work, removed, id, to)
        }
        Op::Rename { id, new_id, .. } => {
            apply_rename(profile, work, id, new_id)?;
            if let Some(config) = rename_start(&draft.config, id, new_id) {
                draft.config = config;
            }
            Ok(())
        }
        Op::Retype { id, kind, fields, .. } => apply_retype(project, work, id, kind, fields),
        Op::Replace { id, field, old, new, all, .. } => apply_replace(profile, work, id, field, (old, new), *all),
        Op::Flag { id, flag, .. } => apply_flag(project, work, id, flag.as_deref()),
        Op::Delete { id, .. } => {
            let mut nodes = Vec::new();
            find_node(work, id).into_iter().for_each(|node| node.walk(&mut nodes));
            deleted.extend(nodes.into_iter().map(|node| node.id.clone()));
            apply_delete(project, work, removed, id)
        }
    }
}

/// Whether they have the same type and values. The order only counts between
/// the values of one field.
fn says_the_same(a: &Node, b: &Node) -> bool {
    fn values(node: &Node) -> Vec<(&str, &Value)> {
        let mut values: Vec<_> = node.fields.iter().map(|field| (field.key.as_str(), &field.value)).collect();
        values.sort_by_key(|(key, _)| *key);
        values
    }
    a.kind == b.kind && values(a) == values(b)
}

/// What an operation with `where` is: one for each document that has something
/// to change in it, and how many documents the filter asks for.
fn operations_on(
    profile: &Profile,
    files: &[WorkFile],
    filter: &Filter,
    op: &Op,
) -> Result<(usize, Vec<Op>), Vec<Diagnostic>> {
    let mut nodes = Vec::new();
    files.iter().flat_map(WorkFile::roots).for_each(|root| root.walk(&mut nodes));
    let written: Vec<&str> = nodes.iter().map(|node| node.kind.as_str()).collect();
    filter.check(profile, &written)?;
    let found = filter.select(profile, files.iter().flat_map(WorkFile::roots));
    let has_field = |node: &Node, field: &str| node.fields.iter().any(|found| found.key == field);
    if let Op::Set { field, .. } | Op::Add { field, .. } | Op::Remove { field, .. } | Op::Replace { field, .. } = op {
        let is_known = field == RESERVED_TEST
            || filter.can_have(profile, field)
            || found.iter().any(|node| has_field(node, field));
        if !is_known {
            let message = format!("None of the documents of 'where' can have a field '{field}'");
            return Err(vec![apply_code("E-FIELD-UNKNOWN", message, "", None, Some(field))]);
        }
    }
    let mut gone: BTreeSet<&str> = BTreeSet::new();
    let mut ids = Vec::new();
    for node in &found {
        let has_something = match op {
            Op::Remove { field, value: None, .. } => has_field(node, field),
            Op::Remove { field, value: Some(raw), .. } => {
                let value = raw.clone().parse().map_err(|message| vec![apply_error(message, "", None, Some(field))])?;
                node.fields.iter().any(|found| found.key == *field && found.value == value)
            }
            Op::Replace { field, old, new, .. } => {
                let def = field_def(profile, &node.kind, field);
                let values = node.fields.iter().filter(|found| found.key == *field);
                values.into_iter().any(|found| !matches!(replaced(def, &found.value, old, new, true), Ok(None)))
            }
            // What it holds goes with it.
            Op::Delete { .. } => {
                let is_there = !gone.contains(node.id.as_str());
                let mut inside = Vec::new();
                node.walk(&mut inside);
                gone.extend(inside.into_iter().map(|node| node.id.as_str()));
                is_there
            }
            _ => true,
        };
        if has_something {
            ids.push(node.id.as_str());
        }
    }
    Ok((found.len(), op.on_each(ids)))
}

/// Nodes that are not as the operations expect. The whole batch is compared
/// with the project before any of it is applied.
fn changed_nodes(project: &LoadedProject, requests: &[Request]) -> Result<Vec<Diagnostic>, Vec<Diagnostic>> {
    let mut index: Option<AckIndex> = None;
    let mut conflicts = Vec::new();
    for (id, expected) in requests.iter().filter_map(|request| request.op.expectation()) {
        let node = project.find_node(id);
        let current = if expected.starts_with(HASH_PREFIX) {
            node.map(node_hash)
        } else if expected.starts_with(SUBTREE_PREFIX) {
            let index = index.get_or_insert_with(|| AckIndex::build(project));
            index.entry(id).map(|entry| entry.subtree_hash.clone())
        } else {
            return Err(vec![apply_error(
                format!("Invalid expect_hash '{expected}' for '{id}': expected the hash (h1_) or the subtree_hash (h2_) of the node"),
                node.map_or("", |node| node.file.as_str()),
                Some(id),
                None,
            )]);
        };
        let message = match current {
            Some(current) if current == expected => continue,
            Some(current) => format!(
                "Node '{id}' changed since it was read: its hash is '{current}', not '{expected}'; read it again (`dall get {id}`)"
            ),
            None => format!("Node '{id}' no longer exists: it was deleted or renamed since it was read"),
        };
        let file = node.map_or("", |node| node.file.as_str());
        let conflict = apply_code(E_HASH_CONFLICT, message, file, Some(id), None);
        if !conflicts.contains(&conflict) {
            conflicts.push(conflict);
        }
    }
    Ok(conflicts)
}

pub fn apply_ops(
    root: &Path,
    ops_json: &str,
    write: bool,
) -> Result<ApplyResult, Vec<Diagnostic>> {
    apply_ops_with_expect(root, ops_json, write, None)
}

pub fn apply_ops_with_expect(
    root: &Path,
    ops_json: &str,
    write: bool,
    expected_revision: Option<&str>,
) -> Result<ApplyResult, Vec<Diagnostic>> {
    apply_ops_with_options(root, ops_json, write, expected_revision, false)
}

/// Apply a batch of semantic operations.
///
/// `strict` promotes every candidate warning (including pending `_ack`
/// diagnostics) to an error: nothing is written and the command fails. Without
/// `strict`, warnings are reported in `diagnostics` and the write proceeds.
pub fn apply_ops_with_options(
    root: &Path,
    ops_json: &str,
    write: bool,
    expected_revision: Option<&str>,
    strict: bool,
) -> Result<ApplyResult, Vec<Diagnostic>> {
    let lock = write.then(|| lock_project(root)).transpose().map_err(|busy| vec![busy])?;
    let (change, mut result) = prepare_ops(root, Scope::Documents, ops_json, expected_revision, strict)?;
    if let Some(lock) = &lock {
        change.persist(root, lock)?;
        result.dry_run = false;
    }
    Ok(result)
}

/// Compute and validate a batch without writing: the exact files it will
/// persist and its public result, as a dry run.
pub fn prepare_ops(
    root: &Path,
    scope: Scope,
    ops_json: &str,
    expected_revision: Option<&str>,
    strict: bool,
) -> Result<(PlannedChange, ApplyResult), Vec<Diagnostic>> {
    let batch = Batch::read(ops_json).map_err(|message| vec![Diagnostic::error("E-APPLY", message, "")])?;
    let project = load_project(root)?;
    let revision = project_revision(&project);
    let expectations: Vec<&str> = [expected_revision, batch.expect_revision.as_deref()]
        .into_iter()
        .flatten()
        .collect();
    if let Some(expected) = expectations.iter().find(|expected| **expected != revision) {
        return Err(vec![revision_conflict(expected, &revision)]);
    }

    if scope == Scope::Documents {
        let conflicts = changed_nodes(&project, &batch.requests)?;
        if !conflicts.is_empty() {
            return Err(conflicts);
        }
    }

    let mut draft = Draft::of(&project);
    let mut impact_ids: BTreeSet<String> = BTreeSet::new();
    let mut ops: Vec<Op> = Vec::new();
    let mut selected = Vec::new();
    for (index, request) in batch.requests.into_iter().enumerate() {
        let (matched, each) = match &request.filter {
            None => (0, vec![request.op]),
            Some(_) if scope == Scope::Types => {
                let message = "'where' is for documents: a type, field or check is named by its 'id'";
                return Err(vec![apply_error(message, "", None, None)]);
            }
            Some(filter) => operations_on(&project.profile, &draft.files, filter, &request.op)?,
        };
        let mut changed = 0;
        for op in each {
            if scope == Scope::Documents {
                impact_ids.extend(op.impact_ids());
                // What it leaves behind changes too.
                if let Op::Move { id, .. } | Op::Delete { id, .. } = &op {
                    impact_ids.extend(parent_id(&draft.files, id));
                }
            }
            let before = request.filter.as_ref().and_then(|_| find_node(&draft.files, op.id()).cloned());
            apply_one(root, &project, scope, &mut draft, &op)?;
            let is_same = |old: Node| find_node(&draft.files, op.id()).is_some_and(|new| says_the_same(&old, new));
            changed += usize::from(matches!(op, Op::Move { .. }) || !before.is_some_and(is_same));
            ops.push(op);
        }
        if request.filter.is_some() {
            selected.push(Selected { operation: index + 1, op: request.name, matched, changed });
        }
    }
    draft.finish(scope)?;

    // Validate what the files will say, not the model they were written from.
    let mut change = PlannedChange::new(revision.clone(), draft.changes(&project)?);
    let mut candidate = project.with_changes(&change.files)?;
    let before = match scope {
        Scope::Documents => AckIndex::build(&project),
        Scope::Types => {
            let followed = LoadedProject { profile: draft.definitions.before().clone(), ..project.clone() };
            AckIndex::build(&followed)
        }
    };
    let mut ack_index = AckIndex::build(&candidate);
    let kept = still_acknowledged(root, &project, scope, &ops, &before, &ack_index);
    if !kept.is_empty() {
        for (nid, subtree_hash) in &kept {
            draft.keep_ack(nid, subtree_hash);
        }
        change = PlannedChange::new(revision, draft.changes(&project)?);
        candidate = project.with_changes(&change.files)?;
        ack_index = AckIndex::build(&candidate);
    }

    // A document can be as wrong as it was, because its type changed, but no
    // operation writes another one like that. A schema can leave them so.
    let renamed: Vec<(&str, &str)> = ops
        .iter()
        .filter_map(|op| match op {
            Op::Rename { id, new_id, .. } if scope == Scope::Documents => Some((id.as_str(), new_id.as_str())),
            _ => None,
        })
        .collect();
    let (new, known) =
        introduced((&project, &find_problems(&project)), (&candidate, find_problems(&candidate)), &renamed);
    let (against_type, new): (Vec<_>, Vec<_>) = new.into_iter().partition(is_against_type);
    let is_error = |diagnostic: &&Diagnostic| diagnostic.severity == Severity::Error;
    let mut blocking: Vec<Diagnostic> = new.iter().filter(is_error).cloned().collect();
    blocking.extend(known.iter().filter(is_error).filter(|found| !is_against_type(found)).cloned());
    if scope == Scope::Documents {
        blocking.extend(against_type.iter().filter(is_error).cloned());
    }
    if strict {
        let everything = new.iter().chain(&known).chain(&against_type);
        blocking = everything.cloned().map(|found| Diagnostic { severity: Severity::Error, ..found }).collect();
    }
    if !blocking.is_empty() {
        sort_diagnostics(&mut blocking);
        let everything = new.into_iter().chain(known).chain(against_type);
        blocking.extend(everything.filter(|found| !strict && found.severity == Severity::Warning));
        return Err(blocking);
    }
    let pending = match scope {
        Scope::Documents => Vec::new(),
        // Also what an earlier change of a type left, but not the checks: only
        // those that are not met since this batch are its news.
        Scope::Types => {
            let earlier = known.iter().filter(|found| is_against_type(found) && !is_unmet_check(found));
            to_migrate(&candidate, against_type.iter().chain(earlier))
        }
    };
    let omitted = count(&settle(known, &BTreeSet::new()));
    let mut diagnostics = match scope {
        Scope::Documents => new.into_iter().chain(against_type).collect::<Vec<_>>(),
        Scope::Types => new,
    };
    sort_diagnostics(&mut diagnostics);

    // Acknowledgement preview: `apply` accepts no change, so every node that it
    // leaves without a valid `_ack` is reported for an explicit `ack`.
    diagnostics.retain(|diagnostic| ![W_ACK_MISSING, W_REF_STALE].contains(&diagnostic.code.as_str()));
    let mut stale_acks = ack_index.stale_since(&before);
    let ack_needed = ack_index.missing_since(&before);
    let has_moves = scope == Scope::Documents && ops.iter().any(|op| matches!(op, Op::Move { .. }));
    if !stale_acks.is_empty() && has_moves {
        let is_rename_or_move = |op: &Op| is_rename(scope, op) || matches!(op, Op::Move { .. });
        let only_moved = if ops.iter().all(is_rename_or_move) {
            Some(ack_index)
        } else {
            as_if_only(root, &project, scope, &ops, is_rename_or_move)
        };
        for stale in &mut stale_acks {
            let moved = only_moved.as_ref().and_then(|index| index.entry_by_nid(&stale.nid));
            stale.cause = moved.is_some_and(|entry| entry.subtree_hash == stale.subtree_hash).then_some("move");
        }
    }

    // A node reached from several changes keeps its shortest path.
    fn path(found: &Dependent) -> (usize, &str, Option<&str>) {
        (found.distance, &found.via_field, found.via_role.as_deref())
    }
    let mut nearest: BTreeMap<String, Dependent> = BTreeMap::new();
    for touched_id in &impact_ids {
        // What this batch creates has no dependents yet.
        for found in impact_of(&project, touched_id).unwrap_or_default() {
            let shorter = nearest
                .get(&found.id)
                .is_none_or(|known| path(&found) < path(known));
            if shorter {
                nearest.insert(found.id.clone(), found);
            }
        }
    }
    let mut impact: Vec<Dependent> = nearest.into_values().collect();
    impact.sort_by(|a, b| (a.distance, &a.id).cmp(&(b.distance, &b.id)));
    let impact_total = impact.len();
    impact.retain(|found| found.distance <= 1);

    let result = ApplyResult {
        dry_run: true,
        changed_files: change.changed_files(),
        diff: change.diff(),
        diagnostics,
        omitted,
        impact,
        impact_total,
        stale_acks,
        ack_needed,
        kept_acks: kept.len(),
        to_migrate: pending,
        selected,
    };
    Ok((change, result))
}
