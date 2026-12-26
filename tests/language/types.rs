//! Contract tests for the documentall v2 language/profile: reserved names,
//! canonical namespaces, file-local imports, composition, children/local types
//! and the minimal TOML project configuration.

use crate::common::TempDir;

use documentall::identity::{materialize_hash, node_hash, set_nid};
use documentall::model::{Diagnostic, Node, Value};
use documentall::profile::{
    build_profile_from_sources, parse_config, profile_schema_json, ProjectConfig,
};
use documentall::syntax::parse_str;
use documentall::validate::{load_project, find_problems};

fn config(name: &str) -> ProjectConfig {
    ProjectConfig {
        tests: Default::default(),
        name: name.to_string(),
        format: Default::default(),
        ack_limit: None,
        start: None,
    }
}

fn has_code(diagnostics: &[Diagnostic], code: &str) -> bool {
    diagnostics.iter().any(|d| d.code == code)
}

fn codes(diagnostics: &[Diagnostic]) -> Vec<String> {
    diagnostics.iter().map(|d| d.code.clone()).collect()
}

#[test]
fn composition_unions_fields_children_and_tracks_origin() {
    let sources = [
        (
            "types/base.dall",
            "_type base {\n  _field title {\n    kind: string\n    required: true\n  }\n}\n",
        ),
        (
            "types/extra.dall",
            "_type extra {\n  child: base\n\n  _field note {\n    kind: string\n  }\n}\n",
        ),
        (
            "types/composed.dall",
            "_type composed + base extra {\n  _field own {\n    kind: string\n  }\n}\n",
        ),
    ];
    let profile = build_profile_from_sources(config("p"), &sources, false).unwrap();
    let composed = &profile.types["composed"];

    // Components are canonical and sorted lexicographically.
    assert_eq!(
        composed.components,
        vec!["base".to_string(), "extra".to_string()]
    );
    // Fields are the union of components plus own fields, each with its origin.
    assert_eq!(composed.fields["title"].origin, "base");
    assert!(composed.fields["title"].required);
    assert_eq!(composed.fields["note"].origin, "extra");
    assert_eq!(composed.fields["own"].origin, "composed");
    // `child:` is unioned with dedupe and is shallow.
    assert_eq!(composed.children, vec!["base".to_string()]);
    // The components do not change.
    assert!(!profile.types["base"].fields.contains_key("own"));

    // An empty body is an explicit alias of the components.
    let alias = build_profile_from_sources(
        config("p"),
        &[
            ("types/base.dall", sources[0].1),
            ("types/alias.dall", "_type alias + base {\n}\n"),
        ],
        false,
    )
    .unwrap();
    assert_eq!(
        alias.types["alias"].fields.keys().collect::<Vec<_>>(),
        vec!["title"]
    );
    assert_eq!(alias.types["alias"].components, vec!["base".to_string()]);
}

#[test]
fn composition_rejects_collisions_duplicates_and_cycles() {
    let a = "_type a {\n  _field dup {\n    kind: string\n  }\n}\n";
    let b = "_type b {\n  _field dup {\n    kind: string\n  }\n}\n";

    let collision = build_profile_from_sources(
        config("p"),
        &[
            ("types/a.dall", a),
            ("types/b.dall", b),
            ("types/c.dall", "_type c + a b {\n}\n"),
        ],
        false,
    )
    .expect_err("field collision must fail");
    assert!(
        has_code(&collision, "E-TYPE-COMPOSE-COLLISION"),
        "{collision:?}"
    );
    let message = collision
        .iter()
        .find(|d| d.code == "E-TYPE-COMPOSE-COLLISION")
        .map(|d| d.message.clone())
        .unwrap();
    assert!(
        message.contains("'a'") && message.contains("'b'"),
        "{message}"
    );

    // Collision between a component and an own field.
    let own = build_profile_from_sources(
        config("p"),
        &[
            ("types/a.dall", a),
            (
                "types/c.dall",
                "_type c + a {\n  _field dup {\n    kind: string\n  }\n}\n",
            ),
        ],
        false,
    )
    .expect_err("own field collision must fail");
    assert!(has_code(&own, "E-TYPE-COMPOSE-COLLISION"), "{own:?}");

    let duplicate = build_profile_from_sources(
        config("p"),
        &[
            ("types/a.dall", a),
            ("types/c.dall", "_type c + a a {\n}\n"),
        ],
        false,
    )
    .expect_err("duplicate component must fail");
    assert!(
        has_code(&duplicate, "E-TYPE-COMPOSE-DUPLICATE"),
        "{duplicate:?}"
    );

    let cycle = build_profile_from_sources(
        config("p"),
        &[
            ("types/x.dall", "_type x + y {\n}\n"),
            ("types/y.dall", "_type y + x {\n}\n"),
        ],
        false,
    )
    .expect_err("composition cycle must fail");
    assert!(has_code(&cycle, "E-TYPE-COMPOSE-CYCLE"), "{cycle:?}");
    let message = cycle
        .iter()
        .find(|d| d.code == "E-TYPE-COMPOSE-CYCLE")
        .map(|d| d.message.clone())
        .unwrap();
    assert!(message.contains("->"), "{message}");

    let selfish = build_profile_from_sources(
        config("p"),
        &[("types/x.dall", "_type x + x {\n}\n")],
        false,
    )
    .expect_err("self composition must fail");
    assert!(has_code(&selfish, "E-TYPE-COMPOSE-CYCLE"), "{selfish:?}");
}

