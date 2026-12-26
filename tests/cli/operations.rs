//! `dall apply` on several documents at once, and what makes a change short.

use serde_json::{json, Value};

use crate::common::{exit_code, parse_json, project_dir, TempDir};
use crate::support::{run, write_doc, write_ops};

fn dall(project: &TempDir, args: &[&str]) -> Value {
    let mut args = args.to_vec();
    args.push("--json");
    parse_json(&run(project.path(), &args))
}

fn apply(project: &TempDir, ops: Value) -> Value {
    let ops = write_ops(project.path(), "ops.json", json!({ "ops": ops }));
    dall(project, &["apply", "--write", "--ops", ops.to_str().unwrap()])
}

fn applied(project: &TempDir, ops: Value) -> Value {
    let result = apply(project, ops);
    assert_eq!(result["ok"], true, "{result}");
    result
}

/// Code and message of why a batch is not written.
fn refused(project: &TempDir, ops: Value) -> (String, String) {
    let result = apply(project, ops);
    assert_eq!(result["ok"], false, "{result}");
    let text = |key: &str| result["diagnostics"][0][key].as_str().unwrap().to_string();
    (text("code"), text("message"))
}

/// Matched and changed documents of each operation with `where`.
fn reach(result: &Value) -> Vec<(u64, u64)> {
    let count = |entry: &Value, key: &str| entry[key].as_u64().unwrap();
    let entries = result["data"]["where"].as_array().unwrap();
    entries.iter().map(|entry| (count(entry, "matched"), count(entry, "changed"))).collect()
}

fn text(value: &str) -> Value {
    json!({"kind": "string", "value": value})
}

fn bare(value: &str) -> Value {
    json!({"kind": "bare", "value": value})
}

/// Goals with tasks: A and B in `now/`, and C in `later/`.
fn tasks() -> TempDir {
    let project = TempDir::empty();
    project.write("documentall.toml", "name = \"p\"\n");
    project.write(
        "types.dall",
        "_type goal {\n  child: task\n}\n\n_type task {\n  _field state {\n    kind: enum\n    values: open\n    values: done\n  }\n\n  _field owner {\n    kind: string\n  }\n\n  _field note {\n    kind: prose\n    many: true\n  }\n\n  _field needs {\n    kind: ref\n    many: true\n    target: task\n    target: idea\n    role: before\n    role: during\n  }\n}\n\n_type idea {\n  _field author {\n    kind: string\n  }\n\n  _field remark {\n    kind: prose\n    many: true\n  }\n\n  _field state {\n    kind: enum\n    values: open\n    values: done\n  }\n}\n",
    );
    write_doc(project.path(), "now/A.dall", "task A {\n  state: open\n  owner: \"Ana Ann\"\n  note: \"one one\"\n  note: \"two\"\n}\n");
    write_doc(project.path(), "now/B.dall", "task B {\n  state: open\n  needs: @A as before\n}\n");
    write_doc(project.path(), "later/C.dall", "task C {\n  state: done\n  owner: \"Leo\"\n  needs: @A as during\n  needs: @B as before\n}\n");
    project
}

fn field(project: &TempDir, id: &str, name: &str) -> Vec<Value> {
    let node = &dall(project, &["get", id])["data"]["node"];
    let fields = node["fields"].as_array().unwrap().iter();
    fields.filter(|field| field["field"] == name).map(|field| field["value"].clone()).collect()
}

#[test]
fn one_operation_reaches_all_the_documents_of_where() {
    let project = tasks();
    let result = applied(
        &project,
        json!([
            {"op": "set", "where": {"type": "task", "without": "owner"}, "field": "owner", "value": text("me")},
            {"op": "set", "where": {"type": "task"}, "field": "state", "value": bare("done")},
            {"op": "remove", "where": {"folder": "now"}, "field": "note"},
            {"op": "flag", "where": {"id": ["A", "c"]}, "flag": "suspicious"},
        ]),
    );
    assert_eq!(reach(&result), [(1, 1), (3, 2), (2, 1), (2, 2)], "{result}");
    assert_eq!(result["data"]["where"][1], json!({"operation": 2, "op": "set", "matched": 3, "changed": 2}));
    assert_eq!(field(&project, "B", "owner"), [text("me")]);
    assert_eq!(field(&project, "A", "owner"), [text("Ana Ann")]);
    assert_eq!(field(&project, "A", "note"), Vec::<Value>::new());

    // Nothing to change is an answer, and it is said.
    let ops = json!({"ops": [{"op": "set", "where": {"type": "task", "without": "owner"}, "field": "owner", "value": text("me")}]});
    let ops = write_ops(project.path(), "ops.json", ops);
    let output = run(project.path(), &["apply", "--write", "--ops", ops.to_str().unwrap()]);
    assert_eq!(exit_code(&output), 0);
    let output = String::from_utf8(output.stdout).unwrap();
    assert!(output.contains("operation 1 (set): 0 document(s) in 'where', 0 changed"), "{output}");
}

