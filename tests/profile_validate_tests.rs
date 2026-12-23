use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use sha2::{Digest, Sha256};

use documentall::format::serialize_document;
use documentall::identity::{
    explicit_hash, explicit_nid, is_valid_nid, materialize_hash, node_hash, set_hash, set_nid,
};
use documentall::model::{Diagnostic, Field, Node, Severity, Span, Value};
use documentall::profile::{
    assemble_profile, load_profile, parse_coverage_dall, parse_type_dall, profile_schema_json,
    CoverageKind, FieldType, Profile, ProjectMeta,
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

fn build_profile_result(
    project: &str,
    use_std: bool,
    types: &[(&str, &str)],
    coverage: &[(&str, &str)],
) -> Result<Profile, Vec<Diagnostic>> {
    let meta = ProjectMeta {
        name: project.to_string(),
        schema: 1,
        use_std,
    };
    let mut diagnostics = Vec::new();
    let mut map = BTreeMap::new();
    for (name, source) in types {
        match parse_type_dall(&format!("documentall/types/{name}.dall"), name, source) {
            Ok(def) => {
                map.insert((*name).to_string(), def);
            }
            Err(mut errors) => diagnostics.append(&mut errors),
        }
    }
    let mut rules = Vec::new();
    for (name, source) in coverage {
        match parse_coverage_dall(&format!("documentall/coverage/{name}.dall"), name, source) {
            Ok(rule) => rules.push(rule),
            Err(mut errors) => diagnostics.append(&mut errors),
        }
    }
    if !diagnostics.is_empty() {
        return Err(diagnostics);
    }
    assemble_profile(meta, map, rules)
}

fn build_profile(
    project: &str,
    use_std: bool,
    types: &[(&str, &str)],
    coverage: &[(&str, &str)],
) -> Profile {
    build_profile_result(project, use_std, types, coverage).expect("valid profile")
}

fn profile_from(
    project: &str,
    use_std: bool,
    types: &[(&str, &str)],
    coverage: &[(&str, &str)],
) -> Result<Profile, Vec<Diagnostic>> {
    build_profile_result(project, use_std, types, coverage)
}

fn stamp_tree(node: &mut Node, counter: &mut usize) {
    *counter += 1;
    let nid = format!("n_{:032x}", *counter);
    set_nid(node, &nid);
    for child in &mut node.children {
        stamp_tree(child, counter);
    }
    materialize_hash(node);
}

fn raw_project_with_roots(root_dir: &Path, profile: Profile, roots: Vec<Node>) -> LoadedProject {
    LoadedProject {
        root_dir: root_dir.to_path_buf(),
        profile,
        profile_files: Vec::new(),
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

fn project_with_roots(root_dir: &Path, profile: Profile, roots: Vec<Node>) -> LoadedProject {
    let mut counter = 0usize;
    let roots: Vec<Node> = roots
        .into_iter()
        .map(|mut root| {
            stamp_tree(&mut root, &mut counter);
            root
        })
        .collect();
    raw_project_with_roots(root_dir, profile, roots)
}

fn project(profile: Profile, root: &Node) -> LoadedProject {
    project_with_roots(Path::new("."), profile, vec![root.clone()])
}

fn has_code(diagnostics: &[Diagnostic], code: &str) -> bool {
    diagnostics.iter().any(|d| d.code == code)
}

fn write_profile(
    root: &Path,
    project: &str,
    use_std: bool,
    types: &[(&str, &str)],
    coverage: &[(&str, &str)],
) {
    let dir = root.join("documentall");
    fs::create_dir_all(dir.join("types")).unwrap();
    fs::create_dir_all(dir.join("coverage")).unwrap();
    let project_src = format!(
        "project documentall {{\n  name: \"{project}\"\n  schema: 1\n  use_std: {use_std}\n}}\n"
    );
    fs::write(dir.join("project.dall"), project_src).unwrap();
    for (name, source) in types {
        fs::write(dir.join(format!("types/{name}.dall")), source).unwrap();
    }
    for (name, source) in coverage {
        fs::write(dir.join(format!("coverage/{name}.dall")), source).unwrap();
    }
}

const CUSTOM_FR: &str = r#"type fr {
  label: "Functional requirement"
  allow_children: ac

  field title {
    kind: string
    required: true
  }

  field status {
    kind: enum
    values: draft
    values: approved
    required: true
  }

  field statement {
    kind: prose
    required: true
  }

  field derives_from {
    kind: ref
    target: process
    role: constrained_by
    many: true
  }

  field relates {
    kind: ref
    target: obligation
    many: true
  }
}
"#;

const CUSTOM_PROFILE_TYPES: &[(&str, &str)] = &[
    ("fr", CUSTOM_FR),
    ("ac", "type ac {\n  field statement {\n    kind: string\n  }\n}\n"),
    ("adr", "type adr {\n  field relates {\n    kind: ref\n    target: obligation\n    many: true\n  }\n}\n"),
    ("obligation", "type obligation {\n}\n"),
    ("process", "type process {\n}\n"),
];

const CUSTOM_PROFILE_COVERAGE: &[(&str, &str)] = &[
    (
        "fr-approved-has-ac",
        r#"coverage fr-approved-has-ac {
  kind: requires_child
  source_type: fr
  when_field: status
  when_value: approved
  child_type: ac
  severity: warning
  message: "FR approved without AC"
}
"#,
    ),
    (
        "obligation-requires-incoming",
        r#"coverage obligation-requires-incoming {
  kind: requires_incoming
  target_type: obligation
  from_type: fr
  from_type: adr
  field: relates
}
"#,
    ),
];

