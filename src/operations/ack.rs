//! Anti-rot acknowledgements: derived subtree hashes, the `_ack` obligation
//! rule, per-node acknowledgement status and the `ack` write operation.
//!
//! There is no lockfile: everything lives in the node. A document node may
//! declare the reserved field `_ack`, holding the last subtree hash (`h2_`) the
//! node was read and accepted at. `apply` never writes `_ack`; only this module
//! does, through [`ack_nodes`].
//!
//! ## Obligation rule
//!
//! A document node **requires** `_ack` when rot matters for it, that is when
//! (a) it is the target of at least one typed incoming reference from another
//! node, or (b) it has children (it is not a leaf). Leaf nodes without incoming
//! references may omit `_ack`. Profile nodes (`_type`, `_field`, `_coverage`)
//! never carry `_ack`. A root that links tests requires it as well; in any
//! other node that links them, the acknowledgement of its parent covers it.
//!
//! ## Status
//!
//! - `ok`: `_ack` equals the current `h2_`, or the node needs no `_ack` and has
//!   none.
//! - `stale`: `_ack` is present but differs from the current `h2_`.
//! - `missing`: the node requires `_ack` and does not declare it.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::Path;

use serde::Serialize;

use crate::adapters::workspace::{load_project, LoadedFile, LoadedProject};
use crate::domain::format::serialize_file;
use crate::domain::identity::{explicit_ack, explicit_nid, set_ack, subtree_hashes_with_tests, RESERVED_ACK};
use crate::domain::model::{Diagnostic, Node, ParsedFile, Severity, Span, Value};
use crate::operations::change::{revision_conflict, PlannedChange, PlannedFile};
use crate::operations::query::project_revision;
use crate::operations::validate::validate_project;

/// Stable diagnostic codes of the anti-rot layer.
pub const E_ACK_INVALID: &str = "E-ACK-INVALID";
pub const W_ACK_MISSING: &str = "W-ACK-MISSING";
pub const W_REF_STALE: &str = "W-REF-STALE";
pub const E_ACK_HASH_MISMATCH: &str = "E-ACK-HASH-MISMATCH";
pub const E_ACK_LIMIT: &str = "E-ACK-LIMIT";
pub const E_ACK_PROFILE: &str = "E-ACK-PROFILE";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum AckStatus {
    Ok,
    Stale,
    Missing,
}

impl AckStatus {
    pub fn label(self) -> &'static str {
        match self {
            AckStatus::Ok => "ok",
            AckStatus::Stale => "stale",
            AckStatus::Missing => "missing",
        }
    }
}

/// One typed reference pointing at a node, used to explain staleness.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct IncomingRef {
    pub from: String,
    pub field: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub role: Option<String>,
}

/// Acknowledgement state of a single document node.
#[derive(Clone, Debug, Serialize)]
pub struct AckEntry {
    pub id: String,
    pub kind: String,
    pub file: String,
    pub nid: String,
    pub subtree_hash: String,
    pub ack: Option<String>,
    pub needs_ack: bool,
    pub status: AckStatus,
    pub incoming: Vec<IncomingRef>,
    /// Number of direct children (one of the two reasons to require `_ack`).
    pub children: usize,
    #[serde(skip)]
    pub node_span: Span,
    #[serde(skip)]
    pub ack_span: Option<Span>,
}

/// Serialized pending acknowledgement, used by `apply` previews.
#[derive(Clone, Debug, Serialize)]
pub struct AckPreview {
    pub id: String,
    pub nid: String,
    pub file: String,
    pub subtree_hash: String,
    pub ack: Option<String>,
    pub needs_ack: bool,
    pub incoming: Vec<IncomingRef>,
}

/// Project-wide acknowledgement index: derived subtree hashes plus the
/// obligation and status of every document node.
#[derive(Clone, Debug)]
pub struct AckIndex {
    entries: Vec<AckEntry>,
    by_id: BTreeMap<String, usize>,
}

/// A document node requires `_ack` when rot matters for it: it is the target of
/// at least one typed incoming reference (from another node) or it has
/// children. Leaf nodes without incoming references may omit it.
pub fn needs_ack(node: &Node, incoming_refs: usize) -> bool {
    !node.children.is_empty() || incoming_refs > 0
}

