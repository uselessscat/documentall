use documentall::model::{Diagnostic, Severity, Span, Value};
use documentall::syntax::{parse_bytes, parse_cst, parse_file_str, parse_str, MAX_FILE_BYTES};
use rowan::{GreenNode, GreenNodeData, NodeOrToken};

fn expect_err(code: &str, src: &str) -> Diagnostic {
    let errs = parse_str("test.dall", src).expect_err("expected parse error");
    assert_eq!(
        errs.len(),
        1,
        "strict parser must emit exactly one diagnostic"
    );
    let diagnostic = errs.into_iter().next().unwrap();
    assert_eq!(diagnostic.code, code, "source: {src}");
    assert_eq!(diagnostic.severity, Severity::Error);
    assert_eq!(diagnostic.file, "test.dall");
    assert!(
        diagnostic.span.is_some(),
        "diagnostic should include a span"
    );
    assert!(
        diagnostic.line.is_some(),
        "diagnostic should include a line"
    );
    assert!(
        diagnostic.column.is_some(),
        "diagnostic should include a column"
    );
    diagnostic
}

fn collect_token_text(node: &GreenNodeData, out: &mut String) {
    for child in node.children() {
        match child {
            NodeOrToken::Node(child_node) => collect_token_text(child_node, out),
            NodeOrToken::Token(token) => out.push_str(token.text()),
        }
    }
}

fn cst_token_text(green: &GreenNode) -> String {
    let mut out = String::new();
    collect_token_text(green, &mut out);
    out
}

#[test]
fn parses_plan_example_with_children_refs_prose_and_spans() {
    let src = r#"fr FR-07 {
  title: "Require a library card"
  status: approved
  priority: must
  statement: ```
The system must check the library card before lending a book.
```
  derives_from: @BOOK-LOAN
  relates: @ADR-CARD-2 as constrained_by

  ac AC-LOAN-1 {
    statement: "Given a member without a valid card, when they ask for a book, then the system rejects the loan with E-NO-CARD."
  }
}
"#;

    let node = parse_str("test.dall", src).expect("example should parse");
    assert_eq!(node.kind, "fr");
    assert_eq!(node.id, "FR-07");
    assert_eq!(node.file, "test.dall");
    assert!(node.components.is_empty());
    assert_eq!(node.fields.len(), 6);
    assert_eq!(
        node.fields
            .iter()
            .map(|f| f.key.as_str())
            .collect::<Vec<_>>(),
        vec![
            "title",
            "status",
            "priority",
            "statement",
            "derives_from",
            "relates"
        ]
    );

    assert_eq!(
        node.fields[0].value,
        Value::String {
            value: "Require a library card".into()
        }
    );
    assert_eq!(
        node.fields[1].value,
        Value::Bare {
            value: "approved".into()
        }
    );
    assert_eq!(
        node.fields[2].value,
        Value::Bare {
            value: "must".into()
        }
    );
    assert_eq!(
        node.fields[3].value,
        Value::Prose {
            value: "The system must check the library card before lending a book.\n".into()
        }
    );
    assert_eq!(
        node.fields[4].value,
        Value::Ref {
            id: "BOOK-LOAN".into(),
            role: None
        }
    );
    assert_eq!(
        node.fields[5].value,
        Value::Ref {
            id: "ADR-CARD-2".into(),
            role: Some("constrained_by".into())
        }
    );

    // Root and header spans.
    let root_open = src.find('{').unwrap();
    let root_close = src.rfind('}').unwrap();
    assert_eq!(node.header_span, Span::new(0, root_open + 1));
    assert_eq!(node.span, Span::new(0, root_close + 1));

    // Field, key and value spans.
    let title_start = src.find("title:").unwrap();
    let title_field = &node.fields[0];
    assert_eq!(
        title_field.key_span,
        Span::new(title_start, title_start + 5)
    );
    let title_value_start = src.find("\"Require a library card\"").unwrap();
    let title_value_len = "\"Require a library card\"".len();
    assert_eq!(
        title_field.value_span,
        Span::new(title_value_start, title_value_start + title_value_len)
    );
    assert_eq!(
        title_field.span,
        Span::new(title_start, title_value_start + title_value_len)
    );

    let statement_start = src.find("statement:").unwrap();
    let statement_open = src.find("```").unwrap();
    let statement_close_start = src.find("\n```\n  derives_from").unwrap() + 1;
    let statement_close_end = statement_close_start + 3;
    let statement_field = &node.fields[3];
    assert_eq!(
        statement_field.key_span,
        Span::new(statement_start, statement_start + "statement".len())
    );
    assert_eq!(
        statement_field.value_span,
        Span::new(statement_open, statement_close_end)
    );
    assert_eq!(
        statement_field.span,
        Span::new(statement_start, statement_close_end)
    );

    // References and bare scalars spans exclude trailing whitespace.
    let status_field = &node.fields[1];
    assert_eq!(
        &src[status_field.value_span.start..status_field.value_span.end],
        "approved"
    );
    let derives_field = &node.fields[4];
    assert_eq!(
        &src[derives_field.value_span.start..derives_field.value_span.end],
        "@BOOK-LOAN"
    );
    let relates_field = &node.fields[5];
    assert_eq!(
        &src[relates_field.value_span.start..relates_field.value_span.end],
        "@ADR-CARD-2 as constrained_by"
    );
    assert_eq!(
        &src[relates_field.span.start..relates_field.span.end],
        "relates: @ADR-CARD-2 as constrained_by"
    );

    // Child node.
    assert_eq!(node.children.len(), 1);
    let child = &node.children[0];
    assert_eq!(child.kind, "ac");
    assert_eq!(child.id, "AC-LOAN-1");
    assert_eq!(child.file, "test.dall");
    assert_eq!(child.fields.len(), 1);
    assert_eq!(child.fields[0].key, "statement");
    assert!(matches!(child.fields[0].value, Value::String { .. }));
    let child_start = src.find("ac AC-LOAN-1").unwrap();
    let child_open = src[child_start..].find('{').unwrap() + child_start;
    let child_close = src.find("\n  }\n}").unwrap() + 3;
    assert_eq!(child.header_span, Span::new(child_start, child_open + 1));
    assert_eq!(child.span, Span::new(child_start, child_close + 1));
    assert_eq!(&src[child.span.start..child.span.start + 2], "ac");
    assert_eq!(&src[child.span.end - 1..child.span.end], "}");
}

