use crate::common::TempDir;
use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

use sha2::{Digest, Sha256};

use documentall::format::serialize_document;
use documentall::identity::{
    explicit_hash, explicit_nid, is_valid_nid, materialize_hash, node_hash, set_hash, set_nid,
};
use documentall::model::{Diagnostic, Field, Node, Severity, Span, Value};
use documentall::profile::{
    build_profile_from_sources, load_profile, profile_schema_json, CheckKind, FieldType,
    Profile, ProjectConfig, STD_SOURCE_TYPE,
};
use documentall::syntax::MAX_FILE_BYTES;
use documentall::validate::{
    load_project, validate_project, LoadedFile, LoadedProject,
};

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
        components: Vec::new(),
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

fn config(name: &str) -> ProjectConfig {
    ProjectConfig {
        tests: Default::default(),
        name: name.to_string(),
        format: Default::default(),
        ack_limit: None,
        start: None,
    }
}

fn build_profile_result(
    project: &str,
    with_std: bool,
    types: &[(&str, &str)],
) -> Result<Profile, Vec<Diagnostic>> {
    let files: Vec<(String, &str)> =
        types.iter().map(|(name, source)| (format!("types/{name}.dall"), *source)).collect();
    let refs: Vec<(&str, &str)> = files.iter().map(|(path, source)| (path.as_str(), *source)).collect();
    build_profile_from_sources(config(project), &refs, with_std)
}

fn build_profile(project: &str, with_std: bool, types: &[(&str, &str)]) -> Profile {
    build_profile_result(project, with_std, types).expect("valid profile")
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
        tests: Default::default(),
        registry: Default::default(),
        file_digests: Default::default(),
        pending: Default::default(),
        root_dir: root_dir.to_path_buf(),
        config: config(&profile.project),
        config_path: "documentall.toml".to_string(),
        config_bytes: String::new(),
        profile,
        profile_files: Vec::new(),
        files: roots
            .into_iter()
            .map(|root| LoadedFile {
                path: root.file.clone(),
                bytes: "x".repeat(256),
                imports: Vec::new(),
                root,
                extra_roots: Vec::new(),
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

/// Write a v2 project: `documentall.toml` plus definition files at any path.
fn write_profile(root: &Path, project: &str, types: &[(&str, &str)]) {
    fs::write(
        root.join("documentall.toml"),
        format!("name = \"{project}\"\n"),
    )
    .unwrap();
    for (name, source) in types {
        let path = root.join(format!("types/{name}.dall"));
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, source).unwrap();
    }
}

const CUSTOM_FR: &str = r#"_type fr {
  label: "Functional requirement"
  child: ac

  _field title {
    kind: string
    required: true
  }

  _field status {
    kind: enum
    values: draft
    values: approved
    required: true
  }

  _field statement {
    kind: prose
    required: true
  }

  _field derives_from {
    kind: ref
    target: process
    role: constrained_by
    many: true
  }

  _field relates {
    kind: ref
    target: obligation
    many: true
  }

  _check approved_has_ac {
    strategy: child
    child: ac
    when_field: status
    when_value: approved
    severity: warning
    message: "FR approved without AC"
  }
}
"#;

const CUSTOM_PROFILE_TYPES: &[(&str, &str)] = &[
    ("fr", CUSTOM_FR),
    ("ac", "_type ac {\n  _field statement {\n    kind: string\n  }\n}\n"),
    (
        "adr",
        "_type adr {\n  _field relates {\n    kind: ref\n    target: obligation\n    many: true\n  }\n}\n",
    ),
    ("obligation", "_type obligation {\n  _check covered {\n    strategy: incoming\n    from: fr\n    from: adr\n    field: relates\n  }\n}\n"),
    ("process", "_type process {\n}\n"),
];

#[test]
fn accepts_several_types_with_checks_in_one_definition_file() {
    let source = r#"_type fr {
  child: ac

  _check has_ac {
    strategy: child
    child: ac
  }

  _field title {
    kind: string
  }
}

_type ac {
  _field statement {
    kind: prose
  }
}
"#;
    let profile = build_profile_result("multi", false, &[("types/all", source)])
        .expect("multi-definition profile must load");
    assert!(profile.types.contains_key("fr"));
    assert!(profile.types.contains_key("ac"));
    assert_eq!(profile.types["fr"].checks["has_ac"].child.as_deref(), Some("ac"));
}

