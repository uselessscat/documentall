//! Read-only, deterministic queries over a loaded documentall project.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use serde::Serialize;
use serde_json::{json, Value as JsonValue};

use crate::adapters::workspace::LoadedProject;
use crate::domain::identity::{
    explicit_flag, explicit_nid, is_reserved_field, node_hash, normalize_newlines,
};
use crate::domain::model::{Diagnostic, Field, Node, Severity, Value};
use crate::operations::ack_index::{AckIndex, AckStatus};
use crate::operations::validate::{check_gaps, sort_diagnostics};

pub use crate::adapters::workspace::project_revision;

fn not_found(id: &str) -> Vec<Diagnostic> {
    vec![
        Diagnostic::error("E-NOT-FOUND", format!("Node '{id}' does not exist"), "")
            .on_node(id.to_string()),
    ]
}

pub fn display_value(value: &Value) -> String {
    match value {
        Value::Prose { value } => normalize_newlines(value),
        other => other.as_display(),
    }
}

/// A value as reads give it and `apply` takes it.
pub fn written_value(value: &Value) -> Value {
    match value {
        Value::Prose { value } => Value::Prose { value: normalize_newlines(value) },
        other => other.clone(),
    }
}

fn field_json(field: &Field, exported: bool) -> JsonValue {
    let mut out = json!({
        "field": field.key,
        "value": written_value(&field.value),
        "span": { "start": field.span.start, "end": field.span.end },
    });
    // An export does not say it, and there is no file to look it up in.
    if !exported {
        out["value_span"] = json!({ "start": field.value_span.start, "end": field.value_span.end });
    }
    out
}

pub fn node_json(project: &LoadedProject, node: &Node) -> JsonValue {
    let parent = project.parent_of(&node.id).map(|p| p.id.clone());
    let external = parent.is_some() && project.files.iter().flat_map(|file| file.roots()).any(|root| root.id == node.id);
    let children: Vec<&str> = node.children.iter().map(|c| c.id.as_str()).collect();
    let fields: Vec<JsonValue> = node
        .fields
        .iter()
        .filter(|field| !is_reserved_field(&field.key))
        .map(|field| field_json(field, project.exported.is_some()))
        .collect();
    let nid = explicit_nid(node).unwrap_or("").to_string();
    let index = AckIndex::build(project);
    let entry = index.entry(&node.id);
    json!({
        "node": {
            "id": node.id,
            "type": node.kind,
            "nid": nid,
            "hash": node_hash(node),
            "subtree_hash": entry.map(|entry| entry.subtree_hash.clone()),
            "ack": entry.and_then(|entry| entry.ack.clone()),
            "ack_status": entry.map(|entry| entry.status.label()),
            "needs_ack": entry.map(|entry| entry.needs_ack).unwrap_or(false),
            "flag": explicit_flag(node),
            "tests": project.evidence(node),
            "file": node.file,
            "span": { "start": node.span.start, "end": node.span.end },
            "parent": parent,
            "external": external,
            "children": children,
            "fields": fields,
        }
    })
}

pub fn get_node(project: &LoadedProject, id: &str) -> Result<JsonValue, Vec<Diagnostic>> {
    project.find_node(id).map(|node| node_json(project, node)).ok_or_else(|| not_found(id))
}

pub fn refs_for(project: &LoadedProject, id: &str) -> Result<JsonValue, Vec<Diagnostic>> {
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
            if project.mentions(candidate, field).contains(&id) {
                mention_set.insert((candidate.id.clone(), field.key.clone(), id.to_string()));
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

    let index = AckIndex::build(project);
    let entry = index.entry(id);

    Ok(json!({
        "hash": node_hash(node),
        "subtree_hash": entry.map(|entry| entry.subtree_hash.clone()),
        "ack": entry.and_then(|entry| entry.ack.clone()),
        "ack_status": entry.map(|entry| entry.status.label()),
        "needs_ack": entry.map(|entry| entry.needs_ack).unwrap_or(false),
        "outgoing": outgoing,
        "incoming": incoming,
        "inverses": incoming,
        "mentions": mentions,
    }))
}

/// A node that a change to another one may affect, and how it depends on it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Dependent {
    pub id: String,
    #[serde(rename = "type")]
    pub kind: String,
    pub distance: usize,
    pub via_field: String,
    pub via_role: Option<String>,
    /// The last step of the way is only a mention in a text.
    pub mention: bool,
}

/// How a node depends on another one. In this order, the first is the one told:
/// a reference says more than a mention.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
struct Link<'a> {
    mention: bool,
    field: &'a str,
    role: Option<&'a str>,
}

