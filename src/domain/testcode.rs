//! Discovery of tests in source code: the native link between code and docs.
//!
//! A test is identified by `path::name`, where `path` is relative to the
//! `root` of its strategy in `documentall.toml`. In JavaScript and TypeScript the
//! name carries the `describe` blocks around it: `outer > inner > title`.
//!
//! The digest covers the code of the test, without comments or layout, so
//! formatting never looks like a change. Commas, spaces and line breaks that
//! mean something are part of it; in doubt they are, because reading a test
//! again costs less than trusting one that changed. The derived subtree hash (`h2_`) of
//! every node that links the test includes it: changing the test makes the
//! acknowledgement stale.
//!
//! This is a scanner, not a compiler: titles must be literals, and tests that
//! are generated count once, where they are written.

use std::collections::BTreeMap;

use serde::Serialize;
use sha2::{Digest, Sha256};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Language {
    Rust,
    Script,
}

/// Language of a file that may hold tests, by its name.
pub fn language_of(path: &str) -> Option<Language> {
    let name = path.rsplit('/').next().unwrap_or(path);
    let (stem, extension) = name.rsplit_once('.')?;
    match extension {
        "rs" => Some(Language::Rust),
        "ts" | "tsx" | "mts" | "cts" | "js" | "jsx" | "mjs" | "cjs"
            if stem.ends_with(".test") || stem.ends_with(".spec") =>
        {
            Some(Language::Script)
        }
        _ => None,
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct TestCase {
    /// File, relative to the root of the tests.
    pub file: String,
    pub line: usize,
    pub digest: String,
}

/// Every discovered test by its `path::name`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct TestIndex {
    pub cases: BTreeMap<String, TestCase>,
}

impl TestIndex {
    pub fn add_file(&mut self, path: &str, source: &str) {
        let Some(language) = language_of(path) else {
            return;
        };
        let tokens = tokenize(source, language);
        let found = match language {
            Language::Rust => rust_tests(&tokens),
            Language::Script => script_tests(&tokens),
        };
        for (name, first, last) in found {
            let base = format!("{path}::{name}");
            let mut id = base.clone();
            let mut copy = 2;
            while self.cases.contains_key(&id) {
                id = format!("{base}#{copy}");
                copy += 1;
            }
            let start = tokens[first].start;
            self.cases.insert(
                id,
                TestCase {
                    file: path.to_string(),
                    line: 1 + source[..start].bytes().filter(|byte| *byte == b'\n').count(),
                    digest: digest(source, &tokens[first..=last], language),
                },
            );
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    Word,
    /// String, template, character or regular expression, delimiters included.
    Literal,
    Mark,
}

#[derive(Clone, Copy, Debug)]
struct Token<'s> {
    kind: Kind,
    text: &'s str,
    start: usize,
}

fn digest(source: &str, tokens: &[Token], language: Language) -> String {
    let mut hasher = Sha256::new();
    hasher.update(b"documentall:test:v1\0");
    for (index, token) in tokens.iter().enumerate() {
        if index > 0 && gap_matters(source, tokens, index, language) {
            hasher.update(b" \0");
        }
        // Formatters add and remove the comma before a closing bracket.
        let trailing = token.text == ","
            && tokens
                .get(index + 1)
                .is_some_and(|next| matches!(next.text, ")" | "]" | "}"));
        if trailing && !comma_matters(tokens, index, language) {
            continue;
        }
        hasher.update(token.text.replace("\r\n", "\n").as_bytes());
        hasher.update(b"\0");
    }
    hex::encode(&hasher.finalize()[..16])
}

/// Whether removing the comma before a closing bracket changes the code.
fn comma_matters(tokens: &[Token], comma: usize, language: Language) -> bool {
    if language == Language::Script {
        // `[,]` has an element and `[]` has none.
        return comma > 0 && tokens[comma - 1].text == "[";
    }
    if tokens[comma + 1].text != ")" {
        return false;
    }
    // `(1,)` is a tuple and `(1)` a number, but the arguments of a call are not.
    let mut depth = 0usize;
    let mut alone = true;
    for open in (0..comma).rev() {
        let token = tokens[open];
        if token.kind != Kind::Mark {
            continue;
        }
        match token.text {
            ")" | "]" | "}" => depth += 1,
            "(" if depth == 0 => return alone && !holds_arguments(tokens, open),
            "(" | "[" | "{" if depth > 0 => depth -= 1,
            "(" | "[" | "{" => return true,
            "," if depth == 0 => {
                // Unless it is of a closure or of a generic type.
                let inside = &tokens[open..comma];
                alone = inside.iter().any(|token| matches!(token.text, "|" | ">"));
            }
            "|" | ">" if depth == 0 => alone = true,
            _ => {}
        }
    }
    true
}

/// Whether the parenthesis at `open` is of a call, a function or a macro, and
/// not of a tuple.
fn holds_arguments(tokens: &[Token], open: usize) -> bool {
    let Some(before) = open.checked_sub(1).map(|index| tokens[index]) else {
        return false;
    };
    match before.text {
        "!" => open > 1 && tokens[open - 2].kind == Kind::Word,
        ")" | "]" => true,
        ">" => {
            // `f::<T>(` and `fn f<T>(`, but not `a > (`.
            let mut depth = 0usize;
            for index in (0..open).rev() {
                match tokens[index].text {
                    ">" if index > 0 && matches!(tokens[index - 1].text, "-" | "=") => {
                        if depth == 0 {
                            return false;
                        }
                    }
                    ">" => depth += 1,
                    "<" => {
                        depth -= 1;
                        if depth == 0 {
                            let text = |back: usize| index.checked_sub(back).map_or("", |at| tokens[at].text);
                            return text(1) == ":" || matches!(text(2), "fn" | "struct");
                        }
                    }
                    ";" | "{" | "}" => return false,
                    _ => {}
                }
            }
            false
        }
        word if before.kind == Kind::Word => !matches!(
            word,
            "return" | "break" | "in" | "match" | "if" | "while" | "let" | "mut" | "ref" | "move" | "else" | "as" | "for"
                | "where" | "impl" | "dyn" | "const" | "static" | "yield" | "type"
        ),
        _ => false,
    }
}

/// Whether the space before the token at `index` changes the code.
fn gap_matters(source: &str, tokens: &[Token], index: usize, language: Language) -> bool {
    let (before, token) = (tokens[index - 1], tokens[index]);
    let end = before.start + before.text.len();
    if token.start <= end {
        return false;
    }
    let marks = (before.text, token.text);
    // `a & &b` is not `a && b`, nor `a! = b` the same as `a != b`.
    if matches!(marks, ("&", "&") | ("|", "|") | ("+", "+") | ("-", "-") | ("!" | "=" | "<" | ">", "=")) {
        return true;
    }
    if language == Language::Rust || !source[end..token.start].contains(['\n', '\r']) {
        return false;
    }
    // JavaScript ends some statements at a line break.
    let starts = token.kind != Kind::Mark || !matches!(token.text, ")" | "]" | "}" | "," | ";" | ":" | "." | "?" | "=");
    let ends = before.kind != Kind::Mark || matches!(before.text, ")" | "]" | "}");
    let member = index > 1 && tokens[index - 2].text == ".";
    match before.text {
        "return" | "break" | "continue" | "throw" | "yield" if !member => starts,
        "async" | "get" | "set" | "static" | "accessor" | "type" | "interface" | "namespace" | "module" | "declare"
        | "abstract"
            if !member =>
        {
            token.kind != Kind::Mark || matches!(token.text, "[" | "{" | "*" | "#")
        }
        // Of what follows, or of what comes before: `a\n++b`, `a++\nb`.
        _ if ends => {
            token.text == "!"
                || matches!(token.text, "+" | "-")
                    && tokens.get(index + 1).is_some_and(|next| next.text == token.text && next.start == token.start + 1)
        }
        _ => false,
    }
}

fn is_word(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || byte == b'_' || byte == b'$' || byte >= 0x80
}

/// End of a quoted text that starts at `at`, honoring escapes.
fn quoted_end(bytes: &[u8], at: usize) -> usize {
    let quote = bytes[at];
    let mut i = at + 1;
    while i < bytes.len() {
        match bytes[i] {
            b'\\' => i += 2,
            byte if byte == quote => return i + 1,
            _ => i += 1,
        }
    }
    bytes.len()
}

/// End of a template literal, whose `${}` may hold more code and templates.
fn template_end(source: &str, at: usize) -> usize {
    let bytes = source.as_bytes();
    let mut i = at + 1;
    while i < bytes.len() {
        match bytes[i] {
            b'\\' => i += 2,
            b'`' => return i + 1,
            b'$' if bytes.get(i + 1) == Some(&b'{') => {
                let mut depth = 0usize;
                let mut previous = None;
                i += 1;
                while i < bytes.len() {
                    let (token, end) = next_token(source, i, Language::Script, previous);
                    i = end;
                    let Some(token) = token else { continue };
                    previous = Some(token);
                    match token.text {
                        "{" => depth += 1,
                        "}" => {
                            depth -= 1;
                            if depth == 0 {
                                break;
                            }
                        }
                        _ => {}
                    }
                }
            }
            _ => i += 1,
        }
    }
    bytes.len()
}

/// End of `r"..."` or `r#"..."#`, with `at` on the first `#` or quote.
fn raw_string_end(bytes: &[u8], at: usize) -> Option<usize> {
    let hashes = bytes[at..].iter().take_while(|byte| **byte == b'#').count();
    if bytes.get(at + hashes) != Some(&b'"') {
        return None;
    }
    let mut i = at + hashes + 1;
    while i < bytes.len() {
        let closed = bytes[i] == b'"'
            && bytes[i + 1..].iter().take(hashes).filter(|byte| **byte == b'#').count() == hashes;
        if closed {
            return Some(i + 1 + hashes);
        }
        i += 1;
    }
    Some(bytes.len())
}

/// A `/` starts a regular expression where a value is expected.
fn expects_value(previous: Option<Token>) -> bool {
    let Some(token) = previous else { return true };
    match token.kind {
        Kind::Literal => false,
        Kind::Word => matches!(token.text, "return" | "typeof" | "case" | "in" | "of" | "await"),
        Kind::Mark => !matches!(token.text, ")" | "]" | "}"),
    }
}

fn regex_end(bytes: &[u8], at: usize) -> usize {
    let mut i = at + 1;
    let mut class = false;
    while i < bytes.len() && bytes[i] != b'\n' {
        match bytes[i] {
            b'\\' => i += 1,
            b'[' => class = true,
            b']' => class = false,
            b'/' if !class => return i + 1,
            _ => {}
        }
        i += 1;
    }
    i.min(bytes.len())
}

/// Token at `at`, if there is one there, and where to go on reading.
fn next_token<'s>(
    source: &'s str,
    at: usize,
    language: Language,
    previous: Option<Token>,
) -> (Option<Token<'s>>, usize) {
    let bytes = source.as_bytes();
    let byte = bytes[at];
    let rust = language == Language::Rust;
    let token = |kind, end: usize| {
        let mut end = end.min(bytes.len());
        while !source.is_char_boundary(end) {
            end += 1;
        }
        let text = &source[at..end];
        (Some(Token { kind, text, start: at }), end)
    };
    if byte.is_ascii_whitespace() {
        return (None, at + 1);
    }
    if source[at..].starts_with("//") {
        let end = source[at..].find('\n').map_or(bytes.len(), |length| at + length);
        return (None, end);
    }
    if source[at..].starts_with("/*") {
        let mut depth = 1;
        let mut i = at + 2;
        while i < bytes.len() && depth > 0 {
            if bytes[i..].starts_with(b"*/") {
                depth -= 1;
                i += 2;
            } else if rust && bytes[i..].starts_with(b"/*") {
                depth += 1;
                i += 2;
            } else {
                i += 1;
            }
        }
        return (None, i);
    }
    if byte == b'"' || (byte == b'\'' && !rust) {
        return token(Kind::Literal, quoted_end(bytes, at));
    }
    if byte == b'`' && !rust {
        return token(Kind::Literal, template_end(source, at));
    }
    if byte == b'\'' {
        // A character, unless it is a lifetime or a label.
        let character = source[at + 1..].chars().next();
        let closes = character.is_some_and(|ch| bytes.get(at + 1 + ch.len_utf8()) == Some(&b'\''));
        if character == Some('\\') || closes {
            return token(Kind::Literal, quoted_end(bytes, at));
        }
        return token(Kind::Mark, at + 1);
    }
    if byte == b'/' && !rust && expects_value(previous) {
        return token(Kind::Literal, regex_end(bytes, at));
    }
    if is_word(byte) {
        let length = bytes[at..].iter().take_while(|byte| is_word(**byte)).count();
        let end = at + length;
        if rust && end < bytes.len() {
            let prefix = &source[at..end];
            if matches!(prefix, "r" | "br" | "cr") {
                if let Some(end) = raw_string_end(bytes, end) {
                    return token(Kind::Literal, end);
                }
            }
            let quote = bytes[end];
            if (matches!(prefix, "b" | "c") && quote == b'"') || (prefix == "b" && quote == b'\'') {
                return token(Kind::Literal, quoted_end(bytes, end));
            }
        }
        return token(Kind::Word, end);
    }
    token(Kind::Mark, at + 1)
}

fn tokenize(source: &str, language: Language) -> Vec<Token<'_>> {
    let mut tokens: Vec<Token> = Vec::new();
    let mut at = 0;
    while at < source.len() {
        let (token, end) = next_token(source, at, language, tokens.last().copied());
        tokens.extend(token);
        at = end;
    }
    tokens
}

