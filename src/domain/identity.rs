//! Explicit node identity (`_nid`), local semantic content hash (`_hash`) and
//! the derived subtree hash (`h2_`) behind the `_ack` anti-rot acknowledgement.
//!
//! Identity is 128-bit and explicit in every document node:
//!
//! - `_nid`: `n_` followed by 32 lowercase hexadecimal digits. It is immutable,
//!   generated with the OS CSPRNG (`getrandom`) when a node is created and never
//!   derived from the visible node ID.
//! - `_hash`: `h1_` followed by 32 lowercase hexadecimal digits: the first 128
//!   bits of SHA-256 over the versioned preimage below.
//!
//! ## Hash preimage (`documentall:hash:v2`)
//!
//! ```text
//! b"documentall:hash:v2\0"
//! b"kind:" kind_bytes b"\0"
//! b"id:" id_bytes b"\0"
//! b"fields:" decimal(field_count) b"\0"
//! for each distinct field key in lexicographic byte order:
//!     b"f:" key_bytes b"\0"
//!     decimal(value_count) b"\0"
//!     for each value of that key in file order:
//!         tag (b"s" | b"b" | b"p") decimal(value_len) b":" value_bytes b"\0"
//! ```
//!
//! Only `kind`, the visible `ID` and non-relational fields participate:
//! reserved fields (any key starting with `_`), `Value::Ref` values and child
//! nodes are excluded on purpose (references are guarded by the derived subtree
//! hash below). The field count is the number of non-reserved keys with at
//! least one non-reference value. `s` is the exact string bytes, `b` the exact
//! bare scalar bytes and `p` the prose after [`normalize_prose`] (CRLF/CR → LF
//! and all whitespace runs collapsed to single spaces with surrounding
//! whitespace trimmed). Field order in the source is editorial; values repeated
//! for the same key keep their file order.
//!
//! ## Derived subtree hash (`documentall:subtree:v2`)
//!
//! `_hash` is local: it cannot see children or references, so it cannot detect
//! rot in what a node *depends on*. The engine therefore derives a second hash,
//! `h2_` + 32 lowercase hexadecimal digits (first 128 bits of SHA-256), that is
//! **never materialized in `.dall`**: it is computed on demand over a validated
//! project, after children and reference targets are resolved.
//!
//! ```text
//! b"documentall:subtree:v2\0"
//! b"h1:" h1_bytes b"\0"                 # the node's own local hash (kind, ID, own fields)
//! b"children:" decimal(child_count) b"\0"
//! for each child in document order:
//!     b"c:" child_nid b"\0" child_h2 b"\0"
//! b"refs:" decimal(ref_count) b"\0"
//! for each outgoing typed reference, ordered by (field key, occurrence):
//!     b"r:" field_key b"\0" role_or_empty b"\0" target b"\0"
//! # only when its texts mention an ID:
//! b"mentions:" decimal(mention_count) b"\0"
//! for each mentioned ID, sorted and once:
//!     b"m:" target b"\0"
//! # only when the node has `_test`:
//! b"tests:" decimal(test_count) b"\0"
//! for each `_test` in document order:
//!     b"t:" strategy b"\0" target b"\0" digest b"\0"  # digest of code or file, else empty
//!
//! target  := target_nid [ ":" target_content ] | "?"   # "?": it is not a node
//!
//! # content of a node, for whoever points to it
//! b"documentall:content:v1\0" kind_and_fields_as_in_h1_without_the_id
//! b"children:" decimal(child_count) b"\0"
//! for each child in document order:
//!     b"c:" child_nid b"\0" child_content b"\0"
//! ```
//!
//! The content of a target is its texts and those of its children. It leaves out
//! its own references and evidence, so a change is noticed one hop away: whoever
//! points to the node reviews it, and only if that review changes something do
//! others have to look. That also keeps the computation finite when documents
//! point to each other. A target in the same branch, above or below, contributes
//! only its `_nid`: the acknowledgement of the upper one already covers both.
//!
//! Properties that follow from the preimage:
//!
//! - Adding, removing or reordering children changes the parent's `h2_`
//!   (children are hashed in document order, with their `_nid` and their own
//!   `h2_`, so moving a child changes the `h2_` of both parents).
//! - Changing a child's content changes its `h2_` and therefore every ancestor's.
//! - Changing the content of a node changes the `h2_` of those that refer to it
//!   or mention it. Its visible ID does not count: `rename` does **not**
//!   invalidate a typed referrer, while a mention is text and does change.
//! - Pointing to another node (different `_nid`) or changing the role changes it.
//! - A mention that stops having a node, or starts to have one, changes it.
//! - Reference entries are ordered by field key and then by occurrence inside
//!   that key, so `fmt` (which sorts keys and keeps repeated values grouped)
//!   never changes a `h2_`.
//! - `_test` contributes the digest of the code or file it names: changing it makes
//!   stale the acknowledgement of the node that links it and of its ancestors.
//! - `_ack` is excluded from both `h1_` and `h2_`: acknowledging a node never
//!   changes any hash.
//! - `_flag` is excluded from both as well: flagging a node for review is not a
//!   content change and never invalidates an acknowledgement.
//! - A missing `_nid`, or a target that is not a node, contributes the literal
//!   placeholder `?`. For a typed reference such a project is invalid anyway; for a
//!   mention it means text, once it is acknowledged as such.
//! - The node's own `_nid` is not part of its `h2_` (identity is immutable and
//!   `_nid` is already excluded from `h1_`); a child's `_nid` *is* part of the
//!   parent's `h2_`.
//!
//! ## Previous version (`documentall:subtree:v1`)
//!
//! It is computed only to recognize an `_ack` written with it. The tag is
//! another, a target contributes only its `_nid` and mentions do not count.

