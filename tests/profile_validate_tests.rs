use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use sha2::{Digest, Sha256};

use documentall::identity::node_nid;
use documentall::model::{Field, Node, Severity, Span, Value};
use documentall::profile::{
    load_profile, merge_std, parse_profile_str, profile_schema_json, CoverageKind, FieldType,
};
use documentall::syntax::MAX_FILE_BYTES;
use documentall::validate::{
    load_project, source_status, validate_project, LoadedFile, LoadedProject, SourceStatus,
};

static TEMP_COUNTER: AtomicUsize = AtomicUsize::new(0);

struct TempDir {
    path: PathBuf,
}

impl TempDir {
    fn new(prefix: &str) -> Self {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let count = TEMP_COUNTER.fetch_add(1, Ordering::SeqCst);
        let path = std::env::temp_dir().join(format!(
            "documentall-test-{prefix}-{}-{nanos}-{count}",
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

fn span() -> Span {
    Span::new(0, 8)
}

fn bare(value: &str) -> Value {
    Value::Bare {
        value: value.to_string(),
    }
}

fn string(value: &str) -> Value {
    Value::String {
        value: value.to_string(),
    }
}

fn prose(value: &str) -> Value {
    Value::Prose {
        value: value.to_string(),
    }
}

fn reference(id: &str, role: Option<&str>) -> Value {
    Value::Ref {
        id: id.to_string(),
        role: role.map(str::to_string),
    }
}

fn field(key: &str, value: Value) -> Field {
    Field {
        key: key.to_string(),
        value,
        span: span(),
        key_span: span(),
        value_span: span(),
    }
}

fn node_in_file(file: &str, kind: &str, id: &str, fields: Vec<Field>, children: Vec<Node>) -> Node {
    Node {
        kind: kind.to_string(),
        id: id.to_string(),
        span: span(),
        header_span: span(),
        fields,
        children,
        file: file.to_string(),
    }
}

fn node(kind: &str, id: &str, fields: Vec<Field>, children: Vec<Node>) -> Node {
    node_in_file("test.dall", kind, id, fields, children)
}

fn project(profile: documentall::profile::Profile, root: &Node) -> LoadedProject {
    LoadedProject {
        root_dir: PathBuf::from("."),
        profile,
        files: vec![LoadedFile {
            path: root.file.clone(),
            bytes: "x".repeat(256),
            root: root.clone(),
        }],
    }
}

fn project_with_roots(
    root_dir: &Path,
    profile: documentall::profile::Profile,
    roots: Vec<Node>,
) -> LoadedProject {
    LoadedProject {
        root_dir: root_dir.to_path_buf(),
        profile,
        files: roots
            .into_iter()
            .map(|root| LoadedFile {
                path: root.file.clone(),
                bytes: "x".repeat(256),
                root,
            })
            .collect(),
    }
}

fn has_code(diagnostics: &[documentall::model::Diagnostic], code: &str) -> bool {
    diagnostics.iter().any(|d| d.code == code)
}

const CUSTOM_PROFILE: &str = r#"
project = "my-project"
use_std = false

[types.fr]
label = "Functional requirement"
allow_children = ["ac"]

[types.fr.fields.title]
type = "string"
required = true

[types.fr.fields.status]
type = "enum"
values = ["draft", "approved"]
required = true

[types.fr.fields.statement]
type = "prose"
required = true

[types.fr.fields.derives_from]
type = "ref"
targets = ["process"]
roles = ["constrained_by"]
many = true

[types.fr.fields.bpmn]
type = "asset"

[types.fr.fields.url]
type = "external"

[types.fr.fields.relates]
type = "ref"
targets = ["obligation"]
many = true

[types.ac]
[types.adr]
[types.adr.fields.relates]
type = "ref"
targets = ["obligation"]
many = true
[types.obligation]
[types.process]

[[coverage]]
kind = "requires_child"
source_type = "fr"
when_field = "status"
when_value = "approved"
child_type = "ac"
severity = "warning"
message = "FR approved without AC"

[[coverage]]
kind = "requires_incoming"
target_type = "obligation"
from_types = ["fr", "adr"]
field = "relates"
"#;

#[test]
fn parses_custom_profile_without_stdlib() {
    let profile = parse_profile_str(CUSTOM_PROFILE).unwrap();
    assert_eq!(profile.project, "my-project");
    assert!(!profile.use_std);
    assert!(profile.types.contains_key("fr"));
    assert!(!profile.types.contains_key("source"));
    assert!(!profile.types.contains_key("class"));

    let fr = &profile.types["fr"];
    assert_eq!(fr.label.as_deref(), Some("Functional requirement"));
    assert_eq!(fr.allow_children, Some(vec!["ac".to_string()]));
    assert_eq!(fr.fields["title"].field_type, FieldType::String);
    assert!(fr.fields["title"].required);
    assert!(!fr.fields["title"].many);
    assert_eq!(fr.fields["status"].field_type, FieldType::Enum);
    assert_eq!(fr.fields["status"].values, vec!["draft", "approved"]);
    assert_eq!(fr.fields["statement"].field_type, FieldType::Prose);
    assert_eq!(fr.fields["derives_from"].field_type, FieldType::Ref);
    assert_eq!(fr.fields["derives_from"].targets, vec!["process"]);
    assert_eq!(fr.fields["derives_from"].roles, vec!["constrained_by"]);
    assert!(fr.fields["derives_from"].many);
    assert!(!fr.fields["derives_from"].required);
    assert_eq!(fr.fields["bpmn"].field_type, FieldType::Asset);
    assert_eq!(fr.fields["url"].field_type, FieldType::External);

    assert_eq!(profile.coverage.len(), 2);
    assert_eq!(profile.coverage[0].kind, CoverageKind::RequiresChild);
    assert_eq!(profile.coverage[0].severity, Severity::Warning);
    assert_eq!(
        profile.coverage[0].message.as_deref(),
        Some("FR approved without AC")
    );
    assert_eq!(profile.coverage[1].kind, CoverageKind::RequiresIncoming);
    assert_eq!(profile.coverage[1].severity, Severity::Error);
    assert_eq!(profile.coverage[1].from_types, vec!["fr", "adr"]);
}

#[test]
fn defaults_and_profile_errors() {
    let default = parse_profile_str("").unwrap();
    assert_eq!(default.project, "documentall");
    assert!(!default.use_std);
    assert!(default.types.is_empty());

    let unknown = parse_profile_str("unknown_key = 1\n").unwrap_err();
    assert!(unknown.iter().any(|d| d.code == "E-PROFILE-PARSE"));
    assert!(unknown.iter().all(|d| d.file == "documentall.toml"));

    let reserved = parse_profile_str(
        r#"
[types.doc.fields.nid]
type = "string"

[types.doc.fields.hash]
type = "string"
"#,
    )
    .unwrap_err();
    let reserved_codes: Vec<_> = reserved.iter().map(|d| d.code.as_str()).collect();
    assert_eq!(
        reserved_codes
            .iter()
            .filter(|c| **c == "E-PROFILE-RESERVED")
            .count(),
        2
    );

    let invalid_rule = parse_profile_str(
        r#"
[[coverage]]
kind = "requires_child"
source_type = "fr"
"#,
    )
    .unwrap_err();
    assert!(invalid_rule.iter().any(|d| d.code == "E-PROFILE-INVALID"));
}

#[test]
fn missing_profile_file_is_diagnosed() {
    let dir = TempDir::new("missing-profile");
    let errors = load_profile(dir.path()).unwrap_err();
    assert_eq!(errors.len(), 1);
    assert_eq!(errors[0].code, "E-PROFILE-MISSING");
    assert_eq!(errors[0].file, "documentall.toml");
}

#[test]
fn stdlib_merges_and_user_override_wins() {
    let text = r#"
project = "with-std"
use_std = true

[types.fr]
label = "Custom FR"

[types.fr.fields.status]
type = "enum"
values = ["draft", "approved"]

[types.fr.fields.only_this]
type = "string"
"#;
    let mut profile = parse_profile_str(text).unwrap();
    assert!(profile.use_std);
    assert!(profile.types.contains_key("fr"));
    assert_eq!(profile.types["fr"].label.as_deref(), Some("Custom FR"));
    assert!(profile.types["fr"].fields.contains_key("only_this"));
    assert!(!profile.types["fr"].fields.contains_key("title"));
    // Standard types are added.
    assert!(profile.types.contains_key("ac"));
    assert!(profile.types.contains_key("source"));
    assert!(profile.types.contains_key("class"));
    // Standard coverage rules are merged too.
    assert!(profile
        .coverage
        .iter()
        .any(|rule| rule.kind == CoverageKind::RequiresChild
            && rule.source_type.as_deref() == Some("fr")));
    assert!(profile
        .coverage
        .iter()
        .any(|rule| rule.kind == CoverageKind::RequiresIncoming
            && rule.target_type.as_deref() == Some("obligation")));

    // merge_std is idempotent and can be called directly.
    let coverage_len = profile.coverage.len();
    let types_len = profile.types.len();
    merge_std(&mut profile);
    assert_eq!(profile.coverage.len(), coverage_len);
    assert_eq!(profile.types.len(), types_len);

    // use_std=false does not add std types.
    let plain = parse_profile_str("project = \"x\"\nuse_std = false\n").unwrap();
    assert!(plain.types.is_empty());
    assert!(plain.coverage.is_empty());
}

#[test]
fn stdlib_contains_required_types_and_valid_shape() {
    let profile = parse_profile_str("use_std = true\n").unwrap();
    for kind in [
        "fr",
        "nfr",
        "ac",
        "adr",
        "process",
        "activity",
        "rule",
        "kpi",
        "boundary",
        "obligation",
        "contract",
        "risk",
        "runbook",
        "term",
        "testcase",
        "evidence",
        "source",
        "diagram",
        "class",
        "interface",
        "component",
        "actor",
        "usecase",
        "state",
        "lifeline",
        "entity",
        "association",
        "generalization",
        "realization",
        "dependency",
        "include",
        "message",
        "transition",
        "flow",
    ] {
        assert!(profile.types.contains_key(kind), "missing std type {kind}");
    }

    let source = &profile.types["source"];
    assert_eq!(source.fields["url"].field_type, FieldType::External);
    assert!(source.fields["url"].required);
    assert_eq!(source.fields["title"].field_type, FieldType::String);
    assert!(!source.fields["digest"].required);
    assert!(!source.fields["snapshot"].required);
    assert!(!source.fields["valid_until"].required);
    assert_eq!(source.fields["checked_at"].field_type, FieldType::Date);

    let diagram = &profile.types["diagram"];
    assert_eq!(diagram.fields["kind"].field_type, FieldType::Enum);
    assert!(diagram.fields["shows"].many);
    assert_eq!(diagram.fields["shows"].targets, vec!["*"]);

    let association = &profile.types["association"];
    for target in ["class", "entity", "component"] {
        assert!(association.fields["from"]
            .targets
            .iter()
            .any(|t| t == target));
        assert!(association.fields["to"].targets.iter().any(|t| t == target));
    }
    assert!(profile.types["fr"].allow_children == Some(vec!["ac".to_string()]));
    assert!(profile.types["adr"].fields["supersedes"].acyclic);
    assert!(profile.types["adr"].fields["supersedes"].field_type == FieldType::Ref);
}

#[test]
fn stdlib_dall_files_match_expected_types_fields_and_rules() {
    let profile = parse_profile_str("use_std = true\n").unwrap();
    let expected_types = [
        "ac",
        "activity",
        "actor",
        "adr",
        "association",
        "boundary",
        "class",
        "component",
        "contract",
        "decision",
        "dependency",
        "diagram",
        "entity",
        "event_contract",
        "evidence",
        "flow",
        "fr",
        "generalization",
        "include",
        "interface",
        "kpi",
        "legal",
        "lifeline",
        "message",
        "nfr",
        "obligation",
        "process",
        "realization",
        "risk",
        "rule",
        "runbook",
        "scenario",
        "source",
        "state",
        "term",
        "testcase",
        "transition",
        "usecase",
    ];
    assert_eq!(profile.types.len(), expected_types.len());
    for kind in expected_types {
        assert!(profile.types.contains_key(kind), "missing std type {kind}");
    }

    let fr = &profile.types["fr"];
    assert_eq!(fr.label.as_deref(), Some("Functional requirement"));
    assert_eq!(fr.allow_children, Some(vec!["ac".to_string()]));
    assert_eq!(fr.fields.len(), 10);
    assert_eq!(
        fr.fields["status"].values,
        vec!["draft", "approved", "rejected", "deprecated"]
    );
    assert!(fr.fields["status"].required);
    assert_eq!(fr.fields["statement"].field_type, FieldType::Prose);
    assert_eq!(
        fr.fields["relates"].targets,
        vec![
            "adr",
            "obligation",
            "risk",
            "contract",
            "process",
            "fr",
            "nfr"
        ]
    );
    assert_eq!(
        fr.fields["relates"].roles,
        vec![
            "constrained_by",
            "satisfies",
            "refines",
            "depends_on",
            "relates_to"
        ]
    );
    assert!(fr.fields["relates"].many);
    assert_eq!(fr.fields["bpmn"].field_type, FieldType::Asset);
    assert_eq!(fr.fields["url"].field_type, FieldType::External);

    let process = &profile.types["process"];
    assert_eq!(
        process.allow_children,
        Some(vec![
            "activity".to_string(),
            "decision".to_string(),
            "rule".to_string(),
            "kpi".to_string(),
            "boundary".to_string(),
        ])
    );
    assert_eq!(
        profile.types["legal"].allow_children,
        Some(vec!["obligation".to_string()])
    );
    assert_eq!(
        profile.types["event_contract"].allow_children,
        Some(vec!["scenario".to_string()])
    );

    let adr = &profile.types["adr"];
    assert_eq!(adr.label.as_deref(), Some("Architecture decision"));
    assert_eq!(adr.fields["supersedes"].targets, vec!["adr"]);
    assert!(adr.fields["supersedes"].acyclic);
    assert!(adr.fields["supersedes"].field_type == FieldType::Ref);
    assert_eq!(adr.fields["options"].field_type, FieldType::Scalar);
    assert!(adr.fields["options"].many);

    let diagram = &profile.types["diagram"];
    assert_eq!(diagram.fields["shows"].targets, vec!["*"]);
    assert!(diagram.fields["shows"].many);
    assert_eq!(diagram.fields["kind"].values.len(), 7);

    let source = &profile.types["source"];
    assert_eq!(source.fields["url"].field_type, FieldType::External);
    assert!(source.fields["url"].required);
    assert_eq!(source.fields["checked_at"].field_type, FieldType::Date);
    assert_eq!(source.fields["snapshot"].field_type, FieldType::Asset);
    assert!(!source.fields["snapshot"].required);

    let kpi = &profile.types["kpi"];
    assert_eq!(kpi.fields["target"].field_type, FieldType::Number);
    assert_eq!(
        kpi.fields["comparison"].values,
        vec!["lt", "lte", "gt", "gte", "eq"]
    );

    assert_eq!(profile.coverage.len(), 2);
    let child_rule = &profile.coverage[0];
    assert_eq!(child_rule.kind, CoverageKind::RequiresChild);
    assert_eq!(child_rule.source_type.as_deref(), Some("fr"));
    assert_eq!(child_rule.when_field.as_deref(), Some("status"));
    assert_eq!(child_rule.when_value.as_deref(), Some("approved"));
    assert_eq!(child_rule.child_type.as_deref(), Some("ac"));
    assert!(child_rule.from_types.is_empty());
    assert_eq!(child_rule.severity, Severity::Error);
    assert_eq!(
        child_rule.message.as_deref(),
        Some("An approved FR must have at least one child AC")
    );

    let incoming_rule = &profile.coverage[1];
    assert_eq!(incoming_rule.kind, CoverageKind::RequiresIncoming);
    assert_eq!(incoming_rule.target_type.as_deref(), Some("obligation"));
    assert_eq!(incoming_rule.when_field.as_deref(), Some("status"));
    assert_eq!(incoming_rule.when_value.as_deref(), Some("active"));
    assert_eq!(incoming_rule.from_types, vec!["fr", "adr"]);
    assert_eq!(incoming_rule.severity, Severity::Error);
    assert_eq!(
        incoming_rule.message.as_deref(),
        Some("An active obligation must be referenced by an FR or an ADR")
    );
}

#[test]
fn stdlib_directory_contains_one_dall_per_type_and_coverage_rule() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("src/domain/stdlib");
    assert!(
        !Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("src/domain/stdlib.toml")
            .exists(),
        "old stdlib.toml must be removed"
    );

    let mut type_files: Vec<String> = fs::read_dir(&root)
        .expect("stdlib directory")
        .filter_map(|entry| entry.ok())
        .filter(|entry| entry.path().is_file())
        .filter_map(|entry| {
            let name = entry.file_name().to_string_lossy().into_owned();
            name.strip_suffix(".dall").map(str::to_string)
        })
        .collect();
    type_files.sort();
    let expected_types: Vec<String> = [
        "ac",
        "activity",
        "actor",
        "adr",
        "association",
        "boundary",
        "class",
        "component",
        "contract",
        "decision",
        "dependency",
        "diagram",
        "entity",
        "event_contract",
        "evidence",
        "flow",
        "fr",
        "generalization",
        "include",
        "interface",
        "kpi",
        "legal",
        "lifeline",
        "message",
        "nfr",
        "obligation",
        "process",
        "realization",
        "risk",
        "rule",
        "runbook",
        "scenario",
        "source",
        "state",
        "term",
        "testcase",
        "transition",
        "usecase",
    ]
    .into_iter()
    .map(str::to_string)
    .collect();
    assert_eq!(type_files, expected_types);

    let mut coverage_files: Vec<String> = fs::read_dir(root.join("coverage"))
        .expect("stdlib coverage directory")
        .filter_map(|entry| entry.ok())
        .filter(|entry| entry.path().is_file())
        .filter_map(|entry| {
            let name = entry.file_name().to_string_lossy().into_owned();
            name.strip_suffix(".dall").map(str::to_string)
        })
        .collect();
    coverage_files.sort();
    assert_eq!(
        coverage_files,
        vec![
            "fr-approved-has-ac".to_string(),
            "obligation-active-covered".to_string()
        ]
    );
}

#[test]
fn schema_json_describes_types_fields_and_coverage() {
    let profile = parse_profile_str(CUSTOM_PROFILE).unwrap();
    let schema = profile_schema_json(&profile);
    assert_eq!(schema["project"], "my-project");
    assert_eq!(schema["types"]["fr"]["fields"]["status"]["type"], "enum");
    assert_eq!(schema["types"]["fr"]["fields"]["status"]["required"], true);
    assert_eq!(schema["types"]["fr"]["fields"]["status"]["many"], false);
    assert_eq!(
        schema["types"]["fr"]["fields"]["derives_from"]["roles"][0],
        "constrained_by"
    );
    assert_eq!(
        schema["types"]["fr"]["fields"]["derives_from"]["targets"][0],
        "process"
    );
    assert_eq!(
        schema["types"]["fr"]["fields"]["derives_from"]["many"],
        true
    );
    assert_eq!(schema["coverage"][0]["kind"], "requires_child");
    assert_eq!(schema["coverage"][0]["severity"], "warning");

    let std_schema = profile_schema_json(&parse_profile_str("use_std = true\n").unwrap());
    assert_eq!(
        std_schema["types"]["source"]["fields"]["url"]["type"],
        "external"
    );
    assert!(std_schema["types"].get("diagram").is_some());
}

fn basic_profile() -> documentall::profile::Profile {
    parse_profile_str(
        r#"
[types.doc]
allow_children = ["item"]

[types.doc.fields.title]
type = "string"
required = true

[types.doc.fields.status]
type = "enum"
values = ["draft", "approved"]
required = true

[types.doc.fields.body]
type = "prose"

[types.doc.fields.when]
type = "date"

[types.doc.fields.count]
type = "number"

[types.doc.fields.enabled]
type = "bool"

[types.doc.fields.snapshot]
type = "asset"

[types.doc.fields.url]
type = "external"

[types.doc.fields.tags]
type = "string"
many = true

[types.item.fields.title]
type = "string"
"#,
    )
    .unwrap()
}

#[test]
fn validates_ids_types_children_and_fields() {
    let profile = basic_profile();

    // Duplicate ID across two files.
    let a = node_in_file(
        "a.dall",
        "doc",
        "DOC-1",
        vec![
            field("title", string("A")),
            field("status", bare("approved")),
        ],
        vec![],
    );
    let b = node_in_file(
        "b.dall",
        "doc",
        "DOC-1",
        vec![field("title", string("B")), field("status", bare("draft"))],
        vec![],
    );
    let duplicated_project = project_with_roots(Path::new("."), profile.clone(), vec![a, b]);
    let diags = validate_project(&duplicated_project, None);
    assert!(has_code(&diags, "E-ID-DUPLICATE"), "{diags:?}");

    // Unknown type.
    let unknown = node("mystery", "M-1", vec![], vec![]);
    let diags = validate_project(&project(profile.clone(), &unknown), None);
    assert!(has_code(&diags, "E-TYPE-UNKNOWN"), "{diags:?}");

    // Forbidden child type.
    let child = node("item", "I-1", vec![field("title", string("ok"))], vec![]);
    let doc = node(
        "doc",
        "D-1",
        vec![
            field("title", string("Doc")),
            field("status", bare("draft")),
            field("bogus", string("x")),
            field("title", string("dup")),
        ],
        vec![child],
    );
    // Make the child forbidden by using a different parent with allow_children = ["item"].
    let doc2 = node(
        "doc",
        "D-2",
        vec![
            field("title", string("Doc")),
            field("status", bare("draft")),
        ],
        vec![node("doc", "D-3", vec![], vec![])],
    );
    let diags = validate_project(&project(profile.clone(), &doc), None);
    assert!(has_code(&diags, "E-FIELD-UNKNOWN"), "{diags:?}");
    assert!(has_code(&diags, "E-FIELD-DUPLICATE"), "{diags:?}");
    assert!(!has_code(&diags, "E-CHILD-TYPE"), "{diags:?}");

    let diags = validate_project(&project(profile.clone(), &doc2), None);
    assert!(has_code(&diags, "E-CHILD-TYPE"), "{diags:?}");

    // Missing required fields.
    let minimal = node("doc", "D-4", vec![field("body", prose("text"))], vec![]);
    let diags = validate_project(&project(profile, &minimal), None);
    assert!(has_code(&diags, "E-FIELD-MISSING"), "{diags:?}");
}

#[test]
fn validates_value_kinds_and_ranges() {
    let profile = basic_profile();
    let n = node(
        "doc",
        "D-1",
        vec![
            field("title", bare("not-a-string")),
            field("status", bare("other")),
            field("when", bare("2026-02-30")),
            field("count", bare("abc")),
            field("enabled", bare("maybe")),
            field("url", bare("not a url")),
            field("snapshot", string("/etc/passwd")),
        ],
        vec![],
    );
    let diags = validate_project(&project(profile.clone(), &n), None);
    for code in [
        "E-FIELD-TYPE",
        "E-ENUM",
        "E-DATE",
        "E-NUMBER",
        "E-BOOL",
        "E-EXTERNAL",
        "E-ASSET",
    ] {
        assert!(has_code(&diags, code), "missing {code}: {diags:?}");
    }

    let dir = TempDir::new("assets");
    fs::create_dir_all(dir.path().join("assets")).unwrap();
    fs::write(dir.path().join("assets/ok.txt"), "ok").unwrap();
    let valid = node(
        "doc",
        "D-2",
        vec![
            field("title", string("Doc")),
            field("status", bare("approved")),
            field("when", bare("2024-02-29")),
            field("count", bare("42.5")),
            field("enabled", bare("true")),
            field("snapshot", string("assets/ok.txt")),
            field("url", bare("https://example.com/doc")),
            field("tags", string("uno")),
            field("tags", string("dos")),
        ],
        vec![],
    );
    let valid_project = project_with_roots(dir.path(), profile.clone(), vec![valid]);
    let diags = validate_project(&valid_project, None);
    assert!(diags.is_empty(), "{diags:?}");

    // Escaping and missing assets.
    for path in [
        "../outside.txt",
        "assets/../../escape.txt",
        "assets/missing.txt",
    ] {
        let bad = node(
            "doc",
            "D-3",
            vec![
                field("title", string("Doc")),
                field("status", bare("draft")),
                field("snapshot", string(path)),
            ],
            vec![],
        );
        let bad_project = project_with_roots(dir.path(), profile.clone(), vec![bad]);
        let diags = validate_project(&bad_project, None);
        assert!(has_code(&diags, "E-ASSET"), "{path}: {diags:?}");
    }

    // Other valid external forms.
    for url in ["doi:10.1000/xyz", "urn:isbn:9780131103627"] {
        let ext = node(
            "doc",
            "D-4",
            vec![
                field("title", string("Doc")),
                field("status", bare("draft")),
                field("url", string(url)),
            ],
            vec![],
        );
        let diags = validate_project(&project(profile.clone(), &ext), None);
        assert!(!has_code(&diags, "E-EXTERNAL"), "{url}: {diags:?}");
    }
}

#[test]
fn validates_refs_targets_and_roles() {
    let profile = parse_profile_str(
        r#"
[types.item.fields.title]
type = "string"

[types.item.fields.related]
type = "ref"
targets = ["item"]
many = true

[types.item.fields.governed]
type = "ref"
targets = ["item"]
roles = ["depends_on", "satisfies"]
many = true

[types.item.fields.only_item]
type = "ref"
targets = ["item"]
many = true

[types.dallial.fields.title]
type = "string"
"#,
    )
    .unwrap();

    let target = node("item", "B", vec![field("title", string("B"))], vec![]);
    let special = node("special", "SPEC", vec![field("title", string("S"))], vec![]);
    let main = node(
        "item",
        "A",
        vec![
            field("title", string("A")),
            field("related", reference("B", None)),
            field("related", reference("A", Some("wrong"))),
            field("related", reference("MISSING", None)),
            field("governed", reference("B", Some("depends_on"))),
            field("governed", reference("B", Some("satisfies"))),
            field("governed", reference("B", None)),
            field("governed", reference("B", Some("other"))),
            field("only_item", reference("SPEC", None)),
            field("only_item", reference("B", None)),
            field("related", string("@B")),
        ],
        vec![],
    );
    let ref_project = project_with_roots(
        Path::new("."),
        profile,
        vec![
            node_in_file("a.dall", "item", "A", main.fields, main.children),
            node_in_file("b.dall", "item", "B", target.fields, target.children),
            node_in_file(
                "c.dall",
                "special",
                "SPEC",
                special.fields,
                special.children,
            ),
        ],
    );
    let diags = validate_project(&ref_project, None);
    assert!(has_code(&diags, "E-REF-NOT-FOUND"), "{diags:?}");
    assert!(has_code(&diags, "E-REF-TYPE"), "{diags:?}");
    assert!(has_code(&diags, "E-ROLE"), "{diags:?}");
    assert!(has_code(&diags, "E-ROLE-NOT-ALLOWED"), "{diags:?}");
    assert!(has_code(&diags, "E-FIELD-TYPE"), "{diags:?}");

    // Valid node has no ref/role diagnostics.
    let valid = node(
        "item",
        "OK",
        vec![
            field("title", string("OK")),
            field("related", reference("B", None)),
            field("governed", reference("B", Some("satisfies"))),
            field("only_item", reference("B", None)),
        ],
        vec![],
    );
    let valid_project = project_with_roots(
        Path::new("."),
        profile_clone_for_refs(),
        vec![
            node_in_file("ok.dall", "item", "OK", valid.fields, valid.children),
            node_in_file(
                "b.dall",
                "item",
                "B",
                vec![field("title", string("B"))],
                vec![],
            ),
        ],
    );
    let diags = validate_project(&valid_project, None);
    assert!(diags.is_empty(), "{diags:?}");
}

fn profile_clone_for_refs() -> documentall::profile::Profile {
    parse_profile_str(
        r#"
[types.item.fields.title]
type = "string"

[types.item.fields.related]
type = "ref"
targets = ["item"]
many = true

[types.item.fields.governed]
type = "ref"
targets = ["item"]
roles = ["depends_on", "satisfies"]
many = true

[types.item.fields.only_item]
type = "ref"
targets = ["item"]
many = true
"#,
    )
    .unwrap()
}

#[test]
fn detects_supersedes_cycles() {
    let profile = parse_profile_str(
        r#"
[types.adr.fields.title]
type = "string"

[types.adr.fields.supersedes]
type = "ref"
targets = ["adr"]
many = true
"#,
    )
    .unwrap();
    let a = node_in_file(
        "a.dall",
        "adr",
        "ADR-A",
        vec![
            field("title", string("A")),
            field("supersedes", reference("ADR-B", None)),
        ],
        vec![],
    );
    let b = node_in_file(
        "b.dall",
        "adr",
        "ADR-B",
        vec![
            field("title", string("B")),
            field("supersedes", reference("ADR-A", None)),
        ],
        vec![],
    );
    let c = node_in_file(
        "c.dall",
        "adr",
        "ADR-C",
        vec![
            field("title", string("C")),
            field("supersedes", reference("ADR-D", None)),
        ],
        vec![],
    );
    let d = node_in_file(
        "d.dall",
        "adr",
        "ADR-D",
        vec![field("title", string("D"))],
        vec![],
    );
    let loaded = project_with_roots(Path::new("."), profile, vec![a, b, c, d]);
    let diags = validate_project(&loaded, None);
    let cycles: Vec<_> = diags.iter().filter(|d| d.code == "E-CYCLE").collect();
    assert_eq!(cycles.len(), 1, "{diags:?}");
    assert_eq!(cycles[0].field.as_deref(), Some("supersedes"));
}

#[test]
fn evaluates_coverage_rules() {
    let profile = parse_profile_str(
        r#"
[types.req.fields.status]
type = "enum"
values = ["ok", "draft"]

[types.req.fields.verifies]
type = "ref"
targets = ["tgt"]
many = true

[types.child.fields.title]
type = "string"

[types.tgt.fields.status]
type = "enum"
values = ["active", "draft"]

[types.tgt.fields.link]
type = "ref"
targets = ["*"]

[[coverage]]
kind = "requires_child"
source_type = "req"
when_field = "status"
when_value = "ok"
child_type = "child"
severity = "error"
message = "FR approved without AC"

[[coverage]]
kind = "requires_ref"
source_type = "tgt"
when_field = "status"
when_value = "active"
field = "link"

[[coverage]]
kind = "requires_incoming"
target_type = "tgt"
when_field = "status"
when_value = "active"
from_types = ["req"]
field = "verifies"
severity = "warning"
message = "Active tgt without req"
"#,
    )
    .unwrap();

    let r1 = node_in_file(
        "r1.dall",
        "req",
        "R-1",
        vec![field("status", bare("ok"))],
        vec![],
    );
    let r_draft = node_in_file(
        "r2.dall",
        "req",
        "R-DRAFT",
        vec![field("status", bare("draft"))],
        vec![],
    );
    let t1 = node_in_file(
        "t1.dall",
        "tgt",
        "T-1",
        vec![field("status", bare("active"))],
        vec![],
    );
    let r_ok = node_in_file(
        "r3.dall",
        "req",
        "R-OK",
        vec![
            field("status", bare("ok")),
            field("verifies", reference("T-OK", None)),
        ],
        vec![node(
            "child",
            "C-1",
            vec![field("title", string("c"))],
            vec![],
        )],
    );
    let t_ok = node_in_file(
        "t2.dall",
        "tgt",
        "T-OK",
        vec![
            field("status", bare("active")),
            field("link", reference("R-OK", None)),
        ],
        vec![],
    );

    let loaded = project_with_roots(Path::new("."), profile, vec![r1, r_draft, t1, r_ok, t_ok]);
    let diags = validate_project(&loaded, None);

    let r1_diags: Vec<_> = diags
        .iter()
        .filter(|d| d.node.as_deref() == Some("R-1"))
        .collect();
    assert_eq!(r1_diags.len(), 1, "{diags:?}");
    assert_eq!(r1_diags[0].code, "E-COVERAGE-REQUIRES_CHILD");
    assert_eq!(r1_diags[0].severity, Severity::Error);
    assert_eq!(r1_diags[0].message, "FR approved without AC");

    let t1_diags: Vec<_> = diags
        .iter()
        .filter(|d| d.node.as_deref() == Some("T-1"))
        .collect();
    assert!(t1_diags.iter().any(|d| d.code == "E-COVERAGE-REQUIRES_REF"));
    let incoming = t1_diags
        .iter()
        .find(|d| d.code == "W-COVERAGE-REQUIRES_INCOMING")
        .expect("warning de cobertura entrante");
    assert_eq!(incoming.severity, Severity::Warning);
    assert_eq!(incoming.message, "Active tgt without req");

    for satisfied_id in ["R-DRAFT", "R-OK", "T-OK", "C-1"] {
        assert!(
            !diags
                .iter()
                .any(|d| d.node.as_deref() == Some(satisfied_id) && d.code.contains("COVERAGE")),
            "{satisfied_id}: {diags:?}"
        );
    }
}

fn source_field_set(
    dir: &TempDir,
    snapshot: Option<&str>,
    digest: Option<String>,
    valid_until: &str,
) -> Vec<Field> {
    let _ = dir;
    let mut fields = vec![
        field("url", string("https://example.com/spec")),
        field("title", string("Source")),
        field("version", string("v1")),
        field("checked_at", bare("2026-01-01")),
        field("valid_until", bare(valid_until)),
    ];
    if let Some(snapshot) = snapshot {
        fields.push(field("snapshot", string(snapshot)));
    }
    if let Some(digest) = digest {
        fields.push(field("digest", string(&digest)));
    }
    fields
}

#[test]
fn source_statuses_and_diagnostics() {
    let dir = TempDir::new("sources");
    fs::create_dir_all(dir.path().join("assets")).unwrap();
    fs::write(dir.path().join("assets/snap.txt"), b"hello").unwrap();
    let digest = format!("sha256:{}", hex::encode(Sha256::digest(b"hello")));
    let bad_digest = format!("sha256:{}", "0".repeat(64));

    let profile = parse_profile_str("use_std = true\n").unwrap();

    let vig = node_in_file(
        "s1.dall",
        "source",
        "S-VIG",
        source_field_set(
            &dir,
            Some("assets/snap.txt"),
            Some(digest.clone()),
            "2027-01-01",
        ),
        vec![],
    );
    let exp = node_in_file(
        "s2.dall",
        "source",
        "S-EXP",
        source_field_set(
            &dir,
            Some("assets/snap.txt"),
            Some(digest.clone()),
            "2026-01-01",
        ),
        vec![],
    );
    let nosnap = node_in_file(
        "s3.dall",
        "source",
        "S-NOSNAP",
        source_field_set(&dir, None, Some(digest.clone()), "2027-01-01"),
        vec![],
    );
    let modified = node_in_file(
        "s4.dall",
        "source",
        "S-MOD",
        source_field_set(
            &dir,
            Some("assets/snap.txt"),
            Some(bad_digest),
            "2027-01-01",
        ),
        vec![],
    );
    let pending = node_in_file(
        "s5.dall",
        "source",
        "S-PEND",
        source_field_set(&dir, Some("assets/snap.txt"), None, "2027-01-01"),
        vec![],
    );

    let loaded = project_with_roots(
        dir.path(),
        profile,
        vec![
            vig.clone(),
            exp.clone(),
            nosnap.clone(),
            modified.clone(),
            pending.clone(),
        ],
    );

    let as_of = Some("2026-06-01");
    assert_eq!(source_status(&loaded, &vig, as_of), SourceStatus::Current);
    assert_eq!(source_status(&loaded, &exp, as_of), SourceStatus::Expired);
    assert_eq!(
        source_status(&loaded, &nosnap, as_of),
        SourceStatus::NoSnapshot
    );
    assert_eq!(
        source_status(&loaded, &modified, as_of),
        SourceStatus::DigestChanged
    );
    assert_eq!(
        source_status(&loaded, &pending, as_of),
        SourceStatus::Pending
    );

    let diags = validate_project(&loaded, as_of);
    let for_node = |id: &str| -> Vec<_> {
        diags
            .iter()
            .filter(|d| d.node.as_deref() == Some(id))
            .collect()
    };

    assert!(for_node("S-VIG").is_empty(), "{diags:?}");

    let exp_diags = for_node("S-EXP");
    assert_eq!(exp_diags.len(), 1, "{exp_diags:?}");
    assert_eq!(exp_diags[0].code, "E-SOURCE-EXPIRED");

    let no_snapshot_diags = for_node("S-NOSNAP");
    assert!(no_snapshot_diags
        .iter()
        .any(|d| d.code == "W-SOURCE-NO-SNAPSHOT" && d.severity == Severity::Warning));
    assert!(!no_snapshot_diags
        .iter()
        .any(|d| d.code == "W-SOURCE-PENDING"));

    let mod_diags = for_node("S-MOD");
    assert!(mod_diags
        .iter()
        .any(|d| d.code == "E-SOURCE-DIGEST-MISMATCH"));

    let pend_diags = for_node("S-PEND");
    assert!(pend_diags
        .iter()
        .any(|d| d.code == "W-SOURCE-PENDING" && d.severity == Severity::Warning));

    // Without as_of, expiration is not evaluated.
    let no_as_of = validate_project(&loaded, None);
    assert!(!no_as_of.iter().any(|d| d.code == "E-SOURCE-EXPIRED"));
    assert_eq!(source_status(&loaded, &exp, None), SourceStatus::Current);
}

#[test]
fn reserved_hash_and_nid_rules() {
    let profile = parse_profile_str(
        r#"
[types.doc.fields.title]
type = "string"
"#,
    )
    .unwrap();
    let a = node_in_file(
        "a.dall",
        "doc",
        "A",
        vec![
            field("title", string("A")),
            field("hash", string("falso")),
            field("nid", bare("nid_repetido")),
        ],
        vec![],
    );
    let b = node_in_file(
        "b.dall",
        "doc",
        "B",
        vec![
            field("title", string("B")),
            field("nid", string("nid_repetido")),
        ],
        vec![],
    );
    let c = node_in_file(
        "c.dall",
        "doc",
        "C",
        vec![
            field("title", string("C")),
            field("nid", reference("A", None)),
        ],
        vec![],
    );
    let loaded = project_with_roots(Path::new("."), profile, vec![a, b, c]);
    let diags = validate_project(&loaded, None);
    assert!(diags
        .iter()
        .any(|d| d.code == "E-RESERVED-FIELD" && d.node.as_deref() == Some("A")));
    assert!(diags
        .iter()
        .any(|d| d.code == "E-NID-DUPLICATE" && d.node.as_deref() == Some("B")));
    assert!(diags
        .iter()
        .any(|d| d.code == "E-FIELD-TYPE" && d.node.as_deref() == Some("C")));
}

#[test]
fn load_project_roundtrip_with_parser() {
    let dir = TempDir::new("roundtrip");
    fs::write(
        dir.path().join("documentall.toml"),
        r#"
project = "roundtrip"
use_std = false

[types.doc.fields.title]
type = "string"
required = true
"#,
    )
    .unwrap();
    fs::create_dir_all(dir.path().join("sub")).unwrap();
    fs::write(
        dir.path().join("sub/one.dall"),
        "doc D-1 {\n  title: \"Hello\"\n}\n",
    )
    .unwrap();
    let loaded = load_project(dir.path(), None).unwrap();
    assert_eq!(loaded.files.len(), 1);
    assert_eq!(loaded.files[0].path, "sub/one.dall");
    assert_eq!(loaded.find_node("D-1").unwrap().kind, "doc");
    assert!(loaded.parent_of("D-1").is_none());
    let diags = validate_project(&loaded, None);
    assert!(diags.is_empty(), "{diags:?}");
}

#[test]
fn load_project_missing_profile_and_empty_project() {
    // A project without documentall.toml fails with profile diagnostics.
    let dir = TempDir::new("load-missing");
    let errors = load_project(dir.path(), None).unwrap_err();
    assert!(errors.iter().any(|d| d.code == "E-PROFILE-MISSING"));

    // With a profile but no .dall files, loading succeeds with an empty model.
    fs::write(
        dir.path().join("documentall.toml"),
        "project = \"vacio\"\nuse_std = false\n",
    )
    .unwrap();
    let loaded = load_project(dir.path(), None).unwrap();
    assert_eq!(loaded.profile.project, "vacio");
    assert!(loaded.files.is_empty());
    assert!(loaded.all_nodes().is_empty());
}

#[test]
fn pattern_field_is_rejected() {
    let errors = parse_profile_str(
        r#"
[types.doc.fields.title]
type = "string"
pattern = "^[A-Z]+$"
"#,
    )
    .unwrap_err();
    assert!(errors.iter().any(|d| d.code == "E-PROFILE-PARSE"));
}

#[test]
fn invalid_profile_coherence_is_rejected() {
    let cases = [
        (
            "enum empty values",
            r#"
[types.doc.fields.status]
type = "enum"
"#,
        ),
        (
            "targets on non-ref",
            r#"
[types.doc.fields.title]
type = "string"
targets = ["doc"]
"#,
        ),
        (
            "roles on non-ref",
            r#"
[types.doc.fields.body]
type = "prose"
roles = ["x"]
"#,
        ),
        (
            "unknown ref target",
            r#"
[types.doc.fields.link]
type = "ref"
targets = ["missing"]
"#,
        ),
        (
            "coverage unknown source_type",
            r#"
[types.doc.fields.title]
type = "string"

[[coverage]]
kind = "requires_ref"
source_type = "nope"
field = "title"
"#,
        ),
        (
            "coverage unknown target_type",
            r#"
[types.doc.fields.title]
type = "string"

[[coverage]]
kind = "requires_incoming"
target_type = "nope"
"#,
        ),
        (
            "coverage unknown child_type",
            r#"
[types.doc.fields.title]
type = "string"

[[coverage]]
kind = "requires_child"
source_type = "doc"
child_type = "nope"
"#,
        ),
        (
            "coverage unknown from_types",
            r#"
[types.doc.fields.title]
type = "string"

[[coverage]]
kind = "requires_incoming"
target_type = "doc"
from_types = ["nope"]
"#,
        ),
        (
            "coverage missing field in source",
            r#"
[types.doc.fields.title]
type = "string"

[[coverage]]
kind = "requires_ref"
source_type = "doc"
field = "nope"
"#,
        ),
        (
            "coverage missing when_field",
            r#"
[types.doc.fields.title]
type = "string"

[[coverage]]
kind = "requires_child"
source_type = "doc"
child_type = "doc"
when_field = "nope"
"#,
        ),
        (
            "coverage incoming field missing in from type",
            r#"
[types.doc.fields.title]
type = "string"

[types.req.fields.title]
type = "string"

[[coverage]]
kind = "requires_incoming"
target_type = "doc"
from_types = ["req"]
field = "verifies"
"#,
        ),
    ];
    for (label, text) in cases {
        let errors = parse_profile_str(text).expect_err(label);
        assert!(
            errors.iter().any(|d| d.code == "E-PROFILE-INVALID"),
            "{label}: {errors:?}"
        );
    }
}

#[test]
fn declared_nid_must_match_derived_identity() {
    let profile = parse_profile_str(
        r#"
project = "p1"

[types.doc.fields.title]
type = "string"
"#,
    )
    .unwrap();
    let expected = node_nid("p1", "doc", "D-1");

    let good = node(
        "doc",
        "D-1",
        vec![
            field("title", string("Doc")),
            field("nid", string(&expected)),
        ],
        vec![],
    );
    let diags = validate_project(&project(profile.clone(), &good), None);
    assert!(!has_code(&diags, "E-NID-MISMATCH"), "{diags:?}");

    let bad = node(
        "doc",
        "D-1",
        vec![
            field("title", string("Doc")),
            field("nid", bare("nid_falso")),
        ],
        vec![],
    );
    let diags = validate_project(&project(profile, &bad), None);
    let mismatch = diags
        .iter()
        .find(|d| d.code == "E-NID-MISMATCH")
        .expect("expected nid mismatch");
    assert_eq!(mismatch.node.as_deref(), Some("D-1"));
    assert_eq!(mismatch.field.as_deref(), Some("nid"));
    assert!(mismatch.span.is_some());
}

#[test]
fn custom_acyclic_field_detects_cycles() {
    let profile = parse_profile_str(
        r#"
[types.item.fields.depends]
type = "ref"
targets = ["item"]
acyclic = true
many = true
"#,
    )
    .unwrap();
    let a = node_in_file(
        "a.dall",
        "item",
        "A",
        vec![field("depends", reference("B", None))],
        vec![],
    );
    let b = node_in_file(
        "b.dall",
        "item",
        "B",
        vec![field("depends", reference("A", None))],
        vec![],
    );
    let loaded = project_with_roots(Path::new("."), profile, vec![a, b]);
    let diags = validate_project(&loaded, None);
    let cycle = diags
        .iter()
        .find(|d| d.code == "E-CYCLE")
        .expect("custom acyclic field should detect cycle");
    assert_eq!(cycle.field.as_deref(), Some("depends"));
}

#[test]
fn long_supersedes_chain_validates_iteratively() {
    let profile = parse_profile_str(
        r#"
[types.item.fields.supersedes]
type = "ref"
targets = ["item"]
many = true
acyclic = true
"#,
    )
    .unwrap();
    let count = 5_000;
    let mut roots = Vec::with_capacity(count);
    for i in 0..count {
        let fields = if i + 1 < count {
            vec![field("supersedes", reference(&format!("N{}", i + 1), None))]
        } else {
            vec![]
        };
        roots.push(node_in_file(
            &format!("n{i}.dall"),
            "item",
            &format!("N{i}"),
            fields,
            vec![],
        ));
    }
    let loaded = project_with_roots(Path::new("."), profile, roots);
    let diags = validate_project(&loaded, None);
    assert!(diags.is_empty(), "{:?}", &diags[..diags.len().min(5)]);
}

#[test]
fn coverage_incoming_excludes_self_refs_and_refs_must_be_resolved() {
    let profile = parse_profile_str(
        r#"
[types.tgt.fields.status]
type = "enum"
values = ["active", "draft"]

[types.tgt.fields.selfref]
type = "ref"
targets = ["tgt"]

[types.tgt.fields.link]
type = "ref"
targets = ["tgt"]

[[coverage]]
kind = "requires_ref"
source_type = "tgt"
when_field = "status"
when_value = "active"
field = "link"
severity = "error"

[[coverage]]
kind = "requires_incoming"
target_type = "tgt"
when_field = "status"
when_value = "active"
from_types = ["tgt"]
field = "selfref"
severity = "error"
"#,
    )
    .unwrap();

    let self_ref = node_in_file(
        "self.dall",
        "tgt",
        "T",
        vec![
            field("status", bare("active")),
            field("selfref", reference("T", None)),
            field("link", reference("T", None)),
        ],
        vec![],
    );
    let string_link = node_in_file(
        "str.dall",
        "tgt",
        "S",
        vec![
            field("status", bare("active")),
            field("link", string("not-a-ref")),
        ],
        vec![],
    );
    let broken_link = node_in_file(
        "broken.dall",
        "tgt",
        "B",
        vec![
            field("status", bare("active")),
            field("link", reference("MISSING", None)),
        ],
        vec![],
    );
    let loaded = project_with_roots(
        Path::new("."),
        profile,
        vec![self_ref, string_link.clone(), broken_link.clone()],
    );
    let diags = validate_project(&loaded, None);
    assert!(
        diags
            .iter()
            .any(|d| d.code == "E-COVERAGE-REQUIRES_INCOMING" && d.node.as_deref() == Some("T")),
        "{diags:?}"
    );
    assert!(
        !diags
            .iter()
            .any(|d| d.code == "E-COVERAGE-REQUIRES_REF" && d.node.as_deref() == Some("T")),
        "{diags:?}"
    );
    for id in ["S", "B"] {
        assert!(
            diags
                .iter()
                .any(|d| d.code == "E-COVERAGE-REQUIRES_REF" && d.node.as_deref() == Some(id)),
            "{id}: {diags:?}"
        );
    }
    let _ = string_link;
    let _ = broken_link;
}

#[test]
fn coverage_incoming_scales_with_many_nodes() {
    let profile = parse_profile_str(
        r#"
[types.req.fields.verifies]
type = "ref"
targets = ["tgt"]
many = true

[types.tgt.fields.title]
type = "string"

[[coverage]]
kind = "requires_incoming"
target_type = "tgt"
from_types = ["req"]
field = "verifies"
"#,
    )
    .unwrap();
    let count = 800;
    let mut roots = Vec::with_capacity(count * 2);
    for i in 0..count {
        roots.push(node_in_file(
            &format!("t{i}.dall"),
            "tgt",
            &format!("T{i}"),
            vec![field("title", string("t"))],
            vec![],
        ));
        roots.push(node_in_file(
            &format!("r{i}.dall"),
            "req",
            &format!("R{i}"),
            vec![field("verifies", reference(&format!("T{i}"), None))],
            vec![],
        ));
    }
    let loaded = project_with_roots(Path::new("."), profile, roots);
    let diags = validate_project(&loaded, None);
    assert!(diags.is_empty(), "{:?}", &diags[..diags.len().min(5)]);
}

#[test]
fn unresolved_mentions_warn_and_resolved_mentions_do_not() {
    let profile = parse_profile_str(
        r#"
[types.doc.fields.title]
type = "string"

[types.doc.fields.body]
type = "prose"

[types.doc.fields.link]
type = "ref"
targets = ["doc"]
many = true
"#,
    )
    .unwrap();
    let a = node_in_file("a.dall", "doc", "FR-14", vec![], vec![]);
    let b = node_in_file("b.dall", "doc", "ADR.PRIV-2", vec![], vec![]);
    let c = node_in_file(
        "c.dall",
        "doc",
        "DOC-1",
        vec![
            field("title", string("@MISSING-1")),
            field(
                "body",
                prose("See @FR-14. and @ADR.PRIV-2, also @NOPE-1; repeated @NOPE-1 and @NOPE-1."),
            ),
            field("link", reference("NOPE-2", None)),
        ],
        vec![],
    );
    let loaded = project_with_roots(Path::new("."), profile, vec![a, b, c]);
    let diags = validate_project(&loaded, None);
    let warnings: Vec<_> = diags
        .iter()
        .filter(|d| d.code == "W-MENTION-UNRESOLVED")
        .collect();
    assert_eq!(warnings.len(), 2, "{diags:?}");
    assert!(warnings.iter().all(|d| d.severity == Severity::Warning));
    assert!(warnings.iter().all(|d| d.node.as_deref() == Some("DOC-1")));
    assert!(warnings
        .iter()
        .all(|d| d.span.is_some() && d.line.is_some()));
    assert!(warnings
        .iter()
        .any(|d| d.field.as_deref() == Some("title") && d.message.contains("@MISSING-1")));
    assert!(warnings
        .iter()
        .any(|d| d.field.as_deref() == Some("body") && d.message.contains("@NOPE-1")));
    assert!(!warnings.iter().any(|d| d.message.contains("@FR-14")));
    assert!(!warnings.iter().any(|d| d.message.contains("@ADR.PRIV-2")));
    assert!(!warnings.iter().any(|d| d.message.contains("@NOPE-2")));
}

#[test]
fn load_project_reports_invalid_utf8_and_bom() {
    let dir = TempDir::new("encoding");
    fs::write(
        dir.path().join("documentall.toml"),
        "project = \"enc\"\nuse_std = false\n\n[types.doc.fields.title]\ntype = \"string\"\n",
    )
    .unwrap();
    fs::write(dir.path().join("bad.dall"), [b'f', b'r', b' ', 0xff, b'x']).unwrap();
    let mut bom = vec![0xef, 0xbb, 0xbf];
    bom.extend_from_slice(b"doc D-1 {\n  title: \"x\"\n}\n");
    fs::write(dir.path().join("bom.dall"), bom).unwrap();

    let errors = load_project(dir.path(), None).expect_err("encoding errors must be reported");
    assert!(errors
        .iter()
        .any(|d| d.code == "E-ENCODING" && d.file == "bad.dall"));
    assert!(errors
        .iter()
        .any(|d| d.code == "E-BOM" && d.file == "bom.dall"));
}

#[test]
fn load_project_rejects_oversized_dall_file() {
    let dir = TempDir::new("big-file");
    fs::write(
        dir.path().join("documentall.toml"),
        "project = \"big\"\nuse_std = false\n",
    )
    .unwrap();
    let mut bytes = vec![b' '; MAX_FILE_BYTES + 1];
    bytes[0] = b'd';
    fs::write(dir.path().join("big.dall"), bytes).unwrap();
    let errors = load_project(dir.path(), None).expect_err("oversized file must be rejected");
    assert!(errors
        .iter()
        .any(|d| d.code == "E-FILE-TOO-LARGE" && d.file == "big.dall"));
}

#[cfg(unix)]
#[test]
fn snapshot_symlink_outside_root_is_not_read() {
    use std::os::unix::fs::symlink;

    let root = TempDir::new("snap-root");
    let outside = TempDir::new("snap-outside");
    let secret = b"secret external content";
    fs::write(outside.path().join("secret.txt"), secret).unwrap();
    fs::create_dir_all(root.path().join("assets")).unwrap();
    symlink(
        outside.path().join("secret.txt"),
        root.path().join("assets/evil.txt"),
    )
    .unwrap();

    let leaked_digest = format!("sha256:{}", hex::encode(Sha256::digest(secret)));
    let wrong_digest = format!("sha256:{}", "0".repeat(64));
    let profile = parse_profile_str("use_std = true\n").unwrap();
    let leak = node_in_file(
        "leak.dall",
        "source",
        "S-LEAK",
        source_field_set(
            &root,
            Some("assets/evil.txt"),
            Some(leaked_digest),
            "2027-01-01",
        ),
        vec![],
    );
    let bad = node_in_file(
        "bad.dall",
        "source",
        "S-BAD",
        source_field_set(
            &root,
            Some("assets/evil.txt"),
            Some(wrong_digest),
            "2027-01-01",
        ),
        vec![],
    );
    let loaded = project_with_roots(root.path(), profile, vec![leak.clone(), bad.clone()]);
    let diags = validate_project(&loaded, None);
    for id in ["S-LEAK", "S-BAD"] {
        assert!(
            diags.iter().any(|d| d.code == "E-ASSET"
                && d.node.as_deref() == Some(id)
                && d.field.as_deref() == Some("snapshot")),
            "{id}: {diags:?}"
        );
        assert!(
            !diags
                .iter()
                .any(|d| d.code == "E-SOURCE-DIGEST-MISMATCH" && d.node.as_deref() == Some(id)),
            "{id}: {diags:?}"
        );
    }
    assert_eq!(
        source_status(&loaded, &leak, None),
        SourceStatus::NoSnapshot
    );
    assert_eq!(source_status(&loaded, &bad, None), SourceStatus::NoSnapshot);
}
