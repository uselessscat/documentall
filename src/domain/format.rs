//! Canonical serializer for documentall v2 files.
//!
//! Rules (UTF-8, no BOM, LF only, exactly one trailing newline, two-space
//! indentation per nesting level, no trailing whitespace outside literals):
//!
//! - File-local `use` imports come first, one per line, sorted by path and
//!   alias, followed by exactly one blank line when any import is present.
//! - Header `kind ID {`, or `kind NAME + comp comp {` for a composed `_type`,
//!   with components in lexicographic canonical order. Closing `}` sits at the
//!   node indentation and fields are one per line as `key: value`.
//! - `_hash`, `_ack`, `_nid` then `_flag` are always emitted first when
//!   present. What `dall` computes changes in every edit and `_nid` never does:
//!   between them and the content, it keeps apart the conflicts of a merge. All other keys are sorted lexicographically. Repeated values of the same key
//!   stay together in their current semantic/file order.
//! - Children keep their semantic order. A blank line separates the
//!   header/reserved/fields block from the first child, and sibling children
//!   from each other. There is no double blank line and no blank line before a
//!   closing brace. An empty node is `kind ID {\n}\n`.
//! - Strings only escape `\"` and `\\` on one line. Bare scalars are emitted
//!   verbatim (validation rejects non-canonical variants) and may contain
//!   `::` for canonical names but never a single `:`. References are `@ID` or
//!   `@ID as role`.
//! - Prose is always fenced with backticks: the fence length is
//!   `max(3, 1 + longest leading backtick run on any content line)`, the
//!   opening fence sits on the field line, the content is normalized to LF
//!   (a non-empty value ends with a newline), and the closing fence is at
//!   column 0 followed by a newline.

use std::collections::BTreeMap;

use crate::domain::identity::normalize_newlines;
use crate::domain::model::{Field, Import, Node, ParsedFile, Value};
use crate::domain::syntax::{is_bare_value, is_instance_id};

/// Serialize a whole file: canonical `use` block plus every top-level node,
/// separated by one blank line.
pub fn serialize_file(file: &ParsedFile) -> Result<String, String> {
    let mut out = String::new();
    write_imports(&mut out, &file.imports)?;
    for (index, root) in file.roots().enumerate() {
        if index > 0 {
            out.push('\n');
        }
        write_node(&mut out, root, 0)?;
    }
    Ok(out)
}

/// Serialize a node tree without its file-local imports.
pub fn serialize_document(root: &Node) -> Result<String, String> {
    let mut out = String::new();
    write_node(&mut out, root, 0)?;
    Ok(out)
}

fn write_imports(out: &mut String, imports: &[Import]) -> Result<(), String> {
    if imports.is_empty() {
        return Ok(());
    }
    let mut sorted: Vec<&Import> = imports.iter().collect();
    sorted.sort_by(|a, b| {
        (a.path.as_str(), a.alias.as_deref()).cmp(&(b.path.as_str(), b.alias.as_deref()))
    });
    for import in sorted {
        out.push_str("use ");
        out.push_str(&import.path);
        if let Some(alias) = &import.alias {
            out.push_str(" as ");
            out.push_str(alias);
        }
        out.push('\n');
    }
    out.push('\n');
    Ok(())
}

fn write_node(out: &mut String, node: &Node, depth: usize) -> Result<(), String> {
    let indent = "  ".repeat(depth);
    out.push_str(&indent);
    if node.is_child_link() {
        out.push_str("_child: @");
        out.push_str(&node.id);
        out.push('\n');
        return Ok(());
    }
    out.push_str(&node.kind);
    out.push(' ');
    out.push_str(&node.id);
    if !node.components.is_empty() {
        let mut components: Vec<&str> = node
            .components
            .iter()
            .map(|component| component.name.as_str())
            .collect();
        components.sort_unstable();
        components.dedup();
        out.push_str(" +");
        for component in components {
            out.push(' ');
            out.push_str(component);
        }
    }
    out.push_str(" {\n");

    let ordered = ordered_fields(node);
    for field in &ordered {
        write_field(out, field, depth + 1)?;
    }

    if !node.children.is_empty() {
        // Blank line between the header/fields block and the first child.
        out.push('\n');
        for (index, child) in node.children.iter().enumerate() {
            if index > 0 && !(child.is_child_link() && node.children[index - 1].is_child_link()) {
                out.push('\n');
            }
            write_node(out, child, depth + 1)?;
        }
    }

    out.push_str(&indent);
    out.push_str("}\n");
    Ok(())
}