use std::collections::BTreeMap;

use sha2::{Digest, Sha256};

use crate::domain::evidence::Evidence;
use crate::domain::model::{Field, Node, Span, Value};

enum HashedValue<'a> {
    String(&'a str),
    Bare(&'a str),
    Prose(&'a str),
}

pub const RESERVED_NID: &str = "_nid";
pub const RESERVED_HASH: &str = "_hash";
/// Reserved anti-rot acknowledgement: the last subtree hash (`h2_`) the node's
/// content and dependencies were read and accepted at.
pub const RESERVED_ACK: &str = "_ack";
/// Reserved review annotation (e.g. `suspicious`). It is review state, not
/// content: no hash covers it and only the `flag` operation writes it.
pub const RESERVED_FLAG: &str = "_flag";
/// Reserved, repeatable link to the evidence of a node: see [`super::evidence`].
/// Unlike the others it is content, written by whoever writes the document.
pub const RESERVED_TEST: &str = "_test";
/// Ordered containment slot in a physical document, resolved before hashing.
pub const RESERVED_CHILD: &str = "_child";
pub const RESERVED_FIELDS: &[&str] =
    &[RESERVED_NID, RESERVED_HASH, RESERVED_ACK, RESERVED_FLAG, RESERVED_TEST, RESERVED_CHILD];

/// Closed set of accepted `_flag` values.
pub const FLAG_VALUES: &[&str] = &["suspicious"];

pub const NID_PREFIX: &str = "n_";
pub const HASH_PREFIX: &str = "h1_";
pub const HASH_VERSION_TAG: &[u8] = b"documentall:hash:v2\0";

/// Prefix of the derived subtree hash (`h2_` + 32 lowercase hex digits).
pub const SUBTREE_PREFIX: &str = "h2_";
/// Versioned preimage tag of the derived subtree hash.
pub const SUBTREE_VERSION_TAG: &[u8] = b"documentall:subtree:v2\0";
/// Tag of the previous preimage, in which targets were only their `_nid`.
const SUBTREE_V1_TAG: &[u8] = b"documentall:subtree:v1\0";
/// Versioned preimage tag of the content that others point to.
const CONTENT_VERSION_TAG: &[u8] = b"documentall:content:v1\0";
/// Placeholder hashed for an `_nid` that is missing or a reference target that
/// cannot be resolved. Such a project is invalid; the placeholder only keeps
/// the computation total and panic-free.
pub const UNRESOLVED_MARKER: &str = "?";

pub fn is_reserved_field(key: &str) -> bool {
    key.starts_with('_')
}

pub fn is_valid_nid(value: &str) -> bool {
    let Some(rest) = value.strip_prefix(NID_PREFIX) else {
        return false;
    };
    is_lower_hex_32(rest)
}

pub fn is_valid_hash(value: &str) -> bool {
    let Some(rest) = value.strip_prefix(HASH_PREFIX) else {
        return false;
    };
    is_lower_hex_32(rest)
}

/// True for `h2_` + 32 lowercase hexadecimal digits (the derived subtree hash
/// and therefore the only accepted `_ack` value).
pub fn is_valid_subtree_hash(value: &str) -> bool {
    let Some(rest) = value.strip_prefix(SUBTREE_PREFIX) else {
        return false;
    };
    is_lower_hex_32(rest)
}

fn is_lower_hex_32(rest: &str) -> bool {
    rest.len() == 32
        && rest
            .bytes()
            .all(|b| b.is_ascii_digit() || matches!(b, b'a'..=b'f'))
}

/// Generate a fresh CSPRNG-backed identity: `n_` + 32 lowercase hex digits.
pub fn generate_nid() -> Result<String, String> {
    let mut bytes = [0u8; 16];
    getrandom::fill(&mut bytes).map_err(|err| format!("CSPRNG unavailable: {err}"))?;
    Ok(format!("{NID_PREFIX}{}", hex::encode(bytes)))
}

/// Text of a String or Bare reserved field, if present and usable.
fn scalar_text(field: &Field) -> Option<&str> {
    match &field.value {
        Value::String { value } | Value::Bare { value } => Some(value.as_str()),
        _ => None,
    }
}

pub fn explicit_nid(node: &Node) -> Option<&str> {
    node.fields
        .iter()
        .find(|field| field.key == RESERVED_NID)
        .and_then(scalar_text)
}

pub fn explicit_hash(node: &Node) -> Option<&str> {
    node.fields
        .iter()
        .find(|field| field.key == RESERVED_HASH)
        .and_then(scalar_text)
}

/// The materialized `_ack` value, if the node declares one.
pub fn explicit_ack(node: &Node) -> Option<&str> {
    node.fields
        .iter()
        .find(|field| field.key == RESERVED_ACK)
        .and_then(scalar_text)
}

/// The materialized `_flag` value, if the node declares one.
pub fn explicit_flag(node: &Node) -> Option<&str> {
    node.fields
        .iter()
        .find(|field| field.key == RESERVED_FLAG)
        .and_then(scalar_text)
}

pub fn is_valid_flag(value: &str) -> bool {
    FLAG_VALUES.contains(&value)
}

fn value_for_hash(field: &Field) -> Option<HashedValue<'_>> {
    if is_reserved_field(&field.key) {
        return None;
    }
    match &field.value {
        Value::String { value } => Some(HashedValue::String(value.as_str())),
        Value::Bare { value } => Some(HashedValue::Bare(value.as_str())),
        Value::Prose { value } => Some(HashedValue::Prose(value.as_str())),
        // References are intentionally excluded from the local semantic hash.
        Value::Ref { .. } => None,
    }
}

/// Local semantic hash (`h1_` + 32 lowercase hex digits) of a node.
pub fn node_hash(node: &Node) -> String {
    let mut hasher = Sha256::new();
    hasher.update(HASH_VERSION_TAG);
    hash_local(&mut hasher, node, true);
    format!("{HASH_PREFIX}{}", hex::encode(&hasher.finalize()[..16]))
}

/// What a node says, with its children and without its ID, references or
/// evidence, for `root` and every descendant in pre-order.
pub fn content_hashes(root: &Node) -> Vec<String> {
    let mut nodes = Vec::new();
    root.walk(&mut nodes);
    let mut out = vec![String::new(); nodes.len()];
    // Backwards, the children of a node are ready before it; those still
    // without a parent are the ones on top.
    let mut ready: Vec<usize> = Vec::new();
    for (position, node) in nodes.iter().enumerate().rev() {
        let mut hasher = Sha256::new();
        hasher.update(CONTENT_VERSION_TAG);
        hash_local(&mut hasher, node, false);
        hasher.update(format!("children:{}\0", node.children.len()));
        for child in &node.children {
            let content = ready.pop().map_or("", |index| out[index].as_str());
            hasher.update(format!("c:{}\0{content}\0", nid_or_marker(child)));
        }
        out[position] = hex::encode(&hasher.finalize()[..16]);
        ready.push(position);
    }
    out
}

fn hash_local(hasher: &mut Sha256, node: &Node, with_id: bool) {
    let mut by_key: BTreeMap<&str, Vec<(&str, Vec<u8>)>> = BTreeMap::new();
    for field in &node.fields {
        let Some(value) = value_for_hash(field) else {
            continue;
        };
        let (tag, bytes) = match value {
            HashedValue::String(text) => ("s", text.as_bytes().to_vec()),
            HashedValue::Bare(text) => ("b", text.as_bytes().to_vec()),
            HashedValue::Prose(text) => ("p", normalize_prose(text).into_bytes()),
        };
        by_key
            .entry(field.key.as_str())
            .or_default()
            .push((tag, bytes));
    }

    hasher.update(b"kind:");
    hasher.update(node.kind.as_bytes());
    hasher.update(b"\0");
    if with_id {
        hasher.update(b"id:");
        hasher.update(node.id.as_bytes());
        hasher.update(b"\0");
    }
    hasher.update(b"fields:");
    hasher.update(by_key.len().to_string().as_bytes());
    hasher.update(b"\0");
    for (key, values) in &by_key {
        hasher.update(b"f:");
        hasher.update(key.as_bytes());
        hasher.update(b"\0");
        hasher.update(values.len().to_string().as_bytes());
        hasher.update(b"\0");
        for (tag, bytes) in values {
            hasher.update(tag.as_bytes());
            hasher.update(bytes.len().to_string().as_bytes());
            hasher.update(b":");
            hasher.update(bytes);
            hasher.update(b"\0");
        }
    }
}

/// Outgoing typed references of a node in the canonical order used by the
/// subtree preimage: field key (lexicographic byte order) and then the
/// occurrence inside that key (file order). Reordering fields in the source
/// therefore never changes a subtree hash, which keeps `fmt` hash-neutral.
fn ordered_refs(node: &Node) -> Vec<(&str, Option<&str>, &str)> {
    let mut by_key: BTreeMap<&str, Vec<(Option<&str>, &str)>> = BTreeMap::new();
    for field in &node.fields {
        if let Value::Ref { id, role } = &field.value {
            by_key
                .entry(field.key.as_str())
                .or_default()
                .push((role.as_deref(), id.as_str()));
        }
    }
    let mut out = Vec::new();
    for (key, values) in by_key {
        for (role, target) in values {
            out.push((key, role, target));
        }
    }
    out
}

fn nid_or_marker(node: &Node) -> &str {
    explicit_nid(node).unwrap_or(UNRESOLVED_MARKER)
}

/// What the hash of a node needs to know of the rest of the project.
pub trait Surroundings {
    /// State of the target of a typed reference: its `_nid` and its content.
    /// `None` when it is not a node.
    fn target(&self, from: &Node, id: &str) -> Option<String>;
    /// State of every ID that its texts mention, sorted by ID.
    fn mentions(&self, _node: &Node) -> Vec<Option<String>> {
        Vec::new()
    }
    fn tests(&self, _node: &Node) -> Vec<Evidence> {
        Vec::new()
    }
    /// Tag of the preimage that is computed.
    fn version(&self) -> &'static [u8] {
        SUBTREE_VERSION_TAG
    }
}