#[test]
fn parses_custom_dall_profile_without_stdlib() {
    let profile = build_profile(
        "my-project",
        false,
        CUSTOM_PROFILE_TYPES,
    );
    assert_eq!(profile.project, "my-project");
    assert!(profile.types.contains_key("fr"));
    assert!(!profile.types.contains_key("_std::docs::source"));
    assert!(!profile.types.contains_key("_std::docs::class"));

    let fr = &profile.types["fr"];
    assert_eq!(fr.label.as_deref(), Some("Functional requirement"));
    assert_eq!(fr.children, vec!["ac".to_string()]);
    assert!(fr.components.is_empty());
    assert_eq!(fr.fields["title"].field_type, FieldType::String);
    assert!(fr.fields["title"].required);
    assert!(!fr.fields["title"].many);
    assert_eq!(fr.fields["title"].origin, "fr");
    assert_eq!(fr.fields["status"].field_type, FieldType::Enum);
    assert_eq!(fr.fields["status"].values, vec!["draft", "approved"]);
    assert_eq!(fr.fields["statement"].field_type, FieldType::Prose);
    assert_eq!(fr.fields["derives_from"].field_type, FieldType::Ref);
    assert_eq!(fr.fields["derives_from"].targets, vec!["process"]);
    assert_eq!(fr.fields["derives_from"].roles, vec!["constrained_by"]);
    assert!(fr.fields["derives_from"].many);
    assert!(!fr.fields["derives_from"].required);

    let has_ac = &fr.checks["approved_has_ac"];
    assert_eq!((has_ac.kind, has_ac.severity), (CheckKind::Child, Severity::Warning));
    assert_eq!(has_ac.message.as_deref(), Some("FR approved without AC"));
    assert_eq!((has_ac.origin.as_str(), has_ac.scope().as_deref()), ("fr", Some("status=approved")));
    let covered = &profile.types["obligation"].checks["covered"];
    assert_eq!((covered.kind, covered.severity), (CheckKind::Incoming, Severity::Error));
    assert_eq!(covered.from, vec!["fr", "adr"]);
}

#[test]
fn profile_scan_loads_definitions_from_any_path_and_std_namespaces_do_not_collide() {
    let dir = TempDir::empty();
    write_profile(
        dir.path(),
        "with-std",
        &[(
            "fr",
            "_type fr {\n  label: \"Custom FR\"\n\n  _field only_this {\n    kind: string\n  }\n}\n",
        )],
    );
    let profile = load_profile(dir.path()).unwrap();
    // The standard library is always present in its own `_std` namespace and
    // never overrides or is overridden by a user type with the same short name.
    assert_eq!(profile.types["fr"].label.as_deref(), Some("Custom FR"));
    assert!(profile.types["fr"].fields.contains_key("only_this"));
    assert!(!profile.types["fr"].fields.contains_key("title"));
    assert!(profile.types.contains_key("_std::docs::fr"));
    assert!(profile.types.contains_key("_std::docs::ac"));
    assert!(profile.types.contains_key("_std::docs::source"));
    assert!(profile.types.contains_key("_std::docs::class"));
    assert_eq!(profile.types["_std::docs::fr"].checks["approved_has_ac"].kind, CheckKind::Child);
    assert_eq!(profile.types["_std::docs::obligation"].checks["active_is_covered"].kind, CheckKind::Incoming);
}

#[test]
fn definitions_are_classified_by_root_kind_and_revision_includes_config_and_definitions() {
    let dir = TempDir::empty();
    write_profile(
        dir.path(),
        "excl",
        &[(
            "fr",
            "use _std::docs::ac\n\n_type fr {\n  child: _std::docs::ac\n\n  _field title {\n    kind: string\n    required: true\n  }\n\n  _field status {\n    kind: enum\n    values: draft\n    values: approved\n    required: true\n  }\n\n  _field statement {\n    kind: prose\n    required: true\n  }\n}\n",
        )],
    );
    fs::create_dir_all(dir.path().join("requirements")).unwrap();
    let source = "fr FR-1 {\n  title: \"Hello\"\n  status: draft\n  statement: \"Body.\"\n}\n";
    let mut parsed = documentall::syntax::parse_str("requirements/FR-1.dall", source).unwrap();
    let mut counter = 0usize;
    stamp_tree(&mut parsed, &mut counter);
    fs::write(
        dir.path().join("requirements/FR-1.dall"),
        serialize_document(&parsed).unwrap(),
    )
    .unwrap();

    let loaded = load_project(dir.path()).unwrap();
    assert_eq!(loaded.files.len(), 1, "only documents are corpus files");
    assert_eq!(loaded.files[0].path, "requirements/FR-1.dall");
    assert_eq!(loaded.profile_files.len(), 1);
    assert_eq!(loaded.profile_files[0].path, "types/fr.dall");
    assert_eq!(loaded.config_path, "documentall.toml");

    let revision_before = documentall::query::project_revision(&loaded);
    // Changing only the configuration changes the revision.
    fs::write(dir.path().join("documentall.toml"), "name = \"excl2\"\n").unwrap();
    let loaded2 = load_project(dir.path()).unwrap();
    assert_ne!(
        revision_before,
        documentall::query::project_revision(&loaded2)
    );

    // Changing only a definition file changes the revision.
    let type_file = dir.path().join("types/fr.dall");
    let text = fs::read_to_string(&type_file)
        .unwrap()
        .replace("Hello", "Hello");
    fs::write(
        &type_file,
        text.replace("draft", "draft\n    values: review"),
    )
    .unwrap();
    let loaded3 = load_project(dir.path()).unwrap();
    assert_ne!(
        documentall::query::project_revision(&loaded2),
        documentall::query::project_revision(&loaded3)
    );
}