#[test]
fn accepts_crlf_eof_without_newline_blank_lines_and_child_content() {
    let src = "fr F-1 {\r\n  title: \"Hello\"\r\n  statement: ```\r\nline 1\r\nline 2\r\n```  \r\n  child c-1 {\r\n    x: 1\r\n  }\r\n}";
    let node = parse_str("crlf.dall", src).expect("CRLF + EOF without newline should parse");
    assert_eq!(node.kind, "fr");
    assert_eq!(node.id, "F-1");
    assert_eq!(node.span, Span::new(0, src.len()));
    assert_eq!(node.fields.len(), 2);
    assert_eq!(
        node.fields[0].value,
        Value::String {
            value: "Hello".into()
        }
    );
    assert_eq!(
        node.fields[1].value,
        Value::Prose {
            value: "line 1\nline 2\n".into()
        }
    );
    assert_eq!(
        &src[node.fields[0].value_span.start..node.fields[0].value_span.end],
        "\"Hello\""
    );
    assert_eq!(node.children.len(), 1);
    let child = &node.children[0];
    assert_eq!(child.kind, "child");
    assert_eq!(child.id, "c-1");
    assert_eq!(child.fields.len(), 1);
    assert_eq!(child.fields[0].value, Value::Bare { value: "1".into() });
    assert_eq!(node.span.end, child.span.end + 3); // "}\r\n}" -> root close after child close

    let with_blanks = "\n  \t\r\nfr F-1 {\n\n\t\n  status: ok\n}\n \t\n";
    let node = parse_str("blank.dall", with_blanks).expect("blank lines are allowed");
    assert_eq!(node.kind, "fr");
    assert_eq!(node.id, "F-1");
    assert_eq!(node.fields.len(), 1);
    assert_eq!(node.fields[0].key, "status");
    assert_eq!(node.fields[0].value, Value::Bare { value: "ok".into() });
    let start = with_blanks.find("fr").unwrap();
    let close = with_blanks.find("}").unwrap();
    assert_eq!(node.span, Span::new(start, close + 1));
}