#[test]
fn parses_custom_dall_profile_without_stdlib() {
    let profile = build_profile(
        "my-project",
        false,
        CUSTOM_PROFILE_TYPES,
        CUSTOM_PROFILE_COVERAGE,
    );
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
fn profile_layout_loads_and_stdlib_merges_user_override_wins() {
    let dir = TempDir::new("profile-layout");
    write_profile(
        dir.path(),
        "with-std",
        true,
        &[(
            "fr",
            "type fr {\n  label: \"Custom FR\"\n\n  field status {\n    kind: enum\n    values: draft\n    values: approved\n  }\n\n  field only_this {\n    kind: string\n  }\n}\n",
        )],
        &[],
    );
    let profile = load_profile(dir.path()).unwrap();
    assert!(profile.use_std);
    assert_eq!(profile.types["fr"].label.as_deref(), Some("Custom FR"));
    assert!(profile.types["fr"].fields.contains_key("only_this"));
    assert!(!profile.types["fr"].fields.contains_key("title"));
    assert!(profile.types.contains_key("ac"));
    assert!(profile.types.contains_key("source"));
    assert!(profile.types.contains_key("class"));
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

    // User coverage files are included too.
    write_profile(
        dir.path(),
        "with-local-rule",
        false,
        &[(
            "doc",
            "type doc {\n  field title {\n    kind: string\n  }\n}\n",
        )],
        &[(
            "doc-rule",
            "coverage doc-rule {\n  kind: requires_ref\n  source_type: doc\n  field: title\n}\n",
        )],
    );
    let local = load_profile(dir.path()).unwrap();
    assert!(!local.use_std);
    assert_eq!(local.coverage.len(), 1);
}

#[test]
fn profile_directory_is_excluded_from_corpus_and_revision_includes_profile() {
    let dir = TempDir::new("profile-exclusion");
    write_profile(dir.path(), "excl", false, &[], &[]);
    fs::create_dir_all(dir.path().join("requirements")).unwrap();
    let source = "fr FR-1 {\n  title: \"Hello\"\n  status: draft\n  statement: \"Body.\"\n}\n";
    // Use stdlib for a valid fr document.
    write_profile(dir.path(), "excl", true, &[], &[]);
    fs::create_dir_all(dir.path().join("requirements")).unwrap();
    let mut parsed = documentall::syntax::parse_str("requirements/FR-1.dall", source).unwrap();
    let mut counter = 0usize;
    stamp_tree(&mut parsed, &mut counter);
    fs::write(
        dir.path().join("requirements/FR-1.dall"),
        serialize_document(&parsed).unwrap(),
    )
    .unwrap();

    let loaded = load_project(dir.path(), None).unwrap();
    assert_eq!(loaded.files.len(), 1, "only corpus documents are loaded");
    assert_eq!(loaded.files[0].path, "requirements/FR-1.dall");
    assert!(!loaded
        .profile_files
        .iter()
        .any(|file| file.path == "documentall/types/x.dall"));
    assert_eq!(loaded.profile_files.len(), 1);

    let revision_before = documentall::query::project_revision(&loaded);
    // Changing only a profile file changes the revision.
    let project_file = dir.path().join("documentall/project.dall");
    let mut text = fs::read_to_string(&project_file).unwrap();
    text = text.replace("excl", "excl2");
    fs::write(&project_file, text).unwrap();
    let loaded2 = load_project(dir.path(), None).unwrap();
    assert_ne!(
        revision_before,
        documentall::query::project_revision(&loaded2)
    );

    // Legacy documentall.toml is rejected.
    let legacy = TempDir::new("legacy-profile");
    write_profile(legacy.path(), "legacy", false, &[], &[]);
    fs::write(
        legacy.path().join("documentall.toml"),
        "project = \"legacy\"\nuse_std = false\n",
    )
    .unwrap();
    let errors = load_profile(legacy.path()).unwrap_err();
    assert!(
        errors.iter().any(|d| d.code == "E-PROFILE-INVALID"),
        "{errors:?}"
    );
}

#[test]
fn missing_or_broken_profile_is_diagnosed() {
    let dir = TempDir::new("missing-profile");
    let errors = load_profile(dir.path()).unwrap_err();
    assert!(
        errors.iter().any(|d| d.code == "E-PROFILE-MISSING"),
        "{errors:?}"
    );
    assert!(errors.iter().all(|d| d.file == "documentall/project.dall"));

    let dir = TempDir::new("bad-project-profile");
    fs::create_dir_all(dir.path().join("documentall")).unwrap();
    fs::write(
        dir.path().join("documentall/project.dall"),
        "project documentall {\n  name: \"x\"\n  schema: 2\n}\n",
    )
    .unwrap();
    let errors = load_profile(dir.path()).unwrap_err();
    assert!(
        errors.iter().any(|d| d.code == "E-PROFILE-INVALID"),
        "{errors:?}"
    );

    let dir = TempDir::new("bad-type-profile");
    write_profile(
        dir.path(),
        "bad",
        false,
        &[(
            "doc",
            "type doc {\n  field _nid {\n    kind: string\n  }\n}\n",
        )],
        &[],
    );
    let errors = load_profile(dir.path()).unwrap_err();
    assert!(
        errors.iter().any(|d| d.code == "E-PROFILE-RESERVED"),
        "{errors:?}"
    );

    let dir = TempDir::new("parse-type-profile");
    fs::create_dir_all(dir.path().join("documentall/types")).unwrap();
    fs::write(
        dir.path().join("documentall/project.dall"),
        "project documentall {\n  name: \"x\"\n  schema: 1\n}\n",
    )
    .unwrap();
    fs::write(
        dir.path().join("documentall/types/broken.dall"),
        "type broken {\n  # no\n}\n",
    )
    .unwrap();
    let errors = load_profile(dir.path()).unwrap_err();
    assert!(
        errors.iter().any(|d| d.code == "E-PROFILE-PARSE"),
        "{errors:?}"
    );
}

#[test]
fn schema_json_describes_profile_and_reserved_fields() {
    let profile = build_profile(
        "my-project",
        false,
        CUSTOM_PROFILE_TYPES,
        CUSTOM_PROFILE_COVERAGE,
    );
    let schema = profile_schema_json(&profile);
    assert_eq!(schema["project"], "my-project");
    assert_eq!(schema["name"], "my-project");
    assert_eq!(schema["schema_version"], 1);
    assert_eq!(
        schema["reserved_fields"],
        serde_json::json!(["_nid", "_hash"])
    );
    assert_eq!(schema["types"]["fr"]["fields"]["status"]["type"], "enum");
    assert_eq!(schema["types"]["fr"]["fields"]["status"]["required"], true);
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

    let std_profile = build_profile("std", true, &[], &[]);
    let std_schema = profile_schema_json(&std_profile);
    assert_eq!(
        std_schema["types"]["source"]["fields"]["url"]["type"],
        "external"
    );
    assert!(std_schema["types"].get("diagram").is_some());
}

const BASIC_DOC: &str = r#"type doc {
  allow_children: item

  field title {
    kind: string
    required: true
  }

  field status {
    kind: enum
    values: draft
    values: approved
    required: true
  }

  field body {
    kind: prose
  }

  field when {
    kind: date
  }

  field count {
    kind: number
  }

  field enabled {
    kind: bool
  }

  field snapshot {
    kind: asset
  }

  field url {
    kind: external
  }

  field tags {
    kind: string
    many: true
  }
}
"#;

