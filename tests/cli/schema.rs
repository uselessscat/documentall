//! `dall schema apply`: types that change, and documents that follow them.

use serde_json::{json, Value};

use crate::common::{exit_code, parse_json, TempDir};
use crate::support::{run, write_doc, write_ops};

fn ids(entries: &Value) -> Vec<&str> {
    entries.as_array().unwrap().iter().map(|entry| entry["id"].as_str().unwrap()).collect()
}

fn dall(project: &TempDir, args: &[&str]) -> Value {
    let mut args = args.to_vec();
    args.push("--json");
    parse_json(&run(project.path(), &args))
}

/// Write operations with `apply` or `schema apply`, and return the envelope.
fn write(project: &TempDir, command: &[&str], ops: Value) -> Value {
    let ops = write_ops(project.path(), "ops.json", json!({ "ops": ops }));
    let mut args = command.to_vec();
    args.extend(["--write", "--ops", ops.to_str().unwrap()]);
    dall(project, &args)
}

const SCHEMA: &[&str] = &["schema", "apply"];

fn schema(project: &TempDir, ops: Value) -> Value {
    let result = write(project, SCHEMA, ops);
    assert_eq!(result["ok"], true, "{result}");
    result
}

fn rejected(root: &std::path::Path, ops: Value) -> String {
    let ops = write_ops(root, "ops.json", ops);
    let output = run(root, &["schema", "apply", "--ops", ops.to_str().unwrap(), "--json"]);
    let result = parse_json(&output);
    assert_eq!(exit_code(&output), 1, "{result}");
    result["diagnostics"][0]["message"].as_str().unwrap().to_string()
}

fn codes(result: &Value) -> Vec<&str> {
    result["diagnostics"].as_array().unwrap().iter().map(|found| found["code"].as_str().unwrap()).collect()
}

fn acknowledge(project: &TempDir, ids: &[&str]) {
    let pairs: Vec<String> = ids
        .iter()
        .map(|id| format!("{id}={}", dall(project, &["get", id])["data"]["node"]["subtree_hash"].as_str().unwrap()))
        .collect();
    let mut args = vec!["review", "ack", "--write"];
    args.extend(pairs.iter().map(String::as_str));
    assert_eq!(exit_code(&run(project.path(), &args)), 0);
}

fn nid(project: &TempDir, id: &str) -> String {
    dall(project, &["get", id])["data"]["node"]["nid"].as_str().unwrap().to_string()
}

/// A law with its duties, whose type is not inside that of the law yet.
fn with_laws() -> TempDir {
    let project = TempDir::empty();
    project.write("documentall.toml", "name = \"p\"\n");
    project.write(
        "types/law.dall",
        "_type app::law {\n  child: app::duty\n\n  _field title {\n    kind: string\n  }\n\n  _check has_duty {\n    child: app::duty\n    strategy: child\n    severity: warning\n  }\n}\n\n_type app::rule {\n  child: app::duty\n\n  _field text {\n    kind: prose\n  }\n}\n",
    );
    project.write("types/duty.dall", "_type app::duty {\n  _field text {\n    kind: prose\n  }\n}\n");
    write_doc(
        project.path(),
        "L.dall",
        "app::law L {\n  title: \"L\"\n\n  app::duty L-1 {\n    text: \"See @R.\"\n  }\n}\n",
    );
    write_doc(project.path(), "R.dall", "app::rule R {\n  text: \"R\"\n}\n");
    acknowledge(&project, &["L", "L-1"]);
    assert_eq!(dall(&project, &["check", "--strict"])["ok"], true);
    project
}