#[test]
fn imports_resolve_aliases_short_names_and_namespaces() {
    let with_alias = build_profile_from_sources(
        config("p"),
        &[(
            "types/doc.dall",
            "use _std::docs::fr as req\n\n_type doc {\n  child: req\n\n  _field link {\n    kind: ref\n    target: req\n  }\n}\n",
        )],
        true,
    )
    .unwrap();
    assert_eq!(
        with_alias.types["doc"].children,
        vec!["_std::docs::fr".to_string()]
    );
    assert_eq!(
        with_alias.types["doc"].fields["link"].targets,
        vec!["_std::docs::fr".to_string()]
    );

    let with_short_name = build_profile_from_sources(
        config("p"),
        &[(
            "types/doc.dall",
            "use _std::docs::fr\n\n_type doc {\n  child: fr\n}\n",
        )],
        true,
    )
    .unwrap();
    assert_eq!(
        with_short_name.types["doc"].children,
        vec!["_std::docs::fr".to_string()]
    );

    let with_namespace = build_profile_from_sources(
        config("p"),
        &[(
            "types/doc.dall",
            "use _std::docs\n\n_type doc {\n  child: ac\n  child: _std::docs::nfr\n}\n",
        )],
        true,
    )
    .unwrap();
    assert_eq!(
        with_namespace.types["doc"].children,
        vec!["_std::docs::ac".to_string(), "_std::docs::nfr".to_string()]
    );

    // Canonical names of user types never need an import.
    let user_types = build_profile_from_sources(
        config("p"),
        &[
            ("types/library.dall", "_type library::fr {\n}\n"),
            ("types/doc.dall", "_type doc {\n  child: library::fr\n}\n"),
        ],
        false,
    )
    .unwrap();
    assert_eq!(
        user_types.types["doc"].children,
        vec!["library::fr".to_string()]
    );
}

#[test]
fn import_errors_are_reported_with_specific_codes() {
    let unknown = build_profile_from_sources(
        config("p"),
        &[("types/doc.dall", "use _std::docs::nope\n\n_type doc {\n}\n")],
        true,
    )
    .expect_err("unknown import must fail");
    assert!(has_code(&unknown, "E-IMPORT-UNKNOWN"), "{unknown:?}");

    let required = build_profile_from_sources(
        config("p"),
        &[(
            "types/doc.dall",
            "_type doc {\n  child: _std::docs::ac\n}\n",
        )],
        true,
    )
    .expect_err("std type without import must fail");
    assert!(has_code(&required, "E-IMPORT-REQUIRED"), "{required:?}");

    let alias_conflict = build_profile_from_sources(
        config("p"),
        &[
            ("types/library.dall", "_type library::fr {\n}\n"),
            (
                "types/doc.dall",
                "use _std::docs::fr as x\nuse library::fr as x\n\n_type doc {\n}\n",
            ),
        ],
        true,
    )
    .expect_err("alias conflict must fail");
    assert!(
        has_code(&alias_conflict, "E-IMPORT-ALIAS-CONFLICT"),
        "{alias_conflict:?}"
    );

    let ambiguous = build_profile_from_sources(
        config("p"),
        &[
            ("types/library.dall", "_type library::fr {\n}\n"),
            (
                "types/doc.dall",
                "use _std::docs::fr\nuse library::fr\n\n_type doc {\n}\n",
            ),
        ],
        true,
    )
    .expect_err("ambiguous short name must fail");
    assert!(has_code(&ambiguous, "E-IMPORT-AMBIGUOUS"), "{ambiguous:?}");

    // Namespaces cannot be aliased.
    let namespace_alias = build_profile_from_sources(
        config("p"),
        &[(
            "types/doc.dall",
            "use _std::docs as std\n\n_type doc {\n}\n",
        )],
        true,
    )
    .expect_err("namespace alias must fail");
    assert!(
        has_code(&namespace_alias, "E-IMPORT-UNKNOWN"),
        "{namespace_alias:?}"
    );
}