#[test]
fn prose_keeps_literal_markers_tabs_and_indentation() {
    let src = r#"doc D {
  body: ```
"""triple"""
# not comment
// not comment
@ID literal
	indented with tab
    indented with spaces
```
}
"#;
    let node = parse_str("prose.dall", src).expect("literal prose should parse");
    let expected = "\"\"\"triple\"\"\"\n# not comment\n// not comment\n@ID literal\n\tindented with tab\n    indented with spaces\n";
    assert_eq!(
        node.fields[0].value,
        Value::Prose {
            value: expected.into()
        }
    );
    assert_eq!(
        &src[node.fields[0].value_span.start..node.fields[0].value_span.end],
        "```\n\"\"\"triple\"\"\"\n# not comment\n// not comment\n@ID literal\n\tindented with tab\n    indented with spaces\n```"
    );
}

#[test]
fn prose_supports_longer_fence_and_empty_content() {
    let src = "doc D {\n  body: ````\nbefore\n```\nafter\n````\n}\n";
    let node = parse_str("fence4.dall", src).expect("4-backtick fence should parse");
    assert_eq!(
        node.fields[0].value,
        Value::Prose {
            value: "before\n```\nafter\n".into()
        }
    );
    let start = src.find("````").unwrap();
    let end = src.rfind("````").unwrap() + 4;
    assert_eq!(node.fields[0].value_span, Span::new(start, end));
    assert_eq!(
        &src[node.fields[0].value_span.start..node.fields[0].value_span.end],
        "````\nbefore\n```\nafter\n````"
    );

    let empty_src = "doc D {\n  body: ```\n```\n}\n";
    let empty = parse_str("empty.dall", empty_src).expect("empty prose should parse");
    assert_eq!(
        empty.fields[0].value,
        Value::Prose {
            value: String::new()
        }
    );
    let open = empty_src.find("```").unwrap();
    let close = empty_src.rfind("```").unwrap() + 3;
    assert_eq!(empty.fields[0].value_span, Span::new(open, close));
    assert_eq!(
        empty.fields[0].span,
        Span::new(empty_src.find("body").unwrap(), close)
    );
}

#[test]
fn strings_support_valid_escapes_and_reject_other_escapes() {
    let src = r#"fr X {
  a: "say \"hello\" \\ end"
}
"#;
    let node = parse_str("escapes.dall", src).expect("valid escapes should parse");
    assert_eq!(
        node.fields[0].value,
        Value::String {
            value: r#"say "hello" \ end"#.into()
        }
    );
    assert_eq!(
        node.fields[0].value_span,
        Span::new(src.find('"').unwrap(), src.rfind('"').unwrap() + 1)
    );

    for bad in [
        "fr X {\n  a: \"line\\nend\"\n}\n",
        "fr X {\n  a: \"tab\\there\"\n}\n",
        "fr X {\n  a: \"other \\x\"\n}\n",
        "fr X {\n  a: \"\\u0041\"\n}\n",
    ] {
        let diagnostic = expect_err("E-SYNTAX", bad);
        assert_eq!(diagnostic.line, Some(2));
        let span = diagnostic.span.unwrap();
        let backslash = bad.find('\\').unwrap();
        let expected_column = bad[..backslash]
            .rsplit('\n')
            .next()
            .unwrap()
            .chars()
            .count()
            + 1;
        assert_eq!(diagnostic.column, Some(expected_column));
        assert_eq!(span.start, backslash);
        assert_eq!(&bad[span.start..span.start + 1], "\\");
    }
}

#[test]
fn rejects_unclosed_and_extra_braces_and_returns_no_model() {
    let unclosed = "fr X {\n  title: \"a\"\n";
    let diagnostic = expect_err("E-SYNTAX", unclosed);
    assert_eq!(diagnostic.line, Some(1));
    assert_eq!(diagnostic.column, Some(6));
    assert_eq!(diagnostic.span, Some(Span::new(5, 6)));

    let extra = "fr X {\n}\n}\n";
    let diagnostic = expect_err("E-SYNTAX", extra);
    assert_eq!(diagnostic.line, Some(3));
    assert_eq!(diagnostic.column, Some(1));
    assert_eq!(diagnostic.span, Some(Span::new(9, 10)));
}

