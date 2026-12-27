//! Strict parser for the documentall v2 syntax.
//!
//! Internally the source is tokenized with `logos`, then parsed by recursive
//! descent into a lossless `rowan` CST (every byte of the input, including
//! whitespace, CRLF and raw prose, is present in the tree). Semantic spans are
//! byte ranges over the original UTF-8 source.
//!
//! Parsing is strict: the first error is returned as a single diagnostic and
//! no partial model is produced.
//!
//! ## v2 grammar summary
//!
//! ```text
//! file        := import* node
//! import      := "use" ws qualified-name [ ws "as" ws alias ] newline
//! node        := header body
//! header      := kind ws name [ ws "+" ws type-ref+ ] ws "{"
//! kind        := qualified-name | profile-kind
//! name        := id (documents) | qualified-name (_type) | field-key (_field/_check)
//! body        := ( field | node | "}" )*
//! field       := key ws? ":" ws? value
//! ```
//!
//! Reserved names: a name that starts with `_` in a name position belongs to
//! the engine. The only accepted reserved kinds are `_type`, `_field` and
//! `_check`; the only accepted reserved namespace segment is `_std`; the
//! reserved document fields are `_nid`, `_hash`, `_ack`, `_flag` and `_test`.
//! `_child: @ID` occupies a child position in a document.
//! Every other `_`-prefixed name (kind, namespace segment, type name, field
//! key, instance ID, reference role) is rejected with `E-RESERVED-NAME`.

use logos::Logos;
use rowan::{GreenNode, GreenNodeBuilder, Language};

use crate::domain::model::{
    line_col, Diagnostic, Field, Import, Node, ParsedFile, Span, TypeRef, Value,
};

const E_SYNTAX: &str = "E-SYNTAX";
const E_BOM: &str = "E-BOM";
const E_ENCODING: &str = "E-ENCODING";
const E_DEPTH: &str = "E-DEPTH";
const E_FILE_TOO_LARGE: &str = "E-FILE-TOO-LARGE";
const E_RESERVED_NAME: &str = "E-RESERVED-NAME";
const E_PROFILE_REF_NOT_ALLOWED: &str = "E-PROFILE-REF-NOT-ALLOWED";

/// Maximum supported nesting depth of node blocks.
pub const MAX_DEPTH: usize = 64;

/// Maximum supported source file size in bytes (16 MiB).
pub const MAX_FILE_BYTES: usize = 16 * 1024 * 1024;

/// Reserved profile kinds (engine-owned node kinds).
pub const PROFILE_KIND_TYPE: &str = "_type";
pub const PROFILE_KIND_FIELD: &str = "_field";
pub const PROFILE_KIND_CHECK: &str = "_check";
pub const PROFILE_KINDS: &[&str] = &[PROFILE_KIND_TYPE, PROFILE_KIND_FIELD, PROFILE_KIND_CHECK];

/// Reserved namespace root segment.
pub const RESERVED_NAMESPACE: &str = "_std";

/// Reserved document field keys.
pub const RESERVED_DOC_FIELD_NID: &str = "_nid";
pub const RESERVED_DOC_FIELD_HASH: &str = "_hash";
pub const RESERVED_DOC_FIELD_ACK: &str = "_ack";
pub const RESERVED_DOC_FIELD_FLAG: &str = "_flag";
pub const RESERVED_DOC_FIELD_TEST: &str = "_test";
pub const RESERVED_DOC_FIELDS: &[&str] = &[
    RESERVED_DOC_FIELD_NID,
    RESERVED_DOC_FIELD_HASH,
    RESERVED_DOC_FIELD_ACK,
    RESERVED_DOC_FIELD_FLAG,
    RESERVED_DOC_FIELD_TEST,
];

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

    // v2 tokens and nodes.
    ColonColon,
    UseImport,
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
            18 => SyntaxKind::ColonColon,
            19 => SyntaxKind::UseImport,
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
    // `::` wins over `:` because logos prefers the longest match.
    #[token("::")]
    ColonColon,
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
    // Identifiers, IDs, numbers and bare scalars. `:` is a separate token and
    // `::` is the namespace separator, so bare values never contain a colon.
    #[regex(r"[A-Za-z0-9_.+-]+")]
    Word,
}

