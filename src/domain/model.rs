//! Shared semantic model and diagnostics for documentall.

use serde::{Deserialize, Serialize};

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
    /// All nodes in pre-order (root first, then children).
    pub fn walk<'a>(&'a self, out: &mut Vec<&'a Node>) {
        let mut stack = vec![self];
        while let Some(node) = stack.pop() {
            out.push(node);
            for child in node.children.iter().rev() {
                stack.push(child);
            }
        }
    }

    pub fn find(&self, id: &str) -> Option<&Node> {
        let mut stack = vec![self];
        while let Some(node) = stack.pop() {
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