#[test]
fn rejects_unclosed_fence_and_string() {
    let fence = "fr X {\n  body: ```\ntext without closing\n";
    let diagnostic = expect_err("E-SYNTAX", fence);
    let opening = fence.find("```").unwrap();
    assert_eq!(diagnostic.line, Some(2));
    assert_eq!(diagnostic.column, Some(9));
    assert_eq!(diagnostic.span, Some(Span::new(opening, opening + 3)));

    let string = "fr X {\n  title: \"abc\n}\n";
    let diagnostic = expect_err("E-SYNTAX", string);
    let quote = string.find('"').unwrap();
    assert_eq!(diagnostic.line, Some(2));
    assert_eq!(diagnostic.column, Some(10));
    assert_eq!(diagnostic.span, Some(Span::new(quote, quote + 1)));
}

#[test]
fn rejects_comments_bom_roots_trailing_text_info_string_and_bad_names() {
    // Comments are not part of v2.
    let comment_line = "fr X {\n  # comment\n}\n";
    let diagnostic = expect_err("E-SYNTAX", comment_line);
    let hash = comment_line.find('#').unwrap();
    assert_eq!(diagnostic.line, Some(2));
    assert_eq!(diagnostic.column, Some(3));
    assert_eq!(diagnostic.span, Some(Span::new(hash, hash + 1)));

    let comment_tail = "fr X {\n  status: ok # comment\n}\n";
    let diagnostic = expect_err("E-SYNTAX", comment_tail);
    let hash = comment_tail.find('#').unwrap();
    assert_eq!(diagnostic.line, Some(2));
    assert_eq!(diagnostic.column, Some(14));
    assert_eq!(diagnostic.span, Some(Span::new(hash, hash + 1)));

    // BOM at the start.
    let bom = "\u{feff}fr X {\n}\n";
    let diagnostic = expect_err("E-BOM", bom);
    assert_eq!(diagnostic.line, Some(1));
    assert_eq!(diagnostic.column, Some(1));
    assert_eq!(diagnostic.span, Some(Span::new(0, 3)));

    let bom_bytes = parse_bytes("bytes.dall", bom.as_bytes()).expect_err("BOM bytes rejected");
    assert_eq!(bom_bytes.len(), 1);
    assert_eq!(bom_bytes[0].code, "E-BOM");
    assert_eq!(bom_bytes[0].file, "bytes.dall");
    assert_eq!(bom_bytes[0].span, Some(Span::new(0, 3)));

    // Invalid UTF-8.
    let invalid_utf8 = [b'f', b'r', b' ', 0xff, b'x'];
    let encoding = parse_bytes("badenc.dall", &invalid_utf8).expect_err("invalid UTF-8 rejected");
    assert_eq!(encoding.len(), 1);
    assert_eq!(encoding[0].code, "E-ENCODING");
    assert_eq!(encoding[0].severity, Severity::Error);
    assert_eq!(encoding[0].file, "badenc.dall");
    assert_eq!(encoding[0].line, Some(1));
    assert_eq!(encoding[0].column, Some(4));
    assert_eq!(encoding[0].span, Some(Span::new(3, 4)));

    // Multiple root aggregates are allowed in one file.
    let roots = "fr A {\n}\nfr B {\n}\n";
    let parsed = parse_file_str("roots.dall", roots).expect("multiple roots parse");
    assert_eq!(parsed.roots().count(), 2);
    assert_eq!(parsed.root.id, "A");
    assert_eq!(parsed.extra_roots[0].id, "B");

    // Text after root on the same line.
    let after_same = "fr A {\n} extra\n";
    let diagnostic = expect_err("E-SYNTAX", after_same);
    let extra = after_same.find("extra").unwrap();
    assert_eq!(diagnostic.line, Some(2));
    assert_eq!(diagnostic.column, Some(3));
    assert_eq!(diagnostic.span, Some(Span::new(extra, extra + 5)));

    // Text after root on a following line.
    let after_line = "fr A {\n}\nextra\n";
    let diagnostic = expect_err("E-SYNTAX", after_line);
    let extra_line = after_line.find("extra").unwrap();
    assert_eq!(diagnostic.line, Some(3));
    assert_eq!(diagnostic.column, Some(1));
    assert_eq!(diagnostic.span, Some(Span::new(extra_line, extra_line + 5)));

    // Opening fence info string is rejected.
    let info = "fr A {\n  body: ```rust\nx\n```\n}\n";
    let diagnostic = expect_err("E-SYNTAX", info);
    let rust = info.find("rust").unwrap();
    assert_eq!(diagnostic.line, Some(2));
    assert_eq!(diagnostic.column, Some(12));
    assert_eq!(diagnostic.span, Some(Span::new(rust, rust + 4)));

    // Invalid keys.
    let upper_key = "fr A {\n  Title: \"x\"\n}\n";
    let diagnostic = expect_err("E-SYNTAX", upper_key);
    let title = upper_key.find("Title").unwrap();
    assert_eq!(diagnostic.line, Some(2));
    assert_eq!(diagnostic.column, Some(3));
    assert_eq!(diagnostic.span, Some(Span::new(title, title + 5)));

    let hyphen_key = "fr A {\n  bad-key: \"x\"\n}\n";
    let diagnostic = expect_err("E-SYNTAX", hyphen_key);
    let hyphen = hyphen_key.find("bad-key").unwrap();
    assert_eq!(diagnostic.line, Some(2));
    assert_eq!(diagnostic.column, Some(3));
    assert_eq!(diagnostic.span, Some(Span::new(hyphen, hyphen + 7)));

    // Invalid IDs and types.
    let bad_id = "fr A$ {\n}\n";
    let diagnostic = expect_err("E-SYNTAX", bad_id);
    let dollar = bad_id.find('$').unwrap();
    assert_eq!(diagnostic.line, Some(1));
    assert_eq!(diagnostic.column, Some(5));
    assert_eq!(diagnostic.span, Some(Span::new(dollar, dollar + 1)));

    let bad_type = "FR A {\n}\n";
    let diagnostic = expect_err("E-SYNTAX", bad_type);
    assert_eq!(diagnostic.line, Some(1));
    assert_eq!(diagnostic.column, Some(1));
    assert_eq!(diagnostic.span, Some(Span::new(0, 2)));

    // Reference errors.
    let empty_ref = "fr A {\n  ref: @\n}\n";
    let diagnostic = expect_err("E-SYNTAX", empty_ref);
    let at = empty_ref.find('@').unwrap();
    assert_eq!(diagnostic.line, Some(2));
    assert_eq!(diagnostic.span, Some(Span::new(at, at + 1)));

    let extra_ref = "fr A {\n  ref: @B as role extra\n}\n";
    let diagnostic = expect_err("E-SYNTAX", extra_ref);
    let extra_word = extra_ref.find("extra").unwrap();
    assert_eq!(diagnostic.line, Some(2));
    assert_eq!(diagnostic.span, Some(Span::new(extra_word, extra_word + 5)));
}