fn incoming_by_target<'a>(nodes: &[&'a Node]) -> HashMap<&'a str, Vec<IncomingRef>> {
    let mut incoming: HashMap<&str, Vec<IncomingRef>> = HashMap::new();
    for node in nodes {
        for field in &node.fields {
            let Value::Ref { id: target, role } = &field.value else {
                continue;
            };
            // Self references do not make a node depend on itself.
            if target == &node.id {
                continue;
            }
            incoming
                .entry(target.as_str())
                .or_default()
                .push(IncomingRef {
                    from: node.id.clone(),
                    field: field.key.clone(),
                    role: role.clone(),
                });
        }
    }
    for refs in incoming.values_mut() {
        refs.sort_by(|a, b| {
            (a.from.as_str(), a.field.as_str(), a.role.as_deref()).cmp(&(
                b.from.as_str(),
                b.field.as_str(),
                b.role.as_deref(),
            ))
        });
    }
    incoming
}

impl AckIndex {
    /// Build the index over an already loaded project. Derived hashes are
    /// computed in one bottom-up pass per file, so the cost is linear in the
    /// number of nodes.
    pub fn build(project: &LoadedProject) -> Self {
        let nodes = project.all_nodes();
        let mut nid_by_id: HashMap<&str, &str> = HashMap::new();
        for node in &nodes {
            if let Some(nid) = explicit_nid(node) {
                nid_by_id.entry(node.id.as_str()).or_insert(nid);
            }
        }
        let incoming = incoming_by_target(&nodes);

        let mut hashes: Vec<String> = Vec::with_capacity(nodes.len());
        let mut roots: HashSet<usize> = HashSet::new();
        for file in &project.files {
            let resolve = |id: &str| nid_by_id.get(id).copied();
            for root in file.roots() {
                roots.insert(hashes.len());
                hashes.extend(subtree_hashes_with_tests(root, &resolve, &|node| {
                    project.evidence(node)
                }));
            }
        }

        let mut entries: Vec<AckEntry> = Vec::with_capacity(nodes.len());
        let mut by_id: BTreeMap<String, usize> = BTreeMap::new();
        for (position, node) in nodes.iter().enumerate() {
            let subtree_hash = hashes.get(position).cloned().unwrap_or_default();
            let incoming_refs = incoming.get(node.id.as_str()).cloned().unwrap_or_default();
            let links_tests = roots.contains(&position) && !project.evidence(node).is_empty();
            let required = links_tests || needs_ack(node, incoming_refs.len());
            let ack = explicit_ack(node).map(str::to_string);
            let status = match &ack {
                Some(value) if *value == subtree_hash => AckStatus::Ok,
                Some(_) => AckStatus::Stale,
                None if required => AckStatus::Missing,
                None => AckStatus::Ok,
            };
            let ack_span = node
                .fields
                .iter()
                .find(|field| field.key == RESERVED_ACK)
                .map(|field| field.span);
            let node_span = if node.header_span.end > node.header_span.start {
                node.header_span
            } else {
                node.span
            };
            let entry = AckEntry {
                id: node.id.clone(),
                kind: node.kind.clone(),
                file: node.file.clone(),
                nid: explicit_nid(node).unwrap_or("").to_string(),
                subtree_hash,
                ack,
                needs_ack: required,
                status,
                incoming: incoming_refs,
                children: node.children.len(),
                node_span,
                ack_span,
            };
            // First definition of an ID wins, exactly like validation lookups.
            by_id.entry(entry.id.clone()).or_insert(position);
            entries.push(entry);
        }

        Self { entries, by_id }
    }

    /// All entries in project pre-order (file order, then document order).
    pub fn entries(&self) -> &[AckEntry] {
        &self.entries
    }

    /// Entry of the first node declaring `id`.
    pub fn entry(&self, id: &str) -> Option<&AckEntry> {
        self.by_id.get(id).map(|index| &self.entries[*index])
    }

    /// Entries whose `_ack` no longer matches the current subtree hash.
    pub fn stale(&self) -> Vec<AckPreview> {
        self.previews(AckStatus::Stale)
    }

    /// Entries that require an `_ack` and do not declare one.
    pub fn missing(&self) -> Vec<AckPreview> {
        self.previews(AckStatus::Missing)
    }

