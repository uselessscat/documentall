//! Strict parser for the documentall v0 syntax.
//!
//! Internally the source is tokenized with `logos`, then parsed by recursive
//! descent into a lossless `rowan` CST (every byte of the input, including
//! whitespace, CRLF and raw prose, is present in the tree). Semantic spans are
//! byte ranges over the original UTF-8 source.
//!
//! Parsing is strict: the first error is returned as a single diagnostic and
//! no partial model is produced.

use logos::Logos;
use rowan::{GreenNode, GreenNodeBuilder, Language};

use crate::domain::model::{line_col, Diagnostic, Field, Node, Span, Value};

const E_SYNTAX: &str = "E-SYNTAX";
const E_BOM: &str = "E-BOM";
const E_ENCODING: &str = "E-ENCODING";
const E_DEPTH: &str = "E-DEPTH";
const E_FILE_TOO_LARGE: &str = "E-FILE-TOO-LARGE";
const E_RESERVED_NAME: &str = "E-RESERVED-NAME";

/// Maximum supported nesting depth of node blocks.
pub const MAX_DEPTH: usize = 64;

/// Maximum supported source file size in bytes (16 MiB).
pub const MAX_FILE_BYTES: usize = 16 * 1024 * 1024;

/// Syntax kinds for both tokens/trivia and CST nodes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[repr(u16)]
pub enum SyntaxKind {
    // Tokens and trivia.
    LBrace = 0,
    RBrace,
    Colon,
    At,
    Backtick,
    StringLit,
    Word,
    Whitespace,
    Newline,
    Unknown,

    // Composite CST nodes.
    File,
    Node,
    Header,
    Field,
    StringValue,
    RefValue,
    BareValue,
    ProseValue,
}

impl From<SyntaxKind> for rowan::SyntaxKind {
    fn from(kind: SyntaxKind) -> Self {
        rowan::SyntaxKind(kind as u16)
    }
}

/// Rowan language marker for documentall CSTs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum DocLanguage {}

impl Language for DocLanguage {
    type Kind = SyntaxKind;

    fn kind_from_raw(raw: rowan::SyntaxKind) -> Self::Kind {
        match raw.0 {
            0 => SyntaxKind::LBrace,
            1 => SyntaxKind::RBrace,
            2 => SyntaxKind::Colon,
            3 => SyntaxKind::At,
            4 => SyntaxKind::Backtick,
            5 => SyntaxKind::StringLit,
            6 => SyntaxKind::Word,
            7 => SyntaxKind::Whitespace,
            8 => SyntaxKind::Newline,
            9 => SyntaxKind::Unknown,
            10 => SyntaxKind::File,
            11 => SyntaxKind::Node,
            12 => SyntaxKind::Header,
            13 => SyntaxKind::Field,
            14 => SyntaxKind::StringValue,
            15 => SyntaxKind::RefValue,
            16 => SyntaxKind::BareValue,
            17 => SyntaxKind::ProseValue,
            other => panic!("invalid documentall SyntaxKind: {other}"),
        }
    }

    fn kind_to_raw(kind: Self::Kind) -> rowan::SyntaxKind {
        kind.into()
    }
}

/// Basic lexical tokens recognized by the `logos` lexer.
#[derive(Logos, Debug, Clone, Copy, PartialEq, Eq)]
enum RawToken {
    #[token("{")]
    LBrace,
    #[token("}")]
    RBrace,
    #[token(":")]
    Colon,
    #[token("@")]
    At,
    #[regex(r"`+")]
    Backtick,
    // A single-line string with paired escapes. Escape validity (only \" and \\) is
    // checked by the parser so invalid escapes are reported at the backslash.
    #[regex(r#""([^"\\\r\n]|\\[^\r\n])*""#)]
    StringLit,
    #[regex(r"[ \t]+")]
    Whitespace,
    #[regex(r"\r\n|\n")]
    Newline,
    // Identifiers, IDs, numbers and bare scalars (colon is a separate token).
    #[regex(r"[A-Za-z0-9_.+-]+")]
    Word,
}