#[test]
fn a_type_goes_inside_another_one_and_out_with_its_documents() {
    let project = with_laws();
    let known = [nid(&project, "L"), nid(&project, "L-1")];
    let same = |project: &TempDir| assert_eq!([nid(project, "L"), nid(project, "L-1")], known, "they are the same nodes");

    let result = schema(&project, json!([{"op": "move", "id": "app::duty", "parent": "app::law"}]));
    assert_eq!(result["data"]["changed_files"], json!(["L.dall", "types/duty.dall", "types/law.dall"]), "{result}");
    // Nobody has to read again what only has another name.
    assert_eq!((&result["data"]["kept_acks"], ids(&result["data"]["stale_acks"])), (&json!(2), vec![]), "{result}");
    assert_eq!(dall(&project, &["check", "--strict"])["ok"], true);
    assert!(!project.path().join("types/duty.dall").exists(), "it had nothing else");
    let types = project.read("types/law.dall");
    assert!(types.contains("  _type duty {\n") && types.contains("    child: app::law::duty\n"), "its check: {types}");
    assert_eq!(types.matches("\n  child: ").count(), 0, "the owner has it, and the other cannot name it: {types}");
    assert!(project.read("L.dall").contains("  app::law::duty L-1 {\n"));
    same(&project);

    // And out, where the owner has to name it.
    let result = schema(&project, json!([{"op": "move", "id": "app::law::duty", "file": "types/duty"}]));
    assert_eq!(result["data"]["kept_acks"], 2, "{result}");
    assert!(project.read("types/duty.dall").starts_with("_type app::duty {\n"));
    assert!(project.read("types/law.dall").contains("\n  child: app::duty\n"));
    assert!(project.read("L.dall").contains("  app::duty L-1 {\n"));
    assert_eq!(dall(&project, &["check", "--strict"])["ok"], true);
    same(&project);

    let result = schema(&project, json!([{"op": "rename", "id": "app::duty", "new_id": "app::obligation"}]));
    assert_eq!(result["data"]["kept_acks"], 2, "{result}");
    assert!(project.read("types/law.dall").contains("    child: app::obligation\n"));
    same(&project);

    for (old, new) in [
        ("app::law", "app::rule"),
        ("app::nothing", "app::thing"),
        ("app::obligation", "app::law::obligation"),
        ("app::obligation", "app::Obligation"),
        ("_std::docs::fr", "app::fr"),
    ] {
        rejected(project.path(), json!({"ops": [{"op": "rename", "id": old, "new_id": new}]}));
    }
    for op in [
        json!({"op": "move", "id": "app::law", "parent": "app::law"}),
        json!({"op": "move", "id": "app::law", "parent": "_std::docs::fr"}),
        json!({"op": "move", "id": "app::law"}),
        json!({"op": "move", "id": "app::law.title", "parent": "app::rule"}),
    ] {
        rejected(project.path(), json!({ "ops": [op] }));
    }
}

#[test]
fn a_document_left_outside_the_owner_of_its_type_waits_to_be_moved() {
    let project = with_laws();
    write_doc(project.path(), "R.dall", "app::rule R {\n  text: \"R\"\n\n  app::duty R-1 {\n    text: \"R1\"\n  }\n}\n");
    let ops = write_ops(project.path(), "ops.json", json!({"ops": [{"op": "move", "id": "app::duty", "parent": "app::law"}]}));
    let output = run(project.path(), &["schema", "apply", "--write", "--ops", ops.to_str().unwrap()]);
    let text = String::from_utf8_lossy(&output.stdout).into_owned();
    assert_eq!(exit_code(&output), 0, "{text}");
    assert!(text.contains("left as W-TYPE-STALE, to change with `dall apply`:\n  app::law::duty (1): R-1 (E-CHILD-TYPE, "), "{text}");
    assert!(text.contains("  app::law::duty (1): R-1 (E-LOCAL-TYPE-OUTSIDE, "), "{text}");
    assert_eq!(codes(&dall(&project, &["get", "R-1"])).iter().filter(|code| **code == "W-TYPE-STALE").count(), 2);

    let template = dall(&project, &["schema", "template", "app::law::duty"]);
    let create = &template["data"]["ops"][0];
    assert_eq!(create.get("parent"), Some(&Value::Null));
    assert!(create.get("file").is_none());
    let result = write(&project, &["apply"], json!([{"op": "move", "id": "R-1", "parent": "L", "external":true}]));
    assert_eq!(result["ok"], true, "{result}");
    assert_eq!(dall(&project, &["get", "R-1"])["data"]["node"]["file"], "R.dall");
    assert_eq!(dall(&project, &["check"])["data"]["by_code"].get("W-TYPE-STALE"), None);
    let back = write(&project, &["apply"], json!([{"op": "move", "id": "R-1", "parent": "R"}]));
    assert_eq!(back["ok"], true, "{back}");
    assert_eq!(codes(&back), ["W-TYPE-STALE", "W-TYPE-STALE"], "{back}");
    assert_eq!(back["data"]["to_migrate"][0]["code"], "E-CHILD-TYPE");
}

