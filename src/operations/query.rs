//! Read-only, deterministic queries over a loaded documentall project.

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::path::Path;

use serde::Serialize;
use serde_json::{json, Value as JsonValue};

use crate::adapters::workspace::{load_profile, LoadedProject};
use crate::domain::identity::{
    explicit_flag, explicit_hash, explicit_nid, is_reserved_field, node_hash, normalize_newlines,
};
use crate::domain::model::{Diagnostic, Field, Node, Severity, Value};
use crate::domain::profile::STD_SOURCE_TYPE;
use crate::operations::ack::AckIndex;
use crate::operations::validate::{source_status, validate_project, SourceStatus};

pub use crate::adapters::workspace::project_revision;

fn not_found(id: &str) -> Vec<Diagnostic> {
    vec![
        Diagnostic::error("E-NOT-FOUND", format!("Node '{id}' does not exist"), "")
            .on_node(id.to_string()),
    ]
}

pub fn value_kind(value: &Value) -> &'static str {
    match value {
        Value::String { .. } => "string",
        Value::Bare { .. } => "bare",
        Value::Ref { .. } => "ref",
        Value::Prose { .. } => "prose",
    }
}

pub fn display_value(value: &Value) -> String {
    match value {
        Value::Prose { value } => normalize_newlines(value),
        other => other.as_display(),
    }
}

fn field_json(field: &Field) -> JsonValue {
    json!({
        "key": field.key,
        "value": display_value(&field.value),
        "value_kind": value_kind(&field.value),
        "span": { "start": field.span.start, "end": field.span.end },
        "value_span": { "start": field.value_span.start, "end": field.value_span.end },
    })
}

pub fn node_json(project: &LoadedProject, node: &Node) -> JsonValue {
    let parent = project.parent_of(&node.id).map(|p| p.id.clone());
    let children: Vec<&str> = node.children.iter().map(|c| c.id.as_str()).collect();
    let fields: Vec<JsonValue> = node
        .fields
        .iter()
        .filter(|field| !is_reserved_field(&field.key))
        .map(field_json)
        .collect();
    let local_hash = node_hash(node);
    let hash = explicit_hash(node)
        .unwrap_or(local_hash.as_str())
        .to_string();
    let nid = explicit_nid(node).unwrap_or("").to_string();
    let index = AckIndex::build(project);
    let entry = index.entry(&node.id);
    json!({
        "node": {
            "id": node.id,
            "kind": node.kind,
            "nid": nid,
            "hash": hash,
            "local_hash": local_hash,
            "subtree_hash": entry.map(|entry| entry.subtree_hash.clone()),
            "ack": entry.and_then(|entry| entry.ack.clone()),
            "ack_status": entry.map(|entry| entry.status.label()),
            "needs_ack": entry.map(|entry| entry.needs_ack).unwrap_or(false),
            "flag": explicit_flag(node),
            "tests": project.evidence(node),
            "file": node.file,
            "span": { "start": node.span.start, "end": node.span.end },
            "parent": parent,
            "children": children,
            "fields": fields,
        }
    })
}

pub(crate) fn source_status_label(status: &SourceStatus) -> &'static str {
    match status {
        SourceStatus::Current => "current",
        SourceStatus::Expired => "expired",
        SourceStatus::NoSnapshot => "no_snapshot",
        SourceStatus::DigestChanged => "digest_changed",
        SourceStatus::Pending => "pending",
    }
}

fn direct_related_sources<'a>(
    project: &'a LoadedProject,
    node: &'a Node,
) -> BTreeMap<String, &'a Node> {
    let mut sources: BTreeMap<String, &'a Node> = BTreeMap::new();
    if node.kind == STD_SOURCE_TYPE {
        sources.insert(node.id.clone(), node);
    }
    for field in &node.fields {
        if let Value::Ref { id: target, .. } = &field.value {
            if let Some(target_node) = project.find_node(target) {
                if target_node.kind == STD_SOURCE_TYPE {
                    sources.insert(target_node.id.clone(), target_node);
                }
            }
        }
    }
    sources
}

