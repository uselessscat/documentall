use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use serde_json::Value as JsonValue;

use documentall::format::serialize_file;
use documentall::identity::{
    explicit_hash, explicit_nid, is_valid_hash, is_valid_nid, materialize_hash, node_hash, set_nid,
};
use documentall::model::{Diagnostic, Node, ParsedFile, Severity, Value};
use documentall::profile::FieldType;
use documentall::query;
use documentall::syntax::parse_file_str;
use documentall::validate::{load_project, validate_project, LoadedProject};

static TEMP_COUNTER: AtomicUsize = AtomicUsize::new(0);

const AS_OF: &str = "2026-12-22";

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
            "documentall-bank-test-{label}-{}-{nanos}-{count}",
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

fn manifest_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).to_path_buf()
}

fn bank_dir() -> PathBuf {
    manifest_dir().join("examples/bank")
}

fn negative_fixture(name: &str) -> PathBuf {
    manifest_dir().join("tests/fixtures/negative").join(name)
}

fn has_code(diagnostics: &[Diagnostic], code: &str) -> bool {
    diagnostics.iter().any(|d| d.code == code)
}

fn has_code_for(diagnostics: &[Diagnostic], code: &str, node: &str) -> bool {
    diagnostics
        .iter()
        .any(|d| d.code == code && d.node.as_deref() == Some(node))
}

fn run_bin(root: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_documentall"))
        .arg("--root")
        .arg(root)
        .args(args)
        .output()
        .unwrap()
}

fn parse_json(output: &Output) -> JsonValue {
    let stdout = String::from_utf8_lossy(&output.stdout);
    serde_json::from_str(&stdout).unwrap_or_else(|err| {
        panic!(
            "stdout is not valid JSON: {err}\nstdout:\n{stdout}\nstderr:\n{}",
            String::from_utf8_lossy(&output.stderr)
        )
    })
}

fn load_bank() -> LoadedProject {
    load_project(&bank_dir(), Some(AS_OF)).expect("examples/bank should load")
}

fn stamp_tree(node: &mut Node, prefix: &str, counter: &mut usize) {
    *counter += 1;
    let salt = prefix
        .bytes()
        .fold(0u128, |acc, b| acc.wrapping_add(b as u128));
    let nid = format!("n_{:032x}", (*counter as u128) * 1000 + salt);
    set_nid(node, &nid);
    for child in &mut node.children {
        stamp_tree(child, prefix, counter);
    }
    materialize_hash(node);
}

fn canonical_doc(source: &str, prefix: &str) -> String {
    let mut parsed = parse_file_str("test.dall", source).expect("source parses");
    let mut counter = 0usize;
    stamp_tree(&mut parsed.root, prefix, &mut counter);
    serialize_file(&parsed).expect("serializes")
}

fn write_negative_project(root: &Path, project: &str, docs: &[(&str, &str)]) {
    fs::write(
        root.join("documentall.toml"),
        format!("name = \"{project}\"\nschema = 2\n"),
    )
    .unwrap();
    for (rel, source) in docs {
        let path = root.join(rel);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, canonical_doc(source, "ab")).unwrap();
    }
}