#[test]
fn the_documents_follow_a_type_that_was_renamed_by_hand() {
    let project = with_laws();
    let law = project.read("types/law.dall");
    project.write("types/law.dall", &law.replace("app::duty", "app::obligation").replace("_field title", "_field name"));
    project.write("types/duty.dall", "_type app::obligation {\n  _field body {\n    kind: prose\n  }\n}\n");
    let found = dall(&project, &["check"]);
    assert_eq!((&found["ok"], &found["data"]["by_code"]["W-TYPE-STALE"]), (&json!(true), &json!(3)), "{found}");
    assert!(found["diagnostics"].to_string().contains("dall schema apply"), "{found}");

    let result = schema(
        &project,
        json!([
            {"op": "rename", "id": "app::duty", "new_id": "app::obligation"},
            {"op": "rename", "id": "app::obligation.text", "new_id": "body"},
            {"op": "rename", "id": "app::law.title", "new_id": "name"},
        ]),
    );
    assert_eq!(result["data"]["changed_files"], json!(["L.dall"]), "{result}");
    // Its text mentions another node, and the old names no longer say so.
    assert_eq!(result["data"]["kept_acks"], 2, "{result}");
    assert_eq!(dall(&project, &["check", "--strict"])["ok"], true);
}

#[test]
fn what_the_documents_cannot_follow_is_left_as_stale() {
    let project = TempDir::empty();
    project.write("documentall.toml", "name = \"p\"\n");
    project.write(
        "types.dall",
        "_type task {\n  _field state {\n    kind: enum\n    values: open\n    values: done\n  }\n\n  _field title {\n    kind: string\n  }\n}\n",
    );
    for id in ["A", "B"] {
        write_doc(project.path(), &format!("{id}.dall"), &format!("task {id} {{\n  state: done\n  title: \"{id}\"\n}}\n"));
    }
    let bare = |value: &str| json!({"kind": "bare", "value": value});
    let result = schema(
        &project,
        json!([
            {"op": "create", "type": "_field", "parent": "task", "id": "owner", "fields": {"kind": bare("string"), "required": bare("true")}},
            {"op": "remove", "id": "task.state", "field": "values", "value": bare("done")},
            {"op": "add", "id": "task.state", "field": "values", "value": bare("closed")},
        ]),
    );
    let left = &result["data"]["to_migrate"];
    assert_eq!(left.as_array().unwrap().len(), 2, "{result}");
    let of_type = json!({"type": ["task"], "without": ["owner"]});
    let set = json!({"op": "set", "where": of_type, "field": "owner", "value": {"kind": "string", "value": null}});
    assert_eq!(left[0]["ops"], json!([set]));
    let replace = json!({"op": "replace", "where": {"type": ["task"]}, "field": "state", "old": "done", "new": null});
    assert_eq!(left[1]["ops"], json!([replace]));
    assert_eq!((&left[0]["type"], &left[0]["field"], &left[0]["nodes"]), (&json!("task"), &json!("owner"), &json!(["A", "B"])));
    assert_eq!((&left[0]["code"], &left[1]["code"]), (&json!("E-FIELD-MISSING"), &json!("E-ENUM")));
    assert_eq!(result["data"]["changed_files"], json!(["types.dall"]), "nobody invents what they say");

    // Pending, as an acknowledgement: only `--strict` fails.
    let found = dall(&project, &["check"]);
    assert_eq!((&found["ok"], &found["data"]["by_code"]), (&json!(true), &json!({"W-TYPE-STALE": 4})), "{found}");
    assert_eq!(dall(&project, &["check", "--strict"])["ok"], false);
    assert_eq!(codes(&dall(&project, &["get", "A"])), ["W-TYPE-STALE", "W-TYPE-STALE"]);

    // Each document is put right on its own, also in several steps.
    let text = |value: &str| json!({"kind": "string", "value": value});
    let apply = |ops: Value| write(&project, &["apply"], ops);
    assert_eq!(apply(json!([{"op": "set", "id": "A", "field": "owner", "value": text("me")}]))["ok"], true);
    assert_eq!(apply(json!([{"op": "rename", "id": "A", "new_id": "C"}]))["ok"], true);
    assert_eq!(apply(json!([{"op": "set", "id": "C", "field": "state", "value": bare("closed")}]))["ok"], true);
    assert_eq!(dall(&project, &["check"])["data"]["by_code"], json!({"W-TYPE-STALE": 2}));

    // But nothing new can be written like that.
    let wrong = apply(json!([{"op": "set", "id": "C", "field": "state", "value": bare("done")}]));
    assert_eq!((&wrong["ok"], codes(&wrong)), (&json!(false), vec!["E-ENUM"]), "{wrong}");
    let other = apply(json!([{"op": "set", "id": "B", "field": "state", "value": bare("other")}]));
    assert_eq!(codes(&other), ["E-ENUM"], "{other}");
    let fields = json!({"state": bare("open")});
    let new = apply(json!([{"op": "create", "type": "task", "id": "D", "file": "D", "fields": fields}]));
    assert_eq!(codes(&new), ["E-FIELD-MISSING"], "{new}");

    // Nor is it the type that changed if somebody edited the document.
    project.write("B.dall", &project.read("B.dall").replace("\"B\"", "\"edited\""));
    let found = dall(&project, &["check"]);
    assert_eq!(found["data"]["by_code"], json!({"E-ENUM": 1, "E-FIELD-MISSING": 1, "E-HASH-MISMATCH": 1}), "{found}");
    assert_eq!(exit_code(&run(project.path(), &["fmt", "--write", "--rehash"])), 1, "it does not hide it");
}

