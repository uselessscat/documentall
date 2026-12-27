//! Shared semantic model and diagnostics for documentall.

use serde::{Deserialize, Deserializer, Serialize};

/// Byte range, half-open, inside a single source file.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct Span {
    pub start: usize,
    pub end: usize,
}

impl Span {
    pub fn new(start: usize, end: usize) -> Self {
        Self { start, end }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Severity {
    Error,
    Warning,
}

/// The document selectors shared by reads and batch operations.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct DocumentFilter {
    /// IDs, where `*` is any text; case does not count.
    #[serde(rename = "id", deserialize_with = "one_or_many", skip_serializing_if = "Vec::is_empty")]
    pub ids: Vec<String>,
    /// Types, also those composed from them.
    #[serde(rename = "type", deserialize_with = "one_or_many", skip_serializing_if = "Vec::is_empty")]
    pub types: Vec<String>,
    /// Folders of the project, including their subfolders.
    #[serde(rename = "folder", deserialize_with = "one_or_many", skip_serializing_if = "Vec::is_empty")]
    pub folders: Vec<String>,
    /// IDs of the document that holds it, with the same patterns as `ids`.
    #[serde(rename = "parent", deserialize_with = "one_or_many", skip_serializing_if = "Vec::is_empty")]
    pub parents: Vec<String>,
    /// Fields that it lacks, all of them.
    #[serde(deserialize_with = "one_or_many", skip_serializing_if = "Vec::is_empty")]
    pub without: Vec<String>,
}

fn one_or_many<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Vec<String>, D::Error> {
    #[derive(Deserialize)]
    #[serde(untagged, expecting = "expected a text or a list of texts")]
    enum Values {
        One(String),
        Many(Vec<String>),
    }
    Ok(match Values::deserialize(deserializer)? {
        Values::One(value) => vec![value],
        Values::Many(values) => values,
    })
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct OperationRef {
    pub index: usize,
    pub name: String,
    #[serde(flatten)]
    pub target: OperationTarget,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged, deny_unknown_fields)]
pub enum OperationTarget {
    Filter { r#where: DocumentFilter },
    Id {
        #[serde(deserialize_with = "Deserialize::deserialize")]
        id: Option<String>,
    },
}

impl OperationRef {
    pub fn for_id(index: usize, name: &str, id: Option<&str>) -> Self {
        Self { index, name: name.into(), target: OperationTarget::Id { id: id.map(str::to_owned) } }
    }

