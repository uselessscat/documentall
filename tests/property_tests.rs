use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use documentall::edit::apply_ops;
use documentall::model::{Node, Span};
use documentall::syntax::{parse_cst, parse_str};
use documentall::validate::{load_project, validate_project};

static TEMP_COUNTER: AtomicUsize = AtomicUsize::new(0);

struct TempDir {
    path: PathBuf,
}

impl TempDir {
    fn new(label: &str) -> Self {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let count = TEMP_COUNTER.fetch_add(1, Ordering::SeqCst);
        let path = std::env::temp_dir().join(format!(
            "documentall-property-test-{label}-{}-{nanos}-{count}",
            std::process::id()
        ));
        fs::create_dir_all(&path).unwrap();
        Self { path }
    }

    fn path(&self) -> &Path {
        &self.path
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.path);
    }
}

fn copy_dir_all(src: &Path, dst: &Path) {
    fs::create_dir_all(dst).unwrap();
    for entry in fs::read_dir(src).unwrap() {
        let entry = entry.unwrap();
        let file_type = entry.file_type().unwrap();
        let target = dst.join(entry.file_name());
        if file_type.is_dir() {
            copy_dir_all(&entry.path(), &target);
        } else {
            fs::copy(entry.path(), target).unwrap();
        }
    }
}

fn demo_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("examples/demo")
}

struct Lcg {
    state: u64,
}

impl Lcg {
    fn new(seed: u64) -> Self {
        Self { state: seed }
    }

    fn next_u64(&mut self) -> u64 {
        self.state = self
            .state
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        self.state
    }

    fn gen_range(&mut self, upper: usize) -> usize {
        if upper == 0 {
            0
        } else {
            ((self.next_u64() >> 33) as usize) % upper
        }
    }

    fn bool(&mut self) -> bool {
        self.next_u64() & 1 == 0
    }

    fn pick<'a>(&mut self, items: &'a [&'a str]) -> &'a str {
        let idx = self.gen_range(items.len());
        items[idx]
    }
}

const KINDS: &[&str] = &[
    "fr",
    "doc",
    "process",
    "item",
    "adr",
    "bank::fr",
    "_std::docs::ac",
];
const KEYS: &[&str] = &[
    "title",
    "status",
    "body",
    "note",
    "ref",
    "link",
    "options",
    "value",
    "statement",
];
const STRING_PIECES: &[&str] = &[
    "text", " ", "cafe", "naive", "😀", "\\\"", "\\\\", "#", "//", "@ID", "a:b", "x-y_z",
];
const BARE_VALUES: &[&str] = &[
    "approved",
    "draft",
    "24",
    "2026-12-18",
    "must",
    "h",
    "AD",
    "mean",
    "lt",
    "foo_bar",
    "x+y",
    "bank::fr",
];
const REF_IDS: &[&str] = &["FR-14", "BP.AD.PR-3", "OBL_12", "X.Y-Z", "N1"];
const ROLES: &[&str] = &["satisfies", "relates_to", "constrained_by", "x-y"];
const PROSE_LINES: &[&str] = &[
    "# literal not a comment",
    "// neither a comment",
    "@ID literal in prose",
    "\"\"\"internal triple\"\"\"",
    "```",
    "````",
    "\tline with tab",
    "  indented with spaces",
    "normal text with ß and 😀",
    "",
    "`` ``` mix",
];

struct Generator {
    rng: Lcg,
    next_id: usize,
}

impl Generator {
    fn new(seed: u64) -> Self {
        Self {
            rng: Lcg::new(seed),
            next_id: 1,
        }
    }

    fn ws_unit(&mut self) -> &'static str {
        self.rng.pick(&[" ", "  ", "\t", " \t"])
    }