/// What the previous preimage knew of the rest of the project.
struct V1<'s>(&'s dyn Surroundings);

impl Surroundings for V1<'_> {
    fn target(&self, from: &Node, id: &str) -> Option<String> {
        let target = self.0.target(from, id)?;
        Some(target.split(':').next().unwrap_or_default().to_string())
    }
    fn tests(&self, node: &Node) -> Vec<Evidence> {
        self.0.tests(node)
    }
    fn version(&self) -> &'static [u8] {
        SUBTREE_V1_TAG
    }
}

/// The hashes of [`subtree_hashes_in`] as the previous version wrote them.
pub fn subtree_hashes_v1(root: &Node, around: &dyn Surroundings) -> Vec<String> {
    subtree_hashes_in(root, &V1(around))
}

/// Only the identity of the targets.
struct ByNid<'f, 'a>(&'f dyn Fn(&str) -> Option<&'a str>);

impl Surroundings for ByNid<'_, '_> {
    fn target(&self, _from: &Node, id: &str) -> Option<String> {
        (self.0)(id).map(str::to_string)
    }
}

/// Hash one node against the already computed subtree hashes of its children.
fn hash_subtree(node: &Node, child_hashes: &[String], around: &dyn Surroundings) -> String {
    let mut hasher = Sha256::new();
    hasher.update(around.version());
    hasher.update(b"h1:");
    hasher.update(node_hash(node).as_bytes());
    hasher.update(b"\0");
    hasher.update(b"children:");
    hasher.update(node.children.len().to_string().as_bytes());
    hasher.update(b"\0");
    for (index, child) in node.children.iter().enumerate() {
        hasher.update(b"c:");
        hasher.update(nid_or_marker(child).as_bytes());
        hasher.update(b"\0");
        match child_hashes.get(index) {
            Some(hash) => hasher.update(hash.as_bytes()),
            None => hasher.update(UNRESOLVED_MARKER.as_bytes()),
        }
        hasher.update(b"\0");
    }
    let refs = ordered_refs(node);
    hasher.update(b"refs:");
    hasher.update(refs.len().to_string().as_bytes());
    hasher.update(b"\0");
    for (key, role, target) in refs {
        hasher.update(b"r:");
        hasher.update(key.as_bytes());
        hasher.update(b"\0");
        hasher.update(role.unwrap_or("").as_bytes());
        hasher.update(b"\0");
        hasher.update(around.target(node, target).as_deref().unwrap_or(UNRESOLVED_MARKER));
        hasher.update(b"\0");
    }
    let mentions = around.mentions(node);
    if !mentions.is_empty() {
        hasher.update(format!("mentions:{}\0", mentions.len()));
        for target in mentions {
            hasher.update(format!("m:{}\0", target.as_deref().unwrap_or(UNRESOLVED_MARKER)));
        }
    }
    let tests = around.tests(node);
    if !tests.is_empty() {
        hasher.update(b"tests:");
        hasher.update(tests.len().to_string().as_bytes());
        hasher.update(b"\0");
        for test in tests {
            hasher.update(b"t:");
            hasher.update(test.strategy.as_bytes());
            hasher.update(b"\0");
            hasher.update(test.target.as_bytes());
            hasher.update(b"\0");
            hasher.update(test.digest.as_deref().unwrap_or(UNRESOLVED_MARKER).as_bytes());
            hasher.update(b"\0");
        }
    }
    let digest = hasher.finalize();
    format!("{SUBTREE_PREFIX}{}", hex::encode(&digest[..16]))
}

