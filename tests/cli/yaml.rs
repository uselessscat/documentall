use std::fs;

use serde_json::{json, Value};

use crate::common::{dall, dall_ok, exit_code, parse_json, write_doc, TempDir};

fn apply(project: &TempDir, ops: Value) {
    project.write("ops.json", &json!({ "ops": ops }).to_string());
    dall_ok(project.path(), &["apply", "--write", "--ops", "ops.json"]);
}

/// The message of the first diagnostic of a batch that cannot be applied.
fn rejected(project: &TempDir, ops: Value) -> String {
    project.write("ops.json", &json!({ "ops": ops }).to_string());
    let result = dall(
        project.path(),
        &["apply", "--write", "--ops", "ops.json", "--json"],
    );
    let json = parse_json(&result);
    assert_eq!(exit_code(&result), 1, "{json}");
    json["diagnostics"][0]["message"]
        .as_str()
        .unwrap()
        .to_owned()
}

fn node(project: &TempDir, id: &str) -> Value {
    let result = dall(project.path(), &["get", id, "--json"]);
    let json = parse_json(&result);
    assert_eq!(exit_code(&result), 0, "{json}");
    json["data"]["node"].clone()
}

#[test]
fn yaml_external_slots_resolve_across_formats_and_round_trip() {
    let p = TempDir::empty();
    p.write("documentall.toml", "name = \"p\"\nformat = \"yaml\"\n");
    p.write("types.dall", "_type note {\n  child: note\n}\n");
    write_doc(&p, "B.dall", "note B {}\n");
    apply(
        &p,
        json!([
            {"op":"create","type":"note","id":"A","file":"A","children":["B"]},
            {"op":"create","type":"note","id":"C","parent":"A"},
            {"op":"move","id":"C","file":"B.dall","external":true}
        ]),
    );
    assert_eq!(node(&p, "A")["children"], json!(["B", "C"]));
    assert_eq!(node(&p, "C")["parent"], "A");
    let original = p.read("A.dall.yml");
    assert!(original.contains("- _child: B"), "{original}");
    dall_ok(p.path(), &["fmt", "--write"]);
    assert_eq!(p.read("A.dall.yml"), original);
    p.write("A.dall.yml", &original.replace("_child: B", "_child: NO"));
    let answer = parse_json(&dall(p.path(), &["check", "--json"]));
    assert_eq!(answer["diagnostics"][0]["code"], "E-CHILD-NOT-FOUND");
}

#[test]
fn relative_paths_reuse_existing_yaml_documents_in_a_mixed_project() {
    let p = TempDir::empty();
    p.write("documentall.toml", "name = \"p\"\nformat = \"yaml\"\n");
    p.write("types.dall", "_type note {\n  child: note\n}\n");
    apply(&p, json!([{"op":"create","type":"note","id":"Y","file":"sub/Y"}]));
    p.write("documentall.toml", "name = \"p\"\n");
    write_doc(&p, "P.dall", "note P {\n  note C {}\n}\n");
    apply(&p, json!([
        {"op":"move","id":"C","file":"./sub/Y.dall.yml","external":true},
        {"op":"create","type":"note","id":"Z","file":"./sub/Y"},
    ]));
    assert_eq!(node(&p, "C")["parent"], "P");
    for id in ["C", "Y", "Z"] {
        assert_eq!(node(&p, id)["file"], "sub/Y.dall.yml");
    }
    assert!(!p.path().join("sub/Y.dall").exists());
}