    fn indent_step(&mut self) -> &'static str {
        self.rng.pick(&["  ", "\t", "    "])
    }

    fn push_newline(&mut self, out: &mut String, eol_mode: usize) {
        match eol_mode {
            0 => out.push('\n'),
            1 => out.push_str("\r\n"),
            _ => {
                if self.rng.bool() {
                    out.push('\n');
                } else {
                    out.push_str("\r\n");
                }
            }
        }
    }

    fn generate_document(&mut self, eol_mode: usize) -> String {
        let mut out = String::new();
        let leading_blank = self.rng.gen_range(3);
        for _ in 0..leading_blank {
            if self.rng.bool() {
                out.push_str(self.ws_unit());
            }
            self.push_newline(&mut out, eol_mode);
        }

        let indent = if self.rng.gen_range(5) == 0 {
            " ".to_string()
        } else {
            String::new()
        };
        self.generate_node(&mut out, eol_mode, 0, &indent);

        let trailing_blank = self.rng.gen_range(3);
        for _ in 0..trailing_blank {
            if self.rng.bool() {
                out.push_str(self.ws_unit());
            }
            self.push_newline(&mut out, eol_mode);
        }
        out
    }

    fn generate_node(&mut self, out: &mut String, eol_mode: usize, depth: usize, indent: &str) {
        let kind = self.rng.pick(KINDS);
        let id = format!("NODE-{}", self.next_id);
        self.next_id += 1;

        out.push_str(indent);
        out.push_str(kind);
        out.push_str(self.ws_unit());
        out.push_str(&id);
        if self.rng.bool() {
            out.push_str(self.ws_unit());
        }
        out.push('{');
        if self.rng.bool() {
            out.push_str(self.ws_unit());
        }
        self.push_newline(out, eol_mode);

        let field_indent = format!("{}{}", indent, self.indent_step());
        let field_count = self.rng.gen_range(5);
        for _ in 0..field_count {
            self.generate_field(out, eol_mode, &field_indent);
        }

        if depth < 3 {
            let child_count = self.rng.gen_range(3);
            for _ in 0..child_count {
                if self.rng.gen_range(5) == 0 {
                    self.push_newline(out, eol_mode);
                }
                let child_indent = format!("{}{}", indent, self.indent_step());
                self.generate_node(out, eol_mode, depth + 1, &child_indent);
            }
        }

        if self.rng.gen_range(6) == 0 {
            self.push_newline(out, eol_mode);
        }
        out.push_str(indent);
        out.push('}');
        if self.rng.bool() {
            out.push_str(self.ws_unit());
        }
        self.push_newline(out, eol_mode);
    }

    fn generate_field(&mut self, out: &mut String, eol_mode: usize, indent: &str) {
        let key = self.rng.pick(KEYS);
        let value_kind = self.rng.gen_range(6);

        out.push_str(indent);
        out.push_str(key);
        if self.rng.bool() {
            out.push(' ');
        }
        out.push(':');
        out.push_str(self.ws_unit());

        match value_kind {
            0 | 1 => {
                out.push('"');
                let pieces = 1 + self.rng.gen_range(4);
                for _ in 0..pieces {
                    out.push_str(self.rng.pick(STRING_PIECES));
                }
                out.push('"');
                self.push_newline(out, eol_mode);
            }
            2 => {
                out.push_str(self.rng.pick(BARE_VALUES));
                self.push_newline(out, eol_mode);
            }
            3 | 4 => {
                out.push('@');
                out.push_str(self.rng.pick(REF_IDS));
                if value_kind == 4 {
                    out.push_str(" as ");
                    out.push_str(self.rng.pick(ROLES));
                }
                self.push_newline(out, eol_mode);
            }
            _ => {
                let line_count = 1 + self.rng.gen_range(4);
                let mut lines = Vec::with_capacity(line_count);
                for _ in 0..line_count {
                    lines.push(self.rng.pick(PROSE_LINES));
                }
                let max_backticks = lines
                    .iter()
                    .map(|line| line.bytes().take_while(|b| *b == b'`').count())
                    .max()
                    .unwrap_or(0);
                let fence_len = (max_backticks + 1).max(3);
                let fence = "`".repeat(fence_len);

                out.push_str(&fence);
                if self.rng.bool() {
                    out.push_str(self.ws_unit());
                }
                self.push_newline(out, eol_mode);
                for line in lines {
                    out.push_str(line);
                    self.push_newline(out, eol_mode);
                }
                out.push_str(&fence);
                if self.rng.bool() {
                    out.push_str(self.ws_unit());
                }
                self.push_newline(out, eol_mode);
            }
        }
    }
}