#[test]
fn spans_are_byte_offsets_even_after_multibyte_utf8() {
    let src = r#"fr F {
  statement: ```
Here is a cafe and 😀.
```
  title: "cafe 😀"
  status: approved
  child H-1 {
    note: "end"
  }
}
"#;
    let node = parse_str("utf8.dall", src).expect("multibyte source should parse");
    assert_eq!(
        node.fields[0].value,
        Value::Prose {
            value: "Here is a cafe and 😀.\n".into()
        }
    );
    assert_eq!(
        &src[node.fields[0].value_span.start..node.fields[0].value_span.end],
        "```\nHere is a cafe and 😀.\n```"
    );

    let title_field = &node.fields[1];
    assert_eq!(
        title_field.value,
        Value::String {
            value: "cafe 😀".into()
        }
    );
    let title_key = src.find("  title:").unwrap() + 2;
    assert_eq!(title_field.key_span, Span::new(title_key, title_key + 5));
    assert_eq!(
        &src[title_field.key_span.start..title_field.key_span.end],
        "title"
    );
    let title_value = src.find("\"cafe 😀\"").unwrap();
    let title_value_len = "\"cafe 😀\"".len();
    assert_eq!(
        title_field.value_span,
        Span::new(title_value, title_value + title_value_len)
    );
    assert_eq!(
        &src[title_field.span.start..title_field.span.end],
        "title: \"cafe 😀\""
    );
    // Byte offset is strictly greater than character count because of multibyte UTF-8.
    assert!(title_field.key_span.start > src[..title_key].chars().count());

    let status_field = &node.fields[2];
    let status_key = src.find("  status:").unwrap() + 2;
    assert_eq!(status_field.key_span, Span::new(status_key, status_key + 6));
    assert_eq!(
        &src[status_field.key_span.start..status_field.key_span.end],
        "status"
    );
    assert_eq!(
        &src[status_field.value_span.start..status_field.value_span.end],
        "approved"
    );
    assert_eq!(
        &src[status_field.span.start..status_field.span.end],
        "status: approved"
    );

    let child = &node.children[0];
    let child_key = src.find("  child H-1").unwrap() + 2;
    assert_eq!(child.span.start, child_key);
    assert_eq!(&src[child.span.start..child.span.start + 5], "child");
    assert_eq!(&src[child.span.end - 1..child.span.end], "}");
    let note_field = &child.fields[0];
    let note_key = src.find("    note:").unwrap() + 4;
    assert_eq!(note_field.key_span, Span::new(note_key, note_key + 4));
    assert_eq!(
        &src[note_field.span.start..note_field.span.end],
        "note: \"end\""
    );
}