#[test]
fn local_types_are_scoped_to_their_owner() {
    let source = "_type library::fr {\n  child: _std::docs::ac\n\n  _type local_ac {\n    _field statement {\n      kind: prose\n    }\n  }\n}\n";
    let profile = build_profile_from_sources(
        config("p"),
        &[("types/library.dall", "use _std::docs::ac\n\n_type library::fr {\n  child: _std::docs::ac\n\n  _type local_ac {\n    _field statement {\n      kind: prose\n    }\n  }\n}\n")],
        true,
    )
    .unwrap();
    let _ = source;

    let owner = &profile.types["library::fr"];
    assert!(owner
        .local_types
        .contains(&"library::fr::local_ac".to_string()));
    assert!(owner
        .children
        .contains(&"library::fr::local_ac".to_string()));
    let local = &profile.types["library::fr::local_ac"];
    assert_eq!(local.owner.as_deref(), Some("library::fr"));
    assert!(local.fields.contains_key("statement"));

    // A local type cannot be referenced from another type.
    let outside = build_profile_from_sources(
        config("p"),
        &[
            (
                "types/library.dall",
                "use _std::docs::ac\n\n_type library::fr {\n  child: _std::docs::ac\n\n  _type local_ac {\n    _field statement {\n      kind: prose\n    }\n  }\n}\n",
            ),
            (
                "types/other.dall",
                "_type other {\n  child: library::fr::local_ac\n}\n",
            ),
        ],
        true,
    )
    .expect_err("local type used outside its owner must fail");
    assert!(has_code(&outside, "E-LOCAL-TYPE-OUTSIDE"), "{outside:?}");

    // Nor composed from outside.
    let composed = build_profile_from_sources(
        config("p"),
        &[
            (
                "types/library.dall",
                "use _std::docs::ac\n\n_type library::fr {\n  child: _std::docs::ac\n\n  _type local_ac {\n    _field statement {\n      kind: prose\n    }\n  }\n}\n",
            ),
            ("types/other.dall", "_type other + library::fr::local_ac {\n}\n"),
        ],
        true,
    )
    .expect_err("local type composed from outside must fail");
    assert!(has_code(&composed, "E-LOCAL-TYPE-OUTSIDE"), "{composed:?}");

    // Nor asked for by the check of another type.
    let check = build_profile_from_sources(
        config("p"),
        &[
            (
                "types/library.dall",
                "_type library::fr {\n  _type local_ac {\n    _field statement {\n      kind: prose\n    }\n  }\n}\n",
            ),
            (
                "types/other.dall",
                "_type other {\n  child: \"*\"\n\n  _check has_ac {\n    strategy: child\n    child: library::fr::local_ac\n  }\n}\n",
            ),
        ],
        true,
    )
    .expect_err("check of a local type from outside must fail");
    assert!(has_code(&check, "E-LOCAL-TYPE-OUTSIDE"), "{check:?}");
}

