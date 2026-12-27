//! `dall apply` on several documents at once, and what makes a change short.

use documentall::model::Diagnostic;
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
    let wrong = apply(&project, json!([{"op": "remove", "where": {"type": "task"}, "field": "ownr"}]));
    assert_eq!(wrong["ok"], false);
    let diagnostic = &wrong["diagnostics"][0];
    assert_eq!(diagnostic["code"], "E-FIELD-UNKNOWN");
    assert_eq!(diagnostic["operation"], json!({"index":1,"name":"remove","where":{"type":["task"]}}));
    let typed: Diagnostic = serde_json::from_value(diagnostic.clone()).unwrap();
    assert_eq!(serde_json::to_value(typed).unwrap(), *diagnostic);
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
    let partial = applied(&project, retype("A", json!({"owner": "author"})));
    assert_eq!(partial["diagnostics"][0]["code"], "W-TYPE-STALE");
    assert_eq!(partial["data"]["to_migrate"][0]["code"], "E-FIELD-UNKNOWN");
    applied(&project, retype("A", json!({"note": "remark"})));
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
fn mixed_children_keep_their_order_identity_and_reviews_across_files() {
    let p = tasks();
    let node = |id: &str| dall(&p, &["get", id])["data"]["node"].clone();
    let b = node("B");
    applied(
        &p,
        json!([
            {"op":"create","type":"goal","id":"G","file":"G","children":["B","A"]},
            {"op":"create","type":"task","id":"X","parent":"G","position":"start"},
            {"op":"create","type":"task","id":"Y","parent":"G","after":"B"},
            {"op":"set","where":{"parent":"G","folder":"now"},"field":"owner","value":text("Sue")}
        ]),
    );
    assert_eq!(node("G")["children"], json!(["X", "B", "Y", "A"]));
    assert_eq!(node("B")["file"], "now/B.dall");
    assert_eq!(node("B")["nid"], b["nid"]);
    assert_eq!(node("B")["parent"], "G");
    assert_eq!(field(&p, "B", "owner"), [text("Sue")]);
    assert!(field(&p, "Y", "owner").is_empty());
    assert_eq!(dall(&p, &["check"])["data"]["nodes"], 6);
    let hash = node("G")["subtree_hash"].clone();
    let ack = dall(&p, &["review", "ack", "G", "--at", hash.as_str().unwrap(), "--write"]);
    assert_eq!(ack["ok"], true, "{ack}");
    applied(
        &p,
        json!([
            {"op":"move","id":"X","file":"now/A","external":true},
            {"op":"move","id":"B","file":"now/A","external":true},
            {"op":"move","id":"A","parent":"G"}
        ]),
    );
    assert_eq!(node("G")["subtree_hash"], hash);
    assert_eq!(node("G")["ack_status"], "ok");
    assert!(!p.path().join("now/B.dall").exists());
    assert_eq!(node("X")["external"], true);
    assert_eq!(node("Y")["external"], false);
    let text = p.read("G.dall");
    assert!(text.contains("_child: @X\n  _child: @B"), "{text}");
    assert!(!text.contains("task X {"));
    assert_eq!(dall(&p, &["fmt", "G.dall", "now"])["data"]["changed_files"], json!([]));
    let rows = dall(&p, &["export", "--parent", "G", "--select", "id,file,parent"]);
    assert_eq!(rows["data"]["records"].as_array().unwrap().len(), 4);
    assert_eq!(rows["data"]["records"][1], json!({"id":"B","file":"now/A.dall","parent":"G"}));
    applied(&p, json!([{"op":"rename","id":"B","new_id":"BB"}]));
    assert!(p.read("G.dall").contains("_child: @BB"));
    assert_eq!(node("BB")["nid"], b["nid"]);
    assert_eq!(node("G")["ack_status"], "ok");
    applied(&p, json!([{"op":"move","id":"BB","parent":"G","position":"start","external":true}]));
    assert_eq!(node("G")["ack_status"], "stale");
    assert_eq!(node("G")["children"], json!(["BB", "X", "Y", "A"]));
    let current = node("G")["subtree_hash"].clone();
    write_ops(p.path(), "ops.json", json!({"ops":[{"op":"move","id":"Y","file":"G","external":true}]}));
    let summary = dall(&p, &["apply", "--summary", "--ops", "ops.json", "--write"]);
    assert_eq!(summary["data"]["changed_nodes"], 1, "{summary}");
    assert_eq!(node("G")["subtree_hash"], current);
    assert_eq!(node("Y")["external"], true);
    assert_eq!(node("Y")["file"], "G.dall");
}