#[test]
fn bank_golden_files_nodes_refs_assets_order_edges_identity_and_coverage() {
    let project = load_bank();
    assert_eq!(project.profile.project, "documentall-bank");
    assert_eq!(project.config.schema, 2);
    assert_eq!(project.files.len(), 7, "7 document .dall files");
    assert!(
        project
            .profile_files
            .iter()
            .any(|f| f.path == "types/bank.dall"),
        "definition files participate in the project"
    );

    let diagnostics = validate_project(&project, Some(AS_OF));
    assert!(
        diagnostics.is_empty(),
        "examples/bank must have no errors or warnings: {diagnostics:?}"
    );

    let nodes = project.all_nodes();
    assert_eq!(nodes.len(), 18, "18 nodes including children");

    let mut typed_refs: Vec<(String, String, String, Option<String>)> = Vec::new();
    let mut asset_fields: Vec<(String, String, String)> = Vec::new();
    for node in &nodes {
        let type_def = project
            .profile
            .types
            .get(&node.kind)
            .unwrap_or_else(|| panic!("unknown type {}", node.kind));
        for field in &node.fields {
            match &field.value {
                Value::Ref { id, role } => {
                    typed_refs.push((node.id.clone(), field.key.clone(), id.clone(), role.clone()))
                }
                Value::String { value } => {
                    let def = type_def
                        .fields
                        .get(&field.key)
                        .unwrap_or_else(|| panic!("unknown field {}.{}", node.kind, field.key));
                    if def.field_type == FieldType::Asset {
                        asset_fields.push((node.id.clone(), field.key.clone(), value.clone()));
                    }
                }
                _ => {}
            }
        }
    }

    assert_eq!(typed_refs.len(), 9, "9 exact typed references");
    let mut sorted_refs = typed_refs.clone();
    sorted_refs.sort();
    let mut expected_refs = vec![
        (
            "FR-14".to_string(),
            "derives_from".to_string(),
            "BP.AD.PR-3".to_string(),
            None,
        ),
        (
            "FR-14".to_string(),
            "relates".to_string(),
            "ADR.PRIV-2".to_string(),
            Some("constrained_by".to_string()),
        ),
        (
            "ADR.PRIV-2".to_string(),
            "relates".to_string(),
            "OBL-12".to_string(),
            Some("satisfies".to_string()),
        ),
        (
            "ADR.PRIV-2".to_string(),
            "supersedes".to_string(),
            "ADR.PRIV-1".to_string(),
            None,
        ),
        (
            "BP.AD.PR-3.BR-1".to_string(),
            "applies_to".to_string(),
            "BP.AD.PR-3.ACT-1".to_string(),
            None,
        ),
        (
            "BP.AD.PR-3.ACT-2".to_string(),
            "follows".to_string(),
            "BP.AD.PR-3.ACT-1".to_string(),
            None,
        ),
        (
            "BP.AD.PR-3.KPI-1".to_string(),
            "source".to_string(),
            "BP.AD.PR-3.ACT-2".to_string(),
            None,
        ),
        (
            "BP.AD.PR-3.BND-1".to_string(),
            "next".to_string(),
            "BP.AD.PR-4".to_string(),
            None,
        ),
        (
            "BP.AD.PR-4.ACT-1".to_string(),
            "follows".to_string(),
            "BP.AD.PR-3.ACT-2".to_string(),
            None,
        ),
    ];
    expected_refs.sort();
    assert_eq!(sorted_refs, expected_refs, "expected typed edges");

    asset_fields.sort();
    assert_eq!(asset_fields.len(), 3, "3 asset fields");
    assert_eq!(
        asset_fields,
        vec![
            (
                "BP.AD.PR-3".to_string(),
                "bpmn".to_string(),
                "assets/bpmn/BP.AD.PR-3.bpmn".to_string(),
            ),
            (
                "EV.CASE-1".to_string(),
                "schema".to_string(),
                "assets/contracts/case-updated.schema.json".to_string(),
            ),
            (
                "LEGAL.PRIV".to_string(),
                "source".to_string(),
                "assets/legacy/OBL-12.rst".to_string(),
            ),
        ]
    );

    let process = project.find_node("BP.AD.PR-3").expect("process PR-3");
    let child_ids: Vec<&str> = process.children.iter().map(|c| c.id.as_str()).collect();
    assert_eq!(
        child_ids,
        vec![
            "BP.AD.PR-3.ACT-1",
            "BP.AD.PR-3.BR-1",
            "BP.AD.PR-3.ACT-2",
            "BP.AD.PR-3.KPI-1",
            "BP.AD.PR-3.BND-1",
        ],
        "exact child order of BP.AD.PR-3"
    );

    // Canonical kinds: the bank requirement uses a composed project type and
    // everything else comes from the standard library namespace.
    assert_eq!(project.find_node("FR-14").unwrap().kind, "bank::fr");
    for (id, kind) in [
        ("ADR.PRIV-1", "_std::docs::adr"),
        ("ADR.PRIV-2", "_std::docs::adr"),
    ] {
        let adr = project
            .find_node(id)
            .unwrap_or_else(|| panic!("missing {id}"));
        assert_eq!(adr.kind, kind);
    }
    let obligation = project.find_node("OBL-12").expect("OBL-12 exists");
    assert_eq!(obligation.kind, "_std::docs::obligation");
    assert_eq!(
        project.parent_of("OBL-12").map(|node| node.id.as_str()),
        Some("LEGAL.PRIV")
    );

    // The composed bank type unions the standard fields and adds its own.
    let bank_fr = &project.profile.types["bank::fr"];
    assert_eq!(bank_fr.components, vec!["_std::docs::fr".to_string()]);
    assert!(bank_fr.fields.contains_key("risk_class"));
    assert!(bank_fr.fields.contains_key("statement"));
    assert_eq!(bank_fr.fields["statement"].origin, "_std::docs::fr");
    assert_eq!(bank_fr.fields["risk_class"].origin, "bank::fr");
    assert_eq!(bank_fr.children, vec!["_std::docs::ac".to_string()]);

    // Explicit identity and local hashes are valid, unique and deterministic.
    let second = load_bank();
    let second_nodes = second.all_nodes();
    assert_eq!(nodes.len(), second_nodes.len());
    let mut seen_nids = std::collections::BTreeSet::new();
    for (a, b) in nodes.iter().zip(second_nodes.iter()) {
        assert_eq!(a.id, b.id);
        assert_eq!(a.kind, b.kind);
        let nid = explicit_nid(a).expect("_nid present");
        assert!(is_valid_nid(nid), "{nid}");
        assert!(seen_nids.insert(nid.to_string()), "duplicate nid {nid}");
        assert_eq!(nid, explicit_nid(b).unwrap());
        let hash = explicit_hash(a).expect("_hash present");
        assert!(is_valid_hash(hash), "{hash}");
        assert_eq!(hash, node_hash(a));
        assert_eq!(hash, node_hash(b));
    }

    let gaps = query::trace_gaps(&project, Some(AS_OF));
    assert!(gaps["gaps"].as_array().unwrap().is_empty());
    assert!(query::trace_gap_diagnostics(&project, Some(AS_OF)).is_empty());
}