impl RawToken {
    fn syntax_kind(self) -> SyntaxKind {
        match self {
            RawToken::LBrace => SyntaxKind::LBrace,
            RawToken::RBrace => SyntaxKind::RBrace,
            RawToken::ColonColon => SyntaxKind::ColonColon,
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

/// Parse raw bytes, validating size and UTF-8 first, returning the root node.
pub fn parse_bytes(path: &str, bytes: &[u8]) -> Result<Node, Vec<Diagnostic>> {
    parse_file_bytes(path, bytes).map(|file| file.root)
}

/// Parse raw bytes, validating size and UTF-8 first, returning imports + root.
pub fn parse_file_bytes(path: &str, bytes: &[u8]) -> Result<ParsedFile, Vec<Diagnostic>> {
    parse_file_str(path, decode_source(path, bytes)?)
}

pub(crate) fn decode_source<'a>(path: &str, bytes: &'a [u8]) -> Result<&'a str, Vec<Diagnostic>> {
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
    Ok(text)
}

/// Parse a document from UTF-8 text, returning only the root node.
pub fn parse_str(path: &str, text: &str) -> Result<Node, Vec<Diagnostic>> {
    parse_file_str(path, text).map(|file| file.root)
}

/// Parse a document from UTF-8 text, returning imports and the root node.
pub fn parse_file_str(path: &str, text: &str) -> Result<ParsedFile, Vec<Diagnostic>> {
    parse_cst(path, text).map(|(_, file)| file)
}

/// Parse a document and return both its lossless rowan CST and semantic model.
pub fn parse_cst(path: &str, text: &str) -> Result<(GreenNode, ParsedFile), Vec<Diagnostic>> {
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
        let diagnostic = Diagnostic::error(E_BOM, "BOM U+FEFF is not supported in v2 syntax", path)
            .at_span(Span::new(0, '\u{feff}'.len_utf8()))
            .at_line_col(1, 1);
        return Err(vec![diagnostic]);
    }