/// Position of the bracket that closes the one at `open`.
fn closing(tokens: &[Token], open: usize) -> Option<usize> {
    let mut depth = 0usize;
    for (index, token) in tokens.iter().enumerate().skip(open) {
        if token.kind != Kind::Mark {
            continue;
        }
        match token.text {
            "(" | "[" | "{" => depth += 1,
            ")" | "]" | "}" => {
                depth = depth.checked_sub(1)?;
                if depth == 0 {
                    return Some(index);
                }
            }
            _ => {}
        }
    }
    None
}

type Found = (String, usize, usize);

/// Functions under `#[test]` or an attribute that ends in `::test`.
fn rust_tests(tokens: &[Token]) -> Vec<Found> {
    let text = |index: usize| tokens.get(index).map_or("", |token| token.text);
    let mut out = Vec::new();
    let mut index = 0;
    while index < tokens.len() {
        if text(index) != "#" || text(index + 1) != "[" {
            index += 1;
            continue;
        }
        let first = index;
        let mut is_test = false;
        // All the attributes of the item, in any order.
        while text(index) == "#" && text(index + 1) == "[" {
            let Some(end) = closing(tokens, index + 1) else {
                return out;
            };
            let path: Vec<&str> = (index + 2..end).map(text).take_while(|part| *part != "(").collect();
            is_test |= path.last() == Some(&"test")
                && path.iter().all(|part| *part == ":" || part.bytes().all(is_word));
            index = end + 1;
        }
        if !is_test {
            continue;
        }
        let Some(name) = (index..tokens.len().min(index + 8)).find(|at| text(*at) == "fn") else {
            continue;
        };
        let Some(end) = (name..tokens.len())
            .find(|at| text(*at) == "{")
            .and_then(|open| closing(tokens, open))
        else {
            continue;
        };
        out.push((text(name + 1).to_string(), first, end));
        index = end + 1;
    }
    out
}

