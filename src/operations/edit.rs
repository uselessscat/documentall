//! Semantic, model-based edit operations with canonical serialization,
//! in-memory validation before writing and atomic multi-file writes.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use serde::{Deserialize, Deserializer, Serialize};
use similar::TextDiff;

use crate::adapters::fs_store::{lock_project, safe_relative, FileChange};
use crate::adapters::workspace::{load_project, unreachable_document, LoadedProject};
use crate::domain::format::{canonical_prose_content, is_bare_token, is_id_token, serialize_file};
use crate::domain::identity::{
    generate_nid, is_valid_flag, materialize_hash, node_hash, set_flag, FLAG_VALUES, HASH_PREFIX,
    RESERVED_FLAG, RESERVED_NID, RESERVED_TEST, SUBTREE_PREFIX,
};
use crate::domain::mentions::rename_mentions;
use crate::domain::model::{Diagnostic, Field, Import, Node, ParsedFile, Severity, Span, Value};
use crate::domain::profile::{FieldDef, Profile};
use crate::operations::ack::{AckIndex, AckPreview};
use crate::operations::change::{revision_conflict, PlannedChange};
use crate::operations::query::{impact_of, project_revision, Dependent};
use crate::operations::validate::validate_project;

/// A node is not the one that the caller read.
pub const E_HASH_CONFLICT: &str = "E-HASH-CONFLICT";

#[derive(Clone, Debug, Serialize)]
pub struct ApplyResult {
    pub dry_run: bool,
    pub changed_files: Vec<String>,
    pub diff: String,
    pub diagnostics: Vec<Diagnostic>,
    pub impact: Vec<Dependent>,
    /// Nodes whose `_ack` no longer matches their current subtree hash after
    /// the batch. `apply` never rewrites `_ack`: acknowledging is an explicit
    /// `ack` operation.
    pub stale_acks: Vec<AckPreview>,
    /// Nodes that require an `_ack` (children or incoming references) and do
    /// not declare one after the batch.
    pub ack_needed: Vec<AckPreview>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct OpsFile {
    ops: Vec<Op>,
    #[serde(default)]
    expect_revision: Option<String>,
}

#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(rename_all = "snake_case")]
enum MovePosition {
    Start,
    End,
}

/// `expect_hash` is the hash of the node that the caller read: its own content
/// (`h1_`), or also what it holds and points to (`h2_`).
#[derive(Debug, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
enum Op {
    Set {
        id: String,
        #[serde(default)]
        expect_hash: Option<String>,
        field: String,
        value: RawValue,
    },
    Add {
        id: String,
        #[serde(default)]
        expect_hash: Option<String>,
        field: String,
        value: RawValue,
    },
    Remove {
        id: String,
        #[serde(default)]
        expect_hash: Option<String>,
        field: String,
        #[serde(default)]
        value: Option<RawValue>,
    },
    Create {
        #[serde(default)]
        parent: Option<String>,
        #[serde(rename = "type")]
        kind: String,
        id: String,
        #[serde(default)]
        fields: BTreeMap<String, RawValue>,
        #[serde(default)]
        after: Option<String>,
        #[serde(default)]
        file: Option<String>,
    },
    Move {
        id: String,
        #[serde(default)]
        expect_hash: Option<String>,
        parent: String,
        #[serde(default)]
        after: Option<String>,
        #[serde(default)]
        position: Option<MovePosition>,
    },
    Rename {
        id: String,
        #[serde(default)]
        expect_hash: Option<String>,
        new_id: String,
    },
    /// Review annotation (`_flag`). `flag` must be present: a value sets it and
    /// an explicit `null` clears it.
    Flag {
        id: String,
        #[serde(default)]
        expect_hash: Option<String>,
        #[serde(deserialize_with = "required_nullable")]
        flag: Option<String>,
    },
    /// Delete a node and any descendants. Deleting a root document node removes
    /// its `.dall` file.
    Delete {
        id: String,
        #[serde(default)]
        expect_hash: Option<String>,
    },
}

/// Accept `null` but not an absent key, so a forgotten `flag` never clears one.
fn required_nullable<'de, D>(deserializer: D) -> Result<Option<String>, D::Error>
where
    D: Deserializer<'de>,
{
    Option::<String>::deserialize(deserializer)
}

impl Op {
    /// Node that must still be as the caller read it, with its hash.
    fn expectation(&self) -> Option<(&str, &str)> {
        match self {
            Op::Create { .. } => None,
            Op::Set { id, expect_hash, .. }
            | Op::Add { id, expect_hash, .. }
            | Op::Remove { id, expect_hash, .. }
            | Op::Move { id, expect_hash, .. }
            | Op::Rename { id, expect_hash, .. }
            | Op::Flag { id, expect_hash, .. }
            | Op::Delete { id, expect_hash } => Some((id, expect_hash.as_deref()?)),
        }
    }