#[test]
fn ownership_cascade_and_path_reuse_are_atomic() {
    let p = tasks();
    applied(
        &p,
        json!([
            {"op":"create","id":"G","type":"goal","file":"root","children":["A","B"]},
            {"op":"create","id":"D","type":"task","file":"now/B"}
        ]),
    );
    let original = dall(&p, &["check"])["revision"].clone();
    for (op, code) in [
        (json!({"op":"create","id":"H","type":"goal","file":"root","children":["A"]}), "E-CHILD-PARENT"),
        (json!({"op":"create","id":"H","type":"goal","file":"root","children":["C","C"]}), "E-CHILD-PARENT"),
        (json!({"op":"create","id":"H","type":"goal","parent":"B","children":["G"]}), "E-CHILD-CYCLE"),
        (json!({"op":"move","id":"G","parent":"B","external":true}), "E-APPLY"),
        (json!({"op":"delete","id":"G"}), "E-REF-NOT-FOUND"),
        (json!({"op":"set","id":"G","field":"_child","value":text("C")}), "E-RESERVED-FIELD"),
    ] {
        let rejected = apply(&p, json!([op]));
        assert_eq!(rejected["ok"], false, "{op}");
        let error = &rejected["diagnostics"][0];
        assert_eq!(error["code"], code, "{op}");
        assert_eq!(error["operation"]["index"], 1, "{error}");
        assert_eq!(error["operation"]["id"], op["id"]);
        assert_eq!(dall(&p, &["check"])["revision"], original);
    }
    applied(
        &p,
        json!([
            {"op":"move","id":"C","file":"now/B"},
            {"op":"create","id":"NEW","type":"goal","file":"later/C"},
            {"op":"move","id":"C","parent":"G","external":true},
            {"op":"delete","id":"G"},
            {"op":"move","id":"D","file":"root"}
        ]),
    );
    assert!(p.read("root.dall").contains("task D"));
    assert!(p.read("later/C.dall").contains("goal NEW"));
    assert!(!p.path().join("now/A.dall").exists());
    assert!(!p.path().join("now/B.dall").exists());
    assert_eq!(dall(&p, &["check"])["data"]["nodes"], 2);
}

#[test]
fn only_structural_incompatibilities_can_wait_for_migration() {
    let p = tasks();
    let moving = json!({"op":"move","id":"B","parent":"A","external":true});
    let invalid = json!({"op":"set","id":"B","field":"state","value":bare("wrong")});
    let bad = apply(&p, json!([moving, invalid]));
    assert_eq!(bad["ok"], false);
    assert_eq!(bad["diagnostics"][0]["code"], "E-ENUM");
    assert_eq!(bad["diagnostics"][0]["operation"]["index"], 2);
    assert_eq!(refused(&p, json!([moving, {"op":"create","id":"X","parent":"A","type":"task"}])).0, "E-CHILD-TYPE");
    assert_eq!(
        refused(&p, json!([{"op":"create","type":"idea","id":"X","file":"X","children":["A"]}])).0,
        "E-CHILD-TYPE"
    );
    assert_eq!(refused(&p, json!([{"op":"retype","id":"B","type":"idea"},invalid])).0, "E-ENUM");
    let renamed_field = apply(
        &p,
        json!([
            {"op":"set","id":"B","field":"owner","value":text("wrong")},
            {"op":"retype","id":"B","type":"idea","fields":{"owner":"state","state":null}}
        ]),
    );
    assert_eq!(renamed_field["ok"], false);
    assert_eq!(renamed_field["diagnostics"][0]["operation"]["index"], 1);
    assert_eq!(
        refused(
            &p,
            json!([
                {"op":"move","id":"B","file":"moved"},
                {"op":"create","type":"idea","id":"X","file":"X","children":["B"]}
            ])
        )
        .0,
        "E-CHILD-TYPE"
    );
    assert_eq!(
        refused(
            &p,
            json!([
                {"op":"retype","id":"C","type":"idea"},
                {"op":"delete","id":"B"}
            ])
        )
        .0,
        "E-REF-NOT-FOUND"
    );
    write_ops(p.path(), "ops.json", json!({"ops":[moving]}));
    assert_eq!(dall(&p, &["apply", "--summary", "--strict", "--write", "--ops", "ops.json"])["ok"], false);
    assert!(dall(&p, &["get", "B"])["data"]["node"]["parent"].is_null());
    let moved = applied(&p, json!([moving]));
    let diagnostic = &moved["diagnostics"][0];
    assert_eq!(diagnostic["code"], "W-TYPE-STALE", "{moved}");
    assert_eq!(diagnostic["details"]["parent"], "A");
    assert_eq!(diagnostic["details"]["code"], "E-CHILD-TYPE");
    assert_eq!(dall(&p, &["check"])["data"]["by_code"]["W-TYPE-STALE"], 1);
    applied(&p, json!([{"op":"move","id":"B","file":"now/B"}]));
    assert!(dall(&p, &["check"])["data"]["by_code"]["W-TYPE-STALE"].is_null());

    // Deleting a source can uncover an unmet check. It cannot excuse
    // removing the other source's reference by hand in the same batch.
    p.write("owners.dall", "_type person {\n  _check busy {\n    strategy: incoming\n    from: job\n    field: owner\n  }\n}\n\n_type job {\n  _field owner {\n    kind: ref\n    target: person\n  }\n}\n");
    applied(
        &p,
        json!([
            {"op":"create","id":"P","type":"person","file":"P"},
            {"op":"create","id":"J","type":"job","file":"J","fields":{"owner":{"kind":"ref","id":"P"}}},
            {"op":"create","id":"K","type":"job","file":"K","fields":{"owner":{"kind":"ref","id":"P"}}}
        ]),
    );
    let delete = json!({"op":"delete","id":"J"});
    assert_eq!(refused(&p, json!([delete,{"op":"remove","id":"K","field":"owner"}])).0, "E-CHECK-INCOMING");
    let result = applied(&p, json!([delete,{"op":"delete","id":"K"}]));
    assert_eq!(result["data"]["to_migrate"][0]["code"], "E-CHECK-INCOMING");
    assert_eq!(dall(&p, &["check"])["data"]["by_code"]["E-CHECK-INCOMING"], 1);
}