/// The text of a string of JavaScript, as the program sees it.
fn unquote(literal: &str) -> String {
    let inner = &literal[1..literal.len().saturating_sub(1).max(1)];
    // In UTF-16, like the language: a character can be written as two escapes.
    let mut units: Vec<u16> = Vec::new();
    let mut rest = inner;
    while let Some(ch) = rest.chars().next() {
        rest = &rest[ch.len_utf8()..];
        if ch != '\\' {
            units.extend(ch.encode_utf16(&mut [0; 2]).iter());
            continue;
        }
        let (escaped, length) = escape(rest);
        rest = &rest[length..];
        units.extend(escaped);
    }
    // Names are written in one line.
    String::from_utf16_lossy(&units).split_whitespace().collect::<Vec<_>>().join(" ")
}

/// What an escape stands for, without its `\`, and how long it is.
fn escape(rest: &str) -> (Vec<u16>, usize) {
    let hex = |from: usize, to: usize| {
        let digits = rest.get(from..to).filter(|text| text.bytes().all(|byte| byte.is_ascii_hexdigit()))?;
        u32::from_str_radix(digits, 16).ok()
    };
    let Some(ch) = rest.chars().next() else { return (Vec::new(), 0) };
    let (code, length) = match ch {
        // The string goes on in the next line.
        '\r' if rest.starts_with("\r\n") => return (Vec::new(), 2),
        '\r' | '\n' | '\u{2028}' | '\u{2029}' => return (Vec::new(), ch.len_utf8()),
        'n' | 'r' | 't' | 'v' | 'f' => (Some(' ' as u32), 1),
        'b' => (Some(8), 1),
        '0' if !rest[1..].starts_with(|next: char| next.is_ascii_digit()) => (Some(0), 1),
        'x' => (hex(1, 3), 3),
        'u' if rest.starts_with("u{") => match rest.find('}') {
            Some(end) => (hex(2, end), end + 1),
            None => (None, 1),
        },
        'u' => (hex(1, 5), 5),
        _ => (None, 1),
    };
    match code {
        // Half of a character: the other half is the next escape.
        Some(code) if code <= 0xffff => (vec![code as u16], length),
        Some(code) if code <= 0x10ffff => {
            let ch = char::from_u32(code).unwrap_or(char::REPLACEMENT_CHARACTER);
            (ch.encode_utf16(&mut [0; 2]).to_vec(), length)
        }
        _ => (ch.encode_utf16(&mut [0; 2]).to_vec(), ch.len_utf8()),
    }
}