#[test]
fn cst_is_lossless_including_crlf_prose_and_all_trivia() {
    let src = "\r\nfr F-1 {\r\n  title: \"Hello \\\"world\\\"\"\r\n  body: ```\r\n# literal\r\n@ID literal\r\n```   \r\n\r\n  child c-1 {\r\n\tx: 1\r\n  }\r\n}\r\n\r\n";
    let (green, file) = parse_cst("lossless.dall", src).expect("source should parse");
    let node = &file.root;
    assert_eq!(node.kind, "fr");
    assert_eq!(node.id, "F-1");
    assert_eq!(node.children.len(), 1);
    assert!(file.imports.is_empty());

    let reconstructed = cst_token_text(&green);
    assert_eq!(reconstructed, src);
    assert_eq!(green.to_string(), src);

    // Also verify whitespace/newline trivia is actually present in the CST.
    let (green_crlf, _) = parse_cst("crlf.dall", "fr X {\r\n}\r\n").unwrap();
    let cst_text = cst_token_text(&green_crlf);
    assert!(cst_text.contains("\r\n"));
    assert_eq!(cst_text, "fr X {\r\n}\r\n");
}

#[test]
fn rejects_excessive_nesting_depth_without_overflow() {
    let levels = 10_000;
    let mut src = String::new();
    for i in 0..levels {
        src.push_str(&format!("n N{i} {{\n"));
    }
    for _ in 0..levels {
        src.push_str("}\n");
    }
    let errors = parse_str("deep.dall", &src).expect_err("depth limit must reject input");
    assert_eq!(errors.len(), 1);
    let diagnostic = &errors[0];
    assert_eq!(diagnostic.code, "E-DEPTH");
    assert_eq!(diagnostic.severity, Severity::Error);
    assert!(diagnostic.span.is_some());
    assert!(diagnostic.line.is_some());
    assert!(diagnostic.column.is_some());
}

#[test]
fn rejects_files_over_size_limit() {
    let mut bytes = vec![b' '; MAX_FILE_BYTES + 1];
    bytes[0] = b'f';
    let errors = parse_bytes("big.dall", &bytes).expect_err("oversized file must be rejected");
    assert_eq!(errors.len(), 1);
    assert_eq!(errors[0].code, "E-FILE-TOO-LARGE");
    assert_eq!(errors[0].severity, Severity::Error);
    assert_eq!(errors[0].file, "big.dall");
}