    pub fn for_filter(index: usize, name: &str, filter: &DocumentFilter) -> Self {
        Self { index, name: name.into(), target: OperationTarget::Filter { r#where: filter.clone() } }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct DiagnosticDetails {
    /// Original error code when the finding has been deferred as a migration.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub code: Option<String>,
    #[serde(flatten)]
    pub data: Option<DiagnosticData>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged, deny_unknown_fields)]
pub enum DiagnosticData {
    Conflict { expected: String, actual: Option<String> },
    HashMismatch { declared: String, actual: String, file: String, recovery: [String; 2] },
    Placement {
        // Both keys are present even when null. An empty object is not a placement.
        #[serde(deserialize_with = "Deserialize::deserialize")]
        parent: Option<String>,
        #[serde(deserialize_with = "Deserialize::deserialize")]
        file: Option<String>,
    },
    ChildPlacements { child: String, parents: [String; 2] },
    MissingChild { parent: String, target: String },
    ContainmentCycle { cycle: Vec<String> },
    ChildType {
        parent: String,
        allowed_children: Vec<String>,
        #[serde(rename = "type")]
        kind: String,
    },
    Reference { target: String },
    Check {
        check: String,
        when_field: Option<String>,
        #[serde(skip_serializing_if = "Option::is_none")]
        field: Option<String>,
        strategy: String,
    },
    AckLimit { requested: usize, limit: u64 },
    AckUnresolved { unresolved: Vec<String> },
    AckMissing { children: usize, incoming: usize, reason: String },
    AckStale { pending_dependencies: Vec<String>, ack: Option<String>, subtree_hash: String },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Diagnostic {
    pub code: String,
    pub severity: Severity,
    pub message: String,
    pub file: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub span: Option<Span>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub line: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub column: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub node: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub field: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub operation: Option<OperationRef>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub details: Option<DiagnosticDetails>,
}

impl Diagnostic {
    pub fn error(
        code: impl Into<String>,
        message: impl Into<String>,
        file: impl Into<String>,
    ) -> Self {
        Self {
            code: code.into(),
            severity: Severity::Error,
            message: message.into(),
            file: file.into(),
            span: None,
            line: None,
            column: None,
            node: None,
            field: None,
            operation: None,
            details: None,
        }
    }

    pub fn warning(
        code: impl Into<String>,
        message: impl Into<String>,
        file: impl Into<String>,
    ) -> Self {
        Self {
            severity: Severity::Warning,
            ..Self::error(code, message, file)
        }
    }

    pub fn at_span(mut self, span: Span) -> Self {
        self.span = Some(span);
        self
    }

    pub fn at_line_col(mut self, line: usize, column: usize) -> Self {
        self.line = Some(line);
        self.column = Some(column);
        self
    }

    pub fn on_node(mut self, node: impl Into<String>) -> Self {
        self.node = Some(node.into());
        self
    }

    pub fn on_field(mut self, field: impl Into<String>) -> Self {
        self.field = Some(field.into());
        self
    }

    pub fn with_details(mut self, data: DiagnosticData) -> Self {
        self.details = Some(DiagnosticDetails { code: None, data: Some(data) });
        self
    }

    pub fn detail_data(&self) -> Option<&DiagnosticData> {
        self.details.as_ref()?.data.as_ref()
    }
}

/// Compute 1-based line and column for a byte offset in UTF-8 text.
pub fn line_col(text: &str, offset: usize) -> (usize, usize) {
    let upto = offset.min(text.len());
    let mut line = 1usize;
    let mut col = 1usize;
    for (idx, ch) in text.char_indices() {
        if idx >= upto {
            break;
        }
        if ch == '\n' {
            line += 1;
            col = 1;
        } else {
            col += 1;
        }
    }
    (line, col)
}

/// A text whose lines were located once, to look up many positions in it.
pub struct LineIndex<'a> {
    text: &'a str,
    starts: Vec<usize>,
}

impl<'a> LineIndex<'a> {
    pub fn new(text: &'a str) -> Self {
        let after_breaks = text.match_indices('\n').map(|(offset, _)| offset + 1);
        Self {
            text,
            starts: std::iter::once(0).chain(after_breaks).collect(),
        }
    }

    /// The same as [`line_col`].
    pub fn line_col(&self, offset: usize) -> (usize, usize) {
        let offset = offset.min(self.text.len());
        let line = self.starts.partition_point(|start| *start <= offset);
        let start = self.starts[line - 1];
        (line, line_col(&self.text[start..], offset - start).1)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_index_finds_the_same_positions_as_a_scan() {
        for text in ["", "a", "\n", "é\r\nñandú\n\n日本\n", "no break"] {
            let index = LineIndex::new(text);
            for offset in 0..text.len() + 2 {
                assert_eq!(index.line_col(offset), line_col(text, offset), "{text:?} {offset}");
            }
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RefValue {
    pub id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub role: Option<String>,
    pub span: Span,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Value {
    String { value: String },
    Bare { value: String },
    Ref {
        id: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        role: Option<String>,
    },
    Prose { value: String },
}

impl Value {
    pub fn as_display(&self) -> String {
        match self {
            Value::String { value } => value.clone(),
            Value::Bare { value } => value.clone(),
            Value::Ref { id, role } => match role {
                Some(role) => format!("@{id} as {role}"),
                None => format!("@{id}"),
            },
            Value::Prose { value } => value.clone(),
        }
    }

    pub fn ref_parts(&self) -> Option<(&str, Option<&str>)> {
        match self {
            Value::Ref { id, role } => Some((id.as_str(), role.as_deref())),
            _ => None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Field {
    pub key: String,
    pub value: Value,
    pub span: Span,
    pub key_span: Span,
    pub value_span: Span,
}

/// A canonical type reference written in a `_type` composition header.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TypeRef {
    pub name: String,
    pub span: Span,
}

/// A file-local `use` import declared before the root node.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Import {
    pub path: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub alias: Option<String>,
    pub span: Span,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Node {
    pub kind: String,
    pub id: String,
    /// Composition components of a `_type` declaration (canonical names).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub components: Vec<TypeRef>,
    pub span: Span,
    pub header_span: Span,
    pub fields: Vec<Field>,
    pub children: Vec<Node>,
    pub file: String,
}

/// A parsed `.dall` file: file-local imports plus its top-level nodes.
///
/// `root` is the first top-level node (kept as a convenience and for
/// compatibility with single-root documents); `extra_roots` holds any
/// additional top-level aggregates in file order.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ParsedFile {
    pub imports: Vec<Import>,
    pub root: Node,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub extra_roots: Vec<Node>,
}

impl ParsedFile {
    /// All top-level nodes in file order.
    pub fn roots(&self) -> impl Iterator<Item = &Node> {
        std::iter::once(&self.root).chain(self.extra_roots.iter())
    }

    /// Mutable access to all top-level nodes in file order.
    pub fn roots_mut(&mut self) -> impl Iterator<Item = &mut Node> {
        std::iter::once(&mut self.root).chain(self.extra_roots.iter_mut())
    }

    /// Consume the file and return its top-level nodes in file order.
    pub fn into_roots(self) -> Vec<Node> {
        let mut out = Vec::with_capacity(1 + self.extra_roots.len());
        out.push(self.root);
        out.extend(self.extra_roots);
        out
    }
}

impl Node {
    /// A slot in a physical file. The project resolves it to the actual node
    /// before validation, queries, and hashing. `_child` cannot be a user kind.
    pub fn child_link(id: String, file: String, span: Span) -> Self {
        Self {
            kind: "_child".into(),
            id,
            file,
            span,
            header_span: span,
            components: Vec::new(),
            fields: Vec::new(),
            children: Vec::new(),
        }
    }

    pub fn is_child_link(&self) -> bool {
        self.kind == "_child"
    }

    /// All nodes in pre-order (root first, then children).
    pub fn walk<'a>(&'a self, out: &mut Vec<&'a Node>) {
        let mut stack = vec![self];
        while let Some(node) = stack.pop() {
            if node.is_child_link() {
                continue;
            }
            out.push(node);
            for child in node.children.iter().rev() {
                stack.push(child);
            }
        }
    }

    pub fn find(&self, id: &str) -> Option<&Node> {
        let mut stack = vec![self];
        while let Some(node) = stack.pop() {
            if node.is_child_link() {
                continue;
            }
            if node.id == id {
                return Some(node);
            }
            for child in node.children.iter().rev() {
                stack.push(child);
            }
        }
        None
    }

    pub fn parent_of(&self, id: &str) -> Option<&Node> {
        let mut stack: Vec<(&Node, Option<&Node>)> = vec![(self, None)];
        while let Some((node, parent)) = stack.pop() {
            if let Some(parent) = parent {
                if node.id == id {
                    return Some(parent);
                }
            }
            for child in node.children.iter().rev() {
                stack.push((child, Some(node)));
            }
        }
        None
    }
}