#[test]
fn a_new_check_does_not_block_the_other_documents() {
    let project = with_owners();
    let bare = |value: &str| json!({"kind": "bare", "value": value});
    let ops = json!({"ops": [
        {"op": "create", "type": "_field", "parent": "person", "id": "phone", "fields": {"kind": bare("string")}},
        {"op": "create", "type": "_check", "parent": "person", "id": "has_phone", "fields": {"strategy": bare("field"), "field": bare("phone")}},
    ]});
    let ops = write_ops(project.path(), "ops.json", ops);
    let output = run(project.path(), &["schema", "apply", "--write", "--ops", ops.to_str().unwrap()]);
    let text = String::from_utf8_lossy(&output.stdout).into_owned();
    assert!(text.contains("checks that documents do not meet:\n  person.phone (1): ANA (E-CHECK-FIELD, "), "{text}");
    assert_eq!(dall(&project, &["check"])["ok"], false, "the type says that it is an error");
    // It was not met before this change either.
    let title = |id: &str| json!([{"op": "set", "id": id, "field": "title", "value": {"kind": "string", "value": "New"}}]);
    assert_eq!(write(&project, &["apply"], title("T"))["ok"], true);
    // But a new document has to meet it.
    let new = write(&project, &["apply"], json!([{"op": "create", "type": "person", "id": "LUZ", "file": "LUZ"}]));
    assert!(codes(&new).contains(&"E-CHECK-FIELD"), "{new}");
}