#[test]
fn documents_use_canonical_names_and_local_types_stay_inside_their_owner() {
    let dir = TempDir::empty();
    dir.write("documentall.toml", "name = \"local\"\n");
    dir.write(
        "types/library.dall",
        "use _std::docs::ac\n\n_type library::fr {\n  child: _std::docs::ac\n\n  _type local_ac {\n    _field statement {\n      kind: prose\n    }\n  }\n}\n",
    );

    // Valid: a local type inside an instance of its owner.
    dir.write(
        "requirements/FR-1.dall",
        "library::fr FR-1 {\n  _nid: n_00000000000000000000000000000001\n  _hash: h1_00000000000000000000000000000000\n\n  library::fr::local_ac AC-1 {\n    _nid: n_00000000000000000000000000000002\n    _hash: h1_00000000000000000000000000000000\n    statement: \"Local criterion.\"\n  }\n}\n",
    );
    let project = load_project(dir.path()).expect("valid local usage loads");
    let child = project.find_node("AC-1").expect("local child exists");
    assert_eq!(child.kind, "library::fr::local_ac");
    let diagnostics = find_problems(&project);
    assert!(
        !has_code(&diagnostics, "E-LOCAL-TYPE-OUTSIDE") && !has_code(&diagnostics, "E-CHILD-TYPE"),
        "{diagnostics:?}"
    );

    // Invalid: a local type as the root of a document.
    let outside = TempDir::empty();
    outside.write("documentall.toml", "name = \"local\"\n");
    outside.write(
        "types/library.dall",
        "use _std::docs::ac\n\n_type library::fr {\n  child: _std::docs::ac\n\n  _type local_ac {\n    _field statement {\n      kind: prose\n    }\n  }\n}\n",
    );
    outside.write(
        "requirements/AC.dall",
        "library::fr::local_ac AC-1 {\n  _nid: n_00000000000000000000000000000003\n  _hash: h1_00000000000000000000000000000000\n  statement: \"Outside.\"\n}\n",
    );
    let problems = find_problems(&load_project(outside.path()).expect("it can be read"));
    assert!(has_code(&problems, "E-LOCAL-TYPE-OUTSIDE"), "{problems:?}");
}

#[test]
fn canonical_kind_participates_in_the_hash() {
    let short = parse_str(
        "a.dall",
        "use _std::docs::fr\n\nfr FR-1 {\n  title: \"T\"\n}\n",
    )
    .unwrap();
    let canonical = parse_str(
        "b.dall",
        "use _std::docs::fr\n\n_std::docs::fr FR-1 {\n  title: \"T\"\n}\n",
    )
    .unwrap();
    assert_eq!(short.kind, "fr");
    assert_eq!(canonical.kind, "_std::docs::fr");
    // The preimage uses the canonical kind, so a resolved node hashes
    // differently from its unresolved spelling.
    assert_ne!(node_hash(&short), node_hash(&canonical));

    let dir = TempDir::empty();
    dir.write("documentall.toml", "name = \"hash\"\n");
    let mut parsed = documentall::syntax::parse_file_str(
        "requirements/FR-1.dall",
        "use _std::docs::fr\n\nfr FR-1 {\n  title: \"T\"\n  status: draft\n  statement: \"S\"\n}\n",
    )
    .unwrap();
    set_nid(&mut parsed.root, "n_00000000000000000000000000000009");
    // The hash is materialized over the canonical kind after resolution.
    parsed.root.kind = "_std::docs::fr".to_string();
    materialize_hash(&mut parsed.root);
    let text = documentall::format::serialize_file(&parsed).unwrap();
    dir.write("requirements/FR-1.dall", &text);

    let project = load_project(dir.path()).expect("loads");
    let loaded = project.find_node("FR-1").expect("node exists");
    assert_eq!(loaded.kind, "_std::docs::fr");
    let diagnostics = find_problems(&project);
    assert!(
        !has_code(&diagnostics, "E-HASH-MISMATCH"),
        "{diagnostics:?}"
    );
}

#[test]
fn project_configuration_is_minimal_toml() {
    let parsed = parse_config("documentall.toml", "name = \"p\"\n").unwrap();
    assert_eq!(parsed.name, "p");
    assert_eq!(parsed.ack_limit, None);

    let with_ack = parse_config("documentall.toml", "name = \"p\"\nack_limit = 12\n").unwrap();
    assert_eq!(with_ack.ack_limit, Some(12));

    let with_start =
        parse_config("documentall.toml", "name = \"p\"\nstart = \"INDEX\"\n").unwrap();
    assert_eq!(with_start.start.as_deref(), Some("INDEX"));

    for (source, label) in [
        ("ack_limit = 3\n", "missing name"),
        ("name = \"p\"\nschema = 2\n", "schema key is not accepted"),
        ("name = \"p\"\nuse_std = true\n", "unknown key"),
        ("name = \"\"\n", "empty name"),
        ("name = \"p\"\nack_limit = 0\n", "invalid ack_limit"),
        ("name = \"p\"\nstart = \"\"\n", "empty start"),
        ("name = \n", "invalid toml"),
    ] {
        let errors = parse_config("documentall.toml", source).expect_err(label);
        assert!(
            has_code(&errors, "E-PROFILE-INVALID"),
            "{label}: {errors:?}"
        );
    }
}