fn sources_with_status(
    project: &LoadedProject,
    sources: &BTreeMap<String, &Node>,
    as_of: Option<&str>,
) -> Vec<JsonValue> {
    sources
        .values()
        .map(|source_node| {
            let status = source_status(project, source_node, as_of);
            json!({
                "id": source_node.id,
                "status": source_status_label(&status),
            })
        })
        .collect()
}

pub fn get_node_with_as_of(
    project: &LoadedProject,
    id: &str,
    as_of: Option<&str>,
) -> Result<JsonValue, Vec<Diagnostic>> {
    let Some(node) = project.find_node(id) else {
        return Err(not_found(id));
    };
    let mut value = node_json(project, node);
    let sources = direct_related_sources(project, node);
    value["sources"] = JsonValue::Array(sources_with_status(project, &sources, as_of));
    Ok(value)
}

pub fn get_node(project: &LoadedProject, id: &str) -> Result<JsonValue, Vec<Diagnostic>> {
    get_node_with_as_of(project, id, None)
}

fn is_id_byte(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || byte == b'_' || byte == b'.' || byte == b'-'
}

/// Extract `@ID` mentions from a free-text value. Simple manual scanner for
/// `@` followed by `[A-Za-z0-9_.-]+`; trailing sentence punctuation
/// (`.`, `,`, `;`, `:`) is trimmed while internal dots remain part of the ID.
/// Returns targets in textual order.
pub fn extract_mentions(text: &str) -> Vec<String> {
    let bytes = text.as_bytes();
    let mut out = Vec::new();
    let mut i = 0usize;
    while i < bytes.len() {
        if bytes[i] == b'@' {
            let start = i + 1;
            let mut j = start;
            while j < bytes.len() && is_id_byte(bytes[j]) {
                j += 1;
            }
            let mut end = j;
            while end > start && matches!(bytes[end - 1], b'.' | b',' | b';' | b':') {
                end -= 1;
            }
            if end > start {
                out.push(text[start..end].to_string());
                i = j;
                continue;
            }
        }
        i += 1;
    }
    out
}

pub fn refs_for_as_of(
    project: &LoadedProject,
    id: &str,
    as_of: Option<&str>,
) -> Result<JsonValue, Vec<Diagnostic>> {
    let Some(node) = project.find_node(id) else {
        return Err(not_found(id));
    };

    let mut outgoing = Vec::new();
    for field in &node.fields {
        if let Value::Ref { id: target, role } = &field.value {
            outgoing.push(json!({
                "field": field.key,
                "target": target,
                "role": role,
            }));
        }
    }

    let mut incoming_entries: Vec<(String, String, Option<String>)> = Vec::new();
    for candidate in project.all_nodes() {
        for field in &candidate.fields {
            if let Value::Ref { id: target, role } = &field.value {
                if target == id {
                    incoming_entries.push((candidate.id.clone(), field.key.clone(), role.clone()));
                }
            }
        }
    }
    incoming_entries.sort_by(|a, b| {
        (a.0.as_str(), a.1.as_str(), a.2.as_deref()).cmp(&(
            b.0.as_str(),
            b.1.as_str(),
            b.2.as_deref(),
        ))
    });
    let incoming: Vec<JsonValue> = incoming_entries
        .into_iter()
        .map(|(from, field, role)| {
            json!({
                "from": from,
                "field": field,
                "role": role,
            })
        })
        .collect();

    // Mentions are collected from Prose and String values only; typed refs are
    // represented by Value::Ref and never live in those variants. Only mentions
    // whose target is the queried node are reported.
    let mut mention_set: BTreeSet<(String, String, String)> = BTreeSet::new();
    for candidate in project.all_nodes() {
        for field in &candidate.fields {
            let text = match &field.value {
                Value::Prose { value } | Value::String { value } => Some(value.as_str()),
                _ => None,
            };
            if let Some(text) = text {
                for target in extract_mentions(text) {
                    if target == id {
                        mention_set.insert((candidate.id.clone(), field.key.clone(), target));
                    }
                }
            }
        }
    }
    let mentions: Vec<JsonValue> = mention_set
        .into_iter()
        .map(|(node, field, target)| {
            json!({
                "node": node,
                "field": field,
                "target": target,
            })
        })
        .collect();

    let sources = direct_related_sources(project, node);
    let sources_json = sources_with_status(project, &sources, as_of);
    let index = AckIndex::build(project);
    let entry = index.entry(id);

    Ok(json!({
        "local_hash": node_hash(node),
        "subtree_hash": entry.map(|entry| entry.subtree_hash.clone()),
        "ack": entry.and_then(|entry| entry.ack.clone()),
        "ack_status": entry.map(|entry| entry.status.label()),
        "needs_ack": entry.map(|entry| entry.needs_ack).unwrap_or(false),
        "outgoing": outgoing,
        "incoming": incoming,
        "inverses": incoming,
        "mentions": mentions,
        "sources": sources_json,
    }))
}

