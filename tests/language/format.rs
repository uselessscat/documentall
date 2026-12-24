use documentall::format::serialize_document;
use documentall::identity::{node_hash, normalize_prose};
use documentall::model::{Node, Value};
use documentall::syntax::parse_str;

fn model_equal(a: &Node, b: &Node) -> bool {
    if a.kind != b.kind || a.id != b.id || a.children.len() != b.children.len() {
        return false;
    }
    let fields = |node: &Node| -> Vec<(String, Value)> {
        node.fields
            .iter()
            .map(|field| (field.key.clone(), field.value.clone()))
            .collect()
    };
    let mut fa = fields(a);
    let mut fb = fields(b);
    fa.sort_by(|x, y| x.0.cmp(&y.0).then(x.1.as_display().cmp(&y.1.as_display())));
    fb.sort_by(|x, y| x.0.cmp(&y.0).then(x.1.as_display().cmp(&y.1.as_display())));
    fa == fb
        && a.children
            .iter()
            .zip(&b.children)
            .all(|(x, y)| model_equal(x, y))
}

#[test]
fn canonical_serialization_normalizes_noncanonical_input_and_is_idempotent() {
    let src = "\r\n\r\nfr FR-1 {\r\n  status:  approved   \r\n  _hash: h1_0123456789abcdef0123456789abcdef\r\n  title: \"He said \\\"hi\\\" \\\\ ok\"\r\n  statement: ````\r\nline one\r\n```\r\nline three\r\n````   \r\n  _nid: n_0123456789abcdef0123456789abcdef\r\n\r\n\r\n  ac AC-1 {\r\n    statement: \"Second\"\r\n  }\r\n\r\n  ac AC-2 {\r\n    statement: \"First child keeps its position\"\r\n  }\r\n}";
    let parsed = parse_str("noncanonical.dall", src).expect("noncanonical formatting parses");
    let canonical = serialize_document(&parsed).expect("serializes");
    assert_eq!(
        canonical,
        "fr FR-1 {\n  _nid: n_0123456789abcdef0123456789abcdef\n  _hash: h1_0123456789abcdef0123456789abcdef\n  statement: ````\nline one\n```\nline three\n````\n  status: approved\n  title: \"He said \\\"hi\\\" \\\\ ok\"\n\n  ac AC-1 {\n    statement: \"Second\"\n  }\n\n  ac AC-2 {\n    statement: \"First child keeps its position\"\n  }\n}\n"
    );
    assert!(!canonical.contains('\r'));
    assert!(canonical.ends_with("}\n"));
    assert!(!canonical.contains("\n\n\n"));

    let reparsed = parse_str("canonical.dall", &canonical).expect("canonical reparses");
    assert!(
        model_equal(&parsed, &reparsed),
        "canonicalization preserves the model"
    );
    assert_eq!(node_hash(&parsed), node_hash(&reparsed));
    assert_eq!(serialize_document(&reparsed).unwrap(), canonical);
}

#[test]
fn canonical_prose_fence_handles_long_backtick_runs_and_literal_markers() {
    let text = "```\n````\n# not a comment\n// not a comment\n@ID\n\"\"\"\n";
    assert_eq!(normalize_prose("  a\t b\n"), "a b");
    let src = format!("doc D {{\n  body: `````\n{text}`````\n}}\n");
    let parsed = parse_str("p.dall", &src).unwrap();
    let canonical = serialize_document(&parsed).unwrap();
    // Longest leading run in content is 4 (` ```` `), so the canonical fence is 5.
    assert!(canonical.contains("  body: `````\n"), "{canonical}");
    assert!(canonical.ends_with("`````\n}\n"), "{canonical}");
    let reparsed = parse_str("p2.dall", &canonical).unwrap();
    assert!(model_equal(&parsed, &reparsed));
    assert_eq!(serialize_document(&reparsed).unwrap(), canonical);

    // Empty prose and CRLF prose.
    let empty = parse_str("e.dall", "doc E {\n  body: ```\n```\n}\n").unwrap();
    assert!(serialize_document(&empty)
        .unwrap()
        .contains("  body: ```\n```\n"));
    let crlf = parse_str("c.dall", "doc C {\n  body: ```\r\na\r\nb\r\n```\r\n}\r\n").unwrap();
    let canonical_crlf = serialize_document(&crlf).unwrap();
    assert_eq!(canonical_crlf, "doc C {\n  body: ```\na\nb\n```\n}\n");
}

#[test]
fn canonical_serialization_handles_multiple_top_level_nodes() {
    let source = "_type a {\n}\n_type b {\n}\n";
    let parsed = documentall::syntax::parse_file_str("types.dall", source).unwrap();
    let canonical = documentall::format::serialize_file(&parsed).unwrap();
    assert_eq!(canonical, "_type a {\n}\n\n_type b {\n}\n");
    let reparsed = documentall::syntax::parse_file_str("types.dall", &canonical).unwrap();
    assert_eq!(
        documentall::format::serialize_file(&reparsed).unwrap(),
        canonical
    );
    assert_eq!(reparsed.roots().count(), 2);
}

#[test]
fn canonical_serialization_preserves_child_order_and_empty_nodes() {
    let src = "doc D {\n\n  item B {\n  }\n\n\n  item A {\n    title: \"A\"\n  }\n}\n";
    let parsed = parse_str("d.dall", src).unwrap();
    let canonical = serialize_document(&parsed).unwrap();
    assert_eq!(
        canonical,
        "doc D {\n\n  item B {\n  }\n\n  item A {\n    title: \"A\"\n  }\n}\n"
    );
    assert_eq!(
        serialize_document(&parse_str("d2.dall", &canonical).unwrap()).unwrap(),
        canonical
    );
}