/// Calls to `test`, `it` and `describe`, with their modifiers.
fn script_tests(tokens: &[Token]) -> Vec<Found> {
    let text = |index: usize| tokens.get(index).map_or("", |token| token.text);
    let mut out = Vec::new();
    let mut groups: Vec<(String, usize)> = Vec::new();
    for first in 0..tokens.len() {
        groups.retain(|(_, end)| *end > first);
        let callee = tokens[first];
        if callee.kind != Kind::Word
            || !matches!(callee.text, "test" | "it" | "describe")
            || (first > 0 && text(first - 1) == ".")
        {
            continue;
        }
        let mut group = callee.text == "describe";
        let mut at = first + 1;
        let mut known = true;
        while text(at) == "." {
            match text(at + 1) {
                "describe" => group = true,
                "only" | "skip" | "fixme" | "fail" | "fails" | "concurrent" | "sequential"
                | "parallel" | "serial" | "todo" => {}
                "each" | "for" | "skipIf" | "runIf" => {
                    // Its own arguments come before the call with the title.
                    at += 2;
                    if text(at) == "(" {
                        let Some(end) = closing(tokens, at) else {
                            return out;
                        };
                        at = end + 1;
                    } else {
                        at += 1;
                    }
                    continue;
                }
                _ => {
                    known = false;
                    break;
                }
            }
            at += 2;
        }
        let title = tokens.get(at + 1);
        if !known || text(at) != "(" || title.is_none_or(|title| title.kind != Kind::Literal) {
            continue;
        }
        // `test.skip("reason")` inside a test has no body.
        if text(at + 2) != "," {
            continue;
        }
        let Some(end) = closing(tokens, at) else {
            continue;
        };
        let title = unquote(text(at + 1));
        if group {
            groups.push((title, end));
        } else {
            let mut path: Vec<&str> = groups.iter().map(|(name, _)| name.as_str()).collect();
            path.push(&title);
            out.push((path.join(" > "), first, end));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn index(path: &str, source: &str) -> TestIndex {
        let mut index = TestIndex::default();
        index.add_file(path, source);
        index
    }

    fn ids(path: &str, source: &str) -> Vec<String> {
        index(path, source).cases.into_keys().collect()
    }

    #[test]
    fn finds_rust_tests_whatever_surrounds_them() {
        let source = r##"
// #[test] fn commented() {}
const TEXT: &str = "#[test] fn quoted() {}";
#[cfg(test)]
mod tests {
    #[test]
    #[ignore]
    fn first<'a>() { let _ = ('{', '\'', b'}', r#"} " #[test]"#); }
    fn helper() {}
    #[tokio::test(flavor = "x")]
    async fn second() { /* } /* nested */ */ }
}
"##;
        assert_eq!(ids("src/a.rs", source), ["src/a.rs::first", "src/a.rs::second"]);
        assert!(ids("src/a.py", source).is_empty());
    }

    #[test]
    fn finds_script_tests_with_their_groups() {
        let source = r#"
export const test = base.extend({ it: 1 });
test.beforeEach(() => {});
describe("outer", () => {
  // it("commented", () => {});
  it("reads \"quotes\"", () => { expect(/["'(]/.test(`a ${f(`}`)} (`)).toBe(1 / 2); });
  describe("inner", () => { it.each([["(", 1]])("each %s", () => {}); });
});
test.describe("group", () => { test.only('one', async () => { test.skip("not now"); }); });
test(`every ${name}`, () => {});
"#;
        assert_eq!(
            ids("a.spec.ts", source),
            [
                "a.spec.ts::every ${name}",
                "a.spec.ts::group > one",
                "a.spec.ts::outer > inner > each %s",
                "a.spec.ts::outer > reads \"quotes\"",
            ]
        );
        assert!(ids("a.ts", source).is_empty());
    }

    #[test]
    fn a_title_is_what_the_program_reads() {
        let source = r#"
test("le\u00f1a", () => {});
test('\u{1f600} \ud83d\ude00 \xe9', () => {});
test("two\nlines\
 joined\q", () => {});
test("wrong \u12 \xz", () => {});
"#;
        assert_eq!(
            ids("a.spec.ts", source),
            ["a.spec.ts::leña", "a.spec.ts::two lines joinedq", "a.spec.ts::wrong u12 xz", "a.spec.ts::😀 😀 é"]
        );
    }

    #[test]
    fn the_digest_sees_code_but_not_layout_or_comments() {
        let digest = |body: &str| {
            let index = index("a.rs", &format!("#[test]\nfn a() {{ {body} }}\n"));
            index.cases["a.rs::a"].digest.to_string()
        };
        let original = digest("f(1, \"a b\");");
        assert_eq!(original, digest("\n  // why\n  f(\n    1,\n    \"a b\",\n  );\n"));
        assert_ne!(original, digest("f(2, \"a b\");"));
        assert_ne!(original, digest("f(1, \"a  b\");"));
    }

    #[test]
    fn the_digest_sees_commas_and_spaces_that_mean_something() {
        let digest = |path: &str, body: &str| {
            let source = match path {
                "a.rs" => format!("#[test]\nfn a() {{ {body} }}\n"),
                _ => format!("test(\"a\", () => {{ {body} }});\n"),
            };
            index(path, &source).cases.into_values().next().expect(body).digest
        };
        let differ = [
            ("a.rs", "f((1));", "f((1,));"),
            ("a.rs", "let a = (1);", "let a = (1,);"),
            ("a.rs", "return (g(1, 2));", "return (g(1, 2),);"),
            ("a.rs", "a > (1)", "a > (1,)"),
            ("a.rs", "(|a, b| a)", "(|a, b| a,)"),
            ("a.rs", "(F::<A, B>::new())", "(F::<A, B>::new(),)"),
            ("a.rs", "let a: Vec<(u8)>;", "let a: Vec<(u8,)>;"),
            ("a.rs", "a && b", "a & &b"),
            ("a.test.ts", "return f();", "return\nf();"),
            ("a.test.ts", "return f();", "return // why\nf();"),
            ("a.test.ts", "return [1];", "return\n[1];"),
            ("a.test.ts", "a\n++b", "a++\nb"),
            ("a.test.ts", "a\n!b", "a!\nb"),
            ("a.test.ts", "a + +b", "a\n++b"),
            ("a.test.ts", "async x => x", "async\nx => x"),
            ("a.test.ts", "f([]);", "f([,]);"),
            ("a.test.ts", "a != b", "a! = b"),
        ];
        for (path, one, other) in differ {
            assert_ne!(digest(path, one), digest(path, other), "{one:?} {other:?}");
        }
        let same = [
            ("a.rs", "f(1, g(2));", "f(\n  1,\n  g(\n    2,\n  ),\n);"),
            ("a.rs", "let a = (1, 2);", "let a = (\n  1,\n  2,\n);"),
            ("a.rs", "f::<T>(1);", "f::<T>(\n  1,\n);"),
            ("a.rs", "a.b(|x| x)[0](1);", "a.b(\n  |x| x,\n)[0](\n  1,\n);"),
            ("a.rs", "assert!(a); S { a }; [1];", "assert!(\n  a,\n);\nS {\n  a,\n};\n[\n  1,\n];"),
            ("a.test.ts", "f(1, [2], { a });", "f(\n  1,\n  [\n    2,\n  ],\n  {\n    a,\n  },\n);"),
            ("a.test.ts", "return a.b().c;", "return a\n  .b()\n  .c;"),
            ("a.test.ts", "if (a) { return; } else { b(); }", "if (a) {\n  return;\n}\nelse {\n  b();\n}"),
            ("a.test.ts", "const a = b ? c : d;", "const a =\n  b\n    ? c\n    : d;"),
            ("a.test.ts", "x.return(1);", "x.return(\n  1,\n);"),
        ];
        for (path, one, other) in same {
            assert_eq!(digest(path, one), digest(path, other), "{one:?} {other:?}");
        }
    }

    #[test]
    fn repeated_names_are_told_apart_and_broken_code_is_harmless() {
        let twice = "mod a { #[test] fn x() {} } mod b { #[test] fn x() {} }";
        assert_eq!(ids("a.rs", twice), ["a.rs::x", "a.rs::x#2"]);
        for broken in ["#[test] fn a() {", "#[test", "\"é", "'", "r#\"", "/*"] {
            assert!(ids("a.rs", broken).is_empty(), "{broken}");
        }
        for broken in ["it(\"a\", () => {", "`${`", "/", "'\\", "it.each("] {
            assert!(ids("a.test.ts", broken).is_empty(), "{broken}");
        }
    }
}
