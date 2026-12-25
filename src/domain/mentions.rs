//! Mentions: `@ID` inside a text, which is not a typed reference but is
//! reported, checked and renamed.
//!
//! An `@` that is not a mention needs no escape of its own, only Markdown:
//!
//! - what is in `` `code` `` or in a block fenced with ```` ``` ```` or `~~~` is
//!   never a mention, so a
//!   handle such as `` `@someone` `` or a package such as `` `@types/node` ``
//!   goes between backticks;
//! - an `@` inside a word, a path or an address (`me@example.com`,
//!   `https://site.test/@someone`) does not start one.
//!
//! Any other `@ID` is a mention, and one without its node is a finding: that is
//! how a typo or a deleted node is noticed.

use std::ops::Range;

fn is_id_byte(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'.' | b'-')
}

/// How many times the byte at `start` is repeated.
fn run_length(bytes: &[u8], start: usize) -> usize {
    bytes[start..].iter().take_while(|byte| **byte == bytes[start]).count()
}

/// Whether only spaces precede `at` in its line.
fn starts_line(bytes: &[u8], at: usize) -> bool {
    let before = bytes[..at].iter().rev().find(|byte| !matches!(byte, b' ' | b'\t'));
    before.is_none_or(|byte| *byte == b'\n')
}

/// Whether only spaces follow `at` in its line.
fn ends_line(bytes: &[u8], at: usize) -> bool {
    let after = bytes[at..].iter().find(|byte| !matches!(byte, b' ' | b'\t' | b'\r'));
    after.is_none_or(|byte| *byte == b'\n')
}

/// End of the code that the `length` backticks or tildes at `start` open, if
/// they do. Tildes only open whole blocks.
fn code_end(bytes: &[u8], start: usize, length: usize) -> Option<usize> {
    let mark = bytes[start];
    let line = bytes[start + length..].split(|byte| *byte == b'\n').next().unwrap_or_default();
    let fence = length >= 3 && starts_line(bytes, start) && (mark == b'~' || !line.contains(&b'`'));
    if mark == b'~' && !fence {
        return None;
    }
    let mut at = start + length;
    while at < bytes.len() {
        if bytes[at] == mark {
            let found = run_length(bytes, at);
            let closes = if fence {
                found >= length && starts_line(bytes, at) && ends_line(bytes, at + found)
            } else {
                found == length
            };
            at += found;
            if closes {
                return Some(at);
            }
        } else if !fence && bytes[at..].starts_with(b"\n\n") {
            return None;
        } else {
            at += 1;
        }
    }
    // As in Markdown, an open fence reaches the end.
    fence.then_some(bytes.len())
}

/// Position of every mentioned ID, without its `@`, in textual order. Trailing
/// sentence punctuation is not part of the ID; internal dots are.
fn positions(text: &str) -> Vec<Range<usize>> {
    let bytes = text.as_bytes();
    let mut out = Vec::new();
    let mut at = 0;
    while at < bytes.len() {
        match bytes[at] {
            b'`' | b'~' => {
                let length = run_length(bytes, at);
                at = code_end(bytes, at, length).unwrap_or(at + length);
            }
            b'@' => {
                let inside = at > 0 && (is_id_byte(bytes[at - 1]) || bytes[at - 1] == b'/');
                let start = at + 1;
                let length = bytes[start..].iter().take_while(|byte| is_id_byte(**byte)).count();
                let id = text[start..start + length].trim_end_matches('.');
                if !inside && !id.is_empty() {
                    out.push(start..start + id.len());
                }
                at = start + length;
            }
            _ => at += 1,
        }
    }
    out
}

/// Every mentioned ID, in textual order.
pub fn mentions(text: &str) -> Vec<&str> {
    positions(text).into_iter().map(|range| &text[range]).collect()
}

/// The text with the mentions of `old` pointing to `new`, if it has any.
pub fn rename_mentions(text: &str, old: &str, new: &str) -> Option<String> {
    let mut found = positions(text);
    found.retain(|range| &text[range.clone()] == old);
    if found.is_empty() {
        return None;
    }
    let mut out = text.to_string();
    for range in found.into_iter().rev() {
        out.replace_range(range, new);
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn code_and_addresses_are_not_mentions() {
        assert_eq!(mentions("See @FR-1, @a.b. and (@C)."), ["FR-1", "a.b", "C"]);
        assert!(mentions("`@someone` ``a ` @b`` me@example.com https://x.test/@me @ @.").is_empty());
        assert_eq!(mentions("```ts\n@Component()\n```\n@A"), ["A"]);
        assert_eq!(mentions("````\n```\n@no\n````\n@A"), ["A"]);
        assert!(mentions("```\n@open").is_empty());
        assert_eq!(mentions("~~~ts\n@no\n```\n@no\n~~~~\n@A ~~@B~~ ~~~@C"), ["A", "B", "C"]);
        assert_eq!(mentions("```\n~~~\n```ts\n@no\n```\n@A"), ["A"]);
        // A fence has no backticks after it: this is code in a line.
        assert_eq!(mentions("```a``` @A"), ["A"]);
        // A lone backtick opens nothing.
        assert_eq!(mentions("a ` b @A\n\nc ` @B"), ["A", "B"]);
        assert_eq!(mentions("ñ@A ¿@B?"), ["A", "B"]);
    }

    #[test]
    fn renaming_changes_only_the_mentions_of_that_id() {
        assert_eq!(
            rename_mentions("@A, @A-1, `@A` y @A.", "A", "B2").as_deref(),
            Some("@B2, @A-1, `@A` y @B2.")
        );
        assert_eq!(rename_mentions("`@A` A", "A", "B"), None);
    }
}