pub(super) fn ordered_fields(node: &Node) -> Vec<&Field> {
    let mut groups: BTreeMap<&str, Vec<&Field>> = BTreeMap::new();
    for field in &node.fields {
        groups.entry(field.key.as_str()).or_default().push(field);
    }
    let mut out = Vec::with_capacity(node.fields.len());
    for key in ["_hash", "_ack", "_nid", "_flag", "_test"] {
        if let Some(values) = groups.remove(key) {
            out.extend(values);
        }
    }
    // Any other leading-underscore key is invalid but serialized
    // deterministically after reserved keys, then normal keys sorted.
    let mut remaining: Vec<(&str, Vec<&Field>)> = groups.into_iter().collect();
    remaining.sort_by(|a, b| a.0.as_bytes().cmp(b.0.as_bytes()));
    for (_, values) in remaining {
        out.extend(values);
    }
    out
}

fn write_field(out: &mut String, field: &Field, depth: usize) -> Result<(), String> {
    let indent = "  ".repeat(depth);
    out.push_str(&indent);
    out.push_str(&field.key);
    out.push_str(": ");
    match &field.value {
        Value::String { value } => {
            out.push_str(&render_string(value)?);
            out.push('\n');
        }
        Value::Bare { value } => {
            out.push_str(&render_bare(value)?);
            out.push('\n');
        }
        Value::Ref { id, role } => {
            out.push_str(&render_ref(id, role.as_deref())?);
            out.push('\n');
        }
        Value::Prose { value } => {
            let content = canonical_prose_content(value);
            let fence = prose_fence(&content);
            out.push_str(&fence);
            out.push('\n');
            out.push_str(&content);
            out.push_str(&fence);
            out.push('\n');
        }
    }
    Ok(())
}

pub fn render_string(value: &str) -> Result<String, String> {
    if value.contains('\n') || value.contains('\r') {
        return Err("string value cannot contain line breaks".to_string());
    }
    let mut out = String::with_capacity(value.len() + 2);
    out.push('"');
    for ch in value.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            other => out.push(other),
        }
    }
    out.push('"');
    Ok(out)
}

/// Instance IDs and reference roles: `[A-Za-z0-9_.-]+` without a leading `_`.
pub fn is_id_token(text: &str) -> bool {
    is_instance_id(text)
}

/// Bare values: `[A-Za-z0-9_.+-]+` segments joined by `::`.
pub fn is_bare_token(text: &str) -> bool {
    is_bare_value(text)
}

pub fn render_bare(value: &str) -> Result<String, String> {
    if value.contains('\n') || value.contains('\r') || value.is_empty() {
        return Err("bare scalar cannot be empty or contain line breaks".to_string());
    }
    if !is_bare_token(value) {
        return Err(format!(
            "invalid bare value '{value}': expected [A-Za-z0-9_.+-]+ segments joined by '::'"
        ));
    }
    Ok(value.to_string())
}

pub fn render_ref(id: &str, role: Option<&str>) -> Result<String, String> {
    if !is_id_token(id) {
        return Err(format!("invalid reference ID '{id}'"));
    }
    let mut out = format!("@{id}");
    if let Some(role) = role {
        if !is_id_token(role) {
            return Err(format!("invalid reference role '{role}'"));
        }
        out.push_str(" as ");
        out.push_str(role);
    }
    Ok(out)
}

/// Prose content normalized to LF; non-empty content always ends with `\n` so
/// the closing fence can be placed at column 0.
pub fn canonical_prose_content(value: &str) -> String {
    let normalized = normalize_newlines(value);
    if !normalized.is_empty() && !normalized.ends_with('\n') {
        let mut with_newline = normalized;
        with_newline.push('\n');
        with_newline
    } else {
        normalized
    }
}