#[test]
fn project_format_selects_the_suffix_of_new_documents() {
    let project = TempDir::empty();
    project.write("types.dall", "_type note {}\n");
    project.write("documentall.toml", "name = \"p\"\n");
    apply(
        &project,
        json!([
            {"op": "create", "type": "note", "id": "A", "file": "notes/A"},
            {"op": "create", "type": "note", "id": "B", "file": "notes/B-1.2"}
        ]),
    );
    assert!(project.read("notes/A.dall").starts_with("note A {"));
    assert!(project.read("notes/B-1.2.dall").starts_with("note B {"));
    project.write("ci.yml", "intentionally invalid { yaml: [");
    project.write(".hidden/example.dall.yml", "not a document");
    project.write("documentall.toml", "name = \"p\"\nformat = \"yaml\"\n");
    apply(
        &project,
        json!([
            {"op": "create", "type": "note", "id": "C", "file": "notes/C"},
            {"op": "create", "type": "note", "id": "D", "file": "notes/D-1.2"},
            {"op": "create", "type": "note", "id": "E", "file": "notes/E.dall.yml"}
        ]),
    );
    assert!(project.read("notes/C.dall.yml").starts_with("documents:"));
    assert!(project.read("notes/D-1.2.dall.yml").starts_with("documents:"));
    assert!(project.read("notes/E.dall.yml").starts_with("documents:"));
    for file in ["F.dall", "F.yml", "F.yaml", "F.dall.yaml", "F.DALL"] {
        let message = rejected(
            &project,
            json!([{"op": "create", "type": "note", "id": "F", "file": file}]),
        );
        assert!(message.contains("leave the extension out"), "{message}");
    }
    dall_ok(project.path(), &["check", "--strict"]);
    for format in ["yaml-unknown", "YAML"] {
        project.write(
            "documentall.toml",
            &format!("name = \"p\"\nformat = \"{format}\"\n"),
        );
        let result = dall(project.path(), &["check", "--json"]);
        let json = parse_json(&result);
        assert_eq!(exit_code(&result), 1, "{json}");
        assert_eq!(
            json["diagnostics"][0]["code"], "E-PROFILE-INVALID",
            "{json}"
        );
    }
}

#[test]
fn yaml_reads_file_local_imports_and_resolves_references_across_formats() {
    let project = TempDir::empty();
    project.write("documentall.toml", "name = \"p\"\nformat = \"yaml\"\n");
    write_doc(
        &project,
        "A.dall",
        r#"use _std::docs::fr

_std::docs::fr A {
  title: "A"
  status: draft
  statement: "A"
}
"#,
    );
    apply(
        &project,
        json!([
            {"op": "create", "type": "_std::docs::fr", "id": "B", "file": "B", "fields": {
                "title": {"kind": "string", "value": "B"},
                "status": {"kind": "bare", "value": "draft"},
                "statement": {"kind": "prose", "value": "See @A."}
            }},
            {"op": "add", "id": "B", "field": "relates", "value": {"kind": "ref", "id": "A", "role": "depends_on"}},
            {"op": "add", "id": "A", "field": "relates", "value": {"kind": "ref", "id": "B", "role": "relates_to"}},
            {"op": "create", "type": "_std::docs::ac", "id": "C1", "parent": "B", "fields": {
                "statement": {"kind": "prose", "value": "First"}
            }},
            {"op": "create", "type": "_std::docs::ac", "id": "C2", "parent": "B", "fields": {
                "statement": {"kind": "prose", "value": "Second"}
            }}
        ]),
    );
    let yaml = project.read("B.dall.yml");
    project.write(
        "B.dall.yml",
        &yaml
            .replace(
                "  - _std::docs::fr\n",
                "  - _std::docs::fr as requirement\n",
            )
            .replace("type: _std::docs::fr", "type: requirement"),
    );
    assert_eq!(node(&project, "B")["type"], "_std::docs::fr");
    assert!(dall_ok(project.path(), &["refs", "B"]).contains("depends_on"));
    assert!(dall_ok(project.path(), &["refs", "A"]).contains("relates_to"));
    let yaml_nid = node(&project, "B")["nid"].clone();
    let child_nid = node(&project, "C1")["nid"].clone();
    apply(
        &project,
        json!([
            {"op": "rename", "id": "A", "new_id": "A2"},
            {"op": "move", "id": "C1", "parent": "A2"}
        ]),
    );
    let yaml = project.read("B.dall.yml");
    assert!(yaml.contains("See @A2."));
    assert!(yaml.contains("{ref: A2, role: depends_on}"));
    assert!(yaml.contains("id: C2"));
    assert_eq!(node(&project, "B")["nid"], yaml_nid);
    let child = node(&project, "C1");
    assert_eq!(child["nid"], child_nid);
    assert_eq!(child["file"], "A.dall");
    assert!(project.read("A.dall").contains("A2 {"));
}