fn basic_profile() -> Profile {
    build_profile(
        "p",
        false,
        &[
            ("doc", BASIC_DOC),
            (
                "item",
                "type item {\n  field title {\n    kind: string\n  }\n}\n",
            ),
        ],
        &[],
    )
}

#[test]
fn validates_ids_types_children_and_fields() {
    let profile = basic_profile();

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
    let duplicated = project_with_roots(Path::new("."), profile.clone(), vec![a, b]);
    assert!(has_code(
        &validate_project(&duplicated, None),
        "E-ID-DUPLICATE"
    ));

    let unknown = node("mystery", "M-1", vec![], vec![]);
    assert!(has_code(
        &validate_project(&project(profile.clone(), &unknown), None),
        "E-TYPE-UNKNOWN"
    ));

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
    let diags = validate_project(&project(profile.clone(), &doc), None);
    assert!(has_code(&diags, "E-FIELD-UNKNOWN"), "{diags:?}");
    assert!(has_code(&diags, "E-FIELD-DUPLICATE"), "{diags:?}");
    assert!(!has_code(&diags, "E-CHILD-TYPE"), "{diags:?}");

    let doc2 = node(
        "doc",
        "D-2",
        vec![
            field("title", string("Doc")),
            field("status", bare("draft")),
        ],
        vec![node("doc", "D-3", vec![], vec![])],
    );
    assert!(has_code(
        &validate_project(&project(profile.clone(), &doc2), None),
        "E-CHILD-TYPE"
    ));

    let minimal = node("doc", "D-4", vec![field("body", prose("text"))], vec![]);
    assert!(has_code(
        &validate_project(&project(profile, &minimal), None),
        "E-FIELD-MISSING"
    ));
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
        assert!(
            has_code(&validate_project(&bad_project, None), "E-ASSET"),
            "{path}"
        );
    }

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
    let profile = build_profile(
        "p",
        false,
        &[
            (
                "item",
                r#"type item {
  field title {
    kind: string
  }

  field related {
    kind: ref
    target: item
    many: true
  }

  field governed {
    kind: ref
    target: item
    role: depends_on
    role: satisfies
    many: true
  }

  field only_item {
    kind: ref
    target: item
    many: true
  }
}
"#,
            ),
            (
                "special",
                "type special {\n  field title {\n    kind: string\n  }\n}\n",
            ),
        ],
        &[],
    );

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
    for code in [
        "E-REF-NOT-FOUND",
        "E-REF-TYPE",
        "E-ROLE",
        "E-ROLE-NOT-ALLOWED",
        "E-FIELD-TYPE",
    ] {
        assert!(has_code(&diags, code), "missing {code}: {diags:?}");
    }
}

