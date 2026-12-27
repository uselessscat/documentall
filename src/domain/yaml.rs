//! YAML document syntax. Read events before YAML scalar type resolution so
//! the spelling and kind of each Documentall value remain available.

use std::borrow::Cow;
use std::collections::BTreeMap;
use std::fmt::Write;

use saphyr_parser::{Event, Marker, Parser, ScalarStyle, Span as YamlSpan, StrInput};

use super::format::{
    canonical_prose_content, ordered_fields, render_bare, render_ref, render_string,
};
use super::model::{line_col, Diagnostic, Field, Import, Node, ParsedFile, Span, Value};
use super::syntax::{
    is_bare_value, is_canonical_name, is_instance_id, is_user_name_segment, MAX_DEPTH,
    PROFILE_KINDS, RESERVED_DOC_FIELDS, RESERVED_NAMESPACE,
};

// YAML adds a sequence and a mapping for each level of document nesting.
const MAX_YAML_DEPTH: usize = 2 * MAX_DEPTH + 5;
const OFFSET_INTERVAL: usize = 128;

struct Item<'a> {
    value: Yaml<'a>,
    span: Span,
}

type Mapping<'a> = BTreeMap<Cow<'a, str>, (Span, Item<'a>)>;

enum Yaml<'a> {
    Scalar(Cow<'a, str>, ScalarStyle),
    Sequence(Vec<Item<'a>>),
    Mapping(Mapping<'a>),
}

#[derive(Debug)]
struct Error {
    code: &'static str,
    message: String,
    span: Span,
}

impl Error {
    fn new(code: &'static str, message: impl Into<String>, span: Span) -> Self {
        Self {
            code,
            message: message.into(),
            span,
        }
    }

    fn syntax(message: impl Into<String>, span: Span) -> Self {
        Self::new("E-SYNTAX", message, span)
    }

    fn diagnostic(self, path: &str, text: &str) -> Diagnostic {
        let (line, column) = line_col(text, self.span.start);
        Diagnostic::error(self.code, self.message, path)
            .at_span(self.span)
            .at_line_col(line, column)
    }
}

impl<'a> Item<'a> {
    fn scalar(self, name: &str) -> Result<Cow<'a, str>, Error> {
        match self.value {
            Yaml::Scalar(
                text,
                ScalarStyle::Plain | ScalarStyle::SingleQuoted | ScalarStyle::DoubleQuoted,
            ) => Ok(text),
            _ => Err(Error::syntax(
                format!("'{name}' must be a single-line scalar"),
                self.span,
            )),
        }
    }

    fn sequence(self, name: &str) -> Result<Vec<Self>, Error> {
        match self.value {
            Yaml::Sequence(items) => Ok(items),
            _ => Err(Error::syntax(
                format!("'{name}' must be a sequence"),
                self.span,
            )),
        }
    }

    fn mapping(self, name: &str) -> Result<Mapping<'a>, Error> {
        match self.value {
            Yaml::Mapping(entries) => Ok(entries),
            _ => Err(Error::syntax(
                format!("'{name}' must be a mapping"),
                self.span,
            )),
        }
    }
}

struct Reader<'a> {
    parser: Parser<'a, StrInput<'a>>,
    text: &'a str,
    // Parser markers count characters. Use sparse checkpoints for byte spans.
    offsets: Vec<usize>,
}

impl<'a> Reader<'a> {
    fn new(text: &'a str) -> Self {
        let offsets = if text.is_ascii() {
            Vec::new()
        } else {
            text.char_indices()
                .step_by(OFFSET_INTERVAL)
                .map(|(offset, _)| offset)
                .collect()
        };
        Self {
            parser: Parser::new_from_str(text),
            text,
            offsets,
        }
    }

    fn offset(&self, marker: Marker) -> usize {
        let index = marker.index();
        if self.offsets.is_empty() {
            return index.min(self.text.len());
        }
        let Some(&start) = self.offsets.get(index / OFFSET_INTERVAL) else {
            return self.text.len();
        };
        self.text[start..]
            .char_indices()
            .nth(index % OFFSET_INTERVAL)
            .map_or(self.text.len(), |(offset, _)| start + offset)
    }