#[test]
fn yaml_errors_report_original_source_locations() {
    let project = TempDir::empty();
    project.write("documentall.toml", "name = \"p\"\n");
    project.write("types.dall", "_type note {}\n");
    write_doc(&project, "good.dall", "note Good {}\n");
    for (yaml, message, line, column) in [
        ("documents: [", "", 2, 1),
        (
            "documents: [{type: \"café\", type: note, id: A}]",
            "duplicate mapping key",
            1,
            28,
        ),
        (
            "documents:\n  - id: A\n    type: _type",
            "profile definitions",
            3,
            11,
        ),
        (
            "documents:\n  - id: A\n    type: note\n    other: 1",
            "unknown key",
            4,
            5,
        ),
        (
            "documents: []\n---\ndocuments: []",
            "one YAML document",
            2,
            1,
        ),
        ("documents:\n  - &node {id: A, type: note}", "anchors", 2, 5),
    ] {
        // Both UTF-8 and CRLF must be reflected in byte spans.
        let yaml = format!("{yaml}\n").replace('\n', "\r\n");
        project.write("bad.dall.yml", &yaml);
        let result = dall(project.path(), &["check", "--json"]);
        let json = parse_json(&result);
        assert_eq!(exit_code(&result), 1, "{json}");
        let diagnostic = &json["diagnostics"][0];
        assert_eq!(diagnostic["file"], "bad.dall.yml", "{json}");
        assert_eq!(diagnostic["code"], "E-SYNTAX", "{json}");
        assert!(
            diagnostic["message"].as_str().unwrap().contains(message),
            "{json}"
        );
        assert_eq!(diagnostic["line"], line, "{json}");
        assert_eq!(diagnostic["column"], column, "{json}");
        let start = diagnostic["span"]["start"].as_u64().unwrap() as usize;
        assert!(yaml.is_char_boundary(start), "{json}");
    }
    let result = dall(project.path(), &["get", "Good", "--json"]);
    assert_eq!(exit_code(&result), 1);
    assert!(parse_json(&result)["data"].is_null());
}

#[test]
fn yaml_formatting_and_edits_preserve_document_identity_and_values() {
    let project = TempDir::empty();
    project.write("documentall.toml", "name = \"p\"\n");
    project.write("types.dall", "_type note {\n  _field texts {\n    kind: prose\n    many: true\n  }\n  _field tokens {\n    kind: scalar\n    many: true\n  }\n}\n");
    write_doc(&project, "A.dall", "note A {\n  texts: ```\n  leading indent\n\n```\n  texts: ```\n\n```\n  tokens: 001\n  tokens: false\n}\n");
    let hash = node(&project, "A")["subtree_hash"].clone();
    dall_ok(
        project.path(),
        &["review", "ack", "--write", "A", "--at", hash.as_str().unwrap()],
    );
    let original = node(&project, "A");
    let source = project.read("A.dall");
    let reserved = |name: &str| {
        let prefix = format!("  {name}: ");
        source
            .lines()
            .find_map(|line| line.strip_prefix(&prefix))
            .unwrap()
    };
    project.write("A.dall.yml", &format!(
        "documents:\n- type: note\n  id: A\n  fields:\n    tokens: [001, false]\n    texts:\n      - |2+\n          leading indent\n\n      - |2+\n\n    _nid: {}\n    _hash: {}\n    _ack: {}\n",
        reserved("_nid"), reserved("_hash"), reserved("_ack"),
    ));
    fs::remove_file(project.path().join("A.dall")).unwrap();
    let yaml = node(&project, "A");
    for key in ["nid", "hash", "subtree_hash", "ack", "ack_status"] {
        assert_eq!(yaml[key], original[key], "{key}: {yaml}");
    }
    let values = |source: &Value| {
        let mut values = source["fields"]
            .as_array()
            .unwrap()
            .iter()
            .map(|field| (&field["field"], &field["value"]))
            .filter(|(key, _)| matches!(key.as_str(), Some("texts" | "tokens")))
            .map(|(key, value)| (key.as_str().unwrap().to_owned(), value.clone()))
            .collect::<Vec<_>>();
        values.sort_by(|a, b| a.0.cmp(&b.0));
        values
    };
    let before_format = values(&yaml);
    dall_ok(project.path(), &["fmt", "--write"]);
    dall_ok(project.path(), &["fmt"]);
    assert_eq!(values(&node(&project, "A")), before_format);
    apply(
        &project,
        json!([{"op": "add", "id": "A", "field": "texts", "value": {"kind": "prose", "value": "new text"}}]),
    );
    let yaml = project.read("A.dall.yml");
    assert!(yaml.contains("new text"));
    assert!(yaml.contains("- 001"));
    assert_eq!(node(&project, "A")["nid"], original["nid"]);
    let after_edit = node(&project, "A");
    let hash = after_edit["subtree_hash"].as_str().unwrap();
    dall_ok(project.path(), &["review", "ack", "--write", "A", "--at", hash]);
    assert!(project.read("A.dall.yml").contains("_ack: h2_"));
    dall_ok(project.path(), &["check", "--strict"]);
    assert!(!project.path().join("A.dall").exists());
    let result = dall(
        project.path(),
        &["export", "--out", "A.dall.yml"],
    );
    assert_ne!(exit_code(&result), 0);
    assert!(project.read("A.dall.yml").contains("documents:"));
}