#[test]
fn definitions_are_discovered_without_a_reserved_folder() {
    let dir = TempDir::empty();
    dir.write("documentall.toml", "name = \"scan\"\n");
    dir.write(
        "defs/anywhere.dall",
        "use _std::docs::ac\n\n_type scan::req {\n  child: _std::docs::ac\n\n  _field title {\n    kind: string\n    required: true\n  }\n}\n",
    );
    dir.write(
        "rules/base.dall",
        "_type scan::base {\n  _check covered {\n    strategy: incoming\n    severity: warning\n  }\n}\n",
    );
    dir.write(
        "docs/R-1.dall",
        "scan::req R-1 {\n  _nid: n_00000000000000000000000000000011\n  _hash: h1_00000000000000000000000000000000\n  title: \"A requirement\"\n}\n",
    );

    let project = load_project(dir.path()).expect("loads");
    assert!(project.profile.types.contains_key("scan::req"));
    assert!(project.profile.types["scan::base"].checks.contains_key("covered"));
    assert_eq!(project.files.len(), 1);
    assert_eq!(project.files[0].path, "docs/R-1.dall");
    assert_eq!(project.profile_files.len(), 2);
    assert_eq!(project.find_node("R-1").unwrap().kind, "scan::req");
}

#[test]
fn reserved_profile_kinds_inside_documents_are_rejected() {
    let dir = TempDir::empty();
    dir.write("documentall.toml", "name = \"reserved\"\n");
    dir.write(
        "docs/D.dall",
        "use _std::docs::fr\n\nfr D {\n  _nid: n_00000000000000000000000000000021\n  _hash: h1_00000000000000000000000000000000\n\n  _field bogus {\n    kind: string\n  }\n}\n",
    );
    let errors = load_project(dir.path()).expect_err("reserved kind in document must fail");
    assert!(has_code(&errors, "E-RESERVED-NAME"), "{errors:?}");
}

#[test]
fn schema_json_exposes_components_origins_children_and_local_types() {
    let profile = build_profile_from_sources(
        config("p"),
        &[
            (
                "types/base.dall",
                "_type base {\n  _field title {\n    kind: string\n  }\n}\n",
            ),
            (
                "types/composed.dall",
                "_type library::fr + base {\n  child: base\n\n  _field own {\n    kind: string\n  }\n\n  _type local {\n    _field statement {\n      kind: prose\n    }\n  }\n}\n",
            ),
        ],
        false,
    )
    .unwrap();
    let schema = profile_schema_json(&profile);
    let composed = &schema["types"]["library::fr"];
    assert_eq!(composed["components"][0], "base");
    assert_eq!(composed["fields"]["title"]["origin"], "base");
    assert_eq!(composed["fields"]["own"]["origin"], "library::fr");
    assert_eq!(composed["local_types"][0], "library::fr::local");
    let children: Vec<&str> = composed["children"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_str().unwrap())
        .collect();
    assert!(children.contains(&"base"));
    assert!(children.contains(&"library::fr::local"));
    let local = &schema["types"]["library::fr::local"];
    assert_eq!(local["owner"], "library::fr");
}

#[test]
fn reserved_names_are_rejected_in_profile_positions() {
    let cases = [
        // User types cannot live in the reserved `_std` namespace.
        ("_type _std::docs::fr {\n}\n", "E-RESERVED-NAME"),
        // Reserved field keys cannot be declared.
        (
            "_type a {\n  _field _ack {\n    kind: string\n  }\n}\n",
            "E-RESERVED-NAME",
        ),
    ];
    for (source, code) in cases {
        let errors = build_profile_from_sources(config("p"), &[("types/x.dall", source)], false)
            .expect_err(source);
        assert!(
            errors.iter().any(|d| d.code == code),
            "{source}: {:?}",
            codes(&errors)
        );
    }
}

