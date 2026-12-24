mod common;

use common::{dall, dall_ok, export, node, records, TempDir};
use serde_json::{json, Value};

const FILE: &str = "requirements/FR-14.dall";

fn apply(project: &TempDir, ops: Value) -> (bool, Value) {
    project.write("ops.json", &json!({ "ops": ops }).to_string());
    let output = dall(
        project.path(),
        &["--json", "apply", "--ops", "ops.json", "--write"],
    );
    let value = serde_json::from_slice(&output.stdout).unwrap();
    (output.status.success(), value)
}

fn codes(envelope: &Value) -> Vec<&str> {
    envelope["diagnostics"]
        .as_array()
        .unwrap()
        .iter()
        .map(|d| d["code"].as_str().unwrap())
        .collect()
}

fn check_codes(project: &TempDir) -> Vec<String> {
    let output = dall(project.path(), &["--json", "check"]);
    let envelope: Value = serde_json::from_slice(&output.stdout).unwrap();
    codes(&envelope).into_iter().map(str::to_string).collect()
}

#[test]
fn flagging_changes_neither_hashes_nor_acknowledgements() {
    let project = TempDir::copy_of("examples/bank");
    let original = project.read(FILE);
    let before = records(&export(project.path()));

    let (ok, _) = apply(
        &project,
        json!([{ "op": "flag", "id": "AC-FR-14-1", "flag": "suspicious" }]),
    );
    assert!(ok);
    let after = records(&export(project.path()));
    assert_eq!(node(&after, "AC-FR-14-1")["flag"], "suspicious");
    for id in ["AC-FR-14-1", "FR-14", "ADR.PRIV-2"] {
        for key in ["nid", "hash", "subtree_hash", "ack", "ack_status"] {
            assert_eq!(node(&before, id)[key], node(&after, id)[key], "{id} {key}");
        }
    }
    assert_ne!(before[0]["revision"], after[0]["revision"]);
    assert!(check_codes(&project).is_empty());
    dall_ok(project.path(), &["fmt", "--check"]);

    let (ok, _) = apply(
        &project,
        json!([{ "op": "flag", "id": "AC-FR-14-1", "flag": null }]),
    );
    assert!(ok);
    assert_eq!(project.read(FILE), original);
}

#[test]
fn flag_survives_other_edits() {
    let project = TempDir::copy_of("examples/bank");
    let (ok, _) = apply(
        &project,
        json!([
            { "op": "flag", "id": "FR-14", "flag": "suspicious" },
            { "op": "set", "id": "FR-14", "field": "title", "value": { "kind": "string", "text": "Other" } },
        ]),
    );
    assert!(ok);
    let text = project.read(FILE);
    assert!(text.contains("_flag: suspicious") && text.contains("title: \"Other\""));
}

#[test]
fn invalid_flags_are_rejected_without_writing() {
    let project = TempDir::copy_of("examples/bank");
    let original = project.read(FILE);
    for (op, code) in [
        (
            json!({ "op": "flag", "id": "FR-14", "flag": "wrong" }),
            "E-FLAG-INVALID",
        ),
        (
            json!({ "op": "set", "id": "FR-14", "field": "_flag", "value": { "kind": "bare", "value": "suspicious" } }),
            "E-RESERVED-FIELD",
        ),
    ] {
        let (ok, envelope) = apply(&project, json!([op]));
        assert!(!ok);
        assert!(codes(&envelope).contains(&code), "{envelope}");
    }
    let (ok, _) = apply(&project, json!([{ "op": "flag", "id": "FR-14" }]));
    assert!(!ok, "the flag key is mandatory so clearing is explicit");
    assert_eq!(project.read(FILE), original);
}

#[test]
fn check_reports_malformed_and_repeated_flags() {
    for (line, code) in [
        ("  _flag: other\n", "E-FLAG-INVALID"),
        ("  _flag: \"suspicious\"\n", "E-FLAG-INVALID"),
        (
            "  _flag: suspicious\n  _flag: suspicious\n",
            "E-FIELD-DUPLICATE",
        ),
    ] {
        let project = TempDir::copy_of("examples/bank");
        let text = project.read(FILE);
        project.write(
            FILE,
            &text.replacen("  derives_from:", &format!("{line}  derives_from:"), 1),
        );
        let found = check_codes(&project);
        assert!(found.iter().any(|c| c == code), "{line}: {found:?}");
    }
}