    fn next(&mut self) -> Result<(Event<'a>, Span), Error> {
        match self.parser.next_event() {
            Some(Ok((event, YamlSpan { start, end }))) => {
                let start = self.offset(start);
                Ok((event, Span::new(start, self.offset(end).max(start))))
            }
            Some(Err(error)) => {
                let offset = self.offset(*error.marker());
                Err(Error::syntax(error.info(), Span::new(offset, offset)))
            }
            None => Err(Error::syntax(
                "unexpected end of YAML",
                Span::new(self.text.len(), self.text.len()),
            )),
        }
    }

    /// The parser ends a collection in block style where the next token starts,
    /// so it ends with its last item instead.
    fn is_flow(&self, span: Span) -> bool {
        self.text[span.start..].starts_with(['[', '{'])
    }

    fn item(
        &mut self,
        (event, mut span): (Event<'a>, Span),
        depth: usize,
    ) -> Result<Item<'a>, Error> {
        if depth > MAX_YAML_DEPTH {
            return Err(Error::new(
                "E-DEPTH",
                "maximum YAML nesting depth exceeded",
                span,
            ));
        }
        let value = match event {
            Event::Scalar(value, style, 0, None) => {
                if matches!(style, ScalarStyle::Literal | ScalarStyle::Folded) {
                    span.end = span.start + self.text[span.start..span.end].trim_end().len();
                }
                Yaml::Scalar(value, style)
            }
            Event::SequenceStart(0, None) => {
                let mut items = Vec::new();
                loop {
                    let next = self.next()?;
                    if next.0 == Event::SequenceEnd {
                        if self.is_flow(span) {
                            span.end = next.1.end;
                        }
                        break;
                    }
                    let item = self.item(next, depth + 1)?;
                    span.end = item.span.end;
                    items.push(item);
                }
                Yaml::Sequence(items)
            }
            Event::MappingStart(0, None) => {
                let mut entries = BTreeMap::new();
                loop {
                    let next = self.next()?;
                    let key_span = next.1;
                    if next.0 == Event::MappingEnd {
                        if self.is_flow(span) {
                            span.end = key_span.end;
                        }
                        break;
                    }
                    let key = self.item(next, depth + 1)?.scalar("mapping key")?;
                    if entries.contains_key(&key) {
                        return Err(Error::syntax(
                            format!("duplicate mapping key '{key}'"),
                            key_span,
                        ));
                    }
                    let next = self.next()?;
                    let item = self.item(next, depth + 1)?;
                    span.end = item.span.end;
                    entries.insert(key, (key_span, item));
                }
                Yaml::Mapping(entries)
            }
            Event::Scalar(..)
            | Event::SequenceStart(..)
            | Event::MappingStart(..)
            | Event::Alias(_) => {
                return Err(Error::syntax(
                    "YAML anchors, aliases, and tags are unsupported",
                    span,
                ));
            }
            _ => return Err(Error::syntax("expected a YAML value", span)),
        };
        Ok(Item { value, span })
    }

    fn file(mut self, path: &str) -> Result<ParsedFile, Error> {
        self.next()?; // StreamStart
        let (start, span) = self.next()?;
        if !matches!(start, Event::DocumentStart(_)) {
            return Err(Error::syntax("expected a YAML document", span));
        }
        let first = self.next()?;
        let file = self.item(first, 0)?;
        self.next()?; // DocumentEnd
        let (end, span) = self.next()?;
        if end != Event::StreamEnd {
            return Err(Error::syntax("expected one YAML document per file", span));
        }
        let span = file.span;
        let mut file = file.mapping("YAML file")?;
        let imports = if let Some((_, imports)) = file.remove("imports") {
            imports
                .sequence("imports")?
                .into_iter()
                .map(parse_import)
                .collect::<Result<_, _>>()?
        } else {
            Vec::new()
        };
        let documents = required(&mut file, "documents", span)?;
        let span = documents.span;
        let mut documents = documents.sequence("documents")?.into_iter();
        let root = documents
            .next()
            .ok_or_else(|| Error::syntax("'documents' must contain at least one node", span))?;
        reject_unknown(file)?;
        Ok(ParsedFile {
            imports,
            root: parse_node(path, root, 0)?,
            extra_roots: documents
                .map(|node| parse_node(path, node, 0))
                .collect::<Result<_, _>>()?,
        })
    }
}