#[test]
fn the_documents_lose_a_deleted_field_and_a_deleted_type_waits_for_them() {
    let project = with_owners();
    acknowledge(&project, &["T", "B", "ANA"]);
    let known = nid(&project, "B");
    let result = schema(
        &project,
        json!([
            {"op": "delete", "id": "task.title"},
            {"op": "delete", "id": "task._check.titled"},
        ]),
    );
    assert_eq!(result["data"]["changed_files"], json!(["B.dall", "T.dall", "types.dall"]), "{result}");
    assert!(!project.read("B.dall").contains("title"), "it has the field by composition");
    // Something that they said is gone: that has to be read.
    assert_eq!((&result["data"]["kept_acks"], ids(&result["data"]["stale_acks"])), (&json!(0), vec!["B", "T"]), "{result}");

    let result = schema(&project, json!([{"op": "delete", "id": "bug"}]));
    assert_eq!(result["data"]["to_migrate"][0]["code"], "E-TYPE-UNKNOWN", "{result}");
    assert_eq!(codes(&dall(&project, &["get", "B"])).iter().filter(|code| **code == "W-TYPE-STALE").count(), 1);
    // The same node, with another type.
    let missing = write(&project, &["apply"], json!([{"op": "retype", "id": "B", "type": "nothing"}]));
    assert_eq!(codes(&missing), ["E-APPLY"]);
    let result = write(&project, &["apply"], json!([{"op": "retype", "id": "B", "type": "task"}]));
    assert_eq!(result["ok"], true, "{result}");
    assert_eq!(nid(&project, "B"), known);
    assert_eq!(dall(&project, &["check"])["data"]["by_code"].get("W-TYPE-STALE"), None);
    // An existing value that the new type cannot accept can be migrated later.
    let result = write(&project, &["apply"], json!([{"op": "retype", "id": "B", "type": "other"}]));
    assert_eq!(codes(&result), ["W-TYPE-STALE"], "{result}");
    assert_eq!(result["data"]["to_migrate"][0]["code"], "E-FIELD-TYPE");
    let owner = json!({"kind": "string", "value": "Ana"});
    let ops = json!([{"op": "retype", "id": "B", "type": "other"}, {"op": "set", "id": "B", "field": "owner", "value": owner}]);
    assert_eq!(write(&project, &["apply"], ops)["ok"], true);
}

