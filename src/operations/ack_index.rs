//! Anti-rot acknowledgements: derived subtree hashes, the `_ack` obligation
//! rule and the status of every node. It only reads: `super::ack` writes them.
//!
//! There is no lockfile: everything lives in the node. A document node may
//! declare the reserved field `_ack`, holding the last subtree hash (`h2_`) the
//! node was read and accepted at. [`ack_nodes`](super::ack::ack_nodes) writes
//! it. `apply` never accepts a change: it only keeps the acknowledgements in
//! force of the nodes in which nothing changed but a name (see [`super::edit`]).
//!
//! ## Obligation rule
//!
//! A document node **requires** `_ack` when rot matters for it, that is when
//! (a) it is the target of at least one typed incoming reference from another
//! node, or (b) it has children (it is not a leaf), or (c) it is a root that
//! depends on something else: evidence in `_test`, a reference or a mention. In
//! any other node, the acknowledgement of its parent covers (c). The rest may
//! omit `_ack`. Profile nodes (`_type`, `_field`, `_check`)
//! never carry `_ack`.
//!
//! ## Status
//!
//! - `ok`: `_ack` equals the current `h2_`, or the node needs no `_ack` and has
//!   none.
//! - `stale`: `_ack` is present but differs from the current `h2_`.
//! - `missing`: the node requires `_ack` and does not declare it.
//!
//! A `stale` one can be `outdated`: it equals the `h2_` that the previous
//! version of the hash gives today, so nothing that it covered has changed.
//! `review ack --migrate` renews those.
//!
//! ## Mentions without a node
//!
//! `@someone` in a text may be a person or a typo, and only who writes knows. It
//! is a finding until an `_ack` that covers it accepts it, and `ack` refuses to
//! do so unless its caller names it as text. Nothing else is stored: `h2_` says
//! that the mention had no node, so creating one makes the `_ack` stale.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use serde::Serialize;

use crate::adapters::workspace::LoadedProject;
use crate::domain::evidence::Evidence;
use crate::domain::identity::{
    content_hashes, explicit_ack, explicit_nid, subtree_hashes_in, subtree_hashes_v1, Surroundings,
    RESERVED_ACK, UNRESOLVED_MARKER,
};
use crate::domain::model::{Node, Span, Value};

/// Stable diagnostic codes of the obligation.
pub const W_ACK_MISSING: &str = "W-ACK-MISSING";
pub const W_REF_STALE: &str = "W-REF-STALE";
/// Acknowledgements written with the previous version of the hash.
pub const W_ACK_VERSION: &str = "W-ACK-VERSION";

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
    #[serde(rename = "type")]
    pub kind: String,
    pub file: String,
    pub nid: String,
    pub subtree_hash: String,
    pub ack: Option<String>,
    pub needs_ack: bool,
    pub status: AckStatus,
    /// Its `_ack` is stale only because the hash has another version now.
    #[serde(skip)]
    pub outdated: bool,
    pub incoming: Vec<IncomingRef>,
    /// Number of direct children (one of the reasons to require `_ack`).
    pub children: usize,
    /// What it and its descendants point to outside of them, with its state.
    #[serde(skip)]
    pub points_to: BTreeMap<String, String>,
    /// IDs that its own texts mention, are not nodes, and no `_ack` accepts.
    pub unresolved: Vec<String>,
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
    /// Nodes that it points to and whose change made it stale, when it is known.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub changed: Vec<String>,
    /// `move` when it is stale only because of where nodes are now: nobody
    /// changed what they say.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cause: Option<&'static str>,
}

/// Project-wide acknowledgement index: derived subtree hashes plus the
/// obligation and status of every document node.
#[derive(Clone, Debug)]
pub struct AckIndex {
    entries: Vec<AckEntry>,
    by_id: BTreeMap<String, usize>,
    by_nid: HashMap<String, usize>,
    parents: Vec<Option<usize>>,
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

/// What the nodes of a project see of each other.
struct Links<'a> {
    project: &'a LoadedProject,
    /// First node with each ID: its parent and its `_nid` with its content.
    known: HashMap<&'a str, (Option<&'a str>, String, String)>,
}

impl<'a> Links<'a> {
    fn new(project: &'a LoadedProject) -> Self {
        let mut known = HashMap::new();
        for root in project.roots() {
            let mut nodes = Vec::new();
            root.walk(&mut nodes);
            let mut parents: HashMap<*const Node, &str> = HashMap::new();
            for node in &nodes {
                parents.extend(node.children.iter().map(|child| (child as *const Node, node.id.as_str())));
            }
            for (node, content) in nodes.into_iter().zip(content_hashes(root)) {
                let nid = explicit_nid(node).unwrap_or(UNRESOLVED_MARKER).to_string();
                let parent = parents.get(&(node as *const Node)).copied();
                known.entry(node.id.as_str()).or_insert((parent, nid, content));
            }
        }
        Self { project, known }
    }