pub fn refs_for(project: &LoadedProject, id: &str) -> Result<JsonValue, Vec<Diagnostic>> {
    refs_for_as_of(project, id, None)
}

struct ReverseEdge {
    field: String,
    role: Option<String>,
}

pub fn impact_of(project: &LoadedProject, id: &str) -> Result<JsonValue, Vec<Diagnostic>> {
    if project.find_node(id).is_none() {
        return Err(not_found(id));
    }

    // Reverse adjacency: target -> source node -> deterministic incoming edge.
    let mut reverse: BTreeMap<String, BTreeMap<String, ReverseEdge>> = BTreeMap::new();
    for node in project.all_nodes() {
        for field in &node.fields {
            if let Value::Ref { id: target, role } = &field.value {
                let edges = reverse.entry(target.clone()).or_default();
                let candidate = (field.key.clone(), role.clone());
                let replace = match edges.get(&node.id) {
                    None => true,
                    Some(existing) => {
                        (candidate.0.as_str(), candidate.1.as_deref())
                            < (existing.field.as_str(), existing.role.as_deref())
                    }
                };
                if replace {
                    edges.insert(
                        node.id.clone(),
                        ReverseEdge {
                            field: field.key.clone(),
                            role: role.clone(),
                        },
                    );
                }
            }
        }
    }

    #[derive(Clone)]
    struct RefDependent {
        distance: usize,
        via_field: String,
        via_role: Option<String>,
    }

    let mut ref_dependents: BTreeMap<String, RefDependent> = BTreeMap::new();
    let mut queue: VecDeque<(String, usize)> = VecDeque::new();
    queue.push_back((id.to_string(), 0));
    while let Some((current, distance)) = queue.pop_front() {
        if let Some(sources) = reverse.get(&current) {
            for (source, edge) in sources {
                if source == id || ref_dependents.contains_key(source) {
                    continue;
                }
                ref_dependents.insert(
                    source.clone(),
                    RefDependent {
                        distance: distance + 1,
                        via_field: edge.field.clone(),
                        via_role: edge.role.clone(),
                    },
                );
                queue.push_back((source.clone(), distance + 1));
            }
        }
    }

    // Prose/string mentions of the queried ID are reporting dependencies at
    // distance 1 when the node is not already a typed-ref dependent.
    let mut mention_fields: BTreeMap<String, String> = BTreeMap::new();
    for candidate in project.all_nodes() {
        if candidate.id == id {
            continue;
        }
        for field in &candidate.fields {
            let text = match &field.value {
                Value::Prose { value } | Value::String { value } => Some(value.as_str()),
                _ => None,
            };
            if let Some(text) = text {
                if extract_mentions(text).iter().any(|target| target == id) {
                    mention_fields
                        .entry(candidate.id.clone())
                        .and_modify(|existing| {
                            if field.key.as_str() < existing.as_str() {
                                *existing = field.key.clone();
                            }
                        })
                        .or_insert_with(|| field.key.clone());
                }
            }
        }
    }

    let mut dependents: Vec<JsonValue> = Vec::new();
    for (node_id, dep) in &ref_dependents {
        let kind = project
            .find_node(node_id)
            .map(|n| n.kind.clone())
            .unwrap_or_default();
        dependents.push(json!({
            "id": node_id,
            "kind": kind,
            "distance": dep.distance,
            "via_field": dep.via_field,
            "via_role": dep.via_role,
            "mention": false,
        }));
    }
    for (node_id, field) in &mention_fields {
        if ref_dependents.contains_key(node_id) {
            continue;
        }
        let kind = project
            .find_node(node_id)
            .map(|n| n.kind.clone())
            .unwrap_or_default();
        dependents.push(json!({
            "id": node_id,
            "kind": kind,
            "distance": 1,
            "via_field": field,
            "via_role": JsonValue::Null,
            "mention": true,
        }));
    }
    dependents.sort_by(|a, b| {
        let a_distance = a["distance"].as_u64().unwrap_or(0);
        let b_distance = b["distance"].as_u64().unwrap_or(0);
        (a_distance, a["id"].as_str().unwrap_or(""))
            .cmp(&(b_distance, b["id"].as_str().unwrap_or("")))
    });

    Ok(json!({ "dependents": dependents }))
}