#[test]
fn missing_or_broken_profile_is_diagnosed() {
    let dir = TempDir::empty();
    let errors = load_profile(dir.path()).unwrap_err();
    assert!(
        errors.iter().any(|d| d.code == "E-PROFILE-MISSING"),
        "{errors:?}"
    );
    assert!(errors.iter().all(|d| d.file == "documentall.toml"));

    let dir = TempDir::empty();
    fs::write(
        dir.path().join("documentall.toml"),
        "name = \"x\"\nunknown = 1\n",
    )
    .unwrap();
    let errors = load_profile(dir.path()).unwrap_err();
    assert!(
        errors.iter().any(|d| d.code == "E-PROFILE-INVALID"),
        "{errors:?}"
    );

    let dir = TempDir::empty();
    fs::write(
        dir.path().join("documentall.toml"),
        "name = \"x\"\nuse_std = true\n",
    )
    .unwrap();
    let errors = load_profile(dir.path()).unwrap_err();
    assert!(
        errors.iter().any(|d| d.code == "E-PROFILE-INVALID"),
        "{errors:?}"
    );

    let dir = TempDir::empty();
    write_profile(
        dir.path(),
        "bad",
        &[(
            "doc",
            "_type doc {\n  _field _nid {\n    kind: string\n  }\n}\n",
        )],
    );
    let errors = load_profile(dir.path()).unwrap_err();
    assert!(
        errors.iter().any(|d| d.code == "E-RESERVED-NAME"),
        "{errors:?}"
    );

    let dir = TempDir::empty();
    fs::write(dir.path().join("documentall.toml"), "name = \"x\"\n").unwrap();
    fs::create_dir_all(dir.path().join("types")).unwrap();
    fs::write(
        dir.path().join("types/broken.dall"),
        "_type broken {\n  # no\n}\n",
    )
    .unwrap();
    let errors = load_profile(dir.path()).unwrap_err();
    assert!(
        errors.iter().any(|d| d.code == "E-PROFILE-PARSE"),
        "{errors:?}"
    );

    let dir = TempDir::empty();
    write_profile(
        dir.path(),
        "bad",
        &[("_std::docs::fr", "_type _std::docs::fr {\n}\n")],
    );
    let errors = load_profile(dir.path()).unwrap_err();
    assert!(
        errors.iter().any(|d| d.code == "E-RESERVED-NAME"),
        "{errors:?}"
    );
}

#[test]
fn schema_json_describes_profile_and_reserved_names() {
    let profile = build_profile(
        "my-project",
        false,
        CUSTOM_PROFILE_TYPES,
    );
    let schema = profile_schema_json(&profile);
    assert_eq!(schema["project"], "my-project");
    assert_eq!(schema["name"], "my-project");
    assert_eq!(
        schema["reserved_fields"],
        serde_json::json!(["_nid", "_hash", "_ack", "_flag", "_test"])
    );
    assert_eq!(
        schema["reserved_kinds"],
        serde_json::json!(["_type", "_field", "_check"])
    );
    assert_eq!(schema["reserved_namespaces"], serde_json::json!(["_std"]));
    assert_eq!(schema["types"]["fr"]["fields"]["status"]["type"], "enum");
    assert_eq!(schema["types"]["fr"]["fields"]["status"]["required"], true);
    assert_eq!(schema["types"]["fr"]["fields"]["status"]["origin"], "fr");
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
    assert_eq!(schema["types"]["fr"]["children"][0], "ac");
    assert_eq!(
        schema["types"]["fr"]["checks"]["approved_has_ac"],
        serde_json::json!({
            "kind": "child", "strategy": "child", "child": "ac", "when_field": "status",
            "when_value": ["approved"], "severity": "warning", "message": "FR approved without AC", "origin": "fr",
        })
    );

    let std_profile = build_profile("std", true, &[]);
    let std_schema = profile_schema_json(&std_profile);
    assert_eq!(
        std_schema["types"]["_std::docs::source"]["fields"]["url"]["type"],
        "external"
    );
    assert!(std_schema["types"].get("_std::docs::diagram").is_some());
}