impl RawToken {
    fn syntax_kind(self) -> SyntaxKind {
        match self {
            RawToken::LBrace => SyntaxKind::LBrace,
            RawToken::RBrace => SyntaxKind::RBrace,
            RawToken::Colon => SyntaxKind::Colon,
            RawToken::At => SyntaxKind::At,
            RawToken::Backtick => SyntaxKind::Backtick,
            RawToken::StringLit => SyntaxKind::StringLit,
            RawToken::Whitespace => SyntaxKind::Whitespace,
            RawToken::Newline => SyntaxKind::Newline,
            RawToken::Word => SyntaxKind::Word,
        }
    }
}

#[derive(Debug, Clone, Copy)]
struct Token {
    kind: SyntaxKind,
    start: usize,
    end: usize,
}

/// Parse raw bytes, validating size and UTF-8 first.
pub fn parse_bytes(path: &str, bytes: &[u8]) -> Result<Node, Vec<Diagnostic>> {
    if bytes.len() > MAX_FILE_BYTES {
        let diagnostic = Diagnostic::error(
            E_FILE_TOO_LARGE,
            format!("file exceeds the maximum allowed size of {MAX_FILE_BYTES} bytes"),
            path,
        )
        .at_span(Span::new(0, 0))
        .at_line_col(1, 1);
        return Err(vec![diagnostic]);
    }
    let text = match std::str::from_utf8(bytes) {
        Ok(text) => text,
        Err(err) => {
            let start = err.valid_up_to();
            let end = match err.error_len() {
                Some(len) => (start + len).min(bytes.len()),
                None => bytes.len(),
            };
            let prefix = std::str::from_utf8(&bytes[..start]).unwrap_or("");
            let (line, column) = line_col(prefix, start);
            let diagnostic = Diagnostic::error(E_ENCODING, "file is not valid UTF-8", path)
                .at_span(Span::new(start, end.max(start)))
                .at_line_col(line, column);
            return Err(vec![diagnostic]);
        }
    };
    parse_str(path, text)
}

/// Parse a document from UTF-8 text.
pub fn parse_str(path: &str, text: &str) -> Result<Node, Vec<Diagnostic>> {
    parse_cst(path, text).map(|(_, node)| node)
}

/// Parse a document and return both its lossless rowan CST and semantic model.
pub fn parse_cst(path: &str, text: &str) -> Result<(GreenNode, Node), Vec<Diagnostic>> {
    if text.len() > MAX_FILE_BYTES {
        let diagnostic = Diagnostic::error(
            E_FILE_TOO_LARGE,
            format!("file exceeds the maximum allowed size of {MAX_FILE_BYTES} bytes"),
            path,
        )
        .at_span(Span::new(0, 0))
        .at_line_col(1, 1);
        return Err(vec![diagnostic]);
    }
    if text.starts_with('\u{feff}') {
        let diagnostic = Diagnostic::error(E_BOM, "BOM U+FEFF is not supported in v0 syntax", path)
            .at_span(Span::new(0, '\u{feff}'.len_utf8()))
            .at_line_col(1, 1);
        return Err(vec![diagnostic]);
    }

    let parser = Parser::new(path, text);
    match parser.parse_document() {
        Ok(result) => Ok(result),
        Err(diagnostic) => Err(vec![diagnostic]),
    }
}

fn lex_lossless(text: &str) -> Vec<Token> {
    let mut tokens = Vec::new();
    let mut offset = 0usize;

    while offset < text.len() {
        let rest = &text[offset..];
        let mut lexer = RawToken::lexer(rest);
        match lexer.next() {
            Some(Ok(raw)) => {
                let span = lexer.span();
                let len = span.end.saturating_sub(span.start);
                if len == 0 {
                    let char_len = rest.chars().next().map(|ch| ch.len_utf8()).unwrap_or(1);
                    tokens.push(Token {
                        kind: SyntaxKind::Unknown,
                        start: offset,
                        end: offset + char_len,
                    });
                    offset += char_len;
                } else {
                    let start = offset + span.start;
                    let end = offset + span.end;
                    tokens.push(Token {
                        kind: raw.syntax_kind(),
                        start,
                        end,
                    });
                    offset = end;
                }
            }
            Some(Err(_)) | None => {
                let char_len = rest.chars().next().map(|ch| ch.len_utf8()).unwrap_or(1);
                tokens.push(Token {
                    kind: SyntaxKind::Unknown,
                    start: offset,
                    end: offset + char_len,
                });
                offset += char_len;
            }
        }
    }

    tokens
}