#[derive(Clone, Debug, Serialize)]
pub struct ContextResult {
    pub id: String,
    pub text: String,
    pub bytes: usize,
    pub max_bytes: Option<usize>,
    pub incomplete: bool,
    pub omitted: Vec<String>,
}

pub fn field_text(node: &Node, key: &str) -> Option<String> {
    let field = node.fields.iter().find(|field| field.key == key)?;
    match &field.value {
        Value::String { value } | Value::Bare { value } => {
            if value.trim().is_empty() {
                None
            } else {
                Some(value.clone())
            }
        }
        _ => None,
    }
}

fn node_summary(node: &Node) -> String {
    let raw = field_text(node, "title")
        .or_else(|| field_text(node, "statement"))
        .or_else(|| {
            node.fields.iter().find_map(|field| match &field.value {
                Value::Prose { value } => Some(value.clone()),
                _ => None,
            })
        })
        .unwrap_or_default();
    raw.replace('\n', " ").trim().to_string()
}

struct ContextItem {
    label: String,
    text: String,
}

pub fn context_for(project: &LoadedProject, id: &str, max_bytes: Option<usize>) -> ContextResult {
    context_for_as_of(project, id, max_bytes, None)
}

pub fn context_for_as_of(
    project: &LoadedProject,
    id: &str,
    max_bytes: Option<usize>,
    as_of: Option<&str>,
) -> ContextResult {
    let Some(node) = project.find_node(id) else {
        return ContextResult {
            id: id.to_string(),
            text: String::new(),
            bytes: 0,
            max_bytes,
            incomplete: true,
            omitted: vec![format!("node not found: {id}")],
        };
    };

    let nid = explicit_nid(node).unwrap_or("").to_string();
    let hash = node_hash(node);
    let index = AckIndex::build(project);
    let entry = index.entry(&node.id);
    let subtree_hash = entry
        .map(|entry| entry.subtree_hash.clone())
        .unwrap_or_default();
    let ack = entry
        .and_then(|entry| entry.ack.clone())
        .unwrap_or_else(|| "none".to_string());
    let ack_status = entry.map(|entry| entry.status.label()).unwrap_or("ok");
    let needs_ack = entry.map(|entry| entry.needs_ack).unwrap_or(false);
    let mut identity_text = format!(
        "id: {}\nkind: {}\nnid: {}\nhash: {}\nsubtree_hash: {}\nack: {}\nack_status: {}\nneeds_ack: {}\nfile: {}\nspan: {}..{}\n",
        node.id,
        node.kind,
        nid,
        hash,
        subtree_hash,
        ack,
        ack_status,
        needs_ack,
        node.file,
        node.span.start,
        node.span.end
    );
    if let Some(flag) = explicit_flag(node) {
        identity_text.push_str(&format!("flag: {flag}\n"));
    }
    let identity_item = ContextItem {
        label: format!("identity {}", node.id),
        text: identity_text,
    };

    let mut items: Vec<ContextItem> = Vec::new();

    // Parent.
    if let Some(parent) = project.parent_of(&node.id) {
        items.push(ContextItem {
            label: format!("parent {}", parent.id),
            text: format!("parent: {} ({})\n", parent.id, parent.kind),
        });
    }

    // Fields (prose is emitted complete and normalized; reserved fields are hidden).
    for field in node
        .fields
        .iter()
        .filter(|field| !is_reserved_field(&field.key))
    {
        let mut text = format!("field {}: {}", field.key, display_value(&field.value));
        if !text.ends_with('\n') {
            text.push('\n');
        }
        items.push(ContextItem {
            label: format!("field {}", field.key),
            text,
        });
    }

    // Children.
    for child in &node.children {
        let summary = node_summary(child);
        let text = if summary.is_empty() {
            format!("child {} ({})\n", child.id, child.kind)
        } else {
            format!("child {} ({}): {}\n", child.id, child.kind, summary)
        };
        items.push(ContextItem {
            label: format!("child {}", child.id),
            text,
        });
    }

    // The evidence and its state: code and files are part of what an `_ack` accepts,
    // also those of the descendants.
    let mut subtree = Vec::new();
    node.walk(&mut subtree);
    for owner in subtree {
        for found in project.evidence(owner) {
            items.push(ContextItem {
                label: format!("test {}", found.target),
                text: format!("test {} {}:{}: {} ({})\n", owner.id, found.strategy, found.target, found.status.label(), found.detail),
            });
        }
    }

    // Outgoing typed references.
    for field in &node.fields {
        if let Value::Ref { id: target, role } = &field.value {
            let role_text = role
                .as_deref()
                .map(|r| format!(" as {r}"))
                .unwrap_or_default();
            items.push(ContextItem {
                label: format!("outgoing {} -> @{}", field.key, target),
                text: format!("out {}: @{}{}\n", field.key, target, role_text),
            });
        }
    }

    // Direct incoming typed references.
    let mut incoming: Vec<(String, String, Option<String>)> = Vec::new();
    for candidate in project.all_nodes() {
        for field in &candidate.fields {
            if let Value::Ref { id: target, role } = &field.value {
                if target == &node.id {
                    incoming.push((candidate.id.clone(), field.key.clone(), role.clone()));
                }
            }
        }
    }
    incoming.sort_by(|a, b| {
        (a.0.as_str(), a.1.as_str(), a.2.as_deref()).cmp(&(
            b.0.as_str(),
            b.1.as_str(),
            b.2.as_deref(),
        ))
    });
    for (from, field, role) in incoming {
        let role_text = role
            .as_deref()
            .map(|r| format!(" as {r}"))
            .unwrap_or_default();
        items.push(ContextItem {
            label: format!("incoming {} {}", from, field),
            text: format!("in {} {}: @{}{}\n", from, field, node.id, role_text),
        });
    }

    // Linked/related sources with derived status using the effective as_of.
    let mut related_sources: BTreeMap<String, &Node> = BTreeMap::new();
    if node.kind == STD_SOURCE_TYPE {
        related_sources.insert(node.id.clone(), node);
    }
    for field in &node.fields {
        if let Value::Ref { id: target, .. } = &field.value {
            if let Some(target_node) = project.find_node(target) {
                if target_node.kind == STD_SOURCE_TYPE {
                    related_sources.insert(target_node.id.clone(), target_node);
                }
            }
        }
    }
    for candidate in project.all_nodes() {
        if candidate.kind != STD_SOURCE_TYPE {
            continue;
        }
        let references_node = candidate.fields.iter().any(
            |field| matches!(&field.value, Value::Ref { id: target, .. } if target == &node.id),
        );
        if references_node {
            related_sources.insert(candidate.id.clone(), candidate);
        }
    }
    for (source_id, source_node) in related_sources {
        let status = source_status(project, source_node, as_of);
        let url = field_text(source_node, "url").unwrap_or_else(|| "-".to_string());
        items.push(ContextItem {
            label: format!("source {} ({})", source_id, source_status_label(&status)),
            text: format!(
                "source {}: {} {}\n",
                source_id,
                source_status_label(&status),
                url
            ),
        });
    }

    // Coverage/validation diagnostics for the node and its direct children.
    let diagnostics = validate_project(project, as_of);
    let mut scope: BTreeSet<String> = BTreeSet::new();
    scope.insert(node.id.clone());
    for child in &node.children {
        scope.insert(child.id.clone());
    }
    for diagnostic in diagnostics {
        let Some(diag_node) = diagnostic.node.as_deref() else {
            continue;
        };
        if !scope.contains(diag_node) {
            continue;
        }
        let severity = match diagnostic.severity {
            Severity::Error => "error",
            Severity::Warning => "warning",
        };
        let location = match (&diagnostic.node, &diagnostic.field) {
            (Some(n), Some(f)) => format!("{n}.{f}"),
            (Some(n), None) => n.clone(),
            (None, Some(f)) => format!("?{f}"),
            (None, None) => "-".to_string(),
        };
        let label = format!("diagnostic {} {}", diagnostic.code, location);
        items.push(ContextItem {
            label,
            text: format!(
                "diagnostic {} {} {}: {}\n",
                severity, diagnostic.code, location, diagnostic.message
            ),
        });
    }

    let Some(limit) = max_bytes else {
        let mut text = identity_item.text;
        for item in items {
            text.push_str(&item.text);
        }
        let bytes = text.len();
        return ContextResult {
            id: node.id.clone(),
            text,
            bytes,
            max_bytes: None,
            incomplete: false,
            omitted: Vec::new(),
        };
    };

    // If the minimum identity block does not fit, return empty text and list
    // everything as omitted.
    if identity_item.text.len() > limit {
        let mut omitted = vec![identity_item.label];
        omitted.extend(items.into_iter().map(|item| item.label));
        return ContextResult {
            id: node.id.clone(),
            text: String::new(),
            bytes: 0,
            max_bytes,
            incomplete: true,
            omitted,
        };
    }

    let mut text = identity_item.text;
    let mut omitted = Vec::new();
    for item in items {
        if text.len() + item.text.len() <= limit {
            text.push_str(&item.text);
        } else {
            omitted.push(item.label);
        }
    }
    let bytes = text.len();
    let incomplete = !omitted.is_empty();
    ContextResult {
        id: node.id.clone(),
        text,
        bytes,
        max_bytes,
        incomplete,
        omitted,
    }
}