#[test]
fn yaml_prose_without_a_final_newline_is_the_same_prose() {
    let project = TempDir::empty();
    project.write("documentall.toml", "name = \"p\"\n");
    project.write(
        "types.dall",
        "_type note {\n  _field texts {\n    kind: prose\n    many: true\n  }\n}\n",
    );
    write_doc(
        &project,
        "A.dall",
        "note A {\n  texts: ```\nhello\n```\n  texts: ```\nbye\n```\n}\n",
    );
    let original = node(&project, "A");
    let yaml = format!(
        "documents:\n- type: note\n  id: A\n  fields:\n    _nid: {}\n    _hash: {}\n    texts:\n      - |-\n        hello\n      - >-\n        bye\n",
        original["nid"].as_str().unwrap(),
        original["hash"].as_str().unwrap(),
    );
    fs::remove_file(project.path().join("A.dall")).unwrap();
    project.write("A.dall.yml", &yaml);
    assert_eq!(node(&project, "A")["subtree_hash"], original["subtree_hash"]);
    apply(
        &project,
        json!([{"op": "remove", "id": "A", "field": "texts", "value": {"kind": "prose", "value": "hello"}}]),
    );
    let yaml = project.read("A.dall.yml");
    assert!(!yaml.contains("hello"), "{yaml}");
    assert!(yaml.contains("texts: |2+\n        bye\n"), "{yaml}");
}

#[test]
fn yaml_quotes_a_dash_id_and_names_the_values_it_cannot_hold() {
    let project = TempDir::empty();
    project.write("documentall.toml", "name = \"p\"\nformat = \"yaml\"\n");
    project.write(
        "types.dall",
        "_type note {\n  _field text {\n    kind: prose\n  }\n  _field token {\n    kind: scalar\n  }\n  _field link {\n    kind: ref\n    target: note\n    role: \"-\"\n  }\n}\n",
    );
    apply(
        &project,
        json!([
            {"op": "create", "type": "note", "id": "-", "file": "dash"},
            {"op": "create", "type": "note", "id": "A", "file": "A", "fields": {
                "link": {"kind": "ref", "id": "-", "role": "-"}
            }}
        ]),
    );
    assert_eq!(node(&project, "-")["file"], "dash.dall.yml");
    assert!(project
        .read("A.dall.yml")
        .contains("link: {ref: \"-\", role: \"-\"}"));
    for (field, value, expected) in [
        ("token", json!({"kind": "bare", "value": "-"}), "bare value '-'"),
        ("text", json!({"kind": "prose", "value": "a\u{feff}b"}), "U+FEFF"),
        ("text", json!({"kind": "prose", "value": "a\0b"}), "U+0000"),
    ] {
        let message = rejected(
            &project,
            json!([{"op": "set", "id": "A", "field": field, "value": value}]),
        );
        assert!(message.contains(expected), "{message}");
        assert!(message.contains(&format!("Field '{field}' of 'A'")), "{message}");
    }
}