    let parser = Parser::new(path, text);
    match parser.parse_file() {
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

/// Name-position validation modes.
#[derive(Clone, Copy, PartialEq, Eq)]
enum NameMode {
    /// Canonical type/rule names: segments are `[a-z][a-z0-9_]*` or `_std`.
    Canonical,
    /// Field keys: a single `[a-z][a-z0-9_]*` segment.
    FieldKey,
    /// Bare values: any lexer word, possibly qualified with `::`.
    Bare,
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

    fn peek(&self, offset: usize) -> Option<Token> {
        self.tokens.get(self.idx + offset).copied()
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

    fn consume_spaces(&mut self) -> bool {
        let mut saw = false;
        while let Some(token) = self.current() {
            if token.kind == SyntaxKind::Whitespace {
                saw = true;
                self.bump();
            } else {
                break;
            }
        }
        saw
    }

    fn is_lower_name_segment(text: &str) -> bool {
        let bytes = text.as_bytes();
        if bytes.is_empty() || !bytes[0].is_ascii_lowercase() {
            return false;
        }
        bytes
            .iter()
            .skip(1)
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || *b == b'_')
    }

    /// Validate one name segment according to `mode`.
    fn check_name_segment(
        &self,
        token: Token,
        what: &str,
        mode: NameMode,
    ) -> Result<(), Diagnostic> {
        let text = self.tok_text(token);
        if text.is_empty() {
            return Err(self.diagnostic(
                format!("invalid {what}: expected a non-empty name segment"),
                token.start,
                token.end,
            ));
        }
        if mode == NameMode::Bare {
            return Ok(());
        }
        if let Some(rest) = text.strip_prefix('_') {
            let _ = rest;
            if mode == NameMode::Canonical && text == RESERVED_NAMESPACE {
                return Ok(());
            }
            return Err(self.diagnostic_code(
                E_RESERVED_NAME,
                format!(
                    "reserved name '{text}' in {what}: names starting with '_' belong to the engine (only the '{RESERVED_NAMESPACE}' namespace and the reserved kinds/fields are allowed)"
                ),
                token.start,
                token.end,
            ));
        }
        if !Self::is_lower_name_segment(text) {
            return Err(self.diagnostic(
                format!("invalid {what}: expected [a-z][a-z0-9_]*"),
                token.start,
                token.end,
            ));
        }
        Ok(())
    }

    /// Parse a possibly qualified name (`a`, `ns::a`, `_std::docs::a`).
    ///
    /// Segments must be adjacent (no whitespace around `::`).
    fn parse_qualified_name(
        &mut self,
        what: &str,
        mode: NameMode,
    ) -> Result<(String, Span), Diagnostic> {
        let first = match self.current() {
            Some(token) if token.kind == SyntaxKind::Word => token,
            Some(token) => {
                return Err(self.diagnostic(format!("expected {what}"), token.start, token.end));
            }
            None => {
                return Err(self.diagnostic(format!("missing {what}"), self.len(), self.len()));
            }
        };
        self.check_name_segment(first, what, mode)?;
        let start = first.start;
        let mut end = first.end;
        let mut text = String::from(self.tok_text(first));
        self.bump();

        while let Some(token) = self.current() {
            if token.kind != SyntaxKind::ColonColon {
                break;
            }
            if token.start != end {
                return Err(self.diagnostic(
                    format!("invalid {what}: '::' must not be surrounded by whitespace"),
                    token.start,
                    token.end,
                ));
            }
            let next = match self.peek(1) {
                Some(next) if next.kind == SyntaxKind::Word && next.start == token.end => next,
                _ => {
                    return Err(self.diagnostic(
                        format!("invalid {what}: expected a name segment after '::'"),
                        token.start,
                        token.end,
                    ));
                }
            };
            self.bump(); // ::
            self.check_name_segment(next, what, mode)?;
            text.push_str("::");
            text.push_str(self.tok_text(next));
            end = next.end;
            self.bump();
        }

        if mode == NameMode::FieldKey && text.contains("::") {
            return Err(self.diagnostic(
                format!("invalid {what}: field keys cannot be qualified with '::'"),
                start,
                end,
            ));
        }

        Ok((text, Span::new(start, end)))
    }

    fn check_kind(&self, kind: &str, start: usize, end: usize) -> Result<(), Diagnostic> {
        let segments: Vec<&str> = kind.split("::").collect();
        if segments.len() == 1 {
            if kind.starts_with('_') {
                if PROFILE_KINDS.contains(&kind) {
                    return Ok(());
                }
                return Err(self.diagnostic_code(
                    E_RESERVED_NAME,
                    format!(
                        "reserved node kind '{kind}': only {} may start with '_'",
                        PROFILE_KINDS.join(", ")
                    ),
                    start,
                    end,
                ));
            }
        }
        for segment in &segments {
            if segment.starts_with('_') && *segment != RESERVED_NAMESPACE {
                return Err(self.diagnostic_code(
                    E_RESERVED_NAME,
                    format!(
                        "reserved name '{segment}' in node kind '{kind}': only the '{RESERVED_NAMESPACE}' namespace may start with '_'"
                    ),
                    start,
                    end,
                ));
            }
            if *segment != RESERVED_NAMESPACE && !Self::is_lower_name_segment(segment) {
                return Err(self.diagnostic(
                    "invalid node type: expected [a-z][a-z0-9_]* segments separated by '::'",
                    start,
                    end,
                ));
            }
        }
        Ok(())
    }

    fn check_field_key(&self, token: Token) -> Result<(), Diagnostic> {
        let bytes = &self.bytes[token.start..token.end];
        if RESERVED_DOC_FIELDS
            .iter()
            .any(|reserved| bytes == reserved.as_bytes())
        {
            return Ok(());
        }
        if bytes.first() == Some(&b'_') {
            let preview = self.tok_text(token);
            return Err(self.diagnostic_code(
                E_RESERVED_NAME,
                format!(
                    "reserved field name '{preview}': only {} may start with '_'",
                    RESERVED_DOC_FIELDS.join(", ")
                ),
                token.start,
                token.end,
            ));
        }
        if !Self::is_lower_name_segment(self.tok_text(token)) {
            return Err(self.diagnostic(
                "invalid field key: expected [a-z][a-z0-9_]*",
                token.start,
                token.end,
            ));
        }
        Ok(())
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
        if bytes[0] == b'_' {
            let preview = self.tok_text(token);
            return Err(self.diagnostic_code(
                E_RESERVED_NAME,
                format!("reserved {what} '{preview}': user IDs and roles cannot start with '_'"),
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
        if bytes.ends_with(b".") {
            return Err(self.diagnostic(
                format!("invalid {what}: it cannot end with '.', which a mention takes for the end of a sentence"),
                token.end - 1,
                token.end,
            ));
        }
        Ok(())
    }

    fn parse_file(mut self) -> Result<(GreenNode, ParsedFile), Diagnostic> {
        self.builder.start_node(SyntaxKind::File.into());
        self.skip_blank_trivia();

        let mut imports = Vec::new();
        loop {
            let next = self.non_ws_index_from(self.idx);
            if next >= self.tokens.len() {
                break;
            }
            let token = self.tokens[next];
            if token.kind != SyntaxKind::Word || self.tok_text(token) != "use" {
                break;
            }
            while self.idx < next {
                self.bump();
            }
            let import = self.parse_import()?;
            imports.push(import);
            self.skip_blank_trivia();
        }

        let mut roots = Vec::new();
        loop {
            self.skip_blank_trivia();
            if self.idx >= self.tokens.len() {
                break;
            }
            roots.push(self.parse_node()?);
        }

        if roots.is_empty() {
            return Err(self.diagnostic(
                "file without root aggregate: expected 'kind ID {'",
                self.len(),
                self.len(),
            ));
        }

        self.builder.finish_node();
        let green = self.builder.finish();
        let mut iter = roots.into_iter();
        let root = iter.next().expect("non-empty roots");
        let extra_roots = iter.collect();
        Ok((
            green,
            ParsedFile {
                imports,
                root,
                extra_roots,
            },
        ))
    }

    fn parse_import(&mut self) -> Result<Import, Diagnostic> {
        let use_token = self.tokens[self.idx];
        let start = use_token.start;
        self.builder.start_node(SyntaxKind::UseImport.into());
        self.bump(); // use

        if !self.consume_spaces() {
            let (err_start, err_end) = match self.current() {
                Some(token) => (token.start, token.end),
                None => (self.len(), self.len()),
            };
            return Err(self.diagnostic("expected a space after 'use'", err_start, err_end));
        }

        let (path, path_span) = self.parse_qualified_name("import path", NameMode::Canonical)?;
        let mut end = path_span.end;
        let mut alias = None;

        let saw_space = self.consume_spaces();
        if let Some(token) = self.current() {
            if token.kind == SyntaxKind::Word && self.tok_text(token) == "as" {
                if !saw_space {
                    return Err(self.diagnostic(
                        "expected a space before 'as' in the import",
                        token.start,
                        token.end,
                    ));
                }
                self.bump(); // as
                if !self.consume_spaces() {
                    let (err_start, err_end) = match self.current() {
                        Some(token) => (token.start, token.end),
                        None => (self.len(), self.len()),
                    };
                    return Err(self.diagnostic(
                        "expected a space after 'as' in the import",
                        err_start,
                        err_end,
                    ));
                }
                let alias_token = match self.current() {
                    Some(token) if token.kind == SyntaxKind::Word => token,
                    Some(token) => {
                        return Err(self.diagnostic(
                            "expected an alias name after 'as'",
                            token.start,
                            token.end,
                        ));
                    }
                    None => {
                        return Err(self.diagnostic(
                            "missing alias after 'as' in the import",
                            self.len(),
                            self.len(),
                        ));
                    }
                };
                self.check_name_segment(alias_token, "import alias", NameMode::FieldKey)?;
                alias = Some(self.tok_text(alias_token).to_string());
                end = alias_token.end;
                self.bump(); // alias
                self.consume_spaces();
            }
        }

        match self.current() {
            Some(token) if token.kind == SyntaxKind::Newline => self.bump(),
            None => {}
            Some(token) => {
                return Err(self.diagnostic(
                    "unexpected text after the import line",
                    token.start,
                    token.end,
                ));
            }
        }

        self.builder.finish_node(); // UseImport
        Ok(Import {
            path,
            alias,
            span: Span::new(start, end),
        })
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

        self.builder.start_node(SyntaxKind::Node.into());
        self.builder.start_node(SyntaxKind::Header.into());

        if !matches!(self.current(), Some(token) if token.kind == SyntaxKind::Word) {
            let (start, end) = match self.current() {
                Some(token) => (token.start, token.end),
                None => (self.len(), self.len()),
            };
            let message = if self.current().is_some() {
                "expected a node type ([a-z][a-z0-9_]* or ns::type)"
            } else {
                "expected 'kind ID {'"
            };
            return Err(self.diagnostic(message, start, end));
        }

        let kind_start = self
            .current()
            .map(|token| token.start)
            .unwrap_or(self.len());
        // The kind is parsed permissively and validated by `check_kind`, which
        // knows about the reserved profile kinds and the `_std` namespace.
        let (kind, kind_span) = self.parse_qualified_name("node type", NameMode::Bare)?;
        self.check_kind(&kind, kind_span.start, kind_span.end)?;

        if !self.consume_spaces() {
            let (start, end) = match self.current() {
                Some(token) if token.kind != SyntaxKind::Newline => (token.start, token.end),
                _ => (kind_span.start, kind_span.end),
            };
            return Err(self.diagnostic("expected space and ID after the type", start, end));
        }

        let id = match kind.as_str() {
            PROFILE_KIND_TYPE => {
                let (name, _) = self.parse_qualified_name("type name", NameMode::Canonical)?;
                name
            }
            PROFILE_KIND_FIELD | PROFILE_KIND_CHECK => {
                let what = if kind == PROFILE_KIND_FIELD { "field name" } else { "check name" };
                let (name, _) = self.parse_qualified_name(what, NameMode::FieldKey)?;
                name
            }
            _ => {
                let id_token = match self.current() {
                    Some(token) if token.kind == SyntaxKind::Word => token,
                    Some(token) => {
                        return Err(self.diagnostic(
                            "expected the node ID",
                            token.start,
                            token.end,
                        ));
                    }
                    None => {
                        return Err(self.diagnostic("missing node ID", self.len(), self.len()));
                    }
                };
                if let Some(next) = self.peek(1) {
                    if next.kind == SyntaxKind::ColonColon && next.start == id_token.end {
                        return Err(self.diagnostic(
                            "instance IDs cannot be qualified with '::' (IDs are global and unqualified)",
                            next.start,
                            next.end,
                        ));
                    }
                }
                self.check_id_like(id_token, "ID")?;
                let id = self.tok_text(id_token).to_string();
                self.bump(); // ID
                id
            }
        };

        let mut components: Vec<TypeRef> = Vec::new();
        let mut saw_plus = false;
        loop {
            self.consume_spaces();
            let token = match self.current() {
                Some(token) => token,
                None => {
                    return Err(self.diagnostic(
                        "expected '{' at the end of the node header",
                        self.len(),
                        self.len(),
                    ));
                }
            };
            match token.kind {
                SyntaxKind::LBrace => break,
                SyntaxKind::Word if self.tok_text(token) == "+" => {
                    if kind != PROFILE_KIND_TYPE {
                        return Err(self.diagnostic(
                            "composition with '+' is only allowed in '_type' declarations",
                            token.start,
                            token.end,
                        ));
                    }
                    saw_plus = true;
                    self.bump(); // +
                }
                SyntaxKind::Word if saw_plus => {
                    let (name, span) =
                        self.parse_qualified_name("composition component", NameMode::Canonical)?;
                    components.push(TypeRef { name, span });
                }
                SyntaxKind::At if saw_plus => {
                    return Err(self.diagnostic_code(
                        E_PROFILE_REF_NOT_ALLOWED,
                        "composition components are canonical type names; '@' instance references are not allowed in profile declarations",
                        token.start,
                        token.end,
                    ));
                }
                SyntaxKind::Word => {
                    return Err(self.diagnostic(
                        "expected '+' or '{' after the node name",
                        token.start,
                        token.end,
                    ));
                }
                _ => {
                    return Err(self.diagnostic(
                        "expected '{' at the end of the node header",
                        token.start,
                        token.end,
                    ));
                }
            }
        }
        if saw_plus && components.is_empty() {
            let token = self.tokens[self.idx];
            return Err(self.diagnostic(
                "expected at least one type reference after '+'",
                token.start,
                token.end,
            ));
        }

        let brace_token = self.current().expect("brace token present");
        let brace_pos = brace_token.start;
        self.bump(); // {

        // Behind '{' only spaces/tabs until end of line, or an inline body.
        self.consume_spaces();
        if let Some(token) = self.current() {
            if token.kind == SyntaxKind::Newline {
                self.bump();
            }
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
                    components,
                    span,
                    header_span,
                    fields,
                    children,
                    file: self.path.to_string(),
                });
            }

            if first.kind == SyntaxKind::Unknown {
                let message = if self.tok_text(first) == "#" {
                    "comments are not allowed in v2 syntax"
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
                if field.key == "_child" {
                    let Value::Ref { id, role: None } = field.value else {
                        return Err(self.diagnostic(
                            "expected `_child: @ID` without a role",
                            field.span.start,
                            field.span.end,
                        ));
                    };
                    if PROFILE_KINDS.contains(&kind.as_str()) {
                        return Err(self.diagnostic(
                            "_child is only allowed in documents",
                            field.span.start,
                            field.span.end,
                        ));
                    }
                    children.push(Node::child_link(id, self.path.to_string(), field.span));
                } else {
                    fields.push(field);
                }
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
        if self.tok_text(key_token) != "_child" {
            self.check_field_key(key_token)?;
        }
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

        let (value, value_span) = match value_token.kind {
            SyntaxKind::StringLit => self.parse_string_value()?,
            SyntaxKind::At => self.parse_ref_value()?,
            SyntaxKind::Backtick => self.parse_prose_value()?,
            SyntaxKind::Word => self.parse_bare_value()?,
            SyntaxKind::Colon | SyntaxKind::ColonColon => {
                return Err(self.diagnostic(
                    "invalid value: ':' is reserved for 'key: value'; bare values cannot contain ':'",
                    value_token.start,
                    value_token.end,
                ));
            }
            SyntaxKind::Unknown => {
                let text = self.tok_text(value_token);
                if text == "#" {
                    return Err(self.diagnostic(
                        "comments are not allowed in v2 syntax",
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

        self.finish_field_line()?;
        self.builder.finish_node(); // Field

        Ok(Field {
            key,
            value,
            span: Span::new(key_span.start, value_span.end),
            key_span,
            value_span,
        })
    }

    /// Consume the tail of a field line: spaces/tabs then a newline, EOF, an
    /// inline `}` or the start of the next field/child node on the same line.
    fn finish_field_line(&mut self) -> Result<(), Diagnostic> {
        self.consume_spaces();
        match self.current() {
            None => Ok(()),
            Some(token) if token.kind == SyntaxKind::Newline => {
                self.bump();
                Ok(())
            }
            Some(token) if token.kind == SyntaxKind::RBrace => Ok(()),
            Some(token) if token.kind == SyntaxKind::Word => {
                let next = self.non_ws_index_from(self.idx + 1);
                let starts_item = next < self.tokens.len()
                    && matches!(
                        self.tokens[next].kind,
                        SyntaxKind::Colon | SyntaxKind::ColonColon
                    );
                if starts_item {
                    Ok(())
                } else {
                    Err(self.diagnostic("unexpected text after the value", token.start, token.end))
                }
            }
            Some(token) => {
                Err(self.diagnostic("unexpected text after the value", token.start, token.end))
            }
        }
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

    /// Parse a bare value: a single word, optionally qualified with `::`
    /// (adjacent segments only). Bare values never contain a single `:`.
    fn parse_bare_value(&mut self) -> Result<(Value, Span), Diagnostic> {
        let first = self.tokens[self.idx];
        let value_start = first.start;
        let mut value_end = first.end;

        self.builder.start_node(SyntaxKind::BareValue.into());
        self.bump();

        while let Some(token) = self.current() {
            if token.kind != SyntaxKind::ColonColon {
                break;
            }
            if token.start != value_end {
                self.builder.finish_node();
                return Err(self.diagnostic(
                    "invalid bare value: '::' must not be surrounded by whitespace",
                    token.start,
                    token.end,
                ));
            }
            let next = match self.peek(1) {
                Some(next) if next.kind == SyntaxKind::Word && next.start == token.end => next,
                _ => {
                    self.builder.finish_node();
                    return Err(self.diagnostic(
                        "invalid bare value: expected a segment after '::'",
                        token.start,
                        token.end,
                    ));
                }
            };
            self.bump(); // ::
            value_end = next.end;
            self.bump();
        }
        self.builder.finish_node();

        let value = Value::Bare {
            value: self.text[value_start..value_end].to_string(),
        };
        Ok((value, Span::new(value_start, value_end)))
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
        if let Some(next) = self.peek(1) {
            if next.kind == SyntaxKind::ColonColon && next.start == id_token.end {
                return Err(self.diagnostic(
                    "instance references cannot be qualified with '::' (IDs are global and unqualified)",
                    next.start,
                    next.end,
                ));
            }
        }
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
        let continuation = j < self.tokens.len()
            && !matches!(
                self.tokens[j].kind,
                SyntaxKind::Newline | SyntaxKind::RBrace
            );

        if continuation {
            let next_token = self.tokens[j];
            let starts_item = next_token.kind == SyntaxKind::Word && {
                let after = self.non_ws_index_from(j + 1);
                after < self.tokens.len()
                    && matches!(
                        self.tokens[after].kind,
                        SyntaxKind::Colon | SyntaxKind::ColonColon
                    )
            };
            if starts_item {
                // A new field or child node starts on the same line.
                self.builder.finish_node(); // RefValue
                return Ok((Value::Ref { id, role }, Span::new(start, value_end)));
            }
            if j == self.idx {
                return Err(self.diagnostic(
                    "unexpected character after the reference ID",
                    next_token.start,
                    next_token.end,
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

/// True when `text` is a valid canonical name: `_std` or `[a-z][a-z0-9_]*`
/// segments joined by `::`.
pub fn is_canonical_name(text: &str) -> bool {
    if text.is_empty() {
        return false;
    }
    text.split("::").all(|segment| {
        if segment == RESERVED_NAMESPACE {
            return true;
        }
        Parser::is_lower_name_segment(segment)
    })
}

/// True when `text` is a single `[a-z][a-z0-9_]*` segment that does not start
/// with the reserved `_` prefix.
pub fn is_user_name_segment(text: &str) -> bool {
    Parser::is_lower_name_segment(text)
}

/// True when `text` is a bare value token: `[A-Za-z0-9_.+-]+` segments joined
/// by `::` (a single `:` is never part of a bare value).
pub fn is_bare_value(text: &str) -> bool {
    if text.is_empty() {
        return false;
    }
    text.split("::").all(|segment| {
        !segment.is_empty()
            && segment
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'.' | b'+' | b'-'))
    })
}

/// True when `text` is an instance ID token that does not start with `_`. It
/// does not end with `.` either: in a text, that dot of `@ID.` is of the phrase.
pub fn is_instance_id(text: &str) -> bool {
    !text.is_empty()
        && !text.starts_with('_')
        && !text.ends_with('.')
        && text
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'.' | b'-'))
}

/// True when the first meaningful token of `text` (skipping blank trivia and
/// `use` import lines) is a reserved profile kind.
///
/// Used by the loader to classify files whose parse failed, so definition
/// files can still report profile-scoped diagnostics.
pub fn starts_with_profile_kind(text: &str) -> bool {
    let mut lexer = RawToken::lexer(text);
    let mut skipping_import = false;
    while let Some(result) = lexer.next() {
        match result {
            Ok(RawToken::Whitespace) => continue,
            Ok(RawToken::Newline) => {
                skipping_import = false;
                continue;
            }
            Ok(RawToken::Word) => {
                if skipping_import {
                    continue;
                }
                let span = lexer.span();
                let word = &text[span.start..span.end];
                if word == "use" {
                    skipping_import = true;
                    continue;
                }
                return PROFILE_KINDS.contains(&word);
            }
            _ => return false,
        }
    }
    false
}