struct SubtreeFrame<'n> {
    node: &'n Node,
    next: usize,
    index: usize,
    child_hashes: Vec<String>,
}

/// Derived subtree hashes (`h2_`) of `root` and every descendant, in the same
/// pre-order as [`Node::walk`]: entry `i` belongs to the `i`-th node of a
/// pre-order walk, so callers can zip the result with their own walk.
///
/// `nid_of` resolves a referenced node ID to its `_nid`; returning `None`
/// (unresolved reference) hashes the `?` placeholder instead of failing.
///
/// The traversal is iterative and bottom-up (post-order), so deep trees cannot
/// overflow the stack and every node is hashed exactly once.
pub fn subtree_hashes<'a, F>(root: &Node, nid_of: &F) -> Vec<String>
where
    F: Fn(&str) -> Option<&'a str>,
{
    subtree_hashes_in(root, &ByNid(nid_of))
}

/// [`subtree_hashes`] with everything that the rest of the project contributes.
pub fn subtree_hashes_in(root: &Node, around: &dyn Surroundings) -> Vec<String> {
    let mut out: Vec<String> = vec![String::new()];
    let mut next_index = 1usize;
    let mut stack: Vec<SubtreeFrame<'_>> = vec![SubtreeFrame {
        node: root,
        next: 0,
        index: 0,
        child_hashes: Vec::new(),
    }];
    while !stack.is_empty() {
        let top = stack.len() - 1;
        let node: &Node = stack[top].node;
        let next = stack[top].next;
        if next < node.children.len() {
            stack[top].next = next + 1;
            let child = &node.children[next];
            let index = next_index;
            next_index += 1;
            out.push(String::new());
            stack.push(SubtreeFrame {
                node: child,
                next: 0,
                index,
                child_hashes: Vec::new(),
            });
        } else {
            let Some(frame) = stack.pop() else {
                break;
            };
            let hash = hash_subtree(frame.node, &frame.child_hashes, around);
            out[frame.index] = hash.clone();
            if let Some(parent) = stack.last_mut() {
                parent.child_hashes.push(hash);
            }
        }
    }
    out
}

/// Derived subtree hash (`h2_`) of a single node, including its whole subtree.
///
/// This is the value an `_ack` acknowledges and the value `review ack --at` must
/// match. See the module documentation for the exact preimage.
pub fn compute_h2<'a, F>(node: &Node, nid_of: &F) -> String
where
    F: Fn(&str) -> Option<&'a str>,
{
    subtree_hashes(node, nid_of)
        .into_iter()
        .next()
        .unwrap_or_default()
}