fn gap_json(diagnostic: &Diagnostic) -> JsonValue {
    json!({
        "code": diagnostic.code,
        "severity": diagnostic.severity,
        "node": diagnostic.node,
        "field": diagnostic.field,
        "message": diagnostic.message,
    })
}

/// Build the `trace --gaps` data payload from already computed validation
/// diagnostics, keeping only coverage diagnostics as gaps.
pub fn gaps_from_diagnostics(diagnostics: &[Diagnostic]) -> JsonValue {
    let gaps: Vec<JsonValue> = diagnostics
        .iter()
        .filter(|diagnostic| diagnostic.code.contains("COVERAGE"))
        .map(gap_json)
        .collect();
    json!({ "gaps": gaps })
}

/// Coverage diagnostics only, preserving the stable validation ordering.
pub fn trace_gap_diagnostics(project: &LoadedProject, as_of: Option<&str>) -> Vec<Diagnostic> {
    validate_project(project, as_of)
        .into_iter()
        .filter(|diagnostic| diagnostic.code.contains("COVERAGE"))
        .collect()
}

pub fn trace_gaps(project: &LoadedProject, as_of: Option<&str>) -> JsonValue {
    gaps_from_diagnostics(&validate_project(project, as_of))
}

pub fn trace_has_blocking_gaps(project: &LoadedProject, as_of: Option<&str>) -> bool {
    validate_project(project, as_of)
        .iter()
        .any(|diagnostic| diagnostic.severity == Severity::Error)
}