#[test]
fn a_schema_is_edited_with_the_operations_of_apply() {
    let project = with_owners();
    let bare = |value: &str| json!({"kind": "bare", "value": value});
    let before = project.read("types.dall");
    schema(
        &project,
        json!([
            {"op": "create", "type": "_type", "id": "app::note", "file": "types/note", "fields": {"label": {"kind": "string", "value": "Note"}}},
            {"op": "create", "type": "_field", "parent": "app::note", "id": "app::note.last", "fields": {"kind": bare("string")}},
            {"op": "create", "type": "_field", "parent": "app::note", "id": "first", "fields": {"kind": bare("ref")}},
            {"op": "add", "id": "app::note.first", "field": "target", "value": bare("person")},
            {"op": "move", "id": "app::note.first", "parent": "app::note", "position": "start"},
            {"op": "create", "type": "_check", "parent": "app::note", "id": "first", "fields": {"strategy": bare("field"), "field": bare("first")}},
            {"op": "rename", "id": "app::note._check.first", "new_id": "has_first"},
            {"op": "set", "id": "app::note", "field": "label", "value": {"kind": "string", "value": "A note"}},
            {"op": "create", "type": "_type", "parent": "app::note", "id": "line"},
        ]),
    );
    assert_eq!(
        project.read("types/note.dall"),
        "_type app::note {\n  label: \"A note\"\n\n  _field first {\n    kind: ref\n    target: person\n  }\n\n  _field last {\n    kind: string\n  }\n\n  _check has_first {\n    field: first\n    strategy: field\n  }\n\n  _type line {\n  }\n}\n"
    );
    assert_eq!(project.read("types.dall"), before);

    for (key, value) in [("after", "app::note"), ("position", "start")] {
        let mut op = json!({"op": "create", "type": "_type", "id": "extra", "file": "types/extra"});
        op[key] = json!(value);
        let message = rejected(project.path(), json!({"ops": [op]}));
        assert!(message.contains("create with 'file' cannot use 'after' or 'position'"), "{message}");
    }
    assert!(!project.path().join("types/extra.dall").exists());

    for op in [
        json!({"op": "create", "type": "_field", "parent": "task", "id": "owner", "fields": {"kind": bare("string")}}),
        json!({"op": "create", "type": "task", "parent": "task", "id": "x"}),
        json!({"op": "create", "type": "_field", "file": "x", "id": "x"}),
        json!({"op": "set", "id": "task", "field": "child", "value": bare("bug")}),
        json!({"op": "add", "id": "task.owner", "field": "target", "value": {"kind": "string", "value": "person"}}),
        json!({"op": "add", "id": "task.owner", "field": "kind", "value": bare("prose")}),
        json!({"op": "remove", "id": "task.owner", "field": "role"}),
        json!({"op": "delete", "id": "bug.owner"}),
        json!({"op": "flag", "id": "task", "flag": null}),
        json!({"op": "retype", "id": "T", "type": "bug"}),
        json!({"op": "delete", "id": "task.title", "expect_hash": "h1_0"}),
        // The types have to make sense when the batch ends.
        json!({"op": "set", "id": "task.owner", "field": "kind", "value": bare("nothing")}),
        json!({"op": "delete", "id": "task.owner"}),
        json!({"op": "delete", "id": "person"}),
    ] {
        rejected(project.path(), json!({ "ops": [op] }));
    }
    let check = rejected(project.path(), json!({"ops": [{"op": "delete", "id": "task.owned"}]}));
    assert!(check.contains("'task._check.owned'"), "{check}");
}

/// `task` declares `owner`, `bug` has it by composition and `other` has its own.
fn with_owners() -> TempDir {
    let project = TempDir::empty();
    project.write("documentall.toml", "name = \"p\"\n");
    project.write(
        "types.dall",
        "_type task {\n  _field owner {\n    kind: ref\n    target: person\n  }\n\n  _field title {\n    kind: string\n  }\n\n  _check owned {\n    field: owner\n    strategy: field\n  }\n\n  _check titled {\n    field: title\n    strategy: field\n    when_field: owner\n  }\n}\n\n_type bug + task {\n}\n\n_type other {\n  _field owner {\n    kind: string\n  }\n}\n\n_type person {\n  _check busy {\n    field: owner\n    from: task\n    strategy: incoming\n  }\n}\n",
    );
    write_doc(project.path(), "T.dall", "task T {\n  owner: @ANA\n  title: \"T\"\n}\n");
    write_doc(project.path(), "B.dall", "bug B {\n  owner: @ANA\n  title: \"B\"\n}\n");
    write_doc(project.path(), "O.dall", "other O {\n  owner: \"me\"\n}\n");
    write_doc(project.path(), "ANA.dall", "person ANA {\n}\n");
    project
}