pub(super) fn parse(path: &str, text: &str) -> Result<ParsedFile, Diagnostic> {
    if text.starts_with('\u{feff}') {
        return Err(
            Error::new("E-BOM", "BOM U+FEFF is unsupported", Span::new(0, 3))
                .diagnostic(path, text),
        );
    }
    if let Some(offset) = text.find('\0') {
        return Err(Error::syntax(
            "YAML source contains a NUL byte",
            Span::new(offset, offset + 1),
        )
        .diagnostic(path, text));
    }
    Reader::new(text)
        .file(path)
        .map_err(|error| error.diagnostic(path, text))
}

fn required<'a>(map: &mut Mapping<'a>, key: &str, span: Span) -> Result<Item<'a>, Error> {
    map.remove(key)
        .map(|(_, item)| item)
        .ok_or_else(|| Error::syntax(format!("missing '{key}'"), span))
}

fn reject_unknown(map: Mapping<'_>) -> Result<(), Error> {
    if let Some((key, (span, _))) = map.into_iter().min_by_key(|(_, (span, _))| span.start) {
        return Err(Error::syntax(format!("unknown key '{key}'"), span));
    }
    Ok(())
}

fn parse_import(item: Item<'_>) -> Result<Import, Error> {
    let span = item.span;
    let text = item.scalar("import")?;
    let mut words = text.split_whitespace();
    let path = words.next().unwrap_or_default();
    let alias = match (words.next(), words.next(), words.next()) {
        (None, None, None) => None,
        (Some("as"), Some(alias), None) if is_user_name_segment(alias) => Some(alias.to_owned()),
        _ => {
            return Err(Error::syntax(
                "expected an import path with an optional 'as <alias>'",
                span,
            ))
        }
    };
    if !is_canonical_name(path) {
        return Err(Error::syntax("invalid import path", span));
    }
    Ok(Import {
        path: path.to_owned(),
        alias,
        span,
    })
}

fn checked_id(item: Item<'_>, name: &str) -> Result<String, Error> {
    let span = item.span;
    let value = item.scalar(name)?;
    if !is_instance_id(&value) {
        let code = if value.starts_with('_') {
            "E-RESERVED-NAME"
        } else {
            "E-SYNTAX"
        };
        return Err(Error::new(code, format!("invalid {name} '{value}'"), span));
    }
    Ok(value.into_owned())
}

fn parse_node(path: &str, item: Item<'_>, depth: usize) -> Result<Node, Error> {
    let span = item.span;
    if depth >= MAX_DEPTH {
        return Err(Error::new(
            "E-DEPTH",
            format!("maximum nesting depth exceeded ({MAX_DEPTH})"),
            span,
        ));
    }
    let mut map = item.mapping("document node")?;
    if depth > 0 {
        if let Some((_, child)) = map.remove("_child") {
            reject_unknown(map)?;
            return Ok(Node::child_link(checked_id(child, "child ID")?, path.to_owned(), span));
        }
    }
    let kind = required(&mut map, "type", span)?;
    let kind_span = kind.span;
    let kind = kind.scalar("type")?;
    if PROFILE_KINDS.contains(&kind.as_ref()) {
        return Err(Error::syntax(
            "profile definitions must be declared in .dall files",
            kind_span,
        ));
    }
    if !is_canonical_name(&kind) {
        let reserved = kind
            .split("::")
            .any(|segment| segment.starts_with('_') && segment != RESERVED_NAMESPACE);
        let code = if reserved {
            "E-RESERVED-NAME"
        } else {
            "E-SYNTAX"
        };
        return Err(Error::new(
            code,
            format!("invalid document type '{kind}'"),
            kind_span,
        ));
    }
    let id = required(&mut map, "id", span)?;
    let header_span = Span::new(
        kind_span.start.min(id.span.start),
        kind_span.end.max(id.span.end),
    );
    let id = checked_id(id, "node ID")?;

    let fields = if let Some((_, fields)) = map.remove("fields") {
        parse_fields(fields)?
    } else {
        Vec::new()
    };
    let children = if let Some((_, children)) = map.remove("children") {
        children
            .sequence("children")?
            .into_iter()
            .map(|child| parse_node(path, child, depth + 1))
            .collect::<Result<_, _>>()?
    } else {
        Vec::new()
    };
    reject_unknown(map)?;
    Ok(Node {
        kind: kind.into_owned(),
        id,
        components: Vec::new(),
        span,
        header_span,
        fields,
        children,
        file: path.to_owned(),
    })
}