#[test]
fn retype_can_defer_reference_type_and_role_migrations() {
    let p = TempDir::empty();
    p.write("documentall.toml", "name = \"p\"\n");
    p.write("types.dall", r#"
_type target {}
_type other {}
_type original {
  _field link {
    kind: ref
    many: true
    target: target
    role: before
  }
  _field single {
    kind: ref
    target: target
    role: before
  }
}
_type new_target {
  _field link {
    kind: ref
    many: true
    target: other
    role: before
  }
  _field single {
    kind: ref
    target: other
    role: before
  }
}
_type new_role {
  _field link {
    kind: ref
    many: true
    target: target
    role: after
  }
  _field single {
    kind: ref
    target: target
    role: after
  }
}
_type no_role {
  _field link {
    kind: ref
    many: true
    target: target
  }
  _field single {
    kind: ref
    target: target
  }
}
"#);
    write_doc(p.path(), "A.dall", "target A {}\n");
    write_doc(p.path(), "B.dall", "target B {}\n");
    write_doc(p.path(), "S.dall", "original S {\n  link: @A as before\n  link: @B as before\n  single: @A as before\n}\n");
    let a = json!({"kind":"ref","id":"A","role":"before"});
    let b = json!({"kind":"ref","id":"B","role":"before"});
    for (kind, code) in [("new_target", "E-REF-TYPE"), ("new_role", "E-ROLE"), ("no_role", "E-ROLE-NOT-ALLOWED")] {
        let retype = json!({"op":"retype","id":"S","type":kind});
        for edit in [
            json!({"op":"set","id":"S","field":"single","value":b}),
            json!({"op":"remove","id":"S","field":"link","value":a}),
        ] {
            assert_eq!(refused(&p, json!([retype, edit])).0, code);
        }
        write_ops(p.path(), "ops.json", json!({"ops":[retype]}));
        let preview = dall(&p, &["apply", "--ops", "ops.json"]);
        assert_eq!(preview["ok"], true, "{preview}");
        assert_eq!(preview["diagnostics"][0]["code"], "W-TYPE-STALE");
        assert_eq!(preview["diagnostics"][0]["details"]["code"], code);
        assert_eq!(preview["data"]["to_migrate"][0]["code"], code);
    }

    let retype = json!({"op":"retype","id":"A","type":"other"});
    assert_eq!(
        refused(&p, json!([retype, {"op":"set","id":"S","field":"single","value":a}])).0,
        "E-REF-TYPE",
    );
    let saved = applied(&p, json!([retype]));
    assert_eq!(saved["data"]["to_migrate"][0]["nodes"], json!(["S"]));
    assert_eq!(saved["diagnostics"][0]["details"]["target"], "A");
    assert_eq!(dall(&p, &["check"])["data"]["by_code"]["W-TYPE-STALE"], 2);
    assert_eq!(field(&p, "S", "link"), [a, b]);
}

#[test]
fn apply_summary_keeps_new_check_errors_and_counts_earlier_migrations() {
    let p = tasks();
    applied(&p, json!([
        {"op":"move","id":"B","parent":"A","external":true},
        {"op":"add","id":"C","field":"note","value":text("See @Missing.")},
    ]));
    p.write("owners.dall", "_type person {\n  _check busy {\n    strategy: incoming\n    from: job\n    field: owner\n  }\n}\n\n_type job {\n  _field owner {\n    kind: ref\n    target: person\n  }\n}\n");
    write_doc(p.path(), "P.dall", "person P {}\n");
    write_doc(p.path(), "J.dall", "job J {\n  owner: @P\n}\n");
    write_ops(p.path(), "ops.json", json!({"ops":[
        {"op":"flag","id":"P","flag":"suspicious"},
        {"op":"delete","id":"J"},
    ]}));
    let args = ["apply", "--ops", "ops.json"];
    let strict = dall(&p, &[&args[..], &["--strict", "--write"]].concat());
    let gap = |result: &Value| {
        result["diagnostics"].as_array().unwrap().iter()
            .find(|d| d["code"] == "E-CHECK-INCOMING").unwrap().clone()
    };
    assert_eq!(strict["ok"], false);
    assert!(gap(&strict).get("operation").is_none(), "{strict}");
    assert!(p.path().join("J.dall").exists());

    let preview = dall(&p, &args);
    for extra in [vec!["--summary"], vec!["--summary", "--write"]] {
        let summary = dall(&p, &[&args[..], &extra].concat());
        assert_eq!(summary["ok"], true, "{summary}");
        assert_eq!(summary["data"]["dry_run"], !extra.contains(&"--write"));
        assert_eq!(summary["data"]["errors"], 1);
        assert_eq!(summary["data"]["warnings"], 0);
        assert_eq!(summary["data"]["by_code"], json!({"E-CHECK-INCOMING":1}));
        assert_eq!(summary["data"]["to_migrate"], 2);
        assert_eq!(summary["diagnostics"], preview["diagnostics"]);
        let omitted = &summary["omitted_diagnostics"];
        assert_eq!(omitted["W-TYPE-STALE"], 1);
        assert_eq!(omitted["W-MENTION-UNRESOLVED"], 1);
        assert!(omitted["W-ACK-MISSING"].as_u64().unwrap_or(0) > 0);
        assert!(omitted.get("E-CHECK-INCOMING").is_none());
        let gap = gap(&summary);
        assert_eq!(gap["severity"], "error");
        assert_eq!(gap["node"], "P");
        assert_eq!(gap["details"]["field"], "owner");
        assert!(gap.get("operation").is_none());
        let typed: Diagnostic = serde_json::from_value(gap.clone()).unwrap();
        assert_eq!(serde_json::to_value(typed).unwrap(), gap);
    }
    let checked = run(p.path(), &["check", "--json"]);
    assert_eq!(exit_code(&checked), 1);
    assert_eq!(gap(&parse_json(&checked)), gap(&preview));

    let exported = dall(&p, &["export", "--select", "id", "--id", "P"]);
    assert_eq!(exported["ok"], true);
    assert_eq!(gap(&exported), gap(&preview));
    for args in [
        vec!["export", "--select", "id", "--id", "P"],
        vec!["export", "--select", "id", "--id", "P", "--out", "selected.jsonl"],
    ] {
        let output = run(p.path(), &args);
        assert_eq!(exit_code(&output), 0);
        assert!(String::from_utf8_lossy(&output.stderr).contains("1 E-CHECK-INCOMING"));
        if args.contains(&"--out") {
            assert_eq!(p.read("selected.jsonl"), "{\"id\":\"P\"}\n");
        } else {
            assert_eq!(String::from_utf8_lossy(&output.stdout), "{\"id\":\"P\"}\n");
        }
    }
}

#[test]
fn schema_summary_reports_new_and_earlier_type_migrations_separately() {
    let p = tasks();
    applied(&p, json!([
        {"op":"move","id":"B","parent":"A","external":true},
        {"op":"add","id":"C","field":"note","value":text("See @Missing.")},
    ]));
    write_ops(p.path(), "ops.json", json!({"ops":[
        {"op":"create","type":"_field","id":"deadline","parent":"task","fields":{"kind":bare("string"),"required":bare("true")}},
    ]}));
    let args = ["schema", "apply", "--ops", "ops.json"];
    let preview = dall(&p, &args);
    for extra in [vec!["--summary"], vec!["--summary", "--write"]] {
        let summary = dall(&p, &[&args[..], &extra].concat());
        assert_eq!(summary["ok"], true, "{summary}");
        assert_eq!(summary["data"]["errors"], 0);
        assert_eq!(summary["data"]["warnings"], 3);
        assert_eq!(summary["data"]["by_code"], json!({"W-TYPE-STALE":3}));
        assert_eq!(summary["data"]["to_migrate"], 4);
        assert_eq!(summary["diagnostics"], preview["diagnostics"]);
        let findings = summary["diagnostics"].as_array().unwrap();
        assert_eq!(findings.len(), 3);
        assert!(findings.iter().all(|d| d["details"]["code"] == "E-FIELD-MISSING"));
        let typed: Diagnostic = serde_json::from_value(findings[0].clone()).unwrap();
        assert_eq!(serde_json::to_value(typed).unwrap(), findings[0]);
        let omitted = &summary["omitted_diagnostics"];
        assert_eq!(omitted["W-TYPE-STALE"], 1);
        assert_eq!(omitted["W-MENTION-UNRESOLVED"], 1);
        assert!(omitted["W-ACK-MISSING"].as_u64().unwrap_or(0) > 0);
    }
    assert_eq!(dall(&p, &["check"])["data"]["by_code"]["W-TYPE-STALE"], 4);
}

#[test]
fn reviews_summary_template_and_projection_are_bounded_reads() {
    let p = tasks();
    let template = dall(&p, &["schema", "template", "task"]);
    let create = &template["data"]["ops"][0];
    assert_eq!(create["fields"]["needs"], json!([{"kind":"ref","id":null,"role":null}]));
    assert_eq!(create["fields"]["owner"], json!({"kind":"string","value":null}));
    assert!(create.get("file").unwrap().is_null());
    let rows = dall(&p, &["export", "--select", "id,title,file,hash,note,owner", "--id", "A"]);
    let row = &rows["data"]["records"][0];
    assert_eq!(row.as_object().unwrap().len(), 6);
    assert_eq!(row["note"], json!(["one one", "two"]));
    assert_eq!(row["owner"], "Ana Ann");
    assert_eq!(row["hash"], dall(&p, &["get", "A"])["data"]["node"]["hash"]);
    for flag in ["--select", "--without"] {
        let out = run(p.path(), &["export", flag, "unknown", "--json"]);
        assert_eq!(exit_code(&out), 1);
        assert_eq!(parse_json(&out)["diagnostics"][0]["code"], "E-FIELD-UNKNOWN");
    }
    let ops = json!({"ops":[
        {"op":"create","id":"G","type":"goal","file":"G","children":["A"]},
        {"op":"flag","id":"A","flag":"suspicious"}
    ]});
    write_ops(p.path(), "ops.json", ops);
    let preview = dall(&p, &["apply", "--ops", "ops.json", "--summary"]);
    let counts = &preview["data"];
    assert_eq!(counts["operations"], 2);
    assert_eq!(counts["by_op"], json!({"create":1, "flag":1}));
    assert_eq!(counts["by_code"], json!({}));
    assert_eq!(counts["warnings"], 0);
    assert_eq!(preview["diagnostics"], json!([]));
    assert_eq!(counts["new_missing"], 1);
    assert_eq!(counts["missing"], counts["previous_missing"].as_u64().unwrap() + 1);
    assert_eq!(counts["changed_files"], 2);
    assert_eq!(counts["changed_nodes"], 2);
    for key in ["diff", "impact", "stale_acks", "ack_needed"] {
        assert!(counts.get(key).is_none());
    }
    assert!(!p.path().join("G.dall").exists());
    assert_eq!(dall(&p, &["apply", "--ops", "ops.json", "--summary", "--write"])["data"]["dry_run"], false);
    let pending = dall(&p, &["review", "list", "--suspicious", "--parent", "G"]);
    assert_eq!(pending["data"]["entries"][0]["id"], "A");
    assert_eq!(pending["data"]["suspicious"], 1);
    assert_eq!(dall(&p, &["review", "list", "--missing", "--id", "G"])["data"]["missing"], 1);
    assert_eq!(dall(&p, &["review", "list", "--stale"])["data"]["entries"], json!([]));
    let explanation = dall(&p, &["review", "explain", "G"]);
    assert_eq!(explanation["data"]["reasons"], json!(["children"]));
    assert!(explanation["data"]["ack"].is_null());
    assert_eq!(exit_code(&run(p.path(), &["ack", "--help"])), 2);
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