#[test]
fn document_ids_and_roles_cannot_use_the_reserved_prefix() {
    let dir = TempDir::empty();
    dir.write("documentall.toml", "name = \"ids\"\n");
    dir.write(
        "docs/D.dall",
        "use _std::docs::fr\n\nfr _D {\n  title: \"x\"\n}\n",
    );
    let errors = load_project(dir.path()).expect_err("reserved id must fail");
    assert!(has_code(&errors, "E-RESERVED-NAME"), "{errors:?}");

    let dir = TempDir::empty();
    dir.write("documentall.toml", "name = \"roles\"\n");
    dir.write(
        "docs/D.dall",
        "use _std::docs::adr\nuse _std::docs::fr\n\nfr D {\n  _nid: n_00000000000000000000000000000031\n  _hash: h1_00000000000000000000000000000000\n  relates: @A as _role\n}\n",
    );
    let errors = load_project(dir.path()).expect_err("reserved role must fail");
    assert!(has_code(&errors, "E-RESERVED-NAME"), "{errors:?}");
}

#[test]
fn bare_values_never_contain_a_single_colon() {
    let node = parse_str("x.dall", "fr X {\n  url: \"https://example.com\"\n}\n").unwrap();
    assert!(matches!(node.fields[0].value, Value::String { .. }));
    let errors = parse_str("x.dall", "fr X {\n  url: https://example.com\n}\n")
        .expect_err("bare value with colon must fail");
    assert_eq!(errors[0].code, "E-SYNTAX");

    // Instance references stay unqualified.
    let errors = parse_str("x.dall", "fr X {\n  ref: @ns::id\n}\n").expect_err("qualified ref");
    assert_eq!(errors[0].code, "E-SYNTAX");
}

#[test]
fn stdlib_is_always_available_but_requires_imports() {
    let profile = build_profile_from_sources(config("p"), &[], true).unwrap();
    for name in [
        "_std::docs::fr",
        "_std::docs::ac",
        "_std::docs::class",
        "_std::docs::diagram",
        "_std::docs::source",
    ] {
        assert!(profile.types.contains_key(name), "missing {name}");
    }
    assert!(profile.types["_std::docs::fr"].checks.contains_key("approved_has_ac"));

    // Without imports a std type is unknown in a user file.
    let unknown = build_profile_from_sources(
        config("p"),
        &[("types/doc.dall", "_type doc {\n  child: fr\n}\n")],
        true,
    )
    .expect_err("bare std name without import must fail");
    assert!(has_code(&unknown, "E-PROFILE-INVALID"), "{unknown:?}");
}

#[test]
fn node_components_are_preserved_by_the_parser_and_serializer() {
    let source = "_type library::fr + library::auditable _std::docs::fr {\n  _field priority {\n    kind: enum\n    values: must\n    values: should\n  }\n}\n";
    let parsed = parse_str("t.dall", source).unwrap();
    assert_eq!(parsed.components.len(), 2);
    let text = documentall::format::serialize_document(&parsed).unwrap();
    let reparsed = parse_str("t.dall", &text).unwrap();
    assert_eq!(reparsed.components.len(), 2);
    assert_eq!(reparsed.children.len(), 1);
    assert_eq!(reparsed.children[0].id, "priority");
    let _: &Node = &reparsed;
}

const CHECKED: &str = "_type base {\n  _field status {\n    kind: enum\n    values: open\n    values: done\n  }\n\n  _check used {\n    strategy: incoming\n    when_field: status\n    when_value: done\n  }\n}\n";

#[test]
fn a_composed_type_keeps_the_checks_of_its_components() {
    let build = |types: &str| {
        build_profile_from_sources(config("p"), &[("types/base.dall", CHECKED), ("types/more.dall", types)], false)
    };
    // The same check that arrives by two ways is one.
    let profile = build("_type left + base {\n}\n\n_type right + base {\n}\n\n_type both + left + right {\n  _check titled {\n    strategy: field\n    field: status\n  }\n}\n").unwrap();
    let both = &profile.types["both"].checks;
    assert_eq!(both.keys().collect::<Vec<_>>(), ["titled", "used"]);
    assert_eq!((both["used"].origin.as_str(), both["titled"].origin.as_str()), ("base", "both"));

    let other = "  _check used {\n    strategy: incoming\n  }\n";
    for types in [
        format!("_type own + base {{\n{other}}}\n"),
        format!("_type other {{\n{other}}}\n\n_type both + base + other {{\n}}\n"),
    ] {
        let errors = build(&types).expect_err("two different checks with one name");
        assert!(has_code(&errors, "E-TYPE-COMPOSE-COLLISION"), "{errors:?}");
    }
}