pub fn sources_report(project: &LoadedProject, as_of: Option<&str>) -> JsonValue {
    let mut nodes: Vec<&Node> = project
        .all_nodes()
        .into_iter()
        .filter(|node| node.kind == STD_SOURCE_TYPE)
        .collect();
    nodes.sort_by(|a, b| a.id.cmp(&b.id));

    let sources: Vec<JsonValue> = nodes
        .into_iter()
        .map(|node| {
            let status = source_status(project, node, as_of);
            json!({
                "id": node.id,
                "kind": node.kind,
                "file": node.file,
                "nid": explicit_nid(node).unwrap_or(""),
                "status": source_status_label(&status),
                "url": field_text(node, "url"),
                "title": field_text(node, "title"),
                "version": field_text(node, "version"),
                "checked_at": field_text(node, "checked_at"),
                "valid_until": field_text(node, "valid_until"),
                "digest": field_text(node, "digest"),
                "snapshot": field_text(node, "snapshot"),
            })
        })
        .collect();
    json!({ "sources": sources })
}

pub fn schema_json(root: &Path) -> Result<JsonValue, Vec<Diagnostic>> {
    let profile = load_profile(root)?;
    Ok(crate::contract::profile_schema_json(&profile))
}

pub fn check_summary(project: &LoadedProject, diagnostics: &[Diagnostic]) -> JsonValue {
    check_summary_scoped(project, diagnostics, None)
}