#[test]
fn renaming_a_field_reaches_its_type_the_checks_and_the_documents() {
    let project = with_owners();
    let root = project.path();
    let hash = |id: &str| parse_json(&run(root, &["get", id, "--json"]))["data"]["node"]["subtree_hash"].as_str().unwrap().to_string();
    let pairs: Vec<String> = ["T", "B", "ANA"].iter().map(|id| format!("{id}={}", hash(id))).collect();
    let mut args = vec!["review", "ack", "--write"];
    args.extend(pairs.iter().map(String::as_str));
    assert_eq!(exit_code(&run(root, &args)), 0);
    assert_eq!(exit_code(&run(root, &["check", "--strict"])), 0);

    // The next operation already uses the new name.
    let ops = json!({"ops": [
        {"op": "rename", "id": "task.owner", "new_id": "task.assignee"},
        {"op": "set", "id": "task.assignee", "field": "many", "value": {"kind": "bare", "value": "true"}},
    ]});
    let ops = write_ops(root, "ops.json", ops);
    let output = run(root, &["schema", "apply", "--write", "--ops", ops.to_str().unwrap(), "--json"]);
    let result = parse_json(&output);
    assert_eq!(exit_code(&output), 0, "{result}");
    assert_eq!(result["data"]["changed_files"], json!(["B.dall", "T.dall", "types.dall"]));
    let types = project.read("types.dall");
    assert!(types.contains("_field assignee {") && types.contains("when_field: assignee"), "{types}");
    assert_eq!(types.matches("    field: assignee\n").count(), 2, "its check and that of person: {types}");
    assert_eq!(types.matches("owner").count(), 1, "that of the other type: {types}");
    assert!(project.read("B.dall").contains("  assignee: @ANA\n"));
    assert!(project.read("O.dall").contains("  owner: \"me\"\n"));
    // They say the same, so nobody has to read them again.
    assert_eq!((&result["data"]["kept_acks"], ids(&result["data"]["stale_acks"])), (&json!(2), vec![]), "{result}");
    assert_eq!(parse_json(&run(root, &["check", "--json"]))["data"]["errors"], 0);
}

#[test]
fn a_field_rename_that_is_not_clear_is_rejected() {
    let project = with_owners();
    let root = project.path();
    let rename = |kind: &str, field: &str, new: &str| {
        json!({"ops": [{"op": "rename", "id": format!("{kind}.{field}"), "new_id": format!("{kind}.{new}")}]})
    };
    for (kind, field, new) in [
        ("nothing", "owner", "assignee"),
        ("task", "nothing", "assignee"),
        ("bug", "owner", "assignee"),
        ("task", "owner", "title"),
        ("task", "owner", "_owner"),
        ("task", "owner", "The-Owner"),
        ("_std::docs::fr", "title", "name"),
    ] {
        rejected(root, rename(kind, field, new));
    }
    // A check that also counts the field of another type cannot follow both.
    project.write("types.dall", &project.read("types.dall").replace("    from: task\n", ""));
    let ops = write_ops(root, "ops.json", rename("task", "owner", "assignee"));
    let output = parse_json(&run(root, &["schema", "apply", "--ops", ops.to_str().unwrap(), "--json"]));
    let message = output["diagnostics"][0]["message"].as_str().unwrap();
    assert!(message.contains("person.busy") && message.contains("'other'"), "{output}");
}

/// Take the operations that `schema apply` leaves ready, and write `value`
/// where somebody has to decide.
fn filled(result: &Value, value: &str) -> Value {
    fn fill(json: &mut Value, value: &str) {
        match json {
            Value::Null => *json = json!(value),
            Value::Array(items) => items.iter_mut().for_each(|item| fill(item, value)),
            Value::Object(items) => items.values_mut().for_each(|item| fill(item, value)),
            _ => {}
        }
    }
    let groups = result["data"]["to_migrate"].as_array().unwrap();
    let mut ops: Vec<Value> = groups.iter().flat_map(|group| group["ops"].as_array().unwrap().clone()).collect();
    ops.iter_mut().for_each(|op| fill(op, value));
    json!(ops)
}