#[test]
fn each_operation_sees_what_the_earlier_ones_left() {
    let project = tasks();
    let result = applied(
        &project,
        json!([
            {"op": "create", "type": "task", "id": "D", "file": "D"},
            {"op": "set", "where": {"type": "task", "without": "state"}, "field": "state", "value": bare("open")},
            {"op": "delete", "where": {"folder": "later"}},
            {"op": "set", "where": {"type": "task"}, "field": "owner", "value": text("all")},
        ]),
    );
    assert_eq!(reach(&result), [(1, 1), (1, 1), (3, 3)], "{result}");
    assert_eq!((field(&project, "D", "state"), field(&project, "D", "owner")), (vec![bare("open")], vec![text("all")]));
}

#[test]
fn documents_moved_or_deleted_together_keep_their_order() {
    let project = tasks();
    applied(&project, json!([{"op": "create", "type": "goal", "id": "G", "file": "G"}, {"op": "move", "id": "C", "parent": "G"}]));
    applied(&project, json!([{"op": "move", "where": {"folder": "now"}, "parent": "G", "position": "start"}]));
    let children = dall(&project, &["search", "", "--parent", "G"])["data"]["results"].clone();
    let children: Vec<&str> = children.as_array().unwrap().iter().map(|hit| hit["id"].as_str().unwrap()).collect();
    assert_eq!(children, ["A", "B", "C"]);
    // What G holds goes with it, and is not deleted again.
    let result = applied(&project, json!([{"op": "delete", "where": {"id": "*"}}]));
    assert_eq!(reach(&result), [(4, 1)], "{result}");
}

#[test]
fn a_where_that_is_a_mistake_is_not_an_empty_one() {
    let project = tasks();
    let set = |filter: Value| json!([{"op": "set", "where": filter, "field": "owner", "value": text("me")}]);
    assert_eq!(refused(&project, set(json!({"type": "tsk"}))).0, "E-TYPE-UNKNOWN");
    assert_eq!(refused(&project, set(json!({"type": "task", "without": "ownr"}))).0, "E-FIELD-UNKNOWN");
    let wrong = json!([{"op": "remove", "where": {"type": "task"}, "field": "ownr"}]);
    assert_eq!(refused(&project, wrong).0, "E-FIELD-UNKNOWN");
    let (code, message) = refused(&project, set(json!({})));
    assert_eq!(code, "E-APPLY");
    assert!(message.contains("operation 1 (set): 'where' is empty"), "{message}");
}

#[test]
fn replace_changes_a_piece_of_a_text_or_a_whole_value() {
    let project = tasks();
    let replace = |field: &str, old: &str, new: &str| json!([{"op": "replace", "id": "A", "field": field, "old": old, "new": new}]);
    applied(&project, replace("owner", "Ana", "Eva"));
    assert_eq!(field(&project, "A", "owner"), [text("Eva Ann")]);
    applied(&project, replace("state", "open", "done"));
    let (_, message) = refused(&project, replace("state", "don", "ope"));
    assert!(message.contains("does not have 'don'"), "a value of an enum is changed whole: {message}");

    // Several times in one text: which one has to be said.
    let (_, message) = refused(&project, replace("note", "one", "1"));
    assert!(message.contains("2 times") && message.contains("\"all\": true"), "{message}");
    applied(&project, json!([{"op": "replace", "id": "A", "field": "note", "old": "one", "new": "1", "all": true}]));
    assert_eq!(field(&project, "A", "note"), [text("1 1"), text("two")]);

    // A reference keeps its role, and the documents without the text stay as they are.
    let ops = json!([{"op": "replace", "where": {"folder": "now"}, "field": "needs", "old": "A", "new": "C"}]);
    assert_eq!(reach(&applied(&project, ops)), [(2, 1)]);
    assert_eq!(field(&project, "B", "needs"), [json!({"kind": "ref", "id": "C", "role": "before"})]);
    for (ops, expected) in [
        (replace("note", "", "x"), "some text in 'old'"),
        (replace("needs", "A", "B"), "does not have the field 'needs'"),
        (replace("_nid", "n", "m"), "_nid"),
    ] {
        let (_, message) = refused(&project, ops);
        assert!(message.contains(expected), "{message}");
    }
}