    fn impact_ids(&self) -> Vec<String> {
        match self {
            Op::Set { id, .. } | Op::Add { id, .. } | Op::Remove { id, .. } => vec![id.clone()],
            Op::Create { parent, .. } => parent.iter().cloned().collect(),
            Op::Move { id, parent, .. } => vec![id.clone(), parent.clone()],
            Op::Rename { id, .. } => vec![id.clone()],
            // A review annotation changes neither content nor relationships.
            Op::Flag { .. } => Vec::new(),
            Op::Delete { id, .. } => vec![id.clone()],
        }
    }
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct RawValue {
    kind: String,
    #[serde(default)]
    text: Option<String>,
    #[serde(default)]
    value: Option<String>,
    #[serde(default)]
    id: Option<String>,
    #[serde(default)]
    role: Option<String>,
}

impl RawValue {
    fn parse(self) -> Result<Value, String> {
        match self.kind.as_str() {
            "string" => {
                if self.id.is_some() || self.role.is_some() {
                    return Err("string value only accepts 'text' (or 'value')".to_string());
                }
                let value = match (self.text, self.value) {
                    (Some(text), None) | (None, Some(text)) => text,
                    (Some(_), Some(_)) => {
                        return Err(
                            "string value cannot declare both 'text' and 'value'".to_string()
                        )
                    }
                    (None, None) => {
                        return Err("string value requires 'text' or 'value'".to_string())
                    }
                };
                if value.contains('\n') || value.contains('\r') {
                    return Err("string value cannot contain line breaks".to_string());
                }
                Ok(Value::String { value })
            }
            "bare" => {
                if self.text.is_some() || self.id.is_some() || self.role.is_some() {
                    return Err("bare value only accepts 'value'".to_string());
                }
                let value = self
                    .value
                    .ok_or_else(|| "bare value requires 'value'".to_string())?;
                if !is_bare_token(&value) {
                    return Err(format!(
                        "invalid bare value '{value}': expected [A-Za-z0-9_.+-]+ segments joined by '::'"
                    ));
                }
                Ok(Value::Bare { value })
            }
            "prose" => {
                if self.value.is_some() || self.id.is_some() || self.role.is_some() {
                    return Err("prose value only accepts 'text'".to_string());
                }
                let text = self
                    .text
                    .ok_or_else(|| "prose value requires 'text'".to_string())?;
                Ok(Value::Prose {
                    value: canonical_prose_content(&text),
                })
            }
            "ref" => {
                if self.text.is_some() || self.value.is_some() {
                    return Err("ref value only accepts 'id' and optional 'role'".to_string());
                }
                let id = self
                    .id
                    .ok_or_else(|| "ref value requires 'id'".to_string())?;
                if !is_id_token(&id) {
                    return Err(format!("invalid reference ID '{id}'"));
                }
                let role = match self.role {
                    Some(role) => {
                        if !is_id_token(&role) {
                            return Err(format!("invalid reference role '{role}'"));
                        }
                        Some(role)
                    }
                    None => None,
                };
                Ok(Value::Ref { id, role })
            }
            other => Err(format!(
                "invalid value kind '{other}' (expected string, bare, prose or ref)"
            )),
        }
    }
}

struct WorkFile {
    path: String,
    original: String,
    imports: Vec<Import>,
    root: Node,
    extra_roots: Vec<Node>,
    touched: bool,
}

impl WorkFile {
    fn roots(&self) -> impl Iterator<Item = &Node> {
        std::iter::once(&self.root).chain(self.extra_roots.iter())
    }

