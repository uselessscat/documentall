//! Reading from an export (`--from`) instead of from the project.

use std::fs;
use std::io::Write as _;
use std::path::Path;
use std::process::{Command, Output, Stdio};

use serde_json::Value;

use crate::common::{dall, dall_ok, exit_code, export, parse_json, project_dir, records, write_doc, TempDir};

fn from(file: &Path, args: &[&str]) -> Output {
    // Anywhere else: nothing of the project is needed.
    let elsewhere = TempDir::empty();
    Command::new(env!("CARGO_BIN_EXE_dall")).current_dir(elsewhere.path()).arg("--from").arg(file).args(args).output().unwrap()
}

/// The same answer without what only the files of the project say: where the
/// value of a field and the declaration of a type that nothing uses are.
fn comparable(output: &Output) -> Value {
    let mut answer = parse_json(output);
    for field in answer.pointer_mut("/data/node/fields").and_then(Value::as_array_mut).into_iter().flatten() {
        field.as_object_mut().unwrap().remove("value_span");
    }
    for found in answer["diagnostics"].as_array_mut().unwrap() {
        if found["code"] == "W-TYPE-UNUSED" {
            for key in ["span", "line", "column"] {
                found.as_object_mut().unwrap().remove(key);
            }
        }
    }
    answer
}

/// Every read says the same of a project and of its export.
pub fn assert_same_answers(root: &Path) {
    let out = TempDir::empty();
    out.write("export.jsonl", &export(root));
    let file = out.path().join("export.jsonl");
    let ids: Vec<String> = records(&out.read("export.jsonl"))
        .iter()
        .filter(|record| record["record"] == "node")
        .map(|record| record["id"].as_str().unwrap().to_string())
        .chain(["NOT-THERE".to_string()])
        .collect();
    let mut questions: Vec<Vec<&str>> = [
        "trace",
        "trace --strict",
        "schema list",
        "schema get",
        "review list",
        "review list --stale",
        "search the --match related",
        "search --folder (root)",
        "search --type not::there",
    ]
    .iter()
    .map(|question| question.split(' ').collect())
    .collect();
    for id in &ids {
        questions.extend([vec!["get", id], vec!["refs", id], vec!["impact", id], vec!["context", id], vec!["review", "explain", id]]);
    }
    for question in questions {
        let args = [&["--json"][..], &question].concat();
        let (there, here) = (dall(root, &args), from(&file, &args));
        assert_eq!(comparable(&there), comparable(&here), "{question:?}");
        assert_eq!(exit_code(&there), exit_code(&here), "{question:?}");
    }
}