/// Canonical fence length: `max(3, 1 + longest leading backtick run)`.
pub fn prose_fence(normalized_content: &str) -> String {
    let mut max_run = 0usize;
    for line in normalized_content.split('\n') {
        let run = line.bytes().take_while(|b| *b == b'`').count();
        max_run = max_run.max(run);
    }
    let len = (max_run + 1).max(3);
    "`".repeat(len)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::model::Span;
    use crate::domain::syntax::parse_file_str;

    fn field(key: &str, value: Value) -> Field {
        Field {
            key: key.into(),
            value,
            span: Span::default(),
            key_span: Span::default(),
            value_span: Span::default(),
        }
    }

    fn node(id: &str, fields: Vec<Field>, children: Vec<Node>) -> Node {
        Node {
            kind: "fr".into(),
            id: id.into(),
            components: Vec::new(),
            span: Span::default(),
            header_span: Span::default(),
            fields,
            children,
            file: "x.dall".into(),
        }
    }

    #[test]
    fn canonical_orders_reserved_then_fields_and_children_with_blank_lines() {
        let child = node(
            "AC-1",
            vec![
                field(
                    "_hash",
                    Value::Bare {
                        value: "h1_2".into(),
                    },
                ),
                field(
                    "statement",
                    Value::String {
                        value: "Criterion".into(),
                    },
                ),
                field(
                    "_nid",
                    Value::Bare {
                        value: "n_2".into(),
                    },
                ),
            ],
            vec![],
        );
        let root = node(
            "FR-1",
            vec![
                field(
                    "status",
                    Value::Bare {
                        value: "draft".into(),
                    },
                ),
                field(
                    "_hash",
                    Value::Bare {
                        value: "h1_1".into(),
                    },
                ),
                field(
                    "relates",
                    Value::Ref {
                        id: "X".into(),
                        role: None,
                    },
                ),
                field(
                    "relates",
                    Value::Ref {
                        id: "Y".into(),
                        role: Some("satisfies".into()),
                    },
                ),
                field(
                    "_nid",
                    Value::Bare {
                        value: "n_1".into(),
                    },
                ),
                field(
                    "title",
                    Value::String {
                        value: "T\"\\".into(),
                    },
                ),
            ],
            vec![child, node("AC-2", vec![], vec![])],
        );
        let text = serialize_document(&root).unwrap();
        assert_eq!(
            text,
            "fr FR-1 {\n  _hash: h1_1\n  _nid: n_1\n  relates: @X\n  relates: @Y as satisfies\n  status: draft\n  title: \"T\\\"\\\\\"\n\n  fr AC-1 {\n    _hash: h1_2\n    _nid: n_2\n    statement: \"Criterion\"\n  }\n\n  fr AC-2 {\n  }\n}\n"
        );
    }

    #[test]
    fn empty_node_and_fields_only_are_canonical_and_idempotent() {
        let empty = node("E", vec![], vec![]);
        let text = serialize_document(&empty).unwrap();
        assert_eq!(text, "fr E {\n}\n");
        let reparsed = crate::domain::syntax::parse_str("e.dall", &text).unwrap();
        assert_eq!(serialize_document(&reparsed).unwrap(), text);

        let fields_only = node(
            "F",
            vec![field("title", Value::String { value: "x".into() })],
            vec![],
        );
        let text = serialize_document(&fields_only).unwrap();
        assert_eq!(text, "fr F {\n  title: \"x\"\n}\n");
    }

    #[test]
    fn prose_fence_is_always_recomputed_and_handles_edge_cases() {
        let render = |prose: &str| {
            let n = node(
                "P",
                vec![field(
                    "body",
                    Value::Prose {
                        value: prose.into(),
                    },
                )],
                vec![],
            );
            serialize_document(&n).unwrap()
        };
        assert_eq!(render(""), "fr P {\n  body: ```\n```\n}\n");
        assert_eq!(
            render("plain text"),
            "fr P {\n  body: ```\nplain text\n```\n}\n"
        );
        assert_eq!(
            render("line\n```\nline"),
            "fr P {\n  body: ````\nline\n```\nline\n````\n}\n"
        );
        // A line starting with backticks followed by text still raises the fence.
        assert_eq!(render("```x\n"), "fr P {\n  body: ````\n```x\n````\n}\n");
        let crlf = render("a\r\nb\r\n");
        assert_eq!(crlf, "fr P {\n  body: ```\na\nb\n```\n}\n");
        for sample in [
            "", "a", "a\nb\n", "```", "````", "```x", "\"\"\"", "#", "//", "@ID",
        ] {
            let text = render(sample);
            let parsed = crate::domain::syntax::parse_str("p.dall", &text).unwrap();
            assert_eq!(
                serialize_document(&parsed).unwrap(),
                text,
                "sample={sample:?}"
            );
        }
    }

    #[test]
    fn canonical_imports_are_sorted_and_idempotent() {
        let source = "use _std::docs::fr\nuse _std::docs::diagrams::class as class\n\nfr FR-1 {\n  title: \"x\"\n}\n";
        let parsed = parse_file_str("x.dall", source).unwrap();
        let text = serialize_file(&parsed).unwrap();
        assert_eq!(
            text,
            "use _std::docs::diagrams::class as class\nuse _std::docs::fr\n\nfr FR-1 {\n  title: \"x\"\n}\n"
        );
        let reparsed = parse_file_str("x.dall", &text).unwrap();
        assert_eq!(serialize_file(&reparsed).unwrap(), text);
    }

    #[test]
    fn composed_type_header_is_canonical() {
        let source = "_type library::fr + library::auditable _std::docs::fr {\n}\n";
        let parsed = crate::domain::syntax::parse_str("t.dall", source).unwrap();
        assert_eq!(parsed.components.len(), 2);
        // Components are emitted in lexicographic canonical order.
        let text = serialize_document(&parsed).unwrap();
        assert_eq!(
            text,
            "_type library::fr + _std::docs::fr library::auditable {\n}\n"
        );
        let reparsed = crate::domain::syntax::parse_str("t.dall", &text).unwrap();
        assert_eq!(serialize_document(&reparsed).unwrap(), text);
    }
}