    fn roots_mut(&mut self) -> impl Iterator<Item = &mut Node> {
        std::iter::once(&mut self.root).chain(self.extra_roots.iter_mut())
    }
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
    if field != RESERVED_TEST && field_def(profile, &kind, field).is_none() {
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
) -> Result<String, Diagnostic> {
    let Some(relative) = safe_relative(raw) else {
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

fn imports_cover(imports: &[Import], canonical: &str) -> bool {
    imports.iter().any(|import| {
        import.path == canonical || canonical.starts_with(&format!("{}::", import.path))
    })
}

fn collect_local_names(profile: &Profile, imports: &[Import]) -> BTreeSet<String> {
    let mut names = BTreeSet::new();
    for import in imports {
        if let Some(alias) = &import.alias {
            names.insert(alias.clone());
            continue;
        }
        if profile.types.contains_key(&import.path) {
            let short = import.path.rsplit("::").next().unwrap_or(&import.path);
            names.insert(short.to_string());
            continue;
        }
        let prefix = format!("{}::", import.path);
        for name in profile.types.keys() {
            if let Some(rest) = name.strip_prefix(&prefix) {
                if !rest.contains("::") {
                    let short = name.rsplit("::").next().unwrap_or(name);
                    names.insert(short.to_string());
                }
            }
        }
    }
    names
}

fn ensure_std_import(profile: &Profile, file: &mut WorkFile, kind: &str) {
    if !kind.starts_with("_std::") || imports_cover(&file.imports, kind) {
        return;
    }
    let used = collect_local_names(profile, &file.imports);
    let short = kind.rsplit("::").next().unwrap_or(kind);
    let alias = if !used.contains(short) {
        None
    } else {
        let base = format!("std_{short}");
        let mut candidate = base.clone();
        let mut suffix = 2usize;
        while used.contains(&candidate) {
            candidate = format!("{base}_{suffix}");
            suffix += 1;
        }
        Some(candidate)
    };
    file.imports.push(Import {
        path: kind.to_string(),
        alias,
        span: Span::default(),
    });
}

fn apply_create(
    root: &Path,
    profile: &Profile,
    work: &mut Vec<WorkFile>,
    parent: Option<&str>,
    kind: &str,
    id: &str,
    fields: BTreeMap<String, RawValue>,
    after: Option<&str>,
    file: Option<&str>,
) -> Result<(), Diagnostic> {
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
        normalize_new_document_path(root, work, file.expect("file present"))?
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
                .map(|parent| has_ancestor_kind(work, parent, owner))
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
    for (key, raw) in fields {
        reject_reserved_field(&key, &target_path, id)?;
        let value = resolve_value(raw, &target_path, id, &key)?;
        node_fields.push(Field {
            key,
            value,
            span: Span::default(),
            key_span: Span::default(),
            value_span: Span::default(),
        });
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
    // A created node never receives an `_ack`: acknowledging is an explicit act
    // and `apply` never writes `_ack`. The node is reported in `ack_needed`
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
        ensure_std_import(profile, &mut work[file_idx], kind);
    } else {
        let mut new_file = WorkFile {
            path: target_path.clone(),
            original: String::new(),
            imports: Vec::new(),
            root: new_node,
            extra_roots: Vec::new(),
            touched: true,
        };
        ensure_std_import(profile, &mut new_file, kind);
        let insert_at = work
            .iter()
            .position(|candidate| candidate.path.as_str() > target_path.as_str())
            .unwrap_or(work.len());
        work.insert(insert_at, new_file);
    }
    Ok(())
}

/// True when some ancestor of `id` (or `id` itself) has kind `kind`.
fn has_ancestor_kind(files: &[WorkFile], id: &str, kind: &str) -> bool {
    fn walk(node: &Node, id: &str, kind: &str, seen: &mut bool) -> bool {
        if node.id == id {
            *seen = true;
            return node.kind == kind;
        }
        for child in &node.children {
            if walk(child, id, kind, seen) {
                return true;
            }
        }
        false
    }
    for file in files {
        for root in file.roots() {
            let mut seen = false;
            let found = walk(root, id, kind, &mut seen);
            if seen {
                return found;
            }
        }
    }
    false
}

fn apply_move(
    profile: &Profile,
    work: &mut Vec<WorkFile>,
    id: &str,
    parent: &str,
    after: Option<&str>,
    position: Option<MovePosition>,
) -> Result<(), Diagnostic> {
    let old_file_idx = find_file_index(work, id)
        .ok_or_else(|| apply_error(format!("Node '{id}' does not exist"), "", Some(id), None))?;
    let old_path = work[old_file_idx].path.clone();
    if after.is_some() && position.is_some() {
        return Err(apply_error(
            "move cannot combine 'after' with 'position'",
            &old_path,
            Some(id),
            None,
        ));
    }
    let old_parent = work[old_file_idx]
        .roots()
        .find_map(|root| parent_id_in(root, id))
        .ok_or_else(|| {
            apply_error(
                format!("Root node '{}' cannot be moved", id),
                &old_path,
                Some(id),
                None,
            )
        })?;
    let dest_file_idx = find_file_index(work, parent).ok_or_else(|| {
        apply_error(
            format!("Parent node '{}' does not exist", parent),
            "",
            Some(parent),
            None,
        )
    })?;
    let dest_path = work[dest_file_idx].path.clone();
    let moving = find_node(work, id).expect("node exists");
    if find_node_in(moving, parent).is_some() {
        return Err(apply_error(
            format!(
                "Cannot move '{}' into itself or its descendant '{}'",
                id, parent
            ),
            &old_path,
            Some(id),
            None,
        ));
    }
    if let Some(after) = after {
        if after == id {
            return Err(apply_error(
                "move cannot position a node after itself",
                &old_path,
                Some(id),
                None,
            ));
        }
    }
    let mut moved_opt = None;
    for root in work[old_file_idx].roots_mut() {
        if let Some(moved) = remove_child_by_id(root, id) {
            moved_opt = Some(moved);
            break;
        }
    }
    let Some(mut moved) = moved_opt else {
        return Err(apply_error(
            format!("Node '{}' is not a child node", id),
            &old_path,
            Some(id),
            None,
        ));
    };
    set_file_recursive(&mut moved, &dest_path);
    let mut nodes = Vec::new();
    moved.walk(&mut nodes);
    for node in nodes {
        ensure_std_import(profile, &mut work[dest_file_idx], &node.kind);
    }
    let parent_node = find_node_mut(work, parent).expect("parent exists");
    match (after, position) {
        (Some(after), None) => {
            let Some(index) = parent_node
                .children
                .iter()
                .position(|child| child.id == after)
            else {
                return Err(apply_error(
                    format!(
                        "Sibling '{}' does not exist under parent '{}'",
                        after, parent
                    ),
                    &dest_path,
                    Some(parent),
                    None,
                ));
            };
            parent_node.children.insert(index + 1, moved);
        }
        (None, Some(MovePosition::Start)) => {
            parent_node.children.insert(0, moved);
        }
        _ => {
            parent_node.children.push(moved);
        }
    }
    work[old_file_idx].touched = true;
    work[dest_file_idx].touched = true;
    materialize_by_id(work, id);
    materialize_by_id(work, parent);
    materialize_by_id(work, &old_parent);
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
    let path = work[file_idx].path.clone();
    if work[file_idx].root.id == id {
        if work[file_idx].extra_roots.is_empty() {
            let file = work.remove(file_idx);
            // A file created earlier in the same batch never existed on disk, so
            // removing it is not a filesystem deletion nor a diff.
            if !file.original.is_empty() {
                removed.push((file.path, file.original));
            }
            return Ok(());
        }
        work[file_idx].root = work[file_idx].extra_roots.remove(0);
        work[file_idx].touched = true;
        return Ok(());
    }
    if let Some(position) = work[file_idx]
        .extra_roots
        .iter()
        .position(|root| root.id == id)
    {
        work[file_idx].extra_roots.remove(position);
        work[file_idx].touched = true;
        return Ok(());
    }
    let mut removed_child = false;
    for root in work[file_idx].roots_mut() {
        if remove_child_by_id(root, id).is_some() {
            removed_child = true;
            break;
        }
    }
    if !removed_child {
        return Err(apply_error(
            format!("Node '{id}' does not exist"),
            &path,
            Some(id),
            None,
        ));
    }
    work[file_idx].touched = true;
    Ok(())
}

fn apply_one(
    root: &Path,
    project: &LoadedProject,
    work: &mut Vec<WorkFile>,
    removed: &mut Vec<(String, String)>,
    op: &Op,
) -> Result<(), Diagnostic> {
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
            let fields = fields
                .iter()
                .map(|(key, value)| (key.clone(), RawValue::clone(value)))
                .collect();
            apply_create(
                root,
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
            after,
            position,
            ..
        } => apply_move(profile, work, id, parent, after.as_deref(), *position),
        Op::Rename { id, new_id, .. } => apply_rename(profile, work, id, new_id),
        Op::Flag { id, flag, .. } => apply_flag(project, work, id, flag.as_deref()),
        Op::Delete { id, .. } => apply_delete(project, work, removed, id),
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

/// Nodes that are not as the operations expect. The whole batch is compared
/// with the project before any of it is applied.
fn changed_nodes(project: &LoadedProject, ops: &[Op]) -> Result<Vec<Diagnostic>, Vec<Diagnostic>> {
    let mut index: Option<AckIndex> = None;
    let mut conflicts = Vec::new();
    for (id, expected) in ops.iter().filter_map(Op::expectation) {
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
    let (change, mut result) = prepare_ops(root, ops_json, expected_revision, strict)?;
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
    ops_json: &str,
    expected_revision: Option<&str>,
    strict: bool,
) -> Result<(PlannedChange, ApplyResult), Vec<Diagnostic>> {
    let parsed: OpsFile = match serde_json::from_str(ops_json) {
        Ok(parsed) => parsed,
        Err(err) => {
            return Err(vec![Diagnostic::error(
                "E-APPLY",
                format!("Invalid JSON operations: {err}"),
                "",
            )]);
        }
    };
    let project = load_project(root)?;
    let revision = project_revision(&project);
    let expectations: Vec<&str> = [expected_revision, parsed.expect_revision.as_deref()]
        .into_iter()
        .flatten()
        .collect();
    if let Some(expected) = expectations.iter().find(|expected| **expected != revision) {
        return Err(vec![revision_conflict(expected, &revision)]);
    }

    let conflicts = changed_nodes(&project, &parsed.ops)?;
    if !conflicts.is_empty() {
        return Err(conflicts);
    }

    let mut work: Vec<WorkFile> = project
        .files
        .iter()
        .map(|file| WorkFile {
            path: file.path.clone(),
            original: file.bytes.clone(),
            imports: file.imports.clone(),
            root: file.root.clone(),
            extra_roots: file.extra_roots.clone(),
            touched: false,
        })
        .collect();

    let mut removed: Vec<(String, String)> = Vec::new();
    for op in &parsed.ops {
        apply_one(root, &project, &mut work, &mut removed, op)
            .map_err(|diagnostic| vec![diagnostic])?;
    }

    let mut files: Vec<FileChange> = Vec::new();
    for file in work.into_iter().filter(|file| file.touched) {
        let parsed = ParsedFile {
            imports: file.imports,
            root: file.root,
            extra_roots: file.extra_roots,
        };
        let text = serialize_file(&parsed)
            .map_err(|message| vec![apply_error(message, &file.path, None, None)])?;
        files.push(FileChange {
            path: file.path,
            // Files created by this batch start without content.
            before: (!file.original.is_empty()).then_some(file.original),
            after: Some(text),
        });
    }
    for (path, original) in removed {
        files.push(FileChange {
            path,
            before: Some(original),
            after: None,
        });
    }
    let change = PlannedChange::new(revision, files);

    // Validate what the files will say, not the model they were written from.
    let candidate = project.with_changes(&change.files)?;
    let mut diagnostics = validate_project(&candidate);
    if strict {
        for diagnostic in &mut diagnostics {
            if diagnostic.severity == Severity::Warning {
                diagnostic.severity = Severity::Error;
            }
        }
    }
    if diagnostics
        .iter()
        .any(|diagnostic| diagnostic.severity == Severity::Error)
    {
        return Err(diagnostics);
    }

    // Acknowledgement preview: `apply` never writes `_ack`, so every node whose
    // subtree hash moved (and every node that still lacks a required `_ack`) is
    // reported for an explicit `ack`.
    let ack_index = AckIndex::build(&candidate);
    let stale_acks = ack_index.stale_since(&AckIndex::build(&project));
    let ack_needed = ack_index.missing();

    let mut impact_ids: BTreeSet<String> = BTreeSet::new();
    for op in &parsed.ops {
        for id in op.impact_ids() {
            impact_ids.insert(id);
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

    let result = ApplyResult {
        dry_run: true,
        changed_files: change.changed_files(),
        diff: change.diff(),
        diagnostics,
        impact,
        stale_acks,
        ack_needed,
    };
    Ok((change, result))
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