struct Parser<'a> {
    path: &'a str,
    text: &'a str,
    bytes: &'a [u8],
    tokens: Vec<Token>,
    idx: usize,
    depth: usize,
    builder: GreenNodeBuilder<'static>,
}

impl<'a> Parser<'a> {
    fn new(path: &'a str, text: &'a str) -> Self {
        Self {
            path,
            text,
            bytes: text.as_bytes(),
            tokens: lex_lossless(text),
            idx: 0,
            depth: 0,
            builder: GreenNodeBuilder::new(),
        }
    }

    fn len(&self) -> usize {
        self.bytes.len()
    }

    fn diagnostic(&self, message: impl Into<String>, start: usize, end: usize) -> Diagnostic {
        self.diagnostic_code(E_SYNTAX, message, start, end)
    }

    fn diagnostic_code(
        &self,
        code: &str,
        message: impl Into<String>,
        start: usize,
        end: usize,
    ) -> Diagnostic {
        let start = start.min(self.len());
        let end = end.min(self.len()).max(start);
        let (line, column) = line_col(self.text, start);
        Diagnostic::error(code, message, self.path)
            .at_span(Span::new(start, end))
            .at_line_col(line, column)
    }

    fn current(&self) -> Option<Token> {
        self.tokens.get(self.idx).copied()
    }