    /// Whether `id` is `above` or is somewhere below it.
    fn is_under(&self, id: &str, above: &str) -> bool {
        let mut current = Some(id);
        // An invalid project may repeat an ID and close a circle.
        for _ in 0..=self.known.len() {
            match current {
                Some(found) if found == above => return true,
                Some(found) => current = self.known.get(found).and_then(|(parent, ..)| *parent),
                None => break,
            }
        }
        false
    }

    fn mentioned(&self, node: &'a Node) -> BTreeSet<&'a str> {
        node.fields.iter().flat_map(|field| self.project.mentions(node, field)).collect()
    }

    /// Everything outside of its branch that a node points to.
    fn points_to(&self, node: &'a Node) -> BTreeMap<&'a str, String> {
        let refs = node.fields.iter().filter_map(|field| match &field.value {
            Value::Ref { id, .. } => Some(id.as_str()),
            _ => None,
        });
        refs.chain(self.mentioned(node))
            .filter(|id| !self.is_under(id, &node.id) && !self.is_under(&node.id, id))
            .map(|id| (id, self.target(node, id).unwrap_or_else(|| UNRESOLVED_MARKER.to_string())))
            .collect()
    }
}

impl Surroundings for Links<'_> {
    fn target(&self, from: &Node, id: &str) -> Option<String> {
        let (_, nid, content) = self.known.get(id)?;
        if self.is_under(id, &from.id) || self.is_under(&from.id, id) {
            return Some(nid.clone());
        }
        Some(format!("{nid}:{content}"))
    }

    fn mentions(&self, node: &Node) -> Vec<Option<String>> {
        let ids: BTreeSet<&str> =
            node.fields.iter().flat_map(|field| self.project.mentions(node, field)).collect();
        ids.into_iter().map(|id| self.target(node, id)).collect()
    }

    fn tests(&self, node: &Node) -> Vec<Evidence> {
        self.project.evidence(node)
    }
}

impl AckIndex {
    /// Build the index over an already loaded project. Derived hashes are
    /// computed in one bottom-up pass per logical tree, so the cost is linear in the
    /// number of nodes.
    pub fn build(project: &LoadedProject) -> Self {
        let nodes = project.all_nodes();
        let links = Links::new(project);
        let incoming = incoming_by_target(&nodes);

        let mut hashes: Vec<String> = Vec::with_capacity(nodes.len());
        // Position of the parent of each node, which comes before it.
        let mut parents: Vec<Option<usize>> = Vec::with_capacity(nodes.len());
        for root in project.roots() {
            if project.exported.is_none() {
                hashes.extend(subtree_hashes_in(root, &links));
            }
            let mut pending = vec![(root, None)];
            while let Some((node, parent)) = pending.pop() {
                let position = parents.len();
                parents.push(parent);
                pending.extend(node.children.iter().rev().map(|child| (child, Some(position))));
            }
        }
        if let Some(exported) = &project.exported {
            hashes.extend(nodes.iter().map(|node| {
                exported.nodes.get(&node.id).map(|found| found.subtree_hash.clone()).unwrap_or_default()
            }));
        }
        let mut points_to: Vec<BTreeMap<String, String>> = Vec::with_capacity(nodes.len());
        for (position, node) in nodes.iter().enumerate() {
            let own = links.points_to(node);
            let mut above = parents[position];
            while let Some(index) = above {
                for (id, state) in &own {
                    if !links.is_under(id, &nodes[index].id) {
                        points_to[index].insert(id.to_string(), state.clone());
                    }
                }
                above = parents[index];
            }
            points_to.push(own.into_iter().map(|(id, state)| (id.to_string(), state)).collect());
        }

        let mut entries: Vec<AckEntry> = Vec::with_capacity(nodes.len());
        let mut by_id: BTreeMap<String, usize> = BTreeMap::new();
        for (position, node) in nodes.iter().enumerate() {
            let subtree_hash = hashes.get(position).cloned().unwrap_or_default();
            let incoming_refs = incoming.get(node.id.as_str()).cloned().unwrap_or_default();
            let depends = !points_to[position].is_empty() || !project.evidence(node).is_empty();
            let required = parents[position].is_none() && depends || needs_ack(node, incoming_refs.len());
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
                outdated: project
                    .exported
                    .as_ref()
                    .and_then(|exported| exported.nodes.get(&node.id))
                    .is_some_and(|found| found.outdated),
                incoming: incoming_refs,
                children: node.children.len(),
                points_to: std::mem::take(&mut points_to[position]),
                unresolved: Vec::new(),
                node_span,
                ack_span,
            };
            // First definition of an ID wins, exactly like validation lookups.
            by_id.entry(entry.id.clone()).or_insert(position);
            entries.push(entry);
        }