fn assert_span(span: Span, len: usize, what: &str, id: &str) {
    assert!(span.start <= span.end, "{what} of {id}: start>end {span:?}");
    assert!(
        span.end <= len,
        "{what} of {id}: end out of bytes {span:?} > {len}"
    );
    assert!(
        span.start <= len,
        "{what} of {id}: start out of bytes {span:?} > {len}"
    );
}

fn check_node_spans(node: &Node, len: usize) {
    assert_span(node.span, len, "node.span", &node.id);
    assert_span(node.header_span, len, "node.header_span", &node.id);
    for field in &node.fields {
        assert_span(field.span, len, "field.span", &node.id);
        assert_span(field.key_span, len, "field.key_span", &node.id);
        assert_span(field.value_span, len, "field.value_span", &node.id);
    }
    for child in &node.children {
        check_node_spans(child, len);
    }
}

#[test]
fn generated_v0_documents_roundtrip_losslessly_and_have_in_bounds_spans() {
    let mut generator = Generator::new(0x5EED_1234_ABCD_9876);
    let mut seen_crlf = false;
    let mut seen_lf = false;
    let mut seen_string_escape = false;
    let mut seen_prose_markers = false;
    let mut seen_prose_backticks = false;
    let mut seen_ref_role = false;
    let mut seen_nested_children = false;

    for case in 0..50 {
        let eol_mode = case % 3;
        let input = generator.generate_document(eol_mode);
        let (green, file) = parse_cst("property.dall", &input).unwrap_or_else(|errors| {
            panic!("case {case} does not parse: {errors:?}\n--- input ---\n{input}\n--- end ---")
        });

        assert_eq!(
            green.to_string(),
            input,
            "case {case}: CST must preserve all bytes"
        );
        let parsed = parse_str("property.dall", &input)
            .unwrap_or_else(|errors| panic!("case {case}: parse_str failed: {errors:?}"));
        assert_eq!(parsed.id, file.root.id);
        assert_eq!(parsed.kind, file.root.kind);

        let node = &file.root;
        check_node_spans(node, input.len());

        if input.contains("\r\n") {
            seen_crlf = true;
        }
        if input.contains('\n') && !input.contains("\r\n") {
            seen_lf = true;
        }
        if input.contains("\\\"") || input.contains("\\\\") {
            seen_string_escape = true;
        }
        if input.contains("# literal")
            || input.contains("// neither")
            || input.contains("@ID literal")
        {
            seen_prose_markers = true;
        }
        if input.contains("````") || input.contains("```") {
            seen_prose_backticks = true;
        }
        if input.contains(" as ") {
            seen_ref_role = true;
        }
        if parsed
            .children
            .iter()
            .any(|child| !child.children.is_empty())
        {
            seen_nested_children = true;
        }
    }

    assert!(seen_lf, "generator must cover LF");
    assert!(seen_crlf, "generator must cover CRLF");
    assert!(seen_string_escape, "generator must cover string escapes");
    assert!(
        seen_prose_markers,
        "generator must cover prose with #, // and @ID"
    );
    assert!(
        seen_prose_backticks,
        "generator must cover internal backticks with a longer fence"
    );
    assert!(seen_ref_role, "generator must cover @ID as role refs");
    assert!(seen_nested_children, "generator must cover nested children");
}