/// Everything that depends on a node, nearest first, by references and by
/// mentions alike.
pub fn impact_of(project: &LoadedProject, id: &str) -> Result<Vec<Dependent>, Vec<Diagnostic>> {
    if project.find_node(id).is_none() {
        return Err(not_found(id));
    }

    // Who points to each node, and how.
    let mut incoming: HashMap<&str, BTreeMap<&str, Link>> = HashMap::new();
    for node in project.all_nodes() {
        for field in &node.fields {
            let mut points = |target, mention, role| {
                let link = Link { mention, field: &field.key, role };
                let known = incoming.entry(target).or_default().entry(node.id.as_str()).or_insert(link);
                *known = link.min(*known);
            };
            if let Value::Ref { id: target, role } = &field.value {
                points(target.as_str(), false, role.as_deref());
            }
            for target in project.mentions(node, field) {
                points(target, true, None);
            }
        }
    }

    let mut dependents: Vec<Dependent> = Vec::new();
    let mut seen: BTreeSet<&str> = BTreeSet::from([id]);
    let mut current: Vec<&str> = vec![id];
    while !current.is_empty() {
        let distance = dependents.last().map_or(1, |found| found.distance + 1);
        let mut next: BTreeMap<&str, Link> = BTreeMap::new();
        for (source, link) in current.iter().filter_map(|target| incoming.get(target)).flatten() {
            if !seen.contains(source) {
                let known = next.entry(source).or_insert(*link);
                *known = (*link).min(*known);
            }
        }
        for (source, link) in &next {
            dependents.push(Dependent {
                id: source.to_string(),
                kind: project.find_node(source).map(|node| node.kind.clone()).unwrap_or_default(),
                distance,
                via_field: link.field.to_string(),
                via_role: link.role.map(str::to_string),
                mention: link.mention,
            });
        }
        seen.extend(next.keys());
        current = next.into_keys().collect();
    }
    Ok(dependents)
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

/// `diagnostics` are those of the whole project, already computed.
pub fn context_for(
    project: &LoadedProject,
    diagnostics: &[Diagnostic],
    id: &str,
    max_bytes: Option<usize>,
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
        "id: {}\ntype: {}\nnid: {}\nhash: {}\nsubtree_hash: {}\nack: {}\nack_status: {}\nneeds_ack: {}\nfile: {}\nspan: {}..{}\n",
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

    // What it points to is part of what an `_ack` accepts too.
    let target_summary = |id: &str| match project.find_node(id) {
        Some(target) => match index.entry(id).map(|entry| entry.status) {
            Some(AckStatus::Ok) | None => format!(": {}", node_summary(target)),
            Some(status) => format!(" [{}]: {}", status.label(), node_summary(target)),
        },
        None => ": not a node".to_string(),
    };

    // Outgoing typed references.
    for field in &node.fields {
        if let Value::Ref { id: target, role } = &field.value {
            let role_text = role
                .as_deref()
                .map(|r| format!(" as {r}"))
                .unwrap_or_default();
            items.push(ContextItem {
                label: format!("outgoing {} -> @{}", field.key, target),
                text: format!("out {}: @{}{}{}\n", field.key, target, role_text, target_summary(target)),
            });
        }
    }
    let mentioned: BTreeSet<&str> =
        node.fields.iter().flat_map(|field| project.mentions(node, field)).collect();
    for target in mentioned {
        items.push(ContextItem {
            label: format!("mention @{target}"),
            text: format!("mention @{target}{}\n", target_summary(target)),
        });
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

    // Checks and other diagnostics for the node and its direct children.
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

    let total: usize = identity_item.text.len() + items.iter().map(|item| item.text.len()).sum::<usize>();
    // What does not fit is named too, and those names also cost.
    let names = if total <= limit { 0 } else { limit / 4 };
    let mut text = String::new();
    let mut omitted: Vec<String> = Vec::new();
    let (mut listed, mut unlisted) = (0, 0);
    let identity_fits = identity_item.text.len() <= limit - names;
    for (index, item) in std::iter::once(identity_item).chain(items).enumerate() {
        // Without its identity, the rest says nothing.
        if (index == 0 || identity_fits) && text.len() + item.text.len() <= limit - names {
            text.push_str(&item.text);
        } else if unlisted == 0 && listed + item.label.len() + 2 <= names {
            listed += item.label.len() + 2;
            omitted.push(item.label);
        } else {
            unlisted += 1;
        }
    }
    if unlisted > 0 {
        omitted.push(format!("{unlisted} more"));
    }
    ContextResult {
        id: node.id.clone(),
        bytes: text.len(),
        text,
        max_bytes,
        incomplete: !omitted.is_empty(),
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

/// The data payload of `trace`.
pub fn gaps_json(gaps: &[Diagnostic]) -> JsonValue {
    json!({ "gaps": gaps.iter().map(gap_json).collect::<Vec<_>>() })
}

/// Why each check that fails does, in the order of the documents.
pub fn trace_gap_diagnostics(project: &LoadedProject) -> Vec<Diagnostic> {
    if let Some(exported) = &project.exported {
        let is_gap = |found: &&Diagnostic| {
            found.node.as_ref().is_some_and(|node| exported.gaps.contains(&(node.clone(), found.message.clone())))
        };
        return exported.diagnostics.iter().filter(is_gap).cloned().collect();
    }
    let mut found: Vec<Diagnostic> = check_gaps(project).into_iter().map(|gap| gap.diagnostic).collect();
    sort_diagnostics(&mut found);
    // The same evidence can answer several checks.
    found.dedup();
    found
}

pub fn trace_gaps(project: &LoadedProject) -> JsonValue {
    gaps_json(&trace_gap_diagnostics(project))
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
        .filter(|entry| entry.status != AckStatus::Ok)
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
