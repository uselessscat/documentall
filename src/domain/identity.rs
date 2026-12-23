//! Stable internal node identity and semantic content hashes.

use sha2::{Digest, Sha256};

use crate::domain::model::{Field, Node, Value};

pub const RESERVED_FIELDS: &[&str] = &["nid", "hash"];

/// Stable machine identity derived from project, node kind and human ID.
/// It is independent from title/human label and survives moves.
pub fn node_nid(project: &str, kind: &str, id: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(b"documentall:nid:v1\0");
    hasher.update(project.as_bytes());
    hasher.update(b"\0");
    hasher.update(kind.as_bytes());
    hasher.update(b"\0");
    hasher.update(id.as_bytes());
    let digest = hasher.finalize();
    let hex = hex::encode(digest);
    format!("nid_{}", &hex[..32])
}

/// Semantic content hash of a node, including its canonical fields and ordered children.
/// Whitespace/CRLF differences in prose are ignored; normative changes change the hash.
pub fn node_hash(node: &Node) -> String {
    let mut hasher = Sha256::new();
    hasher.update(b"documentall:hash:v1\0");
    hash_node(&mut hasher, node);
    format!("sha256:{}", hex::encode(hasher.finalize()))
}

/// Iteratively hash a node and its ordered descendants, preserving the exact
/// byte stream of a pre-order recursive walk.
fn hash_node(hasher: &mut Sha256, root: &Node) {
    enum Action<'a> {
        Enter(&'a Node),
        Exit,
    }

    let mut stack = vec![Action::Enter(root)];
    while let Some(action) = stack.pop() {
        match action {
            Action::Enter(node) => {
                hasher.update(b"node\0");
                hasher.update(node.kind.as_bytes());
                hasher.update(b"\0");
                hasher.update(node.id.as_bytes());
                hasher.update(b"\0");

                let mut fields: Vec<&Field> = node
                    .fields
                    .iter()
                    .filter(|field| !RESERVED_FIELDS.contains(&field.key.as_str()))
                    .collect();
                // Field declaration order is editorial; repeated values of the same key keep their order.
                fields.sort_by(|a, b| a.key.cmp(&b.key));

                hasher.update(b"fields\0");
                let mut current_key = "";
                for field in fields {
                    if field.key != current_key {
                        if !current_key.is_empty() {
                            hasher.update(b"\0");
                        }
                        current_key = &field.key;
                        hasher.update(b"k:");
                        hasher.update(field.key.as_bytes());
                        hasher.update(b"=");
                    } else {
                        hasher.update(b",");
                    }
                    hash_value(hasher, &field.value);
                }
                hasher.update(b"\0children\0");

                stack.push(Action::Exit);
                for child in node.children.iter().rev() {
                    stack.push(Action::Enter(child));
                }
            }
            Action::Exit => hasher.update(b"\0endnode\0"),
        }
    }
}

fn hash_value(hasher: &mut Sha256, value: &Value) {
    match value {
        Value::String { value } => {
            hasher.update(b"s:");
            hasher.update(value.as_bytes());
        }
        Value::Bare { value } => {
            hasher.update(b"b:");
            hasher.update(value.as_bytes());
        }
        Value::Ref { id, role } => {
            hasher.update(b"r:");
            hasher.update(id.as_bytes());
            if let Some(role) = role {
                hasher.update(b" as ");
                hasher.update(role.as_bytes());
            }
        }
        Value::Prose { value } => {
            hasher.update(b"p:");
            hasher.update(normalize_prose(value).as_bytes());
        }
    }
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
    use crate::domain::model::{Field, Span};

    fn node_with(prose: &str) -> Node {
        Node {
            kind: "doc".into(),
            id: "D-1".into(),
            span: Span::default(),
            header_span: Span::default(),
            file: "a.dall".into(),
            fields: vec![Field {
                key: "statement".into(),
                value: Value::Prose {
                    value: prose.into(),
                },
                span: Span::default(),
                key_span: Span::default(),
                value_span: Span::default(),
            }],
            children: vec![],
        }
    }

    #[test]
    fn nid_is_deterministic_and_distinct() {
        assert_eq!(node_nid("p", "fr", "FR-1"), node_nid("p", "fr", "FR-1"));
        assert_ne!(node_nid("p", "fr", "FR-1"), node_nid("p", "ac", "FR-1"));
    }

    #[test]
    fn hash_ignores_crlf_but_not_content() {
        let lf = node_with("hello\nworld");
        let crlf = node_with("hello\r\nworld");
        let changed = node_with("hello\nworld!");
        assert_eq!(node_hash(&lf), node_hash(&crlf));
        assert_ne!(node_hash(&lf), node_hash(&changed));
    }

    #[test]
    fn hash_ignores_prose_whitespace_but_not_words_or_punctuation() {
        let base = node_with("hello cruel world");
        let spaced = node_with("  hello   cruel\n\tworld  ");
        let other_word = node_with("hello kind world");
        let other_punct = node_with("hello cruel world.");
        assert_eq!(node_hash(&base), node_hash(&spaced));
        assert_ne!(node_hash(&base), node_hash(&other_word));
        assert_ne!(node_hash(&base), node_hash(&other_punct));
    }

    #[test]
    fn hash_keeps_strings_exact() {
        let mut a = node_with("x");
        let mut b = node_with("x");
        a.fields[0].value = Value::String {
            value: "hello  world".into(),
        };
        b.fields[0].value = Value::String {
            value: "hello world".into(),
        };
        assert_ne!(node_hash(&a), node_hash(&b));
    }

    #[test]
    fn handles_deep_tree_hash_iteratively() {
        let mut node = node_with("leaf");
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
        assert!(node_hash(&node).starts_with("sha256:"));
    }
}