#[test]
fn apply_set_changes_target_value_and_hash_dry_run_is_deterministic_and_check_stays_ok() {
    let dir = TempDir::new("apply");
    copy_dir_all(&demo_dir(), dir.path());
    let root = dir.path();
    let fr_path = root.join("requirements/FR-14.dall");
    let original = fs::read(&fr_path).unwrap();

    let project = load_project(root, Some("2026-12-22")).expect("demo loads");
    let fr = project.find_node("FR-14").expect("FR-14 exists");
    let priority = fr
        .fields
        .iter()
        .find(|field| field.key == "priority")
        .expect("priority exists");
    let old_value = priority.value.as_display();
    assert_eq!(old_value, "must");

    let ops = r#"{"ops":[{"op":"set","id":"FR-14","field":"priority","value":{"kind":"bare","value":"should"}}]}"#;

    let dry_first = apply_ops(root, ops, false, Some("2026-12-22")).expect("valid dry-run");
    assert!(dry_first.dry_run);
    assert_eq!(dry_first.changed_files, vec!["requirements/FR-14.dall"]);
    assert!(!dry_first.diff.is_empty());
    assert_eq!(
        fs::read(&fr_path).unwrap(),
        original,
        "dry-run must not modify the file"
    );

    let dry_second = apply_ops(root, ops, false, Some("2026-12-22")).expect("second dry-run");
    assert_eq!(
        dry_first.diff, dry_second.diff,
        "repeating dry-run must produce the same diff"
    );
    assert_eq!(fs::read(&fr_path).unwrap(), original);

    let written = apply_ops(root, ops, true, Some("2026-12-22")).expect("valid write");
    assert!(!written.dry_run);
    assert_eq!(written.diff, dry_first.diff);
    assert_eq!(written.changed_files, vec!["requirements/FR-14.dall"]);
    // `apply` never rewrites `_ack`: the edited node is reported as pending.
    let stale: Vec<&str> = written
        .stale_acks
        .iter()
        .map(|entry| entry.id.as_str())
        .collect();
    assert_eq!(stale, vec!["FR-14"], "stale acknowledgements: {stale:?}");
    assert!(
        written.ack_needed.is_empty(),
        "no node lost a required acknowledgement: {:?}",
        written.ack_needed
    );

    let updated = fs::read(&fr_path).unwrap();
    assert_ne!(updated, original);
    let old_text = String::from_utf8(original).unwrap();
    let new_text = String::from_utf8(updated).unwrap();
    let old_lines: Vec<&str> = old_text.lines().collect();
    let new_lines: Vec<&str> = new_text.lines().collect();
    assert_eq!(old_lines.len(), new_lines.len());
    let changed: Vec<usize> = old_lines
        .iter()
        .zip(new_lines.iter())
        .enumerate()
        .filter(|(_, (a, b))| a != b)
        .map(|(idx, _)| idx)
        .collect();
    assert_eq!(
        changed.len(),
        2,
        "only priority and _hash lines change: {changed:?}"
    );
    let changed_lines: Vec<&str> = changed.iter().map(|&idx| new_lines[idx]).collect();
    assert!(
        changed_lines.contains(&"  priority: should"),
        "{changed_lines:?}"
    );
    assert!(changed_lines
        .iter()
        .any(|line| line.starts_with("  _hash: h1_")));

    let reloaded = load_project(root, Some("2026-12-22")).expect("demo reloads");
    let diagnostics = validate_project(&reloaded, Some("2026-12-22"));
    // The project stays structurally valid; the only diagnostic is the pending
    // acknowledgement of the node that was just edited.
    assert!(
        diagnostics
            .iter()
            .all(|d| d.severity == documentall::model::Severity::Warning
                && d.code == "W-REF-STALE"
                && d.node.as_deref() == Some("FR-14")),
        "check must stay error-free after applying: {diagnostics:?}"
    );
    let fr = reloaded.find_node("FR-14").unwrap();
    let hash = documentall::identity::explicit_hash(fr).unwrap();
    assert_eq!(hash, documentall::identity::node_hash(fr));
    let ack = documentall::identity::explicit_ack(fr).unwrap();
    assert_ne!(
        ack,
        documentall::identity::compute_h2(fr, &|_: &str| None),
        "`_ack` is left untouched by apply and is now stale"
    );
}