const BASIC_DOC: &str = r#"_type doc {
  child: item

  _field title {
    kind: string
    required: true
  }

  _field status {
    kind: enum
    values: draft
    values: approved
    required: true
  }

  _field body {
    kind: prose
  }

  _field when {
    kind: date
  }

  _field count {
    kind: number
  }

  _field enabled {
    kind: bool
  }

  _field snapshot {
    kind: asset
  }

  _field url {
    kind: external
  }

  _field tags {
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
                "_type item {\n  _field title {\n    kind: string\n  }\n}\n",
            ),
        ],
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
        &validate_project(&duplicated),
        "E-ID-DUPLICATE"
    ));

    let unknown = node("mystery", "M-1", vec![], vec![]);
    assert!(has_code(
        &validate_project(&project(profile.clone(), &unknown)),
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
    let diags = validate_project(&project(profile.clone(), &doc));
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
        &validate_project(&project(profile.clone(), &doc2)),
        "E-CHILD-TYPE"
    ));

    // A type without `child:` declarations accepts no children at all.
    let item_profile = build_profile(
        "p",
        false,
        &[(
            "item",
            "_type item {\n  _field title {\n    kind: string\n  }\n}\n",
        )],
    );
    let item_with_child = node(
        "item",
        "I-2",
        vec![field("title", string("x"))],
        vec![node("item", "I-3", vec![], vec![])],
    );
    assert!(has_code(
        &validate_project(&project(item_profile, &item_with_child)),
        "E-CHILD-TYPE"
    ));

    let minimal = node("doc", "D-4", vec![field("body", prose("text"))], vec![]);
    assert!(has_code(
        &validate_project(&project(profile, &minimal)),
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
    let diags = validate_project(&project(profile.clone(), &n));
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

    let dir = TempDir::empty();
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
    let diags = validate_project(&valid_project);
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
            has_code(&validate_project(&bad_project), "E-ASSET"),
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
        let diags = validate_project(&project(profile.clone(), &ext));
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
                r#"_type item {
  _field title {
    kind: string
  }

  _field related {
    kind: ref
    target: item
    many: true
  }

  _field governed {
    kind: ref
    target: item
    role: depends_on
    role: satisfies
    many: true
  }

  _field only_item {
    kind: ref
    target: item
    many: true
  }
}
"#,
            ),
            (
                "special",
                "_type special {\n  _field title {\n    kind: string\n  }\n}\n",
            ),
        ],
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
    let diags = validate_project(&ref_project);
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
            "_type adr {\n  _field title {\n    kind: string\n  }\n\n  _field supersedes {\n    kind: ref\n    target: adr\n    many: true\n  }\n}\n",
        )],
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
    let diags = validate_project(&loaded);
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
            "_type item {\n  _field depends {\n    kind: ref\n    target: item\n    acyclic: true\n    many: true\n  }\n}\n",
        )],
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
    let diags = validate_project(&loaded);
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
            "_type item {\n  _field supersedes {\n    kind: ref\n    target: item\n    many: true\n    acyclic: true\n  }\n}\n",
        )],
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
    let diags = validate_project(&loaded);
    // Every node has a `supersedes` reference or is the target of one, so the
    // anti-rot rule reports one `W-ACK-MISSING` for each of them; the
    // chain must still validate iteratively with no structural error.
    assert!(
        diags
            .iter()
            .all(|d| d.severity == Severity::Warning && d.code == "W-ACK-MISSING"),
        "{:?}",
        &diags[..diags.len().min(5)]
    );
    assert_eq!(diags.len(), count, "one warning per node");
}