#[test]
fn bank_cli_check_reports_expected_counts() {
    let output = run_bin(&bank_dir(), &["check", "--json"]);
    assert_eq!(
        output.status.code(),
        Some(0),
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let json = parse_json(&output);
    assert_eq!(json["ok"], true);
    assert_eq!(json["data"]["ok"], true);
    assert_eq!(json["data"]["files"], 7);
    assert_eq!(json["data"]["nodes"], 18);
    assert_eq!(json["data"]["typed_refs"], 9);
    assert_eq!(json["data"]["errors"], 0);
    assert_eq!(json["data"]["warnings"], 0);
    assert!(json["diagnostics"].as_array().unwrap().is_empty());
}

#[test]
fn bank_cli_fmt_check_is_canonical() {
    let output = run_bin(&bank_dir(), &["fmt", "--check", "--json"]);
    assert_eq!(output.status.code(), Some(0));
    let json = parse_json(&output);
    assert_eq!(json["ok"], true);
    assert!(json["data"]["changed_files"].as_array().unwrap().is_empty());
}

#[test]
fn parser_negative_fixture_reports_syntax() {
    let errors = load_project(&negative_fixture("parser"), Some(AS_OF))
        .expect_err("broken parser fixture must not load");
    assert!(has_code(&errors, "E-SYNTAX"), "{errors:?}");
    assert!(errors.iter().all(|d| d.severity == Severity::Error));
}

#[test]
fn schema_negative_fixture_reports_each_schema_error() {
    let project =
        load_project(&negative_fixture("schema"), Some(AS_OF)).expect("schema fixture loads");
    let diagnostics = validate_project(&project, Some(AS_OF));
    assert!(
        has_code_for(&diagnostics, "E-TYPE-UNKNOWN", "M-1"),
        "{diagnostics:?}"
    );
    assert!(
        diagnostics.iter().any(|d| {
            d.code == "E-FIELD-UNKNOWN"
                && d.node.as_deref() == Some("FR-UNKNOWN-FIELD")
                && d.field.as_deref() == Some("bogus")
        }),
        "{diagnostics:?}"
    );
    assert!(
        diagnostics.iter().any(|d| {
            d.code == "E-FIELD-MISSING"
                && d.node.as_deref() == Some("FR-MISSING")
                && d.field.as_deref() == Some("title")
        }),
        "{diagnostics:?}"
    );
    assert!(
        diagnostics.iter().any(|d| {
            d.code == "E-ENUM"
                && d.node.as_deref() == Some("FR-BAD-ENUM")
                && d.field.as_deref() == Some("status")
        }),
        "{diagnostics:?}"
    );
    assert!(
        diagnostics.iter().any(|d| {
            d.code == "E-DATE"
                && d.node.as_deref() == Some("ADR-BAD-DATE")
                && d.field.as_deref() == Some("date")
        }),
        "{diagnostics:?}"
    );
}

#[test]
fn reference_negative_fixture_reports_each_reference_error() {
    let project = load_project(&negative_fixture("references"), Some(AS_OF))
        .expect("references fixture loads");
    let diagnostics = validate_project(&project, Some(AS_OF));
    assert!(
        has_code_for(&diagnostics, "E-REF-NOT-FOUND", "FR-BROKEN-REF"),
        "{diagnostics:?}"
    );
    assert!(
        has_code_for(&diagnostics, "E-REF-TYPE", "FR-WRONG-TARGET"),
        "{diagnostics:?}"
    );
    assert!(
        has_code_for(&diagnostics, "E-ROLE", "FR-BAD-ROLE"),
        "{diagnostics:?}"
    );
    assert!(
        diagnostics
            .iter()
            .any(|d| d.code == "E-CYCLE" && d.field.as_deref() == Some("supersedes")),
        "{diagnostics:?}"
    );
    assert!(
        has_code_for(&diagnostics, "E-ID-DUPLICATE", "FR-DUP"),
        "{diagnostics:?}"
    );
}

#[test]
fn diagram_negative_fixture_reports_refs_and_missing_fields() {
    let project =
        load_project(&negative_fixture("diagrams"), Some(AS_OF)).expect("diagrams fixture loads");
    let diagnostics = validate_project(&project, Some(AS_OF));
    assert!(
        has_code_for(&diagnostics, "E-REF-NOT-FOUND", "D-BROKEN"),
        "{diagnostics:?}"
    );
    assert!(
        diagnostics.iter().any(|d| {
            d.code == "E-REF-TYPE"
                && d.node.as_deref() == Some("A-WRONG-FROM")
                && d.field.as_deref() == Some("from")
        }),
        "{diagnostics:?}"
    );
    assert!(
        diagnostics.iter().any(|d| {
            d.code == "E-FIELD-MISSING"
                && d.node.as_deref() == Some("D-NO-TITLE")
                && d.field.as_deref() == Some("title")
        }),
        "{diagnostics:?}"
    );
    assert!(
        diagnostics.iter().any(|d| {
            d.code == "E-FIELD-MISSING"
                && d.node.as_deref() == Some("A-NO-FROM")
                && d.field.as_deref() == Some("from")
        }),
        "{diagnostics:?}"
    );
}

#[test]
fn coverage_negative_fixture_reports_requires_child_and_incoming_excluding_self_refs() {
    let project =
        load_project(&negative_fixture("coverage"), Some(AS_OF)).expect("coverage fixture loads");
    let diagnostics = validate_project(&project, Some(AS_OF));
    assert!(
        diagnostics.iter().any(|d| {
            d.code == "E-COVERAGE-REQUIRES_CHILD"
                && d.node.as_deref() == Some("FR-NO-AC")
                && d.severity == Severity::Error
        }),
        "{diagnostics:?}"
    );
    for id in ["OBL-NONE", "OBL-SELF"] {
        assert!(
            diagnostics.iter().any(|d| {
                d.code == "E-COVERAGE-REQUIRES_INCOMING"
                    && d.node.as_deref() == Some(id)
                    && d.severity == Severity::Error
            }),
            "missing incoming coverage gap for {id}: {diagnostics:?}"
        );
    }
}

#[test]
fn source_negative_fixture_reports_expiry_digest_snapshot_and_pending() {
    let project = load_project(&negative_fixture("sources"), Some("2026-06-01"))
        .expect("sources fixture loads");
    let diagnostics = validate_project(&project, Some("2026-06-01"));
    assert!(
        has_code_for(&diagnostics, "E-SOURCE-EXPIRED", "S-EXPIRED"),
        "{diagnostics:?}"
    );
    assert!(
        diagnostics.iter().any(|d| {
            d.code == "W-SOURCE-NO-SNAPSHOT"
                && d.node.as_deref() == Some("S-NO-SNAPSHOT")
                && d.severity == Severity::Warning
        }),
        "{diagnostics:?}"
    );
    assert!(
        has_code_for(&diagnostics, "E-SOURCE-DIGEST-MISMATCH", "S-BAD-DIGEST"),
        "{diagnostics:?}"
    );
    assert!(
        diagnostics.iter().any(|d| {
            d.code == "W-SOURCE-PENDING"
                && d.node.as_deref() == Some("S-PENDING")
                && d.severity == Severity::Warning
        }),
        "{diagnostics:?}"
    );
}

#[test]
fn broken_internal_links_block_graph_read_commands_with_json_envelope() {
    let dir = TempDir::new("blocking-links");
    let root = dir.path();
    write_negative_project(
        root,
        "blocking-links",
        &[(
            "requirements/FR-14.dall",
            "use _std::docs::fr\n\nfr FR-14 {\n  title: \"Broken link\"\n  status: draft\n  statement: \"Nonexistent reference.\"\n  derives_from: @NO-EXISTE\n}\n",
        )],
    );

    for args in [
        vec!["get", "FR-14", "--json"],
        vec!["refs", "FR-14", "--json"],
        vec!["impact", "FR-14", "--json"],
        vec!["context", "FR-14", "--json"],
    ] {
        let output = run_bin(root, &args);
        assert_eq!(output.status.code(), Some(1), "args={args:?}");
        let json = parse_json(&output);
        assert_eq!(json["ok"], false, "args={args:?}");
        assert!(json["data"].is_null(), "no graph for args={args:?}");
        assert!(
            json["diagnostics"]
                .as_array()
                .unwrap()
                .iter()
                .any(|d| d["code"] == "E-REF-NOT-FOUND"),
            "args={args:?}: {json}"
        );
    }
}

#[test]
fn missing_std_import_is_a_load_error() {
    // A canonical standard-library name without a file-local `use` is a load
    // error: the standard library must be imported manually.
    let dir = TempDir::new("missing-import");
    let root = dir.path();
    write_negative_project(
        root,
        "missing-import",
        &[(
            "requirements/FR-14.dall",
            "_std::docs::fr FR-14 {\n  title: \"No import\"\n  status: draft\n  statement: \"Body.\"\n}\n",
        )],
    );
    let errors = load_project(root, None).expect_err("std type without import must not load");
    assert!(has_code(&errors, "E-IMPORT-REQUIRED"), "{errors:?}");

    // A bare name that no import provides is simply an unknown type.
    let dir = TempDir::new("unknown-kind");
    write_negative_project(
        dir.path(),
        "unknown-kind",
        &[(
            "requirements/FR-14.dall",
            "fr FR-14 {\n  title: \"No import\"\n  status: draft\n  statement: \"Body.\"\n}\n",
        )],
    );
    let project = load_project(dir.path(), None).expect("unknown kinds still load");
    let diagnostics = validate_project(&project, None);
    assert!(has_code(&diagnostics, "E-TYPE-UNKNOWN"), "{diagnostics:?}");
}

#[test]
fn canonical_use_block_is_preserved_by_serialization() {
    let source = "use _std::docs::fr\n\nfr FR-1 {\n  title: \"x\"\n  status: draft\n  statement: \"Body.\"\n}\n";
    let parsed = parse_file_str("x.dall", source).expect("parses");
    let text = serialize_file(&parsed).expect("serializes");
    assert!(text.starts_with("use _std::docs::fr\n\n"), "{text}");
    let reparsed: ParsedFile = parse_file_str("x.dall", &text).expect("reparses");
    assert_eq!(reparsed.imports.len(), 1);
    assert_eq!(serialize_file(&reparsed).unwrap(), text);
}