#[test]
fn detects_supersedes_cycles() {
    let profile = build_profile(
        "p",
        false,
        &[(
            "adr",
            "type adr {\n  field title {\n    kind: string\n  }\n\n  field supersedes {\n    kind: ref\n    target: adr\n    many: true\n  }\n}\n",
        )],
        &[],
    );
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
    let loaded = project_with_roots(Path::new("."), profile, vec![a, b]);
    let diags = validate_project(&loaded, None);
    let cycles: Vec<_> = diags.iter().filter(|d| d.code == "E-CYCLE").collect();
    assert_eq!(cycles.len(), 1, "{diags:?}");
    assert_eq!(cycles[0].field.as_deref(), Some("supersedes"));
}

#[test]
fn custom_acyclic_field_detects_cycles() {
    let profile = build_profile(
        "p",
        false,
        &[(
            "item",
            "type item {\n  field depends {\n    kind: ref\n    target: item\n    acyclic: true\n    many: true\n  }\n}\n",
        )],
        &[],
    );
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
    assert!(diags
        .iter()
        .any(|d| d.code == "E-CYCLE" && d.field.as_deref() == Some("depends")));
}

#[test]
fn long_supersedes_chain_validates_iteratively() {
    let profile = build_profile(
        "p",
        false,
        &[(
            "item",
            "type item {\n  field supersedes {\n    kind: ref\n    target: item\n    many: true\n    acyclic: true\n  }\n}\n",
        )],
        &[],
    );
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
fn evaluates_coverage_rules() {
    let profile = build_profile(
        "p",
        false,
        &[
            (
                "req",
                r#"type req {
  field status {
    kind: enum
    values: ok
    values: draft
  }

  field verifies {
    kind: ref
    target: tgt
    many: true
  }
}
"#,
            ),
            (
                "child",
                "type child {\n  field title {\n    kind: string\n  }\n}\n",
            ),
            (
                "tgt",
                r#"type tgt {
  field status {
    kind: enum
    values: active
    values: draft
  }

  field link {
    kind: ref
    target: "*"
  }
}
"#,
            ),
        ],
        &[
            (
                "req-ok-child",
                r#"coverage req-ok-child {
  kind: requires_child
  source_type: req
  when_field: status
  when_value: ok
  child_type: child
  severity: error
  message: "FR approved without AC"
}
"#,
            ),
            (
                "tgt-active-ref",
                r#"coverage tgt-active-ref {
  kind: requires_ref
  source_type: tgt
  when_field: status
  when_value: active
  field: link
}
"#,
            ),
            (
                "tgt-active-incoming",
                r#"coverage tgt-active-incoming {
  kind: requires_incoming
  target_type: tgt
  when_field: status
  when_value: active
  from_type: req
  field: verifies
  severity: warning
  message: "Active tgt without req"
}
"#,
            ),
        ],
    );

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
    snapshot: Option<&str>,
    digest: Option<String>,
    valid_until: &str,
) -> Vec<Field> {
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
    let profile = build_profile("p", true, &[], &[]);

    let vig = node_in_file(
        "s1.dall",
        "source",
        "S-VIG",
        source_field_set(Some("assets/snap.txt"), Some(digest.clone()), "2027-01-01"),
        vec![],
    );
    let exp = node_in_file(
        "s2.dall",
        "source",
        "S-EXP",
        source_field_set(Some("assets/snap.txt"), Some(digest.clone()), "2026-01-01"),
        vec![],
    );
    let nosnap = node_in_file(
        "s3.dall",
        "source",
        "S-NOSNAP",
        source_field_set(None, Some(digest.clone()), "2027-01-01"),
        vec![],
    );
    let modified = node_in_file(
        "s4.dall",
        "source",
        "S-MOD",
        source_field_set(Some("assets/snap.txt"), Some(bad_digest), "2027-01-01"),
        vec![],
    );
    let pending = node_in_file(
        "s5.dall",
        "source",
        "S-PEND",
        source_field_set(Some("assets/snap.txt"), None, "2027-01-01"),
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
    assert_eq!(for_node("S-EXP").len(), 1);
    assert_eq!(for_node("S-EXP")[0].code, "E-SOURCE-EXPIRED");
    assert!(for_node("S-NOSNAP")
        .iter()
        .any(|d| d.code == "W-SOURCE-NO-SNAPSHOT" && d.severity == Severity::Warning));
    assert!(for_node("S-MOD")
        .iter()
        .any(|d| d.code == "E-SOURCE-DIGEST-MISMATCH"));
    assert!(for_node("S-PEND")
        .iter()
        .any(|d| d.code == "W-SOURCE-PENDING" && d.severity == Severity::Warning));

    let no_as_of = validate_project(&loaded, None);
    assert!(!no_as_of.iter().any(|d| d.code == "E-SOURCE-EXPIRED"));
    assert_eq!(source_status(&loaded, &exp, None), SourceStatus::Current);
}

#[test]
fn identity_missing_invalid_duplicate_and_hash_errors() {
    let profile = build_profile(
        "p",
        false,
        &[(
            "doc",
            "type doc {\n  field title {\n    kind: string\n  }\n}\n",
        )],
        &[],
    );
    let raw = node_in_file(
        "a.dall",
        "doc",
        "A",
        vec![field("title", string("A"))],
        vec![],
    );
    let loaded = raw_project_with_roots(Path::new("."), profile.clone(), vec![raw]);
    let diags = validate_project(&loaded, None);
    assert!(has_code(&diags, "E-NID-MISSING"), "{diags:?}");
    assert!(has_code(&diags, "E-HASH-MISSING"), "{diags:?}");

    let mut bad_nid = node_in_file(
        "a.dall",
        "doc",
        "A",
        vec![field("title", string("A"))],
        vec![],
    );
    set_nid(&mut bad_nid, "nid_falso");
    materialize_hash(&mut bad_nid);
    let loaded = raw_project_with_roots(Path::new("."), profile.clone(), vec![bad_nid]);
    let diags = validate_project(&loaded, None);
    assert!(has_code(&diags, "E-NID-INVALID"), "{diags:?}");

    let mut n1 = node_in_file(
        "a.dall",
        "doc",
        "A",
        vec![field("title", string("A"))],
        vec![],
    );
    let mut n2 = node_in_file(
        "b.dall",
        "doc",
        "B",
        vec![field("title", string("B"))],
        vec![],
    );
    let same = "n_11111111111111111111111111111111";
    set_nid(&mut n1, same);
    materialize_hash(&mut n1);
    set_nid(&mut n2, same);
    materialize_hash(&mut n2);
    let loaded = raw_project_with_roots(Path::new("."), profile.clone(), vec![n1, n2]);
    let diags = validate_project(&loaded, None);
    assert!(has_code(&diags, "E-NID-DUPLICATE"), "{diags:?}");

    let mut bad_hash = node_in_file(
        "a.dall",
        "doc",
        "A",
        vec![field("title", string("A"))],
        vec![],
    );
    set_nid(&mut bad_hash, "n_22222222222222222222222222222222");
    set_hash(&mut bad_hash, "h1_00000000000000000000000000000000");
    let loaded = raw_project_with_roots(Path::new("."), profile.clone(), vec![bad_hash]);
    let diags = validate_project(&loaded, None);
    assert!(has_code(&diags, "E-HASH-MISMATCH"), "{diags:?}");

    let mut malformed_hash = node_in_file(
        "a.dall",
        "doc",
        "A",
        vec![field("title", string("A"))],
        vec![],
    );
    set_nid(&mut malformed_hash, "n_33333333333333333333333333333333");
    set_hash(&mut malformed_hash, "hash:v1");
    let loaded = raw_project_with_roots(Path::new("."), profile.clone(), vec![malformed_hash]);
    let diags = validate_project(&loaded, None);
    assert!(has_code(&diags, "E-HASH-INVALID"), "{diags:?}");

    // A valid explicit identity passes with no identity diagnostics.
    let mut good = node_in_file(
        "a.dall",
        "doc",
        "A",
        vec![field("title", string("A"))],
        vec![],
    );
    set_nid(&mut good, "n_44444444444444444444444444444444");
    materialize_hash(&mut good);
    assert!(is_valid_nid(explicit_nid(&good).unwrap()));
    assert_eq!(explicit_hash(&good).unwrap(), node_hash(&good));
    let loaded = raw_project_with_roots(Path::new("."), profile, vec![good]);
    let diags = validate_project(&loaded, None);
    assert!(diags.is_empty(), "{diags:?}");
}

#[test]
fn load_project_roundtrip_with_parser() {
    let dir = TempDir::new("roundtrip");
    write_profile(
        dir.path(),
        "roundtrip",
        false,
        &[(
            "doc",
            "type doc {\n  field title {\n    kind: string\n    required: true\n  }\n}\n",
        )],
        &[],
    );
    fs::create_dir_all(dir.path().join("sub")).unwrap();
    let src = "doc D-1 {\n  title: \"Hello\"\n}\n";
    let mut parsed = documentall::syntax::parse_str("sub/one.dall", src).unwrap();
    let mut counter = 0usize;
    stamp_tree(&mut parsed, &mut counter);
    fs::write(
        dir.path().join("sub/one.dall"),
        serialize_document(&parsed).unwrap(),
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
    let dir = TempDir::new("load-missing");
    let errors = load_project(dir.path(), None).unwrap_err();
    assert!(errors.iter().any(|d| d.code == "E-PROFILE-MISSING"));

    let dir = TempDir::new("load-empty");
    write_profile(dir.path(), "vacio", false, &[], &[]);
    let loaded = load_project(dir.path(), None).unwrap();
    assert_eq!(loaded.profile.project, "vacio");
    assert!(loaded.files.is_empty());
    assert!(loaded.all_nodes().is_empty());
}

#[test]
fn load_project_reports_invalid_utf8_and_bom() {
    let dir = TempDir::new("encoding");
    write_profile(dir.path(), "enc", false, &[], &[]);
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
    write_profile(dir.path(), "big", false, &[], &[]);
    let mut bytes = vec![b' '; MAX_FILE_BYTES + 1];
    bytes[0] = b'd';
    fs::write(dir.path().join("big.dall"), bytes).unwrap();
    let errors = load_project(dir.path(), None).expect_err("oversized file must be rejected");
    assert!(errors
        .iter()
        .any(|d| d.code == "E-FILE-TOO-LARGE" && d.file == "big.dall"));
}

#[test]
fn unresolved_mentions_warn_and_resolved_mentions_do_not() {
    let profile = build_profile(
        "p",
        false,
        &[(
            "doc",
            r#"type doc {
  field title {
    kind: string
  }

  field body {
    kind: prose
  }

  field link {
    kind: ref
    target: doc
    many: true
  }
}
"#,
        )],
        &[],
    );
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
    let profile = build_profile("p", true, &[], &[]);
    let leak = node_in_file(
        "leak.dall",
        "source",
        "S-LEAK",
        source_field_set(Some("assets/evil.txt"), Some(leaked_digest), "2027-01-01"),
        vec![],
    );
    let bad = node_in_file(
        "bad.dall",
        "source",
        "S-BAD",
        source_field_set(Some("assets/evil.txt"), Some(wrong_digest), "2027-01-01"),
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

#[test]
fn profile_invalid_coherence_is_rejected() {
    let cases: Vec<(&str, Vec<(&str, &str)>, Vec<(&str, &str)>)> = vec![
        (
            "enum empty values",
            vec![("doc", "type doc {\n  field status {\n    kind: enum\n  }\n}\n")],
            vec![],
        ),
        (
            "unknown ref target",
            vec![("doc", "type doc {\n  field link {\n    kind: ref\n    target: missing\n  }\n}\n")],
            vec![],
        ),
        (
            "coverage unknown source_type",
            vec![("doc", "type doc {\n  field title {\n    kind: string\n  }\n}\n")],
            vec![("rule", "coverage rule {\n  kind: requires_ref\n  source_type: nope\n  field: title\n}\n")],
        ),
        (
            "coverage missing field",
            vec![("doc", "type doc {\n  field title {\n    kind: string\n  }\n}\n")],
            vec![("rule", "coverage rule {\n  kind: requires_ref\n  source_type: doc\n  field: nope\n}\n")],
        ),
        (
            "coverage missing when_field",
            vec![("doc", "type doc {\n  field title {\n    kind: string\n  }\n}\n")],
            vec![("rule", "coverage rule {\n  kind: requires_child\n  source_type: doc\n  child_type: doc\n  when_field: nope\n}\n")],
        ),
    ];
    for (label, types, coverage) in cases {
        let errors = profile_from("p", false, &types, &coverage).expect_err(label);
        assert!(
            errors.iter().any(|d| d.code == "E-PROFILE-INVALID"),
            "{label}: {errors:?}"
        );
    }
}