    fn tok_text(&self, token: Token) -> &'a str {
        &self.text[token.start..token.end]
    }

    fn bump(&mut self) {
        let token = self.tokens[self.idx];
        let text = &self.text[token.start..token.end];
        self.builder.token(token.kind.into(), text);
        self.idx += 1;
    }

    fn char_end_at(&self, start: usize) -> usize {
        if start >= self.len() {
            return self.len();
        }
        start
            + self.text[start..]
                .chars()
                .next()
                .map(|ch| ch.len_utf8())
                .unwrap_or(0)
    }

    /// Returns `(content_end, next_line_start)` for the line starting at
    /// `line_start`. CRLF is stripped from the content range.
    fn line_bounds(&self, line_start: usize) -> (usize, usize) {
        let rest = &self.bytes[line_start.min(self.len())..];
        match rest.iter().position(|&b| b == b'\n') {
            Some(offset) => {
                let nl = line_start.min(self.len()) + offset;
                let content_end = if nl > line_start && self.bytes[nl - 1] == b'\r' {
                    nl - 1
                } else {
                    nl
                };
                (content_end, nl + 1)
            }
            None => (self.len(), self.len()),
        }
    }

    fn first_non_ws(&self, mut position: usize, end: usize) -> Option<usize> {
        while position < end {
            if !matches!(self.bytes[position], b' ' | b'\t') {
                return Some(position);
            }
            position += 1;
        }
        None
    }

    fn non_ws_index_from(&self, mut idx: usize) -> usize {
        while idx < self.tokens.len() && self.tokens[idx].kind == SyntaxKind::Whitespace {
            idx += 1;
        }
        idx
    }

    /// Consume blank lines (whitespace/newline only) and trailing whitespace at
    /// EOF as trivia in the current CST node.
    fn skip_blank_trivia(&mut self) {
        loop {
            let mut j = self.idx;
            while j < self.tokens.len() && self.tokens[j].kind == SyntaxKind::Whitespace {
                j += 1;
            }
            if j < self.tokens.len() && self.tokens[j].kind == SyntaxKind::Newline {
                while self.idx <= j {
                    self.bump();
                }
                continue;
            }
            if j == self.tokens.len() && j > self.idx {
                while self.idx < j {
                    self.bump();
                }
            }
            break;
        }
    }

    fn consume_indent(&mut self) {
        while let Some(token) = self.current() {
            if token.kind == SyntaxKind::Whitespace {
                self.bump();
            } else {
                break;
            }
        }
    }

    fn check_kind_like(&self, token: Token, what: &str) -> Result<(), Diagnostic> {
        let bytes = &self.bytes[token.start..token.end];
        if bytes.is_empty() {
            return Err(self.diagnostic(
                format!("invalid {what}: expected [a-z][a-z0-9_]*"),
                token.start,
                token.end,
            ));
        }
        if !bytes[0].is_ascii_lowercase() {
            return Err(self.diagnostic(
                format!("invalid {what}: must start with a lowercase letter ([a-z][a-z0-9_]*)"),
                token.start,
                token.start + 1,
            ));
        }
        for (i, &b) in bytes.iter().enumerate().skip(1) {
            if !(b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_') {
                return Err(self.diagnostic(
                    format!("invalid {what}: expected [a-z][a-z0-9_]*"),
                    token.start + i,
                    token.start + i + 1,
                ));
            }
        }
        Ok(())
    }

    fn check_field_key(&self, token: Token) -> Result<(), Diagnostic> {
        let bytes = &self.bytes[token.start..token.end];
        if bytes == b"_nid" || bytes == b"_hash" {
            return Ok(());
        }
        if bytes.first() == Some(&b'_') {
            let preview = self.tok_text(token);
            return Err(self.diagnostic_code(
                E_RESERVED_NAME,
                format!(
                    "reserved field name '{preview}': only '_nid' and '_hash' may start with '_'"
                ),
                token.start,
                token.end,
            ));
        }
        self.check_kind_like(token, "field key")
    }

    fn check_id_like(&self, token: Token, what: &str) -> Result<(), Diagnostic> {
        let bytes = &self.bytes[token.start..token.end];
        if bytes.is_empty() {
            return Err(self.diagnostic(
                format!("invalid {what}: expected [A-Za-z0-9_.-]+"),
                token.start,
                token.end,
            ));
        }
        for (i, &b) in bytes.iter().enumerate() {
            if !is_id_byte(b) {
                return Err(self.diagnostic(
                    format!("invalid {what}: expected [A-Za-z0-9_.-]+"),
                    token.start + i,
                    token.start + i + 1,
                ));
            }
        }
        Ok(())
    }

    fn consume_line_tail(&mut self, unexpected_message: &str) -> Result<(), Diagnostic> {
        while let Some(token) = self.current() {
            match token.kind {
                SyntaxKind::Whitespace => self.bump(),
                SyntaxKind::Newline => {
                    self.bump();
                    break;
                }
                _ => {
                    return Err(self.diagnostic(unexpected_message, token.start, token.end));
                }
            }
        }
        Ok(())
    }

    fn parse_document(mut self) -> Result<(GreenNode, Node), Diagnostic> {
        self.builder.start_node(SyntaxKind::File.into());
        self.skip_blank_trivia();

        if self.idx >= self.tokens.len() {
            return Err(self.diagnostic(
                "file without root aggregate: expected 'type ID {'",
                self.len(),
                self.len(),
            ));
        }

        let root = self.parse_node()?;

        self.skip_blank_trivia();
        if self.idx < self.tokens.len() {
            let after_indent = self.non_ws_index_from(self.idx);
            let token = if after_indent < self.tokens.len() {
                self.tokens[after_indent]
            } else {
                self.tokens[self.idx]
            };
            return Err(self.diagnostic(
                "unexpected content after the root aggregate; only one root block is allowed",
                token.start,
                token.end,
            ));
        }

        self.builder.finish_node();
        let green = self.builder.finish();
        Ok((green, root))
    }

    fn parse_node(&mut self) -> Result<Node, Diagnostic> {
        if self.depth >= MAX_DEPTH {
            let next = self.non_ws_index_from(self.idx);
            let (start, end) = match self.tokens.get(next) {
                Some(token) => (token.start, token.end),
                None => (self.len(), self.len()),
            };
            return Err(self.diagnostic_code(
                E_DEPTH,
                format!("maximum nesting depth exceeded ({MAX_DEPTH})"),
                start,
                end,
            ));
        }
        self.depth += 1;
        self.consume_indent();

        let kind_token = match self.current() {
            Some(token) if token.kind == SyntaxKind::Word => token,
            Some(token) => {
                return Err(self.diagnostic(
                    "expected a node type ([a-z][a-z0-9_]*)",
                    token.start,
                    token.end,
                ));
            }
            None => {
                return Err(self.diagnostic("expected 'type ID {'", self.len(), self.len()));
            }
        };
        self.check_kind_like(kind_token, "node type")?;
        let kind = self.tok_text(kind_token).to_string();
        let kind_start = kind_token.start;

        self.builder.start_node(SyntaxKind::Node.into());
        self.builder.start_node(SyntaxKind::Header.into());
        self.bump(); // kind

        match self.current() {
            Some(token) if token.kind == SyntaxKind::Whitespace => self.bump(),
            Some(token) => {
                return Err(self.diagnostic(
                    "expected space and ID after the type",
                    token.start,
                    token.end,
                ));
            }
            None => {
                return Err(self.diagnostic(
                    "expected space and ID after the type",
                    self.len(),
                    self.len(),
                ));
            }
        }

        let id_token = match self.current() {
            Some(token) if token.kind == SyntaxKind::Word => token,
            Some(token) => {
                return Err(self.diagnostic("expected the node ID", token.start, token.end));
            }
            None => {
                return Err(self.diagnostic("missing node ID", self.len(), self.len()));
            }
        };
        self.check_id_like(id_token, "ID")?;
        let id = self.tok_text(id_token).to_string();
        self.bump(); // ID

        while let Some(token) = self.current() {
            if token.kind == SyntaxKind::Whitespace {
                self.bump();
            } else {
                break;
            }
        }

        let brace_token = match self.current() {
            Some(token) if token.kind == SyntaxKind::LBrace => token,
            Some(token) => {
                return Err(self.diagnostic(
                    "expected '{' at the end of the node header",
                    token.start,
                    token.end,
                ));
            }
            None => {
                return Err(self.diagnostic(
                    "expected '{' at the end of the node header",
                    self.len(),
                    self.len(),
                ));
            }
        };
        let brace_pos = brace_token.start;
        self.bump(); // {

        // Behind '{' only spaces/tabs until end of line/EOF.
        while let Some(token) = self.current() {
            if token.kind == SyntaxKind::Whitespace {
                self.bump();
            } else {
                break;
            }
        }
        match self.current() {
            Some(token) if token.kind == SyntaxKind::Newline => self.bump(),
            Some(token) => {
                return Err(self.diagnostic(
                    "only spaces or tabs are allowed after '{'",
                    token.start,
                    token.end,
                ));
            }
            None => {}
        }

        let header_span = Span::new(kind_start, brace_pos + 1);
        self.builder.finish_node(); // Header

        let mut fields = Vec::new();
        let mut children = Vec::new();

        loop {
            self.skip_blank_trivia();
            if self.idx >= self.tokens.len() {
                return Err(self.diagnostic(
                    "unclosed block: missing '}'",
                    brace_pos,
                    brace_pos + 1,
                ));
            }

            let after_indent = self.non_ws_index_from(self.idx);
            if after_indent >= self.tokens.len() {
                return Err(self.diagnostic(
                    "unclosed block: missing '}'",
                    brace_pos,
                    brace_pos + 1,
                ));
            }
            let first = self.tokens[after_indent];

            if first.kind == SyntaxKind::RBrace {
                while self.idx < after_indent {
                    self.bump();
                }
                let close_pos = self.tokens[self.idx].start;
                self.bump(); // }
                loop {
                    match self.current() {
                        Some(token) if token.kind == SyntaxKind::Whitespace => self.bump(),
                        Some(token) if token.kind == SyntaxKind::Newline => {
                            self.bump();
                            break;
                        }
                        Some(token) => {
                            return Err(self.diagnostic(
                                "only spaces or tabs are allowed after '}'",
                                token.start,
                                token.end,
                            ));
                        }
                        None => break,
                    }
                }
                let span = Span::new(kind_start, close_pos + 1);
                self.builder.finish_node(); // Node
                self.depth -= 1;
                return Ok(Node {
                    kind,
                    id,
                    span,
                    header_span,
                    fields,
                    children,
                    file: self.path.to_string(),
                });
            }

            if first.kind == SyntaxKind::Unknown {
                let message = if self.tok_text(first) == "#" {
                    "comments are not allowed in v0 syntax"
                } else {
                    "unexpected character in the block body"
                };
                return Err(self.diagnostic(message, first.start, first.end));
            }

            if first.kind != SyntaxKind::Word {
                return Err(self.diagnostic(
                    "expected a field key or a child node",
                    first.start,
                    first.end,
                ));
            }

            let mut j = after_indent + 1;
            while j < self.tokens.len() && self.tokens[j].kind == SyntaxKind::Whitespace {
                j += 1;
            }
            let is_field = j < self.tokens.len() && self.tokens[j].kind == SyntaxKind::Colon;

            if is_field {
                while self.idx < after_indent {
                    self.bump();
                }
                let field = self.parse_field()?;
                fields.push(field);
            } else {
                // parse_node consumes the indentation itself under this node.
                let child = self.parse_node()?;
                children.push(child);
            }
        }
    }

    fn parse_field(&mut self) -> Result<Field, Diagnostic> {
        let key_token = match self.current() {
            Some(token) if token.kind == SyntaxKind::Word => token,
            Some(token) => {
                return Err(self.diagnostic("expected a field key", token.start, token.end));
            }
            None => {
                return Err(self.diagnostic("expected a field key", self.len(), self.len()));
            }
        };
        self.check_field_key(key_token)?;
        let key = self.tok_text(key_token).to_string();
        let key_span = Span::new(key_token.start, key_token.end);

        self.builder.start_node(SyntaxKind::Field.into());
        self.bump(); // key

        while let Some(token) = self.current() {
            if token.kind == SyntaxKind::Whitespace {
                self.bump();
            } else {
                break;
            }
        }

        match self.current() {
            Some(token) if token.kind == SyntaxKind::Colon => {}
            Some(token) => {
                return Err(self.diagnostic(
                    "expected ':' after the field key",
                    token.start,
                    token.end,
                ));
            }
            None => {
                return Err(self.diagnostic(
                    "expected ':' after the field key",
                    self.len(),
                    self.len(),
                ));
            }
        }
        self.bump(); // :

        while let Some(token) = self.current() {
            if token.kind == SyntaxKind::Whitespace {
                self.bump();
            } else {
                break;
            }
        }

        let value_token = match self.current() {
            Some(token) => token,
            None => {
                return Err(self.diagnostic("missing field value", self.len(), self.len()));
            }
        };
        if value_token.kind == SyntaxKind::Newline {
            return Err(self.diagnostic("missing field value", value_token.start, value_token.end));
        }

        let (value, value_span, unexpected_message) = match value_token.kind {
            SyntaxKind::StringLit => {
                let (value, span) = self.parse_string_value()?;
                (value, span, "unexpected text after the string")
            }
            SyntaxKind::At => {
                let (value, span) = self.parse_ref_value()?;
                (value, span, "unexpected tokens after the reference")
            }
            SyntaxKind::Backtick => {
                let (value, span) = self.parse_prose_value()?;
                (value, span, "unexpected text after the prose")
            }
            SyntaxKind::Word | SyntaxKind::Colon => {
                let (value, span) = self.parse_bare_value();
                (value, span, "unexpected text after the value")
            }
            SyntaxKind::Unknown => {
                let text = self.tok_text(value_token);
                if text == "#" {
                    return Err(self.diagnostic(
                        "comments are not allowed in v0 syntax",
                        value_token.start,
                        value_token.end,
                    ));
                }
                if text == "\"" {
                    return Err(self.diagnostic(
                        "unclosed string: missing '\"'",
                        value_token.start,
                        value_token.end,
                    ));
                }
                return Err(self.diagnostic(
                    "invalid value: expected a string, @reference, prose fence or bare scalar",
                    value_token.start,
                    value_token.end,
                ));
            }
            _ => {
                return Err(self.diagnostic(
                    "invalid value: expected a string, @reference, prose fence or bare scalar",
                    value_token.start,
                    value_token.end,
                ));
            }
        };

        self.consume_line_tail(unexpected_message)?;
        self.builder.finish_node(); // Field

        Ok(Field {
            key,
            value,
            span: Span::new(key_span.start, value_span.end),
            key_span,
            value_span,
        })
    }

    fn parse_string_value(&mut self) -> Result<(Value, Span), Diagnostic> {
        let token = match self.current() {
            Some(token) if token.kind == SyntaxKind::StringLit => token,
            _ => {
                return Err(self.diagnostic(
                    "expected a string",
                    self.current().map(|t| t.start).unwrap_or(self.len()),
                    self.current().map(|t| t.end).unwrap_or(self.len()),
                ));
            }
        };
        let inner_start = token.start + 1;
        let inner_end = token.end - 1;
        let mut decoded = String::new();
        let mut seg_start = inner_start;
        let mut i = inner_start;

        while i < inner_end {
            if self.bytes[i] == b'\\' {
                decoded.push_str(&self.text[seg_start..i]);
                if i + 1 >= inner_end {
                    return Err(self.diagnostic(
                        "incomplete escape in string",
                        i,
                        self.char_end_at(i + 1),
                    ));
                }
                match self.bytes[i + 1] {
                    b'"' => decoded.push('"'),
                    b'\\' => decoded.push('\\'),
                    _ => {
                        return Err(self.diagnostic(
                            "invalid escape: only \\\" and \\\\ are allowed in strings",
                            i,
                            self.char_end_at(i + 1),
                        ));
                    }
                }
                i += 2;
                seg_start = i;
            } else {
                i += 1;
            }
        }
        decoded.push_str(&self.text[seg_start..inner_end]);

        let value = Value::String { value: decoded };
        let value_span = Span::new(token.start, token.end);

        self.builder.start_node(SyntaxKind::StringValue.into());
        self.bump();
        self.builder.finish_node();

        Ok((value, value_span))
    }

    fn parse_bare_value(&mut self) -> (Value, Span) {
        let first = self.tokens[self.idx];
        let value_start = first.start;
        let mut value_end = first.end;

        self.builder.start_node(SyntaxKind::BareValue.into());
        while let Some(token) = self.current() {
            if matches!(token.kind, SyntaxKind::Word | SyntaxKind::Colon) {
                value_end = token.end;
                self.bump();
            } else {
                break;
            }
        }
        self.builder.finish_node();

        let value = Value::Bare {
            value: self.text[value_start..value_end].to_string(),
        };
        (value, Span::new(value_start, value_end))
    }

    fn parse_ref_value(&mut self) -> Result<(Value, Span), Diagnostic> {
        let at_token = self.tokens[self.idx];
        let start = at_token.start;

        self.builder.start_node(SyntaxKind::RefValue.into());
        self.bump(); // @

        let id_token = match self.current() {
            Some(token) if token.kind == SyntaxKind::Word => token,
            _ => {
                return Err(self.diagnostic(
                    "empty reference: expected an ID after '@'",
                    start,
                    start + 1,
                ));
            }
        };
        self.check_id_like(id_token, "reference ID")?;
        let id = self.tok_text(id_token).to_string();
        let id_end = id_token.end;
        self.bump(); // ID

        let mut role = None;
        let mut value_end = id_end;

        let mut j = self.idx;
        while j < self.tokens.len() && self.tokens[j].kind == SyntaxKind::Whitespace {
            j += 1;
        }
        let continuation = j < self.tokens.len() && self.tokens[j].kind != SyntaxKind::Newline;

        if continuation {
            if j == self.idx {
                let token = self.tokens[self.idx];
                return Err(self.diagnostic(
                    "unexpected character after the reference ID",
                    token.start,
                    token.end,
                ));
            }
            while self.idx < j {
                self.bump(); // whitespace inside the reference
            }

            let as_token = self.tokens[self.idx];
            if as_token.kind != SyntaxKind::Word || self.tok_text(as_token) != "as" {
                return Err(self.diagnostic(
                    "expected 'as <role>' or end of line after the reference",
                    as_token.start,
                    as_token.end,
                ));
            }
            self.bump(); // as

            let mut saw_space = false;
            while let Some(token) = self.current() {
                if token.kind == SyntaxKind::Whitespace {
                    saw_space = true;
                    self.bump();
                } else {
                    break;
                }
            }
            if !saw_space {
                let (start_err, end_err) = match self.current() {
                    Some(token) => (token.start, token.end),
                    None => (self.len(), self.len()),
                };
                return Err(self.diagnostic(
                    "expected space after 'as' in the reference",
                    start_err,
                    end_err,
                ));
            }

            let role_token = match self.current() {
                Some(token) if token.kind == SyntaxKind::Word => token,
                Some(token) => {
                    if token.kind == SyntaxKind::Newline {
                        return Err(self.diagnostic(
                            "missing role after 'as' in the reference",
                            as_token.start,
                            as_token.end,
                        ));
                    }
                    return Err(self.diagnostic(
                        "invalid role: expected [A-Za-z0-9_.-]+",
                        token.start,
                        token.end,
                    ));
                }
                None => {
                    return Err(self.diagnostic(
                        "missing role after 'as' in the reference",
                        as_token.start,
                        as_token.end,
                    ));
                }
            };
            self.check_id_like(role_token, "reference role")?;
            role = Some(self.tok_text(role_token).to_string());
            value_end = role_token.end;
            self.bump(); // role
        }

        self.builder.finish_node(); // RefValue
        Ok((Value::Ref { id, role }, Span::new(start, value_end)))
    }

    fn parse_prose_value(&mut self) -> Result<(Value, Span), Diagnostic> {
        let open_token = self.tokens[self.idx];
        let start = open_token.start;
        let open_end = open_token.end;
        let opening_len = open_end - start;

        if opening_len < 3 {
            return Err(self.diagnostic(
                "prose fence must open with at least 3 backticks",
                start,
                open_end,
            ));
        }

        let mut j = self.idx + 1;
        while j < self.tokens.len() && self.tokens[j].kind == SyntaxKind::Whitespace {
            j += 1;
        }
        if j >= self.tokens.len() {
            return Err(self.diagnostic(
                "unclosed prose fence: missing closing line",
                start,
                open_end,
            ));
        }
        if self.tokens[j].kind != SyntaxKind::Newline {
            let token = self.tokens[j];
            return Err(self.diagnostic(
                "unexpected text after the opening fence (info string is not allowed)",
                token.start,
                token.end,
            ));
        }

        // Contextual raw scan for the closing fence line (required by the raw
        // prose grammar; the opening fence and all surrounding tokens come from
        // the logos lexer).
        let content_start = self.tokens[j].end;
        let mut line_start = content_start;
        let mut closing: Option<(usize, usize)> = None;
        loop {
            if line_start >= self.len() {
                break;
            }
            let (line_content_end, line_next) = self.line_bounds(line_start);
            let mut b = line_start;
            while b < line_content_end && self.bytes[b] == b'`' {
                b += 1;
            }
            let run_len = b - line_start;
            if run_len >= opening_len && self.first_non_ws(b, line_content_end).is_none() {
                closing = Some((line_start, b));
                break;
            }
            if line_next <= line_start {
                break;
            }
            line_start = line_next;
        }

        let (closing_line_start, closing_backtick_end) = match closing {
            Some(found) => found,
            None => {
                return Err(self.diagnostic(
                    "unclosed prose fence: missing a closing line at column 0 with at least as many backticks as the opening",
                    start,
                    open_end,
                ));
            }
        };

        let normalized = self.text[content_start..closing_line_start]
            .replace("\r\n", "\n")
            .replace('\r', "\n");
        let value_span = Span::new(start, closing_backtick_end);

        self.builder.start_node(SyntaxKind::ProseValue.into());
        while self.idx < self.tokens.len() && self.tokens[self.idx].start < closing_backtick_end {
            self.bump();
        }
        self.builder.finish_node();

        Ok((Value::Prose { value: normalized }, value_span))
    }
}

fn is_id_byte(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_' || b == b'.' || b == b'-'
}