pub fn check_summary_scoped(
    project: &LoadedProject,
    diagnostics: &[Diagnostic],
    scopes: Option<&[String]>,
) -> JsonValue {
    let in_scope = |path: &str| match scopes {
        None => true,
        Some(list) => list.iter().any(|scope| {
            scope.is_empty() || path == scope || path.starts_with(&format!("{scope}/"))
        }),
    };
    let files = project
        .files
        .iter()
        .filter(|file| in_scope(&file.path))
        .count();
    let mut nodes_count = 0usize;
    let mut typed_refs = 0usize;
    for file in &project.files {
        if !in_scope(&file.path) {
            continue;
        }
        let mut nodes = Vec::new();
        for root in file.roots() {
            root.walk(&mut nodes);
        }
        nodes_count += nodes.len();
        for node in nodes {
            for field in &node.fields {
                if matches!(field.value, Value::Ref { .. }) {
                    typed_refs += 1;
                }
            }
        }
    }
    let errors = diagnostics
        .iter()
        .filter(|d| d.severity == Severity::Error)
        .count();
    let warnings = diagnostics
        .iter()
        .filter(|d| d.severity == Severity::Warning)
        .count();
    let index = AckIndex::build(project);
    let pending_acks = index
        .entries()
        .iter()
        .filter(|entry| in_scope(&entry.file))
        .filter(|entry| entry.status != crate::operations::ack::AckStatus::Ok)
        .count();
    json!({
        "ok": errors == 0,
        "files": files,
        "nodes": nodes_count,
        "typed_refs": typed_refs,
        "errors": errors,
        "warnings": warnings,
        "pending_acks": pending_acks,
    })
}