/// Insert or replace a reserved field, collapsing accidental duplicates to one.
pub fn upsert_reserved(node: &mut Node, key: &str, value: Value) {
    node.fields.retain(|field| field.key != key);
    node.fields.push(Field {
        key: key.to_string(),
        value,
        span: Span::default(),
        key_span: Span::default(),
        value_span: Span::default(),
    });
}

pub fn set_nid(node: &mut Node, nid: &str) {
    upsert_reserved(
        node,
        RESERVED_NID,
        Value::Bare {
            value: nid.to_string(),
        },
    );
}

pub fn set_hash(node: &mut Node, hash: &str) {
    upsert_reserved(
        node,
        RESERVED_HASH,
        Value::Bare {
            value: hash.to_string(),
        },
    );
}

/// Insert or replace `_ack` with the given subtree hash. The `ack` operation
/// writes what somebody read; `apply` only keeps in force, after a rename, an
/// acknowledgement that already was.
pub fn set_ack(node: &mut Node, subtree_hash: &str) {
    upsert_reserved(
        node,
        RESERVED_ACK,
        Value::Bare {
            value: subtree_hash.to_string(),
        },
    );
}

/// Set (`Some`) or clear (`None`) the review annotation `_flag`.
pub fn set_flag(node: &mut Node, flag: Option<&str>) {
    match flag {
        Some(flag) => upsert_reserved(
            node,
            RESERVED_FLAG,
            Value::Bare {
                value: flag.to_string(),
            },
        ),
        None => node.fields.retain(|field| field.key != RESERVED_FLAG),
    }
}

/// Recompute and materialize `_hash` from the node's current semantic content.
pub fn materialize_hash(node: &mut Node) {
    let hash = node_hash(node);
    set_hash(node, &hash);
}

pub fn normalize_newlines(text: &str) -> String {
    text.replace("\r\n", "\n").replace('\r', "\n")
}