    fn previews(&self, status: AckStatus) -> Vec<AckPreview> {
        let mut out: Vec<AckPreview> = self
            .entries
            .iter()
            .filter(|entry| entry.status == status)
            .map(|entry| AckPreview {
                id: entry.id.clone(),
                nid: entry.nid.clone(),
                file: entry.file.clone(),
                subtree_hash: entry.subtree_hash.clone(),
                ack: entry.ack.clone(),
                needs_ack: entry.needs_ack,
                incoming: entry.incoming.clone(),
            })
            .collect();
        out.sort_by(|a, b| (a.id.as_str(), a.file.as_str()).cmp(&(b.id.as_str(), b.file.as_str())));
        out
    }
}

/// Human-readable suggestion appended to acknowledgement diagnostics.
pub fn ack_hint(id: &str, subtree_hash: &str) -> String {
    format!("run `dall context {id}` and then `dall ack {id} --at {subtree_hash}`")
}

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
/// before anything is written: a mismatch is `E-ACK-HASH-MISMATCH` and no file
/// is touched. The whole candidate project is validated before the atomic
/// write; an invalid candidate is never written. `write = false` previews the
/// canonical rewrite (diff plus changed files) without touching the project.
///
/// The operation only ever changes the reserved `_ack` field of the target
/// nodes; `_nid`, `_hash`, relationships and every other node stay untouched.
pub fn ack_nodes(
    root: &Path,
    targets: &[(String, String)],
    limit: u64,
    write: bool,
) -> Result<AckResult, Vec<Diagnostic>> {
    let (change, mut result) = prepare_ack(root, targets, limit, None)?;
    if write {
        change
            .persist(root)
            .map_err(|diagnostic| vec![diagnostic])?;
        result.dry_run = false;
    }
    Ok(result)
}

/// Verify the targets and compute the rewrite without writing: the exact files
/// it will persist and its public result, as a dry run.
pub fn prepare_ack(
    root: &Path,
    targets: &[(String, String)],
    limit: u64,
    expected_revision: Option<&str>,
) -> Result<(PlannedChange, AckResult), Vec<Diagnostic>> {
    let project = load_project(root, None)?;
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

    let base_diagnostics = validate_project(&project, None);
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
        acked.push(AckedNode {
            id: entry.id.clone(),
            nid: entry.nid.clone(),
            subtree_hash: entry.subtree_hash.clone(),
        });
    }

    // Materialize `_ack` on a copy of the project, then serialize canonically.
    let mut files: Vec<LoadedFile> = project.files.clone();
    let mut canonical: Vec<Option<String>> = vec![None; files.len()];
    for (position, file) in files.iter_mut().enumerate() {
        let mut touched = false;
        for (id, at) in targets {
            if let Some(node) = find_node_mut_in_file(file, id) {
                if explicit_ack(node) != Some(at.as_str()) {
                    set_ack(node, at);
                    touched = true;
                }
            }
        }
        if touched {
            let parsed = ParsedFile {
                imports: file.imports.clone(),
                root: file.root.clone(),
                extra_roots: file.extra_roots.clone(),
            };
            match serialize_file(&parsed) {
                Ok(text) => canonical[position] = Some(text),
                Err(message) => {
                    return Err(vec![ack_error(
                        "E-FMT",
                        format!("Could not serialize {}: {message}", file.path),
                        None,
                    )])
                }
            }
        }
    }

    let candidate_files: Vec<LoadedFile> = project
        .files
        .iter()
        .zip(files.iter())
        .enumerate()
        .map(|(position, (original, updated))| LoadedFile {
            path: updated.path.clone(),
            bytes: canonical[position]
                .clone()
                .unwrap_or_else(|| original.bytes.clone()),
            imports: updated.imports.clone(),
            root: updated.root.clone(),
            extra_roots: updated.extra_roots.clone(),
        })
        .collect();
    let candidate = project.with_files(candidate_files);
    let diagnostics = validate_project(&candidate, None);
    if diagnostics
        .iter()
        .any(|diagnostic| diagnostic.severity == Severity::Error)
    {
        return Err(diagnostics);
    }

    let files = project
        .files
        .into_iter()
        .zip(canonical)
        .filter_map(|(original, text)| {
            Some(PlannedFile {
                path: original.path,
                before: Some(original.bytes),
                after: Some(text?),
            })
        })
        .collect();
    let change = PlannedChange::new(revision, files);
    let result = AckResult {
        acked,
        changed_files: change.changed_files(),
        diff: change.diff(),
        dry_run: true,
        limit,
    };
    Ok((change, result))
}