#[test]
fn a_new_type_takes_the_fields_with_their_new_names() {
    let project = tasks();
    let nid = |id: &str| dall(&project, &["get", id])["data"]["node"]["nid"].clone();
    let known = nid("A");
    let retype = |id: &str, fields: Value| json!([{"op": "retype", "id": id, "type": "idea", "fields": fields}]);
    assert_eq!(refused(&project, retype("A", json!({"owner": "author"}))).0, "E-FIELD-UNKNOWN", "note has no place");
    applied(&project, retype("A", json!({"owner": "author", "note": "remark"})));
    assert_eq!(nid("A"), known, "it is the same document");
    assert_eq!(field(&project, "A", "author"), [text("Ana Ann")]);
    assert_eq!(field(&project, "A", "remark"), [text("one one"), text("two")]);

    for (fields, expected) in [
        (json!({"ownr": "author"}), "'ownr' does not exist in type 'task'"),
        (json!({"owner": "autor"}), "'autor' does not exist in type 'idea'"),
        (json!({"owner": "state", "needs": null}), "would have 2 values"),
        (json!({"_nid": null}), "_nid"),
    ] {
        let (_, message) = refused(&project, retype("C", fields));
        assert!(message.contains(expected), "{message}");
    }
    // Without a name the field goes away; a field that a document lacks is no problem.
    let ops = json!([{"op": "retype", "where": {"type": "task"}, "type": "idea", "fields": {"owner": "author", "needs": null}}]);
    assert_eq!(reach(&applied(&project, ops)), [(2, 2)]);
    assert_eq!(field(&project, "C", "author"), [text("Leo")]);
}

#[test]
fn a_document_is_created_with_several_values_of_a_field() {
    let project = tasks();
    let needs = json!([{"kind": "ref", "id": "A", "role": "before"}, {"kind": "ref", "id": "B", "role": "during"}]);
    let create = |fields: Value| json!([{"op": "create", "type": "task", "id": "D", "file": "D", "fields": fields}]);
    applied(&project, create(json!({"needs": needs, "owner": text("me")})));
    assert_eq!(json!(field(&project, "D", "needs")), needs);
    applied(&project, json!([{"op": "delete", "id": "D"}]));
    let twice = create(json!({"owner": [text("me"), text("you")]}));
    assert_eq!(refused(&project, twice).0, "E-FIELD-DUPLICATE");
}

#[test]
fn a_document_is_not_deleted_to_create_it_again() {
    let project = tasks();
    applied(&project, json!([{"op": "create", "type": "goal", "id": "G", "file": "G"}, {"op": "move", "id": "C", "parent": "G"}]));
    for deleted in ["G", "C"] {
        let ops = json!([{"op": "delete", "id": deleted}, {"op": "create", "type": "idea", "id": "C", "file": "C"}]);
        let (code, message) = refused(&project, ops);
        assert_eq!(code, "E-APPLY");
        assert!(message.contains("`retype`") && message.contains("`move`"), "{message}");
    }
}

/// What is read can be written as it is.
#[test]
fn every_value_that_export_gives_can_be_written_back() {
    for example in ["demo", "library"] {
        let project = TempDir::copy_of(example);
        let output = run(&project_dir(example), &["export"]);
        let records = String::from_utf8(output.stdout).unwrap();
        let mut ops = Vec::new();
        for record in records.lines().map(|line| serde_json::from_str::<Value>(line).unwrap()) {
            let fields = record["fields"].as_array().into_iter().flatten();
            for field in fields.filter(|_| record["record"] == "node") {
                if field["field"].as_str().unwrap().starts_with('_') && field["field"] != "_test" {
                    continue;
                }
                // Taken out and put in again, all of them in their order.
                for op in ["remove", "add"] {
                    ops.push(json!({"op": op, "id": record["id"], "field": field["field"], "value": field["value"]}));
                }
            }
        }
        assert!(ops.len() > 50, "{example} has fields");
        applied(&project, json!(ops));
        let hashes = |root: &std::path::Path| {
            let output = String::from_utf8(run(root, &["export"]).stdout).unwrap();
            let nodes = output.lines().map(|line| serde_json::from_str::<Value>(line).unwrap());
            nodes.filter(|node| node["record"] == "node").map(|node| (node["id"].clone(), node["nid"].clone(), node["hash"].clone())).collect::<Vec<_>>()
        };
        assert_eq!(hashes(project.path()), hashes(&project_dir(example)), "{example}");
    }
}