/// Normalize prose for hashing: unify line endings and collapse all whitespace
/// runs (including newlines and surrounding whitespace) to single spaces.
pub fn normalize_prose(text: &str) -> String {
    normalize_newlines(text)
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::model::{Field, Node, Span};

    fn field(key: &str, value: Value) -> Field {
        Field {
            key: key.into(),
            value,
            span: Span::default(),
            key_span: Span::default(),
            value_span: Span::default(),
        }
    }

    fn node_with(fields: Vec<Field>) -> Node {
        Node {
            kind: "doc".into(),
            id: "D-1".into(),
            components: Vec::new(),
            span: Span::default(),
            header_span: Span::default(),
            file: "a.dall".into(),
            fields,
            children: vec![],
        }
    }

    fn prose_node(prose: &str) -> Node {
        node_with(vec![field(
            "statement",
            Value::Prose {
                value: prose.into(),
            },
        )])
    }

    #[test]
    fn nid_generation_is_128_bit_csprng_and_unique() {
        let mut seen = std::collections::BTreeSet::new();
        for _ in 0..50 {
            let nid = generate_nid().unwrap();
            assert!(is_valid_nid(&nid), "{nid}");
            assert_eq!(nid.len(), 34);
            assert!(seen.insert(nid));
        }
        assert!(!is_valid_nid("n_ABCDEF0123456789abcdef0123456789"));
        assert!(!is_valid_nid("n_123"));
        assert!(!is_valid_nid("nid_00000000000000000000000000000000"));
    }

    #[test]
    fn hash_is_h1_128_bit_and_golden_vector_is_stable() {
        // Golden vector computed independently from the documented preimage:
        // kind=fr id=FR-9 fields: statement=["Hello world."] (prose, normalized),
        // title=["Record consent"] (string), ref relates excluded, _nid excluded.
        let node = node_with(vec![
            field(
                RESERVED_NID,
                Value::Bare {
                    value: "n_00000000000000000000000000000000".into(),
                },
            ),
            field(
                RESERVED_HASH,
                Value::Bare {
                    value: "h1_stale".into(),
                },
            ),
            field(
                "title",
                Value::String {
                    value: "Record consent".into(),
                },
            ),
            field(
                "statement",
                Value::Prose {
                    value: "Hello\n\nworld.\n".into(),
                },
            ),
            field(
                "relates",
                Value::Ref {
                    id: "ADR-1".into(),
                    role: Some("relates_to".into()),
                },
            ),
        ]);
        let mut golden = node;
        golden.kind = "fr".into();
        golden.id = "FR-9".into();
        // Expected value documented in docs-dall and computed from
        // the preimage `documentall:hash:v2\0...`.
        let expected = "h1_7b8e4bb508ba3acce9d0b9e76d0ce366";
        let actual = node_hash(&golden);
        assert!(is_valid_hash(&actual), "{actual}");
        assert_eq!(actual.len(), 35);
        assert_eq!(actual, expected);
    }

    #[test]
    fn hash_ignores_reserved_refs_children_and_order_but_not_content() {
        let mut a = prose_node("hello\nworld");
        a.fields.push(field(
            "relates",
            Value::Ref {
                id: "X".into(),
                role: None,
            },
        ));
        let mut b = prose_node("hello\r\nworld");
        b.fields.push(field(
            "relates",
            Value::Ref {
                id: "Y".into(),
                role: Some("satisfies".into()),
            },
        ));
        b.fields.push(field(
            RESERVED_NID,
            Value::Bare {
                value: "n_00000000000000000000000000000000".into(),
            },
        ));
        assert_eq!(node_hash(&a), node_hash(&b));

        let mut reordered = node_with(vec![
            field("title", Value::String { value: "T".into() }),
            field(
                "statement",
                Value::Prose {
                    value: "hello world".into(),
                },
            ),
        ]);
        let mut original = node_with(vec![
            field(
                "statement",
                Value::Prose {
                    value: "hello world".into(),
                },
            ),
            field("title", Value::String { value: "T".into() }),
        ]);
        assert_eq!(node_hash(&reordered), node_hash(&original));
        reordered.fields.reverse();
        original.fields.reverse();
        assert_eq!(node_hash(&reordered), node_hash(&original));

        let changed_id = {
            let mut n = prose_node("hello\nworld");
            n.id = "D-2".into();
            n
        };
        assert_ne!(node_hash(&a), node_hash(&changed_id));
        let changed_kind = {
            let mut n = prose_node("hello\nworld");
            n.kind = "other".into();
            n
        };
        assert_ne!(node_hash(&a), node_hash(&changed_kind));
    }

    #[test]
    fn hash_ignores_prose_whitespace_but_keeps_strings_exact_and_value_order() {
        assert_eq!(
            node_hash(&prose_node("hello cruel world")),
            node_hash(&prose_node("  hello   cruel\n\tworld  "))
        );
        assert_ne!(
            node_hash(&prose_node("hello cruel world")),
            node_hash(&prose_node("hello kind world"))
        );
        let a = node_with(vec![field(
            "tags",
            Value::String {
                value: "hello  world".into(),
            },
        )]);
        let b = node_with(vec![field(
            "tags",
            Value::String {
                value: "hello world".into(),
            },
        )]);
        assert_ne!(node_hash(&a), node_hash(&b));

        let first = node_with(vec![
            field(
                "tag",
                Value::String {
                    value: "one".into(),
                },
            ),
            field(
                "tag",
                Value::String {
                    value: "two".into(),
                },
            ),
        ]);
        let second = node_with(vec![
            field(
                "tag",
                Value::String {
                    value: "two".into(),
                },
            ),
            field(
                "tag",
                Value::String {
                    value: "one".into(),
                },
            ),
        ]);
        assert_ne!(node_hash(&first), node_hash(&second));
    }

    #[test]
    fn explicit_helpers_and_materialization() {
        let mut node = node_with(vec![field("title", Value::String { value: "x".into() })]);
        assert!(explicit_nid(&node).is_none());
        assert!(explicit_hash(&node).is_none());
        set_nid(&mut node, "n_00000000000000000000000000000001");
        let nid = explicit_nid(&node).unwrap().to_string();
        assert_eq!(nid, "n_00000000000000000000000000000001");
        materialize_hash(&mut node);
        let hash = explicit_hash(&node).unwrap().to_string();
        assert_eq!(hash, node_hash(&node));
        // Recomputing is idempotent and keeps a single field per reserved key.
        materialize_hash(&mut node);
        assert_eq!(
            node.fields
                .iter()
                .filter(|f| f.key == RESERVED_HASH)
                .count(),
            1
        );
    }

    #[test]
    fn handles_deep_tree_hash_iteratively() {
        let mut node = prose_node("leaf");
        for i in 0..10_000 {
            node = Node {
                kind: "doc".into(),
                id: format!("D-{i}"),
                components: Vec::new(),
                span: Span::default(),
                header_span: Span::default(),
                file: "a.dall".into(),
                fields: vec![],
                children: vec![node],
            };
        }
        assert!(is_valid_hash(&node_hash(&node)));
        // The subtree hash must be iterative too: 10k levels, no stack overflow.
        let deep = compute_h2(&node, &|_: &str| None);
        assert!(is_valid_subtree_hash(&deep), "{deep}");
    }

    fn nid_field(nid: &str) -> Field {
        field(
            RESERVED_NID,
            Value::Bare {
                value: nid.to_string(),
            },
        )
    }

    fn tree_node(kind: &str, id: &str, fields: Vec<Field>, children: Vec<Node>) -> Node {
        let mut node = node_with(fields);
        node.kind = kind.to_string();
        node.id = id.to_string();
        node.children = children;
        node
    }

    fn ac_child(id: &str, nid: &str, statement: &str) -> Node {
        tree_node(
            "ac",
            id,
            vec![
                nid_field(nid),
                field(
                    "statement",
                    Value::String {
                        value: statement.to_string(),
                    },
                ),
            ],
            vec![],
        )
    }

    fn golden_parent() -> Node {
        tree_node(
            "fr",
            "FR-1",
            vec![
                nid_field("n_11111111111111111111111111111111"),
                field(
                    "title",
                    Value::String {
                        value: "Root".into(),
                    },
                ),
                field(
                    "relates",
                    Value::Ref {
                        id: "AC-1".into(),
                        role: Some("satisfies".into()),
                    },
                ),
            ],
            vec![
                ac_child("AC-1", "n_22222222222222222222222222222222", "Criterion"),
                ac_child("AC-2", "n_33333333333333333333333333333333", "Second"),
            ],
        )
    }

    fn golden_resolver(id: &str) -> Option<&'static str> {
        match id {
            "AC-1" => Some("n_22222222222222222222222222222222"),
            "AC-2" => Some("n_33333333333333333333333333333333"),
            "ADR-1" => Some("n_11111111111111111111111111111111"),
            _ => None,
        }
    }

    #[test]
    fn subtree_hash_golden_vectors_match_the_documented_preimage() {
        // Golden values computed independently (Python reference implementation
        // of the documented preimages) — not copied from this engine.
        let leaf = {
            let mut node = node_with(vec![
                field(
                    RESERVED_NID,
                    Value::Bare {
                        value: "n_00000000000000000000000000000000".into(),
                    },
                ),
                field(
                    RESERVED_HASH,
                    Value::Bare {
                        value: "h1_stale".into(),
                    },
                ),
                field(
                    "title",
                    Value::String {
                        value: "Record consent".into(),
                    },
                ),
                field(
                    "statement",
                    Value::Prose {
                        value: "Hello\n\nworld.\n".into(),
                    },
                ),
                field(
                    "relates",
                    Value::Ref {
                        id: "ADR-1".into(),
                        role: Some("relates_to".into()),
                    },
                ),
            ]);
            node.kind = "fr".into();
            node.id = "FR-9".into();
            node
        };
        assert_eq!(node_hash(&leaf), "h1_7b8e4bb508ba3acce9d0b9e76d0ce366");
        assert_eq!(
            compute_h2(&leaf, &golden_resolver),
            "h2_b6e0716b9267a839caca54f076590653"
        );

        let parent = golden_parent();
        assert_eq!(node_hash(&parent), "h1_b2944e14acf2d007dc8c0019edd4aee9");
        assert_eq!(
            compute_h2(&parent, &golden_resolver),
            "h2_880ae190a69d165aa0e9c62de00dc1d7"
        );
        let hashes = subtree_hashes(&parent, &golden_resolver);
        assert_eq!(hashes.len(), 3, "pre-order: root then children");
        assert_eq!(hashes[0], "h2_880ae190a69d165aa0e9c62de00dc1d7");
        assert_eq!(hashes[1], "h2_9256836cdbd023a1c78aea0dee67a2ac");
        assert_eq!(hashes[2], "h2_af3d8688207a6fe6c56c8647d526d2d7");
        for hash in &hashes {
            assert!(is_valid_subtree_hash(hash), "{hash}");
            assert_eq!(hash.len(), 35);
        }
    }

    #[test]
    fn the_previous_subtree_hash_is_still_known() {
        // The golden values that version 1 had for the same nodes.
        assert_eq!(
            subtree_hashes_v1(&golden_parent(), &ByNid(&golden_resolver)),
            [
                "h2_0152886c0f687cebdfc9a5873832dc6f",
                "h2_5a00aa65499bc4fa71d3c680723b70b2",
                "h2_4ef352287cd7568573436208cbdca58a",
            ]
        );
    }

    #[test]
    fn subtree_hash_tracks_fields_children_order_refs_roles_and_targets() {
        let base = golden_parent();
        let base_hash = compute_h2(&base, &golden_resolver);

        // Own field change (through h1).
        let mut changed_field = base.clone();
        changed_field.fields[1].value = Value::String {
            value: "Root changed".into(),
        };
        assert_ne!(compute_h2(&changed_field, &golden_resolver), base_hash);

        // Child content change propagates to the parent.
        let mut changed_child = base.clone();
        changed_child.children[0].fields[1].value = Value::String {
            value: "Criterion changed".into(),
        };
        assert_ne!(compute_h2(&changed_child, &golden_resolver), base_hash);

        // Adding and removing a child.
        let mut extra_child = base.clone();
        extra_child.children.push(ac_child(
            "AC-3",
            "n_44444444444444444444444444444444",
            "Third",
        ));
        assert_ne!(compute_h2(&extra_child, &golden_resolver), base_hash);
        let mut fewer_children = base.clone();
        fewer_children.children.pop();
        assert_ne!(compute_h2(&fewer_children, &golden_resolver), base_hash);

        // Reordering children.
        let mut reordered = base.clone();
        reordered.children.swap(0, 1);
        assert_eq!(
            compute_h2(&reordered, &golden_resolver),
            "h2_8df687de6d9f842c7aa03b72661894a9"
        );
        assert_ne!(compute_h2(&reordered, &golden_resolver), base_hash);

        // Role change.
        let mut role_changed = base.clone();
        role_changed.fields[2].value = Value::Ref {
            id: "AC-1".into(),
            role: Some("constrained_by".into()),
        };
        assert_eq!(
            compute_h2(&role_changed, &golden_resolver),
            "h2_cc0a2bd7cbf07d78d6fb41488a5f9af0"
        );

        // Re-pointing a reference to another node (different _nid).
        let retargeted = |target: &str| {
            let mut node = base.clone();
            node.fields[2].value = Value::Ref {
                id: target.into(),
                role: Some("satisfies".into()),
            };
            node
        };
        assert_ne!(
            compute_h2(&retargeted("AC-2"), &golden_resolver),
            base_hash,
            "retargeting to another node invalidates the referrer"
        );
        // The same visible ID resolving to another _nid is a different target.
        let other_nid = |id: &str| match id {
            "AC-1" => Some("n_44444444444444444444444444444444"),
            "AC-2" => Some("n_33333333333333333333333333333333"),
            _ => None,
        };
        assert_ne!(compute_h2(&base, &other_nid), base_hash);

        // Dropping the reference entirely.
        let mut no_ref = base.clone();
        no_ref.fields.retain(|field| field.key != "relates");
        assert_ne!(compute_h2(&no_ref, &golden_resolver), base_hash);
    }

    #[test]
    fn subtree_hash_ignores_rename_of_the_target_and_ack_values() {
        let referrer = {
            let mut node = node_with(vec![
                nid_field("n_11111111111111111111111111111111"),
                field(
                    "title",
                    Value::String {
                        value: "Root".into(),
                    },
                ),
                field(
                    "relates",
                    Value::Ref {
                        id: "AC-1".into(),
                        role: Some("satisfies".into()),
                    },
                ),
            ]);
            node.kind = "fr".into();
            node.id = "FR-1".into();
            node
        };
        let target = ac_child("AC-1", "n_22222222222222222222222222222222", "Criterion");
        let renamed_target = ac_child(
            "AC-RENAMED",
            "n_22222222222222222222222222222222",
            "Criterion",
        );

        let before = compute_h2(&referrer, &golden_resolver);
        let target_before = compute_h2(&target, &golden_resolver);
        let target_after = compute_h2(&renamed_target, &golden_resolver);
        assert_ne!(target_before, target_after, "the renamed node changes");
        assert_eq!(
            before,
            compute_h2(&referrer, &golden_resolver),
            "rename does not invalidate the referrer: only the target _nid is hashed"
        );

        // `_ack` never participates in h1 or h2.
        let mut acked = referrer.clone();
        set_ack(&mut acked, "h2_00000000000000000000000000000000");
        assert_eq!(node_hash(&acked), node_hash(&referrer));
        assert_eq!(compute_h2(&acked, &golden_resolver), before);
        assert_eq!(
            explicit_ack(&acked),
            Some("h2_00000000000000000000000000000000")
        );
    }

    #[test]
    fn subtree_hash_is_field_order_independent_but_occurrence_sensitive() {
        let mut ordered = node_with(vec![
            nid_field("n_11111111111111111111111111111111"),
            field(
                "alpha",
                Value::Ref {
                    id: "AC-1".into(),
                    role: None,
                },
            ),
            field(
                "beta",
                Value::Ref {
                    id: "AC-2".into(),
                    role: Some("x".into()),
                },
            ),
        ]);
        ordered.kind = "fr".into();
        ordered.id = "FR-1".into();
        let mut swapped = ordered.clone();
        swapped.fields.swap(1, 2);
        assert_eq!(
            compute_h2(&ordered, &golden_resolver),
            compute_h2(&swapped, &golden_resolver),
            "different field keys hash in key order, so fmt never moves a hash"
        );
        assert_eq!(
            compute_h2(&ordered, &golden_resolver),
            "h2_f233389e1dfa942ed4beecef6dc8d77a"
        );

        // Values repeated for the same key keep their file order.
        let mut repeated = node_with(vec![
            nid_field("n_11111111111111111111111111111111"),
            field(
                "relates",
                Value::Ref {
                    id: "AC-1".into(),
                    role: Some("a".into()),
                },
            ),
            field(
                "relates",
                Value::Ref {
                    id: "AC-2".into(),
                    role: Some("b".into()),
                },
            ),
        ]);
        repeated.kind = "fr".into();
        repeated.id = "FR-1".into();
        let mut repeated_swapped = repeated.clone();
        repeated_swapped.fields.swap(1, 2);
        assert_eq!(
            compute_h2(&repeated, &golden_resolver),
            "h2_db2cff29ef579263d25e974fc7728e39"
        );
        assert_ne!(
            compute_h2(&repeated, &golden_resolver),
            compute_h2(&repeated_swapped, &golden_resolver)
        );
    }

    #[test]
    fn subtree_hash_never_panics_on_unresolved_refs_or_missing_nids() {
        let mut parent = golden_parent();
        parent.children[1]
            .fields
            .retain(|field| field.key != RESERVED_NID);
        let unresolved = compute_h2(&parent, &|_: &str| None);
        assert!(is_valid_subtree_hash(&unresolved), "{unresolved}");
        assert_eq!(
            unresolved, "h2_eebb95768bca9c670c7d684cd2a468c8",
            "missing nids and unresolved targets hash the '?' placeholder"
        );
        assert!(is_valid_subtree_hash(&compute_h2(
            &golden_parent(),
            &golden_resolver
        )));
    }

    #[test]
    fn a_hash_covers_the_content_of_what_the_node_points_to() {
        struct Around(String);
        impl Surroundings for Around {
            fn target(&self, _from: &Node, id: &str) -> Option<String> {
                (id == "FR-1").then(|| self.0.clone())
            }
            fn mentions(&self, node: &Node) -> Vec<Option<String>> {
                ["FR-1", "someone"].iter().map(|id| self.target(node, id)).collect()
            }
        }
        let parent = golden_parent();
        let contents = content_hashes(&parent);
        assert_eq!(contents[0], "2b2a1f905a4028e053c89aa74dfa8175");
        assert_eq!(contents[1], "538d5544545d9d8d34dbe7b395dc57c5");
        let mut note = node_with(vec![
            nid_field("n_33333333333333333333333333333333"),
            field("title", Value::String { value: "See".into() }),
            field("relates", Value::Ref { id: "FR-1".into(), role: None }),
        ]);
        note.kind = "note".into();
        note.id = "N-1".into();
        let around = Around(format!("{}:{}", nid_or_marker(&parent), contents[0]));
        assert_eq!(subtree_hashes_in(&note, &around)[0], "h2_8c3e8296e33aff8e91cd574a4446de01");

        // Neither its ID nor what it points to is content, but its children are.
        let mut other = parent.clone();
        other.id = "FR-2".into();
        other.fields.retain(|field| field.key != "relates");
        assert_eq!(content_hashes(&other)[0], contents[0]);
        other.children[1].fields[1].value = Value::String { value: "Changed".into() };
        assert_ne!(content_hashes(&other)[0], contents[0]);
    }
}
