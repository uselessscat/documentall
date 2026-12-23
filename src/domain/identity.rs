//! Explicit node identity (`_nid`) and local semantic content hash (`_hash`).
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
//! nodes are excluded on purpose (references are guarded by the future lockfile).
//! The field count is the number of non-reserved keys with at least one
//! non-reference value. `s` is the exact string bytes, `b` the exact bare
//! scalar bytes and `p` the prose after [`normalize_prose`] (CRLF/CR → LF and
//! all whitespace runs collapsed to single spaces with surrounding whitespace
//! trimmed). Field order in the source is editorial; values repeated for the
//! same key keep their file order.

use std::collections::BTreeMap;

use sha2::{Digest, Sha256};

use crate::domain::model::{Field, Node, Span, Value};

enum HashedValue<'a> {
    String(&'a str),
    Bare(&'a str),
    Prose(&'a str),
}

pub const RESERVED_NID: &str = "_nid";
pub const RESERVED_HASH: &str = "_hash";
pub const RESERVED_FIELDS: &[&str] = &[RESERVED_NID, RESERVED_HASH];

pub const NID_PREFIX: &str = "n_";
pub const HASH_PREFIX: &str = "h1_";
pub const HASH_VERSION_TAG: &[u8] = b"documentall:hash:v2\0";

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

    let mut hasher = Sha256::new();
    hasher.update(HASH_VERSION_TAG);
    hasher.update(b"kind:");
    hasher.update(node.kind.as_bytes());
    hasher.update(b"\0");
    hasher.update(b"id:");
    hasher.update(node.id.as_bytes());
    hasher.update(b"\0");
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
    let digest = hasher.finalize();
    format!("{HASH_PREFIX}{}", hex::encode(&digest[..16]))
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
        // Expected value documented in docs/plan-practico.md and computed from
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
                span: Span::default(),
                header_span: Span::default(),
                file: "a.dall".into(),
                fields: vec![],
                children: vec![node],
            };
        }
        assert!(is_valid_hash(&node_hash(&node)));
    }
}