fn parse_fields(item: Item<'_>) -> Result<Vec<Field>, Error> {
    let mut entries: Vec<_> = item.mapping("fields")?.into_iter().collect();
    entries.sort_by_key(|(_, (span, _))| span.start);
    let mut fields = Vec::new();
    for (key, (key_span, item)) in entries {
        if !is_user_name_segment(&key) && !RESERVED_DOC_FIELDS.contains(&key.as_ref()) {
            let code = if key.starts_with('_') {
                "E-RESERVED-NAME"
            } else {
                "E-SYNTAX"
            };
            return Err(Error::new(
                code,
                format!("invalid field name '{key}'"),
                key_span,
            ));
        }
        let values = match item.value {
            Yaml::Sequence(values) => {
                if values.is_empty() {
                    return Err(Error::syntax(
                        "a repeated field needs at least one value",
                        item.span,
                    ));
                }
                values
            }
            _ => vec![item],
        };
        for item in values {
            let value_span = item.span;
            let value = parse_value(item)?;
            fields.push(Field {
                key: key.to_string(),
                value,
                span: Span::new(key_span.start, value_span.end),
                key_span,
                value_span,
            });
        }
    }
    Ok(fields)
}

fn parse_value(item: Item<'_>) -> Result<Value, Error> {
    let span = item.span;
    match item.value {
        Yaml::Scalar(value, ScalarStyle::Plain) if is_bare_value(&value) => Ok(Value::Bare {
            value: value.into_owned(),
        }),
        Yaml::Scalar(_, ScalarStyle::Plain) => Err(Error::syntax(
            "invalid bare scalar; use quotes for strings or a block for prose",
            span,
        )),
        Yaml::Scalar(value, ScalarStyle::SingleQuoted | ScalarStyle::DoubleQuoted) => {
            if value.contains(['\r', '\n']) {
                return Err(Error::syntax(
                    "string value cannot contain line breaks; use a block for prose",
                    span,
                ));
            }
            Ok(Value::String {
                value: value.into_owned(),
            })
        }
        Yaml::Scalar(value, ScalarStyle::Literal | ScalarStyle::Folded) => Ok(Value::Prose {
            value: canonical_prose_content(&value),
        }),
        Yaml::Mapping(mut map) => {
            let id = checked_id(required(&mut map, "ref", span)?, "reference ID")?;
            let role = map
                .remove("role")
                .map(|(_, role)| checked_id(role, "reference role"))
                .transpose()?;
            reject_unknown(map)?;
            Ok(Value::Ref { id, role })
        }
        Yaml::Sequence(_) => Err(Error::syntax("field sequences cannot be nested", span)),
    }
}

pub(super) fn serialize(file: &ParsedFile) -> Result<String, String> {
    let mut out = String::new();
    if !file.imports.is_empty() {
        let mut imports: Vec<_> = file.imports.iter().collect();
        imports.sort_by(|a, b| (&a.path, &a.alias).cmp(&(&b.path, &b.alias)));
        out.push_str("imports:\n");
        for import in imports {
            write!(out, "  - {}", import.path).unwrap();
            if let Some(alias) = &import.alias {
                write!(out, " as {alias}").unwrap();
            }
            out.push('\n');
        }
    }
    out.push_str("documents:\n");
    for node in file.roots() {
        write_node(&mut out, node, 2)?;
    }
    Ok(out)
}

fn write_node(out: &mut String, node: &Node, depth: usize) -> Result<(), String> {
    let indent = " ".repeat(depth);
    if node.is_child_link() {
        writeln!(out, "{indent}- _child: {}", plain_id(&node.id)).unwrap();
        return Ok(());
    }
    writeln!(
        out,
        "{indent}- type: {}\n{indent}  id: {}",
        node.kind,
        plain_id(&node.id)
    )
    .unwrap();
    if !node.fields.is_empty() {
        writeln!(out, "{indent}  fields:").unwrap();
        for group in ordered_fields(node).chunk_by(|a, b| a.key == b.key) {
            let first = group[0];
            write!(out, "{indent}    {}:", first.key).unwrap();
            let in_field = |message| format!("Field '{}' of '{}': {message}", first.key, node.id);
            if group.len() == 1 {
                write_value(out, &first.value, depth + 4).map_err(in_field)?;
            } else {
                out.push('\n');
                for field in group {
                    write!(out, "{indent}      -").unwrap();
                    write_value(out, &field.value, depth + 6).map_err(in_field)?;
                }
            }
        }
    }
    if !node.children.is_empty() {
        writeln!(out, "{indent}  children:").unwrap();
        for child in &node.children {
            write_node(out, child, depth + 4)?;
        }
    }
    Ok(())
}