/// With evidence, checks that fail, a child in another file, a mention of
/// nothing, a stale review and a type that nothing uses.
fn project_with_everything() -> TempDir {
    let dir = TempDir::empty();
    dir.write(
        "documentall.toml",
        "name = \"p\"\nstart = \"R\"\nack_limit = 7\n\n[tests.code]\nkind = \"code\"\npaths = [\"code\"]\n\n[tests.file]\nkind = \"file\"\n",
    );
    dir.write("code/math.rs", "#[test]\nfn adds() {\n    assert_eq!(1 + 1, 2);\n}\n\n#[test]\nfn unlinked() {}\n");
    dir.write("notes.txt", "one");
    dir.write(
        "types.dall",
        "_type req {\n  child: ac\n\n  _field body {\n    kind: prose\n  }\n\n  _field owner {\n    kind: string\n  }\n\n  _check code {\n    strategy: code\n  }\n\n  _check notes {\n    strategy: file\n    optional: true\n  }\n\n  _check owned {\n    strategy: field\n    field: owner\n    severity: warning\n  }\n}\n\n_type ac {\n  _field see {\n    kind: ref\n    target: \"*\"\n    many: true\n  }\n}\n\n_type unused {\n}\n",
    );
    write_doc(
        &dir,
        "R.dall",
        "req R {\n  _test: \"code:code/math.rs::adds\"\n  _test: \"code:code/math.rs::gone\"\n  _test: \"file:notes.txt\"\n  body: ```\nAsk @someone, or see @S.\n```\n\n  ac R-1 {\n    see: @S\n  }\n}\n",
    );
    write_doc(&dir, "S.dall", "req S {\n  _test: \"code:code/math.rs::adds\"\n}\n");
    write_doc(&dir, "other/T.dall", "ac T {\n  see: @R\n  see: @S\n}\n");
    dir.write("ops.json", r#"{"ops":[{"op":"move","id":"T","parent":"S","external":true}]}"#);
    dall_ok(dir.path(), &["apply", "--ops", "ops.json", "--write"]);
    let node: Value = serde_json::from_str(&dall_ok(dir.path(), &["get", "S", "--json"])).unwrap();
    let hash = node["data"]["node"]["subtree_hash"].as_str().unwrap().to_string();
    dall_ok(dir.path(), &["review", "ack", "--write", "S", "--at", &hash]);
    dir.write("ops.json", r#"{"ops":[{"op":"set","id":"S","field":"owner","value":{"kind":"string","value":"me"}}]}"#);
    dall_ok(dir.path(), &["apply", "--ops", "ops.json", "--write"]);
    // An error that does not prevent reading, but would prevent the review above.
    write_doc(&dir, "U.dall", "req U {\n}\n");
    dir
}

#[test]
fn an_export_answers_every_read_as_its_project() {
    for name in ["library", "demo", "demo-yaml"] {
        assert_same_answers(&project_dir(name));
    }
}

#[test]
fn an_export_keeps_the_evidence_and_the_reviews_that_it_cannot_compute() {
    let dir = project_with_everything();
    let all = records(&export(dir.path()));
    // What makes this project different from the others is there.
    for code in ["W-TEST-NOT-FOUND", "W-TEST-UNLINKED", "W-REF-STALE", "W-ACK-MISSING", "W-CHECK-FIELD", "E-CHECK-TEST"] {
        assert!(all.iter().any(|record| record["code"] == code), "{code}");
    }
    assert!(all.iter().any(|record| record["external"] == true));
    assert_same_answers(dir.path());
}

#[test]
fn an_export_can_come_from_the_standard_input() {
    let library = project_dir("library");
    let mut child = Command::new(env!("CARGO_BIN_EXE_dall"))
        .args(["--from", "-", "get", "FR-07", "--json"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    child.stdin.take().unwrap().write_all(export(&library).as_bytes()).unwrap();
    let answer = child.wait_with_output().unwrap();
    assert_eq!(comparable(&answer), comparable(&dall(&library, &["get", "FR-07", "--json"])));
}

#[test]
fn what_is_not_a_whole_export_is_refused_with_the_reason() {
    let library = project_dir("library");
    let whole = export(&library);
    let lines: Vec<&str> = whole.lines().collect();
    let without = |index: usize| [&lines[..index], &lines[index + 1..]].concat().join("\n");
    let node = lines.iter().position(|line| line.starts_with(r#"{"record":"node""#)).unwrap();
    let relation = lines.iter().position(|line| line.starts_with(r#"{"record":"relation""#)).unwrap();
    let dir = TempDir::empty();
    let file = dir.path().join("e.jsonl");
    for (content, reason) in [
        (String::new(), "not the output of `dall export`"),
        ("name = \"p\"\n".to_string(), "not the output of `dall export`"),
        ("{\"a\":1}\n".to_string(), "not the output of `dall export`"),
        (whole.replacen("\"profile_version\":", "\"profile_version\":9", 1), "use the dall that wrote it"),
        (whole[..whole.len() / 2].to_string(), "not complete"),
        (without(1), "no 'profile' record"),
        (without(relation), "not complete"),
        (format!("{whole}{whole}"), "another export"),
        (without(node) + "\n" + lines[lines.iter().rposition(|line| line.starts_with(r#"{"record":"node""#)).unwrap()], "same ID"),
        (dall_ok(&library, &["export", "--id", "FR-07"]), "without filters"),
        (dall_ok(&library, &["export", "--select", "id"]), "not the output of `dall export`"),
    ] {
        fs::write(&file, &content).unwrap();
        let output = from(&file, &["get", "FR-07"]);
        let said = String::from_utf8_lossy(&output.stderr).into_owned() + &String::from_utf8_lossy(&output.stdout);
        assert_eq!(exit_code(&output), 2, "{reason}: {said}");
        assert!(said.contains(reason), "{reason}: {said}");
    }
    assert_eq!(exit_code(&from(&dir.path().join("none.jsonl"), &["trace"])), 2);
}

#[test]
fn an_export_with_impossible_nesting_is_refused() {
    let whole = export(&project_dir("library"));
    let parent = records(&whole).into_iter().find(|record| record["children"].as_array().is_some_and(|all| !all.is_empty())).unwrap();
    let (id, child) = (parent["id"].as_str().unwrap(), parent["children"][0].as_str().unwrap());
    let dir = TempDir::empty();
    let file = dir.path().join("e.jsonl");
    // A child that says another parent, and one that nobody has.
    for (old, new) in [(format!("\"parent\":\"{id}\""), "\"parent\":\"NOBODY\""), (format!("\"children\":[\"{child}\""), "\"children\":[\"NOBODY\"")] {
        assert!(whole.contains(&old));
        fs::write(&file, whole.replace(&old, new)).unwrap();
        let output = from(&file, &["get", id]);
        assert_eq!(exit_code(&output), 2);
        assert!(String::from_utf8_lossy(&output.stderr).contains("children"), "{output:?}");
    }
}

#[test]
fn an_export_is_only_for_reading() {
    let dir = TempDir::empty();
    dir.write("e.jsonl", &export(&project_dir("library")));
    let file = dir.path().join("e.jsonl");
    for args in [
        &["check"][..],
        &["fmt", "--write"],
        &["resolve"],
        &["apply", "--ops", "ops.json"],
        &["schema", "apply", "--ops", "ops.json"],
        &["schema", "template", "req"],
        &["review", "ack", "--migrate"],
        &["export"],
        &["view", "--no-open"],
    ] {
        let output = from(&file, args);
        assert_eq!(exit_code(&output), 2, "{args:?}");
        assert!(String::from_utf8_lossy(&output.stderr).contains("--from only reads"), "{args:?}: {output:?}");
    }
    let both = dall(dir.path(), &["--from", "e.jsonl", "trace"]);
    assert_eq!(exit_code(&both), 2);
}
