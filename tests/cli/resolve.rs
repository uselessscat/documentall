//! `dall resolve` over real Git merges, and the gate that lets reviews wait.

use std::collections::BTreeSet;
use std::path::Path;
use std::process::Command;

use serde_json::{json, Value};

use crate::common::{dall, dall_ok, exit_code, parse_json, TempDir};
use crate::support::write_ops;

const FR: &str = "requirements/FR-07.dall";

/// Whether Git could do it by itself.
fn git(root: &Path, args: &[&str]) -> bool {
    Command::new("git")
        .current_dir(root)
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .args(["-c", "user.name=t", "-c", "user.email=t@example.com", "-c", "core.autocrlf=false"])
        .args(args)
        .output()
        .unwrap()
        .status
        .success()
}

fn commit(root: &Path, message: &str) {
    assert!(git(root, &["add", "-A"]) && git(root, &["commit", "-qm", message]));
}

fn repository(name: &str) -> TempDir {
    let project = TempDir::copy_of(name);
    dall_ok(project.path(), &["fmt", "--write"]);
    assert!(git(project.path(), &["init", "-q", "-b", "main"]));
    commit(project.path(), "base");
    project
}

fn node(root: &Path, id: &str) -> Value {
    parse_json(&dall(root, &["get", id, "--json"]))["data"]["node"].clone()
}

fn ack(root: &Path, id: &str) {
    let hash = node(root, id)["subtree_hash"].as_str().unwrap().to_string();
    dall_ok(root, &["review", "ack", id, "--at", &hash, "--write"]);
}

fn set(id: &str, field: &str, kind: &str, value: &str) -> Value {
    json!({"op": "set", "id": id, "field": field, "value": {"kind": kind, "value": value}})
}

/// A branch from `main` with one change, reviewed or not.
fn branch(root: &Path, name: &str, op: Value, reviewed: bool) {
    assert!(git(root, &["checkout", "-q", "-b", name, "main"]));
    let ops = write_ops(root, "ops.json", json!({"ops": [op]}));
    dall_ok(root, &["apply", "--ops", "ops.json", "--write"]);
    std::fs::remove_file(ops).unwrap();
    if reviewed {
        ack(root, "FR-07");
    }
    commit(root, name);
}

/// Merge `b` into `a`, which has to conflict.
fn conflict(root: &Path) {
    assert!(git(root, &["checkout", "-q", "a"]));
    assert!(!git(root, &["merge", "b"]), "Git merged it by itself");
}

#[test]
fn a_merge_of_different_fields_only_needs_its_hash_again() {
    for (name, file) in [("demo", FR), ("demo-yaml", "requirements/FR-07.dall.yml")] {
        let project = repository(name);
        let root = project.path();
        branch(root, "a", set("FR-07", "priority", "bare", "should"), true);
        branch(root, "b", set("FR-07", "title", "string", "Ask for a card, sí"), true);
        conflict(root);
        let marked = project.read(file);
        assert_eq!(exit_code(&dall(root, &["check"])), 1);

        let preview = parse_json(&dall(root, &["resolve", "--json"]));
        assert_eq!((&preview["ok"], &preview["data"]["dry_run"]), (&json!(true), &json!(true)), "{preview}");
        assert_eq!(project.read(file), marked, "without --write it is only shown");

        let written = parse_json(&dall(root, &["resolve", "--write", "--json"]));
        assert_eq!(written["data"]["resolved"][0]["id"], "FR-07", "{written}");
        assert_eq!(written["data"]["resolved"][0]["ack_status"], "stale", "nobody read both changes together");
        let text = project.read(file);
        assert!(text.contains("should") && text.contains("Ask for a card, sí") && !text.contains("<<<<"), "{text}");
        dall_ok(root, &["check"]);
        dall_ok(root, &["fmt"]);

        let again = parse_json(&dall(root, &["resolve", "--write", "--json"]));
        assert_eq!(again["data"]["changed_files"], json!([]));
        assert_eq!(project.read(file), text);
    }
}

#[test]
fn a_change_of_the_first_field_does_not_mix_with_the_hash() {
    let project = repository("demo");
    let root = project.path();
    // `derives_from`, the first field, is on the line after the reserved ones.
    branch(root, "a", json!({"op": "remove", "id": "FR-07", "field": "derives_from"}), true);
    branch(root, "b", set("FR-07", "title", "string", "Ask for a card"), true);
    conflict(root);
    dall_ok(root, &["resolve", "--write"]);
    let text = project.read(FR);
    assert!(!text.contains("derives_from") && text.contains("Ask for a card"), "{text}");
}

#[test]
fn an_acknowledgement_of_the_merged_state_stays_in_force() {
    let project = repository("demo");
    let root = project.path();
    let op = set("FR-07", "title", "string", "Ask for a card");
    branch(root, "a", op.clone(), true);
    let read = node(root, "FR-07")["subtree_hash"].clone();
    // The other side has the same text and an acknowledgement of something else.
    branch(root, "b", op, false);
    let other = "h2_00000000000000000000000000000000";
    let text = project.read(FR);
    let old = text.lines().find(|line| line.trim().starts_with("_ack: ")).unwrap().to_string();
    project.write(FR, &text.replacen(&old, &format!("  _ack: {other}"), 1));
    commit(root, "other");
    for (into, from) in [("a", "b"), ("b", "a")] {
        assert!(git(root, &["checkout", "-q", into]));
        assert!(!git(root, &["merge", from]));
        let result = parse_json(&dall(root, &["resolve", "--write", "--json"]));
        assert_eq!(result["data"]["resolved"][0]["ack_status"], "ok", "{result}");
        assert_eq!(node(root, "FR-07")["ack"], read);
        assert!(git(root, &["merge", "--abort"]));
    }
}