/// YAML reads a lone `-` as a sequence entry, so that ID needs quotes.
fn plain_id(id: &str) -> &str {
    if id == "-" {
        "\"-\""
    } else {
        id
    }
}

fn write_value(out: &mut String, value: &Value, indent: usize) -> Result<(), String> {
    out.push(' ');
    match value {
        Value::String { value } => {
            let quoted = render_string(value)?;
            for ch in quoted.chars() {
                if ch.is_control() || ch == '\u{feff}' {
                    write!(out, "\\u{:04x}", u32::from(ch)).unwrap();
                } else {
                    out.push(ch);
                }
            }
            out.push('\n');
        }
        // Quotes would turn it into a string.
        Value::Bare { value } if value == "-" => {
            return Err("a YAML document cannot hold the bare value '-'; use a string".to_owned());
        }
        Value::Bare { value } => writeln!(out, "{}", render_bare(value)?).unwrap(),
        Value::Ref { id, role } => {
            render_ref(id, role.as_deref())?;
            write!(out, "{{ref: {}", plain_id(id)).unwrap();
            if let Some(role) = role {
                write!(out, ", role: {}", plain_id(role)).unwrap();
            }
            out.push_str("}\n");
        }
        Value::Prose { value } => {
            // Blocks have no escapes for the characters that YAML forbids.
            if let Some(ch) = value.chars().find(|ch| matches!(ch, '\0' | '\u{feff}')) {
                return Err(format!(
                    "the prose of a YAML document cannot contain the character U+{:04X}",
                    u32::from(ch)
                ));
            }
            let text = canonical_prose_content(value);
            out.push_str("|2+\n");
            let indent = " ".repeat(indent + 2);
            for line in text.split_terminator('\n') {
                if !line.is_empty() {
                    out.push_str(&indent);
                    out.push_str(line);
                }
                out.push('\n');
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read_back(value: &Value) -> Result<Value, String> {
        let mut out = "documents:\n  - type: t\n    id: A\n    fields:\n      f:".to_owned();
        write_value(&mut out, value, 6)?;
        let file = parse("a.dall.yml", &out).map_err(|error| error.message)?;
        Ok(file.root.fields[0].value.clone())
    }

    /// Whatever is written is read back the same, or is refused when writing.
    #[test]
    fn every_character_survives_or_is_refused_before_writing() {
        // Everything with a special role in YAML, and a sample of the rest.
        let special = ('\0'..='\u{2fff}').chain('\u{fe00}'..='\u{ffff}');
        for ch in special.chain(('\u{3000}'..=char::MAX).step_by(997)) {
            if ch != '\n' && ch != '\r' {
                for value in [ch.to_string(), format!("a{ch}b"), format!(" {ch} ")] {
                    let value = Value::String { value };
                    assert_eq!(read_back(&value).as_ref(), Ok(&value), "{ch:?}");
                }
            }
            for text in [format!("{ch}\n"), format!("a{ch}b\n"), format!("\n {ch}\n\n")] {
                let value = Value::Prose {
                    value: canonical_prose_content(&text),
                };
                let result = read_back(&value);
                if matches!(ch, '\0' | '\u{feff}') {
                    assert!(result.unwrap_err().contains("cannot contain"), "{ch:?}");
                } else {
                    assert_eq!(result.as_ref(), Ok(&value), "{ch:?}");
                }
            }
        }
    }

    #[test]
    fn a_node_ends_where_its_text_does() {
        let text = "documents:
  - type: note
    id: A
    fields:
      text: |
        é
        end of A

  # about B
  - type: note
    id: B
    children:
      - type: note
        id: C
  # about D
  - {type: note, id: D}
# the end
";
        let file = parse("a.dall.yml", text).unwrap();
        let roots: Vec<_> = file.roots().collect();
        for (node, last) in [
            (roots[0], "end of A"),
            (roots[1], "id: C"),
            (&roots[1].children[0], "id: C"),
            (roots[2], "id: D}"),
        ] {
            let source = &text[node.span.start..node.span.end];
            assert!(source.trim_start_matches('{').starts_with("type: note"), "{source}");
            assert!(source.ends_with(last), "{source}");
        }
    }
}