fn built(types: &str) -> Result<documentall::domain::profile::Profile, Vec<documentall::domain::model::Diagnostic>> {
    build_profile_from_sources(config("p"), &[("types.dall", types)], true)
}

#[test]
fn a_check_is_possible_if_some_type_of_the_profile_can_meet_it() {
    let parts = "_type alpha {\n}\n\n_type beta {\n}\n";
    let parent = "\n_type parent {\n  child: alpha\n\n  _check has_beta {\n    strategy: child\n    child: beta\n  }\n}\n";
    let combined = "\n_type combined + alpha beta {\n}\n";
    assert!(built(&format!("{parts}{parent}")).is_err());
    built(&format!("{parts}{parent}{combined}")).unwrap();

    let asked = "_type base {\n}\n\n_type wanted {\n  _check used {\n    strategy: incoming\n    from: base\n    field: uses\n  }\n}\n";
    let user = "\n_type user + base {\n  _field uses {\n    kind: ref\n  }\n}\n";
    assert!(built(asked).is_err());
    built(&format!("{asked}{user}")).unwrap();
    // Another type with that field does not answer for it.
    assert!(built(&format!("{asked}{}", user.replace(" + base", ""))).is_err());
}

#[test]
fn a_type_only_offers_values_and_roles_that_can_be_written() {
    let with = |attribute: &str, value: &str| {
        let kind = if attribute == "values" { "enum" } else { "ref" };
        built(&format!("_type note {{\n  _field x {{\n    kind: {kind}\n    {attribute}: \"{value}\"\n  }}\n}}\n"))
    };
    for (attribute, value) in [("values", "in progress"), ("values", "a:b"), ("values", "sí"), ("role", "related to"), ("role", "_own"), ("role", "x.")] {
        let errors = with(attribute, value).unwrap_err();
        assert!(errors[0].message.contains(&format!("cannot be '{value}'")) && errors[0].span.is_some(), "{errors:?}");
    }
    for (attribute, value) in [("values", "in_progress"), ("values", "1.5+x"), ("role", "related-to")] {
        with(attribute, value).unwrap();
    }
}

#[test]
fn an_inherited_check_must_be_possible_in_the_type_that_inherits_it() {
    let base = "_type base {\n  child: base::part\n\n  _type part {\n  }\n\n  _check has_part {\n    strategy: child\n    child: base::part\n  }\n}\n";
    built(base).unwrap();
    let errors = built(&format!("{base}\n_type derived + base {{\n}}\n")).unwrap_err();
    assert_eq!(errors.len(), 1, "{errors:?}");
    assert!(errors[0].message.contains("derived") && errors[0].message.contains("part"), "{errors:?}");
    // One that accepts any child can only have the private one inside a base.
    let any = "\n_type derived + base {\n  child: \"*\"\n}\n";
    assert!(built(&format!("{base}{any}")).is_err());
    let inside = base.replacen("  child: base::part\n", "  child: base::part\n  child: derived\n", 1);
    built(&format!("{inside}{any}")).unwrap();
}

#[test]
fn a_check_only_waits_for_values_that_its_field_can_have() {
    let waits = |kind: &str, value: &str| {
        built(&format!("_type note {{\n  _field x {{\n    kind: {kind}\n  }}\n\n  _check used {{\n    strategy: incoming\n    when_field: x\n    when_value: \"{value}\"\n  }}\n}}\n"))
    };
    for (kind, value) in [("bool", "yes"), ("number", "many"), ("date", "2026-02-30"), ("scalar", "two words")] {
        let errors = waits(kind, value).unwrap_err();
        assert!(errors[0].message.contains(value), "{errors:?}");
    }
    for (kind, value) in [("bool", "true"), ("number", "1.5"), ("date", "2026-02-28"), ("scalar", "word"), ("string", "two words")] {
        waits(kind, value).unwrap();
    }
}

#[test]
fn a_folder_called_stdlib_is_like_any_other() {
    for file in ["types.dall", "stdlib/types.dall", "stdlib/modeling.dall"] {
        let build = |import: &str| {
            let source = format!("{import}_type own + _std::docs::term {{\n}}\n");
            build_profile_from_sources(config("p"), &[(file, &source)], true)
        };
        assert!(has_code(&build("").unwrap_err(), "E-IMPORT-REQUIRED"), "{file}");
        let profile = build("use _std::docs::term\n\n").unwrap();
        assert_eq!(profile.types["own"].file.as_deref(), Some(file));
    }
}