#[test]
fn a_type_asks_its_documents_for_children_fields_and_references() {
    let profile = build_profile(
        "p",
        false,
        &[
            (
                "req",
                r#"_type req {
  child: child

  _field status {
    kind: enum
    values: ok
    values: draft
  }

  _field verifies {
    kind: ref
    target: tgt
    many: true
  }

  _check has_child {
    strategy: child
    child: child
    when_field: status
    when_value: ok
    message: "FR approved without AC"
  }
}
"#,
            ),
            (
                "child",
                "_type child {\n  _field title {\n    kind: string\n  }\n}\n",
            ),
            (
                "tgt",
                r#"_type tgt {
  _field status {
    kind: enum
    values: active
    values: draft
  }

  _field link {
    kind: ref
    target: "*"
  }

  _check has_link {
    strategy: field
    field: link
    when_field: status
    when_value: active
  }

  _check has_req {
    strategy: incoming
    from: req
    field: verifies
    when_field: status
    when_value: active
    severity: warning
    message: "Active tgt without req"
  }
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
    let diags = validate_project(&loaded);

    let r1_diags: Vec<_> = diags
        .iter()
        .filter(|d| d.node.as_deref() == Some("R-1"))
        .collect();
    assert_eq!(r1_diags.len(), 1, "{diags:?}");
    assert_eq!(r1_diags[0].code, "E-CHECK-CHILD");
    assert_eq!(r1_diags[0].severity, Severity::Error);
    assert_eq!(r1_diags[0].message, "FR approved without AC (check has_child of req)");

    let t1_diags: Vec<_> = diags
        .iter()
        .filter(|d| d.node.as_deref() == Some("T-1"))
        .collect();
    assert!(t1_diags.iter().any(|d| d.code == "E-CHECK-FIELD"));
    let incoming = t1_diags
        .iter()
        .find(|d| d.code == "W-CHECK-INCOMING")
        .expect("missing reference");
    assert_eq!(incoming.severity, Severity::Warning);
    assert_eq!(incoming.message, "Active tgt without req (check has_req of tgt)");

    for satisfied_id in ["R-DRAFT", "R-OK", "T-OK", "C-1"] {
        assert!(
            !diags
                .iter()
                .any(|d| d.node.as_deref() == Some(satisfied_id) && d.code.contains("-CHECK-")),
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
fn identity_missing_invalid_duplicate_and_hash_errors() {
    let profile = build_profile(
        "p",
        false,
        &[(
            "doc",
            "_type doc {\n  _field title {\n    kind: string\n  }\n}\n",
        )],
    );
    let raw = node_in_file(
        "a.dall",
        "doc",
        "A",
        vec![field("title", string("A"))],
        vec![],
    );
    let loaded = raw_project_with_roots(Path::new("."), profile.clone(), vec![raw]);
    let diags = validate_project(&loaded);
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
    let diags = validate_project(&loaded);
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
    let diags = validate_project(&loaded);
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
    let diags = validate_project(&loaded);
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
    let diags = validate_project(&loaded);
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
    let diags = validate_project(&loaded);
    assert!(diags.is_empty(), "{diags:?}");
}

#[test]
fn reserved_ack_field_is_validated_and_never_changes_a_hash() {
    let profile = build_profile(
        "p",
        false,
        &[(
            "doc",
            "_type doc {\n  _field title {\n    kind: string\n  }\n}\n",
        )],
    );
    // A malformed `_ack` is rejected with `E-ACK-INVALID`.
    let mut malformed = node_in_file(
        "a.dall",
        "doc",
        "A",
        vec![field("title", string("A")), field("_ack", bare("pending"))],
        vec![],
    );
    set_nid(&mut malformed, "n_55555555555555555555555555555555");
    materialize_hash(&mut malformed);
    let loaded = raw_project_with_roots(Path::new("."), profile.clone(), vec![malformed]);
    let diags = validate_project(&loaded);
    assert!(has_code(&diags, "E-ACK-INVALID"), "{diags:?}");

    // A well-formed `_ack` that matches the derived subtree hash is accepted,
    // and writing it never changes `h1_` or `h2_`.
    let mut node = node_in_file(
        "a.dall",
        "doc",
        "A",
        vec![field("title", string("A"))],
        vec![],
    );
    set_nid(&mut node, "n_55555555555555555555555555555555");
    materialize_hash(&mut node);
    let hash_before = node_hash(&node);
    let subtree_before = documentall::identity::compute_h2(&node, &|_: &str| None);
    assert!(documentall::identity::is_valid_subtree_hash(
        &subtree_before
    ));
    documentall::identity::set_ack(&mut node, &subtree_before);
    assert_eq!(node_hash(&node), hash_before, "_ack is excluded from h1");
    assert_eq!(
        documentall::identity::compute_h2(&node, &|_: &str| None),
        subtree_before,
        "_ack is excluded from h2"
    );
    let loaded = raw_project_with_roots(Path::new("."), profile.clone(), vec![node]);
    let diags = validate_project(&loaded);
    assert!(diags.is_empty(), "{diags:?}");

    // An `_ack` that no longer matches the subtree hash is `W-REF-STALE`.
    let mut stale = node_in_file(
        "a.dall",
        "doc",
        "A",
        vec![
            field("title", string("A")),
            field("_ack", bare("h2_00000000000000000000000000000000")),
        ],
        vec![],
    );
    set_nid(&mut stale, "n_55555555555555555555555555555555");
    materialize_hash(&mut stale);
    let loaded = raw_project_with_roots(Path::new("."), profile.clone(), vec![stale]);
    let diags = validate_project(&loaded);
    assert!(has_code(&diags, "W-REF-STALE"), "{diags:?}");
    assert!(!has_code(&diags, "E-ACK-INVALID"), "{diags:?}");

    let mut bad = node_in_file(
        "b.dall",
        "doc",
        "B",
        vec![field("title", string("B")), field("_other", bare("x"))],
        vec![],
    );
    set_nid(&mut bad, "n_66666666666666666666666666666666");
    materialize_hash(&mut bad);
    let loaded = raw_project_with_roots(
        Path::new("."),
        build_profile(
            "p",
            false,
            &[(
                "doc",
                "_type doc {\n  _field title {\n    kind: string\n  }\n}\n",
            )],
        ),
        vec![bad],
    );
    let diags = validate_project(&loaded);
    assert!(has_code(&diags, "E-RESERVED-NAME"), "{diags:?}");
}

#[test]
fn load_project_roundtrip_with_parser() {
    let dir = TempDir::empty();
    write_profile(
        dir.path(),
        "roundtrip",
        &[(
            "doc",
            "_type doc {\n  _field title {\n    kind: string\n    required: true\n  }\n}\n",
        )],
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
    let loaded = load_project(dir.path()).unwrap();
    assert_eq!(loaded.files.len(), 1);
    assert_eq!(loaded.files[0].path, "sub/one.dall");
    assert_eq!(loaded.find_node("D-1").unwrap().kind, "doc");
    assert!(loaded.parent_of("D-1").is_none());
    let diags = validate_project(&loaded);
    assert!(diags.is_empty(), "{diags:?}");
}

#[test]
fn load_project_missing_profile_and_empty_project() {
    let dir = TempDir::empty();
    let errors = load_project(dir.path()).unwrap_err();
    assert!(errors.iter().any(|d| d.code == "E-PROFILE-MISSING"));

    let dir = TempDir::empty();
    write_profile(dir.path(), "vacio", &[]);
    let loaded = load_project(dir.path()).unwrap();
    assert_eq!(loaded.profile.project, "vacio");
    assert!(loaded.files.is_empty());
    assert!(loaded.all_nodes().is_empty());
    assert!(!loaded.profile.types.is_empty(), "stdlib is always present");
}

#[test]
fn load_project_reports_invalid_utf8_and_bom() {
    let dir = TempDir::empty();
    write_profile(dir.path(), "enc", &[]);
    fs::write(dir.path().join("bad.dall"), [b'f', b'r', b' ', 0xff, b'x']).unwrap();
    let mut bom = vec![0xef, 0xbb, 0xbf];
    bom.extend_from_slice(b"doc D-1 {\n  title: \"x\"\n}\n");
    fs::write(dir.path().join("bom.dall"), bom).unwrap();
    let errors = load_project(dir.path()).expect_err("encoding errors must be reported");
    assert!(errors
        .iter()
        .any(|d| d.code == "E-ENCODING" && d.file == "bad.dall"));
    assert!(errors
        .iter()
        .any(|d| d.code == "E-BOM" && d.file == "bom.dall"));
}

#[test]
fn load_project_rejects_oversized_dall_file() {
    let dir = TempDir::empty();
    write_profile(dir.path(), "big", &[]);
    let mut bytes = vec![b' '; MAX_FILE_BYTES + 1];
    bytes[0] = b'd';
    fs::write(dir.path().join("big.dall"), bytes).unwrap();
    let errors = load_project(dir.path()).expect_err("oversized file must be rejected");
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
            r#"_type doc {
  _field title {
    kind: string
  }

  _field body {
    kind: prose
  }

  _field link {
    kind: ref
    target: doc
    many: true
  }
}
"#,
        )],
    );
    let a = node_in_file("a.dall", "doc", "FR-07", vec![], vec![]);
    let b = node_in_file("b.dall", "doc", "ADR-CARD-2", vec![], vec![]);
    let c = node_in_file(
        "c.dall",
        "doc",
        "DOC-1",
        vec![
            field("title", string("@MISSING-1")),
            field(
                "body",
                prose("See @FR-07. and @ADR-CARD-2, also @NOPE-1; repeated @NOPE-1 and @NOPE-1."),
            ),
            field("link", reference("NOPE-2", None)),
        ],
        vec![],
    );
    let loaded = project_with_roots(Path::new("."), profile, vec![a, b, c]);
    let diags = validate_project(&loaded);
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
    assert!(!warnings.iter().any(|d| d.message.contains("@FR-07")));
    assert!(!warnings.iter().any(|d| d.message.contains("@ADR-CARD-2")));
    assert!(!warnings.iter().any(|d| d.message.contains("@NOPE-2")));
}

#[cfg(unix)]
#[test]
fn snapshot_symlink_outside_root_is_not_read() {
    use std::os::unix::fs::symlink;

    let root = TempDir::empty();
    let outside = TempDir::empty();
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
    let profile = build_profile("p", true, &[]);
    let leak = node_in_file(
        "leak.dall",
        STD_SOURCE_TYPE,
        "S-LEAK",
        source_field_set(Some("assets/evil.txt"), Some(leaked_digest), "2027-01-01"),
        vec![],
    );
    let bad = node_in_file(
        "bad.dall",
        STD_SOURCE_TYPE,
        "S-BAD",
        source_field_set(Some("assets/evil.txt"), Some(wrong_digest), "2027-01-01"),
        vec![],
    );
    let loaded = project_with_roots(root.path(), profile, vec![leak.clone(), bad.clone()]);
    let diags = validate_project(&loaded);
    for id in ["S-LEAK", "S-BAD"] {
        assert!(
            diags.iter().any(|d| d.code == "E-ASSET"
                && d.node.as_deref() == Some(id)
                && d.field.as_deref() == Some("snapshot")),
            "{id}: {diags:?}"
        );
    }
}

#[test]
fn profile_invalid_coherence_is_rejected() {
    let cases: Vec<(&str, Vec<(&str, &str)>)> = vec![
        (
            "enum empty values",
            vec![(
                "doc",
                "_type doc {\n  _field status {\n    kind: enum\n  }\n}\n",
            )],
        ),
        (
            "unknown ref target",
            vec![(
                "doc",
                "_type doc {\n  _field link {\n    kind: ref\n    target: missing\n  }\n}\n",
            )],
        ),
        (
            "check without strategy",
            vec![("doc", "_type doc {\n  child: part\n\n  _type part {\n  }\n\n  _field status {\n    kind: enum\n    values: open\n  }\n\n  _check rule {\n    field: status\n  }\n}\n")],
        ),
        (
            "check with a strategy that nobody declares",
            vec![("doc", "_type doc {\n  child: part\n\n  _type part {\n  }\n\n  _field status {\n    kind: enum\n    values: open\n  }\n\n  _check rule {\n    strategy: nope\n  }\n}\n")],
        ),
        (
            "check of an unknown child",
            vec![("doc", "_type doc {\n  child: part\n\n  _type part {\n  }\n\n  _field status {\n    kind: enum\n    values: open\n  }\n\n  _check rule {\n    strategy: child\n    child: nope\n  }\n}\n")],
        ),
        (
            "check of a child that the type does not accept",
            vec![("doc", "_type doc {\n  child: part\n\n  _type part {\n  }\n\n  _field status {\n    kind: enum\n    values: open\n  }\n\n  _check rule {\n    strategy: child\n    child: doc\n  }\n}\n")],
        ),
        (
            "check of an unknown source",
            vec![("doc", "_type doc {\n  child: part\n\n  _type part {\n  }\n\n  _field status {\n    kind: enum\n    values: open\n  }\n\n  _check rule {\n    strategy: incoming\n    from: nope\n  }\n}\n")],
        ),
        (
            "check of references in a field that is not one",
            vec![("doc", "_type doc {\n  child: part\n\n  _type part {\n  }\n\n  _field status {\n    kind: enum\n    values: open\n  }\n\n  _check rule {\n    strategy: incoming\n    from: doc\n    field: status\n  }\n}\n")],
        ),
        (
            "check of an unknown field",
            vec![("doc", "_type doc {\n  child: part\n\n  _type part {\n  }\n\n  _field status {\n    kind: enum\n    values: open\n  }\n\n  _check rule {\n    strategy: field\n    field: nope\n  }\n}\n")],
        ),
        (
            "check without its field",
            vec![("doc", "_type doc {\n  child: part\n\n  _type part {\n  }\n\n  _field status {\n    kind: enum\n    values: open\n  }\n\n  _check rule {\n    strategy: field\n  }\n}\n")],
        ),
        (
            "check with an attribute of another strategy",
            vec![("doc", "_type doc {\n  child: part\n\n  _type part {\n  }\n\n  _field status {\n    kind: enum\n    values: open\n  }\n\n  _check rule {\n    strategy: field\n    field: status\n    optional: true\n  }\n}\n")],
        ),
        (
            "check with an unknown when_field",
            vec![("doc", "_type doc {\n  child: part\n\n  _type part {\n  }\n\n  _field status {\n    kind: enum\n    values: open\n  }\n\n  _check rule {\n    strategy: field\n    field: status\n    when_field: nope\n  }\n}\n")],
        ),
        (
            "check that waits for a value that does not exist",
            vec![("doc", "_type doc {\n  child: part\n\n  _type part {\n  }\n\n  _field status {\n    kind: enum\n    values: open\n  }\n\n  _check rule {\n    strategy: field\n    field: status\n    when_field: status\n    when_value: closed\n  }\n}\n")],
        ),
        (
            "check with when_value alone",
            vec![("doc", "_type doc {\n  child: part\n\n  _type part {\n  }\n\n  _field status {\n    kind: enum\n    values: open\n  }\n\n  _check rule {\n    strategy: field\n    field: status\n    when_value: open\n  }\n}\n")],
        ),
        (
            "unknown child type",
            vec![("doc", "_type doc {\n  child: nope\n}\n")],
        ),
        (
            "unknown component",
            vec![("doc", "_type doc + nope {\n}\n")],
        ),
    ];
    for (label, types) in cases {
        let errors = build_profile_result("p", false, &types).expect_err(label);
        assert!(
            errors.iter().any(|d| d.code == "E-PROFILE-INVALID"),
            "{label}: {errors:?}"
        );
    }
}

#[test]
fn profile_meta_schema_rejects_arbitrary_fields_and_bad_shapes() {
    let cases = [
        // Fields must be declared with `_field`, not as bare meta fields.
        ("_type doc {\n  title: string\n}\n", "E-PROFILE-INVALID"),
        // Only `_field` and `_type` children are allowed.
        (
            "_type doc {\n  weird child {\n  }\n}\n",
            "E-PROFILE-INVALID",
        ),
        // `_field` requires `kind`.
        (
            "_type doc {\n  _field title {\n    required: true\n  }\n}\n",
            "E-PROFILE-INVALID",
        ),
        // Unknown attribute in `_field`.
        (
            "_type doc {\n  _field title {\n    kind: string\n    mystery: true\n  }\n}\n",
            "E-PROFILE-INVALID",
        ),
        // `allow_children` no longer exists.
        (
            "_type doc {\n  allow_children: item\n}\n",
            "E-PROFILE-INVALID",
        ),
        // Instance references are not allowed in profile values.
        (
            "_type doc {\n  child: @item\n}\n",
            "E-PROFILE-REF-NOT-ALLOWED",
        ),
        // Checks cannot contain children.
        (
            "_type doc {\n  _check rule {\n    strategy: incoming\n    _field x {\n      kind: string\n    }\n  }\n}\n",
            "E-PROFILE-INVALID",
        ),
    ];
    for (source, code) in cases {
        let errors = build_profile_from_sources(config("p"), &[("types/doc.dall", source)], false)
            .expect_err(source);
        assert!(
            errors.iter().any(|d| d.code == code),
            "{source}: {errors:?}"
        );
    }

    // Parse errors inside a definition file are reported as E-PROFILE-PARSE.
    let errors = build_profile_from_sources(
        config("p"),
        &[("types/broken.dall", "_type broken {\n  # no\n}\n")],
        false,
    )
    .expect_err("broken definition");
    assert!(
        errors.iter().any(|d| d.code == "E-PROFILE-PARSE"),
        "{errors:?}"
    );
}

#[test]
fn profile_types_map_is_deterministic_and_sorted() {
    let profile = build_profile(
        "p",
        false,
        &[
            ("z", "_type z {\n}\n"),
            ("a", "_type a {\n}\n"),
            ("m::n", "_type m::n {\n}\n"),
        ],
    );
    let keys: Vec<&str> = profile.types.keys().map(String::as_str).collect();
    assert_eq!(keys, vec!["a", "m::n", "z"]);
    let mut map = BTreeMap::new();
    for key in keys {
        map.insert(key.to_string(), ());
    }
    assert_eq!(map.len(), 3);
}

const EXTENDED_STD: &str = r#"use _std::docs::ac
use _std::docs::fr
use _std::docs::obligation

_type my::ac + _std::docs::ac {
}

_type my::fr + _std::docs::fr {
}

_type my::critical + my::fr {
}

_type my::duty + _std::docs::obligation {
}

_type my::only {
  _field strict {
    kind: ref
    target: my::fr
  }
}

_type my::lookalike {
  _field title {
    kind: string
  }

  _field status {
    kind: enum
    values: approved
  }

  _field statement {
    kind: prose
  }
}
"#;

fn extended(kind: &str, id: &str, status: &str, extra: Vec<Field>, children: Vec<Node>) -> Node {
    let mut fields = vec![
        field("title", string(id)),
        field("status", bare(status)),
        field("statement", prose("Text.\n")),
    ];
    fields.extend(extra);
    node_in_file(&format!("{id}.dall"), kind, id, fields, children)
}

#[test]
fn a_composed_type_is_valid_where_its_components_are() {
    let profile = build_profile("p", true, &[("my", EXTENDED_STD)]);
    assert!(profile.accepts("_std::docs::fr", "my::critical"), "at any depth");
    assert!(!profile.accepts("my::fr", "_std::docs::fr"), "only in one direction");

    let relates = |id: &str, role: &str| field("relates", reference(id, Some(role)));
    let ac = |id: &str| extended("my::ac", id, "implemented", vec![], vec![]);
    let roots = vec![
        // Target, child and the inherited check that asks for a child.
        extended("my::fr", "A", "approved", vec![relates("B", "depends_on"), relates("DUTY", "satisfies")], vec![ac("AC-A")]),
        extended("my::critical", "B", "approved", vec![relates("A", "refines")], vec![ac("AC-B")]),
        // A standard document accepts them too.
        extended("_std::docs::fr", "C", "approved", vec![relates("B", "depends_on")], vec![ac("AC-C")]),
        // Its inherited check asks for a reference from a standard type.
        extended("my::duty", "DUTY", "active", vec![], vec![]),
    ];
    let diagnostics = validate_project(&project_with_roots(Path::new("."), profile, roots));
    let errors: Vec<_> = diagnostics.iter().filter(|d| d.severity == Severity::Error).collect();
    assert!(errors.is_empty(), "{errors:?}");
}

#[test]
fn a_type_is_not_valid_only_for_having_the_same_fields_or_being_a_component() {
    let profile = build_profile("p", true, &[("my", EXTENDED_STD)]);
    let roots = vec![
        extended("my::lookalike", "LOOK", "approved", vec![], vec![]),
        extended("_std::docs::fr", "STD", "draft", vec![field("relates", reference("LOOK", Some("depends_on")))], vec![
            extended("my::lookalike", "CHILD", "approved", vec![], vec![]),
        ]),
        node_in_file("only.dall", "my::only", "ONLY", vec![field("strict", reference("STD", None))], vec![]),
    ];
    let diagnostics = validate_project(&project_with_roots(Path::new("."), profile, roots));
    let failed = |code: &str, id: &str| diagnostics.iter().any(|d| d.code == code && d.node.as_deref() == Some(id));
    assert!(failed("E-REF-TYPE", "STD"), "{diagnostics:?}");
    assert!(failed("E-CHILD-TYPE", "CHILD"), "{diagnostics:?}");
    assert!(failed("E-REF-TYPE", "ONLY"), "{diagnostics:?}");
}

#[test]
fn a_child_of_its_own_replaces_the_inherited_one_that_it_is_composed_from() {
    let source = r#"use _std::docs::ac
use _std::docs::fr

_type my::ac + _std::docs::ac {
}

_type my::fr + _std::docs::fr {
  child: my::ac
}

_type my::critical + my::fr {
}

_type my::both + _std::docs::fr {
  child: _std::docs::ac
  child: my::ac
}

_type my::other + _std::docs::fr {
  child: my::note
}

_type my::note {
}

_type my::nested + _std::docs::fr {
  _type ac + _std::docs::ac {
  }
}
"#;
    let profile = build_profile("p", true, &[("my", source)]);
    let children = |name: &str| profile.types[name].children.clone();
    assert_eq!(children("my::fr"), ["my::ac"]);
    assert_eq!(children("my::critical"), ["my::ac"], "it is inherited replaced");
    assert_eq!(children("my::nested"), ["my::nested::ac"], "a local type replaces it too");
    assert_eq!(children("my::both"), ["_std::docs::ac", "my::ac"], "unless it is declared");
    assert_eq!(children("my::other"), ["_std::docs::ac", "my::note"], "another type is only added");

    let roots = vec![
        extended("my::fr", "OWN", "approved", vec![], vec![extended("my::ac", "AC-OWN", "draft", vec![], vec![])]),
        extended("my::fr", "STD", "approved", vec![], vec![extended("_std::docs::ac", "AC-STD", "draft", vec![], vec![])]),
    ];
    let diagnostics = validate_project(&project_with_roots(Path::new("."), profile, roots));
    let failed: Vec<_> = diagnostics
        .iter()
        .filter(|d| d.severity == Severity::Error)
        .map(|d| (d.code.as_str(), d.node.as_deref()))
        .collect();
    assert_eq!(failed, [("E-CHILD-TYPE", Some("AC-STD"))], "{diagnostics:?}");
}