#[test]
fn what_is_left_as_stale_comes_with_its_operations() {
    let project = with_owners();
    let bare = |value: &str| json!({"kind": "bare", "value": value});
    let field = |parent: &str, id: &str, kind: &str| {
        json!({"op": "create", "type": "_field", "parent": parent, "id": id, "fields": {"kind": bare(kind), "required": bare("true")}})
    };
    let left = schema(&project, json!([field("task", "due", "date"), field("person", "about", "prose")]));
    let not_yet = write(&project, &["apply"], left["data"]["to_migrate"][0]["ops"].clone());
    assert_eq!(not_yet["ok"], false);
    let message = not_yet["diagnostics"][0]["message"].as_str().unwrap();
    assert!(message.contains("operation 1 (set): 'value.value' is null"), "{message}");

    let result = write(&project, &["apply"], filled(&left, "2026-01-02"));
    assert_eq!(result["ok"], true, "{result}");
    assert_eq!(schema(&project, json!([]))["data"].get("to_migrate"), None);

    // The type changed by hand: what is left is asked for without any change.
    let types = project.read("types.dall").replace("_type person", "_type human");
    project.write("types.dall", &types.replace("person", "human"));
    let left = schema(&project, json!([]));
    let groups = left["data"]["to_migrate"].as_array().unwrap();
    let retype = groups.iter().find(|group| group["code"] == "E-TYPE-UNKNOWN").unwrap();
    assert_eq!(retype["ops"], json!([{"op": "retype", "where": {"type": ["person"]}, "type": null}]), "{left}");
    let result = write(&project, &["apply"], filled(&json!({"data": {"to_migrate": [retype]}}), "human"));
    assert_eq!(result["ok"], true, "{result}");
}

#[test]
fn the_documents_follow_a_value_and_a_role_with_another_name() {
    let project = TempDir::empty();
    project.write("documentall.toml", "name = \"p\"\n");
    project.write(
        "types.dall",
        "_type task {\n  _field state {\n    kind: enum\n    values: open\n    values: done\n  }\n\n  _field needs {\n    kind: ref\n    many: true\n    target: task\n    role: before\n  }\n\n  _field title {\n    kind: string\n  }\n\n  _check titled {\n    field: title\n    strategy: field\n    when_field: state\n    when_value: done\n  }\n}\n\n_type bug + task {\n}\n\n_type idea {\n  _field state {\n    kind: enum\n    values: done\n  }\n}\n",
    );
    write_doc(project.path(), "A.dall", "task A {\n  state: done\n  title: \"done\"\n}\n");
    write_doc(project.path(), "B.dall", "bug B {\n  state: done\n  title: \"B\"\n  needs: @A as before\n}\n");
    write_doc(project.path(), "C.dall", "idea C {\n  state: done\n}\n");
    acknowledge(&project, &["A", "B", "C"]);
    let known = nid(&project, "A");
    let replace = |field: &str, key: &str, old: &str, new: &str| json!([{"op": "replace", "id": field, "field": key, "old": old, "new": new}]);

    let result = schema(&project, replace("task.state", "values", "done", "closed"));
    assert_eq!((&result["data"]["kept_acks"], &result["data"]["stale_acks"]), (&json!(2), &json!([])), "{result}");
    schema(&project, replace("task.needs", "role", "before", "first"));
    assert!(project.read("types.dall").contains("when_value: closed"), "{}", project.read("types.dall"));
    assert!(project.read("A.dall").contains("state: closed") && project.read("A.dall").contains("title: \"done\""));
    assert!(project.read("B.dall").contains("state: closed") && project.read("B.dall").contains("@A as first"));
    assert!(project.read("C.dall").contains("state: done"), "the field of another type");
    assert_eq!(nid(&project, "A"), known);
    assert_eq!(dall(&project, &["check", "--strict"])["ok"], true);

    let refused = |ops: Value| rejected(project.path(), json!({ "ops": ops }));
    // To join two values is to decide about the documents.
    assert!(refused(replace("task.state", "values", "closed", "open")).contains("already has 'open'"));
    assert!(refused(replace("task.state", "values", "nope", "new")).contains("does not have 'values' 'nope'"));
    let several = json!([{"op": "set", "where": {"id": "*"}, "field": "kind", "value": {"kind": "bare", "value": "string"}}]);
    assert!(refused(several).contains("'where' is for documents"));

    // Somebody wrote the new name in the type.
    project.write("types.dall", &project.read("types.dall").replace("closed", "shut"));
    schema(&project, replace("task.state", "values", "closed", "shut"));
    assert!(project.read("B.dall").contains("state: shut"));
    assert_eq!(dall(&project, &["check", "--strict"])["ok"], true);
}