        // The previous version is only computed where it can explain something.
        let mut start = 0;
        for root in project.roots() {
            let mut size = 0;
            let mut pending = vec![root];
            while let Some(node) = pending.pop() {
                size += 1;
                pending.extend(&node.children);
            }
            let own = &mut entries[start..start + size];
            if project.exported.is_none() && own.iter().any(|entry| entry.status == AckStatus::Stale) {
                for (entry, previous) in own.iter_mut().zip(subtree_hashes_v1(root, &links)) {
                    entry.outdated = entry.status == AckStatus::Stale && entry.ack.as_deref() == Some(previous.as_str());
                }
            }
            start += size;
        }

        // An `_ack` in force accepts the texts of its whole subtree.
        let mut accepted: Vec<bool> = Vec::with_capacity(nodes.len());
        for (position, node) in nodes.iter().enumerate() {
            let entry = &mut entries[position];
            let own = entry.ack.is_some() && entry.status == AckStatus::Ok;
            accepted.push(own || parents[position].is_some_and(|parent| accepted[parent]));
            if !accepted[position] {
                let ids = links.mentioned(node).into_iter();
                entry.unresolved =
                    ids.filter(|id| !links.known.contains_key(id)).map(str::to_string).collect();
            }
        }

        let mut by_nid = HashMap::new();
        for (position, entry) in entries.iter().enumerate().filter(|(_, entry)| !entry.nid.is_empty()) {
            by_nid.entry(entry.nid.clone()).or_insert(position);
        }
        Self { entries, by_id, by_nid, parents }
    }

    /// All entries in project pre-order (file order, then document order).
    pub fn entries(&self) -> &[AckEntry] {
        &self.entries
    }

    /// Entry of the first node declaring `id`.
    pub fn entry(&self, id: &str) -> Option<&AckEntry> {
        self.by_id.get(id).map(|index| &self.entries[*index])
    }

    /// Entry of a node by its identity, which a rename does not change.
    pub fn entry_by_nid(&self, nid: &str) -> Option<&AckEntry> {
        self.by_nid.get(nid).map(|index| &self.entries[*index])
    }

    /// Identities of the nodes above `nid`, from the closest one.
    pub fn above(&self, nid: &str) -> Vec<&str> {
        let mut out = Vec::new();
        let mut current = self.by_nid.get(nid).and_then(|index| self.parents[*index]);
        while let Some(index) = current {
            out.push(self.entries[index].nid.as_str());
            current = self.parents[index];
        }
        out
    }

    /// Mentions without a node that acknowledging `id` would accept.
    pub fn unresolved_under(&self, id: &str) -> BTreeSet<&str> {
        let Some(top) = self.by_id.get(id) else {
            return BTreeSet::new();
        };
        let mut inside = vec![false; self.entries.len()];
        inside[*top] = true;
        let mut out = BTreeSet::new();
        for (position, entry) in self.entries.iter().enumerate().skip(*top) {
            inside[position] |= self.parents[position].is_some_and(|parent| inside[parent]);
            if inside[position] {
                out.extend(entry.unresolved.iter().map(String::as_str));
            }
        }
        out
    }

    /// Whether the node was already in this state before a change.
    fn was(&self, before: &AckIndex, nid: &str, status: AckStatus) -> bool {
        before.entry_by_nid(nid).is_some_and(|entry| entry.status == status && !entry.outdated)
    }

    /// Entries that lack a required `_ack` and did not lack it `before`.
    pub fn missing_since(&self, before: &AckIndex) -> Vec<AckPreview> {
        let mut out = self.missing();
        out.retain(|preview| !self.was(before, &preview.nid, AckStatus::Missing));
        out
    }

    /// Entries that are stale and were not `before`, with what changed since
    /// then among what they point to.
    pub fn stale_since(&self, before: &AckIndex) -> Vec<AckPreview> {
        let mut out = self.stale();
        out.retain(|preview| {
            let outdated = self.entry_by_nid(&preview.nid).is_some_and(|entry| entry.outdated);
            !outdated && !self.was(before, &preview.nid, AckStatus::Stale)
        });
        for preview in &mut out {
            if let (Some(now), Some(then)) = (self.entry(&preview.id), before.entry(&preview.id)) {
                let changed = now.points_to.iter().filter(|(id, state)| {
                    then.points_to.get(*id).is_some_and(|previous| previous != *state)
                });
                preview.changed = changed.map(|(id, _)| id.clone()).collect();
            }
        }
        out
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
                changed: Vec::new(),
                cause: None,
            })
            .collect();
        out.sort_by(|a, b| (a.id.as_str(), a.file.as_str()).cmp(&(b.id.as_str(), b.file.as_str())));
        out
    }
}

/// Human-readable suggestion appended to acknowledgement diagnostics.
pub fn ack_hint(id: &str) -> String {
    format!("review required; inspect with `dall review explain {id}` and read `dall context {id}`")
}