#[test]
fn a_conflict_of_content_writes_nothing() {
    let project = repository("demo");
    let root = project.path();
    branch(root, "a", set("FR-07", "title", "string", "One"), true);
    branch(root, "b", set("FR-07", "title", "string", "Two"), true);
    conflict(root);
    let marked = project.read(FR);
    let result = dall(root, &["resolve", "--write", "--json"]);
    assert_eq!(exit_code(&result), 1);
    let found = parse_json(&result)["diagnostics"].clone();
    assert_eq!((found.as_array().unwrap().len(), &found[0]["code"]), (1, &json!("E-CONFLICT-CONTENT")), "{found}");
    let line = found[0]["line"].as_u64().unwrap() as usize;
    assert!(marked.lines().nth(line - 1).unwrap().starts_with("<<<<<<<"));
    assert_eq!(project.read(FR), marked);
}

#[test]
fn an_example_of_a_conflict_in_a_text_is_not_resolved() {
    let project = repository("demo");
    let root = project.path();
    let hash = |digit: &str| format!("  _hash: h1_{}\n", digit.repeat(32));
    let example = format!("Example:\n<<<<<<< HEAD\n{}=======\n{}>>>>>>> b\n", hash("1"), hash("2"));
    branch(root, "a", set("FR-07", "statement", "prose", &example), false);
    let text = project.read(FR);
    let result = dall(root, &["resolve", "--write", "--json"]);
    assert_eq!(exit_code(&result), 1);
    assert_eq!(parse_json(&result)["diagnostics"][0]["code"], "E-CONFLICT-CONTENT");
    assert_eq!(project.read(FR), text);
    dall_ok(root, &["resolve", "--write", "decisions"]);
}

#[test]
fn a_hash_edited_by_hand_is_not_accepted_with_a_conflict() {
    let project = repository("demo");
    let root = project.path();
    branch(root, "a", set("FR-07", "priority", "bare", "should"), true);
    branch(root, "b", set("FR-07", "title", "string", "Ask for a card"), true);
    conflict(root);
    let other = "decisions/ADR-CARD-2.dall";
    let title = project.read(other).lines().find(|line| line.starts_with("  title: ")).unwrap().to_string();
    project.write(other, &project.read(other).replace(&title, "  title: \"By hand\""));
    let result = parse_json(&dall(root, &["resolve", "--write", "--json"]));
    assert_eq!(result["diagnostics"][0]["code"], "E-HASH-MISMATCH", "{result}");
    assert!(!project.read(FR).contains("<<<<"), "the marks go first");
    assert_eq!(exit_code(&dall(root, &["check"])), 1);
}

#[test]
fn pending_reviews_can_wait_and_nothing_else() {
    let project = repository("demo");
    let root = project.path();
    dall_ok(root, &["check", "--strict"]);
    branch(root, "a", set("FR-07", "title", "string", "Ask for a card"), false);
    assert_eq!(exit_code(&dall(root, &["check", "--strict"])), 1);
    let waiting = parse_json(&dall(root, &["check", "--strict", "--allow-pending", "--json"]));
    assert_eq!(waiting["ok"], true, "{waiting}");
    assert_eq!(waiting["diagnostics"][0]["code"], "W-REF-STALE");
    assert_eq!(waiting["diagnostics"][0]["severity"], "warning");

    let ops = json!({"ops": [set("FR-07", "statement", "prose", "Ask @nobody-here.")]});
    write_ops(root, "ops.json", ops);
    dall_ok(root, &["apply", "--ops", "ops.json", "--write"]);
    let mention = parse_json(&dall(root, &["check", "--strict", "--allow-pending", "--json"]));
    assert_eq!(mention["ok"], false, "{mention}");
}

/// What `main` already had pending is still pending after a merge, and its
/// hash says that the branch did not touch anything that it covers.
#[test]
fn reviews_that_the_branch_did_not_cause_have_the_hash_of_main() {
    let project = repository("demo");
    let root = project.path();
    let pending = || {
        let rows = dall_ok(root, &["export", "--select", "nid,subtree_hash,ack_status"]);
        let rows = rows.lines().map(|row| serde_json::from_str::<Value>(row).unwrap());
        rows.filter(|row| row["ack_status"] != "ok").map(|row| row.to_string()).collect::<BTreeSet<_>>()
    };
    branch(root, "mine", set("FR-07", "title", "string", "Ask for a card"), false);
    let mine = pending();
    assert!(git(root, &["checkout", "-q", "main"]));
    write_ops(root, "ops.json", json!({"ops": [set("MEMBER", "title", "string", "Somebody")]}));
    dall_ok(root, &["apply", "--ops", "ops.json", "--write"]);
    std::fs::remove_file(root.join("ops.json")).unwrap();
    commit(root, "of others");
    let inherited = pending();
    assert!(!mine.is_empty() && !inherited.is_empty() && mine.is_disjoint(&inherited));

    assert!(git(root, &["checkout", "-q", "mine"]) && git(root, &["merge", "-q", "--no-edit", "main"]));
    let merged = pending();
    assert_eq!(merged.difference(&inherited).cloned().collect::<BTreeSet<_>>(), mine);
    assert!(inherited.is_subset(&merged));
}