#[test]
fn accepts_only_reserved_underscore_names() {
    let src = "fr X {\n  _nid: n_0123456789abcdef0123456789abcdef\n  _hash: h1_0123456789abcdef0123456789abcdef\n  _ack: ack-1\n  title: \"x\"\n}\n";
    let node = parse_str("reserved.dall", src).expect("_nid, _hash and _ack keys parse");
    assert_eq!(node.fields.len(), 4);
    assert_eq!(node.fields[0].key, "_nid");
    assert_eq!(
        node.fields[0].value,
        Value::Bare {
            value: "n_0123456789abcdef0123456789abcdef".into()
        }
    );
    assert_eq!(node.fields[1].key, "_hash");
    assert_eq!(node.fields[2].key, "_ack");

    for bad in [
        "fr X {\n  _other: x\n}\n",
        "fr X {\n  _nid_extra: x\n}\n",
        "fr X {\n  _: x\n}\n",
    ] {
        let diagnostic = expect_err("E-RESERVED-NAME", bad);
        assert!(
            diagnostic.message.contains("_nid"),
            "{}",
            diagnostic.message
        );
    }

    // Profile kinds are the only reserved node kinds.
    for good in [
        "_type fr {\n}\n",
        "_field title {\n}\n",
        "_check r {\n}\n",
    ] {
        let node = parse_str("profile.dall", good).expect("profile kind parses");
        assert!(node.kind.starts_with('_'));
    }
    for bad in [
        "_fr X {\n}\n",
        "_project X {\n}\n",
        "ns::_hidden X {\n}\n",
        "_std::_hidden X {\n}\n",
    ] {
        let diagnostic = expect_err("E-RESERVED-NAME", bad);
        assert_eq!(diagnostic.line, Some(1), "{bad}");
    }

    // User IDs and roles cannot start with '_'.
    expect_err("E-RESERVED-NAME", "fr _X {\n}\n");
    expect_err("E-RESERVED-NAME", "fr X {\n  ref: @_A\n}\n");
    expect_err("E-RESERVED-NAME", "fr X {\n  ref: @A as _role\n}\n");

    // Field names declared in the profile cannot start with '_'.
    expect_err("E-RESERVED-NAME", "_field _nid {\n}\n");
    // ... and cannot be qualified.
    expect_err("E-SYNTAX", "_field ns::title {\n}\n");
    expect_err("E-SYNTAX", "_check ns::title {\n}\n");
    // Rules are part of a type.
    expect_err("E-RESERVED-NAME", "_coverage r {\n}\n");
}

#[test]
fn parses_qualified_kinds_namespaces_and_qualified_bare_values() {
    let src =
        "_std::docs::diagrams::class CLASS-1 {\n  child: library::fr\n  target: _std::docs::ac\n}\n";
    let node = parse_str("qualified.dall", src).expect("qualified names parse");
    assert_eq!(node.kind, "_std::docs::diagrams::class");
    assert_eq!(node.id, "CLASS-1");
    assert_eq!(
        node.fields[0].value,
        Value::Bare {
            value: "library::fr".into()
        }
    );
    assert_eq!(
        node.fields[1].value,
        Value::Bare {
            value: "_std::docs::ac".into()
        }
    );

    // Whitespace around '::' is rejected.
    expect_err("E-SYNTAX", "library :: fr X {\n}\n");
    expect_err("E-SYNTAX", "library:: fr X {\n}\n");
    expect_err("E-SYNTAX", "library:: X {\n}\n");
    expect_err("E-SYNTAX", "fr X {\n  child: library :: fr\n}\n");

    // Bare values never contain a single ':'.
    for bad in [
        "fr X {\n  digest: sha256:abc\n}\n",
        "fr X {\n  url: https://example.com\n}\n",
        "fr X {\n  x: :\n}\n",
        "fr X {\n  x: ::\n}\n",
    ] {
        let diagnostic = expect_err("E-SYNTAX", bad);
        assert!(
            diagnostic.message.contains(':') || diagnostic.message.contains("value"),
            "{}",
            diagnostic.message
        );
    }

    // Instance references stay global and unqualified.
    let qualified_ref = "fr X {\n  ref: @ns::other\n}\n";
    let diagnostic = expect_err("E-SYNTAX", qualified_ref);
    assert!(
        diagnostic.message.contains("unqualified"),
        "{}",
        diagnostic.message
    );
}

#[test]
fn parses_use_imports_and_rejects_malformed_imports() {
    let src = "use _std::docs::diagrams::class as class\nuse _std::docs::fr\nuse _std::docs::diagrams\n\nfr X {\n  title: \"x\"\n}\n";
    let file = parse_file_str("imports.dall", src).expect("imports parse");
    assert_eq!(file.imports.len(), 3);
    assert_eq!(file.imports[0].path, "_std::docs::diagrams::class");
    assert_eq!(file.imports[0].alias.as_deref(), Some("class"));
    assert_eq!(file.imports[1].path, "_std::docs::fr");
    assert_eq!(file.imports[1].alias, None);
    assert_eq!(file.imports[2].path, "_std::docs::diagrams");
    assert_eq!(file.root.kind, "fr");
    assert_eq!(file.root.id, "X");

    // Import spans cover the statement without the newline.
    let import_end = src.find('\n').unwrap();
    assert_eq!(file.imports[0].span, Span::new(0, import_end));

    for bad in [
        "use\n",
        "use _std::docs::fr\n\n",
        "use _std::docs::fr as\n",
        "use _std::docs::fr as _x\n\nfr X {\n}\n",
        "use _std::docs::fr extra\n\nfr X {\n}\n",
        "use_ns::x\n\nfr X {\n}\n",
        "fr X {\n}\nuse _std::docs::fr\n",
    ] {
        let errors = parse_file_str("bad-imports.dall", bad).expect_err("must fail");
        assert_eq!(errors.len(), 1, "{bad}");
    }
}

#[test]
fn parses_type_composition_headers_and_rejects_malformed_ones() {
    let src = "_type library::fr + library::auditable _std::docs::fr {\n  _field priority {\n    kind: enum\n    values: must\n    values: should\n  }\n}\n";
    let node = parse_str("compose.dall", src).expect("composition parses");
    assert_eq!(node.kind, "_type");
    assert_eq!(node.id, "library::fr");
    assert_eq!(
        node.components
            .iter()
            .map(|component| component.name.as_str())
            .collect::<Vec<_>>(),
        vec!["library::auditable", "_std::docs::fr"]
    );
    assert_eq!(node.children.len(), 1);
    assert_eq!(node.children[0].kind, "_field");
    assert_eq!(node.children[0].id, "priority");

    // Repeated '+' separators are accepted and mean the same component list.
    let repeated = parse_str("compose2.dall", "_type x + a + b {\n}\n").unwrap();
    assert_eq!(repeated.components.len(), 2);

    // Empty body (explicit alias) is allowed.
    let alias = parse_str("alias.dall", "_type library::fr + _std::docs::fr {\n}\n").unwrap();
    assert!(alias.fields.is_empty());
    assert!(alias.children.is_empty());

    for (bad, code) in [
        ("_type x + {\n}\n", "E-SYNTAX"),
        ("_type x + a b c\n", "E-SYNTAX"),
        ("fr X + a {\n}\n", "E-SYNTAX"),
        ("_type x + @a {\n}\n", "E-PROFILE-REF-NOT-ALLOWED"),
        ("_type x a {\n}\n", "E-SYNTAX"),
    ] {
        let errors = parse_str("bad-compose.dall", bad).expect_err("must fail");
        assert_eq!(errors[0].code, code, "{bad}: {errors:?}");
    }
}

#[test]
fn accepts_inline_bodies_and_rejects_trailing_junk() {
    let src = "_type library::fr + library::auditable _std::docs::fr {\n  _field priority { kind: enum values: must values: should }\n}\n";
    let node = parse_str("inline.dall", src).expect("inline field body parses");
    let field = &node.children[0];
    assert_eq!(field.id, "priority");
    assert_eq!(field.fields.len(), 3);
    assert_eq!(field.fields[0].key, "kind");
    assert_eq!(
        field.fields[0].value,
        Value::Bare {
            value: "enum".into()
        }
    );
    assert_eq!(field.fields[1].key, "values");
    assert_eq!(field.fields[2].key, "values");

    // Inline empty node.
    let empty = parse_str("inline-empty.dall", "fr X { }\n").unwrap();
    assert!(empty.fields.is_empty());
    assert!(empty.children.is_empty());

    // Trailing junk on a field line is still rejected.
    for bad in [
        "fr X {\n  a: b c\n}\n",
        "fr X {\n  a: b @c\n}\n",
        "fr X {\n  a: \"b\" c\n}\n",
    ] {
        let errors = parse_str("junk.dall", bad).expect_err("must fail");
        assert_eq!(errors[0].code, "E-SYNTAX", "{bad}");
    }

    // Content after a closing brace on the same line is rejected.
    expect_err("E-SYNTAX", "fr X {\n} extra\n");
}
